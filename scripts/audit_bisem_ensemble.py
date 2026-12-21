#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""
如喜（RuhI）Deep-XL L2R+R2L × BiSem-70M v1/v2 聯合重排稽核腳本
(scripts/audit_bisem_ensemble.py)

嚴格對齊 `ruhi-core/src/bin/ruhi_reranker.rs` 與 `ruhi-core/src/router/neural_reranker.rs`：
1. 載入 `dev_nbest_v2.jsonl`（由當前引擎產出，僅供離線診斷對比）。
2. 以生產版 `Deep-XL MBR L2R + R2L Q8`（`neural_lambda=5.0`, `structural_fusion_bonus`）計算基準總分。
3. 分別以 `BiSem v1 Q8` 與 `BiSem v2 Q8` 執行：
   - 單模型獨立評估（`dev_nbest_v2.jsonl` 網格、`bisem_probe_suite.json` logsigmoid / raw critic / OOV POS）
   - 疊加至 `Deep-XL` 之融合權重掃描（`bisem_weight` ∈ [0.00..0.70]，精準對齊 `apply_bisem_bonus_with`：`scores[i] += w * (bv - b0)`）
   - 分類錯誤與 McNemar 勝敗統計
"""
from __future__ import annotations

import argparse
from collections import defaultdict
import json
import math
from pathlib import Path
import sys
import time
from typing import Any

import numpy as np

SCRIPT_DIR = Path(__file__).resolve().parent
REPO_ROOT = SCRIPT_DIR.parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from train_bisem_analyst import (  # noqa: E402
    BiSemDataLoader,
    evaluate_all,
)
from train_bisem_mbr import (  # noqa: E402
    compute_char_error,
    compute_dev_non_neural_score,
    evaluate_dev_nbest,
    evaluate_raw_critic_probe,
    load_glmb_into_model,
    pack_padded,
)
from train_gold_hierarchical_lm import (  # noqa: E402
    BOS_ID,
    EOS_ID,
    PAD_ID,
    UNK_ID,
    build_gold_torch_model_class,
    load_glmh_or_rlnm_numpy,
)

import torch  # noqa: E402
import torch.nn.functional as F  # noqa: E402


def load_causal_glmh_model(path: Path, device: torch.device) -> tuple[Any, dict[str, int]]:
    d = load_glmh_or_rlnm_numpy(path)
    RuhIGoldMasterLM = build_gold_torch_model_class()
    model = RuhIGoldMasterLM(d["cfg"]).to(device)
    with torch.no_grad():
        model.tok_emb.weight.copy_(torch.from_numpy(d["tok_emb"]))
        model.norm_final.weight.copy_(torch.from_numpy(d["norm_final"]))
        for li, ld in enumerate(d["layers"]):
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
    model.eval()
    return model, d["char_to_id"]


@torch.no_grad()
def score_causal_flat(
    model: Any,
    char_to_id: dict[str, int],
    texts: list[str],
    device: torch.device,
    amp_dtype: torch.dtype,
    reverse: bool = False,
    batch_size: int = 256,
) -> list[float]:
    seqs: list[list[int]] = []
    for t in texts:
        chars = list(reversed(t)) if reverse else list(t)
        ids = [BOS_ID] + [char_to_id.get(ch, UNK_ID) for ch in chars] + [EOS_ID]
        seqs.append(ids)
    order = sorted(range(len(seqs)), key=lambda i: len(seqs[i]))
    out = [0.0] * len(seqs)
    for start in range(0, len(order), batch_size):
        idxs = order[start : start + batch_size]
        max_l = max(len(seqs[j]) for j in idxs)
        buf = np.full((len(idxs), max_l), PAD_ID, dtype=np.int64)
        lens = []
        for bi, j in enumerate(idxs):
            s = seqs[j]
            buf[bi, : len(s)] = s
            lens.append(len(s))
        inp = torch.from_numpy(buf).to(device, non_blocking=True)
        with torch.amp.autocast("cuda", dtype=amp_dtype):
            logits = model(inp[:, :-1]).float()
        lp = F.log_softmax(logits, dim=-1)
        tgt = inp[:, 1:]
        tok_lp = lp.gather(dim=-1, index=tgt.unsqueeze(-1)).squeeze(-1)
        for bi, j in enumerate(idxs):
            # Sum logP from BOS->c0 .. c_{n-1}->EOS
            out[j] = float(tok_lp[bi, : lens[bi] - 1].sum().item())
    return out


@torch.no_grad()
def score_bisem_flat(
    model: Any,
    c2i: dict[str, int],
    texts: list[str],
    max_seq_len: int,
    device: torch.device,
    amp_dtype: torch.dtype,
    batch_size: int = 256,
) -> list[float]:
    seqs = [([BOS_ID] + [c2i.get(ch, UNK_ID) for ch in t] + [EOS_ID])[:max_seq_len] for t in texts]
    order = sorted(range(len(seqs)), key=lambda i: len(seqs[i]))
    out = [0.0] * len(seqs)
    for start in range(0, len(order), batch_size):
        idxs = order[start : start + batch_size]
        sub = [seqs[j] for j in idxs]
        tok_ids, tgt_mask = pack_padded(sub, device)
        with torch.amp.autocast("cuda", dtype=amp_dtype):
            clog = model.critic_logits(model.encode(tok_ids, has_pad=True)).float()
        sc = (clog * tgt_mask).sum(dim=-1).cpu().tolist()
        for j, v in zip(idxs, sc):
            out[j] = float(v)
    return out


def eval_ensemble(
    groups: list[dict[str, Any]],
    deep_scores: list[list[float]],
    bisem_scores: list[list[float]],
    weight: float,
    baseline_errs_per_sent: list[int] | None = None,
) -> dict[str, Any]:
    tot_errs = 0
    tot_chars = 0
    exact = 0
    cats: dict[str, list[int]] = defaultdict(lambda: [0, 0])
    wins = 0
    losses = 0
    errs_per_sent: list[int] = []

    for gi, g in enumerate(groups):
        ds = deep_scores[gi]
        bs = bisem_scores[gi]
        b0 = bs[0]
        # Exact match to ruhi_reranker.rs::apply_bisem_bonus_with
        best_i = 0
        best_sc = ds[0]
        for k in range(1, len(ds)):
            sc = ds[k] + (weight * (bs[k] - b0) if weight > 0.0 else 0.0)
            if sc > best_sc:
                best_sc = sc
                best_i = k
        err = int(round(g["errs"][best_i]))
        tot_errs += err
        tot_chars += g["gold_len"]
        if err == 0:
            exact += 1
        cats[g["category"]][0] += err
        cats[g["category"]][1] += g["gold_len"]
        errs_per_sent.append(err)
        if baseline_errs_per_sent is not None:
            if err < baseline_errs_per_sent[gi]:
                wins += 1
            elif err > baseline_errs_per_sent[gi]:
                losses += 1

    rep: dict[str, Any] = {
        "bisem_weight": weight,
        "total_chars": tot_chars,
        "total_errs": tot_errs,
        "cer_pct": round(100.0 * tot_errs / max(1, tot_chars), 4),
        "exact_match": exact,
        "sent_acc_pct": round(100.0 * exact / max(1, len(groups)), 2),
        "categories": {
            cat: {"errs": v[0], "chars": v[1], "cer_pct": round(100.0 * v[0] / max(1, v[1]), 2)}
            for cat, v in sorted(cats.items())
        },
    }
    if baseline_errs_per_sent is not None:
        rep["delta_errs_vs_deep"] = tot_errs - sum(baseline_errs_per_sent)
        rep["sent_improved"] = wins
        rep["sent_degraded"] = losses
    return rep, errs_per_sent


def main() -> int:
    ap = argparse.ArgumentParser(description="Deep-XL + BiSem v1/v2 聯合重排稽核")
    ap.add_argument("--dev-nbest", type=Path, default=REPO_ROOT / "eval_reports/local/bisem_70m_mbr_v2/dev_nbest_v2.jsonl")
    ap.add_argument("--data-dir", type=Path, default=REPO_ROOT / "eval_reports/local/bisem_70m_data")
    ap.add_argument("--probe-path", type=Path, default=REPO_ROOT / "ruhi_lexicon/eval/bisem_probe_suite.json")
    ap.add_argument("--deep-l2r", type=Path, default=REPO_ROOT / "eval_reports/local/phase2_deep_xl/deep_xl_mbr_l2r_q8.glmh")
    ap.add_argument("--deep-r2l", type=Path, default=REPO_ROOT / "eval_reports/local/phase2_deep_xl/deep_xl_mbr_r2l_q8.glmh")
    ap.add_argument("--bisem-v1", type=Path, default=REPO_ROOT / "eval_reports/local/bisem_70m_mbr/bisem70m_mbr_q8.glmb")
    ap.add_argument("--bisem-v2", type=Path, default=REPO_ROOT / "eval_reports/local/bisem_70m_mbr_v2/bisem70m_mbr_q8.glmb")
    ap.add_argument("--bisem-v3", type=Path, default=None)
    ap.add_argument("--bisem-v4", type=Path, default=None)
    ap.add_argument("--neural-lambda", type=float, default=5.0)
    ap.add_argument("--out", type=Path, default=REPO_ROOT / "eval_reports/local/bisem_70m_mbr_v2/ensemble_audit.json")
    args = ap.parse_args()

    t0 = time.time()
    device = torch.device("cuda" if torch.cuda.is_available() else "cpu")
    amp_dtype = torch.bfloat16 if device.type == "cuda" else torch.float32
    dl = BiSemDataLoader(args.data_dir, seed=42, max_seq_len=256)

    groups: list[dict[str, Any]] = []
    flat_texts: list[str] = []
    slices: list[tuple[int, int]] = []
    with args.dev_nbest.open("r", encoding="utf-8") as f:
        for line in f:
            s = line.strip()
            if not s:
                continue
            r = json.loads(s)
            gold = r["gold"]
            cands = r["candidates"]
            texts = [c["text"] for c in cands]
            nn_scores = [compute_dev_non_neural_score(c, lam=args.neural_lambda) for c in cands]
            errs = [compute_char_error(t, gold) for t in texts]
            seqs = [([BOS_ID] + [dl.c2i.get(ch, UNK_ID) for ch in t] + [EOS_ID])[:256] for t in texts]
            s0 = len(flat_texts)
            flat_texts.extend(texts)
            slices.append((s0, len(flat_texts)))
            groups.append(
                {
                    "category": r.get("category", "unknown"),
                    "gold": gold,
                    "gold_len": len(gold),
                    "seqs": seqs,
                    "nn_scores": nn_scores,
                    "errs": errs,
                }
            )
    print(f"[audit] loaded {len(groups)} dev sentences, {len(flat_texts):,} total candidates", flush=True)

    # 1. Score with Deep-XL L2R + R2L Q8 (matching r2l_blend_weight("") = 0.50 + top-1 anchored blend)
    print(f"[audit] scoring Deep-XL L2R ({args.deep_l2r.name})...", flush=True)
    m_l2r, c2i_l = load_causal_glmh_model(args.deep_l2r, device)
    sc_l2r = score_causal_flat(m_l2r, c2i_l, flat_texts, device, amp_dtype, reverse=False)
    del m_l2r
    torch.cuda.empty_cache()

    print(f"[audit] scoring Deep-XL R2L ({args.deep_r2l.name})...", flush=True)
    m_r2l, c2i_r = load_causal_glmh_model(args.deep_r2l, device)
    sc_r2l = score_causal_flat(m_r2l, c2i_r, flat_texts, device, amp_dtype, reverse=True)
    del m_r2l
    torch.cuda.empty_cache()

    deep_scores: list[list[float]] = []
    for gi, (g, (s0, s1)) in enumerate(zip(groups, slices)):
        l_arr = sc_l2r[s0:s1]
        r_arr = sc_r2l[s0:s1]
        l0, r0 = l_arr[0], r_arr[0]
        nn_arr = g["nn_scores"]
        ds = []
        for k in range(len(nn_arr)):
            # Blend delta relative to cand 0 (exact match to neural_reranker.rs anchored blend w=0.5)
            d_bi = 0.5 * (l_arr[k] - l0) + 0.5 * (r_arr[k] - r0)
            ds.append(nn_arr[k] + args.neural_lambda * d_bi)
        deep_scores.append(ds)

    zero_bi = [[0.0] * len(ds) for ds in deep_scores]
    deep_only_rep, base_errs_per_sent = eval_ensemble(groups, deep_scores, zero_bi, 0.0, None)
    print(f"[audit] Deep-XL L2R+R2L alone: {deep_only_rep['total_errs']} errs ({deep_only_rep['cer_pct']:.4f}%), exact={deep_only_rep['exact_match']}", flush=True)

    weights = [0.00, 0.15, 0.25, 0.30, 0.35, 0.40, 0.45, 0.50, 0.55, 0.60, 0.70, 0.80, 1.00]
    prod_eff_lambda = 5.0 * (2.3024 / 2.25)
    results: dict[str, Any] = {
        "neural_lambda": args.neural_lambda,
        "prod_eff_lambda": round(prod_eff_lambda, 6),
        "dev_nbest": str(args.dev_nbest),
        "deep_xl_only": deep_only_rep,
        "models": {},
    }

    candidates = [("v1", args.bisem_v1), ("v2", args.bisem_v2)]
    if args.bisem_v3 is not None:
        candidates.append(("v3", args.bisem_v3))
    if args.bisem_v4 is not None:
        candidates.append(("v4", args.bisem_v4))

    for tag, mpath in candidates:
        if not mpath.is_file():
            print(f"[warn] missing {mpath}, skipping {tag}", flush=True)
            continue
        print(f"[audit] evaluating BiSem {tag} ({mpath})...", flush=True)
        bm = load_glmb_into_model(mpath, device)
        standalone_dev = evaluate_dev_nbest(bm, groups, device, amp_dtype)
        probe_std = evaluate_all(bm, dl, args.probe_path, device, amp_dtype, n_val_batches=8).get("probe", {})
        probe_raw = evaluate_raw_critic_probe(bm, dl, args.probe_path, device, amp_dtype)
        flat_bi = score_bisem_flat(bm, dl.c2i, flat_texts, 256, device, amp_dtype)
        del bm
        torch.cuda.empty_cache()

        bi_groups = [flat_bi[s0:s1] for s0, s1 in slices]
        sweep = []
        best_ens = None
        for w in weights:
            rep, _ = eval_ensemble(groups, deep_scores, bi_groups, w, base_errs_per_sent)
            rep["prod_bisem_weight"] = round(w / prod_eff_lambda, 4)
            sweep.append(rep)
            if best_ens is None or rep["total_errs"] < best_ens["total_errs"]:
                best_ens = rep
        print(
            f"[audit] BiSem {tag}: standalone best={standalone_dev['best_errs']} ({standalone_dev['best_cer_pct']:.3f}% @lam={standalone_dev['best_lam']}), "
            f"ensemble best={best_ens['total_errs']} ({best_ens['cer_pct']:.4f}% @w={best_ens['bisem_weight']}, delta={best_ens['delta_errs_vs_deep']:+d})",
            flush=True,
        )
        print(f"[audit] BiSem {tag} probe_std={probe_std}", flush=True)
        print(f"[audit] BiSem {tag} probe_raw={probe_raw}", flush=True)
        results["models"][tag] = {
            "path": str(mpath),
            "standalone_dev": standalone_dev,
            "probe_logsigmoid": probe_std,
            "probe_raw_critic": probe_raw,
            "ensemble_best": best_ens,
            "ensemble_sweep": sweep,
        }

    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(json.dumps(results, ensure_ascii=False, indent=2), encoding="utf-8")
    print(f"[audit] saved {args.out} in {time.time()-t0:.1f}s", flush=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
