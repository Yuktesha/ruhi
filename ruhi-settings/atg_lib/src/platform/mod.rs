//! 跨平台作業系統抽象層與方言翻譯層 (`platform`)
//!
//! 集中隔離所有與作業系統方言（Windows Win32 / DWM / APPDATA vs Unix / Linux XDG / macOS）相關的實作細節，
//! 讓上層應用程式（如 `ruDraw`、`ruFont`、`ruTrace` 等）得以單純透過語意化抽象介面運作，
//! 無須在業務邏輯與 UI 模組中散落 `#[cfg(target_os = ...)]` 或直接呼叫系統 API。

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
use windows as backend;

#[cfg(not(target_os = "windows"))]
mod unix;
#[cfg(not(target_os = "windows"))]
use unix as backend;

/// 頂層視窗標題列主題色彩規格（RGB 順序，由翻譯層轉為各 OS 原生格式）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TitlebarColorSpec {
    pub dark_mode: bool,
    pub caption_rgb: [u8; 3],
    pub text_rgb: [u8; 3],
}

/// 圖形介面資源控制代碼使用量快照（Windows 回傳 GDI / USER 物件計數；其他平台回傳 0）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GuiResourceUsage {
    pub gdi_objects: u32,
    pub user_objects: u32,
}

/// 當 Windows IME/TSF 已攔截並消費按鍵時，作業系統會送出 `wParam = VK_PROCESSKEY (0xE5)`，
/// 但保留 `lParam` 位元 `16..=24` 的硬體掃描碼與擴充鍵旗標。清除該掃描碼欄位可防止上層視窗框架
/// 以實體掃描碼將已被輸入法吃掉的游標／編輯鍵復活為快捷鍵，同時保留 `WM_IME_COMPOSITION` 與 `WM_CHAR`。
pub fn mask_vk_processkey_lparam(wparam: usize, lparam: isize) -> isize {
    const VK_PROCESSKEY: usize = 0xE5;
    const SCANCODE_AND_EXTENDED_MASK: isize = 0x01FF_0000;
    if (wparam & 0xFFFF) == VK_PROCESSKEY {
        lparam & !SCANCODE_AND_EXTENDED_MASK
    } else {
        lparam
    }
}

/// 跨平台字型家族語意翻譯表：將 Windows / Linux / macOS 常見別名雙向映射至對等字型回退鏈。
/// 未命中特定語意群組時回傳空 `Vec`，交由呼叫端通用回退鏈接手。
pub fn font_family_fallback_chain(requested: &str) -> Vec<&'static str> {
    let norm = requested.trim().to_ascii_lowercase();
    match norm.as_str() {
        "microsoft jhenghei"
        | "microsoft jhenghei ui"
        | "微軟正黑體"
        | "noto sans cjk tc"
        | "noto sans tc"
        | "wenquanyi micro hei"
        | "source han sans tc"
        | "pingfang tc"
        | "sans-cjk" => vec![
            "Microsoft JhengHei",
            "Microsoft JhengHei UI",
            "Noto Sans CJK TC",
            "Noto Sans TC",
            "WenQuanYi Micro Hei",
            "Source Han Sans TC",
            "PingFang TC",
            "Segoe UI",
            "DejaVu Sans",
            "Arial",
        ],
        "mingliu"
        | "pmingliu"
        | "新細明體"
        | "細明體"
        | "noto serif cjk tc"
        | "noto serif tc"
        | "source han serif tc"
        | "ar pl uming tw"
        | "serif-cjk" => vec![
            "MingLiU",
            "PMingLiU",
            "Noto Serif CJK TC",
            "Noto Serif TC",
            "Source Han Serif TC",
            "AR PL UMing TW",
            "Songti TC",
            "Georgia",
            "DejaVu Serif",
        ],
        "dfkai-sb"
        | "標楷體"
        | "biaukai"
        | "ar pl ukai tw"
        | "ar pl ukai cn"
        | "cwtexkai"
        | "kaiti tc"
        | "kai-cjk" => vec![
            "DFKai-SB",
            "BiauKai",
            "AR PL UKai TW",
            "AR PL UKai CN",
            "cwTeXKai",
            "Kaiti TC",
            "Noto Serif CJK TC",
        ],
        "segoe ui" | "arial" | "helvetica" | "ubuntu" | "noto sans" | "dejavu sans" => vec![
            "Segoe UI",
            "Ubuntu",
            "Noto Sans",
            "DejaVu Sans",
            "Arial",
            "Liberation Sans",
        ],
        "consolas"
        | "cascadia mono"
        | "jetbrains mono"
        | "dejavu sans mono"
        | "ubuntu mono"
        | "monospace" => vec![
            "Consolas",
            "Cascadia Mono",
            "DejaVu Sans Mono",
            "Ubuntu Mono",
            "Liberation Mono",
            "Noto Sans Mono",
        ],
        _ => Vec::new(),
    }
}

/// 若執行於 Windows GUI 子系統且為 Release CLI 模式，自動附掛父終端機以輸出文字。
pub fn attach_parent_console_if_gui_subsystem() {
    backend::attach_parent_console_if_gui_subsystem();
}

/// 將語意標題列主題套用至目前前景頂層視窗（Windows DWM 沉浸深淺色；Unix 為無操作）。
pub fn apply_titlebar_theme(spec: TitlebarColorSpec) {
    apply_titlebar_theme_with_border(spec, None);
}

/// 將語意標題列主題與選用外框色彩（Win11 `DWMWA_BORDER_COLOR = 34`）套用至目前前景頂層視窗。
pub fn apply_titlebar_theme_with_border(spec: TitlebarColorSpec, border_rgb: Option<[u8; 3]>) {
    backend::apply_titlebar_theme_with_border(spec, border_rgb);
}

/// 為指定原生視窗控制代碼（`HWND`）套用邊框色彩（Win11 `DWMWA_BORDER_COLOR = 34`；Unix 回傳 `false`）。
pub fn apply_window_border_color_rgb(hwnd: isize, border_rgb: [u8; 3]) -> bool {
    backend::apply_window_border_color_rgb(hwnd, border_rgb)
}

/// 偵測作業系統目前是否偏好深色模式；若無法判斷回傳 `None`。
pub fn detect_system_dark_mode() -> Option<bool> {
    backend::detect_system_dark_mode()
}

/// 偵測作業系統介面慣用語言代碼（如 `"zh-TW"`、`"en-US"`、`"ja-JP"`、`"ko-KR"`）。
pub fn detect_system_ui_language() -> &'static str {
    backend::detect_system_ui_language()
}

/// 跨平台原子寫入文字檔：先建立父目錄，寫入同目錄臨時檔後進行覆寫更名，避免寫到一半崩潰毀損設定。
pub fn atomic_write_text(path: &Path, content: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file");
    let tmp_name = format!(".{file_name}.{}.{}.tmp", std::process::id(), nanos);
    let tmp_path = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| p.join(&tmp_name))
        .unwrap_or_else(|| PathBuf::from(&tmp_name));

    if let Err(err) = std::fs::write(&tmp_path, content.as_bytes()) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err);
    }

    match std::fs::rename(&tmp_path, path) {
        Ok(()) => Ok(()),
        Err(rename_err) => {
            #[cfg(target_os = "windows")]
            {
                if std::fs::write(path, content.as_bytes()).is_ok() {
                    let _ = std::fs::remove_file(&tmp_path);
                    return Ok(());
                }
            }
            let _ = std::fs::remove_file(&tmp_path);
            Err(rename_err)
        }
    }
}

/// 以作業系統原生殼層開啟網址、檔案或資料夾（Windows `ShellExecuteW`；macOS `open`；Linux `xdg-open`）。
pub fn open_url_or_path(target: &str) -> bool {
    let trimmed = target.trim();
    if trimmed.is_empty() {
        return false;
    }
    backend::open_url_or_path(trimmed)
}

/// 以作業系統慣用純文字編輯器或預設應用開啟文字檔（Windows 優先 `notepad.exe`；Unix 委派 `open_url_or_path`）。
pub fn open_text_file(path: &Path) -> bool {
    backend::open_text_file(path)
}

/// 純 Rust 掃描 `PATH` 環境變數尋找可執行檔（免啟動 `which` / `where.exe` 子程序）。
pub fn find_executable_in_path(program: &str) -> Option<PathBuf> {
    let trimmed = program.trim();
    if trimmed.is_empty() {
        return None;
    }
    let candidate = Path::new(trimmed);
    if candidate.components().count() > 1 || candidate.is_absolute() {
        return is_executable_file(candidate).then(|| candidate.to_path_buf());
    }
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        #[cfg(target_os = "windows")]
        {
            if candidate.extension().is_some() {
                let p = dir.join(trimmed);
                if p.is_file() {
                    return Some(p);
                }
            } else {
                for ext in ["", ".exe", ".cmd", ".bat"] {
                    let p = dir.join(format!("{trimmed}{ext}"));
                    if p.is_file() {
                        return Some(p);
                    }
                }
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            let p = dir.join(trimmed);
            if is_executable_file(&p) {
                return Some(p);
            }
        }
    }
    None
}

fn is_executable_file(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path)
            .map(|m| (m.permissions().mode() & 0o111) != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// 安裝目前執行緒之輸入法按鍵守衛（Windows Subclass `VK_PROCESSKEY`；Unix 回傳 `true`）。
pub fn install_ime_processkey_guard() -> bool {
    backend::install_ime_processkey_guard()
}

/// 取得符合各平台慣例之應用程式設定目錄（Windows：`%APPDATA%/<app>`；Linux：`XDG_CONFIG_HOME` / `~/.config/<app>`；macOS：`~/Library/Application Support/<app>`）。
pub fn app_config_dir(app_name: &str) -> Option<PathBuf> {
    backend::app_config_dir(app_name)
}

/// 取得符合各平台慣例之應用程式設定檔完整路徑。
pub fn app_config_file(app_name: &str, file_name: &str) -> Option<PathBuf> {
    app_config_dir(app_name).map(|dir| dir.join(file_name))
}

/// 取得目前作業系統預設 UI 繁體中文字型檔案候選路徑清單。
pub fn ui_cjk_font_paths() -> &'static [&'static str] {
    backend::ui_cjk_font_paths()
}

/// 取得目前作業系統預設 UI 幾何與符號字型檔案候選路徑清單。
pub fn ui_symbol_font_paths() -> &'static [&'static str] {
    backend::ui_symbol_font_paths()
}

/// 建立適合背景無閃窗執行的外部命令（Windows 自動附加 `CREATE_NO_WINDOW`）。
pub fn background_command(program: &str) -> Command {
    let mut cmd = Command::new(program);
    configure_background_command(&mut cmd);
    cmd
}

/// 為既有的 `Command` 套用背景無閃窗執行旗標（Windows 附加 `CREATE_NO_WINDOW`；Unix 無操作）。
pub fn configure_background_command(cmd: &mut Command) {
    backend::configure_background_command(cmd);
}

/// 依基底函式庫名稱產生當前平台動態連結庫候選檔名（`.dll` / `.so` / `.dylib`）。
pub fn shared_library_candidates(base_name: &str) -> Vec<String> {
    backend::shared_library_candidates(base_name)
}

/// 查詢目前程序的圖形資源控制代碼使用量（用於壓測或資源洩漏監控）。
pub fn query_gui_resource_usage() -> GuiResourceUsage {
    backend::query_gui_resource_usage()
}

/// 註冊桌面應用程式圖示與 `.desktop` 項目（Linux 寫入 XDG 目錄，非 Linux 平台為零成本空操作）。
#[allow(unexpected_cfgs)]
#[cfg(feature = "svg_logo")]
pub fn register_desktop_app_icon(
    spec: &crate::logo_engine::LinuxDesktopIconSpec<'_>,
) -> Result<PathBuf, String> {
    crate::logo_engine::ensure_linux_desktop_icon(spec)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mask_vk_processkey_lparam_only_masks_processkey() {
        let raw_lparam: isize = 0x014D_0001;
        let masked = mask_vk_processkey_lparam(0x00E5, raw_lparam);
        assert_eq!(masked, 0x0000_0001);

        let normal = mask_vk_processkey_lparam(0x0027, raw_lparam);
        assert_eq!(normal, raw_lparam);
    }

    #[test]
    fn test_font_family_fallback_chain_bidirectional_aliases() {
        let win_to_all = font_family_fallback_chain("Microsoft JhengHei");
        assert!(win_to_all.contains(&"Noto Sans CJK TC"));
        assert!(win_to_all.contains(&"Microsoft JhengHei"));

        let linux_to_all = font_family_fallback_chain("noto sans cjk tc");
        assert!(linux_to_all.contains(&"Microsoft JhengHei"));

        let serif = font_family_fallback_chain("MingLiU");
        assert!(serif.contains(&"Noto Serif CJK TC"));

        let kai = font_family_fallback_chain("標楷體");
        assert!(kai.contains(&"DFKai-SB"));
        assert!(kai.contains(&"AR PL UKai TW"));

        let mono = font_family_fallback_chain("Consolas");
        assert!(mono.contains(&"DejaVu Sans Mono"));

        assert!(font_family_fallback_chain("TotallyCustomFontXYZ").is_empty());
    }

    #[test]
    fn test_platform_paths_fonts_commands_and_shared_libs() {
        let cfg = app_config_file("ruDraw", "ransom_cut_styles.json")
            .expect("platform config path should resolve");
        assert!(cfg.ends_with("ruDraw/ransom_cut_styles.json") || cfg.ends_with(r"ruDraw\ransom_cut_styles.json"));

        assert!(!ui_cjk_font_paths().is_empty());
        assert!(!ui_symbol_font_paths().is_empty());

        let libs = shared_library_candidates("espeak-ng");
        assert!(!libs.is_empty());
        #[cfg(target_os = "windows")]
        assert!(libs.iter().any(|s| s.ends_with(".dll")));
        #[cfg(target_os = "linux")]
        assert!(libs.iter().any(|s| s.contains(".so")));

        let _cmd = background_command("echo");
        let _usage = query_gui_resource_usage();
    }

    #[test]
    fn test_atomic_write_text_find_exec_and_system_queries() {
        let dir = std::env::temp_dir().join(format!(
            "atg_platform_test_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("nested").join("cfg.json");

        atomic_write_text(&file, "{\"v\":1}").expect("initial atomic write");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{\"v\":1}");
        atomic_write_text(&file, "{\"v\":2}").expect("overwrite atomic write");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{\"v\":2}");
        let _ = std::fs::remove_dir_all(&dir);

        let lang = detect_system_ui_language();
        assert!(matches!(lang, "zh-TW" | "en-US" | "ja-JP" | "ko-KR"));
        let _dark = detect_system_dark_mode();

        #[cfg(unix)]
        assert!(find_executable_in_path("sh").is_some());
        assert!(find_executable_in_path("__nonexistent_ruhos_bin_xyz__").is_none());
    }
}
