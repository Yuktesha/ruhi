# 如喜（RuhI）階層式可拆解張量 GOLD LM 與無感自動偵測分流器實測報告

> **架構驗證範圍**：(1) 同語多領域 ➔ `LangCore + DomainFactors`；(2) 多語言封裝 ➔ `MasterCore + LangFactors + 解耦 Shell (.goldlm.json)`；(3) `GoldAutoRouter` 零手動切換無感動態調控。

## 一、階層式張量分解還原保真度與即時拆裝不變性

| 驗證指標 | 實測數值 | 工程結論 |
|---|---:|---|
| Level 1 (`zh_TW` 4 領域，Rank-3 壓縮比) | `0.80x` 參數比例 (`5.5015e-2` 相對誤差) | 以約 80% 參數量捕捉領域殘差 |
| Level 1 (`zh_TW` 4 領域，Rank-8 滿秩還原誤差) | `1.130e-16` | 可逆高精度分解 |
| Level 2 (`MasterCore` 4 語 8 領域重組誤差) | `5.452e-7` | 跨語核張量無損組合 |
| 因式分解雙線性快算 vs 稠密摺疊最大漂移 | `0.000e0` | $O(mn + Kr(m+n))$ 免展開精確推理 |
| 熱卸載 `ko_KR` 對 `zh_TW` 推論影響漂移 | **`0.000e0`** | 各語系因子嚴格正交隔離 |
| 重新掛回 `ko_KR` 後推論回復誤差 | **`0.000e0`** | 支援隨時無損拆卸與重組 |
| `.goldlm.json` 封裝大小與防竄改驗章 | `46091` bytes（verified = `true`） | 完整支援落盤序列化與載入驗章 |

## 二、`GoldAutoRouter` 零手動切換無感連續分流實測

- **6 段落跨語跨領域連續串流（18 步，含繁中技術／繁中都市／英文學術／日文／韓文／繁中醫療）**：
  - 語系無感辨識準確率：**`100.00%`**；領域切換辨識準確率：**`100.00%`**
  - 平均切換反應延遲：**`1.00` 句（step）**；每步分流計算延遲：`p50 = 13.0 µs`｜`p95 = 29.4 µs`
- **四語交錯隨機盲達（160 句完全不告訴路由器下句是什麼語言）**：
  - 詞頻基線 **`1/160`** ➔ `GoldAutoRouter` 自動調控解碼 **`158/160 (98.75%)`**（Fixed `+157` / Broken `-0`，McNemar $\chi^2 = 155.01$，$p = 1.095e-47$）
  - `en_US` 無感自動路由準確率：**`100.0%`**
  - `ja_JP` 無感自動路由準確率：**`95.0%`**
  - `ko_KR` 無感自動路由準確率：**`100.0%`**
  - `zh_TW+en` 無感自動路由準確率：**`100.0%`**

### 連續切換追蹤明細（無任何手動按鈕）

| 步驟 | 真實語系／領域 | 輸入文本片段 | 路由器偵測語系／領域 (權重) | 判定 |
|---|---|---|---|---|
| `step_1` | `lang::zh_TW` / `zh_TW::tech_doc` | `用 GOLD 寫程式` | `lang::zh_TW` (`0.83`) / `zh_TW::tech_doc` (`0.83`) | lang=OK dom=OK |
| `step_2` | `lang::zh_TW` / `zh_TW::tech_doc` | `檢查記憶體與快取` | `lang::zh_TW` (`0.96`) / `zh_TW::tech_doc` (`0.96`) | lang=OK dom=OK |
| `step_3` | `lang::zh_TW` / `zh_TW::tech_doc` | `Rust 編譯器最佳化` | `lang::zh_TW` (`0.99`) / `zh_TW::tech_doc` (`0.99`) | lang=OK dom=OK |
| `step_4` | `lang::zh_TW` / `zh_TW::urban` | `這座城市的交通` | `lang::zh_TW` (`1.00`) / `zh_TW::urban` (`0.78`) | lang=OK dom=OK |
| `step_5` | `lang::zh_TW` / `zh_TW::urban` | `都市道路運輸路線` | `lang::zh_TW` (`1.00`) / `zh_TW::urban` (`0.95`) | lang=OK dom=OK |
| `step_6` | `lang::zh_TW` / `zh_TW::urban` | `經過城市主要車站` | `lang::zh_TW` (`1.00`) / `zh_TW::urban` (`0.99`) | lang=OK dom=OK |
| `step_7` | `lang::en_US` / `zh_TW::academic` | `the basic design principle` | `lang::en_US` (`0.78`) / `zh_TW::academic` (`0.78`) | lang=OK dom=OK |
| `step_8` | `lang::en_US` / `zh_TW::academic` | `cite legal counsel sources` | `lang::en_US` (`0.95`) / `zh_TW::academic` (`0.90`) | lang=OK dom=OK |
| `step_9` | `lang::en_US` / `zh_TW::academic` | `city council meeting agenda` | `lang::en_US` (`0.99`) / `zh_TW::academic` (`0.98`) | lang=OK dom=OK |
| `step_10` | `lang::ja_JP` / `all` | `川 の 橋 を 渡る` | `lang::ja_JP` (`0.78`) / `zh_TW::urban` (`0.00`) | lang=OK dom=OK |
| `step_11` | `lang::ja_JP` / `all` | `カメラ で 写真 を 撮る` | `lang::ja_JP` (`0.95`) / `zh_TW::urban` (`0.00`) | lang=OK dom=OK |
| `step_12` | `lang::ja_JP` / `all` | `漢字 を 日本語 に 変換` | `lang::ja_JP` (`0.99`) / `zh_TW::tech_doc` (`0.00`) | lang=OK dom=OK |
| `step_13` | `lang::ko_KR` / `all` | `한국 의 首都 는 서울` | `lang::ko_KR` (`0.78`) / `zh_TW::urban` (`0.00`) | lang=OK dom=OK |
| `step_14` | `lang::ko_KR` / `all` | `국회 의 議事 일정` | `lang::ko_KR` (`0.95`) / `zh_TW::academic` (`0.00`) | lang=OK dom=OK |
| `step_15` | `lang::ko_KR` / `all` | `시스템 異常 현상` | `lang::ko_KR` (`0.99`) / `zh_TW::tech_doc` (`0.00`) | lang=OK dom=OK |
| `step_16` | `lang::zh_TW` / `zh_TW::medical` | `臨床檢驗報告顯示` | `lang::zh_TW` (`0.78`) / `zh_TW::medical` (`0.78`) | lang=OK dom=OK |
| `step_17` | `lang::zh_TW` / `zh_TW::medical` | `醫師開立處方劑量` | `lang::zh_TW` (`0.95`) / `zh_TW::medical` (`0.95`) | lang=OK dom=OK |
| `step_18` | `lang::zh_TW` / `zh_TW::medical` | `醫院定期檢驗追蹤` | `lang::zh_TW` (`0.98`) / `zh_TW::medical` (`0.99`) | lang=OK dom=OK |
