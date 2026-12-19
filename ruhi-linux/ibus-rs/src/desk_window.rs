//! Thin GTK3 Floating Input Desk adapter driven 100% by `ruhi::desk_ui`.

use crate::config::{detect_dark_theme, parse_fixed_desk_pos};
use crate::markup::format_comp_markup_and_caret;
use crate::sys_ffi::*;
use ruhi::desk_ui::{
    compute_auto_desk_defaults, compute_effective_max_comp_chars, evaluate_desk_drag_release,
    normalize_desk_display_mode, normalize_desk_drag_behavior, resolve_desk_position,
    DeskActionId, DeskDragReleaseInput, DeskPos, DeskPositionInput, DeskRect, DeskSurfaceKind,
    DeskThemeBundle, DeskViewModel,
};
use serde_json::{Map, Value};
use std::cell::RefCell;
use std::ffi::{c_int, c_void, CStr, CString};
use std::ptr;
use std::rc::{Rc, Weak};

pub type SelectCandidateCb = Rc<dyn Fn(usize)>;
pub type ActionCb = Rc<dyn Fn(&str)>;
pub type OpenSettingsCb = Rc<dyn Fn()>;
pub type SaveFixedPosCb = Rc<dyn Fn(i32, i32, bool)>;

struct WeakWinPayload {
    weak: Weak<RefCell<RuhiInputDeskWindow>>,
}

struct ToastTimerPayload {
    weak: Weak<RefCell<RuhiInputDeskWindow>>,
    gen: u64,
}

struct CandClickPayload {
    global_idx: usize,
    weak: Weak<RefCell<RuhiInputDeskWindow>>,
}

unsafe extern "C" fn drop_boxed<T>(data: *mut c_void, _closure: *mut c_void) {
    if !data.is_null() {
        drop(Box::from_raw(data as *mut T));
    }
}

fn cstr(s: &str) -> CString {
    CString::new(s).unwrap_or_else(|_| CString::new("").unwrap())
}

unsafe fn set_style_class(gtk: &GtkApi, widget: *mut c_void, class_name: &str, add: bool) {
    let ctx = (gtk.gtk_widget_get_style_context)(widget);
    let cname = cstr(class_name);
    if add {
        (gtk.gtk_style_context_add_class)(ctx, cname.as_ptr());
    } else {
        (gtk.gtk_style_context_remove_class)(ctx, cname.as_ptr());
    }
}

unsafe fn connect_weak_signal(
    ibus: &IBusApi,
    widget: *mut c_void,
    sig: &str,
    cb: *const c_void,
    weak: &Weak<RefCell<RuhiInputDeskWindow>>,
) {
    let payload = Box::into_raw(Box::new(WeakWinPayload { weak: weak.clone() })) as *mut c_void;
    let csig = cstr(sig);
    (ibus.g_signal_connect_data)(
        widget,
        csig.as_ptr(),
        cb,
        payload,
        Some(drop_boxed::<WeakWinPayload>),
        0,
    );
}

pub struct RuhiInputDeskWindow {
    ibus: Rc<IBusApi>,
    gtk: Rc<GtkApi>,
    self_weak: Weak<RefCell<RuhiInputDeskWindow>>,

    cfg: Map<String, Value>,
    display_mode: String,
    drag_behavior: String,
    font_size: i32,
    cand_font_size: i32,
    max_comp_chars: i32,
    desk_opacity: u32,
    orientation: String,
    is_dark: bool,

    caret: DeskRect,
    has_valid_caret: bool,
    last_logged_caret: (i32, i32, i32, i32),
    fixed_pos: Option<DeskPos>,
    temp_drag_pos: Option<DeskPos>,
    dragging: bool,
    drag_moved: bool,
    drag_origin: (i32, i32),
    drag_offset: (i32, i32),
    toast_gen: u64,
    reposition_pending: bool,
    caret_byte_idx: Option<usize>,
    insert_mode: bool,
    compact_layout: bool,
    cand_visible: bool,
    comp_visible: bool,
    logged_auto_font: bool,

    win: *mut c_void,
    card: *mut c_void,
    comp_scrolled: *mut c_void,
    comp_overlay: *mut c_void,
    comp_label: *mut c_void,
    caret_fixed: *mut c_void,
    caret_bar: *mut c_void,
    cand_sep: *mut c_void,
    cand_box: *mut c_void,
    status_sep: *mut c_void,
    status_ev: *mut c_void,
    badge_label: *mut c_void,
    ins_label: *mut c_void,
    lock_btn: *mut c_void,
    rescue_btn: *mut c_void,
    settings_btn: *mut c_void,
    meta_label: *mut c_void,
    css_provider: *mut c_void,

    on_select_cb: Option<SelectCandidateCb>,
    on_action_cb: Option<ActionCb>,
    on_open_settings_cb: Option<OpenSettingsCb>,
    on_save_fixed_pos_cb: Option<SaveFixedPosCb>,
}

impl RuhiInputDeskWindow {
    pub fn new(
        ibus: Rc<IBusApi>,
        gtk: Rc<GtkApi>,
        cfg: &Map<String, Value>,
    ) -> Rc<RefCell<Self>> {
        let rc = Rc::new_cyclic(|weak| {
            let mut inst = Self {
                ibus: ibus.clone(),
                gtk: gtk.clone(),
                self_weak: weak.clone(),
                cfg: cfg.clone(),
                display_mode: "smart_auto".to_string(),
                drag_behavior: "temp_nudge".to_string(),
                font_size: 26,
                cand_font_size: 19,
                max_comp_chars: 22,
                desk_opacity: 85,
                orientation: "horizontal".to_string(),
                is_dark: true,
                caret: DeskRect {
                    x: 0,
                    y: 0,
                    w: 0,
                    h: 0,
                },
                has_valid_caret: false,
                last_logged_caret: (-1, -1, -1, -1),
                fixed_pos: None,
                temp_drag_pos: None,
                dragging: false,
                drag_moved: false,
                drag_origin: (0, 0),
                drag_offset: (0, 0),
                toast_gen: 0,
                reposition_pending: false,
                caret_byte_idx: None,
                insert_mode: true,
                compact_layout: false,
                cand_visible: false,
                comp_visible: false,
                logged_auto_font: false,
                win: ptr::null_mut(),
                card: ptr::null_mut(),
                comp_scrolled: ptr::null_mut(),
                comp_overlay: ptr::null_mut(),
                comp_label: ptr::null_mut(),
                caret_fixed: ptr::null_mut(),
                caret_bar: ptr::null_mut(),
                cand_sep: ptr::null_mut(),
                cand_box: ptr::null_mut(),
                status_sep: ptr::null_mut(),
                status_ev: ptr::null_mut(),
                badge_label: ptr::null_mut(),
                ins_label: ptr::null_mut(),
                lock_btn: ptr::null_mut(),
                rescue_btn: ptr::null_mut(),
                settings_btn: ptr::null_mut(),
                meta_label: ptr::null_mut(),
                css_provider: ptr::null_mut(),
                on_select_cb: None,
                on_action_cb: None,
                on_open_settings_cb: None,
                on_save_fixed_pos_cb: None,
            };
            inst.resolve_appearance_defaults(cfg);
            unsafe {
                inst.build_widgets(weak);
            }
            RefCell::new(inst)
        });
        rc
    }

    unsafe fn build_widgets(&mut self, weak: &Weak<RefCell<Self>>) {
        {
            let gtk = &self.gtk;

            self.win = (gtk.gtk_window_new)(GTK_WINDOW_POPUP);
            (gtk.gtk_window_set_decorated)(self.win, 0);
            (gtk.gtk_window_set_accept_focus)(self.win, 0);
            (gtk.gtk_window_set_focus_on_map)(self.win, 0);
            (gtk.gtk_window_set_keep_above)(self.win, 1);
            (gtk.gtk_widget_set_app_paintable)(self.win, 1);
            (gtk.gtk_window_set_skip_taskbar_hint)(self.win, 1);
            (gtk.gtk_window_set_skip_pager_hint)(self.win, 1);
            (gtk.gtk_window_set_resizable)(self.win, 1);

            let screen = (gtk.gdk_screen_get_default)();
            if !screen.is_null() {
                let visual = (gtk.gdk_screen_get_rgba_visual)(screen);
                if !visual.is_null() {
                    (gtk.gtk_widget_set_visual)(self.win, visual);
                }
            }
        }

        self.install_css();

        let gtk = &self.gtk;
        let ibus = &self.ibus;

        self.card = (gtk.gtk_box_new)(GTK_ORIENTATION_VERTICAL, 8);
        set_style_class(gtk, self.card, "ruhi-desk", true);
        (gtk.gtk_container_add)(self.win, self.card);

        // Row 1 (TOP): Composition text inside GtkOverlay + GtkFixed caret bar
        self.comp_overlay = (gtk.gtk_overlay_new)();
        self.comp_label = (gtk.gtk_label_new)(ptr::null());
        set_style_class(gtk, self.comp_label, "ruhi-comp", true);
        (gtk.gtk_label_set_xalign)(self.comp_label, 0.0);
        (gtk.gtk_widget_set_valign)(self.comp_label, GTK_ALIGN_START);
        (gtk.gtk_widget_set_vexpand)(self.comp_label, 0);
        (gtk.gtk_label_set_line_wrap)(self.comp_label, 0);
        (gtk.gtk_label_set_selectable)(self.comp_label, 0);
        (gtk.gtk_container_add)(self.comp_overlay, self.comp_label);

        self.caret_fixed = (gtk.gtk_fixed_new)();
        (gtk.gtk_widget_set_can_focus)(self.caret_fixed, 0);
        self.caret_bar = (gtk.gtk_box_new)(GTK_ORIENTATION_HORIZONTAL, 0);
        set_style_class(gtk, self.caret_bar, "ruhi-caret", true);
        (gtk.gtk_widget_set_size_request)(
            self.caret_bar,
            3,
            ((self.font_size as f64) * 0.92).round().max(16.0) as i32,
        );
        (gtk.gtk_fixed_put)(self.caret_fixed, self.caret_bar, 0, 0);
        (gtk.gtk_overlay_add_overlay)(self.comp_overlay, self.caret_fixed);
        (gtk.gtk_overlay_set_overlay_pass_through)(self.comp_overlay, self.caret_fixed, 1);

        self.comp_scrolled = (gtk.gtk_scrolled_window_new)(ptr::null_mut(), ptr::null_mut());
        set_style_class(gtk, self.comp_scrolled, "ruhi-comp-scroll", true);
        (gtk.gtk_widget_set_can_focus)(self.comp_scrolled, 0);
        (gtk.gtk_scrolled_window_set_policy)(
            self.comp_scrolled,
            GTK_POLICY_NEVER,
            GTK_POLICY_AUTOMATIC,
        );
        (gtk.gtk_scrolled_window_set_shadow_type)(self.comp_scrolled, GTK_SHADOW_NONE);
        (gtk.gtk_scrolled_window_set_propagate_natural_width)(self.comp_scrolled, 1);
        (gtk.gtk_scrolled_window_set_propagate_natural_height)(self.comp_scrolled, 1);
        (gtk.gtk_scrolled_window_set_overlay_scrolling)(self.comp_scrolled, 0);
        let max_comp_h = compute_max_comp_scroll_height(self.get_monitor_geometry().h, self.font_size);
        (gtk.gtk_scrolled_window_set_max_content_height)(self.comp_scrolled, max_comp_h);
        (gtk.gtk_container_add)(self.comp_scrolled, self.comp_overlay);
        (gtk.gtk_box_pack_start)(self.card, self.comp_scrolled, 0, 0, 0);

        // Row 2 (MIDDLE): Candidate separator + candidate bar
        self.cand_sep = (gtk.gtk_separator_new)(GTK_ORIENTATION_HORIZONTAL);
        set_style_class(gtk, self.cand_sep, "ruhi-sep", true);
        (gtk.gtk_box_pack_start)(self.card, self.cand_sep, 0, 0, 2);

        let cand_orient = if self.orientation == "vertical" {
            GTK_ORIENTATION_VERTICAL
        } else {
            GTK_ORIENTATION_HORIZONTAL
        };
        self.cand_box = (gtk.gtk_box_new)(cand_orient, 8);
        set_style_class(gtk, self.cand_box, "ruhi-cand-bar", true);
        (gtk.gtk_box_pack_start)(self.card, self.cand_box, 0, 0, 0);

        // Row 3 (BOTTOM): Minimal draggable status bar
        self.status_sep = (gtk.gtk_separator_new)(GTK_ORIENTATION_HORIZONTAL);
        set_style_class(gtk, self.status_sep, "ruhi-sep-subtle", true);
        (gtk.gtk_box_pack_start)(self.card, self.status_sep, 0, 0, 1);

        self.status_ev = (gtk.gtk_event_box_new)();
        (gtk.gtk_event_box_set_visible_window)(self.status_ev, 0);
        (gtk.gtk_widget_add_events)(
            self.status_ev,
            GDK_BUTTON_PRESS_MASK | GDK_BUTTON_RELEASE_MASK | GDK_POINTER_MOTION_MASK,
        );
        connect_weak_signal(
            ibus,
            self.status_ev,
            "button-press-event",
            Self::on_status_press as *const c_void,
            weak,
        );
        connect_weak_signal(
            ibus,
            self.status_ev,
            "button-release-event",
            Self::on_status_release as *const c_void,
            weak,
        );
        connect_weak_signal(
            ibus,
            self.status_ev,
            "motion-notify-event",
            Self::on_status_motion as *const c_void,
            weak,
        );

        let status_box = (gtk.gtk_box_new)(GTK_ORIENTATION_HORIZONTAL, 8);
        let c_badge = cstr("如喜 · 通");
        self.badge_label = (gtk.gtk_label_new)(c_badge.as_ptr());
        set_style_class(gtk, self.badge_label, "ruhi-badge", true);
        (gtk.gtk_widget_set_halign)(self.badge_label, GTK_ALIGN_START);

        let c_ins = cstr("插入");
        self.ins_label = (gtk.gtk_label_new)(c_ins.as_ptr());
        set_style_class(gtk, self.ins_label, "ruhi-ins", true);
        (gtk.gtk_widget_set_halign)(self.ins_label, GTK_ALIGN_START);

        let c_lock = cstr("鎖定");
        self.lock_btn = (gtk.gtk_button_new_with_label)(c_lock.as_ptr());
        (gtk.gtk_widget_set_can_focus)(self.lock_btn, 0);
        (gtk.gtk_button_set_focus_on_click)(self.lock_btn, 0);
        (gtk.gtk_button_set_relief)(self.lock_btn, GTK_RELIEF_NONE);
        set_style_class(gtk, self.lock_btn, "ruhi-action-btn", true);
        let c_lock_tip = cstr("鎖定輸入座既有字詞，後續插字不會重算改動（快速鍵：Ctrl+L）");
        (gtk.gtk_widget_set_tooltip_text)(self.lock_btn, c_lock_tip.as_ptr());
        connect_weak_signal(
            ibus,
            self.lock_btn,
            "clicked",
            Self::on_lock_clicked as *const c_void,
            weak,
        );

        let c_rescue = cstr("救援");
        self.rescue_btn = (gtk.gtk_button_new_with_label)(c_rescue.as_ptr());
        (gtk.gtk_widget_set_can_focus)(self.rescue_btn, 0);
        (gtk.gtk_button_set_focus_on_click)(self.rescue_btn, 0);
        (gtk.gtk_button_set_relief)(self.rescue_btn, GTK_RELIEF_NONE);
        set_style_class(gtk, self.rescue_btn, "ruhi-action-btn", true);
        let c_rescue_tip = cstr("還原重算前字詞並鎖定；再按一次復原上一步（快速鍵：Ctrl+Z）");
        (gtk.gtk_widget_set_tooltip_text)(self.rescue_btn, c_rescue_tip.as_ptr());
        connect_weak_signal(
            ibus,
            self.rescue_btn,
            "clicked",
            Self::on_rescue_clicked as *const c_void,
            weak,
        );

        let c_gear = cstr("⚙");
        self.settings_btn = (gtk.gtk_button_new_with_label)(c_gear.as_ptr());
        (gtk.gtk_widget_set_can_focus)(self.settings_btn, 0);
        (gtk.gtk_button_set_focus_on_click)(self.settings_btn, 0);
        (gtk.gtk_button_set_relief)(self.settings_btn, GTK_RELIEF_NONE);
        set_style_class(gtk, self.settings_btn, "ruhi-action-btn", true);
        set_style_class(gtk, self.settings_btn, "ruhi-settings-btn", true);
        let c_gear_tip = cstr("開啟如喜偏好設定中心（外觀、字體、鍵盤切換與自訂詞庫）");
        (gtk.gtk_widget_set_tooltip_text)(self.settings_btn, c_gear_tip.as_ptr());
        connect_weak_signal(
            ibus,
            self.settings_btn,
            "clicked",
            Self::on_settings_clicked as *const c_void,
            weak,
        );

        let c_empty = cstr("");
        self.meta_label = (gtk.gtk_label_new)(c_empty.as_ptr());
        set_style_class(gtk, self.meta_label, "ruhi-meta", true);
        (gtk.gtk_widget_set_halign)(self.meta_label, GTK_ALIGN_END);
        (gtk.gtk_widget_set_hexpand)(self.meta_label, 1);

        (gtk.gtk_box_pack_start)(status_box, self.badge_label, 0, 0, 0);
        (gtk.gtk_box_pack_start)(status_box, self.ins_label, 0, 0, 0);
        (gtk.gtk_box_pack_start)(status_box, self.lock_btn, 0, 0, 0);
        (gtk.gtk_box_pack_start)(status_box, self.rescue_btn, 0, 0, 0);
        (gtk.gtk_box_pack_end)(status_box, self.settings_btn, 0, 0, 0);
        (gtk.gtk_box_pack_end)(status_box, self.meta_label, 1, 1, 0);
        (gtk.gtk_container_add)(self.status_ev, status_box);
        (gtk.gtk_box_pack_start)(self.card, self.status_ev, 0, 0, 0);
    }

    fn resolve_appearance_defaults(&mut self, cfg: &Map<String, Value>) {
        self.display_mode = normalize_desk_display_mode(
            cfg.get("input_display_mode")
                .and_then(Value::as_str)
                .unwrap_or("smart_auto"),
        )
        .to_string();
        self.drag_behavior = normalize_desk_drag_behavior(
            cfg.get("desk_drag_behavior")
                .and_then(Value::as_str)
                .unwrap_or("temp_nudge"),
        )
        .to_string();
        if let Some(fp) = parse_fixed_desk_pos(cfg) {
            self.fixed_pos = Some(fp);
        }

        let mon = self.get_monitor_geometry();
        let defs = compute_auto_desk_defaults(mon.w, mon.h);
        let mut used_auto = false;

        if let Some(f) = cfg.get("font_size").and_then(Value::as_i64) {
            self.font_size = (f as i32).clamp(18, 88);
        } else {
            self.font_size = defs.font_size;
            used_auto = true;
        }

        if let Some(c) = cfg.get("candidate_font_size").and_then(Value::as_i64) {
            self.cand_font_size = (c as i32).clamp(14, 64);
        } else {
            self.cand_font_size = defs.candidate_font_size;
            used_auto = true;
        }

        if let Some(m) = cfg.get("max_composition_chars").and_then(Value::as_i64) {
            self.max_comp_chars = (m as i32).clamp(10, 60);
        } else {
            self.max_comp_chars = defs.max_composition_chars;
            used_auto = true;
        }

        if used_auto && !self.logged_auto_font {
            self.logged_auto_font = true;
            crate::log_info(&format!(
                "Auto-detected desk defaults for monitor {}x{}: font={} cand={} max_chars={}",
                mon.w, mon.h, self.font_size, self.cand_font_size, self.max_comp_chars
            ));
        }

        self.desk_opacity = cfg
            .get("desk_opacity")
            .and_then(Value::as_i64)
            .map(|v| (v as i32).clamp(35, 100) as u32)
            .unwrap_or(80);
        self.orientation = cfg
            .get("orientation")
            .and_then(Value::as_str)
            .unwrap_or("horizontal")
            .trim()
            .to_ascii_lowercase();
        let theme_pref = cfg
            .get("theme")
            .and_then(Value::as_str)
            .unwrap_or("system");
        self.is_dark = detect_dark_theme(theme_pref);
    }

    pub fn set_callbacks(
        &mut self,
        on_select: SelectCandidateCb,
        on_action: ActionCb,
        on_open_settings: OpenSettingsCb,
        on_save_fixed_pos: SaveFixedPosCb,
    ) {
        self.on_select_cb = Some(on_select);
        self.on_action_cb = Some(on_action);
        self.on_open_settings_cb = Some(on_open_settings);
        self.on_save_fixed_pos_cb = Some(on_save_fixed_pos);
    }

    pub fn apply_config(&mut self, cfg: &Map<String, Value>) {
        self.cfg = cfg.clone();
        self.temp_drag_pos = None;
        self.dragging = false;
        self.drag_moved = false;
        self.resolve_appearance_defaults(cfg);
        if !self.cand_box.is_null() {
            let cand_orient = if self.orientation == "vertical" {
                GTK_ORIENTATION_VERTICAL
            } else {
                GTK_ORIENTATION_HORIZONTAL
            };
            unsafe {
                (self.gtk.gtk_orientable_set_orientation)(self.cand_box, cand_orient);
            }
        }
        unsafe {
            self.install_css();
            if !self.win.is_null() && (self.gtk.gtk_widget_get_visible)(self.win) != 0 {
                self.schedule_layout();
            }
        }
    }

    unsafe fn install_css(&mut self) {
        let bundle = DeskThemeBundle::build(self.is_dark, self.desk_opacity);
        let tok = &bundle.css;
        let badge_px = ((self.cand_font_size as f64) * 0.56).round().clamp(13.0, 20.0) as i32;
        let meta_px = ((self.cand_font_size as f64) * 0.50).round().clamp(12.0, 18.0) as i32;
        let css = format!(
            r#"
        window {{
            background-color: transparent;
        }}
        .ruhi-desk {{
            background-color: {bg};
            border: {bw}px solid {border};
            border-radius: {cr}px;
            padding: 14px 22px 12px 22px;
        }}
        .ruhi-comp {{
            color: {fg};
            font-family: "Noto Sans CJK TC", "Noto Sans CJK HK", sans-serif;
            font-size: {fs}px;
            font-weight: 500;
            padding: 2px 4px 4px 2px;
        }}
        .ruhi-comp-scroll,
        .ruhi-comp-scroll viewport {{
            background-color: transparent;
            border: none;
        }}
        .ruhi-comp-scroll scrollbar,
        .ruhi-comp-scroll scrollbar trough {{
            background-color: transparent;
            border: none;
            min-width: 6px;
        }}
        .ruhi-comp-scroll scrollbar slider {{
            background-color: {scroll_thumb};
            border-radius: 999px;
            min-width: 6px;
            min-height: 28px;
            margin: 2px 0px;
        }}
        .ruhi-comp-scroll scrollbar slider:hover {{
            background-color: {border};
        }}
        .ruhi-caret {{
            background-color: {caret};
            border-radius: 1px;
        }}
        .ruhi-sep {{
            background-color: {sep_bg};
            min-height: 1px;
        }}
        .ruhi-sep-subtle {{
            background-color: {sep_subtle};
            min-height: 1px;
        }}
        .ruhi-cand-bar {{
            padding: 4px 0px;
        }}
        .ruhi-cand {{
            color: {cand_fg};
            font-family: "Noto Sans CJK TC", "Noto Sans CJK HK", sans-serif;
            font-size: {cfs}px;
            padding: 4px 10px;
            border-radius: 10px;
        }}
        .ruhi-cand-active {{
            background-color: {cand_active_bg};
            color: {cand_active_fg};
            border: 1px solid {border};
            font-weight: 700;
        }}
        .ruhi-badge {{
            background-color: {badge_bg};
            color: {badge_fg};
            border-radius: 999px;
            padding: 2px 12px;
            font-family: "Noto Sans CJK TC", "Noto Sans CJK HK", sans-serif;
            font-size: {bpx}px;
            font-weight: 700;
        }}
        .ruhi-ins {{
            background-color: rgba(210, 174, 109, 0.12);
            color: {meta_fg};
            border: 1px solid rgba(210, 174, 109, 0.30);
            border-radius: 999px;
            padding: 2px 9px;
            font-family: "Noto Sans CJK TC", "Noto Sans CJK HK", sans-serif;
            font-size: {mpx}px;
            font-weight: 600;
        }}
        .ruhi-ovr {{
            background-color: rgba(235, 130, 66, 0.32);
            color: {ovr_fg};
            border: 1px solid rgba(235, 130, 66, 0.78);
            border-radius: 999px;
            padding: 2px 9px;
            font-family: "Noto Sans CJK TC", "Noto Sans CJK HK", sans-serif;
            font-size: {mpx}px;
            font-weight: 700;
        }}
        .ruhi-action-btn {{
            background-image: none;
            background-color: rgba(210, 174, 109, 0.14);
            color: {badge_fg};
            border: 1px solid rgba(210, 174, 109, 0.42);
            border-radius: 999px;
            padding: 1px 9px;
            min-height: 0px;
            min-width: 0px;
            font-family: "Noto Sans CJK TC", "Noto Sans CJK HK", sans-serif;
            font-size: {mpx}px;
            font-weight: 600;
        }}
        .ruhi-action-btn:hover {{
            background-color: {cand_active_bg};
            color: {cand_active_fg};
            border-color: {border};
        }}
        .ruhi-settings-btn {{
            padding: 1px 7px;
        }}
        .ruhi-meta {{
            color: {meta_fg};
            font-family: "Noto Sans CJK TC", "Noto Sans CJK HK", sans-serif;
            font-size: {mpx}px;
        }}
        "#,
            bg = tok.bg,
            bw = tok.border_width_px,
            border = tok.border,
            cr = tok.corner_radius_px,
            fg = tok.fg,
            fs = self.font_size,
            caret = tok.caret,
            sep_bg = tok.sep_bg,
            sep_subtle = tok.sep_subtle,
            cand_fg = tok.cand_fg,
            cfs = self.cand_font_size,
            cand_active_bg = tok.cand_active_bg,
            cand_active_fg = tok.cand_active_fg,
            badge_bg = tok.badge_bg,
            badge_fg = tok.badge_fg,
            bpx = badge_px,
            meta_fg = tok.meta_fg,
            mpx = meta_px,
            ovr_fg = tok.ovr_fg,
            scroll_thumb = if self.is_dark {
                "rgba(210, 174, 109, 0.48)"
            } else {
                "rgba(120, 96, 54, 0.42)"
            },
        );

        let provider = (self.gtk.gtk_css_provider_new)();
        let c_css = cstr(&css);
        let _ = (self.gtk.gtk_css_provider_load_from_data)(
            provider,
            c_css.as_ptr(),
            -1,
            ptr::null_mut(),
        );
        let screen = (self.gtk.gdk_screen_get_default)();
        if !screen.is_null() {
            if !self.css_provider.is_null() {
                (self.gtk.gtk_style_context_remove_provider_for_screen)(screen, self.css_provider);
                (self.ibus.g_object_unref)(self.css_provider);
            }
            (self.gtk.gtk_style_context_add_provider_for_screen)(
                screen,
                provider,
                GTK_STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
            self.css_provider = provider;
        } else {
            (self.ibus.g_object_unref)(provider);
        }
    }

    pub fn set_cursor_location(&mut self, x: i32, y: i32, w: i32, h: i32) {
        self.caret = DeskRect { x, y, w, h };
        self.has_valid_caret = x > 0 || y > 0;
        let tuple = (x, y, w, h);
        if tuple != self.last_logged_caret {
            self.last_logged_caret = tuple;
            crate::log_info(&format!(
                "Caret location reported by IBus: x={x} y={y} w={w} h={h}"
            ));
        }
        unsafe {
            if !self.win.is_null() && (self.gtk.gtk_widget_get_visible)(self.win) != 0 {
                self.schedule_layout();
            }
        }
    }

    fn get_monitor_geometry(&self) -> DeskRect {
        unsafe {
            let display = (self.gtk.gdk_display_get_default)();
            if display.is_null() {
                return DeskRect {
                    x: 0,
                    y: 0,
                    w: 1920,
                    h: 1080,
                };
            }
            let ref_pt = if self.display_mode == "floating_fixed" {
                self.fixed_pos
            } else if self.temp_drag_pos.is_some() {
                self.temp_drag_pos
            } else if self.has_valid_caret {
                Some(DeskPos {
                    x: self.caret.x,
                    y: self.caret.y,
                })
            } else {
                None
            };
            let mut mon = if let Some(pt) = ref_pt {
                (self.gtk.gdk_display_get_monitor_at_point)(display, pt.x, pt.y)
            } else {
                ptr::null_mut()
            };
            if mon.is_null() {
                mon = (self.gtk.gdk_display_get_primary_monitor)(display);
            }
            if mon.is_null() {
                mon = (self.gtk.gdk_display_get_monitor)(display, 0);
            }
            if mon.is_null() {
                return DeskRect {
                    x: 0,
                    y: 0,
                    w: 1920,
                    h: 1080,
                };
            }
            let mut geo = GdkRectangle::default();
            (self.gtk.gdk_monitor_get_geometry)(mon, &mut geo);
            DeskRect {
                x: geo.x,
                y: geo.y,
                w: geo.width,
                h: geo.height,
            }
        }
    }

    fn effective_max_comp_chars(&self) -> i32 {
        let mon = self.get_monitor_geometry();
        compute_effective_max_comp_chars(mon.w, self.font_size, self.max_comp_chars)
    }

    unsafe fn update_caret_overlay(&self) {
        let Some(caret_byte) = self.caret_byte_idx else {
            (self.gtk.gtk_widget_hide)(self.caret_bar);
            return;
        };
        if !self.comp_visible {
            (self.gtk.gtk_widget_hide)(self.caret_bar);
            return;
        }
        let layout = (self.gtk.gtk_label_get_layout)(self.comp_label);
        if layout.is_null() {
            (self.gtk.gtk_widget_hide)(self.caret_bar);
            return;
        }
        let plain_ptr = (self.gtk.pango_layout_get_text)(layout);
        let plain_len = if plain_ptr.is_null() {
            0
        } else {
            CStr::from_ptr(plain_ptr).to_bytes().len()
        };
        let byte_idx = caret_byte.min(plain_len) as c_int;
        let mut pos = PangoRectangle::default();
        (self.gtk.pango_layout_index_to_pos)(layout, byte_idx, &mut pos);

        let mut lx: c_int = 0;
        let mut ly: c_int = 0;
        (self.gtk.gtk_label_get_layout_offsets)(self.comp_label, &mut lx, &mut ly);
        let mut alloc = GdkRectangle::default();
        (self.gtk.gtk_widget_get_allocation)(self.comp_label, &mut alloc);

        let scale = PANGO_SCALE as f64;
        let x = ((lx - alloc.x) as f64 + (pos.x as f64 / scale)).round() as i32;
        let y = ((ly - alloc.y) as f64 + (pos.y as f64 / scale)).round() as i32;
        let line_h = ((pos.height as f64 / scale).max((self.font_size as f64) * 0.95))
            .round()
            .max(16.0) as i32;

        if self.insert_mode {
            (self.gtk.gtk_widget_set_size_request)(self.caret_bar, 3, (line_h - 8).max(16));
            (self.gtk.gtk_fixed_move)(self.caret_fixed, self.caret_bar, (x - 1).max(0), (y + 4).max(0));
        } else {
            let mut char_w = (pos.width as f64 / scale).round() as i32;
            if char_w < 8 {
                char_w = ((self.font_size as f64) * 0.55).round().max(14.0) as i32;
            }
            (self.gtk.gtk_widget_set_size_request)(self.caret_bar, char_w, 5);
            (self.gtk.gtk_fixed_move)(
                self.caret_fixed,
                self.caret_bar,
                x.max(0),
                (y + line_h - 8).max(0),
            );
        }
        (self.gtk.gtk_widget_show)(self.caret_fixed);
        (self.gtk.gtk_widget_show)(self.caret_bar);
        (self.gtk.gtk_widget_queue_resize)(self.caret_fixed);
        self.scroll_comp_to_caret(y, line_h);
    }

    unsafe fn scroll_comp_to_caret(&self, caret_y: i32, line_h: i32) {
        if self.comp_scrolled.is_null() {
            return;
        }
        let vadj = (self.gtk.gtk_scrolled_window_get_vadjustment)(self.comp_scrolled);
        if vadj.is_null() {
            return;
        }
        let current_val = (self.gtk.gtk_adjustment_get_value)(vadj);
        let page_size = (self.gtk.gtk_adjustment_get_page_size)(vadj);
        let lower = (self.gtk.gtk_adjustment_get_lower)(vadj);
        let upper = (self.gtk.gtk_adjustment_get_upper)(vadj);
        if let Some(target) =
            compute_scroll_target_for_caret(caret_y, line_h, current_val, page_size, lower, upper)
        {
            (self.gtk.gtk_adjustment_set_value)(vadj, target);
        }
    }

    unsafe fn resize_and_reposition(&self) {
        if self.win.is_null() || (self.gtk.gtk_widget_get_visible)(self.win) == 0 {
            return;
        }
        let mon = self.get_monitor_geometry();
        if !self.comp_scrolled.is_null() {
            let max_comp_h = compute_max_comp_scroll_height(mon.h, self.font_size);
            (self.gtk.gtk_scrolled_window_set_max_content_height)(self.comp_scrolled, max_comp_h);
        }
        let max_w = (mon.w - 32).max(320);
        let mut min_w: c_int = 0;
        let mut nat_w: c_int = 0;
        (self.gtk.gtk_widget_get_preferred_width)(self.card, &mut min_w, &mut nat_w);
        let min_floor = if self.compact_layout { 220 } else { 320 };
        let win_w = nat_w.min(max_w).max(min_floor);

        let mut min_h: c_int = 0;
        let mut nat_h: c_int = 0;
        (self.gtk.gtk_widget_get_preferred_height_for_width)(
            self.card,
            win_w,
            &mut min_h,
            &mut nat_h,
        );
        let win_h = nat_h
            .min((mon.h - 32).max(120))
            .max(if self.compact_layout { 36 } else { 58 });
        (self.gtk.gtk_window_resize)(self.win, win_w, win_h);

        let pos = resolve_desk_position(&DeskPositionInput {
            display_mode: self.display_mode.clone(),
            fixed_pos: self.fixed_pos,
            temp_drag_pos: self.temp_drag_pos,
            has_valid_caret: self.has_valid_caret,
            caret: DeskRect {
                x: self.caret.x,
                y: self.caret.y,
                w: self.caret.w,
                h: self.caret.h.max(20),
            },
            caret_gap: 4,
            extra_grow_h: 0,
            monitor: mon,
            win_w,
            win_h,
            max_comp_chars: self.max_comp_chars,
            font_size: self.font_size,
        });
        (self.gtk.gtk_window_move)(self.win, pos.x, pos.y);
        self.update_caret_overlay();
    }

    unsafe fn schedule_layout(&mut self) {
        self.resize_and_reposition();
        if !self.reposition_pending {
            self.reposition_pending = true;
            let payload = Box::into_raw(Box::new(WeakWinPayload {
                weak: self.self_weak.clone(),
            })) as *mut c_void;
            (self.ibus.g_idle_add)(Self::on_reposition_idle, payload);
        }
    }

    pub fn render_view_model(&mut self, vm: &DeskViewModel) {
        self.toast_gen = self.toast_gen.wrapping_add(1);

        if vm.surface == DeskSurfaceKind::Hidden {
            self.hide();
            return;
        }
        if vm.surface == DeskSurfaceKind::ModeToast {
            self.temp_drag_pos = None;
        }

        self.compact_layout = vm.compact_layout;

        unsafe {
            // Row 1: Composition
            if let Some(ref comp) = vm.composition {
                self.insert_mode = comp.insert_mode;
                let max_units = self.effective_max_comp_chars() as f64;
                let (markup, byte_idx) = format_comp_markup_and_caret(
                    &comp.text,
                    comp.cursor_pos,
                    comp.selection_start,
                    comp.selection_end,
                    max_units,
                );
                self.caret_byte_idx = byte_idx;
                let c_markup = cstr(&markup);
                (self.gtk.gtk_label_set_markup)(self.comp_label, c_markup.as_ptr());
                (self.gtk.gtk_widget_show_all)(self.comp_scrolled);
                self.comp_visible = true;
                self.update_caret_overlay();
            } else {
                self.caret_byte_idx = None;
                self.comp_visible = false;
                (self.gtk.gtk_widget_hide)(self.comp_scrolled);
                (self.gtk.gtk_widget_hide)(self.comp_overlay);
                (self.gtk.gtk_widget_hide)(self.comp_label);
                (self.gtk.gtk_widget_hide)(self.caret_bar);
            }

            // Row 2: Candidates
            let children = (self.gtk.gtk_container_get_children)(self.cand_box);
            let mut cur = children;
            while !cur.is_null() {
                let child = (*cur).data;
                cur = (*cur).next;
                (self.gtk.gtk_container_remove)(self.cand_box, child);
            }
            if !children.is_null() {
                (self.ibus.g_list_free)(children);
            }

            if let Some(ref cv) = vm.candidates {
                for item in &cv.items {
                    let word_esc = escape_markup_str(&item.text);
                    let item_markup = format!(
                        "<span foreground=\"#D2AE6D\" weight=\"bold\">{}.</span> {}",
                        item.key_label, word_esc
                    );
                    let ev = (self.gtk.gtk_event_box_new)();
                    (self.gtk.gtk_event_box_set_visible_window)(ev, 0);
                    let lbl = (self.gtk.gtk_label_new)(ptr::null());
                    let c_m = cstr(&item_markup);
                    (self.gtk.gtk_label_set_markup)(lbl, c_m.as_ptr());
                    set_style_class(self.gtk.as_ref(), lbl, "ruhi-cand", true);
                    if item.is_active {
                        set_style_class(self.gtk.as_ref(), lbl, "ruhi-cand-active", true);
                    }
                    (self.gtk.gtk_container_add)(ev, lbl);

                    let payload = Box::into_raw(Box::new(CandClickPayload {
                        global_idx: item.global_index,
                        weak: self.self_weak.clone(),
                    })) as *mut c_void;
                    let c_sig = cstr("button-press-event");
                    (self.ibus.g_signal_connect_data)(
                        ev,
                        c_sig.as_ptr(),
                        Self::on_cand_pressed as *const c_void,
                        payload,
                        Some(drop_boxed::<CandClickPayload>),
                        0,
                    );
                    (self.gtk.gtk_box_pack_start)(self.cand_box, ev, 0, 0, 0);
                }

                if vm.show_cand_top_separator {
                    (self.gtk.gtk_widget_show)(self.cand_sep);
                } else {
                    (self.gtk.gtk_widget_hide)(self.cand_sep);
                }
                (self.gtk.gtk_widget_show_all)(self.cand_box);
                self.cand_visible = true;
            } else {
                self.cand_visible = false;
                (self.gtk.gtk_widget_hide)(self.cand_sep);
                (self.gtk.gtk_widget_hide)(self.cand_box);
            }

            // Row 3: Status bar
            if let Some(ref st) = vm.status {
                self.insert_mode = st.insert_mode;
                let c_badge = cstr(&st.badge_text);
                (self.gtk.gtk_label_set_text)(self.badge_label, c_badge.as_ptr());

                let c_ins = cstr(&st.insert_label);
                (self.gtk.gtk_label_set_text)(self.ins_label, c_ins.as_ptr());
                if st.insert_mode {
                    set_style_class(self.gtk.as_ref(), self.ins_label, "ruhi-ovr", false);
                    set_style_class(self.gtk.as_ref(), self.ins_label, "ruhi-ins", true);
                } else {
                    set_style_class(self.gtk.as_ref(), self.ins_label, "ruhi-ins", false);
                    set_style_class(self.gtk.as_ref(), self.ins_label, "ruhi-ovr", true);
                }

                let c_meta = cstr(&st.meta_text);
                (self.gtk.gtk_label_set_text)(self.meta_label, c_meta.as_ptr());

                if st.show_top_separator {
                    (self.gtk.gtk_widget_show)(self.status_sep);
                } else {
                    (self.gtk.gtk_widget_hide)(self.status_sep);
                }
                (self.gtk.gtk_widget_show)(self.card);
                (self.gtk.gtk_widget_show_all)(self.status_ev);
                (self.gtk.gtk_widget_show)(self.win);

                if !st.show_insert_badge {
                    (self.gtk.gtk_widget_hide)(self.ins_label);
                }

                for act in &st.actions {
                    let btn = match act.id {
                        DeskActionId::LockComposition => self.lock_btn,
                        DeskActionId::RescueRecompute => self.rescue_btn,
                        DeskActionId::OpenSettings => self.settings_btn,
                    };
                    if act.visible {
                        (self.gtk.gtk_widget_show)(btn);
                    } else {
                        (self.gtk.gtk_widget_hide)(btn);
                    }
                }
            }

            self.schedule_layout();

            if let Some(ms) = vm.toast_duration_ms {
                let payload = Box::into_raw(Box::new(ToastTimerPayload {
                    weak: self.self_weak.clone(),
                    gen: self.toast_gen,
                })) as *mut c_void;
                (self.ibus.g_timeout_add)(ms, Self::on_toast_timeout, payload);
            }
        }
    }

    pub fn hide(&mut self) {
        self.toast_gen = self.toast_gen.wrapping_add(1);
        self.dragging = false;
        self.drag_moved = false;
        self.temp_drag_pos = None;
        self.comp_visible = false;
        self.cand_visible = false;
        if !self.win.is_null() {
            unsafe {
                (self.gtk.gtk_widget_hide)(self.win);
            }
        }
    }

    pub fn set_clipboard_text(&self, text: &str) {
        unsafe {
            let c_atom_name = cstr("CLIPBOARD");
            let atom = (self.gtk.gdk_atom_intern_static_string)(c_atom_name.as_ptr());
            let cb = (self.gtk.gtk_clipboard_get)(atom);
            if !cb.is_null() {
                let c_txt = cstr(text);
                (self.gtk.gtk_clipboard_set_text)(cb, c_txt.as_ptr(), text.len() as c_int);
                (self.gtk.gtk_clipboard_store)(cb);
            }
        }
    }

    pub fn wait_clipboard_text(&self) -> Option<String> {
        unsafe {
            let c_atom_name = cstr("CLIPBOARD");
            let atom = (self.gtk.gdk_atom_intern_static_string)(c_atom_name.as_ptr());
            let cb = (self.gtk.gtk_clipboard_get)(atom);
            if cb.is_null() {
                return None;
            }
            let ptr = (self.gtk.gtk_clipboard_wait_for_text)(cb);
            if ptr.is_null() {
                return None;
            }
            let s = CStr::from_ptr(ptr).to_string_lossy().into_owned();
            (self.ibus.g_free)(ptr as *mut c_void);
            if s.is_empty() { None } else { Some(s) }
        }
    }

    unsafe extern "C" fn on_reposition_idle(data: *mut c_void) -> c_int {
        if data.is_null() {
            return 0;
        }
        let boxed = Box::from_raw(data as *mut WeakWinPayload);
        if let Some(rc) = boxed.weak.upgrade() {
            if let Ok(mut w) = rc.try_borrow_mut() {
                w.reposition_pending = false;
                w.resize_and_reposition();
            }
        }
        0
    }

    unsafe extern "C" fn on_toast_timeout(data: *mut c_void) -> c_int {
        if data.is_null() {
            return 0;
        }
        let boxed = Box::from_raw(data as *mut ToastTimerPayload);
        if let Some(rc) = boxed.weak.upgrade() {
            if let Ok(w) = rc.try_borrow() {
                if w.toast_gen == boxed.gen && !w.win.is_null() {
                    (w.gtk.gtk_widget_hide)(w.win);
                }
            }
        }
        0
    }

    unsafe extern "C" fn on_lock_clicked(_btn: *mut c_void, data: *mut c_void) {
        if data.is_null() {
            return;
        }
        let payload = &*(data as *const WeakWinPayload);
        let cb_opt = payload
            .weak
            .upgrade()
            .and_then(|rc| rc.borrow().on_action_cb.clone());
        if let Some(cb) = cb_opt {
            cb("Ctrl+L");
        }
    }

    unsafe extern "C" fn on_rescue_clicked(_btn: *mut c_void, data: *mut c_void) {
        if data.is_null() {
            return;
        }
        let payload = &*(data as *const WeakWinPayload);
        let cb_opt = payload
            .weak
            .upgrade()
            .and_then(|rc| rc.borrow().on_action_cb.clone());
        if let Some(cb) = cb_opt {
            cb("Ctrl+Z");
        }
    }

    unsafe extern "C" fn on_settings_clicked(_btn: *mut c_void, data: *mut c_void) {
        if data.is_null() {
            return;
        }
        let payload = &*(data as *const WeakWinPayload);
        let cb_opt = payload
            .weak
            .upgrade()
            .and_then(|rc| rc.borrow().on_open_settings_cb.clone());
        if let Some(cb) = cb_opt {
            cb();
        }
    }

    unsafe extern "C" fn on_cand_pressed(
        _widget: *mut c_void,
        event: *mut c_void,
        data: *mut c_void,
    ) -> c_int {
        if data.is_null() || event.is_null() {
            return 0;
        }
        let payload = &*(data as *const CandClickPayload);
        let Some(rc) = payload.weak.upgrade() else {
            return 0;
        };
        let mut button: u32 = 0;
        let has_btn = {
            let w = rc.borrow();
            (w.gtk.gdk_event_get_button)(event, &mut button) != 0
        };
        if has_btn && button == 1 {
            let cb_opt = rc.borrow().on_select_cb.clone();
            if let Some(cb) = cb_opt {
                cb(payload.global_idx);
                return 1;
            }
        }
        0
    }

    unsafe extern "C" fn on_status_press(
        _widget: *mut c_void,
        event: *mut c_void,
        data: *mut c_void,
    ) -> c_int {
        if data.is_null() || event.is_null() {
            return 0;
        }
        let payload = &*(data as *const WeakWinPayload);
        let Some(rc) = payload.weak.upgrade() else {
            return 0;
        };
        let mut w = rc.borrow_mut();
        let mut button: u32 = 0;
        if (w.gtk.gdk_event_get_button)(event, &mut button) == 0 || button != 1 {
            return 0;
        }
        let mut rx: f64 = 0.0;
        let mut ry: f64 = 0.0;
        (w.gtk.gdk_event_get_root_coords)(event, &mut rx, &mut ry);
        let mut wx: c_int = 0;
        let mut wy: c_int = 0;
        (w.gtk.gtk_window_get_position)(w.win, &mut wx, &mut wy);
        w.dragging = true;
        w.drag_moved = false;
        w.drag_origin = (wx, wy);
        w.drag_offset = (rx.round() as i32 - wx, ry.round() as i32 - wy);
        1
    }

    unsafe extern "C" fn on_status_motion(
        _widget: *mut c_void,
        event: *mut c_void,
        data: *mut c_void,
    ) -> c_int {
        if data.is_null() || event.is_null() {
            return 0;
        }
        let payload = &*(data as *const WeakWinPayload);
        let Some(rc) = payload.weak.upgrade() else {
            return 0;
        };
        let mut w = rc.borrow_mut();
        if !w.dragging {
            return 0;
        }
        let mut rx: f64 = 0.0;
        let mut ry: f64 = 0.0;
        if (w.gtk.gdk_event_get_root_coords)(event, &mut rx, &mut ry) == 0 {
            return 0;
        }
        let nx = rx.round() as i32 - w.drag_offset.0;
        let ny = ry.round() as i32 - w.drag_offset.1;
        if !w.drag_moved
            && ((nx - w.drag_origin.0).abs() >= 2 || (ny - w.drag_origin.1).abs() >= 2)
        {
            w.drag_moved = true;
        }
        if w.drag_moved {
            if w.display_mode == "floating_fixed" {
                w.fixed_pos = Some(DeskPos { x: nx, y: ny });
            } else {
                w.temp_drag_pos = Some(DeskPos { x: nx, y: ny });
            }
            (w.gtk.gtk_window_move)(w.win, nx, ny);
        }
        1
    }

    unsafe extern "C" fn on_status_release(
        _widget: *mut c_void,
        _event: *mut c_void,
        data: *mut c_void,
    ) -> c_int {
        if data.is_null() {
            return 0;
        }
        let payload = &*(data as *const WeakWinPayload);
        let Some(rc) = payload.weak.upgrade() else {
            return 0;
        };
        let (save_action, save_cb) = {
            let mut w = rc.borrow_mut();
            let was_dragging = w.dragging;
            let was_moved = w.drag_moved;
            w.dragging = false;
            w.drag_moved = false;
            let dec = evaluate_desk_drag_release(&DeskDragReleaseInput {
                display_mode: w.display_mode.clone(),
                drag_behavior: w.drag_behavior.clone(),
                fixed_pos: w.fixed_pos,
                temp_drag_pos: w.temp_drag_pos,
                moved: was_dragging && was_moved,
            });
            w.display_mode = dec.display_mode;
            w.fixed_pos = dec.fixed_pos;
            w.temp_drag_pos = dec.temp_drag_pos;
            if let Some(ref sa) = dec.save_action {
                if sa.switch_to_fixed && !w.cand_visible {
                    let c_hint = cstr("↓ 選字 · ↑ 選詞 · Enter 送出 · 拖曳底部固定位置");
                    (w.gtk.gtk_label_set_text)(w.meta_label, c_hint.as_ptr());
                }
            }
            (dec.save_action, w.on_save_fixed_pos_cb.clone())
        };
        if let (Some(sa), Some(cb)) = (save_action, save_cb) {
            cb(sa.x, sa.y, sa.switch_to_fixed);
        }
        1
    }
}

impl Drop for RuhiInputDeskWindow {
    fn drop(&mut self) {
        unsafe {
            if !self.css_provider.is_null() {
                let screen = (self.gtk.gdk_screen_get_default)();
                if !screen.is_null() {
                    (self.gtk.gtk_style_context_remove_provider_for_screen)(
                        screen,
                        self.css_provider,
                    );
                }
                (self.ibus.g_object_unref)(self.css_provider);
                self.css_provider = ptr::null_mut();
            }
            if !self.win.is_null() {
                (self.gtk.gtk_widget_destroy)(self.win);
                self.win = ptr::null_mut();
            }
        }
    }
}

fn escape_markup_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        crate::markup::escape_pango_markup(ch, &mut out);
    }
    out
}

pub fn compute_max_comp_scroll_height(monitor_h: i32, font_size: i32) -> i32 {
    let target = ((monitor_h as f64) * 0.35).round() as i32;
    let floor = (((font_size as f64) * 1.45 * 3.0).round() as i32).clamp(140, 260);
    let ceiling = (monitor_h - 220).max(160);
    target.max(floor).min(ceiling)
}

pub fn compute_scroll_target_for_caret(
    caret_y: i32,
    line_h: i32,
    current_val: f64,
    page_size: f64,
    lower: f64,
    upper: f64,
) -> Option<f64> {
    if page_size <= 1.0 || upper <= lower + page_size + 0.5 {
        return None;
    }
    let max_val = (upper - page_size).max(lower);
    let margin = 8.0;
    let top = (caret_y as f64 - margin).max(lower);
    let bottom = (caret_y + line_h) as f64 + margin;
    if top < current_val {
        Some(top.clamp(lower, max_val))
    } else if bottom > current_val + page_size {
        Some((bottom - page_size).clamp(lower, max_val))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compute_max_comp_scroll_height() {
        assert_eq!(compute_max_comp_scroll_height(1080, 32), 378);
        assert_eq!(compute_max_comp_scroll_height(1440, 48), 504);
        assert_eq!(compute_max_comp_scroll_height(2160, 64), 756);
        assert_eq!(compute_max_comp_scroll_height(400, 32), 140);
        assert_eq!(compute_max_comp_scroll_height(350, 48), 160);
        assert_eq!(compute_max_comp_scroll_height(1080, 64), 378);
    }

    #[test]
    fn test_compute_scroll_target_for_caret() {
        // No overflow -> None
        assert_eq!(compute_scroll_target_for_caret(100, 40, 0.0, 300.0, 0.0, 280.0), None);
        assert_eq!(compute_scroll_target_for_caret(100, 40, 0.0, 300.0, 0.0, 300.0), None);
        // Caret already visible -> None
        assert_eq!(compute_scroll_target_for_caret(100, 40, 50.0, 300.0, 0.0, 600.0), None);
        // Caret above viewport -> scroll up with margin
        assert_eq!(compute_scroll_target_for_caret(30, 40, 50.0, 300.0, 0.0, 600.0), Some(22.0));
        // Caret near top -> clamped to lower
        assert_eq!(compute_scroll_target_for_caret(4, 40, 50.0, 300.0, 0.0, 600.0), Some(0.0));
        // Caret below viewport -> scroll down with margin
        assert_eq!(compute_scroll_target_for_caret(380, 40, 50.0, 300.0, 0.0, 600.0), Some(128.0));
        // Caret past bottom -> clamped to max_val (upper - page_size)
        assert_eq!(compute_scroll_target_for_caret(580, 40, 50.0, 300.0, 0.0, 600.0), Some(300.0));
    }
}
