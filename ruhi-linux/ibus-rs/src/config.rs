//! Path discovery, user config loading/defaults, dark-theme detection, and atomic config persistence.

use ruhi::desk_ui::{normalize_desk_drag_behavior, normalize_mode_switch_key, DeskPos};
use serde_json::{json, Map, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"))
}

pub fn xdg_config_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".config"))
}

pub fn xdg_data_dir() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".local").join("share"))
}

pub fn xdg_cache_dir() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".cache"))
}

fn env_non_empty_path(key: &str) -> Option<PathBuf> {
    std::env::var(key).ok().and_then(|raw| {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(PathBuf::from(trimmed))
        }
    })
}

pub fn config_file_path() -> PathBuf {
    if let Some(root) = env_non_empty_path("RUHI_ROOT_DIR") {
        let _ = fs::create_dir_all(&root);
        return root.join("config.json");
    }
    atg_lib::platform::app_config_file("ruhi", "config.json")
        .unwrap_or_else(|| xdg_config_dir().join("ruhi").join("config.json"))
}

pub fn resolve_data_dir() -> PathBuf {
    if let Some(p) = env_non_empty_path("RUHI_DATA_DIR") {
        if p.join("lexicon_core.tsv").is_file() {
            return p;
        }
    }

    let mut candidates = Vec::new();
    if let Some(root) = env_non_empty_path("RUHI_ROOT_DIR") {
        candidates.push(root.join("data"));
        if let Some(parent) = root.parent() {
            candidates.push(parent.join("data"));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("data"));
            if let Some(parent) = dir.parent() {
                candidates.push(parent.join("data"));
                if let Some(gp) = parent.parent() {
                    candidates.push(gp.join("data"));
                }
            }
        }
    }

    candidates.push(xdg_data_dir().join("ruhi").join("data"));
    candidates.push(PathBuf::from("/usr/share/ruhi/data"));
    if let Ok(exe) = std::env::current_exe() {
        for anc in exe.ancestors() {
            let cand = anc.join("ruhi_lexicon").join("data");
            if cand.join("lexicon_core.tsv").is_file() {
                candidates.push(cand);
                break;
            }
        }
    }
    let manifest_fallback = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .map(|p| p.join("ruhi_lexicon").join("data"));
    if let Some(mf) = manifest_fallback {
        candidates.push(mf);
    }

    for d in &candidates {
        if d.join("lexicon_core.tsv").is_file() {
            return d.clone();
        }
    }
    candidates.into_iter().next().unwrap_or_else(|| PathBuf::from("/usr/share/ruhi/data"))
}

pub fn resolve_user_data_dir() -> PathBuf {
    let dir = env_non_empty_path("RUHI_USER_DATA_DIR")
        .or_else(|| env_non_empty_path("RUHI_ROOT_DIR"))
        .unwrap_or_else(|| xdg_data_dir().join("ruhi"));
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn find_in_path(bin_name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let full = dir.join(bin_name);
        if full.is_file() {
            return Some(full);
        }
    }
    None
}

pub fn find_executable(candidates: &[PathBuf], fallback_name: &str) -> Option<PathBuf> {
    for p in candidates {
        if p.is_file() {
            return Some(p.clone());
        }
    }
    find_in_path(fallback_name)
}

pub fn find_reranker_executable() -> Option<PathBuf> {
    let mut cands = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            cands.push(dir.join("ruhi_reranker"));
        }
    }
    if let Some(root) = env_non_empty_path("RUHI_ROOT_DIR") {
        cands.push(root.join("ruhi_reranker"));
        if let Some(parent) = root.parent() {
            cands.push(parent.join("bin").join("linux-x86_64").join("ruhi_reranker"));
        }
    }
    let home = home_dir();
    cands.extend([
        home.join(".local").join("bin").join("ruhi_reranker"),
        PathBuf::from("/usr/local/bin/ruhi_reranker"),
        PathBuf::from("/usr/bin/ruhi_reranker"),
    ]);
    find_executable(&cands, "ruhi_reranker")
}

pub fn find_settings_executable() -> Option<PathBuf> {
    let mut cands = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            cands.push(dir.join("ruhi-settings"));
        }
    }
    if let Some(root) = env_non_empty_path("RUHI_ROOT_DIR") {
        cands.push(root.join("ruhi-settings"));
        if let Some(parent) = root.parent() {
            cands.push(parent.join("bin").join("linux-x86_64").join("ruhi-settings"));
        }
    }
    let home = home_dir();
    cands.extend([
        home.join(".local").join("bin").join("ruhi-settings"),
        PathBuf::from("/usr/local/bin/ruhi-settings"),
        PathBuf::from("/usr/bin/ruhi-settings"),
    ]);
    if let Ok(exe) = std::env::current_exe() {
        for anc in exe.ancestors() {
            let cand = anc
                .join("ruhi-settings")
                .join("target")
                .join("release")
                .join("ruhi-settings");
            if cand.is_file() {
                cands.push(cand);
                break;
            }
        }
    }
    find_executable(&cands, "ruhi-settings")
}

pub fn resolve_icon_path() -> String {
    let xdg_d = xdg_data_dir();
    let mut cands = vec![
        xdg_d.join("icons/hicolor/128x128/apps/ruhi.png"),
        PathBuf::from("/usr/share/icons/hicolor/128x128/apps/ruhi.png"),
        xdg_d.join("icons/hicolor/scalable/apps/ruhi.svg"),
        PathBuf::from("/usr/share/icons/hicolor/scalable/apps/ruhi.svg"),
    ];
    if let Ok(exe) = std::env::current_exe() {
        for anc in exe.ancestors() {
            let png = anc.join("assets").join("ruhi.png");
            if png.is_file() {
                cands.push(png);
                break;
            }
        }
    }
    for p in cands {
        if p.is_file() {
            return p.to_string_lossy().into_owned();
        }
    }
    "ruhi".to_string()
}

pub fn normalize_user_config_map(
    mut cfg: Map<String, Value>,
    data_dir: &Path,
    user_data_dir: &Path,
    reranker_bin: Option<&Path>,
) -> Map<String, Value> {
    let ud_empty = cfg
        .get("user_data_dir")
        .and_then(Value::as_str)
        .map(|s| s.trim().is_empty())
        .unwrap_or(true);
    if ud_empty {
        cfg.insert(
            "user_data_dir".to_string(),
            json!(user_data_dir.to_string_lossy()),
        );
    }

    let init_empty = cfg
        .get("initial_keyboard_mode")
        .and_then(Value::as_str)
        .map(|s| s.trim().is_empty())
        .unwrap_or(true);
    if init_empty {
        if let Some(km) = cfg
            .get("keyboard_mode")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            cfg.insert("initial_keyboard_mode".to_string(), json!(km));
        }
    }

    let modes_empty = cfg
        .get("enabled_keyboard_modes")
        .and_then(Value::as_array)
        .map(|a| a.is_empty())
        .unwrap_or(true);
    if modes_empty {
        cfg.insert(
            "enabled_keyboard_modes".to_string(),
            json!(["auto", "english", "hsu"]),
        );
    }

    if !cfg.contains_key("mount_extensions") {
        cfg.insert("mount_extensions".to_string(), json!(true));
    }

    let ms_norm = normalize_mode_switch_key(
        cfg.get("mode_switch_key")
            .and_then(Value::as_str)
            .unwrap_or(""),
    );
    cfg.insert("mode_switch_key".to_string(), json!(ms_norm));

    let drag_norm = normalize_desk_drag_behavior(
        cfg.get("desk_drag_behavior")
            .and_then(Value::as_str)
            .unwrap_or(""),
    );
    cfg.insert("desk_drag_behavior".to_string(), json!(drag_norm));

    let bs_empty = cfg
        .get("backspace_mode")
        .and_then(Value::as_str)
        .map(|s| s.trim().is_empty())
        .unwrap_or(true);
    if bs_empty {
        cfg.insert("backspace_mode".to_string(), json!("three_tier"));
    }

    let model_bin = data_dir.join("rlnm_zh_tw.bin");
    let rr_exe_empty = cfg
        .get("neural_reranker_exe_path")
        .and_then(Value::as_str)
        .map(|s| s.trim().is_empty())
        .unwrap_or(true);
    if rr_exe_empty {
        if let Some(rr) = reranker_bin {
            cfg.insert(
                "neural_reranker_exe_path".to_string(),
                json!(rr.to_string_lossy()),
            );
        }
    }

    let rr_model_empty = cfg
        .get("neural_reranker_model_path")
        .and_then(Value::as_str)
        .map(|s| s.trim().is_empty())
        .unwrap_or(true);
    if rr_model_empty && model_bin.is_file() {
        cfg.insert(
            "neural_reranker_model_path".to_string(),
            json!(model_bin.to_string_lossy()),
        );
    }

    if !cfg.contains_key("enable_neural_reranker") {
        cfg.insert(
            "enable_neural_reranker".to_string(),
            json!(reranker_bin.is_some() && model_bin.is_file()),
        );
    }

    cfg
}

pub fn load_user_config_map(
    cfg_path: &Path,
    data_dir: &Path,
    user_data_dir: &Path,
) -> Map<String, Value> {
    let mut cfg = Map::new();
    if cfg_path.is_file() {
        if let Ok(raw) = fs::read_to_string(cfg_path) {
            if let Ok(Value::Object(map)) =
                serde_json::from_str::<Value>(raw.trim_start_matches('\u{feff}'))
            {
                cfg = map;
            }
        }
    }
    let rr = find_reranker_executable();
    normalize_user_config_map(cfg, data_dir, user_data_dir, rr.as_deref())
}

pub fn detect_dark_theme(theme_pref: &str) -> bool {
    let pref = theme_pref.trim().to_ascii_lowercase();
    if pref == "dark" {
        return true;
    }
    if pref == "light" {
        return false;
    }
    atg_lib::platform::detect_system_dark_mode().unwrap_or(true)
}

pub fn parse_fixed_desk_pos(cfg: &Map<String, Value>) -> Option<DeskPos> {
    let rx = cfg.get("desk_x")?;
    let ry = cfg.get("desk_y")?;
    let x = rx.as_f64()?;
    let y = ry.as_f64()?;
    if !x.is_finite() || !y.is_finite() {
        return None;
    }
    Some(DeskPos {
        x: x.round() as i32,
        y: y.round() as i32,
    })
}

fn atomic_write_json(path: &Path, data: &Value) -> Result<(), String> {
    let payload = serde_json::to_string_pretty(data).map_err(|e| e.to_string())?;
    atg_lib::platform::atomic_write_text(path, &payload).map_err(|e| e.to_string())
}

pub fn save_desk_position_atomic(
    cfg_path: &Path,
    x: i32,
    y: i32,
    switch_to_fixed: bool,
) -> Result<Option<SystemTime>, String> {
    let mut map = if cfg_path.is_file() {
        fs::read_to_string(cfg_path)
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(s.trim_start_matches('\u{feff}')).ok())
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default()
    } else {
        Map::new()
    };
    map.insert("desk_x".to_string(), json!(x));
    map.insert("desk_y".to_string(), json!(y));
    if switch_to_fixed {
        map.insert("input_display_mode".to_string(), json!("floating_fixed"));
    }
    atomic_write_json(cfg_path, &Value::Object(map))?;

    if switch_to_fixed {
        if let Some(parent) = cfg_path.parent() {
            let settings_path = parent.join("settings_config.json");
            if settings_path.is_file() {
                if let Ok(raw) = fs::read_to_string(&settings_path) {
                    if let Ok(Value::Object(mut s_map)) =
                        serde_json::from_str::<Value>(raw.trim_start_matches('\u{feff}'))
                    {
                        let mut app = s_map
                            .get("appearance")
                            .and_then(Value::as_object)
                            .cloned()
                            .unwrap_or_default();
                        app.insert("input_display_mode".to_string(), json!("floating_fixed"));
                        s_map.insert("appearance".to_string(), Value::Object(app));
                        let _ = atomic_write_json(&settings_path, &Value::Object(s_map));
                    }
                }
            }
        }
    }

    Ok(fs::metadata(cfg_path).ok().and_then(|m| m.modified().ok()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_fixed_desk_pos_and_defaults() {
        let mut m = Map::new();
        assert_eq!(parse_fixed_desk_pos(&m), None);
        m.insert("desk_x".to_string(), json!(true));
        m.insert("desk_y".to_string(), json!(200));
        assert_eq!(parse_fixed_desk_pos(&m), None);
        m.insert("desk_x".to_string(), json!(410));
        m.insert("desk_y".to_string(), json!(620.4));
        assert_eq!(parse_fixed_desk_pos(&m), Some(DeskPos { x: 410, y: 620 }));

        let norm = normalize_user_config_map(
            Map::new(),
            Path::new("/tmp/data"),
            Path::new("/tmp/user"),
            None,
        );
        assert_eq!(
            norm.get("mode_switch_key").and_then(Value::as_str),
            Some("capslock_and_long_shift")
        );
        assert_eq!(
            norm.get("desk_drag_behavior").and_then(Value::as_str),
            Some("temp_nudge")
        );
        assert_eq!(
            norm.get("backspace_mode").and_then(Value::as_str),
            Some("three_tier")
        );
    }

    #[test]
    fn test_save_desk_position_atomic_roundtrip() {
        let tmp = std::env::temp_dir().join(format!("ruhi_ibus_cfg_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let cfg_path = tmp.join("config.json");
        let settings_path = tmp.join("settings_config.json");
        fs::write(&cfg_path, r#"{"input_display_mode":"smart_auto"}"#).unwrap();
        fs::write(
            &settings_path,
            r#"{"appearance":{"input_display_mode":"smart_auto","font_size":42}}"#,
        )
        .unwrap();

        let mtime = save_desk_position_atomic(&cfg_path, 640, 480, true).unwrap();
        assert!(mtime.is_some());

        let saved_cfg: Value = serde_json::from_str(&fs::read_to_string(&cfg_path).unwrap()).unwrap();
        assert_eq!(saved_cfg["desk_x"], 640);
        assert_eq!(saved_cfg["desk_y"], 480);
        assert_eq!(saved_cfg["input_display_mode"], "floating_fixed");

        let saved_st: Value =
            serde_json::from_str(&fs::read_to_string(&settings_path).unwrap()).unwrap();
        assert_eq!(saved_st["appearance"]["input_display_mode"], "floating_fixed");
        assert_eq!(saved_st["appearance"]["font_size"], 42);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_portable_env_isolation_ruhi_root_dir_and_data_dir() {
        use std::sync::Mutex;
        static ENV_LOCK: Mutex<()> = Mutex::new(());
        let _guard = ENV_LOCK.lock().unwrap();

        let prev_root = std::env::var_os("RUHI_ROOT_DIR");
        let prev_user = std::env::var_os("RUHI_USER_DATA_DIR");
        let prev_data = std::env::var_os("RUHI_DATA_DIR");

        let vault = std::env::temp_dir().join(format!("ruhi_ibus_portable_test_{}", std::process::id()));
        let profile = vault.join("profile");
        let data = vault.join("data");
        let _ = fs::remove_dir_all(&vault);
        fs::create_dir_all(&profile).unwrap();
        fs::create_dir_all(&data).unwrap();
        fs::write(data.join("lexicon_core.tsv"), "測試\tㄘㄜˋ ㄕˋ\t100\n").unwrap();

        // 1. Only RUHI_ROOT_DIR set -> config_file_path / resolve_user_data_dir isolated to profile,
        //    resolve_data_dir discovers sibling <vault>/data automatically.
        std::env::set_var("RUHI_ROOT_DIR", &profile);
        std::env::remove_var("RUHI_USER_DATA_DIR");
        std::env::remove_var("RUHI_DATA_DIR");
        assert_eq!(config_file_path(), profile.join("config.json"));
        assert_eq!(resolve_user_data_dir(), profile);
        assert_eq!(resolve_data_dir(), data);

        // 2. Explicit RUHI_DATA_DIR also respected first
        let alt_data = vault.join("alt_data");
        fs::create_dir_all(&alt_data).unwrap();
        fs::write(alt_data.join("lexicon_core.tsv"), "測試\tㄘㄜˋ ㄕˋ\t100\n").unwrap();
        std::env::set_var("RUHI_DATA_DIR", &alt_data);
        assert_eq!(resolve_data_dir(), alt_data);

        match prev_root {
            Some(v) => std::env::set_var("RUHI_ROOT_DIR", v),
            None => std::env::remove_var("RUHI_ROOT_DIR"),
        }
        match prev_user {
            Some(v) => std::env::set_var("RUHI_USER_DATA_DIR", v),
            None => std::env::remove_var("RUHI_USER_DATA_DIR"),
        }
        match prev_data {
            Some(v) => std::env::set_var("RUHI_DATA_DIR", v),
            None => std::env::remove_var("RUHI_DATA_DIR"),
        }
        let _ = fs::remove_dir_all(&vault);
    }
}
