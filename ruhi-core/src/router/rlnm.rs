// SPDX-License-Identifier: Apache-2.0
// ruhi-core/src/router/rlnm.rs — 純 Rust RLNM0001 唯讀記憶體映射推論引擎與前綴樹共用 KV-Cache
//
// 依據 docs/RUHI_V1_NEURAL_RERANKER_SPEC.md 實作：
// - 零外部推論框架依賴，透過 ReadOnlyMmap 直接零拷貝映射 INT8 量化權重與字表；
// - x86_64 執行期偵測 AVX2 + FMA 以 4 路向量點積加速；
// - 前綴樹（Trie）共用 KV-Cache + 葉節點免算 lm_head，將 Top-16 候選重排計算量大幅壓縮。

use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};

use crate::mmap_io::{read_f32_le, read_u32_le, read_u64_le, slice_checked, ReadOnlyMmap};

use super::glmh::{
    dequantize_row_q4_k_into, dot_q4_k_f32, GlmfFactorPack, GlmhQuantKind, GLMF_MAGIC,
    GLMH_MAGIC, Q4K_BLOCK_SIZE, Q4K_PACKED_BYTES,
};

pub const RLNM_MAGIC: &[u8; 8] = b"RLNM0001";
pub const RLNM_VERSION: u32 = 1;
pub const RLNM_HEADER_BYTES: usize = 128;

pub const PAD_ID: u32 = 0;
pub const BOS_ID: u32 = 1;
pub const EOS_ID: u32 = 2;
pub const UNK_ID: u32 = 3;

#[inline]
pub(crate) fn detect_avx2_fma() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        std::arch::is_x86_feature_detected!("avx2")
            && std::arch::is_x86_feature_detected!("fma")
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        false
    }
}

#[inline]
pub(crate) fn dot_i8_f32_dispatch(q: &[i8], x: &[f32], has_avx2_fma: bool) -> f32 {
    #[cfg(target_arch = "x86_64")]
    if has_avx2_fma {
        // SAFETY: 呼叫端已於執行期驗證支援 AVX2 與 FMA 指令集，且函式內部完整處理任何尾數長度。
        return unsafe { dot_i8_f32_avx2_fma(q, x) };
    }
    #[cfg(target_arch = "aarch64")]
    {
        let _ = has_avx2_fma;
        // SAFETY: AArch64 固定內建 NEON (ASIMD) 指令集，且函式內部完整處理任何尾數長度。
        return unsafe { dot_i8_f32_neon(q, x) };
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        let _ = has_avx2_fma;
        dot_i8_f32_scalar(q, x)
    }
}

#[inline]
pub(crate) fn align8(n: usize) -> usize {
    (n + 7) & !7
}

#[inline]
pub(crate) fn read_f64_le(buf: &[u8], off: usize) -> Option<f64> {
    let s = slice_checked(buf, off, 8)?;
    Some(f64::from_le_bytes([
        s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
    ]))
}

pub(crate) fn fnv1a_64(data: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in data {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

#[inline]
fn invalid_data(msg: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}

#[derive(Debug, Clone, Copy)]
pub struct RlnmConfig {
    pub flags: u32,
    pub vocab_size: usize,
    pub d_model: usize,
    pub n_layers: usize,
    pub n_heads: usize,
    pub head_dim: usize,
    pub d_ff: usize,
    pub max_seq_len: usize,
    pub rope_theta: f64,
    pub corpus_fingerprint: u64,
    pub rms_eps: f32,
    pub quant_kind: GlmhQuantKind,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct QuantMatrixSlice {
    pub(crate) off_q: usize,
    pub(crate) off_s: usize,
    pub(crate) rows: usize,
    pub(crate) cols: usize,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct LayerOffsets {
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

pub struct RlnmModel {
    mmap: ReadOnlyMmap,
    pub cfg: RlnmConfig,
    pub vocab: Vec<String>,
    char_to_id: HashMap<char, u32>,
    tok_emb: QuantMatrixSlice,
    off_norm_final: usize,
    layers: Vec<LayerOffsets>,
    rope_cos: Vec<f32>,
    rope_sin: Vec<f32>,
    has_avx2_fma: bool,
    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    has_avx512f: bool,
}

impl std::fmt::Debug for RlnmModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RlnmModel")
            .field("cfg", &self.cfg)
            .field("mapped_bytes", &self.mmap.len())
            .field("has_avx2_fma", &self.has_avx2_fma)
            .finish()
    }
}

impl RlnmModel {
    pub fn open(path: &Path) -> io::Result<Self> {
        let mmap = ReadOnlyMmap::open(path)?;
        let buf = mmap.as_slice();
        if buf.len() < RLNM_HEADER_BYTES {
            return Err(invalid_data("RLNM0001 header truncated"));
        }
        if &buf[0..8] != RLNM_MAGIC && &buf[0..8] != GLMH_MAGIC {
            return Err(invalid_data("invalid RLNM0001/GLMH0001 magic"));
        }
        let version = read_u32_le(buf, 8).ok_or_else(|| invalid_data("header truncated"))?;
        if version != RLNM_VERSION {
            return Err(invalid_data("unsupported RLNM/GLMH version"));
        }
        let qkind_raw = read_u32_le(buf, 60).ok_or_else(|| invalid_data("header truncated"))?;
        let quant_kind = if &buf[0..8] == GLMH_MAGIC {
            GlmhQuantKind::from_u32(qkind_raw)
                .ok_or_else(|| invalid_data("unsupported GLMH0001 quant_kind"))?
        } else {
            if qkind_raw != 0 {
                return Err(invalid_data("invalid RLNM0001 reserved field"));
            }
            GlmhQuantKind::Q8PerRow
        };
        let flags = read_u32_le(buf, 12).ok_or_else(|| invalid_data("header truncated"))?;
        let vocab_size = read_u32_le(buf, 16).ok_or_else(|| invalid_data("header truncated"))? as usize;
        let d_model = read_u32_le(buf, 20).ok_or_else(|| invalid_data("header truncated"))? as usize;
        let n_layers = read_u32_le(buf, 24).ok_or_else(|| invalid_data("header truncated"))? as usize;
        let n_heads = read_u32_le(buf, 28).ok_or_else(|| invalid_data("header truncated"))? as usize;
        let d_ff = read_u32_le(buf, 32).ok_or_else(|| invalid_data("header truncated"))? as usize;
        let max_seq_len = read_u32_le(buf, 36).ok_or_else(|| invalid_data("header truncated"))? as usize;
        let rope_theta = read_f64_le(buf, 40).ok_or_else(|| invalid_data("header truncated"))?;
        let corpus_fingerprint = read_u64_le(buf, 48).ok_or_else(|| invalid_data("header truncated"))?;
        let rms_eps = read_f32_le(buf, 56).ok_or_else(|| invalid_data("header truncated"))?;

        if vocab_size < 4 || d_model == 0 || n_layers == 0 || n_heads == 0 || d_ff == 0 || max_seq_len == 0 {
            return Err(invalid_data("invalid RLNM0001 model dimensions"));
        }
        if d_model % n_heads != 0 {
            return Err(invalid_data("d_model must be divisible by n_heads"));
        }
        let head_dim = d_model / n_heads;
        if head_dim % 2 != 0 {
            return Err(invalid_data("head_dim must be even for RoPE"));
        }

        let off_vocab_meta = read_u64_le(buf, 64).ok_or_else(|| invalid_data("dir truncated"))? as usize;
        let off_vocab_strings = read_u64_le(buf, 72).ok_or_else(|| invalid_data("dir truncated"))? as usize;
        let off_tok_emb_q = read_u64_le(buf, 80).ok_or_else(|| invalid_data("dir truncated"))? as usize;
        let off_tok_emb_s = read_u64_le(buf, 88).ok_or_else(|| invalid_data("dir truncated"))? as usize;
        let off_norm_final = read_u64_le(buf, 96).ok_or_else(|| invalid_data("dir truncated"))? as usize;
        let off_layers = read_u64_le(buf, 104).ok_or_else(|| invalid_data("dir truncated"))? as usize;
        let total_bytes = read_u64_le(buf, 112).ok_or_else(|| invalid_data("dir truncated"))? as usize;
        let payload_hash = read_u64_le(buf, 120).ok_or_else(|| invalid_data("dir truncated"))?;

        if total_bytes != buf.len() {
            return Err(invalid_data("RLNM0001 file length mismatch"));
        }
        for off in [
            off_vocab_meta,
            off_vocab_strings,
            off_tok_emb_q,
            off_tok_emb_s,
            off_norm_final,
            off_layers,
        ] {
            if off % 8 != 0 || off < RLNM_HEADER_BYTES || off >= total_bytes {
                return Err(invalid_data("RLNM0001 invalid or unaligned section offset"));
            }
        }
        if fnv1a_64(&buf[RLNM_HEADER_BYTES..]) != payload_hash {
            return Err(invalid_data("RLNM0001 payload FNV-1a checksum mismatch"));
        }

        // 解析詞表
        if slice_checked(buf, off_vocab_meta, vocab_size * 8).is_none() {
            return Err(invalid_data("RLNM0001 vocab meta out of bounds"));
        }
        let mut vocab = Vec::with_capacity(vocab_size);
        let mut char_to_id = HashMap::with_capacity(vocab_size);
        for idx in 0..vocab_size {
            let s_off = read_u32_le(buf, off_vocab_meta + idx * 8).unwrap() as usize;
            let s_len = read_u32_le(buf, off_vocab_meta + idx * 8 + 4).unwrap() as usize;
            let raw_tok = slice_checked(buf, off_vocab_strings + s_off, s_len)
                .ok_or_else(|| invalid_data("RLNM0001 vocab string out of bounds"))?;
            let tok = std::str::from_utf8(raw_tok)
                .map_err(|_| invalid_data("RLNM0001 invalid UTF-8 vocab token"))?
                .to_string();
            if idx >= 4 {
                let mut cs = tok.chars();
                if let (Some(ch), None) = (cs.next(), cs.next()) {
                    char_to_id.insert(ch, idx as u32);
                }
            }
            vocab.push(tok);
        }

        // 校驗 tok_emb 與 norm_final
        let tok_emb = QuantMatrixSlice {
            off_q: off_tok_emb_q,
            off_s: off_tok_emb_s,
            rows: vocab_size,
            cols: d_model,
        };
        let (emb_q_bytes, emb_s_floats) = match quant_kind {
            GlmhQuantKind::Q8PerRow => (vocab_size * d_model, vocab_size),
            GlmhQuantKind::Q4KBlock32 => {
                let nb = (d_model + Q4K_BLOCK_SIZE - 1) / Q4K_BLOCK_SIZE;
                (vocab_size * nb * Q4K_PACKED_BYTES, vocab_size * nb)
            }
        };
        if slice_checked(buf, tok_emb.off_q, emb_q_bytes).is_none()
            || slice_checked(buf, tok_emb.off_s, emb_s_floats * 4).is_none()
            || slice_checked(buf, off_norm_final, d_model * 4).is_none()
        {
            return Err(invalid_data("RLNM0001 tok_emb/norm_final out of bounds"));
        }

        // 解析逐層權重偏移
        let mut layers = Vec::with_capacity(n_layers);
        let mut cursor = off_layers;

        let take_vec_f32 = |cur: &mut usize, len: usize| -> io::Result<usize> {
            let bytes = len.checked_mul(4).ok_or_else(|| invalid_data("overflow"))?;
            slice_checked(buf, *cur, bytes).ok_or_else(|| invalid_data("RLNM0001 vec out of bounds"))?;
            let start = *cur;
            *cur += align8(bytes);
            Ok(start)
        };
        let take_quant_mat = |cur: &mut usize, rows: usize, cols: usize| -> io::Result<QuantMatrixSlice> {
            let (q_bytes, s_floats) = match quant_kind {
                GlmhQuantKind::Q8PerRow => (
                    rows.checked_mul(cols).ok_or_else(|| invalid_data("overflow"))?,
                    rows,
                ),
                GlmhQuantKind::Q4KBlock32 => {
                    let nb = (cols + Q4K_BLOCK_SIZE - 1) / Q4K_BLOCK_SIZE;
                    (
                        rows.checked_mul(nb)
                            .and_then(|v| v.checked_mul(Q4K_PACKED_BYTES))
                            .ok_or_else(|| invalid_data("overflow"))?,
                        rows.checked_mul(nb).ok_or_else(|| invalid_data("overflow"))?,
                    )
                }
            };
            slice_checked(buf, *cur, q_bytes).ok_or_else(|| invalid_data("RLNM0001 mat q out of bounds"))?;
            let off_q = *cur;
            *cur += align8(q_bytes);
            let off_s = take_vec_f32(cur, s_floats)?;
            Ok(QuantMatrixSlice { off_q, off_s, rows, cols })
        };

        for _ in 0..n_layers {
            let off_attn_norm = take_vec_f32(&mut cursor, d_model)?;
            let off_ffn_norm = take_vec_f32(&mut cursor, d_model)?;
            let wq = take_quant_mat(&mut cursor, d_model, d_model)?;
            let wk = take_quant_mat(&mut cursor, d_model, d_model)?;
            let wv = take_quant_mat(&mut cursor, d_model, d_model)?;
            let wo = take_quant_mat(&mut cursor, d_model, d_model)?;
            let w_gate = take_quant_mat(&mut cursor, d_ff, d_model)?;
            let w_up = take_quant_mat(&mut cursor, d_ff, d_model)?;
            let w_down = take_quant_mat(&mut cursor, d_model, d_ff)?;
            layers.push(LayerOffsets {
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
        if cursor != total_bytes {
            return Err(invalid_data("RLNM0001 layer section length mismatch"));
        }

        // 預計算 RoPE cos/sin 表 [max_seq_len, head_dim / 2]
        let half = head_dim / 2;
        let mut inv_freq = Vec::with_capacity(half);
        for k in 0..half {
            let exp = (2.0 * k as f64) / (head_dim as f64);
            inv_freq.push(1.0 / rope_theta.powf(exp));
        }
        let mut rope_cos = Vec::with_capacity(max_seq_len * half);
        let mut rope_sin = Vec::with_capacity(max_seq_len * half);
        for pos in 0..max_seq_len {
            let p = pos as f64;
            for &inv in &inv_freq {
                let angle = p * inv;
                rope_cos.push(angle.cos() as f32);
                rope_sin.push(angle.sin() as f32);
            }
        }

        #[cfg(target_arch = "x86_64")]
        let (has_avx2_fma, has_avx512f) = (
            std::arch::is_x86_feature_detected!("avx2")
                && std::arch::is_x86_feature_detected!("fma"),
            std::arch::is_x86_feature_detected!("avx512f"),
        );
        #[cfg(not(target_arch = "x86_64"))]
        let (has_avx2_fma, has_avx512f) = (false, false);

        Ok(Self {
            mmap,
            cfg: RlnmConfig {
                flags,
                vocab_size,
                d_model,
                n_layers,
                n_heads,
                head_dim,
                d_ff,
                max_seq_len,
                rope_theta,
                corpus_fingerprint,
                rms_eps,
                quant_kind,
            },
            vocab,
            char_to_id,
            tok_emb,
            off_norm_final,
            layers,
            rope_cos,
            rope_sin,
            has_avx2_fma,
            has_avx512f,
        })
    }

    #[inline]
    pub fn token_id_for_char(&self, ch: char) -> u32 {
        self.char_to_id.get(&ch).copied().unwrap_or(UNK_ID)
    }

    pub fn encode_text(&self, text: &str, out: &mut Vec<u32>) {
        out.clear();
        for ch in text.chars() {
            out.push(self.token_id_for_char(ch));
        }
    }

    #[allow(dead_code)]
    #[inline]
    pub(crate) fn raw_bytes(&self) -> &[u8] {
        self.mmap.as_slice()
    }

    #[allow(dead_code)]
    #[inline]
    pub(crate) fn tok_emb_slice(&self) -> QuantMatrixSlice {
        self.tok_emb
    }

    #[allow(dead_code)]
    #[inline]
    pub(crate) fn off_norm_final(&self) -> usize {
        self.off_norm_final
    }

    #[allow(dead_code)]
    #[inline]
    pub(crate) fn layer_offsets(&self) -> &[LayerOffsets] {
        &self.layers
    }

    #[allow(dead_code)]
    #[inline]
    pub(crate) fn rope_tables(&self) -> (&[f32], &[f32]) {
        (&self.rope_cos, &self.rope_sin)
    }

    #[inline]
    fn f32_slice(&self, off: usize, len: usize) -> &[f32] {
        let buf = self.mmap.as_slice();
        // SAFETY: 所有偏移已於 open() 驗證 8-byte 對齊與位元組邊界，且 x86_64/Little-Endian 下 f32 對齊為 4 bytes。
        unsafe { std::slice::from_raw_parts(buf.as_ptr().add(off) as *const f32, len) }
    }

    #[inline]
    fn i8_slice(&self, off: usize, len: usize) -> &[i8] {
        let buf = self.mmap.as_slice();
        unsafe { std::slice::from_raw_parts(buf.as_ptr().add(off) as *const i8, len) }
    }

    #[inline]
    pub fn quant_kind(&self) -> GlmhQuantKind {
        self.cfg.quant_kind
    }

    #[inline]
    fn u8_slice(&self, off: usize, len: usize) -> &[u8] {
        let buf = self.mmap.as_slice();
        unsafe { std::slice::from_raw_parts(buf.as_ptr().add(off), len) }
    }

    #[allow(dead_code)]
    #[inline]
    pub(crate) fn q4k_matrix_slices(&self, mat: QuantMatrixSlice) -> (&[u8], &[f32]) {
        let n_blocks = (mat.cols + Q4K_BLOCK_SIZE - 1) / Q4K_BLOCK_SIZE;
        let q = self.u8_slice(mat.off_q, mat.rows * n_blocks * Q4K_PACKED_BYTES);
        let s = self.f32_slice(mat.off_s, mat.rows * n_blocks);
        (q, s)
    }

    #[inline]
    fn mat_row_i8(&self, mat: QuantMatrixSlice, row: usize) -> (&[i8], f32) {
        let q = self.i8_slice(mat.off_q + row * mat.cols, mat.cols);
        let s = self.f32_slice(mat.off_s, mat.rows)[row];
        (q, s)
    }

    #[inline]
    fn load_token_embedding(&self, token_id: u32, dst: &mut [f32]) {
        let row = (token_id as usize).min(self.cfg.vocab_size - 1);
        match self.cfg.quant_kind {
            GlmhQuantKind::Q8PerRow => {
                let (q, s) = self.mat_row_i8(self.tok_emb, row);
                for (d, &qv) in dst.iter_mut().zip(q.iter()) {
                    *d = (qv as f32) * s;
                }
            }
            GlmhQuantKind::Q4KBlock32 => {
                let n_blocks = (self.tok_emb.cols + Q4K_BLOCK_SIZE - 1) / Q4K_BLOCK_SIZE;
                let row_p_bytes = n_blocks * Q4K_PACKED_BYTES;
                let packed = self.u8_slice(self.tok_emb.off_q + row * row_p_bytes, row_p_bytes);
                let scales = self.f32_slice(self.tok_emb.off_s + row * n_blocks * 4, n_blocks);
                dequantize_row_q4_k_into(packed, scales, dst);
            }
        }
    }

    #[inline]
    fn rmsnorm(&self, x: &[f32], gamma_off: usize, out: &mut [f32]) {
        let d = self.cfg.d_model;
        let gamma = self.f32_slice(gamma_off, d);
        let mut ss = 0.0f32;
        for &v in x {
            ss += v * v;
        }
        let inv_rms = 1.0f32 / (ss / (d as f32) + self.cfg.rms_eps).sqrt();
        for i in 0..d {
            out[i] = x[i] * inv_rms * gamma[i];
        }
    }

    #[inline]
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

    #[inline]
    fn dot_i8_f32(&self, q: &[i8], x: &[f32]) -> f32 {
        dot_i8_f32_dispatch(q, x, self.has_avx2_fma)
    }

    fn matvec_range(&self, mat: QuantMatrixSlice, x: &[f32], row_start: usize, out_slice: &mut [f32]) {
        let cols = mat.cols;
        match self.cfg.quant_kind {
            GlmhQuantKind::Q8PerRow => {
                let q_all = self.i8_slice(mat.off_q, mat.rows * cols);
                let scales = self.f32_slice(mat.off_s, mat.rows);
                for (idx, dst) in out_slice.iter_mut().enumerate() {
                    let r = row_start + idx;
                    let q_row = &q_all[r * cols..(r + 1) * cols];
                    *dst = self.dot_i8_f32(q_row, x) * scales[r];
                }
            }
            GlmhQuantKind::Q4KBlock32 => {
                let n_blocks = (cols + Q4K_BLOCK_SIZE - 1) / Q4K_BLOCK_SIZE;
                let row_p_bytes = n_blocks * Q4K_PACKED_BYTES;
                let p_all = self.u8_slice(mat.off_q, mat.rows * row_p_bytes);
                let scales = self.f32_slice(mat.off_s, mat.rows * n_blocks);
                for (idx, dst) in out_slice.iter_mut().enumerate() {
                    let r = row_start + idx;
                    let p_row = &p_all[r * row_p_bytes..(r + 1) * row_p_bytes];
                    let s_row = &scales[r * n_blocks..(r + 1) * n_blocks];
                    *dst = dot_q4_k_f32(p_row, s_row, x);
                }
            }
        }
    }

    fn matvec(&self, mat: QuantMatrixSlice, x: &[f32], out: &mut [f32], pool: Option<&RlnmThreadPool>) {
        debug_assert_eq!(out.len(), mat.rows);
        if let Some(p) = pool {
            if p.num_workers() > 1 && mat.rows >= 512 {
                p.parallel_matvec(self, mat, x, out);
                return;
            }
        }
        self.matvec_range(mat, x, 0, out);
    }

    /// 針對單一位置 `pos` 推進 KV-Cache 並更新隱向量；僅在 `need_logits == true` 時計算最終 RMSNorm 與 `lm_head` 對數機率。
    pub fn step_token(
        &self,
        cache: &mut RlnmKvCache,
        pos: usize,
        token_id: u32,
        need_logits: bool,
        pool: Option<&RlnmThreadPool>,
    ) {
        cache.cached_prefix_toks.clear();
        cache.cached_adapter_sig = 0;
        let d = self.cfg.d_model;
        let f = self.cfg.d_ff;
        let n_heads = self.cfg.n_heads;
        let head_dim = self.cfg.head_dim;
        let attn_scale = 1.0f32 / (head_dim as f32).sqrt();

        // 避免長期借用 self 中的切片與 cache.ws 衝突，使用區域切片重組工作空間
        self.load_token_embedding(token_id, &mut cache.ws.x);

        let kv_stride = self.cfg.max_seq_len * d;
        for (li, layer) in self.layers.iter().enumerate() {
            // 1. Attention Pre-Norm + QKV
            self.rmsnorm(&cache.ws.x, layer.off_attn_norm, &mut cache.ws.h);
            if let Some(p) = pool {
                if p.num_workers() > 1 {
                    p.parallel_qkv(
                        self,
                        layer.wq,
                        layer.wk,
                        layer.wv,
                        &cache.ws.h,
                        &mut cache.ws.q,
                        &mut cache.ws.k,
                        &mut cache.ws.v,
                    );
                } else {
                    self.matvec_range(layer.wq, &cache.ws.h, 0, &mut cache.ws.q);
                    self.matvec_range(layer.wk, &cache.ws.h, 0, &mut cache.ws.k);
                    self.matvec_range(layer.wv, &cache.ws.h, 0, &mut cache.ws.v);
                }
            } else {
                self.matvec_range(layer.wq, &cache.ws.h, 0, &mut cache.ws.q);
                self.matvec_range(layer.wk, &cache.ws.h, 0, &mut cache.ws.k);
                self.matvec_range(layer.wv, &cache.ws.h, 0, &mut cache.ws.v);
            }

            self.apply_rope(&mut cache.ws.q, pos);
            self.apply_rope(&mut cache.ws.k, pos);

            // 寫入第 li 層位置 pos 之 KV-Cache
            let k_base = li * kv_stride;
            let k_pos_off = k_base + pos * d;
            cache.k_cache[k_pos_off..k_pos_off + d].copy_from_slice(&cache.ws.k);
            cache.v_cache[k_pos_off..k_pos_off + d].copy_from_slice(&cache.ws.v);

            // 2. Causal Multi-Head Attention（0..=pos）
            let seq_len = pos + 1;
            let k_layer = &cache.k_cache[k_base..k_base + seq_len * d];
            let v_layer = &cache.v_cache[k_base..k_base + seq_len * d];
            let scores = &mut cache.ws.attn_scores[..seq_len];

            for hd in 0..n_heads {
                let h_off = hd * head_dim;
                let q_head = &cache.ws.q[h_off..h_off + head_dim];
                let mut max_sc = f32::NEG_INFINITY;
                for t in 0..seq_len {
                    let k_head = &k_layer[t * d + h_off..t * d + h_off + head_dim];
                    let mut dot = 0.0f32;
                    for j in 0..head_dim {
                        dot += q_head[j] * k_head[j];
                    }
                    let sc = dot * attn_scale;
                    scores[t] = sc;
                    if sc > max_sc {
                        max_sc = sc;
                    }
                }
                let mut sum_exp = 0.0f32;
                for sc in scores.iter_mut() {
                    let e = (*sc - max_sc).exp();
                    *sc = e;
                    sum_exp += e;
                }
                let inv_sum = 1.0f32 / sum_exp;
                let out_head = &mut cache.ws.attn_out[h_off..h_off + head_dim];
                out_head.fill(0.0);
                for t in 0..seq_len {
                    let w = scores[t] * inv_sum;
                    let v_head = &v_layer[t * d + h_off..t * d + h_off + head_dim];
                    for j in 0..head_dim {
                        out_head[j] += w * v_head[j];
                    }
                }
            }

            // Output Projection + Residual
            self.matvec(layer.wo, &cache.ws.attn_out, &mut cache.ws.h, pool);
            for i in 0..d {
                cache.ws.x[i] += cache.ws.h[i];
            }

            // 3. FFN Pre-Norm + SwiGLU
            self.rmsnorm(&cache.ws.x, layer.off_ffn_norm, &mut cache.ws.h);
            if let Some(p) = pool {
                if p.num_workers() > 1 {
                    p.parallel_gate_up(
                        self,
                        layer.w_gate,
                        layer.w_up,
                        &cache.ws.h,
                        &mut cache.ws.gate,
                        &mut cache.ws.up,
                    );
                } else {
                    self.matvec_range(layer.w_gate, &cache.ws.h, 0, &mut cache.ws.gate);
                    self.matvec_range(layer.w_up, &cache.ws.h, 0, &mut cache.ws.up);
                }
            } else {
                self.matvec_range(layer.w_gate, &cache.ws.h, 0, &mut cache.ws.gate);
                self.matvec_range(layer.w_up, &cache.ws.h, 0, &mut cache.ws.up);
            }

            for i in 0..f {
                let g = cache.ws.gate[i];
                let sig = 1.0f32 / (1.0f32 + (-g.clamp(-60.0, 60.0)).exp());
                cache.ws.gate[i] = (g * sig) * cache.ws.up[i];
            }
            self.matvec(layer.w_down, &cache.ws.gate, &mut cache.ws.h, pool);
            for i in 0..d {
                cache.ws.x[i] += cache.ws.h[i];
            }
        }

        if need_logits {
            self.rmsnorm(&cache.ws.x, self.off_norm_final, &mut cache.ws.h);
            self.matvec(self.tok_emb, &cache.ws.h, &mut cache.ws.logits, pool);
            // 轉為 log_softmax 供直接查表 O(1) 讀取各子字元對數機率
            let mut max_v = f32::NEG_INFINITY;
            for &v in &cache.ws.logits {
                if v > max_v {
                    max_v = v;
                }
            }
            let mut sum_exp = 0.0f64;
            for &v in &cache.ws.logits {
                sum_exp += ((v - max_v) as f64).exp();
            }
            let lse = (max_v as f64) + sum_exp.ln();
            for v in &mut cache.ws.logits {
                *v = ((*v as f64) - lse) as f32;
            }
        }
    }

    /// 參考用單句逐字計分（`log P(cand | <bos> + prefix)`）
    pub fn score_candidate(&self, prefix: &str, cand: &str, pool: Option<&RlnmThreadPool>) -> f32 {
        let mut cache = self.alloc_kv_cache();
        let mut pref_ids = Vec::new();
        let mut cand_ids = Vec::new();
        self.encode_text(prefix, &mut pref_ids);
        self.encode_text(cand, &mut cand_ids);
        if cand_ids.is_empty() {
            return 0.0;
        }
        let max_len = self.cfg.max_seq_len;
        let budget = (max_len.saturating_sub(1 + cand_ids.len())).max(1);
        if pref_ids.len() > budget {
            let start = pref_ids.len() - budget;
            pref_ids.drain(0..start);
        }
        let mut seq = Vec::with_capacity(1 + pref_ids.len() + cand_ids.len());
        seq.push(BOS_ID);
        seq.extend_from_slice(&pref_ids);
        let cand_start = seq.len();
        seq.extend_from_slice(&cand_ids);
        if seq.len() > max_len {
            let keep = max_len - 1;
            let tail = cand_ids[cand_ids.len() - keep..].to_vec();
            seq.clear();
            seq.push(BOS_ID);
            seq.extend_from_slice(&tail);
        }

        let eff_cand_start = if seq.len() > cand_ids.len() {
            cand_start
        } else {
            1
        };
        let mut total_lp = 0.0f32;
        for pos in 0..(seq.len() - 1) {
            let need_logits = (pos + 1) >= eff_cand_start;
            self.step_token(&mut cache, pos, seq[pos], need_logits, pool);
            if need_logits {
                let target = seq[pos + 1] as usize;
                total_lp += cache.ws.logits[target];
            }
        }
        total_lp
    }

    /// 支援動態可拆解低秩神經因子 (`RLNA0001`) 之單步前向計分（零副作用、零干擾既有基準推論路徑）。
    pub fn step_token_with_adapters(
        &self,
        cache: &mut RlnmKvCache,
        pos: usize,
        token_id: u32,
        need_logits: bool,
        pool: Option<&RlnmThreadPool>,
        adapters: &[(&RlnmLowRankAdapter, f32)],
    ) {
        if adapters.is_empty() {
            self.step_token(cache, pos, token_id, need_logits, pool);
            return;
        }
        cache.cached_prefix_toks.clear();
        cache.cached_adapter_sig = 0;
        let d = self.cfg.d_model;
        let f = self.cfg.d_ff;
        let n_heads = self.cfg.n_heads;
        let head_dim = self.cfg.head_dim;
        let attn_scale = 1.0f32 / (head_dim as f32).sqrt();

        self.load_token_embedding(token_id, &mut cache.ws.x);

        let kv_stride = self.cfg.max_seq_len * d;
        for (li, layer) in self.layers.iter().enumerate() {
            self.rmsnorm(&cache.ws.x, layer.off_attn_norm, &mut cache.ws.h);
            if let Some(p) = pool {
                if p.num_workers() > 1 {
                    p.parallel_qkv(
                        self,
                        layer.wq,
                        layer.wk,
                        layer.wv,
                        &cache.ws.h,
                        &mut cache.ws.q,
                        &mut cache.ws.k,
                        &mut cache.ws.v,
                    );
                } else {
                    self.matvec_range(layer.wq, &cache.ws.h, 0, &mut cache.ws.q);
                    self.matvec_range(layer.wk, &cache.ws.h, 0, &mut cache.ws.k);
                    self.matvec_range(layer.wv, &cache.ws.h, 0, &mut cache.ws.v);
                }
            } else {
                self.matvec_range(layer.wq, &cache.ws.h, 0, &mut cache.ws.q);
                self.matvec_range(layer.wk, &cache.ws.h, 0, &mut cache.ws.k);
                self.matvec_range(layer.wv, &cache.ws.h, 0, &mut cache.ws.v);
            }

            for &(adp, alpha) in adapters {
                if alpha == 0.0 {
                    continue;
                }
                for ent in &adp.entries {
                    if ent.layer_idx == li {
                        match ent.proj_kind {
                            LowRankProjKind::Wq => {
                                apply_low_rank_proj_residual(ent, alpha, &cache.ws.h, &mut cache.ws.q);
                            }
                            LowRankProjKind::Wv => {
                                apply_low_rank_proj_residual(ent, alpha, &cache.ws.h, &mut cache.ws.v);
                            }
                            LowRankProjKind::Wo | LowRankProjKind::WDown => {}
                        }
                    }
                }
            }

            self.apply_rope(&mut cache.ws.q, pos);
            self.apply_rope(&mut cache.ws.k, pos);

            let k_base = li * kv_stride;
            let k_pos_off = k_base + pos * d;
            cache.k_cache[k_pos_off..k_pos_off + d].copy_from_slice(&cache.ws.k);
            cache.v_cache[k_pos_off..k_pos_off + d].copy_from_slice(&cache.ws.v);

            let seq_len = pos + 1;
            let k_layer = &cache.k_cache[k_base..k_base + seq_len * d];
            let v_layer = &cache.v_cache[k_base..k_base + seq_len * d];
            let scores = &mut cache.ws.attn_scores[..seq_len];

            for hd in 0..n_heads {
                let h_off = hd * head_dim;
                let q_head = &cache.ws.q[h_off..h_off + head_dim];
                let mut max_sc = f32::NEG_INFINITY;
                for t in 0..seq_len {
                    let k_head = &k_layer[t * d + h_off..t * d + h_off + head_dim];
                    let mut dot = 0.0f32;
                    for j in 0..head_dim {
                        dot += q_head[j] * k_head[j];
                    }
                    let sc = dot * attn_scale;
                    scores[t] = sc;
                    if sc > max_sc {
                        max_sc = sc;
                    }
                }
                let mut sum_exp = 0.0f32;
                for sc in scores.iter_mut() {
                    let e = (*sc - max_sc).exp();
                    *sc = e;
                    sum_exp += e;
                }
                let inv_sum = 1.0f32 / sum_exp;
                let out_head = &mut cache.ws.attn_out[h_off..h_off + head_dim];
                out_head.fill(0.0);
                for t in 0..seq_len {
                    let w = scores[t] * inv_sum;
                    let v_head = &v_layer[t * d + h_off..t * d + h_off + head_dim];
                    for j in 0..head_dim {
                        out_head[j] += w * v_head[j];
                    }
                }
            }

            self.matvec(layer.wo, &cache.ws.attn_out, &mut cache.ws.h, pool);
            for &(adp, alpha) in adapters {
                if alpha == 0.0 {
                    continue;
                }
                for ent in &adp.entries {
                    if ent.layer_idx == li && ent.proj_kind == LowRankProjKind::Wo {
                        apply_low_rank_proj_residual(ent, alpha, &cache.ws.attn_out, &mut cache.ws.h);
                    }
                }
            }
            for i in 0..d {
                cache.ws.x[i] += cache.ws.h[i];
            }

            self.rmsnorm(&cache.ws.x, layer.off_ffn_norm, &mut cache.ws.h);
            if let Some(p) = pool {
                if p.num_workers() > 1 {
                    p.parallel_gate_up(
                        self,
                        layer.w_gate,
                        layer.w_up,
                        &cache.ws.h,
                        &mut cache.ws.gate,
                        &mut cache.ws.up,
                    );
                } else {
                    self.matvec_range(layer.w_gate, &cache.ws.h, 0, &mut cache.ws.gate);
                    self.matvec_range(layer.w_up, &cache.ws.h, 0, &mut cache.ws.up);
                }
            } else {
                self.matvec_range(layer.w_gate, &cache.ws.h, 0, &mut cache.ws.gate);
                self.matvec_range(layer.w_up, &cache.ws.h, 0, &mut cache.ws.up);
            }

            for i in 0..f {
                let g = cache.ws.gate[i];
                let sig = 1.0f32 / (1.0f32 + (-g.clamp(-60.0, 60.0)).exp());
                cache.ws.gate[i] = (g * sig) * cache.ws.up[i];
            }
            self.matvec(layer.w_down, &cache.ws.gate, &mut cache.ws.h, pool);
            for &(adp, alpha) in adapters {
                if alpha == 0.0 {
                    continue;
                }
                for ent in &adp.entries {
                    if ent.layer_idx == li && ent.proj_kind == LowRankProjKind::WDown {
                        apply_low_rank_proj_residual(ent, alpha, &cache.ws.gate, &mut cache.ws.h);
                    }
                }
            }
            for i in 0..d {
                cache.ws.x[i] += cache.ws.h[i];
            }
        }

        if need_logits {
            self.rmsnorm(&cache.ws.x, self.off_norm_final, &mut cache.ws.h);
            self.matvec(self.tok_emb, &cache.ws.h, &mut cache.ws.logits, pool);
            let mut max_v = f32::NEG_INFINITY;
            for &v in &cache.ws.logits {
                if v > max_v {
                    max_v = v;
                }
            }
            let mut sum_exp = 0.0f64;
            for &v in &cache.ws.logits {
                sum_exp += ((v - max_v) as f64).exp();
            }
            let lse = (max_v as f64) + sum_exp.ln();
            for v in &mut cache.ws.logits {
                *v = ((*v as f64) - lse) as f32;
            }
        }
    }

    /// 掛載動態可拆解低秩神經因子執行單句計分。
    pub fn score_candidate_with_adapters(
        &self,
        prefix: &str,
        cand: &str,
        pool: Option<&RlnmThreadPool>,
        adapters: &[(&RlnmLowRankAdapter, f32)],
    ) -> f32 {
        if adapters.is_empty() {
            return self.score_candidate(prefix, cand, pool);
        }
        let mut cache = self.alloc_kv_cache();
        let mut pref_ids = Vec::new();
        let mut cand_ids = Vec::new();
        self.encode_text(prefix, &mut pref_ids);
        self.encode_text(cand, &mut cand_ids);
        if cand_ids.is_empty() {
            return 0.0;
        }
        let max_len = self.cfg.max_seq_len;
        let budget = (max_len.saturating_sub(1 + cand_ids.len())).max(1);
        if pref_ids.len() > budget {
            let start = pref_ids.len() - budget;
            pref_ids.drain(0..start);
        }
        let mut seq = Vec::with_capacity(1 + pref_ids.len() + cand_ids.len());
        seq.push(BOS_ID);
        seq.extend_from_slice(&pref_ids);
        let cand_start = seq.len();
        seq.extend_from_slice(&cand_ids);
        if seq.len() > max_len {
            let keep = max_len - 1;
            let tail = cand_ids[cand_ids.len() - keep..].to_vec();
            seq.clear();
            seq.push(BOS_ID);
            seq.extend_from_slice(&tail);
        }

        let eff_cand_start = if seq.len() > cand_ids.len() {
            cand_start
        } else {
            1
        };
        let mut total_lp = 0.0f32;
        for pos in 0..(seq.len() - 1) {
            let need_logits = (pos + 1) >= eff_cand_start;
            self.step_token_with_adapters(&mut cache, pos, seq[pos], need_logits, pool, adapters);
            if need_logits {
                let target = seq[pos + 1] as usize;
                total_lp += cache.ws.logits[target];
            }
        }
        total_lp
    }

    #[inline]
    fn dot_f32(&self, a: &[f32], b: &[f32]) -> f32 {
        #[cfg(target_arch = "x86_64")]
        if self.has_avx2_fma {
            return unsafe { dot_f32_avx2_fma(a, b) };
        }
        #[cfg(target_arch = "aarch64")]
        {
            return unsafe { dot_f32_neon(a, b) };
        }
        #[cfg(not(target_arch = "aarch64"))]
        dot_f32_scalar(a, b)
    }

    #[inline]
    fn axpy_f32(&self, alpha: f32, x: &[f32], y: &mut [f32]) {
        #[cfg(target_arch = "x86_64")]
        if self.has_avx2_fma {
            unsafe { axpy_f32_avx2_fma(alpha, x, y) };
            return;
        }
        #[cfg(target_arch = "aarch64")]
        {
            unsafe { axpy_f32_neon(alpha, x, y) };
            return;
        }
        #[cfg(not(target_arch = "aarch64"))]
        for (yv, &xv) in y.iter_mut().zip(x.iter()) {
            *yv += alpha * xv;
        }
    }

    #[inline]
    fn dequant_i8_row(&self, q_row: &[i8], scale: f32, dst: &mut [f32]) {
        #[cfg(target_arch = "x86_64")]
        if self.has_avx2_fma {
            unsafe { dequant_i8_row_avx2(q_row, scale, dst) };
            return;
        }
        #[cfg(target_arch = "aarch64")]
        {
            unsafe { dequant_i8_row_neon(q_row, scale, dst) };
            return;
        }
        #[cfg(not(target_arch = "aarch64"))]
        for (d, &qv) in dst.iter_mut().zip(q_row.iter()) {
            *d = (qv as f32) * scale;
        }
    }

    /// 對 `[batch, cols]` 輸入執行解量化一次、重用於多 token 磚塊的 GEMM，寫入 `y_batch[b * out_stride + r]`
    fn gemm_range(
        &self,
        mat: QuantMatrixSlice,
        x_batch: &[f32],
        batch: usize,
        row_start: usize,
        row_end: usize,
        y_batch: &mut [f32],
        out_stride: usize,
    ) {
        if batch == 0 || row_end <= row_start {
            return;
        }
        let cols = mat.cols;
        let is_q4k = self.cfg.quant_kind == GlmhQuantKind::Q4KBlock32;
        let n_blocks = if is_q4k {
            (cols + Q4K_BLOCK_SIZE - 1) / Q4K_BLOCK_SIZE
        } else {
            0
        };
        let row_p_bytes = n_blocks * Q4K_PACKED_BYTES;
        let q_all: &[i8] = if is_q4k {
            &[]
        } else {
            self.i8_slice(mat.off_q, mat.rows * cols)
        };
        let p_all: &[u8] = if is_q4k {
            self.u8_slice(mat.off_q, mat.rows * row_p_bytes)
        } else {
            &[]
        };
        let scales = if is_q4k {
            self.f32_slice(mat.off_s, mat.rows * n_blocks)
        } else {
            self.f32_slice(mat.off_s, mat.rows)
        };

        const STACK_CAP: usize = 4 * 2048;
        let mut w_stack = [0.0f32; STACK_CAP];
        let mut w_heap: Vec<f32> = Vec::new();
        let need_len = 4 * cols;
        let w_buf: &mut [f32] = if need_len <= STACK_CAP {
            &mut w_stack[..need_len]
        } else {
            w_heap.resize(need_len, 0.0);
            &mut w_heap
        };

        let mut r = row_start;
        while r + 4 <= row_end {
            for ri in 0..4 {
                let row = r + ri;
                let dst_row = &mut w_buf[ri * cols..(ri + 1) * cols];
                if is_q4k {
                    let p_row = &p_all[row * row_p_bytes..(row + 1) * row_p_bytes];
                    let s_row = &scales[row * n_blocks..(row + 1) * n_blocks];
                    dequantize_row_q4_k_into(p_row, s_row, dst_row);
                } else {
                    let q_row = &q_all[row * cols..(row + 1) * cols];
                    self.dequant_i8_row(q_row, scales[row], dst_row);
                }
            }
            let (w0, rest) = w_buf.split_at(cols);
            let (w1, rest) = rest.split_at(cols);
            let (w2, w3_full) = rest.split_at(cols);
            let w3 = &w3_full[..cols];

            let mut b = 0usize;
            while b + 4 <= batch {
                let x0 = &x_batch[b * cols..(b + 1) * cols];
                let x1 = &x_batch[(b + 1) * cols..(b + 2) * cols];
                let x2 = &x_batch[(b + 2) * cols..(b + 3) * cols];
                let x3 = &x_batch[(b + 3) * cols..(b + 4) * cols];

                let mut out_tile = [0.0f32; 16];
                #[cfg(target_arch = "x86_64")]
                {
                    if self.has_avx512f {
                        unsafe {
                            gemm_4x4_f32_avx512f(w0, w1, w2, w3, x0, x1, x2, x3, &mut out_tile);
                        }
                    } else if self.has_avx2_fma {
                        unsafe {
                            gemm_2x4_f32_avx2_fma(w0, w1, x0, x1, x2, x3, &mut out_tile[0..8]);
                            gemm_2x4_f32_avx2_fma(w2, w3, x0, x1, x2, x3, &mut out_tile[8..16]);
                        }
                    } else {
                        gemm_4x4_f32_scalar(w0, w1, w2, w3, x0, x1, x2, x3, &mut out_tile);
                    }
                }
                #[cfg(target_arch = "aarch64")]
                unsafe {
                    gemm_4x4_f32_neon(w0, w1, w2, w3, x0, x1, x2, x3, &mut out_tile);
                }
                #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
                gemm_4x4_f32_scalar(w0, w1, w2, w3, x0, x1, x2, x3, &mut out_tile);

                for ri in 0..4 {
                    for bi in 0..4 {
                        y_batch[(b + bi) * out_stride + (r + ri)] = out_tile[ri * 4 + bi];
                    }
                }
                b += 4;
            }
            while b < batch {
                let x0 = &x_batch[b * cols..(b + 1) * cols];
                let mut col4 = [0.0f32; 4];
                #[cfg(target_arch = "x86_64")]
                {
                    if self.has_avx512f {
                        unsafe { gemm_4x1_f32_avx512f(w0, w1, w2, w3, x0, &mut col4) };
                    } else if self.has_avx2_fma {
                        unsafe { gemm_4x1_f32_avx2_fma(w0, w1, w2, w3, x0, &mut col4) };
                    } else {
                        col4[0] = dot_f32_scalar(w0, x0);
                        col4[1] = dot_f32_scalar(w1, x0);
                        col4[2] = dot_f32_scalar(w2, x0);
                        col4[3] = dot_f32_scalar(w3, x0);
                    }
                }
                #[cfg(target_arch = "aarch64")]
                unsafe {
                    gemm_4x1_f32_neon(w0, w1, w2, w3, x0, &mut col4);
                }
                #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
                {
                    col4[0] = dot_f32_scalar(w0, x0);
                    col4[1] = dot_f32_scalar(w1, x0);
                    col4[2] = dot_f32_scalar(w2, x0);
                    col4[3] = dot_f32_scalar(w3, x0);
                }
                for ri in 0..4 {
                    y_batch[b * out_stride + (r + ri)] = col4[ri];
                }
                b += 1;
            }
            r += 4;
        }
        while r < row_end {
            let w0 = &mut w_buf[..cols];
            if is_q4k {
                let p_row = &p_all[r * row_p_bytes..(r + 1) * row_p_bytes];
                let s_row = &scales[r * n_blocks..(r + 1) * n_blocks];
                dequantize_row_q4_k_into(p_row, s_row, w0);
            } else {
                let q_row = &q_all[r * cols..(r + 1) * cols];
                self.dequant_i8_row(q_row, scales[r], w0);
            }
            for b in 0..batch {
                let x0 = &x_batch[b * cols..(b + 1) * cols];
                y_batch[b * out_stride + r] = self.dot_f32(w0, x0);
            }
            r += 1;
        }
    }

    fn gemm_all(
        &self,
        mat: QuantMatrixSlice,
        x_batch: &[f32],
        batch: usize,
        y_batch: &mut [f32],
        out_stride: usize,
        pool: Option<&RlnmThreadPool>,
    ) {
        if let Some(p) = pool {
            if p.num_workers() > 1 && mat.rows >= 256 {
                p.parallel_gemm(self, mat, x_batch, y_batch, batch, out_stride);
                return;
            }
        }
        self.gemm_range(mat, x_batch, batch, 0, mat.rows, y_batch, out_stride);
    }

    fn tree_attn_range(
        &self,
        q_all: &[f32],
        k_all: &[f32],
        v_all: &[f32],
        out_all: &mut [f32],
        anc_offsets: &[usize],
        anc_list: &[usize],
        u_start: usize,
        u_end: usize,
    ) {
        let d = self.cfg.d_model;
        let n_heads = self.cfg.n_heads;
        let head_dim = self.cfg.head_dim;
        let attn_scale = 1.0f32 / (head_dim as f32).sqrt();
        let mut stack_scores = [0.0f32; 256];
        let mut heap_scores: Vec<f32> = Vec::new();

        for u in u_start..u_end {
            let a0 = anc_offsets[u];
            let a1 = anc_offsets[u + 1];
            let seq_len = a1 - a0;
            let ancs = &anc_list[a0..a1];
            let scores: &mut [f32] = if seq_len <= 256 {
                &mut stack_scores[..seq_len]
            } else {
                heap_scores.resize(seq_len, 0.0);
                &mut heap_scores[..seq_len]
            };

            for hd in 0..n_heads {
                let h_off = hd * head_dim;
                let q_head = &q_all[u * d + h_off..u * d + h_off + head_dim];
                let mut max_sc = f32::NEG_INFINITY;
                for (t_idx, &anc_u) in ancs.iter().enumerate() {
                    let k_head = &k_all[anc_u * d + h_off..anc_u * d + h_off + head_dim];
                    let sc = self.dot_f32(q_head, k_head) * attn_scale;
                    scores[t_idx] = sc;
                    if sc > max_sc {
                        max_sc = sc;
                    }
                }
                let mut sum_exp = 0.0f32;
                for sc in scores.iter_mut() {
                    let e = (*sc - max_sc).exp();
                    *sc = e;
                    sum_exp += e;
                }
                let inv_sum = 1.0f32 / sum_exp;
                let out_head = &mut out_all[u * d + h_off..u * d + h_off + head_dim];
                out_head.fill(0.0);
                for (t_idx, &anc_u) in ancs.iter().enumerate() {
                    let w = scores[t_idx] * inv_sum;
                    let v_head = &v_all[anc_u * d + h_off..anc_u * d + h_off + head_dim];
                    self.axpy_f32(w, v_head, out_head);
                }
            }
        }
    }

    /// 以字元前綴樹（Trie）共用 KV-Cache 並以樹狀批次化 GEMM 精確平行計算 `log P(cand_i | <bos> + prefix)`
    pub fn score_candidates_trie(
        &self,
        prefix: &str,
        candidates: &[&str],
        cache: &mut RlnmKvCache,
        pool: Option<&RlnmThreadPool>,
    ) -> Vec<f32> {
        self.score_candidates_trie_detailed(prefix, candidates, cache, pool)
            .into_iter()
            .map(|(total_lp, _)| total_lp)
            .collect()
    }

    /// 以字元前綴樹（Trie）共用 KV-Cache 與「共用無分歧主幹 LM-Head 免算剪枝」快速計算相對對數機率；
    /// 所有候選同幅平移同一常數，因此任意兩候選差值 `score[i] - score[j]` 與精確版完全一致。
    pub fn score_candidates_trie_fast_relative(
        &self,
        prefix: &str,
        candidates: &[&str],
        cache: &mut RlnmKvCache,
        pool: Option<&RlnmThreadPool>,
    ) -> Vec<f32> {
        self.score_candidates_trie_detailed_fast_relative(prefix, candidates, cache, pool)
            .into_iter()
            .map(|(total_lp, _)| total_lp)
            .collect()
    }

    /// 掛載動態低秩因子（`GLMF0001` / `RLNA0001`）之前綴共用 Trie 快速相對對數機率。
    pub fn score_candidates_trie_fast_relative_with_adapters(
        &self,
        prefix: &str,
        candidates: &[&str],
        cache: &mut RlnmKvCache,
        pool: Option<&RlnmThreadPool>,
        adapters: &[(&RlnmLowRankAdapter, f32)],
    ) -> Vec<f32> {
        self.score_candidates_trie_detailed_impl_with_adapters(
            prefix,
            candidates,
            cache,
            pool,
            true,
            adapters,
        )
        .into_iter()
        .map(|(total_lp, _)| total_lp)
        .collect()
    }

    /// 以字元前綴樹（Trie）與跨請求前綴 KV-Cache 精確平行計算每個候選之 `(total_logp, min_edge_logp)`
    pub fn score_candidates_trie_detailed(
        &self,
        prefix: &str,
        candidates: &[&str],
        cache: &mut RlnmKvCache,
        pool: Option<&RlnmThreadPool>,
    ) -> Vec<(f32, f32)> {
        self.score_candidates_trie_detailed_impl_with_adapters(
            prefix,
            candidates,
            cache,
            pool,
            false,
            &[],
        )
    }

    /// 以字元前綴樹（Trie）與「共用無分歧主幹 LM-Head 免算剪枝」平行計算 `(rel_total_logp, min_edge_logp)`；
    /// 僅略過根節點下游（`t > 0`）尚未分歧且無終止候選之共用主幹 LM-Head 投影，Transformer 各層與 KV-Cache 仍維持精確計算。
    pub fn score_candidates_trie_detailed_fast_relative(
        &self,
        prefix: &str,
        candidates: &[&str],
        cache: &mut RlnmKvCache,
        pool: Option<&RlnmThreadPool>,
    ) -> Vec<(f32, f32)> {
        self.score_candidates_trie_detailed_impl_with_adapters(
            prefix,
            candidates,
            cache,
            pool,
            true,
            &[],
        )
    }

    /// 掛載低秩因子之 Trie 詳細計分實作入口。
    pub fn score_candidates_trie_detailed_fast_relative_with_adapters(
        &self,
        prefix: &str,
        candidates: &[&str],
        cache: &mut RlnmKvCache,
        pool: Option<&RlnmThreadPool>,
        adapters: &[(&RlnmLowRankAdapter, f32)],
    ) -> Vec<(f32, f32)> {
        self.score_candidates_trie_detailed_impl_with_adapters(
            prefix,
            candidates,
            cache,
            pool,
            true,
            adapters,
        )
    }

    fn score_candidates_trie_detailed_impl_with_adapters(
        &self,
        prefix: &str,
        candidates: &[&str],
        cache: &mut RlnmKvCache,
        pool: Option<&RlnmThreadPool>,
        fast_relative: bool,
        adapters: &[(&RlnmLowRankAdapter, f32)],
    ) -> Vec<(f32, f32)> {
        let n = candidates.len();
        if n == 0 {
            return Vec::new();
        }
        let mut pref_ids = Vec::new();
        self.encode_text(prefix, &mut pref_ids);

        let mut cand_seqs: Vec<Vec<u32>> = Vec::with_capacity(n);
        let mut max_cand_len = 0usize;
        for &c in candidates {
            let mut ids = Vec::new();
            self.encode_text(c, &mut ids);
            if ids.len() > max_cand_len {
                max_cand_len = ids.len();
            }
            cand_seqs.push(ids);
        }

        let max_len = self.cfg.max_seq_len;
        let budget = max_len.saturating_sub(1 + max_cand_len);
        if pref_ids.len() > budget {
            let start = pref_ids.len() - budget;
            pref_ids.drain(0..start);
        }

        // 若個別極長候選仍超過剩餘可用上下文，退回單句安全截斷計分
        if 1 + pref_ids.len() + max_cand_len > max_len {
            return candidates
                .iter()
                .map(|&c| {
                    let sc = if adapters.is_empty() {
                        self.score_candidate(prefix, c, pool)
                    } else {
                        self.score_candidate_with_adapters(prefix, c, pool, adapters)
                    };
                    (sc, sc)
                })
                .collect();
        }

        // 1. 建構字元 Trie
        #[derive(Default)]
        struct TrieNode {
            children: Vec<(u32, usize)>,
            terminates: Vec<usize>,
        }
        let mut nodes = vec![TrieNode::default()];
        for (cand_idx, seq) in cand_seqs.iter().enumerate() {
            let mut cur = 0usize;
            for &tok in seq {
                if let Some(&(_, child_idx)) = nodes[cur].children.iter().find(|&&(t, _)| t == tok) {
                    cur = child_idx;
                } else {
                    let next_idx = nodes.len();
                    nodes.push(TrieNode::default());
                    nodes[cur].children.push((tok, next_idx));
                    cur = next_idx;
                }
            }
            nodes[cur].terminates.push(cand_idx);
        }

        let mut out_scores = vec![(0.0f32, 0.0f32); n];
        if nodes[0].children.is_empty() {
            return out_scores;
        }

        let p_len = pref_ids.len();
        let p_total = 1 + p_len;
        let mut full_pref_toks = Vec::with_capacity(p_total);
        full_pref_toks.push(BOS_ID);
        full_pref_toks.extend_from_slice(&pref_ids);

        // 2. 依拓撲順序攤平候選非葉節點（不含已快取之前綴區段）
        let mut cand_toks: Vec<u32> = Vec::with_capacity(nodes.len());
        let mut cand_parent: Vec<Option<usize>> = Vec::with_capacity(nodes.len());
        let mut cand_pos: Vec<usize> = Vec::with_capacity(nodes.len());
        let mut cand_trie: Vec<usize> = Vec::with_capacity(nodes.len());

        let mut bfs_queue: std::collections::VecDeque<(Option<usize>, usize, usize)> =
            std::collections::VecDeque::new();
        bfs_queue.push_back((None, 0, p_total));
        while let Some((p_u, t_idx, depth)) = bfs_queue.pop_front() {
            for &(ctok, c_trie) in &nodes[t_idx].children {
                if !nodes[c_trie].children.is_empty() {
                    let u = cand_toks.len();
                    cand_toks.push(ctok);
                    cand_parent.push(p_u);
                    cand_pos.push(depth);
                    cand_trie.push(c_trie);
                    bfs_queue.push_back((Some(u), c_trie, depth + 1));
                }
            }
        }
        let m_cand = cand_toks.len();

        let d = self.cfg.d_model;
        let f = self.cfg.d_ff;
        let vocab_size = self.cfg.vocab_size;
        let kv_stride = self.cfg.max_seq_len * d;
        let use_pool = pool.filter(|p| p.num_workers() > 1);

        // 僅標記「由根出發且尚未出現分支亦無候選終止」之嚴格共用主幹節點（不含 t == 0，
        // 因路徑 A 的 t == 0 直接查 cached_prefix_logits，路徑 B 需由 t == 0 填充 cached_prefix_logits）
        let mut on_common_trunk = vec![false; nodes.len()];
        if fast_relative {
            let mut cur = 0usize;
            while nodes[cur].terminates.is_empty() && nodes[cur].children.len() == 1 {
                if cur > 0 {
                    on_common_trunk[cur] = true;
                }
                cur = nodes[cur].children[0].1;
            }
        }

        let mut node_lp = vec![0.0f32; nodes.len()];
        let mut node_min_lp = vec![f32::INFINITY; nodes.len()];
        node_min_lp[0] = 0.0;

        let adapter_sig = compute_adapter_signature(adapters);
        let prefix_hit = cache.cached_adapter_sig == adapter_sig
            && cache.cached_prefix_toks == full_pref_toks
            && cache.cached_prefix_logits.len() == vocab_size
            && cache.k_cache.len() >= self.layers.len() * kv_stride
            && cache.v_cache.len() >= self.layers.len() * kv_stride;

        if prefix_hit {
            // 路徑 A：前綴 KV 與起點 Logits 快取命中 — 根節點子邊直接查表、僅就 m_cand 候選節點前向計算
            for &(ctok, c_trie) in &nodes[0].children {
                let edge_lp = cache.cached_prefix_logits[ctok as usize];
                node_lp[c_trie] = edge_lp;
                node_min_lp[c_trie] = edge_lp;
            }
            if m_cand > 0 {
                let mut anc_offsets: Vec<usize> = Vec::with_capacity(m_cand + 1);
                let mut anc_list: Vec<usize> = Vec::with_capacity(m_cand * (p_total + 8));
                anc_offsets.push(0);
                for u in 0..m_cand {
                    if let Some(p) = cand_parent[u] {
                        let p0 = anc_offsets[p];
                        let p1 = anc_offsets[p + 1];
                        anc_list.extend_from_within(p0..p1);
                    } else {
                        anc_list.extend(0..p_total);
                    }
                    anc_list.push(p_total + u);
                    anc_offsets.push(anc_list.len());
                }

                let kv_rows = p_total + m_cand;
                let bws = &mut cache.bws;
                bws.ensure_capacity(kv_rows, d, f, vocab_size);

                for (u, &tok) in cand_toks.iter().enumerate() {
                    self.load_token_embedding(tok, &mut bws.x[u * d..(u + 1) * d]);
                }

                for (li, layer) in self.layers.iter().enumerate() {
                    for u in 0..m_cand {
                        self.rmsnorm(
                            &bws.x[u * d..(u + 1) * d],
                            layer.off_attn_norm,
                            &mut bws.h[u * d..(u + 1) * d],
                        );
                    }

                    let k_pref_off = li * kv_stride;
                    bws.k[..p_total * d]
                        .copy_from_slice(&cache.k_cache[k_pref_off..k_pref_off + p_total * d]);
                    bws.v[..p_total * d]
                        .copy_from_slice(&cache.v_cache[k_pref_off..k_pref_off + p_total * d]);

                    if let Some(p) = use_pool {
                        p.parallel_gemm_qkv(
                            self,
                            layer.wq,
                            layer.wk,
                            layer.wv,
                            &bws.h[..m_cand * d],
                            &mut bws.q[..m_cand * d],
                            &mut bws.k[p_total * d..kv_rows * d],
                            &mut bws.v[p_total * d..kv_rows * d],
                            m_cand,
                        );
                    } else {
                        self.gemm_range(layer.wq, &bws.h[..m_cand * d], m_cand, 0, d, &mut bws.q[..m_cand * d], d);
                        self.gemm_range(
                            layer.wk,
                            &bws.h[..m_cand * d],
                            m_cand,
                            0,
                            d,
                            &mut bws.k[p_total * d..kv_rows * d],
                            d,
                        );
                        self.gemm_range(
                            layer.wv,
                            &bws.h[..m_cand * d],
                            m_cand,
                            0,
                            d,
                            &mut bws.v[p_total * d..kv_rows * d],
                            d,
                        );
                    }

                    if !adapters.is_empty() {
                        apply_adapters_to_batch(
                            adapters,
                            li,
                            LowRankProjKind::Wq,
                            &bws.h[..m_cand * d],
                            &mut bws.q[..m_cand * d],
                            m_cand,
                            d,
                            d,
                        );
                        apply_adapters_to_batch(
                            adapters,
                            li,
                            LowRankProjKind::Wv,
                            &bws.h[..m_cand * d],
                            &mut bws.v[p_total * d..kv_rows * d],
                            m_cand,
                            d,
                            d,
                        );
                    }

                    for (u, &pos) in cand_pos.iter().enumerate() {
                        self.apply_rope(&mut bws.q[u * d..(u + 1) * d], pos);
                        self.apply_rope(
                            &mut bws.k[(p_total + u) * d..(p_total + u + 1) * d],
                            pos,
                        );
                    }

                    if let Some(p) = use_pool {
                        if m_cand >= 4 {
                            p.parallel_tree_attn(
                                self,
                                &bws.q[..m_cand * d],
                                &bws.k[..kv_rows * d],
                                &bws.v[..kv_rows * d],
                                &mut bws.attn_out[..m_cand * d],
                                &anc_offsets,
                                &anc_list,
                                m_cand,
                                kv_rows,
                            );
                        } else {
                            self.tree_attn_range(
                                &bws.q[..m_cand * d],
                                &bws.k[..kv_rows * d],
                                &bws.v[..kv_rows * d],
                                &mut bws.attn_out[..m_cand * d],
                                &anc_offsets,
                                &anc_list,
                                0,
                                m_cand,
                            );
                        }
                    } else {
                        self.tree_attn_range(
                            &bws.q[..m_cand * d],
                            &bws.k[..kv_rows * d],
                            &bws.v[..kv_rows * d],
                            &mut bws.attn_out[..m_cand * d],
                            &anc_offsets,
                            &anc_list,
                            0,
                            m_cand,
                        );
                    }

                    self.gemm_all(
                        layer.wo,
                        &bws.attn_out[..m_cand * d],
                        m_cand,
                        &mut bws.h[..m_cand * d],
                        d,
                        use_pool,
                    );
                    if !adapters.is_empty() {
                        apply_adapters_to_batch(
                            adapters,
                            li,
                            LowRankProjKind::Wo,
                            &bws.attn_out[..m_cand * d],
                            &mut bws.h[..m_cand * d],
                            m_cand,
                            d,
                            d,
                        );
                    }
                    for i in 0..m_cand * d {
                        bws.x[i] += bws.h[i];
                    }

                    for u in 0..m_cand {
                        self.rmsnorm(
                            &bws.x[u * d..(u + 1) * d],
                            layer.off_ffn_norm,
                            &mut bws.h[u * d..(u + 1) * d],
                        );
                    }

                    if let Some(p) = use_pool {
                        p.parallel_gemm_gate_up(
                            self,
                            layer.w_gate,
                            layer.w_up,
                            &bws.h[..m_cand * d],
                            &mut bws.gate[..m_cand * f],
                            &mut bws.up[..m_cand * f],
                            m_cand,
                        );
                    } else {
                        self.gemm_range(
                            layer.w_gate,
                            &bws.h[..m_cand * d],
                            m_cand,
                            0,
                            f,
                            &mut bws.gate[..m_cand * f],
                            f,
                        );
                        self.gemm_range(
                            layer.w_up,
                            &bws.h[..m_cand * d],
                            m_cand,
                            0,
                            f,
                            &mut bws.up[..m_cand * f],
                            f,
                        );
                    }

                    for i in 0..m_cand * f {
                        let g = bws.gate[i];
                        let sig = 1.0f32 / (1.0f32 + (-g.clamp(-60.0, 60.0)).exp());
                        bws.gate[i] = (g * sig) * bws.up[i];
                    }

                    self.gemm_all(
                        layer.w_down,
                        &bws.gate[..m_cand * f],
                        m_cand,
                        &mut bws.h[..m_cand * d],
                        d,
                        use_pool,
                    );
                    if !adapters.is_empty() {
                        apply_adapters_to_batch(
                            adapters,
                            li,
                            LowRankProjKind::WDown,
                            &bws.gate[..m_cand * f],
                            &mut bws.h[..m_cand * d],
                            m_cand,
                            d,
                            f,
                        );
                    }
                    for i in 0..m_cand * d {
                        bws.x[i] += bws.h[i];
                    }
                }

                if fast_relative && nodes[0].children.len() == 1 {
                    let mut cur = nodes[0].children[0].1;
                    while on_common_trunk[cur] {
                        let c_trie = nodes[cur].children[0].1;
                        node_lp[c_trie] = node_lp[cur];
                        node_min_lp[c_trie] = node_min_lp[cur];
                        cur = c_trie;
                    }
                }

                let active_logit_u: Vec<usize> = if fast_relative {
                    (0..m_cand)
                        .filter(|&u| !on_common_trunk[cand_trie[u]])
                        .collect()
                } else {
                    (0..m_cand).collect()
                };
                let m_logit = active_logit_u.len();
                if m_logit > 0 {
                    bws.ensure_logit_capacity(m_logit, d, vocab_size);
                    for (idx, &u) in active_logit_u.iter().enumerate() {
                        self.rmsnorm(
                            &bws.x[u * d..(u + 1) * d],
                            self.off_norm_final,
                            &mut bws.h_logits[idx * d..(idx + 1) * d],
                        );
                    }

                    const LOGIT_CHUNK: usize = 64;
                    let mut c0 = 0usize;
                    while c0 < m_logit {
                        let c1 = (c0 + LOGIT_CHUNK).min(m_logit);
                        let clen = c1 - c0;
                        self.gemm_all(
                            self.tok_emb,
                            &bws.h_logits[c0 * d..c1 * d],
                            clen,
                            &mut bws.logits_chunk[..clen * vocab_size],
                            vocab_size,
                            use_pool,
                        );
                        for local_i in 0..clen {
                            let u = active_logit_u[c0 + local_i];
                            let t_idx = cand_trie[u];
                            let logits_row =
                                &bws.logits_chunk[local_i * vocab_size..(local_i + 1) * vocab_size];
                            let mut max_v = f32::NEG_INFINITY;
                            for &v in logits_row {
                                if v > max_v {
                                    max_v = v;
                                }
                            }
                            let mut sum_exp = 0.0f64;
                            for &v in logits_row {
                                sum_exp += ((v - max_v) as f64).exp();
                            }
                            let lse = (max_v as f64) + sum_exp.ln();
                            let base_lp = node_lp[t_idx];
                            let base_min = node_min_lp[t_idx];
                            for &(ctok, c_trie) in &nodes[t_idx].children {
                                let edge_lp = ((logits_row[ctok as usize] as f64) - lse) as f32;
                                node_lp[c_trie] = base_lp + edge_lp;
                                node_min_lp[c_trie] = base_min.min(edge_lp);
                            }
                        }
                        c0 = c1;
                    }
                }
            }
        } else {
            // 路徑 B：前綴快取未命中 — 計算完整前綴＋候選 Trie 並同步填充 k_cache / v_cache / cached_prefix_logits
            cache.cached_prefix_toks.clear();
        cache.cached_adapter_sig = 0;
            let m_batch = p_total + m_cand;
            let mut batch_toks: Vec<u32> = Vec::with_capacity(m_batch);
            let mut batch_parent: Vec<Option<usize>> = Vec::with_capacity(m_batch);
            let mut batch_pos: Vec<usize> = Vec::with_capacity(m_batch);
            let mut batch_trie: Vec<usize> = Vec::with_capacity(m_batch);

            for (j, &tok) in full_pref_toks.iter().enumerate() {
                batch_toks.push(tok);
                batch_parent.push(if j == 0 { None } else { Some(j - 1) });
                batch_pos.push(j);
                batch_trie.push(usize::MAX);
            }
            let start_logit = p_len;
            batch_trie[start_logit] = 0;

            for u in 0..m_cand {
                batch_toks.push(cand_toks[u]);
                let parent_batch = match cand_parent[u] {
                    Some(pu) => p_total + pu,
                    None => start_logit,
                };
                batch_parent.push(Some(parent_batch));
                batch_pos.push(cand_pos[u]);
                batch_trie.push(cand_trie[u]);
            }

            let mut anc_offsets: Vec<usize> = Vec::with_capacity(m_batch + 1);
            let mut anc_list: Vec<usize> = Vec::with_capacity(m_batch * 12);
            anc_offsets.push(0);
            for u in 0..m_batch {
                let start = anc_list.len();
                if let Some(p) = batch_parent[u] {
                    let p0 = anc_offsets[p];
                    let p1 = anc_offsets[p + 1];
                    anc_list.extend_from_within(p0..p1);
                }
                anc_list.push(u);
                debug_assert_eq!(anc_list.len() - start, batch_pos[u] + 1);
                anc_offsets.push(anc_list.len());
            }

            let bws = &mut cache.bws;
            bws.ensure_capacity(m_batch, d, f, vocab_size);

            for (u, &tok) in batch_toks.iter().enumerate() {
                self.load_token_embedding(tok, &mut bws.x[u * d..(u + 1) * d]);
            }

            let can_store_kv = p_total <= self.cfg.max_seq_len
                && cache.k_cache.len() >= self.layers.len() * kv_stride
                && cache.v_cache.len() >= self.layers.len() * kv_stride;

            for (li, layer) in self.layers.iter().enumerate() {
                for u in 0..m_batch {
                    self.rmsnorm(
                        &bws.x[u * d..(u + 1) * d],
                        layer.off_attn_norm,
                        &mut bws.h[u * d..(u + 1) * d],
                    );
                }

                if let Some(p) = use_pool {
                    p.parallel_gemm_qkv(
                        self,
                        layer.wq,
                        layer.wk,
                        layer.wv,
                        &bws.h[..m_batch * d],
                        &mut bws.q[..m_batch * d],
                        &mut bws.k[..m_batch * d],
                        &mut bws.v[..m_batch * d],
                        m_batch,
                    );
                } else {
                    self.gemm_range(layer.wq, &bws.h[..m_batch * d], m_batch, 0, d, &mut bws.q[..m_batch * d], d);
                    self.gemm_range(layer.wk, &bws.h[..m_batch * d], m_batch, 0, d, &mut bws.k[..m_batch * d], d);
                    self.gemm_range(layer.wv, &bws.h[..m_batch * d], m_batch, 0, d, &mut bws.v[..m_batch * d], d);
                }

                if !adapters.is_empty() {
                    apply_adapters_to_batch(
                        adapters,
                        li,
                        LowRankProjKind::Wq,
                        &bws.h[..m_batch * d],
                        &mut bws.q[..m_batch * d],
                        m_batch,
                        d,
                        d,
                    );
                    apply_adapters_to_batch(
                        adapters,
                        li,
                        LowRankProjKind::Wv,
                        &bws.h[..m_batch * d],
                        &mut bws.v[..m_batch * d],
                        m_batch,
                        d,
                        d,
                    );
                }

                for (u, &pos) in batch_pos.iter().enumerate() {
                    self.apply_rope(&mut bws.q[u * d..(u + 1) * d], pos);
                    self.apply_rope(&mut bws.k[u * d..(u + 1) * d], pos);
                }

                if can_store_kv {
                    let k_pref_off = li * kv_stride;
                    cache.k_cache[k_pref_off..k_pref_off + p_total * d]
                        .copy_from_slice(&bws.k[..p_total * d]);
                    cache.v_cache[k_pref_off..k_pref_off + p_total * d]
                        .copy_from_slice(&bws.v[..p_total * d]);
                }

                if let Some(p) = use_pool {
                    if m_batch >= 4 {
                        p.parallel_tree_attn(
                            self,
                            &bws.q[..m_batch * d],
                            &bws.k[..m_batch * d],
                            &bws.v[..m_batch * d],
                            &mut bws.attn_out[..m_batch * d],
                            &anc_offsets,
                            &anc_list,
                            m_batch,
                            m_batch,
                        );
                    } else {
                        self.tree_attn_range(
                            &bws.q[..m_batch * d],
                            &bws.k[..m_batch * d],
                            &bws.v[..m_batch * d],
                            &mut bws.attn_out[..m_batch * d],
                            &anc_offsets,
                            &anc_list,
                            0,
                            m_batch,
                        );
                    }
                } else {
                    self.tree_attn_range(
                        &bws.q[..m_batch * d],
                        &bws.k[..m_batch * d],
                        &bws.v[..m_batch * d],
                        &mut bws.attn_out[..m_batch * d],
                        &anc_offsets,
                        &anc_list,
                        0,
                        m_batch,
                    );
                }

                self.gemm_all(
                    layer.wo,
                    &bws.attn_out[..m_batch * d],
                    m_batch,
                    &mut bws.h[..m_batch * d],
                    d,
                    use_pool,
                );
                if !adapters.is_empty() {
                    apply_adapters_to_batch(
                        adapters,
                        li,
                        LowRankProjKind::Wo,
                        &bws.attn_out[..m_batch * d],
                        &mut bws.h[..m_batch * d],
                        m_batch,
                        d,
                        d,
                    );
                }
                for i in 0..m_batch * d {
                    bws.x[i] += bws.h[i];
                }

                for u in 0..m_batch {
                    self.rmsnorm(
                        &bws.x[u * d..(u + 1) * d],
                        layer.off_ffn_norm,
                        &mut bws.h[u * d..(u + 1) * d],
                    );
                }

                if let Some(p) = use_pool {
                    p.parallel_gemm_gate_up(
                        self,
                        layer.w_gate,
                        layer.w_up,
                        &bws.h[..m_batch * d],
                        &mut bws.gate[..m_batch * f],
                        &mut bws.up[..m_batch * f],
                        m_batch,
                    );
                } else {
                    self.gemm_range(
                        layer.w_gate,
                        &bws.h[..m_batch * d],
                        m_batch,
                        0,
                        f,
                        &mut bws.gate[..m_batch * f],
                        f,
                    );
                    self.gemm_range(
                        layer.w_up,
                        &bws.h[..m_batch * d],
                        m_batch,
                        0,
                        f,
                        &mut bws.up[..m_batch * f],
                        f,
                    );
                }

                for i in 0..m_batch * f {
                    let g = bws.gate[i];
                    let sig = 1.0f32 / (1.0f32 + (-g.clamp(-60.0, 60.0)).exp());
                    bws.gate[i] = (g * sig) * bws.up[i];
                }

                self.gemm_all(
                    layer.w_down,
                    &bws.gate[..m_batch * f],
                    m_batch,
                    &mut bws.h[..m_batch * d],
                    d,
                    use_pool,
                );
                if !adapters.is_empty() {
                    apply_adapters_to_batch(
                        adapters,
                        li,
                        LowRankProjKind::WDown,
                        &bws.gate[..m_batch * f],
                        &mut bws.h[..m_batch * d],
                        m_batch,
                        d,
                        f,
                    );
                }
                for i in 0..m_batch * d {
                    bws.x[i] += bws.h[i];
                }
            }

            let active_logit_u: Vec<usize> = if fast_relative {
                (start_logit..m_batch)
                    .filter(|&u| !on_common_trunk[batch_trie[u]])
                    .collect()
            } else {
                (start_logit..m_batch).collect()
            };
            let n_logit = active_logit_u.len();
            bws.ensure_logit_capacity(n_logit, d, vocab_size);
            for (idx, &u) in active_logit_u.iter().enumerate() {
                self.rmsnorm(
                    &bws.x[u * d..(u + 1) * d],
                    self.off_norm_final,
                    &mut bws.h_logits[idx * d..(idx + 1) * d],
                );
            }

            const LOGIT_CHUNK: usize = 64;
            let mut c0 = 0usize;
            while c0 < n_logit {
                let c1 = (c0 + LOGIT_CHUNK).min(n_logit);
                let clen = c1 - c0;
                self.gemm_all(
                    self.tok_emb,
                    &bws.h_logits[c0 * d..c1 * d],
                    clen,
                    &mut bws.logits_chunk[..clen * vocab_size],
                    vocab_size,
                    use_pool,
                );
                for local_i in 0..clen {
                    let u = active_logit_u[c0 + local_i];
                    let t_idx = batch_trie[u];
                    let logits_row =
                        &bws.logits_chunk[local_i * vocab_size..(local_i + 1) * vocab_size];
                    let mut max_v = f32::NEG_INFINITY;
                    for &v in logits_row {
                        if v > max_v {
                            max_v = v;
                        }
                    }
                    let mut sum_exp = 0.0f64;
                    for &v in logits_row {
                        sum_exp += ((v - max_v) as f64).exp();
                    }
                    let lse = (max_v as f64) + sum_exp.ln();
                    if u == start_logit && can_store_kv {
                        cache.cached_prefix_logits.resize(vocab_size, 0.0);
                        for v_id in 0..vocab_size {
                            cache.cached_prefix_logits[v_id] =
                                ((logits_row[v_id] as f64) - lse) as f32;
                        }
                    }
                    let base_lp = node_lp[t_idx];
                    let base_min = node_min_lp[t_idx];
                    for &(ctok, c_trie) in &nodes[t_idx].children {
                        let edge_lp = ((logits_row[ctok as usize] as f64) - lse) as f32;
                        node_lp[c_trie] = base_lp + edge_lp;
                        node_min_lp[c_trie] = if t_idx == 0 {
                            edge_lp
                        } else {
                            base_min.min(edge_lp)
                        };
                    }
                    if fast_relative && t_idx == 0 && nodes[0].children.len() == 1 {
                        let mut cur = nodes[0].children[0].1;
                        while on_common_trunk[cur] {
                            let c_trie = nodes[cur].children[0].1;
                            node_lp[c_trie] = node_lp[cur];
                            node_min_lp[c_trie] = node_min_lp[cur];
                            cur = c_trie;
                        }
                    }
                }
                c0 = c1;
            }
            if can_store_kv {
                cache.cached_prefix_toks = full_pref_toks;
                cache.cached_adapter_sig = adapter_sig;
            }
        }

        for (t_idx, nd) in nodes.iter().enumerate() {
            let pair = (node_lp[t_idx], node_min_lp[t_idx]);
            for &ci in &nd.terminates {
                out_scores[ci] = pair;
            }
        }
        out_scores
    }

    pub fn alloc_kv_cache(&self) -> RlnmKvCache {
        let kv_len = self.cfg.n_layers * self.cfg.max_seq_len * self.cfg.d_model;
        RlnmKvCache {
            k_cache: vec![0.0; kv_len],
            v_cache: vec![0.0; kv_len],
            cached_prefix_toks: Vec::new(),
            cached_prefix_logits: Vec::new(),
            cached_adapter_sig: 0,
            ws: WorkSpace {
                x: vec![0.0; self.cfg.d_model],
                h: vec![0.0; self.cfg.d_model],
                q: vec![0.0; self.cfg.d_model],
                k: vec![0.0; self.cfg.d_model],
                v: vec![0.0; self.cfg.d_model],
                attn_out: vec![0.0; self.cfg.d_model],
                attn_scores: vec![0.0; self.cfg.max_seq_len],
                gate: vec![0.0; self.cfg.d_ff],
                up: vec![0.0; self.cfg.d_ff],
                logits: vec![0.0; self.cfg.vocab_size],
            },
            bws: BatchWorkSpace::default(),
        }
    }
}

struct WorkSpace {
    x: Vec<f32>,
    h: Vec<f32>,
    q: Vec<f32>,
    k: Vec<f32>,
    v: Vec<f32>,
    attn_out: Vec<f32>,
    attn_scores: Vec<f32>,
    gate: Vec<f32>,
    up: Vec<f32>,
    logits: Vec<f32>,
}

#[derive(Default)]
struct BatchWorkSpace {
    x: Vec<f32>,
    h: Vec<f32>,
    q: Vec<f32>,
    k: Vec<f32>,
    v: Vec<f32>,
    attn_out: Vec<f32>,
    gate: Vec<f32>,
    up: Vec<f32>,
    h_logits: Vec<f32>,
    logits_chunk: Vec<f32>,
}

impl BatchWorkSpace {
    fn ensure_capacity(&mut self, batch: usize, d: usize, f: usize, _vocab_size: usize) {
        let bd = batch * d;
        let bf = batch * f;
        if self.x.len() < bd {
            self.x.resize(bd, 0.0);
        }
        if self.h.len() < bd {
            self.h.resize(bd, 0.0);
        }
        if self.q.len() < bd {
            self.q.resize(bd, 0.0);
        }
        if self.k.len() < bd {
            self.k.resize(bd, 0.0);
        }
        if self.v.len() < bd {
            self.v.resize(bd, 0.0);
        }
        if self.attn_out.len() < bd {
            self.attn_out.resize(bd, 0.0);
        }
        if self.gate.len() < bf {
            self.gate.resize(bf, 0.0);
        }
        if self.up.len() < bf {
            self.up.resize(bf, 0.0);
        }
    }

    fn ensure_logit_capacity(&mut self, n_logit: usize, d: usize, vocab_size: usize) {
        let ld = n_logit * d;
        if self.h_logits.len() < ld {
            self.h_logits.resize(ld, 0.0);
        }
        let chunk_elems = n_logit.min(64) * vocab_size;
        if self.logits_chunk.len() < chunk_elems {
            self.logits_chunk.resize(chunk_elems, 0.0);
        }
    }
}

pub struct RlnmKvCache {
    k_cache: Vec<f32>,
    v_cache: Vec<f32>,
    cached_prefix_toks: Vec<u32>,
    cached_prefix_logits: Vec<f32>,
    cached_adapter_sig: u64,
    ws: WorkSpace,
    bws: BatchWorkSpace,
}

#[derive(Clone, Copy)]
enum TaskKind {
    None,
    Matvec {
        mat: QuantMatrixSlice,
        x_ptr: *const f32,
        out_ptr: *mut f32,
    },
    Qkv {
        wq: QuantMatrixSlice,
        wk: QuantMatrixSlice,
        wv: QuantMatrixSlice,
        x_ptr: *const f32,
        q_ptr: *mut f32,
        k_ptr: *mut f32,
        v_ptr: *mut f32,
    },
    GateUp {
        wg: QuantMatrixSlice,
        wu: QuantMatrixSlice,
        x_ptr: *const f32,
        g_ptr: *mut f32,
        u_ptr: *mut f32,
    },
    Gemm {
        mat: QuantMatrixSlice,
        x_ptr: *const f32,
        y_ptr: *mut f32,
        batch: usize,
        out_stride: usize,
    },
    GemmQkv {
        wq: QuantMatrixSlice,
        wk: QuantMatrixSlice,
        wv: QuantMatrixSlice,
        x_ptr: *const f32,
        q_ptr: *mut f32,
        k_ptr: *mut f32,
        v_ptr: *mut f32,
        batch: usize,
    },
    GemmGateUp {
        wg: QuantMatrixSlice,
        wu: QuantMatrixSlice,
        x_ptr: *const f32,
        g_ptr: *mut f32,
        u_ptr: *mut f32,
        batch: usize,
    },
    TreeAttn {
        q_ptr: *const f32,
        k_ptr: *const f32,
        v_ptr: *const f32,
        out_ptr: *mut f32,
        anc_off_ptr: *const usize,
        anc_list_ptr: *const usize,
        batch: usize,
        kv_rows: usize,
        anc_total: usize,
    },
}

unsafe impl Send for TaskKind {}
unsafe impl Sync for TaskKind {}

struct PoolShared {
    epoch: AtomicUsize,
    done_count: AtomicUsize,
    stop: AtomicBool,
    sleepers: AtomicUsize,
    model_ptr: AtomicUsize,
    task: std::cell::UnsafeCell<TaskKind>,
    sleep_mu: Mutex<()>,
    cond: Condvar,
}

unsafe impl Sync for PoolShared {}

/// 專為單筆即時重排設計之無鎖自旋屏障與持久執行緒池（零請求內互斥鎖爭奪）
pub struct RlnmThreadPool {
    n_threads: usize,
    shared: Arc<PoolShared>,
    handles: Vec<JoinHandle<()>>,
    exec_lock: Mutex<()>,
}

#[inline]
fn align16_partition(rows: usize, tid: usize, total_workers: usize) -> (usize, usize) {
    let blocks = (rows + 15) / 16;
    let r0 = ((blocks * tid) / total_workers) * 16;
    let r1 = (((blocks * (tid + 1)) / total_workers) * 16).min(rows);
    (r0.min(rows), r1)
}

impl RlnmThreadPool {
    pub fn new(n_threads: usize) -> Self {
        let n_threads = n_threads.clamp(1, 16);
        let shared = Arc::new(PoolShared {
            epoch: AtomicUsize::new(0),
            done_count: AtomicUsize::new(0),
            stop: AtomicBool::new(false),
            sleepers: AtomicUsize::new(0),
            model_ptr: AtomicUsize::new(0),
            task: std::cell::UnsafeCell::new(TaskKind::None),
            sleep_mu: Mutex::new(()),
            cond: Condvar::new(),
        });
        let mut handles = Vec::with_capacity(n_threads.saturating_sub(1));
        for tid in 1..n_threads {
            let sh = Arc::clone(&shared);
            handles.push(thread::spawn(move || {
                let mut seen_epoch = 0usize;
                loop {
                    let mut got = false;
                    for _ in 0..8192 {
                        if sh.stop.load(Ordering::Acquire) {
                            return;
                        }
                        let cur = sh.epoch.load(Ordering::Acquire);
                        if cur != seen_epoch {
                            seen_epoch = cur;
                            got = true;
                            break;
                        }
                        std::hint::spin_loop();
                    }
                    if !got {
                        let mut guard = sh.sleep_mu.lock().unwrap_or_else(|e| e.into_inner());
                        sh.sleepers.fetch_add(1, Ordering::SeqCst);
                        while sh.epoch.load(Ordering::SeqCst) == seen_epoch
                            && !sh.stop.load(Ordering::SeqCst)
                        {
                            guard = sh.cond.wait(guard).unwrap_or_else(|e| e.into_inner());
                        }
                        sh.sleepers.fetch_sub(1, Ordering::SeqCst);
                        if sh.stop.load(Ordering::Acquire) {
                            return;
                        }
                        seen_epoch = sh.epoch.load(Ordering::Acquire);
                    }
                    if sh.stop.load(Ordering::Acquire) {
                        return;
                    }
                    // SAFETY: 主執行緒於寫入 task 與 model_ptr 後才以 SeqCst 遞增 epoch，並等待全部 worker 遞增 done_count 才覆寫下一次任務。
                    let task = unsafe { *sh.task.get() };
                    let mptr = sh.model_ptr.load(Ordering::Acquire) as *const RlnmModel;
                    if !mptr.is_null() {
                        let model = unsafe { &*mptr };
                        Self::execute_slice(model, task, tid, n_threads);
                    }
                    sh.done_count.fetch_add(1, Ordering::Release);
                }
            }));
        }
        Self {
            n_threads,
            shared,
            handles,
            exec_lock: Mutex::new(()),
        }
    }

    #[inline]
    pub fn num_workers(&self) -> usize {
        self.n_threads
    }

    fn execute_slice(model: &RlnmModel, task: TaskKind, tid: usize, total_workers: usize) {
        match task {
            TaskKind::None => {}
            TaskKind::Matvec { mat, x_ptr, out_ptr } => {
                let (r0, r1) = align16_partition(mat.rows, tid, total_workers);
                if r1 > r0 {
                    let x = unsafe { std::slice::from_raw_parts(x_ptr, mat.cols) };
                    let out = unsafe { std::slice::from_raw_parts_mut(out_ptr.add(r0), r1 - r0) };
                    model.matvec_range(mat, x, r0, out);
                }
            }
            TaskKind::Qkv {
                wq,
                wk,
                wv,
                x_ptr,
                q_ptr,
                k_ptr,
                v_ptr,
            } => {
                let d = wq.rows;
                let (g0, g1) = align16_partition(d * 3, tid, total_workers);
                let x = unsafe { std::slice::from_raw_parts(x_ptr, wq.cols) };
                for (mat, dst_ptr, base) in [(wq, q_ptr, 0usize), (wk, k_ptr, d), (wv, v_ptr, d * 2)] {
                    let s0 = g0.max(base);
                    let s1 = g1.min(base + d);
                    if s1 > s0 {
                        let r0 = s0 - base;
                        let r1 = s1 - base;
                        let out = unsafe { std::slice::from_raw_parts_mut(dst_ptr.add(r0), r1 - r0) };
                        model.matvec_range(mat, x, r0, out);
                    }
                }
            }
            TaskKind::GateUp {
                wg,
                wu,
                x_ptr,
                g_ptr,
                u_ptr,
            } => {
                let f = wg.rows;
                let (g0, g1) = align16_partition(f * 2, tid, total_workers);
                let x = unsafe { std::slice::from_raw_parts(x_ptr, wg.cols) };
                for (mat, dst_ptr, base) in [(wg, g_ptr, 0usize), (wu, u_ptr, f)] {
                    let s0 = g0.max(base);
                    let s1 = g1.min(base + f);
                    if s1 > s0 {
                        let r0 = s0 - base;
                        let r1 = s1 - base;
                        let out = unsafe { std::slice::from_raw_parts_mut(dst_ptr.add(r0), r1 - r0) };
                        model.matvec_range(mat, x, r0, out);
                    }
                }
            }
            TaskKind::Gemm {
                mat,
                x_ptr,
                y_ptr,
                batch,
                out_stride,
            } => {
                let (r0, r1) = align16_partition(mat.rows, tid, total_workers);
                if r1 > r0 {
                    let x = unsafe { std::slice::from_raw_parts(x_ptr, batch * mat.cols) };
                    let y = unsafe { std::slice::from_raw_parts_mut(y_ptr, batch * out_stride) };
                    model.gemm_range(mat, x, batch, r0, r1, y, out_stride);
                }
            }
            TaskKind::GemmQkv {
                wq,
                wk,
                wv,
                x_ptr,
                q_ptr,
                k_ptr,
                v_ptr,
                batch,
            } => {
                let d = wq.rows;
                let (g0, g1) = align16_partition(d * 3, tid, total_workers);
                let x = unsafe { std::slice::from_raw_parts(x_ptr, batch * wq.cols) };
                for (mat, dst_ptr, base) in [(wq, q_ptr, 0usize), (wk, k_ptr, d), (wv, v_ptr, d * 2)] {
                    let s0 = g0.max(base);
                    let s1 = g1.min(base + d);
                    if s1 > s0 {
                        let r0 = s0 - base;
                        let r1 = s1 - base;
                        let y = unsafe { std::slice::from_raw_parts_mut(dst_ptr, batch * d) };
                        model.gemm_range(mat, x, batch, r0, r1, y, d);
                    }
                }
            }
            TaskKind::GemmGateUp {
                wg,
                wu,
                x_ptr,
                g_ptr,
                u_ptr,
                batch,
            } => {
                let f = wg.rows;
                let (g0, g1) = align16_partition(f * 2, tid, total_workers);
                let x = unsafe { std::slice::from_raw_parts(x_ptr, batch * wg.cols) };
                for (mat, dst_ptr, base) in [(wg, g_ptr, 0usize), (wu, u_ptr, f)] {
                    let s0 = g0.max(base);
                    let s1 = g1.min(base + f);
                    if s1 > s0 {
                        let r0 = s0 - base;
                        let r1 = s1 - base;
                        let y = unsafe { std::slice::from_raw_parts_mut(dst_ptr, batch * f) };
                        model.gemm_range(mat, x, batch, r0, r1, y, f);
                    }
                }
            }
            TaskKind::TreeAttn {
                q_ptr,
                k_ptr,
                v_ptr,
                out_ptr,
                anc_off_ptr,
                anc_list_ptr,
                batch,
                kv_rows,
                anc_total,
            } => {
                let u0 = (batch * tid) / total_workers;
                let u1 = (batch * (tid + 1)) / total_workers;
                if u1 > u0 {
                    let d = model.cfg.d_model;
                    let q = unsafe { std::slice::from_raw_parts(q_ptr, batch * d) };
                    let k = unsafe { std::slice::from_raw_parts(k_ptr, kv_rows * d) };
                    let v = unsafe { std::slice::from_raw_parts(v_ptr, kv_rows * d) };
                    let out = unsafe { std::slice::from_raw_parts_mut(out_ptr, batch * d) };
                    let anc_off = unsafe { std::slice::from_raw_parts(anc_off_ptr, batch + 1) };
                    let anc_list = unsafe { std::slice::from_raw_parts(anc_list_ptr, anc_total) };
                    model.tree_attn_range(q, k, v, out, anc_off, anc_list, u0, u1);
                }
            }
        }
    }

    fn run_task(&self, model: &RlnmModel, task: TaskKind) {
        let _guard = self.exec_lock.lock().unwrap_or_else(|e| e.into_inner());
        unsafe {
            *self.shared.task.get() = task;
        }
        self.shared
            .model_ptr
            .store(model as *const RlnmModel as usize, Ordering::Release);
        self.shared.done_count.store(0, Ordering::Relaxed);
        self.shared.epoch.fetch_add(1, Ordering::SeqCst);
        if self.shared.sleepers.load(Ordering::SeqCst) > 0 {
            let _g = self.shared.sleep_mu.lock().unwrap_or_else(|e| e.into_inner());
            self.shared.cond.notify_all();
        }
        Self::execute_slice(model, task, 0, self.n_threads);
        let needed = self.n_threads - 1;
        while self.shared.done_count.load(Ordering::Acquire) < needed {
            std::hint::spin_loop();
        }
        self.shared.model_ptr.store(0, Ordering::Release);
    }

    fn parallel_matvec(&self, model: &RlnmModel, mat: QuantMatrixSlice, x: &[f32], out: &mut [f32]) {
        self.run_task(
            model,
            TaskKind::Matvec {
                mat,
                x_ptr: x.as_ptr(),
                out_ptr: out.as_mut_ptr(),
            },
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn parallel_qkv(
        &self,
        model: &RlnmModel,
        wq: QuantMatrixSlice,
        wk: QuantMatrixSlice,
        wv: QuantMatrixSlice,
        x: &[f32],
        q: &mut [f32],
        k: &mut [f32],
        v: &mut [f32],
    ) {
        self.run_task(
            model,
            TaskKind::Qkv {
                wq,
                wk,
                wv,
                x_ptr: x.as_ptr(),
                q_ptr: q.as_mut_ptr(),
                k_ptr: k.as_mut_ptr(),
                v_ptr: v.as_mut_ptr(),
            },
        );
    }

    fn parallel_gate_up(
        &self,
        model: &RlnmModel,
        wg: QuantMatrixSlice,
        wu: QuantMatrixSlice,
        x: &[f32],
        g: &mut [f32],
        u: &mut [f32],
    ) {
        self.run_task(
            model,
            TaskKind::GateUp {
                wg,
                wu,
                x_ptr: x.as_ptr(),
                g_ptr: g.as_mut_ptr(),
                u_ptr: u.as_mut_ptr(),
            },
        );
    }

    fn parallel_gemm(
        &self,
        model: &RlnmModel,
        mat: QuantMatrixSlice,
        x: &[f32],
        y: &mut [f32],
        batch: usize,
        out_stride: usize,
    ) {
        self.run_task(
            model,
            TaskKind::Gemm {
                mat,
                x_ptr: x.as_ptr(),
                y_ptr: y.as_mut_ptr(),
                batch,
                out_stride,
            },
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn parallel_gemm_qkv(
        &self,
        model: &RlnmModel,
        wq: QuantMatrixSlice,
        wk: QuantMatrixSlice,
        wv: QuantMatrixSlice,
        x: &[f32],
        q: &mut [f32],
        k: &mut [f32],
        v: &mut [f32],
        batch: usize,
    ) {
        self.run_task(
            model,
            TaskKind::GemmQkv {
                wq,
                wk,
                wv,
                x_ptr: x.as_ptr(),
                q_ptr: q.as_mut_ptr(),
                k_ptr: k.as_mut_ptr(),
                v_ptr: v.as_mut_ptr(),
                batch,
            },
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn parallel_gemm_gate_up(
        &self,
        model: &RlnmModel,
        wg: QuantMatrixSlice,
        wu: QuantMatrixSlice,
        x: &[f32],
        g: &mut [f32],
        u: &mut [f32],
        batch: usize,
    ) {
        self.run_task(
            model,
            TaskKind::GemmGateUp {
                wg,
                wu,
                x_ptr: x.as_ptr(),
                g_ptr: g.as_mut_ptr(),
                u_ptr: u.as_mut_ptr(),
                batch,
            },
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn parallel_tree_attn(
        &self,
        model: &RlnmModel,
        q: &[f32],
        k: &[f32],
        v: &[f32],
        out: &mut [f32],
        anc_off: &[usize],
        anc_list: &[usize],
        batch: usize,
        kv_rows: usize,
    ) {
        self.run_task(
            model,
            TaskKind::TreeAttn {
                q_ptr: q.as_ptr(),
                k_ptr: k.as_ptr(),
                v_ptr: v.as_ptr(),
                out_ptr: out.as_mut_ptr(),
                anc_off_ptr: anc_off.as_ptr(),
                anc_list_ptr: anc_list.as_ptr(),
                batch,
                kv_rows,
                anc_total: anc_list.len(),
            },
        );
    }
}

impl Drop for RlnmThreadPool {
    fn drop(&mut self) {
        {
            let _g = self.shared.sleep_mu.lock().unwrap_or_else(|e| e.into_inner());
            self.shared.stop.store(true, Ordering::SeqCst);
            self.shared.cond.notify_all();
        }
        for h in self.handles.drain(..) {
            let _ = h.join();
        }
    }
}

#[inline]
#[cfg_attr(not(test), allow(dead_code))]
fn dot_f32_scalar(a: &[f32], b: &[f32]) -> f32 {
    let n = a.len();
    let mut s0 = 0.0f32;
    let mut s1 = 0.0f32;
    let mut s2 = 0.0f32;
    let mut s3 = 0.0f32;
    let mut i = 0usize;
    while i + 4 <= n {
        s0 += a[i] * b[i];
        s1 += a[i + 1] * b[i + 1];
        s2 += a[i + 2] * b[i + 2];
        s3 += a[i + 3] * b[i + 3];
        i += 4;
    }
    let mut sum = (s0 + s1) + (s2 + s3);
    while i < n {
        sum += a[i] * b[i];
        i += 1;
    }
    sum
}

#[inline]
#[allow(clippy::too_many_arguments)]
#[cfg_attr(not(test), allow(dead_code))]
fn gemm_4x4_f32_scalar(
    w0: &[f32],
    w1: &[f32],
    w2: &[f32],
    w3: &[f32],
    x0: &[f32],
    x1: &[f32],
    x2: &[f32],
    x3: &[f32],
    out_tile: &mut [f32; 16],
) {
    let ws = [w0, w1, w2, w3];
    let xs = [x0, x1, x2, x3];
    for ri in 0..4 {
        for bi in 0..4 {
            out_tile[ri * 4 + bi] = dot_f32_scalar(ws[ri], xs[bi]);
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn dequant_i8_row_avx2(q_row: &[i8], scale: f32, dst: &mut [f32]) {
    use std::arch::x86_64::*;
    let n = q_row.len();
    let qp = q_row.as_ptr();
    let dp = dst.as_mut_ptr();
    let vs = _mm256_set1_ps(scale);
    let mut i = 0usize;
    while i + 16 <= n {
        let q0 = _mm_loadl_epi64(qp.add(i) as *const __m128i);
        let q1 = _mm_loadl_epi64(qp.add(i + 8) as *const __m128i);
        let f0 = _mm256_mul_ps(_mm256_cvtepi32_ps(_mm256_cvtepi8_epi32(q0)), vs);
        let f1 = _mm256_mul_ps(_mm256_cvtepi32_ps(_mm256_cvtepi8_epi32(q1)), vs);
        _mm256_storeu_ps(dp.add(i), f0);
        _mm256_storeu_ps(dp.add(i + 8), f1);
        i += 16;
    }
    while i + 8 <= n {
        let q0 = _mm_loadl_epi64(qp.add(i) as *const __m128i);
        let f0 = _mm256_mul_ps(_mm256_cvtepi32_ps(_mm256_cvtepi8_epi32(q0)), vs);
        _mm256_storeu_ps(dp.add(i), f0);
        i += 8;
    }
    while i < n {
        *dp.add(i) = (*qp.add(i) as f32) * scale;
        i += 1;
    }
}

#[cfg(target_arch = "x86_64")]
#[inline]
#[target_feature(enable = "avx2")]
unsafe fn hsum_ps256(v: std::arch::x86_64::__m256) -> f32 {
    use std::arch::x86_64::*;
    let hi128 = _mm256_extractf128_ps(v, 1);
    let lo128 = _mm256_castps256_ps128(v);
    let s4 = _mm_add_ps(lo128, hi128);
    let s2 = _mm_add_ps(s4, _mm_movehl_ps(s4, s4));
    let s1 = _mm_add_ss(s2, _mm_shuffle_ps(s2, s2, 1));
    _mm_cvtss_f32(s1)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
unsafe fn dot_f32_avx2_fma(a: &[f32], b: &[f32]) -> f32 {
    use std::arch::x86_64::*;
    let n = a.len();
    let ap = a.as_ptr();
    let bp = b.as_ptr();
    let mut acc0 = _mm256_setzero_ps();
    let mut acc1 = _mm256_setzero_ps();
    let mut i = 0usize;
    while i + 16 <= n {
        acc0 = _mm256_fmadd_ps(_mm256_loadu_ps(ap.add(i)), _mm256_loadu_ps(bp.add(i)), acc0);
        acc1 = _mm256_fmadd_ps(_mm256_loadu_ps(ap.add(i + 8)), _mm256_loadu_ps(bp.add(i + 8)), acc1);
        i += 16;
    }
    while i + 8 <= n {
        acc0 = _mm256_fmadd_ps(_mm256_loadu_ps(ap.add(i)), _mm256_loadu_ps(bp.add(i)), acc0);
        i += 8;
    }
    let mut sum = hsum_ps256(_mm256_add_ps(acc0, acc1));
    while i < n {
        sum += (*ap.add(i)) * (*bp.add(i));
        i += 1;
    }
    sum
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
unsafe fn axpy_f32_avx2_fma(alpha: f32, x: &[f32], y: &mut [f32]) {
    use std::arch::x86_64::*;
    let n = x.len();
    let xp = x.as_ptr();
    let yp = y.as_mut_ptr();
    let va = _mm256_set1_ps(alpha);
    let mut i = 0usize;
    while i + 16 <= n {
        let y0 = _mm256_loadu_ps(yp.add(i));
        let y1 = _mm256_loadu_ps(yp.add(i + 8));
        let r0 = _mm256_fmadd_ps(va, _mm256_loadu_ps(xp.add(i)), y0);
        let r1 = _mm256_fmadd_ps(va, _mm256_loadu_ps(xp.add(i + 8)), y1);
        _mm256_storeu_ps(yp.add(i), r0);
        _mm256_storeu_ps(yp.add(i + 8), r1);
        i += 16;
    }
    while i + 8 <= n {
        let y0 = _mm256_loadu_ps(yp.add(i));
        let r0 = _mm256_fmadd_ps(va, _mm256_loadu_ps(xp.add(i)), y0);
        _mm256_storeu_ps(yp.add(i), r0);
        i += 8;
    }
    while i < n {
        *yp.add(i) += alpha * (*xp.add(i));
        i += 1;
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
unsafe fn gemm_2x4_f32_avx2_fma(
    w0: &[f32],
    w1: &[f32],
    x0: &[f32],
    x1: &[f32],
    x2: &[f32],
    x3: &[f32],
    out8: &mut [f32],
) {
    use std::arch::x86_64::*;
    let n = w0.len();
    let (p0, p1) = (w0.as_ptr(), w1.as_ptr());
    let (q0, q1, q2, q3) = (x0.as_ptr(), x1.as_ptr(), x2.as_ptr(), x3.as_ptr());

    let mut c00 = _mm256_setzero_ps();
    let mut c01 = _mm256_setzero_ps();
    let mut c02 = _mm256_setzero_ps();
    let mut c03 = _mm256_setzero_ps();
    let mut c10 = _mm256_setzero_ps();
    let mut c11 = _mm256_setzero_ps();
    let mut c12 = _mm256_setzero_ps();
    let mut c13 = _mm256_setzero_ps();

    let mut k = 0usize;
    while k + 8 <= n {
        let vw0 = _mm256_loadu_ps(p0.add(k));
        let vw1 = _mm256_loadu_ps(p1.add(k));

        let vx0 = _mm256_loadu_ps(q0.add(k));
        c00 = _mm256_fmadd_ps(vw0, vx0, c00);
        c10 = _mm256_fmadd_ps(vw1, vx0, c10);

        let vx1 = _mm256_loadu_ps(q1.add(k));
        c01 = _mm256_fmadd_ps(vw0, vx1, c01);
        c11 = _mm256_fmadd_ps(vw1, vx1, c11);

        let vx2 = _mm256_loadu_ps(q2.add(k));
        c02 = _mm256_fmadd_ps(vw0, vx2, c02);
        c12 = _mm256_fmadd_ps(vw1, vx2, c12);

        let vx3 = _mm256_loadu_ps(q3.add(k));
        c03 = _mm256_fmadd_ps(vw0, vx3, c03);
        c13 = _mm256_fmadd_ps(vw1, vx3, c13);

        k += 8;
    }

    let mut s00 = hsum_ps256(c00);
    let mut s01 = hsum_ps256(c01);
    let mut s02 = hsum_ps256(c02);
    let mut s03 = hsum_ps256(c03);
    let mut s10 = hsum_ps256(c10);
    let mut s11 = hsum_ps256(c11);
    let mut s12 = hsum_ps256(c12);
    let mut s13 = hsum_ps256(c13);

    while k < n {
        let rw0 = *p0.add(k);
        let rw1 = *p1.add(k);
        let rx0 = *q0.add(k);
        let rx1 = *q1.add(k);
        let rx2 = *q2.add(k);
        let rx3 = *q3.add(k);
        s00 += rw0 * rx0;
        s01 += rw0 * rx1;
        s02 += rw0 * rx2;
        s03 += rw0 * rx3;
        s10 += rw1 * rx0;
        s11 += rw1 * rx1;
        s12 += rw1 * rx2;
        s13 += rw1 * rx3;
        k += 1;
    }

    out8[0] = s00;
    out8[1] = s01;
    out8[2] = s02;
    out8[3] = s03;
    out8[4] = s10;
    out8[5] = s11;
    out8[6] = s12;
    out8[7] = s13;
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
unsafe fn gemm_4x1_f32_avx2_fma(
    w0: &[f32],
    w1: &[f32],
    w2: &[f32],
    w3: &[f32],
    x0: &[f32],
    out4: &mut [f32; 4],
) {
    use std::arch::x86_64::*;
    let n = w0.len();
    let (p0, p1, p2, p3) = (w0.as_ptr(), w1.as_ptr(), w2.as_ptr(), w3.as_ptr());
    let xp = x0.as_ptr();
    let mut c0 = _mm256_setzero_ps();
    let mut c1 = _mm256_setzero_ps();
    let mut c2 = _mm256_setzero_ps();
    let mut c3 = _mm256_setzero_ps();
    let mut k = 0usize;
    while k + 8 <= n {
        let vx = _mm256_loadu_ps(xp.add(k));
        c0 = _mm256_fmadd_ps(_mm256_loadu_ps(p0.add(k)), vx, c0);
        c1 = _mm256_fmadd_ps(_mm256_loadu_ps(p1.add(k)), vx, c1);
        c2 = _mm256_fmadd_ps(_mm256_loadu_ps(p2.add(k)), vx, c2);
        c3 = _mm256_fmadd_ps(_mm256_loadu_ps(p3.add(k)), vx, c3);
        k += 8;
    }
    let mut s0 = hsum_ps256(c0);
    let mut s1 = hsum_ps256(c1);
    let mut s2 = hsum_ps256(c2);
    let mut s3 = hsum_ps256(c3);
    while k < n {
        let rx = *xp.add(k);
        s0 += (*p0.add(k)) * rx;
        s1 += (*p1.add(k)) * rx;
        s2 += (*p2.add(k)) * rx;
        s3 += (*p3.add(k)) * rx;
        k += 1;
    }
    out4[0] = s0;
    out4[1] = s1;
    out4[2] = s2;
    out4[3] = s3;
}

#[cfg(target_arch = "x86_64")]
#[inline]
#[target_feature(enable = "avx512f")]
unsafe fn hsum_ps512(v: std::arch::x86_64::__m512) -> f32 {
    use std::arch::x86_64::*;
    let v0 = _mm512_castps512_ps128(v);
    let v1 = _mm512_extractf32x4_ps::<1>(v);
    let v2 = _mm512_extractf32x4_ps::<2>(v);
    let v3 = _mm512_extractf32x4_ps::<3>(v);
    let s4 = _mm_add_ps(_mm_add_ps(v0, v1), _mm_add_ps(v2, v3));
    let s2 = _mm_add_ps(s4, _mm_movehl_ps(s4, s4));
    let s1 = _mm_add_ss(s2, _mm_shuffle_ps(s2, s2, 1));
    _mm_cvtss_f32(s1)
}

#[cfg(target_arch = "x86_64")]
#[allow(clippy::too_many_arguments)]
#[target_feature(enable = "avx512f")]
unsafe fn gemm_4x4_f32_avx512f(
    w0: &[f32],
    w1: &[f32],
    w2: &[f32],
    w3: &[f32],
    x0: &[f32],
    x1: &[f32],
    x2: &[f32],
    x3: &[f32],
    out16: &mut [f32; 16],
) {
    use std::arch::x86_64::*;
    let n = w0.len();
    let (p0, p1, p2, p3) = (w0.as_ptr(), w1.as_ptr(), w2.as_ptr(), w3.as_ptr());
    let (q0, q1, q2, q3) = (x0.as_ptr(), x1.as_ptr(), x2.as_ptr(), x3.as_ptr());

    let mut c00 = _mm512_setzero_ps();
    let mut c01 = _mm512_setzero_ps();
    let mut c02 = _mm512_setzero_ps();
    let mut c03 = _mm512_setzero_ps();
    let mut c10 = _mm512_setzero_ps();
    let mut c11 = _mm512_setzero_ps();
    let mut c12 = _mm512_setzero_ps();
    let mut c13 = _mm512_setzero_ps();
    let mut c20 = _mm512_setzero_ps();
    let mut c21 = _mm512_setzero_ps();
    let mut c22 = _mm512_setzero_ps();
    let mut c23 = _mm512_setzero_ps();
    let mut c30 = _mm512_setzero_ps();
    let mut c31 = _mm512_setzero_ps();
    let mut c32 = _mm512_setzero_ps();
    let mut c33 = _mm512_setzero_ps();

    let mut k = 0usize;
    while k + 16 <= n {
        let vw0 = _mm512_loadu_ps(p0.add(k));
        let vw1 = _mm512_loadu_ps(p1.add(k));
        let vw2 = _mm512_loadu_ps(p2.add(k));
        let vw3 = _mm512_loadu_ps(p3.add(k));

        let vx0 = _mm512_loadu_ps(q0.add(k));
        c00 = _mm512_fmadd_ps(vw0, vx0, c00);
        c10 = _mm512_fmadd_ps(vw1, vx0, c10);
        c20 = _mm512_fmadd_ps(vw2, vx0, c20);
        c30 = _mm512_fmadd_ps(vw3, vx0, c30);

        let vx1 = _mm512_loadu_ps(q1.add(k));
        c01 = _mm512_fmadd_ps(vw0, vx1, c01);
        c11 = _mm512_fmadd_ps(vw1, vx1, c11);
        c21 = _mm512_fmadd_ps(vw2, vx1, c21);
        c31 = _mm512_fmadd_ps(vw3, vx1, c31);

        let vx2 = _mm512_loadu_ps(q2.add(k));
        c02 = _mm512_fmadd_ps(vw0, vx2, c02);
        c12 = _mm512_fmadd_ps(vw1, vx2, c12);
        c22 = _mm512_fmadd_ps(vw2, vx2, c22);
        c32 = _mm512_fmadd_ps(vw3, vx2, c32);

        let vx3 = _mm512_loadu_ps(q3.add(k));
        c03 = _mm512_fmadd_ps(vw0, vx3, c03);
        c13 = _mm512_fmadd_ps(vw1, vx3, c13);
        c23 = _mm512_fmadd_ps(vw2, vx3, c23);
        c33 = _mm512_fmadd_ps(vw3, vx3, c33);

        k += 16;
    }

    let mut s = [
        hsum_ps512(c00), hsum_ps512(c01), hsum_ps512(c02), hsum_ps512(c03),
        hsum_ps512(c10), hsum_ps512(c11), hsum_ps512(c12), hsum_ps512(c13),
        hsum_ps512(c20), hsum_ps512(c21), hsum_ps512(c22), hsum_ps512(c23),
        hsum_ps512(c30), hsum_ps512(c31), hsum_ps512(c32), hsum_ps512(c33),
    ];

    while k < n {
        let rw = [*p0.add(k), *p1.add(k), *p2.add(k), *p3.add(k)];
        let rx = [*q0.add(k), *q1.add(k), *q2.add(k), *q3.add(k)];
        for ri in 0..4 {
            for bi in 0..4 {
                s[ri * 4 + bi] += rw[ri] * rx[bi];
            }
        }
        k += 1;
    }

    *out16 = s;
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f")]
unsafe fn gemm_4x1_f32_avx512f(
    w0: &[f32],
    w1: &[f32],
    w2: &[f32],
    w3: &[f32],
    x0: &[f32],
    out4: &mut [f32; 4],
) {
    use std::arch::x86_64::*;
    let n = w0.len();
    let (p0, p1, p2, p3) = (w0.as_ptr(), w1.as_ptr(), w2.as_ptr(), w3.as_ptr());
    let xp = x0.as_ptr();
    let mut c0 = _mm512_setzero_ps();
    let mut c1 = _mm512_setzero_ps();
    let mut c2 = _mm512_setzero_ps();
    let mut c3 = _mm512_setzero_ps();
    let mut k = 0usize;
    while k + 16 <= n {
        let vx = _mm512_loadu_ps(xp.add(k));
        c0 = _mm512_fmadd_ps(_mm512_loadu_ps(p0.add(k)), vx, c0);
        c1 = _mm512_fmadd_ps(_mm512_loadu_ps(p1.add(k)), vx, c1);
        c2 = _mm512_fmadd_ps(_mm512_loadu_ps(p2.add(k)), vx, c2);
        c3 = _mm512_fmadd_ps(_mm512_loadu_ps(p3.add(k)), vx, c3);
        k += 16;
    }
    let mut s0 = hsum_ps512(c0);
    let mut s1 = hsum_ps512(c1);
    let mut s2 = hsum_ps512(c2);
    let mut s3 = hsum_ps512(c3);
    while k < n {
        let rx = *xp.add(k);
        s0 += (*p0.add(k)) * rx;
        s1 += (*p1.add(k)) * rx;
        s2 += (*p2.add(k)) * rx;
        s3 += (*p3.add(k)) * rx;
        k += 1;
    }
    out4[0] = s0;
    out4[1] = s1;
    out4[2] = s2;
    out4[3] = s3;
}

#[inline]
#[cfg_attr(not(test), allow(dead_code))]
fn dot_i8_f32_scalar(q: &[i8], x: &[f32]) -> f32 {
    let mut s0 = 0.0f32;
    let mut s1 = 0.0f32;
    let mut s2 = 0.0f32;
    let mut s3 = 0.0f32;
    let mut i = 0usize;
    let n = q.len();
    while i + 4 <= n {
        s0 += (q[i] as f32) * x[i];
        s1 += (q[i + 1] as f32) * x[i + 1];
        s2 += (q[i + 2] as f32) * x[i + 2];
        s3 += (q[i + 3] as f32) * x[i + 3];
        i += 4;
    }
    let mut sum = s0 + s1 + s2 + s3;
    while i < n {
        sum += (q[i] as f32) * x[i];
        i += 1;
    }
    sum
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
unsafe fn dot_i8_f32_avx2_fma(q: &[i8], x: &[f32]) -> f32 {
    use std::arch::x86_64::*;
    let n = q.len();
    let qp = q.as_ptr();
    let xp = x.as_ptr();
    let mut acc0 = _mm256_setzero_ps();
    let mut acc1 = _mm256_setzero_ps();
    let mut acc2 = _mm256_setzero_ps();
    let mut acc3 = _mm256_setzero_ps();
    let mut i = 0usize;

    while i + 32 <= n {
        let q0 = _mm_loadl_epi64(qp.add(i) as *const __m128i);
        let q1 = _mm_loadl_epi64(qp.add(i + 8) as *const __m128i);
        let q2 = _mm_loadl_epi64(qp.add(i + 16) as *const __m128i);
        let q3 = _mm_loadl_epi64(qp.add(i + 24) as *const __m128i);

        let f0 = _mm256_cvtepi32_ps(_mm256_cvtepi8_epi32(q0));
        let f1 = _mm256_cvtepi32_ps(_mm256_cvtepi8_epi32(q1));
        let f2 = _mm256_cvtepi32_ps(_mm256_cvtepi8_epi32(q2));
        let f3 = _mm256_cvtepi32_ps(_mm256_cvtepi8_epi32(q3));

        let x0 = _mm256_loadu_ps(xp.add(i));
        let x1 = _mm256_loadu_ps(xp.add(i + 8));
        let x2 = _mm256_loadu_ps(xp.add(i + 16));
        let x3 = _mm256_loadu_ps(xp.add(i + 24));

        acc0 = _mm256_fmadd_ps(f0, x0, acc0);
        acc1 = _mm256_fmadd_ps(f1, x1, acc1);
        acc2 = _mm256_fmadd_ps(f2, x2, acc2);
        acc3 = _mm256_fmadd_ps(f3, x3, acc3);
        i += 32;
    }

    while i + 8 <= n {
        let q0 = _mm_loadl_epi64(qp.add(i) as *const __m128i);
        let f0 = _mm256_cvtepi32_ps(_mm256_cvtepi8_epi32(q0));
        let x0 = _mm256_loadu_ps(xp.add(i));
        acc0 = _mm256_fmadd_ps(f0, x0, acc0);
        i += 8;
    }

    let sum8 = _mm256_add_ps(_mm256_add_ps(acc0, acc1), _mm256_add_ps(acc2, acc3));
    let mut sum = hsum_ps256(sum8);

    while i < n {
        sum += (*qp.add(i) as f32) * *xp.add(i);
        i += 1;
    }
    sum
}

#[cfg(target_arch = "aarch64")]
unsafe fn dequant_i8_row_neon(q_row: &[i8], scale: f32, dst: &mut [f32]) {
    use std::arch::aarch64::*;
    let n = q_row.len().min(dst.len());
    let qp = q_row.as_ptr();
    let dp = dst.as_mut_ptr();
    let vs = vdupq_n_f32(scale);
    let mut i = 0usize;

    while i + 16 <= n {
        let q16 = vld1q_s8(qp.add(i));
        let lo16 = vmovl_s8(vget_low_s8(q16));
        let hi16 = vmovl_s8(vget_high_s8(q16));

        let f0 = vmulq_f32(vcvtq_f32_s32(vmovl_s16(vget_low_s16(lo16))), vs);
        let f1 = vmulq_f32(vcvtq_f32_s32(vmovl_s16(vget_high_s16(lo16))), vs);
        let f2 = vmulq_f32(vcvtq_f32_s32(vmovl_s16(vget_low_s16(hi16))), vs);
        let f3 = vmulq_f32(vcvtq_f32_s32(vmovl_s16(vget_high_s16(hi16))), vs);

        vst1q_f32(dp.add(i), f0);
        vst1q_f32(dp.add(i + 4), f1);
        vst1q_f32(dp.add(i + 8), f2);
        vst1q_f32(dp.add(i + 12), f3);
        i += 16;
    }
    while i + 8 <= n {
        let lo16 = vmovl_s8(vld1_s8(qp.add(i)));
        let f0 = vmulq_f32(vcvtq_f32_s32(vmovl_s16(vget_low_s16(lo16))), vs);
        let f1 = vmulq_f32(vcvtq_f32_s32(vmovl_s16(vget_high_s16(lo16))), vs);
        vst1q_f32(dp.add(i), f0);
        vst1q_f32(dp.add(i + 4), f1);
        i += 8;
    }
    while i < n {
        *dp.add(i) = (*qp.add(i) as f32) * scale;
        i += 1;
    }
}

#[cfg(target_arch = "aarch64")]
unsafe fn dot_i8_f32_neon(q: &[i8], x: &[f32]) -> f32 {
    use std::arch::aarch64::*;
    let n = q.len().min(x.len());
    let qp = q.as_ptr();
    let xp = x.as_ptr();
    let mut acc0 = vdupq_n_f32(0.0);
    let mut acc1 = vdupq_n_f32(0.0);
    let mut acc2 = vdupq_n_f32(0.0);
    let mut acc3 = vdupq_n_f32(0.0);
    let mut i = 0usize;

    while i + 16 <= n {
        let q16 = vld1q_s8(qp.add(i));
        let lo16 = vmovl_s8(vget_low_s8(q16));
        let hi16 = vmovl_s8(vget_high_s8(q16));

        let w0 = vcvtq_f32_s32(vmovl_s16(vget_low_s16(lo16)));
        let w1 = vcvtq_f32_s32(vmovl_s16(vget_high_s16(lo16)));
        let w2 = vcvtq_f32_s32(vmovl_s16(vget_low_s16(hi16)));
        let w3 = vcvtq_f32_s32(vmovl_s16(vget_high_s16(hi16)));

        acc0 = vfmaq_f32(acc0, w0, vld1q_f32(xp.add(i)));
        acc1 = vfmaq_f32(acc1, w1, vld1q_f32(xp.add(i + 4)));
        acc2 = vfmaq_f32(acc2, w2, vld1q_f32(xp.add(i + 8)));
        acc3 = vfmaq_f32(acc3, w3, vld1q_f32(xp.add(i + 12)));
        i += 16;
    }
    while i + 8 <= n {
        let lo16 = vmovl_s8(vld1_s8(qp.add(i)));
        let w0 = vcvtq_f32_s32(vmovl_s16(vget_low_s16(lo16)));
        let w1 = vcvtq_f32_s32(vmovl_s16(vget_high_s16(lo16)));
        acc0 = vfmaq_f32(acc0, w0, vld1q_f32(xp.add(i)));
        acc1 = vfmaq_f32(acc1, w1, vld1q_f32(xp.add(i + 4)));
        i += 8;
    }
    let sum4 = vaddq_f32(vaddq_f32(acc0, acc1), vaddq_f32(acc2, acc3));
    let mut sum = vaddvq_f32(sum4);
    while i < n {
        sum += (*qp.add(i) as f32) * (*xp.add(i));
        i += 1;
    }
    sum
}

#[cfg(target_arch = "aarch64")]
unsafe fn dot_f32_neon(a: &[f32], b: &[f32]) -> f32 {
    use std::arch::aarch64::*;
    let n = a.len().min(b.len());
    let ap = a.as_ptr();
    let bp = b.as_ptr();
    let mut acc0 = vdupq_n_f32(0.0);
    let mut acc1 = vdupq_n_f32(0.0);
    let mut acc2 = vdupq_n_f32(0.0);
    let mut acc3 = vdupq_n_f32(0.0);
    let mut i = 0usize;

    while i + 16 <= n {
        acc0 = vfmaq_f32(acc0, vld1q_f32(ap.add(i)), vld1q_f32(bp.add(i)));
        acc1 = vfmaq_f32(acc1, vld1q_f32(ap.add(i + 4)), vld1q_f32(bp.add(i + 4)));
        acc2 = vfmaq_f32(acc2, vld1q_f32(ap.add(i + 8)), vld1q_f32(bp.add(i + 8)));
        acc3 = vfmaq_f32(acc3, vld1q_f32(ap.add(i + 12)), vld1q_f32(bp.add(i + 12)));
        i += 16;
    }
    while i + 4 <= n {
        acc0 = vfmaq_f32(acc0, vld1q_f32(ap.add(i)), vld1q_f32(bp.add(i)));
        i += 4;
    }
    let sum4 = vaddq_f32(vaddq_f32(acc0, acc1), vaddq_f32(acc2, acc3));
    let mut sum = vaddvq_f32(sum4);
    while i < n {
        sum += (*ap.add(i)) * (*bp.add(i));
        i += 1;
    }
    sum
}

#[cfg(target_arch = "aarch64")]
unsafe fn axpy_f32_neon(alpha: f32, x: &[f32], y: &mut [f32]) {
    use std::arch::aarch64::*;
    let n = x.len().min(y.len());
    let xp = x.as_ptr();
    let yp = y.as_mut_ptr();
    let va = vdupq_n_f32(alpha);
    let mut i = 0usize;

    while i + 16 <= n {
        let r0 = vfmaq_f32(vld1q_f32(yp.add(i)), va, vld1q_f32(xp.add(i)));
        let r1 = vfmaq_f32(vld1q_f32(yp.add(i + 4)), va, vld1q_f32(xp.add(i + 4)));
        let r2 = vfmaq_f32(vld1q_f32(yp.add(i + 8)), va, vld1q_f32(xp.add(i + 8)));
        let r3 = vfmaq_f32(vld1q_f32(yp.add(i + 12)), va, vld1q_f32(xp.add(i + 12)));
        vst1q_f32(yp.add(i), r0);
        vst1q_f32(yp.add(i + 4), r1);
        vst1q_f32(yp.add(i + 8), r2);
        vst1q_f32(yp.add(i + 12), r3);
        i += 16;
    }
    while i + 4 <= n {
        let r0 = vfmaq_f32(vld1q_f32(yp.add(i)), va, vld1q_f32(xp.add(i)));
        vst1q_f32(yp.add(i), r0);
        i += 4;
    }
    while i < n {
        *yp.add(i) += alpha * (*xp.add(i));
        i += 1;
    }
}

#[cfg(target_arch = "aarch64")]
#[allow(clippy::too_many_arguments)]
unsafe fn gemm_4x4_f32_neon(
    w0: &[f32],
    w1: &[f32],
    w2: &[f32],
    w3: &[f32],
    x0: &[f32],
    x1: &[f32],
    x2: &[f32],
    x3: &[f32],
    out16: &mut [f32; 16],
) {
    use std::arch::aarch64::*;
    let n = w0.len();
    let (p0, p1, p2, p3) = (w0.as_ptr(), w1.as_ptr(), w2.as_ptr(), w3.as_ptr());
    let (q0, q1, q2, q3) = (x0.as_ptr(), x1.as_ptr(), x2.as_ptr(), x3.as_ptr());

    let mut c00 = vdupq_n_f32(0.0);
    let mut c01 = vdupq_n_f32(0.0);
    let mut c02 = vdupq_n_f32(0.0);
    let mut c03 = vdupq_n_f32(0.0);
    let mut c10 = vdupq_n_f32(0.0);
    let mut c11 = vdupq_n_f32(0.0);
    let mut c12 = vdupq_n_f32(0.0);
    let mut c13 = vdupq_n_f32(0.0);
    let mut c20 = vdupq_n_f32(0.0);
    let mut c21 = vdupq_n_f32(0.0);
    let mut c22 = vdupq_n_f32(0.0);
    let mut c23 = vdupq_n_f32(0.0);
    let mut c30 = vdupq_n_f32(0.0);
    let mut c31 = vdupq_n_f32(0.0);
    let mut c32 = vdupq_n_f32(0.0);
    let mut c33 = vdupq_n_f32(0.0);

    let mut k = 0usize;
    while k + 4 <= n {
        let vw0 = vld1q_f32(p0.add(k));
        let vw1 = vld1q_f32(p1.add(k));
        let vw2 = vld1q_f32(p2.add(k));
        let vw3 = vld1q_f32(p3.add(k));

        let vx0 = vld1q_f32(q0.add(k));
        c00 = vfmaq_f32(c00, vw0, vx0);
        c10 = vfmaq_f32(c10, vw1, vx0);
        c20 = vfmaq_f32(c20, vw2, vx0);
        c30 = vfmaq_f32(c30, vw3, vx0);

        let vx1 = vld1q_f32(q1.add(k));
        c01 = vfmaq_f32(c01, vw0, vx1);
        c11 = vfmaq_f32(c11, vw1, vx1);
        c21 = vfmaq_f32(c21, vw2, vx1);
        c31 = vfmaq_f32(c31, vw3, vx1);

        let vx2 = vld1q_f32(q2.add(k));
        c02 = vfmaq_f32(c02, vw0, vx2);
        c12 = vfmaq_f32(c12, vw1, vx2);
        c22 = vfmaq_f32(c22, vw2, vx2);
        c32 = vfmaq_f32(c32, vw3, vx2);

        let vx3 = vld1q_f32(q3.add(k));
        c03 = vfmaq_f32(c03, vw0, vx3);
        c13 = vfmaq_f32(c13, vw1, vx3);
        c23 = vfmaq_f32(c23, vw2, vx3);
        c33 = vfmaq_f32(c33, vw3, vx3);

        k += 4;
    }

    let mut s = [
        vaddvq_f32(c00), vaddvq_f32(c01), vaddvq_f32(c02), vaddvq_f32(c03),
        vaddvq_f32(c10), vaddvq_f32(c11), vaddvq_f32(c12), vaddvq_f32(c13),
        vaddvq_f32(c20), vaddvq_f32(c21), vaddvq_f32(c22), vaddvq_f32(c23),
        vaddvq_f32(c30), vaddvq_f32(c31), vaddvq_f32(c32), vaddvq_f32(c33),
    ];

    while k < n {
        let rw = [*p0.add(k), *p1.add(k), *p2.add(k), *p3.add(k)];
        let rx = [*q0.add(k), *q1.add(k), *q2.add(k), *q3.add(k)];
        for ri in 0..4 {
            for bi in 0..4 {
                s[ri * 4 + bi] += rw[ri] * rx[bi];
            }
        }
        k += 1;
    }

    *out16 = s;
}

#[cfg(target_arch = "aarch64")]
unsafe fn gemm_4x1_f32_neon(
    w0: &[f32],
    w1: &[f32],
    w2: &[f32],
    w3: &[f32],
    x0: &[f32],
    out4: &mut [f32; 4],
) {
    use std::arch::aarch64::*;
    let n = w0.len();
    let (p0, p1, p2, p3) = (w0.as_ptr(), w1.as_ptr(), w2.as_ptr(), w3.as_ptr());
    let xp = x0.as_ptr();
    let mut c0 = vdupq_n_f32(0.0);
    let mut c1 = vdupq_n_f32(0.0);
    let mut c2 = vdupq_n_f32(0.0);
    let mut c3 = vdupq_n_f32(0.0);
    let mut k = 0usize;
    while k + 4 <= n {
        let vx = vld1q_f32(xp.add(k));
        c0 = vfmaq_f32(c0, vld1q_f32(p0.add(k)), vx);
        c1 = vfmaq_f32(c1, vld1q_f32(p1.add(k)), vx);
        c2 = vfmaq_f32(c2, vld1q_f32(p2.add(k)), vx);
        c3 = vfmaq_f32(c3, vld1q_f32(p3.add(k)), vx);
        k += 4;
    }
    let mut s0 = vaddvq_f32(c0);
    let mut s1 = vaddvq_f32(c1);
    let mut s2 = vaddvq_f32(c2);
    let mut s3 = vaddvq_f32(c3);
    while k < n {
        let rx = *xp.add(k);
        s0 += (*p0.add(k)) * rx;
        s1 += (*p1.add(k)) * rx;
        s2 += (*p2.add(k)) * rx;
        s3 += (*p3.add(k)) * rx;
        k += 1;
    }
    out4[0] = s0;
    out4[1] = s1;
    out4[2] = s2;
    out4[3] = s3;
}

// ============================================================================
// RLNA0001: Decomposable Low-Rank Neural Tensor Factors (Core + Domain)
// ============================================================================

pub const RLNA_MAGIC: &[u8; 8] = b"RLNA0001";
pub const RLNA_VERSION: u32 = 1;
pub const RLNA_HEADER_BYTES: usize = 36;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LowRankProjKind {
    Wq = 0,
    Wv = 1,
    Wo = 2,
    WDown = 3,
}

impl LowRankProjKind {
    pub(crate) fn from_u16(raw: u16) -> Option<Self> {
        match raw {
            0 => Some(Self::Wq),
            1 => Some(Self::Wv),
            2 => Some(Self::Wo),
            3 => Some(Self::WDown),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LowRankProjEntry {
    pub layer_idx: usize,
    pub proj_kind: LowRankProjKind,
    pub rows: usize,
    pub cols: usize,
    pub rank: usize,
    pub u: Vec<f32>,
    pub s: Vec<f32>,
    pub vt: Vec<f32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RlnmLowRankAdapter {
    pub id: String,
    pub kind: String,
    pub default_alpha: f32,
    pub entries: Vec<LowRankProjEntry>,
}

#[derive(Debug, Clone)]
pub struct RlnmNeuralFactorPack {
    pub d_model: usize,
    pub n_layers: usize,
    pub d_ff: usize,
    pub factors: Vec<RlnmLowRankAdapter>,
}

#[inline]
pub fn apply_low_rank_proj_residual(
    entry: &LowRankProjEntry,
    alpha: f32,
    x: &[f32],
    out: &mut [f32],
) {
    let r = entry.rank;
    let rows = entry.rows;
    let cols = entry.cols;
    if r == 0 || alpha == 0.0 || x.len() < cols || out.len() < rows {
        return;
    }
    let mut stack_sz = [0.0f32; 64];
    let mut heap_sz = Vec::new();
    let sz: &mut [f32] = if r <= 64 {
        &mut stack_sz[..r]
    } else {
        heap_sz.resize(r, 0.0);
        &mut heap_sz
    };
    for ri in 0..r {
        let vt_row = &entry.vt[ri * cols..(ri + 1) * cols];
        let mut dot = 0.0f32;
        for c in 0..cols {
            dot += vt_row[c] * x[c];
        }
        sz[ri] = dot * alpha * entry.s[ri];
    }
    for row in 0..rows {
        let u_row = &entry.u[row * r..(row + 1) * r];
        let mut acc = 0.0f32;
        for ri in 0..r {
            acc += u_row[ri] * sz[ri];
        }
        out[row] += acc;
    }
}

pub(crate) fn compute_adapter_signature(adapters: &[(&RlnmLowRankAdapter, f32)]) -> u64 {
    if adapters.is_empty() {
        return 0;
    }
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut any_nonzero = false;
    for &(adp, alpha) in adapters {
        if alpha == 0.0 {
            continue;
        }
        any_nonzero = true;
        for &b in adp.id.as_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        for &b in &alpha.to_le_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
    }
    if any_nonzero {
        h.max(1)
    } else {
        0
    }
}

#[inline]
fn apply_adapters_to_batch(
    adapters: &[(&RlnmLowRankAdapter, f32)],
    layer_idx: usize,
    proj_kind: LowRankProjKind,
    x_batch: &[f32],
    y_batch: &mut [f32],
    batch_n: usize,
    rows: usize,
    cols: usize,
) {
    for &(adp, alpha) in adapters {
        if alpha == 0.0 {
            continue;
        }
        for ent in &adp.entries {
            if ent.layer_idx == layer_idx && ent.proj_kind == proj_kind {
                for m in 0..batch_n {
                    apply_low_rank_proj_residual(
                        ent,
                        alpha,
                        &x_batch[m * cols..(m + 1) * cols],
                        &mut y_batch[m * rows..(m + 1) * rows],
                    );
                }
            }
        }
    }
}

#[inline]
fn read_u16_le(buf: &[u8], off: usize) -> Option<u16> {
    let s = slice_checked(buf, off, 2)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

fn read_f32_vec_cursor(buf: &[u8], off: &mut usize, count: usize) -> io::Result<Vec<f32>> {
    let nbytes = count
        .checked_mul(4)
        .ok_or_else(|| invalid_data("RLNA0001 float length overflow"))?;
    let s = slice_checked(buf, *off, nbytes).ok_or_else(|| invalid_data("RLNA0001 truncated floats"))?;
    let mut out = Vec::with_capacity(count);
    for c in 0..count {
        let b = c * 4;
        out.push(f32::from_le_bytes([s[b], s[b + 1], s[b + 2], s[b + 3]]));
    }
    *off += nbytes;
    Ok(out)
}

impl RlnmNeuralFactorPack {
    pub fn open(path: &Path) -> io::Result<Self> {
        let raw = std::fs::read(path)?;
        Self::from_bytes(&raw)
    }

    /// 自動依魔術位元組讀取 `GLMF0001`（層構式因子）或 `RLNA0001`（相容神經因子包）。
    pub fn open_any(path: &Path) -> io::Result<Self> {
        let raw = std::fs::read(path)?;
        if raw.len() >= 8 && &raw[0..8] == GLMF_MAGIC {
            let glmf = GlmfFactorPack::from_bytes(&raw)?;
            return Ok(Self {
                d_model: glmf.d_model,
                n_layers: glmf.n_layers,
                d_ff: glmf.d_ff,
                factors: glmf.factors.iter().map(|f| f.to_rlnm_adapter()).collect(),
            });
        }
        Self::from_bytes(&raw)
    }

    pub fn from_bytes(raw: &[u8]) -> io::Result<Self> {
        if raw.len() < RLNA_HEADER_BYTES {
            return Err(invalid_data("RLNA0001 header truncated"));
        }
        if &raw[0..8] != RLNA_MAGIC {
            return Err(invalid_data("invalid RLNA0001 magic"));
        }
        let version = read_u32_le(raw, 8).ok_or_else(|| invalid_data("RLNA0001 version truncated"))?;
        if version != RLNA_VERSION {
            return Err(invalid_data("unsupported RLNA0001 version"));
        }
        let n_factors = read_u32_le(raw, 12).ok_or_else(|| invalid_data("RLNA0001 header truncated"))? as usize;
        let d_model = read_u32_le(raw, 16).ok_or_else(|| invalid_data("RLNA0001 header truncated"))? as usize;
        let n_layers = read_u32_le(raw, 20).ok_or_else(|| invalid_data("RLNA0001 header truncated"))? as usize;
        let d_ff = read_u32_le(raw, 24).ok_or_else(|| invalid_data("RLNA0001 header truncated"))? as usize;
        let payload_hash = read_u64_le(raw, 28).ok_or_else(|| invalid_data("RLNA0001 hash truncated"))?;

        let payload = &raw[RLNA_HEADER_BYTES..];
        if fnv1a_64(payload) != payload_hash {
            return Err(invalid_data("RLNA0001 payload FNV-1a checksum mismatch"));
        }

        let mut cur = RLNA_HEADER_BYTES;
        let mut factors = Vec::with_capacity(n_factors);
        for _ in 0..n_factors {
            let id_len = read_u16_le(raw, cur).ok_or_else(|| invalid_data("RLNA0001 factor header truncated"))? as usize;
            let kind_len = read_u16_le(raw, cur + 2).ok_or_else(|| invalid_data("RLNA0001 factor header truncated"))? as usize;
            let default_alpha = read_f32_le(raw, cur + 4).ok_or_else(|| invalid_data("RLNA0001 factor header truncated"))?;
            let n_entries = read_u32_le(raw, cur + 8).ok_or_else(|| invalid_data("RLNA0001 factor header truncated"))? as usize;
            cur += 12;

            let id_bytes = slice_checked(raw, cur, id_len).ok_or_else(|| invalid_data("RLNA0001 factor id truncated"))?;
            let id = std::str::from_utf8(id_bytes)
                .map_err(|_| invalid_data("RLNA0001 invalid factor id utf8"))?
                .to_string();
            cur += id_len;

            let kind_bytes = slice_checked(raw, cur, kind_len).ok_or_else(|| invalid_data("RLNA0001 factor kind truncated"))?;
            let kind = std::str::from_utf8(kind_bytes)
                .map_err(|_| invalid_data("RLNA0001 invalid factor kind utf8"))?
                .to_string();
            cur += kind_len;

            let mut entries = Vec::with_capacity(n_entries);
            for _ in 0..n_entries {
                let layer_idx = read_u16_le(raw, cur).ok_or_else(|| invalid_data("RLNA0001 entry header truncated"))? as usize;
                let proj_raw = read_u16_le(raw, cur + 2).ok_or_else(|| invalid_data("RLNA0001 entry header truncated"))?;
                let proj_kind = LowRankProjKind::from_u16(proj_raw)
                    .ok_or_else(|| invalid_data("RLNA0001 invalid projection kind"))?;
                let rows = read_u32_le(raw, cur + 4).ok_or_else(|| invalid_data("RLNA0001 entry dims truncated"))? as usize;
                let cols = read_u32_le(raw, cur + 8).ok_or_else(|| invalid_data("RLNA0001 entry dims truncated"))? as usize;
                let rank = read_u32_le(raw, cur + 12).ok_or_else(|| invalid_data("RLNA0001 entry dims truncated"))? as usize;
                cur += 16;

                let u = read_f32_vec_cursor(raw, &mut cur, rows * rank)?;
                let s = read_f32_vec_cursor(raw, &mut cur, rank)?;
                let vt = read_f32_vec_cursor(raw, &mut cur, rank * cols)?;
                entries.push(LowRankProjEntry {
                    layer_idx,
                    proj_kind,
                    rows,
                    cols,
                    rank,
                    u,
                    s,
                    vt,
                });
            }
            factors.push(RlnmLowRankAdapter {
                id,
                kind,
                default_alpha,
                entries,
            });
        }

        if cur != raw.len() {
            return Err(invalid_data("RLNA0001 trailing bytes after payload"));
        }

        Ok(Self {
            d_model,
            n_layers,
            d_ff,
            factors,
        })
    }

    pub fn factor_ids(&self) -> Vec<&str> {
        self.factors.iter().map(|f| f.id.as_str()).collect()
    }

    pub fn get_factor(&self, id: &str) -> Option<&RlnmLowRankAdapter> {
        self.factors.iter().find(|f| f.id == id)
    }

    pub fn detach_factor(&mut self, id: &str) -> Option<RlnmLowRankAdapter> {
        let pos = self.factors.iter().position(|f| f.id == id)?;
        Some(self.factors.remove(pos))
    }

    pub fn attach_factor(&mut self, adapter: RlnmLowRankAdapter) {
        if let Some(slot) = self.factors.iter_mut().find(|f| f.id == adapter.id) {
            *slot = adapter;
        } else {
            self.factors.push(adapter);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_synthetic_rlnm_with_max_seq(
        path: &Path,
        vocab: &[&str],
        d_model: usize,
        n_layers: usize,
        n_heads: usize,
        d_ff: usize,
        max_seq_len: usize,
    ) {
        let vocab_size = vocab.len();
        let mut payload = Vec::new();
        let append_aligned = |pay: &mut Vec<u8>, bytes: &[u8]| -> u64 {
            let off = (RLNM_HEADER_BYTES + pay.len()) as u64;
            pay.extend_from_slice(bytes);
            while pay.len() % 8 != 0 {
                pay.push(0);
            }
            off
        };

        let mut str_buf = Vec::new();
        let mut meta_buf = Vec::new();
        for &tok in vocab {
            let tb = tok.as_bytes();
            meta_buf.extend_from_slice(&(str_buf.len() as u32).to_le_bytes());
            meta_buf.extend_from_slice(&(tb.len() as u32).to_le_bytes());
            str_buf.extend_from_slice(tb);
        }
        let off_vocab_meta = append_aligned(&mut payload, &meta_buf);
        let off_vocab_strings = append_aligned(&mut payload, &str_buf);

        let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut next_i8 = || -> i8 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((seed >> 56) as i8).clamp(-100, 100)
        };
        let write_mat = |pay: &mut Vec<u8>, rows: usize, cols: usize, ni8: &mut dyn FnMut() -> i8| {
            let q: Vec<u8> = (0..rows * cols).map(|_| ni8() as u8).collect();
            let s: Vec<u8> = (0..rows).flat_map(|_| 0.015f32.to_le_bytes()).collect();
            let oq = append_aligned(pay, &q);
            let os = append_aligned(pay, &s);
            (oq, os)
        };

        let (off_tok_emb_q, off_tok_emb_s) = write_mat(&mut payload, vocab_size, d_model, &mut next_i8);
        let ones: Vec<u8> = (0..d_model).flat_map(|_| 1.0f32.to_le_bytes()).collect();
        let off_norm_final = append_aligned(&mut payload, &ones);
        let off_layers = (RLNM_HEADER_BYTES + payload.len()) as u64;
        for _ in 0..n_layers {
            append_aligned(&mut payload, &ones);
            append_aligned(&mut payload, &ones);
            write_mat(&mut payload, d_model, d_model, &mut next_i8);
            write_mat(&mut payload, d_model, d_model, &mut next_i8);
            write_mat(&mut payload, d_model, d_model, &mut next_i8);
            write_mat(&mut payload, d_model, d_model, &mut next_i8);
            write_mat(&mut payload, d_ff, d_model, &mut next_i8);
            write_mat(&mut payload, d_ff, d_model, &mut next_i8);
            write_mat(&mut payload, d_model, d_ff, &mut next_i8);
        }

        let total_bytes = (RLNM_HEADER_BYTES + payload.len()) as u64;
        let payload_hash = fnv1a_64(&payload);

        let mut hdr = Vec::with_capacity(RLNM_HEADER_BYTES);
        hdr.extend_from_slice(RLNM_MAGIC);
        hdr.extend_from_slice(&RLNM_VERSION.to_le_bytes());
        hdr.extend_from_slice(&7u32.to_le_bytes());
        hdr.extend_from_slice(&(vocab_size as u32).to_le_bytes());
        hdr.extend_from_slice(&(d_model as u32).to_le_bytes());
        hdr.extend_from_slice(&(n_layers as u32).to_le_bytes());
        hdr.extend_from_slice(&(n_heads as u32).to_le_bytes());
        hdr.extend_from_slice(&(d_ff as u32).to_le_bytes());
        hdr.extend_from_slice(&(max_seq_len as u32).to_le_bytes());
        hdr.extend_from_slice(&10000.0f64.to_le_bytes());
        hdr.extend_from_slice(&0xCAFE_BABEu64.to_le_bytes());
        hdr.extend_from_slice(&1e-5f32.to_le_bytes());
        hdr.extend_from_slice(&0u32.to_le_bytes());
        for v in [
            off_vocab_meta,
            off_vocab_strings,
            off_tok_emb_q,
            off_tok_emb_s,
            off_norm_final,
            off_layers,
            total_bytes,
            payload_hash,
        ] {
            hdr.extend_from_slice(&v.to_le_bytes());
        }
        assert_eq!(hdr.len(), RLNM_HEADER_BYTES);
        let mut full = hdr;
        full.extend_from_slice(&payload);
        std::fs::write(path, full).unwrap();
    }

    fn build_synthetic_rlnm(path: &Path, vocab: &[&str], d_model: usize, n_layers: usize, n_heads: usize, d_ff: usize) {
        build_synthetic_rlnm_with_max_seq(path, vocab, d_model, n_layers, n_heads, d_ff, 32);
    }

    #[test]
    fn test_rlnm_prefix_kv_cache_exact_parity_and_invalidation_261125() {
        let dir = std::env::temp_dir().join(format!("ruhi_rlnm_prefkv_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let bin_path = dir.join("syn_prefkv.bin");

        let vocab = [
            "<pad>", "<bos>", "<eos>", "<unk>", "我", "們", "在", "再", "補", "上", "三", "句",
            "這", "裡", "今", "天", "早", "已", "取", "消", "南", "下", "行", "程", "旅", "，",
            "新", "買", "的", "伺", "服", "器", "效", "能", "穩", "定", "它", "他", "每", "都",
        ];
        build_synthetic_rlnm_with_max_seq(&bin_path, &vocab, 40, 2, 4, 64, 96);
        let model = RlnmModel::open(&bin_path).expect("synthetic RLNM with max_seq=96 should load");
        let pool = RlnmThreadPool::new(4);
        let mut cache = model.alloc_kv_cache();

        // 1. 涵蓋空前綴、短前綴、40 字跨句前綴、快取命中與切換前綴失效
        let long_prefix: String = "今天我們早已取消南下行程，新買的伺服器效能穩定而且今天我們早已取消南下行程，新買的".chars().take(40).collect();
        assert_eq!(long_prefix.chars().count(), 40);
        let cands = ["再補上三句", "在補上三句", "我們在這裡", "它"];

        for pref in ["", "我們", long_prefix.as_str(), "今天"] {
            let refs: Vec<f32> = cands
                .iter()
                .map(|&c| model.score_candidate(pref, c, None))
                .collect();
            let miss_det = model.score_candidates_trie_detailed(pref, &cands, &mut cache, Some(&pool));
            let hit_det = model.score_candidates_trie_detailed(pref, &cands, &mut cache, Some(&pool));
            let short_only = model.score_candidates_trie_detailed(pref, &["它", "他"], &mut cache, Some(&pool));
            let short_refs = [
                model.score_candidate(pref, "它", None),
                model.score_candidate(pref, "他", None),
            ];

            for i in 0..cands.len() {
                assert!(
                    (miss_det[i].0 - refs[i]).abs() < 1e-4,
                    "miss parity mismatch for pref=`{}` cand=`{}`: {} vs {}",
                    pref, cands[i], miss_det[i].0, refs[i]
                );
                assert!(
                    (hit_det[i].0 - refs[i]).abs() < 1e-4,
                    "hit parity mismatch for pref=`{}` cand=`{}`: {} vs {}",
                    pref, cands[i], hit_det[i].0, refs[i]
                );
                assert!(
                    (miss_det[i].1 - hit_det[i].1).abs() < 1e-5,
                    "min_edge_lp miss vs hit drift: {} vs {}",
                    miss_det[i].1, hit_det[i].1
                );
            }
            assert!((short_only[0].0 - short_refs[0]).abs() < 1e-4);
            assert!((short_only[1].0 - short_refs[1]).abs() < 1e-4);
        }

        // step_token 必須自動清除快取標籤
        model.step_token(&mut cache, 0, BOS_ID, false, None);
        assert!(cache.cached_prefix_toks.is_empty());

        drop(model);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_rlnm_synthetic_trie_parity_simd_and_checksum() {
        let dir = std::env::temp_dir().join(format!("ruhi_rlnm_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let bin_path = dir.join("syn.bin");

        let vocab = ["<pad>", "<bos>", "<eos>", "<unk>", "我", "們", "在", "再", "補", "上", "三", "句", "這", "裡"];
        build_synthetic_rlnm(&bin_path, &vocab, 40, 2, 4, 64);

        let mut model = RlnmModel::open(&bin_path).expect("synthetic RLNM should load");
        assert_eq!(model.cfg.vocab_size, vocab.len());
        assert_eq!(model.cfg.d_model, 40);

        // 驗證 AVX2/FMA 與 scalar 點積完全一致（含非 32 倍數長度 40）
        let q: Vec<i8> = (0..40).map(|i| ((i * 7 % 21) as i8) - 10).collect();
        let x: Vec<f32> = (0..40).map(|i| (i as f32) * 0.125 - 2.0).collect();
        let ref_dot = dot_i8_f32_scalar(&q, &x);
        let act_dot = model.dot_i8_f32(&q, &x);
        assert!((ref_dot - act_dot).abs() < 1e-4, "dot mismatch: {} vs {}", ref_dot, act_dot);

        // 驗證樹狀批次化 Trie 與單句參考計分嚴格等價（含偵測 SIMD、強制 AVX2+FMA、強制純純量三條路徑及有無執行緒池）
        let cands = ["再補上三句", "在補上三句", "再補上這裡", "我們在這裡"];
        let mut cache = model.alloc_kv_cache();
        let pool = RlnmThreadPool::new(4);
        let single_refs: Vec<f32> = cands
            .iter()
            .map(|&c| model.score_candidate("我們", c, None))
            .collect();

        for (label, use_512, use_avx2) in [
            ("native-simd", model.has_avx512f, model.has_avx2_fma),
            ("forced-avx2", false, model.has_avx2_fma),
            ("forced-scalar", false, false),
        ] {
            model.has_avx512f = use_512;
            model.has_avx2_fma = use_avx2;
            let trie_scores_st = model.score_candidates_trie("我們", &cands, &mut cache, None);
            let trie_scores_mt = model.score_candidates_trie("我們", &cands, &mut cache, Some(&pool));
            for (idx, &c) in cands.iter().enumerate() {
                assert!(
                    (trie_scores_st[idx] - single_refs[idx]).abs() < 1e-3,
                    "[{}] Trie ST vs single mismatch on `{}`: {} vs {}",
                    label,
                    c,
                    trie_scores_st[idx],
                    single_refs[idx]
                );
                assert!(
                    (trie_scores_mt[idx] - single_refs[idx]).abs() < 1e-3,
                    "[{}] Trie MT vs single mismatch on `{}`: {} vs {}",
                    label,
                    c,
                    trie_scores_mt[idx],
                    single_refs[idx]
                );
            }
        }

        // 竄改 1 位元組必須被 FNV-1a 攔截
        let mut bad = std::fs::read(&bin_path).unwrap();
        let last = bad.len() - 19;
        bad[last] ^= 0x5A;
        let bad_path = dir.join("bad.bin");
        std::fs::write(&bad_path, bad).unwrap();
        assert!(RlnmModel::open(&bad_path).is_err());

        drop(model);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_rlnm_real_model_parity_if_present() {
        let model_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("ruhi_lexicon")
            .join("data")
            .join("rlnm_zh_tw.bin");
        if !model_path.is_file() {
            return;
        }
        let model = RlnmModel::open(&model_path).expect("real rlnm_zh_tw.bin should load");
        let cands = [
            "此刻視力模糊難以辨識滑鼠底下大概只有",
            "此刻視力模糊難以便是滑鼠底下大概只有",
        ];
        let mut cache = model.alloc_kv_cache();
        let pool = RlnmThreadPool::new(4);
        let trie_sc = model.score_candidates_trie("", &cands, &mut cache, Some(&pool));
        let s0 = model.score_candidate("", cands[0], None);
        let s1 = model.score_candidate("", cands[1], None);
        assert!((trie_sc[0] - s0).abs() < 1e-3);
        assert!((trie_sc[1] - s1).abs() < 1e-3);
        let diff = trie_sc[0] - trie_sc[1];
        if model.cfg.corpus_fingerprint == 0x6f6ff534ce904c9b {
            // C5 模型 Python/NumPy 實測值 +11.172446（allow ±0.02 float accumulation tolerance）
            assert!(
                (diff - 11.172446).abs() < 0.02,
                "Rust vs NumPy parity drift: diff={}",
                diff
            );
        } else {
            assert!(
                diff.is_finite() && diff > 5.0,
                "Unexpected real model ranking margin: diff={}",
                diff
            );
        }
    }

    #[test]
    fn test_rlnm_fast_relative_trie_parity_261126() {
        let dir = std::env::temp_dir().join(format!("ruhi_rlnm_fastrel_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let bin_path = dir.join("syn_fastrel.bin");

        let vocab = [
            "<pad>", "<bos>", "<eos>", "<unk>", "我", "們", "在", "再", "補", "上", "三", "句",
            "這", "裡", "今", "天", "早", "已", "取", "消", "南", "下", "行", "程", "旅", "，",
        ];
        build_synthetic_rlnm_with_max_seq(&bin_path, &vocab, 40, 2, 4, 64, 64);
        let model = RlnmModel::open(&bin_path).expect("synthetic RLNM should load");
        let pool = RlnmThreadPool::new(4);

        // 1. 共享 5 字以上前綴（測試路徑 B 冷未命中、路徑 A 快取命中、及單執行緒／多執行緒）
        let shared_cands = [
            "今天早已取消南下行程",
            "今天早已取消南下旅程",
            "今天早已取消南",
            "今天早已取消這句",
        ];
        // 2. 第 0 字即分歧（不應觸發任何共用主幹剪枝，應與精確版完全相同）
        let root_branch_cands = ["再補上三句", "在補上三句", "我們在這裡"];

        for pref in ["", "我們"] {
            for cands in [&shared_cands[..], &root_branch_cands[..]] {
                let mut exact_cache = model.alloc_kv_cache();
                let mut fast_cache = model.alloc_kv_cache();

                let exact_miss = model.score_candidates_trie(pref, cands, &mut exact_cache, Some(&pool));
                let exact_hit = model.score_candidates_trie(pref, cands, &mut exact_cache, Some(&pool));

                let fast_miss =
                    model.score_candidates_trie_fast_relative(pref, cands, &mut fast_cache, Some(&pool));
                let fast_hit =
                    model.score_candidates_trie_fast_relative(pref, cands, &mut fast_cache, Some(&pool));
                let fast_st =
                    model.score_candidates_trie_fast_relative(pref, cands, &mut fast_cache, None);

                for i in 0..cands.len() {
                    let rel_exact = exact_miss[i] - exact_miss[0];
                    let rel_exact_hit = exact_hit[i] - exact_hit[0];
                    let rel_fast_miss = fast_miss[i] - fast_miss[0];
                    let rel_fast_hit = fast_hit[i] - fast_hit[0];
                    let rel_fast_st = fast_st[i] - fast_st[0];

                    assert!(
                        (rel_fast_miss - rel_exact).abs() < 1e-4,
                        "fast_miss relative mismatch pref=`{}` idx={}: {} vs {}",
                        pref, i, rel_fast_miss, rel_exact
                    );
                    assert!(
                        (rel_fast_hit - rel_exact_hit).abs() < 1e-4,
                        "fast_hit relative mismatch pref=`{}` idx={}: {} vs {}",
                        pref, i, rel_fast_hit, rel_exact_hit
                    );
                    assert!(
                        (rel_fast_st - rel_exact_hit).abs() < 1e-4,
                        "fast_st relative mismatch pref=`{}` idx={}: {} vs {}",
                        pref, i, rel_fast_st, rel_exact_hit
                    );
                }

                // 路徑 B 寫入的前綴 KV 與 cached_prefix_logits 必須與精確版完全相容
                let exact_after_fast =
                    model.score_candidates_trie(pref, cands, &mut fast_cache, Some(&pool));
                for i in 0..cands.len() {
                    assert!(
                        (exact_after_fast[i] - exact_hit[i]).abs() < 1e-4,
                        "exact after fast_cache mismatch pref=`{}` idx={}: {} vs {}",
                        pref, i, exact_after_fast[i], exact_hit[i]
                    );
                }
            }
        }

        drop(model);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_rlnm_fast_relative_real_model_parity_if_present_261126() {
        let model_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("ruhi_lexicon")
            .join("data")
            .join("rlnm_zh_tw.bin");
        if !model_path.is_file() {
            return;
        }
        let model = RlnmModel::open(&model_path).expect("real rlnm_zh_tw.bin should load");
        let pool = RlnmThreadPool::new(4);

        // 1. 共享 8 字以上共用前綴（"此刻視力模糊難以"）
        let long_shared = [
            "此刻視力模糊難以辨識滑鼠底下大概只有",
            "此刻視力模糊難以便是滑鼠底下大概只有",
            "此刻視力模糊難以辨是滑鼠底下大概只有",
            "此刻視力模糊難以變是滑鼠底下大概只有",
        ];
        // 2. 第 0 字即分歧
        let root_split = ["武士社會", "五世社會", "午時社會"];

        for pref in ["", "今天"] {
            for cands in [&long_shared[..], &root_split[..]] {
                let mut exact_cache = model.alloc_kv_cache();
                let mut fast_cache = model.alloc_kv_cache();
                let exact_miss =
                    model.score_candidates_trie(pref, cands, &mut exact_cache, Some(&pool));
                let fast_miss =
                    model.score_candidates_trie_fast_relative(pref, cands, &mut fast_cache, Some(&pool));
                let fast_hit =
                    model.score_candidates_trie_fast_relative(pref, cands, &mut fast_cache, Some(&pool));
                for i in 0..cands.len() {
                    let rel_exact = exact_miss[i] - exact_miss[0];
                    let rel_fast_miss = fast_miss[i] - fast_miss[0];
                    let rel_fast_hit = fast_hit[i] - fast_hit[0];
                    assert!(
                        (rel_fast_miss - rel_exact).abs() < 1e-4,
                        "real model fast_miss drift pref=`{}` idx={}: {} vs {}",
                        pref, i, rel_fast_miss, rel_exact
                    );
                    assert!(
                        (rel_fast_hit - rel_exact).abs() < 1e-4,
                        "real model fast_hit drift pref=`{}` idx={}: {} vs {}",
                        pref, i, rel_fast_hit, rel_exact
                    );
                }
            }
        }
    }

    #[test]
    fn test_rlnm_simd_kernels_parity_all_lengths() {
        let lengths = [0usize, 1, 3, 4, 7, 8, 15, 16, 17, 31, 32, 63, 129, 256];
        #[cfg(target_arch = "x86_64")]
        let has_avx2 =
            std::arch::is_x86_feature_detected!("avx2") && std::arch::is_x86_feature_detected!("fma");
        for &n in &lengths {
            let mut q = Vec::with_capacity(n);
            let mut x0 = Vec::with_capacity(n);
            let mut x1 = Vec::with_capacity(n);
            let mut x2 = Vec::with_capacity(n);
            let mut x3 = Vec::with_capacity(n);
            let mut w0 = Vec::with_capacity(n);
            let mut w1 = Vec::with_capacity(n);
            let mut w2 = Vec::with_capacity(n);
            let mut w3 = Vec::with_capacity(n);
            for i in 0..n {
                q.push((((i * 37 + 13) % 251) as i32 - 125) as i8);
                let base = ((i % 19) as f32 - 9.0) * 0.13;
                x0.push(base + 0.05);
                x1.push(base * 0.8 - 0.11);
                x2.push(-base * 1.1 + 0.03);
                x3.push(base * 0.4 + 0.19);
                w0.push(((i % 23) as f32 - 11.0) * 0.07);
                w1.push(((i % 17) as f32 - 8.0) * 0.09);
                w2.push(((i % 29) as f32 - 14.0) * 0.05);
                w3.push(((i % 13) as f32 - 6.0) * 0.11);
            }
            let scale = 0.03125f32;
            let expected_dequant: Vec<f32> = q.iter().map(|&v| (v as f32) * scale).collect();
            let expected_dot_i8 = dot_i8_f32_scalar(&q, &x0);
            let expected_dot_f32 = dot_f32_scalar(&w0, &x0);
            let alpha = 0.375f32;
            let mut expected_y = x1.clone();
            for (yv, &xv) in expected_y.iter_mut().zip(x0.iter()) {
                *yv += alpha * xv;
            }
            let mut expected_tile = [0.0f32; 16];
            gemm_4x4_f32_scalar(&w0, &w1, &w2, &w3, &x0, &x1, &x2, &x3, &mut expected_tile);
            let expected_col4 = [
                dot_f32_scalar(&w0, &x0),
                dot_f32_scalar(&w1, &x0),
                dot_f32_scalar(&w2, &x0),
                dot_f32_scalar(&w3, &x0),
            ];

            let within_tol = |got: f32, exp: f32| -> bool {
                (got - exp).abs() <= 1e-4 + 1e-5 * exp.abs()
            };

            #[cfg(target_arch = "x86_64")]
            if has_avx2 {
                let mut got_dequant = vec![0.0f32; n];
                unsafe { dequant_i8_row_avx2(&q, scale, &mut got_dequant) };
                for i in 0..n {
                    assert!(within_tol(got_dequant[i], expected_dequant[i]), "n={n} dequant[{i}]: {} vs {}", got_dequant[i], expected_dequant[i]);
                }
                let got_dot_i8 = unsafe { dot_i8_f32_avx2_fma(&q, &x0) };
                assert!(within_tol(got_dot_i8, expected_dot_i8), "n={n} dot_i8: {} vs {}", got_dot_i8, expected_dot_i8);
                let got_dot_f32 = unsafe { dot_f32_avx2_fma(&w0, &x0) };
                assert!(within_tol(got_dot_f32, expected_dot_f32), "n={n} dot_f32: {} vs {}", got_dot_f32, expected_dot_f32);
                let mut got_y = x1.clone();
                unsafe { axpy_f32_avx2_fma(alpha, &x0, &mut got_y) };
                for i in 0..n {
                    assert!(within_tol(got_y[i], expected_y[i]), "n={n} axpy[{i}]: {} vs {}", got_y[i], expected_y[i]);
                }
                let mut got_tile = [0.0f32; 16];
                unsafe {
                    gemm_2x4_f32_avx2_fma(&w0, &w1, &x0, &x1, &x2, &x3, &mut got_tile[0..8]);
                    gemm_2x4_f32_avx2_fma(&w2, &w3, &x0, &x1, &x2, &x3, &mut got_tile[8..16]);
                }
                for i in 0..16 {
                    assert!(within_tol(got_tile[i], expected_tile[i]), "n={n} gemm4x4[{i}]: {} vs {}", got_tile[i], expected_tile[i]);
                }
                let mut got_col4 = [0.0f32; 4];
                unsafe { gemm_4x1_f32_avx2_fma(&w0, &w1, &w2, &w3, &x0, &mut got_col4) };
                for i in 0..4 {
                    assert!(within_tol(got_col4[i], expected_col4[i]), "n={n} gemm4x1[{i}]: {} vs {}", got_col4[i], expected_col4[i]);
                }
            }

            #[cfg(target_arch = "aarch64")]
            {
                let mut got_dequant = vec![0.0f32; n];
                unsafe { dequant_i8_row_neon(&q, scale, &mut got_dequant) };
                for i in 0..n {
                    assert!(within_tol(got_dequant[i], expected_dequant[i]), "n={n} dequant[{i}]: {} vs {}", got_dequant[i], expected_dequant[i]);
                }
                let got_dot_i8 = unsafe { dot_i8_f32_neon(&q, &x0) };
                assert!(within_tol(got_dot_i8, expected_dot_i8), "n={n} dot_i8: {} vs {}", got_dot_i8, expected_dot_i8);
                let got_dot_f32 = unsafe { dot_f32_neon(&w0, &x0) };
                assert!(within_tol(got_dot_f32, expected_dot_f32), "n={n} dot_f32: {} vs {}", got_dot_f32, expected_dot_f32);
                let mut got_y = x1.clone();
                unsafe { axpy_f32_neon(alpha, &x0, &mut got_y) };
                for i in 0..n {
                    assert!(within_tol(got_y[i], expected_y[i]), "n={n} axpy[{i}]: {} vs {}", got_y[i], expected_y[i]);
                }
                let mut got_tile = [0.0f32; 16];
                unsafe { gemm_4x4_f32_neon(&w0, &w1, &w2, &w3, &x0, &x1, &x2, &x3, &mut got_tile) };
                for i in 0..16 {
                    assert!(within_tol(got_tile[i], expected_tile[i]), "n={n} gemm4x4[{i}]: {} vs {}", got_tile[i], expected_tile[i]);
                }
                let mut got_col4 = [0.0f32; 4];
                unsafe { gemm_4x1_f32_neon(&w0, &w1, &w2, &w3, &x0, &mut got_col4) };
                for i in 0..4 {
                    assert!(within_tol(got_col4[i], expected_col4[i]), "n={n} gemm4x1[{i}]: {} vs {}", got_col4[i], expected_col4[i]);
                }
            }
        }
    }

    #[test]
    fn test_rlna_neural_factor_pack_parse_detach_and_residual_parity() {
        let d_model = 4u32;
        let n_layers = 2u32;
        let d_ff = 6u32;
        let rows = 4usize;
        let cols = 4usize;
        let rank = 2usize;

        let u_core = vec![
            1.0f32, 0.0,
            0.0, 1.0,
            0.5, -0.5,
            -0.25, 0.75,
        ];
        let s_core = vec![2.0f32, 0.5];
        let vt_core = vec![
            0.5f32, -0.5, 0.25, 0.0,
            0.0, 0.5, -0.5, 0.25,
        ];

        let mut payload = Vec::new();
        for (fid, fkind, s_scale) in [
            ("zh_TW::lang_core", "core", 1.0f32),
            ("zh_TW::tech_doc", "domain", 0.5f32),
        ] {
            let id_b = fid.as_bytes();
            let kind_b = fkind.as_bytes();
            payload.extend_from_slice(&(id_b.len() as u16).to_le_bytes());
            payload.extend_from_slice(&(kind_b.len() as u16).to_le_bytes());
            payload.extend_from_slice(&1.0f32.to_le_bytes());
            payload.extend_from_slice(&1u32.to_le_bytes());
            payload.extend_from_slice(id_b);
            payload.extend_from_slice(kind_b);

            payload.extend_from_slice(&1u16.to_le_bytes());
            payload.extend_from_slice(&0u16.to_le_bytes()); // Wq
            payload.extend_from_slice(&(rows as u32).to_le_bytes());
            payload.extend_from_slice(&(cols as u32).to_le_bytes());
            payload.extend_from_slice(&(rank as u32).to_le_bytes());
            for &v in &u_core {
                payload.extend_from_slice(&v.to_le_bytes());
            }
            for &v in &s_core {
                payload.extend_from_slice(&(v * s_scale).to_le_bytes());
            }
            for &v in &vt_core {
                payload.extend_from_slice(&v.to_le_bytes());
            }
        }

        let hash = fnv1a_64(&payload);
        let mut bytes = Vec::with_capacity(RLNA_HEADER_BYTES + payload.len());
        bytes.extend_from_slice(RLNA_MAGIC);
        bytes.extend_from_slice(&RLNA_VERSION.to_le_bytes());
        bytes.extend_from_slice(&2u32.to_le_bytes());
        bytes.extend_from_slice(&d_model.to_le_bytes());
        bytes.extend_from_slice(&n_layers.to_le_bytes());
        bytes.extend_from_slice(&d_ff.to_le_bytes());
        bytes.extend_from_slice(&hash.to_le_bytes());
        bytes.extend_from_slice(&payload);

        let mut pack = RlnmNeuralFactorPack::from_bytes(&bytes).expect("valid RLNA0001");
        assert_eq!(pack.factor_ids(), vec!["zh_TW::lang_core", "zh_TW::tech_doc"]);

        // 驗證 U * S * Vt * x 與逐元素矩陣乘法精確等價 (< 1e-6)
        let x = vec![1.2f32, -0.4, 0.8, 0.3];
        let mut out_lr = vec![0.25f32; rows];
        let mut out_dense = out_lr.clone();
        let ent = &pack.get_factor("zh_TW::lang_core").unwrap().entries[0];
        let alpha = 0.75f32;
        apply_low_rank_proj_residual(ent, alpha, &x, &mut out_lr);
        for r in 0..rows {
            for c in 0..cols {
                let mut w_rc = 0.0f32;
                for k in 0..rank {
                    w_rc += ent.u[r * rank + k] * ent.s[k] * ent.vt[k * cols + c];
                }
                out_dense[r] += alpha * w_rc * x[c];
            }
        }
        for i in 0..rows {
            assert!((out_lr[i] - out_dense[i]).abs() < 1e-5);
        }

        // 驗證無損拆解 / 掛回與竄改攔截
        let detached = pack.detach_factor("zh_TW::tech_doc").unwrap();
        assert_eq!(pack.factor_ids(), vec!["zh_TW::lang_core"]);
        pack.attach_factor(detached);
        assert_eq!(pack.factor_ids(), vec!["zh_TW::lang_core", "zh_TW::tech_doc"]);

        let bad_idx = bytes.len() - 3;
        bytes[bad_idx] ^= 0xFF;
        assert!(RlnmNeuralFactorPack::from_bytes(&bytes).is_err());
    }

    #[test]
    fn test_rlnm_model_loads_glmh_converted_file_identically() {
        let model_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("ruhi_lexicon/data/rlnm_zh_tw.bin");
        if !model_path.is_file() {
            return;
        }
        let m_orig = RlnmModel::open(&model_path).expect("open RLNM0001/GLMH0001");
        let tmp_glmh = std::env::temp_dir().join(format!(
            "ruhi_test_glmh_parity_{}.glmh",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&tmp_glmh);
        let raw_bytes = std::fs::read(&model_path).expect("read model bytes");
        let src_hdr = super::super::glmh::GlmhHeader::parse(&raw_bytes).expect("parse source hdr");
        match src_hdr.quant_kind {
            super::super::glmh::GlmhQuantKind::Q8PerRow => {
                super::super::glmh::convert_rlnm_file_to_glmh(&model_path, &tmp_glmh)
                    .expect("convert to GLMH0001");
            }
            super::super::glmh::GlmhQuantKind::Q4KBlock32 => {
                let converted = super::super::glmh::convert_rlnm_bytes_to_glmh_q4k(&raw_bytes)
                    .expect("convert Q4K to GLMH0001");
                std::fs::write(&tmp_glmh, &converted).expect("write tmp Q4K glmh");
            }
        }
        let m_glmh = RlnmModel::open(&tmp_glmh).expect("open GLMH0001");
        let _ = std::fs::remove_file(&tmp_glmh);

        let mut c1 = m_orig.alloc_kv_cache();
        let mut c2 = m_glmh.alloc_kv_cache();
        let s1 = m_orig.score_candidates_trie_fast_relative(
            "今天",
            &["已取消南下旅程", "以取消南下旅程"],
            &mut c1,
            None,
        );
        let s2 = m_glmh.score_candidates_trie_fast_relative(
            "今天",
            &["已取消南下旅程", "以取消南下旅程"],
            &mut c2,
            None,
        );
        assert_eq!(s1, s2);
    }
}
