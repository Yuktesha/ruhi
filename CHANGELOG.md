# 如喜（RuhI）通用智慧型輸入法 — 改版說明 (Changelog)

## v0.9.261221.1 (2026-12-21) — Android 選配雙專家 GLMs 按需下載、預設僅 Wi-Fi 與雙門檻舊版自動相容

### 📱 Android 選配雙專家 GLMs（`Deep-XL 105M` L2R+R2L ＋ `BiSem-70M v3`，`versionCode = 26122101`）
- **純行程內 ARM64 NEON 雙專家推論（[`neural_reranker.rs`](ruhi-core/src/router/neural_reranker.rs)、[`session.rs`](ruhi-session/src/session.rs)）**：於全域 `OnceLock` 旁表擴充 `in_process_bisem_model` 與 `configure_in_process_from_data_dir`（嚴守零 `RuhiTextService` COM ABI 結構變動），支援免 IPC 側車於行程內直接執行雙向 `Deep-XL 105M`＋`BiSem-70M`（Top-4 Critic 評分與 `probe_slot_pos` 探針），缺檔或關閉時零崩潰卸載回退離線引擎；新增 `glm_reload_epoch` 支援下載／移除後熱重載。
- **輕量 APK 按需下載管理器（[`AndroidGlmManager.kt`](ruhi-android/app/src/main/kotlin/org/ruhos/ruhi/ime/data/AndroidGlmManager.kt)、[`RuhiPrefs.kt`](ruhi-android/app/src/main/kotlin/org/ruhos/ruhi/ime/config/RuhiPrefs.kt)、[`MainActivity.kt`](ruhi-android/app/src/main/kotlin/org/ruhos/ruhi/ime/MainActivity.kt)）**：APK 維持輕量僅內嵌 `glm_manifest.json`，新增 `INTERNET`／`ACCESS_NETWORK_STATE` 權限與「雙專家 AI 語意分析師」設定卡片，**預設僅於 Wi-Fi 環境下載**，並透過跨主機 HTTP 重導向下載至 `.part`、串流 SHA-256 校驗後原子替換與一鍵移除釋放空間。
- **雙門檻版本自動相容策略**：`min_glm_version <= 本機版本 < glm_version` 時**自動相容舊版照常運作**並溫和提示新版可選配更新；低於 `min_glm_version` 或缺檔時自動安全降級回離線核心引擎，不中斷輸入。
- **統一版號升版為 `v0.9.261221.1`**：同步更新 Windows、Linux 與 Android（`versionCode = 26122101`）顯示版號，維持 Win32 `VersionInfoVersion = 0.9.26.1221`。
- **品質驗證（Ubuntu / Linux 端）**：`lint_scoring_rules.py` **`0` 違規**、`lexicon_core.tsv` 雙份一致、`ruhi_eval --set dev --gate` **`PASS`**（CER **`3.00%`** / `1,344` 字錯 / 整句 **`77.14%`**）；Rust 測試合計 **`572 passed; 0 failed`**（`ruhi-core` `451`、`ruhi-session` `66`、`ruhi-android-jni` `2`、`ruhi-settings` `44`、`ibus-rs` `9`）；Android `:app:testDebugUnitTest`（含新增 `AndroidGlmManagerTest`）全數通過。

---

## v0.9.261221 (2026-12-21) — 統一日期版號、BiSem-70M v3、GLMs 獨立分包、跨句前文感知、純顯式個人適應暨三平台聚焦

### 🏷️ 統一顯示版號與官方三平台聚焦
- **全平台顯示版號統一為 `0.9.<YYMMDD>[.<n>]`（本次 `v0.9.261221`）**：同步更新 Windows（[`about_dialog.rs`](ruhi-tsf/src/about_dialog.rs)、[`ruhi-settings`](ruhi-settings/src/main.rs)、[`ruhi_setup.iss`](installer/ruhi_setup.iss) `VersionInfoVersion = 0.9.26.1221`）、Linux（[`PKGBUILD`](ruhi-linux/packaging/PKGBUILD)、[`ibus-rs`](ruhi-linux/ibus-rs/src/main.rs)、[`ruhi.xml`](ruhi-linux/ibus/ruhi.xml)）與 Android（[`build.gradle.kts`](ruhi-android/app/build.gradle.kts) `versionCode = 26122100`，並於 [`MainActivity.kt`](ruhi-android/app/src/main/kotlin/org/ruhos/ruhi/ime/MainActivity.kt) 改由 `PackageManager` 動態讀取版號）。
- **官方支援範圍收斂為 Windows、Linux、Android 三平台**：封存並移除歷史 macOS/Swift 原型，全線聚焦三大正式維護平台。

### 🧠 BiSem-70M v3、Phase D 規則大瘦身與 GLMs 獨立分包
- **部署 `BiSem-70M v3`（`w = 0.08`）暨 `RNC1` `[SPAN]`／短代詞重排**：強化跨句代詞共指（`他/她/牠/它`、Binding-B 三代詞、`他們/牠們`、伴隨寵物賓語護欄與歐漢邊界 `[SPAN]` 消歧），同時完成 Zero-Leakage `v4` 資料管線與防猴子 5 道閘門驗證腳本（生產線嚴守實測最佳之 `v3`）。
- **Phase D 消融守門規則大瘦身**：安全退役 85 條冗餘規則／轉移／線索表（淨減 `-3,502` 行，`dev` GPU CER 由 `1.66%` 降至 `1.61%`，`p50` 延遲 `-27.8%`）。
- **雙專家 GLMs 獨立分包（`glm-v1.0.0`）與按需下載**：將約 `270.94 MB` 跨平台共用權重檔（`rlnm_zh_tw.bin`、`rlnm_zh_tw_r2l.bin`、`bisem_zh_tw.glmb`）與主程式解耦，發布包預設改為輕量版並隨附最新 [`glm_manifest.json`](ruhi_lexicon/data/glm_manifest.json)，僅於全新安裝缺檔或版本過舊時經使用者同意下載；同步新增跨平台漫遊 USB 啟動器（[`package_portable_usb.py`](scripts/package_portable_usb.py)）與雲端漫遊架構規格。

### 🌐 跨句前文感知、純顯式個人語意適應與泛語言同碼詞網格
- **跨平台游標前文感知（`set_surrounding_prefix`）**：打通 Core（[`neural_reranker.rs`](ruhi-core/src/router/neural_reranker.rs)）、Linux IBus / Fcitx5（[`sys_ffi.rs`](ruhi-linux/ibus-rs/src/sys_ffi.rs)、[`main.rs`](ruhi-linux/ibus-rs/src/main.rs)、[`ruhi_fcitx5.cpp`](ruhi-linux/src/ruhi_fcitx5.cpp)）、Windows TSF（[`edit_session.rs`](ruhi-tsf/src/edit_session.rs) 以原生 COM `ITfRangeGetTextVtbl` 零 ABI 變動讀取前文）與 Android IME（`getTextBeforeCursor(96, 0)`）。
- **純顯式改選本地個人適應（[`cache_lm.rs`](ruhi-core/src/router/cache_lm.rs)）**：新增多字對照項 `P`、雙字前後文 `L2`/`R2`、同儕競爭閘門、`EDGE_TOTAL_CLAMP = 24.0`、跨句前文回退、一鍵反轉與被動送出防護（避免「以及 → 已極」被動污染），並新增 `enable_recent_cache` 開關。
- **泛語言同碼詞網格（Phase 0–2）暨雙語／構式修正**：實作 `Amad ⇄ A沒` 雙線性上下文仲裁與 `↓` 候選、`F2A`／`Fmad` 防吞字、句首 `們/門` 護欄、離合動賓中插雙向橋接、Q 鍵單字切片崩潰修復、Win11 記事本 `OnKeyUp` 單按 Shift 切換、[`rejected_readings.tsv`](ruhi_lexicon/data/rejected_readings.tsv) 攔截古籍動詞破音 `衣(ㄧˋ)`（根治「編譯 → 編衣」，完整保留 `衣錦還鄉` 等成語）。

### 🖥️ Linux / Android 輸入座體驗精進
- **Linux**：輸入座支援高度上限捲動與焦點防誤清守護，同步啟用 `gpu-wgpu`（Vulkan）重排側車。
- **Android**：新增目標 App 感知顯示模式、智慧送出按鍵策略與候選詞列頭碼即時翻頁／滑動手勢。

### 🧪 `v0.9.261221` 品質驗證總結（Ubuntu / Linux 端）
- **靜態與詞庫驗證**：`lint_scoring_rules.py` **`0` 違規**、雙份 `lexicon_core.tsv` 位元組完全一致、`ruhi_eval --set dev --gate` **`PASS`**（離線 CER **`2.9963%`** / `1,344` 字錯 / 整句命中 **`77.14%`**，`2,808 / 3,640`，較基準淨減 `-222` 字錯）。
- **自動化單元測試（Rust 合計 `568 passed; 0 failed`）**：`ruhi-core --lib` **`450 passed; 0 failed; 9 ignored`**（單執行緒 48 音節基準 **`20.126 ms < 55.0 ms`**）、`ruhi-session --lib` **`65 passed; 0 failed`**、`ruhi-settings` **`44 passed; 0 failed`**（`37 lib + 5 main + 2 ruhi_backup`）、`ibus-rs` **`9 passed; 0 failed`**。

---

## v0.9.26.12.18 (2026-12-18) — GOLD 雙專家神經架構、Stage 5/6 個人與群集活詞庫、原生 `ibus-rs` 暨 Windows Portable 單一權威路徑

### 🧠 GOLD 階層式神經架構（Stage 0–4：`Deep-XL 105M` ＋ `BiSem-70M` 雙專家）
- **跨平台 GPU / CPU 雙後端推論（[`glmh.rs`](ruhi-core/src/router/glmh.rs)、[`rlnm_gpu.rs`](ruhi-core/src/router/rlnm_gpu.rs)、[`glmb.rs`](ruhi-core/src/router/glmb.rs)、[`glmb_gpu.rs`](ruhi-core/src/router/glmb_gpu.rs)）**：導入 `GLMH0001`/`GLMF0001` 與 `GLMB0001` 容器格式，並以 `--features gpu-wgpu` 支援 Windows DX12 / Vulkan、Linux Vulkan 與純 Rust CPU SIMD 無感回退。
- **雙專家側車與協定擴展（[`ruhi_reranker.rs`](ruhi-core/src/bin/ruhi_reranker.rs)、[`neural_reranker.rs`](ruhi-core/src/router/neural_reranker.rs)）**：主評分專家升級為雙向 **`Deep-XL 105M`**（L2R + R2L），並搭配 **`BiSem-70M`** 語意／詞性專家執行非同步 `RNP1 → RNP2` (`ProbeSlotPos`) 探針；Windows 發布包與熱重載流程同步納入 `bisem_zh_tw.glmb`。

### 📚 Stage 5/6 雙層自建詞庫與 Opt-In 群集演化
- **人機分離個人語意圖譜（[`user_sem_profile.rs`](ruhi-core/src/router/user_sem_profile.rs)、[`ruhi-settings`](ruhi-settings/src/main.rs)）**：以隱藏二進位 `user_sem_profile.rsem`（`RSEM0001`）搭配極簡 `user_dict.tsv` 實現漸進式詞性收斂、代詞指代自洽、公眾人物語域與白話設定介面（含嚴格 Opt-In 維基百科簡介帶入，絕不儲存原始句子）。
- **Opt-In 匿名群集演化與 `OFFICIAL_MANAGED` 非破壞性接管（[`crowd_evolution.rs`](ruhi-core/src/router/crowd_evolution.rs)、[`aggregate_crowd_lexicon.py`](scripts/aggregate_crowd_lexicon.py)）**：預設離線，主動啟用後僅匯出已收斂公共詞抽象分布（私人關係詞 100% 攔截）；官方詞庫收錄後以標記接管而不擅刪本機詞庫。

### 🖥️ 跨平台輸入座、零 Python `ibus-rs` 與語意精修
- **純 Rust 輸入座抽象層與原生 IBus（[`desk_ui.rs`](ruhi-core/src/desk_ui.rs)、[`ruhi-linux/ibus-rs`](ruhi-linux/ibus-rs/Cargo.toml)）**：抽出跨平台輸入座調色盤、定位幾何、拖曳狀態機與 `DeskViewModel`，新增零 Python 依賴之 `ibus-engine-ruhi` 與 `ruhi-reload` 自助熱重載腳本；統一貼上漢字自動推斷音節與 `Shift+Tab` 手動斷詞全句聯合重算。
- **核心查詢與構式修正（[`manager.rs`](ruhi-core/src/lexicon/manager.rs)、[`constructions.rs`](ruhi-core/src/router/constructions.rs)、[`engine.rs`](ruhi-core/src/engine.rs)）**：升級 `mmap_core` 跨詞查詢為 `for_each_bopomofo_match`，修正鄰接「一一」變調碰撞與「更近(了)一步」距離語境，並補齊 `[組織／委員會] + 的 + 常委` 屬格構式。

### 🪟 Windows Portable 單一權威路徑、卸載清理與測試修復
- **單一五階設定路徑解析與安裝防呆（[`config_sync.rs`](ruhi-settings/src/config_sync.rs)、[`service.rs`](ruhi-tsf/src/service.rs)、[`package_release.py`](scripts/package_release.py)、[`一鍵安裝.ps1`](scripts/一鍵安裝.ps1)、[`一鍵解除安裝.ps1`](scripts/一鍵解除安裝.ps1)、[`ruhi_setup.iss`](installer/ruhi_setup.iss)）**：移除硬編碼開發路徑回退，Portable 壓縮包具象化初始設定檔，安裝／搬移／解除安裝徹底反註冊舊版 DLL 並清理殘留 `CLSID`／`TIP`／`Assemblies`／`SortOrder` 機碼。
- **Windows 測試修復（[`glmb.rs`](ruhi-core/src/router/glmb.rs)）**：修正 `test_glmb0001_synthetic_q8_and_q4k_roundtrip_and_checksum` 在覆寫損毀位元組前先 `drop(model)` 釋放 `Mmap` 映射，消除 Windows 錯誤碼 `1224`。

### 📱 Android 外接鍵盤底部固定停駐與所見即所得行距微調（`versionCode = 18`）
- **手機／平板自動偵測與獨立選擇（[`DeskPositionCalculator.kt`](ruhi-android/app/src/main/kotlin/org/ruhos/ruhi/ime/ui/DeskPositionCalculator.kt)、[`RuhiPrefs.kt`](ruhi-android/app/src/main/kotlin/org/ruhos/ruhi/ime/config/RuhiPrefs.kt)、[`RuhiInputMethodService.kt`](ruhi-android/app/src/main/kotlin/org/ruhos/ruhi/ime/service/RuhiInputMethodService.kt)）**：以 `smallestScreenWidthDp >= 600` 或外接第二螢幕（如 DeX）自動辨識平板／大螢幕，預設模式切換為 `auto`（手機自動採底部停駐固定區域推擠視窗、平板與大螢幕自動採游標浮動），並於偏好設定提供 4 項獨立切換與一次性升級遷移。
- **方案 B 精簡待機＋最高螢幕 35% 封頂（[`InputDeskView.kt`](ruhi-android/app/src/main/kotlin/org/ruhos/ruhi/ime/ui/InputDeskView.kt)）**：外接鍵盤於底部停駐時僅維持單行微狀態列保留視野，組字與候選字區動態分配並嚴格限制於螢幕高度 `35%` 以內（`DockedHardwareDeskBudgetCalculator`），超長內容於內部捲動，不遮擋通訊／編輯視窗原文。
- **組字區行距自訂與 100% 所見即所得預覽（[`InputDeskView.kt`](ruhi-android/app/src/main/kotlin/org/ruhos/ruhi/ime/ui/InputDeskView.kt)、[`MainActivity.kt`](ruhi-android/app/src/main/kotlin/org/ruhos/ruhi/ime/MainActivity.kt)）**：抽離共用 `applyDeskTextTypography` 精準設定 `TextView.lineHeight`（停用 `includeFontPadding` 與 `isFallbackLineSpacing`），提供 `0.90× ～ 1.60×`（每階 `5%`，預設 `1.15×`）滑桿微調，並以真正 `AndroidView(TextView)` 驅動設定頁即時預覽；Android 單元測試 **59 passed; 0 failed**。

### 🧪 `v0.9.26.12.18` 雙系統品質驗證總結
- **跨平台全套測試與閘門通過**：`lint_scoring_rules.py` **`0` 違規**、雙份 `lexicon_core.tsv` 位元組完全一致；Windows 端 `ruhi-tsf` **`50 passed; 0 failed`**；Ubuntu 端實測 `ruhi-core --lib` **`418 passed; 0 failed; 9 ignored`**、`ruhi-core --features gpu-wgpu --lib glmb` **`3 passed; 0 failed`**、`ruhi-session --lib` **`49 passed; 0 failed`**、`ruhi-settings` **`35 passed; 0 failed`**、`ibus-rs` **`5 passed; 0 failed`**、`ruhi-android` **`59 passed; 0 failed`**（Ubuntu／Android 合計 **569 passed**）、`ruhi_eval --set dev --gate` **`PASS`**（離線 CER `3.09%` / `1,387` 字錯 / 整句 `76.46%`）。

## v0.9.26.12.16 (2026-12-16) — Linux UX 深化、Windows 輸入座視覺與螢幕邊緣對齊暨 Android 可旋轉鍵盤完善

### 🐧 Linux IBus / Wayland 與偏好設定中心精進
- **中英／模式切換觸發鍵與倒退鍵三段設定（[`ruhi-core`](ruhi-core/src/engine.rs)、[`ruhi-session`](ruhi-session/src/session.rs)、[`ibus_engine_ruhi.py`](ruhi-linux/ibus/ibus_engine_ruhi.py)、[`ruhi-settings`](ruhi-settings/src/main.rs)）**：新增 `mode_switch_key`（預設 `capslock_and_long_shift` 支援 350ms Shift 長按克服遠端／VNC 無法擷取 CapsLock、或切回純 `capslock`／單按 `shift` 放行原生大小寫），與 `backspace_mode`（`three_tier` 預設三段式／`char` 新酷音刪字／`phonetic` GBoard 純刪注音碼），透過 `OnceLock` 旁表維持零 COM ABI 變動。
- **跨發行版字型探勘與設定中心 Wayland 單一實體接力（[`theme_engine.rs`](ruhi-settings/atg_lib/src/theme_engine.rs)、[`ruhi-settings/src/main.rs`](ruhi-settings/src/main.rs)）**：於 `configure_cjk_fonts` 加入 `RUHI_CJK_FONT` 環境變數、`fc-match`／`fc-list`（含 `.ttc` face index）與 cross-distro 字型目錄掃描，徹底根除 Fedora／舊版 Linux 方塊字；修正 UI 縮放即時同步寫回 `settings_config.json`（解決重開卡住 200% 問題），新增 Wayland 最小化／遮擋接力置頂協議、`.with_app_id("ruhi-settings")` 與 RI＋齒輪專屬 Dock 圖示。
- **懸浮輸入座邊界與資源守護**：修正輸入座依全螢幕可用寬度計算折行並於右側邊緣平滑左移、首次啟動依螢幕解析度智慧推算預設字級、補齊 `⚙` 設定按鈕與 128×128 / 48×48 PNG 圖示、加入 IBus `PR_SET_PDEATHSIG` 孤立守護與 `ruhi_reranker` Unix `--idle-timeout` 閒置自動退場。

### 🪟 Windows TSF 輸入座視覺、觸發模式與背景服務對齊
- **螢幕右緣不提早折行與圓角質感對齊（[`candidate_window.rs`](ruhi-tsf/src/candidate_window.rs)）**：移除游標靠右時過度收窄每行字數上限之計算，改依完整工作區可用寬度計算並由邊緣夾制平滑左推；啟用 Win11 DWM 圓角（`DWMWCP_ROUND`），移除雙層巢狀內框改採優雅 1px 香檳金分隔線、圓角候選高亮與圓角狀態膠囊（`插入/覆蓋`、`半/全＋模式`）。
- **零 COM ABI 變動旁表實作 `mode_switch_key` 與 `backspace_mode`（[`service.rs`](ruhi-tsf/src/service.rs)、[`candidate_window.rs`](ruhi-tsf/src/candidate_window.rs)）**：新增 `capslock_and_long_shift`（350ms Shift 長按防誤觸／防重複）、`capslock` 與 `shift`（短按切換且放行原生 CapsLock）；串通 `VK_BACK` 至核心 `three_tier` / `char` / `phonetic` 三段刪字模式，並同步更新 `InitMenu`／右鍵選單動態熱鍵提示與「模式切換觸發鍵」子選單。
- **初回安裝預設範本與 Named Pipe 閒置退場（[`installer/`](installer/config.example.json)、[`ruhi_reranker.rs`](ruhi-core/src/bin/ruhi_reranker.rs)）**：對齊首次安裝外觀預設值（`32/24/95/30`）與預設模式鍵；Windows `ruhi_reranker.exe` 補齊 `--idle-timeout` Named Pipe 自動安全退場。
- **Windows 端實機驗證通過**：`ruhi-core` **`396 passed; 0 failed; 9 ignored`**、`ruhi-tsf` **`49 passed; 0 failed`**（COM ABI Hash `4856998415342727162` 零變動）、`ruhi-settings` **`25 passed; 0 failed`**、`package_release.py` PE 導入表零 `comctl32.dll` 靜態依賴，並完成 `hot_reload.ps1` 免登出全進程熱切換。

### 📱 Android 可旋轉鍵盤、防誤觸與轉向保留組字精進
- **螢幕旋轉保留組字與防誤觸校正（[`ForcedRotationHelper.kt`](ruhi-android/app/src/main/kotlin/org/ruhos/ruhi/ime/ui/ForcedRotationHelper.kt)、[`TouchErrorCorrector.kt`](ruhi-android/app/src/main/kotlin/org/ruhos/ruhi/ime/ui/TouchErrorCorrector.kt)、[`RuhiInputMethodService.kt`](ruhi-android/app/src/main/kotlin/org/ruhos/ruhi/ime/service/RuhiInputMethodService.kt)）**：修復直橫向旋轉時 IME 生命週期重置導致未決組字清空的問題，補強懸浮輸入座邊界計算與虛擬鍵盤滑動／觸控防誤觸校正（`versionCode = 17`、`versionName = "0.9.26.12.16"`）。

---

## v0.9.26.12.14 (2026-12-14) — Windows + Linux (IBus/Fcitx5) + Android 三平台同步發布、Linux 浮動三層輸入座、九宮格運算子對齊暨 GOLD 持續學習整合

### 🖥️ Linux 三層浮動輸入座（IBus ＋ Fcitx5 雙前端）與 Ubuntu 獨立建置封裝
- **Linux IBus 三層浮動輸入座與黑金主題一致化（[`ibus_engine_ruhi.py`](ruhi-linux/ibus/ibus_engine_ruhi.py)、[`ruhi-session`](ruhi-session/src/session.rs)）**：補齊預編輯輸入座視窗（目前模式徽章、已確認前文、未決碼、候選詞與反查提示），套用與 Windows / Android 一致之黑曜石—琥珀金主題。
- **跨平台編輯與輸入座救援一致化（[`ruhi-session`](ruhi-session/src/session.rs)、[`ruhi_fcitx5.cpp`](ruhi-linux/src/ruhi_fcitx5.cpp)、[`service.rs`](ruhi-tsf/src/service.rs)）**：統一逐詞／逐字游標移動與刪除、中英標點與句中編輯體驗；支援輸入座異常鎖定救援（`Ctrl+L` / `Ctrl+Z`）與選字操作一致化（`Enter` 加詞、`Shift+Enter` 抑制內建詞、`Shift+Tab` 斷詞）。
- **Linux 雙前端發布封裝升級（[`scripts/package_linux.sh`](scripts/package_linux.sh)、[`.github/workflows/linux-build.yml`](.github/workflows/linux-build.yml)）**：正式支援單一套件同時提供 IBus 與 Fcitx5 雙前端封裝，產出 `.tar.gz`、`.deb` 與自動驗證產物，並徹底隔離本機個人詞庫與執行期紀錄。
- **Ubuntu 原生 Android 編譯腳本（[`scripts/build_android.sh`](scripts/build_android.sh)）**：在 Linux 上可直接從 `lexicon_core.tsv` 生成 `lexicon_core.bin`、同步 12 份資產並透過 `cargo-ndk` + Gradle 產出 16 KB 分頁對齊之 ARM64 APK（本版 `versionCode = 16`, `versionName = "0.9.26.12.14"`）。

### 🧠 核心精進：GOLD 情節記憶、`user_lora.gllr` 自動持久化、龍龕新族與九宮格符號一致化
- **GOLD 持續學習管線接通（[`gold_lm.rs`](ruhi-core/src/router/gold_lm.rs)）**：將 L1 即時情節聯想記憶與 `user_lora.gllr` 自動持久化正式接入 `record_correction`；同步修復 `ruhi-core` 測試旁表於物件釋放（`Drop`）時之清理。
- **龍龕部件融合擴充（[`ruhi-session`](ruhi-session/src/session.rs)、[`longkan.tsv`](ruhi_lexicon/data/longkan.tsv)）**：新增「林 ＋ 風 ➔ 飆／檒」等家族構件融合規則，強化 `Shift + 方向鍵 + Tab` 事後部件融合體驗。
- **九宮格運算子 `+-*/.` 跨平台半形一致化（[`ruhi-session`](ruhi-session/src/session.rs)、[`ibus_engine_ruhi.py`](ruhi-linux/ibus/ibus_engine_ruhi.py)、[`ruhi_fcitx5.cpp`](ruhi-linux/src/ruhi_fcitx5.cpp)、[`service.rs`](ruhi-tsf/src/service.rs)）**：修復輸入座含未送出文字時九宮格 `+` `-` `*` `/` `.` 漏字問題，確保一律留駐輸入座並以半形輸入，不干擾標準大千與四角號碼快捷。

### ☁️ 跨平台版號統一與 GitHub Actions 多平台自動發布
- **全平台顯示版號統一為 `0.9.26.12.14`**：對齊 Windows Setup（[`ruhi_setup.iss`](installer/ruhi_setup.iss)）、`about_dialog`、`ruhi-settings`、macOS `Info.plist`（`CFBundleVersion = 16`）、Linux `PKGBUILD`／`ruhi.xml`／IBus 及 Android（`versionCode = 16`, `versionName = "0.9.26.12.14"`）。
- **GitHub Actions 雲端雙平台發布流水線（[`.github/workflows/release.yml`](.github/workflows/release.yml)）**：整合 Windows（Inno Setup `.exe` ＋ `.zip`）與 Linux（IBus/Fcitx5 `.tar.gz` ＋ `.deb`）雙工作流程，並於雲端自動下載與 SHA-256 校驗 `ngram_zh_tw.bin` 暨雙向 `rlnm_zh_tw*.bin` 模型，一鍵匯總發布至 GitHub Releases。
- **Linux 本機驗證通過（合計 `458 passed; 0 failed`）**：`lint_scoring_rules.py` **`0` 違規**、雙份 `lexicon_core.tsv` 位元組完全一致、`ruhi-core --release --lib` **`394 passed; 0 failed; 9 ignored`**、`ruhi-session --release` **`41 passed; 0 failed`**、`ruhi-settings` **`23 passed; 0 failed`**、`ruhi_eval --set dev --gate` **`PASS`**（離線 CER **`3.09%`** / `1,387` 字錯 / 整句 **`76.46%`**，`2,783 / 3,640`）。

---

## v0.9.9.12.10 (2026-12-10) — 緊急修復標準大千注音聲調鍵誤觸數字結算（「我」變「窩3」）、通用自動辨識模式暨 GOLD v2.4.0 持續學習核心整合

### 🛠️ 緊急修正：標準大千注音（`standard`）三聲／聲調數字鍵誤拆為字面數字
- **問題根因**：於 `v0.9.9.12.6` 之 Windows TSF 按鍵前置處理（[`ruhi-tsf/src/service.rs`](ruhi-tsf/src/service.rs)）中，數字插入前置結算邏輯 `digit_consolidate` 未排除標準大千模式，導致輸入 `j` (`ㄨ`) + `i` (`ㄛ`) 後按下三聲鍵 `3` (`ˇ`) 時，TSF 搶先將未決音節以一聲結算為「窩」並清空音節狀態機，使後續 `'3'` 直接以字面輸出而成為「窩3」（二聲 `6`、四聲 `4`、輕聲 `7` 亦受影響）。
- **修正內容**：於 `digit_consolidate` 完整納入標準大千與通用自動模式大千偵測排除（`!is_std_or_auto_std && !is_auto_probe_std_digit`），並於 `ruhi-tsf` 新增涵蓋 `standard`（混打啟用／關閉）與 `auto` 模式之 [`test_tsf_standard_daqian_ji3_wo_no_digit_split_261210`](ruhi-tsf/src/service.rs) 端對端回歸測試，確保 `j+i+3` 穩定組出「我」且整句多聲調連打零異常。

### ✨ 第十二模式「通用自動辨識」暨跨標點語意／GOLD v2.4.0 持續學習核心整合
- **通用自動辨識模式（`auto` 徽章「通」）與無切換混打強化**：支援零設定自動辨識許氏雙拼、標準大千注音、日文羅馬字與純英文詞彙，並修補通用模式下先打中文接歐文詞彙（如 `ruhi`）之緩衝保留與大小寫顯示、雙字感嘆詞跨標點／句首語境辨識（`嗯`／`恩`）、以及多音節詞與俗字精修。
- **GOLD v2.4.0 三層持續學習標準程式庫整合（[`generated_gold_continual_lm.rs`](ruhi-core/src/router/generated_gold_continual_lm.rs)、[`gold_lm.rs`](ruhi-core/src/router/gold_lm.rs)）**：於 `GoldSemanticAnalyst` 接入 L1 即時情節聯想記憶（`EpisodicMemory`）與 L2 附 SHA-256 校驗碼之持久化 LoRA 封裝（`GLLR0001`），維持 `ruhi-tsf` Layer-A COM ABI 佈局零變動。

---

## v0.9.9.12.6 (2026-12-06) — 第十一種輸入模式「漢語／通用拼音」免切換雙軌混打暨全端整合

### 🔤 全新第十一種輸入模式：`[拼] 漢語／通用拼音`（免切換雙軌相容）
- **核心拼音模組與動態規劃音節切分（[`ruhi-core/src/pinyin/`](ruhi-core/src/pinyin/mod.rs)、[`lattice.rs`](ruhi-core/src/router/lattice.rs)）**：
  - 建立涵蓋 416+ 漢語音節之漢語拼音與通用拼音對照表（[`table.rs`](ruhi-core/src/pinyin/table.rs)），完整支援兩者混打（如 `zhongwen`／`jhongwun` 同句混打、`jyu/cyu/syu`、`nyu/lyu`、`-iou/-uei/-uen` 與無聲母/零聲母音節），其中僅 `si`（`ㄙ`/`ㄒㄧ`）與 `ci`（`ㄘ`/`ㄑㄧ`）兩組音節跨軌重疊，於 [`LatticeDAG::build_dag_from_pinyin_slots`](ruhi-core/src/router/lattice.rs) 自動以多基底槽位送入 `ViterbiRouter` 與 `TransitionEngine` 依前後語境消歧（如 `sihuan` ➔ `喜歡`、`sikao` ➔ `思考`、`cishi` 同時提供 `辭世`/`其實` 並支援階段選字記憶置頂）。
  - [`segmenter.rs`](ruhi-core/src/pinyin/segmenter.rs) 支援連續無間隔拼音 DP 切分（最少音節數＋平方長度優先）、未決前綴保留（`pending_tail`）、隔音符 `'`（如 `xi'an`）、選填顯式聲調濾波（`'1..=5` 如 `si'4`）及 `ü`／`u:` 正規化。
  - 透過 `OnceLock<Mutex<HashMap<usize, ...>>>` 旁表索引 `engine.symbol_tree_key()` 管理執行期緩衝與階段記憶，**零 `RuhiEngine`／`TransitionEngine`／`RuhiTextService` COM ABI 結構變動**（並於 `reset_buffer()` 與 `ruhi_engine_destroy()` 自動釋放清理）。
- **全端與跨平台整合（Windows TSF／`ruhi-session`／`ruhi-settings`／Linux／macOS／Android／文件）**：
  - 註冊為 [`ALL_MODES`](ruhi-core/src/engine.rs) 第 11 種正式模式（ID `"pinyin"`，徽章 `"拼"`，名稱 `"漢語／通用拼音"`，置於 `"et26"` 與 `"japanese"` 之間，預設 `1..=9` 選字鍵），同步更新 Windows TSF 右鍵選單（命令 ID `2015`）與組字／標點／退格／Blank 結算管線（[`service.rs`](ruhi-tsf/src/service.rs)、[`candidate_window.rs`](ruhi-tsf/src/candidate_window.rs)）。
  - 於偏好設定中心 [`ruhi-settings`](ruhi-settings/src/main.rs) 將「漢語／通用拼音」自歐亞譜系樹預留槽位正式掛載為可用模式，並於 [`ruhi-session`](ruhi-session/src/session.rs)、[`ruhi-linux`](ruhi-linux/src/ruhi_fcitx5.cpp)、[`ruhi-macos`](ruhi-macos/Sources/RuhiInputController.swift) 與 [`ruhi-android`](ruhi-android/app/src/main/kotlin/org/ruhos/ruhi/ime/ui/SoftKeyboardLayouts.kt) 補齊設定選項與 QWERTY 軟鍵盤格局。
- **全新品牌標誌更新（[`LOGO.svg`](LOGO.svg)、[`about_dialog.rs`](ruhi-tsf/src/about_dialog.rs)、[`ruhi-settings/src/main.rs`](ruhi-settings/src/main.rs) 與 Android 圖示）**：
  - 依新版 `#F58634`（`evenOdd` 幾何筆畫）`LOGO.svg` 重建多解析度 Windows `.ico`（`assets/ruhi.ico`）、`512×512` 預覽圖、`128×128` 內嵌 RLE 圖資，以及 Android Vector／Adaptive Icon（`ic_ruhi_logo.xml`、`ic_launcher_foreground.xml`、`mipmap-*`）。
- **實戰語意構式精修、英文後中文句號規則與工作列右鍵選單主題一致化**：
  - **文言／現代白話邊界精修（[`classical_register.rs`](ruhi-core/src/router/classical_register.rs)）**：於自動偵測增列「所以＋可以」現代白話否定條件與軟體介面詞錨點（`預設`、`勾選`、`點選` 等）並收斂 `X 可 X` 對稱偵測，根治「所以可以預設勾選此項？」誤入文言而錯選 `欲社`／`此像`。
  - **四維構式新增 `slot_d291`（[`constructions.rs`](ruhi-core/src/router/constructions.rs)）**：新增 `並換了` vs `病患了`（精準比對輕聲 `˙ㄌㄜ`，同時保護 `病患需要`／`病患了解`）、`換了新` vs `換了心`（中英名詞 `LOGO` 斷詞處選 `新`，保護 `變了心`／`傷了心`／`死了心`）、`對齊` vs `對＋其`（保護 `對其進行`）、目的連詞 `以對齊` vs 完成體 `已對齊完畢`；並補齊標準大千與許氏雙拼驗證測試 `test_live_six_fixes_standard_and_hsu_261206`。
  - **混合全形標點對英文結尾 `.` 輸出句號 `。`（[`engine.rs`](ruhi-core/src/engine.rs)）**：調整 `resolve_punctuation_char` 在 `halfwidth_punct_mode == "fullwidth"` 下緊鄰英文縮寫／單字（如 `APP`）按 `.` 輸出全形句號 `。`，同時完整維持小數與版號（`1.5`、`v0.9`）及工程連接符號（`C++`、`R&D`、`UTF-8`、`TCP/IP`）為半形。
  - **右下角工作列右鍵選單深淺色一致化（[`candidate_window.rs`](ruhi-tsf/src/candidate_window.rs)）**：重構 `show_taskbar_ri_menu` 為自繪主題化選單（`PopupMenuThemePalette` ＋ `RuhIPopupMenuHost` ＋ `MENUINFO` 底色刷），與候選窗及「關於如喜」同步套用 `#1E1E22` 深色／`#F7F5F0` 淺色調色盤與翠玉綠高亮。
- **版本號對齊 `v0.9.9.12.6` 暨全套品質閘門通過（435 passed; 0 failed）**：
  - Crates／CMake 維持 `0.9.9`，顯示與各平台封裝版號統一升版為 **`0.9.9.12.6`**（Windows Setup / `about_dialog` / `ruhi-settings` / macOS `Info.plist` / Linux `PKGBUILD` / Android `versionCode = 14`, `versionName = "0.9.9.12.6"`）。
  - 全套驗證：`lint_scoring_rules.py --full` **`0` 違規**（`70,494` 行）、`ruhi-core --release --lib` **`342 passed; 0 failed; 9 ignored`**＋整合測試 **`4 passed; 0 failed; 1 ignored`**（含 `test_array_collision_audit_and_auto_handover_delivery_261019`、拼音雙軌測試與雙鍵盤實戰迴歸測試）、`ruhi-tsf --lib` **`42 passed; 0 failed`**（`--release` **`0` 警告**）、`ruhi-session` **`25 passed; 0 failed`**、`ruhi-settings` **`22 passed; 0 failed`**、`ruhi-android-jni` `cargo check` **`0` 錯誤**、`ruhi_eval --set dev --gate` **`PASS`**（離線 CER `3.09%` / `1,387` 字錯 / 整句 `76.46%`，無任何迴歸）。

---

## v0.9.9.12.3 (2026-12-03) — Windows 正式安裝版先行發布：BOM 雙層防護、安裝目錄腳本相容、韓文兩式 Shift 修補與零編譯警告封裝

### 🛡️ 全新安裝設定檔 UTF-8 BOM 根治與雙層防護
- **Inno Setup 無 BOM UTF-8 寫出暨雙檔同步（[`ruhi_setup.iss`](installer/ruhi_setup.iss)）**：將安裝後步驟 5／5b 由會附加 UTF-8 BOM 的 PowerShell 5.1 `Set-Content -Encoding UTF8` 改為 `[System.IO.File]::WriteAllText(..., New-Object System.Text.UTF8Encoding($false))` 寫出無 BOM UTF-8，並同步寫入 [`settings_config.json`](installer/settings_config.example.json) 之 `ai_and_privacy.telemetry_consent` 與 `grammar.enable_neural_reranker`（含 `neural_reranker_lambda = 4.5`、`neural_reranker_timeout_ms = 35`）。
- **TSF 與設定中心解析端自動剝除前導 BOM（[`service.rs`](ruhi-tsf/src/service.rs)、[`candidate_window.rs`](ruhi-tsf/src/candidate_window.rs)、[`config_sync.rs`](ruhi-settings/src/config_sync.rs)）**：所有讀取外部 `config.json`／`settings_config.json` 並呼叫 `serde_json::from_str` 處統一執行 `.trim_start_matches('\u{feff}')`，並於 `ruhi-tsf` 與 `ruhi-settings` 新增含 `\u{feff}` BOM 讀取／寫回單元測試，杜絕回退預設值。

### 🪟 Windows 安裝目錄腳本相容、韓文兩式修補與零警告清理
- **隨附 PowerShell 腳本安裝目錄優先搜尋**：[`run_reranker.ps1`](scripts/run_reranker.ps1) 優先於 `$PSScriptRoot` 搜尋 `ruhi_reranker.exe` 與 `data\rlnm_zh_tw.bin` 再回退開發目錄；[`run_settings.ps1`](scripts/run_settings.ps1) 移除寫死開發機路徑；[`一鍵解除安裝.ps1`](scripts/一鍵解除安裝.ps1) 同步終止 `ruhi_reranker` 進程避免解除安裝時鎖檔（全數維持 UTF-8 BOM 並通過 PS 5.1 語法檢核）。
- **韓文兩式關閉「英數混打」時保留 `Shift + 緊音/複母音`（[`service.rs`](ruhi-tsf/src/service.rs)）**：將韓文模式且啟用 KS X 5002 兩式直打納入 `is_shift_upper_bypass_mode`，確保 `!is_mixed` 時按 `Shift + Q/W/E/R/T/O/P` 正確進入 `KoreanEngine` 組成緊音與複母音，並補上單元測試。
- **右鍵選單四語正名與 `ruhi-tsf` 零編譯警告（[`candidate_window.rs`](ruhi-tsf/src/candidate_window.rs)、[`service.rs`](ruhi-tsf/src/service.rs)）**：更新繁中／英／日／韓右鍵選單韓文項目名稱為涵蓋羅馬拼音與標準兩式之命名，並為僅供測試呼叫之 `evaluate_test_key_down_with_mods` 標註 `#[cfg(test)]`，達成 `cargo build --release --manifest-path ruhi-tsf\Cargo.toml` 零警告編譯。

### 📦 發布策略與全套驗證數據
- **先行發布 Windows 正式安裝版（2026-12-03）**：統一升版為 `0.9.9`（Crates／CMake）與 `0.9.9.12.3`（顯示與封裝版號）；於 GitHub 先行發布 Windows x64 Inno Setup 安裝版（`RuhI_Setup_v0.9.9.12.3.exe`）、可攜版（`RuhI_v0.9.9.12.3_Windows_x64.zip`）暨完整原始碼，Android、macOS、iOS 與 Linux 留待後續逐步釋出。在全平台正式安裝版齊備並穩定邁向 `v1.0.0` 前，後續版本將維持以 `0.9.10`～`0.9.999` 編號逐步推進。
- **全套驗證通過（413 passed; 0 failed）**：`lint_scoring_rules.py --full` **`0` 違規**（`70,257` 行）、`ruhi-tsf --lib` **`36 passed; 0 failed`**（含 COM ABI 佈局不變性檢查）、`ruhi-settings` **`12 + 2 passed; 0 failed`**、`ruhi-session` **`23 passed; 0 failed`**、`ruhi-core --release --lib` **`336 passed; 0 failed; 9 ignored`**、`ruhi-core --release` 整合測試 **`4 passed; 0 failed; 1 ignored`**、`ruhi-android-jni` `cargo check` **`0` 錯誤**。

### 🌱 初心與長期技術願景：邁向匿名群集自主演化的智慧輸入法
- **核心理念**：透過匿名網路串聯具備本機 AI 語意分析師模型的如喜節點，以群集運算與群眾真實使用回饋，持續自主演化出更貼近語境的智慧輸入法。
- **現已奠定之四塊關鍵地基**：
  1. **可審查、可證偽的符號化知識交換**：以形式化構式規則、詞素標籤與受限權重（$|\text{bonus}| \le 35$）的 Tailcat 規則包作為交換單元，取代不透明的黑箱梯度聚合，確保每筆提案皆可檢驗、重現與回退。
  2. **本機零迴歸驗證沙盒**：仰賴確定性的 Viterbi 詞網格解碼與規範檢核器（`lint_scoring_rules.py`），每個節點皆能獨立驗證外部規則是否造成既有語境退化。
  3. **隱私優先的資料邊界**：透過 `ZeroPiiPrivacyFilter` 確立「擊鍵永不離機、僅提煉去識別化語意對照」的防線，保障個人書寫隱私。
  4. **純 Rust 跨平台端側推論核心**：以 `ruhi-core`、`ruhi-session` 與純 CPU INT8 雙向神經重排器（`ruhi_reranker`），驗證高效能端側運算無須依賴雲端伺服器即可穩定運行。
- **待成熟的後續拼圖（預估三至五年內逐步成形）**：消費級裝置高算力 NPU 與低位元量化小型語言模型（SLM）普及、匿名網路抗投毒與分散式零迴歸複驗共識（Byzantine Fault Tolerance），以及具數學隱私保證之差分隱私（Differential Privacy）與安全多方聚合機制。
- **結語**：`v0.9.9.12.3` 是將純粹、可靠且值得信賴的輸入法種子播進真實世界的第一步；待端側算力與社群節點逐步匯聚，如喜已建置好的語言學沙盒與規則協議，將順理成章承接這份願景。

---

## v0.9.8.12.1 (2026-12-01) — `v1.0.0` 前導預發佈版：核心 `1.81%` 突破、`mmap` 索引、NEON 加速與非注音全引擎升級

### 🎯 語意精度、`RLXC0001` 唯讀 `mmap` 與跨平台效能在架構上大幅精進
- **`dev.tsv` 雙向神經 CER 推進至 `1.81%`（整句命中 `85.58%`）**：補齊 52 筆缺失詞條與 20 筆偏低權重詞條，擴充詞素本體論第 78–80 類與 [`constructions.rs`](ruhi-core/src/router/constructions.rs)／[`discourse_reranker.rs`](ruhi-core/src/router/discourse_reranker.rs)，`dev.tsv` 離線 CER 降至 **`3.09%`**（`1,387` 錯字）、雙向神經降至 **`1.81%`**（`814` 錯字、`tech_doc` 降至 `3.57%`）。盲測集維持 `v0.9.7.11.29` 凍結基準以待 `v1.0.0` 終檢。
- **唯讀 `mmap` 核心詞庫索引（[`mmap_core.rs`](ruhi-core/src/lexicon/mmap_core.rs) ＋ [`ruhi_lexbin.rs`](ruhi-core/src/bin/ruhi_lexbin.rs)）**：跨 Windows／Unix 建置 `RLXC0001` `lexicon_core.bin`（`228,143` 筆詞條、`28,783,580` 位元組），大幅降低記憶體佔用與冷啟動延遲，且維持與 TSV 模式 0 字錯差異等價；同步納入 Android、Linux 與 macOS 打包腳本。
- **AArch64 NEON SIMD 與五張冷門碼表零 ABI 延遲載入**：[`rlnm.rs`](ruhi-core/src/router/rlnm.rs) 加入 ARM64 NEON INT8/FP32 運算核心；[`engine.rs`](ruhi-core/src/engine.rs) 改採按需共享延遲載入倉頡、行列 30、四角號碼、日語、韓語外部詞表，未切換前保持輕量啟動且完整保障 [`reverse_coach.rs`](ruhi-core/src/reverse_coach.rs) 跨方案反查。

### 🧩 非注音與日韓多語引擎全方位進化（零 COM ABI 異動）
- **倉頡／速成與行列 30**：接軌主 [`TransitionEngine`](ruhi-core/src/engine.rs) 語境共現排序、透過 `lex.has_word()` 相容 `mmap` 詞庫、統一行列 30 預覽與空白鍵上屏一致、補齊候選 `Up`/`Down`/`PageUp`/`PageDown` 翻頁；倉頡新增 `*`/`?` 速成萬用字元查字（並於 Windows TSF [`service.rs`](ruhi-tsf/src/service.rs) 放行組字緩衝中之 `*`/`?`）。
- **韓文輸入法（[`korean/`](ruhi-core/src/korean/)）**：新增 [`hanja.rs`](ruhi-core/src/korean/hanja.rs) 約 200 組漢字詞轉換、[`dubeolsik.rs`](ruhi-core/src/korean/dubeolsik.rs) 韓國國家標準 KS X 5002 兩式直打狀態機（支援 `Shift` 緊音與連音拆字）、`OnceLock` 階段選字記憶與詞庫擴充（+257 條），並於 `ruhi-settings` 介面開通羅馬拼音 RR 與標準兩式直打切換開關。
- **日文輸入法（[`japanese/mod.rs`](ruhi-core/src/japanese/mod.rs)）**：修復確認按鍵前重算候選覆寫預測之問題、新增 `PageUp`/`PageDown` 翻頁與 `OnceLock` 階段選字記憶，並擴充 [`japanese.tsv`](ruhi_lexicon/data/japanese.tsv)（+305 條，合計 1,504 條有效詞條）。

### 📦 跨平台封裝、macOS 12.0+ 與 Android / Linux CI 自動化
- **Android 導覽列 `WindowInsets` 邊界修補**：修正 [`SoftKeyboardView.kt`](ruhi-android/app/src/main/kotlin/org/ruhos/ruhi/ime/ui/SoftKeyboardView.kt) 與 [`RuhiInputMethodService.kt`](ruhi-android/app/src/main/kotlin/org/ruhos/ruhi/ime/service/RuhiInputMethodService.kt) Edge-to-Edge 初始化底排按鍵裁切與安全邊距同步問題。
- **macOS 12.0 Monterey+ 相容**：調降最低系統需求由 `13.0` 至 `12.0`，修正 [`RuhiPreferencesWindow.swift`](ruhi-macos/Sources/RuhiPreferencesWindow.swift) 視窗環境開關相容性。
- **Linux CI 自動封裝**：[`.github/workflows/linux-build.yml`](.github/workflows/linux-build.yml) 正式納入 `lexicon_core.bin`/`longkan.bin` 建置與 [`package_linux.sh`](scripts/package_linux.sh) 打包，自動上傳 `.tar.gz` 與 `.deb` 發布產物。

---

## v0.9.7.11.29 (2026-11-29) — 跨平台預發佈版：語意精度突破、近期頭碼、Android 全功能、Linux Fcitx5 與 macOS InputMethodKit

### 🎯 語意精度與 `tech_doc`／跨詞指代全面提升（開發集 CER **`2.02%`** / 整句完全命中 **`83.79%`**）
- **詞彙、詞素本體論與跨子句指代精進**：
  - 擴充 [`morpheme_ontology.json`](ruhi_lexicon/data/morpheme_ontology.json) 第 78／79 類詞素分類並強化 `tech_doc` 專業術語詞彙與構式，同時優化繫詞判斷與跨子句第三人稱代詞（`他／它／她／牠`）指代消歧。
  - 四處資料鏡像（[`ruhi_lexicon/data/`](ruhi_lexicon/data/)、[`data/`](data/)、[`scripts/data/`](scripts/data/)、[`dist/data/`](dist/data/)）位元組完全同步凍結（`lexicon_core.tsv` `8,192,020` 位元組、`morpheme_ontology.json` `65,647` 位元組、`rlnm_zh_tw.bin` / `rlnm_zh_tw_r2l.bin` `22,847,208` 位元組、`ngram_zh_tw.bin` `52,783,272` 位元組）。
- **完整開發集與凍結單次盲測終檢成績（詳見 [`RUHI_V1_BENCHMARK_REPORT.md`](docs/RUHI_V1_BENCHMARK_REPORT.md)）**：
  - **`dev.tsv`**（3,640 句／44,855 字）：離線基準 `--gate PASS` 降至 **`3.30%` CER**（`1,478` 字錯、整句命中 **`75.08%`** = `2,733 / 3,640`、`unreachable = 0`、`p50 = 7.544 ms / p95 = 20.320 ms / p99 = 34.570 ms`）；雙向神經（`C6-L2R-32k + C6-R2L-32k`, `λ = 4.5`）降至 **`2.02%` CER**（`907` 字錯，較離線淨減 **`-571`** 字錯／相對降幅 **`38.63%`**、較 `v0.9.6.11.26` 再減 **`-42`** 字錯），整句完全命中 **`83.79%`**（`3,050 / 3,640`；五大文體：`civic_public 1.43% [145]`、`daily_dialogue 1.64% [149]`、`literary_narrative 2.05% [167]`、`moe_idiom_context 1.24% [122]`、`tech_doc 4.24% [324]`）。
  - **內部盲測 `test.tsv`**（1,560 句／19,058 字）：離線 `4.30%`（`819` 字錯、`68.53%` = `1,069 / 1,560`）➔ 雙向神經 **`2.58%` CER**（`492` 字錯、整句命中 **`79.42%`** = `1,239 / 1,560`，較離線淨減 **`-327`** 字錯／相對降幅 **`39.93%`**、較 `v0.9.6.11.26` 再減 **`-3`** 字錯；五大文體：`civic_public 1.26% [53]`、`daily_dialogue 1.86% [75]`、`literary_narrative 3.30% [114]`、`moe_idiom_context 1.95% [80]`、`tech_doc 5.22% [170]`）。
  - **外部盲測 `typing_tw.tsv`**（4,256 句／48,911 字）：離線 `9.01%`（`4,406` 字錯、`45.47%` = `1,935 / 4,256`）➔ 雙向神經 **`6.10%` CER**（`2,982` 字錯、整句命中 **`58.06%`** = `2,471 / 4,256`，較離線淨減 **`-1,424`** 字錯／相對降幅 **`32.32%`**；分項：`wikilivres 6.81% [768]`、`wikipedia 4.28% [1,029]`、`wikisource 8.74% [1,185]`）。
  - **側車延遲與全倉測試**：`ruhi_reranker --bench --threads 8`（`mode = bidirectional | max_trie_nodes = 200 | workers = 8 | n = 14`）實測 `p50 = 12.55 ms / p95 = 31.27 ms / max = 31.27 ms`（`#8 prefix-kv-cache` `1.26x` 加速、`max_drift = 0.00e0`）；全倉檢核 `lint_scoring_rules.py --full` **`0` 違規**（`70,109` 行）、`ruhi-core --release --lib` **`317 passed; 0 failed; 9 ignored`**、`ruhi-tsf --lib` **`33 passed; 0 failed`**、`ruhi-android-jni` **`16 passed; 0 failed`**、`ruhi-settings` **`10 + 2 passed; 0 failed`**、`atg_lib` **`26 passed; 0 failed`**。

### 🧠 即時近期記憶＋二字詞以上頭碼展開與歐文偏好學習
- **近期片語即時頭碼記憶**：自動記錄近期送出之二字詞以上詞組並生成注音聲母頭碼映射，搭配 `[↑頭碼]` 捷徑即時展開常用片語。
- **Android 手機鍵盤輸入修正**：修復手機端輸入 `xcm` 與單獨聲母／韻母時之狀態機鎖死問題，確保注音與雙拼序列流暢解碼。
- **歐文偏好自動記憶（`user_western_prefs.json`）**：新增歐文變音／重音正字首選記憶，重複選用後自動提升排名（例如 `nmsk` ➔ `Namaskára`）。

### 📱 Android 全功能正式版（[`ruhi-android/`](ruhi-android/) ＋ [`ruhi-android-jni/`](ruhi-android-jni/)）
- **軟硬雙組態與摺疊機自適應**：外接實體鍵盤與螢幕虛擬鍵盤支援各自獨立設定組態，並針對摺疊螢幕機型（如 Galaxy Z Flip 5）提供展開／摺疊幾何佈局自適應。
- **完整輔助工具面板與品牌識別**：內建九宮格數字鍵盤、方向游標編輯盤、隱私剪貼簿歷史面板、原生 Emoji／顏文字面板、`[↑頭碼]` 捷徑與 `RI` 如喜品牌標誌。

### 🧩 P2-4 四層宣告式擴充執行期掛載（[`extensions.rs`](ruhi-core/src/extensions.rs)）
- **執行期熱掛載與切換**：完成零 COM ABI 變動之擴充套件載入、驗證與執行期切換管線，並隨附 `vi-telex`（越南語 Telex）、`fr-azerty`（法語 AZERTY）與 `shape-demo`（字形碼示範）三類正式範例套件（詳見 [`ruhi_lexicon/data/extensions/README.md`](ruhi_lexicon/data/extensions/README.md)）。

### 🖥️ 跨平台 `ruhi-session` C-ABI、Linux `fcitx5-ruhi` 與 macOS `RuhI.app` 預發佈支援
- **統一跨平台工作階段核心（[`ruhi-session/`](ruhi-session/)）**：建立純 Rust 跨平台輸入工作階段核心與統一 C-ABI（[`ruhi_session.h`](ruhi-session/include/ruhi_session.h) ＋ [`RuhiSessionBridge.swift`](ruhi-session/include/RuhiSessionBridge.swift)），為 Android JNI、Linux 與 macOS 提供一致的組字狀態、候選詞快照與組態存取介面。
- **Linux `fcitx5-ruhi` 原生引擎（[`ruhi-linux/`](ruhi-linux/)）**：新增 Fcitx5 5.1+ 模組 `ruhi.so`（[`ruhi_fcitx5.cpp`](ruhi-linux/src/ruhi_fcitx5.cpp)）搭配 Unix Domain Socket 離線神經重排側車 `ruhi_reranker`，並提供 `CMakeLists.txt` 與 Arch Linux `PKGBUILD` 封裝腳本。
- **macOS `RuhI.app` 原生輸入法（[`ruhi-macos/`](ruhi-macos/) ＋ [`scripts/build_macos.sh`](scripts/build_macos.sh)）**：基於 `InputMethodKit`（`RuhiInputController`、`RuhiCandidatePanel` 與 SwiftUI 偏好設定視窗）實作 macOS 13.0+ 輸入法套件，搭配支援 Universal Binary（`arm64` + `x86_64`）與 `.app`／`.zip`／`.pkg` 之自動化建置封裝流程。

### 📖 跨平台《完整使用者手冊》、桌機字型修正與雙平台速查入口
- **官方手冊與雙平台速查**：正式收錄《[完整使用者手冊](docs/USER_MANUAL.md)》，彙整 Windows 與 Android 雙平台安裝、全輸入方案速查與快捷鍵說明。
- **桌機梵巴與天城體字型修補**：修正 Windows 桌機候選窗／狀態欄之 IAST 梵巴轉寫變音符號與天城體（Devanagari）字型顯示回退問題。

---

## v0.9.6.11.26 (2026-11-26) — 61 歲生日特別版：雙向神經重排極致校準、異體雙寫記憶與 P2-4 擴充基礎架構

### 🎂 開發集 CER 降至 **`2.12%`**（`949` 錯字 / `83.10%` 全對）、盲測 `test.tsv` 相對降錯 **`40.15%`**（`2.60%` / `495` 錯字）
- **雙向神經推論優化與 D2-B 基線修補（[`rlnm.rs`](ruhi-core/src/router/rlnm.rs)、[`neural_reranker.rs`](ruhi-core/src/router/neural_reranker.rs)、[`ruhi_reranker.rs`](ruhi-core/src/bin/ruhi_reranker.rs)）**：
  - 保留精確介面 `score_candidates_trie` / `score_candidates_bidirectional` 零變更以維持奇偶與回歸測試，新增共用無分歧主幹（strict common trunk > 0）LM-Head 剪枝路徑 `score_candidates_trie_fast_relative` 與 `score_candidates_bidirectional_fast`，相較精確分數維持候選間相對差 `< 1e-4` 等價性。
  - 修補 D2-B 多島重組二次打分基準：由 2 候選同一 `pair_refs` 呼叫回傳之 `scores[0]` 與 `scores[1]` 執行相對優劣比較，消除與 Pass-1 候選集合規模不同之常量偏移風險。
  - 經 `ruhi_reranker --bench --threads 8` 實測：`max_trie_nodes = 200` 為 `p50 = 11.66 ms` / `p95 = 32.27 ms` / `max = 32.27 ms`（`#8` 前文 KV 快取 `1.32x` 加速、`max_drift = 0.00e0`）；240 節點預算實測達 `33.42 ms` 未低於 `28 ms` 安全上限，審慎維持 `DEFAULT_MAX_TRIE_NODES = 200`。
- **異體雙寫自動記憶開關（`variant_prefs.json`）與「正寫」詞庫補齊**：
  - 於 [`lexicon_core.tsv`](ruhi_lexicon/data/lexicon_core.tsv) 與 [`data/lexicon_core.tsv`](data/lexicon_core.tsv) 同步補齊 `正寫 (ㄓㄥˋ ㄒㄧㄝˇ, 310)`，雙檔 SHA-256 完全一致，`lint_scoring_rules.py --full` 維持 `0` 違規。
  - 新增 [`variant_prefs.rs`](ruhi-core/src/router/variant_prefs.rs) 並於 [`viterbi.rs`](ruhi-core/src/router/viterbi.rs)、[`engine.rs`](ruhi-core/src/engine.rs)、[`service.rs`](ruhi-tsf/src/service.rs) 與 [`config_sync.rs`](ruhi-settings/src/config_sync.rs)／[`main.rs`](ruhi-settings/src/main.rs) 完成前後端與偏好設定中心 `rud()` 介面整合；採 `OnceLock` 旁表索引 `cache_lm_key()` 嚴守零 COM ABI 結構變動，支援 `general`（一般自動學習）、`official_tw`（中華民國公文書正寫偏好：`臺北／臺灣／公佈` 等 `19` 組無歧義雙寫詞對）與 `custom`（手動自訂），並涵蓋姓氏與人名語境保護與神經重排後覆寫防護。
- **`KNOWN_HARD_CASES.md` 12 項微弱差距案例雙向神經盤點與 P2-4 擴充載入器**：
  - 新增 [`test_v0961126_known_hard_cases_bidirectional_audit`](ruhi-core/src/engine.rs) 並於 [`KNOWN_HARD_CASES.md`](docs/KNOWN_HARD_CASES.md) 增補第 6 節：雙向 `C6-L2R-32k + C6-R2L-32k`（`λ = 4.5`）將 12 項薄邊際案例由離線 `1 / 12` 提升至 **`7 / 12` 通過**（含 Stage B2 全部 `3 / 3` 與 Phase 1D 4 例）。
  - 新增 [`extensions.rs`](ruhi-core/src/extensions.rs)（零外部依賴 `manifest.toml` 解析、三類 FSM 原型 `SyllabicCombinator`／`CodeTableShape`／`TokenizingLexeme`、路徑穿越防護與多根目錄探索）與 [`ruhi_lexicon/data/extensions/README.md`](ruhi_lexicon/data/extensions/README.md)。
- **`C7` 平衡語料（209.94M 字元）接續訓練與晉升閘門把關**：
  - 串流彙整 `C6`（171.65M 字）與可商用台灣維基百科（`35.00M`）／維基新聞（`3.29M`）為 `22,261,725` 句段／`209,944,176` 字元（嚴格經 `TaiwanPurityFilter` 與 `eval_hashes.txt` 去重），於本機 RTX 5070 Ti 完成 L2R／R2L 各 `12,000` 步熱啟動接續訓練；因開發集 `C7` 精確全對句數較 `C6` 少 `8` 句（`3,017` vs. `3,025`，`947` vs. `949` 錯字），嚴守「不退步」閘門而維持 `C6` 作為正式模型釋出。
- **全面測試與單次盲測成績**：
  - 品質檢核：`ruhi-core --lib` **`308 passed; 0 failed; 9 ignored`**、`ruhi-tsf --lib` **`31 passed; 0 failed`**、`ruhi-settings` **`10+1 passed; 0 failed`**、`dev --gate` **`PASS`**（`1,537 / 44,855 = 3.43%`、`fixed=11, broken=0`）、開發集雙向重排 **`949 / 44,855 (2.12% CER)`**／**`3,025 / 3,640 (83.10%)`**。
  - **內部盲測 `test.tsv`**（1,560 句／19,058 字）：離線 `827 / 19,058 (4.34% CER, 68.27%)` ➔ 雙向神經 **`495 / 19,058 (2.60% CER, 79.29% = 1,237 / 1,560)`**，較離線淨減 **`-332` 字錯（相對降幅 `40.15%`）**、較 `v0.9.6` 再減 **`-90` 字錯**。
  - **外部開放盲測 `typing_tw.tsv`**（4,256 句／48,911 字）：離線 `4,406 / 48,911 (9.01% CER, 45.47%)` ➔ 雙向神經 **`2,983 / 48,911 (6.10% CER, 58.04% = 2,470 / 4,256)`**，淨減 **`-1,423` 字錯（相對降幅 `32.30%`）**。

## v0.9.6.4 (2026-11-26) — 雙向（L2R + R2L）神經重排與 Top-8 後綴 Trie 級聯架構

### 🧠 開發集神經重排錯字再降 **`-93` 字**（`2.40% ➔ 2.19%`、`984` 錯字），整句完全命中率躍升至 **`82.80%`**（`3,014 / 3,640` 句）
- **`C6-R2L-32k` 逆向伴隨神經語言模型訓練與部署**：
  - 使用 `C6` 同源超純淨多領域台灣正體語料反轉行內字序並維持 `64` 行跨句逆序脈絡（`18,661,133` 句段／`171,653,218` 字元），於 Google Colab A100 以 `batch_size = 128`、`cold_start_ratio = 0.50` 完成 `32,000` 步預訓練並匯出 `rlnm_zh_tw_r2l.bin`（`22,847,208` 位元組、`payload_fnv64 = 0xae811525a1c68037`、`SHA-256 = A53FB9ECFF2258B4E06E939B0FE7E3F59CA078C0A1C21D8459E2C0EFF3C6B6DA`）；訓練後已執行 `colab stop` 釋放遠端運算個體（`0` 活躍工作階段）。
  - 同步更新 [`.gitignore`](.gitignore) 與 [`package_release.py`](scripts/package_release.py)（支援隨附封裝選配 `rlnm_zh_tw_r2l.bin`）。
- **單一執行緒池 Top-8 / 120 節點後綴 Trie 級聯混合（[`neural_reranker.rs`](ruhi-core/src/router/neural_reranker.rs) / [`ruhi_reranker.rs`](ruhi-core/src/bin/ruhi_reranker.rs)）**：
  - 實作 `score_candidates_bidirectional` 與前文長度自適應權重混合（無前文冷啟動 `R2L = 0.50`、具前文 `R2L = 0.35`）。
  - 為避免長句尾字變異造成反轉後綴 Trie 失去字首共享而拉升尾端延遲，設計單一 8 執行緒池**兩段式級聯策略**：先由 L2R 完成全數入圍候選評分，再僅針對「首選＋依 L2R 分數由高至低挑選之 `Top-8` 候選（`MAX_R2L_CANDS = 8`）並受 `MAX_R2L_TRIE_NODES = 120` 後綴節點上限約束」執行 R2L 評分，未進入級聯的長尾候選則依已評分集合之 `mean_delta` 平移校準分數。
  - 同步於 [`neural_reranker.rs`](ruhi-core/src/router/neural_reranker.rs) 與 [`config_sync.rs`](ruhi-settings/src/config_sync.rs) 將預設側車逾時由 `25 ms` 調升為 **`35 ms`**，並於 [`ruhi_eval.rs`](ruhi-core/src/bin/ruhi_eval.rs) 新增 `--neural-rerank-r2l` / `--no-r2l` 參數及於 [`ruhi_reranker.rs`](ruhi-core/src/bin/ruhi_reranker.rs) 新增 `--model-r2l` / `--no-r2l` 參數。
- **開發集 `dev.tsv` 與側車效能實測**：
  - **純 Rust 雙向級聯神經重排（`lambda = 4.5`）**：錯字降至 **`984 / 44,855`（`2.19%` CER）**，較 `v0.9.6.3` 淨減 **`-93`** 字錯、較離線基準（`1,551`）淨減 **`-567`** 字錯（相對降幅 **`36.56%`**）；整句完全命中率躍升至 **`82.80%`**（**`3,014 / 3,640` 句**，較 `v0.9.6.3` 淨增 **`+68`** 句；五大文體錯字數：`civic_public = 155`、`daily_dialogue = 149`、`literary_narrative = 175`、`moe_idiom_context = 135`、`tech_doc = 370`）。
  - **側車推論基準（`ruhi_reranker --bench --threads 8`）**：`mode = bidirectional`、`workers = 8`、`n = 14` 全量實測 **`p50 = 10.84 ms` / `p95 = 27.59 ms` / `max = 27.59 ms`**（`#8` 27 字跨句前文快取 `1.26x` 加速、`max_drift = 0.00e0`）。
  - **完整品質驗證**：離線品質閘門 `dev --gate` **`PASS`**（`1,551 / 44,855 = 3.46%`、`2,697 / 3,640 = 74.09%`）；`ruhi-core --lib` **`288 passed; 0 failed; 9 ignored`**（含 `test_bidirectional_blend_weights_and_real_model_if_present_261126`）、`ruhi-tsf --lib` **`31 passed; 0 failed`**、`ruhi-settings` **`9+1 passed; 0 failed`**、`lint_scoring_rules.py --full` **`0` 違規**。

---

## v0.9.6.3 (2026-11-26) — 純淨多領域重訓練神經重排（`C6-L2R-32k`）與 `lambda = 4.5` 校準

### 🧠 開發集神經重排錯字再降 **`-77` 字**（`2.57% ➔ 2.40%`、`1,077` 錯字），整句完全命中率突破 **`80.93%`**
- **Wave A (`v0.9.6.1`, `af5f29c`) ＋ Wave B (`v0.9.6.2`, `c33ef0b`) 前導演進**：
  - Wave A 新增神經重排後之 `cache_lm` 個人糾正保護與文件主題爆發性快取 `topic_cache`、`48` 字元跨句前文實體指代追蹤，以及連字詞網格對齊最佳化（開發集神經 `1,168` 字錯 / `2.60%`）。
  - Wave B 完成現代台灣網路與科技未登錄詞（OOV）探勘與基準詞權校準，將核心詞庫由 `226,938` 筆擴充並精煉為標準台灣詞條（離線品質閘門降至 `1,551` 字錯 / `3.46%`、神經重排 `1,154` 字錯 / `2.57%` / `2,906` 句 `79.84%`）。
- **Wave C 判別式對照實證檢驗與路線收斂**：
  - 於 [`ruhi_eval.rs`](ruhi-core/src/bin/ruhi_eval.rs) 新增 `--dump-train-nbest` 匯出真實 Viterbi 多樣化困難負樣本，並於本機 RTX 5070 Ti 實測 4 組 Listwise 交叉熵＋Forward KL 微調（`C1: 1,152`、`C2: 1,166`、`C3: 1,180`、`C4 [40% ODC 領域均衡]: 1,173`）；實證確認小型 22.59M 字元模型於判別式微調後皆在 `literary_narrative`（`+6..+13`）與 `moe_idiom_context`（`+6..+12`）產生機率校準漂移，故不採用判別式權重。
- **`C6-L2R-32k` 超純淨多領域生成式重訓練與 `lambda = 4.5` 預設校準（本版正式定案）**：
  - 自組 **171,653,218** 清潔字元／`18,661,133` 句段（`208,975,484` 詞元）超純淨多領域台灣正體語料（`taiwan-style-quality` `90.00M` ＋ `fineweb_tw` `41.50M` ＋ `ivod + tw_ly` `24.10M` ＋ `tw_reasoning + tw_law` `16.05M`，**完全剔除機器翻譯 COCO 圖說**），以 `40%` `<bos>` 冷啟動切片於本機 RTX 5070 Ti 完成 `32,000` 步預訓練並匯出 `rlnm_zh_tw.bin`（`22,847,208` 位元組、`payload_fnv64 = 0x6901f0ff1187b536`、`SHA-256 = E95B54D166E89E5853EEA3949EBC0F3B4966416579A3C79F59BF8B7EEF250EB6`）。
  - 依 `lambda` 掃描實測結果，將 [`neural_reranker.rs`](ruhi-core/src/router/neural_reranker.rs)、[`ruhi_eval.rs`](ruhi-core/src/bin/ruhi_eval.rs) 與 [`config_sync.rs`](ruhi-settings/src/config_sync.rs) 之預設混合權重由 `6.0` 校準為 **`4.5`**，並同步將 `cache_scale` 重校準為 `((eff_lambda - 1.0) * 0.75).clamp(0.0, 3.0)`，確保於 `lambda = 4.5` 下個人手動糾正仍具備完整保護力（通過 [`test_wave_a_v0961_topic_cross_sentence_and_cache_protection_e2e`](ruhi-core/src/engine.rs)）。
  - **開發集 `dev.tsv`**（3,640 句／44,855 字）：離線品質閘門 **`1,551`** 字錯（`3.46%`、`PASS`、`broken = 0`）；神經重排降至 **`1,077`** 字錯（**`2.40%` CER**，較 `v0.9.6.2` 淨減 **`-77`** 字錯、較離線基準淨減 **`-474`** 字錯／相對降幅 **`30.56%`**），整句完全命中率躍升至 **`80.93%`**（**`2,946 / 3,640` 句**，較 `v0.9.6.2` 淨增 **`+40`** 句；五大文體：`civic_public = 165 [1.63%]`、`daily_dialogue = 150 [1.65%]`、`literary_narrative = 204 [2.51%]`、`moe_idiom_context = 148 [1.50%]`、`tech_doc = 410 [5.37%]`）。
  - **側車推論基準（`ruhi_reranker --bench --threads 8`）**：`n = 14` 全量實測 `p50 = 7.49 ms` / `p95 = 18.07 ms` / `max = 18.07 ms`（`#8` 前文快取 `1.40x` 加速、`max_drift = 0.00e0`）。
  - **完整品質驗證**：`ruhi-core --lib` **`287 passed; 0 failed; 9 ignored`**、`person_names_and_y_cases` `4 passed; 0 failed; 1 ignored`、`ruhi-tsf --lib` `31 passed; 0 failed`、`ruhi-settings` `9+1 passed; 0 failed`、`lint_scoring_rules.py --full` **`0` 違規**。

---

## v0.9.6 (2026-11-25) — 跨句語境、多樣化重組神經重排與實境構式修復（Stage D1–D4；為 v1.0.0 預留後續升級空間）

### 🎯 精度躍升：開發集 CER `2.92% ➔ 2.60%`、內部盲測相對降錯 `29.60%` ＋ 六項實境構式消歧
- **Stage D1（跨句前文 KV 快取與七特徵融合器）**：
  - 於 [`neural_reranker.rs`](ruhi-core/src/router/neural_reranker.rs) 與 [`engine.rs`](ruhi-core/src/engine.rs) 維護不改變 COM ABI（`LAYER_B_ABI_EPOCH = 2`）之已送出前文旁表（上限 `48` 字元，遇段末標點自動清除），並於 [`rlnm.rs`](ruhi-core/src/router/rlnm.rs) `RlnmKvCache` 實作前綴 KV 快取命中／填充，數值誤差維持 `max_drift = 0.00e0`。
  - 透過 5 折交叉驗證（5-Fold OOF CV）擬合七特徵融合獎勵 `structural_fusion_bonus`（含詞數、單字數、最低／平均詞權對數、語篇指代變動與神經分數），無須變動 Named Pipe 協定即抑制誤改並提升短語區辨力。
- **Stage D2（前後向多樣化繞道注入與不相交多島重組）**：
  - 於 [`viterbi.rs`](ruhi-core/src/router/viterbi.rs) 實作 $O(E)$ 反向動態規劃逐字位繞道候選提取 `solve_diverse_nbest_paths_with_prefix`，將 `dev.tsv` N-Best Oracle CER 推進至 **`0.93%`（整句上界命中率 `91.35%`）**；離線路徑維持既有 Top-16 路徑（品質閘門 0 迴歸）。
  - 於 [`neural_reranker.rs`](ruhi-core/src/router/neural_reranker.rs) 新增不相交多島並聯重組 `try_build_disjoint_multi_island_recombination`，突破組合空間上限，使 `dev.tsv` 端到端 CER 降至 `2.73%`（`1,225` 字錯）。
- **Stage D3–D4（模型對比、解除 `lambda` 先驗錨定與實境六句消歧修復）**：
  - 擴充 [`train_neural_reranker.py`](scripts/train_neural_reranker.py) 支援同音競爭對比排序微調並於本機 RTX 5070 Ti 執行實證比較；解除原先 `lambda = 2.25` 先驗錨定後，保留既有 C5 模型（`0E4F45...`）並將預設混合權重定案為 **`lambda = 6.0`**（設定滑桿範圍調整為 `0.10–10.00`）。
  - 依實境輸入回饋於 [`lexicon_core.tsv`](ruhi_lexicon/data/lexicon_core.tsv) 補齊 `網紅`、`九合一`、`觀選`、`一家親`、`所欲` 等 5 筆標準詞彙，並於 [`constructions.rs`](ruhi-core/src/router/constructions.rs) 補齊關係子句 `文句 vs. 文具`、`是＋越來越`、`超越／跨越＋世代`（含 `超＋越` 拆詞防護）、`所欲長在` 與 `兩岸／喊＋一家親` 等有界（`|score| <= 35`）構式，全數通過純離線雙鍵盤與神經 `lambda = 6.0` 雙軌測試（[`test_live_typing_six_cases_and_contrastives_261125`](ruhi-core/src/engine.rs)）。
  - **開發集 `dev.tsv`**（3,640 句／44,855 字）：離線品質閘門維持 `3.49%`（`1,565` 字錯、`PASS`、`broken = 0`）；神經重排 CER 由 `v0.9.5` **`2.92%`** 進一步降至 **`2.60%`**（**`1,168` 字錯**，較離線基準淨減 **`-397` 字錯／相對降幅 `25.37%`**），整句完全命中率升至 **`79.73%`**（`2,902 / 3,640` 句）。
  - **單次盲測 `test.tsv`**（1,560 句／19,058 字，於 `7dcdb24` 執行）：CER 由離線基準 `4.36%`（`831` 字錯）降至 **`3.07%`**（**`585` 字錯**，淨減 **`-246` 字錯／相對降幅 `29.60%`**），整句完全命中率 **`68.14% ➔ 75.96%`**（McNemar $\chi^2 = 66.55, p = 3.449 \times 10^{-16}$）。
  - **單次外部盲測 `typing_tw.tsv`**（4,256 句／48,911 字，於 `7dcdb24` 執行）：CER 由離線基準 `9.01%`（`4,408` 字錯）降至 **`7.08%`**（**`3,462` 字錯**，淨減 **`-946` 字錯／相對降幅 `21.46%`**），整句完全命中率 **`45.49% ➔ 54.39%`**。
  - **推論基準（`ruhi_reranker --bench --threads 8`）**：`n = 14` 全量實測 `p50 = 8.02 ms / p95 = 18.90 ms / max = 18.90 ms`（`#8` 前文快取 `1.09x` 加速、`max_drift = 0.00e0`）。

---

## v0.9.5 (2026-11-25) — 選配輕量神經重排首發里程碑（正式 v1.0.0 將續推 Stage D1–D4 精進）

### 🧠 選配純 Rust 離線輕量神經重排（`RLNM0001`）、長句自適應 `K=32` 與顯著精度躍進
- **純 Rust INT8 離線因果字元 Transformer（`RuhI-CharLM-v1` / `RLNM0001`，`21.79 MB`）**：
  - 實作 [`rlnm.rs`](ruhi-core/src/router/rlnm.rs)、[`neural_reranker.rs`](ruhi-core/src/router/neural_reranker.rs) 與獨立單例側車 [`ruhi_reranker.exe`](ruhi-core/src/bin/ruhi_reranker.rs)：以樹狀共前綴批次 GEMM（AVX-512F 4x4 / AVX2+FMA 2x4 ＋無鎖自旋池）搭配 Named Pipe 本地通訊與 `CREATE_NO_WINDOW` 按需自動啟動、`25 ms` 硬逾時自動降級回退，嚴格保持 COM ABI（`LAYER_B_ABI_EPOCH = 2`）零異動與零 GPU 依賴。
  - 預設採選配關閉（`enable_neural_reranker: false`），可於安裝程式或 `ruhi-settings` 偏好設定中心一鍵啟用，並自訂混合權重 $\lambda$（預設 `2.25`）。
- **長句自適應 `K=32`、前綴樹節點預算與全量冷啟動重訓**：
  - [`viterbi.rs`](ruhi-core/src/router/viterbi.rs) 於啟用神經重排且輸入達 `15` 音節以上時自動擴展至 `Top-32`（`MAX_ASTAR_POPS = 4096`，Oracle 上界命中率 `88.27% -> 89.59%`）；加入 `PrefixTrieBudget`（`max_trie_nodes = 200`）將 8 執行緒實測維持在 `p50 = 9.81 ms / p95 = 20.72 ms`。
  - 於 Google Colab A100 以 **103,159,629** 清潔字元與 `40%` `<bos>` 冷啟動切片重訓並匯出 `rlnm_zh_tw.bin`（`corpus_fingerprint = 0x6f6ff534ce904c9b`），消除短前綴倒掛並修正 7/7 基準對比句。
- **全面客觀實證（[`docs/RUHI_V1_BENCHMARK_REPORT.md`](docs/RUHI_V1_BENCHMARK_REPORT.md)）**：
  - **開發集 `dev.tsv`**（3,640 句／44,855 字）：CER 由 `v0.9.0` **`3.49%`**（`1,566` 字錯）降至 **`2.92%`**（**`1,309` 字錯，淨減 `-256` 字錯** vs `v0.9.5` 離線基準），整句完全命中率升至 **`78.05%`**（`2,841 / 3,640` 句）。
  - **單次盲測 `test.tsv`**（1,560 句／19,058 字）：CER 由離線基準 `4.36%` 降至 **`3.52%`**（淨減 `-160` 字錯，相對降幅 **`19.25%`**，McNemar $\chi^2 = 44.0549, p = 3.210 \times 10^{-11}$）。
  - **單次外部盲測 `typing_tw.tsv`**（4,256 句／48,911 字）：CER 由離線基準 `9.01%` 降至 **`7.84%`**（淨減 `-572` 字錯，相對降幅 **`12.98%`**）。

---

## v0.9.0 (2026-11-22)

### 🚀 語篇 N-Best 搜尋、近億字台灣口語詞三元語言模型與系統主題介面
- **Forward-Viterbi ＋ Backward-A\* N-Best（`K=16`）與純 Rust 雙向語篇代詞重排序（[`discourse_reranker.rs`](ruhi-core/src/router/discourse_reranker.rs)）**：
  - 於動態規劃詞網格精確收集前向分數並執行反向 A\* 搜尋（`MAX_ASTAR_POPS = 2048`），產出不重複 Top-16 整句候選（開發集 Oracle 上界 CER 達 **`1.52%`**／整句完全命中率 **`87.66%`**）。
  - 針對有生／器物主語進行第三人稱代詞（`他／她／它／牠`）雙向指代一致化重排序（於 `ruhi_eval` 新增 `--nbest-oracle`）；僅重排階段即將 `dev.tsv` 錯字由 `1,669`（`3.72%`）降至 **`1,635`**（**`3.65%`**，淨修 25 句、零迴歸，McNemar $\chi^2 = 23.04, p = 1.59 \times 10^{-6}$）。
- **台灣口語語料擴充、`RLNG0002` 詞三元（Word Trigram）升級與索引外提加速**：
  - 擴充 `scripts/train_ngram_lm.py` 納入 `common_voice_25_zh-TW`、`coco-caption-zh_tw-val` 與 `agentlans/traditional-chinese`，合計 **12 組商用安全台灣正體語料（`99,215,460` 清潔字元）**，並對 `9,456` 筆評估集執行雜湊排重排除 `193` 筆重疊。
  - 實作向下相容 `RLNG0002` 唯讀 `mmap` 格式（`50.34 MB`、詞表 `144,000`、`WB=2,200,000`、`WT=1,500,000`、`CB=750,000`、`CT=1,600,000`；權重 `WB=0.3500 / WT=0.1400 / CB=0.0500 / CT=0.3000`），並於 `viterbi.rs` 外提前導狀態與節點詞彙索引，將 `p95` 延遲由 `31.088 ms` 降至 **`20.580 ms`**（`p50 = 7.561 ms`）。
  - 開發集（`dev.tsv`，3,640 句／44,855 字）基準字元錯誤率（CER）由 `v0.8.0` **`3.72%`**（`1,669` 字錯）進一步降至 **`3.49%`**（**`1,566` 字錯，淨減 `-103` 字錯**），整句完全命中率升至 **`73.96%`**（`2,692 / 3,640` 句，McNemar $\chi^2 = 29.7521, p = 4.92 \times 10^{-8}$），五大文體全面改善（`civic_public` `2.32%` / `daily_dialogue` `2.77%` / `literary_narrative` `3.62%` / `moe_idiom_context` `2.30%` / `tech_doc` `7.30%`）。
- **系統深淺色自適應「關於如喜」對話框與品牌視覺更新（`7050986`）**：
  - 新增 [`about_dialog.rs`](ruhi-tsf/src/about_dialog.rs)，依 Windows 系統及 `config.json` 設定自動切換深／淺色調色盤與原生 DWM 標題列，內嵌 `ruhi_icon_128x128.rle1` 與 `A Solid GUI Studio` 雙主題品牌標誌（`studio_logo_640x100.rle3`），同步整合至 `ruhi-settings` 並精簡品牌標語「如雲行水流自在歡喜」。
- **合規封裝、CI 調整與無統計模型回退測試防護**：
  - 安裝包與攜帶包納入 [`THIRD_PARTY_LICENSES.md`](THIRD_PARTY_LICENSES.md)，完整標示 12 組語料與辭典之授權歸屬。
  - `.github/workflows/release.yml` 改為 `workflow_dispatch`（避免缺乏不入版控之 `ngram_zh_tw.bin` 導致自動觸發失敗），並於 `ruhi-core` 測試補齊無 `ngram_lm` 環境（如潔淨 GitHub CI）之條件防護。

---

## v0.8.0 (2026-11-22)

### 📊 選字準確率大幅躍進（`v0.7.0 ➔ v0.8.0` 累計 79 筆提交）
- **開發集（`dev.tsv`，3,640 句／44,855 字）**：CER 由 `v0.7.0` **`6.52%`**（`2,924` 字錯）大幅降至 **`3.72%`**（**`1,669` 字錯，淨減 `1,255` 字錯，相對降幅 `42.9%`**）；整句完全命中率由 **`55.44%`** 躍升至 **`72.28%`**（`2,631 / 3,640` 句）。
- **盲測集確認無過擬合**：啟用統計底盤後，`test.tsv` CER 相對下降 **`14.2%`**（`5.45% → 4.68%`），外部日常語料 `typing_tw.tsv` 相對下降 **`15.2%`**（`11.29% → 9.58%`）。

### 📜 全面回歸 100% Apache 2.0 純開源與龍龕 `RLKB0001` 加速
- 撤回 `v0.7.0` 專有授權宣告（含 `v0.7.1` 變更並於本版正式對外公開），全體程式碼回歸 **Apache License 2.0**；移除試用計數、裝置指紋與通行碼驗證模組，並移除 GPLv2 `ids.txt`（100% 改用 Unicode Unihan）。
- 實作龍龕 `RLKB0001` 唯讀記憶體映射（`longkan.bin`，`0.09~0.14 ms` 載入、`< 0.5 ms` 熱路徑查詢），並擴充常見姓氏部件拆解與跨模式 `Shift+← + Tab` 部件融合。

### 🧠 個人化情境快取語言模型、統計 N-gram 底盤與系統性純化
- **台灣正體商用安全統計 N-gram 底盤（`RLNG0001`，`26.88 MB`）**：以 9 組商用安全台灣正體語料（`7,077 萬`字）訓練唯讀 `mmap` 模型，整合詞二元與字二／三元並搭配短詞、文言與人名三層邊界防護。
- **線上情境修正學習（`ContextualCacheLm`）**：新增支援 30 天（正向）／7 天（負向）指數衰減之上下文（左一字＋詞＋右一字）快取模型（`user_cache_lm.tsv`），與 `user_dict.tsv` 嚴格隔離不汙染全域詞庫；並實作受保護目錄（`Program Files\RuhI`）無法寫入暫存檔時之原地覆寫回退機制，以及對應 `.gitignore`、安裝包初始檔頭與最小權限 `Users:M` ACL 配置。
- **語素本體、48 音節長句、3+3 郵遞區號與反事實消融純化**：
  - 統一標準三欄核心詞庫 `lexicon_core.tsv`、建立 107 類 256-bit `MorphemeOntology` 與 `lint_scoring_rules.py`（`|score| <= 35` 與 0 未解碰撞）。
  - 擴展聯合重估視窗至 **48 音節**（`28 + 20`、`MAX_LOOKBACK = 24`），支援台灣官方 **3+3 郵遞區號**與省略區里門牌地址喚醒、康熙筆畫姓氏與自訂人名尊稱／親屬稱謂自動投射。
  - 擴充 `TransitionEdgeCtx` 與 `NodeEdgeGuards` 雙向詞長／高頻雙字詞保護機制，抑制過度強佔造成之詞界碎裂；補全功能詞表與量詞（`妳們`、`祂們`、`篇`），將 2-gram `user_chain` 展開排除過度泛化短語，並移除驗證負效之遷移項目（`慢慢\t的`、`把\t牠`）。`dev.tsv` 相較 `Phase 1D`（`3.89%`）再減少 `76` 處錯字（McNemar $\chi^2 = 82.51, p = 1.07 \times 10^{-19}$）。

### 🌐 多模式解耦、泛歐語「三大支柱」與操作一致化
- 抽離獨立原生設定中心 `ruhi-settings`（套用 `rud()` 自適應介面與樹狀符號表）；解除許氏注音強制綁定，全 10 種鍵盤模式皆可單一獨立掛載並支援 `Caps Lock = "none"`。
- 將阿南達瑪迦梵語分離為可選詞包（`sa_am`，預設關閉）；實作泛歐語三大支柱（語境句法與縮略語雙向 `Tab` 補完、空白後下詞聯想、非破壞性空白鍵勘誤與單鍵還原）與 L2 外國人友善音韻近似引擎。
- 統一全 10 模式 `` ` `` / `~` 切換邏輯、新增反斜線字面轉義（`\``、`\\`、`\~`）、字形模式（倉頡／行列／四角）組字碼中段 `Tab` 前綴補完與中文離合動賓語境聯想。

### 🛠️ Windows TSF 系統穩定性與相容性體檢
- 修復 Windows 11 記事本（`RichEditD2DPT`）多行與 `Ctrl+Enter` 送出游標錯位、無組字狀態 `Ctrl+V` 等全體快捷鍵直通放行、多螢幕負座標定位、雙軌密碼欄保護、Win32 `AltGr` 對應及 `Enter`/`Tab` 互斥鎖死鎖。
- 強化 COM FFI `catch_unwind`、`Drop` 資源清理與 `LAYER_B_ABI_EPOCH = 2` 熱重載守門機制；納入 `ruhi-android` 初期伴隨預覽骨架。

## v0.7.1 (2026-10-29)

### 📜 全面回歸純粹開源（100% Apache License 2.0）與龍龕引擎架構強化
1. **撤回專有授權宣告，自 `v0.7.0` 起全面採用 Apache License 2.0 純開源授權**：
   - **授權撤回與統一聲明**：v0.7.0 曾宣告之專有授權已撤回，v0.7.0 及其後版本之全體程式碼（含龍龕形音輸入法引擎 `ruhi-core/src/longkan/`、跨輸入法反查教練 `reverse_coach.rs` 及建置工具）均以 **Apache License 2.0** 開放原始碼授權。
   - **徹底移除試用計數、通行碼驗證與商業授權模組**：刪除 `LICENSE-COMMERCIAL.md` 與 `ruhi-core/src/entitlement.rs`，並移除 `ruhi-core`、`ruhi-studio`、`ruhi.h` 與 `RuhiBridge.swift` 中所有「81 日 & 81,000 字」試用里程碑計數、本地打字字數統計、裝置指紋與通行碼驗證邏輯，確保本地端不留存任何試用或字數統計紀錄。
   - **移除 GPLv2 `ids.txt` 依賴並完善第三方授權清單（`THIRD_PARTY_LICENSES.md`）**：徹底刪除 `_archive/_external/ids.txt`（CHISE GPLv2），`scripts/build_longkan_tsv.py` 100% 採用 Unicode Unihan (`Unicode License v3`) 與原創部件表建置；於 `THIRD_PARTY_LICENSES.md` 完整列明 Unihan (`Unicode License v3`)、小麥注音 McBopomofo (`MIT License`) 與教育部《重編國語辭典修訂本》（`CC BY-ND 3.0 TW` / `OGDL 1.0`）之授權條款與免責聲明。
2. **龍龕形音 `RLKB0001` 唯讀記憶體映射、熱路徑 `< 0.5 ms` 與量化評測管線（`ruhi_eval --mode longkan`）**：
   - **延遲唯讀 mmap 與跨進程實體分頁共享**：以零依賴 FFI (`CreateFileMappingW` / `MapViewOfFile` 及 POSIX `mmap`) 映射 `ruhi_lexicon/data/longkan.bin`（`29.64 MB`），啟動預設 `hsu` 模式時不載入龍龕碼表，首次切換至龍龕模式載入僅需 `0.09~0.14 ms`，並與 `RuhiEngine` 共用單一 `TransitionEngine`。
   - **前綴與萬用字元查詢延遲最佳化（`< 0.5 ms`）與確定性排序**：透過 `LongkanMmap::entry_meta` 零配置切片預先排序（`(weight DESC, text.chars().count() ASC, code ASC, text ASC)`），在 release 模式下單碼前綴 `j` (`0.33 ms`)、`s` (`0.45 ms`)、雙碼 `co` (`0.06 ms`)、全碼 `koko` (`0.002 ms`) 與萬用字元 `j*n` (`0.33 ms`)、`c?c*` (`0.24 ms`) 均低於 `0.5 ms`。
   - **新增 `scripts/longkan_stats.py` 與 `ruhi_eval --mode longkan` 評測基準**：實測 `dev.tsv` 達 `Top-1 = 84.43%`、`Top-5 = 99.32%`、`KSPC = 4.9958`；`test.tsv` 達 `Top-1 = 84.46%`、`Top-5 = 99.24%`、`KSPC = 4.9986`。

---

## v0.7.0 (2026-10-29)

### 🐉 旗艦新功能：整合創新「龍龕形音輸入法」與同座跨輸入法滑順交互支援（RuhI v0.7.0）
1. **整合創新「如喜・龍龕形音輸入法」（模式代碼：`longkan`，徽章：`龍`，技術公開文件：[DOI 10.5281/zenodo.23751480](https://doi.org/10.5281/zenodo.23751480)）**：
   - **核心定位**：龍龕以形聲結構（形符＋聲符讀音）為核心，相容注音雙拼與漢語拼音，免切換模式即可以部件讀音組字，並提供輸入座內的事後部件融合。
   - **(a) 完全不懂漢字的外國人，可利用「英文字母外型」拼湊出漢字**：
     免背誦任何字根表，直接依漢字與英文字母的視覺相似度拼湊輸入——例如 `O`（口）＋`I`（丨）＝`oi`「**中**」、三個 `O`＝`ooo`「**品**」、`T`（十）＋`O`（口）＝`to`「**古**」、`B`（日）＋`D`（月）＝`bd` / `bode`「**明**」、`C`（匚）＋`OOO`（品）＝`cooo`「**區**」。
   - **(b) 完全支援「有邊讀邊、沒邊念中間」的漢字部件發音組合成字**：
     遇到忘記讀音或不會念的漢字，只要將看得懂的偏旁或部件發音組合起來即可成字（同時相容許氏雙拼、漢語拼音與羅馬雙拼）——例如打「**鋪**」＝「**金＋甫**」（`jnfx` / `kmfu` / `jinfu`）、打「**龕**」＝「**合＋龍**」（`hgln` / `helo` / `helong`）、打「**謝**」＝「**言＋身＋寸**」（`emcnam` / `yanshencun`）、打「**看**」＝「**手＋目**」（`comx` / `shoumu`）、打三個木「**森**」＝`mxmxmx` / `mumumu` / `mu3`。
   - **支援 `-` 多字詞簡碼與輸入座 `Shift+← + Tab` 事後拆字融合**：
     在龍龕模式按 `-` 可輸入二字詞 4 碼與多字詞簡碼（最多 6 碼）；若在注音或任何模式下誤將合體字拆成兩個部件打進輸入座（如先打「合」再打「龍」），直接按 `Shift + ←` 標記再按 `Tab`，輸入座即當場將兩個部件融合成「**龕**」。
   - **純 Unihan 開放授權碼表與 `RLKB0001` 唯讀作業系統記憶體映射架構**：
     碼表 100% 由 Unicode Unihan (`Unicode License v3`) 與原創部件表建置（經 `scripts/longkan_stats.py` 於 `2026-10-29` 實測：共 **356,536 筆**、**187,997 組不重複編碼**、**13,000 個單字**、**42,002 組多字詞**；每單字平均 **17.57 組相容碼**，單字加權熵 **16.38 bits**／等權 **16.42 bits**，單字不加權唯一率 **56.62%**／加權 **23.23%**，多字詞不加權唯一率 **88.87%**／加權 **75.91%**，前 3,000 常用字首選可達率 **96.77%**），並編譯為 `longkan.bin`（`RLKB0001`, **29.64 MB**）供各宿主進程共享唯讀分頁、延遲映射載入（**0.14 ms**），熱路徑查詢延遲 `< 0.5 ms`。
2. **如喜各輸入模組在「同一個輸入座」中滑順交互支援（「一主二輔」黃金三角與手動排序）**：
   - **單按 `` ` ``（反引號）**：從當前輸入法臨時借用設定之輔助輸入法（預設龍龕）輸入「單一字或單一詞彙」，送出後**即刻自動返回原輸入法**，整句組字完全不中斷。
   - **連按兩下 `` `` ``（`` ` `` × 2）**：立即展開 **📋 使用者自訂文字範本**（`templates.tsv` 與常用日期簽名）。
   - **單按 `~`（波浪號）**：在當前輸入法與設定之第二輔助輸入法間雙向切換，再次按下 `~` 即刻返回原輸入法，且不覆寫 `Caps Lock` 的對切記憶。
   - **連按兩下 `~~`（`~` × 2）**：立即開啟 **🔢 數字快打模式**，輸入阿拉伯數字即時轉為中文大小寫與財務大寫金額。
   - **`Shift + Caps Lock` 與 `Ctrl + Caps Lock` 切換順序手動排序**：於 `ruhi-studio` 偏好設定中心新增循環清單手動排序功能（`▲ 上移` / `▼ 下移` / `⏫ 移至第一順`），當在三種以上輸入法間切換時可自由安排順序。
3. **全面從「計算語言學與漢語語法構式」切入的智慧選字架構（區別於黑盒子 AI 即時選字與傳統詞頻打地鼠）**：
   - 打字當下 **100% 採用形式語言學構式陣列與正統 Viterbi 動態規劃解碼**（零大型語言模型推論延遲、零顯卡視訊記憶體佔用、100% 確定性毫秒級反應），系統性內建中研院語料庫動詞論元結構、虛詞關聯呼應網與二十一組現代漢語高頻同音易混字組雙向語境分流。
   - 確立「**AI 作為幕後語言學規則提煉師、前台保持純粹語言學確定性解碼**」之三層分級神經符號沙盒架構（`Lv.1 一般使用者純享` / `Lv.2 專家 Viterbi 三重零迴歸沙盒` / `Lv.3 總工程師 Gemini ＆ Colab A100 特化微調 Gemma 4 語意分析師 + 純綠免安裝 llama.cpp`）。

### ✨ 核心新功能：通用可擴展跨輸入法反查教練與互動拆碼工作台（7 合 1 Universal Cross-IME Reverse-Lookup & Interactive Workbench）
1. **開放封閉原則之跨輸入法雙向反查引擎（`ruhi-core/src/reverse_coach.rs`）**：
   - 定義統一之 [`ReverseLookupProvider`](ruhi-core/src/reverse_coach.rs) 介面與全域提供者註冊表 [`UNIVERSAL_REVERSE_PROVIDERS`](ruhi-core/src/reverse_coach.rs)：未來新增任何輸入法（如大易、五筆畫、台語羅馬字等）僅需實作單一 Provider 並註冊，即可自動與全系統所有輸入法達成 $N \times M$ 雙向反查。
   - 內建七大輸入法結構化反查提供者（含新增之 **`LongkanCoachProvider` 龍龕形音 4 碼**）：
     - **智慧型四角號碼 (`FourCornerCoachProvider`)**：反查單字 4/5 碼四角筆形步驟與多字詞構詞公式（二字 4 碼 `-首1,2+尾1,2`、三字以上 `-首1,3[中1×n]尾2,4`）。
     - **行列 30 (`Array30CoachProvider`)**：反查筆形座標步驟（如 `18=Z`）、特別碼與一二級簡碼。
     - **倉頡五代 (`CangjieCoachProvider`)**：建立單字反向索引 `char_to_codes`，反查哲理字根拆解（如 `台 [戈口 (IR)]`、`灣 [水女弓 (EVN)]`）。
     - **三大音韻注音方案 (`HsuBopomofoCoachProvider` / `StandardBopomofoCoachProvider` / `Et26BopomofoCoachProvider`)**：自動將教育部／小麥詞庫首選注音轉譯為**許氏雙拼**、**標準大千 41 鍵**與**倚天 26 鍵**按鍵序列。
2. **4K 跨輸入法互動查碼與拆碼教學工作台升級（`docs/ruhi_interactive_workbench.html`）**：
   - 將視覺化互動工作台確立為跨輸入法反查與拆碼教學之主力體驗（完全不佔用日常打字時的懸浮輸入座空間）：
     - 內嵌 17,334 字跨輸入法反查索引 (`CROSS_IME_DB`) 與前端可擴展 `IME_PROVIDERS_REGISTRY`。
     - 新增「🎯 跨輸入法反查視角切換列」（`🔄 全輸入法同屏對照 (6合1)`、`🔢 智慧四角號碼`、`📐 行列 30`、`🔤 倉頡`、`🎵 許氏雙拼`、`🎹 標準大千 / 倚天 26 鍵`），輸入任意單字或整串句子即可同屏比對六大輸入法之整句打法與逐字拆解字卡。
3. **偏好設定中心整合與懸浮輸入座自選反查目標（`ruhi-studio`、`ruhi-tsf`）**：
   - 於 `ruhi-studio` 漢語音韻系與字形數位系頁面同步提供「🎬 開啟跨輸入法互動查碼與四角動畫工作台」一鍵啟動按鈕，以及懸浮輸入座 `reverse_coach_target` 通用反查目標選擇器（預設關閉，完整向後相容舊版 `enable_array30_coach`）。

### 🛠️ 四角號碼與系統穩定度全面體檢修復（Pre-v0.7.0 Comprehensive Audit Fixes）
1. **四角號碼 `.` 標點選單、8 碼連打與 `/` 輸入座重選全面一致化**：
   - **`.` 標點選單對齊 3 頁 30 符號**：統一 `FourCornerTable::default_punctuation_menu()`、`FourCornerEngine`、`build_four_corner_tsv.py`（將舊版 `/1`~`/0` 修正為 `.1`~`.0`）與互動教學工作台，完整支援 3 頁共 30 種常用中文全形標點與括號，並支援 `+` 下頁／`-` 上頁循環翻頁。
   - **輸入座 `/` 與 `↓` 詞彙重選修復**：新增 `FourCornerTable::lookup_for_reselect`，修正先前在輸入座對 `-` 詞前導打出之詞彙（如 `-2332`「台灣」）按 `/` 或 `↓` 重選時因未剝離 `-` 前綴而查無候選詞之問題。
   - **四角選字模式每頁 10 候選與 `0` 鍵快選對齊**：修正 `ruhi-tsf` 在按 `/` 進入選字模式時每頁候選數退回 9 個且數字鍵 `0` 無法選取第 10 項之問題，確保選字前後皆維持 10 格（`1`~`9`, `0`）零跳動。
   - **8 碼雙詞／單字連打精準解析**：強化 `FourCornerEngine::solve_multi_word_chain`，確保在載入完整 `four_corner.tsv` 時輸入 `-23321072` 或 `23321072` 皆能優先切分為雙二字詞 `"台灣電腦"`。
2. **清理遺留虛擬 NumLock 死碼與測試沙盒隔離**：
   - 移除 `ruhi-tsf/src/service.rs` 中已廢棄之虛擬 `NumLock` 注入與 `fc_minus_as_back` 死碼（消除編譯警告）。
   - 將 `ruhi-studio/src/tuner.rs` 三項會直接寫入正式詞庫 `ruhi_lexicon/data/patterns_user.jsonl` 之單元測試全面隔離至 `std::env::temp_dir()` 沙盒，確保執行 `cargo test` 零工作樹污染。
3. **獨立打包腳本提權回退與隱私設定說明補正**：
   - 修正 `scripts/package_four_corner.py` 產出之獨立安裝包對 `C:\ATGprjs\_lib\ps\Ensure-Admin.ps1` 的硬編碼依賴（外部環境自動回退至原生 `Start-Process -Verb RunAs`），並補齊 `lexicon_domain.tsv`、`patterns_user.jsonl`、`rejected_readings.tsv` 與互動教學工作台。
   - **遙測端點說明補正**：說明 `ruhi-studio/src/config_sync.rs` 內建 `DEFAULT_CLOUD_SHEET_WEBHOOK_URL` 並支援自 `tailcat_official_feed.json` 動態輪替更新，且嚴格受使用者明確勾選同意（`telemetry_consent = false` 預設關閉 Opt-In）與 `ZeroPiiPrivacyFilter` 雙重保護。

---

## v0.6.0 (2026-10-25)

### ✨ 核心新功能：如喜智慧型四角號碼輸入法（Four-Corner Smart IME）
1. **76,299 筆三軌相容混合碼表與二元語境智慧排序（`ruhi-core/src/four_corner`、`ruhi_lexicon/data/four_corner.tsv`）**：
   - 奠基於王雲五先生四角號碼檢字法（「橫一垂二三點捺，叉四插五方塊六，七角八八九是小，點下有橫變零頭」），將漢字結構抽象為 `0`~`9` 十種筆形，結合如喜核心語料庫與二元語境轉移引擎（`TransitionEngine`）動態排序。
   - **三軌寬容編譯（共涵蓋 17,491 個單字、34,305 組多字詞、46,181 組編碼桶）**：
     - **官方標準碼 (`full`)**：完整收錄 Unicode Unihan `kFourCornerCode`（支援 4 碼標準碼與第 5 碼附角精確消歧）。
     - **台灣正體／異體字雙向對等共享 (`variant`)**：如 `台 (2360)` ⇄ `臺 (4010)`、`裡` ⇄ `裏`、`線` ⇄ `綫`、`為` ⇄ `爲`、`真` ⇄ `眞` 雙向互通，無論依何種正異體字形拆角皆能同時命中。
     - **初學者直覺免補 `0` 寬容碼 (`fuzzy`)**：解除傳統四角號碼「同一筆畫已用過須補 `0`」之記憶門檻（如將 `台` 下方之 `口` 直覺拆為雙 `6` 輸入 `2366`、將 `天` 輸入 `1183`、將 `才` 輸入 `1222`），並內建鄰近筆形動態模糊救援。
2. **「單字 `XXXX`」與「`-` 詞前導 `-XXXX / -XXXXX / -XXXXXX`」零碰撞分流架構**：
   - 徹底解決傳統四角號碼「二字詞 4 碼與單字 4 碼混於同一候選清單互相擠佔」之結構瓶頸：
     - **一般單字模式（直接輸入 `XXXX` 或 `XXXXX`）**：候選清單 **100% 純單字優先**，高頻單字如 `天 (1080)`、`才 (4020)`、`大 (4003)`、`一 (1000)` 永遠穩居單字首選，絕不被二字詞干擾。
     - **`-` 詞彙前導模式（先按小鍵盤 `-` 進入 `➖詞` 詞彙模式）**：100% 專供多字詞檢索，支援：
       - **二字詞（`-` + `首字(1,2) + 尾字(1,2)` = `-XXXX`）**：如 `台灣 (-2332)`、`天才 (-1040)`、`主權 (-0044)`、`電腦 (-1072)`。
       - **三字詞（`-` + `首字(1,3) + 中字(1) + 尾字(2,4)` = `-XXXXX`）**：首字取左半邊（左上①、左下③）、中字取左上①、尾字取右半邊（右上②、右下④），首選唯一率達 **90.9%**（如 `輸入法 (-50843)`、`台灣人 (-26300)`、`為什麼 (-30203)`）。
       - **四字成語／詞彙（`-` + `首字(1,3) + 中一(1) + 中二(1) + 尾字(2,4)` = `-XXXXXX`）**：首選唯一率達 **98.9%**（如 `四角號碼 (-622612)`、`一舉兩得 (-107164)`）。
3. **104 鍵盤與外接 18/19 鍵九宮格人體工學配置（`/` 字詞選單、`*` 萬用字元、`.` 標點選單、`+` 字詞分隔、`Enter` 整句上屏）**：
   - **保留硬體原生 `NumLock`**：完整相容 104 標準鍵盤與外接獨立 18/19 鍵非同步九宮格鍵盤（外接 18/19 鍵自帶獨立 `Backspace` 鍵）。
   - **`/` (Divide) — 字詞選單**：進入候選字詞選單模式，以 `1`~`0` 數字鍵直接快選第 1~10 項，按 **`+` 翻下一頁**、按 **`-` 翻上一頁**；亦支援在剛按下 `-` 顯示 20 組高頻常用詞預覽時直接按 `/` 進入選單快選，或在字詞收攏至輸入座後按 `/` 喚出游標處字詞重選視窗。
   - **`*` (Multiply) — 萬用字元**：遇不確定之角落號碼時以 `*` 代替任意筆形（如 `23*0` 匹配 `2360`「台」）。
   - **`.` (Decimal) — 標點符號選單前導**：展開 3 頁共 30 種常用中文全形標點與括號符號（`.1`=`，`、`.2`=`。`、`.3`=`、`、`.4`=`？`、`.5`=`！`，支援 `+`/`-` 翻頁），**連按兩下 `..` 直接輸出全形逗號「，」**。
   - **`-` (Subtract) — 「詞」前導符號／選單上一頁**：一般狀態下開啟 `-` 詞彙前導（亦支援打完單字 4 碼後直接按 `-` 自動將前字收攏入座並無縫接打下一詞）；於 `/` 或 `.` 選單中作為翻上一頁。
   - **`+` (Add) vs. `Enter` 雙鍵分流**：按 `+` 為「字、詞分隔符號」，將當前首選字詞收攏進入如喜輸入座組句區而不立即上屏（於 `/` 或 `.` 選單中則作為翻下一頁）；按 `Enter` 則確認當前字詞並將輸入座整串長句一次完稿送出至目標視窗。
4. **104 鍵盤「九宮格編碼 × 主鍵盤直出英數」雙區平行免切換架構（Dual-Zone Parallel Architecture，`ruhi-tsf/src/service.rs`）**：
   - 在 Windows TSF 底層精確區分**右側九宮格小鍵盤 (`0x60..=0x6F`)** 與**左側主鍵盤區 (`0x41..=0x5A`, `0x30..=0x39`, `VK_OEM_*`)**：
     - **無組字緩衝時（`!has_buffer`）**：主鍵盤區之英文字母 `A`~`Z`、上方橫排數字 `0`~`9`（含 `Shift` 符號）與主鍵盤標點符號 **100% 直接放行（Pass-through）至目標應用程式**，使用者左手打英文、寫程式、輸入數字或符號時完全不必切換輸入法模式。
     - **輸入座組句中（`has_buffer`）**：當使用者正以九宮格於輸入座組句（如按 `-2332` 打出「台灣」），中途直接在主鍵盤輸入 `2026` 或 `AI`，系統自動將九宮格未決字詞收攏入座並無縫追加主鍵盤英數字元，最後按 `Enter` 即可整句送出 `"台灣2026"`。
5. **4K 自適應互動拆角教學動畫與整串文字查碼工作台（`docs/four_corner_tutorial_anim.html`）**：
   - 內嵌完整 17,491 單字拆碼、34,305 詞彙簡碼與 46,181 組即時候選表之單一獨立 HTML5 教學頁面。
   - 針對 4K／寬螢幕（$\ge 1520\text{px}$）實作雙主欄工作台（左側整串句子查碼器與逐字拆解字卡、右側 `position: sticky` 常駐釘選拆角動畫舞台與 4×5 互動小鍵盤），提供 `100%` / `115%` / `130%` 視窗縮放與點擊字卡自動平滑捲動定位。

### 🧠 計算語言學構式與語意沙盒精進
- **動賓離合詞時量／動量插入構式擴充（`ruhi-core/src/router/constructions.rs`）**：新增「睡＋數詞／量詞（如：兩、一、個、好幾）＋覺＋後／再」（如「感恩，那就睡兩覺後來處理」），精準壓制同音名詞「稅」與兼語動詞「叫」之跨界誤配，同時零誤傷「申報綜合所得稅」與「叫兩個人來處理」等對偶反例。
- **記憶體內 Viterbi 沙盒三重零迴歸驗證（`ruhi-studio/src/tuner.rs`）**：於 `verify_rules_in_viterbi_sandbox` 實作目標句修復驗證、同音對抗反例保護驗證與黃金基準測試集 100% 零迴歸驗證，並強制攔截任何企圖修改單字全域先驗權重（`UNIGRAM_WEIGHT`）或注入負向懲罰之違規規則。
- **全量自動化測試**：`ruhi-core` 138/138 項與 `ruhi-studio` 12/12 項單元測試（共 150 項測試）100% 通過。

---

## v0.5.5 (2026-10-22)

### ✨ 新功能與跨語系體驗升級
1. **穿透支援語系之 TSF 多語系設定檔安裝與介面語言自動適配（Cross-Locale TSF Registration & Auto UI Localization）**：
   - `ruhi_tsf.dll` 註冊時同步將語言設定檔寫入繁體中文（台灣 `0x0404`、香港 `0x0C04`）、英文（美式 `0x0409`、英式 `0x0809`）、日文（`0x0411`）、韓文（`0x0412`）與泛歐主要語系（法文 `0x040C`、德文 `0x0407`、西班牙文 `0x0C0A`），並自動為使用者系統已安裝之語言啟用輸入法。
   - 執行期透過 `ITfInputProcessorProfileMgr::GetActiveProfile` 與 `GetUserDefaultUILanguage` 動態偵測使用者當前選取之語言項目：若從英文／歐語選取 RuhI，輸入座介面、系統匣選單、模式切換提示與 `ruhi-studio` 偏好設定中心即自動以英文呈現；從日文或韓文選取則分別以日文或韓文呈現（亦可於 `ruhi-studio`「外觀與候選座」手動指定固定介面語言）。
2. **全模式通用之簡易英文語意片語橋接（Universal English Semantic Phrase Bridge）**：
   - 在不開啟混打的前提下，將外國人友善之簡易英文語意聯想（如 `tks` / `thanks`、`hello`、`sorry`、`pls` / `please`、`bye`、`good`、`morning`、`night`、`welcome`、`love`、`help`、`yes`、`no`、`friend`、`happy`、`congrats`、`delicious`、`excuse`、`wait`、`cheers` 等 22 組核心日常詞彙）普及至全體輸入模式：
     - **中文模式（許氏、大千、倚天、倉頡、行列 30）**：鍵入 `tks` 按 `↓` 展開 `謝謝`、`感謝`、`感恩`、`多謝` 等候選詞。
     - **日文模式**：展開 `ありがとうございます`、`ありがとう`、`感謝します` 等。
     - **韓文模式**：展開 `감사합니다`、`고맙습니다`、`고마워요` 等。
     - **歐文模式**：展開多語對照候選（`Thanks`、`Thank you`、`謝謝 (zh)`、`ありがとうございます (ja)`、`감사합니다 (ko)`、`Merci (fr)`、`Danke (de)`、`Gracias (es)`、`Dhanyavādaḥ (sa)`）。
3. **韓文模式孤立諺文相容字母（Compatibility Jamo `ㄱ~ㅎ`、`ㅏ~ㅣ`）前／後綴 `q` 輸入與成詞重選**：
   - 在韓文羅馬拼音模式中，由於字母 `q` 不參與標準羅馬拼音（RR），支援以前綴或後綴 `q`（如 `qg` / `gq` ➔ `ㄱ`、`qa` / `aq` ➔ `ㅏ`、`qgs` / `gsq` ➔ `ㄳ`）直接輸入孤立子母音符號並支援 `↓` 展開完整諺文字母候選。
   - 游標移至已成詞之韓文詞彙上按 `↓` 或 `↑` 時，支援直接以諺文表層字串反查同音／近音詞彙與單字拆解候選。
4. **全輸入模式控制鍵一致化與輸入座版面精修**：
   - 統一所有輸入模式（許氏、大千、倚天、倉頡、行列 30、日文、韓文、泛歐模式）之清除按鍵：`Esc` 捨棄整段未送出內容並關閉組字窗、`Shift + Backspace` 清空組字區但保留輸入座開啟、`Ctrl + Backspace` 刪除游標前一個完整詞／音節單位。
   - 修正泛歐／羅馬字模式下單行上限誤乘 2 倍導致組字窗右側留白過長之問題，並讓水平候選窗寬度依實際候選項目總寬度自動貼合。
5. **儲存庫結構純淨化（Pure Rust Repository Streamlining）**：
   - 全面移除早期過渡階段之 Python 原型模組（`ruhi_brain`、`ruhi_layout`、`ruhi_win11`、`_lib`）、一次性轉檔腳本、內部交接檔與執行期狀態檔，將圖示素材與安裝範本分別歸位至 `assets/` 與 `installer/`，使公開儲存庫回歸純粹之現代 Rust 專案結構。

---

## v0.5.0 (2026-10-22)

### ✨ 新功能
1. **外國人友善之韓文標準羅馬拼音（Revised Romanization, RR）組字引擎與雙軌容錯架構**：
   - **Unicode 諺文代數合成與雙向無損往返（`korean::jamo`）**：實作 19 初聲 × 21 中聲 × 28 終聲（共 11,172 個音節，`U+AC00`..`U+D7A3`）之線性代數合成與拆解，以及雙向無歧義轉寫 `to_romaja`（透過 `boundary_can_shift` 自動插入音節分隔連字號 `-`，通過 11,172 音節與 532 組終聲×初聲邊界窮舉測試）。
   - **N-best 音節切分動態規劃（`korean::romaja`）**：針對連音移轉（`hangeul` ➔ `한글` vs `항을`）、複合母音、有損終聲（`k/t/p`）與複合終聲（`dalk` ➔ `닭`）建立確定性成本模型（`parse_nbest`），支援 `Preview` 即時相容字母預覽與 `Finalize` 完整音節結算（單打孤立子音如 `g` 結算時保留拉丁字元而不輸出孤立相容字母 `ㄱ`）。
   - **雙索引常用詞表與 `↑` 學習者骨架救援（`korean::lexicon`、`ruhi_lexicon/data/korean.tsv`）**：內建 60 條核心詞彙並外掛 406 條 `ruhi_lexicon/data/korean.tsv` 常用詞表，同時建立「官方 RR 發音拼寫（含鼻音化／連音化，如 `gamsahamnida` ➔ `감사합니다`、`tteokbokki` ➔ `떡볶이`）」與「逐字母拼寫」雙重精確索引，支援詞幹與規則助詞自然串接（`gimchireul` ➔ `김치를`）；並以學習者骨架索引（`skeleton`：清濁／送氣歸一與重複子音收斂）於 `↑` 上方向鍵提供舊式拼法與近音誤植容錯救援（如 `kimchi` ➔ `김치`、`pusan` ➔ `부산`）。
   - **引擎、TSF 前端與偏好設定中心整合（`KoreanEngine`、`ruhi-tsf`、`ruhi-studio`）**：新增模式代碼 `"korean"`（別名 `"ko"` / `"hangul"` / `"romaja"`，狀態徽章 `"韓"`，選單 ID `2009`），完整接入空白鍵詞間結算、連字號 `-` 強制切分、退格鍵逐拉丁字母重算、`↓`/`↑` 雙軌選字及 `ruhi-studio` 模式切換迴圈勾選（預設不強制加入現有使用者之啟用迴圈）。
2. **阿南達瑪迦梵語羅馬拼音詞彙轉寫**：支援 Ananda Marga Roman Saṁskṛta 與 IAST 雙向轉寫，收錄 3,893 組名相詞彙。
3. **歐語變音候選擴充**：補充西、德、法、北歐、葡語常用地名與詞彙的變音候選（如 `strasse` → `Straße`、`chateau` → `château`）；`↓` 鍵改為依游標所在單字查詢候選。

### 🔒 資安與隱私
- **雲端 Webhook 網址不再內建**：程式預設值改為空字串，實際網址改由本機設定或環境變數 `RUHI_CLOUD_SHEET_WEBHOOK_URL` 提供；未設定時自動略過上傳，不會報錯。
- **設定檔改為範本**：`config.json`、`settings_config.json` 不再入庫，改為 `*.example.json` 範本；首次啟動或安裝時才從範本建立。
- 新增單元測試，防止部署網址再次寫進原始碼或範本。

### 📊 評估工具
- **評估語料不再公開**：`ruhi_lexicon/eval/*.tsv` 移出公開儲存庫，只保留評估工具與不含句子原文的彙總報告；`ruhi_eval` 輸出報告預設遮蔽句子內容（`dev` 集可加 `--with-text` 於本機分析）。
- **規則收斂（依 dev 集單一規則消融）**：移除「數詞/指示詞＋個/種 → 任意雙字實詞」通配加分（改善 4 句、損害 70 句），中文數詞後接單字單位不再套用 +26 數值單位加分（改善 0 句、損害 8 句）。
- **評估結果**（與 v0.4.0 前之基準線比較；test 集本版只評估一次）：

| 語料集 | 基準線 CER | v0.5.0 CER | 基準線整句命中率 | v0.5.0 整句命中率 | McNemar（修復 b／退化 c） |
|---|---|---|---|---|---|
| dev（3,640 句） | `8.77%` | **`6.50%`**（−1,019 字） | `45.30%` | **`55.49%`** | b=419, c=48, $\chi^2=293.15$, $p=1.09\times10^{-65}$ |
| test（1,560 句） | `8.62%` | **`6.67%`**（−371 字） | `47.05%` | **`55.77%`** | b=155, c=19, $\chi^2=104.74$, $p=1.42\times10^{-24}$ |

  > 注意：dev 與 test 同源（見 v0.4.0 更正說明第 2 點），數字只能代表此語料分布下的相對進步，不能直接解讀為一般日常打字的準確率。

### 📦 安裝包精簡
- 不再打包 Python 程式庫（`_lib/*.py`、`__pycache__`）與內部交接文件；只保留提權模組 `Ensure-Admin.ps1` 與使用者文件。

### ⚠️ v0.4.0 更正說明
v0.4.0 改版說明與交接文件中有幾處與事實不符，特此更正：
1. **Webhook 網址實際上沒有移除**：v0.4.0 宣稱「已移除硬編碼 Webhook URL」，但網址仍存在於原始碼預設值、四個入庫設定檔，以及 v0.4.0 安裝包中。本版已從原始碼與範本正式移除；舊網址已存在於公開歷史，須重新部署 Apps Script 更換網址並封存舊部署。
2. **評估語料來源記載錯誤**：實際主要來源為 P.R. Sarkar（Ananda Marga）著作之中文譯本，而非「教育部辭典與自有文件」；語料因此改為不公開。語料約 10.5% 含宗教哲學詞彙，五大類別以關鍵字分流，不能代表一般日常輸入分布。
3. **盲測集被評估了兩次**：v0.4.0 期間 `test.tsv` 評估兩次（中間加入了依 `dev` 錯誤樣本設計的 `guard_he_huo_polyphone`），違反「只評估一次」的規定。
4. **感知器權重校準的實際貢獻很小**：`dev` CER 由 `6.70%` 降至 `6.68%`（減少 8 個錯字）；CER 的主要改善（`8.77%` → `6.70%`）來自規則消融收斂，而非權重校準。

---

## v0.4.0 (2026-10-21)

### 🌸 關於語意調校（Semantic Tuning）的夢想與現實
> 在這個版本中，我們正式封存了對外公開的「語意調校工作室 (`ruhi-studio` 調校分頁與本地腳本)」。我們曾夢想讓每位使用者都能在本地端透過微型腳本，零門檻地自動提煉專屬的語意構式與群體智慧；然而實測證明，缺乏深度的語言學句法剖析與反例防禦，死板的自動化只會帶來語意污染。
>
> 因此，我們選擇對現實誠實：**將語意調校工具封存為開發者專用的內部檢視與測試儀，不再對一般使用者發布；一般使用者只需在同意後由背景匿名回報「錯誤句與勘誤句」，由開發團隊與 AI 助手在嚴謹的單元測試保護下完成精鍛。**
>
> 這不是放棄夢想，而是等待技術的交會。當未來 NPU 與高階本地 AI 成為每台電腦的出廠標準，這套語意架構將隨時準備好，真正實現去中心化、安全且具備靈魂的群集語意智慧。

---

### ✨ 核心更新與架構精進
1. **本地零污染之全自動匿名雙句捕獲與雲端回傳架構**：
   - 徹底移除使用者按下 `Enter` 時於本地盲目寫入 `transitions_user.tsv` 的單點修補邏輯，杜絕本地端「二元轉移打地鼠」連鎖退化。
   - 當使用者於打字途中按 `Q` 或選字窗改字並結算上屏時，`ruhi-core` 自動捕獲「原始錯誤整句 vs. 使用者修正後正確整句」對照，在預設關閉（Opt-In）且使用者明確同意後，經啟發式個資過濾閘門篩除個資樣式，依使用者設定週期（每週／每日／手動／關閉，可隨時於偏好設定中心變更）自動回傳至官方雲端語料彙整表。
   - 內建開發者雙向自動化同步介面（`--upload-revisions`、`--fetch-cloud-sheet`、`--mark-cloud-tuned`），由開發者與 AI 助手定期巡檢、通過對偶反例測試後納入核心構式。
2. **Tailcat 官方雙層熱更新與「念舊使用者」跨世代相容架構**：
   - **第一層（免重裝詞庫與規則熱同步）**：透過 GitHub CDN `ETag` (`HTTP 304 Not Modified`) 零流量檢查官方 `tailcat_official_feed.json`，自動拉取最新領域詞彙（`lexicon_domain.tsv`）、二階轉移（`transitions_user.tsv`）、槽位構式（`patterns_user.jsonl`）與破音字黑名單（`rejected_readings.tsv`），經本機三層沙盒守門員審核後即時熱生效。
   - **第二層（主程式版本升級通知與經同意自動更新）**：當遠端發布新版主程式時，依使用者設定提供「彈出通知經我同意後自動下載升級」、「全自動更新」或「僅手動檢查」。
   - **念舊模式（`lexicon_only` 與跨世代向下相容過篩）**：專為不願更新主程式的使用者設計，逐條比對 `min_engine_version` 與 `schema_version`（並支援 `compat_feeds` 世代快照分流），相容的新詞與規則照常更新，需高版本引擎支援的新語法格式則優雅略過，保證舊版主程式永不因新格式而崩潰。
3. **計算語言學構式二十二（`C22`～`C40`）與破音字黑名單治理**：
   - 擴充 `ruhi-core/src/router/constructions.rs` 與 `transitions.rs`：涵蓋輸入法話題主語焦點「大易＋就」、程度耗盡補語「幾乎＋忘光光＋了」、受事轉移「交到＋使用者＋手上」、句末附加疑問「，對嗎？」（與「跟客戶打交道」雙向分流）、斷言存現「真的＋有＋必要」、重複副詞「再度＋靈魂拷問」（與「我們在度假」雙向分流）、進行體定語「在實做的」與範圍限定「僅限＋漢語」。
   - 於 `rejected_readings.tsv` 封殺罕用古地名「有庳／汙庳／庳 (`ㄅㄧˋ`)」與單字破音「吃 (`ㄐㄧˊ`)」（保留雙字詞「口吃 (`ㄎㄡˇ ㄐㄧˊ`)」），根除「開發者吃全（集權）」之跨構式誤配，並建立單字連詞「和」破音讀音守門（`guard_he_huo_polyphone`），杜絕 `ㄏㄨㄛˋ` 讀音誤搶佔選擇連詞「或」。
4. **5,200 句分層評估語料庫、`ruhi_eval` 原生評估器、消融實驗與平均結構化感知器權重校準**：
   - 建立 `ruhi_lexicon/eval/dev.tsv`（3,640 句）與盲測封存集 `ruhi_lexicon/eval/test.tsv`（1,560 句），涵蓋五大台灣正體文體領域（各佔 20.0%），與既有單元測試句 100% 零重疊且零簡轉繁污染。
   - 新增原生 Rust 評估與權重校準工具 `ruhi_eval`（`ruhi-core/src/bin/ruhi_eval.rs`），支援全圖格消融歸因（`--ablation`）、平均結構化感知器訓練（`--calibrate`）與 McNemar 配對卡方顯著性檢定（`--baseline`）。
   - 經規則消融收斂與感知器權重校準（`ruhi_lexicon/data/feature_weights.tsv`）後：
     - **開發集 (`dev.tsv`, 3,640 句 / 44,855 字)**：CER 由基準線 `8.77%` 降至 **`6.68%`**（`ΔCER = -2.093%`，減少 939 個字元錯誤），整句完全命中率由 `45.30%` 提升至 **`54.64%`**（`+9.34%`，McNemar $\chi^2 = 263.58, p = 3.01 \times 10^{-59} \ll 0.05$）。
     - **盲測封存集 (`test.tsv`, 1,560 句 / 19,058 字)**：CER 由基準線 `8.62%` 降至 **`6.87%`**（`ΔCER = -1.747%`，減少 333 個字元錯誤），整句完全命中率由 `47.05%` 提升至 **`54.68%`**（`+7.63%`，McNemar $\chi^2 = 86.48, p = 1.43 \times 10^{-20} \ll 0.05$）。
     - **核心單元測試**：`ruhi-core` 107/107 項與 `ruhi-studio` 10/10 項測試 100% 通過（0 失敗、0 警告）。
