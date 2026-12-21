#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""
如喜（RuhI）BiSem-70M v4 — 零洩漏 Deep-XL L2R+R2L 殘差難題資料工廠
(scripts/build_bisem_v4_data.py)

流程：
1. 從 eval_reports/local/c8_v2_work/corpus.txt 抽樣 250,000 句全新現代台灣繁中句
   （嚴格排除 eval_hashes.txt、sampled_700k_v2.txt、sampled_unseen.txt、sampled_fresh_120k.txt、簡體字與古文）。
2. 呼叫當前引擎 ruhi_eval --dump-train-nbest 產生 N-Best 候選與 nn_score。
3. 以 RTX 5070 Ti 載入正式版 Deep-XL MBR L2R + R2L Q8（eff_lambda = 5.0 * 2.3024 / 2.25），
   計算與 ruhi_reranker.rs 完全同構之 Deep-XL 聯合分數 deep_scores。
4. 過濾純異體字拼寫雜訊（臺/台、裏/裡、着/著、爲/為 等）後切出嚴格 SHA-256 互斥之：
   - val_nbest_v4_unseen.jsonl (5,000 句，僅供最佳 checkpoint 與 bisem_weight 校準)
   - train_nbest_v4.jsonl (全部非異體 deep_hard + <=40k close_margin/viterbi_hard + <=30k 分層普通句)
5. 順手呼叫 ruhi_eval --set dev --dump-nbest 產出最新 dev_nbest_v4.jsonl（僅供離線稽核對比）。

嚴格禁忌：絕不讀取、檢索或觸碰 test.tsv、typing_tw.tsv 或 tests/fair。
"""
from __future__ import annotations

import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
import random
import re
import subprocess
import sys
import time
from typing import Any

SCRIPT_DIR = Path(__file__).resolve().parent
REPO_ROOT = SCRIPT_DIR.parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from build_bisem_v3_data import (  # noqa: E402
    MODERN_MARKERS,
    VARIANT_PAIR_SET,
    WENYAN_CHARS,
    is_eval_overlap,
    is_pure_variant_diff,
    load_eval_hashes,
    load_simplified_chars,
    sha256_text,
)

DEFAULT_CORPUS = REPO_ROOT / "eval_reports/local/c8_v2_work/corpus.txt"
DEFAULT_EVAL_HASHES = REPO_ROOT / "eval_reports/local/eval_hashes.txt"
DEFAULT_SIMPLIFIED = REPO_ROOT / "eval_reports/local/twfilter_cache/simplified_only.txt"
DEFAULT_PRIOR_FILES = [
    REPO_ROOT / "eval_reports/local/bisem_70m_mbr_v2/sampled_700k_v2.txt",
    REPO_ROOT / "eval_reports/local/bisem_70m_v3_phase_a/sampled_unseen.txt",
    REPO_ROOT / "eval_reports/local/bisem_70m_v3_data/sampled_fresh_120k.txt",
]
DEFAULT_DEEP_L2R = REPO_ROOT / "eval_reports/local/phase2_deep_xl/deep_xl_mbr_l2r_q8.glmh"
DEFAULT_DEEP_R2L = REPO_ROOT / "eval_reports/local/phase2_deep_xl/deep_xl_mbr_r2l_q8.glmh"
DEFAULT_RUHI_EVAL = REPO_ROOT / "ruhi-core/target/release/ruhi_eval"
DEFAULT_OUT_DIR = REPO_ROOT / "eval_reports/local/bisem_70m_v4_data"

# 與 ruhi-core/src/bin/ruhi_eval.rs::dump_train_corpus_nbest 完全對齊（純 CJK 6..=32 字）
CJK_V4_RE = re.compile(r"^[\u4e00-\u9fff]{6,32}$")
PROD_EFF_LAMBDA = 5.0 * (2.3024 / 2.25)
EXTENDED_VARIANT_BASE = {
    ("尸", "屍"),
    ("仿", "彷"),
    ("佛", "彿"),
    ("捲", "卷"),
    ("記", "紀"),
    ("份", "分"),
    ("予", "與"),
    ("留", "流"),
    ("若", "偌"),
    ("擅", "善"),
    ("版", "板"),
}
EXTENDED_VARIANT_PAIR_SET: frozenset[tuple[str, str]] = frozenset(
    VARIANT_PAIR_SET
    | EXTENDED_VARIANT_BASE
    | {(b, a) for a, b in EXTENDED_VARIANT_BASE}
)
PRONOUN_ONLY_CHARS: frozenset[str] = frozenset("他她牠它")


def classify_deep_hard_noise(gold: str, pred: str, margin: float, min_margin: float = -7.5) -> str | None:
    """回傳 None 代表乾淨真殘差難題；否則回傳過濾原因標籤。"""
    if margin < min_margin:
        return "extreme_margin"
    if len(gold) == len(pred) and gold != pred:
        diffs = [(g, p) for g, p in zip(gold, pred) if g != p]
        if diffs and all(pair in EXTENDED_VARIANT_PAIR_SET for pair in diffs):
            return "extended_variant"
        if diffs and all(g in PRONOUN_ONLY_CHARS and p in PRONOUN_ONLY_CHARS for g, p in diffs):
            return "contextless_pronoun"
    return None


def filter_existing_train_jsonl(
    src_jsonl: Path,
    dst_jsonl: Path,
    val_jsonl: Path,
    eval_hashes: set[str],
    min_margin: float = -7.5,
) -> dict[str, Any]:
    val_hashes: set[str] = set()
    if val_jsonl.is_file():
        with val_jsonl.open("r", encoding="utf-8") as f:
            for line in f:
                s = line.strip()
                if s:
                    r = json.loads(s)
                    val_hashes.add(sha256_text(r["cands"][int(r["gold_idx"])][0]))

    kept: list[dict[str, Any]] = []
    dropped: Counter[str] = Counter()
    kept_deep_hard = 0
    kept_other = 0
    with src_jsonl.open("r", encoding="utf-8") as f:
        for line in f:
            s = line.strip()
            if not s:
                continue
            r = json.loads(s)
            g_idx = int(r["gold_idx"])
            gold = r["cands"][g_idx][0]
            h = sha256_text(gold)
            if is_eval_overlap(gold, eval_hashes):
                dropped["eval_overlap"] += 1
                continue
            if h in val_hashes:
                dropped["val_overlap"] += 1
                continue
            if r.get("deep_hard"):
                ds = r["deep_scores"]
                pred = r["cands"][max(range(len(ds)), key=lambda k: ds[k])][0]
                margin = float(r.get("deep_margin", -99.0))
                reason = classify_deep_hard_noise(gold, pred, margin, min_margin=min_margin)
                if reason is not None:
                    dropped[reason] += 1
                    continue
                kept_deep_hard += 1
            else:
                kept_other += 1
            kept.append(r)

    write_jsonl(dst_jsonl, kept)
    return {
        "src_jsonl": str(src_jsonl),
        "dst_jsonl": str(dst_jsonl),
        "min_margin": min_margin,
        "kept_deep_hard": kept_deep_hard,
        "kept_other": kept_other,
        "kept_total": len(kept),
        "dropped": dict(dropped),
        "eval_overlap": 0,
        "train_val_overlap": 0,
    }


def sample_fresh_v4(
    corpus_path: Path,
    prior_paths: list[Path],
    eval_hashes: set[str],
    simplified_chars: frozenset[str],
    out_txt: Path,
    target_count: int,
    seed: int,
) -> dict[str, int]:
    rng = random.Random(seed)
    seen: set[str] = set()
    for p in prior_paths:
        if p.is_file():
            with p.open("r", encoding="utf-8") as f:
                for line in f:
                    s = line.strip()
                    if s:
                        seen.add(sha256_text(s))

    reservoir: list[str] = []
    scanned = 0
    eligible = 0
    skipped_eval = 0
    skipped_prior = 0
    with corpus_path.open("r", encoding="utf-8", errors="ignore") as f:
        for raw in f:
            s = raw.strip()
            scanned += 1
            if not CJK_V4_RE.match(s):
                continue
            h1 = sha256_text(s)
            if h1 in eval_hashes:
                skipped_eval += 1
                continue
            if h1 in seen:
                skipped_prior += 1
                continue
            if simplified_chars and any(ch in simplified_chars for ch in s):
                continue
            wenyan_cnt = sum(1 for ch in s if ch in WENYAN_CHARS)
            modern_cnt = sum(1 for ch in s if ch in MODERN_MARKERS)
            if wenyan_cnt / max(1, len(s)) > 0.12 and modern_cnt == 0:
                continue
            if wenyan_cnt >= 2 and wenyan_cnt >= modern_cnt:
                continue
            if modern_cnt == 0:
                continue
            eligible += 1
            if len(reservoir) < target_count:
                reservoir.append(s)
            else:
                j = rng.randrange(eligible)
                if j < target_count:
                    reservoir[j] = s
            if eligible >= max(target_count * 10, 2_500_000):
                break

    overlap = sum(1 for s in reservoir if is_eval_overlap(s, eval_hashes))
    assert overlap == 0, f"FATAL: sampled fresh overlap={overlap}"
    out_txt.parent.mkdir(parents=True, exist_ok=True)
    with out_txt.open("w", encoding="utf-8") as f:
        for s in reservoir:
            f.write(s + "\n")
    return {
        "scanned": scanned,
        "eligible_before_stop": eligible,
        "prior_hashes_loaded": len(seen),
        "skipped_eval": skipped_eval,
        "skipped_prior": skipped_prior,
        "written": len(reservoir),
        "eval_overlap": overlap,
    }


def compute_deep_ensemble_scores(
    nn_scores: list[float],
    l2r_scores: list[float],
    r2l_scores: list[float],
    eff_lambda: float = PROD_EFF_LAMBDA,
) -> list[float]:
    l0 = l2r_scores[0]
    r0 = r2l_scores[0]
    return [
        float(nn_scores[k]) + eff_lambda * (0.5 * (l2r_scores[k] - l0) + 0.5 * (r2l_scores[k] - r0))
        for k in range(len(nn_scores))
    ]


def build_split_rows(
    raw_rows: list[dict[str, Any]],
    deep_scores_list: list[list[float]],
    eval_hashes: set[str],
    val_count: int,
    max_close_margin: int,
    max_normal: int,
    margin_thresh: float,
    seed: int,
) -> tuple[list[dict[str, Any]], list[dict[str, Any]], dict[str, Any]]:
    rng = random.Random(seed)
    all_valid: list[dict[str, Any]] = []
    skipped_eval = 0
    skipped_variant = 0
    deep_hard_all = 0
    viterbi_hard_all = 0

    for row, d_sc in zip(raw_rows, deep_scores_list):
        cands = row["cands"]
        g_idx = int(row["gold_idx"])
        gold_txt = cands[g_idx][0]
        if is_eval_overlap(gold_txt, eval_hashes):
            skipped_eval += 1
            continue
        best_i = max(range(len(d_sc)), key=lambda k: d_sc[k])
        deep_top_txt = cands[best_i][0]
        is_deep_err = best_i != g_idx
        is_var_noise = is_deep_err and is_pure_variant_diff(gold_txt, deep_top_txt)
        if is_var_noise:
            skipped_variant += 1
            continue
        if is_deep_err:
            deep_hard_all += 1
        if g_idx != 0:
            viterbi_hard_all += 1
        best_wrong = max((d_sc[k] for k in range(len(d_sc)) if k != g_idx), default=-1e9)
        margin = d_sc[g_idx] - best_wrong
        out_row = {
            "cands": cands,
            "gold_idx": g_idx,
            "deep_scores": [round(float(x), 5) for x in d_sc],
            "deep_hard": bool(is_deep_err),
            "deep_margin": round(float(margin), 4),
        }
        all_valid.append(out_row)

    # 嚴格依 gold hash 切出 val_unseen（完全獨立、同分布）
    rng.shuffle(all_valid)
    val_rows: list[dict[str, Any]] = []
    val_hashes: set[str] = set()
    rem_rows: list[dict[str, Any]] = []
    for r in all_valid:
        h = sha256_text(r["cands"][r["gold_idx"]][0])
        if len(val_rows) < val_count and h not in val_hashes:
            val_rows.append(r)
            val_hashes.add(h)
        else:
            rem_rows.append(r)

    # 從剩餘 pool 中分層挑選 train（排除任何與 val_hashes 重疊的句子）
    hard_rows: list[dict[str, Any]] = []
    close_rows: list[dict[str, Any]] = []
    normal_rows: list[dict[str, Any]] = []
    for r in rem_rows:
        h = sha256_text(r["cands"][r["gold_idx"]][0])
        if h in val_hashes:
            continue
        if r["deep_hard"]:
            hard_rows.append(r)
        elif r["deep_margin"] < margin_thresh or int(r["gold_idx"]) != 0:
            close_rows.append(r)
        else:
            normal_rows.append(r)

    rng.shuffle(close_rows)
    rng.shuffle(normal_rows)
    kept_close = close_rows[:max_close_margin]
    kept_normal = normal_rows[:max_normal]
    train_rows = hard_rows + kept_close + kept_normal
    rng.shuffle(train_rows)

    tr_hashes = {sha256_text(r["cands"][r["gold_idx"]][0]) for r in train_rows}
    tv_overlap = len(tr_hashes & val_hashes)
    ev_overlap = sum(
        1 for r in (train_rows + val_rows) if is_eval_overlap(r["cands"][r["gold_idx"]][0], eval_hashes)
    )
    assert tv_overlap == 0, f"FATAL: train/val overlap={tv_overlap}"
    assert ev_overlap == 0, f"FATAL: eval overlap={ev_overlap}"

    stats = {
        "valid_after_filter": len(all_valid),
        "skipped_eval": skipped_eval,
        "skipped_variant_noise": skipped_variant,
        "deep_hard_all": deep_hard_all,
        "viterbi_hard_all": viterbi_hard_all,
        "val_unseen_count": len(val_rows),
        "val_deep_hard_count": sum(1 for r in val_rows if r["deep_hard"]),
        "train_deep_hard_count": len(hard_rows),
        "train_close_or_vit_hard_count": len(kept_close),
        "train_normal_count": len(kept_normal),
        "train_total": len(train_rows),
        "train_val_overlap": tv_overlap,
        "eval_overlap": ev_overlap,
    }
    return train_rows, val_rows, stats


def write_jsonl(path: Path, rows: list[dict[str, Any]]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("w", encoding="utf-8") as f:
        for r in rows:
            f.write(json.dumps(r, ensure_ascii=False) + "\n")


def run_self_test() -> int:
    print("[self-test] build_bisem_v4_data.py 邏輯自檢...", flush=True)
    assert abs(PROD_EFF_LAMBDA - 5.1164444444) < 1e-6
    raw = [
        {"cands": [["台灣今天天氣真好", 100.0], ["臺灣今天天氣真好", 99.0]], "gold_idx": 0},
        {"cands": [["我們要認真做好這件事情", 100.0], ["我們要認真做號這件事情", 100.2]], "gold_idx": 0},
        {"cands": [["明天早上九點準時開會討論", 100.0], ["明天早上九點準時開會討輪", 98.0]], "gold_idx": 0},
        {"cands": [["這份文件需要仔細確認清楚", 100.0], ["這份文件需要子細確認清楚", 99.5]], "gold_idx": 0},
    ]
    # 第 0 句為純異體字 臺/台 錯誤 -> 應被過濾
    ds = [
        [100.0, 102.0],  # variant noise
        [100.0, 101.5],  # genuine deep_hard
        [100.0, 90.0],   # normal
        [100.0, 98.5],   # close_margin (< 3.0)
    ]
    tr, va, st = build_split_rows(
        raw, ds, eval_hashes=set(), val_count=1, max_close_margin=10, max_normal=10, margin_thresh=3.0, seed=42
    )
    assert st["skipped_variant_noise"] == 1
    assert st["deep_hard_all"] == 1
    assert st["train_val_overlap"] == 0
    assert st["eval_overlap"] == 0
    assert len(tr) + len(va) == 3
    # 測試三項過濾規則
    assert classify_deep_hard_noise("世界留傳至今", "世界流傳至今", -40.7) == "extreme_margin"
    assert classify_deep_hard_noise("裡面有多種模版", "裡面有多種模板", -0.06) == "extended_variant"
    assert classify_deep_hard_noise("人們都害怕他", "人們都害怕它", -6.9) == "contextless_pronoun"
    assert classify_deep_hard_noise("警員逮賊意外", "警員戴賊意外", -1.47) is None
    print(f"[self-test] OK: {st}", flush=True)
    return 0


def main() -> int:
    ap = argparse.ArgumentParser(description="BiSem-70M v4 零洩漏 Deep-XL 殘差難題資料工廠")
    ap.add_argument("--self-test", action="store_true")
    ap.add_argument("--corpus-txt", type=Path, default=DEFAULT_CORPUS)
    ap.add_argument("--eval-hashes", type=Path, default=DEFAULT_EVAL_HASHES)
    ap.add_argument("--simplified", type=Path, default=DEFAULT_SIMPLIFIED)
    ap.add_argument("--deep-l2r", type=Path, default=DEFAULT_DEEP_L2R)
    ap.add_argument("--deep-r2l", type=Path, default=DEFAULT_DEEP_R2L)
    ap.add_argument("--ruhi-eval", type=Path, default=DEFAULT_RUHI_EVAL)
    ap.add_argument("--out-dir", type=Path, default=DEFAULT_OUT_DIR)
    ap.add_argument("--mine-count", type=int, default=250_000)
    ap.add_argument("--val-count", type=int, default=5_000)
    ap.add_argument("--max-close-margin", type=int, default=40_000)
    ap.add_argument("--max-normal", type=int, default=30_000)
    ap.add_argument("--margin-thresh", type=float, default=3.0)
    ap.add_argument("--batch-size", type=int, default=384)
    ap.add_argument("--reuse-nbest", action="store_true", help="若 nbest_fresh_250k.jsonl 已存在則直接復用")
    ap.add_argument("--filter-existing", action="store_true", help="僅對既有 train_nbest_v4.jsonl 執行嚴格去雜訊過濾輸出 train_nbest_v4_clean.jsonl")
    ap.add_argument("--min-deep-margin", type=float, default=-7.5, help="deep_hard 允許之最低 margin（過濾錯字／冷門人名）")
    ap.add_argument("--seed", type=int, default=20261221)
    args = ap.parse_args()

    if args.self_test:
        return run_self_test()

    if args.filter_existing:
        eval_hashes = load_eval_hashes(args.eval_hashes)
        out_dir = args.out_dir
        rep = filter_existing_train_jsonl(
            src_jsonl=out_dir / "train_nbest_v4.jsonl",
            dst_jsonl=out_dir / "train_nbest_v4_clean.jsonl",
            val_jsonl=out_dir / "val_nbest_v4_unseen.jsonl",
            eval_hashes=eval_hashes,
            min_margin=args.min_deep_margin,
        )
        print(f"[v4-filter] {json.dumps(rep, ensure_ascii=False, indent=2)}", flush=True)
        return 0

    t0 = time.time()
    out_dir: Path = args.out_dir
    out_dir.mkdir(parents=True, exist_ok=True)
    eval_hashes = load_eval_hashes(args.eval_hashes)
    simplified_chars = load_simplified_chars(args.simplified)

    fresh_txt = out_dir / "sampled_fresh_250k.txt"
    fresh_nbest = out_dir / "nbest_fresh_250k.jsonl"
    train_jsonl = out_dir / "train_nbest_v4.jsonl"
    val_jsonl = out_dir / "val_nbest_v4_unseen.jsonl"
    dev_nbest_v4 = out_dir / "dev_nbest_v4.jsonl"
    summary_json = out_dir / "v4_data_summary.json"

    if not (args.reuse_nbest and fresh_nbest.is_file()):
        print(f"[v4-data 1/4] 抽樣 {args.mine_count:,} 句全新未見台灣繁中句...", flush=True)
        samp_stats = sample_fresh_v4(
            corpus_path=args.corpus_txt,
            prior_paths=DEFAULT_PRIOR_FILES,
            eval_hashes=eval_hashes,
            simplified_chars=simplified_chars,
            out_txt=fresh_txt,
            target_count=args.mine_count,
            seed=args.seed,
        )
        print(f"[v4-data 1/4] 抽樣完成: {samp_stats}", flush=True)

        print(f"[v4-data 2/4] 執行 ruhi_eval --dump-train-nbest ({args.mine_count:,})...", flush=True)
        t_dump = time.time()
        subprocess.run(
            [
                str(args.ruhi_eval),
                "--dump-train-nbest",
                str(fresh_txt),
                str(fresh_nbest),
                "--max-sents",
                str(args.mine_count),
            ],
            check=True,
        )
        print(f"[v4-data 2/4] N-Best 產出完成 ({time.time() - t_dump:.1f}s)", flush=True)
    else:
        samp_stats = {"reused": True}
        print(f"[v4-data 1-2/4] 復用既有 {fresh_nbest}", flush=True)

    # 讀取候選並以 RTX 5070 Ti Deep-XL L2R + R2L Q8 批評
    raw_rows: list[dict[str, Any]] = []
    flat_texts: list[str] = []
    slices: list[tuple[int, int]] = []
    with fresh_nbest.open("r", encoding="utf-8") as f:
        for line in f:
            s = line.strip()
            if not s:
                continue
            row = json.loads(s)
            cands = row.get("cands") or []
            g_idx = int(row.get("gold_idx", -1))
            if len(cands) < 2 or not (0 <= g_idx < len(cands)):
                continue
            s0 = len(flat_texts)
            flat_texts.extend(c[0] for c in cands)
            slices.append((s0, len(flat_texts)))
            raw_rows.append(row)

    print(
        f"[v4-data 3/4] 準備以 Deep-XL L2R+R2L Q8 批評 {len(raw_rows):,} 句 ({len(flat_texts):,} 候選)...",
        flush=True,
    )
    # 必須先匯入 audit_bisem_ensemble（間接匯入 train_gold_hierarchical_lm），再 import torch
    from audit_bisem_ensemble import load_causal_glmh_model, score_causal_flat
    import torch

    device = torch.device("cuda" if torch.cuda.is_available() else "cpu")
    amp_dtype = torch.bfloat16 if device.type == "cuda" else torch.float32

    t_l2r = time.time()
    m_l2r, c2i_l = load_causal_glmh_model(args.deep_l2r, device)
    sc_l2r = score_causal_flat(
        m_l2r, c2i_l, flat_texts, device, amp_dtype, reverse=False, batch_size=args.batch_size
    )
    del m_l2r
    if device.type == "cuda":
        torch.cuda.empty_cache()
    print(f"[v4-data 3/4] Deep-XL L2R 完成 ({time.time() - t_l2r:.1f}s)", flush=True)

    t_r2l = time.time()
    m_r2l, c2i_r = load_causal_glmh_model(args.deep_r2l, device)
    sc_r2l = score_causal_flat(
        m_r2l, c2i_r, flat_texts, device, amp_dtype, reverse=True, batch_size=args.batch_size
    )
    del m_r2l
    if device.type == "cuda":
        torch.cuda.empty_cache()
    print(f"[v4-data 3/4] Deep-XL R2L 完成 ({time.time() - t_r2l:.1f}s)", flush=True)

    deep_scores_list: list[list[float]] = []
    for row, (s0, s1) in zip(raw_rows, slices):
        nn_sc = [float(c[1]) for c in row["cands"]]
        d_sc = compute_deep_ensemble_scores(nn_sc, sc_l2r[s0:s1], sc_r2l[s0:s1], eff_lambda=PROD_EFF_LAMBDA)
        deep_scores_list.append(d_sc)

    train_rows, val_rows, split_stats = build_split_rows(
        raw_rows=raw_rows,
        deep_scores_list=deep_scores_list,
        eval_hashes=eval_hashes,
        val_count=args.val_count,
        max_close_margin=args.max_close_margin,
        max_normal=args.max_normal,
        margin_thresh=args.margin_thresh,
        seed=args.seed + 7,
    )
    write_jsonl(train_jsonl, train_rows)
    write_jsonl(val_jsonl, val_rows)
    print(f"[v4-data 3/4] 切分完成: {split_stats}", flush=True)

    # 順手產出最新 post-Phase-D dev_nbest_v4.jsonl（--diverse-nbest 對齊生產候選多樣性）供離線稽核
    print("[v4-data 4/4] 執行 ruhi_eval --set dev --diverse-nbest --dump-nbest...", flush=True)
    subprocess.run(
        [
            str(args.ruhi_eval),
            "--set",
            "dev",
            "--diverse-nbest",
            "--dump-nbest",
            str(dev_nbest_v4),
            "--top-k",
            "24",
        ],
        check=True,
    )

    summary = {
        "elapsed_sec": round(time.time() - t0, 1),
        "eff_lambda": PROD_EFF_LAMBDA,
        "sampling": samp_stats,
        "total_nbest_groups": len(raw_rows),
        "total_flat_candidates": len(flat_texts),
        "split": split_stats,
        "train_jsonl": str(train_jsonl),
        "val_jsonl": str(val_jsonl),
        "dev_nbest_v4": str(dev_nbest_v4),
    }
    summary_json.write_text(json.dumps(summary, ensure_ascii=False, indent=2), encoding="utf-8")
    print(f"[v4-data] 全部完成 ({summary['elapsed_sec']}s) -> {summary_json}", flush=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
