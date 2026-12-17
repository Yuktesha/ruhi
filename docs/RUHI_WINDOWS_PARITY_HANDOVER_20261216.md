# 如喜（RuhI）Windows TSF 介面與功能對齊 Linux 交接文件（2026-12-16）

> **交接目的**：Ubuntu（Linux）端已依使用者實測回饋完成 6 項功能與介面強化（含中英切換觸發鍵三段設定、倒退鍵三段刪除模式、懸浮輸入座動態字級自適應、輸入座設定按鈕、PNG 圖示相容、以及背景常駐與斷線防護）。本文件整理 Windows 端（`ruhi-tsf`、`ruhi_reranker.exe`、`ruhi-settings.exe`）須對齊實作之精準規格、檔案位置與驗證守門清單，確保雙平台體感與 `config.json` 設定完全同步。

---

## 一、已完成之跨平台共用底座（Linux 端本次已提交）

以下模組於 Windows 端拉取最新本機 Commit 後即可直接共用，無須重複開發：

1. **純 Rust 核心引擎（[`ruhi-core/src/engine.rs`](../ruhi-core/src/engine.rs)）**：
   - 新增 `RuhiEngine::normalize_backspace_mode(&str)`、`RuhiEngine::backspace_mode(&self)`、`RuhiEngine::set_backspace_mode(&mut self, &str)`。
   - **已採用 `OnceLock` 旁表（`BACKSPACE_MODE_STORE`，以 `symbol_tree_key()` 索引）維持 `size_of::<RuhiEngine>()` 零變動**，並在 `Drop` 時自動清理。
   - `process_key_str` 已完整支援三種模式：
     - `"three_tier"`（預設，相容舊值 `"component"`）：`BackSpace` 刪注音符號、`Shift+BackSpace` 刪整字、`Ctrl+BackSpace` 刪整詞。
     - `"char"`（新酷音／自然等模式）：未完成注音時 `BackSpace` 刪注音符號；已完成字時 `BackSpace` 直接刪整字（含句末與句中游標）；`Shift+BackSpace` 退注音符號；`Ctrl+BackSpace` 刪整詞。
     - `"phonetic"`（GBoard 等模式）：`BackSpace` 與 `Shift+BackSpace` 皆逐一退回注音符號；`Ctrl+BackSpace` 刪整詞。
2. **跨平台會話核心（[`ruhi-session/src/session.rs`](../ruhi-session/src/session.rs)）**：
   - `RuhiSessionConfig` 已新增 `mode_switch_key`（預設 `"capslock_and_long_shift"`）與 `backspace_mode`（預設 `"three_tier"`），並於 `apply_config_internal` 與 `ensure_runtime_bindings` 同步至 `RuhiEngine`。
3. **偏好設定同步與原生設定介面（[`ruhi-settings/src/config_sync.rs`](../ruhi-settings/src/config_sync.rs)、[`ruhi-settings/src/main.rs`](../ruhi-settings/src/main.rs)）**：
   - `KeyboardSettings` 已新增 `mode_switch_key` 並正規化 `backspace_mode`，同步讀寫 `settings_config.json` 與扁平化 `config.json`。
   - 鍵盤設定頁已加入兩組 `two_tier_radio` 選項：「中英／模式切換觸發鍵」與「倒退鍵（BackSpace）刪除模式」。
4. **Linux IBus / Settings 前端與圖資（已完工）**：
   - [`ibus_engine_ruhi.py`](../ruhi-linux/ibus/ibus_engine_ruhi.py)、[`ruhi.xml`](../ruhi-linux/ibus/ruhi.xml)、[`install_ibus_ruhi.sh`](../ruhi-linux/ibus/install_ibus_ruhi.sh)、[`package_linux.sh`](../scripts/package_linux.sh)、[`assets/ruhi.png`](../assets/ruhi.png)（128×128）、[`assets/ruhi_48.png`](../assets/ruhi_48.png)（48×48）、[`assets/ruhi-settings.png`](../assets/ruhi-settings.png)、[`ruhi-settings/src/main.rs`](../ruhi-settings/src/main.rs)（Wayland 接力置頂／`.with_app_id("ruhi-settings")`／UI 縮放即時持久化）與 [`theme_engine.rs`](../ruhi-settings/atg_lib/src/theme_engine.rs)（跨發行版字型探勘）。
5. **Windows 輸入座視覺與螢幕邊緣對齊（[`ruhi-tsf/src/candidate_window.rs`](../ruhi-tsf/src/candidate_window.rs) — 已由 Ubuntu 端完成原始碼更新，待 Windows 端 `cargo test` 編譯驗證）**：
   - 取消 `compute_desk_geometry` 在游標靠近右側時過度限縮單行字數上限（`right_avail_w` ➔ 改以完整 `screen_avail_w` 計算單行字數，搭配 `fx.clamp(min_x, max_x)` 與底部上移自動對齊游標），確保右緣不提早折行。
   - 啟用 Windows 11 DWM 原生圓角（`apply_dwm_window_theme`）與統一無巢狀雙框平面風格：加入 `fill_round_rect`、`draw_hsep_line` 分隔線、圓角候選字高亮、`插入/覆蓋` 及 `半/全 · 模式` 香檳金圓角狀態膠囊。
   - 新增單元測試 `test_compute_desk_geometry_right_edge_shifts_without_early_wrap`。
6. **跨平台版號統一對齊（`0.9.26.12.16`）**：已同步更新 `about_dialog.rs`、`ruhi-settings/src/main.rs`、`ruhi_setup.iss`、`build.gradle.kts`（`versionCode = 17`）、`Info.plist`（`CFBundleVersion = 17`）、Linux XML/PKGBUILD/IBus、`README.md` 與 `CHANGELOG.md`。

---

## 二、COM ABI 零變動紅線（Windows 實作前必讀）

[`ruhi-tsf/src/service.rs`](../ruhi-tsf/src/service.rs#L769-L832) 之 `compute_layer_a_abi_hash()` 雜湊了 `size_of::<RuhiTextService>()`、`size_of::<RuhiConfig>()` 與 `size_of::<RuhiEngine>()`（`LAYER_B_ABI_EPOCH = 2`）。

- **嚴禁**直接在 `RuhiTextService` 或 `RuhiConfig` 結構體新增欄位，否則會改變 COM ABI Hash 並破壞 `scripts/hot_reload.ps1` 免登出熱重載。
- **正確做法**：於 `ruhi-tsf` 內採用 `OnceLock`／`Atomic*` 旁表（以 `self` 指標位址或設定檔路徑快取索引）讀取 `config.json` 中之 `mode_switch_key`、`backspace_mode` 與追蹤 Shift 長按狀態。

---

## 三、Windows 端對齊任務清單（依優先順序）

### 任務 1：中英／模式切換觸發鍵（`mode_switch_key`）

- **設定鍵名與語意**（已由 `ruhi-settings` 寫入 `config.json`）：
  - `"capslock_and_long_shift"`（**預設推薦**）：單按 `Caps Lock` 立即切換；若按住左／右 `Shift` 達 **`350 ms`** 且期間未按任何其他鍵，放開時切換輸入模式（徹底解決遠端桌面 / VNC 抓不到 CapsLock 的問題）。
  - `"capslock"`：僅使用 `Caps Lock` 切換，單按或長按 `Shift` 皆不觸發。
  - `"shift"`：短按左／右 `Shift` 且未搭配其他鍵，放開時立即切換中英文（相容 Rime／酷音習慣）；此時 `Caps Lock` 單按**交還系統原生大小寫鎖定**（`Ctrl+CapsLock` 仍可依多模式設定循環切換）。
- **Windows 端實作位置**：
  1. [`ruhi-tsf/src/service.rs`](../ruhi-tsf/src/service.rs)：
     - 於旁表讀取並快取 `config.json` 的 `mode_switch_key`（在 `invalidate_config_cache()` 時同步刷新）。
     - **Shift 按下／放開追蹤**：目前 [`OnTestKeyUp` / `OnKeyUp`](../ruhi-tsf/src/service.rs#L5749-L5759) 皆直接回傳 `false`。請在 `OnTestKeyDown`／`OnKeyDown` 追蹤 `VK_SHIFT` / `VK_LSHIFT` / `VK_RSHIFT` 首次按下時間戳（`Instant`），只要期間有任意非 Shift 鍵、另一側 Shift 或 Ctrl/Alt/Win 按下即標記 `tainted = true`；於 `OnTestKeyUp`／`OnKeyUp` 偵測對應 Shift 放開且未 `tainted` 時，依 `mode_switch_key` 判斷（`"shift"` 直接觸發，`"capslock_and_long_shift"` 須 `elapsed >= 350ms`）呼叫 `switch_keyboard_mode_action(ctx, "last_two")` 並顯示模式膠囊 `show_mode_toast`（註：留意 TSF 鍵盤事件是否於 `OnTestKeyDown` 已消耗或交由 `OnKeyUp` 處理，避免單次放開觸發兩次）。
     - **`VK_CAPITAL` 與大寫狀態處理**：參考 [`service.rs` L3044–3074](../ruhi-tsf/src/service.rs#L3044-L3074) 及 [`service.rs` L5898–5903](../ruhi-tsf/src/service.rs#L5898-L5903) 之 `is_caps_effective`：當 `mode_switch_key == "shift"` 時，視同「單按 CapsLock 不接管（交還原生大小寫鎖定）」，且輸入英文／大小寫時尊重系統實際 CapsLock 狀態。
  2. [`ruhi-tsf/src/candidate_window.rs`](../ruhi-tsf/src/candidate_window.rs)：
     - 檢查 `show_mode_toast` 與工作列右鍵選單 [`show_taskbar_ri_menu`](../ruhi-tsf/src/candidate_window.rs#L4685-L4790) 中的熱鍵說明文字，依目前 `mode_switch_key` 動態顯示（例如 `CapsLock／長按 Shift`、`單按 Shift`、`CapsLock`），並可視需要於右鍵選單加入切換觸發鍵子選單。

### 任務 2：倒退鍵刪除模式（`backspace_mode`）串通

- **設定鍵名與語意**：`"three_tier"`（預設，相容舊值 `"component"`）／`"char"`（新酷音／自然刪整字）／`"phonetic"`（GBoard 純逐碼刪注音）。
- **Windows 端實作位置**：
  - [`ruhi-tsf/src/service.rs`](../ruhi-tsf/src/service.rs#L5179-L5188)：
    1. 設定載入／熱重載時自 `config.json` 讀取 `backspace_mode`，呼叫 `engine.set_backspace_mode(&bs_mode)`。
    2. 檢查 `VK_BACK` 處理區（L5179–5188）：目前仍硬寫 `if is_ctrl { pop_word() } else if is_shift { pop_syllable() } else { pop_component() }`。請對齊 `engine.backspace_mode()`：
       - 若為 `"char"`：在 `!is_ctrl && !is_shift` 且 `!engine.fsm.has_pending() && !engine.is_latin_mode` 時呼叫 `engine.pop_syllable()`（對已完成字直接刪整字，未完成注音先退注音符號）；而 `is_shift && !is_ctrl` 時改呼叫 `engine.pop_component()`（提供退注音微調逃生口）。
       - 若為 `"phonetic"`：在 `!is_ctrl`（含 `BackSpace` 與 `Shift+BackSpace`）皆呼叫 `engine.pop_component()`。
       - 若為 `"three_tier"`：維持原本三段分派；三種模式下 `Ctrl+BackSpace` 一律呼叫 `engine.pop_word()`。
    3. 同步確認 `pending_compose`（已整合段）之 `BackSpace` 行為與上述一致（在 `pending_compose` 階段皆已為完成字元，原逐字刪除即與酷音一致）。

### 任務 3：首次啟動預設字級與高解析度／DPI 自適應檢核

- **Linux 端參考基準**：[`ibus_engine_ruhi.py` `compute_auto_desk_defaults`](../ruhi-linux/ibus/ibus_engine_ruhi.py#L192-L202) 僅在 `config.json` 尚未出現 `font_size`／`candidate_font_size`／`max_composition_chars` 時依螢幕邏輯解析度換算（如 1080p 給 `26/19/22`，原生未縮放 4K 給 `50/32/25`）；一旦使用者修改並存檔後即完全尊重使用者數值。
- **Windows 端檢核位置**：
  - [`ruhi-tsf/src/service.rs` L1007–1008](../ruhi-tsf/src/service.rs#L1007-L1008)（目前預設 `font_size = 32`、`candidate_font_size = 24` 並於 [`candidate_window.rs`](../ruhi-tsf/src/candidate_window.rs) 乘以 `dpi_scale`）與 [`installer/ruhi_setup.iss`](../installer/ruhi_setup.iss) 初次安裝寫入的預設 `config.json`／`settings_config.json`。
  - 確認 1080p（100% DPI）與 4K（150%／200%／100% DPI）首次安裝開啟輸入座的預設顯示大小是否與 Linux 端一致舒服，且絕不覆蓋已自訂數值的使用者。

### 任務 4：懸浮輸入座狀態列功能與提示對齊

- Linux 懸浮輸入座底部狀態列現包含：`如喜·徽章`、`插入/覆蓋`、`鎖定 (Ctrl+L)`、`救援 (Ctrl+Z)`、右側提示字與最右端 `⚙` 設定按鈕。
- Windows [`candidate_window.rs`](../ruhi-tsf/src/candidate_window.rs#L3653-L3725) 已有 `⚙` 按鈕、`調校▾` 即時外觀調校列與模式／全半形指標。請確認：
  - 是否在 Windows 狀態列補上 `鎖定`／`救援` 快速點擊按鈕（或確認現有熱鍵提示／右鍵選單與 Linux 一致）。
  - 狀態列提示文字中若提及中英切換熱鍵，需依 `mode_switch_key` 同步切換。

### 任務 5：`ruhi_reranker.exe` Windows Named Pipe 閒置自動退場對齊

- Linux Unix Socket 服務（[`ruhi-core/src/bin/ruhi_reranker.rs`](../ruhi-core/src/bin/ruhi_reranker.rs#L650-L760)）已加入 `--idle-timeout <secs>`（預設 `1800` 秒 = 30 分鐘；`0` 停用），閒置逾時後自動結束並清理 Socket 檔。
- **Windows 端待補齊**：[`win_server::serve_pipe`](../ruhi-core/src/bin/ruhi_reranker.rs#L584-L620) 目前 `ConnectNamedPipe` 為同步阻塞等待，尚未使用 `idle_timeout_secs`。建議於 Windows 端補齊相同 `--idle-timeout` 行為（例如以 watchdog 執行緒偵測逾時後設置停止旗標並透過 Dummy Client Connect 喚醒 `ConnectNamedPipe` 或改用 Overlapped I/O `WaitForSingleObject`），讓雙平台行為完全一致。

### 任務 6：驗證輸入座對齊、重新編譯 Windows 全套產物並填入共用發佈槽

- Ubuntu 端已將 Linux 與 Android 的 **`v0.9.26.12.16`** 產物預先存入共用發佈暫存槽 `E:\releases\ruhi\v0.9.26.12.16\`（`RuhI_v0.9.26.12.16_Linux_x86_64.tar.gz`、`ibus-ruhi_0.9.26.12.16_amd64.deb`、`RuhI_Android_v0.9.26.12.16_arm64.apk` 及其 `.sha256`）。
- 切換至 Windows 並完成上述任務 1–5 與 `candidate_window.rs` 新單元測試編譯驗證後，執行打包產出 `RuhI_Setup_v0.9.26.12.16.exe` 與 `RuhI_v0.9.26.12.16_Windows_x64.zip` 存入 `E:\releases\ruhi\v0.9.26.12.16\`，產生統一 `SHA256SUMS.txt`，確認後再統一建立標籤 `v0.9.26.12.16` 並發佈三平台 GitHub Release。

---

## 四、Windows 端交付前強制驗證清單

1. `cargo test --release --manifest-path C:\ATGprjs\ruhi\ruhi-core\Cargo.toml --lib`（確認通過且 `test_array_collision_audit_and_auto_handover_delivery_261019` 零碰撞）。
2. `cargo test --release --manifest-path C:\ATGprjs\ruhi\ruhi-tsf\Cargo.toml`（補齊 `mode_switch_key` 含 Shift 長按／短按、`backspace_mode` 三模式切換、以及零 COM ABI Hash 變動單元測試）。
3. `cargo test --release --manifest-path C:\ATGprjs\ruhi\ruhi-settings\Cargo.toml` 與 `cargo build --release --manifest-path C:\ATGprjs\ruhi\ruhi-settings\Cargo.toml`。
4. 實測 `ruhi_reranker.exe --idle-timeout 1` Named Pipe 閒置退場。
5. `powershell.exe -NoProfile -ExecutionPolicy Bypass -Command "& { Get-Command -Syntax C:\ATGprjs\ruhi\scripts\hot_reload.ps1 }"` 通過後執行 `scripts/hot_reload.ps1` 完成免登出熱重載實機驗證。

---

## 五、2026-12-16 續修跨平台對齊（輸入座共用抽象層 `ruhi::desk_ui`、拖曳行為設定與 Win11 外框色彩統一）

以下更新皆已在 Ubuntu 端於共用抽象層、C-ABI 與 Windows 原始碼層級同步完成（**嚴守 `compute_layer_a_abi_hash()` 零 COM ABI 結構變動**）；切換至 Windows 端只需拉取最新 Commit 並執行下方編譯／熱重載即可對齊生效：

1. **跨平台輸入座抽象層（Single Source of Truth：[`ruhi-core/src/desk_ui.rs`](../ruhi-core/src/desk_ui.rs)）**：
   - **第一階段**：已將輸入座深／淺色調色盤（`DeskThemePalette`、`DeskCssTokens`）、模式與拖曳正規化（`normalize_desk_display_mode`、`normalize_desk_drag_behavior`）、螢幕自適應字級預設（`compute_auto_desk_defaults`）、定位幾何（`resolve_desk_position`）與拖曳放開狀態機（`evaluate_desk_drag_release`）提取至純 Rust `ruhi::desk_ui` 模組。
   - **第二階段（`DeskViewModel` 狀態投影與零 Python 原生 IBus 引擎）**：
     - `ruhi::desk_ui` 新增模式鍵正規化（`normalize_mode_switch_key`）、模式切換提示與行內標記（`mode_switch_toast_hint`、`mode_switch_menu_hint`、`build_inline_headless_aux_text`），以及統一輸入座畫面投影模型 `DeskViewModel` / `DeskViewInput` / `build_desk_view_model()`（決定 `Hidden` / `CompactSettingsBar` / `FullDesk` 三種版面型態、組字列、候選分頁、模式徽章與左下動作按鈕）。
     - [`ruhi-session/src/ffi.rs`](../ruhi-session/src/ffi.rs) 新增第 5 支無狀態 JSON C-ABI `ruhi_desk_build_view_model_json`（已匯出至 [`ruhi_session.h`](../ruhi-session/include/ruhi_session.h)）。
     - 新增純 Rust 原生 Linux IBus 引擎 [`ruhi-linux/ibus-rs`](../ruhi-linux/ibus-rs/Cargo.toml)（產出 `ibus-engine-ruhi` 單一執行檔，透過執行期動態載入系統 `libibus-1.0.so.5` / `libgtk-3.so.0` / `libgdk-3.so.0` / `libpango-1.0.so.0` 與 `ruhi::desk_ui`、`ruhi_session::RuhiSession`，**零 Python 依賴**；原 [`ibus_engine_ruhi.py`](../ruhi-linux/ibus/ibus_engine_ruhi.py) 保留於儲存庫作回退參考）。
   - **薄翻譯層接軌**：
     - [`ruhi-session/src/ffi.rs`](../ruhi-session/src/ffi.rs) 匯出 5 支無狀態 JSON C-ABI（`ruhi_desk_theme_json`、`ruhi_desk_auto_defaults_json`、`ruhi_desk_resolve_position_json`、`ruhi_desk_evaluate_drag_release_json`、`ruhi_desk_build_view_model_json`），可供 C/C++/Fcitx5 或外部前端直接呼叫渲染 CSS 與計算定位／拖曳／畫面模型。
     - [`ruhi-settings/src/config_sync.rs`](../ruhi-settings/src/config_sync.rs) 與 [`ruhi-tsf/src/service.rs`](../ruhi-tsf/src/service.rs) 直接委派 `ruhi::desk_ui::normalize_desk_drag_behavior`。
     - [`ruhi-tsf/src/candidate_window.rs`](../ruhi-tsf/src/candidate_window.rs) 之 `paint_candidate_window`、`desk_border_colorref`、`compute_desk_geometry` 與 `evaluate_desk_drag_release` 直接讀取 `ruhi::desk_ui`，消除雙平台色碼、定位與拖曳邏輯重複。
   - 後續調整色盤、定位規則、拖曳狀態機或 `DeskViewModel` 時，只需修改 `ruhi-core/src/desk_ui.rs` 並重編各平台目標檔即可自動同步對齊。
2. **拖曳輸入座底部行為設定（`desk_drag_behavior`，雙端已同步寫入原始碼）**：
   - `ruhi-settings`（[`config_sync.rs`](../ruhi-settings/src/config_sync.rs)、[`main.rs`](../ruhi-settings/src/main.rs)）已於「外觀設定 → 輸入操作模式」新增「↕ 拖曳輸入座底部時的行為」雙層選項（`"temp_nudge"` 當次組字暫時移開 vs `"switch_to_fixed"` 拖曳後自動切換為螢幕固定ㄆ模式），並於 [`installer/config.example.json`](../installer/config.example.json) 與 [`installer/settings_config.example.json`](../installer/settings_config.example.json) 補齊預設值。
   - Linux（[`ibus_engine_ruhi.py`](../ruhi-linux/ibus/ibus_engine_ruhi.py)）與 Windows TSF（[`service.rs`](../ruhi-tsf/src/service.rs) 原子旁表 `DESK_DRAG_BEHAVIOR_CODE`、[`candidate_window.rs`](../ruhi-tsf/src/candidate_window.rs) 旁表 `TEMP_DRAG_POS` / `DRAG_MOVED` / `save_desk_position_with_mode`）已共用 `ruhi::desk_ui::evaluate_desk_drag_release` 同一套語意：
     - `"temp_nudge"`：在 `smart_auto` / `floating_follow` 下拖曳僅寫入暫時座標，於 `hide()` 或 `apply_config()` 清除並恢復跟隨游標。
     - `"switch_to_fixed"`：拖曳放開後自動記住 `desk_x` / `desk_y` 並將 `config.json` 與 `settings_config.json` 的 `input_display_mode` 同步更新為 `"floating_fixed"`。
3. **Windows 11 輸入座外框色彩統一（`DWMWA_BORDER_COLOR = 34`）**：
   - 先前 Windows 僅設定 `DWMWCP_ROUND` 圓角而未指定 `DWMWA_BORDER_COLOR`，導致 Win11 DWM 在 `FrameRect` 外側繪製系統預設灰／強調色圓角外框，與 Linux `.ruhi-desk` 香檳金邊框不同。
   - 現已於 [`about_dialog.rs`](../ruhi-tsf/src/about_dialog.rs) 新增 `apply_dwm_window_theme_with_border`，並由 [`candidate_window.rs`](../ruhi-tsf/src/candidate_window.rs) 直接讀取 `ruhi::desk_ui::DeskThemePalette::for_theme(is_dark).border` 注入一致之香檳金外框色彩（深色 `#A38552` / `0x005285A3`、淺色 `#B0863E` / `0x003E86B0`）。
4. **微軟新注音行內模式（`inline_underline`）設定入口說明**：
   - Linux IBus 端因 GNOME Shell 原生 `auxiliary_text` 不支援按鈕點擊，已改為精簡版 `RuhiInputDeskWindow(inline_mode=True)`（隱藏組字列，僅顯示候選字列與含可點擊 `⚙` 按鈕之底部狀態列）。
   - Windows TSF 端原已具備系統匣 `RI` 圖示右鍵／左鍵選單（含「偏好設定中心 (&S)...」）與 `show_candidates_only` 輕巧卡片，維持原有極致相容行為。
5. **輸入座外部貼上推斷、`Shift+Tab` 手動斷詞與全句聯合重算雙端對齊**：
   - [`ruhi-core/src/lexicon/manager.rs`](../ruhi-core/src/lexicon/manager.rs) 新增共用方法 `is_cjk_hanzi`、`infer_syllables_and_segments_for_text`（最長詞界匹配推斷外部貼上漢字讀音，不釘選不強改原字）與 `backfill_missing_hanzi_syllables`（僅回補缺漏注音槽位，絕不覆寫手打注音）；[`ruhi-core/src/engine.rs`](../ruhi-core/src/engine.rs) 抽出共用視窗輔助 `should_skip_joint_reeval_on_key` 與 `compute_joint_reeval_window`。
   - [`ruhi-session/src/session.rs`](../ruhi-session/src/session.rs) 與 [`ruhi-tsf/src/service.rs`](../ruhi-tsf/src/service.rs) 同步完成：
     - `paste_text` / `paste_text_into_desk` 貼上外部文字時保留原文並即時推斷注音與詞段，不寫入釘選集合。
     - `toggle_manual_cut_at_cursor`（`Shift+Tab`）會自動回補缺失漢字注音、釋放橫跨斷詞點 `cur` 的選字鎖定（同時保留句中其餘遠距鎖定），並呼叫全句聯合 Viterbi（`28+20` 視窗＋`compute_joint_reeval_prefix`）重新計算前後字詞（`session.rs` 亦移除 `handle_tab_key` 重複 `push_undo`）。
     - 句中補字、選字確認（含多字候選完整保留各字音節）、`Q` 輪換與 `BackSpace` / `Ctrl+BackSpace` / `Delete` / `Ctrl+Delete` 刪除後一律觸發 `re_evaluate_joint_pending_and_engine()` 聯合重算。
6. **全域 OS 方言翻譯層 `atg_lib::platform` 反哺與接軌（`_lib_rs` + `ruhi-settings` + `ibus-rs`）**：
   - 已於全域公用庫 [`_lib_rs/src/platform/`](../../_lib_rs/src/platform/mod.rs) 反哺補齊 `apply_titlebar_theme_with_border`、`apply_window_border_color_rgb`（Win11 `DWMWA_BORDER_COLOR = 34`）、`detect_system_dark_mode`（Windows 登錄檔 `AppsUseLightTheme` ↔ Linux GNOME `gsettings` / `GTK_THEME` ↔ macOS `defaults`）、`detect_system_ui_language`、`atomic_write_text`、`open_url_or_path`、`open_text_file` 與純 Rust `find_executable_in_path`，並由 `theme_engine::is_system_dark_mode()` 統一委派呼叫。
   - 為維持 `ruhi` 儲存庫及 GitHub Actions CI 完全獨立自洽，已以 [`scripts/sync_atg_lib_platform.sh`](../scripts/sync_atg_lib_platform.sh) 將 `platform/{mod.rs,unix.rs,windows.rs}` 位元組零差異鏡像至 [`ruhi-settings/atg_lib/src/platform/`](../ruhi-settings/atg_lib/src/platform/)；[`ruhi-settings`](../ruhi-settings/Cargo.toml) 與 [`ibus-rs`](../ruhi-linux/ibus-rs/Cargo.toml) 已全面改委派 `atg_lib::platform` 取代散落的 OS `#[cfg]` 判斷。
   - 下次盤整並切換至 Windows 時，記得將 **`_lib_rs`** 與 **`ruhi`**（以及 **`ruVec/ruDraw`**）一併透過 `local` 中繼站拉齊即可直接編譯。
   - **跨平台 `mmap_core` 候選跨詞修復（已雙端寫入原始碼）**：[`ruhi-session/src/session.rs`](../ruhi-session/src/session.rs)、[`ruhi-tsf/src/service.rs`](../ruhi-tsf/src/service.rs#L9128)（第 9128 行動態滑動窗口探索）與 [`ruhi-core/src/engine.rs`](../ruhi-core/src/engine.rs) 全面由 `lookup_bopomofo` 升級為 `for_each_bopomofo_match`，確保啟用 `lexicon_core.bin` 時游標停在單字（如 `2|期時` 的「期」或「時」）按 `Down` 選字也能納入「其實」等多字跨詞候選。
   - **GOLD 階層式 LM 階段一跨平台 GPU / CPU 推論引擎（已完成驗證，待切回 Windows 同步編譯）**：
     - 統一格式契約與 Q4_K / 低秩因子容器：[`ruhi-core/src/router/glmh.rs`](../ruhi-core/src/router/glmh.rs)（`GLMH0001` 與 `GLMF0001`）、[`ruhi-core/src/router/rlnm.rs`](../ruhi-core/src/router/rlnm.rs) 相容讀取 `RLNM0001` 與 `GLMH0001`。
     - 跨平台零 CUDA 依賴 Compute Shader 後端：[`ruhi-core/src/router/rlnm_gpu.rs`](../ruhi-core/src/router/rlnm_gpu.rs) 透過選配 `--features gpu-wgpu`（`wgpu 24.0.5`、`pollster 0.4.0`；Windows 走 DX12/Vulkan、Linux 走 Vulkan、macOS 走 Metal）執行 WGSL Compute Shaders，並保持預設 `ruhi-core` / `ruhi-tsf` / `ruhi-session` 零 `wgpu` 依賴與 COM ABI 不變。
     - 側車進程升級：[`ruhi-core/src/bin/ruhi_reranker.rs`](../ruhi-core/src/bin/ruhi_reranker.rs) 新增 `--backend auto|gpu|cpu` 與 `--verify-gpu`（支援 Unix socket 與 Windows `CreateNamedPipeW`），啟動自動自檢數值精度，遇到無 GPU 或執行期異常自動降級 CPU SIMD。Linux 端 RTX 5070 Ti（Vulkan）實測：`bidirectional p50=5.39 ms / p95=6.68 ms`（`--no-r2l p50=2.57 ms / p95=3.38 ms`），對照 CPU SIMD（`cpu_p50=11.36 ms / cpu_p95=28.40 ms`）達 `p50 2.11x`（`p95 4.25x`）加速、`top1_matches=7/7`、`max_abs_diff=3.05e-5`、Prefix KV-cache `max_drift=0.00e0`。
7. **切換至 Windows 後只需執行的編譯與部署指令**：
   1. 重新編譯並驗證 `lexicon_core.bin`（因 [`manager.rs`](../ruhi-core/src/lexicon/manager.rs) 修正相鄰雙連「一」變調展開索引，避免 `一一` 以 `ㄧˋ ㄧˋ` 搶奪 `意義`）：
      `cargo run --release --manifest-path C:\ATGprjs\ruhi\ruhi-core\Cargo.toml --bin ruhi_lexbin -- C:\ATGprjs\ruhi\ruhi_lexicon\data\lexicon_core.tsv C:\ATGprjs\ruhi\ruhi_lexicon\data\lexicon_core.bin --verify`（並同步覆寫 `C:\ATGprjs\ruhi\data\lexicon_core.bin` 及本機安裝資料目錄之 `lexicon_core.bin`）。
   2. 編譯具跨平台 GPU（DX12 / Vulkan）加速之側車執行檔並跑單元檢核：
      `cargo test --release --manifest-path C:\ATGprjs\ruhi\ruhi-core\Cargo.toml --features gpu-wgpu --lib rlnm_gpu`
      `cargo build --release --manifest-path C:\ATGprjs\ruhi\ruhi-core\Cargo.toml --bin ruhi_reranker --features gpu-wgpu`
   3. `cargo test --release --manifest-path C:\ATGprjs\ruhi\ruhi-tsf\Cargo.toml`
   4. `cargo test --release --manifest-path C:\ATGprjs\_lib_rs\Cargo.toml --lib`
   5. `cargo build --release --manifest-path C:\ATGprjs\ruhi\ruhi-settings\Cargo.toml`
   6. 執行 `powershell.exe -NoProfile -ExecutionPolicy Bypass -File C:\ATGprjs\ruhi\scripts\hot_reload.ps1` 完成免登出熱重載實機驗證。
8. **Stage 4 雙專家推論（`Deep-XL 105M` + `BiSem-70M GLMB0001`）跨平台對齊與 Windows 同步清單（2026-12-17）**：
   - **Rust / `wgpu` 雙後端實作**：新增 [`glmb.rs`](../ruhi-core/src/router/glmb.rs)（CPU SIMD：`Q8PerRow` / `Q4KBlock32`）與 [`glmb_gpu.rs`](../ruhi-core/src/router/glmb_gpu.rs)（DX12 / Vulkan WGSL Compute Shader，複用 `GpuContext` 與精確雙向自注意力，Linux 70M `BiSem-70M Q8` GPU-vs-CPU 最大誤差 `7.45e-9`）。
   - **雙專家側車與協定擴展**：
     - [`neural_reranker.rs`](../ruhi-core/src/router/neural_reranker.rs) 擴充跨句前綴容量至 `MAX_CROSS_SENTENCE_PREFIX_CHARS = 96`、新增同層級模型搜尋 `resolve_sibling_bisem_model_path`，並新增 **`RNP1` → `RNP2`**（`ProbeSlotPos`）二進位框架，雙端同步透過 Windows Named Pipe（`query_probe_slot_pos_ipc` / `query_probe_slot_pos_ipc_on`）與 Unix Socket 運作。
     - [`ruhi_reranker.rs`](../ruhi-core/src/bin/ruhi_reranker.rs) 同時駐留 **`Deep-XL 105M`** 雙向主評分專家（預設 `--bisem-weight 0.0`，確保同步 `RNQ1` 推論 `p50=17.14 ms / p95=21.77 ms` 穩居 `35 ms` 硬逾時安全邊界內）與 **`BiSem-70M`** 語意／詞性專家（專責非同步 `RNP1 → RNP2` `ProbeSlotPos` 探針，RTX 5070 Ti實測約 `6.77 ms`）。
   - **屬格組織架構補齊**：[`constructions.rs`](../ruhi-core/src/router/constructions.rs) 之 `slot_d245` 新增 `[組織／委員會] + 的 + 常委` 屬格語境支援（含 `協會的長尾效應` / `社區的長尾貓` 反向保護），並於 [`engine.rs`](../ruhi-core/src/engine.rs) 補齊標準與許氏雙鍵盤 TDD 驗證。
   - **Windows 端補編與部署步驟**：
     1. 執行單元測試確認雙後端與零碰撞：
        `cargo test --release --manifest-path C:\ATGprjs\ruhi\ruhi-core\Cargo.toml --features gpu-wgpu --lib glmb`
        `cargo test --release --manifest-path C:\ATGprjs\ruhi\ruhi-core\Cargo.toml --lib`
     2. 編譯具 DX12 / Vulkan GPU 加速之雙專家側車執行檔：
        `cargo build --release --manifest-path C:\ATGprjs\ruhi\ruhi-core\Cargo.toml --bin ruhi_reranker --features gpu-wgpu`
     3. 將以下三個模型檔同步部署至 Windows `ruhi_lexicon\data\` 與本機安裝資料目錄（`%LOCALAPPDATA%\RuhI\data\` 或既有執行期 `data\`）：
        - `rlnm_zh_tw.bin`（來源：`deep_xl_l2r_q8.glmh`）
        - `rlnm_zh_tw_r2l.bin`（來源：`deep_xl_r2l_q8.glmh`）
        - `bisem_zh_tw.glmb`（來源：`bisem70m_mbr_q8.glmb`）
     4. 透過 `hot_reload.ps1` 熱重載並以 `--bench --verify-gpu` 驗證 Windows DX12 / Vulkan 下 `RNQ1` 與 `RNP1/RNP2` 皆通過精確度自檢。
9. **Stage 5 人機分離雙層自建詞庫與漸進式個人語意圖譜跨平台對齊（2026-12-17）**：
   - **隱藏層二進位分析檔 `user_sem_profile.rsem`（[`user_sem_profile.rs`](../ruhi-core/src/router/user_sem_profile.rs)）**：
     - 採用 FNV-1a 64-bit 校驗碼之 `RSEM0001` 緊湊二進位格式與 [`user_dict.tsv`](../user_dict.tsv) 雙層分離；僅存抽象詞性／語素分布、分類／性別／關係／西元出生年／職稱標籤與框線指紋雜湊，**絕不儲存原始句子**，並以 `ANY_ACTIVE` 無鎖快路徑保持未建檔時零鎖競爭。
     - 透過純記憶體「近期實體暫存槽（`RecentEntityRegister`，換段清空）」串接 [`viterbi.rs`](../ruhi-core/src/router/viterbi.rs) 與 [`engine.rs`](../ruhi-core/src/engine.rs)，提供四重消歧（已收斂詞性構式凝聚、`他／她／它／牠` 共指、`你／妳／您` 敬稱語氣且名詞人「名人」不誤切敬語、公眾人物語域活化與 `entity_flags`＋`birth_year` 同音異寫雙向逆向自洽）。
     - 已同步綁定於 [`ruhi-session/src/session.rs`](../ruhi-session/src/session.rs) 與 Windows TSF [`ruhi-tsf/src/service.rs`](../ruhi-tsf/src/service.rs)（`paths.sandbox_dir.join("user_sem_profile.rsem")`，**零 COM ABI 變動**）。
   - **偏好設定中心白話介面與 Opt-In 維基百科輔助（[`ruhi-settings`](../ruhi-settings/src/main.rs)、[`wiki_lookup.rs`](../ruhi-settings/src/wiki_lookup.rs)、[`http_client.rs`](../ruhi-settings/src/http_client.rs)）**：
     - 自訂詞庫新增／編輯卡片導入 `rud()` 階層式白話提示（基礎分類 → 性別／關係／出生年 → 公眾人物職稱與嚴格 Opt-In `[ 🌐 從維基百科帶入簡介 ]` 按鈕），預設完全離線；Linux 透過系統 `curl`、Windows 沿用原生 `WinHTTP` 執行單次主動查詢。
   - **Windows 端同步編譯項目**：拉齊 Commit 後執行 `cargo test --release --manifest-path C:\ATGprjs\ruhi\ruhi-tsf\Cargo.toml`、`cargo test --manifest-path C:\ATGprjs\ruhi\ruhi-settings\Cargo.toml`、`cargo build --release --manifest-path C:\ATGprjs\ruhi\ruhi-settings\Cargo.toml` 與 `hot_reload.ps1` 即可完整具備 Stage 5 雙層自建詞庫與 `user_sem_profile.rsem` 個人化能力。
10. **Stage 6 Opt-In 匿名群集演化與 `OFFICIAL_MANAGED` 非破壞性接管（2026-12-17）**：
    - **純血隱私隔離與匿名匯出（[`crowd_evolution.rs`](../ruhi-core/src/router/crowd_evolution.rs)）**：
      - 嚴格白名單隔離 `FamilyElder / Spouse / JuniorChild / FriendPeer / Colleague / SuperiorClient`、門牌地址／PII、未收斂（`Tentative`）與一般私人 `Person`，僅匯出已收斂公共詞之 `word`、`bopomofo`、`entity_category`、`pos_distribution[6]`、`ontology_mask[10]`、`convergence_state` 與公開名人 `public_meta`，經 SplitMix64 洗牌去關聯且零原始句子／時間戳／裝置指紋。
    - **非破壞性接管與可逆主權（`user_sem_profile.rs` + `LexiconManager::has_official_core_entry` + `RuhiEngine::reconcile_user_sem_official_takeover`）**：
      - 比對「同字且同注音」之官方詞條後僅寫入 `PROFILE_FLAG_OFFICIAL_MANAGED`（絕不擅刪 `user_dict.tsv`），推論端由官方詞庫全權接管且退出上報佇列，同時保護同名私人關係與 `USER_OVERRIDE`＋`UserLocked` 不被誤覆寫。
    - **官方治理聚合器與雙平台熱重載對應**：
      - 新增 [`scripts/aggregate_crowd_lexicon.py`](../scripts/aggregate_crowd_lexicon.py)（Quorum ＋ 截尾平均 ＋ `single_pos`／`dual_pos` 熵值收斂 ＋ `AGENTS.md` 純潔性 ＋ `--check-sync` 雙份 `lexicon_core.tsv` 一致驗證）。
      - [`ruhi-settings`](../ruhi-settings/src/main.rs)（`config_sync::AiPrivacySettings::crowd_lexicon_opt_in` 預設 `false`）已同步實作檢查官方接管、清理已收錄詞條、「改回本機自訂」按鈕與匿名預覽匯出卡（Windows 與 Linux 完全共用）。
      - Linux 新增自助熱重載腳本 [`scripts/hot_reload_linux.sh`](../scripts/hot_reload_linux.sh)（安裝指令 `~/.local/bin/ruhi-reload`，另附 GNOME 桌面捷徑），對齊 Windows [`scripts/hot_reload.ps1`](../scripts/hot_reload.ps1)。
11. **Windows Portable / 安裝版單一設定權威路徑與搬移／反安裝徹底清理（2026-12-17，回應 `@sandcloud25` 回報）**：
    - **根因修復**：移除 [`ruhi-settings/src/config_sync.rs`](../ruhi-settings/src/config_sync.rs) 舊有的硬編碼開發路徑 `C:\ATGprjs\ruhi` 回退邏輯，並與 [`ruhi-tsf/src/service.rs`](../ruhi-tsf/src/service.rs) `RuhiPaths::resolve()`（零 COM ABI 變動）嚴格對齊為五階單一權威解析序：`RUHI_ROOT_DIR` → 開發者工作區（`ruhi-core` + `ruhi-tsf` / `ruhi_lexicon`） → 既有 `config.json` / `settings_config.json` → 可寫入 Portable 目錄（見 `*.example.json` / `ruhi_tsf.dll` 自動具象化） → `%APPDATA%\Ruhi`（唯讀 `Program Files` 備援）。
    - **腳本／打包／安裝程式防呆**：
      - [`scripts/package_release.py`](../scripts/package_release.py)：Portable 版壓縮時同步具象化初始 `config.json` 與 `settings_config.json`。
      - [`scripts/一鍵安裝.ps1`](../scripts/一鍵安裝.ps1) 與 [`installer/ruhi_setup.iss`](../installer/ruhi_setup.iss)：安裝／升級前先檢查既有 `InprocServer32` 舊路徑，若使用者搬移 Portable 資料夾或跨版本切換，先反註冊舊 DLL 並清除殘留 `CLSID`／`TIP` 機碼再註冊新版，並對 `user_sem_profile.rsem` 補齊 `Users:M` 權限。
      - [`scripts/一鍵解除安裝.ps1`](../scripts/一鍵解除安裝.ps1) 與 [`installer/ruhi_setup.iss`](../installer/ruhi_setup.iss)：除對當前與登錄檔記錄路徑雙重 `regsvr32 /u` 外，主動清理殘留 `CLSID`、`TIP`、`Assemblies` 與屬於如喜的 `SortOrder` 子機碼；`一鍵解除安裝.ps1` 並支援偵測與選配清理 `%APPDATA%\Ruhi`、`%LOCALAPPDATA%\Ruhi` 與非開發機殘留之 `C:\ATGprjs\ruhi`（支援 `-PurgeUserData` / `-NoPause`）。
    - **Windows 端驗證清單（下次切換至 Windows 打包發佈時實測）**：
      1. 解壓 Portable ZIP 至任意路徑 → 啟動 `ruhi-settings.exe` 確認絕不建立 `C:\ATGprjs\ruhi`，設定直接讀寫 Portable 同層 `config.json` / `settings_config.json`。
      2. 將 Portable 資料夾搬移至另一磁碟或目錄 → 執行 `一鍵安裝.ps1` 後按 `Win+Space` 與打字確認輸入正常、設定同步。
      3. 執行 `一鍵解除安裝.ps1` → 確認登錄檔無殘留 `{E0B7F8C1-1823-42D8-99B1-5E8A719D3F10}` 機碼，微軟新注音等其他輸入法完好無缺，隨後重新安裝仍可正常運作。
