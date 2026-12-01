// SPDX-License-Identifier: Apache-2.0
// Copyright (c) 2026 RuhI Project Contributors
//
//! `korean::dubeolsik` — 韓語標準二套式鍵盤（KS X 5002 / 두벌식）諺文自動機
//!
//! 支援標準兩套式（左子音右母音）與 Shift 緊音（ㄲ/ㄸ/ㅃ/ㅆ/ㅉ）及二重母音（ㅒ/ㅖ），
//! 並完整實作複合母音、複合終聲與連音自動拆字（도깨비불 / Dokkaebibul resyllabification）。

use crate::korean::jamo::{compose, CHOSEONG, JUNGSEONG};

#[derive(Debug, Clone, Copy)]
enum DubeolKey {
    Consonant { choseong: usize, jongseong: Option<usize> },
    Vowel { jungseong: usize },
}

fn map_dubeolsik_key(ch: char) -> Option<DubeolKey> {
    let norm = match ch {
        'R' | 'E' | 'Q' | 'T' | 'W' | 'O' | 'P' => ch,
        c if c.is_ascii_uppercase() => c.to_ascii_lowercase(),
        c => c,
    };
    match norm {
        // 子音（左側鍵位）
        'r' => Some(DubeolKey::Consonant { choseong: 0, jongseong: Some(1) }),   // ㄱ
        'R' => Some(DubeolKey::Consonant { choseong: 1, jongseong: Some(2) }),   // ㄲ
        's' => Some(DubeolKey::Consonant { choseong: 2, jongseong: Some(4) }),   // ㄴ
        'e' => Some(DubeolKey::Consonant { choseong: 3, jongseong: Some(7) }),   // ㄷ
        'E' => Some(DubeolKey::Consonant { choseong: 4, jongseong: None }),      // ㄸ (不可作終聲)
        'f' => Some(DubeolKey::Consonant { choseong: 5, jongseong: Some(8) }),   // ㄹ
        'a' => Some(DubeolKey::Consonant { choseong: 6, jongseong: Some(16) }),  // ㅁ
        'q' => Some(DubeolKey::Consonant { choseong: 7, jongseong: Some(17) }),  // ㅂ
        'Q' => Some(DubeolKey::Consonant { choseong: 8, jongseong: None }),      // ㅃ (不可作終聲)
        't' => Some(DubeolKey::Consonant { choseong: 9, jongseong: Some(19) }),  // ㅅ
        'T' => Some(DubeolKey::Consonant { choseong: 10, jongseong: Some(20) }), // ㅆ
        'd' => Some(DubeolKey::Consonant { choseong: 11, jongseong: Some(21) }), // ㅇ
        'w' => Some(DubeolKey::Consonant { choseong: 12, jongseong: Some(22) }), // ㅈ
        'W' => Some(DubeolKey::Consonant { choseong: 13, jongseong: None }),     // ㅉ (不可作終聲)
        'c' => Some(DubeolKey::Consonant { choseong: 14, jongseong: Some(23) }), // ㅊ
        'z' => Some(DubeolKey::Consonant { choseong: 15, jongseong: Some(24) }), // ㅋ
        'x' => Some(DubeolKey::Consonant { choseong: 16, jongseong: Some(25) }), // ㅌ
        'v' => Some(DubeolKey::Consonant { choseong: 17, jongseong: Some(26) }), // ㅍ
        'g' => Some(DubeolKey::Consonant { choseong: 18, jongseong: Some(27) }), // ㅎ

        // 母音（右側鍵位）
        'k' => Some(DubeolKey::Vowel { jungseong: 0 }),  // ㅏ
        'o' => Some(DubeolKey::Vowel { jungseong: 1 }),  // ㅐ
        'i' => Some(DubeolKey::Vowel { jungseong: 2 }),  // ㅑ
        'O' => Some(DubeolKey::Vowel { jungseong: 3 }),  // ㅒ
        'j' => Some(DubeolKey::Vowel { jungseong: 4 }),  // ㅓ
        'p' => Some(DubeolKey::Vowel { jungseong: 5 }),  // ㅔ
        'u' => Some(DubeolKey::Vowel { jungseong: 6 }),  // ㅕ
        'P' => Some(DubeolKey::Vowel { jungseong: 7 }),  // ㅖ
        'h' => Some(DubeolKey::Vowel { jungseong: 8 }),  // ㅗ
        'y' => Some(DubeolKey::Vowel { jungseong: 12 }), // ㅛ
        'n' => Some(DubeolKey::Vowel { jungseong: 13 }), // ㅜ
        'b' => Some(DubeolKey::Vowel { jungseong: 17 }), // ㅠ
        'm' => Some(DubeolKey::Vowel { jungseong: 18 }), // ㅡ
        'l' => Some(DubeolKey::Vowel { jungseong: 20 }), // ㅣ
        _ => None,
    }
}

fn combine_vowel(v1: usize, v2: usize) -> Option<usize> {
    match (v1, v2) {
        (8, 0) => Some(9),   // ㅗ + ㅏ = ㅘ
        (8, 1) => Some(10),  // ㅗ + ㅐ = ㅙ
        (8, 20) => Some(11), // ㅗ + ㅣ = ㅚ
        (13, 4) => Some(14), // ㅜ + ㅓ = ㅝ
        (13, 5) => Some(15), // ㅜ + ㅔ = ㅞ
        (13, 20) => Some(16),// ㅜ + ㅣ = ㅟ
        (18, 20) => Some(19),// ㅡ + ㅣ = ㅢ
        _ => None,
    }
}

fn combine_coda(t1: usize, t2: usize) -> Option<usize> {
    match (t1, t2) {
        (1, 19) => Some(3),   // ㄱ + ㅅ = ㄳ
        (4, 22) => Some(5),   // ㄴ + ㅈ = ㄵ
        (4, 27) => Some(6),   // ㄴ + ㅎ = ㄶ
        (8, 1) => Some(9),    // ㄹ + ㄱ = ㄺ
        (8, 16) => Some(10),  // ㄹ + ㅁ = ㄻ
        (8, 17) => Some(11),  // ㄹ + ㅂ = ㄼ
        (8, 19) => Some(12),  // ㄹ + ㅅ = ㄽ
        (8, 25) => Some(13),  // ㄹ + ㅌ = ㄾ
        (8, 26) => Some(14),  // ㄹ + ㅍ = ㄿ
        (8, 27) => Some(15),  // ㄹ + ㅎ = ㅀ
        (17, 19) => Some(18), // ㅂ + ㅅ = ㅄ
        _ => None,
    }
}

fn jongseong_to_choseong(t: usize) -> Option<usize> {
    match t {
        1 => Some(0),
        2 => Some(1),
        4 => Some(2),
        7 => Some(3),
        8 => Some(5),
        16 => Some(6),
        17 => Some(7),
        19 => Some(9),
        20 => Some(10),
        21 => Some(11),
        22 => Some(12),
        23 => Some(14),
        24 => Some(15),
        25 => Some(16),
        26 => Some(17),
        27 => Some(18),
        _ => None,
    }
}

fn split_compound_coda(t: usize) -> Option<(usize, usize)> {
    match t {
        3 => Some((1, 9)),   // ㄳ -> ㄱ + ㅅ
        5 => Some((4, 12)),  // ㄵ -> ㄴ + ㅈ
        6 => Some((4, 18)),  // ㄶ -> ㄴ + ㅎ
        9 => Some((8, 0)),   // ㄺ -> ㄹ + ㄱ
        10 => Some((8, 6)),  // ㄻ -> ㄹ + ㅁ
        11 => Some((8, 7)),  // ㄼ -> ㄹ + ㅂ
        12 => Some((8, 9)),  // ㄽ -> ㄹ + ㅅ
        13 => Some((8, 16)), // ㄾ -> ㄹ + ㅌ
        14 => Some((8, 17)), // ㄿ -> ㄹ + ㅍ
        15 => Some((8, 18)), // ㅀ -> ㄹ + ㅎ
        18 => Some((17, 9)), // ㅄ -> ㅂ + ㅅ
        _ => None,
    }
}

#[derive(Debug, Clone, Copy)]
enum HangulState {
    Empty,
    ConsonantOnly(usize),
    StandaloneVowel(usize),
    ConsonantVowel(usize, usize),
    ConsonantVowelCoda(usize, usize, usize),
}

fn push_syllable(out: &mut String, l: usize, v: usize, t: usize) {
    if let Some(c) = compose(l, v, t) {
        out.push(c);
    }
}

fn flush_state(state: HangulState, out: &mut String) {
    match state {
        HangulState::Empty => {}
        HangulState::ConsonantOnly(l) => out.push(CHOSEONG[l].compat),
        HangulState::StandaloneVowel(v) => out.push(JUNGSEONG[v].compat),
        HangulState::ConsonantVowel(l, v) => push_syllable(out, l, v, 0),
        HangulState::ConsonantVowelCoda(l, v, t) => push_syllable(out, l, v, t),
    }
}

/// 將二套式英文鍵位序列即時組合為現代標準諺文字串
pub fn compose_dubeolsik(raw_keys: &str) -> String {
    let mut out = String::new();
    let mut state = HangulState::Empty;

    for ch in raw_keys.chars() {
        let Some(key) = map_dubeolsik_key(ch) else {
            flush_state(state, &mut out);
            state = HangulState::Empty;
            out.push(ch);
            continue;
        };

        state = match (state, key) {
            (HangulState::Empty, DubeolKey::Consonant { choseong, .. }) => {
                HangulState::ConsonantOnly(choseong)
            }
            (HangulState::Empty, DubeolKey::Vowel { jungseong }) => {
                HangulState::StandaloneVowel(jungseong)
            }

            (HangulState::ConsonantOnly(l), DubeolKey::Vowel { jungseong }) => {
                HangulState::ConsonantVowel(l, jungseong)
            }
            (HangulState::ConsonantOnly(l), DubeolKey::Consonant { choseong, .. }) => {
                out.push(CHOSEONG[l].compat);
                HangulState::ConsonantOnly(choseong)
            }

            (HangulState::StandaloneVowel(v), DubeolKey::Vowel { jungseong }) => {
                if let Some(combined) = combine_vowel(v, jungseong) {
                    HangulState::StandaloneVowel(combined)
                } else {
                    out.push(JUNGSEONG[v].compat);
                    HangulState::StandaloneVowel(jungseong)
                }
            }
            (HangulState::StandaloneVowel(v), DubeolKey::Consonant { choseong, .. }) => {
                out.push(JUNGSEONG[v].compat);
                HangulState::ConsonantOnly(choseong)
            }

            (HangulState::ConsonantVowel(l, v), DubeolKey::Vowel { jungseong }) => {
                if let Some(combined) = combine_vowel(v, jungseong) {
                    HangulState::ConsonantVowel(l, combined)
                } else {
                    push_syllable(&mut out, l, v, 0);
                    HangulState::StandaloneVowel(jungseong)
                }
            }
            (HangulState::ConsonantVowel(l, v), DubeolKey::Consonant { choseong, jongseong }) => {
                if let Some(t) = jongseong {
                    HangulState::ConsonantVowelCoda(l, v, t)
                } else {
                    push_syllable(&mut out, l, v, 0);
                    HangulState::ConsonantOnly(choseong)
                }
            }

            (HangulState::ConsonantVowelCoda(l, v, t), DubeolKey::Vowel { jungseong }) => {
                if let Some((kept_t, moved_l)) = split_compound_coda(t) {
                    push_syllable(&mut out, l, v, kept_t);
                    HangulState::ConsonantVowel(moved_l, jungseong)
                } else if let Some(moved_l) = jongseong_to_choseong(t) {
                    push_syllable(&mut out, l, v, 0);
                    HangulState::ConsonantVowel(moved_l, jungseong)
                } else {
                    push_syllable(&mut out, l, v, t);
                    HangulState::StandaloneVowel(jungseong)
                }
            }
            (
                HangulState::ConsonantVowelCoda(l, v, t),
                DubeolKey::Consonant { choseong, jongseong },
            ) => {
                if let Some(t2) = jongseong {
                    if let Some(comb_t) = combine_coda(t, t2) {
                        HangulState::ConsonantVowelCoda(l, v, comb_t)
                    } else {
                        push_syllable(&mut out, l, v, t);
                        HangulState::ConsonantOnly(choseong)
                    }
                } else {
                    push_syllable(&mut out, l, v, t);
                    HangulState::ConsonantOnly(choseong)
                }
            }
        };
    }

    flush_state(state, &mut out);
    out
}

/// 退回最後 1 個完整諺文音節（或未完成相容字母）對應之原始鍵位前綴（供 Shift+BackSpace 使用）
pub fn pop_last_syllable_keys(raw_keys: &str) -> String {
    let cur_len = compose_dubeolsik(raw_keys).chars().count();
    if cur_len <= 1 {
        return String::new();
    }
    let chars: Vec<char> = raw_keys.chars().collect();
    for end in (0..chars.len()).rev() {
        let prefix: String = chars[..end].iter().collect();
        if compose_dubeolsik(&prefix).chars().count() < cur_len {
            return prefix;
        }
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dubeolsik_basic_and_tense_composition() {
        assert_eq!(compose_dubeolsik("gksrmf"), "한글");
        assert_eq!(compose_dubeolsik("gksrnr"), "한국");
        assert_eq!(compose_dubeolsik("dkssudgktpdy"), "안녕하세요");
        assert_eq!(compose_dubeolsik("rkatkgkqslek"), "감사합니다");
        assert_eq!(compose_dubeolsik("tneh"), "수도");

        // Shift 緊音與二重母音
        assert_eq!(compose_dubeolsik("Qkd"), "빵");
        assert_eq!(compose_dubeolsik("Ekr"), "딱");
        assert_eq!(compose_dubeolsik("Rka"), "깜");
        assert_eq!(compose_dubeolsik("dP"), "예");
        assert_eq!(compose_dubeolsik("rkEk"), "가따");
    }

    #[test]
    fn test_dubeolsik_compound_vowels_codas_and_dokkaebibul() {
        // 複合母音
        assert_eq!(compose_dubeolsik("dhk"), "와");
        assert_eq!(compose_dubeolsik("dnj"), "워");
        assert_eq!(compose_dubeolsik("dml"), "의");
        assert_eq!(compose_dubeolsik("dhkT"), "왔");

        // 複合終聲與連音拆分 (도깨비불 / Dokkaebibul)
        assert_eq!(compose_dubeolsik("ekfr"), "닭");
        assert_eq!(compose_dubeolsik("ekfrk"), "달가");
        assert_eq!(compose_dubeolsik("rkqt"), "값");
        assert_eq!(compose_dubeolsik("rkqtl"), "갑시");
        assert_eq!(compose_dubeolsik("gksk"), "하나");

        // 退格還原：ekfrk ("달가") -> 退 1 鍵 -> ekfr ("닭")
        assert_eq!(compose_dubeolsik("ekfrk".strip_suffix('k').unwrap()), "닭");
    }

    #[test]
    fn test_dubeolsik_pop_last_syllable_keys() {
        assert_eq!(pop_last_syllable_keys("gksrmf"), "gks");
        assert_eq!(compose_dubeolsik(&pop_last_syllable_keys("gksrmf")), "한");
        assert_eq!(pop_last_syllable_keys("gks"), "");
    }
}
