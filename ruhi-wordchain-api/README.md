# ruhi-wordchain-api

《字戀 (WordChain)》與如喜 (RuhI) 原生 Rust 引擎之 Cloud Run HTTP 服務。直接共用 `ruhi-core` 的唯讀 `mmap` 詞庫索引（`RLXC0001`）、統計詞三元語言模型（`RLNG0002`）、詞素本體論與雙向輕量神經模型（`C6 L2R + R2L`），零修改 `ruhi-core` 與 COM ABI 佈局。

## 端點介面

- `GET /api/v1/health`：回傳載入模型狀態、詞條統計與啟動時間。
- `POST /api/v1/validate`：音韻多讀音裁判、如喜詞庫比對、諧音雙關檢查、神經／詞三元成詞自然度評估與同音活路數計算。
- `POST /api/v1/move`：依難度篩選戰術池並以雙向神經模型＋詞三元重排選出 AI 接招與 Top-4 軍師錦囊。
- `POST /api/v1/lexicon/lookup`：單詞讀音、典故、如喜詞庫存在性與活路查詢。

## 環境變數

- `PORT`：監聽連接埠（預設 `8080`）。
- `RUHI_DATA_DIR`：如喜資產目錄（含 `lexicon_core.bin`、`ngram_zh_tw.bin`、`rlnm_zh_tw.bin`、`rlnm_zh_tw_r2l.bin`、`morpheme_ontology.json`）。
- `WORDCHAIN_DATA_DIR`：《字戀》資料目錄（含 `lexicon_scored.json`、`zhuyin_map.json`、`word_overrides.json`、`story_data.js`）。
- `RLNM_THREADS`：雙向神經推論執行緒數（預設 `2`）。
- `RATE_LIMIT_RPM`：單一 IP 每分鐘滑動視窗請求上限（預設 `60`，設 `0` 停用；超限回傳 `429` 並指示前端降級本機引擎）。
- `DEGRADED_MODE`：設為 `true`／`1` 時直接進入月費上限保護降級模式（回傳 `503` + `fallbackToLocal: true`）。
- `ADMIN_BUDGET_TOKEN`：保護 `POST /api/v1/admin/degrade` 與 `POST /api/v1/admin/budget-webhook` 之管理密鑰。
- `ALLOWED_ORIGIN`：CORS 允許來源（未設定或 `*` 時允許跨來源呼叫）。

## 四層費用保護設計（月上限 NTD 600 防護）

1. **硬體擴容上限**：Cloud Run 部署強制設定 `--min-instances=0 --max-instances=2 --concurrency=16`。
2. **單 IP 滑動視窗限流**：由 `CostGuard` 限制每分鐘請求次數，超限回傳 `429` + `fallbackToLocal: true`。
3. **預算警示自動降級**：`POST /api/v1/admin/budget-webhook` 接收 Cloud Billing Budget ➔ Pub/Sub Push 通知，當 `costAmount >= budgetAmount` 自動啟用降級模式（所有推理端點改回 `503` + `fallbackToLocal: true`）。
4. **前端無縫離線退回 ＋ BYOK**：前端偵測到 `429`/`503` `fallbackToLocal: true` 後自動切換至 Phase 1 本地引擎，並支援玩家於瀏覽器填入個人 Gemini API Key（BYOK）繼續審查新詞。

## 本機建置與整合測試

```powershell
cargo test --release --manifest-path c:\ATGprjs\ruhi\ruhi-wordchain-api\Cargo.toml
```

## Cloud Run (`asia-east1`) 與 Firebase Hosting 部署前檢查

1. 以 `gcloud help run deploy` 與 `gcloud help builds submit` 驗證葉節點旗標語法。
2. 備妥建置目錄（含 `ruhi-core`、`ruhi-wordchain-api`、`ruhi_lexicon/data/` 必要檔案與 `wordchain_data/`），於遠端 Cloud Build 建置並部署至 `asia-east1`（建議 `2 vCPU / 1 GiB RAM`、`--min-instances=0`、`--max-instances=3`）。
3. 將 [deploy/firebase.json](deploy/firebase.json) 複製至前端目錄並設定 `window.WORDCHAIN_API_BASE`（或同源 `/api/**` 反向代理），使用 `npx -y firebase-tools@latest hosting:channel:deploy preview` 驗證後正式上線。
