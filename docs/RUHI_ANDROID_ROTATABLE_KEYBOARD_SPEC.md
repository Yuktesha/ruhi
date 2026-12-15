# 如喜（RuhI）Android 版就地旋轉與防誤觸鍵盤設計規格備忘錄

> **日期：** 2026-12-12  
> **定位：** Android 手機端降低誤觸率、釋放「如喜輸入座」長句編輯優勢的版型與互動構想備忘錄。

---

## 1. 背景痛點

- 現今主流手機（20:9 / 21:9 瘦長比例）直向螢幕寬度僅約 `360–410dp`，虛擬鍵盤橫向排入 10 鍵時單鍵寬度往往不到 `38dp`，手指極易誤觸相鄰按鍵。
- 即使如喜 Android 版在智慧辨識與詞庫推理上比 Gboard 聰明，但高誤觸率與後續反覆退格會拖慢整體實際輸入速度（CPM）。

---

## 2. 設計一：APP 不轉向時「鍵盤＋輸入座就地 90° / -90° 旋轉」

### 核心機制
- **適用場景**：系統開啟「直向鎖定」，或前景 APP 寫死僅支援直向（多數通訊、社群與表單 APP）。
- **物理方向偵測**：在 `InputMethodService` 中透過 `OrientationEventListener` 讀取物理重力方向角，繞過 APP 鎖直向限制，獨立判斷使用者是否將手機物理橫拿（左橫 / 右橫）。
- **就地旋轉幾何**：
  - 適度擴展 `InputView` 佔用的底部視窗高度至螢幕總長度的約 **50%–55%**（約 `480–550dp`）。
  - 在輸入法視窗內部，以 `View.setRotation(90f)` 或 `View.setRotation(-90f)`（配合外框容器尺寸交換與樞軸對齊）將 **虛擬鍵盤 + 如喜自有組字輸入座 + 候選字列** 同步轉為正向。
  - Android `View.setRotation()` 原生會同步映射觸控座標，因此滑動、長按、點擊都無需額外反算即可精準命中。
- **預期效益**：
  - 單鍵可用寬度瞬間提升約 **30%–45%**，大幅降低雙手或單手拇指誤觸。
  - 在如喜輸入座內組字、移動游標、選字與改錯時完全**正向閱讀**，全部編排完成後按 Enter 一次整句送出至 APP，將如喜「迷你編輯器」架構優勢最大化。

---

## 3. 設計二：APP 會跟著轉向時的「右側停靠透明穿透半屏鍵盤」與分離模式

### 系統限制釐清
- 一般第三方 `InputMethodService` 受限於 Android 視窗沙盒，**沒有權限修改前景 APP 視窗寬度或強迫前景 APP 縮排為「只佔左半邊」**；僅能在螢幕邊緣佔位並控制輸入法自身區域的顯示／點擊穿透。

### 非 Root 替代架構
1. **左右分離半透明穿透版型（Left Desk + Right Keyboard Split Mode — 已實作，預設）**：
   - 覆寫 `onEvaluateFullscreenMode() = false`，停用橫屏預設全螢幕輸入框遮蔽。
   - 鍵盤側停靠右半邊（或切換至左半邊，約螢幕 **52%** 寬度、採用獨立半透明按鍵與背景），並以 `OverlayViewportResolver` + `computeLandscapeSplit` 精準對齊實際容器高度，杜絕旋轉前後高度錯估裁切最底列。
   - **如喜輸入座置於對側半邊（預設左側）**，同步套用透明度與 Linux 對齊游標位置演算法：優先於目標輸入游標下方貼齊並隨字數慢慢長出高度；下方空間不足即改在游標上方展開至螢幕上邊界，滿高時顯示持久垂直捲軸供回捲修改已組詞彙。
   - 透過 `onComputeInsets()`（`TOUCHABLE_INSETS_REGION` + `Region.Op.UNION`）僅將鍵盤區塊與輸入座本體設為可觸控，其餘透明空白區完全穿透至前景 APP。
2. **橫屏雙手分離鍵盤（Split Keyboard，選用版型）**：
   - 鍵盤靠下但左右兩側各拆分一半按鍵區塊供雙手大拇指操作，中間留透明區域減少遮擋並兼顧較寬按鍵面積。

---

## 4. 設計三：直向單手快打「空間鄰鍵容錯與動態熱區」（Spatial Error Correction）

- 為了解決直向不轉手機時的速度落差，補上與語言模型聯動的物理觸控容錯：
  - 將每次觸控的實際螢幕座標 `(x, y)` 與按鍵邊界距離傳給語言核心層。
  - 結合當前注音聲韻狀態（許氏／標準合法後續韻母／聲調）或歐文單字前綴機率，動態擴大高機率下一個按鍵的隱形感應熱區。
  - 當觸控落在兩鍵交界處且原命中鍵無法構成合理拼音／合法詞彙、鄰鍵卻可構成高權重合法詞時，即時進行軟修正，降低退格修正次數。

---

## 5. 開發順序與驗收指標

1. **Phase 1（就地旋轉原型 — 已實作）**：於 [`RuhiInputMethodService.kt`](../ruhi-android/app/src/main/kotlin/org/ruhos/ruhi/ime/service/RuhiInputMethodService.kt) 與 [`ForcedRotationHelper.kt`](../ruhi-android/app/src/main/kotlin/org/ruhos/ruhi/ime/ui/ForcedRotationHelper.kt) 實作 `OrientationEventListener`（含遲滯角帶與 220ms 去抖）＋ 直式底部鍵盤區就地 `90° / -90°` 旋轉容器（含 `InputDeskView` 與候選列），並於系統或 APP 自身轉為橫向時即時歸零。
2. **Phase 2（橫屏左右分離半透明穿透版型 — 已實作）**：於 [`LandscapeSplitGeometry`](../ruhi-android/app/src/main/kotlin/org/ruhos/ruhi/ime/ui/ForcedRotationHelper.kt)、[`LandscapeSplitDeskPositioner`](../ruhi-android/app/src/main/kotlin/org/ruhos/ruhi/ime/ui/DeskPositionCalculator.kt)、[`SoftKeyboardMetricsCalculator.computeLandscapeSplit`](../ruhi-android/app/src/main/kotlin/org/ruhos/ruhi/ime/ui/SoftKeyboardLayouts.kt) 與 [`RuhiInputMethodService.kt`](../ruhi-android/app/src/main/kotlin/org/ruhos/ruhi/ime/service/RuhiInputMethodService.kt) 實作「左輸入座＋右鍵盤（預設）／左鍵盤＋右輸入座／傳統全寬」、半透明懸浮輸入座（依游標位置下長或上靠邊界捲動）、`OverlayViewportResolver` 防最底列超出螢幕，以及 `Region.Op.UNION` 雙島穿透觸控。
3. **Phase 3（觸控誤觸容錯模式 — 已實作）**：於 [`TouchErrorCorrector.kt`](../ruhi-android/app/src/main/kotlin/org/ruhos/ruhi/ime/ui/TouchErrorCorrector.kt) 與 [`SoftKeyboardView.kt`](../ruhi-android/app/src/main/kotlin/org/ruhos/ruhi/ime/ui/SoftKeyboardView.kt) 實作二維動態熱區與相鄰鍵糾偏（大千／許氏／倚天／拼音／英文）、雙拇指多點滾鍵、離手微偏抑制、Enter／Backspace 邊緣防誤觸、Enter 送字冷卻防誤送與 Backspace 清空組字區兩段防暴衝。
4. **驗收指標**：以真實長句混打情境實測，對比 Gboard 的每分鐘正確字數（CPM）與誤觸退格率。
