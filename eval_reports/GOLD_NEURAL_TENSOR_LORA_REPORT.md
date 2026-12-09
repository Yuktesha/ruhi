# 如喜（RuhI）GOLD 神經低秩張量因子與 SVD 階層拆解實證報告

- **實驗日期**：2026-12-08
- **訓練硬體**：NVIDIA GeForce RTX 5070 Ti（16 GB VRAM，PyTorch 2.8.0+cu128）
- **固定基底**：[`rlnm_zh_tw.bin`](file:///C:/ATGprjs/ruhi/ruhi_lexicon/data/rlnm_zh_tw.bin)（L2R，22,847,208 B）與 [`rlnm_zh_tw_r2l.bin`](file:///C:/ATGprjs/ruhi/ruhi_lexicon/data/rlnm_zh_tw_r2l.bin)（R2L，22,847,208 B）
- **盲測隔離承諾**：所有切分與訓練均嚴格自 [`train_nbest_hard_c9.jsonl`](file:///C:/ATGprjs/ruhi/eval_reports/local/c9_mbr_work/train_nbest_hard_c9.jsonl)（204,375 句）執行，並與 `dev.tsv`、`test.tsv`、`typing_tw.tsv` 完成精確字句排重（`eval_overlap_removed = 0`）；本報告僅於 `dev.tsv`（3,640 句 / 44,855 字）進行評估，絕不接觸 `test.tsv` 與 `typing_tw.tsv`。

---

## 1. 訓練與階層 SVD 拆解設計

依據階層張量分解理論，於凍結之 `rlnm_zh_tw.bin` 主幹 $W_0$ 上，針對第 2、3、4、5 層的 `wq`、`wv`、`wo`、`w_down` 共 16 個投影矩陣，分別為三個詞彙切分語境訓練低秩 LoRA 因子（`rank = 8`, `lora_alpha = 16.0`, 每領域可訓練參數 **158,464** 個），隨後計算均值語言核心 $\Delta W_{\text{core}}$ 與截斷 SVD 殘差因子：

$$\Delta W_d \approx \Delta W_{\text{core}} + U_d S_d V_d^\top, \quad d \in \{\text{tech\_doc}, \text{civic\_public}, \text{literary\_narrative}\}$$

### 1.1 語料切分與內部驗證表現（RTX 5070 Ti 實測）

| 領域因子 | 訓練句數 | 內部驗證句數 | 初始 Val CER | 最佳 Val CER | 內部驗證句準確率 | Val KL | 耗時 |
|---|---:|---:|---:|---:|---:|---:|---:|
| `tech_doc` | 10,252 | 539 | 0.720% | **0.691%** (48) | 0.9147 ➔ **0.9184** | 0.0156 | 68.5 s |
| `civic_public` | 11,400 | 600 | 0.608% | **0.582%** (45) | 0.9267 ➔ **0.9317** | 0.0259 | 79.7 s |
| `literary_narrative` | 7,597 | 399 | 1.138% | **1.097%** (54) | 0.8822 ➔ **0.8847** | 0.0188 | 54.5 s |

> 含 R2L 合作模型預計算（347,079 條序列，27.5 秒）與 SVD 匯出，整體實訓總耗時 **249.49 秒**。

### 1.2 SVD 拆解幾何與儲存體積實測

- **能量分布比例**：共用語言核心（`Core`）佔總能量 **32.14%**；領域正交殘差佔 **67.86%**。
- **SVD 重建相對 Frobenius 誤差（`rank = 8`）**：
  - 核心均值（`rank = 8`）：`0.5158`
  - `tech_doc` 總重建誤差（Core + Residual, `rank = 8` vs `rank = 4`）：`0.2717` vs `0.5137`
  - `civic_public` 總重建誤差（`rank = 8` vs `rank = 4`）：`0.3035` vs `0.5209`
  - `literary_narrative` 總重建誤差（`rank = 8` vs `rank = 4`）：`0.3596` vs `0.5916`
- **跨領域拆解干擾度**：卸載任一領域因子後對其餘領域推論分數漂移為 **`0.0`**。
- **儲存體積壓縮比**：可拆解四因子二進位包 [`rlnm_zh_tw_neural_factors.rlna`](file:///C:/ATGprjs/ruhi/ruhi_lexicon/data/gold_lm/rlnm_zh_tw_neural_factors.rlna)（`RLNA0001` 格式，含 FNV-64 校驗 `0xabf631e0ea3c77cb`）總大小僅 **2,538,677 B（2.42 MB）**；相較於儲存 3 份完整領域折疊模型（$3 \times 21.79\text{ MB} = 65.37\text{ MB}$），達成 **27.0 倍儲存縮減**，新增一個領域因子僅需約 **0.61 MB**。

---

## 2. 真實 `dev.tsv`（3,640 句）雙向神經重排評測

透過原生 Rust Release [`ruhi_eval.exe`](file:///C:/ATGprjs/ruhi/ruhi-core/src/bin/ruhi_eval.rs)（`--set dev --neural-lambda 6.0`，搭配固定 R2L 模型）實測結果如下：

| 模型設定 | 總字元錯誤數 | 整體 CER | 整句完全命中 | 句準確率 | `tech_doc` | `civic_public` | `literary_narrative` | `moe_idiom` | `daily_dialogue` | p50 延遲 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| **Baseline (`rlnm_zh_tw.bin`)** | 824 | 1.84% | 3,106 | 85.33% | 3.63% (277) | 1.27% (129) | 1.95% (159) | 1.14% (112) | **1.62% (147)** | 77.08 ms |
| **`LangCore` ($W_0 + \Delta W_{\text{core}}$)** | **820** | **1.83%** | **3,110** | **85.44%** | **3.56% (272)** | **1.26% (128)** | 1.94% (158) | 1.13% (111) | 1.66% (151) | 82.24 ms |
| **`Tech` ($W_0 + \text{Core} + \Delta W_{\text{tech}}$)** | 821 | 1.83% | 3,105 | 85.30% | 3.61% (276) | 1.26% (128) | 1.93% (157) | 1.14% (112) | 1.63% (148) | 79.31 ms |
| **`Civic` ($W_0 + \text{Core} + \Delta W_{\text{civic}}$)** | 831 | 1.85% | 3,105 | 85.30% | 3.68% (281) | 1.29% (131) | 1.97% (160) | **1.12% (110)** | 1.64% (149) | 77.17 ms |
| **`Literary` ($W_0 + \text{Core} + \Delta W_{\text{lit}}$)** | 839 | 1.87% | 3,102 | 85.22% | 3.70% (283) | 1.26% (128) | **1.92% (156)** | 1.18% (116) | 1.71% (156) | 78.93 ms |
| **無監督 Auto-Router（僅依 Base 預測句分流）** | 826 | 1.84% | 3,104 | 85.27% | 3.57% (273) | 1.27% (129) | 1.94% (158) | 1.15% (113) | 1.68% (153) | — |

### 2.1 McNemar 配對統計檢定（對照 Baseline `824 errs / 3,106 exact`）

- **`LangCore` vs Baseline**：修復 **13** 句、退步 **9** 句（淨增 **+4** 句，總錯字 **-4**），McNemar $\chi^2 = 0.4091$，雙尾精確 $p = 0.5235$（4/5 分類錯字微幅下降）。
- **`Tech` vs Baseline**：+12 / -13，$\chi^2 = 0.0000, p = 1.0000$。
- **`Civic` vs Baseline**：+18 / -19，$\chi^2 = 0.0000, p = 1.0000$。
- **`Literary` vs Baseline**：+9 / -13，$\chi^2 = 0.4091, p = 0.5235$（文學領域本體降至 `156` 錯字為全體最低，但全域掛載時使跨領域 `tech_doc` 增至 `283`、`daily_dialogue` 增至 `156`）。
- **無監督 Auto-Router vs Baseline**：將 `3,640` 句自動分流為 `core=2,608`、`civic=514`、`lit=322`、`tech=196`；整體表現 `+12 / -14`（$\chi^2 = 0.0385, p = 0.8450$），與基準持平；其中 `tech_doc` 由 `277` 降至 `273`、`literary_narrative` 由 `159` 降至 `158`，整體差異不具統計顯著性。

---

## 3. 誠實技術分析與階段結論

1. **已證實有效的架構能力**：
   - 純 Rust 原生 `RLNA0001` 格式（實作於 [`rlnm.rs`](file:///C:/ATGprjs/ruhi/ruhi-core/src/router/rlnm.rs)）已打通自 PyTorch CUDA LoRA 訓練 ➔ 階層 SVD 拆解 ➔ `2.42 MB` 可熱插拔二進位因子包 ➔ 純 Rust FNV-64 校驗與無鎖殘差運算的完整工程管線，體積壓縮達 **27 倍**。
   - **SVD 均值語言核心（`LangCore`）產生溫和正則化效果**，在未增加模型層數的前提下於 `dev.tsv` 同步降低 4 個領域（`tech_doc`、`civic_public`、`literary_narrative`、`moe_idiom_context`）的錯字數（整體 `824 ➔ 820`）。
   - 實驗亦正面印證：**領域因子不可長期全域強制開啟**——例如 `Literary` 雖將文學錯誤降至全場最低 `156`，卻會傷害非文學類句子（`824 ➔ 839`），必須依語境動態掛載／卸載。
2. **為何本次神經 LoRA 在 `dev.tsv` 上尚未呈現大跨度統計顯著提升**：
   - `rlnm_zh_tw.bin` 本體已是經過 204,375 句全參數雙向 MBR 精調的 `C9` 權重，本次 LoRA 僅自同一來源語料 pool 依關鍵字切出 8k–12k 句進行增量微調，資訊增益空間本來有限；
   - `svd_rank = 8` 下對 $\Delta W_d - \Delta W_{\text{core}}$ 的截斷約略損失 27%–36% 的 Frobenius 殘差能量，若未來採用額外**域外專科語料**（如醫療、法律、最新工程名詞，嚴格排重評估集）並提高 SVD 重建秩數（如 `rank = 16` 或雙向 L2R+R2L 協同 LoRA），領域神經因子方能發揮明顯跨度差異。
   - 相較之下，基於 `GOLD` 編譯的符號語意層（`zh_en_tech.glm.tsv` + `GoldAutoRouter`，已於 [`GOLD_TENSOR_LM_AND_AUTOROUTER_REPORT.md`](file:///C:/ATGprjs/ruhi/eval_reports/GOLD_TENSOR_LM_AND_AUTOROUTER_REPORT.md) 實測使純離線 `dev.tsv` 總錯字 `-172`、核心科技類 `-128` 錯字），現階段更具直接、穩定的實用增益，並可作為神經重排逾時時的即時後備。

## 4. 關鍵產出索引

- 訓練與拆解管線：[train_gold_neural_tensor_factors.py](file:///C:/ATGprjs/ruhi/scripts/train_gold_neural_tensor_factors.py)
- 拆解摘要數據：[decomposition_summary.json](file:///C:/ATGprjs/ruhi/eval_reports/local/gold_tensor_lora/decomposition_summary.json)
- 原生可拆解神經因子包（2.42 MB）：[rlnm_zh_tw_neural_factors.rlna](file:///C:/ATGprjs/ruhi/ruhi_lexicon/data/gold_lm/rlnm_zh_tw_neural_factors.rlna)
- 純 Rust `RLNA0001` 載入與推論核心：[rlnm.rs](file:///C:/ATGprjs/ruhi/ruhi-core/src/router/rlnm.rs)
