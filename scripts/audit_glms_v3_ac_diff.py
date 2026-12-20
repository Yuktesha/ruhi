#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""
如喜（RuhI）GLMs v3 Phase A — A→B→C→AC diff 閉環體檢與反例採集腳本
(scripts/audit_glms_v3_ac_diff.py)

僅使用 Python 標準函式庫。功能：
1. Audit 1：從 corpus.txt 抽樣乾淨現代台灣繁中句（嚴格排除 eval_hashes.txt 與 sampled_700k_v2.txt），
   呼叫 ruhi_eval --dump-train-nbest 產生 N-Best，再透過本機 GPU ruhi_reranker (RNQ1)
   找出 GLMs v2 仍答錯的殘差難題（glms_v2_residual_hard.jsonl）與錯誤分類統計。
2. Audit 2：評估 bisem_probe_suite.json 跨句代詞 20 題 + 12 題短跨句（2–3 音節）／主賓切換探針。
3. Audit 3：評估 20 題零清單中歐同碼 [SPAN] 探針（RNP1 ProbeSlotPos），輸出 bilingual_span_probe_v3.json。
"""
from __future__ import annotations

import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
import random
import re
import socket
import struct
import subprocess
import sys
import time
from typing import Any

REPO_ROOT = Path(__file__).resolve().parent.parent
DEFAULT_CORPUS = REPO_ROOT / "eval_reports/local/c8_v2_work/corpus.txt"
DEFAULT_EVAL_HASHES = REPO_ROOT / "eval_reports/local/eval_hashes.txt"
DEFAULT_SIMPLIFIED = REPO_ROOT / "eval_reports/local/twfilter_cache/simplified_only.txt"
DEFAULT_PRIOR_SAMPLED = REPO_ROOT / "eval_reports/local/bisem_70m_mbr_v2/sampled_700k_v2.txt"
DEFAULT_RUHI_EVAL = REPO_ROOT / "ruhi-core/target/release/ruhi_eval"
DEFAULT_PROBE_SUITE = REPO_ROOT / "ruhi_lexicon/eval/bisem_probe_suite.json"
DEFAULT_SOCKET = "/run/user/1000/ruhi_neural_reranker_v1.sock"
DEFAULT_OUT_DIR = REPO_ROOT / "eval_reports/local/bisem_70m_v3_phase_a"

WENYAN_CHARS = frozenset("之乎者也矣焉哉曰吾汝爾夫豈乃兮厥")
MODERN_MARKERS = frozenset("的了是在就都會這那把被讓很不我有你他她它嗎呢喔嘛呀吧")
PRONOUN_CHARS = frozenset("他她它牠祂")
FUNC_PIVOT_CHARS = frozenset("的得地在再和漢或是試事視裡理做作那哪已以即及也野就舊才材")
POS_NAMES = ["NOUN_INANIM", "NOUN_HUMAN", "NOUN_ANIMAL", "VERB", "ADJ_STATIVE", "ADV_FUNC"]
CJK_RE = re.compile(r"^[\u4e00-\u9fff]{4,32}$")

SHORT_CROSS_PRONOUN_CASES: list[dict[str, Any]] = [
    {
        "id": "v3_sp_01",
        "tag": "obj_to_subj_3syl",
        "prefix": "有個印度男孩叫做A沒，他很喜歡一個台灣小女孩，",
        "good": "她叫做",
        "bad": ["他叫做", "它叫做"],
    },
    {
        "id": "v3_sp_02",
        "tag": "obj_to_subj_2syl",
        "prefix": "有個印度男孩叫做A沒，他很喜歡一個台灣小女孩，",
        "good": "她叫",
        "bad": ["他叫", "它叫"],
    },
    {
        "id": "v3_sp_03",
        "tag": "subj_keep_obj_opp_gender",
        "prefix": "有個印度男孩叫做A沒，",
        "good": "他很喜歡一個台灣小女孩",
        "bad": ["她很喜歡一個台灣小女孩"],
    },
    {
        "id": "v3_sp_04",
        "tag": "subj_keep_obj_opp_gender_sym",
        "prefix": "有個台灣小女孩，",
        "good": "她很喜歡一個印度男孩",
        "bad": ["他很喜歡一個印度男孩"],
    },
    {
        "id": "v3_sp_05",
        "tag": "obj_to_subj_3syl_sym",
        "prefix": "有個台灣小女孩，她很喜歡一個印度男孩，",
        "good": "他叫做",
        "bad": ["她叫做", "它叫做"],
    },
    {
        "id": "v3_sp_06",
        "tag": "animal_2syl",
        "prefix": "我的朋友養了一條狗，",
        "good": "牠叫",
        "bad": ["他叫", "它叫"],
    },
    {
        "id": "v3_sp_07",
        "tag": "animal_3syl",
        "prefix": "我的朋友養了一條狗，",
        "good": "牠餓了",
        "bad": ["他餓了", "它餓了"],
    },
    {
        "id": "v3_sp_08",
        "tag": "human_interpersonal_3syl",
        "prefix": "這套系統設計得很爛，",
        "good": "別理他",
        "bad": ["別理它"],
    },
    {
        "id": "v3_sp_09",
        "tag": "inanimate_3syl",
        "prefix": "這台伺服器效能很穩，",
        "good": "它很穩",
        "bad": ["他很穩"],
    },
    {
        "id": "v3_sp_10",
        "tag": "female_3syl",
        "prefix": "我妹妹剛從日本回來。",
        "good": "她來了",
        "bad": ["他來了"],
    },
    {
        "id": "v3_sp_11",
        "tag": "male_3syl",
        "prefix": "我爸爸剛從高雄回來。",
        "good": "他來了",
        "bad": ["她來了"],
    },
    {
        "id": "v3_sp_12",
        "tag": "reciprocal_dual",
        "prefix": "我的朋友沈伯洋立委的太太養了一條狗，",
        "good": "她很愛牠",
        "bad": ["她很愛她", "他很愛牠"],
    },
]

BILINGUAL_SPAN_CASES: list[dict[str, Any]] = [
    # 12 positive entity/name slots
    {"id": "bs_p01", "label": "entity", "left": "住隔壁的", "right": "講話很幽默"},
    {"id": "bs_p02", "label": "entity", "left": "一個歐洲菜市場男性名", "right": "這個字裡"},
    {"id": "bs_p03", "label": "entity", "left": "這個小女孩也很喜歡這個印度男孩", "right": "。"},
    {"id": "bs_p04", "label": "entity", "left": "有個印度男孩名叫", "right": "，"},
    {"id": "bs_p05", "label": "entity", "left": "我剛認識的", "right": "很親切"},
    {"id": "bs_p06", "label": "entity", "left": "聽說", "right": "昨天剛回台灣"},
    {"id": "bs_p07", "label": "entity", "left": "這位叫做", "right": "的設計師很有才華"},
    {"id": "bs_p08", "label": "entity", "left": "我們昨天跟", "right": "一起吃飯"},
    {"id": "bs_p09", "label": "entity", "left": "", "right": "是個有為的歐洲青年"},
    {"id": "bs_p10", "label": "entity", "left": "印度籍男孩", "right": "和他的女朋友"},
    {"id": "bs_p11", "label": "entity", "left": "把", "right": "打開來看看"},
    {"id": "bs_p12", "label": "entity", "left": "他正在用", "right": "寫程式"},
    # 8 negative split-Chinese slots
    {"id": "bs_n01", "label": "non_entity", "left": "這個字裡有", "right": "沒有B"},
    {"id": "bs_n02", "label": "non_entity", "left": "我的朋友", "right": "沒來"},
    {"id": "bs_n03", "label": "non_entity", "left": "印度男孩", "right": "沒有來"},
    {"id": "bs_n04", "label": "non_entity", "left": "所以", "right": "沒有大寫"},
    {"id": "bs_n05", "label": "non_entity", "left": "有", "right": "沒？"},
    {"id": "bs_n06", "label": "non_entity", "left": "這件事", "right": "沒辦法處理"},
    {"id": "bs_n07", "label": "non_entity", "left": "有", "right": "沒有B，有C沒有D"},
    {"id": "bs_n08", "label": "non_entity", "left": "大家都在問", "right": "沒關係嗎"},
]


def sha256_text(s: str) -> str:
    return hashlib.sha256(s.encode("utf-8")).hexdigest()


def load_eval_hashes(path: Path) -> set[str]:
    if not path.is_file():
        raise FileNotFoundError(f"找不到 eval_hashes 檔案：{path}")
    return {line.strip() for line in path.read_text(encoding="utf-8").splitlines() if line.strip()}


def load_simplified_chars(path: Path) -> frozenset[str]:
    if not path.is_file():
        return frozenset()
    return frozenset(ch for ch in path.read_text(encoding="utf-8") if not ch.isspace())


def recv_exact(sock: socket.socket, n: int) -> bytes:
    buf = bytearray()
    while len(buf) < n:
        chunk = sock.recv(n - len(buf))
        if not chunk:
            raise RuntimeError("與 ruhi_reranker Socket 連線意外中斷")
        buf.extend(chunk)
    return bytes(buf)


def query_rnq1(
    sock_path: str,
    prefix: str,
    cands: list[str],
    req_id: int = 1,
    timeout_ms: int = 2000,
) -> list[float]:
    pb = prefix.encode("utf-8")
    payload = bytearray(b"RNQ1")
    payload += struct.pack("<QHH", req_id, timeout_ms, len(pb)) + pb
    payload += struct.pack("<H", len(cands))
    for c in cands:
        cb = c.encode("utf-8")
        payload += struct.pack("<H", len(cb)) + cb
    framed = struct.pack("<I", len(payload)) + payload
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as s:
        s.settimeout(max(2.0, timeout_ms / 1000.0 + 1.0))
        s.connect(sock_path)
        s.sendall(framed)
        frame_len = struct.unpack("<I", recv_exact(s, 4))[0]
        body = recv_exact(s, frame_len)
    if body[:4] != b"RNR1":
        raise RuntimeError(f"RNQ1 回應 magic 錯誤: {body[:4]!r}")
    _rid, status, k = struct.unpack("<QBH", body[4:15])
    if status != 0 or k != len(cands):
        raise RuntimeError(f"RNQ1 回應異常: status={status}, k={k}, expected={len(cands)}")
    return list(struct.unpack(f"<{k}f", body[15 : 15 + 4 * k]))


def query_rnp1(
    sock_path: str,
    prefix: str,
    left_ctx: str,
    right_ctx: str,
    req_id: int = 1,
    timeout_ms: int = 2000,
) -> tuple[str, dict[str, float]]:
    pb = prefix.encode("utf-8")
    lb = left_ctx.encode("utf-8")
    rb = right_ctx.encode("utf-8")
    payload = bytearray(b"RNP1")
    payload += struct.pack("<QHHHH", req_id, timeout_ms, len(pb), len(lb), len(rb))
    payload += pb + lb + rb
    framed = struct.pack("<I", len(payload)) + payload
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as s:
        s.settimeout(max(2.0, timeout_ms / 1000.0 + 1.0))
        s.connect(sock_path)
        s.sendall(framed)
        frame_len = struct.unpack("<I", recv_exact(s, 4))[0]
        body = recv_exact(s, frame_len)
    if body[:4] != b"RNP2":
        raise RuntimeError(f"RNP1 回應 magic 錯誤: {body[:4]!r}")
    _rid, status, top_pos = struct.unpack("<QBB", body[4:14])
    if status != 0:
        raise RuntimeError(f"RNP1 回應異常: status={status}")
    probs = struct.unpack("<6f", body[14:38])
    return POS_NAMES[top_pos], {POS_NAMES[i]: round(float(probs[i]), 4) for i in range(6)}


def sample_unseen_sentences(
    corpus_path: Path,
    prior_sampled_path: Path,
    eval_hashes: set[str],
    simplified_chars: frozenset[str],
    out_txt: Path,
    target_count: int,
    seed: int,
) -> dict[str, int]:
    rng = random.Random(seed)
    seen: set[str] = set()
    if prior_sampled_path.is_file():
        with prior_sampled_path.open("r", encoding="utf-8") as f:
            for line in f:
                s = line.strip()
                if s:
                    seen.add(sha256_text(s))

    reservoir: list[str] = []
    scanned = 0
    eligible = 0
    skipped_eval = 0
    skipped_prior = 0
    skipped_wenyan = 0

    with corpus_path.open("r", encoding="utf-8", errors="ignore") as f:
        for raw in f:
            s = raw.strip()
            scanned += 1
            if not CJK_RE.match(s):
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
            if wenyan_cnt >= 2 and wenyan_cnt >= modern_cnt:
                skipped_wenyan += 1
                continue
            if len(s) >= 6 and modern_cnt == 0:
                continue
            eligible += 1
            if len(reservoir) < target_count:
                reservoir.append(s)
            else:
                j = rng.randrange(eligible)
                if j < target_count:
                    reservoir[j] = s
            # 掃描足夠候選即早停以節省 I/O 時間
            if eligible >= max(target_count * 25, 250_000):
                break

    # 最終零洩漏斷言
    overlap = sum(1 for s in reservoir if sha256_text(s) in eval_hashes)
    assert overlap == 0, f"FATAL: sampled sentences overlap eval_hashes.txt ({overlap})"

    out_txt.parent.mkdir(parents=True, exist_ok=True)
    with out_txt.open("w", encoding="utf-8") as f:
        for s in reservoir:
            f.write(s + "\n")

    return {
        "scanned": scanned,
        "eligible_before_stop": eligible,
        "skipped_eval": skipped_eval,
        "skipped_prior_v2": skipped_prior,
        "skipped_wenyan": skipped_wenyan,
        "written": len(reservoir),
        "eval_overlap": overlap,
    }


def classify_diff(gold: str, pred: str) -> tuple[str, list[tuple[str, str]]]:
    if len(gold) != len(pred):
        return "other_diff", []
    pairs = [(g, p) for g, p in zip(gold, pred) if g != p]
    if not pairs:
        return "exact", []
    if any(g in PRONOUN_CHARS or p in PRONOUN_CHARS for g, p in pairs):
        return "pronoun_coref", pairs
    if any(g in FUNC_PIVOT_CHARS or p in FUNC_PIVOT_CHARS for g, p in pairs):
        return "func_word_bifurcation", pairs
    if len(pairs) <= 2:
        return "content_homophone", pairs
    return "other_diff", pairs


def run_audit_1(
    args: argparse.Namespace,
    out_dir: Path,
    eval_hashes: set[str],
    simplified_chars: frozenset[str],
) -> dict[str, Any]:
    sampled_txt = out_dir / "sampled_unseen.txt"
    nbest_jsonl = out_dir / "nbest_raw.jsonl"
    residual_jsonl = out_dir / "glms_v2_residual_hard.jsonl"

    t0 = time.time()
    print(f"[Audit 1] 抽樣 {args.sample_count} 句未見現代繁中句...", flush=True)
    sampling_stats = sample_unseen_sentences(
        corpus_path=args.corpus_txt,
        prior_sampled_path=args.prior_sampled,
        eval_hashes=eval_hashes,
        simplified_chars=simplified_chars,
        out_txt=sampled_txt,
        target_count=args.sample_count,
        seed=args.seed,
    )
    print(f"[Audit 1] 抽樣完成: {sampling_stats}", flush=True)

    print(f"[Audit 1] 呼叫 ruhi_eval --dump-train-nbest...", flush=True)
    cmd = [
        str(args.ruhi_eval),
        "--dump-train-nbest",
        str(sampled_txt),
        str(nbest_jsonl),
        "--max-sents",
        str(args.sample_count),
    ]
    proc = subprocess.run(cmd, capture_output=True, text=True, check=True)
    dump_meta = proc.stdout.strip()

    total_nbest = 0
    viterbi_hard = 0
    close_margin = 0
    candidates_for_gpu: list[dict[str, Any]] = []
    with nbest_jsonl.open("r", encoding="utf-8") as f:
        for line in f:
            row = json.loads(line)
            cands = row.get("cands") or []
            gold_idx = int(row.get("gold_idx", -1))
            if len(cands) < 2 or not (0 <= gold_idx < len(cands)):
                continue
            total_nbest += 1
            margin = float(cands[0][1]) - float(cands[gold_idx][1])
            if gold_idx != 0:
                viterbi_hard += 1
                candidates_for_gpu.append(row)
            elif margin <= 8.0:
                close_margin += 1
                candidates_for_gpu.append(row)

    # 優先評估所有 Viterbi 答錯題，不足再補 close-margin
    candidates_for_gpu.sort(key=lambda r: (0 if int(r["gold_idx"]) != 0 else 1))
    gpu_slice = candidates_for_gpu[: args.max_gpu_audit]
    print(
        f"[Audit 1] N-Best={total_nbest}, viterbi_hard={viterbi_hard}, close_margin={close_margin}; "
        f"送本機 GPU ruhi_reranker 複評 {len(gpu_slice)} 筆...",
        flush=True,
    )

    cat_counts: Counter[str] = Counter()
    pair_counts: Counter[str] = Counter()
    residual_rows: list[dict[str, Any]] = []
    viterbi_errs_in_slice = 0
    fused_errs_in_slice = 0
    pure_errs_in_slice = 0
    fused_fixed = 0
    fused_broken = 0

    req_id = 100
    for row in gpu_slice:
        cands = row["cands"]
        gold_idx = int(row["gold_idx"])
        gold_text = str(cands[gold_idx][0])
        if sha256_text(gold_text) in eval_hashes:
            raise AssertionError("FATAL: eval_hashes leakage inside nbest_raw.jsonl")
        texts = [str(c[0]) for c in cands]
        base_scores = [float(c[1]) for c in cands]
        req_id += 1
        nl_scores = query_rnq1(args.socket, "", texts, req_id=req_id)

        pure_winner = max(range(len(texts)), key=lambda i: nl_scores[i])
        fused_scores = [b + args.neural_lambda * n for b, n in zip(base_scores, nl_scores)]
        fused_winner = max(range(len(texts)), key=lambda i: fused_scores[i])

        if gold_idx != 0:
            viterbi_errs_in_slice += 1
        if pure_winner != gold_idx:
            pure_errs_in_slice += 1
        if fused_winner != gold_idx:
            fused_errs_in_slice += 1
            if gold_idx == 0:
                fused_broken += 1
            pred_text = texts[fused_winner]
            cat, pairs = classify_diff(gold_text, pred_text)
            cat_counts[cat] += 1
            for g_ch, p_ch in pairs:
                pair_counts[f"{g_ch}->{p_ch}"] += 1
            residual_rows.append(
                {
                    "category": cat,
                    "gold": gold_text,
                    "pred": pred_text,
                    "gold_idx": gold_idx,
                    "fused_winner_idx": fused_winner,
                    "cands": cands,
                    "neural_scores": [round(x, 4) for x in nl_scores],
                }
            )
        elif gold_idx != 0:
            fused_fixed += 1

    # 最終零洩漏斷言並寫出殘差難題
    residual_overlap = sum(
        1 for r in residual_rows if sha256_text(r["gold"]) in eval_hashes
    )
    assert residual_overlap == 0, f"FATAL: residual overlap {residual_overlap}"
    with residual_jsonl.open("w", encoding="utf-8") as f:
        for r in residual_rows:
            f.write(json.dumps(r, ensure_ascii=False) + "\n")

    elapsed = round(time.time() - t0, 2)
    return {
        "elapsed_sec": elapsed,
        "sampling": sampling_stats,
        "dump_meta": dump_meta[:500],
        "nbest_total": total_nbest,
        "viterbi_hard_total": viterbi_hard,
        "close_margin_total": close_margin,
        "gpu_audited_count": len(gpu_slice),
        "viterbi_errs_in_slice": viterbi_errs_in_slice,
        "fused_errs_in_slice": fused_errs_in_slice,
        "pure_neural_errs_in_slice": pure_errs_in_slice,
        "fused_fixed_vs_viterbi": fused_fixed,
        "fused_broken_vs_viterbi": fused_broken,
        "residual_taxonomy": dict(cat_counts),
        "top_20_confusions": pair_counts.most_common(20),
        "residual_jsonl": str(residual_jsonl),
        "eval_overlap": residual_overlap,
    }


def run_audit_2(sock_path: str, probe_suite_path: Path) -> dict[str, Any]:
    suite = json.loads(probe_suite_path.read_text(encoding="utf-8"))
    base_cases = suite.get("cross_sentence_pronoun_cases", [])

    base_pass = 0
    base_failures: list[dict[str, Any]] = []
    req_id = 50_000
    for c in base_cases:
        req_id += 1
        cands = [c["good"], c["bad"]]
        scores = query_rnq1(sock_path, c["prefix"], cands, req_id=req_id)
        ok = scores[0] > scores[1]
        if ok:
            base_pass += 1
        else:
            base_failures.append(
                {
                    "id": c["id"],
                    "prefix": c["prefix"],
                    "good": c["good"],
                    "bad": c["bad"],
                    "good_score": round(scores[0], 4),
                    "bad_score": round(scores[1], 4),
                    "margin": round(scores[0] - scores[1], 4),
                }
            )

    short_pass = 0
    short_details: list[dict[str, Any]] = []
    for c in SHORT_CROSS_PRONOUN_CASES:
        req_id += 1
        cands = [c["good"]] + list(c["bad"])
        scores = query_rnq1(sock_path, c["prefix"], cands, req_id=req_id)
        best_bad = max(scores[1:])
        ok = scores[0] > best_bad
        if ok:
            short_pass += 1
        short_details.append(
            {
                "id": c["id"],
                "tag": c["tag"],
                "passed": ok,
                "prefix": c["prefix"],
                "scores": {t: round(sc, 4) for t, sc in zip(cands, scores)},
                "margin": round(scores[0] - best_bad, 4),
            }
        )

    return {
        "bisem_probe_cross_pronoun": {
            "passed": base_pass,
            "total": len(base_cases),
            "acc_pct": round(100.0 * base_pass / max(1, len(base_cases)), 2),
            "failures": base_failures,
        },
        "v3_short_clause_pronoun": {
            "passed": short_pass,
            "total": len(SHORT_CROSS_PRONOUN_CASES),
            "acc_pct": round(100.0 * short_pass / max(1, len(SHORT_CROSS_PRONOUN_CASES)), 2),
            "details": short_details,
        },
    }


def run_audit_3(sock_path: str, out_dir: Path) -> dict[str, Any]:
    req_id = 80_000
    passed = 0
    details: list[dict[str, Any]] = []
    for c in BILINGUAL_SPAN_CASES:
        req_id += 1
        top_pos, probs = query_rnp1(sock_path, "", c["left"], c["right"], req_id=req_id)
        noun_prob = round(probs["NOUN_INANIM"] + probs["NOUN_HUMAN"], 4)
        pred_label = "entity" if top_pos in ("NOUN_INANIM", "NOUN_HUMAN") else "non_entity"
        ok = pred_label == c["label"]
        if ok:
            passed += 1
        details.append(
            {
                "id": c["id"],
                "label": c["label"],
                "left": c["left"],
                "right": c["right"],
                "top_pos": top_pos,
                "entity_prob": noun_prob,
                "probs": probs,
                "passed": ok,
            }
        )

    probe_out = out_dir / "bilingual_span_probe_v3.json"
    probe_out.write_text(
        json.dumps(
            {
                "schema_version": "1.0.0",
                "description": "Zero-list bilingual homocode [SPAN] diagnostic probe suite for BiSem-70M v3",
                "cases": BILINGUAL_SPAN_CASES,
            },
            ensure_ascii=False,
            indent=2,
        ),
        encoding="utf-8",
    )
    return {
        "passed": passed,
        "total": len(BILINGUAL_SPAN_CASES),
        "acc_pct": round(100.0 * passed / max(1, len(BILINGUAL_SPAN_CASES)), 2),
        "failures": [d for d in details if not d["passed"]],
        "details": details,
        "suite_path": str(probe_out),
    }


def main() -> int:
    ap = argparse.ArgumentParser(description="RuhI GLMs v3 Phase A: AC diff & diagnostic probes")
    ap.add_argument("--corpus-txt", type=Path, default=DEFAULT_CORPUS)
    ap.add_argument("--eval-hashes", type=Path, default=DEFAULT_EVAL_HASHES)
    ap.add_argument("--simplified", type=Path, default=DEFAULT_SIMPLIFIED)
    ap.add_argument("--prior-sampled", type=Path, default=DEFAULT_PRIOR_SAMPLED)
    ap.add_argument("--ruhi-eval", type=Path, default=DEFAULT_RUHI_EVAL)
    ap.add_argument("--probe-suite", type=Path, default=DEFAULT_PROBE_SUITE)
    ap.add_argument("--socket", type=str, default=DEFAULT_SOCKET)
    ap.add_argument("--out-dir", type=Path, default=DEFAULT_OUT_DIR)
    ap.add_argument("--sample-count", type=int, default=30000)
    ap.add_argument("--max-gpu-audit", type=int, default=3000)
    ap.add_argument("--neural-lambda", type=float, default=4.5)
    ap.add_argument("--seed", type=int, default=20261220)
    args = ap.parse_args()

    args.out_dir.mkdir(parents=True, exist_ok=True)
    eval_hashes = load_eval_hashes(args.eval_hashes)
    simplified_chars = load_simplified_chars(args.simplified)
    print(f"已載入 eval_hashes={len(eval_hashes)} 筆，simplified_chars={len(simplified_chars)} 字", flush=True)

    audit1 = run_audit_1(args, args.out_dir, eval_hashes, simplified_chars)
    audit2 = run_audit_2(args.socket, args.probe_suite)
    audit3 = run_audit_3(args.socket, args.out_dir)

    report = {
        "schema_version": "1.0.0",
        "phase": "GLMs v3 Phase A",
        "socket": args.socket,
        "neural_lambda": args.neural_lambda,
        "eval_hashes_loaded": len(eval_hashes),
        "eval_overlap": int(audit1["eval_overlap"]),
        "audit1_residual_ac_diff": audit1,
        "audit2_cross_pronoun_probes": audit2,
        "audit3_bilingual_span_probe": audit3,
    }
    report_path = args.out_dir / "phase_a_report.json"
    report_path.write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")

    print("\n=== GLMs v3 Phase A 體檢摘要 ===", flush=True)
    print(
        f"Audit 1 (AC diff): sampled={audit1['sampling']['written']} "
        f"nbest={audit1['nbest_total']} gpu_audited={audit1['gpu_audited_count']} "
        f"viterbi_err={audit1['viterbi_errs_in_slice']} -> fused_err={audit1['fused_errs_in_slice']} "
        f"(fixed={audit1['fused_fixed_vs_viterbi']}, broken={audit1['fused_broken_vs_viterbi']}) "
        f"taxonomy={audit1['residual_taxonomy']}",
        flush=True,
    )
    print(f"Top 10 殘差混淆: {audit1['top_20_confusions'][:10]}", flush=True)
    print(
        f"Audit 2a (bisem_probe cross_pronoun): "
        f"{audit2['bisem_probe_cross_pronoun']['passed']}/{audit2['bisem_probe_cross_pronoun']['total']} "
        f"({audit2['bisem_probe_cross_pronoun']['acc_pct']}%)",
        flush=True,
    )
    print(
        f"Audit 2b (v3 short 2–3 syl pronoun): "
        f"{audit2['v3_short_clause_pronoun']['passed']}/{audit2['v3_short_clause_pronoun']['total']} "
        f"({audit2['v3_short_clause_pronoun']['acc_pct']}%)",
        flush=True,
    )
    print(
        f"Audit 3 (zero-list bilingual [SPAN]): "
        f"{audit3['passed']}/{audit3['total']} ({audit3['acc_pct']}%)",
        flush=True,
    )
    print(f"eval_overlap={report['eval_overlap']} | report={report_path}", flush=True)
    return 0


if __name__ == "__main__":
    sys.exit(main())
