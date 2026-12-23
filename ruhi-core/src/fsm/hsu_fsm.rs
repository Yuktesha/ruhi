/// RuhI (如喜) Input Method Framework - Rust Core
/// src/fsm/hsu_fsm.rs - 許氏鍵盤雙拼精密有限狀態機

use super::hsu_table::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HsuSyllable {
    pub initial: String,
    pub medial: String,
    pub final_part: String,
    pub tone: char,
}

impl HsuSyllable {
    pub fn new(initial: &str, medial: &str, final_part: &str, tone: char) -> Self {
        Self {
            initial: initial.to_string(),
            medial: medial.to_string(),
            final_part: final_part.to_string(),
            tone,
        }
    }

    pub fn bopomofo_display(&self) -> String {
        let tone_mark = get_tone_mark(self.tone);
        if self.tone == '5' {
            format!("˙{}{}{}", self.initial, self.medial, self.final_part)
        } else {
            format!("{}{}{}{}", self.initial, self.medial, self.final_part, tone_mark)
        }
    }

    pub fn is_empty(&self) -> bool {
        self.initial.is_empty() && self.medial.is_empty() && self.final_part.is_empty()
    }

    /// 判斷是否為未帶介音、韻母且一聲之純聲母音節（供標準大千／頭碼輸入模式判定）
    pub fn is_pure_initial(&self) -> bool {
        !self.initial.is_empty() && self.medial.is_empty() && self.final_part.is_empty() && self.tone == '1'
    }

    /// 判斷是否為單一注音符號一聲頭碼部件（純聲母、純介音或純韻母），供標準大千／倚天頭碼串接判定
    pub fn is_single_headcode_symbol(&self) -> bool {
        let parts = usize::from(!self.initial.is_empty())
            + usize::from(!self.medial.is_empty())
            + usize::from(!self.final_part.is_empty());
        parts == 1 && self.tone == '1'
    }

    /// 檢驗該音節是否為符合現代漢語規範之合法基礎音節（嚴格抵禦如「ㄊㄛ」、「ㄅㄡ」等非漢語音節劫掠）
    pub fn is_mandarin_valid(&self) -> bool {
        let base = format!("{}{}{}", self.initial, self.medial, self.final_part);
        if base.is_empty() {
            return false;
        }
        crate::fsm::mandarin_syllables::is_valid_mandarin_syllable(&base)
    }

    /// 從標準注音顯示字串（如「ㄕㄨ」、「ㄖㄨˋ」、「ㄌㄧㄝˋ」、「˙ㄉㄜ」）還原解析出 HsuSyllable
    pub fn from_bopomofo_display(bpm: &str) -> Option<Self> {
        let trimmed = bpm.trim();
        if trimmed.is_empty() {
            return None;
        }

        let mut tone = '1';
        let mut text = trimmed;

        if text.starts_with('˙') {
            tone = '5';
            text = &text['˙'.len_utf8()..];
        } else if text.ends_with('˙') {
            tone = '5';
            text = &text[..text.len() - '˙'.len_utf8()];
        } else if text.ends_with('ˊ') {
            tone = '2';
            text = &text[..text.len() - 'ˊ'.len_utf8()];
        } else if text.ends_with('ˇ') {
            tone = '3';
            text = &text[..text.len() - 'ˇ'.len_utf8()];
        } else if text.ends_with('ˋ') {
            tone = '4';
            text = &text[..text.len() - 'ˋ'.len_utf8()];
        }

        let chars: Vec<char> = text.chars().collect();
        if chars.is_empty() {
            return None;
        }

        let is_initial = |c: char| matches!(c, 'ㄅ'..='ㄙ');
        let is_medial = |c: char| matches!(c, 'ㄧ' | 'ㄨ' | 'ㄩ');

        let mut init = String::new();
        let mut med = String::new();
        let mut fin = String::new();

        let mut idx = 0;
        if idx < chars.len() && is_initial(chars[idx]) {
            init.push(chars[idx]);
            idx += 1;
        }
        if idx < chars.len() && is_medial(chars[idx]) {
            if idx + 1 < chars.len() {
                med.push(chars[idx]);
                idx += 1;
            } else if init.is_empty() {
                med.push(chars[idx]);
                idx += 1;
            } else {
                // 具有聲母且後面無其他韻母，若為 ㄧ/ㄨ/ㄩ，許氏視為介母
                med.push(chars[idx]);
                idx += 1;
            }
        }
        while idx < chars.len() {
            fin.push(chars[idx]);
            idx += 1;
        }

        Some(Self {
            initial: init,
            medial: med,
            final_part: fin,
            tone,
        })
    }
}

#[derive(Debug, Clone, Default)]
pub struct HsuFSM {
    pub raw_keys: Vec<char>,
    pub syllables: Vec<HsuSyllable>,
    pub cur_initial: String,
    pub cur_medial: String,
    pub cur_final: String,
    pub cur_tone: char,
    pub is_standard_layout: bool,
}

impl HsuFSM {
    pub fn new() -> Self {
        Self {
            cur_tone: '1',
            ..Default::default()
        }
    }

    pub fn reset(&mut self) {
        self.raw_keys.clear();
        self.syllables.clear();
        self.cur_initial.clear();
        self.cur_medial.clear();
        self.cur_final.clear();
        self.cur_tone = '1';
        self.is_standard_layout = false;
    }

    pub fn has_pending(&self) -> bool {
        !self.cur_initial.is_empty() || !self.cur_medial.is_empty() || !self.cur_final.is_empty() || self.cur_tone != '1'
    }

    pub fn is_empty(&self) -> bool {
        self.syllables.is_empty() && !self.has_pending()
    }

    /// 檢驗已提交音節序列中是否存在任何非漢語音節
    pub fn has_invalid_syllable(&self) -> bool {
        self.syllables.iter().any(|s| !s.is_mandarin_valid())
    }

    fn get_normalized_pending_base(&self) -> String {
        let mut init = self.cur_initial.clone();
        let med = &self.cur_medial;
        let fin = &self.cur_final;

        if !self.is_standard_layout && (med == "ㄧ" || med == "ㄩ") {
            if init == "ㄓ" || init == "ㄍ" {
                init = "ㄐ".to_string();
            } else if init == "ㄔ" {
                init = "ㄑ".to_string();
            } else if init == "ㄕ" {
                init = "ㄒ".to_string();
            }
        }
        format!("{}{}{}", init, med, fin)
    }

    /// 檢驗當前未決組字結構是否已構成非法漢語音位搭配（如 ㄊ+ㄛ、ㄅ+ㄡ、ㄖ+ㄩ 等）
    pub fn has_invalid_pending(&self) -> bool {
        if !self.has_pending() {
            return false;
        }
        if !self.cur_final.is_empty() {
            let base = self.get_normalized_pending_base();
            !crate::fsm::mandarin_syllables::is_valid_mandarin_syllable(&base)
        } else if !self.cur_initial.is_empty() && !self.cur_medial.is_empty() {
            let base = self.get_normalized_pending_base();
            !crate::fsm::mandarin_syllables::is_valid_mandarin_prefix(&base)
        } else {
            false
        }
    }

    /// 無狀態重播 `raw_keys` 推算目前未決（pending）音節之原始按鍵序列，維持 `HsuFSM` 結構體二進位佈局不變。
    pub fn pending_raw_keys(&self, layout: &str, allow_single_sym_headcode_chain: bool) -> String {
        if !self.has_pending() || self.raw_keys.is_empty() {
            return String::new();
        }
        let mut probe = HsuFSM::new();
        let mut pending: Vec<char> = Vec::new();
        for &ch in &self.raw_keys {
            let prev_syls = probe.syllables.len();
            let prev_raw_len = probe.raw_keys.len();
            let k_low = ch.to_ascii_lowercase();
            let prev_was_r_rollback = !matches!(layout, "standard" | "daikien" | "et26" | "eten26")
                && probe.cur_final == "ㄚ"
                && probe.raw_keys.last() == Some(&'r')
                && probe.cur_medial == "ㄨ"
                && (k_low == 'x' || k_low == 'e');
            let ok = probe.parse_key_with_layout_options(ch, layout, allow_single_sym_headcode_chain);
            if !ok || probe.raw_keys.len() == prev_raw_len {
                continue;
            }
            if !probe.has_pending() {
                pending.clear();
            } else if probe.syllables.len() > prev_syls {
                pending.clear();
                if prev_was_r_rollback {
                    pending.push('r');
                    pending.push(k_low);
                } else {
                    pending.push(k_low);
                }
            } else {
                pending.push(k_low);
            }
        }
        pending.into_iter().collect()
    }

    pub(crate) fn is_standalone_syllabic_initial(init: &str) -> bool {
        matches!(init, "ㄓ" | "ㄔ" | "ㄕ" | "ㄖ" | "ㄗ" | "ㄘ" | "ㄙ")
    }

    pub(crate) fn find_init(k: char) -> Option<&'static str> {
        INIT_KEYS.iter().find(|&&(c, _)| c == k).map(|&(_, v)| v)
    }

    pub(crate) fn find_med(k: char) -> Option<&'static str> {
        MED_KEYS.iter().find(|&&(c, _)| c == k).map(|&(_, v)| v)
    }

    pub(crate) fn find_final(k: char) -> Option<&'static str> {
        FINAL_KEYS.iter().find(|&&(c, _)| c == k).map(|&(_, v)| v)
    }

    pub(crate) fn find_tone(k: char) -> Option<char> {
        TONE_KEYS.iter().find(|&&(c, _)| c == k).map(|&(_, t)| t)
    }

    pub fn parse_key_with_layout(&mut self, key: char, layout: &str) -> bool {
        self.parse_key_with_layout_options(key, layout, false)
    }

    pub fn parse_key_with_layout_options(
        &mut self,
        key: char,
        layout: &str,
        allow_single_sym_headcode_chain: bool,
    ) -> bool {
        self.is_standard_layout = matches!(layout, "standard" | "daikien");
        match layout {
            "standard" | "daikien" => self.parse_standard_key_with_options(key, allow_single_sym_headcode_chain),
            "et26" | "eten26" => self.parse_et26_key_with_options(key, allow_single_sym_headcode_chain),
            _ => self.parse_hsu_key(key),
        }
    }

    pub fn parse_standard_key(&mut self, key: char) -> bool {
        self.parse_standard_key_with_options(key, false)
    }

    fn is_non_letter_daikien_key(k: char) -> bool {
        matches!(k, '1' | '2' | '5' | '8' | '9' | '0' | '-' | ';' | ',' | '.' | '/')
    }

    fn has_non_letter_daikien_pending(&self) -> bool {
        matches!(self.cur_initial.as_str(), "ㄅ" | "ㄉ" | "ㄓ")
            || matches!(
                self.cur_final.as_str(),
                "ㄚ" | "ㄞ" | "ㄢ" | "ㄦ" | "ㄤ" | "ㄝ" | "ㄡ" | "ㄥ"
            )
    }

    fn trailing_untoned_daikien_count(&self) -> usize {
        self.raw_keys
            .iter()
            .rev()
            .take_while(|&&ch| !matches!(ch, ' ' | '6' | '3' | '4' | '7'))
            .count()
    }

    fn is_valid_daikien_combo(init: &str, med: &str, fin: &str) -> bool {
        let base = format!("{}{}{}", init, med, fin);
        !base.is_empty() && crate::fsm::mandarin_syllables::is_valid_mandarin_syllable(&base)
    }

    fn try_drop_stale_untoned_initial(&mut self) {
        if self.trailing_untoned_daikien_count() >= 2
            && self
                .syllables
                .last()
                .is_some_and(|s| {
                    s.is_pure_initial() && !Self::is_standalone_syllabic_initial(&s.initial)
                })
        {
            self.syllables.pop();
        }
    }

    fn try_merge_out_of_order_daikien_on_tone(
        &mut self,
        allow_single_sym_headcode_chain: bool,
    ) -> bool {
        if !allow_single_sym_headcode_chain && !self.has_non_letter_daikien_pending() {
            return false;
        }
        let untoned = self.trailing_untoned_daikien_count();
        let pending_sym_count = usize::from(!self.cur_initial.is_empty())
            + usize::from(!self.cur_medial.is_empty())
            + usize::from(!self.cur_final.is_empty());
        if untoned < 2 || pending_sym_count == 0 || pending_sym_count > 2 {
            return false;
        }
        let max_absorb = (3 - pending_sym_count).min(2).min(self.syllables.len());
        let is_non_letter_sym = |s: &HsuSyllable| {
            matches!(s.initial.as_str(), "ㄅ" | "ㄉ" | "ㄓ")
                || matches!(
                    s.final_part.as_str(),
                    "ㄚ" | "ㄞ" | "ㄢ" | "ㄦ" | "ㄤ" | "ㄝ" | "ㄡ" | "ㄥ"
                )
        };
        for absorb in (1..=max_absorb).rev() {
            if absorb + pending_sym_count > untoned {
                continue;
            }
            let start = self.syllables.len() - absorb;
            let slice = &self.syllables[start..];
            if !slice.iter().all(|s| s.is_single_headcode_symbol()) {
                continue;
            }
            let mut m_init = self.cur_initial.clone();
            let mut m_med = self.cur_medial.clone();
            let mut m_fin = self.cur_final.clone();
            let mut has_non_letter = self.has_non_letter_daikien_pending();
            let mut disjoint = true;
            for s in slice {
                if !s.initial.is_empty() {
                    if !m_init.is_empty() {
                        disjoint = false;
                        break;
                    }
                    m_init = s.initial.clone();
                } else if !s.medial.is_empty() {
                    if !m_med.is_empty() {
                        disjoint = false;
                        break;
                    }
                    m_med = s.medial.clone();
                } else if !s.final_part.is_empty() {
                    if !m_fin.is_empty() {
                        disjoint = false;
                        break;
                    }
                    m_fin = s.final_part.clone();
                }
                if is_non_letter_sym(s) {
                    has_non_letter = true;
                }
            }
            if !disjoint {
                continue;
            }
            if !allow_single_sym_headcode_chain && !has_non_letter {
                continue;
            }
            if Self::is_valid_daikien_combo(&m_init, &m_med, &m_fin) {
                self.syllables.truncate(start);
                self.cur_initial = m_init;
                self.cur_medial = m_med;
                self.cur_final = m_fin;
                return true;
            }
        }
        false
    }

    pub fn parse_standard_key_with_options(
        &mut self,
        key: char,
        allow_single_sym_headcode_chain: bool,
    ) -> bool {
        self.is_standard_layout = true;
        let k = key.to_ascii_lowercase();
        let tone = match k {
            ' ' => Some('1'),
            '6' => Some('2'),
            '3' => Some('3'),
            '4' => Some('4'),
            '7' => Some('5'),
            _ => None,
        };
        if let Some(t) = tone {
            if self.has_pending() {
                let _ = self.try_merge_out_of_order_daikien_on_tone(allow_single_sym_headcode_chain);
                self.commit_current(t);
                self.raw_keys.push(k);
                return true;
            }
            return false;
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
        let is_single_pending_sym = self.cur_tone == '1'
            && (usize::from(!self.cur_initial.is_empty())
                + usize::from(!self.cur_medial.is_empty())
                + usize::from(!self.cur_final.is_empty()))
                == 1;
        let allow_flex = allow_single_sym_headcode_chain
            || Self::is_non_letter_daikien_key(k)
            || self.has_non_letter_daikien_pending();
        if let Some(iv) = init {
            if !self.cur_medial.is_empty() || !self.cur_final.is_empty() {
                if allow_single_sym_headcode_chain && is_single_pending_sym {
                    self.commit_current('1');
                } else if allow_flex {
                    if (self.cur_initial.is_empty() || self.cur_initial != iv)
                        && Self::is_valid_daikien_combo(iv, &self.cur_medial, &self.cur_final)
                    {
                        self.cur_initial = iv.to_string();
                        self.raw_keys.push(k);
                        return true;
                    }
                    return false;
                } else {
                    return false;
                }
            } else if !self.cur_initial.is_empty() {
                self.commit_current('1');
            }
            self.cur_initial = iv.to_string();
            self.raw_keys.push(k);
            return true;
        }
        if let Some(mv) = med {
            if !self.cur_medial.is_empty() || !self.cur_final.is_empty() {
                if allow_single_sym_headcode_chain && is_single_pending_sym {
                    self.commit_current('1');
                } else if allow_flex {
                    if (self.cur_medial.is_empty() || self.cur_medial != mv)
                        && Self::is_valid_daikien_combo(&self.cur_initial, mv, &self.cur_final)
                    {
                        self.cur_medial = mv.to_string();
                        self.raw_keys.push(k);
                        return true;
                    }
                    return false;
                } else {
                    return false;
                }
            }
            if !self.cur_initial.is_empty() && self.cur_medial.is_empty() && self.cur_final.is_empty()
            {
                self.try_drop_stale_untoned_initial();
            }
            self.cur_medial = mv.to_string();
            self.raw_keys.push(k);
            return true;
        }
        if let Some(fv) = fin {
            if !self.cur_final.is_empty()
                || (fv == "ㄦ" && (!self.cur_initial.is_empty() || !self.cur_medial.is_empty()))
            {
                if allow_single_sym_headcode_chain && is_single_pending_sym {
                    self.commit_current('1');
                } else if allow_flex
                    && fv != "ㄦ"
                    && !self.cur_final.is_empty()
                    && self.cur_final != fv
                    && Self::is_valid_daikien_combo(&self.cur_initial, &self.cur_medial, fv)
                {
                    self.cur_final = fv.to_string();
                    self.raw_keys.push(k);
                    return true;
                } else {
                    return false;
                }
            }
            if !self.cur_initial.is_empty() && self.cur_medial.is_empty() && self.cur_final.is_empty()
            {
                self.try_drop_stale_untoned_initial();
            }
            self.cur_final = fv.to_string();
            self.raw_keys.push(k);
            return true;
        }
        false
    }

    fn find_et26_init(k: char) -> Option<&'static str> {
        match k {
            'b' => Some("ㄅ"), 'p' => Some("ㄆ"), 'm' => Some("ㄇ"), 'f' => Some("ㄈ"),
            'd' => Some("ㄉ"), 't' => Some("ㄊ"), 'n' => Some("ㄋ"), 'l' => Some("ㄌ"),
            'v' => Some("ㄍ"), 'k' => Some("ㄎ"), 'h' => Some("ㄏ"),
            'g' => Some("ㄐ"), 'c' => Some("ㄑ"), 'x' => Some("ㄒ"),
            'j' => Some("ㄓ"), 'q' => Some("ㄔ"), 'w' => Some("ㄕ"), 'r' => Some("ㄖ"),
            'z' => Some("ㄗ"), 'a' => Some("ㄘ"), 's' => Some("ㄙ"),
            _ => None,
        }
    }

    pub fn parse_et26_key(&mut self, key: char) -> bool {
        self.parse_et26_key_with_options(key, false)
    }

    pub fn parse_et26_key_with_options(
        &mut self,
        key: char,
        allow_single_sym_headcode_chain: bool,
    ) -> bool {
        let k = key.to_ascii_lowercase();
        if self.has_pending() {
            let tone = match k {
                ' ' => Some('1'),
                'f' if !self.cur_final.is_empty() || !self.cur_medial.is_empty() => Some('2'),
                'd' if !self.cur_final.is_empty() || !self.cur_medial.is_empty() => Some('3'),
                'j' if !self.cur_final.is_empty() || !self.cur_medial.is_empty() => Some('4'),
                'k' if !self.cur_final.is_empty() || !self.cur_medial.is_empty() => Some('5'),
                _ => None,
            };
            if let Some(t) = tone {
                self.commit_current(t);
                self.raw_keys.push(k);
                return true;
            }
        }
        if !self.has_pending() {
            if let Some(iv) = Self::find_et26_init(k) {
                self.cur_initial = iv.to_string();
                self.raw_keys.push(k);
                return true;
            }
        }
        let med = match k {
            'e' => Some("ㄧ"), 'u' => Some("ㄨ"), 'i' if self.cur_medial.is_empty() => Some("ㄩ"),
            _ => None,
        };
        if let Some(mv) = med {
            if self.cur_final.is_empty() {
                self.cur_medial = mv.to_string();
                self.raw_keys.push(k);
                return true;
            }
        }
        let fin = match k {
            'a' => Some("ㄚ"), 'o' => Some("ㄛ"), 'r' => Some("ㄜ"), 'w' => Some("ㄝ"),
            'i' => Some("ㄞ"), 'q' => Some("ㄟ"), 'z' => Some("ㄠ"), 'x' => Some("ㄡ"),
            'm' => Some("ㄢ"), 'n' => Some("ㄣ"), 't' => Some("ㄤ"), 'l' => Some("ㄥ"),
            'h' => Some("ㄦ"),
            _ => None,
        };
        if let Some(fv) = fin {
            self.cur_final = fv.to_string();
            self.raw_keys.push(k);
            return true;
        }
        if allow_single_sym_headcode_chain && self.has_pending() {
            if let Some(iv) = Self::find_et26_init(k) {
                self.commit_current('1');
                self.cur_initial = iv.to_string();
                self.raw_keys.push(k);
                return true;
            }
            let med_after_pending = match k {
                'e' => Some("ㄧ"),
                'u' => Some("ㄨ"),
                'i' => Some("ㄩ"),
                _ => None,
            };
            if let Some(mv) = med_after_pending {
                self.commit_current('1');
                self.cur_medial = mv.to_string();
                self.raw_keys.push(k);
                return true;
            }
        }
        false
    }

    pub fn parse_hsu_key(&mut self, key: char) -> bool {
        let k = key.to_ascii_lowercase();

        // 1. 聲調結算 (當已具備聲母/介音/韻母任一項時)
        if self.has_pending() {
            if k == ' ' {
                self.commit_current('1');
                self.raw_keys.push(k);
                return true;
            }

            if let Some(t) = Self::find_tone(k) {
                if !self.cur_final.is_empty()
                    || ((!self.cur_medial.is_empty() || !self.cur_initial.is_empty())
                        && matches!(k, 'd' | 'f' | 'a' | 's' | 'j')
                        && Self::find_final(k).is_none())
                {
                    self.commit_current(t);
                    self.raw_keys.push(k);
                    return true;
                }
            }
        }

        if k == ' ' {
            return false;
        }

        // 2. 狀態 A：空音節開始
        if !self.has_pending() {
            // 支援經典「前綴輕聲」：若以 '.' 或 '7' 開頭，預置當前音節聲調為輕聲 (tone 5)
            if k == '.' || k == '7' {
                self.cur_tone = '5';
                self.raw_keys.push(k);
                return true;
            }
            if let Some(init) = Self::find_init(k) {
                self.cur_initial = init.to_string();
                self.raw_keys.push(k);
                return true;
            }
            if let Some(med) = Self::find_med(k) {
                self.cur_medial = med.to_string();
                self.raw_keys.push(k);
                return true;
            }
            if let Some(fin) = Self::find_final(k) {
                self.cur_final = fin.to_string();
                self.raw_keys.push(k);
                return true;
            }
            return false;
        }

        // 3. 狀態 B：已有聲母，尚未有介音與韻母
        if !self.cur_initial.is_empty() && self.cur_medial.is_empty() && self.cur_final.is_empty() {
            if let Some(med) = Self::find_med(k) {
                self.cur_medial = med.to_string();
                self.raw_keys.push(k);
                return true;
            }
            if let Some(fin) = Self::find_final(k) {
                let candidate_base = format!("{}{}", self.cur_initial, fin);
                if Self::is_standalone_syllabic_initial(&self.cur_initial)
                    && !crate::fsm::mandarin_syllables::is_valid_mandarin_syllable(&candidate_base)
                {
                    if let Some(next_init) = Self::find_init(k) {
                        self.commit_current('1');
                        self.cur_initial = next_init.to_string();
                        self.raw_keys.push(k);
                        return true;
                    }
                }
                self.cur_final = fin.to_string();
                self.raw_keys.push(k);
                return true;
            }
            if let Some(t) = Self::find_tone(k) {
                self.commit_current(t);
                self.raw_keys.push(k);
                return true;
            }
            if let Some(init) = Self::find_init(k) {
                self.commit_current('1');
                self.cur_initial = init.to_string();
                self.raw_keys.push(k);
                return true;
            }
        }

        // 4. 狀態 C：已有介音，尚未有韻母
        if !self.cur_medial.is_empty() && self.cur_final.is_empty() {
            if let Some(fin) = Self::find_final(k) {
                self.cur_final = fin.to_string();
                self.raw_keys.push(k);
                return true;
            }
            if let Some(t) = Self::find_tone(k) {
                self.commit_current(t);
                self.raw_keys.push(k);
                return true;
            }
            if let Some(init) = Self::find_init(k) {
                self.commit_current('1');
                self.cur_initial = init.to_string();
                self.raw_keys.push(k);
                return true;
            }
            if let Some(med) = Self::find_med(k) {
                if self.cur_medial == med {
                    // 連按相同介音鍵（如 u+u 或退格後重按 u），冪等維持當前介音並吸收按鍵，嚴防 u/x 洩漏至目標視窗
                    return true;
                }
                self.commit_current('1');
                self.cur_medial = med.to_string();
                self.raw_keys.push(k);
                return true;
            }
        }

        // 5. 狀態 D：已有韻母
        if !self.cur_final.is_empty() {
            if let Some(t) = Self::find_tone(k) {
                self.commit_current(t);
                self.raw_keys.push(k);
                return true;
            }

            // 特殊雙義鍵位回退修復：
            // 當前韻母若是由兼任聲母「ㄖ」之 'r' 鍵填入的「ㄚ」，且介音為「ㄨ」
            // 接續鍵入的鍵位若為介音「ㄨ」(x) 或「ㄧ」(e)，則 'r' 必為後字聲母「ㄖ」（如 cx + rxj ➔ ㄕㄨ ㄖㄨˋ 輸入，嚴防誤成 刷物）
            if self.cur_final == "ㄚ" && self.raw_keys.last() == Some(&'r') && self.cur_medial == "ㄨ" && (k == 'x' || k == 'e') {
                self.cur_final.clear();
                self.commit_current('1'); // 結算前字「ㄕㄨ」
                self.cur_initial = "ㄖ".to_string(); // 'r' 歸位為後字聲母「ㄖ」
                if k == 'x' {
                    self.cur_medial = "ㄨ".to_string();
                } else {
                    self.cur_medial = "ㄧ".to_string();
                }
                self.raw_keys.push(k);
                return true;
            }

            self.commit_current('1');
            if let Some(init) = Self::find_init(k) {
                self.cur_initial = init.to_string();
            } else if let Some(med) = Self::find_med(k) {
                self.cur_medial = med.to_string();
            } else if let Some(fin) = Self::find_final(k) {
                self.cur_final = fin.to_string();
            }
            self.raw_keys.push(k);
            return true;
        }

        false
    }

    pub(crate) fn normalize_syllable(mut init: String, med: String, mut fin: String, tone: char) -> HsuSyllable {
        // 1. 輕聲特殊簡拼補全：ds -> ㄉㄜ˙, ms -> ㄇㄜ˙, ls -> ㄌㄜ˙, ns -> ㄋㄜ˙, js -> ㄓㄜ˙, bs -> ㄅㄚ˙
        if tone == '5' && med.is_empty() && fin.is_empty() {
            match init.as_str() {
                "ㄉ" => fin = "ㄜ".to_string(),
                "ㄇ" => fin = "ㄜ".to_string(),
                "ㄌ" => fin = "ㄜ".to_string(),
                "ㄋ" => fin = "ㄜ".to_string(),
                "ㄓ" => fin = "ㄜ".to_string(),
                "ㄅ" => fin = "ㄚ".to_string(),
                _ => {}
            }
        } else if med.is_empty() && fin.is_empty() {
            // 2. 非輕聲且無介音/韻母時，處理非獨立聲母的自轉韻母（許氏雙用鍵位）：
            // ㄌ -> ㄦ (ld->ㄦˊ, lf->ㄦˇ, lj->ㄦˋ, l ->ㄦ)
            // ㄍ -> ㄜ (gd->ㄜˊ, gf->ㄜˇ, gj->ㄜˋ, g ->ㄜ)
            // ㄏ -> ㄛ (hd->ㄛˊ, hf->ㄛˇ, hj->ㄛˋ, h ->ㄛ)
            // ㄇ -> ㄢ (md->ㄢˊ, mf->ㄢˇ, mj->ㄢˋ, m ->ㄢ)
            // ㄋ -> ㄣ (nd->ㄣˊ, nf->ㄣˇ, nj->ㄣˋ, n ->ㄣ)
            match init.as_str() {
                "ㄌ" => { init.clear(); fin = "ㄦ".to_string(); }
                "ㄍ" => { init.clear(); fin = "ㄜ".to_string(); }
                "ㄏ" => { init.clear(); fin = "ㄛ".to_string(); }
                "ㄇ" => { init.clear(); fin = "ㄢ".to_string(); }
                "ㄋ" => { init.clear(); fin = "ㄣ".to_string(); }
                "ㄎ" => { init.clear(); fin = "ㄤ".to_string(); }
                _ => {}
            }
        }

        // 3. 許氏自動轉換：ㄓ/ㄔ/ㄕ/ㄍ 遇 ㄧ/ㄩ 轉 ㄐ/ㄑ/ㄒ/ㄐ
        if med == "ㄧ" || med == "ㄩ" {
            if init == "ㄓ" || init == "ㄍ" {
                init = "ㄐ".to_string();
            } else if init == "ㄔ" {
                init = "ㄑ".to_string();
            } else if init == "ㄕ" {
                init = "ㄒ".to_string();
            }
        }

        HsuSyllable::new(&init, &med, &fin, tone)
    }

    pub fn commit_current(&mut self, tone: char) {
        let final_tone = if self.cur_tone != '1' { self.cur_tone } else { tone };
        let syl = if self.is_standard_layout {
            HsuSyllable::new(
                &self.cur_initial,
                &self.cur_medial,
                &self.cur_final,
                final_tone,
            )
        } else {
            Self::normalize_syllable(
                self.cur_initial.clone(),
                self.cur_medial.clone(),
                self.cur_final.clone(),
                final_tone,
            )
        };
        self.syllables.push(syl);
        self.cur_initial.clear();
        self.cur_medial.clear();
        self.cur_final.clear();
        self.cur_tone = '1';
    }

    /// 回傳當前未結算（pending）注音之正規化顯示字串：
    /// 許氏／自動模式下，聲母 `ㄓ/ㄍ/ㄔ/ㄕ` 遇介音 `ㄧ/ㄩ` 即時顯示為顎音 `ㄐ/ㄑ/ㄒ`（如 `j+e+w` 顯示 `ㄐㄧㄠ`，絕不顯示非法 `ㄓㄧㄠ`）。
    pub fn get_pending_display(&self) -> String {
        if !self.has_pending() {
            return String::new();
        }
        let base = self.get_normalized_pending_base();
        if self.cur_tone == '5' {
            format!("˙{}", base)
        } else {
            base
        }
    }

    pub fn get_display_preedit(&self) -> String {
        let mut parts: Vec<String> = self.syllables.iter().map(|s| s.bopomofo_display()).collect();
        let pending = self.get_pending_display();
        if !pending.is_empty() {
            parts.push(pending);
        }
        parts.join(" ")
    }

    pub fn get_all_syllables(&self) -> Vec<HsuSyllable> {
        let mut res = self.syllables.clone();
        if self.has_pending() {
            let syl = if self.is_standard_layout {
                HsuSyllable::new(
                    &self.cur_initial,
                    &self.cur_medial,
                    &self.cur_final,
                    self.cur_tone,
                )
            } else {
                Self::normalize_syllable(
                    self.cur_initial.clone(),
                    self.cur_medial.clone(),
                    self.cur_final.clone(),
                    self.cur_tone,
                )
            };
            res.push(syl);
        }
        res
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn type_str(fsm: &mut HsuFSM, s: &str) {
        for ch in s.chars() {
            fsm.parse_hsu_key(ch);
        }
    }

    #[test]
    fn test_wo_lai_shi_shi_kan() {
        let mut fsm = HsuFSM::new();
        type_str(&mut fsm, "xhflidcjcjkmj");
        let syls = fsm.get_all_syllables();
        let display: Vec<String> = syls.iter().map(|s| s.bopomofo_display()).collect();
        assert_eq!(display, vec!["ㄨㄛˇ", "ㄌㄞˊ", "ㄕˋ", "ㄕˋ", "ㄎㄢˋ"]);
    }

    #[test]
    fn test_standalone_initials_and_finals() {
        // c j -> ㄕˋ
        let mut fsm = HsuFSM::new();
        type_str(&mut fsm, "cj");
        assert_eq!(fsm.get_all_syllables()[0].bopomofo_display(), "ㄕˋ");

        // v j -> ㄔˋ
        let mut fsm = HsuFSM::new();
        type_str(&mut fsm, "vj");
        assert_eq!(fsm.get_all_syllables()[0].bopomofo_display(), "ㄔˋ");

        // j j -> ㄓˋ
        let mut fsm = HsuFSM::new();
        type_str(&mut fsm, "jj");
        assert_eq!(fsm.get_all_syllables()[0].bopomofo_display(), "ㄓˋ");

        // m j -> ㄢˋ
        let mut fsm = HsuFSM::new();
        type_str(&mut fsm, "mj");
        assert_eq!(fsm.get_all_syllables()[0].bopomofo_display(), "ㄢˋ");

        // n j -> ㄣˋ
        let mut fsm = HsuFSM::new();
        type_str(&mut fsm, "nj");
        assert_eq!(fsm.get_all_syllables()[0].bopomofo_display(), "ㄣˋ");

        // l d -> ㄦˊ
        let mut fsm = HsuFSM::new();
        type_str(&mut fsm, "ld");
        assert_eq!(fsm.get_all_syllables()[0].bopomofo_display(), "ㄦˊ");

        // l s -> ㄌㄜ˙
        let mut fsm = HsuFSM::new();
        type_str(&mut fsm, "ls");
        assert_eq!(fsm.get_all_syllables()[0].bopomofo_display(), "˙ㄌㄜ");

        // g j -> ㄜˋ
        let mut fsm = HsuFSM::new();
        type_str(&mut fsm, "gj");
        assert_eq!(fsm.get_all_syllables()[0].bopomofo_display(), "ㄜˋ");

        // c e r j -> ㄒㄧㄚˋ (ㄕ meeting ㄧ becomes ㄒ)
        let mut fsm = HsuFSM::new();
        type_str(&mut fsm, "cerj");
        assert_eq!(fsm.get_all_syllables()[0].bopomofo_display(), "ㄒㄧㄚˋ");
    }

    fn type_standard(fsm: &mut HsuFSM, s: &str, allow_hc_chain: bool) -> Vec<bool> {
        s.chars()
            .map(|ch| fsm.parse_standard_key_with_options(ch, allow_hc_chain))
            .collect()
    }

    fn std_display(fsm: &HsuFSM) -> Vec<String> {
        fsm.get_all_syllables()
            .iter()
            .map(|s| s.bopomofo_display())
            .collect()
    }

    #[test]
    fn test_daikien_out_of_order_and_overwrite_in_pure_mode() {
        for (seq, expected) in [
            ("w0u ", vec!["ㄊㄧㄢ"]),
            ("u0w ", vec!["ㄊㄧㄢ"]),
            ("0uw ", vec!["ㄊㄧㄢ"]),
            ("us3", vec!["ㄋㄧˇ"]),
            ("9s3", vec!["ㄋㄞˇ"]),
            ("0u ", vec!["ㄧㄢ"]),
            ("0 u ", vec!["ㄢ", "ㄧ"]),
            ("ru0f ", vec!["ㄑㄧㄢ"]),
            ("wj0u ", vec!["ㄊㄧㄢ"]),
            ("sul06", vec!["ㄋㄧㄢˊ"]),
            ("1q8 ", vec!["ㄆㄚ"]),
            ("sru0 ", vec!["ㄐㄧㄢ"]),
        ] {
            let mut fsm = HsuFSM::new();
            let results = type_standard(&mut fsm, seq, true);
            assert!(
                results.iter().all(|&ok| ok),
                "seq={seq:?} expected all keys accepted, got {results:?}"
            );
            assert_eq!(
                std_display(&fsm),
                expected.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
                "seq={seq:?} failed"
            );
        }
    }

    #[test]
    fn test_daikien_mixed_english_safety_no_letter_overwrite() {
        // When allow_single_sym_headcode_chain == false (mixed-English / auto mode),
        // pure ASCII letter sequences must NOT trigger Daikien overwrite or out-of-order merge.
        for (seq, must_reject_last) in [
            ("cla", true),
            ("clo", true),
            ("hell", true),
            ("ma", false), // valid ㄇ+... wait: m=ㄩ, a=ㄇ -> out-of-order pure ASCII must reject 'a'!
        ] {
            let _ = must_reject_last;
            let mut fsm = HsuFSM::new();
            let results = type_standard(&mut fsm, seq, false);
            assert!(
                results.iter().any(|&ok| !ok),
                "mixed-English seq={seq:?} must reject non-Daikien sequence, got {results:?} ({:?})",
                std_display(&fsm)
            );
        }
    }
}

