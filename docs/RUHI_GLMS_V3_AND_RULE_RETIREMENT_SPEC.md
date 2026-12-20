# 如喜（RuhI）GLMs v3（`BiSem-70M v3`）強化與規則瘦身正式規格

> **狀態**：Phase A 啟動中（2026-12-20）  
> **核心理念**：讓演算法與規則層回歸「高確定性、高度結構化」的輕薄骨架；把窮舉不完的活語境、跨句短代詞共指與中歐同碼判斷交還給經對比式 Hard-Negative 驗證的專屬雙向語意分析師 **`RuhI-BiSem-70M v3`**。

---

## 一、現行 `GLMs v2` 基準與現場體檢診斷

### 1.1 已部署模型與 `dev.tsv` 基準（`44,855` 字／`3,640` 句）

| 項目 | 模型／路徑 | 體積 | `dev.tsv` 基準 | 備註 |
|:---|:---|---:|:---|:---|
| 純 Viterbi（無神經） | Rust 核心（含現行 `constructions.rs`） | — | CER `3.08%`（`1,383` 錯字、`76.51%` 句準） | 2026-12-20 `ruhi_eval --set dev --gate` 實測 |
| Deep-XL L2R + R2L | `rlnm_zh_tw.bin` + `rlnm_zh_tw_r2l.bin` | `101 MB × 2` | CER `1.6877%`（`757` 錯字、`86.24%` 句準） | `lambda=5.0`、`bisem_weight=0.0`（`ensemble_audit.json`） |
| `BiSem-70M v2`（Q8_0） | [`bisem_zh_tw.glmb`](file:///home/yuktesha/ATGprjs/ruhi/ruhi_lexicon/data/bisem_zh_tw.glmb) | `71 MB` | 單獨最佳 CER `2.713%`（`1,217` 錯字、`best_lam=0.25`） | `vocab=7,208`（`[SPAN]=7200`, `[MASK]=7201`） |
| `BiSem-70M v2` 探針 | `stage3_quant_audit.json`（Q8_0） | — | `construction_acc 84.38%` / `cross_pronoun_with_prefix 80.0%` / `oov_probe 11/11 (100%)` | `Q4_K` vs `FP32` `lam1_cer_diff = 0.018%` |

### 1.2 三大結構性瓶頸（規則越寫越厚、互相打架的根源）

1. **視野被引擎封鎖**：
   - [`viterbi.rs`](file:///home/yuktesha/ATGprjs/ruhi/ruhi-core/src/router/viterbi.rs#L671-L676) 遇中英混打網格（`dag_has_bilingual`）或 `< 4` 音節短子句會直接跳過神經側車；[`session.rs`](file:///home/yuktesha/ATGprjs/ruhi/ruhi-session/src/session.rs) 同碼仲裁亦未呼叫 `BiSem-70M`。
2. **話語權過低**：
   - [`ruhi_reranker.rs`](file:///home/yuktesha/ATGprjs/ruhi/ruhi-core/src/bin/ruhi_reranker.rs#L1478) 目前給全雙向 `BiSem-70M` 的融合權重僅 **`0.06`**，絕大多數分數仍由舊單向 Deep-XL 與 `20,590` 行 [`constructions.rs`](file:///home/yuktesha/ATGprjs/ruhi/ruhi-core/src/router/constructions.rs) 主導。
3. **尚未吃過「殘差反例 × 中歐同碼 × 短跨句代詞」專屬微調**：
   - 現場對本機 RTX 5070 Ti `ruhi_reranker` 進行 `ProbeSlotPos`（`RNP1`）與 `RNQ1` 實測，證實 `BiSem-70M v2` **不是猴子模型**，但存在兩個明確可修補的弱點：
     - **已具備的泛化能力**：
       - `一個歐洲菜市場男性名 [SPAN] 這個字裡` → **`NOUN_HUMAN`（`98.7%`）**
       - `住隔壁的 [SPAN] 講話很幽默`（清單完全未寫）→ **`NOUN_HUMAN`（`94.2%`）**
       - `這個字裡有 [SPAN] 沒有B` → **`ADV_FUNC`（`85.4%`）**，排除人名
       - `有個印度男孩叫做A沒，` → `他很喜歡一個台灣小女孩`（`-24.47`）> `她…`（`-25.13`）
     - **明確缺口 ①（句末同位語盲區）**：
       - `這個小女孩也很喜歡這個印度男孩 [SPAN] 。` → `ADV_FUNC`（`99.7%`），誤把句末人名同位語當成句尾語氣詞。
     - **明確缺口 ②（2–3 音節短跨句主賓切換）**：
       - 前文 `有個印度男孩叫做A沒，他很喜歡一個台灣小女孩，` → `她叫做`（`-12.91`）輸給 `他叫做`（`-12.11`）。

---

## 二、四階段升級與規則瘦身架構

### Phase A — `A → B → C → AC diff` 閉環體檢與反例採集（本階段）
- 以 [`scripts/audit_glms_v3_ac_diff.py`](file:///home/yuktesha/ATGprjs/ruhi/scripts/audit_glms_v3_ac_diff.py) 在與 `eval_hashes.txt` 及 `sampled_700k_v2.txt` 零重疊之現代台灣繁中語料上執行：
  1. **Audit 1（殘差 AC diff）**：透過 `ruhi_eval --dump-train-nbest` 產出 `A → B → N-Best C`，再送本機 GPU `ruhi_reranker`（`RNQ1`）篩出 **`GLMs v2` 仍答錯的殘差難題**，自動分類（`pronoun_coref`、`func_word_bifurcation`、`content_homophone`、`other_diff`）並匯出 `glms_v2_residual_hard.jsonl`。
  2. **Audit 2（跨子句／2–3 音節短代詞診斷）**：涵蓋 `bisem_probe_suite.json` 全數 `20` 題 `cross_sentence_pronoun_cases` ＋ `12` 題主賓切換與 2–3 音節短句探針。
  3. **Audit 3（零清單中歐同碼 `[SPAN]` 診斷）**：`20` 題未見活語境與反向中文切分對照（`12` 正＋`8` 負），驗證 `ProbeSlotPos`（`RNP1`）分離能力。

### Phase B — `BiSem-70M v3` Stage 3.5 對比強化訓練
- 以 [`build_bisem_dataset.py`](file:///home/yuktesha/ATGprjs/ruhi/scripts/build_bisem_dataset.py) 與 [`train_bisem_mbr.py`](file:///home/yuktesha/ATGprjs/ruhi/scripts/train_bisem_mbr.py) 為基礎，於本機 RTX 5070 Ti 或 Google Colab GPU 訓練（純自研，零外部中國 LLM）：
  1. **中歐同碼 `[SPAN]` 對比樣本**：強化 `SpanPOS` 與 `Critic` 雙頭對句中／句末專名同位語 vs. 單字母＋中文結構的判別邊界。
  2. **2–3 音節跨子句主賓切換代詞強化**：擴充 `L_pronoun` 涵蓋 `她叫做`、`牠叫`、`他來了`、`別理他` 等短跨句。
  3. **殘差 AC diff Listwise-MBR ＋ 凍結 Stage 2 老師 KL 錨定**：專攻真實打錯語境並鎖住通用構式知識，防止遺忘或退化。
- 透過 [`audit_bisem_ensemble.py`](file:///home/yuktesha/ATGprjs/ruhi/scripts/audit_bisem_ensemble.py) 重新標定融合權重，匯出 `GLMB0001`（`Q8_0` 桌機主力＋`Q4_K` 輕量版）。

### Phase C — 引擎解除盲區，由 `BiSem-70M v3` 實質接管語境
1. **中歐同碼仲裁神經化**：[`session.rs`](file:///home/yuktesha/ATGprjs/ruhi/ruhi-session/src/session.rs) 遇合法音位切分（`Amad` ⇄ `A沒`）優先呼叫 `BiSem-70M v3` 雙向仲裁（無 GPU／離線輕量模式優雅退回極簡兜底）。
2. **解除混打與短跨句神經封鎖**：[`viterbi.rs`](file:///home/yuktesha/ATGprjs/ruhi/ruhi-core/src/router/viterbi.rs) 將混打句之歐文詞元映射為 `[SPAN]` 送入 `BiSem-70M v3`，並對標點前文＋2–3 音節代詞短句開放神經重排。

### Phase D — 消融驅動之規則退休（三波瘦身）
嚴格恪守「**先關掉驗證通過、再刪除程式碼**」：
1. **第一波**：退休 [`homocode_lattice.rs`](file:///home/yuktesha/ATGprjs/ruhi/ruhi-core/src/router/homocode_lattice.rs#L1697-L1730) 60+ 個手寫命名／稱謂／右側名詞清單（僅保留音位結構濾網與離線保底）。
2. **第二波**：精簡 [`discourse_reranker.rs`](file:///home/yuktesha/ATGprjs/ruhi/ruhi-core/src/router/discourse_reranker.rs) 窮舉式名詞／謂語詞表，僅保留結構性代數骨架（B 原則雙代詞互換、量詞動物錨定）。
3. **第三波**：對 [`constructions.rs`](file:///home/yuktesha/ATGprjs/ruhi/ruhi-core/src/router/constructions.rs)（`20,590` 行）缺乏構式結構之補丁規則執行批次消融掃描——凡關閉後在 `BiSem-70M v3` 下 `dev.tsv` CER 不退化且單測全過者，整組乾淨移除。

---

## 三、防「猴子模型」五道強制驗收閘門

任一閘門未達標，絕不替換線上模型：

1. **嚴格零洩漏**：訓練與挖礦資料對 `eval_hashes.txt` 之 SHA-256 重疊數嚴格為 **`0`**（嚴禁讀寫 `test.tsv` 與 `typing_tw.tsv`）。
2. **`dev.tsv` 實質突破**：融合 `dev.tsv` CER 優於 v2 基準（目標 **`<= 1.65%`**），且 `broken_count == 0`。
3. **跨句／短句代詞探針**：`bisem_probe_suite.json` ＋ v3 短跨句代詞擴充集通過率 **`>= 95%`**。
4. **中歐同碼「無清單」盲測**：關閉手寫稱謂清單後，於未見活語境與反向中文對照組達 **`>= 95%`**。
5. **量化與延遲紅線**：`Q4_K` vs `FP32` 損耗 **`< 0.05%`**，GPU 單次評分 **`p95 < 8 ms`**、CPU **`p95 < 25 ms`**。
