// SPDX-License-Identifier: Apache-2.0
// ruhi-core/src/router/candidate_ranker.rs — 跨平台單一事實來源之中文 ↓ 候選字詞收集、尺度校準、近期慣用 MRU 與三模式排序器
//
// 供 `ruhi-session`（Linux IBus / Android）與 `ruhi-tsf`（Windows TSF）共同呼叫，
// 徹底根絕多平台候選排序分叉；絕不修改詞庫權重或 Viterbi 解碼分數。

use std::collections::HashSet;

use crate::lexicon::{LexiconEntry, LexiconManager};
use crate::router::cache_lm::lookup_candidate_recency_boost_for_key;

/// 跨平台統一之按 `↓` 選字候選排序策略。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CandidatePriority {
    /// 頻率與近期慣用優先（預設・類 Gboard）：單字與多字詞經長度刻度校準後混排，近期選用自動往前排。
    #[default]
    Frequency,
    /// 同音詞優先（經典 Windows 整詞挑選風格）：一律先列多字同音詞，後面再接單字；同組內仍支援近期選用往前排。
    WordFirst,
    /// 同音字優先（搭配整句聯動重估）：一律先列游標處單字同音字，後面再接多字詞；同組內仍支援近期選用往前排。
    CharFirst,
}

impl CandidatePriority {
    pub fn from_str_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "word_first" | "word" | "words" => Self::WordFirst,
            "char_first" | "char" | "chars" => Self::CharFirst,
            _ => Self::Frequency,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Frequency => "frequency",
            Self::WordFirst => "word_first",
            Self::CharFirst => "char_first",
        }
    }
}

/// `Frequency` 模式專用之候選字詞顯示刻度校準（絕不改動詞庫先驗權重或 Viterbi 解碼）。
#[inline]
pub fn effective_candidate_display_weight(freq_weight: u32, char_len: usize) -> f64 {
    let len_cal = match char_len {
        0 | 1 => 0.0,
        2 => 200.0,
        3 => 260.0,
        _ => 300.0,
    };
    (freq_weight as f64) + len_cal
}

#[derive(Clone)]
struct RankedCandidate {
    word: String,
    is_exact_tone: bool,
    freq_weight: u32,
    recency_boost: f64,
    is_multi_char: bool,
    char_len: usize,
    orig_idx: usize,
}

/// 針對已收集之候選字詞清單，依 `priority` 與可選之近期慣用 MRU（`cache_lm_key`）排序去重。
pub fn rank_cjk_down_candidates(
    lexicon: &LexiconManager,
    pending_syllables: &[Option<String>],
    target_idx: usize,
    raw_cands: Vec<String>,
    priority: CandidatePriority,
    cache_lm_key: Option<usize>,
    now_secs: u64,
) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut ranked = Vec::with_capacity(raw_cands.len());

    for (orig_idx, cand) in raw_cands.into_iter().enumerate() {
        if cand.is_empty() || !seen.insert(cand.clone()) {
            continue;
        }
        let char_len = cand.chars().count();
        let expected_bpm: Option<String> = if target_idx + char_len <= pending_syllables.len() {
            let sub: Vec<&str> = pending_syllables[target_idx..target_idx + char_len]
                .iter()
                .filter_map(|s| s.as_deref())
                .collect();
            (sub.len() == char_len).then(|| sub.join(" "))
        } else {
            None
        };
        let norm_expected = expected_bpm
            .as_deref()
            .map(LexiconEntry::normalize_bpm);

        let mut exact_wt: Option<u32> = None;
        let mut any_wt: u32 = 0;
        lexicon.for_each_word_match(&cand, |e| {
            any_wt = any_wt.max(e.weight);
            let matched = match norm_expected.as_deref() {
                Some(exp) => LexiconEntry::normalize_bpm(e.bopomofo) == exp,
                None => true,
            };
            if matched {
                exact_wt = Some(exact_wt.map_or(e.weight, |prev| prev.max(e.weight)));
            }
        });

        let is_exact_tone = if expected_bpm.is_some() {
            exact_wt.is_some()
        } else {
            true
        };
        let freq_weight = exact_wt.unwrap_or(any_wt);
        let recency_boost = cache_lm_key
            .map_or(0.0, |key| lookup_candidate_recency_boost_for_key(key, &cand, now_secs));

        ranked.push(RankedCandidate {
            word: cand,
            is_exact_tone,
            freq_weight,
            recency_boost,
            is_multi_char: char_len > 1,
            char_len,
            orig_idx,
        });
    }

    ranked.sort_by(|a, b| match priority {
        CandidatePriority::Frequency => {
            let score_a = effective_candidate_display_weight(a.freq_weight, a.char_len) + a.recency_boost;
            let score_b = effective_candidate_display_weight(b.freq_weight, b.char_len) + b.recency_boost;
            b.is_exact_tone
                .cmp(&a.is_exact_tone)
                .then_with(|| score_b.total_cmp(&score_a))
                .then_with(|| b.is_multi_char.cmp(&a.is_multi_char))
                .then_with(|| b.char_len.cmp(&a.char_len))
                .then_with(|| a.orig_idx.cmp(&b.orig_idx))
        }
        CandidatePriority::WordFirst => {
            let score_a = (a.freq_weight as f64) + a.recency_boost;
            let score_b = (b.freq_weight as f64) + b.recency_boost;
            b.is_multi_char
                .cmp(&a.is_multi_char)
                .then_with(|| b.is_exact_tone.cmp(&a.is_exact_tone))
                .then_with(|| b.char_len.cmp(&a.char_len))
                .then_with(|| score_b.total_cmp(&score_a))
                .then_with(|| a.orig_idx.cmp(&b.orig_idx))
        }
        CandidatePriority::CharFirst => {
            let score_a = (a.freq_weight as f64) + a.recency_boost;
            let score_b = (b.freq_weight as f64) + b.recency_boost;
            a.is_multi_char
                .cmp(&b.is_multi_char)
                .then_with(|| b.is_exact_tone.cmp(&a.is_exact_tone))
                .then_with(|| score_b.total_cmp(&score_a))
                .then_with(|| b.char_len.cmp(&a.char_len))
                .then_with(|| a.orig_idx.cmp(&b.orig_idx))
        }
    });

    ranked.into_iter().map(|r| r.word).collect()
}

/// 嚴格自 `target_idx` 向右收集 2..=4 字同音詞（精準聲調與近聲調）及單字同音字，並依 `priority` 統一排序。
///
/// 不會向左跨越詞界拉回左側詞彙，確保如「我去台|北」不會把「台北」拉進「北」的候選清單。
pub fn collect_and_rank_cjk_down_candidates(
    lexicon: &LexiconManager,
    chars: &[char],
    pending_syllables: &[Option<String>],
    pending_segments: &[(usize, usize, String, String)],
    target_idx: usize,
    priority: CandidatePriority,
    cache_lm_key: Option<usize>,
    now_secs: u64,
) -> ((usize, usize), Vec<String>) {
    if chars.is_empty() || target_idx >= chars.len() {
        return ((0, 0), Vec::new());
    }

    let mut merged_raw: Vec<String> = Vec::new();
    let mut longest_right_span: Option<usize> = None;

    for span_len in (2..=4).rev() {
        if target_idx + span_len <= chars.len() && target_idx + span_len <= pending_syllables.len() {
            let sub_syls: Vec<&str> = pending_syllables[target_idx..target_idx + span_len]
                .iter()
                .filter_map(|s| s.as_deref())
                .collect();
            if sub_syls.len() == span_len {
                let bpm_seq = sub_syls.join(" ");
                let mut span_matched = false;
                lexicon.for_each_bopomofo_match(&bpm_seq, true, |e| {
                    if e.word.chars().count() == span_len {
                        span_matched = true;
                        if !merged_raw.iter().any(|w| w == e.word) {
                            merged_raw.push(e.word.to_string());
                        }
                    }
                });
                if span_matched && longest_right_span.is_none() {
                    longest_right_span = Some(span_len);
                }
            }
        }
    }

    let matched_seg = pending_segments
        .iter()
        .find(|s| s.0 == target_idx && (s.1 - s.0) >= 2 && s.1 <= chars.len())
        .cloned();

    if let Some((_, _, ref word, ref bpm)) = matched_seg {
        for w in lexicon.lookup_word_homophones_with_bpm(word, Some(bpm)) {
            if !merged_raw.contains(&w) {
                merged_raw.push(w);
            }
        }
    } else if let Some(span) = longest_right_span {
        if target_idx + span <= pending_syllables.len() {
            let sub_syls: Vec<&str> = pending_syllables[target_idx..target_idx + span]
                .iter()
                .filter_map(|s| s.as_deref())
                .collect();
            if sub_syls.len() == span {
                let span_word: String = chars[target_idx..target_idx + span].iter().collect();
                let bpm_seq = sub_syls.join(" ");
                for w in lexicon.lookup_word_homophones_with_bpm(&span_word, Some(&bpm_seq)) {
                    if !merged_raw.contains(&w) {
                        merged_raw.push(w);
                    }
                }
            }
        }
    }

    let char_syl = pending_syllables.get(target_idx).and_then(|s| s.as_deref());
    for c in lexicon.lookup_char_candidates_with_bpm(chars[target_idx], char_syl) {
        if !merged_raw.contains(&c) {
            merged_raw.push(c);
        }
    }

    if merged_raw.is_empty() {
        return ((target_idx, (target_idx + 1).min(chars.len())), Vec::new());
    }

    let max_span = matched_seg
        .as_ref()
        .map(|s| s.1 - s.0)
        .into_iter()
        .chain(longest_right_span)
        .max()
        .unwrap_or(1);
    let target_range = (target_idx, (target_idx + max_span).min(chars.len()));
    let sorted = rank_cjk_down_candidates(
        lexicon,
        pending_syllables,
        target_idx,
        merged_raw,
        priority,
        cache_lm_key,
        now_secs,
    );
    (target_range, sorted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::router::cache_lm::{current_unix_secs, record_correction_for_key, remove_key};
    use std::path::Path;

    fn load_test_lexicon() -> LexiconManager {
        let mut lex = LexiconManager::new();
        let data_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../ruhi_lexicon/data");
        let bin_path = data_dir.join("lexicon_core.bin");
        let tsv_path = data_dir.join("lexicon_core.tsv");
        if bin_path.exists() {
            let _ = lex.load_core_mmap(&bin_path, Some(&tsv_path));
        } else {
            let _ = lex.load_tsv(&tsv_path, "core");
        }
        lex
    }

    #[test]
    fn test_candidate_priority_modes_yiji_and_mru_261223() {
        let lex = load_test_lexicon();
        let chars: Vec<char> = "已極".chars().collect();
        let syls = vec![Some("ㄧˇ".to_string()), Some("ㄐㄧˊ".to_string())];
        let segs = vec![(0, 2, "已極".to_string(), "ㄧˇ ㄐㄧˊ".to_string())];
        let now = current_unix_secs();

        // 1. Frequency (default): 以及 #1, 以/已 & 已極 on page 1 ahead of literary 矣/蟻/倚
        let (rng_freq, c_freq) = collect_and_rank_cjk_down_candidates(
            &lex,
            &chars,
            &syls,
            &segs,
            0,
            CandidatePriority::Frequency,
            None,
            now,
        );
        assert_eq!(rng_freq, (0, 2));
        assert_eq!(c_freq.first().map(|s| s.as_str()), Some("以及"), "got: {:?}", &c_freq[..c_freq.len().min(12)]);
        let page1 = &c_freq[..c_freq.len().min(10)];
        assert!(page1.contains(&"以".to_string()), "page1={page1:?}");
        assert!(page1.contains(&"已".to_string()), "page1={page1:?}");
        assert!(page1.contains(&"已極".to_string()), "page1={page1:?}");
        let pos_yiji = c_freq.iter().position(|w| w == "已極").unwrap();
        let pos_yi_lit = c_freq.iter().position(|w| w == "矣").unwrap();
        assert!(pos_yiji < pos_yi_lit, "已極 ({pos_yiji}) should outrank 矣 ({pos_yi_lit}) in frequency mode");

        // 2. WordFirst: ALL multi-char words (exact + near tone) precede ALL single chars
        let (_, c_word) = collect_and_rank_cjk_down_candidates(
            &lex,
            &chars,
            &syls,
            &segs,
            0,
            CandidatePriority::WordFirst,
            None,
            now,
        );
        let first_char_idx = c_word.iter().position(|w| w.chars().count() == 1).unwrap();
        assert!(
            c_word[..first_char_idx].iter().all(|w| w.chars().count() >= 2),
            "expected all leading entries in WordFirst to be multi-char"
        );
        assert!(
            c_word[first_char_idx..].iter().all(|w| w.chars().count() == 1),
            "expected no multi-char entries after first single char in WordFirst"
        );
        for w in ["以及", "已極", "乙級", "亦即"] {
            let p = c_word.iter().position(|x| x == w).unwrap_or_else(|| panic!("missing {w} in {c_word:?}"));
            assert!(p < first_char_idx, "{w} ({p}) should precede first single char ({first_char_idx})");
        }

        // 3. CharFirst: ALL single chars precede ALL multi-char words
        let (_, c_char) = collect_and_rank_cjk_down_candidates(
            &lex,
            &chars,
            &syls,
            &segs,
            0,
            CandidatePriority::CharFirst,
            None,
            now,
        );
        let first_word_idx = c_char.iter().position(|w| w.chars().count() >= 2).unwrap();
        assert!(
            c_char[..first_word_idx].iter().all(|w| w.chars().count() == 1),
            "expected all leading entries in CharFirst to be single chars"
        );
        assert!(
            c_char[first_word_idx..].iter().all(|w| w.chars().count() >= 2),
            "expected no single char entries after first word in CharFirst"
        );

        // 4. MRU boost: picking 乙級 promotes it to #1 in Frequency and WordFirst; picking 椅 promotes it in CharFirst
        let key = 0xDEAD_BEEF_0041usize;
        remove_key(key);
        record_correction_for_key(key, "", "已極", "乙級", "", now);
        let (_, c_freq_mru) = collect_and_rank_cjk_down_candidates(
            &lex,
            &chars,
            &syls,
            &segs,
            0,
            CandidatePriority::Frequency,
            Some(key),
            now + 1,
        );
        assert_eq!(c_freq_mru.first().map(|s| s.as_str()), Some("乙級"), "MRU freq got: {:?}", &c_freq_mru[..8]);

        let (_, c_word_mru) = collect_and_rank_cjk_down_candidates(
            &lex,
            &chars,
            &syls,
            &segs,
            0,
            CandidatePriority::WordFirst,
            Some(key),
            now + 1,
        );
        assert_eq!(c_word_mru.first().map(|s| s.as_str()), Some("乙級"), "MRU word got: {:?}", &c_word_mru[..8]);

        // Disabled cache_lm_key=None ignores MRU
        let (_, c_freq_no_mru) = collect_and_rank_cjk_down_candidates(
            &lex,
            &chars,
            &syls,
            &segs,
            0,
            CandidatePriority::Frequency,
            None,
            now + 1,
        );
        assert_eq!(c_freq_no_mru.first().map(|s| s.as_str()), Some("以及"));

        record_correction_for_key(key, "", "以", "椅", "", now + 2);
        let (_, c_char_mru) = collect_and_rank_cjk_down_candidates(
            &lex,
            &chars,
            &syls,
            &segs,
            0,
            CandidatePriority::CharFirst,
            Some(key),
            now + 3,
        );
        assert_eq!(c_char_mru.first().map(|s| s.as_str()), Some("椅"), "MRU char got: {:?}", &c_char_mru[..8]);

        remove_key(key);
    }
}
