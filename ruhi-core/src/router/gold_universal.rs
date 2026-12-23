//! RuhI 1.0 真通用智慧型輸入仲裁器與容錯詞格建構器 (`gold_universal.rs`)
//!
//! 整合兩大核心能力：
//! 1. 聲調遺漏容錯詞格 (`parse_hsu_fuzzy_slots` + `build_tone_forgiving_hybrid_dag`)：
//!    區分「顯式聲調鍵結算」與「無聲調自動結算」，保留前者精確聲調約束並對後者開放跨聲調複合詞搜尋。
//! 2. 零切換通用盲打多軌仲裁 (`arbitrate_universal_keystream`)：
//!    於歐文／未切出輸入法狀態下平行評估 English / 許氏雙拼 / 標準大千 / 日文羅馬字，
//!    結合 `WesternLexicon`、`LatticeDAG`、`ViterbiRouter`（含 `GOLD LM` 與 `RLNM0001`）及安全白名單護欄，
//!    在不誤劫正常英文、網址、路徑與程式碼識別字的前提下，自動救援中文與日文盲打鍵序。

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use crate::engine::RuhiEngine;
use crate::fsm::mandarin_syllables::is_valid_mandarin_syllable;
use crate::fsm::{HsuFSM, HsuSyllable};
use crate::japanese::JapaneseEngine;
use crate::lexicon::LexiconManager;
use crate::router::lattice::{LatticeDAG, LatticeNode, PinyinSlot};

/// 容錯鍵盤解析結果，清楚記錄每個音節槽位的顯式聲調或隱式自動結算狀態。
#[derive(Debug, Clone)]
pub struct FuzzyKeyParse {
    pub committed_slots: Vec<PinyinSlot>,
    pub pending_slot: Option<PinyinSlot>,
    pub explicit_tones: usize,
    pub implicit_flushes: usize,
    pub invalid_keys: usize,
}

impl FuzzyKeyParse {
    /// 將已結算與未決槽位合併為完整待解碼音節槽位列表。
    pub fn into_all_slots(mut self) -> Vec<PinyinSlot> {
        if let Some(pending) = self.pending_slot.take() {
            self.committed_slots.push(pending);
        }
        self.committed_slots
    }
}

/// 通用盲打多軌仲裁之語種與鍵盤軌道識別。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UniversalTrack {
    English,
    ZhTwHsu,
    ZhTwStandard,
    JaJpRomaji,
}

impl UniversalTrack {
    pub fn as_str(&self) -> &'static str {
        match self {
            UniversalTrack::English => "english",
            UniversalTrack::ZhTwHsu => "zh_tw_hsu",
            UniversalTrack::ZhTwStandard => "zh_tw_standard",
            UniversalTrack::JaJpRomaji => "ja_jp_romaji",
        }
    }
}

/// 通用盲打仲裁輸出結果。
#[derive(Debug, Clone, Serialize)]
pub struct UniversalArbitrationResult {
    pub track: UniversalTrack,
    pub text: String,
    pub confidence: f64,
    pub en_coverage: f64,
    pub candidate_score: f64,
    pub rescued: bool,
}

#[inline]
fn slot_from_syllable(syl: HsuSyllable, explicit_tone: Option<char>) -> PinyinSlot {
    let base = format!("{}{}{}", syl.initial, syl.medial, syl.final_part);
    PinyinSlot {
        bases: vec![base],
        explicit_tone,
    }
}

/// 具原始鍵區間資訊之許氏容錯音節槽位。
#[derive(Debug, Clone)]
pub struct FuzzySlotWithRaw {
    pub slot: PinyinSlot,
    pub raw_start: usize,
    pub raw_end: usize,
    pub raw_span: String,
}

/// 僅針對常見專有全大寫技術縮寫（全小寫輸入時）自動正規化為全大寫；一般單字（如 `gold`、`rust`、`book`）維持原貌。
pub fn canonicalize_rescued_english_token(tok: &str) -> String {
    if !tok.is_empty() && tok.bytes().all(|b| b.is_ascii_lowercase()) {
        let is_upper_acronym = matches!(
            tok,
            "ai" | "llm" | "ml" | "rag" | "nlp" | "api" | "sdk" | "cli" | "gui"
                | "cpu" | "gpu" | "npu" | "tpu" | "ram" | "rom" | "ssd" | "hdd" | "usb"
                | "sql" | "html" | "css" | "xml" | "json" | "yaml" | "http" | "https"
                | "ssh" | "ssl" | "tls" | "tcp" | "udp" | "dns" | "vpn" | "cdn" | "jwt"
                | "ide" | "ime" | "tsf" | "ffi" | "abi" | "ast" | "dag" | "wasm"
                | "os" | "ui" | "ux" | "url" | "uri" | "ip" | "pdf" | "png" | "jpg"
                | "svg" | "apk" | "csv" | "tsv" | "db" | "io"
        );
        if is_upper_acronym {
            return tok.to_ascii_uppercase();
        }
    }
    tok.to_string()
}

/// 判定 3 字母小寫 ASCII 詞元是否為高置信副檔名或技術縮寫（供「通」模式免切換直打中英黏連切分使用）。
/// 刻意排除單音節常用許氏詞（如 `gif`＝改、`dxf`＝堵/賭、`mid`＝埋、`cad`＝邪、`tif`＝台）。
pub fn is_auto_inline_3letter_tech_or_ext(lower: &str) -> bool {
    matches!(
        lower,
        "pdf" | "svg" | "apk" | "png" | "jpg" | "wav" | "aac" | "ogg"
            | "zip" | "rar" | "tar" | "txt" | "doc" | "xls" | "ppt"
            | "csv" | "tsv" | "xml" | "css" | "sql" | "exe" | "msi"
            | "dll" | "iso" | "bin" | "log" | "psd" | "eps" | "raw"
            | "dwg" | "stl" | "obj" | "bak" | "cfg" | "ini" | "srt"
            | "mov" | "mkv" | "avi" | "bmp" | "ico" | "rtf" | "odt"
            | "ods" | "odp" | "api" | "sdk" | "cli" | "gui" | "cpu"
            | "gpu" | "npu" | "tpu" | "llm" | "rag" | "nlp" | "ram"
            | "rom" | "ssd" | "hdd" | "usb" | "ssh" | "ssl" | "tls"
            | "tcp" | "udp" | "dns" | "vpn" | "cdn" | "jwt" | "url"
            | "uri" | "ide" | "ime" | "tsf" | "ffi" | "abi" | "ast"
            | "dag" | "git" | "npm" | "pip"
    )
}

/// 將原始 ASCII 鍵序依許氏雙拼狀態機拆解為具「顯式／隱式聲調標記」與原始鍵區間之音節槽位。
pub fn parse_hsu_fuzzy_slots_with_raw(
    raw: &str,
) -> (Vec<FuzzySlotWithRaw>, Option<FuzzySlotWithRaw>, usize, usize, usize) {
    let mut committed_slots = Vec::new();
    let mut cur_initial = String::new();
    let mut cur_medial = String::new();
    let mut cur_final = String::new();
    let mut cur_tone = '1';
    let mut cur_start: Option<usize> = None;
    let mut last_key: Option<char> = None;
    let mut last_key_start: Option<usize> = None;
    let mut explicit_tones = 0usize;
    let mut implicit_flushes = 0usize;
    let mut invalid_keys = 0usize;

    let has_pending = |init: &str, med: &str, fin: &str, tone: char| -> bool {
        !init.is_empty() || !med.is_empty() || !fin.is_empty() || tone != '1'
    };

    let flush_slot = |init: &mut String,
                      med: &mut String,
                      fin: &mut String,
                      tone: &mut char,
                      start_opt: &mut Option<usize>,
                      end_pos: usize,
                      explicit_opt: Option<char>,
                      fallback_tone: char,
                      out: &mut Vec<FuzzySlotWithRaw>,
                      exp_cnt: &mut usize,
                      imp_cnt: &mut usize| {
        let resolved_tone = if *tone != '1' { *tone } else { fallback_tone };
        let eff_explicit = if explicit_opt.is_some() || *tone != '1' {
            *exp_cnt += 1;
            Some(resolved_tone)
        } else {
            *imp_cnt += 1;
            None
        };
        let syl = HsuFSM::normalize_syllable(
            std::mem::take(init),
            std::mem::take(med),
            std::mem::take(fin),
            resolved_tone,
        );
        let raw_start = start_opt.take().unwrap_or(end_pos);
        let raw_end = end_pos.max(raw_start);
        out.push(FuzzySlotWithRaw {
            slot: slot_from_syllable(syl, eff_explicit),
            raw_start,
            raw_end,
            raw_span: raw[raw_start..raw_end].to_string(),
        });
        *tone = '1';
    };

    for (idx, ch) in raw.char_indices() {
        let k = ch.to_ascii_lowercase();
        let ch_end = idx + ch.len_utf8();

        // 1. 前置空白忽略；有組字時空白即一聲顯式結算
        if k == ' ' {
            if has_pending(&cur_initial, &cur_medial, &cur_final, cur_tone) {
                flush_slot(
                    &mut cur_initial,
                    &mut cur_medial,
                    &mut cur_final,
                    &mut cur_tone,
                    &mut cur_start,
                    ch_end,
                    Some('1'),
                    '1',
                    &mut committed_slots,
                    &mut explicit_tones,
                    &mut implicit_flushes,
                );
            }
            last_key = Some(k);
            last_key_start = Some(idx);
            continue;
        }

        // 2. 狀態 A：完全空緩衝
        if cur_initial.is_empty() && cur_medial.is_empty() && cur_final.is_empty() && cur_tone == '1' {
            if k == '.' || k == '7' {
                cur_tone = '5';
                cur_start = Some(idx);
                last_key = Some(k);
                last_key_start = Some(idx);
                continue;
            }
            if let Some(init) = HsuFSM::find_init(k) {
                cur_initial = init.to_string();
                cur_start = Some(idx);
                last_key = Some(k);
                last_key_start = Some(idx);
                continue;
            }
            if let Some(med) = HsuFSM::find_med(k) {
                cur_medial = med.to_string();
                cur_start = Some(idx);
                last_key = Some(k);
                last_key_start = Some(idx);
                continue;
            }
            if let Some(fin) = HsuFSM::find_final(k) {
                cur_final = fin.to_string();
                cur_start = Some(idx);
                last_key = Some(k);
                last_key_start = Some(idx);
                continue;
            }
            invalid_keys += 1;
            last_key = Some(k);
            last_key_start = Some(idx);
            continue;
        }

        // 3. 狀態 B：已有聲母，尚未有介音與韻母
        if !cur_initial.is_empty() && cur_medial.is_empty() && cur_final.is_empty() {
            if let Some(med) = HsuFSM::find_med(k) {
                cur_medial = med.to_string();
                last_key = Some(k);
                last_key_start = Some(idx);
                continue;
            }
            if let Some(fin) = HsuFSM::find_final(k) {
                let candidate_base = format!("{}{}", cur_initial, fin);
                if HsuFSM::is_standalone_syllabic_initial(&cur_initial)
                    && !is_valid_mandarin_syllable(&candidate_base)
                {
                    if let Some(next_init) = HsuFSM::find_init(k) {
                        flush_slot(
                            &mut cur_initial,
                            &mut cur_medial,
                            &mut cur_final,
                            &mut cur_tone,
                            &mut cur_start,
                            idx,
                            None,
                            '1',
                            &mut committed_slots,
                            &mut explicit_tones,
                            &mut implicit_flushes,
                        );
                        cur_initial = next_init.to_string();
                        cur_start = Some(idx);
                        last_key = Some(k);
                        last_key_start = Some(idx);
                        continue;
                    }
                }
                cur_final = fin.to_string();
                last_key = Some(k);
                last_key_start = Some(idx);
                continue;
            }
            if let Some(t) = HsuFSM::find_tone(k) {
                flush_slot(
                    &mut cur_initial,
                    &mut cur_medial,
                    &mut cur_final,
                    &mut cur_tone,
                    &mut cur_start,
                    ch_end,
                    Some(t),
                    t,
                    &mut committed_slots,
                    &mut explicit_tones,
                    &mut implicit_flushes,
                );
                last_key = Some(k);
                last_key_start = Some(idx);
                continue;
            }
            if let Some(init) = HsuFSM::find_init(k) {
                flush_slot(
                    &mut cur_initial,
                    &mut cur_medial,
                    &mut cur_final,
                    &mut cur_tone,
                    &mut cur_start,
                    idx,
                    None,
                    '1',
                    &mut committed_slots,
                    &mut explicit_tones,
                    &mut implicit_flushes,
                );
                cur_initial = init.to_string();
                cur_start = Some(idx);
                last_key = Some(k);
                last_key_start = Some(idx);
                continue;
            }
            invalid_keys += 1;
            last_key = Some(k);
            last_key_start = Some(idx);
            continue;
        }

        // 4. 狀態 C：已有介音，尚未有韻母
        if !cur_medial.is_empty() && cur_final.is_empty() {
            if let Some(fin) = HsuFSM::find_final(k) {
                cur_final = fin.to_string();
                last_key = Some(k);
                last_key_start = Some(idx);
                continue;
            }
            if let Some(t) = HsuFSM::find_tone(k) {
                flush_slot(
                    &mut cur_initial,
                    &mut cur_medial,
                    &mut cur_final,
                    &mut cur_tone,
                    &mut cur_start,
                    ch_end,
                    Some(t),
                    t,
                    &mut committed_slots,
                    &mut explicit_tones,
                    &mut implicit_flushes,
                );
                last_key = Some(k);
                last_key_start = Some(idx);
                continue;
            }
            if let Some(init) = HsuFSM::find_init(k) {
                flush_slot(
                    &mut cur_initial,
                    &mut cur_medial,
                    &mut cur_final,
                    &mut cur_tone,
                    &mut cur_start,
                    idx,
                    None,
                    '1',
                    &mut committed_slots,
                    &mut explicit_tones,
                    &mut implicit_flushes,
                );
                cur_initial = init.to_string();
                cur_start = Some(idx);
                last_key = Some(k);
                last_key_start = Some(idx);
                continue;
            }
            if let Some(med) = HsuFSM::find_med(k) {
                if cur_medial == med {
                    continue;
                }
                flush_slot(
                    &mut cur_initial,
                    &mut cur_medial,
                    &mut cur_final,
                    &mut cur_tone,
                    &mut cur_start,
                    idx,
                    None,
                    '1',
                    &mut committed_slots,
                    &mut explicit_tones,
                    &mut implicit_flushes,
                );
                cur_medial = med.to_string();
                cur_start = Some(idx);
                last_key = Some(k);
                last_key_start = Some(idx);
                continue;
            }
            invalid_keys += 1;
            last_key = Some(k);
            last_key_start = Some(idx);
            continue;
        }

        // 5. 狀態 D：已有韻母
        if !cur_final.is_empty() {
            if let Some(t) = HsuFSM::find_tone(k) {
                flush_slot(
                    &mut cur_initial,
                    &mut cur_medial,
                    &mut cur_final,
                    &mut cur_tone,
                    &mut cur_start,
                    ch_end,
                    Some(t),
                    t,
                    &mut committed_slots,
                    &mut explicit_tones,
                    &mut implicit_flushes,
                );
                last_key = Some(k);
                last_key_start = Some(idx);
                continue;
            }
            if cur_final == "ㄚ" && last_key == Some('r') && cur_medial == "ㄨ" && (k == 'x' || k == 'e') {
                cur_final.clear();
                let split_at = last_key_start.unwrap_or(idx);
                flush_slot(
                    &mut cur_initial,
                    &mut cur_medial,
                    &mut cur_final,
                    &mut cur_tone,
                    &mut cur_start,
                    split_at,
                    None,
                    '1',
                    &mut committed_slots,
                    &mut explicit_tones,
                    &mut implicit_flushes,
                );
                cur_initial = "ㄖ".to_string();
                cur_medial = if k == 'x' { "ㄨ" } else { "ㄧ" }.to_string();
                cur_start = Some(split_at);
                last_key = Some(k);
                last_key_start = Some(idx);
                continue;
            }
            if HsuFSM::find_init(k).is_some() || HsuFSM::find_med(k).is_some() || HsuFSM::find_final(k).is_some() {
                flush_slot(
                    &mut cur_initial,
                    &mut cur_medial,
                    &mut cur_final,
                    &mut cur_tone,
                    &mut cur_start,
                    idx,
                    None,
                    '1',
                    &mut committed_slots,
                    &mut explicit_tones,
                    &mut implicit_flushes,
                );
                if let Some(init) = HsuFSM::find_init(k) {
                    cur_initial = init.to_string();
                } else if let Some(med) = HsuFSM::find_med(k) {
                    cur_medial = med.to_string();
                } else if let Some(fin) = HsuFSM::find_final(k) {
                    cur_final = fin.to_string();
                }
                cur_start = Some(idx);
                last_key = Some(k);
                last_key_start = Some(idx);
                continue;
            }
            invalid_keys += 1;
            last_key = Some(k);
            last_key_start = Some(idx);
            continue;
        }

        // 前置輕聲標記但無音位搭配時（例如單獨 '.' 接無效鍵）
        if cur_tone == '5' {
            if let Some(init) = HsuFSM::find_init(k) {
                cur_initial = init.to_string();
                last_key = Some(k);
                last_key_start = Some(idx);
                continue;
            }
            if let Some(med) = HsuFSM::find_med(k) {
                cur_medial = med.to_string();
                last_key = Some(k);
                last_key_start = Some(idx);
                continue;
            }
            if let Some(fin) = HsuFSM::find_final(k) {
                cur_final = fin.to_string();
                last_key = Some(k);
                last_key_start = Some(idx);
                continue;
            }
        }
        invalid_keys += 1;
        last_key = Some(k);
        last_key_start = Some(idx);
    }

    let pending_slot = if !cur_initial.is_empty() || !cur_medial.is_empty() || !cur_final.is_empty() {
        let explicit_opt = if cur_tone != '1' {
            explicit_tones += 1;
            Some(cur_tone)
        } else {
            implicit_flushes += 1;
            None
        };
        let syl = HsuFSM::normalize_syllable(cur_initial, cur_medial, cur_final, cur_tone);
        let raw_start = cur_start.unwrap_or(raw.len());
        let raw_end = raw.len();
        Some(FuzzySlotWithRaw {
            slot: slot_from_syllable(syl, explicit_opt),
            raw_start,
            raw_end,
            raw_span: raw[raw_start..raw_end].to_string(),
        })
    } else {
        None
    };

    (
        committed_slots,
        pending_slot,
        explicit_tones,
        implicit_flushes,
        invalid_keys,
    )
}

/// 將原始 ASCII 鍵序依許氏雙拼狀態機拆解為具「顯式／隱式聲調標記」之音節槽位。
pub fn parse_hsu_fuzzy_slots(raw: &str) -> FuzzyKeyParse {
    let (committed_with_raw, pending_with_raw, explicit_tones, implicit_flushes, invalid_keys) =
        parse_hsu_fuzzy_slots_with_raw(raw);
    FuzzyKeyParse {
        committed_slots: committed_with_raw.into_iter().map(|s| s.slot).collect(),
        pending_slot: pending_with_raw.map(|s| s.slot),
        explicit_tones,
        implicit_flushes,
        invalid_keys,
    }
}

/// 將原始 ASCII 鍵序依標準大千注音佈局拆解為具原始鍵區間之音節槽位。
pub fn parse_standard_fuzzy_slots_with_raw(
    raw: &str,
) -> (Vec<FuzzySlotWithRaw>, Option<FuzzySlotWithRaw>, usize, usize, usize) {
    let mut committed_slots = Vec::new();
    let mut cur_initial = String::new();
    let mut cur_medial = String::new();
    let mut cur_final = String::new();
    let mut cur_start: Option<usize> = None;
    let mut explicit_tones = 0usize;
    let mut implicit_flushes = 0usize;
    let mut invalid_keys = 0usize;

    let chars: Vec<(usize, char)> = raw.char_indices().collect();
    let char_offsets: Vec<usize> = raw.char_indices().map(|(b, _)| b).collect();
    let char_len = char_offsets.len();
    let byte_to_char = |byte_pos: usize| -> usize {
        char_offsets.binary_search(&byte_pos).unwrap_or(char_len)
    };

    let flush_std = |init: &mut String,
                     med: &mut String,
                     fin: &mut String,
                     start_opt: &mut Option<usize>,
                     end_char: usize,
                     explicit_opt: Option<char>,
                     out: &mut Vec<FuzzySlotWithRaw>,
                     exp_cnt: &mut usize,
                     imp_cnt: &mut usize| {
        let tone = explicit_opt.unwrap_or('1');
        if explicit_opt.is_some() {
            *exp_cnt += 1;
        } else {
            *imp_cnt += 1;
        }
        let syl = HsuSyllable::new(init, med, fin, tone);
        init.clear();
        med.clear();
        fin.clear();
        let raw_start = start_opt.take().unwrap_or(end_char);
        let raw_end = end_char.max(raw_start);
        let span_str: String = raw
            .chars()
            .skip(raw_start)
            .take(raw_end.saturating_sub(raw_start))
            .collect();
        out.push(FuzzySlotWithRaw {
            slot: slot_from_syllable(syl, explicit_opt),
            raw_start,
            raw_end,
            raw_span: span_str,
        });
    };

    for (c_idx, &(b_idx, ch)) in chars.iter().enumerate() {
        let _ = byte_to_char(b_idx);
        let k = ch.to_ascii_lowercase();
        let tone = match k {
            ' ' => Some('1'),
            '6' => Some('2'),
            '3' => Some('3'),
            '4' => Some('4'),
            '7' => Some('5'),
            _ => None,
        };
        if let Some(t) = tone {
            if !cur_initial.is_empty() || !cur_medial.is_empty() || !cur_final.is_empty() {
                flush_std(
                    &mut cur_initial,
                    &mut cur_medial,
                    &mut cur_final,
                    &mut cur_start,
                    c_idx + 1,
                    Some(t),
                    &mut committed_slots,
                    &mut explicit_tones,
                    &mut implicit_flushes,
                );
            } else if k != ' ' {
                invalid_keys += 1;
            }
            continue;
        }
        let init = match k {
            '1' => Some("ㄅ"), 'q' => Some("ㄆ"), 'a' => Some("ㄇ"), 'z' => Some("ㄈ"),
            '2' => Some("ㄉ"), 'w' => Some("ㄊ"), 's' => Some("ㄋ"), 'x' => Some("ㄌ"),
            'e' => Some("ㄍ"), 'd' => Some("ㄎ"), 'c' => Some("ㄏ"),
            'r' => Some("ㄐ"), 'f' => Some("ㄑ"), 'v' => Some("ㄒ"),
            '5' => Some("ㄓ"), 't' => Some("ㄔ"), 'g' => Some("ㄕ"), 'b' => Some("ㄖ"),
            'y' => Some("ㄗ"), 'h' => Some("ㄘ"), 'n' => Some("ㄙ"),
            _ => None,
        };
        let med = match k {
            'u' => Some("ㄧ"), 'j' => Some("ㄨ"), 'm' => Some("ㄩ"),
            _ => None,
        };
        let fin = match k {
            '8' => Some("ㄚ"), 'i' => Some("ㄛ"), 'k' => Some("ㄜ"), ',' => Some("ㄝ"),
            '9' => Some("ㄞ"), 'o' => Some("ㄟ"), 'l' => Some("ㄠ"), '.' => Some("ㄡ"),
            '0' => Some("ㄢ"), 'p' => Some("ㄣ"), ';' => Some("ㄤ"), '/' => Some("ㄥ"),
            '-' => Some("ㄦ"),
            _ => None,
        };

        if let Some(iv) = init {
            if !cur_initial.is_empty() || !cur_medial.is_empty() || !cur_final.is_empty() {
                flush_std(
                    &mut cur_initial,
                    &mut cur_medial,
                    &mut cur_final,
                    &mut cur_start,
                    c_idx,
                    None,
                    &mut committed_slots,
                    &mut explicit_tones,
                    &mut implicit_flushes,
                );
            }
            if cur_start.is_none() {
                cur_start = Some(c_idx);
            }
            cur_initial = iv.to_string();
            continue;
        }
        if let Some(mv) = med {
            if !cur_medial.is_empty() || !cur_final.is_empty() {
                flush_std(
                    &mut cur_initial,
                    &mut cur_medial,
                    &mut cur_final,
                    &mut cur_start,
                    c_idx,
                    None,
                    &mut committed_slots,
                    &mut explicit_tones,
                    &mut implicit_flushes,
                );
            }
            if cur_start.is_none() {
                cur_start = Some(c_idx);
            }
            cur_medial = mv.to_string();
            continue;
        }
        if let Some(fv) = fin {
            if !cur_final.is_empty() || (fv == "ㄦ" && (!cur_initial.is_empty() || !cur_medial.is_empty())) {
                flush_std(
                    &mut cur_initial,
                    &mut cur_medial,
                    &mut cur_final,
                    &mut cur_start,
                    c_idx,
                    None,
                    &mut committed_slots,
                    &mut explicit_tones,
                    &mut implicit_flushes,
                );
            }
            if cur_start.is_none() {
                cur_start = Some(c_idx);
            }
            cur_final = fv.to_string();
            continue;
        }
        invalid_keys += 1;
    }

    let pending_slot = if !cur_initial.is_empty() || !cur_medial.is_empty() || !cur_final.is_empty() {
        implicit_flushes += 1;
        let syl = HsuSyllable::new(&cur_initial, &cur_medial, &cur_final, '1');
        let raw_start = cur_start.unwrap_or(char_len);
        let raw_end = char_len.max(raw_start);
        let span_str: String = raw
            .chars()
            .skip(raw_start)
            .take(raw_end.saturating_sub(raw_start))
            .collect();
        Some(FuzzySlotWithRaw {
            slot: slot_from_syllable(syl, None),
            raw_start,
            raw_end,
            raw_span: span_str,
        })
    } else {
        None
    };

    (
        committed_slots,
        pending_slot,
        explicit_tones,
        implicit_flushes,
        invalid_keys,
    )
}

/// 將原始 ASCII 鍵序依標準大千注音佈局拆解為音節槽位。
pub fn parse_standard_fuzzy_slots(raw: &str) -> FuzzyKeyParse {
    let (committed_with_raw, pending_with_raw, explicit_tones, implicit_flushes, invalid_keys) =
        parse_standard_fuzzy_slots_with_raw(raw);
    FuzzyKeyParse {
        committed_slots: committed_with_raw.into_iter().map(|s| s.slot).collect(),
        pending_slot: pending_with_raw.map(|s| s.slot),
        explicit_tones,
        implicit_flushes,
        invalid_keys,
    }
}

/// 建構融合顯式聲調約束與隱式自動結算容錯之混合詞網格圖 (`Hybrid Tone-Forgiving DAG`)。
pub fn build_tone_forgiving_hybrid_dag(
    lexicon: &LexiconManager,
    slots: &[PinyinSlot],
    manual_cuts: &HashSet<usize>,
) -> HashMap<usize, Vec<LatticeNode>> {
    let mut dag = LatticeDAG::new(lexicon).build_dag_from_pinyin_slots(slots);
    for (&start_idx, bucket) in &mut dag {
        if !manual_cuts.is_empty() {
            bucket.retain(|node| {
                node.length() <= 1
                    || !manual_cuts
                        .iter()
                        .any(|&cut| node.start_idx < cut && cut < node.end_idx)
            });
        }
        for node in bucket.iter_mut() {
            let end_idx = node.end_idx.min(slots.len());
            if start_idx >= end_idx {
                continue;
            }
            let touches_implicit = (start_idx..end_idx).any(|idx| slots[idx].explicit_tone.is_none());
            if !touches_implicit {
                continue;
            }
            let mut has_non_tone1_on_implicit = false;
            let mut syl_iter = node.bopomofo.split_whitespace();
            for slot in &slots[start_idx..end_idx] {
                let Some(syl_str) = syl_iter.next() else {
                    break;
                };
                if slot.explicit_tone.is_none() {
                    let is_tone1 = HsuSyllable::from_bopomofo_display(syl_str)
                        .map(|hs| hs.tone == '1')
                        .unwrap_or(false);
                    if !is_tone1 {
                        has_non_tone1_on_implicit = true;
                        break;
                    }
                }
            }
            if has_non_tone1_on_implicit {
                node.weight = ((node.weight as u64 * 88) / 100).max(1) as u32;
            }
        }
    }
    dag
}

/// 檢查詞網格在 `[lo, hi)` 區間是否已被精確本調一聲或高權重純漢字複合詞覆蓋，
/// 藉以保護「猜測／猜想／猜中／猜到」等本調詞，同時放行容錯降調產生的中低權重詞（如「全才 ㄑㄩㄢˊ ㄘㄞˊ」）交由 GOLD LM 仲裁。
pub fn has_blocking_cjk_compound_covering(
    dag_map: &HashMap<usize, Vec<LatticeNode>>,
    lo: usize,
    hi: usize,
) -> bool {
    dag_map.iter().any(|(&start, nodes)| {
        start < hi
            && nodes.iter().any(|n| {
                if n.length() < 2
                    || n.weight < 180
                    || n.start_idx >= hi
                    || n.end_idx <= lo
                    || !n.word.chars().all(is_cjk_char)
                {
                    return false;
                }
                if n.weight >= 500 {
                    return true;
                }
                let syls: Vec<&str> = n.bopomofo.split_whitespace().collect();
                let ov_lo = lo.max(n.start_idx);
                let ov_hi = hi.min(n.end_idx);
                (ov_lo..ov_hi).any(|idx| {
                    syls.get(idx - n.start_idx)
                        .and_then(|s| HsuSyllable::from_bopomofo_display(s))
                        .is_some_and(|hs| hs.tone == '1')
                })
            })
    })
}

/// 在 `auto` 模式且存在隱式無空白音節時，於受護欄保護之位置向詞網格注入雙語縮寫候選節點（如 `ai` ➔ `AI`），交由 GOLD LM 依左右語境仲裁。
pub fn inject_bilingual_acronym_nodes_if_implicit(
    raw_keys: &[char],
    syls: &[HsuSyllable],
    dag: &mut HashMap<usize, Vec<LatticeNode>>,
    manual_cuts: &HashSet<usize>,
    user_pinned: &HashMap<usize, String>,
) -> bool {
    if raw_keys.is_empty() || syls.len() < 2 {
        return false;
    }
    let raw_str: String = raw_keys.iter().collect();
    let (committed, _pending, _exp, _imp, invalid_keys) = parse_hsu_fuzzy_slots_with_raw(&raw_str);
    if invalid_keys > 0 || committed.len() != syls.len() {
        return false;
    }

    let mut injected = false;
    let n = syls.len();

    for i in 0..n {
        // 1-slot 縮寫：僅於隱式結算或無調空白結算（ai / ai ）且已有後續音節、未被釘選且未被本調／高權重漢語複合詞覆蓋時注入 "AI"
        let span_lower = committed[i].raw_span.to_ascii_lowercase();
        let is_eligible_ai = (span_lower == "ai" && committed[i].slot.explicit_tone.is_none())
            || span_lower == "ai ";
        if is_eligible_ai
            && i + 1 < n
            && !user_pinned.contains_key(&i)
            && !has_blocking_cjk_compound_covering(dag, i, i + 1)
        {
            let bucket = dag.entry(i).or_default();
            if !bucket.iter().any(|node| node.end_idx == i + 1 && node.word == "AI") {
                bucket.push(LatticeNode::new(i, i + 1, "AI", 520, ""));
                injected = true;
            }
        }

        // 2-slot 3 字母技術縮寫
        if i + 2 < n
            && !manual_cuts.contains(&(i + 1))
            && !user_pinned.contains_key(&i)
            && !user_pinned.contains_key(&(i + 1))
        {
            let s0_imp = committed[i].slot.explicit_tone.is_none();
            let s1_imp = committed[i + 1].slot.explicit_tone.is_none();
            if (s0_imp || s1_imp) && !has_blocking_cjk_compound_covering(dag, i, i + 2) {
                let combined = format!(
                    "{}{}",
                    committed[i].raw_span.to_ascii_lowercase(),
                    committed[i + 1].raw_span.to_ascii_lowercase()
                );
                let is_3letter_tech = matches!(
                    combined.as_str(),
                    "llm" | "rag" | "nlp" | "api" | "sdk" | "cli" | "tsf" | "ime"
                        | "dag" | "git" | "ram" | "rom" | "npm" | "pip" | "css" | "xml"
                        | "pdf" | "png" | "svg" | "csv" | "tsv"
                );
                if is_3letter_tech {
                    let canon = canonicalize_rescued_english_token(&combined);
                    let bucket = dag.entry(i).or_default();
                    if !bucket
                        .iter()
                        .any(|node| node.end_idx == i + 2 && node.word == canon)
                    {
                        bucket.push(LatticeNode::new(i, i + 2, &canon, 520, ""));
                        injected = true;
                    }
                }
            }
        }
    }

    injected
}

#[inline]
fn is_cjk_char(c: char) -> bool {
    matches!(c, '\u{4e00}'..='\u{9fff}' | '\u{3400}'..='\u{4dbf}' | '\u{f900}'..='\u{faff}')
}

#[inline]
fn is_bopomofo_fallback_char(c: char) -> bool {
    matches!(c, '\u{3105}'..='\u{312f}' | '˙' | 'ˊ' | 'ˇ' | 'ˋ')
}

fn contains_path_like_slash(s: &str) -> bool {
    let bytes = s.as_bytes();
    for (idx, &b) in bytes.iter().enumerate() {
        if b == b'/' {
            let prev_is_alnum = idx > 0 && bytes[idx - 1].is_ascii_alphanumeric();
            let next_is_alnum = idx + 1 < bytes.len() && bytes[idx + 1].is_ascii_alphanumeric();
            if prev_is_alnum && next_is_alnum {
                return true;
            }
            if idx == 0 && next_is_alnum {
                return true;
            }
        }
    }
    false
}

fn is_english_contraction_or_short(tok_lower: &str) -> bool {
    matches!(
        tok_lower,
        "a" | "i"
            | "i'm"
            | "it's"
            | "that's"
            | "what's"
            | "there's"
            | "here's"
            | "he's"
            | "she's"
            | "don't"
            | "doesn't"
            | "didn't"
            | "can't"
            | "won't"
            | "isn't"
            | "aren't"
            | "wasn't"
            | "weren't"
            | "we're"
            | "you're"
            | "they're"
            | "i've"
            | "we've"
            | "you've"
            | "they've"
            | "i'll"
            | "we'll"
            | "you'll"
            | "they'll"
            | "i'd"
            | "you'd"
            | "let's"
    )
}

fn has_english_safe_harbor_shape(raw_trim: &str) -> bool {
    if raw_trim.len() < 4 || !raw_trim.is_ascii() || raw_trim.contains(['\n', '\r', '\t']) {
        return true;
    }
    if raw_trim.contains("://")
        || raw_trim.contains("www.")
        || raw_trim.chars().any(|c| {
            matches!(
                c,
                '@' | '\\' | '_' | '$' | '#' | '%' | '=' | '+' | '*' | '<' | '>' | '{' | '}' | '[' | ']' | '|' | '~' | '`' | ':'
            )
        })
        || contains_path_like_slash(raw_trim)
    {
        return true;
    }
    for tok in raw_trim.split_ascii_whitespace() {
        let cleaned = tok.trim_matches(|c: char| c.is_ascii_punctuation());
        if cleaned.is_empty() {
            continue;
        }
        // 全大寫縮寫（如 GOLD, API, HTTP）
        let upper_count = cleaned.chars().filter(|c| c.is_ascii_uppercase()).count();
        if upper_count >= 2 && cleaned.chars().all(|c| !c.is_ascii_lowercase()) {
            return true;
        }
        // camelCase / PascalCase 程式碼識別字（如 myFunc, RuhI）
        let chars: Vec<char> = cleaned.chars().collect();
        if chars.windows(2).any(|w| w[0].is_ascii_lowercase() && w[1].is_ascii_uppercase()) {
            return true;
        }
    }
    false
}

fn evaluate_mandarin_track(
    engine: &mut RuhiEngine,
    track: UniversalTrack,
    parse: FuzzyKeyParse,
    short_single_alpha_token: bool,
    score_bonus: f64,
) -> Option<(UniversalTrack, String, f64)> {
    if parse.invalid_keys > 0 {
        return None;
    }
    let explicit_tones = parse.explicit_tones;
    let all_slots = parse.into_all_slots();
    let n_slots = all_slots.len();
    if n_slots < 2 {
        return None;
    }
    if all_slots
        .iter()
        .any(|slot| slot.bases.first().is_none_or(|b| !is_valid_mandarin_syllable(b)))
    {
        return None;
    }

    let empty_cuts = HashSet::new();
    let dag = build_tone_forgiving_hybrid_dag(&engine.lexicon, &all_slots, &empty_cuts);
    let (nodes, viterbi_score) =
        engine
            .router
            .solve_best_path_with_prefix(n_slots, &dag, Some(&mut engine.transitions), None);
    if nodes.is_empty() {
        return None;
    }

    let mut text = String::new();
    let mut compound_chars = 0usize;
    let mut weight_sum = 0f64;
    for node in &nodes {
        if node.word.chars().any(is_bopomofo_fallback_char) || !node.word.chars().all(is_cjk_char) {
            return None;
        }
        let len = node.length();
        if len >= 2 {
            compound_chars += len;
        }
        weight_sum += node.weight as f64;
        text.push_str(&node.word);
    }

    let n_chars: usize = nodes.iter().map(|n| n.length()).sum();
    if n_chars == n_slots {
        // 若 Viterbi 將高頻單字拆出（如「你(820)+好(819)」），檢查 DAG 中是否確有對應同字面多字複合詞（如「你好(424)」）
        let mut cursor = 0usize;
        let mut attested_compound_chars = 0usize;
        let slot_chars: Vec<Vec<char>> = nodes.iter().map(|n| n.word.chars().collect()).collect();
        let flat_chars: Vec<char> = slot_chars.into_iter().flatten().collect();
        while cursor < n_slots {
            let best_span = dag
                .get(&cursor)
                .into_iter()
                .flatten()
                .filter(|m| {
                    m.length() >= 2
                        && m.end_idx <= n_slots
                        && m.weight >= 150
                        && flat_chars[cursor..m.end_idx]
                            .iter()
                            .copied()
                            .eq(m.word.chars())
                })
                .map(|m| m.end_idx)
                .max();
            if let Some(end_idx) = best_span {
                attested_compound_chars += end_idx - cursor;
                cursor = end_idx;
            } else {
                cursor += 1;
            }
        }
        compound_chars = compound_chars.max(attested_compound_chars);
    }

    let compound_ratio = compound_chars as f64 / n_slots as f64;
    let avg_weight = weight_sum / nodes.len() as f64;
    let explicit_ratio = explicit_tones as f64 / n_slots as f64;

    if short_single_alpha_token && (compound_ratio < 1.0 || avg_weight < 400.0) {
        return None;
    }
    if track == UniversalTrack::ZhTwStandard && explicit_ratio < 0.50 {
        return None;
    }
    if compound_ratio < 0.50 || avg_weight < 200.0 || (explicit_ratio < 0.30 && n_slots < 4) {
        return None;
    }

    let track_score = (viterbi_score / n_slots as f64)
        + 2.5 * compound_ratio
        + 2.0 * explicit_ratio
        + (n_slots as f64).min(12.0) * 0.2
        + score_bonus;

    Some((track, text, track_score))
}

fn evaluate_japanese_romaji_track(
    engine: &RuhiEngine,
    raw_trim: &str,
) -> Option<(UniversalTrack, String, f64)> {
    if raw_trim.len() < 4
        || !raw_trim
            .chars()
            .all(|c| c.is_ascii_lowercase() || c == ' ' || c == '-' || c == '\'')
    {
        return None;
    }

    let mut out_parts = Vec::new();
    let mut total_hira_len = 0usize;
    let mut has_kanji_match = false;
    let mut verified_lexicon_match = false;

    for token in raw_trim.split_ascii_whitespace() {
        if token.len() < 2 {
            return None;
        }
        let (hira, pending) = JapaneseEngine::convert_romaji_stream(token);
        let full_hira = if pending == "n" {
            format!("{}ん", hira)
        } else if pending.is_empty() {
            hira
        } else {
            return None;
        };
        let hira_chars = full_hira.chars().count();
        if hira_chars < 2 || full_hira.chars().any(|c| c.is_ascii()) {
            return None;
        }

        let is_direct_lexicon = engine.japanese.lexicon.contains_key(&full_hira);
        let is_bridge = !JapaneseEngine::lookup_english_learner_bridge(token).is_empty()
            || !JapaneseEngine::lookup_english_learner_bridge(&full_hira).is_empty();
        let cands = engine.japanese.lookup_down_candidates_for_romaji(token);
        let top = cands.first()?;

        let top_differs_from_raw_kana = top != &full_hira
            && top != token
            && top != &JapaneseEngine::hira_to_kata(&full_hira);
        if !(is_direct_lexicon || is_bridge || top_differs_from_raw_kana) {
            return None;
        }

        verified_lexicon_match = true;
        if top.chars().any(is_cjk_char) {
            has_kanji_match = true;
        }
        total_hira_len += hira_chars;
        out_parts.push(top.clone());
    }

    if !verified_lexicon_match || out_parts.is_empty() {
        return None;
    }

    let track_score = 3.0
        + if has_kanji_match { 2.5 } else { 1.0 }
        + (total_hira_len as f64).min(10.0) * 0.2;
    Some((UniversalTrack::JaJpRomaji, out_parts.join(""), track_score))
}

impl RuhiEngine {
    /// 零切換通用盲打多軌仲裁：平行評估 English / 許氏雙拼 / 標準大千 / 日文羅馬字，並以 `WesternLexicon` + `GOLD LM` + `RLNM0001` 仲裁。
    pub fn arbitrate_universal_keystream(&mut self, raw: &str) -> UniversalArbitrationResult {
        let raw_trim = raw.trim();
        let fallback_english = |en_coverage: f64| UniversalArbitrationResult {
            track: UniversalTrack::English,
            text: raw.to_string(),
            confidence: 1.0,
            en_coverage,
            candidate_score: 0.0,
            rescued: false,
        };

        if has_english_safe_harbor_shape(raw_trim) {
            return fallback_english(1.0);
        }

        let tokens: Vec<&str> = raw_trim.split_ascii_whitespace().collect();
        let total_tokens = tokens.len().max(1);
        let mut en_hits = 0usize;
        for tok in &tokens {
            let cleaned = tok
                .trim_matches(|c: char| matches!(c, '.' | ',' | '!' | '?' | ';' | ':' | '\'' | '"' | '(' | ')' | '-'))
                .to_ascii_lowercase();
            if cleaned.is_empty() {
                continue;
            }
            if self.western.lexicon.contains(&cleaned)
                || cleaned.chars().all(|c| c.is_ascii_digit())
                || is_english_contraction_or_short(&cleaned)
            {
                en_hits += 1;
            }
        }
        let en_coverage = en_hits as f64 / total_tokens as f64;
        if en_coverage >= 0.50 {
            return fallback_english(en_coverage);
        }

        let short_single_alpha_token = total_tokens == 1
            && raw_trim.len() <= 5
            && raw_trim.chars().all(|c| c.is_ascii_alphabetic());

        let lower = raw_trim.to_ascii_lowercase();
        let mut candidates: Vec<(UniversalTrack, String, f64)> = Vec::new();

        // Track 1: 許氏雙拼
        if let Some(res) = evaluate_mandarin_track(
            self,
            UniversalTrack::ZhTwHsu,
            parse_hsu_fuzzy_slots(&lower),
            short_single_alpha_token,
            0.0,
        ) {
            candidates.push(res);
        }

        // Track 2: 標準大千
        let has_std_digit = lower
            .chars()
            .any(|c| matches!(c, '1' | '2' | '3' | '4' | '5' | '6' | '7' | '8' | '9' | '0'));
        if let Some(res) = evaluate_mandarin_track(
            self,
            UniversalTrack::ZhTwStandard,
            parse_standard_fuzzy_slots(&lower),
            short_single_alpha_token,
            if has_std_digit { 0.5 } else { 0.0 },
        ) {
            candidates.push(res);
        }

        // Track 3: 日文羅馬字
        if let Some(res) = evaluate_japanese_romaji_track(self, &lower) {
            candidates.push(res);
        }

        candidates.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
        if let Some((best_track, best_text, best_score)) = candidates.into_iter().next() {
            let confidence = (1.0 / (1.0 + (-((best_score - 3.0) * 0.45)).exp())).clamp(0.50, 0.99);
            return UniversalArbitrationResult {
                track: best_track,
                text: best_text,
                confidence,
                en_coverage,
                candidate_score: best_score,
                rescued: true,
            };
        }

        fallback_english(en_coverage)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::RuhiEngine;
    use crate::fsm::HsuFSM;

    fn type_seq(engine: &mut RuhiEngine, seq: &str) {
        for c in seq.chars() {
            let _ = engine.process_key(c);
        }
    }

    #[test]
    fn test_fuzzy_slots_match_hsu_fsm_syllables_and_tones() {
        let seq = "jn txl uljjhxajcelcxrxjfyf";
        let mut fsm = HsuFSM::new();
        for ch in seq.chars() {
            let _ = fsm.parse_hsu_key(ch);
        }
        let raw: String = fsm.raw_keys.iter().collect();
        let fuzzy = parse_hsu_fuzzy_slots(&raw);
        assert_eq!(fuzzy.invalid_keys, 0);
        assert_eq!(fuzzy.implicit_flushes, 3);
        assert_eq!(fuzzy.committed_slots.len(), fsm.syllables.len());
        for (slot, syl) in fuzzy.committed_slots.iter().zip(fsm.syllables.iter()) {
            let expected_base = format!("{}{}{}", syl.initial, syl.medial, syl.final_part);
            assert_eq!(slot.bases[0], expected_base);
        }
        assert_eq!(fuzzy.committed_slots[3].explicit_tone, None); // ㄓ
        assert_eq!(fuzzy.committed_slots[5].explicit_tone, None); // ㄒㄧㄥ
        assert_eq!(fuzzy.committed_slots[6].explicit_tone, None); // ㄕㄨ
        assert_eq!(fuzzy.committed_slots[4].explicit_tone, Some('4')); // ㄏㄨㄟˋ
    }

    #[test]
    fn test_benchmark_a_in_hsu_and_english_modes() {
        let mut engine = RuhiEngine::new();
        engine.keyboard_mode = "hsu".to_string();
        type_seq(&mut engine, "jn txl uljjhxajcelcxrxjfyf");
        assert_eq!(engine.get_display_text(), "真通用智慧型輸入法");

        engine.reset_buffer();
        engine.keyboard_mode = "english".to_string();
        let arb = engine.arbitrate_universal_keystream("jn txl uljjhxajcelcxrxjfyf");
        assert!(arb.rescued);
        assert_eq!(arb.track, UniversalTrack::ZhTwHsu);
        assert_eq!(arb.text, "真通用智慧型輸入法");

        type_seq(&mut engine, "jn txl uljjhxajcelcxrxjfyf");
        let resp = engine.process_key('\n');
        assert_eq!(resp.action, "commit_enter");
        assert_eq!(resp.committed_chunk, "真通用智慧型輸入法");
    }

    #[test]
    fn test_benchmark_b_in_hsu_and_english_modes() {
        let mut engine = RuhiEngine::new();
        engine.keyboard_mode = "hsu".to_string();
        type_seq(&mut engine, "jen ufemdjn dgshnflejhij");
        assert_eq!(engine.get_display_text(), "金語言真的很厲害");

        engine.reset_buffer();
        engine.keyboard_mode = "english".to_string();
        let arb = engine.arbitrate_universal_keystream("jen ufemdjn dgshnflejhij");
        assert!(arb.rescued);
        assert_eq!(arb.track, UniversalTrack::ZhTwHsu);
        assert_eq!(arb.text, "金語言真的很厲害");

        type_seq(&mut engine, "jen ufemdjn dgshnflejhij");
        let resp = engine.process_key('\n');
        assert_eq!(resp.action, "commit_enter");
        assert_eq!(resp.committed_chunk, "金語言真的很厲害");
    }

    #[test]
    fn test_standard_daikien_and_japanese_romaji_rescue_in_english_mode() {
        let mut engine = RuhiEngine::new();
        engine.keyboard_mode = "english".to_string();

        let std_res = engine.arbitrate_universal_keystream("su3cl3");
        assert!(std_res.rescued);
        assert_eq!(std_res.track, UniversalTrack::ZhTwStandard);
        assert_eq!(std_res.text, "你好");

        let ja_res = engine.arbitrate_universal_keystream("nihongo");
        assert!(ja_res.rescued);
        assert_eq!(ja_res.track, UniversalTrack::JaJpRomaji);
        assert_eq!(ja_res.text, "日本語");
    }

    #[test]
    fn test_negative_controls_remain_untouched_english() {
        let mut engine = RuhiEngine::new();
        engine.keyboard_mode = "english".to_string();
        for sample in [
            "hello world",
            "GOLD",
            "Rust compiler",
            "the quick brown fox",
            "foo_bar",
            "myFunc",
            "https://example.com",
            "C:\\Users\\test",
            "user@example.com",
            "asdf",
        ] {
            let res = engine.arbitrate_universal_keystream(sample);
            assert!(
                !res.rescued && res.track == UniversalTrack::English && res.text == sample,
                "negative control falsely rescued: {:?} -> {:?}",
                sample,
                res
            );
        }
    }

    #[test]
    fn test_mixed_english_the_this_that_still_invalid_pending_in_hsu() {
        for word in ["the", "this", "that"] {
            let mut fsm = HsuFSM::new();
            for ch in word.chars() {
                if !fsm.parse_hsu_key(ch) {
                    break;
                }
                if ch == 'h' {
                    assert!(
                        fsm.has_invalid_pending(),
                        "{} should still produce invalid pending (ㄊㄛ) at 'h'",
                        word
                    );
                }
            }
        }
    }

    #[test]
    fn test_western_space_autocorrect_does_not_corrupt_hsu_tokens() {
        let engine = RuhiEngine::new();
        for tok in ["jn", "txl", "jen", "ufemdjn"] {
            assert!(
                engine.western.evaluate_space_autocorrect("", tok).is_none(),
                "token {:?} unexpectedly altered by western space autocorrect",
                tok
            );
        }
    }

    fn type_auto_and_collect(seq: &str) -> String {
        let mut engine = RuhiEngine::new();
        engine.enable_mixed_english = false; // 驗證零設定：即便使用者關閉混打，auto 模式仍必須全自動運作
        engine.set_keyboard_mode("auto");
        let mut out = String::new();
        for ch in seq.chars() {
            let resp = engine.process_key(ch);
            if !resp.committed_chunk.is_empty() {
                out.push_str(&resp.committed_chunk);
            }
        }
        let enter_resp = engine.process_key('\n');
        if !enter_resp.committed_chunk.is_empty() {
            out.push_str(&enter_resp.committed_chunk);
        } else {
            out.push_str(&engine.get_display_text());
        }
        out
    }

    #[test]
    fn test_auto_mode_zero_config_true_bidirectional_e2e() {
        assert_eq!(type_auto_and_collect("this is a boom"), "this is a boom");
        assert_eq!(type_auto_and_collect("this is a book"), "this is a book");
        assert_eq!(type_auto_and_collect("hello world"), "hello world");
        assert_eq!(type_auto_and_collect("gold"), "gold");

        // 中文與英文混打空白＋Enter
        let mut eng = RuhiEngine::new();
        eng.enable_mixed_english = false;
        eng.set_keyboard_mode("auto");
        for ch in "gold ".chars() {
            let resp = eng.process_key(ch);
            if ch == ' ' {
                assert_eq!(resp.action, "commit_space");
                assert_eq!(resp.committed_chunk, "gold ");
            }
        }

        assert_eq!(
            type_auto_and_collect("lidcjcjkmjgold ufemdjen ufemd"),
            "來試試看gold 語言金語言"
        );
        assert_eq!(type_auto_and_collect("lidcjcjkmjgold"), "來試試看gold");

        // 基準 a 與基準 b（漏按聲調／完整盲打）
        assert_eq!(
            type_auto_and_collect("jn txl uljjhxajcelcxrxjfyf"),
            "真通用智慧型輸入法"
        );
        assert_eq!(
            type_auto_and_collect("jen ufemdjn dgshnflejhij"),
            "金語言真的很厲害"
        );

        // 標準大千即時偵測（su3cl3 -> 你好）
        let mut eng_std = RuhiEngine::new();
        eng_std.enable_mixed_english = false;
        eng_std.set_keyboard_mode("auto");
        for ch in "su3cl3".chars() {
            let _ = eng_std.process_key(ch);
        }
        assert_eq!(eng_std.get_display_text(), "你好");
        assert_eq!(type_auto_and_collect("su3cl3"), "你好");

        // 日文羅馬字（nihongo -> 日本語）與大寫混打（GOLD語言）
        assert_eq!(type_auto_and_collect("nihongo"), "日本語");
        assert_eq!(type_auto_and_collect("GOLDufemd"), "GOLD語言");
    }

    #[test]
    fn test_auto_mode_spaceless_gold_and_ai_bilingual_e2e() {
        // 正向實機盲測案例（純小寫無空白與 GOLD LM 雙語仲裁）
        assert_eq!(type_auto_and_collect("goldjen ufemd"), "gold金語言");
        assert_eq!(type_auto_and_collect("jgj cj goldjen ufemd"), "這是gold金語言");
        assert_eq!(type_auto_and_collect("vumdaigxahxrj"), "全AI規劃");
        assert_eq!(
            type_auto_and_collect("txh lajaifr jmfjenjdxj"),
            "拖累AI發展進度"
        );
        assert_eq!(
            type_auto_and_collect("txh lajaifrjmfjenjdxj"),
            "拖累AI發展進度"
        );
        assert_eq!(type_auto_and_collect("ulj ai ceef vldcj"), "用AI寫程式");
        assert_eq!(type_auto_and_collect("jgj cj vumdai"), "這是全AI");

        // 負向護欄案例（絕不可誤傷正常中文詞彙與英文前綴延伸）
        assert_eq!(type_auto_and_collect("xhf ai "), "我猜");
        assert_eq!(type_auto_and_collect("xhf ai agj"), "我猜測");
        assert_eq!(type_auto_and_collect("vumd ai agj"), "全猜測");
        assert_eq!(type_auto_and_collect("xhf ai nef"), "我猜你");
        assert_eq!(type_auto_and_collect("xhfainef"), "我猜你");
        assert_eq!(type_auto_and_collect("lendcemcl "), "林先生");
        assert_eq!(type_auto_and_collect("mendjxf"), "民主");
        assert_eq!(type_auto_and_collect("madeof"), "沒有");
        assert_eq!(type_auto_and_collect("madeofbmjfyf"), "沒有辦法");
        assert_eq!(type_auto_and_collect("golden"), "golden");
    }

    #[test]
    fn test_auto_mode_daqian_wife_feedback_and_bidirectional_switch_e2e() {
        // 1. 冷啟動 auto 實機大千盲測案例
        assert_eq!(
            type_auto_and_collect("wj/ m/4ai6g45p 2k7w941;4xk7"),
            "通用模式真的太棒了"
        );
        assert_eq!(
            type_auto_and_collect("wj/ m/4ai6g45p 2k7w94gj g4xk7"),
            "通用模式真的太舒適了"
        );
        assert_eq!(type_auto_and_collect("rup wu0 u.3dj/4"), "今天有空");
        assert_eq!(type_auto_and_collect("vu,4vu,4"), "謝謝");
        assert_eq!(type_auto_and_collect("ru.4g45k4u;4"), "就是這樣");

        // 2. 同一 RuhiEngine 實例跨句雙向無縫切換（大千 ⇄ 英文 ⇄ 許氏＋標點）
        let mut eng = RuhiEngine::new();
        eng.enable_mixed_english = false;
        eng.set_keyboard_mode("auto");
        eng.transitions
            .disabled_rules
            .insert("neural_reranker".to_string());

        let send_seq = |engine: &mut RuhiEngine, keys: &str| -> String {
            let mut out = String::new();
            for ch in keys.chars() {
                let resp = engine.process_key(ch);
                if !resp.committed_chunk.is_empty() {
                    out.push_str(&resp.committed_chunk);
                }
            }
            let commit = engine.process_key('\n');
            if !commit.committed_chunk.is_empty() {
                out.push_str(&commit.committed_chunk);
            }
            out
        };

        // 句 1（大千）
        assert_eq!(
            send_seq(&mut eng, "wj/ m/4ai6g45p 2k7w941;4xk7"),
            "通用模式真的太棒了"
        );
        assert!(eng.auto_prefer_standard);
        assert!(eng.fsm.is_standard_layout);

        // 句 2（大千慣性生效：數字 1 / q 開頭第一鍵直接成立）
        assert_eq!(send_seq(&mut eng, "1j4g45k4u;42k7"), "不是這樣的");
        assert_eq!(send_seq(&mut eng, "q/6u.3"), "朋友");
        assert!(eng.auto_prefer_standard);

        // 句 3（英文混打不破壞大千慣性）
        assert_eq!(send_seq(&mut eng, "this is a book"), "this is a book");
        assert!(eng.auto_prefer_standard);
        assert!(eng.fsm.is_standard_layout);

        // 句 4（許氏接手，自動無縫回切許氏軌）
        assert_eq!(
            send_seq(&mut eng, "jn txl uljjhxajcelcxrxjfyf"),
            "真通用智慧型輸入法"
        );
        assert!(!eng.auto_prefer_standard);
        assert!(!eng.fsm.is_standard_layout);

        // 句 5（許氏＋標點與數字／混打負向護欄）
        assert_eq!(send_seq(&mut eng, "xhf,"), "我，");
        assert_eq!(send_seq(&mut eng, "hwf."), "好。");
        assert_eq!(send_seq(&mut eng, "nefhwf,"), "你好，");
        assert_eq!(send_seq(&mut eng, "goldjen ufemd"), "gold金語言");
        assert_eq!(send_seq(&mut eng, "18"), "18");
        assert_eq!(send_seq(&mut eng, "2026"), "2026");
    }

    #[test]
    fn test_auto_mode_chinese_followed_by_short_english_and_e2e() {
        // 1. 許氏中文後接 3 字母常見英文詞＋空白（杜絕 `and ` 誤成 `㞤`／`岑`）
        assert_eq!(
            type_auto_and_collect("lidkmjkmjdyjvem hxnjhgdcufcjjxjen and english "),
            "來看看大千混合許是注音and english "
        );
        assert_eq!(
            type_auto_and_collect("lidkmjkmjdyjvem hxnjhgdcufcjjxjen and English "),
            "來看看大千混合許是注音and English "
        );
        let cufcj_and = type_auto_and_collect("cufcjand english ");
        assert!(
            (cufcj_and == "許氏and english " || cufcj_and == "許是and english ")
                && !cufcj_and.contains('㞤')
                && !cufcj_and.contains('岑'),
            "cufcjand english 應產出許氏/許是接 and english ，實得：{cufcj_and}"
        );

        // 2. 大千中文後接 `and english `（需在既有大千慣性或先啟大千軌情境下）
        let mut eng_daq = RuhiEngine::new();
        eng_daq.enable_mixed_english = false;
        eng_daq.set_keyboard_mode("auto");
        eng_daq.auto_prefer_standard = true;
        eng_daq.fsm.is_standard_layout = true;
        let mut out_daq = String::new();
        for ch in "5j4up and english ".chars() {
            let resp = eng_daq.process_key(ch);
            if !resp.committed_chunk.is_empty() {
                out_daq.push_str(&resp.committed_chunk);
            }
        }
        let end_daq = eng_daq.process_key('\n');
        if !end_daq.committed_chunk.is_empty() {
            out_daq.push_str(&end_daq.committed_chunk);
        }
        assert_eq!(out_daq, "注音and english ");

        // 3. 許氏中文後接其他 3 字母英文詞與非法許氏前綴英文詞
        assert_eq!(type_auto_and_collect("jxjen for rust "), "注音for rust ");
        assert_eq!(type_auto_and_collect("jxjen this book "), "注音this book ");
        assert_eq!(type_auto_and_collect("jxjen api "), "注音API ");

        // 4. 負向護欄：高頻許氏單字絕不被 `mad ` / `lid ` 誤劫持為英文
        assert_eq!(type_auto_and_collect("xhf mad "), "我沒");
        assert_eq!(type_auto_and_collect("xhf lid "), "我來");
        assert_eq!(type_auto_and_collect("xhf ai "), "我猜");
    }
}
