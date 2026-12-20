// SPDX-License-Identifier: Apache-2.0
// ruhi-core/src/bin/ruhi_reranker.rs — 如喜 (RuhI) v1.0 輕量神經重排序單例本機 IPC 守護服務
//
// 支援模式：
// - 預設：以單例 Mutex 與 Named Pipe `\\.\pipe\RuhI_NeuralReranker_v1` 常駐提供前綴樹共用 KV-Cache 批次重排；
// - `--bench`：於本機執行 10 組實境 Top-16 候選前綴樹重排並輸出延遲統計（p50 / p95 / max ms）；
// - `--once`：僅服務 1 筆請求後安全退出（供自動化 Named Pipe 端到端測試驗證）。

use ruhi::router::glmb::{GlmbModel, ProbeSlotPosResult};
#[cfg(feature = "gpu-wgpu")]
use ruhi::router::glmb_gpu::GlmbGpuModel;
use ruhi::router::neural_reranker::{
    decode_bisem_critic_request, decode_probe_request, decode_request,
    encode_bisem_critic_response, encode_probe_response, encode_response,
    resolve_sibling_bisem_model_path, resolve_sibling_r2l_factors_path,
    resolve_sibling_r2l_model_path, route_factor_weights, score_candidates_bidirectional_fast,
    score_candidates_bidirectional_with_fn, select_candidates_with_trie_budget,
    NeuralRerankerConfig, DEFAULT_PIPE_NAME, MAX_IPC_FRAME_BYTES, MAX_R2L_CANDS, REQ_MAGIC,
    REQ_MAGIC_BISEM_CRITIC, REQ_MAGIC_PROBE,
};
use ruhi::router::rlnm::{
    RlnmKvCache, RlnmLowRankAdapter, RlnmModel, RlnmNeuralFactorPack, RlnmThreadPool,
};
#[cfg(feature = "gpu-wgpu")]
use ruhi::router::rlnm_gpu::{GpuAdapterPack, GpuContext, GpuLowRankAdapter, RlnmGpuModel};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BackendPref {
    Auto,
    Cpu,
    Gpu,
}

impl BackendPref {
    fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "cpu" => Self::Cpu,
            "gpu" | "wgpu" | "vulkan" => Self::Gpu,
            _ => Self::Auto,
        }
    }
}

struct ActiveBackend {
    cpu_l2r: Arc<RlnmModel>,
    cpu_r2l: Option<Arc<RlnmModel>>,
    cpu_bisem: Option<Arc<GlmbModel>>,
    bisem_weight: f32,
    cpu_pool: RlnmThreadPool,
    cpu_l2r_cache: RlnmKvCache,
    cpu_r2l_cache: Option<RlnmKvCache>,
    cpu_l2r_factors: Option<Arc<RlnmNeuralFactorPack>>,
    cpu_r2l_factors: Option<Arc<RlnmNeuralFactorPack>>,
    #[cfg(feature = "gpu-wgpu")]
    gpu_l2r: Option<RlnmGpuModel>,
    #[cfg(feature = "gpu-wgpu")]
    gpu_r2l: Option<RlnmGpuModel>,
    #[cfg(feature = "gpu-wgpu")]
    gpu_bisem: Option<GlmbGpuModel>,
    #[cfg(feature = "gpu-wgpu")]
    gpu_l2r_factors: Option<GpuAdapterPack>,
    #[cfg(feature = "gpu-wgpu")]
    gpu_r2l_factors: Option<GpuAdapterPack>,
    #[cfg(feature = "gpu-wgpu")]
    gpu_label: Option<String>,
}

impl ActiveBackend {
    #[allow(clippy::too_many_arguments)]
    fn new(
        cpu_l2r: Arc<RlnmModel>,
        cpu_r2l: Option<Arc<RlnmModel>>,
        cpu_bisem: Option<Arc<GlmbModel>>,
        bisem_weight: f32,
        cpu_pool: RlnmThreadPool,
        cpu_l2r_factors: Option<Arc<RlnmNeuralFactorPack>>,
        cpu_r2l_factors: Option<Arc<RlnmNeuralFactorPack>>,
        pref: BackendPref,
    ) -> Self {
        let cpu_l2r_cache = cpu_l2r.alloc_kv_cache();
        let cpu_r2l_cache = cpu_r2l.as_ref().map(|m| m.alloc_kv_cache());

        #[cfg(feature = "gpu-wgpu")]
        let gpu_ctx_opt = if pref != BackendPref::Cpu {
            match GpuContext::try_init() {
                Ok(ctx) => Some(ctx),
                Err(reason) => {
                    if pref == BackendPref::Gpu {
                        eprintln!("[警告] 指定 --backend gpu 但初始化失敗（{}），自動回退 CPU SIMD", reason);
                    } else {
                        println!("[ruhi_reranker] 推論後端: CPU SIMD ({})", reason);
                    }
                    None
                }
            }
        } else {
            println!("[ruhi_reranker] 推論後端: CPU SIMD (--backend cpu)");
            None
        };

        #[cfg(feature = "gpu-wgpu")]
        let (gpu_l2r, gpu_r2l, gpu_label) = if let Some(ref ctx) = gpu_ctx_opt {
            let label = format!("GPU ({} / {})", ctx.adapter_name, ctx.backend_name);
            let t_up = Instant::now();
            match RlnmGpuModel::from_rlnm(Arc::clone(ctx), Arc::clone(&cpu_l2r)) {
                Ok(mut gl) => {
                    let gr_res = cpu_r2l
                        .as_ref()
                        .map(|r| RlnmGpuModel::from_rlnm(Arc::clone(ctx), Arc::clone(r)))
                        .transpose();
                    match gr_res {
                        Ok(mut gr) => {
                            let mut tmp_c1 = cpu_l2r.alloc_kv_cache();
                            let mut tmp_c2 = cpu_r2l.as_ref().map(|m| m.alloc_kv_cache());
                            let ref_sc = score_candidates_bidirectional_fast(
                                &cpu_l2r,
                                cpu_r2l.as_deref(),
                                "今天",
                                &["已取消南下旅程", "以取消南下旅程"],
                                &mut tmp_c1,
                                tmp_c2.as_mut(),
                                Some(&cpu_pool),
                            );
                            let gpu_sc = score_candidates_bidirectional_with_fn(
                                gr.is_some(),
                                "今天",
                                &["已取消南下旅程", "以取消南下旅程"],
                                |p, cs| gl.score_candidates_trie_fast_relative(p, cs),
                                |rev_cs| match gr.as_mut() {
                                    Some(grm) => grm.score_candidates_trie_fast_relative("", rev_cs),
                                    None => Ok(Vec::new()),
                                },
                            );
                            match gpu_sc {
                                Ok(gs) => {
                                    let max_d = ref_sc
                                        .iter()
                                        .zip(gs.iter())
                                        .map(|(a, b)| (a - b).abs())
                                        .fold(0.0f32, f32::max);
                                    if max_d < 5e-2 {
                                        println!(
                                            "[ruhi_reranker] 推論後端: {} (上傳 VRAM 耗時 {:.2} ms，自檢 max_diff={:.2e})",
                                            label,
                                            t_up.elapsed().as_secs_f64() * 1000.0,
                                            max_d
                                        );
                                        gl.clear_prefix_cache();
                                        if let Some(ref mut grm) = gr {
                                            grm.clear_prefix_cache();
                                        }
                                        (Some(gl), gr, Some(label))
                                    } else {
                                        eprintln!(
                                            "[ruhi_reranker] GPU 啟動數值自檢偏差過大 (max_diff={:.3})，改用 CPU SIMD",
                                            max_d
                                        );
                                        (None, None, None)
                                    }
                                }
                                Err(e) => {
                                    eprintln!("[ruhi_reranker] GPU 啟動自檢失敗（{}），改用 CPU SIMD", e);
                                    (None, None, None)
                                }
                            }
                        }
                        Err(e) => {
                            eprintln!("[ruhi_reranker] GPU 載入 R2L 失敗（{}），改用 CPU SIMD", e);
                            (None, None, None)
                        }
                    }
                }
                Err(e) => {
                    eprintln!("[ruhi_reranker] GPU 載入 L2R 失敗（{}），改用 CPU SIMD", e);
                    (None, None, None)
                }
            }
        } else {
            (None, None, None)
        };

        #[cfg(feature = "gpu-wgpu")]
        let gpu_bisem = match (gpu_ctx_opt.as_ref(), cpu_bisem.as_ref()) {
            (Some(ctx), Some(bm)) => {
                let tb = Instant::now();
                match GlmbGpuModel::from_glmb(Arc::clone(ctx), Arc::clone(bm)) {
                    Ok(mut gb) => {
                        let ref_pr = bm.probe_slot_pos("", "把", "打開");
                        match gb.probe_slot_pos("", "把", "打開") {
                            Ok(gpu_pr) => {
                                let max_d = ref_pr
                                    .pos_probs
                                    .iter()
                                    .zip(gpu_pr.pos_probs.iter())
                                    .chain(ref_pr.role_probs.iter().zip(gpu_pr.role_probs.iter()))
                                    .map(|(a, b)| (a - b).abs())
                                    .fold(0.0f32, f32::max);
                                if max_d < 1e-3 && ref_pr.top_pos == gpu_pr.top_pos {
                                    println!(
                                        "[ruhi_reranker] BiSem 語意分析師已上載 GPU (耗時 {:.2} ms，自檢 max_diff={:.2e})",
                                        tb.elapsed().as_secs_f64() * 1000.0,
                                        max_d
                                    );
                                    Some(gb)
                                } else {
                                    eprintln!(
                                        "[ruhi_reranker] GPU BiSem 自檢偏差過大 (max_diff={:.3})，改用 CPU",
                                        max_d
                                    );
                                    None
                                }
                            }
                            Err(e) => {
                                eprintln!("[ruhi_reranker] GPU BiSem 自檢失敗（{}），改用 CPU", e);
                                None
                            }
                        }
                    }
                    Err(e) => {
                        eprintln!("[ruhi_reranker] GPU BiSem 初始化失敗（{}），改用 CPU", e);
                        None
                    }
                }
            }
            _ => None,
        };

        #[cfg(not(feature = "gpu-wgpu"))]
        {
            let _ = pref;
            println!("[ruhi_reranker] 推論後端: CPU SIMD (workers={})", cpu_pool.num_workers());
        }

        #[cfg(feature = "gpu-wgpu")]
        let (gpu_l2r_factors, gpu_r2l_factors) = {
            let gl_f = match (&gpu_l2r, &cpu_l2r_factors) {
                (Some(gl), Some(pack)) => match GpuAdapterPack::from_rlnm_pack(gl, pack) {
                    Ok(gp) => {
                        println!("[ruhi_reranker] 已上傳 GPU L2R 因子包 ({} 因子)", gp.factors.len());
                        Some(gp)
                    }
                    Err(e) => {
                        eprintln!("[ruhi_reranker] GPU L2R 因子上傳失敗（{}），此部分略過", e);
                        None
                    }
                },
                _ => None,
            };
            let gr_f = match (&gpu_r2l, &cpu_r2l_factors) {
                (Some(gr), Some(pack)) => match GpuAdapterPack::from_rlnm_pack(gr, pack) {
                    Ok(gp) => {
                        println!("[ruhi_reranker] 已上傳 GPU R2L 因子包 ({} 因子)", gp.factors.len());
                        Some(gp)
                    }
                    Err(e) => {
                        eprintln!("[ruhi_reranker] GPU R2L 因子上傳失敗（{}），此部分略過", e);
                        None
                    }
                },
                _ => None,
            };
            (gl_f, gr_f)
        };

        Self {
            cpu_l2r,
            cpu_r2l,
            cpu_bisem,
            bisem_weight,
            cpu_pool,
            cpu_l2r_cache,
            cpu_r2l_cache,
            cpu_l2r_factors,
            cpu_r2l_factors,
            #[cfg(feature = "gpu-wgpu")]
            gpu_l2r,
            #[cfg(feature = "gpu-wgpu")]
            gpu_r2l,
            #[cfg(feature = "gpu-wgpu")]
            gpu_bisem,
            #[cfg(feature = "gpu-wgpu")]
            gpu_l2r_factors,
            #[cfg(feature = "gpu-wgpu")]
            gpu_r2l_factors,
            #[cfg(feature = "gpu-wgpu")]
            gpu_label,
        }
    }

    fn is_gpu_active(&self) -> bool {
        #[cfg(feature = "gpu-wgpu")]
        {
            self.gpu_l2r.is_some()
        }
        #[cfg(not(feature = "gpu-wgpu"))]
        {
            false
        }
    }

    fn has_bisem(&self) -> bool {
        self.cpu_bisem.is_some()
    }

    fn backend_label(&self) -> String {
        #[cfg(feature = "gpu-wgpu")]
        if let Some(ref lbl) = self.gpu_label {
            if self.gpu_l2r.is_some() {
                return lbl.clone();
            }
        }
        format!("CPU SIMD (workers={})", self.cpu_pool.num_workers())
    }

    fn has_r2l(&self) -> bool {
        self.cpu_r2l.is_some()
    }

    fn clear_prefix_cache(&mut self) {
        self.cpu_l2r_cache = self.cpu_l2r.alloc_kv_cache();
        self.cpu_r2l_cache = self.cpu_r2l.as_ref().map(|m| m.alloc_kv_cache());
        #[cfg(feature = "gpu-wgpu")]
        {
            if let Some(ref mut gl) = self.gpu_l2r {
                gl.clear_prefix_cache();
            }
            if let Some(ref mut gr) = self.gpu_r2l {
                gr.clear_prefix_cache();
            }
        }
    }

    fn select_top_bisem_indices(scores: &[f32]) -> Vec<usize> {
        let mut rest: Vec<usize> = (1..scores.len()).collect();
        rest.sort_by(|&a, &b| {
            scores[b]
                .partial_cmp(&scores[a])
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.cmp(&b))
        });
        let mut kept = Vec::with_capacity(scores.len().min(MAX_R2L_CANDS));
        kept.push(0);
        for idx in rest {
            if kept.len() >= MAX_R2L_CANDS {
                break;
            }
            kept.push(idx);
        }
        kept
    }

    fn apply_bisem_bonus_with(
        scores: &mut [f32],
        bisem_weight: f32,
        cands: &[&str],
        eval_top: impl FnOnce(&[&str]) -> Option<Vec<f32>>,
    ) {
        if bisem_weight <= 0.0 || cands.len() < 2 {
            return;
        }
        let top_indices = Self::select_top_bisem_indices(scores);
        let top_cands: Vec<&str> = top_indices.iter().map(|&i| cands[i]).collect();
        if let Some(bi) = eval_top(&top_cands) {
            if bi.len() == top_indices.len() && bi[0].is_finite() {
                let b0 = bi[0];
                for (&orig_idx, &bv) in top_indices.iter().zip(bi.iter()) {
                    if orig_idx > 0 && bv.is_finite() {
                        scores[orig_idx] += bisem_weight * (bv - b0);
                    }
                }
            }
        }
    }

    fn score_bidirectional_cpu(&mut self, prefix: &str, cands: &[&str]) -> Vec<f32> {
        let mut scores = self.score_rlnm_bidirectional_cpu(prefix, cands);
        if let Some(ref bm) = self.cpu_bisem {
            Self::apply_bisem_bonus_with(&mut scores, self.bisem_weight, cands, |top| {
                Some(bm.score_critic_batch(prefix, top))
            });
        }
        scores
    }

    fn score_rlnm_bidirectional_cpu(&mut self, prefix: &str, cands: &[&str]) -> Vec<f32> {
        let routed = self
            .cpu_l2r_factors
            .as_ref()
            .map(|p| route_factor_weights(prefix, cands, p))
            .unwrap_or_default();
        if routed.is_empty() {
            return score_candidates_bidirectional_fast(
                &self.cpu_l2r,
                self.cpu_r2l.as_deref(),
                prefix,
                cands,
                &mut self.cpu_l2r_cache,
                self.cpu_r2l_cache.as_mut(),
                Some(&self.cpu_pool),
            );
        }
        let l2r_pack = self.cpu_l2r_factors.as_ref().unwrap();
        let active_l2r: Vec<(&RlnmLowRankAdapter, f32)> = routed
            .iter()
            .map(|&(idx, alpha)| (&l2r_pack.factors[idx], alpha))
            .collect();
        let active_r2l: Vec<(&RlnmLowRankAdapter, f32)> = self
            .cpu_r2l_factors
            .as_ref()
            .map(|rpack| {
                active_l2r
                    .iter()
                    .filter_map(|&(adp, alpha)| rpack.get_factor(&adp.id).map(|ra| (ra, alpha)))
                    .collect()
            })
            .unwrap_or_default();
        let cpu_l2r = &self.cpu_l2r;
        let cpu_r2l = self.cpu_r2l.as_deref();
        let cpu_pool = &self.cpu_pool;
        let cpu_l2r_cache = &mut self.cpu_l2r_cache;
        let cpu_r2l_cache = &mut self.cpu_r2l_cache;
        score_candidates_bidirectional_with_fn(
            cpu_r2l.is_some() && cpu_r2l_cache.is_some(),
            prefix,
            cands,
            |p, cs| {
                Ok(cpu_l2r.score_candidates_trie_fast_relative_with_adapters(
                    p,
                    cs,
                    cpu_l2r_cache,
                    Some(cpu_pool),
                    &active_l2r,
                ))
            },
            |rev_cs| {
                if let (Some(rm), Some(rc)) = (cpu_r2l, cpu_r2l_cache.as_mut()) {
                    Ok(rm.score_candidates_trie_fast_relative_with_adapters(
                        "",
                        rev_cs,
                        rc,
                        Some(cpu_pool),
                        &active_r2l,
                    ))
                } else {
                    Ok(Vec::new())
                }
            },
        )
        .unwrap_or_else(|_| {
            score_candidates_bidirectional_fast(
                cpu_l2r,
                cpu_r2l,
                prefix,
                cands,
                cpu_l2r_cache,
                cpu_r2l_cache.as_mut(),
                Some(cpu_pool),
            )
        })
    }

    fn score_bidirectional(&mut self, prefix: &str, cands: &[&str]) -> Vec<f32> {
        #[cfg(feature = "gpu-wgpu")]
        if let Some(ref mut gl) = self.gpu_l2r {
            let routed = self
                .cpu_l2r_factors
                .as_ref()
                .map(|p| route_factor_weights(prefix, cands, p))
                .unwrap_or_default();
            let active_gpu_l2r: Vec<(&GpuLowRankAdapter, f32)> =
                if let (Some(gpack), Some(cpack)) = (&self.gpu_l2r_factors, &self.cpu_l2r_factors) {
                    routed
                        .iter()
                        .filter_map(|&(idx, alpha)| {
                            let id = &cpack.factors[idx].id;
                            gpack.factors.iter().find(|f| f.id == *id).map(|gf| (gf, alpha))
                        })
                        .collect()
                } else {
                    Vec::new()
                };
            let active_gpu_r2l: Vec<(&GpuLowRankAdapter, f32)> =
                if let (Some(grpack), false) = (&self.gpu_r2l_factors, active_gpu_l2r.is_empty()) {
                    active_gpu_l2r
                        .iter()
                        .filter_map(|&(gf, alpha)| {
                            grpack.factors.iter().find(|rf| rf.id == gf.id).map(|rf| (rf, alpha))
                        })
                        .collect()
                } else {
                    Vec::new()
                };

            let gr_opt = &mut self.gpu_r2l;
            let res = score_candidates_bidirectional_with_fn(
                gr_opt.is_some(),
                prefix,
                cands,
                |p, cs| {
                    if active_gpu_l2r.is_empty() {
                        gl.score_candidates_trie_fast_relative(p, cs)
                    } else {
                        gl.score_candidates_trie_fast_relative_with_adapters(p, cs, &active_gpu_l2r)
                    }
                },
                |rev_cs| match gr_opt.as_mut() {
                    Some(grm) => {
                        if active_gpu_r2l.is_empty() {
                            grm.score_candidates_trie_fast_relative("", rev_cs)
                        } else {
                            grm.score_candidates_trie_fast_relative_with_adapters(
                                "",
                                rev_cs,
                                &active_gpu_r2l,
                            )
                        }
                    }
                    None => Ok(Vec::new()),
                },
            );
            match res {
                Ok(mut scores) => {
                    let bisem_w = self.bisem_weight;
                    if let Some(ref mut gb) = self.gpu_bisem {
                        let cpu_bm_ref = self.cpu_bisem.as_ref();
                        let mut gpu_failed = false;
                        Self::apply_bisem_bonus_with(&mut scores, bisem_w, cands, |top| {
                            match gb.score_critic_batch(prefix, top) {
                                Ok(v) => Some(v),
                                Err(e) => {
                                    eprintln!("[ruhi_reranker] GPU BiSem 異常（{}），回退 CPU BiSem", e);
                                    gpu_failed = true;
                                    cpu_bm_ref.map(|bm| bm.score_critic_batch(prefix, top))
                                }
                            }
                        });
                        if gpu_failed {
                            self.gpu_bisem = None;
                        }
                    } else if let Some(ref bm) = self.cpu_bisem {
                        Self::apply_bisem_bonus_with(&mut scores, bisem_w, cands, |top| {
                            Some(bm.score_critic_batch(prefix, top))
                        });
                    }
                    return scores;
                }
                Err(err) => {
                    eprintln!(
                        "[ruhi_reranker] GPU 推論發生異常（{}），自動無感切換回 CPU SIMD！",
                        err
                    );
                    self.gpu_l2r = None;
                    self.gpu_r2l = None;
                    self.gpu_bisem = None;
                    self.gpu_l2r_factors = None;
                    self.gpu_r2l_factors = None;
                    self.gpu_label = None;
                }
            }
        }
        self.score_bidirectional_cpu(prefix, cands)
    }

    fn score_bisem_critic_only(&mut self, prefix: &str, cands: &[&str]) -> Option<Vec<f32>> {
        if cands.is_empty() {
            return Some(Vec::new());
        }
        #[cfg(feature = "gpu-wgpu")]
        if let Some(ref mut gb) = self.gpu_bisem {
            match gb.score_critic_batch(prefix, cands) {
                Ok(scores) => return Some(scores),
                Err(e) => {
                    eprintln!("[ruhi_reranker] GPU BiSem Critic 異常（{}），改用 CPU", e);
                    self.gpu_bisem = None;
                }
            }
        }
        self.cpu_bisem
            .as_ref()
            .map(|bm| bm.score_critic_batch(prefix, cands))
    }

    fn probe_slot_pos(
        &mut self,
        prefix: &str,
        left_ctx: &str,
        right_ctx: &str,
    ) -> Option<ProbeSlotPosResult> {
        #[cfg(feature = "gpu-wgpu")]
        if let Some(ref mut gb) = self.gpu_bisem {
            match gb.probe_slot_pos(prefix, left_ctx, right_ctx) {
                Ok(res) => return Some(res),
                Err(e) => {
                    eprintln!("[ruhi_reranker] GPU BiSem ProbeSlotPos 異常（{}），改用 CPU", e);
                    self.gpu_bisem = None;
                }
            }
        }
        self.cpu_bisem
            .as_ref()
            .map(|bm| bm.probe_slot_pos(prefix, left_ctx, right_ctx))
    }
}

fn handle_ipc_payload(backend: &mut ActiveBackend, payload: &[u8]) -> Option<Vec<u8>> {
    if payload.len() >= 4 && &payload[0..4] == REQ_MAGIC_BISEM_CRITIC {
        let (req_id, _tmo, prefix, cands) = decode_bisem_critic_request(payload)?;
        let cand_refs: Vec<&str> = cands.iter().map(|s| s.as_str()).collect();
        let res = backend.score_bisem_critic_only(&prefix, &cand_refs);
        let status = if res.is_some() { 0 } else { 1 };
        let empty = Vec::new();
        return Some(encode_bisem_critic_response(
            req_id,
            status,
            res.as_deref().unwrap_or(&empty),
        ));
    }
    if payload.len() >= 4 && &payload[0..4] == REQ_MAGIC_PROBE {
        let (req_id, _tmo, prefix, left_ctx, right_ctx) = decode_probe_request(payload)?;
        let res = backend.probe_slot_pos(&prefix, &left_ctx, &right_ctx);
        let status = if res.is_some() { 0 } else { 1 };
        return Some(encode_probe_response(req_id, status, res.as_ref()));
    }
    if payload.len() >= 4 && &payload[0..4] == REQ_MAGIC {
        let (req_id, _tmo, prefix, cands) = decode_request(payload)?;
        let cand_refs: Vec<&str> = cands.iter().map(|s| s.as_str()).collect();
        let scores = backend.score_bidirectional(&prefix, &cand_refs);
        return Some(encode_response(req_id, 0, &scores));
    }
    None
}

fn resolve_default_model_path() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let p1 = dir.join("data").join("rlnm_zh_tw.bin");
            if p1.is_file() {
                return Some(p1);
            }
            let p2 = dir.join("rlnm_zh_tw.bin");
            if p2.is_file() {
                return Some(p2);
            }
            // macOS .app 套件結構：RuhI.app/Contents/MacOS/ruhi_reranker -> Contents/Resources/data/rlnm_zh_tw.bin
            if let Some(p3) = dir
                .parent()
                .map(|p| p.join("Resources").join("data").join("rlnm_zh_tw.bin"))
            {
                if p3.is_file() {
                    return Some(p3);
                }
            }
        }
    }
    #[cfg(target_os = "macos")]
    if let Ok(home) = std::env::var("HOME") {
        let trimmed = home.trim();
        if !trimmed.is_empty() {
            let app_support = PathBuf::from(trimmed)
                .join("Library")
                .join("Application Support")
                .join("RuhI")
                .join("data")
                .join("rlnm_zh_tw.bin");
            if app_support.is_file() {
                return Some(app_support);
            }
        }
    }
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    for cand in [
        cwd.join("ruhi_lexicon").join("data").join("rlnm_zh_tw.bin"),
        cwd.join("data").join("rlnm_zh_tw.bin"),
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("ruhi_lexicon")
            .join("data")
            .join("rlnm_zh_tw.bin"),
    ] {
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

fn run_benchmark(
    backend: &mut ActiveBackend,
    max_trie_nodes_override: Option<usize>,
    verify_gpu: bool,
) {
    let bench_cases: Vec<(&str, Vec<&str>)> = vec![
        (
            "",
            vec![
                "再補上三句", "在補上三句", "再捕上三句", "在捕上三句",
                "再卜上三句", "在卜上三句", "再補尚三句", "在補尚三句",
                "再補上三具", "在補上三具", "再補上三巨", "在補上三巨",
                "再補上三聚", "在補上三聚", "再補上散句", "在補上散句",
            ],
        ),
        (
            "今天",
            vec![
                "已取消南下旅程", "以取消南下旅程", "乙取消南下旅程", "矣取消南下旅程",
                "椅取消南下旅程", "蟻取消南下旅程", "已取消難下旅程", "以取消難下旅程",
                "已取銷南下旅程", "以取銷南下旅程", "已區曉南下旅程", "以區曉南下旅程",
                "已取消南下旅城", "以取消南下旅城", "已取消南夏旅程", "以取消南夏旅程",
            ],
        ),
        (
            "",
            vec![
                "滑鼠點一下變兩下該怎麼修復", "滑鼠點一下便兩下該怎麼修復",
                "滑鼠點一下遍兩下該怎麼修復", "滑鼠點一下辨兩下該怎麼修復",
                "滑鼠點一下辯兩下該怎麼修復", "滑鼠點一下弁兩下該怎麼修復",
                "滑鼠點一下變兩下賅怎麼修復", "滑鼠點一下便兩下賅怎麼修復",
                "滑鼠點一下變兩夏該怎麼修復", "滑鼠點一下便兩夏該怎麼修復",
                "滑鼠典一下變兩下該怎麼修復", "滑鼠典一下便兩下該怎麼修復",
                "畫書點一下變兩下該怎麼修復", "畫書點一下便兩下該怎麼修復",
                "滑鼠點一夏變兩下該怎麼修復", "滑鼠點一夏便兩下該怎麼修復",
            ],
        ),
        (
            "此刻視力模糊",
            vec![
                "難以辨識滑鼠底下", "難以便是滑鼠底下", "難以變是滑鼠底下", "難以辨是滑鼠底下",
                "南以便是滑鼠底下", "男以便是滑鼠底下", "難以遍是滑鼠底下", "難以辯是滑鼠底下",
                "楠以便是滑鼠底下", "難以變市滑鼠底下", "難以辨室滑鼠底下", "難以辨世滑鼠底下",
                "難以辨式滑鼠底下", "難以辨示滑鼠底下", "難以變試滑鼠底下", "難以編是滑鼠底下",
            ],
        ),
        (
            "目前",
            vec![
                "結果您這裡又更新模型", "結果您蔗裡又更新模型", "結果您浙裡又更新模型", "結果您鷓裡又更新模型",
                "結果您這裡又庚新模型", "結果您蔗裡又庚新模型", "結果您這裡又跟新模型", "結果您這理又更新模型",
                "結果您這裡佑更新模型", "結果您這里又更新模型", "結果您這裡又更新魔型", "結果您這禮又更新模型",
                "結果寧這裡又更新模型", "結果您這裏又更新模型", "結果您這裡又更新模行", "結果您這裡幼更新模型",
            ],
        ),
        (
            "",
            vec![
                "此刻視力模糊難以便是滑鼠底下大概只有",
                "此刻視力模糊難以辨識滑鼠底下大概只有",
                "此刻視力模糊難以變是滑鼠底下大概只有",
                "此刻視力模糊難以辨是滑鼠底下大概只有",
                "此刻視力模糊難以遍是滑鼠底下大概只有",
                "此刻視力模糊難以辯是滑鼠底下大概只有",
                "此刻視力模糊難以便市滑鼠底下大概只有",
                "此刻視力模糊難以辨室滑鼠底下大概只有",
                "此刻視力模糊難以辨世滑鼠底下大概只有",
                "此刻視力模糊難以辨式滑鼠底下大概只有",
                "此刻視力模糊難以辨示滑鼠底下大概只有",
                "此刻視力模糊難以便試滑鼠底下大概只有",
                "此刻視力模糊難以編是滑鼠底下大概只有",
                "此刻事例模糊難以便是滑鼠底下大概只有",
                "此刻事理模糊難以辨識滑鼠底下大概只有",
                "此刻視力魔胡難以辨識滑鼠底下大概只有",
                "此刻視力磨糊難以辨識滑鼠底下大概只有",
                "此刻視力模糊難以辨識化屬底下大概只有",
                "此刻視力模糊難以辨識畫書底下大概只有",
                "此刻視力模糊難以辨識滑鼠底夏大概只有",
                "此刻視力模糊難以辨識滑鼠低下大概只有",
                "此刻視力模糊難以辨識滑鼠底下大改只有",
                "此刻視力模糊難以辨識滑鼠底下大該只有",
                "此刻視力模糊難以辨識滑鼠底下大蓋只有",
                "此刻視力模糊難以辨識滑鼠底下大概止有",
                "此刻視力模糊難以辨識滑鼠底下大概只有",
                "此刻視力模糊難以便是化屬底下大概只有",
                "此刻視力模糊難以辨識滑鼠低夏大概只有",
                "此刻視力模糊難以辨識滑鼠地夏大概只有",
                "此課視力模糊難以辨識滑鼠底下大概只有",
                "刺客視力模糊難以辨識滑鼠底下大概只有",
                "此刻試力模糊難以辨識滑鼠底下大概只有",
            ],
        ),
        (
            "",
            vec![
                "今天下午會議結束之後我們一起去吃晚餐再回家吧",
                "今天下午會議結束之後我們一起去吃晚餐在回家吧",
                "今天下午會議結束之後我們一起取吃晚餐再回家吧",
                "今天下午會議結束之厚我們一起去吃晚餐再回家吧",
                "今天下午會議接束之後我們一起去吃晚餐再回家吧",
                "今天下午會義結束之後我們一起去吃晚餐再回家吧",
                "今天下霧會議結束之後我們一起去吃晚餐再回家吧",
                "今天下午會議結束之後我門一起去吃晚餐再回家吧",
                "今天下午會議結束之後我們一啟去吃晚餐再回家吧",
                "今天下午會議結束之後我們一起去吃碗餐再回家吧",
                "今天下午會議結束之後我們一起去吃晚參再回家吧",
                "今天下午會議結束之後我們一起去吃晚餐再回佳吧",
                "今天下午會議結束之後我們一起去吃晚餐再回加吧",
                "今天下午會議結束之後我們一起去吃晚餐再回嘉吧",
                "今天下午會議結束之後我們一起去吃晚餐在回佳吧",
                "今天下午會議結束之後我們一起去持晚餐再回家吧",
                "今天下午會議界束之後我們一起去吃晚餐再回家吧",
                "今天下午匯議結束之後我們一起去吃晚餐再回家吧",
                "今天下午繪議結束之後我們一起去吃晚餐再回家吧",
                "今天下午會議結束隻後我們一起去吃晚餐再回家吧",
                "今天下午會議結束知後我們一起去吃晚餐再回家吧",
                "今天下午會議結束枝後我們一起去吃晚餐再回家吧",
                "今天下午會議結束之後我們以起去吃晚餐再回家吧",
                "今天下午會議結束之後我們已起去吃晚餐再回家吧",
                "今天下午會議結束之後我們一起去吃晩餐再回家吧",
                "今天下午會議結束之後我們一起去吃晚餐再會家吧",
                "今天下午會議結束之後我們一起去吃晚餐再灰家吧",
                "今天下午會議結束之後我們一起去吃晚餐再回家巴",
                "今天下午會議結束之後我們一起去吃晚餐再回家八",
                "今天下午會議結束之後我們一起去吃晚餐再回家把",
                "今天下物會議結束之後我們一起去吃晚餐再回家吧",
                "今天夏午會議結束之後我們一起去吃晚餐再回家吧",
            ],
        ),
    ];

    // 暖機 1 次確保權重分頁／GPU Compute Pipeline 與快取頁完成載入
    let _ = backend.score_bidirectional(bench_cases[0].0, &bench_cases[0].1);
    backend.clear_prefix_cache();
    let max_trie_nodes = max_trie_nodes_override
        .unwrap_or_else(|| NeuralRerankerConfig::default().max_trie_nodes);

    let mut latencies_ms = Vec::new();
    let mut parity_max_diff = 0.0f32;
    let mut parity_top1_matches = 0usize;
    let mut parity_total = 0usize;
    let mut cpu_latencies_ms = Vec::new();

    for round in 0..2 {
        for (idx, (pref, cands)) in bench_cases.iter().enumerate() {
            let (kept_indices, trie_nodes) =
                select_candidates_with_trie_budget(pref, cands, max_trie_nodes);
            let active_cands: Vec<&str> = kept_indices.iter().map(|&i| cands[i]).collect();
            let t0 = Instant::now();
            let scores = backend.score_bidirectional(pref, &active_cands);
            let ms = t0.elapsed().as_secs_f64() * 1000.0;
            latencies_ms.push(ms);

            if verify_gpu && backend.is_gpu_active() && round == 0 {
                let tc0 = Instant::now();
                let cpu_scores = backend.score_bidirectional_cpu(pref, &active_cands);
                cpu_latencies_ms.push(tc0.elapsed().as_secs_f64() * 1000.0);
                let case_diff = scores
                    .iter()
                    .zip(cpu_scores.iter())
                    .map(|(g, c)| (g - c).abs())
                    .fold(0.0f32, f32::max);
                parity_max_diff = parity_max_diff.max(case_diff);
                let g_top = scores
                    .iter()
                    .enumerate()
                    .max_by(|a, b| a.1.partial_cmp(b.1).unwrap())
                    .map(|x| x.0);
                let c_top = cpu_scores
                    .iter()
                    .enumerate()
                    .max_by(|a, b| a.1.partial_cmp(b.1).unwrap())
                    .map(|x| x.0);
                if g_top == c_top {
                    parity_top1_matches += 1;
                }
                parity_total += 1;
            }

            if round == 0 {
                println!(
                    "  [bench #{}] kept={}/{} trie_nodes={} | top2=({:.3}, {:.3}) | {:.2} ms",
                    idx + 1,
                    active_cands.len(),
                    cands.len(),
                    trie_nodes,
                    scores[0],
                    scores[1],
                    ms
                );
            }
        }
    }
    latencies_ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = latencies_ms.len();
    let p50 = latencies_ms[n / 2];
    let p95 = latencies_ms[((n as f64 * 0.95).ceil() as usize).saturating_sub(1).min(n - 1)];
    let max_ms = latencies_ms[n - 1];
    let mode_str = if backend.has_r2l() {
        "bidirectional"
    } else {
        "l2r-only"
    };
    println!(
        "[ruhi_reranker --bench] backend={} | mode={} | max_trie_nodes={} | n={} | p50={:.2} ms | p95={:.2} ms | max={:.2} ms",
        backend.backend_label(),
        mode_str,
        max_trie_nodes,
        n,
        p50,
        p95,
        max_ms
    );
    if verify_gpu && parity_total > 0 {
        cpu_latencies_ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let cn = cpu_latencies_ms.len();
        let cpu_p50 = cpu_latencies_ms[cn / 2];
        let cpu_p95 = cpu_latencies_ms[((cn as f64 * 0.95).ceil() as usize).saturating_sub(1).min(cn - 1)];
        println!(
            "[ruhi_reranker --verify-gpu] top1_matches={}/{} | max_abs_diff={:.2e} | cpu_p50={:.2} ms | cpu_p95={:.2} ms | gpu_speedup_p50={:.2}x",
            parity_top1_matches,
            parity_total,
            parity_max_diff,
            cpu_p50,
            cpu_p95,
            cpu_p50 / p50.max(0.001)
        );
    }

    // [bench #8 prefix-kv-cache] 量測 36 字跨句前綴首次失誤 (Cold Miss) vs. 命中快取 (Warm Hit)
    let cross_prefix = "這台新買的伺服器效能非常穩定而且散熱表現也很優秀，所以";
    let cross_cands: Vec<&str> = vec![
        "它每天都可以穩定運作",
        "他每天都可以穩定運作",
        "她每天都可以穩定運作",
        "牠每天都可以穩定運作",
        "它每天都可靠穩定運作",
        "他每天都可靠穩定運作",
        "她每天都可靠穩定運作",
        "它每天都可以文定運作",
        "他每天都可以文定運作",
        "它每天逗可以穩定運作",
        "他每天逗可以穩定運作",
        "她每天逗可以穩定運作",
        "牠每天逗可以穩定運作",
        "它沒天都可以穩定運作",
        "他沒天都可以穩定運作",
        "它每天都可以穩錠運作",
    ];
    backend.clear_prefix_cache();
    let t_cold = Instant::now();
    let sc_cold = backend.score_bidirectional(cross_prefix, &cross_cands);
    let cold_ms = t_cold.elapsed().as_secs_f64() * 1000.0;

    let t_warm = Instant::now();
    let sc_warm = backend.score_bidirectional(cross_prefix, &cross_cands);
    let warm_ms = t_warm.elapsed().as_secs_f64() * 1000.0;

    let max_drift = sc_cold
        .iter()
        .zip(sc_warm.iter())
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f32, f32::max);
    assert!(
        max_drift < 1e-4,
        "prefix KV cache parity drift exceeded tolerance: {}",
        max_drift
    );
    println!(
        "  [bench #8 prefix-kv-cache] prefix_chars={} | cold_miss={:.2} ms | warm_hit={:.2} ms | speedup={:.2}x | max_drift={:.2e} | 它({:.3}) vs 他({:.3})",
        cross_prefix.chars().count(),
        cold_ms,
        warm_ms,
        cold_ms / warm_ms.max(0.001),
        max_drift,
        sc_warm[0],
        sc_warm[1]
    );

    if backend.has_bisem() {
        let tb = Instant::now();
        let pr_noun = backend.probe_slot_pos("", "把", "打開");
        let ms_noun = tb.elapsed().as_secs_f64() * 1000.0;
        let tv = Instant::now();
        let pr_verb = backend.probe_slot_pos("", "他正在", "這份文件");
        let ms_verb = tv.elapsed().as_secs_f64() * 1000.0;
        if let (Some(pn), Some(pv)) = (pr_noun, pr_verb) {
            let mut probe_parity_diff = 0.0f32;
            if verify_gpu {
                if let Some(ref bm) = backend.cpu_bisem {
                    let c_pn = bm.probe_slot_pos("", "把", "打開");
                    probe_parity_diff = pn
                        .pos_probs
                        .iter()
                        .zip(c_pn.pos_probs.iter())
                        .chain(pn.role_probs.iter().zip(c_pn.role_probs.iter()))
                        .map(|(a, b)| (a - b).abs())
                        .fold(0.0f32, f32::max);
                }
            }
            println!(
                "  [bench #9 bisem-probe] w={:.3} | 把[SPAN]打開->pos={}({:.1}%, {:.2}ms) | 他正在[SPAN]這份文件->pos={}({:.1}%, {:.2}ms) | probe_max_diff={:.2e}",
                backend.bisem_weight,
                pn.top_pos,
                pn.pos_probs[pn.top_pos as usize] * 100.0,
                ms_noun,
                pv.top_pos,
                pv.pos_probs[pv.top_pos as usize] * 100.0,
                ms_verb,
                probe_parity_diff,
            );
        }
    }
}

#[cfg(target_os = "windows")]
mod win_server {
    use super::*;
    use std::ffi::c_void;

    const PIPE_ACCESS_DUPLEX: u32 = 0x0000_0003;
    const PIPE_TYPE_BYTE: u32 = 0x0000_0000;
    const PIPE_READMODE_BYTE: u32 = 0x0000_0000;
    const PIPE_WAIT: u32 = 0x0000_0000;
    const PIPE_UNLIMITED_INSTANCES: u32 = 255;
    const INVALID_HANDLE_VALUE: isize = -1;
    const ERROR_PIPE_CONNECTED: u32 = 535;
    const ERROR_ALREADY_EXISTS: u32 = 183;
    const SDDL_REVISION_1: u32 = 1;
    const GENERIC_READ: u32 = 0x8000_0000;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const OPEN_EXISTING: u32 = 3;

    #[repr(C)]
    struct SecurityAttributes {
        n_length: u32,
        lp_security_descriptor: *mut c_void,
        b_inherit_handle: i32,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateMutexW(
            lpMutexAttributes: *const c_void,
            bInitialOwner: i32,
            lpName: *const u16,
        ) -> isize;
        fn CreateFileW(
            lpFileName: *const u16,
            dwDesiredAccess: u32,
            dwShareMode: u32,
            lpSecurityAttributes: *const c_void,
            dwCreationDisposition: u32,
            dwFlagsAndAttributes: u32,
            hTemplateFile: isize,
        ) -> isize;
        fn CreateNamedPipeW(
            lpName: *const u16,
            dwOpenMode: u32,
            dwPipeMode: u32,
            nMaxInstances: u32,
            nOutBufferSize: u32,
            nInBufferSize: u32,
            nDefaultTimeOut: u32,
            lpSecurityAttributes: *const SecurityAttributes,
        ) -> isize;
        fn ConnectNamedPipe(hNamedPipe: isize, lpOverlapped: *mut c_void) -> i32;
        fn DisconnectNamedPipe(hNamedPipe: isize) -> i32;
        fn FlushFileBuffers(hFile: isize) -> i32;
        fn ReadFile(
            hFile: isize,
            lpBuffer: *mut u8,
            nNumberOfBytesToRead: u32,
            lpNumberOfBytesRead: *mut u32,
            lpOverlapped: *mut c_void,
        ) -> i32;
        fn WriteFile(
            hFile: isize,
            lpBuffer: *const u8,
            nNumberOfBytesToWrite: u32,
            lpNumberOfBytesWritten: *mut u32,
            lpOverlapped: *mut c_void,
        ) -> i32;
        fn CloseHandle(hObject: isize) -> i32;
        fn LocalFree(hMem: *mut c_void) -> *mut c_void;
        fn GetLastError() -> u32;
    }

    #[link(name = "advapi32")]
    extern "system" {
        fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
            StringSecurityDescriptor: *const u16,
            StringSDRevision: u32,
            SecurityDescriptor: *mut *mut c_void,
            SecurityDescriptorSize: *mut u32,
        ) -> i32;
    }

    struct SdGuard(*mut c_void);
    impl Drop for SdGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    LocalFree(self.0);
                }
            }
        }
    }

    struct HandleGuard(isize);
    impl Drop for HandleGuard {
        fn drop(&mut self) {
            if self.0 != 0 && self.0 != INVALID_HANDLE_VALUE {
                unsafe {
                    CloseHandle(self.0);
                }
            }
        }
    }

    fn read_exact_pipe(h: isize, dst: &mut [u8]) -> bool {
        let mut off = 0usize;
        while off < dst.len() {
            let mut n = 0u32;
            let ok = unsafe {
                ReadFile(
                    h,
                    dst[off..].as_mut_ptr(),
                    (dst.len() - off) as u32,
                    &mut n,
                    core::ptr::null_mut(),
                )
            };
            if ok == 0 || n == 0 {
                return false;
            }
            off += n as usize;
        }
        true
    }

    fn write_all_pipe(h: isize, src: &[u8]) -> bool {
        let mut off = 0usize;
        while off < src.len() {
            let mut n = 0u32;
            let ok = unsafe {
                WriteFile(
                    h,
                    src[off..].as_ptr(),
                    (src.len() - off) as u32,
                    &mut n,
                    core::ptr::null_mut(),
                )
            };
            if ok == 0 || n == 0 {
                return false;
            }
            off += n as usize;
        }
        unsafe {
            FlushFileBuffers(h);
        }
        true
    }

    pub fn serve_pipe(
        pipe_name: &str,
        backend: &mut ActiveBackend,
        once: bool,
        idle_timeout_secs: u64,
    ) -> Result<(), String> {
        use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
        use std::sync::Arc;
        use std::time::{Duration, Instant};

        let _singleton_guard = if !once {
            let singleton_name = if pipe_name == DEFAULT_PIPE_NAME {
                "Local\\RuhI_NeuralReranker_Singleton_v1".to_string()
            } else {
                let mut h: u64 = 0xcbf2_9ce4_8422_2325;
                for b in pipe_name.as_bytes() {
                    h ^= *b as u64;
                    h = h.wrapping_mul(0x1000_0000_01b3);
                }
                format!("Local\\RuhI_NeuralReranker_Pipe_{:016x}", h)
            };
            let mut mname: Vec<u16> = singleton_name.encode_utf16().collect();
            mname.push(0);
            let h_mtx = unsafe { CreateMutexW(core::ptr::null(), 1, mname.as_ptr()) };
            if h_mtx == 0 {
                return Err("CreateMutexW failed".to_string());
            }
            let err = unsafe { GetLastError() };
            let g = HandleGuard(h_mtx);
            if err == ERROR_ALREADY_EXISTS {
                println!("[ruhi_reranker] 已有實例正在運行，安全結束。");
                return Ok(());
            }
            Some(g)
        } else {
            None
        };

        // 允許本機使用者與 AppContainer 低權限沙盒程序（Edge / UWP 等）連線存取
        let mut sd_ptr: *mut c_void = core::ptr::null_mut();
        for sddl in [
            "D:(A;;GRGW;;;AU)(A;;GRGW;;;AC)S:(ML;;NW;;;LW)",
            "D:(A;;GRGW;;;AU)",
        ] {
            let mut ws: Vec<u16> = sddl.encode_utf16().collect();
            ws.push(0);
            if unsafe {
                ConvertStringSecurityDescriptorToSecurityDescriptorW(
                    ws.as_ptr(),
                    SDDL_REVISION_1,
                    &mut sd_ptr,
                    core::ptr::null_mut(),
                )
            } != 0
            {
                break;
            }
        }
        let _sd_guard = SdGuard(sd_ptr);
        let sa = SecurityAttributes {
            n_length: std::mem::size_of::<SecurityAttributes>() as u32,
            lp_security_descriptor: sd_ptr,
            b_inherit_handle: 0,
        };
        let sa_ptr = if sd_ptr.is_null() {
            core::ptr::null()
        } else {
            &sa as *const SecurityAttributes
        };

        let mut wide_pipe: Vec<u16> = pipe_name.encode_utf16().collect();
        wide_pipe.push(0);
        // 預熱 BatchWorkSpace／VRAM Pipeline 與 mmap 權重分頁，避免首次按鍵推論觸發冷頁延遲
        let _ = backend.score_bidirectional("", &["已取消南下行程", "以取消南下行程"]);

        let mode_str = if backend.has_r2l() {
            "bidirectional"
        } else {
            "l2r-only"
        };
        println!(
            "[ruhi_reranker] 已就緒: pipe={}, backend={}, mode={}, vocab={}, idle_timeout={}s",
            pipe_name,
            backend.backend_label(),
            mode_str,
            backend.cpu_l2r.cfg.vocab_size,
            if once { 0 } else { idle_timeout_secs }
        );

        let h_pipe = unsafe {
            CreateNamedPipeW(
                wide_pipe.as_ptr(),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                PIPE_UNLIMITED_INSTANCES,
                65536,
                65536,
                0,
                sa_ptr,
            )
        };
        if h_pipe == INVALID_HANDLE_VALUE {
            return Err(format!("CreateNamedPipeW failed: err={}", unsafe { GetLastError() }));
        }
        let _pipe_guard = HandleGuard(h_pipe);

        let start_ts = Instant::now();
        let last_activity_ms = Arc::new(AtomicU64::new(0));
        let shutdown_flag = Arc::new(AtomicBool::new(false));
        let stop_watchdog = Arc::new(AtomicBool::new(false));

        let watchdog_handle = if !once && idle_timeout_secs > 0 {
            let last_act_w = Arc::clone(&last_activity_ms);
            let shutdown_w = Arc::clone(&shutdown_flag);
            let stop_w = Arc::clone(&stop_watchdog);
            let wide_pipe_w = wide_pipe.clone();
            let timeout_ms = idle_timeout_secs.saturating_mul(1000);
            Some(std::thread::spawn(move || {
                while !stop_w.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(250));
                    if stop_w.load(Ordering::Relaxed) {
                        break;
                    }
                    let now_ms = start_ts.elapsed().as_millis() as u64;
                    let elapsed = now_ms.saturating_sub(last_act_w.load(Ordering::Relaxed));
                    if elapsed >= timeout_ms {
                        shutdown_w.store(true, Ordering::SeqCst);
                        while !stop_w.load(Ordering::Relaxed) {
                            let h_wake = unsafe {
                                CreateFileW(
                                    wide_pipe_w.as_ptr(),
                                    GENERIC_READ | GENERIC_WRITE,
                                    0,
                                    core::ptr::null(),
                                    OPEN_EXISTING,
                                    0,
                                    0,
                                )
                            };
                            if h_wake != 0 && h_wake != INVALID_HANDLE_VALUE {
                                unsafe {
                                    CloseHandle(h_wake);
                                }
                                break;
                            }
                            std::thread::sleep(Duration::from_millis(50));
                        }
                        break;
                    }
                }
            }))
        } else {
            None
        };

        loop {
            if shutdown_flag.load(Ordering::SeqCst) {
                println!(
                    "[ruhi_reranker] 閒置逾時 ({}s)，自動安全退場。",
                    idle_timeout_secs
                );
                break;
            }
            let connected = unsafe { ConnectNamedPipe(h_pipe, core::ptr::null_mut()) } != 0
                || unsafe { GetLastError() } == ERROR_PIPE_CONNECTED;
            if shutdown_flag.load(Ordering::SeqCst) {
                if connected {
                    unsafe {
                        DisconnectNamedPipe(h_pipe);
                    }
                }
                println!(
                    "[ruhi_reranker] 閒置逾時 ({}s)，自動安全退場。",
                    idle_timeout_secs
                );
                break;
            }
            if connected {
                last_activity_ms.store(start_ts.elapsed().as_millis() as u64, Ordering::Relaxed);
                let mut len_buf = [0u8; 4];
                if read_exact_pipe(h_pipe, &mut len_buf) {
                    let plen = u32::from_le_bytes(len_buf) as usize;
                    if plen > 0 && plen <= MAX_IPC_FRAME_BYTES {
                        let mut payload = vec![0u8; plen];
                        if read_exact_pipe(h_pipe, &mut payload) {
                            if let Some(resp) = handle_ipc_payload(backend, &payload) {
                                let _ = write_all_pipe(h_pipe, &resp);
                            }
                        }
                    }
                }
                unsafe {
                    DisconnectNamedPipe(h_pipe);
                }
                last_activity_ms.store(start_ts.elapsed().as_millis() as u64, Ordering::Relaxed);
                if once {
                    break;
                }
            }
        }
        stop_watchdog.store(true, Ordering::Relaxed);
        if let Some(handle) = watchdog_handle {
            let _ = handle.join();
        }
        Ok(())
    }
}

#[cfg(all(unix, not(target_os = "android")))]
mod unix_server {
    use super::*;
    use std::io::{Read, Write};
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::Arc;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    fn epoch_secs() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }

    struct SocketGuard(PathBuf);
    impl Drop for SocketGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    pub fn serve_unix_socket(
        pipe_name: &str,
        backend: &mut ActiveBackend,
        once: bool,
        idle_timeout_secs: u64,
    ) -> Result<(), String> {
        let sock_path = ruhi::router::neural_reranker::resolve_unix_socket_path(pipe_name);
        if !once && UnixStream::connect(&sock_path).is_ok() {
            println!("[ruhi_reranker] 已有實例正在運行，安全結束。");
            return Ok(());
        }

        if let Some(parent) = sock_path.parent() {
            if !parent.as_os_str().is_empty() {
                let _ = std::fs::create_dir_all(parent);
            }
        }
        if sock_path.exists() {
            let _ = std::fs::remove_file(&sock_path);
        }

        let listener = UnixListener::bind(&sock_path)
            .map_err(|e| format!("UnixListener::bind({}) failed: {}", sock_path.display(), e))?;
        let _sock_guard = SocketGuard(sock_path.clone());

        std::fs::set_permissions(&sock_path, PermissionsExt::from_mode(0o600))
            .map_err(|e| format!("set_permissions({}) failed: {}", sock_path.display(), e))?;

        // 預熱 BatchWorkSpace／VRAM Pipeline 與 mmap 權重分頁，避免首次按鍵推論觸發冷頁延遲
        let _ = backend.score_bidirectional("", &["已取消南下行程", "以取消南下行程"]);

        let mode_str = if backend.has_r2l() {
            "bidirectional"
        } else {
            "l2r-only"
        };
        println!(
            "[ruhi_reranker] 已就緒: socket={}, backend={}, mode={}, vocab={}, idle_timeout={}s",
            sock_path.display(),
            backend.backend_label(),
            mode_str,
            backend.cpu_l2r.cfg.vocab_size,
            if once { 0 } else { idle_timeout_secs }
        );

        let last_activity = Arc::new(AtomicU64::new(epoch_secs()));
        let shutdown_flag = Arc::new(AtomicBool::new(false));
        let stop_watchdog = Arc::new(AtomicBool::new(false));

        let watchdog_handle = if !once && idle_timeout_secs > 0 {
            let last_act_w = Arc::clone(&last_activity);
            let shutdown_w = Arc::clone(&shutdown_flag);
            let stop_w = Arc::clone(&stop_watchdog);
            let sock_w = sock_path.clone();
            Some(std::thread::spawn(move || {
                let poll_secs = idle_timeout_secs.min(15).max(1);
                while !stop_w.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_secs(poll_secs));
                    if stop_w.load(Ordering::Relaxed) {
                        break;
                    }
                    let elapsed = epoch_secs().saturating_sub(last_act_w.load(Ordering::Relaxed));
                    if elapsed >= idle_timeout_secs {
                        shutdown_w.store(true, Ordering::SeqCst);
                        let _ = UnixStream::connect(&sock_w);
                        break;
                    }
                }
            }))
        } else {
            None
        };

        for conn in listener.incoming() {
            if shutdown_flag.load(Ordering::SeqCst) {
                println!(
                    "[ruhi_reranker] 閒置逾時 ({}s)，自動安全退場。",
                    idle_timeout_secs
                );
                break;
            }
            let Ok(mut stream) = conn else {
                continue;
            };
            last_activity.store(epoch_secs(), Ordering::Relaxed);
            let _ = stream.set_read_timeout(Some(Duration::from_millis(1000)));
            let _ = stream.set_write_timeout(Some(Duration::from_millis(1000)));

            let mut len_buf = [0u8; 4];
            if stream.read_exact(&mut len_buf).is_ok() {
                let plen = u32::from_le_bytes(len_buf) as usize;
                if plen > 0 && plen <= MAX_IPC_FRAME_BYTES {
                    let mut payload = vec![0u8; plen];
                    if stream.read_exact(&mut payload).is_ok() {
                        if let Some(resp) = handle_ipc_payload(backend, &payload) {
                            let _ = stream.write_all(&resp);
                            let _ = stream.flush();
                        }
                    }
                }
            }
            last_activity.store(epoch_secs(), Ordering::Relaxed);
            if once {
                break;
            }
        }

        stop_watchdog.store(true, Ordering::Relaxed);
        if let Some(handle) = watchdog_handle {
            let _ = handle.join();
        }
        Ok(())
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut model_path: Option<PathBuf> = None;
    let mut model_r2l_path: Option<PathBuf> = None;
    let mut bisem_path: Option<PathBuf> = None;
    let mut no_bisem = false;
    // BiSem-70M v3 Stage 3.5 最佳融合換算：ruhi-core 端再乘上 neural_lambda (4.5..5.0)，
    // 故 0.08 × 5.0 = 0.40（dev_nbest_v2.jsonl: 755 → 733 錯字, -22, 1.6342%, 五類全面勝出）。
    let mut bisem_weight: f32 = 0.08;
    let mut factors_path: Option<PathBuf> = None;
    let mut factors_r2l_path: Option<PathBuf> = None;
    let mut no_r2l = false;
    let mut pipe_name = DEFAULT_PIPE_NAME.to_string();
    let mut threads: Option<usize> = None;
    let mut max_trie_nodes_override: Option<usize> = None;
    let mut idle_timeout_secs: u64 = 1800;
    let mut backend_pref = BackendPref::Auto;
    let mut verify_gpu = false;
    let mut do_bench = false;
    let mut do_once = false;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--model" if i + 1 < args.len() => {
                model_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--model-r2l" if i + 1 < args.len() => {
                model_r2l_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--bisem" if i + 1 < args.len() => {
                bisem_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--no-bisem" => {
                no_bisem = true;
                i += 1;
            }
            "--bisem-weight" if i + 1 < args.len() => {
                if let Ok(w) = args[i + 1].parse::<f32>() {
                    bisem_weight = w.clamp(0.0, 2.0);
                }
                i += 2;
            }
            "--factors" if i + 1 < args.len() => {
                factors_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--factors-r2l" if i + 1 < args.len() => {
                factors_r2l_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--no-r2l" => {
                no_r2l = true;
                i += 1;
            }
            "--pipe" if i + 1 < args.len() => {
                pipe_name = args[i + 1].clone();
                i += 2;
            }
            "--threads" if i + 1 < args.len() => {
                threads = args[i + 1].parse::<usize>().ok();
                i += 2;
            }
            "--max-trie-nodes" if i + 1 < args.len() => {
                max_trie_nodes_override = args[i + 1].parse::<usize>().ok();
                i += 2;
            }
            "--idle-timeout" if i + 1 < args.len() => {
                if let Ok(v) = args[i + 1].parse::<u64>() {
                    idle_timeout_secs = v;
                }
                i += 2;
            }
            "--backend" if i + 1 < args.len() => {
                backend_pref = BackendPref::from_str(&args[i + 1]);
                i += 2;
            }
            "--verify-gpu" => {
                verify_gpu = true;
                i += 1;
            }
            "--bench" => {
                do_bench = true;
                i += 1;
            }
            "--once" => {
                do_once = true;
                i += 1;
            }
            _ => {
                i += 1;
            }
        }
    }

    let resolved_model = model_path.or_else(resolve_default_model_path).unwrap_or_else(|| {
        eprintln!("[錯誤] 找不到 rlnm_zh_tw.bin，請透過 --model <path> 指定模型路徑。");
        std::process::exit(1);
    });

    let t0 = Instant::now();
    let model = Arc::new(RlnmModel::open(Path::new(&resolved_model)).unwrap_or_else(|e| {
        eprintln!("[錯誤] 無法載入 RLNM0001/GLMH0001 模型 {}: {}", resolved_model.display(), e);
        std::process::exit(1);
    }));
    println!(
        "[ruhi_reranker] 載入模型 {} ({:.2} MB) 耗時 {:.2} ms",
        resolved_model.display(),
        std::fs::metadata(&resolved_model).map(|m| m.len() as f64 / (1024.0 * 1024.0)).unwrap_or(0.0),
        t0.elapsed().as_secs_f64() * 1000.0
    );

    let resolved_r2l = if no_r2l {
        None
    } else {
        model_r2l_path.or_else(|| resolve_sibling_r2l_model_path(&resolved_model))
    };
    let r2l_model = resolved_r2l.as_ref().map(|r2l_p| {
        let tr = Instant::now();
        let m = Arc::new(RlnmModel::open(r2l_p).unwrap_or_else(|e| {
            eprintln!("[錯誤] 無法載入 R2L 模型 {}: {}", r2l_p.display(), e);
            std::process::exit(1);
        }));
        println!(
            "[ruhi_reranker] 載入 R2L 伴隨模型 {} ({:.2} MB) 耗時 {:.2} ms",
            r2l_p.display(),
            std::fs::metadata(r2l_p).map(|md| md.len() as f64 / (1024.0 * 1024.0)).unwrap_or(0.0),
            tr.elapsed().as_secs_f64() * 1000.0
        );
        m
    });

    let default_threads = std::thread::available_parallelism()
        .map(|n| (n.get() / 2).clamp(2, 8))
        .unwrap_or(4);
    let total_workers = threads.unwrap_or(default_threads).max(1);
    let pool = RlnmThreadPool::new(total_workers);

    let l2r_factors = factors_path.as_ref().map(|fp| {
        let pack = Arc::new(RlnmNeuralFactorPack::open_any(fp).unwrap_or_else(|e| {
            eprintln!("[錯誤] 無法載入層構式因子包 {}: {}", fp.display(), e);
            std::process::exit(1);
        }));
        println!(
            "[ruhi_reranker] 載入 L2R 層構式因子 {}: {:?}",
            fp.display(),
            pack.factor_ids()
        );
        pack
    });
    let r2l_factors = if no_r2l || r2l_model.is_none() {
        None
    } else {
        factors_r2l_path
            .clone()
            .or_else(|| factors_path.as_deref().and_then(resolve_sibling_r2l_factors_path))
            .map(|rfp| {
                let pack = Arc::new(RlnmNeuralFactorPack::open_any(&rfp).unwrap_or_else(|e| {
                    eprintln!("[錯誤] 無法載入 R2L 層構式因子包 {}: {}", rfp.display(), e);
                    std::process::exit(1);
                }));
                println!(
                    "[ruhi_reranker] 載入 R2L 層構式因子 {}: {:?}",
                    rfp.display(),
                    pack.factor_ids()
                );
                pack
            })
    };

    let resolved_bisem = if no_bisem {
        None
    } else {
        bisem_path.or_else(|| resolve_sibling_bisem_model_path(&resolved_model))
    };
    let bisem_model = resolved_bisem.as_ref().map(|bp| {
        let tb = Instant::now();
        let m = Arc::new(GlmbModel::open(bp).unwrap_or_else(|e| {
            eprintln!("[錯誤] 無法載入 BiSem GLMB0001 模型 {}: {}", bp.display(), e);
            std::process::exit(1);
        }));
        println!(
            "[ruhi_reranker] 載入語意分析師 {} ({:.2} MB, weight={:.3}) 耗時 {:.2} ms",
            bp.display(),
            std::fs::metadata(bp).map(|md| md.len() as f64 / (1024.0 * 1024.0)).unwrap_or(0.0),
            bisem_weight,
            tb.elapsed().as_secs_f64() * 1000.0
        );
        m
    });

    let mut backend = ActiveBackend::new(
        model,
        r2l_model,
        bisem_model,
        bisem_weight,
        pool,
        l2r_factors,
        r2l_factors,
        backend_pref,
    );

    if do_bench {
        run_benchmark(&mut backend, max_trie_nodes_override, verify_gpu);
        return;
    }

    #[cfg(target_os = "windows")]
    if let Err(e) = win_server::serve_pipe(
        &pipe_name,
        &mut backend,
        do_once,
        idle_timeout_secs,
    ) {
        eprintln!("[錯誤] Named Pipe 服務失敗: {}", e);
        std::process::exit(1);
    }

    #[cfg(all(unix, not(target_os = "android")))]
    if let Err(e) = unix_server::serve_unix_socket(
        &pipe_name,
        &mut backend,
        do_once,
        idle_timeout_secs,
    ) {
        eprintln!("[錯誤] Unix Socket 服務失敗: {}", e);
        std::process::exit(1);
    }

    #[cfg(all(not(target_os = "windows"), any(not(unix), target_os = "android")))]
    {
        let _ = (&mut backend, pipe_name, do_once, idle_timeout_secs);
        eprintln!("[提示] 目前 IPC 守護服務僅支援 Windows / Linux / macOS；可使用 --bench 執行本機推論測試。");
    }
}
