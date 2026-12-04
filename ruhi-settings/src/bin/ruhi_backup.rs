//! `ruhi_backup` — 純 Rust 一鍵 Git Bundle 封裝與 Google 雲端硬碟備份 CLI 工具

use chrono::Local;
use ring::digest;
use serde_json::Value;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

const DEFAULT_GDRIVE_FOLDER_ID: &str = "1fLCxwtYrK2GEE55NlKbUyXysU7NAhfGR";

struct BundleCleanupGuard {
    path: PathBuf,
    keep: bool,
}

impl Drop for BundleCleanupGuard {
    fn drop(&mut self) {
        if !self.keep && self.path.exists() {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn print_usage() {
    println!(
        "ruhi_backup — 如喜 (RuhI) 純 Rust 一鍵 Git Bundle 封裝與 Google 雲端硬碟備份工具\n\
        \n\
        用法：\n\
          ruhi_backup [選項]\n\
        \n\
        選項：\n\
          --repo <路徑>        指定 Git 儲存庫根目錄（預設自動向上探索 .git）\n\
          --folder-id <ID>     指定 Google 雲端硬碟目標資料夾 ID（預設讀環境變數 RUHI_GDRIVE_FOLDER_ID 或官方 RuhI 資料夾）\n\
          --out-dir <路徑>     指定暫存 .bundle 輸出目錄（預設為系統暫存目錄）\n\
          --keep-local         保留本機產生的 .bundle 檔案（預設上傳完成後自動清除）\n\
          --dry-run            僅執行 Git bundle 建立、verify 驗證與 SHA-256 計算，不上傳至雲端\n\
          --allow-dirty        允許工作樹存在未提交變更時仍繼續封裝 HEAD\n\
          --gdrive-bin <路徑>  手動指定 gdrive CLI 執行檔或 .cmd 路徑\n\
          -h, --help           顯示本說明\n"
    );
}

fn format_bundle_filename(date_yyyymmdd: &str, short_hash: &str) -> String {
    format!("ruhi_{date_yyyymmdd}_{short_hash}.bundle")
}

fn compute_file_sha256(path: &Path) -> Result<(u64, String), String> {
    let mut file =
        File::open(path).map_err(|e| format!("無法開啟檔案計算 SHA-256 ({}): {e}", path.display()))?;
    let mut ctx = digest::Context::new(&digest::SHA256);
    let mut buf = [0u8; 65_536];
    let mut total_bytes = 0u64;
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("讀取檔案計算 SHA-256 失敗 ({}): {e}", path.display()))?;
        if n == 0 {
            break;
        }
        ctx.update(&buf[..n]);
        total_bytes += n as u64;
    }
    let sum = ctx.finish();
    Ok((total_bytes, hex::encode(sum.as_ref())))
}

fn find_git_repo_root(start: &Path) -> Option<PathBuf> {
    let mut cur = if start.is_file() {
        start.parent()?.to_path_buf()
    } else {
        start.to_path_buf()
    };
    loop {
        if cur.join(".git").exists() {
            return Some(cur);
        }
        if !cur.pop() {
            return None;
        }
    }
}

fn resolve_repo_root(repo_arg: Option<&str>) -> Result<PathBuf, String> {
    if let Some(raw) = repo_arg {
        let p = PathBuf::from(raw);
        if p.join(".git").exists() {
            return Ok(p);
        }
        if let Some(found) = find_git_repo_root(&p) {
            return Ok(found);
        }
        return Err(format!("指定路徑非有效 Git 儲存庫：{}", p.display()));
    }
    if let Ok(cwd) = std::env::current_dir() {
        if let Some(found) = find_git_repo_root(&cwd) {
            return Ok(found);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(found) = find_git_repo_root(&exe) {
            return Ok(found);
        }
    }
    Err("無法自動定位 Git 儲存庫根目錄，請使用 --repo <路徑> 指定。".to_string())
}

fn run_git_capture(repo: &Path, args: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .output()
        .map_err(|e| format!("無法執行 git 指令 ({:?}): {e}", args))?;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if !output.status.success() {
        return Err(format!(
            "git {:?} 執行失敗（exit={:?}）：{}",
            args,
            output.status.code(),
            if stderr.is_empty() { stdout } else { stderr }
        ));
    }
    Ok(stdout)
}

fn resolve_gdrive_cli(override_bin: Option<&str>) -> Result<PathBuf, String> {
    if let Some(explicit) = override_bin {
        let p = PathBuf::from(explicit);
        if p.exists() {
            return Ok(p);
        }
        return Err(format!("找不到指定的 gdrive 工具路徑：{}", p.display()));
    }

    #[cfg(target_os = "windows")]
    let finder = ("where.exe", "gdrive");
    #[cfg(not(target_os = "windows"))]
    let finder = ("which", "gdrive");

    let out = Command::new(finder.0)
        .arg(finder.1)
        .output()
        .map_err(|e| format!("無法搜尋 gdrive CLI ({}): {e}", finder.0))?;
    if !out.status.success() {
        return Err("於 PATH 中找不到 gdrive CLI，請確認 Google Drive 外掛已安裝或以 --gdrive-bin 指定。".to_string());
    }
    let text = String::from_utf8_lossy(&out.stdout);
    for line in text.lines() {
        let trimmed = line.trim();
        if !trimmed.is_empty() {
            let candidate = PathBuf::from(trimmed);
            if candidate.exists() {
                return Ok(candidate);
            }
        }
    }
    Err("無法在 PATH 中解析有效的 gdrive 執行檔路徑。".to_string())
}

fn upload_bundle_with_gdrive(
    gdrive_path: &Path,
    bundle_path: &Path,
    folder_id: &str,
) -> Result<(Option<String>, String), String> {
    let ext = gdrive_path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    let mut cmd = if cfg!(target_os = "windows") && (ext == "cmd" || ext == "bat") {
        let mut c = Command::new("cmd.exe");
        c.arg("/d").arg("/c").arg(gdrive_path);
        c
    } else {
        Command::new(gdrive_path)
    };

    cmd.arg("mutate")
        .arg("upload")
        .arg(bundle_path)
        .arg("--parent")
        .arg(folder_id)
        .arg("--json");

    let output = cmd
        .output()
        .map_err(|e| format!("啟動 gdrive 上傳程序失敗 ({}): {e}", gdrive_path.display()))?;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();

    if !output.status.success() {
        return Err(format!(
            "gdrive 上傳失敗（exit={:?}）：{}",
            output.status.code(),
            if stderr.is_empty() { stdout } else { stderr }
        ));
    }

    let drive_id = serde_json::from_str::<Value>(&stdout)
        .ok()
        .and_then(|v| {
            v.get("id")
                .or_else(|| v.get("file").and_then(|f| f.get("id")))
                .and_then(Value::as_str)
                .map(|s| s.to_string())
        });

    Ok((drive_id, stdout))
}

fn run_cli(args: &[String]) -> Result<(), String> {
    let mut repo_arg: Option<String> = None;
    let mut folder_id_arg: Option<String> = None;
    let mut out_dir_arg: Option<String> = None;
    let mut gdrive_bin_arg: Option<String> = None;
    let mut keep_local = false;
    let mut dry_run = false;
    let mut allow_dirty = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--repo" if i + 1 < args.len() => {
                repo_arg = Some(args[i + 1].clone());
                i += 2;
            }
            "--folder-id" if i + 1 < args.len() => {
                folder_id_arg = Some(args[i + 1].clone());
                i += 2;
            }
            "--out-dir" if i + 1 < args.len() => {
                out_dir_arg = Some(args[i + 1].clone());
                i += 2;
            }
            "--gdrive-bin" if i + 1 < args.len() => {
                gdrive_bin_arg = Some(args[i + 1].clone());
                i += 2;
            }
            "--keep-local" => {
                keep_local = true;
                i += 1;
            }
            "--dry-run" => {
                dry_run = true;
                i += 1;
            }
            "--allow-dirty" => {
                allow_dirty = true;
                i += 1;
            }
            "-h" | "--help" => {
                print_usage();
                return Ok(());
            }
            other => return Err(format!("未知參數：{other}（請執行 --help 查看說明）")),
        }
    }

    let repo = resolve_repo_root(repo_arg.as_deref())?;
    let folder_id = folder_id_arg
        .or_else(|| std::env::var("RUHI_GDRIVE_FOLDER_ID").ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_GDRIVE_FOLDER_ID.to_string());

    let porcelain = run_git_capture(&repo, &["status", "--porcelain"])?;
    if !porcelain.is_empty() && !allow_dirty && !dry_run {
        return Err(format!(
            "工作樹尚有未提交變更，已中止備份（請先完成本機 git commit，或明確加上 --allow-dirty）：\n{porcelain}"
        ));
    }

    let branch = run_git_capture(&repo, &["rev-parse", "--abbrev-ref", "HEAD"])
        .unwrap_or_else(|_| "HEAD".to_string());
    let short_hash = run_git_capture(&repo, &["rev-parse", "--short", "HEAD"])?;
    let today = Local::now().format("%Y%m%d").to_string();
    let file_name = format_bundle_filename(&today, &short_hash);

    let out_dir = out_dir_arg
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    fs::create_dir_all(&out_dir)
        .map_err(|e| format!("建立輸出目錄失敗 ({}): {e}", out_dir.display()))?;
    let bundle_path = out_dir.join(&file_name);
    let _guard = BundleCleanupGuard {
        path: bundle_path.clone(),
        keep: keep_local,
    };

    if bundle_path.exists() {
        let _ = fs::remove_file(&bundle_path);
    }

    println!("正在封裝 Git 完整儲存庫 ({} @ {branch} {short_hash})...", repo.display());
    let bundle_str = bundle_path.to_string_lossy().to_string();
    run_git_capture(&repo, &["bundle", "create", &bundle_str, "--all"])?;
    run_git_capture(&repo, &["bundle", "verify", &bundle_str])?;

    let (byte_len, sha256) = compute_file_sha256(&bundle_path)?;
    let mb = byte_len as f64 / (1024.0 * 1024.0);
    println!("Bundle 驗證通過：{file_name}（{byte_len} bytes / {mb:.2} MB）");
    println!("SHA-256：{sha256}");

    if dry_run {
        println!("Dry-run 模式：略過 Google 雲端硬碟上傳。");
        return Ok(());
    }

    let gdrive_bin = resolve_gdrive_cli(gdrive_bin_arg.as_deref())?;
    println!(
        "正在透過 {} 上傳至 Google 雲端硬碟資料夾 {folder_id}...",
        gdrive_bin.display()
    );
    let (drive_id, raw_json) = upload_bundle_with_gdrive(&gdrive_bin, &bundle_path, &folder_id)?;
    println!("備份上傳完成！");
    if let Some(id) = drive_id {
        println!("  雲端檔案 ID：{id}");
    } else if !raw_json.is_empty() {
        println!("  gdrive 回應：{raw_json}");
    }
    println!("  雲端檔名：{file_name}");
    println!("  檔案大小：{byte_len} bytes ({mb:.2} MB)");
    println!("  SHA-256：{sha256}");
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(err) = run_cli(&args) {
        eprintln!("錯誤：{err}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_bundle_filename() {
        assert_eq!(
            format_bundle_filename("20261204", "3bc0760"),
            "ruhi_20261204_3bc0760.bundle"
        );
    }

    #[test]
    fn test_compute_sha256_and_cleanup_guard() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "ruhi_backup_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        fs::create_dir_all(&tmp_dir).unwrap();
        let target = tmp_dir.join("sample.bundle");
        fs::write(&target, b"abc").unwrap();

        let (len, hex_digest) = compute_file_sha256(&target).unwrap();
        assert_eq!(len, 3);
        assert_eq!(
            hex_digest,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );

        {
            let _guard = BundleCleanupGuard {
                path: target.clone(),
                keep: false,
            };
            assert!(target.exists());
        }
        assert!(!target.exists(), "離開作用域後 BundleCleanupGuard 應自動清除暫存檔");

        let keep_target = tmp_dir.join("keep.bundle");
        fs::write(&keep_target, b"xyz").unwrap();
        {
            let _guard_keep = BundleCleanupGuard {
                path: keep_target.clone(),
                keep: true,
            };
        }
        assert!(keep_target.exists(), "指定 keep=true 時應保留檔案");

        let _ = fs::remove_dir_all(&tmp_dir);
    }
}
