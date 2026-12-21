use crate::session::{RuhiSession, RuhiSessionConfig, RuhiSessionSnapshot};
use std::ffi::{c_char, c_void, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Mutex;

type SessionHandle = Mutex<RuhiSession>;

fn to_c_string_json<T: serde::Serialize>(val: &T) -> *mut c_char {
    match serde_json::to_string(val) {
        Ok(json) => CString::new(json)
            .map(|c| c.into_raw())
            .unwrap_or(std::ptr::null_mut()),
        Err(_) => std::ptr::null_mut(),
    }
}

fn to_c_string(snapshot: &RuhiSessionSnapshot) -> *mut c_char {
    to_c_string_json(snapshot)
}

fn c_str_to_rust<'a>(ptr: *const c_char) -> Option<&'a str> {
    if ptr.is_null() {
        return None;
    }
    unsafe { CStr::from_ptr(ptr) }.to_str().ok()
}

fn with_session<F>(handle: *mut c_void, f: F) -> *mut c_char
where
    F: FnOnce(&mut RuhiSession) -> RuhiSessionSnapshot,
{
    if handle.is_null() {
        return std::ptr::null_mut();
    }
    let ptr = handle as *const SessionHandle;
    let res = catch_unwind(AssertUnwindSafe(|| {
        let mutex = unsafe { &*ptr };
        let mut guard = match mutex.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        f(&mut guard)
    }));
    match res {
        Ok(snapshot) => to_c_string(&snapshot),
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "C" fn ruhi_session_create(
    data_dir: *const c_char,
    config_json: *const c_char,
) -> *mut c_void {
    let Some(dir_str) = c_str_to_rust(data_dir) else {
        return std::ptr::null_mut();
    };
    let cfg_str = c_str_to_rust(config_json).unwrap_or("{}");

    let res = catch_unwind(AssertUnwindSafe(|| {
        let session = RuhiSession::from_config_json(dir_str, cfg_str);
        let boxed: Box<SessionHandle> = Box::new(Mutex::new(session));
        if let Ok(mut guard) = boxed.lock() {
            guard.ensure_runtime_bindings();
        }
        Box::into_raw(boxed) as *mut c_void
    }));
    res.unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn ruhi_session_destroy(handle: *mut c_void) {
    if handle.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let ptr = handle as *mut SessionHandle;
        unsafe {
            drop(Box::from_raw(ptr));
        }
    }));
}

#[no_mangle]
pub extern "C" fn ruhi_session_apply_config(
    handle: *mut c_void,
    config_json: *const c_char,
) -> *mut c_char {
    let Some(cfg_str) = c_str_to_rust(config_json) else {
        return std::ptr::null_mut();
    };
    let clean = cfg_str.trim_start_matches('\u{feff}').trim();
    let cfg = serde_json::from_str::<RuhiSessionConfig>(clean).unwrap_or_default();
    with_session(handle, |sess| sess.apply_config(cfg))
}

#[no_mangle]
pub extern "C" fn ruhi_session_process_key_str(
    handle: *mut c_void,
    key_str: *const c_char,
) -> *mut c_char {
    let Some(key) = c_str_to_rust(key_str) else {
        return std::ptr::null_mut();
    };
    with_session(handle, |sess| sess.process_key_str(key))
}

#[no_mangle]
pub extern "C" fn ruhi_session_toggle_mode(handle: *mut c_void) -> *mut c_char {
    with_session(handle, |sess| sess.toggle_mode())
}

#[no_mangle]
pub extern "C" fn ruhi_session_cycle_mode(handle: *mut c_void, forward: i32) -> *mut c_char {
    with_session(handle, |sess| sess.cycle_mode(forward != 0))
}

#[no_mangle]
pub extern "C" fn ruhi_session_toggle_fullwidth(handle: *mut c_void) -> *mut c_char {
    with_session(handle, |sess| sess.toggle_fullwidth())
}

#[no_mangle]
pub extern "C" fn ruhi_session_select_candidate(
    handle: *mut c_void,
    index: i32,
) -> *mut c_char {
    if index < 0 {
        return std::ptr::null_mut();
    }
    with_session(handle, |sess| sess.select_candidate(index as usize))
}

#[no_mangle]
pub extern "C" fn ruhi_session_commit_all(handle: *mut c_void) -> *mut c_char {
    with_session(handle, |sess| sess.commit_all())
}

#[no_mangle]
pub extern "C" fn ruhi_session_reset(handle: *mut c_void) -> *mut c_char {
    with_session(handle, |sess| sess.reset())
}

#[no_mangle]
pub extern "C" fn ruhi_session_get_state(handle: *mut c_void) -> *mut c_char {
    with_session(handle, |sess| sess.get_state())
}

#[no_mangle]
pub extern "C" fn ruhi_session_set_keyboard_mode(
    handle: *mut c_void,
    mode_str: *const c_char,
) -> *mut c_char {
    let Some(mode) = c_str_to_rust(mode_str) else {
        return std::ptr::null_mut();
    };
    with_session(handle, |sess| sess.set_keyboard_mode(mode))
}

#[no_mangle]
pub extern "C" fn ruhi_session_insert_direct_text(
    handle: *mut c_void,
    text_str: *const c_char,
) -> *mut c_char {
    let Some(text) = c_str_to_rust(text_str) else {
        return std::ptr::null_mut();
    };
    with_session(handle, |sess| sess.insert_direct_text(text))
}

#[no_mangle]
pub extern "C" fn ruhi_session_set_cursor_pos(handle: *mut c_void, pos: i32) -> *mut c_char {
    let target_pos = pos.max(0) as usize;
    with_session(handle, |sess| sess.set_cursor_position(target_pos))
}

#[no_mangle]
pub extern "C" fn ruhi_session_paste_text(
    handle: *mut c_void,
    text_str: *const c_char,
) -> *mut c_char {
    let Some(text) = c_str_to_rust(text_str) else {
        return std::ptr::null_mut();
    };
    with_session(handle, |sess| sess.paste_text(text))
}

#[no_mangle]
pub extern "C" fn ruhi_session_set_surrounding_prefix(
    handle: *mut c_void,
    prefix_str: *const c_char,
) -> *mut c_char {
    let prefix = c_str_to_rust(prefix_str).unwrap_or("");
    with_session(handle, |sess| sess.set_surrounding_prefix(prefix))
}

#[no_mangle]
pub extern "C" fn ruhi_session_free_string(ptr: *mut c_char) {
    if ptr.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
        drop(CString::from_raw(ptr));
    }));
}

#[no_mangle]
pub extern "C" fn ruhi_desk_theme_json(is_dark: i32, desk_opacity: i32) -> *mut c_char {
    let res = catch_unwind(AssertUnwindSafe(|| {
        let opacity = desk_opacity.clamp(20, 100) as u32;
        let bundle = ruhi::desk_ui::DeskThemeBundle::build(is_dark != 0, opacity);
        to_c_string_json(&bundle)
    }));
    res.unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn ruhi_desk_auto_defaults_json(mon_w: i32, mon_h: i32) -> *mut c_char {
    let res = catch_unwind(AssertUnwindSafe(|| {
        let defaults = ruhi::desk_ui::compute_auto_desk_defaults(mon_w, mon_h);
        to_c_string_json(&defaults)
    }));
    res.unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn ruhi_desk_resolve_position_json(req_json: *const c_char) -> *mut c_char {
    let Some(raw) = c_str_to_rust(req_json) else {
        return std::ptr::null_mut();
    };
    let res = catch_unwind(AssertUnwindSafe(|| {
        let Ok(input) = serde_json::from_str::<ruhi::desk_ui::DeskPositionInput>(
            raw.trim_start_matches('\u{feff}'),
        ) else {
            return std::ptr::null_mut();
        };
        let pos = ruhi::desk_ui::resolve_desk_position(&input);
        to_c_string_json(&pos)
    }));
    res.unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn ruhi_desk_evaluate_drag_release_json(req_json: *const c_char) -> *mut c_char {
    let Some(raw) = c_str_to_rust(req_json) else {
        return std::ptr::null_mut();
    };
    let res = catch_unwind(AssertUnwindSafe(|| {
        let Ok(input) = serde_json::from_str::<ruhi::desk_ui::DeskDragReleaseInput>(
            raw.trim_start_matches('\u{feff}'),
        ) else {
            return std::ptr::null_mut();
        };
        let decision = ruhi::desk_ui::evaluate_desk_drag_release(&input);
        to_c_string_json(&decision)
    }));
    res.unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn ruhi_desk_build_view_model_json(req_json: *const c_char) -> *mut c_char {
    let Some(raw) = c_str_to_rust(req_json) else {
        return std::ptr::null_mut();
    };
    let res = catch_unwind(AssertUnwindSafe(|| {
        let Ok(input) = serde_json::from_str::<ruhi::desk_ui::DeskViewInput>(
            raw.trim_start_matches('\u{feff}'),
        ) else {
            return std::ptr::null_mut();
        };
        let vm = ruhi::desk_ui::build_desk_view_model(&input);
        to_c_string_json(&vm)
    }));
    res.unwrap_or(std::ptr::null_mut())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::tests::{lock_test_runtime, new_temp_user_dir, repo_data_dir};

    unsafe fn take_snapshot(ptr: *mut c_char) -> RuhiSessionSnapshot {
        assert!(!ptr.is_null(), "FFI returned null pointer");
        let json = CStr::from_ptr(ptr)
            .to_str()
            .expect("FFI must return valid UTF-8")
            .to_string();
        ruhi_session_free_string(ptr);
        serde_json::from_str::<RuhiSessionSnapshot>(&json)
            .expect("FFI JSON must deserialize into RuhiSessionSnapshot")
    }

    #[test]
    fn test_ffi_lifecycle_process_key_cycle_mode_and_free() {
        let _guard = lock_test_runtime();
        let Some(data_dir) = repo_data_dir() else {
            return;
        };
        let user_dir = new_temp_user_dir("ffi_smoke");

        let dir_c = CString::new(data_dir).unwrap();
        let cfg_json = serde_json::json!({
            "user_data_dir": user_dir.to_string_lossy(),
            "enabled_keyboard_modes": ["hsu", "cangjie", "english"],
            "initial_keyboard_mode": "hsu"
        })
        .to_string();
        let cfg_c = CString::new(cfg_json).unwrap();

        let handle = ruhi_session_create(dir_c.as_ptr(), cfg_c.as_ptr());
        assert!(!handle.is_null());

        unsafe {
            let state = take_snapshot(ruhi_session_get_state(handle));
            assert_eq!(state.keyboard_mode, "hsu");

            // 輸入許氏「輸入」(cxrxj)
            for k in ["c", "x", "r", "x", "j"] {
                let kc = CString::new(k).unwrap();
                let snap = take_snapshot(ruhi_session_process_key_str(handle, kc.as_ptr()));
                assert!(snap.has_buffer);
            }

            let cur = take_snapshot(ruhi_session_get_state(handle));
            assert_eq!(cur.composed, "輸入");

            // cycle_mode 切換至 cangjie，應保留已組「輸入」於輸入座
            let cyc1 = take_snapshot(ruhi_session_cycle_mode(handle, 1));
            assert_eq!(cyc1.action, "cycle_mode");
            assert_eq!(cyc1.keyboard_mode, "cangjie");
            assert_eq!(cyc1.composed, "輸入");

            // 逆向 cycle_mode 切回 hsu
            let cyc2 = take_snapshot(ruhi_session_cycle_mode(handle, 0));
            assert_eq!(cyc2.keyboard_mode, "hsu");

            // select_candidate 負數索引應安全回傳 NULL
            assert!(ruhi_session_select_candidate(handle, -1).is_null());

            let committed = take_snapshot(ruhi_session_commit_all(handle));
            assert_eq!(committed.committed_chunk, "輸入");
            assert!(!committed.has_buffer);
        }

        ruhi_session_destroy(handle);
        ruhi_session_destroy(std::ptr::null_mut());
        ruhi_session_free_string(std::ptr::null_mut());
        let _ = std::fs::remove_dir_all(&user_dir);
    }

    #[test]
    fn test_ffi_null_config_and_null_handle_safety() {
        let _guard = lock_test_runtime();
        let Some(data_dir) = repo_data_dir() else {
            return;
        };
        let user_dir = new_temp_user_dir("ffi_null_cfg");
        // 若直接傳 null config_json，僅測試讀取狀態與 reset 而不污染 repo_data_dir
        let dir_c = CString::new(data_dir).unwrap();
        let handle = ruhi_session_create(dir_c.as_ptr(), std::ptr::null());
        assert!(!handle.is_null());

        unsafe {
            let state = take_snapshot(ruhi_session_get_state(handle));
            assert_eq!(state.keyboard_mode, "hsu");
            let fw = take_snapshot(ruhi_session_toggle_fullwidth(handle));
            assert!(fw.fullwidth_mode);
            let rst = take_snapshot(ruhi_session_reset(handle));
            assert_eq!(rst.action, "reset");
        }

        assert!(ruhi_session_get_state(std::ptr::null_mut()).is_null());
        assert!(ruhi_session_create(std::ptr::null(), std::ptr::null()).is_null());

        ruhi_session_destroy(handle);
        let _ = std::fs::remove_dir_all(&user_dir);
    }

    #[test]
    fn test_ffi_desk_ui_helpers_roundtrip() {
        unsafe fn take_json_value(ptr: *mut c_char) -> serde_json::Value {
            assert!(!ptr.is_null(), "desk_ui FFI returned null");
            let s = CStr::from_ptr(ptr).to_str().unwrap().to_string();
            ruhi_session_free_string(ptr);
            serde_json::from_str(&s).unwrap()
        }

        unsafe {
            let dark_theme = take_json_value(ruhi_desk_theme_json(1, 85));
            assert_eq!(dark_theme["css"]["border"], "#A38552");
            assert_eq!(dark_theme["css"]["bg"], "rgba(18, 20, 26, 0.85)");

            let light_theme = take_json_value(ruhi_desk_theme_json(0, 80));
            assert_eq!(light_theme["css"]["border"], "#B0863E");

            let defs = take_json_value(ruhi_desk_auto_defaults_json(1920, 1080));
            assert_eq!(defs["font_size"], 26);
            assert_eq!(defs["candidate_font_size"], 19);
            assert_eq!(defs["max_composition_chars"], 22);

            let pos_req = CString::new(
                serde_json::json!({
                    "display_mode": "smart_auto",
                    "fixed_pos": {"x": 500, "y": 300},
                    "temp_drag_pos": null,
                    "has_valid_caret": true,
                    "caret": {"x": 300, "y": 200, "w": 2, "h": 24},
                    "caret_gap": 4,
                    "extra_grow_h": 0,
                    "monitor": {"x": 0, "y": 0, "w": 1920, "h": 1080},
                    "win_w": 400,
                    "win_h": 140,
                    "max_comp_chars": 15,
                    "font_size": 64
                })
                .to_string(),
            )
            .unwrap();
            let pos_res = take_json_value(ruhi_desk_resolve_position_json(pos_req.as_ptr()));
            assert_eq!(pos_res["x"], 300);
            assert_eq!(pos_res["y"], 228);

            let drag_req = CString::new(
                serde_json::json!({
                    "display_mode": "smart_auto",
                    "drag_behavior": "switch_to_fixed",
                    "fixed_pos": {"x": 100, "y": 100},
                    "temp_drag_pos": {"x": 620, "y": 410},
                    "moved": true
                })
                .to_string(),
            )
            .unwrap();
            let drag_res =
                take_json_value(ruhi_desk_evaluate_drag_release_json(drag_req.as_ptr()));
            assert_eq!(drag_res["display_mode"], "floating_fixed");
            assert_eq!(drag_res["save_action"]["x"], 620);
            assert_eq!(drag_res["save_action"]["y"], 410);
            assert_eq!(drag_res["save_action"]["switch_to_fixed"], true);

            assert!(ruhi_desk_resolve_position_json(std::ptr::null()).is_null());
            assert!(ruhi_desk_evaluate_drag_release_json(std::ptr::null()).is_null());

            let vm_req = CString::new(
                serde_json::json!({
                    "display_mode": "smart_auto",
                    "drag_behavior": "temp_nudge",
                    "mode_switch_key": "capslock_and_long_shift",
                    "use_floating_desk": true,
                    "is_mode_toggle": false,
                    "has_buffer": true,
                    "composed": "如喜",
                    "preedit": "",
                    "cursor_pos": 2,
                    "selection_start": -1,
                    "selection_end": -1,
                    "insert_mode": true,
                    "show_candidates": false,
                    "candidates": [],
                    "candidate_idx": 0,
                    "page_size": 9,
                    "quick_key_mode": "1234",
                    "status_message": "",
                    "mode_badge": "通",
                    "fullwidth_mode": false
                })
                .to_string(),
            )
            .unwrap();
            let vm_res = take_json_value(ruhi_desk_build_view_model_json(vm_req.as_ptr()));
            assert_eq!(vm_res["surface"], "full_desk");
            assert_eq!(vm_res["composition"]["text"], "如喜");
            assert_eq!(vm_res["status"]["badge_text"], "如喜 · 通");
            assert!(ruhi_desk_build_view_model_json(std::ptr::null()).is_null());
        }
    }

    #[test]
    fn test_ffi_set_surrounding_prefix_disambiguates_pronoun_261221() {
        let _guard = lock_test_runtime();
        let Some(data_dir) = repo_data_dir() else {
            return;
        };
        let user_dir = new_temp_user_dir("ffi_surrounding_ctx");
        let dir_c = CString::new(data_dir).unwrap();
        let cfg_json = serde_json::json!({
            "user_data_dir": user_dir.to_string_lossy(),
            "chinese_keyboard_mode": "standard",
            "initial_keyboard_mode": "standard",
            "enabled_keyboard_modes": ["standard", "english"]
        })
        .to_string();
        let cfg_c = CString::new(cfg_json).unwrap();

        unsafe {
            let handle = ruhi_session_create(dir_c.as_ptr(), cfg_c.as_ptr());
            assert!(!handle.is_null());

            let prefix_c = CString::new("我的太太吳玟蓉，").unwrap();
            let _ = take_snapshot(ruhi_session_set_surrounding_prefix(handle, prefix_c.as_ptr()));

            // 標準大千 `w8 ` = ㄊㄚ
            let mut last = take_snapshot(ruhi_session_get_state(handle));
            for k in ["w", "8", " "] {
                let kc = CString::new(k).unwrap();
                last = take_snapshot(ruhi_session_process_key_str(handle, kc.as_ptr()));
            }
            assert_eq!(
                last.composed, "她",
                "surrounding prefix 我的太太吳玟蓉， must disambiguate ㄊㄚ -> 她, got {:?}",
                last.composed
            );

            // 傳空字串可清除前文
            let empty_c = CString::new("").unwrap();
            let _ = take_snapshot(ruhi_session_set_surrounding_prefix(handle, empty_c.as_ptr()));

            ruhi_session_destroy(handle);
        }
        let _ = std::fs::remove_dir_all(&user_dir);
    }
}
