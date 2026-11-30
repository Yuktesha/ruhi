// SPDX-License-Identifier: Apache-2.0
// ruhi-core/src/bin/ruhi_lexbin.rs — 核心詞庫 TSV → RLXC0001 唯讀記憶體映射檔獨立轉換工具
//
// 用法：
//   cargo run --release --bin ruhi_lexbin -- [ruhi_lexicon/data/lexicon_core.tsv] [ruhi_lexicon/data/lexicon_core.bin] [--verify]
// 完全不依賴 Python，任何人複製儲存庫後皆可由正本 lexicon_core.tsv 一鍵產出含指紋與 FNV-64 校驗碼之 lexicon_core.bin。

use ruhi::lexicon::mmap_core::{compile_core_tsv_to_bin, CoreLexiconMmap};
use std::path::{Path, PathBuf};
use std::time::Instant;

fn resolve_default_tsv() -> PathBuf {
    let candidates = [
        PathBuf::from("ruhi_lexicon/data/lexicon_core.tsv"),
        PathBuf::from("../ruhi_lexicon/data/lexicon_core.tsv"),
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../ruhi_lexicon/data/lexicon_core.tsv"),
    ];
    for c in &candidates {
        if c.is_file() {
            return c.clone();
        }
    }
    candidates[0].clone()
}

fn main() {
    let mut verify = false;
    let mut positional: Vec<String> = Vec::new();
    for arg in std::env::args().skip(1) {
        if arg == "--verify" {
            verify = true;
        } else if arg == "--help" || arg == "-h" {
            println!(
                "用法：ruhi_lexbin [lexicon_core.tsv] [lexicon_core.bin] [--verify]"
            );
            return;
        } else {
            positional.push(arg);
        }
    }

    let tsv_path = if let Some(first) = positional.first() {
        PathBuf::from(first)
    } else {
        resolve_default_tsv()
    };

    if !tsv_path.is_file() {
        eprintln!(
            "[錯誤] 找不到來源核心詞庫 TSV：{}",
            tsv_path.display()
        );
        std::process::exit(1);
    }

    let bin_path = if let Some(second) = positional.get(1) {
        PathBuf::from(second)
    } else {
        tsv_path.with_extension("bin")
    };

    let t0 = Instant::now();
    let stats = match compile_core_tsv_to_bin(Path::new(&tsv_path), Path::new(&bin_path)) {
        Ok(s) => s,
        Err(e) => {
            eprintln!(
                "[錯誤] 轉換 {} -> {} 失敗：{}",
                tsv_path.display(),
                bin_path.display(),
                e
            );
            std::process::exit(1);
        }
    };
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let size_mb = stats.total_bytes as f64 / (1024.0 * 1024.0);

    println!(
        "[ruhi_lexbin] 轉換完成：{} 筆詞條 (bpm_keys={}, notone_keys={}, headcode_keys={}, word_keys={}, postings={}) -> {} ({:.2} MB, tsv_fp={:#018x}, {:.1} ms)",
        stats.num_entries,
        stats.num_bpm_keys,
        stats.num_notone_keys,
        stats.num_headcode_keys,
        stats.num_word_keys,
        stats.num_postings,
        bin_path.display(),
        size_mb,
        stats.source_fingerprint,
        elapsed_ms
    );

    if verify {
        let t1 = Instant::now();
        let mmap = match CoreLexiconMmap::open_verified(&bin_path, Some(&tsv_path)) {
            Ok(m) => m,
            Err(e) => {
                eprintln!("[錯誤] 驗證開啟 {} 失敗：{}", bin_path.display(), e);
                std::process::exit(1);
            }
        };
        if !mmap.verify_payload_checksum() {
            eprintln!("[錯誤] {} FNV-64 負載校驗失敗", bin_path.display());
            std::process::exit(1);
        }
        let verify_ms = t1.elapsed().as_secs_f64() * 1000.0;
        println!(
            "[ruhi_lexbin] 驗證通過：mapped_bytes={}, num_entries={}, checksum=OK ({:.2} ms)",
            mmap.mapped_bytes(),
            mmap.num_entries,
            verify_ms
        );
    }
}
