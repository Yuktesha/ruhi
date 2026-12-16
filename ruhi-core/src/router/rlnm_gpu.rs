// SPDX-License-Identifier: Apache-2.0
// ruhi-core/src/router/rlnm_gpu.rs —
// 跨平台 `wgpu` Compute Shader GPU 推論後端（支援 Vulkan / DX12 / Metal，零 CUDA 依賴）。
// 與 `rlnm.rs` 共用同一份 RLNM0001 / GLMH0001 INT8 權重與字元前綴樹共用 KV-Cache 邏輯，
// 當硬體 GPU 不可用或裝置遺失時，呼叫端可無感自動回退至 CPU SIMD。

use std::sync::Arc;

use wgpu::util::DeviceExt;

use super::rlnm::{QuantMatrixSlice, RlnmModel, BOS_ID};

const MAX_GPU_NODES: usize = 512;
const MAX_GPU_EDGES: usize = 2048;
const MAX_GPU_ANC: usize = 65536;

/// WGSL 著色器原始碼：全自給自足、僅使用跨平台標準特性（無特殊擴充依賴）。
const RLNM_WGSL_SHADER: &str = r#"
struct Params {
    u0: u32,
    u1: u32,
    u2: u32,
    u3: u32,
    u4: u32,
    u5: u32,
    u6: u32,
    u7: u32,
};

@group(0) @binding(0) var<uniform> params: Params;

// ----------------------------------------------------------------------------
// 1. embed_lookup: unpack 4 x i8 per u32 (row-major [V, D/4]) * scale -> x
// params: u0 = n_nodes, u1 = d_model, u2 = k_u32 (D/4), u3 = vocab_size
// ----------------------------------------------------------------------------
@group(0) @binding(1) var<storage, read> emb_q: array<u32>;
@group(0) @binding(2) var<storage, read> emb_s: array<f32>;
@group(0) @binding(3) var<storage, read> tok_ids: array<u32>;
@group(0) @binding(4) var<storage, read_write> x_out: array<f32>;

@compute @workgroup_size(64, 1, 1)
fn embed_lookup(@builtin(global_invocation_id) gid: vec3<u32>) {
    let d_idx = gid.x;
    let m = gid.y;
    let n_nodes = params.u0;
    let d_model = params.u1;
    let k_u32 = params.u2;
    let vocab_size = params.u3;
    if (m >= n_nodes || d_idx >= d_model) {
        return;
    }
    let tok = min(tok_ids[m], vocab_size - 1u);
    let pack = emb_q[tok * k_u32 + (d_idx >> 2u)];
    let lane = d_idx & 3u;
    let shift = (3u - lane) * 8u;
    let q_i32 = (i32(pack << shift)) >> 24u;
    x_out[m * d_model + d_idx] = f32(q_i32) * emb_s[tok];
}

// ----------------------------------------------------------------------------
// 2. rmsnorm: 1 workgroup per node (size 256)
// params: u0 = n_nodes, u1 = d_model, u2 = rms_eps_bits, u3 = gamma_off_f32
// ----------------------------------------------------------------------------
@group(0) @binding(1) var<storage, read> norm_gamma: array<f32>;
@group(0) @binding(2) var<storage, read> norm_x: array<f32>;
@group(0) @binding(3) var<storage, read_write> norm_h: array<f32>;

var<workgroup> norm_smem: array<f32, 256>;

@compute @workgroup_size(256, 1, 1)
fn rmsnorm(
    @builtin(workgroup_id) wid: vec3<u32>,
    @builtin(local_invocation_id) lid: vec3<u32>,
) {
    let m = wid.x;
    let n_nodes = params.u0;
    let d_model = params.u1;
    if (m >= n_nodes) {
        return;
    }
    let tid = lid.x;
    let base = m * d_model;
    var ss = 0.0f;
    for (var i = tid; i < d_model; i = i + 256u) {
        let v = norm_x[base + i];
        ss = ss + v * v;
    }
    norm_smem[tid] = ss;
    workgroupBarrier();

    var stride = 128u;
    while (stride > 0u) {
        if (tid < stride) {
            norm_smem[tid] = norm_smem[tid] + norm_smem[tid + stride];
        }
        workgroupBarrier();
        stride = stride >> 1u;
    }

    let eps = bitcast<f32>(params.u2);
    let inv_rms = inverseSqrt(norm_smem[0] / f32(d_model) + eps);
    let g_off = params.u3;
    for (var i = tid; i < d_model; i = i + 256u) {
        norm_h[base + i] = norm_x[base + i] * inv_rms * norm_gamma[g_off + i];
    }
}

// ----------------------------------------------------------------------------
// 3. matmul_i8: Y[m, r] = (add_res ? Y[m, r] : 0) + scale[r] * dot(X[m,:], W[r,:])
//    W packed transposed as [K/4, R] u32 so adjacent threads `r` coalesce 100%.
// params: u0 = rows (R), u1 = cols (K), u2 = batch (M), u3 = out_stride, u4 = out_row_off, u5 = add_residual
// ----------------------------------------------------------------------------
@group(0) @binding(1) var<storage, read> mm_w_q: array<u32>;
@group(0) @binding(2) var<storage, read> mm_w_s: array<f32>;
@group(0) @binding(3) var<storage, read> mm_x: array<f32>;
@group(0) @binding(4) var<storage, read_write> mm_y: array<f32>;

@compute @workgroup_size(64, 1, 1)
fn matmul_i8(@builtin(global_invocation_id) gid: vec3<u32>) {
    let r = gid.x;
    let m0 = gid.y * 4u;
    let rows = params.u0;
    let cols = params.u1;
    let batch = params.u2;
    if (r >= rows || m0 >= batch) {
        return;
    }
    let m1 = m0 + 1u;
    let m2 = m0 + 2u;
    let m3 = m0 + 3u;
    let has1 = m1 < batch;
    let has2 = m2 < batch;
    let has3 = m3 < batch;

    let k_u32 = cols >> 2u;
    let x_base0 = m0 * cols;
    let x_base1 = select(0u, m1 * cols, has1);
    let x_base2 = select(0u, m2 * cols, has2);
    let x_base3 = select(0u, m3 * cols, has3);

    var acc0 = 0.0f;
    var acc1 = 0.0f;
    var acc2 = 0.0f;
    var acc3 = 0.0f;

    for (var k4 = 0u; k4 < k_u32; k4 = k4 + 1u) {
        let p = mm_w_q[k4 * rows + r];
        let w0 = f32((i32(p << 24u)) >> 24u);
        let w1 = f32((i32(p << 16u)) >> 24u);
        let w2 = f32((i32(p << 8u)) >> 24u);
        let w3 = f32((i32(p)) >> 24u);
        let k = k4 << 2u;

        acc0 = acc0 + w0 * mm_x[x_base0 + k]
                    + w1 * mm_x[x_base0 + k + 1u]
                    + w2 * mm_x[x_base0 + k + 2u]
                    + w3 * mm_x[x_base0 + k + 3u];
        if (has1) {
            acc1 = acc1 + w0 * mm_x[x_base1 + k]
                        + w1 * mm_x[x_base1 + k + 1u]
                        + w2 * mm_x[x_base1 + k + 2u]
                        + w3 * mm_x[x_base1 + k + 3u];
        }
        if (has2) {
            acc2 = acc2 + w0 * mm_x[x_base2 + k]
                        + w1 * mm_x[x_base2 + k + 1u]
                        + w2 * mm_x[x_base2 + k + 2u]
                        + w3 * mm_x[x_base2 + k + 3u];
        }
        if (has3) {
            acc3 = acc3 + w0 * mm_x[x_base3 + k]
                        + w1 * mm_x[x_base3 + k + 1u]
                        + w2 * mm_x[x_base3 + k + 2u]
                        + w3 * mm_x[x_base3 + k + 3u];
        }
    }

    let s = mm_w_s[r];
    let stride = params.u3;
    let out_off = params.u4;
    let add_res = params.u5 != 0u;

    let o0 = (out_off + m0) * stride + r;
    mm_y[o0] = select(acc0 * s, mm_y[o0] + acc0 * s, add_res);
    if (has1) {
        let o1 = (out_off + m1) * stride + r;
        mm_y[o1] = select(acc1 * s, mm_y[o1] + acc1 * s, add_res);
    }
    if (has2) {
        let o2 = (out_off + m2) * stride + r;
        mm_y[o2] = select(acc2 * s, mm_y[o2] + acc2 * s, add_res);
    }
    if (has3) {
        let o3 = (out_off + m3) * stride + r;
        mm_y[o3] = select(acc3 * s, mm_y[o3] + acc3 * s, add_res);
    }
}

// ----------------------------------------------------------------------------
// 4. rope_inplace: apply RoPE to Q[0..] and K[k_row_off..]
// params: u0 = n_nodes, u1 = n_heads, u2 = head_dim, u3 = d_model, u4 = k_row_off
// ----------------------------------------------------------------------------
@group(0) @binding(1) var<storage, read> rope_cos: array<f32>;
@group(0) @binding(2) var<storage, read> rope_sin: array<f32>;
@group(0) @binding(3) var<storage, read> rope_pos: array<u32>;
@group(0) @binding(4) var<storage, read_write> rope_q: array<f32>;
@group(0) @binding(5) var<storage, read_write> rope_k: array<f32>;

@compute @workgroup_size(64, 1, 1)
fn rope_inplace(@builtin(global_invocation_id) gid: vec3<u32>) {
    let idx = gid.x;
    let m = gid.y;
    let n_nodes = params.u0;
    let n_heads = params.u1;
    let head_dim = params.u2;
    let half = head_dim >> 1u;
    let total_pairs = n_heads * half;
    if (m >= n_nodes || idx >= total_pairs) {
        return;
    }
    let h = idx / half;
    let k = idx % half;
    let pos = rope_pos[m];
    let c = rope_cos[pos * half + k];
    let s = rope_sin[pos * half + k];

    let d_model = params.u3;
    let local_off = h * head_dim + k * 2u;

    let q0_idx = m * d_model + local_off;
    let qe = rope_q[q0_idx];
    let qo = rope_q[q0_idx + 1u];
    rope_q[q0_idx] = qe * c - qo * s;
    rope_q[q0_idx + 1u] = qe * s + qo * c;

    let k0_idx = (params.u4 + m) * d_model + local_off;
    let ke = rope_k[k0_idx];
    let ko = rope_k[k0_idx + 1u];
    rope_k[k0_idx] = ke * c - ko * s;
    rope_k[k0_idx + 1u] = ke * s + ko * c;
}

// ----------------------------------------------------------------------------
// 5. tree_attention: 1 workgroup per (node m, head h), Online Softmax over anc_list
//    Supports head_dim <= 256 (looping in 64-wide stripes).
// params: u0 = n_nodes, u1 = n_heads, u2 = head_dim, u3 = d_model, u4 = attn_scale_bits
// ----------------------------------------------------------------------------
@group(0) @binding(1) var<storage, read> att_q: array<f32>;
@group(0) @binding(2) var<storage, read> att_k: array<f32>;
@group(0) @binding(3) var<storage, read> att_v: array<f32>;
@group(0) @binding(4) var<storage, read> anc_offsets: array<u32>;
@group(0) @binding(5) var<storage, read> anc_list: array<u32>;
@group(0) @binding(6) var<storage, read_write> att_out: array<f32>;

var<workgroup> att_smem: array<f32, 64>;

@compute @workgroup_size(64, 1, 1)
fn tree_attention(
    @builtin(workgroup_id) wid: vec3<u32>,
    @builtin(local_invocation_id) lid: vec3<u32>,
) {
    let m = wid.x;
    let h = wid.y;
    let n_nodes = params.u0;
    let n_heads = params.u1;
    let head_dim = params.u2;
    let d_model = params.u3;
    if (m >= n_nodes || h >= n_heads) {
        return;
    }
    let tid = lid.x;
    let h_off = h * head_dim;
    let q_base = m * d_model + h_off;
    let attn_scale = bitcast<f32>(params.u4);

    var q_reg: array<f32, 4>;
    var acc_reg: array<f32, 4>;
    for (var ch = 0u; ch < 4u; ch = ch + 1u) {
        let j = tid + ch * 64u;
        q_reg[ch] = select(0.0f, att_q[q_base + j], j < head_dim);
        acc_reg[ch] = 0.0f;
    }

    let a_start = anc_offsets[m];
    let a_end = anc_offsets[m + 1u];
    var max_s = -1e30f;
    var sum_exp = 0.0f;

    for (var a = a_start; a < a_end; a = a + 1u) {
        let node_k = anc_list[a];
        let kv_base = node_k * d_model + h_off;
        var partial = 0.0f;
        for (var ch = 0u; ch < 4u; ch = ch + 1u) {
            let j = tid + ch * 64u;
            if (j < head_dim) {
                partial = partial + q_reg[ch] * att_k[kv_base + j];
            }
        }
        att_smem[tid] = partial;
        workgroupBarrier();

        var s = 32u;
        while (s > 0u) {
            if (tid < s) {
                att_smem[tid] = att_smem[tid] + att_smem[tid + s];
            }
            workgroupBarrier();
            s = s >> 1u;
        }
        let sc = att_smem[0] * attn_scale;
        workgroupBarrier();

        if (sc > max_s) {
            let scale_old = exp(max_s - sc);
            sum_exp = sum_exp * scale_old + 1.0f;
            for (var ch = 0u; ch < 4u; ch = ch + 1u) {
                let j = tid + ch * 64u;
                if (j < head_dim) {
                    acc_reg[ch] = acc_reg[ch] * scale_old + att_v[kv_base + j];
                }
            }
            max_s = sc;
        } else {
            let w = exp(sc - max_s);
            sum_exp = sum_exp + w;
            for (var ch = 0u; ch < 4u; ch = ch + 1u) {
                let j = tid + ch * 64u;
                if (j < head_dim) {
                    acc_reg[ch] = acc_reg[ch] + w * att_v[kv_base + j];
                }
            }
        }
    }

    let inv_sum = 1.0f / max(sum_exp, 1e-30f);
    let out_base = m * d_model + h_off;
    for (var ch = 0u; ch < 4u; ch = ch + 1u) {
        let j = tid + ch * 64u;
        if (j < head_dim) {
            att_out[out_base + j] = acc_reg[ch] * inv_sum;
        }
    }
}

// ----------------------------------------------------------------------------
// 6. swiglu_inplace: gate[i] = (g / (1 + exp(-clamp(g, -60, 60)))) * up[i]
// params: u0 = count (n_nodes * d_ff)
// ----------------------------------------------------------------------------
@group(0) @binding(1) var<storage, read_write> sg_gate: array<f32>;
@group(0) @binding(2) var<storage, read> sg_up: array<f32>;

@compute @workgroup_size(256, 1, 1)
fn swiglu_inplace(@builtin(global_invocation_id) gid: vec3<u32>) {
    let idx = gid.x;
    if (idx >= params.u0) {
        return;
    }
    let g = sg_gate[idx];
    let gc = clamp(g, -60.0f, 60.0f);
    let sig = 1.0f / (1.0f + exp(-gc));
    sg_gate[idx] = (g * sig) * sg_up[idx];
}

// ----------------------------------------------------------------------------
// 7. gather_rows: compact active logit rows from x_in into x_compact
// params: u0 = m_logit, u1 = d_model
// ----------------------------------------------------------------------------
@group(0) @binding(1) var<storage, read> gath_in: array<f32>;
@group(0) @binding(2) var<storage, read> gath_idx: array<u32>;
@group(0) @binding(3) var<storage, read_write> gath_out: array<f32>;

@compute @workgroup_size(64, 1, 1)
fn gather_rows(@builtin(global_invocation_id) gid: vec3<u32>) {
    let j = gid.x;
    let slot = gid.y;
    let m_logit = params.u0;
    let d_model = params.u1;
    if (slot >= m_logit || j >= d_model) {
        return;
    }
    let src_row = gath_idx[slot];
    gath_out[slot * d_model + j] = gath_in[src_row * d_model + j];
}

// ----------------------------------------------------------------------------
// 8. log_softmax_lse: 1 workgroup per logit slot (size 256), writes lse[slot]
// params: u0 = m_logit, u1 = vocab_size
// ----------------------------------------------------------------------------
@group(0) @binding(1) var<storage, read> ls_logits: array<f32>;
@group(0) @binding(2) var<storage, read_write> ls_lse: array<f32>;

var<workgroup> ls_smem: array<f32, 256>;

@compute @workgroup_size(256, 1, 1)
fn log_softmax_lse(
    @builtin(workgroup_id) wid: vec3<u32>,
    @builtin(local_invocation_id) lid: vec3<u32>,
) {
    let slot = wid.x;
    if (slot >= params.u0) {
        return;
    }
    let tid = lid.x;
    let v = params.u1;
    let base = slot * v;

    var local_max = -1e30f;
    for (var i = tid; i < v; i = i + 256u) {
        local_max = max(local_max, ls_logits[base + i]);
    }
    ls_smem[tid] = local_max;
    workgroupBarrier();

    var stride = 128u;
    while (stride > 0u) {
        if (tid < stride) {
            ls_smem[tid] = max(ls_smem[tid], ls_smem[tid + stride]);
        }
        workgroupBarrier();
        stride = stride >> 1u;
    }
    let row_max = ls_smem[0];
    workgroupBarrier();

    var local_sum = 0.0f;
    for (var i = tid; i < v; i = i + 256u) {
        local_sum = local_sum + exp(ls_logits[base + i] - row_max);
    }
    ls_smem[tid] = local_sum;
    workgroupBarrier();

    stride = 128u;
    while (stride > 0u) {
        if (tid < stride) {
            ls_smem[tid] = ls_smem[tid] + ls_smem[tid + stride];
        }
        workgroupBarrier();
        stride = stride >> 1u;
    }
    if (tid == 0u) {
        ls_lse[slot] = row_max + log(ls_smem[0]);
    }
}

// ----------------------------------------------------------------------------
// 9. extract_edge_logp: gather log_p for each Trie edge
//    If edge_slot[e] == 0xFFFFFFFFu, read from cached prefix_logits[edge_tok[e]].
// params: u0 = n_edges, u1 = vocab_size
// ----------------------------------------------------------------------------
@group(0) @binding(1) var<storage, read> ex_logits: array<f32>;
@group(0) @binding(2) var<storage, read> ex_lse: array<f32>;
@group(0) @binding(3) var<storage, read> ex_pref_logits: array<f32>;
@group(0) @binding(4) var<storage, read> ex_edge_slot: array<u32>;
@group(0) @binding(5) var<storage, read> ex_edge_tok: array<u32>;
@group(0) @binding(6) var<storage, read_write> ex_edge_lp: array<f32>;

@compute @workgroup_size(64, 1, 1)
fn extract_edge_logp(@builtin(global_invocation_id) gid: vec3<u32>) {
    let e = gid.x;
    if (e >= params.u0) {
        return;
    }
    let slot = ex_edge_slot[e];
    let tok = ex_edge_tok[e];
    if (slot == 0xFFFFFFFFu) {
        ex_edge_lp[e] = ex_pref_logits[tok];
    } else {
        let v = params.u1;
        ex_edge_lp[e] = ex_logits[slot * v + tok] - ex_lse[slot];
    }
}

// ----------------------------------------------------------------------------
// 10. cache_root_logp: write normalized log_p for prefix root slot into pref_logits[0..V]
// params: u0 = root_slot, u1 = vocab_size
// ----------------------------------------------------------------------------
@group(0) @binding(1) var<storage, read> cr_logits: array<f32>;
@group(0) @binding(2) var<storage, read> cr_lse: array<f32>;
@group(0) @binding(3) var<storage, read_write> cr_pref_logits: array<f32>;

@compute @workgroup_size(256, 1, 1)
fn cache_root_logp(@builtin(global_invocation_id) gid: vec3<u32>) {
    let tid = gid.x;
    let v = params.u1;
    if (tid >= v) {
        return;
    }
    let slot = params.u0;
    cr_pref_logits[tid] = cr_logits[slot * v + tid] - cr_lse[slot];
}
"#;

#[repr(C)]
#[derive(Clone, Copy)]
struct GpuUniformParams {
    u0: u32,
    u1: u32,
    u2: u32,
    u3: u32,
    u4: u32,
    u5: u32,
    u6: u32,
    u7: u32,
}

impl GpuUniformParams {
    #[inline]
    fn as_bytes(&self) -> &[u8] {
        // SAFETY: `GpuUniformParams` is `#[repr(C)]` containing 8 `u32`s with no padding bytes.
        unsafe {
            std::slice::from_raw_parts(
                self as *const Self as *const u8,
                std::mem::size_of::<Self>(),
            )
        }
    }
}

/// 跨平台 GPU 裝置與編譯妥之 WGSL Compute Pipeline（支援 Vulkan / DX12 / Metal，自動拒絕軟體模擬器）。
pub struct GpuContext {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub adapter_name: String,
    pub backend_name: String,
    bgl_embed: wgpu::BindGroupLayout,
    bgl_rmsnorm: wgpu::BindGroupLayout,
    bgl_matmul: wgpu::BindGroupLayout,
    bgl_rope: wgpu::BindGroupLayout,
    bgl_attn: wgpu::BindGroupLayout,
    bgl_swiglu: wgpu::BindGroupLayout,
    bgl_gather: wgpu::BindGroupLayout,
    bgl_lse: wgpu::BindGroupLayout,
    bgl_edge: wgpu::BindGroupLayout,
    bgl_cache_root: wgpu::BindGroupLayout,
    pipe_embed: wgpu::ComputePipeline,
    pipe_rmsnorm: wgpu::ComputePipeline,
    pipe_matmul: wgpu::ComputePipeline,
    pipe_rope: wgpu::ComputePipeline,
    pipe_attn: wgpu::ComputePipeline,
    pipe_swiglu: wgpu::ComputePipeline,
    pipe_gather: wgpu::ComputePipeline,
    pipe_lse: wgpu::ComputePipeline,
    pipe_edge: wgpu::ComputePipeline,
    pipe_cache_root: wgpu::ComputePipeline,
}

fn storage_entry(binding: u32, read_only: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn uniform_entry(binding: u32, dynamic_offset: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: dynamic_offset,
            min_binding_size: wgpu::BufferSize::new(32),
        },
        count: None,
    }
}

fn make_bgl(device: &wgpu::Device, label: &str, ro_flags: &[bool]) -> wgpu::BindGroupLayout {
    let mut entries = Vec::with_capacity(1 + ro_flags.len());
    entries.push(uniform_entry(0, true));
    for (idx, &ro) in ro_flags.iter().enumerate() {
        entries.push(storage_entry((idx + 1) as u32, ro));
    }
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &entries,
    })
}

fn make_pipe(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    bgl: &wgpu::BindGroupLayout,
    entry: &str,
) -> wgpu::ComputePipeline {
    let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(entry),
        bind_group_layouts: &[bgl],
        push_constant_ranges: &[],
    });
    device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some(entry),
        layout: Some(&pl),
        module: shader,
        entry_point: Some(entry),
        compilation_options: Default::default(),
        cache: None,
    })
}

impl GpuContext {
    /// 探測並初始化跨平台硬體 GPU 計算上下文；若僅存在軟體/CPU 模擬器或初始化失敗則回傳 `Err`。
    pub fn try_init() -> Result<Arc<Self>, String> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..Default::default()
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
        }))
        .ok_or_else(|| "找不到支援 Compute Shader 的硬體 GPU Adapter".to_string())?;

        let info = adapter.get_info();
        if matches!(info.device_type, wgpu::DeviceType::Cpu) {
            return Err(format!(
                "偵測到軟體模擬器 {:?} ({:?})，改用 CPU SIMD",
                info.name, info.backend
            ));
        }

        let adapter_limits = adapter.limits();
        let mut req_limits = wgpu::Limits::default().using_resolution(adapter_limits.clone());
        req_limits.max_storage_buffer_binding_size = adapter_limits
            .max_storage_buffer_binding_size
            .min(256 * 1024 * 1024);
        req_limits.max_buffer_size = adapter_limits.max_buffer_size.min(512 * 1024 * 1024);

        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("ruhi_rlnm_gpu"),
                required_features: wgpu::Features::empty(),
                required_limits: req_limits,
                memory_hints: wgpu::MemoryHints::Performance,
            },
            None,
        ))
        .map_err(|e| format!("GPU request_device 失敗: {}", e))?;

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rlnm_wgsl"),
            source: wgpu::ShaderSource::Wgsl(RLNM_WGSL_SHADER.into()),
        });

        let bgl_embed = make_bgl(&device, "bgl_embed", &[true, true, true, false]);
        let bgl_rmsnorm = make_bgl(&device, "bgl_rmsnorm", &[true, true, false]);
        let bgl_matmul = make_bgl(&device, "bgl_matmul", &[true, true, true, false]);
        let bgl_rope = make_bgl(&device, "bgl_rope", &[true, true, true, false, false]);
        let bgl_attn = make_bgl(&device, "bgl_attn", &[true, true, true, true, true, false]);
        let bgl_swiglu = make_bgl(&device, "bgl_swiglu", &[false, true]);
        let bgl_gather = make_bgl(&device, "bgl_gather", &[true, true, false]);
        let bgl_lse = make_bgl(&device, "bgl_lse", &[true, false]);
        let bgl_edge = make_bgl(&device, "bgl_edge", &[true, true, true, true, true, false]);
        let bgl_cache_root = make_bgl(&device, "bgl_cache_root", &[true, true, false]);

        let pipe_embed = make_pipe(&device, &shader, &bgl_embed, "embed_lookup");
        let pipe_rmsnorm = make_pipe(&device, &shader, &bgl_rmsnorm, "rmsnorm");
        let pipe_matmul = make_pipe(&device, &shader, &bgl_matmul, "matmul_i8");
        let pipe_rope = make_pipe(&device, &shader, &bgl_rope, "rope_inplace");
        let pipe_attn = make_pipe(&device, &shader, &bgl_attn, "tree_attention");
        let pipe_swiglu = make_pipe(&device, &shader, &bgl_swiglu, "swiglu_inplace");
        let pipe_gather = make_pipe(&device, &shader, &bgl_gather, "gather_rows");
        let pipe_lse = make_pipe(&device, &shader, &bgl_lse, "log_softmax_lse");
        let pipe_edge = make_pipe(&device, &shader, &bgl_edge, "extract_edge_logp");
        let pipe_cache_root = make_pipe(&device, &shader, &bgl_cache_root, "cache_root_logp");

        Ok(Arc::new(Self {
            device,
            queue,
            adapter_name: info.name,
            backend_name: format!("{:?}", info.backend),
            bgl_embed,
            bgl_rmsnorm,
            bgl_matmul,
            bgl_rope,
            bgl_attn,
            bgl_swiglu,
            bgl_gather,
            bgl_lse,
            bgl_edge,
            bgl_cache_root,
            pipe_embed,
            pipe_rmsnorm,
            pipe_matmul,
            pipe_rope,
            pipe_attn,
            pipe_swiglu,
            pipe_gather,
            pipe_lse,
            pipe_edge,
            pipe_cache_root,
        }))
    }
}

struct GpuQuantMat {
    q_buf: wgpu::Buffer,
    s_buf: wgpu::Buffer,
}

#[allow(dead_code)]
struct GpuLayerBuffers {
    wq: GpuQuantMat,
    wk: GpuQuantMat,
    wv: GpuQuantMat,
    wo: GpuQuantMat,
    w_gate: GpuQuantMat,
    w_up: GpuQuantMat,
    w_down: GpuQuantMat,
    bg_wq: wgpu::BindGroup,
    bg_wk: wgpu::BindGroup,
    bg_wv: wgpu::BindGroup,
    bg_wo: wgpu::BindGroup,
    bg_wg: wgpu::BindGroup,
    bg_wu: wgpu::BindGroup,
    bg_wd: wgpu::BindGroup,
}

struct GpuStaticBindGroups {
    bg_embed: wgpu::BindGroup,
    bg_norm_x_h: wgpu::BindGroup,
    bg_rope: wgpu::BindGroup,
    bg_attn: wgpu::BindGroup,
    bg_swiglu: wgpu::BindGroup,
    bg_gather: wgpu::BindGroup,
    bg_norm_final: wgpu::BindGroup,
    bg_lm_head: wgpu::BindGroup,
    bg_lse: wgpu::BindGroup,
    bg_cr: wgpu::BindGroup,
    bg_edge: wgpu::BindGroup,
}

struct UniformRing {
    stride: usize,
    raw: Vec<u8>,
    count: usize,
    max_slots: usize,
}

impl UniformRing {
    fn new(device: &wgpu::Device, max_slots: usize) -> (Self, wgpu::Buffer) {
        let min_align = device.limits().min_uniform_buffer_offset_alignment.max(32) as usize;
        let stride = min_align.max(32);
        let size = max_slots * stride;
        let buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("rlnm_uniform_ring"),
            size: size as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        (
            Self {
                stride,
                raw: vec![0u8; size],
                count: 0,
                max_slots,
            },
            buf,
        )
    }

    fn reset(&mut self) {
        self.count = 0;
    }

    fn push(&mut self, p: GpuUniformParams) -> Result<u32, String> {
        if self.count >= self.max_slots {
            return Err("GPU uniform ring overflow".to_string());
        }
        let off = self.count * self.stride;
        self.raw[off..off + 32].copy_from_slice(p.as_bytes());
        self.count += 1;
        Ok(off as u32)
    }

    fn flush(&self, queue: &wgpu::Queue, buf: &wgpu::Buffer) {
        if self.count > 0 {
            queue.write_buffer(buf, 0, &self.raw[..self.count * self.stride]);
        }
    }
}

struct GpuWorkspace {
    uniform_buf: wgpu::Buffer,
    tok_ids: wgpu::Buffer,
    batch_pos: wgpu::Buffer,
    anc_offsets: wgpu::Buffer,
    anc_list: wgpu::Buffer,
    gather_idx: wgpu::Buffer,
    edge_slot: wgpu::Buffer,
    edge_tok: wgpu::Buffer,
    x: wgpu::Buffer,
    h: wgpu::Buffer,
    q: wgpu::Buffer,
    k: wgpu::Buffer,
    v: wgpu::Buffer,
    attn_out: wgpu::Buffer,
    gate: wgpu::Buffer,
    up: wgpu::Buffer,
    h_logits: wgpu::Buffer,
    logits: wgpu::Buffer,
    lse: wgpu::Buffer,
    edge_lp: wgpu::Buffer,
    edge_lp_staging: wgpu::Buffer,
    pref_k_cache: wgpu::Buffer,
    pref_v_cache: wgpu::Buffer,
    pref_logits: wgpu::Buffer,
    cached_prefix_toks: Vec<u32>,
    cached_prefix_valid: bool,
    uniforms: UniformRing,
}

fn make_storage_buf(device: &wgpu::Device, label: &str, bytes: u64, usage: wgpu::BufferUsages) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: bytes.max(32),
        usage,
        mapped_at_creation: false,
    })
}

fn make_init_buf(device: &wgpu::Device, label: &str, data: &[u8]) -> wgpu::Buffer {
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(label),
        contents: if data.is_empty() { &[0u8; 32] } else { data },
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
    })
}

fn pack_i8_row_major(raw: &[u8], mat: QuantMatrixSlice) -> (Vec<u8>, Vec<u8>) {
    let k_u32 = mat.cols / 4;
    let mut q_u32 = vec![0u32; mat.rows * k_u32];
    for r in 0..mat.rows {
        let src_row = mat.off_q + r * mat.cols;
        for k4 in 0..k_u32 {
            let b0 = raw[src_row + k4 * 4] as u32;
            let b1 = raw[src_row + k4 * 4 + 1] as u32;
            let b2 = raw[src_row + k4 * 4 + 2] as u32;
            let b3 = raw[src_row + k4 * 4 + 3] as u32;
            q_u32[r * k_u32 + k4] = b0 | (b1 << 8) | (b2 << 16) | (b3 << 24);
        }
    }
    let s_bytes = &raw[mat.off_s..mat.off_s + mat.rows * 4];
    let q_bytes = unsafe {
        std::slice::from_raw_parts(q_u32.as_ptr() as *const u8, q_u32.len() * 4).to_vec()
    };
    (q_bytes, s_bytes.to_vec())
}

fn pack_i8_col_u32(raw: &[u8], mat: QuantMatrixSlice) -> (Vec<u8>, Vec<u8>) {
    let k_u32 = mat.cols / 4;
    let mut q_u32 = vec![0u32; k_u32 * mat.rows];
    for r in 0..mat.rows {
        let src_row = mat.off_q + r * mat.cols;
        for k4 in 0..k_u32 {
            let b0 = raw[src_row + k4 * 4] as u32;
            let b1 = raw[src_row + k4 * 4 + 1] as u32;
            let b2 = raw[src_row + k4 * 4 + 2] as u32;
            let b3 = raw[src_row + k4 * 4 + 3] as u32;
            q_u32[k4 * mat.rows + r] = b0 | (b1 << 8) | (b2 << 16) | (b3 << 24);
        }
    }
    let s_bytes = &raw[mat.off_s..mat.off_s + mat.rows * 4];
    let q_bytes = unsafe {
        std::slice::from_raw_parts(q_u32.as_ptr() as *const u8, q_u32.len() * 4).to_vec()
    };
    (q_bytes, s_bytes.to_vec())
}

fn upload_col_mat(
    device: &wgpu::Device,
    raw: &[u8],
    mat: QuantMatrixSlice,
    label: &str,
) -> GpuQuantMat {
    let (q_bytes, s_bytes) = pack_i8_col_u32(raw, mat);
    GpuQuantMat {
        q_buf: make_init_buf(device, &format!("{label}_q"), &q_bytes),
        s_buf: make_init_buf(device, &format!("{label}_s"), &s_bytes),
    }
}

fn u32_as_bytes(s: &[u32]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(s.as_ptr() as *const u8, s.len() * 4) }
}

fn f32_as_bytes(s: &[f32]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(s.as_ptr() as *const u8, s.len() * 4) }
}

/// GPU 常駐權重與前綴共用 KV-Cache 之神經重排引擎（對應 `RlnmModel`）。
pub struct RlnmGpuModel {
    ctx: Arc<GpuContext>,
    cpu_ref: Arc<RlnmModel>,
    #[allow(dead_code)]
    tok_emb_row: GpuQuantMat,
    #[allow(dead_code)]
    tok_emb_col: GpuQuantMat,
    #[allow(dead_code)]
    norms_buf: wgpu::Buffer,
    norm_final_off_f32: u32,
    attn_norm_offs_f32: Vec<u32>,
    ffn_norm_offs_f32: Vec<u32>,
    #[allow(dead_code)]
    rope_cos_buf: wgpu::Buffer,
    #[allow(dead_code)]
    rope_sin_buf: wgpu::Buffer,
    layers: Vec<GpuLayerBuffers>,
    bgs: GpuStaticBindGroups,
    ws: GpuWorkspace,
}

impl RlnmGpuModel {
    /// 將已驗證通過之 `RlnmModel` INT8 權重上傳至 GPU VRAM（單次初始化，推論零權重拷貝）。
    pub fn from_rlnm(ctx: Arc<GpuContext>, model: Arc<RlnmModel>) -> Result<Self, String> {
        let d = model.cfg.d_model;
        let f = model.cfg.d_ff;
        let h_dim = model.cfg.head_dim;
        let v = model.cfg.vocab_size;
        if d % 4 != 0 || f % 4 != 0 {
            return Err(format!(
                "GPU INT8 打包要求 d_model({}) 與 d_ff({}) 皆須為 4 的倍數",
                d, f
            ));
        }
        if h_dim > 256 {
            return Err(format!("head_dim={} 超過 WGSL 上限 256", h_dim));
        }

        let raw = model.raw_bytes();
        let dev = &ctx.device;

        let tok_slice = model.tok_emb_slice();
        let (emb_rq, emb_rs) = pack_i8_row_major(raw, tok_slice);
        let tok_emb_row = GpuQuantMat {
            q_buf: make_init_buf(dev, "tok_emb_row_q", &emb_rq),
            s_buf: make_init_buf(dev, "tok_emb_row_s", &emb_rs),
        };
        let tok_emb_col = upload_col_mat(dev, raw, tok_slice, "tok_emb_col");

        // 合併所有 layer norms 與 norm_final 至單一 norms_buf，以 offset 定址節省 BindGroup 切換
        let layer_offs = model.layer_offsets();
        let n_layers = layer_offs.len();
        let total_norm_f32 = (2 * n_layers + 1) * d;
        let mut norms_bytes = Vec::with_capacity(total_norm_f32 * 4);
        let mut attn_norm_offs_f32 = Vec::with_capacity(n_layers);
        let mut ffn_norm_offs_f32 = Vec::with_capacity(n_layers);

        for lo in layer_offs {
            attn_norm_offs_f32.push((norms_bytes.len() / 4) as u32);
            norms_bytes.extend_from_slice(&raw[lo.off_attn_norm..lo.off_attn_norm + d * 4]);
            ffn_norm_offs_f32.push((norms_bytes.len() / 4) as u32);
            norms_bytes.extend_from_slice(&raw[lo.off_ffn_norm..lo.off_ffn_norm + d * 4]);
        }
        let norm_final_off_f32 = (norms_bytes.len() / 4) as u32;
        norms_bytes.extend_from_slice(&raw[model.off_norm_final()..model.off_norm_final() + d * 4]);
        let norms_buf = make_init_buf(dev, "norms_buf", &norms_bytes);

        let (rope_cos, rope_sin) = model.rope_tables();
        let rope_cos_buf = make_init_buf(dev, "rope_cos", f32_as_bytes(rope_cos));
        let rope_sin_buf = make_init_buf(dev, "rope_sin", f32_as_bytes(rope_sin));

        let mut layers_mats = Vec::with_capacity(n_layers);
        for (li, lo) in layer_offs.iter().enumerate() {
            layers_mats.push((
                upload_col_mat(dev, raw, lo.wq, &format!("l{li}_wq")),
                upload_col_mat(dev, raw, lo.wk, &format!("l{li}_wk")),
                upload_col_mat(dev, raw, lo.wv, &format!("l{li}_wv")),
                upload_col_mat(dev, raw, lo.wo, &format!("l{li}_wo")),
                upload_col_mat(dev, raw, lo.w_gate, &format!("l{li}_wg")),
                upload_col_mat(dev, raw, lo.w_up, &format!("l{li}_wu")),
                upload_col_mat(dev, raw, lo.w_down, &format!("l{li}_wd")),
            ));
        }

        let rw_s = wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC;
        let ro_d = wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST;
        let max_nodes_u64 = MAX_GPU_NODES as u64;
        let kv_stride_bytes = (model.cfg.max_seq_len * d * 4) as u64;

        let (uniforms_ring, uniform_buf) = UniformRing::new(dev, 512);
        let ws = GpuWorkspace {
            uniform_buf,
            tok_ids: make_storage_buf(dev, "ws_tok_ids", max_nodes_u64 * 4, ro_d),
            batch_pos: make_storage_buf(dev, "ws_batch_pos", max_nodes_u64 * 4, ro_d),
            anc_offsets: make_storage_buf(dev, "ws_anc_offsets", (max_nodes_u64 + 1) * 4, ro_d),
            anc_list: make_storage_buf(dev, "ws_anc_list", (MAX_GPU_ANC * 4) as u64, ro_d),
            gather_idx: make_storage_buf(dev, "ws_gather_idx", max_nodes_u64 * 4, ro_d),
            edge_slot: make_storage_buf(dev, "ws_edge_slot", (MAX_GPU_EDGES * 4) as u64, ro_d),
            edge_tok: make_storage_buf(dev, "ws_edge_tok", (MAX_GPU_EDGES * 4) as u64, ro_d),
            x: make_storage_buf(dev, "ws_x", max_nodes_u64 * (d as u64) * 4, rw_s),
            h: make_storage_buf(dev, "ws_h", max_nodes_u64 * (d as u64) * 4, rw_s),
            q: make_storage_buf(dev, "ws_q", max_nodes_u64 * (d as u64) * 4, rw_s),
            k: make_storage_buf(dev, "ws_k", max_nodes_u64 * (d as u64) * 4, rw_s),
            v: make_storage_buf(dev, "ws_v", max_nodes_u64 * (d as u64) * 4, rw_s),
            attn_out: make_storage_buf(dev, "ws_attn_out", max_nodes_u64 * (d as u64) * 4, rw_s),
            gate: make_storage_buf(dev, "ws_gate", max_nodes_u64 * (f as u64) * 4, rw_s),
            up: make_storage_buf(dev, "ws_up", max_nodes_u64 * (f as u64) * 4, rw_s),
            h_logits: make_storage_buf(dev, "ws_h_logits", max_nodes_u64 * (d as u64) * 4, rw_s),
            logits: make_storage_buf(dev, "ws_logits", max_nodes_u64 * (v as u64) * 4, rw_s),
            lse: make_storage_buf(dev, "ws_lse", max_nodes_u64 * 4, rw_s),
            edge_lp: make_storage_buf(dev, "ws_edge_lp", (MAX_GPU_EDGES * 4) as u64, rw_s),
            edge_lp_staging: make_storage_buf(
                dev,
                "ws_edge_lp_staging",
                (MAX_GPU_EDGES * 4) as u64,
                wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            ),
            pref_k_cache: make_storage_buf(dev, "ws_pref_k", (n_layers as u64) * kv_stride_bytes, rw_s),
            pref_v_cache: make_storage_buf(dev, "ws_pref_v", (n_layers as u64) * kv_stride_bytes, rw_s),
            pref_logits: make_storage_buf(dev, "ws_pref_logits", (v as u64) * 4, rw_s),
            cached_prefix_toks: Vec::new(),
            cached_prefix_valid: false,
            uniforms: uniforms_ring,
        };

        let bg_u = wgpu::BindingResource::Buffer(wgpu::BufferBinding {
            buffer: &ws.uniform_buf,
            offset: 0,
            size: wgpu::BufferSize::new(32),
        });
        let mk_mm = |mat: &GpuQuantMat, xin: &wgpu::Buffer, yout: &wgpu::Buffer| {
            dev.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &ctx.bgl_matmul,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: bg_u.clone() },
                    wgpu::BindGroupEntry { binding: 1, resource: mat.q_buf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 2, resource: mat.s_buf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 3, resource: xin.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 4, resource: yout.as_entire_binding() },
                ],
            })
        };

        let mut layers = Vec::with_capacity(n_layers);
        for (wq, wk, wv, wo, w_gate, w_up, w_down) in layers_mats {
            let bg_wq = mk_mm(&wq, &ws.h, &ws.q);
            let bg_wk = mk_mm(&wk, &ws.h, &ws.k);
            let bg_wv = mk_mm(&wv, &ws.h, &ws.v);
            let bg_wo = mk_mm(&wo, &ws.attn_out, &ws.x);
            let bg_wg = mk_mm(&w_gate, &ws.h, &ws.gate);
            let bg_wu = mk_mm(&w_up, &ws.h, &ws.up);
            let bg_wd = mk_mm(&w_down, &ws.gate, &ws.x);
            layers.push(GpuLayerBuffers {
                wq,
                wk,
                wv,
                wo,
                w_gate,
                w_up,
                w_down,
                bg_wq,
                bg_wk,
                bg_wv,
                bg_wo,
                bg_wg,
                bg_wu,
                bg_wd,
            });
        }

        let bgs = GpuStaticBindGroups {
            bg_embed: dev.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("bg_embed"),
                layout: &ctx.bgl_embed,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: bg_u.clone() },
                    wgpu::BindGroupEntry { binding: 1, resource: tok_emb_row.q_buf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 2, resource: tok_emb_row.s_buf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 3, resource: ws.tok_ids.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 4, resource: ws.x.as_entire_binding() },
                ],
            }),
            bg_norm_x_h: dev.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("bg_norm_xh"),
                layout: &ctx.bgl_rmsnorm,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: bg_u.clone() },
                    wgpu::BindGroupEntry { binding: 1, resource: norms_buf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 2, resource: ws.x.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 3, resource: ws.h.as_entire_binding() },
                ],
            }),
            bg_rope: dev.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("bg_rope"),
                layout: &ctx.bgl_rope,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: bg_u.clone() },
                    wgpu::BindGroupEntry { binding: 1, resource: rope_cos_buf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 2, resource: rope_sin_buf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 3, resource: ws.batch_pos.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 4, resource: ws.q.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 5, resource: ws.k.as_entire_binding() },
                ],
            }),
            bg_attn: dev.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("bg_attn"),
                layout: &ctx.bgl_attn,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: bg_u.clone() },
                    wgpu::BindGroupEntry { binding: 1, resource: ws.q.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 2, resource: ws.k.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 3, resource: ws.v.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 4, resource: ws.anc_offsets.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 5, resource: ws.anc_list.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 6, resource: ws.attn_out.as_entire_binding() },
                ],
            }),
            bg_swiglu: dev.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("bg_swiglu"),
                layout: &ctx.bgl_swiglu,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: bg_u.clone() },
                    wgpu::BindGroupEntry { binding: 1, resource: ws.gate.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 2, resource: ws.up.as_entire_binding() },
                ],
            }),
            bg_gather: dev.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("bg_gather"),
                layout: &ctx.bgl_gather,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: bg_u.clone() },
                    wgpu::BindGroupEntry { binding: 1, resource: ws.x.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 2, resource: ws.gather_idx.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 3, resource: ws.h.as_entire_binding() },
                ],
            }),
            bg_norm_final: dev.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("bg_norm_final"),
                layout: &ctx.bgl_rmsnorm,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: bg_u.clone() },
                    wgpu::BindGroupEntry { binding: 1, resource: norms_buf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 2, resource: ws.h.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 3, resource: ws.h_logits.as_entire_binding() },
                ],
            }),
            bg_lm_head: mk_mm(&tok_emb_col, &ws.h_logits, &ws.logits),
            bg_lse: dev.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("bg_lse"),
                layout: &ctx.bgl_lse,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: bg_u.clone() },
                    wgpu::BindGroupEntry { binding: 1, resource: ws.logits.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 2, resource: ws.lse.as_entire_binding() },
                ],
            }),
            bg_cr: dev.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("bg_cr"),
                layout: &ctx.bgl_cache_root,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: bg_u.clone() },
                    wgpu::BindGroupEntry { binding: 1, resource: ws.logits.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 2, resource: ws.lse.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 3, resource: ws.pref_logits.as_entire_binding() },
                ],
            }),
            bg_edge: dev.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("bg_edge"),
                layout: &ctx.bgl_edge,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: bg_u },
                    wgpu::BindGroupEntry { binding: 1, resource: ws.logits.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 2, resource: ws.lse.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 3, resource: ws.pref_logits.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 4, resource: ws.edge_slot.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 5, resource: ws.edge_tok.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 6, resource: ws.edge_lp.as_entire_binding() },
                ],
            }),
        };

        Ok(Self {
            ctx,
            cpu_ref: model,
            tok_emb_row,
            tok_emb_col,
            norms_buf,
            norm_final_off_f32,
            attn_norm_offs_f32,
            ffn_norm_offs_f32,
            rope_cos_buf,
            rope_sin_buf,
            layers,
            bgs,
            ws,
        })
    }

    pub fn cpu_model(&self) -> &RlnmModel {
        &self.cpu_ref
    }

    pub fn context(&self) -> &GpuContext {
        &self.ctx
    }

    pub fn clear_prefix_cache(&mut self) {
        self.ws.cached_prefix_toks.clear();
        self.ws.cached_prefix_valid = false;
    }

    /// 以單次 CommandBuffer 提交整棵前綴共用 Trie 並只回傳候選邊對數機率（與 CPU `score_candidates_trie_fast_relative` 數值對齊）。
    pub fn score_candidates_trie_fast_relative(
        &mut self,
        prefix: &str,
        candidates: &[&str],
    ) -> Result<Vec<f32>, String> {
        self.score_candidates_trie_impl(prefix, candidates, true)
    }

    pub fn score_candidates_trie(
        &mut self,
        prefix: &str,
        candidates: &[&str],
    ) -> Result<Vec<f32>, String> {
        self.score_candidates_trie_impl(prefix, candidates, false)
    }

    fn score_candidates_trie_impl(
        &mut self,
        prefix: &str,
        candidates: &[&str],
        fast_relative: bool,
    ) -> Result<Vec<f32>, String> {
        let n = candidates.len();
        if n == 0 {
            return Ok(Vec::new());
        }
        let mut pref_ids = Vec::new();
        self.cpu_ref.encode_text(prefix, &mut pref_ids);

        let mut cand_seqs: Vec<Vec<u32>> = Vec::with_capacity(n);
        let mut max_cand_len = 0usize;
        for &c in candidates {
            let mut ids = Vec::new();
            self.cpu_ref.encode_text(c, &mut ids);
            if ids.len() > max_cand_len {
                max_cand_len = ids.len();
            }
            cand_seqs.push(ids);
        }

        let max_len = self.cpu_ref.cfg.max_seq_len;
        let budget = max_len.saturating_sub(1 + max_cand_len);
        if pref_ids.len() > budget {
            let start = pref_ids.len() - budget;
            pref_ids.drain(0..start);
        }

        if 1 + pref_ids.len() + max_cand_len > max_len {
            return Err("GPU Trie 上下文超過 max_seq_len，回退單句計分".to_string());
        }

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

        if nodes[0].children.is_empty() {
            return Ok(vec![0.0f32; n]);
        }

        let p_len = pref_ids.len();
        let p_total = 1 + p_len;
        let mut full_pref_toks = Vec::with_capacity(p_total);
        full_pref_toks.push(BOS_ID);
        full_pref_toks.extend_from_slice(&pref_ids);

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

        let d = self.cpu_ref.cfg.d_model;
        let f = self.cpu_ref.cfg.d_ff;
        let n_heads = self.cpu_ref.cfg.n_heads;
        let head_dim = self.cpu_ref.cfg.head_dim;
        let vocab_size = self.cpu_ref.cfg.vocab_size;
        let rms_eps_bits = self.cpu_ref.cfg.rms_eps.to_bits();
        let attn_scale_bits = (1.0f32 / (head_dim as f32).sqrt()).to_bits();
        let kv_stride_bytes = (self.cpu_ref.cfg.max_seq_len * d * 4) as u64;

        let prefix_hit = self.ws.cached_prefix_valid && self.ws.cached_prefix_toks == full_pref_toks;
        let m_fwd = if prefix_hit { m_cand } else { p_total + m_cand };
        let kv_rows = p_total + m_cand;

        if kv_rows > MAX_GPU_NODES {
            return Err(format!("GPU kv_rows={} 超過上限 {}", kv_rows, MAX_GPU_NODES));
        }

        // 建立要送進 GPU 的前向節點序列、祖先表與待提取的 Trie Edge
        let mut fwd_toks: Vec<u32> = Vec::with_capacity(m_fwd);
        let mut fwd_pos: Vec<u32> = Vec::with_capacity(m_fwd);
        let mut anc_offsets: Vec<u32> = Vec::with_capacity(m_fwd + 1);
        let mut anc_list: Vec<u32> = Vec::with_capacity(m_fwd * 16);
        let mut logit_fwd_rows: Vec<u32> = Vec::new();
        let mut trie_to_slot: HashMapAlias = vec![u32::MAX; nodes.len()];
        let mut root_cache_slot: Option<u32> = None;

        if prefix_hit {
            for u in 0..m_cand {
                fwd_toks.push(cand_toks[u]);
                fwd_pos.push(cand_pos[u] as u32);
            }
            anc_offsets.push(0);
            for u in 0..m_cand {
                if let Some(p) = cand_parent[u] {
                    let p0 = anc_offsets[p] as usize;
                    let p1 = anc_offsets[p + 1] as usize;
                    anc_list.extend_from_within(p0..p1);
                } else {
                    for t in 0..p_total {
                        anc_list.push(t as u32);
                    }
                }
                anc_list.push((p_total + u) as u32);
                anc_offsets.push(anc_list.len() as u32);
            }
            for u in 0..m_cand {
                let t_idx = cand_trie[u];
                if !(fast_relative && on_common_trunk[t_idx]) && !nodes[t_idx].children.is_empty() {
                    let slot = logit_fwd_rows.len() as u32;
                    logit_fwd_rows.push(u as u32);
                    trie_to_slot[t_idx] = slot;
                }
            }
        } else {
            let mut batch_parent: Vec<Option<usize>> = Vec::with_capacity(m_fwd);
            for (j, &tok) in full_pref_toks.iter().enumerate() {
                fwd_toks.push(tok);
                fwd_pos.push(j as u32);
                batch_parent.push(if j == 0 { None } else { Some(j - 1) });
            }
            let start_logit_row = p_len;
            for u in 0..m_cand {
                fwd_toks.push(cand_toks[u]);
                fwd_pos.push(cand_pos[u] as u32);
                let parent_row = match cand_parent[u] {
                    Some(pu) => p_total + pu,
                    None => start_logit_row,
                };
                batch_parent.push(Some(parent_row));
            }
            anc_offsets.push(0);
            for u in 0..m_fwd {
                if let Some(p) = batch_parent[u] {
                    let p0 = anc_offsets[p] as usize;
                    let p1 = anc_offsets[p + 1] as usize;
                    anc_list.extend_from_within(p0..p1);
                }
                anc_list.push(u as u32);
                anc_offsets.push(anc_list.len() as u32);
            }
            // Root slot 必定計算以便快取 `pref_logits` 供下次 Path A 使用
            let root_slot = logit_fwd_rows.len() as u32;
            logit_fwd_rows.push(start_logit_row as u32);
            trie_to_slot[0] = root_slot;
            root_cache_slot = Some(root_slot);

            for u in 0..m_cand {
                let t_idx = cand_trie[u];
                if !(fast_relative && on_common_trunk[t_idx]) && !nodes[t_idx].children.is_empty() {
                    let slot = logit_fwd_rows.len() as u32;
                    logit_fwd_rows.push((p_total + u) as u32);
                    trie_to_slot[t_idx] = slot;
                }
            }
        }

        if anc_list.len() > MAX_GPU_ANC {
            return Err(format!("GPU anc_list={} 超過上限 {}", anc_list.len(), MAX_GPU_ANC));
        }

        // 蒐集所有需要讀取分數之邊：(parent_trie, ctok, child_trie)
        let mut edge_parent_trie: Vec<usize> = Vec::new();
        let mut edge_child_trie: Vec<usize> = Vec::new();
        let mut edge_slots: Vec<u32> = Vec::new();
        let mut edge_toks: Vec<u32> = Vec::new();
        for (t_idx, node) in nodes.iter().enumerate() {
            if node.children.is_empty() || (fast_relative && on_common_trunk[t_idx]) {
                continue;
            }
            let slot = if prefix_hit && t_idx == 0 {
                u32::MAX
            } else {
                trie_to_slot[t_idx]
            };
            if !prefix_hit || t_idx == 0 || slot != u32::MAX {
                for &(ctok, c_trie) in &node.children {
                    edge_parent_trie.push(t_idx);
                    edge_child_trie.push(c_trie);
                    edge_slots.push(slot);
                    edge_toks.push(ctok);
                }
            }
        }
        let n_edges = edge_slots.len();
        if n_edges > MAX_GPU_EDGES {
            return Err(format!("GPU n_edges={} 超過上限 {}", n_edges, MAX_GPU_EDGES));
        }

        let dev = &self.ctx.device;
        let queue = &self.ctx.queue;
        let m_logit = logit_fwd_rows.len();

        // 若完全沒有待前向計算節點（例如極短詞所有邊已在前綴根快取命中），仍允許極輕量讀取邊分數
        if m_fwd > 0 {
            queue.write_buffer(&self.ws.tok_ids, 0, u32_as_bytes(&fwd_toks));
            queue.write_buffer(&self.ws.batch_pos, 0, u32_as_bytes(&fwd_pos));
            queue.write_buffer(&self.ws.anc_offsets, 0, u32_as_bytes(&anc_offsets));
            queue.write_buffer(&self.ws.anc_list, 0, u32_as_bytes(&anc_list));
        }
        if m_logit > 0 {
            queue.write_buffer(&self.ws.gather_idx, 0, u32_as_bytes(&logit_fwd_rows));
        }
        if n_edges > 0 {
            queue.write_buffer(&self.ws.edge_slot, 0, u32_as_bytes(&edge_slots));
            queue.write_buffer(&self.ws.edge_tok, 0, u32_as_bytes(&edge_toks));
        }

        let uniforms = &mut self.ws.uniforms;
        uniforms.reset();
        let mut encoder = dev.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("rlnm_gpu_trie_enc"),
        });

        let k_row_off = if prefix_hit { p_total as u32 } else { 0u32 };
        let copy_pref_bytes = (p_total * d * 4) as u64;

        if m_fwd > 0 {
            let off_embed = uniforms.push(GpuUniformParams {
                u0: m_fwd as u32,
                u1: d as u32,
                u2: (d / 4) as u32,
                u3: vocab_size as u32,
                u4: 0,
                u5: 0,
                u6: 0,
                u7: 0,
            })?;
            {
                let mut cp = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
                cp.set_pipeline(&self.ctx.pipe_embed);
                cp.set_bind_group(0, &self.bgs.bg_embed, &[off_embed]);
                cp.dispatch_workgroups(((d + 63) / 64) as u32, m_fwd as u32, 1);
            }

            let mm_m_groups = ((m_fwd + 3) / 4) as u32;
            let mm_d_groups = ((d + 63) / 64) as u32;
            let mm_f_groups = ((f + 63) / 64) as u32;
            let rope_pairs = n_heads * (head_dim / 2);
            let rope_groups = ((rope_pairs + 63) / 64) as u32;

            for (li, layer) in self.layers.iter().enumerate() {
                if prefix_hit {
                    let pref_off = (li as u64) * kv_stride_bytes;
                    encoder.copy_buffer_to_buffer(&self.ws.pref_k_cache, pref_off, &self.ws.k, 0, copy_pref_bytes);
                    encoder.copy_buffer_to_buffer(&self.ws.pref_v_cache, pref_off, &self.ws.v, 0, copy_pref_bytes);
                }

                let off_anorm = uniforms.push(GpuUniformParams {
                    u0: m_fwd as u32,
                    u1: d as u32,
                    u2: rms_eps_bits,
                    u3: self.attn_norm_offs_f32[li],
                    u4: 0,
                    u5: 0,
                    u6: 0,
                    u7: 0,
                })?;
                let off_q = uniforms.push(GpuUniformParams {
                    u0: d as u32,
                    u1: d as u32,
                    u2: m_fwd as u32,
                    u3: d as u32,
                    u4: 0,
                    u5: 0,
                    u6: 0,
                    u7: 0,
                })?;
                let off_kv = uniforms.push(GpuUniformParams {
                    u0: d as u32,
                    u1: d as u32,
                    u2: m_fwd as u32,
                    u3: d as u32,
                    u4: k_row_off,
                    u5: 0,
                    u6: 0,
                    u7: 0,
                })?;
                let off_rope = uniforms.push(GpuUniformParams {
                    u0: m_fwd as u32,
                    u1: n_heads as u32,
                    u2: head_dim as u32,
                    u3: d as u32,
                    u4: k_row_off,
                    u5: 0,
                    u6: 0,
                    u7: 0,
                })?;
                let off_attn = uniforms.push(GpuUniformParams {
                    u0: m_fwd as u32,
                    u1: n_heads as u32,
                    u2: head_dim as u32,
                    u3: d as u32,
                    u4: attn_scale_bits,
                    u5: 0,
                    u6: 0,
                    u7: 0,
                })?;
                let off_wo = uniforms.push(GpuUniformParams {
                    u0: d as u32,
                    u1: d as u32,
                    u2: m_fwd as u32,
                    u3: d as u32,
                    u4: 0,
                    u5: 1,
                    u6: 0,
                    u7: 0,
                })?;
                let off_fnorm = uniforms.push(GpuUniformParams {
                    u0: m_fwd as u32,
                    u1: d as u32,
                    u2: rms_eps_bits,
                    u3: self.ffn_norm_offs_f32[li],
                    u4: 0,
                    u5: 0,
                    u6: 0,
                    u7: 0,
                })?;
                let off_ffn_up = uniforms.push(GpuUniformParams {
                    u0: f as u32,
                    u1: d as u32,
                    u2: m_fwd as u32,
                    u3: f as u32,
                    u4: 0,
                    u5: 0,
                    u6: 0,
                    u7: 0,
                })?;
                let off_sg = uniforms.push(GpuUniformParams {
                    u0: (m_fwd * f) as u32,
                    u1: 0,
                    u2: 0,
                    u3: 0,
                    u4: 0,
                    u5: 0,
                    u6: 0,
                    u7: 0,
                })?;
                let off_wd = uniforms.push(GpuUniformParams {
                    u0: d as u32,
                    u1: f as u32,
                    u2: m_fwd as u32,
                    u3: d as u32,
                    u4: 0,
                    u5: 1,
                    u6: 0,
                    u7: 0,
                })?;

                {
                    let mut cp = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
                    cp.set_pipeline(&self.ctx.pipe_rmsnorm);
                    cp.set_bind_group(0, &self.bgs.bg_norm_x_h, &[off_anorm]);
                    cp.dispatch_workgroups(m_fwd as u32, 1, 1);

                    cp.set_pipeline(&self.ctx.pipe_matmul);
                    cp.set_bind_group(0, &layer.bg_wq, &[off_q]);
                    cp.dispatch_workgroups(mm_d_groups, mm_m_groups, 1);
                    cp.set_bind_group(0, &layer.bg_wk, &[off_kv]);
                    cp.dispatch_workgroups(mm_d_groups, mm_m_groups, 1);
                    cp.set_bind_group(0, &layer.bg_wv, &[off_kv]);
                    cp.dispatch_workgroups(mm_d_groups, mm_m_groups, 1);

                    cp.set_pipeline(&self.ctx.pipe_rope);
                    cp.set_bind_group(0, &self.bgs.bg_rope, &[off_rope]);
                    cp.dispatch_workgroups(rope_groups, m_fwd as u32, 1);

                    cp.set_pipeline(&self.ctx.pipe_attn);
                    cp.set_bind_group(0, &self.bgs.bg_attn, &[off_attn]);
                    cp.dispatch_workgroups(m_fwd as u32, n_heads as u32, 1);

                    cp.set_pipeline(&self.ctx.pipe_matmul);
                    cp.set_bind_group(0, &layer.bg_wo, &[off_wo]);
                    cp.dispatch_workgroups(mm_d_groups, mm_m_groups, 1);

                    cp.set_pipeline(&self.ctx.pipe_rmsnorm);
                    cp.set_bind_group(0, &self.bgs.bg_norm_x_h, &[off_fnorm]);
                    cp.dispatch_workgroups(m_fwd as u32, 1, 1);

                    cp.set_pipeline(&self.ctx.pipe_matmul);
                    cp.set_bind_group(0, &layer.bg_wg, &[off_ffn_up]);
                    cp.dispatch_workgroups(mm_f_groups, mm_m_groups, 1);
                    cp.set_bind_group(0, &layer.bg_wu, &[off_ffn_up]);
                    cp.dispatch_workgroups(mm_f_groups, mm_m_groups, 1);

                    cp.set_pipeline(&self.ctx.pipe_swiglu);
                    cp.set_bind_group(0, &self.bgs.bg_swiglu, &[off_sg]);
                    cp.dispatch_workgroups(((m_fwd * f + 255) / 256) as u32, 1, 1);

                    cp.set_pipeline(&self.ctx.pipe_matmul);
                    cp.set_bind_group(0, &layer.bg_wd, &[off_wd]);
                    cp.dispatch_workgroups(mm_d_groups, mm_m_groups, 1);
                }

                if !prefix_hit {
                    let pref_off = (li as u64) * kv_stride_bytes;
                    encoder.copy_buffer_to_buffer(&self.ws.k, 0, &self.ws.pref_k_cache, pref_off, copy_pref_bytes);
                    encoder.copy_buffer_to_buffer(&self.ws.v, 0, &self.ws.pref_v_cache, pref_off, copy_pref_bytes);
                }
            }
        }

        if m_logit > 0 {
            let off_gather = uniforms.push(GpuUniformParams {
                u0: m_logit as u32,
                u1: d as u32,
                u2: 0,
                u3: 0,
                u4: 0,
                u5: 0,
                u6: 0,
                u7: 0,
            })?;
            let off_normf = uniforms.push(GpuUniformParams {
                u0: m_logit as u32,
                u1: d as u32,
                u2: rms_eps_bits,
                u3: self.norm_final_off_f32,
                u4: 0,
                u5: 0,
                u6: 0,
                u7: 0,
            })?;
            let off_lm = uniforms.push(GpuUniformParams {
                u0: vocab_size as u32,
                u1: d as u32,
                u2: m_logit as u32,
                u3: vocab_size as u32,
                u4: 0,
                u5: 0,
                u6: 0,
                u7: 0,
            })?;
            let off_lse = uniforms.push(GpuUniformParams {
                u0: m_logit as u32,
                u1: vocab_size as u32,
                u2: 0,
                u3: 0,
                u4: 0,
                u5: 0,
                u6: 0,
                u7: 0,
            })?;

            let mut cp = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
            cp.set_pipeline(&self.ctx.pipe_gather);
            cp.set_bind_group(0, &self.bgs.bg_gather, &[off_gather]);
            cp.dispatch_workgroups(((d + 63) / 64) as u32, m_logit as u32, 1);

            cp.set_pipeline(&self.ctx.pipe_rmsnorm);
            cp.set_bind_group(0, &self.bgs.bg_norm_final, &[off_normf]);
            cp.dispatch_workgroups(m_logit as u32, 1, 1);

            cp.set_pipeline(&self.ctx.pipe_matmul);
            cp.set_bind_group(0, &self.bgs.bg_lm_head, &[off_lm]);
            cp.dispatch_workgroups(((vocab_size + 63) / 64) as u32, ((m_logit + 3) / 4) as u32, 1);

            cp.set_pipeline(&self.ctx.pipe_lse);
            cp.set_bind_group(0, &self.bgs.bg_lse, &[off_lse]);
            cp.dispatch_workgroups(m_logit as u32, 1, 1);
        }

        if let Some(root_slot) = root_cache_slot {
            let off_cr = uniforms.push(GpuUniformParams {
                u0: root_slot,
                u1: vocab_size as u32,
                u2: 0,
                u3: 0,
                u4: 0,
                u5: 0,
                u6: 0,
                u7: 0,
            })?;
            let mut cp = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
            cp.set_pipeline(&self.ctx.pipe_cache_root);
            cp.set_bind_group(0, &self.bgs.bg_cr, &[off_cr]);
            cp.dispatch_workgroups(((vocab_size + 255) / 256) as u32, 1, 1);
        }

        if n_edges > 0 {
            let off_edge = uniforms.push(GpuUniformParams {
                u0: n_edges as u32,
                u1: vocab_size as u32,
                u2: 0,
                u3: 0,
                u4: 0,
                u5: 0,
                u6: 0,
                u7: 0,
            })?;
            {
                let mut cp = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
                cp.set_pipeline(&self.ctx.pipe_edge);
                cp.set_bind_group(0, &self.bgs.bg_edge, &[off_edge]);
                cp.dispatch_workgroups(((n_edges + 63) / 64) as u32, 1, 1);
            }
            encoder.copy_buffer_to_buffer(
                &self.ws.edge_lp,
                0,
                &self.ws.edge_lp_staging,
                0,
                (n_edges * 4) as u64,
            );
        }

        uniforms.flush(queue, &self.ws.uniform_buf);
        queue.submit(Some(encoder.finish()));

        let mut edge_lps = Vec::new();
        if n_edges > 0 {
            let slice = self.ws.edge_lp_staging.slice(..(n_edges * 4) as u64);
            let (tx, rx) = std::sync::mpsc::channel();
            slice.map_async(wgpu::MapMode::Read, move |res| {
                let _ = tx.send(res);
            });
            dev.poll(wgpu::Maintain::Wait);
            rx.recv()
                .map_err(|_| "GPU staging read channel dropped".to_string())?
                .map_err(|e| format!("GPU staging map_async failed: {:?}", e))?;
            {
                let view = slice.get_mapped_range();
                edge_lps.reserve(n_edges);
                for chunk in view.chunks_exact(4) {
                    edge_lps.push(f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
                }
            }
            self.ws.edge_lp_staging.unmap();
        } else {
            dev.poll(wgpu::Maintain::Wait);
        }

        if !prefix_hit {
            self.ws.cached_prefix_toks = full_pref_toks;
            self.ws.cached_prefix_valid = true;
        }

        // 依 Trie 累積邊分數
        let mut node_lp = vec![0.0f32; nodes.len()];
        let mut idx_by_depth: Vec<usize> = Vec::with_capacity(n_edges);
        for (ei, &parent_t) in edge_parent_trie.iter().enumerate() {
            let child_t = edge_child_trie[ei];
            if parent_t == 0 {
                node_lp[child_t] = edge_lps[ei];
            } else {
                idx_by_depth.push(ei);
            }
        }
        // BFS 順序走訪 nodes 確保 parent 一定先於 child 更新
        if fast_relative && nodes[0].children.len() == 1 {
            let mut cur = nodes[0].children[0].1;
            while on_common_trunk[cur] {
                let c_trie = nodes[cur].children[0].1;
                node_lp[c_trie] = node_lp[cur];
                cur = c_trie;
            }
        }
        let _ = idx_by_depth;
        for (ei, &parent_t) in edge_parent_trie.iter().enumerate() {
            if parent_t > 0 {
                let child_t = edge_child_trie[ei];
                node_lp[child_t] = node_lp[parent_t] + edge_lps[ei];
            }
        }

        let mut out = vec![0.0f32; n];
        for (t_idx, node) in nodes.iter().enumerate() {
            let sc = node_lp[t_idx];
            for &cand_idx in &node.terminates {
                out[cand_idx] = sc;
            }
        }
        Ok(out)
    }
}

type HashMapAlias = Vec<u32>;

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn test_gpu_wgpu_matches_cpu_simd_trie_scores_exact_parity() {
        let model_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("ruhi_lexicon/data/rlnm_zh_tw.bin");
        if !model_path.is_file() {
            return;
        }
        let ctx = match GpuContext::try_init() {
            Ok(c) => c,
            Err(reason) => {
                eprintln!("[skip gpu test] {}", reason);
                return;
            }
        };
        let cpu = Arc::new(RlnmModel::open(&model_path).expect("open rlnm_zh_tw.bin"));
        let mut gpu = RlnmGpuModel::from_rlnm(ctx, cpu.clone()).expect("upload to GPU");
        let mut cpu_cache = cpu.alloc_kv_cache();

        let cases: Vec<(&str, Vec<&str>)> = vec![
            (
                "今天",
                vec![
                    "已取消南下旅程",
                    "以取消南下旅程",
                    "乙取消南下旅程",
                    "已取銷南下旅程",
                    "已取消難下旅程",
                    "已取消南夏旅程",
                ],
            ),
            (
                "2",
                vec![
                    "其實我看不太懂",
                    "期時我看不太懂",
                    "旗時我看不太懂",
                    "齊時我看不太懂",
                ],
            ),
            (
                "2",
                vec![
                    "其實我也覺得這方案很好",
                    "期時我也覺得這方案很好",
                    "奇時我也覺得這方案很好",
                ],
            ),
            (
                "",
                vec![
                    "兩者都同，意義略有不同",
                    "兩者都同，一一略有不同",
                    "兩者都同，易義略有不同",
                ],
            ),
        ];

        for (prefix, cands) in &cases {
            let cpu_scores = cpu.score_candidates_trie_fast_relative(prefix, cands, &mut cpu_cache, None);
            let gpu_scores = gpu
                .score_candidates_trie_fast_relative(prefix, cands)
                .expect("GPU trie scoring failed");
            assert_eq!(cpu_scores.len(), gpu_scores.len());
            let mut max_diff = 0.0f32;
            for (c, g) in cpu_scores.iter().zip(gpu_scores.iter()) {
                let d = (c - g).abs();
                if d > max_diff {
                    max_diff = d;
                }
            }
            assert!(
                max_diff < 1e-3,
                "GPU vs CPU 誤差過大 prefix={:?}: max_diff={}, cpu={:?}, gpu={:?}",
                prefix,
                max_diff,
                cpu_scores,
                gpu_scores
            );

            let cpu_top1 = cpu_scores
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.partial_cmp(b.1).unwrap())
                .map(|x| x.0);
            let gpu_top1 = gpu_scores
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.partial_cmp(b.1).unwrap())
                .map(|x| x.0);
            assert_eq!(
                cpu_top1, gpu_top1,
                "GPU vs CPU Top-1 排名不一致 prefix={:?}",
                prefix
            );
        }

        // 驗證 36 字前綴 Cold Miss vs Warm Hit KV-Cache 一致性 (< 1e-4) 且對齊 CPU (< 1e-3)
        let cross_prefix = "這台新買的伺服器效能非常穩定而且散熱表現也很優秀，所以";
        let cross_cands = [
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
        gpu.clear_prefix_cache();
        let cold = gpu
            .score_candidates_trie_fast_relative(cross_prefix, &cross_cands)
            .expect("cold miss");
        let warm = gpu
            .score_candidates_trie_fast_relative(cross_prefix, &cross_cands)
            .expect("warm hit");
        let drift = cold
            .iter()
            .zip(warm.iter())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(
            drift < 1e-4,
            "GPU prefix KV-Cache Cold vs Warm 誤差過大: drift={}",
            drift
        );
        let cpu_cross = cpu.score_candidates_trie_fast_relative(
            cross_prefix,
            &cross_cands,
            &mut cpu_cache,
            None,
        );
        let cross_diff = warm
            .iter()
            .zip(cpu_cross.iter())
            .map(|(g, c)| (g - c).abs())
            .fold(0.0f32, f32::max);
        assert!(
            cross_diff < 1e-3,
            "GPU vs CPU cross_prefix 誤差過大: {}",
            cross_diff
        );
    }
}
