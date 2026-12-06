// SPDX-License-Identifier: Apache-2.0
//! 漢語／通用拼音動態規劃連續音節切分器
//!
//! 支援：
//! - 漢語拼音與通用拼音自動混打切分（以最少音節數優先，同音節數以片段平方長度總和最大為決策準則）
//! - 顯式隔音符號 `'`（如 `xi'an` 切為 `xi` + `an`，而非 `xian`）
//! - 顯式聲調標記（`'` 後接 `1..=5` 如 `si'4`，或音節尾 `1..=5` 如 `ni3hao3`）
//! - 打字未完成前綴保留於 `pending_tail`（如 `jhongw` ➔ `["jhong"]` + `pending_tail = "w"`）

use super::table::{
    is_valid_pinyin_prefix, pinyin_syllable_to_bopomofo_bases, MAX_PINYIN_SYLLABLE_LEN,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SegmentedSyllable {
    pub raw: String,
    pub bases: Vec<String>,
    pub explicit_tone: Option<char>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SegmentResult {
    pub syllables: Vec<SegmentedSyllable>,
    pub pending_tail: String,
    pub has_unmatched: bool,
}

/// 將輸入拼音字串正規化為小寫 ASCII（`ü` / `u:` 轉為 `v`）。
fn normalize_pinyin_input(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        match ch {
            'ü' | 'Ü' | 'ǖ' | 'ǘ' | 'ǚ' | 'ǜ' => out.push('v'),
            'u' | 'U' if i + 1 < chars.len() && chars[i + 1] == ':' => {
                out.push('v');
                i += 1;
            }
            'A'..='Z' => out.push(ch.to_ascii_lowercase()),
            'a'..='z' | '\'' | '1'..='5' => out.push(ch),
            _ => {}
        }
        i += 1;
    }
    out
}

/// 針對純小寫字母段執行動態規劃切分，允許尾部留有合法前綴（或於無法完全切分時標記）。
fn segment_alpha_chunk(chunk: &str, allow_pending_tail: bool) -> (Vec<String>, String, bool) {
    let n = chunk.len();
    if n == 0 {
        return (Vec::new(), String::new(), false);
    }

    // dp[i] = Some((syllable_count, score_sum_sq, prev_idx))
    // 目標：最小化 syllable_count；同 count 下最大化 sum(len^2)（偏好更長首節如 fang'an > fan'gan）
    let mut dp: Vec<Option<(usize, usize, usize)>> = vec![None; n + 1];
    dp[0] = Some((0, 0, 0));

    for i in 0..n {
        let Some((cnt_i, sq_i, _)) = dp[i] else {
            continue;
        };
        let max_end = (i + MAX_PINYIN_SYLLABLE_LEN).min(n);
        for j in (i + 1)..=max_end {
            let sub = &chunk[i..j];
            if !pinyin_syllable_to_bopomofo_bases(sub).is_empty() {
                let len = j - i;
                let cand_cnt = cnt_i + 1;
                let cand_sq = sq_i + len * len;
                let replace = match dp[j] {
                    None => true,
                    Some((best_cnt, best_sq, _)) => {
                        cand_cnt < best_cnt || (cand_cnt == best_cnt && cand_sq > best_sq)
                    }
                };
                if replace {
                    dp[j] = Some((cand_cnt, cand_sq, i));
                }
            }
        }
    }

    // 1. 優先尋找完整切分 dp[n]
    if dp[n].is_some() {
        return (reconstruct_dp(&dp, chunk, n), String::new(), false);
    }

    // 2. 若允許尾部未決前綴（僅最末段），尋找最大可切分起點 pos 使 chunk[pos..] 為合法拼音前綴
    if allow_pending_tail {
        let mut best_pos: Option<usize> = None;
        for pos in (0..n).rev() {
            if dp[pos].is_some() && is_valid_pinyin_prefix(&chunk[pos..]) {
                // 在同「1 個未決尾巴」下，優先保留盡可能多已完成音節（即最大 pos）
                best_pos = Some(pos);
                break;
            }
        }
        if let Some(pos) = best_pos {
            let syls = reconstruct_dp(&dp, chunk, pos);
            return (syls, chunk[pos..].to_string(), false);
        }
    }

    // 3. 無法切分為合法拼音（例如輸入英文單詞 "hello"）
    (Vec::new(), chunk.to_string(), true)
}

fn reconstruct_dp(dp: &[Option<(usize, usize, usize)>], chunk: &str, end: usize) -> Vec<String> {
    let mut parts = Vec::new();
    let mut cur = end;
    while cur > 0 {
        let (_, _, prev) = dp[cur].expect("dp path must exist");
        parts.push(chunk[prev..cur].to_string());
        cur = prev;
    }
    parts.reverse();
    parts
}

/// 切分完整輸入拼音串為音節與未決前綴序列。
pub fn segment_pinyin(input: &str) -> SegmentResult {
    let norm = normalize_pinyin_input(input);
    if norm.is_empty() {
        return SegmentResult::default();
    }

    let bytes = norm.as_bytes();
    let len = bytes.len();

    // 將輸入依 `'` 及聲調數字 `1..=5` 拆為連續字母區塊，並記住各區塊尾端附帶之顯式聲調
    struct ChunkSpec {
        alpha: String,
        tone: Option<char>,
    }

    let mut chunks: Vec<ChunkSpec> = Vec::new();
    let mut i = 0;
    while i < len {
        let b = bytes[i];
        if b == b'\'' {
            i += 1;
            if i < len && (b'1'..=b'5').contains(&bytes[i]) {
                if let Some(last) = chunks.last_mut() {
                    last.tone = Some(bytes[i] as char);
                }
                i += 1;
            }
            continue;
        }
        if (b'1'..=b'5').contains(&b) {
            if let Some(last) = chunks.last_mut() {
                last.tone = Some(b as char);
            }
            i += 1;
            continue;
        }
        let start = i;
        while i < len && bytes[i].is_ascii_lowercase() {
            i += 1;
        }
        let mut tone = None;
        if i < len && (b'1'..=b'5').contains(&bytes[i]) {
            tone = Some(bytes[i] as char);
            i += 1;
        } else if i + 1 < len && bytes[i] == b'\'' && (b'1'..=b'5').contains(&bytes[i + 1]) {
            tone = Some(bytes[i + 1] as char);
            i += 2;
        }
        chunks.push(ChunkSpec {
            alpha: norm[start..i_alpha_end(&norm, start)].to_string(),
            tone,
        });
    }

    let mut result = SegmentResult::default();
    let total_chunks = chunks.len();
    for (idx, spec) in chunks.into_iter().enumerate() {
        let is_last = idx + 1 == total_chunks;
        let allow_pending = is_last && spec.tone.is_none();
        let (syl_strs, tail, unmatched) = segment_alpha_chunk(&spec.alpha, allow_pending);
        if unmatched {
            result.has_unmatched = true;
            if !tail.is_empty() {
                result.pending_tail.push_str(&tail);
            }
            continue;
        }
        let syl_len = syl_strs.len();
        for (s_idx, raw_syl) in syl_strs.into_iter().enumerate() {
            let bases: Vec<String> = pinyin_syllable_to_bopomofo_bases(&raw_syl)
                .iter()
                .map(|&s| s.to_string())
                .collect();
            let explicit_tone = if s_idx + 1 == syl_len && tail.is_empty() {
                spec.tone
            } else {
                None
            };
            result.syllables.push(SegmentedSyllable {
                raw: raw_syl,
                bases,
                explicit_tone,
            });
        }
        if !tail.is_empty() {
            result.pending_tail = tail;
        }
    }

    result
}

fn i_alpha_end(s: &str, start: usize) -> usize {
    let bytes = s.as_bytes();
    let mut j = start;
    while j < bytes.len() && bytes[j].is_ascii_lowercase() {
        j += 1;
    }
    j
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_segment_hanyu_tongyong_mixed_and_pending() {
        let r1 = segment_pinyin("jhongwen");
        assert!(!r1.has_unmatched);
        assert!(r1.pending_tail.is_empty());
        assert_eq!(
            r1.syllables.iter().map(|s| s.raw.as_str()).collect::<Vec<_>>(),
            vec!["jhong", "wen"]
        );

        let r2 = segment_pinyin("siesie");
        assert_eq!(
            r2.syllables.iter().map(|s| s.raw.as_str()).collect::<Vec<_>>(),
            vec!["sie", "sie"]
        );
        assert_eq!(r2.syllables[0].bases, vec!["ㄒㄧㄝ"]);

        let r3 = segment_pinyin("cingwun");
        assert_eq!(
            r3.syllables.iter().map(|s| s.raw.as_str()).collect::<Vec<_>>(),
            vec!["cing", "wun"]
        );

        // 混打中段未決前綴
        let r4 = segment_pinyin("zhongw");
        assert_eq!(
            r4.syllables.iter().map(|s| s.raw.as_str()).collect::<Vec<_>>(),
            vec!["zhong"]
        );
        assert_eq!(r4.pending_tail, "w");

        // 隔音符號與顯式聲調
        let r5 = segment_pinyin("xi'an");
        assert_eq!(
            r5.syllables.iter().map(|s| s.raw.as_str()).collect::<Vec<_>>(),
            vec!["xi", "an"]
        );

        let r6 = segment_pinyin("si'4");
        assert_eq!(r6.syllables.len(), 1);
        assert_eq!(r6.syllables[0].bases, vec!["ㄙ", "ㄒㄧ"]);
        assert_eq!(r6.syllables[0].explicit_tone, Some('4'));

        // si / ci 雙軌基音
        let r7 = segment_pinyin("sihuan");
        assert_eq!(r7.syllables[0].bases, vec!["ㄙ", "ㄒㄧ"]);
        assert_eq!(r7.syllables[1].bases, vec!["ㄏㄨㄢ"]);

        // fangan -> fang + an (而非 fan + gan)
        let r8 = segment_pinyin("fangan");
        assert_eq!(
            r8.syllables.iter().map(|s| s.raw.as_str()).collect::<Vec<_>>(),
            vec!["fang", "an"]
        );
    }
}
