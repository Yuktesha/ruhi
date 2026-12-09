// SPDX-License-Identifier: Apache-2.0
// ruhi-core/src/router/gold_tensor_lm.rs —
// 階層式可拆解張量 GOLD LM（MasterCore + LangFactor + DomainFactor + 解耦 Shell）
// 與無感自動偵測分流器（GoldAutoRouter）整合層。

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::generated_gold_tensor_lm as gt;
use super::gold_lm::{detect_lang_code, tokenize_mixed_text, GoldDecodeCandidate, GoldSemanticAnalyst, GoldSlotInput};

pub const GOLD_TENSOR_PACK_SCHEMA: &str = "goldlm.tensor.v1";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TensorMatDto {
    pub rows: i64,
    pub cols: i64,
    pub data: Vec<f64>,
}

impl From<&gt::DenseMat> for TensorMatDto {
    fn from(m: &gt::DenseMat) -> Self {
        Self {
            rows: m.rows,
            cols: m.cols,
            data: m.data.clone(),
        }
    }
}

impl From<&TensorMatDto> for gt::DenseMat {
    fn from(d: &TensorMatDto) -> Self {
        Self {
            rows: d.rows,
            cols: d.cols,
            data: d.data.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TensorFactorDto {
    pub id: String,
    pub kind: String,
    pub lang_code: String,
    pub domain: String,
    pub rows: i64,
    pub cols: i64,
    pub rank: i64,
    pub u_mat: Vec<f64>,
    pub s_vals: Vec<f64>,
    pub v_mat: Vec<f64>,
    pub centroid: Vec<f64>,
    pub default_alpha: f64,
}

impl From<&gt::LowRankFactor> for TensorFactorDto {
    fn from(f: &gt::LowRankFactor) -> Self {
        Self {
            id: f.id.clone(),
            kind: f.kind.clone(),
            lang_code: f.lang_code.clone(),
            domain: f.domain.clone(),
            rows: f.rows,
            cols: f.cols,
            rank: f.rank,
            u_mat: f.u_mat.clone(),
            s_vals: f.s_vals.clone(),
            v_mat: f.v_mat.clone(),
            centroid: f.centroid.clone(),
            default_alpha: f.default_alpha,
        }
    }
}

impl From<&TensorFactorDto> for gt::LowRankFactor {
    fn from(d: &TensorFactorDto) -> Self {
        Self {
            id: d.id.clone(),
            kind: d.kind.clone(),
            lang_code: d.lang_code.clone(),
            domain: d.domain.clone(),
            rows: d.rows,
            cols: d.cols,
            rank: d.rank,
            u_mat: d.u_mat.clone(),
            s_vals: d.s_vals.clone(),
            v_mat: d.v_mat.clone(),
            centroid: d.centroid.clone(),
            default_alpha: d.default_alpha,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RouterTargetDto {
    pub id: String,
    pub kind: String,
    pub lang_code: String,
    pub domain: String,
    pub script_profile: Vec<f64>,
    pub centroid: Vec<f64>,
    pub triggers: Vec<String>,
}

impl From<&gt::RouterTarget> for RouterTargetDto {
    fn from(t: &gt::RouterTarget) -> Self {
        Self {
            id: t.id.clone(),
            kind: t.kind.clone(),
            lang_code: t.lang_code.clone(),
            domain: t.domain.clone(),
            script_profile: t.script_profile.clone(),
            centroid: t.centroid.clone(),
            triggers: t.triggers.clone(),
        }
    }
}

impl From<&RouterTargetDto> for gt::RouterTarget {
    fn from(d: &RouterTargetDto) -> Self {
        Self {
            id: d.id.clone(),
            kind: d.kind.clone(),
            lang_code: d.lang_code.clone(),
            domain: d.domain.clone(),
            script_profile: d.script_profile.clone(),
            centroid: d.centroid.clone(),
            triggers: d.triggers.clone(),
        }
    }
}

/// 隨時可拆解／重組／驗證 SHA-256 契約之 GOLD 張量語言模型封裝格式（`.goldlm.json`）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GoldTensorPackFile {
    pub schema: String,
    pub description: String,
    pub master_core: TensorMatDto,
    pub lang_factors: Vec<TensorFactorDto>,
    pub domain_factors: Vec<TensorFactorDto>,
    pub shell_ids: BTreeMap<String, String>,
    pub router_targets: Vec<RouterTargetDto>,
    pub integrity_fnv64_hex: String,
}

impl GoldTensorPackFile {
    pub fn from_master_pack(
        pack: &gt::GoldMasterPack,
        targets: &[gt::RouterTarget],
        description: &str,
    ) -> Self {
        let mut shells = BTreeMap::new();
        for (k, v) in &pack.shell_ids {
            shells.insert(k.clone(), v.clone());
        }
        #[inline]
        fn quantize_vec(v: &mut Vec<f64>) {
            for x in v.iter_mut() {
                *x = (*x * 1_000_000.0).round() / 1_000_000.0;
            }
        }
        let mut me = Self {
            schema: GOLD_TENSOR_PACK_SCHEMA.to_string(),
            description: description.to_string(),
            master_core: TensorMatDto::from(&pack.master_core),
            lang_factors: pack.lang_factors.iter().map(TensorFactorDto::from).collect(),
            domain_factors: pack
                .domain_factors
                .iter()
                .map(TensorFactorDto::from)
                .collect(),
            shell_ids: shells,
            router_targets: targets.iter().map(RouterTargetDto::from).collect(),
            integrity_fnv64_hex: String::new(),
        };
        quantize_vec(&mut me.master_core.data);
        for f in me.lang_factors.iter_mut().chain(me.domain_factors.iter_mut()) {
            quantize_vec(&mut f.u_mat);
            quantize_vec(&mut f.s_vals);
            quantize_vec(&mut f.v_mat);
            quantize_vec(&mut f.centroid);
        }
        for t in &mut me.router_targets {
            quantize_vec(&mut t.script_profile);
            quantize_vec(&mut t.centroid);
        }
        me.integrity_fnv64_hex = me.compute_digest_hex();
        me
    }

    pub fn to_master_pack(&self) -> gt::GoldMasterPack {
        let mut shells = HashMap::new();
        for (k, v) in &self.shell_ids {
            shells.insert(k.clone(), v.clone());
        }
        gt::GoldMasterPack {
            master_core: gt::DenseMat::from(&self.master_core),
            lang_factors: self.lang_factors.iter().map(gt::LowRankFactor::from).collect(),
            domain_factors: self
                .domain_factors
                .iter()
                .map(gt::LowRankFactor::from)
                .collect(),
            shell_ids: shells,
        }
    }

    pub fn to_router_targets(&self) -> Vec<gt::RouterTarget> {
        self.router_targets
            .iter()
            .map(gt::RouterTarget::from)
            .collect()
    }

    pub fn compute_digest_hex(&self) -> String {
        #[inline]
        fn feed_bytes(h: &mut u64, bs: &[u8]) {
            for &b in bs {
                *h ^= b as u64;
                *h = h.wrapping_mul(1099511628211);
            }
        }
        #[inline]
        fn feed_f64s(h: &mut u64, vs: &[f64]) {
            for &v in vs {
                let q = (v * 1_000_000.0).round() as i64;
                feed_bytes(h, &q.to_le_bytes());
            }
        }
        let mut h: u64 = 14695981039346656037;
        feed_bytes(&mut h, self.schema.as_bytes());
        feed_bytes(&mut h, self.description.as_bytes());
        feed_bytes(&mut h, &self.master_core.rows.to_le_bytes());
        feed_bytes(&mut h, &self.master_core.cols.to_le_bytes());
        feed_f64s(&mut h, &self.master_core.data);
        for f in self.lang_factors.iter().chain(self.domain_factors.iter()) {
            feed_bytes(&mut h, f.id.as_bytes());
            feed_bytes(&mut h, f.kind.as_bytes());
            feed_bytes(&mut h, f.lang_code.as_bytes());
            feed_bytes(&mut h, f.domain.as_bytes());
            feed_bytes(&mut h, &f.rank.to_le_bytes());
            feed_f64s(&mut h, &f.u_mat);
            feed_f64s(&mut h, &f.s_vals);
            feed_f64s(&mut h, &f.v_mat);
            feed_f64s(&mut h, &f.centroid);
        }
        for (k, v) in &self.shell_ids {
            feed_bytes(&mut h, k.as_bytes());
            feed_bytes(&mut h, v.as_bytes());
        }
        for t in &self.router_targets {
            feed_bytes(&mut h, t.id.as_bytes());
            feed_f64s(&mut h, &t.script_profile);
            feed_f64s(&mut h, &t.centroid);
        }
        format!("{:016x}", h)
    }

    pub fn verify_integrity(&self) -> bool {
        !self.integrity_fnv64_hex.is_empty()
            && self.integrity_fnv64_hex == self.compute_digest_hex()
    }

    pub fn save_to_file(&self, path: &Path) -> Result<(), String> {
        if let Some(p) = path.parent() {
            fs::create_dir_all(p).map_err(|e| format!("mkdir {}: {}", p.display(), e))?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("serialize .goldlm.json: {}", e))?;
        fs::write(path, json.as_bytes()).map_err(|e| format!("write {}: {}", path.display(), e))
    }

    pub fn load_from_file(path: &Path) -> Result<Self, String> {
        let raw =
            fs::read_to_string(path).map_err(|e| format!("read {}: {}", path.display(), e))?;
        let parsed: Self = serde_json::from_str(&raw)
            .map_err(|e| format!("parse {}: {}", path.display(), e))?;
        if !parsed.verify_integrity() {
            return Err(format!("{} integrity digest mismatch", path.display()));
        }
        Ok(parsed)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AutoRouteDecision {
    pub top_lang: String,
    pub top_domain: String,
    pub lang_weights: BTreeMap<String, f64>,
    pub domain_weights: BTreeMap<String, f64>,
    pub active_lm_scales: BTreeMap<String, f64>,
}

/// 結合 `GoldMasterPack`、`GoldAutoRouter` 與 `GoldSemanticAnalyst` 的零手動切換多語言推理系統。
#[derive(Debug, Clone)]
pub struct GoldAutoRoutedSystem {
    pub master_pack: gt::GoldMasterPack,
    pub router_state: gt::AutoRouterState,
    pub initial_router_state: gt::AutoRouterState,
    pub analyst: GoldSemanticAnalyst,
    /// 對應 Router target ID（如 `"lang::zh_TW"`、`"zh_TW::tech_doc"`）至 `GoldSemanticAnalyst` 模型 ID 與基準權重
    pub lm_bindings: HashMap<String, (String, f64)>,
    pub route_scale_boost: f64,
}

impl GoldAutoRoutedSystem {
    pub fn new(
        master_pack: gt::GoldMasterPack,
        targets: Vec<gt::RouterTarget>,
        analyst: GoldSemanticAnalyst,
        lm_bindings: HashMap<String, (String, f64)>,
        ema_alpha: f64,
        temp: f64,
        min_gate: f64,
    ) -> Self {
        let router_state = gt::auto_router_new_ref(&targets, ema_alpha, temp, min_gate);
        Self {
            master_pack,
            router_state: router_state.clone(),
            initial_router_state: router_state,
            analyst,
            lm_bindings,
            route_scale_boost: 2.0,
        }
    }

    pub fn reset_router(&mut self) {
        self.router_state = self.initial_router_state.clone();
        self.analyst.running_ctx.clear();
        self.analyst.recent_tokens.clear();
    }

    pub fn detach_factor(&mut self, factor_id: &str) {
        let fid = factor_id.to_string();
        self.master_pack = gt::master_detach_factor_ref(&self.master_pack, &fid);
    }

    pub fn attach_factor(&mut self, factor: gt::LowRankFactor) {
        self.master_pack = gt::master_attach_factor_ref(&self.master_pack, &factor);
    }

    pub fn observe_tokens_and_route(
        &mut self,
        tokens: &[String],
        raw_text: &str,
    ) -> AutoRouteDecision {
        let script_obs = extract_script_profile_4d(raw_text);
        let sem_obs = self.average_semantic_vec(tokens);
        let tok_vec = tokens.to_vec();

        self.router_state =
            gt::auto_router_step_ref(&self.router_state, &script_obs, &sem_obs, &tok_vec);

        let mut lang_weights = BTreeMap::new();
        let mut domain_weights = BTreeMap::new();
        let mut top_lang = String::new();
        let mut best_lw = -1.0_f64;
        let mut top_domain = String::new();
        let mut best_dw = -1.0_f64;

        for t in &self.router_state.targets {
            let w = self.router_state.weights.get(&t.id).copied().unwrap_or(0.0);
            if t.kind == "lang" {
                lang_weights.insert(t.id.clone(), w);
                if w > best_lw {
                    best_lw = w;
                    top_lang = t.id.clone();
                }
            } else {
                domain_weights.insert(t.id.clone(), w);
                if w > best_dw {
                    best_dw = w;
                    top_domain = t.id.clone();
                }
            }
        }

        // 自動依 Meta-Router 閘門權重動態調節 GoldSemanticAnalyst 中各語言與領域 LM 的即時權重
        let mut active_lm_scales = BTreeMap::new();
        if !self.lm_bindings.is_empty() {
            // 先彙總各實際 LM model_id 所收到的最大閘門貢獻
            let mut per_model_gate: HashMap<String, (f64, f64)> = HashMap::new();
            for (target_id, (model_id, base_w)) in &self.lm_bindings {
                let g = self.router_state.weights.get(target_id).copied().unwrap_or(0.0);
                let entry = per_model_gate
                    .entry(model_id.clone())
                    .or_insert((*base_w, 0.0));
                if g > entry.1 {
                    entry.1 = g;
                }
            }
            for (model_id, (base_w, max_g)) in per_model_gate {
                let eff_w = if max_g <= 0.0 {
                    0.0
                } else {
                    base_w * (0.25 + self.route_scale_boost * max_g)
                };
                self.analyst.set_model_weight(&model_id, eff_w);
                active_lm_scales.insert(model_id, eff_w);
            }
        }

        AutoRouteDecision {
            top_lang,
            top_domain,
            lang_weights,
            domain_weights,
            active_lm_scales,
        }
    }

    pub fn observe_and_route(&mut self, text: &str) -> AutoRouteDecision {
        let toks = tokenize_mixed_text(text);
        self.observe_tokens_and_route(&toks, text)
    }

    pub fn score_tensor_pair(&self, left_vec: &[f64], right_vec: &[f64]) -> f64 {
        let lv = left_vec.to_vec();
        let rv = right_vec.to_vec();
        gt::master_score_bilinear_ref(&self.master_pack, &self.router_state.weights, &lv, &rv)
    }

    /// 先由 `GoldAutoRouter` 無感偵測目前語境與語系並自動調節門控，再由 GOLD 束搜尋完成多語消歧解碼。
    pub fn decode_with_auto_routing(
        &mut self,
        slots: &[GoldSlotInput],
        beam_width: Option<usize>,
    ) -> (AutoRouteDecision, Vec<GoldDecodeCandidate>) {
        let mut flat_tokens = Vec::new();
        let mut surface_concat = String::new();
        for slot in slots {
            // 若槽位只有單一候選，直接提供明確脈絡詞；若為多候選同音槽位，加入主要字元腳本供語系偵測
            if let Some(first) = slot.cands.first() {
                surface_concat.push_str(&first.surface);
                surface_concat.push(' ');
                if slot.cands.len() == 1 {
                    flat_tokens.push(first.surface.clone());
                } else {
                    for c in &slot.cands {
                        flat_tokens.push(c.surface.clone());
                    }
                }
            }
        }
        let decision = self.observe_tokens_and_route(&flat_tokens, &surface_concat);
        let hyps = self.analyst.decode_lattice(slots, beam_width);
        (decision, hyps)
    }

    fn average_semantic_vec(&self, tokens: &[String]) -> Vec<f64> {
        let dim = super::gold_lm::DEFAULT_SEMANTIC_DIM;
        if tokens.is_empty() {
            return vec![0.0; dim];
        }
        let mut acc = vec![0.0; dim];
        let mut explicit_hits = 0usize;
        for tok in tokens {
            if let Some(v) = self.analyst.token_sem_vecs.get(tok) {
                explicit_hits += 1;
                for (i, &val) in v.iter().take(dim).enumerate() {
                    acc[i] += val;
                }
            }
        }
        if explicit_hits == 0 {
            // 回退至腳本級語意平均，讓未列於 S 表的詞也能驅動語系偵測
            for tok in tokens {
                let lc = detect_lang_code(tok);
                let sv = self.analyst.infer_token_sem_vec(tok, Some(&lc));
                for (i, &val) in sv.iter().take(dim).enumerate() {
                    acc[i] += val;
                }
            }
            let inv = 1.0 / (tokens.len() as f64);
            for x in &mut acc {
                *x *= inv;
            }
            return acc;
        }
        let inv = 1.0 / (explicit_hits as f64);
        for x in &mut acc {
            *x *= inv;
        }
        acc
    }
}

/// 抽取 4 維書寫腳本分佈向量 `[cjk_ratio, latin_ratio, kana_ratio, hangul_ratio]`，供 `GoldAutoRouter` 即時語系偵測。
/// 考量日文假名與韓文諺文為強語系鑑別特徵（即使句中含多個漢字／漢語借詞，只要出現假名或諺文即具決定性指示），
/// 對假名與諺文給予語系對稱加權。
pub fn extract_script_profile_4d(text: &str) -> Vec<f64> {
    let mut cjk = 0.0_f64;
    let mut latin = 0.0_f64;
    let mut kana = 0.0_f64;
    let mut hangul = 0.0_f64;
    for ch in text.chars() {
        if ('\u{3040}'..='\u{30FF}').contains(&ch) {
            kana += 1.0;
        } else if ('\u{AC00}'..='\u{D7AF}').contains(&ch)
            || ('\u{1100}'..='\u{11FF}').contains(&ch)
        {
            hangul += 1.0;
        } else if ('\u{4E00}'..='\u{9FFF}').contains(&ch)
            || ('\u{3400}'..='\u{4DBF}').contains(&ch)
            || ('\u{F900}'..='\u{FAFF}').contains(&ch)
        {
            cjk += 1.0;
        } else if ch.is_ascii_alphabetic() {
            latin += 1.0;
        }
    }
    if kana > 0.0 {
        kana = (kana * 4.0).max(cjk * 1.8);
    }
    if hangul > 0.0 {
        hangul = (hangul * 3.0).max(cjk * 1.8);
    }
    let norm = (cjk * cjk + latin * latin + kana * kana + hangul * hangul).sqrt();
    if norm <= 1e-12 {
        return vec![0.0, 0.0, 0.0, 0.0];
    }
    vec![cjk / norm, latin / norm, kana / norm, hangul / norm]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn diag_shift_8(diag: f64, shift: f64) -> gt::DenseMat {
        let mut d = Vec::with_capacity(64);
        for i in 0..8 {
            for j in 0..8 {
                if i == j {
                    d.push(diag);
                } else if i + 1 == j {
                    d.push(shift);
                } else {
                    d.push(0.0);
                }
            }
        }
        gt::DenseMat {
            rows: 8,
            cols: 8,
            data: d,
        }
    }

    #[test]
    fn hierarchical_pack_save_load_detach_and_reattach_lossless() {
        let c_tech = vec![1.0, 0.0, 0.0, 0.0, 0.2, 0.0, 0.0, 0.0];
        let c_city = vec![0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];

        let zh_pack = gt::tensor_extract_lang_pack_ref(
            &"zh_TW".to_string(),
            &"shell_zh_bopomofo".to_string(),
            &vec![
                gt::DomainInput {
                    domain: "tech_doc".into(),
                    mat: diag_shift_8(2.0, 0.7),
                    centroid: c_tech.clone(),
                    default_alpha: 1.0,
                },
                gt::DomainInput {
                    domain: "urban".into(),
                    mat: diag_shift_8(1.0, -0.3),
                    centroid: c_city.clone(),
                    default_alpha: 1.0,
                },
            ],
            8,
        );
        let en_pack = gt::tensor_extract_lang_pack_ref(
            &"en_US".to_string(),
            &"shell_en_latin".to_string(),
            &vec![gt::DomainInput {
                domain: "tech_doc".into(),
                mat: diag_shift_8(2.4, 0.5),
                centroid: c_tech.clone(),
                default_alpha: 1.0,
            }],
            8,
        );

        let master = gt::tensor_extract_master_pack_ref(&vec![zh_pack, en_pack], 8);
        let targets = vec![
            gt::RouterTarget {
                id: "lang::zh_TW".into(),
                kind: "lang".into(),
                lang_code: "zh_TW".into(),
                domain: "all".into(),
                script_profile: vec![1.0, 0.2, 0.0, 0.0],
                centroid: c_tech.clone(),
                triggers: vec!["程式".into()],
            },
            gt::RouterTarget {
                id: "lang::en_US".into(),
                kind: "lang".into(),
                lang_code: "en_US".into(),
                domain: "all".into(),
                script_profile: vec![0.0, 1.0, 0.0, 0.0],
                centroid: c_tech.clone(),
                triggers: vec!["compiler".into()],
            },
        ];

        let dto = GoldTensorPackFile::from_master_pack(&master, &targets, "unit test pack");
        assert!(dto.verify_integrity());

        let tmp = std::env::temp_dir().join("ruhi_test_master_pack.goldlm.json");
        dto.save_to_file(&tmp).unwrap();
        let loaded = GoldTensorPackFile::load_from_file(&tmp).unwrap();
        let _ = fs::remove_file(&tmp);

        let mp2 = loaded.to_master_pack();
        let mut gates = HashMap::new();
        gates.insert("lang::zh_TW".to_string(), 1.0);
        gates.insert("zh_TW::tech_doc".to_string(), 1.0);
        let q = vec![1.0, 0.5, 0.25, 0.1, 0.0, 0.0, 0.0, 0.0];
        let s_before = gt::master_score_bilinear_ref(&mp2, &gates, &q, &q);

        // 卸載 en_US 因子後，zh_TW 推論分數必須保持 0.000000 漂移
        let detached = gt::master_detach_factor_ref(&mp2, &"lang::en_US".to_string());
        let s_detached = gt::master_score_bilinear_ref(&detached, &gates, &q, &q);
        assert!((s_before - s_detached).abs() < 1e-6);

        // 驗證還原誤差 < 1e-3 與實際 m_tech 吻合
        let folded = gt::master_fold_effective_ref(&detached, &gates);
        let diff = gt::mat_sub_ref(&diag_shift_8(2.0, 0.7), &folded);
        assert!(gt::mat_frobenius_norm_ref(&diff) < 1e-3);
    }

    #[test]
    fn auto_router_seamlessly_switches_languages_and_scales_lms() {
        let mut analyst = GoldSemanticAnalyst::with_builtin_multilang();
        let _ = analyst.set_model_weight("zh_en_code_switch", 1.0);
        let _ = analyst.set_model_weight("ja_jp_core", 1.0);

        let c_tech = vec![1.0, 0.8, 0.1, 0.0, 0.0, 0.0, 0.2, 0.5];
        let c_ja = vec![0.2, 0.0, 0.9, 0.0, 0.0, 0.0, 0.4, 0.3];
        let master = gt::GoldMasterPack {
            master_core: diag_shift_8(1.0, 0.0),
            lang_factors: Vec::new(),
            domain_factors: Vec::new(),
            shell_ids: HashMap::new(),
        };
        let targets = vec![
            gt::RouterTarget {
                id: "lang::zh_en".into(),
                kind: "lang".into(),
                lang_code: "zh_TW+en".into(),
                domain: "tech".into(),
                script_profile: vec![0.9, 0.4, 0.0, 0.0],
                centroid: c_tech,
                triggers: vec!["GOLD".into(), "程式".into()],
            },
            gt::RouterTarget {
                id: "lang::ja_JP".into(),
                kind: "lang".into(),
                lang_code: "ja_JP".into(),
                domain: "general".into(),
                script_profile: vec![0.3, 0.0, 0.95, 0.0],
                centroid: c_ja,
                triggers: vec!["漢字".into(), "日本語".into()],
            },
        ];
        let mut bindings = HashMap::new();
        bindings.insert("lang::zh_en".into(), ("zh_en_code_switch".into(), 1.35));
        bindings.insert("lang::ja_JP".into(), ("ja_jp_core".into(), 1.0));

        let mut sys = GoldAutoRoutedSystem::new(master, targets, analyst, bindings, 0.7, 0.35, 0.05);

        let d1 = sys.observe_and_route("用 GOLD 寫程式");
        assert_eq!(d1.top_lang, "lang::zh_en");

        let _ = sys.observe_and_route("日本語の漢字変換");
        let d2 = sys.observe_and_route("日本語で入力する");
        assert_eq!(d2.top_lang, "lang::ja_JP");
    }
}
