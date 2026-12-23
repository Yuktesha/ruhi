//! # `config_sync` — 如喜輸入法雙軌設定檔載入與跨目錄同步引擎
//!
//! 完整相容並取代原 `settings_window.py` 之 `load_settings` 與 `save_settings`：
//! 1. 讀寫結構化偏好設定檔 `settings_config.json`（涵蓋 `appearance`、`keyboard`、`grammar`、`ai_and_privacy` 四大區塊）。
//! 2. 自動將核心打字與候選座參數同步寫入 `ruhi-tsf` 讀取的扁平化 `config.json`（涵蓋專案根目錄、`scripts/`、`dist/` 與 `%APPDATA%/Ruhi/`），確保設定變更即時生效，且完整保留既有 AI API 金鑰與自訂欄位。

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::fs;
use std::path::{Path, PathBuf};

/// 外觀與候選座設定 (`appearance`)
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AppearanceSettings {
    pub input_display_mode: String,
    #[serde(default = "default_desk_drag_behavior")]
    pub desk_drag_behavior: String,
    pub orientation: String,
    pub font_size: i32,
    #[serde(default = "default_candidate_font_size")]
    pub candidate_font_size: i32,
    #[serde(default = "default_desk_opacity")]
    pub desk_opacity: i32,
    pub max_composition_chars: i32,
    pub theme: String,
    pub show_bopomofo: bool,
    pub capsule_mode: String,
    pub zoom_level: i32,
    pub geometry: String,
    pub sidebar_width: i32,
    #[serde(default = "default_ui_lang")]
    pub ui_lang: String,
}

fn default_ui_lang() -> String {
    "auto".to_string()
}

/// 解析實際生效之介面語系 (`"zh-TW"`, `"en-US"`, `"ja-JP"`, `"ko-KR"`)
pub fn resolve_effective_ui_lang(configured_ui_lang: &str) -> &'static str {
    let trimmed = configured_ui_lang.trim().to_ascii_lowercase();
    if trimmed.starts_with("zh") {
        return "zh-TW";
    }
    if trimmed.starts_with("en") {
        return "en-US";
    }
    if trimmed.starts_with("ja") || trimmed == "jp" {
        return "ja-JP";
    }
    if trimmed.starts_with("ko") || trimmed == "kr" {
        return "ko-KR";
    }
    atg_lib::platform::detect_system_ui_language()
}

#[allow(dead_code)]
fn _unused_appearance_end() {
}

fn default_candidate_font_size() -> i32 {
    24
}

fn default_desk_opacity() -> i32 {
    95
}

pub fn default_desk_drag_behavior() -> String {
    "temp_nudge".to_string()
}

pub fn normalize_desk_drag_behavior(raw: &str) -> String {
    ruhi::desk_ui::normalize_desk_drag_behavior(raw).to_string()
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        Self {
            input_display_mode: "smart_auto".to_string(),
            desk_drag_behavior: default_desk_drag_behavior(),
            orientation: "horizontal".to_string(),
            font_size: 32,
            candidate_font_size: 24,
            desk_opacity: 95,
            max_composition_chars: 30,
            theme: "system".to_string(),
            show_bopomofo: true,
            capsule_mode: "mini_capsule".to_string(),
            zoom_level: 0,
            geometry: "1020x740".to_string(),
            sidebar_width: 260,
            ui_lang: "auto".to_string(),
        }
    }
}

/// 鍵盤配置、歐文混打與標點結算設定 (`keyboard`)
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct KeyboardSettings {
    pub layout: String,
    pub enabled_keyboard_modes: Vec<String>,
    pub space_behavior: String,
    pub capslock_switch: String,
    #[serde(default = "default_mode_switch_key")]
    pub mode_switch_key: String,
    pub candidate_keys: String,
    #[serde(default = "default_candidate_priority")]
    pub candidate_priority: String,
    pub backspace_mode: String,
    pub enable_mixed_english: bool,
    pub mixed_english_mode: String,
    pub mixed_english_min_len: i32,
    #[serde(default = "default_mixed_typing_modes")]
    pub mixed_typing_modes: Vec<String>,
    pub punctuation_commit_mode: String,
    pub q_cycle_max: i32,
    #[serde(default)]
    pub enable_array30_coach: bool,
    #[serde(default = "default_reverse_coach_target")]
    pub reverse_coach_target: String,
    #[serde(default = "default_four_corner_keymap")]
    pub four_corner_keymap: String,
    #[serde(default = "default_korean_layout")]
    pub korean_layout: String,
    #[serde(default = "default_last_keyboard_mode")]
    pub last_keyboard_mode: String,
    #[serde(default = "default_backtick_mode")]
    pub backtick_inline_mode: String,
    #[serde(default = "default_tilde_toggle_mode")]
    pub tilde_toggle_mode: String,
    #[serde(default = "default_aux_ime_mode")]
    pub shift_down_mode: String,
    #[serde(default)]
    pub fullwidth_mode: bool,
    #[serde(default = "default_shift_space_toggle_fullwidth")]
    pub shift_space_toggle_fullwidth: bool,
    #[serde(default = "default_halfwidth_punct_mode")]
    pub halfwidth_punct_mode: String,
    #[serde(default = "default_tab_key_mode")]
    pub tab_key_mode: String,
    #[serde(default = "default_western_languages")]
    pub western_languages: Vec<String>,
}

pub const SUPPORTED_WESTERN_LANGUAGES: [&str; 5] = ["en", "fr", "de", "es", "sa_am"];

pub fn default_western_languages() -> Vec<String> {
    vec!["en".to_string()]
}

pub fn normalize_western_languages(langs: &[String]) -> Vec<String> {
    let mut normalized = Vec::new();
    for item in langs {
        let low = item.trim().to_ascii_lowercase();
        if SUPPORTED_WESTERN_LANGUAGES.contains(&low.as_str())
            && !normalized.iter().any(|existing: &String| existing == &low)
        {
            normalized.push(low);
        }
    }
    if normalized.is_empty() {
        default_western_languages()
    } else {
        normalized
    }
}

fn default_shift_space_toggle_fullwidth() -> bool {
    true
}

fn default_halfwidth_punct_mode() -> String {
    "fullwidth".to_string()
}

fn default_tab_key_mode() -> String {
    "associative".to_string()
}

pub fn default_candidate_priority() -> String {
    "frequency".to_string()
}

pub fn normalize_candidate_priority(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "word_first" | "word" | "words" => "word_first".to_string(),
        "char_first" | "char" | "chars" => "char_first".to_string(),
        _ => "frequency".to_string(),
    }
}

fn default_reverse_coach_target() -> String {
    "none".to_string()
}

fn default_four_corner_keymap() -> String {
    "blind_closed_loop".to_string()
}

pub fn default_korean_layout() -> String {
    "romaja".to_string()
}

pub fn normalize_korean_layout(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "dubeolsik" | "korean_2set" | "2set" | "ko_2set" => "dubeolsik".to_string(),
        _ => "romaja".to_string(),
    }
}

fn default_last_keyboard_mode() -> String {
    "english".to_string()
}

fn default_backtick_mode() -> String {
    "user_abbrev".to_string()
}

fn default_aux_ime_mode() -> String {
    "longkan".to_string()
}

fn default_tilde_toggle_mode() -> String {
    "punct".to_string()
}

fn default_mode_switch_key() -> String {
    "capslock_and_long_shift".to_string()
}

pub fn normalize_mode_switch_key(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "capslock" | "caps" | "caps_lock" => "capslock".to_string(),
        "shift" | "shift_tap" | "single_shift" => "shift".to_string(),
        _ => "capslock_and_long_shift".to_string(),
    }
}

pub fn normalize_backspace_mode(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "char" | "chewing" | "syllable" => "char".to_string(),
        "phonetic" | "gboard" | "bopomofo" => "phonetic".to_string(),
        _ => "three_tier".to_string(),
    }
}

pub fn default_mixed_typing_modes() -> Vec<String> {
    vec![
        "standard".to_string(),
        "cangjie".to_string(),
        "four_corner".to_string(),
        "array30".to_string(),
    ]
}

impl Default for KeyboardSettings {
    fn default() -> Self {
        Self {
            layout: "hsu".to_string(),
            enabled_keyboard_modes: vec![
                "hsu".to_string(),
                "longkan".to_string(),
                "japanese".to_string(),
            ],
            space_behavior: "commit_first".to_string(),
            capslock_switch: "capital_lock".to_string(),
            mode_switch_key: default_mode_switch_key(),
            candidate_keys: "123456789".to_string(),
            candidate_priority: default_candidate_priority(),
            backspace_mode: "three_tier".to_string(),
            enable_mixed_english: true,
            mixed_english_mode: "contextual_stream".to_string(),
            mixed_english_min_len: 4,
            mixed_typing_modes: default_mixed_typing_modes(),
            punctuation_commit_mode: "A".to_string(),
            q_cycle_max: 3,
            enable_array30_coach: false,
            reverse_coach_target: "none".to_string(),
            four_corner_keymap: "blind_closed_loop".to_string(),
            korean_layout: default_korean_layout(),
            last_keyboard_mode: "english".to_string(),
            backtick_inline_mode: "user_abbrev".to_string(),
            tilde_toggle_mode: "punct".to_string(),
            shift_down_mode: "longkan".to_string(),
            fullwidth_mode: false,
            shift_space_toggle_fullwidth: true,
            halfwidth_punct_mode: "fullwidth".to_string(),
            tab_key_mode: "associative".to_string(),
            western_languages: default_western_languages(),
        }
    }
}

/// 現代漢語八大語法引擎與語意調校工作室權限階層設定 (`grammar`)
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct GrammarSettings {
    pub enable_all_eight_phases: bool,
    pub enable_de_vs_de_translingual: bool,
    pub enable_colloquial_biases: bool,
    pub enable_hot_reload: bool,
    /// 語意調校工作室三層分級模式：
    /// - `"pure"` (Lv.1 一般使用者純享模式：隱藏複雜語意調校面板，僅保留一鍵匿名回報)
    /// - `"expert_sandbox"` (Lv.2 進階專家沙盒模式：啟用語意調校工作室，所有規則須通過記憶體內 Viterbi 三重零迴歸沙盒驗證方可套用至本機個人層，附一鍵還原)
    /// - `"maintainer"` (Lv.3 核心總工程師模式：完整開放全域 `patterns_user.jsonl` 多維槽位陣列編輯、黃金基準入庫與 Tailcat 發布)
    #[serde(default = "default_studio_access_tier")]
    pub studio_access_tier: String,
    /// 文言單字語體引擎模式（`"auto"` 預設自動偵測 / `"off"` 停用 / `"explicit"` 手動強制開啟）
    #[serde(default = "default_classical_mode")]
    pub classical_mode: String,
    /// 選配輕量神經語言模型重排序（RLNM0001 Sidecar）
    #[serde(default)]
    pub enable_neural_reranker: bool,
    /// 神經重排分數混合權重 $\lambda$
    #[serde(default = "default_neural_reranker_lambda")]
    pub neural_reranker_lambda: f64,
    /// 神經重排 IPC 逾時上限（毫秒）
    #[serde(default = "default_neural_reranker_timeout_ms")]
    pub neural_reranker_timeout_ms: u16,
    /// 異體雙寫自動記憶開關（例如：台北/臺北、台灣/臺灣、公布/公佈）
    #[serde(default = "default_true")]
    pub variant_memory_enabled: bool,
    /// 近期詞彙與改字快取記憶開關（`user_cache_lm.tsv` 與主題快取；關閉後採純無狀態解碼）
    #[serde(default = "default_true")]
    pub enable_recent_cache: bool,
    /// 異體雙寫偏好預設集（`"general"` 一般自動學習 / `"official_tw"` 中華民國公文書正寫偏好 / `"custom"` 完全手動自訂）
    #[serde(default = "default_variant_preset")]
    pub variant_preset: String,
    /// GOLD 多語可插拔語言模型與本機語意分析器開關
    #[serde(default)]
    pub enable_gold_lm: bool,
    /// GOLD GoldAutoRouter 語系／語境自動無感分流開關
    #[serde(default = "default_true")]
    pub enable_gold_auto_route: bool,
    /// GOLD 語意分析融合權重 $\lambda_{gold}$
    #[serde(default = "default_gold_lm_lambda")]
    pub gold_lm_lambda: f64,
}

pub fn default_classical_mode() -> String {
    "auto".to_string()
}

pub fn default_variant_preset() -> String {
    "general".to_string()
}

pub fn normalize_variant_preset(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "official_tw" | "official" | "tw_official" => "official_tw".to_string(),
        "custom" | "manual" => "custom".to_string(),
        _ => "general".to_string(),
    }
}

pub fn default_neural_reranker_lambda() -> f64 {
    4.5
}

pub fn default_neural_reranker_timeout_ms() -> u16 {
    35
}

pub fn default_gold_lm_lambda() -> f64 {
    0.45
}

pub fn normalize_classical_mode(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "off" | "modern_only" | "modern" => "off".to_string(),
        "explicit" | "classical_explicit" => "explicit".to_string(),
        _ => "auto".to_string(),
    }
}

pub fn default_studio_access_tier() -> String {
    "pure".to_string()
}

impl Default for GrammarSettings {
    fn default() -> Self {
        Self {
            enable_all_eight_phases: true,
            enable_de_vs_de_translingual: true,
            enable_colloquial_biases: true,
            enable_hot_reload: true,
            studio_access_tier: default_studio_access_tier(),
            classical_mode: default_classical_mode(),
            enable_neural_reranker: false,
            neural_reranker_lambda: default_neural_reranker_lambda(),
            neural_reranker_timeout_ms: default_neural_reranker_timeout_ms(),
            variant_memory_enabled: true,
            enable_recent_cache: true,
            variant_preset: default_variant_preset(),
            enable_gold_lm: false,
            enable_gold_auto_route: true,
            gold_lm_lambda: default_gold_lm_lambda(),
        }
    }
}

/// 官方預設之公開遙測投遞端點（Google Apps Script Web App 投遞網址）。
/// 一般使用者勾選同意匿名回傳後，開箱即用可直接投遞改字雙句；
/// 若未來端點輪替，客戶端亦會自動從 `tailcat_official_feed.json` 的 `telemetry_intake_url` 動態更新。
pub const DEFAULT_CLOUD_SHEET_WEBHOOK_URL: &str =
    "https://script.google.com/macros/s/AKfycbzH-n5YhBFSUPZUiUWfZXw46qp9OYliLlnijGmHMpIs4F0Ve_2ZM6k2mNpeoSnU6NMt/exec";

/// 存放 Webhook 網址之環境變數名稱
pub const CLOUD_SHEET_WEBHOOK_ENV: &str = "RUHI_CLOUD_SHEET_WEBHOOK_URL";

/// 存放開發者管理端權杖（供 `fetch_pending` / `mark_tuned` 使用）之環境變數名稱
pub const CLOUD_SHEET_ADMIN_TOKEN_ENV: &str = "RUHI_CLOUD_SHEET_ADMIN_TOKEN";

/// 解析實際使用之雲端試算表投遞網址（四層優先序）：
/// 1. 環境變數 `RUHI_CLOUD_SHEET_WEBHOOK_URL`（開發者或測試覆寫）
/// 2. 使用者於設定檔明確自訂之非預設網址
/// 3. Tailcat 雲端動態清單（`federation_sync_state.json` 或 `tailcat_official_feed.json`）中之 `telemetry_intake_url`（支援免重裝動態輪替網址）
/// 4. 內建官方預設投遞網址 `DEFAULT_CLOUD_SHEET_WEBHOOK_URL`
pub fn resolve_cloud_sheet_webhook_url(configured: &str) -> String {
    if let Ok(env_url) = std::env::var(CLOUD_SHEET_WEBHOOK_ENV) {
        let t = env_url.trim();
        if !t.is_empty() {
            return t.to_string();
        }
    }

    let c = configured.trim();
    if !c.is_empty() && c != DEFAULT_CLOUD_SHEET_WEBHOOK_URL {
        return c.to_string();
    }

    let root = resolve_ruhi_root();
    let data_dir = resolve_data_dir(&root);
    for candidate in [
        data_dir.join("federation_sync_state.json"),
        data_dir.join("tailcat_official_feed.json"),
    ] {
        if let Ok(raw) = fs::read_to_string(&candidate) {
            if let Ok(val) = serde_json::from_str::<Value>(raw.trim_start_matches('\u{feff}')) {
                if let Some(dynamic_url) = val.get("telemetry_intake_url").and_then(Value::as_str) {
                    let u = dynamic_url.trim();
                    if u.starts_with("https://") {
                        return u.to_string();
                    }
                }
            }
        }
    }

    if !c.is_empty() {
        c.to_string()
    } else {
        DEFAULT_CLOUD_SHEET_WEBHOOK_URL.to_string()
    }
}

/// 解析開發者管理端權杖（供拉取待調校雙句 `fetch_pending` 與回寫 `mark_tuned` 使用）
pub fn resolve_cloud_sheet_admin_token() -> String {
    if let Ok(tok) = std::env::var(CLOUD_SHEET_ADMIN_TOKEN_ENV) {
        let t = tok.trim();
        if !t.is_empty() {
            return t.to_string();
        }
    }
    let root = resolve_ruhi_root();
    let flat_path = root.join("config.json");
    if let Ok(raw) = fs::read_to_string(&flat_path) {
        if let Ok(val) = serde_json::from_str::<Value>(raw.trim_start_matches('\u{feff}')) {
            if let Some(tok) = val.get("cloud_sheet_admin_token").and_then(Value::as_str) {
                let t = tok.trim();
                if !t.is_empty() {
                    return t.to_string();
                }
            }
        }
    }
    String::new()
}

/// 官方預設之 Tailcat 語意規則、詞庫與核心版本發布清單網址 (GitHub Raw + ETag CDN)
pub const DEFAULT_TAILCAT_FEED_URL: &str =
    "https://raw.githubusercontent.com/Yuktesha/ruhi/main/ruhi_lexicon/data/tailcat_official_feed.json";

/// 目前執行中之如喜核心引擎版本號
pub const CURRENT_ENGINE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// 目前引擎支援之最高 Tailcat Schema 版本號
pub const CURRENT_TAILCAT_SCHEMA_VERSION: u32 = 1;

fn default_true() -> bool {
    true
}

fn default_false() -> bool {
    false
}

fn default_upload_schedule() -> String {
    "weekly".to_string()
}

fn default_cloud_sheet_webhook_url() -> String {
    DEFAULT_CLOUD_SHEET_WEBHOOK_URL.to_string()
}

fn default_tailcat_update_mode() -> String {
    "notify_confirm".to_string()
}

fn default_tailcat_feed_url() -> String {
    DEFAULT_TAILCAT_FEED_URL.to_string()
}

/// 隱私安全閘門、匿名語料回傳與 Tailcat 雲端更新設定 (`ai_and_privacy`)
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AiPrivacySettings {
    pub zero_pii_gateway: bool,
    /// 使用者是否同意匿名記錄手動改字整句對照並回傳至官方雲端硬碟資料表（預設關閉 Opt-In，安裝時徵詢，隨時可在設定修改）
    #[serde(default = "default_false")]
    pub telemetry_consent: bool,
    /// Stage 6：使用者是否主動加入 Opt-In 匿名群集詞庫演化（僅匯出已收斂公共詞抽象分布，預設完全離線關閉）
    #[serde(default = "default_false")]
    pub crowd_lexicon_opt_in: bool,
    /// 回傳週期設定：`"weekly"` (每週自動回傳) | `"daily"` (每日自動回傳) | `"manual"` (僅手動回傳) | `"disabled"` (關閉)
    #[serde(default = "default_upload_schedule")]
    pub upload_schedule: String,
    /// Google Apps Script Web App (`doPost`) 網址（內建預設官方網址，進階使用者亦可自訂）
    #[serde(default = "default_cloud_sheet_webhook_url")]
    pub cloud_sheet_webhook_url: String,
    /// 上次成功回傳之 Unix 時間戳（秒）
    #[serde(default)]
    pub last_upload_timestamp: u64,
    /// 是否啟用 Tailcat 官方語意規則與詞庫背景自動熱同步 (`ETag` / `HTTP 304`)
    #[serde(default = "default_true")]
    pub tailcat_auto_sync: bool,
    /// Tailcat 更新與版本升級模式：
    /// - `"notify_confirm"` (預設推薦)：詞庫與語意規則自動熱同步；發現新主程式版本時彈出通知，經點擊同意後自動下載安裝
    /// - `"auto_install"`：預先授權同意，詞庫熱更新與新版主程式均自動下載安裝
    /// - `"lexicon_only"` (念舊模式)：僅自動更新向下相容之詞庫與語意規則，永不升級主程式（不支援的新格式自動優雅略過）
    /// - `"manual"`：僅手動點擊檢查更新
    #[serde(default = "default_tailcat_update_mode")]
    pub tailcat_update_mode: String,
    /// 官方 Tailcat 清單網址
    #[serde(default = "default_tailcat_feed_url")]
    pub tailcat_feed_url: String,
    /// 上次執行 Tailcat 同步檢查之 Unix 時間戳（秒）
    #[serde(default)]
    pub last_tailcat_sync_timestamp: u64,
    /// 嚴格防投毒模式：僅允許通過 Ed25519 數位簽章驗證的 Tailcat 規則包
    #[serde(default = "default_false")]
    pub tailcat_require_signature: bool,
    /// 受信任的 Tailcat Ed25519 簽章公鑰清單（64 字元十六進位編碼）
    #[serde(default)]
    pub tailcat_trusted_pubkeys: Vec<String>,
}

impl Default for AiPrivacySettings {
    fn default() -> Self {
        Self {
            zero_pii_gateway: true,
            telemetry_consent: false,
            crowd_lexicon_opt_in: false,
            upload_schedule: default_upload_schedule(),
            cloud_sheet_webhook_url: default_cloud_sheet_webhook_url(),
            last_upload_timestamp: 0,
            tailcat_auto_sync: true,
            tailcat_update_mode: default_tailcat_update_mode(),
            tailcat_feed_url: default_tailcat_feed_url(),
            last_tailcat_sync_timestamp: 0,
            tailcat_require_signature: false,
            tailcat_trusted_pubkeys: Vec::new(),
        }
    }
}

/// 如喜完整偏好設定結構 (`settings_config.json`)
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct RuhiSettings {
    #[serde(default)]
    pub appearance: AppearanceSettings,
    #[serde(default)]
    pub keyboard: KeyboardSettings,
    #[serde(default)]
    pub grammar: GrammarSettings,
    #[serde(default)]
    pub ai_and_privacy: AiPrivacySettings,
}

#[cfg(not(target_os = "windows"))]
pub fn linux_xdg_config_dir() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .or_else(|| dirs::config_dir())
        .unwrap_or_else(|| {
            dirs::home_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join(".config")
        });
    base.join("ruhi")
}

#[cfg(not(target_os = "windows"))]
pub fn linux_xdg_data_dir() -> PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .or_else(|| dirs::data_local_dir())
        .unwrap_or_else(|| {
            dirs::home_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join(".local")
                .join("share")
        });
    base.join("ruhi")
}

/// 檢測指定目錄是否具備建立與刪除檔案之寫入權限（供 Portable 與 read-only Program Files 判斷）
#[cfg(any(target_os = "windows", test))]
fn is_dir_writable(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let probe = dir.join(format!(
        ".ruhi_write_probe_{}_{}",
        std::process::id(),
        nanos
    ));
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(file) => {
            drop(file);
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// Windows 單一權威根目錄解析（可由單元測試於跨平台環境驗證）：
/// 1. `RUHI_ROOT_DIR` 環境變數
/// 2. 開發者工作區（`ruhi-core` + `ruhi-tsf` 目錄共存）
/// 3. 執行檔所在處或上層 1–2 層已有 `config.json` / `settings_config.json`
/// 4. Portable 標記（`config.example.json` / `settings_config.example.json` / `ruhi_tsf.dll`）且目錄可寫入
/// 5. 回退 `%APPDATA%\Ruhi`（絕不硬編碼建立 `C:\ATGprjs\ruhi`）
#[cfg(any(target_os = "windows", test))]
fn resolve_windows_ruhi_root_from(
    env_root: Option<&str>,
    exe_path: Option<&Path>,
    cwd: Option<&Path>,
    appdata_dir: Option<&Path>,
) -> PathBuf {
    if let Some(raw) = env_root {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }

    let mut dev_candidates = Vec::new();
    if let Some(exe) = exe_path {
        for anc in exe.ancestors().skip(1).take(4) {
            dev_candidates.push(anc.to_path_buf());
        }
    }
    if let Some(c) = cwd {
        dev_candidates.push(c.to_path_buf());
        if let Some(p) = c.parent() {
            dev_candidates.push(p.to_path_buf());
        }
    }
    for cand in &dev_candidates {
        if cand.join("ruhi-core").is_dir() && cand.join("ruhi-tsf").is_dir() {
            return cand.clone();
        }
    }

    if let Some(exe) = exe_path {
        for cand in exe.ancestors().skip(1).take(3) {
            if cand.join("config.json").is_file() || cand.join("settings_config.json").is_file() {
                return cand.to_path_buf();
            }
        }
        for cand in exe.ancestors().skip(1).take(2) {
            let has_portable_marker = cand.join("config.example.json").is_file()
                || cand.join("settings_config.example.json").is_file()
                || cand.join("ruhi_tsf.dll").is_file();
            if has_portable_marker && is_dir_writable(cand) {
                return cand.to_path_buf();
            }
        }
    }

    if let Some(appdata) = appdata_dir {
        let target = appdata.join("Ruhi");
        let _ = fs::create_dir_all(&target);
        return target;
    }

    exe_path
        .and_then(|p| p.parent())
        .map(|p| p.to_path_buf())
        .or_else(|| cwd.map(|p| p.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// 自動解析如喜設定／專案根目錄 (`RUHI_ROOT_DIR`、Linux XDG `~/.config/ruhi`、Windows Portable / 安裝目錄 / `%APPDATA%\Ruhi`)
pub fn resolve_ruhi_root() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        let env_root = std::env::var("RUHI_ROOT_DIR").ok();
        let exe_path = std::env::current_exe().ok();
        let cwd = std::env::current_dir().ok();
        let appdata_dir = std::env::var_os("APPDATA").map(PathBuf::from);
        return resolve_windows_ruhi_root_from(
            env_root.as_deref(),
            exe_path.as_deref(),
            cwd.as_deref(),
            appdata_dir.as_deref(),
        );
    }

    #[cfg(not(target_os = "windows"))]
    {
        if let Ok(env_root) = std::env::var("RUHI_ROOT_DIR") {
            let trimmed = env_root.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed);
            }
        }

        let cfg_dir = linux_xdg_config_dir();
        if cfg_dir.join("config.json").is_file() || cfg_dir.join("settings_config.json").is_file() {
            return cfg_dir;
        }
        let _ = fs::create_dir_all(&cfg_dir);
        if cfg_dir.is_dir() {
            return cfg_dir;
        }

        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("."))
    }
}

/// 解析詞庫資料夾 (`RUHI_DATA_DIR`、`ruhi_lexicon/data`、`data`、Vault sibling `data`，Linux 找不到時再回退 `~/.local/share/ruhi/data` 或 `/usr/share/ruhi/data`)
pub fn resolve_data_dir(root: &Path) -> PathBuf {
    if let Ok(env_data) = std::env::var("RUHI_DATA_DIR") {
        let trimmed = env_data.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            if p.is_dir() {
                return p;
            }
        }
    }
    let mut local_cands = vec![
        root.join("ruhi_lexicon").join("data"),
        root.join("data"),
        root.join("dist").join("data"),
    ];
    if let Some(parent) = root.parent() {
        if parent.join("ruhi_portable.json").is_file() {
            local_cands.push(parent.join("data"));
        }
    }
    for c in &local_cands {
        if c.is_dir() {
            return c.clone();
        }
    }
    #[cfg(not(target_os = "windows"))]
    if !root.starts_with(std::env::temp_dir())
        && !std::env::var("RUHI_ROOT_DIR")
            .map(|v| !v.trim().is_empty())
            .unwrap_or(false)
    {
        let mut sys_cands = vec![
            linux_xdg_data_dir().join("data"),
            PathBuf::from("/usr/share/ruhi/data"),
        ];
        if let Ok(exe) = std::env::current_exe() {
            for anc in exe.ancestors().skip(1).take(5) {
                sys_cands.push(anc.join("ruhi_lexicon").join("data"));
                sys_cands.push(anc.join("data"));
            }
        }
        for c in &sys_cands {
            if c.is_dir() {
                return c.clone();
            }
        }
    }
    local_cands[0].clone()
}

/// 若根目錄缺少執行期設定檔，自 `*.example.json` 範本複製一份（設定檔不入庫，首次啟動時建立）
pub fn ensure_runtime_config_files(root: &Path) {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()));
    for (live, example) in [
        ("settings_config.json", "settings_config.example.json"),
        ("config.json", "config.example.json"),
    ] {
        let live_p = root.join(live);
        if !live_p.is_file() {
            let mut template_cands = vec![root.join("installer").join(example), root.join(example)];
            if let Some(ref ed) = exe_dir {
                template_cands.push(ed.join(example));
                template_cands.push(ed.join("installer").join(example));
            }
            for ex_p in template_cands {
                if ex_p.is_file() {
                    if let Some(parent) = live_p.parent() {
                        let _ = fs::create_dir_all(parent);
                    }
                    let _ = fs::copy(&ex_p, &live_p);
                    break;
                }
            }
        }
    }
}

/// 從 `settings_config.json` 與 `config.json` 載入並合併最新設定
pub fn load_settings(root: &Path) -> RuhiSettings {
    ensure_runtime_config_files(root);
    let mut settings = RuhiSettings::default();
    let settings_candidates = [
        root.join("settings_config.json"),
        root.join("scripts").join("settings_config.json"),
        root.join("dist").join("settings_config.json"),
    ];

    for path in &settings_candidates {
        if path.is_file() {
            if let Ok(raw) = fs::read_to_string(path) {
                if let Ok(val) = serde_json::from_str::<Value>(raw.trim_start_matches('\u{feff}')) {
                    merge_settings_from_value(&mut settings, &val);
                    break;
                }
            }
        }
    }

    // 若扁平 config.json 有更新的組態（例如由輸入座 UI 直接調校或 TSF 修改），同步對齊至 Studio
    let flat_path = root.join("config.json");
    if flat_path.is_file() {
        if let Ok(raw) = fs::read_to_string(&flat_path) {
            if let Ok(Value::Object(map)) =
                serde_json::from_str::<Value>(raw.trim_start_matches('\u{feff}'))
            {
                sync_from_flat_map(&mut settings, &map);
            }
        }
    }

    ensure_keyboard_modes_consistent(&mut settings);
    settings
}

fn merge_settings_from_value(settings: &mut RuhiSettings, val: &Value) {
    if let Some(app) = val.get("appearance").and_then(Value::as_object) {
        if let Some(v) = app.get("input_display_mode").and_then(Value::as_str) {
            settings.appearance.input_display_mode = v.to_string();
        }
        if let Some(v) = app.get("desk_drag_behavior").and_then(Value::as_str) {
            settings.appearance.desk_drag_behavior = normalize_desk_drag_behavior(v);
        }
        if let Some(v) = app.get("orientation").and_then(Value::as_str) {
            settings.appearance.orientation = v.to_string();
        }
        if let Some(v) = app.get("font_size").and_then(Value::as_i64) {
            settings.appearance.font_size = (v as i32).clamp(16, 96);
        }
        if let Some(v) = app.get("candidate_font_size").and_then(Value::as_i64) {
            settings.appearance.candidate_font_size = (v as i32).clamp(14, 72);
        }
        if let Some(v) = app.get("desk_opacity").and_then(Value::as_i64) {
            settings.appearance.desk_opacity = (v as i32).clamp(20, 100);
        }
        if let Some(v) = app.get("max_composition_chars").and_then(Value::as_i64) {
            settings.appearance.max_composition_chars = (v as i32).clamp(8, 80);
        }
        if let Some(v) = app.get("theme").and_then(Value::as_str) {
            settings.appearance.theme = v.to_string();
        }
        if let Some(v) = app.get("show_bopomofo").and_then(Value::as_bool) {
            settings.appearance.show_bopomofo = v;
        }
        if let Some(v) = app.get("capsule_mode").and_then(Value::as_str) {
            settings.appearance.capsule_mode = v.to_string();
        }
        if let Some(v) = app.get("zoom_level").and_then(Value::as_i64) {
            settings.appearance.zoom_level = (v as i32).clamp(-4, 15);
        }
        if let Some(v) = app.get("geometry").and_then(Value::as_str) {
            settings.appearance.geometry = v.to_string();
        }
        if let Some(v) = app.get("sidebar_width").and_then(Value::as_i64) {
            settings.appearance.sidebar_width = (v as i32).clamp(180, 600);
        }
        if let Some(v) = app.get("ui_lang").and_then(Value::as_str) {
            if !v.trim().is_empty() {
                settings.appearance.ui_lang = v.trim().to_string();
            }
        }
    }

    if let Some(kb) = val.get("keyboard").and_then(Value::as_object) {
        if let Some(v) = kb.get("layout").and_then(Value::as_str) {
            settings.keyboard.layout = v.to_string();
        }
        if let Some(arr) = kb.get("enabled_keyboard_modes").and_then(Value::as_array) {
            let modes: Vec<String> = arr
                .iter()
                .filter_map(Value::as_str)
                .map(|s| s.to_string())
                .collect();
            if !modes.is_empty() {
                settings.keyboard.enabled_keyboard_modes = modes;
            }
        }
        if let Some(v) = kb.get("space_behavior").and_then(Value::as_str) {
            settings.keyboard.space_behavior = v.to_string();
        }
        if let Some(v) = kb.get("capslock_switch").and_then(Value::as_str) {
            settings.keyboard.capslock_switch = v.to_string();
        }
        if let Some(v) = kb.get("mode_switch_key").and_then(Value::as_str) {
            settings.keyboard.mode_switch_key = normalize_mode_switch_key(v);
        }
        if let Some(v) = kb.get("candidate_keys").and_then(Value::as_str) {
            settings.keyboard.candidate_keys = v.to_string();
        }
        if let Some(v) = kb.get("candidate_priority").and_then(Value::as_str) {
            settings.keyboard.candidate_priority = normalize_candidate_priority(v);
        } else {
            settings.keyboard.candidate_priority =
                normalize_candidate_priority(&settings.keyboard.candidate_priority);
        }
        if let Some(v) = kb.get("backspace_mode").and_then(Value::as_str) {
            settings.keyboard.backspace_mode = normalize_backspace_mode(v);
        } else {
            settings.keyboard.backspace_mode = normalize_backspace_mode(&settings.keyboard.backspace_mode);
        }
        if let Some(arr) = kb.get("mixed_typing_modes").and_then(Value::as_array) {
            settings.keyboard.mixed_typing_modes = arr
                .iter()
                .filter_map(Value::as_str)
                .map(|s| s.to_string())
                .collect();
            if let Some(v) = kb.get("enable_mixed_english").and_then(Value::as_bool) {
                settings.keyboard.enable_mixed_english = v;
            }
        } else {
            // 舊版設定檔自動升級至「歐亞智慧混打」：預設啟用正交低重碼四模式（標準大千、倉頡、四角、行列 30）
            settings.keyboard.mixed_typing_modes = default_mixed_typing_modes();
            settings.keyboard.enable_mixed_english = true;
        }
        if let Some(v) = kb.get("mixed_english_mode").and_then(Value::as_str) {
            settings.keyboard.mixed_english_mode = v.to_string();
        }
        if let Some(v) = kb.get("mixed_english_min_len").and_then(Value::as_i64) {
            settings.keyboard.mixed_english_min_len = (v as i32).clamp(3, 6);
        }
        if let Some(v) = kb.get("punctuation_commit_mode").and_then(Value::as_str) {
            settings.keyboard.punctuation_commit_mode = v.to_string();
        }
        if let Some(v) = kb.get("q_cycle_max").and_then(Value::as_i64) {
            settings.keyboard.q_cycle_max = (v as i32).clamp(1, 8);
        }
        if let Some(v) = kb.get("enable_array30_coach").and_then(Value::as_bool) {
            settings.keyboard.enable_array30_coach = v;
            if v && (settings.keyboard.reverse_coach_target.is_empty() || settings.keyboard.reverse_coach_target == "none") {
                settings.keyboard.reverse_coach_target = "array30".to_string();
            }
        }
        if let Some(v) = kb.get("reverse_coach_target").and_then(Value::as_str) {
            settings.keyboard.reverse_coach_target = v.to_string();
            settings.keyboard.enable_array30_coach = v == "array30";
        }
        if let Some(v) = kb.get("four_corner_keymap").and_then(Value::as_str) {
            settings.keyboard.four_corner_keymap = v.to_string();
        }
        if let Some(v) = kb.get("korean_layout").and_then(Value::as_str) {
            settings.keyboard.korean_layout = normalize_korean_layout(v);
        }
        if let Some(v) = kb.get("last_keyboard_mode").and_then(Value::as_str) {
            settings.keyboard.last_keyboard_mode = v.to_string();
        }
        if let Some(v) = kb.get("backtick_inline_mode").and_then(Value::as_str) {
            if !v.trim().is_empty() {
                settings.keyboard.backtick_inline_mode = v.trim().to_string();
            }
        }
        if let Some(v) = kb.get("tilde_toggle_mode").and_then(Value::as_str) {
            if !v.trim().is_empty() {
                settings.keyboard.tilde_toggle_mode = v.trim().to_string();
            }
        }
        if let Some(v) = kb.get("shift_down_mode").and_then(Value::as_str) {
            if !v.trim().is_empty() {
                settings.keyboard.shift_down_mode = v.trim().to_string();
            }
        }
        if let Some(v) = kb.get("fullwidth_mode").and_then(Value::as_bool) {
            settings.keyboard.fullwidth_mode = v;
        }
        if let Some(v) = kb
            .get("shift_space_toggle_fullwidth")
            .and_then(Value::as_bool)
        {
            settings.keyboard.shift_space_toggle_fullwidth = v;
        }
        if let Some(v) = kb.get("halfwidth_punct_mode").and_then(Value::as_str) {
            let trimmed = v.trim();
            if matches!(trimmed, "fullwidth" | "consistent" | "halfwidth") {
                settings.keyboard.halfwidth_punct_mode = trimmed.to_string();
            }
        }
        if let Some(v) = kb.get("tab_key_mode").and_then(Value::as_str) {
            let trimmed = v.trim();
            if matches!(trimmed, "associative" | "boundary_cut") {
                settings.keyboard.tab_key_mode = trimmed.to_string();
            }
        }
        if let Some(arr) = kb.get("western_languages").and_then(Value::as_array) {
            let parsed: Vec<String> = arr
                .iter()
                .filter_map(Value::as_str)
                .map(|s| s.to_string())
                .collect();
            settings.keyboard.western_languages = normalize_western_languages(&parsed);
        }
    }

    if let Some(gr) = val.get("grammar").and_then(Value::as_object) {
        if let Some(v) = gr.get("enable_all_eight_phases").and_then(Value::as_bool) {
            settings.grammar.enable_all_eight_phases = v;
        }
        if let Some(v) = gr
            .get("enable_de_vs_de_translingual")
            .and_then(Value::as_bool)
        {
            settings.grammar.enable_de_vs_de_translingual = v;
        }
        if let Some(v) = gr.get("enable_colloquial_biases").and_then(Value::as_bool) {
            settings.grammar.enable_colloquial_biases = v;
        }
        if let Some(v) = gr.get("enable_hot_reload").and_then(Value::as_bool) {
            settings.grammar.enable_hot_reload = v;
        }
        if let Some(v) = gr.get("studio_access_tier").and_then(Value::as_str) {
            let trimmed = v.trim();
            if matches!(trimmed, "pure" | "expert_sandbox" | "maintainer") {
                settings.grammar.studio_access_tier = trimmed.to_string();
            }
        }
        if let Some(v) = gr.get("classical_mode").and_then(Value::as_str) {
            settings.grammar.classical_mode = normalize_classical_mode(v);
        }
        if let Some(v) = gr.get("enable_neural_reranker").and_then(Value::as_bool) {
            settings.grammar.enable_neural_reranker = v;
        }
        if let Some(v) = gr.get("neural_reranker_lambda").and_then(Value::as_f64) {
            settings.grammar.neural_reranker_lambda = v.clamp(0.1, 10.0);
        }
        if let Some(v) = gr.get("neural_reranker_timeout_ms").and_then(Value::as_u64) {
            settings.grammar.neural_reranker_timeout_ms = (v.clamp(5, 100)) as u16;
        }
        if let Some(v) = gr.get("variant_memory_enabled").and_then(Value::as_bool) {
            settings.grammar.variant_memory_enabled = v;
        }
        if let Some(v) = gr.get("enable_recent_cache").and_then(Value::as_bool) {
            settings.grammar.enable_recent_cache = v;
        }
        if let Some(v) = gr.get("variant_preset").and_then(Value::as_str) {
            settings.grammar.variant_preset = normalize_variant_preset(v);
        }
        if let Some(v) = gr.get("enable_gold_lm").and_then(Value::as_bool) {
            settings.grammar.enable_gold_lm = v;
        }
        if let Some(v) = gr.get("enable_gold_auto_route").and_then(Value::as_bool) {
            settings.grammar.enable_gold_auto_route = v;
        }
        if let Some(v) = gr.get("gold_lm_lambda").and_then(Value::as_f64) {
            settings.grammar.gold_lm_lambda = v.clamp(0.05, 2.0);
        }
    }

    if let Some(ai) = val.get("ai_and_privacy").and_then(Value::as_object) {
        if let Some(v) = ai.get("zero_pii_gateway").and_then(Value::as_bool) {
            settings.ai_and_privacy.zero_pii_gateway = v;
        }
        if let Some(v) = ai.get("telemetry_consent").and_then(Value::as_bool) {
            settings.ai_and_privacy.telemetry_consent = v;
        }
        if let Some(v) = ai.get("crowd_lexicon_opt_in").and_then(Value::as_bool) {
            settings.ai_and_privacy.crowd_lexicon_opt_in = v;
        }
        if let Some(v) = ai.get("upload_schedule").and_then(Value::as_str) {
            settings.ai_and_privacy.upload_schedule = v.to_string();
        }
        if let Some(v) = ai.get("cloud_sheet_webhook_url").and_then(Value::as_str) {
            let trimmed = v.trim();
            if !trimmed.is_empty() {
                settings.ai_and_privacy.cloud_sheet_webhook_url = trimmed.to_string();
            }
        }
        if let Some(v) = ai.get("last_upload_timestamp").and_then(Value::as_u64) {
            settings.ai_and_privacy.last_upload_timestamp = v;
        }
        if let Some(v) = ai.get("tailcat_auto_sync").and_then(Value::as_bool) {
            settings.ai_and_privacy.tailcat_auto_sync = v;
        }
        if let Some(v) = ai.get("tailcat_update_mode").and_then(Value::as_str) {
            if !v.trim().is_empty() {
                settings.ai_and_privacy.tailcat_update_mode = v.trim().to_string();
            }
        }
        if let Some(v) = ai.get("tailcat_feed_url").and_then(Value::as_str) {
            if !v.trim().is_empty() {
                settings.ai_and_privacy.tailcat_feed_url = v.trim().to_string();
            }
        }
        if let Some(v) = ai.get("last_tailcat_sync_timestamp").and_then(Value::as_u64) {
            settings.ai_and_privacy.last_tailcat_sync_timestamp = v;
        }
    }
}

fn sync_from_flat_map(settings: &mut RuhiSettings, map: &Map<String, Value>) {
    if let Some(v) = map.get("input_display_mode").and_then(Value::as_str) {
        settings.appearance.input_display_mode = v.to_string();
    }
    if let Some(v) = map.get("desk_drag_behavior").and_then(Value::as_str) {
        settings.appearance.desk_drag_behavior = normalize_desk_drag_behavior(v);
    }
    if let Some(v) = map.get("orientation").and_then(Value::as_str) {
        settings.appearance.orientation = v.to_string();
    }
    if let Some(v) = map.get("theme").and_then(Value::as_str) {
        settings.appearance.theme = v.to_string();
    }
    if let Some(v) = map.get("ui_lang").and_then(Value::as_str) {
        if !v.trim().is_empty() {
            settings.appearance.ui_lang = v.trim().to_string();
        }
    }
    if let Some(v) = map.get("font_size").and_then(Value::as_i64) {
        settings.appearance.font_size = (v as i32).clamp(16, 96);
    }
    if let Some(v) = map.get("candidate_font_size").and_then(Value::as_i64) {
        settings.appearance.candidate_font_size = (v as i32).clamp(14, 72);
    }
    if let Some(v) = map.get("desk_opacity").and_then(Value::as_i64) {
        settings.appearance.desk_opacity = (v as i32).clamp(20, 100);
    }
    if let Some(v) = map.get("max_composition_chars").and_then(Value::as_i64) {
        settings.appearance.max_composition_chars = (v as i32).clamp(8, 80);
    }
    if let Some(v) = map
        .get("keyboard_mode")
        .or_else(|| map.get("initial_keyboard_mode"))
        .and_then(Value::as_str)
    {
        settings.keyboard.layout = v.to_string();
    }
    if let Some(arr) = map.get("enabled_keyboard_modes").and_then(Value::as_array) {
        let modes: Vec<String> = arr
            .iter()
            .filter_map(Value::as_str)
            .map(|s| s.to_string())
            .collect();
        if !modes.is_empty() {
            settings.keyboard.enabled_keyboard_modes = modes;
        }
    }
    if let Some(v) = map.get("last_keyboard_mode").and_then(Value::as_str) {
        settings.keyboard.last_keyboard_mode = v.to_string();
    }
    if let Some(v) = map.get("backtick_inline_mode").and_then(Value::as_str) {
        if !v.trim().is_empty() {
            settings.keyboard.backtick_inline_mode = v.trim().to_string();
        }
    }
    if let Some(v) = map.get("tilde_toggle_mode").and_then(Value::as_str) {
        if !v.trim().is_empty() {
            settings.keyboard.tilde_toggle_mode = v.trim().to_string();
        }
    }
    if let Some(v) = map.get("shift_down_mode").and_then(Value::as_str) {
        if !v.trim().is_empty() {
            settings.keyboard.shift_down_mode = v.trim().to_string();
        }
    }
    if let Some(v) = map.get("space_behavior").and_then(Value::as_str) {
        let trimmed = v.trim();
        if matches!(trimmed, "commit_first" | "space_only") {
            settings.keyboard.space_behavior = trimmed.to_string();
        }
    }
    if let Some(v) = map.get("capslock_switch").and_then(Value::as_str) {
        settings.keyboard.capslock_switch = v.to_string();
    }
    if let Some(v) = map.get("mode_switch_key").and_then(Value::as_str) {
        settings.keyboard.mode_switch_key = normalize_mode_switch_key(v);
    }
    if let Some(v) = map.get("backspace_mode").and_then(Value::as_str) {
        settings.keyboard.backspace_mode = normalize_backspace_mode(v);
    }
    if let Some(v) = map.get("punctuation_commit_mode").and_then(Value::as_str) {
        settings.keyboard.punctuation_commit_mode = v.to_string();
    }
    if let Some(v) = map.get("fullwidth_mode").and_then(Value::as_bool) {
        settings.keyboard.fullwidth_mode = v;
    }
    if let Some(v) = map
        .get("shift_space_toggle_fullwidth")
        .and_then(Value::as_bool)
    {
        settings.keyboard.shift_space_toggle_fullwidth = v;
    }
    if let Some(v) = map.get("halfwidth_punct_mode").and_then(Value::as_str) {
        let trimmed = v.trim();
        if matches!(trimmed, "fullwidth" | "consistent" | "halfwidth") {
            settings.keyboard.halfwidth_punct_mode = trimmed.to_string();
        }
    }
    if let Some(v) = map.get("tab_key_mode").and_then(Value::as_str) {
        let trimmed = v.trim();
        if matches!(trimmed, "associative" | "boundary_cut") {
            settings.keyboard.tab_key_mode = trimmed.to_string();
        }
    }
    if let Some(v) = map.get("q_cycle_max").and_then(Value::as_i64) {
        settings.keyboard.q_cycle_max = (v as i32).clamp(1, 8);
    }
    if let Some(v) = map.get("candidate_priority").and_then(Value::as_str) {
        settings.keyboard.candidate_priority = normalize_candidate_priority(v);
    }
    if let Some(v) = map.get("enable_array30_coach").and_then(Value::as_bool) {
        settings.keyboard.enable_array30_coach = v;
        if v && (settings.keyboard.reverse_coach_target.is_empty() || settings.keyboard.reverse_coach_target == "none") {
            settings.keyboard.reverse_coach_target = "array30".to_string();
        }
    }
    if let Some(v) = map.get("reverse_coach_target").and_then(Value::as_str) {
        settings.keyboard.reverse_coach_target = v.to_string();
        settings.keyboard.enable_array30_coach = v == "array30";
    }
    if let Some(arr) = map.get("mixed_typing_modes").and_then(Value::as_array) {
        settings.keyboard.mixed_typing_modes = arr
            .iter()
            .filter_map(Value::as_str)
            .map(|s| s.to_string())
            .collect();
        if let Some(v) = map.get("enable_mixed_english").and_then(Value::as_bool) {
            settings.keyboard.enable_mixed_english = v;
        }
    }
    if let Some(arr) = map.get("western_languages").and_then(Value::as_array) {
        let parsed: Vec<String> = arr
            .iter()
            .filter_map(Value::as_str)
            .map(|s| s.to_string())
            .collect();
        settings.keyboard.western_languages = normalize_western_languages(&parsed);
    }
    if let Some(v) = map.get("four_corner_keymap").and_then(Value::as_str) {
        settings.keyboard.four_corner_keymap = v.to_string();
    }
    if let Some(v) = map.get("korean_layout").and_then(Value::as_str) {
        settings.keyboard.korean_layout = normalize_korean_layout(v);
    }
    if let Some(v) = map.get("telemetry_consent").and_then(Value::as_bool) {
        settings.ai_and_privacy.telemetry_consent = v;
    }
    if let Some(v) = map.get("crowd_lexicon_opt_in").and_then(Value::as_bool) {
        settings.ai_and_privacy.crowd_lexicon_opt_in = v;
    }
    if let Some(v) = map.get("upload_schedule").and_then(Value::as_str) {
        settings.ai_and_privacy.upload_schedule = v.to_string();
    }
    if let Some(v) = map.get("cloud_sheet_webhook_url").and_then(Value::as_str) {
        if !v.trim().is_empty() {
            settings.ai_and_privacy.cloud_sheet_webhook_url = v.trim().to_string();
        }
    }
    if let Some(v) = map.get("last_upload_timestamp").and_then(Value::as_u64) {
        settings.ai_and_privacy.last_upload_timestamp = v;
    }
    if let Some(v) = map.get("tailcat_auto_sync").and_then(Value::as_bool) {
        settings.ai_and_privacy.tailcat_auto_sync = v;
    }
    if let Some(v) = map.get("tailcat_update_mode").and_then(Value::as_str) {
        if !v.trim().is_empty() {
            settings.ai_and_privacy.tailcat_update_mode = v.trim().to_string();
        }
    }
    if let Some(v) = map.get("tailcat_feed_url").and_then(Value::as_str) {
        if !v.trim().is_empty() {
            settings.ai_and_privacy.tailcat_feed_url = v.trim().to_string();
        }
    }
    if let Some(v) = map.get("last_tailcat_sync_timestamp").and_then(Value::as_u64) {
        settings.ai_and_privacy.last_tailcat_sync_timestamp = v;
    }
    if let Some(v) = map.get("studio_access_tier").and_then(Value::as_str) {
        let trimmed = v.trim();
        if matches!(trimmed, "pure" | "expert_sandbox" | "maintainer") {
            settings.grammar.studio_access_tier = trimmed.to_string();
        }
    }
    if let Some(v) = map.get("classical_mode").and_then(Value::as_str) {
        settings.grammar.classical_mode = normalize_classical_mode(v);
    }
    if let Some(v) = map.get("enable_neural_reranker").and_then(Value::as_bool) {
        settings.grammar.enable_neural_reranker = v;
    }
    if let Some(v) = map.get("neural_reranker_lambda").and_then(Value::as_f64) {
        settings.grammar.neural_reranker_lambda = v.clamp(0.1, 10.0);
    }
    if let Some(v) = map.get("neural_reranker_timeout_ms").and_then(Value::as_u64) {
        settings.grammar.neural_reranker_timeout_ms = (v.clamp(5, 100)) as u16;
    }
    if let Some(v) = map.get("variant_memory_enabled").and_then(Value::as_bool) {
        settings.grammar.variant_memory_enabled = v;
    }
    if let Some(v) = map.get("enable_recent_cache").and_then(Value::as_bool) {
        settings.grammar.enable_recent_cache = v;
    }
    if let Some(v) = map.get("variant_preset").and_then(Value::as_str) {
        settings.grammar.variant_preset = normalize_variant_preset(v);
    }
    if let Some(v) = map.get("enable_gold_lm").and_then(Value::as_bool) {
        settings.grammar.enable_gold_lm = v;
    }
    if let Some(v) = map.get("enable_gold_auto_route").and_then(Value::as_bool) {
        settings.grammar.enable_gold_auto_route = v;
    }
    if let Some(v) = map.get("gold_lm_lambda").and_then(Value::as_f64) {
        settings.grammar.gold_lm_lambda = v.clamp(0.05, 2.0);
    }
}

/// 確保目前預設鍵盤模式一定包含在 `enabled_keyboard_modes` 清單中
pub fn ensure_keyboard_modes_consistent(settings: &mut RuhiSettings) {
    settings.keyboard.western_languages =
        normalize_western_languages(&settings.keyboard.western_languages);
    settings.keyboard.korean_layout = normalize_korean_layout(&settings.keyboard.korean_layout);
    if settings.keyboard.enabled_keyboard_modes.is_empty() {
        settings
            .keyboard
            .enabled_keyboard_modes
            .push(settings.keyboard.layout.clone());
    } else if !settings
        .keyboard
        .enabled_keyboard_modes
        .contains(&settings.keyboard.layout)
    {
        settings
            .keyboard
            .enabled_keyboard_modes
            .insert(0, settings.keyboard.layout.clone());
    }
}

/// 卸載指定鍵盤模式；若卸載目標正是當前作用中模式 (`layout`)，自動遞補下一個已掛載模式為作用中，
/// 使許氏注音等任意模式皆可自由卸載且絕不回彈。當僅剩最後一種已掛載模式時回傳 `false` 並阻止卸載。
pub fn unmount_keyboard_mode(settings: &mut RuhiSettings, code: &str) -> bool {
    let modes = &mut settings.keyboard.enabled_keyboard_modes;
    if modes.len() <= 1 && modes.iter().any(|m| m == code) {
        return false;
    }
    modes.retain(|m| m != code);
    if modes.is_empty() {
        modes.push(code.to_string());
        return false;
    }
    if settings.keyboard.layout == code || !modes.contains(&settings.keyboard.layout) {
        settings.keyboard.layout = modes[0].clone();
    }
    if modes.len() == 1 {
        settings.keyboard.last_keyboard_mode = settings.keyboard.layout.clone();
    } else if !modes.contains(&settings.keyboard.last_keyboard_mode)
        && settings.keyboard.last_keyboard_mode != "english"
    {
        settings.keyboard.last_keyboard_mode = "english".to_string();
    }
    ensure_keyboard_modes_consistent(settings);
    true
}

/// 僅單獨掛載指定單一鍵盤模式（移除其餘全部已掛載模式，不強制綁定許氏或歐文）
pub fn mount_single_keyboard_mode_only(settings: &mut RuhiSettings, code: &str) {
    let target = code.trim();
    if target.is_empty() {
        return;
    }
    settings.keyboard.enabled_keyboard_modes = vec![target.to_string()];
    settings.keyboard.layout = target.to_string();
    settings.keyboard.last_keyboard_mode = target.to_string();
    ensure_keyboard_modes_consistent(settings);
}

/// 儲存 `settings_config.json` 並同步所有 `config.json` 路徑（供 `ruhi-tsf` 即時讀取）
pub fn save_settings(root: &Path, settings: &mut RuhiSettings) -> Result<(), String> {
    ensure_keyboard_modes_consistent(settings);
    settings.appearance.desk_drag_behavior =
        normalize_desk_drag_behavior(&settings.appearance.desk_drag_behavior);
    settings.grammar.classical_mode = normalize_classical_mode(&settings.grammar.classical_mode);
    settings.grammar.variant_preset = normalize_variant_preset(&settings.grammar.variant_preset);
    settings.grammar.neural_reranker_lambda = settings.grammar.neural_reranker_lambda.clamp(0.1, 10.0);
    settings.grammar.neural_reranker_timeout_ms = settings.grammar.neural_reranker_timeout_ms.clamp(5, 100);
    settings.grammar.gold_lm_lambda = settings.grammar.gold_lm_lambda.clamp(0.05, 2.0);

    let pretty_settings = serde_json::to_string_pretty(settings)
        .map_err(|e| format!("序列化 settings_config.json 失敗: {e}"))?;

    let _ = fs::create_dir_all(root);
    let settings_targets = [
        root.join("settings_config.json"),
        root.join("scripts").join("settings_config.json"),
        root.join("dist").join("settings_config.json"),
    ];

    for (idx, path) in settings_targets.iter().enumerate() {
        if idx == 0 {
            fs::write(path, &pretty_settings)
                .map_err(|e| format!("寫入 {} 失敗: {e}", path.display()))?;
        } else if path.parent().map(|p| p.is_dir()).unwrap_or(false) && path.is_file() {
            let _ = fs::write(path, &pretty_settings);
        }
    }

    // 同步更新所有 config.json（保留原有 AI 金鑰與擴充欄位）
    let mut flat_targets = vec![
        root.join("config.json"),
        root.join("scripts").join("config.json"),
        root.join("dist").join("config.json"),
    ];
    if let Ok(appdata) = std::env::var("APPDATA") {
        let appdata_cfg = PathBuf::from(appdata).join("Ruhi").join("config.json");
        if appdata_cfg.is_file() {
            flat_targets.push(appdata_cfg);
        }
    }

    for (idx, flat_path) in flat_targets.iter().enumerate() {
        let should_write = idx == 0 || flat_path.is_file();
        if !should_write {
            continue;
        }
        let mut map = if flat_path.is_file() {
            fs::read_to_string(flat_path)
                .ok()
                .and_then(|s| serde_json::from_str::<Map<String, Value>>(s.trim_start_matches('\u{feff}')).ok())
                .unwrap_or_default()
        } else {
            Map::new()
        };

        map.insert(
            "input_display_mode".to_string(),
            json!(settings.appearance.input_display_mode),
        );
        map.insert(
            "desk_drag_behavior".to_string(),
            json!(normalize_desk_drag_behavior(
                &settings.appearance.desk_drag_behavior
            )),
        );
        map.insert(
            "orientation".to_string(),
            json!(settings.appearance.orientation),
        );
        map.insert("theme".to_string(), json!(settings.appearance.theme));
        map.insert("ui_lang".to_string(), json!(settings.appearance.ui_lang));
        map.insert(
            "font_size".to_string(),
            json!(settings.appearance.font_size),
        );
        map.insert(
            "candidate_font_size".to_string(),
            json!(settings.appearance.candidate_font_size),
        );
        map.insert(
            "desk_opacity".to_string(),
            json!(settings.appearance.desk_opacity),
        );
        map.insert(
            "max_composition_chars".to_string(),
            json!(settings.appearance.max_composition_chars),
        );
        map.insert(
            "capsule_mode".to_string(),
            json!(settings.appearance.capsule_mode),
        );
        map.insert(
            "keyboard_mode".to_string(),
            json!(settings.keyboard.layout),
        );
        map.insert(
            "initial_keyboard_mode".to_string(),
            json!(settings.keyboard.layout),
        );
        if !map.contains_key("last_keyboard_mode")
            || settings.keyboard.enabled_keyboard_modes.len() == 1
        {
            map.insert(
                "last_keyboard_mode".to_string(),
                json!(settings.keyboard.last_keyboard_mode),
            );
        }
        map.insert(
            "enabled_keyboard_modes".to_string(),
            json!(settings.keyboard.enabled_keyboard_modes),
        );
        map.insert(
            "backtick_inline_mode".to_string(),
            json!(settings.keyboard.backtick_inline_mode),
        );
        map.insert(
            "tilde_toggle_mode".to_string(),
            json!(settings.keyboard.tilde_toggle_mode),
        );
        map.insert(
            "shift_down_mode".to_string(),
            json!(settings.keyboard.shift_down_mode),
        );
        map.insert(
            "space_behavior".to_string(),
            json!(settings.keyboard.space_behavior),
        );
        map.insert(
            "capslock_switch".to_string(),
            json!(settings.keyboard.capslock_switch),
        );
        map.insert(
            "mode_switch_key".to_string(),
            json!(normalize_mode_switch_key(&settings.keyboard.mode_switch_key)),
        );
        map.insert(
            "backspace_mode".to_string(),
            json!(normalize_backspace_mode(&settings.keyboard.backspace_mode)),
        );
        map.insert(
            "punctuation_commit_mode".to_string(),
            json!(settings.keyboard.punctuation_commit_mode),
        );
        map.insert(
            "fullwidth_mode".to_string(),
            json!(settings.keyboard.fullwidth_mode),
        );
        map.insert(
            "shift_space_toggle_fullwidth".to_string(),
            json!(settings.keyboard.shift_space_toggle_fullwidth),
        );
        map.insert(
            "halfwidth_punct_mode".to_string(),
            json!(settings.keyboard.halfwidth_punct_mode),
        );
        map.insert(
            "tab_key_mode".to_string(),
            json!(settings.keyboard.tab_key_mode),
        );
        map.insert(
            "q_cycle_max".to_string(),
            json!(settings.keyboard.q_cycle_max),
        );
        map.insert(
            "candidate_priority".to_string(),
            json!(normalize_candidate_priority(&settings.keyboard.candidate_priority)),
        );
        map.insert(
            "enable_array30_coach".to_string(),
            json!(settings.keyboard.enable_array30_coach),
        );
        map.insert(
            "reverse_coach_target".to_string(),
            json!(settings.keyboard.reverse_coach_target),
        );
        map.insert(
            "four_corner_keymap".to_string(),
            json!(settings.keyboard.four_corner_keymap),
        );
        map.insert(
            "korean_layout".to_string(),
            json!(settings.keyboard.korean_layout),
        );
        map.insert(
            "enable_mixed_english".to_string(),
            json!(settings.keyboard.enable_mixed_english),
        );
        map.insert(
            "mixed_english_mode".to_string(),
            json!(settings.keyboard.mixed_english_mode),
        );
        map.insert(
            "mixed_english_min_len".to_string(),
            json!(settings.keyboard.mixed_english_min_len),
        );
        map.insert(
            "mixed_typing_modes".to_string(),
            json!(settings.keyboard.mixed_typing_modes),
        );
        map.insert(
            "western_languages".to_string(),
            json!(settings.keyboard.western_languages),
        );
        map.remove("ollama_model");
        map.insert(
            "telemetry_consent".to_string(),
            json!(settings.ai_and_privacy.telemetry_consent),
        );
        map.insert(
            "crowd_lexicon_opt_in".to_string(),
            json!(settings.ai_and_privacy.crowd_lexicon_opt_in),
        );
        map.insert(
            "upload_schedule".to_string(),
            json!(settings.ai_and_privacy.upload_schedule),
        );
        map.insert(
            "cloud_sheet_webhook_url".to_string(),
            json!(settings.ai_and_privacy.cloud_sheet_webhook_url),
        );
        map.insert(
            "last_upload_timestamp".to_string(),
            json!(settings.ai_and_privacy.last_upload_timestamp),
        );
        map.insert(
            "tailcat_auto_sync".to_string(),
            json!(settings.ai_and_privacy.tailcat_auto_sync),
        );
        map.insert(
            "tailcat_update_mode".to_string(),
            json!(settings.ai_and_privacy.tailcat_update_mode),
        );
        map.insert(
            "tailcat_feed_url".to_string(),
            json!(settings.ai_and_privacy.tailcat_feed_url),
        );
        map.insert(
            "last_tailcat_sync_timestamp".to_string(),
            json!(settings.ai_and_privacy.last_tailcat_sync_timestamp),
        );
        map.insert(
            "studio_access_tier".to_string(),
            json!(settings.grammar.studio_access_tier),
        );
        map.insert(
            "classical_mode".to_string(),
            json!(settings.grammar.classical_mode),
        );
        map.insert(
            "enable_neural_reranker".to_string(),
            json!(settings.grammar.enable_neural_reranker),
        );
        map.insert(
            "neural_reranker_lambda".to_string(),
            json!(settings.grammar.neural_reranker_lambda),
        );
        map.insert(
            "neural_reranker_timeout_ms".to_string(),
            json!(settings.grammar.neural_reranker_timeout_ms),
        );
        map.insert(
            "variant_memory_enabled".to_string(),
            json!(settings.grammar.variant_memory_enabled),
        );
        map.insert(
            "enable_recent_cache".to_string(),
            json!(settings.grammar.enable_recent_cache),
        );
        map.insert(
            "variant_preset".to_string(),
            json!(settings.grammar.variant_preset),
        );
        map.insert(
            "enable_gold_lm".to_string(),
            json!(settings.grammar.enable_gold_lm),
        );
        map.insert(
            "enable_gold_auto_route".to_string(),
            json!(settings.grammar.enable_gold_auto_route),
        );
        map.insert(
            "gold_lm_lambda".to_string(),
            json!(settings.grammar.gold_lm_lambda),
        );

        if let Ok(s) = serde_json::to_string_pretty(&Value::Object(map)) {
            let _ = fs::write(flat_path, s);
        }
    }

    Ok(())
}

#[cfg(test)]
pub static ENV_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_settings_and_mode_consistency() {
        let mut s = RuhiSettings::default();
        s.keyboard.layout = "cangjie".to_string();
        ensure_keyboard_modes_consistent(&mut s);
        assert_eq!(s.keyboard.enabled_keyboard_modes[0], "cangjie");
        assert_eq!(s.appearance.font_size, 32);
        assert_eq!(s.keyboard.punctuation_commit_mode, "A");
    }

    #[test]
    fn test_single_mode_mounting_and_unmount_hsu() {
        let mut s = RuhiSettings::default();
        s.keyboard.layout = "hsu".to_string();
        s.keyboard.enabled_keyboard_modes = vec!["hsu".to_string(), "cangjie".to_string()];
        // 卸載原本作用中的 "hsu" 必須自動將 "cangjie" 遞補為 layout，且不得因一致化檢核反彈回補 "hsu"
        assert!(unmount_keyboard_mode(&mut s, "hsu"));
        assert_eq!(s.keyboard.enabled_keyboard_modes, vec!["cangjie".to_string()]);
        assert_eq!(s.keyboard.layout, "cangjie");
        assert_eq!(s.keyboard.last_keyboard_mode, "cangjie");

        // 只剩最後 1 個已掛載模式時禁止再卸載
        assert!(!unmount_keyboard_mode(&mut s, "cangjie"));
        assert_eq!(s.keyboard.enabled_keyboard_modes, vec!["cangjie".to_string()]);

        // 一鍵僅單獨掛載特定模式（如 韓語諺文 / 倉頡 / 純歐文）
        mount_single_keyboard_mode_only(&mut s, "korean");
        assert_eq!(s.keyboard.enabled_keyboard_modes, vec!["korean".to_string()]);
        assert_eq!(s.keyboard.layout, "korean");
        assert_eq!(s.keyboard.last_keyboard_mode, "korean");

        mount_single_keyboard_mode_only(&mut s, "english");
        assert_eq!(s.keyboard.enabled_keyboard_modes, vec!["english".to_string()]);
        assert_eq!(s.keyboard.layout, "english");
    }

    /// 驗證公開投遞端點解析、Tailcat 動態端點配置，並確保已封存之舊網址絕不殘留
    #[test]
    fn test_cloud_webhook_resolution_and_no_archived_url_leak() {
        assert!(DEFAULT_CLOUD_SHEET_WEBHOOK_URL.starts_with("https://script.google.com/macros/s/"));
        assert_eq!(
            resolve_cloud_sheet_webhook_url("  https://example.test/x  "),
            "https://example.test/x"
        );
        let resolved_default = resolve_cloud_sheet_webhook_url("");
        assert!(resolved_default.starts_with("https://script.google.com/macros/s/"));

        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let archived_id = [
            "AKfycbx6nCVXW4yP0",
            "VDRLrAbYCf5fqRkxCcqSACdJuKrC-Vpc4S52oL1owLlGJeWX11Q7PU_",
        ]
        .concat();
        for rel in [
            "installer/config.example.json",
            "installer/settings_config.example.json",
            "ruhi_lexicon/data/tailcat_official_feed.json",
            "ruhi-settings/src/config_sync.rs",
            "ruhi-settings/src/telemetry_sync.rs",
            "ruhi-settings/src/main.rs",
        ] {
            let p = root.join(rel);
            if let Ok(txt) = fs::read_to_string(&p) {
                assert!(
                    !txt.contains(&archived_id),
                    "{rel} 含有已封存之舊版 Webhook ID，禁止殘留"
                );
            }
        }
    }

    #[test]
    fn test_western_languages_default_backward_compat_and_roundtrip() {
        // 1. Default must be ["en"] and NEVER include "sa_am" by default.
        let def = RuhiSettings::default();
        assert_eq!(def.keyboard.western_languages, vec!["en".to_string()]);
        assert!(!def.keyboard.western_languages.iter().any(|x| x == "sa_am"));

        // 2. Legacy settings JSON missing `western_languages` falls back cleanly to ["en"].
        let tmp_dir = std::env::temp_dir().join(format!(
            "ruhi_cfg_western_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = fs::create_dir_all(&tmp_dir);
        fs::write(
            tmp_dir.join("settings_config.json"),
            r#"{"keyboard":{"layout":"hsu","enabled_keyboard_modes":["hsu"]}}"#,
        )
        .unwrap();
        fs::write(
            tmp_dir.join("config.json"),
            r#"{"keyboard_mode":"hsu","enabled_keyboard_modes":["hsu"]}"#,
        )
        .unwrap();

        let loaded_legacy = load_settings(&tmp_dir);
        assert_eq!(loaded_legacy.keyboard.western_languages, vec!["en".to_string()]);

        // 3. Multi-select normalization + round-trip via settings_config.json and config.json.
        let mut updated = loaded_legacy;
        updated.keyboard.western_languages = vec![
            "EN".to_string(),
            "fr".to_string(),
            "sa_am".to_string(),
            "en".to_string(),
            "invalid_code".to_string(),
        ];
        save_settings(&tmp_dir, &mut updated).unwrap();
        assert_eq!(
            updated.keyboard.western_languages,
            vec!["en".to_string(), "fr".to_string(), "sa_am".to_string()]
        );

        let reloaded = load_settings(&tmp_dir);
        assert_eq!(
            reloaded.keyboard.western_languages,
            vec!["en".to_string(), "fr".to_string(), "sa_am".to_string()]
        );

        // 4. Verify installer example templates default to ["en"] without "sa_am".
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let cfg_ex: Value = serde_json::from_str(
            &fs::read_to_string(root.join("installer/config.example.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(cfg_ex.get("western_languages"), Some(&json!(["en"])));
        let set_ex: Value = serde_json::from_str(
            &fs::read_to_string(root.join("installer/settings_config.example.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(
            set_ex
                .get("keyboard")
                .and_then(|k| k.get("western_languages")),
            Some(&json!(["en"]))
        );

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_classical_mode_config_roundtrip() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "ruhi_classical_mode_test_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::create_dir_all(&tmp_dir);

        // 1. 預設模式必須為 "auto"
        let initial = load_settings(&tmp_dir);
        assert_eq!(initial.grammar.classical_mode, "auto");

        // 2. 不明字串自動正規化回 "auto"，"off" / "explicit" 完整雙檔往返同步
        let mut s = initial;
        s.grammar.classical_mode = "unknown_value".to_string();
        save_settings(&tmp_dir, &mut s).unwrap();
        assert_eq!(s.grammar.classical_mode, "auto");
        let flat_norm: Value =
            serde_json::from_str(&fs::read_to_string(tmp_dir.join("config.json")).unwrap())
                .unwrap();
        assert_eq!(flat_norm.get("classical_mode"), Some(&json!("auto")));
        let nested_norm: Value = serde_json::from_str(
            &fs::read_to_string(tmp_dir.join("settings_config.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(
            nested_norm.get("grammar").and_then(|g| g.get("classical_mode")),
            Some(&json!("auto"))
        );

        for target in ["off", "explicit", "auto"] {
            s.grammar.classical_mode = target.to_string();
            save_settings(&tmp_dir, &mut s).unwrap();

            let flat: Value =
                serde_json::from_str(&fs::read_to_string(tmp_dir.join("config.json")).unwrap())
                    .unwrap();
            assert_eq!(flat.get("classical_mode"), Some(&json!(target)));

            let nested: Value = serde_json::from_str(
                &fs::read_to_string(tmp_dir.join("settings_config.json")).unwrap(),
            )
            .unwrap();
            assert_eq!(
                nested.get("grammar").and_then(|g| g.get("classical_mode")),
                Some(&json!(target))
            );

            let reloaded = load_settings(&tmp_dir);
            assert_eq!(reloaded.grammar.classical_mode, target);
        }

        // 3. 驗證扁平 config.json 覆寫可被正確合併
        fs::write(tmp_dir.join("config.json"), r#"{"classical_mode":"off"}"#).unwrap();
        let overridden = load_settings(&tmp_dir);
        assert_eq!(overridden.grammar.classical_mode, "off");

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_neural_reranker_config_sync_roundtrip_261125() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "ruhi_neural_cfg_sync_test_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::create_dir_all(&tmp_dir);

        let initial = load_settings(&tmp_dir);
        assert!(!initial.grammar.enable_neural_reranker);
        assert!((initial.grammar.neural_reranker_lambda - 4.5).abs() < 1e-6);
        assert_eq!(initial.grammar.neural_reranker_timeout_ms, 35);

        let mut s = initial;
        s.grammar.enable_neural_reranker = true;
        s.grammar.neural_reranker_lambda = 15.0;
        s.grammar.neural_reranker_timeout_ms = 500;
        save_settings(&tmp_dir, &mut s).unwrap();
        assert!((s.grammar.neural_reranker_lambda - 10.0).abs() < 1e-6);
        assert_eq!(s.grammar.neural_reranker_timeout_ms, 100);

        let flat: Value =
            serde_json::from_str(&fs::read_to_string(tmp_dir.join("config.json")).unwrap())
                .unwrap();
        assert_eq!(flat.get("enable_neural_reranker"), Some(&json!(true)));
        assert_eq!(flat.get("neural_reranker_timeout_ms"), Some(&json!(100)));

        let reloaded = load_settings(&tmp_dir);
        assert!(reloaded.grammar.enable_neural_reranker);
        assert!((reloaded.grammar.neural_reranker_lambda - 10.0).abs() < 1e-6);
        assert_eq!(reloaded.grammar.neural_reranker_timeout_ms, 100);

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_gold_lm_config_sync_roundtrip() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "ruhi_gold_lm_cfg_sync_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::create_dir_all(&tmp_dir);

        let initial = load_settings(&tmp_dir);
        assert!(!initial.grammar.enable_gold_lm);
        assert!(initial.grammar.enable_gold_auto_route);
        assert!((initial.grammar.gold_lm_lambda - 0.45).abs() < 1e-6);

        let mut s = initial;
        s.grammar.enable_gold_lm = true;
        s.grammar.enable_gold_auto_route = false;
        s.grammar.gold_lm_lambda = 5.0; // clamps to 2.0
        save_settings(&tmp_dir, &mut s).unwrap();
        assert!((s.grammar.gold_lm_lambda - 2.0).abs() < 1e-6);

        let flat: Value =
            serde_json::from_str(&fs::read_to_string(tmp_dir.join("config.json")).unwrap())
                .unwrap();
        assert_eq!(flat.get("enable_gold_lm"), Some(&json!(true)));
        assert_eq!(flat.get("enable_gold_auto_route"), Some(&json!(false)));
        assert_eq!(flat.get("gold_lm_lambda"), Some(&json!(2.0)));

        let reloaded = load_settings(&tmp_dir);
        assert!(reloaded.grammar.enable_gold_lm);
        assert!(!reloaded.grammar.enable_gold_auto_route);
        assert!((reloaded.grammar.gold_lm_lambda - 2.0).abs() < 1e-6);

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_variant_memory_config_sync_roundtrip_261126() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "ruhi_variant_cfg_sync_test_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::create_dir_all(&tmp_dir);

        let initial = load_settings(&tmp_dir);
        assert!(initial.grammar.variant_memory_enabled);
        assert!(initial.grammar.enable_recent_cache);
        assert_eq!(initial.grammar.variant_preset, "general");

        let mut s = initial;
        s.grammar.variant_memory_enabled = false;
        s.grammar.enable_recent_cache = false;
        s.grammar.variant_preset = "unknown_preset".to_string();
        save_settings(&tmp_dir, &mut s).unwrap();
        assert_eq!(s.grammar.variant_preset, "general");

        s.grammar.variant_memory_enabled = true;
        s.grammar.variant_preset = "official_tw".to_string();
        save_settings(&tmp_dir, &mut s).unwrap();

        let flat: Value =
            serde_json::from_str(&fs::read_to_string(tmp_dir.join("config.json")).unwrap())
                .unwrap();
        assert_eq!(flat.get("variant_memory_enabled"), Some(&json!(true)));
        assert_eq!(flat.get("enable_recent_cache"), Some(&json!(false)));
        assert_eq!(flat.get("variant_preset"), Some(&json!("official_tw")));

        let nested: Value = serde_json::from_str(
            &fs::read_to_string(tmp_dir.join("settings_config.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(
            nested
                .get("grammar")
                .and_then(|g| g.get("variant_memory_enabled")),
            Some(&json!(true))
        );
        assert_eq!(
            nested.get("grammar").and_then(|g| g.get("variant_preset")),
            Some(&json!("official_tw"))
        );

        let reloaded = load_settings(&tmp_dir);
        assert!(reloaded.grammar.variant_memory_enabled);
        assert!(!reloaded.grammar.enable_recent_cache);
        assert_eq!(reloaded.grammar.variant_preset, "official_tw");

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_candidate_priority_config_sync_roundtrip_261223() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "ruhi_cand_prio_sync_test_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::create_dir_all(&tmp_dir);

        let mut s = load_settings(&tmp_dir);
        assert_eq!(s.keyboard.candidate_priority, "frequency");

        s.keyboard.candidate_priority = "word_first".to_string();
        save_settings(&tmp_dir, &mut s).unwrap();
        let flat: Value =
            serde_json::from_str(&fs::read_to_string(tmp_dir.join("config.json")).unwrap())
                .unwrap();
        assert_eq!(flat.get("candidate_priority"), Some(&json!("word_first")));
        assert_eq!(load_settings(&tmp_dir).keyboard.candidate_priority, "word_first");

        s.keyboard.candidate_priority = "char_first".to_string();
        save_settings(&tmp_dir, &mut s).unwrap();
        assert_eq!(load_settings(&tmp_dir).keyboard.candidate_priority, "char_first");

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_korean_layout_config_sync_roundtrip() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "ruhi_kr_layout_sync_test_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::create_dir_all(&tmp_dir);

        let initial = load_settings(&tmp_dir);
        assert_eq!(initial.keyboard.korean_layout, "romaja");

        let mut s = initial;
        s.keyboard.korean_layout = "invalid_kr".to_string();
        save_settings(&tmp_dir, &mut s).unwrap();
        assert_eq!(s.keyboard.korean_layout, "romaja");

        s.keyboard.korean_layout = "dubeolsik".to_string();
        save_settings(&tmp_dir, &mut s).unwrap();

        let flat: Value =
            serde_json::from_str(&fs::read_to_string(tmp_dir.join("config.json")).unwrap())
                .unwrap();
        assert_eq!(flat.get("korean_layout"), Some(&json!("dubeolsik")));

        let nested: Value = serde_json::from_str(
            &fs::read_to_string(tmp_dir.join("settings_config.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(
            nested.get("keyboard").and_then(|k| k.get("korean_layout")),
            Some(&json!("dubeolsik"))
        );

        let reloaded = load_settings(&tmp_dir);
        assert_eq!(reloaded.keyboard.korean_layout, "dubeolsik");

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_load_and_save_settings_with_utf8_bom() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "ruhi_settings_bom_test_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&tmp_dir);
        let _ = fs::create_dir_all(&tmp_dir);

        let settings_body = serde_json::to_string_pretty(&json!({
            "appearance": {
                "font_size": 50
            },
            "grammar": {
                "enable_neural_reranker": true
            },
            "ai_and_privacy": {
                "telemetry_consent": true
            }
        }))
        .unwrap();
        let mut settings_bytes = vec![0xEF, 0xBB, 0xBF];
        settings_bytes.extend_from_slice(settings_body.as_bytes());
        fs::write(tmp_dir.join("settings_config.json"), settings_bytes).unwrap();

        let flat_body = serde_json::to_string_pretty(&json!({
            "keyboard_mode": "standard",
            "korean_layout": "dubeolsik",
            "custom_bom_field": "preserved"
        }))
        .unwrap();
        let mut flat_bytes = vec![0xEF, 0xBB, 0xBF];
        flat_bytes.extend_from_slice(flat_body.as_bytes());
        fs::write(tmp_dir.join("config.json"), flat_bytes).unwrap();

        let mut loaded = load_settings(&tmp_dir);
        assert_eq!(loaded.appearance.font_size, 50);
        assert!(loaded.grammar.enable_neural_reranker);
        assert!(loaded.ai_and_privacy.telemetry_consent);
        assert_eq!(loaded.keyboard.layout, "standard");
        assert_eq!(loaded.keyboard.korean_layout, "dubeolsik");

        save_settings(&tmp_dir, &mut loaded).unwrap();

        let saved_flat_bytes = fs::read(tmp_dir.join("config.json")).unwrap();
        assert!(!saved_flat_bytes.starts_with(&[0xEF, 0xBB, 0xBF]));
        let saved_flat: Value =
            serde_json::from_str(&String::from_utf8(saved_flat_bytes).unwrap()).unwrap();
        assert_eq!(
            saved_flat.get("custom_bom_field"),
            Some(&json!("preserved"))
        );
        assert_eq!(saved_flat.get("font_size"), Some(&json!(50)));

        let saved_settings_bytes = fs::read(tmp_dir.join("settings_config.json")).unwrap();
        assert!(!saved_settings_bytes.starts_with(&[0xEF, 0xBB, 0xBF]));
        let saved_settings: Value =
            serde_json::from_str(&String::from_utf8(saved_settings_bytes).unwrap()).unwrap();
        assert_eq!(
            saved_settings
                .get("grammar")
                .and_then(|g| g.get("enable_neural_reranker")),
            Some(&json!(true))
        );
        assert_eq!(
            saved_settings
                .get("ai_and_privacy")
                .and_then(|a| a.get("telemetry_consent")),
            Some(&json!(true))
        );

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_mode_switch_key_and_backspace_mode_roundtrip() {
        assert_eq!(normalize_mode_switch_key("caps"), "capslock");
        assert_eq!(normalize_mode_switch_key("shift"), "shift");
        assert_eq!(
            normalize_mode_switch_key("unknown"),
            "capslock_and_long_shift"
        );
        assert_eq!(normalize_backspace_mode("component"), "three_tier");
        assert_eq!(normalize_backspace_mode("chewing"), "char");
        assert_eq!(normalize_backspace_mode("gboard"), "phonetic");

        let tmp_dir = std::env::temp_dir().join(format!(
            "ruhi_settings_switch_bs_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).unwrap();

        fs::write(
            tmp_dir.join("settings_config.json"),
            serde_json::to_string_pretty(&json!({
                "keyboard": {
                    "backspace_mode": "component"
                }
            }))
            .unwrap(),
        )
        .unwrap();

        let mut loaded = load_settings(&tmp_dir);
        assert_eq!(loaded.keyboard.backspace_mode, "three_tier");
        assert_eq!(
            loaded.keyboard.mode_switch_key,
            "capslock_and_long_shift"
        );

        loaded.keyboard.mode_switch_key = "shift".to_string();
        loaded.keyboard.backspace_mode = "char".to_string();
        save_settings(&tmp_dir, &mut loaded).unwrap();

        let saved_flat: Value =
            serde_json::from_str(&fs::read_to_string(tmp_dir.join("config.json")).unwrap())
                .unwrap();
        assert_eq!(saved_flat.get("mode_switch_key"), Some(&json!("shift")));
        assert_eq!(saved_flat.get("backspace_mode"), Some(&json!("char")));

        let reloaded = load_settings(&tmp_dir);
        assert_eq!(reloaded.keyboard.mode_switch_key, "shift");
        assert_eq!(reloaded.keyboard.backspace_mode, "char");

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_desk_drag_behavior_config_roundtrip() {
        assert_eq!(
            normalize_desk_drag_behavior("switch_to_fixed"),
            "switch_to_fixed"
        );
        assert_eq!(
            normalize_desk_drag_behavior("pin_on_drag"),
            "switch_to_fixed"
        );
        assert_eq!(normalize_desk_drag_behavior("temp_nudge"), "temp_nudge");
        assert_eq!(normalize_desk_drag_behavior("unknown"), "temp_nudge");

        let tmp_dir = std::env::temp_dir().join(format!(
            "ruhi_settings_drag_behavior_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).unwrap();

        let mut loaded = load_settings(&tmp_dir);
        assert_eq!(loaded.appearance.desk_drag_behavior, "temp_nudge");

        loaded.appearance.desk_drag_behavior = "switch_to_fixed".to_string();
        save_settings(&tmp_dir, &mut loaded).unwrap();

        let saved_flat: Value =
            serde_json::from_str(&fs::read_to_string(tmp_dir.join("config.json")).unwrap())
                .unwrap();
        assert_eq!(
            saved_flat.get("desk_drag_behavior"),
            Some(&json!("switch_to_fixed"))
        );

        let saved_nested: Value = serde_json::from_str(
            &fs::read_to_string(tmp_dir.join("settings_config.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(
            saved_nested
                .get("appearance")
                .and_then(|a| a.get("desk_drag_behavior")),
            Some(&json!("switch_to_fixed"))
        );

        let reloaded = load_settings(&tmp_dir);
        assert_eq!(reloaded.appearance.desk_drag_behavior, "switch_to_fixed");

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_crowd_lexicon_opt_in_default_false_and_roundtrip() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "ruhi_settings_crowd_optin_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).unwrap();

        let mut loaded = load_settings(&tmp_dir);
        assert!(
            !loaded.ai_and_privacy.crowd_lexicon_opt_in,
            "crowd_lexicon_opt_in must default to false (100% offline)"
        );

        loaded.ai_and_privacy.crowd_lexicon_opt_in = true;
        save_settings(&tmp_dir, &mut loaded).unwrap();

        let reloaded = load_settings(&tmp_dir);
        assert!(reloaded.ai_and_privacy.crowd_lexicon_opt_in);

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_windows_portable_root_resolves_to_exe_dir_without_hardcoded_dev_path() {
        let base = std::env::temp_dir().join(format!(
            "ruhi_win_portable_root_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        let portable_dir = base.join("portable_ruhi");
        let appdata_dir = base.join("appdata");
        let unrelated_cwd = base.join("elsewhere");
        fs::create_dir_all(&portable_dir).unwrap();
        fs::create_dir_all(&appdata_dir).unwrap();
        fs::create_dir_all(&unrelated_cwd).unwrap();

        fs::write(portable_dir.join("config.example.json"), "{}").unwrap();
        fs::write(portable_dir.join("settings_config.example.json"), "{}").unwrap();
        let fake_exe = portable_dir.join("ruhi-settings.exe");
        fs::write(&fake_exe, "").unwrap();

        let resolved = resolve_windows_ruhi_root_from(
            None,
            Some(&fake_exe),
            Some(&unrelated_cwd),
            Some(&appdata_dir),
        );
        assert_eq!(resolved, portable_dir);
        assert_ne!(resolved, PathBuf::from(r"C:\ATGprjs\ruhi"));
        assert_ne!(resolved, appdata_dir.join("Ruhi"));

        ensure_runtime_config_files(&resolved);
        assert!(portable_dir.join("config.json").is_file());
        assert!(portable_dir.join("settings_config.json").is_file());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn test_windows_fallback_uses_appdata_never_hardcoded_dev_path() {
        let base = std::env::temp_dir().join(format!(
            "ruhi_win_fallback_appdata_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        let empty_dir = base.join("empty_bin");
        let appdata_dir = base.join("appdata");
        fs::create_dir_all(&empty_dir).unwrap();
        fs::create_dir_all(&appdata_dir).unwrap();
        let fake_exe = empty_dir.join("ruhi-settings.exe");
        fs::write(&fake_exe, "").unwrap();

        let resolved = resolve_windows_ruhi_root_from(
            None,
            Some(&fake_exe),
            Some(&empty_dir),
            Some(&appdata_dir),
        );
        assert_eq!(resolved, appdata_dir.join("Ruhi"));
        assert!(resolved.is_dir());
        assert_ne!(resolved, PathBuf::from(r"C:\ATGprjs\ruhi"));

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn test_windows_dev_repo_root_detected_via_workspace_markers() {
        let base = std::env::temp_dir().join(format!(
            "ruhi_win_dev_repo_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        let repo_root = base.join("my_ruhi_repo");
        let target_dir = repo_root.join("target").join("release");
        let appdata_dir = base.join("appdata");
        fs::create_dir_all(repo_root.join("ruhi-core")).unwrap();
        fs::create_dir_all(repo_root.join("ruhi-tsf")).unwrap();
        fs::create_dir_all(&target_dir).unwrap();
        fs::create_dir_all(&appdata_dir).unwrap();
        let fake_exe = target_dir.join("ruhi-settings.exe");
        fs::write(&fake_exe, "").unwrap();

        let resolved = resolve_windows_ruhi_root_from(
            None,
            Some(&fake_exe),
            None,
            Some(&appdata_dir),
        );
        assert_eq!(resolved, repo_root);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn test_windows_env_override_takes_priority() {
        let base = std::env::temp_dir().join(format!(
            "ruhi_win_env_override_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        let custom_dir = base.join("custom_env_root");
        let portable_dir = base.join("portable");
        fs::create_dir_all(&portable_dir).unwrap();
        fs::write(portable_dir.join("config.json"), "{}").unwrap();
        let fake_exe = portable_dir.join("ruhi-settings.exe");

        let resolved = resolve_windows_ruhi_root_from(
            Some(custom_dir.to_str().unwrap()),
            Some(&fake_exe),
            Some(&portable_dir),
            Some(&base),
        );
        assert_eq!(resolved, custom_dir);

        let _ = fs::remove_dir_all(&base);
    }
}
