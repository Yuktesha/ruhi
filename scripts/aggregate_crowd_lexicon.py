#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""
如喜（RuhI）Stage 6 官方群集詞庫治理聚合器 (aggregate_crowd_lexicon.py)

功能：
1. 彙整多個來自本機端 Opt-In 匯出之匿名批次（`CrowdExportBatch` JSON，零原始句子）。
2. 多源獨立共識（Quorum）＋ 單一來源防洗詞限制 ＋ 截尾平均（Trimmed Mean）防極端偏移。
3. 構式槽位分布收斂分類：`single_pos`（單一詞性 >= 85%）與 `dual_pos`（穩定雙兼類 `p1+p2 >= 85%` 且 `p2 >= 25%`）。
4. `AGENTS.md` 純潔性閘門：自動拒絕含「的／得／地」之透明短語、數字、簡化或無效符號、字數與音節數不符項目。
5. 雙份核心詞庫位元組一致檢核（`--check-sync`）：驗證 `data/lexicon_core.tsv` 與 `ruhi_lexicon/data/lexicon_core.tsv` 完全一致。
"""
from __future__ import annotations

import argparse
import hashlib
import json
import math
import re
import sys
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
POS_NAMES = [
    "NOUN_INANIMATE",
    "NOUN_HUMAN",
    "NOUN_ANIMAL",
    "VERB",
    "ADJ_STATIVE",
    "ADV_FUNC",
]
SYNTAX_PARTICLES = frozenset("的得地")
RE_DIGIT = re.compile(r"[0-9０-９]")


def is_cjk_hanzi(ch: str) -> bool:
    o = ord(ch)
    return (0x4E00 <= o <= 0x9FFF) or (0x3400 <= o <= 0x4DBF)


def passes_agents_purity_gate(word: str, bopomofo: str) -> tuple[bool, str]:
    w = word.strip()
    bpm = " ".join(bopomofo.strip().split())
    n_chars = len(w)
    if n_chars < 2 or n_chars > 6:
        return False, "length_out_of_range"
    if not all(is_cjk_hanzi(c) for c in w):
        return False, "non_cjk_hanzi"
    if any(c in SYNTAX_PARTICLES for c in w):
        return False, "transparent_syntax_particle"
    if RE_DIGIT.search(w):
        return False, "contains_digits"
    syls = bpm.split(" ") if bpm else []
    if len(syls) != n_chars:
        return False, "syllable_count_mismatch"
    return True, "ok"


def trimmed_mean(values: list[float], trim_ratio: float) -> float:
    if not values:
        return 0.0
    xs = sorted(values)
    k = int(math.floor(len(xs) * max(0.0, min(0.45, trim_ratio))))
    core = xs[k : len(xs) - k] if len(xs) - 2 * k >= 1 else xs
    return sum(core) / len(core)


def shannon_entropy(probs: list[float]) -> float:
    h = 0.0
    for p in probs:
        if p > 1e-12:
            h -= p * math.log2(p)
    return h


def check_dual_core_lexicon_sync(root: Path = ROOT) -> tuple[bool, str]:
    p1 = root / "data" / "lexicon_core.tsv"
    p2 = root / "ruhi_lexicon" / "data" / "lexicon_core.tsv"
    if not p1.is_file() or not p2.is_file():
        return False, f"missing lexicon_core.tsv: {p1.is_file()} vs {p2.is_file()}"
    b1 = p1.read_bytes()
    b2 = p2.read_bytes()
    if b1 != b2:
        h1 = hashlib.sha256(b1).hexdigest()[:12]
        h2 = hashlib.sha256(b2).hexdigest()[:12]
        return False, f"byte mismatch: data={h1} ({len(b1)}B) vs ruhi_lexicon/data={h2} ({len(b2)}B)"
    h1 = hashlib.sha256(b1).hexdigest()[:12]
    return True, f"synced sha256={h1} ({len(b1)} bytes)"


def aggregate_batches(
    batches: list[dict],
    min_quorum: int = 5,
    trim_ratio: float = 0.10,
) -> dict:
    grouped: dict[tuple[str, str], list[dict]] = defaultdict(list)
    rejected_purity: list[dict] = []

    for batch in batches:
        seen_in_batch: set[tuple[str, str]] = set()
        for item in batch.get("items", []):
            word = str(item.get("word", "")).strip()
            bpm = " ".join(str(item.get("bopomofo", "")).strip().split())
            key = (word, bpm)
            if key in seen_in_batch:
                # 單一批次最多一票，防止單來源重複洗詞
                continue
            seen_in_batch.add(key)

            ok, reason = passes_agents_purity_gate(word, bpm)
            if not ok:
                rejected_purity.append({"word": word, "bopomofo": bpm, "reason": reason})
                continue

            pos_dist = item.get("pos_distribution", [])
            if not isinstance(pos_dist, list) or len(pos_dist) != 6:
                rejected_purity.append({"word": word, "bopomofo": bpm, "reason": "bad_pos_dist"})
                continue
            grouped[key].append(item)

    promoted: list[dict] = []
    rejected_quorum: list[dict] = []
    rejected_unconverged: list[dict] = []

    for (word, bpm), votes in sorted(grouped.items()):
        if len(votes) < min_quorum:
            rejected_quorum.append({"word": word, "bopomofo": bpm, "votes": len(votes)})
            continue

        agg_pos = [
            trimmed_mean([float(v["pos_distribution"][i]) for v in votes], trim_ratio)
            for i in range(6)
        ]
        s = sum(agg_pos)
        if s <= 1e-9:
            rejected_unconverged.append({"word": word, "bopomofo": bpm, "reason": "zero_pos_mass"})
            continue
        agg_pos = [round(x / s, 4) for x in agg_pos]

        ranked = sorted(enumerate(agg_pos), key=lambda kv: kv[1], reverse=True)
        (i1, p1), (i2, p2) = ranked[0], ranked[1]
        if p1 >= 0.85:
            pos_class = "single_pos"
            pos_labels = [POS_NAMES[i1]]
        elif (p1 + p2) >= 0.85 and p2 >= 0.25:
            pos_class = "dual_pos"
            pos_labels = [POS_NAMES[i1], POS_NAMES[i2]]
        else:
            rejected_unconverged.append(
                {
                    "word": word,
                    "bopomofo": bpm,
                    "votes": len(votes),
                    "top1": p1,
                    "top2": p2,
                    "reason": "high_entropy_unconverged",
                }
            )
            continue

        mask = []
        for j in range(10):
            ones = sum(1 for v in votes if len(v.get("ontology_mask", [])) == 10 and int(v["ontology_mask"][j]) != 0)
            mask.append(1 if ones * 2 >= len(votes) else 0)

        promoted.append(
            {
                "word": word,
                "bopomofo": bpm,
                "votes": len(votes),
                "convergence": pos_class,
                "pos_labels": pos_labels,
                "pos_distribution": agg_pos,
                "ontology_mask": mask,
                "entropy_bits": round(shannon_entropy([x / s for x in agg_pos]), 4),
            }
        )

    return {
        "promoted": promoted,
        "rejected_quorum": rejected_quorum,
        "rejected_unconverged": rejected_unconverged,
        "rejected_purity": rejected_purity,
    }


def run_self_test() -> None:
    batches = []
    for src in range(6):
        # 5 個正常匿名來源投票「鋪展」為動詞，第 6 個極端異常來源企圖拉偏為名詞
        p_vec = [0.95, 0.01, 0.01, 0.01, 0.01, 0.01] if src == 5 else [0.02, 0.01, 0.01, 0.94, 0.01, 0.01]
        items = [
            {
                "word": "鋪展",
                "bopomofo": "ㄆㄨ ㄓㄢˇ",
                "entity_category": "unknown",
                "pos_distribution": p_vec,
                "ontology_mask": [0, 0, 0, 0, 0, 0, 1, 0, 0, 0],
            },
            # 含「的」透明短語：必須被 AGENTS.md 閘門攔截
            {
                "word": "翠綠的山",
                "bopomofo": "ㄘㄨㄟˋ ㄌㄩˋ ˙ㄉㄜ ㄕㄢ",
                "entity_category": "unknown",
                "pos_distribution": [0.95, 0.01, 0.01, 0.01, 0.01, 0.01],
                "ontology_mask": [1] + [0] * 9,
            },
            # 穩定兼類詞 DualPOS（60% NOUN_INANIMATE / 40% VERB）
            {
                "word": "快閃",
                "bopomofo": "ㄎㄨㄞˋ ㄕㄢˇ",
                "entity_category": "unknown",
                "pos_distribution": [0.58, 0.01, 0.01, 0.38, 0.01, 0.01],
                "ontology_mask": [1, 0, 0, 0, 0, 0, 1, 0, 0, 0],
            },
        ]
        # 同批次洗詞攻擊：重複推兩次「只過一次」只計一票
        if src < 2:
            items.append(
                {
                    "word": "低票詞",
                    "bopomofo": "ㄉㄧ ㄆㄧㄠˋ ㄘˊ",
                    "entity_category": "unknown",
                    "pos_distribution": [0.95, 0.01, 0.01, 0.01, 0.01, 0.01],
                    "ontology_mask": [1] + [0] * 9,
                }
            )
        batches.append({"schema_version": 1, "items": items})

    res = aggregate_batches(batches, min_quorum=5, trim_ratio=0.17)
    prom_map = {x["word"]: x for x in res["promoted"]}
    assert "鋪展" in prom_map and prom_map["鋪展"]["convergence"] == "single_pos"
    assert prom_map["鋪展"]["pos_labels"] == ["VERB"]
    assert "快閃" in prom_map and prom_map["快閃"]["convergence"] == "dual_pos"
    assert set(prom_map["快閃"]["pos_labels"]) == {"NOUN_INANIMATE", "VERB"}
    assert any(x["word"] == "翠綠的山" and x["reason"] == "transparent_syntax_particle" for x in res["rejected_purity"])
    assert any(x["word"] == "低票詞" and x["votes"] == 2 for x in res["rejected_quorum"])
    print("[SELF-TEST PASS] quorum + trimmed_mean + single/dual_pos + AGENTS purity verified.")


def main() -> int:
    parser = argparse.ArgumentParser(description="RuhI Stage 6 Crowd Lexicon Governance Aggregator")
    parser.add_argument("--inputs", nargs="*", default=[], help="匿名批次 JSON 檔案路徑清單")
    parser.add_argument("--min-quorum", type=int, default=5, help="最少獨立來源票數門檻")
    parser.add_argument("--trim-ratio", type=float, default=0.10, help="雙側截尾比例 (0..0.45)")
    parser.add_argument("--check-sync", action="store_true", help="檢查雙份核心詞庫 lexicon_core.tsv 位元組一致性")
    parser.add_argument("--self-test", action="store_true", help="執行離線聚合器自我驗證")
    parser.add_argument("--dry-run", action="store_true", help="僅輸出 JSON 審計結果，不改寫任何檔案")
    args = parser.parse_args()

    if args.self_test:
        run_self_test()

    if args.check_sync:
        synced, msg = check_dual_core_lexicon_sync(ROOT)
        print(f"[LEXICON SYNC] {msg}")
        if not synced:
            return 1

    if args.inputs:
        batches = []
        for p_str in args.inputs:
            p = Path(p_str)
            with p.open("r", encoding="utf-8") as fh:
                batches.append(json.load(fh))
        res = aggregate_batches(batches, min_quorum=args.min_quorum, trim_ratio=args.trim_ratio)
        print(json.dumps(res, ensure_ascii=False, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
