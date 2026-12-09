#!/usr/bin/env python3
"""
RuhI (如喜) 16:9 4K 介紹影片之台灣國語神經旁白與原創環境配樂合成管線

功能：
1. 依六幕精確時間軸（總長 48.0 秒）合成台灣國語神經旁白（`zh-TW-HsiaoChenNeural`，失敗時自動回退本機 Windows SAPI `Microsoft Yating`），
   並自動裁切前後靜音、檢查各幕視窗長度且必要時溫和微調語速（<= 1.12x）確保絕不跨幕重疊。
2. 以 `numpy` + `scipy.signal` 合成 48 kHz 立體聲原創現代科技發表會環境配樂（90 BPM，D 大調溫暖和聲進行，
   含 Butterworth 濾波類比鋪底合成器、FM 電鋼琴、五聲音階立體聲延遲彈撥、次低音、過場泛音鐘鳴與演算法殘響）。
3. 依據語音包絡進行平滑側鏈閃避（Sidechain Ducking ~-9 dB）與防破音軟限制器混音，輸出 `master_48s.wav`。
"""

import argparse
import asyncio
import math
import os
import subprocess
import sys
import wave
from pathlib import Path

import numpy as np
from scipy.signal import butter, sosfilt

SR = 48_000
DURATION_SEC = 48.0
N_SAMPLES = int(round(SR * DURATION_SEC))

ACTS_SCRIPT = [
    (
        1,
        0.35,
        6.20,
        "如喜通用智慧型輸入法，純 Rust 打造。如雲行水流，讓思緒暢行無阻。",
    ),
    (
        2,
        6.85,
        14.70,
        "單一輸入座整合十一種正式模式，新增漢語與通用拼音免切換混打，按 Caps Lock 即可對切。",
    ),
    (
        3,
        15.35,
        24.20,
        "拒絕單字打地鼠。以形式構式引擎與詞網格動態規劃，精準區分並換了新與以對齊，英文後亦自動輸出句號。",
    ),
    (
        4,
        24.85,
        33.20,
        "獨創龍龕形音，免背字根，看字母外型或念偏旁即可組字，還能於輸入座內即時融合部件。",
    ),
    (
        5,
        33.85,
        41.20,
        "選配純 CPU 雙向神經重排，將開發集錯字率降至百分之一點八一，無須顯卡且擊鍵永不離機。",
    ),
    (
        6,
        41.85,
        47.60,
        "跨平台開源共創，Windows 版現已釋出。A Solid GUI Studio 誠摯呈獻。",
    ),
]


async def _synth_edge_tts_clip(text: str, voice: str, rate: str, out_mp3: Path) -> None:
    import edge_tts

    comm = edge_tts.Communicate(text=text, voice=voice, rate=rate)
    await comm.save(str(out_mp3))


def _synth_sapi_fallback(text: str, out_wav: Path) -> None:
    escaped_text = text.replace("'", "''")
    escaped_path = str(out_wav).replace("'", "''")
    ps_script = (
        "Add-Type -AssemblyName System.Speech; "
        "$s = New-Object System.Speech.Synthesis.SpeechSynthesizer; "
        "$v = $s.GetInstalledVoices() | Where-Object { $_.VoiceInfo.Culture.Name -eq 'zh-TW' } | Select-Object -First 1; "
        "if ($v) { $s.SelectVoice($v.VoiceInfo.Name) }; "
        "$s.Rate = 1; "
        f"$s.SetOutputToWaveFile('{escaped_path}'); "
        f"$s.Speak('{escaped_text}'); "
        "$s.Dispose()"
    )
    subprocess.run(
        ["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", ps_script],
        check=True,
    )


def _decode_and_trim_pcm(src_audio: Path, tempo: float = 1.0) -> np.ndarray:
    """經由 ffmpeg 解碼為 48 kHz 單聲道 float32，並裁除首尾多餘靜音"""
    filters = [
        "highpass=f=85",
        "silenceremove=start_periods=1:start_silence=0.04:start_threshold=-42dB",
        "areverse",
        "silenceremove=start_periods=1:start_silence=0.06:start_threshold=-42dB",
        "areverse",
    ]
    if abs(tempo - 1.0) > 1e-3:
        filters.append(f"atempo={tempo:.4f}")
    af_str = ",".join(filters)
    cmd = [
        "ffmpeg",
        "-y",
        "-i",
        str(src_audio),
        "-af",
        af_str,
        "-ar",
        str(SR),
        "-ac",
        "1",
        "-f",
        "f32le",
        "pipe:1",
    ]
    res = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=True)
    arr = np.frombuffer(res.stdout, dtype=np.float32).copy()
    return arr


def synthesize_all_acts(work_dir: Path, voice: str = "zh-TW-HsiaoChenNeural") -> tuple[np.ndarray, list[dict]]:
    work_dir.mkdir(parents=True, exist_ok=True)
    voice_track = np.zeros(N_SAMPLES, dtype=np.float64)
    timings = []

    use_edge = True
    try:
        import edge_tts  # noqa: F401
    except Exception:
        use_edge = False

    for act_num, start_s, win_end_s, script_text in ACTS_SCRIPT:
        window = win_end_s - start_s
        clip_mp3 = work_dir / f"act{act_num}.mp3"
        clip_wav_fb = work_dir / f"act{act_num}_sapi.wav"

        pcm = None
        if use_edge:
            try:
                asyncio.run(_synth_edge_tts_clip(script_text, voice, "+2%", clip_mp3))
                pcm = _decode_and_trim_pcm(clip_mp3, tempo=1.0)
                dur_s = len(pcm) / SR
                if dur_s > window - 0.15:
                    # 嘗試以 +10% 語速重新合成，仍超長再溫和以 atempo <= 1.12 壓縮
                    asyncio.run(_synth_edge_tts_clip(script_text, voice, "+10%", clip_mp3))
                    pcm = _decode_and_trim_pcm(clip_mp3, tempo=1.0)
                    dur_s = len(pcm) / SR
                    if dur_s > window - 0.12:
                        need_tempo = min(1.12, dur_s / (window - 0.18))
                        if need_tempo > 1.005:
                            pcm = _decode_and_trim_pcm(clip_mp3, tempo=need_tempo)
            except Exception as exc:
                print(f"[警告] Act {act_num} Edge TTS 失敗（{exc}），改用本機 Windows SAPI 回退", file=sys.stderr)
                pcm = None

        if pcm is None:
            _synth_sapi_fallback(script_text, clip_wav_fb)
            pcm = _decode_and_trim_pcm(clip_wav_fb, tempo=1.0)
            dur_s = len(pcm) / SR
            if dur_s > window - 0.12:
                need_tempo = min(1.12, dur_s / (window - 0.18))
                if need_tempo > 1.005:
                    pcm = _decode_and_trim_pcm(clip_wav_fb, tempo=need_tempo)

        # 微幅淡入淡出避免咔嚓聲與正規化人聲均方根響度
        fade_len = min(int(0.015 * SR), len(pcm) // 4)
        if fade_len > 0:
            pcm[:fade_len] *= np.linspace(0.0, 1.0, fade_len, dtype=np.float32)
            pcm[-fade_len:] *= np.linspace(1.0, 0.0, fade_len, dtype=np.float32)

        rms = float(np.sqrt(np.mean(pcm.astype(np.float64) ** 2) + 1e-12))
        if rms > 1e-6:
            pcm = (pcm.astype(np.float64) * (0.145 / rms)).astype(np.float32)
        peak = float(np.max(np.abs(pcm)))
        if peak > 0.85:
            pcm *= 0.85 / peak

        dur_s = len(pcm) / SR
        start_idx = int(round(start_s * SR))
        end_idx = min(N_SAMPLES, start_idx + len(pcm))
        put_len = end_idx - start_idx
        if put_len > 0:
            voice_track[start_idx:end_idx] += pcm[:put_len].astype(np.float64)

        actual_end = start_s + put_len / SR
        timings.append(
            {
                "act": act_num,
                "start_s": start_s,
                "dur_s": dur_s,
                "end_s": actual_end,
                "window_end_s": win_end_s,
                "margin_s": win_end_s - actual_end,
            }
        )

    # 輕微溫暖存在感等化與軟限制
    sos_hp = butter(2, 95.0, btype="highpass", fs=SR, output="sos")
    voice_track = sosfilt(sos_hp, voice_track)
    return voice_track, timings


def _midi_to_hz(midi: float) -> float:
    return 440.0 * (2.0 ** ((midi - 69.0) / 12.0))


def compose_ambient_soundtrack() -> np.ndarray:
    """
    原創 48 秒 48 kHz 立體聲科技發表會環境配樂
    - 速度：90 BPM（每拍 0.6667s，每小節 4 拍 = 2.6667s，共 18 小節 = 48.0s）
    - 和聲進行（D 大調溫暖色彩）：Dmaj9 -> Aadd9/C# -> Bm9 -> Gmaj9
    """
    music = np.zeros((N_SAMPLES, 2), dtype=np.float64)
    beat_sec = 60.0 / 90.0  # 0.666666... s
    bar_sec = beat_sec * 4.0  # 2.666666... s
    t_all = np.arange(N_SAMPLES, dtype=np.float64) / SR

    # 4 小節循環和聲（MIDI 音高）：[Bass, Pad voices..., Arp scale pool...]
    chords = [
        # Dmaj9: D2 | F#3, A3, C#4, E4
        (38.0, [54.0, 57.0, 61.0, 64.0], [62.0, 66.0, 69.0, 73.0, 76.0, 78.0]),
        # Aadd9/C#: C#2 | E3, A3, B3, E4
        (37.0, [52.0, 57.0, 59.0, 64.0], [64.0, 69.0, 71.0, 73.0, 76.0, 81.0]),
        # Bm9: B1 | D3, F#3, A3, C#4
        (35.0, [50.0, 54.0, 57.0, 61.0], [62.0, 66.0, 69.0, 71.0, 73.0, 78.0]),
        # Gmaj9: G1 | D3, F#3, A3, B3
        (31.0, [50.0, 54.0, 57.0, 59.0], [62.0, 66.0, 67.0, 71.0, 74.0, 78.0]),
    ]

    pad = np.zeros((N_SAMPLES, 2), dtype=np.float64)
    ep = np.zeros((N_SAMPLES, 2), dtype=np.float64)
    bass = np.zeros(N_SAMPLES, dtype=np.float64)
    arp = np.zeros((N_SAMPLES, 2), dtype=np.float64)
    shimmer = np.zeros((N_SAMPLES, 2), dtype=np.float64)

    n_bars = 18
    for bar_idx in range(n_bars):
        b_start_s = bar_idx * bar_sec
        b_end_s = min(DURATION_SEC, (bar_idx + 1) * bar_sec)
        i0 = int(round(b_start_s * SR))
        i1 = int(round(b_end_s * SR))
        if i1 <= i0:
            continue
        loc_t = np.arange(i1 - i0, dtype=np.float64) / SR
        dur_bar = len(loc_t) / SR
        bass_midi, pad_notes, arp_pool = chords[bar_idx % len(chords)]

        # 1. 溫暖類比合成器鋪底（含輕微左右聲道失諧與平滑包絡）
        env_pad = np.sin(np.pi * np.clip(loc_t / dur_bar, 0.0, 1.0)) ** 0.55
        # 轉場與首尾更加連貫
        env_pad = np.maximum(env_pad, 0.35 * np.minimum(1.0, loc_t / 0.25) * np.minimum(1.0, (dur_bar - loc_t) / 0.25))
        for ni, midi in enumerate(pad_notes):
            f = _midi_to_hz(midi)
            detune = 1.0 + (0.0022 if ni % 2 == 0 else -0.0020)
            wl = 0.55 * np.sin(2.0 * np.pi * f * loc_t) + 0.25 * np.sin(2.0 * np.pi * (f * 2.0) * loc_t) + 0.20 * np.sin(2.0 * np.pi * f * detune * loc_t)
            wr = 0.55 * np.sin(2.0 * np.pi * (f / detune) * loc_t) + 0.25 * np.sin(2.0 * np.pi * (f * 2.0) * loc_t) + 0.20 * np.sin(2.0 * np.pi * f * loc_t)
            pan = 0.5 + 0.16 * (1 if ni % 2 == 0 else -1)
            pad[i0:i1, 0] += wl * env_pad * (1.0 - pan) * 0.075
            pad[i0:i1, 1] += wr * env_pad * pan * 0.075

        # 2. FM 電鋼琴和弦（每小節第 1 拍與第 2.5 拍輕敲）
        for trig_beat, vel in [(0.0, 1.0), (2.5, 0.62)]:
            t0 = b_start_s + trig_beat * beat_sec
            if t0 >= DURATION_SEC - 0.1:
                continue
            j0 = int(round(t0 * SR))
            j1 = min(N_SAMPLES, j0 + int(round(2.4 * SR)))
            lt = np.arange(j1 - j0, dtype=np.float64) / SR
            att = 1.0 - np.exp(-lt / 0.006)
            dec = np.exp(-lt / 1.05)
            tine_dec = np.exp(-lt / 0.11)
            for ni, midi in enumerate(pad_notes):
                f = _midi_to_hz(midi)
                mod = 0.85 * tine_dec * np.sin(2.0 * np.pi * (f * 7.0) * lt)
                sig = att * dec * np.sin(2.0 * np.pi * f * lt + mod)
                pan = 0.5 + 0.22 * ((ni - 1.5) / 1.5)
                ep[j0:j1, 0] += sig * vel * (1.0 - pan) * 0.075
                ep[j0:j1, 1] += sig * vel * pan * 0.075

        # 3. 溫暖次低音（第二幕至第五幕加強律動，首尾維持寧靜）
        if 1 <= bar_idx <= 16:
            bf = _midi_to_hz(bass_midi)
            b_att = 1.0 - np.exp(-loc_t / 0.025)
            b_dec = np.exp(-loc_t / 1.65)
            sub_wave = b_att * b_dec * (0.82 * np.sin(2.0 * np.pi * bf * loc_t) + 0.18 * np.sin(2.0 * np.pi * (bf * 2.0) * loc_t))
            bass[i0:i1] += sub_wave * 0.14

        # 4. 五聲音階晶瑩彈撥琶音（第 3 至第 15 小節，約 5.3s ~ 40s，每 8 分音符輕點）
        if 2 <= bar_idx <= 15:
            pattern = [0, 2, 4, 3, 1, 5, 3, 2]
            for step_idx, p_idx in enumerate(pattern):
                ns = b_start_s + step_idx * (beat_sec * 0.5)
                if ns >= DURATION_SEC - 0.15:
                    continue
                k0 = int(round(ns * SR))
                k1 = min(N_SAMPLES, k0 + int(round(0.75 * SR)))
                lt = np.arange(k1 - k0, dtype=np.float64) / SR
                nf = _midi_to_hz(arp_pool[p_idx % len(arp_pool)])
                pluck = (1.0 - np.exp(-lt / 0.004)) * np.exp(-lt / 0.24) * (
                    0.80 * np.sin(2.0 * np.pi * nf * lt) + 0.20 * np.sin(2.0 * np.pi * (nf * 2.0) * lt)
                )
                vel = 0.85 if step_idx % 2 == 0 else 0.52
                pan = 0.5 + (0.28 if step_idx % 2 == 0 else -0.28)
                arp[k0:k1, 0] += pluck * vel * (1.0 - pan) * 0.085
                arp[k0:k1, 1] += pluck * vel * pan * 0.085

    # 5. 幕次切換柔美泛音鐘鳴（6.5s, 15.0s, 24.5s, 33.5s, 41.5s）
    for idx_tr, t_tr in enumerate([6.5, 15.0, 24.5, 33.5, 41.5]):
        k0 = int(round(t_tr * SR))
        k1 = min(N_SAMPLES, k0 + int(round(1.8 * SR)))
        lt = np.arange(k1 - k0, dtype=np.float64) / SR
        chime_midi = 74.0 + (idx_tr % 3) * 2.0  # D5 / E5 / F#5
        cf = _midi_to_hz(chime_midi)
        bell = (1.0 - np.exp(-lt / 0.012)) * np.exp(-lt / 0.65) * (
            0.7 * np.sin(2.0 * np.pi * cf * lt) + 0.3 * np.sin(2.0 * np.pi * (cf * 1.5) * lt)
        )
        shimmer[k0:k1, 0] += bell * 0.055
        shimmer[k0:k1, 1] += bell * 0.055

    # 對類比鋪底施加溫暖低通濾波隨時間呼吸掃描（靜態 1250 Hz sos 溫暖低通）
    sos_pad = butter(2, 1250.0, btype="lowpass", fs=SR, output="sos")
    pad[:, 0] = sosfilt(sos_pad, pad[:, 0])
    pad[:, 1] = sosfilt(sos_pad, pad[:, 1])

    # 對琶音施加立體聲乒乓延遲（附點八分音符 = 0.5s & 0.75s）
    d1 = int(round(0.333 * SR))
    d2 = int(round(0.667 * SR))
    arp_wet = arp.copy()
    arp_wet[d1:, 0] += arp[:-d1, 1] * 0.38
    arp_wet[d1:, 1] += arp[:-d1, 0] * 0.38
    arp_wet[d2:, 0] += arp[:-d2, 0] * 0.20
    arp_wet[d2:, 1] += arp[:-d2, 1] * 0.20

    music[:, 0] = pad[:, 0] + ep[:, 0] + bass * 0.707 + arp_wet[:, 0] + shimmer[:, 0]
    music[:, 1] = pad[:, 1] + ep[:, 1] + bass * 0.707 + arp_wet[:, 1] + shimmer[:, 1]

    # 輕量多抽頭工作室空間殘響（僅作用於環境配樂，維持旁白清澈近場）
    reverb_taps = [(0.043, 0.16), (0.079, 0.13), (0.137, 0.09), (0.211, 0.06)]
    wet = np.zeros_like(music)
    for delay_s, g in reverb_taps:
        ds = int(round(delay_s * SR))
        wet[ds:, 0] += music[:-ds, 1] * g
        wet[ds:, 1] += music[:-ds, 0] * g
    sos_rev = butter(1, 2800.0, btype="lowpass", fs=SR, output="sos")
    wet[:, 0] = sosfilt(sos_rev, wet[:, 0])
    wet[:, 1] = sosfilt(sos_rev, wet[:, 1])
    music = music * 0.88 + wet * 0.35

    # 片頭漸入（0.8s）與片尾優雅漸出（最後 2.0s）
    fade_in_n = int(round(0.8 * SR))
    fade_out_n = int(round(2.0 * SR))
    music[:fade_in_n] *= np.linspace(0.0, 1.0, fade_in_n)[:, None]
    music[-fade_out_n:] *= np.linspace(1.0, 0.0, fade_out_n)[:, None]

    # 配樂高通去直流／超低頻雜音 (32 Hz)
    sos_dc = butter(2, 32.0, btype="highpass", fs=SR, output="sos")
    music[:, 0] = sosfilt(sos_dc, music[:, 0])
    music[:, 1] = sosfilt(sos_dc, music[:, 1])
    _ = t_all
    return music


def apply_sidechain_ducking(voice_mono: np.ndarray, music_st: np.ndarray) -> np.ndarray:
    """依旁白能量自動計算平滑閃避包絡（開講前提前微降、講畢平順回升）"""
    # 先進行分塊峰值取樣（每 10ms 一格）加速計算精確前後瞻閃避包絡
    hop = int(0.01 * SR)  # 480 samples
    n_blocks = (len(voice_mono) + hop - 1) // hop
    env_blk = np.zeros(n_blocks, dtype=np.float64)
    for b in range(n_blocks):
        seg = voice_mono[b * hop : (b + 1) * hop]
        env_blk[b] = float(np.sqrt(np.mean(seg * seg) + 1e-12))

    # 判定語音活躍度（0..1）
    speech_prob = np.clip((env_blk - 0.008) / 0.035, 0.0, 1.0)

    # 前瞻擴張 140 ms + 釋放擴張 380 ms，確保每個句首與停頓極度自然滑順
    lookahead_blk = 14
    release_blk = 38
    smoothed = np.zeros_like(speech_prob)
    cur = 0.0
    # 反向掃描實作前瞻攻擊（avoid initial word clipping）
    fwd = np.zeros_like(speech_prob)
    for i in range(n_blocks - 1, -1, -1):
        cur = max(speech_prob[i], cur * math.exp(-1.0 / max(1, lookahead_blk)))
        fwd[i] = cur
    cur = 0.0
    for i in range(n_blocks):
        target = fwd[i]
        coeff = 0.35 if target > cur else (1.0 - math.exp(-1.0 / max(1, release_blk)))
        cur += (target - cur) * coeff
        smoothed[i] = cur

    duck_gain_blk = 1.0 - 0.65 * smoothed  # 約 -9.1 dB 閃避深度
    sample_x = np.arange(N_SAMPLES, dtype=np.float64) / hop
    blk_x = np.arange(n_blocks, dtype=np.float64)
    duck_gain = np.interp(sample_x, blk_x, duck_gain_blk)

    return music_st * duck_gain[:, None]


def mix_and_write_wav(voice_mono: np.ndarray, music_st: np.ndarray, out_wav: Path) -> float:
    out_wav.parent.mkdir(parents=True, exist_ok=True)
    ducked_music = apply_sidechain_ducking(voice_mono, music_st)

    # 旁白置中 + 微量立體聲空間反射維持立體感
    voice_st = np.empty((N_SAMPLES, 2), dtype=np.float64)
    voice_st[:, 0] = voice_mono * 0.78
    voice_st[:, 1] = voice_mono * 0.78
    d_room = int(round(0.019 * SR))
    voice_st[d_room:, 0] += voice_mono[:-d_room] * 0.045
    voice_st[d_room + 40 :, 1] += voice_mono[: -d_room - 40] * 0.045

    mix = voice_st * 1.15 + ducked_music * 0.92
    # 防破音軟限制：壓低尖峰至 -1.8 dBFS (約 0.812)
    peak = float(np.max(np.abs(mix)))
    if peak > 0.81:
        mix *= 0.81 / peak

    pcm16 = np.clip(np.round(mix * 32767.0), -32768, 32767).astype("<i2")
    with wave.open(str(out_wav), "wb") as wf:
        wf.setnchannels(2)
        wf.setsampwidth(2)
        wf.setframerate(SR)
        wf.writeframes(pcm16.tobytes())

    final_peak_db = 20.0 * math.log10(max(1e-9, float(np.max(np.abs(mix)))))
    return final_peak_db


def main() -> int:
    parser = argparse.ArgumentParser(description="合成 RuhI 4K 影片旁白與環境配樂")
    parser.add_argument("--work-dir", required=True, type=Path, help="暫存音訊目錄")
    parser.add_argument("--out-wav", required=True, type=Path, help="最終混音 WAV 路徑")
    parser.add_argument("--voice", default="zh-TW-HsiaoChenNeural", help="Edge TTS 台灣國語語音名稱")
    args = parser.parse_args()

    print(f"[Audio 1/3] 合成六幕台灣國語神經旁白 (Voice: {args.voice})...")
    voice_mono, timings = synthesize_all_acts(args.work_dir, voice=args.voice)
    print("  幕次 |  起始(s) |  片長(s) |  結束(s) | 視窗上限(s) | 安全餘裕(s)")
    print("  -----+----------+----------+----------+-------------+------------")
    for row in timings:
        print(
            f"   {row['act']}   |  {row['start_s']:6.2f}  |  {row['dur_s']:6.2f}  |  {row['end_s']:6.2f}  |   {row['window_end_s']:7.2f}   |   {row['margin_s']:+6.2f}"
        )
    overruns = [r for r in timings if r["margin_s"] < 0.05]
    if overruns:
        raise RuntimeError(f"下列幕次旁白超出時間視窗: {overruns}")

    print("[Audio 2/3] 合成 48 秒原創 48 kHz 立體聲科技環境配樂...")
    music_st = compose_ambient_soundtrack()

    print("[Audio 3/3] 執行側鏈人聲閃避混音與母帶匯出...")
    peak_db = mix_and_write_wav(voice_mono, music_st, args.out_wav)
    print(f"已寫出立體聲母帶 WAV: {args.out_wav} (預先限制峰值 {peak_db:.2f} dBFS)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
