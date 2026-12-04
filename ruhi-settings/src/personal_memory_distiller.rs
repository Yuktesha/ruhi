//! # `personal_memory_distiller` — 本機個人記憶定著提煉器（純確定性演算法）
//!
//! 以 100% 純 Rust 確定性統計與隱私／構式安全閘門掃描本機 `user_cache_lm.tsv` 與
//! `user_word_events.jsonl`，從使用者的真實選字與修正累積中提煉出高信度之個人二元搭配
//! 與近期高頻未登錄詞建議：
//! - 嚴格遵循 `AGENTS.md`：絕不改動無上下文單字先驗權重；
//! - 所有候選二元搭配皆經 `HeuristicPiiFilter`、純漢字 `1..=3` 字及 `[12.0, 32.0]` 有界安全夾制；
//! - 預設僅產生可視化建議清單，經使用者點擊確認並先留存自動快照後方寫入 `transitions_user.tsv`。

use crate::telemetry_sync::{is_syntactic_phrase_or_clitic, HeuristicPiiFilter};
use crate::user_dict_manager::{load_user_dict, resolve_user_dict_path};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// 與 `ruhi-core/src/router/cache_lm.rs` 一致之正向強化半衰期：30 天
pub const HALF_LIFE_POS_SECS: f64 = 30.0 * 86_400.0;

/// 提煉參數設定
#[derive(Debug, Clone, PartialEq)]
pub struct DistillConfig {
    pub min_hits: u32,
    pub min_decayed_strength: f64,
    pub min_recent_word_hits: u32,
    pub max_candidates: usize,
}

impl Default for DistillConfig {
    fn default() -> Self {
        Self {
            min_hits: 2,
            min_decayed_strength: 4.0,
            min_recent_word_hits: 3,
            max_candidates: 64,
        }
    }
}

/// 可晉升寫入 `transitions_user.tsv` 之個人二元搭配候選
#[derive(Debug, Clone, PartialEq)]
pub struct PromotableBigram {
    pub prev: String,
    pub next: String,
    pub hits: u32,
    pub raw_strength: f64,
    pub decayed_strength: f64,
    pub recommended_score: f64,
    pub source_kind: String,
    pub selected: bool,
}

/// 近期高頻未登錄自訂詞建議
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromotableRecentWord {
    pub word: String,
    pub headcode: String,
    pub hits: u32,
    pub context_hint: String,
}

/// 本機個人記憶掃描報告
#[derive(Debug, Clone, Default)]
pub struct DistillReport {
    pub cache_path: PathBuf,
    pub events_path: PathBuf,
    pub cache_rows_scanned: usize,
    pub event_rows_scanned: usize,
    pub bigrams: Vec<PromotableBigram>,
    pub recent_words: Vec<PromotableRecentWord>,
}

#[inline]
fn current_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn resolve_preferred_file(primary: PathBuf, fallback: PathBuf) -> PathBuf {
    if primary.is_file() || !fallback.is_file() {
        primary
    } else {
        fallback
    }
}

fn load_existing_transition_pairs(paths: &[PathBuf]) -> HashSet<(String, String)> {
    let mut pairs = HashSet::new();
    for path in paths {
        let Ok(raw) = fs::read_to_string(path) else {
            continue;
        };
        for line in raw.lines() {
            let trimmed = line.trim_start_matches('\u{feff}').trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let cols: Vec<&str> = trimmed.split('\t').collect();
            if cols.len() >= 2 {
                let p = cols[0].trim();
                let n = cols[1].trim();
                if !p.is_empty() && !n.is_empty() {
                    pairs.insert((p.to_string(), n.to_string()));
                }
            }
        }
    }
    pairs
}

fn load_event_contexts(events_path: &Path) -> (usize, HashMap<String, String>) {
    let mut scanned = 0usize;
    let mut ctx_map: HashMap<String, String> = HashMap::new();
    let Ok(raw) = fs::read_to_string(events_path) else {
        return (0, ctx_map);
    };
    for line in raw.lines() {
        let t = line.trim_start_matches('\u{feff}').trim();
        if t.is_empty() {
            continue;
        }
        scanned += 1;
        if let Ok(v) = serde_json::from_str::<Value>(t) {
            let word = v
                .get("word")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            let context = v
                .get("context")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            if !word.is_empty() && !context.is_empty() {
                ctx_map.insert(word.to_string(), context.to_string());
            }
        }
    }
    (scanned, ctx_map)
}

#[derive(Debug, Clone)]
struct BigramAcc {
    hits: u32,
    raw_strength: f64,
    decayed_strength: f64,
    source_kind: String,
}

#[derive(Debug, Clone)]
struct RecentWordAcc {
    headcode: String,
    hits: u32,
}

/// 掃描本機個人記憶檔案並產出可審查、可一鍵定著之候選報告（採用指定基準時間以利單元測試驗證衰減）
pub fn scan_personal_memory_with_now(
    root: &Path,
    data_dir: &Path,
    cfg: &DistillConfig,
    now_secs: u64,
) -> DistillReport {
    let cache_path = resolve_preferred_file(
        root.join("user_cache_lm.tsv"),
        data_dir.join("user_cache_lm.tsv"),
    );
    let events_path = resolve_preferred_file(
        root.join("user_word_events.jsonl"),
        data_dir.join("user_word_events.jsonl"),
    );

    let (event_rows_scanned, event_ctx_map) = load_event_contexts(&events_path);

    let existing_pairs = load_existing_transition_pairs(&[
        data_dir.join("transitions_user.tsv"),
        root.join("transitions_user.tsv"),
    ]);

    let user_dict = load_user_dict(&resolve_user_dict_path(root));
    let existing_user_words: HashSet<String> = user_dict
        .entries
        .into_iter()
        .map(|e| e.word)
        .collect();

    let mut cache_rows_scanned = 0usize;
    let mut bigram_acc: HashMap<(String, String), BigramAcc> = HashMap::new();
    let mut recent_acc: HashMap<String, RecentWordAcc> = HashMap::new();

    if let Ok(raw_cache) = fs::read_to_string(&cache_path) {
        for line in raw_cache.lines() {
            let clean = line.trim_start_matches('\u{feff}').trim_end_matches('\r');
            let t = clean.trim();
            if t.is_empty() || t.starts_with('#') {
                continue;
            }
            let parts: Vec<&str> = clean.split('\t').collect();
            if parts.len() < 7 {
                continue;
            }
            cache_rows_scanned += 1;

            let kind = parts[0].trim();
            let left = parts[1].trim();
            let word = parts[2].trim();
            let right = parts[3].trim();
            let Ok(strength) = parts[4].trim().parse::<f64>() else {
                continue;
            };
            let Ok(last_ts) = parts[5].trim().parse::<u64>() else {
                continue;
            };
            let Ok(hits) = parts[6].trim().parse::<u32>() else {
                continue;
            };
            if !strength.is_finite() || word.is_empty() {
                continue;
            }

            if kind == "W" {
                let entry = recent_acc
                    .entry(word.to_string())
                    .or_insert_with(|| RecentWordAcc {
                        headcode: left.to_string(),
                        hits: 0,
                    });
                entry.hits = entry.hits.saturating_add(hits);
                if entry.headcode.is_empty() && !left.is_empty() {
                    entry.headcode = left.to_string();
                }
                continue;
            }

            if strength <= 0.0 {
                continue;
            }
            let age_secs = now_secs.saturating_sub(last_ts) as f64;
            let decayed = strength * 0.5_f64.powf(age_secs / HALF_LIFE_POS_SECS);
            if !decayed.is_finite() || decayed <= 0.0 {
                continue;
            }

            let mut push_pair = |p: &str, n: &str, src: &str| {
                if p.is_empty() || n.is_empty() || p == n {
                    return;
                }
                let key = (p.to_string(), n.to_string());
                let acc = bigram_acc.entry(key).or_insert_with(|| BigramAcc {
                    hits: 0,
                    raw_strength: strength,
                    decayed_strength: decayed,
                    source_kind: src.to_string(),
                });
                acc.hits = acc.hits.saturating_add(hits);
                if strength > acc.raw_strength {
                    acc.raw_strength = strength;
                }
                if decayed > acc.decayed_strength {
                    acc.decayed_strength = decayed;
                    acc.source_kind = src.to_string();
                }
            };

            match kind {
                "L" => push_pair(left, word, "cache_L"),
                "R" => push_pair(word, right, "cache_R"),
                "T" => {
                    if !left.is_empty() {
                        push_pair(left, word, "cache_T_L");
                    }
                    if !right.is_empty() {
                        push_pair(word, right, "cache_T_R");
                    }
                }
                _ => {}
            }
        }
    }

    let mut bigrams = Vec::new();
    for ((prev, next), acc) in bigram_acc {
        if acc.hits < cfg.min_hits || acc.decayed_strength < cfg.min_decayed_strength {
            continue;
        }
        if existing_pairs.contains(&(prev.clone(), next.clone())) {
            continue;
        }
        let p_len = prev.chars().count();
        let n_len = next.chars().count();
        if !(1..=3).contains(&p_len) || !(1..=3).contains(&n_len) {
            continue;
        }
        if !HeuristicPiiFilter::is_safe_token(&prev).0
            || !HeuristicPiiFilter::is_safe_token(&next).0
        {
            continue;
        }

        let raw_score = (14.0
            + acc.decayed_strength.min(16.0) * 0.75
            + ((acc.hits.saturating_sub(1)) as f64 * 1.5).min(6.0))
        .clamp(12.0, 32.0);
        let recommended_score = (raw_score * 10.0).round() / 10.0;

        bigrams.push(PromotableBigram {
            prev,
            next,
            hits: acc.hits,
            raw_strength: (acc.raw_strength * 100.0).round() / 100.0,
            decayed_strength: (acc.decayed_strength * 100.0).round() / 100.0,
            recommended_score,
            source_kind: acc.source_kind,
            selected: true,
        });
    }

    bigrams.sort_by(|a, b| {
        b.decayed_strength
            .partial_cmp(&a.decayed_strength)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.hits.cmp(&a.hits))
            .then_with(|| a.prev.cmp(&b.prev))
            .then_with(|| a.next.cmp(&b.next))
    });
    if bigrams.len() > cfg.max_candidates {
        bigrams.truncate(cfg.max_candidates);
    }

    let mut recent_words = Vec::new();
    for (word, acc) in recent_acc {
        if acc.hits < cfg.min_recent_word_hits {
            continue;
        }
        let char_len = word.chars().count();
        if !(2..=6).contains(&char_len) {
            continue;
        }
        if !HeuristicPiiFilter::is_safe_token(&word).0 {
            continue;
        }
        if is_syntactic_phrase_or_clitic(&word) {
            continue;
        }
        if existing_user_words.contains(&word) {
            continue;
        }
        let context_hint = event_ctx_map.get(&word).cloned().unwrap_or_default();
        recent_words.push(PromotableRecentWord {
            word,
            headcode: acc.headcode,
            hits: acc.hits,
            context_hint,
        });
    }

    recent_words.sort_by(|a, b| {
        b.hits
            .cmp(&a.hits)
            .then_with(|| a.word.cmp(&b.word))
    });
    if recent_words.len() > cfg.max_candidates {
        recent_words.truncate(cfg.max_candidates);
    }

    DistillReport {
        cache_path,
        events_path,
        cache_rows_scanned,
        event_rows_scanned,
        bigrams,
        recent_words,
    }
}

/// 掃描本機個人記憶檔案並產出可審查、可一鍵定著之候選報告
pub fn scan_personal_memory(root: &Path, data_dir: &Path, cfg: &DistillConfig) -> DistillReport {
    scan_personal_memory_with_now(root, data_dir, cfg, current_unix_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "ruhi_distill_{tag}_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn test_distiller_decay_pii_and_dedup_gates() {
        let root = make_temp_dir("gates");
        let data_dir = root.join("data");
        fs::create_dir_all(&data_dir).unwrap();

        let now = 1_800_000_000u64;
        let stale_ts = now - (120 * 86_400); // 120 天前（4 個半衰期，衰減為 1/16）

        let cache_tsv = format!(
            "\u{feff}# ruhi user_cache_lm v1\n\
            # kind\tleft\tword\tright\tstrength\tlast_ts\thits\n\
            L\t量測\t儀器\t\t10.0000\t{now}\t4\n\
            R\t\t校準\t參數\t9.0000\t{now}\t3\n\
            T\t測試\t流程\t驗證\t12.0000\t{now}\t3\n\
            L\t已存在\t規則\t\t14.0000\t{now}\t5\n\
            L\t舊時\t搭配\t\t12.0000\t{stale_ts}\t5\n\
            L\t負向\t誤選\t\t-8.0000\t{now}\t5\n\
            L\t0912\t電話\t\t12.0000\t{now}\t5\n\
            L\tCorelDRAW\t設定\t\t12.0000\t{now}\t5\n\
            L\t過長名詞片\t詞組\t\t12.0000\t{now}\t5\n\
            L\t重複\t重複\t\t12.0000\t{now}\t5\n\
            W\tㄌㄘㄧ\t量測儀\t\t1.0000\t{now}\t4\n\
            W\tㄨㄉ\t我的\t\t1.0000\t{now}\t6\n\
            W\tㄐㄐ\t極簡\t\t1.0000\t{now}\t7\n"
        );
        fs::write(root.join("user_cache_lm.tsv"), cache_tsv).unwrap();

        fs::write(
            root.join("user_word_events.jsonl"),
            "{\"word\":\"量測儀\",\"context\":\"需要校準量測儀數值\"}\n",
        )
        .unwrap();

        fs::write(
            data_dir.join("transitions_user.tsv"),
            "# transitions\n已存在\t規則\t25.0\tuser\texisting\n",
        )
        .unwrap();

        fs::write(
            root.join("user_dict.tsv"),
            "極簡\tㄐㄧˊ ㄐㄧㄢˇ\t750\tuser\tTSF-Selection\tㄐㄐ\n",
        )
        .unwrap();

        let cfg = DistillConfig::default();
        let report = scan_personal_memory_with_now(&root, &data_dir, &cfg, now);

        assert_eq!(report.cache_rows_scanned, 13);
        assert_eq!(report.event_rows_scanned, 1);

        let bigram_pairs: Vec<(&str, &str)> = report
            .bigrams
            .iter()
            .map(|b| (b.prev.as_str(), b.next.as_str()))
            .collect();

        assert!(bigram_pairs.contains(&("測試", "流程")));
        assert!(bigram_pairs.contains(&("流程", "驗證")));
        assert!(bigram_pairs.contains(&("量測", "儀器")));
        assert!(bigram_pairs.contains(&("校準", "參數")));

        // 驗證過期、負向、已存在、PII、ASCII、過長詞、自環皆被安全過濾
        assert!(!bigram_pairs.contains(&("已存在", "規則")));
        assert!(!bigram_pairs.contains(&("舊時", "搭配")));
        assert!(!bigram_pairs.contains(&("負向", "誤選")));
        assert!(!bigram_pairs.contains(&("0912", "電話")));
        assert!(!bigram_pairs.contains(&("CorelDRAW", "設定")));
        assert!(!bigram_pairs.contains(&("過長名詞片", "詞組")));
        assert!(!bigram_pairs.contains(&("重複", "重複")));

        for b in &report.bigrams {
            assert!(
                (12.0..=32.0).contains(&b.recommended_score),
                "分數必須嚴格落於 [12.0, 32.0]，實際 {}",
                b.recommended_score
            );
        }

        // 近期高頻未登錄詞僅保留「量測儀」（排除透明短語「我的」與已在 user_dict 的「極簡」）
        assert_eq!(report.recent_words.len(), 1);
        assert_eq!(report.recent_words[0].word, "量測儀");
        assert_eq!(report.recent_words[0].headcode, "ㄌㄘㄧ");
        assert_eq!(report.recent_words[0].hits, 4);
        assert_eq!(
            report.recent_words[0].context_hint,
            "需要校準量測儀數值"
        );

        let _ = fs::remove_dir_all(&root);
    }
}
