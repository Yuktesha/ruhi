#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! # `ruhi-settings` — RuhI（如喜）輸入法原生 Rust 現代化偏好設定與語意調校中心
//!
//! 基於 `atg_lib` (`C:\ATGprjs\_lib_rs`) 全域架構，一站式整合：
//! 1. **現代化雙欄偏好設定中心**（完整取代 `settings_window.py`）：
//!    - 左側可自由拖曳寬度、動態計算最長字串永不截字之樹狀分類導覽列 (`calc_treeview_width`)。
//!    - 右側遵循 `rud()` 空間接管與雙層條列說明 (`two_tier_radio`, `two_tier_checkbox`) 之響應式面板。
//!    - 點擊「跟隨系統／極致深色／宣紙淺色」零延遲即時換膚，支援 Windows 11 DWM 沉浸式暗黑標題列与 `Ctrl + +/-/0/滾輪` 無段縮放。
//! 2. **原生 Rust 語意調校工作室與 Web/CLI 多模態引擎**（完整取代 `semantic_tuner.py`、`ai_semantic_consultant.py`、`semantic_federation.py`）：
//!    - 內建原生 `egui`「🛠️ 語意調校工作室」分頁，支援錯句對齊、二階轉移提煉、修訂記錄昇華、領域文獻萃取与黃金基準驗證。
//!    - 相容 `--web`（啟動 `127.0.0.1:8765` 伺服 `scripts/web/index.html`）、`--cli`、`--verify`、`--auto-align`、`--tailcat` 與 `--test` 自動化測試參數。

use atg_lib::prelude::*;
use ruhi::engine::{find_mode_descriptor, mode_picker_options, ALL_MODES};
use ruhi::router::crowd_evolution::{
    audit_privacy_counts, build_anonymous_export_batch, entry_to_crowd_contribution,
    list_official_managed_words, reconcile_official_managed_takeover, revert_to_local_custom,
};
use ruhi::router::user_sem_profile::{
    EntityCategory, EntityGender, ProfileState, SocialRelation, UserSemEntry, UserSemProfileFile,
    PROFILE_FLAG_USER_OVERRIDE,
};
use ruhi_settings::wiki_lookup::fetch_zh_wiki_person_hint;
use ruhi_settings::config_sync::{
    ensure_keyboard_modes_consistent, load_settings, mount_single_keyboard_mode_only,
    resolve_data_dir, resolve_effective_ui_lang, resolve_ruhi_root, save_settings,
    unmount_keyboard_mode, RuhiSettings,
};
use ruhi_settings::personal_memory_distiller::{
    scan_personal_memory, DistillConfig, DistillReport,
};
use ruhi_settings::telemetry_sync::{
    is_valid_ed25519_pubkey_hex, normalize_ed25519_pubkey_hex, HeuristicPiiFilter,
    TailcatSnapshotInfo, TelemetrySyncClient,
};
use ruhi_settings::user_dict_manager::{
    calculate_safe_weight, deduplicate_entries, format_user_dict, import_tsv_merge,
    load_user_dict, parse_abbrev_input, resolve_user_dict_path, save_user_dict_atomic,
    UserDictDocument, UserDictEntry,
};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::Command;

/// 左側分類導覽頁籤列舉（支援「🎨 外觀與候選座」與「⌨ 鍵盤配置與歐亞全譜系」雙樹狀母節點及獨立子分枝頁面）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StudioCategory {
    Appearance,
    AppearanceLang,
    AppearanceInputMode,
    AppearanceCandidateDesk,
    AppearanceThemeCapsule,
    KeyboardLayout,
    KeyboardCjkPhonetic,
    KeyboardCjkShape,
    KeyboardJkEurasian,
    KeyboardHotkeysPunct,
    MixedEnglish,
    Grammar,
    UserDict,
    AiAndPrivacy,
    About,
}

impl StudioCategory {
    pub const ALL: &'static [StudioCategory] = &[
        StudioCategory::Appearance,
        StudioCategory::AppearanceLang,
        StudioCategory::AppearanceInputMode,
        StudioCategory::AppearanceCandidateDesk,
        StudioCategory::AppearanceThemeCapsule,
        StudioCategory::KeyboardLayout,
        StudioCategory::KeyboardCjkPhonetic,
        StudioCategory::KeyboardCjkShape,
        StudioCategory::KeyboardJkEurasian,
        StudioCategory::KeyboardHotkeysPunct,
        StudioCategory::MixedEnglish,
        StudioCategory::Grammar,
        StudioCategory::UserDict,
        StudioCategory::AiAndPrivacy,
        StudioCategory::About,
    ];

    pub const ROOT_CATEGORIES: &'static [StudioCategory] = &[
        StudioCategory::Appearance,
        StudioCategory::KeyboardLayout,
        StudioCategory::MixedEnglish,
        StudioCategory::Grammar,
        StudioCategory::UserDict,
        StudioCategory::AiAndPrivacy,
        StudioCategory::About,
    ];

    pub const BASIC_ROOT_CATEGORIES: &'static [StudioCategory] = &[
        StudioCategory::Appearance,
        StudioCategory::KeyboardLayout,
        StudioCategory::UserDict,
        StudioCategory::About,
    ];

    pub const KEYBOARD_BASIC_BRANCHES: &'static [StudioCategory] = &[
        StudioCategory::KeyboardCjkPhonetic,
        StudioCategory::KeyboardHotkeysPunct,
    ];

    pub const ADVANCED_CATEGORIES: &'static [StudioCategory] = &[
        StudioCategory::KeyboardCjkShape,
        StudioCategory::KeyboardJkEurasian,
        StudioCategory::MixedEnglish,
        StudioCategory::Grammar,
        StudioCategory::AiAndPrivacy,
    ];

    pub const APPEARANCE_BRANCHES: &'static [StudioCategory] = &[
        StudioCategory::AppearanceLang,
        StudioCategory::AppearanceInputMode,
        StudioCategory::AppearanceCandidateDesk,
        StudioCategory::AppearanceThemeCapsule,
    ];

    pub const KEYBOARD_BRANCHES: &'static [StudioCategory] = &[
        StudioCategory::KeyboardCjkPhonetic,
        StudioCategory::KeyboardCjkShape,
        StudioCategory::KeyboardJkEurasian,
        StudioCategory::KeyboardHotkeysPunct,
    ];

    pub fn is_appearance_group(&self) -> bool {
        matches!(
            self,
            StudioCategory::Appearance
                | StudioCategory::AppearanceLang
                | StudioCategory::AppearanceInputMode
                | StudioCategory::AppearanceCandidateDesk
                | StudioCategory::AppearanceThemeCapsule
        )
    }

    pub fn is_keyboard_group(&self) -> bool {
        matches!(
            self,
            StudioCategory::KeyboardLayout
                | StudioCategory::KeyboardCjkPhonetic
                | StudioCategory::KeyboardHotkeysPunct
        )
    }

    pub fn is_advanced_group(&self) -> bool {
        matches!(
            self,
            StudioCategory::KeyboardCjkShape
                | StudioCategory::KeyboardJkEurasian
                | StudioCategory::MixedEnglish
                | StudioCategory::Grammar
                | StudioCategory::AiAndPrivacy
        )
    }

    pub fn tree_depth(&self) -> usize {
        match self {
            StudioCategory::AppearanceLang
            | StudioCategory::AppearanceInputMode
            | StudioCategory::AppearanceCandidateDesk
            | StudioCategory::AppearanceThemeCapsule
            | StudioCategory::KeyboardCjkPhonetic
            | StudioCategory::KeyboardCjkShape
            | StudioCategory::KeyboardJkEurasian
            | StudioCategory::KeyboardHotkeysPunct
            | StudioCategory::MixedEnglish
            | StudioCategory::Grammar
            | StudioCategory::AiAndPrivacy => 1,
            _ => 0,
        }
    }

    pub fn sidebar_label(&self) -> &'static str {
        self.sidebar_label_i18n("zh-TW")
    }

    pub fn sidebar_label_i18n(&self, ui_lang: &str) -> &'static str {
        match (ui_lang, self) {
            ("en-US", StudioCategory::Appearance) => "🎨 Appearance & Desk",
            ("en-US", StudioCategory::AppearanceLang) => "├─ 🌐 UI Language",
            ("en-US", StudioCategory::AppearanceInputMode) => "├─ 🖥 Input Display Mode",
            ("en-US", StudioCategory::AppearanceCandidateDesk) => "├─ 📐 Layout & Font Sizes",
            ("en-US", StudioCategory::AppearanceThemeCapsule) => "└─ 🎭 Theme & Status Capsule",
            ("en-US", StudioCategory::KeyboardLayout) => "⌨ Keyboard & Typing",
            ("en-US", StudioCategory::KeyboardCjkPhonetic) => "├─ 🔊 Layouts & Phonetic",
            ("en-US", StudioCategory::KeyboardCjkShape) => "├─ 🐉 Longkan & Shape Codes",
            ("en-US", StudioCategory::KeyboardJkEurasian) => "├─ 🌍 JK & Eurasian Languages",
            ("en-US", StudioCategory::KeyboardHotkeysPunct) => "└─ ⚡ Hotkeys & Punctuation",
            ("en-US", StudioCategory::MixedEnglish) => "├─ 🔤 Mixed English Tuning",
            ("en-US", StudioCategory::Grammar) => "├─ 💡 Semantic & Model Tuning",
            ("en-US", StudioCategory::UserDict) => "🔖 Custom Lexicon & Abbrevs",
            ("en-US", StudioCategory::AiAndPrivacy) => "└─ 🛡 Privacy & Cloud Sync",
            ("en-US", StudioCategory::About) => "ℹ About RuhI",
            ("ja-JP", StudioCategory::Appearance) => "🎨 外観と候補デスク",
            ("ja-JP", StudioCategory::AppearanceLang) => "├─ 🌐 表示言語",
            ("ja-JP", StudioCategory::AppearanceInputMode) => "├─ 🖥 入力表示モード",
            ("ja-JP", StudioCategory::AppearanceCandidateDesk) => "├─ 📐 候補配列とフォント",
            ("ja-JP", StudioCategory::AppearanceThemeCapsule) => "└─ 🎭 テーマと状態カプセル",
            ("ja-JP", StudioCategory::KeyboardLayout) => "⌨ キーボードと操作",
            ("ja-JP", StudioCategory::KeyboardCjkPhonetic) => "├─ 🔊 基本入力配列",
            ("ja-JP", StudioCategory::KeyboardCjkShape) => "├─ 🐉 龍龕・字形コード",
            ("ja-JP", StudioCategory::KeyboardJkEurasian) => "├─ 🌍 日韓・欧亜言語ツリー",
            ("ja-JP", StudioCategory::KeyboardHotkeysPunct) => "└─ ⚡ 切替キーと句読点",
            ("ja-JP", StudioCategory::MixedEnglish) => "├─ 🔤 欧亜混打の詳細調整",
            ("ja-JP", StudioCategory::Grammar) => "├─ 💡 意味解析とモデル調整",
            ("ja-JP", StudioCategory::UserDict) => "🔖 ユーザー辞書・略語",
            ("ja-JP", StudioCategory::AiAndPrivacy) => "└─ 🛡 プライバシーとクラウド同期",
            ("ja-JP", StudioCategory::About) => "ℹ RuhI について",
            ("ko-KR", StudioCategory::Appearance) => "🎨 외관 및 후보창",
            ("ko-KR", StudioCategory::AppearanceLang) => "├─ 🌐 인터페이스 언어",
            ("ko-KR", StudioCategory::AppearanceInputMode) => "├─ 🖥 입력 표시 모드",
            ("ko-KR", StudioCategory::AppearanceCandidateDesk) => "├─ 📐 배열 및 글꼴 크기",
            ("ko-KR", StudioCategory::AppearanceThemeCapsule) => "└─ 🎭 테마 및 상태 캡슐",
            ("ko-KR", StudioCategory::KeyboardLayout) => "⌨ 키보드 및 입력 설정",
            ("ko-KR", StudioCategory::KeyboardCjkPhonetic) => "├─ 🔊 기본 자판 및 주음",
            ("ko-KR", StudioCategory::KeyboardCjkShape) => "├─ 🐉 용감형음/자형코드",
            ("ko-KR", StudioCategory::KeyboardJkEurasian) => "├─ 🌍 일한/유라시아 언어 트리",
            ("ko-KR", StudioCategory::KeyboardHotkeysPunct) => "└─ ⚡ 빠른 전환 및 문장부호",
            ("ko-KR", StudioCategory::MixedEnglish) => "├─ 🔤 혼용 입력 세부 조정",
            ("ko-KR", StudioCategory::Grammar) => "├─ 💡 의미 엔진 및 모델 조정",
            ("ko-KR", StudioCategory::UserDict) => "🔖 사용자 사전 및 약어",
            ("ko-KR", StudioCategory::AiAndPrivacy) => "└─ 🛡 개인정보 및 클라우드 동기화",
            ("ko-KR", StudioCategory::About) => "ℹ RuhI 정보",
            _ => match self {
                StudioCategory::Appearance => "🎨 外觀與輸入座",
                StudioCategory::AppearanceLang => "├─ 🌐 介面顯示語系",
                StudioCategory::AppearanceInputMode => "├─ 🖥 輸入操作模式",
                StudioCategory::AppearanceCandidateDesk => "├─ 📐 候選座排列與字體尺寸",
                StudioCategory::AppearanceThemeCapsule => "└─ 🎭 色彩主題與狀態指示",
                StudioCategory::KeyboardLayout => "⌨ 鍵盤與操作",
                StudioCategory::KeyboardCjkPhonetic => "├─ 🔊 常用注音與語種",
                StudioCategory::KeyboardCjkShape => "├─ 🐉 龍龕與字形碼（倉頡/行列/四角）",
                StudioCategory::KeyboardJkEurasian => "├─ 🌍 日韓與歐亞多語譜樹",
                StudioCategory::KeyboardHotkeysPunct => "└─ ⚡ 切換鍵與標點空白",
                StudioCategory::MixedEnglish => "├─ 🔤 歐亞混打細部仲裁",
                StudioCategory::Grammar => "├─ 💡 語意引擎與模型微調",
                StudioCategory::UserDict => "🔖 自訂詞庫與縮略碼",
                StudioCategory::AiAndPrivacy => "└─ 🛡 隱私、詞庫同步與雲端",
                StudioCategory::About => "ℹ 關於如喜",
            },
        }
    }

    pub fn branch_short_label_i18n(&self, ui_lang: &str) -> &'static str {
        match (ui_lang, self) {
            ("en-US", StudioCategory::AppearanceLang) => "🌐 UI Language",
            ("en-US", StudioCategory::AppearanceInputMode) => "🖥 Input Mode",
            ("en-US", StudioCategory::AppearanceCandidateDesk) => "📐 Layout & Fonts",
            ("en-US", StudioCategory::AppearanceThemeCapsule) => "🎭 Theme & Capsule",
            ("en-US", StudioCategory::KeyboardCjkPhonetic) => "🔊 C: Phonetic",
            ("en-US", StudioCategory::KeyboardCjkShape) => "🐉 C: Longkan & Shape",
            ("en-US", StudioCategory::KeyboardJkEurasian) => "🌍 JK & Eurasian Tree",
            ("en-US", StudioCategory::KeyboardHotkeysPunct) => "⚡ Hotkeys & Punct",
            ("ja-JP", StudioCategory::AppearanceLang) => "🌐 表示言語",
            ("ja-JP", StudioCategory::AppearanceInputMode) => "🖥 入力表示モード",
            ("ja-JP", StudioCategory::AppearanceCandidateDesk) => "📐 候補配列とフォント",
            ("ja-JP", StudioCategory::AppearanceThemeCapsule) => "🎭 テーマとカプセル",
            ("ja-JP", StudioCategory::KeyboardCjkPhonetic) => "🔊 漢語(C)：表音・注音",
            ("ja-JP", StudioCategory::KeyboardCjkShape) => "🐉 漢語(C)：龍龕・字形",
            ("ja-JP", StudioCategory::KeyboardJkEurasian) => "🌍 日韓(JK)・欧亜系統樹",
            ("ja-JP", StudioCategory::KeyboardHotkeysPunct) => "⚡ 切替キーと句読点",
            ("ko-KR", StudioCategory::AppearanceLang) => "🌐 인터페이스 언어",
            ("ko-KR", StudioCategory::AppearanceInputMode) => "🖥 입력 표시 모드",
            ("ko-KR", StudioCategory::AppearanceCandidateDesk) => "📐 배열 및 글꼴 크기",
            ("ko-KR", StudioCategory::AppearanceThemeCapsule) => "🎭 테마 및 상태 캡슐",
            ("ko-KR", StudioCategory::KeyboardCjkPhonetic) => "🔊 한어(C): 표음/주음",
            ("ko-KR", StudioCategory::KeyboardCjkShape) => "🐉 한어(C): 용감/자형",
            ("ko-KR", StudioCategory::KeyboardJkEurasian) => "🌍 일한(JK) 및 유라시아 트리",
            ("ko-KR", StudioCategory::KeyboardHotkeysPunct) => "⚡ 빠른 전환 및 문장부호",
            (_, StudioCategory::AppearanceLang) => "🌐 介面顯示語系",
            (_, StudioCategory::AppearanceInputMode) => "🖥 輸入操作模式",
            (_, StudioCategory::AppearanceCandidateDesk) => "📐 候選座排列與字體尺寸",
            (_, StudioCategory::AppearanceThemeCapsule) => "🎭 色彩主題與狀態指示",
            (_, StudioCategory::KeyboardCjkPhonetic) => "🔊 漢語(C)：音韻注音系",
            (_, StudioCategory::KeyboardCjkShape) => "🐉 漢語(C)：龍龕形音與字形碼",
            (_, StudioCategory::KeyboardJkEurasian) => "🌍 日韓(JK)與歐亞全譜樹",
            (_, StudioCategory::KeyboardHotkeysPunct) => "⚡ 快速切換與標點常用鍵",
            _ => self.sidebar_label_i18n(ui_lang),
        }
    }

    pub fn page_header_i18n(&self, ui_lang: &str) -> (&'static str, &'static str) {
        match (ui_lang, self) {
            ("en-US", StudioCategory::Appearance | StudioCategory::AppearanceLang) => (
                "🎨 Appearance & Desk ▸ 🌐 Interface Language",
                "Configure UI display language with automatic cross-locale profile adaptation.",
            ),
            ("en-US", StudioCategory::AppearanceInputMode) => (
                "🎨 Appearance & Desk ▸ 🖥 Input Display Mode",
                "Choose between Smart Auto switching, Floating RuhI Desk (Follow/Fixed), or Windows TSF Inline mode.",
            ),
            ("en-US", StudioCategory::AppearanceCandidateDesk) => (
                "🎨 Appearance & Desk ▸ 📐 Candidate Orientation & Font Sizes",
                "Configure candidate orientation and adjust desk font size, candidate font size, opacity, and max line length.",
            ),
            ("en-US", StudioCategory::AppearanceThemeCapsule) => (
                "🎨 Appearance & Desk ▸ 🎭 Color Theme & Status Indicator",
                "Configure system/dark/light color themes and post-commit mini status capsule behavior.",
            ),
            ("en-US", StudioCategory::KeyboardLayout | StudioCategory::KeyboardCjkPhonetic) => (
                "⌨ Keyboard & Eurasian Tree ▸ 🌏 CJK ▸ 🔊 C: Phonetic (Bopomofo)",
                "Configure Sinitic phonetic input methods (Hsu, Standard Daikien, ETen 26-Key), Q-key candidate cycle, and reserved phonetic slots.",
            ),
            ("en-US", StudioCategory::KeyboardCjkShape) => (
                "⌨ Keyboard & Eurasian Tree ▸ 🌏 CJK ▸ ❖ C: Structural Shape & Numeric",
                "Configure Array 30, Cangjie, Four-Corner 4×5 Numpad symbol behavior, reverse-lookup coach, and reserved structural slots.",
            ),
            ("en-US", StudioCategory::KeyboardJkEurasian) => (
                "⌨ Keyboard & Eurasian Tree ▸ 🌍 JK (Japanese/Korean) & Full Eurasian Spectrum Tree",
                "Full Eurasian language family hierarchy with active Japanese/Korean/Latin nodes and reserved Indo-Aryan, SE Asian, Cyrillic, Greek & Semitic slots.",
            ),
            ("en-US", StudioCategory::KeyboardHotkeysPunct) => (
                "⌨ Keyboard & Eurasian Tree ▸ ⚡ Quick-Switch Cycle, Hotkeys & Punctuation",
                "Configure Caps Lock / Ctrl+CapsLock / Shift+CapsLock rotation cycle, Spacebar commit behavior, and Punctuation commit modes (A/B/C).",
            ),
            ("en-US", StudioCategory::MixedEnglish) => (
                "🔤 Eurasian Smart Mixed Input Strategy",
                "Configure orthogonal low-collision mixed input (Standard Daikien, Cangjie, Four-Corner, Array 30), contextual stream arbitration, and thresholds.",
            ),
            ("en-US", StudioCategory::Grammar) => (
                "💡 Syntactic Topology & Grammar Gravity Field",
                "Configure syntactic constructions, bigram transitions, structural particles, and custom lexicon hot-reload.",
            ),
            ("en-US", StudioCategory::UserDict) => (
                "🔖 Custom Lexicon & Abbreviation Manager",
                "Visually search, add, edit custom abbreviations (e.g. cdr -> CorelDRAW), deduplicate, and import/export user_dict.tsv.",
            ),
            ("en-US", StudioCategory::AiAndPrivacy) => (
                "🛡 Zero-PII Privacy Gateway & Cloud Feedback",
                "Configure heuristic PII filtering, opt-in anonymous sentence revision telemetry, and Tailcat lexicon updates.",
            ),

            ("en-US", StudioCategory::About) => (
                "ℹ About RuhI & Universal Multilingual Vision",
                "RuhI philosophy, cross-language universal input architecture, engine version, and lexicon status.",
            ),
            ("ja-JP", StudioCategory::Appearance | StudioCategory::AppearanceLang) => (
                "🎨 外観と候補デスク ▸ 🌐 表示言語（UI 言語設定）",
                "環境設定センターおよび入力デスクの表示言語を設定します（導入ロケール自動連動対応）。",
            ),
            ("ja-JP", StudioCategory::AppearanceInputMode) => (
                "🎨 外観と候補デスク ▸ 🖥 入力表示モード",
                "スマート自動切替、RuhI 独立入力デスク（カーソル追従／画面固定）、MS-IME インライン互換モードから選択します。",
            ),
            ("ja-JP", StudioCategory::AppearanceCandidateDesk) => (
                "🎨 外観と候補デスク ▸ 📐 候補配列とフォントサイズ",
                "候補ウィンドウの並び方向、入力デスク文字サイズ、候補文字サイズ、不透明度、1行最大文字数を整列テーブルで調整します。",
            ),
            ("ja-JP", StudioCategory::AppearanceThemeCapsule) => (
                "🎨 外観と候補デスク ▸ 🎭 カラーテーマと状態カプセル",
                "OS 連動／ダーク／ライトテーマの即時切替および確定後のミニ状態カプセル表示動作を設定します。",
            ),
            ("ja-JP", StudioCategory::KeyboardLayout | StudioCategory::KeyboardCjkPhonetic) => (
                "⌨ キー配列と系統樹 ▸ 🌏 CJK ▸ 🔊 漢語(C)：表音・注音系",
                "許氏双拼・標準大千・倚天26キー注音、Qキー候補ローテーション上限、および表音系予約スロットを設定します。",
            ),
            ("ja-JP", StudioCategory::KeyboardCjkShape) => (
                "⌨ キー配列と系統樹 ▸ 🌏 CJK ▸ ❖ 漢語(C)：字形・数値コード系",
                "行列30、倉頡、四角号碼（4×5テンキー記号動作）、逆引きコーチ提示、および字形系予約スロットを設定します。",
            ),
            ("ja-JP", StudioCategory::KeyboardJkEurasian) => (
                "⌨ キー配列と系統樹 ▸ 🌍 日韓(JK)とユーラシア全言語系統樹",
                "日本語ローマ字・韓国語ローマ字の直接接続と、インド・東南アジア・汎欧州・キリル・ギリシア等の予約系統樹。",
            ),
            ("ja-JP", StudioCategory::KeyboardHotkeysPunct) => (
                "⌨ キー配列と系統樹 ▸ ⚡ 高速切替サイクル・空白キー・句読点設定",
                "Caps Lock／Ctrl+CapsLock／Shift+CapsLock 切替サイクル、スペースキー動作、句読点確定モード（A/B/C）を設定します。",
            ),
            ("ja-JP", StudioCategory::MixedEnglish) => (
                "🔤 欧亜スマート混在入力戦略",
                "低重碼・直交配列モード（標準大千注音・倉頡・四角号碼・行列30）の欧亜混打と仲裁ポリシーを設定します。",
            ),
            ("ja-JP", StudioCategory::Grammar) => (
                "💡 構文トポロジーと文法重力場",
                "高次構文構造、二階遷移ルール、構造助詞の意味解析、ユーザー辞書のホットリロードを設定します。",
            ),
            ("ja-JP", StudioCategory::UserDict) => (
                "🔖 ユーザー辞書・カスタム略語管理",
                "user_dict.tsv の語彙検索、新規登録、略語編集（例：cdr -> CorelDRAW）、重複整理、TSV 入出力を視覚的に行います。",
            ),
            ("ja-JP", StudioCategory::AiAndPrivacy) => (
                "🛡 Zero-PII プライバシーゲートウェイとクラウド同期",
                "個人情報フィルタリング、匿名修正文ペアの送信周期、Tailcat 辞書更新を設定します。",
            ),

            ("ja-JP", StudioCategory::About) => (
                "ℹ RuhI について・多言語ユニバーサルビジョン",
                "RuhI の設計哲学、全言語ユニバーサル入力ブループリント、システムバージョンと辞書ステータス。",
            ),
            ("ko-KR", StudioCategory::Appearance | StudioCategory::AppearanceLang) => (
                "🎨 외관 및 후보창 ▸ 🌐 인터페이스 표시 언어",
                "환경설정 센터 및 입력창의 표시 언어를 설정합니다 (설치된 입력 로케일 자동 연동).",
            ),
            ("ko-KR", StudioCategory::AppearanceInputMode) => (
                "🎨 외관 및 후보창 ▸ 🖥 입력 표시 모드",
                "앱별 자동 전환, RuhI 독립 입력창(커서 추적/화면 고정), MS-IME 인라인 호환 모드 중 선택합니다.",
            ),
            ("ko-KR", StudioCategory::AppearanceCandidateDesk) => (
                "🎨 외관 및 후보창 ▸ 📐 후보창 배열 및 글꼴 크기",
                "후보창 배열 방향과 입력창 글꼴 크기, 후보 글꼴 크기, 불투명도, 한 줄 최대 글자 수를 테이블에서 조정합니다.",
            ),
            ("ko-KR", StudioCategory::AppearanceThemeCapsule) => (
                "🎨 외관 및 후보창 ▸ 🎭 색상 테마 및 상태 표시 캡슐",
                "Windows 시스템 연동 / 다크 / 라이트 테마 즉시 전환 및 입력 완료 후 미니 상태 캡슐 동작을 설정합니다.",
            ),
            ("ko-KR", StudioCategory::KeyboardLayout | StudioCategory::KeyboardCjkPhonetic) => (
                "⌨ 키보드 및 유라시아 트리 ▸ 🌏 CJK ▸ 🔊 한어(C): 표음/주음계",
                "허씨 쌍핀, 표준 대천, 의천 26키 주음, Q키 후보 순환 상한 및 표음계 예약 슬롯을 설정합니다.",
            ),
            ("ko-KR", StudioCategory::KeyboardCjkShape) => (
                "⌨ 키보드 및 유라시아 트리 ▸ 🌏 CJK ▸ ❖ 한어(C): 자형 및 숫자 코드",
                "행열 30, 창힐, 사각호마(4×5 숫자패드 기호 동작), 역검색 코치 및 자형계 예약 슬롯을 설정합니다.",
            ),
            ("ko-KR", StudioCategory::KeyboardJkEurasian) => (
                "⌨ 키보드 및 유라시아 트리 ▸ 🌍 일한(JK) 및 유라시아 전 언어 계통 트리",
                "일본어/한국어 로마자 입력 직접 연결 및 인도-아리안, 동남아시아, 범유럽, 키릴, 그리스어 등 유라시아 예약 트리.",
            ),
            ("ko-KR", StudioCategory::KeyboardHotkeysPunct) => (
                "⌨ 키보드 및 유라시아 트리 ▸ ⚡ 빠른 전환 순환, 스페이스바 및 문장부호",
                "Caps Lock / Ctrl+CapsLock / Shift+CapsLock 순환 목록, 스페이스바 동작 및 문장부호 확정 모드(A/B/C)를 설정합니다.",
            ),
            ("ko-KR", StudioCategory::MixedEnglish) => (
                "🔤 유라시아 스마트 혼용 입력 전략",
                "저중복·직교 배열 모드(표준 대천 주음, 창힐, 사각호마, 행열 30)의 스마트 혼용 입력 및 중재 정책을 설정합니다.",
            ),
            ("ko-KR", StudioCategory::Grammar) => (
                "💡 구문 토폴로지 및 문법 중력장",
                "고차 구문 구조, 2차 전이 규칙, 구조 조사 의미 분석 및 사용자 사전 핫 리로드를 설정합니다.",
            ),
            ("ko-KR", StudioCategory::UserDict) => (
                "🔖 사용자 사전 및 약어 관리",
                "user_dict.tsv 항목 검색, 추가, 약어 편집(예: cdr -> CorelDRAW), 중복 정리 및 TSV 가져오기/내보내기를 관리합니다.",
            ),
            ("ko-KR", StudioCategory::AiAndPrivacy) => (
                "🛡 Zero-PII 개인정보 보호 게이트웨이 및 클라우드 피드백",
                "개인정보 필터링, 익명 수정 문장 쌍 전송 주기 및 Tailcat 사전 업데이트를 설정합니다.",
            ),

            ("ko-KR", StudioCategory::About) => (
                "ℹ RuhI 정보 및 다국어 유니버설 비전",
                "RuhI 브랜드 철학, 전 언어 범용 입력기 청사진, 시스템 버전 및 사전 상태 정보.",
            ),
            _ => self.page_header(),
        }
    }

    pub fn page_header(&self) -> (&'static str, &'static str) {
        match self {
            StudioCategory::Appearance | StudioCategory::AppearanceLang => (
                "🎨 外觀與候選座 ▸ 🌐 介面顯示語系",
                "設定偏好設定中心與輸入座之顯示語系，支援隨 Windows 安裝語系自動無感切換。",
            ),
            StudioCategory::AppearanceInputMode => (
                "🎨 外觀與候選座 ▸ 🖥 輸入操作模式",
                "切換智慧自動判斷模式、如喜獨立懸浮輸入座（游標跟隨／螢幕固定）或微軟新注音行內相容模式。",
            ),
            StudioCategory::AppearanceCandidateDesk => (
                "🎨 外觀與候選座 ▸ 📐 候選座排列與字體尺寸",
                "設定候選窗橫向／直向排列方向，並透過對齊表格與自適應等寬滑桿調整字體大小、不透明度與單行最大字數。",
            ),
            StudioCategory::AppearanceThemeCapsule => (
                "🎨 外觀與候選座 ▸ 🎭 色彩主題與狀態指示",
                "即時切換跟隨系統／極致深色／宣紙淺色主題，並設定送出字串後的迷你狀態膠囊行為。",
            ),
            StudioCategory::KeyboardLayout | StudioCategory::KeyboardCjkPhonetic => (
                "⌨ 鍵盤配置與常用鍵 ▸ 🌏 東亞漢字文化圈 (CJK) ▸ 🔊 漢語(C)：音韻注音系",
                "管理漢語音韻拼讀輸入法（許氏雙拼、標準大千、倚天 26 鍵）、Q 鍵候選輪換滑桿與音韻分支預留槽位。",
            ),
            StudioCategory::KeyboardCjkShape => (
                "⌨ 鍵盤配置與常用鍵 ▸ 🌏 東亞漢字文化圈 (CJK) ▸ ❖ 漢語(C)：字形與數位檢字系",
                "管理漢字結構拆碼與數位檢字（行列 30、倉頡、智慧型四角號碼 4×5 小鍵盤）及反查教練設定。",
            ),
            StudioCategory::KeyboardJkEurasian => (
                "⌨ 鍵盤配置與常用鍵 ▸ 🌍 日韓(JK)與歐亞全譜系樹狀圖 (Eurasian Full-Spectrum Tree)",
                "涵蓋東亞 CJK（漢・日・韓）、古印度雅利安梵巴文字圈、大陸東南亞、泛歐印歐與閃含語系之巢狀分類樹，已實作模組直接掛載。",
            ),
            StudioCategory::KeyboardHotkeysPunct => (
                "⌨ 鍵盤配置與常用鍵 ▸ ⚡ 快速切換迴圈、常用鍵與標點結算",
                "設定 Caps Lock／Ctrl+CapsLock／Shift+CapsLock 循環切換清單、空白鍵組字行為與標點符號結算模式（A / B / C）。",
            ),
            StudioCategory::MixedEnglish => (
                "🔤 歐亞智慧混打策略",
                "針對鍵位空間正交、低重碼率之輸入模式（標準大千注音、倉頡、智慧型四角號碼、行列 30）提供免切換歐亞混打；高重碼 26 鍵模式則由 Caps Lock 確定性切換守護。",
            ),
            StudioCategory::Grammar => (
                "💡 現代漢語八大語法引力場",
                "配置高階句法結構拓撲、動補/離合/框式介詞、ê/kah 結構助詞深層語意與自建詞庫熱重載。",
            ),
            StudioCategory::UserDict => (
                "🔖 自訂詞庫與縮略碼管理中心",
                "視覺化管理 user_dict.tsv：搜尋詞條、新增或調整自訂縮略碼（如 cdr ➔ CorelDRAW）、清理重複詞條與匯入／匯出。",
            ),
            StudioCategory::AiAndPrivacy => (
                "🛡 隱私過濾閘門與匿名改字雲端進化回饋",
                "配置啟發式個資過濾閘門與匿名改字雙句（錯誤句 vs. 修正句）雲端回傳週期。",
            ),
            StudioCategory::About => (
                "ℹ 關於如喜與全語言願景",
                "如喜輸入法品牌哲學、全語言通用輸入法藍圖、系統版本與詞庫狀態資訊。",
            ),
        }
    }
}

/// 滑桿表格列定義（用於 `egui::Grid` 多欄對齊與統一自適應滑桿寬度）
pub struct SliderTableRowSpec<'a> {
    pub id_key: &'a str,
    pub label: &'a str,
    pub val: &'a mut i32,
    pub range: std::ops::RangeInclusive<i32>,
    pub unit: &'a str,
}

/// 桌面應用程式主狀態結構
pub struct RuhiStudioApp {
    pub root_dir: PathBuf,
    pub data_dir: PathBuf,
    pub shell: UniversalAppShell,
    pub settings: RuhiSettings,
    pub current_category: StudioCategory,
    pub appearance_tree_expanded: bool,
    pub keyboard_tree_expanded: bool,
    pub advanced_tree_expanded: bool,
    pub sync_client: TelemetrySyncClient,
    pub slider_text_buffers: std::collections::HashMap<String, String>,
    pub last_wakeup_check: std::time::Instant,
    pub last_wakeup_ts: u64,
    pub raise_pulse_frames: u8,
    pub last_config_mtime: Option<std::time::SystemTime>,
    pub cli_lang_override: Option<String>,
    pub studio_logo_dark_tex: Option<egui::TextureHandle>,
    pub studio_logo_light_tex: Option<egui::TextureHandle>,
    pub ruhi_icon_tex: Option<egui::TextureHandle>,
    pub user_dict_path: PathBuf,
    pub user_dict_doc: UserDictDocument,
    pub user_sem_path: PathBuf,
    pub user_sem_doc: UserSemProfileFile,
    pub user_dict_hide_official_managed: bool,
    pub crowd_excluded_words: std::collections::HashSet<String>,
    pub crowd_preview_expanded: bool,
    pub user_dict_search: String,
    pub user_dict_focus_word: String,
    pub user_dict_editing_idx: Option<usize>,
    pub user_dict_edit_word: String,
    pub user_dict_edit_bpm: String,
    pub user_dict_edit_weight: String,
    pub user_dict_edit_abbrevs: String,
    pub user_dict_edit_note: String,
    pub user_dict_edit_sem: UserSemFormState,
    pub user_dict_new_word: String,
    pub user_dict_new_bpm: String,
    pub user_dict_new_abbrevs: String,
    pub user_dict_new_note: String,
    pub user_dict_new_sem: UserSemFormState,
    pub user_dict_last_mtime: Option<std::time::SystemTime>,
    pub tailcat_new_pubkey_input: String,
    pub tailcat_snapshots_cache: Vec<TailcatSnapshotInfo>,
    pub distill_min_hits: u32,
    pub distill_min_strength: f32,
    pub distill_report: DistillReport,
    pub glm_report: ruhi_settings::glm_manager::GlmCheckReport,
    pub show_glm_consent_modal: bool,
    pub glm_dl_state: std::sync::Arc<std::sync::Mutex<GlmDownloadUiState>>,
}

#[derive(Debug, Clone, Default)]
pub struct GlmDownloadUiState {
    pub in_progress: bool,
    pub file_name: String,
    pub file_index: usize,
    pub total_files: usize,
    pub overall_downloaded: u64,
    pub overall_total: u64,
    pub finished_ok: Option<Result<ruhi_settings::glm_manager::GlmCheckReport, String>>,
}

#[derive(Debug, Clone, Default)]
pub struct UserSemFormState {
    pub category: EntityCategory,
    pub gender: EntityGender,
    pub relation: SocialRelation,
    pub title_hint: String,
    pub birth_year_str: String,
    pub lock_manual: bool,
}

impl UserSemFormState {
    fn from_entry(entry: &UserSemEntry) -> Self {
        Self {
            category: entry.category(),
            gender: entry.gender(),
            relation: entry.relation(),
            title_hint: entry.title_hint.clone(),
            birth_year_str: if entry.birth_year > 0 {
                entry.birth_year.to_string()
            } else {
                String::new()
            },
            lock_manual: entry.state == ProfileState::UserLocked,
        }
    }

    fn clear(&mut self) {
        *self = Self::default();
    }

    fn parsed_birth_year(&self) -> u16 {
        self.birth_year_str
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|&y| (1850..=2100).contains(&y))
            .unwrap_or(0)
    }

    fn apply_to_profile(&self, doc: &mut UserSemProfileFile, word: &str, bpm: &str) {
        let existing = doc.get(word, bpm).cloned();
        let has_manual = self.category != EntityCategory::Unknown
            || !self.title_hint.trim().is_empty()
            || self.parsed_birth_year() > 0
            || self.lock_manual;
        if !has_manual && existing.is_none() {
            return;
        }
        let mut sem_entry = existing.unwrap_or_else(|| UserSemEntry::new(word, bpm));
        sem_entry.bopomofo = ruhi::lexicon::LexiconEntry::normalize_bpm(bpm);
        sem_entry.apply_plain_prior(
            self.category,
            self.gender,
            self.relation,
            self.parsed_birth_year(),
            &self.title_hint,
        );
        if has_manual {
            sem_entry.profile_flags |= PROFILE_FLAG_USER_OVERRIDE;
        }
        if self.lock_manual {
            sem_entry.state = ProfileState::UserLocked;
        } else if sem_entry.state == ProfileState::UserLocked {
            sem_entry.state = ProfileState::Tentative;
        }
        doc.upsert(sem_entry);
    }
}

impl RuhiStudioApp {
    pub fn new(initial_category: StudioCategory) -> Self {
        Self::new_with_mode(initial_category, None, false)
    }

    pub fn to_shell_i18n_lang(ui_lang: &str) -> &'static str {
        let low = ui_lang.trim().to_ascii_lowercase();
        if low == "auto" {
            "auto"
        } else if low == "en-us" || low == "en_us" {
            "en_US"
        } else if low == "ja-jp" || low == "ja_jp" {
            "ja_JP"
        } else if low == "ko-kr" || low == "ko_kr" {
            "ko_KR"
        } else {
            "zh_TW"
        }
    }

    pub fn effective_ui_lang(&self) -> &'static str {
        let cfg_lang = self.settings.appearance.ui_lang.trim();
        if !cfg_lang.is_empty() && !cfg_lang.eq_ignore_ascii_case("auto") {
            return resolve_effective_ui_lang(cfg_lang);
        }
        if let Some(ref cli_lang) = self.cli_lang_override {
            if !cli_lang.trim().is_empty() {
                return resolve_effective_ui_lang(cli_lang);
            }
        }
        resolve_effective_ui_lang(cfg_lang)
    }

    pub fn new_with_lang(initial_category: StudioCategory, cli_lang_override: Option<String>) -> Self {
        Self::new_with_mode(initial_category, cli_lang_override, false)
    }

    pub fn new_with_mode(
        initial_category: StudioCategory,
        cli_lang_override: Option<String>,
        _unused: bool,
    ) -> Self {
        let root_dir = resolve_ruhi_root();
        let data_dir = resolve_data_dir(&root_dir);
        let settings = load_settings(&root_dir);

        let app_id = "ruhi_settings";
        let win_title = "RuhI（如喜）輸入法 — 現代化偏好設定中心";

        let mut shell = UniversalAppShell::new(app_id, win_title, Some(&root_dir));

        let init_lang = if !settings.appearance.ui_lang.trim().is_empty()
            && !settings.appearance.ui_lang.trim().eq_ignore_ascii_case("auto")
        {
            Self::to_shell_i18n_lang(&settings.appearance.ui_lang)
        } else if let Some(ref cli_lang) = cli_lang_override {
            if !cli_lang.trim().is_empty() {
                Self::to_shell_i18n_lang(cli_lang)
            } else {
                "auto"
            }
        } else {
            "auto"
        };
        shell.set_language(init_lang);

        let theme_pref = ThemePreference::from_code(&settings.appearance.theme);
        shell.set_theme_preference(theme_pref);
        if settings.appearance.sidebar_width >= 200 {
            shell.sidebar_width = settings.appearance.sidebar_width as f32;
        }
        if ui_scale_to_zoom_level(shell.ui_scale) != settings.appearance.zoom_level {
            shell.set_ui_scale(zoom_level_to_ui_scale(settings.appearance.zoom_level));
        }

        let nav_items: Vec<(usize, &str)> = StudioCategory::ALL
            .iter()
            .map(|c| (c.tree_depth(), c.sidebar_label()))
            .collect();
        shell.ensure_sidebar_min_width(&nav_items);

        let sync_client = TelemetrySyncClient::new(Some(&root_dir));
        let tailcat_snapshots_cache = sync_client.list_tailcat_snapshots();
        let user_dict_path = resolve_user_dict_path(&root_dir);
        let user_dict_doc = load_user_dict(&user_dict_path);
        let user_sem_path = user_dict_path.with_file_name("user_sem_profile.rsem");
        let user_sem_doc = UserSemProfileFile::load_or_empty(&user_sem_path);
        let user_dict_last_mtime = std::fs::metadata(&user_dict_path)
            .and_then(|m| m.modified())
            .ok();
        let distill_min_hits = 2u32;
        let distill_min_strength = 4.0_f32;
        let distill_report = scan_personal_memory(
            &root_dir,
            &data_dir,
            &DistillConfig {
                min_hits: distill_min_hits,
                min_decayed_strength: distill_min_strength as f64,
                ..DistillConfig::default()
            },
        );

        let last_config_mtime = std::fs::metadata(root_dir.join("config.json"))
            .and_then(|m| m.modified())
            .ok();
        let last_wakeup_ts = [
            root_dir.join("settings_wakeup.json"),
            root_dir.join("studio_wakeup.json"),
            root_dir.join("dist").join("settings_wakeup.json"),
            root_dir.join("dist").join("studio_wakeup.json"),
            root_dir.join("scripts").join("settings_wakeup.json"),
            root_dir.join("scripts").join("studio_wakeup.json"),
        ]
        .iter()
        .filter_map(|p| std::fs::read_to_string(p).ok())
        .filter_map(|s| serde_json::from_str::<Value>(&s).ok())
        .filter_map(|v| {
            v.get("ts")
                .or_else(|| v.get("timestamp"))
                .and_then(Value::as_u64)
        })
        .max()
        .unwrap_or(0);

        let glm_dir = ruhi_settings::glm_manager::resolve_glm_data_dir(&root_dir);
        let glm_manifest = ruhi_settings::glm_manager::load_expected_manifest(&root_dir, &glm_dir);
        let glm_report = ruhi_settings::glm_manager::inspect_local_glm_status(&glm_dir, &glm_manifest);

        Self {
            root_dir,
            data_dir,
            shell,
            settings,
            current_category: initial_category,
            appearance_tree_expanded: true,
            keyboard_tree_expanded: true,
            advanced_tree_expanded: initial_category.is_advanced_group(),
            sync_client,
            slider_text_buffers: std::collections::HashMap::new(),
            last_wakeup_check: std::time::Instant::now(),
            last_wakeup_ts,
            raise_pulse_frames: 0,
            last_config_mtime,
            cli_lang_override,
            studio_logo_dark_tex: None,
            studio_logo_light_tex: None,
            ruhi_icon_tex: None,
            user_dict_path,
            user_dict_doc,
            user_sem_path,
            user_sem_doc,
            user_dict_hide_official_managed: false,
            crowd_excluded_words: std::collections::HashSet::new(),
            crowd_preview_expanded: false,
            user_dict_search: String::new(),
            user_dict_focus_word: String::new(),
            user_dict_editing_idx: None,
            user_dict_edit_word: String::new(),
            user_dict_edit_bpm: String::new(),
            user_dict_edit_weight: String::new(),
            user_dict_edit_abbrevs: String::new(),
            user_dict_edit_note: String::new(),
            user_dict_edit_sem: UserSemFormState::default(),
            user_dict_new_word: String::new(),
            user_dict_new_bpm: String::new(),
            user_dict_new_abbrevs: String::new(),
            user_dict_new_note: String::new(),
            user_dict_new_sem: UserSemFormState::default(),
            user_dict_last_mtime,
            tailcat_new_pubkey_input: String::new(),
            tailcat_snapshots_cache,
            distill_min_hits,
            distill_min_strength,
            distill_report,
            glm_report,
            show_glm_consent_modal: false,
            glm_dl_state: std::sync::Arc::new(std::sync::Mutex::new(GlmDownloadUiState::default())),
        }
    }

    fn refresh_glm_report(&mut self) {
        let glm_dir = ruhi_settings::glm_manager::resolve_glm_data_dir(&self.root_dir);
        let manifest = ruhi_settings::glm_manager::load_expected_manifest(&self.root_dir, &glm_dir);
        self.glm_report = ruhi_settings::glm_manager::inspect_local_glm_status(&glm_dir, &manifest);
    }

    fn start_glm_download(&mut self, ctx: &egui::Context) {
        if self
            .glm_dl_state
            .lock()
            .map(|g| g.in_progress)
            .unwrap_or(false)
        {
            return;
        }
        let glm_dir = ruhi_settings::glm_manager::resolve_glm_data_dir(&self.root_dir);
        let manifest = ruhi_settings::glm_manager::load_expected_manifest(&self.root_dir, &glm_dir);
        if let Ok(mut st) = self.glm_dl_state.lock() {
            st.in_progress = true;
            st.file_name.clear();
            st.file_index = 0;
            st.total_files = manifest.files.len();
            st.overall_downloaded = 0;
            st.overall_total = manifest.total_bytes();
            st.finished_ok = None;
        }
        let dl_state = std::sync::Arc::clone(&self.glm_dl_state);
        let egui_ctx = ctx.clone();
        std::thread::spawn(move || {
            let res =
                ruhi_settings::glm_manager::install_glms_from_remote(&glm_dir, &manifest, |prog| {
                    if let Ok(mut st) = dl_state.lock() {
                        st.file_name = prog.file_name;
                        st.file_index = prog.file_index;
                        st.total_files = prog.total_files;
                        st.overall_downloaded = prog.overall_downloaded;
                        st.overall_total = prog.overall_total;
                    }
                    egui_ctx.request_repaint();
                });
            if let Ok(mut st) = dl_state.lock() {
                st.in_progress = false;
                st.finished_ok = Some(res);
            }
            egui_ctx.request_repaint();
        });
    }

    fn poll_glm_download_completion(&mut self) {
        let finished = self
            .glm_dl_state
            .lock()
            .ok()
            .and_then(|mut st| st.finished_ok.take());
        if let Some(res) = finished {
            match res {
                Ok(rep) => {
                    self.glm_report = rep;
                    self.show_glm_consent_modal = false;
                    if !self.settings.grammar.enable_neural_reranker {
                        self.settings.grammar.enable_neural_reranker = true;
                        self.auto_save_settings_quiet();
                    }
                    self.shell
                        .toasts
                        .success("雙專家 GLMs 模型包下載與 SHA-256 校驗完成！");
                }
                Err(err) => {
                    self.shell
                        .toasts
                        .error(format!("下載 GLMs 失敗：{err}"));
                }
            }
        }
    }

    fn render_glm_consent_modal(&mut self, ctx: &egui::Context) {
        if !self.show_glm_consent_modal {
            return;
        }
        let scale = self.shell.ui_scale;
        let palette = self.shell.palette;
        let mut keep_open = self.show_glm_consent_modal;
        let dl_snap = self.glm_dl_state.lock().map(|g| g.clone()).unwrap_or_default();
        let total_mb = (self.glm_report.download_bytes.max(1) as f64) / (1024.0 * 1024.0);
        let reason_txt = match self.glm_report.status {
            ruhi_settings::glm_manager::GlmStatusKind::Outdated => format!(
                "偵測到本機 GLMs 模型版本過舊（目前：{:?}，最低要求：v{}）。",
                self.glm_report.installed_version, self.glm_report.min_version
            ),
            _ => format!(
                "偵測到全新安裝或尚缺雙專家 GLMs 模型檔案（現有 {}/{} 檔）。",
                self.glm_report.present_files, self.glm_report.total_files
            ),
        };

        egui::Window::new("選配下載：雙專家 GLMs 高階語意模型包")
            .open(&mut keep_open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .fixed_size([480.0 * scale, 0.0])
            .show(ctx, |ui| {
                ui.label(egui::RichText::new(reason_txt).strong());
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(format!(
                        "如喜主程式與離線規則引擎／N-gram 已經可獨立運作。\n\
                         若您希望啟用 GPU/CPU 雙向神經重排（Deep-XL 105M × 2 ＋ BiSem-70M），\
                         需下載約 {total_mb:.1} MB 模型權重（目標版本 v{}），後續小版升級皆免重複下載。\n\
                         存放目錄：{}",
                        self.glm_report.expected_version, self.glm_report.data_dir
                    ))
                    .color(palette.fg_muted.to_egui()),
                );
                ui.add_space(10.0);

                if dl_snap.in_progress {
                    let frac = if dl_snap.overall_total > 0 {
                        (dl_snap.overall_downloaded as f32) / (dl_snap.overall_total as f32)
                    } else {
                        0.0
                    };
                    ui.add(
                        egui::ProgressBar::new(frac.clamp(0.0, 1.0))
                            .show_percentage()
                            .animate(true),
                    );
                    ui.label(format!(
                        "正在下載 ({}/{})：{} ({:.1} / {:.1} MB)...",
                        dl_snap.file_index.max(1),
                        dl_snap.total_files.max(1),
                        dl_snap.file_name,
                        dl_snap.overall_downloaded as f64 / (1024.0 * 1024.0),
                        dl_snap.overall_total as f64 / (1024.0 * 1024.0),
                    ));
                } else {
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("同意下載並校驗安裝").clicked() {
                            self.start_glm_download(ctx);
                        }
                        if ui.button("從本機／USB 資料夾匯入").clicked() {
                            if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                                let glm_dir = ruhi_settings::glm_manager::resolve_glm_data_dir(
                                    &self.root_dir,
                                );
                                let manifest =
                                    ruhi_settings::glm_manager::load_expected_manifest(
                                        &self.root_dir,
                                        &glm_dir,
                                    );
                                match ruhi_settings::glm_manager::import_glms_from_local_dir(
                                    &folder,
                                    &glm_dir,
                                    &manifest,
                                ) {
                                    Ok(rep) => {
                                        self.glm_report = rep;
                                        self.show_glm_consent_modal = false;
                                        self.settings.grammar.enable_neural_reranker = true;
                                        self.auto_save_settings_quiet();
                                        self.shell.toasts.success(
                                            "已從本機資料夾匯入並校驗 GLMs 模型包！",
                                        );
                                    }
                                    Err(err) => {
                                        self.shell
                                            .toasts
                                            .error(format!("匯入 GLMs 失敗：{err}"));
                                    }
                                }
                            }
                        }
                        if ui.button("暫時略過（維持離線規則引擎）").clicked() {
                            self.show_glm_consent_modal = false;
                        }
                    });
                }
            });
        if !keep_open {
            self.show_glm_consent_modal = false;
        }
    }

    /// 以結構化對齊表格 (`egui::Grid`) 繪製一組或多組「設定項目 ｜ ： ｜ 自適應等寬滑桿 ｜ ➖ ｜ 數值輸入框 ｜ 單位 ｜ ➕」控制列。
    /// 嚴格遵循 `rud()` 兩階段空間配給定律與獨立冒號欄規範，確保所有滑桿統一寬度並自動填滿剩餘水平空間，且在高倍縮放（如 180%）下絕不超出視窗右緣。
    fn render_slider_table(
        ui: &mut egui::Ui,
        grid_id: &str,
        rows: &mut [SliderTableRowSpec<'_>],
        scale: f32,
        text_buffers: &mut std::collections::HashMap<String, String>,
        show_header: bool,
        palette: &SemanticPalette,
    ) -> bool {
        let clip_avail_w = (ui.clip_rect().max.x - ui.cursor().min.x - 14.0 * scale).max(180.0);
        let avail_w = ui.available_width().min(clip_avail_w);
        let font_px = (14.0 * scale).round();
        let font_id = egui::FontId::proportional(font_px);

        let measure_px = |txt: &str| -> f32 {
            ui.fonts(|f| {
                f.layout_no_wrap(txt.to_string(), font_id.clone(), egui::Color32::WHITE)
                    .size()
                    .x
            })
        };

        let max_label_w = rows
            .iter()
            .map(|r| measure_px(r.label))
            .fold(measure_px("輸入座單行最大字數"), f32::max)
            .ceil()
            + 4.0 * scale;

        let colon_w = measure_px("：").ceil().max(10.0 * scale);
        let btn_w = (measure_px("➖") + 10.0 * scale).ceil().max(26.0 * scale);
        let num_box_w = (measure_px("100") + 16.0 * scale).ceil().max(44.0 * scale);
        let unit_w = rows
            .iter()
            .map(|r| measure_px(r.unit))
            .fold(measure_px("單位"), f32::max)
            .ceil()
            + 4.0 * scale;
        let col_gap = (6.0 * scale).round();
        let row_gap = (7.0 * scale).round();
        let total_gaps_w = col_gap * 6.0;

        let fixed_w =
            max_label_w + colon_w + btn_w + num_box_w + unit_w + btn_w + total_gaps_w;
        let col2_w = (avail_w - fixed_w - 16.0 * scale).max(48.0);
        let unified_slider_w = (col2_w - 4.0 * scale).max(44.0);
        let row_h = (25.0 * scale).round();
        let header_h = (20.0 * scale).round();

        let mut any_changed = false;

        ui.scope(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(col_gap, row_gap);
            ui.spacing_mut().interact_size = egui::vec2(20.0 * scale, (row_h - 2.0 * scale).max(18.0));
            ui.spacing_mut().button_padding = egui::vec2(3.0 * scale, 2.0 * scale);

            egui::Grid::new(grid_id)
                .num_columns(7)
                .spacing([col_gap, row_gap])
                .striped(true)
                .show(ui, |ui| {
                    if show_header {
                        ui.allocate_ui_with_layout(
                            egui::vec2(max_label_w, header_h),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.label(
                                    egui::RichText::new("設定項目")
                                        .size(12.0 * scale)
                                        .strong()
                                        .color(palette.fg_muted.to_egui()),
                                );
                            },
                        );
                        ui.allocate_ui_with_layout(
                            egui::vec2(colon_w, header_h),
                            egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
                            |ui| {
                                ui.label("");
                            },
                        );
                        ui.allocate_ui_with_layout(
                            egui::vec2(col2_w, header_h),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.set_max_width(col2_w);
                                ui.label(
                                    egui::RichText::new("滑桿調節")
                                        .size(12.0 * scale)
                                        .strong()
                                        .color(palette.fg_muted.to_egui()),
                                );
                            },
                        );
                        ui.allocate_ui_with_layout(
                            egui::vec2(btn_w, header_h),
                            egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
                            |ui| {
                                ui.label(
                                    egui::RichText::new("減")
                                        .size(11.5 * scale)
                                        .color(palette.fg_muted.to_egui()),
                                );
                            },
                        );
                        ui.allocate_ui_with_layout(
                            egui::vec2(num_box_w, header_h),
                            egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
                            |ui| {
                                ui.label(
                                    egui::RichText::new("數值")
                                        .size(12.0 * scale)
                                        .strong()
                                        .color(palette.fg_muted.to_egui()),
                                );
                            },
                        );
                        ui.allocate_ui_with_layout(
                            egui::vec2(unit_w, header_h),
                            egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
                            |ui| {
                                ui.label(
                                    egui::RichText::new("單位")
                                        .size(12.0 * scale)
                                        .strong()
                                        .color(palette.fg_muted.to_egui()),
                                );
                            },
                        );
                        ui.allocate_ui_with_layout(
                            egui::vec2(btn_w, header_h),
                            egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
                            |ui| {
                                ui.label(
                                    egui::RichText::new("增")
                                        .size(11.5 * scale)
                                        .color(palette.fg_muted.to_egui()),
                                );
                            },
                        );
                        ui.end_row();
                    }

                    for spec in rows.iter_mut() {
                        let min_v = *spec.range.start();
                        let max_v = *spec.range.end();
                        let id_key = spec.id_key;
                        let unit = spec.unit;

                        // Col 0: 項目名稱（固定最大標籤欄寬，左對齊）
                        ui.allocate_ui_with_layout(
                            egui::vec2(max_label_w, row_h),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.label(egui::RichText::new(spec.label).size(font_px));
                            },
                        );

                        // Col 1: 獨立冒號軸線
                        ui.allocate_ui_with_layout(
                            egui::vec2(colon_w, row_h),
                            egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
                            |ui| {
                                ui.label(egui::RichText::new("：").size(font_px).strong());
                            },
                        );

                        // Col 2: 統一寬度並自適應剩餘空間之滑桿
                        ui.allocate_ui_with_layout(
                            egui::vec2(col2_w, row_h),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.set_max_width(col2_w);
                                ui.spacing_mut().slider_width = unified_slider_w;
                                if ui
                                    .add(
                                        egui::Slider::new(spec.val, min_v..=max_v)
                                            .show_value(false)
                                            .trailing_fill(true),
                                    )
                                    .on_hover_text(format!(
                                        "拖曳調整 {}（範圍 {min_v} ~ {max_v} {unit}）",
                                        spec.label
                                    ))
                                    .changed()
                                {
                                    any_changed = true;
                                    text_buffers.insert(id_key.to_string(), spec.val.to_string());
                                }
                            },
                        );

                        // Col 3: 減少按鈕 (➖)
                        if ui
                            .add_sized([btn_w, row_h - 2.0 * scale], egui::Button::new("➖"))
                            .on_hover_text(format!("減少 1 {unit} (範圍 {min_v}~{max_v})"))
                            .clicked()
                        {
                            let next_v = (*spec.val - 1).clamp(min_v, max_v);
                            if next_v != *spec.val {
                                *spec.val = next_v;
                                any_changed = true;
                            }
                            text_buffers.insert(id_key.to_string(), spec.val.to_string());
                        }

                        // Col 4: 數值直接輸入框 (TextEdit)
                        let buf = text_buffers
                            .entry(id_key.to_string())
                            .or_insert_with(|| spec.val.to_string());

                        let edit_resp = ui
                            .add_sized(
                                [num_box_w, row_h - 2.0 * scale],
                                egui::TextEdit::singleline(buf)
                                    .id_source(format!("ruhi_num_input_{id_key}"))
                                    .desired_width((num_box_w - 8.0 * scale).max(20.0))
                                    .horizontal_align(egui::Align::Center),
                            )
                            .on_hover_text(format!(
                                "可直接點擊輸入數值 ({min_v} ~ {max_v} {unit})，按 Enter 或點擊外部立即套用"
                            ));

                        if edit_resp.has_focus() {
                            let normalized: String = buf
                                .chars()
                                .filter_map(|c| {
                                    if ('０'..='９').contains(&c) {
                                        char::from_u32((c as u32) - ('０' as u32) + ('0' as u32))
                                    } else if c.is_ascii_digit() {
                                        Some(c)
                                    } else {
                                        None
                                    }
                                })
                                .collect();
                            if *buf != normalized {
                                *buf = normalized;
                            }
                            if let Ok(parsed) = buf.parse::<i32>() {
                                if (min_v..=max_v).contains(&parsed) && parsed != *spec.val {
                                    *spec.val = parsed;
                                    any_changed = true;
                                }
                            }
                            if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                let committed =
                                    buf.parse::<i32>().unwrap_or(*spec.val).clamp(min_v, max_v);
                                if committed != *spec.val {
                                    *spec.val = committed;
                                    any_changed = true;
                                }
                                *buf = spec.val.to_string();
                                edit_resp.surrender_focus();
                            }
                        } else if edit_resp.lost_focus() {
                            let committed =
                                buf.parse::<i32>().unwrap_or(*spec.val).clamp(min_v, max_v);
                            if committed != *spec.val {
                                *spec.val = committed;
                                any_changed = true;
                            }
                            *buf = spec.val.to_string();
                        } else {
                            let expected = spec.val.to_string();
                            if *buf != expected {
                                *buf = expected;
                            }
                        }

                        // Col 5: 單位欄（固定欄寬置中，杜絕 px / % / 字 寬度差異造成 + 鍵錯位）
                        ui.allocate_ui_with_layout(
                            egui::vec2(unit_w, row_h),
                            egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
                            |ui| {
                                ui.label(egui::RichText::new(unit).size(font_px).strong());
                            },
                        );

                        // Col 6: 增加按鈕 (➕)
                        if ui
                            .add_sized([btn_w, row_h - 2.0 * scale], egui::Button::new("➕"))
                            .on_hover_text(format!("增加 1 {unit} (範圍 {min_v}~{max_v})"))
                            .clicked()
                        {
                            let next_v = (*spec.val + 1).clamp(min_v, max_v);
                            if next_v != *spec.val {
                                *spec.val = next_v;
                                any_changed = true;
                            }
                            text_buffers.insert(id_key.to_string(), spec.val.to_string());
                        }

                        ui.end_row();
                    }
                });
        });

        any_changed
    }

    /// 繪製單列「滑桿 ＋ 可直接點擊鍵盤輸入之獨立數值框 (`TextEdit`) ＋ 微調按鈕 (`-` / `+`)」，
    /// 底層委託 `render_slider_table` 確保與多列對齊表格共享自適應剩餘空間配置。
    fn render_slider_with_numeric_input(
        ui: &mut egui::Ui,
        id_key: &str,
        label: &str,
        val: &mut i32,
        range: std::ops::RangeInclusive<i32>,
        unit: &str,
        scale: f32,
        text_buffers: &mut std::collections::HashMap<String, String>,
    ) -> bool {
        let clean_label = label.trim_end_matches('：').trim_end_matches(':');
        let dummy_palette = SemanticPalette::studio_dark();
        let mut rows = [SliderTableRowSpec {
            id_key,
            label: clean_label,
            val,
            range,
            unit,
        }];
        Self::render_slider_table(
            ui,
            &format!("ruhi_single_slider_grid_{id_key}"),
            &mut rows,
            scale,
            text_buffers,
            false,
            &dummy_palette,
        )
    }

    fn auto_save_settings_quiet(&mut self) {
        self.settings.appearance.zoom_level = ui_scale_to_zoom_level(self.shell.ui_scale);
        self.settings.appearance.theme = self.shell.theme_pref.as_code().to_string();
        ensure_keyboard_modes_consistent(&mut self.settings);
        if save_settings(&self.root_dir, &mut self.settings).is_ok() {
            self.last_config_mtime = std::fs::metadata(self.root_dir.join("config.json"))
                .and_then(|m| m.modified())
                .ok();
        }
    }

    pub fn select_category(&mut self, cat: StudioCategory) {
        if cat == StudioCategory::UserDict && self.user_dict_editing_idx.is_none() {
            self.reload_user_dict_from_disk();
            self.rescan_personal_memory();
        } else if cat == StudioCategory::AiAndPrivacy {
            self.refresh_tailcat_snapshots();
        }
        if cat.is_advanced_group() {
            self.advanced_tree_expanded = true;
        }
        self.current_category = cat;
    }

    fn rescan_personal_memory(&mut self) {
        let cfg = DistillConfig {
            min_hits: self.distill_min_hits.clamp(1, 10),
            min_decayed_strength: (self.distill_min_strength as f64).clamp(1.0, 16.0),
            ..DistillConfig::default()
        };
        self.distill_report = scan_personal_memory(&self.root_dir, &self.data_dir, &cfg);
    }

    fn reload_user_dict_from_disk(&mut self) {
        self.user_dict_doc = load_user_dict(&self.user_dict_path);
        self.user_sem_doc = UserSemProfileFile::load_or_empty(&self.user_sem_path);
        self.user_dict_last_mtime = std::fs::metadata(&self.user_dict_path)
            .and_then(|m| m.modified())
            .ok();
        if let Some(idx) = self.user_dict_editing_idx {
            if idx >= self.user_dict_doc.entries.len() {
                self.user_dict_editing_idx = None;
            }
        }
    }

    fn save_user_dict_with_toast(&mut self, toast_msg: &str) {
        let sem_err = if !self.user_sem_doc.entries.is_empty() || self.user_sem_path.is_file() {
            self.user_sem_doc.save_atomic(&self.user_sem_path).err()
        } else {
            None
        };
        match save_user_dict_atomic(&self.user_dict_path, &self.user_dict_doc) {
            Ok(()) => {
                self.user_dict_doc = load_user_dict(&self.user_dict_path);
                self.user_sem_doc = UserSemProfileFile::load_or_empty(&self.user_sem_path);
                self.user_dict_last_mtime = std::fs::metadata(&self.user_dict_path)
                    .and_then(|m| m.modified())
                    .ok();
                if let Some(e) = sem_err {
                    self.shell.toasts.error(format!(
                        "{toast_msg}（語意圖譜同步警告：{e}）"
                    ));
                } else {
                    self.shell.toasts.success(toast_msg.to_string());
                }
            }
            Err(e) => {
                self.shell.toasts.error(format!("寫入自訂詞庫失敗：{e}"));
            }
        }
    }

    fn begin_editing_user_dict_idx(&mut self, idx: usize) {
        if let Some(entry) = self.user_dict_doc.entries.get(idx) {
            self.user_dict_editing_idx = Some(idx);
            self.user_dict_edit_word = entry.word.clone();
            self.user_dict_edit_bpm = entry.bopomofo.clone();
            self.user_dict_edit_weight = entry.weight.to_string();
            self.user_dict_edit_abbrevs = entry.custom_abbrevs.join(" ");
            self.user_dict_edit_note = entry.note.clone();
            if let Some(sem) = self.user_sem_doc.get(&entry.word, &entry.bopomofo) {
                self.user_dict_edit_sem = UserSemFormState::from_entry(sem);
            } else {
                self.user_dict_edit_sem.clear();
            }
        }
    }

    pub fn focus_user_dict_word(&mut self, word: &str) {
        let target = word.trim();
        if target.is_empty() {
            return;
        }
        self.reload_user_dict_from_disk();
        self.user_dict_focus_word = target.to_string();
        self.user_dict_search = target.to_string();
        if let Some(idx) = self
            .user_dict_doc
            .entries
            .iter()
            .position(|e| e.word == target)
        {
            self.begin_editing_user_dict_idx(idx);
        } else {
            self.user_dict_editing_idx = None;
            self.user_dict_new_word = target.to_string();
        }
    }

    fn refresh_tailcat_snapshots(&mut self) {
        self.tailcat_snapshots_cache = self.sync_client.list_tailcat_snapshots();
    }

    pub fn apply_theme_code(&mut self, code: &str) {
        self.settings.appearance.theme = code.to_string();
        let pref = ThemePreference::from_code(code);
        self.shell.set_theme_preference(pref);
    }

    pub fn save_all(&mut self) {
        self.settings.appearance.sidebar_width = self.shell.sidebar_width.round() as i32;
        self.settings.appearance.zoom_level = ui_scale_to_zoom_level(self.shell.ui_scale);
        self.settings.appearance.theme = self.shell.theme_pref.as_code().to_string();
        ensure_keyboard_modes_consistent(&mut self.settings);
        match save_settings(&self.root_dir, &mut self.settings) {
            Ok(()) => {
                self.shell.save_state();
                self.shell
                    .toasts
                    .success("🎉 設定已成功儲存並即時同步至輸入法組態！");
            }
            Err(e) => {
                self.shell.toasts.error(format!("儲存設定失敗：{e}"));
            }
        }
    }

    pub fn reset_defaults(&mut self) {
        self.settings = RuhiSettings::default();
        self.apply_theme_code("system");
        self.shell.set_ui_scale(1.0);
        self.save_all();
        self.shell.toasts.warning("↺ 已還原出廠預設值並儲存！");
    }

    /// 繪製「🎨 外觀與候選座」四大樹狀子分枝之頂部快速切換導覽列
    fn render_appearance_branch_switcher(&mut self, ui: &mut egui::Ui) {
        let cur_lang = self.effective_ui_lang();
        let active_branch = match self.current_category {
            StudioCategory::Appearance => StudioCategory::AppearanceLang,
            other => other,
        };
        ui.horizontal_wrapped(|ui| {
            for &branch in StudioCategory::APPEARANCE_BRANCHES {
                let is_sel = active_branch == branch;
                let lbl = branch.branch_short_label_i18n(cur_lang);
                if ui
                    .selectable_label(
                        is_sel,
                        egui::RichText::new(lbl)
                            .size(13.0 * self.shell.ui_scale)
                            .strong(),
                    )
                    .clicked()
                {
                    self.appearance_tree_expanded = true;
                    self.current_category = branch;
                }
                ui.add_space(4.0);
            }
        });
        ui.add_space(8.0);
    }

    /// 樹狀分枝一：🌐 介面顯示語系
    fn render_appearance_lang_page(&mut self, ui: &mut egui::Ui) {
        self.render_appearance_branch_switcher(ui);
        let palette = self.shell.palette;

        ui.group(|ui| {
            let ui_lang = self.effective_ui_lang();
            let grp_title = match ui_lang {
                "en-US" => "🌐 Interface Language & Cross-Locale Profile Adaptation",
                "ja-JP" => "🌐 表示言語（UI 言語と導入ロケール連動）",
                "ko-KR" => "🌐 인터페이스 표시 언어 (설치 로케일 자동 연동)",
                _ => "🌐 介面顯示語系（穿透各安裝語系自動適配）",
            };
            ui.heading(grp_title);
            ui.add_space(6.0);
            let mut lang_changed = false;
            for (code, label) in [
                (
                    "auto",
                    "自動跟隨安裝語系／系統語系 (Auto: Follow Active Language Profile / OS)",
                ),
                ("zh-TW", "繁體中文（台灣 · Traditional Chinese）"),
                ("en-US", "English（英文／泛歐語系介面 · Pan-European UI）"),
                ("ja-JP", "日本語（日文介面 · Japanese UI）"),
                ("ko-KR", "한국어（韓文介面 · Korean UI）"),
            ] {
                if ui
                    .radio_value(
                        &mut self.settings.appearance.ui_lang,
                        code.to_string(),
                        label,
                    )
                    .changed()
                {
                    lang_changed = true;
                }
            }
            if lang_changed {
                self.cli_lang_override = None;
                let eff = self.effective_ui_lang();
                self.shell.set_language(Self::to_shell_i18n_lang(eff));
                self.auto_save_settings_quiet();
            }
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(
                    "說明：選擇「自動跟隨」時，當您在 Windows 切換至繁體中文、日文、韓文或英文輸入法設定檔，介面與狀態膠囊將自動切換對應語系。",
                )
                .color(palette.fg_muted.to_egui()),
            );
        });
    }

    /// 樹狀分枝二：🖥️ 輸入操作模式（微軟新注音 vs 如喜輸入座）
    fn render_appearance_input_mode_page(&mut self, ui: &mut egui::Ui) {
        self.render_appearance_branch_switcher(ui);
        let palette = self.shell.palette;

        ui.group(|ui| {
            ui.heading("🖥️ 輸入操作模式（微軟新注音 vs 如喜輸入座）");
            ui.add_space(6.0);

            let mut changed = false;
            if two_tier_radio(
                ui,
                &mut self.settings.appearance.input_display_mode,
                "smart_auto".to_string(),
                "自動判斷 APP 切換最佳輸入模式（預設推薦）",
                "日常軟體（記事本、瀏覽器、通訊軟體）優先使用獨立如喜輸入座；遇專業排版軟體（LibreOffice Writer 等）或傳統主控台 (CMD) 時，自動無感切換為微軟新注音模式，兼顧美觀與極致相容！",
                &palette,
            ) {
                changed = true;
            }
            ui.add_space(4.0);

            if two_tier_radio(
                ui,
                &mut self.settings.appearance.input_display_mode,
                "floating_follow".to_string(),
                "如喜輸入座：游標跟隨（自然經典風格・ㄅ）",
                "所有應用程式皆以獨立懸浮輸入座緊隨游標下方；若遇到未向系統回報空行幾何資訊之跨平台排版軟體，可能出現空行位置落後現象。",
                &palette,
            ) {
                changed = true;
            }
            ui.add_space(4.0);

            if two_tier_radio(
                ui,
                &mut self.settings.appearance.input_display_mode,
                "floating_fixed".to_string(),
                "如喜輸入座：螢幕固定（自然經典風格・ㄆ）",
                "輸入座保持在固定螢幕座標，使用者可隨時用滑鼠自由拖曳至螢幕任意最佳位置，完全不受任何 APP 游標更新異常影響。",
                &palette,
            ) {
                changed = true;
            }
            ui.add_space(4.0);

            if two_tier_radio(
                ui,
                &mut self.settings.appearance.input_display_mode,
                "inline_underline".to_string(),
                "微軟新注音游標跟隨模式（極致相容）",
                "100% 遵從 Windows TSF 原生行內組字規範，直接於目標視窗之文字輸入游標處繪製底線與拼弦，選字時彈出微軟新注音風格輕巧候選浮窗，相容性最高、排版工作首選。",
                &palette,
            ) {
                changed = true;
            }

            if changed {
                self.auto_save_settings_quiet();
            }
        });

        ui.add_space(12.0);
        ui.group(|ui| {
            ui.heading("↕ 拖曳輸入座底部時的行為");
            ui.add_space(6.0);

            let mut drag_changed = false;
            if two_tier_radio(
                ui,
                &mut self.settings.appearance.desk_drag_behavior,
                "temp_nudge".to_string(),
                "當次組字暫時移開（預設推薦）",
                "在自動判斷或游標跟隨（ㄅ）模式下拖曳輸入座底部，僅於當次組字期間暫時避開遮擋；送出、取消或切換視窗後自動恢復跟隨游標。切換至螢幕固定（ㄆ）模式時則永久記住拖曳座標。",
                &palette,
            ) {
                drag_changed = true;
            }
            ui.add_space(4.0);

            if two_tier_radio(
                ui,
                &mut self.settings.appearance.desk_drag_behavior,
                "switch_to_fixed".to_string(),
                "拖曳後自動切換為螢幕固定（ㄆ模式）",
                "在懸浮輸入座模式下只要拖曳底部移動位置，即自動記住新座標並將上方「輸入操作模式」同步切換為「螢幕固定（ㄆ模式）」儲存；欲恢復游標跟隨時再回到本頁切回預設或ㄅ模式即可。",
                &palette,
            ) {
                drag_changed = true;
            }

            if drag_changed {
                self.auto_save_settings_quiet();
            }
        });
    }

    /// 樹狀分枝三：📐 候選座排列與字體尺寸（採用 7 欄對齊 Table 與統一自適應寬度滑桿）
    fn render_appearance_candidate_desk_page(&mut self, ui: &mut egui::Ui) {
        self.render_appearance_branch_switcher(ui);
        let palette = self.shell.palette;

        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            ui.set_max_width(ui.available_width());
            ui.heading("📐 候選窗排列方向");
            ui.add_space(6.0);

            let mut orient_changed = false;
            if ui
                .radio_value(
                    &mut self.settings.appearance.orientation,
                    "horizontal".to_string(),
                    "橫向流式排列（預設推薦，視線左右平移最自然）",
                )
                .changed()
            {
                orient_changed = true;
            }
            if ui
                .radio_value(
                    &mut self.settings.appearance.orientation,
                    "vertical".to_string(),
                    "直向傳統排列（經典直書自上而下列出）",
                )
                .changed()
            {
                orient_changed = true;
            }
            if orient_changed {
                self.auto_save_settings_quiet();
            }
        });

        ui.add_space(10.0);

        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            ui.set_max_width(ui.available_width());
            ui.heading("↕ 選字候選排序優先順序（按 ↓ 鍵）");
            ui.add_space(6.0);

            let mut prio = ruhi_settings::config_sync::normalize_candidate_priority(
                &self.settings.keyboard.candidate_priority,
            );
            let mut prio_changed = false;
            if two_tier_radio(
                ui,
                &mut prio,
                "frequency".to_string(),
                "頻率與近期慣用優先（預設・類 Gboard）",
                "不硬分單字與多字詞，依尺度校準詞頻排序；近期選用過的同音字詞自動往前排。",
                &palette,
            ) {
                prio_changed = true;
            }
            if two_tier_radio(
                ui,
                &mut prio,
                "word_first".to_string(),
                "同音詞優先（經典整詞選取）",
                "一律先列多字同音詞，後面再接單字；同組內仍支援近期選用往前排。",
                &palette,
            ) {
                prio_changed = true;
            }
            if two_tier_radio(
                ui,
                &mut prio,
                "char_first".to_string(),
                "同音字優先（搭配整句聯動重估）",
                "一律先列游標處單字同音字，改字後由語意引擎自動聯動修正後續字詞；後面再接多字詞。",
                &palette,
            ) {
                prio_changed = true;
            }
            if prio_changed {
                self.settings.keyboard.candidate_priority = prio;
                self.auto_save_settings_quiet();
            }
        });

        ui.add_space(10.0);

        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            ui.set_max_width(ui.available_width());
            ui.heading("📏 字體尺寸、不透明度與單行容量（對齊表格・自適應等寬滑桿）");
            ui.add_space(8.0);

            let scale = self.shell.ui_scale;
            let mut rows = [
                SliderTableRowSpec {
                    id_key: "font_size",
                    label: "輸入座字體大小",
                    val: &mut self.settings.appearance.font_size,
                    range: 16..=96,
                    unit: "px",
                },
                SliderTableRowSpec {
                    id_key: "candidate_font_size",
                    label: "候選字體大小",
                    val: &mut self.settings.appearance.candidate_font_size,
                    range: 14..=72,
                    unit: "px",
                },
                SliderTableRowSpec {
                    id_key: "desk_opacity",
                    label: "輸入座不透明度",
                    val: &mut self.settings.appearance.desk_opacity,
                    range: 20..=100,
                    unit: "%",
                },
                SliderTableRowSpec {
                    id_key: "max_composition_chars",
                    label: "輸入座單行最大字數",
                    val: &mut self.settings.appearance.max_composition_chars,
                    range: 8..=80,
                    unit: "字",
                },
            ];

            let slider_changed = Self::render_slider_table(
                ui,
                "ruhi_appearance_desk_sliders_table",
                &mut rows,
                scale,
                &mut self.slider_text_buffers,
                true,
                &palette,
            );

            if slider_changed {
                self.auto_save_settings_quiet();
            }

            ui.add_space(8.0);
            ui.label(
                egui::RichText::new(
                    "註：右側數值框可直接點擊輸入數字（按 Enter 確認），亦可拖曳滑桿或直接於輸入座 UI 點擊「調校 ▾」即時同步調整。",
                )
                .color(palette.fg_muted.to_egui()),
            );
        });
    }

    /// 樹狀分枝四：🎭 色彩主題與狀態指示
    fn render_appearance_theme_capsule_page(&mut self, ui: &mut egui::Ui) {
        self.render_appearance_branch_switcher(ui);
        let palette = self.shell.palette;

        ui.group(|ui| {
            ui.heading("🎭 色彩主題（即時零延遲換膚）");
            ui.add_space(6.0);

            let mut theme_str = self.settings.appearance.theme.clone();
            let mut changed = false;

            if two_tier_radio(
                ui,
                &mut theme_str,
                "system".to_string(),
                "跟隨 Windows 系統（自動即時匹配深淺色與系統個人化強調色）",
                "當 Windows 系統切換深淺色時，設定中心與輸入座自動無感同步換膚。",
                &palette,
            ) {
                changed = true;
            }
            if two_tier_radio(
                ui,
                &mut theme_str,
                "dark".to_string(),
                "極致深色 (Dark)",
                "採用深邃炭灰基底與 Windows DWM 沉浸式暗黑標題列，適合長時間專注打字。",
                &palette,
            ) {
                changed = true;
            }
            if two_tier_radio(
                ui,
                &mut theme_str,
                "light".to_string(),
                "宣紙淺色 (Light)",
                "採用溫潤宣紙米白基底，在明亮環境下維持清晰柔和的閱讀體驗。",
                &palette,
            ) {
                changed = true;
            }
            if changed {
                self.apply_theme_code(&theme_str);
                self.auto_save_settings_quiet();
            }
        });

        ui.add_space(10.0);

        ui.group(|ui| {
            ui.heading("💊 送出字串後狀態指示行為");
            ui.add_space(6.0);

            let mut cap_changed = false;
            if ui
                .radio_value(
                    &mut self.settings.appearance.capsule_mode,
                    "mini_capsule".to_string(),
                    "縮為常駐迷你狀態膠囊（隨時可點齒輪 ⚙ 開啟設定，狀態清晰）",
                )
                .changed()
            {
                cap_changed = true;
            }
            if ui
                .radio_value(
                    &mut self.settings.appearance.capsule_mode,
                    "auto_hide".to_string(),
                    "完全隱藏輸入座（純淨極簡模式，由工作列系統匣圖示指示狀態）",
                )
                .changed()
            {
                cap_changed = true;
            }
            if cap_changed {
                self.auto_save_settings_quiet();
            }
        });
    }

    /// 將輸入模式代碼轉為友善顯示名稱
    fn mode_code_display_name(code: &str) -> &'static str {
        match code {
            "auto" | "universal" | "smart" | "gold_auto" => "✨ 通用自動辨識",
            "user_abbrev" | "abbrev" | "user_dict" => "🔖 自訂詞庫（頭碼／自訂縮略碼）",
            "punct" | "symbol" | "tilde" | "fullwidth" | "none" => "〰 直出全形波浪號「～」",
            other => find_mode_descriptor(other)
                .map(|desc| desc.display_name)
                .unwrap_or("自訂模式"),
        }
    }

    /// 繪製「⌨ 鍵盤配置與常用鍵」四大樹狀子分枝之頂部快速切換導覽列與即時掛載狀態摘要
    fn render_keyboard_branch_switcher(&mut self, ui: &mut egui::Ui) {
        let cur_lang = self.effective_ui_lang();
        let scale = self.shell.ui_scale;
        let palette = self.shell.palette;
        let active_branch = match self.current_category {
            StudioCategory::KeyboardLayout => StudioCategory::KeyboardCjkPhonetic,
            other => other,
        };
        let in_adv_kb = matches!(
            active_branch,
            StudioCategory::KeyboardCjkShape | StudioCategory::KeyboardJkEurasian
        );
        ui.horizontal_wrapped(|ui| {
            let branches: &[StudioCategory] = if in_adv_kb {
                &[
                    StudioCategory::KeyboardCjkShape,
                    StudioCategory::KeyboardJkEurasian,
                ]
            } else {
                StudioCategory::KEYBOARD_BASIC_BRANCHES
            };
            for &branch in branches {
                let is_sel = active_branch == branch;
                let lbl = branch.branch_short_label_i18n(cur_lang);
                if ui
                    .selectable_label(
                        is_sel,
                        egui::RichText::new(lbl).size(13.0 * scale).strong(),
                    )
                    .clicked()
                {
                    if branch.is_advanced_group() {
                        self.advanced_tree_expanded = true;
                    } else {
                        self.keyboard_tree_expanded = true;
                    }
                    self.current_category = branch;
                }
                ui.add_space(4.0);
            }
            ui.add_space(6.0);
            if in_adv_kb {
                if ui
                    .button(egui::RichText::new("◂ 返回常用鍵盤").size(12.2 * scale))
                    .clicked()
                {
                    self.keyboard_tree_expanded = true;
                    self.current_category = StudioCategory::KeyboardCjkPhonetic;
                }
            } else if ui
                .button(egui::RichText::new("⚙ 進階字形／多語 ▸").size(12.2 * scale))
                .clicked()
            {
                self.advanced_tree_expanded = true;
                self.current_category = StudioCategory::KeyboardCjkShape;
            }
        });
        ui.add_space(6.0);

        // 頂部即時狀態與一鍵切換控制條：支援直接下拉切換或單擊徽章切換當前預設輸入法（含龍龕形音 4 碼）
        egui::Frame::NONE
            .fill(palette.bg_surface.to_egui())
            .stroke(egui::Stroke::new(1.0_f32, palette.border.to_egui()))
            .corner_radius(egui::CornerRadius::same(6))
            .inner_margin(egui::Margin::symmetric(
                (10.0 * scale).round() as i8,
                (6.0 * scale).round() as i8,
            ))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                let mut quick_mode_changed = false;
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new("🎯 當前使用輸入法：")
                            .size(12.8 * scale)
                            .strong()
                            .color(palette.accent.to_egui()),
                    );
                    let cur_def_name = Self::mode_code_display_name(&self.settings.keyboard.layout);
                    egui::ComboBox::from_id_salt("ruhi_kb_branch_top_mode_combo")
                        .selected_text(
                            egui::RichText::new(cur_def_name)
                                .size(12.8 * scale)
                                .strong(),
                        )
                        .width(210.0 * scale)
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_value(
                                    &mut self.settings.keyboard.layout,
                                    "auto".to_string(),
                                    "✨ 通用自動辨識",
                                )
                                .changed()
                            {
                                quick_mode_changed = true;
                            }
                            for desc in ALL_MODES.iter().filter(|d| d.id != "auto") {
                                if ui
                                    .selectable_value(
                                        &mut self.settings.keyboard.layout,
                                        desc.id.to_string(),
                                        desc.display_name,
                                    )
                                    .changed()
                                {
                                    quick_mode_changed = true;
                                }
                            }
                        });

                    ui.add_space(6.0 * scale);
                    let cur_mode_id = find_mode_descriptor(&self.settings.keyboard.layout)
                        .map(|d| d.id.to_string())
                        .unwrap_or_else(|| self.settings.keyboard.layout.clone());
                    let is_auto_cur = cur_mode_id == "auto";
                    if ui
                        .selectable_label(
                            is_auto_cur,
                            egui::RichText::new("✨ 通用自動辨識")
                                .size(11.8 * scale)
                                .strong(),
                        )
                        .on_hover_text("一鍵切換為 GOLD 通用自動辨識（免切模式直接盲打中／英／日）")
                        .clicked()
                        && !is_auto_cur
                    {
                        self.settings.keyboard.layout = "auto".to_string();
                        quick_mode_changed = true;
                    }
                    for desc in ALL_MODES.iter().filter(|d| d.id != "auto") {
                        let is_cur = cur_mode_id == desc.id;
                        if ui
                            .selectable_label(
                                is_cur,
                                egui::RichText::new(desc.display_name)
                                    .size(11.8 * scale)
                                    .strong(),
                            )
                            .on_hover_text(format!(
                                "一鍵切換當前輸入法為：{}",
                                desc.display_name
                            ))
                            .clicked()
                            && !is_cur
                        {
                            self.settings.keyboard.layout = desc.id.to_string();
                            quick_mode_changed = true;
                        }
                    }
                });
                if quick_mode_changed {
                    self.auto_save_settings_quiet();
                }

                ui.add_space(3.0 * scale);
                ui.horizontal_wrapped(|ui| {
                    let cycle_names: Vec<&str> = self
                        .settings
                        .keyboard
                        .enabled_keyboard_modes
                        .iter()
                        .map(|m| Self::mode_code_display_name(m))
                        .collect();
                    let cycle_str = if cycle_names.is_empty() {
                        "（僅預設）".to_string()
                    } else {
                        cycle_names.join(" ➔ ")
                    };
                    ui.label(
                        egui::RichText::new(format!(
                            "🔄 快速切換迴圈 (Ctrl/Shift+CapsLock)：{cycle_str} ｜ 臨時單字/詞 (`)：{} ｜ 雙向切換 (~)：{}",
                            Self::mode_code_display_name(&self.settings.keyboard.backtick_inline_mode),
                            Self::mode_code_display_name(&self.settings.keyboard.tilde_toggle_mode),
                        ))
                        .size(11.8 * scale)
                        .color(palette.fg_muted.to_egui()),
                    );
                });
            });
        ui.add_space(8.0);
    }

    /// 繪製歐亞語系全譜樹中之單一輸入法節點（已實作節點直接接上「設為預設」與「納入快速切換迴圈」；未實作節點顯示預留槽位）
    fn render_spectrum_method_node(
        &mut self,
        ui: &mut egui::Ui,
        mode_code: Option<&str>,
        title: &str,
        family_badge: &str,
        desc: &str,
    ) {
        let scale = self.shell.ui_scale;
        let palette = self.shell.palette;
        let is_default = mode_code
            .map(|c| self.settings.keyboard.layout == c)
            .unwrap_or(false);

        let border_col = if is_default {
            palette.accent.to_egui()
        } else {
            palette.border.to_egui()
        };

        egui::Frame::NONE
            .fill(palette.bg_surface.to_egui())
            .stroke(egui::Stroke::new(
                if is_default { 1.5_f32 } else { 1.0_f32 },
                border_col,
            ))
            .corner_radius(egui::CornerRadius::same(6))
            .inner_margin(egui::Margin::symmetric(
                (10.0 * scale).round() as i8,
                (8.0 * scale).round() as i8,
            ))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                match mode_code {
                    Some(code) => {
                        let mut changed = false;
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                egui::RichText::new("✅ 已實作掛載")
                                    .size(11.5 * scale)
                                    .strong()
                                    .color(palette.accent.to_egui()),
                            );
                            ui.label(
                                egui::RichText::new(format!("［{family_badge}］"))
                                    .size(11.5 * scale)
                                    .color(palette.fg_muted.to_egui()),
                            );
                            ui.label(
                                egui::RichText::new(title)
                                    .size(14.0 * scale)
                                    .strong()
                                    .color(palette.fg_bright.to_egui()),
                            );
                        });
                        ui.add_space(3.0);
                        ui.label(
                            egui::RichText::new(desc)
                                .size(12.0 * scale)
                                .color(palette.fg_muted.to_egui()),
                        );
                        ui.add_space(5.0);
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .radio_value(
                                    &mut self.settings.keyboard.layout,
                                    code.to_string(),
                                    egui::RichText::new("🔘 設為當前預設輸入法")
                                        .size(12.5 * scale)
                                        .strong(),
                                )
                                .changed()
                            {
                                changed = true;
                            }
                            ui.add_space(14.0 * scale);
                            let enabled_count = self.settings.keyboard.enabled_keyboard_modes.len();
                            let mut in_cycle = self
                                .settings
                                .keyboard
                                .enabled_keyboard_modes
                                .iter()
                                .any(|m| m == code);
                            let can_toggle = !in_cycle || enabled_count > 1;
                            if ui
                                .add_enabled(
                                    can_toggle,
                                    egui::Checkbox::new(
                                        &mut in_cycle,
                                        egui::RichText::new(
                                            "☑ 掛載並納入快速切換迴圈 (Ctrl/Shift+CapsLock)",
                                        )
                                        .size(12.5 * scale),
                                    ),
                                )
                                .on_disabled_hover_text("至少須保留 1 種已掛載之鍵盤模式；若欲改用其他模式，請先勾選或點擊「僅單獨掛載此模式」。")
                                .changed()
                            {
                                if in_cycle {
                                    if !self
                                        .settings
                                        .keyboard
                                        .enabled_keyboard_modes
                                        .iter()
                                        .any(|m| m == code)
                                    {
                                        self.settings
                                            .keyboard
                                            .enabled_keyboard_modes
                                            .push(code.to_string());
                                    }
                                    ensure_keyboard_modes_consistent(&mut self.settings);
                                } else {
                                    let _ = unmount_keyboard_mode(&mut self.settings, code);
                                }
                                changed = true;
                            }
                            ui.add_space(10.0 * scale);
                            let is_sole_mode = enabled_count == 1
                                && self
                                    .settings
                                    .keyboard
                                    .enabled_keyboard_modes
                                    .first()
                                    .map(|m| m == code)
                                    .unwrap_or(false);
                            if ui
                                .add_enabled(
                                    !is_sole_mode,
                                    egui::Button::new(if is_sole_mode {
                                        "🎯 目前為唯一單獨掛載模式"
                                    } else {
                                        "🎯 僅單獨掛載此模式"
                                    }),
                                )
                                .on_hover_text("卸載其他所有模式（含許氏注音），僅保留此單一鍵盤模式運作")
                                .clicked()
                            {
                                mount_single_keyboard_mode_only(&mut self.settings, code);
                                changed = true;
                            }
                        });
                        if changed {
                            self.auto_save_settings_quiet();
                        }
                    }
                    None => {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                egui::RichText::new("🔌 預留槽位・待掛載")
                                    .size(11.5 * scale)
                                    .color(palette.fg_muted.to_egui()),
                            );
                            ui.label(
                                egui::RichText::new(format!("［{family_badge}］"))
                                    .size(11.5 * scale)
                                    .color(palette.fg_muted.to_egui()),
                            );
                            ui.label(
                                egui::RichText::new(title)
                                    .size(13.5 * scale)
                                    .strong()
                                    .color(palette.fg_main.to_egui()),
                            );
                        });
                        ui.add_space(2.0);
                        ui.label(
                            egui::RichText::new(desc)
                                .size(11.8 * scale)
                                .color(palette.fg_muted.to_egui()),
                        );
                    }
                }
            });
    }

    /// 鍵盤樹狀分枝一：🌏 CJK ▸ 🇹🇼 漢語(C)：音韻注音系
    fn render_keyboard_cjk_phonetic_page(&mut self, ui: &mut egui::Ui) {
        self.render_keyboard_branch_switcher(ui);
        let palette = self.shell.palette;
        let scale = self.shell.ui_scale;

        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            ui.heading("🔊 常用中文注音與通用混打");
            ui.add_space(6.0);

            ui.horizontal_wrapped(|ui| {
                if ui
                    .checkbox(
                        &mut self.settings.keyboard.enable_mixed_english,
                        egui::RichText::new("🔤 啟用中英混打（快速開關）")
                            .size(13.5 * scale)
                            .strong(),
                    )
                    .changed()
                {
                    self.auto_save_settings_quiet();
                }
                ui.add_space(8.0);
                if ui
                    .small_button("細部混打規則 ▸")
                    .on_hover_text("開啟「進階與專家設定 ▸ 歐亞混打細部仲裁」調整連字門檻與仲裁策略")
                    .clicked()
                {
                    self.select_category(StudioCategory::MixedEnglish);
                }
            });
            ui.add_space(6.0);

            self.render_spectrum_method_node(
                ui,
                Some("auto"),
                "✨ 通用自動辨識（Universal Auto-Detect · 通）",
                "GOLD 全語言智慧仲裁",
                "免切模式、免調設定，直接盲打自動辨識繁中許氏（支援漏按聲調）、標準大千、日文羅馬字與英文混打（如 this is a book、來試試看 gold 語言金語言、jn txl uljjhxajcelcxrxjfyf）。",
            );

            ui.add_space(6.0);
            self.render_spectrum_method_node(
                ui,
                Some("hsu"),
                "許氏雙拼注音（Hsu Bopomofo · 許）",
                "CJK ▸ C ▸ 音韻雙拼",
                "依聲韻出現頻率與手指人體工學配置於 26 字母鍵，盲打節奏最流暢，支援 Caps Lock 單鍵英數對切與 Q 鍵候選快切。",
            );

            // 許氏與學習輔助進階微調（預設摺疊，維持日常介面清爽）
            ui.add_space(6.0);
            egui::CollapsingHeader::new(
                egui::RichText::new("⚙ 許氏與學習輔助進階微調（Q 鍵輪換上限 / 反查教練）")
                    .size(13.0 * scale)
                    .strong(),
            )
            .default_open(false)
            .show(ui, |ui| {
                ui.add_space(4.0);
                ui.group(|ui| {
                    ui.set_min_width(ui.available_width());
                    if Self::render_slider_with_numeric_input(
                        ui,
                        "q_cycle_max",
                        "Q 鍵快速候選輪換次數上限",
                        &mut self.settings.keyboard.q_cycle_max,
                        1..=8,
                        "次",
                        scale,
                        &mut self.slider_text_buffers,
                    ) {
                        self.auto_save_settings_quiet();
                    }
                    ui.label(
                        egui::RichText::new(
                            "說明：在許氏鍵盤中，單擊 Q 鍵可在首選詞與次選詞間快速切換，連續按滿指定次數自動展開完整選字座。",
                        )
                        .size(11.8 * scale)
                        .color(palette.fg_muted.to_egui()),
                    );
                });
                ui.add_space(6.0);
                self.render_universal_reverse_coach_panel(ui);
            });

            ui.add_space(8.0);
            self.render_spectrum_method_node(
                ui,
                Some("longkan"),
                "龍龕形音輸入法（Longkan Morpho-Phonetic 4-Code · 龍）",
                "CJK ▸ C ▸ 整合創新：形音雙拼＋象形＋部件×數字 4 碼",
                "龍龕以形聲結構（形符＋聲符讀音）為核心，相容注音雙拼與漢語拼音，免切換模式即可以部件讀音組字，並提供輸入座內的事後部件融合（技術公開文件：DOI 10.5281/zenodo.23751480；經 scripts/longkan_stats.py 實測：356,536 筆碼表、187,997 組編碼、13,000 單字、42,002 多字詞、單字熵 16.38 bits）：原生相容「部首／部件讀音雙拼（如鋪=金km+甫fu➔kmfu／許氏jnfx、龕=合he+龍lo➔helo）」、「英文字母視覺象形＋聲符＋聲調補碼（如中=oi、品=ooo、肴=乂x+有eo➔xeo/xeo2）」與「部件×數字（如區=cko3、品=ko3、森=mu3、協=tli3、蕊=wsm3）」。",
            );

            ui.add_space(8.0);
            self.render_spectrum_method_node(
                ui,
                Some("standard"),
                "標準大千注音（Standard Daikien · 注）",
                "CJK ▸ C ▸ 傳統標準",
                "台灣通行最廣之 41 鍵標準大千注音排列，零學習門檻，支援 41 鍵音位正交之「歐亞智慧混打」並完整共享如喜八大語法引擎。",
            );

            ui.add_space(8.0);
            self.render_spectrum_method_node(
                ui,
                Some("et26"),
                "倚天 26 鍵注音（ETen 26-Key · 倚）",
                "CJK ▸ C ▸ 26 鍵注音",
                "經典倚天 26 鍵英文字母鍵位映射，將聲母與韻母收斂於三排字母區，減輕小指與數字列負擔。",
            );

            ui.add_space(8.0);
            self.render_spectrum_method_node(
                ui,
                Some("pinyin"),
                "漢語／通用拼音（Hanyu / Tongyong Pinyin · 拼）",
                "CJK ▸ C ▸ 雙拼無縫相容",
                "原生相容漢語拼音與通用拼音雙軌混打（如 zhongwen／jhongwun、si／ci 語境消歧），免切換直接共用如喜 Viterbi／C6 語意構式引擎，並支援隔音符 (') 與選填聲調濾波。",
            );

            ui.add_space(10.0);
            egui::CollapsingHeader::new(
                egui::RichText::new("🔌 漢語音韻分支預留槽位（歐亞全譜系樹・實作後直接掛載）")
                    .size(13.0 * scale)
                    .strong(),
            )
            .default_open(false)
            .show(ui, |ui| {
                ui.add_space(4.0);
                self.render_spectrum_method_node(
                    ui,
                    None,
                    "台灣閩南語台羅／白話字音韻輸入 (Taigi Tâi-lô / Pe̍h-ōe-jī)",
                    "CJK ▸ C ▸ 台語音韻預留槽",
                    "預留八聲調與鼻化元音拼讀介面，結合既有跨語言 ê/kah 結構助詞分野律輸出教育部推薦台灣閩南語漢字與羅馬字。",
                );
                ui.add_space(6.0);
                self.render_spectrum_method_node(
                    ui,
                    None,
                    "台灣客語拼音／粵語粵拼輸入 (Hakka Pinyin / Cantonese Jyutping)",
                    "CJK ▸ C ▸ 客粵音韻預留槽",
                    "預留客語四縣／海陸腔拼音與香港語言學學會粵拼 (LSHK Jyutping) 音韻映射槽位。",
                );
            });
        });
    }

    /// 鍵盤樹狀分枝二：🌏 CJK ▸ 🇹🇼 漢語(C)：字形與數位碼
    fn render_keyboard_cjk_shape_page(&mut self, ui: &mut egui::Ui) {
        self.render_keyboard_branch_switcher(ui);
        let scale = self.shell.ui_scale;

        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            ui.heading("🌏 東亞漢字文化圈 (CJK) ▸ 🇹🇼 漢語支 (C) ▸ ❖ 字形拆碼與數位檢字系 (Structural, Morpho-Phonetic & Numeric)");
            ui.add_space(6.0);

            self.render_spectrum_method_node(
                ui,
                Some("longkan"),
                "龍龕形音輸入法（Longkan Morpho-Phonetic 4-Code · 龍）",
                "CJK ▸ C ▸ 整合創新：形音雙拼＋象形＋部件×數字 4 碼",
                "龍龕以形聲結構（形符＋聲符讀音）為核心，相容注音雙拼與漢語拼音，免切換模式即可以部件讀音組字，並提供輸入座內的事後部件融合（技術公開文件：DOI 10.5281/zenodo.23751480；經 scripts/longkan_stats.py 實測：356,536 筆碼表、187,997 組編碼、13,000 單字、42,002 多字詞、單字熵 16.38 bits）：原生相容「部首／部件讀音雙拼（如鋪=金km+甫fu➔kmfu／許氏jnfx、龕=合he+龍lo➔helo）」、「英文字母視覺象形＋聲符＋聲調補碼（如中=oi、品=ooo、肴=乂x+有eo➔xeo/xeo2）」與「部件×數字（如區=cko3、品=ko3、森=mu3、協=tli3、蕊=wsm3）」。",
            );

            ui.add_space(8.0);
            self.render_spectrum_method_node(
                ui,
                Some("array30"),
                "行列 30 輸入法（Array 30 · 行）",
                "CJK ▸ C ▸ 筆形座標字根",
                "以 0~9 十種基本筆形搭配首尾座標定位於 30 鍵，內建一二級簡碼、?/* 萬用字元查詢與 W 鍵十類符號表。",
            );

            ui.add_space(8.0);
            self.render_spectrum_method_node(
                ui,
                Some("cangjie"),
                "倉頡輸入法（Cangjie · 倉）",
                "CJK ▸ C ▸ 哲理字形拆碼",
                "經典哲理筆畫輔助字形拆碼，支援 Z 鍵萬用字元查詢，重碼率極低、適合高速古籍與專業文獻錄入。",
            );

            ui.add_space(8.0);
            self.render_spectrum_method_node(
                ui,
                Some("four_corner"),
                "智慧型四角號碼（Four-Corner 4×5 Numpad · 四）",
                "CJK ▸ C ▸ 4×5 數位小鍵盤",
                "王雲五四角號碼數位化演進版：專為右側 4×5 數字小鍵盤單手盲打設計，支援「-」詞彙前導（二字 4 碼 -1,2+1,2 ／ 三字以上 -1,3[1×n]2,4）、正異體字形共享與「*」萬用字元查詢。",
            );

            // 四角號碼專屬子設定（4×5 小鍵盤外圍符號鍵行為）
            ui.horizontal(|ui| {
                ui.add_space(18.0 * scale);
                ui.vertical(|ui| {
                    ui.add_space(6.0);
                    ui.group(|ui| {
                        ui.set_min_width(ui.available_width());
                        ui.label(
                            egui::RichText::new(
                                "↳ 智慧型四角號碼（4×5 數字小鍵盤）外圍符號鍵行為：",
                            )
                            .size(13.0 * scale)
                            .strong(),
                        );
                        ui.add_space(4.0);
                        let mut fc_changed = false;
                        if ui
                            .radio_value(
                                &mut self.settings.keyboard.four_corner_keymap,
                                "blind_closed_loop".to_string(),
                                "小鍵盤全盲打端到端流程（預設推薦：- 詞前導／上頁、+ 字詞分隔／下頁、/ 字詞選單、1~0 快選、. 30 標點選單、* 萬用字元、Enter 整句完稿）",
                            )
                            .changed()
                        {
                            fc_changed = true;
                        }
                        if ui
                            .radio_value(
                                &mut self.settings.keyboard.four_corner_keymap,
                                "direct_punct".to_string(),
                                "小鍵盤直出標點模式（+ 確認首選、* 直出「。」、/ 直出「，」、- 直出「？」、. 觸發選字／萬用字元）",
                            )
                            .changed()
                        {
                            fc_changed = true;
                        }
                        if fc_changed {
                            self.auto_save_settings_quiet();
                        }
                    });
                });
            });

            ui.add_space(8.0);
            self.render_universal_reverse_coach_panel(ui);

            ui.add_space(10.0);
            egui::CollapsingHeader::new(
                egui::RichText::new("🔌 漢語字形拆碼分支預留槽位（歐亞全譜系樹・實作後直接掛載）")
                    .size(13.0 * scale)
                    .strong(),
            )
            .default_open(false)
            .show(ui, |ui| {
                ui.add_space(4.0);
                self.render_spectrum_method_node(
                    ui,
                    None,
                    "大易輸入法 (Dayi 4-Code / 3-Code)",
                    "CJK ▸ C ▸ 字根拆碼預留槽",
                    "預留 40 鍵大易字根與三碼／四碼簡碼拆解表槽位。",
                );
                ui.add_space(6.0);
                self.render_spectrum_method_node(
                    ui,
                    None,
                    "五筆畫／部件結構數位檢字 (5-Stroke & Component Lookup)",
                    "CJK ▸ C ▸ 筆順數位預留槽",
                    "預留「橫、豎、撇、點、折」五基本筆順與部件拆解查詢槽位。",
                );
            });
        });
    }

    /// 開啟「跨輸入法互動查碼與拆碼教學工作台」(`docs/ruhi_interactive_workbench.html`)
    fn open_interactive_workbench(&mut self) {
        let mut candidates = vec![
            self.root_dir.join("docs").join("ruhi_interactive_workbench.html"),
            self.root_dir.join("ruhi_interactive_workbench.html"),
            self.root_dir.join("docs").join("four_corner_tutorial_anim.html"),
            self.root_dir.join("four_corner_tutorial_anim.html"),
        ];
        if let Ok(appdata) = std::env::var("APPDATA") {
            let app_docs = PathBuf::from(appdata).join("Ruhi").join("docs");
            candidates.push(app_docs.join("ruhi_interactive_workbench.html"));
            candidates.push(app_docs.join("four_corner_tutorial_anim.html"));
        }
        if let Some(found) = candidates.into_iter().find(|p| p.is_file()) {
            let path_str = found.to_string_lossy().to_string();
            let _ = ruhi_settings::http_client::open_url_or_path(&path_str);
            self.shell.toasts.success(format!(
                "已於瀏覽器開啟跨輸入法互動查碼與教學工作台：{}",
                path_str
            ));
        } else {
            self.shell
                .toasts
                .error("找不到 docs/ruhi_interactive_workbench.html 互動工作台檔案。");
        }
    }

    /// 通用可擴展跨輸入法反查教練與互動拆碼工作台面板
    fn render_universal_reverse_coach_panel(&mut self, ui: &mut egui::Ui) {
        let palette = self.shell.palette;
        let scale = self.shell.ui_scale;

        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new(
                        "🎯 通用跨輸入法反查教練 ＆ 互動拆碼教學工作台 (Universal Cross-IME Reverse-Lookup)",
                    )
                    .size(13.5 * scale)
                    .strong()
                    .color(palette.accent.to_egui()),
                );
                if ui
                    .button(
                        egui::RichText::new("🎬 開啟跨輸入法互動查碼與拆碼教學工作台 (推薦主力工具)")
                            .size(12.5 * scale)
                            .strong(),
                    )
                    .clicked()
                {
                    self.open_interactive_workbench();
                }
            });

            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(
                    "主力推薦：點擊上方按鈕開啟全螢幕視覺化「跨輸入法互動查碼與拆碼教學工作台（docs/ruhi_interactive_workbench.html）」，貼上任何單字或整串句子，即可依所選輸入法純淨檢視或同屏對照 7 大輸入法（龍龕形音 4 碼、智慧四角 4×5、行列 30、倉頡、許氏雙拼、標準大千、倚天 26 鍵）之拆碼步驟、相容碼思考推論與互動動畫，完全不佔用日常打字時的懸浮輸入座空間！",
                )
                .size(11.8 * scale)
                .color(palette.fg_muted.to_egui()),
            );

            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new("↳ 懸浮輸入座底部即時反查提示目標（選用）：")
                        .size(12.5 * scale)
                        .strong(),
                );
                let mut cur_target = if !self.settings.keyboard.reverse_coach_target.is_empty()
                    && self.settings.keyboard.reverse_coach_target != "none"
                {
                    self.settings.keyboard.reverse_coach_target.clone()
                } else if self.settings.keyboard.enable_array30_coach {
                    "array30".to_string()
                } else {
                    "none".to_string()
                };

                let mut changed = false;
                if ui
                    .radio_value(
                        &mut cur_target,
                        "none".to_string(),
                        "關閉（推薦使用互動查碼工作台）",
                    )
                    .changed()
                {
                    changed = true;
                }
                for desc in ALL_MODES
                    .iter()
                    .filter(|d| !matches!(d.id, "japanese" | "korean" | "english" | "auto"))
                {
                    if ui
                        .radio_value(&mut cur_target, desc.id.to_string(), desc.display_name)
                        .changed()
                    {
                        changed = true;
                    }
                }
                if changed {
                    self.settings.keyboard.reverse_coach_target = cur_target.clone();
                    self.settings.keyboard.enable_array30_coach = cur_target == "array30";
                    self.auto_save_settings_quiet();
                }
            });
        });
    }

    /// 鍵盤樹狀分枝三：🌍 日韓(JK)與歐亞全譜系樹狀圖 (Eurasian Full-Spectrum Tree)
    fn render_keyboard_jk_eurasian_page(&mut self, ui: &mut egui::Ui) {
        self.render_keyboard_branch_switcher(ui);
        let palette = self.shell.palette;
        let scale = self.shell.ui_scale;

        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            ui.heading("🌍 歐亞語系全譜巢狀樹狀圖 (Eurasian Full-Spectrum Linguistic Tree)");
            ui.label(
                egui::RichText::new(
                    "架構說明：如喜以統一之有限狀態音韻／字素轉譯器 (FST Transducer) 與 Viterbi 語意拓撲網格為基底，預留歐亞大陸各大語系槽位；已實作之輸入法模組皆直接掛載於對應語系節點上。",
                )
                .size(12.0 * scale)
                .color(palette.fg_muted.to_egui()),
            );
            ui.add_space(8.0);

            // I. 東亞漢字文化圈 (CJK Sphere)
            egui::CollapsingHeader::new(
                egui::RichText::new(
                    "🌏 I. 東亞漢字文化圈 (CJK Sphere — Sinitic, Japonic & Koreanic) ［10 項已掛載］",
                )
                .size(14.0 * scale)
                .strong(),
            )
            .default_open(false)
            .show(ui, |ui| {
                ui.add_space(4.0);
                // C 分支摘要與快速跳轉
                egui::Frame::NONE
                    .fill(palette.bg_surface.to_egui())
                    .stroke(egui::Stroke::new(1.0_f32, palette.border.to_egui()))
                    .corner_radius(egui::CornerRadius::same(6))
                    .inner_margin(egui::Margin::symmetric(
                        (10.0 * scale).round() as i8,
                        (8.0 * scale).round() as i8,
                    ))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                egui::RichText::new(
                                    "🇹🇼 漢語支 (C — Sinitic)：已掛載 8 種輸入法（音韻注音／拼音系 4 種 ＋ 形音／字形數位系 4 種）",
                                )
                                .size(13.0 * scale)
                                .strong(),
                            );
                            if ui.button("🔊 前往漢語(C)：音韻注音系 ▸").clicked() {
                                self.current_category = StudioCategory::KeyboardCjkPhonetic;
                            }
                            if ui.button("❖ 前往漢語(C)：字形與數位碼 ▸").clicked() {
                                self.current_category = StudioCategory::KeyboardCjkShape;
                            }
                        });
                    });

                ui.add_space(6.0);
                self.render_spectrum_method_node(
                    ui,
                    Some("japanese"),
                    "日文羅馬字輸入（Japanese Romaji · 日）",
                    "CJK ▸ J (Japonic) ▸ 羅馬字假名漢字轉換",
                    "支援標準 Hepburn / 訓令式羅馬字拼讀、促音 (っ)・撥音 (ん)・長音即時轉換，以及常用漢字與片假名詞彙選取。",
                );
                ui.add_space(6.0);
                self.render_spectrum_method_node(
                    ui,
                    Some("korean"),
                    "韓文輸入法（Korean · 羅馬拼音 RR ／ 標準兩式 KS X 5002）",
                    "CJK ▸ K (Koreanic) ▸ 諺文音節合成與漢字詞轉換",
                    "同時支援文化觀光部標準羅馬拼音（Revised Romanization）與韓國國家標準 KS X 5002 兩式直打（Dubeolsik），支援連音重組、↓ 漢字詞選取與階段選字記憶。",
                );
                ui.add_space(4.0);
                ui.group(|ui| {
                    ui.set_min_width(ui.available_width());
                    ui.label(
                        egui::RichText::new("↳ 韓文鍵盤配置（Korean Layout）：")
                            .size(13.0 * scale)
                            .strong(),
                    );
                    ui.add_space(4.0);
                    let mut kr_changed = false;
                    if ui
                        .radio_value(
                            &mut self.settings.keyboard.korean_layout,
                            "romaja".to_string(),
                            "文化觀光部羅馬拼音（Revised Romanization，預設：如 hanguk ➔ 한국，↓ 選漢字詞）",
                        )
                        .changed()
                    {
                        kr_changed = true;
                    }
                    if ui
                        .radio_value(
                            &mut self.settings.keyboard.korean_layout,
                            "dubeolsik".to_string(),
                            "韓國國家標準兩式直打（KS X 5002 Dubeolsik / 2-Set：如 gksrnr ➔ 한국，Shift 緊音，↓ 選漢字詞）",
                        )
                        .changed()
                    {
                        kr_changed = true;
                    }
                    if kr_changed {
                        self.auto_save_settings_quiet();
                    }
                });
                ui.add_space(6.0);
                self.render_spectrum_method_node(
                    ui,
                    None,
                    "日文 JIS 假名直打 (JIS Kana Direct)",
                    "CJK ▸ J ▸ 實體鍵位直打預留槽",
                    "預留日文 JIS 48 假名實體鍵位直打映射槽位。",
                );
            });

            ui.add_space(8.0);

            // II. 古印度雅利安與南亞婆羅米文字圈 (Indo-Aryan & Brahmic)
            egui::CollapsingHeader::new(
                egui::RichText::new(
                    "🕉 II. 古印度雅利安與南亞婆羅米文字圈 (Indo-Aryan, Sanskrit/Pali & Brahmic Sphere)",
                )
                .size(14.0 * scale)
                .strong(),
            )
            .default_open(false)
            .show(ui, |ui| {
                ui.add_space(4.0);
                self.render_spectrum_method_node(
                    ui,
                    None,
                    "梵文／巴利語國際轉寫羅馬化 (Sanskrit / Pali IAST & ISO-15919)",
                    "Indo-European ▸ Indo-Aryan ▸ IAST 學術轉寫預留槽",
                    "預留長短母音 (ā/ī/ū/ṛ/ṝ/ḷ)、捲舌音 (ṭ/ḍ/ṇ/ṣ)、顎音 (ś/ñ)、隨韻 (ṃ) 與止韻 (ḥ) 組合鍵映射，供佛學、哲學與印度學文獻精確輸入。",
                );
                ui.add_space(6.0);
                self.render_spectrum_method_node(
                    ui,
                    None,
                    "天城體音韻直打與連字元組字 (Devanagari Phonetic & Conjuncts)",
                    "Brahmic ▸ Devanagari ▸ 天城體預留槽",
                    "預留梵語／印地語天城體元音附標 (Matra)、去元音符 (Virama / Halant) 與複合子音連字 (Ligatures) 自動組字槽位。",
                );
            });

            ui.add_space(8.0);

            // III. 大陸東南亞聲調與婆羅米系 (Mainland Southeast Asian Sphere)
            egui::CollapsingHeader::new(
                egui::RichText::new(
                    "🌴 III. 大陸東南亞聲調與婆羅米系 (Mainland Southeast Asian: Austroasiatic & Kra-Dai)",
                )
                .size(14.0 * scale)
                .strong(),
            )
            .default_open(false)
            .show(ui, |ui| {
                ui.add_space(4.0);
                self.render_spectrum_method_node(
                    ui,
                    None,
                    "越南語國語字雙拼與聲調輸入 (Vietnamese Quốc ngữ — Telex / VNI)",
                    "Austroasiatic ▸ Vietic ▸ 越南語預留槽",
                    "預留越南語字母變音冠標 (ă/â/đ/ê/ô/ơ/ư) 與六聲調尾碼 (s/f/r/x/j) 即時疊加合成槽位。",
                );
                ui.add_space(6.0);
                self.render_spectrum_method_node(
                    ui,
                    None,
                    "泰語音韻羅馬拼讀與 Kedmanee 映射 (Thai Phonetic & Kedmanee)",
                    "Kra-Dai ▸ Tai ▸ 泰語預留槽",
                    "預留泰語無空格連續音節切分、前引元音順序自動重排與五聲調標記組字槽位。",
                );
            });

            ui.add_space(8.0);

            // IV. 泛歐印歐語系與閃含語系圈 (Pan-European, Cyrillic, Greek & Semitic)
            egui::CollapsingHeader::new(
                egui::RichText::new(
                    "🏛 IV. 泛歐印歐語系與閃含語系圈 (Pan-European, Cyrillic, Greek & Semitic) ［1 項已掛載］",
                )
                .size(14.0 * scale)
                .strong(),
            )
            .default_open(false)
            .show(ui, |ui| {
                ui.add_space(4.0);
                self.render_spectrum_method_node(
                    ui,
                    Some("english"),
                    "英數／歐文直通與歐亞智慧混打串流 (Latin Direct & Eurasian Mixed Stream · 英)",
                    "Pan-European ▸ Latin ▸ 歐文直通與歐亞混打",
                    "支援 Tab 鍵智慧聯想、模糊／拼音近似自動勘誤與詞彙補完，可與其他亞洲模式對切，亦可「僅單獨掛載此模式」作為純歐文智慧輸入法使用。",
                );
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.button("🔤 前往歐亞智慧混打與 Tab 聯想設定 ▸").clicked() {
                        self.current_category = StudioCategory::MixedEnglish;
                    }
                });

                ui.add_space(6.0);
                self.render_spectrum_method_node(
                    ui,
                    None,
                    "泛歐多國重音與變音符號死鍵組字 (Pan-European Diacritics: De/Fr/Es/It/Nordic)",
                    "Indo-European ▸ Germanic / Romance ▸ 歐文變音預留槽",
                    "預留德語 Umlaut (ä/ö/ü/ß)、法西葡語重音符 (é/è/ê/ç/ñ) 與北歐字母 (å/æ/ø) 複合鍵映射槽位。",
                );
                ui.add_space(6.0);
                self.render_spectrum_method_node(
                    ui,
                    None,
                    "斯拉夫西里爾音韻映射與希臘語學術輸入 (Cyrillic Phonetic & Greek Polytonic)",
                    "Indo-European ▸ Balto-Slavic / Hellenic ▸ 西里爾與希臘預留槽",
                    "預留烏克蘭語／俄語／保加利亞語西里爾字母音韻轉寫，以及古典希臘語多調系統 (Polytonic Greek) 槽位。",
                );
                ui.add_space(6.0);
                self.render_spectrum_method_node(
                    ui,
                    None,
                    "閃含語系雙向音韻轉寫 (Afro-Asiatic / Semitic: Arabic & Hebrew)",
                    "Afro-Asiatic ▸ Semitic ▸ 雙向書寫預留槽",
                    "預留阿拉伯語／希伯來語由右至左 (RTL) 輔音骨架與母音附標音韻映射槽位。",
                );
            });
        });
    }

    /// 鍵盤樹狀分枝四：⚡ 快速切換迴圈、常用鍵與標點結算
    fn render_keyboard_hotkeys_punct_page(&mut self, ui: &mut egui::Ui) {
        self.render_keyboard_branch_switcher(ui);
        let palette = self.shell.palette;

        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            ui.heading("🔄 快速切換迴圈總表與手動排序（Caps Lock 對切 ／ Ctrl+CapsLock 往後 ／ Shift+CapsLock 往前）");
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(
                    "• 單按 Caps Lock：在最近使用的「最後兩個輸入模式」間快速對切（如 許⇄英、許⇄日、行⇄英）。\n• Ctrl + Caps Lock：依下方「手動排序清單」順序「往後（下一個）」循環切換。\n• Shift + Caps Lock：依下方「手動排序清單」順序「往前（上一個）」循環切換。",
                )
                .color(palette.fg_muted.to_egui()),
            );
            ui.add_space(6.0);

            let mut cycle_changed = false;

            // 使用者手動排序區塊（支援 ▲ 上移 / ▼ 下移 / ⏫ 移至第一順 / ✖ 移出迴圈）
            egui::Frame::NONE
                .fill(palette.bg_surface.to_egui())
                .stroke(egui::Stroke::new(1.0_f32, palette.border.to_egui()))
                .corner_radius(egui::CornerRadius::same(6))
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.label(
                        egui::RichText::new("📋 目前循環切換順序（當在三種以上輸入法間以 Shift+CapsLock ／ Ctrl+CapsLock 切換時，可手動調整順序）：")
                            .strong()
                            .color(palette.accent.to_egui()),
                    );
                    ui.add_space(4.0);
                    let len = self.settings.keyboard.enabled_keyboard_modes.len();
                    let mut swap_action: Option<(usize, usize)> = None;
                    let mut move_top_action: Option<usize> = None;
                    let mut remove_action: Option<usize> = None;

                    for idx in 0..len {
                        let m_code = self.settings.keyboard.enabled_keyboard_modes[idx].clone();
                        let is_cur_layout = self.settings.keyboard.layout == m_code;
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                egui::RichText::new(format!("第 {} 順：", idx + 1))
                                    .strong()
                                    .color(palette.fg_muted.to_egui()),
                            );
                            ui.label(
                                egui::RichText::new(Self::mode_code_display_name(&m_code))
                                    .strong()
                                    .color(if is_cur_layout {
                                        palette.accent.to_egui()
                                    } else {
                                        palette.fg_bright.to_egui()
                                    }),
                            );
                            if is_cur_layout {
                                ui.label(
                                    egui::RichText::new("［當前使用中］")
                                        .color(palette.accent.to_egui()),
                                );
                            }
                            ui.add_space(6.0);
                            if ui
                                .add_enabled(idx > 0, egui::Button::new("▲ 上移"))
                                .on_hover_text("在 Shift/Ctrl + Caps Lock 循環順序中往前移一位")
                                .clicked()
                            {
                                swap_action = Some((idx, idx - 1));
                            }
                            if ui
                                .add_enabled(idx + 1 < len, egui::Button::new("▼ 下移"))
                                .on_hover_text("在 Shift/Ctrl + Caps Lock 循環順序中往後移一位")
                                .clicked()
                            {
                                swap_action = Some((idx, idx + 1));
                            }
                            if ui
                                .add_enabled(idx > 0, egui::Button::new("⏫ 移至第一順"))
                                .on_hover_text("直接移至循環清單第一位")
                                .clicked()
                            {
                                move_top_action = Some(idx);
                            }
                            if ui
                                .add_enabled(len > 1, egui::Button::new("🎯 僅留此模式"))
                                .on_hover_text("卸載其餘所有模式，僅單獨掛載此輸入法")
                                .clicked()
                            {
                                mount_single_keyboard_mode_only(&mut self.settings, &m_code);
                                cycle_changed = true;
                            }
                            if ui
                                .add_enabled(len > 1, egui::Button::new("✖ 移出"))
                                .on_hover_text("從已掛載清單中移出（若目前正使用此模式，將自動遞補下一個已掛載模式；至少須保留 1 種模式）")
                                .clicked()
                            {
                                remove_action = Some(idx);
                            }
                        });
                    }

                    if let Some((a, b)) = swap_action {
                        self.settings.keyboard.enabled_keyboard_modes.swap(a, b);
                        cycle_changed = true;
                    } else if let Some(idx) = move_top_action {
                        let item = self.settings.keyboard.enabled_keyboard_modes.remove(idx);
                        self.settings.keyboard.enabled_keyboard_modes.insert(0, item);
                        cycle_changed = true;
                    } else if let Some(idx) = remove_action {
                        if let Some(removed_code) = self
                            .settings
                            .keyboard
                            .enabled_keyboard_modes
                            .get(idx)
                            .cloned()
                        {
                            let _ = unmount_keyboard_mode(&mut self.settings, &removed_code);
                        }
                        cycle_changed = true;
                    }
                });

            ui.add_space(8.0);
            ui.label(egui::RichText::new("勾選納入循環切換之輸入法（勾選後將加入上方排序清單，任意模式皆可自由卸載或單獨掛載）：").strong());
            ui.add_space(4.0);

            let enabled_len = self.settings.keyboard.enabled_keyboard_modes.len();
            for desc in ALL_MODES {
                let m_code = desc.id;
                let m_label = desc.display_name;
                let mut enabled = self
                    .settings
                    .keyboard
                    .enabled_keyboard_modes
                    .iter()
                    .any(|m| m == m_code);
                let is_sole_mode = enabled && enabled_len == 1;
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(!enabled || enabled_len > 1, egui::Checkbox::new(&mut enabled, m_label))
                        .on_disabled_hover_text("至少須保留 1 種已掛載模式；若欲切換為其他模式，請先勾選目標模式或點擊右側「僅單獨掛載」。")
                        .changed()
                    {
                        if enabled {
                            if !self
                                .settings
                                .keyboard
                                .enabled_keyboard_modes
                                .iter()
                                .any(|m| m == m_code)
                            {
                                self.settings
                                    .keyboard
                                    .enabled_keyboard_modes
                                    .push(m_code.to_string());
                            }
                            ensure_keyboard_modes_consistent(&mut self.settings);
                        } else {
                            let _ = unmount_keyboard_mode(&mut self.settings, m_code);
                        }
                        cycle_changed = true;
                    }
                    ui.add_space(8.0);
                    if ui
                        .radio_value(
                            &mut self.settings.keyboard.layout,
                            m_code.to_string(),
                            "🔘 設為當前使用輸入法",
                        )
                        .changed()
                    {
                        ensure_keyboard_modes_consistent(&mut self.settings);
                        cycle_changed = true;
                    }
                    ui.add_space(6.0);
                    if ui
                        .add_enabled(
                            !is_sole_mode,
                            egui::Button::new(if is_sole_mode {
                                "🎯 僅此模式"
                            } else {
                                "🎯 僅單獨掛載"
                            }),
                        )
                        .clicked()
                    {
                        mount_single_keyboard_mode_only(&mut self.settings, m_code);
                        cycle_changed = true;
                    }
                });
            }
            if cycle_changed {
                self.auto_save_settings_quiet();
            }
        });

        ui.add_space(10.0);

        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            ui.heading("⚡ 通用「`」與「~」雙輔助輸入法與快打組態（一主二輔黃金三角）");
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(
                    "• 單按「`」（反引號）：依下方設定啟動「自訂詞庫」（注音頭碼／縮略碼，忘記縮略碼可按 Tab 展開清單）或指定的臨時單字輸入法，上屏後自動返回原輸入法。\n• 連按兩下「`」x2：顯示「📋自訂範本」，可直接輸入頭碼或範本縮略碼（忘記縮略碼可按 Tab 展開候選清單，支援 templates.tsv 動態日期與簽名）。\n• 單按「~」（Shift + ` 波浪號）：依下方設定直接輸出全形「～」，或切換至指定「持續切換輔助輸入法」，再次按下「~」即刻回到原輸入法。\n• 連按兩下「~」x2：立即開啟「🔢 數字快打模式」（輸入數字即時轉中文大小寫與財務大寫金額，支援 20261112 或 2026/11/12 即時轉日期格式）。\n• 反斜線轉義直出：隨時輸入「\\`」、「\\~」或「\\\\」即可強制直接輸出原符號（含反引號／波浪號／反斜線），不觸發輔助切換與範本。\n💡 配合 Caps Lock 原有對切功能，設定得當時可在「一種主要輸入法」與「另外兩種輔助輸入法」間瞬時切換！",
                )
                .color(palette.fg_muted.to_egui()),
            );
            ui.add_space(8.0);

            let mut aux_options: Vec<(String, String)> = vec![(
                "user_abbrev".to_string(),
                "🔖 自訂詞庫：頭碼／自訂縮略碼輸入（預設推薦）".to_string(),
            )];
            aux_options.extend(mode_picker_options(Some("english")));
            let mut aux_changed = false;

            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new("單按「`」臨時單一字／詞輸入法：")
                        .strong()
                        .color(palette.accent.to_egui()),
                );
                egui::ComboBox::from_id_salt("ruhi_backtick_inline_mode_combo")
                    .selected_text(Self::mode_code_display_name(
                        &self.settings.keyboard.backtick_inline_mode,
                    ))
                    .width(240.0)
                    .show_ui(ui, |ui| {
                        for (code, label) in &aux_options {
                            if ui
                                .selectable_value(
                                    &mut self.settings.keyboard.backtick_inline_mode,
                                    code.clone(),
                                    label.as_str(),
                                )
                                .changed()
                            {
                                aux_changed = true;
                            }
                        }
                    });
                ui.label(
                    egui::RichText::new("（預設單按 ` 進行自訂詞庫縮略與頭碼輸入，連按 `` 開啟文字範本；完成後即刻返回原輸入法）")
                        .color(palette.fg_muted.to_egui()),
                );
            });

            ui.add_space(6.0);

            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new("單按「~」（Shift + `）按鍵行為：")
                        .strong()
                        .color(palette.accent.to_egui()),
                );
                egui::ComboBox::from_id_salt("ruhi_tilde_toggle_mode_combo")
                    .selected_text(Self::mode_code_display_name(
                        &self.settings.keyboard.tilde_toggle_mode,
                    ))
                    .width(240.0)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_value(
                                &mut self.settings.keyboard.tilde_toggle_mode,
                                "punct".to_string(),
                                "〰 直出全形波浪號「～」（預設推薦）",
                            )
                            .changed()
                        {
                            aux_changed = true;
                        }
                        for (code, label) in &aux_options {
                            if ui
                                .selectable_value(
                                    &mut self.settings.keyboard.tilde_toggle_mode,
                                    code.clone(),
                                    label.as_str(),
                                )
                                .changed()
                            {
                                aux_changed = true;
                            }
                        }
                    });
                ui.label(
                    egui::RichText::new("（預設直接輸出中文全形「～」；若選輔助輸入法則按 `~` 雙向對切，且隨時可用反斜線轉義 `\\``、`\\~` 或 `\\\\` 直出原符號／全形「～」）")
                        .color(palette.fg_muted.to_egui()),
                );
            });

            ui.add_space(6.0);

            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new("按「Shift + ↓」跨輸入法組字／候選字詞查詢：")
                        .strong()
                        .color(palette.accent.to_egui()),
                );
                egui::ComboBox::from_id_salt("ruhi_shift_down_mode_combo")
                    .selected_text(Self::mode_code_display_name(
                        &self.settings.keyboard.shift_down_mode,
                    ))
                    .width(240.0)
                    .show_ui(ui, |ui| {
                        for (code, label) in mode_picker_options(Some("english")) {
                            if ui
                                .selectable_value(
                                    &mut self.settings.keyboard.shift_down_mode,
                                    code,
                                    label,
                                )
                                .changed()
                            {
                                aux_changed = true;
                            }
                        }
                    });
                ui.label(
                    egui::RichText::new("（預設查詢龍龕形音組字詞；若當前已在該模式，按 Shift+↓ 將智慧彈出模式詢問選單，且候選窗右側提供快速切換鈕）")
                        .color(palette.fg_muted.to_egui()),
                );
            });

            if aux_changed {
                self.auto_save_settings_quiet();
            }
        });

        ui.add_space(10.0);

        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            ui.heading("⌨ 空白鍵、Tab／Shift+Tab 與 Caps Lock 按鍵行為");
            ui.add_space(6.0);

            let mut key_changed = false;
            ui.label(egui::RichText::new("空白鍵行為：").strong());
            if ui
                .radio_value(
                    &mut self.settings.keyboard.space_behavior,
                    "commit_first".to_string(),
                    "出第一候選字（如喜智慧預設，流暢選詞；日文模式下輸出半形空白以符合國際習慣）",
                )
                .changed()
            {
                key_changed = true;
            }
            if ui
                .radio_value(
                    &mut self.settings.keyboard.space_behavior,
                    "space_only".to_string(),
                    "僅輸出半形空格",
                )
                .changed()
            {
                key_changed = true;
            }

            ui.add_space(8.0);
            ui.label(egui::RichText::new("Tab 與 Shift + Tab 按鍵行為：").strong());
            if ui
                .radio_value(
                    &mut self.settings.keyboard.tab_key_mode,
                    "associative".to_string(),
                    "現代智慧聯想模式（預設推薦：單按 Tab 啟動後半截字詞聯想選單，Shift + Tab 手動區隔詞界）",
                )
                .changed()
            {
                key_changed = true;
            }
            if ui
                .radio_value(
                    &mut self.settings.keyboard.tab_key_mode,
                    "boundary_cut".to_string(),
                    "自然輸入法傳統相容模式（單按 Tab 手動區隔詞界，Shift + Tab 啟動後半截字詞聯想選單）",
                )
                .changed()
            {
                key_changed = true;
            }

            ui.add_space(8.0);
            ui.label(egui::RichText::new("中英／模式切換觸發鍵：").strong());
            if two_tier_radio(
                ui,
                &mut self.settings.keyboard.mode_switch_key,
                "capslock_and_long_shift".to_string(),
                "Caps Lock ＋ 長按 Shift（預設推薦）",
                "單按 Caps Lock 立即切換；若於 VNC 等遠端桌面無法傳遞 Caps Lock，按住左／右 Shift 約 0.35 秒且不搭配其他鍵後放開，亦可穩定切換中英文。",
                &palette,
            ) {
                key_changed = true;
            }
            ui.add_space(2.0);
            if two_tier_radio(
                ui,
                &mut self.settings.keyboard.mode_switch_key,
                "capslock".to_string(),
                "僅使用 Caps Lock",
                "傳統如喜模式，僅由 Caps Lock 切換中英文／輸入模式，單按或長按 Shift 皆不觸發切換。",
                &palette,
            ) {
                key_changed = true;
            }
            ui.add_space(2.0);
            if two_tier_radio(
                ui,
                &mut self.settings.keyboard.mode_switch_key,
                "shift".to_string(),
                "單按 Shift（Rime／酷音習慣）",
                "短按左／右 Shift 且未搭配其他鍵，放開時立即切換中英文；Caps Lock 交還系統原生大小寫鎖定（Ctrl+CapsLock 仍可循環多模式）。",
                &palette,
            ) {
                key_changed = true;
            }

            ui.add_space(8.0);
            ui.label(egui::RichText::new("Caps Lock 按鍵切換行為：").strong());
            if ui
                .radio_value(
                    &mut self.settings.keyboard.capslock_switch,
                    "english_direct".to_string(),
                    "英數/歐文直通模式(英)（單按 Caps Lock 固定在「當前亞洲輸入法 ⇄ 英數/歐文直通模式(英)」間對切）",
                )
                .changed()
            {
                key_changed = true;
            }
            if ui
                .radio_value(
                    &mut self.settings.keyboard.capslock_switch,
                    "chinese_english".to_string(),
                    "最後兩種輸入模式快速切換（單按 Caps Lock 在最近使用的最後兩個模式如 許⇄日、許⇄英、日⇄英 間對切）",
                )
                .changed()
            {
                key_changed = true;
            }
            if ui
                .radio_value(
                    &mut self.settings.keyboard.capslock_switch,
                    "capital_lock".to_string(),
                    "大寫鎖定相容模式（單按 Caps Lock 切換最後兩種輸入模式，英數模式下支援大寫鎖定）",
                )
                .changed()
            {
                key_changed = true;
            }
            if ui
                .radio_value(
                    &mut self.settings.keyboard.capslock_switch,
                    "none".to_string(),
                    "不接管（還原系統原生大寫鎖定 Caps Lock／不切換輸入法，推薦單獨掛載一種鍵盤模式時使用）",
                )
                .changed()
            {
                key_changed = true;
            }
            ui.add_space(6.0);
            ui.separator();
            ui.add_space(4.0);
            ui.label(egui::RichText::new("半形 (半) ⇄ 全形 (全) 切換行為：").strong());
            if ui
                .checkbox(
                    &mut self.settings.keyboard.shift_space_toggle_fullwidth,
                    "啟用 Shift + Space 快速切換「半形 (半) ⇄ 全形 (全)」模式（切換時同步更新輸入座【 半 許 】／【 全 許 】指示器）",
                )
                .changed()
            {
                key_changed = true;
            }
            if ui
                .checkbox(
                    &mut self.settings.keyboard.fullwidth_mode,
                    "目前啟用「全形模式（全）」（英文字母、數字與空白一律以全形 ＳＩ、１２３ 輸出）",
                )
                .changed()
            {
                key_changed = true;
            }
            ui.add_space(6.0);
            ui.separator();
            ui.add_space(4.0);
            ui.label(egui::RichText::new("倒退鍵（BackSpace）刪除模式：").strong());
            if two_tier_radio(
                ui,
                &mut self.settings.keyboard.backspace_mode,
                "three_tier".to_string(),
                "如喜三段式刪除（預設推薦）",
                "BackSpace 逐一退回注音符號、Shift+BackSpace 一次刪除一整字、Ctrl+BackSpace 一次刪除一整詞。",
                &palette,
            ) {
                key_changed = true;
            }
            ui.add_space(2.0);
            if two_tier_radio(
                ui,
                &mut self.settings.keyboard.backspace_mode,
                "char".to_string(),
                "BackSpace 直接刪字（新酷音／自然等模式）",
                "輸入未完成注音時先退一個注音符號；對已組出之中文字單按 BackSpace 直接刪一整字（Shift+BackSpace 退注音符號、Ctrl+BackSpace 刪整詞）。",
                &palette,
            ) {
                key_changed = true;
            }
            ui.add_space(2.0);
            if two_tier_radio(
                ui,
                &mut self.settings.keyboard.backspace_mode,
                "phonetic".to_string(),
                "BackSpace 逐碼刪注音（GBoard 等模式）",
                "BackSpace 與 Shift+BackSpace 皆逐一退回注音符號，適合純注音回退微調手感（Ctrl+BackSpace 仍可刪整詞）。",
                &palette,
            ) {
                key_changed = true;
            }
            if key_changed {
                self.auto_save_settings_quiet();
            }
        });

        ui.add_space(10.0);

        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            ui.heading("📝 標點符號結算行為與半形／全形標點寬度策略");
            ui.add_space(6.0);

            let mut punct_changed = false;
            if two_tier_radio(
                ui,
                &mut self.settings.keyboard.punctuation_commit_mode,
                "A".to_string(),
                "經典即時送出（微軟新注音風格・預設推薦）",
                "鍵入任何標點（「，」、「。」、「、」等），整句連同標點立刻結算送出上屏。系統負擔最小、相容性最高、各類 APP 零排版延遲。",
                &palette,
            ) {
                punct_changed = true;
            }
            ui.add_space(4.0);

            if two_tier_radio(
                ui,
                &mut self.settings.keyboard.punctuation_commit_mode,
                "B".to_string(),
                "智慧句末送出（自然長句折衷風格）",
                "逗號「，」、頓號「、」保留在輸入座維持長句；打到句末標點（「。」、「？」、「！」等）自動結算送出。兼顧長句打字連續性與段落自然閉合。",
                &palette,
            ) {
                punct_changed = true;
            }
            ui.add_space(4.0);

            if two_tier_radio(
                ui,
                &mut self.settings.keyboard.punctuation_commit_mode,
                "C".to_string(),
                "全手動長句模式（純 Enter 送出）",
                "任何標點（包括句號）完全保留在輸入座內，絕不自動送出，一律由使用者確認無誤後自行按下 Enter 鍵統一結算。適合全文通盤檢視校對。",
                &palette,
            ) {
                punct_changed = true;
            }

            ui.add_space(8.0);
            ui.separator();
            ui.add_space(6.0);
            ui.label(egui::RichText::new("半形注音（【 半 許 】／【 半 注 】）下之標點符號寬度策略：").strong());
            ui.add_space(4.0);

            if two_tier_radio(
                ui,
                &mut self.settings.keyboard.halfwidth_punct_mode,
                "fullwidth".to_string(),
                "半形注音預設輸出中文全形標點（「，」、「。」・傳統中文輸入法預設）",
                "處於「半形」注音模式時，英數維持半形（SI, 123），標點符號鍵預設輸出中文全形標點（「，」、「。」、「；」）。",
                &palette,
            ) {
                punct_changed = true;
            }
            ui.add_space(4.0);

            if two_tier_radio(
                ui,
                &mut self.settings.keyboard.halfwidth_punct_mode,
                "consistent".to_string(),
                "半形與全形指示器嚴格一致（「半 許」輸出半形 , . ；「全 許」輸出全形 ， 。）",
                "恢復【 半 許 】字面一致性：在半形模式下標點鍵輸出半形標點（, .）；需要全形標點時按 Shift + Space 切換至【 全 許 】即可輸出全形標點（， 。）。",
                &palette,
            ) {
                punct_changed = true;
            }

            if punct_changed {
                self.auto_save_settings_quiet();
            }
        });
    }

    fn render_mixed_english_page(&mut self, ui: &mut egui::Ui) {
        let palette = self.shell.palette;
        let scale = self.shell.ui_scale;
        let mut changed = false;

        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            ui.heading("歐亞智慧混打核心機制（Eurasian Smart Mixed Input）");
            ui.add_space(6.0);
            if two_tier_checkbox(
                ui,
                &mut self.settings.keyboard.enable_mixed_english,
                "啟用歐亞智慧混打總開關",
                "於下方勾選之「鍵位正交／低重碼率」輸入模式中，免切換輸入法即可自然混打歐文單字、拉丁學術轉寫與程式碼；按 Enter 鍵可直接以歐文上屏。",
                &palette,
            ) {
                changed = true;
            }
        });

        ui.add_space(10.0);

        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            ui.heading("適用之正交／低重碼率混打模式選擇");
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(
                    "以下四種輸入法具備「物理鍵區分離」、「41 鍵聲調正交」或「五碼長碼界限」之低重碼特性，能精確區辨漢字編碼與歐文詞彙：",
                )
                .size(12.2 * scale)
                .color(palette.fg_muted.to_egui()),
            );
            ui.add_space(6.0);

            let orthogonal_modes: [(&str, &str, &str); 4] = [
                (
                    "standard",
                    "標準大千注音（41 鍵音位與聲調正交 · 推薦）",
                    "大千注音之聲調鍵（空白鍵／6／3／4／7）獨立於字母區外；凡韻母或介音後未按聲調即連打字母（如 this、apple、hello、rust），或連續純聲母不構成漢語詞彙時，即 100% 確定性轉為歐文。",
                ),
                (
                    "cangjie",
                    "倉頡輸入法（五碼字根上限與大寫正交 · 推薦）",
                    "標準倉頡重碼率極低且最長為 5 碼；凡輸入大寫字母開頭（如 GitHub、Rust）、長度超過 5 碼之單字（如 international）、無對應漢字之字母組合，或組字中按 Enter 鍵，皆直接輸出歐文。",
                ),
                (
                    "four_corner",
                    "智慧型四角號碼（右小鍵盤 × 左主鍵盤物理正交 · 推薦）",
                    "右側 4×5 九宮格小鍵盤（0~9、.、+、-、*、/）專責四角號碼與標點檢索，左側主鍵盤（A~Z、橫排數字）100% 實體分離直出歐文與算式，達成零碰撞混打。",
                ),
                (
                    "array30",
                    "行列 30 輸入法（五碼上限與 Enter 歐文直通 · 推薦）",
                    "行列 30 字根重碼率低且最長為 5 碼；輸入大寫字母、超過 5 碼之歐文單字自動轉為歐文，1~5 碼組字期間按 Enter 鍵亦可直接輸出原始英文字串。",
                ),
            ];

            ui.add_enabled_ui(self.settings.keyboard.enable_mixed_english, |ui| {
                for (idx, (mode_id, title, desc)) in orthogonal_modes.iter().enumerate() {
                    let mut is_checked = self
                        .settings
                        .keyboard
                        .mixed_typing_modes
                        .iter()
                        .any(|m| m.eq_ignore_ascii_case(mode_id));
                    if two_tier_checkbox(ui, &mut is_checked, title, desc, &palette) {
                        if is_checked {
                            if !self
                                .settings
                                .keyboard
                                .mixed_typing_modes
                                .iter()
                                .any(|m| m.eq_ignore_ascii_case(mode_id))
                            {
                                self.settings
                                    .keyboard
                                    .mixed_typing_modes
                                    .push((*mode_id).to_string());
                            }
                        } else {
                            self.settings
                                .keyboard
                                .mixed_typing_modes
                                .retain(|m| !m.eq_ignore_ascii_case(mode_id));
                        }
                        changed = true;
                    }
                    if idx + 1 < orthogonal_modes.len() {
                        ui.add_space(4.0);
                    }
                }
            });

            ui.add_space(8.0);
            ui.separator();
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(
                    "💡 高重碼率 26 鍵模式之確定性保護（不強行啟用自動混打猜測）：\n\
                     • 許氏雙拼注音 (`hsu`)、倚天 26 鍵 (`et26`)、龍龕形音 (`longkan`)、日韓羅馬字 (`japanese` / `korean`) 將全部音節與部件高度壓縮映射於 a~z 26 鍵，與歐文單字（如 is、as、to、do、he、me）高度重疊。\n\
                     • 為徹底杜絕整句打字時發生「非預期覆寫」，上述高重碼 26 鍵模式不強行介入自動混打猜測；請直接使用單鍵 `Caps Lock`（或 `` ` `` / `~` 鍵）進行零延遲之確定性英數切換。",
                )
                .size(11.8 * scale)
                .color(palette.fg_muted.to_egui()),
            );
        });

        ui.add_space(10.0);

        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            ui.heading("混打仲裁策略與門檻（適用於大千注音等音韻混打）");
            ui.add_space(6.0);

            if two_tier_radio(
                ui,
                &mut self.settings.keyboard.mixed_english_mode,
                "contextual_stream".to_string(),
                "語境串流模式（推薦）",
                "首詞確認為歐文時開啟串流，放行後續短詞；中文組字享有 100% 語境防護，杜絕非預期覆寫。",
                &palette,
            ) {
                changed = true;
            }
            ui.add_space(4.0);

            if two_tier_radio(
                ui,
                &mut self.settings.keyboard.mixed_english_mode,
                "conservative".to_string(),
                "保守模式",
                "僅在大寫字母、駝峰命名 (CamelCase)、音位配列違規或特殊識別符時自動轉為歐文。",
                &palette,
            ) {
                changed = true;
            }
            ui.add_space(4.0);

            if two_tier_radio(
                ui,
                &mut self.settings.keyboard.mixed_english_mode,
                "min_length_only".to_string(),
                "長詞門檻模式",
                "連續未匹配字元長度達到門檻長度時，方轉為歐文串流。",
                &palette,
            ) {
                changed = true;
            }

            ui.add_space(8.0);
            if Self::render_slider_with_numeric_input(
                ui,
                "mixed_english_min_len",
                "長詞門檻字數（門檻模式下生效）：",
                &mut self.settings.keyboard.mixed_english_min_len,
                3..=6,
                "個字母",
                scale,
                &mut self.slider_text_buffers,
            ) {
                changed = true;
            }
        });

        ui.add_space(10.0);

        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            ui.heading("泛歐多國語文與學術羅馬拼音掛載（Western Languages & IAST）");
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(
                    "依實際需要複選歐文詞庫與學術轉寫語種（設定即時寫入 western_languages；預設僅啟用 English (en)，梵語羅馬拼音 sa_am 預設關閉以免影響一般英數選詞）。",
                )
                .size(12.2 * scale)
                .color(palette.fg_muted.to_egui()),
            );
            ui.add_space(6.0);

            let western_options: [(&str, &str, &str); 5] = [
                (
                    "en",
                    "English (en)［預設啟用］",
                    "標準英文核心詞彙、專有名詞與軟體技術縮寫；作為歐文直通與混打之預設基底語系。",
                ),
                (
                    "fr",
                    "Français (fr) — 法語",
                    "啟用法語常用詞彙、重音與變音符號（é/è/ê/à/ç/œ）聯想補完與勘誤支援。",
                ),
                (
                    "de",
                    "Deutsch (de) — 德語",
                    "啟用德語詞彙與變音字母（ä/ö/ü/ß）聯想補完與複合詞識別支援。",
                ),
                (
                    "es",
                    "Español (es) — 西班牙語",
                    "啟用西班牙語詞彙與 ñ／重音母音（á/é/í/ó/ú/ü）輸入聯想支援。",
                ),
                (
                    "sa_am",
                    "Ánanda Márga Saṁskṛta 梵語羅馬拼音 (sa_am)［預設關閉］",
                    "提供 IAST 國際梵語轉寫標音詞庫（ā/ī/ū/ṛ/ṁ/ṅ/ñ/ṭ/ḍ/ṇ/ś/ṣ）與學術專詞支援。",
                ),
            ];

            for (idx, (lang_code, title, desc)) in western_options.iter().enumerate() {
                let mut is_checked = self
                    .settings
                    .keyboard
                    .western_languages
                    .iter()
                    .any(|w| w.eq_ignore_ascii_case(lang_code));
                if two_tier_checkbox(ui, &mut is_checked, title, desc, &palette) {
                    if is_checked {
                        if !self
                            .settings
                            .keyboard
                            .western_languages
                            .iter()
                            .any(|w| w.eq_ignore_ascii_case(lang_code))
                        {
                            self.settings
                                .keyboard
                                .western_languages
                                .push((*lang_code).to_string());
                        }
                    } else {
                        self.settings
                            .keyboard
                            .western_languages
                            .retain(|w| !w.eq_ignore_ascii_case(lang_code));
                        if self.settings.keyboard.western_languages.is_empty() {
                            self.settings.keyboard.western_languages.push("en".to_string());
                            self.shell
                                .toasts
                                .info("至少保留 English (en) 作為歐文基礎語系");
                        }
                    }
                    self.settings.keyboard.western_languages =
                        ruhi_settings::config_sync::normalize_western_languages(
                            &self.settings.keyboard.western_languages,
                        );
                    changed = true;
                }
                if idx + 1 < western_options.len() {
                    ui.add_space(4.0);
                }
            }
        });

        if changed {
            self.auto_save_settings_quiet();
        }
    }

    fn render_grammar_page(&mut self, ui: &mut egui::Ui) {
        let palette = self.shell.palette;

        ui.group(|ui| {
            ui.heading("現代漢語八大語法引擎與結構助詞");
            ui.add_space(6.0);

            two_tier_checkbox(
                ui,
                &mut self.settings.grammar.enable_all_eight_phases,
                "啟用現代漢語八大語法引擎",
                "涵蓋離合詞、動補結構、被動式、框式介詞、兼語連動、存現重疊等句法拓撲引力。",
                &palette,
            );
            ui.add_space(4.0);

            two_tier_checkbox(
                ui,
                &mut self.settings.grammar.enable_de_vs_de_translingual,
                "跨語言結構助詞深層語意分野律",
                "自動精準辨析閩客臺華跨語言『的』(ê) 與『得』(kah) 結構助詞的深層語法功能。",
                &palette,
            );
            ui.add_space(4.0);

            two_tier_checkbox(
                ui,
                &mut self.settings.grammar.enable_colloquial_biases,
                "生活高頻口語引力校準",
                "校正破音字先驗分佈，杜絕『自燃』、『渴論』、『醮我一生』等罕見假同音字語意覆蓋。",
                &palette,
            );
        });

        ui.add_space(10.0);

        ui.group(|ui| {
            ui.heading("文言單字語體引擎 (Classical Register Engine)");
            ui.add_space(6.0);

            let mut classical_changed = false;
            if two_tier_radio(
                ui,
                &mut self.settings.grammar.classical_mode,
                "auto".to_string(),
                "自動偵測古典文言語境（預設・現代白話零干擾）",
                "具備輕聲與現代指標詞嚴格否定閘門，僅於句中累積多重文言虛詞或對偶特徵時自動啟用古典單字語境。",
                &palette,
            ) {
                classical_changed = true;
            }
            ui.add_space(4.0);

            if two_tier_radio(
                ui,
                &mut self.settings.grammar.classical_mode,
                "off".to_string(),
                "永遠停用（純現代白話解碼）",
                "關閉文言單字語境權重與對偶規則；若遇偶發古今同音誤觸，可隨時切換此選項恢復純白話計分。",
                &palette,
            ) {
                classical_changed = true;
            }
            ui.add_space(4.0);

            if two_tier_radio(
                ui,
                &mut self.settings.grammar.classical_mode,
                "explicit".to_string(),
                "手動強制開啟文言模式（古籍／詩詞／散文長句適用）",
                "無視句末虛詞與句長門檻，全程以最高強度啟用文言虛詞句法槽位與古典單字先驗加權。",
                &palette,
            ) {
                classical_changed = true;
            }

            if classical_changed {
                self.auto_save_settings_quiet();
            }
        });

        ui.add_space(10.0);

        ui.group(|ui| {
            ui.heading("雙專家 GLMs 神經語言模型獨立套件 (v1.0・跨平台共用選配)");
            ui.add_space(6.0);

            self.poll_glm_download_completion();
            let exe_name = if cfg!(target_os = "windows") {
                "ruhi_reranker.exe"
            } else {
                "ruhi_reranker"
            };
            let mut exe_candidates = vec![
                self.root_dir.join(exe_name),
                self.root_dir.join("dist").join(exe_name),
                self.root_dir
                    .join("ruhi-core")
                    .join("target")
                    .join("release")
                    .join(exe_name),
            ];
            if let Some(home) = dirs::home_dir() {
                exe_candidates.push(home.join(".local").join("bin").join(exe_name));
            }
            if cfg!(not(target_os = "windows")) {
                exe_candidates.push(PathBuf::from("/usr/local/bin").join(exe_name));
                exe_candidates.push(PathBuf::from("/usr/bin").join(exe_name));
            }
            let has_exe = exe_candidates.into_iter().any(|p| p.is_file());

            let rep = &self.glm_report;
            let installed_mb = (rep.total_installed_bytes as f64) / (1024.0 * 1024.0);
            let missing_mb = (rep.download_bytes as f64) / (1024.0 * 1024.0);
            let status_text = match (rep.status, has_exe) {
                (ruhi_settings::glm_manager::GlmStatusKind::UpToDate, true) => format!(
                    "狀態：GLMs 模型包已就緒 v{}（{}/{} 檔，共 {:.2} MB）與 {} 就緒，開啟後自動常駐。",
                    rep.installed_version.as_deref().unwrap_or(&rep.expected_version),
                    rep.present_files,
                    rep.total_files,
                    installed_mb,
                    exe_name
                ),
                (ruhi_settings::glm_manager::GlmStatusKind::UpdateAvailable, true) => format!(
                    "狀態：本機 GLMs v{} 相容可用（有新版 v{} 可選更新，共 {}/{} 檔 / {:.2} MB）。",
                    rep.installed_version.as_deref().unwrap_or("?"),
                    rep.expected_version,
                    rep.present_files,
                    rep.total_files,
                    installed_mb
                ),
                (
                    ruhi_settings::glm_manager::GlmStatusKind::UpToDate
                    | ruhi_settings::glm_manager::GlmStatusKind::UpdateAvailable,
                    false,
                ) => format!(
                    "狀態：已偵測 GLMs 模型 ({}/{} 檔，{:.2} MB)，尚未找到 {}（將自動安全退回離線引擎）。",
                    rep.present_files, rep.total_files, installed_mb, exe_name
                ),
                (ruhi_settings::glm_manager::GlmStatusKind::Outdated, _) => format!(
                    "狀態：本機 GLMs 版本過舊（{} < 最低需求 v{}），建議點擊下方按鈕更新至 v{}。",
                    rep.installed_version.as_deref().unwrap_or("未知"),
                    rep.min_version,
                    rep.expected_version
                ),
                (ruhi_settings::glm_manager::GlmStatusKind::Missing, _) => format!(
                    "狀態：尚未安裝完整 GLMs 模型（已備 {}/{} 檔；缺 {} 需下載約 {:.1} MB），目前以輕量規則與 N-gram 核心運作。",
                    rep.present_files,
                    rep.total_files,
                    rep.missing_files.join("、"),
                    missing_mb
                ),
            };
            ui.label(egui::RichText::new(status_text).color(palette.fg_muted.to_egui()));
            ui.label(
                egui::RichText::new(format!("模型存放目錄：{}", rep.data_dir))
                    .size(11.5 * self.shell.ui_scale)
                    .color(palette.fg_muted.to_egui()),
            );
            ui.add_space(6.0);

            let dl_snap = self.glm_dl_state.lock().map(|g| g.clone()).unwrap_or_default();
            if dl_snap.in_progress {
                let frac = if dl_snap.overall_total > 0 {
                    (dl_snap.overall_downloaded as f32) / (dl_snap.overall_total as f32)
                } else {
                    0.0
                };
                ui.add(
                    egui::ProgressBar::new(frac.clamp(0.0, 1.0))
                        .show_percentage()
                        .animate(true),
                );
                ui.label(format!(
                    "正在下載與校驗 ({}/{})：{} ({:.1} / {:.1} MB)...",
                    dl_snap.file_index.max(1),
                    dl_snap.total_files.max(1),
                    dl_snap.file_name,
                    dl_snap.overall_downloaded as f64 / (1024.0 * 1024.0),
                    dl_snap.overall_total as f64 / (1024.0 * 1024.0),
                ));
            } else {
                ui.horizontal_wrapped(|ui| {
                    let dl_label = if matches!(
                        self.glm_report.status,
                        ruhi_settings::glm_manager::GlmStatusKind::UpToDate
                    ) {
                        "重新校驗／檢查 GLMs 模型"
                    } else {
                        "下載／更新 GLMs 模型包"
                    };
                    if ui.button(dl_label).clicked() {
                        if matches!(
                            self.glm_report.status,
                            ruhi_settings::glm_manager::GlmStatusKind::UpToDate
                        ) {
                            self.refresh_glm_report();
                            self.shell
                                .toasts
                                .info("本機雙專家 GLMs 模型包已是最新版本。");
                        } else {
                            self.start_glm_download(ui.ctx());
                        }
                    }
                    if ui.button("從本機／USB 資料夾匯入 GLMs").clicked() {
                        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                            let glm_dir =
                                ruhi_settings::glm_manager::resolve_glm_data_dir(&self.root_dir);
                            let manifest = ruhi_settings::glm_manager::load_expected_manifest(
                                &self.root_dir,
                                &glm_dir,
                            );
                            match ruhi_settings::glm_manager::import_glms_from_local_dir(
                                &folder,
                                &glm_dir,
                                &manifest,
                            ) {
                                Ok(new_rep) => {
                                    self.glm_report = new_rep;
                                    self.shell
                                        .toasts
                                        .success("已成功自本機資料夾匯入並校驗 GLMs 模型包！");
                                }
                                Err(err) => {
                                    self.shell
                                        .toasts
                                        .error(format!("匯入 GLMs 失敗：{err}"));
                                }
                            }
                        }
                    }
                    if ui.button("重新偵測本機模型").clicked() {
                        self.refresh_glm_report();
                    }
                });
            }
            ui.add_space(6.0);

            if two_tier_checkbox(
                ui,
                &mut self.settings.grammar.enable_neural_reranker,
                "啟用神經語言模型重排序（選配・獨立 GLMs 支援）",
                "針對 4 字以上多候選同音句子以 RLNM0001 + BiSem 進行重排，缺模型或逾時皆安全回退離線解碼。",
                &palette,
            ) {
                if self.settings.grammar.enable_neural_reranker
                    && self.glm_report.needs_install_or_upgrade
                {
                    self.show_glm_consent_modal = true;
                }
                self.auto_save_settings_quiet();
            }

            if self.settings.grammar.enable_neural_reranker {
                ui.add_space(6.0);
                let mut params_changed = false;
                ui.horizontal_wrapped(|ui| {
                    ui.label("逾時上限 (ms)：");
                    let mut tmo = self.settings.grammar.neural_reranker_timeout_ms as i32;
                    if ui.add(egui::Slider::new(&mut tmo, 10..=50)).changed() {
                        self.settings.grammar.neural_reranker_timeout_ms = tmo as u16;
                        params_changed = true;
                    }
                    ui.add_space(12.0);
                    ui.label("融合權重 λ：");
                    let mut lam = self.settings.grammar.neural_reranker_lambda as f32;
                    if ui
                        .add(egui::Slider::new(&mut lam, 0.10..=10.00).fixed_decimals(2))
                        .changed()
                    {
                        self.settings.grammar.neural_reranker_lambda = lam as f64;
                        params_changed = true;
                    }
                });
                if params_changed {
                    self.auto_save_settings_quiet();
                }
            }
        });

        ui.add_space(10.0);

        ui.group(|ui| {
            ui.heading("GOLD 多語張量語意分析師與自動分流（純本機）");
            ui.add_space(6.0);

            let gold_dir = [
                self.root_dir.join("ruhi_lexicon").join("data").join("gold_lm"),
                self.root_dir.join("data").join("gold_lm"),
                self.root_dir.join("dist").join("data").join("gold_lm"),
            ]
            .into_iter()
            .find(|p| p.is_dir());

            let gold_status = if let Some(ref gd) = gold_dir {
                let mut tsv_count = 0usize;
                let mut glmp_count = 0usize;
                let mut glmt_count = 0usize;
                let mut gltk_count = 0usize;
                let mut glmt2_count = 0usize;
                if let Ok(rd) = std::fs::read_dir(gd) {
                    for e in rd.flatten() {
                        let p = e.path();
                        if p.is_file() {
                            if let Some(n) = p.file_name().and_then(|s| s.to_str()) {
                                if n.ends_with(".glm.tsv") {
                                    tsv_count += 1;
                                } else if n.ends_with(".glmp") {
                                    glmp_count += 1;
                                } else if n.ends_with(".glmt2") {
                                    glmt2_count += 1;
                                } else if n.ends_with(".glmt") {
                                    glmt_count += 1;
                                } else if n.ends_with(".gltk") {
                                    gltk_count += 1;
                                }
                            }
                        }
                    }
                }
                let has_master = gd.join("master_multilang.goldlm.json").is_file();
                let has_rlna = gd.join("rlnm_zh_tw_neural_factors.rlna").is_file();
                format!(
                    "狀態：已偵測 data/gold_lm ({} 語言包, {} GLMP, {} GLMT, {} GLTK0001 分詞器, {} GLMT0002 多層 Transformer v2+LoRA, MasterPack={}, RLNA神經因子={})。",
                    tsv_count,
                    glmp_count,
                    glmt_count,
                    gltk_count,
                    glmt2_count,
                    if has_master { "就緒" } else { "無" },
                    if has_rlna { "就緒" } else { "無" }
                )
            } else {
                "狀態：尚未部署 data/gold_lm/ 目錄（停用或待放置語言包後啟用）。".to_string()
            };
            ui.label(egui::RichText::new(gold_status).color(palette.fg_muted.to_egui()));
            ui.add_space(4.0);

            if two_tier_checkbox(
                ui,
                &mut self.settings.grammar.enable_gold_lm,
                "啟用 GOLD 多語語意重排與本機自適應學習",
                "於本地掛載跨語系語言模型（繁中科技／美式英文／日文／韓文）並記錄個人常用語境。",
                &palette,
            ) {
                self.auto_save_settings_quiet();
            }

            if self.settings.grammar.enable_gold_lm {
                ui.add_space(4.0);
                if two_tier_checkbox(
                    ui,
                    &mut self.settings.grammar.enable_gold_auto_route,
                    "啟用 GoldAutoRouter 語系／語境自動無感分流",
                    "依當前字元腳本與語意重心即時切換最適領域模型，降低日常語句干擾。",
                    &palette,
                ) {
                    self.auto_save_settings_quiet();
                }

                ui.add_space(6.0);
                let mut gold_params_changed = false;
                ui.horizontal_wrapped(|ui| {
                    ui.label("語意重排權重 λ_gold：");
                    let mut glam = self.settings.grammar.gold_lm_lambda as f32;
                    if ui
                        .add(egui::Slider::new(&mut glam, 0.05..=1.50).fixed_decimals(2))
                        .changed()
                    {
                        self.settings.grammar.gold_lm_lambda = glam as f64;
                        gold_params_changed = true;
                    }
                });
                if gold_params_changed {
                    self.auto_save_settings_quiet();
                }
            }
        });

        ui.add_space(10.0);

        ui.group(|ui| {
            ui.heading("詞庫主權與熱重載");
            ui.add_space(6.0);

            two_tier_checkbox(
                ui,
                &mut self.settings.grammar.enable_hot_reload,
                "使用者自建詞庫熱重載",
                "支援 Ctrl+2 快捷加詞與 TSV 檔案即時熱載入，修改後無須重啟輸入法。",
                &palette,
            );
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(
                    "架構守則：如喜堅守計算語言學語法構式與二階轉移引力，嚴禁單字權重打地鼠，確保全域先驗獨立。",
                )
                .color(palette.fg_muted.to_egui()),
            );
        });

        ui.add_space(10.0);

        ui.group(|ui| {
            ui.heading("異體雙寫自動記憶（例如：台北/臺北、台灣/臺灣、公布/公佈）");
            ui.add_space(6.0);

            if two_tier_checkbox(
                ui,
                &mut self.settings.grammar.variant_memory_enabled,
                "啟用異體雙寫自動記憶",
                "記憶個人選字或公文書正寫偏好，並於解碼與神經重排後維持指定異體寫法不被覆寫。",
                &palette,
            ) {
                self.auto_save_settings_quiet();
            }

            if two_tier_checkbox(
                ui,
                &mut self.settings.grammar.enable_recent_cache,
                "啟用近期詞彙與改字快取記憶 (Cache LM)",
                "關閉後採純無狀態解碼，不記錄亦不加權近期用詞，適合客觀評測或無個人化偏好情境。",
                &palette,
            ) {
                self.auto_save_settings_quiet();
            }

            if self.settings.grammar.variant_memory_enabled {
                ui.add_space(6.0);
                let mut preset_changed = false;
                ui.horizontal_wrapped(|ui| {
                    ui.label("偏好模式：");
                    if ui
                        .radio_value(
                            &mut self.settings.grammar.variant_preset,
                            "general".to_string(),
                            "一般自動學習",
                        )
                        .changed()
                    {
                        preset_changed = true;
                    }
                    if ui
                        .radio_value(
                            &mut self.settings.grammar.variant_preset,
                            "official_tw".to_string(),
                            "中華民國公文書正寫偏好（臺北／臺灣／公佈）",
                        )
                        .changed()
                    {
                        preset_changed = true;
                    }
                    if ui
                        .radio_value(
                            &mut self.settings.grammar.variant_preset,
                            "custom".to_string(),
                            "完全手動自訂",
                        )
                        .changed()
                    {
                        preset_changed = true;
                    }
                });
                if preset_changed {
                    self.auto_save_settings_quiet();
                }

                ui.add_space(4.0);
                let preset_desc = match self.settings.grammar.variant_preset.as_str() {
                    "official_tw" => "模式說明：優先輸出臺北、臺灣、臺中、臺南、臺東、瞭解、部分、公佈、發佈、宣佈等正寫形式；若手動改寫仍優先尊重個人覆寫。",
                    "custom" => "模式說明：僅依 variant_prefs.json 中手動設定之詞對與姓氏偏好生效，不主動覆蓋或自動學習新雙寫。",
                    _ => "模式說明：初始維持一般臺灣日常習慣，當您手動選擇特定異體寫法（如「臺北」或「公佈」）後自動記憶並持久沿用。",
                };
                ui.label(egui::RichText::new(preset_desc).color(palette.fg_muted.to_egui()));
            }

            ui.add_space(4.0);
            let root_vp = self.root_dir.join("variant_prefs.json");
            let appdata_vp = std::env::var_os("APPDATA")
                .filter(|s| !s.is_empty())
                .map(|b| PathBuf::from(b).join("Ruhi").join("variant_prefs.json"));
            let data_vp = self.data_dir.join("variant_prefs.json");
            let display_vp = if root_vp.is_file() {
                root_vp
            } else if let Some(fb) = appdata_vp.as_ref().filter(|p| p.is_file()) {
                fb.clone()
            } else if data_vp.is_file() {
                data_vp
            } else if root_vp
                .to_string_lossy()
                .to_ascii_lowercase()
                .contains("\\program files")
            {
                appdata_vp.unwrap_or(root_vp)
            } else {
                root_vp
            };
            ui.label(
                egui::RichText::new(format!("偏好檔案位置：{}", display_vp.display()))
                    .color(palette.fg_muted.to_egui()),
            );
        });

        ui.add_space(10.0);

        ui.group(|ui| {
            ui.heading("🛠️ 語意調校工作室三層分級權限模式 (Three-Tier Studio Gating)");
            ui.add_space(6.0);

            let mut tier_changed = false;
            if two_tier_radio(
                ui,
                &mut self.settings.grammar.studio_access_tier,
                "pure".to_string(),
                "Lv.1 一般使用者純享模式（隱藏進階調校面板）",
                "側邊欄隱藏「語意調校工作室」，打字過程遭遇同音選字僅記錄匿名對照句回報，零設定負擔、絕不誤傷本機詞庫。",
                &palette,
            ) {
                tier_changed = true;
            }
            ui.add_space(4.0);

            if two_tier_radio(
                ui,
                &mut self.settings.grammar.studio_access_tier,
                "expert_sandbox".to_string(),
                "Lv.2 進階專家沙盒模式（強制通過 Viterbi 三重零迴歸沙盒驗證 + 一鍵還原）",
                "開啟「🛠️ 語意調校工作室」，所有提煉規則均須先在記憶體內 Viterbi 沙盒通過「目標句修復 + 同音對抗反例 + 黃金基準零迴歸」三重驗證方可寫入個人層，並提供一鍵還原按鈕。",
                &palette,
            ) {
                tier_changed = true;
            }
            ui.add_space(4.0);

            if two_tier_radio(
                ui,
                &mut self.settings.grammar.studio_access_tier,
                "maintainer".to_string(),
                "Lv.3 核心總工程師模式（開發工作區預設・完整開放全域構式陣列與黃金基準入庫）",
                "完整開放全域 patterns_user.jsonl 多維槽位陣列編輯、黃金基準集入庫與 Tailcat 規則包發布。",
                &palette,
            ) {
                tier_changed = true;
            }

            if tier_changed {
                self.auto_save_settings_quiet();
            }
        });

    }

    /// 視覺化自訂詞庫與縮略碼管理中心頁面
    fn render_sem_prior_picker(
        ui: &mut egui::Ui,
        form: &mut UserSemFormState,
        word_for_wiki: &str,
        scale: f32,
        palette: &atg_lib::theme_engine::SemanticPalette,
    ) -> Option<Result<String, String>> {
        let mut wiki_feedback: Option<Result<String, String>> = None;
        ui.horizontal_wrapped(|ui| {
            ui.label(
                egui::RichText::new("🔖 白話提示分類（選填，預設空白由 AI 自動收斂）：")
                    .size(12.0 * scale)
                    .color(palette.fg_muted.to_egui()),
            );
            for cat in [
                EntityCategory::Unknown,
                EntityCategory::Person,
                EntityCategory::Place,
                EntityCategory::Brand,
                EntityCategory::Animal,
                EntityCategory::Object,
            ] {
                ui.selectable_value(&mut form.category, cat, cat.label_zh());
            }
            ui.checkbox(&mut form.lock_manual, "🔒 鎖定分類不覆寫");
        });

        if form.category == EntityCategory::Person {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new("  性別：")
                        .size(12.0 * scale)
                        .color(palette.fg_muted.to_egui()),
                );
                for g in [
                    EntityGender::Unknown,
                    EntityGender::Male,
                    EntityGender::Female,
                    EntityGender::Other,
                ] {
                    ui.selectable_value(&mut form.gender, g, g.label_zh());
                }
                ui.label(
                    egui::RichText::new("｜關係：")
                        .size(12.0 * scale)
                        .color(palette.fg_muted.to_egui()),
                );
                for rel in [
                    SocialRelation::Skip,
                    SocialRelation::FamilyElder,
                    SocialRelation::Spouse,
                    SocialRelation::JuniorChild,
                    SocialRelation::FriendPeer,
                    SocialRelation::Colleague,
                    SocialRelation::SuperiorClient,
                    SocialRelation::PublicFigure,
                ] {
                    ui.selectable_value(&mut form.relation, rel, rel.label_zh());
                }
            });

            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new("  出生西元年（選填）：")
                        .size(12.0 * scale)
                        .color(palette.fg_muted.to_egui()),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut form.birth_year_str)
                        .desired_width(68.0 * scale)
                        .hint_text("如 1982"),
                );

                if form.relation == SocialRelation::PublicFigure {
                    ui.label(
                        egui::RichText::new("現任職稱／領域（選填）：")
                            .size(12.0 * scale)
                            .color(palette.fg_muted.to_egui()),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut form.title_hint)
                            .desired_width(140.0 * scale)
                            .hint_text("如 立法委員、導演"),
                    );
                    if ui
                        .button("🌐 從維基百科帶入簡介")
                        .on_hover_text(
                            "僅在主動按下時單次查詢公開維基百科摘要，絕不於背景自動傳送",
                        )
                        .clicked()
                    {
                        match fetch_zh_wiki_person_hint(word_for_wiki) {
                            Ok(hint) => {
                                if hint.gender != EntityGender::Unknown {
                                    form.gender = hint.gender;
                                }
                                if hint.birth_year > 0 {
                                    form.birth_year_str = hint.birth_year.to_string();
                                }
                                if !hint.title_hint.is_empty() {
                                    form.title_hint = hint.title_hint.clone();
                                }
                                wiki_feedback = Some(Ok(format!(
                                    "已帶入「{}」維基公開簡介：{}",
                                    word_for_wiki.trim(),
                                    hint.summary
                                )));
                            }
                            Err(e) => {
                                wiki_feedback = Some(Err(e));
                            }
                        }
                    }
                }
            });
        }
        wiki_feedback
    }

    fn format_sem_badge(sem: &UserSemEntry) -> String {
        if sem.is_official_managed() {
            return "[ 官方已收錄 ]".to_string();
        }
        let mut parts: Vec<String> = Vec::new();
        if sem.category() != EntityCategory::Unknown {
            let mut label = sem.category().label_zh().to_string();
            if sem.category() == EntityCategory::Person {
                if sem.gender() != EntityGender::Unknown {
                    label.push_str(&format!("·{}", sem.gender().label_zh()));
                }
                if sem.relation() != SocialRelation::Skip {
                    label.push_str(&format!("·{}", sem.relation().label_zh()));
                }
                if !sem.title_hint.is_empty() {
                    label.push_str(&format!("({})", sem.title_hint));
                }
                if sem.birth_year > 0 {
                    label.push_str(&format!(" {}", sem.birth_year));
                }
            }
            parts.push(label);
        }
        let state_badge = match sem.state {
            ProfileState::Confirmed => "✅ 已收斂".to_string(),
            ProfileState::DualPos => "🔀 兼類".to_string(),
            ProfileState::UserLocked => "🔒 鎖定".to_string(),
            ProfileState::Tentative if sem.obs_count > 0 => {
                format!("✨ 學習中({})", sem.obs_count)
            }
            ProfileState::Tentative => String::new(),
        };
        if !state_badge.is_empty() {
            parts.push(state_badge);
        }
        parts.join(" ")
    }

    fn run_official_takeover_reconcile(&mut self) {
        let mut mgr = ruhi::lexicon::LexiconManager::new();
        let core_bin = self.data_dir.join("lexicon_core.bin");
        let core_tsv = self.data_dir.join("lexicon_core.tsv");
        let loaded = if core_bin.is_file() {
            mgr.load_core_mmap(&core_bin, core_tsv.is_file().then_some(core_tsv.as_path()))
                .is_ok()
        } else {
            false
        };
        if !loaded && core_tsv.is_file() {
            if let Some(p) = core_tsv.to_str() {
                let _ = mgr.load_tsv_direct(p, "core");
            }
        }
        let pairs: Vec<(String, String)> = self
            .user_dict_doc
            .entries
            .iter()
            .map(|e| (e.word.clone(), e.bopomofo.clone()))
            .collect();
        let pair_refs: Vec<(&str, &str)> = pairs
            .iter()
            .map(|(w, b)| (w.as_str(), b.as_str()))
            .collect();
        let report = reconcile_official_managed_takeover(&mut self.user_sem_doc, &pair_refs, |w, b| {
            mgr.has_official_core_entry(w, b)
        });
        let marked = report.marked_official.len();
        let priv_skip = report.skipped_private.len();
        if marked > 0 {
            self.save_user_dict_with_toast(&format!(
                "官方接管檢查完成：標記 {marked} 筆「官方已收錄」（原字詞條完整保留；私人保護略過 {priv_skip} 筆）。"
            ));
        } else {
            self.shell.toasts.info(format!(
                "目前無新增需接管詞條（既有官方接管 {} 筆，私人關係保護 {priv_skip} 筆）。",
                report.already_managed
            ));
        }
    }

    fn cleanup_official_managed_user_dict(&mut self) {
        let managed = list_official_managed_words(&self.user_sem_doc);
        if managed.is_empty() {
            self.shell.toasts.info("目前無標記「官方已收錄」的自訂詞條可清理。");
            return;
        }
        let before = self.user_dict_doc.entries.len();
        self.user_dict_doc.entries.retain(|e| {
            !self
                .user_sem_doc
                .get(&e.word, &e.bopomofo)
                .is_some_and(|sem| sem.is_official_managed())
        });
        for (w, b) in &managed {
            self.user_sem_doc.remove(w, b);
        }
        let removed = before.saturating_sub(self.user_dict_doc.entries.len());
        self.user_dict_editing_idx = None;
        self.save_user_dict_with_toast(&format!(
            "已清理 {removed} 筆「官方已收錄」的本機冗餘詞條。"
        ));
    }

    fn render_user_dict_page(&mut self, ui: &mut egui::Ui) {
        let palette = self.shell.palette;
        let scale = self.shell.ui_scale;

        // 工具列：遵循 rud() 流動折行與單詞不折散
        ui.group(|ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new("🔍 搜尋詞彙 / 注音 / 縮略碼：").strong());
                let search_w = (220.0 * scale).min((ui.available_width() - 40.0).max(140.0));
                ui.add(
                    egui::TextEdit::singleline(&mut self.user_dict_search)
                        .desired_width(search_w)
                        .hint_text("輸入詞彙或縮略碼，如 cdr"),
                );
                if !self.user_dict_search.is_empty() && ui.button("✕ 清除篩選").clicked() {
                    self.user_dict_search.clear();
                    self.user_dict_focus_word.clear();
                }
                if ui.button("🔄 重新載入").clicked() {
                    self.user_dict_editing_idx = None;
                    self.reload_user_dict_from_disk();
                    self.shell.toasts.info("已從磁碟重新載入 user_dict.tsv。");
                }
                if ui.button("🗑 清理重複詞條").clicked() {
                    let removed = deduplicate_entries(&mut self.user_dict_doc);
                    if removed > 0 {
                        self.user_dict_editing_idx = None;
                        self.save_user_dict_with_toast(&format!(
                            "已合併並清理 {removed} 筆重複詞條。"
                        ));
                    } else {
                        self.shell.toasts.info("目前無重複詞條需要清理。");
                    }
                }
                if ui.button("📥 匯入 TSV").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("TSV / 文字檔", &["tsv", "txt"])
                        .pick_file()
                    {
                        match std::fs::read_to_string(&path) {
                            Ok(raw) => {
                                let (added, merged) =
                                    import_tsv_merge(&mut self.user_dict_doc, &raw);
                                self.save_user_dict_with_toast(&format!(
                                    "匯入完成：新增 {added} 筆、合併更新 {merged} 筆。"
                                ));
                            }
                            Err(e) => {
                                self.shell.toasts.error(format!("讀取匯入檔案失敗：{e}"));
                            }
                        }
                    }
                }
                if ui.button("📤 匯出 TSV").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_file_name("user_dict_export.tsv")
                        .add_filter("TSV 詞庫檔", &["tsv", "txt"])
                        .save_file()
                    {
                        let content = format_user_dict(&self.user_dict_doc);
                        match std::fs::write(&path, content.as_bytes()) {
                            Ok(()) => {
                                self.shell.toasts.success(format!(
                                    "已匯出至 {}",
                                    path.display()
                                ));
                            }
                            Err(e) => {
                                self.shell.toasts.error(format!("匯出失敗：{e}"));
                            }
                        }
                    }
                }
                if ui.button("📄 以記事本開啟原檔").clicked() {
                    let _ = atg_lib::platform::open_text_file(&self.user_dict_path);
                }
                if ui.button("🔄 檢查官方詞庫接管").clicked() {
                    self.run_official_takeover_reconcile();
                }
                if ui.button("🗑 清理官方已收錄詞條").clicked() {
                    self.cleanup_official_managed_user_dict();
                }
                ui.checkbox(
                    &mut self.user_dict_hide_official_managed,
                    "👁️ 隱藏「官方已收錄」",
                );
            });

            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(format!(
                    "檔案位置：{}｜共 {} 筆詞條（修改後將自動由輸入法引擎熱重載，歐文詞彙可留空注音並設定縮略碼如 cdr，切換歐文模式輸入 cdr 後按 Tab 即展開）",
                    self.user_dict_path.display(),
                    self.user_dict_doc.entries.len()
                ))
                .size(12.0 * scale)
                .color(palette.fg_muted.to_egui()),
            );
        });

        ui.add_space(8.0);

        // 焦點 / 行內編輯卡片
        if let Some(edit_idx) = self.user_dict_editing_idx {
            if edit_idx < self.user_dict_doc.entries.len() {
                egui::Frame::NONE
                    .fill(palette.bg_surface.to_egui())
                    .stroke(egui::Stroke::new(1.5_f32, palette.accent.to_egui()))
                    .corner_radius(egui::CornerRadius::same(6))
                    .inner_margin(egui::Margin::symmetric(
                        (10.0 * scale).round() as i8,
                        (8.0 * scale).round() as i8,
                    ))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                egui::RichText::new(format!(
                                    "✏️ 正在編輯詞條：「{}」",
                                    self.user_dict_edit_word
                                ))
                                .strong()
                                .color(palette.accent.to_egui()),
                            );
                        });
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.label("詞彙：");
                            ui.add(
                                egui::TextEdit::singleline(&mut self.user_dict_edit_word)
                                    .desired_width(150.0 * scale),
                            );
                            ui.label("注音（歐文可留空）：");
                            ui.add(
                                egui::TextEdit::singleline(&mut self.user_dict_edit_bpm)
                                    .desired_width(190.0 * scale),
                            );
                            ui.label("權重：");
                            ui.add(
                                egui::TextEdit::singleline(&mut self.user_dict_edit_weight)
                                    .desired_width(64.0 * scale),
                            );
                        });
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.label("自訂縮略碼（以空白或逗號隔開，例：cdr c4d）：");
                            ui.add(
                                egui::TextEdit::singleline(&mut self.user_dict_edit_abbrevs)
                                    .desired_width(220.0 * scale)
                                    .hint_text("例如：cdr c4d"),
                            );
                            ui.label("備註：");
                            ui.add(
                                egui::TextEdit::singleline(&mut self.user_dict_edit_note)
                                    .desired_width(150.0 * scale),
                            );
                        });
                        ui.add_space(4.0);
                        let edit_word_for_wiki = self.user_dict_edit_word.clone();
                        let edit_wiki_res = Self::render_sem_prior_picker(
                            ui,
                            &mut self.user_dict_edit_sem,
                            &edit_word_for_wiki,
                            scale,
                            &palette,
                        );
                        if let Some(res) = edit_wiki_res {
                            match res {
                                Ok(msg) => {
                                    self.shell.toasts.success(msg);
                                }
                                Err(err) => {
                                    self.shell.toasts.error(err);
                                }
                            }
                        }
                        ui.add_space(6.0);

                        let mut save_clicked = false;
                        let mut delete_clicked = false;
                        let mut cancel_clicked = false;
                        ui.horizontal_wrapped(|ui| {
                            if ui.button("💾 儲存變更").clicked() {
                                save_clicked = true;
                            }
                            if ui.button("🗑️ 刪除此詞條").clicked() {
                                delete_clicked = true;
                            }
                            if ui.button("取消").clicked() {
                                cancel_clicked = true;
                            }
                        });

                        if save_clicked {
                            let new_word = self.user_dict_edit_word.trim().to_string();
                            if new_word.is_empty() {
                                self.shell.toasts.error("詞彙名稱不可為空！");
                            } else {
                                let dup_elsewhere = self
                                    .user_dict_doc
                                    .entries
                                    .iter()
                                    .enumerate()
                                    .any(|(i, e)| i != edit_idx && e.word == new_word);
                                if dup_elsewhere {
                                    self.shell.toasts.error(format!(
                                        "詞彙「{new_word}」已存在，請直接編輯該列或先清理重複。"
                                    ));
                                } else {
                                    let norm_bpm = if self.user_dict_edit_bpm.trim().is_empty() {
                                        String::new()
                                    } else {
                                        ruhi::lexicon::LexiconEntry::normalize_bpm(
                                            self.user_dict_edit_bpm.trim(),
                                        )
                                    };
                                    let auto_hc =
                                        ruhi::lexicon::LexiconEntry::extract_bpm_headcode(&norm_bpm);
                                    let weight = self
                                        .user_dict_edit_weight
                                        .trim()
                                        .parse::<u32>()
                                        .unwrap_or_else(|_| calculate_safe_weight(&new_word))
                                        .clamp(1, 2000);
                                    let abbrevs = parse_abbrev_input(&self.user_dict_edit_abbrevs);
                                    let note = if self.user_dict_edit_note.trim().is_empty() {
                                        "Settings-UI".to_string()
                                    } else {
                                        self.user_dict_edit_note.trim().to_string()
                                    };
                                    if let Some(slot) = self.user_dict_doc.entries.get_mut(edit_idx) {
                                        let old_word = slot.word.clone();
                                        let old_bpm = slot.bopomofo.clone();
                                        slot.word = new_word.clone();
                                        slot.bopomofo = norm_bpm.clone();
                                        slot.weight = weight;
                                        slot.headcode = auto_hc;
                                        slot.custom_abbrevs = abbrevs;
                                        slot.note = note;
                                        if old_word != new_word || old_bpm != norm_bpm {
                                            self.user_sem_doc.remove(&old_word, &old_bpm);
                                        }
                                    }
                                    self.user_dict_edit_sem.apply_to_profile(
                                        &mut self.user_sem_doc,
                                        &new_word,
                                        &norm_bpm,
                                    );
                                    self.user_dict_focus_word = new_word.clone();
                                    self.user_dict_editing_idx = None;
                                    self.save_user_dict_with_toast(&format!(
                                        "已儲存「{new_word}」設定與自訂縮略碼。"
                                    ));
                                }
                            }
                        } else if delete_clicked {
                            let removed = self.user_dict_doc.entries.remove(edit_idx);
                            self.user_sem_doc.remove(&removed.word, &removed.bopomofo);
                            self.user_dict_editing_idx = None;
                            if self.user_dict_focus_word == removed.word {
                                self.user_dict_focus_word.clear();
                            }
                            self.save_user_dict_with_toast(&format!(
                                "已從自訂詞庫刪除「{}」。",
                                removed.word
                            ));
                        } else if cancel_clicked {
                            self.user_dict_editing_idx = None;
                        }
                    });
                ui.add_space(8.0);
            } else {
                self.user_dict_editing_idx = None;
            }
        }

        // 新增詞條區塊
        ui.group(|ui| {
            ui.label(egui::RichText::new("➕ 新增自訂詞彙與縮略碼").strong());
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("詞彙：");
                ui.add(
                    egui::TextEdit::singleline(&mut self.user_dict_new_word)
                        .desired_width(140.0 * scale)
                        .hint_text("如 CorelDRAW"),
                );
                ui.label("注音（歐文可留空）：");
                ui.add(
                    egui::TextEdit::singleline(&mut self.user_dict_new_bpm)
                        .desired_width(170.0 * scale)
                        .hint_text("中文詞填入注音"),
                );
                ui.label("自訂縮略碼：");
                ui.add(
                    egui::TextEdit::singleline(&mut self.user_dict_new_abbrevs)
                        .desired_width(150.0 * scale)
                        .hint_text("如 cdr c4d"),
                );
                ui.label("備註：");
                ui.add(
                    egui::TextEdit::singleline(&mut self.user_dict_new_note)
                        .desired_width(110.0 * scale)
                        .hint_text("選填"),
                );
                if ui.button("➕ 新增詞條").clicked() {
                    let word = self.user_dict_new_word.trim().to_string();
                    if word.is_empty() {
                        self.shell.toasts.error("請先輸入詞彙名稱！");
                    } else if self.user_dict_doc.entries.iter().any(|e| e.word == word) {
                        self.shell.toasts.info(format!(
                            "「{word}」已存在，已為您自動開啟該列編輯。"
                        ));
                        self.focus_user_dict_word(&word);
                    } else {
                        let norm_bpm = if self.user_dict_new_bpm.trim().is_empty() {
                            String::new()
                        } else {
                            ruhi::lexicon::LexiconEntry::normalize_bpm(
                                self.user_dict_new_bpm.trim(),
                            )
                        };
                        let auto_hc =
                            ruhi::lexicon::LexiconEntry::extract_bpm_headcode(&norm_bpm);
                        let weight = calculate_safe_weight(&word);
                        let abbrevs = parse_abbrev_input(&self.user_dict_new_abbrevs);
                        let note = if self.user_dict_new_note.trim().is_empty() {
                            "Settings-UI".to_string()
                        } else {
                            self.user_dict_new_note.trim().to_string()
                        };
                        self.user_dict_doc.entries.push(UserDictEntry {
                            word: word.clone(),
                            bopomofo: norm_bpm.clone(),
                            weight,
                            category: "user".to_string(),
                            note,
                            headcode: auto_hc,
                            custom_abbrevs: abbrevs,
                        });
                        self.user_dict_new_sem.apply_to_profile(
                            &mut self.user_sem_doc,
                            &word,
                            &norm_bpm,
                        );
                        self.user_dict_new_word.clear();
                        self.user_dict_new_bpm.clear();
                        self.user_dict_new_abbrevs.clear();
                        self.user_dict_new_note.clear();
                        self.user_dict_new_sem.clear();
                        self.save_user_dict_with_toast(&format!("已新增自訂詞「{word}」。"));
                    }
                }
            });
            ui.add_space(4.0);
            let new_word_for_wiki = self.user_dict_new_word.clone();
            let new_wiki_res = Self::render_sem_prior_picker(
                ui,
                &mut self.user_dict_new_sem,
                &new_word_for_wiki,
                scale,
                &palette,
            );
            if let Some(res) = new_wiki_res {
                match res {
                    Ok(msg) => {
                        self.shell.toasts.success(msg);
                    }
                    Err(err) => {
                        self.shell.toasts.error(err);
                    }
                }
            }
        });

        ui.add_space(8.0);

        // 詞條清冊
        let query = self.user_dict_search.trim().to_ascii_lowercase();
        let filtered_indices: Vec<usize> = self
            .user_dict_doc
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                if self.user_dict_hide_official_managed
                    && self
                        .user_sem_doc
                        .get(&e.word, &e.bopomofo)
                        .is_some_and(|sem| sem.is_official_managed())
                {
                    return false;
                }
                if query.is_empty() {
                    return true;
                }
                e.word.to_ascii_lowercase().contains(&query)
                    || e.bopomofo.to_ascii_lowercase().contains(&query)
                    || e.headcode.to_ascii_lowercase().contains(&query)
                    || e.note.to_ascii_lowercase().contains(&query)
                    || e.custom_abbrevs
                        .iter()
                        .any(|ab| ab.to_ascii_lowercase().contains(&query))
            })
            .map(|(i, _)| i)
            .collect();

        ui.label(
            egui::RichText::new(format!(
                "詞條清單：顯示 {} / 共 {} 筆",
                filtered_indices.len(),
                self.user_dict_doc.entries.len()
            ))
            .strong(),
        );
        ui.add_space(4.0);

        let mut action_edit: Option<usize> = None;
        let mut action_delete: Option<usize> = None;
        let mut action_revert_official: Option<usize> = None;

        if filtered_indices.is_empty() {
            ui.label(
                egui::RichText::new("目前無符合條件的自訂詞條。")
                    .color(palette.fg_muted.to_egui()),
            );
        } else {
            for idx in filtered_indices {
                let entry = &self.user_dict_doc.entries[idx];
                let is_focused = !self.user_dict_focus_word.is_empty()
                    && entry.word == self.user_dict_focus_word;
                let border_col = if is_focused {
                    palette.accent.to_egui()
                } else {
                    palette.border.to_egui()
                };
                egui::Frame::NONE
                    .fill(palette.bg_surface.to_egui())
                    .stroke(egui::Stroke::new(
                        if is_focused { 1.5_f32 } else { 1.0_f32 },
                        border_col,
                    ))
                    .corner_radius(egui::CornerRadius::same(5))
                    .inner_margin(egui::Margin::symmetric(
                        (8.0 * scale).round() as i8,
                        (6.0 * scale).round() as i8,
                    ))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                egui::RichText::new(&entry.word)
                                    .size(14.5 * scale)
                                    .strong()
                                    .color(if is_focused {
                                        palette.accent.to_egui()
                                    } else {
                                        palette.fg_bright.to_egui()
                                    }),
                            );
                            if !entry.bopomofo.is_empty() {
                                ui.label(
                                    egui::RichText::new(format!("[{}]", entry.bopomofo))
                                        .color(palette.fg_muted.to_egui()),
                                );
                            } else {
                                ui.label(
                                    egui::RichText::new("[歐文/無注音]")
                                        .color(palette.fg_muted.to_egui()),
                                );
                            }
                            if !entry.headcode.is_empty() {
                                ui.label(
                                    egui::RichText::new(format!("頭碼：{}", entry.headcode))
                                        .size(12.0 * scale)
                                        .color(palette.fg_main.to_egui()),
                                );
                            }
                            if !entry.custom_abbrevs.is_empty() {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "縮略碼：{}",
                                        entry.custom_abbrevs.join(" / ")
                                    ))
                                    .size(12.5 * scale)
                                    .strong()
                                    .color(palette.accent.to_egui()),
                                );
                            }
                            ui.label(
                                egui::RichText::new(format!(
                                    "權重 {} · {}",
                                    entry.weight, entry.note
                                ))
                                .size(11.5 * scale)
                                .color(palette.fg_muted.to_egui()),
                            );
                            if let Some(sem) = self.user_sem_doc.get(&entry.word, &entry.bopomofo) {
                                let badge = Self::format_sem_badge(sem);
                                if !badge.is_empty() {
                                    ui.label(
                                        egui::RichText::new(badge)
                                            .size(11.5 * scale)
                                            .color(if sem.is_official_managed() {
                                                palette.fg_muted.to_egui()
                                            } else {
                                                palette.accent.to_egui()
                                            }),
                                    );
                                }
                                if sem.is_official_managed() && ui.button("↩️ 改回本機自訂").clicked() {
                                    action_revert_official = Some(idx);
                                }
                            }
                            if ui.button("✏️ 編輯").clicked() {
                                action_edit = Some(idx);
                            }
                            if ui.button("🗑️ 刪除").clicked() {
                                action_delete = Some(idx);
                            }
                        });
                    });
                ui.add_space(4.0);
            }
        }

        if let Some(idx) = action_edit {
            self.begin_editing_user_dict_idx(idx);
        } else if let Some(idx) = action_revert_official {
            if let Some(e) = self.user_dict_doc.entries.get(idx).cloned() {
                if revert_to_local_custom(&mut self.user_sem_doc, &e.word, &e.bopomofo) {
                    self.save_user_dict_with_toast(&format!(
                        "已將「{}」改回本機自訂並鎖定覆寫。",
                        e.word
                    ));
                }
            }
        } else if let Some(idx) = action_delete {
            if idx < self.user_dict_doc.entries.len() {
                let removed = self.user_dict_doc.entries.remove(idx);
                self.user_sem_doc.remove(&removed.word, &removed.bopomofo);
                if self.user_dict_editing_idx == Some(idx) {
                    self.user_dict_editing_idx = None;
                }
                self.save_user_dict_with_toast(&format!(
                    "已從自訂詞庫刪除「{}」。",
                    removed.word
                ));
                self.rescan_personal_memory();
            }
        }

        ui.add_space(12.0);
        ui.separator();
        ui.add_space(8.0);

        ui.group(|ui| {
            ui.heading("💡 本機個人記憶定著提煉（純確定性演算法，零雲端）");
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(format!(
                    "掃描本機近期記憶（{} 筆快取紀錄、{} 筆加詞事件），經個資過濾與 30 天半衰期統計，讓常打的個人搭配永久定著並留存可還原快照。",
                    self.distill_report.cache_rows_scanned,
                    self.distill_report.event_rows_scanned
                ))
                .size(12.0 * scale)
                .color(palette.fg_muted.to_egui()),
            );
            ui.add_space(6.0);

            let mut do_rescan = false;
            let mut do_promote = false;
            ui.horizontal_wrapped(|ui| {
                ui.label("最低命中次數：");
                if ui
                    .add(
                        egui::DragValue::new(&mut self.distill_min_hits)
                            .range(1..=10)
                            .speed(0.1),
                    )
                    .changed()
                {
                    do_rescan = true;
                }
                ui.label("最低強度：");
                if ui
                    .add(
                        egui::DragValue::new(&mut self.distill_min_strength)
                            .range(1.0_f32..=16.0_f32)
                            .speed(0.25),
                    )
                    .changed()
                {
                    do_rescan = true;
                }
                if ui.button("🔍 重新掃描本機記憶").clicked() {
                    do_rescan = true;
                }
                let selected_count = self
                    .distill_report
                    .bigrams
                    .iter()
                    .filter(|b| b.selected)
                    .count();
                if ui
                    .add_enabled(
                        selected_count > 0,
                        egui::Button::new(format!(
                            "✨ 晉升勾選搭配至永久個人轉移表 ({selected_count})"
                        )),
                    )
                    .clicked()
                {
                    do_promote = true;
                }
            });

            if do_rescan {
                self.rescan_personal_memory();
            }

            if do_promote {
                let payload: Vec<Value> = self
                    .distill_report
                    .bigrams
                    .iter()
                    .filter(|b| b.selected)
                    .map(|b| {
                        json!({
                            "prev": b.prev,
                            "next": b.next,
                            "recommended_score": b.recommended_score
                        })
                    })
                    .collect();
                let res = self.sync_client.promote_personal_bigrams(&payload);
                let msg = res
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("個人搭配晉升完成");
                if res.get("status").and_then(Value::as_str) == Some("ok") {
                    self.shell.toasts.success(msg.to_string());
                    self.refresh_tailcat_snapshots();
                    self.rescan_personal_memory();
                } else {
                    self.shell.toasts.error(msg.to_string());
                }
            }

            ui.add_space(6.0);
            if self.distill_report.bigrams.is_empty() {
                ui.label(
                    egui::RichText::new("目前無符合門檻的新增個人二元搭配建議（可於日常持續打字累積，或適度調降門檻重新掃描）。")
                        .color(palette.fg_muted.to_egui()),
                );
            } else {
                for b in &mut self.distill_report.bigrams {
                    ui.horizontal_wrapped(|ui| {
                        ui.checkbox(
                            &mut b.selected,
                            egui::RichText::new(format!("{} ➔ {}", b.prev, b.next)).strong(),
                        );
                        ui.label(
                            egui::RichText::new(format!(
                                "命中 {} 次｜衰減強度 {:.2}｜建議安全權重 {:.1}（{}）",
                                b.hits, b.decayed_strength, b.recommended_score, b.source_kind
                            ))
                            .size(12.0 * scale)
                            .color(palette.fg_muted.to_egui()),
                        );
                    });
                }
            }

            if !self.distill_report.recent_words.is_empty() {
                ui.add_space(8.0);
                ui.label(egui::RichText::new("近期高頻未登錄詞建議：").strong());
                let mut bring_word: Option<(String, String)> = None;
                for rw in &self.distill_report.recent_words {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            egui::RichText::new(&rw.word)
                                .strong()
                                .color(palette.accent.to_egui()),
                        );
                        if !rw.headcode.is_empty() {
                            ui.label(format!("頭碼：{}", rw.headcode));
                        }
                        ui.label(format!("命中 {} 次", rw.hits));
                        if !rw.context_hint.is_empty() {
                            ui.label(
                                egui::RichText::new(format!("語境：「{}」", rw.context_hint))
                                    .size(12.0 * scale)
                                    .color(palette.fg_muted.to_egui()),
                            );
                        }
                        if ui.button("➕ 加入自訂詞庫").clicked() {
                            bring_word = Some((rw.word.clone(), rw.context_hint.clone()));
                        }
                    });
                }
                if let Some((word, ctx_hint)) = bring_word {
                    self.user_dict_new_word = word.clone();
                    self.user_dict_new_bpm.clear();
                    self.user_dict_new_abbrevs.clear();
                    self.user_dict_new_note = if ctx_hint.is_empty() {
                        "個人記憶建議".to_string()
                    } else {
                        "個人記憶".to_string()
                    };
                    self.shell.toasts.info(format!(
                        "已將「{word}」帶入上方新增詞條欄位，請確認注音或縮略碼後點選「➕ 新增詞條」。"
                    ));
                }
            }
        });
    }

    /// 偏好設定中心內嵌之「獨立 AI 語意調校工作室」啟動面板（將複雜開發者工作室解耦為獨立桌面視窗與獨立 Web 介面）
    fn render_ai_privacy_page(&mut self, ui: &mut egui::Ui) {
        let palette = self.shell.palette;

        ui.group(|ui| {
            ui.heading("啟發式個資過濾閘門 (Heuristic PII Filter)");
            ui.add_space(6.0);
            if two_tier_checkbox(
                ui,
                &mut self.settings.ai_and_privacy.zero_pii_gateway,
                "啟用啟發式個資過濾閘門",
                "自動攔截含電子郵件、網址、電話、連續數字、身分證字號與門牌地址之句子；在 Win32 與 TSF InputScope 密碼欄位中全面直通且絕不記錄任何修訂。",
                &palette,
            ) {
                self.auto_save_settings_quiet();
            }
        });

        ui.add_space(10.0);

        ui.group(|ui| {
            ui.heading("☁️ 匿名改字紀錄與雲端語意進化回饋（預設關閉，隨時可更改）");
            ui.add_space(6.0);

            if two_tier_checkbox(
                ui,
                &mut self.settings.ai_and_privacy.telemetry_consent,
                "同意在手動改字時記錄匿名對照句，並定期回傳至官方雲端資料表供語意調校",
                "打字手動改字時僅將「原始錯誤句 vs. 手動修正後正確句」寫入本機紀錄檔（絕不在本地盲目修改權重），並經啟發式個資過濾後依下方設定週期回傳。",
                &palette,
            ) {
                self.auto_save_settings_quiet();
            }

            ui.add_space(6.0);
            ui.label(egui::RichText::new("回傳週期設定（隨時可切換）：").strong());
            let mut schedule_changed = false;
            if two_tier_radio(
                ui,
                &mut self.settings.ai_and_privacy.upload_schedule,
                "weekly".to_string(),
                "每週自動回傳（預設推薦）",
                "每滿 7 天於開啟設定中心或執行背景同步時，自動將累積之匿名改字雙句回傳至雲端試算表並清空本機暫存。",
                &palette,
            ) {
                schedule_changed = true;
            }
            if two_tier_radio(
                ui,
                &mut self.settings.ai_and_privacy.upload_schedule,
                "daily".to_string(),
                "每日自動回傳",
                "每滿 24 小時自動將累積之匿名改字雙句回傳至雲端試算表。",
                &palette,
            ) {
                schedule_changed = true;
            }
            if two_tier_radio(
                ui,
                &mut self.settings.ai_and_privacy.upload_schedule,
                "manual".to_string(),
                "僅手動點擊回傳",
                "平時僅記錄於本機，唯有當您點擊下方「立即回傳至雲端資料表」按鈕時方才傳送。",
                &palette,
            ) {
                schedule_changed = true;
            }
            if two_tier_radio(
                ui,
                &mut self.settings.ai_and_privacy.upload_schedule,
                "disabled".to_string(),
                "完全關閉回傳",
                "停止任何雲端回傳動作。",
                &palette,
            ) {
                schedule_changed = true;
            }
            if schedule_changed {
                self.auto_save_settings_quiet();
            }

            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("雲端試算表 Webhook 網址：");
                let field_w = (420.0 * self.shell.ui_scale)
                    .min((ui.available_width() - 24.0 * self.shell.ui_scale).max(160.0));
                if ui
                    .add(
                        egui::TextEdit::singleline(
                            &mut self.settings.ai_and_privacy.cloud_sheet_webhook_url,
                        )
                        .desired_width(field_w),
                    )
                    .changed()
                {
                    self.auto_save_settings_quiet();
                }
                if ui.button("↺ 還原官方網址").clicked() {
                    self.settings.ai_and_privacy.cloud_sheet_webhook_url =
                        ruhi_settings::config_sync::resolve_cloud_sheet_webhook_url("");
                    self.auto_save_settings_quiet();
                }
            });

            let pending_revs = self.sync_client.load_local_pending_revisions();
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(format!(
                    "📊 目前本機待回傳改字紀錄：{} 筆（儲存於 data/pending_revisions.json 與 user_revision_pairs.txt）",
                    pending_revs.len()
                ))
                .color(palette.fg_muted.to_egui()),
            );

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button("☁️ 立即回傳至雲端資料表").clicked() {
                    let res = self.sync_client.upload_revisions_to_cloud_sheet(
                        &self.settings.ai_and_privacy.cloud_sheet_webhook_url,
                        self.settings.ai_and_privacy.zero_pii_gateway,
                    );
                    let msg = res
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("已執行雲端回傳");
                    if res.get("status").and_then(Value::as_str) == Some("ok") {
                        if let Some(ts) = res.get("timestamp").and_then(Value::as_u64) {
                            self.settings.ai_and_privacy.last_upload_timestamp = ts;
                            self.auto_save_settings_quiet();
                        }
                        self.shell.toasts.success(msg.to_string());
                    } else {
                        self.shell.toasts.info(msg.to_string());
                    }
                }
                if ui.button("📄 檢視本機改字紀錄檔").clicked() {
                    let pairs_txt = self.data_dir.join("user_revision_pairs.txt");
                    let target = if pairs_txt.is_file() {
                        pairs_txt
                    } else {
                        self.data_dir.join("pending_revisions.json")
                    };
                    let _ = atg_lib::platform::open_text_file(&target);
                }
                if ui.button("🗑️ 清空本機待回傳紀錄").clicked() {
                    let cleared = self.sync_client.clear_local_pending_revisions();
                    self.shell
                        .toasts
                        .info(format!("已清空本機 {} 筆待回傳改字紀錄。", cleared));
                }
            });
        });

        ui.add_space(10.0);

        ui.group(|ui| {
            ui.heading("🌐 Opt-In 匿名群集詞庫演化（預設完全離線，零原始句子）");
            ui.add_space(6.0);

            if two_tier_checkbox(
                ui,
                &mut self.settings.ai_and_privacy.crowd_lexicon_opt_in,
                "匿名協助公共詞庫演化（Opt-In，預設關閉）",
                "僅針對已收斂之公開新詞、品牌、地名與公開名人標記匯出「詞形、注音、詞性分布與語素遮罩」；私人親友／同事／上司與門牌地址 100% 攔截，絕不含任何原始句子、使用者 ID、時間戳或裝置指紋。",
                &palette,
            ) {
                self.auto_save_settings_quiet();
            }

            let audit = audit_privacy_counts(&self.user_sem_doc);
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(format!(
                    "🛡️ 隱私白名單稽核：可匯出公共詞 {} 筆｜已攔截私人詞 {} 筆｜未收斂觀察 {} 筆｜官方已接管 {} 筆",
                    audit.eligible_public,
                    audit.blocked_private,
                    audit.blocked_tentative,
                    audit.blocked_official_managed,
                ))
                .color(palette.fg_muted.to_egui()),
            );

            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                let preview_label = if self.crowd_preview_expanded {
                    "🔽 收合待送公共詞預覽清單"
                } else {
                    "📋 檢視本次擬匿名送出的公共詞清單"
                };
                if ui.button(preview_label).clicked() {
                    self.crowd_preview_expanded = !self.crowd_preview_expanded;
                }
                let opt_in = self.settings.ai_and_privacy.crowd_lexicon_opt_in;
                if ui
                    .add_enabled(opt_in, egui::Button::new("📤 匯出匿名抽象統計封包 (JSON)"))
                    .on_disabled_hover_text("預設完全離線：需先勾選上方 Opt-In 開關方可匯出")
                    .clicked()
                {
                    let seed = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_nanos() as u64)
                        .unwrap_or(1);
                    let batch = build_anonymous_export_batch(
                        &self.user_sem_doc,
                        &self.crowd_excluded_words,
                        seed,
                    );
                    if batch.items.is_empty() {
                        self.shell
                            .toasts
                            .info("目前無通過篩選且未排除之已收斂公共詞可供匯出。");
                    } else if let Some(path) = rfd::FileDialog::new()
                        .set_file_name("ruhi_crowd_contribution_batch.json")
                        .add_filter("JSON", &["json"])
                        .save_file()
                    {
                        match serde_json::to_string_pretty(&batch) {
                            Ok(payload) => match std::fs::write(&path, payload.as_bytes()) {
                                Ok(()) => {
                                    self.shell.toasts.success(format!(
                                        "已隨機打亂順序匯出 {} 筆零隱私抽象統計封包至 {}",
                                        batch.items.len(),
                                        path.display()
                                    ));
                                }
                                Err(e) => {
                                    self.shell.toasts.error(format!("匯出寫檔失敗：{e}"));
                                }
                            },
                            Err(e) => {
                                self.shell.toasts.error(format!("JSON 序列化失敗：{e}"));
                            }
                        }
                    }
                }
            });

            if self.crowd_preview_expanded {
                ui.add_space(4.0);
                let preview_items: Vec<_> = self
                    .user_sem_doc
                    .entries
                    .iter()
                    .filter_map(|e| entry_to_crowd_contribution(e))
                    .collect();
                if preview_items.is_empty() {
                    ui.label(
                        egui::RichText::new("（目前沒有符合公共收斂條件之待匯出詞條）")
                            .color(palette.fg_muted.to_egui()),
                    );
                } else {
                    for item in preview_items {
                        let mut include = !self.crowd_excluded_words.contains(&item.word);
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .checkbox(
                                    &mut include,
                                    format!(
                                        "{} [{}] · {} · {}",
                                        item.word,
                                        item.bopomofo,
                                        item.entity_category,
                                        item.convergence_state
                                    ),
                                )
                                .changed()
                            {
                                if include {
                                    self.crowd_excluded_words.remove(&item.word);
                                } else {
                                    self.crowd_excluded_words.insert(item.word.clone());
                                }
                            }
                        });
                    }
                }
            }
        });

        ui.add_space(10.0);

        ui.group(|ui| {
            ui.heading("📡 Tailcat 官方詞庫熱同步與版本更新（含念舊相容模式）");
            ui.add_space(6.0);

            if two_tier_checkbox(
                ui,
                &mut self.settings.ai_and_privacy.tailcat_auto_sync,
                "啟用 Tailcat 官方語意規則與詞庫背景自動熱同步 (GitHub CDN ETag)",
                "依設定週期透過 HTTP ETag / 304 Not Modified 零流量檢查官方最新詞庫、破音字黑名單與二階語意規則，通過本機三層沙盒守門員後免重裝即時熱載入。",
                &palette,
            ) {
                self.auto_save_settings_quiet();
            }

            ui.add_space(6.0);
            ui.label(egui::RichText::new("主程式版本升級與念舊相容策略：").strong());
            let mut mode_changed = false;
            if two_tier_radio(
                ui,
                &mut self.settings.ai_and_privacy.tailcat_update_mode,
                "notify_confirm".to_string(),
                "🔔 詞庫自動熱更新 ＋ 核心新版通知（經我點擊同意後自動更新）【預設推薦】",
                "平時自動熱更新詞庫與語意規則；當發現新版主程式時彈出通知，經您點擊同意後自動下載安裝包並完成無縫升級。",
                &palette,
            ) {
                mode_changed = true;
            }
            if two_tier_radio(
                ui,
                &mut self.settings.ai_and_privacy.tailcat_update_mode,
                "auto_install".to_string(),
                "⚡ 全自動更新（預先授權同意：詞庫熱更新與新版主程式均自動下載安裝）",
                "發現新詞庫或新版主程式時均自動完成下載與升級，永遠維持最新語意核心。",
                &palette,
            ) {
                mode_changed = true;
            }
            if two_tier_radio(
                ui,
                &mut self.settings.ai_and_privacy.tailcat_update_mode,
                "lexicon_only".to_string(),
                "🏛️ 念舊模式（僅更新相容詞庫與語意規則，永不升級主程式）",
                "專為習慣現有主程式版本的使用者設計：照常享受所有向下相容的新詞彙與基礎語意修正；若未來出現需高版本主程式支援的新語法格式，將自動優雅略過，絕不報錯或崩潰。",
                &palette,
            ) {
                mode_changed = true;
            }
            if two_tier_radio(
                ui,
                &mut self.settings.ai_and_privacy.tailcat_update_mode,
                "manual".to_string(),
                "🖐️ 僅手動檢查更新",
                "僅在您點擊下方「立即從官方 Tailcat 頻道同步」按鈕時連線檢查。",
                &palette,
            ) {
                mode_changed = true;
            }
            if mode_changed {
                self.auto_save_settings_quiet();
            }

            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("官方 Tailcat 清單網址：");
                let field_w = (420.0 * self.shell.ui_scale)
                    .min((ui.available_width() - 24.0 * self.shell.ui_scale).max(160.0));
                if ui
                    .add(
                        egui::TextEdit::singleline(
                            &mut self.settings.ai_and_privacy.tailcat_feed_url,
                        )
                        .desired_width(field_w),
                    )
                    .changed()
                {
                    self.auto_save_settings_quiet();
                }
                if ui.button("↺ 還原官方網址").clicked() {
                    self.settings.ai_and_privacy.tailcat_feed_url =
                        ruhi_settings::config_sync::DEFAULT_TAILCAT_FEED_URL.to_string();
                    self.auto_save_settings_quiet();
                }
            });

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui
                    .button("🔄 立即從官方 Tailcat 頻道同步最新詞庫與檢查更新")
                    .clicked()
                {
                    let feed_url = self.settings.ai_and_privacy.tailcat_feed_url.clone();
                    let update_mode = self.settings.ai_and_privacy.tailcat_update_mode.clone();
                    self.sync_client.set_signature_policy(
                        self.settings.ai_and_privacy.tailcat_require_signature,
                        self.settings.ai_and_privacy.tailcat_trusted_pubkeys.clone(),
                    );
                    let res = self.sync_client.pull_community_rules_with_etag(&feed_url, true);
                    self.refresh_tailcat_snapshots();
                    let msg = res
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("Tailcat 同步檢查完成");
                    if res.get("status").and_then(Value::as_str) == Some("ok")
                        || res.get("status").and_then(Value::as_str) == Some("not_modified")
                    {
                        let now_ts = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_secs())
                            .unwrap_or(0);
                        self.settings.ai_and_privacy.last_tailcat_sync_timestamp = now_ts;
                        self.auto_save_settings_quiet();
                        self.shell.toasts.success(msg.to_string());
                        let _ = self.sync_client.handle_tailcat_version_upgrade(&res, &update_mode);
                    } else if res.get("status").and_then(Value::as_str) == Some("error") {
                        self.shell.toasts.error(msg.to_string());
                    } else {
                        self.shell.toasts.info(msg.to_string());
                    }
                }
            });

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(6.0);

            ui.label(
                egui::RichText::new("🔐 Tailcat Ed25519 數位簽章防線與匯入前自動快照還原")
                    .strong(),
            );
            ui.add_space(4.0);

            if two_tier_checkbox(
                ui,
                &mut self.settings.ai_and_privacy.tailcat_require_signature,
                "🔐 嚴格防投毒模式：僅允許通過 Ed25519 數位簽章驗證的 Tailcat 規則包",
                "勾選後，任何未附帶有效 Ed25519 簽章或公鑰未列入下方信任清單之規則包均會立即遭到拒絕；已簽章但遭竄改或公鑰不符者無論是否開啟嚴格模式一律拒收。",
                &palette,
            ) {
                self.auto_save_settings_quiet();
            }

            ui.add_space(6.0);
            ui.label(egui::RichText::new("受信任 Ed25519 簽章公鑰清單：").strong());
            let mut remove_key_idx: Option<usize> = None;
            if self.settings.ai_and_privacy.tailcat_trusted_pubkeys.is_empty() {
                ui.label(
                    egui::RichText::new("（尚未登錄受信任公鑰；可使用 tailcat_sign.exe keygen 產生並貼上 64 字元十六進位公鑰）")
                        .size(12.0 * self.shell.ui_scale)
                        .color(palette.fg_muted.to_egui()),
                );
            } else {
                for (k_idx, pk) in self
                    .settings
                    .ai_and_privacy
                    .tailcat_trusted_pubkeys
                    .iter()
                    .enumerate()
                {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(egui::RichText::new(pk).monospace());
                        if ui.button("移除").clicked() {
                            remove_key_idx = Some(k_idx);
                        }
                    });
                }
            }
            if let Some(idx) = remove_key_idx {
                self.settings.ai_and_privacy.tailcat_trusted_pubkeys.remove(idx);
                self.auto_save_settings_quiet();
                self.shell.toasts.info("已移除該受信任 Ed25519 公鑰。");
            }

            ui.horizontal_wrapped(|ui| {
                ui.label("新增公鑰：");
                let pk_w = (440.0 * self.shell.ui_scale)
                    .min((ui.available_width() - 90.0 * self.shell.ui_scale).max(160.0));
                ui.add(
                    egui::TextEdit::singleline(&mut self.tailcat_new_pubkey_input)
                        .desired_width(pk_w)
                        .hint_text("貼上 64 字元十六進位 Ed25519 公鑰"),
                );
                if ui.button("➕ 加入信任清單").clicked() {
                    let raw = self.tailcat_new_pubkey_input.trim();
                    if !is_valid_ed25519_pubkey_hex(raw) {
                        self.shell.toasts.error("公鑰格式無效，請確認為合法的 64 字元十六進位 Ed25519 公鑰！");
                    } else if let Some(norm) = normalize_ed25519_pubkey_hex(raw) {
                        if self
                            .settings
                            .ai_and_privacy
                            .tailcat_trusted_pubkeys
                            .contains(&norm)
                        {
                            self.shell.toasts.info("此公鑰已存在於信任清單。");
                        } else {
                            self.settings
                                .ai_and_privacy
                                .tailcat_trusted_pubkeys
                                .push(norm);
                            self.tailcat_new_pubkey_input.clear();
                            self.auto_save_settings_quiet();
                            self.shell.toasts.success("已新增受信任 Ed25519 公鑰。");
                        }
                    }
                }
            });

            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new("⏪ 匯入前自動快照與一鍵還原（最多保存最新 10 份）：")
                        .strong(),
                );
                if ui.button("🔄 重新整理快照清單").clicked() {
                    self.refresh_tailcat_snapshots();
                }
            });

            let mut rollback_sid: Option<String> = None;
            if self.tailcat_snapshots_cache.is_empty() {
                ui.label(
                    egui::RichText::new("（尚無 Tailcat 匯入快照；每次透過 Tailcat 寫入規則或詞彙前會自動留存備份）")
                        .size(12.0 * self.shell.ui_scale)
                        .color(palette.fg_muted.to_egui()),
                );
            } else {
                for snap in &self.tailcat_snapshots_cache {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(format!(
                            "• {}｜時間：{}｜版本：{}｜簽章狀態：{}",
                            snap.snapshot_id,
                            snap.created_at,
                            snap.package_version,
                            snap.signature_status
                        ));
                        if ui.button("⏪ 還原此快照").clicked() {
                            rollback_sid = Some(snap.snapshot_id.clone());
                        }
                    });
                }
            }
            if let Some(sid) = rollback_sid {
                let res = self.sync_client.rollback_tailcat_snapshot(&sid);
                let msg = res
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("快照還原作業完成");
                if res.get("status").and_then(Value::as_str) == Some("ok") {
                    self.shell.toasts.success(msg.to_string());
                } else {
                    self.shell.toasts.error(msg.to_string());
                }
            }
        });
    }

    fn decode_rlgo_layers(blob: &[u8], expected_layers: usize) -> Option<(usize, usize, Vec<Vec<u8>>)> {
        if blob.len() < 10 || &blob[0..4] != b"RLGO" {
            return None;
        }
        let w = u16::from_le_bytes([blob[4], blob[5]]) as usize;
        let h = u16::from_le_bytes([blob[6], blob[7]]) as usize;
        let layers_cnt = blob[8] as usize;
        if w == 0 || h == 0 || layers_cnt != expected_layers {
            return None;
        }
        let total = w.checked_mul(h)?;
        let mut cursor = 10usize;
        let mut layers = Vec::with_capacity(expected_layers);
        for _ in 0..expected_layers {
            let mut alphas = Vec::with_capacity(total);
            while alphas.len() < total {
                if cursor + 1 >= blob.len() {
                    return None;
                }
                let run = blob[cursor] as usize;
                let a = blob[cursor + 1];
                cursor += 2;
                if run == 0 || alphas.len() + run > total {
                    return None;
                }
                alphas.resize(alphas.len() + run, a);
            }
            layers.push(alphas);
        }
        Some((w, h, layers))
    }

    fn decode_studio_logo_premul_rgba(is_dark: bool) -> Option<(usize, usize, Vec<u8>)> {
        const RLE3: &[u8] = include_bytes!("../../assets/studio_logo_640x100.rle3");
        let (w, h, layers) = Self::decode_rlgo_layers(RLE3, 3)?;
        let total = w.checked_mul(h)?;

        let ink = if is_dark {
            [0xE8u32, 0xEE, 0xF8]
        } else {
            [0x2Fu32, 0x31, 0x8B]
        };
        let palette = [[0x00u32, 0xA2, 0xE9], [0xE4, 0x00, 0x82], ink];
        let mut out = vec![0u8; total * 4];
        for (layer_idx, rgb) in palette.iter().enumerate() {
            let alphas = &layers[layer_idx];
            for i in 0..total {
                let sa = alphas[i] as u32;
                if sa == 0 {
                    continue;
                }
                let off = i * 4;
                let sr = (rgb[0] * sa + 127) / 255;
                let sg = (rgb[1] * sa + 127) / 255;
                let sb = (rgb[2] * sa + 127) / 255;
                let inv = 255 - sa;
                out[off] = (sr + (out[off] as u32 * inv + 127) / 255).min(255) as u8;
                out[off + 1] = (sg + (out[off + 1] as u32 * inv + 127) / 255).min(255) as u8;
                out[off + 2] = (sb + (out[off + 2] as u32 * inv + 127) / 255).min(255) as u8;
                out[off + 3] = (sa + (out[off + 3] as u32 * inv + 127) / 255).min(255) as u8;
            }
        }
        Some((w, h, out))
    }

    fn decode_ruhi_icon_rgba(premultiplied: bool) -> Option<(usize, usize, Vec<u8>)> {
        const RLE1: &[u8] = include_bytes!("../../assets/ruhi_icon_128x128.rle1");
        let (w, h, layers) = Self::decode_rlgo_layers(RLE1, 1)?;
        let total = w.checked_mul(h)?;
        let alphas = &layers[0];
        let brand = [0xF5u32, 0x86, 0x34];
        let mut out = vec![0u8; total * 4];
        for (i, &sa_u8) in alphas.iter().enumerate() {
            if sa_u8 == 0 {
                continue;
            }
            let off = i * 4;
            if premultiplied {
                let sa = sa_u8 as u32;
                out[off] = ((brand[0] * sa + 127) / 255) as u8;
                out[off + 1] = ((brand[1] * sa + 127) / 255) as u8;
                out[off + 2] = ((brand[2] * sa + 127) / 255) as u8;
                out[off + 3] = sa_u8;
            } else {
                out[off] = brand[0] as u8;
                out[off + 1] = brand[1] as u8;
                out[off + 2] = brand[2] as u8;
                out[off + 3] = sa_u8;
            }
        }
        Some((w, h, out))
    }

    fn ensure_ruhi_icon_texture(&mut self, ctx: &egui::Context) -> Option<egui::TextureId> {
        if let Some(ref tex) = self.ruhi_icon_tex {
            return Some(tex.id());
        }
        let (w, h, rgba) = Self::decode_ruhi_icon_rgba(true)?;
        let img = egui::ColorImage::from_rgba_premultiplied([w, h], &rgba);
        let handle = ctx.load_texture("ruhi_brand_icon", img, egui::TextureOptions::LINEAR);
        let id = handle.id();
        self.ruhi_icon_tex = Some(handle);
        Some(id)
    }

    fn ensure_studio_logo_texture(
        &mut self,
        ctx: &egui::Context,
        is_dark: bool,
    ) -> Option<egui::TextureId> {
        let slot = if is_dark {
            &mut self.studio_logo_dark_tex
        } else {
            &mut self.studio_logo_light_tex
        };
        if let Some(ref tex) = slot {
            return Some(tex.id());
        }
        let (w, h, rgba) = Self::decode_studio_logo_premul_rgba(is_dark)?;
        let img = egui::ColorImage::from_rgba_premultiplied([w, h], &rgba);
        let tex_name = if is_dark {
            "ruhi_studio_logo_dark"
        } else {
            "ruhi_studio_logo_light"
        };
        let handle = ctx.load_texture(tex_name, img, egui::TextureOptions::LINEAR);
        let id = handle.id();
        *slot = Some(handle);
        Some(id)
    }

    fn render_about_page(&mut self, ui: &mut egui::Ui) {
        let palette = self.shell.palette;
        let studio_tex_id = self.ensure_studio_logo_texture(ui.ctx(), palette.is_dark);
        let ruhi_icon_tex_id = self.ensure_ruhi_icon_texture(ui.ctx());

        ui.group(|ui| {
            ui.horizontal(|ui| {
                if let Some(tex_id) = ruhi_icon_tex_id {
                    let sz = 44.0 * self.shell.ui_scale;
                    ui.add(egui::Image::from_texture((tex_id, egui::vec2(sz, sz))))
                        .on_hover_text("如喜（RuhI）通用智慧型輸入法");
                    ui.add_space(6.0 * self.shell.ui_scale);
                }
                ui.vertical(|ui| {
                    ui.heading("如喜（RuhI）通用智慧型輸入法");
                    ui.label(
                        egui::RichText::new("如雲行水流自在歡喜")
                            .size(13.0 * self.shell.ui_scale)
                            .color(palette.fg_muted.to_egui()),
                    );
                });
            });
            ui.add_space(6.0);
            ui.separator();
            ui.add_space(6.0);
            ui.heading("品牌理念與精神哲學");
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new("「如雲行水流自在歡喜」")
                    .size(16.0 * self.shell.ui_scale)
                    .strong(),
            );
            ui.add_space(4.0);
            ui.label("• 中文釋義：「如雲行水流自在歡喜」——思緒如行雲流水般暢行無阻，選字貼合心意而自在歡喜。");
            ui.label("• 英文全稱：Responsive Universal Human Input（自適應通用人本輸入法，承襲 rud() 自適應初心）。");
            ui.label("• 梵語語源：字根 Ruh / Rūhi (रूहि) 意為「萌芽、生長、向上攀升」，象徵詞庫隨日常書寫與語境持續精進成長。");
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("• 出品團隊 (Studio)：");
                if let Some(tex_id) = studio_tex_id {
                    let h = 24.0 * self.shell.ui_scale;
                    let w = h * 6.4;
                    ui.add(egui::Image::from_texture((tex_id, egui::vec2(w, h))))
                        .on_hover_text("A Solid GUI Studio (Yuktesha Zer)");
                }
                ui.label(
                    egui::RichText::new("(Yuktesha Zer)")
                        .color(palette.fg_muted.to_egui()),
                );
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("• 官方社群：「如喜通用智慧型輸入法」LINE 社群");
                if ui.button("💬 點擊開啟 LINE 社群邀請連結").clicked() {
                    let url = "https://line.me/ti/g2/iyLVoHye-Ho49K9SzQBaftTgFzej7stw9S1jSw?utm_source=invitation&utm_medium=link_copy&utm_campaign=default";
                    let _ = ruhi_settings::http_client::open_url_or_path(url);
                }
            });
        });

        ui.add_space(10.0);

        ui.group(|ui| {
            ui.heading("通用智慧型輸入法全語言藍圖（Universal Smart IME Roadmap）");
            ui.add_space(6.0);
            ui.label("1. 繁體中文注音體系：許氏鍵盤（首發）、標準大千、倚天 26 鍵、漢語拼音");
            ui.label("2. 繁體中文形音、形碼與數位體系：龍龕形音（整合創新 4 碼／356,536 筆 Unihan 碼表）、智慧型四角號碼（4×5 小鍵盤）、行列 30、倉頡（三代／五代）、大易");
            ui.label("3. 亞洲多語系輸入：日語假名/漢字、韓語諺文、泰語");
            ui.label("4. 專業學術標音符號：梵文天城體羅馬化（IAST）、台羅/白話字拼音");
            ui.label("5. 歐文多語言擴展：德文、法文、西文等特殊重音符號智慧組字");
        });

        ui.add_space(10.0);

        ui.group(|ui| {
            egui::CollapsingHeader::new(
                egui::RichText::new("📖 常用快捷鍵與功能速查")
                    .size(14.0 * self.shell.ui_scale)
                    .strong(),
            )
            .default_open(false)
            .show(ui, |ui| {
                ui.add_space(4.0);
                ui.label("• Caps Lock：中／歐切換（Ctrl + Caps Lock 往後／Shift + Caps Lock 往前切換語系模式）");
                ui.label("• ↑（上方向鍵）：頭碼展開（二字以上高頻詞與剛送出之近期記憶詞彙／歐文縮寫拼寫救援）");
                ui.label("• ↓（下方向鍵）：開啟選字候選或進行歐文原位變音符號切換");
                ui.label("• Shift + ↓：跨輸入法查詢（反查同字於不同輸入法之編碼）");
                ui.label("• Tab：智慧聯想／台灣地址 3+3 郵遞區號補全");
                ui.label("• Shift + Tab：斷詞切換");
                ui.label("• `（反引號）：自訂詞縮寫與 `` 文字範本觸發");
                ui.label("• ~／~~：輔助輸入法與數字快打");
                ui.label("• \\（反斜線）：轉義直出後續符號或字元");
            });
        });

        ui.add_space(10.0);

        ui.group(|ui| {
            ui.heading("系統狀態與原生架構資訊");
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(format!(
                    "核心版本：RuhI v{} (Native Rust + GOLD — ruhi-core + ruhi-tsf + ruhi-settings + atg_lib)",
                    "0.9.261223"
                ))
                .strong(),
            );
            ui.label("架構特點：解耦純淨偏好設定中心 (ruhi-settings)，啟動記憶體零開銷");
            ui.label(
                egui::RichText::new(format!("詞庫目錄：{}", self.data_dir.display()))
                    .color(palette.fg_muted.to_egui()),
            );

            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if ui.button("📁 開啟詞庫資料夾").clicked() && self.data_dir.is_dir() {
                    let _ = atg_lib::platform::open_url_or_path(&self.data_dir.to_string_lossy());
                }
                if ui.button("⚙️ 開啟設定檔資料夾").clicked() && self.root_dir.is_dir() {
                    let _ = atg_lib::platform::open_url_or_path(&self.root_dir.to_string_lossy());
                }
                if ui.button("📖 開啟完整使用者手冊").clicked() {
                    let candidates = [
                        Some(self.root_dir.join("docs").join("USER_MANUAL.md")),
                        self.root_dir
                            .parent()
                            .map(|p| p.join("docs").join("USER_MANUAL.md")),
                    ];
                    if let Some(manual_path) =
                        candidates.into_iter().flatten().find(|p| p.is_file())
                    {
                        let _ = ruhi_settings::http_client::open_url_or_path(
                            &manual_path.to_string_lossy(),
                        );
                    } else {
                        self.shell
                            .toasts
                            .info("找不到 docs/USER_MANUAL.md，請確認文件目錄是否完整");
                    }
                }
            });
        });
    }

    

    

}

fn ui_scale_to_zoom_level(ui_scale: f32) -> i32 {
    (((ui_scale.clamp(0.75, 2.50) - 1.0) * 10.0).round() as i32).clamp(-4, 15)
}

fn zoom_level_to_ui_scale(zoom_level: i32) -> f32 {
    (1.0 + (zoom_level.clamp(-4, 15) as f32) * 0.10).clamp(0.75, 2.50)
}

#[cfg(unix)]
static UNIX_WAKEUP_QUEUE: std::sync::OnceLock<std::sync::Mutex<Option<Value>>> =
    std::sync::OnceLock::new();

#[cfg(unix)]
static UNIX_EGUI_CTX: std::sync::OnceLock<std::sync::Mutex<Option<egui::Context>>> =
    std::sync::OnceLock::new();

#[cfg(unix)]
#[derive(Clone, Debug)]
struct UnixLiveWindowState {
    is_focused: bool,
    is_minimized: bool,
    current_category_wire: &'static str,
    has_unsaved_edit: bool,
}

#[cfg(unix)]
impl Default for UnixLiveWindowState {
    fn default() -> Self {
        Self {
            is_focused: true,
            is_minimized: false,
            current_category_wire: "Appearance",
            has_unsaved_edit: false,
        }
    }
}

#[cfg(unix)]
static UNIX_LIVE_STATE: std::sync::OnceLock<std::sync::Mutex<UnixLiveWindowState>> =
    std::sync::OnceLock::new();

#[cfg(unix)]
fn build_unix_socket_reply(live: &UnixLiveWindowState) -> (bool, String) {
    let should_handoff = (!live.is_focused || live.is_minimized) && !live.has_unsaved_edit;
    let reply = if should_handoff {
        json!({
            "action": "handoff",
            "tab": live.current_category_wire,
        })
        .to_string()
    } else {
        json!({
            "action": "stay",
        })
        .to_string()
    };
    (should_handoff, reply)
}

#[cfg(unix)]
fn unix_settings_socket_path() -> PathBuf {
    if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") {
        if !dir.is_empty() {
            let p = PathBuf::from(dir);
            if p.is_dir() {
                return p.join("ruhi_settings_single_instance.sock");
            }
        }
    }
    std::env::temp_dir().join("ruhi_settings_single_instance.sock")
}

#[cfg(unix)]
struct UnixSettingsSocketGuard(PathBuf);

#[cfg(unix)]
impl Drop for UnixSettingsSocketGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

impl RuhiStudioApp {
    fn apply_wakeup_payload(&mut self, ctx: &egui::Context, val: &Value) {
        self.settings = load_settings(&self.root_dir);
        let eff = self.effective_ui_lang();
        self.shell.set_language(Self::to_shell_i18n_lang(eff));
        if let Some(tab) = val
            .get("tab")
            .or_else(|| val.get("category"))
            .and_then(Value::as_str)
        {
            if let Some(cat) = parse_studio_category_arg(tab) {
                self.select_category(cat);
                if cat.is_appearance_group() {
                    self.appearance_tree_expanded = true;
                } else if cat.is_keyboard_group() {
                    self.keyboard_tree_expanded = true;
                }
            } else if tab == "SemanticTuner" {
                self.select_category(StudioCategory::Appearance);
            }
        }
        if let Some(focus_word) = val.get("focus").and_then(Value::as_str) {
            let trimmed = focus_word.trim();
            if !trimmed.is_empty() {
                self.select_category(StudioCategory::UserDict);
                self.focus_user_dict_word(trimmed);
            }
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(
            egui::WindowLevel::AlwaysOnTop,
        ));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        self.raise_pulse_frames = 3;
        ctx.request_repaint();
        #[cfg(target_os = "windows")]
        unsafe {
            if let Some(hwnd) = find_any_settings_window_win32() {
                use windows_sys::Win32::UI::WindowsAndMessaging::{
                    BringWindowToTop, IsIconic, SetForegroundWindow, ShowWindow, SW_RESTORE,
                    SW_SHOW,
                };
                if IsIconic(hwnd) != 0 {
                    ShowWindow(hwnd, SW_RESTORE);
                } else {
                    ShowWindow(hwnd, SW_SHOW);
                }
                let _ = BringWindowToTop(hwnd);
                let _ = SetForegroundWindow(hwnd);
            }
        }
    }
}

impl eframe::App for RuhiStudioApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.shell.begin_frame(ctx);

        #[cfg(unix)]
        if let Ok(mut slot) = UNIX_EGUI_CTX
            .get_or_init(|| std::sync::Mutex::new(None))
            .lock()
        {
            if slot.is_none() {
                *slot = Some(ctx.clone());
            }
        }

        if self.raise_pulse_frames > 0 {
            self.raise_pulse_frames -= 1;
            if self.raise_pulse_frames == 0 {
                ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(
                    egui::WindowLevel::Normal,
                ));
            } else {
                ctx.request_repaint();
            }
        }

        #[cfg(unix)]
        if let Some(val) = UNIX_WAKEUP_QUEUE
            .get_or_init(|| std::sync::Mutex::new(None))
            .lock()
            .ok()
            .and_then(|mut q| q.take())
        {
            if let Some(ts) = val
                .get("ts")
                .or_else(|| val.get("timestamp"))
                .and_then(Value::as_u64)
            {
                self.last_wakeup_ts = self.last_wakeup_ts.max(ts);
            }
            self.apply_wakeup_payload(ctx, &val);
        }

        // 定期檢查單一實體喚醒訊號 (settings_wakeup.json / studio_wakeup.json) 與外部組態變更 (config.json)
        // 視窗最小化或未聚焦時拉長輪詢間隔並降低重繪頻率，消除閒置 250ms 連續喚醒耗電。
        let (is_minimized, is_focused) = ctx.input(|i| {
            (i.viewport().minimized.unwrap_or(false), i.focused)
        });
        #[cfg(unix)]
        if let Ok(mut live) = UNIX_LIVE_STATE
            .get_or_init(|| std::sync::Mutex::new(UnixLiveWindowState::default()))
            .lock()
        {
            live.is_focused = is_focused;
            live.is_minimized = is_minimized;
            live.current_category_wire = studio_category_wire_name(self.current_category);
            live.has_unsaved_edit = self.user_dict_editing_idx.is_some();
        }
        let poll_interval_ms = if is_minimized || !is_focused { 1500 } else { 750 };
        if self.last_wakeup_check.elapsed() >= std::time::Duration::from_millis(poll_interval_ms)
        {
            self.last_wakeup_check = std::time::Instant::now();
            let wakeup_candidates = [
                self.root_dir.join("settings_wakeup.json"),
                self.root_dir.join("studio_wakeup.json"),
                self.root_dir.join("dist").join("settings_wakeup.json"),
                self.root_dir.join("dist").join("studio_wakeup.json"),
                self.root_dir.join("scripts").join("settings_wakeup.json"),
                self.root_dir.join("scripts").join("studio_wakeup.json"),
            ];
            let mut newest_val: Option<(u64, Value)> = None;
            for wakeup_path in &wakeup_candidates {
                if let Ok(raw) = std::fs::read_to_string(wakeup_path) {
                    if let Ok(val) = serde_json::from_str::<Value>(&raw) {
                        let ts = val
                            .get("ts")
                            .or_else(|| val.get("timestamp"))
                            .and_then(Value::as_u64)
                            .unwrap_or(0);
                        if ts > self.last_wakeup_ts
                            && newest_val.as_ref().map(|(best, _)| ts > *best).unwrap_or(true)
                        {
                            newest_val = Some((ts, val));
                        }
                    }
                }
            }
            if let Some((ts, val)) = newest_val {
                self.last_wakeup_ts = ts;
                self.apply_wakeup_payload(ctx, &val);
            }

            if let Ok(meta) = std::fs::metadata(self.root_dir.join("config.json")) {
                if let Ok(mtime) = meta.modified() {
                    if self.last_config_mtime != Some(mtime) {
                        self.last_config_mtime = Some(mtime);
                        self.settings = load_settings(&self.root_dir);
                        let eff = self.effective_ui_lang();
                        self.shell.set_language(Self::to_shell_i18n_lang(eff));
                    }
                }
            }
            if self.current_category == StudioCategory::UserDict
                && self.user_dict_editing_idx.is_none()
            {
                if let Ok(meta) = std::fs::metadata(&self.user_dict_path) {
                    if let Ok(mtime) = meta.modified() {
                        if self.user_dict_last_mtime != Some(mtime) {
                            self.reload_user_dict_from_disk();
                        }
                    }
                }
            }
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(poll_interval_ms));

        // 同步主題與縮放變更至 settings.appearance 並立即自動存檔
        let mut shell_pref_changed = false;
        let shell_theme_code = self.shell.theme_pref.as_code().to_string();
        if self.settings.appearance.theme != shell_theme_code {
            self.settings.appearance.theme = shell_theme_code;
            shell_pref_changed = true;
        }
        let shell_zoom_level = ui_scale_to_zoom_level(self.shell.ui_scale);
        if self.settings.appearance.zoom_level != shell_zoom_level {
            self.settings.appearance.zoom_level = shell_zoom_level;
            shell_pref_changed = true;
        }
        if shell_pref_changed {
            self.auto_save_settings_quiet();
        }

        let cur_ui_lang = self.effective_ui_lang();

        let (app_title, app_sub, zoom_btn_fmt, theme_btn_lbl, reset_btn_lbl, save_btn_lbl) = match cur_ui_lang {
            "en-US" => (
                "RuhI Universal IME — Preferences",
                "Responsive Universal Human Input · 100% Native Rust + UniversalUI (atg_lib)",
                format!("🔍 Zoom {}% (Ctrl+0)", (self.shell.ui_scale * 100.0).round() as i32),
                "🎨 Theme (Ctrl+T)",
                "↺ Reset Defaults",
                "  💾 Save & Apply  ",
            ),
            "ja-JP" => (
                "RuhI（如喜）入力システム — 環境設定センター",
                "雲の行くが如く水の流るるが如く · 100% ネイティブ Rust + UniversalUI (atg_lib)",
                format!("🔍 ズーム {}% (Ctrl+0)", (self.shell.ui_scale * 100.0).round() as i32),
                "🎨 テーマ切替 (Ctrl+T)",
                "↺ 既定値に戻す",
                "  💾 保存して適用  ",
            ),
            "ko-KR" => (
                "RuhI 범용 입력기 — 환경설정 센터",
                "구름 가듯 물 흐르듯 · 100% 네이티브 Rust + UniversalUI (atg_lib)",
                format!("🔍 배율 {}% (Ctrl+0)", (self.shell.ui_scale * 100.0).round() as i32),
                "🎨 테마 전환 (Ctrl+T)",
                "↺ 기본값 복원",
                "  💾 저장 및 적용  ",
            ),
            _ => (
                "RuhI（如喜）輸入法 — 現代化偏好設定中心",
                "如雲行水流自在歡喜 · 100% 原生 Rust + UniversalUI (atg_lib) 自適應架構",
                format!("🔍 縮放 {}% (Ctrl+0)", (self.shell.ui_scale * 100.0).round() as i32),
                "🎨 切換深淺色 (Ctrl+T)",
                "↺ 還原出廠預設值",
                "  💾 儲存並套用設定  ",
            ),
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(app_title.to_string()));
        let nav_items: Vec<(usize, &str)> = if self.advanced_tree_expanded {
            StudioCategory::ALL
                .iter()
                .map(|c| (c.tree_depth(), c.sidebar_label_i18n(cur_ui_lang)))
                .collect()
        } else {
            StudioCategory::BASIC_ROOT_CATEGORIES
                .iter()
                .chain(StudioCategory::APPEARANCE_BRANCHES.iter())
                .chain(StudioCategory::KEYBOARD_BASIC_BRANCHES.iter())
                .map(|c| (c.tree_depth(), c.sidebar_label_i18n(cur_ui_lang)))
                .collect()
        };
        let min_sidebar_w = self.shell.ensure_sidebar_min_width(&nav_items);

        // 頂部品牌標頭列
        egui::TopBottomPanel::top("ruhi_studio_top_bar")
            .resizable(false)
            .show(ctx, |ui| {
                ui.add_space(4.0 * self.shell.ui_scale);
                ui.horizontal_wrapped(|ui| {
                    ui.add_space(6.0 * self.shell.ui_scale);
                    // 詞塊 1：標題與副標題（整體不拆散，視窗收窄時下方控制列依 rud() 自動換行）
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new(app_title)
                                .size(17.0 * self.shell.ui_scale)
                                .strong(),
                        );
                        ui.label(
                            egui::RichText::new(app_sub)
                                .size(11.5 * self.shell.ui_scale)
                                .color(self.shell.palette.fg_muted.to_egui()),
                        );
                    });
                    ui.add_space(10.0 * self.shell.ui_scale);

                    // 句子：控制元件詞塊流（各 ComboBox 與按鈕單字不折行，不足寬時整顆換行）
                    ui.scope(|ui| {
                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                        let avail_w = ui.available_width();

                        // 頂部標頭列直接輸入法快速切換下拉選單
                        let mut top_mode_changed = false;
                        let cur_mode_btn_text = format!(
                            "🎯 {}",
                            Self::mode_code_display_name(&self.settings.keyboard.layout)
                        );
                        let mode_w = (196.0 * self.shell.ui_scale).min((avail_w - 16.0).max(120.0));
                        egui::ComboBox::from_id_salt("ruhi_top_bar_quick_mode_switcher")
                            .selected_text(
                                egui::RichText::new(cur_mode_btn_text)
                                    .size(13.0 * self.shell.ui_scale)
                                    .strong()
                                    .color(self.shell.palette.accent.to_egui()),
                            )
                            .width(mode_w)
                            .show_ui(ui, |ui| {
                                if ui
                                    .selectable_value(
                                        &mut self.settings.keyboard.layout,
                                        "auto".to_string(),
                                        "✨ 通用自動辨識",
                                    )
                                    .changed()
                                {
                                    top_mode_changed = true;
                                }
                                for desc in ALL_MODES.iter().filter(|d| d.id != "auto") {
                                    if ui
                                        .selectable_value(
                                            &mut self.settings.keyboard.layout,
                                            desc.id.to_string(),
                                            desc.display_name,
                                        )
                                        .changed()
                                    {
                                        top_mode_changed = true;
                                    }
                                }
                            })
                            .response
                            .on_hover_text(
                                "一鍵切換當前預設／使用中輸入法（支援龍龕形音 4 碼、許氏雙拼、四角 4×5、行列 30、倉頡、標準大千、日韓語等）",
                            );
                        if top_mode_changed {
                            self.auto_save_settings_quiet();
                        }

                        // 頂部標頭列直接語言切換下拉選單
                        let mut top_lang_changed = false;
                        let cur_lang_btn_text = match self.settings.appearance.ui_lang.as_str() {
                            "zh-TW" => "🌐 繁體中文",
                            "en-US" => "🌐 English",
                            "ja-JP" => "🌐 日本語",
                            "ko-KR" => "🌐 한국어",
                            _ => match cur_ui_lang {
                                "en-US" => "🌐 Auto (English)",
                                "ja-JP" => "🌐 Auto (日本語)",
                                "ko-KR" => "🌐 Auto (한국어)",
                                _ => "🌐 Auto (繁體中文)",
                            },
                        };
                        let lang_w = (142.0 * self.shell.ui_scale).min((avail_w - 16.0).max(110.0));
                        egui::ComboBox::from_id_salt("ruhi_top_bar_quick_lang_switcher")
                            .selected_text(
                                egui::RichText::new(cur_lang_btn_text)
                                    .size(13.0 * self.shell.ui_scale)
                                    .strong(),
                            )
                            .width(lang_w)
                            .show_ui(ui, |ui| {
                                for (code, autonym) in [
                                    ("auto", "🌐 Auto (自動跟隨 / OS)"),
                                    ("zh-TW", "🇹🇼 繁體中文 (台灣)"),
                                    ("en-US", "🇺🇸 English"),
                                    ("ja-JP", "🇯🇵 日本語"),
                                    ("ko-KR", "🇰🇷 한국어"),
                                ] {
                                    if ui
                                        .selectable_value(
                                            &mut self.settings.appearance.ui_lang,
                                            code.to_string(),
                                            autonym,
                                        )
                                        .changed()
                                    {
                                        top_lang_changed = true;
                                    }
                                }
                            })
                            .response
                            .on_hover_text(
                                "一鍵切換顯示語言 / Switch UI Language / 表示言語切替 / 표시 언어 전환",
                            );
                        if top_lang_changed {
                            self.cli_lang_override = None;
                            let eff = self.effective_ui_lang();
                            self.shell.set_language(Self::to_shell_i18n_lang(eff));
                            self.auto_save_settings_quiet();
                        }

                        if ui.button(theme_btn_lbl).clicked() {
                            let next = self
                                .shell
                                .theme_pref
                                .toggle_dark_light(self.shell.palette.is_dark);
                            self.shell.set_theme_preference(next);
                            self.settings.appearance.theme = next.as_code().to_string();
                            self.auto_save_settings_quiet();
                        }
                        if ui
                            .button(zoom_btn_fmt)
                            .on_hover_text("支援 Ctrl + 滑鼠滾輪 或 Ctrl + +/-/0 即時無段縮放")
                            .clicked()
                        {
                            self.shell.set_ui_scale(1.0);
                            self.auto_save_settings_quiet();
                        }
                    });
                });
                ui.add_space(4.0 * self.shell.ui_scale);
            });

        // 底部操作按鈕列
        egui::TopBottomPanel::bottom("ruhi_studio_bottom_bar")
            .exact_height(48.0 * self.shell.ui_scale)
            .show(ctx, |ui| {
                ui.add_space(6.0);
                let mut do_reset = false;
                let mut do_save = false;
                rud_button_bar(
                    ui,
                    |ui| {
                        if ui.button(reset_btn_lbl).clicked() {
                            do_reset = true;
                        }
                    },
                    |ui| {
                        if ui
                            .button(egui::RichText::new(save_btn_lbl).strong())
                            .clicked()
                        {
                            do_save = true;
                        }
                    },
                );
                if do_reset {
                    self.reset_defaults();
                }
                if do_save {
                    self.save_all();
                }
            });

        // 左側可拖曳樹狀導覽側邊欄 (rud() PanedWindow + calc_treeview_width)
        let side_resp = egui::SidePanel::left("ruhi_studio_sidebar")
            .resizable(true)
            .default_width(self.shell.sidebar_width.max(min_sidebar_w))
            .min_width(min_sidebar_w)
            .max_width(480.0 * self.shell.ui_scale)
            .show(ctx, |ui| {
                ui.add_space(8.0);
                let scale = self.shell.ui_scale;
                let ruhi_icon_tex_id = self.ensure_ruhi_icon_texture(ui.ctx());
                ui.horizontal(|ui| {
                    if let Some(tex_id) = ruhi_icon_tex_id {
                        let sz = 24.0 * scale;
                        ui.add(egui::Image::from_texture((tex_id, egui::vec2(sz, sz))))
                            .on_hover_text("如喜（RuhI）通用智慧型輸入法");
                    }
                    ui.label(
                        egui::RichText::new("RuhI 如喜")
                            .size(16.0 * scale)
                            .strong(),
                    );
                });
                ui.add_space(4.0);
                ui.separator();
                ui.add_space(4.0);
                let general_lbl = match cur_ui_lang {
                    "en-US" => "General Settings",
                    "ja-JP" => "基本設定",
                    "ko-KR" => "일반 설정",
                    _ => "常用設定",
                };
                let adv_lbl = match cur_ui_lang {
                    "en-US" => "⚙ Advanced & Expert",
                    "ja-JP" => "⚙ 詳細・エキスパート設定",
                    "ko-KR" => "⚙ 고급 및 전문가 설정",
                    _ => "⚙ 進階與專家設定",
                };
                ui.label(
                    egui::RichText::new(general_lbl)
                        .size(11.5 * scale)
                        .color(self.shell.palette.fg_muted.to_egui()),
                );
                ui.add_space(3.0);

                for &cat in StudioCategory::BASIC_ROOT_CATEGORIES {
                    if cat == StudioCategory::Appearance {
                        let arrow = if self.appearance_tree_expanded {
                            "▾ "
                        } else {
                            "▸ "
                        };
                        let parent_selected = self.current_category.is_appearance_group();
                        let parent_text =
                            format!("{arrow}{}", cat.sidebar_label_i18n(cur_ui_lang));
                        let resp = ui.selectable_label(
                            parent_selected,
                            egui::RichText::new(parent_text).size(14.0 * scale).strong(),
                        );
                        if resp.clicked() {
                            if self.current_category.is_appearance_group() {
                                self.appearance_tree_expanded = !self.appearance_tree_expanded;
                            } else {
                                self.appearance_tree_expanded = true;
                                self.select_category(StudioCategory::AppearanceLang);
                            }
                        }
                        ui.add_space(3.0);

                        if self.appearance_tree_expanded {
                            let active_branch = match self.current_category {
                                StudioCategory::Appearance => StudioCategory::AppearanceLang,
                                other => other,
                            };
                            for &branch in StudioCategory::APPEARANCE_BRANCHES {
                                let branch_selected = active_branch == branch;
                                ui.horizontal(|ui| {
                                    ui.add_space(14.0 * scale);
                                    let b_resp = ui.selectable_label(
                                        branch_selected,
                                        egui::RichText::new(branch.sidebar_label_i18n(cur_ui_lang))
                                            .size(13.2 * scale),
                                    );
                                    if b_resp.clicked() {
                                        self.select_category(branch);
                                    }
                                });
                                ui.add_space(2.0);
                            }
                            ui.add_space(4.0);
                        }
                    } else if cat == StudioCategory::KeyboardLayout {
                        let arrow = if self.keyboard_tree_expanded {
                            "▾ "
                        } else {
                            "▸ "
                        };
                        let parent_selected = self.current_category.is_keyboard_group();
                        let parent_text =
                            format!("{arrow}{}", cat.sidebar_label_i18n(cur_ui_lang));
                        let resp = ui.selectable_label(
                            parent_selected,
                            egui::RichText::new(parent_text).size(14.0 * scale).strong(),
                        );
                        if resp.clicked() {
                            if self.current_category.is_keyboard_group() {
                                self.keyboard_tree_expanded = !self.keyboard_tree_expanded;
                            } else {
                                self.keyboard_tree_expanded = true;
                                self.select_category(StudioCategory::KeyboardCjkPhonetic);
                            }
                        }
                        ui.add_space(3.0);

                        if self.keyboard_tree_expanded {
                            let active_branch = match self.current_category {
                                StudioCategory::KeyboardLayout => {
                                    StudioCategory::KeyboardCjkPhonetic
                                }
                                other => other,
                            };
                            for &branch in StudioCategory::KEYBOARD_BASIC_BRANCHES {
                                let branch_selected = active_branch == branch;
                                ui.horizontal(|ui| {
                                    ui.add_space(14.0 * scale);
                                    let b_resp = ui.selectable_label(
                                        branch_selected,
                                        egui::RichText::new(branch.sidebar_label_i18n(cur_ui_lang))
                                            .size(13.2 * scale),
                                    );
                                    if b_resp.clicked() {
                                        self.select_category(branch);
                                    }
                                });
                                ui.add_space(2.0);
                            }
                            ui.add_space(4.0);
                        }
                    } else {
                        let selected = self.current_category == cat;
                        let resp = ui.selectable_label(
                            selected,
                            egui::RichText::new(cat.sidebar_label_i18n(cur_ui_lang))
                                .size(14.0 * scale),
                        );
                        if resp.clicked() {
                            self.select_category(cat);
                        }
                        ui.add_space(4.0);
                    }
                }

                ui.add_space(4.0);
                ui.separator();
                ui.add_space(4.0);

                let adv_arrow = if self.advanced_tree_expanded {
                    "▾ "
                } else {
                    "▸ "
                };
                let adv_selected = self.current_category.is_advanced_group();
                let adv_resp = ui.selectable_label(
                    adv_selected,
                    egui::RichText::new(format!("{adv_arrow}{adv_lbl}"))
                        .size(13.8 * scale)
                        .strong(),
                );
                if adv_resp.clicked() {
                    self.advanced_tree_expanded = !self.advanced_tree_expanded;
                }
                if self.advanced_tree_expanded {
                    ui.add_space(3.0);
                    for &adv_cat in StudioCategory::ADVANCED_CATEGORIES {
                        let selected = self.current_category == adv_cat;
                        ui.horizontal(|ui| {
                            ui.add_space(14.0 * scale);
                            let a_resp = ui.selectable_label(
                                selected,
                                egui::RichText::new(adv_cat.sidebar_label_i18n(cur_ui_lang))
                                    .size(13.0 * scale),
                            );
                            if a_resp.clicked() {
                                self.select_category(adv_cat);
                            }
                        });
                        ui.add_space(2.0);
                    }
                }
            });
        self.shell.sidebar_width = side_resp.response.rect.width();

        // 右側主內容區
        egui::CentralPanel::default().show(ctx, |ui| {
            let panel_avail_w = ui.available_width();
            let (title, desc) = self.current_category.page_header_i18n(cur_ui_lang);
            ui.heading(egui::RichText::new(title).size(16.5 * self.shell.ui_scale).strong());
            ui.label(
                egui::RichText::new(desc)
                    .size(12.0 * self.shell.ui_scale)
                    .color(self.shell.palette.fg_muted.to_egui()),
            );
            ui.add_space(6.0);
            ui.separator();
            ui.add_space(6.0);

            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let content_w = (panel_avail_w - 10.0 * self.shell.ui_scale).max(200.0);
                    ui.set_max_width(content_w);
                    ui.set_min_width(content_w);
                    match self.current_category {
                        StudioCategory::Appearance | StudioCategory::AppearanceLang => {
                            self.render_appearance_lang_page(ui)
                        }
                        StudioCategory::AppearanceInputMode => {
                            self.render_appearance_input_mode_page(ui)
                        }
                        StudioCategory::AppearanceCandidateDesk => {
                            self.render_appearance_candidate_desk_page(ui)
                        }
                        StudioCategory::AppearanceThemeCapsule => {
                            self.render_appearance_theme_capsule_page(ui)
                        }
                        StudioCategory::KeyboardLayout | StudioCategory::KeyboardCjkPhonetic => {
                            self.render_keyboard_cjk_phonetic_page(ui)
                        }
                        StudioCategory::KeyboardCjkShape => {
                            self.render_keyboard_cjk_shape_page(ui)
                        }
                        StudioCategory::KeyboardJkEurasian => {
                            self.render_keyboard_jk_eurasian_page(ui)
                        }
                        StudioCategory::KeyboardHotkeysPunct => {
                            self.render_keyboard_hotkeys_punct_page(ui)
                        }
                        StudioCategory::MixedEnglish => self.render_mixed_english_page(ui),
                        StudioCategory::Grammar => self.render_grammar_page(ui),
                        StudioCategory::UserDict => self.render_user_dict_page(ui),
                        StudioCategory::AiAndPrivacy => self.render_ai_privacy_page(ui),
                        // 在偏好設定中心內，不再把龐大的語意調校工作室硬塞進狹窄分頁，改以清爽的「獨立應用程式與 Web 介面啟動中心」呈現
                        StudioCategory::About => self.render_about_page(ui),
                    }
                });
        });

        self.poll_glm_download_completion();
        self.render_glm_consent_modal(ctx);
        self.shell.end_frame(ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.settings.appearance.sidebar_width = self.shell.sidebar_width.round() as i32;
        self.settings.appearance.zoom_level = ui_scale_to_zoom_level(self.shell.ui_scale);
        self.settings.appearance.theme = self.shell.theme_pref.as_code().to_string();
        let _ = save_settings(&self.root_dir, &mut self.settings);
        self.shell.save_state();
    }
}

/// 執行無頭自動化自我驗證 (`--test`)，驗證完成立即退出，絕不阻塞背景
fn run_headless_self_test() -> i32 {
    let test_root = std::env::temp_dir().join(format!("ruhi_self_test_root_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&test_root);
    std::env::set_var("RUHI_ROOT_DIR", &test_root);
    let mut app = RuhiStudioApp::new(StudioCategory::Appearance);

    // 1. 驗證全分類與「外觀與候選座」及「鍵盤配置與歐亞全譜樹」樹狀子分枝切換
    assert_eq!(StudioCategory::APPEARANCE_BRANCHES.len(), 4);
    for &b in StudioCategory::APPEARANCE_BRANCHES {
        assert!(b.is_appearance_group());
        assert_eq!(b.tree_depth(), 1);
    }
    assert_eq!(StudioCategory::KEYBOARD_BASIC_BRANCHES.len(), 2);
    for &b in StudioCategory::KEYBOARD_BASIC_BRANCHES {
        assert!(b.is_keyboard_group());
        assert_eq!(b.tree_depth(), 1);
    }
    assert_eq!(StudioCategory::ADVANCED_CATEGORIES.len(), 5);
    assert!(!app.advanced_tree_expanded);
    for &b in StudioCategory::ADVANCED_CATEGORIES {
        assert!(b.is_advanced_group());
        assert_eq!(b.tree_depth(), 1);
    }
    for &cat in StudioCategory::ALL {
        app.select_category(cat);
        assert_eq!(app.current_category, cat);
    }
    assert!(app.advanced_tree_expanded);

    // 2. 驗證側欄動態寬度精算 (calc_treeview_width 含樹狀階層縮排)
    let nav_items: Vec<(usize, &str)> = StudioCategory::ALL
        .iter()
        .map(|c| (c.tree_depth(), c.sidebar_label()))
        .collect();
    let min_w = app.shell.ensure_sidebar_min_width(&nav_items);
    assert!(min_w >= 200.0, "Sidebar min width too small: {min_w}");

    // 3. 驗證深淺色即時切換
    app.apply_theme_code("dark");
    assert!(app.shell.palette.is_dark);
    app.apply_theme_code("light");
    assert!(!app.shell.palette.is_dark);
    app.apply_theme_code("system");

    // 4. 驗證 UI 縮放
    app.shell.set_ui_scale(1.25);
    assert!((app.shell.ui_scale - 1.25).abs() < 0.01);
    app.shell.set_ui_scale(1.0);

    // 5. 驗證 HeuristicPiiFilter 隱私過濾
    assert!(HeuristicPiiFilter::is_safe_token("不懂").0);
    assert!(!HeuristicPiiFilter::is_safe_token("0912345678").0);
    assert!(!HeuristicPiiFilter::is_safe_token("user@example.com").0);

    // 6. 在暫存目錄測試 user_dict_manager 與 TelemetrySyncClient Ed25519 簽章＋快照守門員
    let sandbox_dir = std::env::temp_dir().join(format!("ruhi_test_settings_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&sandbox_dir);
    let tmp_dict_path = resolve_user_dict_path(&sandbox_dir);
    let mut tmp_doc = ruhi_settings::user_dict_manager::parse_user_dict_str(
        "CorelDRAW\t\t880\tuser\tTSF-Selection\tcdr\n",
    );
    assert_eq!(tmp_doc.entries.len(), 1);
    assert_eq!(tmp_doc.entries[0].custom_abbrevs, vec!["cdr".to_string()]);
    assert_eq!(deduplicate_entries(&mut tmp_doc), 0);
    save_user_dict_atomic(&tmp_dict_path, &tmp_doc).expect("暫存自訂詞庫寫入失敗");
    let reloaded = load_user_dict(&tmp_dict_path);
    assert_eq!(reloaded.entries[0].word, "CorelDRAW");

    let mut test_client = TelemetrySyncClient::new(Some(&sandbox_dir));
    let (priv_hex, pub_hex) = ruhi_settings::telemetry_sync::generate_ed25519_keypair_hex()
        .expect("Ed25519 金鑰對產生失敗");
    let raw_pkg = json!({
        "protocol": "RUHI_TAILCAT_FEDERATED_SEMANTIC_V1",
        "latest_version": "0.9.10",
        "rules": [
            {"type": "UNIGRAM_WEIGHT", "word": "裡", "weight": 1200},
            {"type": "BIGRAM_TRANSITION", "prev": "歡迎", "next": "新架構", "recommended_delta": 28.0},
            {"type": "BIGRAM_TRANSITION", "prev": "0912345678", "next": "測試", "recommended_delta": 25.0},
            {"type": "COMPOUND_WORD", "word": "新架構", "bopomofo": "ㄒㄧㄣ ㄐㄧㄚˋ ㄍㄡˋ", "weight": 750}
        ]
    });
    let signed_pkg = ruhi_settings::telemetry_sync::sign_tailcat_package(
        &raw_pkg,
        &priv_hex,
        Some("self-test"),
    )
    .expect("簽章失敗");
    test_client.set_signature_policy(true, vec![pub_hex]);
    let gate_res = test_client.import_tailcat_package(&signed_pkg);
    assert_eq!(gate_res["status"], "ok");
    assert_eq!(gate_res["signature_status"], "verified");
    assert_eq!(gate_res["blocked_unigram_rules"], 1);
    assert_eq!(gate_res["imported_compounds"], 1);
    assert_eq!(gate_res["imported_bigrams"], 1);
    if let Some(sid) = gate_res["snapshot_id"].as_str() {
        let rb = test_client.rollback_tailcat_snapshot(sid);
        assert_eq!(rb["status"], "ok");
    }

    // 6b. 驗證本機個人記憶定著提煉器 ➔ 安全晉升 ➔ 快照還原閉環
    let now_epoch = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(1_800_000_000);
    let cache_sample = format!(
        "# ruhi user_cache_lm v1\nL\t量測\t儀器\t\t10.0000\t{now_epoch}\t4\nW\tㄌㄘㄧ\t量測儀\t\t1.0000\t{now_epoch}\t4\n"
    );
    std::fs::write(sandbox_dir.join("user_cache_lm.tsv"), cache_sample).unwrap();
    let distill_rep = scan_personal_memory(&sandbox_dir, &test_client.data_dir, &DistillConfig::default());
    assert!(
        distill_rep
            .bigrams
            .iter()
            .any(|b| b.prev == "量測" && b.next == "儀器"),
        "應於暫存沙盒提煉出「量測 ➔ 儀器」個人二元搭配"
    );
    let promote_payload: Vec<Value> = distill_rep
        .bigrams
        .iter()
        .map(|b| json!({ "prev": b.prev, "next": b.next, "recommended_score": b.recommended_score }))
        .collect();
    let promote_res = test_client.promote_personal_bigrams(&promote_payload);
    assert_eq!(promote_res["status"], "ok");
    assert_eq!(promote_res["promoted"], 1);
    if let Some(psid) = promote_res["snapshot_id"].as_str() {
        let rb = test_client.rollback_tailcat_snapshot(psid);
        assert_eq!(rb["status"], "ok");
    }
    let _ = std::fs::remove_dir_all(&sandbox_dir);

    // 7. 驗證 app.save_all() 雙軌設定同步（於隔離暫存根目錄）
    app.save_all();
    let _ = std::fs::remove_dir_all(&test_root);

    println!("All headless self-tests passed for ruhi-settings!");
    0
}

#[cfg(target_os = "windows")]
unsafe fn find_any_settings_window_win32() -> Option<windows_sys::Win32::Foundation::HWND> {
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, FindWindowW, GetWindowTextW, IsWindow,
    };

    let exact_title: Vec<u16> = "RuhI（如喜）輸入法 — 現代化偏好設定中心\0"
        .encode_utf16()
        .collect();
    let h = FindWindowW(std::ptr::null(), exact_title.as_ptr());
    if !h.is_null() && IsWindow(h) != 0 {
        return Some(h);
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let mut buf = [0u16; 256];
        let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        if len > 0 {
            let title = String::from_utf16_lossy(&buf[..len as usize]);
            if title.starts_with("RuhI（如喜）輸入法 — 現代化偏好設定")
                || title.starts_with("RuhI Universal IME — Preferences")
                || title.starts_with("RuhI（如喜）入力システム — 環境設定")
                || title.starts_with("RuhI 범용 입력기 — 환경설정")
            {
                let out_ptr = lparam as *mut HWND;
                if !out_ptr.is_null() {
                    *out_ptr = hwnd;
                }
                return 0;
            }
        }
        1
    }

    let mut found: HWND = std::ptr::null_mut();
    let _ = EnumWindows(Some(enum_proc), &mut found as *mut HWND as LPARAM);
    if !found.is_null() && IsWindow(found) != 0 {
        Some(found)
    } else {
        None
    }
}

fn parse_studio_category_arg(raw: &str) -> Option<StudioCategory> {
    match raw.trim() {
        "Appearance" | "appearance" => Some(StudioCategory::Appearance),
        "AppearanceLang" | "appearance-lang" => Some(StudioCategory::AppearanceLang),
        "AppearanceInputMode" | "appearance-input-mode" => Some(StudioCategory::AppearanceInputMode),
        "AppearanceCandidateDesk" | "appearance-candidate-desk" => {
            Some(StudioCategory::AppearanceCandidateDesk)
        }
        "AppearanceThemeCapsule" | "appearance-theme-capsule" => {
            Some(StudioCategory::AppearanceThemeCapsule)
        }
        "KeyboardLayout" | "keyboard" => Some(StudioCategory::KeyboardLayout),
        "KeyboardCjkPhonetic" => Some(StudioCategory::KeyboardCjkPhonetic),
        "KeyboardCjkShape" => Some(StudioCategory::KeyboardCjkShape),
        "KeyboardJkEurasian" => Some(StudioCategory::KeyboardJkEurasian),
        "KeyboardHotkeysPunct" => Some(StudioCategory::KeyboardHotkeysPunct),
        "MixedEnglish" | "mixed-english" => Some(StudioCategory::MixedEnglish),
        "Grammar" | "grammar" => Some(StudioCategory::Grammar),
        "UserDict" | "user-dict" | "user_dict" => Some(StudioCategory::UserDict),
        "AiAndPrivacy" | "ai-privacy" | "privacy" => Some(StudioCategory::AiAndPrivacy),
        "About" | "about" => Some(StudioCategory::About),
        _ => None,
    }
}

fn studio_category_wire_name(cat: StudioCategory) -> &'static str {
    match cat {
        StudioCategory::Appearance => "Appearance",
        StudioCategory::AppearanceLang => "AppearanceLang",
        StudioCategory::AppearanceInputMode => "AppearanceInputMode",
        StudioCategory::AppearanceCandidateDesk => "AppearanceCandidateDesk",
        StudioCategory::AppearanceThemeCapsule => "AppearanceThemeCapsule",
        StudioCategory::KeyboardLayout => "KeyboardLayout",
        StudioCategory::KeyboardCjkPhonetic => "KeyboardCjkPhonetic",
        StudioCategory::KeyboardCjkShape => "KeyboardCjkShape",
        StudioCategory::KeyboardJkEurasian => "KeyboardJkEurasian",
        StudioCategory::KeyboardHotkeysPunct => "KeyboardHotkeysPunct",
        StudioCategory::MixedEnglish => "MixedEnglish",
        StudioCategory::Grammar => "Grammar",
        StudioCategory::UserDict => "UserDict",
        StudioCategory::AiAndPrivacy => "AiAndPrivacy",
        StudioCategory::About => "About",
    }
}

fn build_wakeup_payload(initial_cat: StudioCategory, focus_arg: &str) -> String {
    let wire_cat = studio_category_wire_name(initial_cat);
    let ts_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(1);
    let mut wakeup_map = serde_json::Map::new();
    wakeup_map.insert("ts".to_string(), json!(ts_ms));
    wakeup_map.insert("timestamp".to_string(), json!(ts_ms));
    wakeup_map.insert("tab".to_string(), json!(wire_cat));
    wakeup_map.insert("category".to_string(), json!(wire_cat));
    if !focus_arg.trim().is_empty() {
        wakeup_map.insert("focus".to_string(), json!(focus_arg.trim()));
    }
    Value::Object(wakeup_map).to_string()
}

fn write_wakeup_signal_files(root: &std::path::Path, payload: &str) {
    for p in &[
        root.join("settings_wakeup.json"),
        root.join("studio_wakeup.json"),
        root.join("dist").join("settings_wakeup.json"),
        root.join("dist").join("studio_wakeup.json"),
        root.join("scripts").join("settings_wakeup.json"),
        root.join("scripts").join("studio_wakeup.json"),
    ] {
        if let Some(parent) = p.parent() {
            if parent.is_dir() {
                let _ = std::fs::write(p, payload);
            }
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();

    if args.iter().any(|a| a == "--test") {
        std::process::exit(run_headless_self_test());
    }

    let mut is_tailcat_sync = false;
    let mut is_upload_revisions = false;
    let mut is_check_glms = false;
    let mut is_install_glms = false;
    let mut is_prompt_glms = false;
    let mut portable_init_dir = String::new();
    let mut portable_export_dir = String::new();
    let mut portable_import_dir = String::new();
    let mut portable_status_dir = String::new();
    let mut pull_community_url = String::new();
    let mut lang_arg = String::new();
    let mut tab_arg = String::new();
    let mut focus_arg = String::new();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--tailcat-sync" => is_tailcat_sync = true,
            "--upload-revisions" => is_upload_revisions = true,
            "--check-glms" => is_check_glms = true,
            "--install-glms" => is_install_glms = true,
            "--prompt-glms" => is_prompt_glms = true,
            "--portable-init" if i + 1 < args.len() => {
                portable_init_dir = args[i + 1].clone();
                i += 1;
            }
            "--portable-export" if i + 1 < args.len() => {
                portable_export_dir = args[i + 1].clone();
                i += 1;
            }
            "--portable-import" if i + 1 < args.len() => {
                portable_import_dir = args[i + 1].clone();
                i += 1;
            }
            "--portable-status" if i + 1 < args.len() => {
                portable_status_dir = args[i + 1].clone();
                i += 1;
            }
            "--pull-community" => {
                if i + 1 < args.len() && !args[i + 1].starts_with('-') {
                    pull_community_url = args[i + 1].clone();
                    i += 1;
                } else {
                    pull_community_url = "default".to_string();
                }
            }
            "--lang" | "-l" if i + 1 < args.len() => {
                lang_arg = args[i + 1].clone();
                i += 1;
            }
            "--tab" | "-t" if i + 1 < args.len() => {
                tab_arg = args[i + 1].clone();
                i += 1;
            }
            "--focus" if i + 1 < args.len() => {
                focus_arg = args[i + 1].clone();
                i += 1;
            }
            _ => {}
        }
        i += 1;
    }

    let root = resolve_ruhi_root();
    if !portable_init_dir.is_empty() {
        let vault = PathBuf::from(&portable_init_dir);
        match ruhi_settings::portable_vault::init_portable_vault(&vault) {
            Ok(manifest) => {
                println!("{}", serde_json::to_string_pretty(&manifest).unwrap_or_default());
                std::process::exit(0);
            }
            Err(err) => {
                eprintln!("[錯誤] 初始化隨身保管庫失敗：{err}");
                std::process::exit(1);
            }
        }
    }
    if !portable_export_dir.is_empty() {
        let vault = PathBuf::from(&portable_export_dir);
        let user_data_dir = resolve_user_dict_path(&root)
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| root.clone());
        match ruhi_settings::portable_vault::export_profile_to_vault(&root, &user_data_dir, &vault) {
            Ok(rep) => {
                println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default());
                std::process::exit(0);
            }
            Err(err) => {
                eprintln!("[錯誤] 匯出個人大腦至隨身保管庫失敗：{err}");
                std::process::exit(1);
            }
        }
    }
    if !portable_import_dir.is_empty() {
        let vault = PathBuf::from(&portable_import_dir);
        let user_data_dir = resolve_user_dict_path(&root)
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| root.clone());
        match ruhi_settings::portable_vault::import_profile_from_vault(&vault, &root, &user_data_dir) {
            Ok(rep) => {
                println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default());
                std::process::exit(0);
            }
            Err(err) => {
                eprintln!("[錯誤] 自隨身保管庫匯入個人大腦失敗：{err}");
                std::process::exit(1);
            }
        }
    }
    if !portable_status_dir.is_empty() {
        let vault = PathBuf::from(&portable_status_dir);
        let status = ruhi_settings::portable_vault::inspect_portable_vault(&vault);
        println!("{}", serde_json::to_string_pretty(&status).unwrap_or_default());
        std::process::exit(if status.profile_ok { 0 } else { 2 });
    }
    if is_check_glms {
        let glm_dir = ruhi_settings::glm_manager::resolve_glm_data_dir(&root);
        let manifest = ruhi_settings::glm_manager::load_expected_manifest(&root, &glm_dir);
        let rep = ruhi_settings::glm_manager::inspect_local_glm_status(&glm_dir, &manifest);
        println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default());
        std::process::exit(if rep.needs_install_or_upgrade { 2 } else { 0 });
    }
    if is_install_glms {
        let glm_dir = ruhi_settings::glm_manager::resolve_glm_data_dir(&root);
        let manifest = ruhi_settings::glm_manager::load_expected_manifest(&root, &glm_dir);
        let mut last_pct: u64 = 101;
        match ruhi_settings::glm_manager::install_glms_from_remote(&glm_dir, &manifest, |p| {
            let pct = if p.overall_total > 0 {
                (p.overall_downloaded.saturating_mul(100)) / p.overall_total
            } else {
                0
            };
            if pct != last_pct && (pct % 10 == 0 || pct == 100) {
                last_pct = pct;
                println!(
                    "[GLM {pct}%] ({}/{}) {}",
                    p.file_index.max(1),
                    p.total_files.max(1),
                    p.file_name
                );
            }
        }) {
            Ok(rep) => {
                println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default());
                std::process::exit(0);
            }
            Err(err) => {
                eprintln!("[錯誤] 安裝 GLMs 失敗：{err}");
                std::process::exit(1);
            }
        }
    }
    let settings = load_settings(&root);
    let mut sync_client = TelemetrySyncClient::new(Some(&root));
    sync_client.set_signature_policy(
        settings.ai_and_privacy.tailcat_require_signature,
        settings.ai_and_privacy.tailcat_trusted_pubkeys.clone(),
    );

    if is_tailcat_sync {
        let feed = if !pull_community_url.is_empty() && pull_community_url != "default" {
            pull_community_url.as_str()
        } else {
            settings.ai_and_privacy.tailcat_feed_url.as_str()
        };
        let res = sync_client.pull_community_rules_with_etag(feed, true);
        println!("{}", serde_json::to_string_pretty(&res).unwrap_or_default());
        return;
    }

    if !pull_community_url.is_empty() {
        let feed = if pull_community_url == "default" {
            settings.ai_and_privacy.tailcat_feed_url.as_str()
        } else {
            pull_community_url.as_str()
        };
        let res = sync_client.pull_community_rules_with_etag(feed, true);
        println!("{}", serde_json::to_string_pretty(&res).unwrap_or_default());
        return;
    }

    if is_upload_revisions {
        let webhook = settings.ai_and_privacy.cloud_sheet_webhook_url.as_str();
        let res = sync_client.upload_revisions_to_cloud_sheet(webhook, settings.ai_and_privacy.zero_pii_gateway);
        println!("{}", serde_json::to_string_pretty(&res).unwrap_or_default());
        return;
    }

    let mut initial_cat = if !focus_arg.trim().is_empty() {
        parse_studio_category_arg(&tab_arg).unwrap_or(StudioCategory::UserDict)
    } else {
        parse_studio_category_arg(&tab_arg).unwrap_or(StudioCategory::Appearance)
    };

    // Windows 單一實體檢查
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::ERROR_ALREADY_EXISTS;

        #[link(name = "kernel32")]
        extern "system" {
            fn CreateMutexW(
                lp_mutex_attributes: *const std::ffi::c_void,
                b_initial_owner: i32,
                lp_name: *const u16,
            ) -> *mut std::ffi::c_void;
        }

        let mutex_name: Vec<u16> = "Local\\RuhiSettingsSingleInstanceMutex\0"
            .encode_utf16()
            .collect();
        let _mutex = unsafe { CreateMutexW(std::ptr::null(), 1, mutex_name.as_ptr()) };
        let already_running = unsafe { windows_sys::Win32::Foundation::GetLastError() == ERROR_ALREADY_EXISTS };

        if already_running {
            let payload = build_wakeup_payload(initial_cat, &focus_arg);
            write_wakeup_signal_files(&root, &payload);
            unsafe {
                if let Some(hwnd) = find_any_settings_window_win32() {
                    use windows_sys::Win32::UI::WindowsAndMessaging::{
                        BringWindowToTop, IsIconic, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW,
                    };
                    if IsIconic(hwnd) != 0 {
                        ShowWindow(hwnd, SW_RESTORE);
                    } else {
                        ShowWindow(hwnd, SW_SHOW);
                    }
                    let _ = BringWindowToTop(hwnd);
                    let _ = SetForegroundWindow(hwnd);
                }
            }
            return;
        }
    }

    // Linux / macOS 單一實體檢查、即時喚醒與 Wayland 接力置頂（透過 Unix Domain Socket）
    #[cfg(unix)]
    let _unix_sock_guard: Option<UnixSettingsSocketGuard> = {
        use std::io::{BufRead, BufReader, Write};
        use std::os::unix::fs::PermissionsExt;
        use std::os::unix::net::{UnixListener, UnixStream};

        let sock_path = unix_settings_socket_path();
        if let Ok(mut stream) = UnixStream::connect(&sock_path) {
            let payload = build_wakeup_payload(initial_cat, &focus_arg);
            let _ = stream.set_write_timeout(Some(std::time::Duration::from_millis(800)));
            let _ = stream.set_read_timeout(Some(std::time::Duration::from_millis(800)));
            let _ = stream.write_all(payload.as_bytes());
            let _ = stream.write_all(b"\n");
            let _ = stream.flush();

            let mut reply_line = String::new();
            let mut reader = BufReader::new(&stream);
            let _ = reader.read_line(&mut reply_line);
            let reply_val = serde_json::from_str::<Value>(reply_line.trim()).ok();
            let is_handoff = reply_val
                .as_ref()
                .and_then(|v| v.get("action"))
                .and_then(Value::as_str)
                == Some("handoff");

            if is_handoff {
                if tab_arg.trim().is_empty() && focus_arg.trim().is_empty() {
                    if let Some(tab_str) = reply_val
                        .as_ref()
                        .and_then(|v| v.get("tab"))
                        .and_then(Value::as_str)
                    {
                        if let Some(cat) = parse_studio_category_arg(tab_str) {
                            initial_cat = cat;
                        }
                    }
                }
                let deadline =
                    std::time::Instant::now() + std::time::Duration::from_millis(1500);
                while sock_path.exists() && std::time::Instant::now() < deadline {
                    std::thread::sleep(std::time::Duration::from_millis(25));
                }
            } else {
                write_wakeup_signal_files(&root, &payload);
                return;
            }
        }

        if let Some(parent) = sock_path.parent() {
            if !parent.as_os_str().is_empty() {
                let _ = std::fs::create_dir_all(parent);
            }
        }
        if sock_path.exists() {
            let _ = std::fs::remove_file(&sock_path);
        }
        match UnixListener::bind(&sock_path) {
            Ok(listener) => {
                let _ = std::fs::set_permissions(&sock_path, PermissionsExt::from_mode(0o600));
                let sock_path_listener = sock_path.clone();
                std::thread::spawn(move || {
                    for conn in listener.incoming() {
                        let Ok(stream) = conn else {
                            continue;
                        };
                        let _ = stream
                            .set_read_timeout(Some(std::time::Duration::from_millis(300)));
                        let _ = stream
                            .set_write_timeout(Some(std::time::Duration::from_millis(500)));
                        let mut writer_opt = stream.try_clone().ok();
                        let mut line = String::new();
                        let mut reader = BufReader::new(stream);
                        let _ = reader.read_line(&mut line);
                        let val = serde_json::from_str::<Value>(line.trim()).unwrap_or_else(|_| {
                            let ts_ms = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .map(|d| d.as_millis() as u64)
                                .unwrap_or(1);
                            json!({ "ts": ts_ms })
                        });

                        let live_snapshot = UNIX_LIVE_STATE
                            .get_or_init(|| std::sync::Mutex::new(UnixLiveWindowState::default()))
                            .lock()
                            .map(|g| g.clone())
                            .unwrap_or_default();
                        let (should_handoff, reply_str) =
                            build_unix_socket_reply(&live_snapshot);

                        if let Some(ref mut writer) = writer_opt {
                            let _ = writer.write_all(reply_str.as_bytes());
                            let _ = writer.write_all(b"\n");
                            let _ = writer.flush();
                        }

                        if should_handoff {
                            let _ = std::fs::remove_file(&sock_path_listener);
                            if let Ok(ctx_guard) = UNIX_EGUI_CTX
                                .get_or_init(|| std::sync::Mutex::new(None))
                                .lock()
                            {
                                if let Some(ctx) = ctx_guard.as_ref() {
                                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                    ctx.request_repaint();
                                }
                            }
                            std::thread::sleep(std::time::Duration::from_millis(60));
                            std::process::exit(0);
                        }

                        if let Ok(mut q) = UNIX_WAKEUP_QUEUE
                            .get_or_init(|| std::sync::Mutex::new(None))
                            .lock()
                        {
                            *q = Some(val);
                        }
                        if let Ok(ctx_guard) = UNIX_EGUI_CTX
                            .get_or_init(|| std::sync::Mutex::new(None))
                            .lock()
                        {
                            if let Some(ctx) = ctx_guard.as_ref() {
                                ctx.request_repaint();
                            }
                        }
                    }
                });
                Some(UnixSettingsSocketGuard(sock_path))
            }
            Err(_) => None,
        }
    };

    if is_prompt_glms && tab_arg.trim().is_empty() && focus_arg.trim().is_empty() {
        initial_cat = StudioCategory::Grammar;
    }
    let lang_opt = if lang_arg.is_empty() { None } else { Some(lang_arg) };
    let mut app = RuhiStudioApp::new_with_lang(initial_cat, lang_opt);
    if is_prompt_glms && app.glm_report.needs_install_or_upgrade {
        app.show_glm_consent_modal = true;
    }
    if !focus_arg.trim().is_empty() {
        app.focus_user_dict_word(focus_arg.trim());
    }

    let mut viewport = egui::ViewportBuilder::default()
        .with_app_id("ruhi-settings")
        .with_title("RuhI（如喜）輸入法 — 現代化偏好設定中心")
        .with_inner_size([980.0, 680.0])
        .with_min_inner_size([720.0, 520.0]);
    if let Some((w, h, rgba)) = RuhiStudioApp::decode_ruhi_icon_rgba(false) {
        viewport = viewport.with_icon(std::sync::Arc::new(egui::IconData {
            rgba,
            width: w as u32,
            height: h as u32,
        }));
    }

    let native_options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    let _ = eframe::run_native(
        "RuhI（如喜）輸入法 — 現代化偏好設定中心",
        native_options,
        Box::new(|_cc| Ok(Box::new(app))),
    );
}

#[cfg(test)]
mod studio_logo_tests {
    use super::RuhiStudioApp;

    fn has_color(rgba: &[u8], rgb: [u8; 3]) -> usize {
        rgba.chunks_exact(4)
            .filter(|px| {
                let a = px[3];
                if a < 200 {
                    return false;
                }
                let r = ((px[0] as u16 * 255) / (a as u16)) as i16;
                let g = ((px[1] as u16 * 255) / (a as u16)) as i16;
                let b = ((px[2] as u16 * 255) / (a as u16)) as i16;
                (r - rgb[0] as i16).abs() <= 4
                    && (g - rgb[1] as i16).abs() <= 4
                    && (b - rgb[2] as i16).abs() <= 4
            })
            .count()
    }

    #[test]
    fn test_settings_studio_logo_rle3_decodes_dual_theme() {
        let (lw, lh, light) =
            RuhiStudioApp::decode_studio_logo_premul_rgba(false).expect("light studio logo");
        let (dw, dh, dark) =
            RuhiStudioApp::decode_studio_logo_premul_rgba(true).expect("dark studio logo");
        assert_eq!((lw, lh), (640, 100));
        assert_eq!((dw, dh), (640, 100));
        assert!(has_color(&light, [0x00, 0xA2, 0xE9]) > 80);
        assert!(has_color(&light, [0xE4, 0x00, 0x82]) > 30);
        assert!(has_color(&light, [0x2F, 0x31, 0x8B]) > 1500);
        assert_eq!(has_color(&light, [0xE8, 0xEE, 0xF8]), 0);
        assert!(has_color(&dark, [0xE8, 0xEE, 0xF8]) > 1500);
        assert_eq!(has_color(&dark, [0x2F, 0x31, 0x8B]), 0);
    }

    #[test]
    fn test_settings_ruhi_icon_rle1_decodes_brand_orange() {
        let (sw, sh, straight) =
            RuhiStudioApp::decode_ruhi_icon_rgba(false).expect("straight ruhi icon");
        let (pw, ph, premul) =
            RuhiStudioApp::decode_ruhi_icon_rgba(true).expect("premultiplied ruhi icon");
        assert_eq!((sw, sh), (128, 128));
        assert_eq!((pw, ph), (128, 128));
        assert_eq!(straight.len(), 128 * 128 * 4);
        assert_eq!(premul.len(), 128 * 128 * 4);

        assert!(has_color(&premul, [0xF5, 0x86, 0x34]) > 100);
        let straight_orange_count = straight
            .chunks_exact(4)
            .filter(|px| px[3] >= 200 && px[0] == 0xF5 && px[1] == 0x86 && px[2] == 0x34)
            .count();
        assert!(straight_orange_count > 100);
        assert!(straight
            .chunks_exact(4)
            .filter(|px| px[3] == 0)
            .all(|px| px == [0, 0, 0, 0]));
    }

    #[cfg(unix)]
    #[test]
    fn test_unix_single_instance_socket_wakeup_roundtrip() {
        use std::io::{BufRead, BufReader, Write};
        use std::os::unix::net::{UnixListener, UnixStream};

        let resolved_sock = super::unix_settings_socket_path();
        assert!(resolved_sock
            .to_string_lossy()
            .ends_with("ruhi_settings_single_instance.sock"));

        let payload = super::build_wakeup_payload(super::StudioCategory::KeyboardHotkeysPunct, "");
        let parsed_payload: super::Value = serde_json::from_str(&payload).unwrap();
        assert_eq!(
            parsed_payload.get("tab").and_then(|v| v.as_str()),
            Some("KeyboardHotkeysPunct")
        );

        let test_sock = std::env::temp_dir().join(format!(
            "ruhi_settings_wakeup_test_{}.sock",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&test_sock);
        let _guard = super::UnixSettingsSocketGuard(test_sock.clone());
        let listener = UnixListener::bind(&test_sock).unwrap();

        let sock_client = test_sock.clone();
        let payload_send = payload.clone();
        let h = std::thread::spawn(move || {
            let mut stream = UnixStream::connect(&sock_client).unwrap();
            stream.write_all(payload_send.as_bytes()).unwrap();
            stream.write_all(b"\n").unwrap();
            stream.flush().unwrap();
        });

        let (conn, _) = listener.accept().unwrap();
        let mut line = String::new();
        let mut reader = BufReader::new(conn);
        reader.read_line(&mut line).unwrap();
        h.join().unwrap();
        assert_eq!(line.trim(), payload);
    }

    #[cfg(unix)]
    #[test]
    fn test_unix_handoff_protocol_roundtrip() {
        use std::io::{BufRead, BufReader, Write};
        use std::os::unix::net::{UnixListener, UnixStream};

        let stay_state = super::UnixLiveWindowState {
            is_focused: true,
            is_minimized: false,
            current_category_wire: "Appearance",
            has_unsaved_edit: false,
        };
        let (should_handoff_stay, stay_json) = super::build_unix_socket_reply(&stay_state);
        assert!(!should_handoff_stay);
        let stay_parsed: super::Value = serde_json::from_str(&stay_json).unwrap();
        assert_eq!(stay_parsed["action"], "stay");

        let unsaved_bg_state = super::UnixLiveWindowState {
            is_focused: false,
            is_minimized: false,
            current_category_wire: "UserDict",
            has_unsaved_edit: true,
        };
        let (should_handoff_unsaved, _) = super::build_unix_socket_reply(&unsaved_bg_state);
        assert!(!should_handoff_unsaved);

        let bg_state = super::UnixLiveWindowState {
            is_focused: false,
            is_minimized: false,
            current_category_wire: "KeyboardHotkeysPunct",
            has_unsaved_edit: false,
        };
        let (should_handoff_bg, bg_json) = super::build_unix_socket_reply(&bg_state);
        assert!(should_handoff_bg);
        let bg_parsed: super::Value = serde_json::from_str(&bg_json).unwrap();
        assert_eq!(bg_parsed["action"], "handoff");
        assert_eq!(bg_parsed["tab"], "KeyboardHotkeysPunct");

        let min_state = super::UnixLiveWindowState {
            is_focused: true,
            is_minimized: true,
            current_category_wire: "AppearanceCandidateDesk",
            has_unsaved_edit: false,
        };
        let (should_handoff_min, min_json) = super::build_unix_socket_reply(&min_state);
        assert!(should_handoff_min);

        let test_sock = std::env::temp_dir().join(format!(
            "ruhi_settings_handoff_test_{}.sock",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&test_sock);
        let _guard = super::UnixSettingsSocketGuard(test_sock.clone());
        let listener = UnixListener::bind(&test_sock).unwrap();

        let payload = super::build_wakeup_payload(super::StudioCategory::Appearance, "");
        let sock_client = test_sock.clone();
        let payload_send = payload.clone();
        let h = std::thread::spawn(move || {
            let mut stream = UnixStream::connect(&sock_client).unwrap();
            stream.write_all(payload_send.as_bytes()).unwrap();
            stream.write_all(b"\n").unwrap();
            stream.flush().unwrap();
            let mut reply = String::new();
            let mut reader = BufReader::new(&stream);
            reader.read_line(&mut reply).unwrap();
            reply
        });

        let (conn, _) = listener.accept().unwrap();
        let mut writer = conn.try_clone().unwrap();
        let mut line = String::new();
        let mut reader = BufReader::new(conn);
        reader.read_line(&mut line).unwrap();
        assert_eq!(line.trim(), payload);
        writer.write_all(min_json.as_bytes()).unwrap();
        writer.write_all(b"\n").unwrap();
        writer.flush().unwrap();

        let client_reply = h.join().unwrap();
        let parsed_reply: super::Value = serde_json::from_str(client_reply.trim()).unwrap();
        assert_eq!(parsed_reply["action"], "handoff");
        assert_eq!(parsed_reply["tab"], "AppearanceCandidateDesk");
    }

    #[test]
    fn test_ui_scale_zoom_level_roundtrip_and_persistence() {
        assert_eq!(super::ui_scale_to_zoom_level(0.75), -3);
        assert_eq!(super::ui_scale_to_zoom_level(1.0), 0);
        assert_eq!(super::ui_scale_to_zoom_level(1.2), 2);
        assert_eq!(super::ui_scale_to_zoom_level(2.0), 10);
        assert_eq!(super::ui_scale_to_zoom_level(2.5), 15);

        assert!((super::zoom_level_to_ui_scale(-4) - 0.75).abs() < 1e-5);
        assert!((super::zoom_level_to_ui_scale(-3) - 0.75).abs() < 1e-5);
        assert!((super::zoom_level_to_ui_scale(0) - 1.0).abs() < 1e-5);
        assert!((super::zoom_level_to_ui_scale(2) - 1.2).abs() < 1e-5);
        assert!((super::zoom_level_to_ui_scale(10) - 2.0).abs() < 1e-5);
        assert!((super::zoom_level_to_ui_scale(15) - 2.5).abs() < 1e-5);

        let tmp_dir = std::env::temp_dir().join(format!(
            "ruhi_zoom_persist_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp_dir);
        std::fs::create_dir_all(&tmp_dir).unwrap();

        let mut settings = super::load_settings(&tmp_dir);
        settings.appearance.zoom_level = super::ui_scale_to_zoom_level(1.2);
        super::save_settings(&tmp_dir, &mut settings).unwrap();
        let reloaded = super::load_settings(&tmp_dir);
        assert_eq!(reloaded.appearance.zoom_level, 2);
        assert!((super::zoom_level_to_ui_scale(reloaded.appearance.zoom_level) - 1.2).abs() < 1e-5);

        let mut max_settings = super::load_settings(&tmp_dir);
        max_settings.appearance.zoom_level = super::ui_scale_to_zoom_level(2.5);
        super::save_settings(&tmp_dir, &mut max_settings).unwrap();
        let reloaded_max = super::load_settings(&tmp_dir);
        assert_eq!(reloaded_max.appearance.zoom_level, 15);
        assert!(
            (super::zoom_level_to_ui_scale(reloaded_max.appearance.zoom_level) - 2.5).abs() < 1e-5
        );

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}
