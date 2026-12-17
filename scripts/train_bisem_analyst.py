#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""
如喜（RuhI）全雙向語意分析師訓練與 GLMB0001 匯出管線 (Stage 2 & Stage 3 底座)
(scripts/train_bisem_analyst.py)

架構：RuhI-BiSem-70M（d_model=768, n_layers=8, n_heads=12, d_ff=2560，全雙向 RoPE Transformer Encoder）
三大純自督導任務頭：
1. HomophoneCritic（逐字同音語意偵錯，單次前向評分重排）
2. PhonemeConstrainedMLM（遮罩詞於合法同音字集內計算雙向交叉熵）
3. MaskedSpanPosOntology（[SPAN] 構式槽位 6 大粗詞性 + 10 位元語素本體預測）

嚴格規範：
- 100% 純自主訓練，零第三方 LLM 依賴。
- 絕不接觸 test.tsv / typing_tw.tsv。
"""
from __future__ import annotations

import argparse
from collections import Counter, defaultdict
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
import math
from pathlib import Path
import random
import struct
import sys
import tempfile
import time
from typing import Any

import numpy as np

# 注意：必須先於 `import torch` 載入 train_gold_hierarchical_lm（避開其模組頂層之 torch decorator）
SCRIPT_DIR = Path(__file__).resolve().parent
REPO_ROOT = SCRIPT_DIR.parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from train_gold_hierarchical_lm import (  # noqa: E402
    align8,
    dequantize_matrix_q4_k,
    fnv1a_64,
    quantize_matrix_q4_k,
)
from train_neural_reranker import (  # noqa: E402
    BOS_ID,
    EOS_ID,
    PAD_ID,
    UNK_ID,
    quantize_per_row_int8,
)

import torch  # noqa: E402
import torch.nn as nn  # noqa: E402
import torch.nn.functional as F  # noqa: E402

GLMB_MAGIC = b"GLMB0001"
GLMB_VERSION = 1
GLMB_HEADER_BYTES = 128
GLMB_QUANT_Q8 = 0
GLMB_QUANT_Q4K = 1

DEFAULT_DATA_DIR = REPO_ROOT / "eval_reports/local/bisem_70m_data"
DEFAULT_PROBE_SUITE = REPO_ROOT / "ruhi_lexicon/eval/bisem_probe_suite.json"
DEFAULT_OUT_DIR = REPO_ROOT / "eval_reports/local/bisem_70m_run"

PRESETS = {
    "tiny": {
        "d_model": 128,
        "n_layers": 2,
        "n_heads": 4,
        "d_ff": 256,
        "max_seq_len": 128,
        "rope_theta": 10000.0,
        "rms_eps": 1e-5,
        "head_hidden": 64,
        "num_pos": 6,
        "num_roles": 10,
    },
    "bisem70m": {
        "d_model": 768,
        "n_layers": 8,
        "n_heads": 12,
        "d_ff": 2560,
        "max_seq_len": 256,
        "rope_theta": 10000.0,
        "rms_eps": 1e-5,
        "head_hidden": 256,
        "num_pos": 6,
        "num_roles": 10,
    },
}

CONFUSION_HUBS = [
    ("的", "得", "地"),
    ("在", "再"),
    ("他", "她", "它", "牠"),
    ("進", "近"),
    ("裡", "理"),
    ("是", "事", "試", "視"),
    ("做", "作"),
    ("以", "已"),
    ("那", "哪"),
    ("向", "像", "象"),
    ("分", "份"),
    ("原", "元"),
]


# ── 模型定義（全雙向 RoPE Transformer + 3 Task Heads）─────────────────────────

class RMSNorm(nn.Module):
    def __init__(self, dim: int, eps: float = 1e-5):
        super().__init__()
        self.eps = eps
        self.weight = nn.Parameter(torch.ones(dim))

    def forward(self, x: torch.Tensor) -> torch.Tensor:
        rms = torch.rsqrt(x.pow(2).mean(dim=-1, keepdim=True) + self.eps)
        return (x * rms) * self.weight


class BidirectionalSelfAttention(nn.Module):
    def __init__(self, d_model: int, n_heads: int, max_seq_len: int, rope_theta: float):
        super().__init__()
        self.n_heads = n_heads
        self.head_dim = d_model // n_heads
        half = self.head_dim // 2
        inv_freq = 1.0 / (rope_theta ** (torch.arange(0, half, dtype=torch.float32) * 2.0 / self.head_dim))
        pos = torch.arange(max_seq_len, dtype=torch.float32).unsqueeze(1)
        freqs = pos * inv_freq.unsqueeze(0)
        self.register_buffer("rope_cos", freqs.cos().unsqueeze(0).unsqueeze(0), persistent=False)
        self.register_buffer("rope_sin", freqs.sin().unsqueeze(0).unsqueeze(0), persistent=False)
        self.wq = nn.Linear(d_model, d_model, bias=False)
        self.wk = nn.Linear(d_model, d_model, bias=False)
        self.wv = nn.Linear(d_model, d_model, bias=False)
        self.wo = nn.Linear(d_model, d_model, bias=False)

    @staticmethod
    def _rot(z: torch.Tensor, cos: torch.Tensor, sin: torch.Tensor) -> torch.Tensor:
        ze = z[..., 0::2]
        zo = z[..., 1::2]
        return torch.stack((ze * cos - zo * sin, ze * sin + zo * cos), dim=-1).flatten(-2)

    def forward(self, x: torch.Tensor, attn_mask: torch.Tensor | None) -> torch.Tensor:
        bsz, seq_len, d_model = x.shape
        q = self.wq(x).view(bsz, seq_len, self.n_heads, self.head_dim).transpose(1, 2)
        k = self.wk(x).view(bsz, seq_len, self.n_heads, self.head_dim).transpose(1, 2)
        v = self.wv(x).view(bsz, seq_len, self.n_heads, self.head_dim).transpose(1, 2)
        cos = self.rope_cos[:, :, :seq_len, :].to(q.dtype)
        sin = self.rope_sin[:, :, :seq_len, :].to(q.dtype)
        q = self._rot(q, cos, sin)
        k = self._rot(k, cos, sin)
        out = F.scaled_dot_product_attention(q, k, v, attn_mask=attn_mask, is_causal=False)
        out = out.transpose(1, 2).contiguous().view(bsz, seq_len, d_model)
        return self.wo(out)


class SwiGLU(nn.Module):
    def __init__(self, d_model: int, d_ff: int):
        super().__init__()
        self.w_gate = nn.Linear(d_model, d_ff, bias=False)
        self.w_up = nn.Linear(d_model, d_ff, bias=False)
        self.w_down = nn.Linear(d_ff, d_model, bias=False)

    def forward(self, x: torch.Tensor) -> torch.Tensor:
        return self.w_down(F.silu(self.w_gate(x)) * self.w_up(x))


class BiSemBlock(nn.Module):
    def __init__(self, d_model: int, n_heads: int, d_ff: int, max_seq_len: int, rope_theta: float, rms_eps: float):
        super().__init__()
        self.attn_norm = RMSNorm(d_model, eps=rms_eps)
        self.attn = BidirectionalSelfAttention(d_model, n_heads, max_seq_len, rope_theta)
        self.ffn_norm = RMSNorm(d_model, eps=rms_eps)
        self.ffn = SwiGLU(d_model, d_ff)

    def forward(self, x: torch.Tensor, attn_mask: torch.Tensor | None) -> torch.Tensor:
        x = x + self.attn(self.attn_norm(x), attn_mask)
        x = x + self.ffn(self.ffn_norm(x))
        return x


class RuhIBiSemEncoder(nn.Module):
    def __init__(self, cfg: dict[str, Any]):
        super().__init__()
        self.cfg = dict(cfg)
        vocab_size = int(cfg["vocab_size"])
        d_model = int(cfg["d_model"])
        n_layers = int(cfg["n_layers"])
        n_heads = int(cfg["n_heads"])
        d_ff = int(cfg["d_ff"])
        max_seq_len = int(cfg["max_seq_len"])
        rope_theta = float(cfg.get("rope_theta", 10000.0))
        rms_eps = float(cfg.get("rms_eps", 1e-5))
        head_hidden = int(cfg.get("head_hidden", 256))
        num_pos = int(cfg.get("num_pos", 6))
        num_roles = int(cfg.get("num_roles", 10))

        self.tok_emb = nn.Embedding(vocab_size, d_model)
        self.layers = nn.ModuleList(
            [BiSemBlock(d_model, n_heads, d_ff, max_seq_len, rope_theta, rms_eps) for _ in range(n_layers)]
        )
        self.norm_final = RMSNorm(d_model, eps=rms_eps)
        self.critic_head = nn.Sequential(
            nn.Linear(d_model, head_hidden, bias=True),
            nn.SiLU(),
            nn.Linear(head_hidden, 1, bias=True),
        )
        self.span_pos_head = nn.Sequential(
            nn.Linear(d_model, head_hidden, bias=True),
            nn.SiLU(),
            nn.Linear(head_hidden, num_pos + num_roles, bias=True),
        )
        self.apply(self._init_weights)

    @staticmethod
    def _init_weights(mod: nn.Module) -> None:
        if isinstance(mod, (nn.Linear, nn.Embedding)):
            nn.init.normal_(mod.weight, mean=0.0, std=0.02)
        if isinstance(mod, nn.Linear) and mod.bias is not None:
            nn.init.zeros_(mod.bias)

    def encode(self, idx: torch.Tensor, has_pad: bool = True) -> torch.Tensor:
        # idx: [B, L]; has_pad=False 時 attn_mask=None 以直接啟用 FlashAttention-2 / cuDNN SDPA
        attn_mask = (idx != PAD_ID)[:, None, None, :] if has_pad else None
        x = self.tok_emb(idx)
        for layer in self.layers:
            x = layer(x, attn_mask)
        return self.norm_final(x)

    def mlm_logits(self, h: torch.Tensor) -> torch.Tensor:
        return F.linear(h, self.tok_emb.weight)

    def critic_logits(self, h: torch.Tensor) -> torch.Tensor:
        return self.critic_head(h).squeeze(-1)

    def span_logits(self, h: torch.Tensor) -> torch.Tensor:
        return self.span_pos_head(h)

    def export_numpy_tensors(self) -> dict[str, np.ndarray]:
        out: dict[str, np.ndarray] = {
            "tok_emb": self.tok_emb.weight.detach().float().cpu().numpy(),
            "norm_final": self.norm_final.weight.detach().float().cpu().numpy(),
            "critic_w1": self.critic_head[0].weight.detach().float().cpu().numpy(),
            "critic_b1": self.critic_head[0].bias.detach().float().cpu().numpy(),
            "critic_w2": self.critic_head[2].weight.detach().float().cpu().numpy(),
            "critic_b2": self.critic_head[2].bias.detach().float().cpu().numpy(),
            "span_w1": self.span_pos_head[0].weight.detach().float().cpu().numpy(),
            "span_b1": self.span_pos_head[0].bias.detach().float().cpu().numpy(),
            "span_w2": self.span_pos_head[2].weight.detach().float().cpu().numpy(),
            "span_b2": self.span_pos_head[2].bias.detach().float().cpu().numpy(),
        }
        for li, blk in enumerate(self.layers):
            out[f"layers.{li}.attn_norm"] = blk.attn_norm.weight.detach().float().cpu().numpy()
            out[f"layers.{li}.ffn_norm"] = blk.ffn_norm.weight.detach().float().cpu().numpy()
            out[f"layers.{li}.wq"] = blk.attn.wq.weight.detach().float().cpu().numpy()
            out[f"layers.{li}.wk"] = blk.attn.wk.weight.detach().float().cpu().numpy()
            out[f"layers.{li}.wv"] = blk.attn.wv.weight.detach().float().cpu().numpy()
            out[f"layers.{li}.wo"] = blk.attn.wo.weight.detach().float().cpu().numpy()
            out[f"layers.{li}.w_gate"] = blk.ffn.w_gate.weight.detach().float().cpu().numpy()
            out[f"layers.{li}.w_up"] = blk.ffn.w_up.weight.detach().float().cpu().numpy()
            out[f"layers.{li}.w_down"] = blk.ffn.w_down.weight.detach().float().cpu().numpy()
        return out


# ── GLMB0001 二進位序列化與還原契約 ───────────────────────────────────────────

def write_glmb0001(
    out_path: str | Path,
    vocab: list[str],
    cfg: dict[str, Any],
    tensors: dict[str, np.ndarray],
    quant_kind: str = "q8",
) -> dict[str, Any]:
    qkind_norm = quant_kind.strip().lower()
    if qkind_norm in ("q8", "q8_0"):
        qkind_id = GLMB_QUANT_Q8
    elif qkind_norm in ("q4k", "q4_k"):
        qkind_id = GLMB_QUANT_Q4K
    else:
        raise ValueError(f"Unsupported quant_kind: {quant_kind}")

    vocab_size = len(vocab)
    d_model = int(cfg["d_model"])
    n_layers = int(cfg["n_layers"])
    n_heads = int(cfg["n_heads"])
    d_ff = int(cfg["d_ff"])
    max_seq_len = int(cfg["max_seq_len"])
    head_hidden = int(cfg.get("head_hidden", 256))
    num_pos = int(cfg.get("num_pos", 6))
    num_roles = int(cfg.get("num_roles", 10))
    rope_theta = float(cfg.get("rope_theta", 10000.0))
    rms_eps = float(cfg.get("rms_eps", 1e-5))

    payload = bytearray()

    def append_aligned(raw: bytes) -> int:
        off = GLMB_HEADER_BYTES + len(payload)
        assert off % 8 == 0, f"Unaligned offset {off}"
        payload.extend(raw)
        pad = align8(len(raw)) - len(raw)
        if pad:
            payload.extend(b"\x00" * pad)
        return off

    def write_quant_matrix(mat: np.ndarray, expected_shape: tuple[int, int]) -> tuple[int, int]:
        arr = np.asarray(mat, dtype=np.float32)
        if arr.shape != expected_shape:
            raise ValueError(f"Shape mismatch: {arr.shape} vs {expected_shape}")
        if qkind_id == GLMB_QUANT_Q8:
            q, s = quantize_per_row_int8(arr)
            return append_aligned(q.tobytes(order="C")), append_aligned(s.astype("<f4").tobytes(order="C"))
        p, s = quantize_matrix_q4_k(arr)
        return append_aligned(p.tobytes(order="C")), append_aligned(s.astype("<f4").tobytes(order="C"))

    def write_f32_arr(arr: np.ndarray, expected_shape: tuple[int, ...]) -> int:
        a = np.asarray(arr, dtype="<f4")
        if a.shape != expected_shape:
            raise ValueError(f"f32 shape mismatch: {a.shape} vs {expected_shape}")
        return append_aligned(a.tobytes(order="C"))

    str_buf = bytearray()
    meta_buf = bytearray()
    for tok in vocab:
        tb = tok.encode("utf-8")
        meta_buf.extend(struct.pack("<II", len(str_buf), len(tb)))
        str_buf.extend(tb)
    off_vocab_meta = append_aligned(bytes(meta_buf))
    off_vocab_strings = append_aligned(bytes(str_buf))

    off_tok_q, off_tok_s = write_quant_matrix(tensors["tok_emb"], (vocab_size, d_model))
    off_norm_final = write_f32_arr(tensors["norm_final"], (d_model,))

    off_heads = append_aligned(b"")  # placeholder mark before heads
    assert off_heads == GLMB_HEADER_BYTES + len(payload)
    write_f32_arr(tensors["critic_w1"], (head_hidden, d_model))
    write_f32_arr(tensors["critic_b1"], (head_hidden,))
    write_f32_arr(tensors["critic_w2"], (1, head_hidden))
    write_f32_arr(tensors["critic_b2"], (1,))
    write_f32_arr(tensors["span_w1"], (head_hidden, d_model))
    write_f32_arr(tensors["span_b1"], (head_hidden,))
    write_f32_arr(tensors["span_w2"], (num_pos + num_roles, head_hidden))
    write_f32_arr(tensors["span_b2"], (num_pos + num_roles,))

    off_layers = GLMB_HEADER_BYTES + len(payload)
    layer_specs = [
        ("wq", (d_model, d_model)),
        ("wk", (d_model, d_model)),
        ("wv", (d_model, d_model)),
        ("wo", (d_model, d_model)),
        ("w_gate", (d_ff, d_model)),
        ("w_up", (d_ff, d_model)),
        ("w_down", (d_model, d_ff)),
    ]
    for li in range(n_layers):
        write_f32_arr(tensors[f"layers.{li}.attn_norm"], (d_model,))
        write_f32_arr(tensors[f"layers.{li}.ffn_norm"], (d_model,))
        for pname, sh in layer_specs:
            write_quant_matrix(tensors[f"layers.{li}.{pname}"], sh)

    payload_bytes = bytes(payload)
    payload_hash = fnv1a_64(payload_bytes)
    header = bytearray(GLMB_HEADER_BYTES)
    struct.pack_into(
        "<8sIIIIIIIIIIIIffQQQQ",
        header,
        0,
        GLMB_MAGIC,
        GLMB_VERSION,
        qkind_id,
        vocab_size,
        d_model,
        n_layers,
        n_heads,
        d_ff,
        max_seq_len,
        head_hidden,
        num_pos,
        num_roles,
        0,  # flags/reserved
        rope_theta,
        rms_eps,
        off_vocab_meta,
        off_vocab_strings,
        off_tok_q,
        off_heads,
    )
    # 剩餘 offset 與 checksum 寫入 header[96:128]
    struct.pack_into(
        "<QQQQ",
        header,
        96,
        off_tok_s,
        off_norm_final,
        off_layers,
        payload_hash,
    )

    out_p = Path(out_path)
    out_p.parent.mkdir(parents=True, exist_ok=True)
    with out_p.open("wb") as f:
        f.write(header)
        f.write(payload_bytes)
    total_b = len(header) + len(payload_bytes)
    return {
        "path": str(out_p),
        "quant_kind": qkind_norm,
        "bytes": total_b,
        "mb": round(total_b / (1024.0 * 1024.0), 2),
        "payload_fnv64": f"{payload_hash:#018x}",
    }


def read_glmb0001(path: str | Path) -> dict[str, Any]:
    raw = Path(path).read_bytes()
    if len(raw) < GLMB_HEADER_BYTES or raw[:8] != GLMB_MAGIC:
        raise ValueError("Invalid GLMB0001 file")
    (
        _magic, ver, qkind_id, vocab_size, d_model, n_layers, n_heads, d_ff,
        max_seq_len, head_hidden, num_pos, num_roles, _flags, rope_theta, rms_eps,
        off_vm, off_vs, off_tok_q, off_heads,
    ) = struct.unpack_from("<8sIIIIIIIIIIIIffQQQQ", raw, 0)
    off_tok_s, off_norm_final, off_layers, phash = struct.unpack_from("<QQQQ", raw, 96)
    if ver != GLMB_VERSION:
        raise ValueError(f"Unsupported GLMB version: {ver}")
    if fnv1a_64(raw[GLMB_HEADER_BYTES:]) != phash:
        raise ValueError("GLMB0001 checksum mismatch")

    vocab: list[str] = []
    for i in range(vocab_size):
        s_off, s_len = struct.unpack_from("<II", raw, off_vm + i * 8)
        vocab.append(raw[off_vs + s_off : off_vs + s_off + s_len].decode("utf-8"))

    def read_quant(cur: int, rows: int, cols: int) -> tuple[np.ndarray, int]:
        if qkind_id == GLMB_QUANT_Q8:
            qb = rows * cols
            q = np.frombuffer(raw, dtype=np.int8, count=qb, offset=cur).reshape(rows, cols).astype(np.float32)
            cur += align8(qb)
            s = np.frombuffer(raw, dtype="<f4", count=rows, offset=cur).reshape(rows, 1)
            cur += align8(rows * 4)
            return q * s, cur
        n_blocks = (cols + 31) // 32
        pb = rows * n_blocks * 16
        p = np.frombuffer(raw, dtype=np.uint8, count=pb, offset=cur).reshape(rows, n_blocks * 16)
        cur += align8(pb)
        s = np.frombuffer(raw, dtype="<f4", count=rows * n_blocks, offset=cur).reshape(rows, n_blocks)
        cur += align8(rows * n_blocks * 4)
        return dequantize_matrix_q4_k(p, s, rows, cols), cur

    def read_f32(cur: int, shape: tuple[int, ...]) -> tuple[np.ndarray, int]:
        n = int(np.prod(shape))
        arr = np.frombuffer(raw, dtype="<f4", count=n, offset=cur).reshape(shape).copy()
        return arr, cur + align8(n * 4)

    tok_emb, _ = read_quant(off_tok_q, vocab_size, d_model)
    norm_final, _ = read_f32(off_norm_final, (d_model,))

    cur = off_heads
    heads: dict[str, np.ndarray] = {}
    for name, sh in [
        ("critic_w1", (head_hidden, d_model)),
        ("critic_b1", (head_hidden,)),
        ("critic_w2", (1, head_hidden)),
        ("critic_b2", (1,)),
        ("span_w1", (head_hidden, d_model)),
        ("span_b1", (head_hidden,)),
        ("span_w2", (num_pos + num_roles, head_hidden)),
        ("span_b2", (num_pos + num_roles,)),
    ]:
        heads[name], cur = read_f32(cur, sh)

    cur = off_layers
    layers = []
    layer_specs = [
        ("wq", (d_model, d_model)),
        ("wk", (d_model, d_model)),
        ("wv", (d_model, d_model)),
        ("wo", (d_model, d_model)),
        ("w_gate", (d_ff, d_model)),
        ("w_up", (d_ff, d_model)),
        ("w_down", (d_model, d_ff)),
    ]
    for _ in range(n_layers):
        ld: dict[str, np.ndarray] = {}
        ld["attn_norm"], cur = read_f32(cur, (d_model,))
        ld["ffn_norm"], cur = read_f32(cur, (d_model,))
        for pname, sh in layer_specs:
            ld[pname], cur = read_quant(cur, sh[0], sh[1])
        layers.append(ld)

    assert cur == len(raw), f"Trailing or short bytes: cur={cur} vs total={len(raw)}"
    return {
        "cfg": {
            "vocab_size": vocab_size,
            "d_model": d_model,
            "n_layers": n_layers,
            "n_heads": n_heads,
            "d_ff": d_ff,
            "max_seq_len": max_seq_len,
            "head_hidden": head_hidden,
            "num_pos": num_pos,
            "num_roles": num_roles,
            "rope_theta": rope_theta,
            "rms_eps": rms_eps,
        },
        "quant_kind": "q4k" if qkind_id == GLMB_QUANT_Q4K else "q8",
        "vocab": vocab,
        "tok_emb": tok_emb,
        "norm_final": norm_final,
        "heads": heads,
        "layers": layers,
    }


# ── Stage 1 三合一資產載入器與批次採樣 ────────────────────────────────────────

class BiSemDataLoader:
    def __init__(self, data_dir: Path, seed: int = 20261217, max_seq_len: int = 256):
        self.data_dir = data_dir
        self.max_seq_len = max_seq_len
        self.rng = np.random.default_rng(seed)
        self.py_rng = random.Random(seed)

        vinfo = json.loads((data_dir / "vocab.json").read_text(encoding="utf-8"))
        self.vocab: list[str] = vinfo["vocab"]
        self.vocab_meta: dict[str, int] = vinfo["meta"]
        self.vocab_size = int(self.vocab_meta["vocab_size"])
        self.span_id = int(self.vocab_meta["span_id"])
        self.mask_id = int(self.vocab_meta["mask_id"])
        self.c2i = {tok: i for i, tok in enumerate(self.vocab)}
        self.comma_id = self.c2i.get("，", UNK_ID)
        self.period_id = self.c2i.get("。", UNK_ID)

        self.tr_cls = np.memmap(data_dir / "train_clauses.u16", dtype=np.uint16, mode="r")
        self.tr_off = np.memmap(data_dir / "train_offsets.i64", dtype=np.int64, mode="r")
        self.tr_blk = np.memmap(data_dir / "train_block_ids.i32", dtype=np.int32, mode="r")
        self.n_tr = len(self.tr_off) - 1

        self.va_cls = np.memmap(data_dir / "val_clauses.u16", dtype=np.uint16, mode="r")
        self.va_off = np.memmap(data_dir / "val_offsets.i64", dtype=np.int64, mode="r")
        self.va_blk = np.memmap(data_dir / "val_block_ids.i32", dtype=np.int32, mode="r")
        self.n_va = len(self.va_off) - 1

        # 載入 POS 樣本並依 6 大類分組索引，方便類別均衡採樣
        pos_tr = np.load(data_dir / "pos_train.npz")
        self.pos_tr_ci = pos_tr["clause_idx"]
        self.pos_tr_st = pos_tr["span_start"]
        self.pos_tr_ed = pos_tr["span_end"]
        self.pos_tr_pos = pos_tr["coarse_pos"]
        self.pos_tr_role = pos_tr["sem_role_mask"]
        self.pos_tr_by_cls = [np.flatnonzero(self.pos_tr_pos == c) for c in range(6)]

        pos_va = np.load(data_dir / "pos_val_oov.npz")
        self.pos_va_ci = pos_va["clause_idx"]
        self.pos_va_st = pos_va["span_start"]
        self.pos_va_ed = pos_va["span_end"]
        self.pos_va_pos = pos_va["coarse_pos"]
        self.pos_va_role = pos_va["sem_role_mask"]

        # 建立稠密同音矩陣 homophone_mat[V, 24]（slot 0 必為 gold 自身）+ 語料字頻分佈
        char_freq = np.bincount(self.tr_cls[:4_000_000], minlength=self.vocab_size).astype(np.float64)
        self.char_freq = np.maximum(char_freq, 1.0)

        ht = json.loads((data_dir / "homophone_tables.json").read_text(encoding="utf-8"))
        self.homo_mat = np.zeros((self.vocab_size, 24), dtype=np.int64)
        self.homo_len = np.zeros((self.vocab_size,), dtype=np.int64)
        self.homo_probs: dict[int, tuple[list[int], list[float]]] = {}
        self.homo_cids: list[int] = []
        for k_str, cands in ht["char_homophones"].items():
            cid = int(k_str)
            if cid >= self.vocab_size or len(cands) < 2:
                continue
            arr = [cid] + [int(x) for x in cands if int(x) != cid and int(x) < self.vocab_size]
            arr = arr[:24]
            if len(arr) >= 2:
                self.homo_mat[cid, : len(arr)] = arr
                self.homo_len[cid] = len(arr)
                self.homo_cids.append(cid)
                dist_ids = arr[1:]
                wts = np.power(self.char_freq[dist_ids], 0.75)
                wts = (wts / wts.sum()).tolist()
                self.homo_probs[cid] = (dist_ids, wts)

        # 高頻同音混淆中樞：按字頻壓縮高頻字被破壞率，避免「的/在/他」把罕用配對字標籤翻轉
        self.hub_probs: dict[int, tuple[list[int], list[float]]] = {}
        self.hub_accept: dict[int, float] = {}
        for grp in CONFUSION_HUBS:
            ids = [self.c2i[ch] for ch in grp if ch in self.c2i]
            if len(ids) >= 2:
                min_f = float(np.min(self.char_freq[ids]))
                for x in ids:
                    others = [y for y in ids if y != x]
                    wts = np.power(self.char_freq[others], 0.75)
                    self.hub_probs[x] = (others, (wts / wts.sum()).tolist())
                    self.hub_accept[x] = min(1.0, (min_f / float(self.char_freq[x])) ** 0.55)

        # 2-char word traps: (c0, c1) -> list[(d0, d1)]
        self.word_trap_2: dict[tuple[int, int], list[tuple[int, int]]] = {}
        for w, alts in ht["word_traps"].items():
            if len(w) != 2:
                continue
            k0, k1 = self.c2i.get(w[0], -1), self.c2i.get(w[1], -1)
            if k0 < 4 or k1 < 4:
                continue
            pairs = []
            for a in alts:
                if len(a) == 2 and a != w:
                    a0, a1 = self.c2i.get(a[0], -1), self.c2i.get(a[1], -1)
                    if a0 >= 4 and a1 >= 4:
                        pairs.append((a0, a1))
            if pairs:
                self.word_trap_2[(k0, k1)] = pairs

    def _pick_delim(self, rand_delim: bool) -> int | None:
        if not rand_delim:
            return self.comma_id if self.comma_id > 3 else None
        r = self.py_rng.random()
        if r < 0.50 and self.comma_id > 3:
            return self.comma_id
        if r < 0.85 and self.period_id > 3:
            return self.period_id
        return None

    def _get_prefix_tokens(
        self,
        clauses: np.memmap,
        offsets: np.memmap,
        blk_ids: np.memmap,
        ci: int,
        max_prev: int,
        max_chars: int,
        rand_delim: bool = False,
    ) -> list[int]:
        if ci <= 0 or max_prev <= 0:
            return []
        cur_b = int(blk_ids[ci])
        segs: list[np.ndarray] = []
        tot_len = 0
        for step in range(1, max_prev + 1):
            pi = ci - step
            if pi < 0 or int(blk_ids[pi]) != cur_b:
                break
            seg = clauses[int(offsets[pi]) : int(offsets[pi + 1])]
            need = len(seg) + (1 if segs and self.comma_id > 3 else 0)
            if tot_len + need > max_chars:
                break
            segs.append(seg)
            tot_len += need
        if not segs:
            return []
        segs.reverse()
        out: list[int] = []
        for idx, seg in enumerate(segs):
            if idx > 0:
                d = self._pick_delim(rand_delim)
                if d is not None:
                    out.append(d)
            out.extend(seg.tolist())
        return out

    def _sample_homo_distractor(self, cid: int) -> int:
        if cid in self.homo_probs:
            ids, wts = self.homo_probs[cid]
            return self.py_rng.choices(ids, weights=wts, k=1)[0]
        hl = int(self.homo_len[cid])
        if hl >= 2:
            return int(self.homo_mat[cid, self.py_rng.randint(1, hl - 1)])
        return cid

    def _get_clause(self, clauses: np.memmap, offsets: np.memmap, ci: int) -> list[int]:
        return clauses[int(offsets[ci]) : int(offsets[ci + 1])].tolist()

    def sample_packed_paragraph(
        self,
        cls: np.memmap,
        off: np.memmap,
        blk: np.memmap,
        n_cls: int,
        max_tokens: int = 254,
        cold_prob: float = 0.20,
        rand_delim: bool = True,
    ) -> list[int]:
        """從同一段落塊連續組裝 256-token 滿載段落（80% 滿載跨句脈絡 / 20% 1..3 句冷啟動）。"""
        for _ in range(16):
            ci = int(self.rng.integers(0, n_cls))
            cur_b = int(blk[ci])
            out = self._get_clause(cls, off, ci)
            if len(out) < 2:
                continue
            is_cold = self.py_rng.random() < cold_prob
            max_clauses = self.py_rng.randint(1, 3) if is_cold else 64
            step = 1
            while step < max_clauses and len(out) < max_tokens:
                ni = ci + step
                if ni >= n_cls or int(blk[ni]) != cur_b:
                    break
                seg = cls[int(off[ni]) : int(off[ni + 1])].tolist()
                if not seg:
                    step += 1
                    continue
                d = self._pick_delim(rand_delim)
                need = len(seg) + (1 if d is not None else 0)
                if len(out) + need > max_tokens:
                    break
                if d is not None:
                    out.append(d)
                out.extend(seg)
                step += 1
            if len(out) >= 4:
                return out[:max_tokens]
        return out[:max_tokens]

    def sample_packed_exact_256(
        self,
        cls: np.memmap,
        off: np.memmap,
        blk: np.memmap,
        n_cls: int,
        target_tokens: int = 254,
        rand_delim: bool = True,
    ) -> list[int]:
        """從同一段落塊連續組裝精確 target_tokens (254) 個符號（零 <pad>，含自然 [EOS, BOS] 換段邊界）。"""
        out: list[int] = []
        while len(out) < target_tokens:
            ci = int(self.rng.integers(0, n_cls))
            cur_b = int(blk[ci])
            # 20% 機率插入較短 1..3 句以鍛鍊冷啟動邊界，80% 填滿連續長段
            max_clauses = self.py_rng.randint(1, 3) if self.py_rng.random() < 0.20 else 64
            step = 0
            added_any = False
            while step < max_clauses and len(out) < target_tokens:
                ni = ci + step
                if ni >= n_cls or int(blk[ni]) != cur_b:
                    break
                seg = cls[int(off[ni]) : int(off[ni + 1])].tolist()
                if not seg:
                    step += 1
                    continue
                if added_any:
                    d = self._pick_delim(rand_delim)
                    if d is not None and len(out) < target_tokens:
                        out.append(d)
                rem = target_tokens - len(out)
                if rem <= 0:
                    break
                if len(seg) <= rem:
                    out.extend(seg)
                    added_any = True
                else:
                    out.extend(seg[:rem])
                    added_any = True
                    break
                step += 1
            if len(out) < target_tokens - 2:
                out.append(EOS_ID)
                out.append(BOS_ID)
        return out[:target_tokens]

    def sample_mlm_batch(self, bsz: int, split: str = "train") -> tuple[list[list[int]], list[list[tuple[int, int]]]]:
        """train 模式產出精確 256-token 零填充段落；val 模式保留一般段落評估。"""
        cls, off, blk, n_cls = (
            (self.tr_cls, self.tr_off, self.tr_blk, self.n_tr)
            if split == "train"
            else (self.va_cls, self.va_off, self.va_blk, self.n_va)
        )
        max_toks = self.max_seq_len - 2
        rand_d = split == "train"
        seqs: list[list[int]] = []
        targets: list[list[tuple[int, int]]] = []
        attempts = 0
        while len(seqs) < bsz and attempts < bsz * 4:
            attempts += 1
            if split == "train":
                para = self.sample_packed_exact_256(cls, off, blk, n_cls, target_tokens=max_toks, rand_delim=rand_d)
            else:
                para = self.sample_packed_paragraph(
                    cls, off, blk, n_cls, max_tokens=max_toks, cold_prob=0.20, rand_delim=rand_d
                )
            seq = [BOS_ID] + para + [EOS_ID]
            cand_positions = [p for p in range(1, len(seq) - 1) if seq[p] >= 4 and self.homo_len[seq[p]] >= 2]
            if not cand_positions:
                continue
            n_mask = max(1, int(round(len(cand_positions) * 0.25)))
            chosen = self.py_rng.sample(cand_positions, min(n_mask, len(cand_positions)))
            t_pairs: list[tuple[int, int]] = []
            for p in chosen:
                gold = seq[p]
                t_pairs.append((p, gold))
                r = self.py_rng.random()
                if r < 0.85:
                    seq[p] = self.mask_id
                elif r < 0.92:
                    pass
                else:
                    seq[p] = self._sample_homo_distractor(gold)
            seqs.append(seq)
            targets.append(t_pairs)
        return seqs, targets

    def _corrupt_target_clause(self, tgt: list[int], trap_ratio: float = 0.08) -> tuple[list[int], list[int]]:
        """以字頻均衡採樣注入真實同音陷阱（短句 1..2 處，長段落 ~6..10% 上限 16 處）。"""
        out = list(tgt)
        lbl = [1] * len(tgt)
        n = len(tgt)
        trap_slots: list[tuple[int, list[int]]] = []

        i = 0
        while i < n:
            if i + 1 < n and (tgt[i], tgt[i + 1]) in self.word_trap_2:
                alt = self.py_rng.choice(self.word_trap_2[(tgt[i], tgt[i + 1])])
                trap_slots.append((i, [alt[0], alt[1]]))
                i += 2
                continue
            if tgt[i] in self.hub_probs and self.py_rng.random() < self.hub_accept[tgt[i]]:
                ids, wts = self.hub_probs[tgt[i]]
                trap_slots.append((i, [self.py_rng.choices(ids, weights=wts, k=1)[0]]))
            i += 1

        if n <= 24:
            n_target = self.py_rng.randint(1, min(2, max(1, n // 4)))
        else:
            est = max(2, int(round(n * trap_ratio)))
            n_target = self.py_rng.randint(max(2, est // 2), min(16, max(2, est)))

        injected = 0
        if trap_slots and self.py_rng.random() < 0.80:
            self.py_rng.shuffle(trap_slots)
            for pos, rep in trap_slots[:n_target]:
                if pos + len(rep) <= n and all(lbl[pos + k] == 1 for k in range(len(rep))):
                    for k, rc in enumerate(rep):
                        if out[pos + k] != rc:
                            out[pos + k] = rc
                            lbl[pos + k] = 0
                    injected += 1

        cand_pos = [p for p in range(n) if lbl[p] == 1 and self.homo_len[out[p]] >= 2]
        self.py_rng.shuffle(cand_pos)
        for p in cand_pos:
            if injected >= n_target:
                break
            dc = self._sample_homo_distractor(out[p])
            if dc != out[p]:
                out[p] = dc
                lbl[p] = 0
                injected += 1

        return out, lbl

    def sample_critic_twin_batch(
        self, n_pairs: int, split: str = "train"
    ) -> tuple[list[list[int]], list[list[int]], list[tuple[int, int]], list[list[int]]]:
        """回傳成對之 256-token 滿載 (clean_seqs, bad_seqs, tgt_ranges, bad_token_labels[1=clean,0=err])。"""
        cls, off, blk, n_cls = (
            (self.tr_cls, self.tr_off, self.tr_blk, self.n_tr)
            if split == "train"
            else (self.va_cls, self.va_off, self.va_blk, self.n_va)
        )
        max_toks = self.max_seq_len - 2
        rand_d = split == "train"
        clean_seqs: list[list[int]] = []
        bad_seqs: list[list[int]] = []
        ranges: list[tuple[int, int]] = []
        bad_lbls: list[list[int]] = []
        attempts = 0
        while len(clean_seqs) < n_pairs and attempts < n_pairs * 4:
            attempts += 1
            if split == "train":
                para = self.sample_packed_exact_256(cls, off, blk, n_cls, target_tokens=max_toks, rand_delim=rand_d)
            else:
                para = self.sample_packed_paragraph(
                    cls, off, blk, n_cls, max_tokens=max_toks, cold_prob=0.20, rand_delim=rand_d
                )
            cpara, blbl = self._corrupt_target_clause(para)
            if all(v == 1 for v in blbl):
                continue
            sg = [BOS_ID] + para + [EOS_ID]
            sb = [BOS_ID] + cpara + [EOS_ID]
            clean_seqs.append(sg)
            bad_seqs.append(sb)
            ranges.append((1, len(sg) - 1))
            bad_lbls.append(blbl)
        return clean_seqs, bad_seqs, ranges, bad_lbls

    def sample_pos_batch(self, bsz: int) -> tuple[list[list[int]], list[int], list[int], list[int]]:
        """6 大詞性類別均衡採樣，回傳 (seqs, span_pos_idx, coarse_pos, role_masks)。"""
        per_cls = max(1, bsz // 6)
        chosen_rec_idxs: list[int] = []
        for cid in range(6):
            pool = self.pos_tr_by_cls[cid]
            if len(pool) == 0:
                continue
            take = self.rng.integers(0, len(pool), size=per_cls)
            chosen_rec_idxs.extend(pool[take].tolist())
        while len(chosen_rec_idxs) < bsz:
            cid = self.py_rng.randrange(6)
            pool = self.pos_tr_by_cls[cid]
            if len(pool) > 0:
                chosen_rec_idxs.append(int(pool[int(self.rng.integers(0, len(pool)))]))
        chosen_rec_idxs = chosen_rec_idxs[:bsz]

        seqs: list[list[int]] = []
        span_positions: list[int] = []
        coarse_y: list[int] = []
        role_y: list[int] = []
        for ridx in chosen_rec_idxs:
            ci = int(self.pos_tr_ci[ridx])
            st = int(self.pos_tr_st[ridx])
            ed = int(self.pos_tr_ed[ridx])
            tgt = self._get_clause(self.tr_cls, self.tr_off, ci)
            if ed > len(tgt):
                continue
            masked_tgt = tgt[:st] + [self.span_id] + tgt[ed:]
            prefix = self._get_prefix_tokens(self.tr_cls, self.tr_off, self.tr_blk, ci, max_prev=self.py_rng.randint(0, 2), max_chars=96, rand_delim=True)
            if prefix:
                d = self._pick_delim(True)
                if d is not None:
                    prefix = prefix + [d]
            max_t = self.max_seq_len - 2
            if len(prefix) + len(masked_tgt) > max_t:
                prefix = prefix[-(max(0, max_t - len(masked_tgt))):]
            seq = [BOS_ID] + prefix + masked_tgt + [EOS_ID]
            sp_pos = 1 + len(prefix) + st
            if sp_pos >= len(seq) - 1 or len(seq) > self.max_seq_len:
                continue
            seqs.append(seq)
            span_positions.append(sp_pos)
            coarse_y.append(int(self.pos_tr_pos[ridx]))
            role_y.append(int(self.pos_tr_role[ridx]))
        return seqs, span_positions, coarse_y, role_y

    def pack_seqs(self, seqs: list[list[int]], device: torch.device) -> torch.Tensor:
        max_l = max(len(s) for s in seqs)
        arr = np.full((len(seqs), max_l), PAD_ID, dtype=np.int64)
        for bi, s in enumerate(seqs):
            arr[bi, : len(s)] = s
        return torch.from_numpy(arr).to(device, non_blocking=True)


# ── 驗證與 Probe 評測 ──────────────────────────────────────────────────────────

@torch.no_grad()
def evaluate_all(
    model: RuhIBiSemEncoder,
    dl: BiSemDataLoader,
    probe_path: Path,
    device: torch.device,
    amp_dtype: torch.dtype,
    n_val_batches: int = 24,
) -> dict[str, Any]:
    model.eval()
    homo_mat_t = torch.from_numpy(dl.homo_mat).to(device)
    homo_len_t = torch.from_numpy(dl.homo_len).to(device)

    # 1. val_phone_mlm_acc
    mlm_correct = 0
    mlm_total = 0
    for _ in range(n_val_batches):
        seqs, targs = dl.sample_mlm_batch(32, split="val")
        if not seqs:
            continue
        inp = dl.pack_seqs(seqs, device)
        with torch.amp.autocast("cuda", dtype=amp_dtype):
            h = model.encode(inp)
        pos_b, pos_l, gold_ids = [], [], []
        for bi, pairs in enumerate(targs):
            for p, g in pairs:
                pos_b.append(bi)
                pos_l.append(p)
                gold_ids.append(g)
        if not gold_ids:
            continue
        h_sel = h[torch.tensor(pos_b, device=device), torch.tensor(pos_l, device=device)]
        logits = model.mlm_logits(h_sel).float()
        g_t = torch.tensor(gold_ids, dtype=torch.long, device=device)
        cand_ids = homo_mat_t[g_t]  # [N, 24]
        cand_len = homo_len_t[g_t]  # [N]
        cand_logits = logits.gather(-1, cand_ids)
        slot_idx = torch.arange(24, device=device).unsqueeze(0)
        cand_logits = cand_logits.masked_fill(slot_idx >= cand_len.unsqueeze(1), -1e9)
        preds = cand_logits.argmax(dim=-1)
        mlm_correct += int((preds == 0).sum().item())
        mlm_total += len(gold_ids)

    # 2. val_critic_pair_acc & tok F1 (於 val_clauses 上建立乾淨 vs 陷阱雙胞胎)
    pair_wins = 0
    pair_tot = 0
    tp = fp = fn = 0
    for _ in range(n_val_batches):
        # 取一批 corrupt 雙胞胎
        c_seqs_good = []
        c_seqs_bad = []
        c_ranges = []
        bad_labels = []
        raw_idxs = dl.rng.integers(0, dl.n_va, size=64)
        for raw_ci in raw_idxs:
            if len(c_seqs_good) >= 24:
                break
            ci = int(raw_ci)
            tgt = dl._get_clause(dl.va_cls, dl.va_off, ci)
            if len(tgt) < 4:
                continue
            ctgt, blbl = dl._corrupt_target_clause(tgt)
            if all(v == 1 for v in blbl):
                continue
            prefix = dl._get_prefix_tokens(dl.va_cls, dl.va_off, dl.va_blk, ci, max_prev=2, max_chars=96)
            if prefix and dl.comma_id > 3:
                prefix = prefix + [dl.comma_id]
            max_t = dl.max_seq_len - 2
            if len(prefix) + len(tgt) > max_t:
                prefix = prefix[-(max(0, max_t - len(tgt))):]
            sg = ([BOS_ID] + prefix + tgt + [EOS_ID])[: dl.max_seq_len]
            sb = ([BOS_ID] + prefix + ctgt + [EOS_ID])[: dl.max_seq_len]
            t_start = 1 + len(prefix)
            t_end = min(len(sg) - 1, t_start + len(tgt))
            c_seqs_good.append(sg)
            c_seqs_bad.append(sb)
            c_ranges.append((t_start, t_end))
            bad_labels.append(blbl[: t_end - t_start])
        if not c_seqs_good:
            continue
        inp_g = dl.pack_seqs(c_seqs_good, device)
        inp_b = dl.pack_seqs(c_seqs_bad, device)
        with torch.amp.autocast("cuda", dtype=amp_dtype):
            lg = model.critic_logits(model.encode(inp_g)).float()
            lb = model.critic_logits(model.encode(inp_b)).float()
        sg_prob = F.logsigmoid(lg)
        sb_prob = F.logsigmoid(lb)
        for bi, (st, ed) in enumerate(c_ranges):
            sc_g = float(sg_prob[bi, st:ed].sum().item())
            sc_b = float(sb_prob[bi, st:ed].sum().item())
            if sc_g > sc_b:
                pair_wins += 1
            pair_tot += 1
            pred_err = (lb[bi, st:ed] < 0.0).tolist()
            true_err = [v == 0 for v in bad_labels[bi]]
            for pe, te in zip(pred_err, true_err):
                if pe and te:
                    tp += 1
                elif pe and not te:
                    fp += 1
                elif not pe and te:
                    fn += 1

    tok_f1 = (2 * tp) / max(1, 2 * tp + fp + fn)

    # 3. val_oov_pos_acc & role_f1（30,691 筆詞形完全未見詞，評估前 3000 筆均衡樣本以控時）
    oov_seqs, oov_sp, oov_cy, oov_ry = [], [], [], []
    # 每類取最多 500 筆確定性樣本
    cls_seen = Counter()
    for ridx in range(len(dl.pos_va_ci)):
        cid = int(dl.pos_va_pos[ridx])
        if cls_seen[cid] >= 500:
            continue
        ci = int(dl.pos_va_ci[ridx])
        st = int(dl.pos_va_st[ridx])
        ed = int(dl.pos_va_ed[ridx])
        tgt = dl._get_clause(dl.tr_cls, dl.tr_off, ci)
        if ed > len(tgt):
            continue
        masked_tgt = tgt[:st] + [dl.span_id] + tgt[ed:]
        prefix = dl._get_prefix_tokens(dl.tr_cls, dl.tr_off, dl.tr_blk, ci, max_prev=1, max_chars=80)
        if prefix and dl.comma_id > 3:
            prefix = prefix + [dl.comma_id]
        max_t = dl.max_seq_len - 2
        if len(prefix) + len(masked_tgt) > max_t:
            prefix = prefix[-(max(0, max_t - len(masked_tgt))):]
        seq = [BOS_ID] + prefix + masked_tgt + [EOS_ID]
        sp_pos = 1 + len(prefix) + st
        if sp_pos >= len(seq) - 1 or len(seq) > dl.max_seq_len:
            continue
        oov_seqs.append(seq)
        oov_sp.append(sp_pos)
        oov_cy.append(cid)
        oov_ry.append(int(dl.pos_va_role[ridx]))
        cls_seen[cid] += 1

    oov_corr = 0
    oov_per_cls_corr = Counter()
    oov_per_cls_tot = Counter()
    role_tp = role_fp = role_fn = 0
    for start in range(0, len(oov_seqs), 64):
        end = min(len(oov_seqs), start + 64)
        inp = dl.pack_seqs(oov_seqs[start:end], device)
        with torch.amp.autocast("cuda", dtype=amp_dtype):
            h = model.encode(inp)
        sp_t = torch.tensor(oov_sp[start:end], dtype=torch.long, device=device)
        b_t = torch.arange(end - start, device=device)
        sp_logits = model.span_logits(h[b_t, sp_t]).float()
        pos_pred = sp_logits[:, :6].argmax(dim=-1).tolist()
        role_pred = (sp_logits[:, 6:] > 0.0).tolist()
        for k, (pr, cy, ry, rpred) in enumerate(zip(pos_pred, oov_cy[start:end], oov_ry[start:end], role_pred)):
            oov_per_cls_tot[cy] += 1
            if pr == cy:
                oov_corr += 1
                oov_per_cls_corr[cy] += 1
            for b in range(10):
                tb = bool((ry >> b) & 1)
                pb = bool(rpred[b])
                if tb and pb:
                    role_tp += 1
                elif pb and not tb:
                    role_fp += 1
                elif tb and not pb:
                    role_fn += 1

    oov_pos_acc = oov_corr / max(1, len(oov_seqs))
    oov_role_f1 = (2 * role_tp) / max(1, 2 * role_tp + role_fp + role_fn)

    # 4. bisem_probe_suite.json 非盲測實戰探針
    probe_stats: dict[str, Any] = {}
    if probe_path.is_file():
        suite = json.loads(probe_path.read_text(encoding="utf-8"))

        def score_critic_pairs(texts: list[tuple[str, str, str]]) -> float:
            wins = 0
            all_seqs = []
            spans = []
            for pfx, g_txt, b_txt in texts:
                pids = [dl.c2i.get(c, UNK_ID) for c in pfx]
                gids = [dl.c2i.get(c, UNK_ID) for c in g_txt]
                bids = [dl.c2i.get(c, UNK_ID) for c in b_txt]
                sg = ([BOS_ID] + pids + gids + [EOS_ID])[: dl.max_seq_len]
                sb = ([BOS_ID] + pids + bids + [EOS_ID])[: dl.max_seq_len]
                st = 1 + len(pids)
                ed = min(len(sg) - 1, st + len(gids))
                all_seqs.extend([sg, sb])
                spans.append((st, ed))
            inp = dl.pack_seqs(all_seqs, device)
            with torch.amp.autocast("cuda", dtype=amp_dtype):
                sc = F.logsigmoid(model.critic_logits(model.encode(inp)).float())
            for i, (st, ed) in enumerate(spans):
                if float(sc[2 * i, st:ed].sum().item()) > float(sc[2 * i + 1, st:ed].sum().item()):
                    wins += 1
            return wins / max(1, len(texts))

        def score_mlm_diff_pairs(texts: list[tuple[str, str, str]]) -> float:
            wins = 0
            seqs = []
            meta = []
            for pfx, g_txt, b_txt in texts:
                pids = [dl.c2i.get(c, UNK_ID) for c in pfx]
                gids = [dl.c2i.get(c, UNK_ID) for c in g_txt]
                bids = [dl.c2i.get(c, UNK_ID) for c in b_txt]
                diffs = [idx for idx, (cg, cb) in enumerate(zip(gids, bids)) if cg != cb]
                if not diffs:
                    continue
                masked = list(gids)
                for d_i in diffs:
                    masked[d_i] = dl.mask_id
                seq = ([BOS_ID] + pids + masked + [EOS_ID])[: dl.max_seq_len]
                st = 1 + len(pids)
                seqs.append(seq)
                meta.append((st, diffs, gids, bids))
            if not seqs:
                return 0.0
            inp = dl.pack_seqs(seqs, device)
            with torch.amp.autocast("cuda", dtype=amp_dtype):
                lp = F.log_softmax(model.mlm_logits(model.encode(inp)).float(), dim=-1)
            for bi, (st, diffs, gids, bids) in enumerate(meta):
                sg = sum(float(lp[bi, st + d_i, gids[d_i]]) for d_i in diffs if st + d_i < lp.size(1))
                sb = sum(float(lp[bi, st + d_i, bids[d_i]]) for d_i in diffs if st + d_i < lp.size(1))
                if sg > sb:
                    wins += 1
            return wins / len(meta)

        cc_pairs = [("", r["good"], r["bad"]) for r in suite["construction_contrast_pairs"]]
        xp_pairs = [(r["prefix"], r["good"], r["bad"]) for r in suite["cross_sentence_pronoun_cases"]]
        xp_nopfx = [("", r["good"], r["bad"]) for r in suite["cross_sentence_pronoun_cases"]]

        # OOV 探針詞性（單句與 4 句貝氏聚合）
        pos_name_to_id = {
            "NOUN_INANIMATE": 0, "NOUN_HUMAN": 1, "NOUN_ANIMAL": 2,
            "VERB": 3, "ADJ_STATIVE": 4, "ADV_FUNC": 5,
        }
        oov_cases = suite["oov_pos_probe_cases"]
        p_seqs, p_sps = [], []
        for oc in oov_cases:
            w, sent = oc["word"], oc["sentence"]
            idx_w = sent.find(w)
            assert idx_w >= 0
            pids = (
                [BOS_ID]
                + [dl.c2i.get(c, UNK_ID) for c in sent[:idx_w]]
                + [dl.span_id]
                + [dl.c2i.get(c, UNK_ID) for c in sent[idx_w + len(w) :]]
                + [EOS_ID]
            )
            p_seqs.append(pids)
            p_sps.append(1 + idx_w)
        inp_p = dl.pack_seqs(p_seqs, device)
        with torch.amp.autocast("cuda", dtype=amp_dtype):
            sp_h = model.encode(inp_p)[torch.arange(len(p_seqs), device=device), torch.tensor(p_sps, device=device)]
            sp_out = model.span_logits(sp_h).float()
        pos_logp = F.log_softmax(sp_out[:, :6], dim=-1).cpu().numpy()

        sent_ok = 0
        sent_tot = 0
        by_word_logp: dict[str, np.ndarray] = defaultdict(lambda: np.zeros(6, dtype=np.float64))
        word_gold: dict[str, str] = {}
        for oc, lp in zip(oov_cases, pos_logp):
            cpos = oc["coarse_pos"]
            word_gold[oc["word"]] = cpos
            by_word_logp[oc["word"]] += lp
            pred_id = int(np.argmax(lp))
            sent_tot += 1
            if cpos == "NOUN_VERB_DUAL":
                if pred_id in (0, 3):
                    sent_ok += 1
            elif pred_id == pos_name_to_id[cpos]:
                sent_ok += 1

        word_single_ok = 0
        word_single_tot = 0
        dual_nv_mass = 0.0
        for w, agg_lp in by_word_logp.items():
            gpos = word_gold[w]
            # softmax over aggregated logps (mean logp)
            prob = np.exp((agg_lp / 4.0) - np.max(agg_lp / 4.0))
            prob /= np.sum(prob)
            if gpos == "NOUN_VERB_DUAL":
                dual_nv_mass = float(prob[0] + prob[3])
            else:
                word_single_tot += 1
                if int(np.argmax(agg_lp)) == pos_name_to_id[gpos]:
                    word_single_ok += 1

        probe_stats = {
            "construction_acc": round(score_critic_pairs(cc_pairs), 4),
            "construction_mlm_diff_acc": round(score_mlm_diff_pairs(cc_pairs), 4),
            "cross_pronoun_with_prefix_acc": round(score_critic_pairs(xp_pairs), 4),
            "cross_pronoun_no_prefix_acc": round(score_critic_pairs(xp_nopfx), 4),
            "cross_pronoun_mlm_diff_with_prefix_acc": round(score_mlm_diff_pairs(xp_pairs), 4),
            "cross_pronoun_mlm_diff_no_prefix_acc": round(score_mlm_diff_pairs(xp_nopfx), 4),
            "oov_probe_sent_acc": round(sent_ok / max(1, sent_tot), 4),
            "oov_probe_bayes_word_acc": round(word_single_ok / max(1, word_single_tot), 4),
            "oov_probe_bayes_words": f"{word_single_ok}/{word_single_tot}",
            "oov_probe_dual_zixiao_nv_mass": round(dual_nv_mass, 4),
        }

    model.train()
    return {
        "val_phone_mlm_acc": round(mlm_correct / max(1, mlm_total), 4),
        "val_critic_pair_acc": round(pair_wins / max(1, pair_tot), 4),
        "val_critic_tok_f1": round(tok_f1, 4),
        "val_oov_pos_acc": round(oov_pos_acc, 4),
        "val_oov_role_f1": round(oov_role_f1, 4),
        "val_oov_pos_by_cls": {
            str(k): round(oov_per_cls_corr[k] / max(1, oov_per_cls_tot[k]), 3) for k in range(6)
        },
        "probe": probe_stats,
    }


# ── 自檢 (--self-test) ───────────────────────────────────────────────────────

def run_self_test() -> int:
    print("[self-test] 啟動 RuhI-BiSem 模型雙向張量、三合一損失與 GLMB0001 格式自檢...", flush=True)
    cfg = dict(PRESETS["tiny"])
    cfg["vocab_size"] = 64
    vocab = ["<pad>", "<bos>", "<eos>", "<unk>"] + [f"c{i}" for i in range(58)] + ["[SPAN]", "[MASK]"]
    assert len(vocab) == 64

    model = RuhIBiSemEncoder(cfg)
    bsz, seq_len = 4, 16
    inp = torch.randint(4, 62, (bsz, seq_len))
    inp[:, 0] = BOS_ID
    inp[:, -1] = EOS_ID
    inp[:, -3:] = PAD_ID
    inp[0, 5] = 62  # [SPAN]
    inp[1, 6] = 63  # [MASK]

    h = model.encode(inp)
    mlm_l = model.mlm_logits(h[1:2, 6])
    crit_l = model.critic_logits(h)
    span_l = model.span_logits(h[0:1, 5])

    loss_mlm = F.cross_entropy(mlm_l, torch.tensor([10]))
    loss_crit = F.binary_cross_entropy_with_logits(crit_l[:, 1:10], torch.ones((bsz, 9)))
    loss_pos = F.cross_entropy(span_l[:, :6], torch.tensor([2])) + F.binary_cross_entropy_with_logits(
        span_l[:, 6:], torch.zeros((1, 10))
    )
    tot_loss = loss_mlm + loss_crit + loss_pos
    assert torch.isfinite(tot_loss)
    tot_loss.backward()
    assert model.tok_emb.weight.grad is not None and float(model.tok_emb.weight.grad.abs().sum()) > 0.0
    assert model.critic_head[0].weight.grad is not None and float(model.critic_head[0].weight.grad.abs().sum()) > 0.0
    assert model.span_pos_head[0].weight.grad is not None and float(model.span_pos_head[0].weight.grad.abs().sum()) > 0.0

    tensors = model.export_numpy_tensors()
    with tempfile.TemporaryDirectory() as td:
        for qk in ("q8", "q4k"):
            p = Path(td) / f"tiny_{qk}.glmb"
            m = write_glmb0001(p, vocab, cfg, tensors, quant_kind=qk)
            assert m["bytes"] % 8 == 0
            r = read_glmb0001(p)
            assert r["vocab"] == vocab
            assert np.allclose(r["heads"]["critic_w2"], tensors["critic_w2"], atol=1e-6)
            assert np.allclose(r["heads"]["span_b2"], tensors["span_b2"], atol=1e-6)
            cos = float(
                np.sum(r["layers"][0]["wq"] * tensors["layers.0.wq"])
                / (np.linalg.norm(r["layers"][0]["wq"]) * np.linalg.norm(tensors["layers.0.wq"]))
            )
            assert cos > 0.98, f"{qk} cos={cos}"
            print(f"  [ok] GLMB0001 ({qk}): {m['bytes']} B, layer0.wq cos={cos:.5f}", flush=True)

    print("[self-test] PASS! 雙向掩碼、三頭反向傳播與 GLMB0001 讀寫驗證全部通過。", flush=True)
    return 0


# ── 主訓練迴圈 ───────────────────────────────────────────────────────────────

def run_train(args: argparse.Namespace) -> int:
    assert torch.cuda.is_available(), "CUDA GPU is required for train_bisem_analyst.py"
    device = torch.device("cuda")
    torch.set_float32_matmul_precision("high")
    torch.manual_seed(args.seed)
    np.random.seed(args.seed)

    out_dir = Path(args.out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)
    cfg = dict(PRESETS[args.preset])
    dl = BiSemDataLoader(Path(args.data_dir), seed=args.seed, max_seq_len=cfg["max_seq_len"])
    cfg["vocab_size"] = dl.vocab_size

    homo_mat_t = torch.from_numpy(dl.homo_mat).to(device)
    homo_len_t = torch.from_numpy(dl.homo_len).to(device)
    slot_idx_t = torch.arange(24, device=device).unsqueeze(0)

    model = RuhIBiSemEncoder(cfg).to(device)
    n_params = sum(p.numel() for p in model.parameters())
    print(
        f"[train] preset={args.preset}, params={n_params:,} ({n_params/1e6:.2f}M), "
        f"device={torch.cuda.get_device_name(0)}",
        flush=True,
    )

    use_bf16 = bool(torch.cuda.is_bf16_supported())
    amp_dtype = torch.bfloat16 if use_bf16 else torch.float16
    optimizer = torch.optim.AdamW(
        model.parameters(),
        lr=args.lr,
        betas=(0.9, 0.95),
        weight_decay=args.weight_decay,
    )

    ckpt_path = out_dir / f"ckpt_{args.preset}.pt"
    start_step = 0
    best_score = -1.0
    if args.resume and ckpt_path.is_file():
        ck = torch.load(ckpt_path, map_location=device, weights_only=False)
        model.load_state_dict(ck["model"])
        optimizer.load_state_dict(ck["optimizer"])
        start_step = int(ck["step"])
        best_score = float(ck.get("best_score", -1.0))
        print(f"[resume] 自 step={start_step} 恢復訓練 (best_score={best_score:.4f})", flush=True)
    elif args.warm_start_emb and Path(args.warm_start_emb).is_file():
        wck = torch.load(args.warm_start_emb, map_location="cpu", weights_only=False)
        wvocab = wck["vocab"]
        wemb = wck["model"]["tok_emb.weight"]
        assert wvocab[:7200] == dl.vocab[:7200], "warm-start vocab[:7200] mismatch"
        assert tuple(wemb.shape) == (7200, cfg["d_model"]), f"warm-start shape mismatch: {wemb.shape}"
        with torch.no_grad():
            model.tok_emb.weight.data[:7200].copy_(wemb.to(dtype=model.tok_emb.weight.dtype, device=device))
            mean_e = model.tok_emb.weight.data[:7200].mean(dim=0, keepdim=True)
            extra = dl.vocab_size - 7200
            if extra > 0:
                noise = torch.randn((extra, cfg["d_model"]), device=device, dtype=model.tok_emb.weight.dtype) * 0.02
                model.tok_emb.weight.data[7200:].copy_(mean_e + noise)
        print(f"[warm-start] 已承繼純自研 tok_emb[:7200] 自 {args.warm_start_emb}", flush=True)

    def get_lr(step: int) -> float:
        if step < args.warmup_steps:
            return args.lr * (step + 1) / max(1, args.warmup_steps)
        prog = min(1.0, (step - args.warmup_steps) / max(1, args.total_steps - args.warmup_steps))
        return args.lr * (0.1 + 0.9 * 0.5 * (1.0 + math.cos(math.pi * prog)))

    mlm_bs = max(4, args.batch_size // 2)
    crit_pairs = max(4, args.batch_size // 4)
    pos_bs = args.pos_batch_size

    def fetch_micro():
        m_seqs, m_targs = dl.sample_mlm_batch(mlm_bs, split="train")
        c_clean, c_bad, c_ranges, c_blbls = dl.sample_critic_twin_batch(crit_pairs, split="train")
        p_seqs, p_sp, p_cy, p_ry = dl.sample_pos_batch(pos_bs)
        return (m_seqs, m_targs, c_clean, c_bad, c_ranges, c_blbls, p_seqs, p_sp, p_cy, p_ry)

    torch.cuda.reset_peak_memory_stats(device)
    t_start = time.monotonic()
    t_log = t_start
    toks_processed = 0

    model.train()
    with ThreadPoolExecutor(max_workers=1) as pool:
        for step in range(start_step, args.max_steps):
            lr_cur = get_lr(step)
            for pg in optimizer.param_groups:
                pg["lr"] = lr_cur
            optimizer.zero_grad(set_to_none=True)

            l_mlm_acc = l_crit_acc = l_pos_acc = l_tot_acc = 0.0
            pref_fut = pool.submit(fetch_micro)
            for micro in range(args.grad_accum):
                m_seqs, m_targs, c_clean, c_bad, c_ranges, c_blbls, p_seqs, p_sp, p_cy, p_ry = pref_fut.result()
                if micro + 1 < args.grad_accum:
                    pref_fut = pool.submit(fetch_micro)

                nm, npair, npos = len(m_seqs), len(c_clean), len(p_seqs)
                inp1 = dl.pack_seqs(m_seqs + c_clean + c_bad, device)
                inp2 = dl.pack_seqs(p_seqs, device)
                toks_processed += int(inp1.numel()) + int((inp2 != PAD_ID).sum().item())

                with torch.amp.autocast("cuda", dtype=amp_dtype):
                    # 精確 256 零填充，has_pad=False 啟用原生 FlashAttention-2
                    h_all1 = model.encode(inp1, has_pad=False)

                    # 1. Phoneme-Constrained MLM + 0.15x full MLM
                    h_m = h_all1[:nm]
                    mb, ml, mg = [], [], []
                    for bi, pairs in enumerate(m_targs):
                        for p, g in pairs:
                            mb.append(bi)
                            ml.append(p)
                            mg.append(g)
                    h_m_sel = h_m[torch.tensor(mb, device=device), torch.tensor(ml, device=device)]
                    logits_m = model.mlm_logits(h_m_sel).float()
                    g_t = torch.tensor(mg, dtype=torch.long, device=device)
                    cand_ids = homo_mat_t[g_t]
                    cand_len = homo_len_t[g_t]
                    cand_logits = logits_m.gather(-1, cand_ids).masked_fill(slot_idx_t >= cand_len.unsqueeze(1), -1e9)
                    loss_phone = F.cross_entropy(cand_logits, torch.zeros_like(g_t))
                    loss_full = F.cross_entropy(logits_m, g_t)
                    loss_mlm = loss_phone + 0.15 * loss_full

                    # 2. HomophoneCritic（滿載段落 Twin-Pair + trap-normalized Pairwise Margin）
                    h_clean = h_all1[nm : nm + npair]
                    h_bad = h_all1[nm + npair :]
                    raw_clean = model.critic_logits(h_clean).float()
                    raw_bad = model.critic_logits(h_bad).float()
                    lg_clean = F.logsigmoid(raw_clean)
                    lg_bad = F.logsigmoid(raw_bad)

                    sc_clean_list = []
                    sc_bad_list = []
                    n_traps_list = []
                    tok_clean_logits = []
                    tok_untouched_logits = []
                    tok_corrupt_logits = []
                    for bi, ((st, ed), blbl) in enumerate(zip(c_ranges, c_blbls)):
                        sc_clean_list.append(lg_clean[bi, st:ed].sum())
                        sc_bad_list.append(lg_bad[bi, st:ed].sum())
                        tok_clean_logits.append(raw_clean[bi, st:ed])
                        rb = raw_bad[bi, st:ed]
                        bm = torch.tensor(blbl, dtype=torch.bool, device=device)
                        n_traps_list.append(int((~bm).sum().item()))
                        if bm.any():
                            tok_untouched_logits.append(rb[bm])
                        if (~bm).any():
                            tok_corrupt_logits.append(rb[~bm])

                    sc_clean_t = torch.stack(sc_clean_list)
                    sc_bad_t = torch.stack(sc_bad_list)
                    n_traps_t = torch.tensor(n_traps_list, dtype=torch.float32, device=device).clamp(min=1.0)
                    loss_pair = F.softplus(2.0 - (sc_clean_t - sc_bad_t) / n_traps_t.sqrt()).mean()

                    tc = torch.cat(tok_clean_logits)
                    loss_clean_bce = F.binary_cross_entropy_with_logits(tc, torch.ones_like(tc))
                    if tok_untouched_logits:
                        tu = torch.cat(tok_untouched_logits)
                        loss_untouched_bce = F.binary_cross_entropy_with_logits(tu, torch.ones_like(tu))
                    else:
                        loss_untouched_bce = tc.sum() * 0.0
                    if tok_corrupt_logits:
                        tb = torch.cat(tok_corrupt_logits)
                        loss_bad_bce = F.binary_cross_entropy_with_logits(tb, torch.zeros_like(tb))
                    else:
                        loss_bad_bce = tc.sum() * 0.0

                    loss_tok_bce = 0.5 * loss_clean_bce + 0.5 * loss_untouched_bce + 1.0 * loss_bad_bce
                    loss_crit = loss_tok_bce + 1.0 * loss_pair

                    # 3. MaskedSpanPosOntology（獨立緊實前向，權重提升至 1.0）
                    h_p = model.encode(inp2, has_pad=True)
                    p_sel = h_p[torch.arange(npos, device=device), torch.tensor(p_sp, dtype=torch.long, device=device)]
                    sp_out = model.span_logits(p_sel).float()
                    cy_t = torch.tensor(p_cy, dtype=torch.long, device=device)
                    ry_raw = np.asarray(p_ry, dtype=np.int64)
                    ry_bits = np.stack([((ry_raw >> b) & 1).astype(np.float32) for b in range(10)], axis=1)
                    ry_t = torch.from_numpy(ry_bits).to(device)
                    loss_pos = F.cross_entropy(sp_out[:, :6], cy_t) + F.binary_cross_entropy_with_logits(sp_out[:, 6:], ry_t)

                    loss_total = (loss_mlm + 1.5 * loss_crit + 1.0 * loss_pos) / args.grad_accum

                loss_total.backward()
                l_mlm_acc += float(loss_mlm.item()) / args.grad_accum
                l_crit_acc += float(loss_crit.item()) / args.grad_accum
                l_pos_acc += float(loss_pos.item()) / args.grad_accum
                l_tot_acc += float(loss_total.item())

            torch.nn.utils.clip_grad_norm_(model.parameters(), 1.0)
            optimizer.step()

            cur_step = step + 1
            if cur_step % args.log_every == 0 or cur_step == args.max_steps:
                now = time.monotonic()
                dt_win = max(1e-6, now - t_log)
                dt_all = max(1e-6, now - t_start)
                sps = (cur_step - start_step) / dt_all
                tps = toks_processed / dt_all
                vram_mb = torch.cuda.max_memory_allocated(device) / (1024.0 * 1024.0)
                print(
                    f"[step {cur_step:5d}/{args.total_steps}] tot={l_tot_acc:.4f} mlm={l_mlm_acc:.4f} "
                    f"crit={l_crit_acc:.4f} pos={l_pos_acc:.4f} lr={lr_cur:.2e} | "
                    f"{sps:.2f} step/s ({tps:,.0f} tok/s) vram={vram_mb:.0f} MiB ({dt_win:.1f}s)",
                    flush=True,
                )
                t_log = now

            if cur_step % args.eval_every == 0 or cur_step == args.max_steps:
                ev = evaluate_all(model, dl, Path(args.probe_suite), device, amp_dtype)
                score = 0.5 * ev["val_phone_mlm_acc"] + 0.3 * ev["val_critic_pair_acc"] + 0.2 * ev["val_oov_pos_acc"]
                if score > best_score:
                    best_score = score
                print(f"[val step {cur_step:5d}] {json.dumps(ev, ensure_ascii=False)}", flush=True)
                torch.save(
                    {
                        "step": cur_step,
                        "cfg": cfg,
                        "vocab": dl.vocab,
                        "best_score": best_score,
                        "model": model.state_dict(),
                        "optimizer": optimizer.state_dict(),
                        "last_eval": ev,
                    },
                    ckpt_path,
                )
                print(f"[ckpt] 已儲存 {ckpt_path}", flush=True)

    if args.export_weights:
        tensors = model.export_numpy_tensors()
        m_q8 = write_glmb0001(out_dir / f"{args.preset}_q8.glmb", dl.vocab, cfg, tensors, quant_kind="q8")
        m_q4 = write_glmb0001(out_dir / f"{args.preset}_q4k.glmb", dl.vocab, cfg, tensors, quant_kind="q4k")
        print(f"[export] Q8={m_q8} | Q4K={m_q4}", flush=True)

    return 0


def parse_args() -> argparse.Namespace:
    ap = argparse.ArgumentParser(description="RuhI BiSem-70M 全雙向語意分析師訓練器")
    ap.add_argument("--self-test", action="store_true")
    ap.add_argument("--data-dir", type=Path, default=DEFAULT_DATA_DIR)
    ap.add_argument("--probe-suite", type=Path, default=DEFAULT_PROBE_SUITE)
    ap.add_argument("--out-dir", type=Path, default=DEFAULT_OUT_DIR)
    ap.add_argument("--preset", choices=list(PRESETS.keys()), default="bisem70m")
    ap.add_argument("--batch-size", type=int, default=64)
    ap.add_argument("--grad-accum", type=int, default=2)
    ap.add_argument("--pos-batch-size", type=int, default=32)
    ap.add_argument("--lr", type=float, default=3e-4)
    ap.add_argument("--weight-decay", type=float, default=0.05)
    ap.add_argument("--warmup-steps", type=int, default=800)
    ap.add_argument("--total-steps", type=int, default=24000)
    ap.add_argument("--max-steps", type=int, default=1000)
    ap.add_argument("--eval-every", type=int, default=500)
    ap.add_argument("--log-every", type=int, default=100)
    ap.add_argument("--seed", type=int, default=20261217)
    ap.add_argument("--warm-start-emb", type=Path, default=None)
    ap.add_argument("--resume", action="store_true")
    ap.add_argument("--export-weights", action="store_true")
    return ap.parse_args()


def main() -> int:
    args = parse_args()
    if args.self_test:
        return run_self_test()
    return run_train(args)


if __name__ == "__main__":
    raise SystemExit(main())
