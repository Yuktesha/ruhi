pub use ruhi_session::session::*;

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn repo_data_dir() -> Option<String> {
        let candidates = [
            PathBuf::from("../ruhi_lexicon/data"),
            PathBuf::from("ruhi_lexicon/data"),
            PathBuf::from("../data"),
            PathBuf::from("data"),
        ];
        for c in candidates {
            if (c.join("lexicon_core.bin").exists() || c.join("lexicon_core.tsv").exists())
                && c.join("lexicon_english.tsv").exists()
            {
                return Some(c.to_string_lossy().to_string());
            }
        }
        None
    }

    #[test]
    fn test_android_config_reexport_backward_compat() {
        let raw_with_bom = "\u{feff}{\"chinese_keyboard_mode\":\"daikien\",\"initial_keyboard_mode\":\"english\",\"punctuation_commit_mode\":\"B\",\"korean_layout\":\"dubeolsik\"}";
        let clean = raw_with_bom.trim_start_matches('\u{feff}').trim();
        let cfg: AndroidConfig = serde_json::from_str(clean)
            .expect("Android JSON with optional UTF-8 BOM must deserialize via ruhi-session");
        assert_eq!(cfg.chinese_keyboard_mode, "daikien");
        assert_eq!(cfg.initial_keyboard_mode, "english");
        assert_eq!(cfg.punctuation_commit_mode, "B");
        assert_eq!(cfg.korean_layout, "dubeolsik");
        assert_eq!(cfg.backtick_inline_mode, "user_abbrev");
        assert!(cfg.enabled_keyboard_modes.is_empty());
        assert!(!cfg.mount_extensions);
    }

    #[test]
    fn test_android_session_two_mode_compat_and_snapshots() {
        let Some(data_dir) = repo_data_dir() else {
            return;
        };
        let tmp_dir = std::env::temp_dir().join(format!(
            "ruhi_android_jni_compat_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp_dir);
        std::fs::create_dir_all(&tmp_dir).unwrap();

        let mut cfg = AndroidConfig::default();
        cfg.user_data_dir = tmp_dir.to_string_lossy().to_string();
        let mut sess = AndroidEngineSession::new(&data_dir, cfg);

        let init: AndroidEngineSnapshot = sess.get_state();
        assert_eq!(init.keyboard_mode, "hsu");
        assert_eq!(init.mode_badge, "許");

        let en = sess.toggle_mode();
        assert_eq!(en.keyboard_mode, "english");
        assert_eq!(en.mode_badge, "歐");

        let back = sess.toggle_mode();
        assert_eq!(back.keyboard_mode, "hsu");
        assert_eq!(back.mode_badge, "許");

        let std_mode = sess.set_keyboard_mode("standard");
        assert_eq!(std_mode.keyboard_mode, "standard");
        assert_eq!(std_mode.mode_badge, "注");

        let en2 = sess.toggle_mode();
        assert_eq!(en2.keyboard_mode, "english");
        let back_std = sess.toggle_mode();
        assert_eq!(back_std.keyboard_mode, "standard");

        let _ = sess.set_surrounding_prefix("前一段無關文字\n\n我的太太吳玟蓉，");
        let _ = sess.set_surrounding_prefix("");

        drop(sess);
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}
