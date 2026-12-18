# 如喜（RuhI）全場景雲端漫遊、加密大腦膠囊與 WASM 網頁版架構規格書
# (Cloud Roaming, Encrypted Profile Capsule & WASM Web Architecture Specification)

> 版本：v1.0.0（2026-12-18）
> 關聯規格：[RUHI_PORTABLE_USB_LAUNCHER_SPEC.md](./RUHI_PORTABLE_USB_LAUNCHER_SPEC.md)

---

## 1. 背景與使用者痛點：從「借電腦無輸入法可用」到全場景無死角

許多非標準大千鍵盤使用者（特別是許氏鍵盤、倚天、神通／傳統自訂排列使用者）在外出借用他人電腦、公用終端、飯店商務中心、圖書館、醫院或企業內網時，經常面臨以下三重困境：

1. **系統層封鎖自訂排列**：Windows 微軟新注音後來封閉或縮限了早期匯入自訂鍵盤排列的通路，造成許氏使用者無法在公用電腦秒速還原順手鍵位。
2. **硬體／權限受限環境**：許多企業／園區或中國部分封鎖網路電腦，為了資安考量**禁用 USB 接口**（無法插隨身碟執行 Item D 隨身版），甚至進一步封鎖任意 `.exe` 執行權限或系統安裝授權。
3. **跨機記憶與設定斷裂**：臨時裝上輸入法後卻沒有自己的自建詞庫、親友稱謂關係（`user_sem_profile.rsem`）、破音偏好與常用詞排序，打完文章還要小心公用電腦殘留隱私紀錄。

為此，如喜建立**「四層全場景拼圖」**，確保無論在任何網路、USB、系統權限條件下，使用者都能立即享有個人專屬的如喜輸入體驗：

| 層級 | 適用環境特徵 | 運作方式 | 延遲與能力 | 隱私與主機殘留 |
|:---|:---|:---|:---|:---|
| **1. 原生離線安裝版** | 自己的常用桌機 / 手機（Windows / Linux / Android） | 系統原生安裝＋完整詞庫＋本地 GPU/CPU 雙向 GLMs | **2–8 ms**，滿血 AI 雙專家 | 100% 離線本機儲存 |
| **2. USB 真・隨身版** | 可插 USB 且可執行的外部主機 | 見 [RUHI_PORTABLE_USB_LAUNCHER_SPEC.md](./RUHI_PORTABLE_USB_LAUNCHER_SPEC.md)（Mount → 主機隔離 → 卸載還原） | **2–8 ms**，可選帶單份 271 MB GLMs | 記憶寫回隨身碟，主機 **零殘留** |
| **3. 雲端加密膠囊可攜版** | **封鎖 USB 接口**、但開放 HTTPS 網路且允許執行本機執行檔之環境 | 下載 ~20–30 MB 輕量公開包＋從雲端取回 ~100 KB–2 MB **加密膠囊 `ruhi_profile.rpkg`**，解入記憶體／自毀沙盒運作；結束重打包回傳 | **2–8 ms**（九大拓撲純 Rust 核心已可達高品質選字，GLMs 選配補抓） | Linux 解入 `/dev/shm` **永不落地硬碟**；Windows 覆寫歸零自毀＋還原登錄 |
| **4. 瀏覽器 WASM 網頁版／擴充** | **終極鎖機環境**（禁 USB、無管理員權限、不准跑 `.exe`）或 Chromebook / iPad | 開啟純靜態託管網頁（`ruhi-wasm`）直接於瀏覽器本機載入詞庫＋拖入 `.rpkg` 密碼解鎖即打 | **0 ms 網路延遲**（純瀏覽器本機執行，首次載入後 Cache Storage 秒開） | **零伺服器算力成本、零鍵擊上傳**，瀏覽器端加密匯出新版 `.rpkg` |

---

## 2. 設計第一原則：公開程式與私密個人大腦徹底解耦

要讓沒有 USB 接口的環境也能「10 秒內下載解開就打，打完秒傳回雲端」，必須把下載流量拆成兩個生命週期完全不同的物件：

1. **公開程式包（從 GitHub Release / CDN 鏡像站一次性下載，無須回傳）**：
   - **極速輕量版（約 20–30 MB）**：僅包含平台原生執行檔與乾淨官方詞庫，不含 271 MB 雙向神經專家 GLMs。純 Rust 九大拓撲與語言模型核心已足以流暢輸入（dev 基準 CER 約 3.08%），臨時應急可在數秒內就緒。
   - **選配補抓 GLMs**：若需長期借用該電腦，可透過 `ruhi-settings --install-glms` 或圖形介面詢問是否補抓 271 MB GLMs。
2. **私密個人大腦單檔膠囊（`ruhi_profile.rpkg`，約 100 KB – 2 MB）**：
   - 僅封裝與 `PORTABLE_PROFILE_FILES` 嚴格對齊的 **11 個個人記憶與設定檔案**：
     - 設定類：`config.json`、`settings_config.json`
     - 個人記憶類：`user_dict.tsv`、`user_cache_lm.tsv`、`variant_prefs.json`、`user_western_prefs.json`、`user_sem_profile.rsem`、`symbols_user.tsv`、`templates_user.tsv`、`transitions_user.tsv`、`deleted_dict.tsv`
   - 使用者僅需上下班／出差同步這個不到 2 MB 的單一加密檔案，徹底避開多檔雲端同步衝突與大檔案重複上傳痛點。

---

## 3. 跨平台端對端加密膠囊格式規格（`RPKG v1`）

`ruhi_profile.rpkg` 的核心設計目標是**跨平台、純原生（桌面 Rust `ring` 與瀏覽器原生 `Web Crypto API` 100% 數學互通）、防竄改與抗同步覆蓋**。

### 3.1 二進位封裝佈局

```text
+--------------------+----------------------------------------------+
| 區段               | 說明                                         |
+--------------------+----------------------------------------------+
| Magic (6 bytes)    | ASCII `"RPKG\x01\x00"` (v1 格式識別碼)        |
| Header Len (4 B)   | Little-Endian `u32`，標記 JSON 明文標頭長度  |
| Header JSON        | UTF-8 JSON（版本、KDF/Cipher 參數、衝突鏈結）|
| Ciphertext Payload | 經 AEAD 加密且附帶 16-byte Auth Tag 的 TAR/壓縮封包 |
+--------------------+----------------------------------------------+
```

### 3.2 明文標頭 JSON 欄位（作為 AEAD AAD 關聯認證資料）

```json
{
  "schema_version": 1,
  "kdf": {
    "algorithm": "PBKDF2-HMAC-SHA256",
    "iterations": 600000,
    "salt_b64": "..."
  },
  "cipher": {
    "algorithm": "AES-256-GCM",
    "nonce_b64": "..."
  },
  "revision_seq": 42,
  "parent_sha256": "<前一版膠囊 payload/archive SHA-256>",
  "updated_at": "2026-12-18T14:30:00Z",
  "device_hash": "<匿名單向裝置識別雜湊>",
  "content_encoding": "json-bundle-deflate"
}
```

### 3.3 密碼學選型與互通鐵律

1. **金鑰衍生（KDF）**：`PBKDF2-HMAC-SHA256`（`iterations >= 600000`，每次重新打包皆產生全新 32-byte 密碼學隨機 `salt`）。
2. **對稱認證加密（AEAD）**：`AES-256-GCM`（每次重新打包皆產生全新 12-byte 密碼學隨機 `nonce`，並將完整 `Magic || Header Len || Header JSON` 作為 AAD 傳入 GCM，確保版本號與 `parent_sha256` 無法被降級或替換）。
3. **跨環境原生零新依賴實作**：
   - **桌面 / CLI 端（`ruhi-settings`）**：直接使用專案已引入的 `ring` crate（`ring::pbkdf2` + `ring::aead::AES_256_GCM` + `ring::rand::SystemRandom`）。
   - **瀏覽器 WASM 端**：直接呼叫標準瀏覽器 `window.crypto.subtle`（`deriveKey` `"PBKDF2"` + `encrypt/decrypt` `"AES-GCM"`），不需將大體積純 JS 密碼庫塞入前端。

### 3.4 多機並發衝突防護與語意合併（Semantic Merge）

若使用者在兩台電腦分別解開同一版（同 `revision_seq`）膠囊打字後回傳，第二台匯入／回傳時必會偵測到雲端 `revision_seq` 已超前（分叉）。此時**嚴禁直接靜默覆蓋**，必須依檔案語意合併：

- **`user_dict.tsv` / `deleted_dict.tsv`**：以詞組與注音為主鍵進行聯集／差集精準合併，保留較高學習權重或較新刪除標記並自動去重。
- **`user_cache_lm.tsv`**：保留兩側所有項目，同鍵以較新時間戳為準並依上限截斷保留高熱度記憶。
- **`user_sem_profile.rsem`**：依實體名稱／關係鍵合併，保留最新屬性補充（例如職稱、性別標記）。
- **`variant_prefs.json` / `config.json`**：欄位層級比較，預設保留較新修改側或於 CLI/UI 明確提示選擇。

---

## 4. 三層雲端同步通道（兼顧防火牆與公用機零帳密原則）

| 通道層級 | 運作流程 | 適用場景 |
|:---|:---|:---|
| **層級 1：零登入單檔膠囊**<br>（最萬用、最抗封鎖） | 1. 透過瀏覽器從任一網盤／NAS／Webmail 下載 `ruhi_profile.rpkg`。<br>2. 啟動器載入該 `.rpkg` 並提示輸入主密碼解密掛載。<br>3. 卸載時自動產生更新後之 `ruhi_profile.rpkg`，提示使用者拖回瀏覽器上傳，同時抹除本機暫存。 | **中國／企業嚴格防火牆、網咖、飯店電腦**。Google Drive 被擋時可無縫改用 OneDrive、iCloud、堅果雲、自架 NAS 或寄給自己，且**公用電腦永遠不需登入任何雲端 API OAuth Token**。 |
| **層級 2：WebDAV / 預簽章 HTTPS 自動拉推** | 啟動器透過純 Rust `http_client.rs` 直接以標準 HTTPS `GET` 拉取、卸載時以 `PUT` 回傳（相容 Nextcloud、群暉 Synology NAS、堅果雲 WebDAV、Cloudflare R2 / S3 Pre-signed URL）。 | **經常換機的進階使用者**。帳密或一次性 Presigned URL 僅存於該次執行行程記憶體中，卸載即銷毀。 |
| **層級 3：本機雲端同步資料夾** | 直接指向電腦既有 Google Drive / OneDrive / Dropbox 本機資料夾內的單檔 `ruhi_profile.rpkg`，由宿主同步常駐程式同步並結合 3.4 節衝突合併。 | **個人擁有的多台筆電／工作站**。 |

### 4.4 桌機（Linux / Windows）↔ 手機（Android LINE 外接鍵盤）雙端學習資料彙整

針對「平常在 Linux/Windows 桌機寫作，偶而在 Android 手機外接鍵盤回 LINE」的雙棲情境，兩邊學習資料可透過以下兩種方式自動匯流至同一份 `RPKG v1` 個人大腦：

1. **區域網零雲端自動彙整（Wi-Fi / GSConnect / KDE Connect）**：
   - 當桌機與手機位於同一區域網時，雙方直接點對點交換最新版 `ruhi_profile.rpkg`，執行 3.4 節的語意合併（桌機累積的專業詞彙與手機 LINE 累積的生活口語詞並存融合），再各自寫回同步版本，**完全不經過任何第三方雲端**。
2. **單檔雲端膠囊非同步彙整**：
   - 桌機於閒置或關閉前將最新增量自動匯回雲端 `ruhi_profile.rpkg`；Android 端於接上 Wi-Fi 充電時自動拉取並與手機本地記憶合併後回存，確保下一次不論在手機還是桌機打開都能擁有最新共學大腦。

---

## 5. 公用電腦安全衛生規範（Ephemeral Sandbox & Read-Only Mode）

針對不可信任或他人借用之公用電腦，在既有 Mount / Unmount 生命週期基礎上追加以下保護：

1. **Linux RAM-Backed 暫存沙盒（個人記憶永不落地硬碟）**：
   - 當透過 `--capsule` 解鎖時，`launch_ruhi_linux.sh` 優先在 **`/dev/shm/ruhi_cloud_<uid>_<pid>/`**（tmpfs 記憶體磁碟）建立暫存 `profile/` 目錄並設定 `chmod 700`；個人詞庫、打字快取與日誌全程只存在 RAM 中，即使遭遇強制拔電也會隨記憶體清零徹底消失。
2. **Windows 自毀覆寫沙盒（Zero-Fill Wipe）**：
   - `launch_ruhi_windows.ps1` 在 `%TEMP%\RuhI_Cloud_<guid>\` 掛載並執行原有快照還原流程；卸載完成重打包輸出新 `.rpkg` 後，對暫存目錄內每一個個人記憶檔案先寫入全 `0x00` 位元組（覆寫檔案實際長度）再刪除，同步清除 TSF 登錄項與 User 環境變數，確保主機不留個人打字痕跡。
3. **唯讀訪客模式（`--read-only`）**：
   - 使用者在極度不信任的電腦可加上 `--read-only` 啟用膠囊：引擎仍可載入個人 `user_dict.tsv`、`user_sem_profile.rsem` 與設定進行打字，但期間新學到的快取不寫回也不重打包回傳，徹底阻斷公用電腦惡意汙染雲端個人大腦的風險。

---

## 6. 瀏覽器 WASM 網頁版如喜（Web RuhI）與擴充套件架構

### 6.1 為何不採「傳統雲端伺服器運算輸入法」，而採「WASM 本地運算＋靜態託管」

| 評估維度 | 傳統雲端伺服器輸入法（Thin Client） | 如喜 WASM 網頁版（Static Edge + Local WASM） |
|:---|:---|:---|
| **按鍵延遲** | 受限網路 RTT（本地 20 ms ～ 跨區 250 ms），快手盲打有感黏滯 | **0 ms 網路延遲**，按鍵後直接於瀏覽器本機 Rust WASM 解碼 |
| **隱私安全性** | 使用者敲下的每個字均需明文傳經遠端伺服器 | **100% 隱私**：鍵擊與 `.rpkg` 解密永不離開使用者瀏覽器 |
| **離線韌性** | 斷網即完全癱瘓 | 載入並快取於瀏覽器 Cache Storage 後，**斷網照樣運作** |
| **長期維運成本** | 開放免費大眾使用時，高可用＋GPU 推理伺服器費用龐大 | **$0 伺服器算力成本**，純靜態檔案部署於 GitHub Pages / Cloudflare Pages |
| **終極鎖機穿牆力** | 需放行 WebSocket 持久連線 | 只要允許開啟 HTTPS 靜態網頁（甚至可存成單頁離線檔）即可開打 |

### 6.2 `ruhi-core` 面向 `wasm32-unknown-unknown` 之工程切割邊界

現行 `ruhi-core` 已為純 Rust（零 Python 執行期依賴），編譯為 WASM 僅需明確隔離少數 OS 相依模組：

1. **詞庫載入抽象化**：新增純記憶體載入入口（如 `from_tsv_readers / from_bytes`），在 WASM 端改由前端 `fetch()` 下載壓縮詞庫後快取於瀏覽器 Cache Storage / IndexedDB 並餵入 WASM 線性記憶體。
2. **條件編譯隔離**：將 `std::fs` 檔案監看、Unix Domain Socket / Named Pipe 側車 IPC（`neural_reranker.rs` 網路傳輸層）與 `std::time::Instant`（必要時改用 `web-time` 或傳入 monotonic ms）標註 `#[cfg(not(target_arch = "wasm32"))]`。
3. **Web Crypto 無縫對接**：前端 JS 使用原生 `crypto.subtle` 解開使用者拖入的 `ruhi_profile.rpkg`，將明文個人檔位元組陣列直接注入 `RuhiWasmEngine` 實例，打完一鍵呼叫 `crypto.subtle` 重新封裝新版 `.rpkg` 下載或回傳雲端。
4. **延伸應用**：
   - **網頁編輯台模式**：開啟網頁即打（特別適合無許氏鍵盤的 iPad / Chromebook / 鎖死公用機），提供「一鍵複製全文」與草稿暫存。
   - **瀏覽器擴充套件（Chrome / Edge Manifest V3）**：將同一份 `ruhi_core.wasm` 與 `.rpkg` 解鎖狀態掛載於 Content Script，可直接於 Gmail、Google Docs、Threads、Notion 等網頁文字輸入區原生呼出如喜許氏／大千選字座。

### 6.3 未來選配擴充：Opt-in 雲端語意救援（Local-First + BYOS）

若未來極少數高階用戶在超長複雜段落希望動用遠端大算力，可在 `v1.0+` 嚴格保持 **預設關閉、手動單句觸發** 的原則下，提供使用者明確按鍵（「☁️ 單句語意重整」）將該句送往自備伺服器（BYOS）或明確同意之雲端端點，絕不改寫平時 100% 離線本機執行的隱私承諾。

### 6.4 兩手空空突發外出應急情境（手機掃 QR Code 秒投送膠囊至公用電腦 WASM 版）

針對「臨時外出借用陌生電腦且無預期需要使用如喜，身上沒帶隨身碟、也沒帶筆電，**口袋裡只剩一隻手機**」的終極突發狀況，規格預留零帳密登入的手機投送機制：

1. 在公用電腦打開如喜 WASM 網頁版，畫面呈現一次性加密配對 **QR Code（含暫時性非對稱公鑰）**。
2. 使用者以手機上的如喜 Android APP 掃描該 QR Code。
3. 手機端將已和桌機彙整過的加密大腦膠囊 `ruhi_profile.rpkg`（已由主密碼及配對公鑰雙重加密），經短時效 WebRTC DataChannel 或端對端加密中繼（中繼看不到明文）即時推送至公用電腦的瀏覽器記憶體。
4. **公用電腦全程無需輸入雲端硬碟帳號密碼或雙重驗證（2FA）**；打完文章複製帶走後，關閉分頁即刻徹底消滅，必要時可切換唯讀訪客模式或結束時將新學詞匯反送回手機端。

### 6.5 零裝置純記憶應急情境（連手機都沒帶）

針對「無隨身碟、無筆電、**連手機都忘了帶**」，只面對陌生聯網電腦瀏覽器的情境，定義兩層零裝置應急方案：

1. **第一層（零登入純淨版 WASM）**：
   - 使用者僅需記住如喜 WASM 網頁版短網址，打開網頁免任何帳號密碼或個人檔，即可在 2 秒內於瀏覽器獲得純淨「許氏／大千等全鍵盤排列 ＋ 官方九大拓撲詞庫」，打完一鍵複製貼上，解決臨時借機完全沒有順手輸入法的痛點。
2. **第二層（未列索引唯讀短網址／代號 ＋ 腦中主密碼，RAM 唯讀解鎖）**：
   - 若臨時仍需取用自己的個人詞庫／人名記憶，可預先將已由強主密碼加密（`PBKDF2-HMAC-SHA256` 600,000 次 ＋ `AES-256-GCM`）的 `ruhi_profile.rpkg` 置於使用者自記的**未列索引（Unlisted）唯讀短網址**（或自訂簡單代號）。
   - **零手機、零 USB、零雲端 2FA 登入**：於瀏覽器端輸入「短代號 ＋ 腦中主密碼」即時拉取並於 **瀏覽器 RAM 記憶體內強制唯讀解鎖**（不回寫雲端、不存瀏覽器 IndexedDB／localStorage），關閉分頁即徹底清零。
3. **公用電腦安全分級提醒（防鍵盤側錄 Keylogger 守則）**：
   - 高風險或極度不信任的網咖／陌生地點公用電腦可能存在底層鍵盤側錄風險，一律建議僅使用 **第一層（免主密碼純官方詞庫）**；**第二層（輸入個人膠囊主密碼）** 僅建議於較可信的親友、辦公室或教育／機構電腦使用，確保主密碼安全不外洩。

---

## 7. 分期實作路線圖與驗收準則

| 分期 | 核心交付 | 驗收準則 |
|:---|:---|:---|
| **Phase 1：加密單檔膠囊 + 自毀沙盒啟動器** | 1. `ruhi-settings/src/portable_vault.rs` 實作 `RPKG v1`（`PBKDF2` + `AES-256-GCM`、`--capsule-pack`、`--capsule-unpack`、`--capsule-inspect` 與跨機衝突合併）。<br>2. `launch_ruhi_linux.sh`（`/dev/shm`）與 `launch_ruhi_windows.ps1`（zero-fill 清理）支援 `--capsule` 與 `--read-only`。 | 1. Rust 單元測試驗證正確密碼解鎖、錯誤密碼拒收、AAD 標頭竄改檢測與衝突合併。<br>2. 在 Linux 沙盒實測解入 `/dev/shm` 掛載後卸載零殘留；Windows PowerShell 腳本通過 UTF-8 BOM 與語法檢核。 |
| **Phase 2：WebDAV / Presigned HTTPS 自動拉推** | 1. 擴充 `ruhi-settings/src/http_client.rs` 支援 HTTPS `PUT` 與 Bearer/Basic Auth 標頭。<br>2. 啟動器支援 `--cloud-url` 一鍵拉取、掛載、卸載自動回傳；`ruhi-settings` 介面納入膠囊匯出入與同步設定。 | 本地 HTTP/WebDAV 模擬伺服器整合測試通過「GET 下載 → 更新版本號 → 衝突偵測／合併 → PUT 回傳」，且帳密不寫入磁碟與日誌。 |
| **Phase 3：Web RuhI（`ruhi-wasm`）原型與擴充** | 1. 新增 `ruhi-wasm` crate 匯出純記憶體初始化、按鍵／候選選字狀態機與個人詞庫匯入 API。<br>2. 建立極簡純靜態網頁前端，驗證可載入 `.rpkg` 並在瀏覽器即時以許氏／大千打字。 | `cargo check --target wasm32-unknown-unknown` 零錯誤通過；瀏覽器實測 `ring` 與 Web Crypto API 解密同一份 `ruhi_profile.rpkg` 100% 互通。 |
