// SPDX-License-Identifier: Apache-2.0
// ruhi-core/src/router/discourse_reranker.rs — 純 Rust 雙向代詞與有生性語篇重排序器 (`v0.9` Stage B1)
//
// 針對第三人稱代詞（「他／她／它／牠」及其複數「他們／她們／它們／牠們」）在同音字詞網格中之長距消歧需求，
// 掃描 N-Best 候選路徑之整句雙向線索（同句指代一致性、配偶方向不對稱防護、動物詞與量詞、
// 左側先行詞／無生屬性與局部受事／主事謂語、人類行為與認知謂語），
// 嚴格限定調整幅值於 `[-6.0, +6.0]`，零 COM ABI 變動且零外部推論依賴。

use std::collections::HashMap;

use super::lattice::LatticeNode;

/// N-Best 相對最高分容許邊際（超過此差距的候選路徑不參與語篇翻盤）
pub const RERANK_SCORE_MARGIN: f64 = 12.0;
/// 單句語篇加權絕對上限
const DISCOURSE_DELTA_CAP: f64 = 6.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PronounKind {
    He,
    She,
    It,
    Animal,
    Deity,
}

#[inline]
fn classify_pronoun(word: &str) -> Option<PronounKind> {
    match word {
        "他" | "他們" => Some(PronounKind::He),
        "她" | "她們" => Some(PronounKind::She),
        "它" | "它們" => Some(PronounKind::It),
        "牠" | "牠們" => Some(PronounKind::Animal),
        "祂" | "祂們" => Some(PronounKind::Deity),
        _ => None,
    }
}

const DEITY_CONTEXT_CUES: &[&str] = &[
    "神", "上帝", "天主", "天父", "耶穌", "基督", "佛", "菩薩", "觀音", "媽祖", "神明", "神祇",
    "造物主", "真主", "聖靈",
];

/// 快速檢查詞網格是否包含第三人稱代詞（「他／她／它／牠」或其複數）
#[inline]
pub fn dag_has_third_person_pronoun(dag: &HashMap<usize, Vec<LatticeNode>>) -> bool {
    dag.values()
        .any(|nodes| nodes.iter().any(|n| classify_pronoun(&n.word).is_some()))
}

/// 統計詞網格中含有第三人稱代詞之不同起始音節槽位數量（供雙代詞並列網格擴增 N-Best 之用）
#[inline]
pub fn dag_third_person_pronoun_slot_count(dag: &HashMap<usize, Vec<LatticeNode>>) -> usize {
    dag.values()
        .filter(|nodes| nodes.iter().any(|n| classify_pronoun(&n.word).is_some()))
        .count()
}

const MIXED_PERSON_CUES: &[&str] = &[
    "男女", "夫婦", "夫妻", "情侶", "兄妹", "姐弟", "姊弟", "父母", "爸媽", "兩人", "兩位", "雙方",
    "彼此", "互相",
];

/// 一般女性稱謂／角色詞（不含配偶名詞，避免「養育妻子／告訴其妻子」誤判主詞為陰性）
const FEMALE_GENERAL_CUES: &[&str] = &[
    "媽媽", "母親", "小姐", "女士", "女孩", "女生", "女子", "女人", "女兒", "姐姐", "姊姊",
    "妹妹", "奶奶", "外婆", "阿姨", "姑姑", "新娘", "公主", "女王", "女神", "女星", "少女",
    "孕婦", "姑娘", "閨蜜", "母后", "婆婆", "媳婦", "嫂子", "大嫂",
];

/// 配偶類女性名詞：僅於代詞左側出現或為代詞繫詞賓語時方指向陰性主體
const FEMALE_SPOUSE_CUES: &[&str] = &[
    "妻子", "太太", "老婆", "女友", "女朋友", "未婚妻",
];

const MALE_CUES: &[&str] = &[
    "先生", "男人", "男孩", "男生", "男子", "少年", "父親", "爸爸", "兒子", "丈夫", "老公", "新郎",
    "哥哥", "弟弟", "爺爺", "外公", "叔叔", "舅舅", "國王", "王子", "男星", "男友", "男朋友",
    "未婚夫", "紳士",
];

const ANIMAL_SUBSTR_CUES: &[&str] = &[
    "小狗", "小貓", "貓咪", "小花貓", "長尾貓", "兔子", "老虎", "獅子", "大象", "猴子", "烏龜",
    "青蛙", "蝴蝶", "蜜蜂", "寵物", "動物", "毛小孩", "鯨魚", "海豚", "企鵝", "恐龍", "老鷹",
    "麻雀", "鴿子", "公雞", "母雞", "山羊", "綿羊", "野狼", "狐狸", "松鼠", "刺蝟", "倉鼠",
    "鸚鵡", "金魚", "鯉魚", "鱷魚", "袋鼠", "熊貓", "小鳥", "家畜", "牲畜", "禽獸",
];

const ANIMAL_EXACT_TOKENS: &[&str] = &[
    "狗", "貓", "鳥", "豬", "羊", "牛", "馬", "雞", "鴨", "鵝", "魚", "蛇", "狼", "熊", "鹿", "虎",
    "獅", "象", "猴", "兔", "鼠", "龜", "蛙", "蜂", "蝶", "鷹", "鶴",
];

const ANIMAL_CLASSIFIERS: &[&str] = &["隻", "匹", "頭", "條"];

/// 複數動物量化／群體標記（句內無此類標記且前文有人類時，複數代詞優先指向人類超集「他們／她們」）
const PLURAL_ANIMAL_QUANTIFIERS: &[&str] = &[
    "兩隻", "三隻", "四隻", "五隻", "幾隻", "多隻", "兩條", "三條", "幾條", "兩匹", "三匹", "兩頭",
    "三頭", "一群", "這群", "那群", "成群", "許多", "很多", "不少", "這些", "那些", "所有", "們",
];

/// 嚴格屬於無生事物或抽象概念之領屬本質屬性（排除人物共有之「優點／缺點」）
const INANIMATE_ATTR_AFTER_DE: &[&str] = &[
    "意思", "意義", "本質", "作用", "效果", "用途", "功能", "原理", "結構", "形式", "版本",
    "顏色", "形狀", "大小", "重量", "體積", "輪廓", "反作用力", "嚴重性", "對象", "成分",
    "性質", "特性", "特徵", "本質上",
];

const HUMAN_ATTR_AFTER_DE: &[&str] = &[
    "眼睛", "眼神", "身體", "手", "臉", "嘴", "心情", "憤怒", "脾氣", "個性", "性格", "名字",
    "姓名", "工作", "生活", "妻", "妻子", "老婆", "丈夫", "老公", "孩子", "父親", "母親", "爸爸",
    "媽媽", "兒子", "女兒", "老師", "學生", "朋友", "健康", "意見", "想法", "作品", "優點", "缺點",
];

const AUX_ADVERB_SKIP: &[&str] = &[
    "只", "只是", "僅", "僅僅", "就", "也", "都", "還", "仍", "將", "終將", "已", "已經", "曾",
    "曾經", "正在", "在", "可以", "能", "不能", "無法", "必須", "應該", "勢必", "會", "不會",
    "不", "並", "完全", "正",
];

const COPULA_WORDS: &[&str] = &[
    "是", "就是", "只是", "都是", "為", "成為", "將成為", "終將成為", "變成",
    "並非", "不是", "並不是", "是個", "並非是",
];

const HUMAN_ROLE_CUES: &[&str] = &[
    "人", "人類", "知識份子", "知識分子", "科學家", "工程師", "老師", "教師", "醫生", "醫師",
    "教授", "學生", "同學", "朋友", "同事", "老闆", "主管", "員工", "專家", "學者", "作家",
    "作者", "記者", "警察", "法官", "律師", "總統", "部長", "市長", "議員", "顧客", "客人",
    "司機", "選手", "導演", "演員", "歌手", "病人", "患者", "嬰兒", "小嬰兒", "小孩", "孩子",
    "老人", "人物", "天才", "人才", "高手", "英雄", "聖人", "修行人", "僧侶", "死者", "敵人",
    "人選",
];

const INANIMATE_COMPLEMENT_NOUNS: &[&str] = &[
    "世界", "音根", "香蕉皮", "表達", "依據", "子音", "母音", "客體", "物質", "系統", "程式",
    "軟體", "硬體", "工具", "方法", "方案", "計畫", "計劃", "問題", "現象", "概念", "理論",
    "原則", "規則", "制度", "法律", "政策", "模型", "架構", "平台", "產品", "商品", "物品",
    "物件", "東西", "材料", "星球", "宇宙", "本體", "環境", "版本", "形式", "顏色", "結果",
    "原因", "理念", "行為", "影子", "部分", "部份", "植物", "樹木", "花朵", "森林", "海洋",
    "河流", "食物", "書籍", "文章", "檔案", "電腦", "手機", "網站", "網頁", "網路", "機器",
    "電池", "裝置", "設備", "字音", "符號", "詞彙", "字詞", "答案", "結論", "證據", "基礎",
    "條件", "過程", "媒介", "橋樑", "機制",
];

const INANIMATE_PREDICATE_CUES: &[&str] = &[
    "誤導", "分割", "被分割", "分成", "歸類", "發生作用", "無關", "立足", "攝取", "轉變",
    "轉變成", "聯結", "連結", "助益", "運作", "運行", "包含", "含有", "具有", "提供", "支援",
    "採用", "基於", "屬於", "位於", "儲存", "消耗", "發光", "發熱", "融化", "蒸發", "燃燒",
    "損壞", "故障", "上市", "推出", "代表著", "指的", "是指", "表達", "變成一", "隨著",
    "帶領", "產生", "被舉得", "無怨無悔", "往上昇", "意指", "的意思",
];

const HUMAN_PREDICATE_CUES: &[&str] = &[
    "說", "告訴", "回答", "詢問", "抗議", "逃稅", "控告", "笑", "哭", "喊", "想", "覺得",
    "認為", "相信", "以為", "希望", "決定", "打算", "願意", "喜歡", "愛", "討厭", "恨",
    "害怕", "擔心", "生氣", "開心", "高興", "難過", "傷心", "感動", "驚訝", "後悔", "忘記",
    "記得", "學習", "工作", "上班", "退休", "畢業", "結婚", "離婚", "懷孕", "去世", "過世",
    "死了", "生病", "受傷", "吃飯", "睡覺", "起床", "回家", "出門", "旅遊", "聊天", "道歉",
    "感謝", "原諒", "照顧", "陪伴", "拒絕", "答應", "反對", "批評", "稱讚", "抱怨", "提醒",
    "邀請", "見面", "親自", "測試", "享受", "贖罪", "從事", "受過", "稍等", "心不在焉",
    "看著書", "看書", "啟蒙", "攜帶", "抓住", "平和", "擔負", "養育", "運用",
    "傷害", "執著", "無辜", "到達",
];

/// 嚴格屬於人類社會／言語／機構之謂語（與人畜共有之「愛／喜歡／吃／睡／生病」區隔，避免阻擋動物先行詞「牠」）
const HUMAN_EXCLUSIVE_PREDICATE_CUES: &[&str] = &[
    "說", "告訴", "回答", "詢問", "抗議", "逃稅", "控告", "認為", "以為", "相信", "決定", "打算",
    "學習", "工作", "上班", "退休", "畢業", "結婚", "離婚", "聊天", "道歉", "原諒", "批評", "稱讚",
    "抱怨", "提醒", "邀請", "親自", "測試", "贖罪", "從事", "受過", "看書", "看著書", "啟蒙", "養育",
];

/// 嚴格屬於人類身分／社會關係／智慧財產之領屬名詞（不適用於動物領屬「牠的名字／眼睛」）
const HUMAN_EXCLUSIVE_ATTR_AFTER_DE: &[&str] = &[
    "工作", "妻", "妻子", "老婆", "丈夫", "老公", "老師", "學生", "意見", "想法", "作品",
];

/// B 原則直接及物／人際有生動詞（同句 `主詞 == 賓語` 須用反身代詞「自己」而非重複 `ㄊㄚ`）
const TRANSITIVE_BINDING_B_VERBS: &[&str] = &[
    "愛", "疼", "喜歡", "討厭", "恨", "照顧", "陪伴", "陪", "保護", "抱", "摸", "餵", "牽", "追",
    "找", "幫", "幫助", "信任", "想念", "黏", "依賴", "守著", "看著", "盯著", "帶著",
];

/// 伴隨／攜帶寵物動詞（人類主詞後引介從屬動物賓語，不搶占後續人類主詞代詞）
const COMITATIVE_PET_VERBS: &[&str] = &[
    "帶著", "牽著", "抱著", "領著", "遛著", "背著", "帶了", "牽了", "抱了", "攜帶", "養了", "養著",
];

/// 言語／心理補語標記（出現於寵物與代詞之間時，保留小句內動物先行詞「牠」）
const SPEECH_COMPLEMENT_CUES: &[&str] = &[
    "說", "告訴", "覺得", "認為", "以為", "怕", "擔心", "希望", "發現", "知道",
];

/// 人類情感／愛戀修飾語（`她心愛的少年` 等結構不指向隨行寵物）
const HUMAN_AFFECTION_MODIFIERS: &[&str] = &[
    "心愛", "深愛", "摯愛", "鍾愛", "最愛", "親愛", "敬愛", "愛慕", "暗戀",
];

/// 寵物專屬身體／用品屬性（`牠的尾巴／項圈` 等領屬結構維持指向「牠」）
const PET_ATTR_AFTER_DE: &[&str] = &[
    "尾巴", "毛", "爪", "飼料", "狗糧", "貓糧", "窩", "籠", "項圈", "牽繩",
];

/// 直接作用於寵物賓語之動詞／介詞（維持 `摸牠／餵牠／把牠`）
const DIRECT_PET_OBJ_VERBS: &[&str] = &[
    "愛", "喜歡", "摸", "抱", "餵", "疼", "照顧", "陪", "叫", "給", "幫", "替", "向", "對", "跟",
    "和", "與", "把", "將", "讓", "使",
];

/// 動物小句常見謂語起首（排除將 `牠很乖` 誤判為人類主詞延續）
const PET_SMALL_CLAUSE_PREDS: &[&str] = &[
    "很", "太", "真", "好", "也", "都", "在", "正", "一直", "愛", "喜歡", "搖", "叫", "吠", "喵",
    "吃", "睡", "跑", "跳", "乖", "可愛",
];

/// 有生主體專屬生理／狀態謂語（人類與動物皆可，但無生事物「它」不適用；僅用於阻擋跨句無生先行詞誤導）
const ANIMATE_PREDICATE_CUES: &[&str] = &[
    "在睡", "沒睡", "睡覺", "睡著", "睡了", "睡醒", "醒了", "很餓", "好餓", "吃飽", "肚子餓",
    "曬太陽",
];

const HUMAN_MORTALITY_ANTECEDENTS: &[&str] = &["死了", "去世", "過世", "死者", "遺體"];
const BURIAL_DISPOSAL_PREDS: &[&str] = &["火葬", "火葬場", "埋了"];

const INANIMATE_OBJ_VERBS: &[&str] = &[
    "使用", "安裝", "下載", "上傳", "開啟", "打開", "關閉", "執行", "修改", "編輯", "刪除",
    "複製", "貼上", "儲存", "備份", "更新", "升級", "移除", "設定", "調整", "修復", "修理",
    "購買", "賣掉", "拿起", "放下", "放進", "放入", "裝進", "搬動", "擦拭", "清洗", "閱讀",
    "播放", "列印", "解析", "編譯", "部署", "製造", "生產", "發明", "研發", "打造", "拆解",
    "組裝", "保存", "收藏", "達到", "接受", "仰賴", "回憶起", "給予", "給與", "感覺到",
    "立足在", "加在", "發現", "誤認", "認識",
];

/// 「把／將 + 它 + 處置／釋義謂語」專屬無生受事處置動作
const BA_JIANG_INANIMATE_PREDS: &[&str] = &[
    "解釋", "解視", "打開", "開啟", "放進", "放入", "關閉", "刪除", "保存",
];

const INANIMATE_ANTECEDENTS: &[&str] = &[
    "偈子", "版本", "物體", "行星", "星球", "行動", "反作用力", "軟體", "系統", "程式",
    "工具", "方法", "方案", "問題", "現象", "電腦", "手機", "檔案", "裝置", "機器", "食物",
    "玩具", "文章", "書籍", "宇宙", "本體", "理念", "行為", "知識", "神經纖維", "神經細胞",
    "香蕉皮", "音根", "子音", "客體", "物質", "衣服", "法門", "形式", "模型", "架構", "模組",
    "演算法", "資料庫", "伺服器", "快取", "引擎", "視窗", "介面", "精神食糧", "必要條件",
];

/// 跨句前文補充無生／技術載體先行詞，供跨句「它」指代消歧使用（僅限具體器物／軟體／媒體載體，排除廣泛抽象名詞以免誤傷下句）
const CROSS_SENTENCE_INANIMATE_CUES: &[&str] = &[
    "伺服器", "資料庫", "演算法", "框架", "套件", "模組", "服務", "引擎", "輸入法", "晶片",
    "硬碟", "記憶體", "螢幕", "鍵盤", "滑鼠", "耳機", "相機", "汽車", "車輛", "大樓", "建築",
    "電影", "遊戲", "咖啡", "藥物", "專案", "程式碼", "網站", "網頁", "系統", "軟體", "硬體",
    "工具", "檔案", "裝置", "設備", "機器", "電腦", "手機", "程式", "產品", "文章", "書籍",
    "電池",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PrefixAntecedent {
    Animal,
    Female,
    Male,
    Inanimate,
}

#[inline]
fn max_end_pos(text: &str, patterns: &[&str], best: &mut Option<usize>) {
    for &pat in patterns {
        if let Some(pos) = text.rfind(pat) {
            let end = pos + pat.len();
            if best.map_or(true, |b| end > b) {
                *best = Some(end);
            }
        }
    }
}

/// 由跨句前文右側最近位置掃描顯性實體先行詞，並防止「其他」或「馬路／牛肉麵」誤觸發
#[inline]
fn detect_latest_prefix_antecedent(prefix_text: &str) -> Option<PrefixAntecedent> {
    detect_latest_prefix_antecedent_with_pos(prefix_text).map(|(_, kind)| kind)
}

/// 由跨句前文右側最近位置掃描顯性實體先行詞與結束位元組偏移
pub(crate) fn detect_latest_prefix_antecedent_with_pos(
    prefix_text: &str,
) -> Option<(usize, PrefixAntecedent)> {
    if prefix_text.trim().is_empty() {
        return None;
    }
    let mut animal_pos: Option<usize> = None;
    let mut female_pos: Option<usize> = None;
    let mut male_pos: Option<usize> = None;
    let mut inanimate_pos: Option<usize> = None;

    max_end_pos(prefix_text, ANIMAL_SUBSTR_CUES, &mut animal_pos);
    max_end_pos(prefix_text, &["牠"], &mut animal_pos);

    max_end_pos(prefix_text, FEMALE_GENERAL_CUES, &mut female_pos);
    max_end_pos(prefix_text, FEMALE_SPOUSE_CUES, &mut female_pos);
    max_end_pos(prefix_text, &["她"], &mut female_pos);

    max_end_pos(prefix_text, MALE_CUES, &mut male_pos);

    max_end_pos(prefix_text, CROSS_SENTENCE_INANIMATE_CUES, &mut inanimate_pos);
    max_end_pos(prefix_text, &["它"], &mut inanimate_pos);

    let chars: Vec<(usize, char)> = prefix_text.char_indices().collect();
    for i in 0..chars.len() {
        let (byte_idx, ch) = chars[i];
        // 量詞錨定動物名詞檢出（例如「一隻狗」、「一隻小黑貓」、「那匹馬」），避免「馬路／牛肉麵」誤判
        if matches!(
            ch,
            '一' | '二' | '兩' | '三' | '四' | '五' | '六' | '七' | '八' | '九' | '十' | '這' | '那' | '每'
        ) {
            if let Some(&(_, cls)) = chars.get(i + 1) {
                if matches!(cls, '隻' | '匹' | '頭' | '條') {
                    for k in (i + 2)..chars.len().min(i + 6) {
                        let (k_byte, k_ch) = chars[k];
                        if !('\u{4E00}'..='\u{9FFF}').contains(&k_ch) {
                            break;
                        }
                        let mut tok_buf = [0u8; 4];
                        let tok_str: &str = k_ch.encode_utf8(&mut tok_buf);
                        if ANIMAL_EXACT_TOKENS.contains(&tok_str) {
                            let end = k_byte + k_ch.len_utf8();
                            if animal_pos.map_or(true, |b| end > b) {
                                animal_pos = Some(end);
                            }
                            break;
                        }
                    }
                }
            }
        }
        // 獨立「他」先行詞（排除「其他／吉他／他山之石／他人」等複合構詞誤觸發）
        if ch == '他' {
            let prev_c = i.checked_sub(1).map(|j| chars[j].1);
            let next_c = chars.get(i + 1).map(|&(_, c)| c);
            if !matches!(prev_c, Some('其' | '吉' | '利' | '排' | '無'))
                && !matches!(next_c, Some('山' | '鄉' | '日' | '處' | '國' | '人' | '者'))
            {
                let end = byte_idx + ch.len_utf8();
                if male_pos.map_or(true, |b| end > b) {
                    male_pos = Some(end);
                }
            }
        }
    }

    // 同位置平手優先序：Animal > Female > Inanimate > Male
    let mut best: Option<(usize, u8, PrefixAntecedent)> = None;
    for (pos_opt, prio, kind) in [
        (animal_pos, 4u8, PrefixAntecedent::Animal),
        (female_pos, 3u8, PrefixAntecedent::Female),
        (inanimate_pos, 2u8, PrefixAntecedent::Inanimate),
        (male_pos, 1u8, PrefixAntecedent::Male),
    ] {
        if let Some(pos) = pos_opt {
            if best.map_or(true, |(bp, bpr, _)| pos > bp || (pos == bp && prio > bpr)) {
                best = Some((pos, prio, kind));
            }
        }
    }
    best.map(|(pos, _, k)| (pos, k))
}

#[derive(Debug, Clone, Default)]
struct PrefixDiscourseFrame {
    latest: Option<PrefixAntecedent>,
    clause_pair: Option<(PrefixAntecedent, PrefixAntecedent)>,
    prev_pron_pair: Option<(PrefixAntecedent, PrefixAntecedent)>,
    prev_triple_subj_obj: Option<(PrefixAntecedent, PrefixAntecedent)>,
    matrix_subject: Option<PrefixAntecedent>,
    has_animal_in_prefix: bool,
    has_male_in_prefix: bool,
    has_female_in_prefix: bool,
    has_human_in_prefix: bool,
    has_explicit_female_plural: bool,
    plural_human_is_mixed: bool,
}

#[inline]
fn to_pronoun_kind(ant: PrefixAntecedent) -> PronounKind {
    match ant {
        PrefixAntecedent::Male => PronounKind::He,
        PrefixAntecedent::Female => PronounKind::She,
        PrefixAntecedent::Inanimate => PronounKind::It,
        PrefixAntecedent::Animal => PronounKind::Animal,
    }
}

#[inline]
pub(crate) fn count_surface_third_person_pronouns(surface: &str) -> usize {
    extract_surface_pronouns(surface).len()
}

#[inline]
fn extract_surface_pronouns(surface: &str) -> Vec<(usize, usize, PronounKind, bool)> {
    let mut raw: Vec<(usize, usize, PronounKind, bool)> = Vec::new();
    for (pat, kind, plural) in [
        ("她們", PronounKind::She, true),
        ("她", PronounKind::She, false),
        ("牠們", PronounKind::Animal, true),
        ("牠", PronounKind::Animal, false),
        ("它們", PronounKind::It, true),
        ("它", PronounKind::It, false),
        ("祂們", PronounKind::Deity, true),
        ("祂", PronounKind::Deity, false),
    ] {
        for (pos, _) in surface.match_indices(pat) {
            raw.push((pos, pos + pat.len(), kind, plural));
        }
    }
    let chars: Vec<(usize, char)> = surface.char_indices().collect();
    for i in 0..chars.len() {
        let (byte_idx, ch) = chars[i];
        if ch == '他' {
            let prev_c = i.checked_sub(1).map(|j| chars[j].1);
            let next_c = chars.get(i + 1).map(|&(_, c)| c);
            if !matches!(prev_c, Some('其' | '吉' | '利' | '排' | '無'))
                && !matches!(next_c, Some('山' | '鄉' | '日' | '處' | '國' | '人' | '者'))
            {
                let plural = next_c == Some('們');
                let end = if plural {
                    byte_idx + '他'.len_utf8() + '們'.len_utf8()
                } else {
                    byte_idx + ch.len_utf8()
                };
                raw.push((byte_idx, end, PronounKind::He, plural));
            }
        }
    }
    raw.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.cmp(&a.1)));
    let mut kept: Vec<(usize, usize, PronounKind, bool)> = Vec::new();
    for item in raw {
        if kept.last().is_some_and(|prev| item.0 < prev.1) {
            continue;
        }
        kept.push(item);
    }
    kept
}

fn push_clause_spans(
    clause: &str,
    patterns: &[&str],
    kind: PrefixAntecedent,
    is_noun: bool,
    out: &mut Vec<(usize, usize, PrefixAntecedent, bool)>,
) {
    for &pat in patterns {
        for (pos, _) in clause.match_indices(pat) {
            out.push((pos, pos + pat.len(), kind, is_noun));
        }
    }
}

fn extract_clause_mentions(
    clause: &str,
    include_non_pronouns: bool,
) -> Vec<(usize, PrefixAntecedent, bool)> {
    let mut raw: Vec<(usize, usize, PrefixAntecedent, bool)> = Vec::new();
    push_clause_spans(clause, &["她們", "她"], PrefixAntecedent::Female, false, &mut raw);
    push_clause_spans(clause, &["牠們", "牠"], PrefixAntecedent::Animal, false, &mut raw);
    push_clause_spans(clause, &["它們", "它"], PrefixAntecedent::Inanimate, false, &mut raw);

    let chars: Vec<(usize, char)> = clause.char_indices().collect();
    for i in 0..chars.len() {
        let (byte_idx, ch) = chars[i];
        if ch == '他' {
            let prev_c = i.checked_sub(1).map(|j| chars[j].1);
            let next_c = chars.get(i + 1).map(|&(_, c)| c);
            if !matches!(prev_c, Some('其' | '吉' | '利' | '排' | '無'))
                && !matches!(next_c, Some('山' | '鄉' | '日' | '處' | '國' | '人' | '者'))
            {
                let end = if next_c == Some('們') {
                    byte_idx + '他'.len_utf8() + '們'.len_utf8()
                } else {
                    byte_idx + ch.len_utf8()
                };
                raw.push((byte_idx, end, PrefixAntecedent::Male, false));
            }
        }
        if include_non_pronouns
            && matches!(
                ch,
                '一' | '二' | '兩' | '三' | '四' | '五' | '六' | '七' | '八' | '九' | '十' | '這' | '那' | '每'
            )
        {
            if let Some(&(_, cls)) = chars.get(i + 1) {
                if matches!(cls, '隻' | '匹' | '頭' | '條') {
                    for k in (i + 2)..chars.len().min(i + 14) {
                        let (k_byte, k_ch) = chars[k];
                        if k_ch.is_ascii_alphabetic() || matches!(k_ch, '\u{00C0}'..='\u{024F}') {
                            continue;
                        }
                        if !('\u{4E00}'..='\u{9FFF}').contains(&k_ch) {
                            break;
                        }
                        let mut tok_buf = [0u8; 4];
                        let tok_str: &str = k_ch.encode_utf8(&mut tok_buf);
                        if ANIMAL_EXACT_TOKENS.contains(&tok_str) {
                            raw.push((byte_idx, k_byte + k_ch.len_utf8(), PrefixAntecedent::Animal, true));
                            break;
                        }
                    }
                }
            }
        }
    }

    if include_non_pronouns {
        push_clause_spans(clause, ANIMAL_SUBSTR_CUES, PrefixAntecedent::Animal, true, &mut raw);
        push_clause_spans(clause, FEMALE_GENERAL_CUES, PrefixAntecedent::Female, true, &mut raw);
        push_clause_spans(clause, FEMALE_SPOUSE_CUES, PrefixAntecedent::Female, true, &mut raw);
        push_clause_spans(clause, MALE_CUES, PrefixAntecedent::Male, true, &mut raw);
        push_clause_spans(
            clause,
            CROSS_SENTENCE_INANIMATE_CUES,
            PrefixAntecedent::Inanimate,
            true,
            &mut raw,
        );
    }

    raw.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.cmp(&a.1)));
    let mut kept: Vec<(usize, usize, PrefixAntecedent, bool)> = Vec::new();
    for item in raw {
        if kept.last().is_some_and(|prev| item.0 < prev.1) {
            continue;
        }
        kept.push(item);
    }
    kept.into_iter().map(|(s, _, k, n)| (s, k, n)).collect()
}

fn has_third_person_spouse_holder(prefix_text: &str) -> bool {
    for &cue in FEMALE_SPOUSE_CUES {
        for (pos, _) in prefix_text.match_indices(cue) {
            let left = &prefix_text[..pos];
            let mut rev = left.chars().rev();
            if rev.next() == Some('的') {
                if let Some(holder_ch) = rev.next() {
                    if !matches!(holder_ch, '我' | '你' | '妳' | '咱' | '己') {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// 分析跨句前文之二元主賓結構、緊鄰雙代詞配對與複數主語性別組成
fn analyze_prefix_discourse_frame(prefix_text: &str) -> PrefixDiscourseFrame {
    let mut frame = PrefixDiscourseFrame::default();
    if prefix_text.trim().is_empty() {
        return frame;
    }
    frame.latest = detect_latest_prefix_antecedent(prefix_text);

    // 複數／配偶主語結構優先鎖定當前未結束之句段（最近句末標點之後，若為空則回退至整段前文），
    // 防止上一句已結束之「她們」跨越句號污染下一句新主體（「沈伯洋立委的太太」）。
    let sent_scope = prefix_text
        .rsplit_once(['。', '！', '？', '；', '\n', '\r'])
        .map(|(_, tail)| tail.trim())
        .filter(|tail| !tail.is_empty())
        .unwrap_or(prefix_text);

    let all_mentions = extract_clause_mentions(sent_scope, true);
    frame.has_animal_in_prefix = all_mentions
        .iter()
        .any(|&(_, k, _)| k == PrefixAntecedent::Animal);
    let female_noun_count = all_mentions
        .iter()
        .filter(|&&(_, k, is_noun)| k == PrefixAntecedent::Female && is_noun)
        .count();
    frame.has_explicit_female_plural =
        sent_scope.contains("她們") || female_noun_count >= 2;
    let has_male_in_prefix = all_mentions
        .iter()
        .any(|&(_, k, _)| k == PrefixAntecedent::Male);
    frame.has_male_in_prefix = has_male_in_prefix;
    frame.has_female_in_prefix = all_mentions
        .iter()
        .any(|&(_, k, _)| k == PrefixAntecedent::Female);
    frame.matrix_subject = all_mentions.first().map(|&(_, k, _)| k);
    frame.has_human_in_prefix = has_male_in_prefix
        || female_noun_count > 0
        || sent_scope.contains("個人")
        || contains_any_substr(sent_scope, MIXED_PERSON_CUES)
        || sent_scope.contains("他們")
        || sent_scope.contains("她們");
    frame.plural_human_is_mixed = !frame.has_explicit_female_plural
        && (has_male_in_prefix || has_third_person_spouse_holder(sent_scope));

    let clauses: Vec<&str> = prefix_text
        .split(['，', ',', '。', '！', '？', '；', ';', '\n', '\r'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();

    if let Some(&last_clause) = clauses.last() {
        let prons = extract_clause_mentions(last_clause, false);
        if prons.len() == 3 {
            let p0 = prons[0].1;
            let p1 = prons[1].1;
            let p2 = prons[2].1;
            if p0 != p1 && p0 != p2 && p1 != p2 {
                let other_human = if p1 != PrefixAntecedent::Animal { p1 } else { p2 };
                frame.prev_triple_subj_obj = Some((p0, other_human));
            }
        } else if prons.len() >= 2 {
            let p1 = prons[prons.len() - 2].1;
            let p2 = prons[prons.len() - 1].1;
            if p1 != p2 {
                frame.prev_pron_pair = Some((p1, p2));
            }
        }
    }

    for &clause in clauses.iter().rev().take(3) {
        let prons = extract_clause_mentions(clause, false);
        if prons.len() >= 2 {
            let p1 = prons[prons.len() - 2].1;
            let p2 = prons[prons.len() - 1].1;
            if p1 != p2 {
                frame.clause_pair = Some((p1, p2));
                break;
            }
        }
        let ents = extract_clause_mentions(clause, true);
        if ents.len() >= 2 {
            let last_k = ents[ents.len() - 1].1;
            if let Some(&(_, subj_k, _)) = ents.iter().rev().skip(1).find(|&&(_, k, _)| k != last_k) {
                frame.clause_pair = Some((subj_k, last_k));
                break;
            }
        }
    }

    frame
}

fn contains_any_substr(text: &str, patterns: &[&str]) -> bool {
    patterns.iter().any(|&p| text.contains(p))
}

fn starts_with_any(text: &str, prefixes: &[&str]) -> bool {
    prefixes.iter().any(|&p| text.starts_with(p))
}

/// 計算單一候選詞路徑之雙向代詞／有生性語篇評分（已限幅於 `[-6.0, +6.0]`）
pub fn score_discourse_sentence(nodes: &[LatticeNode]) -> f64 {
    score_discourse_sentence_with_prefix(nodes, "")
}

/// 結合跨句前文先行詞之雙向代詞／有生性語篇評分（已限幅於 `[-6.0, +6.0]`）
pub fn score_discourse_sentence_with_prefix(nodes: &[LatticeNode], prefix_text: &str) -> f64 {
    if nodes.is_empty() {
        return 0.0;
    }
    let frame = if prefix_text.is_empty() {
        PrefixDiscourseFrame::default()
    } else {
        analyze_prefix_discourse_frame(prefix_text)
    };
    let prefix_ant = frame.latest;

    let mut pron_indices: Vec<(usize, PronounKind)> = Vec::new();
    let mut pron_byte_starts: Vec<usize> = Vec::new();
    let mut surface = String::new();
    for (idx, n) in nodes.iter().enumerate() {
        let b_start = surface.len();
        surface.push_str(&n.word);
        if let Some(pk) = classify_pronoun(&n.word) {
            pron_indices.push((idx, pk));
            pron_byte_starts.push(b_start);
        }
    }
    let surface_prons = extract_surface_pronouns(&surface);
    if pron_indices.is_empty() && surface_prons.is_empty() {
        return 0.0;
    }
    let has_deity_ctx = contains_any_substr(&surface, DEITY_CONTEXT_CUES)
        || contains_any_substr(prefix_text, DEITY_CONTEXT_CUES);

    // 標記受 `[代詞 + 的]` 領屬修飾的緊鄰右側詞位置，避免「他的妻子」誤判代詞本身為陰性
    let mut possessed_slots = vec![false; nodes.len()];
    for &(p_idx, _) in &pron_indices {
        if nodes.get(p_idx + 1).is_some_and(|n| n.word == "的") {
            if p_idx + 2 < nodes.len() {
                possessed_slots[p_idx + 2] = true;
            }
            if p_idx + 3 < nodes.len() && nodes[p_idx + 2].word.chars().count() == 1 {
                possessed_slots[p_idx + 3] = true;
            }
        }
    }

    // 預先識別具獨立無生受事標記之「把／將 + 代詞 + 打開／開啟／關閉／放進…」代詞位置
    let mut is_distinct_ba_jiang_inanimate = vec![false; pron_indices.len()];
    for (k, &(p_idx, _)) in pron_indices.iter().enumerate() {
        if p_idx >= 1 && matches!(nodes[p_idx - 1].word.as_str(), "把" | "將") {
            let mut pred_idx = p_idx + 1;
            let mut skipped = 0usize;
            while pred_idx < nodes.len() && skipped < 2 && AUX_ADVERB_SKIP.contains(&nodes[pred_idx].word.as_str()) {
                pred_idx += 1;
                skipped += 1;
            }
            let rw: String = nodes.iter().skip(pred_idx).take(4).map(|n| n.word.as_str()).collect();
            if starts_with_any(&rw, BA_JIANG_INANIMATE_PREDS) {
                is_distinct_ba_jiang_inanimate[k] = true;
            }
        }
    }

    // 彙整全句非領屬一般女性／男性／動物線索（均記下節點索引，防止右側賓語性別反向覆寫主詞，亦防「他馬騎得很好」誤判）
    let mut general_female_indices: Vec<usize> = Vec::new();
    let mut male_cue_indices: Vec<usize> = Vec::new();
    let mut spouse_female_indices: Vec<usize> = Vec::new();
    let mut animal_cue_indices: Vec<usize> = Vec::new();
    for (idx, n) in nodes.iter().enumerate() {
        if possessed_slots[idx] {
            continue;
        }
        let w = n.word.as_str();
        let pair_w = if idx + 1 < nodes.len() && !possessed_slots[idx + 1] {
            Some(format!("{}{}", w, nodes[idx + 1].word))
        } else {
            None
        };
        if contains_any_substr(w, FEMALE_GENERAL_CUES)
            || pair_w.as_deref().is_some_and(|pw| contains_any_substr(pw, FEMALE_GENERAL_CUES))
        {
            general_female_indices.push(idx);
        }
        if contains_any_substr(w, FEMALE_SPOUSE_CUES)
            || pair_w.as_deref().is_some_and(|pw| contains_any_substr(pw, FEMALE_SPOUSE_CUES))
        {
            spouse_female_indices.push(idx);
        }
        if contains_any_substr(w, MALE_CUES)
            || pair_w.as_deref().is_some_and(|pw| contains_any_substr(pw, MALE_CUES))
        {
            male_cue_indices.push(idx);
        }
        if contains_any_substr(w, ANIMAL_SUBSTR_CUES)
            || ANIMAL_EXACT_TOKENS.contains(&w)
            || pair_w.as_deref().is_some_and(|pw| contains_any_substr(pw, ANIMAL_SUBSTR_CUES))
            || (idx > 0
                && (ANIMAL_CLASSIFIERS.contains(&w) || n.word.ends_with('隻'))
                && contains_any_substr(&surface, ANIMAL_SUBSTR_CUES))
        {
            animal_cue_indices.push(idx);
        }
    }

    let mut total_score = 0.0;

    // 1. 同句可共指代詞指代一致性（排除明顯獨立的「把／將 + 它 + 打開」無生受事，並對齊「愛她」等雙字融合路徑）
    let coref_prons: Vec<(usize, PronounKind)> = pron_indices
        .iter()
        .enumerate()
        .filter(|&(k, _)| !is_distinct_ba_jiang_inanimate[k])
        .map(|(_, &p)| p)
        .collect();
    let skipped_ba_jiang_spans: Vec<usize> = pron_indices
        .iter()
        .enumerate()
        .filter(|&(k, _)| is_distinct_ba_jiang_inanimate[k])
        .map(|(k, _)| pron_byte_starts[k])
        .collect();
    let effective_coref_kinds: Vec<PronounKind> = if surface_prons.len() > pron_indices.len() {
        surface_prons
            .iter()
            .filter(|&&(s, _, _, _)| !skipped_ba_jiang_spans.contains(&s))
            .map(|&(_, _, pk, _)| pk)
            .collect()
    } else {
        coref_prons.iter().map(|&(_, k)| k).collect()
    };
    let coref_has_he = effective_coref_kinds.iter().any(|&k| k == PronounKind::He);
    if effective_coref_kinds.len() >= 2 && !contains_any_substr(&surface, MIXED_PERSON_CUES) {
        let first_kind = effective_coref_kinds[0];
        let all_same = effective_coref_kinds.iter().all(|&k| k == first_kind);
        if all_same {
            let bonus = 1.6 * ((effective_coref_kinds.len() - 1).min(2) as f64);
            total_score += bonus;
        } else {
            let any_female_cue =
                !general_female_indices.is_empty() || !spouse_female_indices.is_empty();
            let has_human = effective_coref_kinds
                .iter()
                .any(|&k| matches!(k, PronounKind::He | PronounKind::She));
            let has_non_human = effective_coref_kinds
                .iter()
                .any(|&k| matches!(k, PronounKind::It | PronounKind::Animal));
            if has_human && has_non_human {
                total_score -= 2.2;
            } else if !any_female_cue {
                total_score -= 2.4;
            } else {
                total_score -= 0.9;
            }
        }
    }

    // 1.5. 雙代詞及物 B 原則（Topology I 表層雙模態同態 Δ^C ＋ Centering 角色延續／對偶互換）
    // 即使詞庫將「愛她」預先組合成單一雙字節點，仍於表層切出完整雙代詞配對，防止單代詞分支漏判！
    if surface_prons.len() == 2 {
        let (_s1, e1, k1, is_p1_plural) = surface_prons[0];
        let (s2, e2, k2, is_p2_plural) = surface_prons[1];
        let mid = &surface[e1..s2];
        let mid_chars = mid.chars().count();
        let has_clause_or_subord = mid.chars().any(|c| {
            matches!(
                c,
                '，' | ',' | '。' | '！' | '？' | '；' | ';' | '\n' | '說' | '認' | '以' | '覺' | '知' | '希'
            )
        });
        if !mid.is_empty()
            && mid_chars <= 6
            && !mid.starts_with('的')
            && !surface[e2..].starts_with('的')
            && !has_clause_or_subord
            && contains_any_substr(mid, TRANSITIVE_BINDING_B_VERBS)
        {
            let expected_pair = if is_p1_plural && !is_p2_plural && frame.has_animal_in_prefix {
                let subj = if frame.plural_human_is_mixed || !frame.has_explicit_female_plural {
                    PronounKind::He
                } else {
                    PronounKind::She
                };
                Some((subj, PronounKind::Animal))
            } else if mid.contains('也') {
                frame
                    .prev_pron_pair
                    .map(|(ps, po)| (to_pronoun_kind(po), to_pronoun_kind(ps)))
            } else {
                frame
                    .clause_pair
                    .map(|(cs, co)| (to_pronoun_kind(cs), to_pronoun_kind(co)))
            };

            if let Some((exp1, exp2)) = expected_pair {
                let pair_score: f64 = match (k1 == exp1, k2 == exp2) {
                    (true, true) => 6.0,
                    (false, false) => -6.0,
                    _ => {
                        if k1 == k2 {
                            -4.5
                        } else {
                            -2.5
                        }
                    }
                };
                return pair_score.clamp(-DISCOURSE_DELTA_CAP, DISCOURSE_DELTA_CAP);
            } else if !is_p1_plural
                && !is_p2_plural
                && k1 == k2
                && (k1 == PronounKind::Animal || frame.has_animal_in_prefix)
            {
                return -4.5;
            }
        }
    } else if surface_prons.len() == 3 {
        let (_s1, e1, k1, pl1) = surface_prons[0];
        let (s2, e2, k2, pl2) = surface_prons[1];
        let (s3, e3, k3, pl3) = surface_prons[2];
        let mid12 = &surface[e1..s2];
        let mid23 = &surface[e2..s3];
        let has_clause_or_subord = mid12.chars().any(|c| {
            matches!(
                c,
                '，' | ',' | '。' | '！' | '？' | '；' | ';' | '\n' | '說' | '認' | '以' | '覺' | '知' | '希'
            )
        });
        if !pl1
            && !pl2
            && !pl3
            && !mid12.is_empty()
            && mid12.chars().count() <= 6
            && !mid12.starts_with('的')
            && !surface[e3..].starts_with('的')
            && !has_clause_or_subord
            && contains_any_substr(mid12, TRANSITIVE_BINDING_B_VERBS)
            && matches!(mid23, "和" | "與" | "跟" | "及")
        {
            let has_3_entities = frame.has_male_in_prefix
                && frame.has_female_in_prefix
                && frame.has_animal_in_prefix;
            let all_distinct = k1 != k2 && k1 != k3 && k2 != k3;
            let covers_3 = all_distinct
                && [k1, k2, k3].contains(&PronounKind::He)
                && [k1, k2, k3].contains(&PronounKind::She)
                && [k1, k2, k3].contains(&PronounKind::Animal);
            if has_3_entities {
                let exp1 = if mid12.contains('也') {
                    frame
                        .prev_triple_subj_obj
                        .map(|(_, other_h)| to_pronoun_kind(other_h))
                } else {
                    frame
                        .matrix_subject
                        .filter(|m| matches!(m, PrefixAntecedent::Male | PrefixAntecedent::Female))
                        .map(to_pronoun_kind)
                };
                let score: f64 = if covers_3 {
                    if exp1 == Some(k1) {
                        if k3 == PronounKind::Animal {
                            6.0
                        } else {
                            4.0
                        }
                    } else if exp1.is_some() {
                        -1.5
                    } else {
                        4.5
                    }
                } else if k1 == k2 && k2 == k3 {
                    -6.0
                } else {
                    -5.5
                };
                return score.clamp(-DISCOURSE_DELTA_CAP, DISCOURSE_DELTA_CAP);
            } else if k2 == k3 {
                return -4.5;
            }
        }
    }

    // 2. 逐一代詞評估雙向局部與句法環境
    for &(p_idx, p_kind) in &pron_indices {
        let mut right_ctx = String::new();
        for n in nodes.iter().skip(p_idx + 1).take(7) {
            if classify_pronoun(&n.word).is_some() {
                break;
            }
            right_ctx.push_str(&n.word);
        }

        // 僅掃描代詞左側 [0..p_idx] 作為先行詞上下文，避免右側賓語名詞反向誤導主詞
        let left_full: String = nodes[..p_idx].iter().map(|n| n.word.as_str()).collect();
        let left_start = p_idx.saturating_sub(6);
        let left_ctx: String = nodes[left_start..p_idx].iter().map(|n| n.word.as_str()).collect();

        let is_de_poss = nodes.get(p_idx + 1).is_some_and(|n| n.word == "的");
        let after_de: String = if is_de_poss {
            nodes
                .iter()
                .skip(p_idx + 2)
                .take(4)
                .map(|n| n.word.as_str())
                .collect()
        } else {
            String::new()
        };

        // 跳過緊鄰代詞後的副詞／助動詞以對齊核心謂語
        let mut pred_idx = p_idx + 1;
        let mut skipped = 0usize;
        while pred_idx < nodes.len() && skipped < 2 && AUX_ADVERB_SKIP.contains(&nodes[pred_idx].word.as_str()) {
            pred_idx += 1;
            skipped += 1;
        }
        let pred_window: String = nodes
            .iter()
            .skip(pred_idx)
            .take(5)
            .map(|n| n.word.as_str())
            .collect();
        let starts_copula = nodes
            .get(pred_idx)
            .is_some_and(|n| COPULA_WORDS.contains(&n.word.as_str()))
            || (pred_idx + 1 < nodes.len()
                && COPULA_WORDS.contains(&format!("{}{}", nodes[pred_idx].word, nodes[pred_idx + 1].word).as_str()));
        let copula_window: String = if starts_copula {
            nodes
                .iter()
                .skip(pred_idx)
                .take(10)
                .map(|n| n.word.as_str())
                .collect()
        } else {
            String::new()
        };

        let copula_human_np = starts_copula && contains_any_substr(&copula_window, HUMAN_ROLE_CUES);
        let copula_inanimate_np = starts_copula
            && !copula_human_np
            && contains_any_substr(&copula_window, INANIMATE_COMPLEMENT_NOUNS);

        // 性別名詞不對稱防護：僅當女性／男性／配偶名詞位於 p_idx 左側或為 p_idx 直接繫詞表語時才計入主體性別，
        // 避免右側賓語「小女孩／男孩」反向覆寫主詞代詞
        let has_general_female_for_p = general_female_indices.iter().any(|&g_idx| g_idx < p_idx)
            || (starts_copula && contains_any_substr(&copula_window, FEMALE_GENERAL_CUES));
        let has_spouse_female_for_p = spouse_female_indices.iter().any(|&s_idx| s_idx < p_idx)
            || (starts_copula && contains_any_substr(&copula_window, FEMALE_SPOUSE_CUES));
        let has_female = has_general_female_for_p || has_spouse_female_for_p;
        let has_male = male_cue_indices.iter().any(|&m_idx| m_idx < p_idx)
            || (starts_copula && contains_any_substr(&copula_window, MALE_CUES));

        // 檢視緊鄰代詞左側之及物／處置／稱謂動詞
        let left1 = if p_idx >= 1 { nodes[p_idx - 1].word.as_str() } else { "" };
        let left2 = if p_idx >= 2 {
            format!("{}{}", nodes[p_idx - 2].word, left1)
        } else {
            String::new()
        };
        let is_unambiguous_call_it = left1 == "叫" && left_ctx.contains("不再叫");
        let is_ba_jiang_inanimate = matches!(left1, "把" | "將") && starts_with_any(&pred_window, BA_JIANG_INANIMATE_PREDS);
        let obj_of_inanimate_verb = !left_ctx.contains("火葬場")
            && (INANIMATE_OBJ_VERBS.contains(&left1)
                || INANIMATE_OBJ_VERBS.contains(&left2.as_str())
                || (p_idx >= 2
                    && nodes[p_idx - 1].word == "起"
                    && nodes[p_idx - 2].word == "回憶")
                || (left1 == "與" && right_ctx.contains("無關")));

        // (A) 動物指代：僅當動物先行詞位於代詞左側或為直接繫詞／動物量詞補語時觸發（防止「他馬騎得很好」主賓混淆）；
        // 若該動物名詞係由較早人類主詞以伴隨動詞（「帶著／牽著／抱著…」）引介之從屬賓語（含歐漢混打切開之同一未完子句 `open_clause_prefix`），
        // 且無言語／心理補語切換，則於人類愛戀修飾、非寵物領屬或人類移動後續視角中讓位予人類主詞（「看見她心愛的少年Amad」）。
        let prefix_trimmed = prefix_text.trim_end();
        let open_clause_prefix = if prefix_trimmed.is_empty()
            || prefix_trimmed.ends_with(['，', ',', '。', '！', '？', '；', ';', '：', ':', '\n', '\r'])
        {
            ""
        } else {
            prefix_trimmed
                .rsplit_once(['，', ',', '。', '！', '？', '；', ';', '：', ':', '\n', '\r'])
                .map_or(prefix_trimmed, |(_, tail)| tail)
        };
        let earliest_human_end_in_open_prefix: Option<usize> = if open_clause_prefix.is_empty() {
            None
        } else {
            FEMALE_GENERAL_CUES
                .iter()
                .chain(FEMALE_SPOUSE_CUES.iter())
                .chain(MALE_CUES.iter())
                .filter_map(|&cue| open_clause_prefix.find(cue).map(|pos| (pos, pos + cue.len())))
                .min_by_key(|&(pos, _)| pos)
                .map(|(_, end)| end)
        };
        let earliest_human_before_p = general_female_indices
            .iter()
            .chain(spouse_female_indices.iter())
            .chain(male_cue_indices.iter())
            .copied()
            .filter(|&h_idx| h_idx < p_idx)
            .min();
        let has_animal_for_p = animal_cue_indices.iter().any(|&a_idx| {
            if a_idx >= p_idx {
                return false;
            }
            let h_to_a: Option<String> = if let Some(h_idx) = earliest_human_before_p {
                if h_idx < a_idx {
                    Some(
                        nodes[h_idx + 1..a_idx]
                            .iter()
                            .map(|n| n.word.as_str())
                            .collect(),
                    )
                } else {
                    None
                }
            } else if let Some(h_end) = earliest_human_end_in_open_prefix {
                let mut s = String::from(&open_clause_prefix[h_end..]);
                for n in &nodes[..a_idx] {
                    s.push_str(&n.word);
                }
                Some(s)
            } else {
                None
            };
            if let Some(h_to_a) = h_to_a {
                let a_to_p: String = nodes[a_idx + 1..p_idx]
                    .iter()
                    .map(|n| n.word.as_str())
                    .collect();
                let no_speech_switch = !contains_any_substr(&a_to_p, SPEECH_COMPLEMENT_CUES);
                let human_affection = starts_with_any(&pred_window, HUMAN_AFFECTION_MODIFIERS);
                let affection_human_target = human_affection
                    && (contains_any_substr(&pred_window, MALE_CUES)
                        || contains_any_substr(&pred_window, FEMALE_GENERAL_CUES)
                        || contains_any_substr(&pred_window, FEMALE_SPOUSE_CUES)
                        || contains_any_substr(&pred_window, HUMAN_ROLE_CUES));
                let comitative_pet =
                    contains_any_substr(&h_to_a, COMITATIVE_PET_VERBS) && no_speech_switch;
                if comitative_pet {
                    let human_poss = is_de_poss
                        && !contains_any_substr(&after_de, ANIMAL_SUBSTR_CUES)
                        && !contains_any_substr(&after_de, PET_ATTR_AFTER_DE);
                    let human_matrix_motion = !DIRECT_PET_OBJ_VERBS.contains(&left1)
                        && !starts_with_any(&pred_window, PET_SMALL_CLAUSE_PREDS)
                        && contains_any_substr(
                            &a_to_p,
                            &["走", "跑", "來", "去", "出", "進", "回", "到", "找", "見"],
                        );
                    if human_affection || human_poss || human_matrix_motion {
                        return false;
                    }
                }
                if no_speech_switch && affection_human_target {
                    return false;
                }
            }
            true
        }) || (starts_copula
            && (contains_any_substr(&copula_window, ANIMAL_SUBSTR_CUES)
                || ANIMAL_EXACT_TOKENS.iter().any(|&tok| copula_window.contains(tok))));
        if has_animal_for_p && !copula_human_np {
            let is_plural_pron = nodes[p_idx].word.ends_with('們')
                || nodes.get(p_idx + 1).is_some_and(|n| n.word == "們");
            if is_plural_pron
                && frame.has_human_in_prefix
                && !contains_any_substr(&left_full, PLURAL_ANIMAL_QUANTIFIERS)
            {
                if frame.has_explicit_female_plural && !frame.plural_human_is_mixed {
                    match p_kind {
                        PronounKind::She => total_score += 2.5,
                        PronounKind::Animal => total_score -= 2.0,
                        PronounKind::He => total_score -= 1.0,
                        _ => {}
                    }
                } else {
                    match p_kind {
                        PronounKind::He => total_score += 2.5,
                        PronounKind::Animal => total_score -= 2.0,
                        PronounKind::She => total_score -= 1.0,
                        _ => {}
                    }
                }
                continue;
            }
            match p_kind {
                PronounKind::Animal => total_score += 2.2,
                PronounKind::It | PronounKind::He | PronounKind::She => total_score -= 0.7,
                PronounKind::Deity if !has_deity_ctx => total_score -= 0.7,
                PronounKind::Deity => {}
            }
            continue;
        }

        // (B) 陰性女性線索（含配偶詞位於代詞右側時對男性主詞之反向防護）
        let has_right_spouse_only = !has_female
            && !has_male
            && spouse_female_indices.iter().any(|&s_idx| s_idx > p_idx);
        if has_female && !has_male {
            match p_kind {
                PronounKind::She => total_score += 2.0,
                PronounKind::He => total_score -= 0.8,
                PronounKind::It | PronounKind::Animal => total_score -= 1.0,
                PronounKind::Deity if !has_deity_ctx => total_score -= 1.0,
                PronounKind::Deity => {}
            }
        } else if has_male && !has_female {
            match p_kind {
                PronounKind::He => total_score += 1.4,
                PronounKind::She => total_score -= 1.0,
                PronounKind::It | PronounKind::Animal => total_score -= 0.8,
                PronounKind::Deity if !has_deity_ctx => total_score -= 0.8,
                PronounKind::Deity => {}
            }
        } else if has_right_spouse_only {
            match p_kind {
                PronounKind::He => total_score += 1.6,
                PronounKind::She => total_score -= 1.2,
                _ => {}
            }
        }

        // (C) 有生人稱 vs 無生事物局部／左側證據整合
        let mut it_evidence = 0.0f64;
        let mut human_evidence = 0.0f64;

        if is_de_poss && contains_any_substr(&after_de, INANIMATE_ATTR_AFTER_DE) {
            it_evidence += 2.2;
        }
        if is_de_poss && contains_any_substr(&after_de, HUMAN_ATTR_AFTER_DE) {
            human_evidence += 2.0;
        }
        if copula_inanimate_np {
            it_evidence += 2.2;
        }
        if copula_human_np {
            human_evidence += 2.4;
        }
        if is_unambiguous_call_it && !has_female {
            it_evidence += 2.0;
        }
        if is_ba_jiang_inanimate {
            it_evidence += 2.2;
        }
        if obj_of_inanimate_verb
            && !has_female
            && !has_male
            && !contains_any_substr(&pred_window, HUMAN_PREDICATE_CUES)
        {
            it_evidence += 1.8;
        }
        if !is_de_poss && contains_any_substr(&pred_window, INANIMATE_PREDICATE_CUES) {
            it_evidence += 1.6;
        }
        if !is_de_poss && contains_any_substr(&pred_window, HUMAN_PREDICATE_CUES) {
            human_evidence += 2.0;
        }
        if contains_any_substr(&left_full, HUMAN_MORTALITY_ANTECEDENTS)
            && contains_any_substr(&pred_window, BURIAL_DISPOSAL_PREDS)
        {
            human_evidence += 2.0;
        }
        let has_left_inanimate_antecedent = contains_any_substr(&left_full, INANIMATE_ANTECEDENTS);
        let is_animate_pred = !is_de_poss
            && (contains_any_substr(&right_ctx, ANIMATE_PREDICATE_CUES)
                || contains_any_substr(&pred_window, ANIMATE_PREDICATE_CUES));
        if has_left_inanimate_antecedent
            && human_evidence < 0.5
            && !copula_human_np
            && !has_female
            && !has_male
        {
            it_evidence += 1.4;
        }

        let strict_human_pred =
            !is_de_poss && contains_any_substr(&pred_window, HUMAN_EXCLUSIVE_PREDICATE_CUES);
        let strict_human_poss =
            is_de_poss && contains_any_substr(&after_de, HUMAN_EXCLUSIVE_ATTR_AFTER_DE);

        // 若本句無顯性局部先行詞且有跨句先行詞，補上溫和跨句有生性／性別先驗（不蓋過局部人類、有生或無生謂語）
        if let Some(p_ant) = prefix_ant {
            if !has_animal_for_p && !has_female && !has_male {
                match p_ant {
                    PrefixAntecedent::Animal => {
                        let is_plural_pron = nodes[p_idx].word.ends_with('們')
                            || nodes.get(p_idx + 1).is_some_and(|n| n.word == "們");
                        if is_plural_pron && frame.has_human_in_prefix {
                            if frame.has_explicit_female_plural && !frame.plural_human_is_mixed {
                                match p_kind {
                                    PronounKind::She => total_score += 2.5,
                                    PronounKind::Animal => total_score -= 2.0,
                                    PronounKind::He => total_score -= 1.0,
                                    _ => {}
                                }
                            } else {
                                match p_kind {
                                    PronounKind::He => total_score += 2.5,
                                    PronounKind::Animal => total_score -= 2.0,
                                    PronounKind::She => total_score -= 1.0,
                                    _ => {}
                                }
                            }
                            continue;
                        }
                        if !copula_human_np
                            && !strict_human_pred
                            && !strict_human_poss
                            && it_evidence < 0.5
                        {
                            match p_kind {
                                PronounKind::Animal => total_score += 5.0,
                                PronounKind::It | PronounKind::He | PronounKind::She => {
                                    total_score -= 2.5;
                                }
                                PronounKind::Deity if !has_deity_ctx => total_score -= 2.5,
                                PronounKind::Deity => {}
                            }
                            continue;
                        }
                    }
                    PrefixAntecedent::Female => {
                        if !copula_inanimate_np && it_evidence < 0.5 {
                            match p_kind {
                                PronounKind::She => total_score += 3.5,
                                PronounKind::He => total_score -= 1.5,
                                PronounKind::It | PronounKind::Animal => total_score -= 1.0,
                                PronounKind::Deity if !has_deity_ctx => total_score -= 1.0,
                                PronounKind::Deity => {}
                            }
                        }
                    }
                    PrefixAntecedent::Male => {
                        if !copula_inanimate_np && it_evidence < 0.5 {
                            match p_kind {
                                PronounKind::He => total_score += 1.4,
                                PronounKind::She => total_score -= 1.0,
                                PronounKind::It | PronounKind::Animal => total_score -= 0.8,
                                PronounKind::Deity if !has_deity_ctx => total_score -= 0.8,
                                PronounKind::Deity => {}
                            }
                        }
                    }
                    PrefixAntecedent::Inanimate => {
                        let is_human_interpersonal_obj = matches!(
                            left1,
                            "理" | "問" | "告訴" | "勸" | "幫" | "幫助" | "陪" | "陪伴" | "騙"
                                | "罵" | "恨" | "疼"
                        );
                        if !copula_human_np
                            && human_evidence < 0.5
                            && !has_left_inanimate_antecedent
                            && !is_animate_pred
                            && !is_de_poss
                            && !is_human_interpersonal_obj
                        {
                            it_evidence += 2.0;
                        }
                    }
                }
            }
        }

        if it_evidence > human_evidence + 0.5 {
            let delta = (it_evidence - human_evidence).min(2.6);
            match p_kind {
                PronounKind::It => total_score += delta,
                PronounKind::He | PronounKind::She | PronounKind::Animal | PronounKind::Deity => {
                    total_score -= delta * 0.4
                }
            }
        } else if human_evidence > it_evidence + 0.5 {
            let delta = (human_evidence - it_evidence).min(2.6);
            let explicit_female_ctx =
                has_female || (!has_male && prefix_ant == Some(PrefixAntecedent::Female));
            match p_kind {
                PronounKind::He => total_score += delta,
                PronounKind::She if explicit_female_ctx => total_score += delta,
                PronounKind::She if !has_male && !coref_has_he => total_score += delta * 0.5,
                PronounKind::Deity if has_deity_ctx => total_score += delta,
                PronounKind::It | PronounKind::Animal | PronounKind::Deity => {
                    total_score -= delta * 0.45
                }
                _ => {}
            }
        }
    }

    // 2.5. Topology I 雙模態同態補償：若節點內融合了第三人稱代詞（如「愛她」未經 Section 1.5 早退），
    // 比照獨立代詞節點套用跨句先行詞兼容分數，防止預拼雙字詞獲得不對稱豁免
    if surface_prons.len() > pron_indices.len() {
        for (f_idx, n) in nodes.iter().enumerate() {
            if classify_pronoun(&n.word).is_some() {
                continue;
            }
            let inner = extract_surface_pronouns(&n.word);
            if inner.is_empty() {
                continue;
            }
            let has_animal_for_f = animal_cue_indices.iter().any(|&a_idx| a_idx < f_idx);
            let has_female_for_f = general_female_indices.iter().any(|&g_idx| g_idx < f_idx)
                || spouse_female_indices.iter().any(|&s_idx| s_idx < f_idx);
            let has_male_for_f = male_cue_indices.iter().any(|&m_idx| m_idx < f_idx);
            if let Some(p_ant) = prefix_ant {
                if !has_animal_for_f && !has_female_for_f && !has_male_for_f {
                    for &(_, _, fk, is_pl) in &inner {
                        match p_ant {
                            PrefixAntecedent::Animal => {
                                if is_pl && frame.has_human_in_prefix {
                                    if frame.has_explicit_female_plural && !frame.plural_human_is_mixed {
                                        match fk {
                                            PronounKind::She => total_score += 2.5,
                                            PronounKind::Animal => total_score -= 2.0,
                                            PronounKind::He => total_score -= 1.0,
                                            _ => {}
                                        }
                                    } else {
                                        match fk {
                                            PronounKind::He => total_score += 2.5,
                                            PronounKind::Animal => total_score -= 2.0,
                                            PronounKind::She => total_score -= 1.0,
                                            _ => {}
                                        }
                                    }
                                } else {
                                    match fk {
                                        PronounKind::Animal => total_score += 5.0,
                                        PronounKind::It | PronounKind::He | PronounKind::She => {
                                            total_score -= 2.5;
                                        }
                                        PronounKind::Deity if !has_deity_ctx => total_score -= 2.5,
                                        PronounKind::Deity => {}
                                    }
                                }
                            }
                            PrefixAntecedent::Female => match fk {
                                PronounKind::She => total_score += 3.5,
                                PronounKind::He => total_score -= 1.5,
                                PronounKind::It | PronounKind::Animal => total_score -= 1.0,
                                PronounKind::Deity if !has_deity_ctx => total_score -= 1.0,
                                PronounKind::Deity => {}
                            },
                            PrefixAntecedent::Male => match fk {
                                PronounKind::He => total_score += 1.4,
                                PronounKind::She => total_score -= 1.0,
                                PronounKind::It | PronounKind::Animal => total_score -= 0.8,
                                PronounKind::Deity if !has_deity_ctx => total_score -= 0.8,
                                PronounKind::Deity => {}
                            },
                            PrefixAntecedent::Inanimate => {}
                        }
                    }
                }
            }
        }
    }

    total_score.clamp(-DISCOURSE_DELTA_CAP, DISCOURSE_DELTA_CAP)
}

/// 自 Backward-A* Top-N 候選中以雙向語篇評分重排序並回傳勝出路徑與分數
pub fn rerank_nbest(candidates: Vec<(Vec<LatticeNode>, f64)>) -> (Vec<LatticeNode>, f64) {
    rerank_nbest_with_prefix(candidates, "")
}

/// 結合跨句前文線索自 Backward-A* Top-N 候選中執行雙向語篇重排序
pub fn rerank_nbest_with_prefix(
    candidates: Vec<(Vec<LatticeNode>, f64)>,
    prefix_text: &str,
) -> (Vec<LatticeNode>, f64) {
    let Some(first) = candidates.first() else {
        return (Vec::new(), 0.0);
    };
    let top1_score = first.1;
    let mut best_idx = 0usize;
    let mut best_combined = f64::NEG_INFINITY;

    for (idx, (nodes, base_score)) in candidates.iter().enumerate() {
        if top1_score - *base_score > RERANK_SCORE_MARGIN {
            continue;
        }
        let delta = score_discourse_sentence_with_prefix(nodes, prefix_text);
        let combined = *base_score + delta;
        if combined > best_combined {
            best_combined = combined;
            best_idx = idx;
        }
    }

    for (idx, (nodes, base_score)) in candidates.into_iter().enumerate() {
        if idx == best_idx {
            let adjusted = base_score + score_discourse_sentence_with_prefix(&nodes, prefix_text);
            return (nodes, adjusted);
        }
    }
    (Vec::new(), 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(words: &[&str]) -> Vec<LatticeNode> {
        let mut pos = 0usize;
        words
            .iter()
            .map(|&w| {
                let len = w.chars().count().max(1);
                let n = LatticeNode::new(pos, pos + len, w, 500, "");
                pos += len;
                n
            })
            .collect()
    }

    #[test]
    fn test_discourse_reranker_intra_sentence_coreference_and_human_mortality() {
        let good = mk(&["我們", "以為", "他", "死了", "把", "他", "送進", "火葬場", "燒了", "或", "把", "他", "埋了"]);
        let mid = mk(&["我們", "以為", "她", "死了", "把", "他", "送進", "火葬場", "燒了", "或", "把", "他", "埋了"]);
        let bad = mk(&["我們", "以為", "她", "死了", "把", "它", "送進", "火葬場", "燒了", "或", "把", "它", "埋了"]);
        let s_good = score_discourse_sentence(&good);
        let s_mid = score_discourse_sentence(&mid);
        let s_bad = score_discourse_sentence(&bad);
        assert!(
            s_good > s_mid + 2.0 && s_good > s_bad + 2.0,
            "expected homogeneous human coreference > mixed ({} vs mid={}, bad={})",
            s_good,
            s_mid,
            s_bad
        );
    }

    #[test]
    fn test_discourse_reranker_inanimate_vs_human_possessor_protection() {
        let pos_human = mk(&["他", "的", "新", "作品"]);
        let pos_wrong = mk(&["它", "的", "新", "作品"]);
        assert!(
            score_discourse_sentence(&pos_human) > score_discourse_sentence(&pos_wrong),
            "human possessor 他的新作品 must outscore 它的新作品"
        );

        let advantage_he = mk(&["他", "的", "優點", "比", "你們", "多"]);
        let advantage_it = mk(&["它", "的", "優點", "比", "你們", "多"]);
        assert!(
            score_discourse_sentence(&advantage_he) > score_discourse_sentence(&advantage_it),
            "它的優點 must NOT override 他的優點"
        );

        let test_human = mk(&["他", "在", "測試", "新", "功能"]);
        let test_it = mk(&["它", "在", "測試", "新", "功能"]);
        assert!(score_discourse_sentence(&test_human) > score_discourse_sentence(&test_it));

        let it_def = mk(&["它", "的", "意思", "是指", "核心"]);
        let he_def = mk(&["他", "的", "意思", "是指", "核心"]);
        assert!(score_discourse_sentence(&it_def) > score_discourse_sentence(&he_def));
    }

    #[test]
    fn test_discourse_reranker_spouse_asymmetry_and_left_antecedent_protection() {
        // 1. 右側賓語含「妻子」不得將主詞「他」誤改為「她」
        let spouse_obj_he = mk(&["他", "必須", "擔負起", "養育", "妻子", "前夫", "子女", "的", "責任"]);
        let spouse_obj_she = mk(&["她", "必須", "擔負起", "養育", "妻子", "前夫", "子女", "的", "責任"]);
        assert!(
            score_discourse_sentence(&spouse_obj_he) >= score_discourse_sentence(&spouse_obj_she),
            "right spouse object must NOT prefer 她 over 他"
        );

        // 2. 右側受事「神經細胞」不得將「他們」誤改為「它們」
        let neuro_he = mk(&["他們", "都", "仍", "能", "適切", "地", "控制著", "他們", "的", "神經細胞"]);
        let neuro_it = mk(&["它們", "都", "仍", "能", "適切", "地", "控制著", "它們", "的", "神經細胞"]);
        assert!(
            score_discourse_sentence(&neuro_he) >= score_discourse_sentence(&neuro_it),
            "right-side inanimate noun must NOT override 他們"
        );

        // 3. 「人類將它解釋為表現慈悲」與「也就是說它必須有適當的意義」應偏好「它」
        let explain_it = mk(&["人類", "將", "它", "解釋", "為", "表現", "慈悲"]);
        let explain_he = mk(&["人類", "將", "他", "解釋", "為", "表現", "慈悲"]);
        assert!(score_discourse_sentence(&explain_it) > score_discourse_sentence(&explain_he));

        let yjs_it = mk(&["也就是", "說", "它", "必須", "有", "適當", "的", "意義"]);
        let yjs_he = mk(&["也就是", "說", "他", "必須", "有", "適當", "的", "意義"]);
        assert!(score_discourse_sentence(&yjs_it) >= score_discourse_sentence(&yjs_he));

        // 4. 「告訴他...可以把他/它打開」雙指代不同對象豁免
        let open_good = mk(&["並", "告訴", "他", "可以", "把", "它", "打開"]);
        let open_bad = mk(&["並", "告訴", "他", "可以", "把", "他", "打開"]);
        assert!(score_discourse_sentence(&open_good) > score_discourse_sentence(&open_bad));
    }

    #[test]
    fn test_discourse_reranker_female_and_animal_cues() {
        let she_sent = mk(&["妻子", "告訴", "她", "這件事"]);
        let he_sent = mk(&["妻子", "告訴", "他", "這件事"]);
        assert!(score_discourse_sentence(&she_sent) > score_discourse_sentence(&he_sent));

        let animal_ta = mk(&["那隻", "小貓", "走過來", "牠", "很高興"]);
        let animal_he = mk(&["那隻", "小貓", "走過來", "他", "很高興"]);
        assert!(score_discourse_sentence(&animal_ta) > score_discourse_sentence(&animal_he));
    }

    #[test]
    fn test_rerank_respects_margin_and_clamp() {
        let low = mk(&["妻子", "告訴", "她", "這件事"]);
        let high = mk(&["妻子", "告訴", "他", "這件事"]);
        assert!(score_discourse_sentence(&low).abs() <= DISCOURSE_DELTA_CAP);
        let (winner, _) = rerank_nbest(vec![(high.clone(), 0.0), (low.clone(), -15.0)]);
        let w_str: String = winner.iter().map(|n| n.word.as_str()).collect();
        assert_eq!(w_str, "妻子告訴他這件事");
    }

    #[test]
    fn test_cross_sentence_entity_tracking_and_false_positive_guards() {
        // 1. 跨句無生技術載體（「伺服器」 -> 「它」）
        let it_srv = mk(&["它", "現在", "依然", "十分", "可靠"]);
        let he_srv = mk(&["他", "現在", "依然", "十分", "可靠"]);
        assert!(
            score_discourse_sentence_with_prefix(&it_srv, "這台新買的伺服器效能非常穩定。")
                > score_discourse_sentence_with_prefix(&he_srv, "這台新買的伺服器效能非常穩定。"),
            "cross-sentence 伺服器 must favor 它 over 他"
        );

        // 2. 跨句陰性稱謂（「妹妹」 -> 「她」）
        let she_sis = mk(&["她", "帶了", "很多", "伴手禮"]);
        let he_sis = mk(&["他", "帶了", "很多", "伴手禮"]);
        assert!(
            score_discourse_sentence_with_prefix(&she_sis, "我妹妹剛從日本回來。")
                > score_discourse_sentence_with_prefix(&he_sis, "我妹妹剛從日本回來。"),
            "cross-sentence 妹妹 must favor 她 over 他"
        );

        // 3. 跨句動物（「小花貓」 -> 「牠」）
        let anim_cat = mk(&["牠", "每天", "都", "在", "陽台", "曬太陽"]);
        let he_cat = mk(&["他", "每天", "都", "在", "陽台", "曬太陽"]);
        assert!(
            score_discourse_sentence_with_prefix(&anim_cat, "鄰居養了一隻小花貓。")
                > score_discourse_sentence_with_prefix(&he_cat, "鄰居養了一隻小花貓。"),
            "cross-sentence 小花貓 must favor 牠 over 他"
        );

        // 4. 防誤判防護：「其他伺服器」不得將「他」視為男性；「馬路／牛肉麵」不得觸發動物
        assert!(
            score_discourse_sentence_with_prefix(&it_srv, "其他伺服器的效能很穩。")
                > score_discourse_sentence_with_prefix(&he_srv, "其他伺服器的效能很穩。"),
            "其他 must NOT register as Male antecedent"
        );
        assert_eq!(
            detect_latest_prefix_antecedent("我走過馬路去買牛肉麵。"),
            None,
            "馬路／牛肉麵 must NOT falsely trigger Animal"
        );

        // 5. 局部人類認知／言語謂語優先權：「她說這支手機很好用」不被前句「手機」反向覆寫
        let she_local = mk(&["她", "說", "這支", "手機", "很好用"]);
        let it_local = mk(&["它", "說", "這支", "手機", "很好用"]);
        assert!(
            score_discourse_sentence_with_prefix(&she_local, "姊姊買了一台新手機。")
                > score_discourse_sentence_with_prefix(&it_local, "姊姊買了一台新手機。"),
            "local human speech predicate 說 must still beat cross-sentence inanimate antecedent"
        );

        // 6. 話題轉移近鄰優先（「妹妹」 -> 「伺服器」 -> 以最新「伺服器」為主）
        let it_shift = mk(&["它", "運作", "非常", "穩定"]);
        let she_shift = mk(&["她", "運作", "非常", "穩定"]);
        assert!(
            score_discourse_sentence_with_prefix(
                &it_shift,
                "我妹妹剛從日本回來。她買了一台新伺服器。",
            ) > score_discourse_sentence_with_prefix(
                &she_shift,
                "我妹妹剛從日本回來。她買了一台新伺服器。",
            ),
            "most recent antecedent (伺服器) must win on topic shift"
        );

        // 7. 有生謂語防護：「還在睡」（即使拆為「還」「在」「睡」單字節點）不得被前句無生事物翻為「它還在睡」，動物前提仍保留「牠還在睡」
        let he_sleep = mk(&["他", "還", "在", "睡"]);
        let it_sleep = mk(&["它", "還", "在", "睡"]);
        let anim_sleep = mk(&["牠", "還", "在", "睡"]);
        assert!(
            score_discourse_sentence_with_prefix(&he_sleep, "這台新買的伺服器效能非常穩定。")
                >= score_discourse_sentence_with_prefix(&it_sleep, "這台新買的伺服器效能非常穩定。"),
            "animate predicate 在睡 must NOT be flipped to 它 by preceding inanimate noun"
        );
        assert!(
            score_discourse_sentence_with_prefix(&anim_sleep, "鄰居養了一隻小花貓。")
                > score_discourse_sentence_with_prefix(&he_sleep, "鄰居養了一隻小花貓。"),
            "animal antecedent 小花貓 must still favor 牠還在睡 over 他還在睡"
        );

        // 8. 領屬雙向防護：「他的反應很快」不被前句設備或抽象詞彙翻為「它的反應很快」
        let he_react = mk(&["他", "的", "反應", "很快"]);
        let it_react = mk(&["它", "的", "反應", "很快"]);
        for pref in ["這台新買的伺服器效能非常穩定。", "而不需要建立一堆假詞彙。"] {
            assert!(
                score_discourse_sentence_with_prefix(&he_react, pref)
                    >= score_discourse_sentence_with_prefix(&it_react, pref),
                "possessive 他的反應很快 must NOT be flipped by prefix {pref}"
            );
        }
    }

    #[test]
    fn test_long_copula_spouse_and_inanimate_complements() {
        // 1. 長定語陰性繫詞表語：「她們是既無宗教亦無社會權利的妻子」勝過「他們是…」
        let she_copula = mk(&["她們", "是", "既", "無", "宗教", "亦", "無", "社會", "權利", "的", "妻子"]);
        let he_copula = mk(&["他們", "是", "既", "無", "宗教", "亦", "無", "社會", "權利", "的", "妻子"]);
        assert!(
            score_discourse_sentence(&she_copula) > score_discourse_sentence(&he_copula),
            "long copula spouse 妻子 must favor 她們 over 他們"
        );

        // 2. 無生繫詞／左側名詞句
        let it_shadow = mk(&["它們", "只", "是", "知識", "的", "影子", "而已"]);
        let he_shadow = mk(&["他們", "只", "是", "知識", "的", "影子", "而已"]);
        assert!(
            score_discourse_sentence(&it_shadow) > score_discourse_sentence(&he_shadow),
            "inanimate copula 影子 must favor 它們 over 他們"
        );

        let it_clothes = mk(&["衣服", "認為", "它們", "正", "往上", "升起"]);
        let he_clothes = mk(&["衣服", "認為", "他們", "正", "往上", "升起"]);
        assert!(
            score_discourse_sentence(&it_clothes) > score_discourse_sentence(&he_clothes),
            "left inanimate antecedent 衣服 must favor 它們 over 他們"
        );

        let it_dharma = mk(&["虔誠", "法門", "完全", "立足", "在", "它", "之上"]);
        let he_dharma = mk(&["虔誠", "法門", "完全", "立足", "在", "他", "之上"]);
        assert!(
            score_discourse_sentence(&it_dharma) > score_discourse_sentence(&he_dharma),
            "left inanimate antecedent 法門 must favor 它 over 他"
        );

        // 3. 人類領屬防護不被誤翻
        let he_react = mk(&["他", "的", "反應", "很快"]);
        let it_react = mk(&["它", "的", "反應", "很快"]);
        assert!(
            score_discourse_sentence(&he_react) >= score_discourse_sentence(&it_react),
            "human possessive 他的反應很快 must NOT be flipped to 它"
        );

        let neuro_he = mk(&["他們", "都", "仍", "能", "適切", "地", "控制著", "他們", "的", "神經細胞"]);
        let neuro_it = mk(&["它們", "都", "仍", "能", "適切", "地", "控制著", "它們", "的", "神經細胞"]);
        assert!(
            score_discourse_sentence(&neuro_he) >= score_discourse_sentence(&neuro_it),
            "human plural possessive 他們的神經細胞 must NOT be flipped to 它們"
        );
    }

    #[test]
    fn test_cross_clause_female_and_tiao_animal_coreference_261218() {
        // 1. 跨多逗號陰性共指：「我的太太吳玟蓉，我的女兒曹非羽，她們都是女人，」 -> 「她們都很愛我」
        let she_love = mk(&["她們", "都", "很", "愛", "我"]);
        let he_love = mk(&["他們", "都", "很", "愛", "我"]);
        let p_fam = "我的太太吳玟蓉，我的女兒曹非羽，她們都是女人，";
        let s_she = score_discourse_sentence_with_prefix(&she_love, p_fam);
        let s_he = score_discourse_sentence_with_prefix(&he_love, p_fam);
        assert!(
            s_she - s_he >= 4.0,
            "female prefix must strongly favor 她們都很愛我 over 他們都很愛我 (she={s_she}, he={s_he})"
        );

        // 2. 跨逗號單數陰性配偶：「沈伯洋立委的太太叫做心慧、千尋，」 -> 「她也是很有名的法律補教業名師」
        let she_prof = mk(&["她", "也是", "很", "有名", "的", "法律", "補教業", "名師"]);
        let he_prof = mk(&["他", "也是", "很", "有名", "的", "法律", "補教業", "名師"]);
        let p_wife = "沈伯洋立委的太太叫做心慧、千尋，";
        let sw_she = score_discourse_sentence_with_prefix(&she_prof, p_wife);
        let sw_he = score_discourse_sentence_with_prefix(&he_prof, p_wife);
        assert!(
            sw_she - sw_he >= 4.0,
            "太太 prefix must strongly favor 她 over 他 (she={sw_she}, he={sw_he})"
        );

        // 3. 「條」量詞動物與共有有生謂語：「我的朋友養了一條狗，名字叫小黃，」 -> 「牠很愛吃綠豆」
        let anim_dog = mk(&["牠", "很", "愛", "吃", "綠豆"]);
        let he_dog = mk(&["他", "很", "愛", "吃", "綠豆"]);
        let p_dog = "我的朋友養了一條狗，名字叫小黃，";
        let sd_anim = score_discourse_sentence_with_prefix(&anim_dog, p_dog);
        let sd_he = score_discourse_sentence_with_prefix(&he_dog, p_dog);
        assert!(
            sd_anim - sd_he >= 6.0,
            "一條狗 prefix + 愛吃 must favor 牠 over 他 (anim={sd_anim}, he={sd_he})"
        );
        assert_eq!(
            detect_latest_prefix_antecedent("我走過一條路。"),
            None,
            "一條路 must NOT falsely trigger Animal"
        );

        // 4. 對比防護：純男性前文仍維持「他們都很愛我」
        let p_male = "我爸爸和弟弟剛回來。";
        assert!(
            score_discourse_sentence_with_prefix(&he_love, p_male)
                > score_discourse_sentence_with_prefix(&she_love, p_male),
            "male prefix must still favor 他們都很愛我 over 她們都很愛我"
        );
    }

    #[test]
    fn test_reciprocal_dual_pronoun_binding_b_boss_level_261218() {
        // 魔王題：「我的朋友沈伯洋立委的太太養了一條狗，她很愛牠，牠也很愛她，他們都愛牠。」
        let p1 = "我的朋友沈伯洋立委的太太養了一條狗，";
        let she_loves_anim = mk(&["她", "很", "愛", "牠"]);
        let she_loves_she = mk(&["她", "很", "愛", "她"]);
        let he_loves_she = mk(&["他", "很", "愛", "她"]);
        let s_sa = score_discourse_sentence_with_prefix(&she_loves_anim, p1);
        let s_ss = score_discourse_sentence_with_prefix(&she_loves_she, p1);
        let s_hs = score_discourse_sentence_with_prefix(&he_loves_she, p1);
        assert!(
            s_sa - s_ss >= 6.0 && s_sa > s_hs,
            "Clause 2 must strongly prefer 她很愛牠 (sa={s_sa}, ss={s_ss}, hs={s_hs})"
        );

        let p2 = "我的朋友沈伯洋立委的太太養了一條狗，她很愛牠，";
        let anim_loves_she = mk(&["牠", "也", "很", "愛", "她"]);
        let she_also_she = mk(&["她", "也", "很", "愛", "她"]);
        let she_also_anim = mk(&["她", "也", "很", "愛", "牠"]);
        let s_as = score_discourse_sentence_with_prefix(&anim_loves_she, p2);
        let s_sas = score_discourse_sentence_with_prefix(&she_also_she, p2);
        let s_saa = score_discourse_sentence_with_prefix(&she_also_anim, p2);
        assert!(
            s_as - s_sas >= 6.0 && s_as > s_saa,
            "Clause 3 reciprocal swap must prefer 牠也很愛她 (as={s_as}, sas={s_sas}, saa={s_saa})"
        );

        let p3 = "我的朋友沈伯洋立委的太太養了一條狗，她很愛牠，牠也很愛她，";
        let they_m_anim = mk(&["他們", "都", "愛", "牠"]);
        let they_f_she = mk(&["她們", "都", "愛", "她"]);
        let they_f_anim = mk(&["她們", "都", "愛", "牠"]);
        let they_m_she = mk(&["他們", "都", "愛", "她"]);
        let s_ma = score_discourse_sentence_with_prefix(&they_m_anim, p3);
        let s_fs = score_discourse_sentence_with_prefix(&they_f_she, p3);
        let s_fa = score_discourse_sentence_with_prefix(&they_f_anim, p3);
        let s_ms = score_discourse_sentence_with_prefix(&they_m_she, p3);
        assert!(
            s_ma > s_fs && s_ma > s_fa && s_ma > s_ms,
            "Clause 4 mixed couple + animal must prefer 他們都愛牠 (ma={s_ma}, fs={s_fs}, fa={s_fa}, ms={s_ms})"
        );

        // 對比：全女性家庭複數 + 寵物（「我的太太吳玟蓉，我的女兒曹非羽，她們養了一條狗，」） -> 「她們都愛牠」
        let p_fem_house = "我的太太吳玟蓉，我的女兒曹非羽，她們養了一條狗，";
        assert!(
            score_discourse_sentence_with_prefix(&they_f_anim, p_fem_house)
                > score_discourse_sentence_with_prefix(&they_m_anim, p_fem_house),
            "all-female household + animal must prefer 她們都愛牠"
        );

        // 對比：人類對等互換（「先生很喜歡太太，」 + 「她也很愛他」）
        let she_loves_he = mk(&["她", "也", "很", "愛", "他"]);
        let he_also_she = mk(&["他", "也", "很", "愛", "她"]);
        assert!(
            score_discourse_sentence_with_prefix(&she_loves_he, "他很喜歡她，")
                > score_discourse_sentence_with_prefix(&he_also_she, "他很喜歡她，"),
            "human reciprocal swap after 他很喜歡她 must prefer 她也很愛他"
        );

        // 雙模態同態驗證：詞庫融合節點「愛她」與拆分節點「愛」「她」須獲完全一致之 Binding-B 評分
        let fused_anim_she = mk(&["牠", "很", "愛她"]);
        let split_anim_she = mk(&["牠", "很", "愛", "她"]);
        assert!(
            (score_discourse_sentence_with_prefix(&fused_anim_she, p1)
                - score_discourse_sentence_with_prefix(&split_anim_she, p1))
            .abs()
                < 1e-6,
            "dual-mode homomorphism failed for 愛她 node vs 愛+她 split"
        );
        assert_eq!(score_discourse_sentence_with_prefix(&fused_anim_she, p1), -6.0);
        let fused_deity_she = mk(&["祂", "很", "愛她"]);
        assert_eq!(score_discourse_sentence_with_prefix(&fused_deity_she, p1), -6.0);
        let fused_they_she = mk(&["他們", "都", "愛她"]);
        assert_eq!(score_discourse_sentence_with_prefix(&fused_they_she, p3), -2.5);
        assert!(
            score_discourse_sentence_with_prefix(&they_m_anim, p3)
                - score_discourse_sentence_with_prefix(&fused_they_she, p3)
                >= 8.5
        );
    }

    #[test]
    fn test_topology1_fused_node_parity_under_short_prefix_and_parentheticals_261218() {
        // 1. 短前文（「一條狗，」只有 1 個先前提及實體，Section 1.5 expected_pair 為 None）下，
        //    詞庫融合節點「牠+很+愛她」不可比「牠+很+愛+她」獲得不對稱豁免！
        let p_short = "一條狗，";
        let fused_anim_she = mk(&["牠", "很", "愛她"]);
        let split_anim_she = mk(&["牠", "很", "愛", "她"]);
        let s_fused = score_discourse_sentence_with_prefix(&fused_anim_she, p_short);
        let s_split = score_discourse_sentence_with_prefix(&split_anim_she, p_short);
        assert!(
            (s_fused - s_split).abs() < 1e-6,
            "Topology I parity violated under short prefix: fused={s_fused}, split={s_split}"
        );
        assert_eq!(count_surface_third_person_pronouns("牠很愛她"), 2);

        // 2. 括號行內註記（「曾新會（心慧）」與「她也很愛她（牠），」）於 Order A / Order B 均須正確析辨
        let p_paren_order_b =
            "我的朋友曾新會（心慧）是立委沈伯洋的太太，她養了一條狗，牠很愛她，";
        let she_also_anim = mk(&["她", "也", "很", "愛", "牠"]);
        let she_also_she = mk(&["她", "也", "很", "愛", "她"]);
        assert!(
            score_discourse_sentence_with_prefix(&she_also_anim, p_paren_order_b)
                > score_discourse_sentence_with_prefix(&she_also_she, p_paren_order_b),
            "Order B Clause 4 with parentheticals must prefer 她也很愛牠 over 她也很愛她"
        );

        let p_paren_c5 =
            "我的朋友曾新會（心慧）是立委沈伯洋的太太，她養了一條狗，牠很愛她，她也很愛她（牠），";
        let they_m_anim = mk(&["他們", "都", "愛", "牠"]);
        let they_f_she = mk(&["她們", "都", "愛", "她"]);
        assert!(
            score_discourse_sentence_with_prefix(&they_m_anim, p_paren_c5)
                > score_discourse_sentence_with_prefix(&they_f_she, p_paren_c5),
            "Order B Clause 5 with inline (牠) must prefer 他們都愛牠 over 她們都愛她"
        );
    }

    #[test]
    fn test_object_gender_asymmetry_and_short_clause_coreference_261220() {
        // 1. 右側賓語「小女孩」不得覆寫左側男性先行詞「男孩」
        let p_boy = "有個印度男孩叫做A沒，";
        let he_likes_girl = mk(&["他", "很", "喜歡", "一個", "台灣", "小", "女孩"]);
        let she_likes_girl = mk(&["她", "很", "喜歡", "一個", "台灣", "小", "女孩"]);
        let s_he_boy = score_discourse_sentence_with_prefix(&he_likes_girl, p_boy);
        let s_she_boy = score_discourse_sentence_with_prefix(&she_likes_girl, p_boy);
        assert!(
            s_he_boy > s_she_boy,
            "object 小女孩 must NOT flip male subject 他 to 她 (he={s_he_boy}, she={s_she_boy})"
        );

        // 2. 對稱防護：右側賓語「印度男孩」不得覆寫左側女性先行詞「小女孩」
        let p_girl = "有個台灣小女孩，";
        let she_likes_boy = mk(&["她", "很", "喜歡", "一個", "印度", "男孩"]);
        let he_likes_boy = mk(&["他", "很", "喜歡", "一個", "印度", "男孩"]);
        let s_she_girl = score_discourse_sentence_with_prefix(&she_likes_boy, p_girl);
        let s_he_girl = score_discourse_sentence_with_prefix(&he_likes_boy, p_girl);
        assert!(
            s_she_girl > s_he_girl,
            "object 印度男孩 must NOT flip female subject 她 to 他 (she={s_she_girl}, he={s_he_girl})"
        );

        // 3. 繫詞表語性別保留
        let she_cop = mk(&["她", "是個", "台灣", "小", "女孩"]);
        let he_cop_g = mk(&["他", "是個", "台灣", "小", "女孩"]);
        assert!(score_discourse_sentence(&she_cop) > score_discourse_sentence(&he_cop_g));

        let he_cop_b = mk(&["他", "是個", "印度", "男孩"]);
        let she_cop_b = mk(&["她", "是個", "印度", "男孩"]);
        assert!(score_discourse_sentence(&he_cop_b) > score_discourse_sentence(&she_cop_b));

        let they_f_women = mk(&["她們", "都是", "女人"]);
        let they_m_women = mk(&["他們", "都是", "女人"]);
        assert!(score_discourse_sentence(&they_f_women) > score_discourse_sentence(&they_m_women));

        // 4. 3 音節短子句跨句先行詞：「...一個台灣小女孩，」 -> 「她叫做」勝過「它叫做」與「他叫做」
        let p_boy_girl = "有個印度男孩叫做A沒，他很喜歡一個台灣小女孩，";
        let she_called = mk(&["她", "叫做"]);
        let it_called = mk(&["它", "叫做"]);
        let he_called = mk(&["他", "叫做"]);
        let sc_she = score_discourse_sentence_with_prefix(&she_called, p_boy_girl);
        let sc_it = score_discourse_sentence_with_prefix(&it_called, p_boy_girl);
        let sc_he = score_discourse_sentence_with_prefix(&he_called, p_boy_girl);
        assert!(
            sc_she > sc_it && sc_she > sc_he,
            "3-syl 她叫做 after 小女孩 must outscore 它叫做/他叫做 (she={sc_she}, it={sc_it}, he={sc_he})"
        );

        // 5. 人際互動受事防護：「別理他」不被前文無生「系統」翻成「別理它」
        let p_sys = "這套系統設計得很爛，";
        let bie_li_ta = mk(&["別", "理", "他"]);
        let bie_li_it = mk(&["別", "理", "它"]);
        assert!(
            score_discourse_sentence_with_prefix(&bie_li_ta, p_sys)
                >= score_discourse_sentence_with_prefix(&bie_li_it, p_sys),
            "interpersonal object 別理他 must NOT be flipped to 別理它 by inanimate prefix"
        );
    }
}
