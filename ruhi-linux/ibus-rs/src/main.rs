//! RuhI (如喜) Native Pure-Rust Linux IBus Engine (`ibus-engine-ruhi`).
//!
//! Zero Python runtime dependency: embeds `ruhi-session` + `ruhi-core` (`ruhi::desk_ui`)
//! directly and drives GLib / IBus 1.0 / GTK3 through dynamic runtime bindings.

mod config;
mod desk_window;
mod keymap;
mod markup;
mod sys_ffi;

use crate::config::{
    config_file_path, find_settings_executable, load_user_config_map, resolve_data_dir,
    resolve_icon_path, resolve_user_data_dir, save_desk_position_atomic, xdg_cache_dir,
};
use crate::desk_window::RuhiInputDeskWindow;
use crate::keymap::{evaluate_shift_release, map_key_to_ruhi};
use crate::sys_ffi::*;
use ruhi::desk_ui::{
    build_desk_view_model, build_inline_headless_aux_text, mode_switch_menu_hint,
    normalize_desk_display_mode, normalize_mode_switch_key, DeskThemeBundle, DeskViewInput,
};
use ruhi_session::{RuhiSession, RuhiSessionConfig, RuhiSessionSnapshot};
use serde_json::{Map, Value};
use std::cell::{Cell, RefCell};
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::ptr;
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Instant, SystemTime};

static ENGINE_SEQ: AtomicUsize = AtomicUsize::new(1);
static LOG_LOCK: Mutex<()> = Mutex::new(());

fn resolve_portable_log_path() -> PathBuf {
    if let Ok(explicit) = std::env::var("RUHI_PORTABLE_LOG") {
        let trimmed = explicit.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    if let Ok(root) = std::env::var("RUHI_ROOT_DIR") {
        let trimmed = root.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed).join("ruhi-ibus.log");
        }
    }
    xdg_cache_dir().join("ruhi-ibus.log")
}

fn write_log(level: &str, msg: &str) {
    let _guard = LOG_LOCK.lock();
    let log_path = resolve_portable_log_path();
    if let Some(parent) = log_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&log_path) {
        let secs = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let _ = writeln!(f, "{secs} [{level}] {msg}");
    }
}

pub fn log_info(msg: &str) {
    write_log("INFO", msg);
}

pub fn log_warn(msg: &str) {
    write_log("WARN", msg);
}

fn extract_surrounding_prefix_utf8(
    full_text: &str,
    cursor_pos: u32,
    anchor_pos: u32,
    max_chars: usize,
) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let end = cursor_pos.min(anchor_pos) as usize;
    let prefix: Vec<char> = full_text.chars().take(end).collect();
    let start = prefix.len().saturating_sub(max_chars);
    prefix[start..].iter().collect()
}

fn cstr(s: &str) -> CString {
    CString::new(s).unwrap_or_else(|_| CString::new("").unwrap())
}

unsafe extern "C" fn drop_rc<T>(data: *mut c_void, _closure: *mut c_void) {
    if !data.is_null() {
        drop(Rc::from_raw(data as *const T));
    }
}

unsafe extern "C" fn drop_boxed<T>(data: *mut c_void, _closure: *mut c_void) {
    if !data.is_null() {
        drop(Box::from_raw(data as *mut T));
    }
}

struct SharedBridge {
    data_dir: PathBuf,
    user_data_dir: PathBuf,
    cfg_path: PathBuf,
    cfg_mtime: Option<SystemTime>,
    config_map: Map<String, Value>,
    config_json: String,
    last_initial_kb: String,
    session: RuhiSession,
}

impl SharedBridge {
    fn new() -> Self {
        let data_dir = resolve_data_dir();
        let user_data_dir = resolve_user_data_dir();
        let cfg_path = config_file_path();
        let cfg_mtime = fs::metadata(&cfg_path).ok().and_then(|m| m.modified().ok());
        let config_map = load_user_config_map(&cfg_path, &data_dir, &user_data_dir);
        let config_json =
            serde_json::to_string(&Value::Object(config_map.clone())).unwrap_or_else(|_| "{}".into());
        let last_initial_kb = config_map
            .get("initial_keyboard_mode")
            .or_else(|| config_map.get("keyboard_mode"))
            .and_then(Value::as_str)
            .unwrap_or("auto")
            .trim()
            .to_string();

        let disp_mode = config_map
            .get("input_display_mode")
            .and_then(Value::as_str)
            .unwrap_or("smart_auto");
        log_info(&format!(
            "Initializing pure-Rust RuhI session (data_dir={}, user_data_dir={}, display_mode={})",
            data_dir.display(),
            user_data_dir.display(),
            disp_mode
        ));

        let mut session = RuhiSession::from_config_json(
            &data_dir.to_string_lossy(),
            &config_json,
        );
        session.ensure_runtime_bindings();

        Self {
            data_dir,
            user_data_dir,
            cfg_path,
            cfg_mtime,
            config_map,
            config_json,
            last_initial_kb,
            session,
        }
    }

    fn display_mode(&self) -> &'static str {
        normalize_desk_display_mode(
            self.config_map
                .get("input_display_mode")
                .and_then(Value::as_str)
                .unwrap_or("smart_auto"),
        )
    }

    fn drag_behavior(&self) -> &'static str {
        ruhi::desk_ui::normalize_desk_drag_behavior(
            self.config_map
                .get("desk_drag_behavior")
                .and_then(Value::as_str)
                .unwrap_or("temp_nudge"),
        )
    }

    fn mode_switch_key(&self) -> &'static str {
        normalize_mode_switch_key(
            self.config_map
                .get("mode_switch_key")
                .and_then(Value::as_str)
                .unwrap_or("capslock_and_long_shift"),
        )
    }

    fn reload_config_if_changed(&mut self) -> Option<RuhiSessionSnapshot> {
        if !self.cfg_path.is_file() {
            return None;
        }
        let cur_mtime = fs::metadata(&self.cfg_path).ok().and_then(|m| m.modified().ok());
        if self.cfg_mtime.is_some() && cur_mtime == self.cfg_mtime {
            return None;
        }
        let new_map = load_user_config_map(&self.cfg_path, &self.data_dir, &self.user_data_dir);
        let new_json =
            serde_json::to_string(&Value::Object(new_map.clone())).unwrap_or_else(|_| "{}".into());
        self.cfg_mtime = cur_mtime;
        if new_json == self.config_json {
            return None;
        }
        self.config_map = new_map;
        self.config_json = new_json;
        let new_initial_kb = self
            .config_map
            .get("initial_keyboard_mode")
            .or_else(|| self.config_map.get("keyboard_mode"))
            .and_then(Value::as_str)
            .unwrap_or("auto")
            .trim()
            .to_string();

        log_info(&format!(
            "Reloading updated RuhI config from {}",
            self.cfg_path.display()
        ));
        let cfg = serde_json::from_str::<RuhiSessionConfig>(&self.config_json).unwrap_or_default();
        let mut snap = self.session.apply_config(cfg);
        if !new_initial_kb.is_empty() && new_initial_kb != self.last_initial_kb {
            self.last_initial_kb = new_initial_kb.clone();
            snap = self.session.set_keyboard_mode(&new_initial_kb);
        }
        Some(snap)
    }

    fn save_desk_position(&mut self, x: i32, y: i32, switch_to_fixed: bool) {
        match save_desk_position_atomic(&self.cfg_path, x, y, switch_to_fixed) {
            Ok(new_mtime) => {
                self.config_map.insert("desk_x".to_string(), Value::from(x));
                self.config_map.insert("desk_y".to_string(), Value::from(y));
                if switch_to_fixed {
                    self.config_map.insert(
                        "input_display_mode".to_string(),
                        Value::from("floating_fixed"),
                    );
                }
                self.config_json = serde_json::to_string(&Value::Object(self.config_map.clone()))
                    .unwrap_or_else(|_| "{}".into());
                if new_mtime.is_some() {
                    self.cfg_mtime = new_mtime;
                }
            }
            Err(err) => {
                log_warn(&format!(
                    "Failed to save desk position to {}: {err}",
                    self.cfg_path.display()
                ));
            }
        }
    }
}

struct SharedRuntime {
    ibus: Rc<IBusApi>,
    gtk: Option<Rc<GtkApi>>,
    bridge: RefCell<SharedBridge>,
    desk: Option<Rc<RefCell<RuhiInputDeskWindow>>>,
    bus: *mut c_void,
    main_loop: *mut c_void,
    use_floating_desk: Cell<bool>,
    active_engine: RefCell<Option<Weak<RefCell<EngineInstance>>>>,
    last_focused_engine: Cell<usize>,
    last_surrounding_prefix: RefCell<Option<String>>,
}

impl SharedRuntime {
    fn open_settings() {
        if let Some(exe) = find_settings_executable() {
            match Command::new(&exe)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                Ok(_child) => {}
                Err(err) => log_warn(&format!("Failed to launch {}: {err}", exe.display())),
            }
        } else {
            log_warn("ruhi-settings binary not found");
        }
    }

    fn quit(&self) {
        if let Some(ref desk) = self.desk {
            if let Ok(mut d) = desk.try_borrow_mut() {
                d.hide();
            }
        }
        unsafe {
            if let Some(ref gtk) = self.gtk {
                if (gtk.gtk_main_level)() > 0 {
                    (gtk.gtk_main_quit)();
                }
            } else if !self.main_loop.is_null()
                && (self.ibus.g_main_loop_is_running)(self.main_loop) != 0
            {
                (self.ibus.g_main_loop_quit)(self.main_loop);
            }
        }
    }

    fn build_view_input(
        &self,
        snap: &RuhiSessionSnapshot,
        is_mode_toggle: bool,
    ) -> DeskViewInput {
        let b = self.bridge.borrow();
        DeskViewInput {
            display_mode: b.display_mode().to_string(),
            drag_behavior: b.drag_behavior().to_string(),
            mode_switch_key: b.mode_switch_key().to_string(),
            use_floating_desk: self.use_floating_desk.get(),
            is_mode_toggle,
            has_buffer: snap.has_buffer,
            composed: snap.composed.clone(),
            preedit: snap.preedit.clone(),
            cursor_pos: snap.cursor_pos,
            selection_start: snap.selection_start,
            selection_end: snap.selection_end,
            insert_mode: snap.insert_mode,
            show_candidates: snap.show_candidates,
            candidates: snap.candidates.clone(),
            candidate_idx: snap.candidate_idx,
            page_size: snap.page_size,
            quick_key_mode: snap.quick_key_mode.clone(),
            status_message: snap.status_message.clone(),
            mode_badge: snap.mode_badge.clone(),
            fullwidth_mode: snap.fullwidth_mode,
        }
    }
}

struct EngineInstance {
    rt: Rc<SharedRuntime>,
    self_weak: Weak<RefCell<EngineInstance>>,
    engine_ptr: *mut c_void,

    has_buffer: bool,
    fullwidth_mode: bool,
    mode_badge: String,
    keyboard_mode: String,
    page_size: usize,
    page_start: usize,
    last_snap: Option<RuhiSessionSnapshot>,
    last_cfg_check: Option<Instant>,
    is_focused: bool,
    shift_press_at: Option<Instant>,
    shift_keyval: Option<u32>,
    shift_tainted: bool,
    surrounding_supported: bool,
    cached_surrounding_prefix: Option<String>,

    prop_list: *mut c_void,
    mode_prop: *mut c_void,
    cycle_prop: *mut c_void,
    desk_prop: *mut c_void,
    fullwidth_prop: *mut c_void,
    settings_prop: *mut c_void,
}

impl EngineInstance {
    fn new(rt: Rc<SharedRuntime>, engine_ptr: *mut c_void) -> Rc<RefCell<Self>> {
        Rc::new_cyclic(|weak| {
            let ibus = &rt.ibus;
            let has_gtk = rt.gtk.is_some();

            let (prop_list, mode_prop, cycle_prop, desk_prop, fullwidth_prop, settings_prop) = unsafe {
                let pl = (ibus.ibus_prop_list_new)();
                (ibus.g_object_ref_sink)(pl);

                let mk_prop = |key: &str,
                               ptype: c_int,
                               label: &str,
                               tooltip: &str,
                               sensitive: bool,
                               state: c_int| {
                    let ck = cstr(key);
                    let cempty = cstr("");
                    let cl = cstr(label);
                    let ct = cstr(tooltip);
                    let lbl_t = (ibus.ibus_text_new_from_string)(cl.as_ptr());
                    let tip_t = (ibus.ibus_text_new_from_string)(ct.as_ptr());
                    let prop = (ibus.ibus_property_new)(
                        ck.as_ptr(),
                        ptype,
                        lbl_t,
                        cempty.as_ptr(),
                        tip_t,
                        if sensitive { 1 } else { 0 },
                        1,
                        state,
                        ptr::null_mut(),
                    );
                    (ibus.g_object_ref_sink)(prop);
                    (ibus.ibus_prop_list_append)(pl, prop);
                    prop
                };

                let mp = mk_prop(
                    "InputMode",
                    IBUS_PROP_TYPE_NORMAL,
                    "如喜模式：通（CapsLock 切換）",
                    "切換中／歐模式（CapsLock）",
                    true,
                    IBUS_PROP_STATE_UNCHECKED,
                );
                let c_sym = cstr("通");
                let sym_t = (ibus.ibus_text_new_from_string)(c_sym.as_ptr());
                (ibus.ibus_property_set_symbol)(mp, sym_t);

                let cp = mk_prop(
                    "CycleMode",
                    IBUS_PROP_TYPE_NORMAL,
                    "循環鍵盤模式（Ctrl+CapsLock）",
                    "依序切換已啟用鍵盤模式",
                    true,
                    IBUS_PROP_STATE_UNCHECKED,
                );

                let dp = mk_prop(
                    "DeskMode",
                    IBUS_PROP_TYPE_TOGGLE,
                    "如喜懸浮輸入座模式",
                    "切換三層懸浮輸入座／系統行內組字",
                    has_gtk,
                    if has_gtk {
                        IBUS_PROP_STATE_CHECKED
                    } else {
                        IBUS_PROP_STATE_UNCHECKED
                    },
                );

                let fp = mk_prop(
                    "FullWidth",
                    IBUS_PROP_TYPE_TOGGLE,
                    "全形模式（Shift+Space）",
                    "切換半形／全形",
                    true,
                    IBUS_PROP_STATE_UNCHECKED,
                );

                let sp = mk_prop(
                    "OpenSettings",
                    IBUS_PROP_TYPE_NORMAL,
                    "⚙ 如喜偏好設定中心...",
                    "開啟統一跨平台偏好設定中心（外觀、鍵盤、自訂詞庫與進階設定）",
                    true,
                    IBUS_PROP_STATE_UNCHECKED,
                );

                (pl, mp, cp, dp, fp, sp)
            };

            let mut inst = Self {
                rt: rt.clone(),
                self_weak: weak.clone(),
                engine_ptr,
                has_buffer: false,
                fullwidth_mode: false,
                mode_badge: "通".to_string(),
                keyboard_mode: "auto".to_string(),
                page_size: 9,
                page_start: 0,
                last_snap: None,
                last_cfg_check: None,
                is_focused: true,
                shift_press_at: None,
                shift_keyval: None,
                shift_tainted: false,
                surrounding_supported: false,
                cached_surrounding_prefix: None,
                prop_list,
                mode_prop,
                cycle_prop,
                desk_prop,
                fullwidth_prop,
                settings_prop,
            };
            let snap = inst.rt.bridge.borrow().session.get_state();
            inst.sync_cached_state(&snap);
            RefCell::new(inst)
        })
    }

    fn mark_active(&self) {
        *self.rt.active_engine.borrow_mut() = Some(self.self_weak.clone());
    }

    fn sync_surrounding_prefix_if_changed(&self, prefix: &str) {
        let changed = self
            .rt
            .last_surrounding_prefix
            .borrow()
            .as_deref()
            != Some(prefix);
        if !changed {
            return;
        }
        let _ = self
            .rt
            .bridge
            .borrow_mut()
            .session
            .set_surrounding_prefix(prefix);
        *self.rt.last_surrounding_prefix.borrow_mut() = Some(prefix.to_string());
    }

    fn poll_surrounding_text(&mut self) {
        let mut text_ptr: *mut c_void = ptr::null_mut();
        let mut cursor_pos: u32 = 0;
        let mut anchor_pos: u32 = 0;
        // Per IBus API docs, returned IBusText* is borrowed and must NOT be unref'd.
        unsafe {
            (self.rt.ibus.ibus_engine_get_surrounding_text)(
                self.engine_ptr,
                &mut text_ptr,
                &mut cursor_pos,
                &mut anchor_pos,
            );
            if text_ptr.is_null() {
                return;
            }
            let c_txt = (self.rt.ibus.ibus_text_get_text)(text_ptr);
            if c_txt.is_null() {
                return;
            }
            let Ok(full_text) = CStr::from_ptr(c_txt).to_str() else {
                return;
            };
            if !full_text.is_empty() {
                self.surrounding_supported = true;
                self.cached_surrounding_prefix = Some(extract_surrounding_prefix_utf8(
                    full_text,
                    cursor_pos,
                    anchor_pos,
                    192,
                ));
            } else if self.surrounding_supported {
                self.cached_surrounding_prefix = Some(String::new());
            }
        }
    }

    fn sync_cached_state(&mut self, snap: &RuhiSessionSnapshot) {
        self.has_buffer = snap.has_buffer;
        self.fullwidth_mode = snap.fullwidth_mode;
        if !snap.mode_badge.is_empty() {
            self.mode_badge = snap.mode_badge.clone();
        }
        if !snap.keyboard_mode.is_empty() {
            self.keyboard_mode = snap.keyboard_mode.clone();
        }
    }

    fn maybe_reload_config(&mut self, force: bool) {
        let now = Instant::now();
        if !force {
            if let Some(prev) = self.last_cfg_check {
                if now.duration_since(prev).as_secs_f64() < 1.0 {
                    return;
                }
            }
        }
        self.last_cfg_check = Some(now);

        let snap_opt = self.rt.bridge.borrow_mut().reload_config_if_changed();
        let Some(snap) = snap_opt else {
            return;
        };
        let has_gtk = self.rt.gtk.is_some();
        let mode_cfg = self.rt.bridge.borrow().display_mode();
        self.rt
            .use_floating_desk
            .set(has_gtk && mode_cfg != "inline_underline");
        if let Some(ref desk) = self.rt.desk {
            let map = self.rt.bridge.borrow().config_map.clone();
            desk.borrow_mut().apply_config(&map);
        }
        self.sync_cached_state(&snap);
        self.refresh_status_props();
    }

    fn refresh_status_props(&self) {
        let ibus = &self.rt.ibus;
        let sym = if self.fullwidth_mode {
            format!("{}·全", self.mode_badge)
        } else {
            self.mode_badge.clone()
        };
        let ms_key = self.rt.bridge.borrow().mode_switch_key();
        let hint = mode_switch_menu_hint(ms_key);
        let label = format!("如喜模式：{sym}（{hint}）");
        unsafe {
            let cs = cstr(&sym);
            let sym_t = (ibus.ibus_text_new_from_string)(cs.as_ptr());
            (ibus.ibus_property_set_symbol)(self.mode_prop, sym_t);

            let cl = cstr(&label);
            let lbl_t = (ibus.ibus_text_new_from_string)(cl.as_ptr());
            (ibus.ibus_property_set_label)(self.mode_prop, lbl_t);

            (ibus.ibus_property_set_state)(
                self.desk_prop,
                if self.rt.use_floating_desk.get() {
                    IBUS_PROP_STATE_CHECKED
                } else {
                    IBUS_PROP_STATE_UNCHECKED
                },
            );
            (ibus.ibus_property_set_state)(
                self.fullwidth_prop,
                if self.fullwidth_mode {
                    IBUS_PROP_STATE_CHECKED
                } else {
                    IBUS_PROP_STATE_UNCHECKED
                },
            );
            (ibus.ibus_engine_update_property)(self.engine_ptr, self.mode_prop);
            (ibus.ibus_engine_update_property)(self.engine_ptr, self.desk_prop);
            (ibus.ibus_engine_update_property)(self.engine_ptr, self.fullwidth_prop);
        }
    }

    fn clear_ui(&self) {
        let ibus = &self.rt.ibus;
        unsafe {
            (ibus.ibus_engine_hide_preedit_text)(self.engine_ptr);
            (ibus.ibus_engine_hide_auxiliary_text)(self.engine_ptr);
            (ibus.ibus_engine_hide_lookup_table)(self.engine_ptr);
        }
        if let Some(ref desk) = self.rt.desk {
            desk.borrow_mut().hide();
        }
    }

    fn clear_shift_tap_state(&mut self) {
        self.shift_press_at = None;
        self.shift_keyval = None;
        self.shift_tainted = false;
    }

    fn update_inline_preedit_only(&self, snap: &RuhiSessionSnapshot) -> (bool, i32, i32) {
        let ibus = &self.rt.ibus;
        let display_text = if !snap.composed.is_empty() {
            &snap.composed
        } else {
            &snap.preedit
        };
        let has_composed = !snap.composed.is_empty();
        let sel_start = snap.selection_start;
        let sel_end = snap.selection_end;

        unsafe {
            if self.has_buffer && !display_text.is_empty() {
                let text_len = display_text.chars().count();
                let cursor_pos = snap.cursor_pos.min(text_len) as u32;
                let c_disp = cstr(display_text);
                let ib_text = (ibus.ibus_text_new_from_string)(c_disp.as_ptr());
                let attrs = (ibus.ibus_attr_list_new)();
                let u_attr = (ibus.ibus_attr_underline_new)(
                    IBUS_ATTR_UNDERLINE_SINGLE,
                    0,
                    text_len as u32,
                );
                (ibus.ibus_attr_list_append)(attrs, u_attr);
                if has_composed && sel_start >= 0 && sel_end > sel_start {
                    let s = (sel_start as usize).min(text_len) as u32;
                    let e = (sel_end as usize).clamp(s as usize, text_len) as u32;
                    if e > s {
                        let bg = (ibus.ibus_attr_background_new)(0xD2AE6D, s, e);
                        let fg = (ibus.ibus_attr_foreground_new)(0x111111, s, e);
                        (ibus.ibus_attr_list_append)(attrs, bg);
                        (ibus.ibus_attr_list_append)(attrs, fg);
                    }
                }
                (ibus.ibus_text_set_attributes)(ib_text, attrs);
                (ibus.ibus_engine_update_preedit_text_with_mode)(
                    self.engine_ptr,
                    ib_text,
                    cursor_pos,
                    1,
                    IBUS_PREEDIT_COMMIT,
                );
            } else {
                (ibus.ibus_engine_hide_preedit_text)(self.engine_ptr);
            }
        }
        (has_composed, sel_start, sel_end)
    }

    fn apply_inline_ibus_ui(&mut self, snap: &RuhiSessionSnapshot) {
        let ibus = &self.rt.ibus;
        let (has_composed, sel_start, sel_end) = self.update_inline_preedit_only(snap);
        let has_manual_sel = has_composed && sel_start >= 0 && sel_end > sel_start;

        unsafe {
            if self.has_buffer || snap.show_candidates || !snap.status_message.trim().is_empty() {
                let aux = build_inline_headless_aux_text(
                    &self.mode_badge,
                    self.fullwidth_mode,
                    &snap.status_message,
                    has_manual_sel,
                );
                let c_aux = cstr(&aux);
                let aux_t = (ibus.ibus_text_new_from_string)(c_aux.as_ptr());
                (ibus.ibus_engine_update_auxiliary_text)(self.engine_ptr, aux_t, 1);
            } else {
                (ibus.ibus_engine_hide_auxiliary_text)(self.engine_ptr);
            }

            if snap.show_candidates && !snap.candidates.is_empty() {
                let eff_page_size = if (1..=10).contains(&snap.page_size) {
                    snap.page_size
                } else {
                    9
                };
                let clamped_idx = if snap.candidate_idx < snap.candidates.len() {
                    snap.candidate_idx
                } else {
                    0
                };
                self.page_size = eff_page_size;
                self.page_start = (clamped_idx / eff_page_size) * eff_page_size;

                let table = (ibus.ibus_lookup_table_new)(eff_page_size as u32, 0, 1, 1);
                (ibus.ibus_lookup_table_set_orientation)(table, IBUS_ORIENTATION_HORIZONTAL);
                let labels = if snap.quick_key_mode == "asdf" {
                    ["a", "s", "d", "f", "g", "h", "j", "k", "l", ";"]
                } else {
                    ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"]
                };
                for lbl in &labels[..eff_page_size] {
                    let cl = cstr(lbl);
                    let lt = (ibus.ibus_text_new_from_string)(cl.as_ptr());
                    (ibus.ibus_lookup_table_append_label)(table, lt);
                }
                for cand in &snap.candidates {
                    let cc = cstr(cand);
                    let ct = (ibus.ibus_text_new_from_string)(cc.as_ptr());
                    (ibus.ibus_lookup_table_append_candidate)(table, ct);
                }
                (ibus.ibus_lookup_table_set_cursor_pos)(table, clamped_idx as u32);
                (ibus.ibus_engine_update_lookup_table)(self.engine_ptr, table, 1);
            } else {
                (ibus.ibus_engine_hide_lookup_table)(self.engine_ptr);
            }
        }
    }

    fn apply_snapshot(&mut self, snap: RuhiSessionSnapshot, is_mode_toggle: bool) {
        let prev_badge = self.mode_badge.clone();
        let prev_fw = self.fullwidth_mode;
        self.sync_cached_state(&snap);

        if !snap.committed_chunk.is_empty() {
            if snap.committed_chunk.chars().count() >= 20 {
                log_info(&format!(
                    "Committed text to client (chars={}, lines={})",
                    snap.committed_chunk.chars().count(),
                    snap.committed_chunk.lines().count().max(1)
                ));
            }
            let ibus = &self.rt.ibus;
            let cc = cstr(&snap.committed_chunk);
            unsafe {
                let ct = (ibus.ibus_text_new_from_string)(cc.as_ptr());
                (ibus.ibus_engine_commit_text)(self.engine_ptr, ct);
            }
        }

        if let Some(ref desk) = self.rt.desk {
            let ibus = &self.rt.ibus;
            if self.rt.use_floating_desk.get() {
                unsafe {
                    (ibus.ibus_engine_hide_preedit_text)(self.engine_ptr);
                    (ibus.ibus_engine_hide_auxiliary_text)(self.engine_ptr);
                    (ibus.ibus_engine_hide_lookup_table)(self.engine_ptr);
                }
            } else {
                self.update_inline_preedit_only(&snap);
                unsafe {
                    (ibus.ibus_engine_hide_auxiliary_text)(self.engine_ptr);
                    (ibus.ibus_engine_hide_lookup_table)(self.engine_ptr);
                }
            }
            let view_in = self.rt.build_view_input(&snap, is_mode_toggle);
            let vm = build_desk_view_model(&view_in);
            desk.borrow_mut().render_view_model(&vm);
        } else {
            self.apply_inline_ibus_ui(&snap);
        }

        if prev_badge != self.mode_badge || prev_fw != self.fullwidth_mode {
            self.refresh_status_props();
        }
        self.last_snap = Some(snap);
    }

    fn handle_process_key_event(&mut self, keyval: u32, _keycode: u32, state: u32) -> bool {
        self.mark_active();

        let is_release = (state & IBUS_MOD_RELEASE) != 0;
        if !self.is_focused {
            if !is_release && self.has_buffer {
                log_warn(&format!(
                    "Ignoring keyval=0x{keyval:x} while unfocused to preserve active composition buffer"
                ));
            }
            return false;
        }
        let has_ctrl = (state & IBUS_MOD_CTRL) != 0;
        let has_shift = (state & IBUS_MOD_SHIFT) != 0;
        let has_alt = (state & IBUS_MOD_MOD1) != 0;
        let has_super = (state & (IBUS_MOD_SUPER | IBUS_MOD_META | IBUS_MOD_MOD4)) != 0;
        let has_lock = (state & IBUS_MOD_LOCK) != 0;

        let is_shift_key = keyval == IBUS_KEY_SHIFT_L || keyval == IBUS_KEY_SHIFT_R;
        if is_shift_key {
            if !is_release {
                if has_ctrl || has_alt || has_super {
                    self.shift_tainted = true;
                } else if self.shift_press_at.is_none() {
                    self.shift_press_at = Some(Instant::now());
                    self.shift_keyval = Some(keyval);
                    self.shift_tainted = false;
                } else if self.shift_keyval != Some(keyval) {
                    self.shift_tainted = true;
                }
                return false;
            }

            let press_at = self.shift_press_at;
            let orig_kv = self.shift_keyval;
            let tainted = self.shift_tainted;
            self.clear_shift_tap_state();

            if let Some(t0) = press_at {
                if orig_kv == Some(keyval) && !has_ctrl && !has_alt && !has_super {
                    self.maybe_reload_config(false);
                    let mode_sw = self.rt.bridge.borrow().mode_switch_key();
                    let held_sec = t0.elapsed().as_secs_f64();
                    if evaluate_shift_release(mode_sw, held_sec, tainted) {
                        let snap = self.rt.bridge.borrow_mut().session.toggle_mode();
                        self.apply_snapshot(snap, true);
                        return true;
                    }
                }
            }
            return false;
        }

        if is_release {
            return false;
        }

        if self.shift_press_at.is_some() {
            self.shift_tainted = true;
        }

        if has_alt || has_super {
            return false;
        }

        self.maybe_reload_config(false);

        let (mode_sw, capslock_cfg, shift_space_fw) = {
            let b = self.rt.bridge.borrow();
            let ms = b.mode_switch_key();
            let cl = b
                .config_map
                .get("capslock_switch")
                .and_then(Value::as_str)
                .unwrap_or("english_direct")
                .trim()
                .to_ascii_lowercase();
            let ss = b
                .config_map
                .get("shift_space_toggle_fullwidth")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            (ms, cl, ss)
        };
        let capslock_managed = mode_sw != "shift" && capslock_cfg != "none";

        if keyval == IBUS_KEY_CAPS_LOCK {
            if !has_ctrl && !has_shift && !capslock_managed {
                return false;
            }
            let snap = if has_ctrl && !has_shift {
                self.rt.bridge.borrow_mut().session.cycle_mode(true)
            } else if has_shift && !has_ctrl {
                self.rt.bridge.borrow_mut().session.cycle_mode(false)
            } else if !has_ctrl && !has_shift {
                self.rt.bridge.borrow_mut().session.toggle_mode()
            } else {
                return false;
            };
            self.apply_snapshot(snap, true);
            return true;
        }

        if keyval == IBUS_KEY_SPACE && has_shift && !has_ctrl {
            if !shift_space_fw {
                return false;
            }
            let snap = self.rt.bridge.borrow_mut().session.toggle_fullwidth();
            self.apply_snapshot(snap, true);
            return true;
        }

        let mut eff_keyval = keyval;
        if has_lock && capslock_managed {
            if (0x41..=0x5A).contains(&eff_keyval) && !has_shift {
                eff_keyval += 32;
            } else if (0x61..=0x7A).contains(&eff_keyval) && has_shift {
                eff_keyval -= 32;
            }
        }

        // Clipboard parity inside Input Desk (Ctrl+C/X/V, Ctrl+Insert, Shift+Delete, Shift+Insert)
        if self.has_buffer {
            if let Some(ref desk) = self.rt.desk {
                let is_copy = has_ctrl
                    && !has_shift
                    && matches!(
                        eff_keyval,
                        0x63 | 0x43 | IBUS_KEY_INSERT | IBUS_KEY_KP_INSERT
                    );
                let is_cut_ctrl = has_ctrl && !has_shift && matches!(eff_keyval, 0x78 | 0x58);
                let is_cut_shift = !has_ctrl
                    && has_shift
                    && matches!(eff_keyval, IBUS_KEY_DELETE | IBUS_KEY_KP_DELETE);
                let is_paste = (has_ctrl && !has_shift && matches!(eff_keyval, 0x76 | 0x56))
                    || (!has_ctrl
                        && has_shift
                        && matches!(eff_keyval, IBUS_KEY_INSERT | IBUS_KEY_KP_INSERT));

                if is_copy || is_cut_ctrl || is_cut_shift || is_paste {
                    let snap_cur = self
                        .last_snap
                        .clone()
                        .unwrap_or_else(|| self.rt.bridge.borrow().session.get_state());
                    let chars: Vec<char> = snap_cur.composed.chars().collect();
                    let sel_s = snap_cur.selection_start;
                    let sel_e = snap_cur.selection_end;
                    let has_manual_sel = !snap_cur.show_candidates
                        && sel_s >= 0
                        && sel_e > sel_s
                        && (sel_e as usize) <= chars.len();

                    if is_copy {
                        if has_manual_sel {
                            let selected: String =
                                chars[(sel_s as usize)..(sel_e as usize)].iter().collect();
                            desk.borrow().set_clipboard_text(&selected);
                            return true;
                        }
                        let snap = self.rt.bridge.borrow_mut().session.reset();
                        self.apply_snapshot(snap, false);
                        return true;
                    }
                    if is_cut_ctrl || (is_cut_shift && has_manual_sel) {
                        if has_manual_sel {
                            let selected: String =
                                chars[(sel_s as usize)..(sel_e as usize)].iter().collect();
                            desk.borrow().set_clipboard_text(&selected);
                            let snap = self
                                .rt
                                .bridge
                                .borrow_mut()
                                .session
                                .process_key_str("Delete");
                            self.apply_snapshot(snap, false);
                        }
                        return true;
                    }
                    if is_paste {
                        let pasted = desk.borrow().wait_clipboard_text();
                        if let Some(txt) = pasted {
                            let snap = self.rt.bridge.borrow_mut().session.paste_text(&txt);
                            self.apply_snapshot(snap, false);
                        }
                        return true;
                    }
                }
            }
        }

        let Some(ruhi_key) = map_key_to_ruhi(
            eff_keyval,
            has_ctrl,
            has_shift,
            self.has_buffer,
            self.fullwidth_mode,
            &self.keyboard_mode,
        ) else {
            if has_ctrl && self.has_buffer {
                return true;
            }
            return false;
        };

        if !self.has_buffer {
            self.poll_surrounding_text();
            if self.surrounding_supported {
                if let Some(prefix) = self.cached_surrounding_prefix.clone() {
                    self.sync_surrounding_prefix_if_changed(&prefix);
                }
            }
        }

        let snap = self
            .rt
            .bridge
            .borrow_mut()
            .session
            .process_key_str(&ruhi_key);

        if matches!(
            ruhi_key.as_str(),
            "Down" | "Up" | "Shift+Down" | "Tab" | "PageUp" | "PageDown"
        ) {
            log_info(&format!(
                "Nav key={} action={} show_cands={} n_cands={} mode={}",
                ruhi_key,
                snap.action,
                snap.show_candidates,
                snap.candidates.len(),
                snap.keyboard_mode
            ));
        }

        if snap.action == "none" && !snap.has_buffer && snap.committed_chunk.is_empty() {
            if has_lock && capslock_managed && !has_ctrl && (0x21..=0x7E).contains(&eff_keyval) {
                if let Some(ch) = char::from_u32(eff_keyval) {
                    let s = ch.to_string();
                    let cs = cstr(&s);
                    unsafe {
                        let ct = (self.rt.ibus.ibus_text_new_from_string)(cs.as_ptr());
                        (self.rt.ibus.ibus_engine_commit_text)(self.engine_ptr, ct);
                    }
                    return true;
                }
            }
            return false;
        }

        self.apply_snapshot(snap, false);
        true
    }
}

impl Drop for EngineInstance {
    fn drop(&mut self) {
        let ibus = &self.rt.ibus;
        unsafe {
            for ptr in [
                self.mode_prop,
                self.cycle_prop,
                self.desk_prop,
                self.fullwidth_prop,
                self.settings_prop,
                self.prop_list,
            ] {
                if !ptr.is_null() {
                    (ibus.g_object_unref)(ptr);
                }
            }
        }
    }
}

// ── IBus GObject Signal Callbacks ──

unsafe extern "C" fn on_bus_disconnected(_bus: *mut c_void, data: *mut c_void) {
    if data.is_null() {
        return;
    }
    let rt = &*(data as *const SharedRuntime);
    log_info("IBus bus disconnected signal received; quitting engine");
    rt.quit();
}

unsafe extern "C" fn on_bus_watchdog(data: *mut c_void) -> c_int {
    if data.is_null() {
        return 0;
    }
    let rt = &*(data as *const SharedRuntime);
    if (rt.ibus.ibus_bus_is_connected)(rt.bus) == 0 {
        log_warn("IBus bus is no longer connected; exiting engine");
        rt.quit();
        return 0;
    }
    1
}

unsafe extern "C" fn on_signal_poll(data: *mut c_void) -> c_int {
    if data.is_null() {
        return 0;
    }
    if QUIT_SIGNAL_FLAG.load(Ordering::SeqCst) {
        let rt = &*(data as *const SharedRuntime);
        log_info("POSIX termination signal received; quitting engine cleanly");
        rt.quit();
        return 0;
    }
    1
}

unsafe extern "C" fn on_create_engine(
    _factory: *mut c_void,
    engine_name: *const c_char,
    data: *mut c_void,
) -> *mut c_void {
    if data.is_null() {
        return ptr::null_mut();
    }
    let rt_ptr = data as *const SharedRuntime;
    let rt = Rc::from_raw(rt_ptr);
    let rt_clone = rt.clone();
    std::mem::forget(rt); // keep Rc alive in factory closure

    let name_str = if engine_name.is_null() {
        "ruhi"
    } else {
        CStr::from_ptr(engine_name).to_str().unwrap_or("ruhi")
    };
    let seq = ENGINE_SEQ.fetch_add(1, Ordering::Relaxed);
    let obj_path = format!("/org/freedesktop/IBus/Engine/{seq}");
    let c_name = cstr(name_str);
    let c_path = cstr(&obj_path);
    let conn = (rt_clone.ibus.ibus_bus_get_connection)(rt_clone.bus);
    let engine_ptr = (rt_clone.ibus.ibus_engine_new)(c_name.as_ptr(), c_path.as_ptr(), conn);
    if engine_ptr.is_null() {
        log_warn("ibus_engine_new returned null");
        return ptr::null_mut();
    }

    let inst = EngineInstance::new(rt_clone.clone(), engine_ptr);
    let weak = Rc::downgrade(&inst);
    let ibus = &rt_clone.ibus;

    let connect_weak = |sig: &str, cb: *const c_void| {
        let payload = Box::into_raw(Box::new(weak.clone())) as *mut c_void;
        let cs = cstr(sig);
        (ibus.g_signal_connect_data)(
            engine_ptr,
            cs.as_ptr(),
            cb,
            payload,
            Some(drop_boxed::<Weak<RefCell<EngineInstance>>>),
            0,
        );
    };

    connect_weak("process-key-event", on_process_key_event as *const c_void);
    connect_weak("set-cursor-location", on_set_cursor_location as *const c_void);
    connect_weak(
        "set-surrounding-text",
        on_set_surrounding_text as *const c_void,
    );
    connect_weak("enable", on_enable as *const c_void);
    connect_weak("disable", on_disable as *const c_void);
    connect_weak("focus-in", on_focus_in as *const c_void);
    connect_weak("focus-out", on_focus_out as *const c_void);
    connect_weak("reset", on_reset as *const c_void);
    connect_weak("property-activate", on_property_activate as *const c_void);
    connect_weak("candidate-clicked", on_candidate_clicked as *const c_void);
    connect_weak("page-up", on_page_up as *const c_void);
    connect_weak("page-down", on_page_down as *const c_void);

    // Owner Rc stays alive for the exact lifetime of IBusEngine GObject
    let c_destroy = cstr("destroy");
    (ibus.g_signal_connect_data)(
        engine_ptr,
        c_destroy.as_ptr(),
        on_engine_destroy as *const c_void,
        Rc::into_raw(inst) as *mut c_void,
        Some(drop_rc::<RefCell<EngineInstance>>),
        0,
    );

    engine_ptr
}

unsafe extern "C" fn on_engine_destroy(_engine: *mut c_void, _data: *mut c_void) {}

unsafe extern "C" fn on_process_key_event(
    _engine: *mut c_void,
    keyval: u32,
    keycode: u32,
    state: u32,
    data: *mut c_void,
) -> c_int {
    if data.is_null() {
        return 0;
    }
    let weak = &*(data as *const Weak<RefCell<EngineInstance>>);
    let Some(rc) = weak.upgrade() else {
        return 0;
    };
    let handled = rc
        .borrow_mut()
        .handle_process_key_event(keyval, keycode, state);
    if handled { 1 } else { 0 }
}

unsafe extern "C" fn on_set_cursor_location(
    _engine: *mut c_void,
    x: c_int,
    y: c_int,
    w: c_int,
    h: c_int,
    data: *mut c_void,
) {
    if data.is_null() {
        return;
    }
    let weak = &*(data as *const Weak<RefCell<EngineInstance>>);
    if let Some(rc) = weak.upgrade() {
        if let Some(ref desk) = rc.borrow().rt.desk {
            desk.borrow_mut().set_cursor_location(x, y, w, h);
        }
    }
}

unsafe extern "C" fn on_set_surrounding_text(
    _engine: *mut c_void,
    text: *mut c_void,
    cursor_pos: u32,
    anchor_pos: u32,
    data: *mut c_void,
) {
    if data.is_null() || text.is_null() {
        return;
    }
    let weak = &*(data as *const Weak<RefCell<EngineInstance>>);
    let Some(rc) = weak.upgrade() else {
        return;
    };
    let mut eng = rc.borrow_mut();
    let c_txt = (eng.rt.ibus.ibus_text_get_text)(text);
    if c_txt.is_null() {
        return;
    }
    let Ok(full_text) = CStr::from_ptr(c_txt).to_str() else {
        return;
    };
    let prefix = extract_surrounding_prefix_utf8(full_text, cursor_pos, anchor_pos, 192);
    eng.surrounding_supported = true;
    eng.cached_surrounding_prefix = Some(prefix.clone());
    if eng.is_focused && !eng.has_buffer {
        eng.sync_surrounding_prefix_if_changed(&prefix);
    }
}

unsafe extern "C" fn on_enable(_engine: *mut c_void, data: *mut c_void) {
    if data.is_null() {
        return;
    }
    let weak = &*(data as *const Weak<RefCell<EngineInstance>>);
    if let Some(rc) = weak.upgrade() {
        let mut eng = rc.borrow_mut();
        eng.mark_active();
        (eng.rt.ibus.ibus_engine_register_properties)(eng.engine_ptr, eng.prop_list);
        let snap = eng.rt.bridge.borrow().session.get_state();
        if snap.has_buffer {
            eng.apply_snapshot(snap, false);
        }
        eng.refresh_status_props();
    }
}

unsafe extern "C" fn on_disable(_engine: *mut c_void, data: *mut c_void) {
    if data.is_null() {
        return;
    }
    let weak = &*(data as *const Weak<RefCell<EngineInstance>>);
    if let Some(rc) = weak.upgrade() {
        let mut eng = rc.borrow_mut();
        eng.clear_shift_tap_state();
        eng.clear_ui();
    }
}

unsafe extern "C" fn on_focus_in(_engine: *mut c_void, data: *mut c_void) {
    if data.is_null() {
        return;
    }
    let weak = &*(data as *const Weak<RefCell<EngineInstance>>);
    if let Some(rc) = weak.upgrade() {
        let mut eng = rc.borrow_mut();
        eng.is_focused = true;
        eng.mark_active();
        eng.maybe_reload_config(true);
        let cur_eng_id = eng.engine_ptr as usize;
        if eng.rt.last_focused_engine.get() != cur_eng_id {
            eng.rt.last_focused_engine.set(cur_eng_id);
            *eng.rt.last_surrounding_prefix.borrow_mut() = None;
            if !eng.has_buffer {
                eng.sync_surrounding_prefix_if_changed("");
            }
        }
        eng.surrounding_supported = false;
        eng.cached_surrounding_prefix = None;
        eng.poll_surrounding_text();
        if !eng.has_buffer && eng.surrounding_supported {
            if let Some(prefix) = eng.cached_surrounding_prefix.clone() {
                eng.sync_surrounding_prefix_if_changed(&prefix);
            }
        }
        (eng.rt.ibus.ibus_engine_register_properties)(eng.engine_ptr, eng.prop_list);
        let snap = eng.rt.bridge.borrow().session.get_state();
        if snap.has_buffer {
            eng.apply_snapshot(snap, false);
        }
        eng.refresh_status_props();
    }
}

unsafe extern "C" fn on_focus_out(_engine: *mut c_void, data: *mut c_void) {
    if data.is_null() {
        return;
    }
    let weak = &*(data as *const Weak<RefCell<EngineInstance>>);
    if let Some(rc) = weak.upgrade() {
        let mut eng = rc.borrow_mut();
        eng.is_focused = false;
        eng.clear_shift_tap_state();
        eng.clear_ui();
    }
}

unsafe extern "C" fn on_reset(_engine: *mut c_void, data: *mut c_void) {
    if data.is_null() {
        return;
    }
    let weak = &*(data as *const Weak<RefCell<EngineInstance>>);
    if let Some(rc) = weak.upgrade() {
        rc.borrow().clear_ui();
    }
}

unsafe extern "C" fn on_property_activate(
    _engine: *mut c_void,
    prop_name: *const c_char,
    _state: u32,
    data: *mut c_void,
) {
    if data.is_null() || prop_name.is_null() {
        return;
    }
    let weak = &*(data as *const Weak<RefCell<EngineInstance>>);
    let Some(rc) = weak.upgrade() else {
        return;
    };
    let name = CStr::from_ptr(prop_name).to_string_lossy();
    let mut eng = rc.borrow_mut();
    eng.mark_active();
    match name.as_ref() {
        "InputMode" => {
            let snap = eng.rt.bridge.borrow_mut().session.toggle_mode();
            eng.apply_snapshot(snap, true);
        }
        "CycleMode" => {
            let snap = eng.rt.bridge.borrow_mut().session.cycle_mode(true);
            eng.apply_snapshot(snap, true);
        }
        "FullWidth" => {
            let snap = eng.rt.bridge.borrow_mut().session.toggle_fullwidth();
            eng.apply_snapshot(snap, true);
        }
        "DeskMode" if eng.rt.gtk.is_some() => {
            let next = !eng.rt.use_floating_desk.get();
            eng.rt.use_floating_desk.set(next);
            eng.clear_ui();
            let snap = eng.rt.bridge.borrow().session.get_state();
            eng.apply_snapshot(snap, false);
            eng.refresh_status_props();
        }
        "OpenSettings" => {
            SharedRuntime::open_settings();
        }
        _ => {}
    }
}

unsafe extern "C" fn on_candidate_clicked(
    _engine: *mut c_void,
    index: u32,
    _button: u32,
    _state: u32,
    data: *mut c_void,
) {
    if data.is_null() {
        return;
    }
    let weak = &*(data as *const Weak<RefCell<EngineInstance>>);
    if let Some(rc) = weak.upgrade() {
        let mut eng = rc.borrow_mut();
        let global_idx = eng.page_start + index as usize;
        let snap = eng
            .rt
            .bridge
            .borrow_mut()
            .session
            .select_candidate(global_idx);
        eng.apply_snapshot(snap, false);
    }
}

unsafe extern "C" fn on_page_up(_engine: *mut c_void, data: *mut c_void) {
    if data.is_null() {
        return;
    }
    let weak = &*(data as *const Weak<RefCell<EngineInstance>>);
    if let Some(rc) = weak.upgrade() {
        let mut eng = rc.borrow_mut();
        if eng.has_buffer {
            let snap = eng
                .rt
                .bridge
                .borrow_mut()
                .session
                .process_key_str("PageUp");
            eng.apply_snapshot(snap, false);
        }
    }
}

unsafe extern "C" fn on_page_down(_engine: *mut c_void, data: *mut c_void) {
    if data.is_null() {
        return;
    }
    let weak = &*(data as *const Weak<RefCell<EngineInstance>>);
    if let Some(rc) = weak.upgrade() {
        let mut eng = rc.borrow_mut();
        if eng.has_buffer {
            let snap = eng
                .rt
                .bridge
                .borrow_mut()
                .session
                .process_key_str("PageDown");
            eng.apply_snapshot(snap, false);
        }
    }
}

fn self_test() -> i32 {
    // 1. Unified Rust desk_ui theme & DeskViewModel parity
    let dark = DeskThemeBundle::build(true, 85);
    let light = DeskThemeBundle::build(false, 85);
    assert_eq!(dark.css.border, "#A38552");
    assert_eq!(light.css.border, "#B0863E");
    assert_eq!(dark.css.bg, "rgba(18, 20, 26, 0.85)");

    let vm = build_desk_view_model(&DeskViewInput {
        display_mode: "smart_auto".to_string(),
        drag_behavior: "temp_nudge".to_string(),
        mode_switch_key: "capslock_and_long_shift".to_string(),
        use_floating_desk: false,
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
    });
    assert!(vm.composition.is_none());
    assert!(vm.status.as_ref().unwrap().meta_text.contains("⚙"));

    // 2. Keymap & markup parity
    assert!(evaluate_shift_release("shift", 0.05, false));
    assert!(!evaluate_shift_release("capslock_and_long_shift", 0.15, false));
    assert!(evaluate_shift_release("capslock_and_long_shift", 0.36, false));
    assert_eq!(
        map_key_to_ruhi(IBUS_KEY_RETURN, false, false, true, false, "auto").as_deref(),
        Some("Return")
    );
    let (mk, cb) = crate::markup::format_comp_markup_and_caret("如喜", 2, -1, -1, 15.0);
    assert_eq!(mk, "如喜");
    assert_eq!(cb, Some(6));

    // 3. Session typing + commit sanity check in isolated temp user_data_dir
    let data_dir = resolve_data_dir();
    let tmp_user = std::env::temp_dir().join(format!("ruhi_ibus_selftest_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp_user);
    fs::create_dir_all(&tmp_user).unwrap();
    let cfg_json = serde_json::json!({
        "user_data_dir": tmp_user.to_string_lossy(),
        "enabled_keyboard_modes": ["auto", "english", "hsu"],
        "initial_keyboard_mode": "auto"
    })
    .to_string();

    let mut sess = RuhiSession::from_config_json(&data_dir.to_string_lossy(), &cfg_json);
    sess.ensure_runtime_bindings();
    let st0 = sess.get_state();
    let mut st = st0.clone();
    for k in ["b", "j", "6", "v", "u", "3"] {
        st = sess.process_key_str(k);
    }
    assert_eq!(st.composed, "如喜", "unexpected composed: {}", st.composed);
    let st_commit = sess.process_key_str("Return");
    assert_eq!(
        st_commit.committed_chunk, "如喜",
        "unexpected commit: {}",
        st_commit.committed_chunk
    );
    drop(sess);
    let _ = fs::remove_dir_all(&tmp_user);

    println!(
        "SELF_TEST_OK: mode={} badge={} committed={}",
        st0.keyboard_mode, st0.mode_badge, st_commit.committed_chunk
    );
    0
}

fn run_daemon(exec_by_ibus: bool, no_gui: bool) -> i32 {
    if !no_gui {
        if std::env::var_os("DISPLAY").is_none() {
            std::env::set_var("DISPLAY", ":0");
        }
        std::env::set_var("GDK_BACKEND", "x11");
    }

    if exec_by_ibus && arm_linux_parent_death_signal() {
        return 0;
    }

    let ibus = match IBusApi::load() {
        Ok(api) => Rc::new(api),
        Err(err) => {
            log_warn(&format!("Failed to load libibus-1.0 / GLib: {err}"));
            eprintln!("Failed to load IBus runtime: {err}");
            return 1;
        }
    };

    let gtk = if no_gui {
        None
    } else {
        GtkApi::try_load_and_init().map(Rc::new)
    };

    unsafe {
        (ibus.ibus_init)();
        let main_loop = if gtk.is_none() {
            (ibus.g_main_loop_new)(ptr::null_mut(), 0)
        } else {
            ptr::null_mut()
        };
        let bus = (ibus.ibus_bus_new)();
        if bus.is_null() {
            log_warn("ibus_bus_new returned null");
            return 1;
        }
        let conn = (ibus.ibus_bus_get_connection)(bus);
        if conn.is_null() {
            log_warn("ibus_bus_get_connection returned null (is ibus-daemon running?)");
            return 1;
        }

        let bridge = SharedBridge::new();
        let use_floating = gtk.is_some() && bridge.display_mode() != "inline_underline";
        let desk = gtk
            .as_ref()
            .map(|g| RuhiInputDeskWindow::new(ibus.clone(), g.clone(), &bridge.config_map));

        let rt = Rc::new(SharedRuntime {
            ibus: ibus.clone(),
            gtk: gtk.clone(),
            bridge: RefCell::new(bridge),
            desk: desk.clone(),
            bus,
            main_loop,
            use_floating_desk: Cell::new(use_floating),
            active_engine: RefCell::new(None),
            last_focused_engine: Cell::new(0),
            last_surrounding_prefix: RefCell::new(None),
        });

        // Wire desk callbacks back into active engine / SharedRuntime
        if let Some(ref d) = desk {
            let rt_sel = Rc::downgrade(&rt);
            let on_select: desk_window::SelectCandidateCb = Rc::new(move |idx| {
                if let Some(r) = rt_sel.upgrade() {
                    let active = r.active_engine.borrow().clone().and_then(|w| w.upgrade());
                    if let Some(eng_rc) = active {
                        let mut eng = eng_rc.borrow_mut();
                        let snap = eng.rt.bridge.borrow_mut().session.select_candidate(idx);
                        eng.apply_snapshot(snap, false);
                    } else {
                        let snap = r.bridge.borrow_mut().session.select_candidate(idx);
                        let view_in = r.build_view_input(&snap, false);
                        let vm = build_desk_view_model(&view_in);
                        if let Some(ref d_rc) = r.desk {
                            d_rc.borrow_mut().render_view_model(&vm);
                        }
                    }
                }
            });

            let rt_act = Rc::downgrade(&rt);
            let on_action: desk_window::ActionCb = Rc::new(move |key_name| {
                if let Some(r) = rt_act.upgrade() {
                    let active = r.active_engine.borrow().clone().and_then(|w| w.upgrade());
                    if let Some(eng_rc) = active {
                        let mut eng = eng_rc.borrow_mut();
                        let snap = eng.rt.bridge.borrow_mut().session.process_key_str(key_name);
                        eng.apply_snapshot(snap, false);
                    }
                }
            });

            let on_open_settings: desk_window::OpenSettingsCb =
                Rc::new(|| SharedRuntime::open_settings());

            let rt_save = Rc::downgrade(&rt);
            let on_save_fixed: desk_window::SaveFixedPosCb =
                Rc::new(move |x, y, switched| {
                    if let Some(r) = rt_save.upgrade() {
                        r.bridge.borrow_mut().save_desk_position(x, y, switched);
                    }
                });

            d.borrow_mut()
                .set_callbacks(on_select, on_action, on_open_settings, on_save_fixed);
        }

        let factory = (ibus.ibus_factory_new)(conn);

        let rt_disc = Rc::into_raw(rt.clone()) as *mut c_void;
        let c_disc = cstr("disconnected");
        (ibus.g_signal_connect_data)(
            bus,
            c_disc.as_ptr(),
            on_bus_disconnected as *const c_void,
            rt_disc,
            Some(drop_rc::<SharedRuntime>),
            0,
        );

        let rt_fac = Rc::into_raw(rt.clone()) as *mut c_void;
        let c_create = cstr("create-engine");
        (ibus.g_signal_connect_data)(
            factory,
            c_create.as_ptr(),
            on_create_engine as *const c_void,
            rt_fac,
            Some(drop_rc::<SharedRuntime>),
            0,
        );

        if exec_by_ibus {
            let c_bus_name = cstr("org.freedesktop.IBus.RuhI");
            (ibus.ibus_bus_request_name)(bus, c_bus_name.as_ptr(), 0);
        } else {
            let c_comp_name = cstr("org.freedesktop.IBus.RuhI");
            let c_comp_desc = cstr("RuhI (如喜) Universal Chinese Input Method");
            let c_ver = cstr("0.9.261221.1");
            let c_lic = cstr("Apache-2.0");
            let c_auth = cstr("RuhOS Community");
            let c_url = cstr("https://github.com/Yuktesha/ruhi");
            let c_cmd = cstr("");
            let c_td = cstr("ibus-ruhi");
            let comp = (ibus.ibus_component_new)(
                c_comp_name.as_ptr(),
                c_comp_desc.as_ptr(),
                c_ver.as_ptr(),
                c_lic.as_ptr(),
                c_auth.as_ptr(),
                c_url.as_ptr(),
                c_cmd.as_ptr(),
                c_td.as_ptr(),
            );
            let c_ename = cstr("ruhi");
            let c_elong = cstr("RuhI (如喜)");
            let c_edesc = cstr("如喜（RuhI）智慧型中文／多語輸入法");
            let c_lang = cstr("zh_TW");
            let icon_path = resolve_icon_path();
            let c_icon = cstr(&icon_path);
            let c_layout = cstr("us");
            let edesc = (ibus.ibus_engine_desc_new)(
                c_ename.as_ptr(),
                c_elong.as_ptr(),
                c_edesc.as_ptr(),
                c_lang.as_ptr(),
                c_lic.as_ptr(),
                c_auth.as_ptr(),
                c_icon.as_ptr(),
                c_layout.as_ptr(),
            );
            (ibus.ibus_component_add_engine)(comp, edesc);
            (ibus.ibus_bus_register_component)(bus, comp);
        }

        install_posix_signal_handlers();
        let rt_ptr = Rc::as_ptr(&rt) as *mut c_void;
        (ibus.g_timeout_add_seconds)(5, on_bus_watchdog, rt_ptr);
        (ibus.g_timeout_add)(250, on_signal_poll, rt_ptr);

        if let Some(ref g) = gtk {
            (g.gtk_main)();
        } else if !main_loop.is_null() {
            (ibus.g_main_loop_run)(main_loop);
        }

        // Clean up active engine pointer and desk window before shutting down
        *rt.active_engine.borrow_mut() = None;
        if let Some(ref d) = desk {
            d.borrow_mut().hide();
        }
        if !main_loop.is_null() {
            // GMainLoop is freed only if created without gtk
            (ibus.g_object_unref)(factory);
            (ibus.g_object_unref)(bus);
        }
    }
    0
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--test") {
        std::process::exit(self_test());
    }
    let exec_by_ibus = args.iter().any(|a| a == "--ibus");
    let no_gui = args.iter().any(|a| a == "--no-gui");
    std::process::exit(run_daemon(exec_by_ibus, no_gui));
}

#[cfg(test)]
mod tests {
    use super::extract_surrounding_prefix_utf8;

    #[test]
    fn test_extract_surrounding_prefix_utf8_cjk_and_selection() {
        let text = "我的太太吳玟蓉，她很愛我。";
        // Cursor at index 8 (right after '，'), no selection
        assert_eq!(
            extract_surrounding_prefix_utf8(text, 8, 8, 192),
            "我的太太吳玟蓉，"
        );
        // Active selection cursor > anchor: prefix stops at min(cursor, anchor)
        assert_eq!(
            extract_surrounding_prefix_utf8(text, 10, 4, 192),
            "我的太太"
        );
        // Active selection anchor > cursor
        assert_eq!(
            extract_surrounding_prefix_utf8(text, 4, 10, 192),
            "我的太太"
        );
        // Out-of-bounds cursor clamps safely to string end
        assert_eq!(extract_surrounding_prefix_utf8(text, 999, 999, 192), text);
        // Max chars keeps trailing suffix of the prefix
        assert_eq!(
            extract_surrounding_prefix_utf8(text, 8, 8, 4),
            "吳玟蓉，"
        );
        assert_eq!(extract_surrounding_prefix_utf8(text, 0, 0, 192), "");
        assert_eq!(extract_surrounding_prefix_utf8(text, 8, 8, 0), "");
    }
}
