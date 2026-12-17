#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""
如喜（RuhI）Phase 2 層構式可分解 GOLD 語言模型訓練、蒸餾與量化匯出管線
(scripts/train_gold_hierarchical_lm.py)

依據 docs/RUHI_GOLD_HIERARCHICAL_LM_SPEC.md 實作：
1. --self-test-format：
   驗證 GLMH0001 (Q8PerRow & Q4KBlock32) 與 GLMF0001 二進位序列化、8-byte 對齊、
   FNV-1a payload 校驗、Q4_K nibble 打包解包與抗竄改偵測。
2. --stage pretrain：
   於 RTX 5070 Ti (BF16 + SDPA) 或 Colab H100/A100 預訓練 Layer 0 Master Core
   （standard ~22.6M 或 deep ~55.08M；支援 L2R / --r2l 逆向雙生），嚴格依
   --eval-hashes 進行 SHA-256 句段排重，絕不接觸 test.tsv / typing_tw.tsv，並匯出
   GLMH0001 Q8_0 與 Q4_K 雙規格權重。
3. --stage mbr-distill：
   以「Listwise-MBR + Forward-KL + 同音硬負樣本 Softplus Margin」三合一複合損失
   精調 Master Core，內建實戰對比監測群組。
4. --stage factors：
   於凍結 Master Core 上針對 Layer 1（lang::zh_TW, lang::zh_en_mixed）與
   Layer 2（domain::tech_doc, domain::civic_public, domain::literary_narrative）
   訓練高秩 LoRA（rank=16）並執行 SVD 拆解，匯出原生 GLMF0001 `.glmf` 低秩因子包。
"""
from __future__ import annotations

import argparse
from collections import Counter
import hashlib
import json
import math
import os
from pathlib import Path
import random
import re
import struct
import sys
import tempfile
import time
from typing import Any

import numpy as np

if sys.platform == "win32":
    try:
        sys.stdout.reconfigure(encoding="utf-8")
        sys.stderr.reconfigure(encoding="utf-8")
    except Exception:
        pass

SCRIPT_DIR = Path(__file__).resolve().parent
REPO_ROOT = SCRIPT_DIR.parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from train_neural_reranker import (  # noqa: E402
    BOS_ID,
    COMMON_PUNCT_CHARS,
    DEFAULT_FLAGS,
    EOS_ID,
    PAD_ID,
    RLNM_MAGIC,
    SPECIAL_TOKENS,
    UNK_ID,
    align8,
    build_char_vocab,
    char_levenshtein,
    fnv1a_64,
    quantize_per_row_int8,
)

GLMH_MAGIC = b"GLMH0001"
GLMH_VERSION = 1
GLMH_HEADER_BYTES = 128
GLMH_QUANT_Q8 = 0
GLMH_QUANT_Q4K = 1

GLMF_MAGIC = b"GLMF0001"
GLMF_VERSION = 1
GLMF_HEADER_BYTES = 36
GLMF_KIND_MAP = {
    "lang": 0,
    "domain": 1,
    "user_continual": 2,
}
GLMF_KIND_REV = {v: k for k, v in GLMF_KIND_MAP.items()}

Q4K_BLOCK_SIZE = 32
Q4K_PACKED_BYTES = 16

PROJ_ID_MAP = {
    "wq": 0,
    "wv": 1,
    "wo": 2,
    "w_down": 3,
}
PROJ_ID_REV = {v: k for k, v in PROJ_ID_MAP.items()}

MODEL_PRESETS = {
    "standard": {
        "d_model": 512,
        "n_layers": 6,
        "n_heads": 8,
        "d_ff": 1368,
        "max_seq_len": 256,
        "rope_theta": 10000.0,
        "rms_eps": 1e-5,
        "flags": DEFAULT_FLAGS,
    },
    "deep": {
        "d_model": 768,
        "n_layers": 7,
        "n_heads": 12,
        "d_ff": 2048,
        "max_seq_len": 256,
        "rope_theta": 10000.0,
        "rms_eps": 1e-5,
        "flags": DEFAULT_FLAGS,
    },
    "deep_xl": {
        "d_model": 768,
        "n_layers": 12,
        "n_heads": 12,
        "d_ff": 2560,
        "max_seq_len": 256,
        "rope_theta": 10000.0,
        "rms_eps": 1e-5,
        "flags": DEFAULT_FLAGS,
    },
}

KW_TECH = (
    "程式", "軟體", "硬體", "系統", "架構", "演算法", "模型", "資料", "網路", "伺服器",
    "晶片", "半導體", "處理器", "記憶體", "介面", "運算", "編譯", "框架", "函式", "模組",
    "設定", "參數", "效能", "偵測", "引擎", "測試", "版本", "開發", "檔案", "視窗",
    "執行", "技術", "工程", "科學", "物理", "化學", "數學", "量子", "人工", "機器",
    "神經", "向量", "矩陣", "像素", "解析度", "渲染", "排程", "語法", "字典", "詞庫",
)
KW_CIVIC = (
    "政府", "行政", "立法", "國會", "政策", "法案", "條例", "法律", "法院", "司法",
    "憲法", "選舉", "總統", "制度", "社會", "公民", "經濟", "金融", "市場", "銀行",
    "利率", "投資", "產業", "貿易", "國際", "外交", "國防", "教育", "醫療", "公共",
    "財政", "預算", "組織", "企業", "公司", "管理", "委員", "統計", "新聞", "國家",
    "人民", "城市", "社區", "環境", "交通", "醫院", "學校", "大學", "機構",
)
KW_LIT = (
    "心中", "內心", "靈魂", "命運", "孤獨", "寂寞", "溫柔", "悲傷", "快樂", "微笑",
    "眼淚", "記憶", "回憶", "時光", "歲月", "夢", "天空", "微風", "星", "月光",
    "風景", "森林", "大海", "海洋", "季節", "春天", "秋天", "冬天", "故事", "小說",
    "詩", "散文", "文學", "藝術", "音樂", "生命", "人生", "宇宙", "存在", "渴望",
    "彷彿", "猶豫", "輕輕", "靜靜", "慢慢", "忽然", "或許", "究竟", "夜晚", "眼睛",
)


# ── Q4_K Block-32 向量化量化 + GLMH0001 / GLMF0001 二進位讀寫 ────────────────

def quantize_matrix_q4_k(weight: np.ndarray) -> tuple[np.ndarray, np.ndarray]:
    """對 [R, C] 矩陣執行 Block-32 對稱 4-bit Q4_K 量化，與 ruhi-core/src/router/glmh.rs 位元級一致。"""
    w = np.asarray(weight, dtype=np.float32)
    if w.ndim != 2:
        raise ValueError(f"Expected 2D matrix, got shape={w.shape}")
    rows, cols = w.shape
    n_blocks = (cols + Q4K_BLOCK_SIZE - 1) // Q4K_BLOCK_SIZE
    pad_cols = n_blocks * Q4K_BLOCK_SIZE - cols
    if pad_cols > 0:
        w = np.pad(w, ((0, 0), (0, pad_cols)), mode="constant", constant_values=0.0)
    w_blk = w.reshape(rows, n_blocks, Q4K_BLOCK_SIZE)
    amax = np.max(np.abs(w_blk), axis=2)
    scales = np.where(amax > 1e-12, amax / np.float32(7.0), np.float32(1.0)).astype(np.float32)
    inv_scales = 1.0 / scales[:, :, None]
    scaled = w_blk * inv_scales
    # 與 Rust f32::round() (round-half-away-from-zero) 盡可能對齊
    q_signed = np.where(
        scaled >= 0.0,
        np.floor(scaled + 0.5),
        np.ceil(scaled - 0.5),
    )
    q_signed = np.clip(q_signed, -7, 7).astype(np.int16)
    nibbles = (q_signed + 8).astype(np.uint8)
    n0 = nibbles[:, :, 0::2]
    n1 = nibbles[:, :, 1::2]
    packed = ((n0 & 0x0F) | ((n1 & 0x0F) << 4)).astype(np.uint8).reshape(rows, n_blocks * Q4K_PACKED_BYTES)
    return packed, scales


def dequantize_matrix_q4_k(packed: np.ndarray, scales: np.ndarray, rows: int, cols: int) -> np.ndarray:
    n_blocks = (cols + Q4K_BLOCK_SIZE - 1) // Q4K_BLOCK_SIZE
    p = np.asarray(packed, dtype=np.uint8).reshape(rows, n_blocks, Q4K_PACKED_BYTES)
    sc = np.asarray(scales, dtype=np.float32).reshape(rows, n_blocks, 1)
    q0 = (p & 0x0F).astype(np.int32) - 8
    q1 = ((p >> 4) & 0x0F).astype(np.int32) - 8
    out_blk = np.empty((rows, n_blocks, Q4K_BLOCK_SIZE), dtype=np.float32)
    out_blk[:, :, 0::2] = q0.astype(np.float32) * sc
    out_blk[:, :, 1::2] = q1.astype(np.float32) * sc
    return out_blk.reshape(rows, n_blocks * Q4K_BLOCK_SIZE)[:, :cols]


def write_glmh0001(
    out_path: str | Path,
    vocab: list[str],
    cfg: dict[str, Any],
    tensors: dict[str, np.ndarray],
    quant_kind: str = "q8",
    corpus_fingerprint: int = 0,
) -> dict[str, Any]:
    """將詞表與權重序列化為 8-byte 對齊、含 FNV-1a 校驗之 GLMH0001 (`Q8PerRow` 或 `Q4KBlock32`) 檔。"""
    qkind_norm = quant_kind.strip().lower()
    if qkind_norm in ("q8", "q8_0", "q8perrow"):
        qkind_id = GLMH_QUANT_Q8
    elif qkind_norm in ("q4k", "q4_k", "q4kblock32"):
        qkind_id = GLMH_QUANT_Q4K
    else:
        raise ValueError(f"Unsupported quant_kind: {quant_kind}")

    vocab_size = len(vocab)
    d_model = int(cfg["d_model"])
    n_layers = int(cfg["n_layers"])
    n_heads = int(cfg["n_heads"])
    d_ff = int(cfg["d_ff"])
    max_seq_len = int(cfg["max_seq_len"])
    rope_theta = float(cfg.get("rope_theta", 10000.0))
    rms_eps = float(cfg.get("rms_eps", 1e-5))
    flags = int(cfg.get("flags", DEFAULT_FLAGS))

    if d_model % n_heads != 0 or (d_model // n_heads) % 2 != 0:
        raise ValueError(f"Invalid dims d_model={d_model}, n_heads={n_heads}")

    payload = bytearray()

    def append_aligned(raw: bytes) -> int:
        off = GLMH_HEADER_BYTES + len(payload)
        assert off % 8 == 0, f"Unaligned offset {off}"
        payload.extend(raw)
        pad = align8(len(raw)) - len(raw)
        if pad:
            payload.extend(b"\x00" * pad)
        return off

    def write_quant_matrix(mat: np.ndarray, expected_shape: tuple[int, int]) -> tuple[int, int]:
        arr = np.asarray(mat, dtype=np.float32)
        if arr.shape != expected_shape:
            raise ValueError(f"Shape mismatch: got {arr.shape}, expected {expected_shape}")
        if qkind_id == GLMH_QUANT_Q8:
            q, s = quantize_per_row_int8(arr)
            off_q = append_aligned(q.tobytes(order="C"))
            off_s = append_aligned(s.astype("<f4").tobytes(order="C"))
        else:
            p, s = quantize_matrix_q4_k(arr)
            off_q = append_aligned(p.tobytes(order="C"))
            off_s = append_aligned(s.astype("<f4").tobytes(order="C"))
        return off_q, off_s

    str_buf = bytearray()
    meta_buf = bytearray()
    for tok in vocab:
        tb = tok.encode("utf-8")
        meta_buf.extend(struct.pack("<II", len(str_buf), len(tb)))
        str_buf.extend(tb)
    off_vocab_meta = append_aligned(bytes(meta_buf))
    off_vocab_strings = append_aligned(bytes(str_buf))

    off_tok_emb_q, off_tok_emb_s = write_quant_matrix(tensors["tok_emb"], (vocab_size, d_model))
    norm_final = np.asarray(tensors["norm_final"], dtype="<f4")
    if norm_final.shape != (d_model,):
        raise ValueError(f"norm_final shape mismatch: {norm_final.shape}")
    off_norm_final = append_aligned(norm_final.tobytes(order="C"))

    off_layers = GLMH_HEADER_BYTES + len(payload)
    assert off_layers % 8 == 0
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
        an = np.asarray(tensors[f"layers.{li}.attn_norm"], dtype="<f4")
        fn = np.asarray(tensors[f"layers.{li}.ffn_norm"], dtype="<f4")
        if an.shape != (d_model,) or fn.shape != (d_model,):
            raise ValueError(f"Layer {li} norm shape mismatch")
        append_aligned(an.tobytes(order="C"))
        append_aligned(fn.tobytes(order="C"))
        for pname, expected_shape in layer_specs:
            write_quant_matrix(tensors[f"layers.{li}.{pname}"], expected_shape)

    payload_bytes = bytes(payload)
    payload_hash = fnv1a_64(payload_bytes)
    total_bytes = GLMH_HEADER_BYTES + len(payload_bytes)

    header = bytearray(GLMH_HEADER_BYTES)
    struct.pack_into(
        "<8sIIIIIIIIdQfI",
        header,
        0,
        GLMH_MAGIC,
        GLMH_VERSION,
        flags,
        vocab_size,
        d_model,
        n_layers,
        n_heads,
        d_ff,
        max_seq_len,
        rope_theta,
        corpus_fingerprint & 0xFFFFFFFFFFFFFFFF,
        rms_eps,
        qkind_id,
    )
    struct.pack_into(
        "<8Q",
        header,
        64,
        off_vocab_meta,
        off_vocab_strings,
        off_tok_emb_q,
        off_tok_emb_s,
        off_norm_final,
        off_layers,
        total_bytes,
        payload_hash,
    )

    out_p = Path(out_path)
    out_p.parent.mkdir(parents=True, exist_ok=True)
    with open(out_p, "wb") as f:
        f.write(header)
        f.write(payload_bytes)

    return {
        "path": str(out_p),
        "quant_kind": "q4k" if qkind_id == GLMH_QUANT_Q4K else "q8",
        "total_bytes": total_bytes,
        "mb": round(total_bytes / (1024.0 * 1024.0), 4),
        "vocab_size": vocab_size,
        "d_model": d_model,
        "n_layers": n_layers,
        "n_heads": n_heads,
        "d_ff": d_ff,
        "max_seq_len": max_seq_len,
        "payload_fnv64": f"{payload_hash:#018x}",
    }


def load_glmh_or_rlnm_numpy(path: str | Path) -> dict[str, Any]:
    raw = Path(path).read_bytes()
    if len(raw) < GLMH_HEADER_BYTES:
        raise ValueError("Header truncated")
    magic = raw[0:8]
    if magic not in (RLNM_MAGIC, GLMH_MAGIC):
        raise ValueError(f"Unsupported magic: {magic!r}")
    (
        _magic,
        ver,
        flags,
        vocab_size,
        d_model,
        n_layers,
        n_heads,
        d_ff,
        max_seq_len,
        rope_theta,
        corpus_fp,
        rms_eps,
        quant_kind,
    ) = struct.unpack_from("<8sIIIIIIIIdQfI", raw, 0)
    if ver != GLMH_VERSION:
        raise ValueError(f"Unsupported version: {ver}")
    if magic == RLNM_MAGIC and quant_kind != 0:
        raise ValueError(f"Invalid RLNM0001 reserved field: {quant_kind}")
    (
        off_vocab_meta,
        off_vocab_strings,
        off_tok_emb_q,
        off_tok_emb_s,
        off_norm_final,
        off_layers,
        total_bytes,
        payload_hash,
    ) = struct.unpack_from("<8Q", raw, 64)
    if total_bytes != len(raw):
        raise ValueError("Length mismatch")
    if fnv1a_64(raw[GLMH_HEADER_BYTES:]) != payload_hash:
        raise ValueError("Payload FNV-1a checksum mismatch")

    vocab: list[str] = []
    for i in range(vocab_size):
        s_off, s_len = struct.unpack_from("<II", raw, off_vocab_meta + i * 8)
        vocab.append(raw[off_vocab_strings + s_off : off_vocab_strings + s_off + s_len].decode("utf-8"))
    char_to_id = {tok: i for i, tok in enumerate(vocab) if i >= 4 and len(tok) == 1}

    def read_quant_at(q_off: int, s_off: int, rows: int, cols: int) -> np.ndarray:
        if quant_kind == GLMH_QUANT_Q8:
            q = np.frombuffer(raw, dtype=np.int8, count=rows * cols, offset=q_off).reshape(rows, cols)
            s = np.frombuffer(raw, dtype="<f4", count=rows, offset=s_off)
            return q.astype(np.float32) * s[:, None]
        if quant_kind == GLMH_QUANT_Q4K:
            nb = (cols + Q4K_BLOCK_SIZE - 1) // Q4K_BLOCK_SIZE
            p = np.frombuffer(raw, dtype=np.uint8, count=rows * nb * Q4K_PACKED_BYTES, offset=q_off)
            s = np.frombuffer(raw, dtype="<f4", count=rows * nb, offset=s_off)
            return dequantize_matrix_q4_k(p, s, rows, cols)
        raise ValueError(f"Unsupported quant_kind={quant_kind}")

    tok_emb = read_quant_at(off_tok_emb_q, off_tok_emb_s, vocab_size, d_model)
    norm_final = np.frombuffer(raw, dtype="<f4", count=d_model, offset=off_norm_final).copy()

    cur = off_layers
    layers = []
    for _ in range(n_layers):
        attn_norm = np.frombuffer(raw, dtype="<f4", count=d_model, offset=cur).copy()
        cur += align8(d_model * 4)
        ffn_norm = np.frombuffer(raw, dtype="<f4", count=d_model, offset=cur).copy()
        cur += align8(d_model * 4)
        ld = {"attn_norm": attn_norm, "ffn_norm": ffn_norm}
        for pname, (rows, cols) in [
            ("wq", (d_model, d_model)),
            ("wk", (d_model, d_model)),
            ("wv", (d_model, d_model)),
            ("wo", (d_model, d_model)),
            ("w_gate", (d_ff, d_model)),
            ("w_up", (d_ff, d_model)),
            ("w_down", (d_model, d_ff)),
        ]:
            if quant_kind == GLMH_QUANT_Q8:
                q_bytes = rows * cols
                s_floats = rows
            else:
                nb = (cols + Q4K_BLOCK_SIZE - 1) // Q4K_BLOCK_SIZE
                q_bytes = rows * nb * Q4K_PACKED_BYTES
                s_floats = rows * nb
            q_off = cur
            cur += align8(q_bytes)
            s_off = cur
            cur += align8(s_floats * 4)
            ld[pname] = read_quant_at(q_off, s_off, rows, cols)
        layers.append(ld)
    if cur != total_bytes:
        raise ValueError(f"Trailing/missing bytes in layer section: {cur} vs {total_bytes}")

    return {
        "cfg": {
            "flags": flags,
            "vocab_size": vocab_size,
            "d_model": d_model,
            "n_layers": n_layers,
            "n_heads": n_heads,
            "d_ff": d_ff,
            "max_seq_len": max_seq_len,
            "rope_theta": rope_theta,
            "corpus_fingerprint": corpus_fp,
            "rms_eps": rms_eps,
            "quant_kind": "q4k" if quant_kind == GLMH_QUANT_Q4K else "q8",
        },
        "vocab": vocab,
        "char_to_id": char_to_id,
        "tok_emb": tok_emb,
        "norm_final": norm_final,
        "layers": layers,
    }


def write_glmf0001(
    out_path: str | Path,
    d_model: int,
    n_layers: int,
    d_ff: int,
    factors: list[dict[str, Any]],
) -> dict[str, Any]:
    """序列化 GLMF0001 層構式低秩因子包，與 ruhi-core/src/router/glmh.rs 位元級一致。"""
    payload = bytearray()
    for fac in factors:
        id_bytes = str(fac["id"]).encode("utf-8")
        kind_str = str(fac["kind"]).strip().lower()
        kind_u8 = GLMF_KIND_MAP[kind_str]
        default_alpha = float(fac["default_alpha"])
        entries = fac["entries"]
        payload.extend(struct.pack("<HBBfI", len(id_bytes), kind_u8, 0, default_alpha, len(entries)))
        payload.extend(id_bytes)
        for ent in entries:
            u = np.asarray(ent["u"], dtype="<f4")
            s = np.asarray(ent["s"], dtype="<f4")
            vt = np.asarray(ent["vt"], dtype="<f4")
            rows, cols = ent["shape"]
            rank = int(s.shape[0])
            assert u.shape == (rows, rank) and vt.shape == (rank, cols)
            proj_id = PROJ_ID_MAP[ent["proj"]]
            payload.extend(struct.pack("<HHIII", int(ent["layer"]), proj_id, rows, cols, rank))
            payload.extend(u.tobytes(order="C"))
            payload.extend(s.tobytes(order="C"))
            payload.extend(vt.tobytes(order="C"))

    payload_bytes = bytes(payload)
    payload_hash = fnv1a_64(payload_bytes)
    header = struct.pack(
        "<8sIIIIIQ",
        GLMF_MAGIC,
        GLMF_VERSION,
        len(factors),
        int(d_model),
        int(n_layers),
        int(d_ff),
        payload_hash,
    )
    out_p = Path(out_path)
    out_p.parent.mkdir(parents=True, exist_ok=True)
    with open(out_p, "wb") as f:
        f.write(header)
        f.write(payload_bytes)
    return {
        "path": str(out_p),
        "bytes": len(header) + len(payload_bytes),
        "mb": round((len(header) + len(payload_bytes)) / (1024.0 * 1024.0), 4),
        "n_factors": len(factors),
        "payload_fnv64": f"{payload_hash:#018x}",
    }


def read_glmf0001(path: str | Path) -> dict[str, Any]:
    raw = Path(path).read_bytes()
    if len(raw) < GLMF_HEADER_BYTES or raw[:8] != GLMF_MAGIC:
        raise ValueError("Invalid GLMF0001 header")
    _m, ver, n_factors, d_model, n_layers, d_ff, phash = struct.unpack_from("<8sIIIIIQ", raw, 0)
    if ver != GLMF_VERSION:
        raise ValueError(f"Unsupported GLMF version {ver}")
    if fnv1a_64(raw[GLMF_HEADER_BYTES:]) != phash:
        raise ValueError("GLMF0001 checksum mismatch")
    cur = GLMF_HEADER_BYTES
    factors = []
    for _ in range(n_factors):
        id_len, kind_u8, _res, alpha, n_entries = struct.unpack_from("<HBBfI", raw, cur)
        cur += 12
        fid = raw[cur : cur + id_len].decode("utf-8")
        cur += id_len
        entries = []
        for _ in range(n_entries):
            layer, proj_id, rows, cols, rank = struct.unpack_from("<HHIII", raw, cur)
            cur += 16
            u = np.frombuffer(raw, dtype="<f4", count=rows * rank, offset=cur).reshape(rows, rank).copy()
            cur += rows * rank * 4
            s = np.frombuffer(raw, dtype="<f4", count=rank, offset=cur).copy()
            cur += rank * 4
            vt = np.frombuffer(raw, dtype="<f4", count=rank * cols, offset=cur).reshape(rank, cols).copy()
            cur += rank * cols * 4
            entries.append(
                {
                    "layer": layer,
                    "proj": PROJ_ID_REV[proj_id],
                    "shape": (rows, cols),
                    "u": u,
                    "s": s,
                    "vt": vt,
                }
            )
        factors.append(
            {
                "id": fid,
                "kind": GLMF_KIND_REV[kind_u8],
                "default_alpha": alpha,
                "entries": entries,
            }
        )
    if cur != len(raw):
        raise ValueError("GLMF0001 trailing bytes")
    return {
        "d_model": d_model,
        "n_layers": n_layers,
        "d_ff": d_ff,
        "factors": factors,
    }


def run_self_test_format() -> int:
    print("[self-test] 啟動 GLMH0001 (Q8 & Q4_K) + GLMF0001 二進位契約自檢...", flush=True)
    rng = np.random.default_rng(20261216)
    vocab = SPECIAL_TOKENS + list("的是一在了不有我和他它這也都在再")
    cfg = {
        "d_model": 64,
        "n_layers": 2,
        "n_heads": 4,
        "d_ff": 128,
        "max_seq_len": 64,
        "rope_theta": 10000.0,
        "rms_eps": 1e-5,
        "flags": DEFAULT_FLAGS,
    }
    tensors = {
        "tok_emb": (rng.standard_normal((len(vocab), 64)) * 0.1).astype(np.float32),
        "norm_final": np.ones(64, dtype=np.float32),
    }
    for li in range(2):
        tensors[f"layers.{li}.attn_norm"] = np.ones(64, dtype=np.float32)
        tensors[f"layers.{li}.ffn_norm"] = np.ones(64, dtype=np.float32)
        for p, sh in [
            ("wq", (64, 64)),
            ("wk", (64, 64)),
            ("wv", (64, 64)),
            ("wo", (64, 64)),
            ("w_gate", (128, 64)),
            ("w_up", (128, 64)),
            ("w_down", (64, 128)),
        ]:
            tensors[f"layers.{li}.{p}"] = (rng.standard_normal(sh) * 0.08).astype(np.float32)

    with tempfile.TemporaryDirectory() as td:
        p_q8 = Path(td) / "mini_q8.glmh"
        p_q4 = Path(td) / "mini_q4k.glmh"
        m_q8 = write_glmh0001(p_q8, vocab, cfg, tensors, quant_kind="q8", corpus_fingerprint=0xABCD)
        m_q4 = write_glmh0001(p_q4, vocab, cfg, tensors, quant_kind="q4k", corpus_fingerprint=0xABCD)
        assert m_q8["total_bytes"] % 8 == 0 and m_q4["total_bytes"] % 8 == 0
        print(f"  [1/3] GLMH0001 Q8={m_q8['total_bytes']}B, Q4K={m_q4['total_bytes']}B", flush=True)

        l_q8 = load_glmh_or_rlnm_numpy(p_q8)
        l_q4 = load_glmh_or_rlnm_numpy(p_q4)
        assert l_q8["vocab"] == vocab and l_q4["vocab"] == vocab
        q8_err = float(np.max(np.abs(l_q8["layers"][0]["wq"] - tensors["layers.0.wq"])))
        q4_cos = float(
            np.sum(l_q4["layers"][0]["wq"] * tensors["layers.0.wq"])
            / (np.linalg.norm(l_q4["layers"][0]["wq"]) * np.linalg.norm(tensors["layers.0.wq"]))
        )
        assert q8_err < 0.01 and q4_cos > 0.99, f"q8_err={q8_err}, q4_cos={q4_cos}"
        print(f"  [2/3] Q8 max_err={q8_err:.5f}, Q4_K cosine={q4_cos:.5f}", flush=True)

        p_glmf = Path(td) / "factors.glmf"
        factors = [
            {
                "id": "lang::zh_TW",
                "kind": "lang",
                "default_alpha": 1.0,
                "entries": [
                    {
                        "layer": 1,
                        "proj": "wq",
                        "shape": (64, 64),
                        "u": rng.standard_normal((64, 4)).astype(np.float32) * 0.02,
                        "s": np.array([1.0, 0.8, 0.6, 0.4], dtype=np.float32),
                        "vt": rng.standard_normal((4, 64)).astype(np.float32) * 0.02,
                    }
                ],
            },
            {
                "id": "domain::tech_doc",
                "kind": "domain",
                "default_alpha": 0.75,
                "entries": [
                    {
                        "layer": 1,
                        "proj": "w_down",
                        "shape": (64, 128),
                        "u": rng.standard_normal((64, 4)).astype(np.float32) * 0.02,
                        "s": np.array([0.9, 0.6, 0.3, 0.1], dtype=np.float32),
                        "vt": rng.standard_normal((4, 128)).astype(np.float32) * 0.02,
                    }
                ],
            },
        ]
        m_glmf = write_glmf0001(p_glmf, 64, 2, 128, factors)
        parsed = read_glmf0001(p_glmf)
        assert len(parsed["factors"]) == 2 and parsed["factors"][1]["id"] == "domain::tech_doc"
        bad = bytearray(p_glmf.read_bytes())
        bad[-5] ^= 0x5A
        p_bad = Path(td) / "bad.glmf"
        p_bad.write_bytes(bytes(bad))
        try:
            read_glmf0001(p_bad)
            raise AssertionError("Tampered GLMF0001 should fail checksum")
        except ValueError:
            pass
        print(f"  [3/3] GLMF0001 ({m_glmf['bytes']}B) 往返暨校驗測試通過", flush=True)

    print("[self-test] 全部格式契約自檢 100% 通過。", flush=True)
    return 0


# ── SHA-256 盲測隔離輔助 ────────────────────────────────────────────────────

def load_eval_hashes(path: Path | None) -> set[str]:
    hashes: set[str] = set()
    if not path or not path.is_file():
        return hashes
    with open(path, "r", encoding="utf-8") as f:
        for line in f:
            s = line.strip().lower()
            if s:
                hashes.add(s)
    return hashes


def text_matches_eval_hashes(text: str, eval_hashes: set[str]) -> bool:
    if not eval_hashes:
        return False
    h1 = hashlib.sha256(text.encode("utf-8")).hexdigest()
    if h1 in eval_hashes:
        return True
    norm = re.sub(r"\s+", "", text)
    h2 = hashlib.sha256(norm.encode("utf-8")).hexdigest()
    return h2 in eval_hashes


# ── PyTorch 模型建構與快取編碼 ────────────────────────────────────────────────

def build_gold_torch_model_class():
    import torch
    import torch.nn as nn
    import torch.nn.functional as F

    class RMSNorm(nn.Module):
        def __init__(self, dim: int, eps: float = 1e-5):
            super().__init__()
            self.eps = eps
            self.weight = nn.Parameter(torch.ones(dim))

        def forward(self, x: torch.Tensor) -> torch.Tensor:
            rms = torch.rsqrt(x.pow(2).mean(dim=-1, keepdim=True) + self.eps)
            return (x * rms) * self.weight

    class CausalSelfAttention(nn.Module):
        def __init__(self, d_model: int, n_heads: int, max_seq_len: int, rope_theta: float):
            super().__init__()
            self.n_heads = n_heads
            self.head_dim = d_model // n_heads
            half = self.head_dim // 2
            inv_freq = 1.0 / (
                rope_theta ** (torch.arange(0, half, dtype=torch.float32) * 2.0 / self.head_dim)
            )
            pos = torch.arange(max_seq_len, dtype=torch.float32).unsqueeze(1)
            freqs = pos * inv_freq.unsqueeze(0)
            self.register_buffer("rope_cos", freqs.cos().unsqueeze(0).unsqueeze(0), persistent=False)
            self.register_buffer("rope_sin", freqs.sin().unsqueeze(0).unsqueeze(0), persistent=False)
            self.wq = nn.Linear(d_model, d_model, bias=False)
            self.wk = nn.Linear(d_model, d_model, bias=False)
            self.wv = nn.Linear(d_model, d_model, bias=False)
            self.wo = nn.Linear(d_model, d_model, bias=False)

        def _rot(self, z: torch.Tensor, cos: torch.Tensor, sin: torch.Tensor) -> torch.Tensor:
            ze = z[..., 0::2]
            zo = z[..., 1::2]
            return torch.stack((ze * cos - zo * sin, ze * sin + zo * cos), dim=-1).flatten(-2)

        def forward(self, x: torch.Tensor) -> torch.Tensor:
            bsz, seq_len, d_model = x.shape
            q = self.wq(x).view(bsz, seq_len, self.n_heads, self.head_dim).transpose(1, 2)
            k = self.wk(x).view(bsz, seq_len, self.n_heads, self.head_dim).transpose(1, 2)
            v = self.wv(x).view(bsz, seq_len, self.n_heads, self.head_dim).transpose(1, 2)
            cos = self.rope_cos[:, :, :seq_len, :].to(q.dtype)
            sin = self.rope_sin[:, :, :seq_len, :].to(q.dtype)
            q = self._rot(q, cos, sin)
            k = self._rot(k, cos, sin)
            out = F.scaled_dot_product_attention(q, k, v, is_causal=True)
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

    class Block(nn.Module):
        def __init__(self, d_model: int, n_heads: int, d_ff: int, max_seq_len: int, rope_theta: float, rms_eps: float):
            super().__init__()
            self.attn_norm = RMSNorm(d_model, eps=rms_eps)
            self.attn = CausalSelfAttention(d_model, n_heads, max_seq_len, rope_theta)
            self.ffn_norm = RMSNorm(d_model, eps=rms_eps)
            self.ffn = SwiGLU(d_model, d_ff)

        def forward(self, x: torch.Tensor) -> torch.Tensor:
            x = x + self.attn(self.attn_norm(x))
            x = x + self.ffn(self.ffn_norm(x))
            return x

    class RuhIGoldMasterLM(nn.Module):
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
            self.tok_emb = nn.Embedding(vocab_size, d_model)
            self.layers = nn.ModuleList(
                [Block(d_model, n_heads, d_ff, max_seq_len, rope_theta, rms_eps) for _ in range(n_layers)]
            )
            self.norm_final = RMSNorm(d_model, eps=rms_eps)
            self.apply(self._init_weights)

        @staticmethod
        def _init_weights(mod: nn.Module) -> None:
            if isinstance(mod, (nn.Linear, nn.Embedding)):
                nn.init.normal_(mod.weight, mean=0.0, std=0.02)

        def forward(self, idx: torch.Tensor) -> torch.Tensor:
            x = self.tok_emb(idx)
            for layer in self.layers:
                x = layer(x)
            x = self.norm_final(x)
            return F.linear(x, self.tok_emb.weight)

        def export_numpy_tensors(self) -> dict[str, np.ndarray]:
            out: dict[str, np.ndarray] = {
                "tok_emb": self.tok_emb.weight.detach().float().cpu().numpy(),
                "norm_final": self.norm_final.weight.detach().float().cpu().numpy(),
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

    return RuhIGoldMasterLM


def encode_dedup_corpus_cached(
    corpus_txt: Path,
    vocab: list[str],
    eval_hashes: set[str],
    cache_dir: Path,
    seed: int,
    block_size: int = 64,
    val_fraction: float = 0.01,
    reverse_r2l: bool = False,
) -> dict[str, Any]:
    cache_dir.mkdir(parents=True, exist_ok=True)
    vocab_hash = hashlib.sha256("\n".join(vocab).encode("utf-8")).hexdigest()[:12]
    tag = f"{'r2l' if reverse_r2l else 'l2r'}_{vocab_hash}_{len(eval_hashes)}"
    meta_path = cache_dir / f"meta_{tag}.json"
    prefix = cache_dir / f"tokens_{tag}"
    train_path = prefix.with_suffix(".train.u16")
    val_path = prefix.with_suffix(".val.u16")
    train_bos_path = prefix.with_suffix(".train_bos.i64")
    train_lens_path = prefix.with_suffix(".train_lens.u16")
    val_bos_path = prefix.with_suffix(".val_bos.i64")
    val_lens_path = prefix.with_suffix(".val_lens.u16")

    src_stat = corpus_txt.stat()
    if meta_path.is_file() and train_path.is_file() and val_path.is_file():
        meta = json.loads(meta_path.read_text(encoding="utf-8"))
        if meta.get("src_size") == src_stat.st_size and meta.get("src_mtime") == int(src_stat.st_mtime):
            print(f"[encode cache hit] {meta_path.name}: {meta['total_tokens']:,} tokens", flush=True)
            meta.update(
                {
                    "train_path": train_path,
                    "val_path": val_path,
                    "train_bos_path": train_bos_path,
                    "train_lens_path": train_lens_path,
                    "val_bos_path": val_bos_path,
                    "val_lens_path": val_lens_path,
                }
            )
            return meta

    t0 = time.monotonic()
    c2i = {ch: i for i, ch in enumerate(vocab)}
    lines: list[str] = []
    skipped_eval = 0
    with open(corpus_txt, "r", encoding="utf-8") as f:
        for line in f:
            s = line.strip()
            if not s:
                continue
            if text_matches_eval_hashes(s, eval_hashes):
                skipped_eval += 1
                continue
            lines.append(s)

    blocks = [lines[i : i + block_size] for i in range(0, len(lines), block_size)]
    rng = np.random.default_rng(seed)
    perm = rng.permutation(len(blocks))
    val_mod = max(2, int(round(1.0 / max(val_fraction, 1e-4))))

    buf_tr: list[int] = []
    buf_va: list[int] = []
    bos_tr: list[int] = []
    lens_tr: list[int] = []
    bos_va: list[int] = []
    lens_va: list[int] = []
    off_tr = 0
    off_va = 0
    total_tokens = 0

    with (
        open(train_path, "wb") as ftr,
        open(val_path, "wb") as fva,
        open(train_bos_path, "wb") as fbtr,
        open(train_lens_path, "wb") as fltr,
        open(val_bos_path, "wb") as fbva,
        open(val_lens_path, "wb") as flva,
    ):
        for out_bi, orig_idx in enumerate(perm):
            blk = blocks[int(orig_idx)]
            if reverse_r2l:
                blk = [s[::-1] for s in reversed(blk)]
            is_val = (out_bi % val_mod) == 0
            dst_tok = buf_va if is_val else buf_tr
            dst_bos = bos_va if is_val else bos_tr
            dst_lens = lens_va if is_val else lens_tr
            for s in blk:
                toks = [BOS_ID] + [c2i.get(ch, UNK_ID) for ch in s] + [EOS_ID]
                tlen = len(toks)
                total_tokens += tlen
                if is_val:
                    dst_bos.append(off_va)
                    off_va += tlen
                else:
                    dst_bos.append(off_tr)
                    off_tr += tlen
                dst_lens.append(tlen)
                dst_tok.extend(toks)
            if len(buf_tr) >= 1_000_000:
                np.asarray(buf_tr, dtype=np.uint16).tofile(ftr)
                buf_tr.clear()
                np.asarray(bos_tr, dtype=np.int64).tofile(fbtr)
                bos_tr.clear()
                np.asarray(lens_tr, dtype=np.uint16).tofile(fltr)
                lens_tr.clear()
            if len(buf_va) >= 200_000:
                np.asarray(buf_va, dtype=np.uint16).tofile(fva)
                buf_va.clear()
                np.asarray(bos_va, dtype=np.int64).tofile(fbva)
                bos_va.clear()
                np.asarray(lens_va, dtype=np.uint16).tofile(flva)
                lens_va.clear()

        if buf_tr:
            np.asarray(buf_tr, dtype=np.uint16).tofile(ftr)
            np.asarray(bos_tr, dtype=np.int64).tofile(fbtr)
            np.asarray(lens_tr, dtype=np.uint16).tofile(fltr)
        if buf_va:
            np.asarray(buf_va, dtype=np.uint16).tofile(fva)
            np.asarray(bos_va, dtype=np.int64).tofile(fbva)
            np.asarray(lens_va, dtype=np.uint16).tofile(flva)

    meta = {
        "src_size": src_stat.st_size,
        "src_mtime": int(src_stat.st_mtime),
        "total_tokens": total_tokens,
        "total_clauses": len(lines),
        "skipped_eval_overlap": skipped_eval,
        "block_size": block_size,
        "reverse_r2l": reverse_r2l,
    }
    meta_path.write_text(json.dumps(meta, indent=2), encoding="utf-8")
    print(
        f"[encode done] clauses={len(lines):,}, skipped_eval={skipped_eval}, tokens={total_tokens:,} ({time.monotonic() - t0:.1f}s)",
        flush=True,
    )
    meta.update(
        {
            "train_path": train_path,
            "val_path": val_path,
            "train_bos_path": train_bos_path,
            "train_lens_path": train_lens_path,
            "val_bos_path": val_bos_path,
            "val_lens_path": val_lens_path,
        }
    )
    return meta


def resolve_vocab(args: argparse.Namespace) -> list[str]:
    if args.vocab_from and Path(args.vocab_from).is_file():
        loaded = load_glmh_or_rlnm_numpy(args.vocab_from)
        print(f"[vocab] 自 {args.vocab_from} 承繼詞表 ({len(loaded['vocab'])} 符號)", flush=True)
        return loaded["vocab"]
    if not args.corpus_txt or not Path(args.corpus_txt).is_file():
        raise FileNotFoundError("需要 --vocab-from 或有效之 --corpus-txt")
    lex = Path(args.lexicon) if args.lexicon else (REPO_ROOT / "ruhi_lexicon/data/lexicon_core.tsv")
    vocab = build_char_vocab(Path(args.corpus_txt), max_vocab_size=args.vocab_size, lexicon_path=lex)
    print(f"[vocab] 新建詞表 ({len(vocab)} 符號)", flush=True)
    return vocab


# ── Stage 1: Layer 0 Master Core Pretrain ────────────────────────────────────

def run_pretrain_stage(args: argparse.Namespace) -> int:
    import torch
    import torch.nn.functional as F

    assert torch.cuda.is_available(), "CUDA GPU is required for Stage pretrain"
    device = torch.device("cuda")
    torch.set_float32_matmul_precision("high")
    torch.manual_seed(args.seed)
    np.random.seed(args.seed)

    preset = dict(MODEL_PRESETS[args.preset])
    if args.max_seq_len:
        preset["max_seq_len"] = args.max_seq_len

    corpus_txt = Path(args.corpus_txt)
    if not corpus_txt.is_file():
        raise FileNotFoundError(f"找不到訓練語料：{corpus_txt}")
    eval_hashes = load_eval_hashes(Path(args.eval_hashes) if args.eval_hashes else None)
    vocab = resolve_vocab(args)
    preset["vocab_size"] = len(vocab)

    work_dir = Path(args.work_dir)
    work_dir.mkdir(parents=True, exist_ok=True)
    enc = encode_dedup_corpus_cached(
        corpus_txt,
        vocab,
        eval_hashes,
        work_dir / "cache",
        seed=args.seed,
        block_size=64,
        reverse_r2l=bool(args.r2l),
    )
    train_mm = np.memmap(enc["train_path"], dtype=np.uint16, mode="r")
    val_mm = np.memmap(enc["val_path"], dtype=np.uint16, mode="r")
    train_bos = np.memmap(enc["train_bos_path"], dtype=np.int64, mode="r")
    train_lens = np.memmap(enc["train_lens_path"], dtype=np.uint16, mode="r")
    val_bos = np.memmap(enc["val_bos_path"], dtype=np.int64, mode="r")
    val_lens = np.memmap(enc["val_lens_path"], dtype=np.uint16, mode="r")
    block_size = int(enc["block_size"])

    RuhIGoldMasterLM = build_gold_torch_model_class()
    raw_model = RuhIGoldMasterLM(preset).to(device)
    n_params = sum(p.numel() for p in raw_model.parameters())
    print(
        f"[pretrain] preset={args.preset}, r2l={bool(args.r2l)}, params={n_params:,} ({n_params/1e6:.2f}M), "
        f"device={torch.cuda.get_device_name(0)}",
        flush=True,
    )

    train_model = torch.compile(raw_model) if args.compile else raw_model
    use_bf16 = bool(args.bf16 or torch.cuda.is_bf16_supported())
    amp_dtype = torch.bfloat16 if use_bf16 else torch.float16
    scaler = torch.amp.GradScaler("cuda", enabled=(not use_bf16))

    optimizer = torch.optim.AdamW(
        raw_model.parameters(),
        lr=args.lr,
        betas=(0.9, 0.95),
        weight_decay=args.weight_decay,
    )

    ckpt_path = Path(args.checkpoint) if args.checkpoint else (work_dir / f"ckpt_{args.preset}_{'r2l' if args.r2l else 'l2r'}.pt")
    start_step = 0
    if args.resume and ckpt_path.is_file():
        ck = torch.load(ckpt_path, map_location=device, weights_only=False)
        raw_model.load_state_dict(ck["model"])
        optimizer.load_state_dict(ck["optimizer"])
        start_step = int(ck["step"])
        print(f"[resume] 自 step={start_step} 恢復訓練", flush=True)
    elif args.init_checkpoint and Path(args.init_checkpoint).is_file():
        ck = torch.load(args.init_checkpoint, map_location=device, weights_only=False)
        raw_model.load_state_dict(ck["model"])
        print(f"[init-ckpt] 自 {args.init_checkpoint} 暖啟動", flush=True)

    seq_len = int(preset["max_seq_len"])
    rng = np.random.default_rng(args.seed + start_step)
    train_valid_bos = np.asarray(train_bos[train_bos <= (len(train_mm) - seq_len - 1)], dtype=np.int64)
    val_valid_bos = np.asarray(val_bos[val_bos <= (len(val_mm) - seq_len - 1)], dtype=np.int64)

    def sample_packed(mm: np.memmap, valid_bos: np.ndarray, bsz: int) -> tuple[torch.Tensor, torch.Tensor]:
        if len(valid_bos) > 0:
            sel = rng.integers(0, len(valid_bos), size=bsz)
            starts = valid_bos[sel]
        else:
            starts = rng.integers(0, max(1, len(mm) - seq_len - 1), size=bsz)
        x_np = np.stack([mm[s : s + seq_len] for s in starts]).astype(np.int64)
        y_np = np.stack([mm[s + 1 : s + 1 + seq_len] for s in starts]).astype(np.int64)
        return torch.from_numpy(x_np).to(device, non_blocking=True), torch.from_numpy(y_np).to(device, non_blocking=True)

    def sample_cold(mm: np.memmap, bos_arr: np.memmap, lens_arr: np.memmap, bsz: int) -> tuple[torch.Tensor, torch.Tensor]:
        n_clauses = len(bos_arr)
        idxs = rng.integers(0, n_clauses, size=bsz)
        seqs: list[np.ndarray] = []
        max_t = 2
        t1 = max(1, bsz // 3)
        t2 = max(t1 + 1, (bsz * 2) // 3)
        for bi, raw_idx in enumerate(idxs):
            idx = int(raw_idx)
            b0 = int(bos_arr[idx])
            l0 = int(lens_arr[idx])
            if bi >= t2 and (idx + 2) < n_clauses and (idx // block_size) == ((idx + 2) // block_size):
                b1, l1 = int(bos_arr[idx + 1]), int(lens_arr[idx + 1])
                b2, l2 = int(bos_arr[idx + 2]), int(lens_arr[idx + 2])
                if l0 + l1 + l2 - 4 <= seq_len + 1:
                    seq = np.concatenate([mm[b0 : b0 + l0 - 1], mm[b1 + 1 : b1 + l1 - 1], mm[b2 + 1 : b2 + l2]])
                elif l0 + l1 - 2 <= seq_len + 1:
                    seq = np.concatenate([mm[b0 : b0 + l0 - 1], mm[b1 + 1 : b1 + l1]])
                else:
                    seq = mm[b0 : b0 + l0]
            elif bi >= t1 and (idx + 1) < n_clauses and (idx // block_size) == ((idx + 1) // block_size):
                b1, l1 = int(bos_arr[idx + 1]), int(lens_arr[idx + 1])
                if l0 + l1 - 2 <= seq_len + 1:
                    seq = np.concatenate([mm[b0 : b0 + l0 - 1], mm[b1 + 1 : b1 + l1]])
                else:
                    seq = mm[b0 : b0 + l0]
            else:
                seq = mm[b0 : b0 + l0]
            if len(seq) > seq_len + 1:
                seq = seq[: seq_len + 1]
            seqs.append(seq)
            if len(seq) > max_t:
                max_t = len(seq)
        t_eff = max_t - 1
        x_np = np.full((bsz, t_eff), PAD_ID, dtype=np.int64)
        y_np = np.full((bsz, t_eff), -100, dtype=np.int64)
        for bi, seq in enumerate(seqs):
            l_eff = len(seq) - 1
            if l_eff > 0:
                x_np[bi, :l_eff] = seq[:-1]
                y_np[bi, :l_eff] = seq[1:]
        return torch.from_numpy(x_np).to(device, non_blocking=True), torch.from_numpy(y_np).to(device, non_blocking=True)

    @torch.no_grad()
    def eval_val(n_batches: int = 16) -> tuple[float, float]:
        train_model.eval()
        p_sum, c_sum = 0.0, 0.0
        for _ in range(n_batches):
            xp, yp = sample_packed(val_mm, val_valid_bos, args.batch_size)
            with torch.amp.autocast("cuda", dtype=amp_dtype):
                lp = train_model(xp)
                p_sum += float(F.cross_entropy(lp.view(-1, lp.size(-1)).float(), yp.view(-1)).item())
            xc, yc = sample_cold(val_mm, val_bos, val_lens, args.batch_size)
            with torch.amp.autocast("cuda", dtype=amp_dtype):
                lc = train_model(xc)
                c_sum += float(F.cross_entropy(lc.view(-1, lc.size(-1)).float(), yc.view(-1), ignore_index=-100).item())
        train_model.train()
        return p_sum / n_batches, c_sum / n_batches

    def get_lr(step: int) -> float:
        if step < args.warmup_steps:
            return args.lr * (step + 1) / max(1, args.warmup_steps)
        prog = min(1.0, (step - args.warmup_steps) / max(1, args.max_steps - args.warmup_steps))
        return args.lr * (0.1 + 0.9 * 0.5 * (1.0 + math.cos(math.pi * prog)))

    torch.cuda.reset_peak_memory_stats(device)
    t_start = time.monotonic()
    toks_processed = 0
    steps_done = 0
    last_val_packed, last_val_cold = 0.0, 0.0

    train_model.train()
    for step in range(start_step, args.max_steps):
        lr_cur = get_lr(step)
        for pg in optimizer.param_groups:
            pg["lr"] = lr_cur
        optimizer.zero_grad(set_to_none=True)
        loss_val = 0.0
        for micro in range(args.grad_accum):
            is_cold = rng.random() < args.cold_start_ratio
            if is_cold:
                xb, yb = sample_cold(train_mm, train_bos, train_lens, args.batch_size)
                toks_processed += int((yb != -100).sum().item())
            else:
                xb, yb = sample_packed(train_mm, train_valid_bos, args.batch_size)
                toks_processed += int(xb.numel())
            with torch.amp.autocast("cuda", dtype=amp_dtype):
                logits = train_model(xb)
                loss = F.cross_entropy(logits.view(-1, logits.size(-1)).float(), yb.view(-1), ignore_index=-100) / args.grad_accum
            if use_bf16:
                loss.backward()
            else:
                scaler.scale(loss).backward()
            loss_val += float(loss.item())

        if not use_bf16:
            scaler.unscale_(optimizer)
        torch.nn.utils.clip_grad_norm_(raw_model.parameters(), 1.0)
        if use_bf16:
            optimizer.step()
        else:
            scaler.step(optimizer)
            scaler.update()

        steps_done += 1
        cur_step = step + 1
        if cur_step == 1 or cur_step % args.log_every == 0 or cur_step == args.max_steps:
            dt = max(1e-6, time.monotonic() - t_start)
            sps = steps_done / dt
            tps = toks_processed / dt
            vram_mb = torch.cuda.max_memory_allocated(device) / (1024.0 * 1024.0)
            print(
                f"[step {cur_step:5d}/{args.max_steps}] loss={loss_val:.4f} lr={lr_cur:.2e} "
                f"speed={sps:.2f} step/s ({tps:,.0f} tok/s) vram={vram_mb:.0f} MiB ({dt:.1f}s)",
                flush=True,
            )
        if cur_step % args.eval_every == 0 or cur_step == args.max_steps:
            last_val_packed, last_val_cold = eval_val()
            print(
                f"[val step {cur_step:5d}] val_packed_loss={last_val_packed:.4f} (ppl={math.exp(min(last_val_packed, 20)):.2f}) | "
                f"val_cold_loss={last_val_cold:.4f} (ppl={math.exp(min(last_val_cold, 20)):.2f})",
                flush=True,
            )
            torch.save(
                {"step": cur_step, "cfg": preset, "vocab": vocab, "model": raw_model.state_dict(), "optimizer": optimizer.state_dict()},
                ckpt_path,
            )

    dt_total = max(1e-6, time.monotonic() - t_start)
    vram_peak = torch.cuda.max_memory_allocated(device) / (1024.0 * 1024.0)
    tensors = raw_model.export_numpy_tensors()
    fp = int(hashlib.sha256(str(corpus_txt).encode("utf-8")).hexdigest()[:16], 16)

    out_summary: dict[str, Any] = {
        "preset": args.preset,
        "params": n_params,
        "r2l": bool(args.r2l),
        "steps_done": steps_done,
        "elapsed_sec": round(dt_total, 2),
        "steps_per_sec": round(steps_done / dt_total, 3),
        "tokens_per_sec": round(toks_processed / dt_total, 1),
        "peak_vram_mib": round(vram_peak, 1),
        "val_packed_loss": round(last_val_packed, 4),
        "val_cold_loss": round(last_val_cold, 4),
        "checkpoint": str(ckpt_path),
    }
    if args.out_q8:
        out_summary["q8"] = write_glmh0001(args.out_q8, vocab, preset, tensors, quant_kind="q8", corpus_fingerprint=fp)
        print(f"[export q8] {out_summary['q8']}", flush=True)
    if args.out_q4k:
        out_summary["q4k"] = write_glmh0001(args.out_q4k, vocab, preset, tensors, quant_kind="q4k", corpus_fingerprint=fp)
        print(f"[export q4k] {out_summary['q4k']}", flush=True)

    (work_dir / "pilot_summary.json").write_text(json.dumps(out_summary, ensure_ascii=False, indent=2), encoding="utf-8")
    print(f"[pretrain summary] {json.dumps(out_summary, ensure_ascii=False)}", flush=True)
    return 0


# ── Stage 2 & 3 共用載入與 MBR/KD/Margin 複合訓練 ─────────────────────────────

def load_weights_into_torch_lm(loaded: dict[str, Any], model) -> None:
    import torch

    with torch.no_grad():
        model.tok_emb.weight.copy_(torch.from_numpy(loaded["tok_emb"]))
        model.norm_final.weight.copy_(torch.from_numpy(loaded["norm_final"]))
        for li, ld in enumerate(loaded["layers"]):
            blk = model.layers[li]
            blk.attn_norm.weight.copy_(torch.from_numpy(ld["attn_norm"]))
            blk.ffn_norm.weight.copy_(torch.from_numpy(ld["ffn_norm"]))
            blk.attn.wq.weight.copy_(torch.from_numpy(ld["wq"]))
            blk.attn.wk.weight.copy_(torch.from_numpy(ld["wk"]))
            blk.attn.wv.weight.copy_(torch.from_numpy(ld["wv"]))
            blk.attn.wo.weight.copy_(torch.from_numpy(ld["wo"]))
            blk.ffn.w_gate.weight.copy_(torch.from_numpy(ld["w_gate"]))
            blk.ffn.w_up.weight.copy_(torch.from_numpy(ld["w_up"]))
            blk.ffn.w_down.weight.copy_(torch.from_numpy(ld["w_down"]))


def compute_char_err(a: str, b: str) -> float:
    if a == b:
        return 0.0
    if len(a) == len(b):
        return float(sum(1 for x, y in zip(a, b) if x != y))
    return float(char_levenshtein(a, b))


def load_dedup_nbest_records(jsonl_path: Path, eval_hashes: set[str], max_seq_len: int, limit: int = 0) -> list[dict]:
    records: list[dict] = []
    skipped = 0
    with jsonl_path.open("r", encoding="utf-8") as f:
        for line in f:
            s = line.strip()
            if not s:
                continue
            row = json.loads(s)
            raw_cands = row["cands"]
            raw_gold = int(row["gold_idx"])
            gold_text = raw_cands[raw_gold][0]
            if text_matches_eval_hashes(gold_text, eval_hashes):
                skipped += 1
                continue
            kept_texts, kept_scores, kept_errs = [], [], []
            new_gold = -1
            for idx, (txt, sc) in enumerate(raw_cands):
                if len(txt) + 1 > max_seq_len or len(txt) < 1:
                    continue
                if idx == raw_gold:
                    new_gold = len(kept_texts)
                kept_texts.append(txt)
                kept_scores.append(float(sc))
                kept_errs.append(compute_char_err(txt, gold_text))
            if new_gold >= 0 and len(kept_texts) >= 2:
                records.append(
                    {
                        "texts": kept_texts,
                        "non_neural": kept_scores,
                        "char_errs": kept_errs,
                        "gold_idx": new_gold,
                        "gold_text": gold_text,
                        "gold_len": float(len(gold_text)),
                    }
                )
                if limit > 0 and len(records) >= limit:
                    break
    print(f"[nbest] 載入 {len(records):,} 筆訓練群組（SHA-256 排重略過 {skipped} 筆）", flush=True)
    return records


@torch.no_grad() if "torch" in sys.modules else (lambda fn: fn)
def _score_pairs_logp(model, char_to_id: dict[str, int], pairs: list[tuple[str, str]], reversed_seq: bool, device) -> list[tuple[str, str, float]]:
    import torch
    import torch.nn.functional as F

    model.eval()
    results = []
    with torch.no_grad():
        for good, bad in pairs:
            seqs = []
            for txt in (good, bad):
                s = txt[::-1] if reversed_seq else txt
                seqs.append([BOS_ID] + [char_to_id.get(ch, UNK_ID) for ch in s])
            max_l = max(len(x) for x in seqs)
            toks = torch.full((2, max_l), PAD_ID, dtype=torch.long, device=device)
            msk = torch.zeros((2, max_l - 1), dtype=torch.float32, device=device)
            for k, seq in enumerate(seqs):
                toks[k, : len(seq)] = torch.tensor(seq, dtype=torch.long, device=device)
                msk[k, : len(seq) - 1] = 1.0
            logits = model(toks)
            lp = F.log_softmax(logits[:, :-1, :].float(), dim=-1)
            tlp = lp.gather(-1, toks[:, 1:].unsqueeze(-1)).squeeze(-1) * msk
            sc = tlp.sum(dim=-1).tolist()
            results.append((good, bad, float(sc[0] - sc[1])))
    model.train()
    return results


def run_mbr_distill_stage(args: argparse.Namespace) -> int:
    import torch
    import torch.nn.functional as F

    assert torch.cuda.is_available(), "CUDA GPU is required for mbr-distill"
    device = torch.device("cuda")
    torch.set_float32_matmul_precision("high")
    torch.manual_seed(args.seed)
    random.seed(args.seed)

    base_bin = Path(args.base_bin)
    loaded = load_glmh_or_rlnm_numpy(base_bin)
    cfg = loaded["cfg"]
    vocab = loaded["vocab"]
    char_to_id = loaded["char_to_id"]
    eval_hashes = load_eval_hashes(Path(args.eval_hashes) if args.eval_hashes else None)

    RuhIGoldMasterLM = build_gold_torch_model_class()
    model = RuhIGoldMasterLM(cfg).to(device)
    load_weights_into_torch_lm(loaded, model)
    ref_model = RuhIGoldMasterLM(cfg).to(device)
    load_weights_into_torch_lm(loaded, ref_model)
    ref_model.eval()
    for p in ref_model.parameters():
        p.requires_grad_(False)

    records = load_dedup_nbest_records(Path(args.train_jsonl), eval_hashes, int(cfg["max_seq_len"]), limit=args.max_records)
    if args.partner_bin and Path(args.partner_bin).is_file():
        partner_loaded = load_glmh_or_rlnm_numpy(args.partner_bin)
        p_model = RuhIGoldMasterLM(partner_loaded["cfg"]).to(device)
        load_weights_into_torch_lm(partner_loaded, p_model)
        p_model.eval()
        p_c2i = partner_loaded["char_to_id"]
        partner_rev = not bool(args.r2l)
        partner_scores: list[list[float]] = []
        with torch.no_grad():
            flat: list[list[int]] = []
            slices: list[tuple[int, int]] = []
            for rec in records:
                s0 = len(flat)
                for txt in rec["texts"]:
                    s = txt[::-1] if partner_rev else txt
                    flat.append([BOS_ID] + [p_c2i.get(ch, UNK_ID) for ch in s])
                slices.append((s0, len(flat)))
            flat_sc = [0.0] * len(flat)
            for b0 in range(0, len(flat), 256):
                ch = flat[b0 : b0 + 256]
                ml = max(len(x) for x in ch)
                tk = torch.full((len(ch), ml), PAD_ID, dtype=torch.long, device=device)
                mk = torch.zeros((len(ch), ml - 1), dtype=torch.float32, device=device)
                for ki, seq in enumerate(ch):
                    tk[ki, : len(seq)] = torch.tensor(seq, dtype=torch.long, device=device)
                    mk[ki, : len(seq) - 1] = 1.0
                with torch.amp.autocast("cuda", dtype=torch.bfloat16):
                    lg = p_model(tk)
                lp = F.log_softmax(lg[:, :-1, :].float(), dim=-1)
                sc = (lp.gather(-1, tk[:, 1:].unsqueeze(-1)).squeeze(-1) * mk).sum(dim=-1).tolist()
                for ki, v in enumerate(sc):
                    flat_sc[b0 + ki] = v
            partner_scores = [flat_sc[a:b] for a, b in slices]
        del p_model
        torch.cuda.empty_cache()
    else:
        partner_scores = [[0.0] * len(rec["texts"]) for rec in records]

    # 編碼訓練／內部驗證切分 (95% / 5%)
    items = []
    for rec, psc in zip(records, partner_scores):
        seqs = []
        for txt in rec["texts"]:
            s = txt[::-1] if args.r2l else txt
            seqs.append([BOS_ID] + [char_to_id.get(ch, UNK_ID) for ch in s])
        items.append((seqs, rec["non_neural"], psc, rec["char_errs"], rec["gold_idx"], rec["gold_len"]))
    random.Random(args.seed).shuffle(items)
    n_val = max(200, int(len(items) * 0.05))
    val_items = items[:n_val]
    train_items = items[n_val:]

    # 實戰對比監測群組（非盲測單元檢核）
    probe_pairs = [
        ("離RuhOS又更近了一步", "離RuhOS又更進了一步"),
        ("兩者都同，意義略有不同", "兩者都同，一一略有不同"),
        ("2其實我看不太懂", "2期時我看不太懂"),
    ]
    print(f"[mbr-distill] init margin probe: {_score_pairs_logp(model, char_to_id, probe_pairs, bool(args.r2l), device)}", flush=True)

    opt = torch.optim.AdamW(model.parameters(), lr=args.lr, weight_decay=0.05)
    has_partner = bool(args.partner_bin and Path(args.partner_bin).is_file())
    w_r2l = 0.50 if has_partner else 0.0
    direction_r2l = bool(args.r2l)

    def step_batch(batch, train_mode: bool = True):
        flat_seqs, meta, anch_idx, gold_idx_flat = [], [], [], []
        ml = 0
        for seqs, nn_sc, psc, cerr, gidx, glen in batch:
            s0 = len(flat_seqs)
            for s in seqs:
                ml = max(ml, len(s))
                flat_seqs.append(s)
            s1 = len(flat_seqs)
            meta.append((s0, s1, nn_sc, psc, cerr, gidx, glen))
            anch_idx.append(s0 + gidx)
            comp = 1 if gidx == 0 else 0
            if comp < len(seqs):
                anch_idx.append(s0 + comp)
            gold_idx_flat.append(s0 + gidx)
        toks = torch.full((len(flat_seqs), ml), PAD_ID, dtype=torch.long, device=device)
        msk = torch.zeros((len(flat_seqs), ml - 1), dtype=torch.float32, device=device)
        for ki, seq in enumerate(flat_seqs):
            toks[ki, : len(seq)] = torch.tensor(seq, dtype=torch.long, device=device)
            msk[ki, : len(seq) - 1] = 1.0

        with torch.amp.autocast("cuda", dtype=torch.bfloat16):
            logits = model(toks)
        lp = F.log_softmax(logits[:, :-1, :].float(), dim=-1)
        tok_lp = lp.gather(-1, toks[:, 1:].unsqueeze(-1)).squeeze(-1) * msk
        seq_lp = tok_lp.sum(dim=-1)

        l_list, l_mbr, l_margin = [], [], []
        cer_errs, cer_chars = 0.0, 0.0
        for s0, s1, nn_sc, psc, cerr, gidx, glen in meta:
            nn_t = torch.tensor(nn_sc, device=device, dtype=torch.float32)
            p_t = torch.tensor(psc, device=device, dtype=torch.float32)
            err_t = torch.tensor(cerr, device=device, dtype=torch.float32)
            m_t = seq_lp[s0:s1]
            if w_r2l > 0.0:
                sl, sr = (p_t, m_t) if direction_r2l else (m_t, p_t)
                comb = (1.0 - w_r2l) * sl + w_r2l * sr
                comb0 = (1.0 - w_r2l) * sl[0] + w_r2l * sr[0]
                disagree = ((sl - sl[0]) * (sr - sr[0])) < 0.0
                if disagree.numel() > 0:
                    disagree[0] = False
                comb = torch.where(disagree, comb0 + 0.50 * (comb - comb0), comb)
            else:
                comb = m_t
            tot = nn_t + float(args.neural_eff_lambda) * comb
            pred_i = int(torch.argmax(tot).item())
            cer_errs += cerr[pred_i]
            cer_chars += glen
            z = tot / 2.0
            l_list.append(F.cross_entropy(z.unsqueeze(0), torch.tensor([gidx], device=device)))
            l_mbr.append((F.softmax(z, dim=0) * err_t).sum())
            # Homophone hard-negative margin loss: gold neural logp > best non-gold competitor
            neg_scores = torch.cat([m_t[:gidx], m_t[gidx + 1 :]])
            if neg_scores.numel() > 0:
                best_neg = neg_scores.max()
                l_margin.append(F.softplus(1.5 - (m_t[gidx] - best_neg)))

        anch_t = torch.tensor(anch_idx, device=device, dtype=torch.long)
        with torch.no_grad():
            with torch.amp.autocast("cuda", dtype=torch.bfloat16):
                rlg = ref_model(toks.index_select(0, anch_t))
            rlp = F.log_softmax(rlg[:, :-1, :].float(), dim=-1)
            rp = rlp.exp()
        am = msk.index_select(0, anch_t)
        loss_kl = ((rp * (rlp - lp.index_select(0, anch_t))).sum(dim=-1) * am).sum() / am.sum().clamp(min=1.0)
        loss_tot = torch.stack(l_list).mean() + 0.50 * torch.stack(l_mbr).mean() + args.beta_kl * loss_kl
        if l_margin:
            loss_tot = loss_tot + args.lambda_margin * torch.stack(l_margin).mean()
        if train_mode:
            opt.zero_grad(set_to_none=True)
            loss_tot.backward()
            torch.nn.utils.clip_grad_norm_(model.parameters(), 1.0)
            opt.step()
        return float(loss_tot.item()), float(loss_kl.item()), cer_errs, cer_chars

    steps_per_ep = max(1, (len(train_items) + args.batch_size - 1) // args.batch_size)
    total_steps = max(1, args.epochs * steps_per_ep)
    warmup_st = min(200, total_steps // 10)

    def _run_val_eval() -> tuple[float, float]:
        model.eval()
        vc_err, vc_chr, v_kl, nb = 0.0, 0.0, 0.0, 0
        with torch.no_grad():
            for j in range(0, len(val_items), args.batch_size):
                _, kl_v, ce, gc = step_batch(val_items[j : j + args.batch_size], train_mode=False)
                v_kl += kl_v
                vc_err += ce
                vc_chr += gc
                nb += 1
        model.train()
        return vc_err / max(1.0, vc_chr), v_kl / max(1, nb)

    step0_cer, step0_kl = _run_val_eval()
    print(f"[mbr step=0 ep=0] val_cer={step0_cer*100:.3f}% val_kl={step0_kl:.4f}", flush=True)
    best_cer = step0_cer
    best_state = {k: v.detach().cpu().clone() for k, v in model.state_dict().items()}
    step_cnt = 0
    for ep in range(args.epochs):
        random.Random(args.seed + ep).shuffle(train_items)
        for i in range(0, len(train_items), args.batch_size):
            if step_cnt < warmup_st:
                lr_cur = args.lr * float(step_cnt + 1) / float(max(1, warmup_st))
            else:
                prog = min(1.0, float(step_cnt - warmup_st) / float(max(1, total_steps - warmup_st)))
                lr_cur = args.lr * (0.1 + 0.9 * 0.5 * (1.0 + math.cos(math.pi * prog)))
            for pg in opt.param_groups:
                pg["lr"] = lr_cur
            step_batch(train_items[i : i + args.batch_size], train_mode=True)
            step_cnt += 1
            if step_cnt % args.eval_every == 0 or (i + args.batch_size >= len(train_items)):
                vcer, mkl = _run_val_eval()
                print(f"[mbr step={step_cnt} ep={ep+1}] val_cer={vcer*100:.3f}% val_kl={mkl:.4f} lr={lr_cur:.2e}", flush=True)
                if vcer < best_cer and mkl <= args.max_val_kl:
                    best_cer = vcer
                    best_state = {k: v.detach().cpu().clone() for k, v in model.state_dict().items()}

    model.load_state_dict({k: v.to(device) for k, v in best_state.items()})
    print(f"[mbr-distill] final margin probe: {_score_pairs_logp(model, char_to_id, probe_pairs, bool(args.r2l), device)}", flush=True)
    tensors = model.export_numpy_tensors()
    if args.out_q8:
        print(write_glmh0001(args.out_q8, vocab, cfg, tensors, quant_kind="q8"), flush=True)
    if args.out_q4k:
        print(write_glmh0001(args.out_q4k, vocab, cfg, tensors, quant_kind="q4k"), flush=True)
    return 0


# ── Stage 3: Layer 1 Lang & Layer 2 Domain LoRA + SVD 拆解至 GLMF0001 ─────────

def _svd_truncate(mat: np.ndarray, rank: int) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    u, s, vt = np.linalg.svd(mat.astype(np.float64), full_matrices=False)
    r = min(rank, s.shape[0])
    return u[:, :r].astype(np.float32), s[:r].astype(np.float32), vt[:r, :].astype(np.float32)


def run_factors_stage(args: argparse.Namespace) -> int:
    import torch
    import torch.nn as nn
    import torch.nn.functional as F

    assert torch.cuda.is_available(), "CUDA GPU is required for factors stage"
    device = torch.device("cuda")
    torch.manual_seed(args.seed)
    random.seed(args.seed)

    loaded = load_glmh_or_rlnm_numpy(Path(args.base_bin))
    cfg = loaded["cfg"]
    char_to_id = loaded["char_to_id"]
    eval_hashes = load_eval_hashes(Path(args.eval_hashes) if args.eval_hashes else None)
    records = load_dedup_nbest_records(Path(args.train_jsonl), eval_hashes, int(cfg["max_seq_len"]), limit=0)

    def has_mixed_latin(txt: str) -> bool:
        ascii_a = sum(1 for ch in txt if ch.isascii() and ch.isalpha())
        return ascii_a >= 3

    buckets: dict[tuple[str, str], list[dict]] = {
        ("lang", "lang::zh_en_mixed"): [],
        ("domain", "domain::tech_doc"): [],
        ("domain", "domain::civic_public"): [],
        ("domain", "domain::literary_narrative"): [],
    }
    for rec in records:
        g = rec["gold_text"]
        if has_mixed_latin(g) and len(buckets[("lang", "lang::zh_en_mixed")]) < args.max_per_domain:
            buckets[("lang", "lang::zh_en_mixed")].append(rec)
        ht = sum(1 for kw in KW_TECH if kw in g)
        hc = sum(1 for kw in KW_CIVIC if kw in g)
        hl = sum(1 for kw in KW_LIT if kw in g)
        if ht > hc and ht > hl and ht >= 1 and len(buckets[("domain", "domain::tech_doc")]) < args.max_per_domain:
            buckets[("domain", "domain::tech_doc")].append(rec)
        elif hc > ht and hc > hl and hc >= 1 and len(buckets[("domain", "domain::civic_public")]) < args.max_per_domain:
            buckets[("domain", "domain::civic_public")].append(rec)
        elif hl > ht and hl > hc and hl >= 1 and len(buckets[("domain", "domain::literary_narrative")]) < args.max_per_domain:
            buckets[("domain", "domain::literary_narrative")].append(rec)

    RuhIGoldMasterLM = build_gold_torch_model_class()
    n_layers = int(cfg["n_layers"])
    adapted_layers = list(range(max(0, n_layers - 4), n_layers))

    class LoRALinear(nn.Module):
        def __init__(self, base: nn.Linear, rank: int, alpha: float):
            super().__init__()
            self.base = base
            self.scaling = float(alpha) / float(rank)
            self.A = nn.Parameter(torch.empty((rank, base.in_features), device=base.weight.device, dtype=torch.float32))
            self.B = nn.Parameter(torch.zeros((base.out_features, rank), device=base.weight.device, dtype=torch.float32))
            nn.init.kaiming_uniform_(self.A, a=math.sqrt(5))
            self.base.weight.requires_grad_(False)

        def forward(self, x: torch.Tensor) -> torch.Tensor:
            out = self.base(x)
            return out + (F.linear(F.linear(x.float(), self.A), self.B) * self.scaling).to(out.dtype)

        @torch.no_grad()
        def delta(self) -> np.ndarray:
            return (self.scaling * (self.B.float() @ self.A.float())).cpu().numpy().astype(np.float32)

    glmf_factors = []
    for (kind, fid), recs in buckets.items():
        if len(recs) < 200:
            print(f"[factors] 跳過樣本數不足之因子 {fid} ({len(recs)})", flush=True)
            continue
        model = RuhIGoldMasterLM(cfg).to(device)
        load_weights_into_torch_lm(loaded, model)
        for p in model.parameters():
            p.requires_grad_(False)
        slots: dict[tuple[int, str], LoRALinear] = {}
        for li in adapted_layers:
            blk = model.layers[li]
            for pname, mod_parent, attr in [
                ("wq", blk.attn, "wq"),
                ("wv", blk.attn, "wv"),
                ("wo", blk.attn, "wo"),
                ("w_down", blk.ffn, "w_down"),
            ]:
                wrap = LoRALinear(getattr(mod_parent, attr), rank=args.lora_rank, alpha=args.lora_alpha)
                setattr(mod_parent, attr, wrap)
                slots[(li, pname)] = wrap
        trainable = [p for p in model.parameters() if p.requires_grad]
        opt = torch.optim.AdamW(trainable, lr=args.lr, weight_decay=0.01)

        items = []
        for rec in recs:
            seqs = []
            for txt in rec["texts"]:
                s = txt[::-1] if args.r2l else txt
                seqs.append([BOS_ID] + [char_to_id.get(ch, UNK_ID) for ch in s])
            items.append((seqs, rec["non_neural"], rec["gold_idx"]))
        model.train()
        for ep in range(args.epochs):
            random.Random(args.seed + ep).shuffle(items)
            for b0 in range(0, len(items), args.batch_size):
                batch = items[b0 : b0 + args.batch_size]
                flat, meta = [], []
                ml = 0
                for seqs, nn_sc, gidx in batch:
                    s0 = len(flat)
                    for s in seqs:
                        ml = max(ml, len(s))
                        flat.append(s)
                    meta.append((s0, len(flat), nn_sc, gidx))
                toks = torch.full((len(flat), ml), PAD_ID, dtype=torch.long, device=device)
                msk = torch.zeros((len(flat), ml - 1), dtype=torch.float32, device=device)
                for ki, s in enumerate(flat):
                    toks[ki, : len(s)] = torch.tensor(s, dtype=torch.long, device=device)
                    msk[ki, : len(s) - 1] = 1.0
                with torch.amp.autocast("cuda", dtype=torch.bfloat16):
                    lg = model(toks)
                lp = F.log_softmax(lg[:, :-1, :].float(), dim=-1)
                seq_lp = (lp.gather(-1, toks[:, 1:].unsqueeze(-1)).squeeze(-1) * msk).sum(dim=-1)
                losses = []
                for s0, s1, nn_sc, gidx in meta:
                    nn_t = torch.tensor(nn_sc, device=device, dtype=torch.float32)
                    tot = nn_t + 4.6048 * seq_lp[s0:s1]
                    losses.append(F.cross_entropy((tot / 2.0).unsqueeze(0), torch.tensor([gidx], device=device)))
                loss = torch.stack(losses).mean()
                opt.zero_grad(set_to_none=True)
                loss.backward()
                torch.nn.utils.clip_grad_norm_(trainable, 1.0)
                opt.step()

        entries = []
        for (li, pname), wrap in slots.items():
            dmat = wrap.delta()
            u, s, vt = _svd_truncate(dmat, args.svd_rank)
            entries.append({"layer": li, "proj": pname, "shape": dmat.shape, "u": u, "s": s, "vt": vt})
        glmf_factors.append({"id": fid, "kind": kind, "default_alpha": 1.0, "entries": entries})
        print(f"[factors] 完成 {fid} (samples={len(recs)}, entries={len(entries)})", flush=True)
        del model, opt
        torch.cuda.empty_cache()

    res = write_glmf0001(args.out_glmf, cfg["d_model"], cfg["n_layers"], cfg["d_ff"], glmf_factors)
    print(f"[export glmf] {res}", flush=True)
    return 0


def parse_args() -> argparse.Namespace:
    ap = argparse.ArgumentParser(description="如喜（RuhI）Phase 2 層構式 GOLD LM 訓練與量化匯出工具")
    ap.add_argument("--self-test-format", action="store_true", help="驗證 GLMH0001 (Q8 & Q4_K) 與 GLMF0001 格式不變量")
    ap.add_argument("--stage", choices=["pretrain", "mbr-distill", "factors"], help="訓練階段")
    ap.add_argument("--preset", choices=sorted(MODEL_PRESETS.keys()), default="deep")
    ap.add_argument("--r2l", action="store_true")
    ap.add_argument("--bf16", action="store_true")
    ap.add_argument("--compile", action="store_true")

    ap.add_argument("--vocab-from", default="")
    ap.add_argument("--vocab-size", type=int, default=7200)
    ap.add_argument("--lexicon", default="")
    ap.add_argument("--corpus-txt", default=str(REPO_ROOT / "eval_reports/local/c8_v2_work/corpus.txt"))
    ap.add_argument("--eval-hashes", default=str(REPO_ROOT / "eval_reports/local/eval_hashes.txt"))
    ap.add_argument("--work-dir", default=str(REPO_ROOT / "eval_reports/local/phase2_work"))
    ap.add_argument("--checkpoint", default="")
    ap.add_argument("--init-checkpoint", default="")
    ap.add_argument("--resume", action="store_true")

    ap.add_argument("--out-q8", default="")
    ap.add_argument("--out-q4k", default="")
    ap.add_argument("--max-seq-len", type=int, default=256)
    ap.add_argument("--batch-size", type=int, default=32)
    ap.add_argument("--grad-accum", type=int, default=2)
    ap.add_argument("--max-steps", type=int, default=20000)
    ap.add_argument("--warmup-steps", type=int, default=600)
    ap.add_argument("--lr", type=float, default=3e-4)
    ap.add_argument("--weight-decay", type=float, default=0.1)
    ap.add_argument("--cold-start-ratio", type=float, default=0.45)
    ap.add_argument("--log-every", type=int, default=100)
    ap.add_argument("--eval-every", type=int, default=500)
    ap.add_argument("--seed", type=int, default=20261216)

    # mbr-distill & factors options
    ap.add_argument("--base-bin", default="")
    ap.add_argument("--partner-bin", default="")
    ap.add_argument("--train-jsonl", default=str(REPO_ROOT / "eval_reports/local/c9_mbr_work/train_nbest_hard_c9.jsonl"))
    ap.add_argument("--max-records", type=int, default=0)
    ap.add_argument("--epochs", type=int, default=2)
    ap.add_argument("--beta-kl", type=float, default=1.2)
    ap.add_argument("--neural-eff-lambda", type=float, default=4.6048)
    ap.add_argument("--lambda-margin", type=float, default=0.35)
    ap.add_argument("--max-val-kl", type=float, default=0.18)
    ap.add_argument("--lora-rank", type=int, default=16)
    ap.add_argument("--lora-alpha", type=float, default=32.0)
    ap.add_argument("--svd-rank", type=int, default=16)
    ap.add_argument("--max-per-domain", type=int, default=15000)
    ap.add_argument("--out-glmf", default="")
    return ap.parse_args()


def main() -> int:
    args = parse_args()
    if args.self_test_format:
        return run_self_test_format()
    if args.stage == "pretrain":
        return run_pretrain_stage(args)
    if args.stage == "mbr-distill":
        return run_mbr_distill_stage(args)
    if args.stage == "factors":
        return run_factors_stage(args)
    print("請指定 --self-test-format 或 --stage pretrain|mbr-distill|factors。", file=sys.stderr)
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
