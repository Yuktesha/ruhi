// SPDX-License-Identifier: Apache-2.0
// ruhi-core/src/router/glmh.rs —
// GLMH0001（統一量化母核格式）與 GLMF0001（層構式語系／領域／個人化低秩因子格式）合約與 Q4_K 編解碼器。
// 依據 docs/RUHI_GOLD_HIERARCHICAL_LM_SPEC.md Phase 1 實作，零外部依賴。

use std::io;
use std::path::Path;

use crate::mmap_io::{read_f32_le, read_u32_le, read_u64_le, slice_checked};

use super::rlnm::{
    fnv1a_64, read_f64_le, LowRankProjEntry, LowRankProjKind, RlnmLowRankAdapter, RLNM_HEADER_BYTES,
    RLNM_MAGIC,
};

pub const GLMH_MAGIC: &[u8; 8] = b"GLMH0001";
pub const GLMH_VERSION: u32 = 1;
pub const GLMH_HEADER_BYTES: usize = RLNM_HEADER_BYTES;

pub const GLMF_MAGIC: &[u8; 8] = b"GLMF0001";
pub const GLMF_VERSION: u32 = 1;
pub const GLMF_HEADER_BYTES: usize = 36;

pub const Q4K_BLOCK_SIZE: usize = 32;
pub const Q4K_PACKED_BYTES: usize = 16;

#[inline]
fn invalid_data(msg: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}

#[inline]
fn read_u16_le(buf: &[u8], off: usize) -> Option<u16> {
    let s = slice_checked(buf, off, 2)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

/// GLMH0001 量化儲存型別（寫於檔頭 `60..64` 位移，與 `RLNM0001` 之 `reserved = 0` 完全相容）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum GlmhQuantKind {
    Q8PerRow = 0,
    Q4KBlock32 = 1,
}

impl GlmhQuantKind {
    pub fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Q8PerRow),
            1 => Some(Self::Q4KBlock32),
            _ => None,
        }
    }
}

/// GLMH0001 / RLNM0001 128-byte 唯讀記憶體映射檔頭解析結果。
#[derive(Debug, Clone, PartialEq)]
pub struct GlmhHeader {
    pub magic: [u8; 8],
    pub version: u32,
    pub flags: u32,
    pub vocab_size: usize,
    pub d_model: usize,
    pub n_layers: usize,
    pub n_heads: usize,
    pub d_ff: usize,
    pub max_seq_len: usize,
    pub rope_theta: f64,
    pub corpus_fingerprint: u64,
    pub rms_eps: f32,
    pub quant_kind: GlmhQuantKind,
    pub off_vocab_meta: usize,
    pub off_vocab_strings: usize,
    pub off_tok_emb_q: usize,
    pub off_tok_emb_s: usize,
    pub off_norm_final: usize,
    pub off_layers: usize,
    pub total_bytes: usize,
    pub payload_fnv64: u64,
}

impl GlmhHeader {
    /// 解析並完整校驗 `GLMH0001` 或 `RLNM0001` 檔頭與區段偏移、8-byte 對齊及 payload FNV-1a。
    pub fn parse(buf: &[u8]) -> io::Result<Self> {
        if buf.len() < GLMH_HEADER_BYTES {
            return Err(invalid_data("GLMH0001 header truncated"));
        }
        let mut magic = [0u8; 8];
        magic.copy_from_slice(&buf[0..8]);
        if &magic != GLMH_MAGIC && &magic != RLNM_MAGIC {
            return Err(invalid_data("invalid GLMH0001/RLNM0001 magic"));
        }
        let version = read_u32_le(buf, 8).ok_or_else(|| invalid_data("header truncated"))?;
        if version != GLMH_VERSION {
            return Err(invalid_data("unsupported GLMH0001 version"));
        }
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
        let quant_raw = read_u32_le(buf, 60).ok_or_else(|| invalid_data("header truncated"))?;
        let quant_kind =
            GlmhQuantKind::from_u32(quant_raw).ok_or_else(|| invalid_data("unsupported GLMH0001 quant_kind"))?;

        if vocab_size < 4
            || d_model == 0
            || n_layers == 0
            || n_heads == 0
            || d_ff == 0
            || max_seq_len == 0
            || d_model % n_heads != 0
            || (d_model / n_heads) % 2 != 0
        {
            return Err(invalid_data("invalid GLMH0001 model dimensions"));
        }

        let off_vocab_meta = read_u64_le(buf, 64).ok_or_else(|| invalid_data("dir truncated"))? as usize;
        let off_vocab_strings = read_u64_le(buf, 72).ok_or_else(|| invalid_data("dir truncated"))? as usize;
        let off_tok_emb_q = read_u64_le(buf, 80).ok_or_else(|| invalid_data("dir truncated"))? as usize;
        let off_tok_emb_s = read_u64_le(buf, 88).ok_or_else(|| invalid_data("dir truncated"))? as usize;
        let off_norm_final = read_u64_le(buf, 96).ok_or_else(|| invalid_data("dir truncated"))? as usize;
        let off_layers = read_u64_le(buf, 104).ok_or_else(|| invalid_data("dir truncated"))? as usize;
        let total_bytes = read_u64_le(buf, 112).ok_or_else(|| invalid_data("dir truncated"))? as usize;
        let payload_fnv64 = read_u64_le(buf, 120).ok_or_else(|| invalid_data("dir truncated"))?;

        if total_bytes != buf.len() {
            return Err(invalid_data("GLMH0001 file length mismatch"));
        }
        for off in [
            off_vocab_meta,
            off_vocab_strings,
            off_tok_emb_q,
            off_tok_emb_s,
            off_norm_final,
            off_layers,
        ] {
            if off % 8 != 0 || off < GLMH_HEADER_BYTES || off >= total_bytes {
                return Err(invalid_data("GLMH0001 invalid or unaligned section offset"));
            }
        }
        if fnv1a_64(&buf[GLMH_HEADER_BYTES..]) != payload_fnv64 {
            return Err(invalid_data("GLMH0001 payload FNV-1a checksum mismatch"));
        }

        Ok(Self {
            magic,
            version,
            flags,
            vocab_size,
            d_model,
            n_layers,
            n_heads,
            d_ff,
            max_seq_len,
            rope_theta,
            corpus_fingerprint,
            rms_eps,
            quant_kind,
            off_vocab_meta,
            off_vocab_strings,
            off_tok_emb_q,
            off_tok_emb_s,
            off_norm_final,
            off_layers,
            total_bytes,
            payload_fnv64,
        })
    }
}

/// 將既有 `RLNM0001` 位元組零損轉裝為 `GLMH0001`（`quant_kind = Q8PerRow`），維持全部張量與校驗碼一致。
pub fn convert_rlnm_bytes_to_glmh(rlnm_bytes: &[u8]) -> io::Result<Vec<u8>> {
    let hdr = GlmhHeader::parse(rlnm_bytes)?;
    if hdr.quant_kind != GlmhQuantKind::Q8PerRow {
        return Err(invalid_data("expected Q8PerRow source for GLMH0001 conversion"));
    }
    let mut out = rlnm_bytes.to_vec();
    out[0..8].copy_from_slice(GLMH_MAGIC);
    out[60..64].copy_from_slice(&(GlmhQuantKind::Q8PerRow as u32).to_le_bytes());
    let _ = GlmhHeader::parse(&out)?;
    Ok(out)
}

/// 由磁碟檔案無損轉換 `RLNM0001` 至 `GLMH0001` 並寫入目標路徑。
pub fn convert_rlnm_file_to_glmh(src: &Path, dst: &Path) -> io::Result<GlmhHeader> {
    let raw = std::fs::read(src)?;
    let converted = convert_rlnm_bytes_to_glmh(&raw)?;
    let hdr = GlmhHeader::parse(&converted)?;
    if let Some(parent) = dst.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    std::fs::write(dst, &converted)?;
    Ok(hdr)
}

#[inline]
fn align8_usize(n: usize) -> usize {
    (n + 7) & !7
}

/// 將既有 `Q8PerRow` 之 `RLNM0001` / `GLMH0001` 位元組重量化為 `GLMH0001` (`Q4KBlock32` Block-32) 格式。
pub fn convert_rlnm_bytes_to_glmh_q4k(rlnm_bytes: &[u8]) -> io::Result<Vec<u8>> {
    let hdr = GlmhHeader::parse(rlnm_bytes)?;
    if hdr.quant_kind == GlmhQuantKind::Q4KBlock32 {
        return Ok(rlnm_bytes.to_vec());
    }

    let vocab_size = hdr.vocab_size;
    let d_model = hdr.d_model;
    let n_layers = hdr.n_layers;
    let d_ff = hdr.d_ff;

    let mut payload = Vec::new();
    let append_aligned = |pay: &mut Vec<u8>, raw: &[u8]| -> usize {
        let off = GLMH_HEADER_BYTES + pay.len();
        pay.extend_from_slice(raw);
        let pad = align8_usize(raw.len()) - raw.len();
        if pad > 0 {
            pay.extend(std::iter::repeat_n(0u8, pad));
        }
        off
    };

    // 1. 複製詞表
    let vocab_meta_bytes = slice_checked(rlnm_bytes, hdr.off_vocab_meta, vocab_size * 8)
        .ok_or_else(|| invalid_data("vocab meta truncated"))?;
    let mut str_end = 0usize;
    for i in 0..vocab_size {
        let s_off = read_u32_le(vocab_meta_bytes, i * 8).unwrap() as usize;
        let s_len = read_u32_le(vocab_meta_bytes, i * 8 + 4).unwrap() as usize;
        str_end = str_end.max(s_off + s_len);
    }
    let vocab_str_bytes = slice_checked(rlnm_bytes, hdr.off_vocab_strings, str_end)
        .ok_or_else(|| invalid_data("vocab strings truncated"))?;
    let off_vocab_meta = append_aligned(&mut payload, vocab_meta_bytes);
    let off_vocab_strings = append_aligned(&mut payload, vocab_str_bytes);

    let convert_mat_q8_to_q4k =
        |pay: &mut Vec<u8>, q_off: usize, s_off: usize, rows: usize, cols: usize| -> io::Result<(usize, usize)> {
            let q_slice = slice_checked(rlnm_bytes, q_off, rows * cols)
                .ok_or_else(|| invalid_data("source q8 matrix out of bounds"))?;
            let s_slice = slice_checked(rlnm_bytes, s_off, rows * 4)
                .ok_or_else(|| invalid_data("source q8 scales out of bounds"))?;
            let n_blocks = (cols + Q4K_BLOCK_SIZE - 1) / Q4K_BLOCK_SIZE;
            let mut packed_all = Vec::with_capacity(rows * n_blocks * Q4K_PACKED_BYTES);
            let mut scales_all = Vec::with_capacity(rows * n_blocks * 4);
            let mut row_f32 = vec![0.0f32; cols];
            for r in 0..rows {
                let scale = f32::from_le_bytes([
                    s_slice[r * 4],
                    s_slice[r * 4 + 1],
                    s_slice[r * 4 + 2],
                    s_slice[r * 4 + 3],
                ]);
                let q_row = &q_slice[r * cols..(r + 1) * cols];
                for c in 0..cols {
                    row_f32[c] = ((q_row[c] as i8) as f32) * scale;
                }
                let (p_row, sc_row) = quantize_row_q4_k(&row_f32);
                packed_all.extend_from_slice(&p_row);
                for sc in sc_row {
                    scales_all.extend_from_slice(&sc.to_le_bytes());
                }
            }
            let out_q = append_aligned(pay, &packed_all);
            let out_s = append_aligned(pay, &scales_all);
            Ok((out_q, out_s))
        };

    // 2. tok_emb + norm_final
    let (off_tok_emb_q, off_tok_emb_s) = convert_mat_q8_to_q4k(
        &mut payload,
        hdr.off_tok_emb_q,
        hdr.off_tok_emb_s,
        vocab_size,
        d_model,
    )?;
    let norm_final_bytes = slice_checked(rlnm_bytes, hdr.off_norm_final, d_model * 4)
        .ok_or_else(|| invalid_data("norm_final truncated"))?;
    let off_norm_final = append_aligned(&mut payload, norm_final_bytes);

    // 3. 逐層轉換權重
    let off_layers = GLMH_HEADER_BYTES + payload.len();
    let mut cur = hdr.off_layers;
    for _ in 0..n_layers {
        let attn_norm = slice_checked(rlnm_bytes, cur, d_model * 4)
            .ok_or_else(|| invalid_data("attn_norm truncated"))?;
        cur += align8_usize(d_model * 4);
        append_aligned(&mut payload, attn_norm);

        let ffn_norm = slice_checked(rlnm_bytes, cur, d_model * 4)
            .ok_or_else(|| invalid_data("ffn_norm truncated"))?;
        cur += align8_usize(d_model * 4);
        append_aligned(&mut payload, ffn_norm);

        for (rows, cols) in [
            (d_model, d_model),
            (d_model, d_model),
            (d_model, d_model),
            (d_model, d_model),
            (d_ff, d_model),
            (d_ff, d_model),
            (d_model, d_ff),
        ] {
            let q_off = cur;
            cur += align8_usize(rows * cols);
            let s_off = cur;
            cur += align8_usize(rows * 4);
            let _ = convert_mat_q8_to_q4k(&mut payload, q_off, s_off, rows, cols)?;
        }
    }

    let total_bytes = GLMH_HEADER_BYTES + payload.len();
    let payload_fnv64 = fnv1a_64(&payload);

    let mut out = vec![0u8; GLMH_HEADER_BYTES];
    out[0..8].copy_from_slice(GLMH_MAGIC);
    out[8..12].copy_from_slice(&GLMH_VERSION.to_le_bytes());
    out[12..16].copy_from_slice(&hdr.flags.to_le_bytes());
    out[16..20].copy_from_slice(&(vocab_size as u32).to_le_bytes());
    out[20..24].copy_from_slice(&(d_model as u32).to_le_bytes());
    out[24..28].copy_from_slice(&(n_layers as u32).to_le_bytes());
    out[28..32].copy_from_slice(&(hdr.n_heads as u32).to_le_bytes());
    out[32..36].copy_from_slice(&(d_ff as u32).to_le_bytes());
    out[36..40].copy_from_slice(&(hdr.max_seq_len as u32).to_le_bytes());
    out[40..48].copy_from_slice(&hdr.rope_theta.to_le_bytes());
    out[48..56].copy_from_slice(&hdr.corpus_fingerprint.to_le_bytes());
    out[56..60].copy_from_slice(&hdr.rms_eps.to_le_bytes());
    out[60..64].copy_from_slice(&(GlmhQuantKind::Q4KBlock32 as u32).to_le_bytes());
    out[64..72].copy_from_slice(&(off_vocab_meta as u64).to_le_bytes());
    out[72..80].copy_from_slice(&(off_vocab_strings as u64).to_le_bytes());
    out[80..88].copy_from_slice(&(off_tok_emb_q as u64).to_le_bytes());
    out[88..96].copy_from_slice(&(off_tok_emb_s as u64).to_le_bytes());
    out[96..104].copy_from_slice(&(off_norm_final as u64).to_le_bytes());
    out[104..112].copy_from_slice(&(off_layers as u64).to_le_bytes());
    out[112..120].copy_from_slice(&(total_bytes as u64).to_le_bytes());
    out[120..128].copy_from_slice(&payload_fnv64.to_le_bytes());
    out.extend_from_slice(&payload);

    let _ = GlmhHeader::parse(&out)?;
    Ok(out)
}

// ============================================================================
// Q4_K Block-32 對稱 4-bit 編解碼器（供 Phase 2 Deep ~55M 與低頻寬裝置使用）
// ============================================================================

/// 將單列 `f32` 向量以 Block-32 對稱 Q4_K 量化為 `(packed_nibbles, block_scales)`：
/// - 每個 32 元素區塊儲存 1 個 `f32` scale 與 16 bytes packed 4-bit（低位元為偶數索引、高位元為奇數索引）。
/// - 數值偏置 `nibble = (q_signed + 8) as u8`（`q_signed ∈ [-7, 7]`，無損保留 `0`）。
pub fn quantize_row_q4_k(row: &[f32]) -> (Vec<u8>, Vec<f32>) {
    let n_blocks = (row.len() + Q4K_BLOCK_SIZE - 1) / Q4K_BLOCK_SIZE;
    let mut packed = vec![0u8; n_blocks * Q4K_PACKED_BYTES];
    let mut scales = Vec::with_capacity(n_blocks);

    for bi in 0..n_blocks {
        let base = bi * Q4K_BLOCK_SIZE;
        let end = (base + Q4K_BLOCK_SIZE).min(row.len());
        let mut amax = 0.0f32;
        for &v in &row[base..end] {
            let av = v.abs();
            if av > amax {
                amax = av;
            }
        }
        let scale = if amax > 1e-12 { amax / 7.0 } else { 1.0 };
        let inv_scale = 1.0 / scale;
        scales.push(scale);

        let p_base = bi * Q4K_PACKED_BYTES;
        for pair in 0..Q4K_PACKED_BYTES {
            let i0 = base + pair * 2;
            let i1 = i0 + 1;
            let q0 = if i0 < end {
                (row[i0] * inv_scale).round().clamp(-7.0, 7.0) as i8
            } else {
                0
            };
            let q1 = if i1 < end {
                (row[i1] * inv_scale).round().clamp(-7.0, 7.0) as i8
            } else {
                0
            };
            let n0 = (q0 + 8) as u8;
            let n1 = (q1 + 8) as u8;
            packed[p_base + pair] = (n0 & 0x0F) | ((n1 & 0x0F) << 4);
        }
    }
    (packed, scales)
}

/// 反量化單列 `Q4_K` Block-32 直接寫入既有 `dst` 切片（零堆積配置，供 CPU GEMM 與 Embedding 查表複用）。
#[inline]
pub fn dequantize_row_q4_k_into(packed: &[u8], scales: &[f32], dst: &mut [f32]) {
    let cols = dst.len();
    let mut c = 0usize;
    for (bi, &scale) in scales.iter().enumerate() {
        if c >= cols {
            break;
        }
        let p_base = bi * Q4K_PACKED_BYTES;
        for pair in 0..Q4K_PACKED_BYTES {
            let b = packed.get(p_base + pair).copied().unwrap_or(0x88);
            let q0 = ((b & 0x0F) as i32) - 8;
            let q1 = (((b >> 4) & 0x0F) as i32) - 8;
            if c < cols {
                dst[c] = (q0 as f32) * scale;
                c += 1;
            }
            if c < cols {
                dst[c] = (q1 as f32) * scale;
                c += 1;
            }
        }
    }
}

/// 反量化單列 `Q4_K` Block-32 至 `cols` 維度 `f32` 向量。
pub fn dequantize_row_q4_k(packed: &[u8], scales: &[f32], cols: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; cols];
    dequantize_row_q4_k_into(packed, scales, &mut out);
    out
}

/// 直接以 `Q4_K` 區塊點積運算 `dot(W_row, x)`（無須先配置反量化緩衝區）。
#[inline]
pub fn dot_q4_k_f32(packed: &[u8], scales: &[f32], x: &[f32]) -> f32 {
    let cols = x.len();
    let mut total = 0.0f32;
    for (bi, &scale) in scales.iter().enumerate() {
        let x_base = bi * Q4K_BLOCK_SIZE;
        if x_base >= cols {
            break;
        }
        let p_base = bi * Q4K_PACKED_BYTES;
        let mut block_acc = 0.0f32;
        let end = (x_base + Q4K_BLOCK_SIZE).min(cols);
        for pair in 0..Q4K_PACKED_BYTES {
            let i0 = x_base + pair * 2;
            if i0 >= end {
                break;
            }
            let b = packed[p_base + pair];
            let q0 = ((b & 0x0F) as i32) - 8;
            block_acc += (q0 as f32) * x[i0];
            let i1 = i0 + 1;
            if i1 < end {
                let q1 = (((b >> 4) & 0x0F) as i32) - 8;
                block_acc += (q1 as f32) * x[i1];
            }
        }
        total += block_acc * scale;
    }
    total
}

// ============================================================================
// GLMF0001: 層構式低秩因子（語系 / 領域 / 個人化）二進位容器
// ============================================================================

/// 層構式因子所屬層級（對應架構規格 Layer 1 / Layer 2 / Layer 3）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum GlmfLayerKind {
    Lang = 0,
    Domain = 1,
    UserContinual = 2,
}

impl GlmfLayerKind {
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Lang),
            1 => Some(Self::Domain),
            2 => Some(Self::UserContinual),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Lang => "lang",
            Self::Domain => "domain",
            Self::UserContinual => "user_continual",
        }
    }
}

/// 單一層構式低秩因子條目。
#[derive(Debug, Clone, PartialEq)]
pub struct GlmfFactorEntry {
    pub id: String,
    pub layer_kind: GlmfLayerKind,
    pub default_alpha: f32,
    pub entries: Vec<LowRankProjEntry>,
}

impl GlmfFactorEntry {
    pub fn to_rlnm_adapter(&self) -> RlnmLowRankAdapter {
        RlnmLowRankAdapter {
            id: self.id.clone(),
            kind: self.layer_kind.as_str().to_string(),
            default_alpha: self.default_alpha,
            entries: self.entries.clone(),
        }
    }

    pub fn from_rlnm_adapter(layer_kind: GlmfLayerKind, adapter: &RlnmLowRankAdapter) -> Self {
        Self {
            id: adapter.id.clone(),
            layer_kind,
            default_alpha: adapter.default_alpha,
            entries: adapter.entries.clone(),
        }
    }
}

/// `GLMF0001` 層構式因子封裝包。
#[derive(Debug, Clone, PartialEq)]
pub struct GlmfFactorPack {
    pub d_model: usize,
    pub n_layers: usize,
    pub d_ff: usize,
    pub factors: Vec<GlmfFactorEntry>,
}

fn read_f32_vec(buf: &[u8], off: &mut usize, count: usize) -> io::Result<Vec<f32>> {
    let nbytes = count
        .checked_mul(4)
        .ok_or_else(|| invalid_data("GLMF0001 float length overflow"))?;
    let s = slice_checked(buf, *off, nbytes).ok_or_else(|| invalid_data("GLMF0001 truncated floats"))?;
    let mut out = Vec::with_capacity(count);
    for c in 0..count {
        let b = c * 4;
        out.push(f32::from_le_bytes([s[b], s[b + 1], s[b + 2], s[b + 3]]));
    }
    *off += nbytes;
    Ok(out)
}

impl GlmfFactorPack {
    pub fn open(path: &Path) -> io::Result<Self> {
        let raw = std::fs::read(path)?;
        Self::from_bytes(&raw)
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        let bytes = self.to_bytes()?;
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        std::fs::write(path, bytes)
    }

    pub fn to_bytes(&self) -> io::Result<Vec<u8>> {
        let mut payload = Vec::new();
        for factor in &self.factors {
            let id_bytes = factor.id.as_bytes();
            let id_len = u16::try_from(id_bytes.len())
                .map_err(|_| invalid_data("GLMF0001 factor id too long"))?;
            let n_entries = u32::try_from(factor.entries.len())
                .map_err(|_| invalid_data("GLMF0001 too many factor entries"))?;

            payload.extend_from_slice(&id_len.to_le_bytes());
            payload.push(factor.layer_kind as u8);
            payload.push(0u8); // reserved
            payload.extend_from_slice(&factor.default_alpha.to_le_bytes());
            payload.extend_from_slice(&n_entries.to_le_bytes());
            payload.extend_from_slice(id_bytes);

            for e in &factor.entries {
                if e.u.len() != e.rows * e.rank || e.s.len() != e.rank || e.vt.len() != e.rank * e.cols {
                    return Err(invalid_data("GLMF0001 low-rank matrix shape mismatch"));
                }
                let layer_idx = u16::try_from(e.layer_idx)
                    .map_err(|_| invalid_data("GLMF0001 layer_idx overflow"))?;
                payload.extend_from_slice(&layer_idx.to_le_bytes());
                payload.extend_from_slice(&(e.proj_kind as u16).to_le_bytes());
                payload.extend_from_slice(&(e.rows as u32).to_le_bytes());
                payload.extend_from_slice(&(e.cols as u32).to_le_bytes());
                payload.extend_from_slice(&(e.rank as u32).to_le_bytes());
                for &v in &e.u {
                    payload.extend_from_slice(&v.to_le_bytes());
                }
                for &v in &e.s {
                    payload.extend_from_slice(&v.to_le_bytes());
                }
                for &v in &e.vt {
                    payload.extend_from_slice(&v.to_le_bytes());
                }
            }
        }

        let hash = fnv1a_64(&payload);
        let mut out = Vec::with_capacity(GLMF_HEADER_BYTES + payload.len());
        out.extend_from_slice(GLMF_MAGIC);
        out.extend_from_slice(&GLMF_VERSION.to_le_bytes());
        out.extend_from_slice(&(self.factors.len() as u32).to_le_bytes());
        out.extend_from_slice(&(self.d_model as u32).to_le_bytes());
        out.extend_from_slice(&(self.n_layers as u32).to_le_bytes());
        out.extend_from_slice(&(self.d_ff as u32).to_le_bytes());
        out.extend_from_slice(&hash.to_le_bytes());
        out.extend_from_slice(&payload);
        Ok(out)
    }

    pub fn from_bytes(raw: &[u8]) -> io::Result<Self> {
        if raw.len() < GLMF_HEADER_BYTES {
            return Err(invalid_data("GLMF0001 header truncated"));
        }
        if &raw[0..8] != GLMF_MAGIC {
            return Err(invalid_data("invalid GLMF0001 magic"));
        }
        let version = read_u32_le(raw, 8).ok_or_else(|| invalid_data("GLMF0001 version truncated"))?;
        if version != GLMF_VERSION {
            return Err(invalid_data("unsupported GLMF0001 version"));
        }
        let n_factors = read_u32_le(raw, 12).ok_or_else(|| invalid_data("GLMF0001 header truncated"))? as usize;
        let d_model = read_u32_le(raw, 16).ok_or_else(|| invalid_data("GLMF0001 header truncated"))? as usize;
        let n_layers = read_u32_le(raw, 20).ok_or_else(|| invalid_data("GLMF0001 header truncated"))? as usize;
        let d_ff = read_u32_le(raw, 24).ok_or_else(|| invalid_data("GLMF0001 header truncated"))? as usize;
        let payload_hash = read_u64_le(raw, 28).ok_or_else(|| invalid_data("GLMF0001 hash truncated"))?;

        if fnv1a_64(&raw[GLMF_HEADER_BYTES..]) != payload_hash {
            return Err(invalid_data("GLMF0001 payload FNV-1a checksum mismatch"));
        }

        let mut cur = GLMF_HEADER_BYTES;
        let mut factors = Vec::with_capacity(n_factors);
        for _ in 0..n_factors {
            let id_len = read_u16_le(raw, cur).ok_or_else(|| invalid_data("GLMF0001 factor header truncated"))? as usize;
            let kind_byte = *raw.get(cur + 2).ok_or_else(|| invalid_data("GLMF0001 factor kind truncated"))?;
            let layer_kind = GlmfLayerKind::from_u8(kind_byte)
                .ok_or_else(|| invalid_data("GLMF0001 invalid layer_kind"))?;
            let default_alpha = read_f32_le(raw, cur + 4).ok_or_else(|| invalid_data("GLMF0001 factor alpha truncated"))?;
            let n_entries = read_u32_le(raw, cur + 8).ok_or_else(|| invalid_data("GLMF0001 factor entries truncated"))? as usize;
            cur += 12;

            let id_bytes = slice_checked(raw, cur, id_len).ok_or_else(|| invalid_data("GLMF0001 factor id truncated"))?;
            let id = std::str::from_utf8(id_bytes)
                .map_err(|_| invalid_data("GLMF0001 invalid factor id utf8"))?
                .to_string();
            cur += id_len;

            let mut entries = Vec::with_capacity(n_entries);
            for _ in 0..n_entries {
                let layer_idx = read_u16_le(raw, cur).ok_or_else(|| invalid_data("GLMF0001 entry header truncated"))? as usize;
                let proj_raw = read_u16_le(raw, cur + 2).ok_or_else(|| invalid_data("GLMF0001 entry header truncated"))?;
                let proj_kind = LowRankProjKind::from_u16(proj_raw)
                    .ok_or_else(|| invalid_data("GLMF0001 invalid projection kind"))?;
                let rows = read_u32_le(raw, cur + 4).ok_or_else(|| invalid_data("GLMF0001 entry dims truncated"))? as usize;
                let cols = read_u32_le(raw, cur + 8).ok_or_else(|| invalid_data("GLMF0001 entry dims truncated"))? as usize;
                let rank = read_u32_le(raw, cur + 12).ok_or_else(|| invalid_data("GLMF0001 entry dims truncated"))? as usize;
                cur += 16;

                let u = read_f32_vec(raw, &mut cur, rows * rank)?;
                let s = read_f32_vec(raw, &mut cur, rank)?;
                let vt = read_f32_vec(raw, &mut cur, rank * cols)?;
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
            factors.push(GlmfFactorEntry {
                id,
                layer_kind,
                default_alpha,
                entries,
            });
        }

        if cur != raw.len() {
            return Err(invalid_data("GLMF0001 trailing bytes after payload"));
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

    pub fn get_factor(&self, id: &str) -> Option<&GlmfFactorEntry> {
        self.factors.iter().find(|f| f.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_glmh_conversion_roundtrip_and_tamper_rejection() {
        let model_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("ruhi_lexicon/data/rlnm_zh_tw.bin");
        if !model_path.is_file() {
            return;
        }
        let rlnm_bytes = std::fs::read(&model_path).expect("read rlnm_zh_tw.bin");
        let src_hdr = GlmhHeader::parse(&rlnm_bytes).expect("parse source header");
        let out_bytes = match src_hdr.quant_kind {
            GlmhQuantKind::Q8PerRow => {
                let glmh_bytes = convert_rlnm_bytes_to_glmh(&rlnm_bytes)
                    .expect("convert RLNM0001/Q8PerRow -> GLMH0001");
                let hdr = GlmhHeader::parse(&glmh_bytes).expect("parse GLMH0001 header");
                assert_eq!(&hdr.magic, GLMH_MAGIC);
                assert_eq!(hdr.quant_kind, GlmhQuantKind::Q8PerRow);
                assert_eq!(hdr.total_bytes, rlnm_bytes.len());
                glmh_bytes
            }
            GlmhQuantKind::Q4KBlock32 => {
                assert!(
                    convert_rlnm_bytes_to_glmh(&rlnm_bytes).is_err(),
                    "Q4KBlock32 source must reject Q8PerRow-only lossless convert"
                );
                let glmh_bytes = convert_rlnm_bytes_to_glmh_q4k(&rlnm_bytes)
                    .expect("convert Q4KBlock32 -> GLMH0001");
                let hdr = GlmhHeader::parse(&glmh_bytes).expect("parse GLMH0001 header");
                assert_eq!(&hdr.magic, GLMH_MAGIC);
                assert_eq!(hdr.quant_kind, GlmhQuantKind::Q4KBlock32);
                glmh_bytes
            }
        };

        let mut tampered = out_bytes;
        let idx = tampered.len() - 17;
        tampered[idx] ^= 0x55;
        assert!(GlmhHeader::parse(&tampered).is_err(), "tampered GLMH0001 must fail checksum");
    }

    #[test]
    fn test_q4k_block32_quantize_dequantize_and_dot_accuracy() {
        let row: Vec<f32> = (0..64).map(|i| ((i as f32) * 0.37 - 11.2).sin() * 1.4).collect();
        let x: Vec<f32> = (0..64).map(|i| ((i as f32) * 0.21 + 0.5).cos()).collect();

        let (packed, scales) = quantize_row_q4_k(&row);
        assert_eq!(scales.len(), 2);
        assert_eq!(packed.len(), 32);

        let deq = dequantize_row_q4_k(&packed, &scales, row.len());
        assert_eq!(deq.len(), row.len());

        let exact_dot: f32 = row.iter().zip(x.iter()).map(|(a, b)| a * b).sum();
        let q4_dot = dot_q4_k_f32(&packed, &scales, &x);
        let deq_dot: f32 = deq.iter().zip(x.iter()).map(|(a, b)| a * b).sum();

        assert!((q4_dot - deq_dot).abs() < 1e-5, "direct dot vs dequant dot mismatch");
        let row_norm = row.iter().map(|v| v * v).sum::<f32>().sqrt();
        let x_norm = x.iter().map(|v| v * v).sum::<f32>().sqrt();
        let norm_err = (q4_dot - exact_dot).abs() / (row_norm * x_norm).max(1.0);
        assert!(
            norm_err < 0.06,
            "Q4_K dot norm_err={} too high (exact={}, q4={})",
            norm_err,
            exact_dot,
            q4_dot
        );
    }

    #[test]
    fn test_glmf_hierarchical_factor_pack_roundtrip_and_tamper() {
        let pack = GlmfFactorPack {
            d_model: 8,
            n_layers: 2,
            d_ff: 16,
            factors: vec![
                GlmfFactorEntry {
                    id: "lang::zh_TW".to_string(),
                    layer_kind: GlmfLayerKind::Lang,
                    default_alpha: 1.0,
                    entries: vec![LowRankProjEntry {
                        layer_idx: 0,
                        proj_kind: LowRankProjKind::Wq,
                        rows: 8,
                        cols: 8,
                        rank: 2,
                        u: vec![0.1; 16],
                        s: vec![1.0, 0.5],
                        vt: vec![0.2; 16],
                    }],
                },
                GlmfFactorEntry {
                    id: "domain::tech_doc".to_string(),
                    layer_kind: GlmfLayerKind::Domain,
                    default_alpha: 0.65,
                    entries: vec![LowRankProjEntry {
                        layer_idx: 1,
                        proj_kind: LowRankProjKind::WDown,
                        rows: 8,
                        cols: 16,
                        rank: 2,
                        u: vec![-0.15; 16],
                        s: vec![0.8, 0.4],
                        vt: vec![0.05; 32],
                    }],
                },
                GlmfFactorEntry {
                    id: "user::personal_lora".to_string(),
                    layer_kind: GlmfLayerKind::UserContinual,
                    default_alpha: 0.35,
                    entries: vec![LowRankProjEntry {
                        layer_idx: 0,
                        proj_kind: LowRankProjKind::Wo,
                        rows: 8,
                        cols: 8,
                        rank: 1,
                        u: vec![0.3; 8],
                        s: vec![0.5],
                        vt: vec![-0.1; 8],
                    }],
                },
            ],
        };

        let mut bytes = pack.to_bytes().expect("serialize GLMF0001");
        let parsed = GlmfFactorPack::from_bytes(&bytes).expect("parse GLMF0001");
        assert_eq!(parsed, pack);
        assert_eq!(
            parsed.factor_ids(),
            vec!["lang::zh_TW", "domain::tech_doc", "user::personal_lora"]
        );
        assert_eq!(
            parsed.get_factor("user::personal_lora").unwrap().to_rlnm_adapter().kind,
            "user_continual"
        );

        let mid = bytes.len() / 2;
        bytes[mid] ^= 0xFF;
        assert!(GlmfFactorPack::from_bytes(&bytes).is_err());
    }
}
