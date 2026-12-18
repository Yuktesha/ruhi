# 如喜（RuhI）真・跨平台隨身可攜啟動器架構規格書
# (True Cross-Platform Portable / Roaming USB Launcher Specification)

> 版本：v1.0.0（2026-12-18）
> 適用對象：`ruhi-core`、`ruhi-session`、`ruhi-settings`、`ruhi-tsf`（Windows）、`ibus-engine-ruhi`（Linux）、`ruhi-android`（Android）

---

## 1. 「免安裝（Zero-Install）」vs「真・可攜（Portable / Roaming）」

1. **免安裝（Zero-Install）**：解壓縮即可在本機執行，通常適合單機常駐使用；但若作業系統要求輸入法框架註冊（如 Windows TSF COM/TIP 或 Linux IBus/Fcitx5），純靜態解壓往往無法自動接管系統焦點或會誤讀宿主機 `%APPDATA%\Ruhi` / `~/.config/ruhi`。
2. **真・可攜（Portable / Roaming）**：使用者只需隨身攜帶**一顆隨身碟（或一份雲端同步目錄 `RuhI_Portable/`）**，插上任何 Linux、Windows 或搭配 Android 裝置，就能使用完全相同的詞庫、雙向 GLMs 與個人記憶大腦。

### 三階段生命週期

| 階段 | 執行動作 | 核心保證 |
|:---|:---|:---|
| **1. 掛載啟用（Mount）** | 備份宿主機現況（既有 `ibus engine`、環境變數、Windows TSF 登錄項）寫入復原日誌，再將隨身執行檔與 `RUHI_ROOT_DIR` / `RUHI_DATA_DIR` 掛載進目前系統會話。 | **100% 隔離宿主機**，絕不讀取或污染宿主機既有個人詞庫與快取。 |
| **2. 隨身運作（Active Session）** | 使用者所有選字記憶（`user_cache_lm.tsv`）、自建詞庫（`user_dict.tsv`）、人物檔案（`user_sem_profile.rsem`）、破音偏好與設定變更，**即時寫回隨身載體 `profile/`**。 | 跨系統即時共享同一個大腦，邊打邊學跟著隨身碟走。 |
| **3. 安全卸載與主機復原（Unmount / Recover）** | 切換回宿主機原本輸入法、優雅關閉隨身引擎與神經重排側車使快取落盤（`sync`）、註銷暫時註冊並依復原日誌還原宿主機原始設定。 | **宿主機零殘留**，異常斷電後亦可由 `recover` 子命令依復原日誌無痕還原。 |

---

## 2. 統一隨身載體目錄拓撲（`RuhI_Portable/`）

```text
RuhI_Portable/
├── ruhi_portable.json              # Vault 清單（schema_version、各 profile 檔 SHA-256、最後同步平台與時間）
├── README_PORTABLE.txt             # 雙平台極簡操作手冊
├── launch_ruhi_linux.sh            # Linux 隨身掛載／卸載／復原啟動器（零 sudo）
├── launch_ruhi_windows.ps1         # Windows 隨身掛載／卸載／復原啟動器（UTF-8 with BOM）
├── profile/                        # 跨平台共享個人記憶大腦（Windows / Linux / Android 統一格式）
│   ├── config.json
│   ├── settings_config.json
│   ├── user_dict.tsv
│   ├── user_cache_lm.tsv
│   ├── variant_prefs.json
│   ├── user_western_prefs.json
│   ├── user_sem_profile.rsem
│   ├── symbols_user.tsv
│   ├── templates_user.tsv
│   ├── transitions_user.tsv
│   └── deleted_dict.tsv
├── data/                           # 跨平台單份共享官方詞庫＋單份 GLMs（不按平台重複佔用空間）
│   ├── lexicon_core.tsv
│   ├── lexicon_moe.tsv
│   ├── lexicon_domain.tsv
│   ├── lexicon_mcbopomofo.tsv
│   ├── morpheme_ontology.json
│   ├── patterns_user.jsonl
│   ├── transitions_user.tsv
│   ├── glm_manifest.json
│   ├── rlnm_zh_tw.bin              # 選配共享雙向神經專家（約 271 MB 僅存一份）
│   ├── rlnm_zh_tw_r2l.bin
│   └── bisem_zh_tw.glmb
└── bin/                            # 依作業系統隔離之純原生二進位產物（零 Python 依賴）
    ├── linux-x86_64/
    │   ├── ibus-engine-ruhi
    │   ├── ruhi-settings
    │   ├── ruhi_reranker
    │   └── libruhi_session.so
    ├── windows-x64/
    │   ├── ruhi_tsf.dll
    │   ├── ruhi.dll
    │   ├── ruhi-settings.exe
    │   └── ruhi_reranker.exe
    └── android/
        └── RuhI-v*.apk             # 選配手機安裝包（Android 因沙盒限制供隨身安裝）
```

---

## 3. 跨平台路徑解析優先序與隔離鐵律

為確保所有元件在可攜模式下不會意外落回宿主機目錄，Rust 核心與各平台前端統一遵守以下覆寫順序：

1. **個人設定與大腦根目錄（`RUHI_ROOT_DIR`）**：
   - `ibus-engine-ruhi`、`ruhi-settings`、`ruhi_tsf.dll` 一律將 `RUHI_ROOT_DIR` 視為第一優先權威根目錄（隨身模式設為 `<Vault>/profile`）。
   - Linux 端 `ibus-engine-ruhi` 除 `config_file_path()` 與 `resolve_user_data_dir()` 外，日誌亦優先寫入 `RUHI_PORTABLE_LOG` 或 `<RUHI_ROOT_DIR>/ruhi-ibus.log`，絕不汙染宿主機 `~/.cache/`。
2. **詞庫與 GLM 模型目錄（`RUHI_DATA_DIR`）**：
   - 優先序：`RUHI_DATA_DIR` → `<RUHI_ROOT_DIR>/data` 或 `<RUHI_ROOT_DIR>/../data`（偵測 `ruhi_portable.json` 與 sibling `data/`）→ 執行檔／DLL 上層 `../../data` → 系統標準 XDG / `/usr/share/ruhi/data` / `%APPDATA%\Ruhi\data`。
3. **神經重排側車 IPC 通道（`RUHI_RERANKER_SOCKET`）**：
   - Linux 端 `neural_reranker::resolve_unix_socket_path()` 優先讀取 `RUHI_RERANKER_SOCKET`，讓隨身模式於 `/tmp/ruhi_portable_reranker_<uid>_<pid>.sock` 獨立啟動隨身 `ruhi_reranker`，完全不干擾宿主機既有 `/run/user/<uid>/ruhi_neural_reranker_v1.sock`。

---

## 4. 三大平台實作細節與 OS 權限邊界（誠實揭露）

### 4.1 Linux（IBus 記憶體動態註冊，零 `sudo`、零主機磁碟殘留）
- **掛載**：`launch_ruhi_linux.sh` 紀錄宿主機當前 `ibus engine` 至 `/tmp/ruhi_portable_journal_<uid>.json`。若宿主機原本正在執行 `/ibus-engine-ruhi`，僅暫時讓出 `org.freedesktop.IBus.RuhI` 匯流排名稱（透過獨立 `RUHI_RERANKER_SOCKET`，不影響宿主機側車），接著以 `RUHI_ROOT_DIR=<Vault>/profile`、`RUHI_DATA_DIR=<Vault>/data` 啟動隨身 `ibus-engine-ruhi`（不帶 `--ibus` 旗標，透過 `ibus_bus_register_component()` 在當前使用者 `ibus-daemon` **記憶體內**動態註冊，完全不必寫入 `/usr/share/ibus/component/`，無需 `sudo`），並切換 `ibus engine ruhi`。
- **卸載 / Recover**：切回宿主機原 `prev_ibus_engine`，`SIGTERM` 優雅結束隨身引擎與隨身 `ruhi_reranker` 確保 TSV/JSON 快取完全寫回隨身碟後執行 `sync`，刪除暫存 socket 與復原日誌；若宿主機原本使用如喜則切回 `ruhi` 喚醒宿主原生安裝版本。

### 4.2 Windows（TSF 快照還原模式，UAC 提權邊界說明）
- **OS 權限實況**：Windows TSF（Text Services Framework）為了讓輸入法能在 **WinUI3 / UWP / Microsoft Store 版記事本（AppContainer 沙盒）** 正常載入，COM `CLSID` 與 CTF `TIP` 註冊必須寫入 `HKLM\SOFTWARE\Classes\CLSID\{E0B7F8C1-1823-42D8-99B1-5E8A719D3F10}` 與 `HKLM\SOFTWARE\Microsoft\CTF\TIP\{E0B7F8C1-...}`；這需要一次系統管理員（UAC）授權。純 HKCU 註冊雖無需 UAC，但會在 UWP / Store App 中完全失靈，故本啟動器明確採用「提權快照 + 完整復原」方案。
- **掛載**：`launch_ruhi_windows.ps1` 先於 `%TEMP%\ruhi_portable_restore\` 建立 `host_restore_journal.json`，使用 `reg.exe export` 完整備份宿主機既有的 `HKLM` / `HKCU` 如喜 CLSID、TIP、Assemblies 與 SortOrder 登錄項（以及宿主原有 User 級 `RUHI_ROOT_DIR` / `RUHI_DATA_DIR` 值），再設好隨身環境變數並廣播 `WM_SETTINGCHANGE`，以 `regsvr32.exe /s` 註冊隨身 `bin\windows-x64\ruhi_tsf.dll` 並重啟 `ctfmon.exe`。
- **卸載 / Recover**：結束隨身 `ruhi_reranker.exe` / `ruhi-settings.exe` / `ctfmon.exe`，執行 `regsvr32.exe /u /s` 註銷隨身 DLL（釋放 USB 檔案鎖定以便安全退出隨身碟），還原宿主機原本 User 級環境變數並廣播 `WM_SETTINGCHANGE`，若快照目錄存在備份的 `.reg` 檔則逐一以 `reg.exe import` 完整恢復宿主機原有狀態，最後重啟 `ctfmon.exe` 並清理暫存復原目錄。

### 4.3 Android（OTG USB / 雲端同步 Vault 漫遊）
- **OS 權限實況**：Android 作業系統限制 `InputMethodService` APK 必須經過系統簽章驗證與安裝流程寫入系統受保護分區，無法直接從外部 OTG 隨身碟免安裝動態載入 `.apk` 執行。
- **解決方案**：隨身碟在 `bin/android/` 預置最新釋出 APK 供快速安裝；個人記憶大腦格式（`profile/` 下的 `user_dict.tsv`、`user_cache_lm.tsv`、`variant_prefs.json`、`user_sem_profile.rsem`、`config.json`）與桌面版一致，在桌面端可隨時透過 `ruhi-settings` 的純 Rust CLI：
  - `ruhi-settings --portable-init <VaultDir>`
  - `ruhi-settings --portable-export <VaultDir>`
  - `ruhi-settings --portable-import <VaultDir>`
  - `ruhi-settings --portable-status <VaultDir>`
  進行具 SHA-256 完整性校驗的跨平台無損同步。

---

## 5. 延伸架構：無 USB 接口環境之雲端漫遊與 WASM 網頁版

針對「禁止插 USB 隨身碟、僅開放 HTTPS 網路」或「禁止執行本機 `.exe`」的終端環境，本規格向上延伸為四層全場景拼圖（單檔端對端加密膠囊 `ruhi_profile.rpkg` ＋ Linux `/dev/shm` / Windows 覆寫歸零自毀沙盒 ＋ WebDAV 自動拉推 ＋ 瀏覽器 WASM 零安裝版）。

完整設計與分期路線圖請參閱：[RUHI_CLOUD_ROAMING_AND_WASM_WEB_SPEC.md](./RUHI_CLOUD_ROAMING_AND_WASM_WEB_SPEC.md)。

