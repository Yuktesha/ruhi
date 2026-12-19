# 如喜（RuhI）泛語言多軌同碼詞網格架構規格書
# (RuhI Universal Multi-Language Homocode Lattice Specification)

* **文件版本**：v1.0.0（架構設計定稿）
* **建立日期**：2026-12-19
* **核心歸屬**：`ruhi-core`、`ruhi-session`、`ruhi-tsf`、`ruhi-linux/ibus-rs`、`ruhi-android`、`ruhi-macos`、WASM Web 客戶端
* **前置／相關文件**：
  * [`RUHI_WESTERN_INPUT_AND_MIXED_TYPING_BLUEPRINT.md`](file:///home/yuktesha/ATGprjs/ruhi/docs/RUHI_WESTERN_INPUT_AND_MIXED_TYPING_BLUEPRINT.md)（早期雙軌藍圖；**本規格正式將其泛化並取代早期 `is_latin_mode` 搶先切換設計**）
  * [`RUHI_LINGUISTIC_ARCHITECTURE_AND_AI_TUNING_SPEC.md`](file:///home/yuktesha/ATGprjs/ruhi/docs/RUHI_LINGUISTIC_ARCHITECTURE_AND_AI_TUNING_SPEC.md)（九大高維拓撲結構與四大禁忌）
  * [`RUHI_GOLD_HIERARCHICAL_LM_SPEC.md`](file:///home/yuktesha/ATGprjs/ruhi/docs/RUHI_GOLD_HIERARCHICAL_LM_SPEC.md)（層級化 GOLD 語言模型規格）
  * [`RUHI_LOCAL_SEMANTIC_ANALYST_ROADMAP.md`](file:///home/yuktesha/ATGprjs/ruhi/docs/RUHI_LOCAL_SEMANTIC_ANALYST_ROADMAP.md)（本地雙專家 `Deep-XL` 與全雙向 `BiSem` 路線圖）
  * [`gold_universal.rs`](file:///home/yuktesha/ATGprjs/ruhi/ruhi-core/src/router/gold_universal.rs)（現行雙軌原型，將在 Phase 1 昇華為本規格之通用架構）

---

## §1 設計願景與第一原理（Multi-Language Homocode Axiom）

> **「一旦使用者啟用混打模式，所有已勾選混打語言對同一段原始按鍵序列所產生的合法解讀，一律平等地視為『同碼字（Homocode Nodes）』，並存於同一張按鍵座標詞網格中，由單一 Viterbi Trellis ＋ 構式拓撲 ＋ 語意分析師依完整上下文共同裁決。」**

### 1.1 數學公理定義

設使用者目前啟用且勾選參與混打之語言／輸入軌道集合為：

$$\mathcal{M} = \{m_1, m_2, \dots, m_k\}$$

設輸入座（或當前未上屏區間）之原始按鍵事件序列為：

$$K = k_0 k_1 \cdots k_{N-1}$$

則對於任意按鍵區間 $[i, j) \subseteq [0, N)$ 與任意軌道 $m \in \mathcal{M}$，只要軌道 $m$ 能將子鍵序 $K[i..j]$ 合法解析為詞元／字元 $w$，該解讀即成為單一有向無環詞網格 $G = (V, E)$ 上的一條一等公民邊（**同碼邊 / Homocode Edge**）：

$$V = \{0, 1, \dots, N\}, \qquad e = (i, j, m, w, \text{meta}) \in E$$

最佳輸出序列不再由「邊打邊猜現在該進哪個模式」決定，而是由單一全域目標函數一次求出：

$$P^* = \arg\max_{P \in \text{Paths}(0 \to N)} \Big( \sum_{e \in P} \Phi_{\text{emit}}(e) + \sum_{(e_{t-1}, e_t) \in P} \Psi_{\text{trans}}(e_{t-1}, e_t) + \Omega_{\text{topo}}(P) + \Lambda_{\text{neural}}(P) \Big)$$

### 1.2 為何徹底取代舊式「搶先模式切換」設計？

| 痛點案例 | 舊式 `is_latin_mode` 搶先切換的困境 | 泛語言同碼詞網格的自然解法 |
| :--- | :--- | :--- |
| **`Fmad` → `F沒`** | `F` 切入拉丁態後，若 `mad` 未護欄保護即被英文吃掉，需補特判與 `try_split_*`。 | `F` `[0,1)` + `沒` `[1,4)` 與 `Fmad` `[0,4)` 並存；右鄰 `有` 立即鎖定高凝聚複合詞 `沒有`，零特判。 |
| **`有Amad有B，有C沒有D`** | 誤學 `"amad"` 或遇真英文人名 `Amad` 即無法回頭修正。 | `Amad` 與 `A + 沒` 雙路徑留存在 `KeySpanRecord`；後句排比骨架確立時，拓撲結構 V 自動翻盤改寫。 |
| **`F2A` / `V2.0`** | 數字或符號鍵易清空 `raw_ascii_buffer` 或誤判模式邊界。 | `latin_ident` 軌道直接發射 `[0,3) "F2A"`、`[0,4) "V2.0"`，與逐字解碼自然競爭。 |
| **`fyen`（發音）** | 早期盲目排除法因停頓誤查出丹麥地名。 | 中文雙字詞 `發音` 高凝聚位勢遠壓冷門外語地名，且同碼候選仍保留切換彈性。 |
| **日文／韓文／梵文／形碼撞碼** | 每加一種語言就得再寫一套獨立搶占 `if/else` 分支。 | 新增語言只需實作單一 `TrackEmitter` trait；核心 DAG、Viterbi、候選列與防中毒學習零修改。 |
| **偶發誤判時的使用者體驗** | 必須刪掉重打並手動按 Shift/CapsLock 切模式。 | 按 `↓` 選字時，所有同碼跨語候選直接並列清單，一鍵互換、零心智負擔。 |

### 1.3 整體資料流架構圖

```mermaid
flowchart LR
    K["KeyEventAtom 序列 K[0..N]"] --> G["Zero-Intrusion 閘門 (僅啟用 m in M)"]
    G --> E1["中文語音 TrackEmitter\n(hsu / standard / et26 / pinyin)"]
    G --> E2["中文形碼 TrackEmitter\n(cangjie / array30 / four_corner / longkan)"]
    G --> E3["泛歐與識別字 TrackEmitter\n(en / eu / sa_am / latin_ident)"]
    G --> E4["東亞多語與擴充 TrackEmitter\n(japanese / korean / vi-telex / ext)"]
    G --> E5["通用系統 TrackEmitter\n(numeric / user_dict / templates)"]

    E1 & E2 & E3 & E4 & E5 --> P["Per-Track & Total Beam Pruning\n(B_total <= 24 / start)"]
    P --> DAG["統一按鍵座標同碼 DAG\nV = {0..N}, E = HomocodeEdge[]"]
    DAG --> V["Viterbi Trellis + 九大拓撲\n+ GOLD LM + Cross-Track Trans"]
    V --> N["雙專家語意重排\n(Deep-XL L2R+R2L + BiSem)"]
    N --> H["展示層防閃爍遲滯\n(Anti-Flicker Hysteresis)"]
    H --> U["Top-1 預編輯輸出\n+ 跨語統一候選視窗"]
```

---

## §2 全軌道納入範圍與使用者勾選模型（Universal Track Registry & Zero-Intrusion Opt-In）

### 2.1 全軌道登錄表

| 軌道群組 | `TrackId` | 對應現有模組 | 編碼特徵與邊界特性 | 預設角色 |
| :--- | :--- | :--- | :--- | :--- |
| **中文語音軌** | `ZhHsu` | `fsm/hsu_fsm.rs` | 26 鍵雙拼＋顯式聲調鍵 `d/f/j/s` 與隱式結算 | 依使用者主模式 |
| | `ZhStandard` | `fsm/hsu_fsm.rs` | 41 鍵大千，含 `1-9,0,-,;,/.,` 與聲調 `6/3/4/7/Space` | 依使用者主模式 |
| | `ZhEt26` | `fsm/hsu_fsm.rs` | 26 鍵倚天26 | 依使用者主模式 |
| | `ZhPinyin` | `pinyin/` | 26 鍵全拼／音節切分，與英文完全重疊 | 僅明確勾選時啟用 |
| **中文形碼／拆字軌** | `ZhCangjie` | `cangjie/` | 1–5 碼字根表＋速成首尾碼 | 僅明確勾選時啟用 |
| | `ZhArray30` | `array30/` | 30 鍵＋簡碼／特別碼 | 僅明確勾選時啟用 |
| | `ZhFourCorner` | `four_corner/` | 數字 0–9 四碼／附碼 | 僅明確勾選時啟用 |
| | `ZhLongkan` | `longkan/` | 拆字部件合體（保留 `Shift+↓`／`Tab` 事後熔煉與主動軌道） | 被動／觸發式 |
| **泛歐語系與識別字軌** | `EnUs` | `western/` | 英文正詞表＋形態學屈折＋常用縮寫 | `enable_mixed_english` |
| | `EuLang(code)` | `western/` | 法／德／西等歐語與變音詞（無重音基礎形與重音形同碼） | 依 `western_languages` |
| | `SaAm` | `western/` + `pack_western_sanskrit.tsv` | 羅馬轉寫梵文（Ananda Marga / IAST） | 依 `western_languages` |
| | `LatinIdent` | `western/fsm.rs` | `F2A`、`V2.0`、`camelCase`、`snake_case`、URL、路徑、`SingleUpper` | 隨混打自動伴生 |
| **東亞多語與擴充軌** | `JaRomaji` | `japanese/` | 羅馬字假名轉換與漢字變換 | 僅明確勾選時啟用 |
| | `KoRomaja` / `Ko2Bul` | `korean/` | 韓文羅馬字（RR）與兩套式（Dubeolsik） | 僅明確勾選時啟用 |
| | `ViTelex` | `extensions/` / `engine.rs` | 越南文 Telex 聲調拼寫 | 僅明確勾選時啟用 |
| | `Ext(id)` | `extensions.rs` | 第三方／社群自訂語言擴充包 | 依擴充啟用設定 |
| **通用系統軌** | `Numeric` | `engine.rs` | 純數字、小數點、百分比、算術式（`15*6-3`） | 永遠輕量開啟 |
| | `UserDict` | `lexicon/` | 使用者自建詞與縮寫（高優先級，不污染全域） | 跟隨主軌道開啟 |
| | `Templates` | `templates/` | 日期／時間／常用模板觸發詞 | 依設定觸發 |

### 2.2 設定檔 Schema 與向後相容

在 `config.json` 新增可選欄位 `homocode_mixed_tracks`：

```json
{
  "homocode_mixed_tracks": [
    { "track": "zh_hsu", "role": "primary" },
    { "track": "en", "role": "active" },
    { "track": "latin_ident", "role": "active" },
    { "track": "sa_am", "role": "active" },
    { "track": "zh_standard", "role": "passive" },
    { "track": "ja_romaji", "role": "passive" }
  ],
  "homocode_candidate_pills": true,
  "homocode_retroactive_rewrite": true
}
```

* **`primary`**：當前主軌道，擁有最輕微之起手偏置，候選清單不重複貼語系標籤，維持極簡清爽。
* **`active`**：與主軌道平等同碼競爭，會即時發射邊進入 DAG，參與 Viterbi 仲裁與 `↓` 統一候選列。
* **`passive`**：僅在明確觸發條件成立時（如 `Shift+↓`、或長鍵序零衝突且主軌道完全無合理詞路徑之通用救援）才介入，避免日常微弱撞碼干擾。
* **向後相容映射**：當 `config.json` 未顯式提供 `homocode_mixed_tracks` 時，引擎自動由既有欄位合成：
  * `keyboard_mode`（`auto` 映射為 `zh_hsu: primary` + `zh_standard: passive` + `ja_romaji: passive`）
  * `enable_mixed_english == true` → 加入 `en: active`、`latin_ident: active`
  * `western_languages` → 對應歐語／`sa_am: active`
  * `mixed_typing_modes` → 對應軌道提升為 `active`

### 2.3 零干擾不變量（Zero-Intrusion Invariant）

> **凡未經使用者勾選（不在 $\mathcal{M}$ 內）之軌道，其 `TrackEmitter` 必須完全跳過：`edges_emitted == 0` 且 `cpu_time == 0`。**
> 例如只用「許氏＋英文」的使用者，永遠不會因沒勾選的韓文、越南文或倉頡而產生任何多餘候選或延遲。

---

## §3 統一資料結構與按鍵座標 DAG（Key-Span Lattice Data Model）

建議新核心模組路徑：`ruhi-core/src/router/homocode_lattice.rs`（單一事實來源，供 `engine.rs`、`ruhi-session` 與跨平台前端共用）。

### 3.1 核心 Rust 型別藍圖

```rust
bitflags::bitflags! {
    /// 同碼邊之語法、邊界與結算屬性位元遮罩
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    pub struct EdgeFlags: u32 {
        /// 該邊以顯式聲調鍵／終止鍵完整結算（如許氏 d/f/j/s、大千 6/3/4/7/Space）
        const EXPLICIT_TERMINATOR = 1 << 0;
        /// 該邊屬隱式推擠結算（如許氏省略一聲或連打自動切分）
        const IMPLICIT_FLUSH      = 1 << 1;
        /// 該邊由使用者手動選字或釘選鎖定（最高不可覆寫權）
        const USER_PINNED         = 1 << 2;
        /// 單一大寫英文字母邊（如 `A`、`F`），用於與 `CapitalizedWord`（如 `Amad`）分離競爭
        const SINGLE_UPPER        = 1 << 3;
        /// 合法詞彙之進行中前綴（僅供防閃爍展示遲滯與補全，不視作已完形詞）
        const IS_PREFIX_ONLY      = 1 << 4;
        /// 跨音節／多字複合詞（具備高凝聚力加成）
        const IS_COMPOUND         = 1 << 5;
        /// 程式碼識別字／型號／混搭代號（如 `F2A`、`V2.0`、`camelCase`）
        const IS_IDENTIFIER       = 1 << 6;
        /// 來自個人學習記憶（必須受條件式語境與防中毒檢查保護）
        const FROM_USER_MEMORY    = 1 << 7;
        /// 需要保留原始鍵序以供跨句排比回溯改寫
        const REWRITABLE          = 1 << 8;
    }
}

/// 單一原始按鍵原子（嚴格保留大小寫、Shift 狀態與時間戳，支援三層退格與精確同碼還原）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyEventAtom {
    pub ch: char,
    pub is_shift: bool,
    pub is_caps_effective: bool,
    pub is_numpad: bool,
    pub is_space: bool,
    pub timestamp_ms: u32,
}

/// 跨全語系軌道唯一識別
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TrackId {
    ZhHsu,
    ZhStandard,
    ZhEt26,
    ZhPinyin,
    ZhCangjie,
    ZhArray30,
    ZhFourCorner,
    ZhLongkan,
    En,
    Eu(u16),       // ISO/pack index，避免 heap 配置
    SaAm,
    LatinIdent,
    JaRomaji,
    KoRomaja,
    Ko2Bul,
    ViTelex,
    Numeric,
    UserDict,
    Ext(u16),
}

/// 統一實體語意類別（供中文九大拓撲與神經重排器對外語詞元做免重訓投影）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EntityClass {
    #[default]
    None,
    ProperNoun,    // Google, Tokyo, Amad
    CommonWord,    // mad, book, test
    TechIdent,     // F2A, V2.0, camelCase, API
    NumberQuant,   // 42, 3.14, 15*6-3
    ForeignClause, // 完整日／韓／越文片語
}

/// 統一按鍵座標同碼邊（Key-Span Homocode Edge）
#[derive(Debug, Clone)]
pub struct HomocodeEdge {
    pub start_key: usize,         // 含 [start_key, end_key)
    pub end_key: usize,           // 不含
    pub track: TrackId,
    pub surface: String,          // 候選顯示字串（如 "沒"、"mad"、"A"、"Amad"、"ありがとう"）
    pub reading: String,          // 注音／假名／詞根讀音標記
    pub raw_prior: f32,           // 原軌道分數（僅供診斷與同軌排序）
    pub norm_prior: f32,          // 跨軌標準化對數勝率 u~(e)
    pub flags: EdgeFlags,
    pub entity_class: EntityClass,
    pub sub_units: u16,           // 中文音節數 / 歐文詞元數 / 假名拍數
}

/// 使用者按鍵座標釘選（取代舊版字元索引 user_pinned）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeySpanPin {
    pub start_key: usize,
    pub end_key: usize,
    pub track: TrackId,
    pub surface: String,
}

/// 統一按鍵座標同碼詞網格
pub struct KeySpanLattice {
    pub key_len: usize,
    pub edges_by_start: Vec<Vec<HomocodeEdge>>, // len == key_len
    pub pins: Vec<KeySpanPin>,
    pub manual_key_cuts: Vec<usize>,            // Shift+Tab 寫入之原始按鍵斷詞點
}

/// 各語系軌道統一發射介面
pub trait TrackEmitter {
    fn track_id(&self) -> TrackId;
    /// 僅發射自 `start_key` 開始之合法（或前綴）同碼邊；必須自限 Beam 上限。
    fn emit_from(
        &self,
        keys: &[KeyEventAtom],
        start_key: usize,
        role: TrackRole,
        out: &mut Vec<HomocodeEdge>,
    );
    /// 評估同軌道相鄰邊之連續轉移加成（如英文 bigram、日文動詞活用接續、中文雙詞轉移）
    fn intra_track_bonus(&self, prev: &HomocodeEdge, cur: &HomocodeEdge) -> f32 {
        0.0
    }
}

/// 統一候選分組（供 UI 呈現跨語同碼選字列表）
#[derive(Debug, Clone)]
pub struct HomocodeCandidateGroup {
    pub start_key: usize,
    pub end_key: usize,
    pub surface: String,
    pub track: TrackId,
    pub badge: &'static str, // ""（主軌免標）/ "英" / "日" / "韓" / "倉" / "行" / "梵" / "拼"
    pub score: f32,
    pub is_pinned: bool,
}
```

### 3.2 滑動視窗與增量快取契約

* **按鍵滑動視窗上限**：`KEY_WINDOW_MAX = 192` 鍵（約等同現行 `service.rs` `28 + 20 = 48` 音節聯合重估視窗之安全上界）。
* **Viterbi 回溯深度**：嚴格維持與現行 `viterbi.rs` 對齊之 `MAX_LOOKBACK = 24` 個語意節點。
* **增量發射快取**：每次鍵入新鍵 $k_{N-1}$ 時，只需針對 `start_key ∈ [max(0, N - max_span_of_track), N)` 補發受影響的邊；既有遠離尾端的 `edges_by_start[s]` 直接複用。

---

## §4 各語系軌道發射器規則與複雜度剪枝（Per-Track Emission & Beam Pruning）

### 4.1 各軌道發射與有效性約束

1. **中文語音軌（`ZhHsu` / `ZhStandard` / `ZhEt26` / `ZhPinyin`）**：
   * 復用並擴展 [`gold_universal.rs`](file:///home/yuktesha/ATGprjs/ruhi/ruhi-core/src/router/gold_universal.rs) 之 `parse_hsu_fuzzy_slots_with_raw` 與 `parse_standard_fuzzy_slots`。
   * 每段音節序列精確記錄 `[start_key, end_key)` 與 `EXPLICIT_TERMINATOR` / `IMPLICIT_FLUSH`。
   * 查表必須同時穿透記憶體索引與 mmap 載入之 `lexicon_core.bin`（統一使用 `for_each_bopomofo_match`）。
   * 未完形之 `pending` 音節（如打到 `m a` = `ㄇㄟ` 尚未敲聲調）發射帶 `IS_PREFIX_ONLY` 之預覽邊，確保畫面即時回饋且不干擾已定形路徑。
2. **中文形碼軌（`ZhCangjie` / `ZhArray30` / `ZhFourCorner`）**：
   * 受嚴格最大碼長限制（倉頡 ≤ 5、行列 ≤ 4、四角 ≤ 5）；超過碼長或無合法字根即停止發射，自然讓位給歐文／其他軌。
   * 具特別碼／簡碼高頻字享有 `EXPLICIT_TERMINATOR` 級加成，但不搶佔多音節中文複合詞。
3. **泛歐語系與識別字軌（`En` / `Eu` / `SaAm` / `LatinIdent`）**：
   * **關鍵分離定理（根治 `Amad` / `Fmad` 類別問題）**：
     * 遇到大寫字母 `k_i` 時，`LatinIdent` 必發射獨立的 `SingleUpper` 邊 `[i, i+1)`（旗標 `SINGLE_UPPER | EXPLICIT_TERMINATOR`），例如 `"A"`、`"F"`。
     * 若 `k_i..k_j` 符合正式字典或高信心形態學／專名形（例如 `"Amad"`、`"Google"`、`"Shift"`），**同時**發射獨立的 `[i, j)` 邊。
     * 因此當鍵序為 `eofAmadeof` 時，DAG 中天然同時存在：
       * 路徑 ①：`有[0,3)` → `Amad[3,7)` → `有[7,10)`（人名解讀）
       * 路徑 ②：`有[0,3)` → `A[3,4)` → `沒有[4,10)`（高凝聚中文複合詞 `沒有` 勝出！）
   * `LatinIdent` 另負責無空白英數混合型號（`F2A`、`V2.0`、`RTX5070`）、`camelCase`、`snake_case`、URL／路徑，旗標標記 `IS_IDENTIFIER`。
4. **東亞多語軌（`JaRomaji` / `KoRomaja` / `Ko2Bul` / `ViTelex`）**：
   * 僅在該軌道處於 `active`（或 `passive` 條件觸發）時發射。
   * 日文羅馬字須驗證完整母音音節閉包與長音／促音合法性（如 `arigatou` → `ありがとう`）；禁止碎裂單字母羅馬字噪音（如 `k`、`s`）。
   * 韓文 RR 遵循音節初／中／終聲邊界合法性；兩套式遵循組字狀態機；越南文 Telex 驗證聲調修飾位置。
5. **通用系統軌（`Numeric` / `UserDict` / `Templates`）**：
   * 數字與運算子（`15*6-3`）發射 `EntityClass::NumberQuant` 邊。
   * `UserDict` 自建詞優先權高於一般詞庫但絕不突破 `|rule_score| <= 35.0` 上限。

### 4.2 複雜度剪枝紅線（Hard Beam Caps）

為確保極端多語言全勾選時仍維持毫秒級即時解碼，強制執行雙層 Beam 剪枝：

| 參數 | 上限值 | 說明 |
| :--- | :--- | :--- |
| `B_track`（單起點單軌上限） | `≤ 6` | 同一 `start_key`、同一 `TrackId` 保留 `norm_prior` 最高之前 6 條邊（釘選邊不計入） |
| `B_total`（單起點全軌總上限） | `≤ 24` | 同一 `start_key` 跨全軌道保留前 24 條邊（但保證每個有合法輸出的 `active` 軌道至少保留 1 條代表邊，避免同碼候選遭餓死！） |
| `max_edges_per_span` | `≤ 4` / 軌 | 避免同區間同軌道塞滿低分同音單字 |
| 全圖邊數複雜度 | $O(N \cdot |\mathcal{M}| \cdot B_{\text{track}})$ | 線性隨按鍵長度增長，杜絕指數級爆炸 |

---

## §5 跨語系統一評分方程與九大構式拓撲融合（Unified Scoring & Topologies I–IX）

> **鐵律聲明**：本節嚴格遵循專案 [`AGENTS.md`](file:///home/yuktesha/ATGprjs/ruhi/AGENTS.md) 四大禁忌：禁止單字權重打地鼠、禁止預拼透明短語、單條人工規則 `|score| <= 35.0`、零極端全域負分。

### 5.1 統一評分方程

$$\text{Score}(P) = \sum_{e \in P} \Big(\tilde{u}(e) + \beta_{\text{term}}(e) + \gamma_{\text{coh}}(e) + \pi_{\text{role}}(e)\Big) + \sum_{t=1}^{|P|-1} \Psi_{\text{trans}}(e_{t-1}, e_t) + \Omega_{\text{topo}}(P) + \Lambda_{\text{neural}}(P)$$

各分量定義如下：

1. **跨軌標準化先驗 $\tilde{u}(e)$**：
   * 不同語系詞庫權重尺度各異（如中文 `lexicon_core.tsv` 為 `1..900` 整數、英文 `lexicon_english.tsv` 為 `0..100` 浮點），**嚴禁直接相加比較**。
   * 每條軌道 $m$ 透過單調仿射或分位數映射（按 `norm_prior = a_m · log(1 + freq_m) + b_m` 或校準表）將單詞先驗統一投影至同一對數勝率空間 $[-12.0, +12.0]$，並以 `mixed_homocode_dev.tsv` 離線校準 $(a_m, b_m)$，絕不人肉改動單字權重。
2. **顯式終止符加成 $\beta_{\text{term}}(e)$**：
   * `EXPLICIT_TERMINATOR`（如許氏明確按下 `d/f/j/s` 或大千明確按下 `6/3/4/7`）享有正向證據加成（反映使用者有意圖地敲下該語系的結構鍵）；`IMPLICIT_FLUSH` 為 `0`。
3. **跨度凝聚加成 $\gamma_{\text{coh}}(e)$**：
   * 按鍵跨度較長且構成單一完整詞元之邊（如中文雙字以上複合詞 `沒有`、完整英文詞 `Google`、`Antigravity`、完整日文活用詞 `ありがとう`）享有單調平滑之長度凝聚加成，自然勝過碎片單字切分。
4. **軌道角色偏置 $\pi_{\text{role}}(e)$**：
   * `primary` 軌給予微小正偏置（如 `+0.6`），`active` 為 `0.0`，`passive` 具適度門檻負偏置（如 `-2.5`，確保僅在無衝突高信心時勝出）。
5. **跨軌道轉移位勢 $\Psi_{\text{trans}}(e_{t-1}, e_t)$**：

| 轉移類型 | 位勢傾向 | 語言學直覺 |
| :--- | :--- | :--- |
| 同軌延續（`ZH → ZH`、`EN → EN`、`JA → JA`） | 正向平滑加成 | 自然書寫具語系局部連貫性（如 `I am [mad]` 鎖定 `EN → EN`） |
| `EN → 空白 → EN` | 強正向加成 | 空白隔開之連續英文詞串（`I am mad `）強烈維持英文軌 |
| `SingleUpper → ZH`（無空白） | 零額外懲罰 | 中文句中常直接嵌入單字母代號（`F沒`、`A沒`、`B點`、`X光`、`T恤`） |
| `ZH → 專名／數字 → ZH` | 溫和零懲罰 | 處置／介詞環綴常夾入外語專名（`在Google文件中`、`把API打開`） |
| `ZH → 低頻小寫短英文 → ZH`（無空白） | 負向切換成本 | 防止中文連打中無端冒出冷門 2–3 字母外語碎片 |

### 5.2 外語詞元之語意類別投影與九大拓撲結構對接

透過 `EntityClass`，外語同碼邊可直接無縫接入既有中文九大拓撲結構：

* **拓撲結構 IV — 跨軌道非局域環綴（Cross-Track Circumfix）**：
  * `[在/於/從/當] + <ProperNoun | TechIdent | ForeignClause> + [中/裡/內/上/下/時/後/前]`
  * 例：`在 [Google] 文件中`、`從 [Tokyo] 回來`、`把 [API] 接上`。
* **拓撲結構 V — 跨分句平行同態回溯改寫（Cross-Clause Parallel Homomorphism Retroactive Rewrite）**：
  * 當 `ruhi-session` 保留各已上屏但未釘選片段之原始 `KeySpanRecord` 時：
    * 若前分句 $C_{k-1}$ 出現含未釘選 `REWRITABLE` 外語詞元之結構（如 `有 [Amad] 有 B`），
    * 而後分句 $C_k$ 經跨標點解析出平行骨架（如 `有 C 沒有 D`），
    * 且重新解碼 $C_{k-1}$ 之原始鍵序 `eofAmadeofB` 確實存在合法替代路徑 `有 A 沒有 B`，使平行對齊增益超過翻盤門檻 $\Delta_{\text{parallel}}$：
    * 系統即**自動將前分句回溯改寫為 `有A沒有B`**，同時寫入 `Undo` 堆疊（使用者隨時可一鍵 `Ctrl+Z` 還原回 `有Amad有B`）。
* **拓撲結構 VI / VII / VIII / IX（價態換位、關係子句、全稱協變、連謂錐）**：
  * 將 `ProperNoun` / `TechIdent` / `NumberQuant` 投影為標準名詞論元，自動參與 `把 [V2.0] 發布出去`、`連 [Rust] 都寫不崩` 等句法約束。

---

## §6 統一候選視窗、選字、釘選與反悔機制（Unified Homocode Candidate UX）

### 6.1 跨語統一候選視窗

當游標位於某鍵區間，使用者按下 `↓`（選字）、`↑`（選詞）、`Q`（快選）或 `Tab` 時，候選列收集所有覆蓋游標按鍵區間之跨軌同碼邊，依統一後驗分數降序去重排列：

* **主軌道候選**：不顯示額外徽章（維持乾淨閱讀體驗）。
* **非主軌道候選**：於候選詞旁附帶極簡語系徽章（pill）：
  * `英`（`En` / `LatinIdent`）、`日`（`JaRomaji`）、`韓`（`KoRomaja`/`Ko2Bul`）、`倉`（`ZhCangjie`）、`行`（`ZhArray30`）、`角`（`ZhFourCorner`）、`拼`（`ZhPinyin`）、`梵`（`SaAm`）、`越`（`ViTelex`）、`歐`（`Eu`）。
* **範例**：在「`F沒`」之「沒」或「`F沒`」跨度上按 `↓`，候選清單同時呈現：`1. 沒`、`2. 眉`、`3. 煤`、…、`7. Fmad 英`。選取後立即寫入 `KeySpanPin`，零重打、零切模式。

### 6.2 按鍵座標釘選（`KeySpanPin`）與手動斷詞

* 舊版 `user_pinned: HashMap<usize, String>` 以「字元索引」為鍵，在跨語詞元長度變化（例如 `Amad` 4 字元 ↔ `A沒` 2 字元）時會錯位失效。
* 新架構全面升級為 `KeySpanPin { start_key, end_key, track, surface }`：只要按鍵區間重疊且已被使用者釘選，任何後續打字重算、跨句回溯改寫或神經重排皆**絕對不得覆寫**。
* `Shift + Tab` 手動斷詞同樣升級為紀錄 `manual_key_cuts: Vec<usize>`（切在原始按鍵位置）。
* 任何跨句回溯改寫（Topology V）必須保存可逆快照，確保 **`Ctrl+Z` 單步撤銷**即可還原改寫前文字。

---

## §7 即時打字防閃爍與退格三層協議（Anti-Flicker Hysteresis & Three-Tier Backspace）

### 7.1 雙層分離原則：底層全軌存活，表層溫和遲滯

打長詞途中（例如 `A-n-t-i-g-r-a-v-i-t-y`、`a-r-i-g-a-t-o-u`），某些前綴子串可能暫時也能拼成短漢字。若每敲一鍵畫面都在中英文間反覆跳動，會造成嚴重視覺閃爍。

因此架構嚴格分離兩層：
1. **Active Trellis 層（底層）**：**永不提前殺死任何合法軌道的邊**。所有啟用軌道始終保持並存競爭。
2. **Display Hysteresis 層（表層）**：僅控制「當前預編輯畫面顯示哪一條路徑」：
   * 設上一幀顯示軌道為 $m_{\text{prev}}$，本幀最高分替代軌道為 $m_{\text{new}}$；
   * 僅當 $\text{Score}(m_{\text{new}}) - \text{Score}(m_{\text{prev}}) \ge \Delta_{\text{flip}}$（建議初值 `1.2`）或當前字元遇明確終止鍵／詞邊界（空白、標點、Enter）時，才切換畫面顯示軌道。
   * 如此打 `Antigravity` 時畫面平穩延續英文，打 `madeof`（`沒有`）時在明確詞凝聚力達成瞬間平順翻為中文，完全告別閃爍與誤殺。

### 7.2 三層退格（Three-Tier Backspace）與 `KeyEventAtom` 協作

由於完整保留了 `KeyEventAtom[]`：
* **字元退格（Char）**：刪除最後一個已上屏／已定形文字所對應的完整 `[start_key, end_key)` 區間。
* **音素／碼元退格（Phonetic）**：僅回退最後一個未定形音節的單一鍵盤符號（如許氏 `ㄇㄟ` → `ㄇ`）。
* **原始按鍵退格（Raw Key）**：直接彈出 `keys.pop()` 並重跑尾端增量發射，確保在 `F2A`、`Amad`、日文羅馬字任何狀態下皆 100% 確定性可逆。

---

## §8 個人學習與跨語系防中毒鐵律（Poison-Proof Personal Learning）

2026-12-19 實機測得之 `"fmad"` 與 `"amad"` 中毒事件證實：**在啟用同碼混打時，舊式無差別自動學習會把跨語撞碼噪音永久固化為使用者偏好，造成越打越錯的惡性循環。** 據此訂立三條最高學習鐵律：

### 8.1 鐵律一：零未選取跨軌碰撞自動寫入（Zero-Unselected-Auto-Poison Rule）

> **凡未經使用者明確選字或釘選（`!flags.contains(USER_PINNED)`）之詞元，只要同一按鍵區間 $[i, j)$ 在其他已啟用軌道 $m' \in \mathcal{M} \setminus \{m\}$ 上存在「含顯式終止鍵之合法詞元解析」，嚴禁將軌道 $m$ 之該詞元自動寫入個人學習記憶檔（`user_western_prefs.json`、`user_cache_lm.tsv` 等）。**

* 例：`Amad`、`Fmad`、`Feof` 在 `ZhHsu` 軌皆可拆解為 `[SingleUpper] + [顯式聲調合法音節]`，未經手動選取前**絕對不可**自動學入個人歐文記憶。
* 例：若使用者**親自**按 `↓` 選擇了 `Amad 英`，則標記為 `USER_PINNED` 並依 §8.2 寫入條件式同碼記憶。

### 8.2 鐵律二：條件式上下文同碼記憶（Context-Conditioned Homocode Memory）

個人偏好記錄升級為語境條件四元組：

```json
{
  "key_sig": "mad",
  "track": "en",
  "surface": "mad",
  "left_track": "en",
  "right_track": "space",
  "count": 3,
  "updated_at": 1797693000
}
```

* 在英文語境（`left_track == en`）手動選過 `"mad"`，只會強化英文句子裡的 `"mad"`，**絕對不會污染**中文句子裡的 `沒`（`left_track == zh_hsu`）或單一大寫後無空白之 `F沒`。

### 8.3 鐵律三：舊版中毒記憶檔自動自癒（Legacy Self-Healing Contract）

* 載入或查詢既有 `user_western_prefs.json` 與 `user_cache_lm.tsv` 時，任何違反 §8.1 碰撞判準且未帶 `explicit_user_pin: true` 標記之歷史詞條，於執行期自動壓制不參與同碼競爭，無須要求使用者手動刪除設定檔。

---

## §9 神經語意分析師（Deep-XL & BiSem）多軌協同演進（GLM v3+ Roadmap）

### 9.1 Phase A：免重訓接軌現行 `Deep-XL L2R+R2L` + `BiSem-70M v2`

在現行純中文訓練的 70M 雙專家模型上，將非中文同碼節點投影為相容之語意類別槽位（Semantic Placeholder Projection）送入評分：

| 軌道與 `EntityClass` | 投影占位詞元（送入 GLM 時） | 保留真實詞元 |
| :--- | :--- | :--- |
| `ProperNoun` (`Google`, `Tokyo`, `Amad`) | 高頻專名槽位（或依上下文匹配） | 上屏文字與顯示維持真實詞元 |
| `TechIdent` (`F2A`, `V2.0`, `API`) | 技術名詞／代號槽位 | 同上 |
| `NumberQuant` (`42`, `3.14`) | 數量槽位 | 同上 |
| `JaRomaji` / `KoRomaja` / `ViTelex` | 對應詞類或外語引用邊界 | 同上 |

### 9.2 Phase B：下一代原生多語混打 GLM v3（Zero Third-Party LLM Lineage）

* 延續既有零第三方大型語言模型血統與純淨開源訓練管線：
  * 於預訓練／微調語料中納入真實繁中混打標記資料，新增專屬追蹤詞表槽位：`<EN_WORD>`、`<EN_PROPER>`、`<EN_IDENT>`、`<SINGLE_UPPER>`、`<JA_SPAN>`、`<KO_SPAN>`、`<NUM>`。
  * 在 `BiSem` Hard-Negative MBR 訓練中直接加入**跨軌同碼負樣本**（如 `有 Amad 有 B，有 C 沒有 D` vs `有 A 沒有 B，有 C 沒有 D`；`所以 Fmad 有大寫` vs `所以 F 沒有大寫`），讓神經語意層原生學會跨軌與跨分句同碼消歧。

---

## §10 跨平台架構邊界與 `ruhi-session` 狀態統一

嚴格奉行單一事實來源（Single Source of Truth）：

* **`ruhi-core`**：獨家持有 `KeySpanLattice`、`TrackEmitter` 實作、統一評分方程、Beam 剪枝、防中毒記憶與九大拓撲。
* **`ruhi-session`**：獨家持有 `KeySpanRecord` 帳本（涵蓋已組字但未按 Enter 送出之段落）、`KeySpanPin` 轉換、`Ctrl+Z` 跨句回溯撤銷堆疊與統一 `HomocodeCandidateGroup` 輸出快照。
* **各平台薄殼前端**（嚴禁複製任何混打猜測邏輯）：
  * `ruhi-tsf`（Windows）、`ruhi-linux/ibus-rs`（Linux）、`ruhi-android`、`ruhi-macos`、WASM Web 客戶端，僅負責：
    1. 將平台鍵盤事件忠實轉換為 `KeyEventAtom`。
    2. 渲染 `HomocodeCandidateGroup` 之字串與非主軌極簡語系徽章。
    3. 將使用者滑鼠點擊／按鍵選取之 `(start_key, end_key, track, surface)` 回傳給 `ruhi-session` 建立 `KeySpanPin`。

---

## §11 分階段實作路線圖與舊碼退場計劃（Phased Rollout & Legacy Deprecation）

| 階段 | 目標與交付物 | 可退場之舊邏輯 | 風險等級 |
| :--- | :--- | :--- | :--- |
| **Phase 0（基準建立）** | 定稿本規格書；建立專屬混打開發評估集 `ruhi_lexicon/eval/mixed_homocode_dev.tsv`（**嚴格隔離，絕不碰觸 `test.tsv` / `typing_tw.tsv`**），涵蓋歐漢撞碼、單大寫代號、型號、日／韓／梵／形碼混打與跨句排比題型。 | 無 | 極低 |
| **Phase 1（核心與雙語試點）** | 實作 `homocode_lattice.rs` 核心 DAG、Viterbi、`KeySpanPin`、`Anti-Flicker` 與 `ZhHsu`/`ZhStandard`/`En`/`LatinIdent`/`Numeric` 發射器；接通跨語 `↓` 統一候選列與 §8 防中毒記憶。 | `engine.rs` 之 `Fmad`/`Amad` 個別護欄與部分 `try_split_*` 分支（以 Feature Flag 漸進切換） | 中 |
| **Phase 2（全軌道接入）** | 實作並接入 `JaRomaji`、`KoRomaja`/`Ko2Bul`、`ZhCangjie`、`ZhArray30`、`ZhFourCorner`、`ZhPinyin`、`SaAm`、`Eu`、`ViTelex`、`Ext` 之 `TrackEmitter`；同步開放設定中心勾選介面（`homocode_mixed_tracks`）。 | `gold_universal.rs` 內散落之硬編碼特例救援 | 中 |
| **Phase 3（跨句回溯改寫）** | 在 `ruhi-session` 上線 `KeySpanRecord` 帳本與拓撲結構 V 跨分句平行同態回溯改寫（`有Amad有B，有C沒有D` → `有A沒有B`）＋ `Ctrl+Z` 單步撤銷。 | 無 | 低–中 |
| **Phase 4（GLM v3 與徹底收斂）** | 訓練原生多軌混打槽位之 `Deep-XL` / `BiSem v3`；將 `homocode_lattice` 設為預設唯一混打管線。 | 徹底退場舊式 `is_latin_mode` 搶先切換迷宮 | 中 |

---

## §12 強制驗收閘門與效能紅線（Mandatory Quality Gates & Invariants）

每一階段交付合併前，必須 100% 通過以下閘門：

1. **效能紅線**：
   * 一般 15 鍵混打輸入之 `KeySpanLattice` 構建＋Viterbi 解碼延遲：**`p95 < 3.0 ms`**。
   * 48 音節無標點長句最壞情況解碼延遲：嚴格維持 **`< 55.0 ms`**。
2. **純中文零退化閘門**：
   * `ruhi_eval --set dev --gate` 必須判定 **`PASS`**，`broken_count == 0` 且總字元錯誤數不退化。
3. **多軌同碼基準閘門（自 Phase 1 起）**：
   * `mixed_homocode_dev.tsv` 整體 Top-1 正確率 **≥ 98.0%**，且 Top-5（按 `↓` 選字一次可達）覆蓋率 **≥ 99.8%**。
   * 必過回歸經典案例：`所以F沒有大寫`、`有A沒有B，有C沒有D，有E沒有F，有看沒有懂。`、`F2A`、`V2.0`、`I am mad `、`在Google文件中`、`這是gold金語言`、`fyen`（發音）、`ありがとう`（啟用日文軌時）。
4. **零干擾驗證**：
   * 未勾選之軌道（如未勾選日／韓／倉頡）在單元測試中斷言 **`edges_emitted == 0`**。
5. **防中毒驗證**：
   * 重複輸入未選取跨軌碰撞詞元 10 次後，斷言 `user_western_prefs.json` 零新增中毒詞條；預埋舊版中毒檔重放亦必須 100% 自癒。
6. **既有專案鐵律**：
   * `scripts/lint_scoring_rules.py`：**0 項違規**。
   * `test_array_collision_audit_and_auto_handover_delivery_261019`：**`unsuppressed_active_collisions_count == 0`**。
   * 若更動 `lexicon_core.tsv`，確保雙份檔案位元組完全一致。
   * `ruhi-core`、`ruhi-session`、`ruhi-linux/ibus-rs`（及有觸及時之 `ruhi-tsf`）全量單元測試 100% 通過。
