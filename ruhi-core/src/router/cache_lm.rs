// SPDX-License-Identifier: Apache-2.0
// ruhi-core/src/router/cache_lm.rs — 局部上下文線上學習快取語言模型 (`Contextual Cache LM`)
//
// 僅記錄具左右語境錨定之三元 (`left_ch, word, right_ch`) 與二元 (`left_ch, word` / `word, right_ch`)
// 個人選擇強化與誤選短期負向懲罰，絕不改動全域無上下文單字先驗權重；採用唯讀快照共享與時間衰減機制，
// 且以外部 `OnceLock` 旁表索引 `TransitionEngine` 位址，嚴格維持 `RuhiEngine` / `RuhiTextService` 二進位佈局不變。

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use super::lattice::LatticeNode;

/// 正向個人選擇強化半衰期：30 天
pub const HALF_LIFE_POS_SECS: f64 = 30.0 * 86_400.0;
/// 被拒錯誤路徑短期負向懲罰半衰期：7 天
pub const HALF_LIFE_NEG_SECS: f64 = 7.0 * 86_400.0;

const TRIGRAM_POS_DELTA: f64 = 10.0;
const TRIGRAM_POS_CAP: f64 = 16.0;
const TRIGRAM_NEG_DELTA: f64 = -8.0;
const TRIGRAM_NEG_CAP: f64 = -14.0;

const SPAN_TRIGRAM_POS_DELTA: f64 = 6.0;
const SPAN_BIGRAM_POS_DELTA: f64 = 2.5;

const BIGRAM_POS_DELTA: f64 = 4.0;
const BIGRAM_POS_CAP: f64 = 8.0;
const BIGRAM_NEG_DELTA: f64 = -3.0;
const BIGRAM_NEG_CAP: f64 = -6.0;

const BIGRAM2_POS_DELTA: f64 = 6.0;
const BIGRAM2_POS_CAP: f64 = 10.0;
const BIGRAM2_NEG_DELTA: f64 = -5.0;
const BIGRAM2_NEG_CAP: f64 = -9.0;

const PAIR_POS_DELTA: f64 = 5.5;
const PAIR_POS_CAP: f64 = 10.0;
const PAIR_NEG_CAP: f64 = -10.0;

const EDGE_TOTAL_CLAMP: f64 = 24.0;
const SENTENCE_TOTAL_CLAMP: f64 = 32.0;
const MAX_ENTRIES_PER_TABLE: usize = 2048;
const MAX_RECENT_WORDS: usize = 256;
const MAX_RECENT_CANDIDATES: usize = 512;
const RECENT_WORD_HALF_LIFE_SECS: f64 = 7.0 * 86_400.0;
const PASSIVE_RECENT_WORD_HALF_LIFE_SECS: f64 = 15.0 * 60.0;
const RECENT_WORD_MIN_EMIT_SCORE: f64 = 900.0;
const PRUNE_MIN_ABS_STRENGTH: f64 = 0.25;
const RELOAD_THROTTLE_SECS: u64 = 2;
const COMPETITIVE_RIGHT_MIN_WEIGHT: u32 = 100;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CacheEntry {
    pub strength: f32,
    pub last_ts: u64,
    pub hits: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentWordEntry {
    pub bpm_hc: String,
    pub hsu_hc: String,
    pub last_ts: u64,
    pub hits: u32,
    pub explicit: bool,
}

#[derive(Debug, Clone, Default)]
struct CacheLmTables {
    trigrams: HashMap<(String, String, String), CacheEntry>,
    left_bigrams: HashMap<(String, String), CacheEntry>,
    right_bigrams: HashMap<(String, String), CacheEntry>,
    left_bigrams2: HashMap<(String, String), CacheEntry>,
    right_bigrams2: HashMap<(String, String), CacheEntry>,
    explicit_pairs: HashMap<(String, String), CacheEntry>,
    known_words: HashSet<String>,
    pair_words: HashSet<String>,
    recent_words: HashMap<String, RecentWordEntry>,
    recent_candidates: HashMap<String, CacheEntry>,
}

#[derive(Debug, Clone)]
pub struct CacheLmSnapshot {
    tables: Arc<CacheLmTables>,
    now_secs: u64,
}

#[derive(Debug, Default)]
pub struct ContextualCacheLm {
    tables: CacheLmTables,
    snapshot: Arc<CacheLmTables>,
    file_path: Option<PathBuf>,
    last_mtime: Option<SystemTime>,
    last_check: Option<Instant>,
    dirty: bool,
}

static CACHE_LM_STORE: OnceLock<RwLock<HashMap<usize, ContextualCacheLm>>> = OnceLock::new();

#[inline]
fn store() -> &'static RwLock<HashMap<usize, ContextualCacheLm>> {
    CACHE_LM_STORE.get_or_init(|| RwLock::new(HashMap::new()))
}

#[inline]
pub fn current_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[inline]
fn is_cjk_char(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}')
}

#[inline]
pub fn last_cjk_char(s: &str) -> String {
    s.chars()
        .rev()
        .find(|&c| is_cjk_char(c))
        .map(|c| c.to_string())
        .unwrap_or_default()
}

#[inline]
pub fn first_cjk_char(s: &str) -> String {
    s.chars()
        .find(|&c| is_cjk_char(c))
        .map(|c| c.to_string())
        .unwrap_or_default()
}

#[inline]
pub fn last_two_cjk_chars(s: &str) -> String {
    let mut rev: Vec<char> = s.chars().rev().filter(|&c| is_cjk_char(c)).take(2).collect();
    if rev.len() < 2 {
        return String::new();
    }
    rev.reverse();
    rev.into_iter().collect()
}

#[inline]
pub fn first_two_cjk_chars(s: &str) -> String {
    let chars: Vec<char> = s.chars().filter(|&c| is_cjk_char(c)).take(2).collect();
    if chars.len() < 2 {
        return String::new();
    }
    chars.into_iter().collect()
}

#[inline]
pub fn is_valid_pair_word(s: &str) -> bool {
    let mut cnt = 0usize;
    for c in s.chars() {
        if !is_cjk_char(c) {
            return false;
        }
        cnt += 1;
        if cnt > 4 {
            return false;
        }
    }
    cnt >= 2
}

#[inline]
pub fn is_valid_cjk_word(s: &str) -> bool {
    let mut cnt = 0usize;
    for c in s.chars() {
        if !is_cjk_char(c) {
            return false;
        }
        cnt += 1;
        if cnt > 4 {
            return false;
        }
    }
    cnt >= 1
}

#[inline]
pub fn is_valid_recent_cjk_word(s: &str) -> bool {
    let mut cnt = 0usize;
    for c in s.chars() {
        if !is_cjk_char(c) {
            return false;
        }
        cnt += 1;
        if cnt > 6 {
            return false;
        }
    }
    cnt >= 2
}

/// 計算帶時間指數衰減之目前強化／懲罰分值
#[inline]
pub fn decayed_strength(entry: &CacheEntry, now_secs: u64) -> f64 {
    let dt = now_secs.saturating_sub(entry.last_ts) as f64;
    let half_life = if entry.strength >= 0.0 {
        HALF_LIFE_POS_SECS
    } else {
        HALF_LIFE_NEG_SECS
    };
    (entry.strength as f64) * (0.5_f64).powf(dt / half_life)
}

fn apply_delta<K>(
    map: &mut HashMap<K, CacheEntry>,
    key: K,
    delta: f64,
    pos_cap: f64,
    neg_cap: f64,
    now_secs: u64,
) where
    K: Eq + std::hash::Hash,
{
    let entry = map.entry(key).or_insert(CacheEntry {
        strength: 0.0,
        last_ts: now_secs,
        hits: 0,
    });
    let cur = decayed_strength(entry, now_secs);
    let base = if (cur > 0.0 && delta < 0.0) || (cur < 0.0 && delta > 0.0) {
        0.0
    } else {
        cur
    };
    let updated = (base + delta).clamp(neg_cap, pos_cap) as f32;
    entry.strength = updated;
    entry.last_ts = now_secs;
    entry.hits = entry.hits.saturating_add(1);
}

fn prune_table<K, F>(map: &mut HashMap<K, CacheEntry>, now_secs: u64, key_of: F)
where
    K: Eq + std::hash::Hash + Clone,
    F: Fn(&K) -> String,
{
    let _ = &key_of;
    if map.len() <= MAX_ENTRIES_PER_TABLE {
        return;
    }
    map.retain(|_, v| decayed_strength(v, now_secs).abs() >= PRUNE_MIN_ABS_STRENGTH);
    if map.len() <= MAX_ENTRIES_PER_TABLE {
        return;
    }
    let mut ranked: Vec<(K, f64)> = map
        .iter()
        .map(|(k, v)| (k.clone(), decayed_strength(v, now_secs).abs()))
        .collect();
    ranked.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    ranked.truncate(MAX_ENTRIES_PER_TABLE);
    let keep: HashMap<K, CacheEntry> = ranked
        .into_iter()
        .filter_map(|(k, _)| map.get(&k).copied().map(|v| (k, v)))
        .collect();
    *map = keep;
}

impl ContextualCacheLm {
    fn rebuild_known_words_and_snapshot(&mut self, now_secs: u64) {
        prune_table(&mut self.tables.trigrams, now_secs, |k| k.1.clone());
        prune_table(&mut self.tables.left_bigrams, now_secs, |k| k.1.clone());
        prune_table(&mut self.tables.right_bigrams, now_secs, |k| k.0.clone());
        prune_table(&mut self.tables.left_bigrams2, now_secs, |k| k.1.clone());
        prune_table(&mut self.tables.right_bigrams2, now_secs, |k| k.0.clone());
        prune_table(&mut self.tables.explicit_pairs, now_secs, |k| k.1.clone());

        self.tables.known_words.clear();
        self.tables.pair_words.clear();
        for (_, w, _) in self.tables.trigrams.keys() {
            self.tables.known_words.insert(w.clone());
        }
        for (_, w) in self.tables.left_bigrams.keys() {
            self.tables.known_words.insert(w.clone());
        }
        for (w, _) in self.tables.right_bigrams.keys() {
            self.tables.known_words.insert(w.clone());
        }
        for (_, w) in self.tables.left_bigrams2.keys() {
            self.tables.known_words.insert(w.clone());
        }
        for (w, _) in self.tables.right_bigrams2.keys() {
            self.tables.known_words.insert(w.clone());
        }
        for (rej, acc) in self.tables.explicit_pairs.keys() {
            self.tables.known_words.insert(rej.clone());
            self.tables.known_words.insert(acc.clone());
            self.tables.pair_words.insert(rej.clone());
            self.tables.pair_words.insert(acc.clone());
        }
        if self.tables.recent_words.len() > MAX_RECENT_WORDS {
            let mut ranked: Vec<(String, f64, u64)> = self
                .tables
                .recent_words
                .iter()
                .map(|(w, e)| {
                    let dt = now_secs.saturating_sub(e.last_ts) as f64;
                    let hl = if e.explicit {
                        RECENT_WORD_HALF_LIFE_SECS
                    } else {
                        PASSIVE_RECENT_WORD_HALF_LIFE_SECS
                    };
                    let tier = if e.explicit { 10.0 } else { 1.0 };
                    let score = tier
                        * (1.0 + (e.hits.min(20) as f64) * 0.05)
                        * 0.5_f64.powf(dt / hl);
                    (w.clone(), score, e.last_ts)
                })
                .collect();
            ranked.sort_by(|a, b| {
                b.1.partial_cmp(&a.1)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| b.2.cmp(&a.2))
            });
            ranked.truncate(MAX_RECENT_WORDS);
            let keep: HashMap<String, RecentWordEntry> = ranked
                .into_iter()
                .filter_map(|(w, _, _)| self.tables.recent_words.get(&w).cloned().map(|e| (w, e)))
                .collect();
            self.tables.recent_words = keep;
        }
        if self.tables.recent_candidates.len() > MAX_RECENT_CANDIDATES {
            let mut ranked: Vec<(String, f64, u64)> = self
                .tables
                .recent_candidates
                .iter()
                .map(|(w, e)| {
                    let dt = now_secs.saturating_sub(e.last_ts) as f64;
                    let score = (e.strength as f64).max(0.0)
                        * 0.5_f64.powf(dt / RECENT_WORD_HALF_LIFE_SECS);
                    (w.clone(), score, e.last_ts)
                })
                .collect();
            ranked.sort_by(|a, b| {
                b.1.partial_cmp(&a.1)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| b.2.cmp(&a.2))
            });
            ranked.truncate(MAX_RECENT_CANDIDATES);
            let keep: HashMap<String, CacheEntry> = ranked
                .into_iter()
                .filter_map(|(w, _, _)| self.tables.recent_candidates.get(&w).copied().map(|e| (w, e)))
                .collect();
            self.tables.recent_candidates = keep;
        }
        self.snapshot = Arc::new(self.tables.clone());
    }

    fn record_pair_with_deltas(
        &mut self,
        left_ch: &str,
        word: &str,
        right_ch: &str,
        tri_delta: f64,
        bi_delta: f64,
        now_secs: u64,
    ) {
        if !is_valid_cjk_word(word) || (left_ch.is_empty() && right_ch.is_empty()) {
            return;
        }
        apply_delta(
            &mut self.tables.trigrams,
            (left_ch.to_string(), word.to_string(), right_ch.to_string()),
            tri_delta,
            TRIGRAM_POS_CAP,
            TRIGRAM_NEG_CAP,
            now_secs,
        );
        if !left_ch.is_empty() {
            apply_delta(
                &mut self.tables.left_bigrams,
                (left_ch.to_string(), word.to_string()),
                bi_delta,
                BIGRAM_POS_CAP,
                BIGRAM_NEG_CAP,
                now_secs,
            );
        }
        if !right_ch.is_empty() {
            apply_delta(
                &mut self.tables.right_bigrams,
                (word.to_string(), right_ch.to_string()),
                bi_delta,
                BIGRAM_POS_CAP,
                BIGRAM_NEG_CAP,
                now_secs,
            );
        }
    }

    fn record_context2_with_deltas(
        &mut self,
        left2: &str,
        word: &str,
        right2: &str,
        delta: f64,
        now_secs: u64,
    ) {
        if !is_valid_cjk_word(word) {
            return;
        }
        if left2.chars().count() == 2 {
            apply_delta(
                &mut self.tables.left_bigrams2,
                (left2.to_string(), word.to_string()),
                delta,
                BIGRAM2_POS_CAP,
                BIGRAM2_NEG_CAP,
                now_secs,
            );
        }
        if right2.chars().count() == 2 {
            apply_delta(
                &mut self.tables.right_bigrams2,
                (word.to_string(), right2.to_string()),
                delta,
                BIGRAM2_POS_CAP,
                BIGRAM2_NEG_CAP,
                now_secs,
            );
        }
    }

    fn record_explicit_pair(&mut self, rejected: &str, accepted: &str, now_secs: u64) -> bool {
        if rejected == accepted || !is_valid_pair_word(rejected) || !is_valid_pair_word(accepted) {
            return false;
        }
        self.tables
            .explicit_pairs
            .remove(&(accepted.to_string(), rejected.to_string()));
        apply_delta(
            &mut self.tables.explicit_pairs,
            (rejected.to_string(), accepted.to_string()),
            PAIR_POS_DELTA,
            PAIR_POS_CAP,
            0.0,
            now_secs,
        );
        true
    }

    fn is_explicitly_suppressed(&self, word: &str, now_secs: u64) -> bool {
        if !self.tables.pair_words.contains(word) {
            return false;
        }
        self.tables
            .explicit_pairs
            .iter()
            .any(|((rej, _acc), entry)| rej == word && decayed_strength(entry, now_secs) > 0.5)
    }

    fn record_correction(
        &mut self,
        prev_ctx: &str,
        rejected: &str,
        accepted: &str,
        next_ctx: &str,
        now_secs: u64,
    ) {
        if rejected == accepted || !is_valid_cjk_word(rejected) || !is_valid_cjk_word(accepted) {
            return;
        }
        let evicted_recent = self.tables.recent_words.remove(rejected).is_some();
        let evicted_rc = self.tables.recent_candidates.remove(rejected).is_some();
        let rc_entry = self
            .tables
            .recent_candidates
            .entry(accepted.to_string())
            .or_insert(CacheEntry {
                strength: 0.0,
                last_ts: now_secs,
                hits: 0,
            });
        let rc_cur = decayed_strength(rc_entry, now_secs).max(0.0);
        rc_entry.strength = (rc_cur + 1.0).min(10.0) as f32;
        rc_entry.last_ts = now_secs;
        rc_entry.hits = rc_entry.hits.saturating_add(1);
        let pair_recorded = self.record_explicit_pair(rejected, accepted, now_secs);
        let left_ch = last_cjk_char(prev_ctx);
        let right_ch = first_cjk_char(next_ctx);
        let left2 = last_two_cjk_chars(prev_ctx);
        let right2 = first_two_cjk_chars(next_ctx);
        let has_ctx = !left_ch.is_empty() || !right_ch.is_empty();
        if !has_ctx {
            let _ = (evicted_recent, evicted_rc, pair_recorded);
            self.dirty = true;
            self.rebuild_known_words_and_snapshot(now_secs);
            return;
        }
        self.record_pair_with_deltas(
            &left_ch,
            accepted,
            &right_ch,
            TRIGRAM_POS_DELTA,
            BIGRAM_POS_DELTA,
            now_secs,
        );
        self.record_pair_with_deltas(
            &left_ch,
            rejected,
            &right_ch,
            TRIGRAM_NEG_DELTA,
            BIGRAM_NEG_DELTA,
            now_secs,
        );
        self.record_context2_with_deltas(&left2, accepted, &right2, BIGRAM2_POS_DELTA, now_secs);
        self.record_context2_with_deltas(&left2, rejected, &right2, BIGRAM2_NEG_DELTA, now_secs);
        self.dirty = true;
        self.rebuild_known_words_and_snapshot(now_secs);
    }

    fn record_sentence_span_diffs(
        &mut self,
        raw_sentence: &str,
        cor_sentence: &str,
        now_secs: u64,
    ) {
        let raw_chars: Vec<char> = raw_sentence.chars().collect();
        let cor_chars: Vec<char> = cor_sentence.chars().collect();
        if raw_chars.len() != cor_chars.len() || raw_chars == cor_chars {
            return;
        }

        let n = raw_chars.len();
        let mut i = 0usize;
        let mut mutated = false;
        while i < n {
            if raw_chars[i] == cor_chars[i] {
                i += 1;
                continue;
            }
            let s = i;
            while i < n && raw_chars[i] != cor_chars[i] {
                i += 1;
            }
            let e = i;
            let span_len = e - s;
            // 單字差異已由 select_candidate 透過 record_correction 處理，此處專責多字邊界切換 (len 2..=4)
            if !(2..=4).contains(&span_len) {
                continue;
            }
            let raw_span: String = raw_chars[s..e].iter().collect();
            let cor_span: String = cor_chars[s..e].iter().collect();
            if !is_valid_cjk_word(&raw_span) || !is_valid_cjk_word(&cor_span) {
                continue;
            }
            if self.tables.recent_words.remove(&raw_span).is_some() {
                mutated = true;
            }
            let left_ch = if s > 0 && is_cjk_char(cor_chars[s - 1]) {
                cor_chars[s - 1].to_string()
            } else {
                String::new()
            };
            let right_ch = if e < n && is_cjk_char(cor_chars[e]) {
                cor_chars[e].to_string()
            } else {
                String::new()
            };
            if self.record_explicit_pair(&raw_span, &cor_span, now_secs) {
                mutated = true;
            }
            if left_ch.is_empty() && right_ch.is_empty() {
                continue;
            }

            self.record_pair_with_deltas(
                &left_ch,
                &cor_span,
                &right_ch,
                TRIGRAM_POS_DELTA,
                BIGRAM_POS_DELTA,
                now_secs,
            );
            self.record_pair_with_deltas(
                &left_ch,
                &raw_span,
                &right_ch,
                TRIGRAM_NEG_DELTA,
                BIGRAM_NEG_DELTA,
                now_secs,
            );
            let left2 = if s >= 2 && is_cjk_char(cor_chars[s - 2]) && is_cjk_char(cor_chars[s - 1]) {
                cor_chars[s - 2..s].iter().collect()
            } else {
                String::new()
            };
            let right2 = if e + 2 <= n && is_cjk_char(cor_chars[e]) && is_cjk_char(cor_chars[e + 1]) {
                cor_chars[e..e + 2].iter().collect()
            } else {
                String::new()
            };
            self.record_context2_with_deltas(&left2, &cor_span, &right2, BIGRAM2_POS_DELTA, now_secs);
            self.record_context2_with_deltas(&left2, &raw_span, &right2, BIGRAM2_NEG_DELTA, now_secs);

            // 若正確區段採單字切分（如「舊址」->「就 + 只」），補齊內部字元步驟轉移支持
            for k in s..e {
                let w = cor_chars[k].to_string();
                let lk = if k > 0 && is_cjk_char(cor_chars[k - 1]) {
                    cor_chars[k - 1].to_string()
                } else {
                    String::new()
                };
                let rk = if k + 1 < n && is_cjk_char(cor_chars[k + 1]) {
                    cor_chars[k + 1].to_string()
                } else {
                    String::new()
                };
                self.record_pair_with_deltas(
                    &lk,
                    &w,
                    &rk,
                    SPAN_TRIGRAM_POS_DELTA,
                    SPAN_BIGRAM_POS_DELTA,
                    now_secs,
                );
            }
            mutated = true;
        }

        if mutated {
            self.dirty = true;
            self.rebuild_known_words_and_snapshot(now_secs);
        }
    }

    fn load_from_path(&mut self, path: &Path) {
        self.file_path = Some(path.to_path_buf());
        self.last_check = Some(Instant::now());
        let content = match fs::read_to_string(path) {
            Ok(s) => s,
            Err(_) => {
                self.last_mtime = None;
                return;
            }
        };
        let mtime = fs::metadata(path).and_then(|m| m.modified()).ok();
        self.tables = CacheLmTables::default();
        for line in content.lines() {
            let trimmed = line.trim_end_matches(['\r', '\n']);
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let parts: Vec<&str> = trimmed.split('\t').collect();
            if parts.len() != 7 {
                continue;
            }
            let kind = parts[0];
            let left = parts[1];
            let word = parts[2];
            let right = parts[3];
            if kind == "W" {
                let bpm_hc = left;
                let hsu_hc = right;
                let strength = parts[4].parse::<f32>().unwrap_or(1.0);
                let Ok(last_ts) = parts[5].parse::<u64>() else {
                    continue;
                };
                let Ok(hits) = parts[6].parse::<u32>() else {
                    continue;
                };
                if is_valid_recent_cjk_word(word) && (!bpm_hc.is_empty() || !hsu_hc.is_empty()) {
                    self.tables.recent_words.insert(
                        word.to_string(),
                        RecentWordEntry {
                            bpm_hc: bpm_hc.to_string(),
                            hsu_hc: hsu_hc.to_string(),
                            last_ts,
                            hits,
                            explicit: strength >= 1.5,
                        },
                    );
                }
                continue;
            }
            let Ok(strength) = parts[4].parse::<f32>() else {
                continue;
            };
            let Ok(last_ts) = parts[5].parse::<u64>() else {
                continue;
            };
            let Ok(hits) = parts[6].parse::<u32>() else {
                continue;
            };
            if !strength.is_finite() || !is_valid_cjk_word(word) {
                continue;
            }
            if (!left.is_empty() && !is_valid_cjk_word(left))
                || (!right.is_empty() && !is_valid_cjk_word(right))
            {
                continue;
            }
            let entry = CacheEntry {
                strength,
                last_ts,
                hits,
            };
            match kind {
                "T" if !left.is_empty() || !right.is_empty() => {
                    self.tables.trigrams.insert(
                        (left.to_string(), word.to_string(), right.to_string()),
                        entry,
                    );
                }
                "L" if !left.is_empty() => {
                    self.tables
                        .left_bigrams
                        .insert((left.to_string(), word.to_string()), entry);
                }
                "R" if !right.is_empty() => {
                    self.tables
                        .right_bigrams
                        .insert((word.to_string(), right.to_string()), entry);
                }
                "L2" if left.chars().count() == 2 => {
                    self.tables
                        .left_bigrams2
                        .insert((left.to_string(), word.to_string()), entry);
                }
                "R2" if right.chars().count() == 2 => {
                    self.tables
                        .right_bigrams2
                        .insert((word.to_string(), right.to_string()), entry);
                }
                "P" if strength > 0.0 && is_valid_pair_word(left) && is_valid_pair_word(word) => {
                    self.tables
                        .explicit_pairs
                        .insert((left.to_string(), word.to_string()), entry);
                }
                "RC" if strength > 0.0 && is_valid_cjk_word(word) => {
                    self.tables
                        .recent_candidates
                        .insert(word.to_string(), entry);
                }
                _ => {}
            }
        }
        self.last_mtime = mtime;
        self.dirty = false;
        self.rebuild_known_words_and_snapshot(current_unix_secs());
    }

    fn flush_if_dirty(&mut self) {
        if !self.dirty {
            return;
        }
        let Some(ref path) = self.file_path else {
            return;
        };
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() && !parent.exists() && fs::create_dir_all(parent).is_err() {
                return;
            }
        }

        let mut buf = String::with_capacity(2048);
        buf.push_str("# ruhi user_cache_lm v1\n");
        buf.push_str("# kind\tleft\tword\tright\tstrength\tlast_ts\thits\n");

        let mut tri_rows: Vec<_> = self.tables.trigrams.iter().collect();
        tri_rows.sort_by(|a, b| a.0.cmp(b.0));
        for ((l, w, r), e) in tri_rows {
            buf.push_str(&format!(
                "T\t{}\t{}\t{}\t{:.4}\t{}\t{}\n",
                l, w, r, e.strength, e.last_ts, e.hits
            ));
        }

        let mut lb_rows: Vec<_> = self.tables.left_bigrams.iter().collect();
        lb_rows.sort_by(|a, b| a.0.cmp(b.0));
        for ((l, w), e) in lb_rows {
            buf.push_str(&format!(
                "L\t{}\t{}\t\t{:.4}\t{}\t{}\n",
                l, w, e.strength, e.last_ts, e.hits
            ));
        }

        let mut rb_rows: Vec<_> = self.tables.right_bigrams.iter().collect();
        rb_rows.sort_by(|a, b| a.0.cmp(b.0));
        for ((w, r), e) in rb_rows {
            buf.push_str(&format!(
                "R\t\t{}\t{}\t{:.4}\t{}\t{}\n",
                w, r, e.strength, e.last_ts, e.hits
            ));
        }

        let mut l2_rows: Vec<_> = self.tables.left_bigrams2.iter().collect();
        l2_rows.sort_by(|a, b| a.0.cmp(b.0));
        for ((l2, w), e) in l2_rows {
            buf.push_str(&format!(
                "L2\t{}\t{}\t\t{:.4}\t{}\t{}\n",
                l2, w, e.strength, e.last_ts, e.hits
            ));
        }

        let mut r2_rows: Vec<_> = self.tables.right_bigrams2.iter().collect();
        r2_rows.sort_by(|a, b| a.0.cmp(b.0));
        for ((w, r2), e) in r2_rows {
            buf.push_str(&format!(
                "R2\t\t{}\t{}\t{:.4}\t{}\t{}\n",
                w, r2, e.strength, e.last_ts, e.hits
            ));
        }

        let mut p_rows: Vec<_> = self.tables.explicit_pairs.iter().collect();
        p_rows.sort_by(|a, b| a.0.cmp(b.0));
        for ((rej, acc), e) in p_rows {
            buf.push_str(&format!(
                "P\t{}\t{}\t\t{:.4}\t{}\t{}\n",
                rej, acc, e.strength, e.last_ts, e.hits
            ));
        }

        let mut w_rows: Vec<_> = self.tables.recent_words.iter().collect();
        w_rows.sort_by(|a, b| a.0.cmp(b.0));
        for (w, e) in w_rows {
            let tier_val = if e.explicit { "2.0000" } else { "1.0000" };
            buf.push_str(&format!(
                "W\t{}\t{}\t{}\t{}\t{}\t{}\n",
                e.bpm_hc, w, e.hsu_hc, tier_val, e.last_ts, e.hits
            ));
        }

        let mut rc_rows: Vec<_> = self.tables.recent_candidates.iter().collect();
        rc_rows.sort_by(|a, b| a.0.cmp(b.0));
        for (w, e) in rc_rows {
            buf.push_str(&format!(
                "RC\t\t{}\t\t{:.4}\t{}\t{}\n",
                w, e.strength, e.last_ts, e.hits
            ));
        }

        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("user_cache_lm.tsv");
        let tmp_path = path.with_file_name(format!("{}.tmp.{}", file_name, std::process::id()));
        if fs::write(&tmp_path, buf.as_bytes()).is_err() {
            let _ = fs::remove_file(&tmp_path);
            // 當執行期位於受保護目錄（如 Program Files，目錄僅 RX 但 user_cache_lm.tsv 具 Users:M 修改權）時，回退至直接覆寫目標檔案
            if fs::write(path, buf.as_bytes()).is_err() {
                return;
            }
        } else if fs::rename(&tmp_path, path).is_err() {
            if fs::copy(&tmp_path, path).is_err() {
                let _ = fs::remove_file(&tmp_path);
                return;
            }
            let _ = fs::remove_file(&tmp_path);
        }
        self.last_mtime = fs::metadata(path).and_then(|m| m.modified()).ok();
        self.last_check = Some(Instant::now());
        self.dirty = false;
    }

    fn needs_reload_check(&self) -> bool {
        !self.dirty
            && self.file_path.is_some()
            && self
                .last_check
                .map_or(true, |t| t.elapsed() >= Duration::from_secs(RELOAD_THROTTLE_SECS))
    }

    fn maybe_reload_if_newer(&mut self) {
        if !self.needs_reload_check() {
            return;
        }
        self.last_check = Some(Instant::now());
        let Some(path) = self.file_path.clone() else {
            return;
        };
        let cur_mtime = fs::metadata(&path).and_then(|m| m.modified()).ok();
        if cur_mtime.is_some() && cur_mtime != self.last_mtime {
            self.load_from_path(&path);
        }
    }
}

impl CacheLmSnapshot {
    fn score_pair_against_peers<I, S>(&self, curr_word: &str, peers: I) -> f64
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        if !self.tables.pair_words.contains(curr_word) {
            return 0.0;
        }
        let mut bonus = 0.0;
        for p in peers {
            let pw = p.as_ref();
            if pw == curr_word {
                continue;
            }
            if let Some(entry) = self
                .tables
                .explicit_pairs
                .get(&(pw.to_string(), curr_word.to_string()))
            {
                bonus += decayed_strength(entry, self.now_secs);
            }
            if let Some(entry) = self
                .tables
                .explicit_pairs
                .get(&(curr_word.to_string(), pw.to_string()))
            {
                bonus -= decayed_strength(entry, self.now_secs);
            }
        }
        bonus.clamp(PAIR_NEG_CAP, PAIR_POS_CAP)
    }

    /// 於單一 Viterbi 轉移邊上計算語境化 Cache LM（含 `L2`/`R2` 兩字上下文與同跨距競品閘門之 `P` 明確修正對），夾限至 `[-24.0, +24.0]`
    pub fn score_edge_with_span(
        &self,
        prev_ctx: &str,
        curr_word: &str,
        start_idx: usize,
        end_idx: usize,
        n_syllables: usize,
        dag: &HashMap<usize, Vec<LatticeNode>>,
    ) -> f64 {
        if !self.tables.known_words.contains(curr_word) {
            return 0.0;
        }
        let left_ch = last_cjk_char(prev_ctx);
        let left2 = last_two_cjk_chars(prev_ctx);
        let mut score = 0.0;

        if !left_ch.is_empty() {
            if let Some(entry) = self
                .tables
                .left_bigrams
                .get(&(left_ch.clone(), curr_word.to_string()))
            {
                score += decayed_strength(entry, self.now_secs);
            }
        }
        if !left2.is_empty() {
            if let Some(entry) = self
                .tables
                .left_bigrams2
                .get(&(left2, curr_word.to_string()))
            {
                score += decayed_strength(entry, self.now_secs);
            }
        }

        // 收集右鄰音節邊界上具競爭力之首一／二漢字（去重），另於句尾納入空字串錨點
        let mut cand_rights: Vec<String> = Vec::new();
        let mut cand_rights2: Vec<String> = Vec::new();
        if let Some(right_nodes) = dag.get(&end_idx) {
            for m in right_nodes {
                if m.weight < COMPETITIVE_RIGHT_MIN_WEIGHT {
                    continue;
                }
                let rc = first_cjk_char(&m.word);
                if !rc.is_empty() && !cand_rights.iter().any(|x| x == &rc) {
                    cand_rights.push(rc);
                }
                let rc2 = first_two_cjk_chars(&m.word);
                if !rc2.is_empty() && !cand_rights2.iter().any(|x| x == &rc2) {
                    cand_rights2.push(rc2);
                }
            }
        }
        if end_idx == n_syllables && !cand_rights.iter().any(|x| x.is_empty()) {
            cand_rights.push(String::new());
        }

        let mut best_tri: Option<f64> = None;
        let mut best_rb: Option<f64> = None;
        for rc in &cand_rights {
            if !left_ch.is_empty() || !rc.is_empty() {
                if let Some(entry) = self.tables.trigrams.get(&(
                    left_ch.clone(),
                    curr_word.to_string(),
                    rc.clone(),
                )) {
                    let val = decayed_strength(entry, self.now_secs);
                    if best_tri.map_or(true, |b| val.abs() > b.abs()) {
                        best_tri = Some(val);
                    }
                }
            }
            if !rc.is_empty() {
                if let Some(entry) = self
                    .tables
                    .right_bigrams
                    .get(&(curr_word.to_string(), rc.clone()))
                {
                    let val = decayed_strength(entry, self.now_secs);
                    if best_rb.map_or(true, |b| val.abs() > b.abs()) {
                        best_rb = Some(val);
                    }
                }
            }
        }
        let mut best_rb2: Option<f64> = None;
        for rc2 in &cand_rights2 {
            if let Some(entry) = self
                .tables
                .right_bigrams2
                .get(&(curr_word.to_string(), rc2.clone()))
            {
                let val = decayed_strength(entry, self.now_secs);
                if best_rb2.map_or(true, |b| val.abs() > b.abs()) {
                    best_rb2 = Some(val);
                }
            }
        }

        if let Some(t) = best_tri {
            score += t;
        }
        if let Some(rb) = best_rb {
            score += rb;
        }
        if let Some(rb2) = best_rb2 {
            score += rb2;
        }
        if self.tables.pair_words.contains(curr_word) {
            if let Some(span_nodes) = dag.get(&start_idx) {
                let peers = span_nodes
                    .iter()
                    .filter(|m| m.end_idx == end_idx && m.word != curr_word)
                    .map(|m| m.word.as_str());
                score += self.score_pair_against_peers(curr_word, peers);
            }
        }

        score.clamp(-EDGE_TOTAL_CLAMP, EDGE_TOTAL_CLAMP)
    }

    /// 於單一 Viterbi 轉移邊上計算語境化 Cache LM 強化／懲罰總分，夾限至 `[-24.0, +24.0]`
    pub fn score_edge(
        &self,
        prev_word: &str,
        curr_word: &str,
        end_idx: usize,
        n_syllables: usize,
        dag: &HashMap<usize, Vec<LatticeNode>>,
    ) -> f64 {
        self.score_edge_with_span(prev_word, curr_word, usize::MAX, end_idx, n_syllables, dag)
    }

    /// 計算整條候選路徑之精確語境 Cache LM 保護總分（含跨詞邊界 `L2`/`R2` 與同跨距競品閘門之 `P`），限幅於 `[-32.0, +32.0]`
    pub fn score_sentence_with_peers(
        &self,
        nodes: &[LatticeNode],
        prefix_word: Option<&str>,
        span_peers: Option<&HashMap<(usize, usize), Vec<&str>>>,
    ) -> f64 {
        let pfx = prefix_word
            .and_then(|p| p.rsplit('\t').next())
            .unwrap_or("");
        let mut node_cjk_lens: Vec<usize> = Vec::with_capacity(nodes.len());
        let mut full_cjk: Vec<char> = pfx.chars().filter(|&c| is_cjk_char(c)).collect();
        let pfx_len = full_cjk.len();
        for node in nodes {
            let mut cnt = 0usize;
            for c in node.word.chars() {
                if is_cjk_char(c) {
                    full_cjk.push(c);
                    cnt += 1;
                }
            }
            node_cjk_lens.push(cnt);
        }

        let mut total = 0.0;
        let mut cur_off = pfx_len;
        for (idx, node) in nodes.iter().enumerate() {
            let nlen = node_cjk_lens[idx];
            let next_off = cur_off + nlen;
            if self.tables.known_words.contains(&node.word) {
                let left_ch = if cur_off >= 1 {
                    full_cjk[cur_off - 1].to_string()
                } else {
                    String::new()
                };
                let left2 = if cur_off >= 2 {
                    full_cjk[cur_off - 2..cur_off].iter().collect()
                } else {
                    String::new()
                };
                let right_ch = if next_off < full_cjk.len() {
                    full_cjk[next_off].to_string()
                } else {
                    String::new()
                };
                let right2 = if next_off + 2 <= full_cjk.len() {
                    full_cjk[next_off..next_off + 2].iter().collect()
                } else {
                    String::new()
                };

                let mut node_score = 0.0;
                if !left_ch.is_empty() {
                    if let Some(entry) = self
                        .tables
                        .left_bigrams
                        .get(&(left_ch.clone(), node.word.clone()))
                    {
                        node_score += decayed_strength(entry, self.now_secs);
                    }
                }
                if !left2.is_empty() {
                    if let Some(entry) = self
                        .tables
                        .left_bigrams2
                        .get(&(left2, node.word.clone()))
                    {
                        node_score += decayed_strength(entry, self.now_secs);
                    }
                }
                if !left_ch.is_empty() || !right_ch.is_empty() {
                    if let Some(entry) = self.tables.trigrams.get(&(
                        left_ch,
                        node.word.clone(),
                        right_ch.clone(),
                    )) {
                        node_score += decayed_strength(entry, self.now_secs);
                    }
                }
                if !right_ch.is_empty() {
                    if let Some(entry) = self
                        .tables
                        .right_bigrams
                        .get(&(node.word.clone(), right_ch))
                    {
                        node_score += decayed_strength(entry, self.now_secs);
                    }
                }
                if !right2.is_empty() {
                    if let Some(entry) = self
                        .tables
                        .right_bigrams2
                        .get(&(node.word.clone(), right2))
                    {
                        node_score += decayed_strength(entry, self.now_secs);
                    }
                }
                if let Some(peers_map) = span_peers {
                    if let Some(peers) = peers_map.get(&(node.start_idx, node.end_idx)) {
                        node_score += self.score_pair_against_peers(&node.word, peers.iter().copied());
                    }
                }
                total += node_score.clamp(-EDGE_TOTAL_CLAMP, EDGE_TOTAL_CLAMP);
            }
            cur_off = next_off;
        }
        total.clamp(-SENTENCE_TOTAL_CLAMP, SENTENCE_TOTAL_CLAMP)
    }

    /// 計算整條候選路徑之精確語境 Cache LM 保護總分（供神經重排序後防覆寫使用），限幅於 `[-32.0, +32.0]`
    pub fn score_sentence(&self, nodes: &[LatticeNode], prefix_word: Option<&str>) -> f64 {
        self.score_sentence_with_peers(nodes, prefix_word, None)
    }
}

pub fn bind_path_for_key(key: usize, path: &Path) {
    if let Ok(mut map) = store().write() {
        let entry = map.entry(key).or_default();
        entry.load_from_path(path);
    }
}

pub fn flush_if_dirty_for_key(key: usize) {
    if let Ok(mut map) = store().write() {
        if let Some(entry) = map.get_mut(&key) {
            entry.flush_if_dirty();
        }
    }
}

pub fn clear_for_key(key: usize) {
    if let Ok(mut map) = store().write() {
        if let Some(entry) = map.get_mut(&key) {
            entry.tables = CacheLmTables::default();
            entry.snapshot = Arc::new(CacheLmTables::default());
            entry.dirty = true;
        }
    }
}

pub fn remove_key(key: usize) {
    if let Ok(mut map) = store().write() {
        if let Some(mut entry) = map.remove(&key) {
            entry.flush_if_dirty();
        }
    }
}

pub fn record_correction_for_key(
    key: usize,
    prev_ctx: &str,
    rejected: &str,
    accepted: &str,
    next_ctx: &str,
    now_secs: u64,
) {
    if let Ok(mut map) = store().write() {
        let entry = map.entry(key).or_default();
        entry.record_correction(prev_ctx, rejected, accepted, next_ctx, now_secs);
    }
}

pub fn record_sentence_span_diffs_for_key(
    key: usize,
    raw_sentence: &str,
    cor_sentence: &str,
    now_secs: u64,
) {
    if let Ok(mut map) = store().write() {
        let entry = map.entry(key).or_default();
        entry.record_sentence_span_diffs(raw_sentence, cor_sentence, now_secs);
    }
}

pub fn snapshot_if_non_empty(key: usize) -> Option<CacheLmSnapshot> {
    let needs_reload = {
        let map = store().read().ok()?;
        let entry = map.get(&key)?;
        if !entry.needs_reload_check() {
            if entry.tables.known_words.is_empty() {
                return None;
            }
            return Some(CacheLmSnapshot {
                tables: Arc::clone(&entry.snapshot),
                now_secs: current_unix_secs(),
            });
        }
        true
    };
    if needs_reload {
        if let Ok(mut map) = store().write() {
            if let Some(entry) = map.get_mut(&key) {
                entry.maybe_reload_if_newer();
                if entry.tables.known_words.is_empty() {
                    return None;
                }
                return Some(CacheLmSnapshot {
                    tables: Arc::clone(&entry.snapshot),
                    now_secs: current_unix_secs(),
                });
            }
        }
    }
    None
}

pub fn record_recent_words_for_key(
    key: usize,
    items: &[(String, String, String)],
    now_secs: u64,
) {
    if items.is_empty() {
        return;
    }
    if let Ok(mut map) = store().write() {
        let lm = map.entry(key).or_default();
        let mut mutated = false;
        for (word, bpm_hc, hsu_hc) in items {
            if !is_valid_recent_cjk_word(word) || (bpm_hc.is_empty() && hsu_hc.is_empty()) {
                continue;
            }
            // 防自毒：若使用者曾明確將此詞改選排除，被動送出絕不得重新寫回 recent_words
            if lm.is_explicitly_suppressed(word, now_secs) {
                continue;
            }
            if let Some(old) = lm.tables.recent_words.get_mut(word) {
                old.last_ts = now_secs.max(old.last_ts);
                old.hits = old.hits.saturating_add(1);
                if old.bpm_hc.is_empty() && !bpm_hc.is_empty() {
                    old.bpm_hc = bpm_hc.clone();
                }
                if old.hsu_hc.is_empty() && !hsu_hc.is_empty() {
                    old.hsu_hc = hsu_hc.clone();
                }
            } else {
                lm.tables.recent_words.insert(
                    word.clone(),
                    RecentWordEntry {
                        bpm_hc: bpm_hc.clone(),
                        hsu_hc: hsu_hc.clone(),
                        last_ts: now_secs,
                        hits: 1,
                        explicit: false,
                    },
                );
            }
            mutated = true;
        }
        if mutated {
            lm.dirty = true;
            lm.rebuild_known_words_and_snapshot(now_secs);
        }
    }
}

pub fn record_explicit_recent_word_for_key(
    key: usize,
    word: &str,
    bpm_hc: &str,
    hsu_hc: &str,
    now_secs: u64,
) {
    if !is_valid_recent_cjk_word(word) || (bpm_hc.is_empty() && hsu_hc.is_empty()) {
        return;
    }
    if let Ok(mut map) = store().write() {
        let lm = map.entry(key).or_default();
        if let Some(old) = lm.tables.recent_words.get_mut(word) {
            old.last_ts = now_secs.max(old.last_ts);
            old.hits = old.hits.saturating_add(1);
            old.explicit = true;
            if old.bpm_hc.is_empty() && !bpm_hc.is_empty() {
                old.bpm_hc = bpm_hc.to_string();
            }
            if old.hsu_hc.is_empty() && !hsu_hc.is_empty() {
                old.hsu_hc = hsu_hc.to_string();
            }
        } else {
            lm.tables.recent_words.insert(
                word.to_string(),
                RecentWordEntry {
                    bpm_hc: bpm_hc.to_string(),
                    hsu_hc: hsu_hc.to_string(),
                    last_ts: now_secs,
                    hits: 1,
                    explicit: true,
                },
            );
        }
        lm.dirty = true;
        lm.rebuild_known_words_and_snapshot(now_secs);
    }
}

fn collect_recent_headcode_matches(
    recent_words: &HashMap<String, RecentWordEntry>,
    search_keys: &[String],
    query_len: usize,
    now_secs: u64,
) -> Vec<(String, f64)> {
    let mut hits: Vec<(String, f64, u64)> = Vec::new();
    for (w, e) in recent_words {
        if w.chars().count() != query_len {
            continue;
        }
        if !search_keys
            .iter()
            .any(|k| k == &e.bpm_hc || k == &e.hsu_hc)
        {
            continue;
        }
        let dt = now_secs.saturating_sub(e.last_ts) as f64;
        let score = if e.explicit {
            let decay = 0.5_f64.powf(dt / RECENT_WORD_HALF_LIFE_SECS);
            let fresh_recency = 2_000.0 * 0.5_f64.powf(dt / 300.0);
            (10_000.0 + fresh_recency + (e.hits.min(10) as f64) * 10.0) * decay
        } else {
            let decay = 0.5_f64.powf(dt / PASSIVE_RECENT_WORD_HALF_LIFE_SECS);
            1_600.0 * decay
        };
        if score < RECENT_WORD_MIN_EMIT_SCORE {
            continue;
        }
        hits.push((w.clone(), score, e.last_ts));
    }
    hits.sort_by(|a, b| {
        b.1.partial_cmp(&a.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.2.cmp(&a.2))
            .then_with(|| a.0.cmp(&b.0))
    });
    hits.into_iter().map(|(w, s, _)| (w, s)).collect()
}

pub fn lookup_recent_headcodes_for_key(
    key: usize,
    search_keys: &[String],
    query_len: usize,
    now_secs: u64,
) -> Vec<(String, f64)> {
    if search_keys.is_empty() || query_len < 2 {
        return Vec::new();
    }
    let needs_reload = {
        let Ok(map) = store().read() else {
            return Vec::new();
        };
        let Some(entry) = map.get(&key) else {
            return Vec::new();
        };
        if !entry.needs_reload_check() {
            return collect_recent_headcode_matches(
                &entry.tables.recent_words,
                search_keys,
                query_len,
                now_secs,
            );
        }
        true
    };
    if needs_reload {
        if let Ok(mut map) = store().write() {
            if let Some(entry) = map.get_mut(&key) {
                entry.maybe_reload_if_newer();
                return collect_recent_headcode_matches(
                    &entry.tables.recent_words,
                    search_keys,
                    query_len,
                    now_secs,
                );
            }
        }
    }
    Vec::new()
}

fn compute_candidate_recency_boost(tables: &CacheLmTables, word: &str, now_secs: u64) -> f64 {
    let mut best = 0.0_f64;
    if let Some(e) = tables.recent_candidates.get(word) {
        let dt = now_secs.saturating_sub(e.last_ts) as f64;
        let decay = 0.5_f64.powf(dt / RECENT_WORD_HALF_LIFE_SECS);
        let fresh = 600.0 * 0.5_f64.powf(dt / 600.0);
        let hits_bonus = (e.hits.min(10) as f64) * 35.0;
        best = best.max((650.0 + fresh + hits_bonus) * decay);
    }
    if let Some(e) = tables.recent_words.get(word) {
        let dt = now_secs.saturating_sub(e.last_ts) as f64;
        let rw_boost = if e.explicit {
            let decay = 0.5_f64.powf(dt / RECENT_WORD_HALF_LIFE_SECS);
            let fresh = 500.0 * 0.5_f64.powf(dt / 600.0);
            let hits_bonus = (e.hits.min(10) as f64) * 30.0;
            (600.0 + fresh + hits_bonus) * decay
        } else {
            let decay = 0.5_f64.powf(dt / PASSIVE_RECENT_WORD_HALF_LIFE_SECS);
            280.0 * decay
        };
        best = best.max(rw_boost);
    }
    if best < 1.0 { 0.0 } else { best }
}

/// 唯讀查詢候選字詞（1..=4 字）之近期選用 MRU 排序加分，支援顯式選用（`RC` / explicit `W`）與近期送出（passive `W`）。
pub fn lookup_candidate_recency_boost_for_key(key: usize, word: &str, now_secs: u64) -> f64 {
    if !is_valid_cjk_word(word) {
        return 0.0;
    }
    let needs_reload = {
        let Ok(map) = store().read() else {
            return 0.0;
        };
        let Some(entry) = map.get(&key) else {
            return 0.0;
        };
        if !entry.needs_reload_check() {
            return compute_candidate_recency_boost(&entry.tables, word, now_secs);
        }
        true
    };
    if needs_reload {
        if let Ok(mut map) = store().write() {
            if let Some(entry) = map.get_mut(&key) {
                entry.maybe_reload_if_newer();
                return compute_candidate_recency_boost(&entry.tables, word, now_secs);
            }
        }
    }
    0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_flush_direct_overwrite_fallback_when_tmp_creation_fails() {
        let dir = std::env::temp_dir().join(format!("ruhi_cache_lm_fallback_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let target = dir.join("user_cache_lm.tsv");
        fs::write(
            &target,
            "# ruhi user_cache_lm v1\n# kind\tleft\tword\tright\tstrength\tlast_ts\thits\n",
        )
        .unwrap();

        // 預先將同名 .tmp.<pid> 佔為目錄，模擬 Program Files 受保護目錄下無法建立暫存檔的情境
        let tmp_blocker = dir.join(format!("user_cache_lm.tsv.tmp.{}", std::process::id()));
        fs::create_dir_all(&tmp_blocker).unwrap();

        let mut lm = ContextualCacheLm::default();
        lm.load_from_path(&target);
        let now = current_unix_secs().max(1_700_000_000);
        lm.record_correction("方向", "棋", "其", "實", now);
        assert!(lm.dirty);

        lm.flush_if_dirty();
        assert!(!lm.dirty, "direct overwrite fallback should clear dirty flag");

        let mut reloaded = ContextualCacheLm::default();
        reloaded.load_from_path(&target);
        let key = ("向".to_string(), "其".to_string(), "實".to_string());
        assert!(
            reloaded.tables.trigrams.get(&key).map(|e| e.strength > 0.0).unwrap_or(false),
            "reloaded cache should contain saved correction entry"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_exponential_decay_and_preference_reversal() {
        let pos = CacheEntry {
            strength: 10.0,
            last_ts: 1_000,
            hits: 1,
        };
        let after_30d = decayed_strength(&pos, 1_000 + 30 * 86_400);
        assert!((after_30d - 5.0).abs() < 1e-6, "after 30d: {}", after_30d);

        let neg = CacheEntry {
            strength: -8.0,
            last_ts: 1_000,
            hits: 1,
        };
        let after_7d = decayed_strength(&neg, 1_000 + 7 * 86_400);
        assert!((after_7d + 4.0).abs() < 1e-6, "after 7d: {}", after_7d);

        let key = 0xDEAD_BEEF_0001usize;
        remove_key(key);
        record_correction_for_key(key, "請", "著", "卓", "參", 10_000);
        let snap1 = snapshot_if_non_empty(key).expect("snapshot should exist");
        let e_zhuo = snap1
            .tables
            .trigrams
            .get(&("請".to_string(), "卓".to_string(), "參".to_string()))
            .unwrap();
        assert!(e_zhuo.strength > 0.0);

        // 反悔覆寫：改回「著」應迅速壓低「卓」並轉正「著」
        record_correction_for_key(key, "請", "卓", "著", "參", 10_005);
        record_correction_for_key(key, "請", "卓", "著", "參", 10_010);
        let snap2 = snapshot_if_non_empty(key).unwrap();
        let e_zhuo2 = snap2
            .tables
            .trigrams
            .get(&("請".to_string(), "卓".to_string(), "參".to_string()))
            .unwrap();
        let e_zhe2 = snap2
            .tables
            .trigrams
            .get(&("請".to_string(), "著".to_string(), "參".to_string()))
            .unwrap();
        assert!(e_zhuo2.strength < 0.0, "expected negative, got {}", e_zhuo2.strength);
        assert!(e_zhe2.strength > 0.0, "expected positive, got {}", e_zhe2.strength);
        remove_key(key);
    }

    #[test]
    fn test_strict_context_only_and_capacity_eviction() {
        let key = 0xDEAD_BEEF_0002usize;
        remove_key(key);

        // 無左右語境錨定時一律拒絕寫入，防止退化成無差別全域單字調權重
        record_correction_for_key(key, "", "緊", "謹", "", 1_000);
        assert!(snapshot_if_non_empty(key).is_none());

        // 灌入超過 2048 筆資料應自動修剪至上限內
        for idx in 0..2200u64 {
            let left = char::from_u32(0x4E00 + (idx % 40) as u32).unwrap().to_string();
            let right = char::from_u32(0x4E50 + (idx / 40) as u32).unwrap().to_string();
            record_correction_for_key(key, &left, "事", "是", &right, 2_000 + idx);
        }
        let snap = snapshot_if_non_empty(key).unwrap();
        assert!(snap.tables.trigrams.len() <= MAX_ENTRIES_PER_TABLE);
        remove_key(key);
    }

    #[test]
    fn test_atomic_tsv_save_and_reload_roundtrip() {
        let key_w = 0xDEAD_BEEF_0003usize;
        let key_r = 0xDEAD_BEEF_0004usize;
        remove_key(key_w);
        remove_key(key_r);

        let tmp = std::env::temp_dir().join(format!(
            "ruhi_cache_lm_test_{}.tsv",
            std::process::id()
        ));
        let _ = fs::remove_file(&tmp);

        bind_path_for_key(key_w, &tmp);
        record_correction_for_key(key_w, "", "緊", "謹", "請", current_unix_secs());
        record_correction_for_key(key_w, "請", "著", "卓", "參", current_unix_secs());
        flush_if_dirty_for_key(key_w);
        assert!(tmp.exists());

        bind_path_for_key(key_r, &tmp);
        let snap = snapshot_if_non_empty(key_r).expect("reloaded snapshot must exist");
        assert!(snap.tables.known_words.contains("謹"));
        assert!(snap.tables.known_words.contains("卓"));

        remove_key(key_w);
        remove_key(key_r);
        let _ = fs::remove_file(&tmp);
    }

    #[test]
    fn test_score_sentence_protects_accepted_and_penalizes_rejected_in_context() {
        let key = 0xDEAD_BEEF_0005usize;
        remove_key(key);
        let now = current_unix_secs();
        record_correction_for_key(key, "請", "著", "卓", "參", now);
        let snap = snapshot_if_non_empty(key).expect("snapshot should exist");

        let mk = |words: &[&str]| -> Vec<LatticeNode> {
            let mut pos = 0usize;
            words
                .iter()
                .map(|&w| {
                    let len = w.chars().count().max(1);
                    let n = LatticeNode::new(pos, pos + len, w, 400, "");
                    pos += len;
                    n
                })
                .collect()
        };

        let acc = mk(&["請", "卓", "參"]);
        let rej = mk(&["請", "著", "參"]);
        let unrelated = mk(&["我", "卓", "越"]);

        let s_acc = snap.score_sentence(&acc, None);
        let s_rej = snap.score_sentence(&rej, None);
        let s_unrel = snap.score_sentence(&unrelated, None);
        assert!(s_acc > 10.0, "accepted score should be strongly positive, got {s_acc}");
        assert!(s_rej < -5.0, "rejected score should be negative, got {s_rej}");
        assert_eq!(s_unrel, 0.0, "unrelated context must stay 0.0");
        remove_key(key);
    }

    #[test]
    fn test_recent_words_persistence_eviction_and_viterbi_isolation() {
        let key_w = 0xDEAD_BEEF_0010usize;
        let key_r = 0xDEAD_BEEF_0011usize;
        remove_key(key_w);
        remove_key(key_r);

        let tmp = std::env::temp_dir().join(format!(
            "ruhi_cache_lm_recent_words_{}.tsv",
            std::process::id()
        ));
        let _ = fs::remove_file(&tmp);

        let now = current_unix_secs().max(1_700_000_000);
        bind_path_for_key(key_w, &tmp);

        // 1. 寫入 260 筆近期詞，應淘汰至 MAX_RECENT_WORDS (256) 筆，且保留最新與高頻項目
        let mut batch = Vec::new();
        for idx in 0..260u64 {
            let c1 = char::from_u32(0x4E00 + (idx % 30) as u32).unwrap();
            let c2 = char::from_u32(0x4E30 + (idx / 30) as u32).unwrap();
            let w = format!("{}{}", c1, c2);
            batch.push((w, "ㄊㄅ".to_string(), "tb".to_string()));
        }
        for (i, item) in batch.into_iter().enumerate() {
            record_recent_words_for_key(key_w, &[item], now + i as u64);
        }
        record_recent_words_for_key(
            key_w,
            &[("量子電腦".to_string(), "ㄌㄗㄉㄋ".to_string(), "lzdn".to_string())],
            now + 500,
        );
        record_recent_words_for_key(
            key_w,
            &[("量子電腦".to_string(), "ㄌㄗㄉㄋ".to_string(), "lzdn".to_string())],
            now + 510,
        );

        // 2. 絕不可進入 known_words（snapshot_if_non_empty 仍為 None 且不影響 score_sentence）
        assert!(
            snapshot_if_non_empty(key_w).is_none(),
            "recent_words alone must not populate known_words or activate Viterbi CacheLmSnapshot"
        );
        {
            let map = store().read().unwrap();
            let lm = map.get(&key_w).unwrap();
            assert_eq!(lm.tables.recent_words.len(), MAX_RECENT_WORDS);
            assert!(!lm.tables.known_words.contains("量子電腦"));
            let snap = CacheLmSnapshot {
                tables: Arc::clone(&lm.snapshot),
                now_secs: now + 510,
            };
            let nodes = vec![LatticeNode::new(0, 4, "量子電腦", 500, "ㄌㄧㄤˋ ㄗˇ ㄉㄧㄢˋ ㄋㄠˇ")];
            assert_eq!(snap.score_sentence(&nodes, None), 0.0);
        }

        // 3. 持久化往返測試
        flush_if_dirty_for_key(key_w);
        assert!(tmp.exists());

        bind_path_for_key(key_r, &tmp);
        assert!(snapshot_if_non_empty(key_r).is_none());
        let hits_bpm = lookup_recent_headcodes_for_key(
            key_r,
            &["ㄌㄗㄉㄋ".to_string()],
            4,
            now + 520,
        );
        assert_eq!(hits_bpm.first().map(|(w, _)| w.as_str()), Some("量子電腦"));
        let hits_hsu = lookup_recent_headcodes_for_key(
            key_r,
            &["lzdn".to_string()],
            4,
            now + 520,
        );
        assert_eq!(hits_hsu.first().map(|(w, _)| w.as_str()), Some("量子電腦"));

        remove_key(key_w);
        remove_key(key_r);
        let _ = fs::remove_file(&tmp);
    }

    #[test]
    fn test_recent_words_explicit_vs_passive_decay_eviction_and_single_shot_reversal() {
        let key = 0xDEAD_BEEF_0012usize;
        remove_key(key);
        let tmp = std::env::temp_dir().join(format!(
            "ruhi_cache_lm_explicit_passive_{}.tsv",
            std::process::id()
        ));
        let _ = fs::remove_file(&tmp);
        bind_path_for_key(key, &tmp);

        let t0 = 1_700_000_000u64;
        // 1. Passive word gets recorded via commit, decays below emit threshold after 30 min
        record_recent_words_for_key(
            key,
            &[("已極".to_string(), "ㄧㄐ".to_string(), "ej".to_string())],
            t0,
        );
        let passive_now = lookup_recent_headcodes_for_key(key, &["ㄧㄐ".to_string()], 2, t0 + 10);
        assert_eq!(passive_now.first().map(|(w, _)| w.as_str()), Some("已極"));
        let passive_after_30m =
            lookup_recent_headcodes_for_key(key, &["ㄧㄐ".to_string()], 2, t0 + 1800);
        assert!(
            passive_after_30m.is_empty(),
            "passive W row must decay out within 30m, got {passive_after_30m:?}"
        );

        // 2. Explicit selection beats higher-hit passive word immediately & survives roundtrip
        for i in 0..5 {
            record_recent_words_for_key(
                key,
                &[("已極".to_string(), "ㄧㄐ".to_string(), "ej".to_string())],
                t0 + 100 + i,
            );
        }
        record_explicit_recent_word_for_key(key, "以及", "ㄧㄐ", "ej", t0 + 105);
        let both = lookup_recent_headcodes_for_key(key, &["ㄧㄐ".to_string()], 2, t0 + 106);
        assert_eq!(both.first().map(|(w, _)| w.as_str()), Some("以及"));

        flush_if_dirty_for_key(key);
        let key_reloaded = 0xDEAD_BEEF_0013usize;
        remove_key(key_reloaded);
        bind_path_for_key(key_reloaded, &tmp);
        let reloaded_hits =
            lookup_recent_headcodes_for_key(key_reloaded, &["ej".to_string()], 2, t0 + 106);
        assert_eq!(reloaded_hits.first().map(|(w, _)| w.as_str()), Some("以及"));

        // 3. Correcting 已極 -> 以及 evicts 已極 from recent_words even with empty prev/next context
        record_correction_for_key(key, "", "已極", "以及", "", t0 + 110);
        let after_evict = lookup_recent_headcodes_for_key(key, &["ㄧㄐ".to_string()], 2, t0 + 111);
        assert!(
            !after_evict.iter().any(|(w, _)| w == "已極"),
            "rejected word must be evicted from recent_words: {after_evict:?}"
        );

        // 4. Single-shot preference reversal on T/L/R entries (flips sign on 1st correction)
        record_correction_for_key(key, "果", "已極", "以及", "香", t0 + 200);
        record_correction_for_key(key, "果", "已極", "以及", "香", t0 + 201);
        record_correction_for_key(key, "果", "以及", "已極", "香", t0 + 202);
        let snap = snapshot_if_non_empty(key).unwrap();
        let e_reverted_acc = snap
            .tables
            .trigrams
            .get(&("果".to_string(), "已極".to_string(), "香".to_string()))
            .unwrap();
        let e_reverted_rej = snap
            .tables
            .trigrams
            .get(&("果".to_string(), "以及".to_string(), "香".to_string()))
            .unwrap();
        assert!(
            e_reverted_acc.strength > 0.0,
            "single correction must immediately flip accepted positive, got {}",
            e_reverted_acc.strength
        );
        assert!(
            e_reverted_rej.strength < 0.0,
            "single correction must immediately flip rejected negative, got {}",
            e_reverted_rej.strength
        );

        remove_key(key);
        remove_key(key_reloaded);
        let _ = fs::remove_file(&tmp);
    }

    #[test]
    fn test_explicit_pairs_context2_suppression_and_roundtrip_261221() {
        let key = 0xDEAD_BEEF_0021usize;
        remove_key(key);
        let tmp = std::env::temp_dir().join(format!("ruhi_cache_lm_step3_{}.tsv", std::process::id()));
        let _ = fs::remove_file(&tmp);
        bind_path_for_key(key, &tmp);
        let t0 = current_unix_secs();

        // 1. Standalone multi-char explicit pair (empty prev/next context) records P and blocks passive poisoning
        record_correction_for_key(key, "", "已極", "以及", "", t0);
        record_recent_words_for_key(
            key,
            &[("已極".to_string(), "ㄧㄐ".to_string(), "ej".to_string())],
            t0 + 2,
        );
        let hits_after_passive =
            lookup_recent_headcodes_for_key(key, &["ㄧㄐ".to_string()], 2, t0 + 3);
        assert!(
            !hits_after_passive.iter().any(|(w, _)| w == "已極"),
            "explicitly suppressed word must never re-enter recent_words from passive commit"
        );

        // 2. Peer-gated scoring: positive only when competing peer exists at the same span
        let snap = snapshot_if_non_empty(key).unwrap();
        let mut dag = HashMap::new();
        dag.insert(
            0,
            vec![
                LatticeNode::new(0, 2, "以及", 350, ""),
                LatticeNode::new(0, 2, "已極", 780, ""),
            ],
        );
        let s_acc = snap.score_edge_with_span("", "以及", 0, 2, 2, &dag);
        let s_rej = snap.score_edge_with_span("", "已極", 0, 2, 2, &dag);
        assert!(s_acc > 0.0 && s_rej < 0.0, "expected peer-gated +/- pair delta, got {s_acc}/{s_rej}");

        let mut dag_no_peer = HashMap::new();
        dag_no_peer.insert(0, vec![LatticeNode::new(0, 2, "以及", 350, "")]);
        assert_eq!(snap.score_edge_with_span("", "以及", 0, 2, 2, &dag_no_peer), 0.0);

        // 3. Single-char explicit correction records L2/R2 context, NEVER context-free P
        record_correction_for_key(key, "沒人", "裡", "理", "我", t0 + 5);
        let snap2 = snapshot_if_non_empty(key).unwrap();
        assert!(
            !snap2.tables.explicit_pairs.contains_key(&("裡".to_string(), "理".to_string())),
            "single-char correction must NEVER enter context-free explicit_pairs"
        );
        let nodes_hit = vec![
            LatticeNode::new(0, 1, "沒", 400, ""),
            LatticeNode::new(1, 2, "人", 400, ""),
            LatticeNode::new(2, 3, "理", 400, ""),
            LatticeNode::new(3, 4, "我", 400, ""),
        ];
        let nodes_miss = vec![
            LatticeNode::new(0, 1, "家", 400, ""),
            LatticeNode::new(1, 2, "人", 400, ""),
            LatticeNode::new(2, 3, "理", 400, ""),
            LatticeNode::new(3, 4, "我", 400, ""),
        ];
        assert!(
            snap2.score_sentence(&nodes_hit, None) > snap2.score_sentence(&nodes_miss, None),
            "2-char cross-node context L2=(沒人, 理) must beat unrelated (家人, 理)"
        );

        // 4. TSV roundtrip preserves P, L2, R2
        flush_if_dirty_for_key(key);
        let key2 = 0xDEAD_BEEF_0022usize;
        remove_key(key2);
        bind_path_for_key(key2, &tmp);
        let reloaded = snapshot_if_non_empty(key2).unwrap();
        assert!(reloaded.tables.explicit_pairs.contains_key(&("已極".to_string(), "以及".to_string())));
        assert!(reloaded.tables.left_bigrams2.contains_key(&("沒人".to_string(), "理".to_string())));

        // 5. 1-click reversal immediately flips explicit_pairs direction
        record_correction_for_key(key2, "", "以及", "已極", "", t0 + 10);
        let flipped = snapshot_if_non_empty(key2).unwrap();
        assert!(flipped.tables.explicit_pairs.contains_key(&("以及".to_string(), "已極".to_string())));
        assert!(!flipped.tables.explicit_pairs.contains_key(&("已極".to_string(), "以及".to_string())));

        remove_key(key);
        remove_key(key2);
        let _ = fs::remove_file(&tmp);
    }

    #[test]
    fn test_recent_candidates_mru_roundtrip_decay_and_eviction_261223() {
        let key = 0xDEAD_BEEF_0031usize;
        remove_key(key);
        let tmp = std::env::temp_dir().join(format!("ruhi_cache_lm_rc_{}.tsv", std::process::id()));
        let _ = fs::remove_file(&tmp);
        bind_path_for_key(key, &tmp);
        let t0 = current_unix_secs();

        // Single-char & multi-char picks with empty context must persist in RC
        record_correction_for_key(key, "", "以", "椅", "", t0);
        record_correction_for_key(key, "", "已極", "乙級", "", t0);
        let b_char = lookup_candidate_recency_boost_for_key(key, "椅", t0 + 1);
        let b_word = lookup_candidate_recency_boost_for_key(key, "乙級", t0 + 1);
        let b_rej = lookup_candidate_recency_boost_for_key(key, "已極", t0 + 1);
        assert!(b_char > 1000.0, "expected strong fresh boost for 椅, got {b_char}");
        assert!(b_word > 1000.0, "expected strong fresh boost for 乙級, got {b_word}");
        assert_eq!(b_rej, 0.0, "rejected candidate must have 0 boost");

        // Decay after 7 days (half-life) must be significantly smaller than fresh boost
        let b_decayed = lookup_candidate_recency_boost_for_key(key, "乙級", t0 + 7 * 86_400);
        assert!(b_decayed > 0.0 && b_decayed < b_word * 0.5);

        // Reload roundtrip preserves RC entries
        flush_if_dirty_for_key(key);
        let key2 = 0xDEAD_BEEF_0032usize;
        remove_key(key2);
        bind_path_for_key(key2, &tmp);
        assert!(lookup_candidate_recency_boost_for_key(key2, "椅", t0 + 2) > 1000.0);
        assert!(lookup_candidate_recency_boost_for_key(key2, "乙級", t0 + 2) > 1000.0);

        // Subsequent rejection evicts previously boosted candidate
        record_correction_for_key(key2, "", "椅", "以", "", t0 + 10);
        assert_eq!(lookup_candidate_recency_boost_for_key(key2, "椅", t0 + 11), 0.0);
        assert!(lookup_candidate_recency_boost_for_key(key2, "以", t0 + 11) > 1000.0);

        remove_key(key);
        remove_key(key2);
        let _ = fs::remove_file(&tmp);
    }
}
