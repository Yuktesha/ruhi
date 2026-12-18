# RuhI 現況交接書（v0.9.26.12.18｜2026-12-18 三平台聯合發布整備完成）

> 本文件為每次新對話啟動時應優先閱讀的單一權威實況摘要，取代過時之過渡期筆記。  
> 更早期歷程仍留存於 [`CHANGELOG.md`](../CHANGELOG.md) 與 [`RUHI_V1_BENCHMARK_REPORT.md`](RUHI_V1_BENCHMARK_REPORT.md)，使用者操作手冊請見 [`USER_MANUAL.md`](USER_MANUAL.md)。

---

## 一、目前穩定基準點（Milestone Snapshot）

- **目前釋出基準（`RuhI v0.9.26.12.18` 三平台齊備，待指示發布 GitHub Release）**：Windows 端已產出 Portable ZIP 與 Inno Setup 安裝程式；Ubuntu 端接手補齊 `ruhi-android`（外接鍵盤手機／平板自動切換、底部 35% 封頂停駐與所見即所得 `0.90×–1.60×` 行距微調，`e0aa555` / `6850725`，`59 passed`）並於全套品質閘門（`ruhi-core` 418、`gpu-wgpu` `glmb` 3、`ruhi-session` 49、`ruhi-settings` 35、`ibus-rs` 5、`ruhi_eval --gate PASS`、`_lib_rs` 56）通過後，完成 Linux（`gpu-wgpu` 啟用之 `.tar.gz` ＋ `.deb`）與 Android（`arm64.apk`，`versionCode = 18`）補編，三平台產物及統一 `SHA256SUMS.txt`、`RELEASE_NOTES_v0.9.26.12.18.md` 皆已存入共用發佈暫存槽 `RUHOS_SSD/releases/ruhi/v0.9.26.12.18/`。
- **2026-12-17 活躍雙向神經模型與詞庫執行期產物（已暫存至 `E:\models\ruhi\` / `RUHOS_SSD/models/ruhi/`，附 `SHA256SUMS.txt`）**：
  - **正向主專家 (`Deep-XL 105M L2R Q8`, `rlnm_zh_tw.bin`)**：SHA-256 `0a76c67103dea11544dfa2bb93fe11d21ae2fc8d7d0d8465dedbeeef3f6ebfc9`
  - **逆向主專家 (`Deep-XL 105M R2L Q8`, `rlnm_zh_tw_r2l.bin`)**：SHA-256 `b58f7fe9693fb576e56669e47d24c3f3ce3fdf963f88f4a481cb8588eef2ed93`
  - **雙向語意／詞性專家 (`BiSem-70M Q8 GLMB0001`, `bisem_zh_tw.glmb`)**：SHA-256 `5f100718aa23c67783082b94ad509c745c1f479d192aec868bf061792c033005`
  - **最新編譯 `mmap` 核心索引 (`RLXC0001`, `lexicon_core.bin`)**：SHA-256 `4cfd9b228a54da48bf6e5a86e0c1ee776aa16aea037214c5eeeb540c0c8277bc`
  - *(註：`v0.9.26.12.16` 發佈基線保留之 `C6` 模型與舊版 `lexicon_core.bin` 歷史校驗碼仍留存於 `CHANGELOG.md` 與 `RUHI_V1_BENCHMARK_REPORT.md`)*
- **核心詞庫、本體論與統計底盤校驗碼**：
  - **核心詞庫正本**：[`lexicon_core.tsv`](../ruhi_lexicon/data/lexicon_core.tsv)（`8,193,807` 位元組、SHA-256 `a10d9953a6a0e9457bf3b494824abe5b5cdc1fb84179c4664869506a830afa2c`）
  - **核心詞庫 `mmap` 索引（`RLXC0001`）**：`lexicon_core.bin`（由 `ruhi_lexbin` 自正本編譯產出，不入 Git 版控；`28,783,580` 位元組／`27.45 MB`、`228,143` 筆詞條、SHA-256 `f26b0b6654bbc88c6592bf26f9e68c3c990c44faf2537bf73d06926a9caff26f`）
  - **詞素本體論**：[`morpheme_ontology.json`](../ruhi_lexicon/data/morpheme_ontology.json)（`65,929` 位元組、SHA-256 `e70c3ad095fb37e76a6a2984e479b46ac4ceb75e21a8c82827c227aaf7f752eb`）
  - **詞三元統計模型**：[`ngram_zh_tw.bin`](../ruhi_lexicon/data/ngram_zh_tw.bin)（`52,783,272` 位元組、SHA-256 `da032b2087c024f6b0b5dfddc583c6e6d1c838a0b9169dcf1fb345e2842905ca`）
  - **四處資料鏡像同步**：[`ruhi_lexicon/data/`](../ruhi_lexicon/data/)、[`data/`](../data/)、[`scripts/data/`](../scripts/data/) 與 [`dist/data/`](../dist/data/) 全數檔案位元組完全一致，且通過 `lint_scoring_rules.py --full` 零違規檢核。
- **預設線上參數**：
  - `enable_neural_reranker = true`、`neural_reranker_lambda = 4.5`、`neural_reranker_timeout_ms = 35`、`DEFAULT_MAX_TRIE_NODES = 200`
  - `variant_memory_enabled = true`、`variant_preset = "general"`（支援 `general`／`official_tw`／`custom`）

---

## 二、量化評測指標（`2026-11-30` `dev.tsv` 實測暨 `v0.9.7.11.29` 凍結盲測基準）

| 資料集與規模 | 模式 | CER | 總字錯數 | 整句完全命中率 | 關鍵說明 |
|---|---|---:|---:|---:|---|
| **`dev.tsv`**（3,640 句／44,855 字） | 離線閘門（`2026-11-30`） | **`3.09%`** | **`1,387`** | **`76.46%` (`2,783 / 3,640`)** | `--gate PASS`、`broken = 0`、`unreachable = 0 (0.00%)`；`p50 = 7.140 ms / p95 = 19.784 ms / p99 = 32.181 ms`；分項：`civic_public 2.18% (221)` / `daily_dialogue 2.65% (241)` / `literary_narrative 3.38% (275)` / `moe_idiom_context 2.16% (213)` / `tech_doc 5.72% (437)`（`lexicon_core.bin` `mmap` 與 TSV 模式 0 字錯差異等價） |
| **`dev.tsv`**（3,640 句／44,855 字） | **雙向神經 (`λ=4.5`，`2026-11-30`)** | **`1.81%`** | **`814`** | **`85.58%` (`3,115 / 3,640`)** | 較離線淨減 `-573` 字錯（相對降幅 `41.31%`），較 `v0.9.7.11.29`（`2.02%`／`907`）再減 `-93` 字錯；`p50 = 73.446 ms / p95 = 169.182 ms / p99 = 200.292 ms`；分項：`civic_public 1.24% (126)` / `daily_dialogue 1.56% (142)` / `literary_narrative 1.94% (158)` / `moe_idiom_context 1.17% (115)` / `tech_doc 3.57% (273)` |
| **`test.tsv`**（1,560 句／19,058 字） | 離線盲測（`v0.9.7.11.29` 凍結基準） | `4.30%` | `819` | `68.53%` (`1,069 / 1,560`) | 凍結基準（`2026-11-30` 本次未觸碰盲測集，待 `v1.0.0` 凍結終檢）；`p50 = 7.298 ms / p95 = 18.859 ms / p99 = 36.045 ms`；分項：`civic_public 2.73% (115)` / `daily_dialogue 3.40% (137)` / `literary_narrative 6.01% (208)` / `moe_idiom_context 3.26% (134)` / `tech_doc 6.91% (225)` |
| **`test.tsv`**（1,560 句／19,058 字） | **雙向神經 (`λ=4.5`，`v0.9.7.11.29` 凍結基準)** | **`2.58%`** | **`492`** | **`79.42%` (`1,239 / 1,560`)** | 相對離線 `-39.93%`（`-327` 字錯）（`2026-11-30` 本次未觸碰盲測集，待 `v1.0.0` 凍結終檢）；`p50 = 75.057 ms / p95 = 169.243 ms / p99 = 202.982 ms`；分項：`civic_public 1.26% (53)` / `daily_dialogue 1.86% (75)` / `literary_narrative 3.30% (114)` / `moe_idiom_context 1.95% (80)` / `tech_doc 5.22% (170)` |
| **`typing_tw.tsv`**（4,256 句／48,911 字） | 離線盲測（`v0.9.7.11.29` 凍結基準） | `9.01%` | `4,406` | `45.47%` (`1,935 / 4,256`) | 凍結基準（`2026-11-30` 本次未觸碰盲測集，待 `v1.0.0` 凍結終檢）；分項：`wikilivres 9.52% (1,074)` / `wikipedia 7.33% (1,763)` / `wikisource 11.57% (1,569)` |
| **`typing_tw.tsv`**（4,256 句／48,911 字） | **雙向神經 (`λ=4.5`，`v0.9.7.11.29` 凍結基準)** | **`6.10%`** | **`2,982`** | **`58.06%` (`2,471 / 4,256`)** | 相對離線 `-32.32%`（`-1,424` 字錯）（`2026-11-30` 本次未觸碰盲測集，待 `v1.0.0` 凍結終檢）；分項：`wikilivres 6.81% (768)` / `wikipedia 4.28% (1,029)` / `wikisource 8.74% (1,185)` |

- **雙向側車延遲基準（`ruhi_reranker --bench --threads 8`）**：`mode = bidirectional`、`max_trie_nodes = 200`、`workers = 8`、`n = 14` 測得 **`p50 = 12.55 ms`｜`p95 = 31.27 ms`｜`max = 31.27 ms`**；`#8 prefix-kv-cache`（`prefix_chars = 27`）實測 `cold_miss = 14.09 ms` ➔ `warm_hit = 11.20 ms`（`speedup = 1.26x`、`max_drift = 0.00e0`、`它(-25.596) vs 他(-27.329)`）。
- **自動化測試與規範檢核（`2026-12-14` `v0.9.26.12.14` Linux 本機實測，合計 `458 passed; 0 failed`）**：`lint_scoring_rules.py` **`0` 違規**、`cmp -s` 雙份 `lexicon_core.tsv` 一致、`ruhi-core --release --lib` **`394 passed; 0 failed; 9 ignored`**（含 `test_array_collision_audit_and_auto_handover_delivery_261019`、GOLD 情節記憶、雙鍵盤實戰迴歸與九宮格符號測試）、`ruhi-session --release` **`41 passed; 0 failed`**、`ruhi-settings` **`23 passed; 0 failed`**（`19 lib + 2 main + 2 ruhi_backup`）、`ruhi_eval --set dev --gate` **`PASS`**（`3.09%` CER / `1,387` 字錯 / `76.46%` 整句命中）。（Windows `ruhi-tsf` 與 Linux Fcitx5 CTest 交由 GitHub Actions `release.yml` 於雲端雙機驗證。）

---

## 三、`v0.9.7.11.29` 暨 `2026-11-30` 核心能力摘要

1. **異體雙寫自動記憶與歐文偏好學習（[`variant_prefs.rs`](../ruhi-core/src/router/variant_prefs.rs) ＋ `user_western_prefs.json`）**：
   - 以 `OnceLock` 旁表索引 `cache_lm_key()` 嚴守零 COM ABI 結構變動，支援 `general`、`official_tw`（中華民國公文書正寫偏好）與 `custom` 異體雙寫自動記憶，並具備姓氏／人名保護與神經重排後覆寫防護。
   - 新增歐文首選記憶 `user_western_prefs.json`，可於重複選用變音／重音正字後自動提升對應候補（例如 `nmsk` ➔ `Namaskára`）。
2. **即時近期記憶＋二字詞以上頭碼展開（含手機端修正與 `[↑頭碼]` 捷徑）**：
   - 支援近期送出之二字詞以上片語自動建立注音頭碼展開記憶，搭配工具列／快捷鍵 `[↑頭碼]` 即時展開常用詞彙。
   - 修復 Android 手機端輸入 `xcm` 與單獨聲母／韻母時之狀態機鎖死問題，確保全雙拼與標準注音序列流暢解碼。
3. **`tech_doc` 詞彙與構式／跨詞指代精進**：
   - 擴充 [`morpheme_ontology.json`](../ruhi_lexicon/data/morpheme_ontology.json) 第 78／79 類詞素本體論標籤，強化 `tech_doc` 專業術語詞彙與構式匹配。
   - 優化繫詞句型與跨子句第三人稱代詞（`他／它／她／牠`）指代消歧邏輯，推動 `dev.tsv` 雙向神經 CER 由 `2.12%` 進一步降至 `2.02%`。
4. **Android 全功能正式版（[`ruhi-android/`](../ruhi-android/) ＋ [`ruhi-android-jni/`](../ruhi-android-jni/)）**：
   - 支援外接實體鍵盤與螢幕虛擬鍵盤雙組態獨立設定、摺疊機（如 Galaxy Z Flip 5）展開／摺疊佈局自適應。
   - 內建九宮格數字鍵盤、方向游標編輯盤、隱私剪貼簿歷史面板、原生 Emoji／顏文字面板，以及整合顯示 `RI` 如喜品牌標誌與 `[↑頭碼]` 捷徑。
5. **P2-4 四層宣告式擴充執行期掛載（[`extensions.rs`](../ruhi-core/src/extensions.rs)）**：
   - 完成執行期多鍵盤／外掛熱掛載與切換管線，隨附 `vi-telex`（越南語 Telex）、`fr-azerty`（法語 AZERTY）與 `shape-demo`（字形碼示範）三類正式範例套件（詳見 [`ruhi_lexicon/data/extensions/README.md`](../ruhi_lexicon/data/extensions/README.md)），零 COM ABI 變動。
6. **跨平台《完整使用者手冊》、桌機字型修正與雙平台速查入口**：
   - 撰就完整《[使用者手冊](USER_MANUAL.md)》，彙整桌機與手機雙平台安裝、全輸入方案速查與疑難排解入口。
   - 修補 Windows 桌機候選窗／狀態欄之 IAST 梵巴轉寫與天城體（Devanagari）字型顯示回退問題。
7. **Phase 0–2 跨平台桌面／行動統一會話核心與 Linux／macOS 預發佈整合**：
   - **Phase 0（[`ruhi-session/`](../ruhi-session/)）**：完成統一跨平台輸入工作階段核心與 C-ABI（[`ruhi_session.h`](../ruhi-session/include/ruhi_session.h)、[`RuhiSessionBridge.swift`](../ruhi-session/include/RuhiSessionBridge.swift)），並供 `ruhi-android-jni`、Linux 與 macOS 共用。
   - **Phase 1（Linux [`ruhi-linux/`](../ruhi-linux/)）**：完成 `fcitx5-ruhi` 原生模組 `ruhi.so`（[`ruhi_fcitx5.cpp`](../ruhi-linux/src/ruhi_fcitx5.cpp)）、Unix Domain Socket `ruhi_reranker` 側車橋接、`CMakeLists.txt` 與 `PKGBUILD` 打包定義（預發佈版本 `0.9.7`／`0.9.7.11.29`）。
   - **Phase 2（macOS [`ruhi-macos/`](../ruhi-macos/) ＋ [`scripts/build_macos.sh`](../scripts/build_macos.sh)）**：完成基於 `InputMethodKit` 與 SwiftUI 之 `RuhI.app` 原生輸入法（`CFBundleShortVersionString = 0.9.7.11.29`），與 Universal Binary（`arm64` + `x86_64`）`.app`／`.zip`／`.pkg` 建置封裝腳本。
8. **`2026-11-30` 核心精進、`RLXC0001` 唯讀 `mmap` 索引、CI 綠燈與 Android 邊界修補**：
   - **`dev.tsv` 雙向神經 CER 突破 `< 2.00%`**：補齊 52 筆缺失詞條與 20 筆偏低權重詞條，擴充詞素本體論第 78–80 類與 [`constructions.rs`](../ruhi-core/src/router/constructions.rs)／[`discourse_reranker.rs`](../ruhi-core/src/router/discourse_reranker.rs)，將 `dev.tsv` 雙向神經 CER 降至 **`1.81%`**（`814` 字錯，`tech_doc` 降至 `3.57%`）。
   - **唯讀 `mmap` 核心詞庫索引（[`mmap_core.rs`](../ruhi-core/src/lexicon/mmap_core.rs) ＋ [`ruhi_lexbin.rs`](../ruhi-core/src/bin/ruhi_lexbin.rs)）**：建置支援 Windows 與 Unix（macOS／Linux／Android／iOS）之 `RLXC0001` `lexicon_core.bin`，大幅降低 Dirty RAM 與冷啟動延遲，且維持離線與神經評估與 TSV 模式 0 字錯差異等價。
   - **CI 清理與 Android 導覽列避讓修補**：修補 `test_wave_a_v0961_topic_cross_sentence_and_cache_protection_e2e` 與 [`.github/workflows/ci.yml`](../.github/workflows/ci.yml) 在無未追蹤 `.bin` 模型檔下穩定通過；並修正 [`SoftKeyboardView.kt`](../ruhi-android/app/src/main/kotlin/org/ruhos/ruhi/ime/ui/SoftKeyboardView.kt) 與 [`RuhiInputMethodService.kt`](../ruhi-android/app/src/main/kotlin/org/ruhos/ruhi/ime/service/RuhiInputMethodService.kt) 於 Edge-to-Edge 初始化時底排按鍵遭導覽列裁切之 `WindowInsets` 同步問題。
9. **`2026-11-30 ~ 2026-12-01` ARM64 SIMD、冷門碼表延遲載入、macOS 12.0+ 與非注音全引擎精進**：
   - **AArch64 NEON SIMD 與五張冷門碼表零 ABI 延遲載入**：於 [`rlnm.rs`](../ruhi-core/src/router/rlnm.rs) 加入 ARM64 NEON INT8/FP32 核心加速；並於 [`engine.rs`](../ruhi-core/src/engine.rs) 改採按需共享延遲載入倉頡、行列 30、四角號碼、日語、韓語外部 `.tsv`（未切換模式前維持輕量內建保底，同時保障 [`reverse_coach.rs`](../ruhi-core/src/reverse_coach.rs) 跨方案反查功能完整）。
   - **三平台 `lexicon_core.bin` 打包同步與 macOS 12.7.6 Monterey 相容**：更新 [`build_android.ps1`](../scripts/build_android.ps1)、[`package_linux.sh`](../scripts/package_linux.sh)、[`build_macos.sh`](../scripts/build_macos.sh)、[`Info.plist`](../ruhi-macos/Resources/Info.plist) 與 [`RuhiPreferencesWindow.swift`](../ruhi-macos/Sources/RuhiPreferencesWindow.swift)，納入 `lexicon_core.bin` 打包並將 macOS 最低系統需求由 `13.0` 調降為 `12.0`。
   - **倉頡與行列 30 語境共享、預覽一致性與萬用查字**：修復 [`cangjie/mod.rs`](../ruhi-core/src/cangjie/mod.rs) 透過 `lex.has_word()` 兼容 `mmap` 核心詞庫；將倉頡與 [`array30/mod.rs`](../ruhi-core/src/array30/mod.rs) 接軌 [`engine.rs`](../ruhi-core/src/engine.rs) 主 `TransitionEngine`、修正行列 30 預覽與空白鍵上屏一致、補齊候選 `Up`/`Down`/`PageUp`/`PageDown` 翻頁；並於 [`cangjie/table.rs`](../ruhi-core/src/cangjie/table.rs) 新增 `*`/`?` 速成萬用字元查字及於 Windows TSF [`service.rs`](../ruhi-tsf/src/service.rs) 放行組字緩衝區中之 `*`/`?`。
   - **韓語漢字詞對照、標準二套式鍵盤全端接通與詞庫擴充**：新增 [`korean/hanja.rs`](../ruhi-core/src/korean/hanja.rs)（約 200 組漢字詞）與 [`korean/dubeolsik.rs`](../ruhi-core/src/korean/dubeolsik.rs)（KS X 5002 二套式自動機，支援 `korean_2set`/`dubeolsik`/`2set` 零 ABI 切換與連音拆字），於 [`korean/mod.rs`](../ruhi-core/src/korean/mod.rs) 加入 `OnceLock` 階段選字記憶與翻頁選字，擴充 [`korean.tsv`](../ruhi_lexicon/data/korean.tsv)（+257 條），並於 [`ruhi-tsf`](../ruhi-tsf/src/service.rs)、[`ruhi-session`](../ruhi-session/src/session.rs) 與 [`ruhi-settings`](../ruhi-settings/src/main.rs) 完成 `korean_layout`（羅馬拼音 RR／標準兩式）全端設定切換。
   - **日語選字保留、階段記憶與詞庫擴充**：於 [`japanese/mod.rs`](../ruhi-core/src/japanese/mod.rs) 修復確認按鍵前重算候選覆寫預測的問題、加入 `PageUp`/`PageDown` 翻頁與 `OnceLock` 階段選字記憶，並擴充 [`japanese.tsv`](../ruhi_lexicon/data/japanese.tsv)（+305 條，合計 1,504 條有效詞條）。
   - **Linux CI 自動封裝與預發佈統一升版（`v0.9.8.12.1`）**：[`.github/workflows/linux-build.yml`](../.github/workflows/linux-build.yml) 納入 `lexicon_core.bin`／`longkan.bin` 建置與 [`package_linux.sh`](../scripts/package_linux.sh) 打包並上傳 `.tar.gz`／`.deb` 產物；跨平台統一升版為 `0.9.8`（Cargo Crates／CMake）與 `0.9.8.12.1`（Android／macOS／PKGBUILD／Windows Setup）以迎接 `v1.0.0`。
10. **`2026-12-02` `v0.9.9.12.3` Windows 正式安裝版實機精進與封裝收斂**：
   - **Inno Setup 無 BOM 寫入與雙層 BOM 防護**：[`ruhi_setup.iss`](../installer/ruhi_setup.iss) 步驟 5／5b 改用 `[System.IO.File]::WriteAllText(..., UTF8Encoding($false))` 寫出無 BOM UTF-8 並同步 [`settings_config.json`](../installer/settings_config.example.json) 之 `telemetry_consent` 與 `enable_neural_reranker`（`lambda = 4.5`、`timeout_ms = 35`）；[`service.rs`](../ruhi-tsf/src/service.rs)、[`candidate_window.rs`](../ruhi-tsf/src/candidate_window.rs) 與 [`config_sync.rs`](../ruhi-settings/src/config_sync.rs) 統一於 `serde_json::from_str` 前剝除 `\u{feff}` BOM，並補齊單元測試。
   - **Windows 隨附腳本相容性、韓文兩式 Shift 修補與零警告編譯**：[`run_reranker.ps1`](../scripts/run_reranker.ps1) 優先於 `$PSScriptRoot` 搜尋執行檔與模型、[`run_settings.ps1`](../scripts/run_settings.ps1) 移除開發機寫死路徑、[`一鍵解除安裝.ps1`](../scripts/一鍵解除安裝.ps1) 一併終止 `ruhi_reranker` 避免鎖檔；[`service.rs`](../ruhi-tsf/src/service.rs) 放行韓文兩式關閉混打時之 `Shift + 緊音/複母音`、[`candidate_window.rs`](../ruhi-tsf/src/candidate_window.rs) 正名四語右鍵韓文選單項目，並將 `evaluate_test_key_down_with_mods` 加上 `#[cfg(test)]` 達成 `ruhi-tsf --release` 零編譯警告。
11. **`2026-12-06` `v0.9.9.12.6` 新增第 11 種輸入模式 `[拼] 漢語／通用拼音`（免切換雙軌相容）**：
   - **零 COM ABI 變動雙軌拼音引擎（[`ruhi-core/src/pinyin/`](../ruhi-core/src/pinyin/mod.rs) ＋ [`lattice.rs`](../ruhi-core/src/router/lattice.rs)）**：建置 416+ 音節漢語／通用拼音表與 DP 連續音節切分器，支援兩式同句混打、`si`（`ㄙ`/`ㄒㄧ`）與 `ci`（`ㄘ`/`ㄑㄧ`）雙軌槽位交由 `ViterbiRouter`／`TransitionEngine` 語境消歧、隔音符 `'`、`ü`/`u:` 轉寫、`'` 後選填聲調 `'1..=5` 濾波，以及 `OnceLock` 旁表執行期狀態與階段選字記憶，直接共用既有 `LexiconManager` 與構式／`C6` 模型。
   - **全端與跨平台整合**：納入 `ALL_MODES` 第 11 種正式模式（ID `"pinyin"`，徽章 `"拼"`，選字鍵 `1..=9`），接通 [`ruhi-tsf`](../ruhi-tsf/src/service.rs)（選單 ID `2015`）、[`ruhi-session`](../ruhi-session/src/session.rs)、[`ruhi-settings`](../ruhi-settings/src/main.rs)、[`ruhi-linux`](../ruhi-linux/src/ruhi_fcitx5.cpp)、[`ruhi-macos`](../ruhi-macos/Sources/RuhiInputController.swift) 與 [`ruhi-android`](../ruhi-android/app/src/main/kotlin/org/ruhos/ruhi/ime/ui/SoftKeyboardLayouts.kt)，全系統版號對齊 **`0.9.9.12.6`**。
12. **`2026-12-06` `v0.9.9.12.6` 新品牌標誌、實戰語意精修暨右鍵選單深淺色主題對齊（已發布 GitHub Release `v0.9.9.12.6`）**：
   - **全平台品牌標誌更新**：自 [`LOGO.svg`](../LOGO.svg)（`#F58634`）重建 `.ico`、內嵌 RLE 圖資與 Android Vector／Adaptive Icon（[`about_dialog.rs`](../ruhi-tsf/src/about_dialog.rs)、[`ruhi-settings/src/main.rs`](../ruhi-settings/src/main.rs)）。
   - **實戰構式消歧與英文後中文句號**：[`classical_register.rs`](../ruhi-core/src/router/classical_register.rs) 新增「所以＋可以」現代否定與介面詞錨點（修正 `預設` 誤判為 `欲社`）；[`constructions.rs`](../ruhi-core/src/router/constructions.rs) 新增 `slot_d291`（修正 `並換了新…以對齊…` 暨對應護欄）；[`engine.rs`](../ruhi-core/src/engine.rs) 調整 `resolve_punctuation_char` 使英文縮寫後鍵入 `.` 輸出 `。` 並維持 `1.5`/`v0.9`/`C++` 為半形。
   - **工作列右鍵選單主題一致化**：[`candidate_window.rs`](../ruhi-tsf/src/candidate_window.rs) 之 `show_taskbar_ri_menu` 改採 `MFT_OWNERDRAW` 暨 `MENUINFO` 底色刷，完全對齊深淺色調色盤。

---

## 四、架構不變量與作業紅線（新對話必檢核）

1. **COM ABI 不變量**：嚴格禁止隨意變更 `RuhiTextService` / `RuhiEngine` / `TransitionEngine` 結構體排版（`LAYER_B_ABI_EPOCH = 2`）；跨執行緒或旁路狀態應採用 `OnceLock` 旁表索引 `cache_lm_key()` 或 `&self as *const Self as usize`。
2. **四處資料鏡像與品質閘門**：[`ruhi_lexicon/data/`](../ruhi_lexicon/data/)、[`data/`](../data/)、[`scripts/data/`](../scripts/data/) 與 [`dist/data/`](../dist/data/) 之核心詞庫、本體論與模型檔必須維持位元組一致；修改構式／詞權後必須通過 `python scripts/lint_scoring_rules.py --full`（0 違規）與 `ruhi_eval.exe --set dev --gate`（`PASS`）。
3. **本機環境工具鏈與 GUI 禁用規則**：嚴禁對 GUI 程式使用 `IsDaemon: true`；所有 `.ps1` 須保持 UTF-8 BOM 並以 Windows PowerShell 5.1 驗證語法；雲端訓練僅限 Colab H100/A100 且須於 `finally` 執行 `colab stop`（確認 `0` 活躍工作階段）。
4. **盲測紀律**：禁止以 `test.tsv` 或 `typing_tw.tsv` 作為任何微調、權重調整或超參數挑選依據。
5. **預設本機 Commit ＋ Google 雲端硬碟備份紅線**：除使用者特別請求推送至 GitHub 外，嚴禁主動執行 `git push`；所有更新版本一律於本機 `git commit` 後，建立完整 `git bundle`（`ruhi_<YYYYMMDD>_<short_hash>.bundle`）並上傳至 Google 雲端硬碟 **`RuhI`** 資料夾（ID：`1fLCxwtYrK2GEE55NlKbUyXysU7NAhfGR`）備份。

---

## 五、後續演進方向（`v0.9.9.12.6` 跨平台對齊暨 `v0.9.9.13.N` 演進規劃）

1. **Windows `v0.9.9.12.6` 暨跨平台後續釋出**：`v0.9.9.12.6` 已整合第 11 種輸入模式 `[拼] 漢語／通用拼音`，Android（[`ruhi-android/`](../ruhi-android/) ＋ [`ruhi-android-jni/`](../ruhi-android-jni/)）、Linux（[`ruhi-linux/`](../ruhi-linux/)）、macOS（[`ruhi-macos/`](../ruhi-macos/)）與 [`ruhi-session/`](../ruhi-session/) 同步對齊版號；後續規劃於 `0.9.9.13.N` 系列持續推進各平台實機打包與語音／擴充生態。
2. **Linux IBus / Settings UX 深化與 Windows 介面／功能對齊交接（`2026-12-16`）**：Linux 端已實作 `mode_switch_key`、`backspace_mode`、螢幕尺寸自動預設字級、輸入座 `⚙` 按鈕與右緣平滑左移不提早折行、128×128／48×48 PNG 圖示、跨發行版字型探勘、Wayland 最小化接力置頂、UI 縮放即時存檔、IBus 防孤立與 `ruhi_reranker` Unix 閒置退場；[`candidate_window.rs`](../ruhi-tsf/src/candidate_window.rs) 已於原始碼層級對齊輸入座圓角／分隔線視覺與右緣不提早折行，Windows 端其餘實作與編譯驗證清單詳見 [`RUHI_WINDOWS_PARITY_HANDOVER_20261216.md`](RUHI_WINDOWS_PARITY_HANDOVER_20261216.md)。
3. **社群擴充套件生態系（P2-4）與下一代模型（`C8+`）**：基於 [`extensions.rs`](../ruhi-core/src/extensions.rs) 持續擴展台語白話字／客語羅馬字等擴充套件；在維持 `35 ms` 側車延遲上限與不退步閘門之前提下，評估更長跨句脈絡與高技術文件比例語料。
4. **2026-12-16 ~ 2026-12-17 Ubuntu 週期里程碑暨 Windows 接手對齊總結**（完整編譯、測試與驗證步驟見 [`RUHI_WINDOWS_PARITY_HANDOVER_20261216.md`](RUHI_WINDOWS_PARITY_HANDOVER_20261216.md) 第 5–11 節）：
   - **跨平台架構與體驗**：完成 [`desk_ui.rs`](../ruhi-core/src/desk_ui.rs) 共用抽象層、零 Python 原生 Rust `ibus-rs` 引擎、[`atg_lib::platform`](../ruhi-settings/atg_lib/src/platform/mod.rs) OS 方言翻譯層、外部貼上與 `Shift+Tab` 全句聯合重算、`mmap_core` 跨詞查詢修復、`一一`／`更近(了)一步` 語意修正，以及 Linux `ruhi-reload`（含 GNOME 桌面捷徑）。
   - **GOLD 階層式神經架構 Stage 0–6**：實作 `GLMH0001`/`GLMF0001` 與 `GLMB0001`（`wgpu` DX12/Vulkan/Metal GPU ＋ CPU SIMD 雙後端）、`Deep-XL 105M` ＋ `BiSem-70M` 雙專家側車、`user_sem_profile.rsem` 雙層個人化自建詞庫與白話設定 UI、以及 Stage 6 Opt-In 匿名群集演化與 `OFFICIAL_MANAGED` 非破壞性接管。
   - **Windows Portable / 安裝版單一權威路徑修正（回應 `@sandcloud25` 回報）**：拔除 `config_sync.rs` 硬編碼 `C:\ATGprjs\ruhi` 回退並對齊 `ruhi-tsf/src/service.rs` 五階路徑解析（零 COM ABI 變動），同步強化 `package_release.py`、`一鍵安裝.ps1`、`一鍵解除安裝.ps1` 與 `ruhi_setup.iss` 的搬移卸載與殘留登錄碼清理。
5. **`2026-12-18` `v0.9.26.12.18` Ubuntu 接力 Android 外接鍵盤深化與三平台發佈彙整（待確認推送 GitHub）**：
   - **Android 體驗優化（`e0aa555` / `6850725`）**：加入 `DeskDisplayModeResolver`（`smallestScreenWidthDp >= 600` 或外接第二螢幕判定平板採浮動、手機自動底部停駐推擠視窗）、`DockedHardwareDeskBudgetCalculator` 嚴格 `35%` 高度封頂、`InputDeskView.applyDeskTextTypography` 共用絕對像素 `lineHeight` 與設定頁 `AndroidView(TextView)` `0.90×–1.60×` 即時行距預覽，並透過 `GSConnect` 實機於 LINE 驗證通過。
   - **Linux `gpu-wgpu` 齊步與統一發布槽整備**：[`scripts/package_linux.sh`](../scripts/package_linux.sh) 啟用 `ruhi_reranker --features gpu-wgpu`，並產出三平台完整發佈檔、`RELEASE_NOTES_v0.9.26.12.18.md` 與 `SHA256SUMS.txt` 備妥待命於 `RUHOS_SSD/releases/ruhi/v0.9.26.12.18/`。
