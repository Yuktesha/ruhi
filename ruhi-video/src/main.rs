//! RuhI (如喜) 無頭多核心 16:9 4K 介紹影片 CLI 算繪器
//!
//! 嚴格遵行 `atg-video-cli-standards` / `ruDraw/docs/VIDEO_CLI_STANDARDS.md` 規範：
//! 1. 單次建立固定常駐工作執行緒池（預設 `(cores / 2).clamp(2, 8)`），絕不於影格迴圈中反覆生成執行緒。
//! 2. 純 CPU `tiny-skia` 光柵化＋主執行緒單次載入唯讀 `FontCatalog`，絕不觸碰 Win32 GDI／HWND。
//! 3. 每條工作執行緒專有單一可重用 `RenderScratch`＋有界緩衝區回收池（`sync_channel`＋`BTreeMap` 嚴格循序寫出）。
//! 4. 透過 `GetGuiResources` 即時輸出 `GDI=<n> USER=<m>` 並於逾越門檻（`> 500`）時安全中止管線。

mod gfx;
mod scenes;
mod text;

use scenes::{
    render_intro_frame_into, render_youtube_thumbnail_into, RenderScratch, DEFAULT_DURATION_SEC,
};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::Instant;
use text::FontCatalog;

#[derive(Debug, Clone)]
struct VideoCliConfig {
    out_path: PathBuf,
    thumbnail_path: Option<PathBuf>,
    width: u32,
    height: u32,
    custom_size: bool,
    fps: u32,
    duration_sec: f64,
    threads: usize,
    crf: u32,
    show_hud: bool,
}

impl Default for VideoCliConfig {
    fn default() -> Self {
        let cores = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(8);
        let safe_threads = (cores / 2).clamp(2, 8);
        Self {
            out_path: PathBuf::from("exports/RuhI_Intro_4K_60fps.mp4"),
            thumbnail_path: None,
            width: 3840,
            height: 2160,
            custom_size: false,
            fps: 60,
            duration_sec: DEFAULT_DURATION_SEC,
            threads: safe_threads,
            crf: 17,
            show_hud: true,
        }
    }
}

fn parse_args(args: &[String]) -> Result<VideoCliConfig, String> {
    let mut cfg = VideoCliConfig::default();
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--out" => {
                i += 1;
                let v = args.get(i).ok_or("缺少 --out 輸出檔案路徑")?;
                cfg.out_path = PathBuf::from(v);
            }
            "--thumbnail" => {
                i += 1;
                let v = args.get(i).ok_or("缺少 --thumbnail 輸出圖片路徑")?;
                cfg.thumbnail_path = Some(PathBuf::from(v));
            }
            "--width" => {
                i += 1;
                let v = args.get(i).ok_or("缺少 --width 數值")?;
                cfg.width = v.parse::<u32>().map_err(|_| format!("無效寬度: {v}"))?.max(160);
                cfg.custom_size = true;
            }
            "--height" => {
                i += 1;
                let v = args.get(i).ok_or("缺少 --height 數值")?;
                cfg.height = v.parse::<u32>().map_err(|_| format!("無效高度: {v}"))?.max(90);
                cfg.custom_size = true;
            }
            "--fps" => {
                i += 1;
                let v = args.get(i).ok_or("缺少 --fps 數值")?;
                cfg.fps = v.parse::<u32>().map_err(|_| format!("無效幀率: {v}"))?.clamp(1, 240);
            }
            "--duration" => {
                i += 1;
                let v = args.get(i).ok_or("缺少 --duration 秒數")?;
                cfg.duration_sec = v
                    .parse::<f64>()
                    .map_err(|_| format!("無效秒數: {v}"))?
                    .clamp(1.0, 600.0);
            }
            "--threads" => {
                i += 1;
                let v = args.get(i).ok_or("缺少 --threads 執行緒數")?;
                cfg.threads = v.parse::<usize>().map_err(|_| format!("無效執行緒數: {v}"))?.clamp(1, 32);
            }
            "--crf" => {
                i += 1;
                let v = args.get(i).ok_or("缺少 --crf 畫質參數")?;
                cfg.crf = v.parse::<u32>().map_err(|_| format!("無效 CRF: {v}"))?.min(51);
            }
            "--no-hud" => {
                cfg.show_hud = false;
            }
            "--help" | "-h" => {
                println!(
                    "用法: ruhi_video [--out exports/RuhI_Intro_4K_60fps.mp4] [--thumbnail exports/RuhI_YouTube_Thumbnail.png] [--width 3840] [--height 2160] [--fps 60] [--duration 48] [--threads N] [--crf 17] [--no-hud]"
                );
                std::process::exit(0);
            }
            other => return Err(format!("未知參數: {other}")),
        }
        i += 1;
    }
    if cfg.thumbnail_path.is_some() && !cfg.custom_size {
        cfg.width = 1920;
        cfg.height = 1080;
    }
    Ok(cfg)
}

/// 查詢目前程序的 Windows GDI / USER 物件數量，防止任何意外句柄洩漏耗盡桌面資源
#[cfg(target_os = "windows")]
pub fn query_gui_resource_counts() -> (u32, u32) {
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, GetGuiResources, GR_GDIOBJECTS, GR_USEROBJECTS,
    };
    unsafe {
        let proc = GetCurrentProcess();
        (
            GetGuiResources(proc, GR_GDIOBJECTS),
            GetGuiResources(proc, GR_USEROBJECTS),
        )
    }
}

#[cfg(not(target_os = "windows"))]
pub fn query_gui_resource_counts() -> (u32, u32) {
    (0, 0)
}

fn render_video(cfg: &VideoCliConfig) -> Result<(), String> {
    if cfg.width % 2 != 0 || cfg.height % 2 != 0 {
        return Err(format!(
            "影片寬高必須為偶數以符合 yuv420p 格式，目前為 {}x{}",
            cfg.width, cfg.height
        ));
    }
    if let Some(parent) = cfg.out_path.parent() {
        if !parent.as_os_str().is_empty() && !Path::new(parent).exists() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("建立輸出目錄失敗 ({}): {e}", parent.display()))?;
        }
    }

    let total_frames = ((cfg.duration_sec * cfg.fps as f64).round() as usize).max(1);
    let worker_count = cfg.threads.max(1);
    let frame_byte_len = (cfg.width as usize) * (cfg.height as usize) * 4;
    let pool_bufs = worker_count * 2 + 2;

    let (init_gdi, init_user) = query_gui_resource_counts();
    println!(
        "啟動 RuhI 4K 無頭介紹影片算繪: {}x{} @ {} fps, 總長 {:.1}s ({} 影格), threads={}, crf={} | 初始 GDI={} USER={}",
        cfg.width,
        cfg.height,
        cfg.fps,
        cfg.duration_sec,
        total_frames,
        worker_count,
        cfg.crf,
        init_gdi,
        init_user
    );

    // 單次於主執行緒載入系統字型目錄，跨背景執行緒唯讀共享
    let t_start = Instant::now();
    let catalog = FontCatalog::new();

    let size_arg = format!("{}x{}", cfg.width, cfg.height);
    let fps_arg = cfg.fps.to_string();
    let crf_arg = cfg.crf.to_string();
    let mut ffmpeg_cmd = Command::new("ffmpeg");
    ffmpeg_cmd
        .args([
            "-y",
            "-f",
            "rawvideo",
            "-pixel_format",
            "rgba",
            "-video_size",
            &size_arg,
            "-framerate",
            &fps_arg,
            "-i",
            "-",
            "-threads",
            "4",
            "-c:v",
            "libx264",
            "-preset",
            "medium",
            "-crf",
            &crf_arg,
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
        ])
        .arg(&cfg.out_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW (0x08000000)：隱藏編碼器附帶主控台黑窗
        ffmpeg_cmd.creation_flags(0x0800_0000);
    }

    let mut child = ffmpeg_cmd
        .spawn()
        .map_err(|e| format!("啟動 ffmpeg 失敗（請確認系統 PATH 已安裝 ffmpeg）: {e}"))?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| "無法取得 ffmpeg stdin 管線".to_string())?;

    // 有限循環緩衝區回收池
    let (free_tx, free_rx) = mpsc::sync_channel::<Vec<u8>>(pool_bufs);
    for _ in 0..pool_bufs {
        let _ = free_tx.send(vec![0u8; frame_byte_len]);
    }
    let (done_tx, done_rx) = mpsc::sync_channel::<(usize, Vec<u8>)>(pool_bufs);
    let free_rx_shared = std::sync::Mutex::new(free_rx);
    let next_idx = AtomicUsize::new(0);
    let abort_flag = AtomicBool::new(false);
    let report_step = (total_frames / 10).max(1);
    let mut write_err: Option<String> = None;

    std::thread::scope(|s| {
        for _ in 0..worker_count {
            let cat_ref = &catalog;
            let done_tx_w = done_tx.clone();
            let free_rx_ref = &free_rx_shared;
            let next_ref = &next_idx;
            let abort_ref = &abort_flag;
            let w = cfg.width;
            let h = cfg.height;
            let dur = cfg.duration_sec;
            let show_hud = cfg.show_hud;
            s.spawn(move || {
                let mut scratch = RenderScratch::new(w, h);
                loop {
                    if abort_ref.load(Ordering::Relaxed) {
                        break;
                    }
                    let f_idx = next_ref.fetch_add(1, Ordering::Relaxed);
                    if f_idx >= total_frames {
                        break;
                    }
                    let mut buf = {
                        let rx = free_rx_ref.lock().unwrap();
                        match rx.recv() {
                            Ok(b) => b,
                            Err(_) => break,
                        }
                    };
                    render_intro_frame_into(
                        f_idx,
                        total_frames,
                        dur,
                        show_hud,
                        cat_ref,
                        &mut scratch,
                        &mut buf,
                    );
                    if done_tx_w.send((f_idx, buf)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(done_tx);

        let mut pending: BTreeMap<usize, Vec<u8>> = BTreeMap::new();
        let mut expected = 0usize;
        let mut next_report = report_step;

        while expected < total_frames {
            let Ok((f_idx, buf)) = done_rx.recv() else {
                break;
            };
            pending.insert(f_idx, buf);
            while let Some(frame_bytes) = pending.remove(&expected) {
                if let Err(e) = stdin.write_all(&frame_bytes) {
                    write_err = Some(format!("寫入 ffmpeg 影格資料失敗: {e}"));
                    abort_flag.store(true, Ordering::Relaxed);
                    break;
                }
                let _ = free_tx.send(frame_bytes);
                expected += 1;

                let (cur_gdi, cur_user) = query_gui_resource_counts();
                if cur_gdi > 500 || cur_user > 500 {
                    write_err = Some(format!(
                        "GDI/USER 資源防護觸發 (GDI={cur_gdi}, USER={cur_user})，已安全中止算繪以保護桌面環境"
                    ));
                    abort_flag.store(true, Ordering::Relaxed);
                    break;
                }

                if expected >= next_report || expected == total_frames {
                    let pct = (expected as f64 / total_frames as f64) * 100.0;
                    let elapsed = t_start.elapsed().as_secs_f64().max(1e-6);
                    println!(
                        "  進度 {:5.1}% ({}/{}) | {:.1}s ({:.1} fps) | GDI={} USER={}",
                        pct,
                        expected,
                        total_frames,
                        elapsed,
                        expected as f64 / elapsed,
                        cur_gdi,
                        cur_user
                    );
                    next_report = (next_report + report_step).min(total_frames + 1);
                }
            }
            if write_err.is_some() {
                break;
            }
        }
        drop(free_tx);
    });

    drop(stdin);
    let status = child
        .wait()
        .map_err(|e| format!("等待 ffmpeg 結束失敗: {e}"))?;
    if let Some(err) = write_err {
        return Err(err);
    }
    if !status.success() {
        return Err(format!("ffmpeg 編碼異常結束，代碼: {:?}", status.code()));
    }
    let (end_gdi, end_user) = query_gui_resource_counts();
    println!(
        "RuhI 4K 介紹影片算繪與編碼完成: {} (總耗時 {:.2}s, 結束 GDI={} USER={})",
        cfg.out_path.display(),
        t_start.elapsed().as_secs_f64(),
        end_gdi,
        end_user
    );
    Ok(())
}

fn render_thumbnail(path: &Path, width: u32, height: u32) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() && !parent.exists() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("建立封面輸出目錄失敗 ({}): {e}", parent.display()))?;
        }
    }
    let (init_gdi, init_user) = query_gui_resource_counts();
    let t_start = Instant::now();
    let catalog = FontCatalog::new();
    let mut scratch = RenderScratch::new(width, height);
    render_youtube_thumbnail_into(&catalog, &mut scratch);
    scratch
        .work_pm
        .save_png(path)
        .map_err(|e| format!("儲存 YouTube 封面 PNG 失敗 ({}): {e}", path.display()))?;
    let bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let (end_gdi, end_user) = query_gui_resource_counts();
    println!(
        "RuhI YouTube 16:9 封面算繪完成: {} ({}x{}, {} bytes, 耗時 {:.2}s | GDI {}->{}, USER {}->{})",
        path.display(),
        width,
        height,
        bytes,
        t_start.elapsed().as_secs_f64(),
        init_gdi,
        end_gdi,
        init_user,
        end_user
    );
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cfg = match parse_args(&args) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("參數解析錯誤: {e}");
            std::process::exit(2);
        }
    };
    if let Some(thumb_path) = &cfg.thumbnail_path {
        if let Err(e) = render_thumbnail(thumb_path, cfg.width, cfg.height) {
            eprintln!("封面算繪失敗: {e}");
            std::process::exit(1);
        }
        return;
    }
    if let Err(e) = render_video(&cfg) {
        eprintln!("影片算繪失敗: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ruhi_video_all_six_acts_and_zero_gdi_growth() {
        let catalog = FontCatalog::new();
        let w = 320u32;
        let h = 180u32;
        let total = 288usize;
        let mut scratch = RenderScratch::new(w, h);
        let mut out = vec![0u8; (w * h * 4) as usize];

        let (gdi_before, user_before) = query_gui_resource_counts();
        // 每幕取代表影格（橫跨全部 6 幕）
        for f_idx in [18usize, 63, 117, 174, 225, 273] {
            render_intro_frame_into(
                f_idx,
                total,
                DEFAULT_DURATION_SEC,
                true,
                &catalog,
                &mut scratch,
                &mut out,
            );
            assert_eq!(out.len(), (w * h * 4) as usize);
            let lit = out
                .chunks_exact(4)
                .filter(|px| px[0] > 28 || px[1] > 28 || px[2] > 28)
                .count();
            assert!(
                lit > 250,
                "frame {f_idx} 應產出明確前景向量幾何與文字像素，實測僅得 {lit}"
            );
        }
        let (gdi_after, user_after) = query_gui_resource_counts();
        assert!(
            gdi_after <= gdi_before + 2 && user_after <= user_before + 2,
            "無頭影片算繪絕不得洩漏 Win32 GDI/USER 控制代碼：before=({gdi_before},{user_before}), after=({gdi_after},{user_after})"
        );
    }

    #[test]
    fn test_youtube_thumbnail_render_and_zero_gdi_growth() {
        let catalog = FontCatalog::new();
        let w = 1280u32;
        let h = 720u32;
        let mut scratch = RenderScratch::new(w, h);
        let (gdi_before, user_before) = query_gui_resource_counts();
        render_youtube_thumbnail_into(&catalog, &mut scratch);
        let lit = scratch
            .work_pm
            .data()
            .chunks_exact(4)
            .filter(|px| px[0] > 32 || px[1] > 32 || px[2] > 32)
            .count();
        assert!(
            lit > 20_000,
            "YouTube 16:9 封面應包含完整高對比主標與向量圖素，實測僅得 {lit}"
        );
        let (gdi_after, user_after) = query_gui_resource_counts();
        assert!(
            gdi_after <= gdi_before + 2 && user_after <= user_before + 2,
            "封面算繪不得洩漏 Win32 GDI/USER 控制代碼：before=({gdi_before},{user_before}), after=({gdi_after},{user_after})"
        );
    }
}
