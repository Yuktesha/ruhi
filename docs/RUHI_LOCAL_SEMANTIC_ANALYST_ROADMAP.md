# 如喜（RuhI）全自主本地 AI 語意分析師訓練進程（`RuhI-BiSem-70M` / `GLMB0001`）

- **文件狀態**：正式定案（2026-12-17）
- **血統與授權政策**：**100% 純自主離線訓練（Zero Third-Party LLM）**。全程不使用任何中國模型（如 Qwen）或外部雲端 LLM 進行蒸餾，亦無需任何第三方模型宣告。
- **語域聚焦原則**：以**現代台灣繁體中文**（日常對話、工程軟體技術、公文新聞、現代散文、成語）為核心，專注於**九大構式語法**、**前後雙向語意消歧**、**跨句代詞指代**與**未知自建詞零樣本詞性推斷**，不為冷僻古文浪費模型容量。
- **硬體與推論路線**：訓練於本機 **NVIDIA RTX 5070 Ti（16 GB VRAM）** 完成；推論延續既有跨平台 `ruhi_reranker` 側車架構（`wgpu` Vulkan/DX12/Metal 有 GPU 用 GPU，無 GPU 自動無感回退純 Rust CPU SIMD），嚴格隔離 `LAYER_B_ABI_EPOCH = 2` COM ABI。

---

## 一、為何從「雙生單向接龍 LM」升級為 `RuhI-BiSem-70M`

前期實驗（`Deep 55M Q4_K` L2R+R2L 於 `dev.tsv` 達 `1.75% / 783 錯字`）驗證了兩項關鍵瓶頸：
1. **單向模型事後分數相加，難以同時夾擊雙側構式**：L2R 看不到右側中心語、R2L 看不到左側介詞或主詞。改用**全雙向 RoPE Transformer Encoder**，每層 Self-Attention 皆同時看見「前文跨句（最多 `128` 字）＋當前句左鄰與右鄰」，單次前向即可完成全句構式融通。
2. **Next-Token Cross-Entropy 缺乏同音語意針對性**：傳統語言模型將大量梯度消耗於預測詞頻流向，而非專注於注音輸入法最核心的「同音候選集內消歧」。本架構將訓練目標聚焦於**同音約束還原**與**同音誤字偵錯**，讓約 **7,000 萬參數**的專精模型發揮比擬數十億通用模型的語法與語意辨識力。

---

## 二、`RuhI-BiSem-70M` 模型與多工架構設計

- **骨幹規模（Full-Capacity，拒絕縮水降階）**：
  - `d_model = 768`、`n_layers = 8`、`n_heads = 12`、`d_ff = 2560`、RoPE（`theta = 10000.0`）、SwiGLU、RMSNorm（`max_seq_len = 256`）
  - 詞表：`7,200` 基礎符號 + `[SPAN]`（ID `7200`）+ `[MASK]`（ID `7201`）+ 保留對齊欄 `<rsv0>..<rsv5>` ＝ `7,208`
  - 骨幹參數約 **`~71.6M`**，雙規格匯出 **`GLMB0001`**：
    - **`Q8_0`（約 `~70 MB`）**：桌機 GPU 主力，近乎無損精準度。
    - **`Q4_K`（約 `~42 MB`）**：輕量 CPU SIMD 與行動裝置選項，減半記憶體頻寬需求。
- **三大輕量輸出頭（合計 `< 2%` 額外參數）**：
  1. **頭 A — 逐字同音語意偵錯頭（Replaced-Homophone Critic）**：對每個位置輸出「此字在構式與前後語境下為真實正確字」的對數機率（單次前向即可重排整份 N-Best）。
  2. **頭 B — 注音約束雙向還原頭（Phoneme-Constrained MLM）**：遮罩目標詞／字時僅於**合法同音候選集**內計算交叉熵損失，最大化構式與前後語意梯度密度。
  3. **頭 C — 構式槽位詞性與語素本體頭（Masked-Span POS & Ontology Head）**：針對 `[SPAN]` 槽位輸出 **6 大粗詞性**（`NOUN_INANIMATE`, `NOUN_HUMAN`, `NOUN_ANIMAL`, `VERB`, `ADJ_STATIVE`, `ADV_FUNC`）與 **10 位元語意角色**（對齊 [`morpheme_ontology.json`](../ruhi_lexicon/data/morpheme_ontology.json)）。

---

## 三、六階段訓練與落地進程

| 階段 | 名稱 | 核心任務與資料規範 | 強制量化驗收門檻 |
|---|---|---|---|
| **Stage 0** | **環境淨化與非盲測探針建立** | 1. 徹底清除暫存外部模型快取。<br>2. 建立本路線圖與非盲測探針測試集 [`bisem_probe_suite.json`](../ruhi_lexicon/eval/bisem_probe_suite.json)（涵蓋九大構式對比組、跨句代詞消歧與未見新詞詞性推理）。 | • 本機零第三方 LLM 檔案殘留<br>• `bisem_probe_suite.json` 與 `eval_hashes.txt` SHA-256 重疊數 = **`0`** |
| **Stage 1** | **自督導三合一資料工廠**（[`build_bisem_dataset.py`](../scripts/build_bisem_dataset.py)） | 1. 從現代繁中語料排除簡體字、高比例文言與 `eval_hashes.txt` 重疊句，以 `block_size=64` 連續分塊保留跨句段落。<br>2. 由 `lexicon_core.tsv` 建立字／多字詞同音陷阱對照表。<br>3. 結合 `morpheme_ontology.json`、現代構詞後綴與高精準構式框自動抽取 `[SPAN]` 弱監督詞性／本體樣本，並依詞形雜湊嚴格留出 **`10%` 全未見新詞**作為零樣本驗證集 `pos_val_oov.npz`。 | • 產出乾淨現代繁中段落樣本<br>• 與 `eval_hashes.txt` 重疊數 = **`0`**<br>• `pos_train` 與 `pos_val_oov` 詞形零重疊且 6 大詞性均衡 |
| **Stage 2** | **全雙向三合一預訓練** | 於 RTX 5070 Ti（BF16 + SDPA）聯合優化 $\mathcal{L} = \mathcal{L}_{\text{PhoneMLM}} + \lambda_1 \mathcal{L}_{\text{Critic}} + \lambda_2 \mathcal{L}_{\text{SpanPOS}}$，動態組裝 `0～3` 句同段落前文與當前句（最長 `256` 符號）。 | • 注音約束同音還原 Top-1 準確率 **`> 96.5%`**<br>• 留出未見新詞 `pos_val_oov` 詞性零樣本準確率 **`> 90%`**<br>• `bisem_probe_suite.json` 構式與代詞顯著通過 |
| **Stage 3** | **實戰 N-Best 對齊與量化匯出** | 以現行 `ruhi_eval --dump-train-nbest` 產出乾淨現代 N-Best 訓練群組，進行 Listwise-MBR + KL 防遺忘校準，匯出 `GLMB0001`（`Q8_0` / `Q4_K`），並於 `dev.tsv` 驗證單獨與融合基準。 | • `dev.tsv` 總 CER 顯著突破現行 Deep 55M（`1.75% / 783` → 目標 **`< 1.50%`**）<br>• 跨句前文代詞測試 **`> 92%`**<br>• `Q4_K` 相較 FP32 損耗 **`< 0.05%`** |
| **Stage 4** | **Rust / `wgpu` 雙後端落地（`GLMB0001`）** | 複用 `rlnm_gpu.rs` 與 `rlnm.rs` `Q4_K`/`Q8_0` 核心，擴充雙向注意力與頭 A／頭 C 推論；於 `ruhi_reranker` 新增背景非同步 **`ProbeSlotPos`** IPC；同步更新 Windows 跨平台交接文件。 | • GPU vs CPU 對拍誤差 `max_diff < 1e-3`<br>• GPU 單次 N-Best 評分 **`p95 < 5 ms`**（CPU `< 25 ms`）<br>• `cargo test` 全數通過且 `lint_scoring_rules.py` `0` 違規 |
| **Stage 5** | **自建詞「猜詞性→確認→反哺構式」閉環** | 本機 `user_lexicon_pos.json` 執行跨句貝氏證據累積（1 句 `Tentative` → 2–3 不同句型 `> 92%` 信度晉升 `Confirmed`／保留穩定兼類詞）；自動注入九大構式語素本體並聯動跨句代詞與 `user_continual.glmu`（`< 512 KB` Rank-4）。 | • **零樣本新詞端對端測試**：虛構工具新詞連打 3 句真實語境 → 自動鎖定非人稱工具名詞 → 第 4 句自動聯動「把…打開」與跨句代詞「它」 |

---

## 四、嚴格紅線與治理守則

1. **盲測集零接觸**：`ruhi_lexicon/eval/test.tsv` 與 `ruhi_lexicon/eval/typing_tw.tsv` 嚴禁於開發與訓練期間開啟、搜尋或評估。
2. **詞庫與規則純潔性**：恪守 [`AGENTS.md`](../AGENTS.md)，絕不對單字做打地鼠式調權重，亦不向核心詞庫預拼含「的／得／地」之透明短語。
3. **跨句隱私安全**：Layer 3 個人持續學習（`user_continual.glmu`）與 `user_lexicon_pos.json` **100% 留存使用者本機設定目錄，絕不上傳雲端**。
