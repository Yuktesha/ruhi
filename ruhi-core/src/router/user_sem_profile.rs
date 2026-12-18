// SPDX-License-Identifier: Apache-2.0
// ruhi-core/src/router/user_sem_profile.rs — Stage 5 人機分離雙層自建詞庫與漸進式個人語意圖譜
//
// 設計鐵律：
// 1. 外顯純文字 `user_dict.tsv` 僅供人類檢視與編輯；本模組管理對應的緊湊二進位 `user_sem_profile.rsem`
//    （Magic `RSEM0001` ＋ FNV-1a 64-bit 校驗碼），**絕不儲存任何使用者原始句子**。
// 2. 啟動時載入記憶體（打字過程零同步磁碟 I/O，閒置／換段／關閉時原子寫回）；並以 `cache_key` 旁表索引，
//    嚴格維持 `RuhiEngine` / `TransitionEngine` / `RuhiTextService` 二進位與 COM ABI 佈局不變。
// 3. 在純記憶體維護「近期實體暫存槽（Recent Entity Register）」（換段即清空），驅動四重語意消歧：
//    (1) 確認詞性與構式槽位凝聚（處置式「把／將」、進行體「正在」、程度副詞「非常」）；
//    (2) 跨句與句內第三人稱共指（`他／她／它／牠`）；
//    (3) 社交關係與敬語語氣連動（`你／妳／您` ＋ 敬稱動詞；`PublicFigure` 不誤切「您」）；
//    (4) 名人職稱語域活化、同音不同字實體分流（`entity_flags` ＋ `birth_year` 世代線索）與雙向逆向自洽閉環。

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{OnceLock, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::lexicon::LexiconEntry;
use crate::mmap_io::{read_f32_le, read_u16_le, read_u32_le, read_u64_le, slice_checked};

use super::glmb::ProbeSlotPosResult;
use super::lattice::LatticeNode;
use super::rlnm::fnv1a_64;

pub const RSEM_MAGIC: &[u8; 8] = b"RSEM0001";
pub const RSEM_VERSION: u32 = 1;
pub const RSEM_HEADER_BYTES: usize = 32;

pub const USER_SEM_SCORE_MARGIN: f64 = 24.0;
const USER_SEM_SCORE_CAP: f64 = 12.0;
const RELOAD_THROTTLE_SECS: u64 = 2;
const MAX_TRACKED_KEYS: usize = 256;
const MAX_RECENT_ENTITIES: usize = 8;
const MAX_TITLE_HINT_BYTES: usize = 32;

pub const PROFILE_FLAG_OFFICIAL_MANAGED: u8 = 0x01;
pub const PROFILE_FLAG_USER_OVERRIDE: u8 = 0x02;
pub const PROFILE_FLAG_PUBLIC_ELIGIBLE: u8 = 0x04;

pub const DOMAIN_POLITICS_LAW: u32 = 1 << 0;
pub const DOMAIN_TECH_ENG: u32 = 1 << 1;
pub const DOMAIN_ARTS_MEDIA: u32 = 1 << 2;
pub const DOMAIN_BUSINESS: u32 = 1 << 3;
pub const DOMAIN_SPORTS: u32 = 1 << 4;
pub const DOMAIN_ACADEMIA_EDU: u32 = 1 << 5;
pub const DOMAIN_FAMILY_LIFE: u32 = 1 << 6;

pub const USER_SEM_RULE_NAME: &str = "user_sem_profile";

/// 基礎語意分類（占用 `entity_flags` bits `[0..2]`）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum EntityCategory {
    #[default]
    Unknown = 0,
    Person = 1,
    Place = 2,
    Brand = 3,
    Animal = 4,
    Object = 5,
}

impl EntityCategory {
    #[inline]
    pub fn from_bits(v: u8) -> Self {
        match v & 0x07 {
            1 => Self::Person,
            2 => Self::Place,
            3 => Self::Brand,
            4 => Self::Animal,
            5 => Self::Object,
            _ => Self::Unknown,
        }
    }

    #[inline]
    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Unknown => "不知道／先略過",
            Self::Person => "人名",
            Self::Place => "地名／地址",
            Self::Brand => "店名／品牌",
            Self::Animal => "寵物／動物",
            Self::Object => "一般物品",
        }
    }
}

/// 性別屬性（占用 `entity_flags` bits `[3..4]`）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum EntityGender {
    #[default]
    Unknown = 0,
    Male = 1,
    Female = 2,
    Other = 3,
}

impl EntityGender {
    #[inline]
    pub fn from_bits(v: u8) -> Self {
        match (v >> 3) & 0x03 {
            1 => Self::Male,
            2 => Self::Female,
            3 => Self::Other,
            _ => Self::Unknown,
        }
    }

    #[inline]
    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Unknown => "略過",
            Self::Male => "男",
            Self::Female => "女",
            Self::Other => "其他",
        }
    }
}

/// 人際關係與公眾身分類別（占用 `entity_flags` bits `[5..7]`）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum SocialRelation {
    #[default]
    Skip = 0,
    FamilyElder = 1,
    Spouse = 2,
    JuniorChild = 3,
    FriendPeer = 4,
    Colleague = 5,
    SuperiorClient = 6,
    PublicFigure = 7,
}

impl SocialRelation {
    #[inline]
    pub fn from_bits(v: u8) -> Self {
        match (v >> 5) & 0x07 {
            1 => Self::FamilyElder,
            2 => Self::Spouse,
            3 => Self::JuniorChild,
            4 => Self::FriendPeer,
            5 => Self::Colleague,
            6 => Self::SuperiorClient,
            7 => Self::PublicFigure,
            _ => Self::Skip,
        }
    }

    #[inline]
    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Skip => "略過",
            Self::FamilyElder => "家人／長輩",
            Self::Spouse => "配偶／伴侶",
            Self::JuniorChild => "晚輩／小孩",
            Self::FriendPeer => "朋友／平輩",
            Self::Colleague => "同事／夥伴",
            Self::SuperiorClient => "上司／師長／客戶",
            Self::PublicFigure => "公眾人物／名人",
        }
    }

    #[inline]
    pub fn is_private(self) -> bool {
        matches!(
            self,
            Self::FamilyElder
                | Self::Spouse
                | Self::JuniorChild
                | Self::FriendPeer
                | Self::Colleague
                | Self::SuperiorClient
        )
    }
}

/// 詞條語意圖譜收斂狀態機
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum ProfileState {
    #[default]
    Tentative = 0,
    Confirmed = 1,
    DualPos = 2,
    UserLocked = 3,
}

impl ProfileState {
    #[inline]
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Confirmed,
            2 => Self::DualPos,
            3 => Self::UserLocked,
            _ => Self::Tentative,
        }
    }
}

#[inline]
pub fn pack_entity_flags(
    cat: EntityCategory,
    gender: EntityGender,
    relation: SocialRelation,
) -> u8 {
    (cat as u8 & 0x07) | ((gender as u8 & 0x03) << 3) | ((relation as u8 & 0x07) << 5)
}

#[inline]
pub fn unpack_entity_flags(flags: u8) -> (EntityCategory, EntityGender, SocialRelation) {
    (
        EntityCategory::from_bits(flags),
        EntityGender::from_bits(flags),
        SocialRelation::from_bits(flags),
    )
}

#[inline]
fn invalid_data(msg: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}

#[inline]
pub fn current_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[inline]
pub fn current_gregorian_year() -> u16 {
    let days = (current_unix_secs() / 86_400) as i64;
    // 以 1970-01-01 為基準推算西元年（用於世代區間估算，誤差 <= 1 天可忽略）
    (1970 + (days * 400) / 146_097) as u16
}

#[inline]
fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> String {
    let trimmed = s.trim();
    if trimmed.len() <= max_bytes {
        return trimmed.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !trimmed.is_char_boundary(end) {
        end -= 1;
    }
    trimmed[..end].to_string()
}

/// 依選填職稱／領域短標籤推斷對應領域位元遮罩
pub fn infer_domain_mask_from_title(title: &str) -> u32 {
    let t = title.trim();
    if t.is_empty() {
        return 0;
    }
    let mut mask = 0u32;
    if [
        "委員", "議員", "市長", "總統", "部長", "政", "法", "律師", "檢察", "法官", "外交",
        "主席", "首長", "縣長", "議長", "官員", "公務",
    ]
    .iter()
    .any(|kw| t.contains(kw))
    {
        mask |= DOMAIN_POLITICS_LAW;
    }
    if [
        "工程", "研發", "開發", "架構", "資訊", "軟體", "硬體", "程式", "AI", "人工智慧", "晶片",
        "科技", "網", "資安", "技術", "產品經理", "CTO",
    ]
    .iter()
    .any(|kw| t.contains(kw))
    {
        mask |= DOMAIN_TECH_ENG;
    }
    if [
        "導演", "演員", "歌手", "主播", "主持", "作家", "藝術", "畫家", "音樂", "編劇", "製作人",
        "網紅", "記者", "媒體", "攝影", "設計",
    ]
    .iter()
    .any(|kw| t.contains(kw))
    {
        mask |= DOMAIN_ARTS_MEDIA;
    }
    if [
        "董", "總裁", "執行長", "CEO", "創辦", "經理", "主管", "企業", "投資", "金融", "會計",
        "財務", "銀行", "商", "老闆", "顧問",
    ]
    .iter()
    .any(|kw| t.contains(kw))
    {
        mask |= DOMAIN_BUSINESS;
    }
    if [
        "選手", "球員", "教練", "運動", "奧運", "冠軍", "國手", "棒球", "籃球", "羽球", "網球",
    ]
    .iter()
    .any(|kw| t.contains(kw))
    {
        mask |= DOMAIN_SPORTS;
    }
    if [
        "教授", "學者", "博士", "老師", "教師", "校長", "研究", "院士", "醫學", "醫師", "醫生",
        "院長", "主任", "講",
    ]
    .iter()
    .any(|kw| t.contains(kw))
    {
        mask |= DOMAIN_ACADEMIA_EDU;
    }
    mask
}

/// 由前後句法框摘要雜湊產出緊湊 32-bit 框線指紋（不保存任何原文內容）
pub fn compute_frame_hash(left_ctx: &str, right_ctx: &str) -> u32 {
    let l_tail: String = left_ctx
        .chars()
        .rev()
        .take(2)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let r_head: String = right_ctx.chars().take(2).collect();
    let sig = format!("{l_tail}|{r_head}");
    let h = fnv1a_64(sig.as_bytes());
    let folded = ((h >> 32) ^ h) as u32;
    if folded == 0 {
        1
    } else {
        folded
    }
}

/// 單筆自建詞彙之二進位語意圖譜紀錄
#[derive(Debug, Clone, PartialEq)]
pub struct UserSemEntry {
    pub word: String,
    pub bopomofo: String,
    pub entity_flags: u8,
    pub birth_year: u16,
    pub profile_flags: u8,
    pub state: ProfileState,
    pub domain_mask: u32,
    pub title_hint: String,
    pub obs_count: u16,
    pub distinct_frame_hashes: [u32; 4],
    pub pos_counts: [f32; 6],
    pub role_counts: [f32; 10],
    pub updated_unix_secs: u64,
}

impl UserSemEntry {
    pub fn new(word: &str, bopomofo: &str) -> Self {
        Self {
            word: word.trim().to_string(),
            bopomofo: LexiconEntry::normalize_bpm(bopomofo),
            entity_flags: 0,
            birth_year: 0,
            profile_flags: 0,
            state: ProfileState::Tentative,
            domain_mask: 0,
            title_hint: String::new(),
            obs_count: 0,
            distinct_frame_hashes: [0; 4],
            pos_counts: [0.0; 6],
            role_counts: [0.0; 10],
            updated_unix_secs: current_unix_secs(),
        }
    }

    #[inline]
    pub fn category(&self) -> EntityCategory {
        EntityCategory::from_bits(self.entity_flags)
    }

    #[inline]
    pub fn gender(&self) -> EntityGender {
        EntityGender::from_bits(self.entity_flags)
    }

    #[inline]
    pub fn relation(&self) -> SocialRelation {
        SocialRelation::from_bits(self.entity_flags)
    }

    #[inline]
    pub fn is_official_managed(&self) -> bool {
        (self.profile_flags & PROFILE_FLAG_OFFICIAL_MANAGED) != 0
    }

    #[inline]
    pub fn is_user_override(&self) -> bool {
        (self.profile_flags & PROFILE_FLAG_USER_OVERRIDE) != 0
    }

    #[inline]
    pub fn is_public_eligible(&self) -> bool {
        (self.profile_flags & PROFILE_FLAG_PUBLIC_ELIGIBLE) != 0
    }

    #[inline]
    pub fn top_pos_index(&self) -> Option<(usize, f32)> {
        let sum: f32 = self.pos_counts.iter().copied().sum();
        if sum <= 1e-6 {
            return None;
        }
        let mut best_i = 0usize;
        let mut best_v = f32::NEG_INFINITY;
        for (i, &v) in self.pos_counts.iter().enumerate() {
            if v > best_v {
                best_v = v;
                best_i = i;
            }
        }
        Some((best_i, best_v / sum))
    }

    #[inline]
    pub fn role_mass(&self, bit: usize) -> f32 {
        let sum: f32 = self.role_counts.iter().copied().sum();
        if sum <= 1e-6 || bit >= 10 {
            return 0.0;
        }
        self.role_counts[bit] / sum
    }

    /// 套用白話提示先驗（軟性 Dirichlet 計數，可隨實際使用平滑覆寫）
    pub fn apply_plain_prior(
        &mut self,
        cat: EntityCategory,
        gender: EntityGender,
        relation: SocialRelation,
        birth_year: u16,
        title_hint: &str,
    ) {
        self.entity_flags = pack_entity_flags(cat, gender, relation);
        self.birth_year = birth_year;
        self.title_hint = truncate_utf8_bytes(title_hint, MAX_TITLE_HINT_BYTES);
        self.domain_mask = infer_domain_mask_from_title(&self.title_hint);
        if matches!(relation, SocialRelation::FamilyElder) {
            self.domain_mask |= DOMAIN_FAMILY_LIFE;
        }

        // 重設軟先驗起始機率質量（不直接抹除大於先驗的已累積長期觀測，僅保證 Day-1 正確）
        let prior_mass = 2.5f32;
        match cat {
            EntityCategory::Person => {
                self.pos_counts[1] = self.pos_counts[1].max(prior_mass); // NOUN_HUMAN
                self.role_counts[3] = self.role_counts[3].max(prior_mass); // human_general
                if gender == EntityGender::Female {
                    self.role_counts[4] = self.role_counts[4].max(prior_mass); // human_female
                }
            }
            EntityCategory::Place => {
                self.pos_counts[0] = self.pos_counts[0].max(prior_mass); // NOUN_INANIMATE
                self.role_counts[0] = self.role_counts[0].max(prior_mass);
                self.role_counts[9] = self.role_counts[9].max(2.0); // locative_temporal_bound
            }
            EntityCategory::Brand => {
                self.pos_counts[0] = self.pos_counts[0].max(prior_mass);
                self.role_counts[0] = self.role_counts[0].max(prior_mass);
                self.role_counts[1] = self.role_counts[1].max(1.5); // tool_software_artifact
            }
            EntityCategory::Animal => {
                self.pos_counts[2] = self.pos_counts[2].max(prior_mass); // NOUN_ANIMAL
                self.role_counts[5] = self.role_counts[5].max(prior_mass); // animal_living
            }
            EntityCategory::Object => {
                self.pos_counts[0] = self.pos_counts[0].max(prior_mass);
                self.role_counts[0] = self.role_counts[0].max(prior_mass);
                self.role_counts[2] = self.role_counts[2].max(1.5); // concrete_object_disposable
            }
            EntityCategory::Unknown => {}
        }

        // 隱私隔離旗標：私人關係 100% 鎖定禁止於 Stage 6 外送
        if relation == SocialRelation::PublicFigure
            || (!relation.is_private()
                && !matches!(cat, EntityCategory::Person | EntityCategory::Unknown))
        {
            self.profile_flags |= PROFILE_FLAG_PUBLIC_ELIGIBLE;
        } else {
            self.profile_flags &= !PROFILE_FLAG_PUBLIC_ELIGIBLE;
        }
        self.updated_unix_secs = current_unix_secs();
    }

    /// 累積一次 `RuhI-BiSem-70M` `[SPAN]` 槽位推斷結果並評估狀態機收斂
    pub fn observe_probe_result(
        &mut self,
        res: &ProbeSlotPosResult,
        frame_hash: u32,
        now_secs: u64,
    ) {
        if self.state == ProfileState::UserLocked {
            return;
        }
        for i in 0..6 {
            let p = res.pos_probs[i];
            if p.is_finite() && p > 0.0 {
                self.pos_counts[i] += p;
            }
        }
        for j in 0..10 {
            let r = res.role_probs[j];
            if r.is_finite() && r > 0.0 {
                self.role_counts[j] += r;
            }
        }

        self.obs_count = self.obs_count.saturating_add(1);
        let fh = if frame_hash == 0 { 1 } else { frame_hash };
        if !self.distinct_frame_hashes.contains(&fh) {
            if let Some(slot) = self.distinct_frame_hashes.iter_mut().find(|x| **x == 0) {
                *slot = fh;
            } else {
                self.distinct_frame_hashes.rotate_left(1);
                self.distinct_frame_hashes[3] = fh;
            }
        }
        let distinct_frames = self.distinct_frame_hashes.iter().filter(|&&h| h != 0).count();

        let sum: f32 = self.pos_counts.iter().copied().sum();
        if sum > 1e-6 {
            let mut probs: [f32; 6] = [0.0; 6];
            for i in 0..6 {
                probs[i] = self.pos_counts[i] / sum;
            }
            probs.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
            let p1 = probs[0];
            let p2 = probs[1];
            if self.obs_count >= 2
                && distinct_frames >= 2
                && (p1 >= 0.92 || (self.obs_count >= 3 && p1 >= 0.85))
            {
                self.state = ProfileState::Confirmed;
            } else if self.obs_count >= 3
                && distinct_frames >= 2
                && (p1 + p2) >= 0.85
                && p2 >= 0.25
            {
                self.state = ProfileState::DualPos;
            }
        }
        self.updated_unix_secs = now_secs;
    }

    /// 以目前（或預設）統計推斷此實體於代詞系統中屬於哪一類
    fn preferred_pronoun_kind(&self) -> Option<PronounTarget> {
        match self.category() {
            EntityCategory::Animal => return Some(PronounTarget::Animal),
            EntityCategory::Place | EntityCategory::Brand | EntityCategory::Object => {
                return Some(PronounTarget::It);
            }
            EntityCategory::Person => {
                return Some(match self.gender() {
                    EntityGender::Female => PronounTarget::She,
                    EntityGender::Male => PronounTarget::He,
                    _ => PronounTarget::He,
                });
            }
            EntityCategory::Unknown => {}
        }

        // 若未填白話分類，改用已達 Confirmed 之 BiSem 推斷詞性／角色
        if self.state != ProfileState::Confirmed && self.obs_count < 2 {
            return None;
        }
        let (top_i, top_p) = self.top_pos_index()?;
        if top_p < 0.55 {
            return None;
        }
        match top_i {
            0 => Some(PronounTarget::It),
            1 => {
                if self.role_mass(4) >= 0.45 {
                    Some(PronounTarget::She)
                } else {
                    Some(PronounTarget::He)
                }
            }
            2 => Some(PronounTarget::Animal),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PronounTarget {
    He,
    She,
    It,
    Animal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SecondPersonTarget {
    Honorific,
    CasualMaleNeutral,
    CasualFemale,
}

/// 個人二進位語意圖譜檔（對應 `user_sem_profile.rsem`）
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UserSemProfileFile {
    pub entries: Vec<UserSemEntry>,
}

impl UserSemProfileFile {
    pub fn load(path: &Path) -> io::Result<Self> {
        let bytes = fs::read(path)?;
        Self::from_bytes(&bytes)
    }

    pub fn load_or_empty(path: &Path) -> Self {
        if !path.is_file() {
            return Self::default();
        }
        Self::load(path).unwrap_or_default()
    }

    pub fn from_bytes(bytes: &[u8]) -> io::Result<Self> {
        if bytes.len() < RSEM_HEADER_BYTES {
            return Err(invalid_data("RSEM0001 header truncated"));
        }
        if &bytes[0..8] != RSEM_MAGIC {
            return Err(invalid_data("invalid RSEM0001 magic"));
        }
        let version = read_u32_le(bytes, 8).ok_or_else(|| invalid_data("RSEM version OOB"))?;
        if version != RSEM_VERSION {
            return Err(invalid_data("unsupported RSEM0001 version"));
        }
        let _flags = read_u32_le(bytes, 12).ok_or_else(|| invalid_data("RSEM flags OOB"))?;
        let entry_count =
            read_u32_le(bytes, 16).ok_or_else(|| invalid_data("RSEM entry_count OOB"))? as usize;
        let expected_fnv =
            read_u64_le(bytes, 24).ok_or_else(|| invalid_data("RSEM fnv64 OOB"))?;
        let payload = &bytes[RSEM_HEADER_BYTES..];
        if fnv1a_64(payload) != expected_fnv {
            return Err(invalid_data("RSEM0001 checksum mismatch"));
        }

        let mut off = 0usize;
        let mut entries = Vec::with_capacity(entry_count.min(4096));
        for _ in 0..entry_count {
            let wlen = read_u16_le(payload, off).ok_or_else(|| invalid_data("entry wlen OOB"))? as usize;
            off += 2;
            let blen = read_u16_le(payload, off).ok_or_else(|| invalid_data("entry blen OOB"))? as usize;
            off += 2;
            let tlen = read_u16_le(payload, off).ok_or_else(|| invalid_data("entry tlen OOB"))? as usize;
            off += 2;

            let word_bytes =
                slice_checked(payload, off, wlen).ok_or_else(|| invalid_data("entry word OOB"))?;
            let word = std::str::from_utf8(word_bytes)
                .map_err(|_| invalid_data("entry word invalid utf8"))?
                .to_string();
            off += wlen;

            let bpm_bytes =
                slice_checked(payload, off, blen).ok_or_else(|| invalid_data("entry bpm OOB"))?;
            let bopomofo = std::str::from_utf8(bpm_bytes)
                .map_err(|_| invalid_data("entry bpm invalid utf8"))?
                .to_string();
            off += blen;

            let title_bytes = slice_checked(payload, off, tlen)
                .ok_or_else(|| invalid_data("entry title OOB"))?;
            let title_hint = std::str::from_utf8(title_bytes)
                .map_err(|_| invalid_data("entry title invalid utf8"))?
                .to_string();
            off += tlen;

            // Fixed 100 bytes per entry numeric tail
            let meta =
                slice_checked(payload, off, 100).ok_or_else(|| invalid_data("entry tail OOB"))?;
            let entity_flags = meta[0];
            let profile_flags = meta[1];
            let state = ProfileState::from_u8(meta[2]);
            // meta[3] reserved
            let birth_year = read_u16_le(meta, 4).unwrap();
            let obs_count = read_u16_le(meta, 6).unwrap();
            let domain_mask = read_u32_le(meta, 8).unwrap();
            let updated_unix_secs = read_u64_le(meta, 12).unwrap();
            let mut distinct_frame_hashes = [0u32; 4];
            for i in 0..4 {
                distinct_frame_hashes[i] = read_u32_le(meta, 20 + i * 4).unwrap();
            }
            let mut pos_counts = [0.0f32; 6];
            for i in 0..6 {
                pos_counts[i] = read_f32_le(meta, 36 + i * 4).unwrap();
            }
            let mut role_counts = [0.0f32; 10];
            for i in 0..10 {
                role_counts[i] = read_f32_le(meta, 60 + i * 4).unwrap();
            }
            off += 100;

            entries.push(UserSemEntry {
                word,
                bopomofo,
                entity_flags,
                birth_year,
                profile_flags,
                state,
                domain_mask,
                title_hint,
                obs_count,
                distinct_frame_hashes,
                pos_counts,
                role_counts,
                updated_unix_secs,
            });
        }

        if off != payload.len() {
            return Err(invalid_data("RSEM0001 trailing bytes"));
        }
        Ok(Self { entries })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut payload = Vec::with_capacity(self.entries.len() * 128);
        for e in &self.entries {
            let wb = e.word.as_bytes();
            let bb = e.bopomofo.as_bytes();
            let th = truncate_utf8_bytes(&e.title_hint, MAX_TITLE_HINT_BYTES);
            let tb = th.as_bytes();
            let wl = wb.len().min(u16::MAX as usize);
            let bl = bb.len().min(u16::MAX as usize);
            let tl = tb.len().min(u16::MAX as usize);

            payload.extend_from_slice(&(wl as u16).to_le_bytes());
            payload.extend_from_slice(&(bl as u16).to_le_bytes());
            payload.extend_from_slice(&(tl as u16).to_le_bytes());
            payload.extend_from_slice(&wb[..wl]);
            payload.extend_from_slice(&bb[..bl]);
            payload.extend_from_slice(&tb[..tl]);

            payload.push(e.entity_flags);
            payload.push(e.profile_flags);
            payload.push(e.state as u8);
            payload.push(0u8);
            payload.extend_from_slice(&e.birth_year.to_le_bytes());
            payload.extend_from_slice(&e.obs_count.to_le_bytes());
            payload.extend_from_slice(&e.domain_mask.to_le_bytes());
            payload.extend_from_slice(&e.updated_unix_secs.to_le_bytes());
            for fh in e.distinct_frame_hashes {
                payload.extend_from_slice(&fh.to_le_bytes());
            }
            for pc in e.pos_counts {
                payload.extend_from_slice(&pc.to_le_bytes());
            }
            for rc in e.role_counts {
                payload.extend_from_slice(&rc.to_le_bytes());
            }
        }

        let fnv = fnv1a_64(&payload);
        let mut out = Vec::with_capacity(RSEM_HEADER_BYTES + payload.len());
        out.extend_from_slice(RSEM_MAGIC);
        out.extend_from_slice(&RSEM_VERSION.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&(self.entries.len() as u32).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&fnv.to_le_bytes());
        out.extend_from_slice(&payload);
        out
    }

    pub fn save_atomic(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let bytes = self.to_bytes();
        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("user_sem_profile.rsem");
        let tmp_path = path.with_file_name(format!(".{file_name}.{}.tmp", std::process::id()));
        fs::write(&tmp_path, &bytes)?;
        match fs::rename(&tmp_path, path) {
            Ok(()) => Ok(()),
            Err(e) => {
                let _ = fs::remove_file(path);
                let res = fs::rename(&tmp_path, path);
                if res.is_err() {
                    let _ = fs::remove_file(&tmp_path);
                    return Err(e);
                }
                Ok(())
            }
        }
    }

    #[inline]
    fn find_idx(&self, word: &str, bopomofo: &str) -> Option<usize> {
        let w = word.trim();
        let b = LexiconEntry::normalize_bpm(bopomofo);
        if let Some(i) = self
            .entries
            .iter()
            .position(|e| e.word == w && e.bopomofo == b)
        {
            return Some(i);
        }
        if b.is_empty() {
            return self.entries.iter().position(|e| e.word == w);
        }
        self.entries
            .iter()
            .position(|e| e.word == w && e.bopomofo.is_empty())
    }

    pub fn get(&self, word: &str, bopomofo: &str) -> Option<&UserSemEntry> {
        self.find_idx(word, bopomofo).map(|i| &self.entries[i])
    }

    pub fn get_mut(&mut self, word: &str, bopomofo: &str) -> Option<&mut UserSemEntry> {
        self.find_idx(word, bopomofo)
            .map(|i| &mut self.entries[i])
    }

    pub fn get_by_word(&self, word: &str) -> Option<&UserSemEntry> {
        let w = word.trim();
        self.entries.iter().find(|e| e.word == w)
    }

    pub fn upsert(&mut self, mut entry: UserSemEntry) {
        entry.word = entry.word.trim().to_string();
        entry.bopomofo = LexiconEntry::normalize_bpm(&entry.bopomofo);
        entry.title_hint = truncate_utf8_bytes(&entry.title_hint, MAX_TITLE_HINT_BYTES);
        if entry.word.is_empty() {
            return;
        }
        if let Some(idx) = self.find_idx(&entry.word, &entry.bopomofo) {
            self.entries[idx] = entry;
        } else {
            self.entries.push(entry);
        }
    }

    pub fn remove(&mut self, word: &str, bopomofo: &str) -> bool {
        if let Some(idx) = self.find_idx(word, bopomofo) {
            self.entries.remove(idx);
            true
        } else {
            false
        }
    }
}

/// 記憶體內最近提及之個人實體摘要（換段即清空，絕不寫入硬碟）
#[derive(Debug, Clone)]
pub struct RecentEntityMention {
    pub word: String,
    pub entity_flags: u8,
    pub birth_year: u16,
    pub domain_mask: u32,
    pub state: ProfileState,
    pub pos_counts: [f32; 6],
    pub role_counts: [f32; 10],
}

impl RecentEntityMention {
    fn from_entry(e: &UserSemEntry) -> Self {
        Self {
            word: e.word.clone(),
            entity_flags: e.entity_flags,
            birth_year: e.birth_year,
            domain_mask: e.domain_mask,
            state: e.state,
            pos_counts: e.pos_counts,
            role_counts: e.role_counts,
        }
    }

    fn as_temp_entry(&self) -> UserSemEntry {
        UserSemEntry {
            word: self.word.clone(),
            bopomofo: String::new(),
            entity_flags: self.entity_flags,
            birth_year: self.birth_year,
            profile_flags: 0,
            state: self.state,
            domain_mask: self.domain_mask,
            title_hint: String::new(),
            obs_count: if self.state == ProfileState::Confirmed {
                2
            } else {
                0
            },
            distinct_frame_hashes: [0; 4],
            pos_counts: self.pos_counts,
            role_counts: self.role_counts,
            updated_unix_secs: 0,
        }
    }
}

#[derive(Default)]
struct KeyRuntimeState {
    path: Option<PathBuf>,
    last_mtime: Option<SystemTime>,
    last_reload_check: Option<Instant>,
    dirty: bool,
    file: UserSemProfileFile,
    by_word: HashMap<String, Vec<usize>>,
    recent_entities: VecDeque<RecentEntityMention>,
}

impl KeyRuntimeState {
    fn rebuild_index(&mut self) {
        self.by_word.clear();
        for (i, e) in self.file.entries.iter().enumerate() {
            self.by_word.entry(e.word.clone()).or_default().push(i);
        }
    }

    fn load_from_path(&mut self, path: &Path) {
        self.file = UserSemProfileFile::load_or_empty(path);
        self.last_mtime = fs::metadata(path).ok().and_then(|m| m.modified().ok());
        self.last_reload_check = Some(Instant::now());
        self.dirty = false;
        self.rebuild_index();
    }

    fn reload_if_changed(&mut self) {
        let Some(ref path) = self.path else {
            return;
        };
        if let Some(prev) = self.last_reload_check {
            if prev.elapsed() < Duration::from_secs(RELOAD_THROTTLE_SECS) {
                return;
            }
        }
        self.last_reload_check = Some(Instant::now());
        let cur_mtime = fs::metadata(path).ok().and_then(|m| m.modified().ok());
        if cur_mtime.is_some() && cur_mtime != self.last_mtime && !self.dirty {
            let p = path.clone();
            self.load_from_path(&p);
        }
    }

    fn push_recent_entity(&mut self, mention: RecentEntityMention) {
        self.recent_entities.retain(|m| m.word != mention.word);
        if self.recent_entities.len() >= MAX_RECENT_ENTITIES {
            self.recent_entities.pop_front();
        }
        self.recent_entities.push_back(mention);
    }

    fn get_entry(&self, word: &str, bopomofo: &str) -> Option<&UserSemEntry> {
        let indices = self.by_word.get(word)?;
        if !bopomofo.is_empty() {
            let norm = LexiconEntry::normalize_bpm(bopomofo);
            if let Some(&idx) = indices.iter().find(|&&i| self.file.entries[i].bopomofo == norm) {
                return Some(&self.file.entries[idx]);
            }
        }
        indices.first().map(|&i| &self.file.entries[i])
    }
}

static STORE: OnceLock<RwLock<HashMap<usize, KeyRuntimeState>>> = OnceLock::new();
static PROBE_IN_FLIGHT: AtomicBool = AtomicBool::new(false);
static ANY_ACTIVE: AtomicBool = AtomicBool::new(false);

fn store() -> &'static RwLock<HashMap<usize, KeyRuntimeState>> {
    STORE.get_or_init(|| RwLock::new(HashMap::new()))
}

struct ProbeFlightReset;
impl Drop for ProbeFlightReset {
    fn drop(&mut self) {
        PROBE_IN_FLIGHT.store(false, Ordering::Release);
    }
}

fn trim_key_store_if_needed(map: &mut HashMap<usize, KeyRuntimeState>) {
    if map.len() > MAX_TRACKED_KEYS {
        let keys: Vec<usize> = map
            .iter()
            .filter(|(_, s)| s.path.is_none() && s.file.entries.is_empty())
            .map(|(k, _)| *k)
            .take(MAX_TRACKED_KEYS / 2)
            .collect();
        for k in keys {
            map.remove(&k);
        }
    }
}

pub fn bind_path_for_key(cache_key: usize, path: &Path) {
    if cache_key == 0 {
        return;
    }
    if let Ok(mut map) = store().write() {
        trim_key_store_if_needed(&mut map);
        let st = map.entry(cache_key).or_default();
        st.path = Some(path.to_path_buf());
        if path.is_file() {
            st.load_from_path(path);
            if !st.file.entries.is_empty() {
                ANY_ACTIVE.store(true, Ordering::Release);
            }
        } else {
            st.file = UserSemProfileFile::default();
            st.by_word.clear();
            st.dirty = false;
            st.last_mtime = None;
            st.last_reload_check = Some(Instant::now());
        }
    }
}

pub fn reload_if_changed_for_key(cache_key: usize) {
    if cache_key == 0 || !ANY_ACTIVE.load(Ordering::Acquire) {
        return;
    }
    if let Ok(mut map) = store().write() {
        if let Some(st) = map.get_mut(&cache_key) {
            st.reload_if_changed();
        }
    }
}

pub fn flush_if_dirty_for_key(cache_key: usize) {
    if cache_key == 0 || !ANY_ACTIVE.load(Ordering::Acquire) {
        return;
    }
    let snapshot: Option<(PathBuf, UserSemProfileFile)> = {
        let Ok(map) = store().read() else {
            return;
        };
        let Some(st) = map.get(&cache_key) else {
            return;
        };
        if !st.dirty {
            return;
        }
        st.path.as_ref().map(|p| (p.clone(), st.file.clone()))
    };
    if let Some((path, file)) = snapshot {
        if file.save_atomic(&path).is_ok() {
            if let Ok(mut map) = store().write() {
                if let Some(st) = map.get_mut(&cache_key) {
                    st.dirty = false;
                    st.last_mtime = fs::metadata(&path).ok().and_then(|m| m.modified().ok());
                }
            }
        }
    }
}

pub fn clear_for_key(cache_key: usize) {
    if cache_key == 0 {
        return;
    }
    if let Ok(mut map) = store().write() {
        if let Some(st) = map.get_mut(&cache_key) {
            st.file.entries.clear();
            st.by_word.clear();
            st.recent_entities.clear();
            st.dirty = false;
        }
    }
}

pub fn clear_recent_entities_for_key(cache_key: usize) {
    if cache_key == 0 || !ANY_ACTIVE.load(Ordering::Acquire) {
        return;
    }
    let has_recent = store()
        .read()
        .ok()
        .and_then(|map| map.get(&cache_key).map(|st| !st.recent_entities.is_empty()))
        .unwrap_or(false);
    if !has_recent {
        return;
    }
    if let Ok(mut map) = store().write() {
        if let Some(st) = map.get_mut(&cache_key) {
            st.recent_entities.clear();
        }
    }
}

pub fn is_active_for_key(cache_key: usize) -> bool {
    if cache_key == 0 || !ANY_ACTIVE.load(Ordering::Acquire) {
        return false;
    }
    let Ok(map) = store().read() else {
        return false;
    };
    map.get(&cache_key)
        .is_some_and(|st| !st.file.entries.is_empty() || !st.recent_entities.is_empty())
}

pub fn upsert_entry_for_key(cache_key: usize, entry: UserSemEntry) {
    if cache_key == 0 {
        return;
    }
    ANY_ACTIVE.store(true, Ordering::Release);
    if let Ok(mut map) = store().write() {
        let st = map.entry(cache_key).or_default();
        st.file.upsert(entry);
        st.rebuild_index();
        st.dirty = true;
    }
}

pub fn get_entry_for_key(
    cache_key: usize,
    word: &str,
    bopomofo: &str,
) -> Option<UserSemEntry> {
    if cache_key == 0 {
        return None;
    }
    let map = store().read().ok()?;
    map.get(&cache_key)
        .and_then(|st| st.get_entry(word, bopomofo))
        .cloned()
}

pub fn recent_entities_for_key(cache_key: usize) -> Vec<RecentEntityMention> {
    if cache_key == 0 {
        return Vec::new();
    }
    let Ok(map) = store().read() else {
        return Vec::new();
    };
    map.get(&cache_key)
        .map(|st| st.recent_entities.iter().cloned().collect())
        .unwrap_or_default()
}

/// 執行 Stage 6 官方詞庫非破壞性接管比對並更新記憶體 `.rsem` 旁表（不刪除 `user_dict.tsv`）
pub fn reconcile_official_managed_for_key<F>(
    cache_key: usize,
    user_dict_pairs: &[(&str, &str)],
    is_in_official_core: F,
) -> super::crowd_evolution::TakeoverReport
where
    F: FnMut(&str, &str) -> bool,
{
    if cache_key == 0 {
        return super::crowd_evolution::TakeoverReport::default();
    }
    let Ok(mut map) = store().write() else {
        return super::crowd_evolution::TakeoverReport::default();
    };
    let st = map.entry(cache_key).or_default();
    let report = super::crowd_evolution::reconcile_official_managed_takeover(
        &mut st.file,
        user_dict_pairs,
        is_in_official_core,
    );
    if !report.marked_official.is_empty() {
        st.rebuild_index();
        st.dirty = true;
        ANY_ACTIVE.store(true, Ordering::Release);
    }
    report
}

/// 離線／同步寫入一筆 `[SPAN]` 槽位觀測結果（供 `ruhi_reranker` 回呼及單元測試使用）
pub fn observe_probe_for_key(
    cache_key: usize,
    word: &str,
    bopomofo: &str,
    res: &ProbeSlotPosResult,
    frame_hash: u32,
) {
    if cache_key == 0 || word.trim().is_empty() {
        return;
    }
    ANY_ACTIVE.store(true, Ordering::Release);
    let now = current_unix_secs();
    if let Ok(mut map) = store().write() {
        let st = map.entry(cache_key).or_default();
        let norm_bpm = LexiconEntry::normalize_bpm(bopomofo);
        if st.file.get_mut(word, &norm_bpm).is_none() {
            st.file.upsert(UserSemEntry::new(word, &norm_bpm));
            st.rebuild_index();
        }
        let updated_mention = if let Some(entry) = st.file.get_mut(word, &norm_bpm) {
            entry.observe_probe_result(res, frame_hash, now);
            (entry.state == ProfileState::Confirmed || entry.entity_flags != 0)
                .then(|| RecentEntityMention::from_entry(entry))
        } else {
            None
        };
        if let Some(m) = updated_mention {
            st.push_recent_entity(m);
        }
        st.dirty = true;
    }
}

/// 記錄一次已送出文字中的個人實體與未定詞條（零同步磁碟 I/O、絕不保存原句）：
/// - 換段（`\n\n`）清空 `RecentEntityRegister`；
/// - 由右至左更新最近提及之已建檔實體至 RAM `RecentEntityRegister`；
/// - 對未收斂或空白自建詞條（當有左右文脈且 `allow_async_probe == true`）派發單條非同步 `RNP1` 探針。
pub fn record_committed_for_key(
    cache_key: usize,
    text: &str,
    user_words: &[(&str, &str)],
    ctx_prefix: &str,
    allow_async_probe: bool,
) {
    if cache_key == 0 {
        return;
    }
    if !ANY_ACTIVE.load(Ordering::Acquire) && user_words.is_empty() {
        return;
    }
    let is_para_break = text.contains("\n\n")
        || text.contains("\r\n\r\n")
        || (text.trim().is_empty() && (text.contains('\n') || text.contains('\r')));
    if is_para_break {
        clear_recent_entities_for_key(cache_key);
        flush_if_dirty_for_key(cache_key);
        return;
    }
    if text.trim().is_empty() {
        return;
    }
    // 快照檢查此 key 是否在 STORE 中（無則無須鎖定 write lock）
    let key_bound = store()
        .read()
        .ok()
        .is_some_and(|map| map.contains_key(&cache_key));
    if !key_bound {
        return;
    }

    let mut async_target: Option<(String, String, String, String)> = None;
    if let Ok(mut map) = store().write() {
        let Some(st) = map.get_mut(&cache_key) else {
            return;
        };
        st.reload_if_changed();

        // 1. 掃描本段提交文字內命中的所有已知語意圖譜詞條（依結束位置升冪，保證最右邊最新）
        let mut hits: Vec<(usize, usize, RecentEntityMention)> = Vec::new();
        for e in &st.file.entries {
            if e.word.is_empty() || e.is_official_managed() {
                continue;
            }
            if let Some(pos) = text.rfind(&e.word) {
                if e.entity_flags != 0
                    || e.state == ProfileState::Confirmed
                    || !e.title_hint.is_empty()
                    || e.birth_year > 0
                {
                    hits.push((pos + e.word.len(), e.word.len(), RecentEntityMention::from_entry(e)));
                }
            }
        }
        hits.sort_by_key(|(end_p, wlen, _)| (*end_p, *wlen));
        for (_, _, m) in hits {
            st.push_recent_entity(m);
        }

        // 2. 找出第一個需要背景背景詞性／本體探針之未定或空白自建詞條
        if allow_async_probe && (!user_words.is_empty()) {
            for &(uw, ubpm) in user_words {
                let uw_trim = uw.trim();
                if uw_trim.chars().count() < 2 {
                    continue;
                }
                let Some(pos) = text.rfind(uw_trim) else {
                    continue;
                };
                let needs_probe = match st.get_entry(uw_trim, ubpm) {
                    None => true,
                    Some(e) => {
                        !e.is_official_managed()
                            && e.state == ProfileState::Tentative
                            && e.category() == EntityCategory::Unknown
                            && e.obs_count < 3
                    }
                };
                if !needs_probe {
                    continue;
                }
                let left = text[..pos].to_string();
                let right = text[pos + uw_trim.len()..].to_string();
                if !left.trim().is_empty() || !right.trim().is_empty() {
                    async_target = Some((
                        uw_trim.to_string(),
                        LexiconEntry::normalize_bpm(ubpm),
                        left,
                        right,
                    ));
                    break;
                }
            }
        }
    }

    if let Some((word, bpm, left_ctx, right_ctx)) = async_target {
        if PROBE_IN_FLIGHT
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            let prefix_owned = ctx_prefix.to_string();
            let frame_hash = compute_frame_hash(&left_ctx, &right_ctx);
            std::thread::spawn(move || {
                let _guard = ProbeFlightReset;
                if let Some(res) = super::neural_reranker::query_probe_slot_pos_ipc(
                    &prefix_owned,
                    &left_ctx,
                    &right_ctx,
                    250,
                ) {
                    observe_probe_for_key(cache_key, &word, &bpm, &res, frame_hash);
                    flush_if_dirty_for_key(cache_key);
                }
            });
        }
    }
}

#[inline]
fn is_third_person_pronoun(w: &str) -> Option<PronounTarget> {
    match w {
        "他" | "他們" => Some(PronounTarget::He),
        "她" | "她們" => Some(PronounTarget::She),
        "它" | "它們" => Some(PronounTarget::It),
        "牠" | "牠們" => Some(PronounTarget::Animal),
        _ => None,
    }
}

#[inline]
fn is_second_person_pronoun(w: &str) -> Option<&'static str> {
    match w {
        "您" => Some("您"),
        "你" | "你們" => Some("你"),
        "妳" | "妳們" => Some("妳"),
        _ => None,
    }
}

const DOMAIN_POLITICS_LAW_WORDS: &[&str] = &[
    "立法院", "質詢", "法案", "委員", "修法", "國會", "選區", "政見", "預算", "議會", "條例",
    "憲法", "司法", "訴訟", "判決", "政黨", "選舉", "監督", "院會",
];
const DOMAIN_TECH_ENG_WORDS: &[&str] = &[
    "系統", "程式", "演算法", "模型", "架構", "晶片", "伺服器", "軟體", "編譯", "程式碼", "測試",
    "部署", "研發", "核心", "資料",
];
const DOMAIN_ARTS_MEDIA_WORDS: &[&str] = &[
    "電影", "劇本", "拍攝", "採訪", "報導", "演出", "作品", "音樂會", "展覽", "首映", "節目",
    "出版", "創作", "舞台",
];
const DOMAIN_BUSINESS_WORDS: &[&str] = &[
    "營收", "財報", "股價", "投資", "併購", "董事會", "股東", "策略", "營運", "市場", "業績",
    "簽約",
];
const DOMAIN_SPORTS_WORDS: &[&str] = &[
    "比賽", "決賽", "冠軍", "得分", "上場", "訓練", "教練", "選手", "晉級", "球賽",
];
const DOMAIN_ACADEMIA_EDU_WORDS: &[&str] = &[
    "論文", "研究", "期刊", "實驗室", "演講", "講座", "門診", "病患", "診斷", "醫學",
];

fn find_domain_word_in_mask(mask: u32, word: &str) -> Option<&'static str> {
    if (mask & DOMAIN_POLITICS_LAW) != 0 {
        if let Some(&w) = DOMAIN_POLITICS_LAW_WORDS.iter().find(|&&w| w == word) {
            return Some(w);
        }
    }
    if (mask & DOMAIN_TECH_ENG) != 0 {
        if let Some(&w) = DOMAIN_TECH_ENG_WORDS.iter().find(|&&w| w == word) {
            return Some(w);
        }
    }
    if (mask & DOMAIN_ARTS_MEDIA) != 0 {
        if let Some(&w) = DOMAIN_ARTS_MEDIA_WORDS.iter().find(|&&w| w == word) {
            return Some(w);
        }
    }
    if (mask & DOMAIN_BUSINESS) != 0 {
        if let Some(&w) = DOMAIN_BUSINESS_WORDS.iter().find(|&&w| w == word) {
            return Some(w);
        }
    }
    if (mask & DOMAIN_SPORTS) != 0 {
        if let Some(&w) = DOMAIN_SPORTS_WORDS.iter().find(|&&w| w == word) {
            return Some(w);
        }
    }
    if (mask & DOMAIN_ACADEMIA_EDU) != 0 {
        if let Some(&w) = DOMAIN_ACADEMIA_EDU_WORDS.iter().find(|&&w| w == word) {
            return Some(w);
        }
    }
    None
}

const HONORIFIC_VERB_CUES: &[&str] = &[
    "請教", "匯報", "拜託", "審核", "請問", "打擾", "指教", "向您", "請問您", "麻煩", "敬請",
];

const PUBLIC_FIGURE_CONTEXT_CUES: &[&str] = &[
    "立法院", "質詢", "法案", "國會", "採訪", "報導", "新聞", "記者會", "演講", "公開", "議會",
    "電影", "市長", "選舉", "政見", "修法", "判決", "聲明", "訪問",
];

const FAMILY_ELDER_CONTEXT_CUES: &[&str] = &[
    "退休", "回診", "保重", "孫子", "老家", "養生", "身體硬朗", "晚輩", "聚餐", "家人", "提醒",
    "順便", "阿姨", "姑姑", "叔叔", "伯伯", "外婆", "奶奶", "醫院", "散步", "照顧",
];

const YOUTH_CONTEXT_CUES: &[&str] = &[
    "畢業", "實習", "打工", "學弟", "學妹", "社群", "宿舍", "剛出社會", "系上", "社團", "考試",
];

const DISPOSAL_ACTION_VERBS: &[&str] = &[
    "打開", "開啟", "關閉", "關掉", "拿走", "收好", "放好", "修好", "啟動", "檢查", "拆開",
    "搬走", "接上", "插上", "拔掉", "更新", "刪除", "重置",
];

/// 快速預檢 DAG 是否涉及個人語意圖譜與近期實體暫存器之觸發條件
pub fn dag_has_user_sem_trigger(
    cache_key: usize,
    dag: &HashMap<usize, Vec<LatticeNode>>,
) -> bool {
    if cache_key == 0 || !ANY_ACTIVE.load(Ordering::Acquire) {
        return false;
    }
    let Ok(map) = store().read() else {
        return false;
    };
    let Some(st) = map.get(&cache_key) else {
        return false;
    };
    if st.file.entries.is_empty() && st.recent_entities.is_empty() {
        return false;
    }
    let active_domain_mask: u32 = st.recent_entities.iter().fold(0u32, |acc, m| acc | m.domain_mask);

    for nodes in dag.values() {
        for n in nodes {
            let w = n.word.as_str();
            if is_third_person_pronoun(w).is_some() || is_second_person_pronoun(w).is_some() {
                return true;
            }
            if let Some(indices) = st.by_word.get(w) {
                if indices
                    .iter()
                    .any(|&i| !st.file.entries[i].is_official_managed())
                {
                    return true;
                }
            }
            if HONORIFIC_VERB_CUES.contains(&w) {
                return true;
            }
            if active_domain_mask != 0 && find_domain_word_in_mask(active_domain_mask, w).is_some() {
                return true;
            }
        }
    }
    false
}

/// 計算單句候選路徑在 `user_sem_profile.rsem` ＋ `RecentEntityRegister` 下之四重語意調整分。
#[inline]
pub fn score_user_sem_sentence_with_prefix(
    cache_key: usize,
    nodes: &[LatticeNode],
    ctx_prefix: &str,
) -> f64 {
    score_user_sem_sentence_with_year(cache_key, nodes, ctx_prefix, current_gregorian_year())
}

pub fn score_user_sem_sentence_with_year(
    cache_key: usize,
    nodes: &[LatticeNode],
    ctx_prefix: &str,
    current_year: u16,
) -> f64 {
    if cache_key == 0 || nodes.is_empty() || !ANY_ACTIVE.load(Ordering::Acquire) {
        return 0.0;
    }
    let Ok(map) = store().read() else {
        return 0.0;
    };
    let Some(st) = map.get(&cache_key) else {
        return 0.0;
    };
    if st.file.entries.is_empty() && st.recent_entities.is_empty() {
        return 0.0;
    }

    let sentence: String = nodes.iter().map(|n| n.word.as_str()).collect();
    let combined_ctx = format!("{ctx_prefix} {sentence}");
    let mut delta = 0.0f64;

    // 收集本句內命中的所有已建檔且未由官方詞庫接管之詞條
    let mut sentence_entities: Vec<(usize, &UserSemEntry)> = Vec::new();
    for (idx, n) in nodes.iter().enumerate() {
        if let Some(e) = st.get_entry(&n.word, &n.bopomofo) {
            if !e.is_official_managed() {
                sentence_entities.push((idx, e));
            }
        }
    }

    // ── (1) 已收斂 POS／角色構式凝聚力加分（把[N]打開 / 正在[V]中 / 非常[A]）─────────
    for &(idx, entry) in &sentence_entities {
        let prev_w = idx.checked_sub(1).and_then(|i| nodes.get(i)).map(|n| n.word.as_str()).unwrap_or("");
        let next_w = nodes.get(idx + 1).map(|n| n.word.as_str()).unwrap_or("");
        let confirmed_or_prior = entry.state == ProfileState::Confirmed
            || entry.category() != EntityCategory::Unknown;
        if confirmed_or_prior {
            let is_inanim_tool = matches!(
                entry.category(),
                EntityCategory::Object | EntityCategory::Brand
            ) || entry
                .top_pos_index()
                .is_some_and(|(pos, p)| pos == 0 && p >= 0.55)
                || entry.role_mass(1) >= 0.35
                || entry.role_mass(2) >= 0.35;
            if is_inanim_tool
                && matches!(prev_w, "把" | "將")
                && (DISPOSAL_ACTION_VERBS.contains(&next_w)
                    || DISPOSAL_ACTION_VERBS.iter().any(|v| sentence.contains(v)))
            {
                delta += 3.5;
            }
            if entry.state == ProfileState::Confirmed {
                if let Some((top_pos, p)) = entry.top_pos_index() {
                    if top_pos == 3 && p >= 0.55 && matches!(prev_w, "正在" | "已經" | "開始" | "在") {
                        delta += 2.5;
                    } else if top_pos == 4 && p >= 0.55 && matches!(prev_w, "非常" | "很" | "太" | "十分") {
                        delta += 2.5;
                    }
                }
            }
        }
    }

    // 決定主導第三人稱目標與敬語目標（句中顯性實體優先，其次為前文 ctx_prefix 最右提及實體，最後為最近提及實體）
    let mut prefix_ent: Option<(usize, &UserSemEntry)> = None;
    if sentence_entities.is_empty() && !ctx_prefix.is_empty() {
        let mut best_len = 0usize;
        for e in &st.file.entries {
            if e.word.is_empty() || e.is_official_managed() {
                continue;
            }
            if let Some(pos) = ctx_prefix.rfind(&e.word) {
                let end = pos + e.word.len();
                let wlen = e.word.len();
                if prefix_ent.map_or(true, |(be, _)| end > be || (end == be && wlen > best_len)) {
                    prefix_ent = Some((end, e));
                    best_len = wlen;
                }
            }
        }
    }

    let temp_recent_holder: Option<UserSemEntry>;
    let mut active_ent_end_in_prefix: Option<usize> = None;
    let active_entity: Option<&UserSemEntry> = if let Some(&(_, e)) = sentence_entities.last() {
        Some(e)
    } else if let Some((end_p, e)) = prefix_ent {
        active_ent_end_in_prefix = Some(end_p);
        Some(e)
    } else if let Some(last_m) = st.recent_entities.back() {
        temp_recent_holder = Some(last_m.as_temp_entry());
        temp_recent_holder.as_ref()
    } else {
        None
    };

    // ── (2) 第三人稱代詞共指（他／她／它／牠）─────────────────────────────────────
    let pron3_count = nodes
        .iter()
        .filter(|n| is_third_person_pronoun(&n.word).is_some())
        .count();
    let surface_pron3_count =
        super::discourse_reranker::count_surface_third_person_pronouns(&sentence);
    let skip_scalar_multi_pronoun =
        sentence_entities.is_empty() && (pron3_count >= 2 || surface_pron3_count >= 2);
    if !skip_scalar_multi_pronoun {
        if let Some(ent) = active_entity {
            if let Some(target_p) = ent.preferred_pronoun_kind() {
                let suppressed_by_newer_ling_antecedent =
                    if sentence_entities.is_empty() && !ctx_prefix.is_empty() {
                        super::discourse_reranker::detect_latest_prefix_antecedent_with_pos(
                            ctx_prefix,
                        )
                        .is_some_and(|(ling_end, ling_kind)| {
                            use super::discourse_reranker::PrefixAntecedent;
                            let ling_target = match ling_kind {
                                PrefixAntecedent::Male => PronounTarget::He,
                                PrefixAntecedent::Female => PronounTarget::She,
                                PrefixAntecedent::Inanimate => PronounTarget::It,
                                PrefixAntecedent::Animal => PronounTarget::Animal,
                            };
                            ling_target != target_p
                                && active_ent_end_in_prefix.map_or(true, |e_end| ling_end > e_end)
                        })
                    } else {
                        false
                    };
                if !suppressed_by_newer_ling_antecedent {
                    for n in nodes {
                        if let Some(p_kind) = is_third_person_pronoun(&n.word) {
                            if p_kind == target_p {
                                delta += 4.0;
                            } else {
                                delta -= 1.8;
                            }
                        }
                    }
                }
            }
        }
    }

    // ── (3) 人際關係與敬語語氣連動（你／妳／您 ＋ 敬稱動詞）────────────────────────
    let second_target: Option<SecondPersonTarget> = active_entity.and_then(|ent| {
        if ent.relation() == SocialRelation::PublicFigure {
            // 公眾人物／名人維持第三人稱討論對象，絕不誤切換為第二人稱敬語「您」
            None
        } else if matches!(
            ent.relation(),
            SocialRelation::SuperiorClient | SocialRelation::FamilyElder
        ) {
            Some(SecondPersonTarget::Honorific)
        } else if ent.birth_year > 0
            && current_year > ent.birth_year
            && (current_year - ent.birth_year) >= 60
            && matches!(ent.relation(), SocialRelation::FriendPeer | SocialRelation::Colleague)
        {
            // 同為朋友／同事但年長高齡差距顯著時，溫和提高敬稱敏感度
            Some(SecondPersonTarget::Honorific)
        } else if matches!(
            ent.relation(),
            SocialRelation::FriendPeer | SocialRelation::JuniorChild | SocialRelation::Spouse
        ) {
            if ent.gender() == EntityGender::Female {
                Some(SecondPersonTarget::CasualFemale)
            } else {
                Some(SecondPersonTarget::CasualMaleNeutral)
            }
        } else {
            None
        }
    });

    if let Some(s_tgt) = second_target {
        let mut applied_honorific_verb = false;
        for n in nodes {
            if let Some(p2) = is_second_person_pronoun(&n.word) {
                match s_tgt {
                    SecondPersonTarget::Honorific => {
                        if p2 == "您" {
                            delta += 3.8;
                        } else {
                            delta -= 1.5;
                        }
                    }
                    SecondPersonTarget::CasualFemale => {
                        if p2 == "妳" {
                            delta += 2.2;
                        } else if p2 == "您" {
                            delta -= 1.2;
                        }
                    }
                    SecondPersonTarget::CasualMaleNeutral => {
                        if p2 == "你" {
                            delta += 2.2;
                        } else if p2 == "您" {
                            delta -= 1.2;
                        }
                    }
                }
            }
            if s_tgt == SecondPersonTarget::Honorific
                && !applied_honorific_verb
                && HONORIFIC_VERB_CUES.iter().any(|&hv| n.word.contains(hv))
            {
                delta += 1.8;
                applied_honorific_verb = true;
            }
        }
    }

    // ── (4) 公眾人物領域同音詞提權 × 同音不同字實體雙維分流 × 雙向逆向自洽閉環 ────
    let active_domain_mask: u32 = sentence_entities
        .iter()
        .fold(0u32, |acc, &(_, e)| acc | e.domain_mask)
        | st.recent_entities
            .iter()
            .fold(0u32, |acc, m| acc | m.domain_mask);

    if active_domain_mask != 0 {
        let mut seen_dw: HashSet<&'static str> = HashSet::new();
        for n in nodes {
            if let Some(hit) = find_domain_word_in_mask(active_domain_mask, &n.word) {
                if seen_dw.insert(hit) {
                    delta += 3.5;
                }
            }
        }
    }

    if !sentence_entities.is_empty() {
        let has_public_cue = PUBLIC_FIGURE_CONTEXT_CUES
            .iter()
            .any(|&kw| combined_ctx.contains(kw));
        let has_family_elder_cue = FAMILY_ELDER_CONTEXT_CUES
            .iter()
            .any(|&kw| combined_ctx.contains(kw));
        let has_youth_cue = YOUTH_CONTEXT_CUES
            .iter()
            .any(|&kw| combined_ctx.contains(kw));

        // 逆向自洽線索（取自前文或同句已確立之人稱代詞）
        let has_she_cue = contains_standalone_pronoun(&combined_ctx, '她');
        let has_he_cue = contains_standalone_pronoun(&combined_ctx, '他');
        let has_honorific_nin_cue = combined_ctx.contains('您');

        for &(_, ent) in &sentence_entities {
            if ent.category() != EntityCategory::Person {
                continue;
            }
            let rel = ent.relation();
            let gen = ent.gender();
            let age = if ent.birth_year > 0 && current_year > ent.birth_year {
                Some(current_year - ent.birth_year)
            } else {
                None
            };

            if has_public_cue {
                if rel == SocialRelation::PublicFigure {
                    delta += 5.5;
                    if ent.domain_mask != 0
                        && nodes.iter().any(|n| find_domain_word_in_mask(ent.domain_mask, &n.word).is_some())
                    {
                        delta += 1.5;
                    }
                } else if rel.is_private() {
                    delta -= 2.5;
                }
            }

            if has_family_elder_cue {
                if matches!(
                    rel,
                    SocialRelation::FamilyElder
                        | SocialRelation::Spouse
                        | SocialRelation::SuperiorClient
                ) {
                    delta += 5.5;
                    if age.is_some_and(|a| a >= 60) {
                        delta += 2.0;
                    }
                } else if rel == SocialRelation::PublicFigure {
                    delta -= 2.5;
                } else if age.is_some_and(|a| a >= 60) {
                    delta += 2.5;
                }
            }

            if has_youth_cue {
                if matches!(rel, SocialRelation::JuniorChild | SocialRelation::FriendPeer)
                    || age.is_some_and(|a| a <= 32)
                {
                    delta += 3.0;
                } else if age.is_some_and(|a| a >= 60) {
                    delta -= 1.8;
                }
            }

            // 逆向自洽：已知「她／他／您」反向選定匹配的人名寫法
            if has_she_cue && !has_he_cue {
                if gen == EntityGender::Female {
                    delta += 3.0;
                } else if gen == EntityGender::Male {
                    delta -= 2.5;
                }
            } else if has_he_cue && !has_she_cue {
                if gen == EntityGender::Male {
                    delta += 2.0;
                } else if gen == EntityGender::Female {
                    delta -= 2.0;
                }
            }

            if has_honorific_nin_cue {
                if matches!(
                    rel,
                    SocialRelation::FamilyElder | SocialRelation::SuperiorClient
                ) {
                    delta += 3.0;
                } else if rel == SocialRelation::PublicFigure
                    || rel == SocialRelation::JuniorChild
                {
                    delta -= 2.0;
                }
            }
        }
    }

    delta.clamp(-USER_SEM_SCORE_CAP, USER_SEM_SCORE_CAP)
}

#[inline]
fn contains_standalone_pronoun(text: &str, target: char) -> bool {
    let chars: Vec<char> = text.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if c != target {
            continue;
        }
        if target == '他' {
            let prev = i.checked_sub(1).map(|j| chars[j]);
            let next = chars.get(i + 1).copied();
            if matches!(prev, Some('其' | '吉' | '利' | '排' | '無'))
                || matches!(next, Some('山' | '鄉' | '日' | '處' | '國' | '人' | '者'))
            {
                continue;
            }
        }
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_node(word: &str, bpm: &str, start: usize, end: usize) -> LatticeNode {
        LatticeNode {
            word: word.to_string(),
            bopomofo: bpm.to_string(),
            start_idx: start,
            end_idx: end,
            weight: 600,
        }
    }

    #[test]
    fn test_rsem0001_roundtrip_tamper_and_zero_raw_sentence_storage() {
        let mut f = UserSemProfileFile::default();
        let mut e1 = UserSemEntry::new("沈伯洋", "ㄕㄣˇ ㄅㄛˊ ㄧㄤˊ");
        e1.apply_plain_prior(
            EntityCategory::Person,
            EntityGender::Male,
            SocialRelation::PublicFigure,
            1982,
            "立法委員",
        );
        assert_ne!(e1.domain_mask & DOMAIN_POLITICS_LAW, 0);
        assert!(e1.is_public_eligible());

        let mut e2 = UserSemEntry::new("陳明仙", "ㄔㄣˊ ㄇㄧㄥˊ ㄒㄧㄢ");
        e2.apply_plain_prior(
            EntityCategory::Person,
            EntityGender::Female,
            SocialRelation::FamilyElder,
            1954,
            "",
        );
        assert!(!e2.is_public_eligible(), "private FamilyElder must NEVER be public-eligible");

        f.upsert(e1.clone());
        f.upsert(e2.clone());

        let bytes = f.to_bytes();
        assert_eq!(&bytes[0..8], RSEM_MAGIC);
        let parsed = UserSemProfileFile::from_bytes(&bytes).expect("parse valid RSEM0001");
        assert_eq!(parsed.entries.len(), 2);
        assert_eq!(parsed.get("沈伯洋", "ㄕㄣˇ ㄅㄛˊ ㄧㄤˊ").unwrap().birth_year, 1982);
        assert_eq!(
            parsed.get("陳明仙", "ㄔㄣˊ ㄇㄧㄥˊ ㄒㄧㄢ").unwrap().relation(),
            SocialRelation::FamilyElder
        );

        let mut tampered = bytes.clone();
        let idx = tampered.len() - 5;
        tampered[idx] ^= 0x3C;
        assert!(UserSemProfileFile::from_bytes(&tampered).is_err(), "tampered payload must fail FNV64");

        // 零原始句子儲存檢核：即使進行探針觀測，.rsem 位元組中也不得出現原始句子片段
        let raw_sentence_left = "昨天剛買的這台";
        let raw_sentence_right = "真的很順手";
        let fh = compute_frame_hash(raw_sentence_left, raw_sentence_right);
        let probe = ProbeSlotPosResult {
            pos_probs: [0.95, 0.01, 0.01, 0.01, 0.01, 0.01],
            role_probs: [0.90, 0.85, 0.70, 0.01, 0.0, 0.0, 0.01, 0.0, 0.0, 0.0],
            top_pos: 0,
        };
        let mut e3 = UserSemEntry::new("奇光器", "ㄑㄧˊ ㄍㄨㄤ ㄑㄧˋ");
        e3.observe_probe_result(&probe, fh, 1000);
        let mut f3 = UserSemProfileFile::default();
        f3.upsert(e3);
        let b3 = f3.to_bytes();
        let s3 = String::from_utf8_lossy(&b3);
        assert!(!s3.contains(raw_sentence_left));
        assert!(!s3.contains(raw_sentence_right));
    }

    #[test]
    fn test_bayesian_probe_convergence_state_machine() {
        let mut e = UserSemEntry::new("奇光器", "ㄑㄧˊ ㄍㄨㄤ ㄑㄧˋ");
        assert_eq!(e.state, ProfileState::Tentative);

        let tool_probe = ProbeSlotPosResult {
            pos_probs: [0.96, 0.01, 0.01, 0.01, 0.005, 0.005],
            role_probs: [0.92, 0.88, 0.80, 0.01, 0.0, 0.0, 0.01, 0.0, 0.0, 0.0],
            top_pos: 0,
        };
        let h1 = compute_frame_hash("把", "打開");
        e.observe_probe_result(&tool_probe, h1, 100);
        assert_eq!(e.state, ProfileState::Tentative, "single sentence should stay Tentative");

        let h2 = compute_frame_hash("這個", "很方便");
        e.observe_probe_result(&tool_probe, h2, 200);
        assert_eq!(
            e.state,
            ProfileState::Confirmed,
            "2 distinct frames with >=92% posterior should confirm"
        );

        // UserLocked 不可被自動覆寫
        e.state = ProfileState::UserLocked;
        let verb_probe = ProbeSlotPosResult {
            pos_probs: [0.02, 0.01, 0.01, 0.94, 0.01, 0.01],
            role_probs: [0.01, 0.01, 0.01, 0.01, 0.0, 0.0, 0.90, 0.0, 0.0, 0.0],
            top_pos: 3,
        };
        e.observe_probe_result(&verb_probe, compute_frame_hash("正在", "中"), 300);
        assert_eq!(e.state, ProfileState::UserLocked);
        assert_eq!(e.top_pos_index().unwrap().0, 0);
    }

    #[test]
    fn test_four_fold_disambiguation_scoring_dimensions() {
        let key = 0xDEAD_BEEF_5555usize;
        clear_for_key(key);

        let mut boss = UserSemEntry::new("林美玲", "ㄌㄧㄣˊ ㄇㄟˇ ㄌㄧㄥˊ");
        boss.apply_plain_prior(
            EntityCategory::Person,
            EntityGender::Female,
            SocialRelation::SuperiorClient,
            1975,
            "",
        );
        upsert_entry_for_key(key, boss);

        let mut pub_fig = UserSemEntry::new("陳明憲", "ㄔㄣˊ ㄇㄧㄥˊ ㄒㄧㄢˋ");
        pub_fig.apply_plain_prior(
            EntityCategory::Person,
            EntityGender::Male,
            SocialRelation::PublicFigure,
            1984,
            "立法委員",
        );
        upsert_entry_for_key(key, pub_fig);

        let mut fam_elder = UserSemEntry::new("陳明仙", "ㄔㄣˊ ㄇㄧㄥˊ ㄒㄧㄢˋ");
        fam_elder.apply_plain_prior(
            EntityCategory::Person,
            EntityGender::Female,
            SocialRelation::FamilyElder,
            1954,
            "",
        );
        upsert_entry_for_key(key, fam_elder);

        // 上司剛出現 → 「請問您」勝過「請問你」，且「她」勝過「他」
        record_committed_for_key(key, "剛才林美玲交代過了，", &[], "", false);
        let q_nin = vec![mk_node("請問", "ㄑㄧㄥˇ ㄨㄣˋ", 0, 2), mk_node("您", "ㄋㄧㄣˊ", 2, 3)];
        let q_ni = vec![mk_node("請問", "ㄑㄧㄥˇ ㄨㄣˋ", 0, 2), mk_node("你", "ㄋㄧˇ", 2, 3)];
        assert!(
            score_user_sem_sentence_with_year(key, &q_nin, "", 2026)
                > score_user_sem_sentence_with_year(key, &q_ni, "", 2026)
        );
        let she_s = vec![mk_node("她", "ㄊㄚ", 0, 1), mk_node("說", "ㄕㄨㄛ", 1, 2)];
        let he_s = vec![mk_node("他", "ㄊㄚ", 0, 1), mk_node("說", "ㄕㄨㄛ", 1, 2)];
        assert!(
            score_user_sem_sentence_with_year(key, &she_s, "", 2026)
                > score_user_sem_sentence_with_year(key, &he_s, "", 2026)
        );

        // 名人出現 → 「他」勝出、領域詞「質詢」勝出，且不誤切敬語「您」
        record_committed_for_key(key, "陳明憲昨天發表聲明。", &[], "", false);
        assert!(
            score_user_sem_sentence_with_year(key, &he_s, "", 2026)
                > score_user_sem_sentence_with_year(key, &she_s, "", 2026)
        );
        assert!(
            (score_user_sem_sentence_with_year(key, &q_nin, "", 2026)
                - score_user_sem_sentence_with_year(key, &q_ni, "", 2026))
            .abs()
                < 1e-6
        );
        let q_zy = vec![mk_node("質詢", "ㄓˊ ㄒㄩㄣˊ", 0, 2)];
        let q_comp = vec![mk_node("諮詢", "ㄗ ㄒㄩㄣˊ", 0, 2)];
        assert!(
            score_user_sem_sentence_with_year(key, &q_zy, "", 2026)
                > score_user_sem_sentence_with_year(key, &q_comp, "", 2026)
        );

        // 同音不同字分流：退休／回診選長輩「陳明仙」；質詢／法案選公眾人物「陳明憲」
        let fam_a = vec![
            mk_node("陳明仙", "ㄔㄣˊ ㄇㄧㄥˊ ㄒㄧㄢˋ", 0, 3),
            mk_node("下個月", "ㄒㄧㄚˋ ㄍㄜ˙ ㄩㄝˋ", 3, 6),
            mk_node("退休", "ㄊㄨㄟˋ ㄒㄧㄡ", 6, 8),
        ];
        let fam_b = vec![
            mk_node("陳明憲", "ㄔㄣˊ ㄇㄧㄥˊ ㄒㄧㄢˋ", 0, 3),
            mk_node("下個月", "ㄒㄧㄚˋ ㄍㄜ˙ ㄩㄝˋ", 3, 6),
            mk_node("退休", "ㄊㄨㄟˋ ㄒㄧㄡ", 6, 8),
        ];
        assert!(
            score_user_sem_sentence_with_year(key, &fam_a, "", 2026)
                > score_user_sem_sentence_with_year(key, &fam_b, "", 2026)
        );

        let pol_b = vec![
            mk_node("陳明憲", "ㄔㄣˊ ㄇㄧㄥˊ ㄒㄧㄢˋ", 0, 3),
            mk_node("提出", "ㄊㄧˊ ㄔㄨ", 3, 5),
            mk_node("法案", "ㄈㄚˇ ㄢˋ", 5, 7),
        ];
        let pol_a = vec![
            mk_node("陳明仙", "ㄔㄣˊ ㄇㄧㄥˊ ㄒㄧㄢˋ", 0, 3),
            mk_node("提出", "ㄊㄧˊ ㄔㄨ", 3, 5),
            mk_node("法案", "ㄈㄚˇ ㄢˋ", 5, 7),
        ];
        assert!(
            score_user_sem_sentence_with_year(key, &pol_b, "", 2026)
                > score_user_sem_sentence_with_year(key, &pol_a, "", 2026)
        );

        // 逆向自洽：前文已確定「她／您」 → 反向鎖定陰性長輩「陳明仙」
        let rev_a = vec![mk_node("陳明仙", "ㄔㄣˊ ㄇㄧㄥˊ ㄒㄧㄢˋ", 0, 3), mk_node("來了", "ㄌㄞˊ ˙ㄌㄜ", 3, 5)];
        let rev_b = vec![mk_node("陳明憲", "ㄔㄣˊ ㄇㄧㄥˊ ㄒㄧㄢˋ", 0, 3), mk_node("來了", "ㄌㄞˊ ˙ㄌㄜ", 3, 5)];
        assert!(
            score_user_sem_sentence_with_year(key, &rev_a, "請問您昨天看到她了嗎", 2026)
                > score_user_sem_sentence_with_year(key, &rev_b, "請問您昨天看到她了嗎", 2026)
        );

        // 所有格親屬轉換防護：前文出現「陳明憲立委的太太叫做心慧、千尋，」時，不得因陳明憲為男性而反推「他」蓋過「太太」之陰性共指；
        // 但若前文僅有「陳明憲昨天在立法院質詢，」未發生親屬主語移轉，仍應維持「他 > 她」。
        assert!(
            score_user_sem_sentence_with_year(
                key,
                &he_s,
                "陳明憲立委的太太叫做心慧、千尋，",
                2026,
            ) <= score_user_sem_sentence_with_year(
                key,
                &she_s,
                "陳明憲立委的太太叫做心慧、千尋，",
                2026,
            ),
            "newer linguistic antecedent 太太 after registered male entity must suppress stale male pronoun bias"
        );
        assert!(
            score_user_sem_sentence_with_year(key, &he_s, "陳明憲昨天在立法院質詢，", 2026)
                > score_user_sem_sentence_with_year(key, &she_s, "陳明憲昨天在立法院質詢，", 2026),
            "registered male entity without newer conflicting antecedent must still favor 他 over 她 via ctx_prefix"
        );

        clear_for_key(key);
    }
}
