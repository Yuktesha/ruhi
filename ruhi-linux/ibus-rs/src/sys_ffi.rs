//! Dynamic `dlopen`/`dlsym` FFI bindings for GLib, GObject, Pango, GDK3, GTK3, and IBus 1.0.
//!
//! Avoids compile-time `-dev` header packages and eliminates all Python / PyGObject runtime dependencies.

#![allow(non_camel_case_types, dead_code)]

use std::ffi::{c_char, c_int, c_void, CString};
use std::sync::atomic::{AtomicBool, Ordering};

const RTLD_NOW: c_int = 0x0002;
const RTLD_GLOBAL: c_int = 0x0100;

extern "C" {
    fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    fn prctl(option: c_int, arg2: usize, arg3: usize, arg4: usize, arg5: usize) -> c_int;
    fn getppid() -> i32;
    fn signal(sig: c_int, handler: usize) -> usize;
}

pub static QUIT_SIGNAL_FLAG: AtomicBool = AtomicBool::new(false);

extern "C" fn on_posix_signal(_sig: c_int) {
    QUIT_SIGNAL_FLAG.store(true, Ordering::SeqCst);
}

pub fn install_posix_signal_handlers() {
    const SIGHUP: c_int = 1;
    const SIGINT: c_int = 2;
    const SIGTERM: c_int = 15;
    unsafe {
        let handler = on_posix_signal as *const () as usize;
        signal(SIGTERM, handler);
        signal(SIGINT, handler);
        signal(SIGHUP, handler);
    }
}

/// Arm Linux `PR_SET_PDEATHSIG(SIGTERM)` so child exits cleanly if `ibus-daemon` dies.
/// Returns `true` if parent is already init (`ppid == 1`).
pub fn arm_linux_parent_death_signal() -> bool {
    const PR_SET_PDEATHSIG: c_int = 1;
    const SIGTERM: usize = 15;
    unsafe {
        let _ = prctl(PR_SET_PDEATHSIG, SIGTERM, 0, 0, 0);
        getppid() == 1
    }
}

// Verified GTK3 / GDK3 / Pango constants
pub const GTK_WINDOW_POPUP: c_int = 1;
pub const GTK_ORIENTATION_HORIZONTAL: c_int = 0;
pub const GTK_ORIENTATION_VERTICAL: c_int = 1;
pub const GTK_ALIGN_START: c_int = 1;
pub const GTK_ALIGN_END: c_int = 2;
pub const GTK_RELIEF_NONE: c_int = 2;
pub const GTK_POLICY_ALWAYS: c_int = 0;
pub const GTK_POLICY_AUTOMATIC: c_int = 1;
pub const GTK_POLICY_NEVER: c_int = 2;
pub const GTK_SHADOW_NONE: c_int = 0;
pub const GTK_STYLE_PROVIDER_PRIORITY_APPLICATION: u32 = 600;
pub const GDK_BUTTON_PRESS_MASK: c_int = 0x100;
pub const GDK_BUTTON_RELEASE_MASK: c_int = 0x200;
pub const GDK_POINTER_MOTION_MASK: c_int = 0x4;
pub const PANGO_SCALE: i32 = 1024;

// Verified IBus constants
pub const IBUS_PROP_TYPE_NORMAL: c_int = 0;
pub const IBUS_PROP_TYPE_TOGGLE: c_int = 1;
pub const IBUS_PROP_STATE_UNCHECKED: c_int = 0;
pub const IBUS_PROP_STATE_CHECKED: c_int = 1;
pub const IBUS_ATTR_UNDERLINE_SINGLE: c_int = 1;
pub const IBUS_PREEDIT_COMMIT: c_int = 1;
pub const IBUS_ORIENTATION_HORIZONTAL: c_int = 0;

// IBus modifier masks
pub const IBUS_MOD_SHIFT: u32 = 0x1;
pub const IBUS_MOD_LOCK: u32 = 0x2;
pub const IBUS_MOD_CTRL: u32 = 0x4;
pub const IBUS_MOD_MOD1: u32 = 0x8;
pub const IBUS_MOD_MOD4: u32 = 0x40;
pub const IBUS_MOD_SUPER: u32 = 0x400_0000;
pub const IBUS_MOD_META: u32 = 0x1000_0000;
pub const IBUS_MOD_RELEASE: u32 = 0x4000_0000;

// IBus / X11 keysyms
pub const IBUS_KEY_SHIFT_L: u32 = 0xffe1;
pub const IBUS_KEY_SHIFT_R: u32 = 0xffe2;
pub const IBUS_KEY_CAPS_LOCK: u32 = 0xffe5;
pub const IBUS_KEY_BACKSPACE: u32 = 0xff08;
pub const IBUS_KEY_RETURN: u32 = 0xff0d;
pub const IBUS_KEY_KP_ENTER: u32 = 0xff8d;
pub const IBUS_KEY_DELETE: u32 = 0xffff;
pub const IBUS_KEY_KP_DELETE: u32 = 0xff9f;
pub const IBUS_KEY_INSERT: u32 = 0xff63;
pub const IBUS_KEY_KP_INSERT: u32 = 0xff9e;
pub const IBUS_KEY_ESCAPE: u32 = 0xff1b;
pub const IBUS_KEY_TAB: u32 = 0xff09;
pub const IBUS_KEY_ISO_LEFT_TAB: u32 = 0xfe20;
pub const IBUS_KEY_SPACE: u32 = 0x20;
pub const IBUS_KEY_KP_SPACE: u32 = 0xff80;
pub const IBUS_KEY_UP: u32 = 0xff52;
pub const IBUS_KEY_KP_UP: u32 = 0xff97;
pub const IBUS_KEY_DOWN: u32 = 0xff54;
pub const IBUS_KEY_KP_DOWN: u32 = 0xff99;
pub const IBUS_KEY_LEFT: u32 = 0xff51;
pub const IBUS_KEY_KP_LEFT: u32 = 0xff96;
pub const IBUS_KEY_RIGHT: u32 = 0xff53;
pub const IBUS_KEY_KP_RIGHT: u32 = 0xff98;
pub const IBUS_KEY_HOME: u32 = 0xff50;
pub const IBUS_KEY_KP_HOME: u32 = 0xff95;
pub const IBUS_KEY_END: u32 = 0xff57;
pub const IBUS_KEY_KP_END: u32 = 0xff9c;
pub const IBUS_KEY_PAGE_UP: u32 = 0xff55;
pub const IBUS_KEY_KP_PAGE_UP: u32 = 0xff9a;
pub const IBUS_KEY_PAGE_DOWN: u32 = 0xff56;
pub const IBUS_KEY_KP_PAGE_DOWN: u32 = 0xff9b;
pub const IBUS_KEY_KP_DECIMAL: u32 = 0xffae;
pub const IBUS_KEY_KP_SEPARATOR: u32 = 0xffac;
pub const IBUS_KEY_KP_0: u32 = 0xffb0;
pub const IBUS_KEY_KP_9: u32 = 0xffb9;
pub const IBUS_KEY_KP_ADD: u32 = 0xffab;
pub const IBUS_KEY_KP_SUBTRACT: u32 = 0xffad;
pub const IBUS_KEY_KP_MULTIPLY: u32 = 0xffaa;
pub const IBUS_KEY_KP_DIVIDE: u32 = 0xffaf;
pub const IBUS_KEY_KP_EQUAL: u32 = 0xffbd;

#[repr(C)]
#[derive(Default, Clone, Copy, Debug)]
pub struct GdkRectangle {
    pub x: c_int,
    pub y: c_int,
    pub width: c_int,
    pub height: c_int,
}

#[repr(C)]
#[derive(Default, Clone, Copy, Debug)]
pub struct PangoRectangle {
    pub x: c_int,
    pub y: c_int,
    pub width: c_int,
    pub height: c_int,
}

#[repr(C)]
pub struct GList {
    pub data: *mut c_void,
    pub next: *mut GList,
    pub prev: *mut GList,
}

pub type GSourceFunc = unsafe extern "C" fn(*mut c_void) -> c_int;
pub type GClosureNotify = unsafe extern "C" fn(*mut c_void, *mut c_void);

unsafe fn load_lib(name: &str) -> Result<*mut c_void, String> {
    let cname = CString::new(name).map_err(|_| format!("invalid lib name: {name}"))?;
    let handle = dlopen(cname.as_ptr(), RTLD_NOW | RTLD_GLOBAL);
    if handle.is_null() {
        Err(format!("dlopen failed for {name}"))
    } else {
        Ok(handle)
    }
}

unsafe fn load_sym<T>(handle: *mut c_void, sym: &str) -> Result<T, String> {
    let csym = CString::new(sym).map_err(|_| format!("invalid symbol name: {sym}"))?;
    let ptr = dlsym(handle, csym.as_ptr());
    if ptr.is_null() {
        Err(format!("dlsym failed for {sym}"))
    } else {
        Ok(std::mem::transmute_copy(&ptr))
    }
}

pub struct IBusApi {
    // GLib
    pub g_main_loop_new: unsafe extern "C" fn(*mut c_void, c_int) -> *mut c_void,
    pub g_main_loop_run: unsafe extern "C" fn(*mut c_void),
    pub g_main_loop_quit: unsafe extern "C" fn(*mut c_void),
    pub g_main_loop_is_running: unsafe extern "C" fn(*mut c_void) -> c_int,
    pub g_idle_add: unsafe extern "C" fn(GSourceFunc, *mut c_void) -> u32,
    pub g_timeout_add: unsafe extern "C" fn(u32, GSourceFunc, *mut c_void) -> u32,
    pub g_timeout_add_seconds: unsafe extern "C" fn(u32, GSourceFunc, *mut c_void) -> u32,
    pub g_source_remove: unsafe extern "C" fn(u32) -> c_int,
    pub g_free: unsafe extern "C" fn(*mut c_void),
    pub g_list_free: unsafe extern "C" fn(*mut GList),

    // GObject
    pub g_signal_connect_data: unsafe extern "C" fn(
        *mut c_void,
        *const c_char,
        *const c_void,
        *mut c_void,
        Option<GClosureNotify>,
        u32,
    ) -> usize,
    pub g_object_ref: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    pub g_object_ref_sink: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    pub g_object_unref: unsafe extern "C" fn(*mut c_void),

    // IBus
    pub ibus_init: unsafe extern "C" fn(),
    pub ibus_bus_new: unsafe extern "C" fn() -> *mut c_void,
    pub ibus_bus_is_connected: unsafe extern "C" fn(*mut c_void) -> c_int,
    pub ibus_bus_get_connection: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    pub ibus_bus_request_name: unsafe extern "C" fn(*mut c_void, *const c_char, u32) -> u32,
    pub ibus_bus_register_component: unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_int,
    pub ibus_factory_new: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    pub ibus_engine_new:
        unsafe extern "C" fn(*const c_char, *const c_char, *mut c_void) -> *mut c_void,
    pub ibus_engine_commit_text: unsafe extern "C" fn(*mut c_void, *mut c_void),
    pub ibus_engine_update_preedit_text_with_mode:
        unsafe extern "C" fn(*mut c_void, *mut c_void, u32, c_int, c_int),
    pub ibus_engine_hide_preedit_text: unsafe extern "C" fn(*mut c_void),
    pub ibus_engine_update_auxiliary_text: unsafe extern "C" fn(*mut c_void, *mut c_void, c_int),
    pub ibus_engine_hide_auxiliary_text: unsafe extern "C" fn(*mut c_void),
    pub ibus_engine_update_lookup_table: unsafe extern "C" fn(*mut c_void, *mut c_void, c_int),
    pub ibus_engine_hide_lookup_table: unsafe extern "C" fn(*mut c_void),
    pub ibus_engine_register_properties: unsafe extern "C" fn(*mut c_void, *mut c_void),
    pub ibus_engine_update_property: unsafe extern "C" fn(*mut c_void, *mut c_void),
    pub ibus_engine_get_surrounding_text:
        unsafe extern "C" fn(*mut c_void, *mut *mut c_void, *mut u32, *mut u32),
    pub ibus_text_new_from_string: unsafe extern "C" fn(*const c_char) -> *mut c_void,
    pub ibus_text_get_text: unsafe extern "C" fn(*mut c_void) -> *const c_char,
    pub ibus_text_set_attributes: unsafe extern "C" fn(*mut c_void, *mut c_void),
    pub ibus_attr_list_new: unsafe extern "C" fn() -> *mut c_void,
    pub ibus_attr_list_append: unsafe extern "C" fn(*mut c_void, *mut c_void),
    pub ibus_attr_underline_new: unsafe extern "C" fn(c_int, u32, u32) -> *mut c_void,
    pub ibus_attr_foreground_new: unsafe extern "C" fn(u32, u32, u32) -> *mut c_void,
    pub ibus_attr_background_new: unsafe extern "C" fn(u32, u32, u32) -> *mut c_void,
    pub ibus_prop_list_new: unsafe extern "C" fn() -> *mut c_void,
    pub ibus_prop_list_append: unsafe extern "C" fn(*mut c_void, *mut c_void),
    pub ibus_property_new: unsafe extern "C" fn(
        *const c_char,
        c_int,
        *mut c_void,
        *const c_char,
        *mut c_void,
        c_int,
        c_int,
        c_int,
        *mut c_void,
    ) -> *mut c_void,
    pub ibus_property_set_label: unsafe extern "C" fn(*mut c_void, *mut c_void),
    pub ibus_property_set_symbol: unsafe extern "C" fn(*mut c_void, *mut c_void),
    pub ibus_property_set_state: unsafe extern "C" fn(*mut c_void, c_int),
    pub ibus_lookup_table_new: unsafe extern "C" fn(u32, u32, c_int, c_int) -> *mut c_void,
    pub ibus_lookup_table_set_orientation: unsafe extern "C" fn(*mut c_void, c_int),
    pub ibus_lookup_table_append_label: unsafe extern "C" fn(*mut c_void, *mut c_void),
    pub ibus_lookup_table_append_candidate: unsafe extern "C" fn(*mut c_void, *mut c_void),
    pub ibus_lookup_table_set_cursor_pos: unsafe extern "C" fn(*mut c_void, u32),
    pub ibus_component_new: unsafe extern "C" fn(
        *const c_char,
        *const c_char,
        *const c_char,
        *const c_char,
        *const c_char,
        *const c_char,
        *const c_char,
        *const c_char,
    ) -> *mut c_void,
    pub ibus_component_add_engine: unsafe extern "C" fn(*mut c_void, *mut c_void),
    pub ibus_engine_desc_new: unsafe extern "C" fn(
        *const c_char,
        *const c_char,
        *const c_char,
        *const c_char,
        *const c_char,
        *const c_char,
        *const c_char,
        *const c_char,
    ) -> *mut c_void,
}

impl IBusApi {
    pub fn load() -> Result<Self, String> {
        unsafe {
            let glib = load_lib("libglib-2.0.so.0")?;
            let gobj = load_lib("libgobject-2.0.so.0")?;
            let ibus = load_lib("libibus-1.0.so.5")?;

            Ok(Self {
                g_main_loop_new: load_sym(glib, "g_main_loop_new")?,
                g_main_loop_run: load_sym(glib, "g_main_loop_run")?,
                g_main_loop_quit: load_sym(glib, "g_main_loop_quit")?,
                g_main_loop_is_running: load_sym(glib, "g_main_loop_is_running")?,
                g_idle_add: load_sym(glib, "g_idle_add")?,
                g_timeout_add: load_sym(glib, "g_timeout_add")?,
                g_timeout_add_seconds: load_sym(glib, "g_timeout_add_seconds")?,
                g_source_remove: load_sym(glib, "g_source_remove")?,
                g_free: load_sym(glib, "g_free")?,
                g_list_free: load_sym(glib, "g_list_free")?,

                g_signal_connect_data: load_sym(gobj, "g_signal_connect_data")?,
                g_object_ref: load_sym(gobj, "g_object_ref")?,
                g_object_ref_sink: load_sym(gobj, "g_object_ref_sink")?,
                g_object_unref: load_sym(gobj, "g_object_unref")?,

                ibus_init: load_sym(ibus, "ibus_init")?,
                ibus_bus_new: load_sym(ibus, "ibus_bus_new")?,
                ibus_bus_is_connected: load_sym(ibus, "ibus_bus_is_connected")?,
                ibus_bus_get_connection: load_sym(ibus, "ibus_bus_get_connection")?,
                ibus_bus_request_name: load_sym(ibus, "ibus_bus_request_name")?,
                ibus_bus_register_component: load_sym(ibus, "ibus_bus_register_component")?,
                ibus_factory_new: load_sym(ibus, "ibus_factory_new")?,
                ibus_engine_new: load_sym(ibus, "ibus_engine_new")?,
                ibus_engine_commit_text: load_sym(ibus, "ibus_engine_commit_text")?,
                ibus_engine_update_preedit_text_with_mode: load_sym(
                    ibus,
                    "ibus_engine_update_preedit_text_with_mode",
                )?,
                ibus_engine_hide_preedit_text: load_sym(ibus, "ibus_engine_hide_preedit_text")?,
                ibus_engine_update_auxiliary_text: load_sym(
                    ibus,
                    "ibus_engine_update_auxiliary_text",
                )?,
                ibus_engine_hide_auxiliary_text: load_sym(
                    ibus,
                    "ibus_engine_hide_auxiliary_text",
                )?,
                ibus_engine_update_lookup_table: load_sym(
                    ibus,
                    "ibus_engine_update_lookup_table",
                )?,
                ibus_engine_hide_lookup_table: load_sym(ibus, "ibus_engine_hide_lookup_table")?,
                ibus_engine_register_properties: load_sym(
                    ibus,
                    "ibus_engine_register_properties",
                )?,
                ibus_engine_update_property: load_sym(ibus, "ibus_engine_update_property")?,
                ibus_engine_get_surrounding_text: load_sym(
                    ibus,
                    "ibus_engine_get_surrounding_text",
                )?,
                ibus_text_new_from_string: load_sym(ibus, "ibus_text_new_from_string")?,
                ibus_text_get_text: load_sym(ibus, "ibus_text_get_text")?,
                ibus_text_set_attributes: load_sym(ibus, "ibus_text_set_attributes")?,
                ibus_attr_list_new: load_sym(ibus, "ibus_attr_list_new")?,
                ibus_attr_list_append: load_sym(ibus, "ibus_attr_list_append")?,
                ibus_attr_underline_new: load_sym(ibus, "ibus_attr_underline_new")?,
                ibus_attr_foreground_new: load_sym(ibus, "ibus_attr_foreground_new")?,
                ibus_attr_background_new: load_sym(ibus, "ibus_attr_background_new")?,
                ibus_prop_list_new: load_sym(ibus, "ibus_prop_list_new")?,
                ibus_prop_list_append: load_sym(ibus, "ibus_prop_list_append")?,
                ibus_property_new: load_sym(ibus, "ibus_property_new")?,
                ibus_property_set_label: load_sym(ibus, "ibus_property_set_label")?,
                ibus_property_set_symbol: load_sym(ibus, "ibus_property_set_symbol")?,
                ibus_property_set_state: load_sym(ibus, "ibus_property_set_state")?,
                ibus_lookup_table_new: load_sym(ibus, "ibus_lookup_table_new")?,
                ibus_lookup_table_set_orientation: load_sym(
                    ibus,
                    "ibus_lookup_table_set_orientation",
                )?,
                ibus_lookup_table_append_label: load_sym(ibus, "ibus_lookup_table_append_label")?,
                ibus_lookup_table_append_candidate: load_sym(
                    ibus,
                    "ibus_lookup_table_append_candidate",
                )?,
                ibus_lookup_table_set_cursor_pos: load_sym(
                    ibus,
                    "ibus_lookup_table_set_cursor_pos",
                )?,
                ibus_component_new: load_sym(ibus, "ibus_component_new")?,
                ibus_component_add_engine: load_sym(ibus, "ibus_component_add_engine")?,
                ibus_engine_desc_new: load_sym(ibus, "ibus_engine_desc_new")?,
            })
        }
    }
}

pub struct GtkApi {
    // Pango
    pub pango_layout_get_text: unsafe extern "C" fn(*mut c_void) -> *const c_char,
    pub pango_layout_index_to_pos: unsafe extern "C" fn(*mut c_void, c_int, *mut PangoRectangle),

    // GDK3
    pub gdk_screen_get_default: unsafe extern "C" fn() -> *mut c_void,
    pub gdk_screen_get_rgba_visual: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    pub gdk_display_get_default: unsafe extern "C" fn() -> *mut c_void,
    pub gdk_display_get_monitor_at_point:
        unsafe extern "C" fn(*mut c_void, c_int, c_int) -> *mut c_void,
    pub gdk_display_get_primary_monitor: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    pub gdk_display_get_monitor: unsafe extern "C" fn(*mut c_void, c_int) -> *mut c_void,
    pub gdk_monitor_get_geometry: unsafe extern "C" fn(*mut c_void, *mut GdkRectangle),
    pub gdk_event_get_button: unsafe extern "C" fn(*const c_void, *mut u32) -> c_int,
    pub gdk_event_get_root_coords:
        unsafe extern "C" fn(*const c_void, *mut f64, *mut f64) -> c_int,
    pub gdk_atom_intern_static_string: unsafe extern "C" fn(*const c_char) -> *mut c_void,

    // GTK3
    pub gtk_init_check: unsafe extern "C" fn(*mut c_int, *mut *mut *mut c_char) -> c_int,
    pub gtk_main: unsafe extern "C" fn(),
    pub gtk_main_quit: unsafe extern "C" fn(),
    pub gtk_main_level: unsafe extern "C" fn() -> u32,
    pub gtk_window_new: unsafe extern "C" fn(c_int) -> *mut c_void,
    pub gtk_window_set_decorated: unsafe extern "C" fn(*mut c_void, c_int),
    pub gtk_window_set_accept_focus: unsafe extern "C" fn(*mut c_void, c_int),
    pub gtk_window_set_focus_on_map: unsafe extern "C" fn(*mut c_void, c_int),
    pub gtk_window_set_keep_above: unsafe extern "C" fn(*mut c_void, c_int),
    pub gtk_window_set_skip_taskbar_hint: unsafe extern "C" fn(*mut c_void, c_int),
    pub gtk_window_set_skip_pager_hint: unsafe extern "C" fn(*mut c_void, c_int),
    pub gtk_window_set_resizable: unsafe extern "C" fn(*mut c_void, c_int),
    pub gtk_window_get_position: unsafe extern "C" fn(*mut c_void, *mut c_int, *mut c_int),
    pub gtk_window_move: unsafe extern "C" fn(*mut c_void, c_int, c_int),
    pub gtk_window_resize: unsafe extern "C" fn(*mut c_void, c_int, c_int),
    pub gtk_widget_set_app_paintable: unsafe extern "C" fn(*mut c_void, c_int),
    pub gtk_widget_set_visual: unsafe extern "C" fn(*mut c_void, *mut c_void),
    pub gtk_widget_get_style_context: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    pub gtk_widget_set_can_focus: unsafe extern "C" fn(*mut c_void, c_int),
    pub gtk_widget_set_valign: unsafe extern "C" fn(*mut c_void, c_int),
    pub gtk_widget_set_halign: unsafe extern "C" fn(*mut c_void, c_int),
    pub gtk_widget_set_hexpand: unsafe extern "C" fn(*mut c_void, c_int),
    pub gtk_widget_set_vexpand: unsafe extern "C" fn(*mut c_void, c_int),
    pub gtk_widget_set_size_request: unsafe extern "C" fn(*mut c_void, c_int, c_int),
    pub gtk_widget_add_events: unsafe extern "C" fn(*mut c_void, c_int),
    pub gtk_widget_show: unsafe extern "C" fn(*mut c_void),
    pub gtk_widget_show_all: unsafe extern "C" fn(*mut c_void),
    pub gtk_widget_hide: unsafe extern "C" fn(*mut c_void),
    pub gtk_widget_destroy: unsafe extern "C" fn(*mut c_void),
    pub gtk_widget_get_visible: unsafe extern "C" fn(*mut c_void) -> c_int,
    pub gtk_widget_get_preferred_width:
        unsafe extern "C" fn(*mut c_void, *mut c_int, *mut c_int),
    pub gtk_widget_get_preferred_height_for_width:
        unsafe extern "C" fn(*mut c_void, c_int, *mut c_int, *mut c_int),
    pub gtk_widget_get_allocation: unsafe extern "C" fn(*mut c_void, *mut GdkRectangle),
    pub gtk_widget_queue_resize: unsafe extern "C" fn(*mut c_void),
    pub gtk_widget_set_tooltip_text: unsafe extern "C" fn(*mut c_void, *const c_char),
    pub gtk_container_add: unsafe extern "C" fn(*mut c_void, *mut c_void),
    pub gtk_container_get_children: unsafe extern "C" fn(*mut c_void) -> *mut GList,
    pub gtk_container_remove: unsafe extern "C" fn(*mut c_void, *mut c_void),
    pub gtk_box_new: unsafe extern "C" fn(c_int, c_int) -> *mut c_void,
    pub gtk_box_pack_start: unsafe extern "C" fn(*mut c_void, *mut c_void, c_int, c_int, u32),
    pub gtk_box_pack_end: unsafe extern "C" fn(*mut c_void, *mut c_void, c_int, c_int, u32),
    pub gtk_orientable_set_orientation: unsafe extern "C" fn(*mut c_void, c_int),
    pub gtk_overlay_new: unsafe extern "C" fn() -> *mut c_void,
    pub gtk_overlay_add_overlay: unsafe extern "C" fn(*mut c_void, *mut c_void),
    pub gtk_overlay_set_overlay_pass_through: unsafe extern "C" fn(*mut c_void, *mut c_void, c_int),
    pub gtk_scrolled_window_new: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void,
    pub gtk_scrolled_window_set_policy: unsafe extern "C" fn(*mut c_void, c_int, c_int),
    pub gtk_scrolled_window_set_shadow_type: unsafe extern "C" fn(*mut c_void, c_int),
    pub gtk_scrolled_window_set_propagate_natural_height: unsafe extern "C" fn(*mut c_void, c_int),
    pub gtk_scrolled_window_set_propagate_natural_width: unsafe extern "C" fn(*mut c_void, c_int),
    pub gtk_scrolled_window_set_max_content_height: unsafe extern "C" fn(*mut c_void, c_int),
    pub gtk_scrolled_window_set_overlay_scrolling: unsafe extern "C" fn(*mut c_void, c_int),
    pub gtk_scrolled_window_get_vadjustment: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    pub gtk_adjustment_get_value: unsafe extern "C" fn(*mut c_void) -> f64,
    pub gtk_adjustment_set_value: unsafe extern "C" fn(*mut c_void, f64),
    pub gtk_adjustment_get_page_size: unsafe extern "C" fn(*mut c_void) -> f64,
    pub gtk_adjustment_get_upper: unsafe extern "C" fn(*mut c_void) -> f64,
    pub gtk_adjustment_get_lower: unsafe extern "C" fn(*mut c_void) -> f64,
    pub gtk_fixed_new: unsafe extern "C" fn() -> *mut c_void,
    pub gtk_fixed_put: unsafe extern "C" fn(*mut c_void, *mut c_void, c_int, c_int),
    pub gtk_fixed_move: unsafe extern "C" fn(*mut c_void, *mut c_void, c_int, c_int),
    pub gtk_label_new: unsafe extern "C" fn(*const c_char) -> *mut c_void,
    pub gtk_label_set_text: unsafe extern "C" fn(*mut c_void, *const c_char),
    pub gtk_label_set_markup: unsafe extern "C" fn(*mut c_void, *const c_char),
    pub gtk_label_set_xalign: unsafe extern "C" fn(*mut c_void, f32),
    pub gtk_label_set_line_wrap: unsafe extern "C" fn(*mut c_void, c_int),
    pub gtk_label_set_selectable: unsafe extern "C" fn(*mut c_void, c_int),
    pub gtk_label_get_layout: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    pub gtk_label_get_layout_offsets: unsafe extern "C" fn(*mut c_void, *mut c_int, *mut c_int),
    pub gtk_separator_new: unsafe extern "C" fn(c_int) -> *mut c_void,
    pub gtk_event_box_new: unsafe extern "C" fn() -> *mut c_void,
    pub gtk_event_box_set_visible_window: unsafe extern "C" fn(*mut c_void, c_int),
    pub gtk_button_new_with_label: unsafe extern "C" fn(*const c_char) -> *mut c_void,
    pub gtk_button_set_focus_on_click: unsafe extern "C" fn(*mut c_void, c_int),
    pub gtk_button_set_relief: unsafe extern "C" fn(*mut c_void, c_int),
    pub gtk_css_provider_new: unsafe extern "C" fn() -> *mut c_void,
    pub gtk_css_provider_load_from_data:
        unsafe extern "C" fn(*mut c_void, *const c_char, isize, *mut *mut c_void) -> c_int,
    pub gtk_style_context_add_class: unsafe extern "C" fn(*mut c_void, *const c_char),
    pub gtk_style_context_remove_class: unsafe extern "C" fn(*mut c_void, *const c_char),
    pub gtk_style_context_add_provider_for_screen:
        unsafe extern "C" fn(*mut c_void, *mut c_void, u32),
    pub gtk_style_context_remove_provider_for_screen:
        unsafe extern "C" fn(*mut c_void, *mut c_void),
    pub gtk_clipboard_get: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    pub gtk_clipboard_set_text: unsafe extern "C" fn(*mut c_void, *const c_char, c_int),
    pub gtk_clipboard_store: unsafe extern "C" fn(*mut c_void),
    pub gtk_clipboard_wait_for_text: unsafe extern "C" fn(*mut c_void) -> *mut c_char,
}

impl GtkApi {
    pub fn try_load_and_init() -> Option<Self> {
        unsafe {
            let pango = load_lib("libpango-1.0.so.0").ok()?;
            let gdk = load_lib("libgdk-3.so.0").ok()?;
            let gtk = load_lib("libgtk-3.so.0").ok()?;

            let gtk_init_check: unsafe extern "C" fn(*mut c_int, *mut *mut *mut c_char) -> c_int =
                load_sym(gtk, "gtk_init_check").ok()?;
            if gtk_init_check(std::ptr::null_mut(), std::ptr::null_mut()) == 0 {
                return None;
            }

            Some(Self {
                pango_layout_get_text: load_sym(pango, "pango_layout_get_text").ok()?,
                pango_layout_index_to_pos: load_sym(pango, "pango_layout_index_to_pos").ok()?,

                gdk_screen_get_default: load_sym(gdk, "gdk_screen_get_default").ok()?,
                gdk_screen_get_rgba_visual: load_sym(gdk, "gdk_screen_get_rgba_visual").ok()?,
                gdk_display_get_default: load_sym(gdk, "gdk_display_get_default").ok()?,
                gdk_display_get_monitor_at_point: load_sym(
                    gdk,
                    "gdk_display_get_monitor_at_point",
                )
                .ok()?,
                gdk_display_get_primary_monitor: load_sym(
                    gdk,
                    "gdk_display_get_primary_monitor",
                )
                .ok()?,
                gdk_display_get_monitor: load_sym(gdk, "gdk_display_get_monitor").ok()?,
                gdk_monitor_get_geometry: load_sym(gdk, "gdk_monitor_get_geometry").ok()?,
                gdk_event_get_button: load_sym(gdk, "gdk_event_get_button").ok()?,
                gdk_event_get_root_coords: load_sym(gdk, "gdk_event_get_root_coords").ok()?,
                gdk_atom_intern_static_string: load_sym(
                    gdk,
                    "gdk_atom_intern_static_string",
                )
                .ok()?,

                gtk_init_check,
                gtk_main: load_sym(gtk, "gtk_main").ok()?,
                gtk_main_quit: load_sym(gtk, "gtk_main_quit").ok()?,
                gtk_main_level: load_sym(gtk, "gtk_main_level").ok()?,
                gtk_window_new: load_sym(gtk, "gtk_window_new").ok()?,
                gtk_window_set_decorated: load_sym(gtk, "gtk_window_set_decorated").ok()?,
                gtk_window_set_accept_focus: load_sym(gtk, "gtk_window_set_accept_focus").ok()?,
                gtk_window_set_focus_on_map: load_sym(gtk, "gtk_window_set_focus_on_map").ok()?,
                gtk_window_set_keep_above: load_sym(gtk, "gtk_window_set_keep_above").ok()?,
                gtk_window_set_skip_taskbar_hint: load_sym(
                    gtk,
                    "gtk_window_set_skip_taskbar_hint",
                )
                .ok()?,
                gtk_window_set_skip_pager_hint: load_sym(
                    gtk,
                    "gtk_window_set_skip_pager_hint",
                )
                .ok()?,
                gtk_window_set_resizable: load_sym(gtk, "gtk_window_set_resizable").ok()?,
                gtk_window_get_position: load_sym(gtk, "gtk_window_get_position").ok()?,
                gtk_window_move: load_sym(gtk, "gtk_window_move").ok()?,
                gtk_window_resize: load_sym(gtk, "gtk_window_resize").ok()?,
                gtk_widget_set_app_paintable: load_sym(gtk, "gtk_widget_set_app_paintable")
                    .ok()?,
                gtk_widget_set_visual: load_sym(gtk, "gtk_widget_set_visual").ok()?,
                gtk_widget_get_style_context: load_sym(gtk, "gtk_widget_get_style_context")
                    .ok()?,
                gtk_widget_set_can_focus: load_sym(gtk, "gtk_widget_set_can_focus").ok()?,
                gtk_widget_set_valign: load_sym(gtk, "gtk_widget_set_valign").ok()?,
                gtk_widget_set_halign: load_sym(gtk, "gtk_widget_set_halign").ok()?,
                gtk_widget_set_hexpand: load_sym(gtk, "gtk_widget_set_hexpand").ok()?,
                gtk_widget_set_vexpand: load_sym(gtk, "gtk_widget_set_vexpand").ok()?,
                gtk_widget_set_size_request: load_sym(gtk, "gtk_widget_set_size_request").ok()?,
                gtk_widget_add_events: load_sym(gtk, "gtk_widget_add_events").ok()?,
                gtk_widget_show: load_sym(gtk, "gtk_widget_show").ok()?,
                gtk_widget_show_all: load_sym(gtk, "gtk_widget_show_all").ok()?,
                gtk_widget_hide: load_sym(gtk, "gtk_widget_hide").ok()?,
                gtk_widget_destroy: load_sym(gtk, "gtk_widget_destroy").ok()?,
                gtk_widget_get_visible: load_sym(gtk, "gtk_widget_get_visible").ok()?,
                gtk_widget_get_preferred_width: load_sym(
                    gtk,
                    "gtk_widget_get_preferred_width",
                )
                .ok()?,
                gtk_widget_get_preferred_height_for_width: load_sym(
                    gtk,
                    "gtk_widget_get_preferred_height_for_width",
                )
                .ok()?,
                gtk_widget_get_allocation: load_sym(gtk, "gtk_widget_get_allocation").ok()?,
                gtk_widget_queue_resize: load_sym(gtk, "gtk_widget_queue_resize").ok()?,
                gtk_widget_set_tooltip_text: load_sym(gtk, "gtk_widget_set_tooltip_text").ok()?,
                gtk_container_add: load_sym(gtk, "gtk_container_add").ok()?,
                gtk_container_get_children: load_sym(gtk, "gtk_container_get_children").ok()?,
                gtk_container_remove: load_sym(gtk, "gtk_container_remove").ok()?,
                gtk_box_new: load_sym(gtk, "gtk_box_new").ok()?,
                gtk_box_pack_start: load_sym(gtk, "gtk_box_pack_start").ok()?,
                gtk_box_pack_end: load_sym(gtk, "gtk_box_pack_end").ok()?,
                gtk_orientable_set_orientation: load_sym(
                    gtk,
                    "gtk_orientable_set_orientation",
                )
                .ok()?,
                gtk_overlay_new: load_sym(gtk, "gtk_overlay_new").ok()?,
                gtk_overlay_add_overlay: load_sym(gtk, "gtk_overlay_add_overlay").ok()?,
                gtk_overlay_set_overlay_pass_through: load_sym(
                    gtk,
                    "gtk_overlay_set_overlay_pass_through",
                )
                .ok()?,
                gtk_scrolled_window_new: load_sym(gtk, "gtk_scrolled_window_new").ok()?,
                gtk_scrolled_window_set_policy: load_sym(gtk, "gtk_scrolled_window_set_policy")
                    .ok()?,
                gtk_scrolled_window_set_shadow_type: load_sym(
                    gtk,
                    "gtk_scrolled_window_set_shadow_type",
                )
                .ok()?,
                gtk_scrolled_window_set_propagate_natural_height: load_sym(
                    gtk,
                    "gtk_scrolled_window_set_propagate_natural_height",
                )
                .ok()?,
                gtk_scrolled_window_set_propagate_natural_width: load_sym(
                    gtk,
                    "gtk_scrolled_window_set_propagate_natural_width",
                )
                .ok()?,
                gtk_scrolled_window_set_max_content_height: load_sym(
                    gtk,
                    "gtk_scrolled_window_set_max_content_height",
                )
                .ok()?,
                gtk_scrolled_window_set_overlay_scrolling: load_sym(
                    gtk,
                    "gtk_scrolled_window_set_overlay_scrolling",
                )
                .ok()?,
                gtk_scrolled_window_get_vadjustment: load_sym(
                    gtk,
                    "gtk_scrolled_window_get_vadjustment",
                )
                .ok()?,
                gtk_adjustment_get_value: load_sym(gtk, "gtk_adjustment_get_value").ok()?,
                gtk_adjustment_set_value: load_sym(gtk, "gtk_adjustment_set_value").ok()?,
                gtk_adjustment_get_page_size: load_sym(gtk, "gtk_adjustment_get_page_size").ok()?,
                gtk_adjustment_get_upper: load_sym(gtk, "gtk_adjustment_get_upper").ok()?,
                gtk_adjustment_get_lower: load_sym(gtk, "gtk_adjustment_get_lower").ok()?,
                gtk_fixed_new: load_sym(gtk, "gtk_fixed_new").ok()?,
                gtk_fixed_put: load_sym(gtk, "gtk_fixed_put").ok()?,
                gtk_fixed_move: load_sym(gtk, "gtk_fixed_move").ok()?,
                gtk_label_new: load_sym(gtk, "gtk_label_new").ok()?,
                gtk_label_set_text: load_sym(gtk, "gtk_label_set_text").ok()?,
                gtk_label_set_markup: load_sym(gtk, "gtk_label_set_markup").ok()?,
                gtk_label_set_xalign: load_sym(gtk, "gtk_label_set_xalign").ok()?,
                gtk_label_set_line_wrap: load_sym(gtk, "gtk_label_set_line_wrap").ok()?,
                gtk_label_set_selectable: load_sym(gtk, "gtk_label_set_selectable").ok()?,
                gtk_label_get_layout: load_sym(gtk, "gtk_label_get_layout").ok()?,
                gtk_label_get_layout_offsets: load_sym(gtk, "gtk_label_get_layout_offsets")
                    .ok()?,
                gtk_separator_new: load_sym(gtk, "gtk_separator_new").ok()?,
                gtk_event_box_new: load_sym(gtk, "gtk_event_box_new").ok()?,
                gtk_event_box_set_visible_window: load_sym(
                    gtk,
                    "gtk_event_box_set_visible_window",
                )
                .ok()?,
                gtk_button_new_with_label: load_sym(gtk, "gtk_button_new_with_label").ok()?,
                gtk_button_set_focus_on_click: load_sym(gtk, "gtk_button_set_focus_on_click")
                    .ok()?,
                gtk_button_set_relief: load_sym(gtk, "gtk_button_set_relief").ok()?,
                gtk_css_provider_new: load_sym(gtk, "gtk_css_provider_new").ok()?,
                gtk_css_provider_load_from_data: load_sym(
                    gtk,
                    "gtk_css_provider_load_from_data",
                )
                .ok()?,
                gtk_style_context_add_class: load_sym(gtk, "gtk_style_context_add_class").ok()?,
                gtk_style_context_remove_class: load_sym(
                    gtk,
                    "gtk_style_context_remove_class",
                )
                .ok()?,
                gtk_style_context_add_provider_for_screen: load_sym(
                    gtk,
                    "gtk_style_context_add_provider_for_screen",
                )
                .ok()?,
                gtk_style_context_remove_provider_for_screen: load_sym(
                    gtk,
                    "gtk_style_context_remove_provider_for_screen",
                )
                .ok()?,
                gtk_clipboard_get: load_sym(gtk, "gtk_clipboard_get").ok()?,
                gtk_clipboard_set_text: load_sym(gtk, "gtk_clipboard_set_text").ok()?,
                gtk_clipboard_store: load_sym(gtk, "gtk_clipboard_store").ok()?,
                gtk_clipboard_wait_for_text: load_sym(gtk, "gtk_clipboard_wait_for_text").ok()?,
            })
        }
    }
}
