//! # `glm_manager` — 如喜雙專家 GLMs 獨立模型包版本偵測、驗證、下載與本機匯入模組
//!
//! 實作主程式與 GLMs 權重（`rlnm_zh_tw.bin`, `rlnm_zh_tw_r2l.bin`, `bisem_zh_tw.glmb`）解耦：
//! - 輕量安裝或升級時僅於「缺少模型」或「本機版本低於最低相容需求」才提示下載。
//! - 所有下載均先寫入暫存檔並經 `SHA-256` 嚴格校驗後原子替換，失敗絕不損毀既有檔案。
//! - 若本機已透過舊版或手動複製置入 3 份完整權重檔，自動辨識為相容最新狀態，絕不重複下載。

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use ring::digest::{Context, SHA256};
use serde::{Deserialize, Serialize};

use crate::http_client::http_download_to_file;

pub const EMBEDDED_GLM_MANIFEST_JSON: &str =
    include_str!("../../ruhi_lexicon/data/glm_manifest.json");

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GlmFileSpec {
    pub name: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GlmManifest {
    pub schema_version: u32,
    pub glm_version: String,
    pub min_glm_version: String,
    pub release_tag: String,
    #[serde(default)]
    pub pack_zip_filename: String,
    pub download_base_url: String,
    pub files: Vec<GlmFileSpec>,
}

impl GlmManifest {
    pub fn total_bytes(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GlmInstalledFileRecord {
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GlmInstalledState {
    pub glm_version: String,
    pub release_tag: String,
    pub installed_at: String,
    #[serde(default)]
    pub files: BTreeMap<String, GlmInstalledFileRecord>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum GlmStatusKind {
    UpToDate,
    Missing,
    Outdated,
    UpdateAvailable,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GlmCheckReport {
    pub status: GlmStatusKind,
    pub needs_install_or_upgrade: bool,
    pub data_dir: String,
    pub installed_version: Option<String>,
    pub expected_version: String,
    pub min_version: String,
    pub present_files: usize,
    pub total_files: usize,
    pub total_installed_bytes: u64,
    pub missing_files: Vec<String>,
    pub download_bytes: u64,
    pub download_base_url: String,
    pub pack_zip_filename: String,
}

#[derive(Debug, Clone)]
pub struct GlmDownloadProgress {
    pub file_index: usize,
    pub total_files: usize,
    pub file_name: String,
    pub file_downloaded: u64,
    pub file_total: u64,
    pub overall_downloaded: u64,
    pub overall_total: u64,
}

/// 比較點分語意版本號（如 `"1.0.0"` vs `"1.0.10"`，忽略前導 `v`）
pub fn compare_semver(a: &str, b: &str) -> Ordering {
    let parse_parts = |s: &str| -> Vec<u64> {
        let trimmed = s.trim().trim_start_matches(['v', 'V']);
        if trimmed.is_empty() {
            return vec![0];
        }
        trimmed
            .split('.')
            .map(|seg| {
                let digits: String = seg.chars().take_while(|c| c.is_ascii_digit()).collect();
                digits.parse::<u64>().unwrap_or(0)
            })
            .collect()
    };
    let pa = parse_parts(a);
    let pb = parse_parts(b);
    let n = pa.len().max(pb.len());
    for i in 0..n {
        let va = *pa.get(i).unwrap_or(&0);
        let vb = *pb.get(i).unwrap_or(&0);
        match va.cmp(&vb) {
            Ordering::Equal => continue,
            non_eq => return non_eq,
        }
    }
    Ordering::Equal
}

#[inline]
fn all_manifest_files_present_matching(dir: &Path, manifest: &GlmManifest) -> bool {
    !manifest.files.is_empty()
        && manifest.files.iter().all(|f| {
            let p = dir.join(&f.name);
            fs::metadata(&p)
                .map(|m| m.is_file() && (if f.size > 0 { m.len() == f.size } else { m.len() > 0 }))
                .unwrap_or(false)
        })
}

#[cfg(not(target_os = "windows"))]
fn linux_xdg_data_dir_ruhi() -> Option<PathBuf> {
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
        let trimmed = xdg.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed).join("ruhi").join("data"));
        }
    }
    dirs::home_dir().map(|h| h.join(".local").join("share").join("ruhi").join("data"))
}

/// 解析應存放與檢查 GLMs 模型檔之資料目錄：
/// 1. 開發工作區：`root_dir/ruhi_lexicon/data`
/// 2. 明確設定 `RUHI_ROOT_DIR` 環境變數時，嚴格隔離至 `root_dir/data`
/// 3. Linux/macOS：優先使用 `$XDG_DATA_HOME/ruhi/data`（即 `~/.local/share/ruhi/data`，與 `install_linux.sh` / IBus / Fcitx5 同源），
///    若該處尚缺完整 GLMs 而 `/usr/share/ruhi/data`（系統級安裝）已齊備則回報系統目錄；下載寫入仍預設落於可寫之使用者資料目錄
/// 4. Windows：統一使用 `root_dir/data`
pub fn resolve_glm_data_dir(root_dir: &Path) -> PathBuf {
    if let Ok(env_data) = std::env::var("RUHI_DATA_DIR") {
        let trimmed = env_data.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    let dev_data = root_dir.join("ruhi_lexicon").join("data");
    if dev_data.is_dir() {
        return dev_data;
    }
    if std::env::var("RUHI_ROOT_DIR")
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false)
    {
        if let Some(parent) = root_dir.parent() {
            if parent.join("ruhi_portable.json").is_file() && parent.join("data").is_dir() {
                return parent.join("data");
            }
        }
        return root_dir.join("data");
    }
    let local_data = root_dir.join("data");
    let expected = load_manifest_fallback_only();
    if all_manifest_files_present_matching(&local_data, &expected) {
        return local_data;
    }
    #[cfg(not(target_os = "windows"))]
    {
        if let Some(xdg_data) = linux_xdg_data_dir_ruhi() {
            if all_manifest_files_present_matching(&xdg_data, &expected) {
                return xdg_data;
            }
            let sys_data = Path::new("/usr/share/ruhi/data");
            if all_manifest_files_present_matching(sys_data, &expected) {
                return sys_data.to_path_buf();
            }
            if xdg_data.is_dir() {
                return xdg_data;
            }
            if local_data.is_dir() {
                return local_data;
            }
            return xdg_data;
        }
        let sys_data = Path::new("/usr/share/ruhi/data");
        if all_manifest_files_present_matching(sys_data, &expected) {
            return sys_data.to_path_buf();
        }
    }
    local_data
}

fn load_manifest_fallback_only() -> GlmManifest {
    serde_json::from_str::<GlmManifest>(EMBEDDED_GLM_MANIFEST_JSON)
        .expect("embedded glm_manifest.json must be valid JSON")
}

/// 依優先序載入預期 GLM 版本清單（磁碟最新清單優先，找不到時回退內嵌清單）
pub fn load_expected_manifest(root_dir: &Path, data_dir: &Path) -> GlmManifest {
    let mut candidates = vec![
        data_dir.join("glm_manifest.json"),
        root_dir.join("ruhi_lexicon").join("data").join("glm_manifest.json"),
        root_dir.join("data").join("glm_manifest.json"),
    ];
    #[cfg(not(target_os = "windows"))]
    {
        if let Some(xdg_data) = linux_xdg_data_dir_ruhi() {
            candidates.push(xdg_data.join("glm_manifest.json"));
        }
        candidates.push(PathBuf::from("/usr/share/ruhi/data/glm_manifest.json"));
    }
    for p in candidates {
        if let Ok(raw) = fs::read_to_string(&p) {
            if let Ok(parsed) = serde_json::from_str::<GlmManifest>(&raw) {
                if !parsed.files.is_empty() {
                    return parsed;
                }
            }
        }
    }
    load_manifest_fallback_only()
}

/// 串流計算檔案 SHA-256（小寫 hex，64 KiB 分塊讀取，低記憶體佔用）
pub fn sha256_file(path: &Path) -> Result<String, String> {
    let mut f = fs::File::open(path)
        .map_err(|e| format!("無法開啟檔案以計算 SHA-256 ({}): {e}", path.display()))?;
    let mut ctx = Context::new(&SHA256);
    let mut buf = vec![0u8; 65536];
    loop {
        let n = f
            .read(&mut buf)
            .map_err(|e| format!("讀取檔案失敗 ({}): {e}", path.display()))?;
        if n == 0 {
            break;
        }
        ctx.update(&buf[..n]);
    }
    Ok(hex::encode(ctx.finish().as_ref()))
}

/// 檢查本機 GLM 模型狀態（升級既有完整檔案不會誤判需要重抓）
pub fn inspect_local_glm_status(data_dir: &Path, expected: &GlmManifest) -> GlmCheckReport {
    let state_path = data_dir.join("glm_installed.json");
    let installed_state = fs::read_to_string(&state_path)
        .ok()
        .and_then(|s| serde_json::from_str::<GlmInstalledState>(&s).ok());

    let mut present_files = 0usize;
    let mut total_installed_bytes = 0u64;
    let mut missing_files = Vec::new();
    let mut download_bytes = 0u64;

    for spec in &expected.files {
        let p = data_dir.join(&spec.name);
        let ok = match fs::metadata(&p) {
            Ok(meta) if meta.is_file() => {
                let len = meta.len();
                let size_ok = if spec.size > 0 {
                    len == spec.size
                } else {
                    len > 0
                };
                if size_ok {
                    total_installed_bytes = total_installed_bytes.saturating_add(len);
                    true
                } else {
                    false
                }
            }
            _ => false,
        };
        if ok {
            present_files += 1;
        } else {
            missing_files.push(spec.name.clone());
            download_bytes = download_bytes.saturating_add(spec.size);
        }
    }

    let total_files = expected.files.len();
    let effective_installed_ver = if !missing_files.is_empty() {
        installed_state
            .as_ref()
            .map(|s| s.glm_version.clone())
            .filter(|v| !v.is_empty())
    } else {
        Some(
            installed_state
                .as_ref()
                .map(|s| s.glm_version.clone())
                .filter(|v| !v.is_empty())
                // 若既有版本已含全部完整大小吻合的模型檔但尚無 glm_installed.json，視同與目前期待版相容，免重複下載
                .unwrap_or_else(|| expected.glm_version.clone()),
        )
    };

    let status = if !missing_files.is_empty() {
        GlmStatusKind::Missing
    } else if let Some(ref iv) = effective_installed_ver {
        if compare_semver(iv, &expected.min_glm_version) == Ordering::Less {
            GlmStatusKind::Outdated
        } else if compare_semver(iv, &expected.glm_version) == Ordering::Less {
            GlmStatusKind::UpdateAvailable
        } else {
            GlmStatusKind::UpToDate
        }
    } else {
        GlmStatusKind::Missing
    };

    let needs_install_or_upgrade = matches!(status, GlmStatusKind::Missing | GlmStatusKind::Outdated);

    GlmCheckReport {
        status,
        needs_install_or_upgrade,
        data_dir: data_dir.to_string_lossy().to_string(),
        installed_version: effective_installed_ver,
        expected_version: expected.glm_version.clone(),
        min_version: expected.min_glm_version.clone(),
        present_files,
        total_files,
        total_installed_bytes,
        missing_files,
        download_bytes,
        download_base_url: expected.download_base_url.clone(),
        pack_zip_filename: expected.pack_zip_filename.clone(),
    }
}

fn write_installed_state(
    data_dir: &Path,
    manifest: &GlmManifest,
    records: BTreeMap<String, GlmInstalledFileRecord>,
) -> Result<(), String> {
    let manifest_dst = data_dir.join("glm_manifest.json");
    if let Ok(raw) = serde_json::to_string_pretty(manifest) {
        let _ = atomic_write_str(&manifest_dst, &(raw + "\n"));
    }
    let state = GlmInstalledState {
        glm_version: manifest.glm_version.clone(),
        release_tag: manifest.release_tag.clone(),
        installed_at: chrono::Utc::now().to_rfc3339(),
        files: records,
    };
    let json = serde_json::to_string_pretty(&state)
        .map_err(|e| format!("序列化 glm_installed.json 失敗：{e}"))?;
    atomic_write_str(&data_dir.join("glm_installed.json"), &(json + "\n"))
}

fn atomic_write_str(path: &Path, content: &str) -> Result<(), String> {
    let tmp_name = format!(
        "{}.tmp.{}",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("state.json"),
        std::process::id()
    );
    let tmp = path.with_file_name(tmp_name);
    if fs::write(&tmp, content.as_bytes()).is_ok() {
        if path.exists() {
            let _ = fs::remove_file(path);
        }
        if fs::rename(&tmp, path).is_ok() {
            return Ok(());
        }
        let _ = fs::remove_file(&tmp);
    }
    fs::write(path, content.as_bytes())
        .map_err(|e| format!("寫入檔案失敗 ({}): {e}", path.display()))
}

fn verify_sha256_matches(path: &Path, expected_sha: &str) -> Result<String, String> {
    let actual = sha256_file(path)?;
    if !expected_sha.trim().is_empty() && !actual.eq_ignore_ascii_case(expected_sha.trim()) {
        return Err(format!(
            "SHA-256 校驗不符 ({})：預期 {}，實際 {}",
            path.display(),
            expected_sha,
            actual
        ));
    }
    Ok(actual)
}

/// 自 GitHub Release 下載並驗證全套 GLMs 模型（已存在且 SHA-256 吻合之檔案自動略過）
pub fn install_glms_from_remote<F: FnMut(GlmDownloadProgress)>(
    data_dir: &Path,
    manifest: &GlmManifest,
    mut on_progress: F,
) -> Result<GlmCheckReport, String> {
    if manifest.files.is_empty() {
        return Err("GLM 清單未包含任何模型檔案".to_string());
    }
    fs::create_dir_all(data_dir)
        .map_err(|e| format!("無法建立模型目錄 {}: {e}", data_dir.display()))?;

    let overall_total = manifest.total_bytes();
    let total_files = manifest.files.len();
    let base_url = manifest.download_base_url.trim().trim_end_matches('/');
    let mut completed_bytes: u64 = 0;
    let mut records = BTreeMap::new();

    for (idx, spec) in manifest.files.iter().enumerate() {
        let target = data_dir.join(&spec.name);
        let already_valid = target.is_file()
            && fs::metadata(&target)
                .map(|m| spec.size == 0 || m.len() == spec.size)
                .unwrap_or(false)
            && verify_sha256_matches(&target, &spec.sha256).is_ok();

        if already_valid {
            completed_bytes = completed_bytes.saturating_add(spec.size);
            on_progress(GlmDownloadProgress {
                file_index: idx + 1,
                total_files,
                file_name: spec.name.clone(),
                file_downloaded: spec.size,
                file_total: spec.size,
                overall_downloaded: completed_bytes,
                overall_total,
            });
            records.insert(
                spec.name.clone(),
                GlmInstalledFileRecord {
                    size: spec.size,
                    sha256: spec.sha256.clone(),
                },
            );
            continue;
        }

        let url = format!("{base_url}/{}", spec.name);
        let dl_tmp = data_dir.join(format!("{}.dl.tmp", spec.name));
        let _ = fs::remove_file(&dl_tmp);

        let file_total = spec.size;
        let base_done = completed_bytes;
        let fname = spec.name.clone();
        http_download_to_file(&url, &dl_tmp, 1800, |done, total_opt| {
            let cur_total = total_opt.unwrap_or(file_total).max(1);
            on_progress(GlmDownloadProgress {
                file_index: idx + 1,
                total_files,
                file_name: fname.clone(),
                file_downloaded: done,
                file_total: cur_total,
                overall_downloaded: base_done.saturating_add(done.min(cur_total)),
                overall_total: overall_total.max(1),
            });
        })?;

        let actual_sha = match verify_sha256_matches(&dl_tmp, &spec.sha256) {
            Ok(s) => s,
            Err(e) => {
                let _ = fs::remove_file(&dl_tmp);
                return Err(e);
            }
        };
        let actual_size = fs::metadata(&dl_tmp)
            .map(|m| m.len())
            .map_err(|e| format!("無法讀取下載檔大小：{e}"))?;
        if spec.size > 0 && actual_size != spec.size {
            let _ = fs::remove_file(&dl_tmp);
            return Err(format!(
                "下載檔案大小不符 ({})：預期 {} bytes，實際 {} bytes",
                spec.name, spec.size, actual_size
            ));
        }

        if target.exists() {
            let _ = fs::remove_file(&target);
        }
        fs::rename(&dl_tmp, &target).map_err(|e| {
            format!(
                "無法移動已驗證之模型檔 {} -> {}：{e}",
                dl_tmp.display(),
                target.display()
            )
        })?;

        completed_bytes = completed_bytes.saturating_add(actual_size);
        on_progress(GlmDownloadProgress {
            file_index: idx + 1,
            total_files,
            file_name: spec.name.clone(),
            file_downloaded: actual_size,
            file_total: actual_size.max(1),
            overall_downloaded: completed_bytes,
            overall_total: overall_total.max(1),
        });
        records.insert(
            spec.name.clone(),
            GlmInstalledFileRecord {
                size: actual_size,
                sha256: actual_sha,
            },
        );
    }

    write_installed_state(data_dir, manifest, records)?;
    Ok(inspect_local_glm_status(data_dir, manifest))
}

/// 自本機／USB 隨身碟資料夾匯入 GLMs 模型（自動驗證 SHA-256 並更新狀態紀錄）
pub fn import_glms_from_local_dir(
    src_dir: &Path,
    data_dir: &Path,
    manifest: &GlmManifest,
) -> Result<GlmCheckReport, String> {
    if manifest.files.is_empty() {
        return Err("GLM 清單未包含任何模型檔案".to_string());
    }
    fs::create_dir_all(data_dir)
        .map_err(|e| format!("無法建立模型目錄 {}: {e}", data_dir.display()))?;

    let mut records = BTreeMap::new();
    for spec in &manifest.files {
        let direct = src_dir.join(&spec.name);
        let nested = src_dir.join("data").join(&spec.name);
        let src = if direct.is_file() {
            direct
        } else if nested.is_file() {
            nested
        } else {
            return Err(format!(
                "來源資料夾缺少必要模型檔 {}（已搜尋 {} 與 {}）",
                spec.name,
                src_dir.display(),
                src_dir.join("data").display()
            ));
        };

        let actual_sha = verify_sha256_matches(&src, &spec.sha256)?;
        let actual_size = fs::metadata(&src)
            .map(|m| m.len())
            .map_err(|e| format!("無法讀取來源檔案資訊 ({}): {e}", src.display()))?;
        if spec.size > 0 && actual_size != spec.size {
            return Err(format!(
                "來源檔案大小不符 ({})：預期 {} bytes，實際 {} bytes",
                spec.name, spec.size, actual_size
            ));
        }

        let target = data_dir.join(&spec.name);
        let src_canon = fs::canonicalize(&src).ok();
        let dst_canon = fs::canonicalize(&target).ok();
        if src_canon.is_none() || src_canon != dst_canon {
            let cp_tmp = data_dir.join(format!("{}.import.tmp", spec.name));
            fs::copy(&src, &cp_tmp).map_err(|e| {
                format!(
                    "複製模型檔失敗 ({} -> {})：{e}",
                    src.display(),
                    cp_tmp.display()
                )
            })?;
            if target.exists() {
                let _ = fs::remove_file(&target);
            }
            fs::rename(&cp_tmp, &target).map_err(|e| {
                let _ = fs::remove_file(&cp_tmp);
                format!(
                    "套用模型檔失敗 ({} -> {})：{e}",
                    cp_tmp.display(),
                    target.display()
                )
            })?;
        }
        records.insert(
            spec.name.clone(),
            GlmInstalledFileRecord {
                size: actual_size,
                sha256: actual_sha,
            },
        );
    }

    write_installed_state(data_dir, manifest, records)?;
    Ok(inspect_local_glm_status(data_dir, manifest))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_tmp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "ruhi_glm_mgr_test_{}_{}_{}",
            tag,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn test_compare_semver_ordering() {
        assert_eq!(compare_semver("1.0.0", "1.0.0"), Ordering::Equal);
        assert_eq!(compare_semver("v1.0.2", "1.0.10"), Ordering::Less);
        assert_eq!(compare_semver("1.2.0", "1.1.9"), Ordering::Greater);
        assert_eq!(compare_semver("2.0", "2.0.0"), Ordering::Equal);
    }

    #[test]
    fn test_inspect_missing_legacy_outdated_and_uptodate() {
        let embedded = load_manifest_fallback_only();
        assert_eq!(embedded.files.len(), 3);
        assert!(!embedded.files[0].sha256.is_empty());

        let dir = mk_tmp_dir("inspect");
        let a_bytes = b"model_a_payload";
        let b_bytes = b"model_b_payload";
        let manifest = GlmManifest {
            schema_version: 1,
            glm_version: "1.2.0".to_string(),
            min_glm_version: "1.1.0".to_string(),
            release_tag: "glm-v1.2.0".to_string(),
            pack_zip_filename: "pack.zip".to_string(),
            download_base_url: "https://example.com/glm-v1.2.0".to_string(),
            files: vec![
                GlmFileSpec {
                    name: "a.bin".to_string(),
                    size: a_bytes.len() as u64,
                    sha256: String::new(),
                },
                GlmFileSpec {
                    name: "b.bin".to_string(),
                    size: b_bytes.len() as u64,
                    sha256: String::new(),
                },
            ],
        };

        // 1. Fresh empty directory -> Missing
        let r_missing = inspect_local_glm_status(&dir, &manifest);
        assert_eq!(r_missing.status, GlmStatusKind::Missing);
        assert!(r_missing.needs_install_or_upgrade);
        assert_eq!(r_missing.missing_files, vec!["a.bin", "b.bin"]);
        assert_eq!(
            r_missing.download_bytes,
            (a_bytes.len() + b_bytes.len()) as u64
        );

        // 2. Partial/corrupted size -> Missing only the wrong file
        fs::write(dir.join("a.bin"), a_bytes).unwrap();
        let r_partial = inspect_local_glm_status(&dir, &manifest);
        assert_eq!(r_partial.status, GlmStatusKind::Missing);
        assert_eq!(r_partial.missing_files, vec!["b.bin"]);

        // 3. Upgrade-safe legacy installation (both matching files exist, no glm_installed.json) -> UpToDate
        fs::write(dir.join("b.bin"), b_bytes).unwrap();
        let r_legacy = inspect_local_glm_status(&dir, &manifest);
        assert_eq!(r_legacy.status, GlmStatusKind::UpToDate);
        assert!(!r_legacy.needs_install_or_upgrade);

        // 4. Outdated version (< min_glm_version) -> Outdated & needs_install_or_upgrade
        write_installed_state(
            &dir,
            &GlmManifest {
                glm_version: "1.0.5".to_string(),
                ..manifest.clone()
            },
            BTreeMap::new(),
        )
        .unwrap();
        let r_outdated = inspect_local_glm_status(&dir, &manifest);
        assert_eq!(r_outdated.status, GlmStatusKind::Outdated);
        assert!(r_outdated.needs_install_or_upgrade);

        // 5. Compatible optional update (>= min, < expected) -> UpdateAvailable (not mandatory)
        write_installed_state(
            &dir,
            &GlmManifest {
                glm_version: "1.1.0".to_string(),
                ..manifest.clone()
            },
            BTreeMap::new(),
        )
        .unwrap();
        let r_opt = inspect_local_glm_status(&dir, &manifest);
        assert_eq!(r_opt.status, GlmStatusKind::UpdateAvailable);
        assert!(!r_opt.needs_install_or_upgrade);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_import_from_local_dir_verifies_sha256_and_writes_state() {
        let src = mk_tmp_dir("import_src");
        let dst = mk_tmp_dir("import_dst");
        let payload = b"clean_glm_weights_blob";
        let src_file = src.join("model.bin");
        fs::write(&src_file, payload).unwrap();
        let digest = sha256_file(&src_file).unwrap();

        let manifest = GlmManifest {
            schema_version: 1,
            glm_version: "1.0.0".to_string(),
            min_glm_version: "1.0.0".to_string(),
            release_tag: "glm-v1.0.0".to_string(),
            pack_zip_filename: "pack.zip".to_string(),
            download_base_url: "https://example.com".to_string(),
            files: vec![GlmFileSpec {
                name: "model.bin".to_string(),
                size: payload.len() as u64,
                sha256: digest.clone(),
            }],
        };

        let ok_rep = import_glms_from_local_dir(&src, &dst, &manifest).unwrap();
        assert_eq!(ok_rep.status, GlmStatusKind::UpToDate);
        assert_eq!(ok_rep.installed_version.as_deref(), Some("1.0.0"));
        assert!(dst.join("glm_installed.json").is_file());
        assert_eq!(fs::read(dst.join("model.bin")).unwrap(), payload);

        // Tamper source payload -> must reject with SHA-256 mismatch
        let tampered_src = mk_tmp_dir("import_tamper");
        let bad_payload = b"dirty_glm_weights_blob";
        assert_eq!(bad_payload.len(), payload.len());
        fs::write(tampered_src.join("model.bin"), bad_payload).unwrap();
        let err = import_glms_from_local_dir(&tampered_src, &dst, &manifest).unwrap_err();
        assert!(err.contains("SHA-256"), "expected SHA-256 error, got: {err}");

        let _ = fs::remove_dir_all(&src);
        let _ = fs::remove_dir_all(&dst);
        let _ = fs::remove_dir_all(&tampered_src);
    }

    #[test]
    fn test_resolve_glm_data_dir_portable_and_env_override() {
        let _guard = crate::config_sync::ENV_TEST_LOCK.lock().unwrap();
        let prev_data = std::env::var_os("RUHI_DATA_DIR");
        let prev_root = std::env::var_os("RUHI_ROOT_DIR");

        let vault = mk_tmp_dir("glm_portable");
        let profile = vault.join("profile");
        let sibling_data = vault.join("data");
        fs::create_dir_all(&profile).unwrap();
        fs::create_dir_all(&sibling_data).unwrap();
        fs::write(vault.join("ruhi_portable.json"), "{}").unwrap();

        std::env::remove_var("RUHI_DATA_DIR");
        std::env::set_var("RUHI_ROOT_DIR", &profile);
        assert_eq!(resolve_glm_data_dir(&profile), sibling_data);

        let override_data = vault.join("custom_data");
        std::env::set_var("RUHI_DATA_DIR", &override_data);
        assert_eq!(resolve_glm_data_dir(&profile), override_data);

        match prev_data {
            Some(v) => std::env::set_var("RUHI_DATA_DIR", v),
            None => std::env::remove_var("RUHI_DATA_DIR"),
        }
        match prev_root {
            Some(v) => std::env::set_var("RUHI_ROOT_DIR", v),
            None => std::env::remove_var("RUHI_ROOT_DIR"),
        }
        let _ = fs::remove_dir_all(&vault);
    }
}
