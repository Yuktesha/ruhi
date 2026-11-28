# RuhI (如喜) Linux 跨平台與 Fcitx5 架構規格書
> **文件版本**：v1.1.0  
> **更新日期**：2026-11-29  
> **面向目標**：Linux 開源社群、Debian / Ubuntu、Arch AUR 與 Fedora 維護者及開發人員

---

## 🎯 一、核心架構：純 Rust 會話核心與 Fcitx5 跨平台分層

如喜（RuhI）在 Linux 平台採用「**純 Rust 語言引擎（`ruhi-core`）＋ 統一跨平台 C-ABI 會話層（`ruhi-session`）＋ Fcitx5 C++ 橋接模組（`ruhi-linux`）**」三層分離架構，與 Windows TSF 外層完全解耦：

1. **`ruhi-core`（純標準 Rust 演算法與推理核心）**：
   - 零 Win32 API 相依，原生支援 Linux `x86_64` / `aarch64` / `RISC-V`。
   - 包含許氏／標準／倚天 26 鍵雙拼 FSM、正統 Viterbi Trellis 動態規劃、Layer 1 構式矩陣、龍龕形音 4 碼（`longkan.bin`）、四角號碼、倉頡、行列 30、日文羅馬字、韓文羅馬字與 24 萬+ 詞條標準詞庫。
   - 內建獨立程序二進位守護進程 **`ruhi_reranker`**，透過 Unix Domain Socket 提供雙向（L2R + R2L）INT8 神經重排序推論，具 `15 ms` 硬逾時與靜默回退機制。
2. **`ruhi-session`（`libruhi_session.so` ＋ [`ruhi_session.h`](../ruhi-session/include/ruhi_session.h)）**：
   - 封裝執行緒安全之 `RuhiSessionHandle`，以統一 C-ABI 與 UTF-8 JSON 狀態快照對接 Linux Fcitx5、Android JNI、macOS 與 iOS 宿主框架。
3. **`ruhi-linux`（`ruhi.so`，Fcitx5 `InputMethodEngineV2` 外掛）**：
   - 以 C++17 實作 `fcitx::InputMethodEngineV2`，透過 `FCITX_ADDON_FACTORY(ruhi_fcitx5::RuhiAddonFactory)` 匯出 `fcitx_addon_factory_instance` 進入點。
   - 支援 Wayland / X11 環境下之組字游標（Preedit）、分頁候選詞視窗（Candidate List）、輔助狀態徽章（`subModeLabelImpl`）及詞庫自動偵測。

---

## 🐧 二、系統整合拓撲

```mermaid
flowchart TD
    subgraph HostSystem["Linux 桌面環境 (Wayland / X11)"]
        Fcitx5Core["Fcitx5 核心守護進程 (fcitx5)"]
        Fcitx5UI["Fcitx5 候選字視窗 (ClassicUI / Wayland Native)"]
    end

    subgraph RuhiPlugin["如喜 Fcitx5 外掛模組 (fcitx5-ruhi)"]
        EngineGlue["ruhi.so (InputMethodEngineV2 C++17)"]
        CABI["統一 C-ABI 介面 (ruhi_session.h)"]
        RuhiSessionSO["會話核心共享庫 (libruhi_session.so)"]
    end

    subgraph NeuralIPC["神經重排守護服務 (選配啟用)"]
        RerankerProc["ruhi_reranker 單例進程"]
        UnixSock["Unix Domain Socket ($XDG_RUNTIME_DIR/ruhi_neural_reranker_v1.sock)"]
    end

    subgraph DataFiles["資料目錄 (~/.local/share/ruhi/data 或 /usr/share/ruhi/data)"]
        Lexicons["詞庫與構式表 (lexicon_core.tsv, transitions_user.tsv, patterns_user.jsonl)"]
        Models["二進位模型 (ngram_zh_tw.bin, longkan.bin, rlnm_zh_tw.bin, rlnm_zh_tw_r2l.bin)"]
    end

    Fcitx5Core <--> EngineGlue
    EngineGlue <--> CABI
    CABI <--> RuhiSessionSO
    RuhiSessionSO <--> DataFiles
    RuhiSessionSO <-->|RNQ1 / RNR1 二進位幀| UnixSock
    UnixSock <--> RerankerProc
    RerankerProc <--> Models
    Fcitx5Core --> Fcitx5UI
```

---

## 🛠️ 三、統一 C-ABI 介面規格（[`ruhi_session.h`](../ruhi-session/include/ruhi_session.h)）

`libruhi_session.so` 匯出以下標準 C 呼叫約定函式（所有回傳的 UTF-8 JSON 字串皆須由呼叫端以 `ruhi_session_free_string()` 釋放）：

```c
typedef struct RuhiSessionHandle RuhiSessionHandle;

// 1. 會話生命週期
RuhiSessionHandle *ruhi_session_create(const char *data_dir, const char *config_json);
void ruhi_session_destroy(RuhiSessionHandle *handle);
char *ruhi_session_apply_config(RuhiSessionHandle *handle, const char *config_json);

// 2. 按鍵與模式操作
char *ruhi_session_process_key_str(RuhiSessionHandle *handle, const char *key_str);
char *ruhi_session_toggle_mode(RuhiSessionHandle *handle);
char *ruhi_session_cycle_mode(RuhiSessionHandle *handle, int32_t forward);
char *ruhi_session_toggle_fullwidth(RuhiSessionHandle *handle);
char *ruhi_session_set_keyboard_mode(RuhiSessionHandle *handle, const char *mode_str);
char *ruhi_session_insert_direct_text(RuhiSessionHandle *handle, const char *text_str);
char *ruhi_session_set_cursor_pos(RuhiSessionHandle *handle, int32_t pos);

// 3. 候選選字與狀態快照
char *ruhi_session_select_candidate(RuhiSessionHandle *handle, int32_t index);
char *ruhi_session_commit_all(RuhiSessionHandle *handle);
char *ruhi_session_reset(RuhiSessionHandle *handle);
char *ruhi_session_get_state(RuhiSessionHandle *handle);

// 4. 記憶體釋放
void ruhi_session_free_string(char *ptr);
```

### 資料目錄與組態解析順序（`RuhiFcitx5Engine`）
1. **官方詞庫路徑（`dataDir_`）**：依序檢查 `RUHI_DATA_DIR` 環境變數 → `$XDG_DATA_HOME/ruhi/data`（或 `~/.local/share/ruhi/data`）→ `/usr/share/ruhi/data`（須包含 `lexicon_core.tsv`）。
2. **使用者資料路徑（`userDataDir_`）**：`$XDG_DATA_HOME/ruhi` 或 `~/.local/share/ruhi`。
3. **組態設定檔**：讀取 `$XDG_CONFIG_HOME/ruhi/config.json`（或 `~/.config/ruhi/config.json`）；若偵測到 `rlnm_zh_tw.bin` 存在且未明確覆寫，預設自動啟用 `enable_neural_reranker: true`。

---

## ⚡ 四、`ruhi_reranker` Unix Domain Socket 與二進位 IPC 協定

在 Linux 平台，`ruhi_reranker` 透過 Unix Domain Socket 提供本機單例重排序服務，並具備 `0600` 檔案權限保護與預熱快取：

- **預設 Socket 路徑**（由 `resolve_unix_socket_path` 解析）：
  - `$XDG_RUNTIME_DIR/ruhi_neural_reranker_v1.sock`
  - 若 `XDG_RUNTIME_DIR` 未設定或目錄不存在，則回退至 `std::env::temp_dir()/ruhi_neural_reranker_v1.sock`（通常為 `/tmp/ruhi_neural_reranker_v1.sock`）。
  - 亦支援 `--pipe /path/to/custom.sock` 供測試隔離使用。
- **幀傳輸格式（4-Byte 小端長度前綴，上限 `MAX_IPC_FRAME_BYTES = 1_048_576` 位元組）**：
  - **請求幀 `RNQ1`**（`encode_request`）：
    - `0..4`：`b"RNQ1"`（Magic）
    - `4..12`：`req_id`（`u64` LE）
    - `12..14`：`timeout_ms`（`u16` LE）
    - `14..16`：`prefix_len`（`u16` LE）
    - `16..16+prefix_len`：UTF-8 前文（`prefix`）
    - 次 `2 bytes`：`k`（`u16` LE，候選數）
    - 重複 `k` 次：`cand_len`（`u16` LE）＋ UTF-8 候選字串
  - **回應幀 `RNR1`**（`decode_response`）：
    - `0..4`：`b"RNR1"`（Magic）
    - `4..12`：`req_id`（`u64` LE）
    - `12`：`status`（`u8`，`0` 表示成功）
    - `13..15`：`k`（`u16` LE）
    - `15..15+4*k`：`k` 筆雙向混合分數（`f32` LE）

---

## 📦 五、Linux 編譯、測試與三軌打包方案

### 1. CMake 與 CTest 整合測試（[`CMakeLists.txt`](../ruhi-linux/CMakeLists.txt)）
```bash
cargo build --release --manifest-path ruhi-session/Cargo.toml
cargo build --release --manifest-path ruhi-core/Cargo.toml --bin ruhi_reranker

cmake -B build-linux -S ruhi-linux \
    -DCMAKE_BUILD_TYPE=Release \
    -DRUHI_SESSION_LIB_DIR="${PWD}/ruhi-session/target/release"
cmake --build build-linux --parallel

RUHI_TEST_DATA_DIR="${PWD}/ruhi_lexicon/data" \
    ctest --test-dir build-linux --output-on-failure
```
上述流程會編譯 `ruhi.so` 並執行 `test_ruhi_session_cabi` C-ABI 端到端整合測試；亦可用 `nm -D build-linux/ruhi.so | grep fcitx_addon_factory_instance` 驗證 Fcitx5 工廠進入點符號。

### 2. Debian / Ubuntu（`.deb`）與可攜式壓縮包（`.tar.gz`）
執行自動化打包腳本 [`scripts/package_linux.sh`](../scripts/package_linux.sh)：
```bash
chmod +x scripts/package_linux.sh
./scripts/package_linux.sh
```
產物位於 `dist/` 目錄：
- **`dist/fcitx5-ruhi_1.0.0_amd64.deb`**（含 `.sha256`）：若系統具備 `dpkg-deb`，依 Multiarch 規範封裝至 `/usr/lib/x86_64-linux-gnu/libruhi_session.so`、`/usr/lib/x86_64-linux-gnu/fcitx5/ruhi.so`、`/usr/bin/ruhi_reranker`、`/usr/share/fcitx5/` 與 `/usr/share/ruhi/data/`。安裝指令：
  ```bash
  sudo apt install ./dist/fcitx5-ruhi_1.0.0_amd64.deb
  ```
- **`dist/RuhI_v1.0.0_Linux_x86_64.tar.gz`**（含 `.sha256`）：內附乾淨官方詞庫、使用者範本（`user_dict.tsv`、`user_cache_lm.tsv`、`variant_prefs.json`）與 `install.sh` / `uninstall.sh`（支援預設 `--user` 安裝至 `~/.local/` 與 `--system` 全域安裝）：
  ```bash
  tar -xzf dist/RuhI_v1.0.0_Linux_x86_64.tar.gz
  cd RuhI_v1.0.0_Linux_x86_64
  ./install.sh
  ```

### 3. Arch Linux AUR（[`PKGBUILD`](../ruhi-linux/packaging/PKGBUILD)）
專案已維護正式 [`ruhi-linux/packaging/PKGBUILD`](../ruhi-linux/packaging/PKGBUILD)，可直接透過 `makepkg` 建置並安裝：
```bash
cd ruhi-linux/packaging
makepkg -si
```

### 4. 本機開發者一鍵建置腳本（[`scripts/install_linux.sh`](../scripts/install_linux.sh)）
適合在本機快速編譯 `libruhi_session.so`、`ruhi_reranker`、同步官方詞庫至 `~/.local/share/ruhi/data/`，並在偵測到 CMake 與 `Fcitx5Core` 時自動編譯執行 CTest 並部署 `ruhi.so` 至 `~/.local/lib/fcitx5/`：
```bash
chmod +x scripts/install_linux.sh
./scripts/install_linux.sh
```
安裝完成後執行 `fcitx5 -r` 重新載入守護進程，於 Fcitx5 設定介面加入「**如喜（RuhI）**」即可啟用。
