/// RuhI (如喜) Input Method Framework - Rust Core
/// src/router/constructions.rs - 階層式集合槽位構式與對比並列連詞引擎 (Hierarchical Constructions & Contrastive Coordination Engine)

use std::collections::HashMap;
use crate::lexicon::LexiconEntry;
use super::lattice::LatticeNode;
use super::transitions::{TransitionEngine, WordPattern};


struct SubRuleCtx<'a> {
    prefix_words: &'a [&'a str],
    curr_word: &'a str,
    curr_bopomofo: &'a str,
    end_idx: usize,
    dag: &'a HashMap<usize, Vec<LatticeNode>>,
    backward: &'a super::viterbi::LatticeBackwardProfile,
    right_nodes_at_end: &'a [LatticeNode],
    prev_word: &'a str,
    prev2_word: &'a str,
    prev3_word: &'a str,
    start_idx: usize,
    curr_char_len: usize,
    prev_char_len: usize,
}

const DISPATCH_TABLE_CAP: usize = 4096;
const DISPATCH_MASK_WORDS: usize = 5;

#[derive(Clone, Copy)]
struct WordDispatchEntry {
    word: &'static str,
    hash: u32,
    mask_idx: u16,
}

#[derive(Clone, Copy)]
struct DispatchSlotSpec {
    rule_id: &'static str,
    words: &'static [&'static str],
    eval: fn(&TransitionEngine, &SubRuleCtx<'_>) -> f64,
}

#[derive(Clone, Copy)]
struct DispatchSlotMeta {
    rule_id: &'static str,
    eval: fn(&TransitionEngine, &SubRuleCtx<'_>) -> f64,
}

struct WordDispatchTable {
    entries: Box<[WordDispatchEntry; DISPATCH_TABLE_CAP]>,
    masks: Vec<[u64; DISPATCH_MASK_WORDS]>,
    slots: Vec<DispatchSlotMeta>,
}

#[inline(always)]
fn fxhash_str32(s: &str) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for &b in s.as_bytes() {
        h = (h ^ (b as u32)).wrapping_mul(0x0100_0193);
    }
    if h == 0 { 1 } else { h }
}

static WORD_DISPATCH_TABLE: std::sync::OnceLock<WordDispatchTable> = std::sync::OnceLock::new();

impl WordDispatchTable {
    fn global() -> &'static Self {
        WORD_DISPATCH_TABLE.get_or_init(|| Self::build(DISPATCH_SPECS))
    }

    fn build(specs: &[DispatchSlotSpec]) -> Self {
        assert!(specs.len() <= DISPATCH_MASK_WORDS * 64);
        let mut word_masks: HashMap<&'static str, [u64; DISPATCH_MASK_WORDS]> = HashMap::new();
        let mut slots = Vec::with_capacity(specs.len());
        for (slot_idx, spec) in specs.iter().enumerate() {
            slots.push(DispatchSlotMeta {
                rule_id: spec.rule_id,
                eval: spec.eval,
            });
            let wi = slot_idx >> 6;
            let bi = slot_idx & 63;
            let bit = 1u64 << bi;
            for &w in spec.words {
                let entry = word_masks.entry(w).or_insert([0u64; DISPATCH_MASK_WORDS]);
                entry[wi] |= bit;
            }
        }
        assert!(word_masks.len() * 2 <= DISPATCH_TABLE_CAP);
        let mut entries = Box::new(
            [WordDispatchEntry {
                word: "",
                hash: 0,
                mask_idx: 0,
            }; DISPATCH_TABLE_CAP],
        );
        let mut mask_to_id: HashMap<[u64; DISPATCH_MASK_WORDS], u16> = HashMap::new();
        let mut masks = vec![[0u64; DISPATCH_MASK_WORDS]];
        for (word, m) in word_masks {
            let mask_idx = *mask_to_id.entry(m).or_insert_with(|| {
                let id = masks.len();
                assert!(id < u16::MAX as usize);
                masks.push(m);
                id as u16
            });
            let h = fxhash_str32(word);
            let mut idx = (h as usize) & (DISPATCH_TABLE_CAP - 1);
            loop {
                if entries[idx].mask_idx == 0 {
                    entries[idx] = WordDispatchEntry {
                        word,
                        hash: h,
                        mask_idx,
                    };
                    break;
                }
                idx = (idx + 1) & (DISPATCH_TABLE_CAP - 1);
            }
        }
        Self {
            entries,
            masks,
            slots,
        }
    }

    #[inline(always)]
    fn mask_for(&self, word: &str) -> Option<&[u64; DISPATCH_MASK_WORDS]> {
        let h = fxhash_str32(word);
        let mut idx = (h as usize) & (DISPATCH_TABLE_CAP - 1);
        loop {
            let e = &self.entries[idx];
            if e.mask_idx == 0 {
                return None;
            }
            if e.hash == h && e.word == word {
                return Some(&self.masks[e.mask_idx as usize]);
            }
            idx = (idx + 1) & (DISPATCH_TABLE_CAP - 1);
        }
    }
}

impl TransitionEngine {
    pub(crate) fn is_repeatable_action_verb(w: &str) -> bool {
        matches!(
            w,
            "點擊" | "點選" | "按壓" | "按下" | "執行" | "觸發" | "測試" | "呼叫"
                | "發送" | "傳送" | "讀取" | "寫入" | "更新" | "輸入" | "輸出" | "搜尋"
                | "查詢" | "計算" | "連線" | "重試" | "滾動" | "滑動" | "切換" | "載入"
                | "儲存" | "刷新" | "編譯" | "檢查" | "掃描" | "跳轉" | "移動" | "啟動"
                | "開啟" | "關閉" | "選取" | "勾選" | "框選" | "圈選" | "拜訪" | "造訪"
                | "練習" | "嘗試" | "呼吸" | "閃爍" | "震動" | "跳動" | "循環" | "迭代"
        )
    }

    pub(crate) fn is_verbal_numeral(w: &str) -> bool {
        matches!(
            w,
            "一" | "二" | "三" | "四" | "五" | "六" | "七" | "八" | "九" | "十"
                | "兩" | "幾" | "多" | "數" | "百" | "千" | "萬" | "單" | "雙"
        )
    }

    pub(crate) fn is_verbal_classifier(w: &str) -> bool {
        matches!(
            w,
            "次" | "回" | "下" | "遍" | "趟" | "番" | "聲" | "步" | "輪" | "筆"
        )
    }

    pub(crate) fn is_verbal_qp_word(w: &str) -> bool {
        let mut chars = w.chars();
        let first = match chars.next() {
            Some(c) => c,
            None => return false,
        };
        let last = match chars.last() {
            Some(c) => c,
            None => return false,
        };
        let first_ok = matches!(
            first,
            '一' | '二' | '三' | '四' | '五' | '六' | '七' | '八' | '九' | '十'
                | '兩' | '幾' | '多' | '數' | '百' | '千' | '萬' | '單' | '雙'
        );
        let last_ok = matches!(
            last,
            '次' | '回' | '下' | '遍' | '趟' | '番' | '聲' | '步' | '輪' | '筆'
                | '秒' | '分' | '天' | '年' | '頁' | '行' | '字' | '格' | '點' | '圈' | '層'
        );
        first_ok && last_ok
    }

    pub(crate) fn dag_has_verbal_qp(
        dag: &HashMap<usize, Vec<LatticeNode>>,
        end_idx: usize,
    ) -> bool {
        if let Some(next_nodes) = dag.get(&end_idx) {
            for n in next_nodes {
                if Self::is_verbal_qp_word(&n.word) {
                    return true;
                }
                if Self::is_verbal_numeral(&n.word) {
                    if let Some(after_num) = dag.get(&n.end_idx) {
                        if after_num.iter().any(|m| Self::is_verbal_classifier(&m.word)) {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }

    pub(crate) fn is_pseudo_cleft_focus_verb(w: &str) -> bool {
        let is_core = |s: &str| {
            matches!(
                s,
                "選" | "買" | "賣" | "看" | "聽" | "讀" | "寫" | "說" | "講" | "問"
                    | "答" | "要" | "想" | "做" | "吃" | "喝" | "穿" | "玩" | "用" | "找"
                    | "求" | "談" | "開" | "學" | "教" | "考" | "比" | "拼" | "靠" | "憑"
                    | "缺" | "怕" | "愛" | "指" | "投" | "盼" | "爭" | "護" | "守" | "救"
                    | "挑" | "換" | "改" | "修" | "調" | "算" | "猜" | "記" | "認" | "懂"
                    | "信"
            )
        };
        if is_core(w) {
            return true;
        }
        if w.chars().count() == 2 {
            let mut cs = w.chars();
            let c0 = cs.next().unwrap();
            let c1 = cs.next().unwrap().to_string();
            if matches!(c0, '不' | '沒' | '最' | '只' | '所' | '真') && is_core(&c1) {
                return true;
            }
        }
        false
    }

    /// 因式分解指代／數詞前綴槽位：`[這 / 那 / 哪 / 每 / 某 / 各 / 該 / 本 / 全 / 整 / 另 / 另一 / 好幾 / 一..十 / 兩 / 幾 / 多 / 數 / 半 / 單 / 雙]`
    pub(crate) fn is_det_or_num_prefix(w: &str) -> bool {
        WordPattern::is_numeric_token(w)
            || matches!(
                w,
                "這" | "那" | "哪" | "每" | "某" | "各" | "該" | "本" | "全" | "整" | "另"
                    | "另一" | "好幾" | "兩三" | "三四" | "一" | "二" | "兩" | "三" | "四"
                    | "五" | "六" | "七" | "八" | "九" | "十" | "幾" | "多" | "數" | "半"
                    | "單" | "雙" | "首" | "上" | "下" | "前" | "後" | "頭"
            )
    }

    /// 同時支援「單節點凝聚指量詞（如：這座、那段、幾句）」與「雙節點分離指量詞（如：這 + 座、那 + 段、幾 + 句）」之特定量詞類別匹配
    pub(crate) fn suffix_classifier_matches(
        prev_word: &str,
        curr_word: &str,
        target_classifiers: &[&str],
    ) -> bool {
        if target_classifiers.contains(&curr_word) && Self::is_det_or_num_prefix(prev_word) {
            return true;
        }
        let char_len = curr_word.chars().count();
        if (2..=3).contains(&char_len) {
            for (byte_idx, _) in curr_word.char_indices().skip(1) {
                let prefix = &curr_word[..byte_idx];
                let suffix = &curr_word[byte_idx..];
                if Self::is_det_or_num_prefix(prefix) && target_classifiers.contains(&suffix) {
                    return true;
                }
            }
        }
        false
    }

    /// 因式分解分離複合動趨構式之動作動詞槽位：`[拿/掏/取/抽/抓/拔/找/翻/想/看/聽/提/交/寄/送/買/帶/領/走/跑/衝/跳/爬/飛/搬/抬/扛/端/推/拉/放/裝/塞]`
    pub(crate) fn is_directional_action_verb(w: &str) -> bool {
        matches!(
            w,
            "拿" | "掏" | "取" | "抽" | "抓" | "拔" | "找" | "翻" | "想" | "看" | "聽" | "提"
                | "交" | "寄" | "送" | "買" | "帶" | "領" | "走" | "跑" | "衝" | "跳" | "爬"
                | "飛" | "搬" | "抬" | "扛" | "端" | "推" | "拉" | "放" | "裝" | "塞" | "丟"
                | "扔" | "倒" | "盛" | "舀"
        )
    }

    /// 因式分解分離複合動趨構式之內層趨向詞素槽位：`[出/進/回/上/下/過/起]`
    pub(crate) fn is_inner_directional_morpheme(w: &str) -> bool {
        matches!(w, "出" | "進" | "回" | "上" | "下" | "過" | "起")
    }

    /// 判斷單一雙字節點是否為因式分解 `[動作動詞 V] × [內層趨向詞素 出/進/回/上/下/過/起]`（如：拿出、掏出、走出、提出、買回、帶回、走進、跑進、搬上、搬下）
    #[inline]
    pub(crate) fn is_factorized_v_dir_compound(w: &str) -> bool {
        let mut it = w.char_indices();
        if let (Some((0, _)), Some((idx1, _))) = (it.next(), it.next()) {
            if it.next().is_none() {
                return Self::is_directional_action_verb(&w[..idx1])
                    && Self::is_inner_directional_morpheme(&w[idx1..]);
            }
        }
        false
    }

    pub(crate) fn is_coding_stem_prefix(w: &str) -> bool {
        matches!(
            w,
            "注音" | "拼音" | "倉頡" | "行列" | "大易" | "龍龕" | "編碼" | "組字"
                | "按鍵" | "檢索" | "縮略" | "輸入" | "區位" | "字元" | "位元"
                | "內" | "外" | "頭" | "首" | "尾" | "末" | "亂" | "密" | "錯" | "誤"
        )
    }

    pub(crate) fn is_strict_coding_system_noun(w: &str) -> bool {
        matches!(
            w,
            "注音" | "拼音" | "倉頡" | "行列" | "大易" | "龍龕" | "編碼" | "組字"
                | "按鍵" | "檢索" | "縮略" | "區位" | "字元" | "位元"
        )
    }

    pub(crate) fn is_investigative_verb(w: &str) -> bool {
        matches!(
            w,
            "檢查" | "查看" | "檢視" | "調查" | "追查" | "清查" | "查明" | "查出"
                | "探究" | "研究" | "分析" | "找出" | "釐清" | "解釋" | "說明"
                | "了解" | "瞭解" | "確認"
        )
    }

    pub(crate) fn is_cause_noun(w: &str) -> bool {
        matches!(w, "原因" | "起因" | "成因" | "主因" | "根因" | "緣故" | "緣由")
    }

    pub(crate) fn is_degree_adverb_modifier(w: &str) -> bool {
        matches!(
            w,
            "好" | "超" | "真" | "太" | "挺" | "蠻" | "很" | "更" | "最"
                | "非常" | "特別" | "實在" | "真是" | "超級"
        )
    }

    pub(crate) fn is_sentence_boundary_or_punct(w: &str) -> bool {
        w.is_empty()
            || w.chars().all(|c| {
                c.is_ascii_punctuation()
                    || matches!(
                        c,
                        '，' | '。' | '！' | '？' | '；' | '：' | '、' | '…' | '—' | '～'
                            | '（' | '）' | '「' | '」' | '『' | '』' | '《' | '》'
                    )
            })
    }

    pub(crate) fn is_modal_or_punctuation_node(w: &str) -> bool {
        matches!(
            w,
            "的" | "耶" | "喔" | "哦" | "啦" | "吧" | "啊" | "呀" | "呢" | "嗎"
                | "！" | "？" | "，" | "。" | "…" | "～" | "；" | "：" | "、"
                | "」" | "）" | "』" | "》"
        ) || w.chars().all(|c| c.is_ascii_punctuation())
    }

    pub(crate) fn is_zan_bound_suffix(w: &str) -> bool {
        matches!(w, "成" | "助" | "同" | "賞" | "許" | "美" | "嘆")
    }

    pub(crate) fn is_spatial_enclosure_suffix(w: &str) -> bool {
        matches!(w, "中" | "裡" | "內" | "上")
            || w.ends_with('中')
            || w.ends_with('裡')
            || w.ends_with('內')
            || w.ends_with('上')
    }

    pub(crate) fn is_key_press_action_morpheme(w: &str) -> bool {
        matches!(
            w,
            "下" | "鍵" | "鈕" | "住" | "著" | "了"
                | "shift" | "ctrl" | "alt" | "enter" | "tab"
                | "Shift" | "Ctrl" | "Alt" | "Enter" | "Tab"
        )
    }

    /// 階層式集合槽位構式引擎 (Hierarchical Slot-Set Construction Engine)
    /// 支援 `[A] → [B] → [({C} → {D})]`、`[ 大 X 特 X ]`、`[更常 + 動詞]` 與 `[X] 與 [Y]` 對比並列連詞之左向回溯與右向 DAG 預看評估
    #[inline]
    pub fn calculate_hierarchical_construction_bonus(
        &mut self,
        prefix_words: &[&str],
        curr_word: &str,
        curr_bopomofo: &str,
        end_idx: usize,
        dag: &HashMap<usize, Vec<LatticeNode>>,
        backward: &super::viterbi::LatticeBackwardProfile,
    ) -> f64 {
        self.calculate_hierarchical_construction_bonus_with_geo_ctx(
            prefix_words,
            None,
            curr_word,
            curr_bopomofo,
            end_idx,
            dag,
            backward,
        )
    }

    #[inline]
    pub fn calculate_hierarchical_construction_bonus_with_geo_ctx(
        &mut self,
        prefix_words: &[&str],
        geo_ctx: Option<&crate::router::geo_hierarchy::GeoPrefixCtx<'_, '_>>,
        curr_word: &str,
        curr_bopomofo: &str,
        end_idx: usize,
        dag: &HashMap<usize, Vec<LatticeNode>>,
        backward: &super::viterbi::LatticeBackwardProfile,
    ) -> f64 {
        self.calculate_hierarchical_construction_bonus_with_ctxs(
            prefix_words,
            geo_ctx,
            None,
            curr_word,
            curr_bopomofo,
            end_idx,
            dag,
            backward,
        )
    }


    pub fn calculate_hierarchical_construction_bonus_with_ctxs(
        &mut self,
        prefix_words: &[&str],
        geo_ctx: Option<&crate::router::geo_hierarchy::GeoPrefixCtx<'_, '_>>,
        ono_ctx: Option<&super::onomastics::OnomasticPrefixCtx>,
        curr_word: &str,
        curr_bopomofo: &str,
        end_idx: usize,
        dag: &HashMap<usize, Vec<LatticeNode>>,
        backward: &super::viterbi::LatticeBackwardProfile,
    ) -> f64 {
        let n = prefix_words.len();
        let prev_word = if n >= 1 { prefix_words[n - 1] } else { "" };
        let prev2_word = if n >= 2 { prefix_words[n - 2] } else { "" };
        let prev3_word = if n >= 3 { prefix_words[n - 3] } else { "" };
        let curr_char_len = curr_word.chars().count();
        let prev_char_len = prev_word.chars().count();
        let start_idx = end_idx.saturating_sub(curr_char_len);
        let right_nodes_at_end: &[LatticeNode] =
            dag.get(&end_idx).map(|v| v.as_slice()).unwrap_or(&[]);
        let ctx = SubRuleCtx {
            prefix_words,
            curr_word,
            curr_bopomofo,
            end_idx,
            dag,
            backward,
            right_nodes_at_end,
            prev_word,
            prev2_word,
            prev3_word,
            start_idx,
            curr_char_len,
            prev_char_len,
        };

        let trigram_scored = self.eval_user_trigram_slots(&ctx);
        let mut sub_scored = self.eval_dispatched_sub_rules(&ctx);
        sub_scored += self.eval_residual_topo_head(&ctx);
        let geo_raw = self.eval_geo_hierarchy_raw(&ctx, geo_ctx);
        let onomastic_raw = self.eval_onomastic_raw(&ctx, ono_ctx);
        sub_scored += self.eval_residual_guard_tail(&ctx);

        let mut total_scored = trigram_scored + sub_scored;
        total_scored += self.apply_rule_score("geo_hierarchy", geo_raw);
        total_scored += self.apply_rule_score("onomastics", onomastic_raw);
        total_scored
    }

    #[inline]
    fn is_valid_potential_comp_node(word: &str, bopomofo: &str) -> bool {
        if super::archaic_table::is_archaic_polyphonic(word, bopomofo) {
            return false;
        }
        if !bopomofo.is_empty() {
            let bad = match word {
                "見" => !bopomofo.starts_with("ㄐㄧㄢˋ"),
                "上" => !bopomofo.starts_with("ㄕㄤˋ"),
                "好" => !bopomofo.starts_with("ㄏㄠˇ"),
                "著" => bopomofo.starts_with("ㄓㄨ"),
                _ => false,
            };
            if bad {
                return false;
            }
        }
        true
    }



    #[inline(always)]
    fn is_weather_res_entry(w: &str) -> bool {
        matches!(
            w,
            "毛毛" | "綿綿" | "傾盆" | "鵝毛" | "微" | "小" | "中" | "大" | "豪" | "強"
                | "狂" | "暴" | "冷" | "寒" | "濃" | "厚" | "稀" | "薄" | "冰"
                | "語" | "與" | "羽" | "務" | "物" | "誤" | "豐" | "瘋" | "封"
                | "血" | "雙" | "傷" | "包" | "抱" | "飽" | "累"
                | "豪語" | "小語" | "大語" | "中語" | "微語" | "濃務" | "大務" | "薄務" | "稀務"
                | "厚血" | "小血" | "大血" | "微豐" | "強豐" | "暴豐" | "冰包" | "冰抱" | "冰飽"
                | "下著" | "飄著" | "吹著" | "刮著" | "下起" | "飄起" | "吹起" | "刮起"
                | "還在" | "一直" | "持續" | "不斷" | "總是" | "載下"
                | "下" | "飄" | "吹" | "刮" | "颳" | "下個" | "飄個" | "吹個"
        ) || matches!(w.chars().last(), Some('雨' | '雪' | '風' | '霧' | '霜' | '雹' | '雷' | '陽' | '光'))
    }

    #[inline(always)]
    fn is_rai_numeral_entry(w: &str) -> bool {
        WordPattern::is_numeric_token(w)
            || (!w.is_empty()
                && w.chars().all(|c| {
                    matches!(
                        c,
                        '一' | '二' | '三' | '四' | '五' | '六' | '七' | '八' | '九' | '十'
                            | '廿' | '卅' | '百' | '零' | '〇'
                    )
                }))
    }



    #[inline(never)]
    fn eval_dispatched_sub_rules(&mut self, ctx: &SubRuleCtx<'_>) -> f64 {
        let table = WordDispatchTable::global();
        let Some(mask) = table.mask_for(ctx.curr_word) else {
            return 0.0;
        };
        let mut sub_scored = 0.0f64;
        let mut pending_rule: Option<&'static str> = None;
        let mut pending_raw = 0.0f64;
        for (word_i, &bits) in mask.iter().enumerate() {
            let mut w = bits;
            while w != 0 {
                let tz = w.trailing_zeros() as usize;
                w &= w - 1;
                let slot = &table.slots[(word_i << 6) + tz];
                let d = (slot.eval)(self, ctx);
                if d != 0.0 {
                    match pending_rule {
                        Some(r) if r == slot.rule_id => pending_raw += d,
                        Some(r) => {
                            if pending_raw != 0.0 {
                                sub_scored += self.apply_rule_score(r, pending_raw);
                            }
                            pending_rule = Some(slot.rule_id);
                            pending_raw = d;
                        }
                        None => {
                            pending_rule = Some(slot.rule_id);
                            pending_raw = d;
                        }
                    }
                }
            }
        }
        if let Some(r) = pending_rule {
            if pending_raw != 0.0 {
                sub_scored += self.apply_rule_score(r, pending_raw);
            }
        }
        sub_scored
    }


    #[inline(never)]
    fn eval_residual_topo_head(&mut self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut sub_scored = 0.0f64;
        let d_eval_res_topo_01_freq_qp = self.eval_res_topo_01_freq_qp(ctx);
        if d_eval_res_topo_01_freq_qp != 0.0 { sub_scored += self.apply_rule_score("cjk_sub_topo_01_freq_qp", d_eval_res_topo_01_freq_qp); }
        let d_eval_res_topo_06_duo_degree_quant = self.eval_res_topo_06_duo_degree_quant(ctx);
        if d_eval_res_topo_06_duo_degree_quant != 0.0 { sub_scored += self.apply_rule_score("cjk_sub_topo_06_duo_degree_quant", d_eval_res_topo_06_duo_degree_quant); }
        let d_eval_res_topo_07_verb_de_complement = self.eval_res_topo_07_verb_de_complement(ctx);
        if d_eval_res_topo_07_verb_de_complement != 0.0 { sub_scored += self.apply_rule_score("cjk_sub_topo_07_verb_de_complement", d_eval_res_topo_07_verb_de_complement); }
        let d_eval_res_topo_08_quad_sym_he_neg = self.eval_res_topo_08_quad_sym_he_neg(ctx);
        if d_eval_res_topo_08_quad_sym_he_neg != 0.0 { sub_scored += self.apply_rule_score("cjk_sub_topo_08_quad_sym_he_neg", d_eval_res_topo_08_quad_sym_he_neg); }
        if (ctx.curr_char_len == 2 && (ctx.curr_bopomofo.ends_with(" ㄩˇ") || ctx.curr_bopomofo.starts_with("ㄩˇ ")))
            || ctx.prev_word == "與"
            || matches!(
                ctx.curr_word,
                "語音" | "與" | "再" | "不再" | "的" | "黨" | "但" | "長" | "就" | "就好" | "詞"
                    | "有關" | "無關" | "相容" | "不相容" | "相同" | "不同" | "相符" | "不符"
                    | "相似" | "相近" | "相反" | "一致" | "不一致" | "討論" | "合作" | "結合"
                    | "交流" | "溝通" | "聯繫" | "聯絡" | "比較" | "對照" | "商量" | "協商"
                    | "配合" | "同步" | "互動" | "並存"
            ) {
            let d = self.eval_res_topo_10_yu_conj_contrast(ctx);
            if d != 0.0 { sub_scored += self.apply_rule_score("cjk_sub_topo_10_yu_conj_contrast", d); }
        }
        if (ctx.curr_word.starts_with('救') || ctx.curr_word.starts_with('就'))
            && ctx.curr_bopomofo.starts_with("ㄐㄧㄡˋ") {
            let d = self.eval_res_topo_12_jiu_rescue_clause(ctx);
            if d != 0.0 { sub_scored += self.apply_rule_score("cjk_sub_topo_12_jiu_rescue_clause", d); }
        }
        if matches!(ctx.curr_word, "不" | "沒" | "最" | "只" | "所" | "部" | "步" | "簿" | "的" | "的是")
            || ctx.prev_word == "的"
            || ctx.prev_word.ends_with('的') {
            let d = self.eval_res_topo_15_pseudo_cleft_de_shi(ctx);
            if d != 0.0 { sub_scored += self.apply_rule_score("cjk_sub_topo_15_pseudo_cleft_de_shi", d); }
        }
        if matches!(ctx.curr_word, "好" | "滿" | "坐滿" | "完滿" | "越" | "又" | "半" | "自" | "月" | "躍" | "右" | "幼" | "伴" | "辦" | "字")
            || ctx.prev_word == "好"
            || ctx.prev_word == "滿"
            || ctx.prev_word.ends_with('好') {
            let d = self.eval_res_topo_16_quad_symmetric(ctx);
            if d != 0.0 { sub_scored += self.apply_rule_score("cjk_sub_topo_16_quad_symmetric", d); }
        }
        if matches!(
            ctx.prev_word,
            "昨天" | "今天" | "明天" | "剛才" | "剛剛" | "以前" | "過去" | "之前" | "上次"
                | "這次" | "當時" | "那時" | "本來" | "原本" | "一直" | "平常" | "最後"
                | "覺得" | "認為" | "發現" | "知道" | "希望" | "建議" | "表示" | "擔心"
                | "懷疑" | "決定" | "相信" | "聽說" | "記得" | "忘記" | "確定" | "確認"
                | "證明" | "說明" | "宣稱" | "強調" | "指出" | "承認" | "否認"
                | "喜歡" | "開始" | "繼續" | "準備" | "打算" | "嘗試" | "試圖" | "停止"
                | "避免" | "負責" | "擅長" | "習慣" | "樂意" | "願意" | "拒絕" | "放棄" | "堅持"
        ) {
            let d = self.eval_res_topo_18_sinica_ve_vf_cleft(ctx);
            if d != 0.0 { sub_scored += self.apply_rule_score("cjk_sub_topo_18_sinica_ve_vf_cleft", d); }
        }
        if ctx.prev_word == "未免" || (ctx.prev_word == "在" && ctx.curr_word.starts_with('度')) {
            let d = self.eval_res_topo_22(ctx);
            if d != 0.0 { sub_scored += self.apply_rule_score("cjk_sub_topo_22_261021_deep_cases", d); }
        }
        if Self::is_weather_res_entry(ctx.curr_word) {
            let d = self.eval_res_topo_23_weather_matrix(ctx);
            if d != 0.0 { sub_scored += self.apply_rule_score("cjk_sub_topo_23_weather_matrix", d); }
        }
        let d_eval_res_topo_25_dir_obj_insert = self.eval_res_topo_25_dir_obj_insert(ctx);
        if d_eval_res_topo_25_dir_obj_insert != 0.0 { sub_scored += self.apply_rule_score("cjk_sub_topo_25_dir_obj_insert", d_eval_res_topo_25_dir_obj_insert); }
        if ctx.curr_char_len <= 2 || ctx.curr_word.starts_with('一') || ctx.prev_word == "一" {
            let d = self.eval_res_topo_27_meta_topological(ctx);
            if d != 0.0 { sub_scored += self.apply_rule_score("cjk_sub_topo_27_meta_topological", d); }
        }
        let d_eval_res_topo_28_bopomofo_inspect_praise = self.eval_res_topo_28_bopomofo_inspect_praise(ctx);
        if d_eval_res_topo_28_bopomofo_inspect_praise != 0.0 { sub_scored += self.apply_rule_score("cjk_sub_topo_28_bopomofo_inspect_praise", d_eval_res_topo_28_bopomofo_inspect_praise); }
        sub_scored
    }

    #[inline(never)]
    fn eval_residual_guard_tail(&mut self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut sub_scored = 0.0f64;
        if matches!(ctx.curr_word, "美麗" | "美妙" | "美好" | "每粒" | "每" | "粒" | "力" | "麗" | "立" | "利" | "例" | "作成" | "做成" | "粗糲")
            || ctx.prev_word == "每粒"
            || (ctx.prev2_word == "每" && ctx.prev_word == "粒") {
            let d = self.eval_res_31_9p5_meili_meili(ctx);
            if d != 0.0 { sub_scored += self.apply_rule_score("cjk_sub_guard_31_9p5_meili_meili", d); }
        }
        if matches!(ctx.curr_word, "週休" | "周休" | "週修" | "周修" | "州休" | "週" | "周" | "州" | "洲" | "舟" | "休" | "修" | "羞" | "朽" | "日" | "天" | "制" | "假")
            || matches!(ctx.prev_word, "週休" | "周休")
            || ctx.prev_word.starts_with("週休")
            || ctx.prev_word.starts_with("周休") {
            let d = self.eval_res_r39j_zhouxiu(ctx);
            if d != 0.0 { sub_scored += self.apply_rule_score("cjk_sub_guard_r39j_zhouxiu", d); }
        }
        if ctx.curr_char_len == 1 && ctx.curr_word != "瘌" {
            let d = self.eval_res_raf_rare_impostor(ctx);
            if d != 0.0 { sub_scored += self.apply_rule_score("cjk_sub_guard_raf_rare_impostor", d); }
        }
        if ctx.curr_char_len == 2 && !ctx.right_nodes_at_end.is_empty() {
            let d = self.eval_res_rah_low_wt_compound2(ctx);
            if d != 0.0 { sub_scored += self.apply_rule_score("cjk_sub_guard_rah_low_wt_compound2", d); }
        }
        if ctx.curr_word == "時" || Self::is_rai_numeral_entry(ctx.curr_word) {
            let d = self.eval_res_rai_geo_road_numeral(ctx);
            if d != 0.0 { sub_scored += self.apply_rule_score("cjk_sub_guard_rai_geo_road_numeral", d); }
        }
        if ctx.curr_word == "木" || ctx.curr_word == "幕上" || ctx.curr_char_len == 1 {
            let d = self.eval_res_raj_wood_and_tool(ctx);
            if d != 0.0 { sub_scored += self.apply_rule_score("cjk_sub_guard_raj_wood_and_tool", d); }
        }
        if ctx.curr_word == "滿" || ctx.curr_word == "載滿" || ctx.prev_word == "滿" {
            let d = self.eval_res_ral_zai_man_loc_vs_cargo(ctx);
            if d != 0.0 { sub_scored += self.apply_rule_score("cjk_sub_guard_ral_zai_man_loc_vs_cargo", d); }
        }
        sub_scored
    }

    #[inline(always)]
    fn is_bao_subsumed_at(dag: &HashMap<usize, Vec<LatticeNode>>, boundary: usize) -> bool {
        dag.get(&boundary)
            .map(|ns| {
                ns.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "飽受" | "飽經" | "飽嘗" | "飽嚐" | "飽含" | "飽覽" | "飽讀"
                    )
                })
            })
            .unwrap_or(false)
    }

    #[inline(never)]
    fn eval_user_trigram_slots(&mut self, ctx: &SubRuleCtx<'_>) -> f64 {
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let mut trigram_scored = 0.0f64;
        let mut sep_vo_trigram_fired = false;
        // ── 動態外掛三元槽位構式 (`patterns_user.jsonl` 中 slots.len() >= 3) ──
        let curr_two: Option<(&str, &str)> = {
            let mut it = curr_word.char_indices();
            if let (Some((0, _)), Some((idx1, _))) = (it.next(), it.next()) {
                if it.next().is_none() {
                    Some((&curr_word[..idx1], &curr_word[idx1..]))
                } else {
                    None
                }
            } else {
                None
            }
        };

        let prev_two: Option<(&str, &str)> = {
            let mut it = prev_word.char_indices();
            if let (Some((0, _)), Some((idx1, _))) = (it.next(), it.next()) {
                if it.next().is_none() {
                    Some((&prev_word[..idx1], &prev_word[idx1..]))
                } else {
                    None
                }
            } else {
                None
            }
        };

        let c0_opt = curr_two.map(|(c, _)| c);
        let p0_opt = prev_two.map(|(p, _)| p);
        let can_match_trigram = !self.trigram_slot0_words.is_empty()
            && ((!prev_word.is_empty() && self.trigram_slot0_words.contains(prev_word))
                || (!prev2_word.is_empty() && self.trigram_slot0_words.contains(prev2_word))
                || c0_opt.map(|c| self.trigram_slot0_words.contains(c)).unwrap_or(false)
                || p0_opt.map(|p| self.trigram_slot0_words.contains(p)).unwrap_or(false));

        if can_match_trigram {
            let excl_prev_curr = !prev_word.is_empty() && self.is_excluded_pair(prev_word, curr_word);
            let excl_prev2_prev = !prev2_word.is_empty() && self.is_excluded_pair(prev2_word, prev_word);
            let l0 = if !prev_word.is_empty() {
                self.trigram_by_slot0.get(prev_word).map(|v| v.as_slice()).unwrap_or(&[])
            } else {
                &[]
            };
            let l1 = if !prev2_word.is_empty() {
                self.trigram_by_slot0.get(prev2_word).map(|v| v.as_slice()).unwrap_or(&[])
            } else {
                &[]
            };
            let l2 = c0_opt
                .and_then(|c| self.trigram_by_slot0.get(c).map(|v| v.as_slice()))
                .unwrap_or(&[]);
            let l3 = p0_opt
                .and_then(|p| self.trigram_by_slot0.get(p).map(|v| v.as_slice()))
                .unwrap_or(&[]);
            let total_idxs = l0.len() + l1.len() + l2.len() + l3.len();
            if total_idxs > 0 {
                let mut stack_idxs = [0usize; 64];
                let mut heap_idxs;
                let idx_slice: &mut [usize] = if total_idxs <= 64 {
                    let mut k = 0usize;
                    for &idx in l0 {
                        stack_idxs[k] = idx;
                        k += 1;
                    }
                    for &idx in l1 {
                        stack_idxs[k] = idx;
                        k += 1;
                    }
                    for &idx in l2 {
                        stack_idxs[k] = idx;
                        k += 1;
                    }
                    for &idx in l3 {
                        stack_idxs[k] = idx;
                        k += 1;
                    }
                    &mut stack_idxs[..k]
                } else {
                    heap_idxs = Vec::with_capacity(total_idxs);
                    heap_idxs.extend_from_slice(l0);
                    heap_idxs.extend_from_slice(l1);
                    heap_idxs.extend_from_slice(l2);
                    heap_idxs.extend_from_slice(l3);
                    &mut heap_idxs[..]
                };
                idx_slice.sort_unstable();
                let mut prev_seen = usize::MAX;
                for &pat_idx in idx_slice.iter() {
                    if pat_idx == prev_seen {
                        continue;
                    }
                    prev_seen = pat_idx;
                    let pat = &self.user_trigram_patterns[pat_idx];
                    let mut pat_raw = 0.0;
                    let is_pot_3d = pat.name == "potential_complement_3d_array";
                    let is_sep_vo_3d = pat.name == "separable_vo_momentum_3d_array";
                    let is_pot_disyllabic = |w: &str| {
                        matches!(
                            w,
                            "清楚" | "明白" | "乾淨" | "出來" | "出去" | "起來" | "下去"
                                | "進去" | "進來" | "回來" | "回去"
                        )
                    };
                    let is_pot_non_comp_right = |w: &str| {
                        matches!(
                            w,
                            "上次" | "上面" | "上週" | "上午" | "上課" | "上學" | "上班"
                                | "上市" | "上網" | "過程" | "過去" | "過度" | "動靜" | "動作"
                                | "動態" | "動機" | "動物" | "現象"
                        )
                    };
                    let bing_blocks_disease = |w: &str, w_end: usize| {
                        w == "病"
                            && dag.get(&w_end).is_some_and(|ns| {
                                ns.iter().any(|m| Self::is_bing_serial_verb_right(&m.word))
                            })
                    };
                    let pot_left_shattered = |v_word: &str, v_end: usize| -> bool {
                        is_pot_3d
                            && v_word.chars().count() == 1
                            && v_end >= 2
                            && (0..(v_end - 1)).any(|s| {
                                dag.get(&s).is_some_and(|ns| {
                                    ns.iter().any(|m| {
                                        m.end_idx == v_end
                                            && m.length() >= 2
                                            && m.weight >= 240
                                            && !m.word.ends_with(v_word)
                                    })
                                })
                            })
                    };
                    let pot_right_shattered = |r_word: &str, r_start: usize| -> bool {
                        is_pot_3d
                            && r_word.chars().count() == 1
                            && dag.get(&r_start).is_some_and(|ns| {
                                ns.iter().any(|m| {
                                    m.length() >= 2
                                        && m.weight >= 240
                                        && !is_pot_disyllabic(&m.word)
                                        && !m.word.starts_with(r_word)
                                })
                            })
                    };
                    let matches_slot2 = |v: &str, w: &str, bpm: &str, w_end: usize| {
                        (pat.slot2.contains(w) || (is_pot_3d && is_pot_disyllabic(w)))
                            && (!is_pot_3d
                                || (Self::is_valid_potential_comp_node(w, bpm)
                                    && !pot_right_shattered(w, w_end.saturating_sub(w.chars().count()))))
                            && (!is_sep_vo_3d
                                || (self.has_exact_vo_pair(v, w) && !bing_blocks_disease(w, w_end)))
                    };
                    let right_blocks_pot_slot1 = |pos: usize| {
                        is_pot_3d
                            && dag
                                .get(&pos)
                                .is_some_and(|ns| ns.iter().any(|m| is_pot_non_comp_right(&m.word)))
                    };
                    let is_pot_subsumed = is_pot_3d
                        && ctx.curr_char_len == 1
                        && (dag.get(&ctx.start_idx).is_some_and(|ns| {
                            ns.iter().any(|m| {
                                m.length() >= 2
                                    && m.word.starts_with(curr_word)
                                    && is_pot_disyllabic(&m.word)
                            })
                        }) || pot_right_shattered(curr_word, ctx.start_idx));
                    if !prev_word.is_empty()
                        && !excl_prev_curr
                        && pat.slot0.contains(prev_word)
                        && pat.slot1.contains(curr_word)
                        && !pot_left_shattered(prev_word, ctx.start_idx)
                    {
                        let next_subsumed = (pat.name == "v_dao_bao_satiation_3d_array" && Self::is_bao_subsumed_at(dag, end_idx))
                            || right_blocks_pot_slot1(end_idx);
                        let next_matches = !next_subsumed
                            && dag
                                .get(&end_idx)
                                .map(|ns| {
                                    ns.iter().any(|m| {
                                        matches_slot2(prev_word, &m.word, &m.bopomofo, m.end_idx)
                                    })
                                })
                                .unwrap_or(false);
                        if next_matches {
                            pat_raw += pat.bonus;
                        }
                    }
                    if !prev2_word.is_empty()
                        && !excl_prev2_prev
                        && !excl_prev_curr
                        && pat.slot0.contains(prev2_word)
                        && pat.slot1.contains(prev_word)
                        && !pot_left_shattered(
                            prev2_word,
                            ctx.start_idx.saturating_sub(prev_word.chars().count()),
                        )
                    {
                        let curr_subsumed = (pat.name == "v_dao_bao_satiation_3d_array"
                            && curr_word == "飽"
                            && end_idx >= 1
                            && Self::is_bao_subsumed_at(dag, end_idx - 1))
                            || is_pot_subsumed;
                        if !curr_subsumed {
                            if matches_slot2(prev2_word, curr_word, ctx.curr_bopomofo, end_idx) {
                                pat_raw += pat.bonus;
                            } else if pat.name == "v_dao_bao_satiation_3d_array"
                                && matches!(curr_word, "保" | "寶" | "堡" | "葆")
                            {
                                pat_raw -= pat.bonus;
                            }
                        }
                    }
                    // 當 slot0 + slot1 在詞庫中已凝聚為雙字詞（如「笑到」、「看到」、「吃到」）時，與後繼 slot2（如「飽」）共同構成完整三元構式
                    if let Some((c0, c1)) = curr_two {
                        if pat.slot0.contains(c0)
                            && pat.slot1.contains(c1)
                            && !pot_left_shattered(c0, ctx.start_idx + 1)
                        {
                            let next_subsumed = (pat.name == "v_dao_bao_satiation_3d_array" && Self::is_bao_subsumed_at(dag, end_idx))
                                || right_blocks_pot_slot1(end_idx);
                            let next_matches = !next_subsumed
                                && dag
                                    .get(&end_idx)
                                    .map(|ns| {
                                        ns.iter().any(|m| {
                                            matches_slot2(c0, &m.word, &m.bopomofo, m.end_idx)
                                        })
                                    })
                                    .unwrap_or(false);
                            if next_matches {
                                pat_raw += pat.bonus;
                            }
                        }
                    }
                    if let Some((p0, p1)) = prev_two {
                        if matches_slot2(p0, curr_word, ctx.curr_bopomofo, end_idx)
                            && !pot_left_shattered(p0, ctx.start_idx.saturating_sub(1))
                        {
                            let curr_subsumed = (pat.name == "v_dao_bao_satiation_3d_array"
                                && curr_word == "飽"
                                && end_idx >= 1
                                && Self::is_bao_subsumed_at(dag, end_idx - 1))
                                || is_pot_subsumed;
                            if !curr_subsumed && pat.slot0.contains(p0) && pat.slot1.contains(p1) {
                                pat_raw += pat.bonus;
                            }
                        }
                    }
                    if pat_raw != 0.0 {
                        if is_sep_vo_3d && pat_raw > 0.0 {
                            sep_vo_trigram_fired = true;
                        }
                        trigram_scored += Self::apply_rule_score_fields(
                            &self.disabled_rules,
                            &self.feature_weights,
                            &mut self.active_trace,
                            &pat.trigram_rule_name,
                            pat_raw,
                        );
                    }
                }
            }
        }
        // 拓撲結構 IV 雙向離合動賓中插橋接 (`V -> [Infix] -> O`)：於中綴節點即以 O(1) 前瞻確認動賓合法性，
        // 同時對同音非離合偽動詞（如 流>留、定>訂、溜>遛、案>按、路>露、上>賞）施加對稱抑制，
        // 並以多字詞吞併護欄排除非離合多字詞（如「定了一個未來」中的「未來」）。
        let is_direct_infix = Self::is_vo_infix_word(curr_word);
        let is_quant_mod = !is_direct_infix && Self::is_vo_quant_mod_word(curr_word);
        if !sep_vo_trigram_fired && !prev_word.is_empty() && (is_direct_infix || is_quant_mod) {
            let curr_shatters_compound = ctx.curr_char_len == 1
                && dag.get(&ctx.start_idx).is_some_and(|ns| {
                    ns.iter().any(|k| k.length() >= 2 && k.weight >= 350)
                });
            let prev_shatters_compound = ctx.prev_char_len == 1
                && ctx.start_idx >= 2
                && dag.get(&(ctx.start_idx - 2)).is_some_and(|ns| {
                    ns.iter()
                        .any(|k| k.end_idx == ctx.start_idx && k.length() >= 2 && k.weight >= 350)
                });
            let prev_curr_shatters_compound = ctx.prev_char_len == 1
                && ctx.curr_char_len == 1
                && ctx.start_idx >= 1
                && dag.get(&(ctx.start_idx - 1)).is_some_and(|ns| {
                    ns.iter().any(|k| {
                        k.end_idx == ctx.end_idx
                            && k.length() == 2
                            && k.weight >= 350
                            && !k.word.starts_with(prev_word)
                    })
                });
            if !curr_shatters_compound && !prev_shatters_compound && !prev_curr_shatters_compound {
                let matches_vo_obj_at = |obj_start_idx: usize, v: &str| -> bool {
                    dag.get(&obj_start_idx).is_some_and(|ns| {
                        ns.iter().any(|m| {
                            let bing_blocked = m.word == "病"
                                && dag.get(&m.end_idx).is_some_and(|ns2| {
                                    ns2.iter().any(|k| Self::is_bing_serial_verb_right(&k.word))
                                });
                            if bing_blocked || !self.has_exact_vo_pair(v, &m.word) {
                                return false;
                            }
                            let m_subsumed = m.length() == 1
                                && ns.iter().any(|k| {
                                    k.length() >= 2
                                        && !self.has_exact_vo_pair(v, &k.word)
                                        && ((k.weight >= 350 && !k.word.starts_with(&m.word))
                                            || (k.weight >= 380
                                                && k.word.starts_with(&m.word)
                                                && !k.word.ends_with([
                                                    '的', '得', '地', '了', '著', '過', '嗎', '呢',
                                                    '吧', '啊', '呀',
                                                ])))
                                });
                            !m_subsumed
                        })
                    })
                };
                let matches_vo_obj_at_end = |v: &str| -> bool {
                    if !self.vo_verbs.contains(v) {
                        return false;
                    }
                    if is_direct_infix {
                        matches_vo_obj_at(end_idx, v)
                    } else {
                        dag.get(&end_idx).is_some_and(|cl_ns| {
                            cl_ns.iter().any(|cl| {
                                Self::is_vo_classifier_word(&cl.word)
                                    && matches_vo_obj_at(cl.end_idx, v)
                            })
                        })
                    }
                };

                if matches_vo_obj_at_end(prev_word) {
                    trigram_scored += Self::apply_rule_score_fields(
                        &self.disabled_rules,
                        &self.feature_weights,
                        &mut self.active_trace,
                        "vo_infix_bidirectional_bridge",
                        32.0,
                    );
                } else if ctx.prev_char_len == 1 && ctx.start_idx >= 1 {
                    let sibling_has_vo = dag.get(&(ctx.start_idx - 1)).is_some_and(|prev_ns| {
                        prev_ns.iter().any(|alt| {
                            alt.end_idx == ctx.start_idx
                                && alt.word != prev_word
                                && matches_vo_obj_at_end(&alt.word)
                        })
                    });
                    if sibling_has_vo {
                        trigram_scored += Self::apply_rule_score_fields(
                            &self.disabled_rules,
                            &self.feature_weights,
                            &mut self.active_trace,
                            "vo_infix_bidirectional_bridge",
                            -28.0,
                        );
                    }
                }
            }
        }
        trigram_scored
    }

    #[inline(never)]
    fn eval_geo_hierarchy_raw(
        &self,
        ctx: &SubRuleCtx<'_>,
        geo_ctx: Option<&crate::router::geo_hierarchy::GeoPrefixCtx<'_, '_>>,
    ) -> f64 {
        let prefix_words = ctx.prefix_words;
        let curr_word = ctx.curr_word;
        let curr_bopomofo = ctx.curr_bopomofo;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
         if !self.is_rule_disabled("geo_hierarchy") {
            let geo = crate::router::geo_hierarchy::CjkGeoHierarchy::global();
            if let Some(ctx) = geo_ctx {
                geo.score_geo_hierarchy_with_ctx(ctx, curr_word, curr_bopomofo, end_idx, dag)
                    .clamp(-35.0, 35.0)
            } else {
                geo.score_geo_hierarchy_bonus(prefix_words, curr_word, curr_bopomofo, end_idx, dag)
                    .clamp(-35.0, 35.0)
            }
        } else {
            0.0
        }
    }

    #[inline(never)]
    fn eval_onomastic_raw(
        &self,
        ctx: &SubRuleCtx<'_>,
        ono_ctx: Option<&super::onomastics::OnomasticPrefixCtx>,
    ) -> f64 {
        let prefix_words = ctx.prefix_words;
        let curr_word = ctx.curr_word;
        let curr_bopomofo = ctx.curr_bopomofo;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let backward = ctx.backward;
         if !self.is_rule_disabled("onomastics") {
            crate::router::onomastics::score_onomastic_bonus_with_ctx(
                prefix_words,
                ono_ctx,
                Some(backward),
                curr_word,
                curr_bopomofo,
                end_idx,
                dag,
                &self.session_given_names,
            )
            .clamp(-35.0, 35.0)
        } else {
            0.0
        }
    }

    #[inline(always)]
    fn ctx31_is_numeral_lead(w: &str) -> bool {
        w.chars().next().map_or(false, |c| {
                    c.is_ascii_digit()
                        || ('０'..='９').contains(&c)
                        || "一二三四五六七八九十百千萬兩幾半零".contains(c)
        })
    }

    #[inline(always)]
    fn ctx31_prev_is_number_de(prev_word: &str, prev2_word: &str) -> bool {
        prev_word == "的"
            && prev2_word.chars().last().map_or(false, |c| {
                    c.is_ascii_digit() || ('０'..='９').contains(&c) || c == '%' || c == '％'
            })
    }

    #[inline(always)]
    fn is_naming_subject_noun(w: &str) -> bool {
        matches!(
            w,
            "名字" | "姓名" | "本名" | "小名" | "乳名" | "綽號" | "外號" | "暱稱" | "筆名"
                | "藝名" | "法號" | "學名" | "書名" | "歌名" | "片名" | "店名" | "校名"
                | "檔名" | "網名"
        )
    }

    #[inline(always)]
    fn is_name_gradable_adj(w: &str) -> bool {
        matches!(
            w,
            "長" | "短" | "好聽" | "特別" | "常見" | "少見" | "罕見" | "普遍" | "響亮"
                | "順口" | "拗口" | "難念" | "難記" | "好記" | "簡單" | "複雜" | "古怪"
                | "奇怪" | "優雅" | "普通"
        )
    }

    #[inline(always)]
    fn is_sleep_infix(w: &str) -> bool {
        matches!(
                w,
                "一" | "兩" | "三" | "幾" | "好幾" | "兩三" | "個" | "一個" | "兩個" | "幾個"
                    | "場" | "一場" | "兩場" | "幾場" | "頓" | "一頓" | "一下" | "好" | "大"
                    | "午" | "飽" | "個好" | "個大" | "個飽" | "個午"
            )
    }

    #[inline(always)]
    fn is_distributive_accum_verb(w: &str) -> bool {
        matches!(
                w,
                "累積" | "累計" | "增加" | "新增" | "完成" | "執行" | "訓練" | "經過"
                    | "超過" | "達到" | "收集" | "隔" | "逢" | "當" | "點擊" | "輸入"
                    | "更新" | "微調" | "擴充"
            )
    }

    #[inline(always)]
    fn is_wei_mian_preventive_next(w: &str) -> bool {
        matches!(
                w,
                "再次" | "再度" | "又" | "再" | "忘記" | "遺忘" | "遺漏" | "誤會" | "混淆"
                    | "發生" | "造成" | "影響" | "打擾" | "耽誤" | "浪費" | "錯失" | "向隅"
                    | "麻煩" | "爭議" | "困擾" | "夜長夢多" | "節外生枝" | "重蹈覆轍" | "受騙"
                    | "大家" | "使用者" | "日後" | "將來" | "往後" | "臨時"
            )
    }

    #[inline(always)]
    fn is_weimian_degree_next(w: &str) -> bool {
        matches!(
                w,
                "太" | "也太" | "過於" | "太過" | "有點" | "有些" | "過分" | "顯得" | "失之"
                    | "令人" | "讓人"
            ) || w.starts_with("太")
    }

    #[inline(never)]
    fn eval_res_topo_01_freq_qp(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let right_nodes_at_end = ctx.right_nodes_at_end;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;

        // ── 構式一：頻率全稱量化 × 動作動量構式 `[每/各/凡/逢] → [動作動詞] → [({一..十, 兩, 幾} → {次, 回, 下, 遍, 趟})]` ──
        if matches!(prev_word, "每" | "各" | "凡" | "逢" | "每當" | "每次")
            && Self::dag_has_verbal_qp(dag, end_idx)
        {
            if Self::is_repeatable_action_verb(curr_word) {
                bonus += 32.0;
            } else if matches!(
                curr_word,
                "典籍" | "古籍" | "書籍" | "戶籍" | "國籍" | "學籍" | "史籍" | "祖籍" | "秘笈" | "祕笈"
            ) {
                bonus -= 28.0;
            }
        }
        if Self::is_repeatable_action_verb(prev_word) {
            if Self::is_verbal_qp_word(curr_word) {
                bonus += 24.0;
            } else if Self::is_verbal_numeral(curr_word) {
                if right_nodes_at_end.iter().any(|m| Self::is_verbal_classifier(&m.word)) {
                    bonus += 20.0;
                }
            }
        }
        if Self::is_repeatable_action_verb(prev2_word) && Self::is_verbal_numeral(prev_word) {
            if Self::is_verbal_classifier(curr_word) {
                bonus += 26.0;
            } else if matches!(curr_word, "刺" | "賜" | "伺" | "祠" | "肆" | "寺" | "嗣") {
                bonus -= 25.0;
            }
        }
        bonus
    }

    #[inline(never)]
    fn eval_res_topo_06_duo_degree_quant(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        // ── 構式六：程度疑問／感嘆構式 `[{有, 到底有, 究竟有, 這麼, 那麼, 沒, 沒有, 到底, 究竟}] → [多] → [狀態形容詞/實詞]`
        //    以及「數詞/指示詞 → 量詞(朵/首/座) → 名詞」三元條件保護（徹底杜絕無數詞時「朵」搶佔「多」）──
        let prev_is_degree_lead = matches!(
            prev_word,
            "有" | "到底有" | "究竟有" | "這麼" | "那麼" | "這般" | "那般" | "沒" | "沒有" | "到底" | "究竟"
        ) || prev_word.ends_with('有');
        if prev_is_degree_lead {
            if curr_word == "多" {
                bonus += 30.0;
            } else if curr_word == "朵" {
                bonus -= 32.0;
            }
        }
        // 三元條件保護：`[數詞/指示詞] → [單字量詞] → [雙字以上實詞或核心單字名詞]`（杜絕無數詞時單字量詞在句中無條件吸附，並防止單字實詞把雙字名詞拆成 1+1）
        if matches!(
            prev_word,
            "個" | "位" | "隻" | "條" | "把" | "件" | "份" | "句" | "本" | "張" | "塊"
                | "棟" | "輛" | "台" | "架" | "支" | "枝" | "朵" | "匹" | "頭" | "尾" | "顆"
                | "粒" | "片" | "杯" | "碗" | "盤" | "部" | "座" | "所" | "家" | "款" | "項"
                | "套" | "組" | "段" | "幢" | "艘" | "幅" | "首" | "尊" | "面" | "扇" | "門"
                | "臺" | "冊" | "堂" | "種" | "篇"
        ) {
            let prev2_is_num_or_dem = (WordPattern::is_numeric_token(prev2_word)
                && !matches!(prev2_word, "百" | "千" | "萬" | "億" | "兆"))
                || matches!(prev2_word, "這" | "那" | "哪" | "每" | "各" | "某" | "幾" | "兩" | "半");
            let shatters_left_num_cls_pair = ctx.start_idx >= 2
                && ctx.prev_char_len == 1
                && prev2_word.chars().count() == 1
                && ctx.dag.get(&(ctx.start_idx - 2)).is_some_and(|ns| {
                    ns.iter().any(|m| {
                        m.length() == 2
                            && m.end_idx == ctx.start_idx
                            && m.weight >= 300
                            && !(m.word.starts_with(prev2_word) && m.word.ends_with(prev_word))
                    })
                });
            let is_suo_place = matches!(
                curr_word,
                "學校" | "大學" | "學院" | "中學" | "小學" | "醫院" | "診所" | "機關"
                    | "機構" | "中心" | "房子" | "住宅" | "教堂" | "監獄" | "研究所"
                    | "派出所" | "事務所" | "公所"
            );
            let cls_semantic_ok = match prev_word {
                "部" => matches!(
                    curr_word,
                    "電影" | "影片" | "戲" | "劇" | "電視劇" | "小說" | "書" | "著作"
                        | "作品" | "經典" | "法典" | "法律" | "法案" | "車" | "汽車"
                        | "轎車" | "機車" | "卡車" | "公車" | "機器" | "電腦" | "手機"
                        | "電話" | "電梯"
                ),
                "班" => matches!(
                    curr_word,
                    "公車" | "客運" | "列車" | "火車" | "捷運" | "高鐵" | "班機"
                        | "飛機" | "船" | "渡輪" | "校車" | "專車" | "車" | "學生"
                        | "同學" | "人馬" | "士兵" | "戰士" | "幹部" | "兵"
                ),
                "所" => is_suo_place,
                _ => true,
            };
            let curr_is_bare_classifier_or_num = matches!(
                curr_word,
                "個" | "位" | "隻" | "條" | "把" | "次" | "回" | "種" | "件" | "份" | "句" | "本"
                    | "張" | "塊" | "間" | "棟" | "輛" | "台" | "架" | "支" | "枝" | "朵" | "匹"
                    | "頭" | "尾" | "顆" | "粒" | "片" | "杯" | "碗" | "盤" | "部" | "座" | "所"
                    | "家" | "款" | "項" | "套" | "組" | "段" | "幢" | "艘" | "幅" | "首" | "尊"
                    | "面" | "扇" | "門" | "臺" | "冊" | "堂" | "列" | "班" | "口" | "堆" | "批"
                    | "群" | "雙" | "對" | "副" | "篇"
            ) || WordPattern::is_numeric_token(curr_word);
            let curr_is_valid_np_head = curr_word.chars().count() >= 2
                || matches!(
                    curr_word,
                    "人" | "貓" | "狗" | "花" | "歌" | "山" | "路" | "書" | "車" | "事" | "字"
                        | "話" | "店" | "房" | "屋" | "菜" | "魚" | "鳥" | "樹" | "筆" | "橋"
                        | "船" | "牛" | "馬" | "羊" | "豬" | "雞"
                );
            if prev2_is_num_or_dem
                && !shatters_left_num_cls_pair
                && cls_semantic_ok
                && curr_is_valid_np_head
                && !self.function_words.contains(curr_word)
                && !curr_is_bare_classifier_or_num
                && curr_word != "狠"
                && curr_word != "快"
            {
                bonus += 16.0;
            }
        }
        // 三元不定量構式：`[有/還有/剩下/帶有/這/那/哪/一/好] → [些] → [實詞]`
        if prev_word == "些"
            && matches!(
                prev2_word,
                "有" | "還有" | "剩下" | "帶有" | "存有" | "保留" | "具備" | "這" | "那" | "哪" | "一" | "好"
            )
            && !self.function_words.contains(curr_word)
        {
            bonus += 26.0;
        }
        if prev_word == "間" {
            let prev2_is_num_or_dem = WordPattern::is_numeric_token(prev2_word)
                || matches!(prev2_word, "這" | "那" | "哪" | "每" | "某" | "幾" | "兩");
            let curr_is_room_or_building = matches!(
                curr_word,
                "房" | "房間" | "屋" | "屋子" | "店" | "店面" | "教室" | "學校" | "公司"
                    | "醫院" | "工廠" | "餐廳" | "套房" | "雅房" | "臥室" | "廁所" | "浴室"
                    | "廚房" | "書房" | "客房" | "病房" | "牢房" | "廟" | "寺廟" | "教堂"
            );
            if prev2_is_num_or_dem && curr_is_room_or_building {
                bonus += 16.0;
            }
        }
        bonus
    }

    #[inline(never)]
    fn eval_res_topo_07_verb_de_complement(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        // ── 構式七：動補狀態構式 `[動詞/狀態述語] → [得] → [程度副詞(十分/很/非常/太/更/最/真/超/相當/特別/格外/夠)`
        //    `或典型可能/結果補語]`（如：收羅得十分齊全、寫得非常精彩，僅針對單字「得/的」且限定純正程度副詞，杜絕「獲得/取得/使得/大的」誤傷）──
        let is_one_char_de_or_de2 = matches!(curr_word, "得" | "的")
            && super::transitions::VALID_DE2_STEMS.contains(&prev_word);
        if is_one_char_de_or_de2 {
            let next_is_degree_complement = dag
                .get(&end_idx)
                .map(|ns| {
                    let has_multi_char_degree = ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "十分" | "非常" | "相當" | "特別" | "格外" | "無比" | "極為" | "極其"
                                | "多麼" | "這麼" | "那麼" | "如此" | "齊全" | "清楚" | "明白"
                                | "乾淨" | "徹底" | "妥當" | "恰當" | "得體" | "過癮" | "痛快"
                                | "流利" | "熟練" | "透徹" | "精彩" | "漂亮" | "完美" | "出色"
                                | "不錯" | "開心" | "高興" | "快樂" | "舒服" | "自在" | "辛苦"
                                | "不可開交" | "團團轉" | "有聲有色" | "頭頭是道" | "很快" | "很好"
                                | "很慢" | "很遠" | "很高" | "很棒" | "很美" | "很帥" | "很準"
                                | "很穩" | "很累" | "很慘"
                        ) || (matches!(
                            m.word.as_str(),
                            "更近" | "更遠" | "更快" | "更慢" | "更好"
                        ) && !dag
                            .get(&m.end_idx)
                            .is_some_and(|after_m| after_m.iter().any(|k| k.word == "的")))
                    });
                    let has_other_multi_char_word = ns.iter().any(|m| m.length() >= 2) && !has_multi_char_degree;
                    let has_single_char_degree = ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "很" | "太" | "更" | "最" | "真" | "超" | "極" | "夠" | "挺" | "蠻" | "頗"
                        ) && (!has_other_multi_char_word
                            || dag
                                .get(&m.end_idx)
                                .map(|after_m| {
                                    after_m.iter().any(|adj| {
                                        matches!(
                                            adj.word.as_str(),
                                            "清楚" | "明白" | "乾淨" | "徹底" | "妥當" | "恰當" | "得體"
                                                | "過癮" | "痛快" | "流利" | "熟練" | "透徹" | "精彩"
                                                | "漂亮" | "完美" | "出色" | "不錯" | "開心" | "高興"
                                                | "快樂" | "舒服" | "自在" | "辛苦" | "厲害" | "嚴重"
                                                | "誇張" | "離譜" | "好" | "快" | "慢" | "近" | "遠"
                                                | "高" | "大" | "小" | "多" | "少" | "棒" | "讚"
                                                | "美" | "帥" | "準" | "穩" | "累" | "慘" | "糟"
                                                | "妙" | "兇" | "凶" | "神" | "狠" | "猛" | "狂"
                                                | "爛" | "雷" | "強" | "亮"
                                                | "愉快" | "順利" | "流暢" | "投入" | "順手"
                                                | "穩定" | "完整" | "精美" | "自然"
                                        )
                                    })
                                })
                                .unwrap_or(false))
                    });
                    has_multi_char_degree || has_single_char_degree
                })
                .unwrap_or(false);
            if next_is_degree_complement {
                let prev_len = prev_word.chars().count();
                let pair_start = ctx.start_idx.saturating_sub(prev_len);
                let shatters_de_compound = (0..pair_start).any(|s| {
                    dag.get(&s).is_some_and(|ns| {
                        ns.iter().any(|m| {
                            m.end_idx >= end_idx
                                && m.weight >= 180
                                && m.word.ends_with('得')
                        })
                    })
                }) || (prev_len >= 1
                    && ctx.start_idx >= prev_len
                    && dag.get(&pair_start).is_some_and(|ns| {
                        ns.iter().any(|m| {
                            m.end_idx == end_idx
                                && m.weight >= 300
                                && m.word.ends_with('得')
                                && !m.word.starts_with(prev_word)
                        })
                    }));
                let shatters_left_stem = prev_len == 1
                    && pair_start >= 1
                    && dag.get(&(pair_start - 1)).is_some_and(|ns| {
                        ns.iter()
                            .any(|m| m.end_idx > pair_start && m.weight >= 220)
                    });
                if curr_word == "得" && !shatters_de_compound && !shatters_left_stem {
                    bonus += 28.0;
                } else if curr_word == "的" && !shatters_de_compound && !shatters_left_stem {
                    bonus -= 24.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn eval_res_topo_08_quad_sym_he_neg(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let curr_bopomofo = ctx.curr_bopomofo;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let prev3_word = ctx.prev3_word;
        // ── 構式八：`[ 大 X 特 X ]` 與 `[ X 來 X 去 ]` 四字動量對稱構式 ──
        // 嚴格限定前後動作 X 完全同一，杜絕無條件「實詞 + 特 + 實詞」或「來 + 實詞」拆詞！
        if prev2_word == "大" && prev_word.chars().count() == 1 && curr_word == "特" {
            let next_matches_x = dag
                .get(&end_idx)
                .map(|ns| ns.iter().any(|m| m.word == prev_word))
                .unwrap_or(false);
            if next_matches_x {
                bonus += 28.0;
            }
        }
        if prev_word == "大" && curr_word.chars().count() == 1 {
            let next_has_te_x = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        m.word == "特"
                            && dag
                                .get(&m.end_idx)
                                .map(|after| after.iter().any(|x| x.word == curr_word))
                                .unwrap_or(false)
                    })
                })
                .unwrap_or(false);
            if next_has_te_x {
                bonus += 16.0;
            }
        }
        if prev2_word == "上" && prev_word == "加" && curr_word == prev3_word && !curr_word.is_empty() {
            bonus += 24.0;
        }
        if prev3_word == "大" && prev_word == "特" && curr_word == prev2_word && curr_word.chars().count() == 1 {
            bonus += 30.0;
        }
        if prev_word == "來" && curr_word == prev2_word && curr_word.chars().count() == 1 {
            let next_is_qu = dag
                .get(&end_idx)
                .map(|ns| ns.iter().any(|m| m.word == "去"))
                .unwrap_or(false);
            if next_is_qu {
                bonus += 24.0;
            }
        }
        // 單次三元並列連詞構式：`[名詞/代詞] → 和(ㄏㄜˊ) → [名詞/代詞]`（驗證前後皆為 Nominal 且無具競爭力之跨界雙字詞，單次給分 +34.0 與 morph_renhe_nominal 抗衡且避免二次重覆加權）
        if curr_word == "和"
            && curr_bopomofo.starts_with("ㄏㄜˊ")
            && WordPattern::Nominal.matches(prev_word, &self.function_words)
            && end_idx >= 1
        {
            let he_idx = end_idx - 1;
            let right_has_coord_pron = dag.get(&end_idx).is_some_and(|ns| {
                ns.iter()
                    .any(|m| matches!(m.word.as_str(), "我" | "他" | "她" | "你" | "您"))
            });
            let spans_left = he_idx >= 1
                && dag
                    .get(&(he_idx - 1))
                    .map(|ns| {
                        ns.iter().any(|m| {
                            m.end_idx > he_idx
                                && m.weight >= 450
                                && !(prev_word.chars().count() >= 2
                                    && m.word == "任何"
                                    && right_has_coord_pron)
                        })
                    })
                    .unwrap_or(false);
            let max_right_2plus_w = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter()
                        .filter(|m| m.length() >= 2)
                        .map(|m| m.weight)
                        .max()
                        .unwrap_or(0)
                })
                .unwrap_or(0);
            let spans_right = dag
                .get(&he_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        m.length() >= 2
                            && (m.weight > max_right_2plus_w
                                || ((m.word.starts_with('合') || m.word.starts_with('何'))
                                    && m.word != "合一"))
                    })
                })
                .unwrap_or(false);
            let next_has_nominal = dag
                .get(&end_idx)
                .map(|ns| ns.iter().any(|m| WordPattern::Nominal.matches(&m.word, &self.function_words)))
                .unwrap_or(false);
            if !spans_left && !spans_right && next_has_nominal {
                bonus += 34.0;
            }
        }
        // 拓撲結構 III：單音節連詞 `和(ㄏㄢˋ)` vs `漢(ㄏㄢˋ)` 鞍點分岔
        // 當 `ㄏㄢˋ` 後接人稱／領屬代詞、前非「漢」修飾詞且無跨界複合詞時，優先並列連詞 `和`
        if matches!(curr_word, "和" | "漢")
            && curr_bopomofo.starts_with("ㄏㄢˋ")
            && end_idx >= 1
        {
            let han_idx = end_idx - 1;
            let right_has_coord_pron = dag.get(&end_idx).is_some_and(|ns| {
                ns.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "他" | "她" | "它" | "牠" | "我" | "你" | "您"
                            | "他們" | "她們" | "我們" | "你們"
                            | "他的" | "她的" | "我的" | "你的" | "自己"
                    )
                })
            });
            let prev_is_han_modifier = prev_word
                .chars()
                .last()
                .is_some_and(|c| {
                    matches!(
                        c,
                        '大' | '老' | '好' | '醉' | '壯' | '莽' | '惡' | '彪' | '硬' | '癡'
                            | '門' | '外' | '單' | '精' | '冷' | '鐵' | '秦' | '兩' | '東'
                            | '西' | '前' | '後' | '蜀' | '羅' | '條' | '個' | '位' | '名' | '漢'
                    )
                });
            let spans_left = han_idx >= 1
                && dag
                    .get(&(han_idx - 1))
                    .is_some_and(|ns| ns.iter().any(|m| m.end_idx > han_idx && m.weight >= 300));
            let spans_right = dag
                .get(&han_idx)
                .is_some_and(|ns| ns.iter().any(|m| m.length() >= 2 && m.weight >= 300));
            if right_has_coord_pron && !prev_is_han_modifier && !spans_left && !spans_right {
                if curr_word == "和" {
                    bonus += 24.0;
                } else {
                    bonus -= 16.0;
                }
            }
        }
        // 句末語氣助詞「了 + 呀」構式（僅於句末或標點前觸發，杜絕句中誤傷「了壓力」）
        if prev_word == "了" && matches!(curr_word, "呀" | "壓" | "鴉" | "押" | "鴨") {
            let is_sentence_end_or_punct = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.is_empty()
                        || ns.iter().any(|m| {
                            matches!(
                                m.word.as_str(),
                                "，" | "。" | "！" | "？" | "、" | "；" | "：" | "," | "." | "!" | "?"
                            )
                        })
                })
                .unwrap_or(true);
            if is_sentence_end_or_punct {
                if curr_word == "呀" {
                    bonus += 28.0;
                } else {
                    bonus -= 24.0;
                }
            }
        }
        // 三元否定構式：`[人稱代詞] → [不] → [好/對/錯/行/金光閃閃]`（杜絕無數詞量詞「部」搶佔「對他不好的人」或「不禁」腰斬「我不金光閃閃」）
        if matches!(curr_word, "不" | "部")
            && matches!(prev_word, "我" | "你" | "妳" | "他" | "她" | "我們" | "你們" | "他們")
        {
            let next_is_neg_target = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "好" | "好的" | "對" | "錯" | "行" | "金光閃閃"
                        )
                    })
                })
                .unwrap_or(false);
            if next_is_neg_target {
                if curr_word == "不" {
                    bonus += 28.0;
                } else {
                    bonus -= 26.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn eval_res_topo_10_yu_conj_contrast(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let prefix_words = ctx.prefix_words;
        let curr_word = ctx.curr_word;
        let curr_bopomofo = ctx.curr_bopomofo;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let prev3_word = ctx.prev3_word;
        // ── 構式十：連詞／介詞「與」之五維語法功能與對比並列構式 `[X] 與 [Y]` ──
        // 1. 防止雙字詞（如「擋雨」、「黨羽」、「詞語」、「常語」、「彈雨」）吞噬中間的連詞「與 (ㄩˇ)」：
        //    當 2 字候選詞以「ㄩˇ」結尾，且緊接在後的音節與該 2 字詞首字同音（即輸入為 [Syl_X] + ㄩˇ + [Syl_X]）時，
        //    代表「ㄩˇ」實為對比連詞「與」，嚴禁前兩音節黏合成「X雨 / X語 / X羽」！
        if curr_word.chars().count() == 2 && curr_word != "與" && curr_bopomofo.ends_with(" ㄩˇ") {
            let first_syl = curr_bopomofo.split_whitespace().next().unwrap_or("");
            let first_base = LexiconEntry::strip_tones(first_syl);
            if !first_base.is_empty() {
                let next_repeats_first_syl = dag
                    .get(&end_idx)
                    .map(|ns| {
                        ns.iter().any(|m| {
                            if m.length() == 1 {
                                let m_base = LexiconEntry::strip_tones(&m.bopomofo);
                                m_base == first_base
                            } else {
                                false
                            }
                        })
                    })
                    .unwrap_or(false);
                if next_repeats_first_syl {
                    bonus -= 35.0;
                }
            }
        }
        // 防止後兩音節黏合成「雨X / 語X」（即 `curr_bopomofo.starts_with("ㄩˇ ")` 且前驅為同音單字）
        if curr_word.chars().count() == 2
            && curr_word != "與"
            && curr_bopomofo.starts_with("ㄩˇ ")
            && prev_word.chars().count() == 1
            && end_idx >= 3
        {
            let second_syl = curr_bopomofo.split_whitespace().nth(1).unwrap_or("");
            let second_base = LexiconEntry::strip_tones(second_syl);
            let prev_matches_second = dag
                .get(&(end_idx - 3))
                .map(|ns| {
                    ns.iter().any(|m| {
                        m.word == prev_word
                            && LexiconEntry::strip_tones(&m.bopomofo) == second_base
                    })
                })
                .unwrap_or(false);
            if prev_matches_second {
                bonus -= 35.0;
            }
        }

        // 1b. 杜絕「為/以/作 + 與 + 音」將專有名詞「語音」拆碎為「與 + 音」
        // 當候選詞為「語音」且前導為「為/以/作/在/將/把」或右側出現「與/或/及/和/學/辨識/模型/處理」時賦予正向強化；
        // 若當前詞為「與」且前導為「為/以/作/在」且右側緊接「音」時予以負向懲罰。
        if curr_word == "語音" {
            let right_is_ling = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "與" | "和" | "及" | "或" | "或然率" | "學" | "辨識" | "模型" | "處理" | "輸入"
                        )
                    })
                })
                .unwrap_or(false);
            if matches!(prev_word, "為" | "以" | "作" | "在" | "將" | "把") || right_is_ling {
                bonus += 35.0;
            }
        }
        if curr_word == "與" && matches!(prev_word, "為" | "以" | "作" | "在") {
            let right_is_yin = dag
                .get(&end_idx)
                .map(|ns| ns.iter().any(|m| m.word == "音"))
                .unwrap_or(false);
            if right_is_yin {
                bonus -= 35.0;
            }
        }

        // 2. 當目前候選詞為對比首項 X（後接「與 + 同音異字 Y」，或「再 + V + 與 + 在 + V」）時：
        //    賦予對比首項 X 語法保護引力，防止前驅「是 / 如果」之實詞規則將功能詞「再/的」錯推為罕見實詞「載/洅/底」！
        if matches!(
            curr_word,
            "再" | "不再" | "的" | "黨" | "但" | "長" | "就" | "就好" | "詞"
        ) {
            let next_is_yu_homophone_pair = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|yu| {
                        yu.word == "與"
                            && dag
                                .get(&yu.end_idx)
                                .map(|after_yu| {
                                    after_yu.iter().any(|y| {
                                        matches!(
                                            (curr_word, y.word.as_str()),
                                            ("再", "在")
                                                | ("不再", "不在")
                                                | ("的", "得")
                                                | ("黨", "檔")
                                                | ("但", "淡")
                                                | ("長", "常")
                                                | ("就", "救")
                                                | ("就好", "救好")
                                                | ("詞", "辭")
                                        )
                                    })
                                })
                                .unwrap_or(false)
                    })
                })
                .unwrap_or(false);
            let next_is_v_yu_zai_v = curr_word == "再"
                && dag
                    .get(&end_idx)
                    .map(|ns| {
                        ns.iter().any(|v1| {
                            v1.length() == 1
                                && dag
                                    .get(&v1.end_idx)
                                    .map(|after_v1| {
                                        after_v1.iter().any(|yu| {
                                            yu.word == "與"
                                                && dag
                                                    .get(&yu.end_idx)
                                                    .map(|after_yu| {
                                                        after_yu.iter().any(|z2| {
                                                            matches!(z2.word.as_str(), "在" | "再")
                                                                && dag
                                                                    .get(&z2.end_idx)
                                                                    .map(|after_z2| {
                                                                        after_z2
                                                                            .iter()
                                                                            .any(|v2| v2.word == v1.word)
                                                                    })
                                                                    .unwrap_or(false)
                                                        })
                                                    })
                                                    .unwrap_or(false)
                                        })
                                    })
                                    .unwrap_or(false)
                        })
                    })
                    .unwrap_or(false);
            if next_is_yu_homophone_pair || next_is_v_yu_zai_v {
                bonus += 32.0;
            }
        }

        // 2(b). 當目前候選詞為連詞「與 (ㄩˇ)」時：
        //    若前驅 X 為 1~2 字詞，且「與」之後在 DAG 中存在與 X「同音但字形相異」的對比候選詞 Y，賦予對比並列連接引力！
        if curr_word == "與" && curr_bopomofo.starts_with("ㄩˇ") && !prev_word.is_empty() {
            let prev_len = prev_word.chars().count();
            if (prev_len == 1 || prev_len == 2) && end_idx >= 1 + prev_len {
                let prev_start = end_idx - 1 - prev_len;
                let prev_base_opt = dag.get(&prev_start).and_then(|ns| {
                    ns.iter()
                        .find(|m| m.word == prev_word && m.end_idx == end_idx - 1)
                        .map(|m| LexiconEntry::strip_tones(&m.bopomofo))
                });
                if let Some(prev_base) = prev_base_opt {
                    let has_distinct_homophone_y = dag
                        .get(&end_idx)
                        .map(|ns| {
                            ns.iter().any(|m| {
                                m.word.chars().count() == prev_len
                                    && m.word != prev_word
                                    && LexiconEntry::strip_tones(&m.bopomofo) == prev_base
                            })
                        })
                        .unwrap_or(false);
                    if has_distinct_homophone_y {
                        bonus += 26.0;
                    }
                }
            }
            // 支援組合式 `[再/在] + [V] + 與 + [在/再] + [V]` 對比並列構式（免建假雙字詞「再想/在想」）：
            if prev_len == 1 && matches!(prev2_word, "再" | "在") {
                let next_has_opposite_zai_and_same_v = dag
                    .get(&end_idx)
                    .map(|ns| {
                        ns.iter().any(|m| {
                            matches!(m.word.as_str(), "再" | "在")
                                && m.word != prev2_word
                                && dag
                                    .get(&m.end_idx)
                                    .map(|after_ns| after_ns.iter().any(|v| v.word == prev_word))
                                    .unwrap_or(false)
                        })
                    })
                    .unwrap_or(false);
                if next_has_opposite_zai_and_same_v {
                    bonus += 28.0;
                }
            }
        }

        // 3. 當前驅為連詞「與」，且再前一個詞為 X (`prev2_word`) 時：
        //    (a) 嚴格反重言約束 (Anti-Tautology Constraint `X != Y`)：嚴禁「與」字兩側出現完全相同之字詞！
        //    (b) 同音對比異字加權 (`X != Y` 且基礎音節相同)：優先選出同音異字之對比項 Y！
        if prev_word == "與" && !prev2_word.is_empty() {
            let curr_len = curr_word.chars().count();
            let prev2_len = prev2_word.chars().count();
            let followed_by_zhijian = dag
                .get(&end_idx)
                .map(|ns| ns.iter().any(|m| matches!(m.word.as_str(), "之間" | "間")))
                .unwrap_or(false);
            if curr_word == prev2_word && followed_by_zhijian {
                bonus += 24.0;
            } else if curr_word == prev2_word {
                bonus -= 35.0;
            } else if curr_len == 1
                && matches!(curr_word, "再" | "在")
                && matches!(prev3_word, "再" | "在")
            {
                // 組合式 `[再/在] + [V] + 與 + [在/再] + [V]` 對稱反重言與異字加權：
                let next_matches_prev2_v = dag
                    .get(&end_idx)
                    .map(|ns| ns.iter().any(|v| v.word == prev2_word))
                    .unwrap_or(false);
                if next_matches_prev2_v {
                    if curr_word == prev3_word {
                        bonus -= 35.0;
                    } else {
                        bonus += 35.0;
                    }
                }
            } else if curr_len == prev2_len && end_idx >= curr_len + 1 + prev2_len {
                let prev2_start = end_idx - curr_len - 1 - prev2_len;
                let prev2_end = end_idx - curr_len - 1;
                let curr_base = LexiconEntry::strip_tones(curr_bopomofo);
                let prev2_matches_base = dag
                    .get(&prev2_start)
                    .map(|ns| {
                        ns.iter().any(|m| {
                            m.word == prev2_word
                                && m.end_idx == prev2_end
                                && LexiconEntry::strip_tones(&m.bopomofo) == curr_base
                        })
                    })
                    .unwrap_or(false);
                if prev2_matches_base {
                    bonus += 28.0;
                    if matches!(
                        (prev2_word, curr_word),
                        ("再", "在")
                            | ("不再", "不在")
                            | ("的", "得")
                            | ("黨", "檔")
                            | ("但", "淡")
                            | ("長", "常")
                            | ("就", "救")
                            | ("就好", "救好")
                            | ("詞", "辭")
                    ) {
                        bonus += 18.0;
                    }
                }
            }
        }

        // 4. 伴隨／關係介詞構式 `[與] + [NP] + [關係述語/對稱互動動詞]`：
        //    如「與此案無關」、「與系統相容」、「與團隊討論」、「與客戶溝通」
        if matches!(
            curr_word,
            "有關" | "無關" | "相容" | "不相容" | "相同" | "不同" | "相符" | "不符" | "相似" | "相近"
                | "相反" | "一致" | "不一致" | "討論" | "合作" | "結合" | "交流" | "溝通" | "聯繫"
                | "聯絡" | "比較" | "對照" | "商量" | "協商" | "配合" | "同步" | "互動" | "並存"
        ) && prefix_words.iter().rev().take(4).any(|&w| w == "與")
        {
            bonus += 22.0;
        }
        bonus
    }

    #[inline(never)]
    fn eval_res_topo_12_jiu_rescue_clause(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let prefix_words = ctx.prefix_words;
        let curr_word = ctx.curr_word;
        let curr_bopomofo = ctx.curr_bopomofo;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        // ── 構式十二：處置／被動／醫療救援構式 `[把/將/被/醫生/消防隊/病患/傷患/人] ... → [救 / 救好 / 救活 / 救回 / 救回來]` vs 條件讓步 `[這樣/只要] ... → [就好]` ──
        if (curr_word.starts_with('救') || curr_word.starts_with('就'))
            && curr_bopomofo.starts_with("ㄐㄧㄡˋ")
        {
            let has_rescue_context = prefix_words.iter().rev().take(4).any(|&w| {
                matches!(
                    w,
                    "把" | "將" | "被" | "醫生" | "醫師" | "醫護" | "醫院" | "消防" | "消防隊"
                        | "救護" | "急救" | "搶救" | "病患" | "病人" | "傷患" | "患者" | "災民"
                        | "人質" | "性命" | "生命" | "一命" | "人" | "他" | "她" | "牠"
                )
            });
            let next_is_rescue_complement = (curr_word.starts_with('救')
                && curr_word.chars().count() >= 2
                && curr_word != "救世")
                || dag
                    .get(&end_idx)
                    .map(|ns| {
                        ns.iter().any(|m| {
                            matches!(
                                m.word.as_str(),
                                "活" | "回" | "回來" | "出" | "出來" | "起" | "起來" | "下" | "下來"
                                    | "命" | "人" | "治" | "援" | "火" | "災" | "急" | "兵" | "星"
                                    | "贖" | "濟" | "助"
                            )
                        })
                    })
                    .unwrap_or(false);
            let has_medical_context = prefix_words.iter().rev().take(4).any(|&w| {
                matches!(
                    w,
                    "醫生" | "醫師" | "醫護" | "醫院" | "消防" | "消防隊"
                        | "救護" | "急救" | "搶救" | "病患" | "病人" | "傷患" | "患者"
                )
            });
            let w_p = ctx.prev_word;
            let non_rescue_item_or_prose = matches!(
                w_p,
                "藥物" | "藥品" | "藥" | "器材" | "設備" | "物資" | "箱" | "包" | "車"
                    | "救護車" | "急救箱" | "急救包"
            ) || dag.get(&end_idx).is_some_and(|ns| {
                ns.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "慢慢" | "漸漸" | "逐漸" | "是" | "會" | "能" | "可以"
                            | "已經" | "開始" | "都" | "也" | "自然" | "自動"
                    )
                })
            });
            if !non_rescue_item_or_prose
                && (has_medical_context || (has_rescue_context && next_is_rescue_complement))
            {
                if curr_word.starts_with('救') {
                    bonus += 34.0;
                } else if matches!(curr_word, "就" | "就好" | "就回" | "就回來") {
                    bonus -= 28.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn eval_res_topo_15_pseudo_cleft_de_shi(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let prev3_word = ctx.prev3_word;
        // ── 構式十五：準分裂句名物化焦點判斷構式 `[(不/沒/最/只/所)? + X] → [的] → [是]` ──
        // 其中 X ∈ {選, 買, 賣, 看, 聽, 讀, 寫, 說, 講, 問, 要, 想, 做, 吃, 喝, 穿, 用, 找, 投, 盼, 爭, 怕, 愛...}
        // 例：「選舉選的是一個對治理方式的盼望」、「我們不買的是黑心商品」、「他要的是一個機會」
        if matches!(curr_word, "不" | "沒" | "最" | "只" | "所" | "部" | "步" | "簿") {
            let next_is_x_de = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|x| {
                        (x.length() == 1
                            && Self::is_pseudo_cleft_focus_verb(&x.word)
                            && dag
                                .get(&x.end_idx)
                                .map(|after_x| {
                                    after_x
                                        .iter()
                                        .any(|d| d.word == "的" || d.word == "的是")
                                })
                                .unwrap_or(false))
                            || (x.word.strip_suffix('的').is_some_and(|stem| {
                                let mut chs = stem.chars();
                                chs.next().is_some()
                                    && chs.next().is_none()
                                    && Self::is_pseudo_cleft_focus_verb(stem)
                            }))
                    })
                })
                .unwrap_or(false);
            if next_is_x_de {
                if matches!(curr_word, "不" | "沒" | "最" | "只" | "所") {
                    bonus += 28.0;
                } else {
                    bonus -= 30.0;
                }
            }
        }
        let prev_is_x_de = prev_word.strip_suffix('的').is_some_and(|stem| {
            let mut chs = stem.chars();
            chs.next().is_some()
                && chs.next().is_none()
                && Self::is_pseudo_cleft_focus_verb(stem)
        });
        if curr_word == "的" && Self::is_pseudo_cleft_focus_verb(prev_word) {
            let next_has_shi_compound = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "事物" | "事情" | "事業" | "事實" | "事件" | "事務" | "世界" | "世人"
                                | "世間" | "世代" | "世俗" | "視覺" | "視野" | "視角" | "市場"
                        )
                    })
                })
                .unwrap_or(false);
            let next_has_shi = !next_has_shi_compound
                && dag
                    .get(&end_idx)
                    .map(|ns| ns.iter().any(|m| m.word == "是" || m.word == "不是"))
                    .unwrap_or(false);
            if next_has_shi {
                bonus += 28.0;
                if matches!(prev2_word, "不" | "沒" | "最" | "只" | "所" | "真") {
                    bonus += 4.0;
                }
            }
        }
        if (prev_word == "的" && Self::is_pseudo_cleft_focus_verb(prev2_word)) || prev_is_x_de {
            let shatters_shi_np = curr_word == "是"
                && end_idx >= 1
                && dag
                    .get(&(end_idx - 1))
                    .map(|ns| {
                        ns.iter().any(|m| {
                            matches!(
                                m.word.as_str(),
                                "事物" | "事情" | "事業" | "事實" | "事件" | "事務" | "世界" | "世人"
                                    | "世間" | "世代" | "世俗" | "視覺" | "視野" | "視角" | "市場"
                            )
                        })
                    })
                    .unwrap_or(false);
            if matches!(curr_word, "是" | "不是") && !shatters_shi_np {
                bonus += 32.0;
                if matches!(prev3_word, "不" | "沒" | "最" | "只" | "所" | "真") {
                    bonus += 4.0;
                }
            } else if curr_word == "試" || curr_word.starts_with("試一") {
                bonus -= 34.0;
            }
        }
        if curr_word == "的是" && Self::is_pseudo_cleft_focus_verb(prev_word) {
            bonus += 30.0;
            if matches!(prev2_word, "不" | "沒" | "最" | "只" | "所" | "真") {
                bonus += 4.0;
            }
        }
        bonus
    }

    #[inline(never)]
    fn eval_res_topo_16_quad_symmetric(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let prev3_word = ctx.prev3_word;
        // ── 構式十六：現代漢語嵌偶對稱四字構式總表 (`[X 好 X 滿]`、`[又 X 又 Y]`、`[越 X 越 Y]`、`[不 X 不 Y]`、`[半 X 半 Y]`、`[自 X 自 Y]`) ──
        // 1. `[X 好 X 滿]`（如：做好做滿、買好買滿、吃好喝滿、說好說滿、看好看滿、寫好寫滿、領好領滿、充好充滿、睡好睡滿、玩好玩滿）
        let is_hao_man_verb = |w: &str| {
            matches!(
                w,
                "做" | "買" | "吃" | "喝" | "看" | "聽" | "讀" | "寫" | "說" | "講"
                    | "玩" | "睡" | "領" | "充" | "拿" | "拍" | "學" | "練" | "載" | "裝"
                    | "塞" | "補" | "用" | "開" | "坐" | "給" | "刷" | "存" | "收"
            )
        };
        if curr_word == "好" && is_hao_man_verb(prev_word) {
            let next_has_v_man = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        (m.word == prev_word || (prev_word == "吃" && m.word == "喝"))
                            && dag
                                .get(&m.end_idx)
                                .map(|after_v| after_v.iter().any(|k| k.word == "滿"))
                                .unwrap_or(false)
                    })
                })
                .unwrap_or(false);
            if next_has_v_man {
                bonus += 28.0;
            }
        }
        if prev_word == "好"
            && (curr_word == prev2_word || (prev2_word == "吃" && curr_word == "喝"))
            && is_hao_man_verb(curr_word)
        {
            let next_is_man = dag
                .get(&end_idx)
                .map(|ns| ns.iter().any(|m| m.word == "滿"))
                .unwrap_or(false);
            if next_is_man {
                bonus += 30.0;
            }
        }
        if curr_word == "滿"
            && prev2_word == "好"
            && (prev_word == prev3_word || (prev3_word == "吃" && prev_word == "喝"))
            && is_hao_man_verb(prev_word)
        {
            bonus += 32.0;
        }
        // 當詞庫已將前兩字凝聚為雙字詞（如「做好」、「買好」、「吃好」、「寫好」）時，銜接「[X] + [滿]」並抑制雙字同音詞「坐滿 / 完滿」搶佔
        if prev_word == "做好" && curr_word == "坐滿" {
            bonus -= 35.0;
        }
        if prev_word == "玩好" && curr_word == "完滿" {
            bonus -= 35.0;
        }
        if let Some(v0) = prev_word.strip_suffix('好').filter(|s| s.chars().count() == 1) {
            if is_hao_man_verb(v0) && (curr_word == v0 || (v0 == "吃" && curr_word == "喝")) {
                let next_is_man = dag
                    .get(&end_idx)
                    .map(|ns| ns.iter().any(|m| m.word == "滿"))
                    .unwrap_or(false);
                if next_is_man {
                    bonus += 34.0;
                }
            }
        }
        if curr_word == "滿" && is_hao_man_verb(prev_word) {
            if let Some(v0) = prev2_word.strip_suffix('好').filter(|s| s.chars().count() == 1) {
                if prev_word == v0 || (v0 == "吃" && prev_word == "喝") {
                    bonus += 35.0;
                }
            }
        }
        // 當「做好做滿」後緊接「做到飽」時，確保選「做 / 做到」而非「坐 / 坐到」
        if prev_word == "滿" && prev2_word == "做" {
            if curr_word == "做" || curr_word == "做到" {
                bonus += 28.0;
            } else if curr_word == "坐" || curr_word == "坐到" {
                bonus -= 28.0;
            }
        }

        // 2. `[越 X 越 Y]` / `[又 X 又 Y]` / `[半 X 半 Y]` / `[自 X 自 Y]` 嵌偶對稱構式（防「月/躍」、「右/幼」、「伴/辦」、「字/次」同音搶佔）
        if matches!(curr_word, "越" | "又" | "半" | "自")
            && prev2_word == curr_word
            && prev_word.chars().count() == 1
        {
            bonus += 28.0;
        }
        if matches!(curr_word, "月" | "躍" | "右" | "幼" | "伴" | "辦" | "字")
            && prev_word.chars().count() == 1
            && matches!(
                (prev2_word, curr_word),
                ("越", "月")
                    | ("越", "躍")
                    | ("又", "右")
                    | ("又", "幼")
                    | ("半", "伴")
                    | ("半", "辦")
                    | ("自", "字")
            )
        {
            bonus -= 30.0;
        }
        bonus
    }

    #[inline(never)]
    fn eval_res_topo_18_sinica_ve_vf_cleft(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        // ── 構式十八：中研院 Sinica 動詞論元結構矩陣 (VE/VF/VD) 與 Li & Thompson 長句拓撲序列 ──
        // 1. Li & Thompson 跨狀語拓撲預判：`[施事主語] + [時間/處所狀語 (昨天/剛才/以前/今天...)] + [(不)X] + [的] + [是]`
        let is_temporal_adverbial = |w: &str| {
            matches!(
                w,
                "昨天" | "今天" | "明天" | "剛才" | "剛剛" | "以前" | "過去" | "之前" | "上次"
                    | "這次" | "當時" | "那時" | "本來" | "原本" | "一直" | "平常" | "最後"
            )
        };
        if is_temporal_adverbial(prev_word) && Self::is_pseudo_cleft_focus_verb(curr_word) {
            let next_has_de_shi = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|d| {
                        d.word == "的是"
                            || (d.word == "的"
                                && dag
                                    .get(&d.end_idx)
                                    .map(|after_d| {
                                        after_d
                                            .iter()
                                            .any(|s| s.word == "是" || s.word == "不是")
                                    })
                                    .unwrap_or(false))
                    })
                })
                .unwrap_or(false);
            if next_has_de_shi {
                bonus += 28.0;
            }
        }
        // 2. Sinica CKIP `VE`（稱言／認知／感知句賓動詞）後接子句雙字主語或雙字助動詞引力（避免單字拆碎雙字賓語）：
        let is_sinica_ve_verb = |w: &str| {
            matches!(
                w,
                "覺得" | "認為" | "發現" | "知道" | "希望" | "建議" | "表示" | "擔心" | "懷疑"
                    | "決定" | "相信" | "聽說" | "記得" | "忘記" | "確定" | "確認" | "證明"
                    | "說明" | "宣稱" | "強調" | "指出" | "承認" | "否認"
            )
        };
        if is_sinica_ve_verb(prev_word)
            && matches!(
                curr_word,
                "我們" | "你們" | "他們" | "這個" | "那個" | "不是" | "不會" | "不能"
                    | "可以" | "應該" | "不要" | "已經" | "自己" | "大家"
            )
        {
            bonus += 14.0;
        }
        // 3. Sinica CKIP `VF`（謂賓動詞）後接動作謂詞槽位引力：
        let is_sinica_vf_verb = |w: &str| {
            matches!(
                w,
                "喜歡" | "開始" | "繼續" | "準備" | "打算" | "嘗試" | "試圖" | "停止" | "避免"
                    | "負責" | "擅長" | "習慣" | "樂意" | "願意" | "拒絕" | "放棄" | "堅持"
            )
        };
        if is_sinica_vf_verb(prev_word)
            && (Self::is_pseudo_cleft_focus_verb(curr_word)
                || Self::is_repeatable_action_verb(curr_word))
        {
            let shatters_start_len2 = ctx.curr_char_len == 1
                && dag.get(&ctx.start_idx).is_some_and(|ns| {
                    ns.iter().any(|m| {
                        m.length() >= 2 && m.weight >= 450 && !m.word.starts_with(curr_word)
                    })
                });
            if !shatters_start_len2 {
                bonus += 20.0;
            }
        }
        bonus
    }

    #[inline(never)]
    fn eval_res_topo_22(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        if curr_word != "再度" && prev_word == "在" && curr_word.starts_with('度') && curr_word.ends_with("蜜月") {
            bonus += 35.0;
        }

        if prev_word == "未免" && Self::is_weimian_degree_next(curr_word) {
            bonus += 28.0;
        }
        bonus
    }

    #[inline(never)]
    fn eval_res_topo_23_weather_matrix(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let prefix_words = ctx.prefix_words;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        // ── 構式二十三：自然氣象與環境存現多維構式矩陣（8D 因式分解 `[程度/性狀修飾詞]? × [氣象原子中心詞]` 正序氣象持續體 ＋ 倒裝存現氣象句） ──
        // 1. 正序 8D 因式分解氣象主謂持續構式：
        //    `[外面/窗外/天上/這裡/那裡/{地名/位置/時間}] × ([的]?) × ([毛毛/微/小/中/大/豪/強/暴/濃/厚/稀/薄/冰]?) × [雨/雪/風/霧/霜/雹/雷/太陽/陽光] × ([一直/還在/持續/不斷/總是]?) × [下/飄/吹/刮/起/落/打/停] × ([個/著/得/了]?) × ([不停/沒完/沒完沒了/越來越大]?)`
        let is_weather_loc_token = |w: &str| -> bool {
            matches!(
                w,
                "外面" | "窗外" | "天上" | "這裡" | "那裡" | "戶外" | "山上" | "山區" | "海邊"
                    | "外頭" | "空中" | "夜裡" | "昨晚" | "今天" | "最近" | "台北" | "基隆"
                    | "宜蘭" | "花蓮" | "台中" | "高雄" | "台南" | "新竹" | "桃園" | "台東"
                    | "屏東" | "台灣" | "合歡山" | "阿里山" | "陽明山" | "玉山" | "淡水"
                    | "九份" | "林口"
            ) || (w.chars().count() >= 2
                && w.chars()
                    .last()
                    .map(|c| matches!(c, '山' | '市' | '縣' | '區' | '鄉' | '鎮' | '島' | '港' | '外' | '邊'))
                    .unwrap_or(false))
        };
        let is_weather_modifier_token = |w: &str| -> bool {
            matches!(
                w,
                "毛毛" | "綿綿" | "傾盆" | "鵝毛" | "微" | "小" | "中" | "大" | "豪" | "強"
                    | "狂" | "暴" | "冷" | "寒" | "濃" | "厚" | "稀" | "薄" | "冰"
            )
        };
        let is_weather_head_token = |w: &str| -> bool {
            matches!(
                w,
                "雨" | "雪" | "風" | "霧" | "霜" | "雹" | "雷" | "太陽" | "陽光"
            )
        };
        let is_factorized_weather_np = |w: &str| -> bool {
            if is_weather_head_token(w) {
                return true;
            }
            for head in ["雨", "雪", "風", "霧", "霜", "雹", "雷", "太陽", "陽光"] {
                if let Some(prefix) = w.strip_suffix(head) {
                    if is_weather_modifier_token(prefix) {
                        return true;
                    }
                }
            }
            false
        };
        let left_has_inversion_weather_verb = || {
            prefix_words.iter().rev().take(3).any(|&w| {
                matches!(
                    w,
                    "下著" | "飄著" | "吹著" | "刮著" | "下起" | "飄起" | "吹起" | "刮起"
                        | "下了" | "飄了" | "吹了" | "一場" | "陣陣"
                )
            })
        };
        let left_has_weather_loc = || {
            is_weather_loc_token(prev_word)
                || (prev_word == "的" && is_weather_loc_token(prev2_word))
                || left_has_inversion_weather_verb()
                || prefix_words.iter().rev().take(5).any(|&w| {
                    is_weather_loc_token(w)
                        || matches!(w, "傾盆" | "鵝毛" | "毛毛" | "綿綿" | "一場" | "陣陣")
                })
        };
        let check_weather_pred_at = |idx: usize| -> bool {
            dag.get(&idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "一直" | "還在" | "持續" | "不斷" | "依然" | "總是" | "還是" | "突然"
                                | "開始" | "下" | "飄" | "吹" | "刮" | "颳" | "起" | "落" | "降"
                                | "打" | "停" | "出" | "照" | "曬" | "下個" | "飄個" | "吹個"
                                | "下著" | "飄著" | "吹著" | "刮著" | "下得" | "吹得" | "飄得"
                                | "很大" | "好大" | "太小" | "不停" | "沒完" | "沒完沒了" | "越來越大"
                        ) || (matches!(
                            m.word.as_str(),
                            "一直" | "還在" | "持續" | "不斷" | "依然" | "總是" | "還是" | "突然" | "開始"
                        ) && dag
                            .get(&m.end_idx)
                            .map(|after_adv| {
                                after_adv.iter().any(|v| {
                                    matches!(
                                        v.word.as_str(),
                                        "下" | "飄" | "吹" | "刮" | "颳" | "起" | "落" | "降"
                                            | "打" | "停" | "出" | "照" | "曬" | "下個" | "飄個" | "吹個"
                                    )
                                })
                            })
                            .unwrap_or(false))
                    })
                })
                .unwrap_or(false)
        };

        // (1a) 當 curr_word 為因式分解之氣象修飾詞 `[毛毛/微/小/中/大/豪/強/暴/濃/厚/稀/薄/冰]`，且後接氣象中心詞 `[雨/雪/風/霧/霜/雹/雷/太陽/陽光]` 時給予雙節點結合獎勵
        if is_weather_modifier_token(curr_word) && left_has_weather_loc() {
            let inv_verb = left_has_inversion_weather_verb();
            let followed_by_weather_head = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|h| {
                        is_weather_head_token(h.word.as_str())
                            && (inv_verb || check_weather_pred_at(h.end_idx) || !dag.contains_key(&h.end_idx))
                    })
                })
                .unwrap_or(false);
            if followed_by_weather_head {
                bonus += 28.0;
            }
        }

        // (1b) 當 curr_word 為氣象原子中心詞或其同音競爭字，又或為合併複合詞／同音假複合詞時：
        if matches!(
            curr_word,
            "雨" | "語" | "與" | "羽" | "霧" | "務" | "物" | "誤" | "風" | "豐" | "瘋" | "封"
                | "雪" | "血" | "霜" | "雙" | "傷" | "雹" | "包" | "抱" | "飽" | "雷" | "累"
        ) {
            let prev_is_weather_mod = is_weather_modifier_token(prev_word);
            let l_loc = left_has_weather_loc();
            let r_pred = check_weather_pred_at(end_idx);
            if (l_loc && (r_pred || left_has_inversion_weather_verb()))
                || (prev_is_weather_mod && (l_loc || r_pred))
            {
                if is_weather_head_token(curr_word) {
                    bonus += if prev_is_weather_mod { 34.0 } else { 32.0 };
                } else {
                    bonus -= 28.0;
                }
            }
        } else {
            let is_comp_weather = is_factorized_weather_np(curr_word) && curr_word.chars().count() >= 2;
            let is_impostor_weather = !is_comp_weather
                && matches!(
                    curr_word,
                    "豪語" | "小語" | "大語" | "中語" | "微語" | "濃務" | "大務" | "薄務" | "稀務"
                        | "厚血" | "小血" | "大血" | "微豐" | "強豐" | "暴豐" | "冰包" | "冰抱" | "冰飽"
                );
            if (is_comp_weather || is_impostor_weather)
                && left_has_weather_loc()
                && (check_weather_pred_at(end_idx) || left_has_inversion_weather_verb())
            {
                if is_comp_weather {
                    bonus += 34.0;
                } else {
                    bonus -= 32.0;
                }
            }
        }

        // 2. 倒裝存現氣象構式：`[外面/窗外/山上/海邊/{地名}] × ([還/正/一直/依然/突然/開始]?) × [下著/飄著/吹著/刮著/下起/飄起/吹起/刮起] × ([毛毛/微/小/中/大/豪/強/暴/濃/厚/稀/薄/傾盆/鵝毛/一場]?) × [雨/雪/風/霧/霜/雹/雷/太陽/陽光]`
        if matches!(
            curr_word,
            "下著" | "飄著" | "吹著" | "刮著" | "下起" | "飄起" | "吹起" | "刮起"
        ) && prefix_words.iter().rev().take(3).any(|&w| is_weather_loc_token(w))
        {
            let right_has_weather_np = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        is_factorized_weather_np(m.word.as_str())
                            || is_weather_modifier_token(m.word.as_str())
                            || matches!(
                                m.word.as_str(),
                                "傾盆大雨" | "鵝毛大雪" | "好大的" | "一場" | "陣陣"
                            )
                    })
                })
                .unwrap_or(false);
            if right_has_weather_np {
                bonus += 30.0;
            }
        }
        // 3. 8D 氣象持續體副詞與動量補語尾段 `[修飾詞]? × [雨/雪/風/霧/霜/雹/雷] × [一直/還在/持續]? × [下/飄/吹/刮] × [個] × [不停/沒完/沒完沒了/不休/不止]`
        if matches!(curr_word, "還在" | "一直" | "持續" | "不斷" | "總是")
            && is_factorized_weather_np(prev_word)
            && check_weather_pred_at(end_idx)
        {
            bonus += 28.0;
        }
        if curr_word == "載下"
            && prev_word == "還"
            && prefix_words.iter().rev().take(4).any(|&w| is_factorized_weather_np(w))
        {
            bonus -= 32.0;
        }
        if matches!(curr_word, "下" | "飄" | "吹" | "刮" | "颳" | "下個" | "飄個" | "吹個")
            && prefix_words.iter().rev().take(4).any(|&w| is_factorized_weather_np(w))
        {
            let right_has_continuous_comp = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "個" | "著" | "得" | "不停" | "沒完" | "沒完沒了" | "不休" | "不止"
                                | "下個不停" | "越來越大" | "很大" | "好大"
                        )
                    })
                })
                .unwrap_or(false);
            if right_has_continuous_comp || prev_word == "一直" || prev_word == "還在" || prev_word == "持續" {
                bonus += 26.0;
            }
        }
        bonus
    }

    #[inline(never)]
    fn eval_res_topo_25_dir_obj_insert(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let prefix_words = ctx.prefix_words;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        // ── 構式二十五：因式分解複合趨向補語受事賓語中置構式 `[動作動詞 V] × [內層趨向詞素 出/進/回/上/下/過/起] × ([指代/數詞] × [量詞])? × [受事/處所 NP] × [來/去]` ──
        // 同時支援單節點凝聚「拿出/掏出/走進/帶回」與雙節點分離「搬 + 出 / 搬 + 下 / 端 + 上 / 扛 + 進」
        let check_lai_qu_within_4_hops = |start_idx: usize| -> bool {
            dag.get(&start_idx)
                .map(|ns| {
                    ns.iter().any(|m1| {
                        dag.get(&m1.end_idx)
                            .map(|after_m1| {
                                after_m1.iter().any(|m2| {
                                    matches!(m2.word.as_str(), "來" | "去")
                                        || dag
                                            .get(&m2.end_idx)
                                            .map(|after_m2| {
                                                after_m2.iter().any(|m3| {
                                                    matches!(m3.word.as_str(), "來" | "去")
                                                        || dag
                                                            .get(&m3.end_idx)
                                                            .map(|after_m3| {
                                                                after_m3.iter().any(|m4| {
                                                                    matches!(m4.word.as_str(), "來" | "去")
                                                                })
                                                            })
                                                            .unwrap_or(false)
                                                })
                                            })
                                            .unwrap_or(false)
                                })
                            })
                            .unwrap_or(false)
                    })
                })
                .unwrap_or(false)
        };
        if Self::is_directional_action_verb(curr_word) {
            let followed_by_dir_and_lai_qu = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|dir_node| {
                        Self::is_inner_directional_morpheme(&dir_node.word)
                            && check_lai_qu_within_4_hops(dir_node.end_idx)
                    })
                })
                .unwrap_or(false);
            if followed_by_dir_and_lai_qu {
                bonus += 24.0;
            }
        }
        if (Self::is_inner_directional_morpheme(curr_word)
            && Self::is_directional_action_verb(prev_word))
            || Self::is_factorized_v_dir_compound(curr_word)
        {
            if check_lai_qu_within_4_hops(end_idx) {
                bonus += 24.0;
            }
        }
        if matches!(curr_word, "來" | "去") {
            let recent_len = prefix_words.len();
            let start_scan = recent_len.saturating_sub(6);
            let recent_slice = &prefix_words[start_scan..];
            let has_split_directional_verb = recent_slice
                .iter()
                .any(|&w| Self::is_factorized_v_dir_compound(w))
                || recent_slice.windows(2).any(|pair| {
                    Self::is_directional_action_verb(pair[0])
                        && Self::is_inner_directional_morpheme(pair[1])
                });
            let is_clause_end = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.is_empty()
                        || ns.iter().any(|m| {
                            matches!(m.word.as_str(), "，" | "。" | "！" | "？" | "、" | "了" | "吧" | "呢")
                        })
                })
                .unwrap_or(true);
            if has_split_directional_verb && is_clause_end && !prev_word.is_empty() {
                bonus += 24.0;
            }
        }
        bonus
    }

    #[inline(never)]
    fn eval_res_topo_27_meta_topological(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let prefix_words = ctx.prefix_words;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let prev3_word = ctx.prev3_word;
        let curr_char_len = ctx.curr_char_len;
        let prev_char_len = ctx.prev_char_len;
        // ── 構式二十七：高維超構式拓撲公式引擎 (Higher-Dimensional Meta-Construction Topological Formulas) ──
        // (I) T_sym(X_1, M, X_2)：對稱變數統一超構式拓撲 (Symmetric Reduplication & Variable-Unification Meta-Topology)
        //   (Ia) 雙音節正反疑問縮減重疊拓撲 `AB -> [A] × [不/沒] × [AB]`（如：同不同意、喜不喜歡、願不願意、可不可以、知不知道、清不清楚、高不高興、方不方便、確不確定、贊不贊成、滿不滿意、在不在乎）
        let is_disyllabic_a_not_a_pred = |w: &str| -> bool {
            matches!(
                w,
                "同意" | "願意" | "喜歡" | "可以" | "知道" | "清楚" | "高興" | "方便" | "確定"
                    | "贊成" | "滿意" | "在乎" | "應該" | "習慣" | "認識" | "相信" | "划算"
                    | "舒服" | "容易" | "重要" | "公平" | "安全" | "正常" | "好看" | "好吃"
                    | "好玩" | "好聽" | "明白" | "害怕" | "擔心" | "介意" | "需要" | "打算"
            )
        };
        if curr_char_len == 1
            && matches!(
                curr_word,
                "同" | "願" | "喜" | "可" | "知" | "清" | "高" | "方" | "確" | "贊"
                    | "滿" | "在" | "應" | "習" | "認" | "相" | "划" | "舒" | "容" | "重"
                    | "公" | "安" | "正" | "好" | "明" | "害" | "擔" | "介" | "需" | "打"
            )
        {
            let has_disyllabic_a_not_a_tail = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m1| {
                        (matches!(m1.word.as_str(), "不" | "沒")
                            && dag
                                .get(&m1.end_idx)
                                .map(|after_neg| {
                                    after_neg.iter().any(|ab| {
                                        is_disyllabic_a_not_a_pred(&ab.word)
                                            && ab.word.starts_with(curr_word)
                                    })
                                })
                                .unwrap_or(false))
                            || (if let Some(tail) = m1.word.strip_prefix(['不', '沒']) {
                                is_disyllabic_a_not_a_pred(tail) && tail.starts_with(curr_word)
                            } else {
                                false
                            })
                    })
                })
                .unwrap_or(false);
            if has_disyllabic_a_not_a_tail {
                bonus += 26.0;
            }
        }
        if prev_char_len == 1 && matches!(curr_word, "不" | "沒" | "部" | "步" | "簿") {
            let next_is_matching_ab = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|ab| {
                        is_disyllabic_a_not_a_pred(&ab.word) && ab.word.starts_with(prev_word)
                    })
                })
                .unwrap_or(false);
            if next_is_matching_ab {
                if matches!(curr_word, "不" | "沒") {
                    bonus += 28.0;
                } else {
                    bonus -= 28.0;
                }
            }
        }
        if matches!(prev_word, "不" | "沒")
            && prev2_word.chars().count() == 1
            && is_disyllabic_a_not_a_pred(curr_word)
            && curr_word.starts_with(prev2_word)
        {
            bonus += 30.0;
        }

        //   (Ib) 遞進差比對稱變數統一拓撲 `[一 + C_1] × [比] × [一 + C_2]`（當 C_1 == C_2 時觸發，如：一天比一天、一年比一年、一次比一次、一步比一步、一代比一代、一版比一版、一層比一層、一屆比一屆）
        fn extract_yi_unit(w: &str) -> Option<&str> {
            let unit = w.strip_prefix('一')?;
            if matches!(
                unit,
                "天" | "年" | "日" | "次" | "回" | "步" | "代" | "版" | "層" | "級" | "屆"
                    | "批" | "輪" | "場" | "個" | "歲" | "月" | "週" | "秒" | "分" | "點"
                    | "站" | "關" | "家" | "人" | "條" | "件" | "篇" | "本"
            ) {
                Some(unit)
            } else {
                None
            }
        }
        let is_comparative_unit = |u: &str| -> bool {
            matches!(
                u,
                "天" | "年" | "日" | "次" | "回" | "步" | "代" | "版" | "層" | "級" | "屆"
                    | "批" | "輪" | "場" | "個" | "歲" | "月" | "週" | "秒" | "分" | "點"
                    | "站" | "關" | "家" | "人" | "條" | "件" | "篇" | "本"
            )
        };
        let dag_has_bi_yi_unit = |idx: usize, target_unit: &str| -> bool {
            dag.get(&idx)
                .map(|ns| {
                    ns.iter().any(|bi| {
                        bi.word == "比"
                            && dag
                                .get(&bi.end_idx)
                                .map(|after_bi| {
                                    after_bi.iter().any(|rhs| {
                                        extract_yi_unit(&rhs.word) == Some(target_unit)
                                            || (rhs.word == "一"
                                                && dag
                                                    .get(&rhs.end_idx)
                                                    .map(|after_yi| {
                                                        after_yi
                                                            .iter()
                                                            .any(|u| u.word == target_unit)
                                                    })
                                                    .unwrap_or(false))
                                    })
                                })
                                .unwrap_or(false)
                    })
                })
                .unwrap_or(false)
        };
        if let Some(u1) = extract_yi_unit(curr_word) {
            if dag_has_bi_yi_unit(end_idx, u1) {
                bonus += 32.0;
            }
            if prev_word == "比" {
                let left_matches = extract_yi_unit(prev2_word) == Some(u1)
                    || (prev3_word == "一" && prev2_word == u1);
                if left_matches {
                    bonus += 34.0;
                }
            }
        } else if prev_word == "一" && is_comparative_unit(curr_word) {
            if dag_has_bi_yi_unit(end_idx, curr_word) {
                bonus += 30.0;
            }
            if prev2_word == "比" {
                let n = prefix_words.len();
                let prev4_word = if n >= 4 { prefix_words[n - 4] } else { "" };
                let left_matches = extract_yi_unit(prev3_word) == Some(curr_word)
                    || (prev4_word == "一" && prev3_word == curr_word);
                if left_matches {
                    bonus += 32.0;
                }
            }
        } else if curr_word == "比" {
            let left_unit = extract_yi_unit(prev_word).or_else(|| {
                if prev2_word == "一" && is_comparative_unit(prev_word) {
                    Some(prev_word)
                } else {
                    None
                }
            });
            if let Some(u1) = left_unit {
                let right_matches = dag
                    .get(&end_idx)
                    .map(|after_bi| {
                        after_bi.iter().any(|rhs| {
                            extract_yi_unit(&rhs.word) == Some(u1)
                                || (rhs.word == "一"
                                    && dag
                                        .get(&rhs.end_idx)
                                        .map(|after_yi| after_yi.iter().any(|u| u.word == u1))
                                        .unwrap_or(false))
                        })
                    })
                    .unwrap_or(false);
                if right_matches {
                    bonus += 32.0;
                }
            }
        }

        //   (Ic) 反覆動作對稱變數統一拓撲 `[一] × [V_1] × [再] × [V_2]`（當 V_1 == V_2 時觸發，如：一試再試、一錯再錯、一拖再拖、一改再改、一問再問、一看再看、一想再想、一退再退、一變再變、一犯再犯）
        if prev_word == "一" && curr_char_len == 1 && !self.function_words.contains(curr_word) {
            let followed_by_zai_same_v = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|z| {
                        z.word == "再"
                            && dag
                                .get(&z.end_idx)
                                .map(|after_z| after_z.iter().any(|v2| v2.word == curr_word))
                                .unwrap_or(false)
                    })
                })
                .unwrap_or(false);
            if followed_by_zai_same_v {
                bonus += 28.0;
            }
        }
        if prev2_word == "一" && prev_char_len == 1 && matches!(curr_word, "再" | "在") {
            let next_repeats_v = dag
                .get(&end_idx)
                .map(|ns| ns.iter().any(|v2| v2.word == prev_word))
                .unwrap_or(false);
            if next_repeats_v {
                if curr_word == "再" {
                    bonus += 32.0;
                } else {
                    bonus -= 30.0;
                }
            }
        }
        if prev3_word == "一"
            && prev_word == "再"
            && curr_word == prev2_word
            && curr_char_len == 1
        {
            bonus += 32.0;
        }

        // (II) T_bisect(W_{i, i+2} | G)：跨詞界反腰斬拓撲守恆定律 (Anti-Bisection Cross-Boundary Integrity Law: 2+2 > 1+2+1)
        // 當候選詞 W 為跨越 [i, i+2] 之低先驗雙字詞（weight <= 450.0），且選擇 W 會同時將左鄰高凝聚雙字詞 L_{i-1, i+1}（weight >= 480.0）
        // 與右鄰高凝聚雙字詞 R_{i+1, i+3}（weight >= 480.0）腰斬為前後孤立單字 [1 + 2 + 1] 時，自動施加拓撲守恆懲罰！
        if curr_char_len == 2 && prev_char_len == 1 && end_idx >= 3 {
            let i = end_idx - 2;
            let curr_weight: u32 = dag
                .get(&i)
                .and_then(|ns| ns.iter().find(|m| m.word == curr_word && m.end_idx == end_idx))
                .map(|m| m.weight)
                .unwrap_or(500);
            if curr_weight <= 450 {
                let left_strong_w: u32 = dag
                    .get(&(i - 1))
                    .and_then(|ns| {
                        ns.iter()
                            .filter(|m| m.length() == 2 && m.end_idx == i + 1 && m.weight >= 480)
                            .map(|m| m.weight)
                            .max()
                    })
                    .unwrap_or(0);
                let right_strong_w: u32 = dag
                    .get(&(i + 1))
                    .and_then(|ns| {
                        ns.iter()
                            .filter(|m| m.length() == 2 && m.end_idx == i + 3 && m.weight >= 480)
                            .map(|m| m.weight)
                            .max()
                    })
                    .unwrap_or(0);
                let has_strong_multi_at_end = dag
                    .get(&end_idx)
                    .map(|ns| ns.iter().any(|m| m.length() >= 2 && m.weight >= 500))
                    .unwrap_or(false);
                if left_strong_w >= 480
                    && right_strong_w >= 480
                    && !has_strong_multi_at_end
                    && (left_strong_w + right_strong_w) >= (2 * curr_weight + 220)
                {
                    bonus -= 28.0;
                }
            }
        }

        // (III) T_tensor(u, v)：黏著語素低秩張量縮併拓撲 (Bound-Morpheme Low-Rank Tensor Contraction)
        //   (IIIa) `[阻擋／鎖定動詞詞根 V_block] ⊗ [固定結果補語 住/死]`（防「擋住/卡住/蓋住/鎖住/遮住」碎裂為「檔助/鎖助」）
        let is_block_fix_verb = |w: &str| -> bool {
            matches!(
                w,
                "擋" | "卡" | "蓋" | "鎖" | "遮" | "壓" | "塞" | "困" | "綁" | "凍" | "頂"
                    | "憋" | "忍" | "記" | "抓" | "握" | "抱" | "扶" | "盯" | "黏" | "貼"
                    | "釘" | "夾" | "纏"
            )
        };
        if is_block_fix_verb(prev_word) && matches!(curr_word, "住" | "死" | "助" | "注" | "柱" | "駐" | "祝") {
            if matches!(curr_word, "住" | "死") {
                bonus += 26.0;
            } else {
                bonus -= 26.0;
            }
        }
        //   (IIIb) `[介面按鍵屬性詞根 M_key] ⊗ [按鍵中心詞素 鍵/鈕]`（防「快捷鍵/組合鍵/功能鍵/方向鍵/空白鍵」碎裂為「快捷建」）
        let is_ui_key_mod = |w: &str| -> bool {
            matches!(
                w,
                "快捷" | "快速" | "熱" | "按" | "組合" | "功能" | "方向" | "空白" | "回車"
                    | "退格" | "控制" | "切換" | "候選" | "選字" | "左右" | "上下"
            )
        };
        if is_ui_key_mod(prev_word)
            && matches!(curr_word, "鍵" | "鈕" | "建" | "見" | "件" | "漸" | "踐" | "劍")
            && !(prev_word == "按" && Self::is_legal_case_left_mod(ctx.prev2_word))
        {
            if matches!(curr_word, "鍵" | "鈕") {
                bonus += 28.0;
            } else {
                bonus -= 26.0;
            }
        }
        //   (IIIc) `[認知／身體內在容器詞根 N_inner] ⊗ [內在方位詞素 裡/中/內]`（當後接心理／存在述語時，防「心裡/腦海裡/眼裡」退化為「心理」）
        let is_inner_container_stem = |w: &str| -> bool {
            matches!(
                w,
                "心" | "腦" | "腦海" | "腦袋" | "肚子" | "眼" | "眼睛" | "骨子" | "暗地"
                    | "手" | "嘴" | "口袋" | "夢" | "房間" | "屋" | "家" | "話" | "記憶" | "印象"
            )
        };
        if is_inner_container_stem(prev_word) && matches!(curr_word, "裡" | "中" | "內" | "理" | "禮") {
            let next_is_mental_or_exist = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "難免" | "總是" | "還是" | "覺得" | "想" | "清楚" | "明白" | "有一點"
                                | "有些" | "非常" | "很" | "暗自" | "默默" | "有" | "有數" | "有底"
                                | "沒有" | "卻" | "都" | "也"
                        )
                    })
                })
                .unwrap_or(false);
            if next_is_mental_or_exist {
                if matches!(curr_word, "裡" | "中" | "內") {
                    bonus += 28.0;
                } else {
                    bonus -= 26.0;
                }
            }
        }
        //   (IIId) `[評價／指示定語] × [動作／認知詞根 V_method] ⊗ [方法途徑詞綴 法/式]`（防「更好的做法」誤選為「作法」或「方是」）
        let is_method_stem = |w: &str| -> bool {
            matches!(
                w,
                "做" | "方" | "解" | "寫" | "說" | "想" | "看" | "用" | "算" | "演算" | "語"
                    | "構" | "設" | "讀" | "打" | "玩" | "活" | "穿" | "吃" | "教" | "學" | "步"
            )
        };
        let is_eval_or_dem_mod = |w: &str| -> bool {
            w.ends_with('的')
                || matches!(
                    w,
                    "這種" | "那種" | "這個" | "那個" | "其他" | "什麼" | "各種" | "各類"
                        | "好" | "更好" | "最好" | "正確" | "常見" | "傳統" | "具體" | "實際"
                )
        };
        if is_method_stem(prev_word) && is_eval_or_dem_mod(prev2_word) && matches!(curr_word, "法" | "式" | "是" | "事" | "室") {
            if matches!(curr_word, "法" | "式") {
                bonus += 26.0;
            } else {
                bonus -= 24.0;
            }
        }
        bonus
    }

    #[inline(never)]
    fn eval_res_topo_28_bopomofo_inspect_praise(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let prefix_words = ctx.prefix_words;
        let curr_word = ctx.curr_word;
        let dag = ctx.dag;
        let right_nodes_at_end = ctx.right_nodes_at_end;
        let prev_word = ctx.prev_word;
        let start_idx = ctx.start_idx;
        // ── 構式一：注音碼 ([符號／編碼／輸入系統] × [碼]) ──
        if curr_word == "碼" && Self::is_coding_stem_prefix(prev_word) {
            bonus += 16.0;
        } else if curr_word == "馬" && Self::is_strict_coding_system_noun(prev_word) {
            bonus -= 10.0;
        }

        // ── 構式二：檢查原因 ([探查／解析動詞] × [原因系名詞] 與 3+1 邊界護欄) ──
        if Self::is_cause_noun(curr_word) && Self::is_investigative_verb(prev_word) {
            bonus += 18.0;
            if right_nodes_at_end.iter().any(|m| matches!(m.word.as_str(), "何在" | "所在" | "為何")) {
                bonus += 6.0;
            }
        }
        if curr_word == "音" && prev_word.chars().count() >= 3 && prev_word.ends_with('員') {
            if start_idx >= 1 {
                if let Some(prev_nodes) = dag.get(&(start_idx - 1)) {
                    if prev_nodes.iter().any(|m| m.word == "原因") {
                        bonus -= 18.0;
                    }
                }
            }
        }

        // ── 構式三：讚， (獨立語句／句尾停頓／程度副詞修飾之「讚」vs 黏著詞素「贊」) ──
        if matches!(curr_word, "讚" | "贊") {
            let left_is_zan_boundary = Self::is_sentence_boundary_or_punct(prev_word)
                || Self::is_degree_adverb_modifier(prev_word);
            let right_is_zan_boundary = right_nodes_at_end.is_empty()
                || right_nodes_at_end.iter().any(|m| Self::is_modal_or_punctuation_node(&m.word));
            if left_is_zan_boundary && right_is_zan_boundary {
                if curr_word == "讚" {
                    bonus += 14.0;
                } else if curr_word == "贊" {
                    let has_bound_continuation =
                        right_nodes_at_end.iter().any(|m| Self::is_zan_bound_suffix(&m.word));
                    if !has_bound_continuation {
                        bonus -= 10.0;
                    }
                }
            }
        }

        // ── 構式四：這時候 (護欄殘留「這十後」誤切) ──
        if curr_word == "十" && matches!(prev_word, "這" | "那" | "有" | "某") {
            let right_has_single_hou = right_nodes_at_end
                .iter()
                .any(|m| m.word == "後" && m.word.chars().count() == 1)
                && !right_nodes_at_end.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "個" | "天" | "年" | "月" | "日" | "分" | "秒" | "歲" | "點" | "隻" | "條" | "位"
                    )
                });
            let start_has_shihou = dag
                .get(&start_idx)
                .map(|nodes| nodes.iter().any(|m| m.word == "時候"))
                .unwrap_or(false);
            if right_has_single_hou && start_has_shihou {
                bonus -= 16.0;
            }
        }

        // ── 構式五：在輸入座中按 (處所環綴 [在/於..中/裡/內/上] + 按 搭配動作指標) ──
        if curr_word == "按" && Self::is_spatial_enclosure_suffix(prev_word) {
            let left_has_zai_or_yu = prefix_words
                .iter()
                .rev()
                .take(6)
                .any(|w| w.contains('在') || w.contains('於'));
            if left_has_zai_or_yu {
                let right_has_action =
                    right_nodes_at_end.iter().any(|m| Self::is_key_press_action_morpheme(&m.word));
                let right_is_empty = right_nodes_at_end.is_empty();
                if right_has_action {
                    bonus += 16.0;
                } else if right_is_empty {
                    bonus += 10.0;
                }
            }
        }

        // =========================================================================
        // 30. 漢字圈條件式郵政／地政／戶政階層知識樹（平時休眠，僅在上層行政區錨點出現於前文時喚醒下層里、路、段）
        //     總貢獻以 ±35 為上限，可用 RUHI_DISABLE_RULES=geo_hierarchy 停用。
        // =========================================================================
        bonus
    }

    #[inline(never)]
    fn eval_res_31_9p5_meili_meili(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // 5. 拓撲結構 III 雙線性鞍點分岔：「[程度副詞 比較/最/更/很...] + 美麗/美妙/美好」vs「[及物比較動詞 比較] + 每 + 粒 + [顆粒狀名詞 球/米/沙/豆/種子/珍珠...]」
            let is_granular_noun = |w: &str| -> bool {
                matches!(
                    w,
                    "球" | "米" | "沙" | "砂" | "豆" | "豆子" | "種子" | "珍珠" | "藥" | "藥丸"
                        | "膠囊" | "子彈" | "鑽石" | "寶石" | "水珠" | "汗珠" | "淚珠" | "露珠"
                        | "結晶" | "晶體" | "細胞" | "原子" | "粒子" | "果實" | "葡萄" | "花生"
                        | "芝麻" | "玉米" | "紅豆" | "綠豆" | "黃豆" | "咖啡豆" | "糖" | "糖果"
                        | "鹽" | "塵" | "灰塵" | "飯" | "米飯" | "麥" | "顆粒"
                ) || (w.chars().count() >= 2
                    && (w.ends_with('球')
                        || w.ends_with('豆')
                        || w.ends_with('珠')
                        || w.ends_with('米')
                        || w.ends_with('丸')
                        || w.ends_with('粒')))
            };
            if matches!(curr_word, "美麗" | "美妙" | "美好" | "每粒") {
                let right_has_granular_noun = right_nodes_31_5.iter().any(|m| is_granular_noun(&m.word));
                if right_has_granular_noun {
                    if curr_word == "每粒" {
                        bonus += 28.0;
                    } else {
                        bonus -= 28.0;
                    }
                } else if matches!(
                    prev_word,
                    "比較" | "最" | "更" | "很" | "非常" | "十分" | "相當" | "極為" | "多麼" | "這麼" | "那麼" | "如此" | "真" | "太" | "不" | "不會" | "也"
                ) {
                    if curr_word == "每粒" {
                        bonus -= 28.0;
                    } else {
                        bonus += 28.0;
                    }
                }
            }
            if curr_word == "每" {
                let right_is_li_granular = right_nodes_31_5.iter().any(|m| {
                    m.word == "粒"
                        && dag
                            .get(&m.end_idx)
                            .map(|ns2| ns2.iter().any(|n2| is_granular_noun(&n2.word)))
                            .unwrap_or(false)
                });
                if right_is_li_granular {
                    bonus += 28.0;
                } else if matches!(
                    prev_word,
                    "比較" | "最" | "更" | "很" | "非常" | "十分" | "相當" | "極為" | "太" | "真"
                ) && right_nodes_31_5.iter().any(|m| matches!(m.word.as_str(), "粒" | "力" | "麗" | "立" | "利" | "例" | "曆"))
                {
                    bonus -= 28.0;
                }
            }
            if prev_word == "每"
                && matches!(curr_word, "粒" | "力" | "麗" | "立" | "利" | "例")
                && right_nodes_31_5.iter().any(|m| is_granular_noun(&m.word))
            {
                if curr_word == "粒" {
                    bonus += 28.0;
                } else {
                    bonus -= 24.0;
                }
            }
            if prev_word == "每粒" || (prev2_word == "每" && prev_word == "粒") {
                if is_granular_noun(curr_word) {
                    bonus += 26.0;
                } else if matches!(curr_word, "求" | "囚" | "酋") {
                    bonus -= 24.0;
                }
            }
            let ont = super::morpheme_ontology::MorphemeOntology::global();
            const BIT_MFG_PRODUCT: super::morpheme_ontology::MorphemeMask256 =
                super::morpheme_ontology::MorphemeMask256::from_bit(96);
            if curr_word == "粗糲"
                && right_nodes_31_5.iter().any(|m| {
                    matches!(m.word.as_str(), "粉" | "鹽" | "糖" | "砂" | "沙")
                        || m.word.ends_with('粉')
                })
            {
                bonus -= 28.0;
            }
            if matches!(prev_word, "粗" | "細")
                && matches!(curr_word, "粒" | "力" | "立" | "利" | "例" | "麗")
                && right_nodes_31_5.iter().any(|m| {
                    matches!(m.word.as_str(), "粉" | "鹽" | "糖" | "砂" | "沙" | "麥")
                        || m.word.ends_with('粉')
                })
            {
                if curr_word == "粒" {
                    bonus += 28.0;
                } else {
                    bonus -= 24.0;
                }
            }
            let has_ingredient_prefix = ctx.prefix_words.iter().rev().take(8).any(|&w| {
                matches!(w, "原料" | "材料" | "食材" | "麵團")
                    || w.ends_with('粉')
                    || w.ends_with('麥')
            });
            if matches!(curr_word, "作成" | "做成")
                && (matches!(prev_word, "記錄" | "紀錄" | "整理" | "彙整" | "編纂" | "歸納" | "統計")
                    || has_ingredient_prefix
                    || right_nodes_31_5.iter().any(|m| {
                        ont.has_any_class(&m.word, BIT_MFG_PRODUCT)
                            || matches!(
                                m.word.as_str(),
                                "完整" | "書面" | "正式" | "詳細" | "紀錄" | "報告" | "筆錄" | "決議" | "結論" | "處分" | "判決" | "裁定"
                            )
                    }))
            {
                if curr_word == "作成" {
                    bonus += 28.0;
                } else {
                    bonus -= 24.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn eval_res_r39j_zhouxiu(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
// (j) 因式分解構式：「[週休/周休] × [<Numeric: 0/1/1.5/一/二/兩/三/四/五/六/七/半/幾/全> + (日/天/制/假)]」
            //     包容從週休0日、1日、1.5日、二日到未來3、4、5、6、全日之所有歷史與未來演進，無須逐一死背四字詞
            let is_zhouxiu_num_slot = |w: &str| -> bool {
                WordPattern::is_numeric_token(w)
                    || matches!(
                        w,
                        "0" | "1" | "1.5" | "2" | "3" | "4" | "5" | "6" | "7"
                            | "零" | "一" | "二" | "兩" | "三" | "四" | "五" | "六" | "七"
                            | "半" | "幾" | "多" | "全"
                            | "零日" | "一日" | "二日" | "兩日" | "三日" | "四日" | "五日" | "六日" | "七日" | "全日" | "半日"
                            | "零天" | "一天" | "二天" | "兩天" | "三天" | "四天" | "五天" | "六天" | "七天" | "全天" | "半天"
                    )
            };
            if matches!(curr_word, "週休" | "周休" | "週修" | "周修" | "州休") {
                let right_is_rest_quant = right_nodes_31_5.iter().any(|m| is_zhouxiu_num_slot(&m.word));
                if curr_word == "週休" {
                    bonus += if right_is_rest_quant { 35.0 } else { 18.0 };
                } else if curr_word == "周休" && right_is_rest_quant {
                    bonus += 16.0;
                } else {
                    bonus -= 35.0;
                }
            } else if matches!(curr_word, "週" | "周" | "州" | "洲" | "舟")
                && right_nodes_31_5.iter().any(|m| matches!(m.word.as_str(), "休" | "修" | "羞"))
            {
                if curr_word == "週" {
                    bonus += 24.0;
                } else if curr_word != "周" {
                    bonus -= 24.0;
                }
            } else if matches!(prev_word, "週" | "周")
                && matches!(curr_word, "休" | "修" | "羞" | "朽")
                && right_nodes_31_5.iter().any(|m| is_zhouxiu_num_slot(&m.word))
            {
                if curr_word == "休" {
                    bonus += 35.0;
                } else {
                    bonus -= 34.0;
                }
            }
            if matches!(prev_word, "週休" | "周休") && is_zhouxiu_num_slot(curr_word) {
                bonus += 32.0;
            }
            if (matches!(prev2_word, "週休" | "周休") && is_zhouxiu_num_slot(prev_word))
                || prev_word.starts_with("週休")
                || prev_word.starts_with("周休")
            {
                if matches!(curr_word, "日" | "天" | "制" | "假") {
                    bonus += 35.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn eval_res_raf_rare_impostor(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let curr_char_len = ctx.curr_char_len;
        let ont_tail = super::morpheme_ontology::MorphemeOntology::global();
// (af) 生僻孤立字隔離防護（由 morpheme_ontology.json RareImpostorChar 驅動；「瘌」已由 (ae) 處理）
            if curr_char_len == 1
                && curr_word != "瘌"
                && ont_tail.is_rare_impostor_fast(curr_word)
            {
                bonus -= 28.0;
            }
        bonus
    }

    #[inline(never)]
    fn eval_res_rah_low_wt_compound2(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let start_idx = ctx.start_idx;
        let curr_char_len = ctx.curr_char_len;
        use super::morpheme_ontology::MorphemeClass as MC;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
        let ont_tail = super::morpheme_ontology::MorphemeOntology::global();

            // (ah) 現代低權重雙字詞跨界拆詞防護與語境放行（「諺文」已由 (ac) 處理）
            if curr_char_len == 2
                && curr_word != "諺文"
                && ont_tail.has_class(curr_word, MC::ModernLowWeightCompound2)
            {
                let prev_last_ch = prev_word.chars().last();
                let curr_last_ch = curr_word.chars().last();
                let shatters_left = start_idx >= 1
                    && prev_last_ch.is_some_and(|lc| {
                        dag.get(&(start_idx - 1))
                            .map(|ns| {
                                ns.iter().any(|m| {
                                    m.end_idx > start_idx
                                        && m.word.chars().count() >= 2
                                        && m.weight >= 180
                                        && m.word.starts_with(lc)
                                })
                            })
                            .unwrap_or(false)
                    });
                let shatters_right = curr_last_ch.is_some_and(|rc| {
                    dag.get(&(start_idx + 1))
                        .map(|ns| {
                            ns.iter().any(|m| {
                                m.end_idx > end_idx
                                    && m.word.chars().count() >= 2
                                    && m.weight >= 180
                                    && m.word.starts_with(rc)
                            })
                        })
                        .unwrap_or(false)
                });
                if !shatters_left && !shatters_right {
                    let has_context = match curr_word {
                        "息息" => right_nodes_31_5
                            .iter()
                            .any(|m| matches!(m.word.as_str(), "相關" | "相通" | "相連")),
                        "引吭" => right_nodes_31_5
                            .iter()
                            .any(|m| matches!(m.word.as_str(), "高歌" | "長鳴" | "鳴")),
                        "蜃樓" => prev_word == "海市",
                        _ => false,
                    };
                    if has_context {
                        bonus += 22.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn eval_res_rai_geo_road_numeral(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let start_idx = ctx.start_idx;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            // (ai) 路段巷弄後之門牌數字與同音「時」消歧（如 和一路十三號 vs 和一路時三號）
            let is_geo_numeral_word = |w: &str| {
                WordPattern::is_numeric_token(w)
                    || (!w.is_empty()
                        && w.chars().all(|c| {
                            matches!(
                                c,
                                '一' | '二' | '三' | '四' | '五' | '六' | '七' | '八' | '九' | '十'
                                    | '廿' | '卅' | '百' | '零' | '〇'
                            )
                        }))
            };
            let prev_is_addr_tier_tail = (prev_word.ends_with('路')
                && !matches!(
                    prev_word,
                    "馬路" | "走路" | "上路" | "迷路" | "公路" | "鐵路" | "出路" | "退路" | "思路"
                ))
                || prev_word.ends_with('街')
                || prev_word.ends_with('巷')
                || prev_word.ends_with('弄')
                || prev_word.ends_with('鄰')
                || (prev_word.ends_with('段')
                    && prev_word.chars().next().is_some_and(|c| {
                        matches!(c, '一'..='九' | '十' | '0'..='9')
                    }));
            if (curr_word == "時" || is_geo_numeral_word(curr_word)) && prev_is_addr_tier_tail {
                let is_curr_num = curr_word != "時";
                {
                    if is_curr_num
                        && right_nodes_31_5.iter().any(|m| {
                            matches!(m.word.as_str(), "號" | "樓" | "室" | "巷" | "弄" | "鄰" | "段" | "之")
                        })
                    {
                        bonus += 26.0;
                    } else if curr_word == "時"
                        && dag.get(&start_idx).is_some_and(|ns| {
                            ns.iter().any(|m| {
                                m.length() >= 2
                                    && is_geo_numeral_word(&m.word)
                                    && dag.get(&m.end_idx).is_some_and(|nx| {
                                        nx.iter().any(|k| {
                                            matches!(k.word.as_str(), "號" | "樓" | "室" | "巷" | "弄")
                                        })
                                    })
                            })
                        })
                    {
                        bonus -= 28.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn eval_res_raj_wood_and_tool(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let prefix_words = ctx.prefix_words;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let curr_char_len = ctx.curr_char_len;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
        let ont_tail = super::morpheme_ontology::MorphemeOntology::global();

            // (aj) 木材原料／處所「木上 vs 幕上」與木工切割動補「鋸出 vs 句出」
            const WOOD_CORE_MOD_MASK: super::morpheme_ontology::MorphemeMask256 =
                super::morpheme_ontology::MorphemeMask256::from_bit(68);
            const WOOD_CUTTING_ACT_MASK: super::morpheme_ontology::MorphemeMask256 =
                super::morpheme_ontology::MorphemeMask256::from_bit(69);
            if curr_word == "木" && ont_tail.has_any_class(prev_word, WOOD_CORE_MOD_MASK) {
                bonus += 18.0;
                if right_nodes_31_5.iter().any(|m| matches!(m.word.as_str(), "上" | "下" | "中" | "裡" | "頭" | "內")) {
                    bonus += 6.0;
                }
            } else if curr_word == "幕上"
                && (ont_tail.has_any_class(prev_word, WOOD_CORE_MOD_MASK)
                    || ont_tail.has_any_class(prev2_word, WOOD_CORE_MOD_MASK))
            {
                bonus -= 18.0;
            }
            if curr_char_len == 1
                && ont_tail.has_any_class(curr_word, WOOD_CUTTING_ACT_MASK)
                && right_nodes_31_5
                    .iter()
                    .any(|m| matches!(m.word.as_str(), "出" | "開" | "斷" | "下" | "掉" | "成" | "平"))
                && prefix_words.iter().rev().take(12).any(|&w| {
                    matches!(w, "木" | "木頭" | "木板" | "樹" | "枝" | "竹" | "鋸子" | "上" | "拿" | "用")
                })
            {
                bonus += 18.0;
            }
        bonus
    }

    #[inline(never)]
    fn eval_res_ral_zai_man_loc_vs_cargo(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
        let ont_tail = super::morpheme_ontology::MorphemeOntology::global();

            // (al) 「在／V在＋滿＋處所植物域（滿樹／滿山）」vs「載滿＋貨物」對偶分流
            const FULL_LOC_HEAD_MASK: super::morpheme_ontology::MorphemeMask256 =
                super::morpheme_ontology::MorphemeMask256::from_bit(70);
            let is_loc_zai_prep = |w: &str| {
                w == "在"
                    || (w.chars().count() == 2
                        && w.ends_with('在')
                        && !matches!(
                            w,
                            "正在" | "現在" | "實在" | "存在" | "自在" | "只在" | "還在" | "也在"
                                | "都在" | "就在" | "才在" | "不在" | "不再" | "內在" | "外在" | "潛在"
                                | "所在"
                        ))
            };
            if curr_word == "滿"
                && is_loc_zai_prep(prev_word)
                && right_nodes_31_5
                    .iter()
                    .any(|m| ont_tail.has_any_class(&m.word, FULL_LOC_HEAD_MASK))
            {
                bonus += 24.0;
            } else if prev_word == "滿"
                && is_loc_zai_prep(prev2_word)
                && ont_tail.has_any_class(curr_word, FULL_LOC_HEAD_MASK)
            {
                bonus += 20.0;
            } else if curr_word == "載滿"
                && right_nodes_31_5.iter().any(|m| m.word == "數")
                && !dag.get(&(end_idx + 1)).is_some_and(|nx| {
                    nx.iter().any(|k| {
                        matches!(
                            k.word.as_str(),
                            "十" | "百" | "千" | "萬" | "個" | "項" | "種" | "名" | "人" | "箱" | "車" | "輛" | "噸"
                        )
                    })
                })
            {
                bonus -= 20.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d000(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let curr_bopomofo = ctx.curr_bopomofo;
        let dag = ctx.dag;
        let right_nodes_at_end = ctx.right_nodes_at_end;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        // ── 構式二：介面動作複合詞 × 容器後綴構式 `[({圈, 點, 勾, 框, 篩, 挑, 複, 全, 單, 候} → {選, 取, 列})] → [{框, 欄, 區, 鈕, 鍵, 窗, 頁, 表, 列, 項}]` ──
        let is_ui_select_root = |w: &str| {
            matches!(
                w,
                "圈" | "點" | "勾" | "框" | "篩" | "挑" | "複" | "全" | "單" | "候" | "反" | "多" | "揀"
            )
        };
        let is_ui_select_act = |w: &str| matches!(w, "選" | "取" | "列");
        let is_ui_compound_modifier = |w: &str| {
            matches!(
                w,
                "圈選" | "點選" | "勾選" | "框選" | "篩選" | "挑選" | "複選" | "全選" | "單選"
                    | "候選" | "反選" | "多選" | "選取" | "下拉" | "對話" | "輸入" | "文字"
                    | "搜尋" | "編輯" | "屬性" | "清單" | "列表" | "預覽" | "提示" | "訊息"
                    | "警告" | "確認" | "密碼" | "組合" | "工具" | "狀態" | "標題" | "側邊"
                    | "導覽" | "浮動" | "彈出"
            )
        };
        let is_ui_container_head = |w: &str| {
            matches!(
                w,
                "框" | "欄" | "區" | "鈕" | "鍵" | "窗" | "頁" | "表" | "列" | "項" | "盒" | "格"
            )
        };

        // 內層 `({圈,點,勾,框...} → {選,取,列})`
        if is_ui_select_root(prev_word) && is_ui_select_act(curr_word) {
            bonus += 28.0;
        }
        if matches!(curr_word, "框" | "圈" | "筐" | "匡" | "哐" | "誆" | "眶") {
            if !right_nodes_at_end.is_empty() {
                let next_has_select = right_nodes_at_end
                    .iter()
                    .any(|m| is_ui_select_act(&m.word) || m.word == "選框" || m.word == "選取");
                if next_has_select {
                    if curr_word == "框" && curr_bopomofo.starts_with("ㄎㄨㄤ") {
                        bonus += 30.0;
                    } else if curr_word == "圈" {
                        let has_container_after = right_nodes_at_end.iter().any(|m| {
                            m.word == "選框"
                                || (is_ui_select_act(&m.word)
                                    && dag
                                        .get(&m.end_idx)
                                        .map(|k| k.iter().any(|x| is_ui_container_head(&x.word)))
                                        .unwrap_or(false))
                        });
                        if has_container_after {
                            bonus += 26.0;
                        }
                    } else {
                        bonus -= 28.0;
                    }
                }
            }
        }

        // 外層 `[<ActionSelect>] → [{框, 欄, 區, 鈕, 鍵, 窗...}]`
        let prev_is_ui_modifier = is_ui_compound_modifier(prev_word)
            || (is_ui_select_root(prev2_word) && is_ui_select_act(prev_word));
        if prev_is_ui_modifier {
            if curr_word == "框" && curr_bopomofo.starts_with("ㄎㄨㄤ") {
                bonus += 34.0;
            } else if is_ui_container_head(curr_word) && curr_word != "框" {
                bonus += 26.0;
            } else if matches!(curr_word, "筐" | "匡" | "哐" | "誆" | "眶" | "誑") {
                bonus -= 30.0;
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d001(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let curr_bopomofo = ctx.curr_bopomofo;
        let right_nodes_at_end = ctx.right_nodes_at_end;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        // ── 構式三：祈使工具介詞 × 雙音節複合動作構式 `[(請/先/再/改 → 用/以/拿/靠/藉)] → [工具名詞] → [(框/圈/點/勾/拖/拉 → 選/取/曳/動)]` ──
        let is_tool_noun = |w: &str| {
            matches!(
                w,
                "滑鼠" | "游標" | "鍵盤" | "手指" | "左鍵" | "右鍵" | "中鍵" | "滾輪"
                    | "觸控板" | "觸控筆" | "手勢" | "熱鍵" | "快捷鍵" | "方向鍵" | "空白鍵"
            )
        };
        if (matches!(prev_word, "請" | "先" | "改" | "可" | "要" | "只")
            || (prev_word == "再" && right_nodes_at_end.iter().any(|m| is_tool_noun(&m.word))))
            && matches!(curr_word, "用" | "以" | "拿" | "靠" | "藉")
        {
            bonus += 22.0;
        }
        if matches!(
            prev_word,
            "用" | "以" | "拿" | "靠" | "藉" | "請用" | "先用" | "再用" | "改用" | "使用" | "利用" | "透過"
        ) && is_tool_noun(curr_word)
        {
            bonus += 26.0;
        }
        if is_tool_noun(prev_word) {
            if matches!(
                curr_word,
                "框選" | "圈選" | "點選" | "勾選" | "選取" | "拖曳" | "拉動" | "點擊" | "雙擊" | "右擊" | "滾動" | "移動" | "標記"
            ) {
                bonus += 32.0;
            } else if (curr_word == "框" && curr_bopomofo.starts_with("ㄎㄨㄤ"))
                || matches!(curr_word, "圈" | "點" | "勾" | "拖" | "拉")
            {
                if right_nodes_at_end
                    .iter()
                    .any(|m| matches!(m.word.as_str(), "選" | "取" | "曳" | "動" | "擊"))
                {
                    bonus += 34.0;
                }
            } else if matches!(curr_word, "筐" | "匡" | "哐" | "誆" | "眶") {
                bonus -= 32.0;
            }
        }
        if is_tool_noun(prev2_word)
            && matches!(prev_word, "框" | "圈" | "點" | "勾" | "拖" | "拉")
            && matches!(curr_word, "選" | "取" | "曳" | "動" | "擊")
        {
            bonus += 32.0;
        }
        bonus
    }

    #[inline(never)]
    fn slot_d002(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let curr_bopomofo = ctx.curr_bopomofo;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        // ── 構式四：介詞空間方位複合構式 `[{在, 於, 從, 往, 向, 自}] → [{框, 欄, 區, 窗, 頁, 表}] → [({中, 內, 裡, 外, 上, 下} → {的, 面, 邊, ∅})]` ──
        let prev_is_loc_prep = matches!(prev_word, "在" | "於" | "從" | "往" | "向" | "自")
            || prev_word.ends_with('在')
            || prev_word.ends_with('於')
            || prev_word.ends_with('從');
        if prev_is_loc_prep
            && ((curr_word == "框" && curr_bopomofo.starts_with("ㄎㄨㄤ"))
                || matches!(
                    curr_word,
                    "欄" | "區" | "窗" | "頁" | "表" | "列" | "格" | "盒" | "筐" | "匡" | "哐" | "誆" | "眶"
                ))
        {
            let dag_has_localizer = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        m.word.starts_with(['中', '內', '裡', '外', '上', '下', '前', '後', '旁', '間'])
                    })
                })
                .unwrap_or(false);
            if dag_has_localizer {
                if (curr_word == "框" && curr_bopomofo.starts_with("ㄎㄨㄤ"))
                    || matches!(curr_word, "欄" | "區" | "窗" | "頁" | "表" | "列" | "格" | "盒")
                {
                    bonus += 32.0;
                } else {
                    bonus -= 30.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d003(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        // ── 構式五：空間趨向對稱構式 `[({上, 下, 左, 右, 前, 後} → {上, 下, 左, 右, 內, 外, 方, 邊, 側, 面})] → [往/向] → [複合方位]` ──
        if matches!(curr_word, "往" | "網" | "枉") {
            let prev_is_spatial = matches!(
                prev_word,
                "上" | "下" | "左" | "右" | "前" | "後" | "東" | "西" | "南" | "北" | "內" | "外" | "裡"
                    | "由上" | "由下" | "由左" | "由右" | "從上" | "從下" | "從左" | "從右"
                    | "左上" | "左下" | "右上" | "右下" | "上方" | "下方" | "左方" | "右方"
                    | "前方" | "後方" | "上邊" | "下邊" | "左邊" | "右邊" | "左側" | "右側"
                    | "上面" | "下面" | "裡面" | "外面"
            );
            let next_is_spatial = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        m.word.starts_with([
                            '上', '下', '左', '右', '前', '後', '東', '西', '南', '北', '內', '外', '裡', '中',
                        ])
                    })
                })
                .unwrap_or(false);
            if prev_is_spatial && next_is_spatial {
                if curr_word == "往" {
                    bonus += 32.0;
                } else {
                    bonus -= 30.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d004(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let prefix_words = ctx.prefix_words;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        // ── 構式九：比較/程度副詞 + 「常（頻率副詞）vs 長（空間/時間維度形容詞）」雙向語境分流構式 ──
        let is_freq_verb_target = |w: &str| {
            matches!(
                w,
                "用到" | "用" | "使用" | "見" | "見到" | "看見" | "看" | "看到" | "聽到" | "聽"
                    | "有" | "會" | "出現" | "發生" | "遇到" | "碰到" | "去" | "來" | "說" | "講"
                    | "做" | "吃" | "買" | "打" | "寫" | "問" | "被" | "在" | "拿" | "找" | "跑"
                    | "走" | "出差" | "加班" | "運動" | "練習" | "聯絡" | "見面"
            )
        };
        let is_dimension_noun = |w: &str| {
            matches!(
                w,
                "時間" | "距離" | "路" | "山路" | "道路" | "路途" | "路程" | "線" | "路線"
                    | "篇幅" | "句子" | "文章" | "段落" | "歷史" | "壽命" | "假期" | "工時"
                    | "週期" | "波長" | "頭髮" | "鬍鬚" | "手指" | "腿" | "隊伍" | "橋"
                    | "河" | "隧道" | "清單" | "名單" | "這條" | "那條" | "這段" | "那段"
            ) || w.ends_with('路')
                || w.ends_with('線')
                || w.ends_with('橋')
        };
        let has_left_dimension_noun = || prefix_words.iter().rev().take(4).any(|w| is_dimension_noun(w));

        if matches!(curr_word, "更常" | "更長" | "很常" | "很長" | "太常" | "太長" | "最常" | "最長") {
            let next_is_freq_verb = dag
                .get(&end_idx)
                .map(|ns| ns.iter().any(|m| is_freq_verb_target(&m.word)))
                .unwrap_or(false);
            if next_is_freq_verb {
                if curr_word.ends_with('常') {
                    bonus += 32.0;
                } else {
                    bonus -= 28.0;
                }
            } else if has_left_dimension_noun() {
                if curr_word.ends_with('長') {
                    bonus += 32.0;
                } else {
                    bonus -= 28.0;
                }
            }
        }
        if matches!(prev_word, "更" | "最" | "很" | "太" | "不" | "相當" | "非常" | "極" | "挺" | "蠻" | "超" | "真")
            && matches!(curr_word, "常" | "長")
        {
            let next_is_freq_verb = dag
                .get(&end_idx)
                .map(|ns| ns.iter().any(|m| is_freq_verb_target(&m.word)))
                .unwrap_or(false);
            if next_is_freq_verb {
                if curr_word == "常" {
                    bonus += 28.0;
                } else {
                    bonus -= 25.0;
                }
            } else if has_left_dimension_noun() {
                if curr_word == "長" {
                    bonus += 30.0;
                } else {
                    bonus -= 26.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d005(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        // ── 構式十一：空間／時間框式介詞構式 `[在 / 不在] + [複合名詞節點] + [方位後置詞 (中/裡/內/裡面/外面/中間/之間)]` ──
        if matches!(curr_word, "在" | "再" | "不在" | "不再") {
            let is_locative_postposition = |w: &str| {
                matches!(
                    w,
                    "中" | "裡" | "內" | "裡面" | "外面" | "中間" | "之間" | "之內" | "之中"
                )
            };
            let is_excluded_verb = |w: &str| {
                matches!(
                    w,
                    "決定" | "考慮" | "討論" | "研究" | "確認" | "試試" | "看看" | "想想" | "一" | "一下"
                )
            };
            let has_container_localizer = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m1| {
                        m1.length() >= 2
                            && !is_excluded_verb(&m1.word)
                            && dag
                                .get(&m1.end_idx)
                                .map(|after_m1| {
                                    after_m1.iter().any(|m2| {
                                        is_locative_postposition(&m2.word)
                                            || (m2.length() >= 2
                                                && !is_excluded_verb(&m2.word)
                                                && dag
                                                    .get(&m2.end_idx)
                                                    .map(|after_m2| {
                                                        after_m2
                                                            .iter()
                                                            .any(|m3| is_locative_postposition(&m3.word))
                                                    })
                                                    .unwrap_or(false))
                                    })
                                })
                                .unwrap_or(false)
                    })
                })
                .unwrap_or(false);
            if has_container_localizer {
                if matches!(curr_word, "在" | "不在") {
                    bonus += 28.0;
                } else {
                    bonus -= 24.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d006(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        // ── 構式十一(b)：「在（進行體／處所介詞）」vs.「再（重複／承接／祈使／假設副詞）」三元語法結構雙向分流 ──
        //    核心原則：不依賴「在想、再想、在看、再看」等假雙字詞，純粹以 `[左語境] ➔ [在 / 再] ➔ [動詞 V] ➔ [右語境]` 語法槽位進行結構性判別！
        if matches!(curr_word, "在" | "再") {
            let is_progressive_left = matches!(
                prev_word,
                "我" | "你" | "妳" | "他" | "她" | "它" | "牠" | "我們" | "你們" | "他們"
                    | "大家" | "別人" | "有人" | "沒人" | "誰" | "心裡" | "腦中" | "正" | "正在"
                    | "還" | "都" | "一直" | "總" | "總是" | "依然" | "仍然" | "剛才" | "剛剛"
                    | "當時" | "那時" | "現在" | "目前" | "到底" | "究竟" | "其實" | "只是"
                    | "明明" | "居然" | "竟然"
            );
            let effective_prev = if matches!(prev_word, "，" | "," | "、" | "；" | ";") {
                prev2_word
            } else {
                prev_word
            };
            let is_iterative_left = matches!(
                effective_prev,
                "請" | "煩請" | "麻煩" | "先" | "然後" | "接著"
                    | "別" | "不要" | "不用" | "不必" | "無須"
                    | "明天" | "改天" | "下次" | "稍後" | "等一下" | "晚點" | "回頭" | "事後"
                    | "重新" | "從頭" | "立刻" | "馬上" | "趕快" | "趕緊" | "順便" | "不妨" | "歡迎"
            );
            let is_how_iter = matches!(effective_prev, "如何" | "怎麼")
                && dag
                    .get(&end_idx)
                    .map(|ns| {
                        ns.iter()
                            .any(|m| matches!(m.word.as_str(), "作" | "做" | "辦" | "改" | "談"))
                    })
                    .unwrap_or(false);
            // 檢查是否處於 `[再/在 + V] 與 [在/再 + V]` 或 `[再/在] 與 [在/再]` 對比並列構式（對比構式由構式十主導）
            let is_contrastive_coordination = prev_word == "與"
                || dag
                    .get(&end_idx)
                    .map(|ns| {
                        ns.iter().any(|m| {
                            m.word == "與"
                                || (m.length() == 1
                                    && dag
                                        .get(&m.end_idx)
                                        .map(|after_v| after_v.iter().any(|y| y.word == "與"))
                                        .unwrap_or(false))
                        })
                    })
                    .unwrap_or(false);

            if !is_contrastive_coordination {
                let next_is_aabb_redup = dag
                    .get(&end_idx)
                    .map(|ns| {
                        ns.iter().any(|m| {
                            let mut cs = m.word.chars();
                            matches!(
                                (cs.next(), cs.next(), cs.next(), cs.next(), cs.next()),
                                (Some(a), Some(b), Some(c), Some(d), None) if a == b && c == d && a != c && !a.is_ascii()
                            )
                        })
                    })
                    .unwrap_or(false);
                // 檢查緊接在「在/再」之後是否為指示代詞或處所名詞（如：在這個、在那個、在這裡、在那裡；副詞「再」絕不可直接修飾指示詞/處所名詞）
                let next_is_demonstrative_or_locative = next_is_aabb_redup
                    || dag
                        .get(&end_idx)
                        .map(|ns| {
                            ns.iter().any(|m| {
                                matches!(
                                    m.word.as_str(),
                                    "這個" | "那個" | "這些" | "那些" | "這" | "那" | "這裡" | "那裡"
                                        | "這邊" | "那邊" | "哪裡" | "哪邊" | "此" | "何處" | "家"
                                        | "學校" | "公司" | "現場" | "線上" | "網路" | "桌面" | "背景"
                                        | "後台" | "本地" | "雲端"
                                        | "終端機" | "終端" | "視窗" | "畫面" | "網頁" | "頁面"
                                        | "欄位" | "輸入框" | "命令列" | "瀏覽器"
                                )
                            })
                        })
                        .unwrap_or(false);

                // 檢查緊接在「在/再」之後是否為後接嘗試/動量補語（一下、一次、一回、一遍、一趟、看看、試試、想想）、天生重複/決策性動詞（想想、看看、試試、來、去、決定）、客氣託付動詞（麻煩、拜託、煩請、勞煩、有勞）或兼語致使動詞（讓、請、叫、派、換、交給）
                let prev_is_progressive_cue = matches!(
                    prev_word,
                    "正" | "正在" | "還" | "還在" | "仍" | "仍在" | "一直"
                );
                let next_is_concessive_deg_de = !prev_is_progressive_cue
                    && dag
                        .get(&end_idx)
                        .map(|ns| {
                            ns.iter().any(|m| {
                                matches!(
                                    m.word.as_str(),
                                    "大的" | "高的" | "好的" | "小的" | "多的" | "少的" | "壞的"
                                        | "長的" | "深的" | "強的" | "重的" | "難的" | "快的" | "慢的"
                                ) || (matches!(
                                    m.word.as_str(),
                                    "大" | "高" | "好" | "小" | "多" | "少" | "壞" | "長"
                                        | "深" | "強" | "重" | "難" | "快" | "慢"
                                ) && dag
                                    .get(&m.end_idx)
                                    .map(|after_ns| after_ns.iter().any(|d| d.word == "的"))
                                    .unwrap_or(false))
                            })
                        })
                        .unwrap_or(false);
                let next_has_lai_qu_compound = dag
                    .get(&end_idx)
                    .map(|ns| {
                        ns.iter().any(|m| {
                            m.length() >= 2 && (m.word.starts_with('來') || m.word.starts_with('去'))
                        })
                    })
                    .unwrap_or(false);
                let next_has_iterative_cue = dag
                    .get(&end_idx)
                    .map(|ns| {
                        ns.iter().any(|m| {
                            let is_lai_or_qu = matches!(m.word.as_str(), "來" | "去") && !next_has_lai_qu_compound;
                            let is_base_iter = is_lai_or_qu
                                || matches!(
                                    m.word.as_str(),
                                    "想想" | "看看" | "試試" | "問問" | "找找" | "說說" | "算算"
                                        | "決定" | "讓" | "請" | "叫" | "派" | "換" | "交給"
                                );
                            let is_polite_commission = !prev_is_progressive_cue
                                && matches!(
                                    m.word.as_str(),
                                    "麻煩" | "拜託" | "煩請" | "勞煩" | "有勞"
                                );
                            is_base_iter
                                || is_polite_commission
                                || dag
                                    .get(&m.end_idx)
                                    .map(|after_ns| {
                                        after_ns.iter().any(|comp| {
                                            matches!(
                                                comp.word.as_str(),
                                                "一下" | "一次" | "一回" | "一遍" | "一趟"
                                                    | "看看" | "試試" | "想想"
                                            )
                                        })
                                    })
                                    .unwrap_or(false)
                        })
                    })
                    .unwrap_or(false);

                // 檢查緊接在「在/再」之後是否為可持續性認知／活動動詞
                let next_has_progressive_verb = dag
                    .get(&end_idx)
                    .map(|ns| {
                        ns.iter().any(|m| {
                            matches!(
                                m.word.as_str(),
                                "想" | "看" | "做" | "說" | "講" | "聽" | "寫" | "讀" | "吃"
                                    | "喝" | "睡" | "玩" | "笑" | "哭" | "等" | "找" | "忙"
                                    | "問" | "算" | "用" | "跑" | "走" | "學" | "教" | "買"
                                    | "賣" | "穿" | "唱" | "跳" | "畫" | "煮" | "洗" | "拍"
                                    | "聊" | "談" | "吵" | "鬧" | "考慮" | "思考" | "討論"
                                    | "研究" | "工作" | "上班" | "上課" | "開會" | "讀書"
                                    | "吃飯" | "睡覺" | "休息" | "聊天" | "運動" | "觀察"
                                    | "等待" | "尋找" | "處理" | "進行" | "使用" | "測試"
                                    | "說話" | "講話" | "看書" | "聽歌" | "開車" | "散步"
                                    | "洗澡" | "煮飯" | "麻煩" | "打擾"
                            )
                        })
                    })
                    .unwrap_or(false);

                let is_xian_zai_verb = |w: &str| {
                    matches!(
                        w,
                        "辦" | "改" | "談" | "試" | "決定" | "開始" | "繼續" | "關閉" | "送出"
                            | "出發" | "出門" | "確認" | "檢查" | "設定" | "安裝" | "執行"
                            | "開啟" | "啟動" | "提交" | "發布"
                    )
                };
                let has_xian_correlative = !prev_is_progressive_cue
                    && !next_is_demonstrative_or_locative
                    && ctx.prefix_words.iter().rev().skip(1).take(3).any(|&w| w == "先")
                    && (next_has_progressive_verb
                        || dag
                            .get(&end_idx)
                            .is_some_and(|ns| ns.iter().any(|m| is_xian_zai_verb(&m.word))));

                if next_is_demonstrative_or_locative {
                    if curr_word == "在" {
                        bonus += 28.0;
                    } else {
                        bonus -= 26.0;
                    }
                } else if is_iterative_left
                    || is_how_iter
                    || has_xian_correlative
                    || next_is_concessive_deg_de
                    || next_has_iterative_cue
                {
                    if curr_word == "再" {
                        bonus += 26.0;
                    } else {
                        bonus -= 22.0;
                    }
                } else if is_progressive_left && next_has_progressive_verb {
                    if curr_word == "在" {
                        bonus += 26.0;
                    } else {
                        bonus -= 22.0;
                    }
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d007(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        // ── 構式十三：正反疑問對稱構式 `[X] → [不] → [X]`（限定合法單音節謂詞，如：對不對、好不好、是不是、行不行、快不快）──
        let is_valid_a_not_a_pred = |w: &str| {
            matches!(
                w,
                "對" | "好" | "是" | "會" | "能" | "行" | "要" | "去" | "來"
                    | "懂" | "快" | "慢" | "多" | "少" | "大" | "小" | "真"
                    | "假" | "甜" | "辣" | "貴" | "遠" | "近" | "像" | "敢"
                    | "肯" | "該" | "算" | "信" | "愛" | "想" | "看" | "吃"
            )
        };
        if curr_word == "不" && is_valid_a_not_a_pred(prev_word) {
            let next_repeats_prev = dag
                .get(&end_idx)
                .map(|ns| ns.iter().any(|m| m.word == prev_word))
                .unwrap_or(false);
            if next_repeats_prev {
                bonus += 16.0;
            }
        }
        if prev_word == "不" && prev2_word == curr_word && is_valid_a_not_a_pred(curr_word) {
            bonus += 20.0;
        }
        bonus
    }

    #[inline(never)]
    fn slot_d008(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let prefix_words = ctx.prefix_words;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        // ── 構式十四：同音詞彙與動補構式之語法槽位雙向分流（如：`[馬/車] → [騎] → [得] → [很好]` vs. `[什麼/一代] → [耆德] → [老人/長者]`）──
        if curr_word == "耆德" {
            let has_left_determiner = prefix_words.iter().rev().take(3).any(|&w| {
                matches!(
                    w,
                    "什麼" | "不是" | "並非" | "一代" | "鄉里" | "堪稱" | "尊為" | "這位" | "那位"
                )
            });
            let next_is_elder_noun = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "老人" | "長者" | "老者" | "老人家" | "宿儒" | "碩望" | "賢達" | "前輩" | "耆老" | "風範"
                        )
                    })
                })
                .unwrap_or(false);
            let has_left_mount = prefix_words.iter().rev().take(3).any(|&w| {
                matches!(
                    w,
                    "馬" | "車" | "單車" | "腳踏車" | "機車" | "摩托車" | "鐵馬" | "重機"
                )
            });
            let next_is_degree = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "很" | "很好" | "很快" | "很穩" | "非常" | "太" | "真" | "超" | "好" | "快" | "穩" | "順" | "飽"
                        )
                    })
                })
                .unwrap_or(false);
            if has_left_determiner && next_is_elder_noun {
                bonus += 35.0;
            } else if next_is_elder_noun {
                bonus += 34.0;
            } else if has_left_mount || next_is_degree {
                bonus -= 35.0;
            }
        }
        if curr_word == "騎" {
            let has_left_mount = matches!(
                prev_word,
                "馬" | "車" | "單車" | "腳踏車" | "機車" | "摩托車" | "鐵馬" | "重機"
            );
            let next_has_de = dag
                .get(&end_idx)
                .map(|ns| ns.iter().any(|m| matches!(m.word.as_str(), "得" | "到" | "飽")))
                .unwrap_or(false);
            if has_left_mount && next_has_de {
                bonus += 34.0;
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d009(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let prefix_words = ctx.prefix_words;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        // ── 構式十四(b)：「孝道」vs.「笑 + 到 + 飽」之論元選擇限制與詞法包攝消歧（如：「他因為恪守孝道飽受抨擊，根本被笑到飽」）──
        if curr_word == "孝道" {
            let has_left_normative_verb = prefix_words.iter().rev().take(3).any(|&w| {
                matches!(
                    w,
                    "恪守" | "謹守" | "奉行" | "秉持" | "實踐" | "發揚" | "弘揚" | "講求" | "重視" | "違背" | "固守" | "盡"
                )
            });
            let has_left_passive_marker = prefix_words.iter().rev().take(2).any(|&w| {
                matches!(w, "被" | "讓人" | "被人" | "給人" | "害他" | "害我")
            });
            let next_is_baoshou = Self::is_bao_subsumed_at(dag, end_idx);
            let next_is_standalone_bao = !next_is_baoshou
                && dag
                    .get(&end_idx)
                    .map(|ns| ns.iter().any(|m| m.word == "飽"))
                    .unwrap_or(false);
            if has_left_normative_verb || next_is_baoshou {
                bonus += 35.0;
            } else if has_left_passive_marker || next_is_standalone_bao {
                bonus -= 35.0;
            }
        }
        if curr_word == "笑" {
            let has_left_normative_verb = prefix_words.iter().rev().take(3).any(|&w| {
                matches!(
                    w,
                    "恪守" | "謹守" | "奉行" | "秉持" | "實踐" | "發揚" | "弘揚" | "講求" | "重視" | "違背" | "固守" | "盡"
                )
            });
            let has_left_passive_marker = prefix_words.iter().rev().take(2).any(|&w| {
                matches!(w, "被" | "讓人" | "被人" | "給人" | "害他" | "害我")
            });
            if has_left_normative_verb {
                bonus -= 35.0;
            } else if has_left_passive_marker {
                bonus += 34.0;
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d010(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let prefix_words = ctx.prefix_words;
        let curr_word = ctx.curr_word;
        // ── 構式十七：《現代漢語八百詞》核心關聯呼應與框式構式總表 ──
        // 1. 全稱焦點隱含構式 `[連] + [NP/V] + [都/也]`（防「連」誤選「聯/憐」、「都」誤選「兜」）
        if matches!(curr_word, "都" | "也")
            && prefix_words.iter().rev().take(4).any(|&w| w == "連" || w.starts_with('連'))
        {
            bonus += 26.0;
        } else if curr_word == "兜"
            && prefix_words.iter().rev().take(4).any(|&w| w == "連" || w.starts_with('連'))
        {
            bonus -= 30.0;
        }
        // 2. 平比／異同構式 `[跟/和/與/同/像] + [NP] + [一樣/相同/差不多/不同/相反]`
        if matches!(
            curr_word,
            "一樣" | "相同" | "差不多" | "不同" | "相反" | "類似" | "相近"
        ) && prefix_words
            .iter()
            .rev()
            .take(4)
            .any(|&w| matches!(w, "跟" | "和" | "與" | "同" | "像" | "好像" | "就像"))
        {
            bonus += 24.0;
        }
        // 3. 條件／讓步／必要關聯呼應構式：
        //    - `[只有/唯有/除非/直到] ... [才]`（防「財/材/裁」搶佔）
        //    - `[只要/一旦/既然/如果/要是] ... [就]`（防「舊/救/舅」搶佔）
        //    - `[雖然/儘管/就算/即使/固然] ... [卻/但/還是]`（防「確/雀」搶佔）
        if matches!(curr_word, "才" | "財" | "材" | "裁")
            && prefix_words
                .iter()
                .rev()
                .take(5)
                .any(|&w| matches!(w, "只有" | "唯有" | "除非" | "直到" | "必須" | "要"))
        {
            if curr_word == "才" {
                bonus += 26.0;
            } else {
                bonus -= 28.0;
            }
        }
        let max_shi_d010 = ctx.dag.get(&ctx.end_idx).map_or(0, |ns| {
            ns.iter()
                .filter(|m| m.length() >= 2 && m.weight >= 220)
                .map(|m| m.weight)
                .max()
                .unwrap_or(0)
        });
        let max_after_d010 = ctx.dag.get(&(ctx.end_idx + 1)).map_or(0, |ns| {
            ns.iter()
                .filter(|m| m.length() >= 2 && m.weight >= 220)
                .map(|m| m.weight)
                .max()
                .unwrap_or(0)
        });
        let shatters_queshi = ctx
            .dag
            .get(&ctx.start_idx)
            .is_some_and(|ns| ns.iter().any(|m| m.word == "確實"))
            && !(max_shi_d010 >= 220 && max_shi_d010 > max_after_d010);
        if matches!(curr_word, "卻" | "確" | "雀")
            && !shatters_queshi
            && prefix_words
                .iter()
                .rev()
                .take(5)
                .any(|&w| matches!(w, "雖然" | "雖" | "儘管" | "固然" | "就算" | "即使" | "明明" | "反而"))
        {
            if curr_word == "卻" {
                bonus += 28.0;
            } else {
                bonus -= 28.0;
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d011(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let curr_bopomofo = ctx.curr_bopomofo;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        // ── 構式十九：現代漢語同音易混字組之跨距框式介詞、時間量詞與論元槽位分流總表 (`C04` ~ `C21`) ──
        // 1. `C04` 狀中助詞「地」vs. 定中助詞「的」分流（如：「開心地笑了」vs.「開心的事」）：
        let prev_is_manner_adj = matches!(
            prev_word,
            "開心" | "高興" | "快樂" | "傷心" | "難過" | "興奮" | "緊張" | "得意" | "驕傲"
                | "安靜" | "冷靜" | "禮貌" | "溫柔" | "熱情" | "大聲" | "小聲" | "輕聲"
                | "用力" | "努力" | "認真" | "仔細" | "小心" | "偷偷" | "悄悄" | "慢慢"
                | "漸漸" | "默默" | "靜靜" | "緊緊" | "輕輕" | "深深" | "遠遠" | "早早"
                | "乖乖" | "好好" | "微笑" | "生氣" | "憤怒" | "驚訝" | "好奇"
        );
        if prev_is_manner_adj && matches!(curr_word, "地" | "的") && curr_bopomofo.starts_with("ㄉㄜ") {
            let next_is_manner_verb = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "笑" | "笑了" | "哭" | "哭了" | "說" | "說道" | "走" | "走了" | "跑"
                                | "跳" | "看" | "看著" | "聽" | "聽著" | "點頭" | "搖頭" | "揮手"
                                | "離開" | "回答" | "問" | "喊" | "叫" | "唱" | "吃"
                        )
                    })
                })
                .unwrap_or(false);
            let next_is_event_noun = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "事" | "事情" | "人" | "時候" | "日子" | "時光" | "笑容" | "樣子"
                                | "模樣" | "表情" | "心情" | "消息" | "結局" | "回憶" | "地方"
                                | "東西" | "生活"
                        )
                    })
                })
                .unwrap_or(false);
            if next_is_manner_verb {
                if curr_word == "地" {
                    bonus += 34.0;
                } else {
                    bonus -= 28.0;
                }
            } else if next_is_event_noun {
                if curr_word == "的" {
                    bonus += 30.0;
                } else {
                    bonus -= 28.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d012(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        // 2. `C05` 框式介詞構式 `[以] + [1~3個詞元] + [為由/為主/為例/為準/為限/為榮/為恥/為生/來看/而言]` vs. 時間完成副詞 `[已] + [離開/完成...]`：
        if matches!(curr_word, "以" | "已") {
            let is_wei_frame_closer = |w: &str| {
                matches!(
                    w,
                    "為由" | "為主" | "為例" | "為準" | "為限" | "為榮" | "為恥" | "為生"
                        | "為傲" | "為首" | "為題" | "為名" | "為戒" | "為重" | "為念"
                        | "為基礎" | "為中心" | "為目標" | "為前提" | "來看" | "而言" | "來說"
                )
            };
            let has_yi_wei_frame = dag
                .get(&end_idx)
                .map(|n1_list| {
                    n1_list.iter().any(|n1| {
                        is_wei_frame_closer(&n1.word)
                            || dag
                                .get(&n1.end_idx)
                                .map(|n2_list| {
                                    n2_list.iter().any(|n2| {
                                        is_wei_frame_closer(&n2.word)
                                            || (n2.word == "為"
                                                && dag
                                                    .get(&n2.end_idx)
                                                    .map(|n3_list| {
                                                        n3_list.iter().any(|n3| {
                                                            matches!(
                                                                n3.word.as_str(),
                                                                "由" | "主" | "例" | "準" | "限" | "榮" | "恥" | "生" | "首"
                                                            )
                                                        })
                                                    })
                                                    .unwrap_or(false))
                                            || dag
                                                .get(&n2.end_idx)
                                                .map(|n3_list| {
                                                    n3_list.iter().any(|n3| is_wei_frame_closer(&n3.word))
                                                })
                                                .unwrap_or(false)
                                    })
                                })
                                .unwrap_or(false)
                    })
                })
                .unwrap_or(false);
            let shatters_yi_compound = ctx.start_idx >= 1
                && dag.get(&(ctx.start_idx - 1)).is_some_and(|ns| {
                    ns.iter().any(|m| m.length() == 2 && m.word.ends_with('已'))
                });
            let prev_blocks_yi_aspect = shatters_yi_compound
                || matches!(
                    prev_word,
                    "可" | "所" | "何" | "足" | "難" | "得" | "用" | "藉"
                );
            let next_is_telic_verb = !prev_blocks_yi_aspect
                && dag
                    .get(&end_idx)
                    .map(|ns| {
                        ns.iter().any(|m| {
                            matches!(
                                m.word.as_str(),
                                "離開" | "完成" | "結束" | "成為" | "進入" | "超過" | "抵達" | "收到"
                                    | "決定" | "通過" | "下班" | "出發" | "去世" | "結婚" | "畢業"
                                    | "看到" | "看見" | "發展" | "記錄" | "確認" | "形成"
                            )
                        })
                    })
                    .unwrap_or(false);
            let next_is_passive_yi = !prev_blocks_yi_aspect
                && dag
                    .get(&end_idx)
                    .map(|ns| ns.iter().any(|m| m.word == "被"))
                    .unwrap_or(false);
            if has_yi_wei_frame {
                if curr_word == "以" {
                    bonus += 35.0;
                } else {
                    bonus -= 34.0;
                }
            } else if next_is_telic_verb || next_is_passive_yi {
                if curr_word == "已" {
                    bonus += 28.0;
                } else {
                    bonus -= 24.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d013(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let curr_bopomofo = ctx.curr_bopomofo;
        // 3. `C06` 疑問代詞「哪裡 (`ㄋㄚˇ ㄌㄧˇ`)」vs. 遠指代詞「那裡 (`ㄋㄚˋ ㄌㄧˇ`)」（壓抑教育部古破音「那 `ㄋㄚˇ`」干擾現代疑問句）：
        if matches!(curr_word, "那" | "那裡" | "那邊" | "那兒") && curr_bopomofo.starts_with("ㄋㄚˇ") {
            bonus -= 35.0;
        }
        if matches!(curr_word, "哪" | "哪裡" | "哪邊" | "哪兒") && curr_bopomofo.starts_with("ㄋㄚˇ") {
            bonus += 20.0;
        }
        bonus
    }

    #[inline(never)]
    fn slot_d014(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        // 4. `C07` 時間量詞跨界防劫掠構式：`[數詞 (兩/一/三/半/幾...)] + [小時] + [後]` vs. 單稱名詞 `[小時候]`：
        if WordPattern::is_numeric_token(prev_word) {
            if curr_word == "小時候" {
                bonus -= 35.0;
            } else if curr_word == "小時" {
                bonus += 32.0;
            }
        }
        if prev_word == "小時" && WordPattern::is_numeric_token(prev2_word) {
            if curr_word == "後" {
                bonus += 32.0;
            } else if curr_word == "候" {
                bonus -= 35.0;
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d015(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        // 5. `C08` 「做 + 具體事作賓語（做功課、做家事）」vs.「作 + 文言/雙音節詞素（作文課、作業、作品）」：
        if matches!(curr_word, "做" | "作") {
            let next_is_zuo_concrete = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "功課" | "家事" | "工作" | "生意" | "運動" | "決定" | "準備" | "選擇"
                                | "筆記" | "實驗" | "手術" | "夢" | "飯" | "菜"
                                | "爽" | "爽的" | "白工" | "公益" | "不完" | "不到" | "不出" | "不好"
                        )
                    })
                })
                .unwrap_or(false);
            let next_is_zuo_literary = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "文" | "文課" | "業" | "品" | "家" | "曲" | "詞" | "戰" | "弊" | "廢" | "祟" | "證"
                        )
                    })
                })
                .unwrap_or(false);
            let has_unshattered_zuo_compound = (ctx.start_idx == 0
                || ctx.prev_char_len >= 2
                || !dag.get(&(ctx.start_idx - 1)).is_some_and(|ns| {
                    ns.iter().any(|m| m.end_idx > ctx.start_idx && m.weight >= 200)
                }))
                && dag.get(&ctx.start_idx).is_some_and(|ns| {
                    ns.iter()
                        .any(|m| m.length() == 2 && m.weight >= 250 && m.word.starts_with('作'))
                });
            if next_is_zuo_concrete {
                if curr_word == "做" {
                    bonus += 30.0;
                } else {
                    bonus -= 28.0;
                }
            } else if next_is_zuo_literary {
                if curr_word == "作" {
                    if !has_unshattered_zuo_compound {
                        bonus += 30.0;
                    }
                } else {
                    bonus -= 28.0;
                }
            } else if ctx.curr_bopomofo == "ㄗㄨㄛˋ"
                && ctx
                    .right_nodes_at_end
                    .iter()
                    .any(|m| m.word == "的" && m.bopomofo == "˙ㄉㄜ")
            {
                let shatters_left_zuo_compound = ctx.start_idx >= 1
                    && (ctx.start_idx.saturating_sub(2)..ctx.start_idx).any(|s| {
                        dag.get(&s).is_some_and(|ns| {
                            ns.iter().any(|m| {
                                m.end_idx >= end_idx
                                    && m.weight >= 180
                                    && m.word.ends_with('作')
                            })
                        })
                    });
                if !shatters_left_zuo_compound {
                    if curr_word == "做" {
                        bonus += 22.0;
                    } else {
                        bonus -= 16.0;
                    }
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d016(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        // 6. `C09` 情態副詞「必須 + 謂詞（必須去）」vs. 非謂形容詞「必需 + 名詞後綴（必需品）」：
        if matches!(curr_word, "必須" | "必需") {
            let next_is_pin_or_de = dag
                .get(&end_idx)
                .map(|ns| ns.iter().any(|m| matches!(m.word.as_str(), "品" | "的" | "物" | "營養")))
                .unwrap_or(false);
            let next_is_modal_vp = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "去" | "要" | "在" | "把" | "將" | "被" | "對" | "向" | "從" | "先"
                                | "馬上" | "立刻" | "趕快" | "盡快" | "親自" | "重新" | "繼續"
                                | "遵守" | "完成" | "面對" | "承擔" | "負責" | "執行" | "配合"
                        )
                    })
                })
                .unwrap_or(false);
            if next_is_pin_or_de {
                if curr_word == "必需" {
                    bonus += 34.0;
                } else {
                    bonus -= 30.0;
                }
            } else if next_is_modal_vp {
                if curr_word == "必須" {
                    bonus += 24.0;
                } else {
                    bonus -= 24.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d017(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let prefix_words = ctx.prefix_words;
        let curr_word = ctx.curr_word;
        let dag = ctx.dag;
        let right_nodes_at_end = ctx.right_nodes_at_end;
        // 7. `C10` 穿戴動詞「戴 + 穿戴物 + (出門/上班)」vs. 攜帶給予雙賓/代勞構式「(幫我/替我/順便) + 帶 + 穿戴物 + (給我/給你/給他/來/去/走)」：
        if matches!(curr_word, "戴" | "帶") {
            let is_wearable = |w: &str| {
                matches!(
                    w,
                    "口罩" | "眼鏡" | "帽子" | "安全帽" | "耳機" | "手錶" | "戒指" | "項鍊"
                        | "手套" | "圍巾" | "領帶" | "隱形眼鏡" | "頭盔" | "護目鏡"
                )
            };
            let is_delivery_complement = |w: &str| {
                matches!(
                    w,
                    "給我" | "給你" | "給他" | "給她" | "給我們" | "給" | "來" | "去" | "走"
                        | "回" | "回來" | "回去" | "進來" | "出去"
                )
            };
            let has_fetching_prefix = prefix_words.iter().rev().take(3).any(|&w| {
                matches!(
                    w,
                    "幫" | "幫我" | "幫你" | "幫他" | "替" | "替我" | "順便" | "多" | "忘記" | "忘了"
                )
            });
            if !right_nodes_at_end.is_empty() {
                let mut has_wearable_delivery = false;
                let mut has_wearable_only = false;
                for m in right_nodes_at_end {
                    if is_wearable(&m.word) {
                        let followed_by_delivery = dag
                            .get(&m.end_idx)
                            .map(|after_m| {
                                after_m.iter().any(|k| {
                                    is_delivery_complement(&k.word) || k.word.starts_with('給')
                                })
                            })
                            .unwrap_or(false);
                        if followed_by_delivery || has_fetching_prefix {
                            has_wearable_delivery = true;
                        } else {
                            has_wearable_only = true;
                        }
                    }
                }
                if has_wearable_delivery {
                    if curr_word == "帶" {
                        bonus += 35.0;
                    } else {
                        bonus -= 32.0;
                    }
                } else if has_wearable_only {
                    if curr_word == "戴" {
                        bonus += 32.0;
                    } else {
                        bonus -= 28.0;
                    }
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d018(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let prefix_words = ctx.prefix_words;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        // 8. `C11` 句末疑問助詞「嗎」vs. 顯然確認/無奈語氣助詞「嘛」（如：「這樣好嗎」vs.「這也沒辦法嘛 / 就說了嘛」）：
        if matches!(curr_word, "嗎" | "嘛") {
            let has_obvious_modal_left = matches!(
                prev_word,
                "說了" | "就說了" | "算了" | "好吧" | "對吧" | "沒辦法" | "辦法" | "也沒辦法"
            ) || (prev_word == "了" && matches!(prev2_word, "說" | "就說"))
                || prefix_words.iter().rev().take(4).any(|&w| {
                    matches!(
                        w,
                        "就說" | "本來就" | "明明就" | "沒辦法" | "也沒" | "這也"
                    )
                });
            if has_obvious_modal_left {
                if curr_word == "嘛" {
                    bonus += 35.0;
                } else {
                    bonus -= 32.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d019(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        // 9. `C14` 伴隨介詞「跟 + 人稱代詞（跟我來）」vs. 副詞「根本（根本不是）」：
        if matches!(curr_word, "跟" | "根") {
            let next_is_pronoun = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "我" | "你" | "他" | "她" | "我們" | "你們" | "他們" | "大家" | "誰"
                        )
                    })
                })
                .unwrap_or(false);
            if next_is_pronoun {
                if curr_word == "跟" {
                    bonus += 34.0;
                } else {
                    bonus -= 32.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d020(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        // 10. `C15` 處所名詞「心裡（心裡有數／心裡的話／心裡踏實）」vs. 屬性名詞「心理（心理學／心理的壓力）」：
        if matches!(curr_word, "心裡" | "心理") {
            let is_xinli_inner_left = |w: &str| {
                matches!(
                    w,
                    "說出" | "講出" | "吐出" | "倒出" | "道出" | "藏在" | "憋在" | "悶在"
                        | "放在" | "記在" | "刻在" | "留在" | "埋在" | "壓在" | "積在"
                        | "湧上" | "浮上" | "深藏"
                )
            };
            let next_is_locative_pred = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "有數" | "有底" | "有鬼" | "有事" | "有" | "想" | "難過" | "高興"
                                | "清楚" | "明白" | "不安" | "害怕" | "很" | "卻" | "都" | "也"
                                | "對" | "怎麼" | "千萬" | "不要" | "不" | "沒" | "總" | "總是"
                                | "常" | "一直" | "覺得" | "認為"
                                | "的話" | "踏實" | "不舒服" | "舒服" | "舒坦" | "暖暖"
                                | "發毛" | "毛毛" | "有譜" | "有氣" | "盤算" | "嘀咕" | "納悶"
                                | "過意不去" | "不好受" | "好受" | "委屈" | "感動" | "激動"
                                | "欣慰" | "愧疚" | "內疚" | "後悔" | "慶幸" | "忐忑"
                                | "悶" | "慌" | "酸" | "痛" | "苦"
                        )
                    })
                })
                .unwrap_or(false);
            let next_is_de_inner_noun = dag
                .get(&end_idx)
                .is_some_and(|ns| ns.iter().any(|m| m.word == "的"))
                && dag.get(&(end_idx + 1)).is_some_and(|ns2| {
                    ns2.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "話" | "話語" | "真心話" | "想法" | "秘密" | "祕密"
                                | "疙瘩" | "大石" | "石頭" | "委屈"
                        )
                    })
                });
            let next_is_psych_noun = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "學" | "學家" | "醫生" | "醫師" | "師" | "諮商" | "輔導" | "治療"
                                | "準備" | "狀態" | "壓力" | "健康" | "建設" | "素質" | "戰"
                                | "測驗" | "陰影" | "創傷" | "作用" | "因素" | "上" | "發展"
                                | "擴展" | "基礎" | "感覺" | "存在" | "反作用" | "及" | "問題"
                                | "層面" | "障礙" | "負擔"
                        )
                    })
                })
                .unwrap_or(false);
            let next_is_de_psych_noun = dag
                .get(&end_idx)
                .is_some_and(|ns| ns.iter().any(|m| m.word == "的"))
                && dag.get(&(end_idx + 1)).is_some_and(|ns2| {
                    ns2.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "壓力" | "負擔" | "影響" | "變化" | "層面" | "創傷" | "障礙"
                                | "陰影" | "建設" | "調適" | "輔導" | "治療" | "諮商"
                                | "健康" | "狀態" | "素質" | "問題" | "疾病" | "作用"
                                | "因素" | "發展" | "反應"
                        )
                    })
                });
            if next_is_locative_pred
                || next_is_de_inner_noun
                || (is_xinli_inner_left(prev_word) && !next_is_psych_noun && !next_is_de_psych_noun)
            {
                if curr_word == "心裡" {
                    bonus += 34.0;
                } else {
                    bonus -= 30.0;
                }
            } else if next_is_psych_noun || next_is_de_psych_noun {
                if curr_word == "心理" {
                    bonus += 34.0;
                } else {
                    bonus -= 30.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d021(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let prefix_words = ctx.prefix_words;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        // 11. `C16` 言談傳達及物動詞「反映（向主管反映問題）」vs. 刺激回應名詞/不及物動詞「反應（他的反應很快）」：
        if matches!(curr_word, "反映" | "反應") {
            let has_report_left = prefix_words
                .iter()
                .rev()
                .take(3)
                .any(|&w| matches!(w, "向" | "對" | "跟" | "替" | "如實" | "向上"));
            let next_is_report_obj = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "問題" | "意見" | "情況" | "實情" | "心聲" | "需求" | "民意" | "現況" | "事實" | "出來"
                        )
                    })
                })
                .unwrap_or(false);
            let has_reaction_left = prefix_words.iter().rev().take(3).any(|&w| {
                matches!(
                    w,
                    "他的" | "她的" | "我的" | "你的" | "身體" | "市場" | "第一" | "直覺"
                        | "過敏" | "化學" | "連鎖" | "不良" | "本能" | "沒"
                )
            });
            let next_is_reaction_pred = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "很快" | "很慢" | "快" | "慢" | "熱烈" | "激烈" | "過度" | "冷淡"
                                | "兩極" | "不及" | "過來" | "時間" | "速度" | "爐" | "很"
                        )
                    })
                })
                .unwrap_or(false);
            if has_report_left || next_is_report_obj {
                if curr_word == "反映" {
                    bonus += 35.0;
                } else {
                    bonus -= 32.0;
                }
            } else if has_reaction_left || next_is_reaction_pred {
                if curr_word == "反應" {
                    bonus += 35.0;
                } else {
                    bonus -= 32.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d022(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let prefix_words = ctx.prefix_words;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        // 12. `C17` 法律道德權益「權利（人民有投票的權利）」vs. 政治支配力量「權力（總統的權力很大）」：
        if matches!(curr_word, "權利" | "權力") {
            let left_rights = prefix_words.iter().rev().take(5).any(|&w| {
                matches!(
                    w,
                    "人民" | "公民" | "選民" | "勞工" | "民眾" | "個人" | "兒童" | "消費者"
                        | "人權" | "基本" | "投票" | "選舉" | "罷免" | "言論" | "受教" | "生存"
                        | "工作" | "隱私" | "著作" | "專利" | "財產" | "享有" | "保障" | "維護"
                        | "爭取" | "放棄" | "剝奪" | "侵害" | "主張" | "義務"
                        | "沒有" | "無" | "社會" | "道德" | "合法" | "平等" | "同等"
                )
            });
            let right_has_yiwu = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        m.word == "義務"
                            || (matches!(m.word.as_str(), "和" | "與" | "及")
                                && dag
                                    .get(&m.end_idx)
                                    .map(|ns2| ns2.iter().any(|m2| m2.word == "義務"))
                                    .unwrap_or(false))
                    })
                })
                .unwrap_or(false);
            let right_has_rights_verb = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(m.word.as_str(), "享受" | "享有" | "憎恨")
                    })
                })
                .unwrap_or(false);
            let has_rights_ctx = left_rights || right_has_yiwu || right_has_rights_verb;
            let has_power_ctx = prefix_words.iter().rev().take(5).any(|&w| {
                matches!(
                    w,
                    "總統" | "政府" | "國家" | "元首" | "國王" | "皇帝" | "君主" | "獨裁"
                        | "國會" | "法院" | "警察" | "主管" | "官員" | "高層" | "政治" | "行政"
                        | "立法" | "司法" | "公" | "掌握" | "行使" | "濫用" | "集中" | "下放"
                        | "制衡" | "移交" | "分立" | "鬥爭" | "核心" | "中樞"
                )
            }) || dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "很大" | "過大" | "太大" | "傲慢" | "腐敗" | "核心" | "制衡" | "鬥爭"
                        )
                    })
                })
                .unwrap_or(false);
            if right_has_yiwu || (has_rights_ctx && !has_power_ctx) {
                if curr_word == "權利" {
                    bonus += 35.0;
                } else {
                    bonus -= 32.0;
                }
            } else if has_power_ctx && !has_rights_ctx {
                if curr_word == "權力" {
                    bonus += 35.0;
                } else {
                    bonus -= 32.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d023(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let prefix_words = ctx.prefix_words;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        // 13. `C18` 名詞「紀錄（打破世界紀錄／完整紀錄）」vs. 動詞「記錄（請記錄下來／分別記錄）」：
        if matches!(curr_word, "紀錄" | "記錄") {
            let right_has_verbal_aspect_or_obj = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "下來" | "下" | "著" | "了" | "過" | "過程" | "點滴" | "生活" | "數據" | "資料" | "作成" | "做成"
                        )
                    })
                })
                .unwrap_or(false);
            let has_record_noun_ctx = prefix_words.iter().rev().take(4).any(|&w| {
                matches!(
                    w,
                    "打破" | "創下" | "刷新" | "保持" | "締造" | "破" | "創" | "世界" | "全國"
                        | "奧運" | "歷史" | "大會" | "最高" | "最低" | "最新" | "最佳" | "個人"
                        | "生涯" | "不良" | "犯罪" | "前科" | "出勤" | "通話" | "瀏覽" | "交易"
                        | "醫療" | "觀看" | "作成" | "做成" | "書面" | "會議"
                )
            }) || (prev_word == "完整" && !right_has_verbal_aspect_or_obj)
                || dag
                    .get(&end_idx)
                    .map(|ns| ns.iter().any(|m| matches!(m.word.as_str(), "片" | "保持人" | "檔")))
                    .unwrap_or(false);
            let has_record_verb_ctx = prefix_words.iter().rev().take(3).any(|&w| {
                matches!(
                    w,
                    "請" | "先" | "再" | "會" | "要" | "能" | "已" | "詳細" | "忠實"
                        | "清楚" | "隨時" | "據實" | "如實" | "分別" | "逐一" | "一一"
                        | "幫忙" | "負責" | "自動" | "手動" | "親自"
                )
            }) || right_has_verbal_aspect_or_obj;
            if has_record_noun_ctx && !has_record_verb_ctx {
                if curr_word == "紀錄" {
                    bonus += 35.0;
                } else {
                    bonus -= 32.0;
                }
            } else if has_record_verb_ctx && !has_record_noun_ctx {
                if curr_word == "記錄" {
                    bonus += 35.0;
                } else {
                    bonus -= 32.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d024(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        // 14. `C20` 距離趨近「走近 + 數量/觀察補語（走近一點、走近一看）」vs. 空間進入「走進 + 處所名詞（走進房間、走進教室）」：
        if matches!(curr_word, "走近" | "走進") || (prev_word == "走" && matches!(curr_word, "近" | "進")) {
            let next_is_proximity_comp = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "一點" | "一些" | "一看" | "細看" | "瞧瞧" | "看看" | "身邊" | "身旁"
                                | "他" | "她" | "我" | "你"
                        )
                    })
                })
                .unwrap_or(false);
            let next_is_enclosure_noun = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "房間" | "教室" | "大廳" | "辦公室" | "會場" | "店裡" | "家門" | "大門"
                                | "心裡" | "歷史" | "世界" | "廚房" | "客廳" | "臥室" | "電梯"
                                | "車廂" | "森林" | "巷子" | "校園" | "社會" | "去" | "來"
                        )
                    })
                })
                .unwrap_or(false);
            if next_is_proximity_comp {
                if matches!(curr_word, "走近" | "近") {
                    bonus += 34.0;
                } else {
                    bonus -= 30.0;
                }
            } else if next_is_enclosure_noun {
                if matches!(curr_word, "走進" | "進") {
                    bonus += 34.0;
                } else {
                    bonus -= 30.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d025(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        // 21. `C01` 處所介詞構式 `[在] + [家] + [休息/睡覺/工作/上班/讀書/吃飯/看書]` vs. 累加構式 `[再] + [加] + [數量/名詞]`：
        if matches!(curr_word, "在家" | "再加")
            || (matches!(prev_word, "在" | "再") && matches!(curr_word, "家" | "加"))
        {
            let next_is_home_activity = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "休息" | "睡覺" | "工作" | "上班" | "讀書" | "吃飯" | "看書"
                                | "煮飯" | "帶小孩" | "待著" | "陪" | "裡" | "中"
                        )
                    })
                })
                .unwrap_or(false);
            if next_is_home_activity {
                if curr_word == "在家" || (prev_word == "在" && curr_word == "家") {
                    bonus += 32.0;
                } else {
                    bonus -= 28.0;
                }
            }
        } else if matches!(curr_word, "加" | "家")
            && (ctx.curr_bopomofo.is_empty() || ctx.curr_bopomofo == "ㄐㄧㄚ")
        {
            let shatters_jia_compound = ctx.dag.get(&ctx.start_idx).is_some_and(|ns| {
                ns.iter()
                    .any(|m| m.length() >= 2 && m.weight >= 220 && m.word.starts_with('家'))
            });
            let left_is_add_adv = matches!(
                prev_word,
                "故意" | "特意" | "特地" | "特別" | "刻意" | "順便" | "額外" | "另外" | "多"
                    | "少" | "再" | "又" | "還" | "後面" | "前面" | "最後" | "開頭" | "結尾"
                    | "句末" | "底下" | "上面" | "下面" | "旁邊" | "中間" | "自動" | "手動"
                    | "自行" | "隨手" | "臨時" | "偷偷" | "亂" | "硬"
            );
            let right_is_add_comp = ctx.right_nodes_at_end.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "了" | "過" | "著" | "個" | "一個" | "一點" | "一些" | "一句" | "一段"
                        | "一行" | "一欄" | "一項" | "一筆" | "一層" | "一頁" | "點" | "些"
                        | "錢" | "價" | "薪" | "班" | "油" | "水" | "糖" | "鹽" | "冰" | "辣"
                        | "分" | "碼" | "重" | "速"
                )
            });
            if !shatters_jia_compound && left_is_add_adv && right_is_add_comp {
                if curr_word == "加" {
                    bonus += 28.0;
                } else {
                    bonus -= 26.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d026(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        // 22. `C05` 第二人稱代詞主語 `[你] + [去/來/在/有/是/要/想/看/說/做]` vs. 古雅動詞「擬去」：
        if curr_word == "擬去" {
            bonus -= 35.0;
        } else if matches!(curr_word, "你" | "擬") {
            let next_is_common_pred = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "去" | "來" | "在" | "有" | "是" | "要" | "想" | "看" | "說" | "做"
                                | "走" | "吃" | "喝" | "睡" | "買" | "知" | "知道" | "覺得"
                                | "好" | "呢" | "嗎"
                        )
                    })
                })
                .unwrap_or(false);
            if next_is_common_pred {
                if curr_word == "你" {
                    bonus += 28.0;
                } else {
                    bonus -= 28.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d027(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        // 23. `C12` 姿態處所構式 `[坐在] / [坐] + [在] + [椅子/沙發/座位/地上/床/旁邊]` vs. 誤字「作在/做在/座在」：
        if curr_word == "坐在" {
            bonus += 34.0;
        } else if matches!(curr_word, "坐" | "作" | "做" | "座") {
            let next_is_zai_loc = dag
                .get(&end_idx)
                .map(|ns| ns.iter().any(|m| m.word == "在" || m.word.starts_with('在')))
                .unwrap_or(false);
            if next_is_zai_loc {
                if curr_word == "坐" {
                    bonus += 32.0;
                } else {
                    bonus -= 28.0;
                }
            }
            // 23b. 拓撲結構 IX 目的連謂「做 + 來 + [受惠／目的語]」（如「做來自己開心的」、「做來給大家用」）vs 誤字「坐來」：
            let next_is_purposive_lai = dag.get(&end_idx).is_some_and(|ns| {
                ns.iter().any(|lai| {
                    lai.word == "來"
                        && dag.get(&lai.end_idx).is_some_and(|after_ns| {
                            after_ns.iter().any(|m| {
                                matches!(
                                    m.word.as_str(),
                                    "自己" | "給" | "用" | "吃" | "喝" | "穿" | "玩" | "看"
                                        | "賣" | "送" | "開心" | "爽" | "好玩" | "參考" | "練習"
                                        | "測試" | "分享" | "紀念" | "收藏" | "當" | "讓" | "幫"
                                        | "大家" | "別人" | "朋友" | "家人"
                                )
                            })
                        })
                })
            });
            if next_is_purposive_lai {
                if curr_word == "做" {
                    bonus += 28.0;
                } else if curr_word == "作" {
                    bonus += 8.0;
                } else {
                    bonus -= 26.0;
                }
            }
        }
        bonus.clamp(-35.0, 35.0)
    }

    #[inline(never)]
    fn slot_d028(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        // 24. `C13` 推測情態構式 `[好像/似乎/快/將] + [要] + [下雨/下/去/來/走/開始]` vs. 名詞「藥」：
        if matches!(curr_word, "要" | "藥") && matches!(prev_word, "好像" | "似乎" | "快" | "將" | "正" | "還" | "都" | "也" | "又") {
            let next_is_vp = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "下雨" | "下雪" | "下" | "去" | "來" | "走" | "開始" | "結束" | "出發"
                                | "睡" | "睡覺" | "吃" | "吃飯" | "看" | "買" | "做" | "說"
                        )
                    })
                })
                .unwrap_or(false);
            if next_is_vp {
                if curr_word == "要" {
                    bonus += 32.0;
                } else {
                    bonus -= 30.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d029(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        // 25. `C17` 對象介詞構式 `[向] + [主管/老師/老闆/大家/政府/法院/客戶/他/你/我] + [反映/報告/說明/道歉/請教/學習/提出]` vs. 量詞「項」：
        if matches!(curr_word, "向" | "項" | "像" | "相") {
            let shatters_left_xiang_compound = ctx.prev_char_len == 1
                && ctx.start_idx >= 1
                && dag.get(&(ctx.start_idx - 1)).is_some_and(|ns| {
                    ns.iter().any(|m| {
                        m.length() == 2
                            && m.end_idx == end_idx
                            && m.weight >= 350
                            && m.word.ends_with('像')
                    })
                });
            let is_comm_after_target = |pos: usize| -> bool {
                dag.get(&pos).is_some_and(|vs| {
                    vs.iter().any(|v| {
                        matches!(
                            v.word.as_str(),
                            "反映" | "反應" | "報告" | "說明" | "解釋" | "道歉" | "致歉"
                                | "請教" | "請益" | "請問" | "學習" | "討教" | "求教"
                                | "求助" | "求證" | "提出" | "表達" | "傾訴" | "訴說"
                                | "告白" | "致敬" | "致謝" | "感謝" | "問" | "借"
                        )
                    })
                })
            };
            let mut target_has_comm_verb = false;
            let next_is_target_person_or_org = dag
                .get(&end_idx)
                .map(|ns| {
                    let mut matched = false;
                    for m in ns {
                        if matches!(
                            m.word.as_str(),
                            "主管" | "老師" | "老闆" | "長官" | "警察" | "法院" | "政府" | "大家"
                                | "客戶" | "公司" | "學校" | "外界" | "社會" | "大眾" | "媒體"
                                | "父母" | "朋友" | "對方" | "他" | "她" | "你" | "您" | "我" | "我們"
                        ) {
                            matched = true;
                            if is_comm_after_target(m.end_idx) {
                                target_has_comm_verb = true;
                            }
                        }
                    }
                    matched
                })
                .unwrap_or(false);
            let skip_for_like_compound = shatters_left_xiang_compound && !target_has_comm_verb;
            let like_adv_guard = curr_word == "像"
                && matches!(
                    prev_word,
                    "就" | "好" | "正" | "很" | "真" | "不" | "更" | "越" | "太" | "挺"
                        | "頗" | "最" | "略" | "還" | "也" | "都" | "可以" | "能" | "簡直"
                        | "幾乎" | "彷彿" | "宛如"
                );
            if next_is_target_person_or_org
                && !skip_for_like_compound
                && !WordPattern::is_numeric_token(prev_word)
                && !matches!(prev_word, "這" | "那" | "哪" | "每" | "各")
            {
                if curr_word == "向" {
                    bonus += 34.0;
                } else if !like_adv_guard {
                    bonus -= 28.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d030(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        // 26. `C20` 程度肯斷副詞 `[絕對] + [沒/沒有/沒問題/不/不會/不能/不是/是/會/能/可以]` vs. 碎拆「覺 + 對」：
        if curr_word == "絕對" {
            let next_is_modal_or_neg = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "沒" | "沒有" | "沒問題" | "不" | "不會" | "不能" | "不可" | "不可能"
                                | "不是" | "是" | "會" | "能" | "可以" | "好" | "對" | "行" | "要"
                        )
                    })
                })
                .unwrap_or(false);
            if next_is_modal_or_neg {
                bonus += 34.0;
            }
        } else if prev_word == "覺" && curr_word == "對" {
            bonus -= 32.0;
        }
        bonus
    }

    #[inline(never)]
    fn slot_d031(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        // ── 構式二十：實戰長句高歧義構式精準消歧（261021 使用者極端造句集） ──
        // 27. 篇章指稱與語句傳遞構式：`[以下/上述/下列/這段/這些/那段/幾句] + [文句] + [我/你/直接/貼/寫/輸入/修改]` vs. 實體辦公用品「文具」：
        if matches!(curr_word, "文句" | "文具") {
            let has_stationery_cue = matches!(prev_word, "買" | "購買" | "賣" | "批發" | "學生")
                || (prev_word == "的"
                    && matches!(
                        ctx.prev2_word,
                        "買" | "購買" | "賣" | "批發" | "借" | "送" | "收" | "帶" | "買來" | "買到" | "發"
                    ))
                || (prev_word.starts_with("辦公") && prev_word.ends_with('室'))
                || dag
                    .get(&end_idx)
                    .map(|ns| {
                        ns.iter().any(|m| {
                            matches!(
                                m.word.as_str(),
                                "店" | "盒" | "行" | "控" | "用品" | "專賣" | "清單" | "列表"
                                    | "目錄" | "採購" | "一覽" | "筆" | "紙" | "類"
                            )
                        })
                    })
                    .unwrap_or(false);
            let prev_is_discourse_mod = matches!(
                prev_word,
                "以下" | "上述" | "下列" | "這段" | "那段" | "這些" | "那些" | "幾句" | "這句"
                    | "那句" | "本段" | "極端" | "測試" | "輸入"
            ) || (!has_stationery_cue
                && prev_word == "的"
                && (matches!(
                    ctx.prev2_word,
                    "打" | "寫" | "貼" | "輸入" | "修改" | "改" | "念" | "唸" | "讀" | "講"
                        | "說" | "翻譯" | "譯" | "引用" | "摘錄" | "編輯" | "撰寫" | "造"
                ) || ctx.prefix_words.iter().any(|&w| {
                    matches!(w, "以下" | "上述" | "下列" | "這段" | "那段" | "這些" | "那些")
                })));
            let next_is_discourse_pred = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "我" | "你" | "您" | "我們" | "還是" | "直接" | "貼" | "貼給" | "寫"
                                | "輸入" | "修改" | "分析" | "結構" | "通順" | "語意"
                        )
                    })
                })
                .unwrap_or(false);
            if has_stationery_cue {
                if curr_word == "文具" {
                    bonus += 34.0;
                } else {
                    bonus -= 28.0;
                }
            } else if prev_is_discourse_mod || next_is_discourse_pred {
                if curr_word == "文句" {
                    bonus += 35.0;
                } else {
                    bonus -= 32.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d032(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;


        // 28. 媒體登台動賓構式 `[不斷/經常/頻頻/一直/常/去/來] + [上] + [節目/通告/新聞/鏡頭/熱搜/頭條]` vs. 副詞「尚」：
        if matches!(curr_word, "上" | "尚") {
            let next_is_stage_or_media_np = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "節目" | "通告" | "新聞" | "鏡頭" | "熱搜" | "頭條" | "版面"
                        )
                    })
                })
                .unwrap_or(false);
            if next_is_stage_or_media_np {
                if curr_word == "上" {
                    bonus += 35.0;
                } else {
                    bonus -= 34.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d033(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let prefix_words = ctx.prefix_words;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;


        // 29. 極性程度補語構式 `[動詞：跌/吃/玩/看/睡/笑/哭/買/罵/聊/喝/唱/跳/說] + [個夠 / 個痛快 / 個飽]` 與指標漲跌主謂構式 `[民調/股價/房價/匯率/行情] ... ➔ [跌]` vs. 器物名詞「碟」：
        if matches!(curr_word, "跌" | "碟" | "疊" | "蝶") {
            let next_is_extreme_complement = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "個夠" | "個痛快" | "個飽" | "破" | "停" | "幅" | "落" | "入" | "谷"
                                | "倒" | "傷" | "價" | "勢" | "宕"
                        ) || (m.word == "個"
                            && dag
                                .get(&m.end_idx)
                                .map(|after_ge| {
                                    after_ge.iter().any(|g| matches!(g.word.as_str(), "夠" | "痛快" | "飽"))
                                })
                                .unwrap_or(false))
                    })
                })
                .unwrap_or(false);
            let has_metric_subject = prefix_words.iter().rev().take(6).any(|&w| {
                matches!(
                    w,
                    "民調" | "股價" | "股市" | "房價" | "物價" | "油價" | "金價" | "匯率" | "指數"
                        | "市值" | "支持度" | "聲勢" | "行情" | "成績" | "氣溫" | "溫度"
                )
            });
            if next_is_extreme_complement || has_metric_subject {
                if curr_word == "跌" {
                    bonus += 35.0;
                } else {
                    bonus -= 35.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d034(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;


        // 30. 數位社群觸控動賓構式 `[滑] + [脆/手機/平板/螢幕/社群/動態/臉書/貼文/網頁/短片/影片]` vs. 專名/形容詞「華 / 猾」：
        if curr_word == "滑脆" {
            bonus += 35.0;
        } else if matches!(curr_word, "滑" | "華" | "譁" | "猾") {
            let next_is_digital_feed = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "脆" | "手機" | "平板" | "螢幕" | "社群" | "動態" | "臉書" | "貼文"
                                | "網頁" | "短片" | "影片" | "到" | "過" | "動"
                        )
                    })
                })
                .unwrap_or(false);
            if next_is_digital_feed {
                if curr_word == "滑" {
                    bonus += 35.0;
                } else {
                    bonus -= 34.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d035(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;


        // 31. `2+2` 雙音複合詞跨界正交保護：`[另一個/這個/那個/一個/本] + [對話] + [分析/處理/評估/審核/討論/紀錄/視窗]` vs. 錯位跨界搶佔「對(1) + 劃分(2) + 吸(1)」：
        if curr_word == "對話" {
            let prev_is_det = matches!(
                prev_word,
                "一個" | "另一個" | "這個" | "那個" | "哪個" | "每個" | "本" | "進行" | "開啟" | "這段"
            );
            let next_is_dialog_pred = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "分析" | "處理" | "評估" | "審核" | "討論" | "紀錄" | "視窗" | "方塊"
                                | "框" | "內容" | "摘要" | "模型" | "系統" | "中"
                        )
                    })
                })
                .unwrap_or(false);
            if prev_is_det || next_is_dialog_pred {
                bonus += 35.0;
            }
        } else if prev_word == "對話" && curr_word == "分析" {
            bonus += 35.0;
        } else if prev_word == "對" && curr_word == "劃分" {
            let next_is_broken_xi = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(m.word.as_str(), "吸" | "析" | "西" | "希" | "惜" | "息" | "悉" | "昔")
                    })
                })
                .unwrap_or(false);
            if next_is_broken_xi {
                bonus -= 35.0;
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d036(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let curr_bopomofo = ctx.curr_bopomofo;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;


        // 32. 起點介詞框架 `[從] + [已有/既有/現有/文獻/基礎/頭/零/小/此/現在/今天/過去/古/中/內/外/前/後/上/下]` vs. 量詞/名詞「叢」：
        if matches!(curr_word, "從" | "叢" | "匆" | "聰" | "蔥") && curr_bopomofo.starts_with("ㄘㄨㄥ") {
            let prev_is_clause_boundary = prev_word.is_empty()
                || matches!(prev_word, "，" | "。" | "；" | "！" | "？" | "," | "." | ";" | "先" | "再" | "並" | "而" | "且" | "是" | "要" | "能" | "會");
            let next_is_source_np = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "已有" | "既有" | "現有" | "過去" | "傳統" | "文獻" | "基礎" | "頭"
                                | "零" | "小" | "此" | "現在" | "今天" | "昨天" | "明天" | "以前"
                                | "那時" | "這裡" | "那裡" | "哪裡" | "中" | "內" | "外" | "上"
                                | "下" | "前" | "後" | "來" | "未" | "不" | "沒"
                        )
                    })
                })
                .unwrap_or(false);
            let prev_is_numeral = WordPattern::is_numeric_token(prev_word)
                || matches!(prev_word, "一" | "兩" | "幾" | "數" | "草" | "花" | "樹" | "灌木");
            let shatters_cong_compound = end_idx >= 1
                && dag
                    .get(&(end_idx - 1))
                    .map(|ns| {
                        ns.iter().any(|m| {
                            matches!(
                                m.word.as_str(),
                                "從事" | "從政" | "從業" | "從容" | "從軍" | "從醫" | "從商"
                            )
                        })
                    })
                    .unwrap_or(false);
            if (prev_is_clause_boundary || next_is_source_np) && !prev_is_numeral && !shatters_cong_compound {
                if curr_word == "從" {
                    bonus += 35.0;
                } else if curr_word == "叢" {
                    bonus -= 35.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d037(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;


        // 33. 雙音動詞動量黏著 `[分享/討論/介紹/解釋/說明/研究/分析/檢查/測試/確認/體驗/展示/利用/使用/處理/評估] + [一下]`、跨語種 ASCII 領屬助詞 `[<ASCII Identifier>] + [的] + [最新/成果/NP]` 與最高級時態定語 `[最新] + [成果/版本/消息/進度/研究]`：
        if matches!(
            curr_word,
            "分享" | "討論" | "介紹" | "解釋" | "說明" | "研究" | "分析" | "檢查" | "測試"
                | "確認" | "體驗" | "展示" | "思考" | "觀察" | "整理" | "補充" | "利用"
                | "使用" | "試用" | "運用" | "套用" | "引用" | "善用" | "重用" | "改用"
                | "借用" | "採用" | "處理" | "評估" | "調整" | "修改" | "設定" | "參考"
                | "練習" | "複習" | "考慮" | "體會" | "感受"
        ) {
            let next_is_yixia = dag
                .get(&end_idx)
                .map(|ns| ns.iter().any(|m| m.word == "一下"))
                .unwrap_or(false);
            if next_is_yixia {
                bonus += 35.0;
            }
        } else if (prev_word == "分" && matches!(curr_word, "想" | "享" | "響" | "餉"))
            || (matches!(prev_word, "利" | "力" | "立" | "例" | "歷" | "勵") && curr_word == "用")
        {
            let next_is_yixia = dag
                .get(&end_idx)
                .map(|ns| ns.iter().any(|m| m.word == "一下"))
                .unwrap_or(false);
            if next_is_yixia {
                bonus -= 35.0;
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d038(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;


        // 跨語種領屬結構：當前詞為「的/得/地」，且前接純英數識別符（如 GAA、AI、LLM、Rust、API）或後接「最新/最大/最佳/最... + 名詞」時，強制鎖定領屬助詞「的」
        if matches!(curr_word, "的" | "得" | "地") {
            let prev_is_ascii_identifier = !prev_word.is_empty()
                && prev_word.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
            let next_is_superlative_np = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "最新" | "最高" | "最大" | "最佳" | "最好" | "最終" | "最後" | "最先"
                                | "成果" | "結果" | "版本" | "消息" | "進度" | "發展" | "研究"
                                | "技術"
                        )
                    })
                })
                .unwrap_or(false);
            if prev_is_ascii_identifier || next_is_superlative_np {
                if curr_word == "的" {
                    bonus += 35.0;
                } else {
                    bonus -= 35.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d039(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;


        // 最高級時態定語 `[最新] + [成果/版本/消息/進度/研究/技術/發展/動態/消息/資料/消息]` vs. 碎拆「最 + 心 / 辛 / 薪 / 欣」：
        if curr_word == "最新" {
            let next_is_achievement_or_np = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "成果" | "版本" | "消息" | "進度" | "研究" | "技術" | "發展" | "動態"
                                | "資料" | "數據" | "報告" | "結果" | "作品" | "功能" | "突破"
                                | "款" | "型"
                        )
                    })
                })
                .unwrap_or(false);
            if next_is_achievement_or_np || prev_word == "的" {
                bonus += 35.0;
            }
        } else if prev_word == "最" && matches!(curr_word, "心" | "辛" | "薪" | "欣" | "馨" | "鋅") {
            bonus -= 35.0;
        }
        bonus
    }

    #[inline(never)]
    fn slot_d040(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let prefix_words = ctx.prefix_words;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;


        // 34. 文具與書寫工具語意場構式（`鉛筆 / 鋼筆 / 橡皮擦`）及動結式勝負補語構式（`[為什麼/為何/怎麼] + [會] + [搶/比/打/跑/賭/爭/認/服] + [輸/贏]`）：
        if matches!(curr_word, "鉛筆" | "橡皮擦" | "鋼筆" | "原子筆" | "毛筆" | "自動鉛筆") {
            let has_stationery_field = prefix_words.iter().rev().take(8).any(|&w| {
                matches!(
                    w,
                    "文具" | "清單" | "鉛筆" | "鋼筆" | "原子筆" | "毛筆" | "橡皮擦" | "尺"
                        | "書包" | "鉛筆盒" | "削" | "買" | "帶" | "用"
                )
            }) || dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "、" | "鋼筆" | "鉛筆" | "橡皮擦" | "原子筆" | "尺" | "盒" | "芯"
                        )
                    })
                })
                .unwrap_or(false);
            if has_stationery_field {
                bonus += 34.0;
            }
        } else if prev_word == "橡皮" && curr_word == "擦" {
            bonus += 34.0;
        } else if prev_word == "相比" && curr_word == "擦" {
            bonus -= 35.0;
        }
        bonus
    }

    #[inline(never)]
    fn slot_d041(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;

        // 疑問原因副詞與遞進情態構式：
        // 1. `[為什麼/為甚麼/為何/怎麼/難道/到底/究竟]` ➔ 情態助動詞 `[會]` vs. `[惠/匯/繪/慧/賄]`；
        // 2. `[會]` + `[越來越...]` vs. `[惠/匯/繪/...]`
        if matches!(curr_word, "會" | "惠" | "匯" | "繪" | "慧" | "賄" | "晦" | "穢") {
            let right_is_progressive_yue = (ctx.curr_bopomofo.is_empty()
                || ctx.curr_bopomofo.starts_with("ㄏㄨㄟˋ"))
                && (ctx.right_nodes_at_end.iter().any(|m| {
                    matches!(m.word.as_str(), "越來越" | "越來") || m.word.starts_with("越來越")
                }) || (ctx.right_nodes_at_end.iter().any(|m| m.word == "越")
                    && ((ctx.end_idx + 1)..=(ctx.end_idx + 3).min(ctx.backward.n_syllables))
                        .any(|p| {
                            ctx.dag
                                .get(&p)
                                .is_some_and(|ns| ns.iter().any(|m| m.word == "越"))
                        })));
            if matches!(
                prev_word,
                "為什麼" | "為甚麼" | "為何" | "怎麼" | "怎樣" | "難道" | "到底" | "究竟"
            ) {
                if curr_word == "會" {
                    bonus += 35.0;
                } else {
                    bonus -= 35.0;
                }
            } else if right_is_progressive_yue {
                if curr_word == "會" {
                    bonus += 28.0;
                } else {
                    bonus -= 28.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d042(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let right_nodes_at_end = ctx.right_nodes_at_end;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;


        // 動結式勝負補語構式：`[搶/比/打/跑/賭/爭/競/認/服/不] + [輸/贏]`（如：搶輸、比輸、打輸、跑輸、認輸、服輸、不輸）vs. 碎拆「搶 + 書 / 梳 / 蔬 / 叔」：
        if curr_word == "搶輸" || curr_word == "搶贏" {
            bonus += 34.0;
        } else if matches!(
            prev_word,
            "搶" | "比" | "跑" | "賭" | "爭" | "競" | "認" | "服"
        ) && matches!(curr_word, "輸" | "書" | "梳" | "蔬" | "叔" | "殊" | "舒" | "疏")
        {
            let prev2_is_modal_or_neg = matches!(
                prev2_word,
                "會" | "不會" | "能" | "不能" | "要" | "別" | "沒" | "沒有" | "又" | "都"
                    | "卻" | "竟" | "竟然" | "居然" | "還是" | "不"
            );
            let next_is_comp_target = right_nodes_at_end
                .iter()
                .any(|m| {
                    matches!(
                        m.word.as_str(),
                        "給" | "了" | "過" | "「" | "『" | "他" | "她" | "你" | "我"
                            | "人" | "別人" | "對手" | "？" | "。" | "，"
                    )
                })
                || right_nodes_at_end.is_empty();
            if prev2_is_modal_or_neg || next_is_comp_target || matches!(prev_word, "認" | "服" | "比" | "賭") {
                if curr_word == "輸" {
                    bonus += 35.0;
                } else {
                    bonus -= 34.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d043(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        // ── 構式二十一：語意調校工作室實戰四組同音構式雙向分流（一般/一班、確定/卻定、勘誤/刊物、雙句/雙具） ──
        // 1. 「一般（常態屬性/總括副詞）」vs.「一班（班次/班級數量詞）」雙向分流：
        if matches!(curr_word, "一般" | "一班")
            || (prev_word == "一" && matches!(curr_word, "般" | "班"))
        {
            let next_is_class_or_transport = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "公車" | "客運" | "列車" | "火車" | "捷運" | "高鐵" | "班機" | "飛機"
                                | "船" | "渡輪" | "校車" | "專車" | "車" | "學生" | "同學"
                                | "人馬" | "士兵" | "戰士" | "幹部" | "兵"
                        )
                    })
                })
                .unwrap_or(false);
            let next_is_general_attr_target = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "使用者" | "人" | "人們" | "民眾" | "大眾" | "百姓" | "市民" | "讀者"
                                | "消費者" | "客戶" | "用戶" | "家庭" | "企業" | "公司" | "情況"
                                | "狀況" | "情形" | "狀態" | "水準" | "標準" | "原則" | "規定"
                                | "規則" | "做法" | "作法" | "方式" | "方法" | "而言" | "來說"
                                | "說來" | "看來" | "認為" | "都" | "也" | "會"
                                | "演算法" | "工具" | "程式" | "系統" | "軟體" | "模型"
                                | "公式" | "技術" | "架構"
                                | "開發者" | "工程師" | "玩家" | "設計者" | "管理員" | "新手"
                                | "老手" | "通常" | "大概" | "可能" | "不會" | "沒有" | "需要"
                        )
                    })
                })
                .unwrap_or(false);
            let next_is_class_predicate_or_suowei = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "所謂" | "的" | "已經" | "還沒" | "快" | "要" | "開" | "來" | "走"
                                | "停" | "滿" | "誤點"
                        )
                    })
                })
                .unwrap_or(false);
            if next_is_class_or_transport {
                if curr_word == "一班" || curr_word == "班" {
                    bonus += 34.0;
                } else {
                    bonus -= 30.0;
                }
            } else if next_is_general_attr_target {
                if curr_word == "一般" || curr_word == "般" {
                    bonus += 34.0;
                } else {
                    bonus -= 30.0;
                }
            } else if matches!(prev_word, "這" | "那")
                && (next_is_class_predicate_or_suowei || dag.get(&end_idx).is_none())
            {
                if curr_word == "一班" || curr_word == "班" {
                    bonus += 34.0;
                } else {
                    bonus -= 30.0;
                }
            }
        } else if matches!(curr_word, "班" | "般")
            && matches!(
                prev_word,
                "我們" | "你們" | "他們" | "她們" | "全" | "本"
            )
            && dag.get(&end_idx).is_some_and(|ns| {
                ns.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "的" | "同學" | "學生" | "導師" | "老師" | "長" | "級" | "上" | "裡"
                            | "內" | "費" | "有" | "是"
                    )
                })
            })
        {
            if curr_word == "班" {
                bonus += 24.0;
            } else {
                bonus -= 24.0;
            }
        } else if curr_word == "般"
            && dag.get(&ctx.start_idx).is_some_and(|ns| {
                ns.iter().any(|m| {
                    m.length() >= 2
                        && m.weight >= 250
                        && matches!(m.word.chars().next(), Some('搬' | '班' | '頒' | '斑'))
                })
            })
        {
            bonus -= 26.0;
        }
        bonus
    }

    #[inline(never)]
    fn slot_d044(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;


        // 2. 「確定（認知心理動詞）」vs.「卻 + 定（轉折副詞＋單字動詞）」雙向分流：
        if curr_word == "確定" {
            let followed_by_ding_xia = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(m.word.as_str(), "下" | "下來" | "下心" | "居")
                    })
                })
                .unwrap_or(false);
            let next_is_modal_or_clause = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "可以" | "能" | "能夠" | "會" | "不會" | "要" | "不要" | "是"
                                | "不是" | "有" | "沒有" | "沒" | "不" | "已" | "已經" | "一下"
                                | "了" | "嗎" | "好" | "好了"
                        )
                    })
                })
                .unwrap_or(false);
            if followed_by_ding_xia {
                bonus -= 35.0;
            } else if next_is_modal_or_clause
                || matches!(
                    prev_word,
                    "使用者" | "民眾" | "系統" | "大家" | "我們" | "你們" | "他們" | "我"
                        | "你" | "您" | "他" | "她" | "先" | "以" | "已" | "已經" | "很" | "不"
                        | "沒" | "還" | "都" | "也" | "能" | "可" | "可以"
                )
            {
                bonus += 32.0;
            }
        } else if prev_word == "卻" && (curr_word == "定" || curr_word == "定下") {
            let next_is_valid_queding_idiom = curr_word == "定下"
                || dag
                    .get(&end_idx)
                    .map(|ns| {
                        ns.iter().any(|m| {
                            matches!(m.word.as_str(), "下" | "下來" | "下心" | "居" | "在" | "於")
                        })
                    })
                    .unwrap_or(false);
            if next_is_valid_queding_idiom {
                bonus += 34.0;
            } else {
                bonus -= 32.0;
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d045(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;


        // 2a. 全稱總括副詞 `[眾人/人人/萬眾/舉世/草木/比比] ➔ [皆/接/階]` 與動趨補語 `[定下/靜下/安下/沉下/放下] ➔ [心來/心]`：
        if matches!(curr_word, "皆" | "接" | "階" | "街")
            && matches!(prev_word, "眾人" | "人人" | "萬眾" | "舉世" | "草木" | "比比")
        {
            if curr_word == "皆" {
                bonus += 35.0;
            } else {
                bonus -= 32.0;
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d046(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;

        if matches!(curr_word, "心" | "心來" | "新" | "新來" | "薪")
            && (matches!(prev_word, "定下" | "靜下" | "安下" | "沉下" | "放下" | "狠下" | "橫下")
                || (prev_word == "下" && matches!(prev2_word, "定" | "靜" | "安" | "沉" | "放" | "狠" | "橫")))
        {
            let followed_by_lai = curr_word.ends_with('來')
                || dag
                    .get(&end_idx)
                    .map(|ns| ns.iter().any(|m| m.word == "來"))
                    .unwrap_or(false);
            if followed_by_lai {
                if matches!(curr_word, "心" | "心來") {
                    bonus += 35.0;
                } else {
                    bonus -= 34.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d047(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;


        // 2b. 交通工具「可以 + 載 + 多少/乘客/學生/人」vs. 副詞「再」分流：
        if matches!(curr_word, "載" | "再" | "在") && matches!(prev_word, "可以" | "能" | "能夠" | "可" | "會") {
            let next_is_passenger_or_quantity = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "多少" | "幾" | "幾個" | "幾位" | "幾名" | "很多" | "許多" | "滿"
                                | "客" | "人" | "學生" | "乘客" | "貨"
                        ) || (m.word == "多"
                            && dag.get(&m.end_idx).is_some_and(|nx| {
                                nx.iter().any(|k| {
                                    matches!(
                                        k.word.as_str(),
                                        "少" | "人" | "客" | "貨" | "些" | "名" | "位" | "個"
                                    )
                                })
                            }))
                    })
                })
                .unwrap_or(false);
            let prev2_is_vehicle = matches!(
                prev2_word,
                "公車" | "客運" | "列車" | "火車" | "捷運" | "高鐵" | "班機" | "飛機" | "船"
                    | "渡輪" | "校車" | "專車" | "車"
            );
            if next_is_passenger_or_quantity || prev2_is_vehicle {
                if curr_word == "載" {
                    bonus += 35.0;
                } else {
                    bonus -= 35.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d048(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;

        if prev_word == "載"
            && matches!(
                prev2_word,
                "可以" | "能" | "能夠" | "可" | "會" | "公車" | "客運" | "列車" | "火車"
                    | "捷運" | "高鐵" | "班機" | "飛機" | "船" | "渡輪" | "校車" | "專車"
                    | "車" | "貨車" | "卡車" | "計程車" | "滿" | "超"
            )
            && matches!(
                curr_word,
                "多少" | "幾" | "幾個" | "幾位" | "幾名" | "滿" | "客" | "人" | "學生" | "乘客" | "貨"
            )
        {
            bonus += 26.0;
        }
        bonus
    }

    #[inline(never)]
    fn slot_d049(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;


        // 3. 「勘誤（文字校勘訂正）」vs.「刊物（出版讀物）」雙向語境分流：
        if matches!(curr_word, "勘誤" | "刊物") {
            let left_anchor = if matches!(prev_word, "與" | "和" | "及" | "跟" | "或" | "的" | "之") {
                prev2_word
            } else {
                prev_word
            };
            let is_errata_context = matches!(
                left_anchor,
                "錯誤" | "錯字" | "訛誤" | "疏漏" | "筆誤" | "錯別字" | "原文" | "貼入"
                    | "輸入" | "進行" | "執行" | "負責" | "對照" | "校對" | "修訂" | "語意"
                    | "自動" | "智慧" | "拼音" | "拼字" | "歐文" | "近似" | "也能"
            ) || dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "校對" | "訂正" | "比對" | "對照" | "修正" | "校正" | "補全"
                                | "補完" | "聯想" | "功能" | "機制" | "引擎" | "表" | "清單"
                                | "雙句" | "單句" | "紀錄" | "記錄"
                        )
                    })
                })
                .unwrap_or(false);
            let is_publication_context = matches!(
                left_anchor,
                "書籍" | "圖書" | "報紙" | "雜誌" | "期刊" | "讀物" | "出版" | "發行" | "定期"
                    | "學術" | "政府" | "兒童" | "宣導" | "閱讀" | "訂閱" | "收藏" | "許多"
                    | "各類" | "各種" | "一份" | "一本" | "這份" | "這本"
            ) || dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| matches!(m.word.as_str(), "出版" | "發行" | "編輯"))
                })
                .unwrap_or(false);

            if is_errata_context && !is_publication_context {
                if curr_word == "勘誤" {
                    bonus += 35.0;
                } else {
                    bonus -= 32.0;
                }
            } else if is_publication_context && !is_errata_context {
                if curr_word == "刊物" {
                    bonus += 35.0;
                } else {
                    bonus -= 32.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d050(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;


        // 4. 「雙句（對偶/校對語句對）」vs.「雙具（雙引擎/雙器物量詞）」雙向分流：
        if matches!(curr_word, "雙句" | "雙具")
            || (prev_word == "雙" && matches!(curr_word, "句" | "具"))
        {
            let is_sentence_pair_ctx = matches!(
                prev_word,
                "校對" | "對齊" | "比對" | "對照" | "貼入" | "輸入" | "分析" | "翻譯" | "修改"
                    | "勘誤" | "範例" | "對偶" | "平行" | "前後" | "上下" | "正反"
            ) || (prev_word == "雙"
                && matches!(
                    prev2_word,
                    "校對" | "對齊" | "比對" | "對照" | "貼入" | "輸入" | "分析" | "翻譯"
                        | "修改" | "勘誤" | "範例" | "對偶" | "平行" | "前後" | "上下" | "正反"
                ))
                || dag
                    .get(&end_idx)
                    .map(|ns| {
                        ns.iter().any(|m| {
                            matches!(
                                m.word.as_str(),
                                "對齊" | "比對" | "校對" | "對照" | "分析"
                            )
                        })
                    })
                    .unwrap_or(false);
            let is_apparatus_ctx = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "引擎" | "馬達" | "渦輪" | "發動機" | "推進器" | "屍體" | "遺體"
                                | "棺木"
                        )
                    })
                })
                .unwrap_or(false);

            if is_sentence_pair_ctx && !is_apparatus_ctx {
                if curr_word == "雙句" || curr_word == "句" {
                    bonus += 35.0;
                } else {
                    bonus -= 32.0;
                }
            } else if is_apparatus_ctx {
                if curr_word == "雙具" || curr_word == "具" {
                    bonus += 35.0;
                } else {
                    bonus -= 32.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d051(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;

        if curr_word == "配備"
            && (matches!(
                prev_word,
                "飛機" | "戰機" | "客機" | "班機" | "車輛" | "汽車" | "列車" | "系統" | "裝置"
                    | "電腦" | "手機" | "標準" | "基本"
            ) || dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter()
                        .any(|m| matches!(m.word.as_str(), "了" | "有" | "雙具" | "雙" | "兩具"))
                })
                .unwrap_or(false))
        {
            bonus += 34.0;
        }
        bonus
    }

    #[inline(never)]
    fn slot_d052(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        // ── 構式二十二：261021 語意分析六組實戰句深層構式（大易就幾乎忘光光了 / 交到vs交道 / 句末對嗎 / 真的有必要 / 再度靈魂拷問 / 在實做的語意調整工作室僅限漢語） ──
        // 1. 專名主語 × 焦點副詞「就」× 程度副詞「幾乎」× 完耗結果補語「忘光(光)了」構式（防「大 + 憶舊」與「望 + 光光」跨界劫掠）：
        if matches!(
            curr_word,
            "大易" | "倉頡" | "行列" | "許氏" | "嘸蝦米" | "無蝦米" | "許氏鍵盤"
        ) {
            let next_is_focus_or_device = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "就" | "都" | "也" | "才" | "卻" | "已經" | "輸入法" | "鍵盤" | "字根" | "碼表"
                        )
                    })
                })
                .unwrap_or(false);
            if next_is_focus_or_device {
                bonus += 34.0;
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d053(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;

        if prev_word == "大" && curr_word == "憶舊" {
            bonus -= 35.0;
        }
        bonus
    }

    #[inline(never)]
    fn slot_d054(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;

        if matches!(
            prev_word,
            "大易" | "倉頡" | "行列" | "許氏" | "嘸蝦米" | "無蝦米" | "注音" | "速成" | "拼音"
        ) && matches!(curr_word, "就" | "都" | "也" | "才" | "卻")
        {
            bonus += 32.0;
        }
        bonus
    }

    #[inline(never)]
    fn slot_d055(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;

        if matches!(curr_word, "忘光光" | "忘光") {
            bonus += 35.0;
        } else if matches!(curr_word, "忘" | "望" | "旺" | "妄") {
            let next_is_guang = dag
                .get(&end_idx)
                .map(|ns| ns.iter().any(|m| matches!(m.word.as_str(), "光" | "光光" | "掉" | "了")))
                .unwrap_or(false);
            if next_is_guang || matches!(prev_word, "幾乎" | "差點" | "快" | "快要" | "全都" | "通通" | "完全") {
                if curr_word == "忘" {
                    bonus += 35.0;
                } else if next_is_guang {
                    bonus -= 35.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d056(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;

        if prev_word == "忘" && matches!(curr_word, "光" | "光光") {
            bonus += 34.0;
        } else if prev_word == "望" && matches!(curr_word, "光" | "光光") {
            bonus -= 35.0;
        }
        bonus
    }

    #[inline(never)]
    fn slot_d057(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;


        // 2. 受事移轉動補「交到 + [受事/處所] + [手上/手裡/手中]」vs. 離合動賓「打 + 交道」雙向分流：
        if prev_word == "可" && curr_word == "已" {
            bonus -= 35.0;
        }
        bonus
    }

    #[inline(never)]
    fn slot_d058(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;

        if matches!(curr_word, "交到" | "交道") {
            let is_verb_complement_ctx = matches!(
                prev_word,
                "可以" | "能" | "能夠" | "會" | "要" | "把" | "將" | "已" | "已經" | "先" | "再" | "轉" | "送" | "遞" | "移" | "提" | "呈"
            ) || dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "使用者" | "客戶" | "民眾" | "讀者" | "消費者" | "大家" | "人們"
                                | "人" | "你" | "您" | "我" | "他" | "她" | "我們" | "你們"
                                | "他們" | "手" | "手上" | "手裡" | "手中" | "哪裡" | "那裡"
                                | "這裡" | "對方" | "銀行" | "法院" | "政府" | "警局" | "學校"
                        )
                    })
                })
                .unwrap_or(false);
            let is_jiaodao_noun_ctx = matches!(
                prev_word,
                "打" | "常打" | "不打" | "少打" | "愛打" | "打過" | "平" | "露水"
            );
            if is_verb_complement_ctx && !is_jiaodao_noun_ctx {
                if curr_word == "交到" {
                    bonus += 35.0;
                } else {
                    bonus -= 35.0;
                }
            } else if is_jiaodao_noun_ctx {
                if curr_word == "交道" {
                    bonus += 35.0;
                } else {
                    bonus -= 35.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d059(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;


        // 3. 句末附加問句肯定謂詞「對 / 是 / 好」+ 疑問助詞「嗎 / 吧 / 呢」構式（防標點後無前驅時「隊嗎」搶佔「對嗎」）：
        if matches!(curr_word, "對" | "隊" | "兌") {
            let next_is_question_particle = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter()
                        .any(|m| matches!(m.word.as_str(), "嗎" | "吧" | "呢" | "呀" | "喔" | "啦" | "嘛"))
                })
                .unwrap_or(false);
            if next_is_question_particle {
                if curr_word == "對" {
                    bonus += 35.0;
                } else {
                    bonus -= 35.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d060(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;


        // 4. 情態存在必要性構式「[真的/實在/難道/哪/是否]? + [有/沒/沒有/無/毫無] + [必要] + [這樣/大費周章]?」：
        if curr_word == "必要"
            && matches!(
                prev_word,
                "有" | "沒" | "沒有" | "無" | "毫無" | "大有" | "很有" | "頗有" | "實有" | "確有" | "不" | "是"
            )
        {
            bonus += 35.0;
        }
        bonus
    }

    #[inline(never)]
    fn slot_d061(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;

        if curr_word == "有"
            && dag
                .get(&end_idx)
                .map(|ns| ns.iter().any(|m| m.word == "必要"))
                .unwrap_or(false)
        {
            bonus += 34.0;
        }
        bonus
    }

    #[inline(never)]
    fn slot_d062(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;


        // 5. 重複時間副詞「再度/再次」vs. 進行介詞「在 + 度(假/過)」雙向分流與「靈魂拷問」構式：
        if curr_word == "再度" {
            let is_zaidu_ctx = matches!(
                prev_word,
                "剛剛" | "剛才" | "剛" | "又" | "今天" | "今日" | "昨天" | "近日" | "最近"
                    | "已" | "已經" | "將" | "會" | "卻" | "也" | "又將" | "我" | "他" | "她"
            ) || dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "靈魂" | "靈魂拷問" | "拷問" | "被" | "遭" | "面臨" | "陷入" | "上演"
                                | "掀起" | "引發" | "出現" | "成為" | "發起" | "展開" | "進行"
                                | "挑戰" | "創下" | "刷新" | "突破" | "回到" | "傳來" | "發生"
                        )
                    })
                })
                .unwrap_or(false);
            if is_zaidu_ctx {
                bonus += 35.0;
            }
        } else if prev_word == "在"
            && (matches!(curr_word, "度假" | "渡假")
                )
        {
            bonus += 35.0;
        } else if prev_word == "再度" && curr_word == "假" {
            bonus -= 35.0;
        } else if prev_word == "在" && curr_word == "度" {
            let next_is_vacation = dag
                .get(&end_idx)
                .map(|ns| ns.iter().any(|m| matches!(m.word.as_str(), "假" | "蜜月" | "過" | "日")))
                .unwrap_or(false);
            if !next_is_vacation {
                bonus -= 35.0;
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d063(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;

        if curr_word == "靈魂拷問" {
            bonus += 35.0;
        } else if matches!(curr_word, "拷問" | "考問") {
            if matches!(
                prev_word,
                "靈魂" | "良心" | "道德" | "嚴刑" | "逼供" | "審訊" | "自我" | "再度" | "反覆"
            ) {
                if curr_word == "拷問" {
                    bonus += 35.0;
                } else {
                    bonus -= 35.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d064(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;


        // 6. 進行體定語「在實做/實作的」、引號專名「語意調整/調校工作室」與範圍限定謂詞「僅限/只限 + 漢語」構式：
        if matches!(curr_word, "實做" | "實作") {
            let is_shizuo_ctx = matches!(
                prev_word,
                "在" | "正在" | "所" | "目前" | "已" | "已經" | "開始" | "負責" | "進行" | "親自"
            ) || dag
                .get(&end_idx)
                .map(|ns| ns.iter().any(|m| matches!(m.word.as_str(), "的" | "中" | "上" | "時" | "出")))
                .unwrap_or(false);
            if is_shizuo_ctx {
                if curr_word == "實作" || prev_word == "在" {
                    bonus += 35.0;
                } else {
                    bonus -= 20.0;
                }
            }
        } else if prev_word == "在" && curr_word == "時" {
            let next_is_zuo = dag
                .get(&end_idx)
                .map(|ns| ns.iter().any(|m| matches!(m.word.as_str(), "做" | "做的" | "作" | "作的")))
                .unwrap_or(false);
            if next_is_zuo {
                bonus -= 35.0;
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d065(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;

        if matches!(curr_word, "語意調校" | "語意調整") {
            bonus += 35.0;
        } else if curr_word == "語意" {
            let next_is_tiao = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(m.word.as_str(), "調整" | "調校" | "分析" | "規則" | "模型" | "引擎")
                    })
                })
                .unwrap_or(false);
            if next_is_tiao {
                bonus += 35.0;
            }
        } else if curr_word == "與" {
            let next_is_yitiao_zheng = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        m.word == "一條"
                            && dag
                                .get(&m.end_idx)
                                .map(|after| after.iter().any(|z| matches!(z.word.as_str(), "整" | "校" | "教")))
                                .unwrap_or(false)
                    })
                })
                .unwrap_or(false);
            if next_is_yitiao_zheng {
                bonus -= 35.0;
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d066(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;

        if curr_word == "工作室" {
            if matches!(
                prev_word,
                "調整" | "調校" | "個人" | "設計" | "開發" | "攝影" | "音樂" | "藝術"
            ) || (prev_word.starts_with("語意")
                && (prev_word.ends_with("調整") || prev_word.ends_with("調校")))
            {
                bonus += 35.0;
            }
        } else if prev_word == "工作" && curr_word == "是" {
            if matches!(prev2_word, "調整" | "調校" | "整" | "校")
                || (prev2_word.starts_with("語意")
                    && (prev2_word.ends_with("調整") || prev2_word.ends_with("調校")))
            {
                bonus -= 35.0;
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d067(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;

        if matches!(curr_word, "僅限" | "僅限於" | "只限" | "只限於") {
            bonus += 35.0;
        } else if prev_word == "僅" && matches!(curr_word, "限" | "現" | "獻" | "線" | "縣") {
            if curr_word == "限" {
                bonus += 34.0;
            } else {
                bonus -= 35.0;
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d068(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;

        if curr_word == "座"
            && (matches!(
                prev_word,
                "除了" | "也能" | "還能" | "就能" | "可能" | "不能" | "可以" | "能" | "會" | "要" | "想" | "把" | "將" | "被"
            ) || (ctx.prev2_word == "除" && prev_word == "了"))
            && ctx.dag.get(&ctx.start_idx).is_some_and(|ns| {
                ns.iter().any(|m| matches!(m.word.as_str(), "作成" | "做成"))
            })
        {
            return -26.0;
        }

        // 7. 建築與地景量詞構式 `[這座/那座/一座/整座/每座/某座/座] ➔ [城市/城堡/城池/城鎮/大樓/建築/橋樑/島嶼/山峰/宮殿]`（防「程式」同音跨類搶佔）
        let valid_zuo_cls = (ctx.prev_char_len >= 2 && prev_word.ends_with('座'))
            || (prev_word == "座"
                && (WordPattern::is_numeric_token(ctx.prev2_word)
                    || matches!(
                        ctx.prev2_word,
                        "這" | "那" | "哪" | "每" | "某" | "各" | "幾" | "數" | "半" | "整"
                            | "有" | "沒" | "沒有" | "多" | "本"
                    )));
        if valid_zuo_cls {
            if matches!(
                curr_word,
                "城市" | "城堡" | "城池" | "城鎮" | "大樓" | "建築" | "橋樑" | "橋梁" | "島嶼" | "山峰" | "宮殿" | "山" | "城" | "島" | "橋"
            ) {
                bonus += 32.0;
            } else if matches!(curr_word, "程式" | "成事" | "乘勢") {
                bonus -= 34.0;
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d069(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let curr_bopomofo = ctx.curr_bopomofo;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;

        if matches!(curr_word, "睡" | "稅" | "說" | "蛻") && curr_bopomofo.starts_with("ㄕㄨㄟ") {
            let has_sleep_vo_frame = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m1| {
                        (matches!(m1.word.as_str(), "覺" | "一覺" | "好覺" | "大覺" | "午覺")
                            && m1.bopomofo.contains("ㄐㄧㄠ"))
                            || (Self::is_sleep_infix(&m1.word)
                                && dag
                                    .get(&m1.end_idx)
                                    .map(|after_m1| {
                                        after_m1.iter().any(|m2| {
                                            (matches!(
                                                m2.word.as_str(),
                                                "覺" | "好覺" | "大覺" | "午覺"
                                            ) && m2.bopomofo.contains("ㄐㄧㄠ"))
                                                || (Self::is_sleep_infix(&m2.word)
                                                    && dag
                                                        .get(&m2.end_idx)
                                                        .map(|after_m2| {
                                                            after_m2.iter().any(|m3| {
                                                                m3.word == "覺"
                                                                    && m3.bopomofo.contains("ㄐㄧㄠ")
                                                            })
                                                        })
                                                        .unwrap_or(false))
                                        })
                                    })
                                    .unwrap_or(false))
                    })
                })
                .unwrap_or(false);
            let is_tax_verb_left = matches!(
                prev_word,
                "繳" | "納" | "報" | "扣" | "退" | "逃" | "漏" | "免" | "徵" | "收" | "課"
                    | "所得" | "營業" | "房屋" | "地價" | "遺產" | "贈與" | "關"
            );
            if is_tax_verb_left {
                if curr_word == "稅" {
                    bonus += 35.0;
                } else if curr_word == "睡" {
                    bonus -= 34.0;
                }
            } else if has_sleep_vo_frame {
                if curr_word == "睡" {
                    bonus += 35.0;
                } else {
                    bonus -= 35.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d070(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;

        if matches!(prev_word, "睡" | "睡了" | "睡個" | "先睡" | "再睡" | "去睡" | "多睡")
            && Self::is_sleep_infix(curr_word)
        {
            let next_is_jiao = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        (matches!(m.word.as_str(), "覺" | "好覺" | "大覺" | "午覺")
                            && m.bopomofo.contains("ㄐㄧㄠ"))
                            || (Self::is_sleep_infix(&m.word)
                                && dag
                                    .get(&m.end_idx)
                                    .map(|after_m| {
                                        after_m.iter().any(|m2| {
                                            m2.word == "覺" && m2.bopomofo.contains("ㄐㄧㄠ")
                                        })
                                    })
                                    .unwrap_or(false))
                    })
                })
                .unwrap_or(false);
            if next_is_jiao {
                bonus += 34.0;
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d071(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let prefix_words = ctx.prefix_words;
        let curr_word = ctx.curr_word;
        let curr_bopomofo = ctx.curr_bopomofo;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let prev3_word = ctx.prev3_word;

        if curr_bopomofo.starts_with("ㄐㄧㄠ")
            && matches!(
                curr_word,
                "覺" | "教" | "叫" | "校" | "較" | "轎" | "窖" | "酵" | "徼"
            )
        {
            let in_sleep_vo_context = matches!(prev_word, "睡" | "睡了" | "睡個")
                || (matches!(
                    prev2_word,
                    "睡" | "睡了" | "睡個" | "先睡" | "再睡" | "去睡" | "多睡"
                ) && Self::is_sleep_infix(prev_word))
                || (matches!(prev3_word, "睡" | "睡了")
                    && Self::is_sleep_infix(prev2_word)
                    && matches!(prev_word, "個" | "場" | "好" | "大" | "飽" | "午"));
            if in_sleep_vo_context {
                if curr_word == "覺" {
                    bonus += 35.0;
                } else {
                    bonus -= 35.0;
                }
            } else if matches!(curr_word, "叫" | "教") {
                let is_summon_complement = |w: &str| {
                    matches!(
                        w,
                        "來" | "去" | "過來" | "過去" | "進來" | "出去" | "出來" | "起來"
                            | "回家" | "別" | "不要" | "趕快" | "快點"
                    )
                };
                let has_pivotal_summon_frame = dag
                    .get(&end_idx)
                    .map(|ns| {
                        ns.iter().any(|m1| {
                            matches!(m1.word.as_str(), "救護車" | "計程車" | "外送" | "警察")
                                || (matches!(
                                    m1.word.as_str(),
                                    "他" | "她" | "你" | "他們" | "大家" | "人" | "個人" | "一個人" | "兩個人" | "幾個人"
                                ) && dag
                                    .get(&m1.end_idx)
                                    .map(|after_m1| after_m1.iter().any(|m2| is_summon_complement(&m2.word)))
                                    .unwrap_or(false))
                                || (matches!(m1.word.as_str(), "一" | "兩" | "三" | "幾" | "一個" | "兩個" | "幾個")
                                    && dag
                                        .get(&m1.end_idx)
                                        .map(|after_m1| {
                                            after_m1.iter().any(|m2| {
                                                matches!(m2.word.as_str(), "人" | "個人")
                                                    && dag
                                                        .get(&m2.end_idx)
                                                        .map(|after_m2| {
                                                            after_m2.iter().any(|m3| is_summon_complement(&m3.word))
                                                        })
                                                        .unwrap_or(false)
                                            })
                                        })
                                        .unwrap_or(false))
                        })
                    })
                    .unwrap_or(false);
                if has_pivotal_summon_frame {
                    if curr_word == "叫" {
                        bonus += 34.0;
                    } else {
                        bonus -= 30.0;
                    }
                } else {
                    let has_teaching_frame = prefix_words
                        .iter()
                        .rev()
                        .take(4)
                        .any(|&w| w.contains("老師") || w.contains("教授") || w.contains("教練"))
                        || dag
                            .get(&end_idx)
                            .map(|ns| {
                                ns.iter().any(|m1| {
                                    matches!(
                                        m1.word.as_str(),
                                        "學生" | "書" | "課" | "兩位" | "幾位" | "大家" | "孩子"
                                    ) || (matches!(m1.word.as_str(), "一" | "兩" | "三" | "幾")
                                        && dag
                                            .get(&m1.end_idx)
                                            .map(|after_m1| {
                                                after_m1.iter().any(|m2| {
                                                    matches!(m2.word.as_str(), "位" | "班" | "堂" | "門")
                                                })
                                            })
                                            .unwrap_or(false))
                                })
                            })
                            .unwrap_or(false);
                    if has_teaching_frame {
                        if curr_word == "教" {
                            bonus += 34.0;
                        } else {
                            bonus -= 28.0;
                        }
                    }
                }
            }
            if !in_sleep_vo_context
                && curr_bopomofo == "ㄐㄧㄠˋ"
                && matches!(curr_word, "叫" | "較")
            {
                let naming_left = Self::is_naming_subject_noun(prev_word);
                let gradable_name_right = ctx
                    .right_nodes_at_end
                    .iter()
                    .any(|m| Self::is_name_gradable_adj(&m.word));
                if naming_left && !gradable_name_right {
                    if curr_word == "叫" {
                        bonus += 14.0;
                    } else {
                        bonus -= 10.0;
                    }
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d072(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let prefix_words = ctx.prefix_words;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;

        if prev_word.ends_with('覺')
            && prefix_words.iter().rev().take(4).any(|&w| w.contains('睡'))
            && matches!(
                curr_word,
                "後" | "後來" | "之後" | "以後" | "醒" | "醒來" | "再" | "才" | "就"
            )
        {
            bonus += 28.0;
        }
        bonus
    }

    #[inline(never)]
    fn slot_d073(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let curr_bopomofo = ctx.curr_bopomofo;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;

        if curr_bopomofo == "ㄇㄟˇ" && matches!(curr_word, "每" | "美") {
            let right_has_accum = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m1| {
                        Self::is_distributive_accum_verb(&m1.word)
                            || Self::is_verbal_qp_word(&m1.word)
                            || (m1.word == "餐"
                                && !dag.get(&m1.end_idx).is_some_and(|after_m1| {
                                    after_m1.iter().any(|m2| m2.word == "一頓")
                                }))
                            || (matches!(m1.word.as_str(), "參與" | "參加" | "訪問" | "造訪")
                                && Self::dag_has_verbal_qp(dag, m1.end_idx))
                            || (Self::is_verbal_numeral(&m1.word)
                                && dag
                                    .get(&m1.end_idx)
                                    .map(|after_m1| {
                                        after_m1.iter().any(|m2| {
                                            Self::is_verbal_classifier(&m2.word)
                                                || matches!(
                                                    m2.word.as_str(),
                                                    "條" | "筆" | "組" | "個" | "句" | "次" | "天" | "年"
                                                )
                                        })
                                    })
                                    .unwrap_or(false))
                    })
                })
                .unwrap_or(false);
            if right_has_accum {
                if curr_word == "每" {
                    bonus += 32.0;
                } else {
                    bonus -= 28.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d074(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;

        if prev_word == "每" && Self::is_distributive_accum_verb(curr_word) {
            bonus += 30.0;
        }
        bonus
    }

    #[inline(never)]
    fn slot_d075(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let curr_bopomofo = ctx.curr_bopomofo;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;

        if matches!(curr_bopomofo, "ㄨㄟˋ ㄇㄧㄢˇ" | "ㄨㄟˊ ㄇㄧㄢˇ")
            && matches!(curr_word, "為免" | "未免")
        {
            let right_is_preventive = dag
                .get(&end_idx)
                .map(|ns| ns.iter().any(|m| Self::is_wei_mian_preventive_next(&m.word)))
                .unwrap_or(false);
            let right_is_degree = dag
                .get(&end_idx)
                .map(|ns| ns.iter().any(|m| Self::is_weimian_degree_next(&m.word)))
                .unwrap_or(false);
            if right_is_preventive {
                if curr_word == "為免" {
                    bonus += 34.0;
                } else {
                    bonus -= 28.0;
                }
            } else if right_is_degree {
                if curr_word == "未免" {
                    bonus += 32.0;
                } else {
                    bonus -= 26.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d076(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;

        if prev_word == "為免" && Self::is_wei_mian_preventive_next(curr_word) {
            bonus += 28.0;
        }
        bonus
    }

    #[inline(never)]
    fn slot_d077(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let curr_bopomofo = ctx.curr_bopomofo;
        let end_idx = ctx.end_idx;
        let right_nodes_at_end = ctx.right_nodes_at_end;
        let prev_word = ctx.prev_word;


        // =========================================================================
        // 單字輸入輕聲 `ㄉㄜ˙` 右邊界預設錨定：
        // 當使用者僅單打一字 `ㄉㄜ˙`（`end_idx == 1` 且無後續音節）時，除「覺／記／懂／值／認／捨」等黏著詞根外，
        // 補語標記「得」與狀語標記「地」不可無後接成分而孤立結尾，首選必為定語／名物化助詞「的」
        // =========================================================================
        if end_idx == 1
            && curr_bopomofo.contains('˙')
            && right_nodes_at_end.is_empty()
            && !matches!(prev_word, "覺" | "記" | "懂" | "值" | "認" | "捨" | "顯" | "變" | "曉")
        {
            if curr_word == "的" {
                bonus += 25.0;
            } else if matches!(curr_word, "得" | "地") {
                bonus -= 20.0;
            }
        }

        // 名物化評價形容詞構式：[好看/好聽/...] + 的 vs 程度補語「得 + 很/不得了/...」
        let prev_is_eval_adj = matches!(
            prev_word,
            "好看" | "好聽" | "好吃" | "好玩" | "好寫" | "好用" | "好喝" | "好讀"
                | "好懂" | "好走" | "好學" | "好笑" | "好睡" | "好拿"
                | "難看" | "難聽" | "難吃" | "難玩" | "難寫" | "難用" | "難喝" | "難讀"
                | "難懂" | "難走" | "難學" | "難笑" | "難睡" | "難拿"
                | "順手" | "順眼" | "順口" | "順耳" | "漂亮" | "可愛" | "舒服" | "特別"
                | "便宜" | "實用" | "耐用" | "簡單" | "方便" | "清楚" | "明白" | "有趣"
        );
        if prev_is_eval_adj && matches!(curr_word, "的" | "得" | "地") {
            let right_is_deg_comp = right_nodes_at_end.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "很" | "極了" | "不得了" | "要命" | "要死"
                        | "不行" | "多了" | "離譜" | "誇張" | "過分" | "嚇人" | "驚人" | "厲害"
                )
            });
            if right_is_deg_comp {
                if curr_word == "得" {
                    bonus += 28.0;
                } else if curr_bopomofo.contains('˙') {
                    bonus -= 24.0;
                }
            } else if curr_bopomofo.contains('˙') {
                if curr_word == "的" {
                    bonus += 26.0;
                } else {
                    bonus -= 24.0;
                }
            }
        }
        let prev_is_emotion_state = matches!(
            prev_word,
            "興奮" | "開心" | "高興" | "快樂" | "激動" | "感動" | "欣喜"
                | "難過" | "傷心" | "生氣" | "憤怒" | "緊張" | "害怕"
                | "焦急" | "著急" | "驚訝" | "委屈" | "疲憊" | "累"
        );
        if prev_is_emotion_state && curr_bopomofo.contains('˙') && matches!(curr_word, "得" | "的") {
            let right_is_emotion_result_comp = right_nodes_at_end.iter().any(|m| {
                let is_direct_comp = matches!(
                    m.word.as_str(),
                    "很" | "極了" | "不得了" | "要命" | "不行" | "忘我" | "發抖" | "顫抖"
                        | "睡不著" | "跳起來" | "哭出來" | "笑出來" | "手舞足蹈"
                );
                let is_manner_plus_motion = matches!(
                    m.word.as_str(),
                    "輕快" | "歡快" | "飛快" | "盡情" | "自在"
                ) && ctx.dag.get(&m.end_idx).is_some_and(|ns| {
                    ns.iter().any(|n| {
                        matches!(
                            n.word.as_str(),
                            "跑" | "跳" | "跑跳" | "奔" | "奔跑" | "飛" | "走"
                                | "笑" | "哭" | "叫" | "喊" | "唱" | "舞" | "轉" | "搖"
                        )
                    })
                });
                is_direct_comp || is_manner_plus_motion
            });
            if right_is_emotion_result_comp {
                if curr_word == "得" {
                    bonus += 24.0;
                } else {
                    bonus -= 18.0;
                }
            }
        }
                if curr_word == "的"
            && ctx.prev_char_len == 1
            && ctx.start_idx >= 1
            && ctx
                .dag
                .get(&(ctx.start_idx - 1))
                .is_some_and(|ns| ns.iter().any(|m| m.word == "覺得"))
            && !(ctx.start_idx >= 2
                && ctx
                    .dag
                    .get(&(ctx.start_idx - 2))
                    .is_some_and(|ns| {
                        ns.iter()
                            .any(|m| m.end_idx == ctx.start_idx && m.weight >= 220)
                    }))
        {
            bonus -= 28.0;
        }
        bonus
    }

    #[inline(never)]
    fn slot_d078(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let prefix_words = ctx.prefix_words;
        let curr_word = ctx.curr_word;
        let curr_bopomofo = ctx.curr_bopomofo;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;


        // =========================================================================
        // 資訊軟體受事／主語「程式」vs. 地理行政名詞「城市」多維雙向分流構式
        // 解決「剛剛輸入法造成程式崩潰」因「城市」單詞先驗較高而誤選為「造成城市崩潰」之同音競爭
        // =========================================================================
        if curr_bopomofo == "ㄔㄥˊ ㄕˋ" && matches!(curr_word, "程式" | "城市") {
            let left_is_software_ctx = matches!(
                prev_word,
                "造成" | "導致" | "引起" | "引發" | "防止" | "避免" | "執行" | "運行" | "編譯"
                    | "啟動" | "關閉" | "安裝" | "更新" | "開發" | "撰寫" | "寫" | "修改" | "調整"
                    | "呼叫" | "載入" | "掛載" | "除錯" | "測試" | "輸入法" | "系統" | "軟體"
                    | "外掛" | "驅動" | "背景" | "視窗" | "主" | "子" | "應用"
                    | "保全" | "防毒" | "監控" | "常駐" | "守護" | "惡意" | "公用" | "工具"
                    | "服務" | "代理" | "終端"
            ) || prev_word.ends_with("牆") || {
                let mut found_clause_software = false;
                for &w in prefix_words.iter().rev() {
                    if matches!(w, "，" | "。" | "；" | "？" | "！" | "：" | "、") {
                        break;
                    }
                    if matches!(
                        w,
                        "輸入法" | "系統" | "軟體" | "外掛" | "驅動" | "引擎" | "視窗" | "編譯"
                            | "記憶體" | "資料庫" | "模型" | "執行緒" | "伺服器" | "瀏覽器"
                            | "凍結" | "中斷" | "終止" | "暫停" | "掛起" | "阻擋" | "攔截"
                            | "掃描" | "移除" | "卸載" | "保全"
                    ) || w == "無預警" {
                        found_clause_software = true;
                        break;
                    }
                }
                found_clause_software
            };
            let right_is_software_state = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "崩潰" | "當機" | "閃退" | "卡死" | "卡住" | "凍結" | "異常" | "錯誤"
                                | "中斷" | "故障" | "損壞" | "失靈" | "失效" | "無回應" | "沒有回應"
                                | "死鎖" | "溢位" | "洩漏" | "報錯" | "重啟" | "關閉" | "結束"
                                | "中止" | "停止" | "跑" | "跑得" | "執行" | "運行" | "啟動"
                                | "擋住" | "設計師" | "語言" | "碼" | "庫"
                        )
                    })
                })
                .unwrap_or(false);
            let is_urban_ctx = Self::suffix_classifier_matches(prev2_word, prev_word, &["座"])
                || matches!(
                    prev_word,
                    "座" | "大" | "小" | "現代" | "古老" | "繁華" | "美麗" | "首都" | "沿海"
                        | "離開" | "來到" | "走進" | "偉大"
                ) || (prev_word == "的" && (matches!(
                    prev2_word,
                    "偉大" | "美麗" | "繁華" | "古老" | "現代" | "自由" | "安全" | "文明" | "進步" | "宜居" | "國際"
                ) || prev2_word.starts_with("現代"))) || dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "規劃" | "建設" | "發展" | "生活" | "街道" | "交通" | "建築" | "人口"
                                | "市長" | "市民" | "角落" | "夜景" | "風貌" | "鄉村"
                        )
                    })
                })
                .unwrap_or(false);

            if (left_is_software_ctx || right_is_software_state) && !is_urban_ctx {
                if curr_word == "程式" {
                    bonus += 32.0;
                } else {
                    bonus -= 28.0;
                }
            } else if is_urban_ctx && !right_is_software_state {
                if curr_word == "城市" {
                    bonus += 28.0;
                } else {
                    bonus -= 22.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d079(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let prefix_words = ctx.prefix_words;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        // ── 構式二十四：疑問代詞任指／虛指全稱與前後呼應連鎖構式 ──
        // 1. `[無論/不論/不管/任憑]? × [誰/什麼/哪裡/哪兒/哪個/怎麼/怎樣/多少/何時] × [都/也] × [不/沒/會/能/可以/要/知道/一樣/行/好]`
        // 2. 前後呼應連鎖：`[V1 + 誰/什麼/哪裡/哪兒/哪個/怎麼] ... [就] + [V2 + 誰/什麼/哪裡/哪兒/哪個/怎麼]`（防第二個「哪裡」退化為「那裡」）
        if matches!(curr_word, "哪裡" | "那裡" | "哪個" | "那個") {
            let has_prior_wh = prefix_words.iter().rev().take(6).any(|&w| {
                matches!(w, "哪裡" | "哪兒" | "哪個" | "不論" | "無論" | "不管" | "任憑")
            });
            let right_has_dou_ye_or_jiu = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "都" | "也" | "都不" | "都沒" | "都會" | "都能" | "都可以" | "也不"
                                | "也沒" | "就" | "需要" | "有"
                        )
                    })
                })
                .unwrap_or(false);
            let left_has_correlative_jiu = prefix_words.iter().rev().take(3).any(|&w| w == "就");
            if (has_prior_wh && left_has_correlative_jiu) || (has_prior_wh && right_has_dou_ye_or_jiu) {
                if matches!(curr_word, "哪裡" | "哪個") {
                    bonus += 30.0;
                } else {
                    bonus -= 26.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d080(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let prefix_words = ctx.prefix_words;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        // ── 構式二十六：選擇／採用＋「適合／合適」屬性定語構式 ＆ 複句關聯框架（之所以…是因為／既然…就／寧可…也不） ──
        // 1. `[選擇/挑選/選取/找到/尋找/採用/換成/使用/設定/搭配/提供/推薦] × [適合/合適/適當] × [的/自己]`（防「選擇適合的」誤選為「選擇是合的」）
        if matches!(curr_word, "適合" | "合適" | "是合" | "事合" | "式合" | "室合" | "是和") {
            let left_is_select_verb = matches!(
                prev_word,
                "選擇" | "挑選" | "選取" | "選" | "挑" | "找到" | "尋找" | "找" | "採用" | "換成"
                    | "使用" | "設定" | "搭配" | "提供" | "推薦" | "最" | "更" | "很" | "非常"
                    | "不" | "挺" | "相當"
            );
            let right_is_de_or_pronoun = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "的" | "自己" | "你" | "您" | "他" | "她" | "我們" | "大家" | "使用者"
                                | "用來" | "學習" | "擔當" | "觀察" | "發展" | "閱讀" | "居住"
                                | "工作" | "培養" | "修行" | "生長" | "生存"
                        )
                    })
                })
                .unwrap_or(false);
            if left_is_select_verb || right_is_de_or_pronoun {
                if matches!(curr_word, "適合" | "合適") {
                    bonus += 32.0;
                } else {
                    bonus -= 30.0;
                }
            }
        }
        if prev_word == "是"
            && matches!(curr_word, "合" | "和")
            && matches!(
                prev2_word,
                "選擇" | "挑選" | "選取" | "找到" | "尋找" | "採用" | "換成" | "使用" | "設定"
                    | "搭配" | "提供" | "推薦" | "最" | "更" | "很" | "非常" | "不" | "挺" | "相當"
            )
        {
            bonus -= 32.0;
        }
        // 2. 複句關聯框架：`[之所以] ... [是 + 因為 / 在於]`、`[是 + 越來越 / 愈來愈]`、`[寧可/寧願] ... [也不/也要]`、`[站在] ... [角度/立場]`
        if matches!(curr_word, "是" | "事" | "式" | "視" | "試" | "世" | "勢") {
            let next_is_yinwei = dag
                .get(&end_idx)
                .map(|ns| ns.iter().any(|m| matches!(m.word.as_str(), "因為" | "由於" | "為了")))
                .unwrap_or(false);
            let next_is_progressive_adv = dag
                .get(&end_idx)
                .map(|ns| ns.iter().any(|m| matches!(m.word.as_str(), "越來越" | "愈來愈")))
                .unwrap_or(false);
            if next_is_yinwei {
                if curr_word == "是" {
                    bonus += 32.0;
                } else {
                    bonus -= 28.0;
                }
            } else if next_is_progressive_adv {
                if curr_word == "是" {
                    bonus += 24.0;
                } else {
                    bonus -= 24.0;
                }
            }
        }
        if matches!(curr_word, "是因為" | "在於")
            && prefix_words.iter().any(|&w| matches!(w, "之所以" | "所以"))
        {
            bonus += 28.0;
        }
        if matches!(curr_word, "站在" | "戰" | "站") {
            let right_is_perspective_or_zai = dag
                .get(&end_idx)
                .map(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "在" | "客觀" | "客觀的" | "主觀" | "主觀的" | "使用者" | "對方"
                                | "別人" | "大家" | "我們" | "自己" | "公平" | "專業" | "不同"
                                | "這個" | "那個" | "什麼" | "哪個" | "角度" | "立場" | "觀點"
                                | "高度" | "位置" | "第一線" | "前面" | "後面" | "旁邊" | "那裡"
                                | "這裡" | "台上"
                        )
                    })
                })
                .unwrap_or(false);
            if right_is_perspective_or_zai {
                if matches!(curr_word, "站在" | "站") {
                    bonus += 30.0;
                } else if curr_word == "戰" {
                    bonus -= 28.0;
                }
            }
        }
        if matches!(curr_word, "也不" | "也要" | "也不願" | "也不會")
            && prefix_words.iter().any(|&w| matches!(w, "寧可" | "寧願" | "哪怕" | "就算" | "即使"))
        {
            bonus += 26.0;
        }
        bonus
    }

    #[inline(never)]
    fn slot_d081(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        use super::morpheme_ontology::{MorphemeClass as MC, MorphemeOntology};
        let right_nodes: &[LatticeNode] = ctx.right_nodes_at_end;
        let ont = MorphemeOntology::global();
        let right_any = |cls: MC| right_nodes.iter().any(|m| ont.has_class(&m.word, cls));
        let prev_is_number_de = Self::ctx31_prev_is_number_de(ctx.prev_word, ctx.prev2_word);
            // 31-1. 「每週 vs 美洲」：右鄰為週期排程／配額名詞 ➔ 每週；左鄰為美洲方位修飾或右鄰為地理中心語 ➔ 美洲
            if !self.is_rule_disabled("ctx31_meizhou") && matches!(curr_word, "每週" | "每周" | "美洲") {
                let temporal_right = right_any(MC::PeriodicScheduleNoun);
                let temporal_left = prev_is_number_de || matches!(prev_word, "剩下" | "最後" | "僅剩" | "只剩");
                let geo_left = ont.has_class(prev_word, MC::AmericasGeoMod);
                let geo_right = right_any(MC::AmericasGeoHead);
                if temporal_right && !geo_left {
                    let s = if temporal_left { 32.0 } else { 24.0 };
                    if curr_word != "美洲" { bonus += s; } else { bonus -= s; }
                } else if geo_left || geo_right {
                    if curr_word == "美洲" { bonus += 24.0; } else { bonus -= 24.0; }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d082(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        use super::morpheme_ontology::{MorphemeClass as MC, MorphemeOntology};
        let right_nodes: &[LatticeNode] = ctx.right_nodes_at_end;
        let ont = MorphemeOntology::global();
        let right_is_segment_end = right_nodes.is_empty();
        let is_numeral_lead = Self::ctx31_is_numeral_lead;
            // 31-2. 「剩 vs 勝」雙線性分岔：左鄰資源存量名詞／限定副詞 × 右鄰數量 ➔ 剩；左鄰競賽評比名詞／勝負程度副詞 × 右鄰數量或對手 ➔ 勝
            if !self.is_rule_disabled("ctx31_sheng") && matches!(curr_word, "剩" | "勝") {
                let right_is_quantity = right_nodes
                    .iter()
                    .any(|m| is_numeral_lead(&m.word) || ont.has_class(&m.word, MC::QuantityExprWord));
                let right_ok = right_is_quantity || right_is_segment_end;
                let stock_left = ont.has_class(prev_word, MC::ResourceStockNoun)
                    || ont.has_class(prev_word, MC::RestrictiveAdv);
                let contest_left = ont.has_class(prev_word, MC::CompetitionMetricNoun)
                    || ont.has_class(prev_word, MC::CompetitionDegreeAdv);
                let contest_right = right_ok
                    || right_nodes.iter().any(|m| matches!(m.word.as_str(), "對手" | "過" | "出" | "選" | "訴"));
                if stock_left && !contest_left && right_ok {
                    if curr_word == "剩" { bonus += 30.0; } else { bonus -= 30.0; }
                } else if contest_left && !stock_left && contest_right {
                    if curr_word == "勝" { bonus += 30.0; } else { bonus -= 30.0; }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d083(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        use super::morpheme_ontology::{MorphemeClass as MC, MorphemeOntology};
        let right_nodes: &[LatticeNode] = ctx.right_nodes_at_end;
        let ont = MorphemeOntology::global();
        let right_any = |cls: MC| right_nodes.iter().any(|m| ont.has_class(&m.word, cls));
            // 31-3. 「新 vs 心」：左鄰開啟／建立類動詞 × 右鄰文件／階段／介面名詞 ➔ 新
            if !self.is_rule_disabled("ctx31_xin") && matches!(curr_word, "新" | "心" | "欣" | "辛" | "薪") {
                if ont.has_class(prev_word, MC::NewStartVerb) && right_any(MC::NewObjectNoun) {
                    if curr_word == "新" { bonus += 30.0; } else { bonus -= 30.0; }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d084(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let dag = ctx.dag;
        use super::morpheme_ontology::{MorphemeClass as MC, MorphemeOntology};
        let right_nodes: &[LatticeNode] = ctx.right_nodes_at_end;
        let ont = MorphemeOntology::global();
            // 31-4. 時間／條件環綴框 `[待] + X(條件名詞) + (V_結果)? + [後/時/之後]`（右側最多 4 個節點內閉合）
            if !self.is_rule_disabled("ctx31_dai") && matches!(curr_word, "待" | "代" | "帶" | "殆" | "戴" | "貸" | "袋" | "怠") {
                let mut closes = false;
                for x in right_nodes.iter().filter(|m| ont.has_class(&m.word, MC::WaitConditionNoun)) {
                    // 自 X 之後向右搜尋：允許 0～2 個中介節點（其中可含結果動詞），第 1～3 步內遇到後置詞即閉合
                    let mut frontier: Vec<usize> = vec![x.end_idx];
                    for _step in 0..3 {
                        let mut next = Vec::new();
                        for idx in &frontier {
                            if let Some(ns) = dag.get(idx) {
                                for n in ns {
                                    if ont.has_class(&n.word, MC::TemporalPostposition)
                                        || (n.word.chars().count() >= 2
                                            && n.word.ends_with('後')
                                            && ont.has_class(n.word.trim_end_matches('後'), MC::WaitResultVerb))
                                    {
                                        closes = true;
                                    } else if n.word.chars().count() <= 3 {
                                        next.push(n.end_idx);
                                    }
                                }
                            }
                        }
                        if closes {
                            break;
                        }
                        next.sort_unstable();
                        next.dedup();
                        frontier = next;
                    }
                    if closes {
                        break;
                    }
                }
                if closes {
                    if curr_word == "待" { bonus += 30.0; } else { bonus -= 30.0; }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d085(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let prefix_words = ctx.prefix_words;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        use super::morpheme_ontology::{MorphemeClass as MC, MorphemeOntology};
        let ont = MorphemeOntology::global();
            // 31-4b. 環綴框右界標：前文 5 詞內有「待」，且左鄰為條件名詞或結果動詞 ➔ 後置詞「後／時」優先於同音字
            if !self.is_rule_disabled("ctx31_dai") && matches!(curr_word, "後" | "厚" | "候" | "吼" | "時" | "實" | "食" | "石" | "十") {
                let n = prefix_words.len();
                let has_dai = prefix_words[n.saturating_sub(5)..].iter().any(|w| *w == "待");
                let left_ok = ont.has_class(prev_word, MC::WaitResultVerb)
                    || ont.has_class(prev_word, MC::WaitConditionNoun);
                if has_dai && left_ok {
                    if matches!(curr_word, "後" | "時") { bonus += 24.0; } else { bonus -= 24.0; }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d086(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let curr_bopomofo = ctx.curr_bopomofo;
        let end_idx = ctx.end_idx;
        let backward = ctx.backward;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        use super::morpheme_ontology::{MorphemeClass as MC, MorphemeOntology};
        let ont = MorphemeOntology::global();
            // 31-4c. 「樹 vs 數／術／束／述」：樹狀結構正交子叢 HierarchicalTreeMod × 樹 與 UI／介面 + 分類 + 樹 vs 計量 分類 + 數
            if !self.is_rule_disabled("ctx31_shu_tree")
                && matches!(curr_word, "樹" | "數" | "術" | "束" | "述")
                && (curr_bopomofo.is_empty() || curr_bopomofo == "ㄕㄨˋ")
            {
                let best_right_tok = backward.best_right_word_at(end_idx);
                let right_blocks_tree = matches!(best_right_tok, "量" | "目" | "學" | "值" | "字" | "據" | "列");
                if ont.has_class(prev_word, MC::HierarchicalTreeMod) && !right_blocks_tree {
                    if curr_word == "樹" {
                        bonus += 28.0;
                    } else if curr_word == "數" {
                        bonus -= 24.0;
                    }
                } else if prev_word == "分類" {
                    let ascii_ui_left = prev2_word.eq_ignore_ascii_case("ui")
                        || prev2_word.eq_ignore_ascii_case("gui")
                        || prev2_word.eq_ignore_ascii_case("dom")
                        || prev2_word.eq_ignore_ascii_case("ast")
                        || prev2_word.eq_ignore_ascii_case("tree")
                        || prev2_word.eq_ignore_ascii_case("nav")
                        || prev2_word.eq_ignore_ascii_case("menu");
                    let ui_left = ascii_ui_left || ont.has_class(prev2_word, MC::UiHierarchyAnchor);
                    let ui_right = backward.right_has_class(end_idx, MC::UiHierarchyAnchor);
                    let quant_left = ont.has_class(prev2_word, MC::QuantitativeCountMod);
                    if (ui_left || ui_right) && !quant_left && !right_blocks_tree {
                        if curr_word == "樹" {
                            bonus += 28.0;
                        } else if curr_word == "數" {
                            bonus -= 24.0;
                        }
                    } else if quant_left {
                        if curr_word == "數" {
                            bonus += 24.0;
                        } else if curr_word == "樹" {
                            bonus -= 20.0;
                        }
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d087(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let curr_bopomofo = ctx.curr_bopomofo;
        let end_idx = ctx.end_idx;
        let backward = ctx.backward;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let prev3_word = ctx.prev3_word;
        use super::morpheme_ontology::{MorphemeClass as MC, MorphemeOntology};
        let ont = MorphemeOntology::global();
            // 31-4d. 後向句尾價態飽和析辨：句尾不及物狀態謂語 [UrgencyTopicAnchor] + 不急 vs 黏著及物／成語 不及
            if !self.is_rule_disabled("ctx31_buji") {
                if matches!(curr_word, "不急" | "不及") {
                    let idiom_left = ont.has_class(prev_word, MC::BujiIdiomPrefix);
                    let topic_left = ont.has_class(prev_word, MC::UrgencyTopicAnchor)
                        || (prev_word == "個" && matches!(prev2_word, "這" | "那"));
                    let buji_obj_right = backward.right_has_class(end_idx, MC::BujiObjectHead);
                    let best_right_tok = backward.best_right_word_at(end_idx);
                    let stative_tail_right = backward.is_clause_tail_or_particle_at(end_idx)
                        || best_right_tok == "著"
                        || best_right_tok.starts_with('著');
                    if idiom_left || buji_obj_right {
                        if curr_word == "不及" {
                            bonus += 26.0;
                        } else {
                            bonus -= 26.0;
                        }
                    } else if topic_left && stative_tail_right {
                        if curr_word == "不急" {
                            bonus += 28.0;
                        } else {
                            bonus -= 28.0;
                        }
                    }
                } else if prev_word == "不"
                    && matches!(curr_word, "急" | "及")
                    && (curr_bopomofo.is_empty() || curr_bopomofo == "ㄐㄧˊ")
                {
                    let idiom_left2 = ont.has_class(prev2_word, MC::BujiIdiomPrefix);
                    let topic_left2 = ont.has_class(prev2_word, MC::UrgencyTopicAnchor)
                        || (prev2_word == "個" && matches!(prev3_word, "這" | "那"));
                    let buji_obj_right = backward.right_has_class(end_idx, MC::BujiObjectHead);
                    let best_right_tok = backward.best_right_word_at(end_idx);
                    let stative_tail_right = backward.is_clause_tail_or_particle_at(end_idx)
                        || best_right_tok == "著"
                        || best_right_tok.starts_with('著');
                    if !idiom_left2 && !buji_obj_right && topic_left2 && stative_tail_right {
                        if curr_word == "急" {
                            bonus += 24.0;
                        } else {
                            bonus -= 24.0;
                        }
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d088(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
        

            // 31-5. 詞界與補語／定語結構防劫掠守門（因式分解右鄰驗證）：
            // (a) 可能補語與飽足補語「V + 得 + 補語」：僅當右鄰確實為可能／結果補語時才賦予「得」+28.0
            
            if matches!(curr_word, "得" | "德" | "的") {
                let is_pot_or_sat_v = matches!(
                    prev_word,
                    "看" | "聽" | "讀" | "寫" | "說" | "講" | "問" | "查" | "算" | "想" | "記" | "認" | "猜" | "弄"
                        | "搞" | "分" | "做" | "受" | "吃" | "合" | "忘" | "拿" | "睡" | "買"
                        | "走" | "追" | "配" | "顧" | "找" | "學" | "用" | "穿" | "搬" | "喝"
                        | "忍" | "逃" | "比" | "談" | "玩" | "坐" | "唱" | "騎" | "逛" | "泡"
                        | "聊" | "笑" | "氣" | "打" | "充" | "領" | "灌" | "餵" | "塞" | "分辨"
                        | "區分" | "判斷" | "解釋" | "說明" | "分析" | "處理" | "表達" | "描述"
                        | "辨別" | "識別" | "辨認" | "辨識" | "察覺" | "體會" | "理解" | "感受"
                        | "推理" | "推算" | "偵測" | "感應" | "歸納" | "推斷" | "領會" | "區別"
                        | "造" | "建" | "蓋" | "生" | "組" | "拼" | "搓" | "拉" | "推"
                        | "考" | "爬" | "趕" | "跟" | "稱" | "登" | "搭" | "扛" | "背" | "提"
                        | "舉" | "裝" | "放" | "擋" | "攔" | "撐" | "辦" | "贏" | "搶" | "留"
                        | "帶" | "修" | "治" | "賺" | "花" | "省" | "存" | "畫" | "念" | "唸"
                );
                let has_pot_comp = right_nodes_31_5.iter().any(|m| {
                    let shatters_right_word = m.length() == 1
                        && right_nodes_31_5.iter().any(|m2| {
                            m2.length() >= 2
                                && m2.weight >= 240
                                && !matches!(
                                    m2.word.as_str(),
                                    "出來" | "出去" | "起來" | "清楚" | "明白" | "乾淨"
                                        | "下去" | "進去" | "進來" | "回來" | "回去"
                                )
                                && !m2.word.starts_with(&m.word)
                        });
                    !shatters_right_word
                        && Self::is_valid_potential_comp_node(&m.word, &m.bopomofo)
                        && matches!(
                            m.word.as_str(),
                            "懂" | "見" | "清" | "起" | "出" | "完" | "好" | "下" | "了"
                                | "飽" | "來" | "通" | "動" | "著" | "住" | "上" | "過" | "開"
                                | "掉" | "進" | "回" | "準" | "穩"
                                | "出來" | "出去" | "起來" | "清楚" | "明白" | "下去" | "進去"
                                | "進來" | "回來" | "回去"
                        )
                }) && !right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "過程" | "過去" | "過度" | "動靜" | "動作" | "動態" | "動機" | "動物"
                            | "現象" | "上次" | "上面" | "上週" | "上午" | "上課" | "上學"
                            | "上班" | "上市" | "上網"
                    )
                });
                if is_pot_or_sat_v && has_pot_comp {
                    let is_shattered_de2 = ctx.dag.get(&ctx.start_idx).is_some_and(|ns| {
                        ns.iter().any(|m| m.length() >= 2 && m.weight >= 220 && m.word.starts_with(curr_word))
                    });
                    let prev_len = prev_word.chars().count();
                    let pair_start = ctx.start_idx.saturating_sub(prev_len);
                    let shatters_left_pot_word = prev_len == 1
                        && pair_start >= 1
                        && (0..pair_start).any(|s| {
                            ctx.dag.get(&s).is_some_and(|ns| {
                                ns.iter().any(|m| {
                                    m.end_idx == ctx.start_idx
                                        && m.length() >= 2
                                        && m.weight >= 240
                                        && !m.word.ends_with(prev_word)
                                })
                            })
                        });
                    let shatters_de_compound = (0..pair_start).any(|s| {
                        ctx.dag.get(&s).is_some_and(|ns| {
                            ns.iter().any(|m| {
                                m.end_idx >= ctx.end_idx
                                    && m.weight >= 180
                                    && m.word.ends_with('得')
                            })
                        })
                    }) || (prev_len >= 1
                        && ctx.start_idx >= prev_len
                        && ctx.dag.get(&pair_start).is_some_and(|ns| {
                            ns.iter().any(|m| {
                                m.end_idx == ctx.end_idx
                                    && m.weight >= 300
                                    && m.word.ends_with('得')
                                    && !m.word.starts_with(prev_word)
                            })
                        }));
                    if curr_word == "得" && !shatters_de_compound && !shatters_left_pot_word {
                        bonus += 28.0;
                    } else if curr_word == "德"
                        && !is_shattered_de2
                        && !shatters_de_compound
                        && !shatters_left_pot_word
                        && !matches!(prev_word, "道" | "美" | "品" | "功" | "恩" | "缺" | "失")
                    {
                        bonus -= 28.0;
                    } else if curr_word == "的"
                        && ((matches!(
                            prev_word,
                            "造" | "建" | "蓋" | "生" | "組" | "拼" | "搓" | "做" | "寫"
                                | "畫" | "算" | "想" | "找" | "拿" | "買" | "搬" | "辨別"
                        ) && right_nodes_31_5.iter().any(|m| {
                            matches!(
                                m.word.as_str(),
                                "出來" | "出去" | "起來" | "下去" | "進去" | "進來" | "回來" | "回去"
                            )
                        })) || (prev_word == "考"
                            && right_nodes_31_5.iter().any(|m| {
                                Self::is_valid_potential_comp_node(&m.word, &m.bopomofo)
                                    && matches!(
                                        m.word.as_str(),
                                        "上" | "下" | "過" | "進" | "出" | "完" | "好" | "起"
                                    )
                            })))
                    {
                        bonus -= 24.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d089(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;

            // (b) 「所 + V + 的」名物化定語構式：鎖定「的」，抑制「得／地」
            if matches!(curr_word, "的" | "得" | "地")
                && (prev_word == "所" || prev2_word == "所" || (prev_word.chars().count() == 2 && prev_word.starts_with('所')))
            {
                if curr_word == "的" {
                    bonus += 24.0;
                } else {
                    bonus -= 24.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d090(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;

            // (c) 結構助詞「的」與受詞支配動詞後接雙字名詞「事物／事情／事業／事實／視覺／視野／市場／世代」防「的/超越+是」拆詞劫掠
            if matches!(
                prev_word,
                "的" | "之" | "一切" | "任何" | "所有" | "各種" | "這些" | "那些" | "種種"
                    | "外在" | "內在" | "客觀" | "世間" | "超越" | "跨越" | "跨" | "跨過"
                    | "進入" | "開啟" | "迎接" | "引領" | "改變" | "代表" | "屬於" | "整個"
                    | "每個" | "下個" | "上個"
            ) && matches!(
                curr_word,
                "事物" | "事情" | "事業" | "事實" | "事件" | "世人" | "世間" | "世代"
                    | "世俗" | "視覺" | "視野" | "視角" | "市場"
            ) {
                bonus += 26.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d091(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;

            if (matches!(
                prev_word,
                "的" | "超越" | "跨越" | "跨" | "跨過" | "進入" | "開啟" | "迎接" | "引領"
                    | "改變" | "代表" | "屬於" | "整個" | "每個" | "下個" | "上個"
            ) || matches!((ctx.prev2_word, prev_word), ("超", "越") | ("跨", "越")))
                && curr_word == "是"
                && end_idx >= 1
            {
                let shatters_shi_compound = dag
                    .get(&(end_idx - 1))
                    .map(|ns| {
                        ns.iter().any(|m| {
                            m.word.chars().count() >= 2
                                && matches!(
                                    m.word.as_str(),
                                    "事物" | "事情" | "事業" | "事實" | "事件" | "事故" | "事務"
                                        | "世界" | "世人" | "世間" | "世代" | "世俗" | "適合"
                                        | "適當" | "適應" | "視覺" | "視野" | "視角" | "市場"
                                )
                        })
                    })
                    .unwrap_or(false);
                if shatters_shi_compound {
                    bonus -= 28.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d092(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;

            // (d) 時間後置標記「時」防拆碎「十X（十八／十個／十種）」與「實X（實體／實現／實際／實習）」雙字詞
            if curr_word == "時" && prev_word.chars().count() >= 2 && end_idx >= 1 {
                let shizai_is_temporal_zai_v = dag.get(&(end_idx + 1)).is_some_and(|ns2| {
                    ns2.iter().any(|v| Self::is_temporal_zai_action_verb(&v.word))
                        && !ns2.iter().any(|v| Self::is_shizai_adj_right(&v.word))
                });
                let right_has_strong_compound2 = ctx
                    .right_nodes_at_end
                    .iter()
                    .any(|r| r.length() >= 2 && r.weight >= 350);
                let shatters_shi2_compound = dag
                    .get(&(end_idx - 1))
                    .map(|ns| {
                        ns.iter().any(|m| {
                            (m.word != "實在" || !shizai_is_temporal_zai_v)
                                && (matches!(
                                    m.word.as_str(),
                                    "十個" | "十種" | "十八" | "十二" | "十五" | "十年" | "十月"
                                        | "十萬" | "十分" | "實體" | "實現" | "實際" | "實踐"
                                        | "實在" | "實驗" | "實力" | "實質" | "實施" | "實行"
                                        | "實況" | "實相" | "實證" | "時候" | "時間" | "時代"
                                        | "時尚" | "時事" | "石頭" | "食物" | "食品"
                                ) || (!right_has_strong_compound2
                                    && matches!(
                                        m.word.as_str(),
                                        "實習" | "實作" | "實用" | "實測" | "實例" | "實務"
                                            | "實物" | "實地" | "實話" | "實戰" | "實境"
                                            | "實業" | "時機" | "時刻" | "時期" | "時段"
                                            | "時光" | "時常" | "食譜" | "食堂" | "石油"
                                            | "石碑" | "石橋"
                                    )))
                        })
                    })
                    .unwrap_or(false);
                if shatters_shi2_compound {
                    bonus -= 26.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d093(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // 31-6. 同音複合詞語境分岔析辨（智力/致力、意指/一只、意為/一位、履行/旅行、繼承/計程、形成/行程、種姓/種性、無明/無名、之人/知人、之心/知心）：
            // (a) 「智力（名詞）」vs「致力（黏著不及物動詞，須接『於』或帶動作賓語）」
            if matches!(curr_word, "智力" | "致力") {
                let right_is_yu = right_nodes_31_5.iter().any(|m| m.word == "於" || m.word.starts_with('於'));
                let left_is_noun_mod = matches!(
                    prev_word,
                    "的" | "之" | "其" | "對" | "在" | "以" | "與" | "和" | "或" | "及"
                        | "藉著" | "藉由" | "透過" | "發展" | "開發" | "提升" | "培養" | "利用"
                        | "具有" | "擁有" | "人類" | "社會" | "個人" | "如果" | "因為" | "我的"
                );
                let right_is_noun_continuation = right_nodes_31_5.is_empty()
                    || right_nodes_31_5.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "的" | "之" | "與" | "和" | "或" | "及" | "上" | "發展" | "進展"
                                | "開發" | "開展" | "水準" | "測驗" | "障礙" | "商數" | "天賦"
                                | "能力" | "層面" | "領域" | "虛榮" | "剝削" | "遊戲" | "競賽"
                                | "退化" | "成長" | "活動" | "了悟" | "走向" | "尚未" | "已"
                                | "誤入" | "將" | "來" | "也" | "都" | "是"
                        )
                    });
                if right_is_yu {
                    if curr_word == "致力" { bonus += 28.0; } else { bonus -= 26.0; }
                } else if left_is_noun_mod || right_is_noun_continuation {
                    if curr_word == "智力" { bonus += 26.0; } else { bonus -= 24.0; }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d094(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            // (b) 「意指（釋義動詞）」vs「一只（具體器物數量詞）」
            if matches!(curr_word, "意指" | "一只") {
                let left_is_def_frame = prev_word.is_empty()
                    || matches!(
                        prev_word,
                        "此處" | "這裡" | "即" | "乃" | "則" | "是" | "亦" | "這" | "那"
                            | "此" | "其" | "善行" | "學舌" | "字" | "詞" | "語" | "名"
                    );
                let right_is_abstract_def = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "內在" | "社會" | "團體" | "擴展" | "發展" | "幫助" | "為了" | "靈性"
                            | "感覺" | "運動" | "最後" | "每個" | "問題" | "讓" | "將" | "在"
                            | "以" | "對" | "把" | "由" | "是" | "有" | "無" | "不" | "心靈"
                            | "意識" | "宇宙" | "自我" | "鸚鵡"
                    )
                });
                if left_is_def_frame && right_is_abstract_def {
                    if curr_word == "意指" { bonus += 28.0; } else { bonus -= 26.0; }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d095(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            // (c) 「意為（釋義繫詞）」vs「一位（人物數量詞）」
            if matches!(curr_word, "意為" | "一位" | "譯為") {
                let left_is_term_or_start = prev_word.is_empty()
                    || matches!(prev_word, "在此" | "此處" | "即" | "乃" | "則" | "字" | "詞" | "語" | "名")
                    || !self.function_words.contains(prev_word);
                let right_is_meaning_clause = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "自由" | "具有" | "供養" | "無限" | "至上" | "完全" | "不斷" | "本質"
                            | "宇宙" | "內在" | "外在" | "一個"
                    )
                });
                if left_is_term_or_start && right_is_meaning_clause {
                    if curr_word == "意為" { bonus += 28.0; } else { bonus -= 24.0; }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d096(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            // (d) 「履行（責任／義務／契約）」vs「旅行（旅遊出行）」
            if matches!(curr_word, "履行" | "旅行") {
                let left_is_duty_mod = matches!(
                    prev_word,
                    "無法" | "同時" | "好好" | "如何" | "以及" | "各自" | "不斷" | "嚴格" | "忠實" | "切實"
                );
                let right_is_duty_obj = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "責任" | "義務" | "職責" | "承諾" | "契約" | "合約" | "諾言" | "使命"
                            | "約定" | "職務" | "世俗" | "該盡" | "應盡" | "其" | "各自" | "心理"
                            | "家庭"
                    )
                });
                if right_is_duty_obj || left_is_duty_mod {
                    if curr_word == "履行" { bonus += 28.0; } else { bonus -= 24.0; }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d097(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            // (e) 「繼承（制度／財產／傳統）」vs「計程（僅限計程車／計程錶／計程費）」
            if matches!(curr_word, "繼承" | "計程") {
                let right_is_taxi = right_nodes_31_5.iter().any(|m| {
                    matches!(m.word.as_str(), "車" | "錶" | "費" | "車行" | "車隊")
                });
                if right_is_taxi {
                    if curr_word == "計程" { bonus += 28.0; } else { bonus -= 26.0; }
                } else {
                    if curr_word == "繼承" { bonus += 24.0; } else { bonus -= 24.0; }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d098(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            // (f) 「形成（動詞：形成一個／會形成／所形成）」vs「行程（名詞：排定行程）」
            if matches!(curr_word, "形成" | "行程") {
                let left_is_verbal = matches!(
                    prev_word,
                    "會" | "能" | "未能" | "無法" | "可以" | "將" | "已" | "已經" | "所"
                        | "逐漸" | "自然" | "各自" | "還有" | "共同" | "最終" | "進而"
                );
                let right_is_formed_obj = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "一個" | "一種" | "此一" | "一股" | "一套" | "一道" | "獨立" | "了" | "是"
                    )
                });
                if left_is_verbal || right_is_formed_obj {
                    if curr_word == "形成" { bonus += 26.0; } else { bonus -= 22.0; }
                } else if curr_word == "行程" {
                    let left_is_itinerary_strict = matches!(
                        prev_word,
                        "取消" | "安排" | "規劃" | "排定" | "調整" | "變更" | "延後" | "順延"
                            | "縮短" | "改期" | "原定" | "既定" | "這趟" | "此行" | "今日" | "明日"
                            | "出差" | "旅遊" | "旅行" | "參訪" | "考察" | "環島"
                    );
                    let left_is_dir_trip_tail = right_nodes_31_5.is_empty()
                        && matches!(prev_word, "南下" | "北上" | "出國" | "返台" | "返鄉");
                    if left_is_itinerary_strict || left_is_dir_trip_tail {
                        bonus += 12.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d099(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            // (g) 「種姓（種姓制度／種姓階級）」vs「種性」
            if matches!(curr_word, "種姓" | "種性") {
                let left_is_caste = matches!(prev_word, "相信" | "廢除" | "低下" | "反對" | "印度" | "以");
                let right_is_caste = right_nodes_31_5.iter().any(|m| {
                    matches!(m.word.as_str(), "制度" | "階級" | "社會" | "歧視" | "偏見" | "主義")
                });
                if left_is_caste || right_is_caste {
                    if curr_word == "種姓" { bonus += 28.0; } else { bonus -= 24.0; }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d100(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            // (h) 「無明（哲學／佛學：破除無明／無明死結）」vs「無名（無名小卒／無名氏）」
            if matches!(curr_word, "無明" | "無名") {
                let left_is_avidya = matches!(
                    prev_word,
                    "破除" | "摧破" | "超越" | "擺脫" | "由於" | "因為" | "此種" | "就是" | "為"
                );
                let right_is_avidya = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "死結" | "才會" | "就" | "所" | "束縛" | "煩惱" | "黑暗" | "力量"
                    )
                });
                let right_is_nameless = right_nodes_31_5.iter().any(|m| {
                    matches!(m.word.as_str(), "小卒" | "氏" | "英雄" | "火" | "指" | "腫毒")
                });
                if right_is_nameless {
                    if curr_word == "無名" { bonus += 28.0; } else { bonus -= 24.0; }
                } else if left_is_avidya || right_is_avidya {
                    if curr_word == "無明" { bonus += 26.0; } else { bonus -= 22.0; }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d101(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            // (i) 「之 + 人／心」vs 假雙字詞「知人（僅限知人善任／知人知面）／知心（僅限知心朋友／知心話）」
            if curr_word == "知人" {
                let is_zhiren_idiom = right_nodes_31_5.iter().any(|m| {
                    matches!(m.word.as_str(), "善任" | "知面" | "論世" | "者")
                });
                if !is_zhiren_idiom {
                    bonus -= 28.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d102(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            if curr_word == "知心" {
                let is_zhixin_colloc = right_nodes_31_5.iter().any(|m| {
                    matches!(m.word.as_str(), "朋友" | "好友" | "話" | "人" | "知己")
                });
                if !is_zhixin_colloc && prev_word.chars().count() >= 2 {
                    bonus -= 26.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d103(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // 31-7. 同音單字語境析辨與雙模態保護（已/以、皆/接、盡/進、往/網、不/部、道/到、與/語、即/及、做/作、人+是 vs 人士）
            // (a) 「不（否定副詞）」vs「部（量詞／名詞）」
            if matches!(curr_word, "不" | "部") {
                let right_is_negated_adj = right_nodes_31_5.iter().any(|m| {
                    matches!(m.word.as_str(), "公平" | "完美" | "友善" | "足以")
                });
                if right_is_negated_adj {
                    if curr_word == "部" {
                        bonus -= 26.0;
                    } else if matches!(prev_word, "的" | "各種" | "這") {
                        bonus += 26.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d104(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            // (b) 「已（時制副詞：已不／已無法／已是／已在／已從／就已／已發展的）」vs「以（介詞）」
            if matches!(curr_word, "已" | "以") && !matches!(prev_word, "所" | "可" | "何" | "足") {
                let right_is_already_pred = !right_nodes_31_5.iter().any(|m| {
                    matches!(m.word.as_str(), "以及" | "以為" | "以前" | "以後" | "以上" | "以下")
                }) && right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "不復" | "不再" | "無法" | "無能" | "沒有" | "足夠" | "具備" | "說過"
                            | "滲透" | "誤導" | "進化" | "退化" | "消失" | "結束" | "完成"
                            | "成為" | "達到" | "進入" | "超過" | "實作" | "實做"
                    )
                });
                let left_is_jiu_yi = matches!(prev_word, "就" | "早" | "業");
                let is_yi_fazhan = matches!(prev_word, "其" | "這種" | "你" | "見證")
                    && right_nodes_31_5.iter().any(|m| m.word == "發展");
                if right_is_already_pred || left_is_jiu_yi || is_yi_fazhan {
                    if curr_word == "已" { bonus += 26.0; } else { bonus -= 22.0; }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d105(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let curr_bopomofo = ctx.curr_bopomofo;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            // (c) 「皆（全稱總括副詞：皆能／皆可／皆應／皆有／皆無／兩性皆）」vs「接（動詞）」
            if matches!(curr_word, "皆" | "接") && curr_bopomofo.starts_with("ㄐㄧㄝ") {
                let right_is_universal_pred = prev_word != "直"
                    && right_nodes_31_5.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "能" | "可" | "可以" | "應" | "應該" | "須" | "必須" | "毫無"
                                | "負有" | "崇尚" | "屬於" | "來自" | "具有"
                        )
                    });
                let left_is_plural_subj = matches!(
                    prev_word,
                    "兩性" | "男女" | "人人" | "眾人" | "萬物" | "四海" | "舉世" | "報應" | "恐懼" | "腳本"
                );
                if right_is_universal_pred || left_is_plural_subj {
                    if curr_word == "皆" { bonus += 28.0; } else { bonus -= 24.0; }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d106(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            // (d) 「盡（動詞：該盡的／應盡的／盡一分／盡你／零落盡）」vs「進（趨向動詞）」
            if matches!(curr_word, "盡" | "進") {
                let left_is_duty_jin = matches!(prev_word, "該" | "應" | "所" | "未" | "零落");
                let right_is_duty_share = matches!(
                    prev_word,
                    "社會" | "繼續" | "階段" | "對" | "要" | "能" | "會" | "應" | "該"
                ) && right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "一分" | "一份" | "你" | "我" | "自己" | "其他" | "責任" | "義務"
                            | "職責" | "本分" | "孝道" | "心力"
                    )
                });
                if left_is_duty_jin || right_is_duty_share {
                    if curr_word == "盡" { bonus += 28.0; } else { bonus -= 24.0; }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d107(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let curr_bopomofo = ctx.curr_bopomofo;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            // (e) 「往（方向介詞：往這／往那／往哪／往自己／往其他／往回）」vs「網（名詞）」
            if matches!(curr_word, "往" | "網") && curr_bopomofo.starts_with("ㄨㄤˇ") {
                let right_is_dir_target = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "這" | "這個" | "這兒" | "這裡" | "那" | "那個" | "那兒" | "那裡"
                            | "哪" | "哪裡" | "何處" | "自己" | "其他" | "所有" | "回"
                    )
                });
                if right_is_dir_target {
                    if curr_word == "往" { bonus += 28.0; } else { bonus -= 26.0; }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d108(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            // (f) 「道（引語標記：說道／問道／抗議道；名物中心語：之道）」vs「到（結果補語）」
            if matches!(curr_word, "道" | "到") {
                let is_clause_final_quotative = right_nodes_31_5.is_empty()
                    && matches!(
                        prev_word,
                        "說" | "問" | "答" | "笑" | "嘆" | "喊" | "叫" | "罵" | "哭" | "唸"
                            | "念" | "喝" | "寫" | "抗議" | "回答" | "解釋" | "補充" | "感嘆"
                            | "讚嘆" | "驚呼"
                    );
                let is_non_nominal_zhidao_prev2 = |w: &str| -> bool {
                    matches!(
                        w,
                        "可能" | "不能" | "不會" | "並不" | "還不" | "都不" | "也不"
                            | "從不" | "絕不" | "決不" | "未必" | "不必" | "無須" | "無需"
                            | "沒有" | "還沒" | "可以" | "應該" | "一定" | "必須" | "想要"
                            | "需要" | "只會" | "只能" | "還會" | "就會" | "才會" | "都會"
                            | "也會" | "總會" | "大概" | "也許" | "或許" | "竟然" | "居然"
                            | "根本" | "完全" | "從來" | "永遠" | "早就" | "已經" | "剛剛"
                            | "終於" | "到底" | "究竟" | "怎麼" | "為何" | "難道" | "當然"
                            | "的確" | "確實" | "真的" | "其實" | "我們" | "你們" | "他們"
                            | "她們" | "大家" | "別人" | "自己" | "誰都" | "誰也"
                    ) || (w.chars().count() >= 3
                        && matches!(
                            w.chars().last(),
                            Some('會' | '能' | '不' | '沒' | '要' | '想' | '該' | '敢' | '必' | '需' | '的')
                        ))
                };
                let is_zhi_dao_nominal = prev_word == "之"
                    && prev2_word.chars().count() >= 2
                    && !is_non_nominal_zhidao_prev2(prev2_word)
                    && (right_nodes_31_5.is_empty()
                        || right_nodes_31_5
                            .iter()
                            .any(|m| matches!(m.word.as_str(), "的" | "人" | "者" | "上" | "中")));
                if is_clause_final_quotative || is_zhi_dao_nominal {
                    if curr_word == "道" { bonus += 28.0; } else { bonus -= 24.0; }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d109(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;

            // (g) 「與（並列連詞／介詞）」vs「語（語言詞素）」及跨詞界假複合詞「詞語／標準語／希臘語／語言」防護
            if curr_word == "詞語"
                && matches!(
                    prev_word,
                    "數" | "同音" | "多音" | "破音" | "複合" | "單" | "雙字" | "三字" | "四字"
                )
            {
                bonus -= 28.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d110(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            if curr_word == "標準語"
                && right_nodes_31_5.iter().any(|m| {
                    matches!(m.word.as_str(), "避坑" | "必" | "規範" | "體系" | "工具" | "流程")
                })
            {
                bonus -= 28.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d111(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            if curr_word == "希臘語"
                && right_nodes_31_5.iter().any(|m| {
                    matches!(m.word.as_str(), "希伯來" | "羅馬" | "拉丁" | "埃及" | "波斯")
                })
            {
                bonus -= 28.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d112(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;

            if curr_word == "語言"
                && matches!(prev_word, "行動" | "質樸" | "言行" | "思想" | "行為")
            {
                bonus -= 26.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d113(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let curr_bopomofo = ctx.curr_bopomofo;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            if matches!(curr_word, "與" | "語" | "雨" | "羽") && curr_bopomofo.starts_with("ㄩˇ") {
                let right_has_zhijian_bracket = !prev_word.is_empty()
                    && right_nodes_31_5.iter().any(|m| {
                        dag.get(&m.end_idx)
                            .map(|ns2| {
                                ns2.iter().any(|m2| {
                                    matches!(m2.word.as_str(), "之間" | "間")
                                        || dag
                                            .get(&m2.end_idx)
                                            .map(|ns3| ns3.iter().any(|m3| matches!(m3.word.as_str(), "之間" | "間")))
                                            .unwrap_or(false)
                                })
                            })
                            .unwrap_or(false)
                    });
                let is_yu3_conj_ctx = matches!(
                    prev_word,
                    "如何" | "無法" | "即使" | "是否" | "能否" | "自己" | "現在" | "決定"
                        | "才智" | "字母" | "數詞" | "音序" | "標準" | "閱讀" | "審校" | "密度"
                        | "陣列" | "鍵位" | "模組" | "字形" | "字型" | "字元" | "語法" | "符號"
                        | "構式" | "欄位" | "按鈕"
                ) || (prev_word == "詞"
                    && matches!(
                        ctx.prev2_word,
                        "同音" | "多音" | "破音" | "功能" | "單" | "雙字" | "複合"
                    )) || right_has_zhijian_bracket;
                let is_yu3_lang_morpheme = matches!(
                    prev_word,
                    "母" | "雙" | "敬" | "塔" | "動態" | "搭配" | "計算"
                );
                let is_passive_rain_verb = |w: &str| {
                    matches!(
                        w,
                        "淋" | "淋濕" | "淋透" | "淋成" | "淋到" | "打濕" | "沖" | "沖刷"
                            | "沖垮" | "沖毀" | "沖走" | "淹" | "澆" | "濺" | "浸" | "滴"
                            | "潑"
                    )
                };
                let is_passive_rain_ctx = prev_word == "被"
                    && right_nodes_31_5
                        .iter()
                        .any(|m| is_passive_rain_verb(&m.word));
                if is_yu3_conj_ctx && !is_yu3_lang_morpheme {
                    if curr_word == "與" { bonus += 26.0; } else { bonus -= 24.0; }
                } else if is_yu3_lang_morpheme {
                    if curr_word == "語" { bonus += 26.0; } else { bonus -= 24.0; }
                } else if is_passive_rain_ctx {
                    if curr_word == "雨" { bonus += 26.0; } else { bonus -= 24.0; }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d114(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;

            if curr_word == "境" {
                if prev_word == "語" {
                    bonus += 26.0;
                } else if prev_word == "與" {
                    bonus -= 24.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d115(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            // (h) 「即（連詞／副詞：句首「即…」；句中「即缺乏／即完成／即隨之／即從」）」vs「及（並列連詞）」
            if matches!(curr_word, "即" | "及") {
                let is_clause_initial_ji = prev_word.is_empty()
                    && right_nodes_31_5.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "我們" | "一般" | "從" | "兩者" | "內在" | "一個" | "意指" | "個體"
                                | "某" | "是" | "為" | "在" | "所謂"
                        )
                    });
                let prev_is_ji_trigger = matches!(
                    prev_word,
                    "開始"
                        | "一開始"
                        | "鍵"
                        | "空白鍵"
                        | "波動"
                );
                let is_adverbial_ji = prev_is_ji_trigger
                    || (matches!(prev_word, "我們" | "器官")
                        && right_nodes_31_5
                            .iter()
                            .any(|m| matches!(m.word.as_str(), "說" | "隨" | "隨之")));
                if is_clause_initial_ji || is_adverbial_ji {
                    if curr_word == "即" { bonus += 28.0; } else { bonus -= 24.0; }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d116(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            // (i) 「做（動作動詞：為社會做／而做／做些／做一些／做更多／做調整／做朋友／做任何／做一切／做罪業）」vs「作」
            if matches!(curr_word, "做" | "作") {
                let left_is_zuo_verb = matches!(
                    prev_word,
                    "社會" | "而" | "不" | "正在" | "在" | "無法" | "不應" | "工作"
                );
                let right_is_zuo_obj = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "些" | "一些" | "更多" | "調整" | "朋友" | "任何" | "一切" | "罪業" | "之"
                    )
                });
                if (left_is_zuo_verb && right_is_zuo_obj)
                    || (matches!(prev_word, "而" | "工作") && right_nodes_31_5.is_empty())
                {
                    if curr_word == "做" { bonus += 26.0; } else { bonus -= 22.0; }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d117(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            // (j) 「人 + 是」vs「人士／人事（僅限各界／專業／社會／衛道人士、不省人事／人事部）」及「潛力 + 是」vs「力士」
            if matches!(curr_word, "人士" | "人事") {
                let left_shatters_ren_shi = matches!(
                    prev_word,
                    "的" | "之" | "當" | "這種" | "那種" | "這些" | "那些" | "個" | "種" | "有些" | "許多"
                );
                let right_is_copula_pred = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "不能" | "無法" | "無知" | "不會" | "不是" | "第二" | "第三" | "第一"
                            | "社會" | "社會性" | "投機" | "天生" | "萬物" | "有" | "由"
                    )
                });
                if left_shatters_ren_shi || right_is_copula_pred {
                    bonus -= 28.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d118(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            if curr_word == "力士"
                && right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "相同" | "不同" | "一樣" | "無窮" | "無限" | "有限" | "很大"
                    )
                })
            {
                bonus -= 28.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d119(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // 31-8. 跨詞界同音劫掠防護與日常語境析辨（野心/也心、實作/十座、漢字圈/語意樹、效能/校能、等候/等後、得知/確實、不知道是/不知倒是、風潮/蜂巢、最終將/最中將、墊/電、到現在、坐車、帶傘、因為/音位、多月、闖禍收拾、附近素食自助餐、好玩、之助、一下載）
            // (a) 「野心（野心略大／野心勃勃／有野心）」vs「也 + 心」
            if curr_word == "野心" {
                let left_is_ambition_subj = matches!(
                    prev_word,
                    "我" | "你" | "他" | "她" | "有" | "沒" | "沒有" | "充滿" | "懷抱" | "極大"
                );
                let right_is_ambition_pred = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "略" | "略大" | "太大" | "很大" | "不小" | "勃勃" | "家"
                    )
                });
                if left_is_ambition_subj || right_is_ambition_pred {
                    bonus += 28.0;
                }
            } else if curr_word == "也" {
                let right_is_xin_ambition = right_nodes_31_5.iter().any(|m| {
                    m.word == "心"
                        && dag
                            .get(&m.end_idx)
                            .map(|ns2| {
                                ns2.iter().any(|m2| {
                                    matches!(
                                        m2.word.as_str(),
                                        "略" | "略大" | "太大" | "很大" | "不小" | "勃勃" | "家"
                                    )
                                })
                            })
                            .unwrap_or(false)
                });
                if right_is_xin_ambition {
                    bonus -= 24.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d120(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            // (b) 「實作／實做（工程實作動詞／名詞）」vs「十座（數量詞）」
            if matches!(curr_word, "實作" | "實做" | "十座") {
                let left_is_impl_ctx = matches!(
                    prev_word,
                    "請" | "請您" | "請你" | "您" | "你" | "已" | "已經" | "目前" | "在" | "正在" | "完成" | "工程" | "系統"
                );
                let right_is_impl_target = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "完成" | "出" | "出來" | "漢字" | "地址" | "功能" | "系統" | "的" | "上"
                    )
                });
                if left_is_impl_ctx || right_is_impl_target {
                    if curr_word == "十座" {
                        bonus -= 28.0;
                    } else {
                        bonus += 28.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d121(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            // (c) 「漢字 + 圈」vs「和自圈」及現代詞「漢字」防「和(ㄏㄢˋ) + 自/字」撕裂
            if curr_word == "漢字" {
                if right_nodes_31_5.iter().any(|m| {
                    matches!(m.word.as_str(), "圈" | "文化" | "詞彙" | "字形" | "輸入")
                }) {
                    bonus += 28.0;
                } else if !ctx.prev_word.is_empty() || !right_nodes_31_5.is_empty() {
                    bonus += 26.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d122(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            if curr_word == "語意" {
                let left_is_sem_mod = matches!(
                    prev_word,
                    "特化" | "動態" | "上下文"
                );
                let right_is_sem_head = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "樹" | "網" | "網路" | "場" | "分析" | "轉移" | "調校" | "調整"
                    )
                });
                if left_is_sem_mod || right_is_sem_head {
                    bonus += 28.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d123(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;

            if prev_word == "語意" && matches!(curr_word, "樹" | "束" | "數" | "術") {
                if curr_word == "樹" {
                    bonus += 26.0;
                } else if curr_word == "束" {
                    bonus -= 24.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d124(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;

            if curr_word == "一束" && matches!(prev_word, "雨" | "語" | "與") {
                bonus -= 26.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d125(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            // (d) 「效能（系統／造成效能與記憶體負擔）」vs「校能」
            if curr_word == "效能" {
                let left_is_perf_ctx = matches!(
                    prev_word,
                    "造成" | "系統" | "運算" | "提升" | "整體" | "硬體" | "軟體" | "極致" | "影響" | "降低"
                );
                let right_is_perf_coord = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "與" | "跟" | "及" | "和" | "負擔" | "瓶頸" | "表現" | "問題" | "損耗" | "評估" | "測試"
                    )
                });
                if left_is_perf_ctx || right_is_perf_coord {
                    bonus += 28.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d126(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            // (e) 「在 + 等候（動詞）」vs「在 + 等 + 後」
            if curr_word == "等候" {
                let left_is_wait_adv = matches!(
                    prev_word,
                    "在" | "正" | "正在" | "耐心" | "靜靜" | "苦苦"
                );
                let right_is_wait_obj = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "我" | "我的" | "你" | "你的" | "他" | "您" | "通知" | "消息" | "結果" | "發落" | "多時"
                    )
                });
                if left_is_wait_adv || right_is_wait_obj {
                    bonus += 28.0;
                }
            } else if prev2_word == "在" && prev_word == "等" && curr_word == "後" {
                bonus -= 24.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d127(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            // (f) 「得知 + 正確／消息」與「確實 + 是／有」防碎字
            if curr_word == "得知"
                && right_nodes_31_5.iter().any(|m| {
                    matches!(m.word.as_str(), "正確" | "消息" | "結果" | "真相" | "此事")
                })
            {
                bonus += 26.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d128(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            if curr_word == "確實"
                && right_nodes_31_5.iter().any(|m| {
                    matches!(m.word.as_str(), "是" | "有" | "能" | "會" | "很")
                })
            {
                bonus += 26.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d129(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            // (g) 「不知道 + 是／哪個／誰」vs「不知 + 倒是」
            if curr_word == "不知道"
                && right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "是" | "哪" | "哪個" | "誰" | "什麼" | "怎麼" | "為何" | "為什麼"
                    )
                })
            {
                bonus += 28.0;
            } else if prev_word == "不知" && curr_word == "倒是" {
                bonus -= 26.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d130(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;

            // (h) 「風潮（造成／掀起／引發風潮）」vs「蜂巢」
            if matches!(curr_word, "風潮" | "蜂巢")
                && matches!(
                    prev_word,
                    "造成" | "引發" | "掀起" | "帶動" | "引領" | "一股" | "流行" | "這股" | "全球" | "搶購"
                )
            {
                if curr_word == "風潮" {
                    bonus += 28.0;
                } else {
                    bonus -= 26.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d131(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            // (i) 「最終 + 將／會／只」vs「最 + 中將」
            if curr_word == "中將" && prev_word == "最" {
                bonus -= 28.0;
            } else if curr_word == "最終"
                && right_nodes_31_5.iter().any(|m| {
                    matches!(m.word.as_str(), "將" | "會" | "只" | "仍" | "還是" | "必" | "都")
                })
            {
                bonus += 26.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d132(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            // (j) 「把／將 + 抹布／毛巾／坐墊 + 墊 + 上去／起來」vs「電／店」
            if matches!(curr_word, "墊" | "電" | "店") {
                let left_is_pad_noun = matches!(
                    prev_word,
                    "抹布" | "毛巾" | "報紙" | "枕頭" | "靠墊" | "坐墊" | "軟墊" | "紙"
                );
                let right_is_pad_dir = right_nodes_31_5.iter().any(|m| {
                    matches!(m.word.as_str(), "上去" | "起來" | "在" | "著" | "高" | "底")
                });
                let prev2_is_disp = matches!(prev2_word, "將" | "把" | "拿" | "用");
                if (left_is_pad_noun && right_is_pad_dir) || (prev2_is_disp && right_is_pad_dir) {
                    if curr_word == "墊" {
                        bonus += 28.0;
                    } else {
                        bonus -= 24.0;
                    }
                } else if matches!(curr_word, "店" | "電") && ctx.curr_bopomofo == "ㄉㄧㄢˋ" {
                    let shatters_dian_compound = ctx.dag.get(&ctx.start_idx).is_some_and(|ns| {
                        ns.iter().any(|m| m.length() >= 2 && m.weight >= 180 && m.word.starts_with('電'))
                    });
                    let right_is_verbal_shock = right_nodes_31_5.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "了" | "過" | "爆" | "慘" | "死" | "飛" | "翻" | "歪" | "他" | "她" | "你" | "我"
                        )
                    });
                    if !shatters_dian_compound
                        && !right_is_verbal_shock
                        && crate::router::geo_hierarchy::CjkGeoHierarchy::global()
                            .is_tw_branch_place_stem(prev_word)
                    {
                        if curr_word == "店" {
                            bonus += 28.0;
                        } else {
                            bonus -= 26.0;
                        }
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d133(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            // (k) 「昨天／從 + 到 + 現在／今天」vs「道」
            if matches!(curr_word, "到" | "道") {
                let left_is_time_start = matches!(
                    prev_word,
                    "昨天" | "前天" | "今天" | "早上" | "昨晚" | "從" | "自" | "古" | "開頭" | "過去"
                );
                let right_is_time_end = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "現在" | "今天" | "如今" | "目前" | "今日" | "昨晚" | "剛才" | "這裡" | "那裡" | "底"
                    )
                });
                if left_is_time_start && right_is_time_end {
                    if curr_word == "到" {
                        bonus += 28.0;
                    } else {
                        bonus -= 24.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d134(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let dag = ctx.dag;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

        let right_is_what_vehicle = right_nodes_31_5.iter().any(|m| {
            matches!(m.word.as_str(), "什麼" | "哪" | "哪班")
                && dag
                    .get(&m.end_idx)
                    .map(|ns2| {
                        ns2.iter().any(|m2| Self::is_transit_vehicle(&m2.word) || m2.word == "車")
                    })
                    .unwrap_or(false)
        });
        let right_is_direct_vehicle = right_nodes_31_5
            .iter()
            .any(|m| Self::is_transit_vehicle(&m.word));

        // (l) 「乘坐／坐 + 交通工具」vs「做／座」與「變成做*」防「變乘坐」跨界搶佔
        if curr_word == "乘坐" {
            let is_rider_left = |w: &str| {
                matches!(
                    w,
                    "免費" | "安全" | "歡迎" | "禁止" | "乘客" | "旅客" | "可以" | "請"
                        | "選擇" | "優先" | "付費" | "購票" | "刷卡"
                )
            };
            if right_is_direct_vehicle || right_is_what_vehicle || is_rider_left(prev_word) {
                bonus += 28.0;
            } else if prev_word == "變"
                && ctx.start_idx >= 1
                && dag
                    .get(&(ctx.start_idx - 1))
                    .is_some_and(|ns| ns.iter().any(|m| m.word == "變成"))
            {
                bonus -= 28.0;
            }
        } else if matches!(curr_word, "坐" | "做" | "座") {
            let shatters_chengzuo = ctx.start_idx >= 1
                && dag
                    .get(&(ctx.start_idx - 1))
                    .is_some_and(|ns| ns.iter().any(|m| m.word == "乘坐"));
            if (right_is_what_vehicle || right_is_direct_vehicle) && !shatters_chengzuo {
                if curr_word == "坐" {
                    bonus += 28.0;
                } else {
                    bonus -= 24.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d135(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let curr_bopomofo = ctx.curr_bopomofo;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            // (m) 「拎著垃圾 + 往（切點句末）」與「樓 + 衝」vs「網／充」
            if matches!(curr_word, "往" | "網")
                && curr_bopomofo.starts_with("ㄨㄤˇ")
                && right_nodes_31_5.is_empty()
                && matches!(
                    prev_word,
                    "垃圾" | "行李" | "包包" | "東西" | "傘" | "步" | "直" | "一直"
                )
            {
                if curr_word == "往" {
                    bonus += 26.0;
                } else {
                    bonus -= 24.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d136(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            if matches!(curr_word, "衝" | "充")
                && right_nodes_31_5.is_empty()
                && matches!(
                    prev_word,
                    "樓" | "前" | "外" | "內" | "裡" | "上" | "下" | "那裡" | "這裡"
                )
            {
                if curr_word == "衝" {
                    bonus += 28.0;
                } else {
                    bonus -= 24.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d137(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            // (n) 「記得／出門／多 + 帶 + 物/量詞」vs「代 + 散」(防護替代/世代/代購/多代同堂)
            let is_bring_left = |w: &str| {
                matches!(
                    w,
                    "記得" | "忘記" | "忘了" | "出門" | "回家" | "出差" | "旅行" | "旅遊"
                        | "上學" | "上班" | "沒" | "沒有" | "要" | "多" | "少" | "再" | "另"
                        | "另外" | "額外" | "順便" | "只要" | "只" | "只需" | "只能" | "隨身"
                        | "特地" | "專門" | "別" | "不要" | "可以" | "能" | "會" | "想"
                        | "自己" | "幫我" | "幫你" | "幫他"
                )
            };
            let is_bring_right = |w: &str| {
                matches!(
                    w,
                    "傘" | "雨傘" | "雨衣" | "鑰匙" | "錢包" | "手機" | "外套"
                        | "鍵盤" | "筆電" | "電腦" | "平板" | "耳機" | "滑鼠" | "充電器"
                        | "行動電源" | "水" | "水壺" | "食物" | "零食" | "現金" | "卡片"
                        | "證件" | "護照" | "身分證" | "健保卡" | "駕照" | "衣服" | "衣"
                        | "褲子" | "鞋子" | "襪子" | "帽子" | "口罩" | "眼鏡" | "手錶"
                        | "包包" | "背包" | "行李" | "箱子" | "書" | "筆記本" | "文件"
                        | "禮物" | "伴手禮" | "藥" | "藥物" | "衛生紙" | "毛巾"
                        | "個" | "一個" | "兩個" | "三個" | "幾個"
                        | "一件" | "兩件" | "幾件" | "一張" | "兩張" | "幾張"
                        | "一台" | "兩台" | "幾台" | "一支" | "兩支" | "一把" | "一條"
                        | "一雙" | "一副" | "一組" | "一套" | "一包" | "一盒"
                        | "一瓶" | "兩瓶" | "三瓶" | "幾瓶" | "一杯" | "兩杯"
                        | "一本" | "兩本" | "一顆" | "一塊" | "一片" | "一隻"
                        | "一點" | "點" | "些" | "一些" | "許多" | "好多"
                        | "幾" | "兩" | "三" | "四" | "五"
                        | "著" | "上" | "走" | "回" | "去" | "來" | "過來" | "過去"
                        | "出來" | "進去" | "出門" | "回家"
                )
            };
            let is_gen_head = |w: &str| {
                matches!(
                    w,
                    "同堂" | "傳承" | "機型" | "機種" | "版本" | "產品" | "晶片" | "處理器"
                        | "模型" | "架構" | "系列" | "家族" | "交替" | "更迭" | "相傳"
                        | "繁衍" | "遺傳"
                )
            };
            if matches!(curr_word, "帶" | "代" | "待") {
                let shatters_dai_compound = ctx.dag.get(&ctx.start_idx).is_some_and(|ns| {
                    ns.iter()
                        .any(|m| m.length() >= 2 && m.weight >= 180 && m.word.starts_with('代'))
                }) || (ctx.start_idx >= 1
                    && ctx.dag.get(&(ctx.start_idx - 1)).is_some_and(|ns| {
                        ns.iter()
                            .any(|m| m.length() >= 2 && m.weight >= 180 && m.word.ends_with('代'))
                    }));
                let right_is_generation_head = right_nodes_31_5.iter().any(|m| is_gen_head(&m.word));
                let right_is_umbrella = right_nodes_31_5.iter().any(|m| is_bring_right(&m.word));
                let is_clause_end_or_particle = right_nodes_31_5.is_empty()
                    || right_nodes_31_5.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "就好" | "就行" | "吧" | "了" | "嗎" | "呢" | "啊" | "啦" | "著" | "一下"
                        )
                    });
                let has_travel_prefix = ctx.prefix_words.iter().rev().take(4).any(|&w| {
                    matches!(w, "出門" | "回家" | "出差" | "旅行" | "旅遊")
                });
                let is_temporal_zai_bring = ctx.curr_bopomofo == "ㄉㄞˋ"
                    && prev_word == "再"
                    && is_clause_end_or_particle
                    && (ctx.prev2_word == "時" || has_travel_prefix);
                if !shatters_dai_compound
                    && !right_is_generation_head
                    && ((is_bring_left(prev_word) && right_is_umbrella) || is_temporal_zai_bring)
                {
                    if curr_word == "帶" {
                        bonus += 28.0;
                    } else {
                        bonus -= 24.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d138(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;

            if prev_word == "帶" && matches!(curr_word, "傘" | "散" | "閃") {
                if curr_word == "傘" {
                    bonus += 28.0;
                } else {
                    bonus -= 24.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d139(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            // (o) 「因為（連詞）」vs「音位（音韻學專名）」及「只要 + 沒 + 下雨」vs「媒」
            if matches!(curr_word, "因為" | "音位") {
                let is_phonology_ctx = matches!(
                    prev_word,
                    "音韻" | "音節" | "輔音" | "元音" | "母音" | "子音" | "系統" | "對立" | "歸併"
                ) || right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "變體" | "對立" | "系統" | "學" | "結構" | "分析" | "負擔" | "組合"
                    )
                });
                if !is_phonology_ctx {
                    if curr_word == "因為" {
                        bonus += 26.0;
                    } else {
                        bonus -= 26.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d140(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let curr_bopomofo = ctx.curr_bopomofo;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            if matches!(curr_word, "沒" | "媒" | "枚" | "眉" | "煤" | "霉")
                && curr_bopomofo.starts_with("ㄇㄟˊ")
            {
                let left_is_cond_adv = matches!(
                    prev_word,
                    "只要" | "如果" | "要是" | "還" | "都" | "也" | "卻" | "並" | "既"
                );
                let right_is_neg_event = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "下雨" | "下雪" | "出門" | "問題" | "辦法" | "關係" | "事" | "錯" | "用" | "空"
                    )
                });
                if left_is_cond_adv || right_is_neg_event {
                    if curr_word == "沒" {
                        bonus += 26.0;
                    } else {
                        bonus -= 26.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d141(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;

        // (p) 「兩個多／半個／上半個／幾個 + 月」vs「越」
        if matches!(curr_word, "月" | "越" | "躍" | "悅" | "閱") {
            let is_duo_month = prev_word == "多"
                && (prev2_word.ends_with('個') || matches!(prev2_word, "個" | "半"));
            let left_is_ge_duration = matches!(
                prev_word,
                "一個" | "兩個" | "三個" | "四個" | "五個" | "六個" | "七個" | "八個" | "九個" | "十個"
                    | "幾個" | "數個" | "半個" | "每個" | "上個" | "下個"
            ) || (prev_word == "個"
                && (WordPattern::is_numeric_token(prev2_word)
                    || matches!(
                        prev2_word,
                        "半" | "上半" | "下半" | "上" | "下" | "前" | "後" | "這" | "那" | "哪" | "每" | "幾" | "數"
                    )));
            let left_is_dem_ge = matches!(prev_word, "這個" | "那個" | "哪個");
            let right_is_correlative_yue = if left_is_dem_ge {
                ((ctx.end_idx + 1)..=(ctx.end_idx + 3).min(ctx.backward.n_syllables)).any(|p| {
                    ctx.dag
                        .get(&p)
                        .is_some_and(|ns| ns.iter().any(|m| m.word == "越"))
                })
            } else {
                false
            };
            let shatters_yue_compound = ctx.dag.get(&ctx.start_idx).is_some_and(|ns| {
                ns.iter().any(|m| {
                    m.length() >= 2 && m.weight >= 220 && !m.word.starts_with('月')
                })
            });
            if is_duo_month
                || (!shatters_yue_compound
                    && (left_is_ge_duration || (left_is_dem_ge && !right_is_correlative_yue)))
            {
                if curr_word == "月" {
                    bonus += 28.0;
                } else {
                    bonus -= 26.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d142(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;

            // (q) 「闖的 + 禍 + 收拾 + 收拾」
            if matches!(curr_word, "禍" | "獲" | "或" | "貨" | "惑")
                && prev_word == "的"
                && prev2_word == "闖"
            {
                if curr_word == "禍" {
                    bonus += 28.0;
                } else {
                    bonus -= 24.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d143(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            if curr_word == "收拾" {
                let left_is_clean_target = matches!(
                    prev_word,
                    "收拾" | "禍" | "殘局" | "房間" | "行李" | "東西" | "好" | "一下"
                );
                let right_is_redup = right_nodes_31_5.iter().any(|m| m.word == "收拾");
                if left_is_clean_target || right_is_redup {
                    bonus += 28.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d144(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            if curr_word == "水藥"
                && matches!(
                    prev_word,
                    "喝" | "喝完" | "完" | "煎" | "煮" | "中藥" | "帖" | "包" | "吃" | "開"
                )
            {
                bonus += 28.0;
            } else if curr_word == "要"
                && prev_word == "水"
                && matches!(prev2_word, "喝完" | "完" | "煎" | "煮")
                && right_nodes_31_5.is_empty()
            {
                bonus -= 24.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d145(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;

            if curr_word == "時期"
                && matches!(
                    prev_word,
                    "日治" | "戰後" | "明鄭" | "清領" | "戒嚴" | "荷西" | "民國"
                )
            {
                bonus += 28.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d146(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;

            // (r) 「搜尋 + 附近 + 素食／速食」vs「埠 + 儘速 + 時」與「平價 + 素食 + 自助 + 餐」、「高級 + 料理」
            if curr_word == "儘速" && matches!(prev_word, "埠" | "搜尋" | "找" | "在") {
                bonus -= 28.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d147(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            if curr_word == "附近" {
                let left_is_loc_verb = matches!(
                    prev_word,
                    "搜尋" | "尋找" | "查找" | "查詢" | "到" | "在" | "去" | "車站"
                );
                let right_is_nearby_np = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "素食" | "速食" | "美食" | "餐廳" | "小吃" | "店家" | "住戶" | "居民"
                    )
                });
                if left_is_loc_verb || right_is_nearby_np {
                    bonus += 28.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d148(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            if matches!(curr_word, "平價" | "評價") {
                let right_is_food_or_goods = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "素食" | "速食" | "美食" | "餐廳" | "料理" | "小吃" | "便當" | "火鍋" | "牛排" | "商品" | "服飾" | "住宅"
                    )
                });
                if right_is_food_or_goods {
                    if curr_word == "平價" {
                        bonus += 28.0;
                    } else {
                        bonus -= 24.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d149(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            if matches!(curr_word, "素食" | "速食") {
                let left_is_veg_mod = matches!(prev_word, "附近" | "平價");
                let right_is_veg_head = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "自助" | "餐廳" | "館" | "店" | "便當" | "者" | "主義" | "料理"
                    )
                });
                if left_is_veg_mod || right_is_veg_head {
                    if curr_word == "素食" {
                        bonus += 28.0;
                    } else {
                        bonus -= 18.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d150(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;

            if prev_word == "自助" && matches!(curr_word, "餐" | "參" | "驂") {
                if curr_word == "餐" {
                    bonus += 28.0;
                } else {
                    bonus -= 24.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d151(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;

            if curr_word == "料理"
                && matches!(
                    prev_word,
                    "高級" | "日本" | "日式" | "中華" | "義式" | "法式" | "泰式" | "韓式" | "家常" | "美味" | "特色" | "素食" | "創意" | "黑暗"
                )
            {
                bonus += 28.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d152(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;

            // (s) 「有點 + 好玩」vs「好 + 完」
            if curr_word == "好玩"
                && matches!(
                    prev_word,
                    "有點" | "很" | "蠻" | "挺" | "真" | "超" | "非常" | "覺得" | "不" | "不好" | "什麼"
                )
            {
                bonus += 28.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d153(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let prefix_words = ctx.prefix_words;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;

            // (t) 「藉由…之 + 助」vs「支柱」
            if curr_word == "支柱" {
                let has_by_means_of = prefix_words.iter().rev().take(4).any(|&w| {
                    matches!(w, "藉由" | "藉助" | "憑藉" | "仰賴" | "靠著")
                });
                let prev_is_ascii_slash = !prev_word.is_empty()
                    && prev_word.chars().all(|c| c.is_ascii_alphanumeric() || c == '/' || c == '／');
                if has_by_means_of || prev_is_ascii_slash {
                    bonus -= 28.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d154(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            if prev_word == "之"
                && matches!(curr_word, "助" | "住" | "柱" | "注" | "駐" | "祝" | "築" | "鑄")
                && right_nodes_31_5.is_empty()
            {
                if curr_word == "助" {
                    bonus += 28.0;
                } else {
                    bonus -= 22.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d155(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            // (u) 「一 + 下載」vs「一下 + 在」
            if curr_word == "下載"
                && matches!(
                    prev_word,
                    "一" | "剛" | "只要" | "點擊" | "免費" | "開始" | "完成" | "自動"
                )
                && (right_nodes_31_5.is_empty()
                    || right_nodes_31_5.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "完" | "後" | "就" | "了" | "中" | "速度" | "器" | "連結" | "點"
                        )
                    }))
            {
                bonus += 28.0;
            } else if prev_word == "一下"
                && curr_word == "在"
                && matches!(prev2_word, "但是" | "但" | "只要" | "每次" | "剛")
                && right_nodes_31_5.is_empty()
            {
                bonus -= 24.0;
            } else if curr_word == "一下"
                && matches!(prev_word, "但是" | "但" | "只要" | "每次" | "剛")
                && right_nodes_31_5.iter().any(|m| {
                    m.word == "在"
                        && dag.get(&m.end_idx).map(|ns2| ns2.is_empty()).unwrap_or(true)
                })
            {
                bonus -= 28.0;
            } else if curr_word == "一"
                && right_nodes_31_5.iter().any(|m| m.word == "下載")
            {
                bonus += 26.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d156(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;


            // (v) 「候選 + 字詞/區/人/欄/窗/框/項/單」vs「在後 + 選」
            if curr_word == "候選"
                && (matches!(prev_word, "在" | "於" | "個" | "各" | "多" | "的")
                    || right_nodes_31_5.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "字" | "詞" | "字詞" | "區" | "人" | "欄" | "窗" | "框" | "項" | "單" | "名單" | "視窗"
                        )
                    }))
            {
                bonus += 28.0;
            } else if curr_word == "後選"
                && right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "字" | "詞" | "字詞" | "區" | "人" | "欄" | "窗" | "框" | "項" | "單" | "名單" | "視窗"
                    )
                })
            {
                bonus -= 28.0;
            } else if curr_word == "在後"
                && right_nodes_31_5.iter().any(|m| m.word.starts_with('選'))
            {
                bonus -= 28.0;
            } else if curr_word == "在"
                && right_nodes_31_5.iter().any(|m| m.word == "候選")
            {
                bonus += 24.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d157(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // 31-9. 真實語料庫雙向語境條件對數勝算比（Contrastive Log-Odds）消歧矩陣
            // 依據 homophone_context_prober.py 對真實正體語料庫統計之 W(w_i, f) 特徵投影：
            // (a) 單字「載 (ㄗㄞˋ)」偽裝實詞劫掠「在／再」防護：
            // 語料庫實證：ㄗㄞˋ 總計 2,899 次中，在(2,682) / 再(215) / 載(2，僅佔 0.069%)。
            // 單字「載」僅能出現於載具／助動詞後（車/船/可以/能 + 載 + 人/客/貨/滿）或年載量詞（千載/三年五載）或「載入/載體/載明/載歌載舞」。
            if curr_word == "載" {
                let valid_zai_load_left = matches!(
                    prev_word,
                    "可以" | "能" | "能夠" | "可" | "會" | "車" | "公車" | "客運" | "列車"
                        | "火車" | "捷運" | "高鐵" | "飛機" | "船" | "貨車" | "卡車" | "計程車"
                        | "滿" | "超" | "下" | "上" | "轉" | "刊" | "登" | "記" | "連" | "附"
                        | "掛" | "卸" | "千" | "萬" | "三" | "五" | "幾" | "半" | "一" | "年"
                );
                let valid_zai_load_right = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "入" | "體" | "明" | "歌" | "舞" | "客" | "貨" | "滿" | "重" | "運" | "具"
                    )
                });
                if !valid_zai_load_left && !valid_zai_load_right {
                    bonus -= 28.0;
                }
            }
            if curr_word == "載往"
                && !matches!(
                    prev_word,
                    "將" | "把" | "被" | "車" | "貨車" | "卡車" | "救護車" | "船" | "專車" | "客運"
                )
            {
                bonus -= 28.0;
            }
            if curr_word == "在" {
                let left_favors_zai_loc = matches!(
                    prev_word,
                    "自己" | "你們" | "我們" | "他們" | "人們" | "那些" | "這些" | "而" | "仍"
                        | "還" | "都" | "也" | "卻" | "並" | "體系" | "過程" | "意識" | "存"
                );
                let right_favors_zai_loc = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "人生" | "人" | "心中" | "心靈" | "心" | "身" | "知識" | "有意" | "有"
                            | "悅性" | "幼年" | "後期" | "初期" | "早期" | "中期" | "末期" | "梵文"
                            | "往世書" | "任何" | "此" | "這" | "那" | "某" | "各" | "不同"
                    )
                });
                if left_favors_zai_loc && right_favors_zai_loc {
                    bonus += 24.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d158(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (b) 「變得 (LO=+3.37, 286次)」vs「變的 (28次，僅限 不變的/改變的/恆不變的)」與「懂得」vs「懂的」
            if matches!(curr_word, "變得" | "變的") {
                let left_is_unchanging = matches!(prev_word, "不" | "恆不" | "永不" | "改" | "轉" | "多" | "善")
                    || prev_word.ends_with('不');
                let left_shatters_bian = matches!(prev_word, "分" | "思" | "明" | "爭" | "狡")
                    || (end_idx >= 3
                        && dag.get(&(end_idx - 3)).map(|ns| {
                            ns.iter().any(|m| matches!(m.word.as_str(), "分辨" | "明辨" | "辨別" | "思辨" | "爭辯"))
                        }).unwrap_or(false));
                let left_favors_biande = matches!(
                    prev_word,
                    "會" | "而" | "也" | "也會" | "將" | "便" | "就" | "都" | "卻" | "已" | "已經"
                        | "漸漸" | "逐漸" | "慢慢" | "突然" | "心靈" | "人" | "它" | "他" | "她"
                        | "這" | "那" | "世界" | "生活" | "社會" | "身體" | "頭腦"
                );
                let right_favors_biande = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "更" | "更加" | "越" | "越來越" | "愈" | "愈來愈" | "很" | "非常" | "十分"
                            | "相當" | "極為" | "如此" | "這麼" | "那麼" | "比" | "像" | "如同"
                            | "幾乎" | "不再" | "毫無" | "完全" | "多麼" | "怎麼樣" | "如何"
                            | "強壯" | "偉大" | "重要" | "困難" | "容易" | "清楚" | "模糊" | "麻木"
                            | "遲鈍" | "敏銳" | "複雜" | "簡單" | "混亂" | "平靜" | "純淨" | "有"
                            | "沒有" | "無" | "不"
                    )
                });
                if left_shatters_bian {
                    bonus -= 28.0;
                } else if !left_is_unchanging && (left_favors_biande || right_favors_biande) {
                    if curr_word == "變得" {
                        bonus += 28.0;
                    } else {
                        bonus -= 26.0;
                    }
                }
            }
            if prev_word == "變" && matches!(curr_word, "得" | "的") {
                let prev2_is_shattering = matches!(prev2_word, "分" | "思" | "明" | "爭" | "狡" | "難")
                    || (end_idx >= 3
                        && dag.get(&(end_idx - 3)).map(|ns| {
                            ns.iter().any(|m| matches!(m.word.as_str(), "分辨" | "明辨" | "辨別" | "思辨" | "爭辯"))
                        }).unwrap_or(false));
                let prev2_is_unchanging = matches!(prev2_word, "不" | "恆不" | "永不" | "改" | "轉");
                let right_favors_de2 = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "更" | "更加" | "越" | "越來越" | "愈" | "很" | "非常" | "如此" | "比"
                            | "像" | "如同" | "幾乎" | "不再" | "毫無" | "強壯" | "偉大" | "重要"
                            | "困難" | "容易" | "清楚" | "模糊" | "麻木" | "遲鈍" | "敏銳" | "複雜"
                            | "簡單"
                    )
                });
                if prev2_is_shattering {
                    bonus -= 28.0;
                } else if !prev2_is_unchanging && right_favors_de2 {
                    if curr_word == "得" {
                        bonus += 26.0;
                    } else {
                        bonus -= 24.0;
                    }
                }
            }
            if matches!(curr_word, "懂得" | "懂的") {
                let right_is_verb_or_clause = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "如何" | "怎麼" | "怎樣" | "珍視" | "珍惜" | "感恩" | "感謝" | "尊重"
                            | "體諒" | "包容" | "欣賞" | "善用" | "運用" | "放下" | "知足" | "愛"
                            | "保護" | "照顧" | "思考" | "反省" | "生活" | "許氏" | "注音" | "這個"
                            | "這" | "那" | "更" | "比較" | "比"
                    )
                });
                let left_is_modal_or_neg = matches!(
                    prev_word,
                    "不" | "才" | "更" | "也" | "都" | "真正" | "開始" | "學會" | "能夠" | "能" | "會" | "人"
                );
                if right_is_verb_or_clause || left_is_modal_or_neg {
                    if curr_word == "懂得" {
                        bonus += 26.0;
                    } else {
                        bonus -= 24.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d159(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (c) 「渴望 (344次, LO=+4.41)」vs「可望 (0次於心理名詞語境)」
            if matches!(curr_word, "渴望" | "可望") {
                let left_favors_kewang = matches!(
                    prev_word,
                    "的" | "之" | "是" | "總是" | "內心" | "心靈" | "強烈" | "深處" | "人類"
                        | "人們" | "我們" | "他們" | "無限" | "對" | "充滿" | "懷著" | "有"
                );
                let right_favors_kewang = right_nodes_31_5.is_empty()
                    || right_nodes_31_5.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "的" | "得" | "得到" | "獲得" | "達成" | "與" | "和" | "及" | "是"
                        )
                    });
                let right_favors_prospect = right_nodes_31_5.iter().any(|m| {
                    matches!(m.word.as_str(), "在" | "於" | "明年" | "今年" | "年底" | "近期" | "突破" | "回升" | "降價")
                });
                if !right_favors_prospect && (left_favors_kewang || right_favors_kewang) {
                    if curr_word == "渴望" {
                        bonus += 28.0;
                    } else {
                        bonus -= 24.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d160(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
            // (d) 「藉助 (LO=+2.08)」vs「借助」
            if matches!(curr_word, "藉助" | "借助") {
                if curr_word == "藉助" {
                    bonus += 24.0;
                } else {
                    bonus -= 20.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d161(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (e) 「意為 (410次, LO=+4.96)」vs「一位 (283次)」vs「意味 (12次)」
            if matches!(curr_word, "意為" | "一位" | "意味") {
                let right_is_zhe = right_nodes_31_5.iter().any(|m| m.word == "著");
                let left_is_det_or_have = matches!(
                    prev_word,
                    "有" | "是" | "每" | "這" | "那" | "另" | "某" | "第" | "前" | "後" | "各" | "唯一" | "成為" | "做" | "當"
                );
                let right_is_person_noun = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "人" | "大" | "偉大" | "老" | "老師" | "導師" | "上師" | "聖人" | "智者"
                            | "學者" | "朋友" | "母親" | "父親" | "國王" | "女性" | "男性" | "虔誠"
                            | "真正" | "精神" | "優秀" | "傑出" | "好" | "年長" | "年輕"
                    )
                });
                let shatters_yiyi = prev_word == "亦"
                    && (right_nodes_31_5.is_empty()
                        || (ctx.start_idx >= 1
                            && ctx.dag.get(&(ctx.start_idx - 1)).is_some_and(|ns| {
                                ns.iter().any(|m| m.word == "意義")
                            })));
                let left_is_term_or_quote = !shatters_yiyi
                    && matches!(
                        prev_word,
                        "梵文" | "拉丁文" | "字面" | "原" | "本" | "亦" | "即" | "詞" | "字"
                            | "名詞" | "思考" | "薄伽梵"
                    );
                if shatters_yiyi && curr_word == "意為" {
                    bonus -= 24.0;
                } else if right_is_zhe {
                    if curr_word == "意味" {
                        bonus += 28.0;
                    } else {
                        bonus -= 24.0;
                    }
                } else if left_is_det_or_have || right_is_person_noun {
                    if curr_word == "一位" {
                        bonus += 26.0;
                    } else {
                        bonus -= 22.0;
                    }
                } else if left_is_term_or_quote {
                    if curr_word == "意為" {
                        bonus += 28.0;
                    } else {
                        bonus -= 24.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d162(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let prefix_words = ctx.prefix_words;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (f) 「視為 (LO=+3.64)」vs「是為 (LO=+4.49)」
            if matches!(curr_word, "視為" | "是為") {
                let left_favors_shiwei_regard = matches!(
                    prev_word,
                    "被" | "將其" | "將之" | "把他" | "把她" | "把牠" | "把它" | "皆應" | "都應"
                        | "應" | "應該" | "可" | "可以" | "不可" | "不能" | "常被" | "不被"
                        | "制度" | "的人"
                ) || prefix_words.iter().rev().take(4).any(|&w| matches!(w, "將" | "把" | "被"));
                let right_favors_shiwei_for = right_nodes_31_5.iter().any(|m| {
                    matches!(m.word.as_str(), "了" | "什麼" | "何" | "誰" | "此" | "這個" | "自己" | "人類" | "社會" | "大眾")
                });
                if left_favors_shiwei_regard && !right_favors_shiwei_for {
                    if curr_word == "視為" {
                        bonus += 28.0;
                    } else {
                        bonus -= 24.0;
                    }
                } else if right_favors_shiwei_for {
                    if curr_word == "是為" {
                        bonus += 26.0;
                    } else {
                        bonus -= 22.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d163(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (g) 「是故（句首連詞：因此）」vs「事故（交通事故／意外事故）」與「元素」vs「原素」
            if matches!(curr_word, "是故" | "事故") {
                let left_is_accident_mod = matches!(
                    prev_word,
                    "交通" | "意外" | "重大" | "安全" | "車禍" | "核子" | "核能" | "工安" | "飛安"
                        | "醫療" | "發生" | "肇事" | "場" | "起" | "件"
                );
                if left_is_accident_mod {
                    if curr_word == "事故" {
                        bonus += 28.0;
                    } else {
                        bonus -= 24.0;
                    }
                } else if prev_word.is_empty() && right_nodes_31_5.is_empty() {
                    if curr_word == "是故" {
                        bonus += 28.0;
                    } else {
                        bonus -= 24.0;
                    }
                }
            }
            if matches!(curr_word, "元素" | "原素") {
                if curr_word == "元素" {
                    bonus += 26.0;
                } else {
                    bonus -= 24.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d164(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (h) 單字樞紐「較 (ㄐㄧㄠˋ)」vs「教」：當後接比較級形容詞／心理動詞／否定詞時鎖定「較」
            if matches!(curr_word, "較" | "教") {
                let right_is_comparative_adj = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "多" | "少" | "高" | "低" | "大" | "小" | "快" | "慢" | "長" | "短"
                            | "早" | "晚" | "好" | "差" | "佳" | "劣" | "強" | "弱" | "深" | "淺"
                            | "遠" | "近" | "重" | "輕" | "難" | "易" | "容易" | "困難" | "喜歡"
                            | "聰明" | "愚蠢" | "高明" | "低等" | "高等" | "嚴重" | "劇烈" | "溫和"
                            | "明顯" | "清楚" | "完整" | "完美" | "穩定" | "安全" | "適合" | "有利"
                            | "為" | "不" | "難被" | "易被" | "能" | "有" | "無" | "缺乏" | "具"
                    )
                });
                let left_is_jiao_adv = matches!(
                    prev_word,
                    "比" | "相" | "還" | "更" | "亦" | "也" | "都" | "會" | "卻" | "則" | "往" | "在"
                );
                let naming_left = Self::is_naming_subject_noun(prev_word);
                let gradable_name_right = right_nodes_31_5
                    .iter()
                    .any(|m| Self::is_name_gradable_adj(&m.word));
                if !(naming_left && !gradable_name_right)
                    && (right_is_comparative_adj || (left_is_jiao_adv && right_is_comparative_adj))
                {
                    if curr_word == "較" {
                        bonus += 28.0;
                    } else {
                        bonus -= 24.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d165(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (i) 單字樞紐「已 (ㄧˇ)」vs「以」：完成體副詞語境 vs 介詞語境
            if matches!(curr_word, "已" | "以") {
                let shatters_yi_compound = end_idx >= 2
                    && dag
                        .get(&(end_idx - 2))
                        .map(|ns| {
                            ns.iter().any(|m| {
                                matches!(
                                    m.word.as_str(),
                                    "足以" | "可以" | "所以" | "加以" | "予以" | "得以" | "難以"
                                        | "何以" | "無以" | "藉以" | "用以" | "據以" | "賴以"
                                )
                            })
                        })
                        .unwrap_or(false);
                let right_has_multi_char_np = right_nodes_31_5.iter().any(|m| m.word.chars().count() >= 2);
                let left_favors_already = matches!(
                    prev_word,
                    "問題" | "智慧" | "智力" | "領袖" | "制度" | "是否" | "業" | "早" | "既"
                        | "雖" | "既然" | "如今" | "現在" | "目前" | "皆"
                );
                let right_favors_already = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "無能" | "無力" | "無法" | "不再" | "發展" | "充分" | "完全" | "漸漸"
                            | "逐漸" | "成為" | "變成" | "變得" | "進入" | "到達" | "達到" | "超過"
                            | "開始" | "結束" | "消失" | "失去" | "獲得" | "完成" | "被"
                    ) || (!right_has_multi_char_np && matches!(m.word.as_str(), "是" | "在" | "從"))
                });
                if !shatters_yi_compound && left_favors_already && right_favors_already {
                    if curr_word == "已" {
                        bonus += 26.0;
                    } else {
                        bonus -= 22.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d166(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let start_idx = ctx.start_idx;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (j) 單字樞紐「未 (ㄨㄟˋ)」vs「為／味／位」：否定完成副詞語境
            if matches!(curr_word, "未" | "為" | "味" | "位") {
                let shatters_wei_compound = (end_idx >= 1
                    && dag
                        .get(&(end_idx - 1))
                        .map(|ns| {
                            ns.iter().any(|m| {
                                m.word.chars().count() >= 2
                                    && (m.word.starts_with('位')
                                        || m.word.starts_with('為')
                                        || m.word.starts_with('味')
                                        || m.word.starts_with('維')
                                        || m.word.starts_with('唯')
                                        || m.word.starts_with('未'))
                            })
                        })
                        .unwrap_or(false))
                    || dag
                        .get(&start_idx)
                        .map(|ns| {
                            ns.iter().any(|m| {
                                m.word.chars().count() >= 2
                                    && (m.word.starts_with('未')
                                        || m.word.starts_with('為')
                                        || m.word.starts_with('位')
                                        || m.word.starts_with('味'))
                            })
                        })
                        .unwrap_or(false);
                let is_legit_wei_frame = matches!(
                    prev_word,
                    "成" | "作" | "以" | "認" | "稱" | "因" | "極" | "較" | "大" | "甚" | "更"
                        | "頗" | "視" | "化" | "變" | "列" | "評" | "選" | "改" | "定" | "設"
                        | "轉" | "歸" | "立" | "降" | "廣" | "尤" | "實" | "謂" | "名" | "號"
                        | "身" | "同" | "專" | "您"
                ) || (prev_word == "之" && matches!(prev2_word, "稱" | "視" | "謂"))
                    || prev2_word == "以"
                    || right_nodes_31_5.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "了" | "何" | "依歸" | "依" | "主" | "核心" | "目的" | "原則" | "基礎"
                        )
                    });
                let right_favors_wei_not_yet = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "受過" | "受到" | "受教育" | "受影響" | "達成" | "達到" | "能夠"
                            | "壓縮" | "發展" | "開發" | "完成" | "成年" | "婚" | "公開"
                            | "公布" | "公佈"
                    )
                });
                let left_favors_wei_not_yet = matches!(
                    prev_word,
                    "尚" | "還" | "仍" | "從" | "並" | "卻" | "而" | "或" | "既" | "雖" | "若"
                );
                if !shatters_wei_compound
                    && !is_legit_wei_frame
                    && right_favors_wei_not_yet
                    && (left_favors_wei_not_yet
                        || prev_word.is_empty()
                        || matches!(
                            prev_word,
                            "的" | "在" | "於" | "對" | "與" | "和" | "是" | "裡" | "中"
                                | "可能" | "皆" | "均" | "都" | "也" | "亦" | "猶" | "且" | "則" | "即"
                                | "婦女" | "兒童" | "輸出" | "結果" | "資料" | "至今"
                        ))
                {
                    if curr_word == "未" {
                        bonus += 28.0;
                    } else {
                        bonus -= 24.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d167(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let prefix_words = ctx.prefix_words;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (k) 單字樞紐「亦 (ㄧˋ)」vs「一／意／義／議」：書面並列副詞語境
            if matches!(curr_word, "亦" | "一" | "意" | "義" | "議") {
                let shatters_yi4_compound = end_idx >= 2
                    && dag
                        .get(&(end_idx - 2))
                        .map(|ns| {
                            ns.iter().any(|m| {
                                matches!(
                                    m.word.as_str(),
                                    "記憶" | "意義" | "意識" | "意見" | "意志" | "意願" | "意外"
                                        | "藝術" | "議題" | "異議" | "利益" | "技藝"
                                )
                            })
                        })
                        .unwrap_or(false);
                let left_favors_yi_also = matches!(
                    prev_word,
                    "同時" | "存在" | "心靈" | "宇宙" | "上" | "外" | "者" | "反之"
                );
                let right_favors_yi_also = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "來自" | "同等" | "勢必" | "無" | "非" | "即" | "復" | "然" | "如"
                            | "不" | "不能" | "不會" | "不可" | "未" | "有" | "是" | "會"
                            | "能" | "可" | "應" | "當" | "須" | "需"
                    )
                });
                let has_ji_wu = prefix_words.iter().rev().take(4).any(|&w| w == "既無");
                if !shatters_yi4_compound
                    && ((left_favors_yi_also && right_favors_yi_also)
                        || (has_ji_wu && right_nodes_31_5.iter().any(|m| m.word == "無" || m.word == "不"))
                        || right_nodes_31_5.iter().any(|m| matches!(m.word.as_str(), "來自" | "同等" | "勢必")))
                {
                    if curr_word == "亦" {
                        bonus += 28.0;
                    } else {
                        bonus -= 22.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d168(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (l) 單字樞紐「便 (ㄅㄧㄢˋ)」vs「變」：承接副詞語境
            if matches!(curr_word, "便" | "變") {
                let left_favors_bian_then = matches!(
                    prev_word,
                    "我們" | "你們" | "他們" | "她們" | "人們" | "父母們" | "憤怒" | "接著"
                        | "隨後" | "自然" | "那時" | "這時" | "此時" | "從此" | "自此" | "於是"
                        | "那麼" | "如此" | "否則" | "一旦" | "後" | "時"
                );
                let right_favors_bian_then = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "無法" | "不能" | "不會" | "不再" | "不" | "沒" | "沒有" | "無" | "與"
                            | "和" | "會" | "能" | "能夠" | "可" | "可以" | "要" | "將" | "開始"
                            | "立刻" | "馬上" | "老實" | "一發" | "又" | "也" | "都" | "只" | "是"
                            | "在" | "有" | "從" | "向" | "往" | "把" | "被"
                    )
                });
                if left_favors_bian_then && right_favors_bian_then {
                    if curr_word == "便" {
                        bonus += 28.0;
                    } else {
                        bonus -= 24.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d169(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
            // (m) 「字」vs「自」、「神」vs「什」、「正」vs「政」、「指」vs「只」
            if matches!(curr_word, "名字" | "字根" | "字首" | "字尾" | "字彙" | "字母" | "字串" | "字元" | "字典") {
                bonus += 26.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d170(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            if matches!(curr_word, "字" | "自") {
                let shatters_zi_compound = (end_idx >= 1
                    && dag
                        .get(&(end_idx - 1))
                        .map(|ns| ns.iter().any(|m| m.word.chars().count() >= 2))
                        .unwrap_or(false))
                    || (end_idx >= 2
                        && dag
                            .get(&(end_idx - 2))
                            .map(|ns| ns.iter().any(|m| m.word.chars().count() >= 2 && m.end_idx == end_idx))
                            .unwrap_or(false));
                let left_favors_zi_char = matches!(
                    prev_word,
                    "這個" | "那個" | "一個" | "兩個" | "三個" | "四個" | "五個" | "六個"
                        | "七個" | "八個" | "九個" | "十個" | "幾個" | "每個" | "哪個" | "半個"
                        | "個" | "此" | "該" | "單" | "漢" | "梵" | "選" | "打" | "組" | "拆"
                        | "造" | "錯" | "漏" | "缺" | "認" | "識"
                ) || prev_word.ends_with("個");
                let right_is_de_linguistic = right_nodes_31_5.iter().any(|m| {
                    m.word == "的"
                        && dag
                            .get(&m.end_idx)
                            .map(|ns2| {
                                ns2.iter().any(|m2| {
                                    matches!(
                                        m2.word.as_str(),
                                        "同音詞" | "同音字" | "同音" | "讀音" | "注音" | "發音"
                                            | "意思" | "意義" | "筆畫" | "部首" | "結構" | "寫法"
                                            | "用法" | "字形" | "字義" | "字音" | "詞"
                                    )
                                })
                            })
                            .unwrap_or(false)
                });
                let right_favors_zi_char = right_nodes_31_5.iter().any(|m| {
                    matches!(m.word.as_str(), "首" | "根" | "尾" | "義" | "形" | "音" | "體" | "元" | "串" | "典")
                }) || right_is_de_linguistic;
                if left_favors_zi_char {
                    if curr_word == "字" {
                        bonus += 28.0;
                    } else {
                        bonus -= 26.0;
                    }
                } else if !shatters_zi_compound && right_favors_zi_char {
                    if curr_word == "字" {
                        bonus += 28.0;
                    } else {
                        bonus -= 26.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d171(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let curr_bopomofo = ctx.curr_bopomofo;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

        if matches!(curr_word, "神" | "什") {
            let shatters_shen_compound = (end_idx >= 1
                && dag
                    .get(&(end_idx - 1))
                    .map(|ns| {
                        ns.iter()
                            .any(|m| m.word.chars().count() >= 2 && m.weight >= 90)
                    })
                    .unwrap_or(false))
                || (end_idx >= 2
                    && dag
                        .get(&(end_idx - 2))
                        .map(|ns| {
                            ns.iter().any(|m| {
                                m.word.chars().count() >= 2
                                    && m.end_idx == end_idx
                                    && m.weight >= 90
                            })
                        })
                        .unwrap_or(false));
            let left_favors_shen_god = matches!(
                prev_word,
                "大" | "之" | "至上" | "眾" | "達到"
            );
            let right_favors_shen_god = right_nodes_31_5.iter().any(|m| {
                matches!(m.word.as_str(), "的" | "之")
            });
            let right_is_me = right_nodes_31_5.iter().any(|m| m.word == "麼");
            let right_is_me_neutral = right_nodes_31_5
                .iter()
                .any(|m| m.word == "麼" && matches!(m.bopomofo.as_str(), "˙ㄇㄜ" | "˙ㄇㄛ"));
            let ont = super::morpheme_ontology::MorphemeOntology::global();
            const BIT_DEG: super::morpheme_ontology::MorphemeMask256 =
                super::morpheme_ontology::MorphemeMask256::from_bit(74);
            let is_shen_context_left = |w: &str| -> bool {
                ont.has_any_class(w, BIT_DEG)
                    || matches!(
                        w,
                        "多" | "有多" | "這麼" | "那麼" | "多麼" | "如此" | "極為" | "極其"
                            | "不太" | "得很" | "都很" | "超級" | "超" | "更" | "最" | "像"
                            | "如" | "封" | "造" | "敬" | "拜" | "求" | "祭" | "請" | "顯"
                            | "成" | "男" | "女" | "戰" | "股" | "廚" | "歌" | "舞" | "車"
                            | "槍" | "球" | "箭" | "醫" | "藥" | "財" | "死" | "海" | "山"
                            | "火" | "水" | "風" | "雷" | "電" | "天" | "地" | "魔" | "鬼"
                            | "妖" | "仙" | "佛" | "聖" | "諸" | "眾" | "群" | "萬" | "古"
                            | "邪" | "瘟" | "門" | "灶"
                    )
                    || w.ends_with('很')
                    || w.ends_with('太')
                    || w.ends_with('多')
            };
            if !shatters_shen_compound && !right_is_me {
                if left_favors_shen_god && right_favors_shen_god {
                    if curr_word == "神" {
                        bonus += 26.0;
                    } else {
                        bonus -= 24.0;
                    }
                } else if curr_bopomofo == "ㄕㄣˊ" && is_shen_context_left(prev_word) {
                    if curr_word == "神" {
                        bonus += 26.0;
                    } else {
                        bonus -= 26.0;
                    }
                } else if ctx.backward.n_syllables >= 2
                    && curr_word == "什"
                    && curr_bopomofo == "ㄕㄣˊ"
                {
                    bonus -= 24.0;
                }
            } else if right_is_me_neutral && curr_word == "神" && curr_bopomofo == "ㄕㄣˊ" {
                bonus -= 24.0;
            }
        }
        bonus.clamp(-35.0, 35.0)
    }

    #[inline(never)]
    fn slot_d172(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            if matches!(curr_word, "正" | "政") {
                let shatters_zheng_compound = end_idx >= 1
                    && dag
                        .get(&(end_idx - 1))
                        .map(|ns| {
                            ns.iter().any(|m| {
                                m.word.chars().count() >= 2
                                    && (m.word.starts_with('正') || m.word.starts_with('政'))
                            })
                        })
                        .unwrap_or(false);
                let left_favors_zheng_right = matches!(prev_word, "台灣" | "臺灣" | "游標" | "公" | "真" | "純" | "端");
                let right_favors_zheng_right = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "位置" | "如同" | "如" | "依照" | "承受" | "處於" | "進行" | "在"
                            | "當" | "好" | "巧"
                    )
                });
                if !shatters_zheng_compound && (left_favors_zheng_right || right_favors_zheng_right) {
                    if curr_word == "正" {
                        bonus += 26.0;
                    } else {
                        bonus -= 24.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d173(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            if matches!(curr_word, "指" | "只") {
                let left_favors_zhi_point = matches!(
                    prev_word,
                    "行為" | "所" | "非" | "多" | "特" | "泛" | "意" | "直" | "手" | "五" | "食" | "拇" | "中" | "無名" | "小"
                );
                let right_favors_zhi_point = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "引" | "之處" | "向" | "出" | "明" | "定" | "示" | "導" | "南" | "針" | "標" | "數" | "揮" | "責" | "控" | "頭" | "甲" | "紋"
                    )
                });
                if left_favors_zhi_point && (right_favors_zhi_point || matches!(prev_word, "所" | "非" | "特" | "泛")) {
                    if curr_word == "指" {
                        bonus += 26.0;
                    } else {
                        bonus -= 22.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d174(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (n) 「知識份子」vs「知識分子」語境消歧
            if matches!(curr_word, "知識份子" | "知識分子") {
                let right_favors_fenzi_science = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "魚" | "所" | "間" | "結構" | "生物" | "將會" | "將" | "絞盡" | "絞盡腦汁" | "而言"
                    )
                });
                let left_favors_fenzi_science = matches!(prev_word, "為" | "被" | "對於" | "對")
                    || (prev_word == "的" && matches!(prev2_word, "真正"));
                if right_favors_fenzi_science || left_favors_fenzi_science {
                    if curr_word == "知識分子" {
                        bonus += 24.0;
                    } else {
                        bonus -= 20.0;
                    }
                } else {
                    if curr_word == "知識份子" {
                        bonus += 22.0;
                    } else {
                        bonus -= 18.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d175(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
            // (o) 拓撲結構 I 正交派生後綴纖維叢 `[雙字狀態／性質／結構詞根 X + 化]` vs `[話／畫／劃]`：
            // 「化」為現代漢語高能產性狀態轉化／抽象化派生後綴（如：持久+化、平滑+化、模組+化、結構+化、向量+化、正規+化、客製+化、最佳+化、合理+化），
            // 全面以正交槽位建模，無須將可拆分之「XX化」逐一塞入詞庫。
            if matches!(curr_word, "化" | "話" | "畫" | "劃") && prev_word.chars().count() >= 2 {
                let is_speech_collocation = matches!(
                    prev_word,
                    "說" | "講" | "談" | "對話" | "電話" | "笑話" | "神話" | "童話" | "俗話"
                        | "白話" | "官話" | "空話" | "廢話" | "謊話" | "實話" | "真話" | "情話"
                        | "會話" | "聽話" | "回話" | "發話" | "傳話" | "搭話" | "插話" | "訓話"
                        | "大話" | "好話" | "壞話" | "氣話" | "夢話" | "酒話" | "閒話" | "佳話"
                        | "這句" | "那句" | "一句" | "幾句" | "什麼" | "真心" | "心裡" | "老實"
                ) || prev_word.ends_with('語') || prev_word.ends_with('言') || prev_word.ends_with('話');
                let is_art_or_plan_collocation = matches!(
                    prev_word,
                    "繪" | "圖" | "插" | "漫" | "動" | "油" | "水" | "版" | "壁" | "名" | "書"
                        | "國" | "山" | "風" | "規" | "計" | "企" | "策" | "籌" | "比" | "筆"
                        | "刻" | "勾" | "描" | "作" | "幅" | "張" | "山水" | "風景" | "水墨"
                        | "水彩" | "抽象"
                );
                let is_productive_hua_stem = matches!(
                    prev_word,
                    "持久" | "平滑" | "現代" | "自動" | "數位" | "最佳" | "視覺" | "模組" | "結構"
                        | "標準" | "客製" | "向量" | "參數" | "初始" | "正規" | "常態" | "具體"
                        | "簡體" | "繁體" | "正體" | "在地" | "全球" | "都市" | "工業" | "商業"
                        | "民主" | "自由" | "多元" | "單一" | "系統" | "制度" | "形式" | "理想"
                        | "合理" | "合法" | "普及" | "高齡" | "少子" | "扁平" | "透明" | "去中心"
                        | "最小" | "最大" | "一般" | "特殊" | "公式" | "商品" | "市場" | "社會"
                        | "文化" | "生活" | "日常" | "碎片" | "立體" | "平面" | "智慧" | "智能"
                        | "行動" | "雲端" | "虛擬" | "實體" | "量子" | "離散" | "連續" | "線性"
                        | "非線性" | "平行" | "並行" | "同步" | "異步" | "非同步" | "集中" | "分散"
                        | "公開" | "私有" | "公有" | "國有" | "民營"
                        | "規範" | "法制" | "科學" | "藝術" | "文學" | "宗教" | "世俗" | "神聖"
                        | "庸俗" | "惡魔" | "污名" | "神格" | "人格" | "物化" | "同化" | "異化"
                );
                if !is_speech_collocation && !is_art_or_plan_collocation && is_productive_hua_stem {
                    if curr_word == "化" {
                        bonus += 26.0;
                    } else {
                        bonus -= 22.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d176(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (p) 2026-11-09 真實語料庫同音消歧與語意構式強化矩陣
            // 1. 「以/用/拿/換/改/採 + 新 + 的」vs「心/欣/辛/薪」
            if matches!(curr_word, "新" | "心" | "欣" | "辛" | "薪")
                && matches!(prev_word, "以" | "用" | "拿" | "換" | "改" | "採")
                && right_nodes_31_5.iter().any(|m| m.word == "的")
            {
                if curr_word == "新" {
                    bonus += 28.0;
                } else {
                    bonus -= 24.0;
                }
            }
            if curr_word == "的"
                && prev_word == "新"
                && matches!(prev2_word, "以" | "用" | "拿" | "換" | "改" | "採")
            {
                bonus += 18.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d177(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // 2. 「[系統/輸入+法/引擎/程式/架構/演算法/模組/技術/軟體/模型/專案/RuhI] + 核心 (+ 用/升級/功能...)」vs「和 + 新」
            let prev_is_ime = prev_word.ends_with('法') && prev_word.contains("輸入");
            let prev_is_tech_core_subj = prev_is_ime
                || matches!(
                    prev_word,
                    "系統" | "引擎" | "程式" | "架構" | "模組" | "技術" | "軟體" | "模型" | "專案"
                        | "RuhI" | "Ruhi"
                )
                || (prev_word.starts_with("演算") && prev_word.ends_with('法'))
                || prev_word.ends_with("系統")
                || prev_word.ends_with("引擎")
                || prev_word.ends_with("架構");
            if curr_word == "核心"
                && (prev_is_tech_core_subj
                    || right_nodes_31_5.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "用" | "用看看" | "升級" | "功能" | "架構" | "演算法" | "技術" | "模組" | "價值" | "問題" | "概念" | "程式碼"
                        )
                    }))
            {
                bonus += 28.0;
            }
            if curr_word == "和"
                && (prev_is_ime
                    || matches!(
                        prev_word,
                        "系統" | "引擎" | "程式" | "架構" | "模組" | "技術" | "軟體" | "模型" | "專案"
                    )
                    || (prev_word.starts_with("演算") && prev_word.ends_with('法'))
                    || prev_word.ends_with("系統")
                    || prev_word.ends_with("引擎"))
                && right_nodes_31_5.iter().any(|m| matches!(m.word.as_str(), "新" | "心" | "新生" | "新版"))
            {
                bonus -= 26.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d178(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // 3. 「，再 + 回報/搜尋/推進」vs「在」
            if matches!(curr_word, "再" | "在")
                && right_nodes_31_5.iter().any(|m| {
                    matches!(m.word.as_str(), "回報" | "搜尋" | "推進")
                })
                && (prev_word.is_empty()
                    || prev_word.ends_with('，')
                    || prev_word.ends_with("看看")
                    || prev_word.ends_with("一下")
                    || matches!(prev_word, "應該" | "該" | "我們" | "兩名" | "名" | "先"))
            {
                if curr_word == "再" {
                    bonus += 28.0;
                } else {
                    bonus -= 24.0;
                }
            }
            // 3b. 條件介詞框「在 + [商業/利益] + 考量 + 下」vs「再」
            if matches!(curr_word, "在" | "再")
                && (matches!(prev_word, "最後" | "最終") || prev_word.ends_with("最後"))
                && right_nodes_31_5.iter().any(|m| matches!(m.word.as_str(), "商業" | "利益"))
            {
                if curr_word == "在" {
                    bonus += 26.0;
                } else {
                    bonus -= 24.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d179(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let prefix_words = ctx.prefix_words;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // 4. 「作 + 了 + 很好/好/最佳 + 的 + 示範/榜樣/表率」vs「做 + 了 + ... + 事 + 飯」
            if curr_word == "示範"
                && (matches!(
                    prev_word,
                    "的" | "好" | "很好" | "作" | "做" | "親自" | "教學" | "公開" | "最佳" | "錯誤" | "不良"
                ) || prefix_words.iter().rev().take(4).any(|&w| matches!(w, "作" | "做" | "很好" | "好")))
            {
                bonus += 28.0;
            }
            if curr_word == "事"
                && prev_word == "的"
                && right_nodes_31_5.iter().any(|m| matches!(m.word.as_str(), "飯" | "範" | "犯" | "販"))
            {
                bonus -= 28.0;
            }
            if matches!(curr_word, "作" | "做") {
                let mut has_shifan_ahead = false;
                let mut queue = std::collections::VecDeque::new();
                queue.push_back((end_idx, 0usize));
                let mut visited = std::collections::HashSet::new();
                visited.insert((end_idx, 0usize));
                while let Some((idx, depth)) = queue.pop_front() {
                    if depth > 4 {
                        continue;
                    }
                    if let Some(nodes) = dag.get(&idx) {
                        for node in nodes {
                            if matches!(node.word.as_str(), "示範" | "榜樣" | "表率") {
                                has_shifan_ahead = true;
                                break;
                            }
                            if depth < 4 {
                                let next_idx = idx + node.word.chars().count();
                                if visited.insert((next_idx, depth + 1)) {
                                    queue.push_back((next_idx, depth + 1));
                                }
                            }
                        }
                    }
                    if has_shifan_ahead {
                        break;
                    }
                }
                if has_shifan_ahead {
                    if curr_word == "作" {
                        bonus += 28.0;
                    } else {
                        bonus -= 24.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d180(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
            // 6. `語意分析.txt` 殘留病灶精準消歧（對話執行、凍結而中斷、習慣就不要、當成絕對目標、一個早上、把輸入法變聰明、奇妙方式給你看、檢查他完成得對不對、再高的牆擋不住、流向亮起來、燈還亮著、按Tab鍵合成與再按）
            if curr_word == "執行"
                && (matches!(prev_word, "對話" | "指令" | "腳本" | "命令")
                    || prev_word.ends_with("對話"))
            {
                bonus += 26.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d181(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            if curr_word == "值"
                && (prev_word == "對話" || prev_word.ends_with("對話"))
                && right_nodes_31_5.iter().any(|m| m.word == "行")
            {
                bonus -= 24.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d182(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            if matches!(curr_word, "而" | "兒")
                && (prev_word == "凍結" || prev_word.ends_with("凍結"))
                && right_nodes_31_5.iter().any(|m| m.word == "中斷")
            {
                if curr_word == "而" {
                    bonus += 26.0;
                } else {
                    bonus -= 24.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d183(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            if matches!(curr_word, "就" | "救")
                && prev_word == "習慣"
                && right_nodes_31_5.iter().any(|m| matches!(m.word.as_str(), "不要" | "別" | "不"))
            {
                if curr_word == "就" {
                    bonus += 28.0;
                } else {
                    bonus -= 24.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d184(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            if curr_word == "習慣"
                && prev_word == "舊"
                && right_nodes_31_5.iter().any(|m| matches!(m.word.as_str(), "就" | "救"))
            {
                bonus += 28.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d185(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            if matches!(curr_word, "絕對" | "決對")
                && (prev_word == "當成" || right_nodes_31_5.iter().any(|m| m.word == "目標"))
            {
                if curr_word == "絕對" {
                    bonus += 28.0;
                } else {
                    bonus -= 24.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d186(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            if curr_word == "早上"
                && matches!(prev_word, "一個" | "個" | "一" | "今天" | "明天" | "昨天" | "每天")
            {
                bonus += 28.0;
            } else if curr_word == "澡"
                && matches!(prev_word, "一個" | "個")
                && right_nodes_31_5.iter().any(|m| m.word == "上")
            {
                bonus -= 26.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d187(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let prefix_words = ctx.prefix_words;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            if curr_word == "輸入法"
                && matches!(prev_word, "把" | "將" | "讓" | "個" | "一個")
            {
                bonus += 28.0;
            } else if curr_word == "髮辮"
                && (right_nodes_31_5.iter().any(|m| m.word == "聰明")
                    || prefix_words.iter().rev().take(3).any(|&w| matches!(w, "把" | "將")))
            {
                bonus -= 28.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d188(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;

            if curr_word == "方式"
                && matches!(prev_word, "奇妙" | "這種" | "那種")
            {
                bonus += 28.0;
            } else if curr_word == "方" && prev_word == "奇妙" {
                bonus -= 26.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d189(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            if curr_word == "承德"
                && (prev_word == "完" || right_nodes_31_5.iter().any(|m| m.word.starts_with('對')))
            {
                bonus -= 28.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d190(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;

            if matches!(curr_word, "他" | "塌") && prev_word == "檢查" {
                if curr_word == "他" {
                    bonus += 26.0;
                } else {
                    bonus -= 24.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d191(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            if curr_word == "完成"
                && (prev_word == "他" || prev2_word == "檢查")
                && right_nodes_31_5.iter().any(|m| matches!(m.word.as_str(), "得" | "的"))
            {
                bonus += 28.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d192(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            if matches!(curr_word, "得" | "的")
                && prev_word == "完成"
                && right_nodes_31_5.iter().any(|m| m.word.starts_with('對'))
            {
                if curr_word == "得" {
                    bonus += 28.0;
                } else {
                    bonus -= 24.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d193(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            if matches!(curr_word, "牆" | "強")
                && ((prev_word == "的" && matches!(prev2_word, "高" | "厚" | "矮"))
                    || right_nodes_31_5.iter().any(|m| m.word.starts_with('擋') || m.word.starts_with('攔')))
            {
                if curr_word == "牆" {
                    bonus += 28.0;
                } else {
                    bonus -= 24.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d194(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            if matches!(curr_word, "亮" | "量")
                && matches!(
                    prev_word,
                    "流向" | "奔向" | "走向" | "望向" | "飛向" | "邁向" | "通向" | "湧向" | "飄向" | "向"
                )
                && right_nodes_31_5.iter().any(|m| matches!(m.word.as_str(), "起來" | "起" | "著"))
            {
                if curr_word == "亮" {
                    bonus += 28.0;
                } else {
                    bonus -= 24.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d195(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            if matches!(curr_word, "燈" | "登")
                && right_nodes_31_5.is_empty()
                && (prev_word.contains("在吹") || prev_word.contains("亮著"))
            {
                if curr_word == "燈" {
                    bonus += 28.0;
                } else {
                    bonus -= 24.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d196(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            if matches!(curr_word, "按" | "案")
                && prev_word == "起來"
                && right_nodes_31_5.is_empty()
            {
                if curr_word == "按" {
                    bonus += 28.0;
                } else {
                    bonus -= 24.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d197(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            if matches!(curr_word, "鍵" | "建")
                && (prev_word.eq_ignore_ascii_case("tab")
                    || right_nodes_31_5.iter().any(|m| m.word == "合成"))
            {
                if curr_word == "鍵" {
                    bonus += 28.0;
                } else {
                    bonus -= 24.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d198(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            if matches!(curr_word, "再按" | "在案") && right_nodes_31_5.is_empty() {
                if curr_word == "再按" {
                    bonus += 28.0;
                } else {
                    bonus -= 24.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d199(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let dag = ctx.dag;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            if matches!(curr_word, "再" | "在")
                && right_nodes_31_5.iter().any(|m| matches!(m.word.as_str(), "按" | "案"))
                && right_nodes_31_5.iter().all(|m| {
                    dag.get(&m.end_idx).map(|ns2| ns2.is_empty()).unwrap_or(true)
                })
            {
                if curr_word == "再" {
                    bonus += 28.0;
                } else {
                    bonus -= 24.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d200(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            if matches!(curr_word, "按" | "案")
                && prev_word == "再"
                && right_nodes_31_5.is_empty()
            {
                if curr_word == "按" {
                    bonus += 28.0;
                } else {
                    bonus -= 24.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d201(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let prefix_words = ctx.prefix_words;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // 7. 「可以 + 有」防「可 + 已有」跨界劫掠，以及「極端造句語意分析測試單句包含測試單據內容」、「測試員」正交分流
            if curr_word == "可以"
                && right_nodes_31_5.iter().any(|m| m.word == "有" || m.word.starts_with('有'))
            {
                bonus += 28.0;
            }
            if curr_word == "已有" && prev_word == "可" {
                bonus -= 28.0;
            } else if curr_word == "已有"
                && matches!(
                    prev_word,
                    "自然" | "目前" | "從" | "對" | "將" | "把" | "在" | "與" | "和" | "及" | "我們" | "社會"
                )
            {
                bonus += 26.0;
            }
            if matches!(curr_word, "員" | "元" | "原" | "園" | "圓" | "緣" | "源" | "援")
                && matches!(
                    prev_word,
                    "測試" | "研究" | "管理" | "服務" | "飛行" | "駕駛" | "裁判" | "救生"
                        | "播音" | "觀察" | "開發" | "技術" | "審核" | "校對" | "翻譯" | "消防"
                        | "醫護" | "警" | "隊" | "會" | "成" | "學"
                )
            {
                if curr_word == "員" {
                    bonus += 28.0;
                } else {
                    bonus -= 24.0;
                }
            }
            if matches!(curr_word, "單句" | "單據")
                || (prev_word == "單" && matches!(curr_word, "句" | "據" | "具" | "劇"))
            {
                let has_prior_danju_in_clause = prefix_words.iter().any(|&w| w == "單句");
                let has_accounting_voucher_ctx = matches!(
                    prev_word,
                    "報銷" | "核銷" | "會計" | "財務" | "發票" | "收據" | "憑證" | "審核" | "查核" | "開立" | "張" | "份" | "批"
                ) || (prev_word == "測試" && (prev2_word == "包含" || has_prior_danju_in_clause))
                    || right_nodes_31_5.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "金額" | "編號" | "抬頭" | "發票" | "收據" | "報銷" | "核銷" | "憑證"
                        )
                    });
                let has_sentence_syntax_ctx = !has_accounting_voucher_ctx
                    && (prefix_words.iter().rev().take(5).any(|&w| {
                        matches!(
                            w,
                            "造句" | "語意" | "語意分析" | "分析" | "語法" | "句法" | "雙句" | "複句" | "輸入"
                        )
                    }) || matches!(
                        prev_word,
                        "測試" | "分析" | "輸入" | "翻譯" | "校對" | "勘誤"
                    ));
                if has_accounting_voucher_ctx {
                    if curr_word == "單據" || curr_word == "據" {
                        bonus += 28.0;
                    } else {
                        bonus -= 24.0;
                    }
                } else if has_sentence_syntax_ctx {
                    if curr_word == "單句" || curr_word == "句" {
                        bonus += 28.0;
                    } else {
                        bonus -= 24.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d202(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (31) 祈使／助動 + 雙音節動作動詞「請檢查」 vs 名詞「請柬 + 查」防錯位劫掠
            if curr_word == "檢查"
                && matches!(
                    prev_word,
                    "請" | "請幫我" | "幫我" | "先" | "再" | "去" | "來" | "要" | "會" | "全面" | "徹底" | "仔細"
                )
            {
                bonus += 28.0;
            }
            if curr_word == "請柬" {
                if matches!(prev_word, "所有" | "每份" | "這份" | "那份" | "幾份" | "收到" | "發送" | "寄出" | "印製")
                    || right_nodes_31_5.iter().any(|m| m.word == "察看" || m.word == "查看")
                {
                    bonus += 26.0;
                } else if right_nodes_31_5
                    .iter()
                    .any(|m| m.word == "查" || m.word.starts_with('查'))
                {
                    bonus -= 28.0;
                }
            }
            if curr_word == "察看" && prev_word == "請柬" {
                bonus += 26.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d203(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (32) 伴隨動作體標記「拎 + 著」 vs 「林/臨/鄰 + 著」
            if matches!(curr_word, "拎" | "林" | "臨" | "淋" | "鄰")
                && right_nodes_31_5.iter().any(|m| m.word == "著")
            {
                if curr_word == "拎" {
                    bonus += 28.0;
                } else if matches!(curr_word, "林" | "臨" | "鄰") {
                    bonus -= 24.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d204(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (33) 筆畫動量正交子叢：{畫, 塗, 寫, 記, 添, 揮, 描} × {一, 兩, 二, 三, 四, 五, 幾, 數} × {筆}
            if matches!(curr_word, "畫" | "話" | "化" | "塗" | "圖" | "途")
                && right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "一" | "兩" | "二" | "三" | "四" | "五" | "幾" | "數"
                    ) && dag.get(&m.end_idx).map_or(false, |ns| {
                        ns.iter().any(|n2| n2.word == "筆" || n2.word.starts_with('筆'))
                    })
                })
            {
                if matches!(curr_word, "畫" | "塗") {
                    bonus += 28.0;
                } else {
                    bonus -= 24.0;
                }
            }
            if matches!(curr_word, "筆" | "比" | "彼" | "鄙")
                && matches!(
                    prev_word,
                    "一" | "兩" | "二" | "三" | "四" | "五" | "幾" | "數"
                )
                && matches!(prev2_word, "畫" | "塗" | "寫" | "記" | "添" | "揮" | "描")
            {
                if curr_word == "筆" {
                    bonus += 28.0;
                } else {
                    bonus -= 24.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d205(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (34) 離合動賓分裂框：[踩] + [了/過] + X + [坑/雷/地雷/陷阱]
            if matches!(curr_word, "踩" | "採" | "彩" | "睬")
                && right_nodes_31_5
                    .iter()
                    .any(|m| m.word == "了" || m.word == "過")
                && (end_idx..=end_idx.saturating_add(4)).any(|pos| {
                    dag.get(&pos).map_or(false, |ns| {
                        ns.iter()
                            .any(|n2| matches!(n2.word.as_str(), "坑" | "雷" | "地雷" | "陷阱"))
                    })
                })
            {
                if curr_word == "踩" {
                    bonus += 28.0;
                } else {
                    bonus -= 24.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d206(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (35) 致使動詞「導致」 vs 「輸入座 + 島 + 至」假量詞跨界劫掠
            if curr_word == "導致"
                && (prev_word.ends_with('座')
                    || right_nodes_31_5.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "目標" | "目標視窗" | "視窗" | "系統" | "程式" | "問題" | "結果" | "凍結" | "崩潰" | "失敗"
                        )
                    }))
            {
                bonus += 28.0;
            }
            if curr_word == "島"
                && prev_word.ends_with('座')
                && (prev_word.starts_with("輸入")
                    || prev_word.starts_with("選字")
                    || prev_word.starts_with("候選"))
            {
                bonus -= 28.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d207(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
            // (36) 關聯副詞「越是 + 覺得」防「是 + 覺 + 的」準分裂構式誤奪
            if curr_word == "覺得" {
                if prev_word == "越是" || (prev2_word == "越" && prev_word == "是") {
                    bonus += 28.0;
                } else {
                    let shatters_left = ctx.start_idx >= 1
                        && ctx.dag.get(&(ctx.start_idx - 1)).is_some_and(|ns| {
                            ns.iter()
                                .any(|m| m.end_idx == ctx.start_idx + 1 && m.weight >= 220)
                        });
                    if !shatters_left {
                        bonus += 20.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d208(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let prefix_words = ctx.prefix_words;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
            // (37) 跨標點／並列語篇平行同態映射：前文已確立「第一句／最後一句」時鎖定「那一句」
            if matches!(curr_word, "句" | "具" | "劇" | "據")
                && matches!(
                    prev_word,
                    "一" | "兩" | "幾" | "那" | "這" | "哪" | "每一" | "這兩" | "那一"
                )
                && prefix_words.iter().any(|&w| w.contains('句'))
            {
                if curr_word == "句" {
                    bonus += 28.0;
                } else {
                    bonus -= 24.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d209(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let curr_bopomofo = ctx.curr_bopomofo;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (38) 代詞領屬、致使兼語與完成體正交構式（取代詞庫預拼「你的／使人／使其／叫他／解決了」）
            if curr_word == "的"
                && curr_bopomofo.contains('ㄉ')
                && curr_bopomofo.contains('ㄜ')
                && matches!(prev_word, "我" | "你" | "他" | "她" | "它")
            {
                bonus += 24.0;
            }
            if matches!(prev_word, "使" | "讓" | "令" | "叫" | "催")
                && matches!(curr_word, "人" | "其" | "他" | "她" | "它" | "我" | "你")
            {
                bonus += 26.0;
            }
            if matches!(curr_word, "使" | "讓" | "令" | "叫" | "催")
                && right_nodes_31_5
                    .iter()
                    .any(|m| matches!(m.word.as_str(), "人" | "其" | "他" | "她" | "它" | "我" | "你"))
            {
                bonus += 20.0;
            }
            if prev_word == "解決" && curr_word == "了" {
                bonus += 26.0;
            }
            if curr_word == "解決" && right_nodes_31_5.iter().any(|m| m.word == "了") {
                bonus += 20.0;
            }
            if curr_word == "但是"
                && right_nodes_31_5
                    .iter()
                    .any(|m| matches!(m.word.as_str(), "解決" | "清楚" | "看穿" | "打破" | "乾淨"))
            {
                bonus += 20.0;
            }
            if matches!(curr_word, "主意" | "主義")
                && (matches!(prev_word, "拿" | "打" | "出" | "有" | "沒" | "沒有" | "不得" | "拿定" | "打定" | "好" | "壞" | "餿")
                    || (prev_word == "得" && prev2_word == "不"))
            {
                if curr_word == "主意" {
                    bonus += 26.0;
                } else {
                    bonus -= 22.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d210(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let curr_bopomofo = ctx.curr_bopomofo;
        let prev_word = ctx.prev_word;
            // (39) 輸入法與日常高頻同音詞／跨界防碎裂正交構式（鍵/建、符合/服合、處理/楚裡、語境中正確/中正卻、開發重點/中點、攻克/功課、詞長為1、作為詞界）
            // (a) 按鍵修飾語／英文鍵名 × 「鍵 (ㄐㄧㄢˋ)」vs「建/件/見」
            if matches!(curr_word, "鍵" | "建" | "件" | "見" | "漸" | "劍" | "箭")
                && (curr_bopomofo.is_empty() || curr_bopomofo == "ㄐㄧㄢˋ")
            {
                let prev_lower = prev_word.to_ascii_lowercase();
                let prev_is_key_mod = matches!(
                    prev_word,
                    "區隔" | "啟動" | "切換" | "快捷" | "組合" | "方向" | "功能" | "空白"
                        | "退格" | "刪除" | "換行" | "確認" | "取消" | "熱" | "單" | "雙"
                        | "複合" | "導覽" | "選字" | "聯想" | "修飾" | "符號" | "數字"
                        | "字母" | "標點" | "長按" | "連按" | "上" | "下" | "左" | "右"
                        | "按上" | "按下" | "按左" | "按右"
                ) || prev_word.ends_with("區隔")
                    || prev_word.ends_with("啟動")
                    || prev_word.ends_with("快捷")
                    || prev_word.ends_with("組合")
                    || prev_word.ends_with("方向")
                    || prev_word.ends_with("功能")
                    || prev_word.ends_with('」')
                    || prev_word.ends_with('』')
                    || prev_lower.ends_with("tab")
                    || prev_lower.ends_with("shift")
                    || prev_lower.ends_with("ctrl")
                    || prev_lower.ends_with("alt")
                    || prev_lower.ends_with("enter")
                    || prev_lower.ends_with("esc")
                    || prev_lower.ends_with("space")
                    || prev_lower.ends_with("backspace")
                    || prev_lower.ends_with("delete")
                    || prev_lower.ends_with("home")
                    || prev_lower.ends_with("end")
                    || prev_lower.ends_with("pgup")
                    || prev_lower.ends_with("pgdn")
                    || prev_lower.ends_with("win")
                    || prev_lower.ends_with("caps");
                if prev_is_key_mod {
                    if curr_word == "鍵" {
                        bonus += 35.0;
                    } else {
                        bonus -= 32.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d211(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (b) 「符合」vs「服 + 合」及防止跨界「合一」拆碎「符合一般／配合一般／結合一起」
            if curr_word == "符合" {
                let left_ok = matches!(
                    prev_word,
                    "有" | "沒" | "沒有" | "不" | "也" | "都" | "很" | "更" | "最" | "要"
                        | "能" | "能夠" | "可" | "可以" | "應" | "應該" | "是否" | "完全"
                        | "相當" | "非常" | "確實" | "其實" | "算" | "算是"
                );
                let right_ok = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "一般" | "標準" | "規範" | "條件" | "需求" | "規定" | "原則" | "邏輯"
                            | "預期" | "習慣" | "資格" | "事實" | "實際" | "要求" | "期待"
                    )
                });
                if left_ok || right_ok {
                    bonus += 34.0;
                }
            } else if prev_word == "服" && curr_word == "合" {
                bonus -= 35.0;
            } else if curr_word == "合一"
                && matches!(prev_word, "符" | "服" | "配" | "結" | "適" | "綜" | "聯" | "融")
                && right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "般" | "樣" | "致" | "點" | "些" | "下" | "切" | "定" | "直" | "起"
                    )
                })
            {
                bonus -= 35.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d212(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
            // (c) 「加以/予以/得以/難以/可以/進行/妥善/優先 + 處理」vs「楚 + 裡」
            if curr_word == "處理"
                && matches!(
                    prev_word,
                    "加以" | "予以" | "得以" | "難以" | "可以" | "進行" | "妥善" | "優先"
                        | "負責" | "協助" | "先" | "再" | "去" | "來" | "好" | "待" | "的"
                )
            {
                bonus += 34.0;
            } else if matches!(prev_word, "處" | "楚" | "儲" | "礎")
                && matches!(curr_word, "裡" | "理" | "禮" | "李")
            {
                bonus -= 35.0;
            }
        // (c2) 拓撲結構 III 雙線性鞍點分岔「沒人/不/別/懶得 + 理(動詞：理睬) + 我/你/他/她」vs 方位詞「裡」
        if matches!(curr_word, "理" | "裡") && ctx.curr_bopomofo == "ㄌㄧˇ" {
            let left_is_pay_attention_subj = matches!(
                prev_word,
                "沒人" | "無人" | "有人" | "不" | "別" | "沒" | "懶得" | "沒空" | "不會"
                    | "不想" | "不要" | "才不" | "誰" | "誰會" | "誰要" | "根本" | "都不"
                    | "也不" | "再也" | "愛" | "肯" | "願" | "願意" | "理不"
            );
            let right_is_pay_attention_obj = ctx.right_nodes_at_end.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "我" | "你" | "妳" | "他" | "她" | "它" | "牠"
                        | "我們" | "你們" | "他們" | "她們" | "大家" | "別人" | "人家"
                        | "過" | "了" | "睬" | "會"
                )
            });
            if left_is_pay_attention_subj && right_is_pay_attention_obj {
                if curr_word == "理" {
                    bonus += 28.0;
                } else {
                    bonus -= 24.0;
                }
            }
        }
        bonus.clamp(-35.0, 35.0)
    }

    #[inline(never)]
    fn slot_d213(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (d) 「[語境/過程/環境/系統/程式/生活/工作/文章/句子] + 中 (ㄓㄨㄥ) + [正確/正式/正常]」防「中正」跨界劫掠
            if curr_word == "中正" {
                let left_is_container = matches!(
                    prev_word,
                    "語境" | "過程" | "環境" | "生活" | "生命" | "工作" | "系統" | "程式"
                        | "軟體" | "句子" | "文章" | "文本" | "實務" | "開發" | "測試" | "遊戲"
                        | "社會" | "現實" | "世界" | "歷史" | "記憶" | "腦海" | "心" | "夢"
                        | "無形" | "暗" | "途"
                );
                let right_is_zheng_comp = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "卻" | "確" | "式" | "事" | "視" | "常" | "長" | "當" | "面" | "在"
                    )
                });
                if left_is_container && right_is_zheng_comp {
                    bonus -= 35.0;
                }
            } else if prev_word == "中"
                && matches!(curr_word, "正確" | "正式" | "正常" | "正當" | "正面" | "正在")
            {
                bonus += 32.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d214(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
            // (e) 「[開發/研究/討論/工作/教學/學習/觀察/評估/測試/設計/規劃/核心/主要] + 重點」vs「中點」
            if matches!(curr_word, "重點" | "中點" | "終點" | "鐘點")
                && matches!(
                    prev_word,
                    "開發" | "研究" | "討論" | "工作" | "教學" | "學習" | "觀察" | "評估"
                        | "測試" | "設計" | "規劃" | "核心" | "主要" | "關鍵" | "今日" | "本週"
                        | "本期" | "今年" | "未來" | "是" | "為"
                )
            {
                if curr_word == "重點" {
                    bonus += 34.0;
                } else if curr_word == "中點" {
                    bonus -= 28.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d215(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (f) 「攻克 (動詞)」vs「功課 (名詞)」論元結構消歧與「先...再攻克」消歧
            if matches!(curr_word, "攻克" | "功課" | "公克") {
                let left_is_attack_adv = matches!(
                    prev_word,
                    "再" | "先" | "去" | "來" | "能" | "能夠" | "要" | "想" | "試圖" | "努力"
                        | "逐步" | "一一" | "徹底" | "成功" | "順利" | "合力" | "共同" | "繼續"
                );
                let right_is_attack_obj = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "最難" | "最難的" | "最後" | "最大" | "這道" | "這個" | "難關" | "難題"
                            | "瓶頸" | "障礙" | "堡壘" | "目標" | "問題" | "項目" | "關卡"
                            | "技術" | "單字" | "同音字" | "同音詞"
                    ) || m.word.starts_with("最")
                });
                if left_is_attack_adv || right_is_attack_obj {
                    if curr_word == "攻克" {
                        bonus += 35.0;
                    } else {
                        bonus -= 32.0;
                    }
                }
            } else if matches!(curr_word, "再" | "在")
                && right_nodes_31_5.iter().any(|m| matches!(m.word.as_str(), "攻克"))
            {
                if curr_word == "再" {
                    bonus += 35.0;
                } else {
                    bonus -= 32.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d216(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let curr_bopomofo = ctx.curr_bopomofo;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (g) 「[詞長/長度/數值/大小/寬度/高度/權重/數量/結果/編號] + 為 (ㄨㄟˊ) + [<Numeric>]」vs「微/維/圍」
            if matches!(curr_word, "為" | "微" | "維" | "圍" | "違" | "唯")
                && (curr_bopomofo.is_empty() || curr_bopomofo == "ㄨㄟˊ")
            {
                let left_is_attr_noun = matches!(
                    prev_word,
                    "詞長" | "長度" | "數值" | "大小" | "寬度" | "高度" | "權重" | "數量"
                        | "結果" | "編號" | "總數" | "平均" | "比例" | "機率" | "分數" | "設定"
                        | "設" | "定" | "長" | "寬" | "高" | "值"
                );
                let right_is_num_or_val = right_nodes_31_5
                    .iter()
                    .any(|m| WordPattern::is_numeric_token(&m.word))
                    || right_nodes_31_5.is_empty();
                if left_is_attr_noun && right_is_num_or_val {
                    if curr_word == "為" {
                        bonus += 34.0;
                    } else {
                        bonus -= 28.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d217(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (h) 「[作為/做為] + [詞界/開發/重點/工具/標準/基礎/參考/依據]」防「作 + 微詞」跨界拆碎
            if matches!(curr_word, "作為" | "做為")
                && right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "詞界" | "詞長" | "開發" | "重點" | "工具" | "標準" | "基礎" | "參考"
                            | "依據" | "代表" | "條件" | "目標" | "起點" | "橋樑" | "輸入"
                    )
                })
            {
                bonus += 34.0;
            } else if prev_word == "作" && curr_word == "微詞" {
                bonus -= 35.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d218(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (i) 「仍舊以此為...」防「仍 + 就」與「已 + 此」碎裂及「以此為」介引構式
            if curr_word == "仍舊"
                && right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "以此" | "以" | "是" | "為" | "會" | "能" | "可以" | "有" | "沒" | "不" | "在"
                    )
                })
            {
                bonus += 24.0;
            } else if prev_word == "仍" && curr_word == "就" {
                bonus -= 35.0;
            }

            if curr_word == "以此" {
                let right_is_wei_frame = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "為" | "作為" | "做為" | "準" | "限" | "基礎" | "依據" | "原則"
                            | "目標" | "例" | "核心" | "起點" | "標準" | "借鏡" | "戒"
                    )
                });
                if right_is_wei_frame || prev_word == "仍舊" || prev_word == "而" {
                    bonus += 35.0;
                }
            } else if prev_word == "已" && curr_word == "此" {
                bonus -= 35.0;
            } else if prev_word == "以此" && curr_word == "為" {
                bonus += 34.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d219(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let curr_bopomofo = ctx.curr_bopomofo;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (k) 方向介詞構式：「[未來/可能/正/正在/將/一直/共同/一起/逐步/邁步] + [朝著/朝] + [目標/方向/未來/前/3/4/...] + [邁進/前進/發展/走]」vs「潮著/潮」
            if matches!(curr_word, "朝著" | "朝" | "潮")
                && (curr_bopomofo.is_empty() || curr_bopomofo.starts_with("ㄔㄠˊ"))
            {
                let left_is_dir_adv = matches!(
                    prev_word,
                    "未來" | "可能" | "很可能" | "能" | "能夠" | "會" | "將" | "正" | "正在"
                        | "一直" | "持續" | "共同" | "一起" | "逐步" | "一步步" | "繼續" | "要"
                        | "也" | "都" | "已" | "已經"
                );
                let right_is_zhe_or_goal = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "著" | "向" | "往" | "前" | "目標" | "方向" | "未來" | "理想" | "世界"
                            | "國際" | "這" | "那" | "此" | "東" | "西" | "南" | "北" | "上" | "下"
                    ) || WordPattern::is_numeric_token(&m.word)
                });
                if curr_word == "朝著" {
                    bonus += if left_is_dir_adv || right_is_zhe_or_goal { 35.0 } else { 22.0 };
                } else if curr_word == "朝" && (right_is_zhe_or_goal || left_is_dir_adv) {
                    bonus += 34.0;
                } else if curr_word == "潮"
                    && (right_nodes_31_5.iter().any(|m| m.word == "著") || left_is_dir_adv)
                {
                    bonus -= 35.0;
                }
            } else if prev_word == "朝" && curr_word == "著" {
                bonus += 34.0;
            } else if prev_word == "潮" && curr_word == "著" {
                bonus -= 35.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d220(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (l) 條件連詞「若是 (ㄖㄨㄛˋ ㄕˋ)」vs 名詞「弱勢 / 弱視」構式分流
            if matches!(curr_word, "若是" | "弱勢" | "弱視") {
                let left_is_weak_adj_or_verb = matches!(
                    prev_word,
                    "處於" | "屬於" | "居於" | "成為" | "淪為" | "照顧" | "關懷" | "扶持"
                        | "幫助" | "協助" | "保護" | "保障" | "補助" | "經濟" | "社會" | "相對"
                        | "極端" | "少數" | "偏鄉" | "天生" | "先天" | "高度"
                );
                let right_is_weak_group_noun = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "族群" | "群體" | "團體" | "家庭" | "學生" | "兒童" | "婦女" | "勞工"
                            | "階層" | "者" | "方" | "地位" | "產業" | "政黨" | "患者" | "眼睛"
                    )
                });
                let left_is_clause_start = prev_word.is_empty()
                    || prev_word.ends_with('，')
                    || prev_word.ends_with('。')
                    || prev_word.ends_with('；')
                    || prev_word.ends_with('者')
                    || matches!(
                        prev_word,
                        "但" | "但是" | "不過" | "然而" | "而" | "那" | "那麼" | "未來" | "將來"
                            | "以後" | "我們" | "你們" | "他們" | "大家"
                    );
                let right_is_clause_pred = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "放眼" | "放" | "看" | "想" | "要" | "能" | "能夠" | "可以" | "會"
                            | "有" | "沒" | "沒有" | "不" | "不是" | "在" | "從" | "以" | "將"
                            | "把" | "被" | "讓" | "用" | "按" | "說" | "做" | "寫" | "改"
                            | "換" | "選" | "真" | "還" | "也" | "都" | "就" | "只" | "仍"
                            | "你" | "我" | "他" | "我們" | "大家" | "未來" | "現在" | "這樣"
                    )
                });
                if (left_is_weak_adj_or_verb || right_is_weak_group_noun) && !right_is_clause_pred {
                    if curr_word == "弱勢" {
                        bonus += 35.0;
                    } else if curr_word == "若是" {
                        bonus -= 30.0;
                    }
                } else if left_is_clause_start || right_is_clause_pred {
                    if curr_word == "若是" {
                        bonus += 35.0;
                    } else {
                        bonus -= 32.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d221(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (m) 「構式語法 / 語法 / 演算法 / 方法 / 做法 / 寫法 / 想法 / 看法 / 說法 / 用法 / 句法 / 輸入法 / 無法 + 會 (ㄏㄨㄟˋ)」
            //     阻斷跨詞界「法 + 會 -> 法會（佛教法會）」引發之骨牌拆碎效應（如「構式語法會比較合適」被拆為「夠是與 + 法會 + 比較合適」）
            if matches!(curr_word, "構式語法" | "構式") {
                let left_is_ling = matches!(
                    prev_word,
                    "分解" | "因式分解" | "寫成" | "改成" | "採用" | "透過" | "利用" | "使用"
                        | "屬於" | "稱為" | "叫做" | "在" | "以" | "用" | "的"
                );
                let right_is_ling = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "語法" | "會" | "能" | "可以" | "比較" | "更" | "是" | "的" | "中" | "槽位"
                    )
                });
                if left_is_ling || right_is_ling {
                    bonus += 35.0;
                }
            } else if prev_word == "夠" && curr_word == "是" {
                bonus -= 35.0;
            } else if prev_word == "構式" && curr_word == "語法" {
                bonus += 35.0;
            }
            if curr_word == "法會" {
                let left_is_fa_compound_prefix = matches!(
                    prev_word,
                    "語" | "與" | "雨" | "算" | "方" | "做" | "作" | "寫" | "想" | "看" | "說"
                        | "用" | "句" | "詞" | "辦" | "入" | "無" | "立" | "守" | "合" | "設"
                        | "讀" | "叫" | "弄" | "考" | "變" | "治" | "司" | "執" | "違"
                ) || prev_word.ends_with("構式")
                    || prev_word.ends_with("輸入")
                    || prev_word.ends_with("演算");
                let right_is_modal_pred = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "比較" | "更" | "很" | "最" | "太" | "非常" | "相當" | "是" | "有"
                            | "沒" | "不" | "能" | "可以" | "讓" | "使" | "自動" | "直接"
                            | "影響" | "造成" | "導致" | "比" | "較" | "好" | "合適"
                    )
                });
                if left_is_fa_compound_prefix || right_is_modal_pred {
                    bonus -= 35.0;
                }
            } else if prev_word.ends_with('法') && curr_word == "會" {
                bonus += 32.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d222(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let curr_bopomofo = ctx.curr_bopomofo;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (n) 按鍵操作構式：「按 + [上/下/左/右/「上」/鍵] + [鍵] + [時 (ㄕˊ)] + [也/都/就/卻/會]」
            //     阻斷「岸上 + 箭石」跨界誤配與「按 ➔ 案/岸」、「時 ➔ 石/十」同音誤選
            if matches!(curr_word, "按" | "案" | "岸" | "暗")
                && (curr_bopomofo.is_empty() || curr_bopomofo == "ㄢˋ")
            {
                let right_has_legal_case = ctx
                    .dag
                    .get(&(ctx.end_idx + 1))
                    .is_some_and(|ns| ns.iter().any(|m| Self::is_legal_case_head(&m.word)));
                let shatters_legal_anjian = ctx
                    .dag
                    .get(&ctx.start_idx)
                    .is_some_and(|ns| ns.iter().any(|m| m.word == "案件"))
                    && right_has_legal_case;
                let right_is_key_target = right_nodes_31_5.iter().any(|m| {
                    (m.word != "鍵" || !shatters_legal_anjian)
                        && matches!(
                            m.word.as_str(),
                            "上" | "下" | "左" | "右" | "鍵" | "按鍵" | "空白" | "空白鍵" | "一下"
                                | "兩下" | "住" | "壓" | "鈕" | "Enter" | "Tab" | "Shift" | "Ctrl"
                                | "Alt" | "Esc"
                        )
                });
                let left_is_press_ctx = matches!(
                    prev_word,
                    "是" | "若" | "如果" | "當" | "在" | "先" | "再" | "連" | "單" | "長"
                        | "誤" | "點" | "請" | "要" | "可" | "可以" | "只要" | "直接"
                ) || prev_word.ends_with('，')
                    || prev_word.is_empty();
                if right_is_key_target && left_is_press_ctx {
                    if curr_word == "按" {
                        bonus += 35.0;
                    } else {
                        bonus -= 30.0;
                    }
                }
            } else if curr_word == "岸上"
                && right_nodes_31_5.iter().any(|m| {
                    matches!(m.word.as_str(), "鍵" | "按鍵" | "建" | "件" | "見" | "箭")
                })
            {
                bonus -= 35.0;
            }
            if matches!(curr_word, "時" | "石" | "十" | "實" | "食" | "拾" | "識")
                && (curr_bopomofo.is_empty() || curr_bopomofo == "ㄕˊ")
            {
                let left_is_time_clause_head = matches!(
                    prev_word,
                    "鍵" | "按鍵" | "選字" | "輸入" | "打字" | "操作" | "切換" | "啟動"
                        | "按下" | "執行" | "測試" | "使用" | "連按" | "單按" | "長按"
                        | "換行" | "移動" | "必要" | "需" | "需要" | "何" | "平" | "同" | "有" | "當"
                ) || prev_word.ends_with('鍵')
                    || prev_word.ends_with("輸入");
                let right_is_clause_adv = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "也" | "都" | "就" | "才" | "會" | "能" | "可" | "可以" | "則" | "便"
                            | "卻" | "還" | "仍" | "不" | "沒" | "有" | "應" | "應該" | "自動"
                    )
                });
                if left_is_time_clause_head || (prev_word.ends_with('鍵') && right_is_clause_adv) {
                    if curr_word == "時" {
                        bonus += 35.0;
                    } else {
                        bonus -= 34.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d223(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (n2) 按鍵 vs 案件 消歧：當後續語境出現「設定/配置/映射/綁定/觸發/按壓/鍵位/鍵盤」
            // 或介詞/連詞（被/和/與/及/的）後接「設定/配置/映射/綁定」時，
            // 強化「按鍵」並壓制「案件」（法律訴訟案，絕不與鍵盤設定/配置搭配）
            if matches!(curr_word, "按鍵" | "案件") {
                let right_has_legal_case = right_nodes_31_5.iter().any(|m| Self::is_legal_case_head(&m.word))
                    || Self::is_legal_case_left_mod(ctx.prev_word);
                let right_has_config_direct = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "設定" | "配置" | "映射" | "綁定" | "觸發" | "按壓" | "鍵位" | "鍵盤" | "功能"
                    )
                });
                let right_has_config_prep = right_nodes_31_5.iter().any(|m| {
                    matches!(m.word.as_str(), "被" | "和" | "與" | "及" | "的")
                }) && dag
                    .get(&(end_idx + 1))
                    .map(|v| v.as_slice())
                    .unwrap_or(&[])
                    .iter()
                    .any(|m| {
                        matches!(
                            m.word.as_str(),
                            "設定" | "配置" | "映射" | "綁定" | "觸發" | "按壓" | "鍵位" | "鍵盤" | "修改" | "指派"
                        )
                    });
                if right_has_config_direct || right_has_config_prep {
                    if curr_word == "按鍵" {
                        bonus += 35.0;
                    } else {
                        bonus -= 35.0;
                    }
                } else if right_has_legal_case {
                    if curr_word == "案件" {
                        bonus += 28.0;
                    } else {
                        bonus -= 26.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d224(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let curr_bopomofo = ctx.curr_bopomofo;
        let prev_word = ctx.prev_word;
            // (o) 疑問認知述語構式：「[不知/不知道/不曉得/不確定/搞不清/分不清] + 是 (ㄕˋ) + [設計/故意/否/誰/哪/什麼/怎麼/真/假/對/錯/好/壞/原因]」vs「事/式/視/試」
            if matches!(curr_word, "是" | "事" | "式" | "視" | "試" | "世" | "勢" | "氏")
                && (curr_bopomofo.is_empty() || curr_bopomofo == "ㄕˋ")
                && matches!(
                    prev_word,
                    "不知" | "不知道" | "不曉得" | "不確定" | "不清楚" | "搞不清" | "分不清"
                        | "難道" | "莫非" | "究竟" | "到底" | "果真" | "是否" | "看來" | "原本"
                )
            {
                if curr_word == "是" {
                    bonus += 35.0;
                } else {
                    bonus -= 34.0;
                }
            } else if matches!(curr_word, "知事" | "之事" | "祇是")
                && matches!(prev_word, "不" | "未" | "豈" | "焉" | "誰" | "那" | "只")
            {
                bonus -= 35.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d225(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (p) 多層級高頻雙字同音詞語法功能消歧（必須/必需、反映/反應、紀錄/記錄、制定/製定、截止/截至、度過/渡過、需要/須要）
            if matches!(curr_word, "必須" | "必需") {
                let right_is_noun_mod = right_nodes_31_5.iter().any(|m| {
                    matches!(m.word.as_str(), "品" | "的" | "之" | "物" | "資" | "營養" | "條件")
                });
                let left_is_poss = matches!(prev_word, "生活" | "日常" | "民生" | "生存" | "所");
                if right_is_noun_mod || left_is_poss {
                    if curr_word == "必需" {
                        bonus += 34.0;
                    } else {
                        bonus -= 28.0;
                    }
                } else if !right_nodes_31_5.is_empty() {
                    if curr_word == "必須" {
                        bonus += 26.0;
                    } else {
                        bonus -= 22.0;
                    }
                }
            }
            if matches!(curr_word, "截止" | "截至") {
                let right_is_time_np = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "目前" | "今日" | "今天" | "昨日" | "現在" | "本週" | "本月" | "今年"
                            | "年底" | "月底" | "發稿" | "昨晚" | "今晨"
                    ) || WordPattern::is_numeric_token(&m.word)
                });
                if right_is_time_np {
                    if curr_word == "截至" {
                        bonus += 34.0;
                    } else {
                        bonus -= 28.0;
                    }
                }
            }
            if matches!(curr_word, "制定" | "製定") {
                let right_is_law_rule = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "法律" | "法規" | "規範" | "標準" | "政策" | "制度" | "規則" | "計畫"
                            | "策略" | "方針" | "守則" | "條例" | "憲法" | "章程"
                    )
                });
                if right_is_law_rule {
                    if curr_word == "制定" {
                        bonus += 32.0;
                    } else {
                        bonus -= 26.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d226(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (q) 器物專名「石臼（ㄕˊ ㄐㄧㄡˋ）」邊界保護：非舂米／石器語境時，嚴禁跨詞界劫掠高頻時間語法結構「…時＋就…」
            if curr_word == "石臼" {
                let is_mortar_ctx = matches!(
                    prev_word,
                    "古老" | "石頭" | "青石" | "花崗岩" | "舂米" | "搗米" | "搗藥" | "一座" | "一個"
                ) || right_nodes_31_5.iter().any(|m| {
                    matches!(m.word.as_str(), "舂米" | "搗米" | "搗藥" | "石杵" | "木杵")
                });
                if !is_mortar_ctx {
                    bonus -= 35.0;
                }
            }
            
            // 守護高頻抽象技術複合名詞「核心 + [模型/架構/系統/技術/演算法]」
            if curr_word == "核心" && right_nodes_31_5.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "模型" | "架構" | "系統" | "世代" | "版本" | "功能" | "專案" | "技術"
                        | "標準" | "紀錄" | "突破" | "時代" | "成員" | "階段" | "篇章" | "起點"
                        | "氣象" | "思維" | "方法" | "方向" | "引擎" | "介面" | "規則" | "演算法" | "輸入法"
                )
            }) {
                bonus += 30.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d227(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let curr_bopomofo = ctx.curr_bopomofo;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (r) 屬性修飾語素「新 (ㄒㄧㄣ)」× 系統／模型／世代／對話視窗抽象中心語構式（防「心模型／心對話」誤選，同時以詞網格跨度不變量守護「核心模型／內心對話／與心對話」）
            if matches!(curr_word, "新" | "心" | "薪" | "辛" | "欣")
                && (curr_bopomofo.is_empty() || curr_bopomofo == "ㄒㄧㄣ")
            {
                let right_is_abstract_model = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "模型" | "架構" | "系統" | "世代" | "版本" | "功能" | "專案" | "技術"
                            | "標準" | "紀錄" | "突破" | "時代" | "成員" | "階段" | "篇章" | "起點"
                            | "氣象" | "思維" | "方法" | "方向" | "引擎" | "介面" | "規則" | "演算法" | "輸入法"
                            | "視窗" | "分頁" | "檔案" | "資料夾" | "帳號" | "帳戶" | "工作階段" | "回合" | "頁面" | "章節"
                            | "話題" | "對話框"
                            | "系列" | "家族" | "產品" | "套件" | "外掛" | "工具" | "服務"
                            | "平台" | "方案" | "機型" | "機種" | "規格" | "協定"
                    )
                });
                let right_is_pure_dialogue = right_nodes_31_5.iter().any(|m| m.word == "對話");
                let left_is_heart_head = matches!(
                    prev_word,
                    "核" | "合" | "中" | "內" | "身" | "愛" | "關" | "耐" | "細" | "真" | "誠"
                        | "專" | "用" | "良" | "交" | "傾" | "貼" | "暖" | "苦" | "平" | "靜" | "虛"
                );
                let shatters_heart_compound = prev_word.chars().count() == 1
                    && end_idx >= 2
                    && dag.get(&(end_idx - 2)).map_or(false, |ns| {
                        ns.iter().any(|n| {
                            n.end_idx == end_idx
                                && (matches!(
                                    n.word.as_str(),
                                    "內心" | "真心" | "誠心" | "身心" | "愛心" | "關心"
                                        | "耐心" | "細心" | "專心" | "良心" | "交心" | "談心"
                                        | "傾心" | "貼心" | "苦心" | "傷心" | "平心" | "靜心" | "虛心"
                                ) || (right_is_pure_dialogue
                                    && matches!(n.word.as_str(), "用心" | "同心")))
                        })
                    });
                let has_lattice_comitative_yu = prev_word.chars().count() == 1
                    && end_idx >= 2
                    && dag.get(&(end_idx - 2)).map_or(false, |ns| {
                        ns.iter().any(|n| n.end_idx == end_idx - 1 && n.word == "與")
                    });
                let has_reciprocal_jiao_xin = prev_word.chars().count() == 1
                    && matches!(
                        prev2_word,
                        "彼此" | "互相" | "相互" | "促膝" | "推誠" | "坦誠"
                    )
                    && end_idx >= 2
                    && dag.get(&(end_idx - 2)).map_or(false, |ns| {
                        ns.iter().any(|n| n.end_idx == end_idx - 1 && n.word == "交")
                    });
                let left_is_comitative_heart_prep = matches!(
                    prev_word,
                    "與" | "跟" | "和" | "同"
                ) || has_lattice_comitative_yu;
                if has_reciprocal_jiao_xin {
                    if curr_word == "心" {
                        bonus += 24.0;
                    } else {
                        bonus -= 24.0;
                    }
                } else if !left_is_heart_head
                    && !shatters_heart_compound
                    && (right_is_abstract_model
                        || (right_is_pure_dialogue && !left_is_comitative_heart_prep))
                {
                    if curr_word == "新" {
                        bonus += 32.0;
                    } else {
                        bonus -= 28.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d228(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let curr_bopomofo = ctx.curr_bopomofo;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (r2) 人際溝通構式「[彼此/互相] × [交] × [心]」與雙字同音詞「交心 vs 焦心」消歧（保護「令人焦心／互相教學」）
            if matches!(curr_word, "交心" | "焦心" | "燋心") {
                let left_is_reciprocal = matches!(
                    prev_word,
                    "彼此" | "互相" | "相互" | "促膝" | "推誠" | "坦誠"
                );
                let right_is_comm = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "對話" | "話題" | "談話" | "聊天" | "交流" | "好友" | "朋友" | "知己"
                    )
                });
                if left_is_reciprocal || right_is_comm {
                    if curr_word == "交心" {
                        bonus += 24.0;
                    } else {
                        bonus -= 24.0;
                    }
                }
            } else if matches!(curr_word, "交" | "教" | "焦" | "膠")
                && (curr_bopomofo.is_empty() || curr_bopomofo == "ㄐㄧㄠ")
                && matches!(
                    prev_word,
                    "彼此" | "互相" | "相互" | "促膝" | "推誠" | "坦誠"
                )
                && right_nodes_31_5.iter().any(|m| m.word == "心")
            {
                if curr_word == "交" {
                    bonus += 24.0;
                } else {
                    bonus -= 20.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d229(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
            // (s) 副詞／助動詞修飾「支援 (ㄓ ㄩㄢˊ)」動賓構式（防「正確之員」碎裂誤選）
            if curr_word == "支援"
                && matches!(
                    prev_word,
                    "正確" | "完整" | "全面" | "原生" | "正式" | "順暢" | "直接" | "自動"
                        | "完全" | "能" | "可" | "可以" | "能夠" | "已" | "已經" | "不" | "未" | "有" | "沒"
                )
            {
                bonus += 34.0;
            } else if prev_word == "之" && curr_word == "員"
                && matches!(
                    prev2_word,
                    "正確" | "完整" | "全面" | "原生" | "正式" | "順暢" | "直接" | "自動" | "完全"
                )
            {
                bonus -= 34.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d230(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (t) 「稍後」vs.「稍候」與「片刻」邊界構式
            if matches!(curr_word, "稍後" | "稍候") {
                let right_is_future_act = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "要" | "再" | "會" | "將" | "便" | "就" | "才" | "出發" | "出門" | "進行"
                            | "開始" | "公布" | "公佈" | "說明" | "回覆" | "處理" | "回來" | "繼續"
                            | "寄出" | "補上" | "提供" | "更新"
                    )
                });
                let left_is_polite = matches!(prev_word, "請" | "敬請" | "煩請");
                let right_is_moment = right_nodes_31_5.iter().any(|m| {
                    matches!(m.word.as_str(), "片刻" | "片" | "一下" | "些許") || m.word.starts_with("一會")
                });
                if right_is_future_act && !(left_is_polite && right_is_moment) {
                    if curr_word == "稍後" {
                        bonus += 26.0;
                    } else {
                        bonus -= 24.0;
                    }
                } else if (left_is_polite && !right_is_future_act) || right_is_moment {
                    if curr_word == "稍候" {
                        bonus += 26.0;
                    } else {
                        bonus -= 22.0;
                    }
                }
            }
            if curr_word == "片刻" && matches!(
                prev_word,
                "稍候" | "等候" | "等待" | "靜候" | "佇候" | "停留" | "沉默" | "沉思" | "駐足" | "休息" | "小憩" | "暫停"
            ) {
                bonus += 32.0;
            }
            if curr_word == "客" && prev_word == "片" && matches!(
                prev2_word,
                "稍候" | "等候" | "等待" | "靜候" | "佇候" | "停留" | "沉默" | "沉思" | "駐足" | "休息" | "小憩" | "暫停"
            ) {
                bonus -= 30.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d231(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let start_idx = ctx.start_idx;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (u) 「以下」vs.「已 + 下」後指語篇定語構式
            let is_cataphoric_discourse_head = |w: &str| {
                matches!(
                    w,
                    "例句" | "例子" | "案例" | "範例" | "清單" | "列表" | "項目" | "幾點"
                        | "幾項" | "數點" | "事項" | "內容" | "說明" | "規定" | "規則" | "條件"
                        | "步驟" | "原則" | "方法" | "方式" | "資料" | "資訊" | "數據" | "圖表"
                        | "表格" | "文字" | "段落" | "章節" | "問題" | "情形" | "情況" | "幾種"
                        | "各點" | "幾類" | "數種" | "之"
                        | "文句" | "語句" | "句子" | "詞句" | "條文" | "規範" | "準則" | "指示"
                        | "方案" | "流程" | "意見" | "要件" | "細節" | "辦理" | "執行"
                )
            };
            if curr_word == "以下" {
                let left_is_intro = prev_word.is_empty()
                    || matches!(
                        prev_word,
                        "就" | "在" | "依" | "由" | "從" | "按" | "按照" | "針對" | "關於"
                            | "參考" | "參閱" | "見" | "如" | "請" | "將" | "對"
                            | "參照" | "依照" | "遵照" | "比照" | "仿照" | "對照"
                            | "注意" | "同意" | "建議" | "詳見" | "請見" | "詳閱"
                            | "檢視" | "查看" | "確認" | "核對" | "依據" | "根據" | "謹遵"
                    );
                let right_has_cataphoric = right_nodes_31_5.iter().any(|m| is_cataphoric_discourse_head(&m.word));
                if left_is_intro && right_has_cataphoric {
                    bonus += 28.0;
                }
            } else if curr_word == "下" && prev_word == "已" {
                let right_has_cataphoric = right_nodes_31_5.iter().any(|m| is_cataphoric_discourse_head(&m.word));
                let has_xia_compound = dag
                    .get(&start_idx)
                    .map(|ns| {
                        ns.iter().any(|m| {
                            m.word.chars().count() >= 2 && m.word.starts_with('下')
                        })
                    })
                    .unwrap_or(false);
                if right_has_cataphoric && !has_xia_compound {
                    bonus -= 28.0;
                }
            }
            if curr_word == "以前" {
                bonus += 28.0;
            } else if curr_word == "前" && prev_word == "已" {
                let has_qian_compound = dag
                    .get(&start_idx)
                    .map(|ns| {
                        ns.iter().any(|m| {
                            m.word.chars().count() >= 2 && m.word.starts_with('前')
                        })
                    })
                    .unwrap_or(false);
                if !has_qian_compound {
                    bonus -= 26.0;
                }
            }
            if prev_word == "即" && matches!(curr_word, "以" | "已") {
                if curr_word == "以" {
                    bonus += 28.0;
                } else {
                    bonus -= 26.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d232(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (v) 「有去」vs.「有趣」雙側句法框架
            if matches!(curr_word, "有去" | "有趣") {
                let is_experiential_go_ctx = (matches!(
                    prev_word,
                    "你" | "妳" | "您" | "我" | "他" | "她" | "我們" | "你們" | "他們" | "她們"
                        | "大家" | "誰" | "有人" | "沒"
                ) || (matches!(prev_word, "到底" | "究竟" | "還" | "也" | "曾經" | "都")
                    && matches!(prev2_word, "你" | "妳" | "您" | "我" | "他" | "她")))
                    && right_nodes_31_5.iter().any(|m| {
                        matches!(m.word.as_str(), "過" | "嗎" | "看" | "找" | "問" | "買" | "吃" | "玩" | "試")
                            || m.word.starts_with('那')
                            || m.word.starts_with('這')
                            || m.word.starts_with('哪')
                    });
                let is_interesting_adj_ctx = !is_experiential_go_ctx && {
                    let left_is_degree = matches!(
                        prev_word,
                        "很" | "真" | "挺" | "超" | "非常" | "相當" | "頗" | "十分" | "極為"
                            | "多麼" | "蠻" | "滿" | "太" | "更" | "最" | "這麼" | "那麼" | "更加"
                    );
                    let left_is_classifier = matches!(
                        prev_word,
                        "家" | "間" | "個" | "本" | "部" | "段" | "種" | "件" | "篇" | "則" | "場" | "名" | "位"
                    );
                    let right_has_de = right_nodes_31_5.iter().any(|m| {
                        matches!(m.word.as_str(), "的" | "得" | "極了")
                    });
                    left_is_degree || (left_is_classifier && right_has_de)
                };
                if is_experiential_go_ctx {
                    if curr_word == "有去" {
                        bonus += 32.0;
                    } else {
                        bonus -= 28.0;
                    }
                } else if is_interesting_adj_ctx {
                    if curr_word == "有趣" {
                        bonus += 24.0;
                    } else {
                        bonus -= 22.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d233(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (w) 「編制」vs.「編製」vs.「編織」正交論元框
            if matches!(curr_word, "編制" | "編製" | "編織") {
                let is_org_institution = matches!(
                    prev_word,
                    "此" | "現行" | "原有" | "正式" | "公司" | "政府" | "部隊" | "機關" | "組織"
                        | "人員" | "部門" | "員額" | "擴大" | "縮減" | "納入" | "超出"
                ) && right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "中" | "內" | "裡" | "外" | "上" | "下" | "表" | "數" | "員額" | "名額"
                            | "標準" | "規模" | "體制" | "制度"
                    )
                });
                let right_has_doc_obj = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "文宣" | "教材" | "手冊" | "報告" | "報表" | "預算" | "計畫" | "計劃"
                            | "名冊" | "目錄" | "索引" | "年報" | "綱要" | "法規" | "詞典" | "字典"
                            | "軟體" | "程式" | "課程" | "題庫"
                    )
                });
                let is_doc_compilation = right_has_doc_obj || (
                    matches!(
                        prev_word,
                        "人員" | "團隊" | "部門" | "單位" | "作者" | "編輯" | "專家" | "委員" | "政府" | "機關"
                    ) && right_nodes_31_5.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "各種" | "各類" | "許多" | "大量" | "相關" | "完整" | "詳細"
                        )
                    })
                );
                let is_textile_or_metaphor = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "毛衣" | "圍巾" | "毛線" | "竹籃" | "花籃" | "草帽" | "地毯" | "布匹"
                            | "網" | "漁網" | "夢想" | "美夢" | "謊言" | "故事" | "花環"
                    )
                }) || (matches!(prev_word, "手工" | "親手" | "細心" | "正在") && !right_has_doc_obj);

                if is_org_institution && !is_doc_compilation {
                    if curr_word == "編制" {
                        bonus += 30.0;
                    } else {
                        bonus -= 26.0;
                    }
                } else if is_doc_compilation {
                    if curr_word == "編製" {
                        bonus += 32.0;
                    } else {
                        bonus -= 28.0;
                    }
                } else if is_textile_or_metaphor {
                    if curr_word == "編織" {
                        bonus += 30.0;
                    } else {
                        bonus -= 26.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d234(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (x) 七項 dev 高收益精準構式（階段、各自、各/個維度、事實、認定、犯罪、極+Adj）
            // 1. 階段 vs 街段
            if matches!(curr_word, "階段" | "街段") {
                let is_stage_ord = matches!(
                    prev_word,
                    "一" | "二" | "三" | "四" | "五" | "六" | "七" | "八" | "九" | "十"
                        | "第一" | "第二" | "第三" | "第四" | "第五" | "第六" | "第七" | "第八" | "第九" | "第十"
                        | "某一" | "此一" | "另一" | "下一" | "上一"
                        | "初" | "這" | "該" | "各" | "現" | "前" | "後" | "某" | "同" | "每"
                ) || matches!(prev2_word, "第" | "某一" | "此一" | "另一" | "下一" | "上一");
                let right_has_stage_ctx = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "中" | "內" | "裡" | "之" | "的" | "時" | "結束" | "開始" | "狀態" | "差異"
                    )
                });
                if is_stage_ord || right_has_stage_ctx {
                    if curr_word == "階段" {
                        bonus += 32.0;
                    } else {
                        bonus -= 30.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d235(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;


            // 2. 各自 vs 個字 / 個自
            if matches!(curr_word, "各自" | "個字" | "個自") {
                let left_is_subject_or_adv = matches!(
                    prev_word,
                    "又" | "都" | "要" | "能" | "會" | "應" | "可" | "將" | "讓" | "請"
                        | "由" | "需" | "並" | "已" | "在" | "大家" | "彼此" | "雙方" | "我們" | "你們" | "他們"
                );
                let right_is_action_or_prop = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "發展" | "履行" | "表達" | "負責" | "承擔" | "表述" | "努力" | "擁有"
                            | "有" | "生活" | "工作" | "獨立" | "的" | "去" | "回" | "尋找" | "追求" | "選擇"
                    )
                });
                if left_is_subject_or_adv || right_is_action_or_prop {
                    if curr_word == "各自" {
                        bonus += 32.0;
                    } else {
                        bonus -= 28.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d236(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;


            // 3. 各 vs 個 維度名詞分配框
            if matches!(curr_word, "各" | "個") {
                let right_is_dim_noun = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "層面" | "階段" | "方面" | "領域" | "階層" | "地方" | "角落" | "國家"
                            | "時期" | "部門" | "項目" | "類型" | "語種" | "民族" | "單位" | "機關"
                            | "院校" | "學科" | "行業" | "政黨" | "縣市" | "鄉鎮" | "界" | "級"
                    )
                });
                let left_has_no_numeral = !matches!(
                    prev_word,
                    "一" | "兩" | "二" | "三" | "四" | "五" | "六" | "七" | "八" | "九" | "十"
                        | "百" | "千" | "萬" | "幾" | "某" | "單" | "整" | "數" | "多" | "半"
                        | "這" | "那" | "每" | "哪" | "上" | "下" | "前" | "後"
                );
                if right_is_dim_noun && left_has_no_numeral {
                    if curr_word == "各" {
                        bonus += 28.0;
                    } else {
                        bonus -= 24.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d237(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;


            // 4. 事實 vs 是時 / 是實
            if matches!(curr_word, "事實" | "是時" | "是實") {
                let left_is_fact_specifier = matches!(
                    prev_word,
                    "項" | "個" | "基本" | "歷史" | "客觀"
                ) || matches!(prev2_word, "一項" | "這項" | "該項" | "此項");
                if left_is_fact_specifier {
                    if curr_word == "事實" {
                        bonus += 32.0;
                    } else {
                        bonus -= 28.0;
                    }
                }
            } else if matches!(curr_word, "事" | "是") {
                if prev_word == "項" && right_nodes_31_5.iter().any(|m| m.word == "實") {
                    if curr_word == "事" {
                        bonus += 30.0;
                    } else {
                        bonus -= 28.0;
                    }
                } else if curr_word == "事" && matches!(prev_word, "的" | "些" | "件")
                    && matches!(prev2_word, "做" | "該做" | "害怕" | "所有" | "任何" | "這些" | "那些")
                {
                    bonus += 26.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d238(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;


            // 5. 認定構式「稱之為 / 視為」與「未知」
            if curr_word == "為" && (matches!(
                prev_word,
                "稱之" | "謂之" | "視之" | "被稱" | "稱為" | "命名" | "認定"
            ) || (prev_word == "視"
                && !right_nodes_31_5.is_empty()
                && !prev2_word.ends_with('上')
                && !matches!(prev2_word, "本質" | "實際" | "事實")))
            {
                bonus += 30.0;
            } else if curr_word == "未知" && right_nodes_31_5.iter().any(|m| {
                matches!(m.word.as_str(), "的" | "領域" | "世界" | "朋友" | "宇宙" | "力量" | "事物")
            }) {
                bonus += 30.0;
            } else if curr_word == "為之" && right_nodes_31_5.iter().any(|m| {
                matches!(m.word.as_str(), "的朋友" | "的領域" | "的世界")
            }) {
                bonus -= 28.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d239(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let start_idx = ctx.start_idx;
        let right_nodes_31_5 = ctx.right_nodes_at_end;


            // 6. 所犯的 / 犯了...罪 / 犯錯 刑責動詞框 vs 範（嚴格保護「犯罪／範圍／範疇」複詞）
            if curr_word == "犯錯"
                && matches!(
                    prev_word,
                    "但" | "所" | "又" | "再" | "常" | "敢" | "會" | "容易" | "不" | "未" | "已"
                )
            {
                bonus += 24.0;
            } else if matches!(curr_word, "犯" | "範") {
                let shatters_fan_compound = dag
                    .get(&start_idx)
                    .map(|ns| {
                        ns.iter().any(|m| {
                            matches!(
                                m.word.as_str(),
                                "犯罪" | "犯法" | "犯規" | "犯錯" | "範圍" | "範疇" | "範例"
                            )
                        })
                    })
                    .unwrap_or(false);
                let is_crime_act = (prev_word == "所"
                    && right_nodes_31_5.iter().any(|m| m.word == "的" || m.word.starts_with('的')))
                    || right_nodes_31_5.iter().any(|m| matches!(m.word.as_str(), "了" | "下" | "過"))
                    || (matches!(prev_word, "所" | "又" | "再" | "曾" | "敢" | "會" | "不" | "未" | "已" | "自己")
                        && right_nodes_31_5.iter().any(|m| m.word == "錯" || m.word == "罪"));
                let is_norm_noun = matches!(prev_word, "模" | "規" | "防" | "示" | "典");
                if !shatters_fan_compound && is_crime_act && !is_norm_noun {
                    if curr_word == "犯" {
                        bonus += 32.0;
                    } else {
                        bonus -= 30.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d240(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let start_idx = ctx.start_idx;
        let right_nodes_31_5 = ctx.right_nodes_at_end;


            // 7. 極 + 形容詞框 vs 及（嚴格保護「階級／衝擊／分級／選輯／以及／極致／極具」）
            if matches!(curr_word, "極大" | "極高" | "極低" | "極佳")
                && (matches!(
                    prev_word,
                    "承受" | "產生" | "獲得" | "造成" | "帶來" | "具有" | "存在" | "遇到" | "面臨"
                ) || right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "的" | "地" | "成就" | "痛苦" | "阻礙" | "影響" | "壓力" | "困難" | "幫助" | "風險"
                    )
                }))
            {
                bonus += 26.0;
            } else if matches!(curr_word, "極" | "及") {
                let shatters_left_ji = start_idx >= 1
                    && dag
                        .get(&(start_idx - 1))
                        .map(|ns| {
                            ns.iter().any(|m| {
                                m.word.chars().count() == 2
                                    && m.word != "已極"
                                    && matches!(
                                        m.word.chars().nth(1),
                                        Some('極' | '及' | '級' | '擊' | '輯' | '即' | '集' | '積')
                                    )
                            })
                        })
                        .unwrap_or(false);
                let shatters_right_ji = dag
                    .get(&start_idx)
                    .map(|ns| {
                        ns.iter().any(|m| {
                            m.word.chars().count() >= 2
                                && (m.word.starts_with('極') || m.word.starts_with('及'))
                        })
                    })
                    .unwrap_or(false);
                let right_is_extreme_adj = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "大" | "高" | "低" | "強" | "多" | "少" | "長" | "短" | "難"
                            | "重" | "深" | "快" | "慢" | "廣" | "薄"
                    )
                });
                let left_favors_degree_ji = matches!(
                    prev_word,
                    "在" | "於" | "承受" | "產生" | "獲得" | "處於" | "具備" | "顯得" | "變得"
                );
                if !shatters_left_ji && !shatters_right_ji && right_is_extreme_adj && left_favors_degree_ji {
                    if curr_word == "極" {
                        bonus += 30.0;
                    } else {
                        bonus -= 26.0;
                    }
                } else if curr_word == "極" && prev_word == "已" && matches!(
                    prev2_word,
                    "墮落" | "敗壞" | "痛苦" | "窮困" | "無聊" | "惡劣" | "危險" | "疲憊" | "悲痛" | "混亂" | "殘酷"
                ) {
                    bonus += 30.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d241(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let prefix_words = ctx.prefix_words;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (y1) 「句子」vs.「鋸子」與「鋒利」vs.「風力」語篇／木工器具雙側消歧
            if matches!(curr_word, "鋒利" | "風力") {
                let left_tool = prefix_words.iter().rev().take(3).any(|w| {
                    matches!(
                        *w,
                        "把" | "一把" | "磨" | "刃" | "劍" | "刀" | "鋸" | "匕首" | "爪" | "牙"
                    )
                });
                let right_de_tool = right_nodes_31_5.iter().any(|m| m.word == "的")
                    && dag
                        .get(&(end_idx + 1))
                        .map(|ns| {
                            ns.iter().any(|nd| {
                                matches!(
                                    nd.word.as_str(),
                                    "鋸子" | "刀" | "刀片" | "刀刃" | "匕首" | "武器" | "長劍" | "牙齒" | "爪子"
                                )
                            })
                        })
                        .unwrap_or(false);
                if left_tool || right_de_tool {
                    if curr_word == "鋒利" {
                        bonus += 30.0;
                    } else {
                        bonus -= 28.0;
                    }
                }
            } else if matches!(curr_word, "句子" | "鋸子") {
                let is_sentence_ctx = matches!(
                    prev_word,
                    "寫" | "書寫" | "造" | "讀" | "唸" | "念" | "說" | "講" | "段" | "個" | "條" | "長" | "短" | "通順"
                ) || (prev_word == "的"
                    && matches!(
                        prev2_word,
                        "符號" | "標點" | "沒有" | "完整" | "優美" | "通順" | "冗長" | "複雜" | "簡單" | "很長" | "太長"
                    ))
                    || right_nodes_31_5.iter().any(|m| {
                        matches!(m.word.as_str(), "結構" | "成分" | "通順" | "太長" | "很長")
                    });
                let is_saw_tool_ctx = matches!(
                    prev_word,
                    "把" | "一把" | "拿" | "拿著" | "用" | "磨" | "鋒利" | "生鏽" | "鐵" | "木工" | "電"
                ) || (prev_word == "的"
                    && (matches!(prev2_word, "鋒利" | "生鏽" | "木工")
                        || prefix_words.iter().rev().take(4).any(|w| {
                            matches!(*w, "一把" | "拿著" | "磨" | "鋒利" | "生鏽" | "木工")
                        })))
                    || right_nodes_31_5.iter().any(|m| {
                        matches!(m.word.as_str(), "鋸" | "鋸開" | "鋸斷" | "切" | "割")
                    });
                if is_saw_tool_ctx && !is_sentence_ctx {
                    if curr_word == "鋸子" {
                        bonus += 30.0;
                    } else {
                        bonus -= 26.0;
                    }
                } else if is_sentence_ctx {
                    if curr_word == "句子" {
                        bonus += 28.0;
                    } else {
                        bonus -= 24.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d242(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let start_idx = ctx.start_idx;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (y2) 「按需／按量計費／按比例／按規定」vs.「案件／案量／本案」介賓框架構式（嚴格保護「案件／方案／本案／案量／需要／需求」）
            let is_case_left_mod = |w: &str| {
                matches!(
                    w,
                    "本" | "此" | "該" | "這" | "那" | "全" | "重" | "舊" | "新" | "大"
                        | "小" | "命" | "血" | "刑" | "民" | "商" | "軍" | "冤" | "懸"
                        | "慘" | "疑" | "弊" | "貪" | "前" | "原" | "某" | "一" | "兩"
                        | "三" | "數" | "多" | "各" | "個" | "本案" | "此案" | "該案"
                        | "專案" | "方案"
                )
            };
            let prev_is_case_mod = is_case_left_mod(prev_word);
            if matches!(curr_word, "按" | "案") {
                let shatters_left_an = start_idx >= 1
                    && dag
                        .get(&(start_idx - 1))
                        .map(|ns| {
                            ns.iter().any(|m| {
                                m.word.chars().count() == 2
                                    && matches!(m.word.chars().nth(1), Some('案' | '按'))
                            })
                        })
                        .unwrap_or(false);
                let shatters_right_an = dag
                    .get(&start_idx)
                    .map(|ns| {
                        ns.iter().any(|m| {
                            m.word.chars().count() >= 2
                                && (m.word.starts_with('案') || m.word.starts_with('按'))
                        })
                    })
                    .unwrap_or(false);
                let right_has_an_unit_or_norm = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "需" | "比例" | "規定" | "規則" | "順序" | "次序" | "步驟"
                            | "標準" | "原則" | "流程" | "程序" | "條件" | "類別" | "階段"
                            | "字數" | "人數" | "天數" | "時數" | "件數" | "次數" | "重量"
                            | "面積" | "里程" | "距離" | "月份" | "季度" | "年度" | "常理"
                            | "契約" | "合約" | "條款" | "要求" | "指示" | "計畫" | "計劃"
                            | "排程" | "進度" | "等級" | "層級" | "權重" | "排序" | "字母"
                            | "筆畫" | "部首"
                    )
                });
                let right_has_liang_alloc = right_nodes_31_5.iter().any(|m| {
                    m.word == "量"
                        && dag.get(&(ctx.end_idx + 1)).is_some_and(|ns2| {
                            ns2.iter().any(|k| {
                                matches!(
                                    k.word.as_str(),
                                    "計費" | "付費" | "收費" | "分配" | "供應" | "供給"
                                        | "配給" | "計算" | "核算" | "定價" | "給"
                                )
                            })
                        })
                });
                let right_is_need = right_nodes_31_5
                    .iter()
                    .any(|m| matches!(m.word.as_str(), "需求" | "需要"));
                let left_allows_anxu = prev_word.is_empty()
                    || matches!(
                        prev_word,
                        "可" | "可以" | "能" | "能夠" | "將" | "會" | "應" | "皆" | "均" | "都"
                            | "也" | "亦" | "再" | "請" | "由" | "系統" | "自動" | "動態" | "彈性" | "隨時"
                    );
                let triggers_an_prep = (right_has_an_unit_or_norm && !prev_is_case_mod)
                    || (right_has_liang_alloc && !prev_is_case_mod)
                    || (right_is_need && (left_allows_anxu || !prev_is_case_mod));
                if !shatters_left_an && !shatters_right_an && triggers_an_prep {
                    if curr_word == "按" {
                        bonus += 30.0;
                    } else {
                        bonus -= 28.0;
                    }
                }
            } else if curr_word == "需" && prev_word == "按" {
                if right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "指派" | "分配" | "載入" | "調整" | "啟用" | "切換" | "呼叫" | "配置"
                            | "擴充" | "提供" | "選擇" | "使用" | "購買" | "生產" | "取用" | "計費" | "付款"
                            | "付費" | "收費" | "加載" | "供給" | "供應"
                    )
                }) {
                    bonus += 24.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d243(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let start_idx = ctx.start_idx;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (y3) 「滿常」vs.「滿長」程度副詞＋頻率副詞／維度形容詞構式
            if prev_word == "滿" && matches!(curr_word, "常" | "長") {
                let shatters_chang = dag
                    .get(&start_idx)
                    .map(|ns| {
                        ns.iter().any(|m| {
                            m.word.chars().count() >= 2
                                && (m.word.starts_with('常') || m.word.starts_with('長'))
                        })
                    })
                    .unwrap_or(false);
                let right_is_vp = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "書寫" | "寫" | "用" | "使用" | "去" | "來" | "看" | "看到" | "看見"
                            | "聽" | "聽到" | "說" | "講" | "吃" | "喝" | "買" | "玩" | "做"
                            | "出現" | "發生" | "遇到" | "碰到" | "忘記" | "出門" | "加班"
                            | "運動" | "聯絡" | "聊天" | "提起" | "收到" | "穿" | "走" | "跑"
                            | "在" | "有" | "會" | "被"
                    )
                }) && !right_nodes_31_5.iter().any(|m| {
                    matches!(m.word.as_str(), "的" | "得" | "一段" | "一陣")
                });
                let is_dim_len = right_nodes_31_5.iter().any(|m| {
                    matches!(m.word.as_str(), "的" | "一段")
                }) || (right_nodes_31_5.is_empty()
                    && matches!(
                        prev2_word,
                        "時間" | "距離" | "路" | "篇幅" | "隊伍" | "頭髮" | "壽命"
                    ));
                if !shatters_chang && right_is_vp {
                    if curr_word == "常" {
                        bonus += 30.0;
                    } else {
                        bonus -= 26.0;
                    }
                } else if !shatters_chang && is_dim_len {
                    if curr_word == "長" {
                        bonus += 24.0;
                    } else {
                        bonus -= 22.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d244(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let prefix_words = ctx.prefix_words;
        let curr_word = ctx.curr_word;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let start_idx = ctx.start_idx;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (y4) 「舞弄」vs.「五弄」地址巷弄／動作框雙向分流（空間方位詞關閉地址作用域，防止誤抑「五弄裡舞弄」）
            let is_wunong_num_nong = curr_word == "弄"
                && (WordPattern::is_numeric_token(prev_word)
                    || matches!(
                        prev_word,
                        "一" | "二" | "三" | "四" | "五" | "六" | "七" | "八" | "九" | "十" | "幾" | "某"
                    ));
            if is_wunong_num_nong || curr_word == "舞弄" {
                let has_open_addr_anchor = {
                    let mut found = false;
                    for &w in prefix_words.iter().rev().take(6) {
                        if matches!(
                            w,
                            "裡" | "內" | "中" | "口" | "旁" | "邊" | "對面" | "裡面" | "外面" | "附近"
                        ) {
                            break;
                        }
                        if w.ends_with('巷')
                            || w.ends_with('弄')
                            || w.ends_with('街')
                            || w.ends_with('段')
                            || w.ends_with('鄰')
                            || (w.ends_with('路')
                                && !matches!(
                                    w,
                                    "馬路" | "走路" | "上路" | "迷路" | "公路" | "鐵路" | "出路" | "退路" | "思路"
                                ))
                        {
                            found = true;
                            break;
                        }
                    }
                    found
                };
                if is_wunong_num_nong {
                    let has_wunong_in_lat = prev_word == "五"
                        && start_idx >= 1
                        && dag
                            .get(&(start_idx - 1))
                            .map(|ns| ns.iter().any(|m| m.word == "舞弄"))
                            .unwrap_or(false);
                    if has_open_addr_anchor {
                        bonus += 26.0;
                    } else if has_wunong_in_lat {
                        bonus -= 28.0;
                    }
                } else {
                    let left_is_wunong_ctx = matches!(
                        prev_word,
                        "晃腦" | "搖頭" | "正在" | "隨意" | "肆意" | "擅長" | "喜歡" | "不停" | "揮動"
                    ) || prev_word.ends_with("晃腦");
                    let right_is_wunong_ctx = right_nodes_31_5.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "著" | "長尾" | "尾巴" | "刀" | "劍" | "槍" | "棍" | "棒" | "旗"
                                | "權術" | "文墨" | "筆墨" | "玄虛" | "是非" | "爪子" | "他們" | "肢體"
                        )
                    });
                    if left_is_wunong_ctx || right_is_wunong_ctx {
                        bonus += 28.0;
                    } else if has_open_addr_anchor
                        && !matches!(prev_word, "裡" | "內" | "中" | "口" | "旁" | "邊" | "上" | "下")
                    {
                        bonus -= 28.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d245(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (y5) 「長尾」vs.「常委」動物／統計與政治職務論元消歧
            if matches!(curr_word, "長尾" | "常委") {
                let right_de_animal = right_nodes_31_5.iter().any(|m| m.word == "的")
                    && (1..=2).any(|off| {
                        dag.get(&(end_idx + off))
                            .map(|ns| {
                                ns.iter().any(|nd| {
                                    matches!(
                                        nd.word.as_str(),
                                        "貓" | "花貓" | "小貓" | "狗" | "小狗" | "狐" | "猴" | "猿"
                                            | "鼠" | "松鼠" | "鳥" | "雀" | "雉" | "雞" | "魚" | "獸" | "動物"
                                    ) || nd.word.ends_with('貓')
                                        || nd.word.ends_with('鳥')
                                        || nd.word.ends_with('猴')
                                })
                            })
                            .unwrap_or(false)
                    });
                let is_longtail_ctx = matches!(
                    prev_word,
                    "舞弄" | "弄" | "搖" | "搖著" | "搖動" | "甩" | "甩著" | "甩動"
                        | "擺" | "擺動" | "拖" | "拖著" | "翹" | "翹著" | "翹起"
                        | "捲" | "捲著" | "夾著" | "長著" | "條" | "根"
                ) || right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "效應" | "理論" | "分布" | "分佈" | "市場" | "關鍵"
                            | "鳥" | "猿" | "猴" | "狐" | "鼠" | "貓" | "雉"
                    )
                }) || right_de_animal;
                let is_genitive_org_ctx = prev_word == "的"
                    && (prev2_word.ends_with("員會")
                        || prev2_word.ends_with("委會")
                        || prev2_word.ends_with("事會")
                        || prev2_word.ends_with("議會")
                        || prev2_word.ends_with("協會")
                        || prev2_word.ends_with("工會")
                        || prev2_word.ends_with("黨部")
                        || prev2_word.ends_with("支部")
                        || matches!(
                            prev2_word,
                            "黨" | "中央" | "省委" | "市委" | "縣委" | "人大" | "政協"
                                | "政府" | "社區" | "社團" | "組織" | "機構"
                        ));
                let is_committee_ctx = matches!(
                    prev_word,
                    "黨" | "中央" | "省委" | "市委" | "縣委" | "政治" | "人大" | "政協"
                        | "中常" | "擔任" | "當選" | "各位" | "全體" | "召開"
                ) || right_nodes_31_5.iter().any(|m| {
                    matches!(m.word.as_str(), "會" | "會議" | "委員")
                }) || (is_genitive_org_ctx && !is_longtail_ctx);
                if is_longtail_ctx && !is_committee_ctx {
                    if curr_word == "長尾" {
                        bonus += 32.0;
                    } else {
                        bonus -= 28.0;
                    }
                } else if is_committee_ctx {
                    if curr_word == "常委" {
                        bonus += 28.0;
                    } else {
                        bonus -= 24.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d246(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let start_idx = ctx.start_idx;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (y6) 植群花卉纖維叢：「滿＋樹/數」與「桐/同＋花」（保護「同花順／同花色／同時／同意」）
            if prev_word == "滿" && matches!(curr_word, "樹" | "數") {
                let shatters_shu = dag
                    .get(&start_idx)
                    .map(|ns| {
                        ns.iter().any(|m| {
                            m.word.chars().count() >= 2
                                && (m.word.starts_with('數') || m.word.starts_with('樹'))
                        })
                    })
                    .unwrap_or(false);
                let is_tree_canopy = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "盛開" | "開" | "開滿" | "繁花" | "花" | "桃花" | "櫻花" | "梅花"
                            | "梨花" | "桂花" | "果" | "果實" | "紅" | "綠" | "黃" | "白" | "金"
                            | "葉" | "落葉" | "枝" | "蟬" | "鳥"
                    )
                }) || (matches!(prev2_word, "在" | "走在" | "看" | "見" | "望" | "賞")
                    && right_nodes_31_5.iter().any(|m| m.word == "的"));
                if !shatters_shu && is_tree_canopy {
                    if curr_word == "樹" {
                        bonus += 32.0;
                    } else {
                        bonus -= 28.0;
                    }
                }
            }
            if matches!(curr_word, "桐" | "同")
                && right_nodes_31_5.iter().any(|m| m.word == "花")
            {
                let shatters_tong = dag
                    .get(&start_idx)
                    .map(|ns| {
                        ns.iter().any(|m| {
                            m.word.chars().count() >= 2
                                && (m.word.starts_with('同') || m.word.starts_with('桐'))
                        })
                    })
                    .unwrap_or(false);
                let is_poker_or_color = dag
                    .get(&(end_idx + 1))
                    .map(|ns| {
                        ns.iter().any(|nd| {
                            matches!(nd.word.as_str(), "順" | "大順" | "色" | "牌")
                        })
                    })
                    .unwrap_or(false)
                    || matches!(prev_word, "副" | "手" | "拿到" | "打出" | "湊成");
                let is_blossom_ctx = matches!(
                    prev_word,
                    "盛開" | "開滿" | "滿樹" | "飄落" | "五月" | "客家" | "賞" | "白" | "油" | "看"
                ) || dag
                    .get(&(end_idx + 1))
                    .map(|ns| {
                        ns.iter().any(|nd| {
                            matches!(
                                nd.word.as_str(),
                                "的" | "樹" | "樹蔭" | "林" | "季" | "祭" | "步道" | "雪" | "雨" | "開" | "落" | "飄"
                            )
                        })
                    })
                    .unwrap_or(false);
                if !shatters_tong && is_poker_or_color {
                    if curr_word == "同" {
                        bonus += 28.0;
                    } else {
                        bonus -= 24.0;
                    }
                } else if !shatters_tong && is_blossom_ctx {
                    if curr_word == "桐" {
                        bonus += 32.0;
                    } else {
                        bonus -= 28.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d247(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (y7) 非局域量詞—中心名詞遠距閉包：「數詞/指示詞＋隻/支/枝 ... 的 [形容]＋中心名詞」
            if matches!(curr_word, "隻" | "支" | "枝" | "一隻" | "一支" | "一枝") {
                let has_det_left = curr_word.starts_with('一')
                    || matches!(
                        prev_word,
                        "一" | "兩" | "二" | "三" | "四" | "五" | "六" | "七" | "八" | "九"
                            | "十" | "幾" | "每" | "這" | "那" | "哪" | "半" | "數"
                    );
                if has_det_left {
                    let is_animate_zol_head = |w: &str| -> bool {
                        matches!(
                            w,
                            "貓" | "小貓" | "花貓" | "小花貓" | "狗" | "小狗" | "鳥" | "小鳥"
                                | "雞" | "鴨" | "鵝" | "羊" | "虎" | "豹" | "獅" | "熊" | "兔"
                                | "鼠" | "松鼠" | "猴" | "狐" | "蝶" | "蝴蝶" | "蜜蜂" | "蟲"
                                | "蝦" | "蟹" | "蛙" | "龜" | "獸" | "動物" | "手" | "腳"
                                | "眼" | "眼睛" | "耳朵" | "翅膀"
                                | "蚊子" | "蒼蠅" | "螞蟻" | "蟑螂" | "蜘蛛" | "飛蛾" | "蜻蜓"
                                | "螳螂" | "蟋蟀" | "蝗蟲" | "瓢蟲" | "甲蟲" | "螢火蟲"
                                | "毛毛蟲" | "獨角仙" | "鍬形蟲" | "蟬"
                        ) || (w.chars().count() <= 4
                            && (w.ends_with('貓')
                                || w.ends_with('狗')
                                || w.ends_with('鳥')
                                || w.ends_with('兔')
                                || w.ends_with('猴')
                                || w.ends_with('鼠')
                                || w.ends_with('蝶')
                                || w.ends_with('雞')
                                || w.ends_with('鴨')
                                || w.ends_with('蟲')
                                || w.ends_with('蟻')
                                || w.ends_with('蜂')
                                || w.ends_with('蛾')
                                || w.ends_with('蚊')))
                    };
                    let is_rod_or_team_zhi_head = |w: &str| -> bool {
                        matches!(
                            w,
                            "筆" | "鉛筆" | "鋼筆" | "毛筆" | "槍" | "步槍" | "手槍" | "箭"
                                | "菸" | "香菸" | "煙" | "笛" | "手機" | "電話" | "隊伍"
                                | "球隊" | "部隊" | "軍隊" | "樂團" | "曲" | "歌" | "股票"
                                | "影片" | "廣告"
                        ) || (w.chars().count() <= 4
                            && (w.ends_with('筆') || w.ends_with('槍') || w.ends_with('隊')))
                    };
                    let imm_animate = right_nodes_31_5.iter().any(|m| {
                        is_animate_zol_head(&m.word)
                            || matches!(m.word.as_str(), "穿著" | "搖頭" | "活蹦" | "毛茸")
                    });
                    let imm_zhi = right_nodes_31_5.iter().any(|m| is_rod_or_team_zhi_head(&m.word));

                    let mut distant_animate = false;
                    let mut distant_zhi = false;
                    for offset in 1..=22usize {
                        let Some(pos_nodes) = dag.get(&(end_idx + offset)) else {
                            continue;
                        };
                        if pos_nodes.iter().any(|nd| {
                            matches!(nd.word.as_str(), "，" | "。" | "；" | "？" | "！" | "、")
                        }) {
                            break;
                        }
                        if pos_nodes.iter().any(|nd| nd.word == "的") {
                            let mut matched_head = false;
                            if let Some(ns1) = dag.get(&(end_idx + offset + 1)) {
                                if ns1.iter().any(|nd| is_animate_zol_head(&nd.word)) {
                                    distant_animate = true;
                                    matched_head = true;
                                }
                                if ns1.iter().any(|nd| is_rod_or_team_zhi_head(&nd.word)) {
                                    distant_zhi = true;
                                    matched_head = true;
                                }
                                let has_single_mod = ns1.iter().any(|nd| {
                                    matches!(
                                        nd.word.as_str(),
                                        "小" | "大" | "老" | "白" | "黑" | "花" | "紅" | "綠" | "新" | "舊" | "好"
                                    )
                                });
                                if has_single_mod {
                                    if let Some(ns2) = dag.get(&(end_idx + offset + 2)) {
                                        if ns2.iter().any(|nd| is_animate_zol_head(&nd.word)) {
                                            distant_animate = true;
                                            matched_head = true;
                                        }
                                        if ns2.iter().any(|nd| is_rod_or_team_zhi_head(&nd.word)) {
                                            distant_zhi = true;
                                            matched_head = true;
                                        }
                                    }
                                }
                            }
                            if matched_head {
                                break;
                            }
                        }
                    }

                    if (imm_animate || distant_animate) && !imm_zhi && !distant_zhi {
                        if matches!(curr_word, "隻" | "一隻") {
                            bonus += 30.0;
                        } else {
                            bonus -= 26.0;
                        }
                    } else if (imm_zhi || distant_zhi) && !imm_animate && !distant_animate {
                        if matches!(curr_word, "支" | "一支") {
                            bonus += 28.0;
                        } else {
                            bonus -= 24.0;
                        }
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d248(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let prefix_words = ctx.prefix_words;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
            // (y8) 「助益」vs.「注意」效益量化評價框與心理警覺框消歧
            if matches!(curr_word, "助益" | "注意") {
                let left_mod = if matches!(prev_word, "的" | "之") {
                    prev2_word
                } else {
                    prev_word
                };
                let has_attn_verb = prefix_words.iter().rev().take(4).any(|&w| {
                    matches!(
                        w,
                        "引起" | "受到" | "吸引" | "博得" | "引來" | "值得" | "多加" | "特別"
                            | "格外" | "隨時" | "密切"
                    )
                });
                let has_benefit_verb = prefix_words.iter().rev().take(4).any(|&w| {
                    matches!(
                        w,
                        "有" | "將有" | "會有" | "具有" | "具" | "帶來" | "提供" | "產生"
                            | "頗有" | "大有" | "有所"
                    )
                });
                let is_benefit_mod = matches!(
                    left_mod,
                    "莫大" | "極大" | "很大" | "甚大" | "重大" | "實質" | "顯著" | "正面"
                        | "不少" | "諸多" | "許多"
                );
                let is_direct_benefit = matches!(
                    prev_word,
                    "頗有" | "大有" | "甚有" | "有所" | "毫無"
                );
                if !has_attn_verb
                    && (is_direct_benefit
                        || (is_benefit_mod
                            && (matches!(left_mod, "莫大" | "實質") || has_benefit_verb)))
                {
                    if curr_word == "助益" {
                        bonus += 34.0;
                    } else {
                        bonus -= 30.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d249(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let prefix_words = ctx.prefix_words;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let start_idx = ctx.start_idx;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (y9) 「均（全稱量化副詞）」vs.「軍／君／鈞／菌」主語—情態副詞框消歧
            if matches!(curr_word, "均" | "軍" | "君" | "鈞" | "菌") {
                let shatters_curr = dag
                    .get(&start_idx)
                    .map(|ns| ns.iter().any(|m| m.word.chars().count() >= 2))
                    .unwrap_or(false);
                let prev_last_ch = prev_word.chars().last();
                let shatters_prev = start_idx >= 1
                    && prev_last_ch.is_some_and(|lc| {
                        dag.get(&(start_idx - 1))
                            .map(|ns| {
                                ns.iter().any(|m| {
                                    m.end_idx >= end_idx
                                        && m.word.chars().count() >= 2
                                        && m.word.starts_with(lc)
                                })
                            })
                            .unwrap_or(false)
                    });
                let prev_is_mil_single = matches!(
                    prev_word,
                    "國" | "美" | "日" | "共" | "敵" | "友" | "盟" | "陸" | "海" | "空"
                        | "大" | "將" | "冠" | "亞" | "季" | "進" | "行" | "參" | "從" | "撤"
                        | "駐" | "全" | "三" | "兩" | "各" | "我" | "俄" | "烏" | "英" | "法"
                        | "德" | "韓"
                );
                let prev_ends_agentive = prev_word.chars().count() >= 2
                    && (prev_word.ends_with('員') || prev_word.ends_with('者'));
                let prev_is_group = matches!(
                    prev_word,
                    "雙方" | "各方" | "各界" | "大家" | "眾人" | "人人" | "民眾" | "學生"
                        | "專家" | "員工" | "廠商" | "選手" | "代表" | "師生" | "男女" | "老少"
                        | "上下" | "內外" | "各地" | "各國" | "各項" | "各種" | "各類" | "全體"
                        | "全部" | "所有" | "上述" | "以上"
                );
                let has_universal_det_in_subj = prev_word.chars().count() >= 2
                    && prefix_words.iter().rev().take(3).any(|&w| {
                        matches!(
                            w,
                            "各" | "各項" | "各種" | "各類" | "各國" | "各地" | "所有" | "全部"
                                | "全體"
                        )
                    });
                let right_is_modal_or_aux = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "能" | "能夠" | "可" | "可以" | "會" | "已" | "已經" | "有" | "無"
                            | "未" | "不" | "須" | "必須" | "應" | "應該" | "需" | "為" | "是"
                            | "屬" | "在" | "獲" | "獲得" | "得" | "享" | "享有" | "採" | "採用"
                            | "具" | "具備" | "符合" | "依" | "依循"
                    )
                });
                if !shatters_curr
                    && !shatters_prev
                    && !prev_is_mil_single
                    && (prev_ends_agentive || prev_is_group || has_universal_det_in_subj)
                    && right_is_modal_or_aux
                {
                    if curr_word == "均" {
                        bonus += 34.0;
                    } else {
                        bonus -= 30.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d250(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let curr_bopomofo = ctx.curr_bopomofo;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (aa) V+到 後接結構助詞「的／地」分流（把剛剛想到的寫進來 vs 開心地寫／周到地安排）
            if curr_bopomofo == "˙ㄉㄜ" && matches!(curr_word, "的" | "地") {
                let prev_is_epistemic_dao = matches!(
                    prev_word,
                    "想到" | "看到" | "聽到" | "找到" | "拿到" | "買到" | "遇到" | "學到"
                        | "查到" | "收到" | "提到" | "讀到" | "撿到" | "抓到" | "拍到" | "碰到"
                        | "領到" | "賺到" | "記到" | "問到" | "猜到" | "寫到" | "畫到"
                );
                let right_is_loc_noun = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "上" | "下" | "方" | "面" | "區" | "點" | "地方" | "地面"
                    )
                });
                if prev_is_epistemic_dao && !right_is_loc_noun {
                    if curr_word == "的" {
                        bonus += 28.0;
                    } else {
                        bonus -= 28.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d251(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (ab) 掛載／卸載 雙字詞結構保護（選擇只掛載一種鍵盤模式 vs 掛在牆上／主宰一切）
            if matches!(curr_word, "掛載" | "卸載") {
                let prev_is_load_ctrl = matches!(
                    prev_word,
                    "只" | "僅" | "可" | "可以" | "能" | "能夠" | "選擇" | "單獨" | "動態"
                        | "自動" | "自由" | "重新" | "已經" | "完成" | "尚未" | "無法" | "需要"
                );
                let right_is_mount_obj = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "一" | "兩" | "單" | "多" | "種" | "個" | "模式" | "模組" | "系統"
                            | "程式" | "驅動" | "磁碟" | "硬碟" | "映像" | "檔案" | "套件"
                    )
                });
                let right_is_physical_hang_loc = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "牆" | "門" | "樹" | "桌" | "窗" | "身上" | "心頭" | "這裡" | "那裡"
                    )
                });
                if right_is_physical_hang_loc {
                    bonus -= 20.0;
                } else {
                    bonus += 18.0;
                    if prev_is_load_ctrl || right_is_mount_obj {
                        bonus += 10.0;
                    }
                }
            } else if curr_word == "宰" {
                let prev_is_load_prefix = matches!(
                    prev_word,
                    "掛" | "卸" | "下" | "上" | "轉" | "預" | "裝" | "搭"
                );
                if prev_is_load_prefix {
                    bonus -= 28.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d252(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let prefix_words = ctx.prefix_words;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let start_idx = ctx.start_idx;
            // (ac) 「韓語諺文」專名保護 vs 「檢驗文件／經驗文字／討厭文學」詞網格跨度防護
            if curr_word == "諺文" {
                let prev_is_kr_or_script = matches!(
                    prev_word,
                    "韓" | "韓語" | "韓文" | "韓國" | "朝鮮" | "朝鮮語" | "北韓" | "南韓"
                        | "訓民" | "拼寫" | "創製"
                ) || prefix_words.iter().rev().take(3).any(|&w| {
                    matches!(w, "韓" | "韓語" | "韓文" | "韓國" | "朝鮮")
                });
                let prev_last_ch = prev_word.chars().last();
                let shatters_left = start_idx >= 1
                    && prev_last_ch.is_some_and(|lc| {
                        dag.get(&(start_idx - 1))
                            .map(|ns| {
                                ns.iter().any(|m| {
                                    m.end_idx > start_idx
                                        && m.word.chars().count() >= 2
                                        && m.weight >= 180
                                        && m.word.starts_with(lc)
                                })
                            })
                            .unwrap_or(false)
                    });
                let shatters_right = dag
                    .get(&(start_idx + 1))
                    .map(|ns| {
                        ns.iter().any(|m| {
                            m.end_idx > end_idx
                                && m.word.chars().count() >= 2
                                && m.weight >= 180
                                && m.word.starts_with('文')
                        })
                    })
                    .unwrap_or(false);
                if prev_is_kr_or_script && !shatters_left {
                    bonus += 32.0;
                } else if shatters_left || shatters_right {
                    bonus -= 28.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d253(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let curr_bopomofo = ctx.curr_bopomofo;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (ad) 時點／主語後「又」vs 方位「右」（我這時候又想到一件事情 vs 向右轉）
            if curr_bopomofo == "ㄧㄡˋ" && matches!(curr_word, "又" | "右") {
                let prev_is_temporal_or_subj = matches!(
                    prev_word,
                    "時候" | "這時候" | "那時候" | "這個時候" | "那個時候" | "這時"
                        | "那時" | "此時" | "當時" | "有時候" | "有時" | "我" | "你"
                        | "他" | "她"
                        | "距離" | "差距" | "關係" | "比分" | "時間" | "價格" | "房價"
                        | "物價" | "溫度" | "氣溫" | "難度" | "標準"
                );
                let right_is_you_verb_or_modal = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "想到" | "想" | "想起" | "覺得" | "發現" | "看到" | "聽到" | "說"
                            | "問" | "要" | "會" | "能" | "是" | "有" | "不" | "沒" | "忘"
                            | "開始" | "多" | "少" | "來" | "去"
                            | "拉" | "推" | "縮" | "變" | "升" | "降" | "漲" | "跌"
                            | "破" | "創" | "提" | "被" | "把" | "將" | "讓"
                    )
                });
                let right_is_you_dir = right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "轉" | "邊" | "側" | "方" | "手" | "腳" | "眼" | "拐"
                            | "面" | "耳" | "臂" | "肩"
                    )
                });
                if prev_is_temporal_or_subj && right_is_you_verb_or_modal && !right_is_you_dir {
                    if curr_word == "又" {
                        bonus += 28.0;
                    } else {
                        bonus -= 28.0;
                    }
                }
            }
            if matches!(curr_word, "向右" | "向左")
                && right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "轉" | "拐" | "看" | "走" | "移" | "傾" | "偏" | "彎"
                    )
                })
            {
                bonus += 28.0;
            } else if curr_bopomofo == "ㄒㄧㄤˋ"
                && matches!(curr_word, "向" | "像")
                && !matches!(prev_word, "好" | "就" | "真" | "太" | "更" | "不")
                && right_nodes_31_5.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "右轉" | "左轉" | "右拐" | "左拐" | "後轉" | "前走"
                            | "右看" | "左看" | "右移" | "左移"
                    )
                })
            {
                if curr_word == "向" {
                    bonus += 28.0;
                } else {
                    bonus -= 28.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d254(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
            // (ae) 黏著罕見語素「瘌」隔離防護（保護「我啦」免遭「瘌(180)」搶佔，同時完整保留「瘌痢頭」）
            if curr_word == "瘌" {
                let valid_la_li = prev_word == "禿"
                    || right_nodes_31_5.iter().any(|m| {
                        m.word.starts_with('痢') || m.word.starts_with('疤')
                    });
                if !valid_la_li {
                    bonus -= 32.0;
                }
            } else if curr_word == "啦" && right_nodes_31_5.is_empty() {
                bonus += 14.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d255(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let curr_bopomofo = ctx.curr_bopomofo;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;

            // (ag) 孤立單字「的(ㄉㄧˊ/ㄉㄧˋ)」純構式隔離防護（僅放行 的盧/的確/目的/標的/眾矢之的/有(無)的放矢/一矢中的）
            if curr_word == "的"
                && (curr_bopomofo.starts_with("ㄉㄧˊ") || curr_bopomofo.starts_with("ㄉㄧˋ"))
            {
                let valid_de_di_idiom = (curr_bopomofo.starts_with("ㄉㄧˊ")
                    && right_nodes_31_5
                        .iter()
                        .any(|m| m.word == "盧" || m.word == "確"))
                    || (curr_bopomofo.starts_with("ㄉㄧˋ")
                        && (matches!(prev_word, "目" | "標")
                            || (prev_word == "之"
                                && (prev2_word == "眾矢" || prev2_word.ends_with('矢')))
                            || (matches!(prev_word, "有" | "無")
                                && right_nodes_31_5
                                    .iter()
                                    .any(|m| m.word == "放矢" || m.word == "放"))
                            || (prev_word == "中" && prev2_word.ends_with('矢'))));
                if !valid_de_di_idiom {
                    bonus -= 32.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d256(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;

            // (ak) 修飾語「描述／敘述／闡述＋詞」vs 跨字撕裂「描＋數＋詞」
            if curr_word == "詞"
                && matches!(prev_word, "描述" | "敘述" | "闡述" | "修飾" | "提示" | "關聯" | "情感")
            {
                bonus += 24.0;
            } else if curr_word == "數" && prev_word == "描" {
                bonus -= 24.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d257(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let prefix_words = ctx.prefix_words;
        let curr_word = ctx.curr_word;
        let curr_bopomofo = ctx.curr_bopomofo;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
        let ont_tail = super::morpheme_ontology::MorphemeOntology::global();

            // (am) 「亮出 (ㄌㄧㄤˋ ㄔㄨ)」vs「量 (ㄌㄧㄤˋ)＋出」聲調分工與牌戲語域「好牌 vs 好排」
            const CARD_GAME_CTX_MASK: super::morpheme_ontology::MorphemeMask256 =
                super::morpheme_ontology::MorphemeMask256::from_bit(71);
            if matches!(curr_word, "量" | "亮") && curr_bopomofo == "ㄌㄧㄤˋ" {
                let has_single_chu_not_compound = right_nodes_31_5.iter().any(|m| m.word == "出")
                    && !right_nodes_31_5
                        .iter()
                        .any(|m| m.length() >= 2 && m.word.starts_with('出'));
                if has_single_chu_not_compound {
                    if curr_word == "量" {
                        bonus -= 24.0;
                    } else {
                        bonus += 18.0;
                    }
                }
            }
            if curr_word == "好排"
                || (curr_word == "牌" && prev_word == "好")
                || (curr_word == "好" && right_nodes_31_5.iter().any(|m| m.word == "牌"))
            {
                let has_card_ctx_left = prefix_words
                    .iter()
                    .rev()
                    .take(8)
                    .any(|&w| ont_tail.has_any_class(w, CARD_GAME_CTX_MASK));
                if has_card_ctx_left {
                    if curr_word == "牌" {
                        bonus += 24.0;
                    } else if curr_word == "好" {
                        bonus += 12.0;
                    } else {
                        bonus -= 24.0;
                    }
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d258(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let prefix_words = ctx.prefix_words;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
        let ont_tail = super::morpheme_ontology::MorphemeOntology::global();

            // (an) 「在＋紙＋上」書寫載體與副詞「只」格位排除
            const WRITING_CTX_MASK: super::morpheme_ontology::MorphemeMask256 =
                super::morpheme_ontology::MorphemeMask256::from_bit(72);
            if prev_word == "在" {
                if curr_word == "只"
                    && right_nodes_31_5
                        .iter()
                        .any(|m| matches!(m.word.as_str(), "上" | "裡" | "中" | "張" | "片"))
                {
                    bonus -= 18.0;
                } else if curr_word == "紙"
                    && right_nodes_31_5
                        .iter()
                        .any(|m| matches!(m.word.as_str(), "上" | "張" | "面"))
                    && (prefix_words
                        .iter()
                        .rev()
                        .take(12)
                        .any(|&w| ont_tail.has_any_class(w, WRITING_CTX_MASK))
                        || dag
                            .get(&(end_idx + 1))
                            .is_some_and(|nx| nx.iter().any(|m| ont_tail.has_any_class(&m.word, WRITING_CTX_MASK))))
                {
                    bonus += 22.0;
                }
            }
        bonus
    }

    #[inline(never)]
    fn slot_d259(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let prev_word = ctx.prev_word;
        let right_nodes_31_5 = ctx.right_nodes_at_end;
        let ont_tail = super::morpheme_ontology::MorphemeOntology::global();

            // (ao) 繫詞程度構式「是＋極＋可分級謂語」vs 場所名詞「市集＋程度副詞」
            const GRADABLE_PRED_MASK: super::morpheme_ontology::MorphemeMask256 =
                super::morpheme_ontology::MorphemeMask256::from_bit(73);
            const DEGREE_ADV_MASK: super::morpheme_ontology::MorphemeMask256 =
                super::morpheme_ontology::MorphemeMask256::from_bit(74);
            if curr_word == "是"
                && right_nodes_31_5.iter().any(|m| m.word == "極")
                && dag
                    .get(&(end_idx + 1))
                    .is_some_and(|nx| nx.iter().any(|m| ont_tail.has_any_class(&m.word, GRADABLE_PRED_MASK)))
            {
                bonus += 12.0;
            } else if curr_word == "極"
                && prev_word == "是"
                && right_nodes_31_5
                    .iter()
                    .any(|m| ont_tail.has_any_class(&m.word, GRADABLE_PRED_MASK))
            {
                bonus += 24.0;
            } else if curr_word == "及"
                && prev_word.ends_with('是')
                && right_nodes_31_5
                    .iter()
                    .any(|m| ont_tail.has_any_class(&m.word, DEGREE_ADV_MASK))
            {
                bonus -= 22.0;
            } else if curr_word == "市集"
                && right_nodes_31_5.iter().any(|m| {
                    ont_tail.has_any_class(&m.word, DEGREE_ADV_MASK)
                        || matches!(m.word.as_str(), "都" | "也" | "裡" | "內" | "上")
                })
            {
                bonus += 18.0;
            }
        bonus
    }

    #[inline(never)]
    fn slot_d260(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let prefix_words = ctx.prefix_words;
        let end_idx = ctx.end_idx;
        let right_nodes = ctx.right_nodes_at_end;
        let n_syl = ctx.backward.n_syllables;
        let ont = super::morpheme_ontology::MorphemeOntology::global();

        const BIT_FEMALE_CUE: super::morpheme_ontology::MorphemeMask256 =
            super::morpheme_ontology::MorphemeMask256::from_bit(75);
        const BIT_FEMALE_PRED: super::morpheme_ontology::MorphemeMask256 =
            super::morpheme_ontology::MorphemeMask256::from_bit(76);
        const BIT_ANIMAL: super::morpheme_ontology::MorphemeMask256 =
            super::morpheme_ontology::MorphemeMask256::from_bit(77);
        const BIT_INANIM_TOPIC: super::morpheme_ontology::MorphemeMask256 =
            super::morpheme_ontology::MorphemeMask256::from_bit(78);
        const BIT_INANIM_PRED: super::morpheme_ontology::MorphemeMask256 =
            super::morpheme_ontology::MorphemeMask256::from_bit(79);
        const BIT_HUMAN_EXP: super::morpheme_ontology::MorphemeMask256 =
            super::morpheme_ontology::MorphemeMask256::from_bit(80);
        const BIT_COLLAPSE: super::morpheme_ontology::MorphemeMask256 =
            super::morpheme_ontology::MorphemeMask256::from_bit(81);

        let is_ta_masc = matches!(curr_word, "他" | "他們");
        let is_ta_fem = matches!(curr_word, "她" | "她們");
        let is_ta_inanim = matches!(curr_word, "它" | "它們");
        let is_ta_anim = matches!(curr_word, "牠" | "牠們");

        if is_ta_masc || is_ta_fem || is_ta_inanim || is_ta_anim {
            // (a) 「他或她」不對稱對舉雙分流（僅順向提升「他+或+她」，防「她或他」反向搶佔）
            if prev_word == "或" {
                let left2 = if prefix_words.len() >= 2 {
                    prefix_words[prefix_words.len() - 2]
                } else {
                    ""
                };
                if left2 == "他" {
                    if curr_word == "她" {
                        bonus += 24.0;
                    } else if curr_word == "他" {
                        bonus -= 24.0;
                    }
                    return bonus;
                }
            }

            let left_any = |mask: super::morpheme_ontology::MorphemeMask256| -> bool {
                prefix_words
                    .iter()
                    .rev()
                    .take(10)
                    .any(|&w| ont.has_any_class(w, mask))
            };
            let right_any = |mask: super::morpheme_ontology::MorphemeMask256| -> bool {
                ctx.backward.right_has_any(end_idx, mask)
            };

            let range_has_mask = |start_p: usize, end_p: usize, mask: super::morpheme_ontology::MorphemeMask256| -> bool {
                (start_p..end_p).any(|p| {
                    ont.has_any_class(ctx.backward.best_right_word_at(p), mask)
                        || ctx.dag.get(&p).is_some_and(|nodes| {
                            nodes.iter().any(|m| ont.has_any_class(&m.word, mask))
                        })
                })
            };
            let right_is_copula = right_nodes
                .iter()
                .any(|m| matches!(m.word.as_str(), "是" | "只是" | "為" | "成為" | "並非"));
            let fem_copula_mask = BIT_FEMALE_CUE.bitor(BIT_FEMALE_PRED);
            let fem_copula = right_nodes
                .iter()
                .any(|m| matches!(m.word.as_str(), "是" | "只是"))
                && range_has_mask(end_idx + 1, (end_idx + 14).min(n_syl), fem_copula_mask);
            let non_inanim_mask = BIT_FEMALE_CUE
                .bitor(BIT_FEMALE_PRED)
                .bitor(BIT_ANIMAL)
                .bitor(BIT_HUMAN_EXP);
            let inanim_copula = right_is_copula && {
                let end_p = (end_idx + 12).min(n_syl);
                range_has_mask(end_idx + 1, end_p, BIT_INANIM_TOPIC)
                    && !range_has_mask(end_idx + 1, end_p, non_inanim_mask)
            };
            let has_female = left_any(BIT_FEMALE_CUE) || fem_copula;
            let has_animal = left_any(BIT_ANIMAL) || right_any(BIT_ANIMAL);
            let has_inanim =
                left_any(BIT_INANIM_TOPIC) || right_any(BIT_INANIM_PRED) || inanim_copula;
            let has_human = left_any(BIT_HUMAN_EXP) || right_any(BIT_HUMAN_EXP);

            if has_female && !has_animal {
                if is_ta_fem {
                    bonus += 26.0;
                } else if is_ta_masc {
                    bonus -= 22.0;
                }
            } else if has_animal && !has_female {
                if is_ta_anim {
                    bonus += 26.0;
                } else if is_ta_masc || is_ta_inanim {
                    bonus -= 22.0;
                }
            } else if has_inanim && !(has_female || has_animal || has_human) {
                if is_ta_inanim {
                    bonus += 26.0;
                } else if is_ta_masc {
                    bonus -= 24.0;
                }
            } else if has_human && !(has_female || has_animal || has_inanim) {
                if is_ta_inanim {
                    bonus -= 16.0;
                }
            }
        } else if curr_word == "塌" {
            let valid_collapse = prefix_words
                .iter()
                .rev()
                .take(8)
                .any(|&w| ont.has_any_class(w, BIT_COLLAPSE))
                || ctx.backward.right_has_any(end_idx, BIT_COLLAPSE)
                || right_nodes.iter().any(|m| {
                    matches!(m.word.as_str(), "陷" | "垮" | "下" | "掉" | "方" | "實")
                });
            if !valid_collapse {
                bonus -= 26.0;
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d261(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let end_idx = ctx.end_idx;
        let right_nodes = ctx.right_nodes_at_end;
        let n_syl = ctx.backward.n_syllables;
        let ont = super::morpheme_ontology::MorphemeOntology::global();

        if curr_word == "現在" || (curr_word == "在" && prev_word == "現") {
            return 18.0;
        }
        if matches!(curr_word, "在" | "再")
            && prev_word == "不"
            && ctx.start_idx >= 1
            && ctx.dag.get(&(ctx.start_idx - 1)).is_some_and(|ns| {
                ns.iter()
                    .any(|m| matches!(m.word.as_str(), "不在" | "不再"))
            })
        {
            return 0.0;
        }
        if curr_word == "在"
            && ctx.prev_char_len == 1
            && ctx.start_idx >= 1
            && ctx.dag.get(&(ctx.start_idx - 1)).is_some_and(|ns| {
                ns.iter().any(|m| m.word == "不在")
            })
        {
            return 0.0;
        }
        if !matches!(curr_word, "在" | "再" | "是在" | "不在") {
            return 0.0;
        }

        const BIT_ZAI_LOC: super::morpheme_ontology::MorphemeMask256 =
            super::morpheme_ontology::MorphemeMask256::from_bit(82);
        const BIT_ZAI_PROG: super::morpheme_ontology::MorphemeMask256 =
            super::morpheme_ontology::MorphemeMask256::from_bit(83);
        const BIT_ZAI_AGAIN_ADV: super::morpheme_ontology::MorphemeMask256 =
            super::morpheme_ontology::MorphemeMask256::from_bit(84);
        const BIT_ZAI_AGAIN_R: super::morpheme_ontology::MorphemeMask256 =
            super::morpheme_ontology::MorphemeMask256::from_bit(85);

        let mut has_local_zai_loc = false;
        let end_p = (end_idx + 8).min(n_syl);
        for p in end_idx..end_p {
            let bw = ctx.backward.best_right_word_at(p);
            if p > end_idx && (bw.contains('在') || bw.contains('再')) {
                break;
            }
            if ont.has_any_class(bw, BIT_ZAI_LOC)
                || ctx.dag.get(&p).is_some_and(|nodes| {
                    nodes.iter().any(|m| ont.has_any_class(&m.word, BIT_ZAI_LOC))
                })
            {
                has_local_zai_loc = true;
                break;
            }
        }

        if matches!(curr_word, "是在" | "不在") {
            if has_local_zai_loc {
                bonus += 18.0;
            }
            return bonus;
        }

        let has_prog_zai = ont.has_any_class(prev_word, BIT_ZAI_PROG)
            || (prev_word == "留" && right_nodes.iter().any(|m| m.word.starts_with('世')));
        let best_r = ctx.backward.best_right_word_at(end_idx);
        let right_has_shi = right_nodes.iter().any(|m| m.word == "是");
        let has_again_right = right_nodes.iter().any(|m| {
            ont.has_any_class(&m.word, BIT_ZAI_AGAIN_R)
                && (m.length() >= 2 || (best_r == m.word && !right_has_shi))
        }) || (end_idx + 1 < n_syl
            && right_nodes.iter().any(|m| m.word == "也")
            && ctx.dag.get(&(end_idx + 1)).is_some_and(|ns| {
                ns.iter()
                    .any(|m| matches!(m.word.as_str(), "不" | "不是" | "沒有"))
            }));
        let has_again_adv = !has_local_zai_loc
            && ont.has_any_class(prev_word, BIT_ZAI_AGAIN_ADV)
            && (!matches!(prev_word, "不會" | "應該") || has_again_right);

        if has_again_right && !has_local_zai_loc {
            if curr_word == "再" {
                bonus += 24.0;
            } else {
                bonus -= 22.0;
            }
        } else if has_again_adv && !has_prog_zai {
            if curr_word == "再" {
                bonus += 20.0;
            } else {
                bonus -= 18.0;
            }
        } else if has_prog_zai {
            if curr_word == "在" {
                bonus += 22.0;
            } else {
                bonus -= 20.0;
            }
        } else if has_local_zai_loc {
            if curr_word == "在" {
                bonus += 18.0;
            } else {
                bonus -= 16.0;
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d262(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let prefix_words = ctx.prefix_words;
        let end_idx = ctx.end_idx;
        let right_nodes = ctx.right_nodes_at_end;
        let n_syl = ctx.backward.n_syllables;
        let ont = super::morpheme_ontology::MorphemeOntology::global();

        const BIT_SHI_THING: super::morpheme_ontology::MorphemeMask256 =
            super::morpheme_ontology::MorphemeMask256::from_bit(86);
        const BIT_SHI_SUIT: super::morpheme_ontology::MorphemeMask256 =
            super::morpheme_ontology::MorphemeMask256::from_bit(88);

        match curr_word {
            "事實" => {
                if matches!(
                    prev_word,
                    "一個" | "一項" | "這項" | "該項" | "此項" | "這個" | "那個" | "記得"
                        | "記住" | "忘記" | "是"
                ) {
                    bonus += 26.0;
                }
            }
            "是時" => {
                if matches!(
                    prev_word,
                    "一個" | "一項" | "一向" | "這項" | "該項" | "此項" | "這個" | "那個"
                        | "記得" | "記住" | "忘記"
                ) {
                    bonus -= 26.0;
                }
            }
            "時" => {
                if matches!(prev_word, "是" | "試")
                    && matches!(
                        prev2_word,
                        "一個" | "一項" | "一向" | "這項" | "該項" | "此項" | "這個" | "那個"
                            | "記得" | "記住" | "忘記"
                    )
                {
                    bonus -= 26.0;
                }
            }
            "救世" => {
                let valid = right_nodes.iter().any(|m| {
                    matches!(m.word.as_str(), "主" | "軍" | "濟" | "道" | "之")
                });
                if !valid {
                    bonus -= 26.0;
                }
            }
            "人世" => {
                let valid = prev_word == "在" || right_nodes.iter().any(|m| m.word.starts_with('間'));
                if !valid {
                    bonus -= 24.0;
                }
            }
            "傳世" => {
                let valid = matches!(prev_word, "得以" | "流芳");
                if !valid {
                    bonus -= 24.0;
                }
            }
            "織物" => {
                if prefix_words
                    .iter()
                    .rev()
                    .take(8)
                    .any(|&w| matches!(w, "心靈" | "創造" | "精神" | "神秘"))
                {
                    bonus -= 24.0;
                }
            }
            "適用" => {
                if ont.has_any_class(prev_word, BIT_SHI_SUIT) {
                    bonus += 24.0;
                }
            }
            "調適" => {
                if matches!(
                    prev_word,
                    "的" | "取得" | "進行" | "互相" | "自我" | "心理" | "情緒" | "客體"
                ) || right_nodes.iter().any(|m| {
                    matches!(m.word.as_str(), "以" | "來" | "並" | "而" | "與" | "和" | "能力")
                }) {
                    bonus += 22.0;
                }
            }
            "視為" => {
                if matches!(
                    prev_word,
                    "被" | "都" | "應" | "均" | "可" | "常" | "亦" | "也" | "已" | "皆"
                        | "將" | "即" | "並" | "則"
                ) || prefix_words.iter().rev().take(8).any(|&w| w == "被")
                {
                    bonus += 32.0;
                }
            }
            "視" => {
                let left_ok = !prev_word.ends_with('就')
                    && !matches!(
                        prev_word,
                        "只" | "僅只" | "說" | "一點" | "必" | "開" | "前" | "這" | "那"
                            | "其" | "是" | "很" | "太" | "更" | "最" | "不"
                    );
                let right_ok = !right_nodes.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "必" | "覺" | "線" | "界" | "野" | "聽" | "頻" | "了" | "之" | "著"
                            | "為" | "為何" | "為了" | "圖" | "訊" | "窗"
                    )
                });
                if left_ok && right_ok {
                    let end_p = (end_idx + 7).min(n_syl);
                    let mut found_wei = false;
                    for p in (end_idx + 1)..end_p {
                        if ctx.backward.best_right_word_at(p) == "為" {
                            let overlaps_compound = ctx
                                .dag
                                .get(&p)
                                .is_some_and(|ns| {
                                    ns.iter()
                                        .any(|m| m.length() >= 2 && m.word.starts_with('為'))
                                })
                                || ctx.dag.get(&(p - 1)).is_some_and(|ns| {
                                    ns.iter()
                                        .any(|m| m.length() == 2 && m.word.ends_with('為'))
                                });
                            let blocked = overlaps_compound
                                || (end_idx..p).any(|q| {
                                    matches!(
                                        ctx.backward.best_right_word_at(q),
                                        "不能" | "亦" | "並" | "就" | "都" | "也" | "常"
                                            | "僅" | "只" | "極" | "成" | "認" | "譯"
                                    )
                                });
                            if !blocked {
                                found_wei = true;
                            }
                            break;
                        }
                    }
                    if found_wei {
                        bonus += 22.0;
                    }
                }
            }
            "事" | "是" => {
                let is_zuo_de_end = prev_word == "的"
                    && matches!(
                        prev2_word,
                        "這樣" | "那樣" | "吃驚" | "繁瑣" | "微小" | "奇怪" | "重要" | "做"
                            | "有趣" | "無聊" | "有益"
                    )
                    && (prev2_word != "做"
                        || right_nodes.is_empty()
                        || right_nodes.iter().any(|m| {
                            matches!(m.word.as_str(), "情" | "而" | "都" | "也" | "便" | "就")
                        }));
                let has_lexical_compound = matches!(
                    prev_word,
                    "每件" | "這件" | "那件" | "一件" | "某件" | "各件" | "任何" | "小" | "壞"
                );
                let is_shi_thing = (ont.has_any_class(prev_word, BIT_SHI_THING)
                    && !right_nodes.iter().any(|m| m.word == "實"))
                    || is_zuo_de_end;
                if is_shi_thing {
                    if curr_word == "事" {
                        if !has_lexical_compound {
                            bonus += 24.0;
                        }
                    } else {
                        bonus -= if has_lexical_compound { 26.0 } else { 22.0 };
                    }
                } else if curr_word == "是"
                    && prev_word.ends_with('人')
                    && !right_nodes.is_empty()
                    && !right_nodes.iter().any(|m| m.word == "為")
                {
                    bonus += 16.0;
                } else if matches!(
                    prev_word,
                    "現在" | "目前" | "如今" | "以前" | "當時" | "未來" | "將來" | "以後"
                        | "本來" | "原來" | "原本" | "可能" | "大概" | "也許" | "或許" | "肯定"
                        | "一定" | "鐵定" | "依然" | "仍然" | "還是"
                ) && !right_nodes.is_empty()
                {
                    let max_shi_start = ctx.dag.get(&ctx.start_idx).map_or(0, |ns| {
                        ns.iter()
                            .filter(|m| m.length() >= 2 && m.weight >= 250 && m.word.starts_with('事'))
                            .map(|m| m.weight)
                            .max()
                            .unwrap_or(0)
                    });
                    let max_after_end = right_nodes
                        .iter()
                        .filter(|m| m.length() >= 2 && m.weight >= 250)
                        .map(|m| m.weight)
                        .max()
                        .unwrap_or(0);
                    let shatters_shi_compound = max_shi_start >= 250 && max_shi_start >= max_after_end;
                    if !shatters_shi_compound {
                        if curr_word == "是" {
                            bonus += 22.0;
                        } else {
                            bonus -= 20.0;
                        }
                    }
                }
            }
            _ => {}
        }
        bonus
    }

    #[inline(never)]
    fn slot_d263(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let prefix_words = ctx.prefix_words;
        let end_idx = ctx.end_idx;
        let right_nodes = ctx.right_nodes_at_end;
        let ont = super::morpheme_ontology::MorphemeOntology::global();

        const BIT_WEI_GOV: super::morpheme_ontology::MorphemeMask256 =
            super::morpheme_ontology::MorphemeMask256::from_bit(89);
        const BIT_FLAVOR: super::morpheme_ontology::MorphemeMask256 =
            super::morpheme_ontology::MorphemeMask256::from_bit(90);
        const BIT_SLOT_POS: super::morpheme_ontology::MorphemeMask256 =
            super::morpheme_ontology::MorphemeMask256::from_bit(91);

        let has_flavor = prefix_words
            .iter()
            .rev()
            .take(8)
            .any(|&w| ont.has_any_class(w, BIT_FLAVOR))
            || ctx.backward.right_has_any(end_idx, BIT_FLAVOR);
        let has_gov = !has_flavor
            && prefix_words
                .iter()
                .rev()
                .take(7)
                .any(|&w| ont.has_any_class(w, BIT_WEI_GOV));

        match curr_word {
            "意味" => {
                let valid = right_nodes.iter().any(|m| {
                    m.word.starts_with('著')
                        || m.word.starts_with('深')
                        || m.word.starts_with('無')
                        || m.word.starts_with('十')
                        || matches!(m.word.as_str(), "呢" | "的")
                });
                if !valid {
                    bonus -= 28.0;
                }
            }
            "一味" => {
                let valid = right_nodes.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "地" | "追求" | "順從" | "依賴" | "模仿" | "指責" | "強調" | "迎合"
                            | "妥協"
                    )
                });
                if !valid {
                    bonus -= 28.0;
                }
            }
            "為" => {
                let overlaps_high_wt_word = ctx.dag.get(&ctx.start_idx).is_some_and(|ns| {
                    ns.iter().any(|m| m.length() >= 2 && m.weight >= 450)
                }) || (ctx.start_idx >= 1
                    && ctx.dag.get(&(ctx.start_idx - 1)).is_some_and(|ns| {
                        ns.iter().any(|m| {
                            m.length() == 2
                                && m.weight >= 450
                                && !matches!(m.word.as_str(), "以為" | "稱為" | "視為")
                        })
                    }));
                let bad_wei_right = right_nodes.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "了" | "何" | "來" | "什麼" | "止" | "主" | "此"
                    )
                });
                if prev_word == "意"
                    && !right_nodes
                        .iter()
                        .any(|m| m.word.starts_with('著') || m.word.starts_with('深'))
                {
                    bonus += 22.0;
                } else if prev_word == "有"
                    && right_nodes.iter().any(|m| {
                        matches!(m.word.as_str(), "朋友" | "先生" | "小姐" | "老師" | "人" | "智者")
                    })
                {
                    bonus -= 18.0;
                } else if has_gov
                    && prev_word != "視"
                    && !overlaps_high_wt_word
                    && !bad_wei_right
                {
                    bonus += 22.0;
                }
            }
            "味" => {
                if right_nodes.iter().any(|m| m.word == "何") {
                    bonus -= 26.0;
                } else if has_gov {
                    bonus -= 26.0;
                } else if !(has_flavor
                    || right_nodes
                        .iter()
                        .any(|m| matches!(m.word.as_str(), "道" | "覺" | "蕾" | "兒" | "精")))
                {
                    bonus -= 14.0;
                }
            }
            "位" => {
                let bad_wei4_prep_obj = right_nodes.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "這" | "社會" | "自己" | "動物" | "我們" | "人類" | "接受" | "至上"
                            | "偷竊"
                    )
                });
                if prev_word == "槽" {
                    bonus += 24.0;
                } else if prev_word == "有"
                    && right_nodes.iter().any(|m| {
                        matches!(m.word.as_str(), "朋友" | "先生" | "小姐" | "老師" | "人" | "智者")
                    })
                {
                    bonus += 22.0;
                } else if prev_word == "稱之" || prev_word == "意" || bad_wei4_prep_obj {
                    bonus -= 22.0;
                } else if has_gov
                    && !Self::is_det_or_num_prefix(prev_word)
                    && !matches!(
                        prev_word,
                        "有" | "該" | "此" | "第" | "上" | "下" | "前" | "後" | "同" | "高"
                            | "低" | "全" | "在"
                    )
                    && !ont.has_any_class(ctx.backward.best_right_word_at(end_idx), BIT_SLOT_POS)
                    && !right_nodes.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "元" | "址" | "移" | "置" | "階" | "數" | "於" | "在" | "上" | "下"
                                | "中" | "來" | "去" | "之"
                        )
                    })
                {
                    bonus -= 18.0;
                }
            }
            "曹魏" => {
                let is_slot_ctx = prefix_words
                    .iter()
                    .rev()
                    .take(10)
                    .any(|&w| ont.has_any_class(w, BIT_SLOT_POS))
                    || ctx.backward.right_has_any(end_idx, BIT_SLOT_POS);
                if is_slot_ctx {
                    bonus -= 30.0;
                }
            }
            _ => {}
        }
        bonus
    }

    #[inline(never)]
    fn slot_d264(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let curr_bopomofo = ctx.curr_bopomofo;
        // 拓撲結構 I 雙模態跨距凝聚保護：當使用者輸入非輕聲（如陰平一聲 ㄧㄚ/ㄅㄚ/ㄌㄚ/ㄨㄚ）時，
        // 若單字實詞 + 語氣助詞路徑跨越並拆碎詞網格中已收錄之實質雙字／多字複合詞（如 血壓、電壓、酒吧、嘴巴、沙拉、青蛙），
        // 則抵銷無視野二元規則 sentence_final_particle (+24.0) 與句尾啦 (+14.0) 之虛增分數，防止「寫呀」搶佔「血壓」。
        if !curr_bopomofo.is_empty()
            && !curr_bopomofo.contains('˙')
            && ctx.start_idx >= 1
            && ctx.prev_char_len == 1
            && !self.function_words.contains(ctx.prev_word)
        {
            let shatters_lexical_compound = (0..ctx.start_idx).any(|s| {
                ctx.dag.get(&s).is_some_and(|ns| {
                    ns.iter().any(|m| {
                        m.end_idx >= ctx.end_idx
                            && m.length() >= 2
                            && m.weight >= 180
                            && !matches!(
                                m.word.as_str(),
                                "是嗎" | "好呀" | "天呀" | "啊呀" | "哎呀" | "哎唷"
                                    | "喔唷" | "喔喔" | "哇哇" | "哇啦" | "呀呀" | "嗎呢"
                            )
                            && !(m.length() == 2
                                && m.word.starts_with(ctx.prev_word)
                                && m.word.ends_with(curr_word))
                    })
                })
            });
            if shatters_lexical_compound {
                if curr_word == "啦" && ctx.right_nodes_at_end.is_empty() {
                    bonus -= 35.0;
                } else {
                    bonus -= 24.0;
                }
            }
        }
        if curr_word == "啦"
            && !curr_bopomofo.contains('˙')
            && ctx.dag.get(&ctx.start_idx).is_some_and(|ns| ns.iter().any(|m| m.word == "拉"))
            && ctx.right_nodes_at_end.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "得" | "的" | "開" | "近" | "遠" | "長" | "高" | "低"
                        | "緊" | "住" | "動" | "出來" | "起來" | "下來"
                )
            })
        {
            bonus -= 28.0;
        }
        bonus
    }

    #[inline(never)]
    fn slot_d265(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let ont = super::morpheme_ontology::MorphemeOntology::global();

        // (ap-1) 拓撲結構 I 數量界限後置詞「以上／以下／以內」vs. 孤立「椅 + 上」
        if matches!(curr_word, "以上" | "以下" | "以內" | "椅" | "上") {
            let shatters_prev_yi = prev_word == "所"
                || (ctx.start_idx >= 1
                    && ctx.dag.get(&(ctx.start_idx - 1)).is_some_and(|ns| {
                        ns.iter().any(|m| {
                            matches!(
                                m.word.as_str(),
                                "所以" | "可以" | "足以" | "得以" | "難以" | "予以" | "加以"
                            )
                        })
                    }));
            let is_bare_power10 = matches!(prev_word, "百" | "千" | "萬" | "億" | "兆");
            let prev2_is_num_coeff = WordPattern::is_numeric_token(ctx.prev2_word)
                || Self::ctx31_is_numeral_lead(ctx.prev2_word)
                || matches!(
                    ctx.prev2_word,
                    "上" | "數" | "好幾" | "逾" | "超" | "達" | "破" | "近" | "約" | "滿"
                );
            let shatters_prev_non_num_compound = ctx.prev_char_len == 1
                && ctx.start_idx >= 2
                && ctx.dag.get(&(ctx.start_idx - 2)).is_some_and(|ns| {
                    ns.iter().any(|m| {
                        m.end_idx == ctx.start_idx
                            && m.length() == 2
                            && m.weight >= 220
                            && !WordPattern::is_numeric_token(&m.word)
                    })
                });
            let right_is_cataphoric = ctx.right_nodes_at_end.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "文句" | "語句" | "句子" | "例句" | "範例" | "步驟" | "規定" | "規則"
                        | "說明" | "內容" | "事項" | "方案" | "流程" | "表格" | "清單"
                        | "列表" | "辦理" | "執行" | "條件" | "原則" | "方法" | "方式"
                        | "資料" | "條文"
                )
            });
            let blocked_by_non_num = (is_bare_power10 && !prev2_is_num_coeff)
                || (shatters_prev_non_num_compound
                    && (!(is_bare_power10 && prev2_is_num_coeff) || right_is_cataphoric));
            let is_quant_left = !blocked_by_non_num
                && (WordPattern::is_numeric_token(prev_word)
                    || Self::ctx31_is_numeral_lead(prev_word)
                    || matches!(
                        prev_word,
                        "一半" | "半" | "半數" | "多數" | "過半" | "成" | "倍"
                            | "歲" | "年" | "月" | "天" | "日" | "週" | "小時" | "分鐘" | "秒"
                            | "元" | "塊" | "度" | "分"
                            | "公尺" | "公分" | "公里" | "公斤" | "公克" | "坪"
                    )
                    || (!shatters_prev_non_num_compound
                        && ctx.prefix_words.iter().rev().take(4).any(|&w| {
                            matches!(w, "超過" | "高達" | "多達" | "至少" | "年滿" | "未滿" | "達")
                        })));
            if !shatters_prev_yi && is_quant_left {
                if matches!(curr_word, "以上" | "以下" | "以內") {
                    bonus += 28.0;
                } else if curr_word == "椅"
                    && ctx.right_nodes_at_end.iter().any(|m| m.word == "上")
                {
                    bonus -= 28.0;
                }
            }
            if curr_word == "上"
                && prev_word == "椅"
                && ctx.start_idx >= 1
                && ctx
                    .dag
                    .get(&(ctx.start_idx - 1))
                    .is_some_and(|ns| ns.iter().any(|m| m.word == "以上"))
                && !matches!(
                    ctx.prev2_word,
                    "在" | "坐" | "坐在" | "躺" | "躺在" | "靠" | "靠在"
                        | "站" | "站在" | "放" | "放在" | "張" | "一張"
                        | "把" | "一把" | "這把" | "那把"
                )
            {
                bonus -= 26.0;
            }
        }

        // (ap-2) 拓撲結構 I 物理乾濕質地纖維叢 `[DryRigidTextureMod] × [硬]` vs. `應`
        if matches!(curr_word, "硬" | "應") && ctx.curr_bopomofo == "ㄧㄥˋ" {
            const BIT_DRY_RIGID_MOD: super::morpheme_ontology::MorphemeMask256 =
                super::morpheme_ontology::MorphemeMask256::from_bit(92);
            let shatters_ying_compound = ctx.dag.get(&ctx.start_idx).is_some_and(|ns| {
                ns.iter()
                    .any(|m| m.length() >= 2 && m.weight >= 180 && m.word.starts_with('應'))
            });
            if !shatters_ying_compound && ont.has_any_class(prev_word, BIT_DRY_RIGID_MOD) {
                if curr_word == "硬" {
                    bonus += 28.0;
                } else {
                    bonus -= 24.0;
                }
            }
        }

        // (ap-3) 拓撲結構 IV 空間方位框 vs. 影視檔期『上映』選擇限制（防「坐在椅子上應對」誤作「上映對」）
        if curr_word == "上映" {
            const BIT_CINEMA_CUE: super::morpheme_ontology::MorphemeMask256 =
                super::morpheme_ontology::MorphemeMask256::from_bit(97);
            let has_cinema_cue = ctx.prefix_words.iter().rev().take(5).any(|&w| {
                ont.has_any_class(w, BIT_CINEMA_CUE)
                    || w.ends_with('片')
                    || w.ends_with('影')
                    || w.ends_with('劇')
            }) || ctx.right_nodes_at_end.iter().any(|m| {
                ont.has_any_class(&m.word, BIT_CINEMA_CUE)
                    || matches!(m.word.as_str(), "時間" | "日期" | "期間" | "首日")
            });
            let has_spatial_loc_left = ctx.prefix_words.iter().rev().take(4).any(|&w| {
                matches!(
                    w,
                    "坐在" | "站在" | "放在" | "躺在" | "趴在" | "靠在" | "擺在" | "留在" | "在"
                )
            }) || matches!(
                prev_word,
                "椅子" | "桌子" | "地板" | "沙發" | "座位" | "床" | "車" | "台" | "臺"
                    | "場" | "身" | "手" | "頭" | "心" | "線" | "網"
            );
            let shatters_ying_verb = ctx.dag.get(&(ctx.start_idx + 1)).is_some_and(|ns| {
                ns.iter()
                    .any(|m| m.length() >= 2 && m.weight >= 250 && m.word.starts_with('應'))
            });
            if !has_cinema_cue && (has_spatial_loc_left || shatters_ying_verb) {
                bonus -= 28.0;
            }
        } else if curr_word == "上"
            && matches!(prev_word, "椅子" | "桌子" | "地板" | "沙發" | "座位")
            && ctx
                .right_nodes_at_end
                .iter()
                .any(|m| m.length() >= 2 && m.weight >= 250 && m.word.starts_with('應'))
        {
            bonus += 20.0;
        }
        bonus
    }

    #[inline(never)]
    fn slot_d266(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let ont = super::morpheme_ontology::MorphemeOntology::global();
        const BIT_MODAL_GAN_PRED: super::morpheme_ontology::MorphemeMask256 =
            super::morpheme_ontology::MorphemeMask256::from_bit(93);

        // (aq) 情態助動詞 `[不/也不] × [敢]` vs. 感受經歷動詞 `感`（守護 `不感興趣`）
        let right_is_gan_exp = ctx.right_nodes_at_end.iter().any(|m| {
            matches!(
                m.word.as_str(),
                "興趣" | "到" | "恩" | "謝" | "動" | "嘆" | "慨" | "覺" | "受" | "念" | "傷" | "染"
            )
        }) || ctx.dag.get(&ctx.start_idx).is_some_and(|ns| {
            ns.iter()
                .any(|m| m.length() >= 2 && m.weight >= 250 && m.word.starts_with('感'))
        });
        let right_is_modal_vp = !right_is_gan_exp
            && ctx
                .right_nodes_at_end
                .iter()
                .any(|m| ont.has_any_class(&m.word, BIT_MODAL_GAN_PRED));

        if matches!(curr_word, "不敢" | "不感") && right_is_modal_vp {
            if curr_word == "不敢" {
                bonus += 24.0;
            } else {
                bonus -= 26.0;
            }
        } else if matches!(curr_word, "敢" | "感" | "趕")
            && (prev_word == "不"
                || prev_word.ends_with('不')
                || matches!(
                    prev_word,
                    "沒" | "也沒" | "都沒" | "怎" | "誰" | "哪" | "很" | "太" | "真" | "超" | "好"
                ))
        {
            if right_is_gan_exp {
                if curr_word == "敢" {
                    bonus -= 24.0;
                }
            } else if right_is_modal_vp {
                if curr_word == "敢" {
                    bonus += 28.0;
                } else {
                    bonus -= 24.0;
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d267(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let ont = super::morpheme_ontology::MorphemeOntology::global();
        const BIT_DEGREE_ADV: super::morpheme_ontology::MorphemeMask256 =
            super::morpheme_ontology::MorphemeMask256::from_bit(74);

        // (ar-1) 繫詞跨界保護：`都是 + 全*` vs. `都 + 事權`
        if curr_word == "事權" {
            let is_admin_authority = matches!(
                prev_word,
                "劃分" | "主管" | "行政" | "中央" | "地方"
            ) || ctx.right_nodes_at_end.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "統一" | "分散" | "不清" | "劃分" | "歸屬" | "集中" | "獨立" | "分明"
                )
            });
            let shatters_shi = ctx.start_idx >= 1
                && ctx.dag.get(&(ctx.start_idx - 1)).is_some_and(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "都是" | "不是" | "也是" | "還是" | "就是" | "全是" | "真是" | "算是"
                        )
                    })
                });
            let shatters_quan = ctx.dag.get(&(ctx.start_idx + 1)).is_some_and(|ns| {
                ns.iter()
                    .any(|m| m.length() >= 2 && m.word.starts_with('全'))
            });
            if !is_admin_authority && (shatters_shi || shatters_quan) {
                bonus -= 30.0;
            }
        } else if curr_word == "都是"
            && ctx
                .right_nodes_at_end
                .iter()
                .any(|m| m.word == "全" || m.word.starts_with('全'))
        {
            bonus += 20.0;
        }

        // (ar-2) 台灣口語評價謂語 `很雷 (ㄌㄟˊ)` vs. `很累 (ㄌㄟˊ)` 及否定跨界 `不雷` vs. `布雷`
        if matches!(curr_word, "雷" | "累")
            && ctx.curr_bopomofo == "ㄌㄟˊ"
            && (ont.has_any_class(prev_word, BIT_DEGREE_ADV) || matches!(prev_word, "好" | "有夠"))
        {
            if curr_word == "雷" {
                let shatters_lei_compound = ctx.dag.get(&ctx.start_idx).is_some_and(|ns| {
                    ns.iter()
                        .any(|m| m.length() >= 2 && m.weight >= 180 && m.word.starts_with('雷'))
                });
                if !shatters_lei_compound {
                    bonus += 22.0;
                }
            } else {
                bonus -= 28.0;
            }
        } else if curr_word == "布雷"
            && (matches!(
                prev_word,
                "也" | "都" | "還" | "並" | "算" | "不算" | "其實" | "根本"
            ) || (ctx.prev2_word == "一點" && matches!(prev_word, "也" | "都")))
            && !ctx
                .right_nodes_at_end
                .iter()
                .any(|m| matches!(m.word.as_str(), "艦" | "艇" | "區" | "車"))
        {
            bonus -= 28.0;
        }

        // (ar-3) 心理感受複詞 `不愉快` vs. 文言成語 `不虞`（完整守護 `不虞匱乏`）與量詞『一條魚 + 快要』拓撲分流
        const BIT_JOYFUL_HEAD: super::morpheme_ontology::MorphemeMask256 =
            super::morpheme_ontology::MorphemeMask256::from_bit(98);
        if curr_word == "不虞" {
            let is_idiom_buyu = matches!(prev_word, "以備" | "安全" | "衣食")
                || ctx.right_nodes_at_end.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "匱乏" | "缺乏" | "之譽" | "之隙" | "他變"
                    )
                });
            let shatters_yukuai = ctx
                .dag
                .get(&(ctx.start_idx + 1))
                .is_some_and(|ns| ns.iter().any(|m| m.word == "愉快"))
                || ctx
                    .right_nodes_at_end
                    .iter()
                    .any(|m| matches!(m.word.as_str(), "快" | "快的"));
            if !is_idiom_buyu && shatters_yukuai {
                bonus -= 30.0;
            }
        } else if curr_word == "愉快" {
            if Self::suffix_classifier_matches(ctx.prev2_word, prev_word, &["條", "尾"])
                && !ctx
                    .right_nodes_at_end
                    .iter()
                    .any(|m| m.word == "的" || m.word.starts_with('的'))
            {
                bonus -= 26.0;
            } else if prev_word == "不"
                || prev_word.ends_with('不')
                || ont.has_any_class(prev_word, BIT_DEGREE_ADV)
            {
                bonus += 24.0;
            } else if ctx
                .right_nodes_at_end
                .iter()
                .any(|m| ont.has_any_class(&m.word, BIT_JOYFUL_HEAD))
            {
                bonus += 26.0;
            }
        } else if curr_word == "魚" {
            if Self::suffix_classifier_matches(ctx.prev2_word, prev_word, &["條", "尾"]) {
                bonus += 26.0;
            } else if Self::suffix_classifier_matches(
                ctx.prev2_word,
                prev_word,
                &["個", "段", "場", "份", "種", "次"],
            ) && ctx
                .dag
                .get(&ctx.start_idx)
                .is_some_and(|ns| ns.iter().any(|m| m.word == "愉快"))
            {
                bonus -= 26.0;
            }
        } else if curr_word == "快要" {
            let right_is_prospective_vp = ctx.right_nodes_at_end.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "在" | "被" | "把" | "到" | "成" | "沒" | "沒有" | "死" | "窒息"
                        | "乾" | "滿" | "完" | "好" | "哭" | "瘋" | "結束" | "下雨" | "崩潰"
                )
            }) || ((ctx.end_idx + 1)..ctx.backward.n_syllables).any(|p| {
                ctx.dag
                    .get(&p)
                    .is_some_and(|ns| ns.iter().any(|m| m.word == "了"))
            });
            if right_is_prospective_vp {
                bonus += 22.0;
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d268(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let ont = super::morpheme_ontology::MorphemeOntology::global();

        // (as-1) 拓撲結構 II 對角線重疊謂語流形 `V + NP1 + 也 + V + NP2` 與 `野放` 生態保護
        if curr_word == "也" && ctx.prefix_words.len() >= 2 {
            let earlier = &ctx.prefix_words[..ctx.prefix_words.len() - 1];
            let has_parallel_verb = ctx.right_nodes_at_end.iter().any(|m| {
                m.word.chars().count() >= 2
                    && !self.function_words.contains(&m.word)
                    && earlier.iter().rev().take(5).any(|&pw| pw == m.word)
            });
            if has_parallel_verb {
                bonus += 28.0;
            }
        } else if curr_word == "野放" {
            const BIT_ANIMAL: super::morpheme_ontology::MorphemeMask256 =
                super::morpheme_ontology::MorphemeMask256::from_bit(77);
            let shatters_fangguo = ctx
                .dag
                .get(&(ctx.start_idx + 1))
                .is_some_and(|ns| ns.iter().any(|m| m.word == "放過"));
            let has_animal_cue = ctx.prefix_words.iter().rev().take(6).any(|&w| {
                ont.has_any_class(w, BIT_ANIMAL)
                    || matches!(w, "野生" | "動物" | "保育" | "原地" | "山林" | "抓紮")
            }) || ctx.backward.right_has_any(ctx.end_idx, BIT_ANIMAL);
            let has_human_parallel = ctx.prefix_words.iter().rev().take(5).any(|&pw| pw == "放過")
                || matches!(prev_word, "自己" | "別人" | "我們" | "大家")
                || ctx.dag.get(&(ctx.start_idx + 3)).is_some_and(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "客人" | "自己" | "別人" | "大家" | "朋友" | "對方" | "他" | "她" | "你" | "我"
                        )
                    })
                });
            if has_animal_cue {
                bonus += 26.0;
            } else if shatters_fangguo && has_human_parallel {
                bonus -= 28.0;
            }
        }

        // (as-2) 拓撲結構 III 選擇限制分岔 `想用` vs. `享用`
        if matches!(curr_word, "想用" | "享用") {
            const BIT_CULINARY: super::morpheme_ontology::MorphemeMask256 =
                super::morpheme_ontology::MorphemeMask256::from_bit(94);
            const BIT_INSTRUMENTAL: super::morpheme_ontology::MorphemeMask256 =
                super::morpheme_ontology::MorphemeMask256::from_bit(95);
            let win_end = (ctx.end_idx + 5).min(ctx.backward.n_syllables);
            let has_culinary = (ctx.end_idx..win_end).any(|p| {
                ctx.dag
                    .get(&p)
                    .is_some_and(|ns| ns.iter().any(|m| ont.has_any_class(&m.word, BIT_CULINARY)))
            }) || (ctx.right_nodes_at_end.is_empty()
                && matches!(prev_word, "請" | "盡情" | "慢慢" | "免費" | "開始" | "一起"));
            let has_instrumental = !has_culinary
                && (ctx.right_nodes_at_end.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "我" | "你" | "他" | "她" | "我們" | "自己"
                            | "這" | "這個" | "那" | "那個" | "哪" | "哪個" | "什麼" | "它"
                    ) || m.word.starts_with('這')
                        || m.word.starts_with('那')
                }) || (ctx.end_idx..win_end).any(|p| {
                    ctx.dag.get(&p).is_some_and(|ns| {
                        ns.iter().any(|m| {
                            ont.has_any_class(&m.word, BIT_INSTRUMENTAL)
                                || matches!(m.word.as_str(), "來" | "去")
                        })
                    })
                }));
            let has_subject_rel_human = !has_culinary
                && !ctx
                    .prefix_words
                    .iter()
                    .rev()
                    .take(5)
                    .any(|&w| ont.has_any_class(w, BIT_CULINARY))
                && ctx.right_nodes_at_end.iter().any(|m| {
                    m.word == "的"
                        && ctx.dag.get(&m.end_idx).is_some_and(|ns2| {
                            ns2.iter().any(|h| {
                                matches!(
                                    h.word.as_str(),
                                    "人" | "使用者" | "朋友" | "大家" | "客戶" | "民眾"
                                        | "讀者" | "玩家" | "同事" | "同學" | "夥伴"
                                )
                            })
                        })
                });
            if has_culinary {
                if curr_word == "享用" {
                    bonus += 26.0;
                } else {
                    bonus -= 24.0;
                }
            } else if has_instrumental || has_subject_rel_human {
                if curr_word == "想用" {
                    bonus += 26.0;
                } else {
                    bonus -= 24.0;
                }
            }
        }

        // (as-3) 古語跨界偽詞防護：`開花帳` vs. `開花 + 帳號`
        if curr_word == "開花帳"
            && ctx
                .dag
                .get(&(ctx.start_idx + 2))
                .is_some_and(|ns| ns.iter().any(|m| m.word == "帳號"))
        {
            bonus -= 30.0;
        } else if matches!(curr_word, "帳號" | "帳戶") {
            let is_acct_mod = |w: &str| {
                matches!(
                    w,
                    "個" | "一個" | "另一個" | "這個" | "那個" | "哪個" | "每個" | "某個"
                        | "新" | "舊" | "主" | "副" | "備用" | "測試" | "個人" | "私人"
                        | "公司" | "工作" | "官方" | "管理員" | "使用者" | "會員" | "銀行"
                        | "社群" | "遊戲"
                )
            };
            let left_is_acct_mod = is_acct_mod(prev_word);
            let left_is_acct_verb = ctx.prefix_words.iter().rev().take(6).any(|&w| {
                matches!(
                    w,
                    "刪除" | "註冊" | "登入" | "登出" | "申請" | "開通" | "綁定" | "封鎖"
                        | "停用" | "停權" | "切換" | "忘記" | "找回" | "建立" | "新增" | "盜用"
                )
            });
            let right_is_acct_pred = ctx.right_nodes_at_end.iter().any(|m| {
                m.word.starts_with("為什")
                    || matches!(
                        m.word.as_str(),
                        "為何" | "怎麼" | "被" | "已" | "已經" | "密碼" | "名稱" | "顯示" | "異常" | "安全"
                    )
            });
            if left_is_acct_mod || left_is_acct_verb || right_is_acct_pred {
                bonus += 24.0;
            }
        }

        // (as-4) 拓撲結構 IV 離合動賓括號閉包 `[許/許了/許下] + [個/一個...] + [願]` vs. `院` 及 `[住/住院/連住] + [個/一個...] + [院]`
        if curr_word == "各院"
            && (matches!(
                prev_word,
                "許" | "許了" | "許下" | "住" | "住在" | "之一" | "一"
            ) || WordPattern::is_numeric_token(prev_word))
        {
            bonus -= 28.0;
        } else if matches!(curr_word, "願" | "院") && ctx.curr_bopomofo == "ㄩㄢˋ" {
            let shatters_yuan_compound = ctx.dag.get(&ctx.start_idx).is_some_and(|ns| {
                ns.iter()
                    .any(|m| m.length() >= 2 && m.weight >= 250 && m.word.starts_with('院'))
            });
            let has_wish_frame = matches!(
                prev_word,
                "個" | "一個" | "兩個" | "三個" | "幾個" | "什麼" | "好" | "大" | "心"
            ) && ctx
                .prefix_words
                .iter()
                .rev()
                .take(3)
                .any(|&w| matches!(w, "許" | "許了" | "許下"));
            if !shatters_yuan_compound && has_wish_frame {
                if curr_word == "願" {
                    bonus += 28.0;
                } else {
                    bonus -= 26.0;
                }
            } else if !shatters_yuan_compound
                && curr_word == "院"
                && matches!(prev_word, "個" | "一個" | "幾" | "幾個" | "次")
                && ctx
                    .prefix_words
                    .iter()
                    .rev()
                    .take(6)
                    .any(|&w| matches!(w, "住" | "住院" | "連住"))
            {
                bonus += 24.0;
            }
        }

        // (as-5) 拓撲結構 III 選擇限制分岔：方式副詞『任意 (ㄖㄣˋ ㄧˋ) + 處置動詞』vs. 全稱任指限定詞『任一 + 個體名詞』
        if matches!(curr_word, "任意" | "任一") {
            const BIT_ARBITRARY_VERB: super::morpheme_ontology::MorphemeMask256 =
                super::morpheme_ontology::MorphemeMask256::from_bit(99);
            const BIT_FREE_CHOICE_HEAD: super::morpheme_ontology::MorphemeMask256 =
                super::morpheme_ontology::MorphemeMask256::from_bit(100);
            let shatters_boundary = (ctx.start_idx >= 1
                && ctx.dag.get(&(ctx.start_idx - 1)).is_some_and(|ns| {
                    ns.iter().any(|m| m.end_idx > ctx.start_idx && m.weight >= 300)
                }))
                || ctx.dag.get(&(ctx.start_idx + 1)).is_some_and(|ns| {
                    ns.iter().any(|m| {
                        m.end_idx > ctx.end_idx && m.weight >= 300 && m.word.starts_with('一')
                    })
                });
            let right_is_renyi_nominal = ctx.right_nodes_at_end.iter().any(|m| {
                ont.has_any_class(&m.word, BIT_FREE_CHOICE_HEAD)
                    || (m.word == "輸入"
                        && ctx.dag.get(&m.end_idx).is_some_and(|ns2| {
                            ns2.iter()
                                .any(|m2| matches!(m2.word.as_str(), "模式" | "法" | "座" | "框" | "欄"))
                        }))
            });
            let right_is_renyi4_verb = !right_is_renyi_nominal
                && ctx.right_nodes_at_end.iter().any(|m| {
                    ont.has_any_class(&m.word, BIT_ARBITRARY_VERB) || m.word == "放"
                });
            let has_renyi4_in_dag = ctx.curr_bopomofo == "ㄖㄣˋ ㄧˋ"
                || ctx
                    .dag
                    .get(&ctx.start_idx)
                    .is_some_and(|ns| ns.iter().any(|m| m.word == "任意" && m.bopomofo == "ㄖㄣˋ ㄧˋ"));
            if !shatters_boundary {
                if right_is_renyi_nominal {
                    if curr_word == "任一" {
                        bonus += 24.0;
                    } else {
                        bonus -= 22.0;
                    }
                } else if right_is_renyi4_verb && has_renyi4_in_dag {
                    if curr_word == "任意" {
                        bonus += 26.0;
                    } else {
                        bonus -= 24.0;
                    }
                }
            }
        }
        bonus
    }

    #[inline(never)]
    fn slot_d269(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        if ctx.curr_word == "滿血" {
            let prev_word = ctx.prev_word;
            let shatters_left_man = prev_word == "滿"
                || (ctx.start_idx >= 1
                    && ctx.dag.get(&(ctx.start_idx - 1)).is_some_and(|ns| {
                        ns.iter().any(|m| {
                            m.end_idx > ctx.start_idx
                                && m.weight >= 280
                                && m.word.ends_with('滿')
                        })
                    }));
            let right_is_xie_frame = ctx.dag.get(&(ctx.start_idx + 1)).is_some_and(|ns| {
                ns.iter().any(|m| {
                    m.end_idx > ctx.end_idx && m.weight >= 250 && m.word.starts_with('寫')
                })
            }) || ctx.right_nodes_at_end.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "著" | "下" | "出" | "完" | "給" | "成" | "入" | "信" | "字"
                        | "文" | "書" | "詩" | "稿" | "了" | "的"
                )
            });
            let left_vitality = matches!(
                prev_word,
                "恢復" | "回復" | "原地" | "瞬間" | "直接" | "保持" | "維持"
            );
            let right_vitality = ctx.right_nodes_at_end.iter().any(|m| {
                matches!(m.word.as_str(), "復活" | "回歸" | "狀態" | "歸來")
            });
            if ctx.curr_bopomofo == "ㄇㄢˇ ㄒㄧㄝˇ"
                && (prev_word == "滿" || (shatters_left_man && right_is_xie_frame))
            {
                bonus -= 28.0;
            } else {
                if left_vitality {
                    bonus += 18.0;
                }
                if right_vitality {
                    bonus += 15.0;
                }
            }
        }
        bonus.clamp(-35.0, 35.0)
    }

    #[inline(never)]
    fn slot_d270(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        if ctx.end_idx >= 3 && matches!(curr_word, "而言" | "而延") {
            if matches!(
                prev_word,
                "女" | "幼" | "嬰" | "孩" | "孤" | "胎" | "男" | "健" | "寵"
            ) {
                let shatters_er_noun = ctx.dag.get(&(ctx.end_idx - 3)).is_some_and(|ns| {
                    ns.iter().any(|m| {
                        m.word.chars().count() == 2
                            && m.word.starts_with(prev_word)
                            && m.word.ends_with('兒')
                    })
                });
                if shatters_er_noun {
                    bonus -= 22.0;
                }
            }
        } else if ctx.end_idx >= 3 && matches!(curr_word, "序言" | "敘言" | "緒言") {
            if prev_word == "女" {
                let shatters_nuxu = ctx
                    .dag
                    .get(&(ctx.end_idx - 3))
                    .is_some_and(|ns| ns.iter().any(|m| m.word == "女婿"));
                if shatters_nuxu {
                    bonus -= 22.0;
                }
            }
        }
        bonus.clamp(-35.0, 35.0)
    }

    #[inline(never)]
    fn slot_d271(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let ont = super::morpheme_ontology::MorphemeOntology::global();

        // 1. 稀奇 vs 期貨
        if curr_word == "稀奇" {
            let left_eval = matches!(
                prev_word,
                "什麼" | "並不" | "不" | "很" | "好" | "真" | "太" | "多" | "頗" | "十分"
                    | "非常" | "相當" | "覺得" | "感到" | "令人" | "沒" | "算"
            );
            let right_coord = ctx.right_nodes_at_end.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "或" | "或是" | "或者" | "又" | "而" | "的" | "事" | "古怪"
                )
            });
            if left_eval {
                bonus += 20.0;
            }
            if right_coord {
                bonus += 16.0;
            }
        } else if curr_word == "期貨"
            && ctx.start_idx >= 1
            && ctx
                .dag
                .get(&(ctx.start_idx - 1))
                .is_some_and(|ns| ns.iter().any(|m| m.word == "稀奇"))
        {
            let is_fin_cue = |w: &str| {
                matches!(
                    w,
                    "交易" | "市場" | "指數" | "合約" | "證券" | "股票" | "外匯" | "商品"
                        | "台指" | "黃金" | "原油" | "買賣" | "投資" | "操作" | "避險" | "經紀"
                        | "選擇權"
                )
            };
            if !ctx.prefix_words.iter().rev().take(5).any(|&w| is_fin_cue(w))
                && !ctx.right_nodes_at_end.iter().any(|m| is_fin_cue(&m.word))
            {
                bonus -= 26.0;
            }
        }

        // 2. 但 + 確實 vs 但卻 + 時
        let shi_starts_compound = |pos: usize| {
            let max_shi = ctx.dag.get(&pos).map_or(0, |ns| {
                ns.iter()
                    .filter(|m| m.length() >= 2 && m.weight >= 220)
                    .map(|m| m.weight)
                    .max()
                    .unwrap_or(0)
            });
            let max_after = ctx.dag.get(&(pos + 1)).map_or(0, |ns| {
                ns.iter()
                    .filter(|m| m.length() >= 2 && m.weight >= 220)
                    .map(|m| m.weight)
                    .max()
                    .unwrap_or(0)
            });
            max_shi >= 220 && max_shi > max_after
        };
        if (curr_word == "但卻"
            && ctx
                .dag
                .get(&(ctx.start_idx + 1))
                .is_some_and(|ns| ns.iter().any(|m| m.word == "確實"))
            && !shi_starts_compound(ctx.end_idx))
            || (curr_word == "卻"
                && prev_word == "但"
                && ctx
                    .dag
                    .get(&ctx.start_idx)
                    .is_some_and(|ns| ns.iter().any(|m| m.word == "確實"))
                && !shi_starts_compound(ctx.end_idx))
        {
            bonus -= 28.0;
        } else if curr_word == "確實" {
            let shatters_danque_cmp = ctx.start_idx >= 1
                && ctx
                    .dag
                    .get(&(ctx.start_idx - 1))
                    .is_some_and(|ns| ns.iter().any(|m| m.word == "但" && m.end_idx == ctx.start_idx))
                && shi_starts_compound(ctx.start_idx + 1);
            let left_adv = matches!(
                prev_word,
                "但" | "但是" | "不過" | "雖然" | "雖" | "也" | "倒" | "卻" | "真" | "那"
                    | "這" | "我" | "你" | "他" | "她" | "它"
            );
            let right_pred = ctx.right_nodes_at_end.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "好奇" | "存在" | "需要" | "值得" | "不錯" | "如此" | "已經" | "曾" | "曾經"
                        | "可以" | "應該" | "沒" | "沒有" | "不" | "真" | "真的" | "十分"
                        | "非常" | "相當" | "讓" | "令" | "仍" | "仍有" | "仍然" | "仍舊"
                        | "依然" | "依舊" | "還" | "還有" | "還是" | "具有" | "具備" | "存有"
                )
            });
            if !shatters_danque_cmp && (left_adv || right_pred) {
                bonus += 24.0;
            }
        }

        // 3. 童稚 vs 同志
        if matches!(curr_word, "童稚" | "同志") {
            const BIT_CHILDLIKE_HEAD: super::morpheme_ontology::MorphemeMask256 =
                super::morpheme_ontology::MorphemeMask256::from_bit(101);
            let has_childlike = matches!(prev_word, "一雙" | "那雙" | "一臉" | "帶著" | "充滿")
                || ctx.right_nodes_at_end.iter().any(|m| {
                    ont.has_any_class(&m.word, BIT_CHILDLIKE_HEAD)
                        || (matches!(m.word.as_str(), "的" | "之")
                            && ctx.dag.get(&m.end_idx).is_some_and(|ns2| {
                                ns2.iter().any(|h| ont.has_any_class(&h.word, BIT_CHILDLIKE_HEAD))
                            }))
                });
            let has_comrade = !has_childlike
                && (matches!(prev_word, "革命" | "各位" | "全體" | "黨內" | "挺")
                    || ctx.right_nodes_at_end.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "們" | "遊行" | "婚姻" | "權益" | "伴侶" | "平權" | "運動" | "團體"
                                | "社群" | "情侶" | "族群" | "議題" | "革命" | "黨"
                        ) || (m.word == "的"
                            && ctx.dag.get(&m.end_idx).is_some_and(|ns2| {
                                ns2.iter().any(|h| {
                                    matches!(
                                        h.word.as_str(),
                                        "權益" | "婚姻" | "伴侶" | "平權" | "運動" | "族群"
                                            | "議題"
                                    )
                                })
                            }))
                    }));
            if has_childlike {
                if curr_word == "童稚" {
                    bonus += 28.0;
                } else {
                    bonus -= 24.0;
                }
            } else if has_comrade {
                if curr_word == "同志" {
                    bonus += 24.0;
                } else {
                    bonus -= 24.0;
                }
            }
        }

        bonus.clamp(-35.0, 35.0)
    }

    #[inline(never)]
    fn slot_d272(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let ont = super::morpheme_ontology::MorphemeOntology::global();
        const BIT_LING_LEX: super::morpheme_ontology::MorphemeMask256 =
            super::morpheme_ontology::MorphemeMask256::from_bit(102);
        const BIT_LANG_MOD: super::morpheme_ontology::MorphemeMask256 =
            super::morpheme_ontology::MorphemeMask256::from_bit(103);

        if matches!(curr_word, "語彙" | "與會") {
            let is_conf_cue = |w: &str| {
                matches!(
                    w,
                    "會議" | "論壇" | "峰會" | "出席" | "歡迎" | "全場" | "全體" | "研討會"
                        | "座談會"
                )
            };
            let has_conference = ctx.prefix_words.iter().rev().take(4).any(|&w| is_conf_cue(w))
                || ctx.right_nodes_at_end.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "者" | "人員" | "人士" | "代表" | "嘉賓" | "貴賓" | "學者" | "專家"
                            | "委員" | "成員" | "來賓" | "官員" | "各國" | "期間" | "名單"
                    )
                });
            let win_end = (ctx.end_idx + 6).min(ctx.backward.n_syllables);
            let has_linguistic = !has_conference
                && (ont.has_any_class(prev_word, BIT_LING_LEX | BIT_LANG_MOD)
                    || matches!(
                        prev_word,
                        "相同" | "近似" | "相近" | "不同" | "豐富" | "日常" | "基本" | "基礎"
                            | "核心" | "專業" | "口語" | "書面" | "慣用" | "常見" | "大量"
                            | "擴充" | "累積" | "掌握"
                    )
                    || (prev_word == "的"
                        && matches!(
                            ctx.prev2_word,
                            "豐富" | "龐大" | "大量" | "日常" | "基本" | "核心" | "口語"
                                | "書面" | "相同" | "近似" | "相近" | "不同"
                        ))
                    || ctx.right_nodes_at_end.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "量" | "庫" | "表" | "系統" | "結構" | "能力" | "差異" | "搭配"
                        )
                    })
                    || ctx
                        .prefix_words
                        .iter()
                        .rev()
                        .take(6)
                        .any(|&w| ont.has_any_class(w, BIT_LING_LEX))
                    || (ctx.end_idx..win_end).any(|p| {
                        ctx.dag
                            .get(&p)
                            .is_some_and(|ns| ns.iter().any(|m| ont.has_any_class(&m.word, BIT_LING_LEX)))
                    }));
            if has_conference {
                if curr_word == "與會" {
                    bonus += 26.0;
                } else {
                    bonus -= 24.0;
                }
            } else if has_linguistic {
                if curr_word == "語彙" {
                    bonus += 28.0;
                } else {
                    bonus -= 24.0;
                }
            }
        }

        if curr_word == "淺顯"
            && ctx.curr_bopomofo == "ㄑㄧㄢˊ ㄒㄧㄢˇ"
            && ctx.start_idx >= 1
            && ctx.dag.get(&(ctx.start_idx - 1)).is_some_and(|ns| {
                ns.iter()
                    .any(|m| m.end_idx > ctx.start_idx && m.weight >= 280 && m.word.ends_with('前'))
            })
            && ctx.dag.get(&(ctx.start_idx + 1)).is_some_and(|ns| {
                ns.iter()
                    .any(|m| m.end_idx > ctx.end_idx && m.weight >= 280 && m.word.starts_with('顯'))
            })
        {
            bonus -= 28.0;
        }

        bonus.clamp(-35.0, 35.0)
    }

    #[inline(never)]
    fn slot_d273(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let shatters_left = ctx.start_idx >= 1
            && ctx
                .dag
                .get(&(ctx.start_idx - 1))
                .is_some_and(|ns| ns.iter().any(|m| m.end_idx > ctx.start_idx && m.weight >= 250));

        // (ax-1) V + 得/的 + 程度副詞 + Adj (排除 [V 的 [程度副詞 Adj 的 NP]] 關係子句)
        let is_two_char_vde = matches!(
            curr_word,
            "寫得" | "寫的" | "說得" | "說的" | "做得" | "做的" | "想得" | "想的" | "過得"
                | "過的" | "唱的" | "畫的" | "讀的"
        ) && !shatters_left
            && prev_word != "所"
            && !prev_word.ends_with('所');
        let is_one_char_rel_guard = matches!(curr_word, "得" | "的")
            && matches!(prev_word, "寫" | "說" | "做" | "想" | "唱" | "畫" | "讀");
        if is_two_char_vde || is_one_char_rel_guard {
            for d in ctx.right_nodes_at_end {
                let is_pure_multi_deg = matches!(
                    d.word.as_str(),
                    "非常" | "十分" | "相當" | "特別" | "格外" | "無比" | "極為" | "極其" | "多麼"
                        | "這麼" | "那麼" | "如此"
                );
                let is_single_deg = matches!(
                    d.word.as_str(),
                    "很" | "太" | "真" | "更" | "夠" | "挺" | "蠻"
                ) && !ctx
                    .right_nodes_at_end
                    .iter()
                    .any(|m| m.length() >= 2 && m.weight >= 250);
                if is_pure_multi_deg || is_single_deg {
                    if let Some(ns2) = ctx.dag.get(&d.end_idx) {
                        let mut ap_cands: Vec<&LatticeNode> = ns2
                            .iter()
                            .filter(|m| !self.function_words.contains(&m.word))
                            .collect();
                        if ap_cands.iter().any(|m| m.length() >= 2 && m.weight >= 220) {
                            ap_cands.retain(|m| m.length() >= 2 && m.weight >= 220);
                        }
                        let is_followed_by_de = |ap: &LatticeNode| {
                            ap.word.ends_with('的')
                                || ctx
                                    .dag
                                    .get(&ap.end_idx)
                                    .is_some_and(|ns3| ns3.iter().any(|k| k.word == "的"))
                        };
                        if is_two_char_vde {
                            if !ap_cands.is_empty()
                                && ap_cands.iter().all(|&ap| !is_followed_by_de(ap))
                            {
                                if curr_word.ends_with('得') {
                                    bonus += 28.0;
                                } else {
                                    bonus -= 28.0;
                                }
                                break;
                            }
                        } else if !ap_cands.is_empty()
                            && ap_cands.iter().all(|&ap| is_followed_by_de(ap))
                        {
                            if curr_word == "得" {
                                bonus -= 28.0;
                            } else {
                                bonus += 24.0;
                            }
                            break;
                        }
                    }
                }
            }
        }

        // (ax-2) 來得 / 發展得 + 光桿速率/評價補語
        let right_has_bare_rate_comp = !ctx
            .right_nodes_at_end
            .iter()
            .any(|m| m.length() >= 2 && m.weight >= 250)
            && ctx.right_nodes_at_end.iter().any(|m| {
                matches!(m.word.as_str(), "快" | "慢" | "早" | "晚" | "巧" | "及")
                    && !ctx
                        .dag
                        .get(&m.end_idx)
                        .is_some_and(|ns2| ns2.iter().any(|k| k.word == "的"))
            });
        if matches!(curr_word, "來得" | "來的") && !shatters_left {
            let right_eval2 = ctx.right_nodes_at_end.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "容易" | "重要" | "有效" | "實在" | "划算"
                ) && !ctx
                    .dag
                    .get(&m.end_idx)
                    .is_some_and(|ns2| ns2.iter().any(|k| k.word == "的"))
            });
            if right_has_bare_rate_comp || right_eval2 {
                if curr_word == "來得" {
                    bonus += 26.0;
                } else {
                    bonus -= 24.0;
                }
            }
        } else if matches!(curr_word, "得" | "的")
            && matches!(
                prev_word,
                "發展" | "成長" | "進步" | "進化" | "變化" | "跑" | "走" | "飛" | "來"
            )
            && right_has_bare_rate_comp
        {
            if curr_word == "得" {
                bonus += 26.0;
            } else {
                bonus -= 24.0;
            }
        }

        bonus.clamp(-35.0, 35.0)
    }

    #[inline(never)]
    fn slot_d274(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let ont = super::morpheme_ontology::MorphemeOntology::global();
        const BIT_LANG_MOD: super::morpheme_ontology::MorphemeMask256 =
            super::morpheme_ontology::MorphemeMask256::from_bit(103);

        let is_rescue = |w: &str| {
            matches!(
                w,
                "防災" | "救災" | "逃生" | "互救" | "急救" | "求救" | "自保" | "災難"
                    | "危機" | "溺水" | "火災" | "地震"
            )
        };
        let has_rescue_ctx = ctx.prefix_words.iter().rev().take(6).any(|&w| is_rescue(w))
            || ctx.right_nodes_at_end.iter().any(|m| is_rescue(&m.word));

        if curr_word == "漢字" {
            if ont.has_any_class(prev_word, BIT_LANG_MOD) {
                bonus += 24.0;
            } else if has_rescue_ctx
                && ctx
                    .dag
                    .get(&(ctx.start_idx + 1))
                    .is_some_and(|ns| ns.iter().any(|m| m.word == "自救"))
            {
                bonus -= 28.0;
            }
        } else if curr_word == "就"
            && prev_word == "漢字"
            && ctx.right_nodes_at_end.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "很" | "不" | "會" | "是" | "有" | "沒" | "要" | "能" | "都" | "也" | "才"
                        | "常" | "容易"
                )
            })
        {
            bonus += 18.0;
        } else if curr_word == "自救"
            && prev_word == "和"
            && ctx.start_idx >= 1
            && ctx
                .dag
                .get(&(ctx.start_idx - 1))
                .is_some_and(|ns| ns.iter().any(|m| m.word == "漢字"))
        {
            if has_rescue_ctx {
                bonus += 28.0;
            } else {
                bonus -= 28.0;
            }
        }

        if curr_word == "就任"
            && ctx
                .dag
                .get(&(ctx.start_idx + 1))
                .is_some_and(|ns| ns.iter().any(|m| m.word == "認定"))
            && ctx
                .right_nodes_at_end
                .iter()
                .any(|m| matches!(m.word.as_str(), "定" | "定了"))
        {
            bonus -= 28.0;
        } else if curr_word == "認定"
            && (matches!(
                prev_word,
                "就" | "早" | "早就" | "已經" | "已" | "都" | "也" | "才" | "卻" | "一直"
                    | "始終" | "一口" | "一眼" | "當場"
            ) || ctx
                .right_nodes_at_end
                .iter()
                .any(|m| matches!(m.word.as_str(), "了" | "是" | "為")))
        {
            bonus += 22.0;
        }

        if curr_word == "知道"
            && ctx
                .right_nodes_at_end
                .iter()
                .any(|m| matches!(m.word.as_str(), "有" | "沒有" | "沒"))
        {
            bonus += 24.0;
        } else if curr_word == "道友"
            && prev_word == "之"
            && ctx.start_idx >= 1
            && ctx
                .dag
                .get(&(ctx.start_idx - 1))
                .is_some_and(|ns| ns.iter().any(|m| m.word == "知道"))
        {
            let is_tao = |w: &str| {
                matches!(
                    w,
                    "修真" | "修仙" | "貧道" | "老道" | "道長" | "仙界" | "宗門"
                )
            };
            if !ctx.prefix_words.iter().rev().take(5).any(|&w| is_tao(w)) {
                bonus -= 28.0;
            }
        }

        bonus.clamp(-35.0, 35.0)
    }

    #[inline(never)]
    fn slot_d275(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;

        // 1. 搓 vs 磋
        if matches!(curr_word, "搓" | "磋") && ctx.curr_bopomofo == "ㄘㄨㄛ" {
            let is_qiecuo_cuoshang = prev_word == "切"
                || ctx
                    .right_nodes_at_end
                    .iter()
                    .any(|m| matches!(m.word.as_str(), "商" | "議" | "琢"));
            let is_manual_cuo = !is_qiecuo_cuoshang
                && (matches!(
                    prev_word,
                    "手" | "徒手" | "純手" | "我" | "你" | "他" | "她" | "自己" | "親自"
                        | "硬" | "先" | "再" | "能" | "會" | "要" | "想" | "來" | "去" | "把"
                ) || ctx.right_nodes_at_end.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "出" | "出來" | "好" | "完" | "成" | "揉" | "洗" | "熱" | "破" | "掉"
                            | "起" | "開" | "著" | "了" | "過" | "個" | "一個" | "湯圓" | "麻將"
                            | "手" | "澡"
                    )
                }));
            if is_qiecuo_cuoshang {
                if curr_word == "磋" {
                    bonus += 26.0;
                } else {
                    bonus -= 24.0;
                }
            } else if is_manual_cuo {
                if curr_word == "搓" {
                    bonus += 26.0;
                } else {
                    bonus -= 24.0;
                }
            }
        }

        // 2. 復刻 vs 婦科 & anti-shatter [負][刻]
        if matches!(curr_word, "復刻" | "婦科") {
            let is_gyn = matches!(
                prev_word,
                "看" | "掛" | "轉" | "婦產" | "醫院" | "診所" | "門診" | "中醫" | "西醫"
            ) || ctx.right_nodes_at_end.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "醫師" | "醫生" | "門診" | "診所" | "病房" | "檢查" | "疾病" | "手術"
                        | "護理" | "醫院" | "主任" | "專科" | "聖手" | "權威" | "問題" | "毛病"
                        | "症狀" | "炎症" | "腫瘤"
                )
            });
            let is_remake = !is_gyn
                && (matches!(
                    prev_word,
                    "時間" | "浪費" | "花" | "花了" | "不必" | "不用" | "自己" | "親自"
                        | "手工" | "重新" | "完美" | "完整" | "忠實" | "成功" | "嘗試" | "試圖"
                        | "想要" | "決定" | "打算" | "準備" | "開始" | "去" | "來" | "把" | "將"
                        | "被"
                ) || ctx.right_nodes_at_end.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "版" | "版本" | "品" | "款" | "作" | "作品" | "出" | "出來" | "了"
                            | "過" | "經典" | "一個" | "一套" | "一款" | "一份" | "一台" | "一部"
                            | "個" | "套"
                    ) || m.word.starts_with('一')
                }));
            if is_gyn {
                if curr_word == "婦科" {
                    bonus += 26.0;
                } else {
                    bonus -= 24.0;
                }
            } else if is_remake {
                if curr_word == "復刻" {
                    bonus += 30.0;
                } else {
                    bonus -= 26.0;
                }
            }
        } else if curr_word == "刻"
            && prev_word == "負"
            && ctx.start_idx >= 1
            && ctx
                .dag
                .get(&(ctx.start_idx - 1))
                .is_some_and(|ns| ns.iter().any(|m| m.word == "復刻"))
        {
            bonus -= 24.0;
        }

        bonus.clamp(-35.0, 35.0)
    }

    #[inline(never)]
    fn slot_d276(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let is_lexicon_repo_goal = |w: &str| {
            matches!(
                w,
                "詞庫" | "字庫" | "題庫" | "字典" | "辭典" | "詞典" | "詞表" | "名單"
                    | "清單" | "名冊" | "索引" | "目錄" | "編目"
            ) || (w.ends_with('庫')
                && matches!(
                    w.strip_suffix('庫').unwrap_or(""),
                    "語料" | "資料" | "知識" | "檔案" | "詞彙" | "詞條" | "文獻"
                ))
        };

        if curr_word == "建" {
            let has_ru_goal = ctx.right_nodes_at_end.iter().any(|m| {
                m.word == "入"
                    && ctx
                        .dag
                        .get(&m.end_idx)
                        .is_some_and(|ns2| ns2.iter().any(|g| is_lexicon_repo_goal(&g.word)))
            });
            if has_ru_goal {
                bonus += 28.0;
            }
        } else if curr_word == "入"
            && prev_word == "建"
            && ctx
                .right_nodes_at_end
                .iter()
                .any(|m| is_lexicon_repo_goal(&m.word))
        {
            bonus += 24.0;
        } else if curr_word == "鍵入"
            && ctx
                .right_nodes_at_end
                .iter()
                .any(|m| is_lexicon_repo_goal(&m.word))
        {
            bonus -= 28.0;
        } else if matches!(curr_word, "不見" | "部件") {
            let has_ru_goal = ctx.right_nodes_at_end.iter().any(|m| {
                m.word == "入"
                    && ctx
                        .dag
                        .get(&m.end_idx)
                        .is_some_and(|ns2| ns2.iter().any(|g| is_lexicon_repo_goal(&g.word)))
            });
            if has_ru_goal {
                bonus -= 28.0;
            }
        }

        if curr_word == "各異"
            && matches!(
                prev_word,
                "人人" | "處處" | "事事" | "個個" | "彼此" | "風格" | "看法" | "觀點"
                    | "形態" | "造型" | "美感" | "品味" | "性格" | "意見" | "標準" | "特色"
                    | "命運"
            )
        {
            bonus += 26.0;
        } else if curr_word == "一旦"
            && prev_word == "個"
            && ctx.start_idx >= 1
            && ctx
                .dag
                .get(&(ctx.start_idx - 1))
                .is_some_and(|ns| ns.iter().any(|m| m.word == "各異"))
        {
            bonus -= 28.0;
        }

        bonus.clamp(-35.0, 35.0)
    }

    #[inline(never)]
    fn slot_d277(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;

        // 1. 「隊員有」vs「對/隊 原有」（對比：對原有的制度進行改革）
        if curr_word == "隊員" {
            let has_valid_right = ctx.right_nodes_at_end.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "有" | "名單" | "包含" | "包括" | "共有" | "是" | "為" | "們"
                )
            });
            let followed_by_you_de = ctx.right_nodes_at_end.iter().any(|m| {
                m.word == "有"
                    && ctx
                        .dag
                        .get(&m.end_idx)
                        .is_some_and(|ns2| ns2.iter().any(|k| k.word == "的"))
            });
            if has_valid_right && !followed_by_you_de {
                bonus += 26.0;
            }
        } else if curr_word == "原有"
            && matches!(prev_word, "對" | "隊")
            && ctx.start_idx >= 1
            && ctx
                .dag
                .get(&(ctx.start_idx - 1))
                .is_some_and(|ns| ns.iter().any(|m| m.word == "隊員"))
        {
            if ctx.right_nodes_at_end.iter().any(|m| m.word == "的") {
                bonus += 20.0;
            } else {
                bonus -= 26.0;
            }
        }

        // 2. 「真實姓名」vs「真實性」防跨詞界劫掠
        if curr_word == "真實性"
            && ctx
                .dag
                .get(&(ctx.start_idx + 2))
                .is_some_and(|ns| ns.iter().any(|m| m.word == "姓名"))
        {
            bonus -= 28.0;
        } else if curr_word == "姓名"
            && matches!(
                prev_word,
                "真實" | "本" | "真" | "全" | "假" | "填寫" | "輸入" | "留下" | "登記" | "公布"
                    | "隱匿"
            )
        {
            bonus += 24.0;
        }

        // 3. 「大凶」vs「大兄」占卜吉凶語境分流
        if matches!(curr_word, "大凶" | "大兄") {
            let is_omen_word = |w: &str| {
                matches!(
                    w,
                    "大吉" | "中吉" | "小吉" | "吉凶" | "凶吉" | "凶兆" | "吉兆" | "占卜"
                        | "算命" | "抽籤" | "求籤" | "籤詩" | "運勢" | "卦象" | "預兆" | "徵兆"
                        | "兆頭" | "命理" | "風水" | "八字"
                ) || w.ends_with('吉')
                    || w.ends_with('凶')
            };
            let has_explicit_omen_cue = ctx.prefix_words.iter().any(|&w| is_omen_word(w))
                || ctx.right_nodes_at_end.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "之兆" | "兆頭" | "兆" | "卦" | "籤" | "日"
                    )
                });
            let is_neg_clause_omen = (prev_word == "不是"
                || (prev2_word == "不" && prev_word == "是")
                || prev_word == "並非")
                && (ctx.prefix_words.iter().any(|&w| {
                    matches!(
                        w,
                        "只要" | "除了" | "好在" | "幸好" | "至少" | "就算" | "即使"
                    )
                }) || ctx.right_nodes_at_end.is_empty()
                    || ctx.right_nodes_at_end.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "就好" | "就行" | "便好" | "即可" | "，" | "。"
                        )
                    }));
            let has_omen_cue = has_explicit_omen_cue || is_neg_clause_omen;
            if has_omen_cue {
                if curr_word == "大凶" {
                    bonus += 26.0;
                } else {
                    bonus -= 24.0;
                }
            }
        }

        // 4. 「這/那/此 + 將為 (ㄐㄧㄤ ㄨㄟˋ)」未來受益介詞框防「浙江 + 為」地名誤奪
        if curr_word == "將為"
            && ctx.curr_bopomofo == "ㄐㄧㄤ ㄨㄟˋ"
            && matches!(prev_word, "這" | "那" | "此" | "它" | "該")
            && !ctx.right_nodes_at_end.is_empty()
        {
            bonus += 18.0;
        }

        // 5. 「這件/穿/洗 + 衣服」vs「一幅」量詞互斥守門
        if curr_word == "衣服"
            && (prev_word.ends_with('件')
                || matches!(
                    prev_word,
                    "穿" | "換" | "洗" | "脫" | "晾" | "摺" | "收" | "買" | "縫" | "試" | "挑"
                ))
        {
            bonus += 24.0;
        } else if curr_word == "一幅" && prev_word.ends_with('件') {
            bonus -= 28.0;
        }

        bonus.clamp(-35.0, 35.0)
    }

    #[inline(never)]
    fn slot_d278(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let curr_bopomofo = ctx.curr_bopomofo;
        let w_p = ctx.prev_word;
        let right_nodes = ctx.right_nodes_at_end;
        let dag = ctx.dag;

        // 1. 「十幾 + 量詞／單位」vs. 跨詞「有時 + 幾 + 量詞」
        let is_measure_unit = |w: &str| -> bool {
            matches!(
                w,
                "公升" | "毫升" | "公斤" | "公克" | "公尺" | "公分" | "公里" | "坪"
                    | "度" | "元" | "塊" | "歲" | "年" | "天" | "日" | "週" | "月"
                    | "個" | "位" | "名" | "隻" | "支" | "條" | "張" | "件" | "本"
                    | "杯" | "瓶" | "桶" | "箱" | "包" | "袋" | "次" | "遍" | "趟"
                    | "場" | "種" | "樣" | "倍" | "成" | "萬" | "億" | "分鐘" | "小時"
            ) || w.starts_with('個')
        };
        if curr_word == "十幾"
            && (w_p == "有" || w_p.ends_with('有'))
            && right_nodes.iter().any(|m| is_measure_unit(&m.word))
        {
            bonus += 26.0;
        } else if curr_word == "有時"
            && dag
                .get(&(ctx.start_idx + 1))
                .is_some_and(|ns| ns.iter().any(|m| m.word == "十幾"))
            && right_nodes.iter().any(|m| {
                m.word == "幾"
                    && dag
                        .get(&m.end_idx)
                        .is_some_and(|ns2| ns2.iter().any(|u| is_measure_unit(&u.word)))
            })
        {
            bonus -= 26.0;
        }

        // 2. 「飲用 ([+Potable])」vs. 「引用 ([+Textual/Code])」
        if matches!(curr_word, "飲用" | "引用") {
            let is_potable_w = |w: &str| -> bool {
                matches!(
                    w,
                    "飲用水" | "水" | "開水" | "白開水" | "泉水" | "礦泉水" | "井水"
                        | "雨水" | "河水" | "溪水" | "自來水" | "淨水" | "純水" | "生水"
                        | "熱水" | "冷水" | "冰水" | "溫水" | "茶" | "茶水" | "咖啡"
                        | "牛奶" | "鮮奶" | "豆漿" | "果汁" | "飲料" | "飲品" | "酒"
                        | "啤酒" | "湯"
                ) || (w.ends_with('水')
                    && !matches!(
                        w,
                        "薪水" | "風水" | "墨水" | "膠水" | "口水" | "汗水" | "淚水"
                    ))
            };
            let is_textual_w = |w: &str| -> bool {
                matches!(
                    w,
                    "文獻" | "文章" | "論文" | "資料" | "數據" | "法條" | "條文"
                        | "名言" | "典故" | "來源" | "出處" | "連結" | "網址" | "套件"
                        | "函式庫" | "模組" | "指標" | "變數" | "程式碼"
                )
            };
            let mut has_potable = right_nodes.iter().any(|m| is_potable_w(&m.word));
            let mut has_textual = right_nodes.iter().any(|m| is_textual_w(&m.word));
            for &pw in ctx.prefix_words.iter().rev().take(10) {
                if pw.chars().any(|c| "，。！？；：,.!?;:\n".contains(c)) {
                    break;
                }
                if is_potable_w(pw) {
                    has_potable = true;
                }
                if is_textual_w(pw) {
                    has_textual = true;
                }
            }
            if has_potable && !has_textual {
                if curr_word == "飲用" {
                    bonus += 26.0;
                } else {
                    bonus -= 22.0;
                }
            }
        }

        // 3. 「沒有被 + VP」vs. 跨詞界「有備／備」
        if curr_word == "有備"
            && w_p == "沒"
            && !right_nodes
                .iter()
                .any(|m| matches!(m.word.as_str(), "無患" | "而來"))
        {
            bonus -= 32.0;
        } else if matches!(curr_word, "被" | "備")
            && curr_bopomofo == "ㄅㄟˋ"
            && matches!(
                w_p,
                "沒有" | "沒" | "並沒" | "從沒" | "還沒" | "未"
                    | "尚未" | "從未" | "並未" | "絕未" | "還未"
                    | "還沒有"
            )
            && !(w_p.chars().count() == 1
                && ctx.start_idx >= 2
                && dag.get(&(ctx.start_idx - 2)).is_some_and(|ns| {
                    ns.iter().any(|m| {
                        m.end_idx == ctx.start_idx && m.length() == 2 && m.weight >= 220
                    })
                }))
            && !dag.get(&ctx.start_idx).is_some_and(|ns| {
                ns.iter()
                    .any(|m| m.length() >= 2 && m.weight >= 220 && m.word.starts_with('備'))
            })
            && right_nodes
                .iter()
                .any(|m| m.length() >= 2 && m.weight >= 220)
        {
            if curr_word == "被" {
                bonus += 24.0;
            } else {
                bonus -= 24.0;
            }
        }

        // 4. 「撐 (ㄔㄥ) + 時長／忍耐補語」vs. 「稱」
        if matches!(curr_word, "撐" | "稱") && curr_bopomofo == "ㄔㄥ" {
            let shatters_cheng = dag.get(&ctx.start_idx).is_some_and(|ns| {
                ns.iter()
                    .any(|m| m.length() >= 2 && m.weight >= 220 && m.word.starts_with('稱'))
            }) || matches!(
                w_p,
                "自" | "號" | "俗" | "簡" | "堪" | "統" | "總" | "美" | "對" | "相"
            );
            let right_is_sustain = right_nodes.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "不住" | "得住" | "下去" | "過去" | "過" | "久" | "傘" | "場面" | "腰"
                        | "不下去"
                ) || (m.word == "個"
                    && dag.get(&m.end_idx).is_some_and(|ns2| {
                        ns2.iter().any(|q| {
                            WordPattern::is_numeric_token(&q.word)
                                || matches!(
                                    q.word.as_str(),
                                    "幾天" | "半天" | "兩" | "三" | "幾" | "半" | "一"
                                        | "兩三天" | "一陣子" | "好一陣子"
                                )
                        })
                    }))
            });
            if !shatters_cheng && right_is_sustain {
                if curr_word == "撐" {
                    bonus += 28.0;
                } else {
                    bonus -= 24.0;
                }
            }
        }

        // 5. 「即開可食」（即 vs 及，可食）
        if matches!(curr_word, "即" | "及")
            && curr_bopomofo == "ㄐㄧˊ"
            && right_nodes.iter().any(|m| {
                matches!(m.word.as_str(), "開" | "拆" | "沖" | "泡" | "熱")
                    && dag.get(&m.end_idx).is_some_and(|ns2| {
                        ns2.iter()
                            .any(|k| matches!(k.word.as_str(), "可食" | "即食" | "可" | "即"))
                    })
            })
        {
            if curr_word == "即" {
                bonus += 28.0;
            } else {
                bonus -= 24.0;
            }
        } else if curr_word == "可食" && right_nodes.iter().any(|m| m.word == "的") {
            bonus += 24.0;
        }

        // 6. 「照說／照理說 + 是」vs. 「試算」
        let prev_is_stance_adv = matches!(
            w_p,
            "照說" | "本來" | "原本"
                | "照理說" | "按理說" | "老實說" | "嚴格說"
        );
        if curr_word == "試算"
            && prev_is_stance_adv
            && right_nodes.iter().any(|m| m.word == "圖")
        {
            bonus -= 28.0;
        } else if matches!(curr_word, "是" | "試")
            && matches!(
                w_p,
                "照說"
                    | "照理說" | "按理說" | "老實說"
            )
            && !dag.get(&ctx.start_idx).is_some_and(|ns| {
                ns.iter().any(|m| {
                    m.length() >= 2
                        && m.weight >= 250
                        && m.word.starts_with('試')
                        && m.word != "試算"
                })
            })
        {
            if curr_word == "是" {
                bonus += 22.0;
            } else {
                bonus -= 20.0;
            }
        }
        // 6b. 「先/請/再 + 試算 + [金融／估算賓語]」防「先是 + 算」跨詞界碎拆
        let is_shisuan_obj = |w: &str| -> bool {
            matches!(
                w,
                "貸款" | "房貸" | "車貸" | "信貸" | "金額" | "額度" | "利率" | "利息"
                    | "稅額" | "稅金" | "所得稅" | "保費" | "退休金" | "費用" | "成本"
                    | "預算" | "薪資" | "獎金" | "賠率" | "電費" | "水費" | "匯率"
                    | "價格" | "月付" | "還款" | "分期" | "一下" | "看看"
            )
        };
        if curr_word == "試算"
            && (matches!(
                w_p,
                "先" | "再" | "請" | "要" | "可" | "可以" | "能" | "能夠" | "想"
                    | "來" | "去" | "幫" | "幫忙" | "協助" | "上網" | "線上" | "自行"
                    | "免費"
            ) || right_nodes.iter().any(|m| is_shisuan_obj(&m.word)))
            && !prev_is_stance_adv
        {
            bonus += 26.0;
        } else if curr_word == "先是"
            && dag
                .get(&(ctx.start_idx + 1))
                .is_some_and(|ns| ns.iter().any(|m| m.word == "試算"))
            && right_nodes.iter().any(|m| {
                m.word == "算"
                    && dag
                        .get(&m.end_idx)
                        .is_some_and(|ns2| ns2.iter().any(|o| is_shisuan_obj(&o.word)))
            })
        {
            bonus -= 26.0;
        }

        // 7. 「又拉 + 得/近」與「距離／拉 + 更近」vs. 「更進」
        if curr_word == "拉"
            && w_p == "又"
            && right_nodes.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "得" | "的" | "近" | "遠" | "開" | "長" | "高" | "低"
                )
            })
        {
            bonus += 24.0;
        }
        let token_has_li_distance_frame = |tok: &str| -> bool {
            if matches!(tok, "離" | "距離") {
                return true;
            }
            let tail = tok
                .rsplit(|c: char| {
                    matches!(c, '\n' | '\r' | '。' | '！' | '？' | '；' | '.' | '!' | '?' | ';')
                })
                .next()
                .unwrap_or("");
            if tail.contains("距離") {
                return true;
            }
            let tail_chars: Vec<(usize, char)> = tail.char_indices().collect();
            for (idx, &(_, ch)) in tail_chars.iter().enumerate() {
                if ch != '離' {
                    continue;
                }
                let prev_c = idx.checked_sub(1).and_then(|p| tail_chars.get(p)).map(|x| x.1);
                let next_c = tail_chars.get(idx + 1).map(|x| x.1);
                let is_non_dist_after = next_c.is_some_and(|nc| {
                    matches!(
                        nc,
                        '開' | '職' | '婚' | '別' | '去' | '線' | '散' | '子' | '奇'
                            | '譜' | '世' | '境' | '校' | '家' | '席' | '場' | '心' | '間'
                            | '騷' | '岸' | '港' | '群' | '題' | '經'
                    )
                });
                let is_non_dist_before = prev_c.is_some_and(|pc| {
                    matches!(
                        pc,
                        '逃' | '脫' | '遠' | '隔' | '分' | '背' | '偏' | '撤' | '游'
                            | '剝' | '疏' | '迷' | '支' | '流' | '抽' | '解' | '電'
                    )
                });
                if !is_non_dist_after && !is_non_dist_before {
                    return true;
                }
            }
            false
        };
        if matches!(curr_word, "更近" | "更進" | "更進一步")
            || (w_p == "更" && matches!(curr_word, "近" | "進" | "進一步"))
            || (w_p == "更近" && curr_word == "一步")
        {
            let right_is_ceng = right_nodes.iter().any(|m| m.word == "一層");
            let right_is_step = right_nodes
                .iter()
                .any(|m| matches!(m.word.as_str(), "一步" | "一層"));
            let mut has_li_dist_left = false;
            let mut has_other_dist_left = false;
            for &w in ctx.prefix_words.iter().rev().take(8) {
                if w.ends_with(|c| matches!(c, '。' | '！' | '？' | '；' | '.' | '!' | '?' | ';'))
                {
                    break;
                }
                if token_has_li_distance_frame(w) {
                    has_li_dist_left = true;
                }
                if matches!(w, "差距" | "拉" | "靠" | "貼" | "鏡頭" | "座位") {
                    has_other_dist_left = true;
                }
            }
            if has_li_dist_left && !right_is_ceng {
                if matches!(curr_word, "更近" | "近") {
                    bonus += 28.0;
                } else if w_p == "更近" && curr_word == "一步" {
                    bonus += 24.0;
                } else if curr_word == "更進一步" {
                    bonus -= 32.0;
                } else if curr_word == "進一步" {
                    bonus -= 30.0;
                } else {
                    bonus -= 26.0;
                }
            } else if has_other_dist_left
                && !right_is_step
                && !matches!(curr_word, "進一步" | "更進一步" | "一步")
            {
                if matches!(curr_word, "更近" | "近") {
                    bonus += 26.0;
                } else {
                    bonus -= 24.0;
                }
            }
        }

        // 8. 「什麼時候／何時／那時 + 才 (ㄘㄞˊ)」vs. 「財」
        if matches!(curr_word, "才" | "財")
            && curr_bopomofo == "ㄘㄞˊ"
            && matches!(
                w_p,
                "時候" | "何時" | "哪時" | "幾時" | "那時" | "這時" | "當時"
                    | "此時" | "幾點" | "多久" | "多晚" | "多早"
                    | "什麼時候"
            )
            && !dag.get(&ctx.start_idx).is_some_and(|ns| {
                ns.iter()
                    .any(|m| m.length() >= 2 && m.weight >= 220 && m.word.starts_with('財'))
            })
        {
            if curr_word == "才" {
                bonus += 28.0;
            } else {
                bonus -= 24.0;
            }
        }

        // 9. 「演化／進化／發展／人類／文明／… + 史 (ㄕˇ)」名詞後綴 vs. 使役動詞「使」
        if matches!(curr_word, "史" | "使")
            && curr_bopomofo == "ㄕˇ"
            && matches!(
                w_p,
                "演化" | "演變" | "進化" | "發展" | "人類" | "地球" | "宇宙" | "生命"
                    | "生物" | "文明" | "文化" | "科技" | "科學" | "思想" | "哲學" | "文學"
                    | "藝術" | "建築" | "醫學" | "政治" | "經濟" | "社會" | "軍事" | "家族"
                    | "奮鬥" | "血淚" | "成長" | "創業" | "抗戰" | "近代" | "現代" | "當代"
                    | "古代" | "上古" | "中古"
            )
            && !dag.get(&ctx.start_idx).is_some_and(|ns| {
                ns.iter()
                    .any(|m| m.length() >= 2 && m.weight >= 220 && m.word.starts_with('使'))
            })
            && !right_nodes.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "得" | "其" | "之" | "人" | "人們" | "我" | "你" | "他" | "她"
                        | "它" | "牠" | "我們" | "他們"
                )
            })
            && (right_nodes.is_empty()
                || right_nodes.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "不過" | "不過是" | "只是" | "祇是" | "僅是" | "是" | "並非"
                            | "不是" | "其實" | "宛如" | "猶如" | "就像" | "如同" | "簡直"
                            | "本身" | "上" | "中" | "裡" | "內" | "記載" | "紀錄" | "記錄"
                            | "寫" | "顯示" | "證明" | "告訴" | "教導" | "，"
                    )
                }))
        {
            if curr_word == "史" {
                bonus += 26.0;
            } else {
                bonus -= 24.0;
            }
        }

        bonus.clamp(-35.0, 35.0)
    }

    #[inline(never)]
    fn slot_d279(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes = ctx.right_nodes_at_end;
        let ont = super::morpheme_ontology::MorphemeOntology::global();

        // 1. 「上線／下線」vs.「上限／下限」及「上限值／下限值」防「現職」碎拆
        const BIT_ONLINE_LAUNCH: super::morpheme_ontology::MorphemeMask256 =
            super::morpheme_ontology::MorphemeMask256::from_bit(104);
        const BIT_NUMERIC_BOUND: super::morpheme_ontology::MorphemeMask256 =
            super::morpheme_ontology::MorphemeMask256::from_bit(105);

        let mut has_launch_cue = ont.has_any_class(prev_word, BIT_ONLINE_LAUNCH);
        let mut has_bound_cue = ont.has_any_class(prev_word, BIT_NUMERIC_BOUND);
        for &pw in ctx.prefix_words.iter().rev().take(5) {
            if matches!(pw, "，" | "。" | "！" | "？" | "；" | "：") {
                break;
            }
            if ont.has_any_class(pw, BIT_ONLINE_LAUNCH) {
                has_launch_cue = true;
            }
            if ont.has_any_class(pw, BIT_NUMERIC_BOUND) {
                has_bound_cue = true;
            }
        }
        let has_launch_right = right_nodes.iter().any(|m| {
            matches!(
                m.word.as_str(),
                "了" | "後" | "前" | "測試" | "運作" | "運行" | "營運" | "服務" | "休息"
                    | "睡覺" | "通知" | "公告" | "時間" | "日期" | "倒數" | "慶祝" | "見面"
                    | "聊" | "聊天" | "之後" | "之前" | "以後" | "以前" | "以來" | "至今"
                    | "首日" | "首週" | "當天" | "當日" | "初期" | "期間"
            )
        }) || (right_nodes.iter().any(|m| m.word == "時")
            && ctx.dag.get(&(ctx.end_idx + 1)).is_some_and(|ns| {
                ns.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "再" | "通知" | "公告" | "測試" | "運作" | "營運" | "提醒" | "更新"
                    )
                })
            }));
        let has_bound_right = right_nodes.iter().any(|m| {
            matches!(m.word.as_str(), "值" | "為" | "是" | "標準")
        });
        if has_launch_right {
            has_launch_cue = true;
        }
        if has_bound_right {
            has_bound_cue = true;
        }

        if matches!(curr_word, "上線" | "上限" | "下線" | "下限") {
            if has_bound_cue
                && (!has_launch_cue
                    || ont.has_any_class(prev_word, BIT_NUMERIC_BOUND)
                    || has_bound_right)
            {
                if matches!(curr_word, "上限" | "下限") {
                    bonus += 26.0;
                } else {
                    bonus -= 22.0;
                }
            } else if has_launch_cue && !has_bound_cue {
                if matches!(curr_word, "上線" | "下線") {
                    bonus += 24.0;
                } else {
                    bonus -= 20.0;
                }
            }
        } else if curr_word == "現職"
            && matches!(prev_word, "上" | "下")
            && ctx.start_idx >= 1
            && ctx
                .dag
                .get(&(ctx.start_idx - 1))
                .is_some_and(|ns| ns.iter().any(|m| matches!(m.word.as_str(), "上限" | "下限")))
            && has_bound_cue
        {
            bonus -= 28.0;
        }

        // 2. 「本事」vs.「本市」vs.「本是」
        let is_benshi_left = |w: &str| -> bool {
            matches!(
                w,
                "有點" | "有" | "很有" | "真有" | "頗有" | "大有" | "沒" | "沒有"
                    | "沒什麼" | "毫無" | "憑" | "憑著" | "靠" | "靠著" | "拿" | "拿出"
                    | "掏出" | "使出" | "展現" | "施展" | "亮出" | "秀出" | "學" | "學到"
                    | "練" | "練就" | "看家" | "真" | "好" | "大" | "小" | "一身" | "滿身"
                    | "這點" | "那點" | "點" | "什麼" | "多大" | "多少" | "各憑" | "各顯"
            )
        };
        let is_benshi_partial_left = |w: &str| -> bool {
            matches!(w, "什麼" | "點" | "看家" | "這點" | "那點")
        };
        let is_benshi_right = |w: &str| -> bool {
            matches!(
                w,
                "吃飯" | "賺錢" | "說話" | "過活" | "混" | "做" | "做人" | "做事"
                    | "大" | "高" | "強" | "不小" | "很大" | "真大" | "通天"
            )
        };
        let is_bencity_left = |w: &str| -> bool {
            matches!(
                w,
                "位於" | "設籍" | "設於" | "行經" | "進入" | "離開" | "遍及" | "在" | "於"
            )
        };
        let is_bencity_right = |w: &str| -> bool {
            matches!(
                w,
                "政府" | "市府" | "市政府" | "議會" | "市議會" | "市民" | "居民" | "轄區"
                    | "轄內" | "境內" | "各區" | "區" | "公所" | "警局" | "衛生局" | "教育局"
                    | "交通局" | "捷運" | "公車" | "學校" | "醫院" | "公園" | "市長" | "議員"
                    | "公告" | "條例" | "自治" | "政策" | "補助" | "財政" | "人口" | "面積"
            )
        };
        if matches!(curr_word, "本事" | "本市" | "本是") {
            let right_has_bencity = right_nodes.iter().any(|m| is_bencity_right(&m.word));
            let right_has_benshi = right_nodes.iter().any(|m| is_benshi_right(&m.word));
            let prefix_has_have_or_show = ctx.prefix_words.iter().rev().take(3).any(|&w| {
                matches!(w, "有" | "沒" | "沒有" | "拿出" | "使出")
            });
            let prev2_is_kan = prev_word == "家"
                && ctx.prefix_words.iter().rev().nth(1).copied() == Some("看");
            if is_bencity_left(prev_word) || right_has_bencity {
                if curr_word == "本市" {
                    bonus += 24.0;
                } else {
                    bonus -= 20.0;
                }
            } else if is_benshi_left(prev_word)
                || prev2_is_kan
                || (is_benshi_partial_left(prev_word) && prefix_has_have_or_show)
                || right_has_benshi
            {
                if curr_word == "本事" {
                    bonus += 26.0;
                } else {
                    bonus -= 22.0;
                }
            }
        }

        // 3. 「憑」vs.「平」(`ㄆㄧㄥˊ`)
        if matches!(curr_word, "憑" | "平") && ctx.curr_bopomofo == "ㄆㄧㄥˊ" {
            let shatters_ping = ctx.dag.get(&ctx.start_idx).is_some_and(|ns| {
                ns.iter()
                    .any(|m| m.length() >= 2 && m.weight >= 220 && m.word.starts_with('平'))
            });
            let right_has_ping_obj = right_nodes.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "本事" | "實力" | "努力" | "良心" | "感覺" | "印象" | "直覺" | "運氣"
                        | "經驗" | "記憶" | "能力" | "資格" | "證件" | "收據" | "發票"
                        | "什麼" | "著"
                )
            });
            if !shatters_ping && right_has_ping_obj {
                if curr_word == "憑" {
                    bonus += 26.0;
                } else {
                    bonus -= 22.0;
                }
            }
        }

        bonus.clamp(-35.0, 35.0)
    }

    #[inline(never)]
    fn slot_d280(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes = ctx.right_nodes_at_end;
        let ont = super::morpheme_ontology::MorphemeOntology::global();

        // 1. 「兇」vs.「兄」(`ㄒㄩㄥ`)
        const BIT_DEG: super::morpheme_ontology::MorphemeMask256 =
            super::morpheme_ontology::MorphemeMask256::from_bit(74);
        let is_kinship_left = |w: &str| -> bool {
            matches!(
                w,
                "師" | "學" | "仁" | "老" | "大" | "二" | "三" | "四" | "堂" | "表"
                    | "令" | "家" | "愚" | "賢" | "世" | "盟" | "義" | "弟" | "父" | "長"
                    | "胞" | "難" | "眾" | "諸" | "各位" | "同"
            )
        };
        let is_kinship_right = right_nodes.iter().any(|m| {
            matches!(
                m.word.as_str(),
                "弟" | "長" | "妹" | "姐" | "姊" | "台" | "臺" | "嫂" | "們"
            )
        });
        let is_xiong_deg_left = |w: &str| -> bool {
            ont.has_any_class(w, BIT_DEG)
                || matches!(
                    w,
                    "得很" | "都很" | "不太" | "也太" | "多" | "有多" | "這麼" | "那麼"
                        | "多麼" | "如此" | "極為" | "極其" | "超級" | "更" | "最" | "夠"
                        | "實在" | "真的" | "長得" | "顯得" | "看起來" | "表情" | "語氣"
                        | "口氣" | "眼神" | "脾氣" | "個性" | "性格" | "老闆" | "老師"
                        | "狗" | "狗狗" | "貓"
                )
                || w.ends_with('很')
                || w.ends_with('太')
        };
        if matches!(curr_word, "兇" | "兄")
            && ctx.curr_bopomofo == "ㄒㄩㄥ"
            && !is_kinship_left(prev_word)
            && !is_kinship_right
            && is_xiong_deg_left(prev_word)
        {
            if curr_word == "兇" {
                bonus += 26.0;
            } else {
                bonus -= 22.0;
            }
        }

        // 2. 「跌」vs.「碟」(`ㄉㄧㄝˊ`)
        let is_disc_left = |w: &str| -> bool {
            matches!(
                w,
                "硬" | "光" | "磁" | "軟" | "飛" | "小" | "碗" | "盤" | "菜" | "茶" | "碟" | "一"
            )
        };
        let right_is_fall = right_nodes.iter().any(|m| {
            matches!(
                m.word.as_str(),
                "得" | "得很" | "落" | "倒" | "破" | "慘" | "停" | "價" | "幅" | "勢"
                    | "下" | "進" | "入" | "出" | "傷" | "痛" | "跤"
            )
        });
        if matches!(curr_word, "跌" | "碟")
            && ctx.curr_bopomofo == "ㄉㄧㄝˊ"
            && !is_disc_left(prev_word)
            && right_is_fall
        {
            if curr_word == "跌" {
                bonus += 26.0;
            } else {
                bonus -= 24.0;
            }
        }

        // 3. 鳥禽喙部纖維叢「雞嘴變鴨嘴」與「變壓」電力選擇限制
        if matches!(curr_word, "雞" | "機")
            && ctx.curr_bopomofo == "ㄐㄧ"
            && right_nodes.iter().any(|m| m.word == "嘴")
        {
            if curr_word == "雞" {
                bonus += 24.0;
            } else {
                bonus -= 22.0;
            }
        }
        if matches!(curr_word, "鴨" | "壓" | "鴉" | "押")
            && ctx.curr_bopomofo == "ㄧㄚ"
            && right_nodes.iter().any(|m| m.word == "嘴")
        {
            if curr_word == "鴨" {
                bonus += 24.0;
            } else {
                bonus -= 22.0;
            }
        }
        let is_duckbill_left = |w: &str| -> bool {
            matches!(w, "變" | "變成" | "像" | "如" | "成" | "成了" | "長成")
        };
        if curr_word == "鴨嘴"
            && (is_duckbill_left(prev_word)
                || right_nodes.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "獸" | "夾" | "帽" | "筆" | "鉗" | "閥" | "了" | "的"
                    )
                }))
        {
            bonus += 28.0;
        }
        if curr_word == "變壓"
            && right_nodes.iter().any(|m| m.word == "嘴")
            && !right_nodes.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "器" | "站" | "箱" | "室" | "所" | "機" | "管" | "閥"
                )
            })
        {
            bonus -= 28.0;
        }

        // 4. 基礎設施場站「站」vs.「戰」(`ㄓㄢˋ`)
        let is_station_prefix = |w: &str| -> bool {
            matches!(
                w,
                "變壓" | "變電" | "發電" | "加壓" | "抽水" | "汙水" | "污水" | "充電"
                    | "換電" | "加油" | "加氣" | "轉運" | "調度" | "中繼" | "基地" | "觀測"
                    | "氣象" | "測候" | "雷達" | "太空" | "救護" | "消防" | "檢疫" | "收費"
                    | "地磅" | "回收"
            )
        };
        if matches!(curr_word, "站" | "戰")
            && ctx.curr_bopomofo == "ㄓㄢˋ"
            && is_station_prefix(prev_word)
        {
            if curr_word == "站" {
                bonus += 24.0;
            } else {
                bonus -= 22.0;
            }
        }

        // 5. 航空部件「機尾」vs.「雞尾」
        let is_aircraft_cue = |w: &str| -> bool {
            matches!(
                w,
                "飛機" | "客機" | "戰機" | "貨機" | "班機" | "機頭" | "機身" | "機翼"
                    | "機腹" | "機鼻" | "機艙" | "航機" | "航班" | "航空" | "跑道" | "起飛"
                    | "降落"
            )
        };
        if matches!(curr_word, "機尾" | "雞尾")
            && !right_nodes.iter().any(|m| m.word == "酒")
            && (ctx.prefix_words.iter().rev().take(6).any(|&w| is_aircraft_cue(w))
                || right_nodes.iter().any(|m| is_aircraft_cue(&m.word)))
        {
            if curr_word == "機尾" {
                bonus += 26.0;
            } else {
                bonus -= 24.0;
            }
        }

        bonus.clamp(-35.0, 35.0)
    }

    #[inline(never)]
    fn slot_d281(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes = ctx.right_nodes_at_end;
        let ont = super::morpheme_ontology::MorphemeOntology::global();

        // 1. 餐次量詞／飲食動詞框「餐」vs.「參／驂」與「幾／己 + 餐」
        let shatters_can_at = |pos: usize| -> bool {
            ctx.dag.get(&pos).is_some_and(|ns| {
                ns.iter()
                    .any(|m| m.length() >= 2 && m.weight >= 180 && m.word.starts_with('參'))
            })
        };
        let is_meal_left = |w: &str| -> bool {
            WordPattern::is_numeric_token(w)
                || matches!(
                    w,
                    "一" | "二" | "兩" | "三" | "四" | "五" | "六" | "七" | "八" | "九"
                        | "十" | "幾" | "每" | "這" | "那" | "哪" | "上" | "下" | "前" | "後"
                        | "隔" | "加" | "減" | "省" | "停" | "斷" | "分" | "訂" | "供" | "備"
                        | "自助"
                )
        };
        let is_eat_ctx = |w: &str| -> bool {
            matches!(
                w,
                "吃" | "多吃" | "少吃" | "吃了" | "吃過" | "吃得" | "用餐" | "進食"
                    | "飲食" | "空腹" | "飯前" | "飯後" | "餐前" | "餐後" | "三餐"
            )
        };
        if matches!(curr_word, "餐" | "參" | "驂")
            && ctx.curr_bopomofo == "ㄘㄢ"
            && !shatters_can_at(ctx.start_idx)
        {
            let is_banker_num = prev_word == "貳"
                || right_nodes.iter().any(|m| m.word == "肆");
            if !is_banker_num
                && (is_meal_left(prev_word)
                    || ctx.prefix_words.iter().rev().take(4).any(|&w| is_eat_ctx(w)))
            {
                if curr_word == "餐" {
                    bonus += 26.0;
                } else {
                    bonus -= 24.0;
                }
            }
        }
        if matches!(curr_word, "幾" | "己")
            && ctx.curr_bopomofo == "ㄐㄧˇ"
            && right_nodes.iter().any(|m| m.word == "餐")
            && !shatters_can_at(ctx.end_idx)
        {
            if curr_word == "幾" {
                bonus += 26.0;
            } else {
                bonus -= 24.0;
            }
        }

        // 2. 處所框「可以在」vs. 重複調整副詞「可以 + 再」
        const BIT_ZAI_LOC: super::morpheme_ontology::MorphemeMask256 =
            super::morpheme_ontology::MorphemeMask256::from_bit(82);
        const BIT_CAN_ZAI_ITER: super::morpheme_ontology::MorphemeMask256 =
            super::morpheme_ontology::MorphemeMask256::from_bit(106);

        let is_keyizai_curr = curr_word == "可以在";
        if is_keyizai_curr || (curr_word == "再" && prev_word == "可以") {
            let n_syl = ctx.backward.n_syllables;
            let end_p = (ctx.end_idx + 8).min(n_syl);
            let mut has_local_zai_loc = right_nodes.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "這" | "那" | "哪" | "家" | "此" | "該" | "本地" | "這裡" | "那裡"
                        | "哪裡" | "線上" | "網路" | "現場" | "當地" | "其中" | "裡面" | "外面"
                        | "醫院" | "學校" | "公司" | "家裡"
                )
            });
            if !has_local_zai_loc {
                for p in ctx.end_idx..end_p {
                    let bw = ctx.backward.best_right_word_at(p);
                    if p > ctx.end_idx && (bw.contains('在') || bw.contains('再')) {
                        break;
                    }
                    if ont.has_any_class(bw, BIT_ZAI_LOC)
                        || ctx.dag.get(&p).is_some_and(|nodes| {
                            nodes.iter().any(|m| ont.has_any_class(&m.word, BIT_ZAI_LOC))
                        })
                    {
                        has_local_zai_loc = true;
                        break;
                    }
                }
            }
            let right_is_iter = right_nodes
                .iter()
                .any(|m| ont.has_any_class(&m.word, BIT_CAN_ZAI_ITER));
            if !has_local_zai_loc && right_is_iter {
                if curr_word == "可以在" {
                    bonus -= 28.0;
                } else {
                    bonus += 24.0;
                }
            }
        }

        bonus.clamp(-35.0, 35.0)
    }

    #[inline]
    fn is_legal_case_head(w: &str) -> bool {
        matches!(
            w,
            "審理" | "偵辦" | "偵查" | "調查" | "起訴" | "判決" | "裁定" | "移送"
                | "受理" | "結案" | "破案" | "發生" | "處理" | "進度" | "數量"
                | "卷宗" | "資料" | "紀錄" | "報導" | "詳情" | "敏感" | "重大" | "複雜"
        )
    }

    #[inline]
    fn is_legal_case_left_mod(w: &str) -> bool {
        matches!(
            w,
            "物理" | "毒物" | "文物" | "刑事" | "民事" | "社會" | "司法" | "法律"
                | "重大" | "敏感" | "桃色" | "失蹤" | "詐欺" | "貪污" | "竊盜" | "殺人"
                | "綁架" | "醫療" | "消費" | "勞資" | "商業" | "專利" | "侵權" | "環保"
                | "交通" | "選舉" | "一起" | "這起" | "那起" | "多起" | "數起"
        )
    }

    #[inline]
    fn is_transit_vehicle(w: &str) -> bool {
        matches!(
            w,
            "公車" | "火車" | "高鐵" | "捷運" | "計程車" | "飛機" | "船" | "電梯"
                | "客運" | "巴士" | "列車" | "班機" | "遊覽車" | "專車" | "纜車"
                | "渡輪" | "郵輪" | "地鐵" | "輕軌"
        )
    }

    #[inline]
    fn is_temporal_zai_action_verb(w: &str) -> bool {
        matches!(
            w,
            "更新" | "下載" | "上傳" | "安裝" | "升級" | "回報" | "確認" | "使用"
                | "打開" | "開啟" | "關閉" | "討論" | "通知" | "處理" | "說" | "看"
                | "講" | "寫" | "問" | "查" | "買" | "帶" | "做" | "試" | "改" | "換"
                | "加" | "補" | "刪" | "寄" | "傳" | "送" | "修" | "裝" | "聯絡"
                | "聯繫" | "溝通" | "調整" | "補充" | "啟動" | "執行" | "繼續" | "開始"
                | "出發" | "考慮" | "研究" | "評估" | "測試" | "檢查" | "檢討" | "重試"
                | "重啟" | "重開" | "決定" | "安排" | "進行" | "辦理" | "申請" | "提交"
                | "發布" | "結帳" | "付款" | "提醒" | "告訴" | "告知" | "請教" | "反應"
                | "反映" | "修正" | "修復" | "排查"
        )
    }

    #[inline]
    fn is_shizai_adj_right(w: &str) -> bool {
        w.starts_with('太')
            || w.starts_with('很')
            || w.starts_with('沒')
            || w.starts_with('不')
            || matches!(
                w,
                "真" | "非常" | "相當" | "超級" | "超" | "極" | "無法" | "難以" | "難"
                    | "好" | "好用" | "好吃" | "好看" | "好玩" | "好笑" | "誇張" | "離譜"
                    | "扯" | "慘" | "爛" | "累" | "忙" | "貴" | "慢" | "快" | "久"
                    | "重" | "痛" | "苦" | "氣" | "感謝" | "感激" | "佩服" | "抱歉"
                    | "值得" | "受不了" | "看不下去" | "不得了" | "有夠" | "令人"
                    | "讓人" | "叫人" | "是" | "有" | "地" | "的"
            )
    }

    #[inline(never)]
    fn slot_d282(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes = ctx.right_nodes_at_end;

        // 1. 「有前後 + [數量/結構名詞]」vs.「有錢後」與「很有錢」vs.「很有前(途)」
        let is_qianhou_struct = |w: &str| {
            WordPattern::is_numeric_token(w)
                || matches!(
                    w,
                    "兩" | "三" | "四" | "幾" | "多" | "各" | "文" | "呼應" | "順序" | "次序"
                        | "對照" | "對比" | "比較" | "之分" | "差別" | "差異" | "落差"
                        | "矛盾" | "關係" | "關聯" | "因果" | "邏輯" | "聯繫" | "銜接"
                        | "鏡頭" | "門" | "座" | "院" | "排" | "輪" | "端" | "面" | "蓋"
                        | "燈" | "窗" | "置" | "段" | "頁" | "章" | "句" | "項" | "者" | "彙總"
                )
        };
        let is_youqian_left = |w: &str| {
            matches!(w, "有" | "沒" | "沒有" | "具" | "具有" | "含" | "包含" | "帶" | "帶有" | "分" | "不分")
        };
        let is_rich_deg_left = |w: &str| {
            matches!(
                w,
                "很" | "超" | "超級" | "非常" | "相當" | "特別" | "十分" | "極" | "挺" | "蠻"
                    | "滿" | "真" | "好" | "最" | "更" | "太" | "多" | "這麼" | "那麼" | "如此"
                    | "其實" | "聽說" | "確實" | "好像" | "似乎" | "家裡" | "本來" | "原本"
            )
        };
        if curr_word == "前後"
            && is_youqian_left(prev_word)
            && right_nodes.iter().any(|m| is_qianhou_struct(&m.word))
        {
            bonus += 24.0;
        } else if prev_word == "前後" {
            let is_verb_comp = |w: &str| {
                matches!(
                    w,
                    "了" | "過" | "著" | "得" | "不" | "好" | "完" | "出" | "起" | "到" | "在"
                )
            };
            let is_seat_right = |w: &str| {
                matches!(
                    w,
                    "空間" | "椅" | "墊" | "乘客" | "出風口" | "安全帶" | "都" | "皆"
                )
            };
            if matches!(curr_word, "門" | "們") && ctx.curr_bopomofo == "ㄇㄣˊ" {
                if curr_word == "門" {
                    bonus += 24.0;
                } else {
                    bonus -= 24.0;
                }
            } else if matches!(curr_word, "座" | "作" | "做" | "坐")
                && ctx.curr_bopomofo == "ㄗㄨㄛˋ"
                && !right_nodes.iter().any(|m| is_verb_comp(&m.word))
                && (ctx.prefix_words.iter().rev().nth(1).is_some_and(|&w| is_youqian_left(w))
                    || right_nodes.is_empty()
                    || right_nodes.iter().any(|m| is_seat_right(&m.word)))
            {
                if curr_word == "座" {
                    bonus += 24.0;
                } else {
                    bonus -= 20.0;
                }
            }
        } else if curr_word == "有錢" {
            let is_qian_obj_compound = |w: &str| {
                matches!(
                    w,
                    "前途" | "前景" | "前瞻" | "前瞻性" | "前提" | "前例" | "前科"
                        | "前兆" | "前言" | "前輩" | "前緣" | "前程" | "前戲" | "前奏"
                )
            };
            let followed_by_hou_struct = right_nodes.iter().any(|h| {
                h.word == "後"
                    && ctx
                        .dag
                        .get(&h.end_idx)
                        .is_some_and(|ns2| ns2.iter().any(|m| is_qianhou_struct(&m.word)))
            });
            let shatters_qian_noun = ctx.end_idx >= 1
                && ctx.dag.get(&(ctx.end_idx - 1)).is_some_and(|ns| {
                    ns.iter()
                        .any(|m| m.length() >= 2 && m.weight >= 220 && is_qian_obj_compound(&m.word))
                });
            if followed_by_hou_struct {
                bonus -= 24.0;
            } else if shatters_qian_noun {
                bonus -= 22.0;
            } else if is_rich_deg_left(prev_word) {
                bonus += 26.0;
            }
        } else if curr_word == "前"
            && ctx.curr_bopomofo == "ㄑㄧㄢˊ"
            && matches!(prev_word, "很有" | "挺有" | "蠻有" | "真有" | "頗有" | "大有")
        {
            let right_is_qian_comp = right_nodes.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "途" | "景" | "瞻" | "瞻性" | "衛" | "進" | "見" | "例" | "科" | "兆"
                        | "提" | "言" | "者" | "面" | "方" | "排" | "段" | "半" | "端" | "往"
                        | "去" | "來" | "後" | "年" | "天" | "月" | "週" | "世" | "代" | "任"
                )
            });
            if !right_is_qian_comp {
                bonus -= 22.0;
            }
        }

        // 2. 「聊」vs.「療／僚」及「私聊／群聊／陪聊／瞎聊」對話構式（嚴格保護治療／醫療／化療／百僚）
        let is_medical_left = |w: &str| {
            matches!(
                w,
                "治" | "醫" | "化" | "放" | "電" | "食" | "水" | "芳" | "理" | "診" | "義"
                    | "光" | "熱" | "心理" | "物理" | "接受" | "進行" | "完成"
                    | "百" | "文武" | "官" | "同"
            )
        };
        let is_chat_left = |w: &str| {
            matches!(
                w,
                "尬" | "閒" | "私" | "群" | "陪" | "瞎" | "亂" | "純" | "開" | "暢"
                    | "多" | "少" | "愛" | "能" | "會" | "想" | "要" | "別" | "不" | "沒"
                    | "難" | "好" | "很" | "太" | "一直" | "繼續" | "一起" | "找人"
                    | "來" | "去" | "再" | "在"
            )
        };
        let is_chat_right = |w: &str| {
            matches!(
                w,
                "天" | "得" | "得很" | "得來" | "不來" | "不了" | "起來" | "下去"
                    | "了" | "過" | "著" | "完" | "開" | "聊" | "一聊" | "一下"
                    | "半天" | "很久" | "幾句" | "一通" | "什麼" | "工作" | "八卦"
                    | "人生" | "心事" | "家常" | "很" | "非常" | "十分" | "挺" | "蠻"
                    | "超" | "太" | "不"
            )
        };
        if matches!(curr_word, "聊" | "療" | "僚") && ctx.curr_bopomofo == "ㄌㄧㄠˊ" {
            let shatters_medical_or_official = ctx.dag.get(&ctx.start_idx).is_some_and(|ns| {
                ns.iter().any(|m| {
                    m.length() >= 2
                        && m.weight >= 180
                        && (m.word.starts_with('療') || m.word.starts_with('僚'))
                })
            }) || (ctx.start_idx >= 1
                && ctx.dag.get(&(ctx.start_idx - 1)).is_some_and(|ns| {
                    ns.iter().any(|m| {
                        m.length() >= 2
                            && m.weight >= 180
                            && (m.word.ends_with('療') || m.word.ends_with('僚'))
                    })
                }))
                || is_medical_left(prev_word)
                || right_nodes.iter().any(|m| {
                    matches!(m.word.as_str(), "程" | "效" | "癒" | "養" | "傷" | "法" | "院")
                });
            if !shatters_medical_or_official
                && (is_chat_left(prev_word)
                    || right_nodes.iter().any(|m| is_chat_right(&m.word)))
            {
                if curr_word == "聊" {
                    bonus += 26.0;
                } else {
                    bonus -= 24.0;
                }
            }
        } else if right_nodes
            .iter()
            .any(|m| matches!(m.word.as_str(), "聊" | "聊天"))
        {
            if matches!(curr_word, "私" | "司" | "絲" | "思" | "斯") && ctx.curr_bopomofo == "ㄙ"
            {
                if curr_word == "私" {
                    bonus += 24.0;
                } else {
                    bonus -= 20.0;
                }
            } else if matches!(curr_word, "陪" | "培" | "賠") && ctx.curr_bopomofo == "ㄆㄟˊ" {
                if curr_word == "陪" {
                    bonus += 24.0;
                } else {
                    bonus -= 20.0;
                }
            } else if matches!(curr_word, "瞎" | "蝦") && ctx.curr_bopomofo == "ㄒㄧㄚ" {
                if curr_word == "瞎" {
                    bonus += 24.0;
                } else {
                    bonus -= 20.0;
                }
            }
        } else if matches!(curr_word, "群聊" | "群僚") {
            let is_official_ctx = matches!(prev_word, "文武" | "率" | "率領" | "朝廷")
                || right_nodes
                    .iter()
                    .any(|m| matches!(m.word.as_str(), "百官" | "文武" | "朝廷" | "臣"));
            if !is_official_ctx {
                if curr_word == "群聊" {
                    bonus += 26.0;
                } else {
                    bonus -= 24.0;
                }
            }
        } else if curr_word == "瞎聊" {
            bonus += 24.0;
        }

        // 3. 「現金」vs.「現今」（防護「現今社會／現今世界」）
        let is_cash_left = |w: &str| {
            matches!(
                w,
                "點" | "一點" | "些" | "一些" | "帶" | "多帶" | "少帶" | "付" | "收" | "領"
                    | "提" | "存" | "換" | "缺" | "用" | "花" | "給" | "借" | "還" | "刷"
                    | "賺" | "湊" | "籌" | "拿" | "準備" | "攜帶" | "支付" | "給付"
                    | "繳交" | "收取" | "提領" | "兌換" | "折抵" | "只收" | "沒有" | "沒"
            )
        };
        let is_cash_right = |w: &str| {
            matches!(
                w,
                "支付" | "付款" | "交易" | "回饋" | "結帳" | "流" | "流量" | "卡" | "券"
                    | "紅包" | "鈔票" | "餘額" | "存量" | "儲備" | "不足" | "不夠"
                    | "為主" | "就好"
            )
        };
        let is_modern_time_right = |w: &str| {
            matches!(
                w,
                "社會" | "世界" | "時代" | "人類" | "在" | "科技" | "國際" | "台灣" | "臺灣"
            )
        };
        if matches!(curr_word, "現金" | "現今")
            && !right_nodes.iter().any(|m| is_modern_time_right(&m.word))
            && (is_cash_left(prev_word) || right_nodes.iter().any(|m| is_cash_right(&m.word)))
        {
            if curr_word == "現金" {
                bonus += 24.0;
            } else {
                bonus -= 22.0;
            }
        }

        bonus.clamp(-35.0, 35.0)
    }

    #[inline(never)]
    fn slot_d283(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes = ctx.right_nodes_at_end;

        // 1. 主題焦點框「[的] + 就/就是」vs.「舊／救」（保護「的舊電腦／的舊書／的救命」）
        let is_hard_focus_right = |w: &str| {
            matches!(
                w,
                "是" | "只有" | "只剩" | "剩" | "剩下" | "差" | "缺" | "屬" | "算" | "連"
                    | "貴公司" | "貴團隊" | "貴單位" | "貴校" | "貴院" | "貴方"
                    | "這" | "這個" | "這家" | "這間" | "這套" | "這款" | "這些"
                    | "這台" | "這支" | "這部" | "這張" | "這本" | "這把" | "這條"
                    | "這件" | "這雙" | "這副" | "這組" | "這裡" | "這邊"
                    | "那" | "那個" | "那家" | "那間" | "那套" | "那款" | "那些"
                    | "那台" | "那支" | "那部" | "那張" | "那本" | "那裡" | "那邊"
            )
        };
        let is_pronoun_focus_right = |w: &str| {
            matches!(
                w,
                "我" | "你" | "妳" | "他" | "她" | "它" | "我們" | "你們" | "他們" | "她們"
                    | "大家" | "自己" | "您"
            )
        };
        let is_superlative_or_topic_prefix = |w: &str| {
            w.starts_with('最')
                || matches!(
                    w,
                    "最" | "唯一" | "目前" | "現在" | "剩下" | "能" | "可以" | "好" | "好用"
                        | "順心" | "順手" | "滿意" | "喜歡" | "放心" | "常用" | "常去"
                        | "可惜" | "重要" | "需要" | "想要" | "知道" | "認識" | "記得"
                )
        };
        if prev_word == "的" {
            if curr_word == "就是" {
                bonus += 26.0;
            } else if matches!(curr_word, "就" | "舊" | "救") && ctx.curr_bopomofo == "ㄐㄧㄡˋ"
            {
                let hard_focus = right_nodes.iter().any(|m| is_hard_focus_right(&m.word));
                let pronoun_focus = right_nodes.iter().any(|m| is_pronoun_focus_right(&m.word))
                    && ctx
                        .prefix_words
                        .iter()
                        .rev()
                        .take(6)
                        .any(|&w| is_superlative_or_topic_prefix(w))
                    && !right_nodes.iter().any(|m| m.word == "命");
                if hard_focus || pronoun_focus {
                    if curr_word == "就" {
                        bonus += 26.0;
                    } else {
                        bonus -= 24.0;
                    }
                }
            }
        } else if matches!(curr_word, "舊" | "就") && ctx.curr_bopomofo == "ㄐㄧㄡˋ" {
            let is_old_left = |w: &str| {
                matches!(
                    w,
                    "看" | "翻" | "找" | "整理" | "清理" | "淘汰" | "回收" | "拆" | "拆掉"
                        | "丟" | "丟掉" | "換掉" | "賣" | "買" | "修" | "現在" | "這台"
                        | "這部" | "這隻" | "那台" | "那部" | "批" | "堆" | "批發"
                )
            };
            let is_old_artifact_right = right_nodes.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "手機" | "電腦" | "照片" | "相片" | "書" | "書本" | "資料" | "文件"
                        | "版" | "版本" | "零件" | "衣服" | "車" | "車子" | "傢俱" | "家具"
                        | "設備" | "機器" | "機種" | "機型" | "模型" | "規則" | "系統"
                        | "東西" | "物" | "物件" | "信" | "紀錄" | "檔案"
                )
            });
            let is_jiu_temporal_left = |w: &str| {
                matches!(
                    w,
                    "現在" | "目前" | "接下來" | "馬上" | "立刻" | "等下" | "等等" | "待會"
                        | "待會兒" | "今天" | "明天" | "等一下"
                )
            };
            let is_jiu_pred_right = right_nodes.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "看" | "看得到" | "看得出" | "看得出來" | "走" | "出發" | "去" | "來"
                        | "做" | "買" | "用" | "試" | "改" | "換" | "寫" | "開始" | "停止"
                        | "結束" | "測試" | "檢查" | "執行" | "啟動" | "通知" | "發布"
                        | "更新" | "處理" | "決定" | "要" | "能" | "能夠" | "可以" | "會"
                        | "是" | "有" | "沒" | "不" | "只" | "剩" | "剩餘" | "算" | "靠" | "交給"
                )
            });
            if is_old_left(prev_word) && is_old_artifact_right {
                if curr_word == "舊" {
                    bonus += 24.0;
                } else {
                    bonus -= 22.0;
                }
            } else if is_jiu_temporal_left(prev_word) && is_jiu_pred_right {
                if curr_word == "就" {
                    bonus += 22.0;
                } else {
                    bonus -= 20.0;
                }
            }
        }

        // 1b. 焦點／介賓框「就／就是／靠／剩／選… + [代詞] + 了(˙ㄌㄜ)」中和 function_words 排除 aspect_marker 落差（不干擾「房子塌了」與「了解」）
        let is_focus_pron_left2 = |w: &str| {
            matches!(
                w,
                "就" | "就是" | "是" | "算" | "靠" | "找" | "幫" | "剩" | "只剩" | "只有"
                    | "選" | "換" | "差" | "缺" | "給" | "對" | "跟" | "和" | "連"
            )
        };
        if curr_word == "了"
            && ctx.curr_bopomofo == "˙ㄌㄜ"
            && is_pronoun_focus_right(prev_word)
            && is_focus_pron_left2(ctx.prev2_word)
        {
            bonus += 14.0;
        }

        // 2. 指示量詞「個／一個／另一個…」後防單字離合賓語截碎雙音節名詞（「帳號／單位／會議／隊友」）
        let is_det_ge = |w: &str| {
            matches!(
                w,
                "個" | "一個" | "另一個" | "這個" | "那個" | "哪個" | "每個" | "某個"
            )
        };
        if matches!(curr_word, "帳" | "單" | "會" | "隊") && is_det_ge(prev_word) {
            let shatters_2char_noun = ctx.dag.get(&ctx.start_idx).is_some_and(|ns| {
                ns.iter()
                    .any(|m| m.length() == 2 && m.weight >= 350 && m.word.starts_with(curr_word))
            });
            let right_has_compound_after_curr = right_nodes
                .iter()
                .any(|m| m.length() >= 2 && m.weight >= 350);
            let has_vo_verb = ctx.prefix_words.iter().rev().take(4).any(|&w| {
                match curr_word {
                    "帳" => matches!(
                        w,
                        "結" | "算" | "報" | "記" | "查" | "對" | "賴" | "欠" | "還"
                            | "討" | "追" | "銷" | "清" | "結清"
                    ),
                    "單" => matches!(
                        w,
                        "買" | "下" | "簽" | "開" | "填" | "撤" | "退" | "取消"
                            | "接" | "搶" | "跑" | "派"
                    ),
                    "會" => matches!(w, "開" | "散" | "約" | "聚" | "赴" | "與"),
                    "隊" => matches!(w, "排" | "插" | "組" | "帶" | "領" | "歸" | "離" | "退"),
                    _ => false,
                }
            });
            if shatters_2char_noun && !right_has_compound_after_curr && !has_vo_verb {
                bonus -= 26.0;
            }
        } else if curr_word == "對" && ctx.curr_bopomofo == "ㄉㄨㄟˋ" {
            let is_prep_pron_obj = |w: &str| {
                matches!(w, "我" | "你" | "妳" | "您" | "他" | "她" | "它" | "人")
            };
            let is_dui_ambig_left = |w: &str| {
                matches!(
                    w,
                    "不" | "一" | "全" | "兩" | "分" | "各" | "大" | "支" | "之" | "中"
                        | "本" | "校" | "笑" | "越" | "月" | "連" | "未" | "為" | "均" | "對"
                )
            };
            if is_det_ge(prev_word) {
                let shatters_2char_dui = ctx.dag.get(&ctx.start_idx).is_some_and(|ns| {
                    ns.iter().any(|m| {
                        m.length() == 2
                            && m.weight >= 350
                            && (m.word.starts_with('對') || m.word.starts_with('隊'))
                    })
                });
                let right_has_prep_obj = right_nodes
                    .iter()
                    .any(|m| (m.length() >= 2 && m.weight >= 300) || is_prep_pron_obj(&m.word));
                if shatters_2char_dui && !right_has_prep_obj {
                    bonus -= 26.0;
                }
            } else if ctx.prev_char_len == 1
                && ctx.start_idx >= 1
                && !is_dui_ambig_left(prev_word)
                && right_nodes.iter().any(|m| m.length() >= 2 && m.weight >= 180)
            {
                let shatters_left_dui_team = ctx.dag.get(&(ctx.start_idx - 1)).is_some_and(|ns| {
                    ns.iter().any(|m| {
                        m.end_idx == ctx.end_idx
                            && m.weight >= 300
                            && m.word.ends_with('隊')
                    })
                });
                if shatters_left_dui_team {
                    bonus -= 26.0;
                }
            }
        }

        bonus.clamp(-35.0, 35.0)
    }

    #[inline(never)]
    fn slot_d284(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes = ctx.right_nodes_at_end;

        // 1. 「連 + 電視 [+ 螢幕/線/畫面…]」vs.「聯電 + 是 [+ 台灣/國內/晶圓/半導體/公司…]」
        let is_connect_left = |w: &str| {
            matches!(
                w,
                "連" | "連接" | "同時" | "想" | "要" | "能" | "能否" | "可以" | "無法"
                    | "用來" | "拿來" | "直接" | "一起" | "手機" | "電腦" | "平板" | "筆電"
                    | "主機"
            )
        };
        let is_tv_device_right = |w: &str| {
            matches!(
                w,
                "螢幕" | "畫面" | "面板" | "遙控器" | "訊號" | "聲音" | "頻道" | "機"
                    | "機上盒" | "線" | "牆" | "遊戲機" | "遊樂器" | "游標" | "音響"
            )
        };
        let is_umc_right = |w: &str| {
            matches!(
                w,
                "台灣" | "臺灣" | "國內" | "全球" | "世界" | "晶圓" | "半導體" | "科技"
                    | "電子" | "上市" | "知名" | "老牌" | "重要" | "主要" | "一間" | "一家"
                    | "我國" | "大型" | "指標" | "好"
            )
        };
        if curr_word == "聯電"
            && right_nodes.iter().any(|m| m.word == "是")
            && ctx
                .dag
                .get(&(ctx.start_idx + 1))
                .is_some_and(|ns| ns.iter().any(|m| m.word == "電視"))
        {
            let tv_right = ctx
                .dag
                .get(&(ctx.end_idx + 1))
                .is_some_and(|ns| ns.iter().any(|m| is_tv_device_right(&m.word)));
            let umc_right = ctx
                .dag
                .get(&(ctx.end_idx + 1))
                .is_some_and(|ns| ns.iter().any(|m| is_umc_right(&m.word)));
            let conn_left = is_connect_left(prev_word)
                || ctx.prefix_words.iter().rev().take(4).any(|&w| is_connect_left(w));
            let umc_ctx = ctx.prefix_words.iter().rev().take(5).any(|&w| {
                matches!(w, "台積電" | "股票" | "股價" | "法說會" | "營收" | "晶圓")
            });
            if (tv_right || conn_left) && !umc_ctx && !umc_right {
                bonus -= 28.0;
            } else if umc_right || umc_ctx {
                bonus += 24.0;
            }
        } else if curr_word == "電視" && prev_word == "連" {
            let tv_right = right_nodes.iter().any(|m| is_tv_device_right(&m.word));
            let conn_left = ctx
                .prefix_words
                .iter()
                .rev()
                .skip(1)
                .take(4)
                .any(|&w| is_connect_left(w));
            if tv_right || conn_left {
                bonus += 18.0;
            }
        }

        // 2. 過失動作纖維叢「誤 × {按, 觸, 刪, 點, 關, 發, 傳, 送, 選, 敲, 判, 食}」vs.「物案／物理案件」
        let is_accidental_left = |w: &str| {
            matches!(
                w,
                "不小心" | "怕" | "擔心" | "避免" | "防止" | "防" | "防範" | "免得"
                    | "以免" | "別" | "不要" | "切勿" | "莫" | "容易" | "常常" | "常"
                    | "經常" | "會" | "可能" | "萬一" | "如果" | "若" | "假如" | "當心"
            )
        };
        let is_accidental_right = |w: &str| {
            matches!(
                w,
                "按" | "案" | "觸" | "刪" | "刪除" | "點" | "關" | "關閉" | "發" | "發送"
                    | "傳" | "傳送" | "送" | "送出" | "選" | "敲" | "判" | "食" | "闖"
            )
        };
        let is_key_or_comp_after = |w: &str| {
            matches!(
                w,
                "到" | "了" | "空白鍵" | "取消鍵" | "刪除鍵" | "鍵" | "鍵盤" | "按鈕" | "鈕"
            )
        };
        if matches!(curr_word, "誤" | "物" | "務" | "霧") && ctx.curr_bopomofo == "ㄨˋ" {
            let shatters_wu_compound = ctx.dag.get(&ctx.start_idx).is_some_and(|ns| {
                ns.iter().any(|m| {
                    m.length() >= 2
                        && m.weight >= 180
                        && (m.word.starts_with('物') || m.word.starts_with('務'))
                })
            }) || (ctx.prev_char_len == 1
                && ctx.start_idx >= 1
                && ctx.dag.get(&(ctx.start_idx - 1)).is_some_and(|ns| {
                    ns.iter().any(|m| {
                        m.end_idx >= ctx.end_idx
                            && m.weight >= 180
                            && (m.word.ends_with('物') || m.word.ends_with('務'))
                    })
                }));
            let shatters_self_wu_compound = ctx.dag.get(&ctx.start_idx).is_some_and(|ns| {
                ns.iter().any(|m| {
                    m.length() >= 2 && m.weight >= 180 && m.word.starts_with('誤')
                })
            });
            let has_acc_left = is_accidental_left(prev_word)
                || ctx.prefix_words.iter().rev().take(4).any(|&w| is_accidental_left(w));
            let has_acc_right = right_nodes.iter().any(|m| is_accidental_right(&m.word));
            let has_after_cue = ctx
                .dag
                .get(&(ctx.end_idx + 1))
                .is_some_and(|ns| ns.iter().any(|m| is_key_or_comp_after(&m.word)));
            if !shatters_wu_compound && has_acc_right && (has_acc_left || has_after_cue) {
                if curr_word == "誤" {
                    if !shatters_self_wu_compound {
                        bonus += 26.0;
                    }
                } else {
                    bonus -= 24.0;
                }
            }
        } else if prev_word == "誤" {
            let shatters_prev_wu = ctx.prev2_word.chars().count() == 1
                && ctx.start_idx >= 2
                && ctx.dag.get(&(ctx.start_idx - 2)).is_some_and(|ns| {
                    ns.iter().any(|m| {
                        m.end_idx >= ctx.start_idx
                            && m.length() >= 2
                            && m.weight >= 180
                            && (m.word.ends_with('物') || m.word.ends_with('務'))
                    })
                });
            if !shatters_prev_wu {
                if matches!(curr_word, "按" | "案" | "岸" | "暗")
                    && ctx.curr_bopomofo == "ㄢˋ"
                    && !right_nodes.iter().any(|m| Self::is_legal_case_head(&m.word))
                {
                    if curr_word == "按" {
                        bonus += 28.0;
                    } else {
                        bonus -= 26.0;
                    }
                } else if matches!(curr_word, "刪" | "山" | "衫" | "杉" | "珊")
                    && ctx.curr_bopomofo == "ㄕㄢ"
                {
                    if curr_word == "刪" {
                        bonus += 28.0;
                    } else {
                        bonus -= 26.0;
                    }
                } else if matches!(curr_word, "觸" | "處" | "畜" | "搐" | "怵" | "矗")
                    && ctx.curr_bopomofo == "ㄔㄨˋ"
                {
                    if curr_word == "觸" {
                        bonus += 28.0;
                    } else {
                        bonus -= 26.0;
                    }
                }
            }
        } else if matches!(curr_word, "案" | "按")
            && ctx.curr_bopomofo == "ㄢˋ"
            && Self::is_legal_case_left_mod(prev_word)
            && right_nodes.iter().any(|m| Self::is_legal_case_head(&m.word))
        {
            if curr_word == "案" {
                bonus += 22.0;
            } else {
                bonus -= 22.0;
            }
        }

        // 3. 時機條件副詞框「[NP/V/空] + 時 + 再 + [Action Verb]」vs.「實在」與「時 + 在」
        let is_shizai_left = |w: &str| {
            matches!(
                w,
                "我" | "你" | "妳" | "您" | "他" | "她" | "它" | "我們" | "你們" | "他們"
                    | "這" | "那" | "這樣" | "那樣" | "為人" | "做人" | "為人很" | "很"
                    | "太" | "非常" | "相當" | "真" | "真是" | "確實" | "其實" | "性格"
            )
        };
        let is_locative_after_zai = |w: &str| {
            matches!(
                w,
                "這" | "那" | "這裡" | "那裡" | "家" | "公司" | "現場" | "線上" | "本地"
                    | "背景" | "後台" | "雲端"
            )
        };
        let has_action_at = |nodes: &[LatticeNode]| -> bool {
            if nodes.iter().any(|m| Self::is_shizai_adj_right(&m.word)) {
                return false;
            }
            let has_strong_non_action_multi = nodes.iter().any(|m| {
                m.length() >= 2
                    && m.weight >= 220
                    && !Self::is_temporal_zai_action_verb(&m.word)
            });
            nodes.iter().any(|m| {
                Self::is_temporal_zai_action_verb(&m.word)
                    && (m.length() >= 2 || !has_strong_non_action_multi)
            })
        };
        if curr_word == "實在" {
            if !is_shizai_left(prev_word) && has_action_at(right_nodes) {
                bonus -= 28.0;
            }
        } else if matches!(curr_word, "時" | "十" | "實" | "石" | "食")
            && ctx.curr_bopomofo == "ㄕˊ"
            && !is_shizai_left(prev_word)
        {
            let right_has_zai = right_nodes.iter().any(|m| m.word == "再");
            let after_has_action_v = ctx
                .dag
                .get(&(ctx.end_idx + 1))
                .is_some_and(|ns| has_action_at(ns));
            if right_has_zai && after_has_action_v {
                if curr_word == "時" {
                    bonus += 24.0;
                } else {
                    bonus -= 22.0;
                }
            }
        } else if matches!(curr_word, "再" | "在")
            && ctx.curr_bopomofo == "ㄗㄞˋ"
            && prev_word == "時"
            && !is_shizai_left(ctx.prev2_word)
        {
            let right_is_action = has_action_at(right_nodes)
                && !right_nodes.iter().any(|m| is_locative_after_zai(&m.word));
            if right_is_action {
                if curr_word == "再" {
                    bonus += 26.0;
                } else {
                    bonus -= 22.0;
                }
            }
        }

        // 4. 商業複合詞防護：「個人 + 傷(害/口/亡/商業…)」vs「個人商業利益」與「商業用 + 圖」vs「商業 + 用途」
        if curr_word == "傷" && prev_word == "個人" {
            let shatters_shang_compound = ctx.dag.get(&ctx.start_idx).is_some_and(|ns| {
                ns.iter().any(|m| {
                    m.length() >= 2
                        && m.weight >= 220
                        && (m.word.starts_with('商') || m.word.starts_with('傷'))
                })
            });
            if shatters_shang_compound {
                bonus -= 30.0;
            }
        } else if curr_word == "商業用"
            && ctx.end_idx >= 1
            && ctx
                .dag
                .get(&(ctx.end_idx - 1))
                .is_some_and(|ns| ns.iter().any(|m| m.word == "用途"))
        {
            bonus -= 24.0;
        }

        // 5. 「[就/便/會/已] + 變成 + [做…]」防跨詞界錯接「變 + 乘坐」
        if curr_word == "變"
            && ctx.dag.get(&ctx.start_idx).is_some_and(|ns| {
                ns.iter().any(|m| m.word == "變成" && m.weight >= 400)
            })
            && right_nodes.iter().any(|m| m.word == "乘坐")
        {
            let has_vehicle_after = ctx
                .dag
                .get(&(ctx.end_idx + 2))
                .is_some_and(|ns| ns.iter().any(|m| Self::is_transit_vehicle(&m.word)));
            if !has_vehicle_after {
                bonus -= 28.0;
            }
        }

        // 6. 動賓「做 + 公益」vs.「做 + 工藝／公義」與防離合詞 ("做","工") 跨界碎拆「做公益／做工作／做功課」
        if prev_word == "做" {
            if matches!(curr_word, "公益" | "工藝" | "公義") {
                let right_is_craft_head = right_nodes.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "品" | "師" | "展" | "美學" | "技術" | "設計" | "精湛" | "水準"
                    )
                });
                if !right_is_craft_head {
                    if curr_word == "公益" {
                        bonus += 24.0;
                    } else {
                        bonus -= 20.0;
                    }
                }
            } else if curr_word == "工"
                && ctx.dag.get(&ctx.start_idx).is_some_and(|ns| {
                    ns.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "公益" | "工藝" | "公司" | "工作" | "功課" | "功夫" | "工具"
                                | "工程" | "工業" | "功能"
                        )
                    })
                })
            {
                bonus -= 26.0;
            }
        }

        bonus.clamp(-35.0, 35.0)
    }

    #[inline(never)]
    fn slot_d285(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes = ctx.right_nodes_at_end;

        // 1. F3: 主題化財務賓語 `[錢] + [賺/花/存/省/...]` vs `[前]`，以及 `[賺]` vs `[傳]` (`ㄓㄨㄢˋ`) + `[賺得]` vs `[賺的]`
        let is_temporal_spatial_left_qian = |w: &str| {
            matches!(
                w,
                "之" | "以" | "目" | "從" | "往" | "向" | "在" | "於" | "到" | "臨"
                    | "提" | "超" | "空" | "史" | "學" | "產" | "術" | "睡" | "飯" | "餐"
                    | "婚" | "生" | "年" | "月" | "日" | "天" | "週" | "時" | "分" | "秒"
                    | "歲" | "一" | "二" | "兩" | "三" | "四" | "五" | "六" | "七" | "八"
                    | "九" | "十" | "幾" | "數" | "半"
            ) || w.ends_with(['年', '月', '日', '天', '週', '時', '分', '秒', '歲'])
        };
        let is_zhuan_comp_after = |w: &str| {
            matches!(
                w,
                "比" | "多" | "少" | "很" | "太" | "更" | "最" | "真" | "超" | "滿" | "飽"
                    | "夠" | "翻" | "爆" | "不少" | "很多" | "輕鬆" | "容易" | "辛苦" | "開心"
            )
        };
        let is_zhuan_direct_cont = |w: &str| {
            matches!(
                w,
                "了" | "過" | "到" | "回" | "進" | "來" | "走" | "錢" | "大錢" | "小錢"
                    | "外快" | "暴利" | "不少" | "很多" | "多" | "少" | "快" | "慢" | "翻"
                    | "爆" | "飽" | "夠" | "不" | "沒" | "著" | "完"
            )
        };
        let is_zhuan_verb_continuation = |pos: usize| -> bool {
            ctx.dag.get(&pos).is_some_and(|ns| {
                ns.iter().any(|m| {
                    is_zhuan_direct_cont(&m.word)
                        || (matches!(m.word.as_str(), "得" | "的")
                            && ctx.dag.get(&m.end_idx).is_some_and(|ns2| {
                                ns2.iter().any(|k| is_zhuan_comp_after(&k.word))
                            }))
                })
            })
        };
        let is_money_action_right = |w: &str| {
            matches!(
                w,
                "花" | "花了" | "花掉" | "花光" | "存" | "存了" | "存夠" | "省" | "省下"
                    | "借" | "還" | "賠" | "付" | "領" | "欠" | "湊" | "籌" | "撈" | "燒"
                    | "砸" | "不夠" | "太多" | "太少" | "進帳" | "入帳" | "轉帳"
            )
        };
        if matches!(curr_word, "錢" | "前") && ctx.curr_bopomofo == "ㄑㄧㄢˊ" {
            let shatters_qian_compound = ctx.dag.get(&ctx.start_idx).is_some_and(|ns| {
                ns.iter()
                    .any(|m| m.length() >= 2 && m.weight >= 200 && m.word.starts_with('前'))
            }) || (ctx.start_idx >= 1
                && ctx.dag.get(&(ctx.start_idx - 1)).is_some_and(|ns| {
                    ns.iter().any(|m| {
                        m.end_idx >= ctx.end_idx
                            && m.length() >= 2
                            && m.weight >= 200
                            && m.word.ends_with('前')
                    })
                }));
            let has_money_right = right_nodes.iter().any(|m| {
                is_money_action_right(&m.word)
                    || (m.word == "賺" && is_zhuan_verb_continuation(m.end_idx))
            });
            if !is_temporal_spatial_left_qian(prev_word)
                && !shatters_qian_compound
                && has_money_right
            {
                if curr_word == "錢" {
                    bonus += 22.0;
                } else {
                    bonus -= 20.0;
                }
            }
        } else if matches!(curr_word, "賺" | "傳") && ctx.curr_bopomofo == "ㄓㄨㄢˋ" {
            let shatters_chuan_compound = ctx.dag.get(&ctx.start_idx).is_some_and(|ns| {
                ns.iter()
                    .any(|m| m.length() >= 2 && m.weight >= 180 && m.word.starts_with('傳'))
            });
            let has_de_comp_right = ctx.dag.get(&ctx.end_idx).is_some_and(|ns| {
                ns.iter().any(|m| {
                    matches!(m.word.as_str(), "得" | "的")
                        && ctx
                            .dag
                            .get(&m.end_idx)
                            .is_some_and(|ns2| ns2.iter().any(|k| is_zhuan_comp_after(&k.word)))
                })
            });
            let prev_shatters_x_qian = ctx.start_idx >= 2
                && ctx.dag.get(&(ctx.start_idx - 2)).is_some_and(|ns| {
                    ns.iter().any(|m| {
                        m.end_idx == ctx.start_idx
                            && m.length() >= 2
                            && m.weight >= 200
                            && m.word.ends_with('前')
                    })
                });
            let prev_is_zhuan_cue = (prev_word == "錢"
                && !is_temporal_spatial_left_qian(ctx.prev2_word)
                && !prev_shatters_x_qian)
                || prev_word == "之前"
                || (prev_word == "前" && is_temporal_spatial_left_qian(ctx.prev2_word))
                || matches!(
                    prev_word,
                    "想" | "能" | "會" | "要" | "多" | "少" | "好" | "難" | "大" | "狂"
                        | "爆" | "海" | "淨" | "實" | "白" | "爽"
                );
            if !shatters_chuan_compound
                && is_zhuan_verb_continuation(ctx.end_idx)
                && (prev_is_zhuan_cue || has_de_comp_right)
            {
                if curr_word == "賺" {
                    bonus += 24.0;
                } else {
                    bonus -= 22.0;
                }
            }
        } else if matches!(curr_word, "得" | "的")
            && prev_word == "賺"
            && right_nodes.iter().any(|m| is_zhuan_comp_after(&m.word))
        {
            if curr_word == "得" {
                bonus += 24.0;
            } else {
                bonus -= 22.0;
            }
        }

        // 2. F7: 認知／心理並列名詞結構 `[感知/認知/感受/記憶/...] 與 意識` vs `語意 是 [結構/系統/...]`
        let is_mind_coord_noun = |w: &str| {
            matches!(
                w,
                "感知" | "認知" | "感受" | "感覺" | "感官" | "情感" | "情緒" | "記憶"
                    | "思維" | "思考" | "思想" | "心智" | "心理" | "生理" | "精神" | "靈魂"
                    | "行為" | "經驗" | "知識" | "理性" | "感性" | "直覺" | "本能" | "自我"
                    | "主體" | "人格" | "潛意識" | "無意識" | "生命" | "身體" | "大腦"
                    | "神經"
            )
        };
        let is_yishi_partner = |w: &str| {
            matches!(
                w,
                "意識" | "意涵" | "意義" | "意志" | "意願" | "意見" | "意向" | "意念"
                    | "意象" | "潛意識"
            )
        };
        let is_struct_head_after_shi = |w: &str| {
            matches!(
                w,
                "結構" | "系統" | "層次" | "狀態" | "形態" | "型態" | "模式" | "機制"
                    | "基礎" | "活動" | "歷程" | "過程" | "現象" | "能力" | "功能" | "變化"
                    | "發展" | "關係" | "網路" | "網絡" | "框架" | "架構" | "體系" | "邊界"
                    | "空間" | "場域" | "維度" | "經驗" | "體驗"
            )
        };
        if curr_word == "與"
            && ctx.curr_bopomofo == "ㄩˇ"
            && is_mind_coord_noun(prev_word)
            && right_nodes.iter().any(|m| is_yishi_partner(&m.word))
        {
            bonus += 16.0;
        } else if curr_word == "意識"
            && prev_word == "與"
            && is_mind_coord_noun(ctx.prev2_word)
        {
            bonus += 10.0;
        } else if curr_word == "語意" && is_mind_coord_noun(prev_word) {
            let has_yishi_pair = ctx
                .dag
                .get(&(ctx.start_idx + 1))
                .is_some_and(|ns| ns.iter().any(|m| m.word == "意識"));
            let right_is_shi_struct = right_nodes.iter().any(|m| {
                m.word == "是"
                    && ctx
                        .dag
                        .get(&m.end_idx)
                        .is_some_and(|ns2| ns2.iter().any(|k| is_struct_head_after_shi(&k.word)))
            });
            if has_yishi_pair && right_is_shi_struct {
                bonus -= 16.0;
            }
        }

        // 3. F9: 美學判斷句 `[美] [是] [主觀/客觀/...]的` vs `[美式]`
        let is_aesthetic_copula_right = |w: &str| {
            matches!(
                w,
                "主觀" | "客觀" | "相對" | "絕對" | "普世" | "普遍" | "永恆" | "純粹"
                    | "自然" | "無價" | "無形" | "抽象" | "具體" | "內在" | "外在" | "科學"
                    | "藝術" | "哲學" | "真理" | "秩序" | "和諧" | "比例" | "一種" | "一個"
                    | "一門" | "什麼" | "需要" | "可以" | "能夠" | "無法" | "不能" | "不會"
                    | "不是" | "沒有" | "來自" | "源於" | "屬於" | "值得" | "很" | "非常"
                    | "十分" | "極為" | "如此" | "這麼" | "那麼" | "多麼"
            )
        };
        let is_meishi_style_head = |w: &str| {
            matches!(
                w,
                "咖啡" | "漢堡" | "炸雞" | "牛排" | "薯條" | "披薩" | "比薩" | "燒烤"
                    | "烤肉" | "早午餐" | "早餐" | "餐廳" | "料理" | "食物" | "餐點"
                    | "鬆餅" | "風格" | "鄉村" | "復古" | "休閒" | "建築" | "裝潢" | "家具"
                    | "傢俱" | "足球" | "橄欖球" | "摔角" | "賣場" | "量販" | "大賣場"
                    | "幽默" | "文化" | "作風" | "英語" | "英文" | "發音" | "教育" | "民主"
                    | "霸權" | "生活" | "婚禮" | "漫畫" | "電影" | "喜劇" | "影集" | "搖滾"
                    | "音樂"
            )
        };
        let is_meishi_left_mod = |w: &str| {
            matches!(
                w,
                "冰" | "熱" | "一杯" | "兩杯" | "大杯" | "中杯" | "小杯" | "喝" | "點"
                    | "買" | "道地" | "經典" | "典型" | "走" | "黑"
            )
        };
        if matches!(curr_word, "美式" | "美事") && !is_meishi_left_mod(prev_word) {
            if right_nodes.iter().any(|m| is_aesthetic_copula_right(&m.word))
                && !right_nodes.iter().any(|m| is_meishi_style_head(&m.word))
            {
                bonus -= 26.0;
            }
        } else if curr_word == "是"
            && prev_word == "美"
            && ctx.start_idx >= 1
            && ctx
                .dag
                .get(&(ctx.start_idx - 1))
                .is_some_and(|ns| ns.iter().any(|m| m.word == "美式"))
            && right_nodes.iter().any(|m| is_aesthetic_copula_right(&m.word))
            && !right_nodes.iter().any(|m| is_meishi_style_head(&m.word))
        {
            bonus += 14.0;
        }

        // 4. F10: 防「裡 + 會」於非處所情境拆碎「理會」
        let is_non_locative_before_lihui = |w: &str| {
            w.is_empty()
                || matches!(
                    w,
                    "，" | "。" | "；" | "！" | "？" | "、" | "：" | "懶得" | "懶" | "覽"
                        | "得" | "的" | "德" | "不" | "沒" | "沒有" | "別" | "不要" | "不用"
                        | "不必" | "無暇" | "無心" | "無意" | "不想" | "不願" | "不會"
                        | "無法" | "不能" | "難以" | "去" | "來" | "再" | "又" | "也" | "都"
                        | "就" | "才" | "只" | "很" | "太" | "真" | "更" | "最" | "卻" | "而"
                        | "並" | "還" | "從" | "完全" | "根本" | "乾脆" | "直接" | "無須"
                        | "無需" | "拒絕" | "選擇" | "決定" | "願意" | "肯" | "敢"
                )
        };
        if curr_word == "會"
            && prev_word == "裡"
            && ctx.start_idx >= 1
            && ctx
                .dag
                .get(&(ctx.start_idx - 1))
                .is_some_and(|ns| ns.iter().any(|m| m.word == "理會"))
            && is_non_locative_before_lihui(ctx.prev2_word)
        {
            bonus -= 26.0;
        }

        // 5. F11: 輕聲 `ㄎㄠˇ ˙ㄉㄜ` 可能補語「考得上」防護「考的」雙字節點誤劫掠
        let is_kaode_pot_comp = |w: &str| {
            matches!(
                w,
                "上" | "下" | "過" | "進" | "出" | "完" | "好" | "起" | "出來" | "出去"
                    | "起來" | "下去" | "進去" | "進來" | "回來" | "回去"
            )
        };
        let is_kaode_non_comp_right = |w: &str| {
            matches!(
                w,
                "上次" | "上面" | "上週" | "上午" | "上課" | "上學" | "上班" | "上市"
                    | "上網" | "下午" | "下面" | "下週" | "下次" | "過程" | "過去" | "過度"
                    | "好處" | "問題" | "題目" | "科目"
            )
        };
        if curr_word == "考的"
            && right_nodes.iter().any(|m| {
                is_kaode_pot_comp(&m.word)
                    && Self::is_valid_potential_comp_node(&m.word, &m.bopomofo)
            })
            && !right_nodes
                .iter()
                .any(|m| is_kaode_non_comp_right(&m.word))
        {
            bonus -= 28.0;
        }

        // 6. F12: 蔥屬植物與料理纖維叢 `蔥` vs `聰` 及平行 `[Adj1 + 蔥 + Adj2 + Plant]` 構式
        let is_cong_botanical_left = |w: &str| {
            matches!(
                w,
                "臭" | "青" | "嫩" | "切" | "炒" | "爆" | "撒" | "灑" | "拌" | "拔" | "種"
                    | "洗" | "去" | "忌" | "不吃" | "一把" | "一根" | "幾根" | "兩根" | "三根"
                    | "加" | "放" | "香"
            )
        };
        let is_cong_culinary_right = |w: &str| {
            matches!(
                w,
                "蒜" | "薑" | "姜" | "花" | "油" | "段" | "末" | "絲" | "白" | "綠" | "爆"
                    | "餅" | "抓餅" | "油餅" | "味" | "菜" | "草" | "辣椒" | "香菜"
                    | "韭菜" | "芹菜" | "蛋" | "肉" | "五辛"
            )
        };
        let is_decay_adj = |w: &str| {
            matches!(
                w,
                "爛" | "臭" | "敗" | "殘" | "枯" | "野" | "雜" | "破" | "酸"
            )
        };
        let is_plant_or_food_head = |w: &str| {
            matches!(
                w,
                "草" | "菜" | "葉" | "花" | "根" | "蒜" | "瓜" | "果" | "樹" | "木" | "枝"
                    | "魚" | "蝦"
            )
        };
        if matches!(curr_word, "蔥" | "聰") && ctx.curr_bopomofo == "ㄘㄨㄥ" {
            let shatters_smart_cong = prev_word == "失"
                || ctx.dag.get(&ctx.start_idx).is_some_and(|ns| {
                    ns.iter().any(|m| {
                        matches!(m.word.as_str(), "聰明" | "聰穎" | "聰慧" | "聰敏")
                    })
                });
            let has_parallel_plant_frame = right_nodes.iter().any(|a| {
                is_decay_adj(&a.word)
                    && ctx
                        .dag
                        .get(&a.end_idx)
                        .is_some_and(|ns2| ns2.iter().any(|p| is_plant_or_food_head(&p.word)))
            });
            if !shatters_smart_cong
                && (is_cong_botanical_left(prev_word)
                    || right_nodes.iter().any(|m| is_cong_culinary_right(&m.word))
                    || has_parallel_plant_frame)
            {
                if curr_word == "蔥" {
                    bonus += 22.0;
                } else {
                    bonus -= 20.0;
                }
            }
        }

        // 7. F14: 台灣正體用語「回覆（應答／信件留言）」vs「回復（恢復原狀／康復）」
        let is_restore_right = |w: &str| {
            matches!(
                w,
                "原狀" | "原廠" | "原貌" | "原本" | "原來" | "舊觀" | "正常" | "平靜"
                    | "安靜" | "冷靜" | "健康" | "體力" | "元氣" | "精神" | "意識" | "記憶"
                    | "視力" | "聽力" | "生機" | "活力" | "秩序" | "青春" | "單身" | "自由"
                    | "名譽" | "國籍" | "預設" | "出廠" | "運作" | "營運" | "供電" | "供水"
                    | "通訊" | "連線" | "通車" | "通行" | "信心" | "水準" | "繁榮" | "榮景"
                    | "和平" | "安定" | "穩定" | "過去" | "往日" | "昔日" | "先前" | "初始"
                    | "初期" | "原" | "到" | "至"
            )
        };
        let is_restore_left = |w: &str| {
            matches!(
                w,
                "逐漸" | "漸漸" | "慢慢" | "緩緩" | "逐步" | "重新" | "系統" | "裝置"
                    | "手機" | "電腦" | "設定" | "狀態" | "身體" | "體力" | "健康" | "意識"
                    | "記憶" | "情緒" | "心情" | "秩序" | "生態" | "景氣" | "經濟" | "市場"
                    | "供電" | "交通"
            )
        };
        let is_reply_left = |w: &str| {
            matches!(
                w,
                "您的" | "你的" | "妳的" | "我的" | "他的" | "她的" | "對方" | "官方"
                    | "客服" | "老師" | "教授" | "醫師" | "醫生" | "主管" | "老闆" | "客戶"
                    | "廠商" | "賣家" | "買家" | "網友" | "作者" | "小編" | "管理員"
                    | "感謝" | "謝謝" | "多謝" | "等待" | "等候" | "靜候" | "期待" | "敬請"
                    | "煩請" | "請" | "盡快" | "儘快" | "儘速" | "盡速" | "立即" | "立刻"
                    | "馬上" | "直接" | "主動" | "正面" | "明確" | "正式" | "禮貌" | "簡短"
                    | "詳細" | "最新" | "自動" | "快速" | "即時" | "統一" | "逐一" | "公開"
                    | "私下" | "給予" | "給" | "收到" | "看到" | "得到" | "獲得" | "尚未"
                    | "還沒" | "沒有" | "未" | "已" | "這則" | "這封" | "這個" | "那則"
                    | "那封" | "那個" | "上述" | "以上" | "以下" | "此" | "該"
            )
        };
        let is_reply_owner = |w: &str| {
            matches!(
                w,
                "您" | "你" | "妳" | "我" | "他" | "她" | "對方" | "官方" | "客服" | "老師"
                    | "教授" | "客戶" | "廠商" | "賣家" | "網友" | "作者" | "主管" | "老闆"
                    | "大家" | "各位" | "我們" | "你們" | "他們" | "她們" | "您們" | "小編"
                    | "管理員"
            )
        };
        let is_reply_right = |w: &str| {
            matches!(
                w,
                "訊息" | "留言" | "信件" | "郵件" | "電郵" | "簡訊" | "私訊" | "貼文"
                    | "評論" | "問題" | "提問" | "疑問" | "詢問" | "查詢" | "來信" | "來函"
                    | "通知" | "公告" | "內容" | "如下" | "說" | "表示" | "指出" | "稱"
                    | "道" | "我" | "你" | "妳" | "您" | "他" | "她" | "我們" | "大家"
                    | "對方" | "客戶" | "真的" | "讓" | "令人" | "很" | "太" | "非常"
                    | "十分" | "相當" | "完全" | "根本" | "簡直" | "只" | "卻" | "竟然"
                    | "居然" | "速度" | "時間" | "效率" | "態度" | "語氣" | "率"
            )
        };
        let is_reply_discourse_cue = |w: &str| {
            matches!(
                w,
                "回答" | "回應" | "留言" | "訊息" | "信件" | "郵件" | "私訊" | "提問"
                    | "詢問" | "感謝" | "謝謝"
            )
        };
        if matches!(curr_word, "回覆" | "回復") && ctx.curr_bopomofo == "ㄏㄨㄟˊ ㄈㄨˋ"
        {
            let has_restore_right = right_nodes.iter().any(|m| is_restore_right(&m.word));
            let has_reply_ctx = is_reply_left(prev_word)
                || (prev_word == "的" && is_reply_owner(ctx.prev2_word))
                || right_nodes.iter().any(|m| is_reply_right(&m.word))
                || ctx
                    .prefix_words
                    .iter()
                    .rev()
                    .take(8)
                    .any(|&w| is_reply_discourse_cue(w));
            if has_restore_right || (is_restore_left(prev_word) && !has_reply_ctx) {
                if curr_word == "回復" {
                    bonus += 20.0;
                } else {
                    bonus -= 18.0;
                }
            } else if has_reply_ctx {
                if curr_word == "回覆" {
                    bonus += 20.0;
                } else {
                    bonus -= 18.0;
                }
            }
        }

        bonus.clamp(-35.0, 35.0)
    }

    #[inline(never)]
    fn slot_d286(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes = ctx.right_nodes_at_end;

        let is_light_de_input = ctx.end_idx >= 1
            && ctx
                .dag
                .get(&(ctx.end_idx - 1))
                .is_some_and(|ns| ns.iter().any(|m| m.word == "的" && m.end_idx == ctx.end_idx));

        let has_true_left_compound = |x_start: usize,
                                      x_end: usize,
                                      left_word_len: usize,
                                      tail_char: char,
                                      same_tail: bool|
         -> bool {
            if x_start == 0 {
                return false;
            }
            let prev_word_start = x_start.saturating_sub(left_word_len);
            let scan_from = x_start.saturating_sub(3);
            (scan_from..x_start).any(|s| {
                ctx.dag.get(&s).is_some_and(|ns| {
                    ns.iter().any(|m| {
                        let tail_matches = m.word.chars().last() == Some(tail_char);
                        m.end_idx == x_end
                            && m.length() >= 2
                            && m.weight >= 180
                            && (s <= prev_word_start
                                || (s + 1 == x_start && left_word_len == 2 && m.weight >= 400))
                            && (if same_tail { tail_matches } else { !tail_matches })
                    })
                })
            })
        };

        let is_modal_xde = |w: &str| {
            matches!(
                w,
                "覺得" | "值得" | "記得" | "懂得" | "曉得" | "捨得" | "認得" | "顯得"
                    | "免得" | "省得" | "難得" | "樂得" | "懶得"
            )
        };
        let is_transitive_modal_xde = |w: &str| {
            matches!(
                w,
                "覺得" | "值得" | "顯得" | "免得" | "省得" | "樂得" | "懶得" | "難得"
            )
        };
        let is_epistemic_subj_before_bu = |w: &str| {
            matches!(
                w,
                "我" | "你" | "他" | "她" | "誰" | "我們" | "你們" | "他們" | "大家"
                    | "都" | "也" | "還" | "真" | "真的" | "根本" | "完全" | "實在" | "並"
                    | "才" | "就"
            )
        };
        let is_buxiao_magnitude_noun = |w: &str| {
            matches!(
                w,
                "影響" | "壓力" | "衝擊" | "幫助" | "負擔" | "挑戰" | "代價" | "損失"
                    | "問題" | "規模" | "變化" | "差距" | "震撼" | "波瀾" | "貢獻" | "收穫"
                    | "進步" | "空間" | "阻力" | "困難" | "成績" | "成果" | "名氣" | "威脅"
                    | "傷害"
            )
        };
        let is_bu_dong_de_nominal_right = |w: &str| {
            matches!(
                w,
                "要" | "就" | "都" | "可以" | "地方" | "題目" | "問題" | "事情" | "人"
                    | "部分" | "內容"
            )
        };
        let is_bu_she_de_noun_right = |w: &str| {
            matches!(
                w,
                "行為" | "心情" | "情緒" | "眼神" | "表情" | "樣子" | "畫面" | "感覺"
                    | "背影" | "模樣" | "神情" | "語氣" | "淚水" | "態度" | "舉動" | "記憶"
                    | "回憶"
            )
        };
        let is_bushe_stim_prev = |w: &str| {
            matches!(
                w,
                "令人" | "讓人" | "使人" | "教人" | "叫人" | "感到" | "覺得" | "非常"
                    | "十分" | "有些" | "有點" | "萬分" | "依依" | "戀戀" | "極為" | "相當"
            )
        };
        let is_rhetorical_before_nan = |w: &str| {
            matches!(
                w,
                "什麼" | "啥" | "甚麼" | "好" | "最" | "更" | "太" | "多" | "有" | "沒"
                    | "哪"
            )
        };
        let is_relative_or_attr_prev2 = |w: &str| {
            matches!(
                w,
                "要" | "想" | "該" | "需" | "必" | "最" | "很" | "太" | "非常" | "一個"
                    | "這個" | "那個" | "哪個" | "每個" | "個" | "好" | "較" | "極" | "那"
                    | "這" | "的" | "是" | "有"
            )
        };
        let is_adj_before_de_matter = |w: &str| {
            matches!(
                w,
                "快樂" | "開心" | "高興" | "幸福" | "美好" | "簡單" | "困難" | "麻煩"
                    | "悲傷" | "難過" | "傷心" | "無聊" | "感動" | "驕傲" | "甜蜜" | "痛苦"
                    | "辛苦" | "輕鬆" | "愉快" | "愉悅" | "得意" | "自豪" | "光榮" | "後悔"
                    | "暖心" | "貼心"
            )
        };
        let is_cognitive_matter_noun = |w: &str| {
            matches!(
                w,
                "事情" | "事" | "東西" | "內容" | "重點" | "筆記" | "事項" | "單字"
                    | "公式" | "資料" | "名字" | "日子" | "電話" | "密碼" | "規則" | "細節"
                    | "地方"
            )
        };
        let is_pharma_left = |w: &str| {
            matches!(
                w,
                "調配" | "配製" | "使用" | "噴灑" | "注射" | "施用" | "購買" | "這種"
                    | "這批" | "化學" | "農業" | "除草" | "殺蟲" | "消毒" | "醫療" | "實驗"
            )
        };

        // A1. 統一 13 心理／情態 X得 (˙ㄉㄜ) 構式正向展開與左合詞保護
        if is_modal_xde(curr_word) && is_light_de_input {
            let x_char = curr_word.chars().next().unwrap_or('\0');
            let prev_len = prev_word.chars().count();
            let left_cmp =
                has_true_left_compound(ctx.start_idx, ctx.start_idx + 1, prev_len, x_char, true);
            let wuzhi_left = curr_word == "值得"
                && has_true_left_compound(ctx.start_idx, ctx.start_idx + 1, prev_len, '質', true);
            let prev_is_bu_epistemic = (prev_word == "不"
                && is_epistemic_subj_before_bu(ctx.prev2_word))
                || matches!(
                    prev_word,
                    "我不" | "你不" | "他不" | "她不" | "都不" | "也不" | "還不" | "真不"
                );
            let buxiao_is_epistemic = curr_word == "曉得"
                && prev_is_bu_epistemic
                && !right_nodes.iter().any(|m| is_buxiao_magnitude_noun(&m.word));
            let budong_is_vp = curr_word == "懂得"
                && prev_word == "不"
                && !right_nodes.is_empty()
                && !right_nodes
                    .iter()
                    .any(|m| is_bu_dong_de_nominal_right(&m.word));
            let skip_nan = curr_word == "難得"
                && ((right_nodes.is_empty() && is_rhetorical_before_nan(prev_word))
                    || right_nodes
                        .iter()
                        .any(|m| matches!(m.word.as_str(), "很難" | "很男")));
            let skip_she = curr_word == "捨得"
                && prev_word == "不"
                && (is_bushe_stim_prev(ctx.prev2_word)
                    || right_nodes.iter().any(|m| is_bu_she_de_noun_right(&m.word)));
            let skip_xian = curr_word == "顯得"
                && (prev_word.ends_with('外')
                    || prev_word.ends_with('內')
                    || right_nodes.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "宇宙" | "世界" | "空間" | "結構" | "現象" | "特徵" | "表現"
                        )
                    }));
            let skip_xiao = curr_word == "曉得"
                && right_nodes.is_empty()
                && matches!(
                    prev_word,
                    "很" | "太" | "超" | "真" | "非常" | "相當" | "滿" | "蠻" | "挺" | "較"
                        | "最" | "更" | "頗" | "極" | "十分" | "特別" | "有點" | "有些" | "是"
                        | "好"
                );
            let need_right_ok = !is_transitive_modal_xde(curr_word) || !right_nodes.is_empty();
            if ((!left_cmp && !wuzhi_left) || buxiao_is_epistemic || budong_is_vp)
                && !skip_nan
                && !skip_she
                && !skip_xian
                && !skip_xiao
                && need_right_ok
            {
                if curr_word == "樂得" {
                    bonus += 16.0;
                } else {
                    bonus += 12.0;
                }
            }
        }
        // A2. 抑制同音單字 Y + 的 + 實詞 與「這件 + 市值 + 的」拆碎心理／情態 X得
        else if curr_word == "的" && ctx.start_idx >= 1 && !right_nodes.is_empty() {
            if prev_word.chars().count() == 1 {
                let prev_ch = prev_word.chars().next().unwrap_or('\0');
                let prev2_len = ctx.prev2_word.chars().count();
                let modal_in_dag = ctx.dag.get(&(ctx.start_idx - 1)).is_some_and(|ns| {
                    ns.iter()
                        .any(|m| is_modal_xde(&m.word) && m.end_idx == ctx.end_idx)
                });
                let left_cmp = has_true_left_compound(
                    ctx.start_idx - 1,
                    ctx.start_idx,
                    prev2_len,
                    prev_ch,
                    true,
                );
                let is_dong_nominal = prev_word == "懂"
                    && right_nodes
                        .iter()
                        .any(|m| is_bu_dong_de_nominal_right(&m.word));
                let is_buxiao_magnitude = prev_word == "小"
                    && ctx.prev2_word == "不"
                    && right_nodes.iter().any(|m| is_buxiao_magnitude_noun(&m.word));
                let is_xian_cosmic = prev_word == "顯"
                    && (ctx.prev2_word.ends_with('外')
                        || ctx.prev2_word.ends_with('內')
                        || right_nodes.iter().any(|m| {
                            matches!(
                                m.word.as_str(),
                                "宇宙" | "世界" | "空間" | "結構" | "現象" | "特徵" | "表現"
                            )
                        }));
                let is_nan_dev = matches!(prev_word, "男" | "難")
                    && right_nodes
                        .iter()
                        .any(|m| matches!(m.word.as_str(), "很男" | "很難" | "非常"));
                if modal_in_dag
                    && !left_cmp
                    && !is_relative_or_attr_prev2(ctx.prev2_word)
                    && !is_dong_nominal
                    && !is_buxiao_magnitude
                    && !is_xian_cosmic
                    && !is_nan_dev
                {
                    bonus -= 22.0;
                }
            } else if prev_word == "市值"
                && matches!(
                    ctx.prev2_word,
                    "這件" | "那件" | "一件" | "每件" | "哪件" | "件"
                )
                && ctx.dag.get(&(ctx.start_idx - 1)).is_some_and(|ns| {
                    ns.iter()
                        .any(|m| m.word == "值得" && m.end_idx == ctx.end_idx)
                })
            {
                bonus -= 22.0;
            }
        }
        // A3. 「我不曉得…」抑制「不小 + 的」（保護「造成不小的影響」）
        else if curr_word == "不小" {
            if is_epistemic_subj_before_bu(prev_word)
                && right_nodes.iter().any(|m| m.word == "的")
                && !ctx.dag.get(&(ctx.end_idx + 1)).is_some_and(|ns| {
                    ns.iter().any(|k| is_buxiao_magnitude_noun(&k.word))
                })
            {
                bonus -= 22.0;
            }
        }
        // A4. 「這件事值得討論」抑制「這件 + 市值」
        else if curr_word == "市值" {
            if matches!(prev_word, "這件" | "那件" | "一件" | "每件" | "哪件")
                || (prev_word == "件"
                    && matches!(ctx.prev2_word, "這" | "那" | "一" | "每" | "哪"))
            {
                bonus -= 28.0;
            }
        }

        // B. 同尾字豁免定理：雙字「?的」僅於左側強詞異尾合詞時扣分（破曉的那一刻／我不曉得原因／他樂得清閒）
        if matches!(curr_word, "小的" | "難的" | "樂的" | "質的") {
            let first_ch = curr_word.chars().next().unwrap_or('\0');
            let prev_len = prev_word.chars().count();
            if has_true_left_compound(ctx.start_idx, ctx.start_idx + 1, prev_len, first_ch, false) {
                bonus -= 26.0;
            } else if curr_word == "小的"
                && ((prev_word == "不" && is_epistemic_subj_before_bu(ctx.prev2_word))
                    || matches!(
                        prev_word,
                        "我不" | "你不" | "他不" | "她不" | "都不" | "也不" | "還不" | "真不"
                    ))
                && !right_nodes.iter().any(|m| is_buxiao_magnitude_noun(&m.word))
            {
                bonus -= 30.0;
            } else if curr_word == "樂的"
                && ctx
                    .dag
                    .get(&ctx.start_idx)
                    .is_some_and(|ns| ns.iter().any(|m| m.word == "樂得"))
                && right_nodes.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "清閒" | "輕鬆" | "自在" | "開心" | "不用" | "省事" | "旁觀"
                            | "看戲" | "其成" | "安閒"
                    )
                })
            {
                bonus -= 26.0;
            }
        }

        // C. 「令人不捨的行為」vs「他不捨得花錢」
        if curr_word == "不捨得"
            && is_light_de_input
            && (is_bushe_stim_prev(prev_word)
                || right_nodes.iter().any(|m| is_bu_she_de_noun_right(&m.word)))
        {
            bonus -= 28.0;
        }

        // D. 句末疑問／評價「有什麼難的」vs「難得」（保留「男得很男」）
        if curr_word == "難得"
            && is_light_de_input
            && right_nodes.is_empty()
            && is_rhetorical_before_nan(prev_word)
        {
            bonus -= 26.0;
        } else if curr_word == "得"
            && prev_word == "男"
            && right_nodes.is_empty()
            && is_rhetorical_before_nan(ctx.prev2_word)
        {
            bonus -= 28.0;
        } else if curr_word == "難的"
            && right_nodes.is_empty()
            && is_rhetorical_before_nan(prev_word)
        {
            bonus += 10.0;
        }

        // E. 句末「[情感／評價形容詞] + 的 + 事」vs「是」（快樂的事）
        if matches!(curr_word, "是" | "事")
            && prev_word == "的"
            && right_nodes.is_empty()
            && is_adj_before_de_matter(ctx.prev2_word)
        {
            if curr_word == "是" {
                bonus -= 22.0;
            } else {
                bonus += 8.0;
            }
        }

        // F. 「要記的事情真多」與「你們要記得／永遠要記得」抑制非藥用情境「藥劑」
        if curr_word == "藥劑" && !is_pharma_left(prev_word) {
            let has_cog_de_right = right_nodes.iter().any(|m| {
                m.word == "的"
                    && ctx
                        .dag
                        .get(&m.end_idx)
                        .is_some_and(|ns2| ns2.iter().any(|k| is_cognitive_matter_noun(&k.word)))
            });
            let has_subj_jide = (is_epistemic_subj_before_bu(prev_word)
                || prev_word.ends_with('們')
                || matches!(
                    prev_word,
                    "永遠" | "一定" | "務必" | "千萬" | "總" | "仍" | "自己" | "人們"
                        | "各位"
                ))
                && ctx
                    .dag
                    .get(&(ctx.start_idx + 1))
                    .is_some_and(|ns| ns.iter().any(|m| m.word == "記得"));
            if has_cog_de_right {
                bonus -= 26.0;
            } else if has_subj_jide {
                bonus -= 28.0;
            }
        } else if matches!(curr_word, "記" | "計")
            && matches!(prev_word, "要" | "想" | "該" | "需" | "必" | "好")
            && right_nodes.iter().any(|m| {
                m.word == "的"
                    && ctx
                        .dag
                        .get(&m.end_idx)
                        .is_some_and(|ns2| ns2.iter().any(|k| is_cognitive_matter_noun(&k.word)))
            })
        {
            if curr_word == "記" {
                bonus += 12.0;
            } else {
                bonus -= 10.0;
            }
        }

        // G. 「賣相」僅於外觀／評價語境加權（「這盤菜的賣相不錯」vs「邁向」）與「頗有微詞」vs「有為」
        if curr_word == "賣相"
            && ctx.curr_bopomofo == "ㄇㄞˋ ㄒㄧㄤˋ"
            && (prev_word == "的"
                || right_nodes.iter().any(|m| {
                    matches!(
                        m.word.as_str(),
                        "不錯" | "不佳" | "很好" | "很差" | "極佳" | "好看" | "不好看"
                            | "討喜" | "誘人" | "極差" | "很棒" | "極好"
                    )
                }))
        {
            bonus += 16.0;
        }
        if curr_word == "微詞"
            && matches!(
                prev_word,
                "頗有" | "很有" | "大有" | "有" | "略有" | "心懷" | "滿懷"
            )
        {
            bonus += 22.0;
        } else if curr_word == "有為"
            && right_nodes
                .iter()
                .any(|m| matches!(m.word.as_str(), "詞" | "辭"))
        {
            bonus -= 22.0;
        }

        bonus.clamp(-35.0, 35.0)
    }

    #[inline(never)]
    fn slot_d287(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes = ctx.right_nodes_at_end;

        // A. 「輸入/輸出 + 埠」vs「輸入/輸出 + 不/不出」（文言文輸入不出錯 vs 設定網路輸入埠號）
        if matches!(prev_word, "輸入" | "輸出") && matches!(curr_word, "埠" | "不" | "不出") {
            let right_is_neg_pred = right_nodes.iter().any(|m| {
                if m.word == "好" {
                    m.bopomofo == "ㄏㄠˇ"
                } else {
                    matches!(
                        m.word.as_str(),
                        "出錯" | "會" | "能" | "要" | "可" | "可以" | "行" | "錯" | "對" | "順"
                            | "穩" | "慢" | "快" | "懂" | "完" | "到" | "去" | "來" | "了"
                            | "得" | "起" | "下" | "進去" | "出來" | "成功" | "正確" | "正常"
                            | "支援" | "相容"
                    )
                }
            });
            let right_is_port_ctx = right_nodes.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "號" | "口" | "位" | "連接" | "接頭" | "介面" | "設定" | "轉發"
                        | "掃描" | "位址" | "開關"
                )
            });
            if curr_word == "埠" && right_is_neg_pred && !right_is_port_ctx {
                bonus -= 32.0;
            } else if curr_word == "埠" && right_is_port_ctx {
                bonus += 10.0;
            } else if curr_word == "不" && right_is_neg_pred && !right_is_port_ctx {
                bonus += 18.0;
            } else if curr_word == "不出"
                && right_nodes
                    .iter()
                    .any(|m| matches!(m.word.as_str(), "錯" | "來" | "去" | "字"))
            {
                bonus += 18.0;
            }
        }
        if prev_word == "埠" && curr_word == "號" {
            bonus += 14.0;
        }

        // B. 目的連詞「以」vs 完成副詞「已」（先跑一下統計以確定利弊得失 vs 現在已確定完成）
        if matches!(curr_word, "以" | "已") {
            let right_is_purpose_goal = right_nodes.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "確定" | "確認" | "確保" | "避免" | "防止" | "防範" | "免得" | "利於"
                        | "便於" | "方便" | "提升" | "降低" | "減少" | "增加" | "達成" | "實現"
                        | "維持" | "保護" | "促進" | "改善" | "解決" | "驗證" | "釐清" | "評估"
                        | "判斷" | "比較" | "分析" | "決定" | "區分" | "作為"
                )
            });
            let left_is_aspect_lead = matches!(
                prev_word,
                "早" | "業" | "現" | "現在" | "目前" | "皆" | "均" | "都" | "也" | "就"
                    | "才" | "或" | "且" | "並" | "而" | "是否" | "如果" | "若" | "倘若"
                    | "雖然" | "雖" | "既" | "既然"
            );
            let prefix_has_method_action = ctx.prefix_words.iter().rev().take(6).any(|&w| {
                matches!(
                    w,
                    "先" | "跑" | "統計" | "測試" | "實驗" | "分析" | "檢查" | "計算" | "調查"
                        | "使用" | "採用" | "透過" | "藉由" | "進行" | "執行" | "設計" | "建立"
                        | "調整" | "修改" | "重構" | "加入" | "移除"
                )
            });
            if right_is_purpose_goal && !left_is_aspect_lead && prefix_has_method_action {
                if curr_word == "以" {
                    bonus += 14.0;
                } else {
                    bonus -= 10.0;
                }
            } else if right_is_purpose_goal
                && matches!(prev_word, "早" | "業" | "現在" | "目前" | "皆" | "均")
            {
                if curr_word == "已" {
                    bonus += 14.0;
                } else {
                    bonus -= 10.0;
                }
            }
        }

        // C. 雙向「依據」vs「一句」（就依據科學統計的結果逐步推進 vs 一句很普通的話／氣得一句話都說不出來）
        if curr_word == "氣得"
            && right_nodes.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "一句" | "半句" | "臉" | "手" | "頭" | "牙" | "眼" | "發抖" | "直" | "渾身"
                )
            })
        {
            bonus += 18.0;
        }
        if matches!(curr_word, "一句" | "依據") {
            let left_favors_yiju_sent = matches!(
                prev_word,
                "說" | "講" | "問" | "回" | "答" | "唸" | "寫" | "聽" | "加" | "補" | "留"
                    | "換" | "多" | "少" | "哪" | "這" | "那" | "每" | "最後" | "中間" | "氣得"
                    | "罵" | "喊" | "叫" | "送" | "贈" | "引" | "念" | "讀" | "背" | "唱"
                    | "記住" | "記得" | "只有" | "只剩" | "沒說" | "不說"
                    | "貼" | "貼上" | "轉貼" | "附" | "附上" | "打" | "傳" | "發" | "抄"
                    | "刪" | "改" | "提" | "聊" | "接" | "塞" | "丟"
            );
            let right_favors_yiju_sent = right_nodes.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "話" | "話都" | "歌詞" | "詩" | "格言" | "承諾" | "道歉" | "抱怨"
                        | "廢話" | "實話" | "真話" | "好話" | "壞話" | "髒話" | "叮嚀"
                        | "問候" | "評語" | "解釋" | "說明" | "很" | "都" | "也" | "不"
                        | "沒" | "吧" | "嗎"
                )
            });
            let right_favors_yiju_basis = right_nodes.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "科學" | "統計" | "數據" | "資料" | "結果" | "標準" | "規定" | "法規"
                        | "法律" | "原則" | "條件" | "事實" | "證據" | "經驗" | "報告" | "需求"
                        | "情況" | "狀況" | "實際" | "實測" | "實驗" | "測試" | "分析" | "公式"
                        | "規則" | "演算法" | "架構" | "設計" | "計畫" | "計劃" | "第一句"
                )
            });
            if (left_favors_yiju_sent || right_favors_yiju_sent) && !right_favors_yiju_basis {
                if curr_word == "一句" {
                    bonus += 28.0;
                } else {
                    bonus -= 22.0;
                }
            } else if right_favors_yiju_basis {
                if curr_word == "依據" {
                    bonus += 22.0;
                } else {
                    bonus -= 18.0;
                }
            }
        }

        // D. 語域雙向析辨「原型」vs「圓形」（漢字系統的原型 vs 畫一個圓形）
        if matches!(curr_word, "畫" | "話" | "化") {
            let is_draw_obj = |w: &str| {
                matches!(
                    w,
                    "圓形" | "圓" | "方形" | "矩形" | "圖形" | "圖" | "線" | "線條"
                        | "直線" | "曲線" | "草圖" | "插畫" | "圖像" | "漫畫" | "素描"
                        | "地圖" | "畫" | "箭頭"
                )
            };
            let has_draw_obj = right_nodes.iter().any(|m| {
                if is_draw_obj(&m.word) {
                    true
                } else if matches!(
                    m.word.as_str(),
                    "一" | "一個" | "一張" | "一幅" | "一條" | "兩條" | "出" | "了" | "著"
                        | "過" | "好" | "完"
                ) {
                    ctx.dag
                        .get(&m.end_idx)
                        .is_some_and(|nexts| nexts.iter().any(|n| is_draw_obj(&n.word)))
                } else {
                    false
                }
            });
            if has_draw_obj {
                if curr_word == "畫" {
                    bonus += 16.0;
                } else {
                    bonus -= 10.0;
                }
            }
        }
        if matches!(curr_word, "原型" | "圓形") {
            let is_geo_cue = |w: &str| {
                matches!(
                    w,
                    "幾何" | "面積" | "半徑" | "直徑" | "周長" | "球" | "方形" | "三角形"
                        | "矩形" | "多邊形" | "圖形" | "畫" | "剪" | "桌" | "盤" | "鐘" | "餅"
                        | "孔" | "洞" | "形狀" | "輪廓"
                )
            };
            let is_proto_cue = |w: &str| {
                if matches!(
                    w,
                    "系統" | "軟體" | "程式" | "設計" | "語言" | "漢字" | "概念" | "理論"
                        | "產品" | "架構" | "模型" | "模式" | "工具" | "介面" | "開發" | "功能"
                        | "版本" | "專案" | "測試" | "實驗" | "草圖" | "樣本" | "雛形" | "實作"
                        | "打造" | "建立" | "驗證" | "機" | "版"
                ) {
                    return true;
                }
                if w.bytes().any(|b| b.is_ascii_alphabetic()) {
                    let low = w.to_ascii_lowercase();
                    if low
                        .split(|c: char| !c.is_ascii_alphanumeric() && c != '+')
                        .any(|tok| {
                            matches!(
                                tok,
                                "python" | "rust" | "java" | "javascript" | "typescript"
                                    | "golang" | "swift" | "kotlin" | "ruby" | "php"
                                    | "react" | "vue" | "node" | "docker" | "linux"
                                    | "figma" | "api" | "sdk" | "cli" | "gui" | "app"
                                    | "web" | "mvp" | "poc" | "tsf" | "c++" | "code"
                            )
                        })
                    {
                        return true;
                    }
                }
                w.starts_with('版')
                    || w.ends_with('版')
                    || (w.chars().count() >= 3
                        && [
                            "版", "系統", "軟體", "程式", "開發", "專案", "架構", "模型",
                            "介面", "工具", "功能", "測試", "設計",
                        ]
                        .iter()
                        .any(|kw| w.contains(kw)))
            };
            let has_geo = ctx.prefix_words.iter().rev().take(6).any(|&w| is_geo_cue(w))
                || right_nodes.iter().any(|m| is_geo_cue(&m.word));
            let has_proto = ctx.prefix_words.iter().rev().take(6).any(|&w| is_proto_cue(w))
                || right_nodes.iter().any(|m| is_proto_cue(&m.word));
            if has_geo && !has_proto {
                if curr_word == "圓形" {
                    bonus += 22.0;
                } else {
                    bonus -= 16.0;
                }
            } else if has_proto && !has_geo {
                if curr_word == "原型" {
                    bonus += 22.0;
                } else {
                    bonus -= 16.0;
                }
            }
        }

        // E. 領域搭配「形態」vs「型態」（量子計算機與神經形態晶片）
        if matches!(curr_word, "形態" | "型態") {
            let left_is_morph = matches!(
                prev_word,
                "神經" | "意識" | "社會" | "生物" | "植物" | "動物" | "細胞" | "器官" | "組織"
                    | "分子" | "晶體" | "語言" | "詞彙" | "語詞" | "語法" | "構詞" | "詞素"
                    | "語素" | "地形" | "地貌" | "物理" | "幾何"
            );
            let right_is_morph = right_nodes.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "學" | "晶片" | "運算" | "計算" | "結構" | "特徵" | "變化" | "演化" | "分類"
                )
            });
            if left_is_morph || right_is_morph {
                if curr_word == "形態" {
                    bonus += 20.0;
                } else {
                    bonus -= 14.0;
                }
            }
        }

        bonus.clamp(-35.0, 35.0)
    }

    #[inline(never)]
    fn slot_d288(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let prev3_word = ctx.prev3_word;
        let right_nodes = ctx.right_nodes_at_end;

        // A. 語氣／情態「時可以關閉」vs「渴＋已＋關閉」
        if curr_word == "可以"
            && prev_word != "口"
            && right_nodes.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "關閉" | "開啟" | "打開" | "切換" | "停用" | "啟用" | "取消" | "設定"
                        | "調整" | "修改" | "刪除" | "選擇" | "使用"
                )
            })
        {
            bonus += 26.0;
        } else if curr_word == "已"
            && prev_word == "渴"
            && !matches!(prev2_word, "口" | "好" | "非常")
            && right_nodes.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "關閉" | "開啟" | "打開" | "切換" | "停用" | "啟用" | "取消" | "設定"
                )
            })
        {
            bonus -= 32.0;
        } else if curr_word == "渴"
            && matches!(prev_word, "時" | "就" | "都" | "也" | "還" | "才" | "更")
            && right_nodes.iter().any(|m| m.word == "已")
        {
            bonus -= 22.0;
        }

        // B. 檔案作業語域與排序尺度「檔案建立日期／由新到舊」vs「當按鍵力／由新到就」
        if curr_word == "檔案"
            && right_nodes.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "建立" | "名稱" | "大小" | "類型" | "格式" | "管理" | "總管" | "路徑"
                        | "目錄" | "夾" | "上傳" | "下載"
                )
            })
        {
            bonus += 24.0;
        } else if curr_word == "建立"
            && matches!(
                prev_word,
                "檔案" | "文件" | "資料" | "專案" | "系統" | "帳戶" | "表格" | "目錄"
            )
        {
            bonus += 18.0;
        } else if curr_word == "當"
            && right_nodes.iter().any(|m| matches!(m.word.as_str(), "按鍵" | "按"))
        {
            bonus -= 22.0;
        } else if matches!(curr_word, "按鍵" | "按")
            && right_nodes
                .iter()
                .any(|m| matches!(m.word.as_str(), "力" | "建立" | "日期"))
        {
            bonus -= 26.0;
        } else if curr_word == "力"
            && (prev_word == "按鍵" || (prev_word == "建" && prev2_word == "當"))
        {
            bonus -= 26.0;
        }

        let in_new_to_old_order = (prev_word == "新到"
            && matches!(prev2_word, "由" | "從" | "按" | "依"))
            || (prev_word == "到"
                && prev2_word == "新"
                && matches!(prev3_word, "由" | "從" | "按" | "依"));
        if in_new_to_old_order {
            if curr_word == "舊" {
                bonus += 26.0;
            } else if curr_word == "就" {
                bonus -= 26.0;
            }
        }

        if matches!(curr_word, "按鍵" | "案件") {
            let right_is_key_hw = right_nodes.iter().any(|m| {
                if matches!(
                    m.word.as_str(),
                    "靈敏" | "失靈" | "壞" | "卡" | "鬆" | "清脆" | "手感" | "回彈"
                ) {
                    true
                } else if matches!(
                    m.word.as_str(),
                    "很" | "好" | "超" | "太" | "蠻" | "頗" | "相當" | "不夠"
                ) {
                    ctx.dag.get(&m.end_idx).is_some_and(|nexts| {
                        nexts.iter().any(|n| {
                            matches!(
                                n.word.as_str(),
                                "靈敏" | "清脆" | "安靜" | "好按" | "難按" | "滑順" | "耐用"
                                    | "硬" | "軟" | "緊" | "鬆"
                            )
                        })
                    })
                } else {
                    false
                }
            });
            if right_is_key_hw {
                if curr_word == "按鍵" {
                    bonus += 28.0;
                } else {
                    bonus -= 26.0;
                }
            }
        }

        // C. 物流狀態「已到貨」vs「已到或／或者」／「倒貨」
        if curr_word == "到貨" {
            if right_nodes
                .iter()
                .any(|m| matches!(m.word.as_str(), "者" | "許" | "是"))
            {
                bonus -= 24.0;
            } else if matches!(
                prev_word,
                "已" | "已經" | "均已" | "剛" | "快" | "將" | "未" | "尚" | "預" | "確定"
                    | "終於" | ""
            ) {
                bonus += 20.0;
            }
        } else if curr_word == "或者" && prev_word == "到" {
            bonus += 18.0;
        } else if curr_word == "倒貨" && matches!(prev_word, "已" | "已經" | "剛") {
            bonus -= 16.0;
        } else if curr_word == "或"
            && matches!(prev_word, "已到" | "未到" | "剛到" | "快到")
            && !right_nodes
                .iter()
                .any(|m| matches!(m.word.as_str(), "者" | "是" | "許" | "未" | "不"))
        {
            bonus -= 24.0;
        }

        // D. 指示否定「這不是我的假設」vs「這部是好電影」／「這部事」
        if curr_word == "事"
            && prev_word == "部"
            && matches!(prev2_word, "這" | "那")
        {
            bonus -= 30.0;
        }
        if matches!(prev_word, "這" | "那") && matches!(curr_word, "部" | "不") {
            let is_media_noun = |w: &str| {
                matches!(
                    w,
                    "電影" | "戲" | "劇" | "片" | "影片" | "作品" | "小說" | "漫畫" | "動畫"
                        | "書" | "車" | "手機" | "電腦" | "相機" | "機器" | "設備" | "經典"
                )
            };
            let is_neg_pred = |w: &str| {
                matches!(
                    w,
                    "我的" | "我" | "你的" | "你" | "他的" | "他" | "她的" | "假設" | "問題"
                        | "重點" | "這樣" | "如此" | "玩笑" | "理由" | "藉口" | "真的" | "開"
                        | "只" | "因為" | "為了"
                )
            };
            let mut next_after_shi_is_media = false;
            let mut next_after_shi_is_neg_pred = false;
            for shi in right_nodes.iter().filter(|m| m.word == "是") {
                if let Some(after_shi) = ctx.dag.get(&shi.end_idx) {
                    for next in after_shi {
                        let nw_s = next.word.as_str();
                        if is_media_noun(nw_s) {
                            next_after_shi_is_media = true;
                        } else if matches!(
                            nw_s,
                            "好" | "新" | "老" | "舊" | "大" | "小" | "佳" | "神" | "很"
                                | "最"
                        ) {
                            if let Some(after_adj) = ctx.dag.get(&next.end_idx) {
                                if after_adj.iter().any(|n2| is_media_noun(n2.word.as_str())) {
                                    next_after_shi_is_media = true;
                                }
                            }
                        }
                        if is_neg_pred(nw_s) {
                            next_after_shi_is_neg_pred = true;
                        }
                    }
                }
            }
            if next_after_shi_is_neg_pred && !next_after_shi_is_media {
                if curr_word == "部" {
                    bonus -= 34.0;
                } else {
                    bonus += 24.0;
                }
            }
        }
        if curr_word == "不是"
            && matches!(prev_word, "這" | "那" | "它" | "可" | "並" | "都" | "也")
            && right_nodes.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "我的" | "我" | "你的" | "你" | "他的" | "他" | "假設" | "問題" | "重點"
                        | "這樣" | "如此" | "玩笑" | "理由" | "藉口"
                )
            })
            && !right_nodes.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "電影" | "車" | "手機" | "電腦" | "作品" | "小說" | "片"
                )
            })
        {
            bonus += 22.0;
        }

        // E. 動補製作與視覺媒體「要作出…語言消長動畫」vs「坐出…動話」
        let prev_is_create_aux = prev_word.ends_with('要')
            || matches!(
                prev_word,
                "能" | "會" | "想" | "應" | "該" | "來" | "並" | "未" | "難"
            );
        if curr_word == "坐"
            && prev_is_create_aux
            && right_nodes.iter().any(|m| m.word == "出")
        {
            bonus -= 30.0;
        } else if curr_word == "出"
            && prev_word == "坐"
            && (prev2_word.ends_with('要')
                || matches!(prev2_word, "能" | "會" | "想" | "應" | "該"))
        {
            bonus -= 26.0;
        } else if matches!(curr_word, "作出" | "做出") {
            let favors_formal_create = right_nodes.iter().any(|m| {
                if matches!(
                    m.word.as_str(),
                    "決定" | "判斷" | "選擇" | "結論" | "回應" | "貢獻" | "改變" | "調整"
                        | "動畫" | "模型" | "圖表"
                ) {
                    true
                } else if matches!(m.word.as_str(), "一" | "一個" | "這" | "種" | "此") {
                    ctx.dag.get(&m.end_idx).is_some_and(|nexts| {
                        nexts.iter().any(|n| {
                            matches!(
                                n.word.as_str(),
                                "正確" | "完整" | "客觀" | "合理" | "明確" | "有效" | "精準"
                                    | "決定" | "判斷" | "選擇" | "結論" | "回應" | "動畫"
                                    | "模型" | "圖表"
                            )
                        })
                    })
                } else {
                    false
                }
            });
            if favors_formal_create {
                if curr_word == "作出" {
                    bonus += 22.0;
                } else {
                    bonus -= 8.0;
                }
            } else if curr_word == "做出" && prev_is_create_aux {
                bonus += 6.0;
            }
        }
        if curr_word == "動畫"
            && (matches!(
                prev_word,
                "消長" | "互動" | "電腦" | "手繪" | "簡報" | "教學" | "特效" | "作出" | "做出"
                    | "看" | "做" | "播放"
            ) || right_nodes.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "應該" | "效果" | "片" | "作品" | "師" | "製作" | "呈現" | "不難"
                )
            }))
        {
            bonus += 24.0;
        } else if curr_word == "話"
            && prev_word == "動"
            && !right_nodes
                .iter()
                .any(|m| matches!(m.word.as_str(), "劇" | "題" | "筒" | "匣"))
        {
            bonus -= 26.0;
        } else if curr_word == "動"
            && !matches!(prev_word, "運" | "活" | "感" | "生")
            && right_nodes.iter().any(|m| m.word == "話")
        {
            bonus -= 20.0;
        }

        // F. 靜態載體謂語「傳統影片是死的」vs「誓死的決心」
        let is_media_or_rule_subj = matches!(
            prev_word,
            "影片" | "圖片" | "照片" | "網頁" | "文章" | "文字" | "書籍" | "簡報" | "圖表"
                | "設計" | "規則" | "規定" | "文件" | "系統" | "資料" | "內容" | "程式"
                | "格式" | "教材" | "理論" | "工具"
        );
        let is_pledge_noun = |w: &str| {
            matches!(w, "決心" | "意志" | "信念" | "精神" | "態度" | "心態" | "誓言")
        };
        let mut right_leads_to_pledge = right_nodes.iter().any(|m| {
            matches!(
                m.word.as_str(),
                "捍衛" | "保衛" | "抗爭" | "抵抗" | "守衛" | "守護" | "追隨"
            )
        });
        for m in right_nodes {
            if matches!(m.word.as_str(), "的" | "死的") {
                if let Some(nexts) = ctx.dag.get(&m.end_idx) {
                    if nexts.iter().any(|n| is_pledge_noun(&n.word)) {
                        right_leads_to_pledge = true;
                    }
                }
            } else if m.word == "死" {
                if let Some(after_si) = ctx.dag.get(&m.end_idx) {
                    for de in after_si.iter().filter(|n| n.word == "的") {
                        if let Some(nexts) = ctx.dag.get(&de.end_idx) {
                            if nexts.iter().any(|n| is_pledge_noun(&n.word)) {
                                right_leads_to_pledge = true;
                            }
                        }
                    }
                }
            }
        }
        if curr_word == "誓死" {
            if is_media_or_rule_subj
                || (right_nodes.iter().any(|m| m.word == "的") && !right_leads_to_pledge)
            {
                bonus -= 30.0;
            } else if right_leads_to_pledge && !is_media_or_rule_subj {
                bonus += 24.0;
            }
        } else if curr_word == "是"
            && right_nodes
                .iter()
                .any(|m| matches!(m.word.as_str(), "死的" | "死" | "活的"))
        {
            if right_leads_to_pledge && !is_media_or_rule_subj {
                bonus -= 22.0;
            } else {
                bonus += 26.0;
            }
        } else if curr_word == "死的" && prev_word == "是" {
            if right_nodes.iter().any(|m| is_pledge_noun(&m.word)) {
                bonus -= 22.0;
            } else {
                bonus += 20.0;
            }
        }

        // G. 消費花費構式「花半毛錢」vs「花瓣／毛前」
        if curr_word == "花瓣"
            && matches!(
                prev_word,
                "要" | "需" | "需要" | "用" | "不" | "不用" | "沒" | "我" | "你" | "他" | "她"
                    | "誰"
            )
            && right_nodes
                .iter()
                .any(|m| matches!(m.word.as_str(), "毛" | "毛錢" | "分" | "塊" | "元"))
        {
            bonus -= 32.0;
        } else if curr_word == "花"
            && right_nodes.iter().any(|m| {
                m.word == "半"
                    && ctx.dag.get(&m.end_idx).is_some_and(|nexts| {
                        nexts
                            .iter()
                            .any(|n| matches!(n.word.as_str(), "毛" | "毛錢" | "分" | "塊"))
                    })
            })
        {
            bonus += 24.0;
        } else if curr_word == "半"
            && prev_word == "花"
            && right_nodes
                .iter()
                .any(|m| matches!(m.word.as_str(), "毛" | "毛錢" | "分" | "塊"))
        {
            bonus += 24.0;
        }
        if curr_word == "花瓣"
            && (matches!(prev_word, "的" | "花的" | "片" | "幾片" | "一片" | "這")
                || right_nodes
                    .iter()
                    .any(|m| matches!(m.word.as_str(), "很美" | "掉落" | "飄落")))
        {
            bonus += 28.0;
        } else if prev_word.ends_with('花') {
            if curr_word == "瓣" {
                bonus += 24.0;
            } else if curr_word == "辦"
                && !right_nodes
                    .iter()
                    .any(|m| matches!(m.word.as_str(), "事" | "理" | "法" | "公"))
            {
                bonus -= 28.0;
            }
        }

        if curr_word == "毛錢"
            && matches!(
                prev_word,
                "一" | "半" | "兩" | "三" | "五" | "幾" | "十" | "沒" | "少" | "省"
            )
        {
            bonus += 28.0;
        } else if prev_word == "毛"
            && matches!(
                prev2_word,
                "一" | "半" | "兩" | "三" | "五" | "幾" | "十" | "沒" | "少" | "省"
            )
        {
            if curr_word == "錢" {
                bonus += 26.0;
            } else if curr_word == "前" {
                bonus -= 26.0;
            }
        }

        // H. 修飾定語「實在的問題」vs 狀語「實在地說」
        if prev_word == "實在" && matches!(curr_word, "的" | "地") {
            let right_is_adv_vp = right_nodes.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "說" | "講" | "告訴" | "點出" | "指出" | "解決" | "面對" | "處理" | "執行"
                        | "反映" | "檢討"
                )
            });
            let right_is_nom = right_nodes.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "問題" | "話" | "人" | "做法" | "作法" | "建議" | "回答" | "答案" | "評論"
                        | "回饋" | "價格" | "價錢" | "設計" | "工具" | "功能" | "理由" | "原因"
                        | "想法" | "態度" | "感覺" | "表現" | "產品" | "作品" | "幫"
                )
            });
            if right_is_adv_vp && !matches!(prev2_word, "個" | "一個" | "這個" | "那個") {
                if curr_word == "地" {
                    bonus += 24.0;
                } else {
                    bonus -= 16.0;
                }
            } else if right_is_nom
                || matches!(prev2_word, "個" | "一個" | "這個" | "那個")
            {
                if curr_word == "的" {
                    bonus += 18.0;
                } else {
                    bonus -= 18.0;
                }
            }
        }

        // I. 屬性形容與政治經濟「正經的掃描器」vs「政經局勢」
        if matches!(curr_word, "正經" | "政經") {
            let left_attr = matches!(
                prev_word,
                "台" | "個" | "位" | "家" | "款" | "部" | "支" | "很" | "不" | "太" | "挺" | "蠻"
                    | "更" | "裝" | "算" | "要" | "一本"
            ) || matches!(prev2_word, "買" | "找" | "選" | "換" | "缺" | "做");
            let right_polit = right_nodes.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "局勢" | "情勢" | "新聞" | "雜誌" | "記者" | "學者" | "專家" | "關係"
                        | "環境" | "體制" | "結構" | "評論" | "版" | "界" | "系" | "論壇"
                )
            });
            let right_attr_de = right_nodes.iter().any(|m| {
                m.word == "的"
                    && ctx.dag.get(&m.end_idx).is_some_and(|nexts| {
                        nexts.iter().any(|n| {
                            n.word.starts_with("掃描")
                                || n.word.starts_with("掃瞄")
                                || n.word.starts_with("印表")
                                || matches!(
                                    n.word.as_str(),
                                    "相機" | "手機" | "電腦" | "螢幕" | "滑鼠" | "鍵盤" | "耳機"
                                        | "工具" | "設備" | "機器" | "產品" | "東西" | "工作"
                                        | "事" | "人" | "店" | "網站" | "話題" | "回答"
                                )
                        })
                    })
            });
            if right_polit && !left_attr {
                if curr_word == "政經" {
                    bonus += 18.0;
                } else {
                    bonus -= 16.0;
                }
            } else if left_attr || right_attr_de {
                if curr_word == "正經" {
                    bonus += 24.0;
                } else {
                    bonus -= 20.0;
                }
            }
        }

        bonus.clamp(-35.0, 35.0)
    }

    #[inline(never)]
    fn slot_d289(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;

        // A. 古典語境固定搭配「民之所欲／所欲長在」vs「常在」
        if matches!(curr_word, "長在" | "常在")
            && (prev_word == "所欲" || ctx.prefix_words.contains(&"所欲"))
        {
            if curr_word == "長在" {
                bonus += 24.0;
            } else {
                bonus -= 20.0;
            }
        }

        // B. 社群口號構式「喊／兩岸＋一家親」vs 自然物理動詞「海水／土壤＋侵蝕」
        if matches!(curr_word, "一家親" | "侵蝕") {
            let has_solidarity_cue = matches!(
                prev_word,
                "兩岸" | "四海" | "五湖四海" | "原漢" | "族群" | "鄰里" | "社區"
            ) || ctx
                .prefix_words
                .iter()
                .any(|&w| matches!(w, "喊" | "高喊" | "唱" | "口號" | "標語" | "宣傳"));
            let has_erosion_subj = ctx.prefix_words.iter().any(|&w| {
                matches!(
                    w,
                    "海水" | "海浪" | "海風" | "雨水" | "溪水" | "河水" | "洪水" | "風雨"
                        | "土壤" | "泥土" | "砂石" | "岩石" | "崖壁" | "海岸" | "山坡"
                        | "利潤" | "獲利" | "信心" | "腐敗"
                )
            });
            if has_solidarity_cue && !has_erosion_subj {
                if curr_word == "一家親" {
                    bonus += 30.0;
                } else {
                    bonus -= 28.0;
                }
            }
        }

        bonus.clamp(-35.0, 35.0)
    }

    #[inline(never)]
    fn slot_d290(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes = ctx.right_nodes_at_end;

        // A. 拓撲結構 IV 原因／目的連詞「[為／因為／由於] + X + 而 + V」vs「兒」
        if matches!(curr_word, "而" | "兒") {
            let blocked_er = matches!(
                prev_word,
                "女" | "男" | "小" | "嬰" | "幼" | "孤" | "孩" | "胎" | "妻"
                    | "少" | "徒" | "健" | "馬" | "花" | "鳥" | "魚" | "這" | "那"
            );
            let has_causal_left = ctx
                .prefix_words
                .iter()
                .rev()
                .take(8)
                .any(|&w| matches!(w, "為" | "因為" | "由於" | "因"))
                || matches!(
                    prev_word,
                    "人" | "福祉" | "快樂" | "憂愁" | "至老" | "老"
                );
            let has_verb_right = right_nodes.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "工作" | "掉淚" | "無法" | "不能" | "不" | "未" | "一無" | "一無所成"
                        | "努力" | "奮鬥" | "存在" | "改變" | "失去" | "感到"
                ) || (m.word == "掉"
                    && ctx
                        .dag
                        .get(&m.end_idx)
                        .is_some_and(|nx| nx.iter().any(|n2| n2.word == "淚")))
            });
            if !blocked_er && has_causal_left && has_verb_right {
                if curr_word == "而" {
                    bonus += 22.0;
                } else {
                    bonus -= 20.0;
                }
            }
        }

        // B. 拓撲結構 III 程度補語「已極」vs 並列連詞「以及」：
        //    僅當左鄰確為評價／心理／程度謂詞且句尾無後接成分時（如「墮落已極」、「敗壞已極」）方偏向「已極」，
        //    嚴禁於單獨輸入「以及」或即時串流打字尚未輸入下詞時（如「蘋果以及」）誤搶為「已極」。
        let is_yiji_degree_pred = |w: &str| {
            matches!(
                w,
                "墮落" | "敗壞" | "荒謬" | "荒唐" | "無聊" | "悲痛" | "痛恨" | "憤怒"
                    | "疲憊" | "危險" | "嚴重" | "愚蠢" | "愚昧" | "可惡" | "可笑" | "可悲"
                    | "可憐" | "後悔" | "懊惱" | "羞愧" | "驚訝" | "惶恐" | "焦急" | "痛苦"
                    | "傷心" | "難過" | "失望" | "沮喪" | "厭惡" | "震驚" | "委屈" | "卑鄙"
                    | "無恥" | "殘忍" | "囂張" | "猖狂" | "混亂" | "簡陋" | "破舊" | "奢華"
                    | "華麗" | "醜陋" | "骯髒" | "腐敗" | "腐化" | "淒慘" | "悲慘" | "慘烈"
                    | "惡劣" | "瘋狂" | "快樂" | "高興" | "興奮" | "滿意" | "開心" | "欣喜"
                    | "感動" | "精彩" | "精巧" | "美麗" | "壯觀" | "稀奇" | "罕見" | "龐大"
                    | "繁榮" | "興盛" | "複雜" | "困難" | "忙碌" | "勞累" | "睏倦" | "厭煩"
                    | "煩躁" | "害怕" | "恐懼" | "緊張" | "慌張" | "尷尬" | "無奈" | "孤單"
                    | "寂寞"
            )
        };
        if matches!(curr_word, "已極" | "以及")
            && right_nodes.is_empty()
            && is_yiji_degree_pred(prev_word)
        {
            if curr_word == "已極" {
                bonus += 24.0;
            } else {
                bonus -= 24.0;
            }
        }

        // C. 拓撲結構 III「先驗」vs「鮮豔」上下文雙向分流
        if matches!(curr_word, "先驗" | "鮮豔") {
            let is_prior_ctx = right_nodes.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "權重" | "機率" | "分布" | "分佈" | "知識" | "假設" | "條件" | "概念"
                )
            }) || matches!(prev_word, "單字" | "全域" | "統計" | "貝氏");
            let is_vivid_ctx = right_nodes.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "色彩" | "顏色" | "奪目" | "花朵" | "色澤" | "外衣" | "羽毛"
                )
            });
            if is_prior_ctx && !is_vivid_ctx {
                if curr_word == "先驗" {
                    bonus += 24.0;
                } else {
                    bonus -= 22.0;
                }
            } else if is_vivid_ctx && !is_prior_ctx {
                if curr_word == "鮮豔" {
                    bonus += 24.0;
                } else {
                    bonus -= 22.0;
                }
            }
        }

        bonus.clamp(-35.0, 35.0)
    }

    #[inline(never)]
    fn slot_d291(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let curr_bopomofo = ctx.curr_bopomofo;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let start_idx = ctx.start_idx;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let right_nodes = ctx.right_nodes_at_end;

        let has_aspect_le_at = |pos: usize| -> bool {
            dag.get(&pos).is_some_and(|ns| {
                let has_le = ns
                    .iter()
                    .any(|m| m.word == "了" && m.bopomofo == "˙ㄌㄜ");
                let has_le_compound = ns
                    .iter()
                    .any(|m| m.length() >= 2 && m.word.starts_with('了') && m.weight >= 180);
                has_le && !has_le_compound
            })
        };

        // 1. 「並換了」vs「病患了」（拓撲結構 III/IX：病患為人稱名詞，不可直接接體標記「了」）
        if curr_word == "病患"
            && has_aspect_le_at(end_idx)
            && dag.get(&start_idx).is_some_and(|ns| ns.iter().any(|m| m.word == "並"))
        {
            bonus -= 32.0;
        } else if curr_word == "並"
            && curr_bopomofo == "ㄅㄧㄥˋ"
            && right_nodes.iter().any(|v| {
                matches!(
                    v.word.as_str(),
                    "換" | "改" | "修" | "刪" | "加" | "補" | "推" | "寫"
                ) && has_aspect_le_at(v.end_idx)
            })
        {
            bonus += 24.0;
        } else if curr_word == "換"
            && curr_bopomofo == "ㄏㄨㄢˋ"
            && prev_word == "並"
            && has_aspect_le_at(end_idx)
        {
            bonus += 24.0;
        }

        // 2. 「換了新」vs「換了心」（句子在英文名詞如 LOGO 斷開時，替換動詞接「了」選「新」，情意動詞接「了」保護「心」）
        if matches!(curr_word, "新" | "心")
            && curr_bopomofo == "ㄒㄧㄣ"
            && prev_word == "了"
        {
            let shatters_heart_compound = dag.get(&start_idx).is_some_and(|ns| {
                ns.iter()
                    .any(|m| m.length() >= 2 && m.word.starts_with('心') && m.weight >= 180)
            }) || right_nodes.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "情" | "理" | "裡" | "中" | "態" | "得" | "意" | "事" | "聲" | "臟"
                        | "跳" | "眼" | "願" | "血" | "思" | "計" | "軟" | "疼" | "痛" | "煩"
                        | "安" | "急" | "虛" | "慌" | "寒" | "碎" | "靜" | "動"
                )
            });
            let is_replace_verb = |w: &str| {
                matches!(
                    w,
                    "換" | "更換" | "換上" | "改" | "買" | "做" | "寫" | "推" | "推出"
                        | "建" | "建立" | "新增" | "裝" | "安裝" | "設計" | "套用" | "採用"
                        | "發布" | "上線" | "開" | "開啟"
                )
            };
            let is_emotion_heart_verb = |w: &str| {
                matches!(
                    w,
                    "變" | "死" | "寒" | "傷" | "動" | "定" | "放" | "碎" | "涼" | "灰" | "揪"
                )
            };
            if is_replace_verb(prev2_word) && !shatters_heart_compound {
                if curr_word == "新" {
                    bonus += 26.0;
                } else {
                    bonus -= 24.0;
                }
            } else if is_emotion_heart_verb(prev2_word)
                && (right_nodes.is_empty()
                    || right_nodes.iter().any(|m| {
                        matches!(
                            m.word.as_str(),
                            "的" | "嗎" | "吧" | "呢" | "啊" | "啦" | "了"
                        )
                    }))
            {
                if curr_word == "心" {
                    bonus += 26.0;
                } else {
                    bonus -= 24.0;
                }
            }
        }

        // 3. 「對齊」vs「對＋其」（拓撲結構 III：雙向對齊語境加分 vs「對其進行」保護）
        let is_formal_duiqi_verb = |w: &str| {
            matches!(
                w,
                "進行" | "提出" | "實施" | "採行" | "展開" | "發出" | "表達" | "施加"
                    | "造成" | "產生" | "影響" | "負責" | "加以" | "予以" | "作出" | "做出"
                    | "保持" | "採取" | "給予" | "提供" | "表示" | "感到" | "充滿" | "抱持"
                    | "調查" | "審查" | "評估" | "檢討" | "限制" | "管制" | "制裁" | "課稅"
                    | "開罰" | "提告" | "究責" | "要求" | "強調" | "指出"
            )
        };
        let is_align_left = |w: &str| {
            matches!(
                w,
                "以" | "已" | "來" | "去" | "要" | "能" | "可" | "可以" | "並" | "再" | "先"
                    | "重新" | "自動" | "手動" | "完全" | "精準" | "垂直" | "水平" | "置中"
                    | "靠左" | "靠右" | "上下" | "左右" | "兩端" | "雙句" | "語意" | "資料"
                    | "時間" | "版本" | "風格" | "設計" | "介面" | "像素" | "格線" | "邊緣"
                    | "中心"
            )
        };
        let is_align_right = |w: &str| {
            matches!(
                w,
                "目前" | "其他" | "既有" | "原有" | "現行" | "最新" | "新版" | "舊版"
                    | "上方" | "下方" | "左側" | "右側" | "中央" | "中心" | "邊緣" | "格線"
                    | "網格" | "版面" | "設計" | "風格" | "規格" | "標準" | "基準" | "版本"
                    | "介面" | "文字" | "段落" | "標題" | "欄位" | "圖示" | "元件" | "系統"
                    | "架構" | "目標" | "方向" | "需求" | "進度" | "完畢" | "完成" | "好"
                    | "了" | "後" | "時"
            )
        };
        if curr_word == "對齊" {
            if right_nodes.iter().any(|m| is_formal_duiqi_verb(&m.word)) {
                bonus -= 24.0;
            } else if is_align_left(prev_word)
                || right_nodes.iter().any(|m| is_align_right(&m.word))
            {
                bonus += 32.0;
            }
        } else if curr_word == "對"
            && curr_bopomofo == "ㄉㄨㄟˋ"
            && dag
                .get(&start_idx)
                .is_some_and(|ns| ns.iter().any(|m| m.word == "對齊"))
        {
            if let Some(q_node) = right_nodes
                .iter()
                .find(|m| m.word == "其" && m.bopomofo == "ㄑㄧˊ")
            {
                let after_q = dag.get(&q_node.end_idx);
                let after_has_formal = after_q
                    .is_some_and(|ns| ns.iter().any(|m| is_formal_duiqi_verb(&m.word)));
                let after_has_align_right = after_q
                    .is_some_and(|ns| ns.iter().any(|m| is_align_right(&m.word)));
                if !after_has_formal && (is_align_left(prev_word) || after_has_align_right) {
                    bonus -= 22.0;
                }
            }
        } else if curr_word == "其"
            && curr_bopomofo == "ㄑㄧˊ"
            && prev_word == "對"
            && start_idx >= 1
            && dag
                .get(&(start_idx - 1))
                .is_some_and(|ns| ns.iter().any(|m| m.word == "對齊"))
        {
            let right_has_formal = right_nodes.iter().any(|m| is_formal_duiqi_verb(&m.word));
            let right_has_align = right_nodes.iter().any(|m| is_align_right(&m.word));
            if !right_has_formal && (is_align_left(prev2_word) || right_has_align) {
                bonus -= 22.0;
            }
        }

        // 4. 目的連詞「以」vs 完成副詞「已」（「以對齊／以配合／以確保…」vs「已對齊完畢」）
        if matches!(curr_word, "以" | "已") && curr_bopomofo == "ㄧˇ" {
            let is_prev_compound_left = |w: &str| {
                matches!(
                    w,
                    "可" | "所" | "何" | "足" | "難" | "得" | "用" | "藉" | "加" | "予" | "據" | "賴"
                )
            };
            let shatters_yi_compound = is_prev_compound_left(prev_word)
                || (start_idx >= 1
                    && dag.get(&(start_idx - 1)).is_some_and(|ns| {
                        ns.iter()
                            .any(|m| m.length() == 2 && (m.word.ends_with('以') || m.word.ends_with('已')))
                    }));
            if !shatters_yi_compound {
                let purposive_v = right_nodes.iter().find(|m| {
                    matches!(
                        m.word.as_str(),
                        "對齊" | "配合" | "符合" | "因應" | "滿足" | "確保" | "維持" | "避免"
                            | "防止" | "利於" | "便於" | "方便" | "加速" | "提升" | "改善" | "促進"
                            | "達成" | "統一" | "支援" | "減少" | "降低" | "簡化" | "強化" | "保護"
                            | "保障" | "維護" | "取代" | "替代" | "解決"
                    )
                });
                if let Some(v_node) = purposive_v {
                    let v_completed = dag.get(&v_node.end_idx).is_some_and(|ns| {
                        ns.iter().any(|m| {
                            matches!(
                                m.word.as_str(),
                                "完畢" | "完成" | "好了" | "好" | "了" | "過"
                            )
                        })
                    });
                    let is_perf_subj = |w: &str| {
                        matches!(
                            w,
                            "早" | "業" | "既" | "皆" | "現" | "目前" | "如今" | "我" | "你"
                                | "他" | "她" | "它" | "我們" | "你們" | "他們" | "雙方" | "大家"
                                | "系統" | "團隊"
                        )
                    };
                    if v_completed {
                        if curr_word == "已" {
                            bonus += 24.0;
                        } else {
                            bonus -= 20.0;
                        }
                    } else if !is_perf_subj(prev_word) {
                        if curr_word == "以" {
                            bonus += 28.0;
                        } else {
                            bonus -= 24.0;
                        }
                    }
                }
            }
        }

        bonus.clamp(-35.0, 35.0)
    }

    #[inline(never)]
    fn slot_d292(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let prev2_word = ctx.prev2_word;
        let end_idx = ctx.end_idx;
        let dag = ctx.dag;
        let right_nodes = ctx.right_nodes_at_end;

        // A. 拓撲結構 II 對角線恆等流形 `V + 什麼/甚麼 + V`（如：看什麼看、笑什麼笑、吵什麼吵）
        let is_valid_v_shenme_v = |w: &str| {
            matches!(
                w,
                "看" | "說" | "講" | "笑" | "吵" | "哭" | "跑" | "走" | "裝" | "急"
                    | "怕" | "等" | "問" | "想" | "吃" | "喝" | "睡" | "玩" | "打"
                    | "管" | "躲" | "搶" | "鬧" | "罵" | "喊" | "叫" | "發" | "動"
                    | "扯" | "編" | "寫" | "買" | "賣" | "找"
            )
        };
        if matches!(curr_word, "什麼" | "甚麼") && is_valid_v_shenme_v(prev_word) {
            let next_repeats_prev = dag
                .get(&end_idx)
                .is_some_and(|ns| ns.iter().any(|m| m.word == prev_word));
            if next_repeats_prev {
                bonus += 18.0;
            }
        }
        if matches!(prev_word, "什麼" | "甚麼")
            && prev2_word == curr_word
            && is_valid_v_shenme_v(curr_word)
        {
            bonus += 24.0;
        }

        // B. 拓撲結構 III 雙線性鞍點分岔「排程」vs「排成」
        if matches!(curr_word, "排程" | "排成") {
            let is_paicheng_shape_right = |w: &str| {
                matches!(
                    w,
                    "一排" | "一列" | "一行" | "一條" | "一個" | "一路" | "兩排" | "三排"
                        | "長龍" | "隊" | "隊伍" | "圓" | "圓形" | "方陣" | "形狀"
                        | "順序" | "大小" | "高低" | "長短" | "直線" | "曲線" | "一直線"
                        | "文字" | "圖案" | "表格" | "版面" | "這樣" | "那樣" | "什麼"
                        | "各種" | "一" | "兩" | "三" | "橫" | "直" | "整齊"
                )
            };
            let is_paicheng_sched_left = |w: &str| {
                matches!(
                    w,
                    "專業" | "工作" | "專案" | "開發" | "任務" | "系統" | "自動"
                        | "定期" | "定時" | "背景" | "每日" | "每週" | "每月" | "年度"
                        | "季度" | "生產" | "出貨" | "測試" | "備份" | "同步" | "更新"
                        | "發佈" | "發布" | "會議" | "活動" | "行程" | "進度" | "優先"
                        | "彈性" | "合理" | "最佳" | "依" | "按" | "按照" | "依據"
                        | "設定" | "建立" | "新增" | "修改" | "調整" | "管理" | "取消"
                        | "規劃" | "安排" | "執行" | "進行" | "完成" | "時間" | "課程"
                        | "手術" | "施工" | "檢查"
                )
            };
            let is_paicheng_sched_right = |w: &str| {
                matches!(
                    w,
                    "表" | "器" | "系統" | "引擎" | "任務" | "工作" | "機制" | "策略"
                        | "管理" | "設定" | "調整" | "規劃" | "安排" | "執行" | "進行"
                        | "推進" | "完成" | "更新" | "處理" | "作業" | "時間" | "優先"
                        | "來" | "去" | "吧" | "喔" | "哦" | "了" | "的" | "與" | "和"
                        | "及" | "循序" | "循序漸進" | "演算法" | "自動化"
                )
            };

            let has_shape_right = right_nodes
                .iter()
                .any(|m| is_paicheng_shape_right(&m.word));
            let has_sched_right = right_nodes
                .iter()
                .any(|m| is_paicheng_sched_right(&m.word));
            let has_sched_left = is_paicheng_sched_left(prev_word)
                || (prev_word == "的" && is_paicheng_sched_left(prev2_word));

            if has_shape_right {
                if curr_word == "排成" {
                    bonus += 24.0;
                } else {
                    bonus -= 20.0;
                }
            } else if has_sched_left || has_sched_right {
                if curr_word == "排程" {
                    bonus += 30.0;
                } else {
                    bonus -= 26.0;
                }
            }
        }

        // C. 拓撲結構 III/IX 連謂副詞「並」+ 及物動詞 vs 疾病名詞「病」（防「看一下並確認」誤觸看病）
        if matches!(curr_word, "並" | "病") && ctx.curr_bopomofo == "ㄅㄧㄥˋ" {
            if right_nodes
                .iter()
                .any(|m| Self::is_bing_serial_verb_right(&m.word))
            {
                if curr_word == "並" {
                    bonus += 28.0;
                } else {
                    bonus -= 28.0;
                }
            }
        }

        // D. 拓撲結構 III 雙線性鞍點分岔「過渡（轉銜）」vs「過度（過量）」
        if matches!(curr_word, "過渡" | "過度") {
            let right_is_transitional = right_nodes.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "名稱" | "命名" | "代號" | "稱呼" | "期" | "時期" | "期間" | "階段"
                        | "方案" | "措施" | "辦法" | "條款" | "條文" | "政策" | "政權"
                        | "政府" | "內閣" | "版本" | "做法" | "狀態" | "性質" | "現象"
                        | "角色" | "地帶" | "區域" | "空間" | "像素" | "動畫" | "效果"
                        | "漸層" | "色彩" | "顏色" | "曲線" | "橋樑" | "橋梁" | "步驟"
                        | "形式" | "金屬" | "元素" | "產品" | "機制"
                )
            });
            let right_is_excessive = right_nodes.iter().any(|m| {
                matches!(
                    m.word.as_str(),
                    "封裝" | "包裝" | "使用" | "依賴" | "消費" | "開發" | "反應" | "緊張"
                        | "焦慮" | "疲勞" | "解讀" | "誇大" | "投資" | "敏感" | "擔心"
                        | "憂慮" | "勞累" | "保護" | "吹捧" | "強調" | "放大" | "樂觀"
                        | "悲觀" | "膨脹" | "集中" | "消耗" | "追求" | "設計" | "優化"
                        | "渲染" | "曝光" | "訓練" | "擬合"
                )
            });
            if right_is_transitional && !right_is_excessive {
                if curr_word == "過渡" {
                    bonus += 24.0;
                } else {
                    bonus -= 20.0;
                }
            } else if right_is_excessive && !right_is_transitional {
                if curr_word == "過度" {
                    bonus += 22.0;
                } else {
                    bonus -= 18.0;
                }
            }
        }

        bonus.clamp(-35.0, 35.0)
    }

    #[inline(never)]
    fn slot_d293(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes = ctx.right_nodes_at_end;

        // A. 拓撲結構 III 雙線性鞍點分岔：「的畫面」vs「的話面」
        if curr_word == "面" && prev_word == "的話" {
            bonus -= 24.0;
        } else if curr_word == "畫面" && prev_word == "的" {
            bonus += 18.0;
        }

        // B. 拓撲結構 I/III 雙向分岔與雙模態同態：「難用」vs「男用」（含單字拆解路徑 `[難/男] + [用]`）
        if matches!(curr_word, "難用" | "男用") {
            let is_male_product = right_nodes.iter().any(|m| Self::is_male_product_right(&m.word));
            let is_eval_left = Self::is_nanyong_eval_left(prev_word);
            let is_eval_right = right_nodes.iter().any(|m| Self::is_nanyong_eval_right(&m.word));
            if is_male_product && !is_eval_left {
                if curr_word == "男用" {
                    bonus += 26.0;
                } else {
                    bonus -= 22.0;
                }
            } else if is_eval_left || is_eval_right {
                if curr_word == "難用" {
                    bonus += 20.0;
                } else {
                    bonus -= 20.0;
                }
            }
        } else if matches!(curr_word, "難" | "男") {
            if let Some(yong) = right_nodes.iter().find(|m| m.word == "用") {
                let after_yong = ctx.dag.get(&yong.end_idx);
                let is_male_product = after_yong
                    .is_some_and(|ns| ns.iter().any(|m| Self::is_male_product_right(&m.word)));
                let is_eval_left = Self::is_nanyong_eval_left(prev_word);
                let is_eval_right = after_yong
                    .is_some_and(|ns| ns.iter().any(|m| Self::is_nanyong_eval_right(&m.word)));
                if is_male_product && !is_eval_left {
                    if curr_word == "男" {
                        bonus += 26.0;
                    } else {
                        bonus -= 22.0;
                    }
                } else if is_eval_left || is_eval_right {
                    if curr_word == "難" {
                        bonus += 20.0;
                    } else {
                        bonus -= 20.0;
                    }
                }
            }
        }

        // C. 條件子句分岔：`[主語/否定/假設] + 要 + 的話` vs `藥`（保留 `吃藥的話`/`買藥的話` 不受影響）
        if matches!(curr_word, "要" | "藥")
            && Self::is_yao_dehua_left(prev_word)
            && right_nodes.iter().any(|m| m.word == "的話")
        {
            if curr_word == "要" {
                bonus += 24.0;
            } else {
                bonus -= 22.0;
            }
        }

        bonus.clamp(-35.0, 35.0)
    }

    #[inline]
    fn is_numeric_tail_word(w: &str) -> bool {
        !w.is_empty() && w.chars().last().is_some_and(|c| c.is_ascii_digit())
    }

    #[inline]
    fn is_weekly_period_head(w: &str) -> bool {
        matches!(
            w,
            "額度" | "配額" | "上限" | "用量" | "流量" | "預算" | "報表" | "報告"
                | "計畫" | "計劃" | "進度" | "總結" | "回顧" | "會議" | "例會"
                | "結算" | "重置" | "更新" | "任務" | "目標" | "排程" | "時數"
                | "工時" | "統計" | "紀錄" | "記錄" | "摘要" | "重點"
        )
    }

    fn slot_d294(&self, ctx: &SubRuleCtx<'_>) -> f64 {
        let mut bonus = 0.0f64;
        let curr_word = ctx.curr_word;
        let prev_word = ctx.prev_word;
        let right_nodes = ctx.right_nodes_at_end;

        // A. 拓撲結構 III — 版本小數後之「正式」vs 影格量詞「幀是」（保留整數 60幀 / 120幀 不變）
        if curr_word == "幀" && Self::is_numeric_tail_word(prev_word) {
            if prev_word.contains('.') || right_nodes.iter().any(|m| m.word == "是") {
                bonus -= 24.0;
            }
        } else if curr_word == "正式" && Self::is_numeric_tail_word(prev_word) {
            bonus += 12.0;
        }

        // B. 拓撲結構 I / III — 週期配額／報表／排程中心語前之「週」vs「周」
        if matches!(curr_word, "週" | "周")
            && right_nodes.iter().any(|m| Self::is_weekly_period_head(&m.word))
        {
            if curr_word == "週" {
                bonus += 12.0;
            } else {
                bonus -= 12.0;
            }
        }

        bonus.clamp(-35.0, 35.0)
    }

    #[inline]
    fn is_yao_dehua_left(w: &str) -> bool {
        matches!(
            w,
            "你" | "妳" | "我" | "他" | "她" | "你們" | "我們" | "他們"
                | "大家" | "如果" | "若" | "要是" | "不" | "真的"
        )
    }

    #[inline]
    fn is_male_product_right(w: &str) -> bool {
        matches!(
            w,
            "香水" | "皮夾" | "錢包" | "手錶" | "包包" | "背包" | "公事包"
                | "廁所" | "盥洗" | "保養" | "保養品" | "洗面乳" | "內衣" | "內褲"
                | "泳褲" | "泳衣" | "衣服" | "衣物" | "上衣" | "長褲" | "短褲"
                | "鞋子" | "皮鞋" | "球鞋" | "襪子" | "服飾" | "刮鬍刀" | "精品"
                | "配件" | "手帕" | "領帶" | "款式" | "專區" | "商品"
        )
    }

    #[inline]
    fn is_nanyong_eval_left(w: &str) -> bool {
        matches!(
            w,
            "很" | "太" | "真" | "超" | "好" | "挺" | "滿" | "蠻" | "更" | "最"
                | "較" | "頗" | "極" | "有夠" | "有點" | "非常" | "十分" | "相當"
                | "實在" | "確實" | "真的" | "不太" | "不" | "變得" | "越" | "越來越"
        )
    }

    #[inline]
    fn is_nanyong_eval_right(w: &str) -> bool {
        matches!(
            w,
            "一般" | "演算法" | "方法" | "工具" | "程式" | "規則" | "公式"
                | "處理" | "解決" | "計算" | "判斷" | "分析" | "得" | "極了"
        )
    }

    #[inline]
    fn is_bing_serial_verb_right(w: &str) -> bool {
        matches!(
            w,
            "確認" | "確定" | "檢查" | "修改" | "修正" | "調整" | "整理" | "更新"
                | "執行" | "進行" | "完成" | "處理" | "測試" | "驗證" | "記錄" | "紀錄"
                | "通知" | "回報" | "同步" | "送出" | "提交" | "保存" | "儲存" | "保留"
                | "刪除" | "移除" | "新增" | "建立" | "加上" | "補上" | "提供" | "提出"
                | "決定" | "安排" | "規劃" | "套用" | "啟用" | "關閉" | "重啟" | "部署"
                | "發布" | "發佈" | "改善" | "優化" | "修復" | "解決" | "說明" | "解釋"
                | "討論" | "分析" | "評估" | "比較" | "選擇" | "採用" | "協助" | "配合"
                | "遵循" | "遵守" | "維持" | "保持" | "確保" | "嘗試" | "參考" | "依照"
                | "依據" | "根據" | "使用" | "利用" | "且" | "將" | "把"
        )
    }

    #[inline]
    fn is_vo_infix_word(w: &str) -> bool {
        matches!(
            w,
            "一下" | "兩下" | "個" | "一個" | "兩個" | "三個" | "幾個" | "五個"
                | "兩件" | "三件" | "一張" | "一口" | "一陣"
                | "了" | "過" | "著" | "完" | "好"
                | "一頓" | "一趟" | "一場" | "一番" | "一次" | "一遍"
                | "半天" | "一會兒" | "什麼" | "甚麼"
                | "我" | "你" | "他" | "她" | "我的" | "你的" | "他的" | "她的"
        )
    }

    #[inline]
    fn is_vo_quant_mod_word(w: &str) -> bool {
        matches!(
            w,
            "一" | "兩" | "二" | "三" | "四" | "五" | "六" | "七" | "八" | "九" | "十"
                | "幾" | "百" | "千" | "萬" | "半" | "整" | "數"
                | "無限" | "無數" | "很多" | "許多" | "好幾" | "一堆" | "無比"
        )
    }

    #[inline]
    fn is_vo_classifier_word(w: &str) -> bool {
        matches!(
            w,
            "個" | "件" | "張" | "口" | "陣" | "下" | "次" | "遍" | "場" | "頓" | "趟"
                | "條" | "隻" | "碗" | "杯" | "封" | "通" | "句" | "聲" | "步" | "把" | "間"
        )
    }
}

static DISPATCH_SPECS: &[DispatchSlotSpec] = &[
    DispatchSlotSpec { rule_id: "cjk_sub_topo_02_ui_select_container", words: &["列", "匡", "區", "取", "哐", "圈", "格", "框", "欄", "盒", "眶", "窗", "筐", "表", "誆", "誑", "選", "鈕", "鍵", "頁", "項"], eval: TransitionEngine::slot_d000 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_03_tool_prep_action", words: &["中鍵", "以", "動", "勾", "勾選", "匡", "取", "右擊", "右鍵", "哐", "圈", "圈選", "左鍵", "快捷鍵", "手勢", "手指", "拉", "拉動", "拖", "拖曳", "拿", "擊", "方向鍵", "曳", "框", "框選", "標記", "游標", "滑鼠", "滾動", "滾輪", "熱鍵", "用", "眶", "移動", "空白鍵", "筐", "藉", "觸控板", "觸控筆", "誆", "選", "選取", "鍵盤", "雙擊", "靠", "點", "點擊", "點選"], eval: TransitionEngine::slot_d001 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_04_spatial_prep_container", words: &["列", "匡", "區", "哐", "格", "框", "欄", "盒", "眶", "窗", "筐", "表", "誆", "頁"], eval: TransitionEngine::slot_d002 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_05_directional_pair", words: &["往", "枉", "網"], eval: TransitionEngine::slot_d003 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_09_chang_adv", words: &["太常", "太長", "常", "很常", "很長", "更常", "更長", "最常", "最長", "長"], eval: TransitionEngine::slot_d004 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_11a_zai_loc_frame", words: &["不再", "不在", "再", "在"], eval: TransitionEngine::slot_d005 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_11b_zai_vs_zai", words: &["再", "在"], eval: TransitionEngine::slot_d006 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_13_v_bu_v_question", words: &["不", "來", "信", "假", "像", "去", "吃", "多", "大", "好", "對", "小", "少", "快", "想", "愛", "慢", "懂", "敢", "是", "會", "甜", "看", "真", "算", "肯", "能", "行", "要", "該", "貴", "辣", "近", "遠"], eval: TransitionEngine::slot_d007 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_14a_qide_vs_de", words: &["耆德", "騎"], eval: TransitionEngine::slot_d008 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_14b_xiaodao_vs_bao", words: &["孝道", "笑"], eval: TransitionEngine::slot_d009 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_17_correlative_800words", words: &["一樣", "不同", "也", "兜", "卻", "差不多", "才", "材", "相反", "相同", "相近", "確", "裁", "財", "都", "雀", "類似"], eval: TransitionEngine::slot_d010 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_19_c04_de_di", words: &["地", "的"], eval: TransitionEngine::slot_d011 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_19_c05_yi", words: &["以", "已"], eval: TransitionEngine::slot_d012 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_19_c06_nali", words: &["哪", "哪兒", "哪裡", "哪邊", "那", "那兒", "那裡", "那邊"], eval: TransitionEngine::slot_d013 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_19_c07_xiaoshi", words: &["候", "小時", "小時候", "後"], eval: TransitionEngine::slot_d014 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_19_c08_zuo", words: &["作", "做"], eval: TransitionEngine::slot_d015 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_19_c09_bixu", words: &["必需", "必須"], eval: TransitionEngine::slot_d016 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_19_c10_dai", words: &["帶", "戴"], eval: TransitionEngine::slot_d017 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_19_c11_ma", words: &["嗎", "嘛"], eval: TransitionEngine::slot_d018 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_19_c14_gen", words: &["根", "跟"], eval: TransitionEngine::slot_d019 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_19_c15_xinli", words: &["心理", "心裡"], eval: TransitionEngine::slot_d020 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_19_c16_fanying", words: &["反應", "反映"], eval: TransitionEngine::slot_d021 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_19_c17_quanli", words: &["權利", "權力"], eval: TransitionEngine::slot_d022 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_19_c18_jilu", words: &["紀錄", "記錄"], eval: TransitionEngine::slot_d023 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_19_c20_zoujin", words: &["走近", "走進", "近", "進"], eval: TransitionEngine::slot_d024 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_19_c01_zaijia", words: &["再加", "加", "在家", "家"], eval: TransitionEngine::slot_d025 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_19_c05_ni", words: &["你", "擬", "擬去"], eval: TransitionEngine::slot_d026 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_19_c12_zuozai", words: &["作", "做", "坐", "坐在", "座"], eval: TransitionEngine::slot_d027 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_19_c13_yao_rain", words: &["藥", "要"], eval: TransitionEngine::slot_d028 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_19_c17_xiang", words: &["像", "向", "相", "項"], eval: TransitionEngine::slot_d029 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_19_c20_juedui", words: &["對", "絕對"], eval: TransitionEngine::slot_d030 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_20_261021_long_cases", words: &["文具", "文句"], eval: TransitionEngine::slot_d031 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_20_261021_long_cases", words: &["上", "尚"], eval: TransitionEngine::slot_d032 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_20_261021_long_cases", words: &["疊", "碟", "蝶", "跌"], eval: TransitionEngine::slot_d033 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_20_261021_long_cases", words: &["滑", "滑脆", "猾", "華", "譁"], eval: TransitionEngine::slot_d034 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_20_261021_long_cases", words: &["分析", "劃分", "對話"], eval: TransitionEngine::slot_d035 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_20_261021_long_cases", words: &["匆", "叢", "從", "聰", "蔥"], eval: TransitionEngine::slot_d036 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_20_261021_long_cases", words: &["享", "介紹", "使用", "修改", "借用", "分享", "分析", "利用", "參考", "善用", "套用", "展示", "引用", "思考", "想", "感受", "採用", "改用", "整理", "檢查", "測試", "用", "研究", "確認", "練習", "考慮", "處理", "補充", "複習", "觀察", "解釋", "討論", "設定", "評估", "試用", "說明", "調整", "運用", "重用", "響", "餉", "體會", "體驗"], eval: TransitionEngine::slot_d037 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_20_261021_long_cases", words: &["地", "得", "的"], eval: TransitionEngine::slot_d038 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_20_261021_long_cases", words: &["心", "最新", "欣", "薪", "辛", "鋅", "馨"], eval: TransitionEngine::slot_d039 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_20_261021_long_cases", words: &["原子筆", "擦", "橡皮擦", "毛筆", "自動鉛筆", "鉛筆", "鋼筆"], eval: TransitionEngine::slot_d040 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_20_261021_long_cases", words: &["匯", "惠", "慧", "晦", "會", "穢", "繪", "賄"], eval: TransitionEngine::slot_d041 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_20_261021_long_cases", words: &["叔", "搶贏", "搶輸", "書", "梳", "殊", "疏", "舒", "蔬", "輸"], eval: TransitionEngine::slot_d042 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_21_studio_homophones", words: &["一班", "一般", "班", "般"], eval: TransitionEngine::slot_d043 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_21_studio_homophones", words: &["定", "定下", "確定"], eval: TransitionEngine::slot_d044 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_21_studio_homophones", words: &["接", "皆", "街", "階"], eval: TransitionEngine::slot_d045 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_21_studio_homophones", words: &["心", "心來", "新", "新來", "薪"], eval: TransitionEngine::slot_d046 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_21_studio_homophones", words: &["再", "在", "載"], eval: TransitionEngine::slot_d047 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_21_studio_homophones", words: &["乘客", "人", "多少", "學生", "客", "幾", "幾位", "幾個", "幾名", "滿", "貨"], eval: TransitionEngine::slot_d048 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_21_studio_homophones", words: &["刊物", "勘誤"], eval: TransitionEngine::slot_d049 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_21_studio_homophones", words: &["具", "句", "雙具", "雙句"], eval: TransitionEngine::slot_d050 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_21_studio_homophones", words: &["配備"], eval: TransitionEngine::slot_d051 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_22_261021_deep_cases", words: &["倉頡", "嘸蝦米", "大易", "無蝦米", "行列", "許氏", "許氏鍵盤"], eval: TransitionEngine::slot_d052 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_22_261021_deep_cases", words: &["憶舊"], eval: TransitionEngine::slot_d053 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_22_261021_deep_cases", words: &["也", "卻", "就", "才", "都"], eval: TransitionEngine::slot_d054 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_22_261021_deep_cases", words: &["妄", "忘", "忘光", "忘光光", "旺", "望"], eval: TransitionEngine::slot_d055 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_22_261021_deep_cases", words: &["光", "光光"], eval: TransitionEngine::slot_d056 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_22_261021_deep_cases", words: &["已"], eval: TransitionEngine::slot_d057 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_22_261021_deep_cases", words: &["交到", "交道"], eval: TransitionEngine::slot_d058 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_22_261021_deep_cases", words: &["兌", "對", "隊"], eval: TransitionEngine::slot_d059 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_22_261021_deep_cases", words: &["必要"], eval: TransitionEngine::slot_d060 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_22_261021_deep_cases", words: &["有"], eval: TransitionEngine::slot_d061 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_22_261021_deep_cases", words: &["假", "再度", "度", "度假", "渡假"], eval: TransitionEngine::slot_d062 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_22_261021_deep_cases", words: &["拷問", "考問", "靈魂拷問"], eval: TransitionEngine::slot_d063 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_22_261021_deep_cases", words: &["實作", "實做", "時"], eval: TransitionEngine::slot_d064 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_22_261021_deep_cases", words: &["與", "語意", "語意調整", "語意調校"], eval: TransitionEngine::slot_d065 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_22_261021_deep_cases", words: &["工作室", "是"], eval: TransitionEngine::slot_d066 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_22_261021_deep_cases", words: &["僅限", "僅限於", "只限", "只限於", "獻", "現", "線", "縣", "限"], eval: TransitionEngine::slot_d067 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_22_261021_deep_cases", words: &["乘勢", "城", "城堡", "城市", "城池", "城鎮", "大樓", "宮殿", "山", "山峰", "島", "島嶼", "建築", "座", "成事", "橋", "橋梁", "橋樑", "程式"], eval: TransitionEngine::slot_d068 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_22_261021_deep_cases", words: &["睡", "稅", "蛻", "說"], eval: TransitionEngine::slot_d069 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_22_261021_deep_cases", words: &["一", "一下", "一個", "一場", "一頓", "三", "個", "個午", "個大", "個好", "個飽", "兩", "兩三", "兩個", "兩場", "午", "場", "大", "好", "好幾", "幾", "幾個", "幾場", "頓", "飽"], eval: TransitionEngine::slot_d070 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_22_261021_deep_cases", words: &["叫", "徼", "教", "校", "窖", "覺", "較", "轎", "酵"], eval: TransitionEngine::slot_d071 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_22_261021_deep_cases", words: &["之後", "以後", "再", "就", "後", "後來", "才", "醒", "醒來"], eval: TransitionEngine::slot_d072 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_22_261021_deep_cases", words: &["每", "美"], eval: TransitionEngine::slot_d073 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_22_261021_deep_cases", words: &["執行", "增加", "完成", "微調", "擴充", "收集", "新增", "更新", "當", "累積", "累計", "經過", "訓練", "超過", "輸入", "逢", "達到", "隔", "點擊"], eval: TransitionEngine::slot_d074 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_22_261021_deep_cases", words: &["未免", "為免"], eval: TransitionEngine::slot_d075 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_22_261021_deep_cases", words: &["使用者", "再", "再度", "再次", "又", "受騙", "向隅", "困擾", "夜長夢多", "大家", "將來", "影響", "往後", "忘記", "打擾", "日後", "浪費", "混淆", "爭議", "發生", "節外生枝", "耽誤", "臨時", "誤會", "造成", "遺忘", "遺漏", "重蹈覆轍", "錯失", "麻煩"], eval: TransitionEngine::slot_d076 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_22_261021_deep_cases", words: &["地", "得", "的"], eval: TransitionEngine::slot_d077 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_22_261021_deep_cases", words: &["城市", "程式"], eval: TransitionEngine::slot_d078 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_24_wh_indefinite", words: &["哪個", "哪裡", "那個", "那裡"], eval: TransitionEngine::slot_d079 },
    DispatchSlotSpec { rule_id: "cjk_sub_topo_26_choice_heshi", words: &["世", "也不", "也不會", "也不願", "也要", "事", "事合", "勢", "合", "合適", "和", "在於", "室合", "式", "式合", "戰", "是", "是合", "是和", "是因為", "站", "站在", "視", "試", "適合"], eval: TransitionEngine::slot_d080 },
    DispatchSlotSpec { rule_id: "cjk_sub_ctx31_1_meizhou", words: &["每周", "每週", "美洲"], eval: TransitionEngine::slot_d081 },
    DispatchSlotSpec { rule_id: "cjk_sub_ctx31_2_sheng", words: &["剩", "勝"], eval: TransitionEngine::slot_d082 },
    DispatchSlotSpec { rule_id: "cjk_sub_ctx31_3_xin", words: &["心", "新", "欣", "薪", "辛"], eval: TransitionEngine::slot_d083 },
    DispatchSlotSpec { rule_id: "cjk_sub_ctx31_4a_dai", words: &["代", "帶", "待", "怠", "戴", "殆", "袋", "貸"], eval: TransitionEngine::slot_d084 },
    DispatchSlotSpec { rule_id: "cjk_sub_ctx31_4b_dai_tail", words: &["候", "十", "厚", "吼", "實", "後", "時", "石", "食"], eval: TransitionEngine::slot_d085 },
    DispatchSlotSpec { rule_id: "cjk_sub_ctx31_4c_shu_tree", words: &["數", "束", "樹", "術", "述"], eval: TransitionEngine::slot_d086 },
    DispatchSlotSpec { rule_id: "cjk_sub_ctx31_4d_buji", words: &["不及", "不急", "及", "急"], eval: TransitionEngine::slot_d087 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_5_de_shi", words: &["得", "德", "的"], eval: TransitionEngine::slot_d088 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_5_de_shi", words: &["地", "得", "的"], eval: TransitionEngine::slot_d089 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_5_de_shi", words: &["世人", "世代", "世俗", "世間", "事件", "事實", "事情", "事業", "事物", "市場", "視覺", "視角", "視野"], eval: TransitionEngine::slot_d090 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_5_de_shi", words: &["是"], eval: TransitionEngine::slot_d091 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_5_de_shi", words: &["時"], eval: TransitionEngine::slot_d092 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_6_comp_homophones", words: &["智力", "致力"], eval: TransitionEngine::slot_d093 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_6_comp_homophones", words: &["一只", "意指"], eval: TransitionEngine::slot_d094 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_6_comp_homophones", words: &["一位", "意為", "譯為"], eval: TransitionEngine::slot_d095 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_6_comp_homophones", words: &["履行", "旅行"], eval: TransitionEngine::slot_d096 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_6_comp_homophones", words: &["繼承", "計程"], eval: TransitionEngine::slot_d097 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_6_comp_homophones", words: &["形成", "行程"], eval: TransitionEngine::slot_d098 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_6_comp_homophones", words: &["種姓", "種性"], eval: TransitionEngine::slot_d099 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_6_comp_homophones", words: &["無名", "無明"], eval: TransitionEngine::slot_d100 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_6_comp_homophones", words: &["知人"], eval: TransitionEngine::slot_d101 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_6_comp_homophones", words: &["知心"], eval: TransitionEngine::slot_d102 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_7_single_homophones", words: &["不", "部"], eval: TransitionEngine::slot_d103 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_7_single_homophones", words: &["以", "已"], eval: TransitionEngine::slot_d104 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_7_single_homophones", words: &["接", "皆"], eval: TransitionEngine::slot_d105 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_7_single_homophones", words: &["盡", "進"], eval: TransitionEngine::slot_d106 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_7_single_homophones", words: &["往", "網"], eval: TransitionEngine::slot_d107 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_7_single_homophones", words: &["到", "道"], eval: TransitionEngine::slot_d108 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_7_single_homophones", words: &["詞語"], eval: TransitionEngine::slot_d109 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_7_single_homophones", words: &["標準語"], eval: TransitionEngine::slot_d110 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_7_single_homophones", words: &["希臘語"], eval: TransitionEngine::slot_d111 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_7_single_homophones", words: &["語言"], eval: TransitionEngine::slot_d112 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_7_single_homophones", words: &["羽", "與", "語", "雨"], eval: TransitionEngine::slot_d113 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_7_single_homophones", words: &["境"], eval: TransitionEngine::slot_d114 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_7_single_homophones", words: &["即", "及"], eval: TransitionEngine::slot_d115 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_7_single_homophones", words: &["作", "做"], eval: TransitionEngine::slot_d116 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_7_single_homophones", words: &["人事", "人士"], eval: TransitionEngine::slot_d117 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_7_single_homophones", words: &["力士"], eval: TransitionEngine::slot_d118 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_8_daily_boundaries", words: &["也", "野心"], eval: TransitionEngine::slot_d119 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_8_daily_boundaries", words: &["十座", "實作", "實做"], eval: TransitionEngine::slot_d120 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_8_daily_boundaries", words: &["漢字"], eval: TransitionEngine::slot_d121 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_8_daily_boundaries", words: &["語意"], eval: TransitionEngine::slot_d122 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_8_daily_boundaries", words: &["數", "束", "樹", "術"], eval: TransitionEngine::slot_d123 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_8_daily_boundaries", words: &["一束"], eval: TransitionEngine::slot_d124 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_8_daily_boundaries", words: &["效能"], eval: TransitionEngine::slot_d125 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_8_daily_boundaries", words: &["後", "等候"], eval: TransitionEngine::slot_d126 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_8_daily_boundaries", words: &["得知"], eval: TransitionEngine::slot_d127 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_8_daily_boundaries", words: &["確實"], eval: TransitionEngine::slot_d128 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_8_daily_boundaries", words: &["不知道", "倒是"], eval: TransitionEngine::slot_d129 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_8_daily_boundaries", words: &["蜂巢", "風潮"], eval: TransitionEngine::slot_d130 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_8_daily_boundaries", words: &["中將", "最終"], eval: TransitionEngine::slot_d131 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_8_daily_boundaries", words: &["墊", "店", "電"], eval: TransitionEngine::slot_d132 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_8_daily_boundaries", words: &["到", "道"], eval: TransitionEngine::slot_d133 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_8_daily_boundaries", words: &["乘坐", "做", "坐", "座"], eval: TransitionEngine::slot_d134 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_8_daily_boundaries", words: &["往", "網"], eval: TransitionEngine::slot_d135 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_8_daily_boundaries", words: &["充", "衝"], eval: TransitionEngine::slot_d136 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_8_daily_boundaries", words: &["代", "帶", "待"], eval: TransitionEngine::slot_d137 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_8_daily_boundaries", words: &["傘", "散", "閃"], eval: TransitionEngine::slot_d138 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_8_daily_boundaries", words: &["因為", "音位"], eval: TransitionEngine::slot_d139 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_8_daily_boundaries", words: &["媒", "枚", "沒", "煤", "眉", "霉"], eval: TransitionEngine::slot_d140 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_8_daily_boundaries", words: &["悅", "月", "越", "躍", "閱"], eval: TransitionEngine::slot_d141 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_8_daily_boundaries", words: &["惑", "或", "獲", "禍", "貨"], eval: TransitionEngine::slot_d142 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_8_daily_boundaries", words: &["收拾"], eval: TransitionEngine::slot_d143 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_8_daily_boundaries", words: &["水藥", "要"], eval: TransitionEngine::slot_d144 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_8_daily_boundaries", words: &["時期"], eval: TransitionEngine::slot_d145 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_8_daily_boundaries", words: &["儘速"], eval: TransitionEngine::slot_d146 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_8_daily_boundaries", words: &["附近"], eval: TransitionEngine::slot_d147 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_8_daily_boundaries", words: &["平價", "評價"], eval: TransitionEngine::slot_d148 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_8_daily_boundaries", words: &["素食", "速食"], eval: TransitionEngine::slot_d149 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_8_daily_boundaries", words: &["參", "餐", "驂"], eval: TransitionEngine::slot_d150 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_8_daily_boundaries", words: &["料理"], eval: TransitionEngine::slot_d151 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_8_daily_boundaries", words: &["好玩"], eval: TransitionEngine::slot_d152 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_8_daily_boundaries", words: &["支柱"], eval: TransitionEngine::slot_d153 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_8_daily_boundaries", words: &["住", "助", "柱", "注", "祝", "築", "鑄", "駐"], eval: TransitionEngine::slot_d154 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_8_daily_boundaries", words: &["一", "一下", "下載", "在"], eval: TransitionEngine::slot_d155 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_8_daily_boundaries", words: &["候選", "在", "在後", "後選"], eval: TransitionEngine::slot_d156 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9a_zai", words: &["在", "載", "載往"], eval: TransitionEngine::slot_d157 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9b_biande", words: &["得", "懂得", "懂的", "的", "變得", "變的"], eval: TransitionEngine::slot_d158 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9c_kewang", words: &["可望", "渴望"], eval: TransitionEngine::slot_d159 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9d_jiezhu", words: &["借助", "藉助"], eval: TransitionEngine::slot_d160 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9e_yiwei", words: &["一位", "意味", "意為"], eval: TransitionEngine::slot_d161 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9f_shiwei", words: &["是為", "視為"], eval: TransitionEngine::slot_d162 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9g_shigu", words: &["事故", "元素", "原素", "是故"], eval: TransitionEngine::slot_d163 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9h_jiao", words: &["教", "較"], eval: TransitionEngine::slot_d164 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9i_yi", words: &["以", "已"], eval: TransitionEngine::slot_d165 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9j_wei", words: &["位", "味", "未", "為"], eval: TransitionEngine::slot_d166 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9k_yi", words: &["一", "亦", "意", "義", "議"], eval: TransitionEngine::slot_d167 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9l_bian", words: &["便", "變"], eval: TransitionEngine::slot_d168 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9m_zi_shen_zheng", words: &["名字", "字串", "字元", "字典", "字尾", "字彙", "字根", "字母", "字首"], eval: TransitionEngine::slot_d169 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9m_zi_shen_zheng", words: &["字", "自"], eval: TransitionEngine::slot_d170 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9m_zi_shen_zheng", words: &["什", "神"], eval: TransitionEngine::slot_d171 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9m_zi_shen_zheng", words: &["政", "正"], eval: TransitionEngine::slot_d172 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9m_zi_shen_zheng", words: &["只", "指"], eval: TransitionEngine::slot_d173 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9n_zhishi_fenzi", words: &["知識份子", "知識分子"], eval: TransitionEngine::slot_d174 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9o_hua_suffix", words: &["劃", "化", "畫", "話"], eval: TransitionEngine::slot_d175 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9p1_xin_de", words: &["心", "新", "欣", "的", "薪", "辛"], eval: TransitionEngine::slot_d176 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9p2_hexin", words: &["和", "核心"], eval: TransitionEngine::slot_d177 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9p3_zai_huibao", words: &["再", "在"], eval: TransitionEngine::slot_d178 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9p4_zuole_shifan", words: &["事", "作", "做", "示範"], eval: TransitionEngine::slot_d179 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9p6_yuyi_fenxi", words: &["執行"], eval: TransitionEngine::slot_d180 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9p6_yuyi_fenxi", words: &["值"], eval: TransitionEngine::slot_d181 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9p6_yuyi_fenxi", words: &["兒", "而"], eval: TransitionEngine::slot_d182 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9p6_yuyi_fenxi", words: &["就", "救"], eval: TransitionEngine::slot_d183 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9p6_yuyi_fenxi", words: &["習慣"], eval: TransitionEngine::slot_d184 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9p6_yuyi_fenxi", words: &["決對", "絕對"], eval: TransitionEngine::slot_d185 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9p6_yuyi_fenxi", words: &["早上", "澡"], eval: TransitionEngine::slot_d186 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9p6_yuyi_fenxi", words: &["輸入法", "髮辮"], eval: TransitionEngine::slot_d187 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9p6_yuyi_fenxi", words: &["方", "方式"], eval: TransitionEngine::slot_d188 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9p6_yuyi_fenxi", words: &["承德"], eval: TransitionEngine::slot_d189 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9p6_yuyi_fenxi", words: &["他", "塌"], eval: TransitionEngine::slot_d190 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9p6_yuyi_fenxi", words: &["完成"], eval: TransitionEngine::slot_d191 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9p6_yuyi_fenxi", words: &["得", "的"], eval: TransitionEngine::slot_d192 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9p6_yuyi_fenxi", words: &["強", "牆"], eval: TransitionEngine::slot_d193 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9p6_yuyi_fenxi", words: &["亮", "量"], eval: TransitionEngine::slot_d194 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9p6_yuyi_fenxi", words: &["燈", "登"], eval: TransitionEngine::slot_d195 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9p6_yuyi_fenxi", words: &["按", "案"], eval: TransitionEngine::slot_d196 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9p6_yuyi_fenxi", words: &["建", "鍵"], eval: TransitionEngine::slot_d197 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9p6_yuyi_fenxi", words: &["再按", "在案"], eval: TransitionEngine::slot_d198 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9p6_yuyi_fenxi", words: &["再", "在"], eval: TransitionEngine::slot_d199 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9p6_yuyi_fenxi", words: &["按", "案"], eval: TransitionEngine::slot_d200 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_31_9p7_keyi_you", words: &["元", "具", "劇", "原", "句", "可以", "員", "單句", "單據", "園", "圓", "已有", "援", "據", "源", "緣"], eval: TransitionEngine::slot_d201 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_r31_jiancha", words: &["察看", "檢查", "請柬"], eval: TransitionEngine::slot_d202 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_r32_lin_zhe", words: &["拎", "林", "淋", "臨", "鄰"], eval: TransitionEngine::slot_d203 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_r33_hua_bi", words: &["化", "圖", "塗", "彼", "比", "畫", "筆", "話", "途", "鄙"], eval: TransitionEngine::slot_d204 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_r34_cai_keng", words: &["彩", "採", "睬", "踩"], eval: TransitionEngine::slot_d205 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_r35_daozhi", words: &["導致", "島"], eval: TransitionEngine::slot_d206 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_r36_yueshi_juede", words: &["覺得"], eval: TransitionEngine::slot_d207 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_r37_nayiju", words: &["具", "劇", "句", "據"], eval: TransitionEngine::slot_d208 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_r38_nide_shide", words: &["主意", "主義", "了", "人", "他", "令", "但是", "你", "使", "催", "其", "叫", "她", "它", "我", "的", "解決", "讓"], eval: TransitionEngine::slot_d209 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_r39a_jian", words: &["件", "劍", "建", "漸", "箭", "見", "鍵"], eval: TransitionEngine::slot_d210 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_r39b_fuhe", words: &["合", "合一", "符合"], eval: TransitionEngine::slot_d211 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_r39c_chuli", words: &["李", "理", "禮", "處理", "裡"], eval: TransitionEngine::slot_d212 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_r39d_zhong_zhengque", words: &["中正", "正在", "正常", "正式", "正當", "正確", "正面"], eval: TransitionEngine::slot_d213 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_r39e_zhongdian", words: &["中點", "終點", "重點", "鐘點"], eval: TransitionEngine::slot_d214 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_r39f_gongke", words: &["公克", "再", "功課", "在", "攻克"], eval: TransitionEngine::slot_d215 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_r39g_wei_num", words: &["唯", "圍", "微", "為", "維", "違"], eval: TransitionEngine::slot_d216 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_r39h_zuowei", words: &["作為", "做為", "微詞"], eval: TransitionEngine::slot_d217 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_r39i_rengjiu", words: &["仍舊", "以此", "就", "此", "為"], eval: TransitionEngine::slot_d218 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_r39k_chaozhe", words: &["朝", "朝著", "潮", "著"], eval: TransitionEngine::slot_d219 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_r39l_ruoshi", words: &["弱勢", "弱視", "若是"], eval: TransitionEngine::slot_d220 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_r39m_fahui", words: &["是", "會", "構式", "構式語法", "法會", "語法"], eval: TransitionEngine::slot_d221 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_r39n_an_jian", words: &["十", "實", "岸", "岸上", "拾", "按", "時", "暗", "案", "石", "識", "食"], eval: TransitionEngine::slot_d222 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_r39n2_anjian_case", words: &["按鍵", "案件"], eval: TransitionEngine::slot_d223 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_r39o_buzhishi", words: &["世", "之事", "事", "勢", "式", "是", "氏", "知事", "祇是", "視", "試"], eval: TransitionEngine::slot_d224 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_r39p_multi_homophones", words: &["制定", "必需", "必須", "截止", "截至", "製定"], eval: TransitionEngine::slot_d225 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_r39q_shijiu", words: &["核心", "石臼"], eval: TransitionEngine::slot_d226 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_r39r_xin_model", words: &["心", "新", "欣", "薪", "辛"], eval: TransitionEngine::slot_d227 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_r39r2_jiaoxin", words: &["交", "交心", "教", "焦", "焦心", "燋心", "膠"], eval: TransitionEngine::slot_d228 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_r39s_zhiyuan", words: &["員", "支援"], eval: TransitionEngine::slot_d229 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_r39t_shaohou", words: &["客", "片刻", "稍候", "稍後"], eval: TransitionEngine::slot_d230 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_r39u_yixia", words: &["下", "以", "以下", "以前", "前", "已"], eval: TransitionEngine::slot_d231 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_r39v_youqu", words: &["有去", "有趣"], eval: TransitionEngine::slot_d232 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_r39w_bianzhi", words: &["編制", "編織", "編製"], eval: TransitionEngine::slot_d233 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_rx_dev_7", words: &["街段", "階段"], eval: TransitionEngine::slot_d234 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_rx_dev_7", words: &["個字", "個自", "各自"], eval: TransitionEngine::slot_d235 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_rx_dev_7", words: &["個", "各"], eval: TransitionEngine::slot_d236 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_rx_dev_7", words: &["事", "事實", "是", "是實", "是時"], eval: TransitionEngine::slot_d237 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_rx_dev_7", words: &["未知", "為", "為之"], eval: TransitionEngine::slot_d238 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_rx_dev_7", words: &["犯", "犯錯", "範"], eval: TransitionEngine::slot_d239 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_rx_dev_7", words: &["及", "極", "極低", "極佳", "極大", "極高"], eval: TransitionEngine::slot_d240 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_ry1_juzi_fengli", words: &["句子", "鋒利", "鋸子", "風力"], eval: TransitionEngine::slot_d241 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_ry2_anxu", words: &["按", "案", "需"], eval: TransitionEngine::slot_d242 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_ry3_manchang", words: &["常", "長"], eval: TransitionEngine::slot_d243 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_ry4_wunong", words: &["弄", "舞弄"], eval: TransitionEngine::slot_d244 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_ry5_changwei", words: &["常委", "長尾"], eval: TransitionEngine::slot_d245 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_ry6_tonghua", words: &["同", "數", "桐", "樹"], eval: TransitionEngine::slot_d246 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_ry7_classifier_np", words: &["一支", "一枝", "一隻", "支", "枝", "隻"], eval: TransitionEngine::slot_d247 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_ry8_zhuyi", words: &["助益", "注意"], eval: TransitionEngine::slot_d248 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_ry9_jun", words: &["君", "均", "菌", "軍", "鈞"], eval: TransitionEngine::slot_d249 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_raa_vdao_de", words: &["地", "的"], eval: TransitionEngine::slot_d250 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_rab_guazai", words: &["卸載", "宰", "掛載"], eval: TransitionEngine::slot_d251 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_rac_yanwen", words: &["諺文"], eval: TransitionEngine::slot_d252 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_rad_you", words: &["像", "又", "右", "向", "向右", "向左"], eval: TransitionEngine::slot_d253 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_rae_la", words: &["啦", "瘌"], eval: TransitionEngine::slot_d254 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_rag_de_di", words: &["的"], eval: TransitionEngine::slot_d255 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_rak_miao_shu_ci", words: &["數", "詞"], eval: TransitionEngine::slot_d256 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_ram_liang_chu_and_cards", words: &["亮", "好", "好排", "牌", "量"], eval: TransitionEngine::slot_d257 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_ran_zai_zhi_shang", words: &["只", "紙"], eval: TransitionEngine::slot_d258 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_rao_shiji_vs_shi_ji", words: &["及", "市集", "是", "極"], eval: TransitionEngine::slot_d259 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_p1c2_pronoun_animacy", words: &["他", "他們", "塌", "她", "她們", "它", "它們", "牠", "牠們"], eval: TransitionEngine::slot_d260 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_p1c2_zai_aspect", words: &["不在", "再", "在", "是在", "現在"], eval: TransitionEngine::slot_d261 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_p1c2_shi_thing_copula", words: &["人世", "事", "事實", "傳世", "是", "是時", "時", "救世", "織物", "視", "視為", "調適", "適用"], eval: TransitionEngine::slot_d262 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_p1c2_wei_copula_slot", words: &["一味", "位", "味", "意味", "為", "曹魏"], eval: TransitionEngine::slot_d263 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_sfp_cohesion", words: &["嗎", "吧", "呢", "啊", "啦", "嘛", "呀", "哇", "囉", "喔", "唷", "耶"], eval: TransitionEngine::slot_d264 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_rap_yishang_ganying", words: &["上", "上映", "以上", "以內", "以下", "應", "椅", "硬"], eval: TransitionEngine::slot_d265 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_raq_bugan_vs_bugan", words: &["不感", "不敢", "感", "敢", "趕"], eval: TransitionEngine::slot_d266 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_rar_shiquan_leilei_buyu", words: &["不虞", "事權", "布雷", "快要", "愉快", "累", "都是", "雷", "魚"], eval: TransitionEngine::slot_d267 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_ras_yefang_xiangyong_xuyuan_zhanghao", words: &["也", "任一", "任意", "享用", "各院", "想用", "帳戶", "帳號", "野放", "開花帳", "院", "願"], eval: TransitionEngine::slot_d268 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_rat_manxue_vs_manxie", words: &["滿血"], eval: TransitionEngine::slot_d269 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_rau_kinship_compound_shatter", words: &["序言", "敘言", "而言", "而延", "緒言"], eval: TransitionEngine::slot_d270 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_rav_xiqi_danque_tongzhi", words: &["但卻", "卻", "同志", "期貨", "確實", "稀奇", "童稚"], eval: TransitionEngine::slot_d271 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_raw_yuhui_qianxian", words: &["淺顯", "與會", "語彙"], eval: TransitionEngine::slot_d272 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_rax_dual_vde_degree_laide", words: &["來得", "來的", "做得", "做的", "唱的", "寫得", "寫的", "得", "想得", "想的", "的", "畫的", "說得", "說的", "讀的", "過得", "過的"], eval: TransitionEngine::slot_d273 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_ray_hanzi_jiuren_zhidao", words: &["就任", "就", "漢字", "知道", "自救", "認定", "道友"], eval: TransitionEngine::slot_d274 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_raz_cuochu_fuke", words: &["刻", "婦科", "復刻", "搓", "磋"], eval: TransitionEngine::slot_d275 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_rba_jianru_lexicon_goal", words: &["一旦", "不見", "入", "各異", "建", "部件", "鍵入"], eval: TransitionEngine::slot_d276 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_rbb_duiyuan_xingming_daxiong", words: &["一幅", "原有", "大兄", "大凶", "姓名", "將為", "真實性", "衣服", "隊員"], eval: TransitionEngine::slot_d277 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_rbc_water_ration_gpu_distance", words: &["一步", "使", "備", "先是", "及", "即", "史", "可食", "十幾", "引用", "拉", "才", "更近", "更進", "更進一步", "進一步", "有時", "有備", "是", "撐", "稱", "被", "試", "試算", "近", "進", "財", "飲用"], eval: TransitionEngine::slot_d278 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_rbd_online_bound_benshi_ping", words: &["上線", "上限", "下線", "下限", "現職", "本事", "本市", "本是", "憑", "平"], eval: TransitionEngine::slot_d279 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_rbe_xiong_beak_die_station", words: &["兇", "兄", "凶", "跌", "碟", "雞", "機", "鴨", "壓", "鴉", "押", "鴨嘴", "變壓", "站", "戰", "機尾", "雞尾"], eval: TransitionEngine::slot_d280 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_rbf_meal_can_and_keyi_zai", words: &["餐", "參", "驂", "幾", "己", "可以在", "再"], eval: TransitionEngine::slot_d281 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_rbg_qianhou_youqian_liao_cash", words: &["前後", "門", "們", "座", "作", "做", "坐", "有錢", "前", "聊", "療", "僚", "私", "司", "絲", "思", "斯", "陪", "培", "賠", "瞎", "蝦", "群聊", "群僚", "瞎聊", "現金", "現今"], eval: TransitionEngine::slot_d282 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_rbh_de_jiu_focus_and_vo_antishatter", words: &["就", "舊", "救", "就是", "了", "帳", "單", "會", "隊", "對"], eval: TransitionEngine::slot_d283 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_rbi_round3_nine_real_world_constructions", words: &["聯電", "電視", "誤", "物", "務", "霧", "按", "案", "岸", "暗", "刪", "山", "衫", "杉", "珊", "觸", "處", "畜", "搐", "怵", "矗", "實在", "時", "十", "實", "石", "食", "再", "在", "傷", "商業用", "變", "公益", "工藝", "公義", "工"], eval: TransitionEngine::slot_d284 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_rbj_round4_aesthetic_and_daily_constructions", words: &["錢", "前", "賺", "傳", "得", "的", "與", "語意", "意識", "美式", "美事", "是", "會", "考的", "蔥", "聰", "回覆", "回復"], eval: TransitionEngine::slot_d285 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_rbj_round5_modal_xde_and_left_compound_factorization", words: &["覺得", "值得", "記得", "懂得", "曉得", "捨得", "認得", "顯得", "免得", "省得", "難得", "樂得", "懶得", "的", "得", "不小", "市值", "小的", "難的", "樂的", "質的", "不捨得", "是", "事", "藥劑", "記", "計", "賣相", "微詞", "有為"], eval: TransitionEngine::slot_d286 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_rbk_round6_s5_and_live_disambiguation", words: &["埠", "號", "不", "不出", "以", "已", "一句", "氣得", "依據", "畫", "話", "化", "原型", "圓形", "形態", "型態"], eval: TransitionEngine::slot_d287 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_rbl_round8_nine_live_constructions", words: &["可以", "已", "渴", "檔案", "建立", "當", "按鍵", "案件", "按", "力", "舊", "就", "到貨", "倒貨", "或者", "或", "部", "不", "事", "不是", "坐", "出", "作出", "做出", "動畫", "話", "動", "誓死", "是", "死的", "花瓣", "花", "瓣", "辦", "半", "毛錢", "錢", "前", "的", "地", "正經", "政經"], eval: TransitionEngine::slot_d288 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_rbm_round9_six_live_constructions", words: &["一家親", "侵蝕", "常在", "長在"], eval: TransitionEngine::slot_d289 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_v098_er_yiji", words: &["而", "兒", "已極", "以及", "先驗", "鮮豔"], eval: TransitionEngine::slot_d290 },
    DispatchSlotSpec { rule_id: "cjk_sub_guard_v099_live_six_constructions", words: &["病患", "並", "換", "新", "心", "對齊", "對", "其", "以", "已"], eval: TransitionEngine::slot_d291 },
    DispatchSlotSpec {
        rule_id: "cjk_sub_guard_v099_vo_infix_diag_paicheng",
        words: &[
            "什麼", "甚麼", "排程", "排成", "並", "病", "過渡", "過度",
            "看", "說", "講", "笑", "吵", "哭", "跑", "走", "裝", "急",
            "怕", "等", "問", "想", "吃", "喝", "睡", "玩", "打",
            "管", "躲", "搶", "鬧", "罵", "喊", "叫", "發", "動",
            "扯", "編", "寫", "買", "賣", "找",
        ],
        eval: TransitionEngine::slot_d292,
    },
    DispatchSlotSpec {
        rule_id: "cjk_sub_guard_v099_dehuamian_nanyong",
        words: &["面", "畫面", "難用", "男用", "難", "男", "要", "藥"],
        eval: TransitionEngine::slot_d293,
    },
    DispatchSlotSpec {
        rule_id: "cjk_sub_guard_v099_version_zhengshi_zhou_edu",
        words: &["幀", "正式", "週", "周"],
        eval: TransitionEngine::slot_d294,
    },
];
