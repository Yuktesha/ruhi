/// RuhI (如喜) Windows 11 TSF - 使用者自建詞與厭惡抑制詞對話框與持久化模組
/// ruhi-tsf/src/user_word_dialog.rs

use std::collections::HashSet;
use std::ffi::c_void;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use windows::core::PCWSTR;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use crate::about_dialog::{
    apply_dwm_window_theme, blit_premul_rgba_over_bgra_dib, compute_centered_window_rect,
    create_hicon_from_premul_rgba, create_ui_font, draw_wide_text, render_ruhi_icon_premul_rgba,
    resolve_about_dark_theme,
};
use crate::logger;
use crate::service::RuhiPaths;

/// 確認對話框語意色調（一般新增操作 vs. 刪除／抑制破壞性操作）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfirmDialogTone {
    Primary,
    Destructive,
}

/// 確認對話框回傳選項
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfirmDialogChoice {
    Cancel,
    Confirm,
    ConfirmAndEdit,
}

/// 標記選取範圍後按 Enter / Shift+Enter 的動作分派
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionEnterAction {
    AddCustomWord,
    DeleteCustomWord,
    SuppressBuiltinWord,
}

/// 依據目前詞彙是否已存在於自建詞庫與 Shift 鍵狀態，決定選取範圍按 Enter 的動作
pub fn resolve_selection_enter_action(
    paths: &RuhiPaths,
    word: &str,
    is_shift: bool,
) -> SelectionEnterAction {
    if is_in_user_dict(paths, word) {
        SelectionEnterAction::DeleteCustomWord
    } else if is_shift {
        SelectionEnterAction::SuppressBuiltinWord
    } else {
        SelectionEnterAction::AddCustomWord
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ConfirmDialogPalette {
    pub bg_main: COLORREF,
    pub bg_footer: COLORREF,
    pub divider: COLORREF,
    pub ink_primary: COLORREF,
    pub ink_secondary: COLORREF,
    pub accent: COLORREF,
    pub primary_bg: COLORREF,
    pub primary_bg_hover: COLORREF,
    pub primary_bg_pressed: COLORREF,
    pub primary_border: COLORREF,
    pub primary_text: COLORREF,
    pub extra_bg: COLORREF,
    pub extra_bg_hover: COLORREF,
    pub extra_bg_pressed: COLORREF,
    pub extra_border: COLORREF,
    pub extra_text: COLORREF,
    pub secondary_bg: COLORREF,
    pub secondary_bg_hover: COLORREF,
    pub secondary_bg_pressed: COLORREF,
    pub secondary_border: COLORREF,
    pub secondary_text: COLORREF,
    pub chk_bg: COLORREF,
    pub chk_border: COLORREF,
    pub chk_border_hover: COLORREF,
    pub chk_checked_bg: COLORREF,
    pub chk_check_mark: COLORREF,
    pub focus_ring: COLORREF,
}

impl ConfirmDialogPalette {
    pub(crate) fn for_theme(is_dark: bool, tone: ConfirmDialogTone) -> Self {
        if is_dark {
            let (
                accent,
                primary_bg,
                primary_bg_hover,
                primary_bg_pressed,
                primary_border,
                extra_bg,
                extra_bg_hover,
                extra_bg_pressed,
                extra_text,
            ) = match tone {
                ConfirmDialogTone::Primary => (
                    COLORREF(0x0099D334), // #34D399
                    COLORREF(0x00699605), // #059669
                    COLORREF(0x0081B910), // #10B981
                    COLORREF(0x00577804), // #047857
                    COLORREF(0x0081B910), // #10B981
                    COLORREF(0x00323B24), // #243B32
                    COLORREF(0x003F4A2D), // #2D4A3F
                    COLORREF(0x0028301D), // #1D3028
                    COLORREF(0x00F1F8E8), // #E8F8F1
                ),
                ConfirmDialogTone::Destructive => (
                    COLORREF(0x007171F8), // #F87171
                    COLORREF(0x002626DC), // #DC2626
                    COLORREF(0x004444EF), // #EF4444
                    COLORREF(0x001C1CB9), // #B91C1C
                    COLORREF(0x004444EF), // #EF4444
                    COLORREF(0x0024243B), // #3B2424
                    COLORREF(0x002C2C4D), // #4D2C2C
                    COLORREF(0x001C1C30), // #301C1C
                    COLORREF(0x00E2E2FE), // #FEE2E2
                ),
            };
            Self {
                bg_main: COLORREF(0x00221E1E),            // #1E1E22
                bg_footer: COLORREF(0x001E1A1A),          // #1A1A1E
                divider: COLORREF(0x00423A3A),            // #3A3A42
                ink_primary: COLORREF(0x00ECE8E8),        // #E8E8EC
                ink_secondary: COLORREF(0x00C2B8B8),      // #B8B8C2
                accent,
                primary_bg,
                primary_bg_hover,
                primary_bg_pressed,
                primary_border,
                primary_text: COLORREF(0x00FFFFFF),       // #FFFFFF
                extra_bg,
                extra_bg_hover,
                extra_bg_pressed,
                extra_border: accent,
                extra_text,
                secondary_bg: COLORREF(0x00352D2D),       // #2D2D35
                secondary_bg_hover: COLORREF(0x00463B3B), // #3B3B46
                secondary_bg_pressed: COLORREF(0x00292323), // #232329
                secondary_border: COLORREF(0x005E5252),   // #52525E
                secondary_text: COLORREF(0x00ECE8E8),     // #E8E8EC
                chk_bg: COLORREF(0x002E2727),             // #27272E
                chk_border: COLORREF(0x00665A5A),         // #5A5A66
                chk_border_hover: COLORREF(0x00928282),   // #828292
                chk_checked_bg: primary_bg,
                chk_check_mark: COLORREF(0x00FFFFFF),
                focus_ring: COLORREF(0x00ECE8E8),         // #E8E8EC
            }
        } else {
            let (
                accent,
                primary_bg,
                primary_bg_hover,
                primary_bg_pressed,
                primary_border,
                extra_bg,
                extra_bg_hover,
                extra_bg_pressed,
                extra_text,
            ) = match tone {
                ConfirmDialogTone::Primary => (
                    COLORREF(0x00577804), // #047857
                    COLORREF(0x00699605), // #059669
                    COLORREF(0x00577804), // #047857
                    COLORREF(0x00465F06), // #065F46
                    COLORREF(0x00577804), // #047857
                    COLORREF(0x00EEF4E6), // #E6F4EE
                    COLORREF(0x00E1ECD3), // #D3ECE1
                    COLORREF(0x00D3E2BF), // #BFE2D3
                    COLORREF(0x00465F06), // #065F46
                ),
                ConfirmDialogTone::Destructive => (
                    COLORREF(0x001C1CB9), // #B91C1C
                    COLORREF(0x002626DC), // #DC2626
                    COLORREF(0x001C1CB9), // #B91C1C
                    COLORREF(0x001B1B99), // #991B1B
                    COLORREF(0x001C1CB9), // #B91C1C
                    COLORREF(0x00E2E2FE), // #FEE2E2
                    COLORREF(0x00CACAFE), // #FECACA
                    COLORREF(0x00A5A5FC), // #FCA5A5
                    COLORREF(0x001B1B99), // #991B1B
                ),
            };
            Self {
                bg_main: COLORREF(0x00F0F5F7),            // #F7F5F0
                bg_footer: COLORREF(0x00E5EDF0),          // #F0EDE5
                divider: COLORREF(0x00CDD7DD),            // #DDD7CD
                ink_primary: COLORREF(0x00211D1C),        // #1C1D21
                ink_secondary: COLORREF(0x00574D4A),      // #4A4D57
                accent,
                primary_bg,
                primary_bg_hover,
                primary_bg_pressed,
                primary_border,
                primary_text: COLORREF(0x00FFFFFF),       // #FFFFFF
                extra_bg,
                extra_bg_hover,
                extra_bg_pressed,
                extra_border: accent,
                extra_text,
                secondary_bg: COLORREF(0x00DAE3E7),       // #E7E3DA
                secondary_bg_hover: COLORREF(0x00CAD6DC), // #DCD6CA
                secondary_bg_pressed: COLORREF(0x00BAC8CF), // #CFC8BA
                secondary_border: COLORREF(0x00A8B6BD),   // #BDB6A8
                secondary_text: COLORREF(0x00211D1C),     // #1C1D21
                chk_bg: COLORREF(0x00FFFFFF),             // #FFFFFF
                chk_border: COLORREF(0x0088949A),         // #9A9488
                chk_border_hover: COLORREF(0x0050575A),   // #5A5750
                chk_checked_bg: primary_bg,
                chk_check_mark: COLORREF(0x00FFFFFF),
                focus_ring: COLORREF(0x00211D1C),         // #1C1D21
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConfirmFocus {
    Yes,
    Extra,
    No,
    Checkbox,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConfirmHitTarget {
    None,
    Yes,
    Extra,
    No,
    Checkbox,
}

struct ConfirmDialogLayout {
    client_w: i32,
    client_h: i32,
    icon_rect: RECT,
    instr_rect: RECT,
    divider_top_y: i32,
    content_rect: RECT,
    footer_top: i32,
    chk_box_rect: RECT,
    chk_label_rect: RECT,
    chk_hit_rect: RECT,
    yes_rect: RECT,
    extra_rect: RECT,
    no_rect: RECT,
}

struct ConfirmDialogState {
    is_dark: bool,
    tone: ConfirmDialogTone,
    dpi_scale: f32,
    instruction: String,
    content: String,
    verification_text: String,
    extra_confirm_label: Option<String>,
    checked: bool,
    choice: ConfirmDialogChoice,
    closed: bool,
    focus: ConfirmFocus,
    hovered: ConfirmHitTarget,
    pressed: ConfirmHitTarget,
    tracking_mouse: bool,
    ruhi_icon_premul: Option<(u32, u32, Vec<u8>)>,
    layout: ConfirmDialogLayout,
}

#[inline]
fn pt_in_rect(rc: &RECT, x: i32, y: i32) -> bool {
    x >= rc.left && x < rc.right && y >= rc.top && y < rc.bottom
}

#[inline]
fn mouse_coords(lparam: LPARAM) -> (i32, i32) {
    let raw = lparam.0 as u32;
    ((raw & 0xFFFF) as i16 as i32, ((raw >> 16) & 0xFFFF) as i16 as i32)
}

unsafe fn measure_wrapped_text_height(hdc: HDC, font: HFONT, text: &str, max_w: i32) -> i32 {
    if text.is_empty() || max_w <= 0 {
        return 0;
    }
    let old_font = SelectObject(hdc, font);
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: max_w,
        bottom: 0,
    };
    DrawTextW(hdc, &mut wide, &mut rc, DT_LEFT | DT_WORDBREAK | DT_CALCRECT);
    SelectObject(hdc, old_font);
    (rc.bottom - rc.top).max(0)
}

unsafe fn measure_single_line_width(hdc: HDC, font: HFONT, text: &str) -> i32 {
    if text.is_empty() {
        return 0;
    }
    let old_font = SelectObject(hdc, font);
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    DrawTextW(
        hdc,
        &mut wide,
        &mut rc,
        DT_LEFT | DT_SINGLELINE | DT_CALCRECT,
    );
    SelectObject(hdc, old_font);
    (rc.right - rc.left).max(0)
}

unsafe fn compute_confirm_layout(
    dpi_scale: f32,
    instruction: &str,
    content: &str,
    verification_text: &str,
    extra_confirm_label: Option<&str>,
) -> ConfirmDialogLayout {
    let sc = |v: f32| -> i32 { (v * dpi_scale).round() as i32 };
    let pad_x = sc(24.0);
    let top_y = sc(20.0);
    let icon_sz = sc(36.0);
    let icon_gap = sc(12.0);
    let btn_w = sc(88.0);
    let btn_h = sc(34.0);
    let btn_gap = sc(10.0);
    let footer_h = sc(60.0);
    let has_verif = !verification_text.trim().is_empty();
    let has_extra = extra_confirm_label.is_some();

    let screen_dc = GetDC(None);
    let mem_dc = CreateCompatibleDC(screen_dc);
    let _ = ReleaseDC(None, screen_dc);

    let font_instr = create_ui_font(sc(17.0), FW_SEMIBOLD.0 as i32);
    let font_body = create_ui_font(sc(14.0), FW_NORMAL.0 as i32);
    let font_btn = create_ui_font(sc(13.5), FW_SEMIBOLD.0 as i32);
    let font_verif = create_ui_font(sc(13.0), FW_NORMAL.0 as i32);

    let verif_text_w = if has_verif && !mem_dc.0.is_null() {
        measure_single_line_width(mem_dc, font_verif, verification_text)
    } else {
        0
    };
    let extra_btn_w = if let Some(elbl) = extra_confirm_label {
        let tw = if !mem_dc.0.is_null() {
            measure_single_line_width(mem_dc, font_btn, elbl)
        } else {
            sc(96.0)
        };
        (tw + sc(28.0)).max(sc(126.0))
    } else {
        0
    };

    let chk_box_sz = sc(16.0);
    let chk_gap = sc(8.0);
    let min_w_for_footer = if has_extra {
        let buttons_w = btn_w * 2 + extra_btn_w + btn_gap * 2;
        let verif_row_w = if has_verif {
            chk_box_sz + chk_gap + verif_text_w + sc(8.0)
        } else {
            0
        };
        pad_x * 2 + buttons_w.max(verif_row_w)
    } else {
        let footer_left_w = if has_verif {
            chk_box_sz + chk_gap + verif_text_w + sc(16.0)
        } else {
            0
        };
        let footer_right_w = btn_w * 2 + btn_gap;
        pad_x * 2 + footer_left_w + footer_right_w
    };
    let client_w = sc(476.0).max(min_w_for_footer).min(sc(680.0));

    let instr_left = pad_x + icon_sz + icon_gap;
    let instr_max_w = (client_w - pad_x - instr_left).max(sc(120.0));
    let content_max_w = (client_w - pad_x * 2).max(sc(160.0));

    let instr_h = if !mem_dc.0.is_null() {
        measure_wrapped_text_height(mem_dc, font_instr, instruction, instr_max_w)
    } else {
        sc(26.0)
    }
    .max(sc(24.0));

    let content_h = if !mem_dc.0.is_null() {
        measure_wrapped_text_height(mem_dc, font_body, content, content_max_w)
    } else {
        sc(80.0)
    }
    .max(sc(32.0));

    let _ = DeleteObject(font_instr);
    let _ = DeleteObject(font_body);
    let _ = DeleteObject(font_btn);
    let _ = DeleteObject(font_verif);
    if !mem_dc.0.is_null() {
        let _ = DeleteDC(mem_dc);
    }

    let icon_rect = RECT {
        left: pad_x,
        top: top_y,
        right: pad_x + icon_sz,
        bottom: top_y + icon_sz,
    };
    let instr_top = if instr_h < icon_sz {
        top_y + (icon_sz - instr_h) / 2
    } else {
        top_y
    };
    let instr_rect = RECT {
        left: instr_left,
        top: instr_top,
        right: client_w - pad_x,
        bottom: instr_top + instr_h,
    };
    let header_bottom = icon_rect.bottom.max(instr_rect.bottom);
    let divider_top_y = header_bottom + sc(14.0);
    let content_top = divider_top_y + sc(14.0);
    let content_rect = RECT {
        left: pad_x,
        top: content_top,
        right: client_w - pad_x,
        bottom: content_top + content_h,
    };

    let (footer_top, chk_box_rect, chk_label_rect, chk_hit_rect) = if has_extra && has_verif {
        // rud()：三按鈕模式下將「不要再問我」核取列置於頁尾上方獨立橫列，避免與按鈕橫向擠壓
        let verif_row_top = content_rect.bottom + sc(14.0);
        let verif_row_h = sc(28.0);
        let box_top = verif_row_top + (verif_row_h - chk_box_sz) / 2;
        let b_rc = RECT {
            left: pad_x,
            top: box_top,
            right: pad_x + chk_box_sz,
            bottom: box_top + chk_box_sz,
        };
        let label_right = (client_w - pad_x).min(b_rc.right + chk_gap + verif_text_w + sc(4.0));
        let l_rc = RECT {
            left: b_rc.right + chk_gap,
            top: verif_row_top,
            right: label_right.max(b_rc.right + chk_gap),
            bottom: verif_row_top + verif_row_h,
        };
        let h_rc = RECT {
            left: (b_rc.left - sc(4.0)).max(0),
            top: verif_row_top,
            right: l_rc.right,
            bottom: verif_row_top + verif_row_h,
        };
        (verif_row_top + verif_row_h + sc(10.0), b_rc, l_rc, h_rc)
    } else {
        let f_top = content_rect.bottom + sc(18.0);
        if has_verif {
            let box_top = f_top + (footer_h - chk_box_sz) / 2;
            let b_rc = RECT {
                left: pad_x,
                top: box_top,
                right: pad_x + chk_box_sz,
                bottom: box_top + chk_box_sz,
            };
            let right_limit = client_w - pad_x - (btn_w * 2 + btn_gap) - sc(12.0);
            let label_right = right_limit.min(b_rc.right + chk_gap + verif_text_w + sc(4.0));
            let l_rc = RECT {
                left: b_rc.right + chk_gap,
                top: f_top + sc(8.0),
                right: label_right.max(b_rc.right + chk_gap),
                bottom: f_top + footer_h - sc(8.0),
            };
            let h_rc = RECT {
                left: (b_rc.left - sc(4.0)).max(0),
                top: f_top + sc(8.0),
                right: l_rc.right,
                bottom: f_top + footer_h - sc(8.0),
            };
            (f_top, b_rc, l_rc, h_rc)
        } else {
            (f_top, RECT::default(), RECT::default(), RECT::default())
        }
    };

    let client_h = footer_top + footer_h;
    let no_rect = RECT {
        left: client_w - pad_x - btn_w,
        top: footer_top + (footer_h - btn_h) / 2,
        right: client_w - pad_x,
        bottom: footer_top + (footer_h + btn_h) / 2,
    };
    let (extra_rect, yes_rect) = if has_extra {
        let e_rc = RECT {
            left: no_rect.left - btn_gap - extra_btn_w,
            top: no_rect.top,
            right: no_rect.left - btn_gap,
            bottom: no_rect.bottom,
        };
        let y_rc = RECT {
            left: e_rc.left - btn_gap - btn_w,
            top: no_rect.top,
            right: e_rc.left - btn_gap,
            bottom: no_rect.bottom,
        };
        (e_rc, y_rc)
    } else {
        let y_rc = RECT {
            left: no_rect.left - btn_gap - btn_w,
            top: no_rect.top,
            right: no_rect.left - btn_gap,
            bottom: no_rect.bottom,
        };
        (RECT::default(), y_rc)
    };

    ConfirmDialogLayout {
        client_w,
        client_h,
        icon_rect,
        instr_rect,
        divider_top_y,
        content_rect,
        footer_top,
        chk_box_rect,
        chk_label_rect,
        chk_hit_rect,
        yes_rect,
        extra_rect,
        no_rect,
    }
}

unsafe fn draw_rounded_button(
    hdc: HDC,
    rect: RECT,
    radius: i32,
    bg: COLORREF,
    border: COLORREF,
    focus_ring: Option<COLORREF>,
    font: HFONT,
    text_color: COLORREF,
    label: &str,
) {
    let brush = CreateSolidBrush(bg);
    let pen = CreatePen(PS_SOLID, 1, border);
    let old_brush = SelectObject(hdc, brush);
    let old_pen = SelectObject(hdc, pen);
    let _ = RoundRect(
        hdc,
        rect.left,
        rect.top,
        rect.right,
        rect.bottom,
        radius,
        radius,
    );
    SelectObject(hdc, old_brush);
    SelectObject(hdc, old_pen);
    let _ = DeleteObject(brush);
    let _ = DeleteObject(pen);

    if let Some(ring_color) = focus_ring {
        let null_brush = GetStockObject(NULL_BRUSH);
        let ring_pen = CreatePen(PS_SOLID, 1, ring_color);
        let ob = SelectObject(hdc, null_brush);
        let op = SelectObject(hdc, ring_pen);
        let _ = RoundRect(
            hdc,
            rect.left + 2,
            rect.top + 2,
            rect.right - 2,
            rect.bottom - 2,
            (radius - 2).max(4),
            (radius - 2).max(4),
        );
        SelectObject(hdc, ob);
        SelectObject(hdc, op);
        let _ = DeleteObject(ring_pen);
    }

    draw_wide_text(
        hdc,
        font,
        text_color,
        rect,
        label,
        DT_CENTER | DT_SINGLELINE | DT_VCENTER,
    );
}

unsafe fn paint_confirm_dialog(hwnd: HWND, hdc: HDC, state: &ConfirmDialogState) {
    let mut client_rect = RECT::default();
    if GetClientRect(hwnd, &mut client_rect).is_err() {
        return;
    }
    let width = (client_rect.right - client_rect.left).max(1);
    let height = (client_rect.bottom - client_rect.top).max(1);

    let mem_dc = CreateCompatibleDC(hdc);
    if mem_dc.0.is_null() {
        return;
    }
    let mut bmi = BITMAPINFO::default();
    bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = width;
    bmi.bmiHeader.biHeight = -height;
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    bmi.bmiHeader.biCompression = BI_RGB.0;

    let mut bits_ptr: *mut c_void = std::ptr::null_mut();
    let mem_bmp = match CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0) {
        Ok(b) if !b.0.is_null() && !bits_ptr.is_null() => b,
        _ => {
            let _ = DeleteDC(mem_dc);
            return;
        }
    };
    let old_bmp = SelectObject(mem_dc, mem_bmp);

    let palette = ConfirmDialogPalette::for_theme(state.is_dark, state.tone);
    let s = state.dpi_scale;
    let sc = |v: f32| -> i32 { (v * s).round() as i32 };
    let lay = &state.layout;
    let footer_top = lay.footer_top.clamp(0, height);

    let main_brush = CreateSolidBrush(palette.bg_main);
    let footer_brush = CreateSolidBrush(palette.bg_footer);
    let div_brush = CreateSolidBrush(palette.divider);
    FillRect(
        mem_dc,
        &RECT {
            left: 0,
            top: 0,
            right: width,
            bottom: footer_top,
        },
        main_brush,
    );
    FillRect(
        mem_dc,
        &RECT {
            left: 0,
            top: footer_top,
            right: width,
            bottom: height,
        },
        footer_brush,
    );
    let div_h = sc(1.0).max(1);
    FillRect(
        mem_dc,
        &RECT {
            left: sc(24.0),
            top: lay.divider_top_y,
            right: width - sc(24.0),
            bottom: lay.divider_top_y + div_h,
        },
        div_brush,
    );
    FillRect(
        mem_dc,
        &RECT {
            left: 0,
            top: footer_top,
            right: width,
            bottom: footer_top + div_h,
        },
        div_brush,
    );
    let _ = DeleteObject(main_brush);
    let _ = DeleteObject(footer_brush);
    let _ = DeleteObject(div_brush);

    let _ = GdiFlush();

    // 繪製橘色 RI 品牌圖示
    let dib_len = (width as usize) * (height as usize) * 4;
    let dib_slice = std::slice::from_raw_parts_mut(bits_ptr as *mut u8, dib_len);
    if let Some((iw, ih, ref rgba)) = state.ruhi_icon_premul {
        blit_premul_rgba_over_bgra_dib(
            dib_slice,
            width,
            height,
            rgba,
            iw,
            ih,
            lay.icon_rect.left,
            lay.icon_rect.top,
            lay.icon_rect.right - lay.icon_rect.left,
            lay.icon_rect.bottom - lay.icon_rect.top,
        );
    }

    SetBkMode(mem_dc, TRANSPARENT);
    let font_instr = create_ui_font(sc(17.0), FW_SEMIBOLD.0 as i32);
    let font_body = create_ui_font(sc(14.0), FW_NORMAL.0 as i32);
    let font_btn = create_ui_font(sc(13.5), FW_SEMIBOLD.0 as i32);
    let font_verif = create_ui_font(sc(13.0), FW_NORMAL.0 as i32);

    draw_wide_text(
        mem_dc,
        font_instr,
        palette.accent,
        lay.instr_rect,
        &state.instruction,
        DT_LEFT | DT_WORDBREAK,
    );
    draw_wide_text(
        mem_dc,
        font_body,
        palette.ink_primary,
        lay.content_rect,
        &state.content,
        DT_LEFT | DT_WORDBREAK,
    );

    // 繪製頁尾「不要再問我」核取方塊
    if !state.verification_text.trim().is_empty() {
        let chk_rc = lay.chk_box_rect;
        let chk_bg = if state.checked {
            palette.chk_checked_bg
        } else {
            palette.chk_bg
        };
        let chk_border = if state.checked {
            palette.chk_checked_bg
        } else if state.hovered == ConfirmHitTarget::Checkbox || state.focus == ConfirmFocus::Checkbox
        {
            palette.chk_border_hover
        } else {
            palette.chk_border
        };
        let cb_brush = CreateSolidBrush(chk_bg);
        let cb_pen = CreatePen(PS_SOLID, 1, chk_border);
        let ob = SelectObject(mem_dc, cb_brush);
        let op = SelectObject(mem_dc, cb_pen);
        let cb_rad = sc(4.0).max(3);
        let _ = RoundRect(
            mem_dc,
            chk_rc.left,
            chk_rc.top,
            chk_rc.right,
            chk_rc.bottom,
            cb_rad,
            cb_rad,
        );
        SelectObject(mem_dc, ob);
        SelectObject(mem_dc, op);
        let _ = DeleteObject(cb_brush);
        let _ = DeleteObject(cb_pen);

        if state.checked {
            let cw = (chk_rc.right - chk_rc.left).max(8);
            let ch = (chk_rc.bottom - chk_rc.top).max(8);
            let pen_w = sc(2.0).max(2);
            let tick_pen = CreatePen(PS_SOLID, pen_w, palette.chk_check_mark);
            let old_tp = SelectObject(mem_dc, tick_pen);
            let x1 = chk_rc.left + (cw * 23) / 100;
            let y1 = chk_rc.top + (ch * 52) / 100;
            let x2 = chk_rc.left + (cw * 43) / 100;
            let y2 = chk_rc.top + (ch * 73) / 100;
            let x3 = chk_rc.left + (cw * 78) / 100;
            let y3 = chk_rc.top + (ch * 28) / 100;
            let _ = MoveToEx(mem_dc, x1, y1, None);
            let _ = LineTo(mem_dc, x2, y2);
            let _ = LineTo(mem_dc, x3, y3);
            SelectObject(mem_dc, old_tp);
            let _ = DeleteObject(tick_pen);
        }

        if state.focus == ConfirmFocus::Checkbox {
            let null_brush = GetStockObject(NULL_BRUSH);
            let ring_pen = CreatePen(PS_SOLID, 1, palette.focus_ring);
            let ob = SelectObject(mem_dc, null_brush);
            let op = SelectObject(mem_dc, ring_pen);
            let _ = RoundRect(
                mem_dc,
                lay.chk_hit_rect.left,
                lay.chk_hit_rect.top + sc(4.0),
                lay.chk_hit_rect.right + sc(2.0),
                lay.chk_hit_rect.bottom - sc(4.0),
                sc(5.0).max(4),
                sc(5.0).max(4),
            );
            SelectObject(mem_dc, ob);
            SelectObject(mem_dc, op);
            let _ = DeleteObject(ring_pen);
        }

        draw_wide_text(
            mem_dc,
            font_verif,
            palette.ink_secondary,
            lay.chk_label_rect,
            &state.verification_text,
            DT_LEFT | DT_SINGLELINE | DT_VCENTER,
        );
    }

    // 繪製頁尾按鈕（含選配第三按鈕「加入並編輯 (E)」）
    let radius = sc(8.0).max(6);
    let yes_label = if state.extra_confirm_label.is_some() {
        "加入 (Y)"
    } else {
        "是 (Y)"
    };
    let no_label = if state.extra_confirm_label.is_some() {
        "取消 (N)"
    } else {
        "否 (N)"
    };

    let yes_bg = if state.pressed == ConfirmHitTarget::Yes {
        palette.primary_bg_pressed
    } else if state.hovered == ConfirmHitTarget::Yes {
        palette.primary_bg_hover
    } else {
        palette.primary_bg
    };
    draw_rounded_button(
        mem_dc,
        lay.yes_rect,
        radius,
        yes_bg,
        palette.primary_border,
        (state.focus == ConfirmFocus::Yes).then_some(palette.focus_ring),
        font_btn,
        palette.primary_text,
        yes_label,
    );

    if let Some(ref extra_label) = state.extra_confirm_label {
        let extra_bg = if state.pressed == ConfirmHitTarget::Extra {
            palette.extra_bg_pressed
        } else if state.hovered == ConfirmHitTarget::Extra {
            palette.extra_bg_hover
        } else {
            palette.extra_bg
        };
        draw_rounded_button(
            mem_dc,
            lay.extra_rect,
            radius,
            extra_bg,
            palette.extra_border,
            (state.focus == ConfirmFocus::Extra).then_some(palette.focus_ring),
            font_btn,
            palette.extra_text,
            extra_label,
        );
    }

    let no_bg = if state.pressed == ConfirmHitTarget::No {
        palette.secondary_bg_pressed
    } else if state.hovered == ConfirmHitTarget::No {
        palette.secondary_bg_hover
    } else {
        palette.secondary_bg
    };
    draw_rounded_button(
        mem_dc,
        lay.no_rect,
        radius,
        no_bg,
        palette.secondary_border,
        (state.focus == ConfirmFocus::No).then_some(palette.focus_ring),
        font_btn,
        palette.secondary_text,
        no_label,
    );

    let _ = DeleteObject(font_instr);
    let _ = DeleteObject(font_body);
    let _ = DeleteObject(font_btn);
    let _ = DeleteObject(font_verif);

    let _ = BitBlt(hdc, 0, 0, width, height, mem_dc, 0, 0, SRCCOPY);
    SelectObject(mem_dc, old_bmp);
    let _ = DeleteObject(mem_bmp);
    let _ = DeleteDC(mem_dc);
}

fn hit_test_confirm(state: &ConfirmDialogState, x: i32, y: i32) -> ConfirmHitTarget {
    if pt_in_rect(&state.layout.yes_rect, x, y) {
        ConfirmHitTarget::Yes
    } else if state.extra_confirm_label.is_some() && pt_in_rect(&state.layout.extra_rect, x, y) {
        ConfirmHitTarget::Extra
    } else if pt_in_rect(&state.layout.no_rect, x, y) {
        ConfirmHitTarget::No
    } else if !state.verification_text.trim().is_empty()
        && pt_in_rect(&state.layout.chk_hit_rect, x, y)
    {
        ConfirmHitTarget::Checkbox
    } else {
        ConfirmHitTarget::None
    }
}

unsafe extern "system" fn confirm_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let res = catch_unwind(AssertUnwindSafe(|| {
        let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ConfirmDialogState;
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                if !hdc.0.is_null() {
                    if let Some(state) = state_ptr.as_ref() {
                        paint_confirm_dialog(hwnd, hdc, state);
                    }
                }
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                if let Some(state) = state_ptr.as_mut() {
                    let (x, y) = mouse_coords(lparam);
                    let hov = hit_test_confirm(state, x, y);
                    if hov != state.hovered {
                        state.hovered = hov;
                        let _ = InvalidateRect(hwnd, None, FALSE);
                    }
                    if !state.tracking_mouse {
                        let mut tme = TRACKMOUSEEVENT {
                            cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE,
                            hwndTrack: hwnd,
                            dwHoverTime: 0,
                        };
                        if TrackMouseEvent(&mut tme).is_ok() {
                            state.tracking_mouse = true;
                        }
                    }
                }
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                if let Some(state) = state_ptr.as_mut() {
                    state.tracking_mouse = false;
                    if state.hovered != ConfirmHitTarget::None {
                        state.hovered = ConfirmHitTarget::None;
                        let _ = InvalidateRect(hwnd, None, FALSE);
                    }
                }
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                if let Some(state) = state_ptr.as_mut() {
                    let (x, y) = mouse_coords(lparam);
                    let hit = hit_test_confirm(state, x, y);
                    if hit != ConfirmHitTarget::None {
                        state.pressed = hit;
                        state.focus = match hit {
                            ConfirmHitTarget::Yes => ConfirmFocus::Yes,
                            ConfirmHitTarget::Extra => ConfirmFocus::Extra,
                            ConfirmHitTarget::No => ConfirmFocus::No,
                            ConfirmHitTarget::Checkbox => ConfirmFocus::Checkbox,
                            ConfirmHitTarget::None => state.focus,
                        };
                        let _ = SetCapture(hwnd);
                        let _ = InvalidateRect(hwnd, None, FALSE);
                    }
                }
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                if let Some(state) = state_ptr.as_mut() {
                    if state.pressed != ConfirmHitTarget::None {
                        let prev_pressed = state.pressed;
                        state.pressed = ConfirmHitTarget::None;
                        let _ = ReleaseCapture();
                        let (x, y) = mouse_coords(lparam);
                        let hit = hit_test_confirm(state, x, y);
                        if hit == prev_pressed {
                            match hit {
                                ConfirmHitTarget::Yes => {
                                    state.choice = ConfirmDialogChoice::Confirm;
                                    state.closed = true;
                                    let _ = DestroyWindow(hwnd);
                                    return LRESULT(0);
                                }
                                ConfirmHitTarget::Extra => {
                                    state.choice = ConfirmDialogChoice::ConfirmAndEdit;
                                    state.closed = true;
                                    let _ = DestroyWindow(hwnd);
                                    return LRESULT(0);
                                }
                                ConfirmHitTarget::No => {
                                    state.choice = ConfirmDialogChoice::Cancel;
                                    state.closed = true;
                                    let _ = DestroyWindow(hwnd);
                                    return LRESULT(0);
                                }
                                ConfirmHitTarget::Checkbox => {
                                    state.checked = !state.checked;
                                }
                                ConfirmHitTarget::None => {}
                            }
                        }
                        let _ = InvalidateRect(hwnd, None, FALSE);
                    }
                }
                LRESULT(0)
            }
            WM_KEYDOWN => {
                if let Some(state) = state_ptr.as_mut() {
                    let vk = wparam.0 as u16;
                    const VK_E_KEY: u16 = 0x45;
                    const VK_N_KEY: u16 = 0x4E;
                    const VK_Y_KEY: u16 = 0x59;
                    if vk == VK_ESCAPE.0 || vk == VK_N_KEY {
                        state.choice = ConfirmDialogChoice::Cancel;
                        state.closed = true;
                        let _ = DestroyWindow(hwnd);
                        return LRESULT(0);
                    }
                    if vk == VK_Y_KEY {
                        state.choice = ConfirmDialogChoice::Confirm;
                        state.closed = true;
                        let _ = DestroyWindow(hwnd);
                        return LRESULT(0);
                    }
                    if vk == VK_E_KEY && state.extra_confirm_label.is_some() {
                        state.choice = ConfirmDialogChoice::ConfirmAndEdit;
                        state.closed = true;
                        let _ = DestroyWindow(hwnd);
                        return LRESULT(0);
                    }
                    if vk == VK_RETURN.0 {
                        state.choice = match state.focus {
                            ConfirmFocus::No => ConfirmDialogChoice::Cancel,
                            ConfirmFocus::Extra if state.extra_confirm_label.is_some() => {
                                ConfirmDialogChoice::ConfirmAndEdit
                            }
                            _ => ConfirmDialogChoice::Confirm,
                        };
                        state.closed = true;
                        let _ = DestroyWindow(hwnd);
                        return LRESULT(0);
                    }
                    if vk == VK_SPACE.0 {
                        match state.focus {
                            ConfirmFocus::Checkbox => {
                                state.checked = !state.checked;
                                let _ = InvalidateRect(hwnd, None, FALSE);
                            }
                            ConfirmFocus::No => {
                                state.choice = ConfirmDialogChoice::Cancel;
                                state.closed = true;
                                let _ = DestroyWindow(hwnd);
                            }
                            ConfirmFocus::Extra if state.extra_confirm_label.is_some() => {
                                state.choice = ConfirmDialogChoice::ConfirmAndEdit;
                                state.closed = true;
                                let _ = DestroyWindow(hwnd);
                            }
                            ConfirmFocus::Yes | ConfirmFocus::Extra => {
                                state.choice = ConfirmDialogChoice::Confirm;
                                state.closed = true;
                                let _ = DestroyWindow(hwnd);
                            }
                        }
                        return LRESULT(0);
                    }
                    if vk == VK_TAB.0 {
                        let has_verif = !state.verification_text.trim().is_empty();
                        let has_extra = state.extra_confirm_label.is_some();
                        let shift_down = GetKeyState(VK_SHIFT.0 as i32) < 0;
                        state.focus = match (state.focus, shift_down, has_extra, has_verif) {
                            (ConfirmFocus::Yes, false, true, _) => ConfirmFocus::Extra,
                            (ConfirmFocus::Yes, false, false, _) => ConfirmFocus::No,
                            (ConfirmFocus::Extra, false, _, _) => ConfirmFocus::No,
                            (ConfirmFocus::No, false, _, true) => ConfirmFocus::Checkbox,
                            (ConfirmFocus::No, false, _, false) => ConfirmFocus::Yes,
                            (ConfirmFocus::Checkbox, false, _, _) => ConfirmFocus::Yes,

                            (ConfirmFocus::Yes, true, _, true) => ConfirmFocus::Checkbox,
                            (ConfirmFocus::Yes, true, _, false) => ConfirmFocus::No,
                            (ConfirmFocus::Checkbox, true, _, _) => ConfirmFocus::No,
                            (ConfirmFocus::No, true, true, _) => ConfirmFocus::Extra,
                            (ConfirmFocus::No, true, false, _) => ConfirmFocus::Yes,
                            (ConfirmFocus::Extra, true, _, _) => ConfirmFocus::Yes,
                        };
                        let _ = InvalidateRect(hwnd, None, FALSE);
                        return LRESULT(0);
                    }
                    if vk == VK_LEFT.0 || vk == VK_RIGHT.0 {
                        let has_extra = state.extra_confirm_label.is_some();
                        let go_right = vk == VK_RIGHT.0;
                        state.focus = match (state.focus, go_right, has_extra) {
                            (ConfirmFocus::Yes, true, true) => ConfirmFocus::Extra,
                            (ConfirmFocus::Yes, true, false) => ConfirmFocus::No,
                            (ConfirmFocus::Extra, true, _) => ConfirmFocus::No,
                            (ConfirmFocus::No, true, _) => ConfirmFocus::Yes,
                            (ConfirmFocus::Yes, false, _) => ConfirmFocus::No,
                            (ConfirmFocus::No, false, true) => ConfirmFocus::Extra,
                            (ConfirmFocus::No, false, false) => ConfirmFocus::Yes,
                            (ConfirmFocus::Extra, false, _) => ConfirmFocus::Yes,
                            (ConfirmFocus::Checkbox, _, _) => ConfirmFocus::Yes,
                        };
                        let _ = InvalidateRect(hwnd, None, FALSE);
                        return LRESULT(0);
                    }
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_SETTINGCHANGE => {
                if let Some(state) = state_ptr.as_mut() {
                    let new_dark = resolve_about_dark_theme();
                    if new_dark != state.is_dark {
                        state.is_dark = new_dark;
                        apply_dwm_window_theme(hwnd, new_dark);
                        let _ = InvalidateRect(hwnd, None, FALSE);
                    }
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                if let Some(state) = state_ptr.as_mut() {
                    state.choice = ConfirmDialogChoice::Cancel;
                    state.closed = true;
                }
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_NCDESTROY => {
                if let Some(state) = state_ptr.as_mut() {
                    state.closed = true;
                }
                let _ = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }));
    res.unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

/// 顯示跟隨系統／如喜深淺色主題之自建詞確認對話框（支援 Primary / Destructive 語意色調與選配第三快捷按鈕）
/// 回傳 (使用者選擇, 是否勾選不再詢問)
pub fn show_confirm_dialog_with_options(
    title: &str,
    instruction: &str,
    content: &str,
    verification_text: &str,
    tone: ConfirmDialogTone,
    extra_confirm_label: Option<&str>,
) -> (ConfirmDialogChoice, bool) {
    let is_dark = resolve_about_dark_theme();
    let ruhi_icon_premul = render_ruhi_icon_premul_rgba();

    unsafe {
        let mut hinst = crate::dll_hinstance();
        if hinst.0.is_null() {
            hinst = GetModuleHandleW(None).unwrap_or_default().into();
        }
        let class_name_str = format!(
            "RuhiConfirmDialog_{:x}",
            confirm_wnd_proc as *const () as usize
        );
        let class_name_wide: Vec<u16> = class_name_str.encode_utf16().chain(Some(0)).collect();
        let class_pcw = PCWSTR(class_name_wide.as_ptr());

        let hicon = ruhi_icon_premul
            .as_ref()
            .and_then(|(w, h, rgba)| create_hicon_from_premul_rgba(*w, *h, rgba));

        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(confirm_wnd_proc),
            hInstance: hinst,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: class_pcw,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        struct ConfirmCleanup {
            hinst: HINSTANCE,
            class_wide: Vec<u16>,
            hicon: Option<HICON>,
            hwnd: HWND,
        }
        impl Drop for ConfirmCleanup {
            fn drop(&mut self) {
                unsafe {
                    if !self.hwnd.0.is_null() && IsWindow(self.hwnd).as_bool() {
                        let _ = SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
                        let _ = DestroyWindow(self.hwnd);
                    }
                    if let Some(ic) = self.hicon {
                        let _ = DestroyIcon(ic);
                    }
                    let _ = UnregisterClassW(PCWSTR(self.class_wide.as_ptr()), self.hinst);
                }
            }
        }

        let mut cleanup = ConfirmCleanup {
            hinst,
            class_wide: class_name_wide.clone(),
            hicon,
            hwnd: HWND::default(),
        };

        let anchor_hwnd = GetForegroundWindow();
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU;
        let ex_style = WS_EX_DLGMODALFRAME | WS_EX_TOPMOST;
        let title_wide: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();

        if let Ok(dlg_hwnd) = CreateWindowExW(
            ex_style,
            class_pcw,
            PCWSTR(title_wide.as_ptr()),
            style,
            0,
            0,
            480,
            260,
            HWND::default(),
            None,
            hinst,
            None,
        ) {
            if !dlg_hwnd.0.is_null() {
                cleanup.hwnd = dlg_hwnd;
                let dpi = GetDpiForWindow(dlg_hwnd);
                let dpi_scale = if dpi > 0 {
                    (dpi as f32 / 96.0).clamp(0.75, 4.0)
                } else {
                    1.0
                };
                let layout = compute_confirm_layout(
                    dpi_scale,
                    instruction,
                    content,
                    verification_text,
                    extra_confirm_label,
                );
                let (x, y, win_w, win_h) = compute_centered_window_rect(
                    anchor_hwnd,
                    layout.client_w,
                    layout.client_h,
                    style,
                    ex_style,
                );

                let mut state = ConfirmDialogState {
                    is_dark,
                    tone,
                    dpi_scale,
                    instruction: instruction.to_string(),
                    content: content.to_string(),
                    verification_text: verification_text.to_string(),
                    extra_confirm_label: extra_confirm_label.map(|s| s.to_string()),
                    checked: false,
                    choice: ConfirmDialogChoice::Cancel,
                    closed: false,
                    focus: ConfirmFocus::Yes,
                    hovered: ConfirmHitTarget::None,
                    pressed: ConfirmHitTarget::None,
                    tracking_mouse: false,
                    ruhi_icon_premul,
                    layout,
                };

                let _ = SetWindowLongPtrW(
                    dlg_hwnd,
                    GWLP_USERDATA,
                    &mut state as *mut ConfirmDialogState as isize,
                );
                if let Some(ic) = hicon {
                    let _ = SendMessageW(
                        dlg_hwnd,
                        WM_SETICON,
                        WPARAM(ICON_SMALL as usize),
                        LPARAM(ic.0 as isize),
                    );
                }
                apply_dwm_window_theme(dlg_hwnd, is_dark);

                let _ = SetWindowPos(dlg_hwnd, HWND_TOPMOST, x, y, win_w, win_h, SWP_NOACTIVATE);
                let _ = ShowWindow(dlg_hwnd, SW_SHOW);
                let _ = UpdateWindow(dlg_hwnd);
                let _ = SetForegroundWindow(dlg_hwnd);

                let mut msg = MSG::default();
                while !state.closed && IsWindow(dlg_hwnd).as_bool() {
                    let gm = GetMessageW(&mut msg, None, 0, 0);
                    if gm.0 <= 0 {
                        break;
                    }
                    if msg.message == WM_QUIT {
                        PostQuitMessage(msg.wParam.0 as i32);
                        break;
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                return (state.choice, state.checked);
            }
        }
    }

    // 保底備援：僅於 CreateWindowExW 失敗時退回標準 MessageBoxW
    let title_h = windows_core::HSTRING::from(title);
    let msg = format!("{}\n\n{}", instruction, content);
    let msg_h = windows_core::HSTRING::from(msg);
    let res = unsafe {
        MessageBoxW(
            HWND(std::ptr::null_mut()),
            PCWSTR(msg_h.as_ptr()),
            PCWSTR(title_h.as_ptr()),
            MB_YESNO | MB_ICONQUESTION | MB_TOPMOST,
        )
    };
    let choice = if res == IDYES {
        ConfirmDialogChoice::Confirm
    } else {
        ConfirmDialogChoice::Cancel
    };
    (choice, false)
}

/// 顯示跟隨系統／如喜深淺色主題之自建詞確認對話框（支援 Primary / Destructive 語意色調）
/// 回傳 (是否確認, 是否勾選不再詢問)
pub fn show_confirm_dialog_with_tone(
    title: &str,
    instruction: &str,
    content: &str,
    verification_text: &str,
    tone: ConfirmDialogTone,
) -> (bool, bool) {
    let (choice, checked) = show_confirm_dialog_with_options(
        title,
        instruction,
        content,
        verification_text,
        tone,
        None,
    );
    (choice != ConfirmDialogChoice::Cancel, checked)
}

/// 顯示自建詞確認或抑制確認對話框
/// 回傳 (是否確認, 是否勾選不再詢問)
pub fn show_confirm_dialog(
    title: &str,
    instruction: &str,
    content: &str,
    verification_text: &str,
) -> (bool, bool) {
    show_confirm_dialog_with_tone(
        title,
        instruction,
        content,
        verification_text,
        ConfirmDialogTone::Primary,
    )
}

/// 計算安全中立先驗權重（落實《嚴禁單字權重打地鼠守則》）
pub fn calculate_safe_weight(word: &str) -> u32 {
    match word.chars().count() {
        1 => 600,
        2 => 750,
        3 => 820,
        _ => 880,
    }
}

/// 載入遮蔽詞清單 (deleted_dict.tsv)
pub fn load_deleted_words(paths: &RuhiPaths) -> HashSet<String> {
    let mut set = HashSet::new();
    let file_path = if paths.deleted_dict.exists() {
        paths.deleted_dict.clone()
    } else {
        paths.sandbox_dir.join("deleted_dict.tsv")
    };

    if file_path.exists() {
        if let Ok(file) = File::open(&file_path) {
            let reader = BufReader::new(file);
            for line_res in reader.lines() {
                if let Ok(line) = line_res {
                    let trimmed = line.trim_start_matches('\u{feff}').trim();
                    if trimmed.is_empty() || trimmed.starts_with('#') {
                        continue;
                    }
                    let parts: Vec<&str> = trimmed.split('\t').collect();
                    if let Some(w) = parts.first() {
                        let wt = w.trim_start_matches('\u{feff}').trim();
                        if !wt.is_empty() {
                            set.insert(wt.to_string());
                        }
                    }
                }
            }
        }
    }
    set
}

/// 檢查是否已在自建詞庫中
pub fn is_in_user_dict(paths: &RuhiPaths, word: &str) -> bool {
    let file_path = if paths.user_dict.exists() {
        paths.user_dict.clone()
    } else {
        paths.sandbox_dir.join("user_dict.tsv")
    };

    if !file_path.exists() {
        return false;
    }

    if let Ok(file) = File::open(&file_path) {
        let reader = BufReader::new(file);
        for line_res in reader.lines() {
            if let Ok(line) = line_res {
                let trimmed = line.trim_start_matches('\u{feff}').trim();
                if trimmed.is_empty() || trimmed.starts_with('#') {
                    continue;
                }
                if let Some(w) = trimmed.split('\t').next() {
                    let wt = w.trim_start_matches('\u{feff}').trim();
                    if wt == word {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// 執行加詞寫入 user_dict.tsv 與 transitions_user.tsv
pub fn add_user_word_entry(
    paths: &RuhiPaths,
    word: &str,
    bpmf: &str,
    weight: u32,
    prev_word: Option<&str>,
) -> bool {
    let user_dict_file = if paths.user_dict.exists() {
        paths.user_dict.clone()
    } else {
        paths.sandbox_dir.join("user_dict.tsv")
    };

    // 1. 若該詞曾被列入 deleted_dict.tsv，自遮蔽清單中解封移除
    let del_dict_file = if paths.deleted_dict.exists() {
        paths.deleted_dict.clone()
    } else {
        paths.sandbox_dir.join("deleted_dict.tsv")
    };
    if del_dict_file.exists() {
        if let Ok(file) = File::open(&del_dict_file) {
            let reader = BufReader::new(file);
            let mut kept = Vec::new();
            for l_res in reader.lines() {
                if let Ok(l) = l_res {
                    let parts: Vec<&str> = l.split('\t').collect();
                    if parts.first().map(|w| *w == word).unwrap_or(false) {
                        continue;
                    }
                    kept.push(l);
                }
            }
            if let Ok(mut f) = OpenOptions::new().write(true).truncate(true).open(&del_dict_file) {
                for l in kept {
                    let _ = writeln!(f, "{}", l);
                }
            }
        }
    }

    // 2. 寫入 user_dict.tsv（含人名「姓＋名」與公司全稱「主名稱＋附加名」智慧拆分衍生詞條）
    let (sub_entries, sub_transitions) =
        ruhi::lexicon::LexiconManager::decompose_entity_subentries(word, bpmf, weight);

    let mut existing_user_words = HashSet::new();
    if user_dict_file.exists() {
        if let Ok(f_read) = File::open(&user_dict_file) {
            for l_res in BufReader::new(f_read).lines() {
                if let Ok(l) = l_res {
                    if let Some(w) = l.split('\t').next() {
                        let wt = w.trim_start_matches('\u{feff}').trim();
                        if !wt.is_empty() && !wt.starts_with('#') {
                            existing_user_words.insert(wt.to_string());
                        }
                    }
                }
            }
        }
    }

    let is_new = !user_dict_file.exists();
    let mut file = match OpenOptions::new().create(true).append(true).open(&user_dict_file) {
        Ok(f) => f,
        Err(e) => {
            logger::log(&format!("Failed to open user_dict for writing: {:?}", e));
            return false;
        }
    };
    if is_new {
        let header = "# RuhI 使用者自建詞庫 (User Custom Lexicon)\n# 格式規範: WORD\tBOPOMOFO\tWEIGHT\tCATEGORY\tNOTE\tHEADCODE\tABBREVIATIONS\n# 說明: 第 6 欄 HEADCODE 自動補上注音頭碼；第 7 欄起可自由輸入多個自訂縮略語（支援以 Tab 或連續空格隔開），可透過 ` 鍵或於歐文模式按 Tab 展開\n";
        let _ = file.write_all(header.as_bytes());
    }

    let norm_bpm = ruhi::lexicon::LexiconEntry::normalize_bpm(bpmf);
    let hc = ruhi::lexicon::LexiconEntry::extract_bpm_headcode(&norm_bpm);
    let lex_probe = ruhi::lexicon::LexiconManager::new();
    let note_tag = match lex_probe.classify_user_person_name(word) {
        Some((form, surname, given)) => {
            ruhi::lexicon::LexiconManager::format_person_note_tag(form, &surname, &given)
        }
        None => "TSF-Selection".to_string(),
    };
    if !existing_user_words.contains(word) {
        let entry_line = format!("{}\t{}\t{}\tuser\t{}\t{}\n", word, norm_bpm, weight, note_tag, hc);
        if let Err(e) = file.write_all(entry_line.as_bytes()) {
            logger::log(&format!("Failed to write entry to user_dict: {:?}", e));
            return false;
        }
        existing_user_words.insert(word.to_string());
    }

    for sub in &sub_entries {
        if !existing_user_words.contains(&sub.word) && sub.word != word {
            let norm_sub_bpm = ruhi::lexicon::LexiconEntry::normalize_bpm(&sub.bopomofo);
            let sub_hc = ruhi::lexicon::LexiconEntry::extract_bpm_headcode(&norm_sub_bpm);
            let sub_line = format!(
                "{}\t{}\t{}\tuser\t{}\t{}\n",
                sub.word, norm_sub_bpm, sub.weight, sub.note, sub_hc
            );
            let _ = file.write_all(sub_line.as_bytes());
            existing_user_words.insert(sub.word.clone());
        }
    }

    // 3. 寫入二階語意引力場 transitions_user.tsv（並清除既有的負向抑制屏蔽）
    if paths.transitions.exists() {
        if let Ok(file) = File::open(&paths.transitions) {
            let reader = BufReader::new(file);
            let mut kept_trans = Vec::new();
            for l_res in reader.lines() {
                if let Ok(l) = l_res {
                    let parts: Vec<&str> = l.split('\t').collect();
                    if parts.len() >= 2 && parts[1] == word && parts[0] == "*" {
                        continue; // 移除全域負向屏蔽
                    }
                    kept_trans.push(l);
                }
            }
            if let Ok(mut f) = OpenOptions::new().write(true).truncate(true).open(&paths.transitions) {
                for l in kept_trans {
                    let _ = writeln!(f, "{}", l);
                }
            }
        }
    }

    let today = chrono_like_today();
    let cjk_len = |s: &str| -> usize {
        s.chars()
            .filter(|&c| ('\u{3400}'..='\u{9fff}').contains(&c) || ('\u{f900}'..='\u{faff}').contains(&c))
            .count()
    };
    if let Ok(mut t_file) = OpenOptions::new().create(true).append(true).open(&paths.transitions) {
        if let Some(prev) = prev_word {
            if !prev.is_empty() && cjk_len(prev) < 4 && cjk_len(word) < 4 {
                let trans_line = format!("{}\t{}\t32.0\tuser_attractor\t{}\n", prev, word, today);
                let _ = t_file.write_all(trans_line.as_bytes());
            }
        }
        for (p, c, b) in &sub_transitions {
            if cjk_len(p) < 4 && cjk_len(c) < 4 {
                let clamped = b.clamp(-35.0, 35.0);
                let trans_line = format!("{}\t{}\t{:.1}\tentity_decomp\t{}\n", p, c, clamped, today);
                let _ = t_file.write_all(trans_line.as_bytes());
            }
        }
    }

    logger::log(&format!(
        "Added user word: [{}] ({}) wt={} with attractor prev={:?}, sub_entries={}",
        word,
        bpmf,
        weight,
        prev_word,
        sub_entries.len()
    ));
    true
}

/// 記錄使用者自建詞事件 (供 AI 語意分析師進行非同步提煉與防劫掠審查)
pub fn log_user_word_event(
    paths: &RuhiPaths,
    word: &str,
    context: &str,
    bpmf: &str,
) {
    let _ = std::fs::create_dir_all(&paths.sandbox_dir);
    let event_file = paths.sandbox_dir.join("user_word_events.jsonl");
    let now_str = chrono_like_now();
    let escaped_word = word.replace('\\', "\\\\").replace('"', "\\\"");
    let escaped_ctx = context.replace('\\', "\\\\").replace('"', "\\\"");
    let escaped_bpm = bpmf.replace('\\', "\\\\").replace('"', "\\\"");
    let line = format!(
        "{{\"word\":\"{}\",\"context\":\"{}\",\"bopomofo\":\"{}\",\"timestamp\":\"{}\"}}\n",
        escaped_word, escaped_ctx, escaped_bpm, now_str
    );
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&event_file) {
        let _ = f.write_all(line.as_bytes());
        logger::log(&format!("Logged user word event for AI analysis: [{}] context='{}'", word, context));
    }
}

/// 執行刪詞或列入厭惡詞遮蔽清單
pub fn suppress_or_delete_entry(
    paths: &RuhiPaths,
    word: &str,
    bpmf: &str,
) -> (bool, &'static str) {
    let is_custom = is_in_user_dict(paths, word);

    if is_custom {
        // 自自建詞庫中移除
        let user_dict_file = if paths.user_dict.exists() {
            paths.user_dict.clone()
        } else {
            paths.sandbox_dir.join("user_dict.tsv")
        };

        if let Ok(file) = File::open(&user_dict_file) {
            let reader = BufReader::new(file);
            let mut kept_lines = Vec::new();
            for line_res in reader.lines() {
                if let Ok(line) = line_res {
                    let first_col = line
                        .split('\t')
                        .next()
                        .map(|w| w.trim_start_matches('\u{feff}').trim())
                        .unwrap_or("");
                    if !first_col.is_empty() && !first_col.starts_with('#') && first_col == word {
                        continue;
                    }
                    kept_lines.push(line);
                }
            }
            if let Ok(mut f) = OpenOptions::new().write(true).truncate(true).open(&user_dict_file) {
                for l in kept_lines {
                    let _ = writeln!(f, "{}", l);
                }
            }
        }

        // 移除轉移引力
        if let Ok(file) = File::open(&paths.transitions) {
            let reader = BufReader::new(file);
            let mut kept_trans = Vec::new();
            for line_res in reader.lines() {
                if let Ok(line) = line_res {
                    let parts: Vec<&str> = line.split('\t').collect();
                    if parts.len() >= 2 && (parts[0] == word || parts[1] == word) {
                        continue;
                    }
                    kept_trans.push(line);
                }
            }
            if let Ok(mut f) = OpenOptions::new().write(true).truncate(true).open(&paths.transitions) {
                for l in kept_trans {
                    let _ = writeln!(f, "{}", l);
                }
            }
        }

        logger::log(&format!("Deleted custom word from user_dict: [{}]", word));
        (true, "deleted")
    } else {
        // 非自建詞 ➔ 列入 deleted_dict.tsv 遮蔽清單並施加負向抑制
        let del_dict_file = if paths.deleted_dict.exists() {
            paths.deleted_dict.clone()
        } else {
            paths.sandbox_dir.join("deleted_dict.tsv")
        };

        let now_str = chrono_like_now();
        let del_line = format!("{}\t{}\t{}\n", word, bpmf, now_str);
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&del_dict_file) {
            let _ = file.write_all(del_line.as_bytes());
        }

        // 在 transitions_user.tsv 中施加負向抑制懲罰 (-35.0，依品質門檻與權重上限規範)
        let today = chrono_like_today();
        let penalty_line = format!("*\t{}\t-35.0\tanti_hijack_shield\t{}\n", word, today);
        let trans_target = if !paths.transitions.starts_with(&paths.sandbox_dir) {
            let _ = std::fs::create_dir_all(&paths.sandbox_dir);
            let user_trans = paths.sandbox_dir.join("transitions_user.tsv");
            if !user_trans.exists() && paths.transitions.exists() {
                let _ = std::fs::copy(&paths.transitions, &user_trans);
            }
            user_trans
        } else {
            paths.transitions.clone()
        };
        if let Ok(mut t_file) = OpenOptions::new().create(true).append(true).open(&trans_target) {
            let _ = t_file.write_all(penalty_line.as_bytes());
        }

        logger::log(&format!("Suppressed annoying word to deleted_dict & penalty: [{}]", word));
        (true, "suppressed")
    }
}

fn civil_from_days(days_since_unix_epoch: i64) -> (i32, u32, u32) {
    let z = days_since_unix_epoch + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y as i32, m, d)
}

fn get_taipei_time_components() -> (i32, u32, u32, u32, u32, u32) {
    use std::time::{SystemTime, UNIX_EPOCH};
    let epoch_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let taipei_secs = epoch_secs + 8 * 3600;
    let days = taipei_secs.div_euclid(86400);
    let rem_secs = taipei_secs.rem_euclid(86400) as u32;
    let hours = rem_secs / 3600;
    let mins = (rem_secs % 3600) / 60;
    let secs = rem_secs % 60;
    let (y, m, d) = civil_from_days(days);
    (y, m, d, hours, mins, secs)
}

fn chrono_like_today() -> String {
    let (y, m, d, _, _, _) = get_taipei_time_components();
    format!("{:04}-{:02}-{:02}", y, m, d)
}

fn chrono_like_now() -> String {
    let (y, m, d, hh, mm, ss) = get_taipei_time_components();
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", y, m, d, hh, mm, ss)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashMap, HashSet};
    use std::path::PathBuf;

    fn make_temp_paths(dir: &std::path::Path) -> RuhiPaths {
        let p = |name: &str| dir.join(name);
        RuhiPaths {
            data_dir: dir.to_path_buf(),
            sandbox_dir: dir.to_path_buf(),
            core_lexicon: p("lexicon_core.tsv"),
            mcbopomofo: p("lexicon_mcbopomofo.tsv"),
            moe: p("lexicon_moe.tsv"),
            domain: p("lexicon_domain.tsv"),
            user_dict: p("user_dict.tsv"),
            transitions: p("transitions_user.tsv"),
            symbols: p("symbols.tsv"),
            config: p("config.json"),
            english: p("lexicon_english.tsv"),
            array30: p("array30.tsv"),
            four_corner: p("four_corner.tsv"),
            longkan: p("longkan.tsv"),
            deleted_dict: p("deleted_dict.tsv"),
            rules_json: p("user_semantic_rules.json"),
            templates: p("templates.tsv"),
        }
    }

    #[test]
    fn test_add_user_word_person_note_tag_roundtrip_and_onomastics() {
        let unique = format!(
            "ruhi_uwd_person_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        );
        let tmp_dir: PathBuf = std::env::temp_dir().join(unique);
        let _ = std::fs::create_dir_all(&tmp_dir);
        let paths = make_temp_paths(&tmp_dir);

        assert!(add_user_word_entry(
            &paths,
            "曹大十",
            "ㄘㄠˊ ㄉㄚˋ ㄕˊ",
            160,
            Some("找"),
        ));
        assert!(add_user_word_entry(
            &paths,
            "微服務",
            "ㄨㄟˊ ㄈㄨˊ ㄨˋ",
            150,
            None,
        ));

        let content = std::fs::read_to_string(&paths.user_dict).expect("讀取 user_dict.tsv 失敗");
        assert!(
            content.contains("曹大十\tㄘㄠˊ ㄉㄚˋ ㄕˊ\t160\tuser\tperson_s1_g2:曹+大十\t"),
            "人名「曹大十」應寫入結構化 person_s1_g2:曹+大十 標記，實際內容：\n{}",
            content
        );
        assert!(
            content.contains("微服務\tㄨㄟˊ ㄈㄨˊ ㄨˋ\t150\tuser\tTSF-Selection\t"),
            "非人名一般詞應保留 TSF-Selection 標記，實際內容：\n{}",
            content
        );

        let mut mgr = ruhi::lexicon::LexiconManager::new();
        let loaded = mgr
            .load_tsv(&paths.user_dict, "user")
            .expect("載入 user_dict.tsv 失敗");
        assert!(loaded >= 2);
        let entry = mgr
            .entries
            .iter()
            .find(|e| e.word == "曹大十")
            .expect("應載入曹大十詞條");
        assert_eq!(entry.note, "person_s1_g2:曹+大十");

        let bonus = ruhi::router::onomastics::score_onomastic_bonus_with_ctx(
            &["曹"],
            None,
            None,
            "先生",
            "ㄒㄧㄢ ㄕㄥ",
            3,
            &HashMap::new(),
            &HashSet::new(),
        );
        assert!(
            bonus > 0.0,
            "載入 person_s1_g2:曹+大十 後應觸發使用者姓氏＋尊稱推論加分（曹先生），實際 bonus={}",
            bonus
        );

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_selection_enter_action_existing_custom_word_triggers_delete() {
        let unique = format!(
            "ruhi_uwd_del_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        );
        let tmp_dir: PathBuf = std::env::temp_dir().join(unique);
        let _ = std::fs::create_dir_all(&tmp_dir);
        let paths = make_temp_paths(&tmp_dir);

        // 含 UTF-8 BOM 與重複列之 user_dict.tsv（模擬「舶塢」案例）
        let raw = "\u{feff}舶塢\tㄅㄛˊ ㄨˋ\t750\tuser\tTSF-Selection\tㄅㄨ\n舶塢\tㄅㄛˊ ㄨˋ\t750\tuser\tTSF-Selection\tㄅㄨ\n測試詞\tㄘㄜˋ ㄕˋ ㄘˊ\t820\tuser\tTSF-Selection\tㄘㄕㄘ\n";
        std::fs::write(&paths.user_dict, raw.as_bytes()).unwrap();

        assert!(is_in_user_dict(&paths, "舶塢"));
        assert_eq!(
            resolve_selection_enter_action(&paths, "舶塢", false),
            SelectionEnterAction::DeleteCustomWord
        );
        assert_eq!(
            resolve_selection_enter_action(&paths, "舶塢", true),
            SelectionEnterAction::DeleteCustomWord
        );

        // 非自建詞依 Shift 區分加詞與抑制
        assert_eq!(
            resolve_selection_enter_action(&paths, "新詞彙", false),
            SelectionEnterAction::AddCustomWord
        );
        assert_eq!(
            resolve_selection_enter_action(&paths, "新詞彙", true),
            SelectionEnterAction::SuppressBuiltinWord
        );

        // 重複加詞不得再寫入重複列
        assert!(add_user_word_entry(&paths, "舶塢", "ㄅㄛˊ ㄨˋ", 750, None));
        let after_add = std::fs::read_to_string(&paths.user_dict).unwrap();
        assert_eq!(
            after_add.lines().filter(|l| l.contains("舶塢")).count(),
            2
        );

        // 刪除應一次清光所有重複列並保留其他詞彙
        let (ok, action) = suppress_or_delete_entry(&paths, "舶塢", "ㄅㄛˊ ㄨˋ");
        assert!(ok);
        assert_eq!(action, "deleted");
        assert!(!is_in_user_dict(&paths, "舶塢"));
        assert!(is_in_user_dict(&paths, "測試詞"));

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_confirm_dialog_palette_theme_and_tone() {
        let dark_primary = ConfirmDialogPalette::for_theme(true, ConfirmDialogTone::Primary);
        let dark_destruct = ConfirmDialogPalette::for_theme(true, ConfirmDialogTone::Destructive);
        let light_primary = ConfirmDialogPalette::for_theme(false, ConfirmDialogTone::Primary);
        let light_destruct = ConfirmDialogPalette::for_theme(false, ConfirmDialogTone::Destructive);

        assert_ne!(dark_primary.bg_main, light_primary.bg_main);
        assert_ne!(dark_primary.ink_primary, light_primary.ink_primary);
        assert_ne!(dark_primary.accent, dark_destruct.accent);
        assert_ne!(dark_primary.primary_bg, dark_destruct.primary_bg);
        assert_ne!(light_primary.accent, light_destruct.accent);
        assert_ne!(light_primary.primary_bg, light_destruct.primary_bg);
        assert_ne!(dark_primary.extra_bg, dark_primary.primary_bg);
        assert_ne!(light_primary.extra_bg, light_primary.primary_bg);
        assert_ne!(ConfirmDialogChoice::Confirm, ConfirmDialogChoice::ConfirmAndEdit);
        assert_ne!(ConfirmDialogChoice::Cancel, ConfirmDialogChoice::ConfirmAndEdit);
    }
}
