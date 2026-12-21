#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""
如喜（RuhI）Stage 3 — RuhI-BiSem-70M 實戰 N-Best 聯合重排微調 (Listwise + MBR + Cross-Pronoun + KL Anchor)

從 Stage 2 全雙向預訓練權重 (`ckpt_bisem70m.pt`) 出發：
1. 單次前向透過 Critic 頭輸出整句評分：
   `S_bisem(cand) = sum_{t in cand} critic_logits(t)`
   `total_score = non_neural + eff_lambda * S_bisem(cand)`
2. 聯合優化：
   - `L_list` + `alpha_mbr * L_mbr`（真實 N-Best 候選字錯數期待風險最小化）
   - `gamma_pure * L_pure`（純神經獨立排序準確率）
   - `beta_pronoun * L_pronoun`（跨句前文代詞 `他/她/牠/它` 對比邊界損失）
   - `beta_pos * (pos_ce + 0.5 * KL_pos)`（保持 Stage 2 OOV `[SPAN]` 詞性／語素本體能力不退化）
   - `beta_mlm_kl * KL_mlm`（凍結 Stage 2 老師錨定，避免構式語意知識遺忘）
3. 嚴格以「95/5 內部留出驗證集 `val_cer`」挑選最佳權重，匯出 `GLMB0001` (`Q8_0` / `Q4_K`)，
   並於 `dev_nbest_current.jsonl` 與 `bisem_probe_suite.json` 完成 FP32 vs Q8_0 vs Q4_K 量化損耗稽核。
"""
from __future__ import annotations

import argparse
from collections import defaultdict
import hashlib
import json
import math
from pathlib import Path
import random
import sys
import tempfile
import time
from typing import Any

import numpy as np

SCRIPT_DIR = Path(__file__).resolve().parent
REPO_ROOT = SCRIPT_DIR.parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

# 必須先匯入 train_bisem_analyst（會間接匯入 train_gold_hierarchical_lm），再 import torch
from train_bisem_analyst import (  # noqa: E402
    BiSemDataLoader,
    RuhIBiSemEncoder,
    evaluate_all,
    read_glmb0001,
    write_glmb0001,
)
from train_neural_reranker import (  # noqa: E402
    BOS_ID,
    EOS_ID,
    PAD_ID,
    UNK_ID,
    char_levenshtein,
)

from audit_glms_v3_ac_diff import SHORT_CROSS_PRONOUN_CASES  # noqa: E402

import torch  # noqa: E402
import torch.nn.functional as F  # noqa: E402

PRONOUN_CHARS = ("他", "她", "牠", "它")
PROD_EFF_LAMBDA = 5.0 * (2.3024 / 2.25)


def encode_text_with_span(text: str, c2i: dict[str, int], span_id: int) -> list[int]:
    """將含字面 `[SPAN]` 標記的字串編碼為 token id 序列。"""
    if "[SPAN]" not in text:
        return [c2i.get(ch, UNK_ID) for ch in text]
    parts = text.split("[SPAN]")
    ids: list[int] = []
    for idx, part in enumerate(parts):
        if idx > 0:
            ids.append(span_id)
        for ch in part:
            ids.append(c2i.get(ch, UNK_ID))
    return ids


def load_jsonl_rows(path: Path | None) -> list[dict[str, Any]]:
    if path is None or not path.is_file():
        return []
    rows: list[dict[str, Any]] = []
    with path.open("r", encoding="utf-8") as f:
        for line in f:
            s = line.strip()
            if s:
                rows.append(json.loads(s))
    return rows


def compute_char_error(cand: str, gold: str) -> float:
    if cand == gold:
        return 0.0
    if len(cand) == len(gold):
        return float(sum(1 for a, b in zip(cand, gold) if a != b))
    return float(char_levenshtein(cand, gold))


def compute_dev_non_neural_score(c: dict[str, Any], lam: float = 4.5) -> float:
    """嚴格對齊 `ruhi-core/src/router/neural_reranker.rs::structural_fusion_bonus`。"""
    scale = min(max(lam / 2.25, 0.0), 2.0)
    wc = float(c["word_count"])
    sc = float(c["single_char_count"])
    min_w = max(0.0, float(c["min_node_weight"]))
    avg_w = max(0.0, float(c["avg_node_weight"]))
    dd = float(c["discourse_delta"])
    return float(c["base_score"]) + dd + scale * (
        -0.0545 * wc
        - 0.2223 * sc
        + 1.7879 * math.log1p(min_w)
        + 5.5713 * math.log1p(avg_w)
        + 2.3295 * dd
    )


def load_eval_hashes(path: Path) -> set[str]:
    if not path.is_file():
        return set()
    return {line.strip() for line in path.read_text(encoding="utf-8").splitlines() if line.strip()}


def load_train_nbest_groups(
    jsonl_path: Path,
    eval_hashes: set[str],
    c2i: dict[str, int],
    max_seq_len: int,
    split_mode: str = "hash95",
) -> tuple[list[dict[str, Any]], list[dict[str, Any]], dict[str, int], set[str]]:
    """載入實戰訓練 N-Best 群組，零盲測洩漏過濾。split_mode: 'hash95' | 'all_train' | 'all_val'。"""
    train_items: list[dict[str, Any]] = []
    val_items: list[dict[str, Any]] = []
    gold_hashes: set[str] = set()
    stats = {"total": 0, "eval_overlap": 0, "skipped": 0}

    with jsonl_path.open("r", encoding="utf-8") as f:
        for line in f:
            s = line.strip()
            if not s:
                continue
            stats["total"] += 1
            row = json.loads(s)
            raw_cands = row["cands"]
            raw_gold = int(row["gold_idx"])
            if raw_gold < 0 or raw_gold >= len(raw_cands):
                stats["skipped"] += 1
                continue
            gold_text = raw_cands[raw_gold][0]
            ghash = hashlib.sha256(gold_text.encode("utf-8")).hexdigest()
            if ghash in eval_hashes:
                stats["eval_overlap"] += 1
                continue

            raw_deep = row.get("deep_scores")
            has_deep = isinstance(raw_deep, list) and len(raw_deep) == len(raw_cands)
            seqs: list[list[int]] = []
            nn_sc: list[float] = []
            deep_sc: list[float] = []
            errs: list[float] = []
            new_gold = -1
            for idx, (txt, sc) in enumerate(raw_cands):
                if len(txt) < 1 or len(txt) + 2 > max_seq_len:
                    continue
                if idx == raw_gold:
                    new_gold = len(seqs)
                ids = [BOS_ID] + [c2i.get(ch, UNK_ID) for ch in txt] + [EOS_ID]
                seqs.append(ids)
                nn_sc.append(float(sc))
                if has_deep:
                    deep_sc.append(float(raw_deep[idx]))
                errs.append(compute_char_error(txt, gold_text))

            if new_gold < 0 or len(seqs) < 2:
                stats["skipped"] += 1
                continue

            item: dict[str, Any] = {
                "seqs": seqs,
                "nn_scores": nn_sc,
                "char_errs": errs,
                "gold_idx": new_gold,
                "gold_len": float(len(gold_text)),
            }
            if has_deep and len(deep_sc) == len(seqs):
                item["deep_scores"] = deep_sc
                item["deep_hard"] = bool(row.get("deep_hard", max(range(len(deep_sc)), key=lambda k: deep_sc[k]) != new_gold))
            gold_hashes.add(ghash)
            if split_mode == "all_train":
                train_items.append(item)
            elif split_mode == "all_val":
                val_items.append(item)
            elif int(ghash[:8], 16) % 20 == 0:
                val_items.append(item)
            else:
                train_items.append(item)

    return train_items, val_items, stats, gold_hashes


def load_dev_nbest_groups(
    jsonl_path: Path,
    c2i: dict[str, int],
    max_seq_len: int,
) -> tuple[list[dict[str, Any]], int, int]:
    """載入 dev_nbest_current.jsonl（僅作診斷基準，不參與挑選或訓練）。"""
    groups: list[dict[str, Any]] = []
    tot_chars = 0
    base_errs = 0
    with jsonl_path.open("r", encoding="utf-8") as f:
        for line in f:
            s = line.strip()
            if not s:
                continue
            r = json.loads(s)
            gold = r["gold"]
            cat = r.get("category", "unknown")
            cands = r["candidates"]
            texts = [c["text"] for c in cands]
            nn_scores = [compute_dev_non_neural_score(c, lam=4.5) for c in cands]
            seqs = [([BOS_ID] + [c2i.get(ch, UNK_ID) for ch in t] + [EOS_ID])[:max_seq_len] for t in texts]
            errs = [compute_char_error(t, gold) for t in texts]
            tot_chars += len(gold)
            base_errs += int(round(errs[0]))
            groups.append(
                {
                    "category": cat,
                    "gold": gold,
                    "gold_len": len(gold),
                    "seqs": seqs,
                    "nn_scores": nn_scores,
                    "errs": errs,
                }
            )
    return groups, base_errs, tot_chars


def build_pronoun_clause_index(
    dl: BiSemDataLoader,
) -> tuple[dict[str, Any], list[int]]:
    """從 Stage 1 `train_clauses` 建立依代詞分桶之短句／標準句／雙代詞跨句索引。"""
    pid_list = [dl.c2i.get(ch, -1) for ch in PRONOUN_CHARS]
    pid_set = {x for x in pid_list if x > 3}
    short_b: dict[int, list[tuple[int, int, int]]] = {p: [] for p in pid_set}
    normal_b: dict[int, list[tuple[int, int, int]]] = {p: [] for p in pid_set}
    dual_b: list[tuple[int, list[tuple[int, int]]]] = []
    if len(pid_set) < 2:
        return {"short": short_b, "normal": normal_b, "dual": dual_b}, pid_list

    tr_cls = dl.tr_cls
    tr_off = dl.tr_off
    tr_blk = dl.tr_blk
    step = max(1, dl.n_tr // 6_000_000)
    short_cap = 30_000
    normal_cap = 45_000
    dual_cap = 30_000
    for ci in range(1, dl.n_tr, step):
        if int(tr_blk[ci]) != int(tr_blk[ci - 1]):
            continue
        s0, s1 = int(tr_off[ci]), int(tr_off[ci + 1])
        L = s1 - s0
        if L < 2 or L > 48:
            continue
        seg = tr_cls[s0:s1]
        hits: list[tuple[int, int]] = []
        for rel, tok in enumerate(seg.tolist()):
            if tok in pid_set:
                hits.append((rel, tok))
                if len(hits) > 2:
                    break
        if len(hits) == 1:
            rel_p, tok_id = hits[0]
            if L <= 4:
                b = short_b[tok_id]
                if len(b) < short_cap:
                    b.append((ci, rel_p, tok_id))
            else:
                b = normal_b[tok_id]
                if len(b) < normal_cap:
                    b.append((ci, rel_p, tok_id))
        elif len(hits) == 2 and hits[0][1] != hits[1][1]:
            if len(dual_b) < dual_cap:
                dual_b.append((ci, hits))
    return {"short": short_b, "normal": normal_b, "dual": dual_b}, pid_list


def sample_pronoun_pairs(
    dl: BiSemDataLoader,
    buckets: dict[str, Any],
    pid_list: list[int],
    batch_size: int,
    v3_pron_items: list[dict[str, Any]] | None = None,
    long_pronoun_ctx: bool = False,
) -> tuple[list[list[int]], list[list[int]], list[tuple[int, int]]]:
    good_seqs: list[list[int]] = []
    bad_seqs: list[list[int]] = []
    spans: list[tuple[int, int]] = []

    short_b: dict[int, list[tuple[int, int, int]]] = buckets.get("short", {})
    normal_b: dict[int, list[tuple[int, int, int]]] = buckets.get("normal", {})
    dual_b: list[tuple[int, list[tuple[int, int]]]] = buckets.get("dual", [])

    valid_short = [(p, hits) for p, hits in short_b.items() if hits]
    valid_normal = [(p, hits) for p, hits in normal_b.items() if hits]
    if len(valid_normal) < 2 and not v3_pron_items:
        return good_seqs, bad_seqs, spans

    id_to_ch = {pid: ch for pid, ch in zip(pid_list, PRONOUN_CHARS) if pid > 3}
    ch_to_id = {ch: pid for pid, ch in id_to_ch.items()}
    confusables = {
        "他": ["她", "它", "牠"],
        "她": ["他", "它", "牠"],
        "它": ["他", "牠", "她"],
        "牠": ["他", "它", "她"],
    }
    all_valid_pids = [p for p in id_to_ch.keys()]

    has_v3 = bool(v3_pron_items)
    # 明確加權 [他, 她, 牠, 它] = [0.32, 0.24, 0.22, 0.22] 以抵銷 Viterbi-hard 反「他」偏差
    pron_weight_map = {"他": 0.32, "她": 0.24, "牠": 0.22, "它": 0.22}

    def pick_weighted_bucket(bucket_list: list[tuple[int, list[tuple[int, int, int]]]]) -> tuple[int, list[tuple[int, int, int]]]:
        weights = [pron_weight_map.get(id_to_ch.get(p, ""), 0.25) for p, _ in bucket_list]
        return dl.py_rng.choices(bucket_list, weights=weights, k=1)[0]

    attempts = 0
    max_attempts = batch_size * 5
    while len(good_seqs) < batch_size and attempts < max_attempts:
        attempts += 1
        u = dl.py_rng.random()

        # 當提供 v3_pron_items：45% v3 / 20% corpus short / 25% corpus normal / 10% corpus dual
        # 未提供時：30% corpus short / 60% corpus normal / 10% corpus dual
        if has_v3 and u < 0.45:
            row = v3_pron_items[dl.py_rng.randrange(len(v3_pron_items))]
            pfx_ids = [dl.c2i.get(c, UNK_ID) for c in row["prefix"]]
            g_ids = [dl.c2i.get(c, UNK_ID) for c in row["good"]]
            b_ids = [dl.c2i.get(c, UNK_ID) for c in row["bad"]]
            max_t = dl.max_seq_len - 2
            if len(pfx_ids) + max(len(g_ids), len(b_ids)) > max_t:
                pfx_ids = pfx_ids[-(max(0, max_t - max(len(g_ids), len(b_ids)))):]
            sg = ([BOS_ID] + pfx_ids + g_ids + [EOS_ID])[: dl.max_seq_len]
            sb = ([BOS_ID] + pfx_ids + b_ids + [EOS_ID])[: dl.max_seq_len]
            st = 1 + len(pfx_ids)
            ed = min(len(sg) - 1, st + len(g_ids))
            if ed <= st or len(sg) != len(sb):
                continue
            good_seqs.append(sg)
            bad_seqs.append(sb)
            spans.append((st, ed))
            continue

        use_dual = (u >= 0.90) and bool(dual_b)
        use_short = ((has_v3 and 0.45 <= u < 0.65) or (not has_v3 and u < 0.30)) and len(valid_short) >= 2

        if use_dual:
            ci, hits = dual_b[dl.py_rng.randrange(len(dual_b))]
            tgt = dl._get_clause(dl.tr_cls, dl.tr_off, ci)
            rel_p, gold_p = hits[dl.py_rng.randrange(2)]
        elif use_short:
            gold_p, hits = pick_weighted_bucket(valid_short)
            ci, rel_p, _ = hits[dl.py_rng.randrange(len(hits))]
            tgt = dl._get_clause(dl.tr_cls, dl.tr_off, ci)
        elif len(valid_normal) >= 2:
            gold_p, hits = pick_weighted_bucket(valid_normal)
            ci, rel_p, _ = hits[dl.py_rng.randrange(len(hits))]
            tgt = dl._get_clause(dl.tr_cls, dl.tr_off, ci)
        else:
            continue

        gold_ch = id_to_ch.get(gold_p, "")
        c_opts = [ch_to_id[c] for c in confusables.get(gold_ch, []) if c in ch_to_id]
        if not c_opts:
            c_opts = [p for p in all_valid_pids if p != gold_p]
        bad_p = dl.py_rng.choice(c_opts)
        bad_tgt = list(tgt)
        bad_tgt[rel_p] = bad_p

        if long_pronoun_ctx and dl.py_rng.random() < 0.50:
            prefix = dl._get_prefix_tokens(dl.tr_cls, dl.tr_off, dl.tr_blk, ci, max_prev=4, max_chars=160)
        else:
            prefix = dl._get_prefix_tokens(dl.tr_cls, dl.tr_off, dl.tr_blk, ci, max_prev=2, max_chars=96)
        if not prefix:
            continue
        # 55% 逗號邊界（短跨句常見）+ 45% 句號邊界
        if dl.py_rng.random() < 0.45 and dl.period_id > 3:
            prefix = prefix + [dl.period_id]
        elif dl.comma_id > 3:
            prefix = prefix + [dl.comma_id]
        max_t = dl.max_seq_len - 2
        if len(prefix) + len(tgt) > max_t:
            prefix = prefix[-(max(0, max_t - len(tgt))):]
        sg = ([BOS_ID] + prefix + tgt + [EOS_ID])[: dl.max_seq_len]
        sb = ([BOS_ID] + prefix + bad_tgt + [EOS_ID])[: dl.max_seq_len]
        st = 1 + len(prefix)
        ed = min(len(sg) - 1, st + len(tgt))
        if ed <= st:
            continue
        good_seqs.append(sg)
        bad_seqs.append(sb)
        spans.append((st, ed))
    return good_seqs, bad_seqs, spans


def sample_span_pos_aug_batch(
    dl: BiSemDataLoader,
    items: list[dict[str, Any]],
    bsz: int,
) -> tuple[list[list[int]], list[int], list[int], list[int]]:
    seqs: list[list[int]] = []
    span_pos: list[int] = []
    c_ys: list[int] = []
    r_ys: list[int] = []
    if not items or bsz <= 0:
        return seqs, span_pos, c_ys, r_ys
    max_inner = dl.max_seq_len - 2
    for _ in range(bsz):
        r = items[dl.py_rng.randrange(len(items))]
        l_ids = [dl.c2i.get(ch, UNK_ID) for ch in (r.get("prefix", "") + r.get("left", ""))]
        r_ids = [dl.c2i.get(ch, UNK_ID) for ch in r.get("right", "")]
        max_r = max(1, max_inner // 2)
        if len(r_ids) > max_r:
            r_ids = r_ids[:max_r]
        l_budget = max(0, max_inner - 1 - len(r_ids))
        if len(l_ids) > l_budget:
            l_ids = l_ids[-l_budget:] if l_budget > 0 else []
        seq = [BOS_ID] + l_ids + [dl.span_id] + r_ids + [EOS_ID]
        seqs.append(seq)
        span_pos.append(1 + len(l_ids))
        c_ys.append(int(r["coarse_pos"]))
        r_ys.append(int(r["role_mask"]))
    return seqs, span_pos, c_ys, r_ys


def sample_span_critic_pairs(
    dl: BiSemDataLoader,
    items: list[dict[str, Any]],
    batch_size: int,
    ent_items: list[dict[str, Any]] | None = None,
    spl_items: list[dict[str, Any]] | None = None,
) -> tuple[list[list[int]], list[list[int]], list[tuple[int, int]], list[tuple[int, int]]]:
    g_seqs: list[list[int]] = []
    b_seqs: list[list[int]] = []
    g_spans: list[tuple[int, int]] = []
    b_spans: list[tuple[int, int]] = []
    if not items or batch_size <= 0:
        return g_seqs, b_seqs, g_spans, b_spans
    if ent_items is None:
        ent_items = [r for r in items if r.get("label") == "entity"]
    if spl_items is None:
        spl_items = [r for r in items if r.get("label") == "split"]
    max_t = dl.max_seq_len - 2
    for bi in range(batch_size):
        if ent_items and spl_items:
            pool = ent_items if (bi % 2 == 0) else spl_items
            row = pool[dl.py_rng.randrange(len(pool))]
        else:
            row = items[dl.py_rng.randrange(len(items))]
        pfx_ids = [dl.c2i.get(ch, UNK_ID) for ch in row.get("prefix", "")]
        g_ids = encode_text_with_span(row["good_cand"], dl.c2i, dl.span_id)
        b_ids = encode_text_with_span(row["bad_cand"], dl.c2i, dl.span_id)
        need = max(len(g_ids), len(b_ids))
        if need < 1 or need >= max_t:
            continue
        if len(pfx_ids) + need > max_t:
            pfx_ids = pfx_ids[-(max_t - need):]
        sg = ([BOS_ID] + pfx_ids + g_ids + [EOS_ID])[: dl.max_seq_len]
        sb = ([BOS_ID] + pfx_ids + b_ids + [EOS_ID])[: dl.max_seq_len]
        st = 1 + len(pfx_ids)
        eg = min(len(sg) - 1, st + len(g_ids))
        eb = min(len(sb) - 1, st + len(b_ids))
        if eg <= st or eb <= st:
            continue
        g_seqs.append(sg)
        b_seqs.append(sb)
        g_spans.append((st, eg))
        b_spans.append((st, eb))
    return g_seqs, b_seqs, g_spans, b_spans


def pack_padded(seqs: list[list[int]], device: torch.device) -> tuple[torch.Tensor, torch.Tensor]:
    """回傳 `(token_ids [N, L], target_mask [N, L])`，僅真實字元（不含 BOS/EOS/PAD）為 True。"""
    n = len(seqs)
    max_l = max(len(s) for s in seqs)
    ids = np.full((n, max_l), PAD_ID, dtype=np.int64)
    tmask = np.zeros((n, max_l), dtype=np.float32)
    for i, s in enumerate(seqs):
        L = len(s)
        ids[i, :L] = s
        if L > 2:
            tmask[i, 1 : L - 1] = 1.0
    return (
        torch.from_numpy(ids).to(device, non_blocking=True),
        torch.from_numpy(tmask).to(device, non_blocking=True),
    )


def score_nbest_batch(
    model: RuhIBiSemEncoder,
    batch_items: list[dict[str, Any]],
    device: torch.device,
    amp_dtype: torch.dtype,
    eff_lambda: float,
    tau: float,
    alpha_mbr: float,
    gamma_pure: float,
    reg_w: float,
    hard_weight: float = 1.0,
    alpha_ens_mbr: float = 0.0,
    ens_bisem_w: float = 0.50,
    deep_hard_weight: float = 2.5,
) -> tuple[torch.Tensor, dict[str, float]]:
    flat_seqs: list[list[int]] = []
    slices: list[tuple[int, int, dict[str, Any]]] = []
    for it in batch_items:
        s0 = len(flat_seqs)
        flat_seqs.extend(it["seqs"])
        slices.append((s0, len(flat_seqs), it))

    tok_ids, tgt_mask = pack_padded(flat_seqs, device)
    with torch.amp.autocast("cuda", dtype=amp_dtype):
        h = model.encode(tok_ids, has_pad=True)
        clog = model.critic_logits(h).float()

    masked_clog = clog * tgt_mask
    cand_scores = masked_clog.sum(dim=-1)  # [N_flat]

    list_losses = []
    mbr_losses = []
    pure_losses = []
    sample_weights = []
    ens_list_losses = []
    ens_mbr_losses = []
    ens_weights = []
    hits = 0
    pure_hits = 0
    pred_errs = 0.0
    gold_chars = 0.0

    for s0, s1, it in slices:
        nn_t = torch.tensor(it["nn_scores"], device=device, dtype=torch.float32)
        err_t = torch.tensor(it["char_errs"], device=device, dtype=torch.float32)
        g_idx = int(it["gold_idx"])
        s_bi = cand_scores[s0:s1]
        tot_sc = nn_t + eff_lambda * s_bi

        pred_i = int(torch.argmax(tot_sc).item())
        if pred_i == g_idx:
            hits += 1
        if int(torch.argmax(s_bi).item()) == g_idx:
            pure_hits += 1
        pred_errs += it["char_errs"][pred_i]
        gold_chars += it["gold_len"]

        z = tot_sc / tau
        g_t = torch.tensor([g_idx], device=device, dtype=torch.long)
        sw = hard_weight if g_idx != 0 else 1.0
        sample_weights.append(sw)
        list_losses.append(F.cross_entropy(z.unsqueeze(0), g_t))
        probs = F.softmax(z, dim=0)
        mbr_losses.append((probs * err_t).sum())
        pure_losses.append(F.cross_entropy((s_bi / tau).unsqueeze(0), g_t))

        if alpha_ens_mbr > 0.0 and "deep_scores" in it:
            deep_t = torch.tensor(it["deep_scores"], device=device, dtype=torch.float32)
            # 嚴格對齊 ruhi_reranker.rs::apply_bisem_bonus_with（以 top-0 為錨點之相對差）
            ens_sc = deep_t + ens_bisem_w * (s_bi - s_bi[0])
            z_ens = ens_sc / tau
            ens_list_losses.append(F.cross_entropy(z_ens.unsqueeze(0), g_t))
            ens_probs = F.softmax(z_ens, dim=0)
            ens_mbr_losses.append((ens_probs * err_t).sum())
            ens_weights.append(deep_hard_weight if it.get("deep_hard") else 1.0)

    w_t = torch.tensor(sample_weights, device=device, dtype=torch.float32)
    w_sum = w_t.sum().clamp(min=1e-6)
    l_list = (torch.stack(list_losses) * w_t).sum() / w_sum
    l_mbr = (torch.stack(mbr_losses) * w_t).sum() / w_sum
    l_pure = torch.stack(pure_losses).mean()
    l_reg = ((masked_clog ** 2).sum() / tgt_mask.sum().clamp(min=1.0))

    if ens_list_losses:
        ew_t = torch.tensor(ens_weights, device=device, dtype=torch.float32)
        ew_sum = ew_t.sum().clamp(min=1e-6)
        l_ens_list = (torch.stack(ens_list_losses) * ew_t).sum() / ew_sum
        l_ens_mbr = (torch.stack(ens_mbr_losses) * ew_t).sum() / ew_sum
        total = (
            l_list + alpha_mbr * l_mbr
            + alpha_ens_mbr * (l_ens_list + l_ens_mbr)
            + gamma_pure * l_pure
            + reg_w * l_reg
        )
        l_ens_v = float((l_ens_list + l_ens_mbr).item())
    else:
        total = l_list + alpha_mbr * l_mbr + gamma_pure * l_pure + reg_w * l_reg
        l_ens_v = 0.0
    metrics = {
        "l_list": float(l_list.item()),
        "l_mbr": float(l_mbr.item()),
        "l_pure": float(l_pure.item()),
        "l_ens": l_ens_v,
        "hits": float(hits),
        "pure_hits": float(pure_hits),
        "n_sent": float(len(slices)),
        "errs": float(pred_errs),
        "chars": float(gold_chars),
    }
    return total, metrics


@torch.no_grad()
def evaluate_internal_val(
    model: RuhIBiSemEncoder,
    val_items: list[dict[str, Any]],
    device: torch.device,
    amp_dtype: torch.dtype,
    eff_lambda: float,
    batch_size: int = 48,
    ens_grid: tuple[float, ...] = (0.00, 0.25, 0.35, 0.45, 0.55, 0.65, 0.80),
) -> dict[str, Any]:
    model.eval()
    hits = 0
    pure_hits = 0
    tot_sents = 0
    tot_errs = 0.0
    tot_chars = 0.0
    has_ens = bool(val_items) and all("deep_scores" in it for it in val_items)
    ens_errs: dict[float, float] = {w: 0.0 for w in ens_grid} if has_ens else {}
    ens_hits: dict[float, int] = {w: 0 for w in ens_grid} if has_ens else {}
    for i in range(0, len(val_items), batch_size):
        chunk = val_items[i : i + batch_size]
        flat_seqs: list[list[int]] = []
        slices: list[tuple[int, int, dict[str, Any]]] = []
        for it in chunk:
            s0 = len(flat_seqs)
            flat_seqs.extend(it["seqs"])
            slices.append((s0, len(flat_seqs), it))
        tok_ids, tgt_mask = pack_padded(flat_seqs, device)
        with torch.amp.autocast("cuda", dtype=amp_dtype):
            clog = model.critic_logits(model.encode(tok_ids, has_pad=True)).float()
        c_sc = (clog * tgt_mask).sum(dim=-1).cpu().tolist()
        for s0, s1, it in slices:
            nn_arr = it["nn_scores"]
            bi_arr = c_sc[s0:s1]
            best_i = max(range(len(nn_arr)), key=lambda k: nn_arr[k] + eff_lambda * bi_arr[k])
            best_p = max(range(len(nn_arr)), key=lambda k: bi_arr[k])
            if best_i == it["gold_idx"]:
                hits += 1
            if best_p == it["gold_idx"]:
                pure_hits += 1
            tot_errs += it["char_errs"][best_i]
            tot_chars += it["gold_len"]
            tot_sents += 1
            if has_ens:
                d_arr = it["deep_scores"]
                b0 = bi_arr[0]
                for w in ens_grid:
                    e_i = max(range(len(d_arr)), key=lambda k: d_arr[k] + (w * (bi_arr[k] - b0) if w > 0.0 else 0.0))
                    ens_errs[w] += it["char_errs"][e_i]
                    if e_i == it["gold_idx"]:
                        ens_hits[w] += 1
    model.train()
    res: dict[str, Any] = {
        "val_cer": round(tot_errs / max(1.0, tot_chars), 6),
        "val_cer_pct": round(100.0 * tot_errs / max(1.0, tot_chars), 4),
        "val_errs": int(round(tot_errs)),
        "val_chars": int(round(tot_chars)),
        "val_top1_acc": round(hits / max(1, tot_sents), 4),
        "val_pure_acc": round(pure_hits / max(1, tot_sents), 4),
    }
    if has_ens:
        deep_only_errs = ens_errs[0.00]
        best_w = min(ens_grid, key=lambda w: (ens_errs[w], w))
        best_e = ens_errs[best_w]
        res["val_ens_deep_only_errs"] = int(round(deep_only_errs))
        res["val_ens_best_w_eff"] = best_w
        res["val_ens_best_prod_bisem_w"] = round(best_w / PROD_EFF_LAMBDA, 4)
        res["val_ens_best_errs"] = int(round(best_e))
        res["val_ens_best_cer"] = round(best_e / max(1.0, tot_chars), 6)
        res["val_ens_best_cer_pct"] = round(100.0 * best_e / max(1.0, tot_chars), 4)
        res["val_ens_delta_vs_deep"] = int(round(best_e - deep_only_errs))
        res["val_ens_grid"] = {
            f"{w:.2f}": {
                "prod_w": round(w / PROD_EFF_LAMBDA, 4),
                "errs": int(round(ens_errs[w])),
                "cer_pct": round(100.0 * ens_errs[w] / max(1.0, tot_chars), 4),
                "top1_acc": round(ens_hits[w] / max(1, tot_sents), 4),
            }
            for w in ens_grid
        }
    return res


@torch.no_grad()
def evaluate_dev_nbest(
    model: RuhIBiSemEncoder,
    dev_groups: list[dict[str, Any]],
    device: torch.device,
    amp_dtype: torch.dtype,
    lambdas: tuple[float, ...] = (0.25, 0.40, 0.55, 0.70, 0.85, 1.00, 1.20),
) -> dict[str, Any]:
    """評估 dev_nbest_current.jsonl（支援單模型評分與類別細分）。"""
    model.eval()
    flat_seqs: list[list[int]] = []
    slices: list[tuple[int, int]] = []
    for g in dev_groups:
        s0 = len(flat_seqs)
        flat_seqs.extend(g["seqs"])
        slices.append((s0, len(flat_seqs)))

    order = sorted(range(len(flat_seqs)), key=lambda k: len(flat_seqs[k]))
    bi_scores = [0.0] * len(flat_seqs)
    bsz = 256
    for i in range(0, len(order), bsz):
        idxs = order[i : i + bsz]
        seqs = [flat_seqs[j] for j in idxs]
        tok_ids, tgt_mask = pack_padded(seqs, device)
        with torch.amp.autocast("cuda", dtype=amp_dtype):
            clog = model.critic_logits(model.encode(tok_ids, has_pad=True)).float()
        sc = (clog * tgt_mask).sum(dim=-1).cpu().tolist()
        for j, v in zip(idxs, sc):
            bi_scores[j] = v

    tot_chars = sum(g["gold_len"] for g in dev_groups)
    grid: dict[str, dict[str, Any]] = {}
    best_errs = 999999
    best_lam = 1.0
    for lam in lambdas:
        errs = 0
        for g, (s0, s1) in zip(dev_groups, slices):
            nn_arr = g["nn_scores"]
            bi_arr = bi_scores[s0:s1]
            bi_idx = max(range(len(nn_arr)), key=lambda k: nn_arr[k] + lam * bi_arr[k])
            errs += int(round(g["errs"][bi_idx]))
        grid[f"{lam:.2f}"] = {"errs": errs, "cer_pct": round(100.0 * errs / max(1, tot_chars), 3)}
        if errs < best_errs:
            best_errs = errs
            best_lam = lam

    # lam=1.0 與最佳 lam 分類統計
    cats: dict[str, list[int]] = defaultdict(lambda: [0, 0])
    lam1_errs = 0
    pure_errs = 0
    for g, (s0, s1) in zip(dev_groups, slices):
        nn_arr = g["nn_scores"]
        bi_arr = bi_scores[s0:s1]
        idx_1 = max(range(len(nn_arr)), key=lambda k: nn_arr[k] + 1.0 * bi_arr[k])
        idx_p = max(range(len(nn_arr)), key=lambda k: bi_arr[k])
        lam1_errs += int(round(g["errs"][idx_1]))
        pure_errs += int(round(g["errs"][idx_p]))
        cats[g["category"]][0] += int(round(g["errs"][idx_1]))
        cats[g["category"]][1] += g["gold_len"]

    model.train()
    return {
        "total_chars": tot_chars,
        "lam1_errs": lam1_errs,
        "lam1_cer_pct": round(100.0 * lam1_errs / max(1, tot_chars), 3),
        "pure_errs": pure_errs,
        "pure_cer_pct": round(100.0 * pure_errs / max(1, tot_chars), 3),
        "best_errs": best_errs,
        "best_cer_pct": round(100.0 * best_errs / max(1, tot_chars), 3),
        "best_lam": best_lam,
        "grid": grid,
        "categories_lam1": {
            cat: {"errs": v[0], "chars": v[1], "cer_pct": round(100.0 * v[0] / max(1, v[1]), 2)}
            for cat, v in sorted(cats.items())
        },
    }


@torch.no_grad()
def evaluate_raw_critic_probe(
    model: RuhIBiSemEncoder,
    dl: BiSemDataLoader,
    probe_path: Path,
    device: torch.device,
    amp_dtype: torch.dtype,
) -> dict[str, float]:
    """以純 raw `critic_logits.sum()`（與 Rust `GlmbModel::score_critic` 100% 同構）評估非盲測探針。"""
    if not probe_path.is_file():
        return {}
    was_training = model.training
    model.eval()
    suite = json.loads(probe_path.read_text(encoding="utf-8"))

    def score_raw(texts: list[tuple[str, str, str]]) -> float:
        wins = 0
        all_seqs: list[list[int]] = []
        spans: list[tuple[int, int]] = []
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
        tok_ids, _ = pack_padded(all_seqs, device)
        with torch.amp.autocast("cuda", dtype=amp_dtype):
            clog = model.critic_logits(model.encode(tok_ids, has_pad=True)).float()
        for i, (st, ed) in enumerate(spans):
            if float(clog[2 * i, st:ed].sum().item()) > float(clog[2 * i + 1, st:ed].sum().item()):
                wins += 1
        return round(wins / max(1, len(texts)), 4)

    cc_pairs = [("", r["good"], r["bad"]) for r in suite["construction_contrast_pairs"]]
    xp_pairs = [(r["prefix"], r["good"], r["bad"]) for r in suite["cross_sentence_pronoun_cases"]]
    xp_nopfx = [("", r["good"], r["bad"]) for r in suite["cross_sentence_pronoun_cases"]]
    res = {
        "construction_raw_acc": score_raw(cc_pairs),
        "cross_pronoun_raw_with_prefix_acc": score_raw(xp_pairs),
        "cross_pronoun_raw_no_prefix_acc": score_raw(xp_nopfx),
    }
    if was_training:
        model.train()
    return res


def load_glmb_into_model(glmb_path: Path, device: torch.device) -> RuhIBiSemEncoder:
    """從 GLMB0001 反量化權重載入全新 `RuhIBiSemEncoder`（用於量化損耗實測）。"""
    d = read_glmb0001(glmb_path)
    model = RuhIBiSemEncoder(d["cfg"]).to(device)
    with torch.no_grad():
        model.tok_emb.weight.copy_(torch.from_numpy(d["tok_emb"]))
        model.norm_final.weight.copy_(torch.from_numpy(d["norm_final"]))
        h = d["heads"]
        model.critic_head[0].weight.copy_(torch.from_numpy(h["critic_w1"]))
        model.critic_head[0].bias.copy_(torch.from_numpy(h["critic_b1"]))
        model.critic_head[2].weight.copy_(torch.from_numpy(h["critic_w2"]))
        model.critic_head[2].bias.copy_(torch.from_numpy(h["critic_b2"]))
        model.span_pos_head[0].weight.copy_(torch.from_numpy(h["span_w1"]))
        model.span_pos_head[0].bias.copy_(torch.from_numpy(h["span_b1"]))
        model.span_pos_head[2].weight.copy_(torch.from_numpy(h["span_w2"]))
        model.span_pos_head[2].bias.copy_(torch.from_numpy(h["span_b2"]))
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
    return model


def run_self_test() -> int:
    print("[self-test] 啟動 Stage 3 N-Best MBR + Cross-Pronoun + GLMB0001 量化對拍自檢...", flush=True)
    # 1. 檢查 structural_fusion_bonus 數值對齊
    cand_ex = {
        "base_score": 200.0,
        "discourse_delta": 1.5,
        "word_count": 6,
        "single_char_count": 3,
        "min_node_weight": 180,
        "avg_node_weight": 600.0,
    }
    expected = (
        200.0
        + 1.5
        + 2.0
        * (
            -0.0545 * 6.0
            - 0.2223 * 3.0
            + 1.7879 * math.log1p(180.0)
            + 5.5713 * math.log1p(600.0)
            + 2.3295 * 1.5
        )
    )
    assert abs(compute_dev_non_neural_score(cand_ex, 4.5) - expected) < 1e-9

    # 2. 建立 2 層極簡模型與合成 N-Best / 代詞群組，跑 2 步優化與 GLMB0001 往返
    cfg = {
        "vocab_size": 64,
        "d_model": 64,
        "n_layers": 2,
        "n_heads": 4,
        "d_ff": 128,
        "max_seq_len": 64,
        "head_hidden": 32,
        "num_pos": 6,
        "num_roles": 10,
        "rope_theta": 10000.0,
        "rms_eps": 1e-5,
    }
    vocab = ["<pad>", "<bos>", "<eos>", "<unk>"] + [f"c{i}" for i in range(58)] + ["[SPAN]", "[MASK]"]
    device = torch.device("cpu")
    model = RuhIBiSemEncoder(cfg).to(device)
    opt = torch.optim.AdamW(model.parameters(), lr=1e-3)

    synth_batch = [
        {
            "seqs": [
                [BOS_ID, 5, 6, 7, 8, EOS_ID],
                [BOS_ID, 5, 16, 7, 8, EOS_ID],
                [BOS_ID, 5, 26, 17, 8, EOS_ID],
            ],
            "nn_scores": [12.0, 12.2, 10.5],
            "char_errs": [0.0, 1.0, 2.0],
            "gold_idx": 0,
            "gold_len": 4.0,
        },
        {
            "seqs": [
                [BOS_ID, 9, 10, 11, 12, 13, EOS_ID],
                [BOS_ID, 9, 19, 11, 12, 13, EOS_ID],
            ],
            "nn_scores": [20.0, 20.5],
            "char_errs": [0.0, 1.0],
            "gold_idx": 0,
            "gold_len": 5.0,
        },
    ]

    for _ in range(2):
        opt.zero_grad()
        loss, met = score_nbest_batch(
            model,
            synth_batch,
            device,
            amp_dtype=torch.float32,
            eff_lambda=1.0,
            tau=2.0,
            alpha_mbr=1.0,
            gamma_pure=0.25,
            reg_w=0.0005,
        )
        assert torch.isfinite(loss)
        loss.backward()
        opt.step()

    with tempfile.TemporaryDirectory() as td:
        p = Path(td) / "test_mbr_q4k.glmb"
        write_glmb0001(p, vocab, cfg, model.export_numpy_tensors(), quant_kind="q4k")
        reloaded = load_glmb_into_model(p, device)
        tok_ids, tgt_mask = pack_padded(synth_batch[0]["seqs"], device)
        sc0 = (model.eval() or model).critic_logits(model.encode(tok_ids, has_pad=True)) * tgt_mask
        sc1 = reloaded.critic_logits(reloaded.encode(tok_ids, has_pad=True)) * tgt_mask
        assert torch.isfinite(sc1).all()
        assert sc0.shape == sc1.shape

    print(f"[self-test] PASS! (2-step loss={float(loss):.4f}, metrics={met})", flush=True)
    return 0


@torch.no_grad()
def evaluate_v3_blind_probes(
    model: RuhIBiSemEncoder,
    dl: BiSemDataLoader,
    bilingual_probe_path: Path | None,
    device: torch.device,
    amp_dtype: torch.dtype,
) -> dict[str, Any]:
    """純報告用途（絕不參與 best checkpoint 挑選）：評估 12 題短跨句代詞與 20 題零清單中歐 [SPAN]。"""
    was_training = model.training
    model.eval()
    out: dict[str, Any] = {}

    # 1. 12 題短跨句／主賓切換代詞（raw critic_logits[st:ed].sum()，完全對齊 GlmbModel::score_critic）
    sp_wins = 0
    sp_fails: list[str] = []
    for case in SHORT_CROSS_PRONOUN_CASES:
        pids = [dl.c2i.get(c, UNK_ID) for c in case["prefix"]]
        gids = [dl.c2i.get(c, UNK_ID) for c in case["good"]]
        cands = [case["good"]] + list(case["bad"])
        seqs: list[list[int]] = []
        spans: list[tuple[int, int]] = []
        for cand in cands:
            cids = [dl.c2i.get(c, UNK_ID) for c in cand]
            sq = ([BOS_ID] + pids + cids + [EOS_ID])[: dl.max_seq_len]
            st = 1 + len(pids)
            ed = min(len(sq) - 1, st + len(cids))
            seqs.append(sq)
            spans.append((st, ed))
        tok_ids, _ = pack_padded(seqs, device)
        with torch.amp.autocast("cuda", dtype=amp_dtype):
            clog = model.critic_logits(model.encode(tok_ids, has_pad=True)).float()
        scores = [float(clog[i, st:ed].sum().item()) for i, (st, ed) in enumerate(spans)]
        if scores[0] > max(scores[1:]):
            sp_wins += 1
        else:
            sp_fails.append(f"{case['id']}:{case['good']}({scores[0]:.2f} vs {max(scores[1:]):.2f})")
    out["v3_short_pronoun_acc"] = round(sp_wins / max(1, len(SHORT_CROSS_PRONOUN_CASES)), 4)
    out["v3_short_pronoun_passed"] = f"{sp_wins}/{len(SHORT_CROSS_PRONOUN_CASES)}"
    out["v3_short_pronoun_fails"] = sp_fails

    # 2. 20 題零清單中歐同碼 [SPAN]（SpanPOS + Critic + Combined）
    if bilingual_probe_path is not None and bilingual_probe_path.is_file():
        bp = json.loads(bilingual_probe_path.read_text(encoding="utf-8"))
        cases = bp.get("cases", [])
        pos_ent_hits = 0
        pos_ent_tot = 0
        pos_all_hits = 0
        crit_hits = 0
        comb_hits = 0
        bi_fails: list[str] = []
        for r in cases:
            is_ent = r["label"] == "entity"
            left = r["left"]
            right = r["right"]

            # SpanPOS
            l_ids = [dl.c2i.get(c, UNK_ID) for c in left]
            r_ids = [dl.c2i.get(c, UNK_ID) for c in right]
            p_seq = ([BOS_ID] + l_ids + [dl.span_id] + r_ids + [EOS_ID])[: dl.max_seq_len]
            sp_idx = 1 + len(l_ids)
            p_tok, _ = pack_padded([p_seq], device)
            with torch.amp.autocast("cuda", dtype=amp_dtype):
                hp = model.encode(p_tok, has_pad=True)
                sp_log = model.span_logits(hp[0:1, sp_idx]).float()
            pos_probs = F.softmax(sp_log[0, :6], dim=-1).cpu().tolist()
            top_pos = max(range(6), key=lambda k: pos_probs[k])
            p_ent = float(sum(pos_probs[:3]))
            pred_pos_ent = top_pos in (0, 1, 2)
            if is_ent:
                pos_ent_tot += 1
                if pred_pos_ent:
                    pos_ent_hits += 1
            if pred_pos_ent == is_ent:
                pos_all_hits += 1

            # Critic: Entity vs Split
            if is_ent:
                ent_cand = "[SPAN]" + right
                spl_cand = "[SPAN]沒" + right
            else:
                spl_cand = "[SPAN]" + right
                ent_cand = "[SPAN]" + (right[1:] if right.startswith("沒") else right)
            e_ids = encode_text_with_span(ent_cand, dl.c2i, dl.span_id)
            s_ids = encode_text_with_span(spl_cand, dl.c2i, dl.span_id)
            se = ([BOS_ID] + l_ids + e_ids + [EOS_ID])[: dl.max_seq_len]
            ss = ([BOS_ID] + l_ids + s_ids + [EOS_ID])[: dl.max_seq_len]
            st = 1 + len(l_ids)
            ee = min(len(se) - 1, st + len(e_ids))
            es = min(len(ss) - 1, st + len(s_ids))
            c_tok, _ = pack_padded([se, ss], device)
            with torch.amp.autocast("cuda", dtype=amp_dtype):
                clog = model.critic_logits(model.encode(c_tok, has_pad=True)).float()
            sc_ent = float(clog[0, st:ee].sum().item())
            sc_spl = float(clog[1, st:es].sum().item())
            margin_ent = sc_ent - sc_spl
            crit_pred_ent = margin_ent > 0.0
            if crit_pred_ent == is_ent:
                crit_hits += 1
            comb_score = margin_ent + 2.0 * (p_ent - 0.5)
            comb_pred_ent = comb_score > 0.0
            if comb_pred_ent == is_ent:
                comb_hits += 1
            else:
                bi_fails.append(
                    f"{r['id']}({r['label']}):p_ent={p_ent:.2f},cm={margin_ent:+.2f},cs={comb_score:+.2f}"
                )

        n_c = max(1, len(cases))
        out["v3_span_pos_entity_acc"] = round(pos_ent_hits / max(1, pos_ent_tot), 4)
        out["v3_span_pos_entity_passed"] = f"{pos_ent_hits}/{pos_ent_tot}"
        out["v3_span_pos_all_acc"] = round(pos_all_hits / n_c, 4)
        out["v3_span_critic_acc"] = round(crit_hits / n_c, 4)
        out["v3_span_critic_passed"] = f"{crit_hits}/{len(cases)}"
        out["v3_span_combined_acc"] = round(comb_hits / n_c, 4)
        out["v3_span_combined_passed"] = f"{comb_hits}/{len(cases)}"
        out["v3_span_combined_fails"] = bi_fails

    if was_training:
        model.train()
    return out


def parse_args() -> argparse.Namespace:
    ap = argparse.ArgumentParser(description="如喜 Stage 3 / 3.5 RuhI-BiSem-70M 實戰 N-Best 對齊微調")
    ap.add_argument("--self-test", action="store_true")
    ap.add_argument("--ckpt", type=Path, default=REPO_ROOT / "eval_reports/local/bisem_70m_run/ckpt_bisem70m.pt")
    ap.add_argument("--ref-ckpt", type=Path, default=None, help="凍結老師權重（預設同 --ckpt）")
    ap.add_argument("--nbest", type=Path, default=REPO_ROOT / "eval_reports/local/c9_mbr_work/train_nbest_hard_c9.jsonl")
    ap.add_argument("--val-nbest", type=Path, default=None, help="顯式無偏驗證集 JSONL（提供時不再對 --nbest 做 95/5 切分）")
    ap.add_argument("--skip-step0-best", action="store_true", help="step 0 僅記錄基準，不覆寫 best checkpoint")
    ap.add_argument("--data-dir", type=Path, default=REPO_ROOT / "eval_reports/local/bisem_70m_data")
    ap.add_argument("--dev-nbest", type=Path, default=REPO_ROOT / "eval_reports/local/phase2_deep/dev_nbest_current.jsonl")
    ap.add_argument("--eval-hashes", type=Path, default=REPO_ROOT / "eval_reports/local/eval_hashes.txt")
    ap.add_argument("--probe-path", type=Path, default=REPO_ROOT / "ruhi_lexicon/eval/bisem_probe_suite.json")
    ap.add_argument("--v3-pronoun-jsonl", type=Path, default=None)
    ap.add_argument("--v3-span-pos-jsonl", type=Path, default=None)
    ap.add_argument("--v3-span-critic-jsonl", type=Path, default=None)
    ap.add_argument("--v3-bilingual-probe", type=Path, default=None)
    ap.add_argument("--out-dir", type=Path, default=REPO_ROOT / "eval_reports/local/bisem_70m_mbr")
    ap.add_argument("--export-prefix", type=str, default="bisem70m_mbr")
    ap.add_argument("--epochs", type=int, default=2)
    ap.add_argument("--batch-size", type=int, default=32)
    ap.add_argument("--lr", type=float, default=8e-5)
    ap.add_argument("--min-lr", type=float, default=8e-6)
    ap.add_argument("--warmup-steps", type=int, default=400)
    ap.add_argument("--eff-lambda", type=float, default=1.0)
    ap.add_argument("--tau", type=float, default=2.0)
    ap.add_argument("--alpha-mbr", type=float, default=1.0)
    ap.add_argument("--gamma-pure", type=float, default=0.25)
    ap.add_argument("--reg-w", type=float, default=0.0005)
    ap.add_argument("--hard-weight", type=float, default=1.0)
    ap.add_argument("--alpha-ens-mbr", type=float, default=0.0, help="BiSem v4: Deep-XL 殘差聯合 MBR/Listwise 權重")
    ap.add_argument("--ens-bisem-w", type=float, default=0.50, help="BiSem v4: 訓練期有效融合權重 eff_lambda * bisem_weight")
    ap.add_argument("--deep-hard-weight", type=float, default=2.5, help="BiSem v4: 非異體 deep_hard 殘差題額外權重")
    ap.add_argument("--long-pronoun-ctx", action="store_true", help="BiSem v4: 50%% 跨句代詞採用 160 字多句視窗")
    ap.add_argument("--beta-pronoun", type=float, default=0.40)
    ap.add_argument("--beta-pos", type=float, default=0.30)
    ap.add_argument("--beta-mlm-kl", type=float, default=0.15)
    ap.add_argument("--beta-span-critic", type=float, default=0.35)
    ap.add_argument("--eval-every", type=int, default=1500)
    ap.add_argument("--log-every", type=int, default=250)
    ap.add_argument("--export-weights", action="store_true")
    ap.add_argument("--seed", type=int, default=20261217)
    return ap.parse_args()


def main() -> int:
    args = parse_args()
    if args.self_test:
        return run_self_test()

    t_start = time.time()
    random.seed(args.seed)
    np.random.seed(args.seed)
    torch.manual_seed(args.seed)

    device = torch.device("cuda" if torch.cuda.is_available() else "cpu")
    amp_dtype = torch.bfloat16 if device.type == "cuda" else torch.float32
    args.out_dir.mkdir(parents=True, exist_ok=True)

    ckpt = torch.load(args.ckpt, map_location="cpu", weights_only=False)
    cfg = dict(ckpt["cfg"])
    vocab: list[str] = ckpt["vocab"]
    max_seq_len = int(cfg["max_seq_len"])

    dl = BiSemDataLoader(args.data_dir, seed=args.seed, max_seq_len=max_seq_len)
    assert dl.vocab == vocab, "vocab mismatch between ckpt and data_dir"

    eval_hashes = load_eval_hashes(args.eval_hashes)
    if args.val_nbest is not None:
        print(f"[stage3] loading train N-Best from {args.nbest} and val N-Best from {args.val_nbest}...", flush=True)
        train_items, _, tr_stats, tr_hashes = load_train_nbest_groups(
            args.nbest, eval_hashes, dl.c2i, max_seq_len=max_seq_len, split_mode="all_train"
        )
        _, val_items, va_stats, va_hashes = load_train_nbest_groups(
            args.val_nbest, eval_hashes, dl.c2i, max_seq_len=max_seq_len, split_mode="all_val"
        )
        tv_overlap = len(tr_hashes & va_hashes)
        load_stats = {"train": tr_stats, "val": va_stats, "eval_overlap": tr_stats["eval_overlap"] + va_stats["eval_overlap"], "train_val_overlap": tv_overlap}
        assert tv_overlap == 0, f"Train/Val overlap detected: {tv_overlap}"
    else:
        print(f"[stage3] loading N-Best from {args.nbest} (eval_hashes={len(eval_hashes)})...", flush=True)
        train_items, val_items, load_stats, _ = load_train_nbest_groups(
            args.nbest, eval_hashes, dl.c2i, max_seq_len=max_seq_len, split_mode="hash95"
        )
    print(
        f"[stage3] N-Best loaded: train={len(train_items):,}, internal_val={len(val_items):,}, "
        f"stats={load_stats}",
        flush=True,
    )
    assert load_stats["eval_overlap"] == 0, f"Leakage detected: {load_stats['eval_overlap']}"

    dev_groups: list[dict[str, Any]] = []
    if args.dev_nbest.is_file():
        dev_groups, dev_base_errs, dev_chars = load_dev_nbest_groups(args.dev_nbest, dl.c2i, max_seq_len)
        print(
            f"[stage3] dev_nbest loaded: sents={len(dev_groups)}, chars={dev_chars}, "
            f"non_neural_base={dev_base_errs} ({100.0*dev_base_errs/max(1,dev_chars):.2f}%)",
            flush=True,
        )

    pron_buckets, pron_pids = build_pronoun_clause_index(dl)
    pron_summary = {
        "short": {ch: len(pron_buckets["short"].get(pid, [])) for ch, pid in zip(PRONOUN_CHARS, pron_pids)},
        "normal": {ch: len(pron_buckets["normal"].get(pid, [])) for ch, pid in zip(PRONOUN_CHARS, pron_pids)},
        "dual": len(pron_buckets["dual"]),
    }
    print(f"[stage3] indexed balanced cross-sentence pronoun buckets: {pron_summary}", flush=True)

    v3_pron_items = load_jsonl_rows(args.v3_pronoun_jsonl)
    v3_spos_items = load_jsonl_rows(args.v3_span_pos_jsonl)
    v3_scrit_items = load_jsonl_rows(args.v3_span_critic_jsonl)
    v3_scrit_ent = [r for r in v3_scrit_items if r.get("label") == "entity"]
    v3_scrit_spl = [r for r in v3_scrit_items if r.get("label") == "split"]
    if v3_pron_items or v3_spos_items or v3_scrit_items:
        print(
            f"[stage3.5] loaded v3 augmentations: pronoun={len(v3_pron_items):,}, "
            f"span_pos={len(v3_spos_items):,}, span_critic={len(v3_scrit_items):,} "
            f"(ent={len(v3_scrit_ent):,}, spl={len(v3_scrit_spl):,})",
            flush=True,
        )

    model = RuhIBiSemEncoder(cfg).to(device)
    model.load_state_dict(ckpt["model"])

    # 凍結老師作為 POS / MLM KL 錨定（Stage 3.5 可透過 --ref-ckpt 指定 Stage 2 老師防止累積偏移）
    ref_ckpt_path = args.ref_ckpt if args.ref_ckpt is not None else args.ckpt
    ref_ckpt = ckpt if ref_ckpt_path == args.ckpt else torch.load(ref_ckpt_path, map_location="cpu", weights_only=False)
    print(f"[stage3] student ckpt={args.ckpt} | frozen ref teacher={ref_ckpt_path}", flush=True)
    ref_model = RuhIBiSemEncoder(cfg).to(device=device, dtype=amp_dtype)
    ref_model.load_state_dict(ref_ckpt["model"])
    ref_model.eval()
    for p in ref_model.parameters():
        p.requires_grad_(False)

    opt = torch.optim.AdamW(model.parameters(), lr=args.lr, betas=(0.9, 0.95), weight_decay=0.01)
    steps_per_epoch = max(1, (len(train_items) + args.batch_size - 1) // args.batch_size)
    total_steps = max(1, args.epochs * steps_per_epoch)
    best_val_cer = 1e9
    best_val_tie = 1e9
    best_step = 0
    best_ckpt_path = args.out_dir / "best_ckpt_bisem70m_mbr.pt"

    def get_lr(st: int) -> float:
        if st < args.warmup_steps:
            return args.lr * float(st + 1) / float(max(1, args.warmup_steps))
        prog = float(st - args.warmup_steps) / float(max(1, total_steps - args.warmup_steps))
        prog = min(1.0, max(0.0, prog))
        return args.min_lr + 0.5 * (args.lr - args.min_lr) * (1.0 + math.cos(math.pi * prog))

    def run_eval_checkpoint(step_num: int, save_if_best: bool = True) -> dict[str, Any]:
        val_m = evaluate_internal_val(model, val_items, device, amp_dtype, eff_lambda=args.eff_lambda)
        probe_m = evaluate_all(model, dl, args.probe_path, device, amp_dtype, n_val_batches=16)
        probe_raw_m = evaluate_raw_critic_probe(model, dl, args.probe_path, device, amp_dtype)
        v3_blind_m = evaluate_v3_blind_probes(model, dl, args.v3_bilingual_probe, device, amp_dtype)
        dev_m = evaluate_dev_nbest(model, dev_groups, device, amp_dtype) if dev_groups else {}
        rep = {
            "step": step_num,
            "internal_val": val_m,
            "probe": probe_m.get("probe", {}),
            "probe_raw_critic": probe_raw_m,
            "v3_blind_diag": v3_blind_m,
            "val_oov_pos_acc": probe_m.get("val_oov_pos_acc"),
            "val_oov_role_f1": probe_m.get("val_oov_role_f1"),
            "val_phone_mlm_acc": probe_m.get("val_phone_mlm_acc"),
            "dev_nbest": dev_m,
        }
        print(f"[eval step {step_num:5d}] {json.dumps(rep, ensure_ascii=False)}", flush=True)
        nonlocal best_val_cer, best_val_tie, best_step
        use_ens_metric = args.alpha_ens_mbr > 0.0 and "val_ens_best_cer" in val_m
        primary_metric = val_m["val_ens_best_cer"] if use_ens_metric else val_m["val_cer"]
        tie_metric = val_m["val_cer"]
        if save_if_best and (primary_metric, tie_metric) < (best_val_cer, best_val_tie):
            best_val_cer = primary_metric
            best_val_tie = tie_metric
            best_step = step_num
            torch.save(
                {"step": step_num, "cfg": cfg, "vocab": vocab, "model": model.state_dict(), "val": val_m},
                best_ckpt_path,
            )
            if use_ens_metric:
                print(
                    f"[best] new best internal val_ens_cer={val_m['val_ens_best_cer_pct']:.4f}% "
                    f"(w_eff={val_m['val_ens_best_w_eff']}, prod_w={val_m['val_ens_best_prod_bisem_w']}, "
                    f"delta_vs_deep={val_m['val_ens_delta_vs_deep']:+d}, val_cer={val_m['val_cer_pct']:.3f}%) at step {step_num}",
                    flush=True,
                )
            else:
                print(
                    f"[best] new best internal val_cer={val_m['val_cer_pct']:.3f}% "
                    f"(top1={val_m['val_top1_acc']:.4f}, dev_lam1={dev_m.get('lam1_errs')}) at step {step_num}",
                    flush=True,
                )
        model.train()
        return rep

    print(
        f"[stage3] start training: epochs={args.epochs}, steps_per_epoch={steps_per_epoch}, "
        f"total_steps={total_steps}, batch_size={args.batch_size}, lr={args.lr}",
        flush=True,
    )
    run_eval_checkpoint(0, save_if_best=(not args.skip_step0_best))

    global_step = 0
    acc_loss = 0.0
    acc_list = 0.0
    acc_mbr = 0.0
    acc_pure = 0.0
    acc_pron = 0.0
    acc_pos = 0.0
    acc_mlm = 0.0
    acc_scrit = 0.0
    acc_cnt = 0
    t_log = time.time()

    model.train()
    for ep in range(args.epochs):
        order = list(range(len(train_items)))
        random.Random(args.seed + ep).shuffle(order)
        for start in range(0, len(order), args.batch_size):
            b_idxs = order[start : start + args.batch_size]
            batch_items = [train_items[j] for j in b_idxs]

            cur_lr = get_lr(global_step)
            for pg in opt.param_groups:
                pg["lr"] = cur_lr

            opt.zero_grad(set_to_none=True)
            loss_nb, met = score_nbest_batch(
                model,
                batch_items,
                device,
                amp_dtype=amp_dtype,
                eff_lambda=args.eff_lambda,
                tau=args.tau,
                alpha_mbr=args.alpha_mbr,
                gamma_pure=args.gamma_pure,
                reg_w=args.reg_w,
                hard_weight=args.hard_weight,
                alpha_ens_mbr=args.alpha_ens_mbr,
                ens_bisem_w=args.ens_bisem_w,
                deep_hard_weight=args.deep_hard_weight,
            )
            tot_loss = loss_nb

            l_pron_v = 0.0
            l_pos_v = 0.0
            l_mlm_v = 0.0
            l_scrit_v = 0.0

            if global_step % 2 == 0:
                # 1. 跨句代詞對比損失（平衡四代詞桶 ＋ 短跨句 ＋ v3 對比集）
                g_seqs, b_seqs, p_spans = sample_pronoun_pairs(
                    dl,
                    pron_buckets,
                    pron_pids,
                    batch_size=16,
                    v3_pron_items=v3_pron_items or None,
                    long_pronoun_ctx=args.long_pronoun_ctx,
                )
                if g_seqs:
                    ig, mg = pack_padded(g_seqs, device)
                    ib, mb = pack_padded(b_seqs, device)
                    with torch.amp.autocast("cuda", dtype=amp_dtype):
                        cg = model.critic_logits(model.encode(ig, has_pad=True)).float()
                        cb = model.critic_logits(model.encode(ib, has_pad=True)).float()
                    diffs = []
                    for bi, (st, ed) in enumerate(p_spans):
                        diffs.append(cg[bi, st:ed].sum() - cb[bi, st:ed].sum())
                    loss_pron = F.softplus(2.5 - torch.stack(diffs)).mean()
                    tot_loss = tot_loss + args.beta_pronoun * loss_pron
                    l_pron_v = float(loss_pron.item())

                # 2. POS / Ontology + 老師 KL 防遺忘（v3 時混入 25% [SPAN] 增強樣本，僅對真實樣本計算 KL）
                n_aug = 8 if v3_spos_items else 0
                n_real = 32 - n_aug
                p_seqs, p_sp, p_cy, p_ry = dl.sample_pos_batch(n_real)
                if n_aug > 0:
                    a_seqs, a_sp, a_cy, a_ry = sample_span_pos_aug_batch(dl, v3_spos_items, n_aug)
                else:
                    a_seqs, a_sp, a_cy, a_ry = [], [], [], []
                if p_seqs:
                    inp_p = dl.pack_seqs(p_seqs, device)
                    sp_t = torch.tensor(p_sp, dtype=torch.long, device=device)
                    b_t = torch.arange(len(p_seqs), device=device)
                    cy_t = torch.tensor(p_cy, dtype=torch.long, device=device)
                    ry_t = torch.zeros((len(p_seqs), 10), dtype=torch.float32, device=device)
                    for bi, mask_val in enumerate(p_ry):
                        for b in range(10):
                            if (mask_val >> b) & 1:
                                ry_t[bi, b] = 1.0
                    with torch.amp.autocast("cuda", dtype=amp_dtype):
                        h_p = model.encode(inp_p, has_pad=True)
                        sp_out = model.span_logits(h_p[b_t, sp_t]).float()
                    with torch.no_grad(), torch.amp.autocast("cuda", dtype=amp_dtype):
                        rh_p = ref_model.encode(inp_p, has_pad=True)
                        ref_sp = ref_model.span_logits(rh_p[b_t, sp_t]).float()
                    loss_pos_ce = F.cross_entropy(sp_out[:, :6], cy_t) + F.binary_cross_entropy_with_logits(
                        sp_out[:, 6:], ry_t
                    )
                    kl_pos = F.kl_div(
                        F.log_softmax(sp_out[:, :6], dim=-1),
                        F.softmax(ref_sp[:, :6], dim=-1),
                        reduction="batchmean",
                    )
                    loss_pos = loss_pos_ce + 0.5 * kl_pos
                    if a_seqs:
                        inp_a = dl.pack_seqs(a_seqs, device)
                        asp_t = torch.tensor(a_sp, dtype=torch.long, device=device)
                        ab_t = torch.arange(len(a_seqs), device=device)
                        acy_t = torch.tensor(a_cy, dtype=torch.long, device=device)
                        ary_t = torch.zeros((len(a_seqs), 10), dtype=torch.float32, device=device)
                        for bi, mask_val in enumerate(a_ry):
                            for b in range(10):
                                if (mask_val >> b) & 1:
                                    ary_t[bi, b] = 1.0
                        with torch.amp.autocast("cuda", dtype=amp_dtype):
                            h_a = model.encode(inp_a, has_pad=True)
                            asp_out = model.span_logits(h_a[ab_t, asp_t]).float()
                        loss_aug_pos = F.cross_entropy(asp_out[:, :6], acy_t) + F.binary_cross_entropy_with_logits(
                            asp_out[:, 6:], ary_t
                        )
                        loss_pos = loss_pos + 0.65 * loss_aug_pos
                    tot_loss = tot_loss + args.beta_pos * loss_pos
                    l_pos_v = float(loss_pos.item())

                # 3. MLM KL 防遺忘（於真實短中句抽樣遮罩位上對齊 Stage 2 分布）
                m_seqs, m_targs = dl.sample_mlm_batch(16, split="train")
                if m_seqs:
                    inp_m = dl.pack_seqs(m_seqs, device)
                    pb, pl = [], []
                    for bi, pairs in enumerate(m_targs):
                        for p, _g in pairs[:4]:
                            pb.append(bi)
                            pl.append(p)
                    if pb:
                        pb_t = torch.tensor(pb, dtype=torch.long, device=device)
                        pl_t = torch.tensor(pl, dtype=torch.long, device=device)
                        with torch.amp.autocast("cuda", dtype=amp_dtype):
                            hm = model.encode(inp_m, has_pad=True)
                            mlog = model.mlm_logits(hm[pb_t, pl_t]).float()
                        with torch.no_grad(), torch.amp.autocast("cuda", dtype=amp_dtype):
                            rhm = ref_model.encode(inp_m, has_pad=True)
                            rmlog = ref_model.mlm_logits(rhm[pb_t, pl_t]).float()
                        loss_mlm_kl = F.kl_div(
                            F.log_softmax(mlog, dim=-1),
                            F.softmax(rmlog, dim=-1),
                            reduction="batchmean",
                        )
                        tot_loss = tot_loss + args.beta_mlm_kl * loss_mlm_kl
                        l_mlm_v = float(loss_mlm_kl.item())
            elif v3_scrit_items and args.beta_span_critic > 0.0:
                # 奇數步：[SPAN] 實體 vs 中文拆字雙向 Critic 對比損失（錯開偶數步，控制 VRAM <= 11 GB）
                sg_seqs, sb_seqs, sg_spans, sb_spans = sample_span_critic_pairs(
                    dl, v3_scrit_items, batch_size=16, ent_items=v3_scrit_ent, spl_items=v3_scrit_spl
                )
                if sg_seqs:
                    ig, _ = pack_padded(sg_seqs, device)
                    ib, _ = pack_padded(sb_seqs, device)
                    with torch.amp.autocast("cuda", dtype=amp_dtype):
                        cg = model.critic_logits(model.encode(ig, has_pad=True)).float()
                        cb = model.critic_logits(model.encode(ib, has_pad=True)).float()
                    diffs = []
                    for bi, ((gs, ge), (bs, be)) in enumerate(zip(sg_spans, sb_spans)):
                        diffs.append(cg[bi, gs:ge].sum() - cb[bi, bs:be].sum())
                    loss_scrit = F.softplus(2.0 - torch.stack(diffs)).mean()
                    tot_loss = tot_loss + args.beta_span_critic * loss_scrit
                    l_scrit_v = float(loss_scrit.item())

            tot_loss.backward()
            torch.nn.utils.clip_grad_norm_(model.parameters(), 1.0)
            opt.step()

            global_step += 1
            acc_loss += float(tot_loss.item())
            acc_list += met["l_list"]
            acc_mbr += met["l_mbr"]
            acc_pure += met["l_pure"]
            acc_pron += l_pron_v
            acc_pos += l_pos_v
            acc_mlm += l_mlm_v
            acc_scrit += l_scrit_v
            acc_cnt += 1

            if global_step % args.log_every == 0:
                dt = max(1e-3, time.time() - t_log)
                vram = torch.cuda.max_memory_allocated(device) // (1024 * 1024) if device.type == "cuda" else 0
                print(
                    f"[step {global_step:5d}/{total_steps}] ep={ep+1} tot={acc_loss/acc_cnt:.4f} "
                    f"list={acc_list/acc_cnt:.4f} mbr={acc_mbr/acc_cnt:.4f} pure={acc_pure/acc_cnt:.4f} "
                    f"pron={acc_pron/acc_cnt:.4f} pos={acc_pos/acc_cnt:.4f} kl={acc_mlm/acc_cnt:.4f} "
                    f"scrit={acc_scrit/acc_cnt:.4f} lr={cur_lr:.2e} | {acc_cnt/dt:.2f} step/s vram={vram} MiB",
                    flush=True,
                )
                acc_loss = acc_list = acc_mbr = acc_pure = acc_pron = acc_pos = acc_mlm = acc_scrit = 0.0
                acc_cnt = 0
                t_log = time.time()

            if global_step % args.eval_every == 0:
                run_eval_checkpoint(global_step, save_if_best=True)

    run_eval_checkpoint(global_step, save_if_best=True)
    last_ckpt_path = args.out_dir / "last_ckpt_bisem70m_mbr.pt"
    torch.save(
        {"step": global_step, "cfg": cfg, "vocab": vocab, "model": model.state_dict()},
        last_ckpt_path,
    )
    print(f"[stage3] finished in {time.time()-t_start:.1f}s | best_step={best_step} val_cer={100*best_val_cer:.3f}% | saved {last_ckpt_path.name}", flush=True)

    if args.export_weights and best_ckpt_path.is_file():
        best_ck = torch.load(best_ckpt_path, map_location="cpu", weights_only=False)
        model.load_state_dict(best_ck["model"])
        model.eval()
        tensors = model.export_numpy_tensors()
        q8_path = args.out_dir / f"{args.export_prefix}_q8.glmb"
        q4_path = args.out_dir / f"{args.export_prefix}_q4k.glmb"
        m_q8 = write_glmb0001(q8_path, vocab, cfg, tensors, quant_kind="q8")
        m_q4 = write_glmb0001(q4_path, vocab, cfg, tensors, quant_kind="q4k")
        print(f"[export] Q8={m_q8} | Q4K={m_q4}", flush=True)

        # Quantization Audit: FP32 vs Q8_0 vs Q4_K
        if dev_groups:
            fp32_dev = evaluate_dev_nbest(model, dev_groups, device, amp_dtype)
            fp32_raw_probe = evaluate_raw_critic_probe(model, dl, args.probe_path, device, amp_dtype)
            fp32_v3_diag = evaluate_v3_blind_probes(model, dl, args.v3_bilingual_probe, device, amp_dtype)
            q8_mod = load_glmb_into_model(q8_path, device)
            q8_dev = evaluate_dev_nbest(q8_mod, dev_groups, device, amp_dtype)
            q8_probe = evaluate_all(q8_mod, dl, args.probe_path, device, amp_dtype, n_val_batches=8).get("probe", {})
            q8_raw_probe = evaluate_raw_critic_probe(q8_mod, dl, args.probe_path, device, amp_dtype)
            q8_v3_diag = evaluate_v3_blind_probes(q8_mod, dl, args.v3_bilingual_probe, device, amp_dtype)
            del q8_mod
            q4_mod = load_glmb_into_model(q4_path, device)
            q4_dev = evaluate_dev_nbest(q4_mod, dev_groups, device, amp_dtype)
            q4_probe = evaluate_all(q4_mod, dl, args.probe_path, device, amp_dtype, n_val_batches=8).get("probe", {})
            q4_raw_probe = evaluate_raw_critic_probe(q4_mod, dl, args.probe_path, device, amp_dtype)
            q4_v3_diag = evaluate_v3_blind_probes(q4_mod, dl, args.v3_bilingual_probe, device, amp_dtype)
            del q4_mod
            audit = {
                "best_step": best_step,
                "fp32_dev": fp32_dev,
                "q8_dev": q8_dev,
                "q4k_dev": q4_dev,
                "q8_probe": q8_probe,
                "q4k_probe": q4_probe,
                "fp32_probe_raw_critic": fp32_raw_probe,
                "q8_probe_raw_critic": q8_raw_probe,
                "q4k_probe_raw_critic": q4_raw_probe,
                "fp32_v3_blind_diag": fp32_v3_diag,
                "q8_v3_blind_diag": q8_v3_diag,
                "q4k_v3_blind_diag": q4_v3_diag,
                "q4k_vs_fp32_lam1_cer_diff_pct": round(q4_dev["lam1_cer_pct"] - fp32_dev["lam1_cer_pct"], 4),
            }
            (args.out_dir / "stage3_quant_audit.json").write_text(
                json.dumps(audit, ensure_ascii=False, indent=2), encoding="utf-8"
            )
            print(
                f"[quant-audit] FP32 lam1={fp32_dev['lam1_errs']} ({fp32_dev['lam1_cer_pct']:.3f}%) | "
                f"Q8 lam1={q8_dev['lam1_errs']} ({q8_dev['lam1_cer_pct']:.3f}%) | "
                f"Q4K lam1={q4_dev['lam1_errs']} ({q4_dev['lam1_cer_pct']:.3f}%) | "
                f"diff={audit['q4k_vs_fp32_lam1_cer_diff_pct']:+.4f}%",
                flush=True,
            )

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
