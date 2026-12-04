//! `tailcat_sign` — Tailcat 社群規則包純 Rust Ed25519 離線簽章與驗章 CLI 工具

use ruhi_settings::telemetry_sync::{
    generate_ed25519_keypair_hex, normalize_ed25519_pubkey_hex, sign_tailcat_package,
    verify_tailcat_package_signature, TailcatSignatureStatus,
};
use serde_json::Value;
use std::fs;
use std::path::Path;

fn print_usage() {
    println!(
        "tailcat_sign — 如喜 (RuhI) Tailcat 規則包 Ed25519 離線簽章與驗章工具\n\
        \n\
        用法：\n\
          tailcat_sign keygen --out-priv <私鑰檔路徑> --out-pub <公鑰檔路徑>\n\
          tailcat_sign sign   --key <私鑰檔路徑> --in <原始規則包.json> --out <已簽章規則包.json> [--key-id <識別碼>]\n\
          tailcat_sign verify --pub <公鑰檔路徑或64字元Hex> --in <待驗證規則包.json>\n\
          tailcat_sign --help\n"
    );
}

fn read_text_strip_bom(path: &Path) -> Result<String, String> {
    let raw = fs::read_to_string(path)
        .map_err(|e| format!("無法讀取檔案 ({}): {e}", path.display()))?;
    Ok(raw.trim_start_matches('\u{feff}').trim().to_string())
}

fn run_keygen(args: &[String]) -> Result<(), String> {
    let mut out_priv: Option<String> = None;
    let mut out_pub: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out-priv" if i + 1 < args.len() => {
                out_priv = Some(args[i + 1].clone());
                i += 2;
            }
            "--out-pub" if i + 1 < args.len() => {
                out_pub = Some(args[i + 1].clone());
                i += 2;
            }
            "-h" | "--help" => {
                print_usage();
                return Ok(());
            }
            other => return Err(format!("未知參數：{other}")),
        }
    }

    let priv_path = out_priv.ok_or_else(|| "缺少必要參數：--out-priv <私鑰檔路徑>".to_string())?;
    let pub_path = out_pub.ok_or_else(|| "缺少必要參數：--out-pub <公鑰檔路徑>".to_string())?;

    let (priv_hex, pub_hex) = generate_ed25519_keypair_hex()?;
    if let Some(parent) = Path::new(&priv_path).parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|e| format!("建立私鑰目錄失敗: {e}"))?;
    }
    if let Some(parent) = Path::new(&pub_path).parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|e| format!("建立公鑰目錄失敗: {e}"))?;
    }
    fs::write(&priv_path, format!("{priv_hex}\n"))
        .map_err(|e| format!("寫入私鑰檔案失敗 ({priv_path}): {e}"))?;
    fs::write(&pub_path, format!("{pub_hex}\n"))
        .map_err(|e| format!("寫入公鑰檔案失敗 ({pub_path}): {e}"))?;

    println!("已產生 Ed25519 金鑰對：");
    println!("  私鑰（請妥善離線保管）：{priv_path}");
    println!("  公鑰檔案：{pub_path}");
    println!("  公鑰 Hex：{pub_hex}");
    Ok(())
}

fn run_sign(args: &[String]) -> Result<(), String> {
    let mut key_path: Option<String> = None;
    let mut in_path: Option<String> = None;
    let mut out_path: Option<String> = None;
    let mut key_id: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--key" if i + 1 < args.len() => {
                key_path = Some(args[i + 1].clone());
                i += 2;
            }
            "--in" if i + 1 < args.len() => {
                in_path = Some(args[i + 1].clone());
                i += 2;
            }
            "--out" if i + 1 < args.len() => {
                out_path = Some(args[i + 1].clone());
                i += 2;
            }
            "--key-id" if i + 1 < args.len() => {
                key_id = Some(args[i + 1].clone());
                i += 2;
            }
            "-h" | "--help" => {
                print_usage();
                return Ok(());
            }
            other => return Err(format!("未知參數：{other}")),
        }
    }

    let key_p = key_path.ok_or_else(|| "缺少必要參數：--key <私鑰檔路徑>".to_string())?;
    let in_p = in_path.ok_or_else(|| "缺少必要參數：--in <原始規則包.json>".to_string())?;
    let out_p = out_path.ok_or_else(|| "缺少必要參數：--out <已簽章規則包.json>".to_string())?;

    let priv_hex = read_text_strip_bom(Path::new(&key_p))?;
    let raw_json = read_text_strip_bom(Path::new(&in_p))?;
    let pkg: Value =
        serde_json::from_str(&raw_json).map_err(|e| format!("解析輸入 JSON 失敗 ({in_p}): {e}"))?;

    let signed_pkg = sign_tailcat_package(&pkg, &priv_hex, key_id.as_deref())?;
    let pretty = serde_json::to_string_pretty(&signed_pkg)
        .map_err(|e| format!("格式化已簽章 JSON 失敗: {e}"))?;

    if let Some(parent) = Path::new(&out_p).parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|e| format!("建立輸出目錄失敗: {e}"))?;
    }
    fs::write(&out_p, format!("{pretty}\n"))
        .map_err(|e| format!("寫入已簽章檔案失敗 ({out_p}): {e}"))?;

    let pub_hex = signed_pkg
        .get("signer_pubkey")
        .and_then(Value::as_str)
        .unwrap_or("");
    println!("已完成 Ed25519 數位簽章：");
    println!("  輸出檔案：{out_p}");
    println!("  簽章公鑰：{pub_hex}");
    Ok(())
}

fn run_verify(args: &[String]) -> Result<(), String> {
    let mut pub_arg: Option<String> = None;
    let mut in_path: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--pub" if i + 1 < args.len() => {
                pub_arg = Some(args[i + 1].clone());
                i += 2;
            }
            "--in" if i + 1 < args.len() => {
                in_path = Some(args[i + 1].clone());
                i += 2;
            }
            "-h" | "--help" => {
                print_usage();
                return Ok(());
            }
            other => return Err(format!("未知參數：{other}")),
        }
    }

    let pub_raw_arg = pub_arg.ok_or_else(|| "缺少必要參數：--pub <公鑰檔路徑或64字元Hex>".to_string())?;
    let in_p = in_path.ok_or_else(|| "缺少必要參數：--in <待驗證規則包.json>".to_string())?;

    let pub_str = if Path::new(&pub_raw_arg).is_file() {
        read_text_strip_bom(Path::new(&pub_raw_arg))?
    } else {
        pub_raw_arg.trim().to_string()
    };
    let pub_norm = normalize_ed25519_pubkey_hex(&pub_str)
        .ok_or_else(|| "公鑰格式無效（須為 64 字元十六進位 Ed25519 公鑰）".to_string())?;

    let raw_json = read_text_strip_bom(Path::new(&in_p))?;
    let pkg: Value =
        serde_json::from_str(&raw_json).map_err(|e| format!("解析輸入 JSON 失敗 ({in_p}): {e}"))?;

    match verify_tailcat_package_signature(&pkg, &[pub_norm]) {
        TailcatSignatureStatus::Verified { key_id, pubkey_hex } => {
            println!("驗證通過（Ed25519 數位簽章合法且公鑰受信任）：");
            println!("  識別碼：{key_id}");
            println!("  公鑰：{pubkey_hex}");
            Ok(())
        }
        TailcatSignatureStatus::Unsigned => {
            Err("驗證失敗：該 Tailcat 規則包未包含數位簽章。".to_string())
        }
        TailcatSignatureStatus::UntrustedKey(pk) => {
            Err(format!("驗證失敗：簽章公鑰 ({pk}) 與指定信任公鑰不符。"))
        }
        TailcatSignatureStatus::Invalid(reason) => {
            Err(format!("驗證失敗：{reason}"))
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || matches!(args[0].as_str(), "-h" | "--help") {
        print_usage();
        return;
    }

    let res = match args[0].as_str() {
        "keygen" => run_keygen(&args[1..]),
        "sign" => run_sign(&args[1..]),
        "verify" => run_verify(&args[1..]),
        other => Err(format!("不支援的子命令：{other}（請執行 --help 查看說明）")),
    };

    if let Err(err) = res {
        eprintln!("錯誤：{err}");
        std::process::exit(1);
    }
}
