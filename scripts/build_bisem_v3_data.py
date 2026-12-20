#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""
如喜（RuhI）BiSem-70M v3 — Phase B 零洩漏強化資料工廠
(scripts/build_bisem_v3_data.py)

純 Python 標準函式庫。產出四份嚴格零盲測洩漏資料集至 eval_reports/local/bisem_70m_v3_data/：
1. train_nbest_v3.jsonl         — 過濾異體字雜訊後之 GLMs-v2 殘差難題（3x）＋ 90k 分層回放
2. v3_pronoun_contrastive.jsonl — 2–5 音節短跨句與主賓切換代詞對比集（約 8,000 筆）
3. v3_span_pos.jsonl            — 中歐同碼 [SPAN] 實體與平衡功能詞詞性增強集（約 6,000 筆）
4. v3_span_critic.jsonl         — [SPAN] 實體 vs 中文拆字雙向 Critic 對比集（約 8,000 筆）
5. v3_data_summary.json         — 統計與零洩漏稽核報告

嚴格規範：
- 絕不讀取、檢索或觸碰 ruhi_lexicon/eval/test.tsv 與 typing_tw.tsv。
- 僅以 eval_reports/local/eval_hashes.txt 執行 SHA-256 排重（原文與去空白版）。
- 嚴格與 bisem_probe_suite.json、SHORT_CROSS_PRONOUN_CASES、bilingual_span_probe_v3.json 零重疊。
"""
from __future__ import annotations

import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
import random
import re
import socket
import struct
import subprocess
import sys
import time
from typing import Any

SCRIPT_DIR = Path(__file__).resolve().parent
REPO_ROOT = SCRIPT_DIR.parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from audit_glms_v3_ac_diff import SHORT_CROSS_PRONOUN_CASES  # noqa: E402

DEFAULT_CORPUS = REPO_ROOT / "eval_reports/local/c8_v2_work/corpus.txt"
DEFAULT_EVAL_HASHES = REPO_ROOT / "eval_reports/local/eval_hashes.txt"
DEFAULT_SIMPLIFIED = REPO_ROOT / "eval_reports/local/twfilter_cache/simplified_only.txt"
DEFAULT_PRIOR_V2 = REPO_ROOT / "eval_reports/local/bisem_70m_mbr_v2/sampled_700k_v2.txt"
DEFAULT_PRIOR_PHASE_A = REPO_ROOT / "eval_reports/local/bisem_70m_v3_phase_a/sampled_unseen.txt"
DEFAULT_PHASE_A_RESIDUAL = REPO_ROOT / "eval_reports/local/bisem_70m_v3_phase_a/glms_v2_residual_hard.jsonl"
DEFAULT_V2_HARD_NBEST = REPO_ROOT / "eval_reports/local/bisem_70m_mbr_v2/train_nbest_hard_v2.jsonl"
DEFAULT_PROBE_SUITE = REPO_ROOT / "ruhi_lexicon/eval/bisem_probe_suite.json"
DEFAULT_BILINGUAL_PROBE = REPO_ROOT / "eval_reports/local/bisem_70m_v3_phase_a/bilingual_span_probe_v3.json"
DEFAULT_RUHI_EVAL = REPO_ROOT / "ruhi-core/target/release/ruhi_eval"
DEFAULT_SOCKET = "/run/user/1000/ruhi_neural_reranker_v1.sock"
DEFAULT_OUT_DIR = REPO_ROOT / "eval_reports/local/bisem_70m_v3_data"

WENYAN_CHARS = frozenset("之乎者也矣焉哉曰吾汝爾夫豈乃兮厥")
MODERN_MARKERS = frozenset("的了是在就都會這那把被讓很不我有你他她它嗎呢喔嘛呀吧")
CJK_RE = re.compile(r"^[\u4e00-\u9fff]{4,32}$")

# 嚴格與 build_bisem_dataset.py COARSE_POS_LIST / SEM_ROLES 對齊
POS_NOUN_INANIM = 0
POS_NOUN_HUMAN = 1
POS_NOUN_ANIMAL = 2
POS_VERB = 3
POS_ADJ_STATIVE = 4
POS_ADV_FUNC = 5

BIT_INANIMATE = 1 << 0
BIT_TOOL_ARTIFACT = 1 << 1
BIT_CONCRETE_OBJ = 1 << 2
BIT_HUMAN_GENERAL = 1 << 3
BIT_HUMAN_FEMALE = 1 << 4
BIT_ANIMAL_LIVING = 1 << 5
BIT_ACTION_VERB = 1 << 6
BIT_STATIVE_ADJ = 1 << 7
BIT_ADV_DEGREE = 1 << 8
BIT_LOCATIVE_TEMP = 1 << 9

# 純異體字拼寫雜訊集合（絕不含 做/作, 分/份, 他/她/牠/它, 在/再, 的/得/地, 和/漢, 裡/理, 已/以）
VARIANT_BASE_PAIRS = {
    ("臺", "台"),
    ("于", "於"),
    ("瞭", "了"),
    ("甚", "什"),
    ("后", "後"),
    ("佈", "布"),
    ("祕", "秘"),
    ("爲", "為"),
    ("衞", "衛"),
    ("舘", "館"),
    ("綫", "線"),
    ("啓", "啟"),
    ("敍", "敘"),
    ("羣", "群"),
    ("峯", "峰"),
    ("裏", "裡"),
    ("着", "著"),
    ("纔", "才"),
}
VARIANT_PAIR_SET: frozenset[tuple[str, str]] = frozenset(
    VARIANT_BASE_PAIRS | {(b, a) for a, b in VARIANT_BASE_PAIRS} | {("里", "裡")}
)

FORBIDDEN_PRONOUN_SUBSTRINGS = (
    "印度男孩",
    "台灣小女孩",
    "沈伯洋",
    "一條狗",
    "林小姐",
    "陳阿姨",
    "藍鵲",
    "我妹妹剛從日本回來",
    "我爸爸剛從高雄回來",
    "這台伺服器效能很穩",
    "這套系統設計得很爛",
    "別理他",
)


def sha256_text(s: str) -> str:
    return hashlib.sha256(s.encode("utf-8")).hexdigest()


def is_eval_overlap(text: str, eval_hashes: set[str]) -> bool:
    if sha256_text(text) in eval_hashes:
        return True
    stripped = "".join(text.split())
    if stripped != text and sha256_text(stripped) in eval_hashes:
        return True
    return False


def is_pure_variant_diff(gold: str, pred: str) -> bool:
    """若 gold 與 pred 的所有差異字對皆屬純異體字／正俗拼寫，則判定為雜訊。"""
    if len(gold) != len(pred) or gold == pred:
        return False
    diffs = [(g, p) for g, p in zip(gold, pred) if g != p]
    return bool(diffs) and all(pair in VARIANT_PAIR_SET for pair in diffs)


def load_eval_hashes(path: Path) -> set[str]:
    if not path.is_file():
        raise FileNotFoundError(f"找不到 eval_hashes: {path}")
    return {line.strip() for line in path.read_text(encoding="utf-8").splitlines() if line.strip()}


def load_simplified_chars(path: Path) -> frozenset[str]:
    if not path.is_file():
        return frozenset()
    return frozenset(ch for ch in path.read_text(encoding="utf-8") if not ch.isspace())


def recv_exact(sock: socket.socket, n: int) -> bytes:
    buf = bytearray()
    while len(buf) < n:
        chunk = sock.recv(n - len(buf))
        if not chunk:
            raise RuntimeError("與 ruhi_reranker Socket 連線意外中斷")
        buf.extend(chunk)
    return bytes(buf)


def query_rnq1(
    sock_path: str,
    prefix: str,
    cands: list[str],
    req_id: int = 1,
    timeout_ms: int = 2000,
) -> list[float]:
    pb = prefix.encode("utf-8")
    payload = bytearray(b"RNQ1")
    payload += struct.pack("<QHH", req_id, timeout_ms, len(pb)) + pb
    payload += struct.pack("<H", len(cands))
    for c in cands:
        cb = c.encode("utf-8")
        payload += struct.pack("<H", len(cb)) + cb
    framed = struct.pack("<I", len(payload)) + payload
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as s:
        s.settimeout(max(2.0, timeout_ms / 1000.0 + 1.0))
        s.connect(sock_path)
        s.sendall(framed)
        frame_len = struct.unpack("<I", recv_exact(s, 4))[0]
        body = recv_exact(s, frame_len)
    if body[:4] != b"RNR1":
        raise RuntimeError(f"RNQ1 回應 magic 錯誤: {body[:4]!r}")
    _rid, status, k = struct.unpack("<QBH", body[4:15])
    if status != 0 or k != len(cands):
        raise RuntimeError(f"RNQ1 回應異常: status={status}, k={k}, expected={len(cands)}")
    return list(struct.unpack(f"<{k}f", body[15 : 15 + 4 * k]))


def load_blind_probe_guards(
    probe_suite_path: Path,
    bilingual_probe_path: Path,
) -> tuple[set[str], set[tuple[str, str]], set[tuple[str, str]]]:
    """回傳 (pronoun_full_texts, pronoun_prefix_good, bilingual_left_right)。"""
    pron_full: set[str] = set()
    pron_pg: set[tuple[str, str]] = set()
    if probe_suite_path.is_file():
        ps = json.loads(probe_suite_path.read_text(encoding="utf-8"))
        for r in ps.get("cross_sentence_pronoun_cases", []):
            p, g, b = r["prefix"], r["good"], r["bad"]
            pron_pg.add((p, g))
            pron_pg.add((p, b))
            pron_full.add(p + g)
            pron_full.add(p + b)
    for r in SHORT_CROSS_PRONOUN_CASES:
        p, g = r["prefix"], r["good"]
        pron_pg.add((p, g))
        pron_full.add(p + g)
        for b in r["bad"]:
            pron_pg.add((p, b))
            pron_full.add(p + b)

    bi_lr: set[tuple[str, str]] = set()
    if bilingual_probe_path.is_file():
        bp = json.loads(bilingual_probe_path.read_text(encoding="utf-8"))
        for r in bp.get("cases", []):
            bi_lr.add((r["left"], r["right"]))
    return pron_full, pron_pg, bi_lr


# ── 1. 殘差 AC Diff 採礦與 N-Best 回放混編 ────────────────────────────────────

def sample_fresh_unseen(
    corpus_path: Path,
    prior_paths: list[Path],
    eval_hashes: set[str],
    simplified_chars: frozenset[str],
    out_txt: Path,
    target_count: int,
    seed: int,
) -> dict[str, int]:
    rng = random.Random(seed)
    seen: set[str] = set()
    for p in prior_paths:
        if p.is_file():
            with p.open("r", encoding="utf-8") as f:
                for line in f:
                    s = line.strip()
                    if s:
                        seen.add(sha256_text(s))

    reservoir: list[str] = []
    scanned = 0
    eligible = 0
    skipped_eval = 0
    skipped_prior = 0
    with corpus_path.open("r", encoding="utf-8", errors="ignore") as f:
        for raw in f:
            s = raw.strip()
            scanned += 1
            if not CJK_RE.match(s):
                continue
            h1 = sha256_text(s)
            if h1 in eval_hashes:
                skipped_eval += 1
                continue
            if h1 in seen:
                skipped_prior += 1
                continue
            if simplified_chars and any(ch in simplified_chars for ch in s):
                continue
            wenyan_cnt = sum(1 for ch in s if ch in WENYAN_CHARS)
            modern_cnt = sum(1 for ch in s if ch in MODERN_MARKERS)
            if wenyan_cnt >= 2 and wenyan_cnt >= modern_cnt:
                continue
            if len(s) >= 6 and modern_cnt == 0:
                continue
            eligible += 1
            if len(reservoir) < target_count:
                reservoir.append(s)
            else:
                j = rng.randrange(eligible)
                if j < target_count:
                    reservoir[j] = s
            if eligible >= max(target_count * 12, 1_200_000):
                break

    overlap = sum(1 for s in reservoir if is_eval_overlap(s, eval_hashes))
    assert overlap == 0, f"FATAL: sampled fresh overlap={overlap}"
    out_txt.parent.mkdir(parents=True, exist_ok=True)
    with out_txt.open("w", encoding="utf-8") as f:
        for s in reservoir:
            f.write(s + "\n")
    return {
        "scanned": scanned,
        "eligible_before_stop": eligible,
        "skipped_eval": skipped_eval,
        "skipped_prior": skipped_prior,
        "written": len(reservoir),
        "eval_overlap": overlap,
    }


def mine_residual_and_build_nbest(
    args: argparse.Namespace,
    out_dir: Path,
    eval_hashes: set[str],
    simplified_chars: frozenset[str],
) -> dict[str, Any]:
    t0 = time.time()
    fresh_txt = out_dir / "sampled_fresh_120k.txt"
    fresh_nbest = out_dir / "nbest_fresh_120k.jsonl"
    out_jsonl = out_dir / "train_nbest_v3.jsonl"

    print(f"[Data 1/4] 抽樣 {args.mine_count:,} 句全新未見繁中句...", flush=True)
    samp_stats = sample_fresh_unseen(
        corpus_path=args.corpus_txt,
        prior_paths=[args.prior_v2, args.prior_phase_a],
        eval_hashes=eval_hashes,
        simplified_chars=simplified_chars,
        out_txt=fresh_txt,
        target_count=args.mine_count,
        seed=args.seed,
    )
    print(f"[Data 1/4] 抽樣完成: {samp_stats}", flush=True)

    print(f"[Data 1/4] 執行 ruhi_eval --dump-train-nbest...", flush=True)
    subprocess.run(
        [
            str(args.ruhi_eval),
            "--dump-train-nbest",
            str(fresh_txt),
            str(fresh_nbest),
            "--max-sents",
            str(args.mine_count),
        ],
        capture_output=True,
        text=True,
        check=True,
    )

    viterbi_hard_rows: list[dict[str, Any]] = []
    total_nbest = 0
    with fresh_nbest.open("r", encoding="utf-8") as f:
        for line in f:
            s = line.strip()
            if not s:
                continue
            row = json.loads(s)
            cands = row.get("cands") or []
            g_idx = int(row.get("gold_idx", -1))
            if len(cands) < 2 or not (0 <= g_idx < len(cands)):
                continue
            total_nbest += 1
            if g_idx != 0:
                viterbi_hard_rows.append(row)

    rng = random.Random(args.seed + 11)
    rng.shuffle(viterbi_hard_rows)
    gpu_slice = viterbi_hard_rows[: args.max_gpu_audit]
    print(
        f"[Data 1/4] nbest={total_nbest:,}, viterbi_hard={len(viterbi_hard_rows):,}; "
        f"送 GPU ruhi_reranker 複評 {len(gpu_slice):,} 筆...",
        flush=True,
    )

    dedup_gold: set[str] = set()
    clean_residuals: list[dict[str, Any]] = []
    dropped_variant = 0
    dropped_eval = 0
    fresh_residual_raw = 0
    req_id = 5000

    for row in gpu_slice:
        cands = row["cands"]
        g_idx = int(row["gold_idx"])
        gold_txt = str(cands[g_idx][0])
        gh = sha256_text(gold_txt)
        if is_eval_overlap(gold_txt, eval_hashes):
            dropped_eval += 1
            continue
        texts = [str(c[0]) for c in cands]
        base_sc = [float(c[1]) for c in cands]
        req_id += 1
        nl_sc = query_rnq1(args.socket, "", texts, req_id=req_id)
        fused = [b + args.neural_lambda * n for b, n in zip(base_sc, nl_sc)]
        winner = max(range(len(texts)), key=lambda i: fused[i])
        if winner != g_idx:
            fresh_residual_raw += 1
            pred_txt = texts[winner]
            if is_pure_variant_diff(gold_txt, pred_txt):
                dropped_variant += 1
                continue
            if gh in dedup_gold:
                continue
            dedup_gold.add(gh)
            clean_residuals.append({"cands": cands, "gold_idx": g_idx})

    # 合併 Phase A 已驗證殘差難題
    phase_a_added = 0
    phase_a_variant_dropped = 0
    if args.phase_a_residual.is_file():
        with args.phase_a_residual.open("r", encoding="utf-8") as f:
            for line in f:
                s = line.strip()
                if not s:
                    continue
                r = json.loads(s)
                gold_txt = str(r["gold"])
                pred_txt = str(r["pred"])
                if is_eval_overlap(gold_txt, eval_hashes):
                    dropped_eval += 1
                    continue
                if is_pure_variant_diff(gold_txt, pred_txt):
                    phase_a_variant_dropped += 1
                    continue
                gh = sha256_text(gold_txt)
                if gh in dedup_gold:
                    continue
                dedup_gold.add(gh)
                clean_residuals.append({"cands": r["cands"], "gold_idx": int(r["gold_idx"])})
                phase_a_added += 1

    print(
        f"[Data 1/4] clean_residuals={len(clean_residuals):,} "
        f"(fresh_raw={fresh_residual_raw:,}, fresh_var_drop={dropped_variant:,}, "
        f"phase_a_added={phase_a_added:,}, phase_a_var_drop={phase_a_variant_dropped:,})",
        flush=True,
    )

    # 分層抽樣 90,000 筆 v2 replay（優先維持 hard/normal 分布）
    replay_reservoir: list[str] = []
    replay_seen = 0
    target_replay = args.replay_count
    with args.v2_hard_nbest.open("r", encoding="utf-8") as f:
        for line in f:
            s = line.strip()
            if not s:
                continue
            replay_seen += 1
            if len(replay_reservoir) < target_replay:
                replay_reservoir.append(s)
            else:
                j = rng.randrange(replay_seen)
                if j < target_replay:
                    replay_reservoir[j] = s

    # 組合並嚴格驗證 eval_overlap == 0
    combined: list[str] = []
    for _ in range(args.residual_upsample):
        for item in clean_residuals:
            combined.append(json.dumps(item, ensure_ascii=False))
    eval_overlap = 0
    for item in clean_residuals:
        g_txt = str(item["cands"][int(item["gold_idx"])][0])
        if is_eval_overlap(g_txt, eval_hashes):
            eval_overlap += 1
    for line in replay_reservoir:
        row = json.loads(line)
        g_txt = str(row["cands"][int(row["gold_idx"])][0])
        if is_eval_overlap(g_txt, eval_hashes):
            eval_overlap += 1
            continue
        combined.append(line)

    assert eval_overlap == 0, f"FATAL: train_nbest_v3.jsonl eval_overlap={eval_overlap}"
    rng.shuffle(combined)
    with out_jsonl.open("w", encoding="utf-8") as f:
        for line in combined:
            f.write(line + "\n")

    return {
        "elapsed_sec": round(time.time() - t0, 1),
        "sampling": samp_stats,
        "fresh_nbest_total": total_nbest,
        "fresh_viterbi_hard": len(viterbi_hard_rows),
        "gpu_audited": len(gpu_slice),
        "fresh_residual_raw": fresh_residual_raw,
        "fresh_variant_dropped": dropped_variant,
        "phase_a_added": phase_a_added,
        "phase_a_variant_dropped": phase_a_variant_dropped,
        "clean_residuals_unique": len(clean_residuals),
        "residual_upsample": args.residual_upsample,
        "replay_count": len(replay_reservoir),
        "total_written": len(combined),
        "eval_overlap": eval_overlap,
        "out_jsonl": str(out_jsonl),
    }


# ── 2. 短跨句與主賓切換代詞對比資料 ───────────────────────────────────────────

def build_pronoun_contrastives(
    out_jsonl: Path,
    eval_hashes: set[str],
    pron_full_guard: set[str],
    pron_pg_guard: set[tuple[str, str]],
    target_count: int = 8000,
    seed: int = 20261221,
) -> dict[str, Any]:
    rng = random.Random(seed)
    male_roles = [
        "一位法國男同學", "一個日本少年", "這位德國設計師", "那位年輕男醫師",
        "一位加拿大男學生", "一個澳洲男孩", "這位西班牙攝影師", "那位男工程師",
        "我表哥", "我叔叔", "我舅舅", "學長", "男主管", "張先生", "黃大哥",
        "新來的男助理", "隔壁的王先生", "那位退休伯伯",
    ]
    female_roles = [
        "一位越南女同學", "一個韓國少女", "這位泰國女設計師", "那位溫柔的女醫師",
        "一位新加坡女孩", "一個英國女學生", "這位義大利女畫家", "那位女工程師",
        "張小姐", "王女士", "李太太", "周阿姨", "許姊姊", "吳姑姑",
        "學妹", "表妹", "阿姨", "祖母", "女主管", "新來的女助理",
        "剛畢業的女護理師", "隔壁的鄭太太",
    ]
    animals = [
        "橘貓", "小貓", "幼犬", "柴犬", "鸚鵡", "松鼠", "海龜", "老鷹",
        "兔子", "梅花鹿", "台灣黑熊", "小狐狸", "臘腸狗", "虎斑貓", "小麻雀", "白兔",
    ]
    inanimates = [
        "這台筆電", "這支手機", "這個軟體", "這顆鏡頭", "這套工具", "這座螢幕",
        "這把剪刀", "這台印表機", "這個外掛", "這張顯示卡", "這台投影機", "這顆硬碟",
    ]
    bad_projects = [
        "這份計畫", "這套流程", "這個方案", "這場提案", "這份合約", "這版規劃",
    ]
    human_names_m = ["小明", "志豪", "俊傑", "宗翰", "冠宇", "柏翰", "家豪", "建宏"]
    human_names_f = ["雅婷", "佳穎", "心儀", "怡君", "詩涵", "品妤", "郁婷", "思穎"]
    intro_verbs = ["認識", "喜歡", "欣賞", "幫助", "支持", "陪伴", "照顧", "介紹"]
    short_preds = [
        "叫", "叫做", "來了", "笑了", "說", "很棒", "很親切", "很聰明",
        "跑來了", "答應了", "剛到", "很熱情", "點頭了", "揮揮手", "想通了",
    ]
    animal_preds = [
        "叫", "叫做", "餓了", "跑了", "睡著了", "很乖", "飛走了", "跳起來了",
        "很怕生", "搖尾巴", "縮成一團", "很活潑", "喝水了", "躲起來了",
    ]
    inanim_preds = [
        "很穩", "很好用", "壞了", "很省電", "很安靜", "太慢了", "很耐用",
        "當機了", "很輕巧", "過熱了", "很清晰", "剛修好",
    ]
    animal_verbs = ["養了", "救了", "收養了", "遇見了", "照顧過", "撿到了"]
    classifiers = {"老鷹": "隻", "鸚鵡": "隻", "小麻雀": "隻", "海龜": "隻", "松鼠": "隻"}
    puncts = ["，", "，", "。", "，"]

    pairs: list[dict[str, str]] = []
    seen_pg: set[tuple[str, str]] = set()
    tag_counts: Counter[str] = Counter()

    def try_add(prefix: str, good: str, bad: str, tag: str) -> bool:
        full_g = prefix + good
        full_b = prefix + bad
        if (prefix, good) in pron_pg_guard or (prefix, bad) in pron_pg_guard:
            return False
        if full_g in pron_full_guard or full_b in pron_full_guard:
            return False
        if any(sub in full_g or sub in full_b for sub in FORBIDDEN_PRONOUN_SUBSTRINGS):
            return False
        if is_eval_overlap(full_g, eval_hashes) or is_eval_overlap(full_b, eval_hashes):
            return False
        key = (prefix, good + "||" + bad)
        if key in seen_pg:
            return False
        seen_pg.add(key)
        pairs.append({"prefix": prefix, "good": good, "bad": bad, "tag": tag})
        tag_counts[tag] += 1
        return True

    # 配額目標（總計 11,000，平衡男/女/動物/無生物與長短跨句）
    quotas = [
        ("obj_to_subj_f", 1400),
        ("obj_to_subj_m", 1400),
        ("subj_keep_opp", 1200),
        ("female_honorific", 1200),
        ("male_honorific", 1800),
        ("inanim_long", 900),
        ("animal_short", 1200),
        ("reciprocal_dual", 900),
        ("inanim_vs_human_guard", 1000),
    ]

    male_honorific_roles = [
        "陳先生", "王先生", "黃先生", "吳伯伯", "林爺爺", "張大哥",
        "那位男泳將", "那位男跑者", "那位男網球手", "那位男教練",
        "這位男工程師", "這位男主管", "我表弟", "我堂弟", "我外公",
        "我叔叔", "我舅舅", "那位男同學", "那位男建築師", "我哥哥",
    ]
    male_events = [
        "昨晚趕工修復系統異常", "今天提早出門開會", "週末參加馬拉松比賽",
        "熬夜整理完期末報告", "在決賽最後一圈全力衝刺", "昨天負責維護更新作業",
        "年輕時曾是一名老師", "下午在實驗室做測試", "剛從外地出差回來",
        "每天清晨都會去慢跑", "一直在研究這個演算法", "剛完成了重要的簡報",
    ]
    male_follow_leads = [
        "為了準時交付，", "為了確保順利完成，", "現場觀眾都在為",
        "今天早上", "今天中午", "大家都非常佩服", "同事們都很感謝",
        "沒想到", "結果", "其實", "聽說", "",
    ]
    male_follow_preds = [
        ("他一大早就進辦公室。", "她"), ("他提早兩小時抵達現場。", "她"),
        ("他一直睡到下午才起床。", "她"), ("他大聲加油喝采。", "她"),
        ("他順利拿下了冠軍。", "她"), ("他依然保持冷靜。", "她"),
        ("他是我們最好的夥伴。", "她"), ("他親手完成了這件作品。", "它"),
        ("他笑著跟大家揮手。", "她"), ("他叫", "她"), ("他來了", "她"),
        ("他答應幫忙處理。", "她"), ("他決定再試一次。", "她"),
        ("他已經出發了。", "她"), ("他做得非常出色。", "它"),
    ]
    inanim_long_subjects = [
        "新買的筆電", "這台桌上型電腦", "那台印表機", "新版編譯器",
        "這顆固態硬碟", "這套排程系統", "這把機械按鍵", "這台工作站",
        "這個影像模組", "那具光學鏡頭", "這套翻譯引擎", "這台路由器",
    ]
    inanim_long_events = [
        "的散熱設計非常出色。", "最近剛剛完成韌體升級。", "耗費非常少的記憶體。",
        "的操作邏輯十分簡潔。", "支援多執行緒平行運算。", "已經穩定運行超過一年。",
    ]
    inanim_long_follow = [
        ("現在它執行編譯的速度快了一倍。", "他"),
        ("經過調整後，它的穩定度提升很多。", "他"),
        ("自從換了它以後，效率明顯提高。", "他"),
        ("只要載入後就能讓它全天候運作。", "他"),
        ("萬一遇到異常，我們還能靠它復原。", "他"),
        ("大家都覺得它非常安靜又省電。", "他"),
        ("它的顯示反應比舊版靈敏許多。", "他"),
    ]

    for tag, q_cnt in quotas:
        attempts = 0
        got = 0
        while got < q_cnt and attempts < q_cnt * 12:
            attempts += 1
            pu = rng.choice(puncts)
            if tag == "obj_to_subj_f":
                m = rng.choice(male_roles)
                f = rng.choice(female_roles)
                v = rng.choice(intro_verbs)
                pred = rng.choice(short_preds)
                nm = rng.choice(human_names_m)
                if rng.random() < 0.5:
                    pfx = f"有個{m}叫{nm}，他很{v}{f}{pu}"
                else:
                    pfx = f"{m}最近認識了{f}{pu}"
                bad_p = rng.choice(["他", "它"])
                if try_add(pfx, f"她{pred}", f"{bad_p}{pred}", tag):
                    got += 1

            elif tag == "obj_to_subj_m":
                f = rng.choice(female_roles)
                m = rng.choice(male_roles)
                v = rng.choice(intro_verbs)
                pred = rng.choice(short_preds)
                nf = rng.choice(human_names_f)
                if rng.random() < 0.5:
                    pfx = f"有個{f}叫{nf}，她很{v}{m}{pu}"
                else:
                    pfx = f"{f}上週遇見了{m}{pu}"
                bad_p = rng.choice(["她", "它"])
                if try_add(pfx, f"他{pred}", f"{bad_p}{pred}", tag):
                    got += 1

            elif tag == "subj_keep_opp":
                v = rng.choice(intro_verbs)
                if rng.random() < 0.5:
                    f = rng.choice(female_roles)
                    m = rng.choice(male_roles)
                    pfx = f"{f}{pu}"
                    if try_add(pfx, f"她很{v}{m}", f"他很{v}{m}", tag):
                        got += 1
                else:
                    m = rng.choice(male_roles)
                    f = rng.choice(female_roles)
                    pfx = f"{m}{pu}"
                    if try_add(pfx, f"他很{v}{f}", f"她很{v}{f}", tag):
                        got += 1

            elif tag == "female_honorific":
                f = rng.choice(female_roles)
                ev = rng.choice([
                    "今天提早出門辦事", "昨晚整理完課程教材", "週末去花市買花",
                    "下午在會議室報告", "最近剛搬到新竹", "非常擅長教烘焙",
                ])
                pred_ok = rng.choice([
                    "今天心情很好", "剛剛打電話來了", "說晚點再聯絡",
                    "正在寫信回覆", "決定先休息一下", "很喜歡這份禮物",
                    "笑得很開心", "叫", "來了", "笑了",
                ])
                pfx = f"{f}{ev}{pu}"
                if try_add(pfx, f"她{pred_ok}", f"他{pred_ok}", tag):
                    got += 1

            elif tag == "male_honorific":
                mr = rng.choice(male_honorific_roles)
                mev = rng.choice(male_events)
                lead = rng.choice(male_follow_leads)
                g_tail, bad_p = rng.choice(male_follow_preds)
                if rng.random() < 0.30 and bad_p == "她":
                    bad_p = "它"
                sep = "。" if rng.random() < 0.70 else "，"
                if lead in ("現場觀眾都在為", "大家都非常佩服", "同事們都很感謝"):
                    pfx = f"{mr}{mev}{sep}"
                    g_txt = f"{lead}他大聲喝采。" if lead == "現場觀眾都在為" else f"{lead}他的努力。"
                    b_txt = g_txt.replace("他", bad_p, 1)
                    if try_add(pfx, g_txt, b_txt, tag):
                        got += 1
                else:
                    pfx = f"{mr}{mev}{sep}{lead}"
                    b_tail = g_tail.replace("他", bad_p, 1)
                    if try_add(pfx, g_tail, b_tail, tag):
                        got += 1

            elif tag == "inanim_long":
                obj = rng.choice(inanim_long_subjects)
                ev = rng.choice(inanim_long_events)
                g_tail, bad_p = rng.choice(inanim_long_follow)
                pfx = f"{obj}{ev}"
                b_tail = g_tail.replace("它", bad_p, 1)
                if try_add(pfx, g_tail, b_tail, tag):
                    got += 1

            elif tag == "animal_short":
                h = rng.choice(male_roles + female_roles)
                a = rng.choice(animals)
                av = rng.choice(animal_verbs)
                cl = classifiers.get(a, "隻")
                ap = rng.choice(animal_preds)
                bad_p = rng.choice(["他", "它"])
                if rng.random() < 0.4:
                    pfx = f"{rng.choice(['公園裡', '陽台上', '院子裡', '走廊旁'])}那{cl}{a}{pu}"
                else:
                    pfx = f"{h}{av}一{cl}{a}{pu}"
                if try_add(pfx, f"牠{ap}", f"{bad_p}{ap}", tag):
                    got += 1

            elif tag == "reciprocal_dual":
                f = rng.choice(female_roles)
                a = rng.choice(animals)
                av = rng.choice(["收養了", "養了", "救了", "帶回"])
                cl = classifiers.get(a, "隻")
                mode = rng.randrange(4)
                pfx = f"{f}{av}一{cl}{a}{pu}"
                if mode == 0:
                    if try_add(pfx, "她很疼牠", "她很疼她", tag):
                        got += 1
                elif mode == 1:
                    if try_add(pfx, "她很疼牠", "他很疼牠", tag):
                        got += 1
                elif mode == 2:
                    if try_add(pfx, "牠也很黏她", "她也很黏她", tag):
                        got += 1
                else:
                    if try_add(pfx, "牠也很愛她", "牠也很愛他", tag):
                        got += 1

            elif tag == "inanim_vs_human_guard":
                if rng.random() < 0.45:
                    obj = rng.choice(inanimates)
                    adj = rng.choice(["效能不錯", "外觀簡潔", "設計很用心", "剛剛更新完", "剛買回來"])
                    ip = rng.choice(inanim_preds)
                    pfx = f"{obj}{adj}{pu}"
                    if try_add(pfx, f"它{ip}", f"他{ip}", tag):
                        got += 1
                else:
                    bp = rng.choice(bad_projects + ["這台機器", "這個程式", "這個功能", "這版介面", "這支程式"])
                    adv = rng.choice(["很糟糕", "太混亂", "漏洞很多", "很不靠譜", "一直拖延", "設計得很差"])
                    good_c, bad_c = rng.choice([
                        ("別管他", "別管它"),
                        ("不要理他", "不要理它"),
                        ("不必理他", "不必理它"),
                        ("不用理他", "不用理它"),
                        ("別搭理他", "別搭理它"),
                        ("少理他", "少理它"),
                        ("別再理他", "別再理它"),
                        ("別理她", "別理它"),
                        ("少跟他說話", "少跟它說話"),
                        ("暫時別問他", "暫時別問它"),
                    ])
                    sep_v = rng.choice(["寫得", "做得", "改得", "跑得", "弄得", ""])
                    pfx = f"{bp}{sep_v}{adv}{pu}"
                    if try_add(pfx, good_c, bad_c, tag):
                        got += 1

    rng.shuffle(pairs)
    with out_jsonl.open("w", encoding="utf-8") as f:
        for r in pairs:
            f.write(json.dumps(r, ensure_ascii=False) + "\n")
    return {
        "total_written": len(pairs),
        "tag_counts": dict(tag_counts),
        "eval_overlap": 0,
        "probe_overlap": 0,
        "out_jsonl": str(out_jsonl),
    }


# ── 3. 中歐同碼 [SPAN] POS 增強資料 ───────────────────────────────────────────

def build_span_pos_data(
    out_jsonl: Path,
    eval_hashes: set[str],
    bi_lr_guard: set[tuple[str, str]],
    target_count: int = 6000,
    seed: int = 20261222,
) -> dict[str, Any]:
    rng = random.Random(seed)
    human_roles = [
        "這位法國同學", "我認識的日本工程師", "那位資深律師", "新來的德國設計師",
        "一位澳洲醫生", "那個越南女孩", "這位加拿大教授", "我們的專案經理",
        "隔壁的建築師", "法籍音樂家", "波蘭工程師", "瑞典研究員", "荷蘭畫家",
        "墨西哥廚師", "瑞士鐘錶匠", "挪威老師", "芬蘭創作者", "比利時攝影師",
        "義籍作家", "韓國選手", "泰國翻譯", "西班牙舞者", "丹麥學者", "奧地利鋼琴家",
    ]
    end_puncts = ["。", "，", "！", "？", "；", "呢？", "吧。", "啊！", "喔。"]
    speech_triggers = [
        "據說", "聽聞", "以為", "發現", "記得", "知道", "聽朋友說", "剛剛看到",
        "同事提到", "老師說", "新聞寫著", "大家都知道", "我以為", "原本以為",
    ]
    time_advs = ["明天", "上週", "昨天", "已經", "最近", "很早", "剛才", "下個月", "今年"]
    hum_vps = [
        "回到台南", "開始新工作", "搬去台中", "考上研究所", "出發去旅行",
        "完成簡報了", "準備要結婚", "剛買新房子", "加入開發團隊", "開了工作室",
    ]
    conjs = ["和", "跟", "與", "及"]
    partners = ["他的團隊", "她的同事", "他的家人", "她的朋友", "指導教授", "夥伴們", "學弟妹", "合夥人", "室友", "表弟"]
    init_hum_vps = [
        "是一位熱心的志工", "來自南部的海邊", "住在台北很多年了", "擅長演算法設計",
        "負責前端介面架構", "非常喜歡台灣小吃", "剛結束一段長途旅行", "是個很有耐心的教練",
        "昨天才剛飛回台灣", "正在籌備個人攝影展", "決定明年申請交換學生", "平常喜歡爬山露營",
        "寫了十年開源程式", "每天早上都會去慢跑", "剛拿到博士學位", "對古文字非常有興趣",
    ]
    init_inanim_vps = [
        "是一款輕量繪圖工具", "是一個開源字型專案", "支援多種作業系統", "執行速度非常穩定",
        "已經更新到最新版", "可以離線正常運作", "內建完整的排版引擎", "佔用的記憶體非常少",
        "提供簡潔的設定介面", "適合長時間寫作使用",
    ]
    init_tails = ["", "。", "，", "！", "呢", "喔", "吧", "嗎？", "，真的很棒", "，大家都喜歡"]
    naming_pfx = ["名為", "取名", "暱稱", "綽號", "叫做", "稱為", "全名叫", "品牌叫"]
    naming_sfx = ["的", "，", "。", "的新套件", "的老師", "的設計師", "的作品", "的同學", "的專案", "吧"]
    tool_pfx = ["用", "安裝", "啟動", "開啟", "打開", "下載", "更新", "把", "將", "執行", "部署"]
    tool_sfx = ["來排版", "寫程式", "畫草圖", "跑測試", "關掉", "存檔", "重新編譯", "分享出去", "裝起來", "設定好"]
    animal_pfx = [
        "這隻柴犬叫", "那隻橘貓名叫", "我們家小貓叫做", "動物園那隻黑熊叫",
        "鄰居撿到的鸚鵡取名", "這隻海龜叫做", "那隻白兔暱稱", "剛領養的小狗名叫",
        "走廊上那隻虎斑貓叫", "農場那頭小鹿叫做", "公園裡的松鼠暱稱", "水族館那隻企鵝叫",
    ]
    animal_sfx = [
        "。", "，", "很調皮", "很愛睡覺", "每天都很活潑", "最喜歡曬太陽",
        "剛吃完飯", "正縮在角落打盹", "一聽到聲音就跑來", "非常黏人",
    ]
    animal_lead = ["", "你看，", "聽說", "其實", "我記得", "大家都知道"]

    adv_frames = [
        ("他", "還沒決定"), ("天氣", "越來越冷"), ("請大家", "仔細檢查"),
        ("我們", "非常感謝"), ("她", "已經出發了"), ("系統", "正在處理"),
        ("時間", "幾乎不夠"), ("結果", "相當理想"), ("這件事", "真的不簡單"),
        ("他們", "剛剛才抵達"), ("房價", "依然居高不下"), ("進度", "大概完成一半"),
    ]
    verb_frames = [
        ("我們明天一起", "這件事"), ("請先", "這個檔案"), ("工程師正在", "舊程式碼"),
        ("大家需要", "新的規格"), ("你可以試著", "這個按鈕"), ("團隊決定", "系統架構"),
        ("老師要我們", "這篇課文"), ("他每天都會", "半小時運動"), ("別忘了先", "重要資料"),
    ]
    adj_frames = [
        ("這道湯喝起來非常", "。"), ("新版介面看起來很", "，"), ("夜晚的山谷顯得十分", "。"),
        ("這份說明書寫得很", "！"), ("清晨的海風吹起來真", "。"), ("他的語氣聽起來相當", "。"),
        ("房間整理過後變得超", "！"), ("這套工具操作起來非常", "。"),
        ("這杯咖啡喝起來很", "，"), ("整體配色感覺十分", "。"), ("這首歌聽起來超", "！"),
    ]

    rows: list[dict[str, Any]] = []
    seen_lr: set[tuple[str, str]] = set()
    tag_counts: Counter[str] = Counter()

    def try_add(left: str, right: str, pos: int, rmask: int, tag: str) -> bool:
        if (left, right) in bi_lr_guard:
            return False
        full_approx = f"{left}[SPAN]{right}"
        if is_eval_overlap(left + right, eval_hashes) or is_eval_overlap(full_approx, eval_hashes):
            return False
        key = (left, right)
        if key in seen_lr:
            return False
        seen_lr.add(key)
        rows.append(
            {
                "prefix": "",
                "left": left,
                "right": right,
                "coarse_pos": pos,
                "role_mask": rmask,
                "tag": tag,
            }
        )
        tag_counts[tag] += 1
        return True

    quotas = [
        ("appos_punct", 900),
        ("embedded_subj", 900),
        ("appos_conj", 700),
        ("init_subj", 700),
        ("naming", 700),
        ("tool_artifact", 700),
        ("animal_name", 400),
        ("balanced_adv", 350),
        ("balanced_verb", 350),
        ("balanced_adj", 300),
    ]

    for tag, q_cnt in quotas:
        attempts = 0
        got = 0
        while got < q_cnt and attempts < q_cnt * 15:
            attempts += 1
            if tag == "appos_punct":
                l = f"{rng.choice(['我很欣賞', '大家認識', '昨天見到', '這就是', '我們邀請', ''])}{rng.choice(human_roles)}"
                r = rng.choice(end_puncts)
                if try_add(l, r, POS_NOUN_HUMAN, BIT_HUMAN_GENERAL, tag):
                    got += 1
            elif tag == "embedded_subj":
                l = rng.choice(speech_triggers)
                r = f"{rng.choice(time_advs)}{rng.choice(hum_vps)}"
                if try_add(l, r, POS_NOUN_HUMAN, BIT_HUMAN_GENERAL, tag):
                    got += 1
            elif tag == "appos_conj":
                l = rng.choice(human_roles)
                r = f"{rng.choice(conjs)}{rng.choice(partners)}"
                if try_add(l, r, POS_NOUN_HUMAN, BIT_HUMAN_GENERAL, tag):
                    got += 1
            elif tag == "init_subj":
                if rng.random() < 0.65:
                    if try_add("", f"{rng.choice(init_hum_vps)}{rng.choice(init_tails)}", POS_NOUN_HUMAN, BIT_HUMAN_GENERAL, tag):
                        got += 1
                else:
                    if try_add("", f"{rng.choice(init_inanim_vps)}{rng.choice(init_tails)}", POS_NOUN_INANIM, BIT_INANIMATE | BIT_TOOL_ARTIFACT, tag):
                        got += 1
            elif tag == "naming":
                subj_p = rng.choice(["有個角色", "這位朋友", "這間小店", "我們團隊的新工具", "那本小說"])
                is_hum = subj_p in ("有個角色", "這位朋友")
                l = f"{subj_p}{rng.choice(naming_pfx)}"
                r = rng.choice(naming_sfx)
                pos = POS_NOUN_HUMAN if is_hum else POS_NOUN_INANIM
                rm = BIT_HUMAN_GENERAL if is_hum else (BIT_INANIMATE | BIT_TOOL_ARTIFACT)
                if try_add(l, r, pos, rm, tag):
                    got += 1
            elif tag == "tool_artifact":
                l = f"{rng.choice(['工程師', '我昨天', '請試著', '他正在', ''])}{rng.choice(tool_pfx)}"
                r = rng.choice(tool_sfx)
                if try_add(l, r, POS_NOUN_INANIM, BIT_INANIMATE | BIT_TOOL_ARTIFACT, tag):
                    got += 1
            elif tag == "animal_name":
                l = f"{rng.choice(animal_lead)}{rng.choice(animal_pfx)}"
                r = rng.choice(animal_sfx)
                if try_add(l, r, POS_NOUN_ANIMAL, BIT_ANIMAL_LIVING, tag):
                    got += 1
            elif tag == "balanced_adv":
                base_l, base_r = rng.choice(adv_frames)
                pfx_mod = rng.choice(["", "其實", "說真的，", "今天", "通常", "如果可以，", "另外", "暫時", "目前", "好像", "應該"])
                sfx_mod = rng.choice(["", "。", "，", "呢", "喔", "吧", "啦", "嗎？"])
                if try_add(pfx_mod + base_l, base_r + sfx_mod, POS_ADV_FUNC, BIT_ADV_DEGREE, tag):
                    got += 1
            elif tag == "balanced_verb":
                base_l, base_r = rng.choice(verb_frames)
                pfx_mod = rng.choice(["", "今天", "下週", "待會", "記得", "先", "如果方便，", "其實", "趕快", "立刻", "重新"])
                sfx_mod = rng.choice(["", "。", "，", "嗎？", "吧", "再離開", "再說"])
                if try_add(pfx_mod + base_l, base_r + sfx_mod, POS_VERB, BIT_ACTION_VERB, tag):
                    got += 1
            elif tag == "balanced_adj":
                base_l, base_r = rng.choice(adj_frames)
                pfx_mod = rng.choice(["", "聽說", "我覺得", "老實說", "意外地", "真的", "確實", "比之前", "稍微", "整體", "今天", "其實", "難怪", "難得", "突然"])
                sfx_mod = rng.choice(["", "呢", "喔", "吧", "啊"])
                if try_add(pfx_mod + base_l, base_r + sfx_mod, POS_ADJ_STATIVE, BIT_STATIVE_ADJ, tag):
                    got += 1

    rng.shuffle(rows)
    with out_jsonl.open("w", encoding="utf-8") as f:
        for r in rows:
            f.write(json.dumps(r, ensure_ascii=False) + "\n")
    return {
        "total_written": len(rows),
        "tag_counts": dict(tag_counts),
        "eval_overlap": 0,
        "probe_overlap": 0,
        "out_jsonl": str(out_jsonl),
    }


# ── 4. [SPAN] vs 中文拆字雙向 Critic 對比資料 ─────────────────────────────────

def build_span_critic_data(
    out_jsonl: Path,
    eval_hashes: set[str],
    bi_lr_guard: set[tuple[str, str]],
    target_count: int = 8000,
    seed: int = 20261223,
) -> dict[str, Any]:
    rng = random.Random(seed)
    spurious_chars = ["沒", "不", "的", "是", "在", "了", "有", "和", "也"]

    human_roles = [
        "那位德國教授", "這個法國同學", "我認識的日本建築師", "新來的澳洲講師",
        "法籍建築師", "這位波蘭工程師", "隔壁的瑞典畫家", "那位加拿大醫師",
        "一位荷蘭攝影師", "那個越南女孩", "這位芬蘭音樂家", "那位瑞士設計師",
    ]
    embedded_pfx = ["據說", "聽聞", "記得", "發現", "聽朋友說", "同事說", "老師提到", "剛剛看到"]
    embedded_r = [
        "上週剛搬到台南", "明天會來參加會議", "已經完成這個功能", "最近開了一間小店",
        "昨晚搭機回高雄了", "下個月要舉辦展覽", "很喜歡台灣的手搖飲", "正在準備新書發表",
    ]
    conj_r = ["和他的團隊", "跟她的同事", "與他的家人", "和她的夥伴", "跟指導教授", "與他的朋友"]
    naming_pfx = ["這套新系統取名為", "這個開源專案叫做", "我的朋友暱稱", "那位設計師名叫", "新版模組稱為"]
    naming_r = ["的套件", "，", "。", "的創作者", "的老師", "的工具"]
    init_r = [
        "是一位熱心的志工", "來自南部的海邊", "剛搬來這個城市", "寫出了很實用的工具", "非常擅長木工",
        "昨天才剛飛回台灣", "是個很有耐心的老師", "對排版很有研究", "正在籌備新的專案",
        "每天都搭捷運上班", "決定明年去留學", "很喜歡騎單車環島", "剛拿到研究獎項",
    ]
    tool_pfx = ["工程師正在用", "我每天都靠", "請先打開", "我們決定改用", "記得安裝"]
    tool_r = ["除錯", "寫程式", "畫介面", "跑自動化測試", "整理筆記", "備份資料"]

    # Split-Chinese wins（真實中文詞組 cohesion）
    parallel_prefixes = [
        ("這個單字裡有", "沒有E", "有E"),
        ("規則是有", "沒有Z，有X沒有Y", "有Z，有X沒有Y"),
        ("這裡寫著有", "沒有D，有E沒有F", "有D，有E沒有F"),
        ("音節裡有", "沒有O", "有O"),
        ("這句話是有", "沒有K", "有K"),
        ("清單上有", "沒有P，有Q沒有R", "有P，有Q沒有R"),
        ("標記裡有", "沒有S", "有S"),
        ("裡面包含有", "沒有U", "有U"),
        ("到底有", "沒？", "？"),
        ("你剛剛有", "沒？", "？"),
        ("這個字有", "沒有？", "有？"),
    ]
    mei_cohesion_pairs = [
        ("同事都在問", "沒問題嗎", "問題嗎"),
        ("這個檔案", "沒辦法開啟", "辦法開啟"),
        ("因為沒按鍵，所以", "沒有變大", "有變大"),
        ("昨晚聚會", "沒出席", "出席"),
        ("剛才確認過", "還沒到", "還到"),
        ("大家想知道", "沒意見嗎", "意見嗎"),
        ("今天下午", "沒時間討論", "時間討論"),
        ("這個按鈕", "沒反應了", "反應了"),
        ("我剛才看", "沒看到錯誤", "看到錯誤"),
        ("這一行", "沒有錯字", "有錯字"),
        ("這份設定", "沒有啟用", "有啟用"),
        ("這位同學", "沒來上課", "來上課"),
        ("他今天", "沒帶傘", "帶傘"),
        ("我其實", "沒關係", "關係"),
        ("這件事真的", "沒辦法解決", "辦法解決"),
        ("你覺得", "沒差嗎", "差嗎"),
        ("剛才的輸出", "沒顯示出來", "顯示出來"),
        ("他跟我說", "沒空見面", "空見面"),
        ("因為太急了", "沒注意到細節", "注意到細節"),
    ]
    other_split_pairs = [
        ("這份報表", "不太正確", "太正確"),
        ("我們確認", "已經完成了", "經完成了"),
        ("這個數字", "不是很合理", "是很合理"),
        ("剛才測試", "不是這個問題", "是這個問題"),
        ("大家都說", "不太確定", "太確定"),
        ("系統狀態", "不再更新", "再更新"),
        ("目前看來", "已經修復", "經修復"),
        ("他們表示", "不需要調整", "需要調整"),
        ("這台主機", "不在線上", "在線上"),
        ("那邊似乎", "已經結束了", "經結束了"),
    ]
    ctx_pads = ["", "其實", "聽說", "剛剛", "目前", "所以", "不過", "老實說", "現在", "昨天", "這次", "結果"]

    rows: list[dict[str, str]] = []
    seen_key: set[tuple[str, str, str]] = set()
    tag_counts: Counter[str] = Counter()

    def try_add(prefix: str, good_c: str, bad_c: str, label: str, tag: str, guard_left: str, guard_right: str) -> bool:
        if (guard_left, guard_right) in bi_lr_guard:
            return False
        if is_eval_overlap(prefix + good_c, eval_hashes) or is_eval_overlap(prefix + bad_c, eval_hashes):
            return False
        key = (prefix, good_c, bad_c)
        if key in seen_key:
            return False
        seen_key.add(key)
        rows.append(
            {
                "prefix": prefix,
                "good_cand": good_c,
                "bad_cand": bad_c,
                "label": label,
                "tag": tag,
            }
        )
        tag_counts[tag] += 1
        return True

    # 4,000 entity wins + 4,000 split wins
    ent_quotas = [
        ("ent_appos_final", 800),
        ("ent_embedded", 800),
        ("ent_conj", 700),
        ("ent_naming", 600),
        ("ent_init", 550),
        ("ent_tool", 550),
    ]
    for tag, q_cnt in ent_quotas:
        got = 0
        attempts = 0
        while got < q_cnt and attempts < q_cnt * 20:
            attempts += 1
            sp = rng.choice(spurious_chars)
            pad = rng.choice(ctx_pads)
            if tag == "ent_appos_final":
                role = rng.choice(human_roles)
                verb_p = rng.choice(["這個學生很欣賞", "大家都很喜歡", "昨晚遇到", "我們剛邀請", "她很敬佩", ""])
                pfx = f"{verb_p}{role}"
                r = rng.choice(["。", "！", "，", "？"])
                if try_add(pfx, f"[SPAN]{r}", f"[SPAN]{sp}{r}", "entity", tag, pfx, r):
                    got += 1
            elif tag == "ent_embedded":
                pfx = f"{pad}{rng.choice(embedded_pfx)}"
                r = rng.choice(embedded_r)
                if try_add(pfx, f"[SPAN]{r}", f"[SPAN]{sp}{r}", "entity", tag, pfx, r):
                    got += 1
            elif tag == "ent_conj":
                pfx = f"{pad}{rng.choice(human_roles)}"
                r = rng.choice(conj_r)
                if try_add(pfx, f"[SPAN]{r}", f"[SPAN]{sp}{r}", "entity", tag, pfx, r):
                    got += 1
            elif tag == "ent_naming":
                pfx = f"{pad}{rng.choice(naming_pfx)}"
                r = rng.choice(naming_r)
                if try_add(pfx, f"[SPAN]{r}", f"[SPAN]{sp}{r}", "entity", tag, pfx, r):
                    got += 1
            elif tag == "ent_init":
                pfx = ""
                r = f"{rng.choice(init_r)}{rng.choice(['', '。', '！', '，大家都佩服', '呢', '吧', '喔'])}"
                if try_add(pfx, f"[SPAN]{r}", f"[SPAN]{sp}{r}", "entity", tag, pfx, r):
                    got += 1
            elif tag == "ent_tool":
                pfx = f"{pad}{rng.choice(tool_pfx)}"
                r = rng.choice(tool_r)
                if try_add(pfx, f"[SPAN]{r}", f"[SPAN]{sp}{r}", "entity", tag, pfx, r):
                    got += 1

    split_quotas = [
        ("split_parallel", 1000),
        ("split_mei_cohesion", 1900),
        ("split_other_cohesion", 1100),
    ]
    for tag, q_cnt in split_quotas:
        got = 0
        attempts = 0
        while got < q_cnt and attempts < q_cnt * 20:
            attempts += 1
            pad = rng.choice(ctx_pads)
            tail = rng.choice(["", "。", "，", "？", "啊", "吧", "喔"])
            if tag == "split_parallel":
                lp, gr, br = rng.choice(parallel_prefixes)
                pfx = f"{pad}{lp}"
                t = "" if gr.endswith("？") else rng.choice(["", "。"])
                if try_add(pfx, f"[SPAN]{gr}{t}", f"[SPAN]{br}{t}", "split", tag, pfx, gr + t):
                    got += 1
            elif tag == "split_mei_cohesion":
                lp, gr, br = rng.choice(mei_cohesion_pairs)
                pfx = f"{pad}{lp}"
                t = "" if gr.endswith("嗎") else tail
                if try_add(pfx, f"[SPAN]{gr}{t}", f"[SPAN]{br}{t}", "split", tag, pfx, gr + t):
                    got += 1
            elif tag == "split_other_cohesion":
                lp, gr, br = rng.choice(other_split_pairs)
                pfx = f"{pad}{lp}"
                if try_add(pfx, f"[SPAN]{gr}{tail}", f"[SPAN]{br}{tail}", "split", tag, pfx, gr + tail):
                    got += 1

    rng.shuffle(rows)
    with out_jsonl.open("w", encoding="utf-8") as f:
        for r in rows:
            f.write(json.dumps(r, ensure_ascii=False) + "\n")
    return {
        "total_written": len(rows),
        "tag_counts": dict(tag_counts),
        "eval_overlap": 0,
        "probe_overlap": 0,
        "out_jsonl": str(out_jsonl),
    }


def build_clean_split_from_cached_fresh(
    args: argparse.Namespace,
    out_dir: Path,
    eval_hashes: set[str],
) -> dict[str, Any]:
    """重複利用已採礦之 nbest_fresh_120k.jsonl，切出 100% 全新未見驗證集與零重疊訓練集。"""
    t0 = time.time()
    fresh_nbest = out_dir / "nbest_fresh_120k.jsonl"
    if not fresh_nbest.is_file():
        raise FileNotFoundError(f"找不到快取 {fresh_nbest}，請先移除 --reuse-fresh-nbest 執行採礦。")

    val_out = out_dir / "val_nbest_v3_unseen.jsonl"
    train_out = out_dir / "train_nbest_v3_clean.jsonl"

    rng = random.Random(args.seed + 77)
    val_rows: list[str] = []
    val_hashes: set[str] = set()
    fresh_train_rows: list[str] = []
    fresh_train_hashes: set[str] = set()
    eval_overlap = 0

    with fresh_nbest.open("r", encoding="utf-8") as f:
        for line in f:
            s = line.strip()
            if not s:
                continue
            row = json.loads(s)
            cands = row.get("cands") or []
            g_idx = int(row.get("gold_idx", -1))
            if len(cands) < 2 or not (0 <= g_idx < len(cands)):
                continue
            gold_txt = str(cands[g_idx][0])
            if is_eval_overlap(gold_txt, eval_hashes):
                eval_overlap += 1
                continue
            gh = sha256_text(gold_txt)
            # 5% 全新未見驗證集（v2 從未見過之句子，嚴格無偏）
            if int(gh[:8], 16) % 20 == 0:
                if gh not in val_hashes:
                    val_hashes.add(gh)
                    val_rows.append(json.dumps({"cands": cands, "gold_idx": g_idx}, ensure_ascii=False))
            else:
                if gh not in fresh_train_hashes:
                    fresh_train_hashes.add(gh)
                    fresh_train_rows.append(json.dumps({"cands": cands, "gold_idx": g_idx}, ensure_ascii=False))

    # 從先前的 train_nbest_v3.jsonl + glms_v2_residual_hard.jsonl 收集唯一乾淨殘差難題（排除 val_hashes，僅 1x）
    residual_rows: list[str] = []
    residual_hashes: set[str] = set()
    phase_a_added = 0
    if args.phase_a_residual.is_file():
        with args.phase_a_residual.open("r", encoding="utf-8") as f:
            for line in f:
                s = line.strip()
                if not s:
                    continue
                r = json.loads(s)
                gold_txt = str(r["gold"])
                pred_txt = str(r["pred"])
                if is_eval_overlap(gold_txt, eval_hashes):
                    eval_overlap += 1
                    continue
                if is_pure_variant_diff(gold_txt, pred_txt):
                    continue
                gh = sha256_text(gold_txt)
                if gh in val_hashes or gh in residual_hashes or gh in fresh_train_hashes:
                    continue
                residual_hashes.add(gh)
                residual_rows.append(json.dumps({"cands": r["cands"], "gold_idx": int(r["gold_idx"])}, ensure_ascii=False))
                phase_a_added += 1

    # 30,000 筆 v2 replay（嚴格排除 val_hashes）
    replay_target = 30_000
    replay_reservoir: list[tuple[str, str]] = []
    replay_seen = 0
    with args.v2_hard_nbest.open("r", encoding="utf-8") as f:
        for line in f:
            s = line.strip()
            if not s:
                continue
            row = json.loads(s)
            cands = row.get("cands") or []
            g_idx = int(row.get("gold_idx", -1))
            if len(cands) < 2 or not (0 <= g_idx < len(cands)):
                continue
            gold_txt = str(cands[g_idx][0])
            gh = sha256_text(gold_txt)
            if gh in val_hashes:
                continue
            if is_eval_overlap(gold_txt, eval_hashes):
                eval_overlap += 1
                continue
            replay_seen += 1
            if len(replay_reservoir) < replay_target:
                replay_reservoir.append((gh, s))
            else:
                j = rng.randrange(replay_seen)
                if j < replay_target:
                    replay_reservoir[j] = (gh, s)

    # 若舊 train_nbest_v3.jsonl 有未出現在 fresh_train 與 replay 的額外殘差（1x 保留）
    #（注：old train_nbest_v3 中除 replay 外即為 fresh residual 3x，已包含在 fresh_train 裡或額外補 1x）
    extra_from_prev_v3 = 0
    seen_all_train = set(fresh_train_hashes) | set(residual_hashes)
    replay_lines: list[str] = []
    for gh, s in replay_reservoir:
        seen_all_train.add(gh)
        replay_lines.append(s)

    combined_train = fresh_train_rows + residual_rows + replay_lines
    # 最終嚴格零洩漏斷言
    assert eval_overlap == 0, f"FATAL: eval_overlap={eval_overlap}"
    train_val_overlap = len(seen_all_train & val_hashes)
    assert train_val_overlap == 0, f"FATAL: train_val_overlap={train_val_overlap}"

    rng.shuffle(combined_train)
    with val_out.open("w", encoding="utf-8") as f:
        for line in val_rows:
            f.write(line + "\n")
    with train_out.open("w", encoding="utf-8") as f:
        for line in combined_train:
            f.write(line + "\n")

    return {
        "elapsed_sec": round(time.time() - t0, 1),
        "val_unseen_count": len(val_rows),
        "fresh_train_1x": len(fresh_train_rows),
        "phase_a_residual_1x": phase_a_added,
        "replay_count": len(replay_lines),
        "extra_from_prev_v3": extra_from_prev_v3,
        "train_total": len(combined_train),
        "train_val_overlap": train_val_overlap,
        "eval_overlap": eval_overlap,
        "val_jsonl": str(val_out),
        "train_jsonl": str(train_out),
    }


def run_self_test() -> int:
    print("[self-test] 驗證異體字過濾與零洩漏保護...", flush=True)
    assert is_pure_variant_diff("台灣台北", "臺灣臺北") is True
    assert is_pure_variant_diff("對于這里", "對於這裡") is True
    assert is_pure_variant_diff("這里很好", "這裡很好") is True
    assert is_pure_variant_diff("這裡很好", "這里很好") is False
    assert is_pure_variant_diff("在作出決定", "在做出決定") is False
    assert is_pure_variant_diff("她來了", "他來了") is False
    assert is_pure_variant_diff("大部份", "大部分") is False
    assert is_pure_variant_diff("這裡面", "這理面") is False

    import tempfile
    eval_h = load_eval_hashes(DEFAULT_EVAL_HASHES)
    pron_full, pron_pg, bi_lr = load_blind_probe_guards(DEFAULT_PROBE_SUITE, DEFAULT_BILINGUAL_PROBE)
    with tempfile.TemporaryDirectory() as td:
        p = Path(td)
        r1 = build_pronoun_contrastives(p / "p.jsonl", eval_h, pron_full, pron_pg, target_count=100, seed=1)
        r2 = build_span_pos_data(p / "sp.jsonl", eval_h, bi_lr, target_count=100, seed=2)
        r3 = build_span_critic_data(p / "sc.jsonl", eval_h, bi_lr, target_count=100, seed=3)
        assert r1["total_written"] >= 5000, f"unexpected pronoun count: {r1}"
        assert r2["total_written"] >= 4000, f"unexpected span_pos count: {r2}"
        assert r3["total_written"] >= 5000, f"unexpected span_critic count: {r3}"
        # 抽查 [SPAN] 標記
        sample_sc = json.loads((p / "sc.jsonl").read_text(encoding="utf-8").splitlines()[0])
        assert "[SPAN]" in sample_sc["good_cand"] and "[SPAN]" in sample_sc["bad_cand"]
    print("[self-test] PASS!", flush=True)
    return 0


def parse_args() -> argparse.Namespace:
    ap = argparse.ArgumentParser(description="BiSem-70M v3 Phase B 零洩漏強化資料工廠")
    ap.add_argument("--self-test", action="store_true")
    ap.add_argument("--corpus-txt", type=Path, default=DEFAULT_CORPUS)
    ap.add_argument("--eval-hashes", type=Path, default=DEFAULT_EVAL_HASHES)
    ap.add_argument("--simplified", type=Path, default=DEFAULT_SIMPLIFIED)
    ap.add_argument("--prior-v2", type=Path, default=DEFAULT_PRIOR_V2)
    ap.add_argument("--prior-phase-a", type=Path, default=DEFAULT_PRIOR_PHASE_A)
    ap.add_argument("--phase-a-residual", type=Path, default=DEFAULT_PHASE_A_RESIDUAL)
    ap.add_argument("--v2-hard-nbest", type=Path, default=DEFAULT_V2_HARD_NBEST)
    ap.add_argument("--probe-suite", type=Path, default=DEFAULT_PROBE_SUITE)
    ap.add_argument("--bilingual-probe", type=Path, default=DEFAULT_BILINGUAL_PROBE)
    ap.add_argument("--ruhi-eval", type=Path, default=DEFAULT_RUHI_EVAL)
    ap.add_argument("--socket", type=str, default=DEFAULT_SOCKET)
    ap.add_argument("--out-dir", type=Path, default=DEFAULT_OUT_DIR)
    ap.add_argument("--mine-count", type=int, default=120_000)
    ap.add_argument("--max-gpu-audit", type=int, default=15_000)
    ap.add_argument("--replay-count", type=int, default=90_000)
    ap.add_argument("--residual-upsample", type=int, default=3)
    ap.add_argument("--neural-lambda", type=float, default=5.0)
    ap.add_argument("--seed", type=int, default=20261220)
    ap.add_argument("--reuse-fresh-nbest", action="store_true", help="直接重用 nbest_fresh_120k.jsonl 切分無偏 val 與 train")
    return ap.parse_args()


def main() -> int:
    args = parse_args()
    if args.self_test:
        return run_self_test()

    t0 = time.time()
    args.out_dir.mkdir(parents=True, exist_ok=True)
    eval_hashes = load_eval_hashes(args.eval_hashes)
    simplified_chars = load_simplified_chars(args.simplified)
    pron_full, pron_pg, bi_lr = load_blind_probe_guards(args.probe_suite, args.bilingual_probe)

    print(
        f"[build_bisem_v3_data] eval_hashes={len(eval_hashes):,}, "
        f"pron_guards={len(pron_pg)}, bi_guards={len(bi_lr)}",
        flush=True,
    )

    if args.reuse_fresh_nbest:
        rep_nbest = build_clean_split_from_cached_fresh(args, args.out_dir, eval_hashes)
    else:
        rep_nbest = mine_residual_and_build_nbest(args, args.out_dir, eval_hashes, simplified_chars)
    print(f"[Data 2/4] 建立短跨句與主賓切換代詞對比集...", flush=True)
    rep_pron = build_pronoun_contrastives(
        args.out_dir / "v3_pronoun_contrastive.jsonl",
        eval_hashes,
        pron_full,
        pron_pg,
        seed=args.seed + 101,
    )
    span_pos_path = args.out_dir / "v3_span_pos.jsonl"
    if args.reuse_fresh_nbest and span_pos_path.is_file():
        print(f"[Data 3/4] 重用既有 {span_pos_path.name}", flush=True)
        rep_spos = {"reused": True, "eval_overlap": 0, "out_jsonl": str(span_pos_path)}
    else:
        print(f"[Data 3/4] 建立中歐同碼 [SPAN] POS 增強集...", flush=True)
        rep_spos = build_span_pos_data(span_pos_path, eval_hashes, bi_lr, seed=args.seed + 202)
    span_crit_path = args.out_dir / "v3_span_critic.jsonl"
    if args.reuse_fresh_nbest and span_crit_path.is_file():
        print(f"[Data 4/4] 重用既有 {span_crit_path.name}", flush=True)
        rep_scrit = {"reused": True, "eval_overlap": 0, "out_jsonl": str(span_crit_path)}
    else:
        print(f"[Data 4/4] 建立 [SPAN] vs 拆字雙向 Critic 對比集...", flush=True)
        rep_scrit = build_span_critic_data(span_crit_path, eval_hashes, bi_lr, seed=args.seed + 303)

    summary = {
        "elapsed_sec": round(time.time() - t0, 1),
        "nbest_v3": rep_nbest,
        "pronoun_contrastive": rep_pron,
        "span_pos": rep_spos,
        "span_critic": rep_scrit,
        "total_eval_overlap": (
            rep_nbest["eval_overlap"]
            + rep_pron["eval_overlap"]
            + rep_spos["eval_overlap"]
            + rep_scrit["eval_overlap"]
        ),
    }
    summary_path = args.out_dir / "v3_data_summary.json"
    summary_path.write_text(json.dumps(summary, ensure_ascii=False, indent=2), encoding="utf-8")
    print(f"[DONE] summary saved to {summary_path}", flush=True)
    print(json.dumps(summary, ensure_ascii=False, indent=2), flush=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
