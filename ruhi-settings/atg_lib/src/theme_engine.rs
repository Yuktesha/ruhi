//! # `theme_engine` — 深度系統布景主題與暗黑模式動態換膚引擎
//!
//! 對應 Python 版 `_lib/theme_engine.py`，提供：
//! 1. **語意調色盤 (`SemanticPalette`)**：「專業暗色 (`StudioDark`)」與「溫潤宣紙淺色 (`RicePaperLight`)」雙標準調色盤。
//! 2. **Windows 登錄檔即時探測**：透過 Win32 Registry API 讀取 `AppsUseLightTheme` 與 `DWM\AccentColor`，毫秒級零子程序開銷。
//! 3. **HSL 色彩空間動態微調 (`adjust_hsl`)**：自動由系統強調色推導懸停色 (`accent_hover`) 與選取底色 (`bg_selected`)。
//! 4. **Windows 10/11 DWM 沉浸式標題列 (`apply_win32_dwm_titlebar`)**：
//!    - 透過 `GetAncestor(hwnd, GA_ROOT)` 穿透子視窗鎖定頂層 HWND。
//!    - 同步注入 `DWMWA_USE_IMMERSIVE_DARK_MODE (20/19)`、`DWMWA_CAPTION_COLOR (35)` 與 `DWMWA_TEXT_COLOR (36)`。
//! 5. **系統主題變更監聽器 (`SystemThemeWatcher`)**：支援「跟隨系統 (`FollowSystem`)」模式下零延遲即時換膚。

use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

/// 布景主題偏好設定模式
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThemePreference {
    /// 自動跟隨作業系統深淺色與強調色
    #[default]
    #[serde(alias = "follow_system", alias = "auto")]
    System,
    /// 專業暗色模式 (Studio Dark)
    #[serde(alias = "studio_dark")]
    Dark,
    /// 溫潤宣紙淺色模式 (Rice-Paper Light)
    #[serde(alias = "rice_paper_light")]
    Light,
}

impl ThemePreference {
    /// 從設定檔字串解析主題偏好
    pub fn from_code(code: &str) -> Self {
        match code.trim().to_ascii_lowercase().as_str() {
            "dark" | "studio_dark" => Self::Dark,
            "light" | "rice_paper_light" => Self::Light,
            _ => Self::System,
        }
    }

    /// 轉為設定檔儲存用標準代碼
    pub fn as_code(&self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }

    /// 切換至下一個明暗主題（供 `Ctrl+T` 快捷鍵使用）
    pub fn toggle_dark_light(&self, current_is_dark: bool) -> Self {
        if current_is_dark {
            Self::Light
        } else {
            Self::Dark
        }
    }
}

/// 24-bit RGB 色彩結構，支援 Hex 轉換、HSL 明度/飽和度調整與 Win32 `COLORREF` (BGR) 轉換。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColorRgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl ColorRgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// 由 `#RRGGBB` 或 `RRGGBB` 十六進位字串解析色彩
    pub fn from_hex(hex_str: &str) -> Option<Self> {
        let h = hex_str.trim().trim_start_matches('#');
        if h.len() != 6 {
            return None;
        }
        let r = u8::from_str_radix(&h[0..2], 16).ok()?;
        let g = u8::from_str_radix(&h[2..4], 16).ok()?;
        let b = u8::from_str_radix(&h[4..6], 16).ok()?;
        Some(Self { r, g, b })
    }

    /// 轉換為 `#RRGGBB` 格式字串
    pub fn to_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    /// 轉換為 Windows DWM / GDI `COLORREF` (`0x00BBGGRR`)
    pub const fn to_win32_colorref(self) -> u32 {
        (self.r as u32) | ((self.g as u32) << 8) | ((self.b as u32) << 16)
    }

    /// 在 HSL 色彩空間調整明度 (`l_delta`) 與飽和度 (`s_delta`)
    pub fn adjust_hsl(self, l_delta: f32, s_delta: f32) -> Self {
        let (h, s, l) = rgb_to_hsl(self.r, self.g, self.b);
        let new_l = (l + l_delta).clamp(0.05, 0.95);
        let new_s = (s + s_delta).clamp(0.0, 1.0);
        let (r, g, b) = hsl_to_rgb(h, new_s, new_l);
        Self { r, g, b }
    }

    /// 轉換為 `egui::Color32`
    #[cfg(feature = "ui")]
    pub const fn to_egui(self) -> egui::Color32 {
        egui::Color32::from_rgb(self.r, self.g, self.b)
    }
}

/// 語意調色盤：涵蓋背景、表面、輸入框、前景文字、強調色、邊框與狀態色。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SemanticPalette {
    pub is_dark: bool,
    pub bg_main: ColorRgb,
    pub bg_surface: ColorRgb,
    pub bg_elevated: ColorRgb,
    pub bg_input: ColorRgb,
    pub bg_hover: ColorRgb,
    pub bg_selected: ColorRgb,
    pub row_alt: ColorRgb,
    pub fg_main: ColorRgb,
    pub fg_bright: ColorRgb,
    pub fg_muted: ColorRgb,
    pub fg_disabled: ColorRgb,
    pub accent: ColorRgb,
    pub accent_hover: ColorRgb,
    pub accent_fg: ColorRgb,
    pub border: ColorRgb,
    pub border_focus: ColorRgb,
    pub success: ColorRgb,
    pub warning: ColorRgb,
    pub error: ColorRgb,
}

impl SemanticPalette {
    /// 專業暗色調色盤 (`StudioDark`) — 對應 `_lib/theme_engine.py` `DARK_PALETTE`
    pub const fn studio_dark() -> Self {
        Self {
            is_dark: true,
            bg_main: ColorRgb::new(0x18, 0x1A, 0x1F),
            bg_surface: ColorRgb::new(0x21, 0x25, 0x2B),
            bg_elevated: ColorRgb::new(0x2C, 0x31, 0x3A),
            bg_input: ColorRgb::new(0x14, 0x16, 0x1A),
            bg_hover: ColorRgb::new(0x32, 0x38, 0x42),
            bg_selected: ColorRgb::new(0x26, 0x4F, 0x78),
            row_alt: ColorRgb::new(0x1D, 0x20, 0x26),
            fg_main: ColorRgb::new(0xE6, 0xEA, 0xEF),
            fg_bright: ColorRgb::new(0xFF, 0xFF, 0xFF),
            fg_muted: ColorRgb::new(0x8B, 0x94, 0x9E),
            fg_disabled: ColorRgb::new(0x48, 0x4F, 0x58),
            accent: ColorRgb::new(0x3B, 0x82, 0xF6),
            accent_hover: ColorRgb::new(0x60, 0xA5, 0xFA),
            accent_fg: ColorRgb::new(0xFF, 0xFF, 0xFF),
            border: ColorRgb::new(0x30, 0x36, 0x3D),
            border_focus: ColorRgb::new(0x58, 0xA6, 0xFF),
            success: ColorRgb::new(0x3F, 0xB9, 0x50),
            warning: ColorRgb::new(0xD2, 0x99, 0x22),
            error: ColorRgb::new(0xF8, 0x51, 0x49),
        }
    }

    /// 溫潤宣紙淺色調色盤 (`RicePaperLight`) — 對應 `_lib/theme_engine.py` `LIGHT_PALETTE`
    pub const fn rice_paper_light() -> Self {
        Self {
            is_dark: false,
            bg_main: ColorRgb::new(0xF6, 0xF5, 0xF0),
            bg_surface: ColorRgb::new(0xFF, 0xFF, 0xFF),
            bg_elevated: ColorRgb::new(0xEE, 0xEC, 0xE4),
            bg_input: ColorRgb::new(0xFF, 0xFF, 0xFF),
            bg_hover: ColorRgb::new(0xE5, 0xE2, 0xD9),
            bg_selected: ColorRgb::new(0xCE, 0xE3, 0xFA),
            row_alt: ColorRgb::new(0xF2, 0xF0, 0xE8),
            fg_main: ColorRgb::new(0x1F, 0x23, 0x28),
            fg_bright: ColorRgb::new(0x00, 0x00, 0x00),
            fg_muted: ColorRgb::new(0x57, 0x60, 0x6A),
            fg_disabled: ColorRgb::new(0x8C, 0x95, 0x9F),
            accent: ColorRgb::new(0x09, 0x69, 0xDA),
            accent_hover: ColorRgb::new(0x05, 0x50, 0xAE),
            accent_fg: ColorRgb::new(0xFF, 0xFF, 0xFF),
            border: ColorRgb::new(0xD0, 0xD7, 0xDE),
            border_focus: ColorRgb::new(0x09, 0x69, 0xDA),
            success: ColorRgb::new(0x1A, 0x7F, 0x37),
            warning: ColorRgb::new(0x9A, 0x67, 0x00),
            error: ColorRgb::new(0xCF, 0x22, 0x2E),
        }
    }

    /// 套用自訂或作業系統強調色，自動推導懸停色、焦點邊框與選取底色
    pub fn with_accent(mut self, sys_accent: ColorRgb) -> Self {
        if self.is_dark {
            let accent = sys_accent.adjust_hsl(0.08, 0.0);
            self.accent = accent;
            self.accent_hover = accent.adjust_hsl(0.12, 0.05);
            self.border_focus = accent;
            self.bg_selected = sys_accent.adjust_hsl(-0.20, -0.15);
        } else {
            let accent = sys_accent.adjust_hsl(-0.05, 0.0);
            self.accent = accent;
            self.accent_hover = accent.adjust_hsl(-0.10, 0.05);
            self.border_focus = accent;
            self.bg_selected = sys_accent.adjust_hsl(0.32, -0.10);
        }
        self
    }

    /// 根據主題偏好與系統設定產生最終調色盤
    pub fn resolve(pref: ThemePreference, use_system_accent: bool) -> Self {
        let is_dark = match pref {
            ThemePreference::Dark => true,
            ThemePreference::Light => false,
            ThemePreference::System => is_system_dark_mode(),
        };
        let base = if is_dark {
            Self::studio_dark()
        } else {
            Self::rice_paper_light()
        };
        if use_system_accent {
            if let Some(accent) = get_system_accent_color() {
                return base.with_accent(accent);
            }
        }
        base
    }
}

/// RGB (0..=255) 轉 HSL (0.0..=1.0)
pub fn rgb_to_hsl(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let rf = r as f32 / 255.0;
    let gf = g as f32 / 255.0;
    let bf = b as f32 / 255.0;

    let max = rf.max(gf).max(bf);
    let min = rf.min(gf).min(bf);
    let l = (max + min) * 0.5;

    if (max - min).abs() < f32::EPSILON {
        return (0.0, 0.0, l);
    }

    let d = max - min;
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };

    let h = if (max - rf).abs() < f32::EPSILON {
        let mut h = (gf - bf) / d;
        if gf < bf {
            h += 6.0;
        }
        h / 6.0
    } else if (max - gf).abs() < f32::EPSILON {
        ((bf - rf) / d + 2.0) / 6.0
    } else {
        ((rf - gf) / d + 4.0) / 6.0
    };

    (h, s, l)
}

/// HSL (0.0..=1.0) 轉 RGB (0..=255)
pub fn hsl_to_rgb(h: f32, s: f32, l: f32) -> (u8, u8, u8) {
    if s.abs() < f32::EPSILON {
        let v = (l * 255.0).round().clamp(0.0, 255.0) as u8;
        return (v, v, v);
    }

    fn hue_to_rgb(p: f32, q: f32, mut t: f32) -> f32 {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            return p + (q - p) * 6.0 * t;
        }
        if t < 0.5 {
            return q;
        }
        if t < 2.0 / 3.0 {
            return p + (q - p) * (2.0 / 3.0 - t) * 6.0;
        }
        p
    }

    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;

    let r = (hue_to_rgb(p, q, h + 1.0 / 3.0) * 255.0)
        .round()
        .clamp(0.0, 255.0) as u8;
    let g = (hue_to_rgb(p, q, h) * 255.0).round().clamp(0.0, 255.0) as u8;
    let b = (hue_to_rgb(p, q, h - 1.0 / 3.0) * 255.0)
        .round()
        .clamp(0.0, 255.0) as u8;
    (r, g, b)
}

/// 偵測作業系統目前是否處於深色模式 (Dark Mode)
pub fn is_system_dark_mode() -> bool {
    crate::platform::detect_system_dark_mode().unwrap_or(true)
}

/// 讀取 Windows 系統個人化強調色 (System Accent Color)
pub fn get_system_accent_color() -> Option<ColorRgb> {
    #[cfg(target_os = "windows")]
    {
        // 優先讀取 DWM AccentColor (ABGR DWORD)
        if let Some(abgr) = read_hkcu_dword("Software\\Microsoft\\Windows\\DWM", "AccentColor") {
            let r = (abgr & 0xFF) as u8;
            let g = ((abgr >> 8) & 0xFF) as u8;
            let b = ((abgr >> 16) & 0xFF) as u8;
            if !(r == 0 && g == 0 && b == 0) {
                return Some(ColorRgb::new(r, g, b));
            }
        }
        // 備援讀取 ColorizationColor (ARGB DWORD)
        if let Some(argb) =
            read_hkcu_dword("Software\\Microsoft\\Windows\\DWM", "ColorizationColor")
        {
            let r = ((argb >> 16) & 0xFF) as u8;
            let g = ((argb >> 8) & 0xFF) as u8;
            let b = (argb & 0xFF) as u8;
            if !(r == 0 && g == 0 && b == 0) {
                return Some(ColorRgb::new(r, g, b));
            }
        }
        None
    }

    #[cfg(not(target_os = "windows"))]
    {
        None
    }
}

#[cfg(target_os = "windows")]
fn read_hkcu_dword(subkey: &str, value_name: &str) -> Option<u32> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD,
    };

    let subkey_w: Vec<u16> = subkey.encode_utf16().chain(std::iter::once(0)).collect();
    let val_w: Vec<u16> = value_name
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let mut hkey: HKEY = std::ptr::null_mut();
        let status = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey_w.as_ptr(),
            0,
            KEY_READ,
            &mut hkey,
        );
        if status != ERROR_SUCCESS {
            return None;
        }

        let mut data: u32 = 0;
        let mut data_len: u32 = std::mem::size_of::<u32>() as u32;
        let mut reg_type: u32 = 0;
        let q_status = RegQueryValueExW(
            hkey,
            val_w.as_ptr(),
            std::ptr::null_mut(),
            &mut reg_type,
            (&mut data as *mut u32).cast::<u8>(),
            &mut data_len,
        );
        RegCloseKey(hkey);

        if q_status == ERROR_SUCCESS && reg_type == REG_DWORD {
            Some(data)
        } else {
            None
        }
    }
}

/// 系統外觀即時監聽器：定時向作業系統查詢深淺色與強調色是否變更。
#[derive(Debug, Clone)]
pub struct SystemThemeWatcher {
    poll_interval: Duration,
    last_check: Instant,
    last_is_dark: bool,
    last_accent: Option<ColorRgb>,
}

impl Default for SystemThemeWatcher {
    fn default() -> Self {
        Self::new(Duration::from_millis(1200))
    }
}

impl SystemThemeWatcher {
    pub fn new(poll_interval: Duration) -> Self {
        Self {
            poll_interval,
            last_check: Instant::now(),
            last_is_dark: is_system_dark_mode(),
            last_accent: get_system_accent_color(),
        }
    }

    /// 檢查系統深淺色或強調色是否發生變更；若有變更則回傳 `true`。
    pub fn poll_changed(&mut self) -> bool {
        if self.last_check.elapsed() < self.poll_interval {
            return false;
        }
        self.last_check = Instant::now();
        let cur_dark = is_system_dark_mode();
        let cur_accent = get_system_accent_color();
        if cur_dark != self.last_is_dark || cur_accent != self.last_accent {
            self.last_is_dark = cur_dark;
            self.last_accent = cur_accent;
            true
        } else {
            false
        }
    }

    pub fn last_is_dark(&self) -> bool {
        self.last_is_dark
    }

    pub fn last_accent(&self) -> Option<ColorRgb> {
        self.last_accent
    }
}

/// 為指定 Win32 視窗控制代碼 (`HWND`) 套用 Windows 10/11 DWM 沉浸式深色標題列與自訂色彩。
///
/// 嚴格遵循 ATG DWM 規範：
/// 1. 透過 `GetAncestor(hwnd, GA_ROOT)` 取得頂層外框視窗。
/// 2. 注入 `DWMWA_USE_IMMERSIVE_DARK_MODE` (20 與舊版 19)。
/// 3. 在 Windows 11 同步注入 `DWMWA_CAPTION_COLOR (35)` 與 `DWMWA_TEXT_COLOR (36)`。
pub fn apply_win32_dwm_titlebar(hwnd: isize, palette: &SemanticPalette) -> bool {
    if hwnd == 0 {
        return false;
    }
    #[cfg(target_os = "windows")]
    unsafe {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetAncestor, GA_ROOT};

        let raw_hwnd = hwnd as HWND;
        let root_hwnd = {
            let anc = GetAncestor(raw_hwnd, GA_ROOT);
            if anc.is_null() {
                raw_hwnd
            } else {
                anc
            }
        };

        let dark_val: i32 = if palette.is_dark { 1 } else { 0 };
        // DWMWA_USE_IMMERSIVE_DARK_MODE = 20 (Win10 2004+ / Win11), 19 (Win10 1809)
        let _ = DwmSetWindowAttribute(
            root_hwnd,
            20,
            (&dark_val as *const i32).cast(),
            std::mem::size_of::<i32>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            root_hwnd,
            19,
            (&dark_val as *const i32).cast(),
            std::mem::size_of::<i32>() as u32,
        );

        // Windows 11 DWMWA_CAPTION_COLOR (35) & DWMWA_TEXT_COLOR (36)
        let caption_colorref: u32 = palette.bg_main.to_win32_colorref();
        let text_colorref: u32 = palette.fg_main.to_win32_colorref();
        let _ = DwmSetWindowAttribute(
            root_hwnd,
            35,
            (&caption_colorref as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            root_hwnd,
            36,
            (&text_colorref as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );
        true
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = palette;
        false
    }
}

/// 自動尋找目前程序所屬的活動頂層視窗並套用 DWM 沉浸式標題列色調。
pub fn apply_win32_dwm_titlebar_for_current_process(palette: &SemanticPalette) -> bool {
    #[cfg(target_os = "windows")]
    unsafe {
        use windows_sys::Win32::System::Threading::GetCurrentProcessId;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetForegroundWindow, GetWindowThreadProcessId,
        };
        let hwnd = GetForegroundWindow();
        if !hwnd.is_null() {
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == GetCurrentProcessId() {
                return apply_win32_dwm_titlebar(hwnd as isize, palette);
            }
        }
        false
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = palette;
        false
    }
}

/// 將 `SemanticPalette` 與縮放倍率套用至 `egui::Context`
#[cfg(feature = "ui")]
pub fn apply_palette_to_egui(ctx: &egui::Context, palette: &SemanticPalette, ui_scale: f32) {
    let mut visuals = if palette.is_dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };

    visuals.dark_mode = palette.is_dark;
    visuals.panel_fill = palette.bg_main.to_egui();
    visuals.window_fill = palette.bg_surface.to_egui();
    visuals.faint_bg_color = palette.row_alt.to_egui();
    visuals.extreme_bg_color = palette.bg_input.to_egui();
    visuals.code_bg_color = palette.bg_elevated.to_egui();

    visuals.override_text_color = Some(palette.fg_main.to_egui());
    visuals.hyperlink_color = palette.accent.to_egui();
    visuals.warn_fg_color = palette.warning.to_egui();
    visuals.error_fg_color = palette.error.to_egui();

    let border_stroke = egui::Stroke::new(1.0_f32, palette.border.to_egui());
    let focus_stroke = egui::Stroke::new(1.5_f32, palette.border_focus.to_egui());

    visuals.window_stroke = border_stroke;
    visuals.selection.bg_fill = palette.bg_selected.to_egui();
    visuals.selection.stroke = egui::Stroke::new(1.0_f32, palette.fg_bright.to_egui());

    // 非互動狀態元件 (Non-interactive)
    visuals.widgets.noninteractive.bg_fill = palette.bg_surface.to_egui();
    visuals.widgets.noninteractive.weak_bg_fill = palette.bg_main.to_egui();
    visuals.widgets.noninteractive.bg_stroke = border_stroke;
    visuals.widgets.noninteractive.fg_stroke =
        egui::Stroke::new(1.0_f32, palette.fg_main.to_egui());

    // 靜止互動元件 (Inactive)
    visuals.widgets.inactive.bg_fill = palette.bg_elevated.to_egui();
    visuals.widgets.inactive.weak_bg_fill = palette.bg_surface.to_egui();
    visuals.widgets.inactive.bg_stroke = border_stroke;
    visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0_f32, palette.fg_main.to_egui());

    // 滑鼠懸停元件 (Hovered)
    visuals.widgets.hovered.bg_fill = palette.bg_hover.to_egui();
    visuals.widgets.hovered.weak_bg_fill = palette.bg_hover.to_egui();
    visuals.widgets.hovered.bg_stroke = focus_stroke;
    visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.5_f32, palette.fg_bright.to_egui());

    // 點擊啟動元件 (Active)
    visuals.widgets.active.bg_fill = palette.accent.to_egui();
    visuals.widgets.active.weak_bg_fill = palette.accent_hover.to_egui();
    visuals.widgets.active.bg_stroke = focus_stroke;
    visuals.widgets.active.fg_stroke = egui::Stroke::new(1.5_f32, palette.accent_fg.to_egui());

    // 展開選單元件 (Open)
    visuals.widgets.open.bg_fill = palette.bg_elevated.to_egui();
    visuals.widgets.open.weak_bg_fill = palette.bg_surface.to_egui();
    visuals.widgets.open.bg_stroke = focus_stroke;
    visuals.widgets.open.fg_stroke = egui::Stroke::new(1.0_f32, palette.fg_bright.to_egui());

    ctx.set_visuals(visuals);

    // 同步調整字體級距與控制項間距，達成雙層生命週期等比放大
    let scale = ui_scale.clamp(0.75, 2.50);
    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(8.0 * scale, 6.0 * scale);
    style.spacing.button_padding = egui::vec2(10.0 * scale, 5.0 * scale);
    style.spacing.window_margin = egui::Margin::same((12.0 * scale).round() as i8);
    style.spacing.interact_size = egui::vec2(40.0 * scale, 24.0 * scale);
    style.spacing.combo_height = 240.0 * scale;

    use egui::{FontFamily, FontId, TextStyle};
    style.text_styles = [
        (
            TextStyle::Small,
            FontId::new((11.0 * scale).round(), FontFamily::Proportional),
        ),
        (
            TextStyle::Body,
            FontId::new((14.0 * scale).round(), FontFamily::Proportional),
        ),
        (
            TextStyle::Button,
            FontId::new((14.0 * scale).round(), FontFamily::Proportional),
        ),
        (
            TextStyle::Heading,
            FontId::new((18.0 * scale).round(), FontFamily::Proportional),
        ),
        (
            TextStyle::Monospace,
            FontId::new((13.0 * scale).round(), FontFamily::Monospace),
        ),
    ]
    .into();

    ctx.set_style(style);
}

#[cfg(feature = "ui")]
fn has_supported_egui_font_extension(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| matches!(ext.to_ascii_lowercase().as_str(), "ttf" | "otf" | "ttc"))
        .unwrap_or(false)
}

#[cfg(feature = "ui")]
fn is_supported_egui_font_file(path: &std::path::Path) -> bool {
    has_supported_egui_font_extension(path) && path.is_file()
}

#[cfg(feature = "ui")]
fn parse_fc_output_line(line: &str) -> Option<(std::path::PathBuf, u32)> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (file_part, idx_part) = match trimmed.rsplit_once('\t') {
        Some((f, idx)) => (f.trim(), Some(idx.trim())),
        None => (trimmed, None),
    };
    if file_part.is_empty() {
        return None;
    }
    let path = std::path::PathBuf::from(file_part);
    if !is_supported_egui_font_file(&path) {
        return None;
    }
    let index = idx_part
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(0);
    Some((path, index))
}

#[cfg(all(feature = "ui", unix, not(target_os = "macos")))]
fn query_fontconfig_font(patterns: &[&str]) -> Option<(std::path::PathBuf, u32)> {
    for pat in patterns {
        if let Ok(out) = std::process::Command::new("fc-match")
            .arg("-f")
            .arg("%{file}\t%{index}\n")
            .arg(pat)
            .output()
        {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                if let Some(first_line) = text.lines().next() {
                    if let Some(found) = parse_fc_output_line(first_line) {
                        return Some(found);
                    }
                }
            }
        }
    }
    if let Some(first_pat) = patterns.first() {
        if let Ok(out) = std::process::Command::new("fc-list")
            .arg(first_pat)
            .arg("-f")
            .arg("%{file}\t%{index}\n")
            .output()
        {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                let mut best: Option<(i32, std::path::PathBuf, u32)> = None;
                for line in text.lines() {
                    if let Some((path, idx)) = parse_fc_output_line(line) {
                        let name_low = path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .map(|s| s.to_ascii_lowercase())
                            .unwrap_or_default();
                        let mut score = 10;
                        if name_low.contains("regular") {
                            score += 5;
                        } else if name_low.contains("bold") || name_low.contains("light") {
                            score -= 2;
                        }
                        if best.as_ref().map_or(true, |(bs, _, _)| score > *bs) {
                            best = Some((score, path, idx));
                        }
                    }
                }
                if let Some((_, path, idx)) = best {
                    return Some((path, idx));
                }
            }
        }
    }
    None
}

#[cfg(feature = "ui")]
fn score_cjk_font_filename(file_name_lower: &str) -> i32 {
    const HIGH_PRIORITY: [&str; 15] = [
        "notosanscjk",
        "notosanstc",
        "sourcehansans",
        "jf-openhuninn",
        "genyogothic",
        "gensengothic",
        "taipeisans",
        "wqy-zenhei",
        "wqy-microhei",
        "droidsansfallback",
        "uming",
        "ukai",
        "msjh",
        "pingfang",
        "sarasa",
    ];
    const MED_PRIORITY: [&str; 13] = [
        "notoserifcjk",
        "notoseriftc",
        "cjk",
        "hant",
        "hans",
        "zh",
        "tc",
        "ming",
        "hei",
        "kai",
        "song",
        "gothic",
        "zenhei",
    ];

    let mut score = 0;
    for (i, kw) in HIGH_PRIORITY.iter().enumerate() {
        if file_name_lower.contains(kw) {
            score = score.max(100 - i as i32);
        }
    }
    if score == 0 {
        for (i, kw) in MED_PRIORITY.iter().enumerate() {
            if file_name_lower.contains(kw) {
                score = score.max(50 - i as i32);
            }
        }
    }
    if score == 0 {
        return 0;
    }
    if file_name_lower.contains("regular") || file_name_lower.contains("medium") {
        score += 10;
    }
    for pen in ["bold", "black", "thin", "light", "italic", "oblique", "mono"] {
        if file_name_lower.contains(pen) {
            score -= 8;
        }
    }
    score.max(1)
}

#[cfg(feature = "ui")]
fn scan_dirs_for_best_cjk_font(roots: &[std::path::PathBuf]) -> Option<std::path::PathBuf> {
    const MAX_DEPTH: usize = 4;
    const MAX_ENTRIES: usize = 2000;

    let mut visited = 0usize;
    let mut best: Option<(i32, std::path::PathBuf)> = None;
    let mut stack: Vec<(std::path::PathBuf, usize)> = Vec::new();
    for root in roots.iter().rev() {
        if root.is_dir() {
            stack.push((root.clone(), 0));
        }
    }

    while let Some((dir, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            visited += 1;
            if visited > MAX_ENTRIES {
                return best.map(|(_, p)| p);
            }
            let path = entry.path();
            if path.is_dir() {
                if depth < MAX_DEPTH {
                    stack.push((path, depth + 1));
                }
            } else if has_supported_egui_font_extension(&path) {
                let name_low = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(|s| s.to_ascii_lowercase())
                    .unwrap_or_default();
                let sc = score_cjk_font_filename(&name_low);
                if sc > 0 && best.as_ref().map_or(true, |(bs, _)| sc > *bs) {
                    best = Some((sc, path));
                }
            }
        }
    }
    best.map(|(_, p)| p)
}

#[cfg(feature = "ui")]
fn collect_unix_font_roots() -> Vec<std::path::PathBuf> {
    let mut roots = Vec::new();
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
        let trimmed = xdg.trim();
        if !trimmed.is_empty() {
            roots.push(std::path::PathBuf::from(trimmed).join("fonts"));
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let trimmed = home.trim();
        if !trimmed.is_empty() {
            let hp = std::path::PathBuf::from(trimmed);
            roots.push(hp.join(".local").join("share").join("fonts"));
            roots.push(hp.join(".fonts"));
        }
    }
    roots.push(std::path::PathBuf::from("/usr/local/share/fonts"));
    roots.push(std::path::PathBuf::from("/usr/share/fonts"));
    roots
}

#[cfg(feature = "ui")]
fn resolve_font_from_candidates(
    env_vars: &[&str],
    fc_patterns: &[&str],
    static_paths: &[&str],
    scan_cjk: bool,
) -> Option<(std::path::PathBuf, u32)> {
    for var_name in env_vars {
        if let Ok(val) = std::env::var(var_name) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                let p = std::path::PathBuf::from(trimmed);
                if is_supported_egui_font_file(&p) {
                    return Some((p, 0));
                }
            }
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    if !fc_patterns.is_empty() {
        if let Some(found) = query_fontconfig_font(fc_patterns) {
            return Some(found);
        }
    }
    #[cfg(any(not(unix), target_os = "macos"))]
    let _ = fc_patterns;

    for p_str in static_paths {
        let p = std::path::PathBuf::from(p_str);
        if is_supported_egui_font_file(&p) {
            return Some((p, 0));
        }
    }

    if scan_cjk {
        #[cfg(unix)]
        {
            let roots = collect_unix_font_roots();
            if let Some(p) = scan_dirs_for_best_cjk_font(&roots) {
                return Some((p, 0));
            }
        }
    }
    None
}

#[cfg(feature = "ui")]
fn resolve_cjk_font_path_and_index() -> Option<(std::path::PathBuf, u32)> {
    const CJK_STATIC_PATHS: &[&str] = &[
        "C:\\Windows\\Fonts\\msjh.ttc",
        "C:\\Windows\\Fonts\\msjh.ttf",
        "C:\\Windows\\Fonts\\mingliu.ttc",
        "/System/Library/Fonts/PingFang.ttc",
        // Debian / Ubuntu
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc",
        "/usr/share/fonts/opentype/noto/NotoSerifCJK-Regular.ttc",
        "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
        "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
        // RHEL / CentOS / Rocky / Fedora
        "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/google-noto-cjk/NotoSansCJKTC-Regular.otf",
        "/usr/share/fonts/google-noto-cjk/NotoSerifCJK-Regular.ttc",
        "/usr/share/fonts/google-noto-sans-cjk-ttc/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/wqy-zenhei/wqy-zenhei.ttc",
        "/usr/share/fonts/wqy-microhei/wqy-microhei.ttc",
        "/usr/share/fonts/cjkuni-uming/uming.ttc",
        // Arch / openSUSE
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Medium.ttc",
        "/usr/share/fonts/wenquanyi/wqy-zenhei/wqy-zenhei.ttc",
    ];
    resolve_font_from_candidates(
        &["RUHI_CJK_FONT", "ATG_CJK_FONT"],
        &[
            "sans-serif:lang=zh-tw",
            ":lang=zh-tw",
            "sans-serif:lang=zh",
            ":lang=zh",
        ],
        CJK_STATIC_PATHS,
        true,
    )
}

#[cfg(feature = "ui")]
fn load_font_data_from_path(path: &std::path::Path, index: u32) -> Option<egui::FontData> {
    let bytes = std::fs::read(path).ok()?;
    let mut fd = egui::FontData::from_owned(bytes);
    fd.index = index;
    Some(fd)
}

/// 建構包含系統正體中文、注音符號、康熙部首、天城體與向量符號字型之 `egui::FontDefinitions`（跨發行版自適應且避免重複載入同檔）
#[cfg(feature = "ui")]
pub fn build_cjk_font_definitions() -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    let mut loaded_paths: std::collections::HashSet<std::path::PathBuf> =
        std::collections::HashSet::new();

    if let Some((path, idx)) = resolve_cjk_font_path_and_index() {
        if let Some(fd) = load_font_data_from_path(&path, idx) {
            loaded_paths.insert(path);
            fonts
                .font_data
                .insert("atg_cjk".to_owned(), std::sync::Arc::new(fd));
            if let Some(vec) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
                vec.insert(0, "atg_cjk".to_owned());
            }
            if let Some(vec) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
                vec.push("atg_cjk".to_owned());
            }
        }
    }

    let resolve_distinct_font =
        |static_paths: &[&str], fc_patterns: &[&str], loaded: &std::collections::HashSet<std::path::PathBuf>| -> Option<(std::path::PathBuf, u32)> {
            for p_str in static_paths {
                let p = std::path::PathBuf::from(p_str);
                if !loaded.contains(&p) && is_supported_egui_font_file(&p) {
                    return Some((p, 0));
                }
            }
            if let Some((p, idx)) = resolve_font_from_candidates(&[], fc_patterns, &[], false) {
                if !loaded.contains(&p) {
                    return Some((p, idx));
                }
            }
            None
        };

    // 1. 拉丁擴充與 IAST 變音符號回退（緊接在 atg_cjk 之後、內建預設字型之前；優先靜態字型避免 fontconfig sans-serif 回傳重複之 CJK 字型）
    let candidate_latin_ext_paths = [
        "C:\\Windows\\Fonts\\segoeui.ttf",
        "C:\\Windows\\Fonts\\arial.ttf",
        "C:\\Windows\\Fonts\\calibri.ttf",
        "/System/Library/Fonts/Supplemental/Arial.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf",
    ];
    if let Some((path, idx)) = resolve_distinct_font(
        &candidate_latin_ext_paths,
        &["DejaVu Sans", "Liberation Sans", "Ubuntu", "sans-serif"],
        &loaded_paths,
    ) {
        if let Some(fd) = load_font_data_from_path(&path, idx) {
            loaded_paths.insert(path);
            fonts
                .font_data
                .insert("atg_latin_ext".to_owned(), std::sync::Arc::new(fd));
            if let Some(vec) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
                let idx_pos = if !vec.is_empty() { 1 } else { 0 };
                vec.insert(idx_pos, "atg_latin_ext".to_owned());
            }
            if let Some(vec) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
                vec.push("atg_latin_ext".to_owned());
            }
        }
    }

    // 2. 等寬字型之拉丁擴充與 IAST 變音符號（置於 Monospace 最前）
    let candidate_mono_latin_ext_paths = [
        "C:\\Windows\\Fonts\\consola.ttf",
        "C:\\Windows\\Fonts\\segoeui.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        "/usr/share/fonts/dejavu/DejaVuSansMono.ttf",
        "/usr/share/fonts/dejavu-sans-mono-fonts/DejaVuSansMono.ttf",
    ];
    if let Some((path, idx)) =
        resolve_font_from_candidates(&[], &["monospace"], &candidate_mono_latin_ext_paths, false)
    {
        if let Some(fd) = load_font_data_from_path(&path, idx) {
            loaded_paths.insert(path);
            fonts
                .font_data
                .insert("atg_mono_latin_ext".to_owned(), std::sync::Arc::new(fd));
            if let Some(vec) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
                vec.insert(0, "atg_mono_latin_ext".to_owned());
            }
        }
    }

    // 3. 天城體（Indic / Devanagari）回退字型，確保梵語字根 रूहि 等正常顯示（優先靜態字型避免 :lang=hi 回傳重複之 CJK 字型）
    let candidate_indic_paths = [
        "C:\\Windows\\Fonts\\Nirmala.ttc",
        "C:\\Windows\\Fonts\\Nirmala.ttf",
        "/System/Library/Fonts/Kohinoor.ttc",
        "/usr/share/fonts/truetype/noto/NotoSansDevanagari-Regular.ttf",
        "/usr/share/fonts/google-noto/NotoSansDevanagari-Regular.ttf",
        "/usr/share/fonts/noto/NotoSansDevanagari-Regular.ttf",
        "/usr/share/fonts/truetype/lohit-devanagari/Lohit-Devanagari.ttf",
    ];
    if let Some((path, idx)) = resolve_distinct_font(
        &candidate_indic_paths,
        &["Noto Sans Devanagari", ":lang=hi", ":lang=sa"],
        &loaded_paths,
    ) {
        if let Some(fd) = load_font_data_from_path(&path, idx) {
            loaded_paths.insert(path);
            fonts
                .font_data
                .insert("atg_indic".to_owned(), std::sync::Arc::new(fd));
            if let Some(vec) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
                vec.push("atg_indic".to_owned());
            }
            if let Some(vec) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
                vec.push("atg_indic".to_owned());
            }
        }
    }

    let candidate_sym_paths = [
        // Windows
        "C:\\Windows\\Fonts\\malgun.ttf",
        "C:\\Windows\\Fonts\\seguisym.ttf",
        "C:\\Windows\\Fonts\\seguiemj.ttf",
        // Linux (Debian / Ubuntu / Fedora / Arch / openSUSE)
        "/usr/share/fonts/truetype/noto/NotoSansSymbols2-Regular.ttf",
        "/usr/share/fonts/noto/NotoSansSymbols2-Regular.ttf",
        "/usr/share/fonts/google-noto/NotoSansSymbols2-Regular.ttf",
        "/usr/share/fonts/truetype/noto/NotoSansSymbols-Regular.ttf",
        "/usr/share/fonts/noto/NotoSansSymbols-Regular.ttf",
        "/usr/share/fonts/google-noto/NotoSansSymbols-Regular.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf",
    ];
    for (idx, path) in candidate_sym_paths.iter().enumerate() {
        let p = std::path::PathBuf::from(path);
        if loaded_paths.contains(&p) || !is_supported_egui_font_file(&p) {
            continue;
        }
        if let Some(fd) = load_font_data_from_path(&p, 0) {
            loaded_paths.insert(p);
            let key = format!("atg_sym_{idx}");
            fonts.font_data.insert(key.clone(), std::sync::Arc::new(fd));
            if let Some(vec) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
                vec.push(key.clone());
            }
            if let Some(vec) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
                vec.push(key);
            }
        }
    }

    fonts
}

/// 為 `egui::Context` 掛載系統正體中文、注音符號、康熙部首與符號字型（跨發行版自適應）
#[cfg(feature = "ui")]
pub fn configure_cjk_fonts(ctx: &egui::Context) {
    ctx.set_fonts(build_cjk_font_definitions());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_color_hex_and_colorref() {
        let c = ColorRgb::from_hex("#181A1F").unwrap();
        assert_eq!(c, ColorRgb::new(0x18, 0x1A, 0x1F));
        assert_eq!(c.to_hex(), "#181A1F");
        // Win32 COLORREF 為 0x00BBGGRR
        assert_eq!(c.to_win32_colorref(), 0x001F1A18);
    }

    #[test]
    fn test_hsl_roundtrip_and_adjust() {
        let base = ColorRgb::from_hex("#3B82F6").unwrap();
        let lighter = base.adjust_hsl(0.12, 0.0);
        let darker = base.adjust_hsl(-0.12, 0.0);
        assert!(lighter.r >= base.r || lighter.g >= base.g || lighter.b >= base.b);
        assert!(darker.r <= base.r || darker.g <= base.g || darker.b <= base.b);
    }

    #[test]
    fn test_semantic_palettes_and_custom_accent() {
        let dark = SemanticPalette::studio_dark();
        assert!(dark.is_dark);
        assert_eq!(dark.bg_main.to_hex(), "#181A1F");

        let light = SemanticPalette::rice_paper_light();
        assert!(!light.is_dark);
        assert_eq!(light.bg_main.to_hex(), "#F6F5F0");

        let custom = dark.with_accent(ColorRgb::new(0x00, 0x78, 0xD4));
        assert_ne!(custom.accent, dark.accent);
    }

    #[test]
    fn test_theme_preference_parse() {
        assert_eq!(ThemePreference::from_code("dark"), ThemePreference::Dark);
        assert_eq!(ThemePreference::from_code("light"), ThemePreference::Light);
        assert_eq!(
            ThemePreference::from_code("system"),
            ThemePreference::System
        );
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn test_windows_iast_fallback_font_available() {
        fn read_u16(bytes: &[u8], offset: usize) -> Option<u16> {
            let slice = bytes.get(offset..offset + 2)?;
            Some(u16::from_be_bytes([slice[0], slice[1]]))
        }

        fn read_i16(bytes: &[u8], offset: usize) -> Option<i16> {
            let slice = bytes.get(offset..offset + 2)?;
            Some(i16::from_be_bytes([slice[0], slice[1]]))
        }

        fn read_u32(bytes: &[u8], offset: usize) -> Option<u32> {
            let slice = bytes.get(offset..offset + 4)?;
            Some(u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]))
        }

        fn cmap_format4_contains(bytes: &[u8], sub_off: usize, ch: char) -> bool {
            let cp = ch as u32;
            if cp > 0xFFFF {
                return false;
            }
            let cp16 = cp as u16;
            let Some(seg_count_x2) = read_u16(bytes, sub_off + 6) else {
                return false;
            };
            let seg_count = (seg_count_x2 / 2) as usize;
            let end_base = sub_off + 14;
            let start_base = end_base + 2 * seg_count + 2;
            let delta_base = start_base + 2 * seg_count;
            let range_base = delta_base + 2 * seg_count;

            for i in 0..seg_count {
                let Some(end_code) = read_u16(bytes, end_base + 2 * i) else {
                    return false;
                };
                if cp16 > end_code {
                    continue;
                }
                let Some(start_code) = read_u16(bytes, start_base + 2 * i) else {
                    return false;
                };
                if cp16 < start_code || (start_code == 0xFFFF && end_code == 0xFFFF) {
                    return false;
                }
                let Some(id_delta) = read_i16(bytes, delta_base + 2 * i) else {
                    return false;
                };
                let range_off_pos = range_base + 2 * i;
                let Some(id_range_offset) = read_u16(bytes, range_off_pos) else {
                    return false;
                };
                let glyph_id = if id_range_offset == 0 {
                    (cp16 as i32 + id_delta as i32) as u16
                } else {
                    let glyph_pos = range_off_pos
                        + id_range_offset as usize
                        + 2 * (cp16 as usize - start_code as usize);
                    let gid = read_u16(bytes, glyph_pos).unwrap_or(0);
                    if gid == 0 {
                        0
                    } else {
                        (gid as i32 + id_delta as i32) as u16
                    }
                };
                return glyph_id != 0;
            }
            false
        }

        fn cmap_format12_contains(bytes: &[u8], sub_off: usize, ch: char) -> bool {
            let cp = ch as u32;
            let Some(num_groups) = read_u32(bytes, sub_off + 12) else {
                return false;
            };
            let groups_base = sub_off + 16;
            for i in 0..num_groups as usize {
                let g_off = groups_base + i * 12;
                let (Some(start), Some(end), Some(start_gid)) = (
                    read_u32(bytes, g_off),
                    read_u32(bytes, g_off + 4),
                    read_u32(bytes, g_off + 8),
                ) else {
                    return false;
                };
                if cp >= start && cp <= end {
                    return start_gid + (cp - start) != 0;
                }
            }
            false
        }

        fn font_has_char(bytes: &[u8], ch: char) -> bool {
            let Some(num_tables) = read_u16(bytes, 4) else {
                return false;
            };
            let mut cmap_offset = None;
            for i in 0..num_tables as usize {
                let rec = 12 + i * 16;
                if bytes.get(rec..rec + 4) == Some(b"cmap") {
                    cmap_offset = read_u32(bytes, rec + 8).map(|v| v as usize);
                    break;
                }
            }
            let Some(cmap_off) = cmap_offset else {
                return false;
            };
            let Some(num_subtables) = read_u16(bytes, cmap_off + 2) else {
                return false;
            };
            for i in 0..num_subtables as usize {
                let enc_off = cmap_off + 4 + i * 8;
                let (Some(platform_id), Some(encoding_id), Some(rel_off)) = (
                    read_u16(bytes, enc_off),
                    read_u16(bytes, enc_off + 2),
                    read_u32(bytes, enc_off + 4),
                ) else {
                    continue;
                };
                let is_unicode = platform_id == 0
                    || (platform_id == 3 && (encoding_id == 1 || encoding_id == 10));
                if !is_unicode {
                    continue;
                }
                let sub_off = cmap_off + rel_off as usize;
                let Some(format) = read_u16(bytes, sub_off) else {
                    continue;
                };
                let found = match format {
                    4 => cmap_format4_contains(bytes, sub_off, ch),
                    12 => cmap_format12_contains(bytes, sub_off, ch),
                    _ => false,
                };
                if found {
                    return true;
                }
            }
            false
        }

        let required_iast = [
            'Ā', 'ā', 'Ī', 'ī', 'Ū', 'ū', 'Ṛ', 'ṛ', 'Ṁ', 'ṁ', 'Ṃ', 'ṃ', 'Ḥ', 'ḥ', 'Ṅ', 'ṅ', 'Ṭ',
            'ṭ', 'Ḍ', 'ḍ', 'Ṇ', 'ṇ', 'Ś', 'ś', 'Ṣ', 'ṣ',
        ];

        for font_path in [
            "C:\\Windows\\Fonts\\segoeui.ttf",
            "C:\\Windows\\Fonts\\consola.ttf",
        ] {
            let bytes = std::fs::read(font_path)
                .unwrap_or_else(|e| panic!("無法讀取字型檔案 {font_path}: {e}"));
            for &ch in &required_iast {
                assert!(
                    font_has_char(&bytes, ch),
                    "字型 {font_path} 的 cmap (format 4/12) 缺少關鍵 IAST 字元 '{ch}' (U+{:04X})",
                    ch as u32
                );
            }
        }
    }

    #[cfg(feature = "ui")]
    #[test]
    fn test_parse_fc_output_line_with_index_and_filter() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "atg_lib_fc_parse_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp_dir);
        std::fs::create_dir_all(&tmp_dir).unwrap();

        let valid_ttc = tmp_dir.join("NotoSansCJK-Regular.ttc");
        let bitmap_pcf = tmp_dir.join("10x20.pcf.gz");
        std::fs::write(&valid_ttc, b"dummy").unwrap();
        std::fs::write(&bitmap_pcf, b"dummy").unwrap();

        let line_valid = format!("{}\t3", valid_ttc.display());
        assert_eq!(parse_fc_output_line(&line_valid), Some((valid_ttc.clone(), 3)));

        let line_no_idx = format!("{}", valid_ttc.display());
        assert_eq!(parse_fc_output_line(&line_no_idx), Some((valid_ttc, 0)));

        let line_bitmap = format!("{}\t0", bitmap_pcf.display());
        assert_eq!(parse_fc_output_line(&line_bitmap), None);
        assert_eq!(parse_fc_output_line("   "), None);

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[cfg(feature = "ui")]
    #[test]
    fn test_scan_dirs_for_best_cjk_font_prefers_user_cjk_regular() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "atg_lib_cjk_scan_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp_dir);
        let sub_dir = tmp_dir.join("google-noto-cjk");
        std::fs::create_dir_all(&sub_dir).unwrap();

        let latin_ttf = tmp_dir.join("LatinOnly.ttf");
        let bold_ttc = sub_dir.join("NotoSansCJK-Bold.ttc");
        let regular_ttc = sub_dir.join("NotoSansCJK-Regular.ttc");
        std::fs::write(&latin_ttf, b"dummy").unwrap();
        std::fs::write(&bold_ttc, b"dummy").unwrap();
        std::fs::write(&regular_ttc, b"dummy").unwrap();

        let picked = scan_dirs_for_best_cjk_font(&[tmp_dir.clone()]);
        assert_eq!(picked, Some(regular_ttc));

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[cfg(all(feature = "ui", target_os = "linux"))]
    #[test]
    fn test_resolve_cjk_font_finds_system_or_user_font_on_linux() {
        let resolved = resolve_cjk_font_path_and_index();
        assert!(
            resolved.is_some(),
            "Linux 環境應能透過 fontconfig 或字型目錄掃描自動找到系統或使用者安裝的 CJK 字型"
        );
        let (path, _idx) = resolved.unwrap();
        assert!(path.is_file(), "解析出之字型路徑必須存在: {}", path.display());
    }

    #[cfg(all(feature = "ui", target_os = "linux"))]
    #[test]
    fn test_configure_cjk_fonts_loads_distinct_latin_indic_and_symbol_fallbacks_on_linux() {
        let defs = build_cjk_font_definitions();
        let cjk = defs
            .font_data
            .get("atg_cjk")
            .expect("Linux 應已載入 atg_cjk 字型");
        let latin = defs
            .font_data
            .get("atg_latin_ext")
            .expect("Linux 應已載入獨立之 atg_latin_ext 字型（不可被 CJK 遮蔽）");
        assert_ne!(
            cjk.font.as_ref(),
            latin.font.as_ref(),
            "atg_latin_ext 不可與 atg_cjk 重複載入同一字型檔"
        );

        let has_devanagari = [
            "/usr/share/fonts/truetype/noto/NotoSansDevanagari-Regular.ttf",
            "/usr/share/fonts/google-noto/NotoSansDevanagari-Regular.ttf",
            "/usr/share/fonts/noto/NotoSansDevanagari-Regular.ttf",
            "/usr/share/fonts/truetype/lohit-devanagari/Lohit-Devanagari.ttf",
        ]
        .iter()
        .any(|p| std::path::Path::new(p).is_file());
        if has_devanagari {
            assert!(
                defs.font_data.contains_key("atg_indic"),
                "系統已安裝 Devanagari 字型時應載入 atg_indic"
            );
        }

        let has_symbols = [
            "/usr/share/fonts/truetype/noto/NotoSansSymbols2-Regular.ttf",
            "/usr/share/fonts/noto/NotoSansSymbols2-Regular.ttf",
            "/usr/share/fonts/google-noto/NotoSansSymbols2-Regular.ttf",
            "/usr/share/fonts/truetype/noto/NotoSansSymbols-Regular.ttf",
            "/usr/share/fonts/noto/NotoSansSymbols-Regular.ttf",
            "/usr/share/fonts/google-noto/NotoSansSymbols-Regular.ttf",
        ]
        .iter()
        .any(|p| std::path::Path::new(p).is_file());
        if has_symbols {
            assert!(
                defs.font_data.keys().any(|k| k.starts_with("atg_sym_")),
                "系統已安裝 Noto Sans Symbols 字型時應載入至少一個 atg_sym_* 向量符號回退字型"
            );
        }
    }
}
