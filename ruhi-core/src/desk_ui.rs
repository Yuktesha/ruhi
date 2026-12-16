//! Cross-platform Headless Input Desk UI Abstraction (`ruhi::desk_ui`).
//!
//! Single source of truth for RuhI's Floating Input Desk:
//! - Unified dark/light theme palette & CSS/Win32 BGR tokens (`DeskThemePalette`, `DeskCssTokens`)
//! - Display mode & drag behavior normalizers (`normalize_desk_display_mode`, `normalize_desk_drag_behavior`)
//! - Auto desk defaults & line-char clamping (`compute_auto_desk_defaults`, `compute_effective_max_comp_chars`)
//! - Caret-aware / fixed / temporary-drag positioning (`resolve_desk_position`)
//! - Post-drag release state machine (`evaluate_desk_drag_release`)

use serde::{Deserialize, Serialize};

/// Platform-neutral 24-bit sRGB color token.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RgbColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl RgbColor {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Convert to Win32 `COLORREF` (`0x00BBGGRR`).
    pub const fn to_colorref_bgr(self) -> u32 {
        ((self.b as u32) << 16) | ((self.g as u32) << 8) | (self.r as u32)
    }

    /// Format as uppercase `#RRGGBB` CSS hex string.
    pub fn to_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    /// Format as CSS `rgba(r, g, b, a)` string with 2-decimal alpha.
    pub fn to_css_rgba(self, alpha: f32) -> String {
        format!(
            "rgba({}, {}, {}, {:.2})",
            self.r,
            self.g,
            self.b,
            alpha.clamp(0.0, 1.0)
        )
    }
}

/// Canonical color palette for both Windows TSF (GDI + DWM) and Linux/macOS UIs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeskThemePalette {
    pub bg_main: RgbColor,
    pub bg_comp: RgbColor,
    pub bg_cand: RgbColor,
    pub comp_fg: RgbColor,
    pub cand_fg: RgbColor,
    pub badge_fg: RgbColor,
    pub badge_bg: RgbColor,
    pub meta_fg: RgbColor,
    pub cand_active_bg: RgbColor,
    pub cand_active_fg: RgbColor,
    pub caret_and_num: RgbColor,
    pub border: RgbColor,
    pub sep: RgbColor,
    pub ovr_fg: RgbColor,
}

impl DeskThemePalette {
    /// Return the canonical obsidian-gold (dark) or xuan-paper-gold (light) palette.
    pub const fn for_theme(is_dark: bool) -> Self {
        if is_dark {
            Self {
                bg_main: RgbColor::new(0x12, 0x14, 0x1A),
                bg_comp: RgbColor::new(0x17, 0x1A, 0x22),
                bg_cand: RgbColor::new(0x14, 0x17, 0x1F),
                comp_fg: RgbColor::new(0xF6, 0xF3, 0xEC),
                cand_fg: RgbColor::new(0xEA, 0xE6, 0xDC),
                badge_fg: RgbColor::new(0xE6, 0xC9, 0x8F),
                badge_bg: RgbColor::new(0x3C, 0x36, 0x2C),
                meta_fg: RgbColor::new(0xA8, 0xA0, 0x94),
                cand_active_bg: RgbColor::new(0x6E, 0x56, 0x29),
                cand_active_fg: RgbColor::new(0xFF, 0xFF, 0xFF),
                caret_and_num: RgbColor::new(0xD2, 0xAE, 0x6D),
                border: RgbColor::new(0xA3, 0x85, 0x52),
                sep: RgbColor::new(0x55, 0x4A, 0x37),
                ovr_fg: RgbColor::new(0xFF, 0xD3, 0xAE),
            }
        } else {
            Self {
                bg_main: RgbColor::new(0xFA, 0xF8, 0xF3),
                bg_comp: RgbColor::new(0xFF, 0xFB, 0xF7),
                bg_cand: RgbColor::new(0xF2, 0xEF, 0xEB),
                comp_fg: RgbColor::new(0x1D, 0x1B, 0x18),
                cand_fg: RgbColor::new(0x2A, 0x26, 0x20),
                badge_fg: RgbColor::new(0x6D, 0x4F, 0x16),
                badge_bg: RgbColor::new(0xEF, 0xE3, 0xCD),
                meta_fg: RgbColor::new(0x7B, 0x72, 0x6A),
                cand_active_bg: RgbColor::new(0x9E, 0x76, 0x2A),
                cand_active_fg: RgbColor::new(0x11, 0x11, 0x11),
                caret_and_num: RgbColor::new(0x94, 0x6B, 0x26),
                border: RgbColor::new(0xB0, 0x86, 0x3E),
                sep: RgbColor::new(0xE0, 0xD0, 0xB4),
                ovr_fg: RgbColor::new(0x8A, 0x33, 0x00),
            }
        }
    }
}

/// Pre-formatted CSS color and geometry tokens derived from [`DeskThemePalette`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeskCssTokens {
    pub bg: String,
    pub fg: String,
    pub border: String,
    pub badge_bg: String,
    pub badge_fg: String,
    pub meta_fg: String,
    pub sep_bg: String,
    pub sep_subtle: String,
    pub cand_active_bg: String,
    pub cand_active_fg: String,
    pub cand_fg: String,
    pub caret: String,
    pub ovr_fg: String,
    pub corner_radius_px: u32,
    pub border_width_px: f32,
}

impl DeskCssTokens {
    pub fn from_palette(palette: &DeskThemePalette, is_dark: bool, desk_opacity: u32) -> Self {
        let alpha = (desk_opacity.clamp(20, 100) as f32) / 100.0;
        Self {
            bg: palette.bg_main.to_css_rgba(alpha),
            fg: palette.comp_fg.to_hex(),
            border: palette.border.to_hex(),
            badge_bg: palette
                .caret_and_num
                .to_css_rgba(if is_dark { 0.22 } else { 0.28 }),
            badge_fg: palette.badge_fg.to_hex(),
            meta_fg: palette.meta_fg.to_hex(),
            sep_bg: palette.sep.to_hex(),
            sep_subtle: palette
                .border
                .to_css_rgba(if is_dark { 0.22 } else { 0.25 }),
            cand_active_bg: palette
                .caret_and_num
                .to_css_rgba(if is_dark { 0.30 } else { 0.40 }),
            cand_active_fg: palette.cand_active_fg.to_hex(),
            cand_fg: palette.cand_fg.to_hex(),
            caret: palette.caret_and_num.to_hex(),
            ovr_fg: palette.ovr_fg.to_hex(),
            corner_radius_px: 16,
            border_width_px: 1.5,
        }
    }
}

/// Combined theme bundle returned over C-ABI JSON for Linux/macOS frontends.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeskThemeBundle {
    pub is_dark: bool,
    pub desk_opacity: u32,
    pub palette: DeskThemePalette,
    pub css: DeskCssTokens,
}

impl DeskThemeBundle {
    pub fn build(is_dark: bool, desk_opacity: u32) -> Self {
        let clamped_opacity = desk_opacity.clamp(20, 100);
        let palette = DeskThemePalette::for_theme(is_dark);
        let css = DeskCssTokens::from_palette(&palette, is_dark, clamped_opacity);
        Self {
            is_dark,
            desk_opacity: clamped_opacity,
            palette,
            css,
        }
    }
}

/// Normalize `input_display_mode` to one of the four canonical identifiers.
pub fn normalize_desk_display_mode(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "floating_fixed" => "floating_fixed",
        "floating_follow" => "floating_follow",
        "inline_underline" => "inline_underline",
        _ => "smart_auto",
    }
}

/// Normalize `desk_drag_behavior` to `"temp_nudge"` or `"switch_to_fixed"`.
pub fn normalize_desk_drag_behavior(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "switch_to_fixed" | "pin_on_drag" | "fixed_on_drag" | "auto_fixed" => "switch_to_fixed",
        _ => "temp_nudge",
    }
}

/// Monitor-adaptive default typography and line wrap limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeskAutoDefaults {
    pub font_size: i32,
    pub candidate_font_size: i32,
    pub max_composition_chars: i32,
}

/// Compute comfortable `(font_size, candidate_font_size, max_composition_chars)` from logical monitor size.
pub fn compute_auto_desk_defaults(mon_w: i32, mon_h: i32) -> DeskAutoDefaults {
    let h = mon_h.max(600);
    let w = mon_w.max(800);
    let font_size = (((h as f64) * 0.024).round() as i32).clamp(22, 50);
    let cand_size = (((font_size as f64) * 0.72).round() as i32).clamp(16, 32);
    let max_chars = if w <= 1366 {
        18
    } else if w <= 1920 {
        22
    } else {
        25
    };
    DeskAutoDefaults {
        font_size,
        candidate_font_size: cand_size,
        max_composition_chars: max_chars,
    }
}

/// Cap per-line char count against full monitor width without shrinking early near the right edge.
pub fn compute_effective_max_comp_chars(mon_w: i32, font_size: i32, max_comp_chars: i32) -> i32 {
    let avail_px = (mon_w - 96).max(320);
    let usable_px = (avail_px - 60).max(240);
    let char_px = ((font_size as f64) * 1.02).max(1.0);
    let fit_chars = ((usable_px as f64) / char_px) as i32;
    max_comp_chars.min(fit_chars).max(4)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeskPos {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeskRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeskPositionInput {
    pub display_mode: String,
    pub fixed_pos: Option<DeskPos>,
    pub temp_drag_pos: Option<DeskPos>,
    pub has_valid_caret: bool,
    pub caret: DeskRect,
    #[serde(default)]
    pub caret_gap: i32,
    #[serde(default)]
    pub extra_grow_h: i32,
    pub monitor: DeskRect,
    pub win_w: i32,
    pub win_h: i32,
    pub max_comp_chars: i32,
    pub font_size: i32,
}

/// Resolve clamped `(x, y)` coordinates for the Floating Input Desk.
pub fn resolve_desk_position(input: &DeskPositionInput) -> DeskPos {
    let gx = input.monitor.x;
    let gy = input.monitor.y;
    let gw = input.monitor.w;
    let gh = input.monitor.h;
    let win_w = input.win_w;
    let win_h = input.win_h;
    let max_w = (gw - 32).max(320);
    let mode = normalize_desk_display_mode(&input.display_mode);

    let ref_w = max_w.min((((input.max_comp_chars as f64) * (input.font_size as f64) * 1.02) as i32) + 52);
    let mut fb_x = gx + ((gw - ref_w) / 2).max(16);
    if fb_x + win_w > gx + gw - 16 {
        fb_x = (gx + gw - win_w - 16).max(gx + 16);
    }
    let fb_y = gy + gh - win_h - 110;

    let (mut tx, ty) = if mode == "floating_fixed" {
        if let Some(fp) = input.fixed_pos {
            let mid_y = gy + gh / 2;
            let raw_fy = if fp.y >= mid_y {
                fp.y - input.extra_grow_h.max(0)
            } else {
                fp.y
            };
            (fp.x, raw_fy)
        } else {
            (fb_x, fb_y)
        }
    } else if let Some(tp) = input.temp_drag_pos {
        (tp.x, tp.y)
    } else if input.has_valid_caret {
        let mut x = input.caret.x;
        if x + win_w > gx + gw - 8 {
            x = (gx + gw - win_w - 8).max(gx + 8);
        }
        let below_y = input.caret.y + input.caret.h.max(1) + input.caret_gap;
        let y = if below_y + win_h <= gy + gh - 8 {
            below_y
        } else {
            input.caret.y - win_h - input.caret_gap
        };
        (x, y)
    } else {
        (fb_x, fb_y)
    };

    let min_x = gx + 8;
    let max_x = (gx + gw - win_w - 8).max(min_x);
    let min_y = gy + 8;
    let max_y = (gy + gh - win_h - 8).max(min_y);
    tx = tx.clamp(min_x, max_x);
    let clamped_y = ty.clamp(min_y, max_y);
    DeskPos { x: tx, y: clamped_y }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeskDragReleaseInput {
    pub display_mode: String,
    pub drag_behavior: String,
    pub fixed_pos: Option<DeskPos>,
    pub temp_drag_pos: Option<DeskPos>,
    pub moved: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeskDragSaveAction {
    pub x: i32,
    pub y: i32,
    pub switch_to_fixed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeskDragReleaseDecision {
    pub display_mode: String,
    pub fixed_pos: Option<DeskPos>,
    pub temp_drag_pos: Option<DeskPos>,
    pub save_action: Option<DeskDragSaveAction>,
}

/// Evaluate post-drag state transitions and persistence actions across platforms.
pub fn evaluate_desk_drag_release(input: &DeskDragReleaseInput) -> DeskDragReleaseDecision {
    let mode = normalize_desk_display_mode(&input.display_mode);
    let beh = normalize_desk_drag_behavior(&input.drag_behavior);

    if !input.moved {
        return DeskDragReleaseDecision {
            display_mode: mode.to_string(),
            fixed_pos: input.fixed_pos,
            temp_drag_pos: input.temp_drag_pos,
            save_action: None,
        };
    }

    if mode == "floating_fixed" {
        if let Some(fp) = input.fixed_pos {
            return DeskDragReleaseDecision {
                display_mode: "floating_fixed".to_string(),
                fixed_pos: Some(fp),
                temp_drag_pos: None,
                save_action: Some(DeskDragSaveAction {
                    x: fp.x,
                    y: fp.y,
                    switch_to_fixed: false,
                }),
            };
        }
    }

    if matches!(mode, "smart_auto" | "floating_follow") && beh == "switch_to_fixed" {
        if let Some(tp) = input.temp_drag_pos {
            return DeskDragReleaseDecision {
                display_mode: "floating_fixed".to_string(),
                fixed_pos: Some(tp),
                temp_drag_pos: None,
                save_action: Some(DeskDragSaveAction {
                    x: tp.x,
                    y: tp.y,
                    switch_to_fixed: true,
                }),
            };
        }
    }

    DeskDragReleaseDecision {
        display_mode: mode.to_string(),
        fixed_pos: input.fixed_pos,
        temp_drag_pos: input.temp_drag_pos,
        save_action: None,
    }
}

/// Normalize `mode_switch_key` to `"capslock"`, `"shift"`, or `"capslock_and_long_shift"`.
pub fn normalize_mode_switch_key(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "capslock" | "caps" | "caps_lock" | "caps_only" => "capslock",
        "shift" | "shift_only" | "short_shift" | "shift_tap" | "single_shift" => "shift",
        _ => "capslock_and_long_shift",
    }
}

/// Return status-bar hint for the empty-buffer mode-switch capsule toast.
pub fn mode_switch_toast_hint(mode_switch_key: &str) -> &'static str {
    match normalize_mode_switch_key(mode_switch_key) {
        "shift" => "單按 Shift 切換 · Shift+Space 全半形",
        "capslock" => "CapsLock 切換 · Shift+Space 全半形",
        _ => "CapsLock／長按 Shift 切換 · Shift+Space 全半形",
    }
}

/// Return IBus property menu hint for the mode toggle action.
pub fn mode_switch_menu_hint(mode_switch_key: &str) -> &'static str {
    match normalize_mode_switch_key(mode_switch_key) {
        "shift" => "單按 Shift 切換",
        "capslock" => "CapsLock 切換",
        _ => "CapsLock／長按 Shift 切換",
    }
}

/// Format plain auxiliary text for headless inline fallback (when no GTK overlay is available).
pub fn build_inline_headless_aux_text(
    mode_badge: &str,
    fullwidth_mode: bool,
    status_message: &str,
    has_manual_selection: bool,
) -> String {
    let fw = if fullwidth_mode { "·全" } else { "" };
    let msg = status_message.trim();
    if !msg.is_empty() {
        format!("[如喜 | {mode_badge}{fw}] {msg}")
    } else if has_manual_selection {
        format!("[如喜 | {mode_badge}{fw}] Enter 加／退詞 · Shift+Enter 抑制")
    } else {
        format!("[如喜 | {mode_badge}{fw}] 設定：系統列輸入法選單 → ⚙ 如喜偏好設定中心")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeskSurfaceKind {
    Hidden,
    FullDesk,
    InlineCompactBar,
    ModeToast,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeskActionId {
    LockComposition,
    RescueRecompute,
    OpenSettings,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeskActionButton {
    pub id: DeskActionId,
    pub label: String,
    pub tooltip: String,
    pub visible: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeskCompositionView {
    pub text: String,
    pub cursor_pos: usize,
    pub selection_start: i32,
    pub selection_end: i32,
    pub insert_mode: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeskCandidateItem {
    pub global_index: usize,
    pub key_label: String,
    pub text: String,
    pub is_active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeskCandidateView {
    pub items: Vec<DeskCandidateItem>,
    pub page_num: usize,
    pub total_pages: usize,
    pub page_size: usize,
    pub page_start: usize,
    pub active_global_idx: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeskStatusView {
    pub badge_text: String,
    pub show_insert_badge: bool,
    pub insert_mode: bool,
    pub insert_label: String,
    pub meta_text: String,
    pub show_top_separator: bool,
    pub actions: Vec<DeskActionButton>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeskViewModel {
    pub surface: DeskSurfaceKind,
    pub compact_layout: bool,
    pub composition: Option<DeskCompositionView>,
    pub show_cand_top_separator: bool,
    pub candidates: Option<DeskCandidateView>,
    pub status: Option<DeskStatusView>,
    pub toast_duration_ms: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeskViewInput {
    pub display_mode: String,
    pub drag_behavior: String,
    pub mode_switch_key: String,
    pub use_floating_desk: bool,
    pub is_mode_toggle: bool,
    pub has_buffer: bool,
    pub composed: String,
    pub preedit: String,
    pub cursor_pos: usize,
    pub selection_start: i32,
    pub selection_end: i32,
    pub insert_mode: bool,
    pub show_candidates: bool,
    pub candidates: Vec<String>,
    pub candidate_idx: usize,
    pub page_size: usize,
    pub quick_key_mode: String,
    pub status_message: String,
    pub mode_badge: String,
    pub fullwidth_mode: bool,
}

fn default_desk_actions(show_edit_actions: bool) -> Vec<DeskActionButton> {
    vec![
        DeskActionButton {
            id: DeskActionId::LockComposition,
            label: "鎖定".to_string(),
            tooltip: "鎖定輸入座既有字詞，後續插字不會重算改動（快速鍵：Ctrl+L）".to_string(),
            visible: show_edit_actions,
        },
        DeskActionButton {
            id: DeskActionId::RescueRecompute,
            label: "救援".to_string(),
            tooltip: "還原重算前字詞並鎖定；再按一次復原上一步（快速鍵：Ctrl+Z）".to_string(),
            visible: show_edit_actions,
        },
        DeskActionButton {
            id: DeskActionId::OpenSettings,
            label: "⚙".to_string(),
            tooltip: "開啟如喜偏好設定中心（外觀、字體、鍵盤切換與自訂詞庫）".to_string(),
            visible: true,
        },
    ]
}

/// Build the declarative cross-platform Input Desk [`DeskViewModel`] from session state + settings.
pub fn build_desk_view_model(input: &DeskViewInput) -> DeskViewModel {
    if input.is_mode_toggle && !input.has_buffer && !input.show_candidates {
        let fw = if input.fullwidth_mode { "·全形" } else { "" };
        return DeskViewModel {
            surface: DeskSurfaceKind::ModeToast,
            compact_layout: true,
            composition: None,
            show_cand_top_separator: false,
            candidates: None,
            status: Some(DeskStatusView {
                badge_text: format!("如喜 · {}{}", input.mode_badge, fw),
                show_insert_badge: false,
                insert_mode: input.insert_mode,
                insert_label: if input.insert_mode { "插入" } else { "覆蓋" }.to_string(),
                meta_text: mode_switch_toast_hint(&input.mode_switch_key).to_string(),
                show_top_separator: false,
                actions: default_desk_actions(false),
            }),
            toast_duration_ms: Some(1200),
        };
    }

    if !input.has_buffer && !input.show_candidates {
        return DeskViewModel {
            surface: DeskSurfaceKind::Hidden,
            compact_layout: true,
            composition: None,
            show_cand_top_separator: false,
            candidates: None,
            status: None,
            toast_duration_ms: None,
        };
    }

    let display_text = if !input.composed.is_empty() {
        &input.composed
    } else {
        &input.preedit
    };
    let composition = if input.use_floating_desk && !display_text.is_empty() {
        Some(DeskCompositionView {
            text: display_text.clone(),
            cursor_pos: input.cursor_pos,
            selection_start: if !input.composed.is_empty() {
                input.selection_start
            } else {
                -1
            },
            selection_end: if !input.composed.is_empty() {
                input.selection_end
            } else {
                -1
            },
            insert_mode: input.insert_mode,
        })
    } else {
        None
    };

    let has_visible_cands = input.show_candidates && !input.candidates.is_empty();
    let candidates_view = if has_visible_cands {
        let eff_page_size = if (1..=10).contains(&input.page_size) {
            input.page_size
        } else {
            9
        };
        let clamped_idx = if input.candidate_idx < input.candidates.len() {
            input.candidate_idx
        } else {
            0
        };
        let page_idx = clamped_idx / eff_page_size;
        let total_pages = (input.candidates.len() + eff_page_size - 1) / eff_page_size;
        let page_start = page_idx * eff_page_size;
        let page_end = (page_start + eff_page_size).min(input.candidates.len());
        let labels = if input.quick_key_mode == "asdf" {
            ["a", "s", "d", "f", "g", "h", "j", "k", "l", ";"]
        } else {
            ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"]
        };
        let mut items = Vec::with_capacity(page_end - page_start);
        for (offset, global_idx) in (page_start..page_end).enumerate() {
            let key_label = labels
                .get(offset)
                .map(|s| (*s).to_string())
                .unwrap_or_else(|| (offset + 1).to_string());
            items.push(DeskCandidateItem {
                global_index: global_idx,
                key_label,
                text: input.candidates[global_idx].clone(),
                is_active: global_idx == clamped_idx,
            });
        }
        Some(DeskCandidateView {
            items,
            page_num: page_idx + 1,
            total_pages,
            page_size: eff_page_size,
            page_start,
            active_global_idx: clamped_idx,
        })
    } else {
        None
    };

    let has_manual_sel = !input.composed.is_empty()
        && input.selection_start >= 0
        && input.selection_end > input.selection_start;
    let norm_mode = normalize_desk_display_mode(&input.display_mode);
    let norm_drag = normalize_desk_drag_behavior(&input.drag_behavior);
    let status_msg = input.status_message.trim();

    let meta_text = if let Some(ref cv) = candidates_view {
        format!(
            "第 {}/{} 頁 · PgUp/PgDn 翻頁 · Esc 關閉",
            cv.page_num, cv.total_pages
        )
    } else if !status_msg.is_empty() {
        status_msg.to_string()
    } else if has_manual_sel {
        "Enter 加／退詞 · Shift+Enter 抑制 · Esc 取消標記".to_string()
    } else if !input.use_floating_desk {
        "↓ 選字 · Enter 送出 · 點右側 ⚙ 開啟設定".to_string()
    } else if norm_mode == "floating_fixed" {
        "↓ 選字 · ↑ 選詞 · Enter 送出 · 拖曳底部固定位置".to_string()
    } else if norm_drag == "switch_to_fixed" {
        "↓ 選字 · ↑ 選詞 · Enter 送出 · 拖曳底部切換固定".to_string()
    } else {
        "↓ 選字 · ↑ 選詞 · Enter 送出 · 拖曳底部可暫移".to_string()
    };

    let fw = if input.fullwidth_mode { "·全" } else { "" };
    let surface = if input.use_floating_desk {
        DeskSurfaceKind::FullDesk
    } else {
        DeskSurfaceKind::InlineCompactBar
    };
    let compact_layout = composition.is_none() && candidates_view.is_none();

    DeskViewModel {
        surface,
        compact_layout,
        composition,
        show_cand_top_separator: input.use_floating_desk && has_visible_cands,
        candidates: candidates_view,
        status: Some(DeskStatusView {
            badge_text: format!("如喜 · {}{}", input.mode_badge, fw),
            show_insert_badge: true,
            insert_mode: input.insert_mode,
            insert_label: if input.insert_mode { "插入" } else { "覆蓋" }.to_string(),
            meta_text,
            show_top_separator: input.use_floating_desk || has_visible_cands,
            actions: default_desk_actions(input.has_buffer),
        }),
        toast_duration_ms: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_palette_bgr_hex_and_css_tokens_exact_parity() {
        let dark = DeskThemePalette::for_theme(true);
        assert_eq!(dark.bg_main.to_colorref_bgr(), 0x001A1412);
        assert_eq!(dark.bg_comp.to_colorref_bgr(), 0x00221A17);
        assert_eq!(dark.bg_cand.to_colorref_bgr(), 0x001F1714);
        assert_eq!(dark.cand_fg.to_colorref_bgr(), 0x00DCE6EA);
        assert_eq!(dark.badge_fg.to_colorref_bgr(), 0x008FC9E6);
        assert_eq!(dark.meta_fg.to_colorref_bgr(), 0x0094A0A8);
        assert_eq!(dark.comp_fg.to_colorref_bgr(), 0x00ECF3F6);
        assert_eq!(dark.cand_active_bg.to_colorref_bgr(), 0x0029566E);
        assert_eq!(dark.caret_and_num.to_colorref_bgr(), 0x006DAED2);
        assert_eq!(dark.border.to_colorref_bgr(), 0x005285A3);
        assert_eq!(dark.sep.to_colorref_bgr(), 0x00374A55);
        assert_eq!(dark.badge_bg.to_colorref_bgr(), 0x002C363C);

        let light = DeskThemePalette::for_theme(false);
        assert_eq!(light.bg_main.to_colorref_bgr(), 0x00F3F8FA);
        assert_eq!(light.bg_comp.to_colorref_bgr(), 0x00F7FBFF);
        assert_eq!(light.bg_cand.to_colorref_bgr(), 0x00EBEFF2);
        assert_eq!(light.cand_fg.to_colorref_bgr(), 0x0020262A);
        assert_eq!(light.badge_fg.to_colorref_bgr(), 0x00164F6D);
        assert_eq!(light.meta_fg.to_colorref_bgr(), 0x006A727B);
        assert_eq!(light.comp_fg.to_colorref_bgr(), 0x00181B1D);
        assert_eq!(light.cand_active_bg.to_colorref_bgr(), 0x002A769E);
        assert_eq!(light.caret_and_num.to_colorref_bgr(), 0x00266B94);
        assert_eq!(light.border.to_colorref_bgr(), 0x003E86B0);
        assert_eq!(light.sep.to_colorref_bgr(), 0x00B4D0E0);
        assert_eq!(light.badge_bg.to_colorref_bgr(), 0x00CDE3EF);

        let dark_bundle = DeskThemeBundle::build(true, 85);
        assert_eq!(dark_bundle.css.bg, "rgba(18, 20, 26, 0.85)");
        assert_eq!(dark_bundle.css.border, "#A38552");
        assert_eq!(dark_bundle.css.fg, "#F6F3EC");
        assert_eq!(dark_bundle.css.caret, "#D2AE6D");

        let light_bundle = DeskThemeBundle::build(false, 80);
        assert_eq!(light_bundle.css.bg, "rgba(250, 248, 243, 0.80)");
        assert_eq!(light_bundle.css.border, "#B0863E");
        assert_eq!(light_bundle.css.fg, "#1D1B18");
        assert_eq!(light_bundle.css.caret, "#946B26");
    }

    #[test]
    fn test_normalizers_and_auto_defaults() {
        assert_eq!(normalize_desk_display_mode("floating_fixed"), "floating_fixed");
        assert_eq!(normalize_desk_display_mode("FLOATING_FOLLOW"), "floating_follow");
        assert_eq!(normalize_desk_display_mode("inline_underline"), "inline_underline");
        assert_eq!(normalize_desk_display_mode("unknown"), "smart_auto");

        assert_eq!(normalize_desk_drag_behavior("switch_to_fixed"), "switch_to_fixed");
        assert_eq!(normalize_desk_drag_behavior("pin_on_drag"), "switch_to_fixed");
        assert_eq!(normalize_desk_drag_behavior("temp_nudge"), "temp_nudge");
        assert_eq!(normalize_desk_drag_behavior("other"), "temp_nudge");

        assert_eq!(
            compute_auto_desk_defaults(1366, 768),
            DeskAutoDefaults {
                font_size: 22,
                candidate_font_size: 16,
                max_composition_chars: 18,
            }
        );
        assert_eq!(
            compute_auto_desk_defaults(1920, 1080),
            DeskAutoDefaults {
                font_size: 26,
                candidate_font_size: 19,
                max_composition_chars: 22,
            }
        );
        assert_eq!(
            compute_auto_desk_defaults(2560, 1440),
            DeskAutoDefaults {
                font_size: 35,
                candidate_font_size: 25,
                max_composition_chars: 25,
            }
        );
        assert_eq!(
            compute_auto_desk_defaults(3840, 2160),
            DeskAutoDefaults {
                font_size: 50,
                candidate_font_size: 32,
                max_composition_chars: 25,
            }
        );
        assert_eq!(compute_effective_max_comp_chars(3072, 64, 15), 15);
        assert_eq!(compute_effective_max_comp_chars(1366, 64, 25), 18);
    }

    #[test]
    fn test_resolve_desk_position_modes_and_clamping() {
        let mon = DeskRect { x: 0, y: 0, w: 1920, h: 1080 };
        let caret = DeskRect { x: 300, y: 200, w: 2, h: 24 };

        // Follow modes with saved fixed_pos and no temp_drag_pos follow caret
        let follow = resolve_desk_position(&DeskPositionInput {
            display_mode: "smart_auto".to_string(),
            fixed_pos: Some(DeskPos { x: 500, y: 300 }),
            temp_drag_pos: None,
            has_valid_caret: true,
            caret,
            caret_gap: 4,
            extra_grow_h: 0,
            monitor: mon,
            win_w: 400,
            win_h: 140,
            max_comp_chars: 15,
            font_size: 64,
        });
        assert_eq!(follow, DeskPos { x: 300, y: 228 });

        // Temp drag overrides caret until cleared
        let nudged = resolve_desk_position(&DeskPositionInput {
            display_mode: "smart_auto".to_string(),
            fixed_pos: Some(DeskPos { x: 500, y: 300 }),
            temp_drag_pos: Some(DeskPos { x: 650, y: 400 }),
            has_valid_caret: true,
            caret,
            caret_gap: 4,
            extra_grow_h: 0,
            monitor: mon,
            win_w: 400,
            win_h: 140,
            max_comp_chars: 15,
            font_size: 64,
        });
        assert_eq!(nudged, DeskPos { x: 650, y: 400 });

        // floating_fixed expands upward if placed in bottom half of screen with extra_grow_h
        let fixed_up = resolve_desk_position(&DeskPositionInput {
            display_mode: "floating_fixed".to_string(),
            fixed_pos: Some(DeskPos { x: 500, y: 700 }),
            temp_drag_pos: None,
            has_valid_caret: true,
            caret,
            caret_gap: 0,
            extra_grow_h: 60,
            monitor: mon,
            win_w: 400,
            win_h: 140,
            max_comp_chars: 15,
            font_size: 64,
        });
        assert_eq!(fixed_up, DeskPos { x: 500, y: 640 });

        // Caret near bottom flips above caret
        let flipped = resolve_desk_position(&DeskPositionInput {
            display_mode: "floating_follow".to_string(),
            fixed_pos: None,
            temp_drag_pos: None,
            has_valid_caret: true,
            caret: DeskRect { x: 300, y: 980, w: 2, h: 24 },
            caret_gap: 4,
            extra_grow_h: 0,
            monitor: mon,
            win_w: 400,
            win_h: 140,
            max_comp_chars: 15,
            font_size: 64,
        });
        assert_eq!(flipped, DeskPos { x: 300, y: 980 - 140 - 4 });

        // Clamping out-of-bounds fixed_pos
        let clamped = resolve_desk_position(&DeskPositionInput {
            display_mode: "floating_fixed".to_string(),
            fixed_pos: Some(DeskPos { x: -50, y: 5000 }),
            temp_drag_pos: None,
            has_valid_caret: false,
            caret: DeskRect { x: 0, y: 0, w: 0, h: 0 },
            caret_gap: 4,
            extra_grow_h: 0,
            monitor: mon,
            win_w: 400,
            win_h: 140,
            max_comp_chars: 15,
            font_size: 64,
        });
        assert_eq!(clamped, DeskPos { x: 8, y: 1080 - 140 - 8 });
    }

    #[test]
    fn test_evaluate_desk_drag_release_branches() {
        let d_temp = evaluate_desk_drag_release(&DeskDragReleaseInput {
            display_mode: "smart_auto".to_string(),
            drag_behavior: "temp_nudge".to_string(),
            fixed_pos: Some(DeskPos { x: 100, y: 100 }),
            temp_drag_pos: Some(DeskPos { x: 620, y: 410 }),
            moved: true,
        });
        assert_eq!(d_temp.display_mode, "smart_auto");
        assert_eq!(d_temp.save_action, None);

        let d_switch = evaluate_desk_drag_release(&DeskDragReleaseInput {
            display_mode: "smart_auto".to_string(),
            drag_behavior: "switch_to_fixed".to_string(),
            fixed_pos: Some(DeskPos { x: 100, y: 100 }),
            temp_drag_pos: Some(DeskPos { x: 620, y: 410 }),
            moved: true,
        });
        assert_eq!(d_switch.display_mode, "floating_fixed");
        assert_eq!(d_switch.fixed_pos, Some(DeskPos { x: 620, y: 410 }));
        assert_eq!(d_switch.temp_drag_pos, None);
        assert_eq!(
            d_switch.save_action,
            Some(DeskDragSaveAction {
                x: 620,
                y: 410,
                switch_to_fixed: true,
            })
        );

        let d_inline = evaluate_desk_drag_release(&DeskDragReleaseInput {
            display_mode: "inline_underline".to_string(),
            drag_behavior: "switch_to_fixed".to_string(),
            fixed_pos: Some(DeskPos { x: 100, y: 100 }),
            temp_drag_pos: Some(DeskPos { x: 620, y: 410 }),
            moved: true,
        });
        assert_eq!(d_inline.display_mode, "inline_underline");
        assert_eq!(d_inline.save_action, None);

        let d_fixed = evaluate_desk_drag_release(&DeskDragReleaseInput {
            display_mode: "floating_fixed".to_string(),
            drag_behavior: "temp_nudge".to_string(),
            fixed_pos: Some(DeskPos { x: 620, y: 410 }),
            temp_drag_pos: None,
            moved: true,
        });
        assert_eq!(
            d_fixed.save_action,
            Some(DeskDragSaveAction {
                x: 620,
                y: 410,
                switch_to_fixed: false,
            })
        );
    }

    fn base_view_input() -> DeskViewInput {
        DeskViewInput {
            display_mode: "smart_auto".to_string(),
            drag_behavior: "temp_nudge".to_string(),
            mode_switch_key: "capslock_and_long_shift".to_string(),
            use_floating_desk: true,
            is_mode_toggle: false,
            has_buffer: true,
            composed: "如喜".to_string(),
            preedit: String::new(),
            cursor_pos: 2,
            selection_start: -1,
            selection_end: -1,
            insert_mode: true,
            show_candidates: false,
            candidates: Vec::new(),
            candidate_idx: 0,
            page_size: 9,
            quick_key_mode: "1234".to_string(),
            status_message: String::new(),
            mode_badge: "通".to_string(),
            fullwidth_mode: false,
        }
    }

    #[test]
    fn test_build_desk_view_model_surfaces_and_hints() {
        // 1. Hidden when empty buffer and not mode toggle
        let mut hidden_in = base_view_input();
        hidden_in.has_buffer = false;
        hidden_in.composed.clear();
        let vm_hidden = build_desk_view_model(&hidden_in);
        assert_eq!(vm_hidden.surface, DeskSurfaceKind::Hidden);
        assert!(vm_hidden.status.is_none());

        // 2. ModeToast when toggling mode on empty buffer
        let mut toast_in = hidden_in.clone();
        toast_in.is_mode_toggle = true;
        toast_in.mode_switch_key = "shift".to_string();
        toast_in.fullwidth_mode = true;
        let vm_toast = build_desk_view_model(&toast_in);
        assert_eq!(vm_toast.surface, DeskSurfaceKind::ModeToast);
        assert_eq!(vm_toast.toast_duration_ms, Some(1200));
        let st_toast = vm_toast.status.unwrap();
        assert_eq!(st_toast.badge_text, "如喜 · 通·全形");
        assert!(st_toast.meta_text.contains("單按 Shift"));
        assert!(!st_toast.actions[0].visible);
        assert!(st_toast.actions[2].visible);

        // 3. FullDesk with candidates ("asdf" labels + pagination)
        let mut cand_in = base_view_input();
        cand_in.show_candidates = true;
        cand_in.quick_key_mode = "asdf".to_string();
        cand_in.page_size = 2;
        cand_in.candidates = vec!["一".into(), "二".into(), "三".into()];
        cand_in.candidate_idx = 2;
        let vm_cand = build_desk_view_model(&cand_in);
        assert_eq!(vm_cand.surface, DeskSurfaceKind::FullDesk);
        assert!(!vm_cand.compact_layout);
        assert!(vm_cand.show_cand_top_separator);
        let cv = vm_cand.candidates.unwrap();
        assert_eq!(cv.page_num, 2);
        assert_eq!(cv.total_pages, 2);
        assert_eq!(cv.items.len(), 1);
        assert_eq!(cv.items[0].key_label, "a");
        assert_eq!(cv.items[0].text, "三");
        assert!(cv.items[0].is_active);
        assert_eq!(vm_cand.status.unwrap().meta_text, "第 2/2 頁 · PgUp/PgDn 翻頁 · Esc 關閉");

        // 4. FullDesk drag hint variants
        let mut fixed_in = base_view_input();
        fixed_in.display_mode = "floating_fixed".to_string();
        assert!(build_desk_view_model(&fixed_in)
            .status
            .unwrap()
            .meta_text
            .contains("拖曳底部固定位置"));

        let mut sw_in = base_view_input();
        sw_in.drag_behavior = "switch_to_fixed".to_string();
        assert!(build_desk_view_model(&sw_in)
            .status
            .unwrap()
            .meta_text
            .contains("拖曳底部切換固定"));

        // 5. InlineCompactBar hides composition & top cand sep, keeps gear visible
        let mut inline_in = base_view_input();
        inline_in.use_floating_desk = false;
        let vm_inline = build_desk_view_model(&inline_in);
        assert_eq!(vm_inline.surface, DeskSurfaceKind::InlineCompactBar);
        assert!(vm_inline.compact_layout);
        assert!(vm_inline.composition.is_none());
        assert!(!vm_inline.show_cand_top_separator);
        let st_inline = vm_inline.status.unwrap();
        assert!(!st_inline.show_top_separator);
        assert!(st_inline.meta_text.contains("⚙"));
        assert!(st_inline.actions.iter().all(|a| a.visible));

        // 6. Headless inline fallback text
        assert!(build_inline_headless_aux_text("通", false, "", false).contains("偏好設定中心"));
    }
}
