// SPDX-License-Identifier: Apache-2.0
// ruhi-core/src/router/glmb_gpu.rs —
// 跨平台 `wgpu` Compute Shader GPU 雙向語意分析師後端（支援 Vulkan / DX12，零 CUDA 依賴）。
// 共用 `rlnm_gpu.rs` 的 `GpuContext`（embed / rmsnorm / matmul_i8 / matmul_q4k / rope_inplace /
// tree_attention / swiglu_inplace），透過 `anc_offsets` / `anc_list` 構成全雙向 Self-Attention，
// 與 `glmb.rs` 共用同一份 `GLMB0001` 權重與頭部計算契約。

use std::sync::Arc;

use super::glmb::{GlmbModel, ProbeSlotPosResult};
use super::glmh::{GlmhQuantKind, Q4K_BLOCK_SIZE};
use super::rlnm::QuantMatrixSlice;
use super::rlnm_gpu::{
    f32_as_bytes, make_init_buf, make_storage_buf, pack_i8_row_major, pack_q4k_row_major_slices,
    u32_as_bytes, upload_col_mat, upload_col_mat_q4k_slices, GpuContext, GpuQuantMat,
    GpuUniformParams, UniformRing, MAX_GPU_ANC, MAX_GPU_NODES,
};

struct GlmbGpuLayerBuffers {
    #[allow(dead_code)]
    wq: GpuQuantMat,
    #[allow(dead_code)]
    wk: GpuQuantMat,
    #[allow(dead_code)]
    wv: GpuQuantMat,
    #[allow(dead_code)]
    wo: GpuQuantMat,
    #[allow(dead_code)]
    w_gate: GpuQuantMat,
    #[allow(dead_code)]
    w_up: GpuQuantMat,
    #[allow(dead_code)]
    w_down: GpuQuantMat,
    bg_wq: wgpu::BindGroup,
    bg_wk: wgpu::BindGroup,
    bg_wv: wgpu::BindGroup,
    bg_wo: wgpu::BindGroup,
    bg_wg: wgpu::BindGroup,
    bg_wu: wgpu::BindGroup,
    bg_wd: wgpu::BindGroup,
}

struct GlmbGpuWorkspace {
    uniform_buf: wgpu::Buffer,
    tok_ids: wgpu::Buffer,
    batch_pos: wgpu::Buffer,
    anc_offsets: wgpu::Buffer,
    anc_list: wgpu::Buffer,
    x: wgpu::Buffer,
    h: wgpu::Buffer,
    q: wgpu::Buffer,
    k: wgpu::Buffer,
    v: wgpu::Buffer,
    attn_out: wgpu::Buffer,
    gate: wgpu::Buffer,
    up: wgpu::Buffer,
    h_staging: wgpu::Buffer,
    uniforms: UniformRing,
}

pub struct GlmbGpuModel {
    ctx: Arc<GpuContext>,
    cpu_ref: Arc<GlmbModel>,
    quant_kind: GlmhQuantKind,
    #[allow(dead_code)]
    tok_emb_row: GpuQuantMat,
    #[allow(dead_code)]
    norms_buf: wgpu::Buffer,
    norm_final_off_f32: u32,
    attn_norm_offs_f32: Vec<u32>,
    ffn_norm_offs_f32: Vec<u32>,
    #[allow(dead_code)]
    rope_cos_buf: wgpu::Buffer,
    #[allow(dead_code)]
    rope_sin_buf: wgpu::Buffer,
    layers: Vec<GlmbGpuLayerBuffers>,
    bg_embed: wgpu::BindGroup,
    bg_norm_x_h: wgpu::BindGroup,
    bg_rope: wgpu::BindGroup,
    bg_attn: wgpu::BindGroup,
    bg_swiglu: wgpu::BindGroup,
    ws: GlmbGpuWorkspace,
}

impl GlmbGpuModel {
    pub fn from_glmb(ctx: Arc<GpuContext>, model: Arc<GlmbModel>) -> Result<Self, String> {
        let d = model.cfg.d_model;
        let f = model.cfg.d_ff;
        let h_dim = model.cfg.head_dim;
        let v = model.cfg.vocab_size;
        let quant_kind = model.cfg.quant_kind;
        if quant_kind == GlmhQuantKind::Q8PerRow && (d % 4 != 0 || f % 4 != 0) {
            return Err(format!(
                "GLMB GPU INT8 要求 d_model({}) 與 d_ff({}) 皆須為 4 的倍數",
                d, f
            ));
        }
        if h_dim > 256 {
            return Err(format!("GLMB head_dim={} 超過 WGSL 上限 256", h_dim));
        }

        let dev = &ctx.device;
        let raw = model.raw_bytes();
        let tok_slice = model.tok_emb_slice();
        let (emb_rq, emb_rs) = match quant_kind {
            GlmhQuantKind::Q8PerRow => pack_i8_row_major(raw, tok_slice),
            GlmhQuantKind::Q4KBlock32 => {
                let (p, s) = model.q4k_matrix_slices(tok_slice);
                pack_q4k_row_major_slices(p, s, tok_slice.rows, tok_slice.cols)
            }
        };
        let tok_emb_row = GpuQuantMat {
            q_buf: make_init_buf(dev, "glmb_tok_emb_q", &emb_rq),
            s_buf: make_init_buf(dev, "glmb_tok_emb_s", &emb_rs),
        };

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
        let off_nf = model.off_norm_final();
        norms_bytes.extend_from_slice(&raw[off_nf..off_nf + d * 4]);
        let norms_buf = make_init_buf(dev, "glmb_norms", &norms_bytes);

        let (rope_cos, rope_sin) = model.rope_tables();
        let rope_cos_buf = make_init_buf(dev, "glmb_rope_cos", f32_as_bytes(rope_cos));
        let rope_sin_buf = make_init_buf(dev, "glmb_rope_sin", f32_as_bytes(rope_sin));

        let max_slots = (n_layers * 12 + 16).max(128);
        let (uniforms, uniform_buf) = UniformRing::new(dev, max_slots);
        let rw = wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC;
        let ws = GlmbGpuWorkspace {
            uniform_buf,
            tok_ids: make_storage_buf(dev, "glmb_tok_ids", (MAX_GPU_NODES * 4) as u64, rw),
            batch_pos: make_storage_buf(dev, "glmb_batch_pos", (MAX_GPU_NODES * 4) as u64, rw),
            anc_offsets: make_storage_buf(dev, "glmb_anc_off", ((MAX_GPU_NODES + 1) * 4) as u64, rw),
            anc_list: make_storage_buf(dev, "glmb_anc_list", (MAX_GPU_ANC * 4) as u64, rw),
            x: make_storage_buf(dev, "glmb_x", (MAX_GPU_NODES * d * 4) as u64, rw),
            h: make_storage_buf(dev, "glmb_h", (MAX_GPU_NODES * d * 4) as u64, rw),
            q: make_storage_buf(dev, "glmb_q", (MAX_GPU_NODES * d * 4) as u64, rw),
            k: make_storage_buf(dev, "glmb_k", (MAX_GPU_NODES * d * 4) as u64, rw),
            v: make_storage_buf(dev, "glmb_v", (MAX_GPU_NODES * d * 4) as u64, rw),
            attn_out: make_storage_buf(dev, "glmb_attn_out", (MAX_GPU_NODES * d * 4) as u64, rw),
            gate: make_storage_buf(dev, "glmb_gate", (MAX_GPU_NODES * f * 4) as u64, rw),
            up: make_storage_buf(dev, "glmb_up", (MAX_GPU_NODES * f * 4) as u64, rw),
            h_staging: dev.create_buffer(&wgpu::BufferDescriptor {
                label: Some("glmb_h_staging"),
                size: (MAX_GPU_NODES * d * 4) as u64,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            uniforms,
        };

        let u_res = wgpu::BindingResource::Buffer(wgpu::BufferBinding {
            buffer: &ws.uniform_buf,
            offset: 0,
            size: wgpu::BufferSize::new(32),
        });
        let make_mm_bg = |mat: &GpuQuantMat, x_b: &wgpu::Buffer, y_b: &wgpu::Buffer, lbl: &str| {
            dev.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(lbl),
                layout: &ctx.bgl_matmul,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: u_res.clone() },
                    wgpu::BindGroupEntry { binding: 1, resource: mat.q_buf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 2, resource: mat.s_buf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 3, resource: x_b.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 4, resource: y_b.as_entire_binding() },
                ],
            })
        };
        let upload_mat = |ms: QuantMatrixSlice, lbl: &str| -> GpuQuantMat {
            match quant_kind {
                GlmhQuantKind::Q8PerRow => upload_col_mat(dev, raw, ms, lbl),
                GlmhQuantKind::Q4KBlock32 => {
                    let (p, s) = model.q4k_matrix_slices(ms);
                    upload_col_mat_q4k_slices(dev, p, s, ms.rows, ms.cols, lbl)
                }
            }
        };

        let mut layers = Vec::with_capacity(n_layers);
        for (li, lo) in layer_offs.iter().enumerate() {
            let wq = upload_mat(lo.wq, &format!("glmb_L{li}_wq"));
            let wk = upload_mat(lo.wk, &format!("glmb_L{li}_wk"));
            let wv = upload_mat(lo.wv, &format!("glmb_L{li}_wv"));
            let wo = upload_mat(lo.wo, &format!("glmb_L{li}_wo"));
            let w_gate = upload_mat(lo.w_gate, &format!("glmb_L{li}_wg"));
            let w_up = upload_mat(lo.w_up, &format!("glmb_L{li}_wu"));
            let w_down = upload_mat(lo.w_down, &format!("glmb_L{li}_wd"));

            let bg_wq = make_mm_bg(&wq, &ws.h, &ws.q, "glmb_bg_wq");
            let bg_wk = make_mm_bg(&wk, &ws.h, &ws.k, "glmb_bg_wk");
            let bg_wv = make_mm_bg(&wv, &ws.h, &ws.v, "glmb_bg_wv");
            let bg_wo = make_mm_bg(&wo, &ws.attn_out, &ws.x, "glmb_bg_wo");
            let bg_wg = make_mm_bg(&w_gate, &ws.h, &ws.gate, "glmb_bg_wg");
            let bg_wu = make_mm_bg(&w_up, &ws.h, &ws.up, "glmb_bg_wu");
            let bg_wd = make_mm_bg(&w_down, &ws.gate, &ws.x, "glmb_bg_wd");
            layers.push(GlmbGpuLayerBuffers {
                wq, wk, wv, wo, w_gate, w_up, w_down,
                bg_wq, bg_wk, bg_wv, bg_wo, bg_wg, bg_wu, bg_wd,
            });
        }

        let bg_embed = dev.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glmb_bg_embed"),
            layout: &ctx.bgl_embed,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: u_res.clone() },
                wgpu::BindGroupEntry { binding: 1, resource: tok_emb_row.q_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: tok_emb_row.s_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: ws.tok_ids.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 4, resource: ws.x.as_entire_binding() },
            ],
        });
        let bg_norm_x_h = dev.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glmb_bg_norm"),
            layout: &ctx.bgl_rmsnorm,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: u_res.clone() },
                wgpu::BindGroupEntry { binding: 1, resource: norms_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: ws.x.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: ws.h.as_entire_binding() },
            ],
        });
        let bg_rope = dev.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glmb_bg_rope"),
            layout: &ctx.bgl_rope,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: u_res.clone() },
                wgpu::BindGroupEntry { binding: 1, resource: rope_cos_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: rope_sin_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: ws.batch_pos.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 4, resource: ws.q.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 5, resource: ws.k.as_entire_binding() },
            ],
        });
        let bg_attn = dev.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glmb_bg_attn"),
            layout: &ctx.bgl_attn,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: u_res.clone() },
                wgpu::BindGroupEntry { binding: 1, resource: ws.q.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: ws.k.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: ws.v.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 4, resource: ws.anc_offsets.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 5, resource: ws.anc_list.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 6, resource: ws.attn_out.as_entire_binding() },
            ],
        });
        let bg_swiglu = dev.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glmb_bg_swiglu"),
            layout: &ctx.bgl_swiglu,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: u_res },
                wgpu::BindGroupEntry { binding: 1, resource: ws.gate.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: ws.up.as_entire_binding() },
            ],
        });

        let _ = v;
        Ok(Self {
            ctx,
            cpu_ref: model,
            quant_kind,
            tok_emb_row,
            norms_buf,
            norm_final_off_f32,
            attn_norm_offs_f32,
            ffn_norm_offs_f32,
            rope_cos_buf,
            rope_sin_buf,
            layers,
            bg_embed,
            bg_norm_x_h,
            bg_rope,
            bg_attn,
            bg_swiglu,
            ws,
        })
    }

    fn encode_chunk_hidden(&mut self, seqs: &[&[u32]]) -> Result<Vec<f32>, String> {
        let d = self.cpu_ref.cfg.d_model;
        let f = self.cpu_ref.cfg.d_ff;
        let n_heads = self.cpu_ref.cfg.n_heads;
        let head_dim = self.cpu_ref.cfg.head_dim;
        let vocab_size = self.cpu_ref.cfg.vocab_size;

        let mut flat_toks: Vec<u32> = Vec::new();
        let mut flat_pos: Vec<u32> = Vec::new();
        let mut anc_offsets: Vec<u32> = Vec::with_capacity(MAX_GPU_NODES + 1);
        let mut anc_list: Vec<u32> = Vec::new();
        anc_offsets.push(0);

        for &seq in seqs {
            let s0 = flat_toks.len() as u32;
            let len = seq.len().min(self.cpu_ref.cfg.max_seq_len);
            let s1 = s0 + len as u32;
            for (pos, &tok) in seq[..len].iter().enumerate() {
                flat_toks.push(tok);
                flat_pos.push(pos as u32);
                for a in s0..s1 {
                    anc_list.push(a);
                }
                anc_offsets.push(anc_list.len() as u32);
            }
        }
        let n_nodes = flat_toks.len();
        if n_nodes == 0 {
            return Ok(Vec::new());
        }
        if n_nodes > MAX_GPU_NODES || anc_list.len() > MAX_GPU_ANC {
            return Err("GLMB GPU chunk exceeded workspace limits".to_string());
        }

        self.ctx.queue.write_buffer(&self.ws.tok_ids, 0, u32_as_bytes(&flat_toks));
        self.ctx.queue.write_buffer(&self.ws.batch_pos, 0, u32_as_bytes(&flat_pos));
        self.ctx.queue.write_buffer(&self.ws.anc_offsets, 0, u32_as_bytes(&anc_offsets));
        self.ctx.queue.write_buffer(&self.ws.anc_list, 0, u32_as_bytes(&anc_list));

        let m = n_nodes as u32;
        let d_u = d as u32;
        let f_u = f as u32;
        let eps_bits = self.cpu_ref.cfg.rms_eps.to_bits();
        let attn_scale_bits = (1.0f32 / (head_dim as f32).sqrt()).to_bits();
        let half = (head_dim / 2) as u32;
        let total_pairs = n_heads as u32 * half;
        let mm_wg_y = (m + 3) / 4;
        let is_q4k = self.quant_kind == GlmhQuantKind::Q4KBlock32;
        let mm_pipe = if is_q4k { &self.ctx.pipe_matmul_q4k } else { &self.ctx.pipe_matmul };
        let nb_d = ((d + Q4K_BLOCK_SIZE - 1) / Q4K_BLOCK_SIZE) as u32;
        let nb_f = ((f + Q4K_BLOCK_SIZE - 1) / Q4K_BLOCK_SIZE) as u32;

        self.ws.uniforms.reset();
        let u_emb = match self.quant_kind {
            GlmhQuantKind::Q8PerRow => self.ws.uniforms.push(GpuUniformParams {
                u0: m, u1: d_u, u2: d_u / 4, u3: vocab_size as u32, u4: 0, u5: 0, u6: 0, u7: 0,
            })?,
            GlmhQuantKind::Q4KBlock32 => self.ws.uniforms.push(GpuUniformParams {
                u0: m, u1: d_u, u2: nb_d, u3: vocab_size as u32, u4: nb_d * 4, u5: 0, u6: 0, u7: 0,
            })?,
        };

        let mut layer_u = Vec::with_capacity(self.layers.len());
        for li in 0..self.layers.len() {
            let u_an = self.ws.uniforms.push(GpuUniformParams {
                u0: m, u1: d_u, u2: eps_bits, u3: self.attn_norm_offs_f32[li], u4: 0, u5: 0, u6: 0, u7: 0,
            })?;
            let u_qkv = self.ws.uniforms.push(GpuUniformParams {
                u0: d_u, u1: d_u, u2: m, u3: d_u, u4: 0, u5: 0, u6: nb_d, u7: 0,
            })?;
            let u_rp = self.ws.uniforms.push(GpuUniformParams {
                u0: m, u1: n_heads as u32, u2: head_dim as u32, u3: d_u, u4: 0, u5: 0, u6: 0, u7: 0,
            })?;
            let u_at = self.ws.uniforms.push(GpuUniformParams {
                u0: m, u1: n_heads as u32, u2: head_dim as u32, u3: d_u, u4: attn_scale_bits, u5: 0, u6: 0, u7: 0,
            })?;
            let u_wo = self.ws.uniforms.push(GpuUniformParams {
                u0: d_u, u1: d_u, u2: m, u3: d_u, u4: 0, u5: 1, u6: nb_d, u7: 0,
            })?;
            let u_fn = self.ws.uniforms.push(GpuUniformParams {
                u0: m, u1: d_u, u2: eps_bits, u3: self.ffn_norm_offs_f32[li], u4: 0, u5: 0, u6: 0, u7: 0,
            })?;
            let u_ff1 = self.ws.uniforms.push(GpuUniformParams {
                u0: f_u, u1: d_u, u2: m, u3: f_u, u4: 0, u5: 0, u6: nb_d, u7: 0,
            })?;
            let u_sg = self.ws.uniforms.push(GpuUniformParams {
                u0: m * f_u, u1: 0, u2: 0, u3: 0, u4: 0, u5: 0, u6: 0, u7: 0,
            })?;
            let u_wd = self.ws.uniforms.push(GpuUniformParams {
                u0: d_u, u1: f_u, u2: m, u3: d_u, u4: 0, u5: 1, u6: nb_f, u7: 0,
            })?;
            layer_u.push((u_an, u_qkv, u_rp, u_at, u_wo, u_fn, u_ff1, u_sg, u_wd));
        }
        let u_nf = self.ws.uniforms.push(GpuUniformParams {
            u0: m, u1: d_u, u2: eps_bits, u3: self.norm_final_off_f32, u4: 0, u5: 0, u6: 0, u7: 0,
        })?;
        self.ws.uniforms.flush(&self.ctx.queue, &self.ws.uniform_buf);

        let mut encoder = self.ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("glmb_encode"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("glmb_pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(if is_q4k { &self.ctx.pipe_embed_q4k } else { &self.ctx.pipe_embed });
            pass.set_bind_group(0, &self.bg_embed, &[u_emb]);
            pass.dispatch_workgroups((d_u + 63) / 64, m, 1);

            for (li, l) in self.layers.iter().enumerate() {
                let (u_an, u_qkv, u_rp, u_at, u_wo, u_fn, u_ff1, u_sg, u_wd) = layer_u[li];
                pass.set_pipeline(&self.ctx.pipe_rmsnorm);
                pass.set_bind_group(0, &self.bg_norm_x_h, &[u_an]);
                pass.dispatch_workgroups(m, 1, 1);

                pass.set_pipeline(mm_pipe);
                for bg in [&l.bg_wq, &l.bg_wk, &l.bg_wv] {
                    pass.set_bind_group(0, bg, &[u_qkv]);
                    pass.dispatch_workgroups((d_u + 63) / 64, mm_wg_y, 1);
                }

                pass.set_pipeline(&self.ctx.pipe_rope);
                pass.set_bind_group(0, &self.bg_rope, &[u_rp]);
                pass.dispatch_workgroups((total_pairs + 63) / 64, m, 1);

                pass.set_pipeline(&self.ctx.pipe_attn);
                pass.set_bind_group(0, &self.bg_attn, &[u_at]);
                pass.dispatch_workgroups(m, n_heads as u32, 1);

                pass.set_pipeline(mm_pipe);
                pass.set_bind_group(0, &l.bg_wo, &[u_wo]);
                pass.dispatch_workgroups((d_u + 63) / 64, mm_wg_y, 1);

                pass.set_pipeline(&self.ctx.pipe_rmsnorm);
                pass.set_bind_group(0, &self.bg_norm_x_h, &[u_fn]);
                pass.dispatch_workgroups(m, 1, 1);

                pass.set_pipeline(mm_pipe);
                for bg in [&l.bg_wg, &l.bg_wu] {
                    pass.set_bind_group(0, bg, &[u_ff1]);
                    pass.dispatch_workgroups((f_u + 63) / 64, mm_wg_y, 1);
                }

                pass.set_pipeline(&self.ctx.pipe_swiglu);
                pass.set_bind_group(0, &self.bg_swiglu, &[u_sg]);
                pass.dispatch_workgroups((m * f_u + 255) / 256, 1, 1);

                pass.set_pipeline(mm_pipe);
                pass.set_bind_group(0, &l.bg_wd, &[u_wd]);
                pass.dispatch_workgroups((d_u + 63) / 64, mm_wg_y, 1);
            }

            pass.set_pipeline(&self.ctx.pipe_rmsnorm);
            pass.set_bind_group(0, &self.bg_norm_x_h, &[u_nf]);
            pass.dispatch_workgroups(m, 1, 1);
        }

        let copy_bytes = (n_nodes * d * 4) as u64;
        encoder.copy_buffer_to_buffer(&self.ws.h, 0, &self.ws.h_staging, 0, copy_bytes);
        self.ctx.queue.submit(Some(encoder.finish()));

        let slice = self.ws.h_staging.slice(..copy_bytes);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        self.ctx.device.poll(wgpu::Maintain::Wait);
        rx.recv()
            .map_err(|_| "GLMB GPU readback channel dropped".to_string())?
            .map_err(|e| format!("GLMB GPU buffer map failed: {e:?}"))?;

        let view = slice.get_mapped_range();
        let mut out = vec![0.0f32; n_nodes * d];
        for (i, ch) in view.chunks_exact(4).enumerate() {
            out[i] = f32::from_le_bytes([ch[0], ch[1], ch[2], ch[3]]);
        }
        drop(view);
        self.ws.h_staging.unmap();
        Ok(out)
    }

    pub fn score_critic_batch(&mut self, prefix: &str, cands: &[&str]) -> Result<Vec<f32>, String> {
        if cands.is_empty() {
            return Ok(Vec::new());
        }
        let mut built: Vec<(Vec<u32>, usize, usize)> = Vec::with_capacity(cands.len());
        for &c in cands {
            built.push(self.cpu_ref.build_critic_tokens(prefix, c));
        }

        let d = self.cpu_ref.cfg.d_model;
        let mut out = vec![0.0f32; cands.len()];
        let mut idx = 0usize;
        while idx < built.len() {
            let mut chunk_refs: Vec<&[u32]> = Vec::new();
            let mut chunk_indices: Vec<usize> = Vec::new();
            let mut sum_nodes = 0usize;
            let mut sum_edges = 0usize;
            while idx < built.len() {
                let len = built[idx].0.len().min(self.cpu_ref.cfg.max_seq_len);
                let edges = len * len;
                if !chunk_refs.is_empty()
                    && (sum_nodes + len > MAX_GPU_NODES || sum_edges + edges > MAX_GPU_ANC)
                {
                    break;
                }
                chunk_refs.push(&built[idx].0);
                chunk_indices.push(idx);
                sum_nodes += len;
                sum_edges += edges;
                idx += 1;
            }
            let h_all = self.encode_chunk_hidden(&chunk_refs)?;
            let mut row_off = 0usize;
            for bi in chunk_indices {
                let seq_len = built[bi].0.len().min(self.cpu_ref.cfg.max_seq_len);
                let c_start = built[bi].1;
                let c_end = built[bi].2.min(seq_len);
                let mut s = 0.0f32;
                for t in c_start..c_end {
                    let pos = (row_off + t) * d;
                    s += self.cpu_ref.apply_critic_head_at(&h_all[pos..pos + d]);
                }
                out[bi] = s;
                row_off += seq_len;
            }
        }
        Ok(out)
    }

    pub fn probe_slot_pos(
        &mut self,
        prefix: &str,
        left_ctx: &str,
        right_ctx: &str,
    ) -> Result<ProbeSlotPosResult, String> {
        let (toks, span_pos) = self.cpu_ref.build_probe_tokens(prefix, left_ctx, right_ctx);
        let d = self.cpu_ref.cfg.d_model;
        let h_all = self.encode_chunk_hidden(&[&toks])?;
        Ok(self.cpu_ref.apply_span_head_at(&h_all[span_pos * d..(span_pos + 1) * d]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::router::glmb::test_helpers::build_synthetic_glmb_bytes;

    #[test]
    fn test_glmb0001_gpu_vs_cpu_parity() {
        let ctx = match GpuContext::try_init() {
            Ok(c) => c,
            Err(reason) => {
                eprintln!("[skip] GPU parity test skipped (no hardware adapter): {reason}");
                return;
            }
        };

        for qk in [GlmhQuantKind::Q8PerRow, GlmhQuantKind::Q4KBlock32] {
            let bytes = build_synthetic_glmb_bytes(qk, 64, 2, 4, 128, 32, 77);
            let tmp = std::env::temp_dir().join(format!(
                "test_glmb_gpu_{}_{:?}.glmb",
                std::process::id(),
                qk
            ));
            std::fs::write(&tmp, &bytes).unwrap();
            let cpu = Arc::new(GlmbModel::open(&tmp).unwrap());
            let mut gpu = GlmbGpuModel::from_glmb(Arc::clone(&ctx), Arc::clone(&cpu)).unwrap();

            let cands = ["打開", "正打", "非常"];
            let sc_cpu = cpu.score_critic_batch("把", &cands);
            let sc_gpu = gpu.score_critic_batch("把", &cands).unwrap();
            let max_sc_diff = sc_cpu
                .iter()
                .zip(sc_gpu.iter())
                .map(|(a, b)| (a - b).abs())
                .fold(0.0f32, f32::max);
            assert!(
                max_sc_diff < 1e-3,
                "GLMB GPU vs CPU critic max_diff={max_sc_diff} ({qk:?})"
            );

            let pr_cpu = cpu.probe_slot_pos("", "把", "打開");
            let pr_gpu = gpu.probe_slot_pos("", "把", "打開").unwrap();
            let max_p_diff = pr_cpu
                .pos_probs
                .iter()
                .zip(pr_gpu.pos_probs.iter())
                .chain(pr_cpu.role_probs.iter().zip(pr_gpu.role_probs.iter()))
                .map(|(a, b)| (a - b).abs())
                .fold(0.0f32, f32::max);
            assert!(
                max_p_diff < 1e-3,
                "GLMB GPU vs CPU probe max_diff={max_p_diff} ({qk:?})"
            );
            assert_eq!(pr_cpu.top_pos, pr_gpu.top_pos);
            let _ = std::fs::remove_file(&tmp);
        }
    }
}
