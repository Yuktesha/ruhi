use ruhi::engine::{EngineMode, EngineResponse};
use ruhi::router::geo_hierarchy::CjkGeoHierarchy;
use ruhi::router::MorphemeOntology;
use ruhi::RuhiEngine;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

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
        }
    }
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
}

pub type AndroidEngineSnapshot = RuhiSessionSnapshot;

pub struct RuhiSession {
    pub engine: RuhiEngine,
    data_dir: String,
    user_data_dir: String,
    pending_compose: String,
    pending_cursor: usize,
    pending_segments: Vec<(usize, usize)>,
    pending_syllables: Vec<Option<String>>,
    pending_sel_anchor: Option<usize>,
    pending_cand_active: bool,
    pending_cand_range: (usize, usize),
    pending_cand_list: Vec<String>,
    pending_cand_idx: usize,
    insert_mode: bool,
    punctuation_commit_mode: String,
    fed_left_ctx_signature: String,
    has_explicit_enabled_modes: bool,
    mount_extensions: bool,
    bound_runtime_engine_key: usize,
    mounted_extensions_key: usize,
    neural_reranker_configured: bool,
    korean_dubeolsik_enabled: bool,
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
        engine.bind_user_western_prefs_path(&dir_path.join("user_western_prefs.json"));
        let user_dict_path = dir_path.join("user_dict.tsv");
        if user_dict_path.is_file() {
            let _ = engine.lexicon.load_tsv(&user_dict_path, "user");
        }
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
            }
            self.bound_runtime_engine_key = key;
        }
        if self.engine.korean.is_dubeolsik_mode() != self.korean_dubeolsik_enabled {
            self.engine
                .korean
                .set_dubeolsik_mode(self.korean_dubeolsik_enabled);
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
                let active_cn = if matches!(init_norm.as_str(), "standard" | "et26" | "pinyin")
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

        let punct_mode = normalize_punct_mode(&config.punctuation_commit_mode);
        let mount_extensions = config.mount_extensions;
        let korean_dubeolsik_enabled = is_korean_dubeolsik_layout(&config.korean_layout);
        let mut session = Self {
            engine,
            data_dir: data_dir.to_string(),
            user_data_dir: trimmed_user_dir,
            pending_compose: String::new(),
            pending_cursor: 0,
            pending_segments: Vec::new(),
            pending_syllables: Vec::new(),
            pending_sel_anchor: None,
            pending_cand_active: false,
            pending_cand_range: (0, 0),
            pending_cand_list: Vec::new(),
            pending_cand_idx: 0,
            insert_mode: true,
            punctuation_commit_mode: punct_mode,
            fed_left_ctx_signature: String::new(),
            has_explicit_enabled_modes,
            mount_extensions,
            bound_runtime_engine_key: 0,
            mounted_extensions_key: 0,
            neural_reranker_configured: false,
            korean_dubeolsik_enabled,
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
        self.engine.tilde_toggle_mode = if config.tilde_toggle_mode.trim().is_empty() {
            default_tilde_mode()
        } else {
            config.tilde_toggle_mode.trim().to_string()
        };
        self.engine.shift_space_toggle_fullwidth = config.shift_space_toggle_fullwidth;
        self.engine.enable_mixed_english = config.enable_mixed_english;
        self.punctuation_commit_mode = normalize_punct_mode(&config.punctuation_commit_mode);
        // 僅掛載注音（許氏／標準大千／倚天26）與歐文時預設使用 user_abbrev；桌面端可切換 aux_ime
        self.engine.backtick_inline_mode = normalize_backtick_inline_mode(&config.backtick_inline_mode);
        ruhi::router::variant_prefs::set_runtime_config(
            config.variant_memory_enabled,
            &config.variant_preset,
        );
        self.engine.set_classical_mode(
            ruhi::router::ClassicalRegisterMode::from_config_str(&config.classical_mode),
        );
        self.korean_dubeolsik_enabled = is_korean_dubeolsik_layout(&config.korean_layout);
        self.engine
            .korean
            .set_dubeolsik_mode(self.korean_dubeolsik_enabled);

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
        // 若設定檔指定了外掛神經重排 sidecar 執行檔或模型路徑（例如 macOS .app 套件內部路徑），同步更新路由路徑
        let exe_trimmed = config.neural_reranker_exe_path.trim();
        let model_trimmed = config.neural_reranker_model_path.trim();
        if !exe_trimmed.is_empty() || !model_trimmed.is_empty() {
            let exe_opt = (!exe_trimmed.is_empty()).then(|| PathBuf::from(exe_trimmed));
            let model_opt = (!model_trimmed.is_empty()).then(|| PathBuf::from(model_trimmed));
            ruhi::router::neural_reranker::set_sidecar_paths(exe_opt, model_opt);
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
    }

    pub fn apply_config(&mut self, config: RuhiSessionConfig) -> RuhiSessionSnapshot {
        self.apply_config_internal(config, true);
        let resp = self.engine.build_response("apply_config", "");
        self.snapshot_from_response(&resp)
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
        for &(s, e) in &self.pending_segments {
            if e <= at {
                next.push((s, e));
            } else if s >= end_removed {
                let ns = s - removed + inserted;
                let ne = e - removed + inserted;
                if ne > ns {
                    next.push((ns, ne));
                }
            }
        }
        self.pending_segments = next;
    }

    fn clear_pending_candidates(&mut self) {
        self.pending_cand_active = false;
        self.pending_cand_range = (0, 0);
        self.pending_cand_list.clear();
        self.pending_cand_idx = 0;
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

    fn open_pending_candidates(&mut self, prefer_word: bool) -> bool {
        let chars: Vec<char> = self.pending_compose.chars().collect();
        if chars.is_empty() {
            return false;
        }
        self.sync_pending_syllables_len();
        let cur = self.pending_cursor.min(chars.len());
        let manual = self.pending_selection_range();

        let (start, end, cands) = if let Some((s, e)) = manual {
            let word: String = chars[s..e].iter().collect();
            let is_west = chars[s..e].iter().all(|&c| {
                c.is_ascii_alphabetic()
                    || ruhi::western::WesternEngine::strip_char_diacritic(c).is_ascii_alphabetic()
            });
            let mut list = if is_west {
                let single = if e - s == 1 { Some(chars[s]) } else { None };
                self.engine.western.lookup_down_arrow_candidates(&word, single)
            } else if e - s == 1 {
                let bpm = self.pending_syllables.get(s).and_then(|x| x.as_deref());
                self.engine
                    .lexicon
                    .lookup_char_candidates_with_bpm(chars[s], bpm)
            } else {
                let sub_syls: Vec<&str> = self.pending_syllables[s..e]
                    .iter()
                    .filter_map(|x| x.as_deref())
                    .collect();
                let bpm_seq = (sub_syls.len() == (e - s)).then(|| sub_syls.join(" "));
                let mut wc = self
                    .engine
                    .lexicon
                    .lookup_word_homophones_with_bpm(&word, bpm_seq.as_deref());
                if wc.is_empty() {
                    let bpm = self.pending_syllables.get(s).and_then(|x| x.as_deref());
                    wc = self
                        .engine
                        .lexicon
                        .lookup_char_candidates_with_bpm(chars[s], bpm);
                }
                wc
            };
            if !list.iter().any(|x| x == &word) && !list.is_empty() {
                list.insert(0, word);
            }
            (s, e, list)
        } else {
            let target_idx = if cur < chars.len() {
                if chars[cur].is_whitespace() && cur > 0 {
                    let mut i = cur;
                    while i > 0 && chars[i].is_whitespace() {
                        i -= 1;
                    }
                    i
                } else {
                    cur
                }
            } else {
                let mut i = chars.len() - 1;
                while i > 0 && chars[i].is_whitespace() {
                    i -= 1;
                }
                i
            };

            let ch = chars[target_idx];
            // Check punctuation variants first
            let punct_cands: Option<Vec<String>> = match ch {
                '，' | ',' => Some(vec!["，".into(), "、".into(), ",".into(), "﹐".into()]),
                '、' => Some(vec!["、".into(), "，".into(), ",".into()]),
                '。' | '.' => Some(vec!["。".into(), "……".into(), "…".into(), ".".into(), "．".into()]),
                '？' | '?' => Some(vec!["？".into(), "?".into(), "⁇".into(), "⁈".into()]),
                '！' | '!' => Some(vec!["！".into(), "!".into(), "‼".into(), "⁉".into()]),
                '：' | ':' => Some(vec!["：".into(), ":".into(), "；".into(), ";".into()]),
                '；' | ';' => Some(vec!["；".into(), ";".into(), "：".into(), ":".into()]),
                '…' | '⋯' => Some(vec!["……".into(), "…".into(), "⋯".into(), "...".into()]),
                '「' | '『' => Some(vec!["「".into(), "『".into(), "《".into(), "【".into(), "（".into()]),
                '」' | '』' => Some(vec!["」".into(), "』".into(), "》".into(), "】".into(), "）".into()]),
                '（' | '(' => Some(vec!["（".into(), "(".into(), "【".into(), "〔".into(), "「".into()]),
                '）' | ')' => Some(vec!["）".into(), ")".into(), "】".into(), "〕".into(), "」".into()]),
                _ => None,
            };

            if let Some(pc) = punct_cands {
                (target_idx, target_idx + 1, pc)
            } else {
                // If prefer_word (Up arrow), try multi-char word homophones for the segment containing target_idx first
                let seg_match = if prefer_word {
                    self.pending_segments
                        .iter()
                        .copied()
                        .find(|&(s, e)| target_idx >= s && target_idx < e && e <= chars.len() && e - s >= 2)
                } else {
                    None
                };

                if let Some((s, e)) = seg_match {
                    let word: String = chars[s..e].iter().collect();
                    let sub_syls: Vec<&str> = self.pending_syllables[s..e]
                        .iter()
                        .filter_map(|x| x.as_deref())
                        .collect();
                    let bpm_seq = (sub_syls.len() == (e - s)).then(|| sub_syls.join(" "));
                    let mut wc = self
                        .engine
                        .lexicon
                        .lookup_word_homophones_with_bpm(&word, bpm_seq.as_deref());
                    if wc.len() > 1 {
                        if !wc.iter().any(|x| x == &word) {
                            wc.insert(0, word);
                        }
                        (s, e, wc)
                    } else {
                        let bpm = self.pending_syllables.get(target_idx).and_then(|x| x.as_deref());
                        let cc = self.engine.lexicon.lookup_char_candidates_with_bpm(ch, bpm);
                        (target_idx, target_idx + 1, cc)
                    }
                } else {
                    let bpm = self.pending_syllables.get(target_idx).and_then(|x| x.as_deref());
                    let mut cc = self.engine.lexicon.lookup_char_candidates_with_bpm(ch, bpm);
                    // Also prepend multi-char word homophones on Down if a 2-char segment starts at target_idx?
                    // Keep Down clean single-char homophones (exact match with Windows Down!), and if empty try Western!
                    if cc.is_empty()
                        && (ch.is_ascii_alphabetic()
                            || ruhi::western::WesternEngine::strip_char_diacritic(ch)
                                .is_ascii_alphabetic())
                    {
                        let mut ws = target_idx;
                        while ws > 0
                            && (chars[ws - 1].is_ascii_alphabetic()
                                || ruhi::western::WesternEngine::strip_char_diacritic(chars[ws - 1])
                                    .is_ascii_alphabetic())
                        {
                            ws -= 1;
                        }
                        let mut we = target_idx + 1;
                        while we < chars.len()
                            && (chars[we].is_ascii_alphabetic()
                                || ruhi::western::WesternEngine::strip_char_diacritic(chars[we])
                                    .is_ascii_alphabetic())
                        {
                            we += 1;
                        }
                        let wword: String = chars[ws..we].iter().collect();
                        cc = self
                            .engine
                            .western
                            .lookup_down_arrow_candidates(&wword, Some(ch));
                        if !cc.is_empty() {
                            self.pending_sel_anchor = None;
                            self.pending_cand_active = true;
                            self.pending_cand_range = (ws, we);
                            self.pending_cand_list = cc;
                            self.pending_cand_idx = 0;
                            self.pending_cursor = ws;
                            return true;
                        }
                    }
                    (target_idx, target_idx + 1, cc)
                }
            }
        };

        if cands.is_empty() {
            return false;
        }
        self.pending_sel_anchor = None;
        self.pending_cand_active = true;
        self.pending_cand_range = (start, end);
        self.pending_cand_list = cands;
        self.pending_cand_idx = 0;
        self.pending_cursor = start;
        true
    }

    fn apply_pending_candidate(&mut self, idx: usize) -> bool {
        if !self.pending_cand_active || idx >= self.pending_cand_list.len() {
            return false;
        }
        let chosen = self.pending_cand_list[idx].clone();
        let (s, e) = self.pending_cand_range;
        let len = self.pending_char_len();
        let rs = s.min(len);
        let re = e.min(len);
        if re > rs {
            let sb = Self::char_to_byte_idx(&self.pending_compose, rs);
            let eb = Self::char_to_byte_idx(&self.pending_compose, re);
            let chosen_len = chosen.chars().count();
            self.pending_compose.replace_range(sb..eb, &chosen);
            self.shift_pending_segments(rs, re - rs, chosen_len);
            self.shift_pending_syllables(rs, re - rs, chosen_len);
            self.pending_cursor = (rs + chosen_len).min(self.pending_char_len());
        }
        self.clear_pending_candidates();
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
        for &(s, e) in &self.pending_segments {
            if s < total && e <= total && s < e {
                bset.insert(s);
                bset.insert(e);
                for item in covered.iter_mut().take(e).skip(s) {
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

    fn engine_has_active_buffer(&self) -> bool {
        !self.engine.composed_sentence.is_empty()
            || self.engine.fsm.has_pending()
            || !self.engine.raw_ascii_buffer.is_empty()
            || ruhi::pinyin::has_buffer(self.engine.symbol_tree_key())
            || self.engine.inline_longkan_active
            || self.engine.mode != EngineMode::Normal
            || self.engine.is_backslash_escape_pending()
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
        let (segment, seg_bounds, eng_syls, eng_cur) = if ruhi::pinyin::has_buffer(self.engine.symbol_tree_key()) {
            let s = ruhi::pinyin::active_commit_text(self.engine.symbol_tree_key());
            let c = s.chars().count();
            (s, Vec::new(), Vec::new(), c)
        } else if !self.engine.composed_sentence.is_empty() {
            let s = self.engine.composed_sentence.clone();
            let bounds: Vec<(usize, usize)> = self
                .engine
                .segments
                .iter()
                .map(|n| (n.start_idx, n.end_idx))
                .collect();
            let syls: Vec<Option<String>> = if self.engine.fsm.syllables.len() == s.chars().count() {
                self.engine
                    .fsm
                    .syllables
                    .iter()
                    .map(|sy| Some(sy.bopomofo_display()))
                    .collect()
            } else {
                Vec::new()
            };
            let c = self.engine.cursor_pos.min(s.chars().count());
            (s, bounds, syls, c)
        } else if !self.engine.raw_ascii_buffer.is_empty() {
            let s = self.engine.raw_ascii_buffer.clone();
            let c = s.chars().count();
            (s, Vec::new(), Vec::new(), c)
        } else {
            (String::new(), Vec::new(), Vec::new(), 0)
        };
        if !segment.is_empty() {
            let insert_at = self.pending_cursor.min(self.pending_char_len());
            self.engine.capture_sentence_revision_before_commit("");
            self.engine.record_committed(&segment);
            self.splice_into_pending(&segment);
            for (s, e) in seg_bounds {
                if e > s {
                    self.pending_segments.push((insert_at + s, insert_at + e));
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
            self.pending_cursor = (insert_at + eng_cur).min(self.pending_char_len());
            self.engine.flush_user_cache_lm();
            self.engine.flush_user_variant_prefs();
            self.engine.flush_user_western_prefs();
        }
        self.engine.reset_buffer();
        self.engine.mode = EngineMode::Normal;
    }

    fn take_all_combined(&mut self, tail_chunk: &str) -> String {
        if !tail_chunk.is_empty() {
            self.splice_into_pending(tail_chunk);
        }
        let out = std::mem::take(&mut self.pending_compose);
        self.pending_cursor = 0;
        self.pending_segments.clear();
        self.pending_syllables.clear();
        self.pending_sel_anchor = None;
        self.clear_pending_candidates();
        self.fed_left_ctx_signature.clear();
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

    fn finalize_engine_response(&mut self, mut resp: EngineResponse) -> RuhiSessionSnapshot {
        if resp.action == "commit_enter" {
            let full = self.take_all_combined(&resp.committed_chunk);
            self.flush_user_prefs();
            resp.committed_chunk = full;
        } else if resp.action == "commit_punctuation" && !resp.committed_chunk.is_empty() {
            let (action, committed) = self.apply_punctuation_commit_policy(&resp.committed_chunk);
            resp.action = action;
            resp.committed_chunk = committed;
        } else if !resp.committed_chunk.is_empty() && !self.pending_compose.is_empty() {
            self.splice_into_pending(&resp.committed_chunk);
            resp.committed_chunk.clear();
            resp.action = "update_preedit".to_string();
        }
        self.snapshot_from_response(&resp)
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

    pub fn process_key_str(&mut self, key_str: &str) -> RuhiSessionSnapshot {
        self.ensure_runtime_bindings();
        if self.pending_cand_active && !self.pending_cand_list.is_empty() {
            let total = self.pending_cand_list.len();
            let page_sz = self.engine.candidate_page_size().max(1);
            if matches!(key_str, "Escape" | "escape") {
                self.clear_pending_candidates();
                let resp = self.engine.build_response("close_candidates", "");
                return self.snapshot_from_response(&resp);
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
                    self.pending_cand_idx = (self.pending_cand_idx + 1) % total;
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
                _ => {
                    self.clear_pending_candidates();
                }
            }
        }
        if self.is_popup_candidate_modal_active() {
            if matches!(key_str, "Escape" | "escape") {
                self.engine.mode = EngineMode::Normal;
                self.engine.candidate_target_range = None;
                self.engine.candidate_cycle_idx = 0;
                if !self.engine.is_english_keyboard_mode() && !self.engine.is_latin_mode {
                    self.engine.update_active_candidates();
                }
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
                    let resp = self.engine.build_response("update_candidate", "");
                    return self.snapshot_from_response(&resp);
                }
            }
            if key_str.chars().count() == 1 {
                let ch = key_str.chars().next().unwrap();
                if let Some(target_idx) = self.engine.resolve_menu_quick_select_idx(ch, true) {
                    if self.engine.select_candidate(target_idx).is_some() {
                        self.engine.mode = EngineMode::Normal;
                        let resp = self.engine.build_response("update_candidate", "");
                        return self.snapshot_from_response(&resp);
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
                // 非導航鍵且非快選鍵：關閉候選窗並交由常規打字流程處理
                self.engine.mode = EngineMode::Normal;
                self.engine.candidate_target_range = None;
            }
        }

        if matches!(key_str, "Insert" | "insert") {
            if self.has_buffer() {
                self.insert_mode = !self.insert_mode;
                let resp = self.engine.build_response("toggle_insert_mode", "");
                return self.snapshot_from_response(&resp);
            }
            let resp = self.engine.build_response("none", "");
            return self.snapshot_from_response(&resp);
        }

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

        // 整句跨子句／標點／詞界移動（當緩衝區包含 pending_compose 時，統一收攏並跨整句精準移動與選取）
        if self.has_buffer()
            && !self.pending_compose.is_empty()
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

        if !self.engine_has_active_buffer() && !self.pending_compose.is_empty() {
            match key_str {
                "Enter" | "Return" | "enter" | "return" => return self.commit_all(),
                "BackSpace" | "backspace" | "\x08" => {
                    if let Some((s, e)) = self.pending_selection_range() {
                        self.remove_pending_range(s, e);
                        let resp = self.engine.build_response("backspace_pending", "");
                        return self.snapshot_from_response(&resp);
                    }
                    if self.pending_cursor > 0 {
                        let target = self.pending_cursor - 1;
                        if self.remove_pending_char_at(target) {
                            self.pending_cursor -= 1;
                        }
                        let resp = self.engine.build_response("backspace_pending", "");
                        return self.snapshot_from_response(&resp);
                    }
                    let resp = self.engine.build_response("none", "");
                    return self.snapshot_from_response(&resp);
                }
                "Ctrl+BackSpace" | "Ctrl+backspace" | "ctrl+backspace" => {
                    if let Some((s, e)) = self.pending_selection_range() {
                        self.remove_pending_range(s, e);
                        let resp = self.engine.build_response("backspace_pending", "");
                        return self.snapshot_from_response(&resp);
                    }
                    let cur = self.pending_cursor;
                    let prev_w = self.find_pending_prev_word();
                    if cur > prev_w {
                        self.remove_pending_range(prev_w, cur);
                        let resp = self.engine.build_response("backspace_pending", "");
                        return self.snapshot_from_response(&resp);
                    }
                    let resp = self.engine.build_response("none", "");
                    return self.snapshot_from_response(&resp);
                }
                "Delete" | "delete" => {
                    if let Some((s, e)) = self.pending_selection_range() {
                        self.remove_pending_range(s, e);
                        let resp = self.engine.build_response("delete_pending", "");
                        return self.snapshot_from_response(&resp);
                    }
                    let cur = self.pending_cursor;
                    if self.remove_pending_char_at(cur) {
                        let resp = self.engine.build_response("delete_pending", "");
                        return self.snapshot_from_response(&resp);
                    }
                    let resp = self.engine.build_response("none", "");
                    return self.snapshot_from_response(&resp);
                }
                "Ctrl+Delete" | "Ctrl+delete" | "ctrl+delete" => {
                    if let Some((s, e)) = self.pending_selection_range() {
                        self.remove_pending_range(s, e);
                        let resp = self.engine.build_response("delete_pending", "");
                        return self.snapshot_from_response(&resp);
                    }
                    let cur = self.pending_cursor;
                    let next_w = self.find_pending_next_word();
                    if next_w > cur {
                        self.remove_pending_range(cur, next_w);
                        let resp = self.engine.build_response("delete_pending", "");
                        return self.snapshot_from_response(&resp);
                    }
                    let resp = self.engine.build_response("none", "");
                    return self.snapshot_from_response(&resp);
                }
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
                "Down" | "down" => {
                    if self.open_pending_candidates(false) {
                        let resp = self.engine.build_response("show_candidate_popup", "");
                        return self.snapshot_from_response(&resp);
                    }
                    let resp = self.engine.build_response("none", "");
                    return self.snapshot_from_response(&resp);
                }
                "Up" | "up" => {
                    if self.open_pending_candidates(true) {
                        let resp = self.engine.build_response("show_candidate_popup", "");
                        return self.snapshot_from_response(&resp);
                    }
                    let resp = self.engine.build_response("none", "");
                    return self.snapshot_from_response(&resp);
                }
                "Escape" | "escape" => return self.reset(),
                _ => {}
            }
        }

        if self.has_buffer()
            && !self.is_popup_candidate_modal_active()
            && matches!(key_str, "Home" | "home" | "End" | "end")
        {
            self.consolidate_engine_to_pending();
            if matches!(key_str, "Home" | "home") {
                self.pending_cursor = 0;
                let resp = self.engine.build_response("cursor_home_pending", "");
                return self.snapshot_from_response(&resp);
            } else {
                self.pending_cursor = self.pending_char_len();
                let resp = self.engine.build_response("cursor_end_pending", "");
                return self.snapshot_from_response(&resp);
            }
        }

        if self.engine_has_active_buffer()
            && !self.pending_compose.is_empty()
            && !self.is_popup_candidate_modal_active()
        {
            if matches!(key_str, "Left" | "left")
                && self.engine.cursor_pos == 0
                && !self.engine.fsm.has_pending()
            {
                self.consolidate_engine_to_pending();
                if self.pending_cursor > 0 {
                    self.pending_cursor -= 1;
                }
                let resp = self.engine.build_response("cursor_left_pending", "");
                return self.snapshot_from_response(&resp);
            }
            if matches!(key_str, "BackSpace" | "backspace" | "\x08")
                && self.engine.cursor_pos == 0
                && !self.engine.fsm.has_pending()
                && !self.engine.is_english_keyboard_mode()
                && !self.engine.is_latin_mode
            {
                if self.pending_cursor > 0 {
                    let target = self.pending_cursor - 1;
                    if self.remove_pending_char_at(target) {
                        self.pending_cursor -= 1;
                    }
                }
                let resp = self.engine.build_response("backspace_pending", "");
                return self.snapshot_from_response(&resp);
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
                self.engine.record_committed(left_slice);
                self.fed_left_ctx_signature = left_slice.to_string();
            }
        }

        let resp = self.engine.process_key_str(key_str);
        self.finalize_engine_response(resp)
    }

    pub fn flush_pending_text(&mut self) -> String {
        self.consolidate_engine_to_pending();
        let combined = self.take_all_combined("");
        self.engine.flush_user_cache_lm();
        self.engine.flush_user_variant_prefs();
        self.engine.flush_user_western_prefs();
        combined
    }

    pub fn toggle_mode(&mut self) -> RuhiSessionSnapshot {
        self.ensure_runtime_bindings();
        self.consolidate_engine_to_pending();
        let _ = self.engine.toggle_last_two_keyboard_modes();
        let resp = self.engine.build_response("switch_keyboard_mode", "");
        self.snapshot_from_response(&resp)
    }

    pub fn cycle_mode(&mut self, forward: bool) -> RuhiSessionSnapshot {
        self.ensure_runtime_bindings();
        self.consolidate_engine_to_pending();
        let _ = self.engine.cycle_keyboard_mode_step(forward);
        let resp = self.engine.build_response("cycle_mode", "");
        self.snapshot_from_response(&resp)
    }

    pub fn set_keyboard_mode(&mut self, mode: &str) -> RuhiSessionSnapshot {
        self.ensure_runtime_bindings();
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
            let cn_partner = if matches!(cur_norm.as_str(), "hsu" | "standard" | "et26" | "pinyin") {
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
        let resp = self.engine.build_response("switch_keyboard_mode", "");
        self.snapshot_from_response(&resp)
    }

    pub fn insert_direct_text(&mut self, text: &str) -> RuhiSessionSnapshot {
        if text.is_empty() {
            return self.get_state();
        }
        if !self.has_buffer() {
            let resp = self.engine.build_response("commit_direct", text);
            return self.snapshot_from_response(&resp);
        }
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
                return self.finalize_engine_response(resp);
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
        self.pending_compose.clear();
        self.pending_cursor = 0;
        self.pending_segments.clear();
        self.pending_syllables.clear();
        self.pending_sel_anchor = None;
        self.clear_pending_candidates();
        self.fed_left_ctx_signature.clear();
        self.engine.flush_user_cache_lm();
        self.engine.flush_user_variant_prefs();
        self.engine.flush_user_western_prefs();
        self.engine.reset_buffer();
        let resp = self.engine.build_response("reset", "");
        self.snapshot_from_response(&resp)
    }

    pub fn get_state(&self) -> RuhiSessionSnapshot {
        let resp = self.engine.build_response("state", "");
        self.snapshot_from_response(&resp)
    }

    pub fn set_cursor_position(&mut self, char_pos: usize) -> RuhiSessionSnapshot {
        if self.is_popup_candidate_modal_active() {
            self.engine.mode = EngineMode::Normal;
            self.engine.candidate_target_range = None;
            self.engine.candidate_cycle_idx = 0;
        }
        let clamped_pending_cur = self.pending_cursor.min(self.pending_char_len());
        let engine_len = self.engine.composed_sentence.chars().count();
        if self.engine_has_active_buffer()
            && !self.engine.fsm.has_pending()
            && !self.engine.is_latin_mode
            && !self.engine.is_english_keyboard_mode()
            && char_pos >= clamped_pending_cur
            && char_pos <= clamped_pending_cur + engine_len
        {
            self.engine.cursor_pos =
                (char_pos - clamped_pending_cur).min(self.engine.sentence_chars.len());
            self.engine.update_active_candidates();
            let resp = self.engine.build_response("set_cursor", "");
            self.snapshot_from_response(&resp)
        } else {
            self.consolidate_engine_to_pending();
            self.pending_cursor = char_pos.min(self.pending_char_len());
            let resp = self.engine.build_response("set_cursor_pending", "");
            self.snapshot_from_response(&resp)
        }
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
        let show_candidates = pending_cand_on
            || ((self.engine.mode != EngineMode::Normal
                || self.engine.inline_longkan_active
                || resp.action == "cycle_candidate")
                && !resp.candidates.is_empty());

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
        } else if show_candidates {
            resp.candidates.clone()
        } else {
            Vec::new()
        };
        let candidate_idx = if pending_cand_on {
            self.pending_cand_idx
        } else {
            resp.candidate_idx
        };

        let split_byte = Self::char_to_byte_idx(&self.pending_compose, clamped_pending_cur);
        let (left_p, right_p) = self.pending_compose.split_at(split_byte);
        let composed = format!("{}{}{}", left_p, resp.composed, right_p);
        let cursor_pos = clamped_pending_cur + resp.cursor_pos;

        RuhiSessionSnapshot {
            action: resp.action.clone(),
            ui_mode: resp.mode.clone(),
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
        }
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

            // 移至「台」字（cursor_pos=3 -> active_idx=2）開啟候選窗改選「臺」，再透過 commit_all -> flush_pending_text 送出寫盤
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

        // 1. 仍在活性中文引擎緩衝區內移動游標，應保留為 "set_cursor" 並可直接按 Down 展開該位置候選字
        let s1 = type_chars(&mut sess, "cxrxj");
        assert!(s1.has_buffer);
        assert_eq!(s1.composed, "輸入");
        assert!(s1.composed.chars().count() >= 2);

        let cur1 = sess.set_cursor_position(1);
        assert_eq!(cur1.action, "set_cursor");
        assert!(cur1.has_buffer);
        assert_eq!(cur1.composed, "輸入");
        assert_eq!(cur1.cursor_pos, 1);

        let pop = sess.process_key_str("Down");
        assert_eq!(pop.ui_mode, "candidates");
        assert!(pop.show_candidates);
        assert!(
            pop.candidates.iter().any(|c| c == "輸"),
            "游標移至位置 1 後展開候選應對應首字「輸」：{:?}",
            pop.candidates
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
}
