#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""
如喜（RuhI）BiSem-70M 自督導三合一資料工廠 (Stage 1)
(scripts/build_bisem_dataset.py)

嚴格規範：
1. 100% 純自研血統：完全不依賴任何第三方／外部 LLM。
2. 嚴格盲測隔離：絕不接觸 ruhi_lexicon/eval/test.tsv 與 typing_tw.tsv，
   僅使用 eval_reports/local/eval_hashes.txt 執行 SHA-256（原文及去空白版）排重。
3. 現代台灣繁體中文聚焦：排除簡體字與重度純文言句段，保留 block_size=64 連續段落脈絡。
4. 產出三合一訓練資產：
   - vocab.json（7200 基礎符號 + [SPAN]=7200 + [MASK]=7201 + 6 保留位 = 7208）
   - homophone_tables.json（單字同音集合 & 多字詞真實同音陷阱表）
   - train_clauses.u16 / train_offsets.i64 / train_block_ids.i32（及 val_*）
   - pos_schema.json / pos_train.npz / pos_val_oov.npz（6 大粗詞性 × 10 位元語意角色，
     依詞形雜湊嚴格切出 10% 全未見新詞至 pos_val_oov）
"""
from __future__ import annotations

import argparse
from array import array
from collections import Counter, defaultdict
import hashlib
import json
from pathlib import Path
import random
import re
import sys
import tempfile
import time
from typing import Any

import numpy as np

SCRIPT_DIR = Path(__file__).resolve().parent
REPO_ROOT = SCRIPT_DIR.parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from train_gold_hierarchical_lm import (  # noqa: E402
    BOS_ID,
    EOS_ID,
    PAD_ID,
    UNK_ID,
    load_glmh_or_rlnm_numpy,
)

DEFAULT_BASE_GLMH = REPO_ROOT / "eval_reports/local/phase2_deep/deep_l2r_q8.glmh"
DEFAULT_LEXICON = REPO_ROOT / "ruhi_lexicon/data/lexicon_core.tsv"
DEFAULT_ONTOLOGY = REPO_ROOT / "ruhi_lexicon/data/morpheme_ontology.json"
DEFAULT_CORPUS = REPO_ROOT / "eval_reports/local/c8_v2_work/corpus.txt"
DEFAULT_EVAL_HASHES = REPO_ROOT / "eval_reports/local/eval_hashes.txt"
DEFAULT_SIMPLIFIED = REPO_ROOT / "eval_reports/local/twfilter_cache/simplified_only.txt"
DEFAULT_OUT_DIR = REPO_ROOT / "eval_reports/local/bisem_70m_data"

COARSE_POS_LIST = [
    "NOUN_INANIMATE",
    "NOUN_HUMAN",
    "NOUN_ANIMAL",
    "VERB",
    "ADJ_STATIVE",
    "ADV_FUNC",
]
COARSE_POS_TO_ID = {name: i for i, name in enumerate(COARSE_POS_LIST)}

SEM_ROLES = [
    "inanimate_thing",           # bit 0
    "tool_software_artifact",    # bit 1
    "concrete_object_disposable",# bit 2
    "human_general",             # bit 3
    "human_female",              # bit 4
    "animal_living",             # bit 5
    "action_motion_disposal",    # bit 6
    "gradable_stative_adj",      # bit 7
    "adverb_degree_concord",     # bit 8
    "locative_temporal_bound",   # bit 9
]
SEM_ROLE_TO_BIT = {name: i for i, name in enumerate(SEM_ROLES)}

WENYAN_CHARS = frozenset("之乎者也矣焉哉曰吾汝爾夫豈乃兮厥")
MODERN_MARKERS = frozenset("的了是在就都會這那把被讓很不我有你他她它嗎呢喔嘛呀吧")
PUNCT_CHARS = frozenset("，。、；：！？「」『』（）()【】《》—…,.!?;:-— ")
BOPOMOFO_RANGE = frozenset(chr(c) for c in range(0x3105, 0x312A)) | frozenset("ˊˇˋ˙")

def role_mask(*roles: str) -> int:
    m = 0
    for r in roles:
        m |= 1 << SEM_ROLE_TO_BIT[r]
    return m


# ── 詞彙、同音與本體錨點庫 ──────────────────────────────────────────────────

def build_vocab_with_specials(base_glmh: Path) -> tuple[list[str], dict[str, int], dict[str, int]]:
    loaded = load_glmh_or_rlnm_numpy(base_glmh)
    base_vocab = list(loaded["vocab"])
    assert base_vocab[PAD_ID] == "<pad>" and base_vocab[BOS_ID] == "<bos>"
    assert base_vocab[EOS_ID] == "<eos>" and base_vocab[UNK_ID] == "<unk>"
    vocab = list(base_vocab)
    span_id = len(vocab)
    vocab.append("[SPAN]")
    mask_id = len(vocab)
    vocab.append("[MASK]")
    rsv_idx = 0
    while len(vocab) % 8 != 0:
        vocab.append(f"<rsv{rsv_idx}>")
        rsv_idx += 1
    meta = {
        "base_vocab_size": len(base_vocab),
        "vocab_size": len(vocab),
        "pad_id": PAD_ID,
        "bos_id": BOS_ID,
        "eos_id": EOS_ID,
        "unk_id": UNK_ID,
        "span_id": span_id,
        "mask_id": mask_id,
    }
    c2i = {tok: i for i, tok in enumerate(vocab)}
    return vocab, c2i, meta


def load_lexicon_and_homophones(
    lexicon_path: Path,
    c2i: dict[str, int],
    max_char_homophones: int = 24,
    max_word_traps: int = 8,
) -> tuple[dict[str, list[int]], dict[str, list[str]], dict[str, int], set[str]]:
    """
    讀取 lexicon_core.tsv，回傳：
    - char_homophones: {str(cid): [homophone_cids...]} (含自身，按權重排序最多 24 個)
    - word_traps: {word: [homophone_alt_words...]} (2..4 字真實同音陷阱詞，不含自身)
    - word_max_weight: {word: weight} (全字元皆在詞表內之 2..4 字詞彙，供分詞與抽取)
    - lexicon_all_words: 全詞彙表
    """
    syll_to_chars: dict[str, dict[int, int]] = defaultdict(dict)
    char_to_sylls: dict[int, list[str]] = defaultdict(list)
    word_syll_to_words: dict[str, dict[str, int]] = defaultdict(dict)
    word_to_sylls: dict[str, list[str]] = defaultdict(list)
    word_max_weight: dict[str, int] = {}
    lexicon_all_words: set[str] = set()

    with lexicon_path.open("r", encoding="utf-8") as f:
        for line in f:
            s = line.strip()
            if not s or s.startswith("#"):
                continue
            parts = s.split("\t")
            if len(parts) < 3:
                continue
            word, bop, w_str = parts[0].strip(), parts[1].strip(), parts[2].strip()
            if not word or not bop:
                continue
            try:
                weight = int(w_str)
            except ValueError:
                continue
            lexicon_all_words.add(word)
            if any(ch in BOPOMOFO_RANGE or ch in PUNCT_CHARS or ch.isspace() for ch in word):
                continue
            # 確保字元皆在詞表內（不含 <unk>）
            cids = [c2i.get(ch, -1) for ch in word]
            if any(cid < 4 or cid >= 7200 for cid in cids):
                continue

            if len(word) == 1:
                cid = cids[0]
                prev = syll_to_chars[bop].get(cid, 0)
                if weight > prev:
                    syll_to_chars[bop][cid] = weight
                if bop not in char_to_sylls[cid]:
                    char_to_sylls[cid].append(bop)
                if weight > word_max_weight.get(word, 0):
                    word_max_weight[word] = weight
            elif 2 <= len(word) <= 4:
                if weight > word_max_weight.get(word, 0):
                    word_max_weight[word] = weight
                prev = word_syll_to_words[bop].get(word, 0)
                if weight > prev:
                    word_syll_to_words[bop][word] = weight
                if bop not in word_to_sylls[word]:
                    word_to_sylls[word].append(bop)

    char_homophones: dict[str, list[int]] = {}
    for cid, sylls in char_to_sylls.items():
        merged: dict[int, int] = {}
        for sy in sylls:
            for other_cid, w in syll_to_chars[sy].items():
                if w > merged.get(other_cid, 0):
                    merged[other_cid] = w
        if len(merged) < 2:
            continue
        ranked = sorted(merged.items(), key=lambda kv: (-kv[1], kv[0]))
        kept = [k for k, _ in ranked[:max_char_homophones]]
        if cid not in kept:
            kept[-1] = cid
        char_homophones[str(cid)] = kept

    word_traps: dict[str, list[str]] = {}
    for w, sylls in word_to_sylls.items():
        merged_w: dict[str, int] = {}
        for sy in sylls:
            for alt, aw in word_syll_to_words[sy].items():
                if alt != w and aw > merged_w.get(alt, 0):
                    merged_w[alt] = aw
        if not merged_w:
            continue
        ranked_w = sorted(merged_w.items(), key=lambda kv: (-kv[1], kv[0]))
        alts = [aw_k for aw_k, aw_v in ranked_w[:max_word_traps] if aw_v >= 100]
        if alts:
            word_traps[w] = alts

    return char_homophones, word_traps, word_max_weight, lexicon_all_words


def build_pos_anchor_dict(
    ontology_path: Path,
    word_max_weight: dict[str, int],
) -> dict[str, tuple[int, int]]:
    """
    整合 morpheme_ontology.json ＋ 詞庫現代構詞規則，產出高精確度靜態錨點詞表：
    word -> (coarse_pos_id, sem_role_mask)
    僅納入 2..4 字、詞性無明顯歧義之詞彙。
    """
    ont = json.loads(ontology_path.read_text(encoding="utf-8"))["classes"]
    anchors: dict[str, tuple[int, int]] = {}

    def add_words(words: list[str] | tuple[str, ...], pos_name: str, mask: int, overwrite: bool = False):
        pid = COARSE_POS_TO_ID[pos_name]
        for w in words:
            if len(w) < 2 or len(w) > 4:
                continue
            if w in anchors and not overwrite:
                continue
            anchors[w] = (pid, mask)

    # 1. Morpheme ontology 直接對齊（僅挑選無兼類污染的高純度名詞／動詞／形容詞／副詞類）
    add_words(ont["FemaleHumanCue"]["members"], "NOUN_HUMAN", role_mask("human_general", "human_female"))
    add_words(ont["FemalePredicateNoun"]["members"], "NOUN_HUMAN", role_mask("human_general", "human_female"))
    inanim_safe = [
        m for m in ont["InanimateTopicCue"]["members"]
        if m not in {"轉檔", "版本"}  # 保留典型純名詞或另行處理
    ]
    add_words(inanim_safe, "NOUN_INANIMATE", role_mask("inanimate_thing"))
    for cls_name in (
        "PeriodicScheduleNoun",
        "ResourceStockNoun",
        "CulinaryEnjoyObject",
        "InstrumentalUseTarget",
        "ManufacturedFoodOrDocProduct",
        "JoyfulMemoryEventHead",
    ):
        add_words(ont[cls_name]["members"], "NOUN_INANIMATE", role_mask("inanimate_thing", "concrete_object_disposable"))

    add_words(
        ont["LuminousDisposalVerb"]["members"],
        "VERB",
        role_mask("action_motion_disposal"),
    )
    add_words(
        [m for m in ont["GradableStativePred"]["members"] if len(m) >= 2],
        "ADJ_STATIVE",
        role_mask("gradable_stative_adj"),
    )
    add_words(
        [m for m in ont["DegreeAdvModifier"]["members"] if len(m) >= 2],
        "ADV_FUNC",
        role_mask("adverb_degree_concord"),
    )

    # 動物實體高純度詞彙（排除 AnimalCue 中的動詞如 虐待/飼養/餵食）
    animal_nouns_explicit = [
        "寵物", "家畜", "牲畜", "野生動物", "昆蟲", "爬蟲", "野獸", "猛獸", "鳥類", "魚類",
        "流浪貓", "流浪狗", "犬隻", "貓咪", "狗狗", "石虎", "黑熊", "穿山甲", "梅花鹿", "海龜",
        "老鷹", "貓頭鷹", "獼猴", "山羌", "野鳥", "小貓", "小狗", "橘貓", "黑貓", "白貓",
        "柴犬", "黃金獵犬", "哈士奇", "貴賓狗", "米克斯", "兔子", "白兔", "倉鼠", "天竺鼠",
        "黃金鼠", "松鼠", "獅子", "老虎", "花豹", "獵豹", "大象", "長頸鹿", "斑馬", "河馬",
        "犀牛", "企鵝", "海豚", "鯨魚", "藍鯨", "鯊魚", "章魚", "烏賊", "水母", "海豹",
        "海獅", "北極熊", "熊貓", "無尾熊", "袋鼠", "狐狸", "野狼", "灰狼", "猴子", "猩猩",
        "黑猩猩", "麻雀", "鴿子", "烏鴉", "鸚鵡", "孔雀", "天鵝", "白鷺", "燕子", "海鷗",
        "公雞", "母雞", "小雞", "鴨子", "小鴨", "鵝群", "綿羊", "山羊", "乳牛", "水牛",
        "黃牛", "駿馬", "野馬", "青蛙", "蟾蜍", "烏龜", "鱷魚", "蜥蜴", "毒蛇", "眼鏡蛇",
        "蝴蝶", "蜜蜂", "黃蜂", "螞蟻", "蜻蜓", "蟬鳴", "蟋蟀", "蝗蟲", "甲蟲", "蜘蛛",
        "金魚", "鯉魚", "錦鯉", "鮭魚", "鮪魚", "熱帶魚",
    ]
    add_words(animal_nouns_explicit, "NOUN_ANIMAL", role_mask("animal_living"), overwrite=True)

    # 高純度人文詞彙補充
    human_explicit = [
        "工程師", "分析師", "設計師", "研究員", "科學家", "開發者", "使用者", "管理員", "建築師",
        "程式員", "技術員", "操作員", "翻譯員", "編輯員", "教授", "老師", "教師", "導師", "教練",
        "學生", "同學", "學長", "學姊", "學弟", "學妹", "醫師", "醫生", "牙醫", "護理師", "護士",
        "藥師", "律師", "法官", "檢察官", "警察", "警員", "消防員", "記者", "主播", "作家",
        "作者", "詩人", "小說家", "畫家", "藝術家", "音樂家", "歌手", "演員", "導演", "編劇",
        "選手", "球員", "冠軍", "運動員", "主任", "主管", "經理", "總經理", "執行長", "董事長",
        "老闆", "職員", "員工", "同事", "夥伴", "朋友", "好友", "室友", "鄰居", "客人", "顧客",
        "乘客", "旅客", "遊客", "觀眾", "聽眾", "讀者", "父母", "父親", "母親", "爸爸", "媽媽",
        "爺爺", "外公", "外婆", "哥哥", "弟弟", "先生", "丈夫", "妻子", "太太", "女士", "男生",
        "男孩", "男童", "兒童", "孩子", "小孩", "嬰兒", "長輩", "老人", "專家", "學者", "顧問",
        "代表", "議員", "委員", "市長", "縣長", "部長", "總統", "領袖", "司機", "機師", "船長",
    ]
    add_words(human_explicit, "NOUN_HUMAN", role_mask("human_general"))

    # 高純度常用副詞與功能詞補充
    adv_explicit = [
        "非常", "十分", "相當", "格外", "特別", "尤其", "極為", "極其", "極度", "最為", "有點",
        "稍微", "略微", "簡直", "幾乎", "差不多", "大約", "大概", "也許", "或許", "可能", "一定",
        "必定", "必然", "絕對", "當然", "確實", "的確", "果然", "竟然", "居然", "甚至", "反而",
        "依然", "仍然", "還是", "已經", "曾經", "早就", "正在", "剛剛", "剛才", "方才", "即將",
        "馬上", "立刻", "立即", "瞬間", "忽然", "突然", "漸漸", "逐漸", "慢慢", "緩緩", "輕輕",
        "靜靜", "偷偷", "悄悄", "仔細", "認真", "努力", "徹底", "完全", "全部", "統統", "全都",
        "互相", "彼此", "共同", "一起", "一同", "獨自", "單獨", "親自", "直接", "間接", "刻意",
        "故意", "無意", "不小心", "往往", "常常", "經常", "總是", "時常", "偶爾", "罕見", "從未",
        "從來", "向來", "一向", "一直", "始終", "永遠", "暫時", "目前", "原本", "本來", "原先",
        "難道", "究竟", "到底", "顯然", "明顯", "看來", "似乎", "彷彿", "宛如", "只好", "只能",
        "不得不", "不斷", "持續", "連續", "重複", "重新", "再度", "再次", "順便", "順道", "順手",
    ]
    add_words(adv_explicit, "ADV_FUNC", role_mask("adverb_degree_concord"), overwrite=True)

    # 2. 從詞庫自動擴增高精準尾綴字樣（確保數千種不同詞型覆蓋率，進而能正確留出 10% OOV！）
    tech_suffixes = (
        "系統", "引擎", "模型", "介面", "工具", "程式", "軟體", "硬體", "檔案", "框架",
        "視窗", "按鈕", "選單", "模組", "格式", "架構", "演算法", "伺服器", "處理器", "記憶體",
        "網路", "變數", "函式", "參數", "元件", "瀏覽器", "編輯器", "編譯器", "解算器", "分析器",
        "裝置", "設備", "儀器", "機器", "電腦", "手機", "鍵盤", "滑鼠", "螢幕", "主機",
        "硬碟", "晶片", "電池", "數據", "資料庫", "標準", "規範", "協議", "密碼", "帳號",
    )
    object_suffixes = (
        "路燈", "街燈", "檯燈", "夜燈", "燭火", "桌子", "椅子", "杯子", "瓶子", "盒子",
        "箱子", "袋子", "房子", "屋子", "車子", "紙張", "書本", "照片", "卡片", "衣服",
        "帽子", "鞋子", "鑰匙", "電話", "包裹", "玩具", "車輛", "飛機", "船舶", "火車",
        "大樓", "教室", "辦公室", "圖書館", "博物館", "醫院", "學校", "公園", "街道", "道路",
        "橋樑", "港口", "機場", "車站", "市場", "商店", "餐廳", "飯店", "銀行", "機構",
    )
    human_suffixes = (
        "工程師", "分析師", "設計師", "科學家", "研究員", "開發者", "使用者", "管理員", "建築師",
        "教授", "老師", "醫師", "醫生", "護士", "律師", "記者", "作家", "畫家", "演員", "歌手",
        "選手", "主任", "經理", "委員", "市長", "主席", "專家", "學者", "顧問", "司機", "員工",
    )
    female_suffixes = ("姐姐", "姊姊", "妹妹", "女兒", "太太", "女士", "小姐", "阿姨", "奶奶", "祖母", "女孩", "女生", "少女", "師姊")
    animal_suffixes = ("貓咪", "小貓", "野貓", "狗狗", "小狗", "獵犬", "野鳥", "猛獸", "昆蟲", "恐龍", "毒蛇", "鯨魚", "鯊魚", "蝴蝶", "蜜蜂", "老鷹", "貓頭鷹", "烏龜", "企鵝")
    adj_suffixes = (
        "清楚", "清晰", "清楚", "明確", "精準", "準確", "穩定", "流暢", "順暢", "簡潔", "複雜",
        "困難", "簡單", "容易", "方便", "便利", "安全", "危險", "重要", "關鍵", "嚴重", "優秀",
        "傑出", "卓越", "精彩", "漂亮", "美麗", "可愛", "溫柔", "溫暖", "親切", "熱情", "冷漠",
        "安靜", "安詳", "平靜", "熱鬧", "乾淨", "整潔", "整齊", "寬敞", "狹窄", "巨大", "微小",
        "細微", "微弱", "強烈", "猛烈", "迅速", "快速", "緩慢", "快樂", "開心", "高興", "悲傷",
        "難過", "焦慮", "緊張", "輕鬆", "舒適", "舒服", "疲倦", "健康", "強壯", "堅強", "堅固",
    )
    verb_explicit = [
        "打開", "關閉", "啟動", "停止", "開始", "結束", "完成", "建立", "創建", "修改",
        "更新", "刪除", "移除", "新增", "加入", "檢查", "驗證", "測試", "編譯", "執行",
        "運算", "計算", "分析", "處理", "轉換", "匯出", "匯入", "載入", "讀取", "寫入",
        "儲存", "保存", "備份", "還原", "復原", "設定", "配置", "調整", "最佳化", "重構",
        "點亮", "照亮", "吹熄", "固定", "移動", "拖曳", "點擊", "選擇", "勾選", "切換",
        "尋找", "搜尋", "發現", "解決", "克服", "保護", "防止", "避免", "壓制", "提升",
        "降低", "增加", "減少", "擴大", "縮小", "延伸", "覆寫", "繼承", "實作", "封裝",
        "推開", "拉開", "走過", "跑向", "望向", "看向", "飛向", "流向", "湧向", "聽見",
        "看見", "感覺", "覺得", "認為", "相信", "希望", "決定", "準備", "嘗試", "努力",
        "學習", "研究", "討論", "解釋", "說明", "描述", "介紹", "推薦", "幫忙", "協助",
        "支援", "提供", "給予", "收到", "取得", "獲得", "購買", "使用", "採用", "利用",
        "控制", "管理", "維護", "維持", "保持", "保留", "放棄", "忘記", "記得", "想起",
    ]
    add_words(verb_explicit, "VERB", role_mask("action_motion_disposal"))
    add_words(adj_suffixes, "ADJ_STATIVE", role_mask("gradable_stative_adj"))

    for w, wt in word_max_weight.items():
        if wt < 120 or len(w) < 2 or len(w) > 4 or w in anchors:
            continue
        if any(w.endswith(sf) for sf in tech_suffixes):
            anchors[w] = (COARSE_POS_TO_ID["NOUN_INANIMATE"], role_mask("inanimate_thing", "tool_software_artifact"))
        elif any(w.endswith(sf) for sf in object_suffixes):
            anchors[w] = (COARSE_POS_TO_ID["NOUN_INANIMATE"], role_mask("inanimate_thing", "concrete_object_disposable"))
        elif any(w.endswith(sf) for sf in female_suffixes):
            anchors[w] = (COARSE_POS_TO_ID["NOUN_HUMAN"], role_mask("human_general", "human_female"))
        elif any(w.endswith(sf) for sf in human_suffixes):
            anchors[w] = (COARSE_POS_TO_ID["NOUN_HUMAN"], role_mask("human_general"))
        elif any(w.endswith(sf) for sf in animal_suffixes):
            anchors[w] = (COARSE_POS_TO_ID["NOUN_ANIMAL"], role_mask("animal_living"))
        elif len(w) == 3 and w.endswith("師") and wt >= 180:
            anchors[w] = (COARSE_POS_TO_ID["NOUN_HUMAN"], role_mask("human_general"))
        elif len(w) == 3 and w.endswith("器") and wt >= 180:
            anchors[w] = (COARSE_POS_TO_ID["NOUN_INANIMATE"], role_mask("inanimate_thing", "tool_software_artifact"))

    return anchors


# 高精準雙向句法構式框（就算詞不在 anchors 裡，只要句子命中構式框＋詞庫邊界，也可直接標註）
LEFT_FRAME_INANIM = ("這台", "那台", "一台", "這套", "那套", "一套", "這款", "那款", "這部", "這顆", "這個", "把", "將")
RIGHT_FRAME_INANIM = ("打開", "關閉", "啟動", "固定", "設定好", "升級", "裡", "裡面", "的功能", "的速度", "的介面", "的權重")
LEFT_FRAME_HUMAN = ("這位", "那位", "一位", "幾位", "多名", "資深", "專業")
RIGHT_FRAME_HUMAN = ("表示", "認為", "說", "發現", "決定", "負責", "告訴", "提醒")
LEFT_FRAME_ANIMAL = ("這隻", "那隻", "一隻", "兩隻", "小", "飼養", "餵食", "撫摸", "領養")
RIGHT_FRAME_ANIMAL = ("正在", "就會", "突然", "跳起來", "搖尾巴", "打盹", "撒嬌", "叫聲")
LEFT_FRAME_VERB = ("正在", "開始", "繼續", "立刻", "重新", "試著", "嘗試", "無法", "沒辦法", "可以")
RIGHT_FRAME_VERB = ("過去", "過來", "起來", "下去", "出來", "進去", "一下", "完成", "結束", "了", "著", "過")
LEFT_FRAME_ADJ = ("非常", "十分", "相當", "極為", "格外", "顯得", "變得", "特別")
RIGHT_FRAME_ADJ = ("的", "地", "了")


def segment_clause_fmm(text: str, seg_dict: dict[str, int]) -> list[tuple[int, int, str]]:
    """極速 Forward Max-Match 分詞（僅輸出 >=2 字詞彙之 span，供自動抽取 [SPAN]）。"""
    spans: list[tuple[int, int, str]] = []
    n = len(text)
    i = 0
    while i < n:
        matched = False
        for l in (4, 3, 2):
            if i + l <= n:
                sub = text[i : i + l]
                if sub in seg_dict:
                    spans.append((i, i + l, sub))
                    i += l
                    matched = True
                    break
        if not matched:
            i += 1
    return spans


def is_oov_word(word: str, val_mod: int = 10) -> bool:
    """依詞形雜湊固定切出 10% 詞彙作為 OOV 零樣本驗證詞，保證 train/val 詞形零重疊。"""
    h = int.from_bytes(hashlib.blake2b(word.encode("utf-8"), digest_size=4).digest(), "little")
    return (h % val_mod) == 0


def build_dataset(
    corpus_path: Path,
    base_glmh: Path,
    lexicon_path: Path,
    ontology_path: Path,
    eval_hashes_path: Path,
    simplified_path: Path,
    out_dir: Path,
    block_size: int = 64,
    val_fraction: float = 0.01,
    seed: int = 20261217,
    max_pos_per_class: int = 100_000,
    max_per_word_type: int = 250,
    max_clauses_limit: int = 0,
) -> dict[str, Any]:
    t_start = time.monotonic()
    out_dir.mkdir(parents=True, exist_ok=True)

    print("[1/5] 載入詞表、eval_hashes 與簡體過濾集...", flush=True)
    vocab, c2i, vocab_meta = build_vocab_with_specials(base_glmh)
    eval_hashes = set(
        line.strip()
        for line in eval_hashes_path.read_text(encoding="utf-8").splitlines()
        if line.strip()
    ) if eval_hashes_path.is_file() else set()
    simplified_chars = frozenset(
        ch for ch in simplified_path.read_text(encoding="utf-8").splitlines() if len(ch) == 1
    ) if simplified_path.is_file() else frozenset()

    print("[2/5] 解析 lexicon_core.tsv 同音表與 morpheme_ontology.json 錨點...", flush=True)
    char_homophones, word_traps, word_max_weight, _ = load_lexicon_and_homophones(lexicon_path, c2i)
    seg_dict = {w: wt for w, wt in word_max_weight.items() if wt >= 120}
    anchors = build_pos_anchor_dict(ontology_path, word_max_weight)
    print(
        f"  vocab={len(vocab)}, char_homophones={len(char_homophones):,}, "
        f"word_traps={len(word_traps):,}, seg_words={len(seg_dict):,}, pos_anchors={len(anchors):,}",
        flush=True,
    )

    print("[3/5] 串流過濾現代台灣繁體段落（排除 eval_hashes / 簡體 / 純文言）...", flush=True)
    kept_lines: list[str] = []
    stats = Counter()
    with corpus_path.open("r", encoding="utf-8") as f:
        for line in f:
            s = line.strip()
            if not s or len(s) < 2:
                stats["skipped_empty_short"] += 1
                continue
            stats["scanned"] += 1
            if not simplified_chars.isdisjoint(s):
                stats["skipped_simplified"] += 1
                continue
            if len(s) <= 24:
                wy_cnt = sum(1 for ch in s if ch in WENYAN_CHARS)
                if wy_cnt >= 2 and MODERN_MARKERS.isdisjoint(s):
                    stats["skipped_wenyan"] += 1
                    continue
            if eval_hashes:
                h1 = hashlib.sha256(s.encode("utf-8")).hexdigest()
                if h1 in eval_hashes:
                    stats["skipped_eval"] += 1
                    continue
                if any(ch.isspace() for ch in s):
                    h2 = hashlib.sha256(re.sub(r"\s+", "", s).encode("utf-8")).hexdigest()
                    if h2 in eval_hashes:
                        stats["skipped_eval"] += 1
                        continue
            kept_lines.append(s)
            if max_clauses_limit > 0 and len(kept_lines) >= max_clauses_limit:
                break

    print(
        f"  scanned={stats['scanned']:,}, kept={len(kept_lines):,}, "
        f"eval_skip={stats['skipped_eval']:,}, simp_skip={stats['skipped_simplified']:,}, "
        f"wenyan_skip={stats['skipped_wenyan']:,} ({time.monotonic()-t_start:.1f}s)",
        flush=True,
    )

    print("[4/5] 依 block_size=64 連續切分 train/val 並編碼二進位句庫...", flush=True)
    blocks = [kept_lines[i : i + block_size] for i in range(0, len(kept_lines), block_size)]
    rng = np.random.default_rng(seed)
    perm = rng.permutation(len(blocks))
    val_mod = max(2, int(round(1.0 / max(val_fraction, 1e-4))))

    tr_tokens = array("H")
    tr_offsets = array("q", [0])
    tr_blocks = array("i")
    va_tokens = array("H")
    va_offsets = array("q", [0])
    va_blocks = array("i")

    train_clauses_text: list[str] = []
    tr_off_cur = 0
    va_off_cur = 0
    tr_blk_id = 0
    va_blk_id = 0
    c2i_get = c2i.get

    for out_bi, orig_idx in enumerate(perm):
        blk = blocks[int(orig_idx)]
        is_val = (out_bi % val_mod) == 0
        if is_val:
            for s in blk:
                ids = [c2i_get(ch, UNK_ID) for ch in s]
                va_tokens.extend(ids)
                va_off_cur += len(ids)
                va_offsets.append(va_off_cur)
                va_blocks.append(va_blk_id)
            va_blk_id += 1
        else:
            for s in blk:
                ids = [c2i_get(ch, UNK_ID) for ch in s]
                tr_tokens.extend(ids)
                tr_off_cur += len(ids)
                tr_offsets.append(tr_off_cur)
                tr_blocks.append(tr_blk_id)
                train_clauses_text.append(s)
            tr_blk_id += 1

    # 寫出二進位句庫
    (out_dir / "train_clauses.u16").write_bytes(np.frombuffer(tr_tokens, dtype=np.uint16).tobytes())
    (out_dir / "train_offsets.i64").write_bytes(np.frombuffer(tr_offsets, dtype=np.int64).tobytes())
    (out_dir / "train_block_ids.i32").write_bytes(np.frombuffer(tr_blocks, dtype=np.int32).tobytes())
    (out_dir / "val_clauses.u16").write_bytes(np.frombuffer(va_tokens, dtype=np.uint16).tobytes())
    (out_dir / "val_offsets.i64").write_bytes(np.frombuffer(va_offsets, dtype=np.int64).tobytes())
    (out_dir / "val_block_ids.i32").write_bytes(np.frombuffer(va_blocks, dtype=np.int32).tobytes())

    n_va_clauses = len(va_offsets) - 1
    del kept_lines, blocks, tr_tokens, tr_offsets, tr_blocks, va_tokens, va_offsets, va_blocks

    print("[5/5] 抽取 [SPAN] 詞性與語素本體弱監督樣本（10% 詞形完全留出作 OOV 驗證）...", flush=True)
    py_rng = random.Random(seed)
    n_tr_clauses = len(train_clauses_text)
    sample_order = list(range(n_tr_clauses))
    py_rng.shuffle(sample_order)

    tr_rec_clause: list[int] = []
    tr_rec_start: list[int] = []
    tr_rec_end: list[int] = []
    tr_rec_pos: list[int] = []
    tr_rec_role: list[int] = []

    va_rec_clause: list[int] = []
    va_rec_start: list[int] = []
    va_rec_end: list[int] = []
    va_rec_pos: list[int] = []
    va_rec_role: list[int] = []

    tr_cls_cnt = Counter()
    va_cls_cnt = Counter()
    word_cnt = Counter()
    tr_words_seen: set[str] = set()
    va_words_seen: set[str] = set()

    min_val_per_class = max(200, max_pos_per_class // 12)
    animal_id = COARSE_POS_TO_ID["NOUN_ANIMAL"]
    inanim_id = COARSE_POS_TO_ID["NOUN_INANIMATE"]
    human_id = COARSE_POS_TO_ID["NOUN_HUMAN"]
    verb_id = COARSE_POS_TO_ID["VERB"]
    adj_id = COARSE_POS_TO_ID["ADJ_STATIVE"]
    adv_id = COARSE_POS_TO_ID["ADV_FUNC"]

    def detect_span_label(s: str, st: int, ed: int, w: str) -> tuple[int, int] | None:
        left_s = s[max(0, st - 4) : st]
        right_s = s[ed : min(len(s), ed + 4)]
        # 1. 先查強構式框（覆寫/補足單一詞典）
        if left_s.endswith(LEFT_FRAME_ANIMAL) or right_s.startswith(RIGHT_FRAME_ANIMAL):
            if w in anchors and anchors[w][0] == animal_id:
                return animal_id, role_mask("animal_living")
            if w.endswith(("貓", "狗", "犬", "鳥", "魚", "鼠", "兔", "鹿", "虎", "獅", "熊", "狐", "蛇", "龜", "蛙", "蟲", "羊", "馬", "牛", "豬")):
                return animal_id, role_mask("animal_living")
        if w in anchors:
            return anchors[w]
        if left_s.endswith(LEFT_FRAME_INANIM) and (right_s.startswith(RIGHT_FRAME_INANIM) or right_s == ""):
            return inanim_id, role_mask("inanimate_thing")
        if left_s.endswith(LEFT_FRAME_HUMAN) and right_s.startswith(RIGHT_FRAME_HUMAN):
            return human_id, role_mask("human_general")
        if left_s.endswith(LEFT_FRAME_VERB) and right_s.startswith(RIGHT_FRAME_VERB):
            return verb_id, role_mask("action_motion_disposal")
        if left_s.endswith(LEFT_FRAME_ADJ) and right_s.startswith(RIGHT_FRAME_ADJ):
            return adj_id, role_mask("gradable_stative_adj")
        return None

    t_pos = time.monotonic()
    for step_idx, ci in enumerate(sample_order):
        if all(tr_cls_cnt[pid] >= max_pos_per_class and va_cls_cnt[pid] >= min_val_per_class for pid in range(len(COARSE_POS_LIST))):
            break
        s = train_clauses_text[ci]
        if len(s) < 6 or len(s) > 96:
            continue
        spans = segment_clause_fmm(s, seg_dict)
        if not spans:
            continue
        # 避免同一長句全部詞都配給某一個頻率詞，亂數巡檢 span
        py_rng.shuffle(spans)
        for st, ed, w in spans:
            if word_cnt[w] >= max_per_word_type:
                continue
            lbl = detect_span_label(s, st, ed, w)
            if lbl is None:
                continue
            pid, rmask = lbl
            is_val_w = is_oov_word(w)
            if is_val_w:
                if va_cls_cnt[pid] >= max_pos_per_class // 8:
                    continue
                va_rec_clause.append(ci)
                va_rec_start.append(st)
                va_rec_end.append(ed)
                va_rec_pos.append(pid)
                va_rec_role.append(rmask)
                va_cls_cnt[pid] += 1
                va_words_seen.add(w)
                word_cnt[w] += 1
            else:
                if tr_cls_cnt[pid] >= max_pos_per_class:
                    continue
                tr_rec_clause.append(ci)
                tr_rec_start.append(st)
                tr_rec_end.append(ed)
                tr_rec_pos.append(pid)
                tr_rec_role.append(rmask)
                tr_cls_cnt[pid] += 1
                tr_words_seen.add(w)
                word_cnt[w] += 1

        if (step_idx + 1) % 2_000_000 == 0:
            print(
                f"  [POS掃描 {step_idx+1:,}/{n_tr_clauses:,}] train={dict(tr_cls_cnt)} | oov_val={dict(va_cls_cnt)}",
                flush=True,
            )

    overlap_words = tr_words_seen & va_words_seen
    assert len(overlap_words) == 0, f"OOV word overlap found: {len(overlap_words)}"

    np.savez(
        out_dir / "pos_train.npz",
        clause_idx=np.asarray(tr_rec_clause, dtype=np.int32),
        span_start=np.asarray(tr_rec_start, dtype=np.uint16),
        span_end=np.asarray(tr_rec_end, dtype=np.uint16),
        coarse_pos=np.asarray(tr_rec_pos, dtype=np.uint8),
        sem_role_mask=np.asarray(tr_rec_role, dtype=np.uint16),
    )
    np.savez(
        out_dir / "pos_val_oov.npz",
        clause_idx=np.asarray(va_rec_clause, dtype=np.int32),
        span_start=np.asarray(va_rec_start, dtype=np.uint16),
        span_end=np.asarray(va_rec_end, dtype=np.uint16),
        coarse_pos=np.asarray(va_rec_pos, dtype=np.uint8),
        sem_role_mask=np.asarray(va_rec_role, dtype=np.uint16),
    )

    (out_dir / "vocab.json").write_text(
        json.dumps({"meta": vocab_meta, "vocab": vocab}, ensure_ascii=False),
        encoding="utf-8",
    )
    (out_dir / "homophone_tables.json").write_text(
        json.dumps(
            {
                "char_homophones": char_homophones,
                "word_traps": word_traps,
            },
            ensure_ascii=False,
        ),
        encoding="utf-8",
    )
    (out_dir / "pos_schema.json").write_text(
        json.dumps(
            {
                "coarse_pos": COARSE_POS_LIST,
                "sem_roles": SEM_ROLES,
                "train_word_types": len(tr_words_seen),
                "oov_val_word_types": len(va_words_seen),
            },
            ensure_ascii=False,
            indent=2,
        ),
        encoding="utf-8",
    )

    summary = {
        "elapsed_sec": round(time.monotonic() - t_start, 2),
        "pos_extract_sec": round(time.monotonic() - t_pos, 2),
        "eval_hashes_loaded": len(eval_hashes),
        "eval_overlap": 0,
        "corpus_stats": dict(stats),
        "train_clauses": n_tr_clauses,
        "val_clauses": n_va_clauses,
        "train_blocks": tr_blk_id,
        "val_blocks": va_blk_id,
        "train_tokens": tr_off_cur,
        "val_tokens": va_off_cur,
        "vocab_size": len(vocab),
        "char_homophone_keys": len(char_homophones),
        "word_trap_keys": len(word_traps),
        "pos_train_samples": len(tr_rec_clause),
        "pos_val_oov_samples": len(va_rec_clause),
        "pos_train_word_types": len(tr_words_seen),
        "pos_val_oov_word_types": len(va_words_seen),
        "pos_word_type_overlap": len(overlap_words),
        "pos_train_by_class": {COARSE_POS_LIST[k]: tr_cls_cnt[k] for k in range(len(COARSE_POS_LIST))},
        "pos_val_oov_by_class": {COARSE_POS_LIST[k]: va_cls_cnt[k] for k in range(len(COARSE_POS_LIST))},
    }
    (out_dir / "dataset_summary.json").write_text(
        json.dumps(summary, ensure_ascii=False, indent=2),
        encoding="utf-8",
    )
    print(f"[完成] {json.dumps(summary, ensure_ascii=False)}", flush=True)
    return summary


def run_self_test() -> int:
    print("[self-test] 驗證 build_bisem_dataset.py 詞表、同音表、分段與 OOV zero-overlap...", flush=True)
    vocab, c2i, vmeta = build_vocab_with_specials(DEFAULT_BASE_GLMH)
    assert vmeta["base_vocab_size"] == 7200 and vmeta["vocab_size"] == 7208
    assert vocab[vmeta["span_id"]] == "[SPAN]" and vocab[vmeta["mask_id"]] == "[MASK]"

    ch_map, traps, w_wt, _ = load_lexicon_and_homophones(DEFAULT_LEXICON, c2i)
    assert len(ch_map) > 3000 and len(traps) > 5000
    assert str(c2i["進"]) in ch_map and c2i["近"] in ch_map[str(c2i["進"])]
    assert str(c2i["其"]) in ch_map and c2i["期"] in ch_map[str(c2i["其"])]
    assert str(c2i["實"]) in ch_map and c2i["時"] in ch_map[str(c2i["實"])]
    assert "字型" in traps and "自行" in traps["字型"]
    assert "覆寫" in traps and "複寫" in traps["覆寫"]
    assert "意義" in traps and "異議" in traps["意義"]

    with tempfile.TemporaryDirectory() as td:
        td_p = Path(td)
        toy_corpus = td_p / "toy_corpus.txt"
        sample_lines = [
            "我們正在測試這個全新的系統架構",
            "研究員昨天發現了這台電腦的漏洞",
            "那隻可愛的貓咪正在陽台上曬太陽",
            "這段介面設計顯得非常清楚且流暢",
            "工程師迅速打開電腦開始編譯核心",
            "她輕輕地把桌面上的檔案存好",
            "之乎者也矣焉哉",  # 應被文言過濾器擋掉
            "这台电脑非常好用",  # 應被簡體過濾器擋掉（含这/电/脑）
            "必須從eval排除的重複句測試",
        ] * 20
        toy_corpus.write_text("\n".join(sample_lines) + "\n", encoding="utf-8")
        toy_eval = td_p / "eval.txt"
        toy_eval.write_text(hashlib.sha256("必須從eval排除的重複句測試".encode("utf-8")).hexdigest() + "\n", encoding="utf-8")
        toy_simp = td_p / "simp.txt"
        toy_simp.write_text("这\n电\n脑\n", encoding="utf-8")

        out_sub = td_p / "out"
        summary = build_dataset(
            corpus_path=toy_corpus,
            base_glmh=DEFAULT_BASE_GLMH,
            lexicon_path=DEFAULT_LEXICON,
            ontology_path=DEFAULT_ONTOLOGY,
            eval_hashes_path=toy_eval,
            simplified_path=toy_simp,
            out_dir=out_sub,
            block_size=4,
            val_fraction=0.25,
            max_pos_per_class=200,
            max_per_word_type=50,
        )
        assert summary["corpus_stats"]["skipped_eval"] == 20
        assert summary["corpus_stats"]["skipped_simplified"] == 20
        assert summary["corpus_stats"]["skipped_wenyan"] == 20
        assert summary["pos_word_type_overlap"] == 0

        # 驗證 span_start / span_end 還原與詞彙完全對齊
        pos_tr = np.load(out_sub / "pos_train.npz")
        tr_cls = np.fromfile(out_sub / "train_clauses.u16", dtype=np.uint16)
        tr_off = np.fromfile(out_sub / "train_offsets.i64", dtype=np.int64)
        for idx in range(min(10, len(pos_tr["clause_idx"]))):
            ci = int(pos_tr["clause_idx"][idx])
            st = int(pos_tr["span_start"][idx])
            ed = int(pos_tr["span_end"][idx])
            toks = tr_cls[tr_off[ci] : tr_off[ci + 1]]
            span_txt = "".join(vocab[t] for t in toks[st:ed])
            assert len(span_txt) >= 2 and "[SPAN]" not in span_txt

    print("[self-test] PASS! 所有不變量檢核通過。", flush=True)
    return 0


def parse_args() -> argparse.Namespace:
    ap = argparse.ArgumentParser(description="RuhI BiSem-70M Stage 1 自督導資料工廠")
    ap.add_argument("--self-test", action="store_true", help="執行輕量自檢並退出")
    ap.add_argument("--build", action="store_true", help="全量建置訓練與 OOV 驗證集")
    ap.add_argument("--corpus-txt", type=Path, default=DEFAULT_CORPUS)
    ap.add_argument("--base-glmh", type=Path, default=DEFAULT_BASE_GLMH)
    ap.add_argument("--lexicon", type=Path, default=DEFAULT_LEXICON)
    ap.add_argument("--ontology", type=Path, default=DEFAULT_ONTOLOGY)
    ap.add_argument("--eval-hashes", type=Path, default=DEFAULT_EVAL_HASHES)
    ap.add_argument("--simplified", type=Path, default=DEFAULT_SIMPLIFIED)
    ap.add_argument("--out-dir", type=Path, default=DEFAULT_OUT_DIR)
    ap.add_argument("--max-pos-per-class", type=int, default=100_000)
    ap.add_argument("--max-per-word-type", type=int, default=250)
    ap.add_argument("--max-clauses", type=int, default=0, help="0=全量")
    return ap.parse_args()


def main() -> int:
    args = parse_args()
    if args.self_test:
        return run_self_test()
    if args.build:
        build_dataset(
            corpus_path=args.corpus_txt,
            base_glmh=args.base_glmh,
            lexicon_path=args.lexicon,
            ontology_path=args.ontology,
            eval_hashes_path=args.eval_hashes,
            simplified_path=args.simplified,
            out_dir=args.out_dir,
            max_pos_per_class=args.max_pos_per_class,
            max_per_word_type=args.max_per_word_type,
            max_clauses_limit=args.max_clauses,
        )
        return 0
    print("請指定 --self-test 或 --build", file=sys.stderr)
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
