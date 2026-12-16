//! Unix / Linux / macOS 作業系統方言翻譯層 (`platform::unix`)

use std::path::{Path, PathBuf};
use std::process::Command;

use super::{GuiResourceUsage, TitlebarColorSpec};

pub fn attach_parent_console_if_gui_subsystem() {}

pub fn apply_window_border_color_rgb(_hwnd: isize, _border_rgb: [u8; 3]) -> bool {
    false
}

pub fn apply_titlebar_theme_with_border(_spec: TitlebarColorSpec, _border_rgb: Option<[u8; 3]>) {}

pub fn detect_system_dark_mode() -> Option<bool> {
    #[cfg(target_os = "macos")]
    {
        if let Ok(output) = Command::new("defaults")
            .args(["read", "-g", "AppleInterfaceStyle"])
            .output()
        {
            let text = String::from_utf8_lossy(&output.stdout);
            return Some(text.trim().eq_ignore_ascii_case("dark"));
        }
        return Some(false);
    }
    #[cfg(not(target_os = "macos"))]
    {
        if let Ok(out) = Command::new("gsettings")
            .args(["get", "org.gnome.desktop.interface", "color-scheme"])
            .output()
        {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout).to_ascii_lowercase();
                if s.contains("dark") {
                    return Some(true);
                }
                if s.contains("light") || s.contains("default") {
                    return Some(false);
                }
            }
        }
        if let Ok(out) = Command::new("gsettings")
            .args(["get", "org.gnome.desktop.interface", "gtk-theme"])
            .output()
        {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout).to_ascii_lowercase();
                if s.contains("dark") {
                    return Some(true);
                }
            }
        }
        if let Ok(gtk_theme) = std::env::var("GTK_THEME") {
            if gtk_theme.to_ascii_lowercase().contains("dark") {
                return Some(true);
            }
        }
        None
    }
}

pub fn detect_system_ui_language() -> &'static str {
    for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(raw) = std::env::var(var) {
            let low = raw.trim().to_ascii_lowercase();
            if low.starts_with("ja") {
                return "ja-JP";
            }
            if low.starts_with("ko") {
                return "ko-KR";
            }
            if low.starts_with("en") {
                return "en-US";
            }
            if low.starts_with("zh") {
                return "zh-TW";
            }
        }
    }
    "zh-TW"
}

pub fn open_url_or_path(target: &str) -> bool {
    #[cfg(target_os = "macos")]
    {
        Command::new("open").arg(target).spawn().is_ok()
    }
    #[cfg(not(target_os = "macos"))]
    {
        Command::new("xdg-open").arg(target).spawn().is_ok()
    }
}

pub fn open_text_file(path: &Path) -> bool {
    open_url_or_path(&path.to_string_lossy())
}

pub fn install_ime_processkey_guard() -> bool {
    true
}

pub fn app_config_dir(app_name: &str) -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            if !home.is_empty() {
                return Some(
                    PathBuf::from(home)
                        .join("Library")
                        .join("Application Support")
                        .join(app_name),
                );
            }
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
            if !xdg.is_empty() {
                return Some(PathBuf::from(xdg).join(app_name));
            }
        }
        if let Some(home) = std::env::var_os("HOME") {
            if !home.is_empty() {
                return Some(PathBuf::from(home).join(".config").join(app_name));
            }
        }
    }
    dirs::config_dir().map(|d| d.join(app_name))
}

pub fn ui_cjk_font_paths() -> &'static [&'static str] {
    &[
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansTC-Regular.otf",
        "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
        "/usr/share/fonts/truetype/arphic/uming.ttc",
        "/System/Library/Fonts/PingFang.ttc",
    ]
}

pub fn ui_symbol_font_paths() -> &'static [&'static str] {
    &[
        "/usr/share/fonts/truetype/noto/NotoSansSymbols2-Regular.ttf",
        "/usr/share/fonts/truetype/noto/NotoSansSymbols-Regular.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/System/Library/Fonts/Apple Symbols.ttf",
    ]
}

pub fn configure_background_command(_cmd: &mut Command) {}

pub fn shared_library_candidates(base_name: &str) -> Vec<String> {
    #[cfg(target_os = "macos")]
    {
        vec![
            format!("lib{base_name}.dylib"),
            format!("lib{base_name}.1.dylib"),
        ]
    }
    #[cfg(not(target_os = "macos"))]
    {
        vec![format!("lib{base_name}.so.1"), format!("lib{base_name}.so")]
    }
}

pub fn query_gui_resource_usage() -> GuiResourceUsage {
    GuiResourceUsage::default()
}
