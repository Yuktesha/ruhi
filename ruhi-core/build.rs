// SPDX-License-Identifier: Apache-2.0
// ruhi-core/build.rs — 當 GOLD 編譯器 (`goldc`) 與 stdlib 存在時自動重新產生
// `generated_gold_lm.rs` 與 `generated_gold_tensor_lm.rs`；
// 若於獨立環境（如離線／跨平台 CI）建置，則直接沿用儲存庫內已提交之檔案。

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn find_goldc(manifest_dir: &Path) -> Option<PathBuf> {
    if let Ok(explicit) = env::var("GOLDC_BIN") {
        let p = PathBuf::from(explicit);
        if p.is_file() {
            return Some(p);
        }
    }
    let exe_name = if cfg!(windows) { "goldc.exe" } else { "goldc" };
    let workspace_goldc = manifest_dir
        .join("..")
        .join("..")
        .join("GOLD")
        .join("target")
        .join("release")
        .join(exe_name);
    if workspace_goldc.is_file() {
        return Some(workspace_goldc);
    }
    None
}

fn emit_if_changed(
    goldc_bin: &Path,
    gold_src: &Path,
    out_rs: &Path,
    tmp_rs: &Path,
) {
    if !gold_src.is_file() {
        return;
    }
    let status = Command::new(goldc_bin)
        .arg("emit")
        .arg(gold_src)
        .arg("--lib")
        .arg("-o")
        .arg(tmp_rs)
        .status();

    let Ok(st) = status else {
        return;
    };
    if !st.success() {
        panic!("goldc emit failed for {}", gold_src.display());
    }
    let Ok(new_bytes) = fs::read(tmp_rs) else {
        return;
    };
    let _ = fs::remove_file(tmp_rs);

    let unchanged = fs::read(out_rs)
        .map(|cur| cur == new_bytes)
        .unwrap_or(false);
    if !unchanged {
        fs::write(out_rs, &new_bytes)
            .unwrap_or_else(|e| panic!("failed to update {}: {}", out_rs.display(), e));
    }
}

fn main() {
    let manifest_dir = match env::var_os("CARGO_MANIFEST_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => return,
    };

    let stdlib_dir = manifest_dir
        .join("..")
        .join("..")
        .join("GOLD")
        .join("stdlib");
    let router_dir = manifest_dir.join("src").join("router");

    let pairs = [
        ("gold_lm_core.gold", "generated_gold_lm.rs"),
        ("gold_tensor_lm.gold", "generated_gold_tensor_lm.rs"),
    ];

    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=GOLDC_BIN");
    for (gname, rname) in &pairs {
        println!(
            "cargo:rerun-if-changed={}",
            stdlib_dir.join(gname).display()
        );
        println!(
            "cargo:rerun-if-changed={}",
            router_dir.join(rname).display()
        );
    }

    let Some(goldc_bin) = find_goldc(&manifest_dir) else {
        return;
    };
    let tmp_dir = match env::var_os("OUT_DIR") {
        Some(d) => PathBuf::from(d),
        None => env::temp_dir(),
    };

    for (gname, rname) in &pairs {
        let gpath = stdlib_dir.join(gname);
        let rpath = router_dir.join(rname);
        let tpath = tmp_dir.join(format!("{}.tmp", rname));
        emit_if_changed(&goldc_bin, &gpath, &rpath, &tpath);
    }
}
