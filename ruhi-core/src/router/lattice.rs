/// RuhI (如喜) Input Method Framework - Rust Core
/// src/router/lattice.rs - 詞網格圖 (Word Lattice DAG) 建構器

use std::collections::HashMap;
use crate::fsm::HsuSyllable;
use crate::lexicon::LexiconManager;

/// 漢語／通用雙拼兼容槽位（支援單讀音或 `si`/`ci` 雙讀音同時進入詞格消歧）
#[derive(Debug, Clone)]
pub struct PinyinSlot {
    pub bases: Vec<String>,
    pub explicit_tone: Option<char>,
}

#[derive(Debug, Clone)]
pub struct LatticeNode {
    pub start_idx: usize,
    pub end_idx: usize,
    pub word: String,
    pub weight: u32,
    pub bopomofo: String,
}

impl LatticeNode {
    pub fn new(start_idx: usize, end_idx: usize, word: &str, weight: u32, bopomofo: &str) -> Self {
        Self {
            start_idx,
            end_idx,
            word: word.to_string(),
            weight,
            bopomofo: bopomofo.to_string(),
        }
    }

    pub fn length(&self) -> usize {
        self.end_idx - self.start_idx
    }
}

pub struct LatticeDAG<'a> {
    pub lexicon: &'a LexiconManager,
}

impl<'a> LatticeDAG<'a> {
    pub fn new(lexicon: &'a LexiconManager) -> Self {
        Self { lexicon }
    }

    pub fn build_dag(&self, syllables: &[HsuSyllable], exact_tone: bool) -> HashMap<usize, Vec<LatticeNode>> {
        let empty_cuts = std::collections::HashSet::new();
        self.build_dag_with_cuts(syllables, exact_tone, &empty_cuts)
    }

    /// 構建詞網格圖，並嚴格遵循手動斷詞點（Manual Cuts）約束
    /// 任何跨越斷詞點（即 i < cut && cut < j）的多字詞一律禁止生成，達成強制斷詞效果
    pub fn build_dag_with_cuts(
        &self,
        syllables: &[HsuSyllable],
        exact_tone: bool,
        cut_points: &std::collections::HashSet<usize>,
    ) -> HashMap<usize, Vec<LatticeNode>> {
        let n = syllables.len();
        let mut dag: HashMap<usize, Vec<LatticeNode>> = HashMap::new();
        for i in 0..n {
            dag.insert(i, Vec::new());
        }

        let max_word_len = std::cmp::min(10, n);

        for i in 0..n {
            for length in 1..=std::cmp::min(max_word_len, n - i) {
                let j = i + length;

                // 核心斷詞約束：若詞區間 (i..j) 跨越了任何手動斷詞點（即存在 c 使得 i < c && c < j），嚴禁成詞！
                if length > 1 && cut_points.iter().any(|&c| i < c && c < j) {
                    continue;
                }

                let sub_syls = &syllables[i..j];

                let bpm_str: String = sub_syls.iter()
                    .map(|s| s.bopomofo_display())
                    .collect::<Vec<String>>()
                    .join(" ");

                let mut matched_count = 0usize;
                if exact_tone && length >= 2 {
                    let check_bu_sandhi = bpm_str.starts_with("ㄅㄨˋ ");
                    let mut has_user_exact_tone = false;
                    let mut has_modern_exact_tone = false;
                    let mut bu_sandhi_indices: Vec<usize> = Vec::new();
                    let bucket = dag.get_mut(&i).unwrap();
                    self.lexicon.for_each_bopomofo_match(&bpm_str, true, |entry| {
                        matched_count += 1;
                        // ── 動態晶格免疫防護（Type I & Type III 無現代語料佐證之古語跨界偽詞攔截）──
                        // 當音節數 n >= 3（連續句子解碼）且 length == 2 時，
                        // 僅存在於萌典（小麥現代語料庫未收錄該詞或該讀音）且權重 <= 180 之古語雙字詞（category == "moe_unattested2"），
                        // 禁止進入連續句 DAG 進行跨詞界音節劫掠，同時 100% 保留單詞獨立輸入（n == 2）與使用者自建詞。
                        if n >= 3
                            && length == 2
                            && !entry.is_user_word
                            && (entry.weight < 90 || entry.category == "moe_unattested2")
                            && !super::morpheme_ontology::MorphemeOntology::global().has_class(
                                entry.word,
                                super::morpheme_ontology::MorphemeClass::ModernLowWeightCompound2,
                            )
                        {
                            return;
                        }
                        let norm_entry_bpm = crate::lexicon::LexiconEntry::normalize_bpm(entry.bopomofo);
                        let is_exact_bpm = norm_entry_bpm == bpm_str;
                        // 區分「使用者明確存詞」（weight >= 300，如 user_dict.tsv 750/820/880）與
                        // 「暫存會話人名」（ephemeral_given_name，固定 weight == 120）；
                        // 嚴禁將暫存人名放大 4 倍，以免越過 onomastics 詞彙否決門檻（g1g2_limit = 220/340）
                        let is_persistent_user_word = entry.is_user_word && entry.weight >= 300;
                        if check_bu_sandhi && is_exact_bpm && entry.word.chars().count() == length {
                            if is_persistent_user_word {
                                has_user_exact_tone = true;
                            } else if entry.weight >= 200 && entry.category != "moe_unattested2" {
                                has_modern_exact_tone = true;
                            }
                        }
                        let effective_weight = if is_persistent_user_word && is_exact_bpm {
                            // 使用者明確選存之自建詞：僅於執行期提升權重以壓過核心詞庫同音詞與 N-gram 偏置，絕不污染 TSV 靜態權重
                            entry.weight.saturating_mul(4).min(3200)
                        } else {
                            if check_bu_sandhi
                                && entry.word.starts_with('不')
                                && norm_entry_bpm.starts_with("ㄅㄨˊ ")
                            {
                                bu_sandhi_indices.push(bucket.len());
                            }
                            entry.weight
                        };
                        bucket.push(LatticeNode::new(i, j, entry.word, effective_weight, entry.bopomofo));
                    });
                    if has_user_exact_tone {
                        // 使用者明確存詞之四聲 `ㄅㄨˋ + 四聲`：對所有由變調展開回退之 `不 (ㄅㄨˊ)` 詞條折價
                        for idx in bu_sandhi_indices {
                            let w = bucket[idx].weight;
                            bucket[idx].weight = (w / 6).max(50);
                        }
                    } else if has_modern_exact_tone {
                        // 當使用者明確輸入四聲 `ㄅㄨˋ + 四聲` 且命中現代精確本調詞（如「部件」），
                        // 僅折價「不見」與中低頻 (`weight < 350`) 變調回退詞，保留「不會／不到／不對」等高頻否定詞 100% 原權重
                        for idx in bu_sandhi_indices {
                            if bucket[idx].word == "不見" || bucket[idx].weight < 350 {
                                let w = bucket[idx].weight;
                                bucket[idx].weight = (w / 6).max(50);
                            }
                        }
                    }
                } else {
                    self.lexicon.for_each_bopomofo_match(&bpm_str, exact_tone, |entry| {
                        matched_count += 1;
                        let node = LatticeNode::new(i, j, entry.word, entry.weight, entry.bopomofo);
                        dag.get_mut(&i).unwrap().push(node);
                    });
                }
                if matched_count == 0 {
                    // 國語連讀變調：`ㄅㄨˊ` 在獨立單音節（無後綴變調詞彙時）應還原本調「不」(`ㄅㄨˋ`)，
                    // 嚴禁回退無聲調查詢而非法灌入四聲「部 (807) / 步 / 布 / 補」。
                    if length == 1 && bpm_str == "ㄅㄨˊ" {
                        let mut bu_weight = 913u32;
                        self.lexicon.for_each_bopomofo_match("ㄅㄨˋ", true, |entry| {
                            if entry.word == "不" {
                                bu_weight = entry.weight;
                            }
                        });
                        dag.get_mut(&i)
                            .unwrap()
                            .push(LatticeNode::new(i, j, "不", bu_weight, "ㄅㄨˊ"));
                    // 若精確聲調查無任何匹配，僅在單字音節（length == 1）且非明確輕聲時自動回退到無聲調查詢
                    // 避免多字詞跨聲調誤判覆蓋使用者的精確聲調單字組合（如 鏨刀 覆蓋 讚+到）
                    // 特別注意：明確輕聲（tone == '5'，如 is -> ˙ㄞ、as -> ˙ㄘ）若無匹配字，嚴禁退回無聲調強行湊出「愛、此」等破壞歐文混打之字！
                    } else if length == 1 && sub_syls[0].tone != '5' {
                        self.lexicon.for_each_bopomofo_match(&bpm_str, false, |entry| {
                            let discounted_weight = (entry.weight / 2).max(10);
                            let node = LatticeNode::new(i, j, entry.word, discounted_weight, entry.bopomofo);
                            dag.get_mut(&i).unwrap().push(node);
                        });
                    } else if length >= 3
                        && sub_syls.iter().all(|s| s.tone == '1' && s.bopomofo_display().chars().count() == 1)
                        && sub_syls.iter().any(|s| s.is_pure_initial())
                    {
                        // ── 三字詞以上（>= 3 字）注音頭碼自動組詞（如標準大千 ㄓㄒㄉㄌ ➔ 忠孝東路、ㄊㄅㄔㄓ ➔ 台北車站、ㄉㄖㄓ ➔ 砥睿者）──
                        let bpm_hc: String = sub_syls.iter().map(|s| s.bopomofo_display()).collect();
                        self.lexicon.for_each_headcode_match(&bpm_hc, |entry| {
                            if entry.word.chars().count() == length {
                                let node = LatticeNode::new(i, j, entry.word, entry.weight, entry.bopomofo);
                                dag.get_mut(&i).unwrap().push(node);
                            }
                        });
                    }
                }

                // ── 形態學動態構式: AABB 疊字生成 (如 實實際際、老老實實、乾乾淨淨、神神秘秘、密密實實) ──
                // 原則：
                // 1. 若詞庫中已存在該音節之真實 AABB 四字成語（如「彎彎曲曲」），優先強化該真實成語之權重，
                //    絕不將其他同音二字名詞（如「灣區」）虛構為「灣灣區區」反過來壓過真實成語！
                // 2. 若詞庫中尚無對應 AABB 四字詞，才由二字詞動態合成，且排除行政區劃／機構場所等不可疊字之名詞後綴。
                if length == 4 && sub_syls[0] == sub_syls[1] && sub_syls[2] == sub_syls[3] {
                    let s1_bpm = sub_syls[0].bopomofo_display();
                    let s2_bpm = sub_syls[2].bopomofo_display();
                    let base_bpm = format!("{} {}", s1_bpm, s2_bpm);
                    let has_attested_aabb = dag.get(&i).unwrap().iter().any(|node| {
                        if node.length() == 4 {
                            let nc: Vec<char> = node.word.chars().collect();
                            nc.len() == 4 && nc[0] == nc[1] && nc[2] == nc[3]
                        } else {
                            false
                        }
                    });

                    self.lexicon.for_each_bopomofo_match(&base_bpm, exact_tone, |bw| {
                        let chars: Vec<char> = bw.word.chars().collect();
                        if chars.len() == 2 {
                            let aabb_word = format!("{}{}{}{}", chars[0], chars[0], chars[1], chars[1]);
                            let aabb_weight = bw.weight.saturating_add(150);
                            if let Some(existing_node) = dag
                                .get_mut(&i)
                                .unwrap()
                                .iter_mut()
                                .find(|node| node.word == aabb_word && node.length() == 4)
                            {
                                if aabb_weight > existing_node.weight {
                                    existing_node.weight = aabb_weight;
                                }
                            } else if !has_attested_aabb {
                                let non_reduplicable_suffix = matches!(
                                    chars[1],
                                    '區' | '市' | '縣' | '省' | '國' | '局' | '部' | '處' | '院'
                                        | '會' | '館' | '站' | '廠' | '店' | '長' | '員' | '師'
                                        | '生' | '學' | '法' | '業'
                                );
                                if !non_reduplicable_suffix {
                                    let aabb_bpm = bpm_str.clone();
                                    dag.get_mut(&i)
                                        .unwrap()
                                        .push(LatticeNode::new(i, j, &aabb_word, aabb_weight, &aabb_bpm));
                                }
                            }
                        }
                    });
                }
            }

            // 若該位置找不到任何詞，補上注音符號作為後備節點
            if dag.get(&i).unwrap().is_empty() {
                let single_syl = &syllables[i];
                let display = single_syl.bopomofo_display();
                dag.get_mut(&i).unwrap().push(LatticeNode::new(i, i + 1, &display, 1, &display));
            }
        }

        dag
    }

    /// 針對漢語／通用雙拼相容槽位建構詞網格圖（無聲調比對，支援 `si`/`ci` 多讀音笛卡兒積與顯式聲調濾波）
    pub fn build_dag_from_pinyin_slots(&self, slots: &[PinyinSlot]) -> HashMap<usize, Vec<LatticeNode>> {
        let n = slots.len();
        let mut dag: HashMap<usize, Vec<LatticeNode>> = HashMap::new();
        for i in 0..n {
            dag.insert(i, Vec::new());
        }
        if n == 0 {
            return dag;
        }

        let max_word_len = std::cmp::min(10, n);
        for i in 0..n {
            let mut seen_at_i: HashMap<(usize, String), usize> = HashMap::new();

            for length in 1..=std::cmp::min(max_word_len, n - i) {
                let j = i + length;
                let sub_slots = &slots[i..j];

                // 展開 sub_slots[..].bases 笛卡兒積（上限 16 組合）
                let mut combos: Vec<Vec<&str>> = vec![Vec::with_capacity(length)];
                for slot in sub_slots {
                    if slot.bases.is_empty() {
                        combos.clear();
                        break;
                    }
                    let mut next_combos = Vec::with_capacity(combos.len() * slot.bases.len().min(4));
                    for prefix in &combos {
                        for b in &slot.bases {
                            if next_combos.len() >= 16 {
                                break;
                            }
                            let mut c = prefix.clone();
                            c.push(b.as_str());
                            next_combos.push(c);
                        }
                        if next_combos.len() >= 16 {
                            break;
                        }
                    }
                    combos = next_combos;
                }

                let has_explicit_tone = sub_slots.iter().any(|s| s.explicit_tone.is_some());
                let bucket = dag.get_mut(&i).unwrap();

                for combo in combos {
                    let notone_bpm = combo.join(" ");
                    self.lexicon.for_each_bopomofo_match(&notone_bpm, false, |entry| {
                        if n >= 3
                            && length == 2
                            && (entry.weight < 90 || entry.category == "moe_unattested2")
                            && !super::morpheme_ontology::MorphemeOntology::global().has_class(
                                entry.word,
                                super::morpheme_ontology::MorphemeClass::ModernLowWeightCompound2,
                            )
                        {
                            return;
                        }
                        if has_explicit_tone {
                            let mut entry_syls = entry.bopomofo.split_whitespace();
                            for slot in sub_slots {
                                let Some(syl_str) = entry_syls.next() else {
                                    return;
                                };
                                if let Some(exp_t) = slot.explicit_tone {
                                    let matched_tone = HsuSyllable::from_bopomofo_display(syl_str)
                                        .map(|hs| hs.tone == exp_t)
                                        .unwrap_or(false);
                                    if !matched_tone {
                                        return;
                                    }
                                }
                            }
                            if entry_syls.next().is_some() {
                                return;
                            }
                        }

                        let key = (j, entry.word.to_string());
                        if let Some(&pos) = seen_at_i.get(&key) {
                            if entry.weight > bucket[pos].weight {
                                bucket[pos].weight = entry.weight;
                                bucket[pos].bopomofo = entry.bopomofo.to_string();
                            }
                        } else {
                            let pos = bucket.len();
                            seen_at_i.insert(key, pos);
                            bucket.push(LatticeNode::new(i, j, entry.word, entry.weight, entry.bopomofo));
                        }
                    });
                }
            }

            if dag.get(&i).unwrap().is_empty() {
                let fallback = slots[i]
                    .bases
                    .first()
                    .map(|s| s.as_str())
                    .unwrap_or("˙");
                dag.get_mut(&i)
                    .unwrap()
                    .push(LatticeNode::new(i, i + 1, fallback, 1, fallback));
            }
        }

        dag
    }
}
