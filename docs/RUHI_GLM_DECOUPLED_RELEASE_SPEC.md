# 如喜（RuhI）雙專家 GLMs 獨立發布與版本偵測按需下載規範

> 版本：v1.0 · 日期：2026-12-18

## 1. 設計動機與效益

如喜雙專家神經重排模型包含 3 個跨平台完全共用的純權重二進位檔（共約 **270.94 MB**）：
- `rlnm_zh_tw.bin`（100.36 MB，RLNM0001 正向 L2R）
- `rlnm_zh_tw_r2l.bin`（100.36 MB，RLNM0001 反向 R2L）
- `bisem_zh_tw.glmb`（70.22 MB，BiSem-70M 雙向語意專家）

先前各平台發布包（Windows 安裝版 / Portable ZIP / Linux `.tar.gz` / `.deb`）均將此 271 MB 權重檔各自打包一份，導致：
1. 發布單一軟體小修時須重複上傳超過 1 GB 資產；
2. 既有用戶每次升級主程式都必須重抓未變動的 GLMs 權重。

採用**核心軟體與 GLMs 權重完全解耦**後：
- 主程式發布包預設改為輕量版（只附小巧的 [`ruhi_lexicon/data/glm_manifest.json`](file:///c:/ATGprjs/ruhi/ruhi_lexicon/data/glm_manifest.json)，內含模型版本與 `SHA-256`）。
- GLMs 僅在權重重新訓練升版時，透過獨立 Tag（如 `glm-v1.0.0`）發布一次。

---

## 2. 清單規格（`glm_manifest.json`）

由 [`scripts/package_glms.py`](file:///c:/ATGprjs/ruhi/scripts/package_glms.py) 自動產生並校驗：

```json
{
  "schema_version": 1,
  "glm_version": "1.0.0",
  "min_glm_version": "1.0.0",
  "release_tag": "glm-v1.0.0",
  "pack_zip_filename": "RuhI_GLMs_zh_tw_v1.0.0.zip",
  "download_base_url": "https://github.com/Yuktesha/ruhi/releases/download/glm-v1.0.0",
  "files": [
    { "name": "rlnm_zh_tw.bin", "size": 105235048, "sha256": "..." },
    { "name": "rlnm_zh_tw_r2l.bin", "size": 105235048, "sha256": "..." },
    { "name": "bisem_zh_tw.glmb", "size": 73635648, "sha256": "..." }
  ]
}
```

- **`glm_version`**：期望搭配的最新 GLM 模型版本。
- **`min_glm_version`**：最低相容 GLM 模型版本；只有本機缺檔或 `installed < min_glm_version` 時，才會主動詢問使用者是否下載。
- 隨附產生之 `glm_installed.json` 記錄實際已驗證之本機版本；若檢測到舊版遺留目錄已完整具備大小相符之 3 份權重檔，自動辨識為相容狀態，**絕不要求既有使用者重新下載**。

---

## 3. 各平台整合與 CLI 介面

[`ruhi-settings/src/glm_manager.rs`](file:///c:/ATGprjs/ruhi/ruhi-settings/src/glm_manager.rs) 與 [`ruhi-settings/src/main.rs`](file:///c:/ATGprjs/ruhi/ruhi-settings/src/main.rs) 提供統一檢查、下載與本機匯入介面：

| 指令 / 操作 | 行為 | 退出碼 |
|:---|:---|:---|
| `ruhi-settings --check-glms` | 檢查本機 GLM 狀態並輸出 JSON 報告 | `0` = 相容／最新；`2` = 缺檔或過舊 |
| `ruhi-settings --install-glms` | 無頭串流下載（支援 HTTP 302 轉址與斷點續傳）、驗證 `SHA-256` 並原子替換 | `0` = 成功；`1` = 失敗 |
| `ruhi-settings --prompt-glms` | 開啟設定中心並僅於確實缺檔／過舊時彈出同意下載詢問窗 | UI 模式 |

- **Windows（Inno Setup / `一鍵安裝.ps1`）**：安裝尾聲執行 `ruhi-settings.exe --check-glms`，僅當回傳 `2`（全新安裝或缺檔／過舊）時詢問使用者是否開啟設定中心下載（或從 USB／本機資料夾直接匯入並驗證 `SHA-256`）；使用者選「否」時仍可 100% 使用規則與 N-gram 核心。
- **Linux（`package_linux.sh` 產出之 `install.sh`）**：預設 `.tar.gz`/`.deb` 均採輕量核心包；支援 `--with-glms` 或 `--skip-glms`，互動終端於缺檔或過舊時提示詢問下載。
- **完整打包選項（離線環境備用）**：需要單一全包離線版時，可分別於 [`scripts/package_release.py`](file:///c:/ATGprjs/ruhi/scripts/package_release.py) 與 [`scripts/package_linux.sh`](file:///c:/ATGprjs/ruhi/scripts/package_linux.sh) 加上 `--with-glms` 旗標。

---

## 4. GLMs 獨立發布流程

```bash
# 1. 更新 ruhi_lexicon/data/glm_manifest.json 並封裝 dist/glm-v1.0.0/
python3 scripts/package_glms.py --version 1.0.0 --min-version 1.0.0

# 2. 將 dist/glm-v1.0.0/*（包含 glm_manifest.json、3 份 .bin/.glmb、.zip 與 SHA256SUMS.txt）
#    上傳至 GitHub Release Tag: glm-v1.0.0

# 3. 之後打包一般核心更新（預設即為輕量包，體積大幅縮小）
python scripts/package_release.py
./scripts/package_linux.sh
```
