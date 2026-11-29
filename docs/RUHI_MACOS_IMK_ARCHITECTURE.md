# RuhI (如喜) macOS InputMethodKit 架構與建置規格書
> **文件版本**：v1.0.0  
> **更新日期**：2026-11-29  
> **面向目標**：macOS（Apple Silicon `arm64` / Intel `x86_64`）開發者、CI 維護者與進階使用者

---

## 一、核心系統架構：純 Rust 語言核心與 InputMethodKit 四層分離

如喜（RuhI）於 macOS 平台採用「**純 Rust 語言引擎（`ruhi-core`）＋ 統一跨平台靜態程式庫與 C-ABI 會話層（`ruhi-session`）＋ Swift 安全橋接層（`RuhiSessionBridge.swift`）＋ InputMethodKit 與原生 AppKit / SwiftUI 外層（`ruhi-macos`）**」四層架構，與 Windows TSF 及 Linux Fcitx5 實作完全共用核心語意解碼引擎：

1. **`ruhi-core`（純標準 Rust 演算法與推理核心）**：
   - 無平台專屬系統相依性，原生支援 `aarch64-apple-darwin`（Apple Silicon）與 `x86_64-apple-darwin`（Intel Mac）。
   - 內含許氏／標準／倚天 26 鍵雙拼有限狀態機（FSM）、正統 Viterbi Trellis 動態規劃解碼、Layer 1 構式矩陣、龍龕形音 4 碼（`longkan.bin`）、四角號碼、倉頡、行列 30、日文與韓文羅馬字輸入法，以及 24 萬筆以上標準詞庫。
   - 提供獨立守護進程 **`ruhi_reranker`**，透過 Unix Domain Socket 提供雙向（L2R + R2L）INT8 神經重排序推論，具嚴格逾時限制與靜默回退機制。
2. **`ruhi-session`（`libruhi_session.a` ＋ [`ruhi_session.h`](../ruhi-session/include/ruhi_session.h)）**：
   - 封裝執行緒安全之 `RuhiSessionHandle` 不透明控制碼（Opaque Handle），以靜態連結程式庫（`staticlib`）形式直接嵌入 macOS 執行檔，免去動態函式庫載入路徑（`@rpath`）簽章問題。
   - 對外僅暴露 C呼叫約定函式與 UTF-8 JSON 狀態快照，同時支援 macOS 與未來的 Phase 3 iOS 延伸模組。
3. **`RuhiSessionBridge.swift`（[`RuhiSessionBridge.swift`](../ruhi-session/include/RuhiSessionBridge.swift)）**：
   - 以 `NSLock` 確保跨執行緒存取安全，將 C-ABI 指標操作與 `ruhi_session_free_string()` 記憶體釋放邏輯封裝為具 `Codable` / `Sendable` 特性的 `RuhiSessionSnapshot` Swift 型別。
4. **`ruhi-macos`（`IMKInputController` ＋ `NSPanel` ＋ SwiftUI）**：
   - **`IMKInputController` 控制器**：介接 macOS InputMethodKit，處理 `handle(_ event: NSEvent!, client sender: Any!)` 按鍵分派、組字標記（Marked Text / Preedit）更新及最終確認文字（`insertText`）提交。
   - **浮動候選字視窗（`NSPanel`）**：採無焦點搶佔（Non-activating）浮動面板繪製垂直或水平候選字詞列表與模式徽章，隨游標矩形座標（`attributesForCharacterIndex`）動態跟隨。
   - **SwiftUI 偏好設定介面**：透過狀態列圖示或輸入法選單開啟，並透過 `ruhi_session_apply_config()` 即時套用組態變更。

---

## 二、系統整合拓撲

```mermaid
flowchart TD
    subgraph HostOS["macOS 桌面系統 (InputMethodKit)"]
        AppClient["前景應用程式 (IMKTextInput Client)"]
        IMKServer["IMKServer (如喜輸入法服務)"]
    end

    subgraph RuhiApp["RuhI.app/Contents/MacOS/RuhI (Universal Binary)"]
        IMKCtrl["IMKInputController + RuhiKeyMapper"]
        CandPanel["NSPanel 浮動候選字視窗 + SwiftUI 偏好設定"]
        SwiftBridge["RuhiSessionBridge.swift (NSLock + JSONDecoder)"]
        CABI["統一 C-ABI 介面 (ruhi_session.h)"]
        StaticLib["靜態連結核心 (libruhi_session.a)"]
    end

    subgraph NeuralIPC["神經重排守護服務 (選配啟用)"]
        RerankerProc["RuhI.app/Contents/MacOS/ruhi_reranker"]
        UnixSock["Unix Domain Socket ($TMPDIR/ruhi_neural_reranker_v1.sock)"]
    end

    subgraph DataPaths["資料與模型載入路徑"]
        UserData["~/Library/Application Support/RuhI/data/ (使用者優先)"]
        BundleData["RuhI.app/Contents/Resources/data/ (套件內建)"]
    end

    AppClient <--> IMKServer
    IMKServer <--> IMKCtrl
    IMKCtrl <--> CandPanel
    IMKCtrl <--> SwiftBridge
    SwiftBridge <--> CABI
    CABI <--> StaticLib
    StaticLib <--> DataPaths
    StaticLib <-->|RNQ1 / RNR1 二進位幀| UnixSock
    UnixSock <--> RerankerProc
    RerankerProc <--> DataPaths
```

---

## 三、統一 C-ABI 介面與鍵盤事件對應

`RuhiSessionBridge.swift` 透過 Swift `-import-objc-header` 匯入 [`ruhi_session.h`](../ruhi-session/include/ruhi_session.h)，所有由 Rust 核心配置的 UTF-8 JSON 字串皆於 `callAndDecode()` 的 `defer` 區塊中呼叫 `ruhi_session_free_string()` 釋放，避免記憶體洩漏：

| 功能分類 | C-ABI 函式 | `RuhiSessionBridge` 方法 | 說明 |
|:---|:---|:---|:---|
| 會話建立與釋放 | `ruhi_session_create` / `ruhi_session_destroy` | `init?(dataDir:configJson:)` / `close()` | 載入詞庫與初始化個人快取 |
| 組態熱更新 | `ruhi_session_apply_config` | `applyConfig(_:)` | 即時套用鍵盤排列、選字與重排設定 |
| 按鍵處理 | `ruhi_session_process_key_str` | `processKey(_:)` | 由 `RuhiKeyMapper` 將 `NSEvent` 轉為標準按鍵字串 |
| 模式與全半形切換 | `ruhi_session_toggle_mode` / `cycle_mode` / `set_keyboard_mode` / `toggle_fullwidth` | `toggleMode()` / `cycleMode(forward:)` / `setKeyboardMode(_:)` / `toggleFullwidth()` | 中英文切換、雙拼／形碼模式切換與全半形控制 |
| 候選操作與游標 | `ruhi_session_select_candidate` / `commit_all` / `reset` / `set_cursor_pos` | `selectCandidate(index:)` / `commitAll()` / `reset()` / `setCursorPos(_:)` | 選字提交、清空組字或移動編修游標 |
| 狀態查詢與直接輸入 | `ruhi_session_get_state` / `ruhi_session_insert_direct_text` | `getState()` / `insertDirectText(_:)` | 讀取狀態快照或依標點提交策略輸入符號 |

---

## 四、Universal Binary 編譯與套件結構

### 1. 建置腳本（[`scripts/build_macos.sh`](../scripts/build_macos.sh)）
建置腳本支援雙架構（`universal`）或單一架構（`arm64` / `x86_64`）編譯，完整流程如下：

1. **Rust 核心跨架構編譯**：分別針對 `aarch64-apple-darwin` 與 `x86_64-apple-darwin` 編譯 `libruhi_session.a`（`ruhi-session`）與 `ruhi_reranker`（`ruhi-core`），並透過 `lipo -create` 合併為 Universal Binary。
2. **形音碼表預編譯**：編譯主機端 `ruhi_lkbin`；若缺少 `longkan.bin`，則自動由 `ruhi_lexicon/data/longkan.tsv` 建置。
3. **自動化測試驗證**：依序執行 `ruhi-session` 測試、`ruhi-core` 的 `neural_reranker` 測試，以及連結主機架構 `libruhi_session.a` 之 `test_ruhi_macos_bridge.swift` 端到端整合測試（可透過 `--skip-tests` 略過）。
4. **Swift 執行檔編譯與合併**：以 `swiftc` 編譯 `ruhi-macos/Sources/*.swift` 與 `RuhiSessionBridge.swift`（因 `main.swift` 為頂層進入點，故不傳入 `-parse-as-library`），分別連結對應架構的 `libruhi_session.a` 及 `Cocoa`、`InputMethodKit`、`Carbon`、`SwiftUI` 框架，再以 `lipo -create` 合併為 Universal `RuhI` 執行檔。
5. **圖示、資源封裝與 Ad-hoc 簽章**：自 `assets/ruhi_icon_preview.png` 產生 `RuhI.icns`，過濾同步 Git 追蹤之乾淨官方詞庫與已驗證 `.bin` 模型至 `Contents/Resources/data/`，並以 `codesign --force --deep --sign -` 執行本機臨時簽章與嚴格校驗。

#### 常用建置指令範例
```bash
# 預設建置 Universal Binary (arm64 + x86_64) 並執行完整測試
chmod +x scripts/build_macos.sh
./scripts/build_macos.sh --arch universal

# 僅建置 Apple Silicon 版本並帶入外部下載的模型目錄
./scripts/build_macos.sh --arch arm64 --extra-data-dir /path/to/models

# 指定版本號並略過測試（僅限快速打包驗證）
./scripts/build_macos.sh --version 1.0.0 --skip-tests
```

### 2. `.app` 與發布套件目錄結構
建置完成後，產物位於 `dist/` 目錄：

- **`dist/RuhI.app`**：
  ```text
  RuhI.app/
  └── Contents/
      ├── Info.plist                # InputMethodConnectionName 與輸入法中繼資料
      ├── MacOS/
      │   ├── RuhI                  # Universal Binary (arm64 + x86_64) 主程式
      │   └── ruhi_reranker         # Universal Binary (arm64 + x86_64) 神經重排服務
      └── Resources/
          ├── RuhI.icns             # 應用程式圖示
          ├── USER_MANUAL.md        # 使用者手冊
          ├── LICENSE
          ├── THIRD_PARTY_LICENSES.md
          └── data/                 # 官方詞庫、構式表與二進位模型
  ```
- **`dist/RuhI_v<版本>_macOS_<架構>.zip`（含 `.sha256`）**：內含 `RuhI.app`、`install_macos.command`、`uninstall_macos.command` 與 `README_macOS.txt`，適合一般使用者免管理員權限安裝。
- **`dist/RuhI_v<版本>_macOS_<架構>.pkg`（含 `.sha256`）**：透過 `pkgbuild` 封裝，預設安裝目標為 `/Library/Input Methods/RuhI.app`，適合全機統一部署。

### 3. GitHub Actions 自動化建置（[`.github/workflows/macos-build.yml`](../.github/workflows/macos-build.yml)）
當 `ruhi-core/**`、`ruhi-session/**`、`ruhi-macos/**`、`scripts/build_macos.sh` 或工作流程檔有變動時，於 `macos-latest` 執行環境自動安裝雙架構 Rust Toolchain、執行 `./scripts/build_macos.sh --arch universal`、以 `lipo -info` 驗證 `arm64` 與 `x86_64` 雙架構均已內嵌於 `RuhI` 與 `ruhi_reranker`，並上傳 `.zip` 與 `.pkg` 建置產物。

---

## 五、無付費開發者憑證之本機 MacBook 安裝教學

因社群發布版採用 `codesign --force --deep --sign -` 執行本機臨時簽章（Ad-hoc Signing），未經 Apple Developer ID 公證（Notarization），故下載 `.zip` 後請依下列步驟安裝：

### 方式 A：使用一鍵安裝腳本（建議）
1. 解壓縮 `RuhI_v<版本>_macOS_universal.zip`。
2. 開啟終端機進入解壓縮目錄並執行安裝腳本：
   ```bash
   chmod +x install_macos.command
   ./install_macos.command
   ```
   該腳本會自動完成以下動作：
   - 將 `RuhI.app` 複製至 `~/Library/Input Methods/RuhI.app`（使用者個人目錄，無須 `sudo`）。
   - 執行 `xattr -cr ~/Library/Input\ Methods/RuhI.app`，清除瀏覽器下載附加的 `com.apple.quarantine` Gatekeeper 隔離屬性。
   - 終止舊版 `RuhI` 與 `ruhi_reranker` 進程以便新版本生效。

### 方式 B：手動指令安裝
```bash
mkdir -p ~/Library/Input\ Methods
cp -R RuhI.app ~/Library/Input\ Methods/
xattr -cr ~/Library/Input\ Methods/RuhI.app
pkill -x RuhI || true
```

### 啟用輸入法
1. 開啟「**系統設定**」➔「**鍵盤**」➔「**輸入方式**」旁的「**編輯⋯**」。
2. 點擊左下角「**+**」，於「**繁體中文**」分類中找到「**如喜（RuhI）**」，按「**加入**」。
3. 若輸入法列表尚未出現「如喜（RuhI）」，請登出 macOS 後重新登入，讓 `InputMethodKit` 重新掃描 `~/Library/Input Methods/` 目錄。

### 解除安裝
執行解壓縮目錄內的 `uninstall_macos.command`（或手動刪除 `~/Library/Input Methods/RuhI.app`）。個人詞庫與偏好設定位於 `~/Library/Application Support/RuhI/`，預設不會在升級或一般移除時刪除。

---

## 六、選配統計與雙向神經語言模型掛載

為兼顧 Git 儲存庫輕量化與授權彈性，以下大容量二進位模型為選配元件：
- `ngram_zh_tw.bin`：繁體中文統計 N-gram 語言模型。
- `rlnm_zh_tw.bin`：左至右（L2R）輕量 INT8 神經重排序模型。
- `rlnm_zh_tw_r2l.bin`：右至左（R2L）逆向補充評分模型（與 `rlnm_zh_tw.bin` 位於同目錄時自動載入）。

### 掛載與優先順序
1. **使用者獨立資料目錄（建議）**：將上述 `.bin` 檔複製至：
   ```text
   ~/Library/Application Support/RuhI/data/
   ```
   此路徑於軟體更新替換 `RuhI.app` 時不會遭到覆寫。
2. **套件內建資源目錄**：置於 `RuhI.app/Contents/Resources/data/`。於建置階段可透過 `--extra-data-dir <模型目錄>` 參數直接打包進 `.app`、`.zip` 與 `.pkg`。
3. **本機守護進程 IPC 機制**：當偵測到神經模型且啟用重排序時，`ruhi_reranker` 會透過 Unix Domain Socket（優先讀取 `$XDG_RUNTIME_DIR/ruhi_neural_reranker_v1.sock`，於標準 macOS 環境則解析至 `std::env::temp_dir()/ruhi_neural_reranker_v1.sock`，即 `$TMPDIR` 目錄下）以 `RNQ1` / `RNR1` 小端序二進位幀進行低延遲推論。

---

## 七、與 Phase 3 iOS 平台共用核心與唯讀 `mmap` 銜接藍圖

`ruhi-macos` 所建立的技術分層可直接延續至 Phase 3 iOS 鍵盤延伸模組（Keyboard Extension）：

1. **百分百共用 Swift 橋接層**：[`RuhiSessionBridge.swift`](../ruhi-session/include/RuhiSessionBridge.swift) 僅相依於 `Foundation` 與 [`ruhi_session.h`](../ruhi-session/include/ruhi_session.h)，無任何 `AppKit` 或 `InputMethodKit` 耦合，可直接編譯至 iOS `UIInputViewController` 目標，並以 `xcbuild` / `xcodebuild -create-xcframework` 將 `aarch64-apple-ios`、`aarch64-apple-ios-sim` 與 `aarch64-apple-darwin` 整合為單一 `RuhiSession.xcframework`。
2. **對應 iOS 記憶體上限之唯讀 `mmap` 架構**：iOS 第三方鍵盤延伸模組通常受限於約 48–70 MB 之嚴格記憶體配額。透過強化 `ruhi-core` 對 `longkan.bin`、`kangxi_strokes_bmp.bin` 與 `ngram_zh_tw.bin` 之唯讀記憶體映射（Read-only `mmap`）及詞庫分頁載入機制，作業系統可依頁面需求按需換入（Demand Paging）且將未修改的唯讀分頁標記為可回收快取（Clean Memory），大幅降低常駐匿名記憶體用量。
3. **重排引擎與 App Group 共用容器**：iOS 延伸模組不允許另行派生地端守護進程（如 `ruhi_reranker`），未來可於 `ruhi-session` 內建低記憶體模式之條件編譯旗標（如依記憶體配額停用大型權重常駐或採用 App Group 共用唯讀映射檔），使 macOS 桌面完整版與 iOS 行動輕量版共享一致的輸入邏輯與詞庫資料格式。
