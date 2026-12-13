use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn resolve_goldc_bin(manifest_dir: &Path) -> Option<PathBuf> {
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
    if let Some(home) = env::var_os("HOME").or_else(|| env::var_os("USERPROFILE")) {
        let local_goldc = PathBuf::from(home).join(".local").join("bin").join(exe_name);
        if local_goldc.is_file() {
            return Some(local_goldc);
        }
    }
    if let Some(path_var) = env::var_os("PATH") {
        for dir in env::split_paths(&path_var) {
            let candidate = dir.join(exe_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let gold_dir = manifest_dir.join("gold");
    let gen_dir = manifest_dir.join("src").join("generated");

    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=gold");
    println!("cargo:rerun-if-env-changed=GOLDC_BIN");

    if let Ok(entries) = fs::read_dir(&gold_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("gold") {
                println!("cargo:rerun-if-changed={}", p.display());
            }
        }
    }

    if let Some(bin) = resolve_goldc_bin(&manifest_dir) {
        let out = Command::new(&bin)
            .arg("emit-pkg")
            .arg(&gold_dir)
            .arg("-o")
            .arg(&gen_dir)
            .output()
            .unwrap_or_else(|e| panic!("failed to run `{}`: {}", bin.display(), e));
        if !out.status.success() {
            panic!(
                "GOLD package verification/emission failed:\nstdout:\n{}\nstderr:\n{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }
    } else if !gen_dir.join("mod.rs").exists() {
        panic!(
            "goldc binary not found and {} does not exist",
            gen_dir.join("mod.rs").display()
        );
    }
}
