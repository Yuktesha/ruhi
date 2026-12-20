// SPDX-License-Identifier: Apache-2.0
// ruhi-core/src/router/glmb.rs — 純 Rust GLMB0001 唯讀記憶體映射雙向語意分析師引擎
//
// 對應 scripts/train_bisem_analyst.py::write_glmb0001 二進位契約：
// - 支援 Q8PerRow (0) 與 Q4KBlock32 (1) 兩種量化格式與 FNV-1a 64-bit 完整校驗；
// - 全雙向 RoPE + RMSNorm + SwiGLU Transformer Encoder；
// - 提供 Critic 頭（句級同音合理度評分）與 SpanPOS 頭（[SPAN] 槽位 6 粗詞性 + 10 語素本體推斷）。

use std::collections::HashMap;
use std::io;
use std::path::Path;

use crate::mmap_io::{read_f32_le, read_u32_le, read_u64_le, slice_checked, ReadOnlyMmap};

use super::glmh::{
    dequantize_row_q4_k_into, dot_q4_k_f32, GlmhQuantKind, Q4K_BLOCK_SIZE, Q4K_PACKED_BYTES,
};
use super::rlnm::{
    align8, detect_avx2_fma, dot_i8_f32_dispatch, fnv1a_64, QuantMatrixSlice, BOS_ID, EOS_ID,
    UNK_ID,
};

pub const GLMB_MAGIC: &[u8; 8] = b"GLMB0001";
pub const GLMB_VERSION: u32 = 1;
pub const GLMB_HEADER_BYTES: usize = 128;

/// `[SPAN]` 槽位之 6 大粗詞性與 10 位元語素本體推論結果。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProbeSlotPosResult {
    /// 6 大粗詞性機率：`[NOUN_INANIMATE, NOUN_HUMAN, NOUN_ANIMAL, VERB, ADJ_STATIVE, ADV_FUNC]`
    pub pos_probs: [f32; 6],
    /// 10 位元語素本體角色機率（對應 `morpheme_ontology.json` 對齊角色）
    pub role_probs: [f32; 10],
    /// 最高機率粗詞性索引（0..6）
    pub top_pos: u8,
}

#[derive(Debug, Clone, Copy)]
pub struct GlmbConfig {
    pub vocab_size: usize,
    pub d_model: usize,
    pub n_layers: usize,
    pub n_heads: usize,
    pub head_dim: usize,
    pub d_ff: usize,
    pub max_seq_len: usize,
    pub head_hidden: usize,
    pub num_pos: usize,
    pub num_roles: usize,
    pub flags: u32,
    pub rope_theta: f32,
    pub rms_eps: f32,
    pub quant_kind: GlmhQuantKind,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct GlmbHeadOffsets {
    pub(crate) off_critic_w1: usize,
    pub(crate) off_critic_b1: usize,
    pub(crate) off_critic_w2: usize,
    pub(crate) off_critic_b2: usize,
    pub(crate) off_span_w1: usize,
    pub(crate) off_span_b1: usize,
    pub(crate) off_span_w2: usize,
    pub(crate) off_span_b2: usize,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct GlmbLayerOffsets {
    pub(crate) off_attn_norm: usize,
    pub(crate) off_ffn_norm: usize,
    pub(crate) wq: QuantMatrixSlice,
    pub(crate) wk: QuantMatrixSlice,
    pub(crate) wv: QuantMatrixSlice,
    pub(crate) wo: QuantMatrixSlice,
    pub(crate) w_gate: QuantMatrixSlice,
    pub(crate) w_up: QuantMatrixSlice,
    pub(crate) w_down: QuantMatrixSlice,
}

#[inline]
fn invalid_data(msg: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}

#[inline]
fn read_quant_slice(
    buf: &[u8],
    cur: &mut usize,
    rows: usize,
    cols: usize,
    qkind: GlmhQuantKind,
) -> io::Result<QuantMatrixSlice> {
    let off_q = *cur;
    let q_bytes = match qkind {
        GlmhQuantKind::Q8PerRow => rows.checked_mul(cols),
        GlmhQuantKind::Q4KBlock32 => {
            let nb = (cols + Q4K_BLOCK_SIZE - 1) / Q4K_BLOCK_SIZE;
            rows.checked_mul(nb).and_then(|v| v.checked_mul(Q4K_PACKED_BYTES))
        }
    }
    .ok_or_else(|| invalid_data("GLMB0001 matrix q size overflow"))?;
    slice_checked(buf, off_q, q_bytes).ok_or_else(|| invalid_data("GLMB0001 matrix q OOB"))?;
    *cur = off_q + align8(q_bytes);

    let off_s = *cur;
    let s_floats = match qkind {
        GlmhQuantKind::Q8PerRow => Some(rows),
        GlmhQuantKind::Q4KBlock32 => {
            let nb = (cols + Q4K_BLOCK_SIZE - 1) / Q4K_BLOCK_SIZE;
            rows.checked_mul(nb)
        }
    }
    .ok_or_else(|| invalid_data("GLMB0001 matrix scale size overflow"))?;
    let s_bytes = s_floats
        .checked_mul(4)
        .ok_or_else(|| invalid_data("GLMB0001 matrix scale bytes overflow"))?;
    slice_checked(buf, off_s, s_bytes).ok_or_else(|| invalid_data("GLMB0001 matrix s OOB"))?;
    *cur = off_s + align8(s_bytes);

    Ok(QuantMatrixSlice {
        off_q,
        off_s,
        rows,
        cols,
    })
}

#[inline]
fn read_f32_offset(buf: &[u8], cur: &mut usize, count: usize) -> io::Result<usize> {
    let off = *cur;
    let bytes = count
        .checked_mul(4)
        .ok_or_else(|| invalid_data("GLMB0001 f32 size overflow"))?;
    slice_checked(buf, off, bytes).ok_or_else(|| invalid_data("GLMB0001 f32 slice OOB"))?;
    *cur = off + align8(bytes);
    Ok(off)
}

pub struct GlmbModel {
    mmap: ReadOnlyMmap,
    pub cfg: GlmbConfig,
    pub vocab: Vec<String>,
    char_to_id: HashMap<char, u32>,
    pub bos_id: u32,
    pub eos_id: u32,
    pub unk_id: u32,
    pub span_id: u32,
    pub mask_id: u32,
    tok_emb: QuantMatrixSlice,
    off_norm_final: usize,
    heads: GlmbHeadOffsets,
    layers: Vec<GlmbLayerOffsets>,
    rope_cos: Vec<f32>,
    rope_sin: Vec<f32>,
    has_avx2_fma: bool,
}

impl std::fmt::Debug for GlmbModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GlmbModel")
            .field("cfg", &self.cfg)
            .field("mapped_bytes", &self.mmap.len())
            .field("has_avx2_fma", &self.has_avx2_fma)
            .finish()
    }
}

impl GlmbModel {
    pub fn open(path: &Path) -> io::Result<Self> {
        let mmap = ReadOnlyMmap::open(path)?;
        let buf = mmap.as_slice();
        if buf.len() < GLMB_HEADER_BYTES {
            return Err(invalid_data("GLMB0001 header truncated"));
        }
        if &buf[0..8] != GLMB_MAGIC {
            return Err(invalid_data("invalid GLMB0001 magic"));
        }
        let ver = read_u32_le(buf, 8).ok_or_else(|| invalid_data("header truncated"))?;
        if ver != GLMB_VERSION {
            return Err(invalid_data("unsupported GLMB0001 version"));
        }
        let qkind_raw = read_u32_le(buf, 12).ok_or_else(|| invalid_data("header truncated"))?;
        let quant_kind = GlmhQuantKind::from_u32(qkind_raw)
            .ok_or_else(|| invalid_data("unsupported GLMB0001 quant_kind"))?;
        let vocab_size = read_u32_le(buf, 16).ok_or_else(|| invalid_data("header truncated"))? as usize;
        let d_model = read_u32_le(buf, 20).ok_or_else(|| invalid_data("header truncated"))? as usize;
        let n_layers = read_u32_le(buf, 24).ok_or_else(|| invalid_data("header truncated"))? as usize;
        let n_heads = read_u32_le(buf, 28).ok_or_else(|| invalid_data("header truncated"))? as usize;
        let d_ff = read_u32_le(buf, 32).ok_or_else(|| invalid_data("header truncated"))? as usize;
        let max_seq_len = read_u32_le(buf, 36).ok_or_else(|| invalid_data("header truncated"))? as usize;
        let head_hidden = read_u32_le(buf, 40).ok_or_else(|| invalid_data("header truncated"))? as usize;
        let num_pos = read_u32_le(buf, 44).ok_or_else(|| invalid_data("header truncated"))? as usize;
        let num_roles = read_u32_le(buf, 48).ok_or_else(|| invalid_data("header truncated"))? as usize;
        let flags = read_u32_le(buf, 52).ok_or_else(|| invalid_data("header truncated"))?;
        let rope_theta = read_f32_le(buf, 56).ok_or_else(|| invalid_data("header truncated"))?;
        let rms_eps = read_f32_le(buf, 60).ok_or_else(|| invalid_data("header truncated"))?;

        if vocab_size < 6
            || d_model == 0
            || n_layers == 0
            || n_heads == 0
            || d_ff == 0
            || max_seq_len == 0
            || head_hidden == 0
            || num_pos != 6
            || num_roles != 10
        {
            return Err(invalid_data("invalid GLMB0001 model dimensions"));
        }
        if d_model % n_heads != 0 {
            return Err(invalid_data("d_model must be divisible by n_heads"));
        }
        let head_dim = d_model / n_heads;
        if head_dim % 2 != 0 {
            return Err(invalid_data("head_dim must be even for RoPE"));
        }

        let off_vm = read_u64_le(buf, 64).ok_or_else(|| invalid_data("header truncated"))? as usize;
        let off_vs = read_u64_le(buf, 72).ok_or_else(|| invalid_data("header truncated"))? as usize;
        let off_tok_q = read_u64_le(buf, 80).ok_or_else(|| invalid_data("header truncated"))? as usize;
        let off_heads = read_u64_le(buf, 88).ok_or_else(|| invalid_data("header truncated"))? as usize;
        let off_tok_s = read_u64_le(buf, 96).ok_or_else(|| invalid_data("header truncated"))? as usize;
        let off_norm_final = read_u64_le(buf, 104).ok_or_else(|| invalid_data("header truncated"))? as usize;
        let off_layers = read_u64_le(buf, 112).ok_or_else(|| invalid_data("header truncated"))? as usize;
        let payload_hash = read_u64_le(buf, 120).ok_or_else(|| invalid_data("header truncated"))?;

        for off in [off_vm, off_vs, off_tok_q, off_tok_s, off_norm_final, off_heads, off_layers] {
            if off % 8 != 0 || off < GLMB_HEADER_BYTES || off >= buf.len() {
                return Err(invalid_data("GLMB0001 invalid or unaligned section offset"));
            }
        }
        if fnv1a_64(&buf[GLMB_HEADER_BYTES..]) != payload_hash {
            return Err(invalid_data("GLMB0001 payload FNV-1a checksum mismatch"));
        }

        if slice_checked(buf, off_vm, vocab_size * 8).is_none() {
            return Err(invalid_data("GLMB0001 vocab meta OOB"));
        }
        let mut vocab = Vec::with_capacity(vocab_size);
        let mut char_to_id = HashMap::with_capacity(vocab_size);
        let mut bos_id = BOS_ID;
        let mut eos_id = EOS_ID;
        let mut unk_id = UNK_ID;
        let mut span_id = (vocab_size - 2) as u32;
        let mut mask_id = (vocab_size - 1) as u32;
        for idx in 0..vocab_size {
            let s_off = read_u32_le(buf, off_vm + idx * 8).unwrap() as usize;
            let s_len = read_u32_le(buf, off_vm + idx * 8 + 4).unwrap() as usize;
            let raw_tok = slice_checked(buf, off_vs + s_off, s_len)
                .ok_or_else(|| invalid_data("GLMB0001 vocab string OOB"))?;
            let tok = std::str::from_utf8(raw_tok)
                .map_err(|_| invalid_data("GLMB0001 invalid UTF-8 vocab token"))?
                .to_string();
            match tok.as_str() {
                "<bos>" => bos_id = idx as u32,
                "<eos>" => eos_id = idx as u32,
                "<unk>" => unk_id = idx as u32,
                "[SPAN]" => span_id = idx as u32,
                "[MASK]" => mask_id = idx as u32,
                _ if idx >= 4 => {
                    let mut cs = tok.chars();
                    if let (Some(ch), None) = (cs.next(), cs.next()) {
                        char_to_id.insert(ch, idx as u32);
                    }
                }
                _ => {}
            }
            vocab.push(tok);
        }

        let mut tok_cur = off_tok_q;
        let tok_emb = read_quant_slice(buf, &mut tok_cur, vocab_size, d_model, quant_kind)?;
        if tok_emb.off_s != off_tok_s {
            return Err(invalid_data("GLMB0001 tok_s offset mismatch"));
        }
        slice_checked(buf, off_norm_final, d_model * 4)
            .ok_or_else(|| invalid_data("GLMB0001 norm_final OOB"))?;

        let mut hcur = off_heads;
        let off_critic_w1 = read_f32_offset(buf, &mut hcur, head_hidden * d_model)?;
        let off_critic_b1 = read_f32_offset(buf, &mut hcur, head_hidden)?;
        let off_critic_w2 = read_f32_offset(buf, &mut hcur, head_hidden)?;
        let off_critic_b2 = read_f32_offset(buf, &mut hcur, 1)?;
        let off_span_w1 = read_f32_offset(buf, &mut hcur, head_hidden * d_model)?;
        let off_span_b1 = read_f32_offset(buf, &mut hcur, head_hidden)?;
        let off_span_w2 = read_f32_offset(buf, &mut hcur, (num_pos + num_roles) * head_hidden)?;
        let off_span_b2 = read_f32_offset(buf, &mut hcur, num_pos + num_roles)?;
        let heads = GlmbHeadOffsets {
            off_critic_w1,
            off_critic_b1,
            off_critic_w2,
            off_critic_b2,
            off_span_w1,
            off_span_b1,
            off_span_w2,
            off_span_b2,
        };

        let mut lcur = off_layers;
        let mut layers = Vec::with_capacity(n_layers);
        for _ in 0..n_layers {
            let off_attn_norm = read_f32_offset(buf, &mut lcur, d_model)?;
            let off_ffn_norm = read_f32_offset(buf, &mut lcur, d_model)?;
            let wq = read_quant_slice(buf, &mut lcur, d_model, d_model, quant_kind)?;
            let wk = read_quant_slice(buf, &mut lcur, d_model, d_model, quant_kind)?;
            let wv = read_quant_slice(buf, &mut lcur, d_model, d_model, quant_kind)?;
            let wo = read_quant_slice(buf, &mut lcur, d_model, d_model, quant_kind)?;
            let w_gate = read_quant_slice(buf, &mut lcur, d_ff, d_model, quant_kind)?;
            let w_up = read_quant_slice(buf, &mut lcur, d_ff, d_model, quant_kind)?;
            let w_down = read_quant_slice(buf, &mut lcur, d_model, d_ff, quant_kind)?;
            layers.push(GlmbLayerOffsets {
                off_attn_norm,
                off_ffn_norm,
                wq,
                wk,
                wv,
                wo,
                w_gate,
                w_up,
                w_down,
            });
        }

        // Precompute RoPE tables (matching train_bisem_analyst.py)
        let half = head_dim / 2;
        let mut inv_freq = Vec::with_capacity(half);
        for k in 0..half {
            let exp = (2 * k) as f64 / head_dim as f64;
            inv_freq.push(1.0 / (rope_theta as f64).powf(exp));
        }
        let mut rope_cos = Vec::with_capacity(max_seq_len * half);
        let mut rope_sin = Vec::with_capacity(max_seq_len * half);
        for pos in 0..max_seq_len {
            let p = pos as f64;
            for &inv in &inv_freq {
                let th = p * inv;
                rope_cos.push(th.cos() as f32);
                rope_sin.push(th.sin() as f32);
            }
        }

        Ok(Self {
            mmap,
            cfg: GlmbConfig {
                vocab_size,
                d_model,
                n_layers,
                n_heads,
                head_dim,
                d_ff,
                max_seq_len,
                head_hidden,
                num_pos,
                num_roles,
                flags,
                rope_theta,
                rms_eps,
                quant_kind,
            },
            vocab,
            char_to_id,
            bos_id,
            eos_id,
            unk_id,
            span_id,
            mask_id,
            tok_emb,
            off_norm_final,
            heads,
            layers,
            rope_cos,
            rope_sin,
            has_avx2_fma: detect_avx2_fma(),
        })
    }

    #[cfg_attr(not(feature = "gpu-wgpu"), allow(dead_code))]
    #[inline]
    pub(crate) fn raw_bytes(&self) -> &[u8] {
        self.mmap.as_slice()
    }

    #[cfg_attr(not(feature = "gpu-wgpu"), allow(dead_code))]
    #[inline]
    pub(crate) fn tok_emb_slice(&self) -> QuantMatrixSlice {
        self.tok_emb
    }

    #[cfg_attr(not(feature = "gpu-wgpu"), allow(dead_code))]
    #[inline]
    pub(crate) fn off_norm_final(&self) -> usize {
        self.off_norm_final
    }

    #[allow(dead_code)]
    #[inline]
    pub(crate) fn head_offsets(&self) -> GlmbHeadOffsets {
        self.heads
    }

    #[cfg_attr(not(feature = "gpu-wgpu"), allow(dead_code))]
    #[inline]
    pub(crate) fn layer_offsets(&self) -> &[GlmbLayerOffsets] {
        &self.layers
    }

    #[cfg_attr(not(feature = "gpu-wgpu"), allow(dead_code))]
    #[inline]
    pub(crate) fn rope_tables(&self) -> (&[f32], &[f32]) {
        (&self.rope_cos, &self.rope_sin)
    }

    #[inline]
    pub(crate) fn q4k_matrix_slices(&self, mat: QuantMatrixSlice) -> (&[u8], &[f32]) {
        let nb = (mat.cols + Q4K_BLOCK_SIZE - 1) / Q4K_BLOCK_SIZE;
        let p_bytes = mat.rows * nb * Q4K_PACKED_BYTES;
        let s_floats = mat.rows * nb;
        let buf = self.mmap.as_slice();
        let p = &buf[mat.off_q..mat.off_q + p_bytes];
        let s = self.f32_slice(mat.off_s, s_floats);
        (p, s)
    }

    #[inline]
    fn f32_slice(&self, off: usize, count: usize) -> &[f32] {
        let ptr = self.mmap.as_slice()[off..off + count * 4].as_ptr() as *const f32;
        // SAFETY: 所有 f32 offset 均於 open() 驗證 8-byte 對齊及長度邊界；底層為唯讀 mmap。
        unsafe { std::slice::from_raw_parts(ptr, count) }
    }

    #[inline]
    fn i8_slice(&self, off: usize, count: usize) -> &[i8] {
        let ptr = self.mmap.as_slice()[off..off + count].as_ptr() as *const i8;
        // SAFETY: 於 open() 驗證長度邊界。
        unsafe { std::slice::from_raw_parts(ptr, count) }
    }

    #[inline]
    fn u8_slice(&self, off: usize, count: usize) -> &[u8] {
        &self.mmap.as_slice()[off..off + count]
    }

    #[inline]
    pub fn token_id_for_char(&self, ch: char) -> u32 {
        self.char_to_id.get(&ch).copied().unwrap_or(self.unk_id)
    }

    pub fn encode_chars(&self, text: &str, out: &mut Vec<u32>) {
        for ch in text.chars() {
            out.push(self.token_id_for_char(ch));
        }
    }

    /// 編碼含字面 `"[SPAN]"` 標記之文字，`"[SPAN]"` 直接對應至 `self.span_id`。
    pub fn encode_text_with_span(&self, text: &str, out: &mut Vec<u32>) {
        if !text.contains("[SPAN]") {
            self.encode_chars(text, out);
            return;
        }
        let mut first = true;
        for seg in text.split("[SPAN]") {
            if !first {
                out.push(self.span_id);
            }
            first = false;
            self.encode_chars(seg, out);
        }
    }

    /// 建構 `[BOS] + (trimmed prefix) + cand + [EOS]`，並回傳 `(tokens, cand_start, cand_end)`。
    pub fn build_critic_tokens(&self, prefix: &str, cand: &str) -> (Vec<u32>, usize, usize) {
        let max_inner = self.cfg.max_seq_len.saturating_sub(2);
        let mut cand_ids: Vec<u32> = Vec::with_capacity(cand.len());
        self.encode_text_with_span(cand, &mut cand_ids);
        let cand_len = cand_ids.len().min(max_inner);
        let cand_slice = &cand_ids[cand_ids.len() - cand_len..];

        let pref_budget = max_inner.saturating_sub(cand_len);
        let mut pref_ids: Vec<u32> = Vec::with_capacity(prefix.len());
        self.encode_text_with_span(prefix, &mut pref_ids);
        if pref_ids.len() > pref_budget {
            let keep_from = pref_ids.len() - pref_budget;
            pref_ids.drain(..keep_from);
        }

        let mut seq = Vec::with_capacity(2 + pref_ids.len() + cand_slice.len());
        seq.push(self.bos_id);
        let cand_start = seq.len() + pref_ids.len();
        seq.extend_from_slice(&pref_ids);
        seq.extend_from_slice(cand_slice);
        let cand_end = seq.len();
        seq.push(self.eos_id);
        (seq, cand_start, cand_end)
    }

    /// 建構 `[BOS] + prefix + left_ctx + [SPAN] + right_ctx + [EOS]`，並回傳 `(tokens, span_pos)`。
    pub fn build_probe_tokens(
        &self,
        prefix: &str,
        left_ctx: &str,
        right_ctx: &str,
    ) -> (Vec<u32>, usize) {
        let max_inner = self.cfg.max_seq_len.saturating_sub(2);
        let mut right_ids: Vec<u32> = right_ctx.chars().map(|c| self.token_id_for_char(c)).collect();
        let max_right = (max_inner / 2).max(1);
        if right_ids.len() > max_right {
            right_ids.truncate(max_right);
        }

        let left_budget = max_inner.saturating_sub(1 + right_ids.len());
        let mut left_all: Vec<u32> = Vec::with_capacity(prefix.len() + left_ctx.len());
        self.encode_chars(prefix, &mut left_all);
        self.encode_chars(left_ctx, &mut left_all);
        if left_all.len() > left_budget {
            let cut = left_all.len() - left_budget;
            left_all.drain(..cut);
        }

        let mut seq = Vec::with_capacity(3 + left_all.len() + right_ids.len());
        seq.push(self.bos_id);
        seq.extend_from_slice(&left_all);
        let span_pos = seq.len();
        seq.push(self.span_id);
        seq.extend_from_slice(&right_ids);
        seq.push(self.eos_id);
        (seq, span_pos)
    }

    fn dequant_tok(&self, tok: u32, out: &mut [f32]) {
        let d = self.cfg.d_model;
        let idx = (tok as usize).min(self.cfg.vocab_size - 1);
        match self.cfg.quant_kind {
            GlmhQuantKind::Q8PerRow => {
                let q = self.i8_slice(self.tok_emb.off_q, self.cfg.vocab_size * d);
                let s = self.f32_slice(self.tok_emb.off_s, self.cfg.vocab_size)[idx];
                let row = &q[idx * d..(idx + 1) * d];
                for j in 0..d {
                    out[j] = row[j] as f32 * s;
                }
            }
            GlmhQuantKind::Q4KBlock32 => {
                let (p_all, s_all) = self.q4k_matrix_slices(self.tok_emb);
                let nb = (d + Q4K_BLOCK_SIZE - 1) / Q4K_BLOCK_SIZE;
                let pb = nb * Q4K_PACKED_BYTES;
                dequantize_row_q4_k_into(
                    &p_all[idx * pb..(idx + 1) * pb],
                    &s_all[idx * nb..(idx + 1) * nb],
                    out,
                );
            }
        }
    }

    fn rmsnorm_into(&self, x: &[f32], gamma_off: usize, out: &mut [f32]) {
        let d = self.cfg.d_model;
        let gamma = self.f32_slice(gamma_off, d);
        let mut ss = 0.0f64;
        for &v in x {
            let vf = v as f64;
            ss += vf * vf;
        }
        let inv_rms = (1.0f64 / ((ss / d as f64) + self.cfg.rms_eps as f64).sqrt()) as f32;
        for i in 0..d {
            out[i] = x[i] * inv_rms * gamma[i];
        }
    }

    fn apply_rope(&self, vec: &mut [f32], pos: usize) {
        let half = self.cfg.head_dim / 2;
        let cos = &self.rope_cos[pos * half..(pos + 1) * half];
        let sin = &self.rope_sin[pos * half..(pos + 1) * half];
        for h in 0..self.cfg.n_heads {
            let base = h * self.cfg.head_dim;
            for k in 0..half {
                let i0 = base + 2 * k;
                let i1 = i0 + 1;
                let ze = vec[i0];
                let zo = vec[i1];
                let c = cos[k];
                let s = sin[k];
                vec[i0] = ze * c - zo * s;
                vec[i1] = ze * s + zo * c;
            }
        }
    }

    fn matvec(&self, mat: QuantMatrixSlice, x: &[f32], out: &mut [f32]) {
        let cols = mat.cols;
        match self.cfg.quant_kind {
            GlmhQuantKind::Q8PerRow => {
                let q_all = self.i8_slice(mat.off_q, mat.rows * cols);
                let scales = self.f32_slice(mat.off_s, mat.rows);
                for (r, dst) in out.iter_mut().enumerate() {
                    let q_row = &q_all[r * cols..(r + 1) * cols];
                    *dst = dot_i8_f32_dispatch(q_row, x, self.has_avx2_fma) * scales[r];
                }
            }
            GlmhQuantKind::Q4KBlock32 => {
                let nb = (cols + Q4K_BLOCK_SIZE - 1) / Q4K_BLOCK_SIZE;
                let rpb = nb * Q4K_PACKED_BYTES;
                let p_all = self.u8_slice(mat.off_q, mat.rows * rpb);
                let scales = self.f32_slice(mat.off_s, mat.rows * nb);
                for (r, dst) in out.iter_mut().enumerate() {
                    *dst = dot_q4_k_f32(
                        &p_all[r * rpb..(r + 1) * rpb],
                        &scales[r * nb..(r + 1) * nb],
                        x,
                    );
                }
            }
        }
    }

    /// 執行完整 8 層雙向 Encoder + `norm_final`，回傳展平 `[token_ids.len() * d_model]` 隱藏狀態。
    pub fn encode_hidden(&self, token_ids: &[u32]) -> Vec<f32> {
        let seq_len = token_ids.len().min(self.cfg.max_seq_len);
        let d = self.cfg.d_model;
        let f = self.cfg.d_ff;
        let n_heads = self.cfg.n_heads;
        let head_dim = self.cfg.head_dim;
        if seq_len == 0 {
            return Vec::new();
        }

        let mut x_all = vec![0.0f32; seq_len * d];
        for (t, &tok) in token_ids[..seq_len].iter().enumerate() {
            self.dequant_tok(tok, &mut x_all[t * d..(t + 1) * d]);
        }

        let mut h_norm = vec![0.0f32; seq_len * d];
        let mut q_all = vec![0.0f32; seq_len * d];
        let mut k_all = vec![0.0f32; seq_len * d];
        let mut v_all = vec![0.0f32; seq_len * d];
        let mut att_cat = vec![0.0f32; seq_len * d];
        let mut o_proj = vec![0.0f32; d];
        let mut gate = vec![0.0f32; f];
        let mut up = vec![0.0f32; f];
        let mut down = vec![0.0f32; d];
        let mut attn_scores = vec![0.0f32; seq_len];
        let attn_scale = 1.0f32 / (head_dim as f32).sqrt();

        for l in &self.layers {
            for t in 0..seq_len {
                self.rmsnorm_into(
                    &x_all[t * d..(t + 1) * d],
                    l.off_attn_norm,
                    &mut h_norm[t * d..(t + 1) * d],
                );
                let hn = &h_norm[t * d..(t + 1) * d];
                self.matvec(l.wq, hn, &mut q_all[t * d..(t + 1) * d]);
                self.matvec(l.wk, hn, &mut k_all[t * d..(t + 1) * d]);
                self.matvec(l.wv, hn, &mut v_all[t * d..(t + 1) * d]);
                self.apply_rope(&mut q_all[t * d..(t + 1) * d], t);
                self.apply_rope(&mut k_all[t * d..(t + 1) * d], t);
            }

            // Full bidirectional self-attention across 0..seq_len
            for t in 0..seq_len {
                for h in 0..n_heads {
                    let h_off = h * head_dim;
                    let q_vec = &q_all[t * d + h_off..t * d + h_off + head_dim];
                    let mut max_s = f32::NEG_INFINITY;
                    for s in 0..seq_len {
                        let k_vec = &k_all[s * d + h_off..s * d + h_off + head_dim];
                        let mut dot = 0.0f32;
                        for j in 0..head_dim {
                            dot += q_vec[j] * k_vec[j];
                        }
                        let sc = dot * attn_scale;
                        attn_scores[s] = sc;
                        if sc > max_s {
                            max_s = sc;
                        }
                    }
                    let mut sum_exp = 0.0f32;
                    for s in 0..seq_len {
                        let w = (attn_scores[s] - max_s).exp();
                        attn_scores[s] = w;
                        sum_exp += w;
                    }
                    let inv = 1.0f32 / sum_exp.max(1e-30);
                    let out_head = &mut att_cat[t * d + h_off..t * d + h_off + head_dim];
                    out_head.fill(0.0);
                    for s in 0..seq_len {
                        let w = attn_scores[s] * inv;
                        let v_vec = &v_all[s * d + h_off..s * d + h_off + head_dim];
                        for j in 0..head_dim {
                            out_head[j] += w * v_vec[j];
                        }
                    }
                }
                self.matvec(l.wo, &att_cat[t * d..(t + 1) * d], &mut o_proj);
                for j in 0..d {
                    x_all[t * d + j] += o_proj[j];
                }
            }

            // FFN (RMSNorm + SwiGLU + residual)
            for t in 0..seq_len {
                self.rmsnorm_into(&x_all[t * d..(t + 1) * d], l.off_ffn_norm, &mut h_norm[0..d]);
                self.matvec(l.w_gate, &h_norm[0..d], &mut gate);
                self.matvec(l.w_up, &h_norm[0..d], &mut up);
                for j in 0..f {
                    let g = gate[j];
                    let sig = 1.0f32 / (1.0f32 + (-g.clamp(-60.0, 60.0)).exp());
                    gate[j] = (g * sig) * up[j];
                }
                self.matvec(l.w_down, &gate, &mut down);
                for j in 0..d {
                    x_all[t * d + j] += down[j];
                }
            }
        }

        let mut out = vec![0.0f32; seq_len * d];
        for t in 0..seq_len {
            self.rmsnorm_into(
                &x_all[t * d..(t + 1) * d],
                self.off_norm_final,
                &mut out[t * d..(t + 1) * d],
            );
        }
        out
    }

    /// 對單一位置隱藏向量套用 Critic Head（`Linear -> SiLU -> Linear`）輸出純量分數。
    pub fn apply_critic_head_at(&self, h_row: &[f32]) -> f32 {
        let d = self.cfg.d_model;
        let hh = self.cfg.head_hidden;
        let w1 = self.f32_slice(self.heads.off_critic_w1, hh * d);
        let b1 = self.f32_slice(self.heads.off_critic_b1, hh);
        let w2 = self.f32_slice(self.heads.off_critic_w2, hh);
        let b2 = self.f32_slice(self.heads.off_critic_b2, 1)[0];

        let mut sum = b2;
        for r in 0..hh {
            let wr = &w1[r * d..(r + 1) * d];
            let mut acc = b1[r];
            for j in 0..d {
                acc += wr[j] * h_row[j];
            }
            let sig = 1.0f32 / (1.0f32 + (-acc.clamp(-60.0, 60.0)).exp());
            let act = acc * sig;
            sum += w2[r] * act;
        }
        sum
    }

    /// 對 `[SPAN]` 位置隱藏向量套用 SpanPOS Head（`Linear -> SiLU -> Linear`）輸出 6 詞性機率 ＋ 10 語素本體機率。
    pub fn apply_span_head_at(&self, h_row: &[f32]) -> ProbeSlotPosResult {
        let d = self.cfg.d_model;
        let hh = self.cfg.head_hidden;
        let n_out = self.cfg.num_pos + self.cfg.num_roles;
        let w1 = self.f32_slice(self.heads.off_span_w1, hh * d);
        let b1 = self.f32_slice(self.heads.off_span_b1, hh);
        let w2 = self.f32_slice(self.heads.off_span_w2, n_out * hh);
        let b2 = self.f32_slice(self.heads.off_span_b2, n_out);

        let mut hid = vec![0.0f32; hh];
        for r in 0..hh {
            let wr = &w1[r * d..(r + 1) * d];
            let mut acc = b1[r];
            for j in 0..d {
                acc += wr[j] * h_row[j];
            }
            let sig = 1.0f32 / (1.0f32 + (-acc.clamp(-60.0, 60.0)).exp());
            hid[r] = acc * sig;
        }

        let mut logits = [0.0f32; 16];
        for o in 0..16 {
            let wr = &w2[o * hh..(o + 1) * hh];
            let mut acc = b2[o];
            for r in 0..hh {
                acc += wr[r] * hid[r];
            }
            logits[o] = acc;
        }

        let mut max_p = f32::NEG_INFINITY;
        let mut top_pos = 0u8;
        for i in 0..6 {
            if logits[i] > max_p {
                max_p = logits[i];
                top_pos = i as u8;
            }
        }
        let mut pos_probs = [0.0f32; 6];
        let mut p_sum = 0.0f32;
        for i in 0..6 {
            let e = (logits[i] - max_p).exp();
            pos_probs[i] = e;
            p_sum += e;
        }
        let inv = 1.0f32 / p_sum.max(1e-30);
        for v in &mut pos_probs {
            *v *= inv;
        }

        let mut role_probs = [0.0f32; 10];
        for b in 0..10 {
            let lg = logits[6 + b].clamp(-60.0, 60.0);
            role_probs[b] = 1.0f32 / (1.0f32 + (-lg).exp());
        }

        ProbeSlotPosResult {
            pos_probs,
            role_probs,
            top_pos,
        }
    }

    pub fn score_critic(&self, prefix: &str, cand: &str) -> f32 {
        let (toks, c_start, c_end) = self.build_critic_tokens(prefix, cand);
        if c_end <= c_start {
            return 0.0;
        }
        let d = self.cfg.d_model;
        let h = self.encode_hidden(&toks);
        let mut sum = 0.0f32;
        for t in c_start..c_end {
            sum += self.apply_critic_head_at(&h[t * d..(t + 1) * d]);
        }
        sum
    }

    pub fn score_critic_batch(&self, prefix: &str, cands: &[&str]) -> Vec<f32> {
        cands.iter().map(|&c| self.score_critic(prefix, c)).collect()
    }

    pub fn probe_slot_pos(&self, prefix: &str, left_ctx: &str, right_ctx: &str) -> ProbeSlotPosResult {
        let (toks, span_pos) = self.build_probe_tokens(prefix, left_ctx, right_ctx);
        let d = self.cfg.d_model;
        let h = self.encode_hidden(&toks);
        self.apply_span_head_at(&h[span_pos * d..(span_pos + 1) * d])
    }
}

#[cfg(test)]
pub(crate) mod test_helpers {
    use super::*;
    use crate::router::glmh::quantize_row_q4_k;

    fn quantize_matrix_int8(mat: &[f32], rows: usize, cols: usize) -> (Vec<i8>, Vec<f32>) {
        let mut q = Vec::with_capacity(rows * cols);
        let mut s = Vec::with_capacity(rows);
        for r in 0..rows {
            let row = &mat[r * cols..(r + 1) * cols];
            let amax = row.iter().map(|v| v.abs()).fold(0.0f32, f32::max);
            let scale = if amax > 0.0 { amax / 127.0 } else { 1.0 };
            let inv = 1.0 / scale;
            s.push(scale);
            for &v in row {
                q.push((v * inv).round().clamp(-127.0, 127.0) as i8);
            }
        }
        (q, s)
    }

    fn quantize_matrix_q4_k_rows(mat: &[f32], rows: usize, cols: usize) -> (Vec<u8>, Vec<f32>) {
        let mut p_all = Vec::new();
        let mut s_all = Vec::new();
        for r in 0..rows {
            let (pr, sr) = quantize_row_q4_k(&mat[r * cols..(r + 1) * cols]);
            p_all.extend_from_slice(&pr);
            s_all.extend_from_slice(&sr);
        }
        (p_all, s_all)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn build_synthetic_glmb_bytes(
        qkind: GlmhQuantKind,
        d_model: usize,
        n_layers: usize,
        n_heads: usize,
        d_ff: usize,
        head_hidden: usize,
        seed: u64,
    ) -> Vec<u8> {
        let vocab: Vec<String> = vec![
            "<pad>", "<bos>", "<eos>", "<unk>", "把", "打", "開", "正", "在", "中", "非", "常",
            "[SPAN]", "[MASK]",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let vocab_size = vocab.len();
        let max_seq_len = 32usize;
        let num_pos = 6usize;
        let num_roles = 10usize;
        let rope_theta = 10000.0f32;
        let rms_eps = 1e-5f32;

        let mut rng_state = seed.max(1);
        let mut next_f32 = || -> f32 {
            rng_state ^= rng_state << 13;
            rng_state ^= rng_state >> 7;
            rng_state ^= rng_state << 17;
            let u = (rng_state & 0xFFFF) as f32 / 65535.0;
            (u - 0.5) * 0.16
        };

        let mut payload: Vec<u8> = Vec::new();
        let append_aligned = |payload: &mut Vec<u8>, raw: &[u8]| -> usize {
            let off = GLMB_HEADER_BYTES + payload.len();
            payload.extend_from_slice(raw);
            let pad = align8(raw.len()) - raw.len();
            payload.extend(std::iter::repeat_n(0u8, pad));
            off
        };
        let append_f32 = |payload: &mut Vec<u8>, vals: &[f32]| -> usize {
            let mut bytes = Vec::with_capacity(vals.len() * 4);
            for &v in vals {
                bytes.extend_from_slice(&v.to_le_bytes());
            }
            append_aligned(payload, &bytes)
        };
        let append_quant = |payload: &mut Vec<u8>, mat: &[f32], rows: usize, cols: usize| -> (usize, usize) {
            match qkind {
                GlmhQuantKind::Q8PerRow => {
                    let (q, s) = quantize_matrix_int8(mat, rows, cols);
                    let q_u8: Vec<u8> = q.into_iter().map(|v| v as u8).collect();
                    let off_q = append_aligned(payload, &q_u8);
                    let off_s = append_f32(payload, &s);
                    (off_q, off_s)
                }
                GlmhQuantKind::Q4KBlock32 => {
                    let (p, s) = quantize_matrix_q4_k_rows(mat, rows, cols);
                    let off_q = append_aligned(payload, &p);
                    let off_s = append_f32(payload, &s);
                    (off_q, off_s)
                }
            }
        };

        let mut vm = Vec::new();
        let mut vs = Vec::new();
        for tok in &vocab {
            let b = tok.as_bytes();
            vm.extend_from_slice(&(vs.len() as u32).to_le_bytes());
            vm.extend_from_slice(&(b.len() as u32).to_le_bytes());
            vs.extend_from_slice(b);
        }
        let off_vm = append_aligned(&mut payload, &vm);
        let off_vs = append_aligned(&mut payload, &vs);

        let tok_data: Vec<f32> = (0..vocab_size * d_model).map(|_| next_f32()).collect();
        let (off_tok_q, off_tok_s) = append_quant(&mut payload, &tok_data, vocab_size, d_model);
        let norm_final = vec![1.0f32; d_model];
        let off_norm_final = append_f32(&mut payload, &norm_final);

        let off_heads = GLMB_HEADER_BYTES + payload.len();
        let mut cw1: Vec<f32> = (0..head_hidden * d_model).map(|_| next_f32()).collect();
        let cb1 = vec![0.0f32; head_hidden];
        let cw2: Vec<f32> = (0..head_hidden).map(|_| next_f32()).collect();
        let cb2 = [0.0f32];
        let mut sw1: Vec<f32> = (0..head_hidden * d_model).map(|_| next_f32()).collect();
        let sb1 = vec![0.0f32; head_hidden];
        let sw2: Vec<f32> = (0..(num_pos + num_roles) * head_hidden).map(|_| next_f32()).collect();
        let sb2 = vec![0.0f32; num_pos + num_roles];
        for v in cw1.iter_mut().chain(sw1.iter_mut()) {
            *v *= 0.8;
        }
        for arr in [&cw1[..], &cb1[..], &cw2[..], &cb2[..], &sw1[..], &sb1[..], &sw2[..], &sb2[..]] {
            append_f32(&mut payload, arr);
        }

        let off_layers = GLMB_HEADER_BYTES + payload.len();
        for _ in 0..n_layers {
            append_f32(&mut payload, &vec![1.0f32; d_model]);
            append_f32(&mut payload, &vec![1.0f32; d_model]);
            for (r, c) in [
                (d_model, d_model),
                (d_model, d_model),
                (d_model, d_model),
                (d_model, d_model),
                (d_ff, d_model),
                (d_ff, d_model),
                (d_model, d_ff),
            ] {
                let mat: Vec<f32> = (0..r * c).map(|_| next_f32()).collect();
                append_quant(&mut payload, &mat, r, c);
            }
        }

        let phash = fnv1a_64(&payload);
        let mut hdr = vec![0u8; GLMB_HEADER_BYTES];
        hdr[0..8].copy_from_slice(GLMB_MAGIC);
        hdr[8..12].copy_from_slice(&GLMB_VERSION.to_le_bytes());
        hdr[12..16].copy_from_slice(&(qkind as u32).to_le_bytes());
        hdr[16..20].copy_from_slice(&(vocab_size as u32).to_le_bytes());
        hdr[20..24].copy_from_slice(&(d_model as u32).to_le_bytes());
        hdr[24..28].copy_from_slice(&(n_layers as u32).to_le_bytes());
        hdr[28..32].copy_from_slice(&(n_heads as u32).to_le_bytes());
        hdr[32..36].copy_from_slice(&(d_ff as u32).to_le_bytes());
        hdr[36..40].copy_from_slice(&(max_seq_len as u32).to_le_bytes());
        hdr[40..44].copy_from_slice(&(head_hidden as u32).to_le_bytes());
        hdr[44..48].copy_from_slice(&(num_pos as u32).to_le_bytes());
        hdr[48..52].copy_from_slice(&(num_roles as u32).to_le_bytes());
        hdr[52..56].copy_from_slice(&0u32.to_le_bytes());
        hdr[56..60].copy_from_slice(&rope_theta.to_le_bytes());
        hdr[60..64].copy_from_slice(&rms_eps.to_le_bytes());
        hdr[64..72].copy_from_slice(&(off_vm as u64).to_le_bytes());
        hdr[72..80].copy_from_slice(&(off_vs as u64).to_le_bytes());
        hdr[80..88].copy_from_slice(&(off_tok_q as u64).to_le_bytes());
        hdr[88..96].copy_from_slice(&(off_heads as u64).to_le_bytes());
        hdr[96..104].copy_from_slice(&(off_tok_s as u64).to_le_bytes());
        hdr[104..112].copy_from_slice(&(off_norm_final as u64).to_le_bytes());
        hdr[112..120].copy_from_slice(&(off_layers as u64).to_le_bytes());
        hdr[120..128].copy_from_slice(&phash.to_le_bytes());

        hdr.extend_from_slice(&payload);
        hdr
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use test_helpers::build_synthetic_glmb_bytes;

    #[test]
    fn test_glmb0001_synthetic_q8_and_q4k_roundtrip_and_checksum() {
        for qk in [GlmhQuantKind::Q8PerRow, GlmhQuantKind::Q4KBlock32] {
            let bytes = build_synthetic_glmb_bytes(qk, 64, 2, 4, 128, 32, 42);
            let tmp = std::env::temp_dir().join(format!(
                "test_glmb_{}_{:?}.glmb",
                std::process::id(),
                qk
            ));
            std::fs::write(&tmp, &bytes).unwrap();
            let model = GlmbModel::open(&tmp).unwrap();
            let sc = model.score_critic_batch("把", &["打開", "正打"]);
            assert_eq!(sc.len(), 2);
            assert!(sc[0].is_finite() && sc[1].is_finite());
            let pr = model.probe_slot_pos("", "把", "打開");
            assert!(pr.top_pos < 6);
            let psum: f32 = pr.pos_probs.iter().sum();
            assert!((psum - 1.0).abs() < 1e-4);
            assert!(pr.role_probs.iter().all(|&p| (0.0..=1.0).contains(&p)));
            drop(model);

            let mut corrupted = bytes;
            let last = corrupted.len() - 1;
            corrupted[last] ^= 0x5A;
            std::fs::write(&tmp, &corrupted).unwrap();
            assert!(GlmbModel::open(&tmp).is_err());
            let _ = std::fs::remove_file(&tmp);
        }
    }

    #[test]
    fn test_glmb0001_real_bisem70m_probe_and_critic_when_present() {
        let candidates = [
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../eval_reports/local/bisem_70m_mbr/bisem70m_mbr_q8.glmb"),
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../eval_reports/local/bisem_70m_mbr/bisem70m_mbr_q4k.glmb"),
        ];
        for p in &candidates {
            if !p.is_file() {
                continue;
            }
            let model = GlmbModel::open(p).unwrap();
            let r_noun = model.probe_slot_pos("", "把", "打開");
            assert_eq!(r_noun.top_pos, 0, "把 [SPAN] 打開 should classify as NOUN_INANIMATE (0), got {:?}", r_noun);
            let r_noun2 = model.probe_slot_pos("", "這個", "很好用");
            assert_eq!(r_noun2.top_pos, 0, "這個 [SPAN] 很好用 should classify as NOUN_INANIMATE (0), got {:?}", r_noun2);
            let mut sem_e = crate::router::user_sem_profile::UserSemEntry::new("奇光器", "ㄑㄧˊ ㄍㄨㄤ ㄑㄧˋ");
            sem_e.observe_probe_result(&r_noun, crate::router::user_sem_profile::compute_frame_hash("把", "打開"), 100);
            sem_e.observe_probe_result(&r_noun2, crate::router::user_sem_profile::compute_frame_hash("這個", "很好用"), 200);
            assert_eq!(sem_e.state, crate::router::user_sem_profile::ProfileState::Confirmed, "real BiSem-70M probes should confirm tool noun");
            let r_verb = model.probe_slot_pos("", "他正在", "這份文件");
            assert_eq!(r_verb.top_pos, 3, "他正在 [SPAN] 這份文件 should classify as VERB (3), got {:?}", r_verb);
            let s1 = model.score_critic("", "離RuhOS又更近了一步");
            let s2 = model.score_critic("", "離RuhOS又更進了一步");
            assert!(s1.is_finite() && s2.is_finite());
        }
    }

    #[test]
    fn test_glmb0001_build_critic_tokens_encodes_span_literal() {
        let bytes = build_synthetic_glmb_bytes(GlmhQuantKind::Q8PerRow, 64, 2, 4, 128, 32, 42);
        let tmp = std::env::temp_dir().join(format!(
            "ruhi_glmb_span_tok_{}.glmb",
            std::process::id()
        ));
        std::fs::write(&tmp, &bytes).unwrap();
        let model = GlmbModel::open(&tmp).unwrap();
        let _ = std::fs::remove_file(&tmp);

        let prefix = "這個印度男孩";
        let cand = "[SPAN]。";
        let (toks, c_start, c_end) = model.build_critic_tokens(prefix, cand);
        assert_eq!(toks[0], model.bos_id);
        assert_eq!(toks[toks.len() - 1], model.eos_id);
        assert_eq!(c_start, 1 + prefix.chars().count());
        assert_eq!(c_end, c_start + 2);
        assert_eq!(toks[c_start], model.span_id);
        assert_eq!(toks[c_start + 1], model.token_id_for_char('。'));
    }
}
