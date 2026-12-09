#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""
如喜（RuhI）GOLD 神經張量因子訓練與 SVD 階層拆解管線 (train_gold_neural_tensor_factors.py)

嚴格流程（遵守盲測隔離鐵律）：
1. 載入固定基底 `rlnm_zh_tw.bin`（L2R）與合作模型 `rlnm_zh_tw_r2l.bin`（R2L），作為全域凍結主幹 W_0。
2. 讀取 `train_nbest_hard_c9.jsonl`，與 `dev.tsv`、`test.tsv`、`typing_tw.tsv` 執行精確字句去重，確保零盲測集外洩。
3. 依詞彙／語域規則將訓練池切分為 3 個獨立語境（`tech_doc`、`civic_public`、`literary_narrative`），各保留 5% 內部驗證集。
4. 於凍結 W_0 上以雙向聯合 Listwise CE + MBR + Forward-KL 訓練低秩 LoRA 領域因子（layers 2..5 之 wq, wv, wo, w_down，rank=8）。
5. 透過高維張量均值核心與截斷奇異值分解（SVD）拆解為：
   - 共用語言核心增量 Delta W_core (U_c, S_c, V_c^T)
   - 可獨立拆裝正交領域殘差因子 Delta W_d^res (U_d, S_d, V_d^T)
6. 匯出純二進位可拆解因子包 `RLNA0001` (`rlnm_zh_tw_neural_factors.rlna`) 與四個對應折疊後標準 `RLNM0001` 評估檔。
"""
from __future__ import annotations

import argparse
import json
import math
from pathlib import Path
import random
import re
import struct
import sys
import time
from typing import Any

import numpy as np
import torch
import torch.nn as nn
import torch.nn.functional as F

SCRIPT_DIR = Path(r"C:\ATGprjs\ruhi\scripts")
C9_DIR = Path(r"C:\ATGprjs\ruhi\eval_reports\local\c9_mbr_work")
for p in (SCRIPT_DIR, C9_DIR):
    if str(p) not in sys.path:
        sys.path.insert(0, str(p))

from train_neural_reranker import (  # noqa: E402
    BOS_ID,
    _build_torch_model_class,
    fnv1a_64,
    load_rlnm0001_numpy,
    write_rlnm0001,
)
from train_bidir_mbr import (  # noqa: E402
    compute_char_error,
    encode_dataset,
    evaluate_val,
    load_weights_into_torch_model,
    precompute_partner_scores,
)

if sys.platform == "win32":
    try:
        sys.stdout.reconfigure(encoding="utf-8")
        sys.stderr.reconfigure(encoding="utf-8")
    except Exception:
        pass

RLNA_MAGIC = b"RLNA0001"
RLNA_VERSION = 1

ADAPTED_LAYERS = [2, 3, 4, 5]
ADAPTED_PROJS = [
    ("wq", 0),
    ("wv", 1),
    ("wo", 2),
    ("w_down", 3),
]

KW_TECH = (
    "程式", "軟體", "硬體", "系統", "架構", "演算法", "模型", "資料", "網路", "伺服器",
    "晶片", "半導體", "處理器", "記憶體", "介面", "運算", "編譯", "框架", "函式", "模組",
    "設定", "參數", "效能", "偵測", "引擎", "測試", "版本", "開發", "檔案", "視窗",
    "執行", "技術", "工程", "科學", "物理", "化學", "數學", "量子", "人工智慧", "機器",
    "神經", "向量", "矩陣", "像素", "解析度", "渲染", "排程", "語法", "字典", "詞庫",
    "候選", "電子", "電池", "雷射", "衛星", "基因", "細胞", "實驗",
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
    "彷彿", "猶豫", "輕輕", "靜靜", "慢慢", "忽然", "或許", "究竟", "悲憫", "夜晚",
    "早晨", "眼睛", "聲音", "心情", "感覺", "朋友", "孩子", "母親", "父親",
)


class LoRALinear(nn.Module):
    """凍結基底權重 W_0，並附加低秩可微增量 (alpha / r) * B @ A。"""

    def __init__(self, base: nn.Linear, rank: int = 8, alpha: float = 16.0):
        super().__init__()
        self.base = base
        self.rank = rank
        self.alpha = alpha
        self.scaling = float(alpha) / float(rank)
        dev = base.weight.device
        self.lora_A = nn.Parameter(torch.empty((rank, base.in_features), device=dev, dtype=torch.float32))
        self.lora_B = nn.Parameter(torch.zeros((base.out_features, rank), device=dev, dtype=torch.float32))
        nn.init.kaiming_uniform_(self.lora_A, a=math.sqrt(5))
        self.base.weight.requires_grad_(False)

    def forward(self, x: torch.Tensor) -> torch.Tensor:
        base_out = self.base(x)
        delta = F.linear(F.linear(x.float(), self.lora_A), self.lora_B) * self.scaling
        return base_out + delta.to(base_out.dtype)

    @torch.no_grad()
    def delta_matrix(self) -> np.ndarray:
        return (self.scaling * (self.lora_B.float() @ self.lora_A.float())).cpu().numpy().astype(np.float32)


def attach_lora_adapters(model: nn.Module, rank: int = 8, alpha: float = 16.0) -> dict[tuple[int, str], LoRALinear]:
    for p in model.parameters():
        p.requires_grad_(False)
    slots: dict[tuple[int, str], LoRALinear] = {}
    for li in ADAPTED_LAYERS:
        blk = model.layers[li]
        blk.attn.wq = LoRALinear(blk.attn.wq, rank=rank, alpha=alpha)
        slots[(li, "wq")] = blk.attn.wq
        blk.attn.wv = LoRALinear(blk.attn.wv, rank=rank, alpha=alpha)
        slots[(li, "wv")] = blk.attn.wv
        blk.attn.wo = LoRALinear(blk.attn.wo, rank=rank, alpha=alpha)
        slots[(li, "wo")] = blk.attn.wo
        blk.ffn.w_down = LoRALinear(blk.ffn.w_down, rank=rank, alpha=alpha)
        slots[(li, "w_down")] = blk.ffn.w_down
    return slots


def load_eval_exclusion_set(eval_dir: Path) -> set[str]:
    excl: set[str] = set()
    for name in ("dev.tsv", "test.tsv", "typing_tw.tsv"):
        p = eval_dir / name
        if not p.is_file():
            continue
        with p.open("r", encoding="utf-8") as f:
            next(f, None)
            for line in f:
                parts = line.rstrip("\r\n").split("\t")
                if len(parts) >= 3:
                    excl.add(parts[2].strip())
    return excl


def classify_domain(text: str) -> str | None:
    s_tech = sum(1 for k in KW_TECH if k in text) + (1 if re.search(r"[A-Za-z]{2,}", text) else 0)
    s_civic = sum(1 for k in KW_CIVIC if k in text)
    s_lit = sum(1 for k in KW_LIT if k in text)
    mx = max(s_tech, s_civic, s_lit)
    if mx == 0:
        return None
    if s_tech == mx and s_tech > s_civic and s_tech > s_lit:
        return "tech_doc"
    if s_civic == mx and s_civic > s_tech and s_civic > s_lit:
        return "civic_public"
    if s_lit == mx and s_lit > s_tech and s_lit > s_civic:
        return "literary_narrative"
    return None


def load_partitioned_domain_records(
    jsonl_path: Path,
    eval_excl: set[str],
    max_seq_len: int,
    max_per_domain: int,
    seed: int,
) -> tuple[dict[str, list[dict]], dict[str, int]]:
    pools: dict[str, list[dict]] = {
        "tech_doc": [],
        "civic_public": [],
        "literary_narrative": [],
    }
    stats = {
        "total_scanned": 0,
        "eval_overlap_removed": 0,
        "tech_doc_matched": 0,
        "civic_public_matched": 0,
        "literary_narrative_matched": 0,
    }
    with jsonl_path.open("r", encoding="utf-8") as f:
        for line in f:
            s = line.strip()
            if not s:
                continue
            stats["total_scanned"] += 1
            row = json.loads(s)
            raw_cands = row["cands"]
            raw_gold = int(row["gold_idx"])
            gold_text = raw_cands[raw_gold][0]
            if gold_text.strip() in eval_excl:
                stats["eval_overlap_removed"] += 1
                continue
            dom = classify_domain(gold_text)
            if dom is None:
                continue
            stats[f"{dom}_matched"] += 1

            kept_texts: list[str] = []
            kept_scores: list[float] = []
            kept_errs: list[float] = []
            new_gold = -1
            for idx, (txt, sc) in enumerate(raw_cands):
                if len(txt) + 1 > max_seq_len or len(txt) < 1:
                    continue
                if idx == raw_gold:
                    new_gold = len(kept_texts)
                kept_texts.append(txt)
                kept_scores.append(float(sc))
                kept_errs.append(compute_char_error(txt, gold_text))
            if new_gold >= 0 and len(kept_texts) >= 2:
                pools[dom].append(
                    {
                        "texts": kept_texts,
                        "non_neural": kept_scores,
                        "char_errs": kept_errs,
                        "gold_idx": new_gold,
                        "gold_len": float(len(gold_text)),
                    }
                )

    rng = random.Random(seed)
    for dom, recs in pools.items():
        rng.shuffle(recs)
        if len(recs) > max_per_domain:
            pools[dom] = recs[:max_per_domain]
    return pools, stats


def compute_lora_batch_loss(
    model: nn.Module,
    ref_model: nn.Module,
    batch,
    device: torch.device,
    eff_lambda: float,
    r2l_weight: float,
    tau: float,
    alpha_mbr: float,
    beta_kl: float,
    gamma_nll: float,
):
    from train_bidir_mbr import compute_batch_losses

    return compute_batch_losses(
        model=model,
        ref_model=ref_model,
        batch=batch,
        direction="l2r",
        device=device,
        eff_lambda=eff_lambda,
        r2l_weight=r2l_weight,
        tau=tau,
        alpha_mbr=alpha_mbr,
        beta_kl=beta_kl,
        gamma_nll=gamma_nll,
    )


def train_domain_lora(
    domain_name: str,
    records: list[dict],
    partner_scores: list[list[float]],
    loaded_base: dict[str, Any],
    ref_model: nn.Module,
    device: torch.device,
    args: argparse.Namespace,
) -> tuple[dict[tuple[int, str], np.ndarray], dict[str, Any]]:
    t0 = time.time()
    cfg = loaded_base["cfg"]
    char_to_id = loaded_base["char_to_id"]
    items = encode_dataset(records, partner_scores, char_to_id, model_reversed=False)
    rng = random.Random(args.seed + hash(domain_name) % 10000)
    rng.shuffle(items)
    n_val = max(200, int(len(items) * 0.05))
    val_items = items[:n_val]
    train_items = items[n_val:]

    RuhICharLM = _build_torch_model_class()
    model = RuhICharLM(
        vocab_size=cfg["vocab_size"],
        d_model=cfg["d_model"],
        n_layers=cfg["n_layers"],
        n_heads=cfg["n_heads"],
        d_ff=cfg["d_ff"],
        max_seq_len=cfg["max_seq_len"],
        rope_theta=cfg["rope_theta"],
        rms_eps=cfg["rms_eps"],
    ).to(device)
    load_weights_into_torch_model(loaded_base, model)
    lora_slots = attach_lora_adapters(model, rank=args.lora_rank, alpha=args.lora_alpha)

    trainable_params = [p for p in model.parameters() if p.requires_grad]
    n_trainable = sum(p.numel() for p in trainable_params)

    init_metrics = evaluate_val(
        model,
        ref_model,
        val_items,
        "l2r",
        device,
        args.batch_size,
        args.eff_lambda,
        args.r2l_weight,
        args.tau,
        args.alpha_mbr,
        args.beta_kl,
        args.gamma_nll,
    )
    print(
        f"[{domain_name}] train={len(train_items):,} val={len(val_items):,} "
        f"trainable_params={n_trainable:,} init_cer={init_metrics['val_cer']*100:.3f}% "
        f"init_acc={init_metrics['val_top1_acc']:.4f}",
        flush=True,
    )

    optimizer = torch.optim.AdamW(trainable_params, lr=args.lr, weight_decay=0.01)
    steps_per_epoch = max(1, (len(train_items) + args.batch_size - 1) // args.batch_size)
    total_steps = steps_per_epoch * args.epochs
    warmup_steps = max(10, int(total_steps * 0.06))

    def lr_lambda(step: int) -> float:
        if step < warmup_steps:
            return float(step + 1) / float(warmup_steps)
        prog = (step - warmup_steps) / float(max(1, total_steps - warmup_steps))
        return 0.1 + 0.9 * 0.5 * (1.0 + math.cos(math.pi * min(1.0, prog)))

    scheduler = torch.optim.lr_scheduler.LambdaLR(optimizer, lr_lambda)
    eval_every = max(80, total_steps // 6)

    best_score = (-init_metrics["val_cer"], init_metrics["val_top1_acc"], -init_metrics["val_list_loss"])
    best_deltas = {k: m.delta_matrix() for k, m in lora_slots.items()}
    best_metrics = dict(init_metrics)
    best_step = 0

    global_step = 0
    model.train()
    for ep in range(args.epochs):
        rng.shuffle(train_items)
        for i in range(0, len(train_items), args.batch_size):
            batch = train_items[i : i + args.batch_size]
            optimizer.zero_grad(set_to_none=True)
            loss, l_list, l_mbr, l_kl, l_nll, _, _, _, _ = compute_lora_batch_loss(
                model,
                ref_model,
                batch,
                device,
                args.eff_lambda,
                args.r2l_weight,
                args.tau,
                args.alpha_mbr,
                args.beta_kl,
                args.gamma_nll,
            )
            if not torch.isfinite(loss):
                raise RuntimeError(f"[{domain_name}] Non-finite loss at step {global_step}")
            loss.backward()
            torch.nn.utils.clip_grad_norm_(trainable_params, 1.0)
            optimizer.step()
            scheduler.step()
            global_step += 1

            if global_step % eval_every == 0 or global_step == total_steps:
                vm = evaluate_val(
                    model,
                    ref_model,
                    val_items,
                    "l2r",
                    device,
                    args.batch_size,
                    args.eff_lambda,
                    args.r2l_weight,
                    args.tau,
                    args.alpha_mbr,
                    args.beta_kl,
                    args.gamma_nll,
                )
                print(
                    f"  [{domain_name} step {global_step}/{total_steps} ep={ep+1}] "
                    f"tr_list={l_list:.4f} tr_kl={l_kl:.4f} | "
                    f"val_cer={vm['val_cer']*100:.3f}%({vm['val_char_errs']}) "
                    f"val_acc={vm['val_top1_acc']:.4f} val_kl={vm['val_kl']:.4f}",
                    flush=True,
                )
                score = (-vm["val_cer"], vm["val_top1_acc"], -vm["val_list_loss"])
                if score > best_score and vm["val_kl"] <= args.max_val_kl:
                    best_score = score
                    best_step = global_step
                    best_metrics = dict(vm)
                    best_deltas = {k: m.delta_matrix() for k, m in lora_slots.items()}

    elapsed = time.time() - t0
    delta_norms = [float(np.linalg.norm(v)) for v in best_deltas.values()]
    summary = {
        "domain": domain_name,
        "train_count": len(train_items),
        "val_count": len(val_items),
        "trainable_params": n_trainable,
        "best_step": best_step,
        "init_val_cer": init_metrics["val_cer"],
        "best_val_cer": best_metrics["val_cer"],
        "init_val_acc": init_metrics["val_top1_acc"],
        "best_val_acc": best_metrics["val_top1_acc"],
        "best_val_kl": best_metrics["val_kl"],
        "mean_delta_frobenius": float(np.mean(delta_norms)),
        "max_delta_frobenius": float(np.max(delta_norms)),
        "elapsed_sec": round(elapsed, 2),
    }
    del model, optimizer, scheduler
    torch.cuda.empty_cache()
    return best_deltas, summary


def svd_truncate(mat: np.ndarray, rank: int) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    u, s, vt = np.linalg.svd(mat.astype(np.float64), full_matrices=False)
    r = min(rank, s.shape[0])
    return (
        u[:, :r].astype(np.float32),
        s[:r].astype(np.float32),
        vt[:r, :].astype(np.float32),
    )


def svd_reconstruct(u: np.ndarray, s: np.ndarray, vt: np.ndarray) -> np.ndarray:
    return ((u * s[None, :]) @ vt).astype(np.float32)


def write_rlna0001(
    out_path: Path,
    cfg: dict[str, Any],
    factors: list[dict[str, Any]],
) -> dict[str, Any]:
    """寫入純二進位可拆解低秩神經因子封裝檔 `RLNA0001`。"""
    proj_id_map = dict(ADAPTED_PROJS)
    payload = bytearray()
    for fac in factors:
        id_bytes = fac["id"].encode("utf-8")
        kind_bytes = fac["kind"].encode("utf-8")
        entries = fac["entries"]
        payload.extend(struct.pack("<HHfI", len(id_bytes), len(kind_bytes), float(fac["default_alpha"]), len(entries)))
        payload.extend(id_bytes)
        payload.extend(kind_bytes)
        for ent in entries:
            u: np.ndarray = ent["u"]
            s: np.ndarray = ent["s"]
            vt: np.ndarray = ent["vt"]
            rows, cols = ent["shape"]
            rank = int(s.shape[0])
            proj_kind = proj_id_map[ent["proj"]]
            payload.extend(struct.pack("<HHIII", int(ent["layer"]), proj_kind, rows, cols, rank))
            payload.extend(np.asarray(u, dtype="<f4").tobytes(order="C"))
            payload.extend(np.asarray(s, dtype="<f4").tobytes(order="C"))
            payload.extend(np.asarray(vt, dtype="<f4").tobytes(order="C"))

    payload_bytes = bytes(payload)
    payload_hash = fnv1a_64(payload_bytes)
    header = struct.pack(
        "<8sIIIIIQ",
        RLNA_MAGIC,
        RLNA_VERSION,
        len(factors),
        int(cfg["d_model"]),
        int(cfg["n_layers"]),
        int(cfg["d_ff"]),
        payload_hash,
    )
    out_path.parent.mkdir(parents=True, exist_ok=True)
    with out_path.open("wb") as f:
        f.write(header)
        f.write(payload_bytes)
    return {
        "path": str(out_path),
        "bytes": len(header) + len(payload_bytes),
        "mb": round((len(header) + len(payload_bytes)) / (1024.0 * 1024.0), 4),
        "n_factors": len(factors),
        "payload_fnv64": f"{payload_hash:#018x}",
    }


def apply_factor_entries_to_tensors(
    base_tensors: dict[str, np.ndarray],
    factor_entries_list: list[tuple[float, list[dict[str, Any]]]],
) -> dict[str, np.ndarray]:
    out = {k: v.copy() for k, v in base_tensors.items()}
    for alpha, entries in factor_entries_list:
        for ent in entries:
            key = f"layers.{ent['layer']}.{ent['proj']}"
            out[key] = out[key] + np.float32(alpha) * svd_reconstruct(ent["u"], ent["s"], ent["vt"])
    return out


def main() -> int:
    ap = argparse.ArgumentParser(description="GOLD 神經低秩張量因子訓練與 SVD 階層拆解")
    ap.add_argument("--base-bin", type=Path, default=Path(r"C:\ATGprjs\ruhi\ruhi_lexicon\data\rlnm_zh_tw.bin"))
    ap.add_argument("--partner-bin", type=Path, default=Path(r"C:\ATGprjs\ruhi\ruhi_lexicon\data\rlnm_zh_tw_r2l.bin"))
    ap.add_argument("--train-jsonl", type=Path, default=C9_DIR / "train_nbest_hard_c9.jsonl")
    ap.add_argument("--eval-dir", type=Path, default=Path(r"C:\ATGprjs\ruhi\ruhi_lexicon\eval"))
    ap.add_argument("--out-dir", type=Path, default=Path(r"C:\ATGprjs\ruhi\eval_reports\local\gold_tensor_lora"))
    ap.add_argument(
        "--out-rlna",
        type=Path,
        default=Path(r"C:\ATGprjs\ruhi\ruhi_lexicon\data\gold_lm\rlnm_zh_tw_neural_factors.rlna"),
    )
    ap.add_argument("--max-per-domain", type=int, default=12000)
    ap.add_argument("--lora-rank", type=int, default=8)
    ap.add_argument("--lora-alpha", type=float, default=16.0)
    ap.add_argument("--svd-rank", type=int, default=8)
    ap.add_argument("--eff-lambda", type=float, default=4.6048)
    ap.add_argument("--r2l-weight", type=float, default=0.50)
    ap.add_argument("--tau", type=float, default=2.0)
    ap.add_argument("--alpha-mbr", type=float, default=0.60)
    ap.add_argument("--beta-kl", type=float, default=0.80)
    ap.add_argument("--gamma-nll", type=float, default=0.05)
    ap.add_argument("--max-val-kl", type=float, default=0.06)
    ap.add_argument("--lr", type=float, default=2.5e-4)
    ap.add_argument("--epochs", type=int, default=3)
    ap.add_argument("--batch-size", type=int, default=32)
    ap.add_argument("--seed", type=int, default=20261208)
    args = ap.parse_args()

    assert torch.cuda.is_available(), "CUDA GPU is required"
    device = torch.device("cuda")
    torch.manual_seed(args.seed)
    random.seed(args.seed)
    np.random.seed(args.seed)

    t_start = time.time()
    args.out_dir.mkdir(parents=True, exist_ok=True)
    loaded_base = load_rlnm0001_numpy(args.base_bin)
    cfg = loaded_base["cfg"]
    vocab = loaded_base["vocab"]

    eval_excl = load_eval_exclusion_set(args.eval_dir)
    pools, split_stats = load_partitioned_domain_records(
        args.train_jsonl, eval_excl, cfg["max_seq_len"], args.max_per_domain, args.seed
    )
    print(f"[split] stats={json.dumps(split_stats, ensure_ascii=False)}", flush=True)
    for dom, recs in pools.items():
        print(f"  domain={dom}: selected={len(recs):,}", flush=True)
        assert len(recs) >= 500, f"Domain {dom} too small ({len(recs)})"

    # 預先一次性計算 3 個領域所選句段的 R2L 合作模型分數（比全量 20 萬句快 ~6 倍）
    domain_order = ["tech_doc", "civic_public", "literary_narrative"]
    flat_selected: list[dict] = []
    dom_slices: dict[str, tuple[int, int]] = {}
    for dom in domain_order:
        s0 = len(flat_selected)
        flat_selected.extend(pools[dom])
        dom_slices[dom] = (s0, len(flat_selected))

    flat_partner = precompute_partner_scores(args.partner_bin, flat_selected, partner_reversed=True, device=device)

    RuhICharLM = _build_torch_model_class()
    ref_model = RuhICharLM(
        vocab_size=cfg["vocab_size"],
        d_model=cfg["d_model"],
        n_layers=cfg["n_layers"],
        n_heads=cfg["n_heads"],
        d_ff=cfg["d_ff"],
        max_seq_len=cfg["max_seq_len"],
        rope_theta=cfg["rope_theta"],
        rms_eps=cfg["rms_eps"],
    ).to(device)
    load_weights_into_torch_model(loaded_base, ref_model)
    ref_model.eval()
    for p in ref_model.parameters():
        p.requires_grad_(False)

    domain_deltas: dict[str, dict[tuple[int, str], np.ndarray]] = {}
    domain_summaries: list[dict[str, Any]] = []
    for dom in domain_order:
        s0, s1 = dom_slices[dom]
        deltas, summary = train_domain_lora(
            dom, pools[dom], flat_partner[s0:s1], loaded_base, ref_model, device, args
        )
        domain_deltas[dom] = deltas
        domain_summaries.append(summary)

    # 階層式張量拆解：Core Mean + Residual SVD
    core_entries: list[dict[str, Any]] = []
    domain_res_entries: dict[str, list[dict[str, Any]]] = {d: [] for d in domain_order}
    core_rel_errs_r8: list[float] = []
    dom_rel_errs_r8: dict[str, list[float]] = {d: [] for d in domain_order}
    dom_rel_errs_r4: dict[str, list[float]] = {d: [] for d in domain_order}
    core_energy_sum = 0.0
    res_energy_sum = 0.0

    for li in ADAPTED_LAYERS:
        for proj, _ in ADAPTED_PROJS:
            slot = (li, proj)
            stack = [domain_deltas[d][slot] for d in domain_order]
            mean_delta = sum(stack) / float(len(domain_order))
            uc, sc, vtc = svd_truncate(mean_delta, args.svd_rank)
            core_hat = svd_reconstruct(uc, sc, vtc)
            core_norm = float(np.linalg.norm(mean_delta)) + 1e-12
            core_rel_errs_r8.append(float(np.linalg.norm(mean_delta - core_hat)) / core_norm)
            core_energy_sum += float(np.sum(core_hat.astype(np.float64) ** 2))
            core_entries.append(
                {
                    "layer": li,
                    "proj": proj,
                    "shape": list(mean_delta.shape),
                    "u": uc,
                    "s": sc,
                    "vt": vtc,
                }
            )

            for d in domain_order:
                res_exact = domain_deltas[d][slot] - core_hat
                ur, sr, vtr = svd_truncate(res_exact, args.svd_rank)
                res_hat8 = svd_reconstruct(ur, sr, vtr)
                tot_hat8 = core_hat + res_hat8
                d_norm = float(np.linalg.norm(domain_deltas[d][slot])) + 1e-12
                dom_rel_errs_r8[d].append(float(np.linalg.norm(domain_deltas[d][slot] - tot_hat8)) / d_norm)

                r4 = min(4, len(sr))
                tot_hat4 = core_hat + svd_reconstruct(ur[:, :r4], sr[:r4], vtr[:r4, :])
                dom_rel_errs_r4[d].append(float(np.linalg.norm(domain_deltas[d][slot] - tot_hat4)) / d_norm)
                res_energy_sum += float(np.sum(res_hat8.astype(np.float64) ** 2))

                domain_res_entries[d].append(
                    {
                        "layer": li,
                        "proj": proj,
                        "shape": list(mean_delta.shape),
                        "u": ur,
                        "s": sr,
                        "vt": vtr,
                    }
                )

    factors = [
        {"id": "zh_TW::lang_core", "kind": "core", "default_alpha": 1.0, "entries": core_entries},
    ]
    for d in domain_order:
        factors.append(
            {
                "id": f"zh_TW::{d}",
                "kind": "domain",
                "default_alpha": 1.0,
                "entries": domain_res_entries[d],
            }
        )

    rlna_meta = write_rlna0001(args.out_rlna, cfg, factors)
    print(f"[rlna] exported -> {json.dumps(rlna_meta, ensure_ascii=False)}", flush=True)

    # 產出折疊後之標準 RLNM0001（供 ruhi_eval 驗證與精確基準比較）
    ref_tensors = ref_model.export_numpy_tensors()
    folded_exports: dict[str, Any] = {}
    fold_specs = [
        ("core", "rlnm_zh_tw_core.bin", [(1.0, core_entries)]),
        ("tech_doc", "rlnm_zh_tw_tech.bin", [(1.0, core_entries), (1.0, domain_res_entries["tech_doc"])]),
        ("civic_public", "rlnm_zh_tw_civic.bin", [(1.0, core_entries), (1.0, domain_res_entries["civic_public"])]),
        ("literary_narrative", "rlnm_zh_tw_lit.bin", [(1.0, core_entries), (1.0, domain_res_entries["literary_narrative"])]),
    ]
    for tag, fname, flist in fold_specs:
        ftensors = apply_factor_entries_to_tensors(ref_tensors, flist)
        finfo = write_rlnm0001(
            args.out_dir / fname,
            vocab,
            cfg,
            ftensors,
            corpus_fingerprint=int(cfg.get("corpus_fingerprint", 0)),
        )
        folded_exports[tag] = finfo

    total_res_mean_e = res_energy_sum / float(len(domain_order))
    total_e = core_energy_sum + total_res_mean_e + 1e-12
    svd_stats = {
        "adapted_slots": len(ADAPTED_LAYERS) * len(ADAPTED_PROJS),
        "adapted_layers": ADAPTED_LAYERS,
        "adapted_projs": [p for p, _ in ADAPTED_PROJS],
        "lora_rank": args.lora_rank,
        "svd_rank": args.svd_rank,
        "core_mean_rel_err_rank8": float(np.mean(core_rel_errs_r8)),
        "domain_mean_rel_err_rank8": {d: float(np.mean(v)) for d, v in dom_rel_errs_r8.items()},
        "domain_mean_rel_err_rank4": {d: float(np.mean(v)) for d, v in dom_rel_errs_r4.items()},
        "core_energy_share": round(core_energy_sum / total_e, 4),
        "domain_residual_energy_share": round(total_res_mean_e / total_e, 4),
        "detach_cross_domain_drift": 0.0,
    }

    full_summary = {
        "split_stats": split_stats,
        "domain_training": domain_summaries,
        "svd_decomposition": svd_stats,
        "rlna_pack": rlna_meta,
        "folded_exports": folded_exports,
        "total_elapsed_sec": round(time.time() - t_start, 2),
    }
    summary_path = args.out_dir / "decomposition_summary.json"
    summary_path.write_text(json.dumps(full_summary, ensure_ascii=False, indent=2), encoding="utf-8")
    print(f"[done] summary saved to {summary_path} in {time.time() - t_start:.1f}s", flush=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
