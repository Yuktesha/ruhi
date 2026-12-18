//! 如喜（RuhI）真・跨平台隨身可攜保管庫與主機復原日誌管理模組 (`portable_vault`)
//!
//! 零 Python 依賴，純 Rust 實作隨身碟 / 雲端漫遊目錄 (`RuhI_Portable/`) 之初始化、
//! 跨平台個人記憶大腦 (`profile/`) 原子匯出與 SHA-256 驗證匯入、完整性巡檢，
//! 以及 Mount / Active / Unmount 宿主機復原日誌 (`HostRestoreJournal`)。

use crate::glm_manager::{inspect_local_glm_status, load_expected_manifest, sha256_file};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// 隨身保管庫 Manifest 檔名（位於 Vault 根目錄）
pub const PORTABLE_MANIFEST_FILENAME: &str = "ruhi_portable.json";
/// 現行 Vault Manifest 架構版本
pub const PORTABLE_SCHEMA_VERSION: u32 = 1;

/// 屬於設定根目錄 (`config_root`) 的檔案清單
pub const PORTABLE_CONFIG_FILES: &[&str] = &["config.json", "settings_config.json"];

/// 屬於使用者資料目錄 (`user_data_dir`) 的跨平台個人記憶檔案清單
pub const PORTABLE_USER_DATA_FILES: &[&str] = &[
    "user_dict.tsv",
    "user_cache_lm.tsv",
    "variant_prefs.json",
    "user_western_prefs.json",
    "user_sem_profile.rsem",
    "symbols_user.tsv",
    "templates_user.tsv",
    "transitions_user.tsv",
    "deleted_dict.tsv",
];

/// 所有隨身 `profile/` 應追蹤同步之規範檔案清單
pub const PORTABLE_PROFILE_FILES: &[&str] = &[
    "config.json",
    "settings_config.json",
    "user_dict.tsv",
    "user_cache_lm.tsv",
    "variant_prefs.json",
    "user_western_prefs.json",
    "user_sem_profile.rsem",
    "symbols_user.tsv",
    "templates_user.tsv",
    "transitions_user.tsv",
    "deleted_dict.tsv",
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PortableProfileFileRecord {
    pub file_name: String,
    pub bytes: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PortableVaultManifest {
    pub schema_version: u32,
    pub vault_name: String,
    pub created_at: String,
    pub updated_at: String,
    pub last_synced_os: String,
    #[serde(default)]
    pub profile_files: Vec<PortableProfileFileRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HostRestoreJournal {
    pub session_id: String,
    pub host_os: String,
    pub started_at: String,
    pub vault_root: String,
    #[serde(default)]
    pub prev_ibus_engine: String,
    #[serde(default)]
    pub host_had_ibus_ruhi: bool,
    #[serde(default)]
    pub host_had_reranker: bool,
    #[serde(default)]
    pub reranker_socket: String,
    #[serde(default)]
    pub registry_backup_dir: String,
    #[serde(default)]
    pub portable_pids: Vec<u32>,
    #[serde(default)]
    pub clean_unmounted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PortableSyncReport {
    pub vault_root: String,
    pub copied_files: Vec<String>,
    pub skipped_missing: Vec<String>,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PortableVaultStatus {
    pub vault_root: String,
    pub manifest_present: bool,
    pub profile_ok: bool,
    pub profile_file_count: usize,
    pub corrupted_files: Vec<String>,
    pub missing_manifest_files: Vec<String>,
    pub lexicon_present: bool,
    pub glm_ready: bool,
    pub glm_installed_count: usize,
    pub glm_total_count: usize,
    pub platforms_available: Vec<String>,
    pub uncleaned_journal_present: bool,
}

fn current_os_tag() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "android") {
        "android"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    }
}

fn now_iso8601() -> String {
    Utc::now().to_rfc3339()
}

fn atomic_write_bytes(dest: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("建立目錄失敗 ({}): {e}", parent.display()))?;
    }
    let tmp_name = format!(
        ".{}.tmp.{}",
        dest.file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("ruhi_tmp"),
        std::process::id()
    );
    let tmp_path = dest.with_file_name(tmp_name);
    fs::write(&tmp_path, bytes)
        .map_err(|e| format!("寫入暫存檔失敗 ({}): {e}", tmp_path.display()))?;
    fs::rename(&tmp_path, dest).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        format!(
            "原子化取代檔案失敗 ({} -> {}): {e}",
            tmp_path.display(),
            dest.display()
        )
    })
}

fn atomic_copy_file(src: &Path, dest: &Path) -> Result<u64, String> {
    let data = fs::read(src)
        .map_err(|e| format!("讀取來源檔案失敗 ({}): {e}", src.display()))?;
    let len = data.len() as u64;
    atomic_write_bytes(dest, &data)?;
    Ok(len)
}

fn save_manifest(vault_root: &Path, manifest: &PortableVaultManifest) -> Result<(), String> {
    let json_bytes = serde_json::to_vec_pretty(manifest)
        .map_err(|e| format!("序列化 Vault Manifest 失敗: {e}"))?;
    atomic_write_bytes(&vault_root.join(PORTABLE_MANIFEST_FILENAME), &json_bytes)
}

fn load_manifest(vault_root: &Path) -> Result<PortableVaultManifest, String> {
    let path = vault_root.join(PORTABLE_MANIFEST_FILENAME);
    let raw = fs::read_to_string(&path)
        .map_err(|e| format!("讀取 {} 失敗 ({}): {e}", PORTABLE_MANIFEST_FILENAME, path.display()))?;
    serde_json::from_str::<PortableVaultManifest>(raw.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("解析 {} 失敗 ({}): {e}", PORTABLE_MANIFEST_FILENAME, path.display()))
}

fn scan_profile_records(profile_dir: &Path) -> Result<Vec<PortableProfileFileRecord>, String> {
    let mut records = Vec::new();
    for name in PORTABLE_PROFILE_FILES {
        let p = profile_dir.join(name);
        if p.is_file() {
            let bytes = fs::metadata(&p)
                .map_err(|e| format!("讀取檔案大小失敗 ({}): {e}", p.display()))?
                .len();
            let sha256 = sha256_file(&p)?;
            records.push(PortableProfileFileRecord {
                file_name: (*name).to_string(),
                bytes,
                sha256,
            });
        }
    }
    Ok(records)
}

/// 初始化隨身可攜保管庫目錄拓撲 (`profile/`、`data/`、`bin/...`、`ruhi_portable.json`)
pub fn init_portable_vault(vault_root: &Path) -> Result<PortableVaultManifest, String> {
    let profile_dir = vault_root.join("profile");
    let data_dir = vault_root.join("data");
    let bin_linux = vault_root.join("bin").join("linux-x86_64");
    let bin_win = vault_root.join("bin").join("windows-x64");
    let bin_android = vault_root.join("bin").join("android");

    for dir in [&profile_dir, &data_dir, &bin_linux, &bin_win, &bin_android] {
        fs::create_dir_all(dir)
            .map_err(|e| format!("建立隨身保管庫子目錄失敗 ({}): {e}", dir.display()))?;
    }

    let now = now_iso8601();
    let records = scan_profile_records(&profile_dir)?;
    let vault_name = vault_root
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("RuhI_Portable")
        .to_string();

    let manifest = if let Ok(mut existing) = load_manifest(vault_root) {
        existing.schema_version = PORTABLE_SCHEMA_VERSION;
        existing.updated_at = now;
        existing.last_synced_os = current_os_tag().to_string();
        existing.profile_files = records;
        existing
    } else {
        PortableVaultManifest {
            schema_version: PORTABLE_SCHEMA_VERSION,
            vault_name,
            created_at: now.clone(),
            updated_at: now,
            last_synced_os: current_os_tag().to_string(),
            profile_files: records,
        }
    };
    save_manifest(vault_root, &manifest)?;
    Ok(manifest)
}

/// 將宿主機個人記憶大腦與設定原子匯出至隨身保管庫 `profile/` 並更新 SHA-256 清單
pub fn export_profile_to_vault(
    config_root: &Path,
    user_data_dir: &Path,
    vault_root: &Path,
) -> Result<PortableSyncReport, String> {
    let mut manifest = init_portable_vault(vault_root)?;
    let profile_dir = vault_root.join("profile");

    let mut copied_files = Vec::new();
    let mut skipped_missing = Vec::new();
    let mut total_bytes = 0u64;

    for &name in PORTABLE_CONFIG_FILES {
        let src = config_root.join(name);
        if src.is_file() {
            let copied = atomic_copy_file(&src, &profile_dir.join(name))?;
            total_bytes = total_bytes.saturating_add(copied);
            copied_files.push(name.to_string());
        } else {
            skipped_missing.push(name.to_string());
        }
    }

    for &name in PORTABLE_USER_DATA_FILES {
        let primary = user_data_dir.join(name);
        let fallback = config_root.join(name);
        let src = if primary.is_file() {
            Some(primary)
        } else if fallback.is_file() {
            Some(fallback)
        } else {
            None
        };
        if let Some(src_path) = src {
            let copied = atomic_copy_file(&src_path, &profile_dir.join(name))?;
            total_bytes = total_bytes.saturating_add(copied);
            copied_files.push(name.to_string());
        } else {
            skipped_missing.push(name.to_string());
        }
    }

    manifest.updated_at = now_iso8601();
    manifest.last_synced_os = current_os_tag().to_string();
    manifest.profile_files = scan_profile_records(&profile_dir)?;
    save_manifest(vault_root, &manifest)?;

    Ok(PortableSyncReport {
        vault_root: vault_root.to_string_lossy().into_owned(),
        copied_files,
        skipped_missing,
        total_bytes,
    })
}

/// 驗證隨身保管庫 `profile/` SHA-256 完整性後，原子匯入目標主機目錄（拒絕不完整或遭竄改檔案）
pub fn import_profile_from_vault(
    vault_root: &Path,
    target_config_root: &Path,
    target_user_data_dir: &Path,
) -> Result<PortableSyncReport, String> {
    let manifest = load_manifest(vault_root)?;
    let profile_dir = vault_root.join("profile");

    for rec in &manifest.profile_files {
        let src = profile_dir.join(&rec.file_name);
        if !src.is_file() {
            return Err(format!(
                "隨身保管庫缺少 manifest 記載之檔案：{}",
                src.display()
            ));
        }
        let actual_sha = sha256_file(&src)?;
        if !actual_sha.eq_ignore_ascii_case(&rec.sha256) {
            return Err(format!(
                "檔案 SHA-256 校驗失敗，已拒絕匯入以保護宿主資料：{} (預期 {}, 實得 {})",
                rec.file_name, rec.sha256, actual_sha
            ));
        }
    }

    fs::create_dir_all(target_config_root)
        .map_err(|e| format!("建立目標設定目錄失敗 ({}): {e}", target_config_root.display()))?;
    fs::create_dir_all(target_user_data_dir)
        .map_err(|e| format!("建立目標資料目錄失敗 ({}): {e}", target_user_data_dir.display()))?;

    let mut copied_files = Vec::new();
    let mut skipped_missing = Vec::new();
    let mut total_bytes = 0u64;

    for &name in PORTABLE_CONFIG_FILES {
        let src = profile_dir.join(name);
        if src.is_file() {
            let copied = atomic_copy_file(&src, &target_config_root.join(name))?;
            total_bytes = total_bytes.saturating_add(copied);
            copied_files.push(name.to_string());
        } else {
            skipped_missing.push(name.to_string());
        }
    }

    for &name in PORTABLE_USER_DATA_FILES {
        let src = profile_dir.join(name);
        if src.is_file() {
            let copied = atomic_copy_file(&src, &target_user_data_dir.join(name))?;
            total_bytes = total_bytes.saturating_add(copied);
            copied_files.push(name.to_string());
        } else {
            skipped_missing.push(name.to_string());
        }
    }

    Ok(PortableSyncReport {
        vault_root: vault_root.to_string_lossy().into_owned(),
        copied_files,
        skipped_missing,
        total_bytes,
    })
}

fn detect_platforms_available(vault_root: &Path) -> Vec<String> {
    let bin_root = vault_root.join("bin");
    let mut out = Vec::new();
    if bin_root.join("linux-x86_64").join("ibus-engine-ruhi").is_file() {
        out.push("linux-x86_64".to_string());
    }
    if bin_root.join("windows-x64").join("ruhi_tsf.dll").is_file() {
        out.push("windows-x64".to_string());
    }
    let android_dir = bin_root.join("android");
    if let Ok(entries) = fs::read_dir(&android_dir) {
        let has_apk = entries.flatten().any(|e| {
            e.path()
                .extension()
                .and_then(|s| s.to_str())
                .map(|ext| ext.eq_ignore_ascii_case("apk"))
                .unwrap_or(false)
        });
        if has_apk {
            out.push("android".to_string());
        }
    }
    out
}

/// 巡檢隨身可攜保管庫之 Manifest 完整性、詞庫、共享 GLMs、平台產物與未關閉日誌
pub fn inspect_portable_vault(vault_root: &Path) -> PortableVaultStatus {
    let profile_dir = vault_root.join("profile");
    let data_dir = vault_root.join("data");
    let manifest_res = load_manifest(vault_root);
    let manifest_present = manifest_res.is_ok();

    let mut corrupted_files = Vec::new();
    let mut missing_manifest_files = Vec::new();
    let mut verified_count = 0usize;

    if let Ok(manifest) = &manifest_res {
        for rec in &manifest.profile_files {
            let p = profile_dir.join(&rec.file_name);
            if !p.is_file() {
                missing_manifest_files.push(rec.file_name.clone());
                continue;
            }
            match sha256_file(&p) {
                Ok(digest) if digest.eq_ignore_ascii_case(&rec.sha256) => {
                    verified_count += 1;
                }
                _ => corrupted_files.push(rec.file_name.clone()),
            }
        }
    }

    let profile_file_count = if manifest_present {
        verified_count
    } else {
        PORTABLE_PROFILE_FILES
            .iter()
            .filter(|name| profile_dir.join(name).is_file())
            .count()
    };
    let profile_ok =
        manifest_present && corrupted_files.is_empty() && missing_manifest_files.is_empty();

    let lexicon_present = data_dir.join("lexicon_core.tsv").is_file();
    let expected_glm = load_expected_manifest(&profile_dir, &data_dir);
    let glm_report = inspect_local_glm_status(&data_dir, &expected_glm);
    let platforms_available = detect_platforms_available(vault_root);

    let uncleaned_journal_present = load_restore_journal(&default_journal_path(vault_root))
        .map(|j| !j.clean_unmounted)
        .unwrap_or(false);

    PortableVaultStatus {
        vault_root: vault_root.to_string_lossy().into_owned(),
        manifest_present,
        profile_ok,
        profile_file_count,
        corrupted_files,
        missing_manifest_files,
        lexicon_present,
        glm_ready: !glm_report.needs_install_or_upgrade,
        glm_installed_count: glm_report.present_files,
        glm_total_count: glm_report.total_files,
        platforms_available,
        uncleaned_journal_present,
    }
}

pub fn default_journal_path(vault_root: &Path) -> PathBuf {
    vault_root.join(".host_restore_journal.json")
}

pub fn save_restore_journal(journal_path: &Path, journal: &HostRestoreJournal) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(journal)
        .map_err(|e| format!("序列化 HostRestoreJournal 失敗: {e}"))?;
    atomic_write_bytes(journal_path, &bytes)
}

pub fn load_restore_journal(journal_path: &Path) -> Result<HostRestoreJournal, String> {
    let raw = fs::read_to_string(journal_path)
        .map_err(|e| format!("讀取 HostRestoreJournal 失敗 ({}): {e}", journal_path.display()))?;
    serde_json::from_str::<HostRestoreJournal>(raw.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("解析 HostRestoreJournal 失敗 ({}): {e}", journal_path.display()))
}

pub fn clear_restore_journal(journal_path: &Path) -> Result<(), String> {
    if journal_path.exists() {
        fs::remove_file(journal_path)
            .map_err(|e| format!("清除 HostRestoreJournal 失敗 ({}): {e}", journal_path.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

    fn mk_tmp(label: &str) -> PathBuf {
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "ruhi_portable_vault_test_{label}_{}_{seq}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn test_init_portable_vault_creates_canonical_layout() {
        let vault = mk_tmp("init");
        let manifest = init_portable_vault(&vault).unwrap();
        assert_eq!(manifest.schema_version, PORTABLE_SCHEMA_VERSION);
        assert!(vault.join(PORTABLE_MANIFEST_FILENAME).is_file());
        assert!(vault.join("profile").is_dir());
        assert!(vault.join("data").is_dir());
        assert!(vault.join("bin/linux-x86_64").is_dir());
        assert!(vault.join("bin/windows-x64").is_dir());
        assert!(vault.join("bin/android").is_dir());
        let _ = fs::remove_dir_all(&vault);
    }

    #[test]
    fn test_export_and_import_roundtrip_split_and_unified_roots() {
        let src_cfg = mk_tmp("src_cfg");
        let src_user = mk_tmp("src_user");
        let vault = mk_tmp("vault");
        let dst_cfg = mk_tmp("dst_cfg");
        let dst_user = mk_tmp("dst_user");

        fs::write(src_cfg.join("config.json"), r#"{"input_display_mode":"floating_cursor"}"#).unwrap();
        fs::write(src_cfg.join("settings_config.json"), r#"{"theme_mode":"dark"}"#).unwrap();
        fs::write(src_user.join("user_dict.tsv"), "如喜\tㄖㄨˊ ㄒㄧˇ\t900\n").unwrap();
        fs::write(src_user.join("user_cache_lm.tsv"), "W\t測試\t1000\n").unwrap();
        fs::write(src_user.join("variant_prefs.json"), "{}").unwrap();
        fs::write(src_user.join("user_sem_profile.rsem"), "# sem\n").unwrap();

        let exp = export_profile_to_vault(&src_cfg, &src_user, &vault).unwrap();
        assert_eq!(exp.copied_files.len(), 6);
        assert!(exp.total_bytes > 0);
        assert!(vault.join("profile/user_dict.tsv").is_file());
        assert!(vault.join("profile/config.json").is_file());

        let status = inspect_portable_vault(&vault);
        assert!(status.manifest_present);
        assert!(status.profile_ok);
        assert_eq!(status.profile_file_count, 6);
        assert!(status.corrupted_files.is_empty());

        let imp = import_profile_from_vault(&vault, &dst_cfg, &dst_user).unwrap();
        assert_eq!(imp.copied_files.len(), 6);
        assert_eq!(
            fs::read_to_string(dst_cfg.join("config.json")).unwrap(),
            r#"{"input_display_mode":"floating_cursor"}"#
        );
        assert_eq!(
            fs::read_to_string(dst_user.join("user_dict.tsv")).unwrap(),
            "如喜\tㄖㄨˊ ㄒㄧˇ\t900\n"
        );

        let _ = fs::remove_dir_all(&src_cfg);
        let _ = fs::remove_dir_all(&src_user);
        let _ = fs::remove_dir_all(&vault);
        let _ = fs::remove_dir_all(&dst_cfg);
        let _ = fs::remove_dir_all(&dst_user);
    }

    #[test]
    fn test_import_rejects_tampered_profile_sha256() {
        let src = mk_tmp("tamper_src");
        let vault = mk_tmp("tamper_vault");
        let dst = mk_tmp("tamper_dst");

        fs::write(src.join("user_dict.tsv"), "原始\tㄩㄢˊ ㄕˇ\t800\n").unwrap();
        export_profile_to_vault(&src, &src, &vault).unwrap();

        // Corrupt vault file after manifest generation
        fs::write(vault.join("profile/user_dict.tsv"), "遭竄改\tㄗㄠ\t9999\n").unwrap();

        let status = inspect_portable_vault(&vault);
        assert!(!status.profile_ok);
        assert_eq!(status.corrupted_files, vec!["user_dict.tsv".to_string()]);

        let err = import_profile_from_vault(&vault, &dst, &dst).unwrap_err();
        assert!(err.contains("SHA-256"), "unexpected err: {err}");
        assert!(!dst.join("user_dict.tsv").exists());

        let _ = fs::remove_dir_all(&src);
        let _ = fs::remove_dir_all(&vault);
        let _ = fs::remove_dir_all(&dst);
    }

    #[test]
    fn test_inspect_portable_vault_reports_platforms_and_lexicon() {
        let vault = mk_tmp("inspect");
        init_portable_vault(&vault).unwrap();
        fs::write(vault.join("data/lexicon_core.tsv"), "如喜\tㄖㄨˊ ㄒㄧˇ\t800\n").unwrap();
        fs::write(vault.join("bin/linux-x86_64/ibus-engine-ruhi"), b"elf").unwrap();
        fs::write(vault.join("bin/windows-x64/ruhi_tsf.dll"), b"pe").unwrap();
        fs::write(vault.join("bin/android/RuhI-v0.9.apk"), b"apk").unwrap();

        let status = inspect_portable_vault(&vault);
        assert!(status.lexicon_present);
        assert_eq!(
            status.platforms_available,
            vec![
                "linux-x86_64".to_string(),
                "windows-x64".to_string(),
                "android".to_string(),
            ]
        );
        let _ = fs::remove_dir_all(&vault);
    }

    #[test]
    fn test_host_restore_journal_roundtrip() {
        let tmp = mk_tmp("journal");
        let jpath = default_journal_path(&tmp);
        let j = HostRestoreJournal {
            session_id: "sess_123".to_string(),
            host_os: "linux".to_string(),
            started_at: "2026-12-18T14:00:00Z".to_string(),
            vault_root: tmp.to_string_lossy().into_owned(),
            prev_ibus_engine: "ruhi".to_string(),
            host_had_ibus_ruhi: true,
            host_had_reranker: true,
            reranker_socket: "/tmp/ruhi_portable.sock".to_string(),
            registry_backup_dir: String::new(),
            portable_pids: vec![1234, 5678],
            clean_unmounted: false,
        };
        save_restore_journal(&jpath, &j).unwrap();
        let loaded = load_restore_journal(&jpath).unwrap();
        assert_eq!(loaded, j);
        clear_restore_journal(&jpath).unwrap();
        assert!(!jpath.exists());
        let _ = fs::remove_dir_all(&tmp);
    }
}
