/// RuhI (如喜) Input Method Framework - Pure Rust Core
/// src/lib.rs - C-ABI 跨平台導出介面

pub mod fsm;
pub mod mmap_io;
pub mod lexicon;
pub mod router;
pub mod templates;
pub mod symbols;
pub mod symbol_tree;
pub mod cangjie;
pub mod array30;
pub mod four_corner;
pub mod longkan;
pub mod japanese;
pub mod korean;
pub mod western;
pub mod pinyin;
pub mod reverse_coach;
pub mod engine;
pub mod extensions;
pub mod desk_ui;

pub use engine::{EngineResponse, RuhiEngine};
pub use reverse_coach::{
    CharBreakdown, KeyStepBreakdown, KeyboardGeometry, PhraseBreakdown, ReverseLookupProvider,
    UNIVERSAL_REVERSE_PROVIDERS,
};
pub use symbols::SymbolsManager;
pub use symbol_tree::{SymbolTabTarget, SymbolTreeStep};
pub use cangjie::CangjieEngine;
pub use array30::Array30Engine;
pub use four_corner::FourCornerEngine;
pub use longkan::LongkanEngine;
pub use japanese::JapaneseEngine;
pub use korean::KoreanEngine;
pub use western::WesternEngine;
pub use router::{
    AutoRouteDecision, FuzzyKeyParse, GoldAutoRoutedSystem, GoldCandInput, GoldDecodeCandidate,
    GoldLmConfig, GoldLmModelSummary, GoldSemanticAnalyst, GoldSlotInput, GoldTensorPackFile,
    UniversalArbitrationResult, UniversalTrack,
};

use std::ffi::{CStr, CString};
use std::os::raw::c_char;

#[no_mangle]
pub extern "C" fn ruhi_engine_create() -> *mut RuhiEngine {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        Box::into_raw(Box::new(RuhiEngine::new()))
    })).unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn ruhi_engine_create_with_dir(path_cstr: *const c_char) -> *mut RuhiEngine {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if path_cstr.is_null() {
            return std::ptr::null_mut();
        }
        let c_str = unsafe { CStr::from_ptr(path_cstr) };
        if let Ok(path_str) = c_str.to_str() {
            Box::into_raw(Box::new(RuhiEngine::new_with_data_dir(path_str)))
        } else {
            std::ptr::null_mut()
        }
    })).unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn ruhi_engine_destroy(engine: *mut RuhiEngine) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if !engine.is_null() {
            crate::extensions::clear_engine_runtime(engine as usize);
            crate::pinyin::clear_engine_state(engine as usize);
            unsafe {
                drop(Box::from_raw(engine));
            }
        }
    }));
}

#[no_mangle]
pub extern "C" fn ruhi_engine_load_tsv(engine: *mut RuhiEngine, path_cstr: *const c_char) -> i32 {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if engine.is_null() || path_cstr.is_null() {
            return -1;
        }
        let engine_ref = unsafe { &mut *engine };
        let c_str = unsafe { CStr::from_ptr(path_cstr) };
        if let Ok(path_str) = c_str.to_str() {
            match engine_ref.lexicon.load_tsv(path_str, "moe") {
                Ok(count) => count as i32,
                Err(_) => -2,
            }
        } else {
            -3
        }
    })).unwrap_or(-99)
}

#[no_mangle]
pub extern "C" fn ruhi_engine_load_symbols_tsv(engine: *mut RuhiEngine, path_cstr: *const c_char) -> i32 {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if engine.is_null() || path_cstr.is_null() {
            return -1;
        }
        let engine_ref = unsafe { &mut *engine };
        let c_str = unsafe { CStr::from_ptr(path_cstr) };
        if let Ok(path_str) = c_str.to_str() {
            match engine_ref.symbols.load_tsv(path_str) {
                Ok(count) => count as i32,
                Err(_) => -2,
            }
        } else {
            -3
        }
    })).unwrap_or(-99)
}

#[no_mangle]
pub extern "C" fn ruhi_engine_load_transitions_tsv(engine: *mut RuhiEngine, path_cstr: *const c_char) -> i32 {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if engine.is_null() || path_cstr.is_null() {
            return -1;
        }
        let engine_ref = unsafe { &mut *engine };
        let c_str = unsafe { CStr::from_ptr(path_cstr) };
        if let Ok(path_str) = c_str.to_str() {
            match engine_ref.transitions.load_tsv(path_str) {
                Ok(count) => count as i32,
                Err(_) => -2,
            }
        } else {
            -3
        }
    })).unwrap_or(-99)
}

#[no_mangle]
pub extern "C" fn ruhi_engine_load_cangjie_tsv(engine: *mut RuhiEngine, path_cstr: *const c_char) -> i32 {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if engine.is_null() || path_cstr.is_null() {
            return -1;
        }
        let engine_ref = unsafe { &mut *engine };
        let c_str = unsafe { CStr::from_ptr(path_cstr) };
        if let Ok(path_str) = c_str.to_str() {
            let p = std::path::Path::new(path_str);
            match engine_ref.cangjie.table.load_tsv(p) {
                Ok(count) => count as i32,
                Err(_) => -2,
            }
        } else {
            -3
        }
    })).unwrap_or(-99)
}

#[no_mangle]
pub extern "C" fn ruhi_engine_load_array30_tsv(engine: *mut RuhiEngine, path_cstr: *const c_char) -> i32 {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if engine.is_null() || path_cstr.is_null() {
            return -1;
        }
        let engine_ref = unsafe { &mut *engine };
        let c_str = unsafe { CStr::from_ptr(path_cstr) };
        if let Ok(path_str) = c_str.to_str() {
            let p = std::path::Path::new(path_str);
            match engine_ref.array30.table.load_tsv(p) {
                Ok(count) => count as i32,
                Err(_) => -2,
            }
        } else {
            -3
        }
    })).unwrap_or(-99)
}

#[no_mangle]
pub extern "C" fn ruhi_engine_load_four_corner_tsv(engine: *mut RuhiEngine, path_cstr: *const c_char) -> i32 {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if engine.is_null() || path_cstr.is_null() {
            return -1;
        }
        let engine_ref = unsafe { &mut *engine };
        let c_str = unsafe { CStr::from_ptr(path_cstr) };
        if let Ok(path_str) = c_str.to_str() {
            let p = std::path::Path::new(path_str);
            match engine_ref.four_corner.load_tsv(p) {
                Ok(count) => count as i32,
                Err(_) => -2,
            }
        } else {
            -3
        }
    })).unwrap_or(-99)
}

#[no_mangle]
pub extern "C" fn ruhi_engine_load_longkan_tsv(engine: *mut RuhiEngine, path_cstr: *const c_char) -> i32 {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if engine.is_null() || path_cstr.is_null() {
            return -1;
        }
        let engine_ref = unsafe { &mut *engine };
        let c_str = unsafe { CStr::from_ptr(path_cstr) };
        if let Ok(path_str) = c_str.to_str() {
            let p = std::path::Path::new(path_str);
            match engine_ref.longkan.table.load_tsv(p) {
                Ok(count) => count as i32,
                Err(_) => -2,
            }
        } else {
            -3
        }
    })).unwrap_or(-99)
}

#[no_mangle]
pub extern "C" fn ruhi_engine_set_keyboard_mode(engine: *mut RuhiEngine, mode_cstr: *const c_char) -> i32 {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if engine.is_null() || mode_cstr.is_null() {
            return -1;
        }
        let engine_ref = unsafe { &mut *engine };
        let c_str = unsafe { CStr::from_ptr(mode_cstr) };
        if let Ok(mode_str) = c_str.to_str() {
            engine_ref.set_keyboard_mode(mode_str);
            0
        } else {
            -2
        }
    })).unwrap_or(-99)
}

#[no_mangle]
pub extern "C" fn ruhi_engine_process_key(engine: *mut RuhiEngine, key_code: c_char) -> *mut c_char {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if engine.is_null() {
            return std::ptr::null_mut();
        }
        let engine_ref = unsafe { &mut *engine };
        let ch = key_code as u8 as char;
        let resp = engine_ref.process_key(ch);

        if let Ok(json_str) = serde_json::to_string(&resp) {
            if let Ok(c_string) = CString::new(json_str) {
                return c_string.into_raw();
            }
        }
        std::ptr::null_mut()
    })).unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn ruhi_engine_process_key_str(engine: *mut RuhiEngine, key_cstr: *const c_char) -> *mut c_char {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if engine.is_null() || key_cstr.is_null() {
            return std::ptr::null_mut();
        }
        let engine_ref = unsafe { &mut *engine };
        let c_str = unsafe { CStr::from_ptr(key_cstr) };
        if let Ok(key_str) = c_str.to_str() {
            let resp = engine_ref.process_key_str(key_str);
            if let Ok(json_str) = serde_json::to_string(&resp) {
                if let Ok(c_string) = CString::new(json_str) {
                    return c_string.into_raw();
                }
            }
        }
        std::ptr::null_mut()
    })).unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn ruhi_engine_reset(engine: *mut RuhiEngine) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if !engine.is_null() {
            let engine_ref = unsafe { &mut *engine };
            engine_ref.reset_buffer();
        }
    }));
}

#[no_mangle]
pub extern "C" fn ruhi_free_string(ptr: *mut c_char) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if !ptr.is_null() {
            unsafe {
                drop(CString::from_raw(ptr));
            }
        }
    }));
}

#[no_mangle]
pub extern "C" fn ruhi_engine_enable_gold_lm_builtin(engine: *mut RuhiEngine) -> i32 {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if engine.is_null() {
            return -1;
        }
        let engine_ref = unsafe { &mut *engine };
        engine_ref.enable_gold_lm_builtin();
        0
    }))
    .unwrap_or(-99)
}

#[no_mangle]
pub extern "C" fn ruhi_engine_mount_gold_lm_tsv(
    engine: *mut RuhiEngine,
    path_cstr: *const c_char,
) -> i32 {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if engine.is_null() || path_cstr.is_null() {
            return -1;
        }
        let engine_ref = unsafe { &mut *engine };
        let c_str = unsafe { CStr::from_ptr(path_cstr) };
        let Ok(path_str) = c_str.to_str() else {
            return -3;
        };
        match engine_ref.mount_gold_lm_tsv_file(std::path::Path::new(path_str)) {
            Ok(summary) => (summary.unigrams + summary.bigrams + summary.trigrams) as i32,
            Err(_) => -2,
        }
    }))
    .unwrap_or(-99)
}

#[no_mangle]
pub extern "C" fn ruhi_engine_mount_gold_lm_tsv_str(
    engine: *mut RuhiEngine,
    id_cstr: *const c_char,
    tsv_cstr: *const c_char,
) -> i32 {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if engine.is_null() || id_cstr.is_null() || tsv_cstr.is_null() {
            return -1;
        }
        let engine_ref = unsafe { &mut *engine };
        let Ok(id_str) = unsafe { CStr::from_ptr(id_cstr) }.to_str() else {
            return -3;
        };
        let Ok(tsv_str) = unsafe { CStr::from_ptr(tsv_cstr) }.to_str() else {
            return -3;
        };
        match engine_ref.mount_gold_lm_tsv_str(id_str, tsv_str) {
            Ok(summary) => (summary.unigrams + summary.bigrams + summary.trigrams) as i32,
            Err(_) => -2,
        }
    }))
    .unwrap_or(-99)
}

#[no_mangle]
pub extern "C" fn ruhi_engine_set_gold_lm_weight(
    engine: *mut RuhiEngine,
    id_cstr: *const c_char,
    weight: f64,
) -> i32 {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if engine.is_null() || id_cstr.is_null() {
            return -1;
        }
        let engine_ref = unsafe { &mut *engine };
        let Ok(id_str) = unsafe { CStr::from_ptr(id_cstr) }.to_str() else {
            return -3;
        };
        if engine_ref.set_gold_lm_weight(id_str, weight) {
            0
        } else {
            -2
        }
    }))
    .unwrap_or(-99)
}

#[no_mangle]
pub extern "C" fn ruhi_engine_unmount_gold_lm(
    engine: *mut RuhiEngine,
    id_cstr: *const c_char,
) -> i32 {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if engine.is_null() || id_cstr.is_null() {
            return -1;
        }
        let engine_ref = unsafe { &mut *engine };
        let Ok(id_str) = unsafe { CStr::from_ptr(id_cstr) }.to_str() else {
            return -3;
        };
        if engine_ref.unmount_gold_lm(id_str) {
            1
        } else {
            0
        }
    }))
    .unwrap_or(-99)
}

#[no_mangle]
pub extern "C" fn ruhi_engine_list_gold_lms_json(engine: *mut RuhiEngine) -> *mut c_char {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if engine.is_null() {
            return std::ptr::null_mut();
        }
        let engine_ref = unsafe { &*engine };
        let list = engine_ref.list_gold_lms();
        if let Ok(json_str) = serde_json::to_string(&list) {
            if let Ok(c_string) = CString::new(json_str) {
                return c_string.into_raw();
            }
        }
        std::ptr::null_mut()
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn ruhi_engine_gold_decode_lattice_json(
    engine: *mut RuhiEngine,
    slots_json_cstr: *const c_char,
    beam_width: i32,
) -> *mut c_char {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if engine.is_null() || slots_json_cstr.is_null() {
            return std::ptr::null_mut();
        }
        let engine_ref = unsafe { &*engine };
        let Ok(slots_json) = unsafe { CStr::from_ptr(slots_json_cstr) }.to_str() else {
            return std::ptr::null_mut();
        };
        let Ok(slots) = serde_json::from_str::<Vec<GoldSlotInput>>(slots_json) else {
            return std::ptr::null_mut();
        };
        let bw = if beam_width > 0 {
            Some(beam_width as usize)
        } else {
            None
        };
        let decoded = engine_ref.gold_decode_lattice(&slots, bw);
        if let Ok(json_str) = serde_json::to_string(&decoded) {
            if let Ok(c_string) = CString::new(json_str) {
                return c_string.into_raw();
            }
        }
        std::ptr::null_mut()
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn ruhi_engine_gold_rerank_candidates_json(
    engine: *mut RuhiEngine,
    prev2_cstr: *const c_char,
    prev1_cstr: *const c_char,
    cands_json_cstr: *const c_char,
) -> *mut c_char {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if engine.is_null() || cands_json_cstr.is_null() {
            return std::ptr::null_mut();
        }
        let engine_ref = unsafe { &*engine };
        let prev2 = if prev2_cstr.is_null() {
            "<bos>"
        } else {
            unsafe { CStr::from_ptr(prev2_cstr) }
                .to_str()
                .unwrap_or("<bos>")
        };
        let prev1 = if prev1_cstr.is_null() {
            "<bos>"
        } else {
            unsafe { CStr::from_ptr(prev1_cstr) }
                .to_str()
                .unwrap_or("<bos>")
        };
        let Ok(cands_json) = unsafe { CStr::from_ptr(cands_json_cstr) }.to_str() else {
            return std::ptr::null_mut();
        };
        let Ok(cands) = serde_json::from_str::<Vec<GoldCandInput>>(cands_json) else {
            return std::ptr::null_mut();
        };
        let ranked = engine_ref.gold_rerank_candidates(prev2, prev1, &cands);
        if let Ok(json_str) = serde_json::to_string(&ranked) {
            if let Ok(c_string) = CString::new(json_str) {
                return c_string.into_raw();
            }
        }
        std::ptr::null_mut()
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn ruhi_engine_arbitrate_universal_json(
    engine: *mut RuhiEngine,
    raw_cstr: *const c_char,
) -> *mut c_char {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if engine.is_null() || raw_cstr.is_null() {
            return std::ptr::null_mut();
        }
        let engine_ref = unsafe { &mut *engine };
        let Ok(raw_str) = unsafe { CStr::from_ptr(raw_cstr) }.to_str() else {
            return std::ptr::null_mut();
        };
        let res = engine_ref.arbitrate_universal_keystream(raw_str);
        if let Ok(json_str) = serde_json::to_string(&res) {
            if let Ok(c_string) = CString::new(json_str) {
                return c_string.into_raw();
            }
        }
        std::ptr::null_mut()
    }))
    .unwrap_or(std::ptr::null_mut())
}

