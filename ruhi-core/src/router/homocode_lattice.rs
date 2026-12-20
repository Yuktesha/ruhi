//! RuhI (如喜) Universal Multi-Language Homocode Lattice (`homocode_lattice.rs`)
//!
//! 實作 [`docs/RUHI_UNIVERSAL_HOMOCODE_LATTICE_SPEC.md`] Phase 1 核心架構：
//! - 統一按鍵事件原子 (`KeyEventAtom`) 與泛語言軌道識別 (`TrackId` / `TrackConfigEntry`)
//! - 零侵入保證 (`Zero-Intrusion`): 未勾選軌道之 Emitter 不被調用，產出邊數嚴格為 0
//! - 雙向多軌詞網格 (`KeySpanLattice`) 與有界 Beam 裁剪 (`B_track <= 6`, `B_total <= 24`)
//! - Phase 1 五大軌道 Emitter：`ZhHsu`、`ZhStandard`、`En`、`LatinIdent`、`Numeric`
//! - 2-Best Key-Span Viterbi 求解器與防閃爍遲滯輔助函式 (`apply_display_hysteresis`)
//! - 跨語言同碼候選彙整 (`collect_homocode_candidates_for_span`)

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::lexicon::LexiconManager;
use crate::router::gold_universal::{
    canonicalize_rescued_english_token, parse_hsu_fuzzy_slots_with_raw,
    parse_standard_fuzzy_slots_with_raw, FuzzySlotWithRaw,
};
use crate::western::WesternEngine;

/// 單軌每個 `(track, end_key)` 區間之最大保留邊數上限。
pub const BEAM_PER_TRACK_SPAN: usize = 6;
/// 單一起始鍵位 `start_key` 之全域最大保留邊數上限。
pub const BEAM_TOTAL_PER_START: usize = 24;
/// 組字中途跨軌切換防閃爍遲滯閾值。
pub const HYSTERESIS_SWITCH_MARGIN: f64 = 3.5;

/// 零外部依賴之輕量位元旗標集合 (`EdgeFlags`)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct EdgeFlags(pub u32);

impl EdgeFlags {
    pub const EMPTY: Self = Self(0);
    pub const EXPLICIT_TERMINATOR: Self = Self(1 << 0);
    pub const SHIFT_START: Self = Self(1 << 1);
    pub const ALL_CAPS: Self = Self(1 << 2);
    pub const HAS_INTERNAL_UPPER: Self = Self(1 << 3);
    pub const HAS_DIGIT: Self = Self(1 << 4);
    pub const IS_COMPOUND: Self = Self(1 << 5);
    pub const IS_OOV_FALLBACK: Self = Self(1 << 6);
    pub const IS_PREFIX_ONLY: Self = Self(1 << 7);
    pub const USER_PINNED: Self = Self(1 << 8);
    pub const CONTAINS_SPACE: Self = Self(1 << 9);

    #[inline]
    pub const fn empty() -> Self {
        Self(0)
    }

    #[inline]
    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    #[inline]
    pub fn insert(&mut self, other: Self) {
        self.0 |= other.0;
    }

    #[inline]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

/// 統一的底層按鍵事件原子。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyEventAtom {
    pub raw_char: char,
    pub lower_char: char,
    pub shift: bool,
    pub is_numpad: bool,
    pub timestamp_ms: u64,
}

impl KeyEventAtom {
    /// 從原始按鍵字串建立 `KeyEventAtom` 序列（大寫 ASCII 自動標記 `shift = true`）。
    pub fn from_raw_str(raw: &str) -> Vec<Self> {
        raw.chars()
            .enumerate()
            .map(|(i, ch)| Self {
                raw_char: ch,
                lower_char: ch.to_ascii_lowercase(),
                shift: ch.is_ascii_uppercase(),
                is_numpad: false,
                timestamp_ms: i as u64,
            })
            .collect()
    }
}

/// 泛語言同碼軌道識別碼。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrackId {
    ZhHsu,
    ZhStandard,
    ZhEt26,
    ZhPinyin,
    ZhCangjie,
    ZhArray30,
    ZhLongkan,
    ZhFourCorner,
    En,
    Fr,
    De,
    Es,
    SaAm,
    JaRomaji,
    KoRomaja,
    Ko2Set,
    LatinIdent,
    Numeric,
    UserAbbrev,
}

impl TrackId {
    pub fn from_str_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "zh_hsu" | "hsu" | "auto" => Some(Self::ZhHsu),
            "zh_standard" | "standard" | "daikien" => Some(Self::ZhStandard),
            "zh_et26" | "et26" => Some(Self::ZhEt26),
            "zh_pinyin" | "pinyin" | "py" | "hanyu" | "tongyong" => Some(Self::ZhPinyin),
            "zh_cangjie" | "cangjie" => Some(Self::ZhCangjie),
            "zh_array30" | "array30" | "ar30" => Some(Self::ZhArray30),
            "zh_longkan" | "longkan" | "lk" => Some(Self::ZhLongkan),
            "zh_four_corner" | "four_corner" | "4corner" | "fc" => Some(Self::ZhFourCorner),
            "en" | "english" => Some(Self::En),
            "fr" | "french" => Some(Self::Fr),
            "de" | "german" => Some(Self::De),
            "es" | "spanish" => Some(Self::Es),
            "sa_am" | "sanskrit" => Some(Self::SaAm),
            "ja_romaji" | "japanese" | "jp" | "romaji" => Some(Self::JaRomaji),
            "ko_romaja" | "korean" | "ko" | "romaja" => Some(Self::KoRomaja),
            "ko_2set" | "dubeolsik" => Some(Self::Ko2Set),
            "ident" | "latin_ident" | "identifier" => Some(Self::LatinIdent),
            "num" | "numeric" | "number" => Some(Self::Numeric),
            "user_abbrev" | "abbrev" => Some(Self::UserAbbrev),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ZhHsu => "zh_hsu",
            Self::ZhStandard => "zh_standard",
            Self::ZhEt26 => "zh_et26",
            Self::ZhPinyin => "zh_pinyin",
            Self::ZhCangjie => "zh_cangjie",
            Self::ZhArray30 => "zh_array30",
            Self::ZhLongkan => "zh_longkan",
            Self::ZhFourCorner => "zh_four_corner",
            Self::En => "en",
            Self::Fr => "fr",
            Self::De => "de",
            Self::Es => "es",
            Self::SaAm => "sa_am",
            Self::JaRomaji => "ja_romaji",
            Self::KoRomaja => "ko_romaja",
            Self::Ko2Set => "ko_2set",
            Self::LatinIdent => "latin_ident",
            Self::Numeric => "numeric",
            Self::UserAbbrev => "user_abbrev",
        }
    }

    pub const fn short_badge(self) -> &'static str {
        match self {
            Self::ZhHsu
            | Self::ZhStandard
            | Self::ZhEt26
            | Self::ZhPinyin
            | Self::ZhCangjie
            | Self::ZhArray30
            | Self::ZhLongkan
            | Self::ZhFourCorner => "中",
            Self::En => "英",
            Self::Fr => "法",
            Self::De => "德",
            Self::Es => "西",
            Self::SaAm => "梵",
            Self::JaRomaji => "日",
            Self::KoRomaja | Self::Ko2Set => "韓",
            Self::LatinIdent => "識",
            Self::Numeric => "數",
            Self::UserAbbrev => "縮",
        }
    }

    #[inline]
    pub const fn is_cjk_zh(self) -> bool {
        matches!(
            self,
            Self::ZhHsu
                | Self::ZhStandard
                | Self::ZhEt26
                | Self::ZhPinyin
                | Self::ZhCangjie
                | Self::ZhArray30
                | Self::ZhLongkan
                | Self::ZhFourCorner
        )
    }

    #[inline]
    pub const fn is_western(self) -> bool {
        matches!(self, Self::En | Self::Fr | Self::De | Self::Es | Self::SaAm)
    }

    #[inline]
    pub const fn is_latin_like(self) -> bool {
        self.is_western() || matches!(self, Self::LatinIdent)
    }
}

/// 軌道在混打詞網格中之角色。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrackRole {
    Primary,
    MixedSecondary,
    AuxiliaryOnly,
}

/// 單一軌道之混打設定項目。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrackConfigEntry {
    pub track: TrackId,
    pub role: TrackRole,
    #[serde(default)]
    pub prior_bias: f64,
}

/// 詞網格邊之語意實體類別。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntityClass {
    CjkWord,
    LatinWord,
    SingleUpper,
    Identifier,
    Number,
    Punctuation,
    Space,
    Kana,
    Hangul,
}

/// 跨越原始按鍵區間 `[start_key, end_key)` 之單條同碼候選邊。
#[derive(Debug, Clone)]
pub struct HomocodeEdge {
    pub start_key: usize,
    pub end_key: usize,
    pub track: TrackId,
    pub surface: String,
    pub display_surface: String,
    pub base_score: f64,
    pub flags: EdgeFlags,
    pub entity_class: EntityClass,
    pub bopomofo_key: Option<String>,
}

/// 使用者明確選字後對特定按鍵區間之釘選約束。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeySpanPin {
    pub start_key: usize,
    pub end_key: usize,
    pub track: TrackId,
    pub surface: String,
}

/// 跨語言同碼候選彙整項目（供 `↓` 候選窗顯示與排序）。
#[derive(Debug, Clone)]
pub struct HomocodeCandidateGroup {
    pub surface: String,
    pub track: TrackId,
    pub badge: &'static str,
    pub key_span: (usize, usize),
    pub score: f64,
    pub entity_class: EntityClass,
}

/// 多軌同碼詞網格圖 (`KeySpanLattice`)。
#[derive(Debug, Clone)]
pub struct KeySpanLattice {
    pub keys: Vec<KeyEventAtom>,
    pub active_tracks: Vec<TrackConfigEntry>,
    pub edges_by_start: Vec<Vec<HomocodeEdge>>,
    pub pinned_spans: Vec<KeySpanPin>,
    pub manual_key_cuts: Vec<usize>,
    pub edges_emitted_by_track: HashMap<TrackId, usize>,
}

impl KeySpanLattice {
    /// 查詢指定軌道在此網格中實際產出之候選邊數（供 Zero-Intrusion 嚴格驗證）。
    pub fn emitted_count(&self, track: TrackId) -> usize {
        self.edges_emitted_by_track.get(&track).copied().unwrap_or(0)
    }

    pub fn primary_track(&self) -> Option<TrackId> {
        self.active_tracks
            .iter()
            .find(|t| t.role == TrackRole::Primary)
            .map(|t| t.track)
            .or_else(|| self.active_tracks.first().map(|t| t.track))
    }

    pub fn track_prior_bias(&self, track: TrackId) -> f64 {
        self.active_tracks
            .iter()
            .find(|t| t.track == track)
            .map(|t| t.prior_bias)
            .unwrap_or(0.0)
    }
}

/// 2-Best Key-Span Viterbi 解碼輸出結果。
#[derive(Debug, Clone)]
pub struct HomocodeDecodeResult {
    pub edges: Vec<HomocodeEdge>,
    pub text: String,
    pub total_score: f64,
    pub margin_vs_second: f64,
    pub second_best_text: Option<String>,
    pub top_candidates_at_end: Vec<HomocodeCandidateGroup>,
}

/// Emitter 共享唯讀上下文。
pub struct EmitterContext<'a> {
    pub lexicon: &'a LexiconManager,
    pub western: &'a WesternEngine,
    pub left_ctx: Option<&'a str>,
    pub prior_was_english: bool,
}

/// 泛語言軌道候選邊產生器介面。
pub trait TrackEmitter {
    fn track_id(&self) -> TrackId;
    fn emit(&self, keys: &[KeyEventAtom], ctx: &EmitterContext<'_>, out: &mut Vec<HomocodeEdge>);
}

/// 向後相容之軌道設定解析器：
/// - 若 `explicit_tracks` 非空，嚴格採用該清單（Zero-Intrusion）。
/// - 否則依據 `keyboard_mode` 與 `enable_mixed_english` 自動合成 Phase 1 軌道。
pub fn resolve_homocode_tracks(
    keyboard_mode: &str,
    enable_mixed_english: bool,
    western_languages: &[String],
    mixed_typing_modes: &[String],
    explicit_tracks: &[TrackConfigEntry],
) -> Vec<TrackConfigEntry> {
    if !explicit_tracks.is_empty() {
        return explicit_tracks.to_vec();
    }

    let kb_lower = keyboard_mode.trim().to_ascii_lowercase();
    let primary = TrackId::from_str_id(&kb_lower).unwrap_or(TrackId::ZhHsu);
    let mut tracks = vec![TrackConfigEntry {
        track: primary,
        role: TrackRole::Primary,
        prior_bias: 0.0,
    }];

    let mode_allows_mixed = if mixed_typing_modes.is_empty() {
        enable_mixed_english
    } else {
        enable_mixed_english
            && mixed_typing_modes
                .iter()
                .any(|m| m.trim().eq_ignore_ascii_case(&kb_lower))
    };

    if mode_allows_mixed {
        let wants_en = western_languages.is_empty()
            || western_languages
                .iter()
                .any(|l| l.trim().eq_ignore_ascii_case("en") || l.trim().eq_ignore_ascii_case("english"));
        if wants_en && primary != TrackId::En {
            tracks.push(TrackConfigEntry {
                track: TrackId::En,
                role: TrackRole::MixedSecondary,
                prior_bias: 0.0,
            });
        }
        if primary != TrackId::LatinIdent {
            tracks.push(TrackConfigEntry {
                track: TrackId::LatinIdent,
                role: TrackRole::MixedSecondary,
                prior_bias: 0.0,
            });
        }
        if primary != TrackId::Numeric {
            tracks.push(TrackConfigEntry {
                track: TrackId::Numeric,
                role: TrackRole::MixedSecondary,
                prior_bias: 0.0,
            });
        }
    }

    tracks
}

/// 判斷是否應該套用組字中途防閃爍遲滯（true = 維持舊顯示，false = 允許切換至新軌）。
pub fn apply_display_hysteresis(
    prev_surface: &str,
    prev_track: TrackId,
    best_surface: &str,
    best_track: TrackId,
    margin_vs_second: f64,
    is_hard_boundary: bool,
) -> bool {
    if is_hard_boundary || prev_track == best_track || prev_surface == best_surface {
        return false;
    }
    margin_vs_second < HYSTERESIS_SWITCH_MARGIN
}

#[inline]
fn is_cjk_char(ch: char) -> bool {
    matches!(
        ch,
        '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}'
    )
}

#[inline]
fn left_ctx_ends_with_cjk(left_ctx: Option<&str>) -> bool {
    left_ctx
        .and_then(|s| s.trim_end().chars().last())
        .map_or(false, is_cjk_char)
}

#[inline]
fn tone_mark_for(tone: char) -> &'static str {
    match tone {
        '2' => "ˊ",
        '3' => "ˇ",
        '4' => "ˋ",
        '5' => "˙",
        _ => "",
    }
}

#[inline]
fn is_known_acronym_upper(tok: &str) -> bool {
    if tok.len() < 2 || tok.len() > 8 || !tok.bytes().all(|b| b.is_ascii_uppercase()) {
        return false;
    }
    let lower = tok.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "ai" | "api" | "sdk" | "cli" | "gui" | "cpu" | "gpu" | "npu" | "tpu" | "llm"
            | "ml" | "rag" | "nlp" | "ram" | "rom" | "ssd" | "hdd" | "usb" | "sql"
            | "html" | "css" | "xml" | "json" | "yaml" | "http" | "https" | "ssh"
            | "ssl" | "tls" | "tcp" | "udp" | "dns" | "vpn" | "cdn" | "jwt" | "ide"
            | "ime" | "tsf" | "ffi" | "abi" | "ast" | "dag" | "wasm" | "os" | "ui"
            | "ux" | "url" | "uri" | "ip" | "pdf" | "png" | "jpg" | "svg" | "csv"
            | "tsv" | "db" | "io" | "utf" | "ibus" | "rtx" | "fps" | "dpi"
    )
}

#[inline]
fn score_from_lexicon_freq(weight: f32) -> f64 {
    (weight.max(1.0) as f64).ln().clamp(0.0, 9.0)
}

#[inline]
fn is_bopomofo_glyph(ch: char) -> bool {
    matches!(ch, '\u{3100}'..='\u{312F}')
}

fn push_top_lexicon_matches_for_span(
    lexicon: &LexiconManager,
    bpm_query: &str,
    expected_chars: usize,
    limit: usize,
) -> Vec<(String, f32)> {
    let mut best: Vec<(String, f32)> = Vec::new();
    lexicon.for_each_bopomofo_match(bpm_query, true, |entry| {
        if entry.word.chars().count() != expected_chars {
            return;
        }
        // 混打詞網格不將裸注音符號（如 ㄍ、ㄊ、ㄟ）當成正常漢字詞彙競爭
        if entry.word.chars().any(is_bopomofo_glyph) {
            return;
        }
        let w = entry.weight as f32;
        if let Some(pos) = best.iter().position(|(ew, _)| ew == entry.word) {
            if w > best[pos].1 {
                best[pos].1 = w;
            }
            return;
        }
        best.push((entry.word.to_string(), w));
    });
    best.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    best.truncate(limit);
    best
}

fn emit_zh_edges_from_slots(
    slots: &[FuzzySlotWithRaw],
    base_offset: usize,
    keys: &[KeyEventAtom],
    track: TrackId,
    ctx: &EmitterContext<'_>,
    out: &mut Vec<HomocodeEdge>,
) {
    if slots.is_empty() {
        return;
    }
    for s_idx in 0..slots.len() {
        let max_len = 6.min(slots.len() - s_idx);
        for span_len in 1..=max_len {
            let e_idx = s_idx + span_len - 1;
            let raw_start = base_offset + slots[s_idx].raw_start;
            let raw_end = base_offset + slots[e_idx].raw_end;
            if raw_start >= raw_end || raw_end > keys.len() {
                continue;
            }
            let slice = &slots[s_idx..=e_idx];
            let all_explicit = slice.iter().all(|s| s.slot.explicit_tone.is_some());
            let shift_start = keys[raw_start].shift;

            if span_len == 1 {
                let sw = &slice[0];
                let Some(base) = sw.slot.bases.first() else {
                    continue;
                };
                if base.is_empty() {
                    continue;
                }
                let mut candidates: Vec<(String, f32, String)> = Vec::new();
                if let Some(tone) = sw.slot.explicit_tone {
                    let bpm = format!("{}{}", base, tone_mark_for(tone));
                    for (word, wt) in push_top_lexicon_matches_for_span(ctx.lexicon, &bpm, 1, 4) {
                        candidates.push((word, wt, bpm.clone()));
                    }
                } else {
                    for tone in ['1', '2', '3', '4'] {
                        let bpm = format!("{}{}", base, tone_mark_for(tone));
                        for (word, wt) in push_top_lexicon_matches_for_span(ctx.lexicon, &bpm, 1, 2) {
                            if !candidates.iter().any(|(w, _, _)| w == &word) {
                                candidates.push((word, wt, bpm.clone()));
                            }
                        }
                    }
                    candidates.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
                    candidates.truncate(4);
                }

                for (word, wt, bpm) in candidates {
                    let freq_term = score_from_lexicon_freq(wt);
                    let mut flags = EdgeFlags::empty();
                    let mut base_score = if sw.slot.explicit_tone.is_some() {
                        flags.insert(EdgeFlags::EXPLICIT_TERMINATOR);
                        5.2 + freq_term * 0.65
                    } else {
                        0.6 + freq_term * 0.30
                    };
                    if shift_start {
                        flags.insert(EdgeFlags::SHIFT_START);
                        base_score -= 12.0;
                    }
                    out.push(HomocodeEdge {
                        start_key: raw_start,
                        end_key: raw_end,
                        track,
                        surface: word.clone(),
                        display_surface: word,
                        base_score,
                        flags,
                        entity_class: EntityClass::CjkWord,
                        bopomofo_key: Some(bpm),
                    });
                }
            } else {
                // Multi-syllable compound (2..=6 chars): only build exact query when all explicit,
                // or expand 2-char implicit windows with tones 1..4 to stay fast.
                let mut bpm_queries: Vec<String> = Vec::new();
                if all_explicit {
                    let parts: Option<Vec<String>> = slice
                        .iter()
                        .map(|sw| {
                            let b = sw.slot.bases.first()?;
                            let t = sw.slot.explicit_tone?;
                            Some(format!("{}{}", b, tone_mark_for(t)))
                        })
                        .collect();
                    if let Some(p) = parts {
                        bpm_queries.push(p.join(" "));
                    }
                } else if span_len == 2 {
                    if let (Some(b0), Some(b1)) = (slice[0].slot.bases.first(), slice[1].slot.bases.first()) {
                        let t0s: &[char] = match slice[0].slot.explicit_tone {
                            Some('1') => &['1'],
                            Some('2') => &['2'],
                            Some('3') => &['3'],
                            Some('4') => &['4'],
                            Some('5') => &['5'],
                            _ => &['1', '2', '3', '4'],
                        };
                        let t1s: &[char] = match slice[1].slot.explicit_tone {
                            Some('1') => &['1'],
                            Some('2') => &['2'],
                            Some('3') => &['3'],
                            Some('4') => &['4'],
                            Some('5') => &['5'],
                            _ => &['1', '2', '3', '4'],
                        };
                        for &t0 in t0s {
                            for &t1 in t1s {
                                bpm_queries.push(format!("{}{} {}{}", b0, tone_mark_for(t0), b1, tone_mark_for(t1)));
                            }
                        }
                    }
                }

                let mut matched_words: Vec<(String, f32, String)> = Vec::new();
                for q in bpm_queries {
                    for (word, wt) in push_top_lexicon_matches_for_span(ctx.lexicon, &q, span_len, 3) {
                        if let Some(pos) = matched_words.iter().position(|(w, _, _)| w == &word) {
                            if wt > matched_words[pos].1 {
                                matched_words[pos] = (word, wt, q.clone());
                            }
                        } else {
                            matched_words.push((word, wt, q.clone()));
                        }
                    }
                }
                matched_words.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
                matched_words.truncate(4);

                for (word, wt, bpm) in matched_words {
                    let freq_term = score_from_lexicon_freq(wt);
                    let mut flags = EdgeFlags::IS_COMPOUND;
                    if all_explicit {
                        flags.insert(EdgeFlags::EXPLICIT_TERMINATOR);
                    }
                    let mut base_score = if all_explicit {
                        (4.4 * span_len as f64) + freq_term * 0.75 + (4.5 * (span_len - 1) as f64)
                    } else {
                        (1.6 * span_len as f64) + freq_term * 0.45 + (1.0 * (span_len - 1) as f64)
                    };
                    if shift_start {
                        flags.insert(EdgeFlags::SHIFT_START);
                        base_score -= 12.0;
                    }
                    out.push(HomocodeEdge {
                        start_key: raw_start,
                        end_key: raw_end,
                        track,
                        surface: word.clone(),
                        display_surface: word,
                        base_score: base_score.min(34.0),
                        flags,
                        entity_class: EntityClass::CjkWord,
                        bopomofo_key: Some(bpm),
                    });
                }
            }
        }
    }
}

/// 許氏雙拼注音軌道產生器 (`TrackId::ZhHsu`)。
pub struct ZhHsuEmitter;

impl TrackEmitter for ZhHsuEmitter {
    fn track_id(&self) -> TrackId {
        TrackId::ZhHsu
    }

    fn emit(&self, keys: &[KeyEventAtom], ctx: &EmitterContext<'_>, out: &mut Vec<HomocodeEdge>) {
        let mut i = 0;
        while i < keys.len() {
            if !keys[i].raw_char.is_ascii_alphabetic() {
                i += 1;
                continue;
            }
            let seg_start = i;
            while i < keys.len() && keys[i].raw_char.is_ascii_alphabetic() {
                i += 1;
            }
            let seg_end = i;
            let seg_str: String = keys[seg_start..seg_end].iter().map(|k| k.raw_char).collect();

            // 完整區間解析（以小寫送入許氏狀態機，但保留 shift 旗標於邊上）。
            let (mut committed, pending, _, _, invalid) = parse_hsu_fuzzy_slots_with_raw(&seg_str.to_ascii_lowercase());
            if let Some(p) = pending {
                committed.push(p);
            }
            if invalid == 0 {
                emit_zh_edges_from_slots(&committed, seg_start, keys, TrackId::ZhHsu, ctx, out);
            }

            // 關鍵：若開頭為單一大寫 Shift 字母（如 `Fmad` / `Amad` / `Cmad` / `Emad`），
            // 同步解析 `[seg_start + 1, seg_end)`，使 `SingleUpper("F") + ZhHsu("沒")` 自然競爭！
            if seg_end - seg_start >= 2 && keys[seg_start].shift {
                let tail_start = seg_start + 1;
                let tail_str: String = keys[tail_start..seg_end]
                    .iter()
                    .map(|k| k.lower_char)
                    .collect();
                let (mut t_comm, t_pend, _, _, t_inv) = parse_hsu_fuzzy_slots_with_raw(&tail_str);
                if let Some(p) = t_pend {
                    t_comm.push(p);
                }
                if t_inv == 0 {
                    emit_zh_edges_from_slots(&t_comm, tail_start, keys, TrackId::ZhHsu, ctx, out);
                }
            }
        }
    }
}

#[inline]
fn is_standard_daikien_key(ch: char) -> bool {
    let k = ch.to_ascii_lowercase();
    matches!(
        k,
        '1' | '2' | '3' | '4' | '5' | '6' | '7' | '8' | '9' | '0'
            | 'q' | 'w' | 'e' | 'r' | 't' | 'y' | 'u' | 'i' | 'o' | 'p'
            | 'a' | 's' | 'd' | 'f' | 'g' | 'h' | 'j' | 'k' | 'l' | ';'
            | 'z' | 'x' | 'c' | 'v' | 'b' | 'n' | 'm' | ',' | '.' | '/' | '-'
    )
}

/// 標準大千注音軌道產生器 (`TrackId::ZhStandard`)。
pub struct ZhStandardEmitter;

impl TrackEmitter for ZhStandardEmitter {
    fn track_id(&self) -> TrackId {
        TrackId::ZhStandard
    }

    fn emit(&self, keys: &[KeyEventAtom], ctx: &EmitterContext<'_>, out: &mut Vec<HomocodeEdge>) {
        let mut i = 0;
        while i < keys.len() {
            if !is_standard_daikien_key(keys[i].raw_char) {
                i += 1;
                continue;
            }
            let seg_start = i;
            while i < keys.len() && is_standard_daikien_key(keys[i].raw_char) {
                i += 1;
            }
            let seg_end = i;
            let seg_str: String = keys[seg_start..seg_end].iter().map(|k| k.raw_char).collect();
            let (mut committed, pending, _, _, invalid) = parse_standard_fuzzy_slots_with_raw(&seg_str);
            if let Some(p) = pending {
                committed.push(p);
            }
            if invalid == 0 {
                emit_zh_edges_from_slots(&committed, seg_start, keys, TrackId::ZhStandard, ctx, out);
            }
            if seg_end - seg_start >= 2 && keys[seg_start].shift {
                let tail_start = seg_start + 1;
                let tail_str: String = keys[tail_start..seg_end].iter().map(|k| k.raw_char).collect();
                let (mut t_comm, t_pend, _, _, t_inv) = parse_standard_fuzzy_slots_with_raw(&tail_str);
                if let Some(p) = t_pend {
                    t_comm.push(p);
                }
                if t_inv == 0 {
                    emit_zh_edges_from_slots(&t_comm, tail_start, keys, TrackId::ZhStandard, ctx, out);
                }
            }
        }
    }
}

/// 英文詞彙軌道產生器 (`TrackId::En`)。
pub struct WesternEnglishEmitter;

impl TrackEmitter for WesternEnglishEmitter {
    fn track_id(&self) -> TrackId {
        TrackId::En
    }

    fn emit(&self, keys: &[KeyEventAtom], ctx: &EmitterContext<'_>, out: &mut Vec<HomocodeEdge>) {
        let mut i = 0;
        while i < keys.len() {
            if !keys[i].raw_char.is_ascii_alphabetic() {
                i += 1;
                continue;
            }
            let s = i;
            while i < keys.len()
                && (keys[i].raw_char.is_ascii_alphabetic()
                    || (keys[i].raw_char == '\''
                        && i > s
                        && i + 1 < keys.len()
                        && keys[i + 1].raw_char.is_ascii_alphabetic()))
            {
                i += 1;
            }
            let e = i;
            let raw_tok: String = keys[s..e].iter().map(|k| k.raw_char).collect();
            let lower = raw_tok.to_ascii_lowercase();
            let tok_len = raw_tok.len();

            // 防毒守衛：單一大寫 + 三鍵顯式許氏音節（如 `Fmad` / `Amad`）若不在歐文字典中，嚴禁生成歐文詞邊。
            if WesternEngine::is_single_upper_plus_explicit_hsu_tail(&raw_tok)
                && !ctx.western.lexicon.contains(&lower)
            {
                continue;
            }

            let dict_weight = ctx.western.lexicon.get_weight(&lower);
            let mut flags = EdgeFlags::empty();
            if keys[s].shift {
                flags.insert(EdgeFlags::SHIFT_START);
            }
            if tok_len >= 2 && raw_tok.bytes().all(|b| b.is_ascii_uppercase()) {
                flags.insert(EdgeFlags::ALL_CAPS);
            }
            if raw_tok.chars().skip(1).any(|c| c.is_ascii_uppercase()) {
                flags.insert(EdgeFlags::HAS_INTERNAL_UPPER);
            }

            if let Some(wt) = dict_weight {
                let is_single_word = tok_len == 1;
                let base_score = if is_single_word {
                    if lower == "i" && keys[s].shift {
                        7.0
                    } else if lower == "a" {
                        // 僅於前後為空白／句界時給予合理分數，避免吞掉中文按鍵
                        let left_ok = s == 0 || keys[s - 1].raw_char.is_whitespace();
                        let right_ok = e == keys.len() || keys[e].raw_char.is_whitespace();
                        if left_ok && right_ok {
                            6.5
                        } else {
                            2.5
                        }
                    } else {
                        1.5
                    }
                } else {
                    let len_term = (3.4 * tok_len as f64).min(24.0);
                    let freq_term = (wt as f64 / 22.0).clamp(1.0, 4.5);
                    let mut sc = len_term + freq_term;
                    if flags.contains(EdgeFlags::SHIFT_START) {
                        sc += 5.0;
                    }
                    if flags.contains(EdgeFlags::ALL_CAPS) && tok_len >= 2 {
                        sc += 4.0;
                    }
                    sc.min(34.0)
                };

                let display = if flags.contains(EdgeFlags::SHIFT_START)
                    || flags.contains(EdgeFlags::HAS_INTERNAL_UPPER)
                    || flags.contains(EdgeFlags::ALL_CAPS)
                {
                    raw_tok.clone()
                } else {
                    canonicalize_rescued_english_token(&raw_tok)
                };
                out.push(HomocodeEdge {
                    start_key: s,
                    end_key: e,
                    track: TrackId::En,
                    surface: display.clone(),
                    display_surface: display,
                    base_score,
                    flags,
                    entity_class: EntityClass::LatinWord,
                    bopomofo_key: None,
                });
            } else if e == keys.len() && tok_len >= 3 && ctx.western.lexicon.has_prefix(&lower) {
                // 未完詞前綴提示邊：僅給予低權重 fallback，避免搶佔已完成中文音節。
                let mut p_flags = flags;
                p_flags.insert(EdgeFlags::IS_PREFIX_ONLY);
                let base_score = (1.5 * tok_len as f64).min(8.0);
                out.push(HomocodeEdge {
                    start_key: s,
                    end_key: e,
                    track: TrackId::En,
                    surface: raw_tok.clone(),
                    display_surface: raw_tok,
                    base_score,
                    flags: p_flags,
                    entity_class: EntityClass::LatinWord,
                    bopomofo_key: None,
                });
            } else if tok_len >= 2 && flags.contains(EdgeFlags::SHIFT_START) && !keys[s + 1..e].iter().any(|k| k.shift) {
                // 未收錄但明顯大寫開頭的專有名詞（如新品牌），若非單大寫許氏尾巴則保留低優先候選
                let mut oov_flags = flags;
                oov_flags.insert(EdgeFlags::IS_OOV_FALLBACK);
                let base_score = (1.8 * tok_len as f64).min(12.0) + 1.5;
                out.push(HomocodeEdge {
                    start_key: s,
                    end_key: e,
                    track: TrackId::En,
                    surface: raw_tok.clone(),
                    display_surface: raw_tok,
                    base_score,
                    flags: oov_flags,
                    entity_class: EntityClass::LatinWord,
                    bopomofo_key: None,
                });
            }
        }
    }
}

/// 識別字／縮寫／單一大寫標籤軌道產生器 (`TrackId::LatinIdent`)。
pub struct LatinIdentEmitter;

impl TrackEmitter for LatinIdentEmitter {
    fn track_id(&self) -> TrackId {
        TrackId::LatinIdent
    }

    fn emit(&self, keys: &[KeyEventAtom], _ctx: &EmitterContext<'_>, out: &mut Vec<HomocodeEdge>) {
        // 1. 單一大寫前綴原子 `SingleUpper` `[i, i+1)`（如 `F` in `F沒`, `A` in `A沒`）
        for (i, k) in keys.iter().enumerate() {
            if k.raw_char.is_ascii_uppercase() {
                let s_str = k.raw_char.to_string();
                out.push(HomocodeEdge {
                    start_key: i,
                    end_key: i + 1,
                    track: TrackId::LatinIdent,
                    surface: s_str.clone(),
                    display_surface: s_str,
                    base_score: 5.5,
                    flags: EdgeFlags::SHIFT_START,
                    entity_class: EntityClass::SingleUpper,
                    bopomofo_key: None,
                });
            }
        }

        // 2. 複合識別字：英數混雜 (`F2A`, `V2.0`, `RTX5070`)、`camelCase`、`snake_case`、全大寫縮寫 (`AI`, `API`)
        let is_ident_char = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '.';
        let mut i = 0;
        while i < keys.len() {
            if !is_ident_char(keys[i].raw_char) || keys[i].raw_char == '.' {
                i += 1;
                continue;
            }
            let s = i;
            while i < keys.len() && is_ident_char(keys[i].raw_char) {
                i += 1;
            }
            let mut e = i;
            // 移除結尾句點（`V2.0.` -> `V2.0`）
            while e > s && keys[e - 1].raw_char == '.' {
                e -= 1;
            }
            if e <= s {
                continue;
            }
            let tok: String = keys[s..e].iter().map(|k| k.raw_char).collect();
            let has_alpha = tok.bytes().any(|b| b.is_ascii_alphabetic());
            let has_digit = tok.bytes().any(|b| b.is_ascii_digit());
            let has_underscore = tok.contains('_');
            let has_internal_upper = tok.chars().skip(1).any(|c| c.is_ascii_uppercase());
            let is_camel_or_pascal = has_alpha
                && has_internal_upper
                && tok.bytes().any(|b| b.is_ascii_lowercase());
            let is_acronym = is_known_acronym_upper(&tok);

            let is_ident = (has_alpha && has_digit)
                || (has_alpha && has_underscore)
                || is_camel_or_pascal
                || is_acronym;

            if is_ident {
                let mut flags = EdgeFlags::empty();
                if keys[s].shift {
                    flags.insert(EdgeFlags::SHIFT_START);
                }
                if has_digit {
                    flags.insert(EdgeFlags::HAS_DIGIT);
                }
                if has_internal_upper {
                    flags.insert(EdgeFlags::HAS_INTERNAL_UPPER);
                }
                if tok.len() >= 2
                    && tok
                        .bytes()
                        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
                {
                    flags.insert(EdgeFlags::ALL_CAPS);
                }
                // 避免全小寫＋純大千聲調數字（如 `su3cl3` / `ji3g4`）壓過顯式大千雙字詞
                let looks_like_daikien_explicit = !flags.contains(EdgeFlags::SHIFT_START)
                    && !has_internal_upper
                    && !has_underscore
                    && !tok.contains('.')
                    && tok.bytes().all(|b| {
                        b.is_ascii_lowercase() || matches!(b, b'3' | b'4' | b'6' | b'7')
                    })
                    && {
                        let (std_comm, std_pend, exp_cnt, _, inv) =
                            parse_standard_fuzzy_slots_with_raw(&tok);
                        inv == 0 && std_pend.is_none() && exp_cnt >= 2 && std_comm.len() >= 2
                    };
                let base_score = if looks_like_daikien_explicit {
                    4.0
                } else {
                    let len_term = (3.4 * tok.len() as f64).min(24.0);
                    let bonus = if has_alpha && has_digit {
                        9.0
                    } else if is_camel_or_pascal {
                        9.0
                    } else if is_acronym {
                        8.5
                    } else {
                        7.5
                    };
                    (len_term + bonus).min(34.0)
                };
                out.push(HomocodeEdge {
                    start_key: s,
                    end_key: e,
                    track: TrackId::LatinIdent,
                    surface: tok.clone(),
                    display_surface: tok,
                    base_score,
                    flags,
                    entity_class: EntityClass::Identifier,
                    bopomofo_key: None,
                });
            }
        }
    }
}

/// 數字與簡易算式軌道產生器 (`TrackId::Numeric`)。
pub struct NumericEmitter;

impl TrackEmitter for NumericEmitter {
    fn track_id(&self) -> TrackId {
        TrackId::Numeric
    }

    fn emit(&self, keys: &[KeyEventAtom], _ctx: &EmitterContext<'_>, out: &mut Vec<HomocodeEdge>) {
        let is_num_op = |c: char| matches!(c, '.' | '+' | '-' | '*' | '/' | '%' | ',');
        let mut i = 0;
        while i < keys.len() {
            if !keys[i].raw_char.is_ascii_digit() {
                i += 1;
                continue;
            }
            let s = i;
            while i < keys.len()
                && (keys[i].raw_char.is_ascii_digit()
                    || (is_num_op(keys[i].raw_char)
                        && (keys[i].raw_char == '%'
                            || (i + 1 < keys.len() && keys[i + 1].raw_char.is_ascii_digit()))))
            {
                i += 1;
            }
            let e = i;
            let tok: String = keys[s..e].iter().map(|k| k.raw_char).collect();
            let base_score = ((2.4 * tok.len() as f64).min(16.0) + 5.0).min(28.0);
            out.push(HomocodeEdge {
                start_key: s,
                end_key: e,
                track: TrackId::Numeric,
                surface: tok.clone(),
                display_surface: tok,
                base_score,
                flags: EdgeFlags::HAS_DIGIT,
                entity_class: EntityClass::Number,
                bopomofo_key: None,
            });
        }
    }
}

fn emit_structural_edges(keys: &[KeyEventAtom], primary: TrackId, out: &mut Vec<HomocodeEdge>) {
    for (i, k) in keys.iter().enumerate() {
        if k.raw_char.is_whitespace() {
            let s = k.raw_char.to_string();
            out.push(HomocodeEdge {
                start_key: i,
                end_key: i + 1,
                track: primary,
                surface: s.clone(),
                display_surface: s,
                base_score: 0.0,
                flags: EdgeFlags::CONTAINS_SPACE,
                entity_class: EntityClass::Space,
                bopomofo_key: None,
            });
        } else if k.raw_char.is_ascii_punctuation() {
            let s = k.raw_char.to_string();
            out.push(HomocodeEdge {
                start_key: i,
                end_key: i + 1,
                track: primary,
                surface: s.clone(),
                display_surface: s,
                base_score: 0.0,
                flags: EdgeFlags::EMPTY,
                entity_class: EntityClass::Punctuation,
                bopomofo_key: None,
            });
        }
    }
}

/// 建構多軌同碼詞網格圖 (`KeySpanLattice`)，嚴格保證 Zero-Intrusion 與有界 Beam 裁剪。
pub fn build_homocode_lattice(
    keys: &[KeyEventAtom],
    active_tracks: &[TrackConfigEntry],
    pinned_spans: &[KeySpanPin],
    manual_key_cuts: &[usize],
    ctx: &EmitterContext<'_>,
) -> KeySpanLattice {
    let n = keys.len();
    let mut raw_edges: Vec<HomocodeEdge> = Vec::new();
    let mut emitted_counts: HashMap<TrackId, usize> = HashMap::new();

    for entry in active_tracks {
        if entry.role == TrackRole::AuxiliaryOnly {
            continue;
        }
        let before = raw_edges.len();
        match entry.track {
            TrackId::ZhHsu => ZhHsuEmitter.emit(keys, ctx, &mut raw_edges),
            TrackId::ZhStandard => ZhStandardEmitter.emit(keys, ctx, &mut raw_edges),
            TrackId::En => WesternEnglishEmitter.emit(keys, ctx, &mut raw_edges),
            TrackId::LatinIdent => LatinIdentEmitter.emit(keys, ctx, &mut raw_edges),
            TrackId::Numeric => NumericEmitter.emit(keys, ctx, &mut raw_edges),
            _ => {}
        }
        let added = raw_edges.len() - before;
        *emitted_counts.entry(entry.track).or_insert(0) += added;
    }

    let primary = active_tracks
        .iter()
        .find(|t| t.role == TrackRole::Primary)
        .map(|t| t.track)
        .or_else(|| active_tracks.first().map(|t| t.track))
        .unwrap_or(TrackId::ZhHsu);

    emit_structural_edges(keys, primary, &mut raw_edges);

    let mut edges_by_start: Vec<Vec<HomocodeEdge>> = vec![Vec::new(); n];
    for edge in raw_edges {
        if edge.start_key >= n || edge.end_key > n || edge.start_key >= edge.end_key {
            continue;
        }
        if manual_key_cuts
            .iter()
            .any(|&cut| edge.start_key < cut && cut < edge.end_key)
        {
            continue;
        }
        // Pin conflict filter: drop edges that strictly overlap a pin with different surface/track
        let conflicts_pin = pinned_spans.iter().any(|pin| {
            let overlaps = edge.start_key < pin.end_key && pin.start_key < edge.end_key;
            if !overlaps {
                return false;
            }
            !(edge.start_key == pin.start_key
                && edge.end_key == pin.end_key
                && edge.track == pin.track
                && edge.surface == pin.surface)
        });
        if conflicts_pin {
            continue;
        }
        let mut e = edge;
        if pinned_spans.iter().any(|pin| {
            e.start_key == pin.start_key
                && e.end_key == pin.end_key
                && e.track == pin.track
                && e.surface == pin.surface
        }) {
            e.flags.insert(EdgeFlags::USER_PINNED);
        }
        edges_by_start[e.start_key].push(e);
    }

    // Ensure every pinned span exists even if emitter pruned or skipped it
    for pin in pinned_spans {
        if pin.start_key < n && pin.end_key <= n && pin.start_key < pin.end_key {
            let exists = edges_by_start[pin.start_key].iter().any(|e| {
                e.end_key == pin.end_key && e.track == pin.track && e.surface == pin.surface
            });
            if !exists {
                edges_by_start[pin.start_key].push(HomocodeEdge {
                    start_key: pin.start_key,
                    end_key: pin.end_key,
                    track: pin.track,
                    surface: pin.surface.clone(),
                    display_surface: pin.surface.clone(),
                    base_score: 20.0,
                    flags: EdgeFlags::USER_PINNED,
                    entity_class: if pin.track.is_cjk_zh() {
                        EntityClass::CjkWord
                    } else if pin.track == TrackId::Numeric {
                        EntityClass::Number
                    } else if pin.track == TrackId::LatinIdent {
                        EntityClass::Identifier
                    } else {
                        EntityClass::LatinWord
                    },
                    bopomofo_key: None,
                });
            }
        }
    }

    // Beam pruning: B_track <= 6 per (track, end_key), B_total <= 24 per start_key,
    // guaranteeing at least 1 best representative edge per active track present at start_key.
    for bucket in &mut edges_by_start {
        if bucket.is_empty() {
            continue;
        }
        bucket.sort_by(|a, b| {
            b.flags
                .contains(EdgeFlags::USER_PINNED)
                .cmp(&a.flags.contains(EdgeFlags::USER_PINNED))
                .then_with(|| {
                    b.base_score
                        .partial_cmp(&a.base_score)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
        });

        let mut per_track_span: HashMap<(TrackId, usize), usize> = HashMap::new();
        let mut kept: Vec<HomocodeEdge> = Vec::new();
        let mut seen_tracks: HashSet<TrackId> = HashSet::new();
        for edge in bucket.drain(..) {
            let key = (edge.track, edge.end_key);
            let cnt = per_track_span.entry(key).or_insert(0);
            if *cnt < BEAM_PER_TRACK_SPAN || edge.flags.contains(EdgeFlags::USER_PINNED) {
                *cnt += 1;
                kept.push(edge);
            }
        }

        if kept.len() > BEAM_TOTAL_PER_START {
            let mut final_kept: Vec<HomocodeEdge> = Vec::with_capacity(BEAM_TOTAL_PER_START);
            let mut deferred: Vec<HomocodeEdge> = Vec::new();
            // First guarantee pinned + 1 best representative per track
            for edge in kept {
                if edge.flags.contains(EdgeFlags::USER_PINNED) || !seen_tracks.contains(&edge.track) {
                    seen_tracks.insert(edge.track);
                    final_kept.push(edge);
                } else {
                    deferred.push(edge);
                }
            }
            for edge in deferred {
                if final_kept.len() >= BEAM_TOTAL_PER_START {
                    break;
                }
                final_kept.push(edge);
            }
            *bucket = final_kept;
        } else {
            *bucket = kept;
        }
    }

    KeySpanLattice {
        keys: keys.to_vec(),
        active_tracks: active_tracks.to_vec(),
        edges_by_start,
        pinned_spans: pinned_spans.to_vec(),
        manual_key_cuts: manual_key_cuts.to_vec(),
        edges_emitted_by_track: emitted_counts,
    }
}

fn transition_score(
    prev_class: Option<EntityClass>,
    prev_was_space: bool,
    cur: &HomocodeEdge,
    ctx: &EmitterContext<'_>,
) -> f64 {
    let mut delta: f64 = 0.0;
    let eff_prev = prev_class.or_else(|| {
        if ctx.prior_was_english {
            Some(EntityClass::LatinWord)
        } else if left_ctx_ends_with_cjk(ctx.left_ctx) {
            Some(EntityClass::CjkWord)
        } else {
            None
        }
    });

    match (eff_prev, cur.entity_class) {
        // Space between English words (`I am mad`) strongly favors English continuation
        (Some(EntityClass::LatinWord), EntityClass::LatinWord) if prev_was_space => delta += 8.0,
        (Some(EntityClass::LatinWord), EntityClass::LatinWord) => delta += 2.0,
        // SingleUpper label + explicit-tone Chinese predicate (`F沒`, `A沒`, `C沒`, `E沒`)
        (Some(EntityClass::SingleUpper), EntityClass::CjkWord) => {
            if cur.flags.contains(EdgeFlags::EXPLICIT_TERMINATOR) {
                delta += 3.5;
            }
        }
        // SingleUpper should NOT steal the first letter of a normal capitalized English word
        (Some(EntityClass::SingleUpper), EntityClass::LatinWord) => delta -= 5.0,
        // Chinese continuity (only for explicit-tone or real compound words, never implicit noise)
        (Some(EntityClass::CjkWord), EntityClass::CjkWord)
            if cur.flags.contains(EdgeFlags::EXPLICIT_TERMINATOR)
                || cur.flags.contains(EdgeFlags::IS_COMPOUND) =>
        {
            delta += 3.5;
        }
        // Chinese context followed by SingleUpper (`有` + `A沒`, `所以` + `F沒`)
        (Some(EntityClass::CjkWord), EntityClass::SingleUpper) => delta += 2.0,
        // Chinese context followed by bare lowercase short English word without shift
        (Some(EntityClass::CjkWord), EntityClass::LatinWord)
            if !prev_was_space
                && !cur.flags.contains(EdgeFlags::SHIFT_START)
                && !cur.flags.contains(EdgeFlags::ALL_CAPS)
                && cur.surface.len() <= 3 =>
        {
            delta -= 6.5;
        }
        // Chinese context followed by Shift-capitalized brand / acronym / ident / number
        (Some(EntityClass::CjkWord), EntityClass::Identifier)
        | (Some(EntityClass::CjkWord), EntityClass::Number) => delta += 0.5,
        // English context followed by Chinese explicit word gets switch penalty
        (Some(EntityClass::LatinWord), EntityClass::CjkWord) if prev_was_space => delta -= 6.0,
        (Some(EntityClass::LatinWord), EntityClass::CjkWord) => delta -= 3.5,
        // Ident followed by Chinese
        (Some(EntityClass::Identifier), EntityClass::CjkWord) if !prev_was_space => delta += 0.5,
        _ => {}
    }

    if cur.flags.contains(EdgeFlags::USER_PINNED) {
        delta += 30.0;
    }

    delta.clamp(-35.0, 35.0)
}

#[derive(Debug, Clone)]
struct DpState {
    score: f64,
    prev_pos: Option<usize>,
    prev_rank: usize,
    edge: Option<HomocodeEdge>,
    last_non_space_class: Option<EntityClass>,
    last_was_space: bool,
}

fn reconstruct_path(dp: &[Vec<DpState>], mut pos: usize, mut rank: usize) -> Vec<HomocodeEdge> {
    let mut path = Vec::new();
    while pos > 0 {
        let Some(state) = dp.get(pos).and_then(|v| v.get(rank)) else {
            break;
        };
        if let Some(ref edge) = state.edge {
            path.push(edge.clone());
        }
        let Some(prev_pos) = state.prev_pos else {
            break;
        };
        rank = state.prev_rank;
        pos = prev_pos;
    }
    path.reverse();
    path
}

/// 執行 2-Best Key-Span Viterbi 解碼。
pub fn solve_homocode_lattice(
    lattice: &KeySpanLattice,
    ctx: &EmitterContext<'_>,
) -> HomocodeDecodeResult {
    let n = lattice.keys.len();
    if n == 0 {
        return HomocodeDecodeResult {
            edges: Vec::new(),
            text: String::new(),
            total_score: 0.0,
            margin_vs_second: 0.0,
            second_best_text: None,
            top_candidates_at_end: Vec::new(),
        };
    }

    let mut dp: Vec<Vec<DpState>> = vec![Vec::new(); n + 1];
    dp[0].push(DpState {
        score: 0.0,
        prev_pos: None,
        prev_rank: 0,
        edge: None,
        last_non_space_class: None,
        last_was_space: false,
    });

    for pos in 0..n {
        if dp[pos].is_empty() {
            continue;
        }
        if dp[pos].len() > 2 {
            dp[pos].sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
            dp[pos].truncate(2);
        }
        let edges = &lattice.edges_by_start[pos];
        for rank in 0..dp[pos].len() {
            let st = dp[pos][rank].clone();
            for edge in edges {
                let trans = transition_score(
                    st.last_non_space_class,
                    st.last_was_space,
                    edge,
                    ctx,
                );
                let bias = lattice.track_prior_bias(edge.track);
                let new_score = st.score + edge.base_score + trans + bias;
                let (next_class, next_space) = if edge.entity_class == EntityClass::Space {
                    (st.last_non_space_class, true)
                } else {
                    (Some(edge.entity_class), false)
                };
                dp[edge.end_key].push(DpState {
                    score: new_score,
                    prev_pos: Some(pos),
                    prev_rank: rank,
                    edge: Some(edge.clone()),
                    last_non_space_class: next_class,
                    last_was_space: next_space,
                });
            }
        }
    }

    if dp[n].is_empty() {
        let fallback_text: String = lattice.keys.iter().map(|k| k.raw_char).collect();
        return HomocodeDecodeResult {
            edges: Vec::new(),
            text: fallback_text,
            total_score: 0.0,
            margin_vs_second: 0.0,
            second_best_text: None,
            top_candidates_at_end: Vec::new(),
        };
    }

    dp[n].sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
    dp[n].truncate(2);

    let best_edges = reconstruct_path(&dp, n, 0);
    let best_text: String = best_edges.iter().map(|e| e.display_surface.as_str()).collect();
    let best_score = dp[n][0].score;

    let (second_text, margin) = if dp[n].len() >= 2 {
        let sec_edges = reconstruct_path(&dp, n, 1);
        let stxt: String = sec_edges.iter().map(|e| e.display_surface.as_str()).collect();
        let diff = (best_score - dp[n][1].score).max(0.0);
        (Some(stxt), diff)
    } else {
        (None, f64::INFINITY)
    };

    let top_cands = collect_homocode_candidates_for_span(lattice, ctx, 0, n, 8);

    HomocodeDecodeResult {
        edges: best_edges,
        text: best_text,
        total_score: best_score,
        margin_vs_second: margin,
        second_best_text: second_text,
        top_candidates_at_end: top_cands,
    }
}

/// 彙整指定按鍵區間 `[span_start, span_end)` 之跨語言同碼候選項目（去重、標註非主軌徽章）。
pub fn collect_homocode_candidates_for_span(
    lattice: &KeySpanLattice,
    ctx: &EmitterContext<'_>,
    span_start: usize,
    span_end: usize,
    max_candidates: usize,
) -> Vec<HomocodeCandidateGroup> {
    let n = lattice.keys.len();
    if span_start >= span_end || span_end > n || max_candidates == 0 {
        return Vec::new();
    }
    let primary = lattice.primary_track();
    let mut best_by_surface: HashMap<String, HomocodeCandidateGroup> = HashMap::new();

    let insert_cand = |map: &mut HashMap<String, HomocodeCandidateGroup>,
                       surface: String,
                       track: TrackId,
                       span: (usize, usize),
                       score: f64,
                       entity_class: EntityClass| {
        if surface.is_empty() {
            return;
        }
        let badge = if primary == Some(track) {
            ""
        } else {
            track.short_badge()
        };
        match map.get_mut(&surface) {
            Some(existing) if existing.score >= score => {}
            _ => {
                map.insert(
                    surface.clone(),
                    HomocodeCandidateGroup {
                        surface,
                        track,
                        badge,
                        key_span: span,
                        score,
                        entity_class,
                    },
                );
            }
        }
    };

    // 1. 直接涵蓋 `[span_start, span_end)` 之單邊候選（含各啟用軌道）
    for edge in &lattice.edges_by_start[span_start] {
        if edge.end_key == span_end {
            let score = edge.base_score
                + transition_score(None, false, edge, ctx)
                + lattice.track_prior_bias(edge.track);
            insert_cand(
                &mut best_by_surface,
                edge.display_surface.clone(),
                edge.track,
                (edge.start_key, edge.end_key),
                score,
                edge.entity_class,
            );
        }
    }

    // 2. 若詢問整段 `[0, n)`，補充每一條啟用軌道的獨立最佳解碼（確保跨軌如 `F沒` / `沒` / `mad` 皆在 Top-5）
    if span_start == 0 && span_end == n {
        // 2a. 若有複合路徑（如 `SingleUpper` + `ZhHsu`），執行全網格解碼加入 Top-1
        if lattice.active_tracks.len() >= 2 {
            // Check per-track isolated paths
            for entry in &lattice.active_tracks {
                if entry.role == TrackRole::AuxiliaryOnly {
                    continue;
                }
                let mut sub_edges: Vec<Vec<HomocodeEdge>> = vec![Vec::new(); n];
                for pos in 0..n {
                    for e in &lattice.edges_by_start[pos] {
                        if e.track == entry.track
                            || e.entity_class == EntityClass::Space
                            || e.entity_class == EntityClass::Punctuation
                            || (entry.track.is_cjk_zh() && e.entity_class == EntityClass::SingleUpper)
                        {
                            sub_edges[pos].push(e.clone());
                        }
                    }
                }
                let sub_lattice = KeySpanLattice {
                    keys: lattice.keys.clone(),
                    active_tracks: lattice.active_tracks.clone(),
                    edges_by_start: sub_edges,
                    pinned_spans: lattice.pinned_spans.clone(),
                    manual_key_cuts: lattice.manual_key_cuts.clone(),
                    edges_emitted_by_track: HashMap::new(),
                };
                // Run simple 1-best DP avoiding recursion
                let mut best_dp: Vec<Option<(f64, usize, HomocodeEdge)>> = vec![None; n + 1];
                let mut best_sc: Vec<f64> = vec![f64::NEG_INFINITY; n + 1];
                best_sc[0] = 0.0;
                for pos in 0..n {
                    if best_sc[pos].is_infinite() {
                        continue;
                    }
                    let prev_edge_opt = best_dp[pos].as_ref().map(|(_, _, e)| e);
                    let prev_cls = prev_edge_opt.map(|e| e.entity_class);
                    let prev_sp = prev_edge_opt.map_or(false, |e| e.entity_class == EntityClass::Space);
                    for edge in &sub_lattice.edges_by_start[pos] {
                        let sc = best_sc[pos]
                            + edge.base_score
                            + transition_score(prev_cls, prev_sp, edge, ctx)
                            + lattice.track_prior_bias(edge.track);
                        if sc > best_sc[edge.end_key] {
                            best_sc[edge.end_key] = sc;
                            best_dp[edge.end_key] = Some((sc, pos, edge.clone()));
                        }
                    }
                }
                if !best_sc[n].is_infinite() {
                    let mut p = n;
                    let mut parts = Vec::new();
                    let mut cls = EntityClass::LatinWord;
                    while p > 0 {
                        let Some((_, prev, ref e)) = best_dp[p] else {
                            break;
                        };
                        cls = e.entity_class;
                        parts.push(e.display_surface.clone());
                        p = prev;
                    }
                    parts.reverse();
                    let joined = parts.concat();
                    insert_cand(
                        &mut best_by_surface,
                        joined,
                        entry.track,
                        (0, n),
                        best_sc[n],
                        cls,
                    );
                }
            }
        }

        // 2b. 若開啟了英文/識別字軌道，確保原始 ASCII 關鍵字或去除單大寫前綴後之音碼尾巴可於 Top-5 被點選（如 `Fmad` -> `mad`）
        let en_active = lattice
            .active_tracks
            .iter()
            .any(|t| t.role != TrackRole::AuxiliaryOnly && t.track == TrackId::En);
        if en_active && n >= 2 && n <= 24 {
            let raw_str: String = lattice.keys.iter().map(|k| k.raw_char).collect();
            if raw_str.bytes().all(|b| b.is_ascii_alphabetic()) {
                let tail = &raw_str[1..];
                if lattice.keys[0].shift
                    && tail.len() >= 2
                    && WesternEngine::is_single_upper_plus_explicit_hsu_tail(&raw_str)
                {
                    let tail_low = tail.to_ascii_lowercase();
                    let tail_score = ctx
                        .western
                        .lexicon
                        .get_weight(&tail_low)
                        .map(|w| (w as f64 / 20.0).clamp(1.0, 5.0) + 4.0)
                        .unwrap_or(2.0);
                    insert_cand(
                        &mut best_by_surface,
                        tail.to_string(),
                        TrackId::En,
                        (1, n),
                        tail_score,
                        EntityClass::LatinWord,
                    );
                }
                if !best_by_surface.contains_key(&raw_str) {
                    insert_cand(
                        &mut best_by_surface,
                        raw_str,
                        TrackId::En,
                        (0, n),
                        1.0,
                        EntityClass::LatinWord,
                    );
                }
            }
        }
    }

    let mut result: Vec<HomocodeCandidateGroup> = best_by_surface.into_values().collect();
    result.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
    result.truncate(max_candidates);
    result
}

/// Phase 2：判斷「單一大寫 + 明確聲調許氏雙拼」原碼是否符合歐文／專名人名音位結構。
/// 排除 `Fmad`、`Bmad`、`Jmad` 等非法首輔音簇，以及 `Feof`、`Beof` 等許氏 `ㄧㄡˇ` 尾碼碰撞形。
pub fn is_plausible_latin_name_for_homocode(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    if bytes.len() < 3 || bytes.len() > 16 || !raw.is_ascii() {
        return false;
    }
    if !bytes[0].is_ascii_uppercase() || !bytes[1..].iter().all(|b| b.is_ascii_lowercase()) {
        return false;
    }
    let has_vowel = bytes[1..]
        .iter()
        .any(|b| matches!(b, b'a' | b'e' | b'i' | b'o' | b'u' | b'y'));
    if !has_vowel {
        return false;
    }
    let lower = raw.to_ascii_lowercase();
    if lower.ends_with("eof") {
        return false;
    }
    let lb = lower.as_bytes();
    let is_vowel = |b: u8| matches!(b, b'a' | b'e' | b'i' | b'o' | b'u' | b'y');
    if !is_vowel(lb[0]) && !is_vowel(lb[1]) {
        const VALID_ONSETS: &[&str] = &[
            "bl", "br", "ch", "cl", "cr", "dr", "fl", "fr", "gh", "gl", "gr", "kh", "kl", "kn",
            "kr", "ph", "pl", "pr", "sc", "sh", "sk", "sl", "sm", "sn", "sp", "st", "sw", "th",
            "tr", "ts", "tw", "vl", "wh", "wr", "zh",
        ];
        if !VALID_ONSETS.contains(&&lower[..2]) {
            return false;
        }
    }
    true
}

/// Phase 2 拓撲結構 III：單一大寫切分同碼詞（如 `Amad` ⇄ `A沒`）之雙向語境仲裁。
/// 僅在命名／人物稱謂／強名詞後語境且尾音節未與右側組合成合法雙字詞時，將 `A沒` 還原為 `Amad`；
/// 在 `有A沒有B`、`朋友A沒來`、`有A沒？` 等動詞或並列結構下嚴格維持 `A沒`。
pub fn should_arbitrate_single_upper_split_to_latin(
    raw: &str,
    left_ctx: &str,
    tail_char: char,
    right_after_tail: &str,
    at_clause_boundary: bool,
    tail_fuses_with_next: bool,
) -> bool {
    if !is_plausible_latin_name_for_homocode(raw) || tail_fuses_with_next {
        return false;
    }
    let left_trim = left_ctx.trim_end();
    const NAMING_CUES: &[&str] = &[
        "人名", "性名", "文名", "市場名", "名字", "名叫", "名為", "小名", "本名", "藝名", "筆名",
        "原名", "化名", "乳名", "洋名", "叫做", "叫作", "稱為", "稱作", "綽號", "暱稱",
    ];
    const PERSON_ROLE_CUES: &[&str] = &[
        "男孩", "女孩", "男生", "女生", "青年", "少年", "男子", "女子", "先生", "小姐", "女士",
        "紳士", "朋友", "同學", "同事", "老師", "教授", "博士", "醫生", "醫師", "律師", "立委",
        "總統", "部長", "市長", "作家", "歌手", "演員", "導演", "選手", "主角", "角色", "男友",
        "女友", "男朋友", "女朋友", "太太", "妻子", "丈夫", "老公", "老婆", "兒子", "女兒",
        "哥哥", "弟弟", "姊姊", "姐姐", "妹妹", "室友", "鄰居", "夥伴", "搭檔",
    ];
    const STRONG_NOMINAL_RIGHT: &[&str] = &[
        "是個", "是一位", "是位", "也是個", "也是一位", "這個字裡", "這個字中", "這字裡", "這字中",
        "這個詞裡", "這個詞中",
    ];
    const NON_VERB_RIGHT: &[&str] = &[
        "和", "與", "跟", "及", "的", "是", "很", "也", "都", "還", "就", "一起", "這個", "這位",
        "那位", "本人", "自己",
    ];

    let left_naming = NAMING_CUES.iter().any(|&c| left_trim.ends_with(c));
    let left_person_role = PERSON_ROLE_CUES.iter().any(|&c| left_trim.ends_with(c));
    let right_strong_nominal = tail_char == '沒'
        && STRONG_NOMINAL_RIGHT
            .iter()
            .any(|&p| right_after_tail.starts_with(p));
    let right_non_verb_or_boundary = at_clause_boundary
        || NON_VERB_RIGHT
            .iter()
            .any(|&p| right_after_tail.starts_with(p));

    right_strong_nominal
        || (left_naming && (at_clause_boundary || !right_after_tail.is_empty()))
        || (left_person_role && right_non_verb_or_boundary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::RuhiEngine;
    use std::path::PathBuf;
    use std::time::Instant;

    fn load_test_engine() -> RuhiEngine {
        let mut engine = RuhiEngine::new();
        let en_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("ruhi_lexicon")
            .join("data")
            .join("lexicon_english.tsv");
        if en_path.exists() {
            let _ = engine.western.load_tsv(&en_path);
        }
        engine
    }

    #[test]
    fn test_homocode_zero_intrusion_and_hysteresis() {
        let engine = load_test_engine();
        let ctx = EmitterContext {
            lexicon: &engine.lexicon,
            western: &engine.western,
            left_ctx: Some("他"),
            prior_was_english: false,
        };
        let keys = KeyEventAtom::from_raw_str("mad");
        let zh_only = vec![TrackConfigEntry {
            track: TrackId::ZhHsu,
            role: TrackRole::Primary,
            prior_bias: 0.0,
        }];
        let lat = build_homocode_lattice(&keys, &zh_only, &[], &[], &ctx);
        assert_eq!(lat.emitted_count(TrackId::En), 0);
        assert_eq!(lat.emitted_count(TrackId::LatinIdent), 0);
        assert_eq!(lat.emitted_count(TrackId::Numeric), 0);
        assert!(lat.emitted_count(TrackId::ZhHsu) > 0);
        let res = solve_homocode_lattice(&lat, &ctx);
        assert_eq!(res.text, "沒");

        // Hysteresis check
        assert!(apply_display_hysteresis(
            "沒",
            TrackId::ZhHsu,
            "mad",
            TrackId::En,
            2.0,
            false
        ));
        assert!(!apply_display_hysteresis(
            "沒",
            TrackId::ZhHsu,
            "mad",
            TrackId::En,
            2.0,
            true
        ));
        assert!(!apply_display_hysteresis(
            "沒",
            TrackId::ZhHsu,
            "mad",
            TrackId::En,
            4.0,
            false
        ));
    }

    #[test]
    fn test_homocode_mixed_dev_benchmark_261220() {
        let engine = load_test_engine();
        let bench_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("ruhi_lexicon")
            .join("eval")
            .join("mixed_homocode_dev.tsv");
        let content = std::fs::read_to_string(&bench_path)
            .expect("mixed_homocode_dev.tsv must exist");

        let mut total = 0usize;
        let mut top1_hits = 0usize;
        let mut top5_hits = 0usize;
        let mut failures: Vec<String> = Vec::new();
        let mut latencies_us: Vec<u128> = Vec::new();

        for line in content.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let cols: Vec<&str> = line.split('\t').collect();
            assert!(cols.len() >= 7, "malformed TSV line: {line}");
            let id = cols[0];
            let category = cols[1];
            let track_spec = cols[2];
            let left_ctx_raw = cols[3];
            let raw_keys = cols[4];
            let expected_top1 = cols[5];
            let expected_top5 = cols[6];

            let active_tracks: Vec<TrackConfigEntry> = track_spec
                .split(',')
                .enumerate()
                .map(|(idx, s)| TrackConfigEntry {
                    track: TrackId::from_str_id(s)
                        .unwrap_or_else(|| panic!("unknown track {s} in {id}")),
                    role: if idx == 0 {
                        TrackRole::Primary
                    } else {
                        TrackRole::MixedSecondary
                    },
                    prior_bias: 0.0,
                })
                .collect();

            let active_ids: HashSet<TrackId> = active_tracks.iter().map(|t| t.track).collect();
            let left_ctx = (!left_ctx_raw.is_empty()).then_some(left_ctx_raw);
            let ctx = EmitterContext {
                lexicon: &engine.lexicon,
                western: &engine.western,
                left_ctx,
                prior_was_english: false,
            };
            let keys = KeyEventAtom::from_raw_str(raw_keys);

            let t0 = Instant::now();
            let lat = build_homocode_lattice(&keys, &active_tracks, &[], &[], &ctx);
            let res = solve_homocode_lattice(&lat, &ctx);
            latencies_us.push(t0.elapsed().as_micros());

            // Strict Zero-Intrusion assertion on unchecked tracks
            for tid in [
                TrackId::ZhHsu,
                TrackId::ZhStandard,
                TrackId::En,
                TrackId::LatinIdent,
                TrackId::Numeric,
            ] {
                if !active_ids.contains(&tid) {
                    assert_eq!(
                        lat.emitted_count(tid),
                        0,
                        "Zero-Intrusion violated on {id} ({category}): track {:?} emitted edges!",
                        tid
                    );
                }
            }

            total += 1;
            let got_top1 = res.text == expected_top1;
            if got_top1 {
                top1_hits += 1;
            }
            let in_top5 = (expected_top5 == expected_top1 && got_top1)
                || res
                    .top_candidates_at_end
                    .iter()
                    .take(5)
                    .any(|c| c.surface == expected_top5);
            if in_top5 {
                top5_hits += 1;
            }
            if !got_top1 || !in_top5 {
                let top5_list: Vec<&str> = res
                    .top_candidates_at_end
                    .iter()
                    .take(5)
                    .map(|c| c.surface.as_str())
                    .collect();
                failures.push(format!(
                    "{id} [{category}] keys={raw_keys:?} left={left_ctx_raw:?} expected={expected_top1:?} got={:?} top5={top5_list:?}",
                    res.text
                ));
            }
        }

        assert!(total >= 50, "expected >=50 benchmark cases, got {total}");
        let top1_pct = (top1_hits as f64 / total as f64) * 100.0;
        let top5_pct = (top5_hits as f64 / total as f64) * 100.0;

        latencies_us.sort_unstable();
        let p95_us = latencies_us[(latencies_us.len() * 95 / 100).min(latencies_us.len() - 1)];
        let p95_ms = p95_us as f64 / 1000.0;

        eprintln!(
            "[homocode_dev] total={total} top1={top1_hits}/{total} ({top1_pct:.2}%) top5={top5_hits}/{total} ({top5_pct:.2}%) p95={p95_ms:.3}ms"
        );
        if !failures.is_empty() {
            eprintln!("[homocode_dev] failures:\n{}", failures.join("\n"));
        }

        assert!(
            top1_pct >= 98.0,
            "Homocode dev Top-1 {top1_pct:.2}% < 98.0%:\n{}",
            failures.join("\n")
        );
        assert!(
            top5_pct >= 99.8,
            "Homocode dev Top-5 {top5_pct:.2}% < 99.8%:\n{}",
            failures.join("\n")
        );
        #[cfg(not(debug_assertions))]
        assert!(p95_ms < 3.0, "Homocode p95 latency {p95_ms:.3}ms >= 3.0ms");
    }

    #[test]
    fn test_contextual_single_upper_split_arbitration_261220() {
        // Phonotactic filter
        for ok in ["Amad", "Omar", "Ivan", "Brad", "Vlad"] {
            assert!(
                is_plausible_latin_name_for_homocode(ok),
                "expected plausible Latin name: {ok}"
            );
        }
        for bad in ["Fmad", "Bmad", "Cmad", "Dmad", "Jmad", "Kmad", "Tmad", "Feof", "Beof", "Ad"] {
            assert!(
                !is_plausible_latin_name_for_homocode(bad),
                "expected rejected token: {bad}"
            );
        }

        // Positive contextual arbitration cases
        assert!(should_arbitrate_single_upper_split_to_latin(
            "Amad",
            "一個歐洲菜市場男性名",
            '沒',
            "這",
            false,
            false
        ));
        assert!(should_arbitrate_single_upper_split_to_latin(
            "Amad",
            "",
            '沒',
            "這個字裡",
            false,
            false
        ));
        assert!(should_arbitrate_single_upper_split_to_latin(
            "Amad",
            "",
            '沒',
            "是個",
            false,
            false
        ));
        assert!(should_arbitrate_single_upper_split_to_latin(
            "Amad",
            "有個印度男孩名叫",
            '沒',
            "",
            true,
            false
        ));
        assert!(should_arbitrate_single_upper_split_to_latin(
            "Amad",
            "印度男孩",
            '沒',
            "",
            true,
            false
        ));
        assert!(should_arbitrate_single_upper_split_to_latin(
            "Amad",
            "印度籍男孩",
            '沒',
            "和",
            false,
            false
        ));
        assert!(should_arbitrate_single_upper_split_to_latin(
            "Amad",
            "我跟新認識的歐洲青年",
            '沒',
            "一起",
            false,
            false
        ));

        // Negative veto cases
        assert!(!should_arbitrate_single_upper_split_to_latin(
            "Amad", "有", '沒', "有", false, true
        ));
        assert!(!should_arbitrate_single_upper_split_to_latin(
            "Amad", "印度男孩", '沒', "有", false, true
        ));
        assert!(!should_arbitrate_single_upper_split_to_latin(
            "Amad", "我的朋友", '沒', "來", false, false
        ));
        assert!(!should_arbitrate_single_upper_split_to_latin(
            "Amad", "有", '沒', "", true, false
        ));
        assert!(!should_arbitrate_single_upper_split_to_latin(
            "Fmad",
            "一個歐洲菜市場男性名",
            '沒',
            "這",
            false,
            false
        ));
        assert!(!should_arbitrate_single_upper_split_to_latin(
            "Feof",
            "一個歐洲菜市場男性名",
            '有',
            "這個字裡",
            false,
            false
        ));
    }
}
