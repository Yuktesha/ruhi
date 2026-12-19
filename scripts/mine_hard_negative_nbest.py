#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""
如喜（RuhI）BiSem-70M v2 困難負樣本（Hard-Negative）N-Best 挖礦工廠
(scripts/mine_hard_negative_nbest.py)

流程：
1. 從 `eval_reports/local/c8_v2_work/corpus.txt` 抽樣 700,000 句乾淨現代台灣繁體中文
   （6..32 純漢字；嚴格排除 `eval_hashes.txt`、簡體字、高比例文言與已出現於 `sampled_500k_b2.txt` 之句段）。
2. 呼叫最新版 `./ruhi-core/target/release/ruhi_eval --dump-train-nbest` 執行 HRZD 式
   `A -> B -> N-Best C[1..K]` 解碼（自動濾除破音字編碼歧義與 Oracle 不可達句）。
3. 同時匯出當前引擎的 `dev_nbest_v2.jsonl`（僅供離線診斷對比，嚴禁參與訓練）。
4. 合併 `train_nbest_fresh_v2.jsonl` + `train_nbest_current_b2.jsonl`（依 `sha256(gold)` 去重並斷言 `eval_overlap == 0`），
   以 ~1:1 比例建構均衡之 `train_nbest_hard_v2.jsonl`（最多 140,000 筆 Hard Negatives + 140,000 筆 Close-Margin / Easy 錨點）。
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

REPO_ROOT = Path(__file__).resolve().parent.parent
WENYAN_CHARS = frozenset("之乎者也矣焉哉曰吾汝爾夫豈乃兮厥")
MODERN_MARKERS = frozenset("的了是在就都會這那把被讓很不我有你他她它嗎呢喔嘛呀吧")
CJK_RE = re.compile(r"^[\u4e00-\u9fff]{6,32}$")


def sha256_text(s: str) -> str:
    return hashlib.sha256(s.encode("utf-8")).hexdigest()


def load_eval_hashes(path: Path) -> set[str]:
    if not path.is_file():
        raise FileNotFoundError(f"Missing eval_hashes file: {path}")
    return {line.strip() for line in path.read_text(encoding="utf-8").splitlines() if line.strip()}


def load_simplified_chars(path: Path) -> frozenset[str]:
    if not path.is_file():
        return frozenset()
    text = path.read_text(encoding="utf-8")
    return frozenset(ch for ch in text if not ch.isspace())


def sample_fresh_sentences(
    corpus_path: Path,
    existing_path: Path,
    eval_hashes: set[str],
    simplified_chars: frozenset[str],
    out_txt: Path,
    target_count: int,
    seed: int,
) -> dict[str, int]:
    print(f"[mine 1/4] loading existing sentence hashes from {existing_path}...", flush=True)
    seen_hashes: set[str] = set()
    if existing_path.is_file():
        with existing_path.open("r", encoding="utf-8") as f:
            for line in f:
                s = line.strip()
                if s:
                    seen_hashes.add(sha256_text(s))
    print(f"[mine 1/4] loaded {len(seen_hashes):,} existing hashes", flush=True)

    stats: Counter[str] = Counter()
    # Reservoir sampling across the full 21.7M-line corpus for uniform modern diversity
    rng = random.Random(seed)
    reservoir: list[str] = []
    # Deduplicate candidate lines cleanly within sampling
    sampled_hashes: set[str] = set()
    t0 = time.time()

    with corpus_path.open("r", encoding="utf-8") as f:
        for line in f:
            s = line.strip()
            stats["scanned"] += 1
            if not CJK_RE.match(s):
                continue
            if simplified_chars and not simplified_chars.isdisjoint(s):
                stats["skipped_simplified"] += 1
                continue
            if len(s) <= 24:
                wy_cnt = sum(1 for ch in s if ch in WENYAN_CHARS)
                if wy_cnt >= 2 and MODERN_MARKERS.isdisjoint(s):
                    stats["skipped_wenyan"] += 1
                    continue
            h = sha256_text(s)
            if h in eval_hashes:
                stats["skipped_eval_overlap"] += 1
                continue
            if h in seen_hashes or h in sampled_hashes:
                stats["skipped_dup_existing"] += 1
                continue
            stats["eligible"] += 1
            n_elig = stats["eligible"]
            if len(reservoir) < target_count:
                reservoir.append(s)
                sampled_hashes.add(h)
            else:
                j = rng.randrange(n_elig)
                if j < target_count:
                    old = reservoir[j]
                    sampled_hashes.discard(sha256_text(old))
                    reservoir[j] = s
                    sampled_hashes.add(h)
            if stats["scanned"] % 5_000_000 == 0:
                print(
                    f"[mine 1/4] scanned={stats['scanned']:,} eligible={stats['eligible']:,} "
                    f"kept={len(reservoir):,} ({time.time()-t0:.1f}s)",
                    flush=True,
                )

    rng.shuffle(reservoir)
    out_txt.parent.mkdir(parents=True, exist_ok=True)
    with out_txt.open("w", encoding="utf-8") as out_f:
        for s in reservoir:
            out_f.write(s + "\n")
    stats["written"] = len(reservoir)
    print(
        f"[mine 1/4] wrote {len(reservoir):,} fresh sentences to {out_txt} "
        f"({time.time()-t0:.1f}s, stats={dict(stats)})",
        flush=True,
    )
    return dict(stats)


def run_cmd(cmd: list[str], label: str) -> None:
    print(f"[{label}] running: {' '.join(cmd)}", flush=True)
    t0 = time.time()
    res = subprocess.run(cmd, cwd=str(REPO_ROOT), check=True)
    assert res.returncode == 0
    print(f"[{label}] finished in {time.time()-t0:.1f}s", flush=True)


def build_balanced_hard_dataset(
    fresh_jsonl: Path,
    prior_jsonl: Path,
    eval_hashes: set[str],
    out_jsonl: Path,
    max_hard: int,
    easy_ratio: float,
    close_margin_frac: float,
    seed: int,
) -> dict[str, Any]:
    print(f"[mine 4/4] merging & balancing {fresh_jsonl} + {prior_jsonl}...", flush=True)
    seen: set[str] = set()
    hard_lines: list[str] = []
    easy_items: list[tuple[float, str]] = []  # (margin s0 - s1, raw_json_line)
    eval_overlap = 0
    dup_count = 0
    skipped_invalid = 0
    source_counts: Counter[str] = Counter()

    for label, path in [("fresh_v2", fresh_jsonl), ("prior_b2", prior_jsonl)]:
        if not path.is_file():
            print(f"[warn] missing {path}, skipping", flush=True)
            continue
        with path.open("r", encoding="utf-8") as f:
            for line in f:
                s = line.strip()
                if not s:
                    continue
                row = json.loads(s)
                cands = row.get("cands", [])
                g_idx = int(row.get("gold_idx", -1))
                if g_idx < 0 or g_idx >= len(cands) or len(cands) < 2:
                    skipped_invalid += 1
                    continue
                gold_text = cands[g_idx][0]
                gh = sha256_text(gold_text)
                if gh in eval_hashes:
                    eval_overlap += 1
                    continue
                # Also guard stripped form
                gold_stripped = re.sub(r"\s+", "", gold_text)
                if gold_stripped != gold_text and sha256_text(gold_stripped) in eval_hashes:
                    eval_overlap += 1
                    continue
                if gh in seen:
                    dup_count += 1
                    continue
                seen.add(gh)
                source_counts[f"{label}_total"] += 1
                if g_idx != 0:
                    if len(hard_lines) < max_hard:
                        hard_lines.append(s)
                        source_counts[f"{label}_hard"] += 1
                else:
                    s0 = float(cands[0][1])
                    s1 = float(cands[1][1])
                    easy_items.append((s0 - s1, s))
                    source_counts[f"{label}_easy"] += 1

    assert eval_overlap == 0, f"Leakage detected! eval_overlap={eval_overlap}"

    rng = random.Random(seed)
    target_easy = int(round(len(hard_lines) * easy_ratio))
    target_easy = min(target_easy, len(easy_items))
    n_close = int(round(target_easy * close_margin_frac))
    n_rand = target_easy - n_close

    easy_items.sort(key=lambda x: x[0])
    chosen_easy = [line for _, line in easy_items[:n_close]]
    rest_easy = [line for _, line in easy_items[n_close:]]
    if n_rand > 0 and rest_easy:
        rng.shuffle(rest_easy)
        chosen_easy.extend(rest_easy[:n_rand])

    combined = hard_lines + chosen_easy
    rng.shuffle(combined)

    out_jsonl.parent.mkdir(parents=True, exist_ok=True)
    with out_jsonl.open("w", encoding="utf-8") as out_f:
        for line in combined:
            out_f.write(line + "\n")

    summary = {
        "hard_count": len(hard_lines),
        "easy_total_available": len(easy_items),
        "easy_selected_close_margin": n_close,
        "easy_selected_random": len(chosen_easy) - n_close,
        "easy_selected_total": len(chosen_easy),
        "total_written": len(combined),
        "hard_ratio": round(len(hard_lines) / max(1, len(combined)), 4),
        "eval_overlap": eval_overlap,
        "duplicates_removed": dup_count,
        "skipped_invalid": skipped_invalid,
        "source_counts": dict(source_counts),
        "output_path": str(out_jsonl),
    }
    print(f"[mine 4/4] balanced summary: {json.dumps(summary, ensure_ascii=False, indent=2)}", flush=True)
    return summary


def main() -> int:
    ap = argparse.ArgumentParser(description="如喜 BiSem-70M v2 困難負樣本 N-Best 挖礦")
    ap.add_argument("--corpus", type=Path, default=REPO_ROOT / "eval_reports/local/c8_v2_work/corpus.txt")
    ap.add_argument("--existing-txt", type=Path, default=REPO_ROOT / "eval_reports/local/phase2_deep_xl/sampled_500k_b2.txt")
    ap.add_argument("--prior-nbest", type=Path, default=REPO_ROOT / "eval_reports/local/phase2_deep_xl/train_nbest_current_b2.jsonl")
    ap.add_argument("--eval-hashes", type=Path, default=REPO_ROOT / "eval_reports/local/eval_hashes.txt")
    ap.add_argument("--simplified", type=Path, default=REPO_ROOT / "eval_reports/local/twfilter_cache/simplified_only.txt")
    ap.add_argument("--ruhi-eval", type=Path, default=REPO_ROOT / "ruhi-core/target/release/ruhi_eval")
    ap.add_argument("--out-dir", type=Path, default=REPO_ROOT / "eval_reports/local/bisem_70m_mbr_v2")
    ap.add_argument("--target-fresh", type=int, default=700_000)
    ap.add_argument("--max-hard", type=int, default=140_000)
    ap.add_argument("--easy-ratio", type=float, default=1.0)
    ap.add_argument("--close-margin-frac", type=float, default=0.70)
    ap.add_argument("--seed", type=int, default=20261219)
    ap.add_argument("--skip-sample", action="store_true")
    ap.add_argument("--skip-dump", action="store_true")
    args = ap.parse_args()

    t0 = time.time()
    args.out_dir.mkdir(parents=True, exist_ok=True)
    eval_hashes = load_eval_hashes(args.eval_hashes)
    simplified = load_simplified_chars(args.simplified)
    print(f"[mine] loaded eval_hashes={len(eval_hashes):,}, simplified_chars={len(simplified):,}", flush=True)

    fresh_txt = args.out_dir / "sampled_700k_v2.txt"
    fresh_jsonl = args.out_dir / "train_nbest_fresh_v2.jsonl"
    dev_nbest_v2 = args.out_dir / "dev_nbest_v2.jsonl"
    balanced_jsonl = args.out_dir / "train_nbest_hard_v2.jsonl"

    sample_stats: dict[str, int] = {}
    if not args.skip_sample:
        sample_stats = sample_fresh_sentences(
            args.corpus,
            args.existing_txt,
            eval_hashes,
            simplified,
            fresh_txt,
            target_count=args.target_fresh,
            seed=args.seed,
        )

    if not args.skip_dump:
        run_cmd(
            [
                str(args.ruhi_eval),
                "--dump-train-nbest",
                str(fresh_txt),
                str(fresh_jsonl),
                "--max-sents",
                str(args.target_fresh),
            ],
            "mine 2/4",
        )
        run_cmd(
            [
                str(args.ruhi_eval),
                "--set",
                "dev",
                "--dump-nbest",
                str(dev_nbest_v2),
                "--diverse-nbest",
                "--top-k",
                "24",
            ],
            "mine 3/4",
        )

    bal_stats = build_balanced_hard_dataset(
        fresh_jsonl,
        args.prior_nbest,
        eval_hashes,
        balanced_jsonl,
        max_hard=args.max_hard,
        easy_ratio=args.easy_ratio,
        close_margin_frac=args.close_margin_frac,
        seed=args.seed,
    )

    summary = {
        "elapsed_sec": round(time.time() - t0, 1),
        "sampling": sample_stats,
        "balanced": bal_stats,
        "dev_nbest_v2": str(dev_nbest_v2),
    }
    (args.out_dir / "mining_summary.json").write_text(
        json.dumps(summary, ensure_ascii=False, indent=2), encoding="utf-8"
    )
    print(f"[mine] ALL DONE in {time.time()-t0:.1f}s!", flush=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
