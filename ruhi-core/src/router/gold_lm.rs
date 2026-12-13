// SPDX-License-Identifier: Apache-2.0
// ruhi-core/src/router/gold_lm.rs — GOLD 可插拔多語言語言模型與本機語意分析器整合層
//
// 橋接 `goldc` 由 `gold_lm_core.gold` 編譯產生之純 Rust 核心 (`generated_gold_lm`) 與 `ruhi-core`：
// - 以外部 `OnceLock<RwLock<HashMap<usize, GoldSemanticAnalyst>>>` 旁表綁定 `TransitionEngine::cache_lm_key()`，
//   嚴格維持 `RuhiEngine` 與 `TransitionEngine` 結構體二進位佈局 (ABI) 不變；
// - 支援同時掛載多組人類語言／領域／使用者自適應語言模型 (`zh_TW` / `en_US` / `zh_TW+en` / `ja_JP` / 自訂 TSV)，
//   進行即時權重調整、單格候選重排、完整詞網格 Beam Search 解碼與線上使用回饋學習；
// - 預設保持停用 (`enabled: false`)，僅於顯式啟用內建多語包或掛載語言模型後參與 Viterbi N-Best 語意重排，
//   確保既有測試與純傳統路線零退化。

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};

use serde::{Deserialize, Serialize};

use super::generated_gold_continual_lm as gcl;
use super::generated_gold_lm as g;
use super::generated_gold_lm_pack as gp;
use super::generated_gold_tokenizer as gtk;
use super::generated_gold_transformer_lm as gt;
use super::generated_gold_transformer_v2 as gt2;
use super::lattice::LatticeNode;

pub const DEFAULT_SEMANTIC_DIM: usize = 8;
pub const GOLD_LM_RULE_NAME: &str = "gold_lm";
pub const PUNCT_BOUNDARY_TOK: &str = "<punct>";
pub const EOS_BOUNDARY_TOK: &str = "<eos>";
const USER_ADAPTIVE_MODEL_ID: &str = "user_adaptive";
const MAX_USER_NGRAM_ENTRIES: usize = 4096;

fn default_lambda_transformer() -> f64 {
    0.35
}

fn default_lambda_transformer_v2() -> f64 {
    1.25
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoldLmConfig {
    pub enabled: bool,
    pub lambda_lm: f64,
    pub lambda_sem: f64,
    #[serde(default = "default_lambda_transformer")]
    pub lambda_transformer: f64,
    #[serde(default = "default_lambda_transformer_v2")]
    pub lambda_transformer_v2: f64,
    pub score_margin: f64,
    pub delta_cap: f64,
    pub beam_width: usize,
    pub user_adaptive_weight: f64,
    #[serde(default)]
    pub auto_route_domain: bool,
    #[serde(default)]
    pub follow_runtime_config: bool,
}

impl Default for GoldLmConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            lambda_lm: 0.45,
            lambda_sem: 0.25,
            lambda_transformer: default_lambda_transformer(),
            lambda_transformer_v2: default_lambda_transformer_v2(),
            score_margin: 16.0,
            delta_cap: 8.0,
            beam_width: 8,
            user_adaptive_weight: 1.2,
            auto_route_domain: false,
            follow_runtime_config: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GoldLmRuntimeConfig {
    pub enabled: bool,
    pub auto_route_domain: bool,
    pub lambda_lm: f64,
}

impl Default for GoldLmRuntimeConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            auto_route_domain: true,
            lambda_lm: 0.45,
        }
    }
}

static GLOBAL_GOLD_RUNTIME_CFG: OnceLock<RwLock<GoldLmRuntimeConfig>> = OnceLock::new();

fn runtime_cfg_store() -> &'static RwLock<GoldLmRuntimeConfig> {
    GLOBAL_GOLD_RUNTIME_CFG.get_or_init(|| RwLock::new(GoldLmRuntimeConfig::default()))
}

pub fn set_runtime_config(enabled: bool, auto_route_domain: bool, lambda_lm: f64) {
    if let Ok(mut w) = runtime_cfg_store().write() {
        w.enabled = enabled;
        w.auto_route_domain = auto_route_domain;
        w.lambda_lm = lambda_lm.clamp(0.05, 2.0);
    }
}

pub fn get_runtime_config() -> GoldLmRuntimeConfig {
    runtime_cfg_store()
        .read()
        .map(|r| *r)
        .unwrap_or_default()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GoldLmModelSummary {
    pub id: String,
    pub lang_code: String,
    pub domain: String,
    pub weight: f64,
    pub unigrams: usize,
    pub bigrams: usize,
    pub trigrams: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GoldTransformerSummary {
    pub id: String,
    pub domain: String,
    pub weight: f64,
    pub vocab_size: usize,
    pub d_model: usize,
    pub n_heads: usize,
    pub d_ff: usize,
    pub max_seq: usize,
    pub sha256: String,
}

#[derive(Debug, Clone)]
pub struct GoldTransformerEntry {
    pub id: String,
    pub domain: String,
    pub weight: f64,
    pub sha256: String,
    pub model: gt::QuantizedTlm,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GoldTokenizerSummary {
    pub id: String,
    pub vocab_size: usize,
    pub merges: usize,
    pub sha256: String,
}

#[derive(Debug, Clone)]
pub struct GoldTokenizerEntry {
    pub id: String,
    pub tok: gtk::GoldTokenizer,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GoldTransformerV2Summary {
    pub id: String,
    pub domain: String,
    pub weight: f64,
    pub n_layers: usize,
    pub vocab_size: usize,
    pub d_model: usize,
    pub n_heads: usize,
    pub d_ff: usize,
    pub max_seq: usize,
    pub lora_rank: usize,
    pub lora_steps: usize,
    pub sha256: String,
}

#[derive(Debug, Clone)]
pub struct GoldTransformerV2Entry {
    pub id: String,
    pub domain: String,
    pub weight: f64,
    pub sha256: String,
    pub model: gt2::QuantizedTlm2,
    pub lora: gt2::Tlm2Lora,
    pub lora_steps: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GoldDecodeCandidate {
    pub text: String,
    pub tokens: Vec<String>,
    pub lex_score: f64,
    pub lm_score: f64,
    pub sem_score: f64,
    pub total_score: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GoldCandInput {
    pub surface: String,
    #[serde(default)]
    pub lang_code: Option<String>,
    #[serde(default)]
    pub lex_logp: f64,
    #[serde(default)]
    pub sem_vec: Option<Vec<f64>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GoldSlotInput {
    pub cands: Vec<GoldCandInput>,
}

#[derive(Debug, Clone)]
pub struct GoldSemanticAnalyst {
    pub registry: g::LmRegistry,
    pub analyst: g::SemanticAnalyst,
    pub config: GoldLmConfig,
    pub token_sem_vecs: HashMap<String, Vec<f64>>,
    pub running_ctx: Vec<f64>,
    pub recent_tokens: Vec<String>,
    pub transformer_models: Vec<GoldTransformerEntry>,
    pub tokenizer: Option<GoldTokenizerEntry>,
    pub transformer_v2_models: Vec<GoldTransformerV2Entry>,
    user_uni_counts: HashMap<String, u32>,
    user_bi_counts: HashMap<(String, String), u32>,
    user_tri_counts: HashMap<(String, String, String), u32>,
    user_correction_deltas: HashMap<(String, String), f64>,
    episodic_memory: gcl::EpisodicMemory,
    pub episodic_correction_count: usize,
    user_lora_path: Option<PathBuf>,
}

impl Default for GoldSemanticAnalyst {
    fn default() -> Self {
        Self::new()
    }
}

impl GoldSemanticAnalyst {
    pub fn new() -> Self {
        Self {
            registry: g::lm_registry_new(),
            analyst: g::semantic_analyst_new(DEFAULT_SEMANTIC_DIM as i64, 0.55),
            config: GoldLmConfig::default(),
            token_sem_vecs: HashMap::new(),
            running_ctx: Vec::new(),
            recent_tokens: Vec::new(),
            transformer_models: Vec::new(),
            tokenizer: None,
            transformer_v2_models: Vec::new(),
            user_uni_counts: HashMap::new(),
            user_bi_counts: HashMap::new(),
            user_tri_counts: HashMap::new(),
            user_correction_deltas: HashMap::new(),
            episodic_memory: gcl::episodic_new(0.95, 1.5),
            episodic_correction_count: 0,
            user_lora_path: None,
        }
    }

    /// 建構預掛載繁中／英文／中英混打／日文基礎模型之多語言 GOLD 語意分析器。
    pub fn with_builtin_multilang() -> Self {
        let mut me = Self::new();

        // 1. 繁體中文一般語料模型 (zh_TW)
        let _ = me.mount_tsv_str(
            "zh_tw_core",
            BUILTIN_ZH_TW_TSV,
        );

        // 2. 英文通用與開發詞彙模型 (en_US)
        let _ = me.mount_tsv_str(
            "en_us_core",
            BUILTIN_EN_US_TSV,
        );

        // 3. 中英雙語混打與技術共現模型 (zh_TW+en)
        let _ = me.mount_tsv_str(
            "zh_en_code_switch",
            BUILTIN_ZH_EN_MIX_TSV,
        );

        // 4. 日文常用片語轉換模型 (ja_JP)
        let _ = me.mount_tsv_str(
            "ja_jp_core",
            BUILTIN_JA_JP_TSV,
        );

        me.config.enabled = true;
        me
    }

    #[inline]
    pub fn is_active(&self) -> bool {
        let eff_enabled = if self.config.follow_runtime_config {
            get_runtime_config().enabled
        } else {
            self.config.enabled
        };
        eff_enabled
            && (self.registry.models.iter().any(|m| m.weight > 0.0)
                || self.transformer_models.iter().any(|t| t.weight > 0.0)
                || self.transformer_v2_models.iter().any(|t| t.weight > 0.0))
    }

    pub fn mount_model(&mut self, model: g::LmModel) {
        let positive_weight = model.weight > 0.0;
        if let Some(slot) = self.registry.models.iter_mut().find(|m| m.id == model.id) {
            *slot = model;
        } else {
            self.registry.models.push(model);
        }
        if positive_weight {
            self.config.enabled = true;
        }
    }

    pub fn unmount_model(&mut self, id: &str) -> bool {
        let before = self.registry.models.len();
        self.registry.models.retain(|m| m.id != id);
        self.registry.models.len() < before
    }

    /// 原地更新指定模型混合權重，避免整座詞表雜湊圖深拷貝造成的毫秒級延遲。
    pub fn set_model_weight(&mut self, id: &str, weight: f64) -> bool {
        let w = weight.max(0.0);
        if let Some(m) = self.registry.models.iter_mut().find(|m| m.id == id) {
            m.weight = w;
            true
        } else {
            false
        }
    }

    /// 自 TSV 字串解析並掛載一組 GOLD 語言模型（支援 `# ID`/`# LANG`/`# DOMAIN`/`# WEIGHT`/`# BACKOFF`/`# UNK` 與 `U`/`B`/`T`/`S` 列）。
    pub fn mount_tsv_str(
        &mut self,
        default_id: &str,
        tsv: &str,
    ) -> Result<GoldLmModelSummary, String> {
        let mut id = default_id.trim().to_string();
        if id.is_empty() {
            id = "custom_lm".to_string();
        }
        let mut lang_code = "und".to_string();
        let mut domain = "general".to_string();
        let mut weight = 1.0_f64;
        let mut backoff_penalty = -0.45_f64;
        let mut unk_logp = -11.0_f64;

        let mut unigrams = HashMap::<String, f64>::new();
        let mut bigrams = HashMap::<String, f64>::new();
        let mut trigrams = HashMap::<String, f64>::new();
        let mut sem_entries = Vec::<(String, Vec<f64>)>::new();

        for (line_no, raw_line) in tsv.lines().enumerate() {
            let line = raw_line.trim_end_matches('\r').trim();
            if line.is_empty() {
                continue;
            }
            if let Some(meta) = line.strip_prefix('#') {
                let m = meta.trim();
                if let Some((k, v)) = m.split_once(':').or_else(|| m.split_once('=')) {
                    let key = k.trim().to_ascii_uppercase();
                    let val = v.trim();
                    match key.as_str() {
                        "ID" if !val.is_empty() => id = val.to_string(),
                        "LANG" | "LANG_CODE" if !val.is_empty() => lang_code = val.to_string(),
                        "DOMAIN" if !val.is_empty() => domain = val.to_string(),
                        "WEIGHT" => {
                            if let Ok(w) = val.parse::<f64>() {
                                weight = w.max(0.0);
                            }
                        }
                        "BACKOFF" | "BACKOFF_PENALTY" => {
                            if let Ok(b) = val.parse::<f64>() {
                                backoff_penalty = b;
                            }
                        }
                        "UNK" | "UNK_LOGP" => {
                            if let Ok(u) = val.parse::<f64>() {
                                unk_logp = u;
                            }
                        }
                        _ => {}
                    }
                }
                continue;
            }

            let cols: Vec<&str> = line.split('\t').collect();
            match cols[0].trim() {
                "U" | "UNI" if cols.len() >= 3 => {
                    let w = cols[1].trim();
                    let lp = cols[2].trim().parse::<f64>().map_err(|_| {
                        format!("line {}: invalid unigram logp '{}'", line_no + 1, cols[2])
                    })?;
                    if !w.is_empty() {
                        unigrams.insert(w.to_string(), lp);
                    }
                }
                "B" | "BI" if cols.len() >= 4 => {
                    let prev = cols[1].trim();
                    let w = cols[2].trim();
                    let lp = cols[3].trim().parse::<f64>().map_err(|_| {
                        format!("line {}: invalid bigram logp '{}'", line_no + 1, cols[3])
                    })?;
                    if !prev.is_empty() && !w.is_empty() {
                        bigrams.insert(g::lm_key2(prev.to_string(), w.to_string()), lp);
                    }
                }
                "T" | "TRI" if cols.len() >= 5 => {
                    let p2 = cols[1].trim();
                    let p1 = cols[2].trim();
                    let w = cols[3].trim();
                    let lp = cols[4].trim().parse::<f64>().map_err(|_| {
                        format!("line {}: invalid trigram logp '{}'", line_no + 1, cols[4])
                    })?;
                    if !p2.is_empty() && !p1.is_empty() && !w.is_empty() {
                        trigrams.insert(
                            g::lm_key3(p2.to_string(), p1.to_string(), w.to_string()),
                            lp,
                        );
                    }
                }
                "S" | "SEM" if cols.len() >= 3 => {
                    let tok = cols[1].trim();
                    if !tok.is_empty() {
                        let vec = parse_sem_vec_field(cols[2])?;
                        if !vec.is_empty() {
                            sem_entries.push((tok.to_string(), vec));
                        }
                    }
                }
                _ => {
                    // 簡寫相容格式：<word>\t<logp> 或 <prev>\t<word>\t<logp> 或 <p2>\t<p1>\t<word>\t<logp>
                    match cols.len() {
                        2 => {
                            let w = cols[0].trim();
                            let lp = cols[1].trim().parse::<f64>().map_err(|_| {
                                format!("line {}: invalid shorthand unigram '{}'", line_no + 1, cols[1])
                            })?;
                            if !w.is_empty() {
                                unigrams.insert(w.to_string(), lp);
                            }
                        }
                        3 => {
                            let p1 = cols[0].trim();
                            let w = cols[1].trim();
                            let lp = cols[2].trim().parse::<f64>().map_err(|_| {
                                format!("line {}: invalid shorthand bigram '{}'", line_no + 1, cols[2])
                            })?;
                            if !p1.is_empty() && !w.is_empty() {
                                bigrams.insert(g::lm_key2(p1.to_string(), w.to_string()), lp);
                            }
                        }
                        4 => {
                            let p2 = cols[0].trim();
                            let p1 = cols[1].trim();
                            let w = cols[2].trim();
                            let lp = cols[3].trim().parse::<f64>().map_err(|_| {
                                format!("line {}: invalid shorthand trigram '{}'", line_no + 1, cols[3])
                            })?;
                            if !p2.is_empty() && !p1.is_empty() && !w.is_empty() {
                                trigrams.insert(
                                    g::lm_key3(p2.to_string(), p1.to_string(), w.to_string()),
                                    lp,
                                );
                            }
                        }
                        _ => {
                            return Err(format!(
                                "line {}: unrecognized GOLD LM TSV row '{}'",
                                line_no + 1,
                                line
                            ));
                        }
                    }
                }
            }
        }

        for (tok, vec) in sem_entries {
            self.token_sem_vecs.insert(tok, vec);
        }

        let mut model = g::lm_new_ref(&id, &lang_code, &domain, weight, backoff_penalty, unk_logp);
        model.unigrams = unigrams;
        model.bigrams = bigrams;
        model.trigrams = trigrams;
        let summary = summarize_model(&model);
        self.mount_model(model);
        Ok(summary)
    }

    pub fn mount_tsv_file(&mut self, path: &Path) -> Result<GoldLmModelSummary, String> {
        let content = fs::read_to_string(path)
            .map_err(|e| format!("failed to read {}: {}", path.display(), e))?;
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("custom_lm");
        self.mount_tsv_str(stem, &content)
    }

    /// 自 `GLMP0001` 二進位語言包位元組載入並驗證 FNV-1a 校驗和後掛載至語意分析器。
    pub fn mount_glmp_bytes(&mut self, data: &[u8]) -> Result<GoldLmModelSummary, String> {
        let raw = data.to_vec();
        let dec = gp::glmp_decode_model_ref(&raw);
        if !gp::glmp_status_ok(dec.status.clone()) {
            return Err(format!("GLMP0001 decode failed: {:?}", dec.status));
        }
        let model = pack_model_to_core(dec.model);
        let summary = summarize_model(&model);
        self.mount_model(model);
        Ok(summary)
    }

    /// 自 `.glmp` 二進位語言包檔案載入並掛載。
    pub fn mount_glmp_file(&mut self, path: &Path) -> Result<GoldLmModelSummary, String> {
        let bytes = fs::read(path)
            .map_err(|e| format!("failed to read {}: {}", path.display(), e))?;
        self.mount_glmp_bytes(&bytes)
    }

    /// 將已掛載之指定語言模型匯出為經 FNV-1a 保護的 `GLMP0001` 二進位封裝。
    pub fn export_model_glmp_bytes(&self, id: &str) -> Result<Vec<u8>, String> {
        let model = self
            .registry
            .models
            .iter()
            .find(|m| m.id == id)
            .ok_or_else(|| format!("GOLD LM model '{}' not found", id))?;
        let pack_m = core_model_to_pack(model);
        Ok(gp::glmp_encode_model_ref(&pack_m))
    }

    /// 自 `GLMT0001` 純 GOLD INT8 量化因果 Transformer 位元組載入、驗證 SHA-256 並掛載。
    pub fn mount_glmt_bytes(
        &mut self,
        id: &str,
        domain: &str,
        weight: f64,
        data: &[u8],
    ) -> Result<GoldTransformerSummary, String> {
        let raw = data.to_vec();
        let dec = gt::qtlm_decode_pack_ref(&raw);
        if !gt::qtlm_status_ok(dec.status.clone()) {
            return Err(format!("GLMT0001 decode failed: {:?}", dec.status));
        }
        let clean_id = if id.trim().is_empty() {
            "gold_transformer".to_string()
        } else {
            id.trim().to_string()
        };
        let clean_dom = if domain.trim().is_empty() {
            "semantic_analyst".to_string()
        } else {
            domain.trim().to_string()
        };
        let w = weight.max(0.0);
        let entry = GoldTransformerEntry {
            id: clean_id.clone(),
            domain: clean_dom,
            weight: w,
            sha256: dec.sha256,
            model: dec.model,
        };
        let summary = summarize_transformer(&entry);
        if let Some(slot) = self
            .transformer_models
            .iter_mut()
            .find(|t| t.id == clean_id)
        {
            *slot = entry;
        } else {
            self.transformer_models.push(entry);
        }
        if w > 0.0 {
            self.config.enabled = true;
        }
        Ok(summary)
    }

    /// 自 `.glmt` 純 GOLD INT8 Transformer 模型檔案載入並掛載。
    pub fn mount_glmt_file(&mut self, path: &Path) -> Result<GoldTransformerSummary, String> {
        let bytes = fs::read(path)
            .map_err(|e| format!("failed to read {}: {}", path.display(), e))?;
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("gold_transformer");
        self.mount_glmt_bytes(stem, "semantic_analyst", 1.0, &bytes)
    }

    pub fn unmount_transformer(&mut self, id: &str) -> bool {
        let before = self.transformer_models.len();
        self.transformer_models.retain(|t| t.id != id);
        self.transformer_models.len() < before
    }

    pub fn list_transformers(&self) -> Vec<GoldTransformerSummary> {
        self.transformer_models
            .iter()
            .map(summarize_transformer)
            .collect()
    }

    /// 自 `GLTK0001` 純 GOLD 子詞分詞器位元組載入、驗證 SHA-256 並掛載。
    pub fn mount_gltk_bytes(
        &mut self,
        id: &str,
        data: &[u8],
    ) -> Result<GoldTokenizerSummary, String> {
        let raw = data.to_vec();
        let dec = gtk::tok_decode_pack_ref(&raw);
        if !gtk::gltk_status_ok(dec.status.clone()) {
            return Err(format!("GLTK0001 decode failed: {:?}", dec.status));
        }
        let clean_id = if id.trim().is_empty() {
            "gold_tokenizer".to_string()
        } else {
            id.trim().to_string()
        };
        let entry = GoldTokenizerEntry {
            id: clean_id,
            tok: dec.tok,
            sha256: dec.sha256,
        };
        let summary = summarize_tokenizer(&entry);
        self.tokenizer = Some(entry);
        Ok(summary)
    }

    /// 自 `.gltk` 純 GOLD BPE/CJK 分詞器檔案載入並掛載。
    pub fn mount_gltk_file(&mut self, path: &Path) -> Result<GoldTokenizerSummary, String> {
        let bytes = fs::read(path)
            .map_err(|e| format!("failed to read {}: {}", path.display(), e))?;
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("gold_tokenizer");
        self.mount_gltk_bytes(stem, &bytes)
    }

    pub fn tokenizer_summary(&self) -> Option<GoldTokenizerSummary> {
        self.tokenizer.as_ref().map(summarize_tokenizer)
    }

    /// 自 `GLMT0002` 多層因果 Transformer v2 位元組載入、驗證 SHA-256 並初始化零偏移 On-Device LoRA。
    pub fn mount_glmt2_bytes(
        &mut self,
        id: &str,
        domain: &str,
        weight: f64,
        data: &[u8],
    ) -> Result<GoldTransformerV2Summary, String> {
        let raw = data.to_vec();
        let dec = gt2::qtlm2_decode_pack_ref(&raw);
        if !gt2::qtlm2_status_ok(dec.status.clone()) {
            return Err(format!("GLMT0002 decode failed: {:?}", dec.status));
        }
        let clean_id = if id.trim().is_empty() {
            "gold_transformer_v2".to_string()
        } else {
            id.trim().to_string()
        };
        let clean_dom = if domain.trim().is_empty() {
            "semantic_analyst_v2".to_string()
        } else {
            domain.trim().to_string()
        };
        let w = weight.clamp(0.0, 10.0);
        let lora = gt2::qtlm2_lora_init(
            dec.model.cfg.vocab_size,
            dec.model.cfg.d_model,
            4,
            8.0,
            20261209,
        );
        let entry = GoldTransformerV2Entry {
            id: clean_id.clone(),
            domain: clean_dom,
            weight: w,
            sha256: dec.sha256,
            model: dec.model,
            lora,
            lora_steps: 0,
        };
        let summary = summarize_transformer_v2(&entry);
        if let Some(slot) = self
            .transformer_v2_models
            .iter_mut()
            .find(|t| t.id == clean_id)
        {
            *slot = entry;
        } else {
            self.transformer_v2_models.push(entry);
        }
        if w > 0.0 {
            self.config.enabled = true;
        }
        Ok(summary)
    }

    /// 自 `.glmt2` 純 GOLD 多層 INT8 Transformer v2 檔案載入並掛載。
    pub fn mount_glmt2_file(&mut self, path: &Path) -> Result<GoldTransformerV2Summary, String> {
        let bytes = fs::read(path)
            .map_err(|e| format!("failed to read {}: {}", path.display(), e))?;
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("gold_transformer_v2");
        self.mount_glmt2_bytes(stem, "semantic_analyst_v2", 1.0, &bytes)
    }

    pub fn list_transformers_v2(&self) -> Vec<GoldTransformerV2Summary> {
        self.transformer_v2_models
            .iter()
            .map(summarize_transformer_v2)
            .collect()
    }

    pub fn record_episodic_correction(&mut self, prev: &str, wrong: &str, right: &str) {
        let w = wrong.trim();
        let r = right.trim();
        if w.is_empty() || r.is_empty() || w == r {
            return;
        }
        let p = prev.trim();
        let prev_s = if p.is_empty() {
            "<bos>".to_string()
        } else {
            p.to_string()
        };
        gcl::episodic_record_correction_ref(
            &mut self.episodic_memory,
            &prev_s,
            &w.to_string(),
            &r.to_string(),
        );
        self.episodic_correction_count = self.episodic_memory.correction_count.max(0) as usize;
    }

    pub fn episodic_delta_for(&self, prev: &str, cand: &str) -> f64 {
        if self.episodic_correction_count == 0 {
            return 0.0;
        }
        let c = cand.trim();
        if c.is_empty() {
            return 0.0;
        }
        let p = prev.trim();
        let prev_s = if p.is_empty() {
            "<bos>".to_string()
        } else {
            p.to_string()
        };
        gcl::episodic_score_delta_ref(&self.episodic_memory, &prev_s, &c.to_string())
    }

    pub fn save_gllr_bytes(&self) -> Option<Vec<u8>> {
        let entry = self.transformer_v2_models.first()?;
        let lora_gcl = gcl::gold_transformer_v2::Tlm2Lora {
            vocab_size: entry.lora.vocab_size,
            d_model: entry.lora.d_model,
            rank: entry.lora.rank,
            alpha: entry.lora.alpha,
            a_mat: entry.lora.a_mat.clone(),
            b_mat: entry.lora.b_mat.clone(),
        };
        Some(gcl::gllr_encode_lora_ref(&lora_gcl))
    }

    pub fn load_gllr_bytes(&mut self, bytes: &[u8]) -> Result<(), String> {
        let raw = bytes.to_vec();
        let res = gcl::gllr_decode_lora_ref(&raw);
        if !gcl::gllr_status_ok_ref(&res.status) {
            return Err(format!("invalid GLLR0001 LoRA payload: {:?}", res.status));
        }
        let target = self
            .transformer_v2_models
            .iter_mut()
            .find(|e| {
                e.model.cfg.vocab_size == res.lora.vocab_size
                    && e.model.cfg.d_model == res.lora.d_model
            })
            .ok_or_else(|| {
                format!(
                    "no mounted GLMT2 model matches GLLR0001 shape ({}x{})",
                    res.lora.vocab_size, res.lora.d_model
                )
            })?;
        target.lora = gt2::Tlm2Lora {
            vocab_size: res.lora.vocab_size,
            d_model: res.lora.d_model,
            rank: res.lora.rank,
            alpha: res.lora.alpha,
            a_mat: res.lora.a_mat,
            b_mat: res.lora.b_mat,
        };
        target.lora_steps = target.lora_steps.max(1);
        Ok(())
    }

    pub fn save_gllr_file(&self, path: &Path) -> Result<(), String> {
        let bytes = self
            .save_gllr_bytes()
            .ok_or_else(|| "no GLMT2 LoRA adapter mounted to save".to_string())?;
        fs::write(path, bytes).map_err(|e| format!("failed to write {}: {}", path.display(), e))
    }

    pub fn load_gllr_file(&mut self, path: &Path) -> Result<(), String> {
        let bytes =
            fs::read(path).map_err(|e| format!("failed to read {}: {}", path.display(), e))?;
        self.load_gllr_bytes(&bytes)
    }

    pub fn set_user_lora_path(&mut self, path: Option<PathBuf>) {
        self.user_lora_path = path;
    }

    pub fn user_lora_path(&self) -> Option<&Path> {
        self.user_lora_path.as_deref()
    }

    pub fn save_user_lora(&self) -> Result<PathBuf, String> {
        let path = self
            .user_lora_path
            .clone()
            .ok_or_else(|| "user_lora_path is not configured".to_string())?;
        let bytes = self
            .save_gllr_bytes()
            .ok_or_else(|| "no GLMT2 LoRA adapter mounted to save".to_string())?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create {}: {}", parent.display(), e))?;
        }
        let tmp_path = path.with_extension("gllr.tmp");
        fs::write(&tmp_path, &bytes)
            .map_err(|e| format!("failed to write {}: {}", tmp_path.display(), e))?;
        fs::rename(&tmp_path, &path)
            .map_err(|e| format!("failed to rename {} to {}: {}", tmp_path.display(), path.display(), e))?;
        Ok(path)
    }

    fn mount_sem_vecs_only_from_tsv(&mut self, path: &Path) {
        let Ok(content) = fs::read_to_string(path) else {
            return;
        };
        for raw_line in content.lines() {
            let line = raw_line.trim_end_matches('\r').trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let cols: Vec<&str> = line.split('\t').collect();
            if matches!(cols.first().copied().map(str::trim), Some("S" | "SEM")) && cols.len() >= 3 {
                let tok = cols[1].trim();
                if !tok.is_empty() {
                    if let Ok(vec) = parse_sem_vec_field(cols[2]) {
                        if !vec.is_empty() {
                            self.token_sem_vecs.insert(tok.to_string(), vec);
                        }
                    }
                }
            }
        }
    }

    pub fn mount_dir(&mut self, dir: &Path) -> usize {
        let Ok(rd) = fs::read_dir(dir) else {
            return 0;
        };
        let mut glmp_paths = Vec::new();
        let mut tsv_paths = Vec::new();
        let mut glmt_paths = Vec::new();
        let mut gltk_paths = Vec::new();
        let mut glmt2_paths = Vec::new();
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_file() {
                if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
                    if name.ends_with(".glmp") {
                        glmp_paths.push(p);
                    } else if name.ends_with(".tsv") {
                        tsv_paths.push(p);
                    } else if name.ends_with(".glmt2") {
                        glmt2_paths.push(p);
                    } else if name.ends_with(".glmt") {
                        glmt_paths.push(p);
                    } else if name.ends_with(".gltk") {
                        gltk_paths.push(p);
                    }
                }
            }
        }
        glmp_paths.sort();
        tsv_paths.sort();
        glmt_paths.sort();
        gltk_paths.sort();
        glmt2_paths.sort();

        let mut mounted = 0usize;
        let mut glmp_ids = HashSet::<String>::new();
        for p in gltk_paths {
            if self.mount_gltk_file(&p).is_ok() {
                mounted += 1;
            }
        }
        for p in glmp_paths {
            if let Ok(summary) = self.mount_glmp_file(&p) {
                glmp_ids.insert(summary.id);
                mounted += 1;
            }
        }
        for p in tsv_paths {
            let tsv_id = read_tsv_header_id(&p);
            if tsv_id.as_ref().is_some_and(|id| glmp_ids.contains(id)) {
                self.mount_sem_vecs_only_from_tsv(&p);
                continue;
            }
            if self.mount_tsv_file(&p).is_ok() {
                mounted += 1;
            }
        }
        for p in glmt_paths {
            if self.mount_glmt_file(&p).is_ok() {
                mounted += 1;
            }
        }
        for p in glmt2_paths {
            if self.mount_glmt2_file(&p).is_ok() {
                mounted += 1;
            }
        }
        let local_user_lora = dir.join("user_lora.gllr");
        if local_user_lora.is_file() {
            let _ = self.load_gllr_file(&local_user_lora);
        }
        mounted
    }

    pub fn list_models(&self) -> Vec<GoldLmModelSummary> {
        self.registry.models.iter().map(summarize_model).collect()
    }

    /// 取得或推導詞元的語意特徵向量（若模型未提供專屬 `S` 向量，則計算確定性跨語系 8 維腳本／雜湊特徵向量）。
    pub fn infer_token_sem_vec(&self, surface: &str, lang_code: Option<&str>) -> Vec<f64> {
        if let Some(v) = self.token_sem_vecs.get(surface) {
            return normalize_dim(v, DEFAULT_SEMANTIC_DIM);
        }
        script_semantic_vec(surface, lang_code)
    }

    fn to_gold_cand(&self, cand: &GoldCandInput) -> g::LatticeCand {
        let lang = cand
            .lang_code
            .clone()
            .unwrap_or_else(|| detect_lang_code(&cand.surface));
        let sem_vec = match &cand.sem_vec {
            Some(v) if !v.is_empty() => normalize_dim(v, DEFAULT_SEMANTIC_DIM),
            _ => self.infer_token_sem_vec(&cand.surface, Some(&lang)),
        };
        g::LatticeCand {
            surface: cand.surface.clone(),
            lang_code: lang,
            lex_logp: cand.lex_logp,
            sem_vec,
        }
    }

    pub fn rerank_candidates(
        &self,
        prev2: &str,
        prev1: &str,
        candidates: &[GoldCandInput],
    ) -> Vec<GoldDecodeCandidate> {
        let gold_cands: Vec<g::LatticeCand> =
            candidates.iter().map(|c| self.to_gold_cand(c)).collect();
        let prev2_s = normalize_prev_token(prev2).to_string();
        let prev1_s = normalize_prev_token(prev1).to_string();
        let hyps = g::ruhi_rerank_candidates_ref(
            &self.registry,
            &self.analyst,
            &prev2_s,
            &prev1_s,
            &self.running_ctx,
            &gold_cands,
            1.0,
            self.config.lambda_lm,
            self.config.lambda_sem,
        );
        let mut out: Vec<GoldDecodeCandidate> = hyps.into_iter().map(hyp_to_candidate).collect();
        if out.len() > 1 && self.config.lambda_transformer > 0.0 {
            let mut ctx_tokens = Vec::<String>::new();
            let take_recent = self.recent_tokens.len().min(4);
            ctx_tokens.extend(
                self.recent_tokens[self.recent_tokens.len() - take_recent..]
                    .iter()
                    .cloned(),
            );
            if prev2_s != "<bos>" && !ctx_tokens.iter().any(|t| t == &prev2_s) {
                ctx_tokens.push(prev2_s.clone());
            }
            if prev1_s != "<bos>" && ctx_tokens.last().map(String::as_str) != Some(prev1_s.as_str())
            {
                ctx_tokens.push(prev1_s.clone());
            }
            let surfaces: Vec<String> = out.iter().map(|c| c.text.clone()).collect();
            if let Some(tlm_deltas) = self.score_transformer_next_batch(&ctx_tokens, &surfaces) {
                for (cand, delta) in out.iter_mut().zip(tlm_deltas.into_iter()) {
                    let bonus = self.config.lambda_transformer * delta;
                    cand.sem_score += bonus;
                    cand.total_score += bonus;
                }
                out.sort_by(|a, b| {
                    b.total_score
                        .partial_cmp(&a.total_score)
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
            }
        }
        if out.len() > 1 && self.episodic_correction_count > 0 {
            let mut ep_changed = false;
            for cand in &mut out {
                let d_raw = self.episodic_delta_for(prev1, &cand.text);
                let ep = if d_raw != 0.0 {
                    d_raw
                } else {
                    self.episodic_delta_for(&prev1_s, &cand.text)
                };
                if ep != 0.0 {
                    cand.sem_score += ep;
                    cand.total_score += ep;
                    ep_changed = true;
                }
            }
            if ep_changed {
                out.sort_by(|a, b| {
                    b.total_score
                        .partial_cmp(&a.total_score)
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
            }
        }
        out
    }

    pub fn decode_lattice(
        &self,
        slots: &[GoldSlotInput],
        beam_width: Option<usize>,
    ) -> Vec<GoldDecodeCandidate> {
        let gold_slots: Vec<g::LatticeSlot> = slots
            .iter()
            .map(|slot| g::LatticeSlot {
                cands: slot.cands.iter().map(|c| self.to_gold_cand(c)).collect(),
            })
            .collect();
        let bw = beam_width.unwrap_or(self.config.beam_width).max(1) as i64;
        let hyps = g::ruhi_decode_lattice_ref(
            &self.registry,
            &self.analyst,
            &gold_slots,
            bw,
            1.0,
            self.config.lambda_lm,
            self.config.lambda_sem,
        );
        hyps.into_iter().map(hyp_to_candidate).collect()
    }

    /// 計算 `ViterbiRouter` 之 N-Best 候選路徑相對於基準路徑之 GOLD 增量差值向量（限幅於 `[-delta_cap, +delta_cap]`）。
    /// 當 `require_explicit_hit` 為 `true` 時（供 `RLNM0001` 協同模式），僅於前 4 名競爭候選包含領域語意向量、
    /// 拉丁技術詞彙或使用者自適應記憶詞條時才介入，避免干擾一般現代句子。
    pub fn score_viterbi_nbest_deltas(
        &self,
        ctx_prefix: &str,
        nbest: &[(Vec<LatticeNode>, f64)],
        require_explicit_hit: bool,
        scale: f64,
    ) -> Option<Vec<f64>> {
        self.score_viterbi_nbest_deltas_inner(ctx_prefix, nbest, require_explicit_hit, scale, false)
    }

    fn score_transformer_next_batch(
        &self,
        ctx_tokens: &[String],
        surfaces: &[String],
    ) -> Option<Vec<f64>> {
        let has_t1 = self.config.lambda_transformer > 0.0
            && self.transformer_models.iter().any(|t| t.weight > 0.0);
        let has_t2 = self.config.lambda_transformer_v2 > 0.0
            && self.transformer_v2_models.iter().any(|t| t.weight > 0.0);
        if (!has_t1 && !has_t2) || surfaces.is_empty() {
            return None;
        }
        let ctx_vec: Vec<String> = ctx_tokens.to_vec();
        let mut acc = vec![0.0_f64; surfaces.len()];
        let mut total_w = 0.0_f64;

        if has_t1 {
            for entry in &self.transformer_models {
                if entry.weight <= 0.0 {
                    continue;
                }
                let ids = gt::tlm_tokens_to_ids_ref(
                    &entry.model.tok_to_id,
                    entry.model.cfg.max_seq,
                    &ctx_vec,
                );
                if ids.is_empty() {
                    continue;
                }
                let mut in_vocab = vec![None; surfaces.len()];
                let mut hit_cnt = 0usize;
                for (idx, surf) in surfaces.iter().enumerate() {
                    if let Some(&tid) = entry.model.tok_to_id.get(surf) {
                        if tid >= 0 {
                            in_vocab[idx] = Some(tid as usize);
                            hit_cnt += 1;
                        }
                    }
                }
                if hit_cnt == 0 {
                    continue;
                }
                let probs = gt::qtlm_forward_probs_ref(&entry.model, &ids);
                let mut lps = vec![None; surfaces.len()];
                let mut sum_lp = 0.0_f64;
                for (idx, tid_opt) in in_vocab.into_iter().enumerate() {
                    if let Some(tid) = tid_opt {
                        let p = probs.get(tid).copied().unwrap_or(1e-12).max(1e-12);
                        let lp = p.ln();
                        lps[idx] = Some(lp);
                        sum_lp += lp;
                    }
                }
                let mean_lp = sum_lp / (hit_cnt as f64);
                for (idx, lp_opt) in lps.into_iter().enumerate() {
                    let rel = lp_opt.map(|lp| lp - mean_lp).unwrap_or(0.0);
                    acc[idx] += rel * entry.weight;
                }
                total_w += entry.weight;
            }
        }

        if has_t2 {
            let mut v2_ctx = Vec::new();
            for t in ctx_tokens {
                v2_ctx.extend(self.tokenize_v2(t));
            }
            for entry in &self.transformer_v2_models {
                if entry.weight <= 0.0 {
                    continue;
                }
                let ids = gt2::tlm2_tokens_to_ids_ref(
                    &entry.model.tok_to_id,
                    entry.model.cfg.max_seq,
                    &v2_ctx,
                );
                if ids.is_empty() {
                    continue;
                }
                let mut in_vocab = vec![None; surfaces.len()];
                let mut hit_cnt = 0usize;
                for (idx, surf) in surfaces.iter().enumerate() {
                    if let Some(&tid) = entry.model.tok_to_id.get(surf) {
                        if tid > 0 {
                            in_vocab[idx] = Some(tid as usize);
                            hit_cnt += 1;
                        }
                    }
                }
                if hit_cnt == 0 {
                    continue;
                }
                let probs = gt2::qtlm2_forward_probs_lora_ref(&entry.model, &entry.lora, &ids);
                let mut lps = vec![None; surfaces.len()];
                let mut sum_lp = 0.0_f64;
                for (idx, tid_opt) in in_vocab.into_iter().enumerate() {
                    if let Some(tid) = tid_opt {
                        let p = probs.get(tid).copied().unwrap_or(1e-12).max(1e-12);
                        let lp = p.ln();
                        lps[idx] = Some(lp);
                        sum_lp += lp;
                    }
                }
                let mean_lp = sum_lp / (hit_cnt as f64);
                let w = entry.weight * (self.config.lambda_transformer_v2 / self.config.lambda_transformer.max(0.1));
                for (idx, lp_opt) in lps.into_iter().enumerate() {
                    let rel = lp_opt.map(|lp| lp - mean_lp).unwrap_or(0.0);
                    acc[idx] += rel * w;
                }
                total_w += w;
            }
        }

        if total_w <= 0.0 {
            return None;
        }
        for v in &mut acc {
            *v /= total_w;
        }
        Some(acc)
    }

    fn tokenize_v2(&self, text: &str) -> Vec<String> {
        let s = text.to_string();
        if let Some(ref entry) = self.tokenizer {
            gtk::tok_encode_ref(&entry.tok, &s)
        } else {
            gtk::tok_pretokenize_ref(&s)
        }
    }

    fn resolve_v2_prefix_tokens(&self, ctx_prefix: &str) -> Vec<String> {
        let mut toks = self.tokenize_v2(ctx_prefix);
        if toks.is_empty() && !self.recent_tokens.is_empty() {
            for rt in &self.recent_tokens {
                if rt == PUNCT_BOUNDARY_TOK || rt == EOS_BOUNDARY_TOK || rt == "<bos>" {
                    toks.push(rt.clone());
                } else {
                    toks.extend(self.tokenize_v2(rt));
                }
            }
            return toks;
        }
        if !matches!(
            toks.last().map(String::as_str),
            Some(PUNCT_BOUNDARY_TOK | EOS_BOUNDARY_TOK)
        ) {
            if let Some(last_recent) = self.recent_tokens.last() {
                if last_recent == PUNCT_BOUNDARY_TOK || last_recent == EOS_BOUNDARY_TOK {
                    toks.push(last_recent.clone());
                }
            }
        }
        toks
    }

    fn score_transformer_v2_nbest_sequences(
        &self,
        ctx_prefix: &str,
        nbest: &[(Vec<LatticeNode>, f64)],
        top1_viterbi: f64,
        score_margin: f64,
        is_punct_boundary: bool,
    ) -> Option<(Vec<Option<f64>>, bool, bool)> {
        const UNK_V2_LOGP: f64 = -16.0;

        if self.config.lambda_transformer_v2 <= 0.0
            || self.transformer_v2_models.iter().all(|t| t.weight <= 0.0)
            || nbest.len() <= 1
        {
            return None;
        }

        let mut pref_tokens = self.resolve_v2_prefix_tokens(ctx_prefix);
        let eval_limit = nbest.len().min(48);
        let mut weighted_scores = vec![0.0_f64; nbest.len()];
        let mut active_weights = vec![0.0_f64; nbest.len()];
        let mut cov_ratios = vec![0.0_f64; nbest.len()];
        let mut hit_counts = vec![0usize; nbest.len()];
        let mut hit_char_counts = vec![0usize; nbest.len()];
        let mut tok_counts = vec![0usize; nbest.len()];
        let mut any_hit = false;
        let mut any_lora = false;

        let mut cand_texts: Vec<Option<String>> = Vec::with_capacity(nbest.len());
        for (nodes, v_sc) in nbest {
            if cand_texts.len() >= eval_limit || top1_viterbi - *v_sc > score_margin {
                cand_texts.push(None);
            } else {
                cand_texts.push(Some(join_nodes_for_v2(nodes)));
            }
        }

        for entry in &self.transformer_v2_models {
            if entry.weight <= 0.0 {
                continue;
            }
            if entry.lora_steps > 0 {
                any_lora = true;
            }
            if pref_tokens.is_empty() && entry.model.tok_to_id.contains_key("<bos>") {
                pref_tokens.push("<bos>".to_string());
            } else if entry.model.tok_to_id.contains_key("<bos>")
                && !matches!(pref_tokens.first().map(String::as_str), Some("<bos>"))
                && !is_punct_boundary
            {
                let mut with_bos = Vec::with_capacity(pref_tokens.len() + 1);
                with_bos.push("<bos>".to_string());
                with_bos.extend(pref_tokens.iter().cloned());
                pref_tokens = with_bos;
            }

            let max_pref = (entry.model.cfg.max_seq / 2).max(1);
            let pref_ids =
                gt2::tlm2_tokens_to_ids_ref(&entry.model.tok_to_id, max_pref, &pref_tokens);
            let mut base_caches = gt2::tlm2_caches_new(entry.model.cfg.n_layers);
            let mut scratch = gt2::qtlm2_scratch_new_ref(&entry.model.cfg);
            let mut has_pref = false;
            for &pid in &pref_ids {
                gt2::qtlm2_step_hidden_into_ref(
                    &entry.model,
                    &mut base_caches,
                    &mut scratch,
                    pid,
                );
                has_pref = true;
            }
            if !has_pref {
                continue;
            }
            let init_h = scratch.h_final.clone();

            for (idx, cand_opt) in cand_texts.iter().enumerate() {
                let Some(ref cand_text) = cand_opt else {
                    continue;
                };
                let cand_toks = self.tokenize_v2(cand_text);
                if cand_toks.is_empty() {
                    continue;
                }
                let mut caches = base_caches.clone();
                scratch.h_final.clear();
                scratch.h_final.extend_from_slice(&init_h);
                let mut sum_lp = 0.0_f64;
                let mut in_hits = 0usize;
                let mut in_chars = 0usize;

                for tok in &cand_toks {
                    gt2::qtlm2_lora_logits_from_hidden_into_ref(
                        &entry.model,
                        &entry.lora,
                        &mut scratch,
                    );
                    let tid = entry
                        .model
                        .tok_to_id
                        .get(tok)
                        .copied()
                        .filter(|&id| id > 0);
                    if let Some(valid_tid) = tid {
                        if let Some(lp) = log_softmax_at(&scratch.logits, valid_tid as usize) {
                            sum_lp += lp;
                            in_hits += 1;
                            in_chars += tok.chars().count();
                        }
                        if caches
                            .first()
                            .is_some_and(|c| c.seq_len < entry.model.cfg.max_seq)
                        {
                            gt2::qtlm2_step_hidden_into_ref(
                                &entry.model,
                                &mut caches,
                                &mut scratch,
                                valid_tid,
                            );
                        }
                    } else {
                        sum_lp += UNK_V2_LOGP;
                    }
                }

                if in_hits > 0 {
                    let char_norm = (cand_text.chars().count().max(1) as f64).sqrt();
                    let mean_sc = sum_lp / char_norm;
                    weighted_scores[idx] += mean_sc * entry.weight;
                    active_weights[idx] += entry.weight;
                    let cov = (in_hits as f64) / (cand_toks.len() as f64);
                    if cov > cov_ratios[idx] {
                        cov_ratios[idx] = cov;
                    }
                    if in_hits > hit_counts[idx] {
                        hit_counts[idx] = in_hits;
                    }
                    if in_chars > hit_char_counts[idx] {
                        hit_char_counts[idx] = in_chars;
                    }
                    tok_counts[idx] = cand_toks.len();
                    any_hit = true;
                }
            }
        }

        if !any_hit {
            return None;
        }
        let mut final_scores = vec![None; nbest.len()];
        let mut min_sc = f64::INFINITY;
        let mut max_sc = f64::NEG_INFINITY;
        let mut best_idx = None;
        let mut scored_cnt = 0usize;
        for idx in 0..nbest.len() {
            if active_weights[idx] > 0.0 {
                let s = weighted_scores[idx] / active_weights[idx];
                final_scores[idx] = Some(s);
                scored_cnt += 1;
                if s < min_sc {
                    min_sc = s;
                }
                if s > max_sc {
                    max_sc = s;
                    best_idx = Some(idx);
                }
            }
        }
        let high_conf_hit = if any_lora {
            true
        } else if let Some(bidx) = best_idx {
            scored_cnt >= 2
                && (max_sc - min_sc) >= 0.90
                && cov_ratios[bidx] >= 0.75
                && (hit_counts[bidx] >= 2
                    || hit_char_counts[bidx] >= 2
                    || (tok_counts[bidx] == 1 && is_punct_boundary))
        } else {
            false
        };
        Some((final_scores, high_conf_hit, any_lora))
    }

    /// 純演算法式 GOLD v1.1 神經引導詞網格束搜尋（Neural-Guided Lattice Beam Injection）：
    /// 當原 Viterbi Top-1 碎裂為多顆單字節點（例如未登錄衍生四字成語「豔驚四座」）或使用者已有 LoRA 微調時，
    /// 直接於 `LatticeDAG` 上以 `GLMT0002` + `GLTK0001` 探索真實音節路徑，將高流暢度路徑補回 N-Best 供重排，
    /// 完全不依賴任何寫死成語清單，且保持常見句型零額外開銷。
    pub fn propose_v2_dag_beam_paths(
        &self,
        ctx_prefix: &str,
        dag: &HashMap<usize, Vec<LatticeNode>>,
        n_syllables: usize,
        existing_nbest: &[(Vec<LatticeNode>, f64)],
    ) -> Vec<(Vec<LatticeNode>, f64)> {
        if !self.is_active()
            || self.config.lambda_transformer_v2 <= 0.0
            || self.transformer_v2_models.is_empty()
            || n_syllables < 2
            || n_syllables > 8
            || existing_nbest.is_empty()
        {
            return Vec::new();
        }
        let has_lora = self.transformer_v2_models.iter().any(|t| t.lora_steps > 0);
        if existing_nbest[0].0.len() < 2 && !has_lora {
            return Vec::new();
        }

        let Some(entry) = self
            .transformer_v2_models
            .iter()
            .find(|t| t.weight > 0.0)
        else {
            return Vec::new();
        };

        let mut pref_tokens = self.resolve_v2_prefix_tokens(ctx_prefix);
        if pref_tokens.is_empty() && entry.model.tok_to_id.contains_key("<bos>") {
            pref_tokens.push("<bos>".to_string());
        } else if entry.model.tok_to_id.contains_key("<bos>")
            && !matches!(pref_tokens.first().map(String::as_str), Some("<bos>"))
        {
            let mut with_bos = Vec::with_capacity(pref_tokens.len() + 1);
            with_bos.push("<bos>".to_string());
            with_bos.extend(pref_tokens);
            pref_tokens = with_bos;
        }
        let max_pref = (entry.model.cfg.max_seq / 2).max(1);
        let pref_ids = gt2::tlm2_tokens_to_ids_ref(&entry.model.tok_to_id, max_pref, &pref_tokens);
        let mut base_caches = gt2::tlm2_caches_new(entry.model.cfg.n_layers);
        let mut scratch = gt2::qtlm2_scratch_new_ref(&entry.model.cfg);
        let mut has_pref = false;
        for &pid in &pref_ids {
            gt2::qtlm2_step_hidden_into_ref(
                &entry.model,
                &mut base_caches,
                &mut scratch,
                pid,
            );
            has_pref = true;
        }
        if !has_pref {
            return Vec::new();
        }
        let init_h = scratch.h_final.clone();

        // 收集 BPE 多字元子詞（長度 2..=8），用於虛擬音節跨度聚合
        let bpe_spans: Vec<(String, i64, Vec<char>)> = entry
            .model
            .vocab
            .iter()
            .enumerate()
            .filter_map(|(tid, tok)| {
                if tid == 0 || tok.starts_with('<') {
                    return None;
                }
                let chars: Vec<char> = tok.chars().collect();
                if (2..=8).contains(&chars.len()) {
                    Some((tok.clone(), tid as i64, chars))
                } else {
                    None
                }
            })
            .collect();

        // 為每個音節起點預先建立單字查找表與去重後的高權重直連節點
        let mut single_char_at: Vec<HashMap<char, &LatticeNode>> = vec![HashMap::new(); n_syllables];
        let mut direct_at: Vec<Vec<(usize, i64, LatticeNode)>> = vec![Vec::new(); n_syllables];
        for pos in 0..n_syllables {
            if let Some(bucket) = dag.get(&pos) {
                let mut dedup: HashMap<(usize, String), (i64, &LatticeNode)> = HashMap::new();
                for node in bucket {
                    if node.end_idx <= pos || node.end_idx > n_syllables {
                        continue;
                    }
                    if node.length() == 1 {
                        if let Some(ch) = node.word.chars().next() {
                            if node.word.chars().count() == 1 {
                                single_char_at[pos]
                                    .entry(ch)
                                    .and_modify(|cur| {
                                        if node.weight > cur.weight {
                                            *cur = node;
                                        }
                                    })
                                    .or_insert(node);
                            }
                        }
                    }
                    if let Some(&tid) = entry.model.tok_to_id.get(&node.word) {
                        if tid > 0 {
                            dedup
                                .entry((node.end_idx, node.word.clone()))
                                .and_modify(|cur| {
                                    if node.weight > cur.1.weight {
                                        *cur = (tid, node);
                                    }
                                })
                                .or_insert((tid, node));
                        }
                    }
                }
                for ((end_idx, _), (tid, node)) in dedup {
                    direct_at[pos].push((end_idx, tid, node.clone()));
                }
            }
        }

        #[derive(Clone)]
        struct BeamState {
            nodes: Vec<LatticeNode>,
            caches: Vec<gt2::Tlm2KvCache>,
            last_h: Vec<f64>,
            sum_lp: f64,
        }

        const BEAM_WIDTH: usize = 8;
        let mut beams: Vec<Vec<BeamState>> = vec![Vec::new(); n_syllables + 1];
        beams[0].push(BeamState {
            nodes: Vec::new(),
            caches: base_caches,
            last_h: init_h,
            sum_lp: 0.0,
        });

        for pos in 0..n_syllables {
            if beams[pos].is_empty() {
                continue;
            }
            beams[pos].sort_by(|a, b| {
                b.sum_lp
                    .partial_cmp(&a.sum_lp)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            beams[pos].truncate(BEAM_WIDTH);

            // 預先組裝 pos 處的所有展開項：(next_pos, tid, 要附加的真實 LatticeNodes)
            let mut expansions: Vec<(usize, i64, Vec<LatticeNode>)> =
                Vec::with_capacity(direct_at[pos].len() + bpe_spans.len());
            for (end_idx, tid, node) in &direct_at[pos] {
                expansions.push((*end_idx, *tid, vec![node.clone()]));
            }
            for (_tok, tid, chars) in &bpe_spans {
                let span_len = chars.len();
                if pos + span_len > n_syllables {
                    continue;
                }
                let mut seq_nodes = Vec::with_capacity(span_len);
                let mut ok = true;
                for (k, ch) in chars.iter().enumerate() {
                    if let Some(&ch_node) = single_char_at[pos + k].get(ch) {
                        seq_nodes.push(ch_node.clone());
                    } else {
                        ok = false;
                        break;
                    }
                }
                if ok {
                    expansions.push((pos + span_len, *tid, seq_nodes));
                }
            }
            if expansions.is_empty() {
                continue;
            }

            let cur_beams = std::mem::take(&mut beams[pos]);
            for beam in cur_beams {
                scratch.h_final.clear();
                scratch.h_final.extend_from_slice(&beam.last_h);
                gt2::qtlm2_lora_logits_from_hidden_into_ref(
                    &entry.model,
                    &entry.lora,
                    &mut scratch,
                );
                let mut scored: Vec<(f64, usize)> = expansions
                    .iter()
                    .enumerate()
                    .filter_map(|(ei, (_, tid, _))| {
                        log_softmax_at(&scratch.logits, *tid as usize).map(|lp| (lp, ei))
                    })
                    .collect();
                scored.sort_by(|a, b| {
                    b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal)
                });

                let mut seen_next: HashSet<String> = HashSet::new();
                let mut pushed = 0usize;
                for (lp, ei) in scored {
                    if pushed >= 8 {
                        break;
                    }
                    let (next_pos, tid, ref add_nodes) = expansions[ei];
                    let surf_key: String = add_nodes.iter().map(|n| n.word.as_str()).collect();
                    if !seen_next.insert(surf_key) {
                        continue;
                    }
                    let mut next_caches = beam.caches.clone();
                    let next_h = if next_caches
                        .first()
                        .is_some_and(|c| c.seq_len < entry.model.cfg.max_seq)
                    {
                        gt2::qtlm2_step_hidden_into_ref(&entry.model, &mut next_caches, &mut scratch, tid);
                        scratch.h_final.clone()
                    } else {
                        beam.last_h.clone()
                    };
                    let mut next_nodes = beam.nodes.clone();
                    next_nodes.extend(add_nodes.iter().cloned());
                    beams[next_pos].push(BeamState {
                        nodes: next_nodes,
                        caches: next_caches,
                        last_h: next_h,
                        sum_lp: beam.sum_lp + lp,
                    });
                    pushed += 1;
                }
            }
        }

        let mut completed = std::mem::take(&mut beams[n_syllables]);
        if completed.is_empty() {
            return Vec::new();
        }
        completed.sort_by(|a, b| {
            b.sum_lp
                .partial_cmp(&a.sum_lp)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        let mut existing_surfaces: HashSet<String> = existing_nbest
            .iter()
            .map(|(ns, _)| join_nodes_for_v2(ns))
            .collect();
        let top1_viterbi = existing_nbest[0].1;
        let log_w = |ns: &[LatticeNode]| -> f64 {
            ns.iter().map(|n| (n.weight.max(1) as f64).ln()).sum()
        };
        let top1_log_w = log_w(&existing_nbest[0].0);

        let mut out = Vec::new();
        for cand in completed {
            let lp_per_syl = cand.sum_lp / (n_syllables.max(1) as f64);
            if lp_per_syl <= -5.5 {
                break;
            }
            let surf = join_nodes_for_v2(&cand.nodes);
            if !existing_surfaces.insert(surf) {
                continue;
            }
            let base_v = top1_viterbi + (log_w(&cand.nodes) - top1_log_w).clamp(-3.5, 0.0);
            out.push((cand.nodes, base_v));
            if out.len() >= 2 {
                break;
            }
        }
        out
    }

    fn resolve_boundary_prefix_tokens(&self, ctx_prefix: &str) -> Vec<String> {
        let mut toks = tokenize_mixed_text_with_boundaries(ctx_prefix);
        if toks.is_empty() && !self.recent_tokens.is_empty() {
            return self.recent_tokens.clone();
        }
        if !matches!(
            toks.last().map(String::as_str),
            Some(PUNCT_BOUNDARY_TOK | EOS_BOUNDARY_TOK)
        ) {
            if let Some(last_recent) = self.recent_tokens.last() {
                if last_recent == PUNCT_BOUNDARY_TOK || last_recent == EOS_BOUNDARY_TOK {
                    toks.push(last_recent.clone());
                }
            }
        }
        toks
    }

    fn resolve_boundary_token(&self, prev_ctx: &str) -> String {
        let toks = tokenize_mixed_text_with_boundaries(prev_ctx);
        if let Some(last) = toks.last() {
            return last.clone();
        }
        self.recent_tokens
            .last()
            .cloned()
            .unwrap_or_else(|| "<bos>".to_string())
    }

    fn score_transformer_nbest_sequences(
        &self,
        ctx_prefix: &str,
        nbest: &[(Vec<LatticeNode>, f64)],
        top1_viterbi: f64,
        score_margin: f64,
    ) -> Option<Vec<Option<f64>>> {
        if self.config.lambda_transformer <= 0.0
            || self.transformer_models.iter().all(|t| t.weight <= 0.0)
            || nbest.len() <= 1
        {
            return None;
        }

        let pref_tokens = self.resolve_boundary_prefix_tokens(ctx_prefix);

        let eval_limit = nbest.len().min(6);
        let mut weighted_scores = vec![0.0_f64; nbest.len()];
        let mut active_weights = vec![0.0_f64; nbest.len()];
        let mut any_hit = false;

        for entry in &self.transformer_models {
            if entry.weight <= 0.0 {
                continue;
            }
            let max_pref = (entry.model.cfg.max_seq - 1).max(0);
            let pref_ids =
                gt::tlm_tokens_to_ids_ref(&entry.model.tok_to_id, max_pref, &pref_tokens);
            let mut base_cache = gt::tlm_kv_new();
            let mut pref_last_logits: Option<Vec<f64>> = None;
            for &pid in &pref_ids {
                pref_last_logits = Some(gt::qtlm_step_logits_ref(
                    &entry.model,
                    &mut base_cache,
                    pid,
                ));
            }

            for (idx, (nodes, v_sc)) in nbest.iter().take(eval_limit).enumerate() {
                if top1_viterbi - *v_sc > score_margin {
                    continue;
                }
                let mut cache = base_cache.clone();
                let mut last_logits = pref_last_logits.clone();
                let mut sum_lp = 0.0_f64;
                let mut hits = 0usize;

                for node in nodes {
                    if let Some(&tid) = entry.model.tok_to_id.get(&node.word) {
                        if tid >= 0 {
                            if let Some(ref logits) = last_logits {
                                if let Some(lp) = log_softmax_at(logits, tid as usize) {
                                    sum_lp += lp;
                                    hits += 1;
                                }
                            }
                            if cache.seq_len < entry.model.cfg.max_seq {
                                last_logits = Some(gt::qtlm_step_logits_ref(
                                    &entry.model,
                                    &mut cache,
                                    tid,
                                ));
                            } else {
                                last_logits = None;
                            }
                        }
                    }
                }
                if hits > 0 {
                    weighted_scores[idx] += (sum_lp / (hits as f64)) * entry.weight;
                    active_weights[idx] += entry.weight;
                    any_hit = true;
                }
            }
        }

        if !any_hit {
            return None;
        }
        Some(
            weighted_scores
                .into_iter()
                .zip(active_weights.into_iter())
                .map(|(s, w)| if w > 0.0 { Some(s / w) } else { None })
                .collect(),
        )
    }

    fn score_viterbi_nbest_deltas_inner(
        &self,
        ctx_prefix: &str,
        nbest: &[(Vec<LatticeNode>, f64)],
        require_explicit_hit: bool,
        scale: f64,
        force_active: bool,
    ) -> Option<Vec<f64>> {
        let has_ngram_models = self.registry.models.iter().any(|m| m.weight > 0.0);
        let has_tlm_models = self.transformer_models.iter().any(|t| t.weight > 0.0);
        let has_tlm2_models = self.transformer_v2_models.iter().any(|t| t.weight > 0.0);
        if (!force_active && !self.is_active())
            || (!has_ngram_models && !has_tlm_models && !has_tlm2_models)
            || nbest.len() <= 1
            || scale <= 0.0
        {
            return None;
        }
        let top1_viterbi = nbest
            .iter()
            .map(|(_, sc)| *sc)
            .fold(f64::NEG_INFINITY, f64::max);

        let (eff_lambda_lm, eff_auto_route) = if self.config.follow_runtime_config {
            let rt = get_runtime_config();
            if force_active && !rt.enabled {
                (self.config.lambda_lm, false)
            } else {
                (rt.lambda_lm, rt.auto_route_domain)
            }
        } else {
            (self.config.lambda_lm, self.config.auto_route_domain)
        };

        let boundary_toks = self.resolve_boundary_prefix_tokens(ctx_prefix);
        let boundary_prev1 = boundary_toks
            .last()
            .map(String::as_str)
            .unwrap_or("<bos>");
        let is_punct_boundary =
            boundary_prev1 == PUNCT_BOUNDARY_TOK || boundary_prev1 == EOS_BOUNDARY_TOK;

        let tlm2_bundle = self.score_transformer_v2_nbest_sequences(
            ctx_prefix,
            nbest,
            top1_viterbi,
            self.config.score_margin,
            is_punct_boundary,
        );
        let (tlm2_seq_scores, tlm2_res_high_conf, has_v2_lora_hit) = match tlm2_bundle {
            Some((sc, hc, hl)) => (Some(sc), hc, hl),
            None => (None, false, false),
        };

        let mut explicit_hits = 0usize;
        let mut has_corr_hit = false;
        let mut has_punct_tlm_hit = false;
        if require_explicit_hit || eff_auto_route {
            for (nodes, v_sc) in nbest.iter().take(4) {
                if top1_viterbi - *v_sc > self.config.score_margin {
                    continue;
                }
                if let Some(first_node) = nodes.first() {
                    if self
                        .user_correction_deltas
                        .contains_key(&(boundary_prev1.to_string(), first_node.word.clone()))
                        || (self.episodic_correction_count > 0
                            && (self.episodic_delta_for(boundary_prev1, &first_node.word) != 0.0
                                || self.episodic_delta_for(ctx_prefix, &first_node.word) != 0.0))
                    {
                        has_corr_hit = true;
                        explicit_hits += 1;
                    }
                    if nodes.len() == 1
                        && is_punct_boundary
                        && self.transformer_models.iter().any(|t| {
                            t.weight > 0.0
                                && t.model.tok_to_id.contains_key(boundary_prev1)
                                && t.model.tok_to_id.contains_key(&first_node.word)
                        })
                    {
                        has_punct_tlm_hit = true;
                        explicit_hits += 1;
                    }
                }
                for node in nodes {
                    let tlm_standalone_hit = !has_ngram_models
                        && self
                            .transformer_models
                            .iter()
                            .any(|t| t.weight > 0.0 && t.model.tok_to_id.contains_key(&node.word));
                    if self.token_sem_vecs.contains_key(&node.word)
                        || node.word.chars().any(|c| c.is_ascii_alphabetic())
                        || self.user_uni_counts.contains_key(&node.word)
                        || tlm_standalone_hit
                    {
                        explicit_hits += 1;
                    }
                }
            }
            if tlm2_res_high_conf {
                explicit_hits += 1;
            }
            if require_explicit_hit && explicit_hits == 0 {
                return None;
            }
        }

        let tlm_seq_scores = self.score_transformer_nbest_sequences(
            ctx_prefix,
            nbest,
            top1_viterbi,
            self.config.score_margin,
        );

        let mut corr_raw_scores: Vec<Option<f64>> = Vec::with_capacity(nbest.len());
        let mut corr_base: Option<f64> = None;
        for (idx, (nodes, v_sc)) in nbest.iter().enumerate() {
            if top1_viterbi - *v_sc > self.config.score_margin || nodes.is_empty() {
                corr_raw_scores.push(None);
                continue;
            }
            let mut sc = self
                .user_correction_deltas
                .get(&(boundary_prev1.to_string(), nodes[0].word.clone()))
                .copied()
                .unwrap_or(0.0);
            if self.episodic_correction_count > 0 {
                let ep = self.episodic_delta_for(boundary_prev1, &nodes[0].word);
                sc += if ep != 0.0 {
                    ep
                } else {
                    self.episodic_delta_for(ctx_prefix, &nodes[0].word)
                };
            }
            if idx == 0 {
                corr_base = Some(sc);
            }
            corr_raw_scores.push(Some(sc));
        }

        let mut raw_gold_scores = Vec::<Option<f64>>::with_capacity(nbest.len());
        let mut baseline_gold: Option<f64> = None;

        if has_ngram_models {
            let (init_prev2, init_prev1) = self.resolve_initial_prev(ctx_prefix);
            let init_ctx = if self.running_ctx.is_empty() && !ctx_prefix.is_empty() {
                let pref_toks = tokenize_mixed_text(ctx_prefix);
                let mut ctx = Vec::new();
                for t in pref_toks.iter().rev().take(4).rev() {
                    let sv = self.infer_token_sem_vec(t, None);
                    ctx = g::semantic_update_ctx_ref(&self.analyst, &ctx, &sv);
                }
                ctx
            } else {
                self.running_ctx.clone()
            };

            for (idx, (nodes, v_sc)) in nbest.iter().enumerate() {
                if top1_viterbi - *v_sc > self.config.score_margin {
                    raw_gold_scores.push(None);
                    continue;
                }
                let seq_cands: Vec<g::LatticeCand> = nodes
                    .iter()
                    .map(|node| {
                        let lang = detect_lang_code(&node.word);
                        let sv = self.infer_token_sem_vec(&node.word, Some(&lang));
                        g::LatticeCand {
                            surface: node.word.clone(),
                            lang_code: lang,
                            lex_logp: 0.0,
                            sem_vec: sv,
                        }
                    })
                    .collect();
                let hyp = g::ruhi_score_sequence_ref(
                    &self.registry,
                    &self.analyst,
                    &init_prev2,
                    &init_prev1,
                    &init_ctx,
                    &seq_cands,
                    eff_lambda_lm,
                    self.config.lambda_sem,
                );
                if idx == 0 {
                    baseline_gold = Some(hyp.total_score);
                }
                raw_gold_scores.push(Some(hyp.total_score));
            }
        } else {
            raw_gold_scores.resize(nbest.len(), None);
        }

        let tlm_base_opt = tlm_seq_scores
            .as_ref()
            .and_then(|v| v.iter().flatten().copied().next().or(v[0]));
        let tlm2_base_opt = tlm2_seq_scores
            .as_ref()
            .map(|v| v.first().and_then(|x| *x).unwrap_or(-16.0));

        let cap = self.config.delta_cap.max(0.0);
        let route_scale = if eff_auto_route {
            if explicit_hits >= 1 {
                1.0
            } else {
                0.60
            }
        } else {
            1.0
        };
        let eff_scale = route_scale * scale;
        let tlm_punct_boost = if has_punct_tlm_hit { 2.0 } else { 1.0 };
        let tlm2_boost = if has_punct_tlm_hit || has_v2_lora_hit {
            2.2
        } else if tlm2_res_high_conf {
            2.0
        } else {
            1.0
        };

        let mut deltas = vec![0.0_f64; nbest.len()];
        let mut any_non_zero = false;
        if let Some(base) = baseline_gold {
            for (idx, gold_opt) in raw_gold_scores.into_iter().enumerate() {
                if let Some(gs) = gold_opt {
                    deltas[idx] += (gs - base) * eff_scale;
                    any_non_zero = true;
                }
            }
        }
        if let (Some(ref t_scores), Some(t_base)) = (tlm_seq_scores, tlm_base_opt) {
            for (idx, t_opt) in t_scores.iter().enumerate() {
                if let Some(ts) = t_opt {
                    deltas[idx] +=
                        self.config.lambda_transformer * tlm_punct_boost * (*ts - t_base) * eff_scale;
                    any_non_zero = true;
                }
            }
        }
        if let (Some(ref t2_scores), Some(t2_base)) = (tlm2_seq_scores, tlm2_base_opt) {
            for (idx, t2_opt) in t2_scores.iter().enumerate() {
                if let Some(ts2) = t2_opt {
                    deltas[idx] +=
                        self.config.lambda_transformer_v2 * tlm2_boost * (*ts2 - t2_base) * eff_scale;
                    any_non_zero = true;
                }
            }
        }
        if has_corr_hit {
            if let Some(c_base) = corr_base {
                for (idx, c_opt) in corr_raw_scores.into_iter().enumerate() {
                    if let Some(cs) = c_opt {
                        let c_diff = cs - c_base;
                        if c_diff.abs() > 1e-6 {
                            deltas[idx] += c_diff;
                            any_non_zero = true;
                        }
                    }
                }
            }
        }
        if !any_non_zero {
            return None;
        }
        let max_abs = deltas
            .iter()
            .map(|d| d.abs())
            .fold(0.0_f64, f64::max);
        let scaled = if cap > 0.0 && max_abs > cap {
            let factor = cap / max_abs;
            deltas.into_iter().map(|d| d * factor).collect()
        } else if cap == 0.0 {
            vec![0.0_f64; deltas.len()]
        } else {
            deltas
        };
        Some(scaled)
    }

    /// 專供雙語詞網格（`dag_has_bilingual == true`）使用的 N-Best 增量評分：
    /// 以每詞平均分數消除跨詞數 OOV 累加偏差，並以較寬尺度對齊 `multi_char_bonus` 差距。
    pub fn score_bilingual_nbest_deltas(
        &self,
        ctx_prefix: &str,
        nbest: &[(Vec<LatticeNode>, f64)],
        scale: f64,
    ) -> Option<Vec<f64>> {
        let has_models = self.registry.models.iter().any(|m| m.weight > 0.0);
        if !has_models || nbest.len() <= 1 || scale <= 0.0 {
            return None;
        }
        let top1_viterbi = nbest
            .iter()
            .map(|(_, sc)| *sc)
            .fold(f64::NEG_INFINITY, f64::max);

        let eff_lambda_lm = if self.config.follow_runtime_config {
            let rt = get_runtime_config();
            if !rt.enabled {
                self.config.lambda_lm
            } else {
                rt.lambda_lm
            }
        } else {
            self.config.lambda_lm
        };

        let (init_prev2, init_prev1) = self.resolve_initial_prev(ctx_prefix);
        let init_ctx = if self.running_ctx.is_empty() && !ctx_prefix.is_empty() {
            let pref_toks = tokenize_mixed_text(ctx_prefix);
            let mut ctx = Vec::new();
            for t in pref_toks.iter().rev().take(4).rev() {
                let sv = self.infer_token_sem_vec(t, None);
                ctx = g::semantic_update_ctx_ref(&self.analyst, &ctx, &sv);
            }
            ctx
        } else {
            self.running_ctx.clone()
        };

        const BILINGUAL_MARGIN: f64 = 36.0;
        const BILINGUAL_CAP: f64 = 64.0;

        let mut raw_avg_scores = Vec::<Option<f64>>::with_capacity(nbest.len());
        let mut baseline_avg: Option<f64> = None;

        for (idx, (nodes, v_sc)) in nbest.iter().enumerate() {
            if top1_viterbi - *v_sc > BILINGUAL_MARGIN {
                raw_avg_scores.push(None);
                continue;
            }
            let seq_cands: Vec<g::LatticeCand> = nodes
                .iter()
                .map(|node| {
                    let lang = detect_lang_code(&node.word);
                    let sv = self.infer_token_sem_vec(&node.word, Some(&lang));
                    g::LatticeCand {
                        surface: node.word.clone(),
                        lang_code: lang,
                        lex_logp: 0.0,
                        sem_vec: sv,
                    }
                })
                .collect();
            let hyp = g::ruhi_score_sequence_ref(
                &self.registry,
                &self.analyst,
                &init_prev2,
                &init_prev1,
                &init_ctx,
                &seq_cands,
                eff_lambda_lm,
                self.config.lambda_sem,
            );
            let avg_sc = (hyp.lm_score + self.config.lambda_sem * hyp.sem_score)
                / (nodes.len().max(1) as f64);
            if idx == 0 {
                baseline_avg = Some(avg_sc);
            }
            raw_avg_scores.push(Some(avg_sc));
        }

        let base = baseline_avg?;
        let deltas = raw_avg_scores
            .into_iter()
            .map(|sc_opt| match sc_opt {
                Some(sc) => ((sc - base) * 8.0 * scale).clamp(-BILINGUAL_CAP, BILINGUAL_CAP),
                None => 0.0,
            })
            .collect();
        Some(deltas)
    }

    /// 以編譯後的 GOLD 函式對 `ViterbiRouter` 之 N-Best 候選路徑進行多語料庫與語意向量聯合重排。
    /// 僅取相對於 Top-1 的增量差並限幅於 `[-delta_cap, +delta_cap]`，確保分數尺度穩定。
    pub fn rerank_viterbi_nbest(
        &self,
        ctx_prefix: &str,
        nbest: &[(Vec<LatticeNode>, f64)],
    ) -> Option<(Vec<LatticeNode>, f64)> {
        self.rerank_viterbi_nbest_inner(ctx_prefix, nbest, false)
    }

    fn rerank_viterbi_nbest_inner(
        &self,
        ctx_prefix: &str,
        nbest: &[(Vec<LatticeNode>, f64)],
        force_active: bool,
    ) -> Option<(Vec<LatticeNode>, f64)> {
        let deltas = self.score_viterbi_nbest_deltas_inner(ctx_prefix, nbest, false, 1.0, force_active)?;
        let mut best_idx = 0usize;
        let mut best_score = f64::NEG_INFINITY;

        for (idx, ((_, v_sc), delta)) in nbest.iter().zip(deltas.iter()).enumerate() {
            let fused = *v_sc + *delta;
            if fused > best_score {
                best_score = fused;
                best_idx = idx;
            }
        }

        Some((nbest[best_idx].0.clone(), best_score))
    }

    /// 記錄使用者確認送出之文字，同步推進語意脈絡向量並以平滑頻次更新 `"user_adaptive"` 線上個人語言模型（保留跨標點子句邊界）。
    pub fn record_committed(&mut self, text: &str) {
        let is_para_break = text.contains("\n\n")
            || text.contains("\r\n\r\n")
            || (text.trim().is_empty() && (text.contains('\n') || text.contains('\r')));
        if is_para_break {
            self.running_ctx.clear();
            self.recent_tokens.clear();
            return;
        }

        let tokens = tokenize_mixed_text_with_boundaries(text);
        if tokens.is_empty() {
            return;
        }

        let mut prev2 = self
            .recent_tokens
            .iter()
            .rev()
            .nth(1)
            .cloned()
            .unwrap_or_else(|| "<bos>".to_string());
        let mut prev1 = self
            .recent_tokens
            .last()
            .cloned()
            .unwrap_or_else(|| "<bos>".to_string());

        for tok in &tokens {
            let is_boundary = tok == PUNCT_BOUNDARY_TOK || tok == EOS_BOUNDARY_TOK;
            if !is_boundary {
                let sem_vec = self.infer_token_sem_vec(tok, None);
                self.running_ctx =
                    g::semantic_update_ctx_ref(&self.analyst, &self.running_ctx, &sem_vec);

                if self.user_uni_counts.len() >= MAX_USER_NGRAM_ENTRIES
                    && !self.user_uni_counts.contains_key(tok)
                {
                    prune_top_half(&mut self.user_uni_counts);
                }
                *self.user_uni_counts.entry(tok.clone()).or_insert(0) += 1;
            }

            if prev1 != "<bos>" && !is_boundary {
                let bi_k = (prev1.clone(), tok.clone());
                if self.user_bi_counts.len() >= MAX_USER_NGRAM_ENTRIES
                    && !self.user_bi_counts.contains_key(&bi_k)
                {
                    prune_top_half(&mut self.user_bi_counts);
                }
                *self.user_bi_counts.entry(bi_k).or_insert(0) += 1;
            }
            if prev2 != "<bos>" && prev1 != "<bos>" && !is_boundary {
                let tri_k = (prev2.clone(), prev1.clone(), tok.clone());
                if self.user_tri_counts.len() >= MAX_USER_NGRAM_ENTRIES
                    && !self.user_tri_counts.contains_key(&tri_k)
                {
                    prune_top_half(&mut self.user_tri_counts);
                }
                *self.user_tri_counts.entry(tri_k).or_insert(0) += 1;
            }

            prev2 = prev1;
            prev1 = tok.clone();
            self.recent_tokens.push(tok.clone());
        }
        if self.recent_tokens.len() > 4 {
            let keep_from = self.recent_tokens.len() - 4;
            self.recent_tokens.drain(..keep_from);
        }

        self.rebuild_user_adaptive_model();
    }

    /// 記錄使用者透過選字或 Q 鍵修正之同音字選擇，並於跨標點／句首邊界建立即時對比偏好記憶。
    pub fn record_correction(
        &mut self,
        prev_ctx: &str,
        rejected: &str,
        accepted: &str,
        _next_ctx: &str,
    ) {
        let rej = rejected.trim();
        let acc = accepted.trim();
        if rej.is_empty() || acc.is_empty() || rej == acc {
            return;
        }
        let boundary = self.resolve_boundary_token(prev_ctx);
        self.record_episodic_correction(&boundary, rej, acc);
        if boundary == PUNCT_BOUNDARY_TOK || boundary == EOS_BOUNDARY_TOK || boundary == "<bos>" {
            for b in [PUNCT_BOUNDARY_TOK, EOS_BOUNDARY_TOK, "<bos>"] {
                if b != boundary {
                    self.record_episodic_correction(b, rej, acc);
                }
            }
        }
        let bump = |map: &mut HashMap<(String, String), f64>, ctx_tok: &str, w: &str, delta: f64| {
            let e = map
                .entry((ctx_tok.to_string(), w.to_string()))
                .or_insert(0.0);
            *e = (*e + delta).clamp(-8.0, 8.0);
        };
        bump(&mut self.user_correction_deltas, &boundary, acc, 4.5);
        bump(&mut self.user_correction_deltas, &boundary, rej, -4.5);
        if boundary == PUNCT_BOUNDARY_TOK || boundary == EOS_BOUNDARY_TOK || boundary == "<bos>" {
            for b in [PUNCT_BOUNDARY_TOK, EOS_BOUNDARY_TOK, "<bos>"] {
                if b != boundary {
                    bump(&mut self.user_correction_deltas, b, acc, 4.0);
                    bump(&mut self.user_correction_deltas, b, rej, -4.0);
                }
            }
        }
        *self.user_uni_counts.entry(acc.to_string()).or_insert(0) += 1;
        *self
            .user_bi_counts
            .entry((boundary, acc.to_string()))
            .or_insert(0) += 1;
        self.rebuild_user_adaptive_model();

        if !self.transformer_v2_models.is_empty() {
            let mut pref_toks = self.resolve_v2_prefix_tokens(prev_ctx);
            if pref_toks.is_empty() {
                pref_toks.push("<bos>".to_string());
            }
            let acc_toks = self.tokenize_v2(acc);
            let mut lora_updated = false;
            for entry in &mut self.transformer_v2_models {
                if entry.weight <= 0.0 {
                    continue;
                }
                let max_ctx = (entry.model.cfg.max_seq - 1).max(1) as usize;
                let mut rolling_ctx = pref_toks.clone();
                for tok in &acc_toks {
                    if entry.model.tok_to_id.get(tok).is_some_and(|&id| id > 0) {
                        let start = rolling_ctx.len().saturating_sub(max_ctx);
                        let step_ctx = rolling_ctx[start..].to_vec();
                        for _ in 0..3 {
                            let _ = gt2::qtlm2_lora_adapt_step_ref(
                                &entry.model,
                                &mut entry.lora,
                                &step_ctx,
                                tok,
                                0.18,
                            );
                        }
                        entry.lora_steps += 1;
                        lora_updated = true;
                    }
                    rolling_ctx.push(tok.clone());
                }
            }
            if lora_updated && self.user_lora_path.is_some() {
                let _ = self.save_user_lora();
            }
        }
    }

    fn rebuild_user_adaptive_model(&mut self) {
        let id_s = USER_ADAPTIVE_MODEL_ID.to_string();
        let lang_s = "multi".to_string();
        let dom_s = "user_adaptive".to_string();
        let mut model = g::lm_new_ref(
            &id_s,
            &lang_s,
            &dom_s,
            self.config.user_adaptive_weight,
            -0.35,
            -11.5,
        );
        let uni_total: f64 = self.user_uni_counts.values().map(|&c| c as f64).sum();
        if uni_total > 0.0 {
            let denom = uni_total + 12.0;
            for (w, &cnt) in &self.user_uni_counts {
                model.unigrams.insert(w.clone(), ((cnt as f64 + 0.5) / denom).ln());
            }
        }
        for ((p1, w), &cnt) in &self.user_bi_counts {
            let base_cnt = self.user_uni_counts.get(p1).copied().unwrap_or(1) as f64;
            let lp = ((cnt as f64 + 0.6) / (base_cnt + 2.5)).ln();
            model.bigrams.insert(g::lm_key2_ref(p1, w), lp);
        }
        for ((p2, p1, w), &cnt) in &self.user_tri_counts {
            let bi_cnt = self
                .user_bi_counts
                .get(&(p2.clone(), p1.clone()))
                .copied()
                .unwrap_or(1) as f64;
            let lp = ((cnt as f64 + 0.8) / (bi_cnt + 1.5)).ln();
            model.trigrams.insert(g::lm_key3_ref(p2, p1, w), lp);
        }
        if let Some(slot) = self.registry.models.iter_mut().find(|m| m.id == USER_ADAPTIVE_MODEL_ID) {
            *slot = model;
        } else {
            self.registry.models.push(model);
        }
    }

    fn resolve_initial_prev(&self, ctx_prefix: &str) -> (String, String) {
        let trimmed = ctx_prefix.trim();
        if !trimmed.is_empty() {
            let toks = tokenize_mixed_text(trimmed);
            if !toks.is_empty() {
                let p1 = toks.last().cloned().unwrap_or_else(|| "<bos>".to_string());
                let p2 = toks
                    .iter()
                    .rev()
                    .nth(1)
                    .cloned()
                    .unwrap_or_else(|| "<bos>".to_string());
                return (p2, p1);
            }
        }
        let p1 = self
            .recent_tokens
            .last()
            .cloned()
            .unwrap_or_else(|| "<bos>".to_string());
        let p2 = self
            .recent_tokens
            .iter()
            .rev()
            .nth(1)
            .cloned()
            .unwrap_or_else(|| "<bos>".to_string());
        (p2, p1)
    }
}

fn summarize_model(m: &g::LmModel) -> GoldLmModelSummary {
    GoldLmModelSummary {
        id: m.id.clone(),
        lang_code: m.lang_code.clone(),
        domain: m.domain.clone(),
        weight: m.weight,
        unigrams: m.unigrams.len(),
        bigrams: m.bigrams.len(),
        trigrams: m.trigrams.len(),
    }
}

fn summarize_transformer(t: &GoldTransformerEntry) -> GoldTransformerSummary {
    GoldTransformerSummary {
        id: t.id.clone(),
        domain: t.domain.clone(),
        weight: t.weight,
        vocab_size: t.model.cfg.vocab_size.max(0) as usize,
        d_model: t.model.cfg.d_model.max(0) as usize,
        n_heads: t.model.cfg.n_heads.max(0) as usize,
        d_ff: t.model.cfg.d_ff.max(0) as usize,
        max_seq: t.model.cfg.max_seq.max(0) as usize,
        sha256: t.sha256.clone(),
    }
}

fn summarize_tokenizer(t: &GoldTokenizerEntry) -> GoldTokenizerSummary {
    GoldTokenizerSummary {
        id: t.id.clone(),
        vocab_size: t.tok.vocab.len(),
        merges: t.tok.merges.len(),
        sha256: t.sha256.clone(),
    }
}

fn summarize_transformer_v2(t: &GoldTransformerV2Entry) -> GoldTransformerV2Summary {
    GoldTransformerV2Summary {
        id: t.id.clone(),
        domain: t.domain.clone(),
        weight: t.weight,
        n_layers: t.model.cfg.n_layers.max(0) as usize,
        vocab_size: t.model.cfg.vocab_size.max(0) as usize,
        d_model: t.model.cfg.d_model.max(0) as usize,
        n_heads: t.model.cfg.n_heads.max(0) as usize,
        d_ff: t.model.cfg.d_ff.max(0) as usize,
        max_seq: t.model.cfg.max_seq.max(0) as usize,
        lora_rank: t.lora.rank.max(0) as usize,
        lora_steps: t.lora_steps,
        sha256: t.sha256.clone(),
    }
}

fn join_nodes_for_v2(nodes: &[LatticeNode]) -> String {
    let mut out = String::new();
    let mut prev_ascii = false;
    for n in nodes {
        let w = n.word.as_str();
        let cur_ascii = w.chars().next().is_some_and(|c| c.is_ascii_alphanumeric());
        if prev_ascii && cur_ascii && !out.ends_with(' ') {
            out.push(' ');
        }
        out.push_str(w);
        prev_ascii = w.chars().last().is_some_and(|c| c.is_ascii_alphanumeric());
    }
    out
}

fn pack_model_to_core(m: gp::gold_lm_core::LmModel) -> g::LmModel {
    g::LmModel {
        id: m.id,
        lang_code: m.lang_code,
        domain: m.domain,
        weight: m.weight,
        backoff_penalty: m.backoff_penalty,
        unk_logp: m.unk_logp,
        unigrams: m.unigrams,
        bigrams: m.bigrams,
        trigrams: m.trigrams,
    }
}

fn core_model_to_pack(m: &g::LmModel) -> gp::gold_lm_core::LmModel {
    gp::gold_lm_core::LmModel {
        id: m.id.clone(),
        lang_code: m.lang_code.clone(),
        domain: m.domain.clone(),
        weight: m.weight,
        backoff_penalty: m.backoff_penalty,
        unk_logp: m.unk_logp,
        unigrams: m.unigrams.clone(),
        bigrams: m.bigrams.clone(),
        trigrams: m.trigrams.clone(),
    }
}

fn read_tsv_header_id(path: &Path) -> Option<String> {
    let content = fs::read_to_string(path).ok()?;
    for raw_line in content.lines().take(16) {
        let line = raw_line.trim();
        if let Some(meta) = line.strip_prefix('#') {
            if let Some((k, v)) = meta.trim().split_once(':').or_else(|| meta.trim().split_once('=')) {
                if k.trim().eq_ignore_ascii_case("ID") {
                    let id = v.trim();
                    if !id.is_empty() {
                        return Some(id.to_string());
                    }
                }
            }
        } else if !line.is_empty() {
            break;
        }
    }
    path.file_stem()
        .and_then(|s| s.to_str())
        .map(str::to_string)
}

fn log_softmax_at(logits: &[f64], target_idx: usize) -> Option<f64> {
    let &target = logits.get(target_idx)?;
    if logits.is_empty() {
        return None;
    }
    let max_v = logits.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let mut sum_exp = 0.0_f64;
    for &x in logits {
        sum_exp += (x - max_v).exp();
    }
    if sum_exp <= 0.0 || !sum_exp.is_finite() {
        return None;
    }
    Some((target - max_v) - sum_exp.ln())
}

fn hyp_to_candidate(h: g::BeamHyp) -> GoldDecodeCandidate {
    GoldDecodeCandidate {
        text: h.text,
        tokens: h.tokens,
        lex_score: h.lex_score,
        lm_score: h.lm_score,
        sem_score: h.sem_score,
        total_score: h.total_score,
    }
}

fn normalize_prev_token(s: &str) -> &str {
    let t = s.trim();
    if t.is_empty() {
        "<bos>"
    } else {
        t
    }
}

fn parse_sem_vec_field(raw: &str) -> Result<Vec<f64>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for part in trimmed.split([',', ' ']) {
        let s = part.trim();
        if s.is_empty() {
            continue;
        }
        let v = s
            .parse::<f64>()
            .map_err(|_| format!("invalid float '{}' in semantic vector", s))?;
        out.push(v);
    }
    Ok(out)
}

fn normalize_dim(v: &[f64], dim: usize) -> Vec<f64> {
    let mut out = vec![0.0; dim];
    for (i, &val) in v.iter().take(dim).enumerate() {
        out[i] = val;
    }
    out
}

fn prune_top_half<K: Clone + Eq + std::hash::Hash>(map: &mut HashMap<K, u32>) {
    let mut entries: Vec<(K, u32)> = map.iter().map(|(k, &v)| (k.clone(), v)).collect();
    entries.sort_by(|a, b| b.1.cmp(&a.1));
    let keep = entries.len() / 2;
    map.clear();
    for (k, v) in entries.into_iter().take(keep) {
        map.insert(k, v);
    }
}

#[inline]
fn is_cjk(c: char) -> bool {
    ('\u{4E00}'..='\u{9FFF}').contains(&c)
        || ('\u{3400}'..='\u{4DBF}').contains(&c)
        || ('\u{F900}'..='\u{FAFF}').contains(&c)
}

#[inline]
fn is_kana(c: char) -> bool {
    ('\u{3040}'..='\u{30FF}').contains(&c)
}

#[inline]
fn is_hangul(c: char) -> bool {
    ('\u{AC00}'..='\u{D7AF}').contains(&c) || ('\u{1100}'..='\u{11FF}').contains(&c)
}

pub fn detect_lang_code(surface: &str) -> String {
    let mut cjk = 0usize;
    let mut latin = 0usize;
    let mut kana = 0usize;
    let mut hangul = 0usize;
    for ch in surface.chars() {
        if is_cjk(ch) {
            cjk += 1;
        } else if ch.is_ascii_alphabetic() {
            latin += 1;
        } else if is_kana(ch) {
            kana += 1;
        } else if is_hangul(ch) {
            hangul += 1;
        }
    }
    if hangul > 0 && hangul >= cjk {
        "ko_KR".to_string()
    } else if kana > 0 {
        "ja_JP".to_string()
    } else if cjk > 0 && latin > 0 {
        "zh_TW+en".to_string()
    } else if cjk > 0 {
        "zh_TW".to_string()
    } else if latin > 0 {
        "en_US".to_string()
    } else {
        "und".to_string()
    }
}

fn script_semantic_vec(surface: &str, lang_code: Option<&str>) -> Vec<f64> {
    let mut total = 0.0_f64;
    let mut cjk = 0.0_f64;
    let mut latin = 0.0_f64;
    let mut kana = 0.0_f64;
    let mut hangul = 0.0_f64;
    let mut digit = 0.0_f64;
    let mut punct = 0.0_f64;

    for ch in surface.chars() {
        total += 1.0;
        if is_cjk(ch) {
            cjk += 1.0;
        } else if ch.is_ascii_alphabetic() {
            latin += 1.0;
        } else if is_kana(ch) {
            kana += 1.0;
        } else if is_hangul(ch) {
            hangul += 1.0;
        } else if ch.is_ascii_digit() {
            digit += 1.0;
        } else {
            punct += 1.0;
        }
    }

    if let Some(lc) = lang_code {
        if lc.starts_with("ja") && kana == 0.0 && cjk > 0.0 {
            kana = 0.25 * total;
        } else if lc.starts_with("ko") && hangul == 0.0 && total > 0.0 {
            hangul = 0.25 * total;
        }
    }

    let inv = if total > 0.0 { 1.0 / total } else { 0.0 };
    let len_feat = (total / 8.0).min(1.0);
    vec![
        cjk * inv,
        latin * inv,
        kana * inv,
        hangul * inv,
        digit * inv,
        punct * inv,
        len_feat,
        0.0,
    ]
}

/// 將中英日韓混寫字串切分為可供多語言 LM 使用的細粒度詞元序列（保留歐文完整單字與中日韓 1~2 字片段，不保留標點邊界）。
pub fn tokenize_mixed_text(text: &str) -> Vec<String> {
    tokenize_mixed_text_inner(text, false)
}

/// 將中英日韓混寫字串切分為詞元序列，並保留 `<punct>` 與 `<eos>` 跨標點子句邊界詞元。
pub fn tokenize_mixed_text_with_boundaries(text: &str) -> Vec<String> {
    tokenize_mixed_text_inner(text, true)
}

fn tokenize_mixed_text_inner(text: &str, keep_boundaries: bool) -> Vec<String> {
    let mut out = Vec::new();
    let mut ascii_buf = String::new();
    let mut cjk_buf = Vec::<char>::new();

    let flush_ascii = |buf: &mut String, out: &mut Vec<String>| {
        if !buf.is_empty() {
            out.push(std::mem::take(buf));
        }
    };
    let flush_cjk = |buf: &mut Vec<char>, out: &mut Vec<String>| {
        if buf.is_empty() {
            return;
        }
        if buf.len() <= 4 {
            let whole: String = buf.iter().collect();
            out.push(whole);
            buf.clear();
            return;
        }
        // 超過 4 字的無空白連續漢字串以雙字片段切分
        let mut i = 0usize;
        while i < buf.len() {
            if i + 2 <= buf.len() {
                let s: String = buf[i..i + 2].iter().collect();
                out.push(s);
                i += 2;
            } else {
                out.push(buf[i].to_string());
                i += 1;
            }
        }
        buf.clear();
    };

    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            flush_cjk(&mut cjk_buf, &mut out);
            ascii_buf.push(ch);
        } else if is_cjk(ch) || is_kana(ch) || is_hangul(ch) {
            flush_ascii(&mut ascii_buf, &mut out);
            cjk_buf.push(ch);
        } else {
            flush_ascii(&mut ascii_buf, &mut out);
            flush_cjk(&mut cjk_buf, &mut out);
            if keep_boundaries {
                let boundary = match ch {
                    '，' | ',' | '、' | '；' | ';' | '：' | ':' => Some(PUNCT_BOUNDARY_TOK),
                    '。' | '？' | '?' | '！' | '!' | '…' | '\n' => Some(EOS_BOUNDARY_TOK),
                    _ => None,
                };
                if let Some(b_tok) = boundary {
                    if out.last().map(String::as_str) != Some(b_tok) {
                        out.push(b_tok.to_string());
                    }
                }
            }
        }
    }
    flush_ascii(&mut ascii_buf, &mut out);
    flush_cjk(&mut cjk_buf, &mut out);
    out
}

// ============================================================================
// ABI-Invariant Per-Engine Side Table (keyed by TransitionEngine::cache_lm_key)
// ============================================================================

static ENGINE_GOLD_LM: OnceLock<RwLock<HashMap<usize, GoldSemanticAnalyst>>> = OnceLock::new();
static GLOBAL_GOLD_LM: OnceLock<RwLock<Option<GoldSemanticAnalyst>>> = OnceLock::new();

fn store() -> &'static RwLock<HashMap<usize, GoldSemanticAnalyst>> {
    ENGINE_GOLD_LM.get_or_init(|| RwLock::new(HashMap::new()))
}

fn global_store() -> &'static RwLock<Option<GoldSemanticAnalyst>> {
    GLOBAL_GOLD_LM.get_or_init(|| RwLock::new(None))
}

/// 供離線基準評估工具（如 `ruhi_eval --gold-lm`）在多執行緒背景複製 `RuhiEngine` 時提供全域唯讀後備模型。
pub fn set_global_eval_override(analyst: Option<GoldSemanticAnalyst>) {
    if let Ok(mut g_opt) = global_store().write() {
        *g_opt = analyst;
    }
}

pub fn set_config_for_key(
    key: usize,
    lambda_lm: Option<f64>,
    lambda_sem: Option<f64>,
    delta_cap: Option<f64>,
) {
    if key == 0 {
        return;
    }
    if let Ok(mut map) = store().write() {
        if let Some(a) = map.get_mut(&key) {
            if let Some(v) = lambda_lm {
                a.config.lambda_lm = v;
            }
            if let Some(v) = lambda_sem {
                a.config.lambda_sem = v;
            }
            if let Some(v) = delta_cap {
                a.config.delta_cap = v;
            }
        }
    }
}

#[inline]
pub fn is_active_for_key(key: usize) -> bool {
    if key == 0 {
        return false;
    }
    if let Ok(map) = store().read() {
        if let Some(a) = map.get(&key) {
            return a.is_active();
        }
    }
    global_store()
        .read()
        .ok()
        .and_then(|g| g.as_ref().map(|a| a.is_active()))
        .unwrap_or(false)
}

pub fn enable_builtin_for_key(key: usize) {
    if key == 0 {
        return;
    }
    if let Ok(mut map) = store().write() {
        map.insert(key, GoldSemanticAnalyst::with_builtin_multilang());
    }
}

pub fn set_enabled_for_key(key: usize, enabled: bool) {
    if key == 0 {
        return;
    }
    if let Ok(mut map) = store().write() {
        if let Some(a) = map.get_mut(&key) {
            a.config.enabled = enabled;
        } else if enabled {
            let mut a = GoldSemanticAnalyst::new();
            a.config.enabled = true;
            map.insert(key, a);
        }
    }
}

pub fn mount_tsv_str_for_key(
    key: usize,
    default_id: &str,
    tsv: &str,
) -> Result<GoldLmModelSummary, String> {
    if key == 0 {
        return Err("invalid engine key (0)".to_string());
    }
    let mut map = store()
        .write()
        .map_err(|_| "ENGINE_GOLD_LM lock poisoned".to_string())?;
    let entry = map.entry(key).or_insert_with(GoldSemanticAnalyst::new);
    entry.mount_tsv_str(default_id, tsv)
}

pub fn mount_tsv_file_for_key(
    key: usize,
    path: &Path,
) -> Result<GoldLmModelSummary, String> {
    if key == 0 {
        return Err("invalid engine key (0)".to_string());
    }
    let mut map = store()
        .write()
        .map_err(|_| "ENGINE_GOLD_LM lock poisoned".to_string())?;
    let entry = map.entry(key).or_insert_with(GoldSemanticAnalyst::new);
    entry.mount_tsv_file(path)
}

pub fn mount_glmp_file_for_key(
    key: usize,
    path: &Path,
) -> Result<GoldLmModelSummary, String> {
    if key == 0 {
        return Err("invalid engine key (0)".to_string());
    }
    let mut map = store()
        .write()
        .map_err(|_| "ENGINE_GOLD_LM lock poisoned".to_string())?;
    let entry = map.entry(key).or_insert_with(GoldSemanticAnalyst::new);
    entry.mount_glmp_file(path)
}

pub fn mount_glmt_file_for_key(
    key: usize,
    path: &Path,
) -> Result<GoldTransformerSummary, String> {
    if key == 0 {
        return Err("invalid engine key (0)".to_string());
    }
    let mut map = store()
        .write()
        .map_err(|_| "ENGINE_GOLD_LM lock poisoned".to_string())?;
    let entry = map.entry(key).or_insert_with(GoldSemanticAnalyst::new);
    entry.mount_glmt_file(path)
}

pub fn list_transformers_for_key(key: usize) -> Vec<GoldTransformerSummary> {
    if key == 0 {
        return Vec::new();
    }
    let Ok(map) = store().read() else {
        return Vec::new();
    };
    map.get(&key)
        .map(|a| a.list_transformers())
        .unwrap_or_default()
}

pub fn mount_gltk_file_for_key(key: usize, path: &Path) -> Result<GoldTokenizerSummary, String> {
    if key == 0 {
        return Err("invalid engine key (0)".to_string());
    }
    let mut map = store()
        .write()
        .map_err(|_| "ENGINE_GOLD_LM lock poisoned".to_string())?;
    let entry = map.entry(key).or_insert_with(GoldSemanticAnalyst::new);
    entry.mount_gltk_file(path)
}

pub fn mount_glmt2_file_for_key(
    key: usize,
    path: &Path,
) -> Result<GoldTransformerV2Summary, String> {
    if key == 0 {
        return Err("invalid engine key (0)".to_string());
    }
    let mut map = store()
        .write()
        .map_err(|_| "ENGINE_GOLD_LM lock poisoned".to_string())?;
    let entry = map.entry(key).or_insert_with(GoldSemanticAnalyst::new);
    entry.mount_glmt2_file(path)
}

pub fn list_transformers_v2_for_key(key: usize) -> Vec<GoldTransformerV2Summary> {
    if key == 0 {
        return Vec::new();
    }
    let Ok(map) = store().read() else {
        return Vec::new();
    };
    map.get(&key)
        .map(|a| a.list_transformers_v2())
        .unwrap_or_default()
}

pub fn mount_dir_for_key(key: usize, dir: &Path) -> usize {
    if key == 0 {
        return 0;
    }
    let Ok(mut map) = store().write() else {
        return 0;
    };
    let entry = map.entry(key).or_insert_with(GoldSemanticAnalyst::new);
    entry.mount_dir(dir)
}

/// 供 `ruhi-tsf` 執行期掛載 `data/gold_lm/` 目錄（掃描 `*.tsv` 並驗證 `master_multilang.goldlm.json`），
/// 並設定 `follow_runtime_config = true` 以即時響應設定介面之熱開關與參數切換。
pub fn mount_gold_lm_dir_for_key(key: usize, dir: &Path) -> Result<usize, String> {
    if key == 0 {
        return Err("invalid engine key (0)".to_string());
    }
    if !dir.is_dir() {
        return Err(format!("gold_lm dir does not exist: {}", dir.display()));
    }
    let master_path = dir.join("master_multilang.goldlm.json");
    if master_path.is_file() {
        let pack = super::gold_tensor_lm::GoldTensorPackFile::load_from_file(&master_path)?;
        if !pack.verify_integrity() {
            return Err("master_multilang.goldlm.json integrity verification failed".to_string());
        }
    }
    let mut map = store()
        .write()
        .map_err(|_| "ENGINE_GOLD_LM lock poisoned".to_string())?;
    let entry = map.entry(key).or_insert_with(GoldSemanticAnalyst::new);
    let n = entry.mount_dir(dir);
    #[cfg(not(test))]
    if let Ok(appdata) = std::env::var("APPDATA") {
        let user_lora = PathBuf::from(appdata)
            .join("Ruhi")
            .join("data")
            .join("user_lora.gllr");
        if user_lora.is_file() {
            let _ = entry.load_gllr_file(&user_lora);
        }
        entry.set_user_lora_path(Some(user_lora));
    }
    entry.config.follow_runtime_config = true;
    Ok(n)
}

pub fn unmount_for_key(key: usize, id: &str) -> bool {
    if key == 0 {
        return false;
    }
    let Ok(mut map) = store().write() else {
        return false;
    };
    map.get_mut(&key).is_some_and(|a| a.unmount_model(id))
}

pub fn set_weight_for_key(key: usize, id: &str, weight: f64) -> bool {
    if key == 0 {
        return false;
    }
    let Ok(mut map) = store().write() else {
        return false;
    };
    map.get_mut(&key)
        .is_some_and(|a| a.set_model_weight(id, weight))
}

pub fn list_models_for_key(key: usize) -> Vec<GoldLmModelSummary> {
    if key == 0 {
        return Vec::new();
    }
    let Ok(map) = store().read() else {
        return Vec::new();
    };
    map.get(&key).map(|a| a.list_models()).unwrap_or_default()
}

pub fn rerank_candidates_for_key(
    key: usize,
    prev2: &str,
    prev1: &str,
    cands: &[GoldCandInput],
) -> Vec<GoldDecodeCandidate> {
    if key == 0 {
        return Vec::new();
    }
    let Ok(map) = store().read() else {
        return Vec::new();
    };
    let Some(a) = map.get(&key) else {
        return cands
            .iter()
            .map(|c| GoldDecodeCandidate {
                text: c.surface.clone(),
                tokens: vec![c.surface.clone()],
                lex_score: c.lex_logp,
                lm_score: 0.0,
                sem_score: 0.0,
                total_score: c.lex_logp,
            })
            .collect();
    };
    a.rerank_candidates(prev2, prev1, cands)
}

pub fn decode_lattice_for_key(
    key: usize,
    slots: &[GoldSlotInput],
    beam_width: Option<usize>,
) -> Vec<GoldDecodeCandidate> {
    if key == 0 {
        return Vec::new();
    }
    let Ok(map) = store().read() else {
        return Vec::new();
    };
    let Some(a) = map.get(&key) else {
        return Vec::new();
    };
    a.decode_lattice(slots, beam_width)
}

pub fn propose_v2_dag_beam_paths_for_key(
    key: usize,
    ctx_prefix: &str,
    dag: &HashMap<usize, Vec<LatticeNode>>,
    n_syllables: usize,
    existing_nbest: &[(Vec<LatticeNode>, f64)],
) -> Vec<(Vec<LatticeNode>, f64)> {
    if key == 0 {
        return Vec::new();
    }
    if let Ok(map) = store().read() {
        if let Some(a) = map.get(&key) {
            return a.propose_v2_dag_beam_paths(ctx_prefix, dag, n_syllables, existing_nbest);
        }
    }
    if let Ok(g_opt) = global_store().read() {
        if let Some(a) = g_opt.as_ref() {
            return a.propose_v2_dag_beam_paths(ctx_prefix, dag, n_syllables, existing_nbest);
        }
    }
    Vec::new()
}

pub fn score_nbest_deltas_for_key(
    key: usize,
    ctx_prefix: &str,
    nbest: &[(Vec<LatticeNode>, f64)],
    require_explicit_hit: bool,
    scale: f64,
) -> Option<Vec<f64>> {
    if key == 0 {
        return None;
    }
    if let Ok(map) = store().read() {
        if let Some(a) = map.get(&key) {
            return a.score_viterbi_nbest_deltas(ctx_prefix, nbest, require_explicit_hit, scale);
        }
    }
    if let Ok(g_opt) = global_store().read() {
        if let Some(a) = g_opt.as_ref() {
            return a.score_viterbi_nbest_deltas(ctx_prefix, nbest, require_explicit_hit, scale);
        }
    }
    None
}

pub fn rerank_nbest_for_key(
    key: usize,
    ctx_prefix: &str,
    nbest: &[(Vec<LatticeNode>, f64)],
) -> Option<(Vec<LatticeNode>, f64)> {
    if key == 0 {
        return None;
    }
    if let Ok(map) = store().read() {
        if let Some(a) = map.get(&key) {
            return a.rerank_viterbi_nbest(ctx_prefix, nbest);
        }
    }
    if let Ok(g_opt) = global_store().read() {
        if let Some(a) = g_opt.as_ref() {
            return a.rerank_viterbi_nbest(ctx_prefix, nbest);
        }
    }
    None
}

fn builtin_multilang_fallback() -> &'static GoldSemanticAnalyst {
    static FALLBACK: OnceLock<GoldSemanticAnalyst> = OnceLock::new();
    FALLBACK.get_or_init(GoldSemanticAnalyst::with_builtin_multilang)
}

/// 供雙語詞網格（含注入之 ASCII 縮寫節點）專用的 GOLD LM N-Best 增量評分。
/// 優先使用該引擎已掛載之 GOLD LM（即便全域設定未手動啟用），若尚未掛載或無差值則退回內建多語模型。
pub fn score_bilingual_nbest_deltas_for_key(
    key: usize,
    ctx_prefix: &str,
    nbest: &[(Vec<LatticeNode>, f64)],
    scale: f64,
) -> Option<Vec<f64>> {
    if nbest.len() <= 1 || scale <= 0.0 {
        return None;
    }
    if key != 0 {
        if let Ok(map) = store().read() {
            if let Some(a) = map.get(&key) {
                if let Some(deltas) = a.score_bilingual_nbest_deltas(ctx_prefix, nbest, scale) {
                    if deltas.iter().any(|&d| d.abs() > 1e-6) {
                        return Some(deltas);
                    }
                }
            }
        }
    }
    if let Ok(g_opt) = global_store().read() {
        if let Some(a) = g_opt.as_ref() {
            if let Some(deltas) = a.score_bilingual_nbest_deltas(ctx_prefix, nbest, scale) {
                if deltas.iter().any(|&d| d.abs() > 1e-6) {
                    return Some(deltas);
                }
            }
        }
    }
    builtin_multilang_fallback().score_bilingual_nbest_deltas(ctx_prefix, nbest, scale)
}

/// 供雙語詞網格（含注入之 ASCII 縮寫節點）專用的 GOLD LM N-Best 重排。
pub fn rerank_bilingual_nbest_for_key(
    key: usize,
    ctx_prefix: &str,
    nbest: &[(Vec<LatticeNode>, f64)],
) -> Option<(Vec<LatticeNode>, f64)> {
    let deltas = score_bilingual_nbest_deltas_for_key(key, ctx_prefix, nbest, 1.0)?;
    let mut best_idx = 0usize;
    let mut best_score = f64::NEG_INFINITY;
    for (idx, ((_, v_sc), delta)) in nbest.iter().zip(deltas.iter()).enumerate() {
        let fused = *v_sc + *delta;
        if fused > best_score {
            best_score = fused;
            best_idx = idx;
        }
    }
    Some((nbest[best_idx].0.clone(), best_score))
}

pub fn record_committed_for_key(key: usize, text: &str) {
    if key == 0 || text.is_empty() {
        return;
    }
    let Ok(mut map) = store().write() else {
        return;
    };
    if let Some(a) = map.get_mut(&key) {
        if a.is_active() {
            a.record_committed(text);
        }
    }
}

pub fn record_correction_for_key(
    key: usize,
    prev_ctx: &str,
    rejected: &str,
    accepted: &str,
    next_ctx: &str,
) {
    if key == 0 || rejected == accepted {
        return;
    }
    let Ok(mut map) = store().write() else {
        return;
    };
    if let Some(a) = map.get_mut(&key) {
        if a.is_active() {
            a.record_correction(prev_ctx, rejected, accepted, next_ctx);
        }
    }
}

pub fn save_user_lora_for_key(key: usize) -> Result<PathBuf, String> {
    if key == 0 {
        return Err("invalid engine key (0)".to_string());
    }
    let map = store()
        .read()
        .map_err(|_| "ENGINE_GOLD_LM lock poisoned".to_string())?;
    let a = map
        .get(&key)
        .ok_or_else(|| "no GoldSemanticAnalyst mounted for key".to_string())?;
    a.save_user_lora()
}

pub fn remove_key(key: usize) {
    if key == 0 {
        return;
    }
    if let Ok(mut map) = store().write() {
        map.remove(&key);
    }
}

// ============================================================================
// Built-in Starter Multi-Language TSV Packs
// ============================================================================

const BUILTIN_ZH_TW_TSV: &str = "\
# ID: zh_tw_core
# LANG: zh_TW
# DOMAIN: general
# WEIGHT: 1.0
# BACKOFF: -0.45
# UNK: -10.5
U\t寫\t-2.0
U\t這座\t-2.2
U\t程式\t-2.5
U\t城市\t-2.5
U\t在家\t-2.3
U\t在\t-2.1
U\t再\t-2.1
U\t一次\t-2.2
U\t裡\t-2.4
U\t滑鼠\t-2.6
U\t辨識\t-2.5
U\t便是\t-2.7
U\t軟體\t-2.4
U\t開發\t-2.4
U\t系統\t-2.3
U\t效能\t-2.5
U\t自然\t-2.4
U\t語言\t-2.4
U\t語意\t-2.5
U\t分析\t-2.5
B\t寫\t程式\t-0.35
B\t寫\t城市\t-5.5
B\t這座\t城市\t-0.35
B\t這座\t程式\t-5.5
B\t在家\t裡\t-0.4
B\t再\t一次\t-0.35
B\t在\t一次\t-5.2
B\t難以\t辨識\t-0.4
B\t難以\t便是\t-5.2
B\t辨識\t滑鼠\t-0.45
B\t軟體\t開發\t-0.4
B\t系統\t效能\t-0.4
B\t自然\t語言\t-0.35
B\t語意\t分析\t-0.35
T\t這座\t美麗\t城市\t-0.25
T\t用\t心\t寫程式\t-0.4
S\t寫\t1.0,0.8,0.1,0.0,0.0,0.0,0.2,0.5
S\t程式\t1.0,0.85,0.1,0.0,0.0,0.0,0.4,0.6
S\t這座\t-0.8,-0.7,0.2,0.0,0.0,0.0,0.4,-0.5
S\t城市\t-0.9,-0.8,0.2,0.0,0.0,0.0,0.4,-0.6
S\t軟體\t0.95,0.8,0.1,0.0,0.0,0.0,0.4,0.55
S\t開發\t0.9,0.75,0.1,0.0,0.0,0.0,0.4,0.5
S\t語意\t0.85,0.7,0.2,0.0,0.0,0.0,0.4,0.45
S\t分析\t0.85,0.7,0.2,0.0,0.0,0.0,0.4,0.45
";

const BUILTIN_EN_US_TSV: &str = "\
# ID: en_us_core
# LANG: en_US
# DOMAIN: general
# WEIGHT: 1.0
# BACKOFF: -0.45
# UNK: -10.5
U\tGOLD\t-1.8
U\tRust\t-1.9
U\twrite\t-2.2
U\tcode\t-2.3
U\tcompile\t-2.4
U\tcompiler\t-2.4
U\tlanguage\t-2.2
U\tmodel\t-2.3
U\tsemantic\t-2.5
U\tanalyst\t-2.5
U\tinput\t-2.3
U\tmethod\t-2.3
B\twrite\tcode\t-0.4
B\tcompile\tGOLD\t-0.35
B\tRust\tcompiler\t-0.4
B\tlanguage\tmodel\t-0.35
B\tsemantic\tanalyst\t-0.35
B\tinput\tmethod\t-0.35
T\tGOLD\tlanguage\tcompiler\t-0.25
S\tGOLD\t0.95,0.9,0.1,0.0,0.0,0.0,0.5,0.7
S\tRust\t0.9,0.88,0.1,0.0,0.0,0.0,0.5,0.65
S\tsemantic\t0.82,0.72,0.2,0.0,0.0,0.0,0.6,0.4
";

const BUILTIN_ZH_EN_MIX_TSV: &str = "\
# ID: zh_en_code_switch
# LANG: zh_TW+en
# DOMAIN: tech_mix
# WEIGHT: 1.35
# BACKOFF: -0.4
# UNK: -11.0
U\tGOLD\t-1.6
U\tgold\t-1.6
U\tRust\t-1.7
U\tAI\t-1.6
U\t猜\t-1.6
U\tLLM\t-1.7
U\tAPI\t-1.7
U\tSDK\t-1.7
U\tRuhOS\t-1.9
U\tLinux\t-1.9
U\tWindows\t-1.9
B\t用\tGOLD\t-0.3
B\tGOLD\t寫\t-0.35
B\tGOLD\t金語言\t-0.2
B\tgold\t金語言\t-0.2
B\tGOLD\t語言\t-0.25
B\tgold\t語言\t-0.25
B\t金\t語言\t-0.2
B\t用\tRust\t-0.3
B\tRust\t寫\t-0.35
B\t全\tAI\t-0.25
B\t用\tAI\t-0.25
B\t讓\tAI\t-0.25
B\t靠\tAI\t-0.25
B\t由\tAI\t-0.25
B\t被\tAI\t-0.25
B\t跟\tAI\t-0.3
B\t給\tAI\t-0.3
B\t對\tAI\t-0.3
B\t為\tAI\t-0.3
B\t本地\tAI\t-0.3
B\t拖累\tAI\t-0.25
B\t推動\tAI\t-0.25
B\t加速\tAI\t-0.25
B\t導入\tAI\t-0.25
B\t整合\tAI\t-0.25
B\t輔助\tAI\t-0.25
B\t訓練\tAI\t-0.25
B\tAI\t規劃\t-0.25
B\tAI\t發展\t-0.25
B\tAI\t模型\t-0.25
B\tAI\t語意\t-0.25
B\tAI\t時代\t-0.25
B\tAI\t工具\t-0.25
B\tAI\t技術\t-0.25
B\tAI\t系統\t-0.25
B\tAI\t語言\t-0.25
B\tAI\t程式\t-0.25
B\tAI\t代理\t-0.25
B\tAI\t助理\t-0.25
B\tAI\t引擎\t-0.25
B\tAI\t推理\t-0.25
B\tAI\t訓練\t-0.25
B\tAI\t應用\t-0.25
B\tAI\t晶片\t-0.25
B\tAI\t運算\t-0.25
B\tAI\t產業\t-0.25
B\tAI\t架構\t-0.25
B\tAI\t設計\t-0.25
B\tAI\t寫\t-0.25
B\tAI\t幫\t-0.3
B\tAI\t做\t-0.3
B\t我\t猜\t-0.25
B\t你\t猜\t-0.25
B\t別\t猜\t-0.25
B\t亂\t猜\t-0.25
B\t瞎\t猜\t-0.25
B\t猜\t你\t-0.3
B\t猜\t不\t-0.25
B\t猜\t到\t-0.25
B\t猜\t中\t-0.25
B\t猜\t對\t-0.25
B\t猜\t錯\t-0.25
B\t語意\t分析\t-0.3
B\t在\tLinux\t-0.4
B\t在\tWindows\t-0.4
B\t跑\tRuhOS\t-0.35
T\t用\tGOLD\t寫\t-0.2
T\tGOLD\t寫\t程式\t-0.2
T\t用\tRust\t寫\t-0.25
T\tRust\t寫\t程式\t-0.25
T\t本地\tAI\t語意\t-0.25
T\tAI\t語意\t分析\t-0.25
S\tAI\t0.9,0.85,0.15,0.0,0.0,0.0,0.25,0.6
S\tRuhOS\t0.92,0.86,0.1,0.0,0.0,0.0,0.6,0.62
";

const BUILTIN_JA_JP_TSV: &str = "\
# ID: ja_jp_core
# LANG: ja_JP
# DOMAIN: general
# WEIGHT: 0.9
# BACKOFF: -0.45
# UNK: -10.5
U\t日本語\t-2.0
U\t入力\t-2.2
U\t漢字\t-2.1
U\t変換\t-2.2
U\t東京\t-2.0
U\t駅\t-2.3
U\t今日\t-2.1
U\t天気\t-2.2
B\t日本語\t入力\t-0.35
B\t漢字\t変換\t-0.35
B\t東京\t駅\t-0.4
B\t今日\t天気\t-0.4
S\t日本語\t0.2,0.0,0.9,0.0,0.0,0.0,0.4,0.3
S\t入力\t0.2,0.0,0.85,0.0,0.0,0.0,0.3,0.25
";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::router::{TransitionEngine, ViterbiRouter};
    use std::ffi::{CStr, CString};

    #[test]
    fn pluggable_multilang_ensemble_and_code_switching_decode() {
        let analyst = GoldSemanticAnalyst::with_builtin_multilang();
        let models = analyst.list_models();
        assert_eq!(models.len(), 4);

        // 測試 1: 跨語系混寫詞網格解碼「用GOLD寫程式」勝出「用狗的寫城市」
        let slots = vec![
            GoldSlotInput {
                cands: vec![GoldCandInput {
                    surface: "用".into(),
                    lang_code: None,
                    lex_logp: -0.5,
                    sem_vec: None,
                }],
            },
            GoldSlotInput {
                cands: vec![
                    GoldCandInput {
                        surface: "GOLD".into(),
                        lang_code: Some("en_US".into()),
                        lex_logp: -0.4,
                        sem_vec: None,
                    },
                    GoldCandInput {
                        surface: "狗的".into(),
                        lang_code: Some("zh_TW".into()),
                        lex_logp: -0.4,
                        sem_vec: None,
                    },
                ],
            },
            GoldSlotInput {
                cands: vec![GoldCandInput {
                    surface: "寫".into(),
                    lang_code: None,
                    lex_logp: -0.3,
                    sem_vec: None,
                }],
            },
            GoldSlotInput {
                cands: vec![
                    GoldCandInput {
                        surface: "程式".into(),
                        lang_code: None,
                        lex_logp: -0.5,
                        sem_vec: None,
                    },
                    GoldCandInput {
                        surface: "城市".into(),
                        lang_code: None,
                        lex_logp: -0.5,
                        sem_vec: None,
                    },
                ],
            },
        ];

        let hyps = analyst.decode_lattice(&slots, Some(4));
        assert!(!hyps.is_empty());
        assert_eq!(hyps[0].text, "用GOLD寫程式");

        // 測試 2: 單槽候選在「這座」語境下「城市」勝出「程式」
        let city_ranked = analyst.rerank_candidates(
            "<bos>",
            "這座",
            &[
                GoldCandInput {
                    surface: "程式".into(),
                    lang_code: None,
                    lex_logp: -0.5,
                    sem_vec: None,
                },
                GoldCandInput {
                    surface: "城市".into(),
                    lang_code: None,
                    lex_logp: -0.5,
                    sem_vec: None,
                },
            ],
        );
        assert_eq!(city_ranked[0].text, "城市");
    }

    #[test]
    fn dynamic_mount_weight_and_unmount_flips_ranking() {
        let mut analyst = GoldSemanticAnalyst::new();
        let base_tsv = "\
# ID: base
# LANG: zh_TW
# WEIGHT: 1.0
U\t檢驗\t-2.0
U\t檢鹽\t-2.0
B\t臨床\t檢驗\t-2.5
B\t臨床\t檢鹽\t-0.3
";
        analyst.mount_tsv_str("base", base_tsv).unwrap();

        let cands = vec![
            GoldCandInput {
                surface: "檢驗".into(),
                lang_code: Some("zh_TW".into()),
                lex_logp: -0.5,
                sem_vec: None,
            },
            GoldCandInput {
                surface: "檢鹽".into(),
                lang_code: Some("zh_TW".into()),
                lex_logp: -0.5,
                sem_vec: None,
            },
        ];
        assert_eq!(analyst.rerank_candidates("<bos>", "臨床", &cands)[0].text, "檢鹽");

        // 動態掛載醫學領域 TSV，權重較高，翻轉為「檢驗」勝出
        let med_tsv = "\
# ID: medical_domain
# LANG: zh_TW
# DOMAIN: medical
# WEIGHT: 3.0
U\t檢驗\t-1.2
B\t臨床\t檢驗\t-0.15
";
        let summary = analyst.mount_tsv_str("med", med_tsv).unwrap();
        assert_eq!(summary.id, "medical_domain");
        assert_eq!(analyst.rerank_candidates("<bos>", "臨床", &cands)[0].text, "檢驗");

        // 權重歸零並卸載後恢復原排名
        assert!(analyst.set_model_weight("medical_domain", 0.0));
        assert_eq!(analyst.rerank_candidates("<bos>", "臨床", &cands)[0].text, "檢鹽");
        assert!(analyst.unmount_model("medical_domain"));
        assert_eq!(analyst.list_models().len(), 1);
    }

    #[test]
    fn online_adaptive_learning_via_ruhi_engine_commits() {
        let mut engine = crate::RuhiEngine::new();
        engine.enable_gold_lm_builtin();

        // 多次提交使用者特定語境片語「量子 編譯器」
        for _ in 0..4 {
            engine.record_committed("量子 編譯器");
        }

        let models = engine.list_gold_lms();
        assert!(
            models.iter().any(|m| m.id == USER_ADAPTIVE_MODEL_ID),
            "expected user_adaptive model to be registered"
        );

        let ranked = engine.gold_rerank_candidates(
            "<bos>",
            "量子",
            &[
                GoldCandInput {
                    surface: "編意器".into(),
                    lang_code: Some("zh_TW".into()),
                    lex_logp: -0.5,
                    sem_vec: None,
                },
                GoldCandInput {
                    surface: "編譯器".into(),
                    lang_code: Some("zh_TW".into()),
                    lex_logp: -0.5,
                    sem_vec: None,
                },
            ],
        );
        assert_eq!(ranked[0].text, "編譯器");
    }

    #[test]
    fn viterbi_router_integrates_gold_lm_and_respects_disable_flag() {
        let router = ViterbiRouter::new();
        let mut trans = TransitionEngine::new();
        let domain_tsv = "\
# ID: semiconductor_domain
# LANG: zh_TW
# DOMAIN: tech
# WEIGHT: 4.0
U\t量子\t-1.0
U\t晶片\t-1.0
U\t晶騙\t-9.0
B\t量子\t晶片\t-0.1
B\t量子\t晶騙\t-8.0
";
        mount_tsv_str_for_key(trans.cache_lm_key(), "semiconductor_domain", domain_tsv).unwrap();

        // 構造 2 槽位歧義 LatticeDAG：[量子(0..1)] -> [晶片(1..2), 晶騙(1..2)]
        // 故意給予「晶騙」極高的詞典權重 (8000 vs 2000) 使純 Viterbi 選錯，
        // 驗證啟用 GOLD LM 時由領域模型「量子→晶片」翻盤，停用 "gold_lm" 規則後還原「量子晶騙」。
        let mut dag: HashMap<usize, Vec<LatticeNode>> = HashMap::new();
        dag.insert(
            0,
            vec![LatticeNode::new(0, 1, "量子", 5000, "ㄌㄧㄤˋ ㄗˇ")],
        );
        dag.insert(
            1,
            vec![
                LatticeNode::new(1, 2, "晶片", 2000, "ㄐㄧㄥ ㄆㄧㄢˋ"),
                LatticeNode::new(1, 2, "晶騙", 8000, "ㄐㄧㄥ ㄆㄧㄢˋ"),
            ],
        );

        let (best_on, _) = router.solve_best_path_with_prefix(2, &dag, Some(&mut trans), None);
        let text_on: String = best_on.iter().map(|n| n.word.as_str()).collect();
        assert_eq!(text_on, "量子晶片");

        trans.disabled_rules.insert(GOLD_LM_RULE_NAME.to_string());
        let (best_off, _) = router.solve_best_path_with_prefix(2, &dag, Some(&mut trans), None);
        let text_off: String = best_off.iter().map(|n| n.word.as_str()).collect();
        assert_eq!(text_off, "量子晶騙");
    }

    #[test]
    fn c_abi_gold_lm_roundtrip() {
        let eng = crate::ruhi_engine_create();
        assert!(!eng.is_null());

        assert_eq!(crate::ruhi_engine_enable_gold_lm_builtin(eng), 0);

        let custom_id = CString::new("rust_domain").unwrap();
        let custom_tsv = CString::new(
            "# LANG: en_US\n# WEIGHT: 2.0\nU\tborrow_checker\t-1.0\nB\tRust\tborrow_checker\t-0.2\n",
        )
        .unwrap();
        assert!(
            crate::ruhi_engine_mount_gold_lm_tsv_str(eng, custom_id.as_ptr(), custom_tsv.as_ptr())
                >= 0
        );

        let list_ptr = crate::ruhi_engine_list_gold_lms_json(eng);
        assert!(!list_ptr.is_null());
        let list_json = unsafe { CStr::from_ptr(list_ptr) }.to_str().unwrap().to_string();
        crate::ruhi_free_string(list_ptr);
        let summaries: Vec<GoldLmModelSummary> = serde_json::from_str(&list_json).unwrap();
        assert!(summaries.iter().any(|s| s.id == "rust_domain"));

        let prev2 = CString::new("<bos>").unwrap();
        let prev1 = CString::new("Rust").unwrap();
        let cands_json = CString::new(
            r#"[{"surface":"borrow_checker","lang_code":"en_US","lex_logp":-0.5},{"surface":"noise_word","lang_code":"en_US","lex_logp":-0.5}]"#,
        )
        .unwrap();
        let rerank_ptr = crate::ruhi_engine_gold_rerank_candidates_json(
            eng,
            prev2.as_ptr(),
            prev1.as_ptr(),
            cands_json.as_ptr(),
        );
        assert!(!rerank_ptr.is_null());
        let rerank_json = unsafe { CStr::from_ptr(rerank_ptr) }.to_str().unwrap().to_string();
        crate::ruhi_free_string(rerank_ptr);
        let decoded: Vec<GoldDecodeCandidate> = serde_json::from_str(&rerank_json).unwrap();
        assert_eq!(decoded[0].text, "borrow_checker");

        let slots_json = CString::new(
            r#"[{"cands":[{"surface":"用","lex_logp":-0.5}]},{"cands":[{"surface":"GOLD","lang_code":"en_US","lex_logp":-0.4},{"surface":"狗的","lex_logp":-0.4}]},{"cands":[{"surface":"寫","lex_logp":-0.3}]},{"cands":[{"surface":"程式","lex_logp":-0.5},{"surface":"城市","lex_logp":-0.5}]}]"#,
        )
        .unwrap();
        let lattice_ptr = crate::ruhi_engine_gold_decode_lattice_json(eng, slots_json.as_ptr(), 4);
        assert!(!lattice_ptr.is_null());
        let lattice_json = unsafe { CStr::from_ptr(lattice_ptr) }.to_str().unwrap().to_string();
        crate::ruhi_free_string(lattice_ptr);
        let l_hyps: Vec<GoldDecodeCandidate> = serde_json::from_str(&lattice_json).unwrap();
        assert_eq!(l_hyps[0].text, "用GOLD寫程式");

        assert_eq!(crate::ruhi_engine_set_gold_lm_weight(eng, custom_id.as_ptr(), 0.5), 0);
        assert_eq!(crate::ruhi_engine_unmount_gold_lm(eng, custom_id.as_ptr()), 1);

        crate::ruhi_engine_destroy(eng);
    }

    #[test]
    fn runtime_config_hot_toggling_and_mount_dir() {
        let mut dir = std::env::temp_dir();
        dir.push(format!("ruhi_gold_runtime_dir_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("test_lang.glm.tsv"),
            "# ID: test_lang\n# LANG: zh_TW\n# WEIGHT: 1.0\nU\t張量\t-1.2\n",
        )
        .unwrap();

        let prev_rt = get_runtime_config();
        set_runtime_config(false, true, 0.55);

        let trans = TransitionEngine::new();
        let key = trans.cache_lm_key();
        let mounted = mount_gold_lm_dir_for_key(key, &dir).unwrap();
        assert_eq!(mounted, 1);
        assert!(!is_active_for_key(key));

        set_runtime_config(true, true, 0.65);
        assert!(is_active_for_key(key));

        set_runtime_config(false, true, 0.55);
        assert!(!is_active_for_key(key));

        // 恢復全域設定並清理臨時目錄（直接以原始位址移除旁表，避免 drop(trans) 傳值搬移位址造成殘留）
        set_runtime_config(prev_rt.enabled, prev_rt.auto_route_domain, prev_rt.lambda_lm);
        remove_key(key);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn explicit_hit_gating_and_duoyu_tensor_phrase_decode() {
        let mut engine = crate::RuhiEngine::new();
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("ruhi_lexicon")
            .join("data")
            .join("gold_lm");
        if dir.is_dir() {
            let n = engine.mount_gold_lm_dir(&dir);
            assert!(n >= 1);
        } else {
            engine.enable_gold_lm_builtin();
        }
        engine.set_gold_lm_enabled(true);

        // 1. 驗證「多語張量語意分析師」詞網格必須選擇「多語」而非「多與」
        let trans_key = engine.transitions.cache_lm_key();
        let nbest_duoyu = vec![
            (
                vec![
                    LatticeNode::new(0, 2, "多與", 319, "ㄉㄨㄛ ㄩˇ"),
                    LatticeNode::new(2, 4, "張量", 560, "ㄓㄤ ㄌㄧㄤˋ"),
                    LatticeNode::new(4, 6, "語意", 465, "ㄩˇ ㄧˋ"),
                    LatticeNode::new(6, 9, "分析師", 385, "ㄈㄣ ㄒㄧ ㄕ"),
                ],
                12.0,
            ),
            (
                vec![
                    LatticeNode::new(0, 2, "多語", 460, "ㄉㄨㄛ ㄩˇ"),
                    LatticeNode::new(2, 4, "張量", 560, "ㄓㄤ ㄌㄧㄤˋ"),
                    LatticeNode::new(4, 6, "語意", 465, "ㄩˇ ㄧˋ"),
                    LatticeNode::new(6, 9, "分析師", 385, "ㄈㄣ ㄒㄧ ㄕ"),
                ],
                11.8,
            ),
        ];
        let deltas = score_nbest_deltas_for_key(trans_key, "", &nbest_duoyu, true, 0.50);
        assert!(
            deltas.is_some(),
            "tech domain tokens should pass explicit-hit gating"
        );
        let reranked = rerank_nbest_for_key(trans_key, "", &nbest_duoyu).unwrap();
        let joined: String = reranked.0.iter().map(|n| n.word.as_str()).collect();
        assert_eq!(joined, "多語張量語意分析師");

        // 2. 驗證純日常一般詞不含領域向量／拉丁詞／個人自適應詞時，require_explicit_hit 回傳 None
        let nbest_plain = vec![
            (vec![LatticeNode::new(0, 1, "我", 500, "ㄨㄛˇ")], 5.0),
            (vec![LatticeNode::new(0, 1, "喔", 200, "ㄛ")], 4.0),
        ];
        assert!(score_nbest_deltas_for_key(trans_key, "", &nbest_plain, true, 0.50).is_none());
    }

    #[test]
    fn glmp_binary_pack_roundtrip_and_tamper_rejection() {
        let mut orig = GoldSemanticAnalyst::new();
        orig.mount_tsv_str("zh_tw_core", BUILTIN_ZH_TW_TSV).unwrap();
        let bytes = orig.export_model_glmp_bytes("zh_tw_core").unwrap();
        assert!(bytes.starts_with(b"GLMP0001"));

        let mut loaded = GoldSemanticAnalyst::new();
        let sum = loaded.mount_glmp_bytes(&bytes).unwrap();
        assert_eq!(sum.id, "zh_tw_core");
        assert!(sum.unigrams > 0 && sum.bigrams > 0);

        let ranked_orig = orig.rerank_candidates(
            "<bos>",
            "這座",
            &[
                GoldCandInput {
                    surface: "程式".into(),
                    lang_code: Some("zh_TW".into()),
                    lex_logp: -0.5,
                    sem_vec: None,
                },
                GoldCandInput {
                    surface: "城市".into(),
                    lang_code: Some("zh_TW".into()),
                    lex_logp: -0.5,
                    sem_vec: None,
                },
            ],
        );
        let ranked_bin = loaded.rerank_candidates(
            "<bos>",
            "這座",
            &[
                GoldCandInput {
                    surface: "程式".into(),
                    lang_code: Some("zh_TW".into()),
                    lex_logp: -0.5,
                    sem_vec: None,
                },
                GoldCandInput {
                    surface: "城市".into(),
                    lang_code: Some("zh_TW".into()),
                    lex_logp: -0.5,
                    sem_vec: None,
                },
            ],
        );
        assert_eq!(ranked_bin[0].text, "城市");
        assert!((ranked_orig[0].lm_score - ranked_bin[0].lm_score).abs() < 1e-4);

        // 破壞魔術字元／截斷／竄改載荷必須遭到 FNV-1a 拒絕
        let mut bad_magic = bytes.clone();
        bad_magic[0] = b'X';
        assert!(loaded.mount_glmp_bytes(&bad_magic).is_err());

        let truncated = bytes[..16].to_vec();
        assert!(loaded.mount_glmp_bytes(&truncated).is_err());

        let mut tampered = bytes;
        let last = tampered.len() - 1;
        tampered[last] ^= 0x5A;
        assert!(loaded.mount_glmp_bytes(&tampered).is_err());
    }

    #[test]
    fn glmt_transformer_train_quantize_sha256_and_live_rerank() {
        let vocab: Vec<String> = vec!["寫", "這座", "程式", "城市", "GOLD", "用"]
            .into_iter()
            .map(String::from)
            .collect();
        let mut tlm = gt::tlm_init_ref(&vocab, 8, 2, 16, 8, 20261209);
        let seqs = vec![
            vec!["寫".into(), "程式".into()],
            vec!["用".into(), "GOLD".into(), "寫".into(), "程式".into()],
            vec!["這座".into(), "城市".into()],
        ];
        let loss0 = gt::tlm_train_corpus_ref(&mut tlm, &seqs, 1, 0.14);
        let loss1 = gt::tlm_train_corpus_ref(&mut tlm, &seqs, 35, 0.14);
        assert!(loss1 < loss0 * 0.40);

        let qm = gt::tlm_quantize_ref(&tlm);
        let packed = gt::qtlm_encode_pack_ref(&qm);
        assert!(packed.starts_with(b"GLMT0001"));

        let mut analyst = GoldSemanticAnalyst::new();
        let mut bad_magic = packed.clone();
        bad_magic[0] = b'Z';
        assert!(analyst.mount_glmt_bytes("t", "tech", 1.0, &bad_magic).is_err());

        let mut tampered = packed.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 0xFF;
        assert!(analyst.mount_glmt_bytes("t", "tech", 1.0, &tampered).is_err());

        let summary = analyst
            .mount_glmt_bytes("mini_tlm", "semantic_analyst", 1.0, &packed)
            .unwrap();
        assert_eq!(summary.sha256.len(), 64);
        assert!(analyst.is_active());

        let cands = vec![
            GoldCandInput {
                surface: "程式".into(),
                lang_code: Some("zh_TW".into()),
                lex_logp: -0.5,
                sem_vec: None,
            },
            GoldCandInput {
                surface: "城市".into(),
                lang_code: Some("zh_TW".into()),
                lex_logp: -0.5,
                sem_vec: None,
            },
        ];
        let t0 = std::time::Instant::now();
        let r_city = analyst.rerank_candidates("<bos>", "這座", &cands);
        let r_code = analyst.rerank_candidates("用", "GOLD 寫".split_whitespace().last().unwrap(), &cands);
        let elapsed_us = t0.elapsed().as_micros();
        assert_eq!(r_city[0].text, "城市");
        assert_eq!(r_code[0].text, "程式");
        assert!(elapsed_us < 10_000, "GLMT rerank took {} us", elapsed_us);

        // 驗證 Viterbi N-Best Delta 可在無 TSV n-gram 模型時獨立由純 GOLD Transformer 驅動
        let nbest = vec![
            (
                vec![
                    LatticeNode::new(0, 2, "這座", 500, "ㄓㄜˋ ㄗㄨㄛˋ"),
                    LatticeNode::new(2, 4, "程式", 400, "ㄔㄥˊ ㄕˋ"),
                ],
                10.0,
            ),
            (
                vec![
                    LatticeNode::new(0, 2, "這座", 500, "ㄓㄜˋ ㄗㄨㄛˋ"),
                    LatticeNode::new(2, 4, "城市", 390, "ㄔㄥˊ ㄕˋ"),
                ],
                9.8,
            ),
        ];
        let deltas = analyst
            .score_viterbi_nbest_deltas("", &nbest, true, 1.0)
            .expect("transformer explicit hit should produce deltas");
        assert!(deltas[1] > deltas[0]);
    }

    #[test]
    fn gold_v10_runtime_dir_mount_standard_and_hsu_keyboards() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let data_dir = root.join("ruhi_lexicon").join("data");
        let gold_dir = data_dir.join("gold_lm");
        if !data_dir.is_dir() || !gold_dir.is_dir() {
            return;
        }

        let mut engine = crate::RuhiEngine::new_with_data_dir(data_dir.to_str().unwrap());
        let mounted = engine.mount_gold_lm_dir(&gold_dir);
        assert!(mounted >= 5, "expected 4 .glmp + 1 .glmt mounted, got {}", mounted);
        engine.set_gold_lm_enabled(true);

        let models = engine.list_gold_lms();
        assert!(models.iter().any(|m| m.id == "zh_en_tech"));
        let transformers = engine.list_gold_transformers();
        let t_sum = transformers
            .iter()
            .find(|t| t.id == "zh_tw_semantic_analyst")
            .expect("expected zh_tw_semantic_analyst.glmt to be mounted");
        assert_eq!(t_sum.sha256.len(), 64);
        assert_eq!(t_sum.d_model, 16);

        // 標準大千與許氏雙鍵盤實測：皆可於啟用純 GOLD v1.0 語意分析師時正確拼打組詞「寫程式」
        // 「寫」(ㄒㄧㄝˇ) + 「程式」(ㄔㄥˊ ㄕˋ): 標準大千 `vu,3t/6g4`, 許氏 `ceefvldcj`
        for &(mode, seq) in &[("standard", "vu,3t/6g4"), ("hsu", "ceefvldcj")] {
            engine.set_keyboard_mode(mode);
            engine.reset_buffer();
            for ch in seq.chars() {
                engine.process_key(ch);
            }
            assert_eq!(
                engine.composed_sentence, "寫程式",
                "keyboard {} unexpected output '{}' for {}",
                mode,
                engine.composed_sentence,
                seq
            );
        }
    }

    #[test]
    fn cross_punctuation_clause_boundary_interjection_and_q_correction_memory() {
        // 1. 驗證含標點切詞保留 <punct> 與 <eos> 邊界詞元，且純語意 tokenize_mixed_text 不受影響
        let b_toks = tokenize_mixed_text_with_boundaries("先來測試，嗯，嗯？");
        assert!(b_toks.contains(&PUNCT_BOUNDARY_TOK.to_string()));
        assert!(b_toks.contains(&EOS_BOUNDARY_TOK.to_string()));
        let plain_toks = tokenize_mixed_text("先來測試，嗯，嗯？");
        assert!(!plain_toks.contains(&PUNCT_BOUNDARY_TOK.to_string()));

        let gold_dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("ruhi_lexicon")
            .join("data")
            .join("gold_lm");
        if !gold_dir.is_dir() {
            return;
        }

        // 2. 掛載實際 data/gold_lm/（含最新重訓之 zh_tw_semantic_analyst.glmt），驗證「，嗯，嗯，」不再振盪成「恩」
        let mut analyst = GoldSemanticAnalyst::new();
        let mounted = analyst.mount_dir(&gold_dir);
        assert!(mounted >= 5);
        analyst.config.enabled = true;

        let nbest_en = vec![
            (vec![LatticeNode::new(0, 1, "恩", 572, "ㄣ")], 10.0),
            (vec![LatticeNode::new(0, 1, "嗯", 515, "ㄣ")], 9.7),
        ];

        for ctx in [
            "先來測試一下新的如喜到底有多聰明，",
            "先來測試，嗯，",
            "請問這算不算跨標點語意分析？",
        ] {
            let deltas = analyst
                .score_viterbi_nbest_deltas(ctx, &nbest_en, true, 0.50)
                .expect("punct boundary interjection should pass explicit-hit gating");
            assert!(
                deltas[1] > deltas[0] + 0.5,
                "expected GOLD Transformer to prefer '嗯' over '恩' for ctx {:?}, got deltas={:?}",
                ctx,
                deltas
            );
        }

        // 3. 驗證 Q 鍵 / 候選修正呼叫 record_correction("，", "恩", "嗯", "") 後立即寫入跨邊界偏好記憶
        let mut pure_corr = GoldSemanticAnalyst::new();
        pure_corr.config.enabled = true;
        pure_corr.record_correction("先來測試，", "恩", "嗯", "");
        for ctx in ["測試，", "你好。", ""] {
            let deltas = pure_corr
                .score_viterbi_nbest_deltas(ctx, &nbest_en, true, 0.50)
                .expect("user Q-key correction memory should trigger across boundaries");
            assert!(
                deltas[1] > deltas[0] + 4.0,
                "expected strong correction preference for '嗯' at ctx {:?}, got {:?}",
                ctx,
                deltas
            );
        }
    }

    #[test]
    fn v11_subword_tokenizer_multilayer_transformer_and_on_device_lora_integration() {
        let corpus: Vec<String> = vec![
            "豔驚四座".to_string(),
            "豔驚四座".to_string(),
            "技驚四座".to_string(),
            "語驚四座".to_string(),
            "燕京古城".to_string(),
            "作品豔驚四座".to_string(),
            "作品豔驚四座".to_string(),
        ];
        let tok = gtk::bpe_train_ref(&corpus, 4, 2);
        let tok_pack = gtk::tok_encode_pack_ref(&tok);

        let mut model = gt2::tlm2_init_ref(&tok.vocab, 2, 16, 2, 32, 14, 20261209);
        let seqs: Vec<Vec<String>> = corpus
            .iter()
            .map(|s| {
                let mut v = vec!["<bos>".to_string()];
                v.extend(gtk::tok_encode_ref(&tok, s));
                v
            })
            .collect();
        let l0 = gt2::tlm2_train_corpus_ref(&mut model, &seqs, 8, 0.10);
        let l1 = gt2::tlm2_train_corpus_ref(&mut model, &seqs, 28, 0.10);
        assert!(l1 < l0 || l1 < 0.7);
        let qm = gt2::tlm2_quantize_ref(&model);
        let qm_pack = gt2::qtlm2_encode_pack_ref(&qm);

        let mut analyst = GoldSemanticAnalyst::new();
        let tok_sum = analyst
            .mount_gltk_bytes("zh_tw_subword", &tok_pack)
            .expect("mount GLTK0001");
        assert!(tok_sum.vocab_size >= 10);

        let t2_sum = analyst
            .mount_glmt2_bytes("zh_tw_v2", "idioms", 1.0, &qm_pack)
            .expect("mount GLMT0002");
        assert_eq!(t2_sum.n_layers, 2);
        assert_eq!(t2_sum.lora_rank, 4);
        assert_eq!(t2_sum.lora_steps, 0);

        // Compare two segmentations of homophone paths: ["燕京", "四", "座"] vs ["豔", "驚", "四", "座"]
        let nbest = vec![
            (
                vec![
                    LatticeNode::new(0, 2, "燕京", 282, "ㄧㄢˋ ㄐㄧㄥ"),
                    LatticeNode::new(2, 3, "四", 766, "ㄙˋ"),
                    LatticeNode::new(3, 4, "座", 660, "ㄗㄨㄛˋ"),
                ],
                12.0,
            ),
            (
                vec![
                    LatticeNode::new(0, 1, "豔", 467, "ㄧㄢˋ"),
                    LatticeNode::new(1, 2, "驚", 621, "ㄐㄧㄥ"),
                    LatticeNode::new(2, 3, "四", 766, "ㄙˋ"),
                    LatticeNode::new(3, 4, "座", 660, "ㄗㄨㄛˋ"),
                ],
                10.5,
            ),
        ];

        let deltas = analyst
            .score_viterbi_nbest_deltas("作品", &nbest, true, 0.50)
            .expect("GLMT0002 + GLTK0001 should score derivative idiom contrast");
        assert!(
            deltas[1] > deltas[0] + 1.0,
            "expected '豔驚四座' > '燕京四座', got deltas={:?}",
            deltas
        );

        // Verify On-Device LoRA updates when recording a correction
        let ctx_lora: Vec<String> = vec!["<bos>".into(), "技".into()];
        let before_sc = gt2::qtlm2_score_next_lora_ref(
            &analyst.transformer_v2_models[0].model,
            &analyst.transformer_v2_models[0].lora,
            &ctx_lora,
            &"座".to_string(),
        );
        analyst.record_correction("技", "敬", "座", "");
        assert!(analyst.transformer_v2_models[0].lora_steps > 0);
        let after_sc = gt2::qtlm2_score_next_lora_ref(
            &analyst.transformer_v2_models[0].model,
            &analyst.transformer_v2_models[0].lora,
            &ctx_lora,
            &"座".to_string(),
        );
        assert!(after_sc > before_sc);
    }

    #[test]
    fn episodic_memory_single_shot_flips_candidate_ranking() {
        let mut analyst = GoldSemanticAnalyst::with_builtin_multilang();
        let cands = vec![
            GoldCandInput {
                surface: "恩".to_string(),
                lang_code: Some("zh_TW".to_string()),
                lex_logp: -0.5,
                sem_vec: None,
            },
            GoldCandInput {
                surface: "嗯".to_string(),
                lang_code: Some("zh_TW".to_string()),
                lex_logp: -0.6,
                sem_vec: None,
            },
        ];
        let before = analyst.rerank_candidates("", "請問", &cands);
        assert_eq!(before[0].text, "恩");

        // L1 single-shot episodic correction immediately flips preference
        analyst.record_episodic_correction("請問", "恩", "嗯");
        assert_eq!(analyst.episodic_correction_count, 1);
        assert!(analyst.episodic_delta_for("請問", "嗯") > 0.0);
        assert!(analyst.episodic_delta_for("請問", "恩") < 0.0);

        let after = analyst.rerank_candidates("", "請問", &cands);
        assert_eq!(after[0].text, "嗯");
    }

    #[test]
    fn gllr_persistent_lora_roundtrip_and_tamper_guard() {
        let corpus = vec![
            "如喜通用智慧輸入".to_string(),
            "作品豔驚四座".to_string(),
        ];
        let tok = gtk::bpe_train_ref(&corpus, 4, 2);
        let model = gt2::tlm2_init_ref(&tok.vocab, 2, 16, 2, 32, 14, 20261209);
        let qm = gt2::tlm2_quantize_ref(&model);
        let qm_pack = gt2::qtlm2_encode_pack_ref(&qm);

        let mut analyst = GoldSemanticAnalyst::new();
        analyst
            .mount_glmt2_bytes("zh_tw_v2", "idioms", 1.0, &qm_pack)
            .expect("mount GLMT2");
        analyst.record_correction("技", "敬", "座", "");
        let expected_a = analyst.transformer_v2_models[0].lora.a_mat.clone();
        let expected_b = analyst.transformer_v2_models[0].lora.b_mat.clone();

        let mut bytes = analyst.save_gllr_bytes().expect("save GLLR0001 bytes");
        assert!(bytes.starts_with(gcl::GLLR_MAGIC.as_bytes()));

        // Mount fresh instance and restore persistent LoRA weights
        let mut restored = GoldSemanticAnalyst::new();
        restored
            .mount_glmt2_bytes("zh_tw_v2", "idioms", 1.0, &qm_pack)
            .expect("mount GLMT2 fresh");
        restored.load_gllr_bytes(&bytes).expect("load GLLR0001 bytes");
        assert_eq!(restored.transformer_v2_models[0].lora.a_mat.len(), expected_a.len());
        assert_eq!(restored.transformer_v2_models[0].lora.b_mat.len(), expected_b.len());
        for (a, b) in restored.transformer_v2_models[0].lora.a_mat.iter().zip(expected_a.iter()) {
            assert!((a - b).abs() < 1e-6, "a_mat mismatch {} vs {}", a, b);
        }
        for (a, b) in restored.transformer_v2_models[0].lora.b_mat.iter().zip(expected_b.iter()) {
            assert!((a - b).abs() < 1e-6, "b_mat mismatch {} vs {}", a, b);
        }
        assert!(restored.transformer_v2_models[0].lora_steps >= 1);

        // Tamper payload -> SHA-256 verification must reject
        let idx = bytes.len() - 4;
        bytes[idx] ^= 0x5A;
        assert!(restored.load_gllr_bytes(&bytes).is_err());
    }

    #[test]
    fn record_correction_wires_episodic_memory_and_persists_user_lora_gllr() {
        let corpus = vec![
            "請問，嗯，沒問題。".to_string(),
            "恩，謝謝交流。".to_string(),
        ];
        let tok = gtk::bpe_train_ref(&corpus, 8, 1);
        let tok_pack = gtk::tok_encode_pack_ref(&tok);
        let model = gt2::tlm2_init_ref(&tok.vocab, 2, 16, 2, 32, 14, 20261210);
        let qm = gt2::tlm2_quantize_ref(&model);
        let qm_pack = gt2::qtlm2_encode_pack_ref(&qm);

        let tmp_dir = std::env::temp_dir().join(format!(
            "ruhi_gllr_persist_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).expect("create temp dir");
        fs::write(tmp_dir.join("test.gltk"), &tok_pack).expect("write test.gltk");
        fs::write(tmp_dir.join("test.glmt2"), &qm_pack).expect("write test.glmt2");

        let user_lora_path = tmp_dir.join("user_lora.gllr");
        let mut analyst = GoldSemanticAnalyst::new();
        let mounted = analyst.mount_dir(&tmp_dir);
        assert!(mounted >= 2, "expected gltk+glmt2 mounted, got {}", mounted);
        analyst.set_user_lora_path(Some(user_lora_path.clone()));

        analyst.record_correction("請問，", "恩", "嗯", "");
        assert!(analyst.episodic_correction_count >= 1);
        assert!(analyst.episodic_delta_for("<punct>", "嗯") > 0.0);
        assert!(analyst.episodic_delta_for("<punct>", "恩") < 0.0);
        assert!(user_lora_path.is_file(), "user_lora.gllr should be persisted automatically");
        let persisted = fs::read(&user_lora_path).expect("read persisted user_lora.gllr");
        assert!(persisted.starts_with(gcl::GLLR_MAGIC.as_bytes()));

        let expected_a = analyst.transformer_v2_models[0].lora.a_mat.clone();
        let mut fresh = GoldSemanticAnalyst::new();
        fresh.mount_dir(&tmp_dir);
        assert!(fresh.transformer_v2_models[0].lora_steps >= 1);
        for (a, b) in fresh.transformer_v2_models[0].lora.a_mat.iter().zip(expected_a.iter()) {
            assert!((a - b).abs() < 1e-6);
        }

        let _ = fs::remove_dir_all(&tmp_dir);
    }
}
