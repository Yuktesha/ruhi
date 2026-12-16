//! Keysym translation and Shift tap / long-press evaluation matching IBus behavior.

use crate::sys_ffi::*;
use ruhi::desk_ui::normalize_mode_switch_key;

pub const LONG_SHIFT_HOLD_SEC: f64 = 0.35;

pub fn evaluate_shift_release(mode_switch_key: &str, held_sec: f64, tainted: bool) -> bool {
    if tainted {
        return false;
    }
    match normalize_mode_switch_key(mode_switch_key) {
        "shift" => true,
        "capslock_and_long_shift" => held_sec >= LONG_SHIFT_HOLD_SEC,
        _ => false,
    }
}

fn kp_digit(keyval: u32) -> Option<&'static str> {
    match keyval {
        0xffb0 => Some("0"),
        0xffb1 => Some("1"),
        0xffb2 => Some("2"),
        0xffb3 => Some("3"),
        0xffb4 => Some("4"),
        0xffb5 => Some("5"),
        0xffb6 => Some("6"),
        0xffb7 => Some("7"),
        0xffb8 => Some("8"),
        0xffb9 => Some("9"),
        _ => None,
    }
}

fn kp_op(keyval: u32) -> Option<&'static str> {
    match keyval {
        IBUS_KEY_KP_ADD => Some("KP_Add"),
        IBUS_KEY_KP_SUBTRACT => Some("KP_Subtract"),
        IBUS_KEY_KP_MULTIPLY => Some("KP_Multiply"),
        IBUS_KEY_KP_DIVIDE => Some("KP_Divide"),
        IBUS_KEY_KP_EQUAL => Some("KP_Equal"),
        _ => None,
    }
}

fn is_ctrl_punct_char(ch: char) -> bool {
    matches!(
        ch,
        ',' | '.' | '\'' | ';' | ':' | '`' | '~' | '/' | '?' | '!' | '[' | ']' | '\\' | '-' | '=' | '"' | '<' | '>'
    )
}

pub fn map_key_to_ruhi(
    keyval: u32,
    has_ctrl: bool,
    has_shift: bool,
    has_buffer: bool,
    fullwidth_mode: bool,
    keyboard_mode: &str,
) -> Option<String> {
    let kb_low = keyboard_mode.trim().to_ascii_lowercase();
    let is_en_mode = matches!(
        kb_low.as_str(),
        "english" | "en" | "latin" | "western" | "euro" | "sanskrit"
    );
    let is_four_corner = matches!(kb_low.as_str(), "four_corner" | "4corner" | "fc");

    if has_ctrl {
        if has_buffer {
            match keyval {
                IBUS_KEY_BACKSPACE if !has_shift => return Some("Ctrl+BackSpace".to_string()),
                IBUS_KEY_DELETE | IBUS_KEY_KP_DELETE if !has_shift => {
                    return Some("Ctrl+Delete".to_string())
                }
                IBUS_KEY_RETURN | IBUS_KEY_KP_ENTER if !has_shift => {
                    return Some("Ctrl+Return".to_string())
                }
                IBUS_KEY_UP | IBUS_KEY_KP_UP => {
                    return Some(if has_shift { "Ctrl+Shift+Up" } else { "Ctrl+Up" }.to_string())
                }
                IBUS_KEY_DOWN | IBUS_KEY_KP_DOWN => {
                    return Some(
                        if has_shift { "Ctrl+Shift+Down" } else { "Ctrl+Down" }.to_string(),
                    )
                }
                IBUS_KEY_LEFT | IBUS_KEY_KP_LEFT => {
                    return Some(
                        if has_shift { "Ctrl+Shift+Left" } else { "Ctrl+Left" }.to_string(),
                    )
                }
                IBUS_KEY_RIGHT | IBUS_KEY_KP_RIGHT => {
                    return Some(
                        if has_shift { "Ctrl+Shift+Right" } else { "Ctrl+Right" }.to_string(),
                    )
                }
                IBUS_KEY_HOME | IBUS_KEY_KP_HOME => {
                    return Some(
                        if has_shift { "Ctrl+Shift+Home" } else { "Ctrl+Home" }.to_string(),
                    )
                }
                IBUS_KEY_END | IBUS_KEY_KP_END => {
                    return Some(if has_shift { "Ctrl+Shift+End" } else { "Ctrl+End" }.to_string())
                }
                0x61 | 0x41 if !has_shift => return Some("Ctrl+A".to_string()),
                0x6c | 0x4c if !has_shift => return Some("Ctrl+L".to_string()),
                0x7a | 0x5a => {
                    return Some(if has_shift { "Ctrl+Shift+Z" } else { "Ctrl+Z" }.to_string())
                }
                0x79 | 0x59 | 0x72 | 0x52 if !has_shift => return Some("Ctrl+Y".to_string()),
                _ => {}
            }
        }
        if has_buffer && !is_en_mode && (0x21..=0x7e).contains(&keyval) {
            if let Some(ch) = char::from_u32(keyval) {
                if is_ctrl_punct_char(ch) {
                    return Some(if has_shift {
                        format!("Ctrl+Shift+{ch}")
                    } else {
                        format!("Ctrl+{ch}")
                    });
                }
            }
        }
        return None;
    }

    match keyval {
        IBUS_KEY_RETURN | IBUS_KEY_KP_ENTER => {
            if !has_buffer {
                None
            } else {
                Some(if has_shift { "Shift+Return" } else { "Return" }.to_string())
            }
        }
        IBUS_KEY_BACKSPACE => {
            if !has_buffer {
                None
            } else {
                Some(if has_shift { "Shift+BackSpace" } else { "BackSpace" }.to_string())
            }
        }
        IBUS_KEY_DELETE | IBUS_KEY_KP_DELETE => {
            if has_buffer { Some("Delete".to_string()) } else { None }
        }
        IBUS_KEY_INSERT | IBUS_KEY_KP_INSERT => {
            if has_buffer && !has_shift {
                Some("Insert".to_string())
            } else {
                None
            }
        }
        IBUS_KEY_ESCAPE => {
            if has_buffer { Some("Escape".to_string()) } else { None }
        }
        IBUS_KEY_TAB => {
            if !has_buffer {
                None
            } else {
                Some(if has_shift { "Shift+Tab" } else { "Tab" }.to_string())
            }
        }
        IBUS_KEY_ISO_LEFT_TAB => {
            if has_buffer { Some("Shift+Tab".to_string()) } else { None }
        }
        IBUS_KEY_SPACE | IBUS_KEY_KP_SPACE => {
            if !has_buffer && !fullwidth_mode {
                None
            } else {
                Some("Space".to_string())
            }
        }
        IBUS_KEY_UP | IBUS_KEY_KP_UP => {
            if has_buffer { Some("Up".to_string()) } else { None }
        }
        IBUS_KEY_DOWN | IBUS_KEY_KP_DOWN => {
            if !has_buffer {
                None
            } else {
                Some(if has_shift { "Shift+Down" } else { "Down" }.to_string())
            }
        }
        IBUS_KEY_LEFT | IBUS_KEY_KP_LEFT => {
            if !has_buffer {
                None
            } else {
                Some(if has_shift { "Shift+Left" } else { "Left" }.to_string())
            }
        }
        IBUS_KEY_RIGHT | IBUS_KEY_KP_RIGHT => {
            if !has_buffer {
                None
            } else {
                Some(if has_shift { "Shift+Right" } else { "Right" }.to_string())
            }
        }
        IBUS_KEY_HOME | IBUS_KEY_KP_HOME => {
            if !has_buffer {
                None
            } else {
                Some(if has_shift { "Shift+Home" } else { "Home" }.to_string())
            }
        }
        IBUS_KEY_END | IBUS_KEY_KP_END => {
            if !has_buffer {
                None
            } else {
                Some(if has_shift { "Shift+End" } else { "End" }.to_string())
            }
        }
        IBUS_KEY_PAGE_UP | IBUS_KEY_KP_PAGE_UP => {
            if has_buffer { Some("PageUp".to_string()) } else { None }
        }
        IBUS_KEY_PAGE_DOWN | IBUS_KEY_KP_PAGE_DOWN => {
            if has_buffer { Some("PageDown".to_string()) } else { None }
        }
        IBUS_KEY_KP_DECIMAL | IBUS_KEY_KP_SEPARATOR => {
            if has_buffer || is_four_corner {
                Some("KP_Decimal".to_string())
            } else {
                None
            }
        }
        _ => {
            if let Some(d) = kp_digit(keyval) {
                if has_buffer || fullwidth_mode || is_four_corner {
                    return Some(d.to_string());
                }
                return None;
            }
            if let Some(op) = kp_op(keyval) {
                if has_buffer || is_four_corner {
                    return Some(op.to_string());
                }
                return None;
            }
            if (0x21..=0x7e).contains(&keyval) {
                if let Some(ch) = char::from_u32(keyval) {
                    return Some(ch.to_string());
                }
            }
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_shift_release_evaluator() {
        assert!(!evaluate_shift_release("capslock", 0.50, false));
        assert!(evaluate_shift_release("shift", 0.05, false));
        assert!(!evaluate_shift_release("shift", 0.05, true));
        assert!(!evaluate_shift_release("capslock_and_long_shift", 0.15, false));
        assert!(evaluate_shift_release("capslock_and_long_shift", 0.36, false));
        assert!(!evaluate_shift_release("capslock_and_long_shift", 0.50, true));
    }

    #[test]
    fn test_map_key_to_ruhi_parity() {
        assert_eq!(map_key_to_ruhi(IBUS_KEY_RETURN, false, false, false, false, "auto"), None);
        assert_eq!(
            map_key_to_ruhi(IBUS_KEY_RETURN, false, true, true, false, "auto"),
            Some("Shift+Return".to_string())
        );
        assert_eq!(
            map_key_to_ruhi(0x6c, true, false, true, false, "auto"),
            Some("Ctrl+L".to_string())
        );
        assert_eq!(
            map_key_to_ruhi(0x2c, true, false, true, false, "hsu"),
            Some("Ctrl+,".to_string())
        );
        assert_eq!(
            map_key_to_ruhi(0x2c, true, false, true, false, "english"),
            None
        );
        assert_eq!(
            map_key_to_ruhi(0xffb5, false, false, false, false, "four_corner"),
            Some("5".to_string())
        );
        assert_eq!(
            map_key_to_ruhi(0xffb5, false, false, false, false, "hsu"),
            None
        );
    }
}
