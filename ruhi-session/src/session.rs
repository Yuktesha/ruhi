use ruhi::engine::{EngineMode, EngineResponse};
use ruhi::fsm::HsuSyllable;
use ruhi::lexicon::{LexiconEntry, LexiconManager};
use ruhi::router::geo_hierarchy::CjkGeoHierarchy;
use ruhi::router::{LatticeDAG, MorphemeOntology};
use ruhi::RuhiEngine;
use serde::{Deserialize, Serialize};
use std::collections::{HashSet, VecDeque};
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

fn default_western_langs() -> Vec<String> {
    vec!["en".to_string(), "sa_am".to_string()]
}

fn default_halfwidth_punct() -> String {
    "fullwidth".to_string()
}

fn default_quick_key() -> String {
    "auto".to_string()
}

fn default_tab_mode() -> String {
    "associative".to_string()
}

fn default_tilde_mode() -> String {
    "punct".to_string()
}

fn default_initial_mode() -> String {
    "hsu".to_string()
}

fn default_chinese_mode() -> String {
    "hsu".to_string()
}

fn normalize_android_chinese_mode(raw: &str) -> String {
    match RuhiEngine::normalize_keyboard_mode(raw).as_str() {
        "auto" => "auto".to_string(),
        "standard" => "standard".to_string(),
        "et26" => "et26".to_string(),
        "pinyin" => "pinyin".to_string(),
        _ => "hsu".to_string(),
    }
}

fn default_true() -> bool {
    true
}

fn default_variant_preset() -> String {
    "general".to_string()
}

fn default_korean_layout() -> String {
    "romaja".to_string()
}

fn is_korean_dubeolsik_layout(raw: &str) -> bool {
    matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "dubeolsik" | "korean_2set" | "2set" | "ko_2set"
    )
}

fn default_classical_mode() -> String {
    "auto".to_string()
}

fn default_punctuation_commit_mode() -> String {
    "C".to_string()
}

fn default_backtick_inline_mode() -> String {
    "user_abbrev".to_string()
}

fn default_neural_lambda() -> f64 {
    4.5
}

fn default_neural_timeout_ms() -> u16 {
    35
}

fn default_space_behavior() -> String {
    "space_only".to_string()
}

fn default_q_cycle_max() -> usize {
    3
}

fn default_candidate_priority() -> String {
    "frequency".to_string()
}

fn default_shift_down_mode() -> String {
    "longkan".to_string()
}

fn default_mixed_english_mode() -> String {
    "contextual_stream".to_string()
}

fn default_mixed_english_min_len() -> usize {
    4
}

fn default_capslock_switch() -> String {
    "english_direct".to_string()
}

fn default_mode_switch_key() -> String {
    "capslock_and_long_shift".to_string()
}

fn default_backspace_mode() -> String {
    "three_tier".to_string()
}

fn normalize_space_behavior(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "commit" | "confirm" | "auto_commit" => "commit".to_string(),
        _ => "space_only".to_string(),
    }
}

fn normalize_punct_mode(raw: &str) -> String {
    match raw.trim().to_ascii_uppercase().as_str() {
        "A" => "A".to_string(),
        "B" => "B".to_string(),
        _ => "C".to_string(),
    }
}

fn normalize_backtick_inline_mode(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "aux_ime" => "aux_ime".to_string(),
        _ => "user_abbrev".to_string(),
    }
}

/// 跨平台輸入工作階段設定結構；所有欄位皆具預設值以維持與既有用戶端之 JSON 向下相容。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct RuhiSessionConfig {
    #[serde(default = "default_western_langs")]
    pub western_languages: Vec<String>,
    #[serde(default = "default_halfwidth_punct")]
    pub halfwidth_punct_mode: String,
    #[serde(default = "default_quick_key")]
    pub candidate_quick_key: String,
    #[serde(default = "default_tab_mode")]
    pub tab_key_mode: String,
    #[serde(default = "default_tilde_mode")]
    pub tilde_toggle_mode: String,
    #[serde(default)]
    pub shift_space_toggle_fullwidth: bool,
    #[serde(default)]
    pub enable_mixed_english: bool,
    #[serde(default = "default_initial_mode")]
    pub initial_keyboard_mode: String,
    #[serde(default = "default_chinese_mode")]
    pub chinese_keyboard_mode: String,
    #[serde(default = "default_true")]
    pub variant_memory_enabled: bool,
    #[serde(default = "default_true")]
    pub enable_recent_cache: bool,
    #[serde(default = "default_variant_preset")]
    pub variant_preset: String,
    #[serde(default = "default_classical_mode")]
    pub classical_mode: String,
    #[serde(default = "default_punctuation_commit_mode")]
    pub punctuation_commit_mode: String,
    // ── 桌面／跨平台選用擴充欄位（預設空白／停用，不影響 Android 既有 JSON） ──
    #[serde(default)]
    pub user_data_dir: String,
    #[serde(default)]
    pub enabled_keyboard_modes: Vec<String>,
    #[serde(default = "default_backtick_inline_mode")]
    pub backtick_inline_mode: String,
    #[serde(default)]
    pub mount_extensions: bool,
    #[serde(default = "default_korean_layout")]
    pub korean_layout: String,
    #[serde(default)]
    pub enable_neural_reranker: bool,
    #[serde(default = "default_neural_lambda")]
    pub neural_reranker_lambda: f64,
    #[serde(default = "default_neural_timeout_ms")]
    pub neural_reranker_timeout_ms: u16,
    #[serde(default)]
    pub neural_reranker_exe_path: String,
    #[serde(default)]
    pub neural_reranker_model_path: String,
    #[serde(default)]
    pub glm_reload_epoch: u64,
    #[serde(default = "default_space_behavior")]
    pub space_behavior: String,
    #[serde(default = "default_q_cycle_max")]
    pub q_cycle_max: usize,
    #[serde(default = "default_candidate_priority")]
    pub candidate_priority: String,
    #[serde(default = "default_shift_down_mode")]
    pub shift_down_mode: String,
    #[serde(default = "default_mixed_english_mode")]
    pub mixed_english_mode: String,
    #[serde(default = "default_mixed_english_min_len")]
    pub mixed_english_min_len: usize,
    #[serde(default = "default_capslock_switch")]
    pub capslock_switch: String,
    #[serde(default = "default_mode_switch_key")]
    pub mode_switch_key: String,
    #[serde(default = "default_backspace_mode")]
    pub backspace_mode: String,
    #[serde(default)]
    pub fullwidth_mode: bool,
    #[serde(default)]
    pub auto_live_headcode_candidates: bool,
    #[serde(default)]
    pub auto_prefer_standard: bool,
    #[serde(default)]
    pub homocode_mixed_tracks: Vec<ruhi::router::homocode_lattice::TrackConfigEntry>,
}

pub type AndroidConfig = RuhiSessionConfig;

impl Default for RuhiSessionConfig {
    fn default() -> Self {
        Self {
            western_languages: default_western_langs(),
            halfwidth_punct_mode: default_halfwidth_punct(),
            candidate_quick_key: default_quick_key(),
            tab_key_mode: default_tab_mode(),
            tilde_toggle_mode: default_tilde_mode(),
            shift_space_toggle_fullwidth: false,
            enable_mixed_english: false,
            initial_keyboard_mode: default_initial_mode(),
            chinese_keyboard_mode: default_chinese_mode(),
            variant_memory_enabled: true,
            enable_recent_cache: true,
            variant_preset: default_variant_preset(),
            classical_mode: default_classical_mode(),
            punctuation_commit_mode: default_punctuation_commit_mode(),
            user_data_dir: String::new(),
            enabled_keyboard_modes: Vec::new(),
            backtick_inline_mode: default_backtick_inline_mode(),
            mount_extensions: false,
            korean_layout: default_korean_layout(),
            enable_neural_reranker: false,
            neural_reranker_lambda: default_neural_lambda(),
            neural_reranker_timeout_ms: default_neural_timeout_ms(),
            neural_reranker_exe_path: String::new(),
            neural_reranker_model_path: String::new(),
            glm_reload_epoch: 0,
            space_behavior: default_space_behavior(),
            q_cycle_max: default_q_cycle_max(),
            candidate_priority: default_candidate_priority(),
            shift_down_mode: default_shift_down_mode(),
            mixed_english_mode: default_mixed_english_mode(),
            mixed_english_min_len: default_mixed_english_min_len(),
            capslock_switch: default_capslock_switch(),
            mode_switch_key: default_mode_switch_key(),
            backspace_mode: default_backspace_mode(),
            fullwidth_mode: false,
            auto_live_headcode_candidates: false,
            auto_prefer_standard: false,
            homocode_mixed_tracks: Vec::new(),
        }
    }
}

#[derive(Clone, Debug)]
struct SessionEditorSnapshot {
    pending: String,
    cursor: usize,
    anchor: Option<usize>,
    syllables: Vec<Option<String>>,
    segments: Vec<(usize, usize, String, String)>,
    pinned: HashSet<usize>,
    manual_cuts: HashSet<usize>,
    last_raw_ascii: Option<(usize, usize, String)>,
    homocode_spans: Vec<(usize, usize, String)>,
}

#[derive(Clone, Debug)]
struct SessionWesternRollback {
    pre_space_snapshot: SessionEditorSnapshot,
    corrected_text_len: usize,
    corrected_cursor: usize,
    pin_range: (usize, usize),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuhiSessionSnapshot {
    pub action: String,
    pub ui_mode: String,
    pub keyboard_mode: String,
    pub mode_badge: String,
    pub fullwidth_mode: bool,
    pub has_buffer: bool,
    pub show_candidates: bool,
    pub quick_select_active: bool,
    pub quick_key_mode: String,
    pub preedit: String,
    pub composed: String,
    pub cursor_pos: usize,
    pub selection_start: i32,
    pub selection_end: i32,
    pub candidates: Vec<String>,
    pub candidate_idx: usize,
    pub page_size: usize,
    pub committed_chunk: String,
    #[serde(default = "default_true")]
    pub insert_mode: bool,
    #[serde(default)]
    pub status_message: String,
}

pub type AndroidEngineSnapshot = RuhiSessionSnapshot;

pub struct RuhiSession {
    pub engine: RuhiEngine,
    data_dir: String,
    user_data_dir: String,
    pending_compose: String,
    pending_cursor: usize,
    pending_segments: Vec<(usize, usize, String, String)>,
    pending_syllables: Vec<Option<String>>,
    pending_sel_anchor: Option<usize>,
    pending_pinned: HashSet<usize>,
    pending_manual_cuts: HashSet<usize>,
    last_raw_ascii: Option<(usize, usize, String)>,
    pending_cand_active: bool,
    pending_cand_target_idx: usize,
    pending_cand_range: (usize, usize),
    pending_cand_list: Vec<String>,
    pending_cand_idx: usize,
    pending_cand_is_shift_down_lk: bool,
    pending_cand_is_tab_range: bool,
    pending_cand_homocode_ranges: std::collections::HashMap<usize, (usize, usize)>,
    pending_homocode_spans: Vec<(usize, usize, String)>,
    pending_split_awaiting_tail: Option<(usize, usize, usize, String)>,
    last_oov_latin_space_span: Option<(usize, usize, String)>,
    q_press_count: usize,
    q_last_char_idx: Option<usize>,
    undo_stack: VecDeque<SessionEditorSnapshot>,
    redo_stack: VecDeque<SessionEditorSnapshot>,
    last_western_autocorrect: Option<SessionWesternRollback>,
    insert_mode: bool,
    punctuation_commit_mode: String,
    space_behavior: String,
    q_cycle_max: usize,
    candidate_priority: ruhi::router::CandidatePriority,
    fed_left_ctx_signature: String,
    has_explicit_enabled_modes: bool,
    mount_extensions: bool,
    bound_runtime_engine_key: usize,
    mounted_extensions_key: usize,
    neural_reranker_configured: bool,
    last_glm_reload_epoch: u64,
    korean_dubeolsik_enabled: bool,
    backspace_mode: String,
    deleted_words: HashSet<String>,
    last_status_message: String,
    last_recompute_rescue: Option<SessionEditorSnapshot>,
    auto_live_headcode_candidates: bool,
    auto_prefer_standard: bool,
    live_hc_active: bool,
    live_hc_candidates: Vec<String>,
    live_hc_idx: usize,
}

pub type AndroidEngineSession = RuhiSession;

impl RuhiSession {
    fn normalize_enabled_modes(raw: &[String]) -> Vec<String> {
        let mut out = Vec::new();
        for m in raw {
            let norm = RuhiEngine::normalize_keyboard_mode(m);
            if !norm.is_empty() && !out.iter().any(|x| x == &norm) {
                out.push(norm);
            }
        }
        out
    }

    fn effective_user_data_dir(&self) -> &str {
        let trimmed = self.user_data_dir.trim();
        if !trimmed.is_empty() {
            trimmed
        } else {
            self.data_dir.trim()
        }
    }

    fn bind_user_paths_to_dir(engine: &mut RuhiEngine, dir_path: &Path) {
        engine.bind_user_cache_lm_path(&dir_path.join("user_cache_lm.tsv"));
        engine.bind_user_variant_prefs_path(&dir_path.join("variant_prefs.json"));
        engine.bind_user_sem_profile_path(&dir_path.join("user_sem_profile.rsem"));
        engine.bind_user_western_prefs_path(&dir_path.join("user_western_prefs.json"));
        let user_dict_path = dir_path.join("user_dict.tsv");
        if user_dict_path.is_file() {
            let _ = engine.lexicon.load_tsv(&user_dict_path, "user");
        }
        let user_trans_path = dir_path.join("transitions_user.tsv");
        if user_trans_path.is_file() {
            let _ = engine.transitions.load_tsv(&user_trans_path);
        }
    }

    fn load_deleted_words_from_dir(dir_path: &Path) -> HashSet<String> {
        let mut set = HashSet::new();
        let del_path = dir_path.join("deleted_dict.tsv");
        if let Ok(file) = File::open(&del_path) {
            for line in BufReader::new(file).lines().map_while(Result::ok) {
                let trimmed = line.trim_start_matches('\u{feff}').trim();
                if trimmed.is_empty() || trimmed.starts_with('#') {
                    continue;
                }
                if let Some(w) = trimmed.split('\t').next() {
                    let wt = w.trim_start_matches('\u{feff}').trim();
                    if !wt.is_empty() {
                        set.insert(wt.to_string());
                    }
                }
            }
        }
        set
    }

    fn current_engine_addr(&self) -> usize {
        (&self.engine as *const RuhiEngine) as usize
    }

    /// 於實例目前所處之記憶體位址確保綁定使用者讀寫路徑與掛載擴充輸入法（避免值移動後指標鍵值變更導致漏載）。
    pub fn ensure_runtime_bindings(&mut self) {
        let key = self.current_engine_addr();
        if self.bound_runtime_engine_key != key {
            let target_dir = self.effective_user_data_dir().to_string();
            if !target_dir.is_empty() {
                let p = PathBuf::from(&target_dir);
                if !self.user_data_dir.trim().is_empty() {
                    let _ = std::fs::create_dir_all(&p);
                }
                Self::bind_user_paths_to_dir(&mut self.engine, &p);
                self.deleted_words = Self::load_deleted_words_from_dir(&p);
            }
            self.bound_runtime_engine_key = key;
        }
        if self.engine.korean.is_dubeolsik_mode() != self.korean_dubeolsik_enabled {
            self.engine
                .korean
                .set_dubeolsik_mode(self.korean_dubeolsik_enabled);
        }
        if self.engine.backspace_mode() != self.backspace_mode {
            self.engine.set_backspace_mode(&self.backspace_mode);
        }
        self.ensure_extensions_mounted();
    }

    /// 於實例目前所處之記憶體位址確保掛載擴充輸入法（避免值移動後 `symbol_tree_key` 變更導致漏載）。
    pub fn ensure_extensions_mounted(&mut self) {
        if !self.mount_extensions {
            return;
        }
        let key = self.current_engine_addr();
        if self.mounted_extensions_key == key {
            return;
        }
        let mut root_bufs: Vec<PathBuf> = Vec::new();
        if !self.data_dir.trim().is_empty() {
            root_bufs.push(Path::new(&self.data_dir).join("extensions"));
        }
        if !self.user_data_dir.trim().is_empty() {
            let user_ext = Path::new(&self.user_data_dir).join("extensions");
            if !root_bufs.iter().any(|p| p == &user_ext) {
                root_bufs.push(user_ext);
            }
        }
        let root_refs: Vec<&Path> = root_bufs.iter().map(|p| p.as_path()).collect();
        if !root_refs.is_empty() {
            let _ = self.engine.mount_extensions_from_roots(&root_refs);
        }
        self.mounted_extensions_key = key;
    }

    pub fn new(data_dir: &str, config: RuhiSessionConfig) -> Self {
        let mut engine = RuhiEngine::new_with_data_dir(data_dir);
        let trimmed_user_dir = config.user_data_dir.trim().to_string();
        let bind_dir = if !trimmed_user_dir.is_empty() {
            let p = PathBuf::from(&trimmed_user_dir);
            let _ = std::fs::create_dir_all(&p);
            p
        } else {
            PathBuf::from(data_dir)
        };
        Self::bind_user_paths_to_dir(&mut engine, &bind_dir);
        let initial_deleted_words = Self::load_deleted_words_from_dir(&bind_dir);

        let explicit_modes = Self::normalize_enabled_modes(&config.enabled_keyboard_modes);
        let has_explicit_enabled_modes = !explicit_modes.is_empty();
        if has_explicit_enabled_modes {
            engine.set_enabled_keyboard_modes(explicit_modes);
            let allowed = engine.get_full_cycle_modes();
            let init_norm = RuhiEngine::normalize_keyboard_mode(&config.initial_keyboard_mode);
            let active_mode = if !init_norm.is_empty() && allowed.iter().any(|m| m == &init_norm) {
                init_norm
            } else {
                allowed
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "hsu".to_string())
            };
            engine.set_keyboard_mode(&active_mode);
            let cur_after = RuhiEngine::normalize_keyboard_mode(&engine.keyboard_mode);
            engine.last_keyboard_mode =
                if cur_after != "english" && allowed.iter().any(|m| m == "english") {
                    "english".to_string()
                } else {
                    allowed
                        .iter()
                        .find(|m| m.as_str() != cur_after)
                        .cloned()
                        .unwrap_or(cur_after)
                };
        } else {
            let chinese_mode = normalize_android_chinese_mode(&config.chinese_keyboard_mode);
            let init_norm = RuhiEngine::normalize_keyboard_mode(&config.initial_keyboard_mode);
            if init_norm == "english" {
                engine.set_enabled_keyboard_modes(vec![chinese_mode.clone(), "english".to_string()]);
                engine.set_keyboard_mode("english");
                engine.last_keyboard_mode = chinese_mode;
            } else {
                let active_cn =
                    if matches!(init_norm.as_str(), "auto" | "standard" | "et26" | "pinyin")
                        && chinese_mode == "hsu"
                    {
                        init_norm
                    } else {
                        chinese_mode
                    };
                engine.set_enabled_keyboard_modes(vec![active_cn.clone(), "english".to_string()]);
                engine.set_keyboard_mode(&active_cn);
                engine.last_keyboard_mode = "english".to_string();
            }
        }
        if RuhiEngine::normalize_keyboard_mode(&engine.keyboard_mode) == "auto"
            && config.auto_prefer_standard
        {
            engine.set_auto_prefer_standard(true);
        }

        let punct_mode = normalize_punct_mode(&config.punctuation_commit_mode);
        let space_behavior = normalize_space_behavior(&config.space_behavior);
        let q_cycle_max = config.q_cycle_max.clamp(1, 20);
        engine.q_popup_threshold = q_cycle_max;
        let mount_extensions = config.mount_extensions;
        let korean_dubeolsik_enabled = is_korean_dubeolsik_layout(&config.korean_layout);
        let backspace_mode = ruhi::engine::RuhiEngine::normalize_backspace_mode(&config.backspace_mode);
        engine.fullwidth_mode = config.fullwidth_mode;
        let mut session = Self {
            engine,
            data_dir: data_dir.to_string(),
            user_data_dir: trimmed_user_dir,
            pending_compose: String::new(),
            pending_cursor: 0,
            pending_segments: Vec::new(),
            pending_syllables: Vec::new(),
            pending_sel_anchor: None,
            pending_pinned: HashSet::new(),
            pending_manual_cuts: HashSet::new(),
            last_raw_ascii: None,
            pending_cand_active: false,
            pending_cand_target_idx: 0,
            pending_cand_range: (0, 0),
            pending_cand_list: Vec::new(),
            pending_cand_idx: 0,
            pending_cand_is_shift_down_lk: false,
            pending_cand_is_tab_range: false,
            pending_cand_homocode_ranges: std::collections::HashMap::new(),
            pending_homocode_spans: Vec::new(),
            pending_split_awaiting_tail: None,
            last_oov_latin_space_span: None,
            q_press_count: 0,
            q_last_char_idx: None,
            undo_stack: VecDeque::new(),
            redo_stack: VecDeque::new(),
            last_western_autocorrect: None,
            insert_mode: true,
            punctuation_commit_mode: punct_mode,
            space_behavior,
            q_cycle_max,
            candidate_priority: ruhi::router::CandidatePriority::from_str_lossy(&config.candidate_priority),
            fed_left_ctx_signature: String::new(),
            has_explicit_enabled_modes,
            mount_extensions,
            bound_runtime_engine_key: 0,
            mounted_extensions_key: 0,
            neural_reranker_configured: false,
            last_glm_reload_epoch: 0,
            korean_dubeolsik_enabled,
            backspace_mode,
            deleted_words: initial_deleted_words,
            last_status_message: String::new(),
            last_recompute_rescue: None,
            auto_live_headcode_candidates: config.auto_live_headcode_candidates,
            auto_prefer_standard: config.auto_prefer_standard,
            live_hc_active: false,
            live_hc_candidates: Vec::new(),
            live_hc_idx: 0,
        };
        session.apply_config_internal(config, false);

        // 在背景初始化階段主動預熱全域 OnceLock 索引，避免首字輸入卡頓
        let _ = CjkGeoHierarchy::global();
        let _ = MorphemeOntology::global();

        session
    }

    pub fn from_config_json(data_dir: &str, config_json: &str) -> Self {
        let clean = config_json.trim_start_matches('\u{feff}').trim();
        let cfg = serde_json::from_str::<RuhiSessionConfig>(clean).unwrap_or_default();
        Self::new(data_dir, cfg)
    }

    fn apply_config_internal(&mut self, config: RuhiSessionConfig, preserve_mode: bool) {
        let trimmed_user_dir = config.user_data_dir.trim();
        if !trimmed_user_dir.is_empty() && trimmed_user_dir != self.user_data_dir {
            let p = PathBuf::from(trimmed_user_dir);
            let _ = std::fs::create_dir_all(&p);
            Self::bind_user_paths_to_dir(&mut self.engine, &p);
            self.deleted_words = Self::load_deleted_words_from_dir(&p);
            self.user_data_dir = trimmed_user_dir.to_string();
            self.bound_runtime_engine_key = self.current_engine_addr();
            self.mounted_extensions_key = 0;
        } else {
            self.ensure_runtime_bindings();
        }

        let chinese_mode = normalize_android_chinese_mode(&config.chinese_keyboard_mode);
        let langs = if config.western_languages.is_empty() {
            default_western_langs()
        } else {
            config.western_languages
        };
        self.engine.set_western_languages(&langs);
        self.engine.halfwidth_punct_mode =
            match config.halfwidth_punct_mode.trim().to_ascii_lowercase().as_str() {
                "consistent" => "consistent".to_string(),
                _ => "fullwidth".to_string(),
            };
        self.engine.candidate_quick_key =
            match config.candidate_quick_key.trim().to_ascii_lowercase().as_str() {
                "1234" | "123456789" => "1234".to_string(),
                "asdf" | "asdfghjkl" => "asdf".to_string(),
                _ => "auto".to_string(),
            };
        self.engine.tab_key_mode = match config.tab_key_mode.trim().to_ascii_lowercase().as_str() {
            "boundary_cut" => "boundary_cut".to_string(),
            _ => "associative".to_string(),
        };
        self.backspace_mode =
            ruhi::engine::RuhiEngine::normalize_backspace_mode(&config.backspace_mode);
        self.engine.set_backspace_mode(&self.backspace_mode);
        self.engine.tilde_toggle_mode = if config.tilde_toggle_mode.trim().is_empty() {
            default_tilde_mode()
        } else {
            config.tilde_toggle_mode.trim().to_string()
        };
        self.engine.shift_space_toggle_fullwidth = config.shift_space_toggle_fullwidth;
        self.engine.enable_mixed_english = config.enable_mixed_english;
        if !config.mixed_english_mode.trim().is_empty() {
            self.engine.mixed_english_mode = config.mixed_english_mode.trim().to_string();
        }
        if config.mixed_english_min_len > 0 {
            self.engine.mixed_english_min_len = config.mixed_english_min_len;
        }
        self.engine.homocode_mixed_tracks = config.homocode_mixed_tracks.clone();
        if !config.shift_down_mode.trim().is_empty() {
            self.engine.shift_down_mode = config.shift_down_mode.trim().to_string();
        }
        self.punctuation_commit_mode = normalize_punct_mode(&config.punctuation_commit_mode);
        self.space_behavior = normalize_space_behavior(&config.space_behavior);
        self.q_cycle_max = config.q_cycle_max.clamp(1, 20);
        self.engine.q_popup_threshold = self.q_cycle_max;
        // 僅掛載注音（許氏／標準大千／倚天26）與歐文時預設使用 user_abbrev；桌面端可切換 aux_ime
        self.engine.backtick_inline_mode = normalize_backtick_inline_mode(&config.backtick_inline_mode);
        ruhi::router::variant_prefs::set_runtime_config(
            config.variant_memory_enabled,
            &config.variant_preset,
        );
        self.engine.set_recent_cache_enabled(config.enable_recent_cache);
        self.candidate_priority =
            ruhi::router::CandidatePriority::from_str_lossy(&config.candidate_priority);
        self.engine.set_classical_mode(
            ruhi::router::ClassicalRegisterMode::from_config_str(&config.classical_mode),
        );
        self.korean_dubeolsik_enabled = is_korean_dubeolsik_layout(&config.korean_layout);
        self.auto_live_headcode_candidates = config.auto_live_headcode_candidates;
        let prev_auto_pref = self.auto_prefer_standard;
        self.auto_prefer_standard = config.auto_prefer_standard;
        if !self.auto_live_headcode_candidates {
            self.clear_live_hc();
        }
        self.engine
            .korean
            .set_dubeolsik_mode(self.korean_dubeolsik_enabled);

        #[cfg(target_os = "android")]
        {
            let force_reload = config.glm_reload_epoch != self.last_glm_reload_epoch;
            // Android 行程內 CPU 採用多執行緒 NEON 雙向 L2R+R2L (rlnm_zh_tw / r2l)，跳過純純量 70M BiSem（保留給桌面 GPU 側車與未來行動端 GPU/Vulkan）
            let active = ruhi::router::neural_reranker::configure_in_process_from_data_dir(
                std::path::Path::new(&self.data_dir),
                config.enable_neural_reranker,
                config.neural_reranker_lambda,
                0.0,
                force_reload,
            );
            self.last_glm_reload_epoch = config.glm_reload_epoch;
            self.neural_reranker_configured = active;
        }
        #[cfg(not(target_os = "android"))]
        {
            if config.enable_neural_reranker {
                ruhi::router::neural_reranker::set_runtime_config(
                    true,
                    config.neural_reranker_lambda,
                    config.neural_reranker_timeout_ms,
                );
                self.neural_reranker_configured = true;
            } else if self.neural_reranker_configured {
                ruhi::router::neural_reranker::set_runtime_config(
                    false,
                    config.neural_reranker_lambda,
                    config.neural_reranker_timeout_ms,
                );
                self.neural_reranker_configured = false;
            }
            // 若設定檔指定了外掛神經重排 sidecar 執行檔或模型路徑（例如外部套件內部路徑），同步更新路由路徑
            let exe_trimmed = config.neural_reranker_exe_path.trim();
            let model_trimmed = config.neural_reranker_model_path.trim();
            if !exe_trimmed.is_empty() || !model_trimmed.is_empty() {
                let exe_opt = (!exe_trimmed.is_empty()).then(|| PathBuf::from(exe_trimmed));
                let model_opt = (!model_trimmed.is_empty()).then(|| PathBuf::from(model_trimmed));
                ruhi::router::neural_reranker::set_sidecar_paths(exe_opt, model_opt);
            }
            self.last_glm_reload_epoch = config.glm_reload_epoch;
        }

        if config.mount_extensions && !self.mount_extensions {
            self.mounted_extensions_key = 0;
        }
        self.mount_extensions = config.mount_extensions;
        if self.mount_extensions {
            self.ensure_extensions_mounted();
        }

        if preserve_mode {
            let explicit_modes = Self::normalize_enabled_modes(&config.enabled_keyboard_modes);
            if !explicit_modes.is_empty() {
                self.has_explicit_enabled_modes = true;
                let cur_norm = RuhiEngine::normalize_keyboard_mode(&self.engine.keyboard_mode);
                let mut preview_allowed = explicit_modes.clone();
                if preview_allowed.len() >= 2 && !preview_allowed.iter().any(|m| m == "english") {
                    preview_allowed.push("english".to_string());
                }
                if !preview_allowed.iter().any(|m| m == &cur_norm) {
                    self.consolidate_engine_to_pending();
                }
                self.engine.set_enabled_keyboard_modes(explicit_modes);
                let allowed = self.engine.get_full_cycle_modes();
                let cur_after = RuhiEngine::normalize_keyboard_mode(&self.engine.keyboard_mode);
                if !allowed.iter().any(|m| m == &cur_after) {
                    let init_norm =
                        RuhiEngine::normalize_keyboard_mode(&config.initial_keyboard_mode);
                    let fallback = if !init_norm.is_empty() && allowed.iter().any(|m| m == &init_norm)
                    {
                        init_norm
                    } else {
                        allowed
                            .first()
                            .cloned()
                            .unwrap_or_else(|| "hsu".to_string())
                    };
                    self.engine.set_keyboard_mode(&fallback);
                }
            } else {
                self.has_explicit_enabled_modes = false;
                let cur_norm = RuhiEngine::normalize_keyboard_mode(&self.engine.keyboard_mode);
                if cur_norm == "english" {
                    self.engine
                        .set_enabled_keyboard_modes(vec![chinese_mode.clone(), "english".to_string()]);
                    self.engine.last_keyboard_mode = chinese_mode;
                } else if cur_norm != chinese_mode {
                    self.consolidate_engine_to_pending();
                    self.engine
                        .set_enabled_keyboard_modes(vec![chinese_mode.clone(), "english".to_string()]);
                    self.engine.set_keyboard_mode(&chinese_mode);
                    self.engine.last_keyboard_mode = "english".to_string();
                } else {
                    self.engine
                        .set_enabled_keyboard_modes(vec![chinese_mode, "english".to_string()]);
                }
            }
        }
        if RuhiEngine::normalize_keyboard_mode(&self.engine.keyboard_mode) == "auto"
            && (config.auto_prefer_standard != prev_auto_pref || config.auto_prefer_standard)
        {
            self.engine
                .set_auto_prefer_standard(config.auto_prefer_standard);
        }
    }

    pub fn apply_config(&mut self, config: RuhiSessionConfig) -> RuhiSessionSnapshot {
        self.apply_config_internal(config, true);
        self.clear_live_hc();
        let resp = self.engine.build_response("apply_config", "");
        self.snapshot_from_response(&resp)
    }

    fn clear_live_hc(&mut self) {
        self.live_hc_active = false;
        self.live_hc_candidates.clear();
        self.live_hc_idx = 0;
    }

    fn refresh_live_hc(&mut self) {
        if !self.auto_live_headcode_candidates
            || self.pending_cand_active
            || self.engine.mode != EngineMode::Normal
            || self.engine.inline_longkan_active
        {
            self.clear_live_hc();
            return;
        }
        if let Some((_, cands)) = self.engine.peek_live_headcode_candidates() {
            if !cands.is_empty() {
                if cands != self.live_hc_candidates {
                    self.live_hc_idx = 0;
                } else {
                    self.live_hc_idx = self.live_hc_idx.min(cands.len().saturating_sub(1));
                }
                self.live_hc_active = true;
                self.live_hc_candidates = cands;
                return;
            }
        }
        self.clear_live_hc();
    }

    fn char_to_byte_idx(s: &str, char_idx: usize) -> usize {
        s.char_indices()
            .nth(char_idx)
            .map(|(idx, _)| idx)
            .unwrap_or(s.len())
    }

    fn pending_char_len(&self) -> usize {
        self.pending_compose.chars().count()
    }

    fn pending_selection_range(&self) -> Option<(usize, usize)> {
        let anchor = self.pending_sel_anchor?;
        let total = self.pending_char_len();
        let a = anchor.min(total);
        let b = self.pending_cursor.min(total);
        let (s, e) = if a <= b { (a, b) } else { (b, a) };
        if e > s {
            Some((s, e))
        } else {
            None
        }
    }

    fn shift_pending_segments(&mut self, at: usize, removed: usize, inserted: usize) {
        let end_removed = at + removed;
        let mut next = Vec::with_capacity(self.pending_segments.len());
        for (s, e, w, b) in &self.pending_segments {
            if *e <= at {
                next.push((*s, *e, w.clone(), b.clone()));
            } else if *s >= end_removed {
                let ns = *s - removed + inserted;
                let ne = *e - removed + inserted;
                if ne > ns {
                    next.push((ns, ne, w.clone(), b.clone()));
                }
            }
        }
        self.pending_segments = next;
        if !self.pending_homocode_spans.is_empty() {
            let mut next_hc = Vec::with_capacity(self.pending_homocode_spans.len());
            for (s, e, raw) in &self.pending_homocode_spans {
                if *e <= at {
                    next_hc.push((*s, *e, raw.clone()));
                } else if *s >= end_removed {
                    let ns = *s - removed + inserted;
                    let ne = *e - removed + inserted;
                    if ne > ns {
                        next_hc.push((ns, ne, raw.clone()));
                    }
                }
            }
            self.pending_homocode_spans = next_hc;
        }
        if let Some((p_start, p_len, t_len, raw)) = self.pending_split_awaiting_tail.take() {
            if p_start >= end_removed {
                self.pending_split_awaiting_tail =
                    Some((p_start - removed + inserted, p_len, t_len, raw));
            } else if p_start + p_len <= at {
                self.pending_split_awaiting_tail = Some((p_start, p_len, t_len, raw));
            }
        }
        if !self.pending_pinned.is_empty() {
            let diff = inserted as isize - removed as isize;
            self.pending_pinned = self
                .pending_pinned
                .iter()
                .filter(|&&idx| idx < at || idx >= end_removed)
                .map(|&idx| {
                    if idx >= end_removed {
                        (idx as isize + diff).max(0) as usize
                    } else {
                        idx
                    }
                })
                .collect();
        }
        if !self.pending_manual_cuts.is_empty() {
            let diff = inserted as isize - removed as isize;
            self.pending_manual_cuts = self
                .pending_manual_cuts
                .iter()
                .filter(|&&c| c <= at || c >= end_removed)
                .filter_map(|&c| {
                    let nc = if c >= end_removed {
                        (c as isize + diff).max(0) as usize
                    } else {
                        c
                    };
                    (nc > 0).then_some(nc)
                })
                .collect();
        }
    }

    fn clear_pending_candidates(&mut self) {
        self.pending_cand_active = false;
        self.pending_cand_target_idx = 0;
        self.pending_cand_range = (0, 0);
        self.pending_cand_list.clear();
        self.pending_cand_idx = 0;
        self.pending_cand_is_shift_down_lk = false;
        self.pending_cand_is_tab_range = false;
        self.pending_cand_homocode_ranges.clear();
        self.engine.set_shift_down_longkan_popup(false);
        self.engine.set_shift_down_mode_picker(false);
    }

    fn take_editor_snapshot(&self) -> SessionEditorSnapshot {
        SessionEditorSnapshot {
            pending: self.pending_compose.clone(),
            cursor: self.pending_cursor,
            anchor: self.pending_sel_anchor,
            syllables: self.pending_syllables.clone(),
            segments: self.pending_segments.clone(),
            pinned: self.pending_pinned.clone(),
            manual_cuts: self.pending_manual_cuts.clone(),
            last_raw_ascii: self.last_raw_ascii.clone(),
            homocode_spans: self.pending_homocode_spans.clone(),
        }
    }

    fn restore_editor_snapshot(&mut self, snap: SessionEditorSnapshot) {
        self.pending_compose = snap.pending;
        self.pending_cursor = snap.cursor;
        self.pending_sel_anchor = snap.anchor;
        self.pending_syllables = snap.syllables;
        self.pending_segments = snap.segments;
        self.pending_pinned = snap.pinned;
        self.pending_manual_cuts = snap.manual_cuts;
        self.last_raw_ascii = snap.last_raw_ascii;
        self.pending_homocode_spans = snap.homocode_spans;
        self.pending_split_awaiting_tail = None;
        self.last_oov_latin_space_span = None;
        self.clear_pending_candidates();
        self.engine.reset_buffer();
        self.engine.mode = EngineMode::Normal;
    }

    fn push_undo(&mut self) {
        self.last_western_autocorrect = None;
        let snap = self.take_editor_snapshot();
        self.undo_stack.push_back(snap);
        if self.undo_stack.len() > 100 {
            self.undo_stack.pop_front();
        }
        self.redo_stack.clear();
    }

    fn perform_undo(&mut self) -> bool {
        self.consolidate_engine_to_pending();
        self.last_western_autocorrect = None;
        if let Some(snap) = self.undo_stack.pop_back() {
            let current = self.take_editor_snapshot();
            self.redo_stack.push_back(current);
            self.restore_editor_snapshot(snap);
            true
        } else {
            false
        }
    }

    fn perform_redo(&mut self) -> bool {
        self.consolidate_engine_to_pending();
        self.last_western_autocorrect = None;
        if let Some(snap) = self.redo_stack.pop_back() {
            let current = self.take_editor_snapshot();
            self.undo_stack.push_back(current);
            self.restore_editor_snapshot(snap);
            true
        } else {
            false
        }
    }

    fn sync_pending_syllables_len(&mut self) {
        let len = self.pending_char_len();
        if self.pending_syllables.len() < len {
            self.pending_syllables.resize(len, None);
        } else if self.pending_syllables.len() > len {
            self.pending_syllables.truncate(len);
        }
    }

    fn shift_pending_syllables(&mut self, at: usize, removed: usize, inserted: usize) {
        let cur_len = self.pending_syllables.len();
        let s = at.min(cur_len);
        let e = (at + removed).min(cur_len);
        self.pending_syllables
            .splice(s..e, std::iter::repeat_n(None, inserted));
        self.sync_pending_syllables_len();
    }

    fn replace_pending_range(
        &mut self,
        start: usize,
        end: usize,
        replacement: &str,
        syllable_override: Option<String>,
        record_undo: bool,
    ) {
        let chars_len = self.pending_char_len();
        let rs = start.min(chars_len);
        let re = end.min(chars_len);
        if rs > re {
            return;
        }
        if record_undo {
            self.push_undo();
        }
        self.last_recompute_rescue = None;
        let sb = Self::char_to_byte_idx(&self.pending_compose, rs);
        let eb = Self::char_to_byte_idx(&self.pending_compose, re);
        let rep_len = replacement.chars().count();
        self.pending_compose.replace_range(sb..eb, replacement);
        self.shift_pending_segments(rs, re - rs, rep_len);
        self.shift_pending_syllables(rs, re - rs, rep_len);
        if let Some(syl) = syllable_override {
            let syls_parts: Vec<&str> = syl.split_whitespace().collect();
            if syls_parts.len() == rep_len {
                for (i, sp) in syls_parts.into_iter().enumerate() {
                    if let Some(slot) = self.pending_syllables.get_mut(rs + i) {
                        *slot = Some(sp.to_string());
                    }
                }
            } else if rep_len == 1 {
                if let Some(slot) = self.pending_syllables.get_mut(rs) {
                    *slot = Some(syl);
                }
            }
        }
    }

    fn is_western_char(c: char) -> bool {
        c.is_ascii_alphabetic()
            || c == '\''
            || ('\u{0300}'..='\u{036F}').contains(&c)
            || ruhi::western::WesternEngine::strip_char_diacritic(c).is_ascii_alphabetic()
            || RuhiEngine::is_western_non_ascii_letter_or_mark(c)
    }

    /// Unified Windows TSF target character index resolution ("游標永遠在字前").
    fn resolve_target_idx(chars: &[char], cur: usize) -> usize {
        if chars.is_empty() {
            return 0;
        }
        if cur < chars.len() {
            if chars[cur].is_whitespace() && cur > 0 {
                let mut i = cur;
                while i > 0 && chars[i].is_whitespace() {
                    i -= 1;
                }
                i
            } else if cur > 0 && Self::is_western_char(chars[cur - 1]) && chars[cur].is_ascii_punctuation() {
                cur - 1
            } else {
                cur
            }
        } else {
            let mut i = chars.len() - 1;
            while i > 0 && chars[i].is_whitespace() {
                i -= 1;
            }
            i
        }
    }

    fn lookup_punct_candidates(ch: char) -> Option<Vec<String>> {
        match ch {
            '，' | ',' => Some(vec!["，".into(), "、".into(), ",".into(), "﹐".into(), "﹑".into()]),
            '、' => Some(vec!["、".into(), "，".into(), "﹑".into(), ",".into()]),
            '。' | '.' => Some(vec![
                "。".into(), "……".into(), "…".into(), ".".into(), "．".into(),
                "·".into(), "‧".into(), "•".into(), "⋯".into(), "...".into(),
            ]),
            '？' | '?' => Some(vec!["？".into(), "?".into(), "⁇".into(), "⁈".into(), "¿".into()]),
            '！' | '!' => Some(vec!["！".into(), "!".into(), "‼".into(), "⁉".into(), "¡".into()]),
            '：' | ':' => Some(vec!["：".into(), ":".into(), "；".into(), ";".into()]),
            '；' | ';' => Some(vec!["；".into(), ";".into(), "：".into(), ":".into()]),
            '…' | '⋯' => Some(vec!["……".into(), "…".into(), "⋯".into(), "...".into()]),
            '·' | '‧' => Some(vec!["·".into(), "‧".into(), "•".into(), "。".into(), "．".into()]),
            '—' | '－' | '-' | '─' => Some(vec![
                "──".into(), "——".into(), "—".into(), "─".into(), "～".into(),
                "~".into(), "－".into(), "-".into(), "＿".into(), "_".into(),
            ]),
            '～' | '~' => Some(vec![
                "～".into(), "~".into(), "～～".into(), "〰".into(), "〜".into(),
                "—".into(), "──".into(), "——".into(), "－".into(), "-".into(),
            ]),
            '「' | '『' => Some(vec![
                "「".into(), "『".into(), "“".into(), "‘".into(), "\"".into(),
                "'".into(), "《".into(), "〈".into(), "【".into(), "〔".into(), "（".into(),
            ]),
            '」' | '』' => Some(vec![
                "」".into(), "』".into(), "”".into(), "’".into(), "\"".into(),
                "'".into(), "》".into(), "〉".into(), "】".into(), "〕".into(), "）".into(),
            ]),
            '《' | '〈' | '<' => Some(vec!["《".into(), "〈".into(), "「".into(), "『".into(), "【".into(), "〔".into(), "<".into()]),
            '》' | '〉' | '>' => Some(vec!["》".into(), "〉".into(), "」".into(), "』".into(), "】".into(), "〕".into(), ">".into()]),
            '（' | '(' => Some(vec!["（".into(), "(".into(), "【".into(), "〔".into(), "[".into(), "｛".into(), "{".into(), "《".into()]),
            '）' | ')' => Some(vec!["）".into(), ")".into(), "】".into(), "〕".into(), "]".into(), "｝".into(), "}".into(), "》".into()]),
            '[' | ']' | '〔' | '〕' | '【' | '】' => Some(vec![
                "【".into(), "】".into(), "〔".into(), "〕".into(), "[".into(), "]".into(), "（".into(), "）".into(),
            ]),
            _ => None,
        }
    }

    fn detect_target_word_and_cands_in_pending(&self) -> (usize, (usize, usize), Vec<String>) {
        let chars: Vec<char> = self.pending_compose.chars().collect();
        if chars.is_empty() {
            return (0, (0, 0), Vec::new());
        }
        let cur = self.pending_cursor.min(chars.len());
        let manual_range = self.pending_selection_range();
        let target_idx = Self::resolve_target_idx(&chars, cur);

        if let Some((start, end)) = manual_range {
            let target_word: String = chars[start..end].iter().collect();
            let addr_cands = self.engine.expand_household_address_for_marked_slice(&chars, start, end);
            if !addr_cands.is_empty() {
                return (start, (start, end), addr_cands);
            }
            let is_western_sel = chars[start..end].iter().all(|&c| {
                c.is_ascii_alphabetic()
                    || ruhi::western::WesternEngine::strip_char_diacritic(c).is_ascii_alphabetic()
            });
            if is_western_sel {
                let single_ch = if end - start == 1 { Some(chars[start]) } else { None };
                let cands = self.engine.western.lookup_down_arrow_candidates(&target_word, single_ch);
                return (start, (start, end), cands);
            }
            let syl_seq: Option<String> = {
                let sub_syls: Vec<&str> = self.pending_syllables[start..end]
                    .iter()
                    .filter_map(|s| s.as_deref())
                    .collect();
                (sub_syls.len() == (end - start)).then(|| sub_syls.join(" "))
            };
            let mut cands = if end - start == 1 {
                let start_syl = self.pending_syllables.get(start).and_then(|s| s.as_deref());
                self.engine.lexicon.lookup_char_candidates_with_bpm(chars[start], start_syl)
            } else {
                let mut wc = self.engine.lexicon.lookup_word_homophones_with_bpm(&target_word, syl_seq.as_deref());
                if wc.is_empty() {
                    let start_syl = self.pending_syllables.get(start).and_then(|s| s.as_deref());
                    wc = self.engine.lexicon.lookup_char_candidates_with_bpm(chars[start], start_syl);
                }
                wc
            };
            if !cands.iter().any(|x| x == &target_word) && !cands.is_empty() {
                cands.insert(0, target_word);
            }
            return (start, (start, end), cands);
        }

        let ch = chars[target_idx];
        if let Some(pc) = Self::lookup_punct_candidates(ch) {
            return (target_idx, (target_idx, (target_idx + 1).min(chars.len())), pc);
        }

        if let Some((fused_idx, fused_cands)) = self.engine.get_last_fused_longkan() {
            if fused_idx == target_idx && !fused_cands.is_empty() {
                let mut cands = fused_cands;
                for fam in self.engine.lookup_longkan_char_family(ch) {
                    if !cands.contains(&fam) {
                        cands.push(fam);
                    }
                }
                return (target_idx, (target_idx, (target_idx + 1).min(chars.len())), cands);
            }
        }

        // Japanese surface / segment lookup when in japanese mode
        if matches!(self.engine.keyboard_mode.as_str(), "japanese" | "jp" | "romaji") {
            if let Some((raw_start, raw_end, ref raw_ascii)) = self.last_raw_ascii {
                if target_idx >= raw_start && target_idx < raw_end && raw_end <= chars.len() {
                    let jp_cands = self.engine.japanese.lookup_down_candidates_for_romaji(raw_ascii);
                    if !jp_cands.is_empty() {
                        return (raw_start, (raw_start, raw_end), jp_cands);
                    }
                }
            }
            for (s_start, s_end, ref s_surf, ref s_raw) in &self.pending_segments {
                if target_idx >= *s_start && target_idx < *s_end && *s_end <= chars.len() {
                    let mut jp_seg_cands = if !s_raw.is_empty() {
                        self.engine.japanese.lookup_down_candidates_for_romaji(s_raw)
                    } else {
                        Vec::new()
                    };
                    for c in self.engine.japanese.lookup_down_candidates_for_surface(s_surf) {
                        if !jp_seg_cands.contains(&c) {
                            jp_seg_cands.push(c);
                        }
                    }
                    if !jp_seg_cands.is_empty() {
                        return (*s_start, (*s_start, *s_end), jp_seg_cands);
                    }
                }
            }
        }

        // Korean surface / segment lookup when in korean mode
        if matches!(self.engine.keyboard_mode.as_str(), "korean" | "ko" | "hangul" | "romaja") {
            if let Some((raw_start, raw_end, ref raw_ascii)) = self.last_raw_ascii {
                if target_idx >= raw_start && target_idx < raw_end && raw_end <= chars.len() {
                    let kr_cands = self.engine.korean.lookup_down_candidates_for_romaja(raw_ascii);
                    if !kr_cands.is_empty() {
                        return (raw_start, (raw_start, raw_end), kr_cands);
                    }
                }
            }
            for (s_start, s_end, ref s_surf, ref s_raw) in &self.pending_segments {
                if target_idx >= *s_start && target_idx < *s_end && *s_end <= chars.len() && !s_raw.is_empty() {
                    let mut kr_seg = self.engine.korean.lookup_down_candidates_for_romaja(s_raw);
                    for sc in self.engine.korean.lookup_down_candidates_for_surface(s_surf) {
                        if !kr_seg.contains(&sc) {
                            kr_seg.push(sc);
                        }
                    }
                    if !kr_seg.is_empty() {
                        return (*s_start, (*s_start, *s_end), kr_seg);
                    }
                }
            }
        }

        // Western track Down: diacritics & loanword variants (+ homocode cross-track candidates)
        if Self::is_western_char(ch) {
            let mut w_start = target_idx;
            while w_start > 0 && Self::is_western_char(chars[w_start - 1]) {
                w_start -= 1;
            }
            let mut w_end = target_idx + 1;
            while w_end < chars.len() && Self::is_western_char(chars[w_end]) {
                w_end += 1;
            }
            let span_word: String = chars[w_start..w_end].iter().collect();
            let mut loan_cands = if w_end - w_start >= 2 {
                let focus_offset = target_idx.saturating_sub(w_start);
                self.engine.western.lookup_word_down_candidates_at_offset(
                    &span_word,
                    Some(focus_offset),
                    Some(ch),
                )
            } else {
                Vec::new()
            };
            if !loan_cands.is_empty() {
                return (w_start, (w_start, w_end), loan_cands);
            }
            let ch_cands = self.engine.western.lookup_down_arrow_candidates(&ch.to_string(), Some(ch));
            if !ch_cands.is_empty() {
                return (target_idx, (target_idx, target_idx + 1), ch_cands);
            }
            let _ = &mut loan_cands;
        }

        // Diagonal pun construction check
        if let Some(((d_start, d_end), mut diag_cands)) = self
            .engine
            .lexicon
            .lookup_diagonal_pun_constructions(&chars, &self.pending_syllables, target_idx)
        {
            if target_idx == d_start || target_idx + 1 == d_end {
                let char_syl = self.pending_syllables.get(target_idx).and_then(|s| s.as_deref());
                for c in self.engine.lexicon.lookup_char_candidates_with_bpm(ch, char_syl) {
                    if !diag_cands.contains(&c) {
                        diag_cands.push(c);
                    }
                }
                return (target_idx, (d_start, d_end), diag_cands);
            }
        }

        // Single-source-of-truth rightward candidate collection, MRU recency boost & 3-mode sorting in `ruhi-core`
        let cache_key = self
            .engine
            .is_recent_cache_enabled()
            .then(|| self.engine.transitions.cache_lm_key());
        let now_secs = ruhi::router::cache_lm::current_unix_secs();
        let (target_range, sorted_cands) = ruhi::router::collect_and_rank_cjk_down_candidates(
            &self.engine.lexicon,
            &chars,
            &self.pending_syllables,
            &self.pending_segments,
            target_idx,
            self.candidate_priority,
            cache_key,
            now_secs,
        );
        if !sorted_cands.is_empty() {
            return (target_idx, target_range, sorted_cands);
        }

        let char_syl = self
            .pending_syllables
            .get(target_idx)
            .and_then(|s| s.as_deref());
        let mut final_idx = target_idx;
        let mut final_cands = self.engine.lexicon.lookup_char_candidates_with_bpm(ch, char_syl);
        if final_cands.is_empty() && target_idx > 0 {
            for i in (0..target_idx).rev() {
                let test_ch = chars[i];
                let test_punct = matches!(test_ch, '，' | '。' | '！' | '？' | '；' | '：' | '、' | '…' | '—' | '～');
                if !test_punct {
                    let test_syl = self.pending_syllables.get(i).and_then(|s| s.as_deref());
                    let test_cands = self.engine.lexicon.lookup_char_candidates_with_bpm(test_ch, test_syl);
                    if !test_cands.is_empty() {
                        final_idx = i;
                        final_cands = test_cands;
                        break;
                    }
                }
            }
        }
        if final_cands.is_empty() && final_idx < chars.len() && !chars[final_idx].is_whitespace() {
            final_cands.push(chars[final_idx].to_string());
        }
        (final_idx, (final_idx, (final_idx + 1).min(chars.len())), final_cands)
    }

    fn detect_up_arrow_target_and_cands_in_pending(&mut self) -> (usize, (usize, usize), Vec<String>) {
        let chars: Vec<char> = self.pending_compose.chars().collect();
        if chars.is_empty() {
            return (0, (0, 0), Vec::new());
        }
        let cur = self.pending_cursor.min(chars.len());
        let target_idx = Self::resolve_target_idx(&chars, cur);
        let manual_range = self.pending_selection_range();

        if let Some((start, end)) = manual_range {
            let sel_text: String = chars[start..end].iter().collect();
            if chars[start..end]
                .iter()
                .all(|&c| Self::is_western_char(c) || c.is_ascii_alphanumeric())
            {
                let prefix_before_word: String = chars[..start].iter().collect();
                let next_after_word: String = chars[end..].iter().collect();
                let mut cands = self.engine.lexicon.lookup_custom_abbrev_only_candidates(&sel_text);
                for w in self.engine.western.lookup_contextual_up_arrow_candidates(
                    &prefix_before_word,
                    &sel_text,
                    &next_after_word,
                ) {
                    if !cands.contains(&w) {
                        cands.push(w);
                    }
                }
                return (start, (start, end), cands);
            }
            let RuhiEngine { ref lexicon, ref mut transitions, .. } = self.engine;
            let (r_idx, r_range, cands) = lexicon.lookup_contextual_fuzzy_rescue(
                &chars,
                &self.pending_syllables,
                cur,
                Some((start, end)),
                transitions,
            );
            return (r_idx, r_range, cands);
        }

        let ch = chars[target_idx];
        if Self::is_western_char(ch) {
            let mut a_start = target_idx;
            while a_start > 0 && chars[a_start - 1].is_ascii_alphanumeric() {
                a_start -= 1;
            }
            let mut a_end = target_idx + 1;
            while a_end < chars.len() && chars[a_end].is_ascii_alphanumeric() {
                a_end += 1;
            }
            let alnum_word: String = chars[a_start..a_end].iter().collect();
            if alnum_word.chars().any(|c| c.is_ascii_digit()) {
                let alnum_cands = self.engine.lexicon.lookup_custom_abbrev_only_candidates(&alnum_word);
                if !alnum_cands.is_empty() {
                    return (a_start, (a_start, a_end), alnum_cands);
                }
            }

            let mut w_start = target_idx;
            while w_start > 0 && Self::is_western_char(chars[w_start - 1]) {
                w_start -= 1;
            }
            let mut w_end = target_idx + 1;
            while w_end < chars.len() && Self::is_western_char(chars[w_end]) {
                w_end += 1;
            }
            let word: String = chars[w_start..w_end].iter().collect();
            let prev_ctx: Option<String> = if w_start > 0 {
                let p_start = w_start.saturating_sub(2);
                Some(chars[p_start..w_start].iter().collect())
            } else if !self.engine.last_committed_word.is_empty() {
                Some(self.engine.last_committed_word.clone())
            } else {
                None
            };
            let kb_mode = self.engine.keyboard_mode.clone();
            let is_western_mode = self.engine.is_latin_mode
                || matches!(
                    kb_mode.to_lowercase().as_str(),
                    "english" | "en" | "latin" | "western" | "euro" | "sanskrit"
                );
            let is_shape_code_mode = matches!(
                kb_mode.as_str(),
                "cangjie" | "array30" | "ar30" | "longkan" | "lk"
            );
            let is_std_bpm_mode = matches!(kb_mode.as_str(), "standard" | "daikien");
            let word_len = word.chars().count();
            let high_conf_en = is_western_mode || self.engine.western.has_high_confidence_rescue(&word);
            let allow_headcode_primary = if is_shape_code_mode {
                word_len >= 3 && !high_conf_en
            } else if is_western_mode {
                false
            } else if is_std_bpm_mode {
                word_len >= 2
                    && ruhi::lexicon::LexiconEntry::convert_keys_to_bpm_headcode(&word, &kb_mode).is_some()
            } else if word_len >= 3 {
                !self.engine.western.has_high_confidence_rescue(&word)
            } else if word_len == 2 {
                !self.engine.western.has_explicit_up_arrow_rescue(&word)
            } else {
                false
            };
            let mut cands = self.engine.lexicon.lookup_custom_abbrev_only_candidates(&word);
            if allow_headcode_primary {
                let hc_list = if kb_mode == "cangjie" {
                    self.engine.cangjie.table.lookup_phrase_headcode(&word, &self.engine.lexicon)
                } else if matches!(kb_mode.as_str(), "array30" | "ar30") {
                    self.engine.array30.table.lookup_phrase_headcode(&word, &self.engine.lexicon)
                } else if matches!(kb_mode.as_str(), "longkan" | "lk") {
                    self.engine.longkan.table.lookup_phrase_headcode(&word, &self.engine.lexicon)
                } else {
                    let RuhiEngine { ref lexicon, ref mut transitions, .. } = self.engine;
                    lexicon.lookup_multi_char_headcode(&word, &kb_mode, prev_ctx.as_deref(), Some(transitions))
                };
                for w in hc_list {
                    if !cands.contains(&w) {
                        cands.push(w);
                    }
                }
                for w in self.engine.western.lookup_up_arrow_candidates(&word) {
                    if !cands.contains(&w) {
                        cands.push(w);
                    }
                }
            } else {
                let prefix_before_word: String = chars[..w_start].iter().collect();
                let next_after_word: String = chars[w_end..].iter().collect();
                for w in self.engine.western.lookup_contextual_up_arrow_candidates(
                    &prefix_before_word,
                    &word,
                    &next_after_word,
                ) {
                    if !cands.contains(&w) {
                        cands.push(w);
                    }
                }
            }
            return (w_start, (w_start, w_end), cands);
        } else if ch.is_ascii_alphanumeric() {
            let mut a_start = target_idx;
            while a_start > 0 && chars[a_start - 1].is_ascii_alphanumeric() {
                a_start -= 1;
            }
            let mut a_end = target_idx + 1;
            while a_end < chars.len() && chars[a_end].is_ascii_alphanumeric() {
                a_end += 1;
            }
            let alnum_word: String = chars[a_start..a_end].iter().collect();
            let alnum_cands = self.engine.lexicon.lookup_custom_abbrev_only_candidates(&alnum_word);
            if !alnum_cands.is_empty() {
                return (a_start, (a_start, a_end), alnum_cands);
            }
        }

        // Cross-track & headcode rescue via last_raw_ascii
        let mut cross_track_cands: Option<(usize, usize, Vec<String>)> = None;
        if let Some((raw_start, raw_end, ref raw_ascii)) = self.last_raw_ascii {
            if target_idx >= raw_start && target_idx < raw_end && raw_end <= chars.len() {
                let clean_ascii: String = raw_ascii.trim().chars().filter(|c| !c.is_whitespace()).collect();
                let kb_mode = self.engine.keyboard_mode.clone();
                let prev_ctx: Option<String> = if raw_start > 0 {
                    let p_start = raw_start.saturating_sub(2);
                    Some(chars[p_start..raw_start].iter().collect())
                } else if !self.engine.last_committed_word.is_empty() {
                    Some(self.engine.last_committed_word.clone())
                } else {
                    None
                };
                let clean_len = clean_ascii.chars().count();
                let is_shape_code_mode = matches!(
                    kb_mode.as_str(),
                    "cangjie" | "array30" | "ar30" | "longkan" | "lk"
                );
                let is_std_bpm_mode = matches!(kb_mode.as_str(), "standard" | "daikien");
                let is_western_mode = self.engine.is_latin_mode
                    || matches!(
                        kb_mode.to_lowercase().as_str(),
                        "english" | "en" | "latin" | "western" | "euro" | "sanskrit"
                    );
                let can_try_hc = if is_shape_code_mode {
                    clean_len >= 3 && !self.engine.western.has_high_confidence_rescue(&clean_ascii)
                } else if is_western_mode {
                    false
                } else if is_std_bpm_mode {
                    clean_len >= 2
                        && ruhi::lexicon::LexiconEntry::convert_keys_to_bpm_headcode(&clean_ascii, &kb_mode).is_some()
                } else if clean_len >= 3 {
                    !self.engine.western.has_high_confidence_rescue(&clean_ascii)
                } else if clean_len == 2 {
                    !self.engine.western.has_explicit_up_arrow_rescue(&clean_ascii)
                } else {
                    false
                };
                if can_try_hc {
                    let mut hc_cands = if kb_mode == "cangjie" {
                        self.engine.cangjie.table.lookup_phrase_headcode(&clean_ascii, &self.engine.lexicon)
                    } else if matches!(kb_mode.as_str(), "array30" | "ar30") {
                        self.engine.array30.table.lookup_phrase_headcode(&clean_ascii, &self.engine.lexicon)
                    } else if matches!(kb_mode.as_str(), "longkan" | "lk") {
                        self.engine.longkan.table.lookup_phrase_headcode(&clean_ascii, &self.engine.lexicon)
                    } else {
                        let RuhiEngine { ref lexicon, ref mut transitions, .. } = self.engine;
                        lexicon.lookup_multi_char_headcode(
                            &clean_ascii,
                            &kb_mode,
                            prev_ctx.as_deref(),
                            Some(transitions),
                        )
                    };
                    if !hc_cands.is_empty() {
                        for w in self.engine.western.lookup_up_arrow_candidates(&clean_ascii) {
                            if !hc_cands.contains(&w) {
                                hc_cands.push(w);
                            }
                        }
                        return (raw_start, (raw_start, raw_end), hc_cands);
                    }
                }
                let alpha_ascii: String = clean_ascii.chars().filter(|c| c.is_ascii_alphabetic()).collect();
                if alpha_ascii.len() >= 2 {
                    let mut w_cands = ruhi::western::WesternEngine::lookup_chinese_semantic_bridge(&alpha_ascii);
                    for w in self.engine.western.lookup_up_arrow_candidates(&alpha_ascii) {
                        if !w_cands.contains(&w) {
                            w_cands.push(w);
                        }
                    }
                    if !w_cands.is_empty() {
                        cross_track_cands = Some((raw_start, raw_end, w_cands));
                    }
                }
            }
        }

        let RuhiEngine { ref lexicon, ref mut transitions, .. } = self.engine;
        let (r_idx, (r_start, r_end), mut asian_cands) = lexicon.lookup_contextual_fuzzy_rescue(
            &chars,
            &self.pending_syllables,
            target_idx,
            None,
            transitions,
        );
        if let Some((ct_start, ct_end, ct_cands)) = cross_track_cands {
            if asian_cands.is_empty() {
                return (ct_start, (ct_start, ct_end), ct_cands);
            } else if ct_start == r_start && ct_end == r_end {
                for w in ct_cands {
                    if !asian_cands.contains(&w) {
                        asian_cands.push(w);
                    }
                }
            } else {
                for w in ct_cands.into_iter().take(3) {
                    if !asian_cands.contains(&w) {
                        asian_cands.push(w);
                    }
                }
            }
        }
        if !asian_cands.is_empty() {
            return (r_idx, (r_start, r_end), asian_cands);
        }
        (target_idx, (target_idx, (target_idx + 1).min(chars.len())), Vec::new())
    }

    fn filter_deleted_candidates(&self, cands: Vec<String>) -> Vec<String> {
        if self.deleted_words.is_empty() || cands.len() <= 1 {
            return cands;
        }
        let filtered: Vec<String> = cands
            .iter()
            .filter(|w| !self.deleted_words.contains(w.as_str()))
            .cloned()
            .collect();
        if filtered.is_empty() {
            cands
        } else {
            filtered
        }
    }

    fn open_pending_candidates_down(&mut self) -> bool {
        self.sync_pending_syllables_len();
        let (target_idx, target_range, raw_cands) = self.detect_target_word_and_cands_in_pending();
        let mut cands = self.filter_deleted_candidates(raw_cands);
        let mut hc_ranges: std::collections::HashMap<usize, (usize, usize)> =
            std::collections::HashMap::new();

        // 泛語言多軌同碼候選注入（僅在啟用歐漢混打且非輔助形碼專用選單時生效）
        if self.engine.is_mixed_english_active() {
            let chars: Vec<char> = self.pending_compose.chars().collect();
            if target_idx < chars.len() {
                let ch = chars[target_idx];
                let persisted_span = self
                    .pending_homocode_spans
                    .iter()
                    .rev()
                    .find(|&&(hs, he, _)| target_idx >= hs && target_idx < he && he <= chars.len())
                    .cloned();
                if let Some((hs, he, raw_str)) = persisted_span {
                    let left_ctx_owned: Option<String> = if hs > 0 {
                        let p0 = hs.saturating_sub(2);
                        Some(chars[p0..hs].iter().collect())
                    } else if !self.engine.last_committed_word.is_empty() {
                        Some(self.engine.last_committed_word.clone())
                    } else {
                        None
                    };
                    let span_surface: String = chars[hs..he].iter().collect();
                    let is_single_upper_lead = raw_str.len() >= 3
                        && raw_str.as_bytes()[0].is_ascii_uppercase()
                        && ch.is_ascii_uppercase()
                        && target_idx == hs
                        && he > hs + 1
                        && span_surface != raw_str;
                    if is_single_upper_lead {
                        // Case A: 游標停在 `A沒` 的 `A` — 置頂 `Amad`（置換 A沒 -> Amad），保留 `Á, À, Â...` 於後方（單字變音替換）
                        if !cands.contains(&raw_str) {
                            let mut shifted =
                                std::collections::HashMap::with_capacity(hc_ranges.len() + 1);
                            for (k, v) in hc_ranges {
                                shifted.insert(k + 1, v);
                            }
                            shifted.insert(0, (hs, he));
                            hc_ranges = shifted;
                            cands.insert(0, raw_str);
                        } else if let Some(pos) = cands.iter().position(|c| c == &raw_str) {
                            hc_ranges.insert(pos, (hs, he));
                        }
                    } else if target_idx > hs
                        && target_idx < he
                        && raw_str.len() >= 3
                        && raw_str.as_bytes()[0].is_ascii_uppercase()
                        && !Self::is_western_char(ch)
                    {
                        // Case B: 游標停在 `A沒` 的 `沒` — 保留中文同音字優先，補上 `Amad`（全區間）與 `mad`（僅尾巴）
                        if !cands.contains(&raw_str) {
                            let idx = cands.len();
                            cands.push(raw_str.clone());
                            hc_ranges.insert(idx, (hs, he));
                        }
                        let tail = raw_str[1..].to_string();
                        if tail.len() >= 2 && !cands.contains(&tail) {
                            let idx2 = cands.len();
                            cands.push(tail);
                            hc_ranges.insert(idx2, (hs + 1, he));
                        }
                    } else {
                        // Case C: 其他持久同碼區間（如句中 `mad` <-> `沒` 或選取 `Amad` 後再切回 `A沒`）
                        let cur_is_western = Self::is_western_char(ch);
                        let hc_cands = self.engine.query_homocode_candidates_for_raw(
                            &raw_str,
                            left_ctx_owned.as_deref(),
                            6,
                        );
                        for hc in hc_cands {
                            let want = if cur_is_western {
                                hc.track.is_cjk_zh()
                            } else {
                                hc.track.is_latin_like()
                            };
                            if want && hc.surface != span_surface && !cands.contains(&hc.surface) {
                                let idx = cands.len();
                                cands.push(hc.surface);
                                hc_ranges.insert(idx, (hs, he));
                            }
                        }
                        if cur_is_western
                            && raw_str.len() >= 3
                            && raw_str.as_bytes()[0].is_ascii_uppercase()
                        {
                            let split_dec = self
                                .engine
                                .decode_homocode_keystream(&raw_str, left_ctx_owned.as_deref())
                                .text;
                            if !split_dec.is_empty()
                                && split_dec != span_surface
                                && !cands.contains(&split_dec)
                            {
                                let idx = cands.len();
                                cands.push(split_dec);
                                hc_ranges.insert(idx, (hs, he));
                            }
                        }
                    }
                } else if Self::is_western_char(ch) {
                    let mut w_start = target_idx;
                    while w_start > 0 && Self::is_western_char(chars[w_start - 1]) {
                        w_start -= 1;
                    }
                    let mut w_end = target_idx + 1;
                    while w_end < chars.len() && Self::is_western_char(chars[w_end]) {
                        w_end += 1;
                    }
                    if w_end - w_start >= 2 {
                        let span_word: String = chars[w_start..w_end].iter().collect();
                        let left_ctx_owned: Option<String> = if w_start > 0 {
                            let p0 = w_start.saturating_sub(2);
                            Some(chars[p0..w_start].iter().collect())
                        } else if !self.engine.last_committed_word.is_empty() {
                            Some(self.engine.last_committed_word.clone())
                        } else {
                            None
                        };
                        let hc_cands = self.engine.query_homocode_candidates_for_raw(
                            &span_word,
                            left_ctx_owned.as_deref(),
                            6,
                        );
                        for hc in hc_cands {
                            if hc.track.is_cjk_zh()
                                && hc.surface != span_word
                                && !cands.contains(&hc.surface)
                            {
                                let idx = cands.len();
                                cands.push(hc.surface);
                                hc_ranges.insert(idx, (w_start, w_end));
                            }
                        }
                    }
                } else if let Some((raw_start, raw_end, ref raw_ascii)) = self.last_raw_ascii {
                    if target_idx >= raw_start
                        && target_idx < raw_end
                        && raw_end <= chars.len()
                        && raw_ascii.trim().len() >= 2
                    {
                        let clean_raw = raw_ascii.trim();
                        let mut left_ctx_owned: Option<String> = if raw_start > 0 {
                            let p0 = raw_start.saturating_sub(2);
                            Some(chars[p0..raw_start].iter().collect())
                        } else if !self.engine.last_committed_word.is_empty() {
                            Some(self.engine.last_committed_word.clone())
                        } else {
                            None
                        };
                        let (mut eff_start, eff_end) = (raw_start, raw_end);
                        if raw_end.saturating_sub(raw_start) > 1 {
                            let dec_text = self
                                .engine
                                .decode_homocode_keystream(clean_raw, left_ctx_owned.as_deref())
                                .text;
                            let dec_len = dec_text.chars().count();
                            if dec_len > 0 && dec_len < raw_end - raw_start {
                                eff_start = raw_end - dec_len;
                                left_ctx_owned = if eff_start > 0 {
                                    let p0 = eff_start.saturating_sub(2);
                                    Some(chars[p0..eff_start].iter().collect())
                                } else {
                                    None
                                };
                            } else if dec_len == 0 {
                                eff_start = target_idx;
                            }
                        }
                        if target_idx >= eff_start && target_idx < eff_end {
                            let hc_cands = self.engine.query_homocode_candidates_for_raw(
                                clean_raw,
                                left_ctx_owned.as_deref(),
                                6,
                            );
                            for hc in hc_cands {
                                if hc.track.is_latin_like() && !cands.contains(&hc.surface) {
                                    let idx = cands.len();
                                    cands.push(hc.surface);
                                    hc_ranges.insert(idx, (eff_start, eff_end));
                                }
                            }
                        }
                    }
                }
            }
        }

        if cands.is_empty() {
            return false;
        }
        self.pending_sel_anchor = None;
        self.pending_cand_active = true;
        self.pending_cand_target_idx = target_idx;
        self.pending_cand_range = target_range;
        self.pending_cand_list = cands;
        self.pending_cand_homocode_ranges = hc_ranges;
        self.pending_cand_idx = 0;
        self.pending_cand_is_shift_down_lk = false;
        self.pending_cursor = target_idx;
        true
    }

    fn open_pending_candidates_up(&mut self) -> bool {
        self.sync_pending_syllables_len();
        let (target_idx, target_range, raw_cands) = self.detect_up_arrow_target_and_cands_in_pending();
        let cands = self.filter_deleted_candidates(raw_cands);
        if cands.is_empty() {
            return false;
        }
        self.pending_sel_anchor = None;
        self.pending_cand_active = true;
        self.pending_cand_target_idx = target_idx;
        self.pending_cand_range = target_range;
        self.pending_cand_list = cands;
        self.pending_cand_idx = 0;
        self.pending_cand_is_shift_down_lk = false;
        self.pending_cursor = target_idx;
        true
    }

    fn open_pending_candidates_shift_down(&mut self) -> bool {
        let chars: Vec<char> = self.pending_compose.chars().collect();
        if chars.is_empty() {
            return false;
        }
        self.sync_pending_syllables_len();
        let cur = self.pending_cursor.min(chars.len());
        let target_idx = Self::resolve_target_idx(&chars, cur);
        let manual_range = self.pending_selection_range();
        let cur_mode = RuhiEngine::normalize_keyboard_mode(&self.engine.keyboard_mode);
        let cfg_mode = RuhiEngine::normalize_keyboard_mode(&self.engine.shift_down_mode);
        let (r_idx, r_range, raw_cands) =
            if cur_mode == cfg_mode && self.engine.get_active_shift_down_mode_override().is_none() {
                self.engine.set_shift_down_mode_picker(true);
                let rr = manual_range.unwrap_or((target_idx, (target_idx + 1).min(chars.len())));
                let picker: Vec<String> = self
                    .engine
                    .get_shift_down_mode_picker_options()
                    .into_iter()
                    .map(|(_, label)| label)
                    .collect();
                (target_idx, rr, picker)
            } else {
                self.engine.set_shift_down_mode_picker(false);
                let (ri, rr, sc) = self.engine.compute_shift_down_longkan_for_slice(
                    &chars,
                    &self.pending_syllables,
                    manual_range,
                    target_idx,
                );
                (ri, rr, self.filter_deleted_candidates(sc))
            };
        let cands = raw_cands;
        if cands.is_empty() {
            return false;
        }
        self.pending_sel_anchor = None;
        self.pending_cand_active = true;
        self.pending_cand_target_idx = r_idx;
        self.pending_cand_range = r_range;
        self.pending_cand_list = cands;
        self.pending_cand_idx = 0;
        self.pending_cand_is_shift_down_lk = true;
        self.pending_cursor = r_idx;
        true
    }

    fn apply_pending_candidate(&mut self, idx: usize) -> bool {
        if !self.pending_cand_active || idx >= self.pending_cand_list.len() {
            return false;
        }
        let chosen = self.pending_cand_list[idx].clone();
        if self.pending_cand_is_shift_down_lk && self.engine.is_shift_down_mode_picker() {
            if let Some(new_mode) = RuhiEngine::parse_shift_down_picker_candidate(&chosen) {
                self.engine.shift_down_mode = new_mode.clone();
                self.engine.set_active_shift_down_mode_override(Some(new_mode));
                self.engine.set_shift_down_mode_picker(false);
                return self.open_pending_candidates_shift_down();
            }
        }

        let target_range = self.pending_cand_range;
        let target_idx = self.pending_cand_target_idx;
        let chars: Vec<char> = self.pending_compose.chars().collect();
        let target_len = target_range.1.saturating_sub(target_range.0);
        let chosen_len = chosen.chars().count();
        let is_sym_cand = ruhi::symbol_tree::is_symbol_candidate(&chosen);
        let is_shift_down_lk = self.pending_cand_is_shift_down_lk;
        let is_tab_range = self.pending_cand_is_tab_range;
        let has_active_shape_buf = self.engine.cangjie.has_buffer()
            || self.engine.array30.has_buffer()
            || self.engine.four_corner.has_buffer();
        let is_zero_len_assoc = target_range.0 == target_range.1
            && ((target_range.0 > 0 && target_range.1 <= chars.len())
                || (has_active_shape_buf && target_range.1 <= chars.len()));
        let is_cjk_rightward_exact = !is_zero_len_assoc
            && !is_shift_down_lk
            && !is_sym_cand
            && !is_tab_range
            && self.pending_selection_range().is_none()
            && target_range.0 == target_idx
            && target_idx < chars.len()
            && !Self::is_western_char(chars[target_idx])
            && chosen_len >= 1
            && target_idx + chosen_len <= chars.len()
            && (chosen_len == 1 || target_range.1 >= target_idx + chosen_len);

        let homocode_range_override = self.pending_cand_homocode_ranges.get(&idx).copied();
        let (replace_start, replace_end) = if let Some((hs, he)) = homocode_range_override {
            (hs.min(chars.len()), he.min(chars.len()))
        } else if is_zero_len_assoc {
            (target_range.0, target_range.1)
        } else if is_cjk_rightward_exact {
            (target_idx, target_idx + chosen_len)
        } else if target_len == 1 && chosen_len > 1 && !is_sym_cand && !is_tab_range {
            let seg_match = self
                .pending_segments
                .iter()
                .find(|s| target_idx >= s.0 && target_idx < s.1 && (s.1 - s.0) == chosen_len && s.1 <= chars.len())
                .map(|s| (s.0, s.1));
            if let Some((s0, s1)) = seg_match {
                (s0, s1)
            } else if target_range.1 <= chars.len() {
                (target_range.0, target_range.1)
            } else if target_idx < chars.len() {
                (target_idx, target_idx + 1)
            } else {
                (chars.len(), chars.len())
            }
        } else if target_len >= 1
            && target_range.1 <= chars.len()
            && (chosen_len == target_len
                || chosen_len > 1
                || target_len == 1
                || is_shift_down_lk
                || is_sym_cand
                || is_tab_range
                || self.pending_selection_range().is_some())
        {
            // When target_range is multi-char (e.g. from word segment), picking a 1-char candidate
            // replaces ONLY the single char at target_idx unless is_shift_down_lk or picked multi-char!
            (target_range.0, target_range.1)
        } else if target_idx < chars.len() {
            (target_idx, target_idx + 1)
        } else {
            (chars.len(), chars.len())
        };

        let rejected: String = if replace_start < replace_end && replace_end <= chars.len() {
            chars[replace_start..replace_end].iter().collect()
        } else {
            String::new()
        };
        let prev_context: String = if replace_start > 0 {
            let p_start = replace_start.saturating_sub(2);
            chars[p_start..replace_start].iter().collect()
        } else {
            String::new()
        };
        let next_context: String = if replace_end < chars.len() {
            let n_end = (replace_end + 2).min(chars.len());
            chars[replace_end..n_end].iter().collect()
        } else {
            String::new()
        };

        let mut char_syl = self.pending_syllables.get(target_idx).cloned().flatten();
        if (is_shift_down_lk || replace_end.saturating_sub(replace_start) != chosen_len) && chosen_len == 1 {
            let should_update_bpm = match &char_syl {
                Some(existing_syl) => {
                    let norm_existing = ruhi::lexicon::LexiconEntry::normalize_bpm(existing_syl);
                    let mut has_matching = false;
                    self.engine.lexicon.for_each_word_match(&chosen, |e| {
                        if ruhi::lexicon::LexiconEntry::normalize_bpm(e.bopomofo) == norm_existing {
                            has_matching = true;
                        }
                    });
                    !has_matching
                }
                None => true,
            };
            if should_update_bpm {
                if let Some(found_bpm) = self.engine.lexicon.best_bopomofo_for_word(&chosen) {
                    char_syl = Some(found_bpm);
                }
            }
        }
        let is_wrap_pair = ruhi::symbol_tree::is_paired_wrap_symbol(&chosen);
        let treat_as_sym = is_sym_cand || is_tab_range;
        let eff_char_syl = if treat_as_sym { None } else { char_syl };
        let bpm_str = eff_char_syl.clone().unwrap_or_default();

        if !treat_as_sym && homocode_range_override.is_none() && !rejected.is_empty() && rejected != chosen {
            self.engine.record_revision(&bpm_str, &rejected, &chosen, &prev_context, &next_context);
        }
        if !is_sym_cand
            && !is_wrap_pair
            && homocode_range_override.is_none()
            && !rejected.is_empty()
            && rejected != chosen
            && rejected.chars().any(|c| ruhi::western::WesternEngine::strip_char_diacritic(c).is_ascii_alphabetic())
            && !chosen.chars().any(|c| {
                matches!(
                    c,
                    '\u{3100}'..='\u{312F}'
                        | '\u{3400}'..='\u{4DBF}'
                        | '\u{4E00}'..='\u{9FFF}'
                        | '\u{F900}'..='\u{FAFF}'
                        | '\u{3040}'..='\u{30FF}'
                        | '\u{AC00}'..='\u{D7AF}'
                )
            })
        {
            self.engine.western.record_candidate_choice(&rejected, &chosen);
        }

        let mut chosen_syls: Vec<Option<String>> = if treat_as_sym || is_wrap_pair {
            vec![None; chosen_len]
        } else if replace_end.saturating_sub(replace_start) == chosen_len && !is_shift_down_lk {
            let existing_slice: Vec<Option<String>> = (replace_start..replace_end)
                .map(|idx| self.pending_syllables.get(idx).cloned().flatten())
                .collect();
            if existing_slice.iter().all(|s| s.is_some()) {
                existing_slice
            } else {
                let (inferred, _) = self.engine.lexicon.infer_syllables_and_segments_for_text(&chosen);
                existing_slice
                    .into_iter()
                    .enumerate()
                    .map(|(off, cur_s)| {
                        cur_s.or_else(|| inferred.get(off).cloned().flatten()).or_else(|| {
                            if chosen_len == 1 {
                                eff_char_syl.clone()
                            } else {
                                None
                            }
                        })
                    })
                    .collect()
            }
        } else {
            let (mut inferred, _) = self.engine.lexicon.infer_syllables_and_segments_for_text(&chosen);
            if inferred.len() != chosen_len {
                inferred.resize(chosen_len, None);
            }
            if chosen_len == 1 && inferred.first().and_then(|s| s.as_ref()).is_none() {
                inferred[0] = eff_char_syl.clone();
            }
            inferred
        };
        if chosen_syls.len() != chosen_len {
            chosen_syls.resize(chosen_len, None);
        }

        let saved_fused = if is_shift_down_lk && chosen_len == 1 {
            Some((replace_start, self.pending_cand_list.clone()))
        } else {
            None
        };
        let preserved_homocode_raw: Option<String> = homocode_range_override.and_then(|(hs, he)| {
            self.pending_homocode_spans
                .iter()
                .rev()
                .find(|&&(s, e, _)| s == hs && e == he)
                .map(|(_, _, r)| r.clone())
        });
        if has_active_shape_buf && target_range.0 == target_range.1 {
            self.engine.reset_buffer();
        }
        self.replace_pending_range(replace_start, replace_end, &chosen, None, true);
        if let Some(raw_kept) = preserved_homocode_raw {
            let new_end = replace_start + chosen_len;
            self.pending_homocode_spans
                .retain(|&(s, e, _)| !(s == replace_start && e == new_end));
            self.pending_homocode_spans
                .push((replace_start, new_end, raw_kept));
            self.pending_homocode_spans.sort_by_key(|s| s.0);
        }
        self.sync_pending_syllables_len();
        let chosen_bpm_parts: Vec<String> = chosen_syls
            .iter()
            .filter_map(|s| s.as_ref().cloned())
            .collect();
        for (off, syl_opt) in chosen_syls.into_iter().enumerate() {
            if let Some(slot) = self.pending_syllables.get_mut(replace_start + off) {
                *slot = syl_opt;
            }
        }
        if !treat_as_sym && !is_wrap_pair && chosen_len >= 2 && chosen_bpm_parts.len() == chosen_len {
            self.pending_segments.push((
                replace_start,
                replace_start + chosen_len,
                chosen.clone(),
                chosen_bpm_parts.join(" "),
            ));
            self.pending_segments.sort_by_key(|s| s.0);
        }
        for i in replace_start..(replace_start + chosen_len) {
            self.pending_pinned.insert(i);
        }
        let next_cursor = if is_wrap_pair && chosen_len == 2 {
            replace_start + 1
        } else {
            (replace_start + chosen_len).min(self.pending_char_len())
        };
        self.pending_cursor = next_cursor;
        self.clear_pending_candidates();
        if !treat_as_sym && !is_wrap_pair && chosen.chars().any(LexiconManager::is_cjk_hanzi) {
            self.re_evaluate_joint_pending_and_engine();
            self.pending_cursor = next_cursor.min(self.pending_char_len());
        }
        if let Some(fused) = saved_fused {
            self.engine.set_last_fused_longkan(Some(fused));
        }
        true
    }

    fn remove_pending_range(&mut self, start: usize, end: usize) -> bool {
        let len = self.pending_char_len();
        let s = start.min(len);
        let e = end.min(len);
        if e <= s {
            return false;
        }
        let sb = Self::char_to_byte_idx(&self.pending_compose, s);
        let eb = Self::char_to_byte_idx(&self.pending_compose, e);
        self.pending_compose.replace_range(sb..eb, "");
        self.shift_pending_segments(s, e - s, 0);
        self.shift_pending_syllables(s, e - s, 0);
        self.pending_cursor = s;
        self.pending_sel_anchor = None;
        self.clear_pending_candidates();
        true
    }

    fn pending_word_boundaries(&self) -> Vec<usize> {
        use std::collections::BTreeSet;
        let chars: Vec<char> = self.pending_compose.chars().collect();
        let total = chars.len();
        if total == 0 {
            return vec![0];
        }
        let mut bset = BTreeSet::new();
        bset.insert(0);
        bset.insert(total);

        let mut covered = vec![false; total];
        for (s, e, _, _) in &self.pending_segments {
            if *s < total && *e <= total && *s < *e {
                bset.insert(*s);
                bset.insert(*e);
                for item in covered.iter_mut().take(*e).skip(*s) {
                    *item = true;
                }
            }
        }

        #[derive(PartialEq, Eq, Clone, Copy)]
        enum Kind {
            AsciiWord,
            HangulWord,
            Whitespace,
            Punct,
            CjkSingle,
            Other,
        }

        let classify = |ch: char| -> Kind {
            if ch.is_ascii_alphanumeric()
                || ch == '_'
                || ch == '\''
                || ('\u{0300}'..='\u{036F}').contains(&ch)
                || ruhi::western::WesternEngine::strip_char_diacritic(ch).is_ascii_alphabetic()
            {
                Kind::AsciiWord
            } else if ('\u{AC00}'..='\u{D7A3}').contains(&ch)
                || ('\u{3131}'..='\u{318E}').contains(&ch)
            {
                Kind::HangulWord
            } else if ch.is_whitespace() {
                Kind::Whitespace
            } else if ch.is_ascii_punctuation() || RuhiEngine::is_clause_punctuation(ch) {
                Kind::Punct
            } else if ('\u{4e00}'..='\u{9fa5}').contains(&ch)
                || ('\u{3400}'..='\u{4dbf}').contains(&ch)
            {
                Kind::CjkSingle
            } else {
                Kind::Other
            }
        };

        for i in 0..total {
            if !covered[i] && classify(chars[i]) == Kind::CjkSingle {
                bset.insert(i);
                bset.insert(i + 1);
            }
            if i > 0
                && !covered[i]
                && !covered[i - 1]
                && classify(chars[i]) != classify(chars[i - 1])
            {
                bset.insert(i);
            }
        }
        bset.into_iter().collect()
    }

    fn find_pending_prev_word(&self) -> usize {
        let chars: Vec<char> = self.pending_compose.chars().collect();
        let mut pos = self.pending_cursor.min(chars.len());
        while pos > 0 && chars[pos - 1].is_whitespace() {
            pos -= 1;
        }
        let boundaries = self.pending_word_boundaries();
        boundaries.iter().rev().copied().find(|&b| b < pos).unwrap_or(0)
    }

    fn find_pending_next_word(&self) -> usize {
        let chars: Vec<char> = self.pending_compose.chars().collect();
        let total = chars.len();
        let mut pos = self.pending_cursor.min(total);
        if pos < total && chars[pos].is_whitespace() {
            while pos < total && chars[pos].is_whitespace() {
                pos += 1;
            }
            return pos;
        }
        let boundaries = self.pending_word_boundaries();
        let mut next_b = boundaries.iter().copied().find(|&b| b > pos).unwrap_or(total);
        while next_b < total && chars[next_b].is_whitespace() {
            next_b += 1;
        }
        next_b
    }

    fn find_pending_prev_punct(&self) -> usize {
        let chars: Vec<char> = self.pending_compose.chars().collect();
        let cur = self.pending_cursor.min(chars.len());
        for i in (0..cur).rev() {
            if RuhiEngine::is_clause_punctuation(chars[i]) {
                return i;
            }
        }
        0
    }

    fn find_pending_next_punct(&self) -> usize {
        let chars: Vec<char> = self.pending_compose.chars().collect();
        let total = chars.len();
        let cur = self.pending_cursor.min(total);
        if cur < total {
            for i in (cur + 1)..total {
                if RuhiEngine::is_clause_punctuation(chars[i]) {
                    return i;
                }
            }
        }
        total
    }

    fn splice_into_pending(&mut self, chunk: &str) {
        if chunk.is_empty() {
            return;
        }
        self.splice_into_pending_with_undo(chunk, true);
    }

    fn splice_into_pending_with_undo(&mut self, chunk: &str, record_undo: bool) {
        if chunk.is_empty() {
            return;
        }
        if record_undo {
            self.push_undo();
        }
        if let Some((s, e)) = self.pending_selection_range() {
            self.remove_pending_range(s, e);
        }
        let ins_len = chunk.chars().count();
        let total = self.pending_char_len();
        let clamped_cur = self.pending_cursor.min(total);
        let overwrite_len = if !self.insert_mode && clamped_cur < total {
            ins_len.min(total - clamped_cur)
        } else {
            0
        };
        let sb = Self::char_to_byte_idx(&self.pending_compose, clamped_cur);
        let eb = Self::char_to_byte_idx(&self.pending_compose, clamped_cur + overwrite_len);
        self.pending_compose.replace_range(sb..eb, chunk);
        self.shift_pending_segments(clamped_cur, overwrite_len, ins_len);
        if let Some((p_start, p_len, t_len, full_raw)) = self.pending_split_awaiting_tail.clone() {
            if clamped_cur == p_start + p_len && ins_len >= t_len {
                self.pending_split_awaiting_tail = None;
                let he = p_start + p_len + t_len;
                self.pending_homocode_spans
                    .retain(|&(s, e, _)| !(s == p_start && e == he));
                self.pending_homocode_spans.push((p_start, he, full_raw));
                self.pending_homocode_spans.sort_by_key(|s| s.0);
            }
        }
        self.shift_pending_syllables(clamped_cur, overwrite_len, ins_len);
        self.pending_cursor = clamped_cur + ins_len;
        self.pending_sel_anchor = None;
        self.clear_pending_candidates();
    }

    fn remove_pending_char_at(&mut self, char_idx: usize) -> bool {
        let len = self.pending_char_len();
        if char_idx >= len {
            return false;
        }
        let start = Self::char_to_byte_idx(&self.pending_compose, char_idx);
        let end = Self::char_to_byte_idx(&self.pending_compose, char_idx + 1);
        self.pending_compose.replace_range(start..end, "");
        self.shift_pending_segments(char_idx, 1, 0);
        self.shift_pending_syllables(char_idx, 1, 0);
        self.pending_sel_anchor = None;
        self.clear_pending_candidates();
        true
    }

    fn try_pending_western_space_autocorrect_and_insert(&mut self, space_ch: char) -> bool {
        if space_ch != ' ' {
            return false;
        }
        let pre_snap = self.take_editor_snapshot();
        let chars: Vec<char> = pre_snap.pending.chars().collect();
        let cur = pre_snap.cursor.min(chars.len());
        if chars.is_empty() || cur == 0 {
            return false;
        }
        let before_cur = &chars[..cur];
        let mut tok_start = before_cur.len();
        while tok_start > 0
            && (before_cur[tok_start - 1].is_ascii_alphabetic()
                || RuhiEngine::is_western_non_ascii_letter_or_mark(before_cur[tok_start - 1]))
        {
            tok_start -= 1;
        }
        if tok_start >= cur {
            return false;
        }
        if tok_start > 0
            && (before_cur[tok_start - 1].is_alphanumeric()
                || RuhiEngine::is_western_token_boundary_blocker(before_cur[tok_start - 1]))
        {
            return false;
        }
        let prefix_before_token: String = before_cur[..tok_start].iter().collect();
        let token: String = before_cur[tok_start..].iter().collect();
        let Some(ac) = self
            .engine
            .western
            .evaluate_space_autocorrect(&prefix_before_token, &token)
        else {
            return false;
        };
        let rep_start = cur.saturating_sub(ac.replace_chars);
        if (rep_start..cur).any(|idx| pre_snap.pinned.contains(&idx)) {
            return false;
        }

        self.push_undo();
        let rep_with_space = format!("{}{}", ac.replacement, space_ch);
        let rep_chars_len = ac.replacement.chars().count();
        self.replace_pending_range(rep_start, cur, &rep_with_space, None, false);
        for i in rep_start..(rep_start + rep_chars_len) {
            self.pending_pinned.insert(i);
        }
        let new_cur = (rep_start + rep_chars_len + 1).min(self.pending_char_len());
        self.pending_cursor = new_cur;
        let new_len = self.pending_char_len();
        self.last_western_autocorrect = Some(SessionWesternRollback {
            pre_space_snapshot: pre_snap,
            corrected_text_len: new_len,
            corrected_cursor: new_cur,
            pin_range: (tok_start, cur),
        });
        true
    }

    fn try_take_pending_western_rollback(&mut self) -> Option<SessionWesternRollback> {
        let rb = self.last_western_autocorrect.take()?;
        if self.pending_char_len() == rb.corrected_text_len
            && self.pending_cursor == rb.corrected_cursor
        {
            Some(rb)
        } else {
            None
        }
    }

    fn engine_has_active_buffer(&self) -> bool {
        !self.engine.composed_sentence.is_empty()
            || self.engine.fsm.has_pending()
            || !self.engine.raw_ascii_buffer.is_empty()
            || ruhi::pinyin::has_buffer(self.engine.symbol_tree_key())
            || self.engine.inline_longkan_active
            || self.engine.mode != EngineMode::Normal
            || self.engine.is_backslash_escape_pending()
    }

    fn engine_has_live_preview_submode(&self) -> bool {
        matches!(
            self.engine.mode,
            EngineMode::QuickNum
                | EngineMode::TemplateSelect
                | EngineMode::LexiconSwitch
                | EngineMode::SymbolTree
        ) || self.engine.inline_longkan_active
            || (matches!(self.engine.keyboard_mode.as_str(), "japanese" | "jp" | "romaji")
                && self.engine.japanese.has_buffer())
            || (matches!(
                self.engine.keyboard_mode.as_str(),
                "korean" | "ko" | "hangul" | "romaja"
            ) && self.engine.korean.has_buffer())
            || (matches!(
                self.engine.keyboard_mode.as_str(),
                "pinyin" | "py" | "hanyu" | "tongyong" | "hanyupinyin" | "tongyongpinyin"
            ) && ruhi::pinyin::has_buffer(self.engine.symbol_tree_key()))
            || (self.engine.keyboard_mode == "cangjie" && self.engine.cangjie.has_buffer())
            || (matches!(self.engine.keyboard_mode.as_str(), "array30" | "ar30")
                && self.engine.array30.has_buffer())
            || (matches!(self.engine.keyboard_mode.as_str(), "four_corner" | "4corner" | "fc")
                && self.engine.four_corner.has_buffer())
            || (matches!(self.engine.keyboard_mode.as_str(), "longkan" | "lk")
                && self.engine.longkan.has_buffer())
    }

    pub fn has_buffer(&self) -> bool {
        !self.pending_compose.is_empty() || self.engine_has_active_buffer()
    }

    fn consolidate_engine_to_pending(&mut self) {
        if matches!(self.engine.mode, EngineMode::Normal | EngineMode::CandidatePopup)
            && !self.engine.inline_longkan_active
            && !self.engine.is_english_keyboard_mode()
            && self.engine.fsm.has_pending()
            && !self.engine.is_latin_mode
        {
            self.engine.fsm.commit_current('1');
            self.engine.update_sentence_composition();
        }
        let is_kr_chunk = self.engine.korean.has_buffer();
        let is_py_chunk = ruhi::pinyin::has_buffer(self.engine.symbol_tree_key());
        let is_jp_chunk = !self.engine.japanese.raw_romaji.is_empty();
        let is_fc_chunk = self.engine.four_corner.has_buffer();

        let (segment, seg_bounds, eng_syls, eng_cur, raw_ascii) = if is_py_chunk {
            let s = ruhi::pinyin::active_commit_text(self.engine.symbol_tree_key());
            let c = s.chars().count();
            let raw = ruhi::pinyin::make_preedit(self.engine.symbol_tree_key());
            (s, Vec::new(), Vec::new(), c, raw)
        } else if !self.engine.composed_sentence.is_empty() {
            let s = self.engine.composed_sentence.clone();
            let mut bounds: Vec<(usize, usize, String, String)> = self
                .engine
                .segments
                .iter()
                .map(|n| (n.start_idx, n.end_idx, n.word.clone(), n.bopomofo.clone()))
                .collect();
            let syls: Vec<Option<String>> = if self.engine.fsm.syllables.len() == s.chars().count() {
                self.engine
                    .fsm
                    .syllables
                    .iter()
                    .map(|sy| Some(sy.bopomofo_display()))
                    .collect()
            } else if !is_jp_chunk
                && !is_kr_chunk
                && !self.engine.is_english_keyboard_mode()
                && !self.engine.is_latin_mode
            {
                let (inf_syls, inf_segs) =
                    self.engine.lexicon.infer_syllables_and_segments_for_text(&s);
                if bounds.is_empty() && !inf_segs.is_empty() {
                    bounds = inf_segs;
                }
                inf_syls
            } else {
                Vec::new()
            };
            let raw = if is_kr_chunk {
                self.engine.korean.raw_romaja.clone()
            } else if is_jp_chunk {
                self.engine.japanese.raw_romaji.clone()
            } else if !self.engine.cangjie.buffer.is_empty() {
                self.engine.cangjie.buffer.clone()
            } else if !self.engine.array30.buffer.is_empty() {
                self.engine.array30.buffer.clone()
            } else if !self.engine.four_corner.buffer.is_empty() {
                self.engine.four_corner.buffer.clone()
            } else if !self.engine.longkan.buffer.is_empty() {
                self.engine.longkan.buffer.clone()
            } else {
                self.engine.raw_ascii_buffer.clone()
            };
            let eng_count = s.chars().count();
            if (is_jp_chunk || is_kr_chunk || (is_fc_chunk && eng_count > 1))
                && bounds.is_empty()
                && eng_count > 0
            {
                bounds.push((0, eng_count, s.clone(), raw.clone()));
            }
            let c = self.engine.cursor_pos.min(eng_count);
            (s, bounds, syls, c, raw)
        } else if !self.engine.raw_ascii_buffer.is_empty() {
            let s = self.engine.raw_ascii_buffer.clone();
            let c = s.chars().count();
            (s.clone(), Vec::new(), Vec::new(), c, s)
        } else {
            (String::new(), Vec::new(), Vec::new(), 0, String::new())
        };
        let eng_pinned: Vec<usize> = self.engine.user_pinned.keys().copied().collect();
        let saved_fused = self.engine.get_last_fused_longkan();
        let eng_cuts: Vec<usize> = self.engine.manual_cuts.iter().copied().collect();
        if !segment.is_empty() {
            let insert_at = self.pending_cursor.min(self.pending_char_len());
            let seg_len = segment.chars().count();
            self.engine.capture_sentence_revision_before_commit("");
            self.engine.record_committed(&segment);
            self.splice_into_pending(&segment);
            for (s, e, w, b) in seg_bounds {
                if e > s {
                    self.pending_segments.push((insert_at + s, insert_at + e, w, b));
                }
            }
            if !eng_syls.is_empty() {
                self.sync_pending_syllables_len();
                for (offset, sy) in eng_syls.into_iter().enumerate() {
                    if let Some(slot) = self.pending_syllables.get_mut(insert_at + offset) {
                        *slot = sy;
                    }
                }
            }
            for p in eng_pinned {
                if p < seg_len {
                    self.pending_pinned.insert(insert_at + p);
                }
            }
            for c in eng_cuts {
                if c > 0 && c < seg_len {
                    self.pending_manual_cuts.insert(insert_at + c);
                }
            }
            if !raw_ascii.is_empty() {
                let raw_trim = raw_ascii.trim();
                let seg_end = insert_at + seg_len;
                if self.engine.is_mixed_english_active()
                    && raw_trim.len() >= 2
                    && raw_trim.bytes().all(|b| b.is_ascii_alphanumeric())
                {
                    let (mut eff_start, eff_end) = (insert_at, seg_end);
                    if seg_len > 1 {
                        // 以注音音節槽位數精準推算尾端 ASCII 鍵序實際產出之漢字數（不依賴英文語境猜測）
                        let last_ch_is_cjk = segment.chars().last().map_or(false, |c| {
                            matches!(
                                c,
                                '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}'
                            )
                        });
                        let raw_lower = raw_trim.to_ascii_lowercase();
                        let syl_cnt = if last_ch_is_cjk {
                            if self.engine.keyboard_mode == "standard" {
                                let (c, p, _, _, inv) =
                                    ruhi::router::gold_universal::parse_standard_fuzzy_slots_with_raw(
                                        &raw_lower,
                                    );
                                if inv == 0 {
                                    c.len() + usize::from(p.is_some())
                                } else {
                                    0
                                }
                            } else {
                                let (c, p, _, _, inv) =
                                    ruhi::router::gold_universal::parse_hsu_fuzzy_slots_with_raw(
                                        &raw_lower,
                                    );
                                if inv == 0 {
                                    c.len() + usize::from(p.is_some())
                                } else {
                                    0
                                }
                            }
                        } else {
                            0
                        };
                        if syl_cnt > 0 && syl_cnt < seg_len {
                            eff_start = seg_end - syl_cnt;
                        } else {
                            let p_chars: Vec<char> = self.pending_compose.chars().collect();
                            let lctx: Option<String> = if insert_at > 0 {
                                let p0 = insert_at.saturating_sub(2);
                                Some(p_chars[p0..insert_at].iter().collect())
                            } else {
                                None
                            };
                            let dec_len = self
                                .engine
                                .decode_homocode_keystream(raw_trim, lctx.as_deref())
                                .text
                                .chars()
                                .count();
                            if dec_len > 0 && dec_len < seg_len {
                                eff_start = seg_end - dec_len;
                            }
                        }
                    }
                    let already_covered = self
                        .pending_homocode_spans
                        .iter()
                        .any(|&(s, e, _)| s <= eff_start && e >= eff_end);
                    if !already_covered {
                        self.pending_homocode_spans
                            .retain(|&(s, e, _)| !(s == eff_start && e == eff_end));
                        self.pending_homocode_spans
                            .push((eff_start, eff_end, raw_trim.to_string()));
                        self.pending_homocode_spans.sort_by_key(|s| s.0);
                    }
                }
                self.last_raw_ascii = Some((insert_at, seg_end, raw_ascii));
            }
            self.pending_cursor = (insert_at + eng_cur).min(self.pending_char_len());
            self.engine.flush_user_cache_lm();
            self.engine.flush_user_variant_prefs();
            self.engine.flush_user_western_prefs();
            self.engine.reset_buffer();
            self.engine.mode = EngineMode::Normal;
            if let Some((fi, fcands)) = saved_fused {
                self.engine.set_last_fused_longkan(Some((insert_at + fi, fcands)));
            }
        } else {
            self.engine.reset_buffer();
            self.engine.mode = EngineMode::Normal;
            if let Some(fused) = saved_fused {
                self.engine.set_last_fused_longkan(Some(fused));
            }
        }
    }

    fn take_all_combined(&mut self, tail_chunk: &str) -> String {
        if !tail_chunk.is_empty() {
            self.splice_into_pending_with_undo(tail_chunk, false);
        }
        let out = std::mem::take(&mut self.pending_compose);
        self.pending_cursor = 0;
        self.pending_segments.clear();
        self.pending_syllables.clear();
        self.pending_sel_anchor = None;
        self.pending_pinned.clear();
        self.pending_manual_cuts.clear();
        self.last_raw_ascii = None;
        self.pending_homocode_spans.clear();
        self.pending_split_awaiting_tail = None;
        self.last_oov_latin_space_span = None;
        self.last_western_autocorrect = None;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.q_press_count = 0;
        self.q_last_char_idx = None;
        self.clear_pending_candidates();
        self.clear_live_hc();
        self.fed_left_ctx_signature.clear();
        self.last_recompute_rescue = None;
        out
    }

    fn flush_user_prefs(&mut self) {
        self.engine.flush_user_cache_lm();
        self.engine.flush_user_variant_prefs();
        self.engine.flush_user_western_prefs();
    }

    fn apply_punctuation_commit_policy(&mut self, text: &str) -> (String, String) {
        let is_multiline = self.pending_compose.contains('\n');
        let is_sentence_terminator = ["。", "？", "！", "；", "……", "…", "?", "!"]
            .iter()
            .any(|t| text.ends_with(t));
        let keep_in_stream = is_multiline
            || match self.punctuation_commit_mode.as_str() {
                "C" => true,
                "B" => !is_sentence_terminator,
                _ => false,
            };
        if keep_in_stream {
            self.flush_user_prefs();
            self.splice_into_pending(text);
            ("keep_punctuation_in_desk".to_string(), String::new())
        } else {
            let full = self.take_all_combined(text);
            self.flush_user_prefs();
            ("commit_punctuation".to_string(), full)
        }
    }

    fn finalize_engine_response(
        &mut self,
        mut resp: EngineResponse,
        is_explicit_enter: bool,
    ) -> RuhiSessionSnapshot {
        if resp.action == "commit_enter"
            || (is_explicit_enter && resp.action == "commit" && !resp.committed_chunk.is_empty())
        {
            self.try_arbitrate_pending_split_before_boundary(&mut resp.committed_chunk);
            self.repair_cross_ascii_circumfix_zai();
            let full = self.take_all_combined(&resp.committed_chunk);
            self.record_committed_if_tail_missing(&full);
            self.flush_user_prefs();
            resp.committed_chunk = full;
        } else if resp.action == "commit_ctrl_enter" {
            self.repair_cross_ascii_circumfix_zai();
            let mut tail = resp.committed_chunk.trim_end_matches('\n').to_string();
            self.try_arbitrate_pending_split_before_boundary(&mut tail);
            let mut full = self.take_all_combined(&tail);
            self.record_committed_if_tail_missing(&full);
            full.push('\n');
            self.flush_user_prefs();
            resp.committed_chunk = full;
        } else if resp.action == "commit_punctuation" && !resp.committed_chunk.is_empty() {
            self.try_arbitrate_pending_split_before_boundary(&mut resp.committed_chunk);
            self.repair_cross_ascii_circumfix_zai();
            let (action, committed) = self.apply_punctuation_commit_policy(&resp.committed_chunk);
            resp.action = action;
            resp.committed_chunk = committed;
        } else if resp.action == "commit_space" {
            if !self.has_buffer() && resp.committed_chunk == "\u{3000}" {
                self.flush_user_prefs();
            } else if !resp.committed_chunk.is_empty() {
                // Keep Shift+English / mixed English / space-delimited chunks inside the Input Desk
                // unless user explicitly presses Enter!
                self.splice_into_pending(&resp.committed_chunk);
                resp.committed_chunk.clear();
                resp.action = "update_preedit".to_string();
            }
        } else if !resp.committed_chunk.is_empty() {
            let split_info = self.engine.take_last_single_upper_split();
            let insert_at = self.pending_cursor.min(self.pending_char_len());
            self.splice_into_pending(&resp.committed_chunk);
            if let Some((full_raw, p_len, t_len)) = split_info {
                self.pending_split_awaiting_tail = Some((insert_at, p_len, t_len, full_raw));
            }
            resp.committed_chunk.clear();
            resp.action = "update_preedit".to_string();
        }
        self.repair_cross_ascii_circumfix_zai();
        self.refresh_live_hc();
        self.snapshot_from_response(&resp)
    }

    /// 拓撲結構 IV：跨 ASCII 專名／平台詞元環綴修復（如「再Google文件中」➔「在Google文件中」）
    /// 僅修復未手動釘選且讀音為 `ㄗㄞˋ` 之 `'再'`，嚴格排除 `再Google一下` 等動量結構。
    fn repair_cross_ascii_circumfix_zai(&mut self) {
        let mut p_chars: Vec<char> = self.pending_compose.chars().collect();
        let p_len = p_chars.len();
        self.sync_pending_syllables_len();
        if p_len == 0 || self.pending_syllables.len() != p_len {
            return;
        }
        let cur = self.pending_cursor.min(p_len);
        let e_chars: Vec<char> = if self.engine.is_latin_mode
            || self.engine.is_english_keyboard_mode()
            || self.engine.inline_longkan_active
        {
            Vec::new()
        } else {
            self.engine.composed_sentence.chars().collect()
        };

        let mut comb_chars: Vec<char> = Vec::with_capacity(p_len + e_chars.len());
        let mut comb_pending_idx: Vec<Option<usize>> = Vec::with_capacity(p_len + e_chars.len());
        for (i, &c) in p_chars[..cur].iter().enumerate() {
            comb_chars.push(c);
            comb_pending_idx.push(Some(i));
        }
        for &c in &e_chars {
            comb_chars.push(c);
            comb_pending_idx.push(None);
        }
        for (i, &c) in p_chars[cur..].iter().enumerate() {
            comb_chars.push(c);
            comb_pending_idx.push(Some(cur + i));
        }

        let is_cjk = |c: char| ('\u{4E00}'..='\u{9FFF}').contains(&c);
        let is_ascii_word_char =
            |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+' | '#');
        let is_loc_post = |c: char| matches!(c, '中' | '裡' | '裏' | '內' | '上' | '下');

        let total = comb_chars.len();
        let mut changed_indices = Vec::new();
        for idx in 0..total {
            if comb_chars[idx] != '再' {
                continue;
            }
            let Some(p_idx) = comb_pending_idx[idx] else {
                continue;
            };
            if self.pending_pinned.contains(&p_idx) {
                continue;
            }
            if self.pending_syllables[p_idx].as_deref() != Some("ㄗㄞˋ") {
                continue;
            }

            let mut j = idx + 1;
            if j < total && comb_chars[j] == ' ' {
                j += 1;
            }
            // 1. 必須緊接一段 ASCII 專名詞元（長度 1..=24，字母開頭）
            if j >= total || !comb_chars[j].is_ascii_alphabetic() {
                continue;
            }
            let tok_start = j;
            while j < total && is_ascii_word_char(comb_chars[j]) && (j - tok_start) < 24 {
                j += 1;
            }
            if j == tok_start {
                continue;
            }
            // 允許單次空格串接第二段 ASCII 名稱（如 `Windows 11`、`Google Docs`）
            if j + 1 < total && comb_chars[j] == ' ' && comb_chars[j + 1].is_ascii_alphanumeric() {
                let tok2_start = j + 1;
                j += 1;
                while j < total && is_ascii_word_char(comb_chars[j]) && (j - tok2_start) < 16 {
                    j += 1;
                }
            }
            // 允許英文專名後接至多一個半形空白
            if j < total && comb_chars[j] == ' ' {
                j += 1;
            }
            // 2. 掃描 0..=4 個一般漢字後檢視是否落入處所／容器後置詞（嚴格排除 `一下/一次/一回/一遍/一趟` 等動量補語）
            let mut matched = false;
            let mut noun_end = j;
            let mut steps = 0usize;
            while noun_end < total && steps <= 4 {
                let ch = comb_chars[noun_end];
                if !is_cjk(ch) {
                    break;
                }
                if ch == '一'
                    && noun_end + 1 < total
                    && matches!(comb_chars[noun_end + 1], '下' | '次' | '回' | '遍' | '趟')
                {
                    break;
                }
                if is_loc_post(ch) {
                    // 保護「再Google上一下」類？要求前面不可為孤立「一」
                    let prev_is_yi = noun_end > j && comb_chars[noun_end - 1] == '一';
                    if !prev_is_yi {
                        matched = true;
                    }
                    break;
                }
                if matches!(ch, '之' | '當')
                    && noun_end + 1 < total
                    && matches!(comb_chars[noun_end + 1], '中' | '內' | '上')
                {
                    matched = true;
                    break;
                }
                noun_end += 1;
                steps += 1;
            }
            if matched {
                p_chars[p_idx] = '在';
                changed_indices.push(p_idx);
            }
        }

        if !changed_indices.is_empty() {
            self.pending_compose = p_chars.iter().collect();
            for p_idx in changed_indices {
                for seg in &mut self.pending_segments {
                    if p_idx >= seg.0 && p_idx < seg.1 {
                        let local = p_idx - seg.0;
                        let mut seg_chars: Vec<char> = seg.2.chars().collect();
                        if local < seg_chars.len() && seg_chars[local] == '再' {
                            seg_chars[local] = '在';
                            seg.2 = seg_chars.into_iter().collect();
                        }
                    }
                }
            }
        }
    }

    fn re_evaluate_joint_pending_and_engine(&mut self) {
        let _ = self.re_evaluate_joint_pending_and_engine_inner(false);
        self.repair_cross_ascii_circumfix_zai();
    }

    /// 跨「engine 正在組字區」與「pending_compose 前後上下文」執行連續音節區間聯合 Viterbi 求解；
    /// 缺漏注音之外貼漢字自動回補，同時保留未跨越斷點之 `pending_pinned` 與 `engine.user_pinned`
    fn re_evaluate_joint_pending_and_engine_inner(
        &mut self,
        force_even_if_non_bpm: bool,
    ) -> bool {
        let mut p_chars: Vec<char> = self.pending_compose.chars().collect();
        let p_len = p_chars.len();
        self.sync_pending_syllables_len();
        if p_len == 0 || self.pending_syllables.len() != p_len {
            return false;
        }
        let cur = self.pending_cursor.min(p_len);

        let is_non_bpm_mode = matches!(
            self.engine.keyboard_mode.as_str(),
            "japanese"
                | "jp"
                | "romaji"
                | "korean"
                | "ko"
                | "hangul"
                | "romaja"
                | "cangjie"
                | "cj"
                | "array30"
                | "ar30"
                | "four_corner"
                | "4corner"
                | "fc"
                | "longkan"
                | "lk"
        ) || self.engine.inline_longkan_active
            || self.engine.is_latin_mode
            || self.engine.is_english_keyboard_mode()
            || matches!(
                self.engine.mode,
                EngineMode::QuickNum
                    | EngineMode::TemplateSelect
                    | EngineMode::LexiconSwitch
                    | EngineMode::SymbolTree
            );
        if is_non_bpm_mode && !force_even_if_non_bpm {
            return false;
        }

        let eng_syls = self.engine.fsm.syllables.clone();
        let eng_len = eng_syls.len();
        if eng_len != self.engine.sentence_chars.len() {
            return false;
        }

        let _ = self.engine.lexicon.backfill_missing_hanzi_syllables(
            &p_chars,
            &mut self.pending_syllables,
            cur.saturating_sub(36),
            (cur + 36).min(p_len),
        );

        let mut block_start = cur;
        while block_start > 0 {
            if let Some(ref bpm) = self.pending_syllables[block_start - 1] {
                if HsuSyllable::from_bopomofo_display(bpm).is_some() {
                    block_start -= 1;
                    continue;
                }
            }
            break;
        }
        let mut block_end = cur;
        while block_end < p_len {
            if let Some(ref bpm) = self.pending_syllables[block_end] {
                if HsuSyllable::from_bopomofo_display(bpm).is_some() {
                    block_end += 1;
                    continue;
                }
            }
            break;
        }

        const JOINT_REEVAL_MAX_LEFT: usize = 28;
        const JOINT_REEVAL_MAX_RIGHT: usize = 20;
        let (win_start, win_end) = RuhiEngine::compute_joint_reeval_window(
            block_start,
            cur,
            eng_len,
            block_end,
            &self.pending_segments,
            JOINT_REEVAL_MAX_LEFT,
            JOINT_REEVAL_MAX_RIGHT,
        );

        let left_len = cur - win_start;
        let right_len = win_end - cur;
        if left_len == 0 && right_len == 0 && win_start == 0 && eng_len == 0 {
            return false;
        }
        let total_len = left_len + eng_len + right_len;
        if total_len == 0 || (total_len < 2 && eng_len == 0) {
            return false;
        }

        let mut joint_syls = Vec::with_capacity(total_len);
        for i in win_start..cur {
            if let Some(ref bpm) = self.pending_syllables[i] {
                if let Some(hs) = HsuSyllable::from_bopomofo_display(bpm) {
                    joint_syls.push(hs);
                } else {
                    return false;
                }
            } else {
                return false;
            }
        }
        for hs in &eng_syls {
            joint_syls.push(hs.clone());
        }
        for i in cur..win_end {
            if let Some(ref bpm) = self.pending_syllables[i] {
                if let Some(hs) = HsuSyllable::from_bopomofo_display(bpm) {
                    joint_syls.push(hs);
                } else {
                    return false;
                }
            } else {
                return false;
            }
        }

        let mut joint_cuts = HashSet::new();
        for &c in &self.pending_manual_cuts {
            if c > win_start && c <= cur {
                if !(c == cur && eng_len > 0) {
                    joint_cuts.insert(c - win_start);
                }
            } else if c > cur && c < win_end {
                joint_cuts.insert(c - win_start + eng_len);
            }
        }
        for &c in &self.engine.manual_cuts {
            if c > 0 && c < eng_len {
                joint_cuts.insert(left_len + c);
            }
        }

        let mut joint_pinned: std::collections::HashMap<usize, char> =
            std::collections::HashMap::new();
        for i in win_start..cur {
            if self.pending_pinned.contains(&i) {
                joint_pinned.insert(i - win_start, p_chars[i]);
            }
        }
        for (&idx, pinned_w) in &self.engine.user_pinned {
            if idx < eng_len {
                if let Some(ch) = pinned_w.chars().next() {
                    joint_pinned.insert(left_len + idx, ch);
                }
            }
        }
        for i in cur..win_end {
            if self.pending_pinned.contains(&i) {
                joint_pinned.insert(left_len + eng_len + (i - cur), p_chars[i]);
            }
        }

        let left_pending_slice: String = if win_start > 0 {
            p_chars[..win_start].iter().collect()
        } else {
            String::new()
        };
        let prefix_str: String = if win_start == 0 && !self.fed_left_ctx_signature.is_empty() {
            String::new()
        } else {
            self.engine
                .compute_joint_reeval_prefix(&left_pending_slice)
                .unwrap_or_default()
        };
        let prefix_opt = if prefix_str.is_empty() {
            None
        } else {
            Some(prefix_str.as_str())
        };

        let engine_id = &self.engine as *const RuhiEngine as usize;
        let RuhiEngine {
            ref router,
            ref mut transitions,
            ref lexicon,
            ..
        } = self.engine;
        let dag_builder = LatticeDAG::new(lexicon);
        let mut dag = dag_builder.build_dag_with_cuts(&joint_syls, true, &joint_cuts);
        if !joint_pinned.is_empty() {
            for node_list in dag.values_mut() {
                let matching_count = node_list
                    .iter()
                    .filter(|n| {
                        let n_chars: Vec<char> = n.word.chars().collect();
                        (n.start_idx..n.end_idx).all(|pos| {
                            joint_pinned
                                .get(&pos)
                                .map_or(true, |&p_ch| n_chars.get(pos - n.start_idx) == Some(&p_ch))
                        })
                    })
                    .count();
                if matching_count > 0 {
                    node_list.retain(|n| {
                        let n_chars: Vec<char> = n.word.chars().collect();
                        (n.start_idx..n.end_idx).all(|pos| {
                            joint_pinned
                                .get(&pos)
                                .map_or(true, |&p_ch| n_chars.get(pos - n.start_idx) == Some(&p_ch))
                        })
                    });
                }
            }
        }
        let clean_left = if !left_pending_slice.is_empty() {
            prefix_opt.map(|p| p.rsplit_once('\t').map(|(_, w)| w).unwrap_or(p))
        } else {
            None
        };
        let _neural_ctx_guard =
            ruhi::router::neural_reranker::ScopedContextPrefix::for_engine_with_pending(
                engine_id,
                clean_left,
            );
        let (nodes, _) =
            router.solve_best_path_with_prefix(total_len, &dag, Some(transitions), prefix_opt);
        if nodes.is_empty() {
            return false;
        }

        let solved_text: String = nodes.iter().map(|n| n.word.as_str()).collect();
        let mut solved_chars: Vec<char> = solved_text.chars().collect();
        if solved_chars.len() != total_len {
            return false;
        }
        for (&pos, &p_ch) in &joint_pinned {
            if pos < solved_chars.len() {
                solved_chars[pos] = p_ch;
            }
        }

        for i in win_start..cur {
            p_chars[i] = solved_chars[i - win_start];
        }
        for i in cur..win_end {
            p_chars[i] = solved_chars[left_len + eng_len + (i - cur)];
        }
        self.pending_compose = p_chars.iter().collect();

        self.pending_segments
            .retain(|s| s.1 <= win_start || s.0 >= win_end);
        for n in &nodes {
            if eng_len == 0 {
                let w: String = solved_chars[n.start_idx..n.end_idx].iter().collect();
                self.pending_segments.push((
                    win_start + n.start_idx,
                    win_start + n.end_idx,
                    w,
                    n.bopomofo.clone(),
                ));
            } else {
                let left_e = n.end_idx.min(left_len);
                if n.start_idx < left_e {
                    let w: String = solved_chars[n.start_idx..left_e].iter().collect();
                    let bpm: String = joint_syls[n.start_idx..left_e]
                        .iter()
                        .map(|hs| hs.bopomofo_display())
                        .collect::<Vec<_>>()
                        .join(" ");
                    self.pending_segments
                        .push((win_start + n.start_idx, win_start + left_e, w, bpm));
                }
                let right_s = n.start_idx.max(left_len + eng_len);
                if right_s < n.end_idx {
                    let w: String = solved_chars[right_s..n.end_idx].iter().collect();
                    let bpm: String = joint_syls[right_s..n.end_idx]
                        .iter()
                        .map(|hs| hs.bopomofo_display())
                        .collect::<Vec<_>>()
                        .join(" ");
                    self.pending_segments.push((
                        win_start + right_s - eng_len,
                        win_start + n.end_idx - eng_len,
                        w,
                        bpm,
                    ));
                }
            }
        }
        self.pending_segments.sort_by_key(|s| s.0);

        if eng_len > 0 {
            self.engine.sentence_chars = solved_chars[left_len..(left_len + eng_len)]
                .iter()
                .map(|c| c.to_string())
                .collect();
            self.engine.composed_sentence = self.engine.sentence_chars.join("");
            self.engine.viterbi_raw_sentence = self.engine.composed_sentence.clone();
            let mut eng_nodes = Vec::new();
            for n in &nodes {
                let s = n.start_idx.max(left_len);
                let e = n.end_idx.min(left_len + eng_len);
                if s < e {
                    let sub_w: String = solved_chars[s..e].iter().collect();
                    let sub_bpm: String = joint_syls[s..e]
                        .iter()
                        .map(|hs| hs.bopomofo_display())
                        .collect::<Vec<_>>()
                        .join(" ");
                    eng_nodes.push(ruhi::router::LatticeNode {
                        start_idx: s - left_len,
                        end_idx: e - left_len,
                        word: sub_w,
                        bopomofo: sub_bpm,
                        weight: n.weight,
                    });
                }
            }
            self.engine.segments = eng_nodes;
            self.engine.update_active_candidates();
        }
        true
    }

    fn toggle_manual_cut_at_cursor(&mut self, cur: usize) -> bool {
        self.sync_pending_syllables_len();
        let total = self.pending_char_len();
        if cur == 0 || cur >= total || self.pending_syllables.len() != total {
            return false;
        }
        let chars: Vec<char> = self.pending_compose.chars().collect();
        if LexiconManager::is_cjk_hanzi(chars[cur - 1]) && LexiconManager::is_cjk_hanzi(chars[cur]) {
            let mut run_start = cur - 1;
            while run_start > 0 && LexiconManager::is_cjk_hanzi(chars[run_start - 1]) {
                run_start -= 1;
            }
            let mut run_end = cur + 1;
            while run_end < total && LexiconManager::is_cjk_hanzi(chars[run_end]) {
                run_end += 1;
            }
            let _ = self.engine.lexicon.backfill_missing_hanzi_syllables(
                &chars,
                &mut self.pending_syllables,
                run_start.max(cur.saturating_sub(36)),
                run_end.min((cur + 36).min(total)),
            );
        }
        let has_valid_left = self.pending_syllables[cur - 1]
            .as_deref()
            .and_then(HsuSyllable::from_bopomofo_display)
            .is_some();
        let has_valid_right = self.pending_syllables[cur]
            .as_deref()
            .and_then(HsuSyllable::from_bopomofo_display)
            .is_some();
        if !has_valid_left || !has_valid_right {
            return false;
        }

        let mut block_start = cur;
        while block_start > 0
            && self.pending_syllables[block_start - 1]
                .as_deref()
                .and_then(HsuSyllable::from_bopomofo_display)
                .is_some()
        {
            block_start -= 1;
        }
        let mut block_end = cur;
        while block_end < total
            && self.pending_syllables[block_end]
                .as_deref()
                .and_then(HsuSyllable::from_bopomofo_display)
                .is_some()
        {
            block_end += 1;
        }
        if block_end - block_start < 2 {
            return false;
        }

        self.push_undo();
        self.last_recompute_rescue = None;

        if self.pending_manual_cuts.contains(&cur) {
            self.pending_manual_cuts.remove(&cur);
        } else {
            self.pending_manual_cuts.insert(cur);
        }

        // 若使用者對先前鎖定過之詞段中間下手動斷詞點，釋放橫跨 cur 之鎖定以允許重新選詞
        let straddling_ranges: Vec<(usize, usize)> = self
            .pending_segments
            .iter()
            .filter(|s| s.0 < cur && cur < s.1)
            .map(|s| (s.0, s.1))
            .collect();
        for (s, e) in straddling_ranges {
            for pos in s..e {
                self.pending_pinned.remove(&pos);
            }
        }
        self.pending_pinned.remove(&(cur - 1));
        self.pending_pinned.remove(&cur);

        self.pending_cursor = cur.min(self.pending_char_len());
        self.pending_sel_anchor = None;
        self.clear_pending_candidates();
        self.re_evaluate_joint_pending_and_engine_inner(true)
    }

    fn handle_tab_key(&mut self, key_str: &str) -> RuhiSessionSnapshot {
        let is_shift = matches!(key_str, "Shift+Tab" | "Shift+tab" | "shift+tab");

        // 1. Special menu or inline user_abbrev / user_dict cycle
        let is_menu_or_abbrev = matches!(
            self.engine.mode,
            EngineMode::QuickNum | EngineMode::TemplateSelect | EngineMode::LexiconSwitch
        ) || (self.engine.inline_longkan_active
            && matches!(
                self.engine.inline_target_mode.as_str(),
                "user_abbrev" | "abbrev" | "user_dict"
            ));
        if is_menu_or_abbrev {
            let resp = self.engine.process_key_str(if is_shift { "Shift+Tab" } else { "Tab" });
            return self.finalize_engine_response(resp, false);
        }

        let is_longkan_mode = matches!(self.engine.keyboard_mode.as_str(), "longkan" | "lk");
        if !self.has_buffer() && !is_longkan_mode {
            let resp = self.engine.build_response("none", "");
            return self.snapshot_from_response(&resp);
        }

        let is_english_mode = self.engine.is_english_keyboard_mode();
        let is_latin_mode = self.engine.is_latin_mode;

        // Guard A: English/Latin indent Tab on leading whitespace lines
        if (is_english_mode || is_latin_mode) && !is_shift {
            self.consolidate_engine_to_pending();
            let cur = self.pending_cursor.min(self.pending_char_len());
            let before_cur: String = self.pending_compose.chars().take(cur).collect();
            let cur_line = before_cur.rsplit('\n').next().unwrap_or(&before_cur);
            if cur_line.chars().all(|c| matches!(c, ' ' | '\t' | '\u{3000}')) {
                self.splice_into_pending("\t");
                let resp = self.engine.build_response("update_preedit", "");
                return self.snapshot_from_response(&resp);
            }
        }

        let has_active_raw_sub_buf = self.engine.longkan.has_buffer()
            || (self.engine.inline_longkan_active
                && (self.engine.has_inline_sub_buffer()
                    || (self.engine.inline_target_mode == "user_abbrev"
                        && !self.engine.current_candidates.is_empty())));

        // Guard B: Shape mode prefix Tab candidate popup (Cangjie / Array30 / FourCorner)
        if !is_shift && !has_active_raw_sub_buf && self.pending_selection_range().is_none() {
            let is_shape_buf = (self.engine.keyboard_mode == "cangjie"
                && self.engine.cangjie.has_buffer()
                && !self.engine.cangjie.is_english_forced)
                || (matches!(self.engine.keyboard_mode.as_str(), "array30" | "ar30")
                    && self.engine.array30.has_buffer()
                    && !self.engine.array30.is_english_forced)
                || (matches!(self.engine.keyboard_mode.as_str(), "four_corner" | "4corner" | "fc")
                    && self.engine.four_corner.has_buffer());
            if is_shape_buf {
                let shape_cands = self.engine.collect_shape_prefix_tab_candidates(12);
                if !shape_cands.is_empty() {
                    let pending_len = self.pending_char_len();
                    let cur = self.pending_cursor.min(pending_len);
                    self.engine.set_shift_down_longkan_popup(false);
                    self.engine.set_shift_down_mode_picker(false);
                    self.pending_sel_anchor = None;
                    self.pending_cand_active = true;
                    self.pending_cand_target_idx = cur;
                    self.pending_cand_range = (cur, cur);
                    self.pending_cand_list = shape_cands;
                    self.pending_cand_idx = 0;
                    self.pending_cand_is_shift_down_lk = false;
                    self.pending_cand_is_tab_range = true;
                    self.pending_cursor = cur;
                    let resp = self.engine.build_response("show_candidate_popup", "");
                    return self.snapshot_from_response(&resp);
                }
            }
        }

        // Shift-marked Longkan Component Fusion / Postal / Symbol Tab + multiplier shorthand ("口3" + Tab)
        let has_mult_shorthand_before_cursor = if !is_shift
            && !has_active_raw_sub_buf
            && !is_english_mode
            && !is_latin_mode
            && self.pending_selection_range().is_none()
        {
            self.consolidate_engine_to_pending();
            self.sync_pending_syllables_len();
            let cur = self.pending_cursor.min(self.pending_char_len());
            let pending_chars: Vec<char> = self.pending_compose.chars().collect();
            if cur >= 2
                && cur <= pending_chars.len()
                && matches!(pending_chars[cur - 1], '2' | '3' | '4' | '二' | '三' | '四')
            {
                self.engine.has_verified_longkan_component_fusion_for_slice(
                    &pending_chars,
                    &self.pending_syllables,
                    cur - 2,
                    cur,
                )
            } else {
                false
            }
        } else {
            false
        };

        if !is_shift
            && !has_active_raw_sub_buf
            && (self.pending_selection_range().is_some() || has_mult_shorthand_before_cursor)
        {
            self.push_undo();
            self.consolidate_engine_to_pending();
            self.sync_pending_syllables_len();
            let manual_sel_range = self.pending_selection_range();
            let has_manual_sel = manual_sel_range.is_some();
            let eff_sel_range = manual_sel_range.or_else(|| {
                let cur = self.pending_cursor.min(self.pending_char_len());
                (has_mult_shorthand_before_cursor && cur >= 2).then_some((cur - 2, cur))
            });
            if let Some((mut start, end)) = eff_sel_range {
                let pending_chars: Vec<char> = self.pending_compose.chars().collect();
                if end.saturating_sub(start) == 1
                    && start >= 1
                    && self.engine.has_verified_longkan_component_fusion_for_slice(
                        &pending_chars,
                        &self.pending_syllables,
                        start - 1,
                        end,
                    )
                {
                    start -= 1;
                }
                let verified_lk = (2..=4).contains(&end.saturating_sub(start))
                    && self.engine.has_verified_longkan_component_fusion_for_slice(
                        &pending_chars,
                        &self.pending_syllables,
                        start,
                        end,
                    );
                let postal_opt = if !verified_lk && has_manual_sel {
                    self.engine
                        .resolve_postal_code_for_marked_slice(&pending_chars, start, end)
                } else {
                    None
                };
                if !verified_lk {
                    if let Some(postal_str) = postal_opt {
                        let rep_len = postal_str.chars().count();
                        self.replace_pending_range(start, start, &postal_str, None, false);
                        self.pending_sel_anchor = None;
                        self.pending_cursor = (end + rep_len).min(self.pending_char_len());
                        let resp = self.engine.build_response("postal_code_expand", "");
                        return self.snapshot_from_response(&resp);
                    }
                    if has_manual_sel && start < end {
                        let marked_str: String = pending_chars
                            .get(start..end)
                            .map(|s| s.iter().collect())
                            .unwrap_or_default();
                        match self.engine.lookup_symbol_tab_target(&marked_str) {
                            Some(ruhi::symbol_tree::SymbolTabTarget::OpenTree { major_idx, sub_idx }) => {
                                self.replace_pending_range(start, end, "", None, false);
                                self.pending_sel_anchor = None;
                                self.pending_cursor = start.min(self.pending_char_len());
                                self.clear_pending_candidates();
                                self.engine.open_symbol_tree_at(major_idx, sub_idx, false);
                                let resp = self.engine.build_response("update_preedit", "");
                                return self.snapshot_from_response(&resp);
                            }
                            Some(ruhi::symbol_tree::SymbolTabTarget::Candidates(sym_cands))
                                if !sym_cands.is_empty() =>
                            {
                                self.engine.set_shift_down_longkan_popup(false);
                                self.engine.set_shift_down_mode_picker(false);
                                self.pending_sel_anchor = None;
                                self.pending_cand_active = true;
                                self.pending_cand_target_idx = start;
                                self.pending_cand_range = (start, end);
                                self.pending_cand_list = sym_cands;
                                self.pending_cand_idx = 0;
                                self.pending_cand_is_shift_down_lk = false;
                                self.pending_cand_is_tab_range = true;
                                self.pending_cursor = start;
                                let resp = self.engine.build_response("show_candidate_popup", "");
                                return self.snapshot_from_response(&resp);
                            }
                            _ => {}
                        }
                    }
                }
                if (2..=4).contains(&end.saturating_sub(start)) {
                    let hsu_syls = self.engine.slice_hsu_syllables(
                        &pending_chars,
                        &self.pending_syllables,
                        start,
                        end,
                    );
                    let fused_cands = if (2..=4).contains(&hsu_syls.len()) {
                        self.engine.fuse_syllables_with_longkan(&hsu_syls)
                    } else {
                        Vec::new()
                    };
                    if let Some(first_cand) = fused_cands.first().cloned() {
                        let first_bpm = self.engine.lexicon.best_bopomofo_for_word(&first_cand);
                        let rep_len = first_cand.chars().count();
                        self.replace_pending_range(start, end, &first_cand, first_bpm, false);
                        self.engine.set_last_fused_longkan(Some((start, fused_cands)));
                        self.pending_sel_anchor = None;
                        self.pending_cursor = (start + rep_len).min(self.pending_char_len());
                        let resp = self.engine.build_response("longkan_component_fusion", "");
                        return self.snapshot_from_response(&resp);
                    }
                }
            }
        }

        // Active raw sub-buffer / Longkan mode Tab
        if !is_shift && (has_active_raw_sub_buf || (is_longkan_mode && !self.has_buffer())) {
            let before = if self.engine.inline_target_mode == "user_abbrev" {
                self.engine.inline_abbrev_buffer.clone()
            } else {
                self.engine.longkan.buffer.clone()
            };
            let resp = self.engine.process_key('\t');
            let action = resp.action.clone();
            let committed_chunk = resp.committed_chunk.clone();
            self.consolidate_engine_to_pending();
            if action.starts_with("commit") && !committed_chunk.is_empty() {
                let cur_before = self.pending_cursor.min(self.pending_char_len());
                self.splice_into_pending(&committed_chunk);
                let c_len = committed_chunk.chars().count();
                if c_len > 1 && committed_chunk != " " {
                    self.pending_segments.push((
                        cur_before,
                        cur_before + c_len,
                        committed_chunk,
                        before.clone(),
                    ));
                    self.pending_segments.sort_by_key(|s| s.0);
                }
                if !before.is_empty() && c_len > 0 {
                    self.last_raw_ascii = Some((cur_before, cur_before + c_len, before));
                }
            }
            let out_resp = self.engine.build_response(&action, "");
            return self.snapshot_from_response(&out_resp);
        }

        let should_trigger_associative = if is_english_mode || is_latin_mode {
            !is_shift
        } else if self.engine.tab_key_mode == "boundary_cut" {
            is_shift
        } else {
            !is_shift
        };

        if should_trigger_associative {
            self.consolidate_engine_to_pending();
            let chars: Vec<char> = self.pending_compose.chars().collect();
            let cur = self.pending_cursor.min(chars.len());
            self.pending_sel_anchor = None;

            if let Some((replace_range, geo_cands)) =
                CjkGeoHierarchy::global().resolve_address_associative_action(&chars, cur)
            {
                if !geo_cands.is_empty() {
                    self.engine.set_shift_down_longkan_popup(false);
                    self.engine.set_shift_down_mode_picker(false);
                    self.pending_cand_active = true;
                    self.pending_cand_target_idx = replace_range.0;
                    self.pending_cand_range = replace_range;
                    self.pending_cand_list = geo_cands;
                    self.pending_cand_idx = 0;
                    self.pending_cand_is_shift_down_lk = false;
                    self.pending_cand_is_tab_range = false;
                    self.pending_cursor = cur;
                    let resp = self.engine.build_response("show_candidate_popup", "");
                    return self.snapshot_from_response(&resp);
                }
            }

            let caret_after_space = cur > 0
                && cur <= chars.len()
                && matches!(chars[cur - 1], ' ' | '\t' | '\u{3000}');
            let caret_after_open_paren =
                cur > 0 && cur <= chars.len() && chars[cur - 1] == '(';
            if caret_after_space || caret_after_open_paren {
                let prefix: String = chars[..cur].iter().collect();
                let eu_assoc = self.engine.western.lookup_associative_continuations(&prefix, 18);
                if !eu_assoc.is_empty() {
                    self.engine.set_shift_down_longkan_popup(false);
                    self.engine.set_shift_down_mode_picker(false);
                    self.pending_cand_active = true;
                    self.pending_cand_target_idx = cur;
                    self.pending_cand_range = (cur, cur);
                    self.pending_cand_list = eu_assoc;
                    self.pending_cand_idx = 0;
                    self.pending_cand_is_shift_down_lk = false;
                    self.pending_cand_is_tab_range = false;
                    self.pending_cursor = cur;
                    let resp = self.engine.build_response("show_candidate_popup", "");
                    return self.snapshot_from_response(&resp);
                }
            }

            let prev_is_latin = cur > 0
                && chars.get(cur - 1).map_or(false, |&c| {
                    matches!(
                        c,
                        'A'..='Z'
                            | 'a'..='z'
                            | '\u{00C0}'..='\u{024F}'
                            | '\u{1E00}'..='\u{1EFF}'
                    ) || RuhiEngine::is_western_non_ascii_letter_or_mark(c)
                });
            if !(is_english_mode || is_latin_mode || prev_is_latin || caret_after_space) {
                let assoc_cands = self.engine.lexicon.lookup_associative_continuations(
                    &chars,
                    cur,
                    &self.engine.transitions,
                );
                if !assoc_cands.is_empty() {
                    self.engine.set_shift_down_longkan_popup(false);
                    self.engine.set_shift_down_mode_picker(false);
                    self.pending_cand_active = true;
                    self.pending_cand_target_idx = cur;
                    self.pending_cand_range = (cur, cur);
                    self.pending_cand_list = assoc_cands;
                    self.pending_cand_idx = 0;
                    self.pending_cand_is_shift_down_lk = false;
                    self.pending_cand_is_tab_range = false;
                    self.pending_cursor = cur;
                    let resp = self.engine.build_response("show_candidate_popup", "");
                    return self.snapshot_from_response(&resp);
                }
            }

            let (target_idx, target_range, up_cands) =
                self.detect_up_arrow_target_and_cands_in_pending();
            if !up_cands.is_empty() {
                self.engine.set_shift_down_longkan_popup(false);
                self.engine.set_shift_down_mode_picker(false);
                self.pending_cand_active = true;
                self.pending_cand_target_idx = target_idx;
                self.pending_cand_range = target_range;
                self.pending_cand_list = up_cands;
                self.pending_cand_idx = 0;
                self.pending_cand_is_shift_down_lk = false;
                self.pending_cand_is_tab_range = false;
                self.pending_cursor = target_idx;
                let resp = self.engine.build_response("show_candidate_popup", "");
                return self.snapshot_from_response(&resp);
            }
            let resp = self.engine.build_response("none", "");
            return self.snapshot_from_response(&resp);
        }

        // Manual Word Boundary Cut (Shift+Tab by default, or Tab when tab_key_mode == "boundary_cut")
        self.consolidate_engine_to_pending();
        let cur = self.pending_cursor.min(self.pending_char_len());
        if self.toggle_manual_cut_at_cursor(cur) {
            let resp = self.engine.build_response("toggle_manual_cut", "");
            self.snapshot_from_response(&resp)
        } else {
            let resp = self.engine.build_response("none", "");
            self.snapshot_from_response(&resp)
        }
    }

    fn effective_quick_key_mode_str(&self) -> String {
        match self.engine.effective_candidate_quick_key() {
            "1234" | "1234_10" => "1234".to_string(),
            _ => "asdf".to_string(),
        }
    }

    fn is_popup_candidate_modal_active(&self) -> bool {
        (self.pending_cand_active && !self.pending_cand_list.is_empty())
            || (self.engine.mode == EngineMode::CandidatePopup
                && !self.engine.inline_longkan_active
                && !self.engine.is_shift_down_longkan_popup()
                && !self.engine.current_candidates.is_empty())
    }

    fn try_q_quick_cycle(&mut self) -> Option<RuhiSessionSnapshot> {
        let kb = self.engine.keyboard_mode.as_str();
        if !matches!(kb, "hsu" | "auto") || self.engine.is_auto_active_standard() {
            return None;
        }
        if self.engine.is_english_keyboard_mode()
            || self.engine.is_latin_mode
            || self.engine.inline_longkan_active
            || matches!(
                self.engine.mode,
                EngineMode::QuickNum
                    | EngineMode::TemplateSelect
                    | EngineMode::LexiconSwitch
                    | EngineMode::SymbolTree
            )
        {
            return None;
        }
        let is_hsu_jqx = self.engine.fsm.has_pending()
            && !self.engine.fsm.is_standard_layout
            && matches!(self.engine.fsm.cur_initial.as_str(), "ㄓ" | "ㄔ" | "ㄕ")
            && self.engine.fsm.cur_medial.is_empty()
            && self.engine.fsm.cur_final.is_empty();
        if is_hsu_jqx {
            return None;
        }
        if !self.has_buffer() {
            return None;
        }
        // Only handle here when text is in pending_compose (either already consolidated or no engine buf);
        // when fresh in engine, let engine.process_key('q') run its exact cycle/jqx/pending_bpmf logic,
        // or consolidate cleanly when pending_compose is non-empty!
        if self.engine_has_active_buffer() && self.pending_compose.is_empty() {
            return None;
        }
        self.consolidate_engine_to_pending();
        let chars: Vec<char> = self.pending_compose.chars().collect();
        if chars.is_empty() {
            return None;
        }
        let cur = self.pending_cursor.min(chars.len());
        let target_idx = Self::resolve_target_idx(&chars, cur);

        if self.q_last_char_idx == Some(target_idx) {
            self.q_press_count += 1;
        } else {
            self.q_press_count = 1;
            self.q_last_char_idx = Some(target_idx);
        }

        if self.q_press_count >= self.q_cycle_max {
            self.q_press_count = 0;
            self.q_last_char_idx = None;
            if self.open_pending_candidates_down() {
                let resp = self.engine.build_response("show_candidate_popup", "");
                return Some(self.snapshot_from_response(&resp));
            }
            return None;
        }

        let matched_seg = self
            .pending_segments
            .iter()
            .find(|s| target_idx >= s.0 && target_idx < s.1 && (s.1 - s.0) >= 2 && s.1 <= chars.len())
            .cloned();
        if let Some((seg_start, seg_end, word, bpm)) = matched_seg {
            let mut w_cands = self.engine.lexicon.lookup_word_homophones_with_bpm(&word, Some(&bpm));
            if w_cands.len() >= 2 {
                let cur_seg: String = chars[seg_start..seg_end].iter().collect();
                let cur_rank = w_cands.iter().position(|c| c == &cur_seg);
                let next_idx = match cur_rank {
                    Some(r) => (r + 1) % w_cands.len(),
                    None => 1 % w_cands.len(),
                };
                let next_word = w_cands.swap_remove(next_idx);
                let prev_ctx: String = chars[..seg_start].iter().collect();
                let next_ctx: String = chars[seg_end..].iter().collect();
                let prev_cur = self.pending_cursor;
                self.replace_pending_range(seg_start, seg_end, &next_word, Some(bpm.clone()), true);
                for idx in seg_start..seg_end {
                    self.pending_pinned.insert(idx);
                }
                self.pending_segments
                    .retain(|s| s.1 <= seg_start || s.0 >= seg_end);
                self.pending_segments
                    .push((seg_start, seg_end, next_word.clone(), bpm.clone()));
                self.pending_segments.sort_by_key(|s| s.0);
                self.engine.record_revision(&bpm, &cur_seg, &next_word, &prev_ctx, &next_ctx);
                self.re_evaluate_joint_pending_and_engine();
                self.pending_cursor = prev_cur.min(self.pending_char_len());
                let resp = self.engine.build_response("cycle_candidate", "");
                return Some(self.snapshot_from_response(&resp));
            }
        }

        let target_char = chars[target_idx];
        let char_syl = self.pending_syllables.get(target_idx).cloned().flatten();
        let mut ch_cands = self
            .engine
            .lexicon
            .lookup_char_candidates_with_bpm(target_char, char_syl.as_deref());
        if ch_cands.is_empty() && Self::is_western_char(target_char) {
            ch_cands = self
                .engine
                .western
                .lookup_down_arrow_candidates(&target_char.to_string(), Some(target_char));
        }
        if ch_cands.len() >= 2 {
            let cur_str = target_char.to_string();
            let cur_rank = ch_cands.iter().position(|c| c == &cur_str);
            let next_idx = match cur_rank {
                Some(r) => (r + 1) % ch_cands.len(),
                None => 1 % ch_cands.len(),
            };
            let next_ch_str = ch_cands[next_idx].clone();
            let prev_ctx: String = chars[..target_idx].iter().collect();
            let next_ctx: String = chars[(target_idx + 1).min(chars.len())..].iter().collect();
            let prev_cur = self.pending_cursor;
            self.replace_pending_range(target_idx, target_idx + 1, &next_ch_str, char_syl.clone(), true);
            self.pending_pinned.insert(target_idx);
            self.engine.record_revision(
                char_syl.as_deref().unwrap_or(""),
                &cur_str,
                &next_ch_str,
                &prev_ctx,
                &next_ctx,
            );
            self.re_evaluate_joint_pending_and_engine();
            self.pending_cursor = prev_cur.min(self.pending_char_len());
            let resp = self.engine.build_response("cycle_candidate", "");
            return Some(self.snapshot_from_response(&resp));
        }
        None
    }

    fn calculate_safe_weight(word: &str) -> u32 {
        crate::generated::session_desk_policy::calculate_safe_word_weight(
            word.chars().count() as i64,
        ) as u32
    }

    fn taipei_time_components() -> (i32, u32, u32, u32, u32, u32) {
        let epoch_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        let taipei_secs = epoch_secs + 8 * 3600;
        let days = taipei_secs.div_euclid(86400);
        let secs_of_day = taipei_secs.rem_euclid(86400) as u32;
        let hour = secs_of_day / 3600;
        let minute = (secs_of_day % 3600) / 60;
        let second = secs_of_day % 60;

        let d_gold = crate::generated::session_desk_policy::taipei_civil_from_days(days);
        (
            d_gold.year as i32,
            d_gold.month as u32,
            d_gold.day as u32,
            hour,
            minute,
            second,
        )
    }

    fn taipei_today_str() -> String {
        let (y, m, d, _, _, _) = Self::taipei_time_components();
        format!("{:04}-{:02}-{:02}", y, m, d)
    }

    fn taipei_now_str() -> String {
        let (y, m, d, h, min, s) = Self::taipei_time_components();
        format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}+08:00", y, m, d, h, min, s)
    }

    fn is_word_in_user_dict(user_dir: &Path, word: &str) -> bool {
        let user_dict_path = user_dir.join("user_dict.tsv");
        let Ok(file) = File::open(&user_dict_path) else {
            return false;
        };
        for line in BufReader::new(file).lines().map_while(Result::ok) {
            let trimmed = line.trim_start_matches('\u{feff}').trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if let Some(col0) = trimmed.split('\t').next() {
                if col0.trim_start_matches('\u{feff}').trim() == word {
                    return true;
                }
            }
        }
        false
    }

    fn resolve_selection_bopomofo(&self, start: usize, end: usize, chars: &[char], word: &str) -> String {
        if end <= self.pending_syllables.len() {
            let sub: Vec<&str> = self.pending_syllables[start..end]
                .iter()
                .filter_map(|s| s.as_deref())
                .collect();
            if sub.len() == (end - start) {
                return sub.join(" ");
            }
        }
        if let Some(bpm) = self.engine.lexicon.best_bopomofo_for_word(word) {
            return bpm;
        }
        let mut out = Vec::new();
        for &c in &chars[start..end] {
            let cands = self.engine.lexicon.lookup_char_candidates(c);
            if let Some(first_c) = cands.first() {
                out.push(self.engine.lexicon.best_bopomofo_for_word(first_c).unwrap_or_default());
            } else {
                out.push(String::new());
            }
        }
        out.join(" ")
    }

    fn resolve_selection_prev_word(&self, start: usize, chars: &[char]) -> Option<String> {
        if let Some(seg) = self.pending_segments.iter().find(|seg| seg.1 == start) {
            return Some(seg.2.clone());
        }
        if start > 0 {
            let prev_c = chars[start - 1];
            if !prev_c.is_whitespace() && !"，。、！？：；（）「」『』—…～《》〈〉".contains(prev_c) {
                return Some(prev_c.to_string());
            }
        }
        None
    }

    fn handle_selection_enter(&mut self, start: usize, end: usize, is_shift: bool) -> RuhiSessionSnapshot {
        self.sync_pending_syllables_len();
        let chars: Vec<char> = self.pending_compose.chars().collect();
        if start >= end || end > chars.len() {
            self.pending_sel_anchor = None;
            let resp = self.engine.build_response("none", "");
            return self.snapshot_from_response(&resp);
        }

        let word: String = chars[start..end].iter().collect();
        let user_dir = PathBuf::from(self.effective_user_data_dir());
        let _ = std::fs::create_dir_all(&user_dir);

        let user_dict_path = user_dir.join("user_dict.tsv");
        let del_dict_path = user_dir.join("deleted_dict.tsv");
        let trans_path = user_dir.join("transitions_user.tsv");
        if !trans_path.exists() && !self.data_dir.trim().is_empty() {
            let fallback_trans = Path::new(self.data_dir.trim()).join("transitions_user.tsv");
            if fallback_trans.is_file() {
                let _ = std::fs::copy(&fallback_trans, &trans_path);
            }
        }

        let bpmf = self.resolve_selection_bopomofo(start, end, &chars, &word);
        let norm_bpm = LexiconEntry::normalize_bpm(&bpmf);
        let is_custom = Self::is_word_in_user_dict(&user_dir, &word);
        let enter_action =
            crate::generated::session_desk_policy::resolve_selection_enter_action(is_custom, is_shift);

        self.last_recompute_rescue = None;
        if enter_action == 1 {
            // Delete custom word from user_dict.tsv + transitions_user.tsv + in-memory lexicon
            if let Ok(file) = File::open(&user_dict_path) {
                let mut kept = Vec::new();
                for line in BufReader::new(file).lines().map_while(Result::ok) {
                    let col0 = line
                        .split('\t')
                        .next()
                        .map(|w| w.trim_start_matches('\u{feff}').trim())
                        .unwrap_or("");
                    if !col0.is_empty() && !col0.starts_with('#') && col0 == word {
                        continue;
                    }
                    kept.push(line);
                }
                if let Ok(mut f) = OpenOptions::new().write(true).truncate(true).open(&user_dict_path) {
                    for l in kept {
                        let _ = writeln!(f, "{}", l);
                    }
                }
            }
            if trans_path.is_file() {
                if let Ok(file) = File::open(&trans_path) {
                    let mut kept = Vec::new();
                    for line in BufReader::new(file).lines().map_while(Result::ok) {
                        let parts: Vec<&str> = line.split('\t').collect();
                        if parts.len() >= 2 && (parts[0] == word || parts[1] == word) {
                            continue;
                        }
                        kept.push(line);
                    }
                    if let Ok(mut f) = OpenOptions::new().write(true).truncate(true).open(&trans_path) {
                        for l in kept {
                            let _ = writeln!(f, "{}", l);
                        }
                    }
                }
                let _ = self.engine.transitions.load_tsv(&trans_path);
            }
            self.engine.lexicon.remove_user_word_in_memory(&word);
            self.deleted_words.remove(&word);
            self.pending_sel_anchor = None;
            self.last_status_message =
                crate::generated::session_desk_policy::format_desk_status_message_ref(2, &word);
            let resp = self.engine.build_response("user_word_deleted", "");
            return self.snapshot_from_response(&resp);
        }

        if enter_action == 2 {
            // Suppress built-in / unwanted word into deleted_dict.tsv + transitions_user.tsv (-35.0)
            let now_str = Self::taipei_now_str();
            let del_line = format!("{}\t{}\t{}\n", word, norm_bpm, now_str);
            if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&del_dict_path) {
                let _ = f.write_all(del_line.as_bytes());
            }
            let today = Self::taipei_today_str();
            let penalty_line = format!("*\t{}\t-35.0\tanti_hijack_shield\t{}\n", word, today);
            if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&trans_path) {
                let _ = f.write_all(penalty_line.as_bytes());
            }
            if trans_path.is_file() {
                let _ = self.engine.transitions.load_tsv(&trans_path);
            }
            self.deleted_words.insert(word.clone());
            self.pending_sel_anchor = None;
            self.last_status_message =
                crate::generated::session_desk_policy::format_desk_status_message_ref(3, &word);
            let resp = self.engine.build_response("user_word_suppressed", "");
            return self.snapshot_from_response(&resp);
        }

        // AddCustomWord: remove from deleted_dict.tsv, write to user_dict.tsv & transitions_user.tsv, sync memory
        if del_dict_path.is_file() {
            if let Ok(file) = File::open(&del_dict_path) {
                let mut kept = Vec::new();
                for line in BufReader::new(file).lines().map_while(Result::ok) {
                    let first = line.split('\t').next().unwrap_or("");
                    if first.trim() == word {
                        continue;
                    }
                    kept.push(line);
                }
                if let Ok(mut f) = OpenOptions::new().write(true).truncate(true).open(&del_dict_path) {
                    for l in kept {
                        let _ = writeln!(f, "{}", l);
                    }
                }
            }
        }
        self.deleted_words.remove(&word);

        let safe_weight = Self::calculate_safe_weight(&word);
        let prev_word = self.resolve_selection_prev_word(start, &chars);
        let (sub_entries, sub_transitions) =
            LexiconManager::decompose_entity_subentries(&word, &norm_bpm, safe_weight);

        let mut existing_words = HashSet::new();
        if let Ok(file) = File::open(&user_dict_path) {
            for line in BufReader::new(file).lines().map_while(Result::ok) {
                if let Some(w) = line.split('\t').next() {
                    let wt = w.trim_start_matches('\u{feff}').trim();
                    if !wt.is_empty() && !wt.starts_with('#') {
                        existing_words.insert(wt.to_string());
                    }
                }
            }
        }

        let is_new = !user_dict_path.exists();
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&user_dict_path) {
            if is_new {
                let header = "# RuhI 使用者自建詞庫 (User Custom Lexicon)\n# 格式規範: WORD\tBOPOMOFO\tWEIGHT\tCATEGORY\tNOTE\tHEADCODE\tABBREVIATIONS\n";
                let _ = file.write_all(header.as_bytes());
            }
            let hc = LexiconEntry::extract_bpm_headcode(&norm_bpm);
            let note_tag = match self.engine.lexicon.classify_user_person_name(&word) {
                Some((form, surname, given)) => {
                    LexiconManager::format_person_note_tag(form, &surname, &given)
                }
                None => "Linux-Selection".to_string(),
            };
            if !existing_words.contains(&word) {
                let line = format!("{}\t{}\t{}\tuser\t{}\t{}\n", word, norm_bpm, safe_weight, note_tag, hc);
                let _ = file.write_all(line.as_bytes());
                existing_words.insert(word.clone());
            }
            for sub in &sub_entries {
                if !existing_words.contains(&sub.word) && sub.word != word {
                    let sub_bpm = LexiconEntry::normalize_bpm(&sub.bopomofo);
                    let sub_hc = LexiconEntry::extract_bpm_headcode(&sub_bpm);
                    let sub_line = format!(
                        "{}\t{}\t{}\tuser\t{}\t{}\n",
                        sub.word, sub_bpm, sub.weight, sub.note, sub_hc
                    );
                    let _ = file.write_all(sub_line.as_bytes());
                    existing_words.insert(sub.word.clone());
                }
            }
        }

        if trans_path.is_file() {
            if let Ok(file) = File::open(&trans_path) {
                let mut kept = Vec::new();
                for line in BufReader::new(file).lines().map_while(Result::ok) {
                    let parts: Vec<&str> = line.split('\t').collect();
                    if parts.len() >= 2 && parts[0] == "*" && parts[1] == word {
                        continue;
                    }
                    kept.push(line);
                }
                if let Ok(mut f) = OpenOptions::new().write(true).truncate(true).open(&trans_path) {
                    for l in kept {
                        let _ = writeln!(f, "{}", l);
                    }
                }
            }
        }

        let today = Self::taipei_today_str();
        let cjk_len = |s: &str| -> usize {
            s.chars()
                .filter(|&c| ('\u{3400}'..='\u{9fff}').contains(&c) || ('\u{f900}'..='\u{faff}').contains(&c))
                .count()
        };
        if let Ok(mut t_file) = OpenOptions::new().create(true).append(true).open(&trans_path) {
            if let Some(ref prev) = prev_word {
                if !prev.is_empty() && cjk_len(prev) < 4 && cjk_len(&word) < 4 {
                    let trans_line = format!("{}\t{}\t32.0\tuser_attractor\t{}\n", prev, word, today);
                    let _ = t_file.write_all(trans_line.as_bytes());
                }
            }
            for (p, c, b) in &sub_transitions {
                if cjk_len(p) < 4 && cjk_len(c) < 4 {
                    let clamped = b.clamp(-35.0, 35.0);
                    let trans_line = format!("{}\t{}\t{:.1}\tentity_decomp\t{}\n", p, c, clamped, today);
                    let _ = t_file.write_all(trans_line.as_bytes());
                }
            }
        }
        if trans_path.is_file() {
            let _ = self.engine.transitions.load_tsv(&trans_path);
        }

        let event_path = user_dir.join("user_word_events.jsonl");
        let now_str = Self::taipei_now_str();
        let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
        let event_line = format!(
            "{{\"word\":\"{}\",\"context\":\"{}\",\"bopomofo\":\"{}\",\"timestamp\":\"{}\"}}\n",
            esc(&word),
            esc(&self.pending_compose),
            esc(&norm_bpm),
            now_str
        );
        if let Ok(mut ef) = OpenOptions::new().create(true).append(true).open(&event_path) {
            let _ = ef.write_all(event_line.as_bytes());
        }

        let mut main_entry = LexiconEntry::new(&word, &norm_bpm, safe_weight, "user", "Linux-Selection");
        main_entry.is_user_word = true;
        self.engine.lexicon.add_entry(main_entry);
        for mut sub in sub_entries {
            sub.category = "user".to_string();
            sub.is_user_word = true;
            self.engine.lexicon.add_entry(sub);
        }
        self.engine.lexicon.sort_indices();

        self.pending_sel_anchor = None;
        self.last_recompute_rescue = None;
        self.last_status_message =
            crate::generated::session_desk_policy::format_desk_status_message_ref(1, &word);
        let resp = self.engine.build_response("user_word_added", "");
        self.snapshot_from_response(&resp)
    }

    fn build_rescue_snapshot(
        &mut self,
        rescued_eng: &str,
        post_len: usize,
        lock_prefix_len: usize,
    ) -> SessionEditorSnapshot {
        let mut temp_sess_cursor = self.pending_cursor.min(self.pending_char_len());
        let saved_engine_state = (
            self.pending_compose.clone(),
            self.pending_cursor,
            self.pending_sel_anchor,
            self.pending_syllables.clone(),
            self.pending_segments.clone(),
            self.pending_pinned.clone(),
            self.pending_manual_cuts.clone(),
            self.last_raw_ascii.clone(),
            self.pending_homocode_spans.clone(),
            self.pending_split_awaiting_tail.clone(),
        );
        self.splice_into_pending_with_undo(rescued_eng, false);
        self.sync_pending_syllables_len();
        if self.engine.fsm.syllables.len() == post_len {
            for (offset, sy) in self.engine.fsm.syllables.iter().enumerate() {
                if let Some(slot) = self.pending_syllables.get_mut(temp_sess_cursor + offset) {
                    *slot = Some(sy.bopomofo_display());
                }
            }
        }
        for p in 0..lock_prefix_len {
            self.pending_pinned.insert(temp_sess_cursor + p);
        }
        temp_sess_cursor = (temp_sess_cursor + post_len).min(self.pending_char_len());
        self.pending_cursor = temp_sess_cursor;
        let snap = self.take_editor_snapshot();
        self.pending_compose = saved_engine_state.0;
        self.pending_cursor = saved_engine_state.1;
        self.pending_sel_anchor = saved_engine_state.2;
        self.pending_syllables = saved_engine_state.3;
        self.pending_segments = saved_engine_state.4;
        self.pending_pinned = saved_engine_state.5;
        self.pending_manual_cuts = saved_engine_state.6;
        self.last_raw_ascii = saved_engine_state.7;
        self.pending_homocode_spans = saved_engine_state.8;
        self.pending_split_awaiting_tail = saved_engine_state.9;
        snap
    }

    pub fn process_key_str(&mut self, key_str: &str) -> RuhiSessionSnapshot {
        self.ensure_runtime_bindings();
        self.last_status_message.clear();
        let is_page_key = matches!(
            key_str,
            "PageDown" | "pagedown" | "Next" | "next" | "PageUp" | "pageup" | "Prior" | "prior"
        );
        if !is_page_key {
            self.clear_live_hc();
        }
        if key_str != "q" && key_str != "Q" {
            self.q_press_count = 0;
            self.q_last_char_idx = None;
        }

        // 0. Handle Undo / Redo / Desk Lock (Ctrl+L) before candidate/buffer checks
        if self.has_buffer() {
            if matches!(key_str, "Ctrl+Z" | "Ctrl+z" | "ctrl+z") {
                if let Some(rescue) = self.last_recompute_rescue.take() {
                    if self.engine_has_active_buffer() {
                        self.consolidate_engine_to_pending();
                    } else {
                        self.push_undo();
                    }
                    let recomputed = self.take_editor_snapshot();
                    self.redo_stack.push_back(recomputed);
                    self.restore_editor_snapshot(rescue);
                    self.last_status_message =
                        crate::generated::session_desk_policy::format_desk_status_message_ref(
                            5,
                            &String::new(),
                        );
                    let resp = self.engine.build_response("rescue_recompute", "");
                    return self.snapshot_from_response(&resp);
                }
                if self.perform_undo() {
                    self.last_status_message =
                        crate::generated::session_desk_policy::format_desk_status_message_ref(
                            6,
                            &String::new(),
                        );
                    let resp = self.engine.build_response("undo", "");
                    return self.snapshot_from_response(&resp);
                }
                let resp = self.engine.build_response("none", "");
                return self.snapshot_from_response(&resp);
            }
            if matches!(key_str, "Ctrl+L" | "Ctrl+l" | "ctrl+l") {
                self.push_undo();
                self.consolidate_engine_to_pending();
                self.pending_sel_anchor = None;
                self.clear_pending_candidates();
                self.last_recompute_rescue = None;
                let total = self.pending_char_len();
                for i in 0..total {
                    self.pending_pinned.insert(i);
                }
                self.last_status_message =
                    crate::generated::session_desk_policy::format_desk_status_message_ref(
                        4,
                        &String::new(),
                    );
                let resp = self.engine.build_response("lock_desk_text", "");
                return self.snapshot_from_response(&resp);
            }
            if matches!(
                key_str,
                "Ctrl+Shift+Z" | "Ctrl+Shift+z" | "ctrl+shift+z" | "Ctrl+Y" | "Ctrl+y" | "ctrl+y" | "Ctrl+R" | "Ctrl+r" | "ctrl+r"
            ) {
                self.last_recompute_rescue = None;
                if self.perform_redo() {
                    let resp = self.engine.build_response("redo", "");
                    return self.snapshot_from_response(&resp);
                }
                let resp = self.engine.build_response("none", "");
                return self.snapshot_from_response(&resp);
            }
        }

        // 1. Active candidate popup handling (pending desk)
        if self.pending_cand_active && !self.pending_cand_list.is_empty() {
            let total = self.pending_cand_list.len();
            let page_sz = self.engine.candidate_page_size().max(1);
            if matches!(key_str, "Escape" | "escape") {
                self.clear_pending_candidates();
                let resp = self.engine.build_response("close_candidates", "");
                return self.snapshot_from_response(&resp);
            }
            if matches!(key_str, "Shift+Down" | "Shift+down" | "shift+down") && !self.pending_cand_is_shift_down_lk {
                if self.open_pending_candidates_shift_down() {
                    let resp = self.engine.build_response("show_candidate_popup", "");
                    return self.snapshot_from_response(&resp);
                }
                return self.snapshot_from_response(&self.engine.build_response("show_candidate_popup", ""));
            }
            if matches!(
                key_str,
                "Space" | "space" | " " | "Enter" | "Return" | "enter" | "return"
            ) {
                let idx = self.pending_cand_idx;
                self.apply_pending_candidate(idx);
                let resp = self.engine.build_response("update_candidate", "");
                return self.snapshot_from_response(&resp);
            }
            if key_str.chars().count() == 1 {
                let ch = key_str.chars().next().unwrap();
                let qmode = self.effective_quick_key_mode_str();
                let offset_opt = if qmode == "asdf" {
                    ['a', 's', 'd', 'f', 'g', 'h', 'j', 'k', 'l']
                        .iter()
                        .position(|&k| k == ch.to_ascii_lowercase())
                        .or_else(|| ['1', '2', '3', '4', '5', '6', '7', '8', '9'].iter().position(|&k| k == ch))
                } else {
                    ['1', '2', '3', '4', '5', '6', '7', '8', '9']
                        .iter()
                        .position(|&k| k == ch)
                };
                if let Some(off) = offset_opt {
                    let page_start = (self.pending_cand_idx / page_sz) * page_sz;
                    let target = page_start + off;
                    if target < total {
                        self.apply_pending_candidate(target);
                        let resp = self.engine.build_response("update_candidate", "");
                        return self.snapshot_from_response(&resp);
                    }
                }
            }
            match key_str {
                "Down" | "down" | "Right" | "right" | "Tab" | "tab" => {
                    if self.pending_cand_is_shift_down_lk && matches!(key_str, "Tab" | "tab") {
                        let _ = self.engine.cycle_shift_down_mode();
                        let _ = self.open_pending_candidates_shift_down();
                    } else {
                        self.pending_cand_idx = (self.pending_cand_idx + 1) % total;
                    }
                    let resp = self.engine.build_response("show_candidate_popup", "");
                    return self.snapshot_from_response(&resp);
                }
                "Up" | "up" | "Left" | "left" | "Shift+Tab" | "Shift+tab" | "shift+tab" => {
                    self.pending_cand_idx = (self.pending_cand_idx + total - 1) % total;
                    let resp = self.engine.build_response("show_candidate_popup", "");
                    return self.snapshot_from_response(&resp);
                }
                "PageDown" | "pagedown" | "Next" | "next" => {
                    let next_page = ((self.pending_cand_idx / page_sz) + 1) * page_sz;
                    self.pending_cand_idx = if next_page < total { next_page } else { 0 };
                    let resp = self.engine.build_response("show_candidate_popup", "");
                    return self.snapshot_from_response(&resp);
                }
                "PageUp" | "pageup" | "Prior" | "prior" => {
                    let cur_page = self.pending_cand_idx / page_sz;
                    self.pending_cand_idx = if cur_page > 0 {
                        (cur_page - 1) * page_sz
                    } else {
                        ((total - 1) / page_sz) * page_sz
                    };
                    let resp = self.engine.build_response("show_candidate_popup", "");
                    return self.snapshot_from_response(&resp);
                }
                "q" | "Q"
                    if matches!(self.engine.keyboard_mode.as_str(), "hsu" | "auto")
                        && !self.engine.is_auto_active_standard() =>
                {
                    self.pending_cand_idx = (self.pending_cand_idx + 1) % total;
                    self.q_press_count = 0;
                    let resp = self.engine.build_response("show_candidate_popup", "");
                    return self.snapshot_from_response(&resp);
                }
                _ => {
                    // Including Home/End/Shift+Nav/Ctrl+Nav or any typing key: close popup and fall through
                    self.clear_pending_candidates();
                }
            }
        }

        // 1.5. Live headcode inline candidate paging (e.g. Android `ㄏㄅ` 1/2 ◀/▶ buttons & swipe gestures)
        if !self.pending_cand_active
            && self.engine.mode == EngineMode::Normal
            && !self.engine.inline_longkan_active
            && self.live_hc_active
            && !self.live_hc_candidates.is_empty()
        {
            let total = self.live_hc_candidates.len();
            let page_sz = self.engine.candidate_page_size().max(1);
            match key_str {
                "PageDown" | "pagedown" | "Next" | "next" => {
                    let next_page = ((self.live_hc_idx / page_sz) + 1) * page_sz;
                    self.live_hc_idx = if next_page < total { next_page } else { 0 };
                    let resp = self.engine.build_response("update_preedit", "");
                    return self.snapshot_from_response(&resp);
                }
                "PageUp" | "pageup" | "Prior" | "prior" => {
                    let cur_page = self.live_hc_idx / page_sz;
                    self.live_hc_idx = if cur_page > 0 {
                        (cur_page - 1) * page_sz
                    } else {
                        ((total - 1) / page_sz) * page_sz
                    };
                    let resp = self.engine.build_response("update_preedit", "");
                    return self.snapshot_from_response(&resp);
                }
                _ => {}
            }
        }

        // 2. Active candidate popup handling (live-preview / engine submodes)
        if self.is_popup_candidate_modal_active() {
            if matches!(key_str, "Escape" | "escape") {
                self.engine.mode = EngineMode::Normal;
                self.engine.candidate_target_range = None;
                self.engine.candidate_cycle_idx = 0;
                self.engine.q_press_count = 0;
                let resp = self.engine.build_response("close_candidates", "");
                return self.snapshot_from_response(&resp);
            }
            if matches!(
                key_str,
                "Space" | "space" | " " | "Enter" | "Return" | "enter" | "return"
            ) {
                let idx = self.engine.candidate_cycle_idx;
                if self.engine.select_candidate(idx).is_some() {
                    self.engine.mode = EngineMode::Normal;
                    self.engine.q_press_count = 0;
                    let resp = self.engine.build_response("update_candidate", "");
                    return self.finalize_engine_response(resp, false);
                }
            }
            if (key_str == "q" || key_str == "Q")
                && matches!(self.engine.keyboard_mode.as_str(), "hsu" | "auto")
                && !self.engine.is_auto_active_standard()
            {
                self.engine.nav_candidate_next();
                let resp = self.engine.build_response("show_candidate_popup", "");
                return self.snapshot_from_response(&resp);
            }
            if key_str.chars().count() == 1 {
                let ch = key_str.chars().next().unwrap();
                if let Some(target_idx) = self.engine.resolve_menu_quick_select_idx(ch, true) {
                    if self.engine.select_candidate(target_idx).is_some() {
                        self.engine.mode = EngineMode::Normal;
                        self.engine.q_press_count = 0;
                        let resp = self.engine.build_response("update_candidate", "");
                        return self.finalize_engine_response(resp, false);
                    }
                }
            }
            let is_nav = matches!(
                key_str,
                "Up" | "up"
                    | "Down"
                    | "down"
                    | "Left"
                    | "left"
                    | "Right"
                    | "right"
                    | "Tab"
                    | "tab"
                    | "Shift+Tab"
                    | "Shift+tab"
                    | "shift+tab"
                    | "PageUp"
                    | "pageup"
                    | "Prior"
                    | "prior"
                    | "PageDown"
                    | "pagedown"
                    | "Next"
                    | "next"
            );
            if !is_nav {
                self.engine.mode = EngineMode::Normal;
                self.engine.candidate_target_range = None;
                self.engine.q_press_count = 0;
            }
        }

        // 3. Insert / Overwrite mode toggle
        if matches!(key_str, "Insert" | "insert") {
            if self.has_buffer() {
                self.insert_mode = !self.insert_mode;
                let resp = self.engine.build_response("toggle_insert_mode", "");
                return self.snapshot_from_response(&resp);
            }
            let resp = self.engine.build_response("none", "");
            return self.snapshot_from_response(&resp);
        }

        // 4. 4-Level Escalating Escape (Selection -> Candidates -> Engine Sub-buffer -> Clear All)
        if matches!(key_str, "Escape" | "escape") {
            if self.pending_sel_anchor.is_some() {
                self.pending_sel_anchor = None;
                let resp = self.engine.build_response("clear_selection", "");
                return self.snapshot_from_response(&resp);
            }
            if self.is_popup_candidate_modal_active() {
                self.clear_pending_candidates();
                self.engine.mode = EngineMode::Normal;
                self.engine.candidate_target_range = None;
                let resp = self.engine.build_response("close_candidates", "");
                return self.snapshot_from_response(&resp);
            }
            if self.engine_has_active_buffer() {
                if self.engine.inline_longkan_active
                    || matches!(
                        self.engine.mode,
                        EngineMode::QuickNum | EngineMode::TemplateSelect | EngineMode::LexiconSwitch
                    )
                {
                    let _ = self.engine.process_key('\x1b');
                } else {
                    self.engine.reset_buffer();
                }
                let resp = self.engine.build_response("escape_engine_buffer", "");
                return self.snapshot_from_response(&resp);
            }
            if !self.pending_compose.is_empty() {
                return self.reset();
            }
            let resp = self.engine.build_response("none", "");
            return self.snapshot_from_response(&resp);
        }

        // 4.5. Selection + Enter / Shift+Enter -> 自建詞加詞 / 退詞刪除 / 抑制遮蔽（對齊 Windows TSF）
        if !self.pending_cand_active && !self.engine_has_active_buffer() {
            let is_plain_enter = matches!(key_str, "Enter" | "Return" | "enter" | "return");
            let is_shift_enter = matches!(
                key_str,
                "Shift+Enter" | "Shift+Return" | "shift+enter" | "shift+return"
            );
            if is_plain_enter || is_shift_enter {
                if let Some((start, end)) = self.pending_selection_range() {
                    return self.handle_selection_enter(start, end, is_shift_enter);
                }
            }
        }

        // 5. Shift+Enter (multiline inside Input Desk) and Ctrl+Return (commit + newline)
        if matches!(
            key_str,
            "Shift+Enter" | "Shift+Return" | "shift+enter" | "shift+return"
        ) {
            if self.has_buffer() {
                self.consolidate_engine_to_pending();
                self.splice_into_pending("\n");
                let resp = self.engine.build_response("newline_in_desk", "");
                return self.snapshot_from_response(&resp);
            }
            let resp = self.engine.build_response("none", "");
            return self.snapshot_from_response(&resp);
        }
        if matches!(
            key_str,
            "Ctrl+Enter" | "Ctrl+Return" | "ctrl+enter" | "ctrl+return"
        ) {
            if self.has_buffer() {
                let mut committed = self.flush_pending_text();
                committed.push('\n');
                let resp = self.engine.build_response("commit_ctrl_enter", &committed);
                return self.snapshot_from_response(&resp);
            }
            let resp = self.engine.build_response("none", "");
            return self.snapshot_from_response(&resp);
        }

        // 6. Numpad Decimal & Operators ("KP_Decimal" / "KP_Add" / "KP_Subtract" / "KP_Multiply" / "KP_Divide" / "KP_Equal"):
        //    Always halfwidth inside Input Desk (even in fullwidth or Standard Daqian mode — never triggers ㄦ/ㄥ);
        //    four_corner, SymbolTree, and QuickNum continue to receive the underlying ASCII operator char.
        if let Some((kp_ch, kp_str)) = match key_str {
            "KP_Decimal" | "kp_decimal" => Some(('.', ".")),
            "KP_Add" | "kp_add" => Some(('+', "+")),
            "KP_Subtract" | "kp_subtract" => Some(('-', "-")),
            "KP_Multiply" | "kp_multiply" => Some(('*', "*")),
            "KP_Divide" | "kp_divide" => Some(('/', "/")),
            "KP_Equal" | "kp_equal" => Some(('=', "=")),
            _ => None,
        } {
            let is_fc = matches!(
                self.engine.keyboard_mode.as_str(),
                "four_corner" | "4corner" | "fc"
            ) || (self.engine.inline_longkan_active
                && matches!(
                    self.engine.inline_target_mode.as_str(),
                    "four_corner" | "4corner" | "fc"
                ));
            if is_fc || matches!(self.engine.mode, EngineMode::SymbolTree | EngineMode::QuickNum) {
                let resp = self.engine.process_key(kp_ch);
                return self.finalize_engine_response(resp, false);
            }
            if self.has_buffer() {
                self.last_recompute_rescue = None;
                self.consolidate_engine_to_pending();
                self.splice_into_pending(kp_str);
                let resp = self.engine.build_response("update_preedit", "");
                return self.snapshot_from_response(&resp);
            }
            let resp = self.engine.build_response("none", "");
            return self.snapshot_from_response(&resp);
        }

        // 7. Shift+A..Z when mixed English is disabled (matches Windows TSF service.rs:3909-3927)
        if key_str.chars().count() == 1 {
            let ch = key_str.chars().next().unwrap();
            if ch.is_ascii_uppercase() {
                let is_special = self.engine.inline_longkan_active
                    || self.engine.is_backslash_escape_pending()
                    || matches!(
                        self.engine.mode,
                        EngineMode::QuickNum | EngineMode::TemplateSelect | EngineMode::LexiconSwitch
                    )
                    || (matches!(
                        self.engine.keyboard_mode.as_str(),
                        "korean" | "ko" | "hangul" | "romaja"
                    ) && self.engine.korean.is_dubeolsik_mode());
                if !self.engine.is_mixed_english_active() && !is_special && !self.engine.is_english_keyboard_mode() {
                    let upper_ch = if self.engine.fullwidth_mode {
                        RuhiEngine::to_fullwidth_ascii(ch)
                    } else {
                        ch
                    };
                    self.consolidate_engine_to_pending();
                    self.splice_into_pending(&upper_ch.to_string());
                    let resp = self.engine.build_response("update_preedit", "");
                    return self.snapshot_from_response(&resp);
                }
            }
        }

        // 8. Ctrl+word/punct navigation & Ctrl+A (unified across engine + pending)
        if self.has_buffer()
            && !self.is_popup_candidate_modal_active()
            && matches!(
                key_str,
                "Ctrl+Left"
                    | "Ctrl+left"
                    | "ctrl+left"
                    | "Ctrl+Right"
                    | "Ctrl+right"
                    | "ctrl+right"
                    | "Ctrl+Up"
                    | "Ctrl+up"
                    | "ctrl+up"
                    | "Ctrl+Down"
                    | "Ctrl+down"
                    | "ctrl+down"
                    | "Ctrl+Shift+Left"
                    | "Ctrl+Shift+left"
                    | "ctrl+shift+left"
                    | "Ctrl+Shift+Right"
                    | "Ctrl+Shift+right"
                    | "ctrl+shift+right"
                    | "Ctrl+Shift+Up"
                    | "Ctrl+Shift+up"
                    | "ctrl+shift+up"
                    | "Ctrl+Shift+Down"
                    | "Ctrl+Shift+down"
                    | "ctrl+shift+down"
                    | "Ctrl+A"
                    | "Ctrl+a"
                    | "ctrl+a"
            )
        {
            self.consolidate_engine_to_pending();
            match key_str {
                "Ctrl+Left" | "Ctrl+left" | "ctrl+left" => {
                    self.pending_sel_anchor = None;
                    self.pending_cursor = self.find_pending_prev_word();
                }
                "Ctrl+Right" | "Ctrl+right" | "ctrl+right" => {
                    self.pending_sel_anchor = None;
                    self.pending_cursor = self.find_pending_next_word();
                }
                "Ctrl+Up" | "Ctrl+up" | "ctrl+up" => {
                    self.pending_sel_anchor = None;
                    self.pending_cursor = self.find_pending_prev_punct();
                }
                "Ctrl+Down" | "Ctrl+down" | "ctrl+down" => {
                    self.pending_sel_anchor = None;
                    self.pending_cursor = self.find_pending_next_punct();
                }
                "Ctrl+Shift+Left" | "Ctrl+Shift+left" | "ctrl+shift+left" => {
                    if self.pending_sel_anchor.is_none() {
                        self.pending_sel_anchor = Some(self.pending_cursor);
                    }
                    self.pending_cursor = self.find_pending_prev_word();
                }
                "Ctrl+Shift+Right" | "Ctrl+Shift+right" | "ctrl+shift+right" => {
                    if self.pending_sel_anchor.is_none() {
                        self.pending_sel_anchor = Some(self.pending_cursor);
                    }
                    self.pending_cursor = self.find_pending_next_word();
                }
                "Ctrl+Shift+Up" | "Ctrl+Shift+up" | "ctrl+shift+up" => {
                    if self.pending_sel_anchor.is_none() {
                        self.pending_sel_anchor = Some(self.pending_cursor);
                    }
                    self.pending_cursor = self.find_pending_prev_punct();
                }
                "Ctrl+Shift+Down" | "Ctrl+Shift+down" | "ctrl+shift+down" => {
                    if self.pending_sel_anchor.is_none() {
                        self.pending_sel_anchor = Some(self.pending_cursor);
                    }
                    self.pending_cursor = self.find_pending_next_punct();
                }
                "Ctrl+A" | "Ctrl+a" | "ctrl+a" => {
                    let total = self.pending_char_len();
                    if total > 0 {
                        self.pending_sel_anchor = Some(0);
                        self.pending_cursor = total;
                    }
                }
                _ => {}
            }
            let act = if self.pending_sel_anchor.is_some() {
                "select_range"
            } else {
                "move_cursor"
            };
            let resp = self.engine.build_response(act, "");
            return self.snapshot_from_response(&resp);
        }

        // 9. Unified Cursor Navigation & Candidate Opening (matches Windows TSF service.rs:4725-4955:
        //    consolidate normal engine buffer into pending_compose BEFORE Left/Right/Home/End/Down/Up/Shift+Down
        //    so cursor is ALWAYS BEFORE the target character!)
        if self.has_buffer()
            && !self.is_popup_candidate_modal_active()
            && !self.engine_has_live_preview_submode()
        {
            if matches!(
                key_str,
                "Up" | "up"
            ) && self.engine_has_active_buffer()
                && !self.engine.is_english_keyboard_mode()
                && !self.engine.raw_ascii_buffer.is_empty()
            {
                // Preserve headcode tail slicing (e.g. "我明天去w1" / "為什麼xcm" / "sc") when triggered live!
                let up_resp = self.engine.open_up_arrow_candidates();
                if !up_resp.candidates.is_empty() {
                    return self.snapshot_from_response(&up_resp);
                }
                self.engine.mode = EngineMode::Normal;
            }

            let is_nav_or_cand = matches!(
                key_str,
                "Left" | "left"
                    | "Right"
                    | "right"
                    | "Home"
                    | "home"
                    | "End"
                    | "end"
                    | "Shift+Left"
                    | "Shift+left"
                    | "shift+left"
                    | "Shift+Right"
                    | "Shift+right"
                    | "shift+right"
                    | "Shift+Home"
                    | "Shift+home"
                    | "shift+home"
                    | "Shift+End"
                    | "Shift+end"
                    | "shift+end"
                    | "Down"
                    | "down"
                    | "Up"
                    | "up"
                    | "Shift+Down"
                    | "Shift+down"
                    | "shift+down"
            );
            if is_nav_or_cand {
                self.consolidate_engine_to_pending();
                match key_str {
                    "Left" | "left" => {
                        self.pending_sel_anchor = None;
                        if self.pending_cursor > 0 {
                            self.pending_cursor -= 1;
                        }
                        let resp = self.engine.build_response("cursor_left_pending", "");
                        return self.snapshot_from_response(&resp);
                    }
                    "Right" | "right" => {
                        self.pending_sel_anchor = None;
                        if self.pending_cursor < self.pending_char_len() {
                            self.pending_cursor += 1;
                        }
                        let resp = self.engine.build_response("cursor_right_pending", "");
                        return self.snapshot_from_response(&resp);
                    }
                    "Home" | "home" => {
                        self.pending_sel_anchor = None;
                        self.pending_cursor = 0;
                        let resp = self.engine.build_response("cursor_home_pending", "");
                        return self.snapshot_from_response(&resp);
                    }
                    "End" | "end" => {
                        self.pending_sel_anchor = None;
                        self.pending_cursor = self.pending_char_len();
                        let resp = self.engine.build_response("cursor_end_pending", "");
                        return self.snapshot_from_response(&resp);
                    }
                    "Shift+Left" | "Shift+left" | "shift+left" => {
                        if self.pending_sel_anchor.is_none() {
                            self.pending_sel_anchor = Some(self.pending_cursor);
                        }
                        if self.pending_cursor > 0 {
                            self.pending_cursor -= 1;
                        }
                        let resp = self.engine.build_response("select_range", "");
                        return self.snapshot_from_response(&resp);
                    }
                    "Shift+Right" | "Shift+right" | "shift+right" => {
                        if self.pending_sel_anchor.is_none() {
                            self.pending_sel_anchor = Some(self.pending_cursor);
                        }
                        if self.pending_cursor < self.pending_char_len() {
                            self.pending_cursor += 1;
                        }
                        let resp = self.engine.build_response("select_range", "");
                        return self.snapshot_from_response(&resp);
                    }
                    "Shift+Home" | "Shift+home" | "shift+home" => {
                        if self.pending_sel_anchor.is_none() {
                            self.pending_sel_anchor = Some(self.pending_cursor);
                        }
                        self.pending_cursor = 0;
                        let resp = self.engine.build_response("select_range", "");
                        return self.snapshot_from_response(&resp);
                    }
                    "Shift+End" | "Shift+end" | "shift+end" => {
                        if self.pending_sel_anchor.is_none() {
                            self.pending_sel_anchor = Some(self.pending_cursor);
                        }
                        self.pending_cursor = self.pending_char_len();
                        let resp = self.engine.build_response("select_range", "");
                        return self.snapshot_from_response(&resp);
                    }
                    "Shift+Down" | "Shift+down" | "shift+down" => {
                        if self.open_pending_candidates_shift_down() {
                            let resp = self.engine.build_response("show_candidate_popup", "");
                            return self.snapshot_from_response(&resp);
                        }
                        let resp = self.engine.build_response("none", "");
                        return self.snapshot_from_response(&resp);
                    }
                    "Down" | "down" => {
                        if self.open_pending_candidates_down() {
                            let resp = self.engine.build_response("show_candidate_popup", "");
                            return self.snapshot_from_response(&resp);
                        }
                        let resp = self.engine.build_response("none", "");
                        return self.snapshot_from_response(&resp);
                    }
                    "Up" | "up" => {
                        if self.open_pending_candidates_up() {
                            let resp = self.engine.build_response("show_candidate_popup", "");
                            return self.snapshot_from_response(&resp);
                        }
                        let resp = self.engine.build_response("none", "");
                        return self.snapshot_from_response(&resp);
                    }
                    _ => {}
                }
            }
        }

        // 9.5 Unified Tab / Shift+Tab (Longkan component fusion, postal/symbol Tab, associative continuations, manual boundary cut)
        if matches!(key_str, "Tab" | "tab" | "Shift+Tab" | "Shift+tab" | "shift+tab") {
            return self.handle_tab_key(key_str);
        }

        // 10. Space key protection: never auto-commit buffered text on Space unless explicitly configured!
        if self.has_buffer()
            && !self.is_popup_candidate_modal_active()
            && matches!(key_str, "Space" | "space" | " ")
        {
            let keep_space_in_desk =
                self.space_behavior == "space_only" || self.punctuation_commit_mode == "C";
            if !self.engine_has_active_buffer() && !self.pending_compose.is_empty() {
                if !keep_space_in_desk {
                    return self.commit_all();
                }
                let sp = if self.engine.fullwidth_mode { '\u{3000}' } else { ' ' };
                let is_en_mode = self.engine.is_english_keyboard_mode() || self.engine.is_latin_mode;
                if is_en_mode
                    && !self.engine.fullwidth_mode
                    && self.try_pending_western_space_autocorrect_and_insert(sp)
                {
                    let resp = self.engine.build_response("update_preedit", "");
                    return self.snapshot_from_response(&resp);
                }
                self.splice_into_pending(&sp.to_string());
                let resp = self.engine.build_response("update_preedit", "");
                return self.snapshot_from_response(&resp);
            }
            if keep_space_in_desk
                && !self.engine_has_live_preview_submode()
                && !self.engine.fsm.has_pending()
                && !self.engine.is_latin_mode
                && !self.engine.is_english_keyboard_mode()
                && !self.engine.composed_sentence.is_empty()
            {
                if self.engine.is_mixed_english_active() && !self.engine.raw_ascii_buffer.is_empty() {
                    let resp = self.engine.process_key(' ');
                    return self.finalize_engine_response(resp, false);
                }
                self.consolidate_engine_to_pending();
                let sp = if self.engine.fullwidth_mode { "\u{3000}" } else { " " };
                self.splice_into_pending(sp);
                let resp = self.engine.build_response("update_preedit", "");
                return self.snapshot_from_response(&resp);
            }
        }

        // 11. Q-key quick candidate cycle on consolidated pending_compose
        if matches!(key_str, "q" | "Q") && key_str == "q" {
            if let Some(snap) = self.try_q_quick_cycle() {
                return snap;
            }
        }

        // 12. BackSpace / Delete / Enter / Ctrl+BackSpace / Ctrl+Delete on pending_compose
        if !self.engine_has_active_buffer() && !self.pending_compose.is_empty() {
            match key_str {
                "Enter" | "Return" | "enter" | "return" => return self.commit_all(),
                "BackSpace" | "backspace" | "\x08" => {
                    if let Some((s, e)) = self.pending_selection_range() {
                        self.push_undo();
                        self.remove_pending_range(s, e);
                        self.re_evaluate_joint_pending_and_engine();
                        let resp = self.engine.build_response("backspace_pending", "");
                        return self.snapshot_from_response(&resp);
                    }
                    if let Some(rb) = self.try_take_pending_western_rollback() {
                        let mut restored = rb.pre_space_snapshot;
                        for idx in rb.pin_range.0..rb.pin_range.1 {
                            restored.pinned.insert(idx);
                        }
                        self.restore_editor_snapshot(restored);
                        let resp = self.engine.build_response("backspace_pending", "");
                        return self.snapshot_from_response(&resp);
                    }
                    if self.pending_cursor > 0 {
                        self.push_undo();
                        let target = self.pending_cursor - 1;
                        if self.remove_pending_char_at(target) {
                            self.pending_cursor -= 1;
                            self.re_evaluate_joint_pending_and_engine();
                        }
                        let resp = self.engine.build_response("backspace_pending", "");
                        return self.snapshot_from_response(&resp);
                    }
                    let resp = self.engine.build_response("none", "");
                    return self.snapshot_from_response(&resp);
                }
                "Ctrl+BackSpace" | "Ctrl+backspace" | "ctrl+backspace" => {
                    if let Some((s, e)) = self.pending_selection_range() {
                        self.push_undo();
                        self.remove_pending_range(s, e);
                        self.re_evaluate_joint_pending_and_engine();
                        let resp = self.engine.build_response("backspace_pending", "");
                        return self.snapshot_from_response(&resp);
                    }
                    let cur = self.pending_cursor;
                    let prev_w = self.find_pending_prev_word();
                    if cur > prev_w {
                        self.push_undo();
                        self.remove_pending_range(prev_w, cur);
                        self.re_evaluate_joint_pending_and_engine();
                        let resp = self.engine.build_response("backspace_pending", "");
                        return self.snapshot_from_response(&resp);
                    }
                    let resp = self.engine.build_response("none", "");
                    return self.snapshot_from_response(&resp);
                }
                "Delete" | "delete" => {
                    if let Some((s, e)) = self.pending_selection_range() {
                        self.push_undo();
                        self.remove_pending_range(s, e);
                        self.re_evaluate_joint_pending_and_engine();
                        let resp = self.engine.build_response("delete_pending", "");
                        return self.snapshot_from_response(&resp);
                    }
                    let cur = self.pending_cursor;
                    if cur < self.pending_char_len() {
                        self.push_undo();
                        if self.remove_pending_char_at(cur) {
                            self.re_evaluate_joint_pending_and_engine();
                            let resp = self.engine.build_response("delete_pending", "");
                            return self.snapshot_from_response(&resp);
                        }
                    }
                    let resp = self.engine.build_response("none", "");
                    return self.snapshot_from_response(&resp);
                }
                "Ctrl+Delete" | "Ctrl+delete" | "ctrl+delete" => {
                    if let Some((s, e)) = self.pending_selection_range() {
                        self.push_undo();
                        self.remove_pending_range(s, e);
                        self.re_evaluate_joint_pending_and_engine();
                        let resp = self.engine.build_response("delete_pending", "");
                        return self.snapshot_from_response(&resp);
                    }
                    let cur = self.pending_cursor;
                    let next_w = self.find_pending_next_word();
                    if next_w > cur {
                        self.push_undo();
                        self.remove_pending_range(cur, next_w);
                        self.re_evaluate_joint_pending_and_engine();
                        let resp = self.engine.build_response("delete_pending", "");
                        return self.snapshot_from_response(&resp);
                    }
                    let resp = self.engine.build_response("none", "");
                    return self.snapshot_from_response(&resp);
                }
                _ => {}
            }
        }

        // 13. Selection deletion before typing normal character into active engine / pending
        if let Some((s, e)) = self.pending_selection_range() {
            let is_ctrl_or_special = key_str.contains('+')
                || matches!(
                    key_str,
                    "Left" | "left" | "Right" | "right" | "Up" | "up" | "Down" | "down"
                        | "Home" | "home" | "End" | "end" | "PageUp" | "pageup" | "Prior" | "prior"
                        | "PageDown" | "pagedown" | "Next" | "next" | "Tab" | "tab" | "Escape" | "escape"
                );
            if !is_ctrl_or_special {
                self.push_undo();
                self.remove_pending_range(s, e);
            }
        }

        // 14. Active engine buffer cross-boundary BackSpace / Ctrl+BackSpace / Delete / Ctrl+Delete
        if self.engine_has_active_buffer()
            && !self.is_popup_candidate_modal_active()
            && !self.engine_has_live_preview_submode()
        {
            if matches!(key_str, "Ctrl+BackSpace" | "Ctrl+backspace" | "ctrl+backspace") {
                self.consolidate_engine_to_pending();
                let cur = self.pending_cursor;
                let prev_w = self.find_pending_prev_word();
                if cur > prev_w {
                    self.push_undo();
                    self.remove_pending_range(prev_w, cur);
                    self.re_evaluate_joint_pending_and_engine();
                }
                let resp = self.engine.build_response("backspace_pending", "");
                return self.snapshot_from_response(&resp);
            }
            if matches!(key_str, "Ctrl+Delete" | "Ctrl+delete" | "ctrl+delete") {
                self.consolidate_engine_to_pending();
                let cur = self.pending_cursor;
                let next_w = self.find_pending_next_word();
                if next_w > cur {
                    self.push_undo();
                    self.remove_pending_range(cur, next_w);
                    self.re_evaluate_joint_pending_and_engine();
                }
                let resp = self.engine.build_response("delete_pending", "");
                return self.snapshot_from_response(&resp);
            }
            if matches!(key_str, "Delete" | "delete") {
                self.consolidate_engine_to_pending();
                let cur = self.pending_cursor;
                if cur < self.pending_char_len() {
                    self.push_undo();
                    if self.remove_pending_char_at(cur) {
                        self.re_evaluate_joint_pending_and_engine();
                    }
                }
                let resp = self.engine.build_response("delete_pending", "");
                return self.snapshot_from_response(&resp);
            }
            if matches!(key_str, "BackSpace" | "backspace" | "\x08")
                && !self.pending_compose.is_empty()
                && self.engine.cursor_pos == 0
                && !self.engine.fsm.has_pending()
                && !self.engine.is_english_keyboard_mode()
                && !self.engine.is_latin_mode
            {
                if self.pending_cursor > 0 {
                    self.push_undo();
                    let target = self.pending_cursor - 1;
                    if self.remove_pending_char_at(target) {
                        self.pending_cursor -= 1;
                        self.re_evaluate_joint_pending_and_engine();
                    }
                }
                let resp = self.engine.build_response("backspace_pending", "");
                return self.snapshot_from_response(&resp);
            }
        }

        // 15. Consolidate engine before typing digit/operator after completed syllables or ASCII
        if key_str.chars().count() == 1 && self.engine_has_active_buffer() {
            let ch = key_str.chars().next().unwrap();
            let is_std_or_auto_std = matches!(self.engine.keyboard_mode.as_str(), "standard" | "daikien")
                || self.engine.is_auto_active_standard();
            let is_fc = matches!(self.engine.keyboard_mode.as_str(), "four_corner" | "4corner" | "fc");
            let is_lk = matches!(self.engine.keyboard_mode.as_str(), "longkan" | "lk")
                || self.engine.inline_longkan_active;
            if ch.is_ascii_digit()
                && !is_std_or_auto_std
                && !is_fc
                && !is_lk
                && !self.engine.is_latin_mode
                && !self.engine.is_english_keyboard_mode()
                && !self.engine.should_auto_switch_to_standard_on_key(ch)
                && !self.engine_has_live_preview_submode()
                && (!self.engine.fsm.syllables.is_empty() || self.engine.fsm.has_pending())
            {
                self.consolidate_engine_to_pending();
            }
        }

        if self.engine.fsm.is_empty()
            && self.engine.composed_sentence.is_empty()
            && self.engine.raw_ascii_buffer.is_empty()
            && self.pending_cursor > 0
        {
            let byte_idx = Self::char_to_byte_idx(&self.pending_compose, self.pending_cursor);
            let left_slice = &self.pending_compose[..byte_idx];
            if self.fed_left_ctx_signature != left_slice {
                let target_slice = if !self.fed_left_ctx_signature.is_empty() {
                    left_slice
                        .strip_prefix(&self.fed_left_ctx_signature)
                        .unwrap_or(left_slice)
                } else {
                    left_slice
                };
                if !target_slice.is_empty() {
                    let clean: String = target_slice
                        .chars()
                        .filter(|&c| !c.is_control() && c != '\t')
                        .collect();
                    let already_recorded = if clean.is_empty() {
                        true
                    } else {
                        let tail_cnt = clean.chars().count().min(48);
                        let tail: String = clean
                            .chars()
                            .skip(clean.chars().count() - tail_cnt)
                            .collect();
                        ruhi::router::neural_reranker::get_committed_context(
                            self.current_engine_addr(),
                        )
                        .is_some_and(|ex| ex.ends_with(&tail))
                    };
                    if !already_recorded {
                        self.engine.record_committed(target_slice);
                    }
                }
                self.fed_left_ctx_signature = left_slice.to_string();
            }
        }

        let is_explicit_enter =
            matches!(key_str, "Enter" | "Return" | "enter" | "return" | "\r" | "\n");
        let pre_has_pending = self.engine.fsm.has_pending();
        let pre_syl_len = self.engine.fsm.syllables.len();
        let pre_composed_len = self.engine.composed_sentence.len();
        let pre_eng_chars: Vec<char> = if matches!(self.engine.mode, EngineMode::Normal) {
            self.engine.composed_sentence.chars().collect()
        } else {
            Vec::new()
        };
        let pre_latin_oov_tok: Option<String> = if matches!(key_str, "Space" | "space" | " ")
            && self.engine.is_latin_mode
            && self.engine.is_mixed_english_active()
            && matches!(self.engine.keyboard_mode.as_str(), "auto" | "hsu")
            && !self.engine.fsm.is_standard_layout
        {
            let tok = self.engine.raw_ascii_buffer.trim();
            let tok_low = tok.to_ascii_lowercase();
            let bytes = tok.as_bytes();
            let is_title_oov = tok.len() >= 4
                && tok.is_ascii()
                && bytes[0].is_ascii_uppercase()
                && bytes[1..].iter().all(|b| b.is_ascii_lowercase())
                && !self.engine.western.lexicon.contains(&tok_low)
                && !self.engine.western.has_learned_exact_word(&tok_low);
            is_title_oov.then(|| tok.to_string())
        } else {
            None
        };
        let mut resp = self.engine.process_key_str(key_str);
        if resp.committed_chunk.is_empty()
            && self.last_oov_latin_space_span.is_some()
            && !self.engine.is_latin_mode
            && !self.engine.fsm.is_standard_layout
            && matches!(self.engine.keyboard_mode.as_str(), "auto" | "hsu")
            && !self.engine.fsm.syllables.is_empty()
            && self.try_retro_peel_oov_latin_vowel_e_space_to_yi()
        {
            let action_saved = resp.action.clone();
            let committed_saved = resp.committed_chunk.clone();
            resp = self.engine.build_response(&action_saved, &committed_saved);
        }
        if resp.committed_chunk.is_empty()
            && self.pending_split_awaiting_tail.is_some()
            && !self.engine.is_latin_mode
            && !self.engine.fsm.is_standard_layout
            && matches!(self.engine.keyboard_mode.as_str(), "auto" | "hsu")
            && self.try_arbitrate_pending_single_upper_split_live()
        {
            let action_saved = resp.action.clone();
            let committed_saved = resp.committed_chunk.clone();
            resp = self.engine.build_response(&action_saved, &committed_saved);
        }
        if resp.committed_chunk.is_empty() && !self.pending_compose.is_empty() {
            let post_has_pending = self.engine.fsm.has_pending();
            let post_syl_len = self.engine.fsm.syllables.len();
            let post_composed_len = self.engine.composed_sentence.len();
            if !RuhiEngine::should_skip_joint_reeval_on_key(
                pre_has_pending,
                post_has_pending,
                pre_syl_len,
                post_syl_len,
                pre_composed_len,
                post_composed_len,
                &resp.action,
            ) && self.re_evaluate_joint_pending_and_engine_inner(false)
            {
                let action_saved = resp.action.clone();
                let committed_saved = resp.committed_chunk.clone();
                resp = self.engine.build_response(&action_saved, &committed_saved);
            }
        }
        if !pre_eng_chars.is_empty()
            && resp.committed_chunk.is_empty()
            && matches!(self.engine.mode, EngineMode::Normal)
            && !self.engine.composed_sentence.is_empty()
        {
            let pre_vec: Vec<String> = pre_eng_chars.iter().map(|c| c.to_string()).collect();
            let post_chars: Vec<char> = self.engine.composed_sentence.chars().collect();
            let post_vec: Vec<String> = post_chars.iter().map(|c| c.to_string()).collect();
            let dec = crate::generated::session_desk_policy::detect_recompute_retro_flip_ref(
                &pre_vec,
                &post_vec,
            );
            if dec.flipped && dec.lock_len > 0 {
                let rescue = self.build_rescue_snapshot(
                    &dec.rescued_text,
                    post_chars.len(),
                    dec.lock_len as usize,
                );
                self.last_recompute_rescue = Some(rescue);
            }
        }
        let snap_out = self.finalize_engine_response(resp, is_explicit_enter);
        if let Some(tok) = pre_latin_oov_tok {
            let expected = format!("{} ", tok);
            let exp_len = expected.chars().count();
            let p_chars: Vec<char> = self.pending_compose.chars().collect();
            let cur = self.pending_cursor.min(p_chars.len());
            if cur >= exp_len {
                let span_s = cur - exp_len;
                let actual: String = p_chars[span_s..cur].iter().collect();
                let left_is_ascii_alpha =
                    span_s > 0 && p_chars[span_s - 1].is_ascii_alphabetic();
                if actual == expected && !left_is_ascii_alpha {
                    self.last_oov_latin_space_span = Some((span_s, cur, tok));
                }
            }
        }
        snap_out
    }

    /// 跨軌回溯元音斷層修復：當未登錄首字大寫歐文人名以 `<a|e|o|u> + 'e'` ＋ 空白結算（如 `Silvae `），
    /// 且緊接之首個中文音節可與 `'一'` 構成高頻雙字詞（權重 >= 600，如 `一起/一樣/一直/一下/一定/一個/一些/一點`），
    /// 自動將 `'e '` 剝離還原為音節 `ㄧ` 併入中文組字流，使 `Silvae 起` 即時回彈為 `Silva一起`。
    fn try_retro_peel_oov_latin_vowel_e_space_to_yi(&mut self) -> bool {
        let Some((span_s, span_e, tok)) = self.last_oov_latin_space_span.take() else {
            return false;
        };
        let p_chars: Vec<char> = self.pending_compose.chars().collect();
        if self.pending_cursor != span_e || span_e > p_chars.len() || span_s >= span_e {
            return false;
        }
        let expected = format!("{} ", tok);
        let actual: String = p_chars[span_s..span_e].iter().collect();
        if actual != expected {
            return false;
        }
        let tok_low = tok.to_ascii_lowercase();
        if !tok.ends_with('e') || tok.len() < 4 || tok_low == "chloe" {
            return false;
        }
        let stem = &tok[..tok.len() - 1];
        if stem.len() < 3 {
            return false;
        }
        let stem_last = stem.as_bytes()[stem.len() - 1];
        if !matches!(stem_last, b'a' | b'e' | b'o' | b'u') {
            return false;
        }
        let Some(s0) = self.engine.fsm.syllables.first() else {
            return false;
        };
        let s0_bpm = s0.bopomofo_display();
        let mut has_hi_yi_compound = false;
        for tone_yi in ["ㄧ", "ㄧˊ", "ㄧˋ"] {
            let query = format!("{} {}", tone_yi, s0_bpm);
            self.engine.lexicon.for_each_bopomofo_match(&query, true, |e| {
                if !has_hi_yi_compound
                    && e.word.chars().count() == 2
                    && e.word.starts_with('一')
                    && e.weight >= 600
                {
                    has_hi_yi_compound = true;
                }
            });
            if has_hi_yi_compound {
                break;
            }
        }
        if !has_hi_yi_compound {
            return false;
        }
        let Some(yi_syl) = HsuSyllable::from_bopomofo_display("ㄧ") else {
            return false;
        };

        self.replace_pending_range(span_s, span_e, stem, None, false);
        self.pending_cursor = span_s + stem.chars().count();
        self.engine.western.unlearn_single_count_word(&tok_low);

        self.engine.fsm.syllables.insert(0, yi_syl);
        let shifted_pinned: std::collections::HashMap<usize, String> = self
            .engine
            .user_pinned
            .drain()
            .map(|(k, v)| (k + 1, v))
            .collect();
        self.engine.user_pinned = shifted_pinned;
        let shifted_cuts: HashSet<usize> = self
            .engine
            .manual_cuts
            .drain()
            .map(|c| c + 1)
            .collect();
        self.engine.manual_cuts = shifted_cuts;
        self.engine.fsm.raw_keys.insert(0, ' ');
        self.engine.fsm.raw_keys.insert(0, 'e');
        self.engine.update_sentence_composition();
        self.engine.cursor_pos = self.engine.get_display_len();
        true
    }

    #[inline]
    fn is_clause_boundary_punct(ch: char) -> bool {
        matches!(
            ch,
            '，' | '、' | '。' | '！' | '？' | '；' | '：' | '）' | '」' | '』'
                | ',' | '.' | '!' | '?' | ';' | ':' | ')'
        )
    }

    /// Phase 3 零清單雙頭神經仲裁：先經本地結構快門，再問 `BiSem-70M v3` (`Critic + SpanPOS`)；
    /// 側車離線／逾時時無感回退既有規則 `should_arbitrate_single_upper_split_to_latin`。
    fn should_arbitrate_split_to_latin_with_neural(
        raw: &str,
        left_ctx: &str,
        tail_char: char,
        right_after_tail: &str,
        right_for_neural: &str,
        at_clause_boundary: bool,
        tail_fuses_with_next: bool,
    ) -> bool {
        if !ruhi::router::homocode_lattice::is_plausible_latin_name_for_homocode(raw)
            || tail_fuses_with_next
        {
            return false;
        }
        if let Some(decision) = ruhi::router::neural_reranker::arbitrate_bilingual_span_via_bisem(
            left_ctx,
            tail_char,
            right_for_neural,
            25,
        ) {
            return decision;
        }
        ruhi::router::homocode_lattice::should_arbitrate_single_upper_split_to_latin(
            raw,
            left_ctx,
            tail_char,
            right_after_tail,
            at_clause_boundary,
            tail_fuses_with_next,
        )
    }

    /// Phase 2 拓撲結構 III：於即時組字期間對 `pending_split_awaiting_tail`（如 `A` + `沒` + `這個字裡`）
    /// 執行雙向語境仲裁，決定是否將 `A沒` 即時還原為 `Amad`（同時維持 `↓` 100% 可逆往返）。
    fn try_arbitrate_pending_single_upper_split_live(&mut self) -> bool {
        let Some((p_start, p_len, t_len, full_raw)) = self.pending_split_awaiting_tail.clone()
        else {
            return false;
        };
        if t_len != 1
            || self.engine.is_latin_mode
            || self.engine.fsm.is_standard_layout
            || self.engine.fsm.syllables.len() <= t_len
            || self.pending_cursor != p_start + p_len
        {
            return false;
        }
        let p_chars: Vec<char> = self.pending_compose.chars().collect();
        if p_start + p_len > p_chars.len() {
            return false;
        }
        let cur_prefix: String = p_chars[p_start..p_start + p_len].iter().collect();
        let expected_prefix: String = full_raw.chars().take(p_len).collect();
        if cur_prefix != expected_prefix {
            return false;
        }
        let eng_chars: Vec<char> = self.engine.composed_sentence.chars().collect();
        if eng_chars.len() <= t_len {
            return false;
        }
        let tail_char = eng_chars[0];
        let first_two: String = eng_chars[0..2].iter().collect();
        let right_after_tail: String = eng_chars[t_len..].iter().collect();

        let s0_bpm = self.engine.fsm.syllables[0].bopomofo_display();
        let s1_bpm = self.engine.fsm.syllables[1].bopomofo_display();
        let query = format!("{} {}", s0_bpm, s1_bpm);
        let mut tail_fuses_with_next = false;
        self.engine.lexicon.for_each_bopomofo_match(&query, true, |e| {
            if !tail_fuses_with_next && e.word == first_two && e.weight >= 300 {
                tail_fuses_with_next = true;
            }
        });

        let left_byte = Self::char_to_byte_idx(&self.pending_compose, p_start);
        let left_ctx = &self.pending_compose[..left_byte];
        if !Self::should_arbitrate_split_to_latin_with_neural(
            &full_raw,
            left_ctx,
            tail_char,
            &right_after_tail,
            &right_after_tail,
            false,
            tail_fuses_with_next,
        ) {
            return false;
        }

        self.pending_split_awaiting_tail = None;
        self.replace_pending_range(p_start, p_start + p_len, &full_raw, None, false);
        let new_end = p_start + full_raw.chars().count();
        self.pending_cursor = new_end;
        self.pending_homocode_spans
            .retain(|&(s, e, _)| !(s == p_start && e == new_end));
        self.pending_homocode_spans
            .push((p_start, new_end, full_raw.clone()));
        self.pending_homocode_spans.sort_by_key(|s| s.0);
        let new_prefix_slice =
            &self.pending_compose[..Self::char_to_byte_idx(&self.pending_compose, new_end)];
        ruhi::router::neural_reranker::clear_committed_context(self.current_engine_addr());
        ruhi::router::neural_reranker::push_committed_context(
            self.current_engine_addr(),
            new_prefix_slice,
        );
        self.fed_left_ctx_signature = new_prefix_slice.to_string();

        self.engine.fsm.syllables.drain(0..t_len);
        let tail_raw_chars: Vec<char> = full_raw.chars().skip(p_len).collect();
        if !tail_raw_chars.is_empty() && self.engine.fsm.raw_keys.starts_with(&tail_raw_chars) {
            self.engine.fsm.raw_keys.drain(0..tail_raw_chars.len());
        }
        let shifted_pinned: std::collections::HashMap<usize, String> = self
            .engine
            .user_pinned
            .drain()
            .filter_map(|(k, v)| (k >= t_len).then_some((k - t_len, v)))
            .collect();
        self.engine.user_pinned = shifted_pinned;
        let shifted_cuts: HashSet<usize> = self
            .engine
            .manual_cuts
            .drain()
            .filter_map(|c| (c > t_len).then_some(c - t_len))
            .collect();
        self.engine.manual_cuts = shifted_cuts;
        self.engine.last_committed_word = full_raw;
        self.engine.update_sentence_composition();
        self.engine.cursor_pos = self.engine.get_display_len();
        true
    }

    /// Phase 2 邊界仲裁：在 Enter / 標點結算前，若 `incoming_chunk` 開頭為 `t_len` 單音節尾巴且緊接空或句讀標點，
    /// 依左側語境將 `A` + `沒` 還原為 `Amad` 並自 `incoming_chunk` 剝離該尾巴。
    fn try_arbitrate_pending_split_before_boundary(&mut self, incoming_chunk: &mut String) -> bool {
        let Some((p_start, p_len, t_len, full_raw)) = self.pending_split_awaiting_tail.clone()
        else {
            return false;
        };
        if t_len != 1 || self.pending_cursor != p_start + p_len {
            return false;
        }
        let p_chars: Vec<char> = self.pending_compose.chars().collect();
        if p_start + p_len > p_chars.len() {
            return false;
        }
        let cur_prefix: String = p_chars[p_start..p_start + p_len].iter().collect();
        let expected_prefix: String = full_raw.chars().take(p_len).collect();
        if cur_prefix != expected_prefix {
            return false;
        }
        let in_chars: Vec<char> = incoming_chunk.chars().collect();
        if in_chars.len() < t_len {
            return false;
        }
        let rest = &in_chars[t_len..];
        if !rest.is_empty() && !Self::is_clause_boundary_punct(rest[0]) {
            return false;
        }
        let left_byte = Self::char_to_byte_idx(&self.pending_compose, p_start);
        let left_ctx = &self.pending_compose[..left_byte];
        let rest_str: String = rest.iter().collect();
        let right_for_neural = if rest_str.is_empty() {
            "。"
        } else {
            rest_str.as_str()
        };
        if !Self::should_arbitrate_split_to_latin_with_neural(
            &full_raw,
            left_ctx,
            in_chars[0],
            "",
            right_for_neural,
            true,
            false,
        ) {
            return false;
        }

        self.pending_split_awaiting_tail = None;
        self.replace_pending_range(p_start, p_start + p_len, &full_raw, None, false);
        let new_end = p_start + full_raw.chars().count();
        self.pending_cursor = new_end;
        self.pending_homocode_spans
            .retain(|&(s, e, _)| !(s == p_start && e == new_end));
        self.pending_homocode_spans
            .push((p_start, new_end, full_raw));
        self.pending_homocode_spans.sort_by_key(|s| s.0);
        let new_prefix_slice =
            &self.pending_compose[..Self::char_to_byte_idx(&self.pending_compose, new_end)];
        ruhi::router::neural_reranker::clear_committed_context(self.current_engine_addr());
        ruhi::router::neural_reranker::push_committed_context(
            self.current_engine_addr(),
            new_prefix_slice,
        );
        self.fed_left_ctx_signature = new_prefix_slice.to_string();
        *incoming_chunk = rest.iter().collect();
        true
    }

    /// Phase 2 邊界仲裁：在 `insert_direct_text("，")` 等直接標點插入前，
    /// 若 `engine` 恰好僅含單音節尾巴（如 `沒`）且符合命名／人物語境，立即還原為 `Amad`。
    fn try_arbitrate_engine_bare_split_before_direct_punct(&mut self, direct_text: &str) -> bool {
        if !direct_text
            .chars()
            .next()
            .is_some_and(Self::is_clause_boundary_punct)
        {
            return false;
        }
        let Some((p_start, p_len, t_len, full_raw)) = self.pending_split_awaiting_tail.clone()
        else {
            return false;
        };
        if t_len != 1
            || self.engine.is_latin_mode
            || self.engine.fsm.has_pending()
            || self.engine.fsm.syllables.len() != 1
            || self.engine.composed_sentence.chars().count() != 1
            || self.pending_cursor != p_start + p_len
        {
            return false;
        }
        let p_chars: Vec<char> = self.pending_compose.chars().collect();
        if p_start + p_len > p_chars.len() {
            return false;
        }
        let cur_prefix: String = p_chars[p_start..p_start + p_len].iter().collect();
        let expected_prefix: String = full_raw.chars().take(p_len).collect();
        if cur_prefix != expected_prefix {
            return false;
        }
        let Some(tail_ch) = self.engine.composed_sentence.chars().next() else {
            return false;
        };
        let left_byte = Self::char_to_byte_idx(&self.pending_compose, p_start);
        let left_ctx = &self.pending_compose[..left_byte];
        if !Self::should_arbitrate_split_to_latin_with_neural(
            &full_raw,
            left_ctx,
            tail_ch,
            "",
            direct_text,
            true,
            false,
        ) {
            return false;
        }

        self.pending_split_awaiting_tail = None;
        self.replace_pending_range(p_start, p_start + p_len, &full_raw, None, false);
        let new_end = p_start + full_raw.chars().count();
        self.pending_cursor = new_end;
        self.pending_homocode_spans
            .retain(|&(s, e, _)| !(s == p_start && e == new_end));
        self.pending_homocode_spans
            .push((p_start, new_end, full_raw.clone()));
        self.pending_homocode_spans.sort_by_key(|s| s.0);
        let new_prefix_slice =
            &self.pending_compose[..Self::char_to_byte_idx(&self.pending_compose, new_end)];
        ruhi::router::neural_reranker::clear_committed_context(self.current_engine_addr());
        ruhi::router::neural_reranker::push_committed_context(
            self.current_engine_addr(),
            new_prefix_slice,
        );
        self.fed_left_ctx_signature = new_prefix_slice.to_string();
        self.engine.reset_buffer();
        self.engine.last_committed_word = full_raw;
        true
    }

    pub fn paste_text(&mut self, raw_text: &str) -> RuhiSessionSnapshot {
        self.ensure_runtime_bindings();
        self.last_recompute_rescue = None;
        self.clear_live_hc();
        let normalized = raw_text.replace("\r\n", "\n").replace('\r', "\n");
        if normalized.is_empty() {
            return self.get_state();
        }
        self.consolidate_engine_to_pending();
        let insert_at = self
            .pending_selection_range()
            .map(|(s, _)| s)
            .unwrap_or_else(|| self.pending_cursor.min(self.pending_char_len()));
        self.splice_into_pending(&normalized);
        self.sync_pending_syllables_len();
        let (inferred_syls, inferred_segs) = self
            .engine
            .lexicon
            .infer_syllables_and_segments_for_text(&normalized);
        for (offset, syl_opt) in inferred_syls.into_iter().enumerate() {
            if let Some(bpm) = syl_opt {
                if let Some(slot) = self.pending_syllables.get_mut(insert_at + offset) {
                    *slot = Some(bpm);
                }
            }
        }
        for (s, e, w, b) in inferred_segs {
            if e > s {
                self.pending_segments.push((insert_at + s, insert_at + e, w, b));
            }
        }
        self.pending_segments.sort_by_key(|s| s.0);
        let resp = self.engine.build_response("paste_text", "");
        self.snapshot_from_response(&resp)
    }

    fn record_committed_if_tail_missing(&mut self, committed_text: &str) {
        let clean: String = committed_text
            .chars()
            .filter(|&c| !c.is_control() && c != '\t')
            .collect();
        if clean.is_empty() {
            return;
        }
        let tail_cnt = clean.chars().count().min(48);
        let tail: String = clean
            .chars()
            .skip(clean.chars().count() - tail_cnt)
            .collect();
        let eng_id = self.current_engine_addr();
        let already_recorded = ruhi::router::neural_reranker::get_committed_context(eng_id)
            .is_some_and(|ex| ex.ends_with(&tail));
        if !already_recorded {
            self.engine.record_committed(committed_text);
        }
    }

    pub fn flush_pending_text(&mut self) -> String {
        self.consolidate_engine_to_pending();
        let combined = self.take_all_combined("");
        self.record_committed_if_tail_missing(&combined);
        self.engine.flush_user_cache_lm();
        self.engine.flush_user_variant_prefs();
        self.engine.flush_user_western_prefs();
        combined
    }

    pub fn toggle_mode(&mut self) -> RuhiSessionSnapshot {
        self.ensure_runtime_bindings();
        self.last_recompute_rescue = None;
        self.clear_live_hc();
        self.consolidate_engine_to_pending();
        let _ = self.engine.toggle_last_two_keyboard_modes();
        if RuhiEngine::normalize_keyboard_mode(&self.engine.keyboard_mode) == "auto"
            && self.auto_prefer_standard
        {
            self.engine.set_auto_prefer_standard(true);
        }
        let resp = self.engine.build_response("switch_keyboard_mode", "");
        self.snapshot_from_response(&resp)
    }

    pub fn cycle_mode(&mut self, forward: bool) -> RuhiSessionSnapshot {
        self.ensure_runtime_bindings();
        self.last_recompute_rescue = None;
        self.clear_live_hc();
        self.consolidate_engine_to_pending();
        let _ = self.engine.cycle_keyboard_mode_step(forward);
        let resp = self.engine.build_response("cycle_mode", "");
        self.snapshot_from_response(&resp)
    }

    pub fn set_keyboard_mode(&mut self, mode: &str) -> RuhiSessionSnapshot {
        self.ensure_runtime_bindings();
        self.clear_live_hc();
        let raw_low = mode.trim().to_ascii_lowercase();
        if matches!(raw_low.as_str(), "korean_2set" | "dubeolsik" | "2set" | "ko_2set") {
            self.korean_dubeolsik_enabled = true;
            self.engine.korean.set_dubeolsik_mode(true);
        } else if matches!(raw_low.as_str(), "korean_rr" | "romaja") {
            self.korean_dubeolsik_enabled = false;
            self.engine.korean.set_dubeolsik_mode(false);
        }
        let target = RuhiEngine::normalize_keyboard_mode(mode);
        let cur_norm = RuhiEngine::normalize_keyboard_mode(&self.engine.keyboard_mode);
        if self.has_explicit_enabled_modes {
            if !target.is_empty() && cur_norm != target {
                self.consolidate_engine_to_pending();
                self.engine.set_keyboard_mode(&target);
            }
        } else if target == "english" {
            let cn_partner =
                if matches!(cur_norm.as_str(), "auto" | "hsu" | "standard" | "et26" | "pinyin") {
                    cur_norm.clone()
                } else {
                    normalize_android_chinese_mode(&self.engine.last_keyboard_mode)
                };
            if cur_norm != "english" {
                self.consolidate_engine_to_pending();
            }
            self.engine
                .set_enabled_keyboard_modes(vec![cn_partner.clone(), "english".to_string()]);
            if cur_norm != "english" {
                self.engine.set_keyboard_mode("english");
            }
            self.engine.last_keyboard_mode = cn_partner;
        } else {
            let target_cn = normalize_android_chinese_mode(&target);
            if cur_norm != target_cn {
                self.consolidate_engine_to_pending();
            }
            self.engine
                .set_enabled_keyboard_modes(vec![target_cn.clone(), "english".to_string()]);
            if cur_norm != target_cn {
                self.engine.set_keyboard_mode(&target_cn);
            }
            self.engine.last_keyboard_mode = "english".to_string();
        }
        if RuhiEngine::normalize_keyboard_mode(&self.engine.keyboard_mode) == "auto"
            && self.auto_prefer_standard
        {
            self.engine.set_auto_prefer_standard(true);
        }
        let resp = self.engine.build_response("switch_keyboard_mode", "");
        self.snapshot_from_response(&resp)
    }

    pub fn insert_direct_text(&mut self, text: &str) -> RuhiSessionSnapshot {
        if text.is_empty() {
            return self.get_state();
        }
        self.clear_live_hc();
        if !self.has_buffer() {
            let resp = self.engine.build_response("commit_direct", text);
            return self.snapshot_from_response(&resp);
        }
        self.try_arbitrate_engine_bare_split_before_direct_punct(text);
        self.consolidate_engine_to_pending();
        let (action, committed) = self.apply_punctuation_commit_policy(text);
        let resp = self.engine.build_response(&action, &committed);
        self.snapshot_from_response(&resp)
    }

    pub fn toggle_fullwidth(&mut self) -> RuhiSessionSnapshot {
        self.engine.fullwidth_mode = !self.engine.fullwidth_mode;
        let resp = self.engine.build_response("toggle_fullwidth_mode", "");
        self.snapshot_from_response(&resp)
    }

    pub fn select_candidate(&mut self, index: usize) -> RuhiSessionSnapshot {
        self.ensure_runtime_bindings();
        if self.pending_cand_active && !self.pending_cand_list.is_empty() {
            if self.apply_pending_candidate(index) {
                let resp = self.engine.build_response("update_candidate", "");
                return self.snapshot_from_response(&resp);
            }
            let resp = self.engine.build_response("none", "");
            return self.snapshot_from_response(&resp);
        }
        if self.engine.mode == EngineMode::Normal
            && !self.engine.inline_longkan_active
            && self.live_hc_active
            && index < self.live_hc_candidates.len()
        {
            let target_word = self.live_hc_candidates[index].clone();
            self.clear_live_hc();
            let up_resp = self.engine.open_up_arrow_candidates();
            if !up_resp.candidates.is_empty() {
                let resolved_idx = up_resp
                    .candidates
                    .iter()
                    .position(|w| w == &target_word)
                    .unwrap_or(index)
                    .min(up_resp.candidates.len() - 1);
                if self.engine.select_candidate(resolved_idx).is_some() {
                    self.engine.mode = EngineMode::Normal;
                    self.engine.current_candidates.clear();
                    let resp = self.engine.build_response("update_candidate", "");
                    return self.snapshot_from_response(&resp);
                }
            }
            let resp = self.engine.build_response("none", "");
            return self.snapshot_from_response(&resp);
        }
        if self.engine.inline_longkan_active
            || matches!(
                self.engine.mode,
                EngineMode::QuickNum
                    | EngineMode::TemplateSelect
                    | EngineMode::LexiconSwitch
                    | EngineMode::SymbolTree
            )
        {
            if index < self.engine.current_candidates.len() {
                self.engine.candidate_cycle_idx = index;
                let resp = self.engine.process_key('\n');
                return self.finalize_engine_response(resp, false);
            }
            let resp = self.engine.build_response("none", "");
            return self.snapshot_from_response(&resp);
        }

        if self.engine.select_candidate(index).is_some() {
            self.engine.mode = EngineMode::Normal;
            let resp = self.engine.build_response("update_candidate", "");
            self.snapshot_from_response(&resp)
        } else {
            let resp = self.engine.build_response("none", "");
            self.snapshot_from_response(&resp)
        }
    }

    pub fn commit_all(&mut self) -> RuhiSessionSnapshot {
        self.last_status_message.clear();
        self.clear_live_hc();
        self.repair_cross_ascii_circumfix_zai();
        let committed = self.flush_pending_text();
        let action = if committed.is_empty() {
            "none"
        } else {
            "commit_enter"
        };
        let resp = self.engine.build_response(action, &committed);
        self.snapshot_from_response(&resp)
    }

    pub fn reset(&mut self) -> RuhiSessionSnapshot {
        self.last_status_message.clear();
        self.pending_compose.clear();
        self.pending_cursor = 0;
        self.pending_segments.clear();
        self.pending_syllables.clear();
        self.pending_sel_anchor = None;
        self.pending_pinned.clear();
        self.pending_manual_cuts.clear();
        self.last_raw_ascii = None;
        self.pending_homocode_spans.clear();
        self.pending_split_awaiting_tail = None;
        self.last_oov_latin_space_span = None;
        self.last_western_autocorrect = None;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.q_press_count = 0;
        self.q_last_char_idx = None;
        self.clear_pending_candidates();
        self.clear_live_hc();
        self.fed_left_ctx_signature.clear();
        self.last_recompute_rescue = None;
        self.engine.flush_user_cache_lm();
        self.engine.flush_user_variant_prefs();
        self.engine.flush_user_western_prefs();
        self.engine.reset_buffer();
        self.engine.record_committed("\n\n");
        self.engine.last_committed_word.clear();
        self.engine.active_geo_context.clear();
        ruhi::router::neural_reranker::clear_committed_context(self.current_engine_addr());
        let resp = self.engine.build_response("reset", "");
        self.snapshot_from_response(&resp)
    }

    pub fn get_state(&self) -> RuhiSessionSnapshot {
        let resp = self.engine.build_response("state", "");
        self.snapshot_from_response(&resp)
    }

    pub fn set_cursor_position(&mut self, char_pos: usize) -> RuhiSessionSnapshot {
        self.clear_live_hc();
        if self.is_popup_candidate_modal_active() {
            self.clear_pending_candidates();
            self.engine.mode = EngineMode::Normal;
            self.engine.candidate_target_range = None;
            self.engine.candidate_cycle_idx = 0;
        }
        self.pending_sel_anchor = None;
        self.consolidate_engine_to_pending();
        self.pending_cursor = char_pos.min(self.pending_char_len());
        let resp = self.engine.build_response("set_cursor_pending", "");
        self.snapshot_from_response(&resp)
    }

    fn snapshot_from_response(&self, resp: &EngineResponse) -> RuhiSessionSnapshot {
        let kb_norm = RuhiEngine::normalize_keyboard_mode(&self.engine.keyboard_mode);
        let badge = self.engine.get_keyboard_mode_badge().to_string();
        let clamped_pending_cur = self.pending_cursor.min(self.pending_char_len());
        let (sel_start, sel_end) = if self.pending_cand_active && !self.pending_cand_list.is_empty() {
            (self.pending_cand_range.0 as i32, self.pending_cand_range.1 as i32)
        } else {
            match self.engine.get_selection_range() {
                Some((s, e)) => {
                    let s_i32 = s as i32;
                    let e_i32 = e as i32;
                    if s_i32 >= 0 && e_i32 > s_i32 {
                        let offset = clamped_pending_cur as i32;
                        (s_i32 + offset, e_i32 + offset)
                    } else {
                        (s_i32, e_i32)
                    }
                }
                None => match self.pending_selection_range() {
                    Some((s, e)) => (s as i32, e as i32),
                    None => (-1, -1),
                },
            }
        };

        let pending_cand_on = self.pending_cand_active && !self.pending_cand_list.is_empty();
        let live_hc_on = !pending_cand_on
            && self.engine.mode == EngineMode::Normal
            && !self.engine.inline_longkan_active
            && self.live_hc_active
            && !self.live_hc_candidates.is_empty();
        let show_candidates = pending_cand_on
            || live_hc_on
            || ((self.engine.mode != EngineMode::Normal
                || self.engine.inline_longkan_active
                || resp.action == "cycle_candidate")
                && !resp.candidates.is_empty());

        let ui_mode = if pending_cand_on {
            "candidates".to_string()
        } else {
            resp.mode.clone()
        };

        let quick_select_active = if pending_cand_on {
            true
        } else {
            match self.engine.mode {
                EngineMode::CandidatePopup
                | EngineMode::QuickNum
                | EngineMode::LexiconSwitch
                | EngineMode::SymbolTree => !resp.candidates.is_empty(),
                EngineMode::TemplateSelect => {
                    self.engine.template_cand_selecting && !resp.candidates.is_empty()
                }
                EngineMode::Normal => {
                    self.engine.inline_longkan_active
                        && self.engine.inline_cand_selecting
                        && !resp.candidates.is_empty()
                }
            }
        };

        let candidates = if pending_cand_on {
            self.pending_cand_list.clone()
        } else if live_hc_on {
            self.live_hc_candidates.clone()
        } else if show_candidates {
            resp.candidates.clone()
        } else {
            Vec::new()
        };
        let candidate_idx = if pending_cand_on {
            self.pending_cand_idx
        } else if live_hc_on {
            self.live_hc_idx
                .min(self.live_hc_candidates.len().saturating_sub(1))
        } else {
            resp.candidate_idx
        };

        let split_byte = Self::char_to_byte_idx(&self.pending_compose, clamped_pending_cur);
        let (left_p, right_p) = self.pending_compose.split_at(split_byte);
        let composed = format!("{}{}{}", left_p, resp.composed, right_p);
        let cursor_pos = clamped_pending_cur + resp.cursor_pos;

        RuhiSessionSnapshot {
            action: resp.action.clone(),
            ui_mode,
            keyboard_mode: kb_norm,
            mode_badge: badge,
            fullwidth_mode: self.engine.fullwidth_mode,
            has_buffer: self.has_buffer(),
            show_candidates,
            quick_select_active,
            quick_key_mode: self.effective_quick_key_mode_str(),
            preedit: resp.preedit.clone(),
            composed,
            cursor_pos,
            selection_start: sel_start,
            selection_end: sel_end,
            candidates,
            candidate_idx,
            page_size: self.engine.candidate_page_size(),
            committed_chunk: resp.committed_chunk.clone(),
            insert_mode: self.insert_mode,
            status_message: self.last_status_message.clone(),
        }
    }
    /// 直接設定跨句前文（供 macOS IMK 等宿主端同步游標前文字以支援跨句語意消歧）
    pub fn set_surrounding_prefix(&mut self, prefix: &str) -> RuhiSessionSnapshot {
        self.engine.set_surrounding_context(prefix);
        self.get_state()
    }
}

impl Drop for RuhiSession {
    fn drop(&mut self) {
        self.engine.flush_user_cache_lm();
        self.engine.flush_user_variant_prefs();
        self.engine.flush_user_western_prefs();
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Mutex, MutexGuard, OnceLock};

    static TEST_TMP_SEQ: AtomicUsize = AtomicUsize::new(1);
    static RUNTIME_CFG_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

    pub(crate) fn lock_test_runtime() -> MutexGuard<'static, ()> {
        RUNTIME_CFG_LOCK
            .get_or_init(|| Mutex::new(()))
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn repo_data_dir() -> Option<String> {
        let candidates = [
            PathBuf::from("../ruhi_lexicon/data"),
            PathBuf::from("ruhi_lexicon/data"),
            PathBuf::from("../data"),
            PathBuf::from("data"),
        ];
        for c in candidates {
            if (c.join("lexicon_core.bin").exists() || c.join("lexicon_core.tsv").exists())
                && c.join("lexicon_english.tsv").exists()
            {
                return Some(c.to_string_lossy().to_string());
            }
        }
        None
    }

    pub(crate) fn new_temp_user_dir(tag: &str) -> PathBuf {
        let seq = TEST_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "ruhi_session_{}_{}_{}",
            tag,
            std::process::id(),
            seq
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp test dir");
        dir
    }

    fn isolate_session_user_dir(sess: &mut RuhiSession, user_dir: &Path) {
        sess.user_data_dir = user_dir.to_string_lossy().to_string();
        sess.engine.data_dir = Some(sess.user_data_dir.clone());
        sess.engine
            .bind_user_cache_lm_path(&user_dir.join("user_cache_lm.tsv"));
        sess.engine
            .bind_user_variant_prefs_path(&user_dir.join("variant_prefs.json"));
        sess.engine
            .bind_user_sem_profile_path(&user_dir.join("user_sem_profile.rsem"));
        sess.engine
            .bind_user_western_prefs_path(&user_dir.join("user_western_prefs.json"));
        sess.bound_runtime_engine_key = sess.current_engine_addr();
    }

    fn make_session() -> RuhiSession {
        let dir = repo_data_dir().expect("repo ruhi_lexicon/data directory must exist for tests");
        let tmp_dir = new_temp_user_dir("shared");
        let mut sess = RuhiSession::new(&dir, RuhiSessionConfig::default());
        isolate_session_user_dir(&mut sess, &tmp_dir);
        sess
    }

    fn type_chars(sess: &mut RuhiSession, s: &str) -> RuhiSessionSnapshot {
        let mut last = sess.get_state();
        for ch in s.chars() {
            let key = match ch {
                ' ' => "Space".to_string(),
                '\n' => "Enter".to_string(),
                _ => ch.to_string(),
            };
            last = sess.process_key_str(&key);
        }
        last
    }

    #[test]
    fn test_hsu_sentence_decoding_and_commit() {
        let _guard = lock_test_runtime();
        let mut sess = make_session();
        assert_eq!(sess.get_state().keyboard_mode, "hsu");
        assert_eq!(sess.get_state().mode_badge, "許");

        // 許氏輸入：「如喜」(r x d = ㄖㄨˊ, x e f = ㄒㄧˇ) 與「輸入」(c x = ㄕㄨ, r x j = ㄖㄨˋ)
        let s1 = type_chars(&mut sess, "cxrxj");
        assert!(s1.has_buffer);
        assert_eq!(s1.composed, "輸入");
        assert!(!s1.show_candidates, "一般打字狀態下不展開候選視窗列");

        let committed = sess.process_key_str("Enter");
        assert_eq!(committed.committed_chunk, "輸入");
        assert!(!committed.has_buffer);
    }

    #[test]
    fn test_hsu_single_char_candidate_popup_escape_and_asdf_select() {
        let _guard = lock_test_runtime();
        let mut sess = make_session();
        // 打「ㄕˋ」(許氏 c j)
        let s1 = type_chars(&mut sess, "cj");
        assert!(s1.has_buffer);
        let orig_len = s1.composed.chars().count();
        assert_eq!(orig_len, 1);

        // 按 Down 開啟單字候選窗
        let pop = sess.process_key_str("Down");
        assert_eq!(pop.ui_mode, "candidates");
        assert!(pop.show_candidates);
        assert!(pop.quick_select_active);
        assert_eq!(pop.quick_key_mode, "asdf");
        assert!(pop.candidates.len() >= 2);
        let second_cand = pop.candidates[1].clone();

        // 按 Escape 僅關閉候選窗，絕不清空整句
        let esc = sess.process_key_str("Escape");
        assert_eq!(esc.ui_mode, "normal");
        assert!(!esc.show_candidates);
        assert!(esc.has_buffer);
        assert_eq!(esc.composed.chars().count(), 1);

        // 再度按 Down 開啟候選窗並按 's'（asdf 第 2 項）直接選取
        let pop2 = sess.process_key_str("Down");
        assert_eq!(pop2.ui_mode, "candidates");
        let picked = sess.process_key_str("s");
        assert_eq!(picked.ui_mode, "normal");
        assert!(!picked.show_candidates);
        assert_eq!(picked.composed, second_cand);

        // 也支援在候選窗按 Space 確認高亮項
        let pop3 = sess.process_key_str("Down");
        assert_eq!(pop3.ui_mode, "candidates");
        let _nav = sess.process_key_str("Down");
        let confirmed = sess.process_key_str("Space");
        assert_eq!(confirmed.ui_mode, "normal");
        assert!(!confirmed.show_candidates);
    }

    #[test]
    fn test_mode_toggle_flushes_pending_composition_without_loss() {
        let _guard = lock_test_runtime();
        let mut sess = make_session();
        // 測試有已成字＋未完成音節時切換中／歐，保留於輸入座 (pending_compose) 不提前送出
        let s1 = type_chars(&mut sess, "cxr"); // 「輸」＋未結算之 ㄖ
        assert!(s1.has_buffer);

        let toggled = sess.toggle_mode();
        assert_eq!(toggled.keyboard_mode, "english");
        assert_eq!(toggled.mode_badge, "歐");
        assert!(toggled.has_buffer);
        assert_eq!(toggled.committed_chunk, "", "切換時應留在輸入座，不應提前上屏");
        assert!(!toggled.composed.is_empty(), "切換時必須保留已組文字");
        let chinese_prefix = toggled.composed.clone();

        // 接著切換至歐文模式輸入單字與空白，確認仍留在輸入座並可一併送出
        let en = type_chars(&mut sess, " world ");
        assert!(en.has_buffer);
        assert_eq!(en.committed_chunk, "");
        assert_eq!(en.composed, format!("{} world ", chinese_prefix));

        let committed = sess.commit_all();
        assert_eq!(committed.committed_chunk, format!("{} world ", chinese_prefix));
        assert!(!committed.has_buffer);

        let back = sess.toggle_mode();
        assert_eq!(back.keyboard_mode, "hsu");
        assert_eq!(back.mode_badge, "許");
    }

    #[test]
    fn test_punctuation_commit_modes_and_shift_enter() {
        let _guard = lock_test_runtime();
        let mut sess = make_session();

        // 1. 預設 Mode "C"：逗號與句號皆保留於輸入座，並支援 Shift+Enter 多行與遊標編輯
        let c1 = type_chars(&mut sess, "cxrxj,");
        assert_eq!(c1.composed, "輸入，");
        assert_eq!(c1.committed_chunk, "");
        assert!(c1.has_buffer);

        let c2 = type_chars(&mut sess, "cxrxj.");
        assert_eq!(c2.composed, "輸入，輸入。");
        assert_eq!(c2.committed_chunk, "");
        assert!(c2.has_buffer);

        let nl = sess.process_key_str("Shift+Enter");
        assert_eq!(nl.action, "newline_in_desk");
        assert_eq!(nl.composed, "輸入，輸入。\n");
        assert_eq!(nl.committed_chunk, "");
        assert!(nl.has_buffer);
        assert_eq!(nl.cursor_pos, 7);

        // 游標左移兩次至「輸|入。\n」後再右移一次至「輸入|。\n」，退格刪除「入」
        let l1 = sess.process_key_str("Left");
        assert_eq!(l1.cursor_pos, 6);
        let l2 = sess.process_key_str("Left");
        assert_eq!(l2.cursor_pos, 5);
        let l3 = sess.process_key_str("Left");
        assert_eq!(l3.cursor_pos, 4);
        let r1 = sess.process_key_str("Right");
        assert_eq!(r1.cursor_pos, 5);
        let bs = sess.process_key_str("BackSpace");
        assert_eq!(bs.composed, "輸入，輸。\n");
        assert_eq!(bs.cursor_pos, 4);

        let committed_c = sess.process_key_str("Enter");
        assert_eq!(committed_c.committed_chunk, "輸入，輸。\n");
        assert!(!committed_c.has_buffer);

        // 2. Mode "B"：逗號留於輸入座，句尾標點（。？！；…）觸發送出
        let mut cfg_b = RuhiSessionConfig::default();
        cfg_b.punctuation_commit_mode = "B".to_string();
        sess.apply_config(cfg_b);

        let b1 = type_chars(&mut sess, "cxrxj,");
        assert_eq!(b1.composed, "輸入，");
        assert_eq!(b1.committed_chunk, "");
        assert!(b1.has_buffer);

        let b2 = type_chars(&mut sess, "cxrxj.");
        assert_eq!(b2.committed_chunk, "輸入，輸入。");
        assert!(!b2.has_buffer);

        // 3. Mode "A"：任何標點皆立即送出
        let mut cfg_a = RuhiSessionConfig::default();
        cfg_a.punctuation_commit_mode = "A".to_string();
        sess.apply_config(cfg_a);

        let a1 = type_chars(&mut sess, "cxrxj,");
        assert_eq!(a1.committed_chunk, "輸入，");
        assert!(!a1.has_buffer);
    }

    #[test]
    fn test_english_autocorrect_rollback_and_tab_completion() {
        let _guard = lock_test_runtime();
        let mut sess = make_session();
        sess.toggle_mode();
        assert_eq!(sess.get_state().keyboard_mode, "english");

        // 1. 空白非破壞性勘誤 teh -> the ，按一次 BackSpace 還原 teh
        let ac = type_chars(&mut sess, "teh ");
        assert_eq!(ac.composed, "the ");
        let rb = sess.process_key_str("BackSpace");
        assert_eq!(rb.composed, "teh");
        sess.reset();

        // 2. 子句語境 Tab 補全：Where are you g + Tab -> going 居前並支援 asdf 快選
        let _ = type_chars(&mut sess, "Where are you g");
        let tab = sess.process_key_str("Tab");
        assert_eq!(tab.ui_mode, "candidates");
        assert!(tab.show_candidates);
        assert!(tab.candidates.iter().any(|c| c == "going"));
        assert_eq!(tab.quick_key_mode, "asdf", "歐文候選窗應統一保留許氏 asdfghjkl 習慣");

        // 若選擇的是 candidate[0] 並確認，能完成替換
        let going_idx = tab.candidates.iter().position(|c| c == "going").unwrap();
        let chosen = sess.select_candidate(going_idx);
        assert_eq!(chosen.ui_mode, "normal");
        assert!(chosen.composed.ends_with("going"));
    }

    #[test]
    fn test_english_sa_am_sanskrit_pack_enabled_by_default() {
        let _guard = lock_test_runtime();
        let mut sess = make_session();
        sess.toggle_mode();

        let _ = type_chars(&mut sess, "ananda");
        let down = sess.process_key_str("Down");
        assert_eq!(down.ui_mode, "candidates");
        assert!(down.show_candidates);
        assert!(
            down.candidates.iter().any(|c| c.contains('a') && c != "ananda"),
            "預設啟用 sa_am 時，ananda 按下方向鍵應提供阿南達瑪迦變音候選：{:?}",
            down.candidates
        );

        // 按 'a'（asdf 第一候選）或 's'（第二候選）應直接選詞而非誤打字母
        let picked = sess.process_key_str("a");
        assert_eq!(picked.ui_mode, "normal");
        assert!(!picked.show_candidates);
        assert_eq!(picked.composed, down.candidates[0]);
    }

    #[test]
    fn test_quick_num_mode_and_commit() {
        let _guard = lock_test_runtime();
        let mut sess = make_session();
        let q1 = sess.process_key_str("~");
        // tilde_toggle_mode 預設為 "punct" 輸出全形波浪號；Mode C 預設留置輸入座至送出
        assert_eq!(q1.composed, "～");
        assert_eq!(q1.committed_chunk, "");
        assert_eq!(sess.commit_all().committed_chunk, "～");

        let mut cfg = RuhiSessionConfig::default();
        cfg.tilde_toggle_mode = "longkan".to_string();
        sess.apply_config(cfg);
        let _ = sess.process_key_str("~");
        let qn = sess.process_key_str("~");
        assert_eq!(qn.ui_mode, "quick_num");
        let typed = type_chars(&mut sess, "123");
        assert_eq!(typed.ui_mode, "quick_num");
        assert!(typed.candidates.iter().any(|c| c == "一百二十三"));
        let idx = typed.candidates.iter().position(|c| c == "一百二十三").unwrap();
        let res = sess.select_candidate(idx);
        assert_eq!(res.committed_chunk, "一百二十三");
    }

    #[test]
    fn test_android_config_defaults_backward_compat() {
        let cfg: AndroidConfig = serde_json::from_str("{}").expect("empty JSON must deserialize");
        assert!(cfg.variant_memory_enabled);
        assert_eq!(cfg.variant_preset, "general");
        assert_eq!(cfg.classical_mode, "auto");
        assert_eq!(cfg.initial_keyboard_mode, "hsu");
        assert_eq!(cfg.chinese_keyboard_mode, "hsu");
        assert_eq!(cfg.punctuation_commit_mode, "C");
        assert_eq!(cfg.user_data_dir, "");
        assert!(cfg.enabled_keyboard_modes.is_empty());
        assert_eq!(cfg.backtick_inline_mode, "user_abbrev");
        assert!(!cfg.mount_extensions);
        assert!(!cfg.enable_neural_reranker);
        assert_eq!(cfg.neural_reranker_lambda, 4.5);
        assert_eq!(cfg.neural_reranker_timeout_ms, 35);

        let partial: AndroidConfig = serde_json::from_str(
            r#"{"variant_memory_enabled":false,"variant_preset":"official_tw","classical_mode":"explicit"}"#,
        )
        .expect("partial JSON must deserialize");
        assert!(!partial.variant_memory_enabled);
        assert_eq!(partial.variant_preset, "official_tw");
        assert_eq!(partial.classical_mode, "explicit");
        assert_eq!(partial.candidate_quick_key, "auto");
    }

    #[test]
    fn test_variant_prefs_official_tw_persistence_and_disable() {
        let _guard = lock_test_runtime();
        let Some(data_dir) = repo_data_dir() else {
            return;
        };
        let tmp_dir = new_temp_user_dir("variant_prefs");
        let vp_path = tmp_dir.join("variant_prefs.json");

        // 1. official_tw 預設集：輸出「臺灣」與「臺北」
        {
            let mut cfg_tw = RuhiSessionConfig::default();
            cfg_tw.variant_preset = "official_tw".to_string();
            let mut sess_tw = RuhiSession::new(&data_dir, cfg_tw);
            isolate_session_user_dir(&mut sess_tw, &tmp_dir);

            let tw = type_chars(&mut sess_tw, "tidxm ");
            assert_eq!(tw.composed, "臺灣");
            sess_tw.reset();

            let tb = type_chars(&mut sess_tw, "tidbaf");
            assert_eq!(tb.composed, "臺北");
            sess_tw.reset();
        }

        // 2. general 預設集學習「台北 -> 臺北」並透過 flush_pending_text 持久化至 temp variant_prefs.json
        {
            let mut sess1 = RuhiSession::new(&data_dir, RuhiSessionConfig::default());
            isolate_session_user_dir(&mut sess1, &tmp_dir);

            let s1 = type_chars(&mut sess1, "xhfvujtidbaf");
            assert_eq!(s1.composed, "我去台北");

            // 移至「台」字前（游標在字前：cursor_pos=2 對應索引 2「台」）開啟候選窗改選「臺」，再透過 commit_all -> flush_pending_text 送出寫盤
            let _ = sess1.process_key_str("Left");
            let _ = sess1.process_key_str("Left");
            let pop = sess1.process_key_str("Down");
            assert!(pop.show_candidates);
            let tai_idx = pop
                .candidates
                .iter()
                .position(|c| c == "臺")
                .expect("candidates for 台 must include 臺");
            let picked = sess1.select_candidate(tai_idx);
            assert_eq!(picked.composed, "我去臺北");

            let committed = sess1.commit_all();
            assert_eq!(committed.committed_chunk, "我去臺北");
            assert!(
                vp_path.is_file(),
                "variant_prefs.json must be persisted in temp user dir"
            );
        }

        // 3. 重新建立 session 載入同一 temp variant_prefs.json，確認「我去臺北」記憶生效
        {
            let mut sess2 = RuhiSession::new(&data_dir, RuhiSessionConfig::default());
            isolate_session_user_dir(&mut sess2, &tmp_dir);
            let reloaded = type_chars(&mut sess2, "xhfvujtidbaf");
            assert_eq!(reloaded.composed, "我去臺北");
            sess2.reset();

            // 4. 關閉 variant_memory_enabled 後，不再套用「臺北」記憶覆寫
            let mut cfg_off = RuhiSessionConfig::default();
            cfg_off.variant_memory_enabled = false;
            sess2.apply_config(cfg_off);
            let disabled = type_chars(&mut sess2, "xhfvujtidbaf");
            assert_eq!(disabled.composed, "我去台北");

            // 5. enable_recent_cache 預設為 true；設為 false 時停用 cache_lm / topic_cache
            assert!(RuhiSessionConfig::default().enable_recent_cache);
            let parsed: RuhiSessionConfig =
                serde_json::from_str(r#"{"enable_recent_cache":false}"#).unwrap();
            assert!(!parsed.enable_recent_cache);
            sess2.apply_config(parsed);
            assert!(!sess2.engine.is_recent_cache_enabled());
        }

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_standard_daikien_and_et26_input_through_session() {
        let _guard = lock_test_runtime();
        let Some(data_dir) = repo_data_dir() else {
            return;
        };
        let tmp_dir = new_temp_user_dir("std_et26");

        // 1. 標準大千（別名 daikien）：su3cl3 -> 「你好」
        let mut cfg_std = RuhiSessionConfig::default();
        cfg_std.chinese_keyboard_mode = "daikien".to_string();
        let mut sess_std = RuhiSession::new(&data_dir, cfg_std);
        isolate_session_user_dir(&mut sess_std, &tmp_dir);
        assert_eq!(sess_std.get_state().keyboard_mode, "standard");
        assert_eq!(sess_std.get_state().mode_badge, "注");

        let std_typed = type_chars(&mut sess_std, "su3cl3");
        assert_eq!(std_typed.composed, "你好");
        let std_committed = sess_std.commit_all();
        assert_eq!(std_committed.committed_chunk, "你好");

        // 2. 倚天 26 鍵（別名 eten26）：nedhzd -> 「你好」
        let mut cfg_et = RuhiSessionConfig::default();
        cfg_et.chinese_keyboard_mode = "eten26".to_string();
        let mut sess_et = RuhiSession::new(&data_dir, cfg_et);
        isolate_session_user_dir(&mut sess_et, &tmp_dir);
        assert_eq!(sess_et.get_state().keyboard_mode, "et26");
        assert_eq!(sess_et.get_state().mode_badge, "倚");

        let et_typed = type_chars(&mut sess_et, "nedhzd");
        assert_eq!(et_typed.composed, "你好");
        let et_committed = sess_et.commit_all();
        assert_eq!(et_committed.committed_chunk, "你好");

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_set_keyboard_mode_preserves_pending_and_updates_english_partner() {
        let _guard = lock_test_runtime();
        let mut sess = make_session();

        // 在標準大千輸入「你」（su3）後切換為許氏雙拼，pending_compose 應保留「你」
        let sw1 = sess.set_keyboard_mode("standard");
        assert_eq!(sw1.keyboard_mode, "standard");
        assert_eq!(sw1.mode_badge, "注");
        let typed_std = type_chars(&mut sess, "su3");
        assert_eq!(typed_std.composed, "你");

        let sw2 = sess.set_keyboard_mode("hsu");
        assert_eq!(sw2.keyboard_mode, "hsu");
        assert_eq!(sw2.mode_badge, "許");
        assert!(sw2.has_buffer);
        assert_eq!(sw2.composed, "你");
        assert_eq!(sw2.committed_chunk, "");

        // 切換至歐文再切回，應回到最後啟用的中文方案（hsu）
        let en = sess.toggle_mode();
        assert_eq!(en.keyboard_mode, "english");
        assert_eq!(en.mode_badge, "歐");
        assert_eq!(en.composed, "你");

        let back = sess.toggle_mode();
        assert_eq!(back.keyboard_mode, "hsu");
        assert_eq!(back.mode_badge, "許");
        assert_eq!(back.composed, "你");

        // 切至 standard 後對切歐文，再對切應回到 standard
        let sw3 = sess.set_keyboard_mode("standard");
        assert_eq!(sw3.keyboard_mode, "standard");
        let en2 = sess.toggle_mode();
        assert_eq!(en2.keyboard_mode, "english");
        let back_std = sess.toggle_mode();
        assert_eq!(back_std.keyboard_mode, "standard");
        assert_eq!(back_std.mode_badge, "注");
        assert_eq!(back_std.composed, "你");
    }

    #[test]
    fn test_insert_direct_text_respects_punctuation_commit_modes_and_empty_buffer() {
        let _guard = lock_test_runtime();
        let mut sess = make_session();

        // 1. 無緩衝區時直接輸出，action 為 "commit_direct"
        let direct = sess.insert_direct_text("，");
        assert_eq!(direct.action, "commit_direct");
        assert_eq!(direct.committed_chunk, "，");
        assert!(!direct.has_buffer);

        // 2. Mode C（預設）：逗號與句號皆保留於輸入座
        let _ = type_chars(&mut sess, "cxrxj");
        let c_comma = sess.insert_direct_text("，");
        assert_eq!(c_comma.action, "keep_punctuation_in_desk");
        assert_eq!(c_comma.composed, "輸入，");
        assert_eq!(c_comma.committed_chunk, "");
        assert!(c_comma.has_buffer);

        let c_period = sess.insert_direct_text("。");
        assert_eq!(c_period.action, "keep_punctuation_in_desk");
        assert_eq!(c_period.composed, "輸入，。");
        assert_eq!(c_period.committed_chunk, "");
        let _ = sess.commit_all();

        // 3. Mode B：逗號留於輸入座，句號觸發整合送出
        let mut cfg_b = RuhiSessionConfig::default();
        cfg_b.punctuation_commit_mode = "B".to_string();
        sess.apply_config(cfg_b);

        let _ = type_chars(&mut sess, "cxrxj");
        let b_comma = sess.insert_direct_text("，");
        assert_eq!(b_comma.action, "keep_punctuation_in_desk");
        assert_eq!(b_comma.composed, "輸入，");
        assert_eq!(b_comma.committed_chunk, "");
        assert!(b_comma.has_buffer);

        let b_period = sess.insert_direct_text("。");
        assert_eq!(b_period.action, "commit_punctuation");
        assert_eq!(b_period.committed_chunk, "輸入，。");
        assert!(!b_period.has_buffer);

        // 4. Mode A：逗號亦立即送出
        let mut cfg_a = RuhiSessionConfig::default();
        cfg_a.punctuation_commit_mode = "A".to_string();
        sess.apply_config(cfg_a);

        let _ = type_chars(&mut sess, "cxrxj");
        let a_comma = sess.insert_direct_text("，");
        assert_eq!(a_comma.action, "commit_punctuation");
        assert_eq!(a_comma.committed_chunk, "輸入，");
        assert!(!a_comma.has_buffer);
    }

    #[test]
    fn test_home_and_end_work_with_active_engine_buffer() {
        let _guard = lock_test_runtime();
        let mut sess = make_session();

        let s1 = type_chars(&mut sess, "cxrxj");
        assert!(s1.has_buffer);
        assert_eq!(s1.composed, "輸入");
        assert_eq!(s1.committed_chunk, "");

        let home = sess.process_key_str("Home");
        assert_eq!(home.action, "cursor_home_pending");
        assert!(home.has_buffer);
        assert_eq!(home.composed, "輸入");
        assert_eq!(home.cursor_pos, 0);

        let end = sess.process_key_str("End");
        assert_eq!(end.action, "cursor_end_pending");
        assert!(end.has_buffer);
        assert_eq!(end.composed, "輸入");
        assert_eq!(end.cursor_pos, end.composed.chars().count());

        let s2 = type_chars(&mut sess, "cxrxj");
        assert!(s2.has_buffer);
        assert_eq!(s2.composed, "輸入輸入");

        let home2 = sess.process_key_str("Home");
        assert_eq!(home2.action, "cursor_home_pending");
        assert!(home2.has_buffer);
        assert_eq!(home2.composed, "輸入輸入");
        assert_eq!(home2.cursor_pos, 0);
    }

    #[test]
    fn test_set_cursor_position_inside_engine_and_pending() {
        let _guard = lock_test_runtime();
        let mut sess = make_session();

        // 1. 在輸入座緩衝區內移動游標，統一整合至 pending_compose（"set_cursor_pending"），
        //    並嚴格採「游標在字前」規則展開 Down 候選：pos=0("|輸入") -> 「輸」，pos=1("輸|入") -> 「入」
        let s1 = type_chars(&mut sess, "cxrxj");
        assert!(s1.has_buffer);
        assert_eq!(s1.composed, "輸入");
        assert!(s1.composed.chars().count() >= 2);

        let cur0 = sess.set_cursor_position(0);
        assert_eq!(cur0.action, "set_cursor_pending");
        assert!(cur0.has_buffer);
        assert_eq!(cur0.composed, "輸入");
        assert_eq!(cur0.cursor_pos, 0);

        let pop0 = sess.process_key_str("Down");
        assert_eq!(pop0.ui_mode, "candidates");
        assert!(pop0.show_candidates);
        assert!(
            pop0.candidates.iter().any(|c| c == "輸"),
            "游標移至位置 0（「輸」字前）展開候選應對應首字「輸」：{:?}",
            pop0.candidates
        );
        let _ = sess.process_key_str("Escape");

        let cur1 = sess.set_cursor_position(1);
        assert_eq!(cur1.action, "set_cursor_pending");
        assert_eq!(cur1.cursor_pos, 1);

        let pop1 = sess.process_key_str("Down");
        assert_eq!(pop1.ui_mode, "candidates");
        assert!(pop1.show_candidates);
        assert!(
            pop1.candidates.iter().any(|c| c == "入"),
            "游標移至位置 1（「入」字前）展開候選應對應次字「入」：{:?}",
            pop1.candidates
        );
        let _ = sess.commit_all();

        // 2. pending_compose + 活性引擎組字：在 Mode C 輸入「輸入，」後再打第二段詞彙「測試」（a g j c j），
        //    點擊前段游標位置 1 應整合並進入 "set_cursor_pending"，再按 BackSpace 精準刪除索引 0 之「輸」
        let s2 = type_chars(&mut sess, "cxrxj,agjcj");
        assert!(s2.has_buffer);
        assert_eq!(s2.composed, "輸入，測試");

        let cur_pending = sess.set_cursor_position(1);
        assert_eq!(cur_pending.action, "set_cursor_pending");
        assert!(cur_pending.has_buffer);
        assert_eq!(cur_pending.composed, "輸入，測試");
        assert_eq!(cur_pending.cursor_pos, 1);

        let bs = sess.process_key_str("BackSpace");
        assert_eq!(bs.composed, "入，測試");
        assert_eq!(bs.cursor_pos, 0);
    }

    #[test]
    fn test_two_char_headcode_and_recent_memory_via_up_arrow() {
        let _guard = lock_test_runtime();
        let tmp_dir = new_temp_user_dir("recent_hc");

        let mut sess = make_session();
        isolate_session_user_dir(&mut sess, &tmp_dir);
        let sw_std = sess.set_keyboard_mode("standard");
        assert_eq!(sw_std.keyboard_mode, "standard");

        // 1. 大千二字高頻詞頭碼：`s` `c`（ㄋㄏ）+ "Up" -> 「你好」
        let _ = type_chars(&mut sess, "sc");
        let up_nh = sess.process_key_str("Up");
        assert!(up_nh.show_candidates);
        assert!(
            up_nh.candidates.contains(&"你好".to_string()),
            "大千 `sc` + Up 應包含「你好」，實際：{:?}",
            up_nh.candidates
        );
        let nh_idx = up_nh.candidates.iter().position(|w| w == "你好").unwrap();
        let sel_nh = sess.select_candidate(nh_idx);
        assert_eq!(sel_nh.composed, "你好");
        let _ = sess.reset();

        // 2. 近期詞記憶：在 Mode C 輸入含「量子」（靜態權重 399 < 來自 612）與「人工智慧」（4 字詞）的句子後，
        //    下一句用大千 2 碼 `xy`（ㄌㄗ）與 4 碼 `be5c`（ㄖㄍㄓㄏ）+ Up 應立刻置頂剛打過的詞
        let _ = type_chars(&mut sess, "rup wu0 hk4g4xu;4y3bp6ej/ 54cjo4");
        let comma_snap = sess.insert_direct_text("，");
        assert_eq!(comma_snap.action, "keep_punctuation_in_desk");
        assert!(
            comma_snap.composed.ends_with("量子人工智慧，"),
            "先行輸入句應包含「量子人工智慧，」，實際：`{}`",
            comma_snap.composed
        );
        // 2a. 近期 2 字詞：大千 `xy`（ㄌㄗ）+ "Up" -> 「量子」置頂（擊敗靜態高權重「來自」612）
        let _ = type_chars(&mut sess, "xy");
        let up_lz = sess.process_key_str("Up");
        assert_eq!(
            up_lz.candidates.first().map(String::as_str),
            Some("量子"),
            "剛輸入「量子」後下一句大千頭碼 `xy` + Up 應置頂「量子」，實際：{:?}",
            up_lz.candidates
        );
        let sel_lz = sess.select_candidate(0);
        assert!(
            sel_lz.composed.ends_with("，量子"),
            "選取後應保留前段「...，」並接續「量子」，實際：`{}`",
            sel_lz.composed
        );
        let _ = sess.insert_direct_text("、");
        // 2b. 近期 4 字詞：大千 `be5c`（ㄖㄍㄓㄏ）+ "Up" -> 「人工智慧」置頂
        let _ = type_chars(&mut sess, "be5c");
        let up_ai = sess.process_key_str("Up");
        assert_eq!(
            up_ai.candidates.first().map(String::as_str),
            Some("人工智慧"),
            "剛輸入「人工智慧」後大千頭碼 `be5c` + Up 應置頂「人工智慧」，實際：{:?}",
            up_ai.candidates
        );
        let sel_ai = sess.select_candidate(0);
        assert!(
            sel_ai.composed.ends_with("，量子、人工智慧"),
            "選取後應完整保留「...，量子、人工智慧」，實際：`{}`",
            sel_ai.composed
        );
        let _ = sess.reset();

        // 3. 句中頭碼不覆蓋前文：大千輸入「我明天去」後接 `w1`（ㄊㄅ）+ "Up" 選「台北」
        let _ = type_chars(&mut sess, "ji3au/6wu0 fm4");
        let _ = type_chars(&mut sess, "w1");
        let up_tb = sess.process_key_str("Up");
        assert!(
            up_tb.candidates.contains(&"台北".to_string()),
            "句中接 `w1` + Up 應包含「台北」，實際：{:?}",
            up_tb.candidates
        );
        let tb_idx = up_tb.candidates.iter().position(|w| w == "台北").unwrap();
        let sel_tb = sess.select_candidate(tb_idx);
        assert_eq!(sel_tb.composed, "我明天去台北");

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_android_hsu_xcm_after_weishenme_and_standard_medial_headcode() {
        let _guard = lock_test_runtime();
        let tmp_dir = new_temp_user_dir("hsu_xcm_std_medial");
        let dir = repo_data_dir().expect("repo ruhi_lexicon/data directory must exist for tests");

        // (A) 模擬外接鍵盤（hsu, enable_mixed_english = false）
        let mut cfg = RuhiSessionConfig::default();
        cfg.enable_mixed_english = false;
        cfg.initial_keyboard_mode = "hsu".to_string();
        cfg.chinese_keyboard_mode = "hsu".to_string();
        let mut sess = RuhiSession::new(&dir, cfg);
        isolate_session_user_dir(&mut sess, &tmp_dir);
        sess.engine.enable_mixed_english = false;

        let s_wsm = type_chars(&mut sess, "xajcndms");
        assert_eq!(s_wsm.composed, "為什麼");

        // 直接同句輸入 `xcm` 再送 "Up"
        let s_xcm = type_chars(&mut sess, "xcm");
        assert_eq!(sess.engine.raw_ascii_buffer, "xajcndmsxcm");
        assert!(s_xcm.has_buffer);
        let up_inline = sess.process_key_str("Up");
        assert!(up_inline.show_candidates);
        assert_eq!(
            up_inline.candidates.first().map(String::as_str),
            Some("為什麼"),
            "外接許氏同句接 `xcm` + Up 首位應為「為什麼」，實際：{:?}",
            up_inline.candidates
        );
        let picked_inline = sess.select_candidate(0);
        assert_eq!(picked_inline.composed, "為什麼為什麼");

        // 按 Enter 送出後，再輸入 `xcm` + "Up" 首位亦為「為什麼」
        let committed = sess.process_key_str("Enter");
        assert_eq!(committed.committed_chunk, "為什麼為什麼");
        let _ = type_chars(&mut sess, "xcm");
        let up_after_enter = sess.process_key_str("Up");
        assert_eq!(
            up_after_enter.candidates.first().map(String::as_str),
            Some("為什麼"),
            "按 Enter 送出後再打 `xcm` + Up 首位應為「為什麼」，實際：{:?}",
            up_after_enter.candidates
        );
        let _ = sess.reset();

        // (B) 模擬螢幕鍵盤（standard, enable_mixed_english = false）
        let sw_std = sess.set_keyboard_mode("standard");
        assert_eq!(sw_std.keyboard_mode, "standard");
        sess.engine.enable_mixed_english = false;

        let s_std_wsm = type_chars(&mut sess, "jo4gp6ak7");
        assert_eq!(s_std_wsm.composed, "為什麼");
        let comma_snap = sess.insert_direct_text("，");
        assert_eq!(comma_snap.composed, "為什麼，");

        let _ = type_chars(&mut sess, "jga");
        assert_eq!(sess.engine.raw_ascii_buffer, "jga");
        let up_std = sess.process_key_str("Up");
        assert!(up_std.show_candidates);
        assert_eq!(
            up_std.candidates.first().map(String::as_str),
            Some("為什麼"),
            "標準大千接逗號後按 `jga` + Up 應展開「為什麼」，實際：{:?}",
            up_std.candidates
        );

        drop(sess);
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_desktop_multimode_cycle_and_set_mode() {
        let _guard = lock_test_runtime();
        let Some(data_dir) = repo_data_dir() else {
            return;
        };
        let tmp_dir = new_temp_user_dir("desktop_multimode");

        let mut cfg = RuhiSessionConfig::default();
        cfg.user_data_dir = tmp_dir.to_string_lossy().to_string();
        cfg.enabled_keyboard_modes = vec![
            "hsu".to_string(),
            "cangjie".to_string(),
            "japanese".to_string(),
            "hsu".to_string(), // 重複項應去重
        ];
        cfg.initial_keyboard_mode = "hsu".to_string();
        cfg.backtick_inline_mode = "AUX_IME".to_string();

        let mut sess = RuhiSession::new(&data_dir, cfg);
        assert_eq!(sess.engine.backtick_inline_mode, "aux_ime");
        assert_eq!(sess.get_state().keyboard_mode, "hsu");

        // 順向輪替：hsu -> cangjie -> japanese -> english -> hsu
        let m1 = sess.cycle_mode(true);
        assert_eq!(m1.action, "cycle_mode");
        assert_eq!(m1.keyboard_mode, "cangjie");

        let m2 = sess.cycle_mode(true);
        assert_eq!(m2.keyboard_mode, "japanese");

        let m3 = sess.cycle_mode(true);
        assert_eq!(m3.keyboard_mode, "english");

        let m4 = sess.cycle_mode(true);
        assert_eq!(m4.keyboard_mode, "hsu");

        // 逆向輪替：hsu -> english -> japanese
        let b1 = sess.cycle_mode(false);
        assert_eq!(b1.keyboard_mode, "english");
        let b2 = sess.cycle_mode(false);
        assert_eq!(b2.keyboard_mode, "japanese");

        // 顯式切入 cangjie 不應覆寫已啟用之多模式清單
        let s1 = sess.set_keyboard_mode("cangjie");
        assert_eq!(s1.keyboard_mode, "cangjie");
        let next_after_set = sess.cycle_mode(true);
        assert_eq!(next_after_set.keyboard_mode, "japanese");

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_user_data_dir_read_write_separation() {
        let _guard = lock_test_runtime();
        let Some(data_dir) = repo_data_dir() else {
            return;
        };
        let parent_dir = new_temp_user_dir("user_sep");
        let user_dir = parent_dir.join("nested_profile");
        assert!(!user_dir.exists());

        let mut cfg = RuhiSessionConfig::default();
        cfg.user_data_dir = user_dir.to_string_lossy().to_string();

        let mut sess = RuhiSession::new(&data_dir, cfg);
        assert!(user_dir.is_dir(), "user_data_dir 應自動建立目錄");

        let _ = type_chars(&mut sess, "xhfvujtidbaf");
        let _ = sess.process_key_str("Left");
        let _ = sess.process_key_str("Left");
        let pop = sess.process_key_str("Down");
        let tai_idx = pop
            .candidates
            .iter()
            .position(|c| c == "臺")
            .expect("candidates for 台 must include 臺");
        let _ = sess.select_candidate(tai_idx);
        let _ = sess.commit_all();

        assert!(
            user_dir.join("variant_prefs.json").is_file(),
            "variant_prefs.json 應寫入 user_data_dir 而非唯讀 data_dir"
        );

        drop(sess);
        let _ = std::fs::remove_dir_all(&parent_dir);
    }

    #[test]
    fn test_mount_extensions_from_user_dir() {
        let _guard = lock_test_runtime();
        let Some(data_dir) = repo_data_dir() else {
            return;
        };
        let user_dir = new_temp_user_dir("ext_mount");
        let ext_dir = user_dir.join("extensions").join("test-shape");
        std::fs::create_dir_all(&ext_dir).unwrap();
        std::fs::write(
            ext_dir.join("manifest.toml"),
            "id = \"test-shape\"\nname = \"測試形碼\"\nversion = \"0.1.0\"\nlanguage_code = \"zh-Hant\"\narchetype = \"code_table_shape\"\nkeymap = \"keymap.toml\"\nlexicon = \"lexicon.tsv\"\n[ui]\nindicator = \"測\"\ndisplay_name = \"測試形碼\"\n[fsm]\nmax_buffer_len = 16\ntab_prefix_completion = true\n",
        )
        .unwrap();
        std::fs::write(ext_dir.join("keymap.toml"), "[table]\n").unwrap();
        std::fs::write(
            ext_dir.join("lexicon.tsv"),
            "CODE\tCHAR\tWEIGHT\nru\t如\t80.0\n",
        )
        .unwrap();

        let mut cfg = RuhiSessionConfig::default();
        cfg.user_data_dir = user_dir.to_string_lossy().to_string();
        cfg.mount_extensions = true;

        let mut sess = RuhiSession::new(&data_dir, cfg);
        sess.ensure_extensions_mounted();
        let mounted = sess.engine.list_mounted_extensions();
        assert!(
            mounted.iter().any(|m| m.id == "test-shape"),
            "開啟 mount_extensions 後應自動掛載 user_data_dir/extensions 下之擴充包：{:?}",
            mounted.iter().map(|m| &m.id).collect::<Vec<_>>()
        );

        drop(sess);
        let _ = std::fs::remove_dir_all(&user_dir);
    }

    #[test]
    fn test_neural_reranker_sidecar_paths_config_backward_compat() {
        let _guard = lock_test_runtime();

        // 1. 既有 Android 精簡 JSON（省略 sidecar 路徑欄位）應能向下相容解析並預設為空字串
        let legacy_json = r#"{"chinese_keyboard_mode":"hsu","enable_neural_reranker":false}"#;
        let legacy_cfg: RuhiSessionConfig =
            serde_json::from_str(legacy_json).expect("legacy config JSON must deserialize");
        assert_eq!(legacy_cfg.neural_reranker_exe_path, "");
        assert_eq!(legacy_cfg.neural_reranker_model_path, "");
        assert!(!legacy_cfg.enable_neural_reranker);
        assert_eq!(legacy_cfg.chinese_keyboard_mode, "hsu");

        // 2. 指定 macOS .app 套件 sidecar 路徑時應正確解析並套用而不發生異常，且不影響 Android 預設行為
        let macos_json = r#"{
            "chinese_keyboard_mode": "standard",
            "neural_reranker_exe_path": " /Applications/RuhI.app/Contents/MacOS/ruhi_reranker ",
            "neural_reranker_model_path": "/Applications/RuhI.app/Contents/Resources/data/rlnm_zh_tw.bin"
        }"#;
        let macos_cfg: RuhiSessionConfig =
            serde_json::from_str(macos_json).expect("macos sidecar config JSON must deserialize");
        assert_eq!(
            macos_cfg.neural_reranker_exe_path,
            " /Applications/RuhI.app/Contents/MacOS/ruhi_reranker "
        );
        assert_eq!(
            macos_cfg.neural_reranker_model_path,
            "/Applications/RuhI.app/Contents/Resources/data/rlnm_zh_tw.bin"
        );
        assert_eq!(macos_cfg.chinese_keyboard_mode, "standard");

        if let Some(data_dir) = repo_data_dir() {
            let mut sess = RuhiSession::new(&data_dir, legacy_cfg);
            let tmp_dir = new_temp_user_dir("sidecar_cfg");
            isolate_session_user_dir(&mut sess, &tmp_dir);
            let snap = sess.apply_config(macos_cfg);
            assert_eq!(snap.keyboard_mode, "standard");
            assert!(!sess.neural_reranker_configured);
            drop(sess);
            let _ = std::fs::remove_dir_all(&tmp_dir);
            // 還原全域 sidecar 路徑狀態，避免干擾後續測試
            ruhi::router::neural_reranker::set_sidecar_paths(None, None);
        }
    }

    #[test]
    fn test_korean_dubeolsik_layout_config_and_mode_switch() {
        let _guard = lock_test_runtime();
        let Some(data_dir) = repo_data_dir() else {
            return;
        };
        let mut cfg = RuhiSessionConfig::default();
        cfg.initial_keyboard_mode = "korean".to_string();
        cfg.enabled_keyboard_modes = vec!["hsu".to_string(), "korean".to_string()];
        cfg.korean_layout = "dubeolsik".to_string();

        let mut sess = RuhiSession::new(&data_dir, cfg);
        let tmp_dir = new_temp_user_dir("kr_2set");
        isolate_session_user_dir(&mut sess, &tmp_dir);

        let mut snap = type_chars(&mut sess, "gksrnr");
        assert!(sess.engine.korean.is_dubeolsik_mode());
        assert_eq!(snap.preedit, "한국");
        assert!(sess.engine.korean.candidates.contains(&"韓國".to_string()));
        let down_snap = sess.process_key_str("Down");
        assert!(down_snap.candidates.contains(&"韓國".to_string()));
        let _ = sess.process_key_str("Escape");
        snap = sess.process_key_str("Return");
        assert_eq!(snap.composed, "");
        assert_eq!(snap.committed_chunk, "한국");

        // 切換至 hsu 再切回通用 korean 後，兩式旗標應保留
        sess.set_keyboard_mode("hsu");
        sess.set_keyboard_mode("korean");
        assert!(sess.engine.korean.is_dubeolsik_mode());

        // 若透過 apply_config 切換回 romaja，應回復羅馬字組字
        let mut rr_cfg = RuhiSessionConfig::default();
        rr_cfg.korean_layout = "romaja".to_string();
        sess.apply_config(rr_cfg);
        assert!(!sess.engine.korean.is_dubeolsik_mode());

        drop(sess);
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_bom_config_json_and_korean_dubeolsik_deserialization() {
        let _guard = lock_test_runtime();
        let Some(data_dir) = repo_data_dir() else {
            return;
        };
        let raw_with_bom = "\u{feff}{\"korean_layout\":\"dubeolsik\",\"initial_keyboard_mode\":\"korean\",\"enabled_keyboard_modes\":[\"hsu\",\"korean\"]}";
        let mut sess = RuhiSession::from_config_json(&data_dir, raw_with_bom);
        sess.ensure_runtime_bindings();
        assert!(sess.engine.korean.is_dubeolsik_mode());
        assert_eq!(sess.engine.keyboard_mode, "korean");
    }

    #[test]
    fn test_western_mode_tab_custom_abbrev_expansion_coreldraw() {
        let _guard = lock_test_runtime();
        let Some(data_dir) = repo_data_dir() else {
            return;
        };
        let tmp_dir = new_temp_user_dir("west_tab_cdr");
        std::fs::write(
            tmp_dir.join("user_dict.tsv"),
            "\u{feff}# user dict\nCorelDRAW\t\t880\tuser\tAndroid\tcdr\n",
        )
        .unwrap();

        let mut cfg = RuhiSessionConfig::default();
        cfg.initial_keyboard_mode = "english".to_string();
        cfg.enabled_keyboard_modes = vec!["hsu".to_string(), "english".to_string()];
        cfg.user_data_dir = tmp_dir.to_string_lossy().to_string();

        let mut sess = RuhiSession::new(&data_dir, cfg);
        let typed = type_chars(&mut sess, "cdr");
        assert_eq!(typed.keyboard_mode, "english");
        let tab_snap = sess.process_key_str("Tab");
        assert_eq!(
            tab_snap.candidates.first().map(String::as_str),
            Some("CorelDRAW"),
            "歐文模式輸入 cdr 按 Tab 應展開 CorelDRAW，實際候選：{:?}",
            tab_snap.candidates
        );
        let commit_snap = sess.process_key_str("1");
        let space_snap = sess.process_key_str("Enter");
        assert!(
            commit_snap.committed_chunk.contains("CorelDRAW")
                || commit_snap.composed.contains("CorelDRAW")
                || space_snap.committed_chunk.contains("CorelDRAW"),
            "選取候選後應輸出 CorelDRAW"
        );

        drop(sess);
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_numpad_decimal_stays_in_desk_and_halfwidth() {
        let _guard = lock_test_runtime();
        let mut sess = make_session();

        // 在輸入座內依序輸入九宮格數字 `1` 與 `KP_Decimal`（`.`），
        // 兩者必須留在輸入座組成 `"1."`，絕不可漏出到目標視窗變成 `".1"`，且小數點為半形 `.`
        let s1 = sess.process_key_str("1");
        assert!(s1.has_buffer);
        assert!(s1.committed_chunk.is_empty());
        assert_eq!(s1.composed, "1");

        let s2 = sess.process_key_str("KP_Decimal");
        assert!(s2.has_buffer, "KP_Decimal 應留在輸入座中");
        assert!(
            s2.committed_chunk.is_empty(),
            "KP_Decimal 不得繞過輸入座先行送出：{}",
            s2.committed_chunk
        );
        assert_eq!(s2.composed, "1.");

        // 即使切換為全形模式，有緩衝區時按九宮格小數點也應保持半形 `.`
        let _ = sess.toggle_fullwidth();
        let s3 = sess.process_key_str("2");
        let s4 = sess.process_key_str("KP_Decimal");
        assert!(s4.committed_chunk.is_empty());
        assert!(
            s4.composed.ends_with('.'),
            "全形模式下 KP_Decimal 仍應輸入半形 '.'：{}",
            s4.composed
        );
        assert_eq!(s3.cursor_pos + 1, s4.cursor_pos);

        let committed = sess.commit_all();
        assert_eq!(committed.committed_chunk, "1.２.");
    }

    #[test]
    fn test_numpad_operators_stay_halfwidth_in_desk_across_modes_and_fullwidth() {
        let _guard = lock_test_runtime();
        let dir = repo_data_dir().expect("repo data dir");
        let tmp_dir = new_temp_user_dir("kp_ops");
        let mut cfg = RuhiSessionConfig::default();
        cfg.punctuation_commit_mode = "A".to_string();
        let mut sess = RuhiSession::new(&dir, cfg);
        isolate_session_user_dir(&mut sess, &tmp_dir);

        let s1 = sess.process_key_str("1");
        assert!(s1.has_buffer);
        for k in ["KP_Add", "KP_Subtract", "KP_Multiply", "KP_Divide", "KP_Decimal", "KP_Equal"] {
            let st = sess.process_key_str(k);
            assert!(st.has_buffer, "{k} 應留在輸入座中");
            assert!(
                st.committed_chunk.is_empty(),
                "{k} 在輸入座內不得提前送出：{}",
                st.committed_chunk
            );
        }
        assert_eq!(sess.get_state().composed, "1+-*/.=");

        let _ = sess.toggle_fullwidth();
        let _ = sess.process_key_str("2");
        for k in ["KP_Add", "KP_Subtract", "KP_Multiply", "KP_Divide", "KP_Decimal"] {
            let st = sess.process_key_str(k);
            assert!(st.has_buffer);
            assert!(st.committed_chunk.is_empty());
        }
        assert_eq!(sess.get_state().composed, "1+-*/.=２+-*/.");

        let committed = sess.commit_all();
        assert_eq!(committed.committed_chunk, "1+-*/.=２+-*/.");
        assert!(!committed.has_buffer);

        for k in ["KP_Add", "KP_Subtract", "KP_Multiply", "KP_Divide", "KP_Decimal"] {
            let empty_st = sess.process_key_str(k);
            assert_eq!(empty_st.action, "none", "無組字狀態 {k} 應直接放行");
            assert!(!empty_st.has_buffer);
            assert!(empty_st.committed_chunk.is_empty());
        }
    }

    #[test]
    fn test_numpad_operators_standard_daqian_no_bopomofo_and_four_corner_passthrough() {
        let _guard = lock_test_runtime();
        let dir = repo_data_dir().expect("repo data dir");
        let tmp_dir = new_temp_user_dir("kp_daqian_fc");
        let mut cfg = RuhiSessionConfig::default();
        cfg.enabled_keyboard_modes = vec!["standard".to_string(), "four_corner".to_string()];
        cfg.initial_keyboard_mode = "standard".to_string();
        let mut sess = RuhiSession::new(&dir, cfg);
        isolate_session_user_dir(&mut sess, &tmp_dir);

        let s_wo = type_chars(&mut sess, "ji3");
        assert_eq!(s_wo.composed, "我");

        let s_sub = sess.process_key_str("KP_Subtract");
        assert!(s_sub.has_buffer);
        assert!(s_sub.committed_chunk.is_empty());
        let s_div = sess.process_key_str("KP_Divide");
        assert!(s_div.has_buffer);
        assert!(s_div.committed_chunk.is_empty());
        assert_eq!(s_div.composed, "我-/");
        assert!(!s_div.composed.contains('ㄦ') && !s_div.composed.contains('ㄥ'));

        let _ = sess.commit_all();
        let fc_mode = sess.set_keyboard_mode("four_corner");
        assert_eq!(fc_mode.keyboard_mode, "four_corner");
        let s_fc = sess.process_key_str("KP_Subtract");
        assert!(s_fc.has_buffer, "四角號碼模式應接收 KP_Subtract 進入詞彙前導狀態");
        assert_ne!(s_fc.action, "none");
        assert!(
            s_fc.preedit.contains("➖詞") || s_fc.composed.contains("➖詞") || s_fc.preedit.contains('-'),
            "四角號碼模式應保留 '➖詞' 前導：preedit={}, composed={}",
            s_fc.preedit,
            s_fc.composed
        );
    }

    #[test]
    fn test_shift_english_and_space_never_auto_commits() {
        let _guard = lock_test_runtime();
        let mut sess = make_session();

        // 輸入中文後按 Shift 輸入大寫英文再按空白，必須全程留在輸入座內，不可在空白鍵提前送出
        let s1 = type_chars(&mut sess, "cxrxj");
        assert_eq!(s1.composed, "輸入");

        let s_shift = sess.process_key_str("A");
        assert!(s_shift.has_buffer);
        assert!(s_shift.committed_chunk.is_empty());
        assert_eq!(s_shift.composed, "輸入A");

        let s_rest = type_chars(&mut sess, "BC");
        assert!(s_rest.committed_chunk.is_empty());
        assert_eq!(s_rest.composed, "輸入ABC");

        let s_space = sess.process_key_str("Space");
        assert!(
            s_space.has_buffer,
            "在輸入座內按下空白不得自動清空送出"
        );
        assert!(
            s_space.committed_chunk.is_empty(),
            "Mode C + space_only 下按 Space 不得自動送出內容：{}",
            s_space.committed_chunk
        );
        assert_eq!(s_space.composed, "輸入ABC ");

        // 啟用 enable_mixed_english 後，以 Shift 大寫英文 + 空白開頭同樣不得在空白鍵自動送出
        let Some(data_dir) = repo_data_dir() else {
            return;
        };
        let mut cfg_mixed = RuhiSessionConfig::default();
        cfg_mixed.enable_mixed_english = true;
        let mut sess_mixed = RuhiSession::new(&data_dir, cfg_mixed);
        let _ = sess_mixed.process_key_str("H");
        let _ = type_chars(&mut sess_mixed, "ello");
        let sp = sess_mixed.process_key_str("Space");
        assert!(sp.has_buffer);
        assert!(
            sp.committed_chunk.is_empty(),
            "純 Shift+英文 + Space 亦不得自動送出：{}",
            sp.committed_chunk
        );
        assert_eq!(sp.composed, "Hello ");

        let ent = sess_mixed.process_key_str("Enter");
        assert!(!ent.has_buffer);
        assert_eq!(ent.committed_chunk, "Hello ");
    }

    #[test]
    fn test_unified_cursor_before_char_candidate_selection() {
        let _guard = lock_test_runtime();
        let mut sess = make_session();

        let s1 = type_chars(&mut sess, "xhfvujtidbaf");
        assert_eq!(s1.composed, "我去台北");
        assert_eq!(s1.cursor_pos, 4);

        // 在末尾 cursor=4 時，Down 會將游標吸附至最後一字「北」前 (cursor_pos=3) 並展開「北」候選
        let pop_end = sess.process_key_str("Down");
        assert_eq!(pop_end.ui_mode, "candidates");
        assert_eq!(pop_end.cursor_pos, 3);
        assert!(
            pop_end.candidates.iter().any(|c| c == "北"),
            "游標在字尾 (len=4) 時 Down 應選最後一字「北」：{:?}",
            pop_end.candidates
        );
        let esc1 = sess.process_key_str("Escape");
        assert_eq!(esc1.cursor_pos, 3);

        // 按 1 次 Left 移到「去|台北」（index 2，「台」前），Down 指向「台」
        let l2 = sess.process_key_str("Left");
        assert_eq!(l2.cursor_pos, 2);
        let pop2 = sess.process_key_str("Down");
        assert!(
            pop2.candidates.iter().any(|c| c == "台" || c == "臺"),
            "游標在 index 2（「台」前）應選「台」：{:?}",
            pop2.candidates
        );
        let _ = sess.process_key_str("Escape");

        // End -> Left 移到「台|北」（index 3，「北」前），Down 指向「北」
        let end_snap = sess.process_key_str("End");
        assert_eq!(end_snap.cursor_pos, 4);
        let l3 = sess.process_key_str("Left");
        assert_eq!(l3.cursor_pos, 3);
        let pop3 = sess.process_key_str("Down");
        assert!(
            pop3.candidates.iter().any(|c| c == "北"),
            "游標在 index 3（「北」前）應選「北」：{:?}",
            pop3.candidates
        );
        let _ = sess.process_key_str("Escape");

        // 按 Home 移到最前（index 0，「我」前），Down 指向「我」
        let hm = sess.process_key_str("Home");
        assert_eq!(hm.cursor_pos, 0);
        let pop0 = sess.process_key_str("Down");
        assert!(
            pop0.candidates.iter().any(|c| c == "我"),
            "游標在 index 0（「我」前）應選「我」：{:?}",
            pop0.candidates
        );
    }

    #[test]
    fn test_escape_four_level_escalation() {
        let _guard = lock_test_runtime();
        let mut sess = make_session();

        let _ = type_chars(&mut sess, "cxrxj");
        // 先進入 pending + 選字彈窗 + 建立手動選取，完整驗證 4 層 Escape 階層：
        // L1 關閉候選 -> L2 清除選取 -> L3 清空編碼中文字 -> L4 放棄整個輸入座
        let _ = sess.process_key_str("Left");
        let pop = sess.process_key_str("Down");
        assert!(pop.show_candidates);

        // L1: 關閉候選窗，保留緩衝區與游標
        let e1 = sess.process_key_str("Escape");
        assert!(!e1.show_candidates);
        assert!(e1.has_buffer);
        assert_eq!(e1.composed, "輸入");

        // L2: 以 Shift+Left 選取一段文字後按 Escape，應僅取消選取而非清空輸入座
        let sel = sess.process_key_str("Shift+Left");
        assert_eq!(sel.selection_start, 0);
        assert_eq!(sel.selection_end, 1);
        let e2 = sess.process_key_str("Escape");
        assert_eq!(e2.selection_start, -1);
        assert!(e2.has_buffer);
        assert_eq!(e2.composed, "輸入");

        // L4: 無候選、無選取、無未上屏注音碼時，按 Escape 清空輸入座
        let e4 = sess.process_key_str("Escape");
        assert!(!e4.has_buffer);
        assert!(e4.composed.is_empty());
        assert!(e4.committed_chunk.is_empty());
    }

    #[test]
    fn test_undo_redo_and_paste_text() {
        let _guard = lock_test_runtime();
        let mut sess = make_session();

        let s1 = type_chars(&mut sess, "cxrxj");
        assert_eq!(s1.composed, "輸入");

        // 貼上英文文字
        let pasted = sess.paste_text("GOLD");
        assert!(pasted.has_buffer);
        assert_eq!(pasted.composed, "輸入GOLD");

        // Ctrl+Z 復原貼上
        let undo1 = sess.process_key_str("Ctrl+Z");
        assert!(undo1.has_buffer);
        assert_eq!(undo1.composed, "輸入");

        // Ctrl+Y 重做貼上
        let redo1 = sess.process_key_str("Ctrl+Y");
        assert!(redo1.has_buffer);
        assert_eq!(redo1.composed, "輸入GOLD");
    }

    #[test]
    fn test_q_key_quick_cycle_and_ctrl_enter() {
        let _guard = lock_test_runtime();
        let mut sess = make_session();

        // 輸入「輸入」後進入候選挑選狀態（或游標位於可選字位置），按小寫 `q` 可循環切換候選，
        // 而不會變成打注音或誤送出
        let _ = type_chars(&mut sess, "cxrxj");
        let _ = sess.process_key_str("Left");
        let pop = sess.process_key_str("Down");
        assert!(pop.show_candidates);
        assert!(pop.candidates.len() >= 2);

        // 關閉候選窗並用 `q` 快速切換候選
        let _ = sess.process_key_str("Escape");
        let q1 = sess.process_key_str("q");
        assert_eq!(q1.action, "cycle_candidate");
        assert!(q1.has_buffer);
        assert_ne!(
            q1.composed, "輸入",
            "按小寫 q 應就地循環切換同音候選詞：{}",
            q1.composed
        );

        // Ctrl+Enter 應將輸入座內容整句強制送出並附帶換行
        let ce = sess.process_key_str("Ctrl+Enter");
        assert!(!ce.has_buffer);
        assert_eq!(ce.committed_chunk, format!("{}\n", q1.composed));
    }

    #[test]
    fn test_shift_select_tab_longkan_component_fusion() {
        let _guard = lock_test_runtime();
        let mut sess = make_session();

        // 以標準鍵盤依序輸入「日」(b4)「月」(m,4) -> 畫面為「日月」
        let _ = sess.set_keyboard_mode("standard");
        let s1 = type_chars(&mut sess, "b4m,4");
        assert_eq!(s1.composed, "日月");

        // 以 Shift+Left 標記「日月」(selection 0..2) 後按 Tab，應執行龍龕事後部件熔煉合體為「明」
        let _ = sess.process_key_str("Shift+Left");
        let sel = sess.process_key_str("Shift+Left");
        assert_eq!(sel.selection_start, 0);
        assert_eq!(sel.selection_end, 2);

        let fused = sess.process_key_str("Tab");
        assert_eq!(fused.action, "longkan_component_fusion");
        assert_eq!(fused.composed, "明");
        assert_eq!(fused.selection_start, -1);

        // 合體後按下方向鍵可查看剛熔煉之龍龕候選並包含「明」
        let down = sess.process_key_str("Down");
        assert!(down.show_candidates);
        assert!(
            down.candidates.iter().any(|c| c == "明"),
            "龍龕熔煉後按 Down 應列出含「明」之候選：{:?}",
            down.candidates
        );
    }

    #[test]
    fn test_shift_select_tab_longkan_lin_feng_fusion() {
        let _guard = lock_test_runtime();
        let mut sess = make_session();

        let p = sess.paste_text("林風");
        assert_eq!(p.composed, "林風");

        let _ = sess.process_key_str("Shift+Left");
        let sel = sess.process_key_str("Shift+Left");
        assert_eq!(sel.selection_start, 0);
        assert_eq!(sel.selection_end, 2);

        let fused = sess.process_key_str("Tab");
        assert_eq!(fused.action, "longkan_component_fusion");
        assert_eq!(fused.composed, "檒", "「林風」標記按 Tab 應融合為「檒」: {:?}", fused);
        assert_eq!(fused.selection_start, -1);
    }

    #[test]
    fn test_shift_tab_manual_word_boundary_cut_and_undo() {
        let _guard = lock_test_runtime();
        let mut sess = make_session();

        // 輸入「我去台北」，其中「台北」位於 [2, 4) 成詞
        let s1 = type_chars(&mut sess, "xhfvujtidbaf");
        assert_eq!(s1.composed, "我去台北");

        // 游標移至「台」與「北」之間 (cur = 3)，按 Shift+Tab 加入手動斷詞點並重排詞段
        let l1 = sess.process_key_str("Left");
        assert_eq!(l1.cursor_pos, 3);
        let cut_snap = sess.process_key_str("Shift+Tab");
        assert_eq!(cut_snap.action, "toggle_manual_cut");
        assert_eq!(cut_snap.cursor_pos, 3);
        assert!(
            sess.pending_manual_cuts.contains(&3),
            "Shift+Tab 應於位置 3 建立手動斷詞點"
        );
        assert!(
            !sess.pending_segments.iter().any(|s| s.0 < 3 && s.1 > 3),
            "建立手動斷詞點 3 後不應有任何詞段跨越索引 3：{:?}",
            sess.pending_segments
        );

        // 再按一次 Shift+Tab 應解除位置 3 之手動斷詞點
        let uncut_snap = sess.process_key_str("Shift+Tab");
        assert_eq!(uncut_snap.action, "toggle_manual_cut");
        assert!(
            !sess.pending_manual_cuts.contains(&3),
            "再次 Shift+Tab 應取消手動斷詞點 3"
        );

        // Ctrl+Z 復原應恢復斷詞點 3
        let undo_snap = sess.process_key_str("Ctrl+Z");
        assert_eq!(undo_snap.action, "undo");
        assert!(sess.pending_manual_cuts.contains(&3));
    }

    #[test]
    fn test_rightward_candidates_sorted_by_freq_word_tiebreak() {
        let _guard = lock_test_runtime();

        // 1. 驗證「游標在字前向右看詞界 + 頻率降冪 + 同分時詞優先」
        let mut sess = make_session();
        let s1 = type_chars(&mut sess, "xhfvujtidbaf");
        assert_eq!(s1.composed, "我去台北");

        // 游標移至索引 2（「我去|台北」），按 Down 應向右同時納入詞彙（台北／臺北）與單字（台／臺）
        let _ = sess.process_key_str("Left");
        let _ = sess.process_key_str("Left");
        let pop = sess.process_key_str("Down");
        assert!(pop.show_candidates);
        assert!(
            pop.candidates.iter().any(|c| c == "台北" || c == "臺北"),
            "向右看詞界應包含「台北」或「臺北」詞彙候選：{:?}",
            pop.candidates
        );
        assert!(
            pop.candidates.iter().any(|c| c == "台" || c == "臺"),
            "向右看詞界亦應包含「台」或「臺」單字候選：{:?}",
            pop.candidates
        );

        // 檢查同音同調區段內相鄰候選必滿足：(exact_tone 相同且經長度校準後顯示權重降冪；若同分則詞優先)
        let exact_score = |w: &str| -> (bool, f64, bool) {
            let char_len = w.chars().count();
            let expected_bpm = if 2 + char_len <= sess.pending_syllables.len() {
                let sub: Vec<&str> = sess.pending_syllables[2..2 + char_len]
                    .iter()
                    .filter_map(|s| s.as_deref())
                    .collect();
                (sub.len() == char_len).then(|| ruhi::lexicon::LexiconEntry::normalize_bpm(&sub.join(" ")))
            } else {
                None
            };
            let mut exact_wt: Option<u32> = None;
            let mut any_wt: u32 = 0;
            sess.engine.lexicon.for_each_word_match(w, |e| {
                any_wt = any_wt.max(e.weight);
                if expected_bpm.as_deref().map_or(true, |exp| {
                    ruhi::lexicon::LexiconEntry::normalize_bpm(e.bopomofo) == exp
                }) {
                    exact_wt = Some(exact_wt.map_or(e.weight, |p| p.max(e.weight)));
                }
            });
            let eff = ruhi::router::effective_candidate_display_weight(
                exact_wt.unwrap_or(any_wt),
                char_len,
            );
            (
                expected_bpm.map_or(true, |_| exact_wt.is_some()),
                eff,
                char_len > 1,
            )
        };
        for pair in pop.candidates.windows(2) {
            let (ea, wa, ma) = exact_score(&pair[0]);
            let (eb, wb, mb) = exact_score(&pair[1]);
            if ea && eb {
                assert!(
                    wa > wb || ((wa - wb).abs() < 1e-6 && ma >= mb),
                    "候選排序違反「尺度校準頻率降冪、同分詞優先」：{:?} ({},{}) vs {:?} ({},{})",
                    pair[0], wa, ma, pair[1], wb, mb
                );
            }
        }

        // 選取單字「臺」應只替換索引 2..3 -> 「我去臺北」
        let tai_idx = pop.candidates.iter().position(|c| c == "臺").unwrap();
        let pick_char = sess.select_candidate(tai_idx);
        assert_eq!(pick_char.composed, "我去臺北");

        // 2. 另開工作階段於「我去|台北」選取雙字詞「臺北」，應精準替換索引 2..4 -> 「我去臺北」
        let mut sess2 = make_session();
        let _ = type_chars(&mut sess2, "xhfvujtidbaf");
        let _ = sess2.process_key_str("Left");
        let _ = sess2.process_key_str("Left");
        let pop2 = sess2.process_key_str("Down");
        let taibei_idx = pop2.candidates.iter().position(|c| c == "臺北").unwrap();
        let pick_word = sess2.select_candidate(taibei_idx);
        assert_eq!(pick_word.composed, "我去臺北");

        // 3. 游標位於「我去台|北」(idx=3)，向右看時不應向左抓取「台北」擠入「北」候選前
        let mut sess3 = make_session();
        let _ = type_chars(&mut sess3, "xhfvujtidbaf");
        let _ = sess3.process_key_str("Left");
        let pop3 = sess3.process_key_str("Down");
        assert!(
            !pop3.candidates.iter().any(|c| c == "台北" || c == "臺北"),
            "游標在索引 3 向右看時不應拉回左跨字詞「台北」：{:?}",
            pop3.candidates
        );
        assert!(pop3.candidates.iter().any(|c| c == "北"));
    }

    #[test]
    fn test_candidate_priority_three_modes_and_mru_boost_261223() {
        let _guard = lock_test_runtime();
        let make_isolated = |priority: &str| -> (RuhiSession, std::path::PathBuf) {
            let tmp_dir = std::env::temp_dir().join(format!(
                "ruhi_sess_cand_prio_{}_{}_{}",
                priority,
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            let _ = std::fs::create_dir_all(&tmp_dir);
            let mut cfg = RuhiSessionConfig::default();
            cfg.initial_keyboard_mode = "hsu".to_string();
            cfg.chinese_keyboard_mode = "hsu".to_string();
            cfg.candidate_priority = priority.to_string();
            cfg.user_data_dir = tmp_dir.to_string_lossy().to_string();
            let data_dir = repo_data_dir().expect("repo data dir");
            let sess = RuhiSession::new(&data_dir, cfg);
            (sess, tmp_dir)
        };

        // 1. Default `frequency`: 以及 #1, 已極 precedes literary 矣
        let (mut s_freq, d1) = make_isolated("frequency");
        let _ = s_freq.paste_text("已極");
        let _ = s_freq.process_key_str("Home");
        let pop_freq = s_freq.process_key_str("Down");
        assert_eq!(pop_freq.candidates.first().map(|s| s.as_str()), Some("以及"));
        let p_yiji = pop_freq.candidates.iter().position(|w| w == "已極").unwrap();
        let p_yi = pop_freq.candidates.iter().position(|w| w == "矣").unwrap();
        assert!(p_yiji < p_yi, "expected 已極 before 矣 in frequency mode");

        // MRU boost: selecting 乙級 promotes it to #1 on next Down press
        let yi_ji_idx = pop_freq.candidates.iter().position(|w| w == "乙級").unwrap();
        let picked = s_freq.select_candidate(yi_ji_idx);
        assert_eq!(picked.composed, "乙級");
        let _ = s_freq.process_key_str("Home");
        let pop_freq_mru = s_freq.process_key_str("Down");
        assert_eq!(pop_freq_mru.candidates.first().map(|s| s.as_str()), Some("乙級"));

        // 2. `word_first`: all multi-char words before single chars
        let (mut s_word, d2) = make_isolated("word_first");
        let _ = s_word.paste_text("已極");
        let _ = s_word.process_key_str("Home");
        let pop_word = s_word.process_key_str("Down");
        let first_single = pop_word.candidates.iter().position(|w| w.chars().count() == 1).unwrap();
        assert!(pop_word.candidates[..first_single].iter().all(|w| w.chars().count() >= 2));
        assert!(pop_word.candidates[first_single..].iter().all(|w| w.chars().count() == 1));

        // 3. `char_first`: all single chars before multi-char words + single-char MRU
        let (mut s_char, d3) = make_isolated("char_first");
        let _ = s_char.paste_text("已極");
        let _ = s_char.process_key_str("Home");
        let pop_char = s_char.process_key_str("Down");
        let first_multi = pop_char.candidates.iter().position(|w| w.chars().count() >= 2).unwrap();
        assert!(pop_char.candidates[..first_multi].iter().all(|w| w.chars().count() == 1));
        assert!(pop_char.candidates[first_multi..].iter().all(|w| w.chars().count() >= 2));

        let chair_idx = pop_char.candidates.iter().position(|w| w == "椅").unwrap();
        let _ = s_char.select_candidate(chair_idx);
        let _ = s_char.process_key_str("Home");
        let pop_char_mru = s_char.process_key_str("Down");
        assert_eq!(pop_char_mru.candidates.first().map(|s| s.as_str()), Some("椅"));

        let _ = std::fs::remove_dir_all(&d1);
        let _ = std::fs::remove_dir_all(&d2);
        let _ = std::fs::remove_dir_all(&d3);
    }

    #[test]
    fn test_selection_enter_add_and_delete_custom_word() {
        let _guard = lock_test_runtime();
        let data_dir = repo_data_dir().expect("repo data dir");
        let tmp_dir = new_temp_user_dir("sel_enter_add_del");
        let cfg = RuhiSessionConfig {
            user_data_dir: tmp_dir.to_string_lossy().to_string(),
            enable_neural_reranker: false,
            ..RuhiSessionConfig::default()
        };
        let mut sess = RuhiSession::new(&data_dir, cfg);
        let _ = type_chars(&mut sess, "rxdcef"); // 如喜

        let _ = sess.process_key_str("Shift+Left");
        let sel = sess.process_key_str("Shift+Left");
        assert_eq!(sel.composed, "如喜");
        assert_eq!(sel.selection_start, 0);
        assert_eq!(sel.selection_end, 2);

        // Enter on unmarked word -> AddCustomWord
        let added = sess.process_key_str("Enter");
        assert_eq!(added.action, "user_word_added");
        assert!(added.has_buffer);
        assert_eq!(added.selection_start, -1);
        assert!(added.status_message.contains("如喜"));

        let user_dict_content = std::fs::read_to_string(tmp_dir.join("user_dict.tsv")).unwrap();
        assert!(user_dict_content.contains("如喜\t"));
        assert!(sess
            .engine
            .lexicon
            .word_index
            .get("如喜")
            .map(|ids| ids.iter().any(|&i| sess.engine.lexicon.entries[i].is_user_word))
            .unwrap_or(false));

        // Select again (cursor is at 0 after Shift+Left x2) and press Enter -> DeleteCustomWord
        let _ = sess.process_key_str("Shift+Right");
        let sel2 = sess.process_key_str("Shift+Right");
        assert_eq!(sel2.selection_start, 0);
        assert_eq!(sel2.selection_end, 2);
        let deleted = sess.process_key_str("Enter");
        assert_eq!(deleted.action, "user_word_deleted");
        assert!(deleted.has_buffer);
        assert_eq!(deleted.selection_start, -1);
        assert!(deleted.status_message.contains("如喜"));

        let user_dict_after = std::fs::read_to_string(tmp_dir.join("user_dict.tsv")).unwrap();
        assert!(!user_dict_after.contains("如喜\t"));
        assert!(!sess
            .engine
            .lexicon
            .word_index
            .get("如喜")
            .map(|ids| ids.iter().any(|&i| sess.engine.lexicon.entries[i].is_user_word))
            .unwrap_or(false));
    }

    #[test]
    fn test_selection_shift_enter_suppress_builtin_word_and_no_sel_newline() {
        let _guard = lock_test_runtime();
        let data_dir = repo_data_dir().expect("repo data dir");
        let tmp_dir = new_temp_user_dir("sel_shift_enter_suppress");
        let cfg = RuhiSessionConfig {
            user_data_dir: tmp_dir.to_string_lossy().to_string(),
            enable_neural_reranker: false,
            ..RuhiSessionConfig::default()
        };
        let mut sess = RuhiSession::new(&data_dir, cfg);
        let _ = type_chars(&mut sess, "rxdcef"); // 如喜

        let _ = sess.process_key_str("Shift+Left");
        let _ = sess.process_key_str("Shift+Left");
        let suppressed = sess.process_key_str("Shift+Enter");
        assert_eq!(suppressed.action, "user_word_suppressed");
        assert!(suppressed.has_buffer);
        assert_eq!(suppressed.selection_start, -1);
        assert!(suppressed.status_message.contains("如喜"));

        let del_content = std::fs::read_to_string(tmp_dir.join("deleted_dict.tsv")).unwrap();
        assert!(del_content.contains("如喜\t"));
        let trans_content = std::fs::read_to_string(tmp_dir.join("transitions_user.tsv")).unwrap();
        assert!(trans_content.contains("*\t如喜\t-35.0\tanti_hijack_shield"));

        // Move cursor to end with NO selection active: Shift+Enter must still insert newline inside desk
        let _ = sess.process_key_str("End");
        let nl = sess.process_key_str("Shift+Enter");
        assert_eq!(nl.action, "newline_in_desk");
        assert!(nl.composed.ends_with('\n'));
    }

    #[test]
    fn test_recompute_rescue_ctrl_z_and_ctrl_l_lock() {
        let _guard = lock_test_runtime();
        let mut sess = make_session();

        // 1. Ctrl+L 鎖定輸入座既有字詞後，移回游標中間插字不得更動被鎖定文字，且可 Undo/Redo
        let s1 = type_chars(&mut sess, "rxdcef"); // 如喜
        assert_eq!(s1.composed, "如喜");
        let locked = sess.process_key_str("Ctrl+L");
        assert_eq!(locked.action, "lock_desk_text");
        assert!(locked.status_message.contains("鎖定"));
        assert!(sess.pending_pinned.contains(&0) && sess.pending_pinned.contains(&1));

        let _ = sess.process_key_str("Left");
        let ins = type_chars(&mut sess, "e "); // 一 (`e `) -> 插入於「如」與「喜」之間 -> 「如一喜」
        let con = sess.process_key_str("End");
        assert_eq!(con.composed, "如一喜", "插入後鎖定之前後字不得被重算破壞: {:?}", ins);
        assert!(sess.pending_pinned.contains(&0) && sess.pending_pinned.contains(&2));

        // 2. Shift+Tab 斷詞重算必須寫入 undo_stack，讓 Ctrl+Z 立即救回重算前文字
        let _ = sess.reset();
        let before_cut = type_chars(&mut sess, "xcmji3");
        let orig_txt = before_cut.composed.clone();
        let _ = sess.process_key_str("Left");
        let _ = sess.process_key_str("Left");
        let _ = sess.process_key_str("Shift+Tab");
        let z_after_cut = sess.process_key_str("Ctrl+Z");
        assert_eq!(z_after_cut.composed, orig_txt);

        // 3. 模擬組字後綴觸發前綴回溯重算時，Ctrl+Z 應先啟動外科救援：保留後綴、還原前綴並鎖定
        let mut sess2 = make_session();
        let _ = type_chars(&mut sess2, "e "); // 「一」先進入 pending_compose，確保兩段式 Undo 後輸入座仍保持開啟可供 Ctrl+Y 重做
        let _ = sess2.process_key_str("End");
        let _ = type_chars(&mut sess2, "rxdcef"); // engine composed = "如喜"
        assert_eq!(sess2.engine.composed_sentence, "如喜");
        let _ = sess2.process_key_str("a");
        let rescue_snap = sess2.build_rescue_snapshot("如喜啊", 3, 2);
        sess2.last_recompute_rescue = Some(rescue_snap);
        let rescued = sess2.process_key_str("Ctrl+Z");
        assert_eq!(rescued.action, "rescue_recompute");
        assert_eq!(rescued.composed, "一如喜啊");
        assert!(rescued.status_message.contains("還原重算前字詞"));
        assert!(sess2.pending_pinned.contains(&1) && sess2.pending_pinned.contains(&2));

        // Second Ctrl+Z reverts the insertion step back to "一", Ctrl+Y redoes back to rescued state
        let undo2 = sess2.process_key_str("Ctrl+Z");
        assert_eq!(undo2.action, "undo");
        assert_eq!(undo2.composed, "一");
        let redo1 = sess2.process_key_str("Ctrl+Y");
        assert_eq!(redo1.action, "redo");
        assert_eq!(redo1.composed, "一如喜啊");
    }

    #[test]
    fn test_auto_live_headcode_candidates_passive_strip_and_selection() {
        let _guard = lock_test_runtime();
        let Some(data_dir) = repo_data_dir() else {
            return;
        };

        // 1. 預設關閉時不主動展開
        let default_sess = make_session();
        let mut s_off = default_sess;
        let r_off = type_chars(&mut s_off, "in");
        assert!(!r_off.show_candidates, "預設桌面模式不得主動展開頭碼候選列");

        // 2. 啟用 auto_live_headcode_candidates（手機軟鍵盤模式）：打 `in` (許氏) 直接列出「愛你」
        let mut cfg = AndroidConfig::default();
        cfg.auto_live_headcode_candidates = true;
        cfg.chinese_keyboard_mode = "hsu".to_string();
        cfg.initial_keyboard_mode = "hsu".to_string();
        let mut sess = RuhiSession::new(&data_dir, cfg);

        let r_in = type_chars(&mut sess, "in");
        assert!(r_in.show_candidates, "許氏打 `in` 應主動顯示即時頭碼候選列: {:?}", r_in);
        assert!(!r_in.quick_select_active, "被動頭碼列不得開啟快選攔截鍵");
        assert!(r_in.candidates.iter().any(|w| w == "愛你"), "候選列應含「愛你」: {:?}", r_in.candidates);

        // 點選「愛你」應直接替換成「愛你」
        let idx = r_in.candidates.iter().position(|w| w == "愛你").unwrap();
        let picked = sess.select_candidate(idx);
        assert_eq!(picked.composed, "愛你");
        assert!(!picked.show_candidates);

        // 若不點選繼續輸入韻母／聲調（如 `in` + `d` = `ㄞㄋㄉ`? 或 `nh` + `f` = `你好` 聲調），應流暢繼續組字不被攔截
        let _ = sess.reset();
        let r_nh = type_chars(&mut sess, "nh");
        assert!(r_nh.candidates.iter().any(|w| w == "你好"));
        let r_cont = sess.process_key_str("a"); // `ㄋㄏ` + `a` -> normal continuation
        assert!(!r_cont.composed.is_empty());

        // 3. 標準大千：`9s` (ㄞㄋ) 主動顯示「愛你」，`18` (ㄅㄚ) 不誤顯示
        let mut std_cfg = AndroidConfig::default();
        std_cfg.auto_live_headcode_candidates = true;
        std_cfg.chinese_keyboard_mode = "standard".to_string();
        std_cfg.initial_keyboard_mode = "standard".to_string();
        let mut std_sess = RuhiSession::new(&data_dir, std_cfg);
        let r_9s = type_chars(&mut std_sess, "9s");
        assert!(r_9s.show_candidates, "大千打 `9s` 應顯示頭碼聯想列");
        assert!(r_9s.candidates.iter().any(|w| w == "愛你"), "大千 `9s` 候選應含「愛你」: {:?}", r_9s.candidates);
        let idx_std = r_9s.candidates.iter().position(|w| w == "愛你").unwrap();
        assert_eq!(std_sess.select_candidate(idx_std).composed, "愛你");

        let _ = std_sess.reset();
        let r_ba = type_chars(&mut std_sess, "18");
        assert!(!r_ba.show_candidates, "大千正常單音節 `18` (ㄅㄚ) 不應顯示頭碼列");
    }

    #[test]
    fn test_session_backspace_mode_char_chewing_parity() {
        let _guard = lock_test_runtime();
        let dir = repo_data_dir().expect("repo ruhi_lexicon/data directory must exist for tests");
        let tmp_dir = new_temp_user_dir("backspace_char");
        let mut cfg = AndroidConfig::default();
        cfg.chinese_keyboard_mode = "standard".to_string();
        cfg.initial_keyboard_mode = "standard".to_string();
        cfg.backspace_mode = "char".to_string();
        let mut sess = RuhiSession::new(&dir, cfg);
        isolate_session_user_dir(&mut sess, &tmp_dir);

        let s1 = type_chars(&mut sess, "bj6vu3");
        assert_eq!(s1.composed, "如喜");

        let s2 = sess.process_key_str("BackSpace");
        assert_eq!(s2.composed, "如", "char 模式單按 BackSpace 應整字刪除「喜」");

        let s3 = sess.process_key_str("Shift+BackSpace");
        assert_eq!(s3.composed, "ㄖㄨ", "char 模式 Shift+BackSpace 應退回注音符號");
    }

    #[test]
    fn test_paste_text_shift_tab_recomputes_surrounding_words() {
        let _guard = lock_test_runtime();
        let mut sess = make_session();

        // 貼上「研究生命」：未手動斷詞前預設成詞包含「研究生」（或 2+2），且會自動推斷全數漢字注音
        let pasted = sess.paste_text("研究生命");
        assert_eq!(pasted.composed, "研究生命");
        assert!(
            sess.pending_syllables.iter().all(|s| s.is_some()),
            "paste_text 後應推斷並填入所有漢字注音：{:?}",
            sess.pending_syllables
        );

        // 貼上「我門今天」（含錯字「門」，經手動斷詞重算應改選為合理字詞，驗證非原字不動）
        let _ = sess.reset();
        let pasted_typo = sess.paste_text("我門今天");
        assert_eq!(pasted_typo.composed, "我門今天");
        assert_eq!(pasted_typo.cursor_pos, 4);

        // 游標移至「我」與「門」之間 (cur = 1)，按 Shift+Tab：應立即重算鄰近字詞（「我門」➔「我們」）且不跨過索引 1
        let _ = sess.process_key_str("Home");
        let _ = sess.process_key_str("Right");
        assert_eq!(sess.pending_cursor, 1);

        let cut = sess.process_key_str("Shift+Tab");
        assert_eq!(cut.action, "toggle_manual_cut");
        assert!(sess.pending_manual_cuts.contains(&1));
        assert!(
            !sess.pending_segments.iter().any(|s| s.0 < 1 && s.1 > 1),
            "Shift+Tab 斷詞點 1 不得有詞段跨越：{:?}",
            sess.pending_segments
        );
        assert_ne!(
            cut.composed, "我門今天",
            "Shift+Tab 對貼上漢字斷詞後應重新計算前後選字（不能只斷詞卻沒重算）: {:?}",
            cut
        );

        // 單次 Ctrl+Z 應一次撤銷整步斷詞與重算（驗證無重複 push_undo）
        let undone = sess.process_key_str("Ctrl+Z");
        assert_eq!(undone.action, "undo");
        assert_eq!(undone.composed, "我門今天");
        assert!(!sess.pending_manual_cuts.contains(&1));
    }

    #[test]
    fn test_shift_tab_inside_pinned_segment_releases_pin_and_recomputes() {
        let _guard = lock_test_runtime();
        let mut sess = make_session();

        let _ = sess.paste_text("研究生我們");
        // 模擬選字鎖定「研究生」[0..3) 與遠處「們」[4]
        sess.pending_pinned.insert(0);
        sess.pending_pinned.insert(1);
        sess.pending_pinned.insert(2);
        sess.pending_pinned.insert(4);
        sess.pending_cursor = 2; // 位於「研|究|生」內部索引 2

        let cut = sess.process_key_str("Shift+Tab");
        assert_eq!(cut.action, "toggle_manual_cut");
        assert!(sess.pending_manual_cuts.contains(&2));
        assert!(
            !sess.pending_segments.iter().any(|s| s.0 < 2 && s.1 > 2),
            "被鎖定詞段內部按 Shift+Tab 應解除跨界鎖定並切斷：{:?}",
            sess.pending_segments
        );
        // 遠處「們」[4] 之鎖定應保留，而跨點 [0..3) / [1,2] 應被釋放
        assert!(sess.pending_pinned.contains(&4));
        assert!(!sess.pending_pinned.contains(&1));
        assert!(!sess.pending_pinned.contains(&2));
    }

    #[test]
    fn test_joint_recompute_on_middle_insert_backspace_delete_and_candidate_select() {
        let _guard = lock_test_runtime();
        let mut sess = make_session();

        // a) 許氏輸入「基隆和一路」，游標回退 3 格至「基隆|和一路」後補打「市」(cj)，聯合 Viterbi 應解為「基隆市和一路」
        let s0 = type_chars(&mut sess, "je lxldhgde lxj");
        assert_eq!(s0.composed, "基隆和一路");
        let _ = sess.process_key_str("Left");
        let _ = sess.process_key_str("Left");
        let _ = sess.process_key_str("Left");
        let typed_geo = type_chars(&mut sess, "cj");
        assert_eq!(
            typed_geo.composed, "基隆市和一路",
            "許氏句中補打 `cj`（ㄕˋ）應與 consolidated pending 聯合 Viterbi 重算為「基隆市和一路」: {:?}",
            typed_geo.composed
        );

        // b) 貼上外部文字「我們今去公園」，游標移至「我們今|去公園」(cur = 3) 後補打「天」(tem )，應聯合重算為「我們今天去公園」
        let _ = sess.reset();
        let p = sess.paste_text("我們今去公園");
        assert_eq!(p.composed, "我們今去公園");
        let _ = sess.process_key_str("Home");
        let _ = sess.process_key_str("Right");
        let _ = sess.process_key_str("Right");
        let _ = sess.process_key_str("Right");
        assert_eq!(sess.pending_cursor, 3);
        let typed_ins = type_chars(&mut sess, "tem ");
        assert_eq!(
            typed_ins.composed, "我們今天去公園",
            "貼上外部文字後句中補打 `tem `（ㄊㄧㄢ）應聯合 Viterbi 重算為「我們今天去公園」: {:?}",
            typed_ins.composed
        );

        // c) 合併後選取多字候選，所有 pending_syllables 皆須完整保留（不得清空為 None）
        let _ = sess.process_key_str("Right");
        let _ = sess.process_key_str("Home");
        let down = sess.process_key_str("Down");
        assert!(down.show_candidates);
        let picked = sess.select_candidate(0);
        assert!(
            sess.pending_syllables.iter().all(|s| s.is_some()),
            "選取多字候選後不得清除多字詞剩餘音節：{:?}",
            sess.pending_syllables
        );
        assert!(!picked.composed.is_empty());

        // d) 句中 BackSpace 與 Delete 應維持音節長度一致且對干擾字刪除後重算（「我天們」刪「天」➔「我們」）
        sess.pending_cursor = 3;
        let bs = sess.process_key_str("BackSpace");
        assert_eq!(bs.action, "backspace_pending");
        assert_eq!(bs.composed.chars().count(), sess.pending_syllables.len());

        let _ = sess.reset();
        let _ = sess.paste_text("我天們");
        let _ = sess.process_key_str("Home");
        let _ = sess.process_key_str("Right");
        let del = sess.process_key_str("Delete");
        assert_eq!(del.action, "delete_pending");
        assert_eq!(del.composed, "我們");
        assert_eq!(del.composed.chars().count(), sess.pending_syllables.len());
    }

    #[test]
    fn test_live_li_ruhos_geng_jin_le_yibu_and_yiyi_lveyoubutong() {
        let _guard = lock_test_runtime();
        let mut sess = make_session();

        // 1. 混合 ASCII 整合段：「…，離RuhOS」後接許氏鍵入「又更近了一步」
        let p = sess.paste_text("爽度破表的如喜通用智慧型輸入法，離RuhOS");
        assert!(p.composed.ends_with("離RuhOS"));
        let typed_step = type_chars(&mut sess, "eojgljjenjlgsedbxj");
        assert!(
            typed_step.composed.ends_with("離RuhOS又更近了一步"),
            "混合 ASCII 上文「離RuhOS」後應解為「離RuhOS又更近了一步」，實際：{:?}",
            typed_step.composed
        );

        // 2. 「兩者都同，意義略有不同」不可被「一一」劫持
        let _ = sess.reset();
        let _ = sess.paste_text("兩者都同，");
        let typed_yiyi = type_chars(&mut sess, "ejejluejeofbxjtxld");
        assert!(
            typed_yiyi.composed.contains("意義略有不同"),
            "四聲「ㄧˋ ㄧˋ」應選「意義略有不同」而非「一一」，實際：{:?}",
            typed_yiyi.composed
        );
    }

    #[test]
    fn test_rightward_multichar_candidates_across_split_chars_with_mmap() {
        let _guard = lock_test_runtime();
        let mut sess = make_session();

        // 1. 模擬「2期時我看不太懂」在 mmap 詞庫下拆成單字「期」「時」，於「期」前按 Down 必須能看到並選取「其實」
        let p = sess.paste_text("2期時我看不太懂");
        assert_eq!(p.composed, "2期時我看不太懂");
        let _ = sess.process_key_str("Home");
        let _ = sess.process_key_str("Right");
        assert_eq!(sess.pending_cursor, 1);

        let pop = sess.process_key_str("Down");
        assert!(pop.show_candidates, "按 Down 應開啟候選清單");
        let qs_idx = pop
            .candidates
            .iter()
            .position(|c| c == "其實")
            .unwrap_or_else(|| {
                panic!(
                    "mmap 詞庫啟用時，於「2|期時我看不太懂」按 Down 候選必須包含「其實」，實際：{:?}",
                    pop.candidates
                )
            });
        assert!(
            qs_idx < 9,
            "「其實」應位於第一頁候選列 (idx < 9)，實際 idx={}, candidates={:?}",
            qs_idx,
            &pop.candidates[..pop.candidates.len().min(12)]
        );

        let picked = sess.select_candidate(qs_idx);
        assert_eq!(
            picked.composed, "2其實我看不太懂",
            "選取「其實」應跨過單字「期時」整詞替換，實際：{:?}",
            picked.composed
        );

        // 2. 實際許氏輸入「2」＋「期時我看不太懂」，若游標在「期」前開啟候選亦必須包含「其實」
        let _ = sess.reset();
        let _ = type_chars(&mut sess, "2vedcdxhfkmjbxjtijdxlf");
        let _ = sess.process_key_str("Home");
        let _ = sess.process_key_str("Right");
        let pop_live = sess.process_key_str("Down");
        assert!(pop_live.show_candidates);
        assert!(
            pop_live.candidates.iter().take(9).any(|c| c == "其實"),
            "實際鍵入後於第 2 字按 Down 亦必須看見「其實」，實際：{:?}",
            &pop_live.candidates[..pop_live.candidates.len().min(12)]
        );
    }

    #[test]
    fn test_session_cross_clause_female_and_tiao_dog_coreference_261218() {
        let _guard = lock_test_runtime();
        let mut sess = make_session();

        // 1. 跨多逗號陰性共指於輸入座組字流中重算：「她們都是女人，」 + 「她們都很愛我」（許氏鍵位）
        let p_fem = sess.paste_text("我的太太吳玟蓉，我的女兒曹非羽，她們都是女人，");
        assert!(p_fem.composed.ends_with("她們都是女人，"));
        let typed_fem = type_chars(&mut sess, "ty mnddo hnfijxhf");
        assert_eq!(
            typed_fem.composed,
            "我的太太吳玟蓉，我的女兒曹非羽，她們都是女人，她們都很愛我",
            "輸入座跨逗號陰性共指應解為「她們都很愛我」，實際：{:?}",
            typed_fem.composed
        );

        // 2. 跨逗號「一條狗，名字叫小黃，」 + 「牠很愛吃綠豆」（許氏鍵位）
        let _ = sess.reset();
        let p_dog = sess.paste_text("我的朋友養了一條狗，名字叫小黃，");
        assert!(p_dog.composed.ends_with("名字叫小黃，"));
        let typed_dog = type_chars(&mut sess, "ty hnfijv lujdoj");
        assert_eq!(
            typed_dog.composed,
            "我的朋友養了一條狗，名字叫小黃，牠很愛吃綠豆",
            "輸入座跨逗號動物「一條狗」應解為「牠很愛吃綠豆」，實際：{:?}",
            typed_dog.composed
        );

        // 3. 魔王題：雙指代對偶互換「我的朋友沈伯洋立委的太太養了一條狗，她很愛牠，牠也很愛她，他們都愛牠」（許氏鍵位）
        let _ = sess.reset();
        let p_boss = sess.paste_text("我的朋友沈伯洋立委的太太養了一條狗，");
        assert!(p_boss.composed.ends_with("養了一條狗，"));
        let _ = type_chars(&mut sess, "ty hnfijty ");
        let c2 = sess.insert_direct_text("，");
        assert_eq!(
            c2.composed,
            "我的朋友沈伯洋立委的太太養了一條狗，她很愛牠，",
            "魔王題子句2失敗：{:?}",
            c2.composed
        );
        let _ = type_chars(&mut sess, "ty eefhnfijty ");
        let c3 = sess.insert_direct_text("，");
        assert_eq!(
            c3.composed,
            "我的朋友沈伯洋立委的太太養了一條狗，她很愛牠，牠也很愛她，",
            "魔王題子句3失敗：{:?}",
            c3.composed
        );
        let c4 = type_chars(&mut sess, "ty mnddo ijty ");
        assert_eq!(
            c4.composed,
            "我的朋友沈伯洋立委的太太養了一條狗，她很愛牠，牠也很愛她，他們都愛牠",
            "魔王題子句4失敗：{:?}",
            c4.composed
        );
    }

    #[test]
    fn test_session_dual_pronoun_cross_commit_and_mode_c_order_ab_261218() {
        let _guard = lock_test_runtime();
        let data_dir = repo_data_dir().expect("repo ruhi_lexicon/data directory must exist");
        let tmp_dir = new_temp_user_dir("dual_pron_cross_commit");
        let mut cfg = RuhiSessionConfig::default();
        cfg.chinese_keyboard_mode = "auto".to_string();
        cfg.initial_keyboard_mode = "auto".to_string();
        cfg.enabled_keyboard_modes = vec![
            "auto".to_string(),
            "english".to_string(),
            "hsu".to_string(),
        ];
        cfg.punctuation_commit_mode = "C".to_string();
        cfg.enable_mixed_english = true;
        cfg.mount_extensions = true;
        cfg.user_data_dir = tmp_dir.to_string_lossy().to_string();

        let mut sess = RuhiSession::new(&data_dir, cfg);
        isolate_session_user_dir(&mut sess, &tmp_dir);
        sess.ensure_runtime_bindings();

        // 若 repo 內含 L2R + R2L 神經模型，連同雙向神經融合 (lambda=4.5) 一併回歸驗證
        let l2r_path = Path::new(&data_dir).join("rlnm_zh_tw.bin");
        let r2l_path = Path::new(&data_dir).join("rlnm_zh_tw_r2l.bin");
        let loaded_neural = l2r_path.is_file() && r2l_path.is_file();
        if loaded_neural {
            let l2r = ruhi::router::rlnm::RlnmModel::open(&l2r_path).expect("open l2r");
            let r2l = ruhi::router::rlnm::RlnmModel::open(&r2l_path).expect("open r2l");
            ruhi::router::neural_reranker::set_in_process_model(
                Some(std::sync::Arc::new(l2r)),
                4.5,
            );
            ruhi::router::neural_reranker::set_in_process_r2l_model(Some(std::sync::Arc::new(r2l)));
        }

        // 1. 句中按 Enter 送出前半句後，於新空白輸入座續打後續子句（Order A）：須保留前文共指！
        let _ = sess.paste_text("我的朋友曾新會（心慧）是立委沈伯洋的太太，她養了一條狗，");
        let ent_a = sess.process_key_str("Enter");
        assert_eq!(
            ent_a.committed_chunk,
            "我的朋友曾新會（心慧）是立委沈伯洋的太太，她養了一條狗，"
        );
        assert!(!ent_a.has_buffer);

        let a_c3 = type_chars(&mut sess, "ty hnfijty ");
        assert_eq!(
            a_c3.composed, "她很愛牠",
            "Order A mid-sentence Enter commit C3 failed: {:?}",
            a_c3.composed
        );
        let _ = sess.process_key_str("Ctrl+,");
        let a_c4 = type_chars(&mut sess, "ty eefhnfijty ");
        assert_eq!(
            a_c4.composed, "她很愛牠，牠也很愛她",
            "Order A mid-sentence Enter commit C4 failed: {:?}",
            a_c4.composed
        );
        let _ = sess.process_key_str("Ctrl+,");
        let a_c5 = type_chars(&mut sess, "ty mnddo ijty ");
        assert_eq!(
            a_c5.composed, "她很愛牠，牠也很愛她，他們都愛牠",
            "Order A mid-sentence Enter commit C5 failed: {:?}",
            a_c5.composed
        );

        // 2. 句中按 Enter 送出後（Order B：先寫「牠很愛她，」），後續子句須自適應為「她也很愛牠，他們都愛牠」
        let _ = sess.reset();
        let _ = sess.paste_text("我的朋友曾心慧是立委沈伯洋的太太，她養了一條狗，牠很愛她，");
        let _ = sess.process_key_str("Enter");
        let b_c4 = type_chars(&mut sess, "ty eefhnfijty ");
        assert_eq!(
            b_c4.composed, "她也很愛牠",
            "Order B mid-sentence Enter commit C4 failed: {:?}",
            b_c4.composed
        );
        let _ = sess.process_key_str("Ctrl+,");
        let b_c5 = type_chars(&mut sess, "ty mnddo ijty ");
        assert_eq!(
            b_c5.composed, "她也很愛牠，他們都愛牠",
            "Order B mid-sentence Enter commit C5 failed: {:?}",
            b_c5.composed
        );

        // 3. C 模式不斷線整段輸入＋括號註記（Order B 含 `（牠）` 與 `Ctrl+,`）
        let _ = sess.reset();
        let _ = sess.paste_text("我的朋友曾新會（心慧）是立委沈伯洋的太太，她養了一條狗，牠很愛她，");
        let c4_cont = type_chars(&mut sess, "ty eefhnfijty ");
        assert_eq!(
            c4_cont.composed,
            "我的朋友曾新會（心慧）是立委沈伯洋的太太，她養了一條狗，牠很愛她，她也很愛牠"
        );
        let _ = sess.process_key_str("Ctrl+,");
        let c5_cont = type_chars(&mut sess, "ty mnddo ijty ");
        assert_eq!(
            c5_cont.composed,
            "我的朋友曾新會（心慧）是立委沈伯洋的太太，她養了一條狗，牠很愛她，她也很愛牠，他們都愛牠"
        );

        // 含行內括號 `（牠）` 於前文末尾
        let _ = sess.reset();
        let _ = sess.paste_text(
            "我的朋友曾新會（心慧）是立委沈伯洋的太太，她養了一條狗，牠很愛她，她也很愛她（牠），",
        );
        let c5_paren = type_chars(&mut sess, "ty mnddo ijty ");
        assert_eq!(
            c5_paren.composed,
            "我的朋友曾新會（心慧）是立委沈伯洋的太太，她養了一條狗，牠很愛她，她也很愛她（牠），他們都愛牠"
        );

        // 4. reset() 須清除已提交前文，絕不洩漏前一句女性複數「她們都是女人」至新句
        let _ = sess.reset();
        let _ = sess.paste_text("我的太太吳玟蓉，我的女兒曹非羽，她們都是女人，");
        let _ = sess.process_key_str("Enter");
        let _ = sess.reset();
        let fresh = type_chars(&mut sess, "ty mnddo hnfijxhf");
        assert_eq!(
            fresh.composed, "他們都很愛我",
            "reset() must clear committed context so prior 她們 does not leak: {:?}",
            fresh.composed
        );

        if loaded_neural {
            ruhi::router::neural_reranker::set_in_process_model(None, 4.5);
            ruhi::router::neural_reranker::set_in_process_r2l_model(None);
        }
    }

    #[test]
    fn test_q_quick_cycle_single_char_no_panic_and_popup_advances() {
        let Some(data_dir) = repo_data_dir() else {
            return;
        };
        let tmp_dir = new_temp_user_dir("q_quick_cycle_single_char");
        let mut cfg = RuhiSessionConfig::default();
        cfg.chinese_keyboard_mode = "auto".to_string();
        cfg.initial_keyboard_mode = "auto".to_string();
        cfg.q_cycle_max = 3;
        cfg.variant_memory_enabled = true;
        cfg.variant_preset = "general".to_string();
        cfg.user_data_dir = tmp_dir.to_string_lossy().to_string();
        let mut sess = RuhiSession::new(&data_dir, cfg);
        isolate_session_user_dir(&mut sess, &tmp_dir);
        sess.ensure_runtime_bindings();

        // 1. Fresh buffer: m + j -> 案; q#1/#2 inline cycle, q#3 opens popup, q#4..#6 advance idx, then quick-select 'a' + Return
        let _ = sess.process_key_str("m");
        let base = sess.process_key_str("j");
        assert_eq!(base.composed, "案");

        let q1 = sess.process_key_str("q");
        assert_eq!(q1.action, "cycle_candidate");
        assert!(!q1.composed.is_empty());

        let q2 = sess.process_key_str("q");
        assert_eq!(q2.action, "cycle_candidate");

        let q3 = sess.process_key_str("q");
        assert_eq!(q3.action, "show_candidate_popup");
        assert!(q3.show_candidates);
        assert!(q3.quick_select_active);

        let q4 = sess.process_key_str("q");
        assert_eq!(q4.action, "show_candidate_popup");
        assert!(q4.show_candidates);
        assert_ne!(q4.candidate_idx, q3.candidate_idx, "q#4 must advance highlight in popup");

        let q5 = sess.process_key_str("q");
        assert_eq!(q5.action, "show_candidate_popup");
        assert_ne!(q5.candidate_idx, q4.candidate_idx, "q#5 must keep advancing highlight in popup");

        let picked = sess.process_key_str("a");
        assert!(!picked.show_candidates);
        let committed = sess.process_key_str("Return");
        assert!(!committed.committed_chunk.is_empty());

        // 2. Comma + single char + q x 6 + quick-select 's' + Return (zero panic)
        let _ = sess.reset();
        for k in ["m", "j", ",", "m", "j", "q", "q", "q", "q", "q", "q", "s", "Return"] {
            let _ = sess.process_key_str(k);
        }

        // 3. Pending path (Left + Right) + q x 6 + 'd' + Return (zero panic & advancing highlight)
        let _ = sess.reset();
        let _ = sess.process_key_str("m");
        let _ = sess.process_key_str("j");
        let _ = sess.process_key_str("Left");
        let _ = sess.process_key_str("Right");
        let pq1 = sess.process_key_str("q");
        assert_eq!(pq1.action, "cycle_candidate");
        let pq2 = sess.process_key_str("q");
        assert_eq!(pq2.action, "cycle_candidate");
        let pq3 = sess.process_key_str("q");
        assert_eq!(pq3.action, "show_candidate_popup");
        assert!(pq3.quick_select_active);
        let pq4 = sess.process_key_str("q");
        assert_eq!(pq4.action, "show_candidate_popup");
        assert_ne!(pq4.candidate_idx, pq3.candidate_idx);
        let _ = sess.process_key_str("d");
        let p_ret = sess.process_key_str("Return");
        assert!(!p_ret.committed_chunk.is_empty());
    }

    #[test]
    fn test_live_headcode_page_down_up_and_select_page2() {
        let Some(data_dir) = repo_data_dir() else {
            return;
        };
        let tmp_dir = new_temp_user_dir("live_hc_paging");
        let mut cfg = RuhiSessionConfig::default();
        cfg.chinese_keyboard_mode = "standard".to_string();
        cfg.initial_keyboard_mode = "standard".to_string();
        cfg.auto_live_headcode_candidates = true;
        cfg.user_data_dir = tmp_dir.to_string_lossy().to_string();
        let mut sess = RuhiSession::new(&data_dir, cfg);
        isolate_session_user_dir(&mut sess, &tmp_dir);
        sess.ensure_runtime_bindings();

        // Standard Daqian: ㄏ='c', ㄅ='1' -> triggers multi-page live headcode candidates (`ㄏㄅ`)
        let _ = sess.process_key_str("c");
        let snap = sess.process_key_str("1");
        assert!(snap.show_candidates, "live headcode 應顯示候選詞");
        let page_sz = snap.page_size.max(1);
        assert!(
            snap.candidates.len() > page_sz,
            "ㄏㄅ 應具備超過一頁候選詞，實得 {}",
            snap.candidates.len()
        );
        assert_eq!(snap.candidate_idx, 0);

        let total = snap.candidates.len();
        let last_page_start = ((total - 1) / page_sz) * page_sz;
        let expected_page2_word = snap.candidates[page_sz].clone();

        // 1. PageDown advances from page 1 -> page 2
        let p2 = sess.process_key_str("PageDown");
        assert!(p2.show_candidates);
        assert_eq!(p2.candidate_idx, page_sz);

        // 2. PageUp returns to page 1
        let p1 = sess.process_key_str("PageUp");
        assert!(p1.show_candidates);
        assert_eq!(p1.candidate_idx, 0);

        // 3. PageUp on page 1 wraps to last page
        let plast = sess.process_key_str("PageUp");
        assert!(plast.show_candidates);
        assert_eq!(plast.candidate_idx, last_page_start);

        // 4. PageDown on last page wraps back to page 1, then PageDown -> page 2 and select first word of page 2
        let wrap1 = sess.process_key_str("PageDown");
        assert_eq!(wrap1.candidate_idx, 0);
        let p2_again = sess.process_key_str("PageDown");
        assert_eq!(p2_again.candidate_idx, page_sz);
        let picked = sess.select_candidate(page_sz);
        assert!(
            picked.composed.contains(&expected_page2_word)
                || picked.committed_chunk.contains(&expected_page2_word),
            "應精準選中第 2 頁候選詞 `{expected_page2_word}`，實得 composed=`{}`, committed=`{}`",
            picked.composed,
            picked.committed_chunk
        );
    }

    #[test]
    fn test_cross_ascii_circumfix_zai_google_wenjianzhong_and_not_zai_google_yixia() {
        let Some(data_dir) = repo_data_dir() else {
            return;
        };
        let tmp_dir = new_temp_user_dir("cross_ascii_zai");
        let mut cfg = RuhiSessionConfig::default();
        cfg.chinese_keyboard_mode = "standard".to_string();
        cfg.initial_keyboard_mode = "standard".to_string();
        cfg.user_data_dir = tmp_dir.to_string_lossy().to_string();
        let mut sess = RuhiSession::new(&data_dir, cfg);
        isolate_session_user_dir(&mut sess, &tmp_dir);
        sess.ensure_runtime_bindings();

        // 1. 模擬「順手回報如喜再」+ `Google` 已進 pending_compose，接續輸入「文件中可以使用游標跟隨的畫面」
        sess.pending_compose = "順手回報如喜再Google".to_string();
        sess.pending_cursor = sess.pending_compose.chars().count();
        sess.pending_syllables = vec![
            Some("ㄕㄨㄣˋ".to_string()),
            Some("ㄕㄡˇ".to_string()),
            Some("ㄏㄨㄟˊ".to_string()),
            Some("ㄅㄠˋ".to_string()),
            Some("ㄖㄨˊ".to_string()),
            Some("ㄒㄧˇ".to_string()),
            Some("ㄗㄞˋ".to_string()),
            None, None, None, None, None, None,
        ];
        sess.pending_segments = vec![(6, 7, "再".to_string(), "ㄗㄞˋ".to_string())];
        sess.pending_pinned.clear();
        for ch in "jp6ru045j/ ".chars() {
            let _ = sess.process_key_str(&ch.to_string());
        }
        let res = sess.commit_all();
        assert!(
            res.committed_chunk.starts_with("順手回報如喜在Google文件中")
                || sess.pending_compose.starts_with("順手回報如喜在Google文件中"),
            "跨 ASCII 環綴應自動修復為「在Google文件中」，實得 committed=`{}`, pending=`{}`",
            res.committed_chunk,
            sess.pending_compose
        );

        // 2. 對比守門：「先查完再Google一下」絕不可誤改為「在」
        let _ = sess.reset();
        sess.pending_compose = "先查完再Google一下".to_string();
        sess.pending_cursor = sess.pending_compose.chars().count();
        sess.pending_syllables = vec![
            Some("ㄒㄧㄢ".to_string()),
            Some("ㄔㄚˊ".to_string()),
            Some("ㄨㄢˊ".to_string()),
            Some("ㄗㄞˋ".to_string()),
            None, None, None, None, None, None,
            Some("ㄧˊ".to_string()),
            Some("ㄒㄧㄚˋ".to_string()),
        ];
        sess.pending_pinned.clear();
        sess.repair_cross_ascii_circumfix_zai();
        assert_eq!(
            sess.pending_compose, "先查完再Google一下",
            "「再Google一下」屬動量結構，絕不可誤改為「在」"
        );

        // 3. 釘選守門：手動釘選「再」絕不可被自動覆寫
        sess.pending_compose = "再Google文件中".to_string();
        sess.pending_cursor = sess.pending_compose.chars().count();
        sess.pending_syllables = vec![
            Some("ㄗㄞˋ".to_string()),
            None, None, None, None, None, None,
            Some("ㄨㄣˊ".to_string()),
            Some("ㄐㄧㄢˋ".to_string()),
            Some("ㄓㄨㄥ".to_string()),
        ];
        sess.pending_pinned.clear();
        sess.pending_pinned.insert(0);
        sess.repair_cross_ascii_circumfix_zai();
        assert_eq!(
            sess.pending_compose, "再Google文件中",
            "使用者手動釘選之「再」絕不可被覆寫"
        );
    }

    #[test]
    fn test_session_auto_mode_f2a_and_f2_followed_by_chinese_or_any_key() {
        let Some(data_dir) = repo_data_dir() else {
            return;
        };
        let tmp_dir = new_temp_user_dir("auto_mode_f2a");
        let mut cfg = RuhiSessionConfig::default();
        cfg.chinese_keyboard_mode = "auto".to_string();
        cfg.initial_keyboard_mode = "auto".to_string();
        cfg.enable_mixed_english = true;
        cfg.user_data_dir = tmp_dir.to_string_lossy().to_string();
        let mut sess = RuhiSession::new(&data_dir, cfg);
        isolate_session_user_dir(&mut sess, &tmp_dir);
        sess.ensure_runtime_bindings();

        // 1. F -> 2 -> A -> Enter
        let _ = sess.process_key_str("F");
        let _ = sess.process_key_str("2");
        let snap = sess.process_key_str("A");
        assert_eq!(snap.composed, "F2A", "typing A after F2 must keep F2");
        let res = sess.process_key_str("Enter");
        assert_eq!(res.committed_chunk, "F2A");

        // 2. F -> 2 -> h n f (很) -> Enter
        let _ = sess.reset();
        let mut committed = String::new();
        for k in ["F", "2", "h", "n", "f"] {
            let s = sess.process_key_str(k);
            committed.push_str(&s.committed_chunk);
        }
        let end = sess.process_key_str("Enter");
        committed.push_str(&end.committed_chunk);
        assert_eq!(committed, "F2很", "F2 followed by Chinese must preserve F2");

        // 3. 我 (x h f) -> F -> 2 -> A -> Enter
        let _ = sess.reset();
        let mut committed = String::new();
        for k in ["x", "h", "f", "F", "2", "A"] {
            let s = sess.process_key_str(k);
            committed.push_str(&s.committed_chunk);
        }
        assert_eq!(
            format!("{}{}", committed, sess.get_state().composed),
            "我F2A",
            "Chinese followed by F2A must preserve both"
        );
        let end = sess.process_key_str("Enter");
        committed.push_str(&end.committed_chunk);
        assert_eq!(committed, "我F2A");
    }

    #[test]
    fn test_session_auto_mode_no_fmad_hijack() {
        let Some(data_dir) = repo_data_dir() else {
            return;
        };
        let tmp_dir = new_temp_user_dir("auto_mode_no_fmad");
        let mut cfg = RuhiSessionConfig::default();
        cfg.chinese_keyboard_mode = "auto".to_string();
        cfg.initial_keyboard_mode = "auto".to_string();
        cfg.enable_mixed_english = true;
        cfg.mixed_english_mode = "contextual_stream".to_string();
        cfg.user_data_dir = tmp_dir.to_string_lossy().to_string();
        let mut sess = RuhiSession::new(&data_dir, cfg);
        isolate_session_user_dir(&mut sess, &tmp_dir);
        sess.ensure_runtime_bindings();

        // 1. 所以F沒有大寫 + Enter
        let mut committed = String::new();
        for ch in "sxhfefFmadeofdyjceef".chars() {
            let s = sess.process_key_str(&ch.to_string());
            committed.push_str(&s.committed_chunk);
        }
        let end = sess.process_key_str("Enter");
        committed.push_str(&end.committed_chunk);
        assert_eq!(committed, "所以F沒有大寫");

        // 2. F + mad + ',' stays "F沒，" inside the input desk
        let _ = sess.reset();
        let mut committed = String::new();
        for ch in "Fmad,".chars() {
            let s = sess.process_key_str(&ch.to_string());
            committed.push_str(&s.committed_chunk);
        }
        let composed = sess.get_state().composed;
        assert_eq!(
            format!("{}{}", committed, composed),
            "F沒，",
            "Fmad, must render as F沒， inside the input desk"
        );

        // 3. Even with legacy poisoned user_western_prefs.json containing "amad": "Amad",
        //    the full sentence must self-heal and never become "有Amad有B".
        let poisoned_dir = new_temp_user_dir("auto_mode_poisoned_amad");
        let poisoned_prefs = poisoned_dir.join("user_western_prefs.json");
        std::fs::write(
            &poisoned_prefs,
            r#"{"version":1,"entries":{"amad":{"candidates":[{"surface":"Amad","count":9,"updated_at":1797693152}],"updated_at":1797693152}}}"#,
        )
        .unwrap();
        let mut cfg2 = RuhiSessionConfig::default();
        cfg2.chinese_keyboard_mode = "auto".to_string();
        cfg2.initial_keyboard_mode = "auto".to_string();
        cfg2.enable_mixed_english = true;
        cfg2.mixed_english_mode = "contextual_stream".to_string();
        cfg2.user_data_dir = poisoned_dir.to_string_lossy().to_string();
        let mut sess2 = RuhiSession::new(&data_dir, cfg2);
        isolate_session_user_dir(&mut sess2, &poisoned_dir);
        sess2.engine.bind_user_western_prefs_path(&poisoned_prefs);
        sess2.ensure_runtime_bindings();

        let mut committed2 = String::new();
        for ch in "eofAmadeofB,eofCmadeofD,eofEmadeofF,eofkmjmadeofdxlf.".chars() {
            let s = sess2.process_key_str(&ch.to_string());
            committed2.push_str(&s.committed_chunk);
        }
        let end2 = sess2.process_key_str("Enter");
        committed2.push_str(&end2.committed_chunk);
        assert_eq!(
            committed2,
            "有A沒有B，有C沒有D，有E沒有F，有看沒有懂。",
            "legacy poisoned Amad pref must not block A沒 split"
        );
    }

    #[test]
    fn test_homocode_config_backward_compat_261220() {
        let legacy_json = r#"{
            "chinese_keyboard_mode": "hsu",
            "initial_keyboard_mode": "hsu",
            "enable_mixed_english": true,
            "western_languages": ["en"]
        }"#;
        let cfg: RuhiSessionConfig =
            serde_json::from_str(legacy_json).expect("legacy config JSON must deserialize");
        assert!(cfg.homocode_mixed_tracks.is_empty());

        let Some(data_dir) = repo_data_dir() else {
            return;
        };
        let sess = RuhiSession::new(&data_dir, cfg);
        let tracks = sess.engine.effective_homocode_tracks();
        assert!(tracks
            .iter()
            .any(|t| t.track == ruhi::router::homocode_lattice::TrackId::ZhHsu));
        assert!(tracks
            .iter()
            .any(|t| t.track == ruhi::router::homocode_lattice::TrackId::En));
        assert!(tracks
            .iter()
            .any(|t| t.track == ruhi::router::homocode_lattice::TrackId::LatinIdent));
        assert!(tracks
            .iter()
            .any(|t| t.track == ruhi::router::homocode_lattice::TrackId::Numeric));
    }

    #[test]
    fn test_homocode_down_arrow_popup_in_session_261220() {
        let Some(data_dir) = repo_data_dir() else {
            return;
        };
        let tmp_dir = new_temp_user_dir("homocode_session_down_arrow");
        let mut cfg = RuhiSessionConfig::default();
        cfg.chinese_keyboard_mode = "hsu".to_string();
        cfg.initial_keyboard_mode = "hsu".to_string();
        cfg.enable_mixed_english = true;
        cfg.mixed_english_mode = "contextual_stream".to_string();
        cfg.user_data_dir = tmp_dir.to_string_lossy().to_string();
        let mut sess = RuhiSession::new(&data_dir, cfg);
        isolate_session_user_dir(&mut sess, &tmp_dir);

        // Type `他` (`ty `) + `沒` (`mad`) inside pending compose
        for ch in "ty mad".chars() {
            sess.process_key_str(&if ch == ' ' { "space".to_string() } else { ch.to_string() });
        }
        // Check `↓` popup on `沒` exposes `mad` as a selectable cross-track homocode candidate
        // and selecting it replaces ONLY `沒` (producing `他mad`, not clobbering `他`).
        let snap_down = sess.process_key_str("Down");
        assert!(
            snap_down.composed.contains('沒'),
            "expected pending compose to contain '沒', got {:?}",
            snap_down.composed
        );
        let mad_idx = snap_down
            .candidates
            .iter()
            .position(|c| c == "mad")
            .unwrap_or_else(|| {
                panic!(
                    "expected 'mad' in session ↓ homocode candidates, got {:?}",
                    snap_down.candidates
                )
            });
        let snap_sel = sess.select_candidate(mad_idx);
        assert_eq!(
            snap_sel.composed, "他mad",
            "selecting 'mad' must replace only '沒' -> '他mad', got {:?}",
            snap_sel.composed
        );
    }

    #[test]
    fn test_homocode_amad_full_sentence_cursor_back_down_arrow_261220() {
        let Some(data_dir) = repo_data_dir() else {
            return;
        };
        let tmp_dir = new_temp_user_dir("homocode_amad_full_sentence");
        let mut cfg = RuhiSessionConfig::default();
        cfg.chinese_keyboard_mode = "auto".to_string();
        cfg.initial_keyboard_mode = "auto".to_string();
        cfg.enable_mixed_english = true;
        cfg.mixed_english_mode = "contextual_stream".to_string();
        cfg.user_data_dir = tmp_dir.to_string_lossy().to_string();

        let type_sentence = |sess: &mut RuhiSession| {
            let keys = "agjcj:Amadcjggjeofxaddgso jo vel nemd,ty madeoflidgxhjtidxm .";
            for ch in keys.chars() {
                let k = if ch == ' ' {
                    "space".to_string()
                } else {
                    ch.to_string()
                };
                sess.process_key_str(&k);
            }
        };

        // 1. `Amad是個...` auto-resolves to `Amad` via Phase 2 contextual homocode arbitration,
        //    and round-trips cleanly via ↓ -> `A沒` -> ↓ -> `Amad` (with `Á` preserved).
        let mut sess = RuhiSession::new(&data_dir, cfg.clone());
        isolate_session_user_dir(&mut sess, &tmp_dir);
        type_sentence(&mut sess);
        let state = sess.get_state();
        let a_idx = state
            .composed
            .chars()
            .position(|c| c == 'A')
            .expect("expected 'A' in composed sentence");
        assert!(
            state.composed.contains("Amad"),
            "expected 'Amad' auto-resolved in composed sentence, got {:?}",
            state.composed
        );
        let expected_amad = state.composed.clone();
        let expected_a_mei = expected_amad.replacen("Amad", "A沒", 1);

        // Round-trip: press ↓ on 'Amad' -> exposes 'A沒' -> restores 'A沒'
        sess.set_cursor_position(a_idx);
        let snap_down_amad = sess.process_key_str("Down");
        let a_mei_idx = snap_down_amad
            .candidates
            .iter()
            .position(|c| c == "A沒")
            .unwrap_or_else(|| {
                panic!(
                    "expected 'A沒' on round-trip ↓ over 'Amad', got {:?}",
                    snap_down_amad.candidates
                )
            });
        let snap_a_mei = sess.select_candidate(a_mei_idx);
        assert_eq!(snap_a_mei.composed, expected_a_mei);

        // Round-trip back: press ↓ on 'A' of 'A沒' -> candidates[0] == 'Amad', preserves 'Á'
        sess.set_cursor_position(a_idx);
        let snap_down_a = sess.process_key_str("Down");
        assert_eq!(
            snap_down_a.candidates.first().map(|s| s.as_str()),
            Some("Amad"),
            "expected 'Amad' at index 0 when pressing ↓ on 'A' of 'A沒', got {:?} | composed={:?} a_idx={} spans={:?} awaiting={:?}",
            snap_down_a.candidates,
            snap_a_mei.composed,
            a_idx,
            sess.pending_homocode_spans,
            sess.pending_split_awaiting_tail
        );
        assert!(
            snap_down_a.candidates.contains(&"Á".to_string()),
            "expected diacritic 'Á' preserved in ↓ candidates, got {:?}",
            snap_down_a.candidates
        );
        let snap_restored = sess.select_candidate(0);
        assert_eq!(snap_restored.composed, expected_amad);

        // 2. Neutral verbal context (`測試：A沒來過台灣`) stays `A沒`; selecting 'Á' on 'A' replaces only 'A'
        let type_neutral = |s: &mut RuhiSession| {
            for ch in "agjcj:Amadlidgxhjtidxm ".chars() {
                let k = if ch == ' ' {
                    "space".to_string()
                } else {
                    ch.to_string()
                };
                s.process_key_str(&k);
            }
        };
        let mut sess2 = RuhiSession::new(&data_dir, cfg.clone());
        isolate_session_user_dir(&mut sess2, &tmp_dir);
        type_neutral(&mut sess2);
        let neutral_before = sess2.get_state().composed;
        assert!(
            neutral_before.contains("A沒"),
            "neutral verbal context must stay 'A沒', got {:?}",
            neutral_before
        );
        let neutral_a_idx = neutral_before.chars().position(|c| c == 'A').unwrap();
        sess2.set_cursor_position(neutral_a_idx);
        let snap_down_a2 = sess2.process_key_str("Down");
        let acute_idx = snap_down_a2
            .candidates
            .iter()
            .position(|c| c == "Á")
            .expect("expected 'Á' in candidates");
        let snap_acute = sess2.select_candidate(acute_idx);
        assert_eq!(snap_acute.composed, neutral_before.replacen("A沒", "Á沒", 1));

        // 3. Pressing ↓ on '沒' (index neutral_a_idx + 1) exposes 'Amad' (and 'mad')
        let mut sess3 = RuhiSession::new(&data_dir, cfg.clone());
        isolate_session_user_dir(&mut sess3, &tmp_dir);
        type_neutral(&mut sess3);
        sess3.set_cursor_position(neutral_a_idx + 1);
        let snap_down_mei = sess3.process_key_str("Down");
        let amad_idx = snap_down_mei
            .candidates
            .iter()
            .position(|c| c == "Amad")
            .unwrap_or_else(|| {
                panic!(
                    "expected 'Amad' when pressing ↓ on '沒' of 'A沒', got {:?}",
                    snap_down_mei.candidates
                )
            });
        assert!(
            snap_down_mei.candidates.contains(&"mad".to_string()),
            "expected 'mad' when pressing ↓ on '沒' of 'A沒', got {:?}",
            snap_down_mei.candidates
        );
        let snap_amad3 = sess3.select_candidate(amad_idx);
        assert_eq!(snap_amad3.composed, neutral_before.replacen("A沒", "Amad", 1));

        // 4. Poison-proof check: selecting 'Amad' must NOT pollute `有A沒有B`
        let _ = sess.reset();
        for ch in "eofAmadeofB".chars() {
            sess.process_key_str(&ch.to_string());
        }
        let s_end = sess.process_key_str("Enter");
        assert!(
            s_end.committed_chunk.contains("有A沒有B"),
            "Amad homocode selection must never poison '有A沒有B', got {:?}",
            s_end.committed_chunk
        );
    }

    #[test]
    fn test_homocode_amad_after_hanzi_with_live_config_261220() {
        let Some(data_dir) = repo_data_dir() else {
            return;
        };
        let tmp_dir = new_temp_user_dir("homocode_amad_live_config");
        let _ = std::fs::write(
            tmp_dir.join("user_western_prefs.json"),
            r#"{"version":1,"entries":{"a":{"candidates":[{"surface":"Á","count":2,"updated_at":1797743996}],"updated_at":1797743996}}}"#,
        );
        let cfg_json = format!(
            r#"{{
                "initial_keyboard_mode": "auto",
                "enabled_keyboard_modes": ["auto", "english", "hsu"],
                "western_languages": ["en", "sa_am"],
                "enable_mixed_english": true,
                "mixed_english_mode": "contextual_stream",
                "mixed_english_min_len": 4,
                "punctuation_commit_mode": "C",
                "space_behavior": "space_only",
                "user_data_dir": "{}"
            }}"#,
            tmp_dir.to_string_lossy().replace('\\', "\\\\")
        );
        let mut sess = RuhiSession::from_config_json(&data_dir, &cfg_json);
        isolate_session_user_dir(&mut sess, &tmp_dir);

        let keys = "agjcj:xhfgn cen rnjcjdgso jo vel nemdAmade vef";
        for ch in keys.chars() {
            let k = if ch == ' ' {
                "space".to_string()
            } else {
                ch.to_string()
            };
            sess.process_key_str(&k);
        }
        let state = sess.get_state();
        assert_eq!(
            state.composed, "測試：我跟新認識的歐洲青年Amad一起",
            "expected auto-resolved '測試：我跟新認識的歐洲青年Amad一起', got {:?}",
            state.composed
        );

        let a_idx = state
            .composed
            .chars()
            .position(|c| c == 'A')
            .expect("expected 'A' in composed sentence");
        sess.set_cursor_position(a_idx);
        let snap_down_amad = sess.process_key_str("Down");
        let a_mei_idx = snap_down_amad
            .candidates
            .iter()
            .position(|c| c == "A沒")
            .unwrap_or_else(|| {
                panic!(
                    "expected 'A沒' on round-trip ↓ over 'Amad', got {:?}",
                    snap_down_amad.candidates
                )
            });
        let snap_a_mei = sess.select_candidate(a_mei_idx);
        assert_eq!(snap_a_mei.composed, "測試：我跟新認識的歐洲青年A沒一起");

        sess.set_cursor_position(a_idx);
        let snap_down = sess.process_key_str("Down");
        assert_eq!(
            snap_down.candidates.first().map(|s| s.as_str()),
            Some("Amad"),
            "expected 'Amad' at index 0 when pressing ↓ on 'A', got {:?}",
            snap_down.candidates
        );
        let snap_amad = sess.select_candidate(0);
        assert_eq!(
            snap_amad.composed, "測試：我跟新認識的歐洲青年Amad一起",
            "expected Amad selection -> '測試：我跟新認識的歐洲青年Amad一起', got {:?}",
            snap_amad.composed
        );

        // Also test known capitalized word `Taiwan` followed directly by `e ` (`一`) + `vef` (`起`)
        let _ = sess.reset();
        for ch in "Taiwane vef".chars() {
            let k = if ch == ' ' {
                "space".to_string()
            } else {
                ch.to_string()
            };
            sess.process_key_str(&k);
        }
        let tw_state = sess.get_state();
        assert_eq!(
            tw_state.composed, "Taiwan一起",
            "expected 'Taiwan一起', got {:?}",
            tw_state.composed
        );
    }

    #[test]
    fn test_multi_clause_oov_western_word_recorded_once_261220() {
        let Some(data_dir) = repo_data_dir() else {
            return;
        };
        let tmp_dir = new_temp_user_dir("multi_clause_oov_once");
        let cfg_json = format!(
            r#"{{
                "initial_keyboard_mode": "auto",
                "enabled_keyboard_modes": ["auto", "english", "hsu"],
                "western_languages": ["en", "sa_am"],
                "enable_mixed_english": true,
                "mixed_english_mode": "contextual_stream",
                "mixed_english_min_len": 4,
                "punctuation_commit_mode": "C",
                "space_behavior": "space_only",
                "user_data_dir": "{}"
            }}"#,
            tmp_dir.to_string_lossy().replace('\\', "\\\\")
        );
        let mut sess = RuhiSession::from_config_json(&data_dir, &cfg_json);
        isolate_session_user_dir(&mut sess, &tmp_dir);

        // 4 clauses containing genuine OOV personal name "Yuktesha"
        let keys = "agjcj:xhfrnjcjYuktesha,ty hnfcehmdtifxmd,cefxyf e hofvjdlid,dyfjydxh hxmcelftym .";
        for ch in keys.chars() {
            let k = if ch == ' ' {
                "space".to_string()
            } else {
                ch.to_string()
            };
            sess.process_key_str(&k);
        }
        let committed = sess.process_key_str("Enter");
        assert!(
            committed.committed_chunk.contains("Yuktesha"),
            "expected committed sentence to contain 'Yuktesha', got {:?}",
            committed.committed_chunk
        );
        let prefs_raw = std::fs::read_to_string(tmp_dir.join("user_western_prefs.json"))
            .expect("expected user_western_prefs.json to exist");
        let prefs_val: serde_json::Value = serde_json::from_str(&prefs_raw).unwrap();
        let yuktesha_count = prefs_val["entries"]["yuktesha"]["candidates"][0]["count"]
            .as_u64()
            .unwrap_or(0);
        assert_eq!(
            yuktesha_count, 1,
            "expected 'yuktesha' count == 1 across 4 clauses, got {yuktesha_count} | prefs={prefs_raw}"
        );
    }

    #[test]
    fn test_indian_boy_amad_he_silva_yiqi_lai_taiwan_261220() {
        let Some(data_dir) = repo_data_dir() else {
            return;
        };
        let tmp_dir = new_temp_user_dir("indian_boy_amad_silva");
        let cfg_json = format!(
            r#"{{
                "initial_keyboard_mode": "auto",
                "enabled_keyboard_modes": ["auto", "english", "hsu"],
                "western_languages": ["en", "sa_am"],
                "enable_mixed_english": true,
                "mixed_english_mode": "contextual_stream",
                "mixed_english_min_len": 4,
                "punctuation_commit_mode": "C",
                "space_behavior": "space_only",
                "user_data_dir": "{}"
            }}"#,
            tmp_dir.to_string_lossy().replace('\\', "\\\\")
        );
        let mut sess = RuhiSession::from_config_json(&data_dir, &cfg_json);
        isolate_session_user_dir(&mut sess, &tmp_dir);

        let type_keys = |s: &mut RuhiSession, seq: &str| {
            for ch in seq.chars() {
                let k = if ch == ' ' {
                    "space".to_string()
                } else {
                    ch.to_string()
                };
                s.process_key_str(&k);
            }
        };
        // 1. 印度籍男孩Amad和(ㄏㄢˋ)他的女朋友Silva一起來台灣。
        type_keys(
            &mut sess,
            "enjdxjjednmdhidAmadhmjty dgsnufpldeofSilvae veflidtidxm .",
        );
        let state = sess.get_state();
        assert!(
            state.composed.starts_with("印度")
                && state
                    .composed
                    .ends_with("男孩Amad和他的女朋友Silva一起來台灣。"),
            "expected auto-resolved '印度[籍/及]男孩Amad和他的女朋友Silva一起來台灣。', got {:?}",
            state.composed
        );

        // 2. Round-trip: cursor to 'Amad' -> Down -> 'A沒' -> Down -> 'Amad'
        let a_idx = state
            .composed
            .chars()
            .position(|c| c == 'A')
            .expect("expected 'A' in composed sentence");
        sess.set_cursor_position(a_idx);
        let snap_down_amad = sess.process_key_str("Down");
        let a_mei_idx = snap_down_amad
            .candidates
            .iter()
            .position(|c| c == "A沒")
            .unwrap_or_else(|| {
                panic!(
                    "expected 'A沒' on round-trip ↓ over 'Amad', got {:?}",
                    snap_down_amad.candidates
                )
            });
        let snap_a_mei = sess.select_candidate(a_mei_idx);
        assert!(
            snap_a_mei.composed.starts_with("印度")
                && snap_a_mei
                    .composed
                    .ends_with("男孩A沒和他的女朋友Silva一起來台灣。"),
            "expected A沒 round-trip, got {:?}",
            snap_a_mei.composed
        );
        sess.set_cursor_position(a_idx);
        let snap_down = sess.process_key_str("Down");
        assert_eq!(
            snap_down.candidates.first().map(|s| s.as_str()),
            Some("Amad"),
            "expected 'Amad' at index 0, got {:?}",
            snap_down.candidates
        );
        let snap_amad = sess.select_candidate(0);
        assert!(
            snap_amad.composed.starts_with("印度")
                && snap_amad
                    .composed
                    .ends_with("男孩Amad和他的女朋友Silva一起來台灣。"),
            "expected Amad replacement, got {:?}",
            snap_amad.composed
        );

        // 3. Ensure neither "silvae" nor "lvae" leaked into user_western_prefs.json
        if let Ok(prefs_raw) = std::fs::read_to_string(tmp_dir.join("user_western_prefs.json")) {
            let prefs_val: serde_json::Value = serde_json::from_str(&prefs_raw).unwrap();
            if let Some(map) = prefs_val["entries"].as_object() {
                assert!(
                    !map.contains_key("silvae"),
                    "silvae must not remain in prefs: {prefs_raw}"
                );
                assert!(
                    !map.contains_key("lvae"),
                    "lvae must not leak into prefs: {prefs_raw}"
                );
            }
        }

        // 4. Negative guards: -ie / -re / Chloe / Zoe stay intact; Juliee / Mikee peel 'e ' -> '一'
        for (seq, expected) in [
            ("Julie veflidlgs", "Julie 起來了"),
            ("Claire veflidlgs", "Claire 起來了"),
            ("Chloe veflidlgs", "Chloe 起來了"),
            ("Zoe veflidlgs", "Zoe 起來了"),
            ("Juliee vef", "Julie一起"),
            ("Mikee vef", "Mike一起"),
        ] {
            let _ = sess.reset();
            type_keys(&mut sess, seq);
            let st = sess.get_state();
            assert_eq!(
                st.composed, expected,
                "seq={seq:?} expected {expected:?}, got {:?}",
                st.composed
            );
        }
    }

    #[test]
    fn test_session_indian_boy_amad_likes_tw_girl_monyo_261220() {
        let _guard = lock_test_runtime();
        let Some(data_dir) = repo_data_dir() else {
            return;
        };
        let tmp_dir = new_temp_user_dir("indian_boy_amad_monyo");
        // Seed user-learned `Monyo` (matches live user_western_prefs.json where `mon` is in lexicon_english.tsv)
        let _ = std::fs::write(
            tmp_dir.join("user_western_prefs.json"),
            r#"{"version":1,"entries":{"monyo":{"candidates":[{"surface":"Monyo","count":1,"updated_at":1797755869}],"updated_at":1797755869}}}"#,
        );
        let cfg_json = format!(
            r#"{{
                "initial_keyboard_mode": "auto",
                "enabled_keyboard_modes": ["auto", "english", "hsu"],
                "western_languages": ["en", "sa_am"],
                "enable_mixed_english": true,
                "mixed_english_mode": "contextual_stream",
                "mixed_english_min_len": 4,
                "punctuation_commit_mode": "C",
                "space_behavior": "space_only",
                "user_data_dir": "{}"
            }}"#,
            tmp_dir.to_string_lossy().replace('\\', "\\\\")
        );
        let mut sess = RuhiSession::from_config_json(&data_dir, &cfg_json);
        isolate_session_user_dir(&mut sess, &tmp_dir);

        let type_keys = |s: &mut RuhiSession, seq: &str| {
            for ch in seq.chars() {
                let k = if ch == ' ' {
                    "space".to_string()
                } else {
                    ch.to_string()
                };
                s.process_key_str(&k);
            }
        };

        // 1. 「有個印度男孩叫做Amad，」（Phase 2 自動消歧）
        type_keys(&mut sess, "eofggsenjdxjnmdhidjewjzxhjAmad");
        let c1 = sess.insert_direct_text("，");
        assert_eq!(
            c1.composed, "有個印度男孩叫做Amad，",
            "clause 1 failed: {:?}",
            c1.composed
        );

        // 2. 「他很喜歡一個台灣小女孩，」
        type_keys(&mut sess, "ty hnfcefhxm edggstidxm cewfnufhid");
        let c2 = sess.insert_direct_text("，");
        assert_eq!(
            c2.composed, "有個印度男孩叫做Amad，他很喜歡一個台灣小女孩，",
            "clause 2 failed: {:?}",
            c2.composed
        );

        // 3. 「她叫做Monyo。」
        type_keys(&mut sess, "ty jewjzxhjMonyo.");
        let state = sess.get_state();
        assert_eq!(
            state.composed, "有個印度男孩叫做Amad，他很喜歡一個台灣小女孩，她叫做Monyo。",
            "full sentence failed: {:?}",
            state.composed
        );

        // 4. 雙向往返：游標移至 'Amad' -> Down -> 切回 'A沒' -> Down -> 選取 Amad
        let a_idx = state
            .composed
            .chars()
            .position(|c| c == 'A')
            .expect("expected 'A' in composed sentence");
        sess.set_cursor_position(a_idx);
        let snap_down_amad = sess.process_key_str("Down");
        let a_mei_idx = snap_down_amad
            .candidates
            .iter()
            .position(|c| c == "A沒")
            .unwrap_or_else(|| {
                panic!(
                    "expected 'A沒' on round-trip ↓ over 'Amad', got {:?}",
                    snap_down_amad.candidates
                )
            });
        let snap_a_mei = sess.select_candidate(a_mei_idx);
        assert_eq!(
            snap_a_mei.composed,
            "有個印度男孩叫做A沒，他很喜歡一個台灣小女孩，她叫做Monyo。"
        );
        sess.set_cursor_position(a_idx);
        let snap_down = sess.process_key_str("Down");
        assert_eq!(
            snap_down.candidates.first().map(|s| s.as_str()),
            Some("Amad"),
            "expected 'Amad' at index 0, got {:?}",
            snap_down.candidates
        );
        let snap_amad = sess.select_candidate(0);
        assert_eq!(
            snap_amad.composed,
            "有個印度男孩叫做Amad，他很喜歡一個台灣小女孩，她叫做Monyo。",
            "Amad replacement failed: {:?}",
            snap_amad.composed
        );
    }

    #[test]
    fn test_contextual_homocode_male_name_amad_vs_you_a_meiyou_b_261220() {
        let _guard = lock_test_runtime();
        let Some(data_dir) = repo_data_dir() else {
            return;
        };
        let tmp_dir = new_temp_user_dir("contextual_homocode_male_name_amad");
        let _ = std::fs::write(
            tmp_dir.join("user_western_prefs.json"),
            r#"{"version":1,"entries":{"monyo":{"candidates":[{"surface":"Monyo","count":1,"updated_at":1797755869}],"updated_at":1797755869}}}"#,
        );
        let cfg_json = format!(
            r#"{{
                "initial_keyboard_mode": "auto",
                "enabled_keyboard_modes": ["auto", "english", "hsu"],
                "western_languages": ["en", "sa_am"],
                "enable_mixed_english": true,
                "mixed_english_mode": "contextual_stream",
                "mixed_english_min_len": 4,
                "punctuation_commit_mode": "C",
                "space_behavior": "space_only",
                "user_data_dir": "{}"
            }}"#,
            tmp_dir.to_string_lossy().replace('\\', "\\\\")
        );
        let mut sess = RuhiSession::from_config_json(&data_dir, &cfg_json);
        isolate_session_user_dir(&mut sess, &tmp_dir);

        let type_keys = |s: &mut RuhiSession, seq: &str| {
            for ch in seq.chars() {
                let k = if ch == ' ' {
                    "space".to_string()
                } else {
                    ch.to_string()
                };
                s.process_key_str(&k);
            }
        };

        // 1. 「一個歐洲菜市場男性名Amad這個字裡有A沒有B。」 — single pass, zero manual picks
        let _ = sess.reset();
        type_keys(
            &mut sess,
            "edggso jo aijcjvkdnmdceljmeldAmadjgjggjzjlefeofAmadeofB.",
        );
        assert_eq!(
            sess.get_state().composed,
            "一個歐洲菜市場男性名Amad這個字裡有A沒有B。",
            "male-name Amad + 有A沒有B single-pass failed"
        );

        // 2. 「Amad這個字裡有A沒有B。」 — right strong nominal alone
        let _ = sess.reset();
        type_keys(&mut sess, "AmadjgjggjzjlefeofAmadeofB.");
        assert_eq!(
            sess.get_state().composed,
            "Amad這個字裡有A沒有B。",
            "metalinguistic Amad這個字裡 single-pass failed"
        );

        // 3. Full cross-clause double-Amad sentence with Monyo
        let _ = sess.reset();
        type_keys(&mut sess, "eofggsenjdxjnmdhidmeldjewjAmad");
        let _ = sess.insert_direct_text("，");
        type_keys(&mut sess, "ty hnfcefhxm edggsmeldjewjMonyodstidxm cewfnufhid");
        let _ = sess.insert_direct_text("，");
        type_keys(&mut sess, "jgjggscewfnufhid eefhnfcefhxm jgjggsenjdxjnmdhidAmad.");
        assert_eq!(
            sess.get_state().composed,
            "有個印度男孩名叫Amad，他很喜歡一個名叫Monyo的台灣小女孩，這個小女孩也很喜歡這個印度男孩Amad。",
            "double-Amad Monyo sentence single-pass failed"
        );

        // 4. Negative guards: MUST stay split!
        for (seq, expected) in [
            ("xhfdspldeofAmadlid", "我的朋友A沒來"),
            ("enjdxjnmdhidAmadeoflid", "印度男孩A沒有來"),
            ("eofAmad?", "有A沒？"),
            ("sxhfefFmadeofdyjceef", "所以F沒有大寫"),
            (
                "eofAmadeofB,eofCmadeofD,eofEmadeofF,eofkmjmadeofdxlf.",
                "有A沒有B，有C沒有D，有E沒有F，有看沒有懂。",
            ),
        ] {
            let _ = sess.reset();
            for ch in seq.chars() {
                if ch == ',' {
                    sess.insert_direct_text("，");
                } else {
                    sess.process_key_str(&ch.to_string());
                }
            }
            assert_eq!(
                sess.get_state().composed,
                expected,
                "negative guard seq={seq:?} failed"
            );
        }
    }

    #[test]
    fn test_glm_reload_epoch_backward_compat() {
        let legacy_json = r#"{"chinese_keyboard_mode":"hsu","enable_neural_reranker":true}"#;
        let cfg: RuhiSessionConfig = serde_json::from_str(legacy_json).unwrap();
        assert!(cfg.enable_neural_reranker);
        assert_eq!(cfg.glm_reload_epoch, 0);

        let updated_json = r#"{"chinese_keyboard_mode":"hsu","enable_neural_reranker":true,"glm_reload_epoch":7}"#;
        let cfg2: RuhiSessionConfig = serde_json::from_str(updated_json).unwrap();
        assert_eq!(cfg2.glm_reload_epoch, 7);
    }

    #[test]
    fn test_android_two_mode_auto_with_prefer_standard_261222() {
        let _guard = lock_test_runtime();
        let Some(data_dir) = repo_data_dir() else {
            return;
        };
        let tmp_dir = new_temp_user_dir("android_auto_prefer_std");
        let mut cfg = RuhiSessionConfig::default();
        cfg.user_data_dir = tmp_dir.to_string_lossy().to_string();
        cfg.chinese_keyboard_mode = "auto".to_string();
        cfg.initial_keyboard_mode = "auto".to_string();
        cfg.enable_mixed_english = true;
        cfg.auto_prefer_standard = true;
        let mut sess = RuhiSession::new(&data_dir, cfg);
        isolate_session_user_dir(&mut sess, &tmp_dir);

        let init = sess.get_state();
        assert_eq!(init.keyboard_mode, "auto");
        assert_eq!(init.mode_badge, "通");
        assert!(sess.engine.auto_prefer_standard);

        let en = sess.toggle_mode();
        assert_eq!(en.keyboard_mode, "english");
        assert_eq!(en.mode_badge, "歐");

        let back = sess.toggle_mode();
        assert_eq!(back.keyboard_mode, "auto");
        assert_eq!(back.mode_badge, "通");
        assert!(sess.engine.auto_prefer_standard);

        // Direct Daikien 1st-tone word (w0u  -> 天)
        let _ = sess.reset();
        let zh = type_chars(&mut sess, "w0u ");
        assert_eq!(zh.composed, "天", "auto+prefer_standard Daikien w0u  failed: {:?}", zh.composed);

        // Direct Daikien 1st-tone syllable (gj  -> 書)
        let _ = sess.reset();
        let shu = type_chars(&mut sess, "gj ");
        assert_eq!(shu.composed, "書", "auto+prefer_standard Daikien gj  failed: {:?}", shu.composed);

        // English words stay intact
        for word in ["hello", "claude"] {
            let _ = sess.reset();
            let got = type_chars(&mut sess, word);
            assert_eq!(got.composed, word, "auto+prefer_standard English {word:?} failed: {:?}", got.composed);
        }

        drop(sess);
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_session_pdf_dang_after_chinese_and_ascii_261223() {
        let _guard = lock_test_runtime();
        let mut sess = make_session();

        let _ = sess.paste_text("我每次打什麼pdf");
        let s1 = type_chars(&mut sess, "dkf");
        assert!(
            s1.composed.ends_with("我每次打什麼pdf檔"),
            "expected 我每次打什麼pdf檔, got {:?}",
            s1.composed
        );

        let _ = sess.reset();
        let _ = sess.paste_text("附上SVG ");
        let s2 = type_chars(&mut sess, "dkf");
        assert!(
            s2.composed.ends_with("附上SVG 檔"),
            "expected 附上SVG 檔, got {:?}",
            s2.composed
        );

        let _ = sess.reset();
        let _ = sess.paste_text("支持KMT");
        let s3 = type_chars(&mut sess, "dkf");
        assert!(
            s3.composed.ends_with("支持KMT黨"),
            "expected 支持KMT黨, got {:?}",
            s3.composed
        );
    }

    #[test]
    fn test_session_auto_zero_switch_pdf_dang_261223() {
        let _guard = lock_test_runtime();
        let mut sess = make_session();
        let _ = sess.set_keyboard_mode("auto");
        sess.engine.enable_mixed_english = true;
        let s1 = type_chars(&mut sess, "pdfdkf");
        assert_eq!(s1.composed, "PDF檔", "expected PDF檔, got {:?}", s1.composed);

        let _ = sess.reset();
        let s2 = type_chars(&mut sess, "dgspdfdkf");
        assert_eq!(s2.composed, "的PDF檔", "expected 的PDF檔, got {:?}", s2.composed);
    }
}
