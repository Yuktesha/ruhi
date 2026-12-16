# 如喜（RuhI）層構式可分解 GOLD 語言模型與本地語意分析師架構規格書

- **文件狀態**：Phase 1 正式架構定稿（2026-12-16）
- **適用範圍**：[`ruhi-core`](../ruhi-core/Cargo.toml)、[`ruhi-reranker`](../ruhi-core/src/bin/ruhi_reranker.rs)、[`gold_lm.rs`](../ruhi-core/src/router/gold_lm.rs)、[`gold_tensor_lm.rs`](../ruhi-core/src/router/gold_tensor_lm.rs)、[`rlnm.rs`](../ruhi-core/src/router/rlnm.rs) 及後續 GOLD LM 訓練／蒸餾腳本。
- **核心設計哲學**：**層構式可分解架構（Hierarchical Decomposable Architecture）**＋**統一跨平台計算管線（「有 GPU 用 GPU，無 GPU 自動回退 CPU SIMD」）**＋**嚴格 COM ABI／端側隔離紅線**。

---

## 一、背景、現況盤點與演進動機

### 1.1 現有雙軌基準點
目前如喜已建立一套高速、跨平台、純 Rust 的雙軌語意底座：
1. **第一軌：確定性計算語言學與 Viterbi Trellis**（`dev.tsv` 離線 CER **`3.09%`**、`p50 = 7.14 ms`）
   - 依循九大高維構式拓撲、[`morpheme_ontology.json`](../ruhi_lexicon/data/morpheme_ontology.json) 與詞三元模型（[`ngram_zh_tw.bin`](../ruhi_lexicon/data/ngram_zh_tw.bin)）在 `< 3 ms` 內完成逐鍵組字。
2. **第二軌：現役 `C6` 雙向神經側車（`RLNM0001`）**（`dev.tsv` 雙向神經 CER **`1.81%`**、`test.tsv` **`2.58%`**、`typing_tw.tsv` **`6.10%`**）
   - 由 [`rlnm.rs`](../ruhi-core/src/router/rlnm.rs) 透過純 CPU SIMD（AVX2-FMA／AVX-512／ARM64 NEON）驅動正向 [`rlnm_zh_tw.bin`](../ruhi_lexicon/data/rlnm_zh_tw.bin) 與逆向 [`rlnm_zh_tw_r2l.bin`](../ruhi_lexicon/data/rlnm_zh_tw_r2l.bin)（各自約 `22.8 MB`、`22.59M` 參數），於 `Enter` 送出或長句切段時重排。
3. **既有 GOLD LM 原型底座**：
   - 倉庫已具備 [`gold_lm.rs`](../ruhi-core/src/router/gold_lm.rs)（`GoldSemanticAnalyst`）、[`gold_tensor_lm.rs`](../ruhi-core/src/router/gold_tensor_lm.rs)（`GoldAutoRouter`、`goldlm.tensor.v1`）、[`master_multilang.goldlm.json`](../ruhi_lexicon/data/gold_lm/master_multilang.goldlm.json)、[`generated_gold_transformer_v2.rs`](../ruhi-core/src/router/generated_gold_transformer_v2.rs) 與 [`generated_gold_continual_lm.rs`](../ruhi-core/src/router/generated_gold_continual_lm.rs)（On-Device LoRA 骨架），但目前 `zh_tw_transformer_v2.glmt2` 仍為 `32 KB` 概念驗證雛形（預設停用 `enabled: false`），尚未擴展至大型多領域語料與 GPU 推論後端。

### 1.2 現況痛點與新架構要解決的三個問題
1. **打字途中未啟動深層語意，送出才翻盤**：例如「`2期時我看不太懂`」在組字當下由規則暫選 `2期時`，按 `Enter` 時才由 `ruhi_reranker` 翻回 `2其實我看不太懂`。只要 GPU 推論延遲壓進 **`< 5 ms`**，即可在組字短暫停頓無閃爍地提前顯示正確語意。
2. **跨句／未完句半成品被迫提早送出**：傳統短視窗缺乏長距（`256～512` 符號）主題與指代一致性；強化 Master Core 跨段前綴 KV-Cache 後，使用者能順暢打完整段長句。
3. **跨領域、混打與個人詞風切換彈性不足**：單一靜態權重難同時兼顧「台灣日常對話」、「技術文件與中英混打（如 `RuhOS`、`GOLD`）」、「公文古文」與使用者獨有詞彙偏好；透過 **Master Core × 語系因子 × 領域因子 × 本機持續學習 LoRA** 的四層因式分解，不需重複訓練整顆大模型即可動態組裝與即時個人化。

---

## 二、四層「層構式可分解」GOLD LM 架構（Hierarchical Decomposable Architecture）

本架構延續 [`master_multilang.goldlm.json`](../ruhi_lexicon/data/gold_lm/master_multilang.goldlm.json) 與 [`gold_tensor_lm.rs`](../ruhi-core/src/router/gold_tensor_lm.rs) 的正交因式分解原則，將語言知識拆為可獨立更新、熱插拔組合的四個層級：

| 層級 | 名稱 | 核心職責 | 參數／檔案規模規劃 | 更新頻率 |
|---|---|---|---|---|
| **Layer 0** | **Master Core（通用母核）** | 跨語系／跨領域共用深層句法、語篇連貫與 RoPE 長距注意力骨幹（L2R + R2L 雙向對偶或雙編碼器融合） | **Standard 檔**：~24M 參數（約 `24 MB` INT8）<br>**Deep 檔**（GPU 桌機選配）：~55M 參數（約 `30–45 MB` Q4/INT8） | 隨大版本里程碑由 RTX 5070 Ti + Colab 訓練定版 |
| **Layer 1** | **Lang Factors（語系低秩因子）** | 提供各語系專屬正字法與構式分布（`zh_TW` 正體中文、`zh_en_mixed` 中英技術混打、`en_US`、`ja_JP`、`ko_kr`），對齊 `goldlm.tensor.v1` | Rank-16／Rank-32 低秩矩陣 $U S V^\top$，每語系約 **`1–3 MB`** | 按語系獨立訓練與熱補丁更新 |
| **Layer 2** | **Domain Factors（領域專科插拔因子）** | 專攻特定文體與領域搭配：`tech_doc`（程式／系統／AI）、`civic_public`（公文新聞）、`literary_daily`（散文口語）、`medical_legal` 等；由 [`GoldAutoRouter`](../ruhi-core/src/router/gold_tensor_lm.rs) 依上文自動算出混合係數 $\alpha_d \in [0, 1]$ | Rank-8／Rank-16 稀疏注入注意力 `wq/wv` 與 FFN 門控，每個約 **`300 KB–1.2 MB`** | 領域語料補齊時可單獨重新蒸餾替換 |
| **Layer 3** | **Continual User LoRA（本機個人化層）** | 銜接 [`generated_gold_continual_lm.rs`](../ruhi-core/src/router/generated_gold_continual_lm.rs)，針對使用者手動選字改錯、專有名詞（`RuhOS`、`如喜`）與個人語氣進行毫秒級無監督／回饋微調 | Rank-4 極輕量本機適配器，單檔 **`< 512 KB`**，純存於使用者設定目錄，**100% 不離機** | 使用者修正字詞後於背景 1～2 ms 更新，具強度上限與防遺忘懲罰 |

### 2.1 低秩動態融合數學合約
對母核任一層線性投影權重 $W_0 \in \mathbb{R}^{d_{\text{out}} \times d_{\text{in}}}$，推論時的等效權重為：
$$W_{\text{eff}} = W_0 + \gamma_{\ell} \frac{U_{\ell} \Sigma_{\ell} V_{\ell}^\top}{r_{\ell}} + \sum_{d \in \mathcal{D}_{\text{active}}} \alpha_d \frac{U_d \Sigma_d V_d^\top}{r_d} + \beta_{\text{user}} B_{\text{user}} A_{\text{user}}$$
**推論最佳化關鍵**：當候選集合（`K = 16～32`）進行前綴共用展開時，只需將低秩分支拆算為 $(x V) \Sigma U^\top$ 而不必反解複製整張 $W_0$ 權重矩陣，使記憶體頻寬增量維持在 **< 5%**，同時讓多領域路由係数 $\alpha_d$ 可逐句無感切換。

---

## 三、統一跨平台推論合約：「有 GPU 用 GPU，無 GPU 自動回退 CPU」

### 3.1 嚴格隔離與 Zero-CUDA 原則
1. **COM ABI 紅線**：所有深度神經推論一如既往運行於獨立側車行程 **`ruhi_reranker`**（透過 Linux Unix Domain Socket / Windows Named Pipe 與前端溝通），**絕不將 GPU／ML 執行期連結進 `ruhi_tsf.dll`、`libruhi_session.so` 或 AppContainer 內**，嚴保 [`service.rs`](../ruhi-tsf/src/service.rs) `LAYER_B_ABI_EPOCH = 2` 結構零變動與 `< 3 ms` 逐鍵離線退路。
2. **無外掛驅動強制依賴（Zero CUDA Requirement）**：
   - 一般使用者電腦不一定安裝數 GB 的 NVIDIA CUDA Toolkit；為達「隨裝即用」，GPU 後端統一採用跨平台 **`wgpu`（WebGPU Compute Shader）**，由單一 WGSL 計算著色器同時驅動：
     - **Linux**：Vulkan（NVIDIA／AMD／Intel 內顯皆可）
     - **Windows**：Vulkan / DirectX 12（免額外裝驅動包）
     - **macOS**：Metal（Apple Silicon 統一記憶體高效頻寬）
     - **Android**：Vulkan Compute

### 3.2 啟動探測與即時雙後端派工合約
`ruhi_reranker` 啟動時依以下優先順序自動選擇並驗證後端：
```text
[啟動] 偵測環境與 GPU Adapter (wgpu::Instance)
  ├─ 存在支援 Compute / Storage Buffer 之硬體 GPU 且微基準 (< 5 ms) 通過
  │    └─► GPUComputeBackend (Vulkan / DX12 / Metal)
  │         • 母核 Q8_0 / Q4_K 權重常駐 VRAM，Prefix KV-Cache 駐留 GPU
  │         • 視偏好設定檔自動載入 Standard (24M) 或 Deep (55M) 模型
  └─ 無獨立/可用 GPU、處於省電低電量模式、或初始化失敗
       └─► CpuSimdBackend（沿用並升級 rlnm.rs SIMD 核心）
            • 自動分派 AVX-512 / AVX2-FMA / ARM64 NEON
            • 零拷貝 mmap 唯讀權重 + Prefix-Shared Trie KV-Cache
```
- **異常自動容錯**：若 GPU 驅動重設、休眠喚醒裝置遺失（Device Lost）或推論逾時，**單筆請求直接由 CPU 既有結果保底，並無感切換回 `CpuSimdBackend` 維持常駐不中斷**。

### 3.3 `GLMH0001` 統一權重封裝格式規範
為消除 CPU 與 GPU 模型分叉維護成本，制定統一唯讀記憶體映射格式 **`GLMH0001`**（8-byte 對齊、Little-Endian、`payload_fnv64` 校驗，相容延續 [`RUHI_V1_NEURAL_RERANKER_SPEC.md`](RUHI_V1_NEURAL_RERANKER_SPEC.md) 的 `RLNM0001` 設計）：
- **量化規格雙容**：
  - `Q8_0`（Per-Row / Group-32 INT8 ＋ FP16/FP32 Scale）：Standard 版（~24M）CPU AVX2 與 GPU 皆極快且零損。
  - `Q4_K`（Block-32 4-bit 對稱／非對稱量化）：針對 **Deep 55M** 模型或低記憶體頻寬行動裝置／CPU，壓縮記憶體頻寬一半。
- **目錄內建因子區段**：單一母核 `.glmh` 檔案可搭配獨立的 `.glmf` 語系／領域低秩因子檔（`GLMF0001`）與使用者家目錄下的 `.glmu` 本機 LoRA 檔（`GLMU0001`），推論端按需熱載入，無須覆寫唯讀系統安裝槽。

---

## 四、兩階段即時語意管線（消滅「送出才變對」）

為解決「組字途中錯誤、直到 `Enter` 才由側車救回」的落差，當偵測到 GPU 後端可用（實測 `p95 < 5 ms`）或處於長停頓時，將推論切分為三個時機點：

1. **逐鍵即時層（`< 3 ms`，永不阻塞打字手感）**
   - `ruhi-core` 執行確定性 Viterbi＋構式拓撲＋詞三元模型，保證再快的連打都不卡頓、不漏鍵。
2. **停頓無閃爍預重排（`Idle 120–180 ms` 或鍵入子句標點 `，、；` 後非同步觸發）**
   - 僅於 **GPU 後端啟用**（或 CPU 檔位設為「深度即時」且長度 $\le 24$ 字）時觸發背景查詢，且遵守嚴格保護規則：
     - 絕不覆寫使用者已手動選字／鎖定（`pending_pinned`）之位置；
     - 絕不打斷使用者已按下方向鍵選字的彈窗狀態；
     - 僅當當前候選版本號（`compose_epoch`）仍與發起查詢時完全一致，且分數領先超過安全邊際（Margin）才無感更新尚未釘選之詞段（如把 `2期時` 提前於畫面上轉為 `2其實`）。
3. **送出終審與回饋學習（`Enter` / 空白送出時執行）**
   - 以完整前後句脈絡（含前 `128–256` 字已送出跨句上文緩存）進行最後一次 N-Best 校驗；送出後同時將確認句寫入跨句 KV-Cache 前綴，若發現與使用者手動修正字有落差，則觸發 **Layer 3 本機 LoRA 毫秒微調**。

---

## 五、雙軌訓練、知識蒸餾與資料隔離管線

### 5.1 算力分工（本機 RTX 5070 Ti × 雲端 Colab H100/A100）
- **本機開發機（NVIDIA RTX 5070 Ti 16 GB VRAM ＋ 24 核 CPU）**：
  - 負責快速原型架構驗證、子模型消融實驗、同音混淆對比訓練、`tech_doc`/中英混打蒸餾、以及驗證 `Q8_0`/`Q4_K` 量化損耗與 `wgpu` Compute Shader 延遲。
- **遠端雲端算力（Colab CLI / H100・A100）**：
  - 負責全量大型乾淨繁中語料預訓練與多語系教師模型大規模批次蒸餾；任務完成下載權重後必於 `finally` 執行 `colab stop` 釋放執行個體。

### 5.2 嚴格盲測隔離紅線
- **禁用集紅線**：所有訓練語料整理、教師蒸餾、領域權重校準與超參數調整，**嚴禁接觸、搜尋或間接參照 `test.tsv` 與 `typing_tw.tsv`**；一律僅以開放區乾淨語料及 **`dev.tsv`** 作為唯一開發驗證依據。
- **複核舊案例納入**：將實戰累積錯誤對比句（如「`離 RuhOS 又更近了一步` vs `更進了一步`」、「`兩者都同，意義略有不同` vs `一一`」、「`2其實我看不太懂` vs `2期時`」）整理入系統性同音對比驗證集（Non-Blind Unit & Margin Suite），確保模型不會在同類結構上回歸。

### 5.3 專用複合損失函數（針對智慧注音設計）
有別於一般生成式 LLM 只算 Next-Token Cross-Entropy，本專用模型採用三合一損失：
$$\mathcal{L}_{\text{total}} = \mathcal{L}_{\text{CE}} + \lambda_{\text{kd}} \mathcal{L}_{\text{KD}}(\text{Teacher}) + \lambda_{\text{conf}} \mathcal{L}_{\text{margin}}(\text{Top-1 Gold}, \text{Homophone Hard-Negatives})$$
- **同音混淆硬負樣本邊界損失 $\mathcal{L}_{\text{margin}}$**：利用 `ruhi-core` 實際 Viterbi N-Best 生成的「最容易判錯同音詞串」（例如 `期時` vs `其實`、`在` vs `再`、`以` vs `已`）作對比訓練，直接拉大真句與高分錯字路徑間的對數機率差距。

---

## 六、分階段執行路線圖與量化驗收閘門

| 階段 | 關鍵交付成果 | 強制量化驗收門檻 |
|---|---|---|
| **Phase 1：雙後端引擎與格式定案** | 1. 確立 `GLMH0001` / `GLMF0001` 與 `GOLD` Tensor 合約<br>2. 於 `ruhi_reranker` 完成 **`wgpu` Compute Shader**（Vulkan/DX12/Metal）與 **CPU SIMD** 同場對拍與自動降級機制<br>3. 先以既有 `C6`（`RLNM0001`）權重匯入驗證 GPU vs CPU 數值等價 | • GPU vs CPU 輸出誤差 `max_diff < 1e-3`<br>• RTX 5070 Ti 下 `C6` N-Best（`K=16`）推論延遲 **`p95 < 4 ms`**（目前 CPU 為 `31.27 ms`）<br>• 零 CUDA 依賴、斷線／無 GPU 100% 自動回退 |
| **Phase 2：層構式模型訓練與蒸餾** | 1. 於 RTX 5070 Ti ＋ Colab 訓練 **Layer 0 Master Core**（Standard 24M / Deep 55M）<br>2. 訓練 **Layer 1 語系因子**（`zh_TW`, `zh_en_mixed`）與 **Layer 2 領域因子**（`tech_doc` 等）並實裝 `GoldAutoRouter` 無感路由 | • `dev.tsv` 雙向神經 CER 由 `1.81%` 降至 **`< 1.20%`**<br>• `dev` 內 `tech_doc` CER 由 `3.57%` 降至 **`< 2.30%`**<br>• 盲測集 `typing_tw.tsv` 於最終一次性驗收降至 **`< 4.00%`**（目標達成前絕不以盲測調參） |
| **Phase 3：本機持續學習（Layer 3）接軌** | 啟用並壓測 [`generated_gold_continual_lm.rs`](../ruhi-core/src/router/generated_gold_continual_lm.rs) On-Device LoRA，於使用者手動改字與確認專名後毫秒更新 `.glmu` | • 單次修正微調延遲 **`< 2 ms`**<br>• 連續吸收 100 條個人詞後 `dev.tsv` 通用準確率退化 **`< 0.05%`**（防災難遺忘通過） |
| **Phase 4：停頓即時預重排與全端產品化** | 1. GPU 下開通組字停頓無閃爍預重排（解決「送出前錯字、送出才翻正」）<br>2. [`ruhi-settings`](../ruhi-settings/src/main.rs) 顯示目前運作裝置（GPU 名稱 / CPU SIMD）與品質檔位切換（極速省電／均衡／深度語意）<br>3. 三平台（Windows / Linux / Android）與共用發佈槽打包驗證 | • `lint_scoring_rules.py --full` **0 違規**<br>• `LAYER_B_ABI_EPOCH = 2` COM ABI 零變動<br>• CPU-only 低階筆電實機打字仍維持無感知流暢 |

---

## 七、對 Windows／Linux／Android 三平台的一致性約束

- **Linux／Windows／macOS**：桌機一律由 `ruhi_reranker` 常駐側車載入 `GLMH0001`（優先 Vulkan/DX12/Metal，自動回退 CPU），組字端 [`ruhi-session`](../ruhi-session/Cargo.toml) 與 [`ruhi-tsf`](../ruhi-tsf/Cargo.toml) 共用同一套 IPC 協議與防閃爍版次保護邏輯。
- **Android**：以 Vulkan Compute／ARM64 NEON + `Q4_K` 輕量因子包運作，並依電量狀態自動節流停頓預重排以兼顧續航。
