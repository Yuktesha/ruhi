use crate::session::{RuhiSession, RuhiSessionConfig, RuhiSessionSnapshot};
use std::ffi::{c_char, c_void, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Mutex;

type SessionHandle = Mutex<RuhiSession>;

fn to_c_string(snapshot: &RuhiSessionSnapshot) -> *mut c_char {
    match serde_json::to_string(snapshot) {
        Ok(json) => CString::new(json)
            .map(|c| c.into_raw())
            .unwrap_or(std::ptr::null_mut()),
        Err(_) => std::ptr::null_mut(),
    }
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
pub extern "C" fn ruhi_session_free_string(ptr: *mut c_char) {
    if ptr.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
        drop(CString::from_raw(ptr));
    }));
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
}
