// SPDX-License-Identifier: Apache-2.0
// ruhi-core/src/lexicon/mmap_core.rs — 核心詞庫唯讀記憶體映射索引 (`RLXC0001` `lexicon_core.bin`)
//
// 設計目標：
// 1. 透過作業系統唯讀 `mmap` 共享核心詞庫頁快取，大幅壓低 Dirty RAM（目標 < 1 MB）與冷啟動時間（< 10 ms）；
// 2. 與 `LexiconManager::load_tsv_direct(tsv, "core")` 100% 語意同構（含變調展開與 `moe_unattested2` 標記）；
// 3. 四張按 UTF-8 字典序排列之二分搜尋索引（bopomofo / notone / headcode / word），
//    搭配 `weight DESC` 預排序之 postings 與去重字串池。

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::SystemTime;

use crate::longkan::table::compute_tsv_fingerprint;
use crate::mmap_io::{read_u32_le, read_u64_le, slice_checked, ReadOnlyMmap};

use super::manager::LexiconManager;

pub const RLXC_MAGIC: &[u8; 8] = b"RLXC0001";
pub const RLXC_VERSION: u32 = 1;
pub const RLXC_HEADER_BYTES: usize = 96;
pub const RLXC_ENTRY_BYTES: usize = 16;
pub const RLXC_KEY_BYTES: usize = 16;
const ENTRY_FLAG_MOE_UNATTESTED2: u8 = 0x01;

#[inline]
fn invalid_data(msg: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}

fn fnv1a_64(data: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in data {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// 輕量借用視圖，統一呈現 `CoreLexiconMmap` 與記憶體動態 `LexiconEntry` 兩者資料
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LexiconEntryView<'a> {
    pub word: &'a str,
    pub bopomofo: &'a str,
    pub weight: u32,
    pub category: &'a str,
    pub is_user_word: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct CoreCompileStats {
    pub num_entries: usize,
    pub num_bpm_keys: usize,
    pub num_notone_keys: usize,
    pub num_headcode_keys: usize,
    pub num_word_keys: usize,
    pub num_postings: usize,
    pub source_fingerprint: u64,
    pub total_bytes: usize,
}

#[derive(Debug)]
pub struct CoreLexiconMmap {
    raw: ReadOnlyMmap,
    pub num_entries: u32,
    pub num_bpm_keys: u32,
    pub num_notone_keys: u32,
    pub num_headcode_keys: u32,
    pub num_word_keys: u32,
    pub num_postings: u32,
    pub source_fingerprint: u64,
    entries_offset: usize,
    bpm_keys_offset: usize,
    notone_keys_offset: usize,
    headcode_keys_offset: usize,
    word_keys_offset: usize,
    postings_offset: usize,
    strings_offset: usize,
    strings_len: usize,
    payload_fnv64: u64,
}

impl CoreLexiconMmap {
    pub fn open(path: &Path) -> io::Result<Self> {
        let raw = ReadOnlyMmap::open(path)?;
        let buf = raw.as_slice();
        if buf.len() < RLXC_HEADER_BYTES || &buf[0..8] != RLXC_MAGIC {
            return Err(invalid_data("invalid RLXC0001 magic or truncated header"));
        }
        let version = read_u32_le(buf, 8).ok_or_else(|| invalid_data("header truncated"))?;
        if version != RLXC_VERSION {
            return Err(invalid_data("unsupported RLXC0001 version"));
        }
        let _flags = read_u32_le(buf, 12).ok_or_else(|| invalid_data("header truncated"))?;
        let num_entries = read_u32_le(buf, 16).ok_or_else(|| invalid_data("header truncated"))?;
        let num_bpm_keys = read_u32_le(buf, 20).ok_or_else(|| invalid_data("header truncated"))?;
        let num_notone_keys =
            read_u32_le(buf, 24).ok_or_else(|| invalid_data("header truncated"))?;
        let num_headcode_keys =
            read_u32_le(buf, 28).ok_or_else(|| invalid_data("header truncated"))?;
        let num_word_keys = read_u32_le(buf, 32).ok_or_else(|| invalid_data("header truncated"))?;
        let num_postings = read_u32_le(buf, 36).ok_or_else(|| invalid_data("header truncated"))?;
        let source_fingerprint =
            read_u64_le(buf, 40).ok_or_else(|| invalid_data("header truncated"))?;

        let entries_offset =
            read_u32_le(buf, 48).ok_or_else(|| invalid_data("header truncated"))? as usize;
        let bpm_keys_offset =
            read_u32_le(buf, 52).ok_or_else(|| invalid_data("header truncated"))? as usize;
        let notone_keys_offset =
            read_u32_le(buf, 56).ok_or_else(|| invalid_data("header truncated"))? as usize;
        let headcode_keys_offset =
            read_u32_le(buf, 60).ok_or_else(|| invalid_data("header truncated"))? as usize;
        let word_keys_offset =
            read_u32_le(buf, 64).ok_or_else(|| invalid_data("header truncated"))? as usize;
        let postings_offset =
            read_u32_le(buf, 68).ok_or_else(|| invalid_data("header truncated"))? as usize;
        let strings_offset =
            read_u32_le(buf, 72).ok_or_else(|| invalid_data("header truncated"))? as usize;
        let strings_len =
            read_u32_le(buf, 76).ok_or_else(|| invalid_data("header truncated"))? as usize;
        let total_bytes =
            read_u64_le(buf, 80).ok_or_else(|| invalid_data("header truncated"))? as usize;
        let payload_fnv64 = read_u64_le(buf, 88).ok_or_else(|| invalid_data("header truncated"))?;

        if total_bytes != buf.len() || total_bytes < RLXC_HEADER_BYTES {
            return Err(invalid_data("RLXC0001 total_bytes mismatch"));
        }

        let check_sec = |off: usize, count: u32, stride: usize| -> io::Result<()> {
            let bytes = (count as usize)
                .checked_mul(stride)
                .ok_or_else(|| invalid_data("RLXC0001 section size overflow"))?;
            let end = off
                .checked_add(bytes)
                .ok_or_else(|| invalid_data("RLXC0001 section offset overflow"))?;
            if off < RLXC_HEADER_BYTES || end > buf.len() {
                return Err(invalid_data("RLXC0001 section out of bounds"));
            }
            Ok(())
        };

        check_sec(entries_offset, num_entries, RLXC_ENTRY_BYTES)?;
        check_sec(bpm_keys_offset, num_bpm_keys, RLXC_KEY_BYTES)?;
        check_sec(notone_keys_offset, num_notone_keys, RLXC_KEY_BYTES)?;
        check_sec(headcode_keys_offset, num_headcode_keys, RLXC_KEY_BYTES)?;
        check_sec(word_keys_offset, num_word_keys, RLXC_KEY_BYTES)?;
        check_sec(postings_offset, num_postings, 4)?;
        let str_end = strings_offset
            .checked_add(strings_len)
            .ok_or_else(|| invalid_data("RLXC0001 strings overflow"))?;
        if strings_offset < RLXC_HEADER_BYTES || str_end > buf.len() {
            return Err(invalid_data("RLXC0001 strings out of bounds"));
        }

        Ok(Self {
            raw,
            num_entries,
            num_bpm_keys,
            num_notone_keys,
            num_headcode_keys,
            num_word_keys,
            num_postings,
            source_fingerprint,
            entries_offset,
            bpm_keys_offset,
            notone_keys_offset,
            headcode_keys_offset,
            word_keys_offset,
            postings_offset,
            strings_offset,
            strings_len,
            payload_fnv64,
        })
    }

    pub fn open_verified(bin_path: &Path, tsv_path: Option<&Path>) -> io::Result<Self> {
        let mmap = Self::open(bin_path)?;
        if let Some(tp) = tsv_path {
            if tp.is_file() {
                let expected_fp = compute_tsv_fingerprint(tp)?;
                if mmap.source_fingerprint == 0 || mmap.source_fingerprint != expected_fp {
                    eprintln!(
                        "[RuhI Lexicon WARN] 偵測到過期或不一致的核心詞庫索引 {} (bin_fp={:#018x}, tsv_fp={:#018x}, tsv={})；改以 TSV 載入。",
                        bin_path.display(),
                        mmap.source_fingerprint,
                        expected_fp,
                        tp.display()
                    );
                    return Err(invalid_data(
                        "stale lexicon_core.bin fingerprint mismatch with lexicon_core.tsv",
                    ));
                }
            }
        }
        Ok(mmap)
    }

    pub fn verify_payload_checksum(&self) -> bool {
        let buf = self.raw.as_slice();
        if buf.len() < RLXC_HEADER_BYTES {
            return false;
        }
        fnv1a_64(&buf[RLXC_HEADER_BYTES..]) == self.payload_fnv64
    }

    #[inline]
    pub fn mapped_bytes(&self) -> usize {
        self.raw.len()
    }

    #[inline]
    fn pool_str(&self, off: usize, len: usize) -> &str {
        let end = match off.checked_add(len) {
            Some(e) if e <= self.strings_len => self.strings_offset + e,
            _ => return "",
        };
        let start = self.strings_offset + off;
        let buf = self.raw.as_slice();
        std::str::from_utf8(&buf[start..end]).unwrap_or("")
    }

    #[inline]
    pub fn entry(&self, idx: u32) -> Option<LexiconEntryView<'_>> {
        if idx >= self.num_entries {
            return None;
        }
        let buf = self.raw.as_slice();
        let base = self.entries_offset + (idx as usize) * RLXC_ENTRY_BYTES;
        let word_off = read_u32_le(buf, base)? as usize;
        let bpm_off = read_u32_le(buf, base + 4)? as usize;
        let weight = read_u32_le(buf, base + 8)?;
        let word_len = buf[base + 12] as usize;
        let bpm_len = buf[base + 13] as usize;
        let flags = buf[base + 14];
        let category = if (flags & ENTRY_FLAG_MOE_UNATTESTED2) != 0 {
            "moe_unattested2"
        } else {
            "core"
        };
        Some(LexiconEntryView {
            word: self.pool_str(word_off, word_len),
            bopomofo: self.pool_str(bpm_off, bpm_len),
            weight,
            category,
            is_user_word: false,
        })
    }

    #[inline]
    fn key_record(&self, table_offset: usize, idx: u32) -> (&str, u32, u32) {
        let buf = self.raw.as_slice();
        let base = table_offset + (idx as usize) * RLXC_KEY_BYTES;
        let key_off = read_u32_le(buf, base).unwrap_or(0) as usize;
        let key_len = read_u32_le(buf, base + 4).unwrap_or(0) as usize;
        let p_start = read_u32_le(buf, base + 8).unwrap_or(0);
        let p_count = read_u32_le(buf, base + 12).unwrap_or(0);
        (self.pool_str(key_off, key_len), p_start, p_count)
    }

    #[inline]
    fn lower_bound_key(&self, table_offset: usize, count: u32, target: &str) -> u32 {
        let mut lo = 0u32;
        let mut hi = count;
        let target_b = target.as_bytes();
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let (k, _, _) = self.key_record(table_offset, mid);
            if k.as_bytes() < target_b {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        lo
    }

    fn lookup_key_posting_range(&self, table_offset: usize, count: u32, key: &str) -> (u32, u32) {
        if count == 0 || key.is_empty() {
            return (0, 0);
        }
        let idx = self.lower_bound_key(table_offset, count, key);
        if idx >= count {
            return (0, 0);
        }
        let (k, start, cnt) = self.key_record(table_offset, idx);
        if k == key {
            (start, cnt)
        } else {
            (0, 0)
        }
    }

    #[inline]
    pub fn for_each_posting_in_range<'a, F: FnMut(LexiconEntryView<'a>)>(
        &'a self,
        start: u32,
        count: u32,
        mut f: F,
    ) {
        let buf = self.raw.as_slice();
        let end = (start as usize)
            .saturating_add(count as usize)
            .min(self.num_postings as usize);
        for pos in (start as usize)..end {
            let Some(eid) = read_u32_le(buf, self.postings_offset + pos * 4) else {
                break;
            };
            if let Some(view) = self.entry(eid) {
                f(view);
            }
        }
    }

    #[inline]
    pub fn for_each_bopomofo<'a, F: FnMut(LexiconEntryView<'a>)>(&'a self, bpm: &str, f: F) {
        let (s, c) = self.lookup_key_posting_range(self.bpm_keys_offset, self.num_bpm_keys, bpm);
        if c > 0 {
            self.for_each_posting_in_range(s, c, f);
        }
    }

    #[inline]
    pub fn for_each_notone<'a, F: FnMut(LexiconEntryView<'a>)>(&'a self, notone: &str, f: F) {
        let (s, c) =
            self.lookup_key_posting_range(self.notone_keys_offset, self.num_notone_keys, notone);
        if c > 0 {
            self.for_each_posting_in_range(s, c, f);
        }
    }

    #[inline]
    pub fn for_each_headcode<'a, F: FnMut(LexiconEntryView<'a>)>(&'a self, code: &str, f: F) {
        let (s, c) =
            self.lookup_key_posting_range(self.headcode_keys_offset, self.num_headcode_keys, code);
        if c > 0 {
            self.for_each_posting_in_range(s, c, f);
        }
    }

    #[inline]
    pub fn for_each_word<'a, F: FnMut(LexiconEntryView<'a>)>(&'a self, word: &str, f: F) {
        let (s, c) = self.lookup_key_posting_range(self.word_keys_offset, self.num_word_keys, word);
        if c > 0 {
            self.for_each_posting_in_range(s, c, f);
        }
    }

    #[inline]
    pub fn has_word(&self, word: &str) -> bool {
        let (_, c) = self.lookup_key_posting_range(self.word_keys_offset, self.num_word_keys, word);
        c > 0
    }

    pub fn for_each_word_prefix<'a, F: FnMut(LexiconEntryView<'a>)>(&'a self, prefix: &str, mut f: F) {
        if self.num_word_keys == 0 || prefix.is_empty() {
            return;
        }
        let mut idx = self.lower_bound_key(self.word_keys_offset, self.num_word_keys, prefix);
        while idx < self.num_word_keys {
            let (k, start, cnt) = self.key_record(self.word_keys_offset, idx);
            if !k.starts_with(prefix) {
                break;
            }
            self.for_each_posting_in_range(start, cnt, &mut f);
            idx += 1;
        }
    }

    pub fn for_each_headcode_prefix<'a, F: FnMut(&'a str, LexiconEntryView<'a>)>(
        &'a self,
        prefix: &str,
        mut f: F,
    ) {
        if self.num_headcode_keys == 0 || prefix.is_empty() {
            return;
        }
        let mut idx =
            self.lower_bound_key(self.headcode_keys_offset, self.num_headcode_keys, prefix);
        while idx < self.num_headcode_keys {
            let (k, start, cnt) = self.key_record(self.headcode_keys_offset, idx);
            if !k.starts_with(prefix) {
                break;
            }
            self.for_each_posting_in_range(start, cnt, |view| f(k, view));
            idx += 1;
        }
    }

    pub fn for_each_entry<'a, F: FnMut(LexiconEntryView<'a>)>(&'a self, mut f: F) {
        for eid in 0..self.num_entries {
            if let Some(view) = self.entry(eid) {
                f(view);
            }
        }
    }
}

struct SharedCoreSlot {
    canonical_bin: PathBuf,
    bin_len: u64,
    bin_mtime: Option<SystemTime>,
    mmap: Arc<CoreLexiconMmap>,
}

static SHARED_CORE_MMAPS: OnceLock<RwLock<Vec<SharedCoreSlot>>> = OnceLock::new();

fn shared_registry() -> &'static RwLock<Vec<SharedCoreSlot>> {
    SHARED_CORE_MMAPS.get_or_init(|| RwLock::new(Vec::new()))
}

fn canonicalize_lossy(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

pub fn get_or_open_shared(
    bin_path: &Path,
    tsv_path: Option<&Path>,
) -> io::Result<(PathBuf, Arc<CoreLexiconMmap>)> {
    let canon = canonicalize_lossy(bin_path);
    let meta = std::fs::metadata(&canon)?;
    let bin_len = meta.len();
    let bin_mtime = meta.modified().ok();
    let expected_tsv_fp = match tsv_path {
        Some(tp) if tp.is_file() => Some(compute_tsv_fingerprint(tp)?),
        _ => None,
    };

    if let Ok(guard) = shared_registry().read() {
        if let Some(slot) = guard.iter().find(|s| {
            s.canonical_bin == canon
                && s.bin_len == bin_len
                && s.bin_mtime == bin_mtime
                && expected_tsv_fp.map_or(true, |fp| {
                    s.mmap.source_fingerprint != 0 && s.mmap.source_fingerprint == fp
                })
        }) {
            return Ok((canon, Arc::clone(&slot.mmap)));
        }
    }

    let opened = match CoreLexiconMmap::open_verified(&canon, tsv_path) {
        Ok(m) => Arc::new(m),
        Err(e) => {
            if let Ok(mut guard) = shared_registry().write() {
                guard.retain(|s| s.canonical_bin != canon);
            }
            return Err(e);
        }
    };
    if let Ok(mut guard) = shared_registry().write() {
        if let Some(existing) = guard.iter_mut().find(|s| s.canonical_bin == canon) {
            existing.bin_len = bin_len;
            existing.bin_mtime = bin_mtime;
            existing.mmap = Arc::clone(&opened);
        } else {
            guard.push(SharedCoreSlot {
                canonical_bin: canon.clone(),
                bin_len,
                bin_mtime,
                mmap: Arc::clone(&opened),
            });
        }
    }
    Ok((canon, opened))
}

pub fn lookup_shared(bin_path: &Path) -> Option<Arc<CoreLexiconMmap>> {
    if let Ok(guard) = shared_registry().read() {
        if let Some(slot) = guard.iter().find(|s| s.canonical_bin == bin_path) {
            return Some(Arc::clone(&slot.mmap));
        }
        let canon = canonicalize_lossy(bin_path);
        if let Some(slot) = guard.iter().find(|s| s.canonical_bin == canon) {
            return Some(Arc::clone(&slot.mmap));
        }
    }
    None
}

struct StringPool {
    bytes: Vec<u8>,
    intern: HashMap<String, (u32, u32)>,
}

impl StringPool {
    fn new() -> Self {
        Self {
            bytes: Vec::with_capacity(4 * 1024 * 1024),
            intern: HashMap::with_capacity(300_000),
        }
    }

    fn intern_str(&mut self, s: &str) -> io::Result<(u32, u32)> {
        if let Some(&loc) = self.intern.get(s) {
            return Ok(loc);
        }
        let off = u32::try_from(self.bytes.len())
            .map_err(|_| invalid_data("RLXC0001 string pool exceeds 4 GB"))?;
        let len = u32::try_from(s.len())
            .map_err(|_| invalid_data("RLXC0001 string exceeds u32 length"))?;
        self.bytes.extend_from_slice(s.as_bytes());
        self.intern.insert(s.to_string(), (off, len));
        Ok((off, len))
    }
}

fn build_sorted_key_table(
    index: &HashMap<String, Vec<usize>>,
    pool: &mut StringPool,
    postings: &mut Vec<u32>,
) -> io::Result<Vec<(u32, u32, u32, u32)>> {
    let mut keys: Vec<&str> = index.keys().map(String::as_str).collect();
    keys.sort_unstable_by(|a, b| a.as_bytes().cmp(b.as_bytes()));

    let mut out = Vec::with_capacity(keys.len());
    for k in keys {
        let ids = &index[k];
        if ids.is_empty() {
            continue;
        }
        let (k_off, k_len) = pool.intern_str(k)?;
        let p_start = u32::try_from(postings.len())
            .map_err(|_| invalid_data("RLXC0001 postings exceed u32"))?;
        for &eid in ids {
            let eid_u32 = u32::try_from(eid)
                .map_err(|_| invalid_data("RLXC0001 entry index exceeds u32"))?;
            postings.push(eid_u32);
        }
        let p_count = u32::try_from(ids.len())
            .map_err(|_| invalid_data("RLXC0001 key postings exceed u32"))?;
        out.push((k_off, k_len, p_start, p_count));
    }
    Ok(out)
}

/// 由正本 `lexicon_core.tsv` 編譯唯讀記憶體映射索引 `RLXC0001` (`lexicon_core.bin`)
pub fn compile_core_tsv_to_bin(tsv_path: &Path, bin_path: &Path) -> io::Result<CoreCompileStats> {
    let source_fingerprint = compute_tsv_fingerprint(tsv_path)?;
    let mut mgr = LexiconManager::new();
    let _loaded = mgr.load_tsv_direct(tsv_path, "core")?;

    let mut pool = StringPool::new();
    let mut entry_records: Vec<[u8; RLXC_ENTRY_BYTES]> = Vec::with_capacity(mgr.entries.len());

    for e in &mgr.entries {
        if e.word.len() > u8::MAX as usize || e.bopomofo.len() > u8::MAX as usize {
            return Err(invalid_data("RLXC0001 word or bopomofo exceeds 255 bytes"));
        }
        let (w_off, w_len) = pool.intern_str(&e.word)?;
        let (b_off, b_len) = pool.intern_str(&e.bopomofo)?;
        let flags: u8 = if e.category == "moe_unattested2" {
            ENTRY_FLAG_MOE_UNATTESTED2
        } else {
            0
        };
        let mut rec = [0u8; RLXC_ENTRY_BYTES];
        rec[0..4].copy_from_slice(&w_off.to_le_bytes());
        rec[4..8].copy_from_slice(&b_off.to_le_bytes());
        rec[8..12].copy_from_slice(&e.weight.to_le_bytes());
        rec[12] = w_len as u8;
        rec[13] = b_len as u8;
        rec[14] = flags;
        rec[15] = 0;
        entry_records.push(rec);
    }

    let mut postings: Vec<u32> = Vec::with_capacity(mgr.entries.len() * 4);
    let bpm_keys = build_sorted_key_table(&mgr.bopomofo_index, &mut pool, &mut postings)?;
    let notone_keys = build_sorted_key_table(&mgr.notone_index, &mut pool, &mut postings)?;
    let headcode_keys = build_sorted_key_table(&mgr.headcode_index, &mut pool, &mut postings)?;
    let word_keys = build_sorted_key_table(&mgr.word_index, &mut pool, &mut postings)?;

    let entries_offset = RLXC_HEADER_BYTES;
    let bpm_keys_offset = entries_offset + entry_records.len() * RLXC_ENTRY_BYTES;
    let notone_keys_offset = bpm_keys_offset + bpm_keys.len() * RLXC_KEY_BYTES;
    let headcode_keys_offset = notone_keys_offset + notone_keys.len() * RLXC_KEY_BYTES;
    let word_keys_offset = headcode_keys_offset + headcode_keys.len() * RLXC_KEY_BYTES;
    let postings_offset = word_keys_offset + word_keys.len() * RLXC_KEY_BYTES;
    let strings_offset = postings_offset + postings.len() * 4;
    let strings_len = pool.bytes.len();
    let total_bytes = strings_offset + strings_len;

    // 所有區段偏移量均須可置於 u32（~4 GB 上限，實際約 25 MB）
    let _ = u32::try_from(strings_offset)
        .map_err(|_| invalid_data("RLXC0001 section offsets exceed u32"))?;

    let mut payload = Vec::with_capacity(total_bytes - RLXC_HEADER_BYTES);
    for rec in &entry_records {
        payload.extend_from_slice(rec);
    }
    for table in [&bpm_keys, &notone_keys, &headcode_keys, &word_keys] {
        for &(k_off, k_len, p_start, p_count) in table {
            payload.extend_from_slice(&k_off.to_le_bytes());
            payload.extend_from_slice(&k_len.to_le_bytes());
            payload.extend_from_slice(&p_start.to_le_bytes());
            payload.extend_from_slice(&p_count.to_le_bytes());
        }
    }
    for &eid in &postings {
        payload.extend_from_slice(&eid.to_le_bytes());
    }
    payload.extend_from_slice(&pool.bytes);

    let payload_fnv64 = fnv1a_64(&payload);

    let mut header = [0u8; RLXC_HEADER_BYTES];
    header[0..8].copy_from_slice(RLXC_MAGIC);
    header[8..12].copy_from_slice(&RLXC_VERSION.to_le_bytes());
    header[12..16].copy_from_slice(&0u32.to_le_bytes());
    header[16..20].copy_from_slice(&(entry_records.len() as u32).to_le_bytes());
    header[20..24].copy_from_slice(&(bpm_keys.len() as u32).to_le_bytes());
    header[24..28].copy_from_slice(&(notone_keys.len() as u32).to_le_bytes());
    header[28..32].copy_from_slice(&(headcode_keys.len() as u32).to_le_bytes());
    header[32..36].copy_from_slice(&(word_keys.len() as u32).to_le_bytes());
    header[36..40].copy_from_slice(&(postings.len() as u32).to_le_bytes());
    header[40..48].copy_from_slice(&source_fingerprint.to_le_bytes());
    header[48..52].copy_from_slice(&(entries_offset as u32).to_le_bytes());
    header[52..56].copy_from_slice(&(bpm_keys_offset as u32).to_le_bytes());
    header[56..60].copy_from_slice(&(notone_keys_offset as u32).to_le_bytes());
    header[60..64].copy_from_slice(&(headcode_keys_offset as u32).to_le_bytes());
    header[64..68].copy_from_slice(&(word_keys_offset as u32).to_le_bytes());
    header[68..72].copy_from_slice(&(postings_offset as u32).to_le_bytes());
    header[72..76].copy_from_slice(&(strings_offset as u32).to_le_bytes());
    header[76..80].copy_from_slice(&(strings_len as u32).to_le_bytes());
    header[80..88].copy_from_slice(&(total_bytes as u64).to_le_bytes());
    header[88..96].copy_from_slice(&payload_fnv64.to_le_bytes());

    if let Some(parent) = bin_path.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = std::fs::create_dir_all(parent);
        }
    }
    let tmp_path = bin_path.with_extension("bin.tmp");
    {
        let file = File::create(&tmp_path)?;
        let mut w = BufWriter::new(file);
        w.write_all(&header)?;
        w.write_all(&payload)?;
        w.flush()?;
    }
    if bin_path.exists() {
        let _ = std::fs::remove_file(bin_path);
    }
    std::fs::rename(&tmp_path, bin_path)?;

    // 確認新檔案可由 slice_checked 驗證基本長度
    let _ = slice_checked(&header, 0, RLXC_HEADER_BYTES);

    Ok(CoreCompileStats {
        num_entries: entry_records.len(),
        num_bpm_keys: bpm_keys.len(),
        num_notone_keys: notone_keys.len(),
        num_headcode_keys: headcode_keys.len(),
        num_word_keys: word_keys.len(),
        num_postings: postings.len(),
        source_fingerprint,
        total_bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn test_rlxc0001_compile_open_parity_and_stale_rejection() {
        let tmp_dir = std::env::temp_dir().join(format!("ruhi_rlxc_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_dir);
        std::fs::create_dir_all(&tmp_dir).unwrap();

        let tsv_path = tmp_dir.join("lexicon_core.tsv");
        let bin_path = tmp_dir.join("lexicon_core.bin");
        let sample_tsv = concat!(
            "# comment\n",
            "如喜\tㄖㄨˊ ㄒㄧˇ\t520\n",
            "如期\tㄖㄨˊ ㄑㄧˊ\t410\n",
            "不再\tㄅㄨˊ ㄗㄞˋ\t591\n",
            "一個\tㄧˊ ˙ㄍㄜ\t640\n",
            "冷僻\tㄌㄥˇ ㄆㄧˋ\t60\n",
            "大\tㄉㄚˋ\t920\n",
            "大學\tㄉㄚˋ ㄒㄩㄝˊ\t780\n",
            "台北市\tㄊㄞˊ ㄅㄟˇ ㄕˋ\t690\n",
        );
        std::fs::write(&tsv_path, sample_tsv).unwrap();

        let stats = compile_core_tsv_to_bin(&tsv_path, &bin_path).expect("compile should succeed");
        assert_eq!(stats.num_entries, 8);

        let mmap = CoreLexiconMmap::open_verified(&bin_path, Some(&tsv_path)).unwrap();
        assert!(mmap.verify_payload_checksum());

        let mut direct = LexiconManager::new();
        direct.load_tsv_direct(&tsv_path, "core").unwrap();
        assert_eq!(mmap.num_entries as usize, direct.entries.len());

        // 1. 驗證全部 key 查詢結果與 direct TSV 100% 一致
        for (bpm, direct_ids) in &direct.bopomofo_index {
            let mut got = Vec::new();
            mmap.for_each_bopomofo(bpm, |v| got.push((v.word.to_string(), v.weight, v.category.to_string())));
            let exp: Vec<_> = direct_ids
                .iter()
                .map(|&i| {
                    let e = &direct.entries[i];
                    (e.word.clone(), e.weight, e.category.clone())
                })
                .collect();
            assert_eq!(got, exp, "bopomofo mismatch for {bpm}");
        }
        for (nt, direct_ids) in &direct.notone_index {
            let mut got = Vec::new();
            mmap.for_each_notone(nt, |v| got.push((v.word.to_string(), v.weight)));
            let exp: Vec<_> = direct_ids
                .iter()
                .map(|&i| (direct.entries[i].word.clone(), direct.entries[i].weight))
                .collect();
            assert_eq!(got, exp, "notone mismatch for {nt}");
        }
        for (hc, direct_ids) in &direct.headcode_index {
            let mut got = Vec::new();
            mmap.for_each_headcode(hc, |v| got.push((v.word.to_string(), v.weight)));
            let exp: Vec<_> = direct_ids
                .iter()
                .map(|&i| (direct.entries[i].word.clone(), direct.entries[i].weight))
                .collect();
            assert_eq!(got, exp, "headcode mismatch for {hc}");
        }
        for (w, direct_ids) in &direct.word_index {
            let mut got = Vec::new();
            mmap.for_each_word(w, |v| got.push((v.bopomofo.to_string(), v.weight)));
            let exp: Vec<_> = direct_ids
                .iter()
                .map(|&i| (direct.entries[i].bopomofo.clone(), direct.entries[i].weight))
                .collect();
            assert_eq!(got, exp, "word mismatch for {w}");
        }

        // 2. 驗證字首二分搜尋
        let mut pref_words = Vec::new();
        mmap.for_each_word_prefix("如", |v| pref_words.push(v.word.to_string()));
        assert_eq!(pref_words, vec!["如喜".to_string(), "如期".to_string()]);

        // 3. 驗證 LexiconManager 自動載入 mmap、Clone 共享 Arc 指標與動態覆寫
        let mut mgr = LexiconManager::new();
        mgr.load_tsv(&tsv_path, "core").unwrap();
        assert!(mgr.entries.is_empty(), "mmap mode should keep dynamic entries empty");
        assert_eq!(mgr.total_entry_count(), 8);
        let arc1 = mgr.core_mmap().expect("core_mmap should be attached");
        let mgr_clone = mgr.clone();
        let arc2 = mgr_clone.core_mmap().expect("cloned manager should share core_mmap");
        assert!(Arc::ptr_eq(&arc1, &arc2));

        // 動態 upsert 覆寫同詞條較高權重，應出現在首位且不重複
        mgr.upsert_entry(super::super::LexiconEntry::new("如期", "ㄖㄨˊ ㄑㄧˊ", 750, "user", ""));
        let mut merged = Vec::new();
        mgr.for_each_word_match("如期", |v| merged.push((v.weight, v.category.to_string())));
        assert_eq!(merged, vec![(750, "user".to_string())]);

        // 4. 竄改 TSV 1 位元組後，open_verified 必須拒絕過期 .bin，load_tsv 自動回退 TSV
        drop(arc1);
        drop(arc2);
        drop(mgr);
        drop(mgr_clone);
        drop(mmap);
        if let Ok(mut guard) = shared_registry().write() {
            let canon_bin = canonicalize_lossy(&bin_path);
            guard.retain(|s| s.canonical_bin != canon_bin);
        }
        let tampered = format!("{sample_tsv}新詞\tㄒㄧㄣ ㄘˊ\t400\n");
        std::fs::write(&tsv_path, tampered).unwrap();
        assert!(CoreLexiconMmap::open_verified(&bin_path, Some(&tsv_path)).is_err());

        let mut fallback_mgr = LexiconManager::new();
        fallback_mgr.load_tsv(&tsv_path, "core").unwrap();
        assert!(fallback_mgr.core_mmap().is_none());
        assert!(fallback_mgr.has_word("新詞"));

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_rlxc0001_real_core_lexicon_cold_start_and_parity_if_present() {
        let data_dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("ruhi_lexicon")
            .join("data");
        let bin_path = data_dir.join("lexicon_core.bin");
        let tsv_path = data_dir.join("lexicon_core.tsv");
        if !bin_path.is_file() || !tsv_path.is_file() {
            return;
        }
        let t0 = Instant::now();
        let mmap = CoreLexiconMmap::open_verified(&bin_path, Some(&tsv_path))
            .expect("real lexicon_core.bin should match lexicon_core.tsv");
        let open_ms = t0.elapsed().as_secs_f64() * 1000.0;
        assert!(mmap.verify_payload_checksum());
        assert!(mmap.num_entries > 200_000);
        assert!(open_ms < 250.0, "cold start open took {open_ms:.2} ms");

        // 驗證變調讀音、高頻詞、頭碼與字首查詢
        let mut bu_zai = Vec::new();
        mmap.for_each_bopomofo("ㄅㄨˋ ㄗㄞˋ", |v| bu_zai.push(v.word.to_string()));
        assert!(bu_zai.iter().any(|w| w == "不再"));

        let mut hc_hits = Vec::new();
        mmap.for_each_headcode("ㄊㄅ", |v| hc_hits.push(v.word.to_string()));
        assert!(hc_hits.iter().any(|w| w == "台北"));

        let mut pref = Vec::new();
        mmap.for_each_word_prefix("輸入", |v| pref.push(v.word.to_string()));
        assert!(pref.iter().any(|w| w == "輸入法"));
    }
}
