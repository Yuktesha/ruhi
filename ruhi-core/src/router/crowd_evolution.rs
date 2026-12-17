// SPDX-License-Identifier: Apache-2.0
// ruhi-core/src/router/crowd_evolution.rs — Stage 6 Opt-In 匿名群集智慧演化與非破壞性接管
//
// 設計鐵律：
// 1. **嚴格白名單與私人詞隔離**：`FamilyElder / Spouse / JuniorChild / FriendPeer / Colleague / SuperiorClient`
//    與私人門牌地址、未達 `Confirmed / DualPos` 之猜測詞條 100% 攔截，絕不出境。
// 2. **零隱私殘留抽象封包**：僅匯出 `word`、`bopomofo`、`entity_category`、`pos_distribution[6]`、
//    `ontology_mask[10]`、`convergence_state` 與公開名人 `public_meta`；絕不含原始句子、使用者 ID、時間戳、頻率或裝置指紋。
// 3. **非破壞性接管（`OFFICIAL_MANAGED`）**：官方詞庫新增「同字且同注音」之公共詞／公眾人物時，僅於 `.rsem`
//    寫入 `OFFICIAL_MANAGED` 接管旗標並**原封不動保留 `user_dict.tsv`**，且嚴格保護同名私人關係與 `UserLocked` 覆寫不被接管；
//    同時保留「一鍵改回本機自訂」與「手動清理已收錄詞條」之完全可逆機制。

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::lexicon::LexiconEntry;

use super::user_sem_profile::{
    current_unix_secs, EntityCategory, EntityGender, ProfileState, SocialRelation, UserSemEntry,
    UserSemProfileFile, PROFILE_FLAG_OFFICIAL_MANAGED, PROFILE_FLAG_USER_OVERRIDE,
};

pub const CROWD_EXPORT_SCHEMA_VERSION: u32 = 1;

/// 僅限明確標註為 `[ 公眾人物／名人 ]` 之公開輔助欄位
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrowdPublicMeta {
    pub gender: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title_hint: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub birth_year: Option<u16>,
}

/// 單筆零原始句子匿名群集貢獻封包
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CrowdLexiconContribution {
    pub word: String,
    pub bopomofo: String,
    pub entity_category: String,
    pub pos_distribution: [f32; 6],
    pub ontology_mask: [u8; 10],
    pub convergence_state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub public_meta: Option<CrowdPublicMeta>,
}

/// 已打亂順序、零裝置指紋之匿名匯出批次
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CrowdExportBatch {
    pub schema_version: u32,
    pub items: Vec<CrowdLexiconContribution>,
}

/// 隱私稽核摘要（供 `ruhi-settings` 介面即時顯示與測試驗證）
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CrowdPrivacySummary {
    pub total_entries: usize,
    pub eligible_public: usize,
    pub blocked_private: usize,
    pub blocked_tentative: usize,
    pub blocked_official_managed: usize,
}

/// 官方詞庫非破壞性接管結果統計
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TakeoverReport {
    pub marked_official: Vec<String>,
    pub skipped_private: Vec<String>,
    pub skipped_user_override: Vec<String>,
    pub already_managed: usize,
}

#[inline]
fn is_cjk_hanzi(c: char) -> bool {
    ('\u{4E00}'..='\u{9FFF}').contains(&c) || ('\u{3400}'..='\u{4DBF}').contains(&c)
}

#[inline]
fn looks_like_private_address_or_pii(word: &str) -> bool {
    let low = word.to_ascii_lowercase();
    if low.contains('@') || low.contains("http://") || low.contains("https://") {
        return true;
    }
    if word
        .chars()
        .any(|c| c.is_ascii_digit() || ('０'..='９').contains(&c))
    {
        return true;
    }
    let has_doorplate_suffix = ['號', '樓', '室', '巷', '弄'].iter().any(|&c| word.contains(c));
    let has_street_anchor = ['路', '街', '段', '道', '村', '里', '鄰'].iter().any(|&c| word.contains(c));
    has_doorplate_suffix && has_street_anchor
}

#[inline]
fn has_transparent_syntax_particle(word: &str) -> bool {
    word.chars().any(|c| matches!(c, '的' | '得' | '地'))
}

#[inline]
fn entity_category_export_label(entry: &UserSemEntry) -> &'static str {
    if entry.relation() == SocialRelation::PublicFigure {
        return "person_public";
    }
    match entry.category() {
        EntityCategory::Place => "place",
        EntityCategory::Brand => "brand",
        EntityCategory::Animal => "animal",
        EntityCategory::Object => "object",
        EntityCategory::Person => "person_private_blocked",
        EntityCategory::Unknown => "unknown",
    }
}

/// 判斷單筆 `.rsem` 詞條是否允許納入 Stage 6 Opt-In 匿名群集貢獻
pub fn is_eligible_for_crowd_export(entry: &UserSemEntry) -> bool {
    if entry.is_official_managed() {
        return false;
    }
    if entry.relation().is_private() {
        return false;
    }
    if entry.category() == EntityCategory::Person
        && entry.relation() != SocialRelation::PublicFigure
    {
        return false;
    }
    if !matches!(
        entry.state,
        ProfileState::Confirmed | ProfileState::DualPos
    ) {
        return false;
    }

    let word = entry.word.trim();
    let char_count = word.chars().count();
    if !(2..=6).contains(&char_count) || !word.chars().all(is_cjk_hanzi) {
        return false;
    }
    if has_transparent_syntax_particle(word) || looks_like_private_address_or_pii(word) {
        return false;
    }

    let norm_bpm = LexiconEntry::normalize_bpm(&entry.bopomofo);
    if norm_bpm.is_empty() || norm_bpm.split_whitespace().count() != char_count {
        return false;
    }

    let pos_sum: f32 = entry.pos_counts.iter().filter(|v| v.is_finite() && **v > 0.0).sum();
    pos_sum > 1e-6
}

fn round4_normalized_pos(pos_counts: &[f32; 6]) -> [f32; 6] {
    let sum: f32 = pos_counts
        .iter()
        .map(|&v| if v.is_finite() && v > 0.0 { v } else { 0.0 })
        .sum();
    if sum <= 1e-6 {
        return [0.0; 6];
    }
    let mut out = [0.0f32; 6];
    for (i, &v) in pos_counts.iter().enumerate() {
        let p = if v.is_finite() && v > 0.0 { v / sum } else { 0.0 };
        out[i] = (p * 10_000.0).round() / 10_000.0;
    }
    out
}

fn binarize_ontology_mask(role_counts: &[f32; 10]) -> [u8; 10] {
    let sum: f32 = role_counts
        .iter()
        .map(|&v| if v.is_finite() && v > 0.0 { v } else { 0.0 })
        .sum();
    let mut mask = [0u8; 10];
    if sum <= 1e-6 {
        return mask;
    }
    for (i, &v) in role_counts.iter().enumerate() {
        let ratio = if v.is_finite() && v > 0.0 { v / sum } else { 0.0 };
        if ratio >= 0.30 {
            mask[i] = 1;
        }
    }
    mask
}

/// 將單筆通過審查的 `.rsem` 詞條轉換為零原始句子匿名封包
pub fn entry_to_crowd_contribution(entry: &UserSemEntry) -> Option<CrowdLexiconContribution> {
    if !is_eligible_for_crowd_export(entry) {
        return None;
    }
    let norm_bpm = LexiconEntry::normalize_bpm(&entry.bopomofo);
    let public_meta = if entry.relation() == SocialRelation::PublicFigure {
        Some(CrowdPublicMeta {
            gender: match entry.gender() {
                EntityGender::Male => "male".to_string(),
                EntityGender::Female => "female".to_string(),
                EntityGender::Other => "other".to_string(),
                EntityGender::Unknown => "unknown".to_string(),
            },
            title_hint: entry.title_hint.trim().to_string(),
            birth_year: (entry.birth_year > 0).then_some(entry.birth_year),
        })
    } else {
        None
    };
    Some(CrowdLexiconContribution {
        word: entry.word.trim().to_string(),
        bopomofo: norm_bpm,
        entity_category: entity_category_export_label(entry).to_string(),
        pos_distribution: round4_normalized_pos(&entry.pos_counts),
        ontology_mask: binarize_ontology_mask(&entry.role_counts),
        convergence_state: match entry.state {
            ProfileState::DualPos => "dual_pos".to_string(),
            _ => "confirmed".to_string(),
        },
        public_meta,
    })
}

/// 盤點目前 `.rsem` 之可匯出與受攔截詞條數量（純本機統計）
pub fn audit_privacy_counts(file: &UserSemProfileFile) -> CrowdPrivacySummary {
    let mut s = CrowdPrivacySummary {
        total_entries: file.entries.len(),
        ..Default::default()
    };
    for e in &file.entries {
        if e.is_official_managed() {
            s.blocked_official_managed += 1;
        } else if e.relation().is_private()
            || (e.category() == EntityCategory::Person
                && e.relation() != SocialRelation::PublicFigure)
            || looks_like_private_address_or_pii(&e.word)
        {
            s.blocked_private += 1;
        } else if is_eligible_for_crowd_export(e) {
            s.eligible_public += 1;
        } else {
            s.blocked_tentative += 1;
        }
    }
    s
}

/// 建立待匿名匯出之公共詞批次（過濾私人白名單與使用者手動排除詞彙，並依 `shuffle_seed` 打亂順序去關聯）
pub fn build_anonymous_export_batch(
    file: &UserSemProfileFile,
    excluded_words: &HashSet<String>,
    shuffle_seed: u64,
) -> CrowdExportBatch {
    let mut items: Vec<CrowdLexiconContribution> = file
        .entries
        .iter()
        .filter(|e| !excluded_words.contains(e.word.trim()))
        .filter_map(entry_to_crowd_contribution)
        .collect();

    // SplitMix64 PRNG Fisher-Yates 洗牌，徹底打破寫入／打字順序關聯
    let mut state = shuffle_seed ^ 0x9E37_79B9_7F4A_7C15;
    if items.len() > 1 {
        for i in (1..items.len()).rev() {
            state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = state;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^= z >> 31;
            let j = (z as usize) % (i + 1);
            items.swap(i, j);
        }
    }

    CrowdExportBatch {
        schema_version: CROWD_EXPORT_SCHEMA_VERSION,
        items,
    }
}

/// 官方詞庫非破壞性接管比對：
/// - 僅比對「詞形與正規化注音完全一致」且存在於官方詞庫之公共詞條／公眾人物；
/// - 絕不刪除 `user_dict.tsv` 任何文字；僅於 `.rsem` 標記 `PROFILE_FLAG_OFFICIAL_MANAGED`；
/// - 嚴格保護私人關係詞條與已鎖定本機覆寫（`USER_OVERRIDE` + `UserLocked`）之項目不被接管。
pub fn reconcile_official_managed_takeover<F>(
    file: &mut UserSemProfileFile,
    user_dict_pairs: &[(&str, &str)],
    mut is_in_official_core: F,
) -> TakeoverReport
where
    F: FnMut(&str, &str) -> bool,
{
    let mut report = TakeoverReport::default();
    let now = current_unix_secs();

    let mut pairs: Vec<(String, String)> = Vec::new();
    let mut seen: HashSet<(String, String)> = HashSet::new();
    for &(w, b) in user_dict_pairs {
        let wt = w.trim().to_string();
        let nb = LexiconEntry::normalize_bpm(b);
        if !wt.is_empty() && !nb.is_empty() && seen.insert((wt.clone(), nb.clone())) {
            pairs.push((wt, nb));
        }
    }
    for e in &file.entries {
        let wt = e.word.trim().to_string();
        let nb = LexiconEntry::normalize_bpm(&e.bopomofo);
        if !wt.is_empty() && !nb.is_empty() && seen.insert((wt.clone(), nb.clone())) {
            pairs.push((wt, nb));
        }
    }

    for (word, norm_bpm) in pairs {
        if !is_in_official_core(&word, &norm_bpm) {
            continue;
        }
        if let Some(entry) = file.get_mut(&word, &norm_bpm) {
            if entry.relation().is_private() {
                report.skipped_private.push(word);
                continue;
            }
            if entry.is_official_managed() {
                report.already_managed += 1;
                continue;
            }
            if entry.is_user_override() && entry.state == ProfileState::UserLocked {
                report.skipped_user_override.push(word);
                continue;
            }
            entry.profile_flags |= PROFILE_FLAG_OFFICIAL_MANAGED;
            entry.updated_unix_secs = now;
            report.marked_official.push(word);
        } else {
            let mut e = UserSemEntry::new(&word, &norm_bpm);
            e.profile_flags |= PROFILE_FLAG_OFFICIAL_MANAGED;
            e.updated_unix_secs = now;
            file.upsert(e);
            report.marked_official.push(word);
        }
    }

    report
}

/// 一鍵「改回本機自訂」：清除 `OFFICIAL_MANAGED`，改以 `USER_OVERRIDE` ＋ `UserLocked` 鎖定本機主權
pub fn revert_to_local_custom(file: &mut UserSemProfileFile, word: &str, bopomofo: &str) -> bool {
    let norm_bpm = LexiconEntry::normalize_bpm(bopomofo);
    let Some(entry) = file.get_mut(word, &norm_bpm) else {
        return false;
    };
    entry.profile_flags &= !PROFILE_FLAG_OFFICIAL_MANAGED;
    entry.profile_flags |= PROFILE_FLAG_USER_OVERRIDE;
    entry.state = ProfileState::UserLocked;
    entry.updated_unix_secs = current_unix_secs();
    true
}

/// 列出目前被標記為 `OFFICIAL_MANAGED` 之詞條 `(word, bopomofo)`，供使用者明確點擊批次清理 `user_dict.tsv`
pub fn list_official_managed_words(file: &UserSemProfileFile) -> Vec<(String, String)> {
    file.entries
        .iter()
        .filter(|e| e.is_official_managed())
        .map(|e| (e.word.clone(), e.bopomofo.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::router::glmb::ProbeSlotPosResult;
    use crate::router::user_sem_profile::compute_frame_hash;

    fn mk_confirmed_entry(
        word: &str,
        bpm: &str,
        cat: EntityCategory,
        gender: EntityGender,
        rel: SocialRelation,
        birth_year: u16,
        title: &str,
    ) -> UserSemEntry {
        let mut e = UserSemEntry::new(word, bpm);
        e.apply_plain_prior(cat, gender, rel, birth_year, title);
        let probe = match cat {
            EntityCategory::Person => ProbeSlotPosResult {
                pos_probs: [0.02, 0.94, 0.01, 0.01, 0.01, 0.01],
                role_probs: [
                    0.0,
                    0.0,
                    0.0,
                    0.95,
                    if gender == EntityGender::Female {
                        0.92
                    } else {
                        0.0
                    },
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                ],
                top_pos: 1,
            },
            _ => ProbeSlotPosResult {
                pos_probs: [0.94, 0.02, 0.01, 0.01, 0.01, 0.01],
                role_probs: [0.92, 0.85, 0.10, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
                top_pos: 0,
            },
        };
        e.observe_probe_result(&probe, compute_frame_hash("這個", "很好"), 100);
        e.observe_probe_result(&probe, compute_frame_hash("昨天", "出現"), 200);
        e.state = ProfileState::Confirmed;
        e
    }

    #[test]
    fn test_stage6_privacy_isolation_blocks_private_address_and_tentative_100pct() {
        let mut f = UserSemProfileFile::default();

        // 1. 私人關係人名：絕對禁止出門
        f.upsert(mk_confirmed_entry(
            "王大明",
            "ㄨㄤˊ ㄉㄚˋ ㄇㄧㄥˊ",
            EntityCategory::Person,
            EntityGender::Male,
            SocialRelation::Colleague,
            1980,
            "",
        ));
        f.upsert(mk_confirmed_entry(
            "林美玲",
            "ㄌㄧㄣˊ ㄇㄟˇ ㄌㄧㄥˊ",
            EntityCategory::Person,
            EntityGender::Female,
            SocialRelation::SuperiorClient,
            1975,
            "",
        ));
        // 未選關係的一般 Person（預設未確認公開性）同樣禁止出門
        f.upsert(mk_confirmed_entry(
            "陳小花",
            "ㄔㄣˊ ㄒㄧㄠˇ ㄏㄨㄚ",
            EntityCategory::Person,
            EntityGender::Female,
            SocialRelation::Skip,
            0,
            "",
        ));
        // 私人地址／門牌／錯字詞組：禁止出門
        f.upsert(mk_confirmed_entry(
            "中正路九號",
            "ㄓㄨㄥ ㄓㄥˋ ㄌㄨˋ ㄐㄧㄡˇ ㄏㄠˋ",
            EntityCategory::Place,
            EntityGender::Unknown,
            SocialRelation::Skip,
            0,
            "",
        ));
        // 低頻尚未收斂（Tentative）詞條：禁止出門
        let mut tent = UserSemEntry::new("暫定詞", "ㄗㄢˋ ㄉㄧㄥˋ ㄘˊ");
        tent.apply_plain_prior(
            EntityCategory::Object,
            EntityGender::Unknown,
            SocialRelation::Skip,
            0,
            "",
        );
        f.upsert(tent);

        // 2. 允許匯出之已收斂公共科技／流行詞與公眾人物
        f.upsert(mk_confirmed_entry(
            "鋪展",
            "ㄆㄨ ㄓㄢˇ",
            EntityCategory::Object,
            EntityGender::Unknown,
            SocialRelation::Skip,
            0,
            "",
        ));
        f.upsert(mk_confirmed_entry(
            "沈伯洋",
            "ㄕㄣˇ ㄅㄛˊ ㄧㄤˊ",
            EntityCategory::Person,
            EntityGender::Male,
            SocialRelation::PublicFigure,
            1982,
            "立法委員",
        ));

        let audit = audit_privacy_counts(&f);
        assert_eq!(audit.eligible_public, 2);
        assert_eq!(audit.blocked_private, 4);
        assert_eq!(audit.blocked_tentative, 1);

        let batch = build_anonymous_export_batch(&f, &HashSet::new(), 42);
        assert_eq!(batch.items.len(), 2);
        let words: HashSet<&str> = batch.items.iter().map(|i| i.word.as_str()).collect();
        assert!(words.contains("鋪展"));
        assert!(words.contains("沈伯洋"));
        assert!(!words.contains("王大明"));
        assert!(!words.contains("林美玲"));
        assert!(!words.contains("陳小花"));
        assert!(!words.contains("中正路九號"));
        assert!(!words.contains("暫定詞"));

        // 序列化 JSON 零原始句子、零使用者 ID、零時間戳、零頻率、零指紋檢核
        let json_str = serde_json::to_string(&batch).unwrap();
        for forbidden in [
            "王大明",
            "林美玲",
            "中正路",
            "updated_unix_secs",
            "obs_count",
            "distinct_frame_hashes",
            "user_id",
            "device_id",
            "timestamp",
        ] {
            assert!(!json_str.contains(forbidden), "payload leaked {forbidden}");
        }

        // 手動預覽勾選排除單字功能
        let mut excl = HashSet::new();
        excl.insert("沈伯洋".to_string());
        let batch_excl = build_anonymous_export_batch(&f, &excl, 7);
        assert_eq!(batch_excl.items.len(), 1);
        assert_eq!(batch_excl.items[0].word, "鋪展");
    }

    #[test]
    fn test_stage6_non_destructive_takeover_private_protection_and_revert() {
        let mut f = UserSemProfileFile::default();

        // 公共人物「沈伯洋」
        f.upsert(mk_confirmed_entry(
            "沈伯洋",
            "ㄕㄣˇ ㄅㄛˊ ㄧㄤˊ",
            EntityCategory::Person,
            EntityGender::Male,
            SocialRelation::PublicFigure,
            1982,
            "立法委員",
        ));
        // 同名私人朋友「張志明」（即使官方詞庫新增「張志明」亦絕不誤接管）
        f.upsert(mk_confirmed_entry(
            "張志明",
            "ㄓㄤ ㄓˋ ㄇㄧㄥˊ",
            EntityCategory::Person,
            EntityGender::Male,
            SocialRelation::FriendPeer,
            1985,
            "",
        ));
        // 同音不同字「沈帛揚」（絕不誤觸發接管）
        f.upsert(mk_confirmed_entry(
            "沈帛揚",
            "ㄕㄣˇ ㄅㄛˊ ㄧㄤˊ",
            EntityCategory::Person,
            EntityGender::Male,
            SocialRelation::Colleague,
            1990,
            "",
        ));

        let user_pairs = [
            ("沈伯洋", "ㄕㄣˇ ㄅㄛˊ ㄧㄤˊ"),
            ("張志明", "ㄓㄤ ㄓˋ ㄇㄧㄥˊ"),
            ("沈帛揚", "ㄕㄣˇ ㄅㄛˊ ㄧㄤˊ"),
            ("新創流行詞", "ㄒㄧㄣ ㄔㄨㄤˋ ㄌㄧㄡˊ ㄒㄧㄥˊ ㄘˊ"),
        ];
        let report = reconcile_official_managed_takeover(&mut f, &user_pairs, |w, b| {
            matches!(
                (w, b),
                ("沈伯洋", "ㄕㄣˇ ㄅㄛˊ ㄧㄤˊ")
                    | ("張志明", "ㄓㄤ ㄓˋ ㄇㄧㄥˊ")
                    | ("新創流行詞", "ㄒㄧㄣ ㄔㄨㄤˋ ㄌㄧㄡˊ ㄒㄧㄥˊ ㄘˊ")
            )
        });

        assert_eq!(report.marked_official.len(), 2);
        assert!(report.marked_official.contains(&"沈伯洋".to_string()));
        assert!(report.marked_official.contains(&"新創流行詞".to_string()));
        assert_eq!(report.skipped_private, vec!["張志明".to_string()]);

        assert!(f.get("沈伯洋", "ㄕㄣˇ ㄅㄛˊ ㄧㄤˊ").unwrap().is_official_managed());
        assert!(!f.get("張志明", "ㄓㄤ ㄓˋ ㄇㄧㄥˊ").unwrap().is_official_managed());
        assert!(!f.get("沈帛揚", "ㄕㄣˇ ㄅㄛˊ ㄧㄤˊ").unwrap().is_official_managed());

        // 已標記 OFFICIAL_MANAGED 退出匿名上報佇列
        assert!(!is_eligible_for_crowd_export(
            f.get("沈伯洋", "ㄕㄣˇ ㄅㄛˊ ㄧㄤˊ").unwrap()
        ));

        // 完全可逆：「改回本機自訂」後不再被自動覆寫
        assert!(revert_to_local_custom(&mut f, "沈伯洋", "ㄕㄣˇ ㄅㄛˊ ㄧㄤˊ"));
        let shen = f.get("沈伯洋", "ㄕㄣˇ ㄅㄛˊ ㄧㄤˊ").unwrap();
        assert!(!shen.is_official_managed());
        assert!(shen.is_user_override());
        assert_eq!(shen.state, ProfileState::UserLocked);

        let report2 = reconcile_official_managed_takeover(&mut f, &user_pairs, |w, b| {
            matches!(
                (w, b),
                ("沈伯洋", "ㄕㄣˇ ㄅㄛˊ ㄧㄤˊ")
                    | ("張志明", "ㄓㄤ ㄓˋ ㄇㄧㄥˊ")
                    | ("新創流行詞", "ㄒㄧㄣ ㄔㄨㄤˋ ㄌㄧㄡˊ ㄒㄧㄥˊ ㄘˊ")
            )
        });
        assert!(report2.skipped_user_override.contains(&"沈伯洋".to_string()));
        assert!(!f.get("沈伯洋", "ㄕㄣˇ ㄅㄛˊ ㄧㄤˊ").unwrap().is_official_managed());
    }
}
