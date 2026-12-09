use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use ruhi::lexicon::mmap_core::CoreLexiconMmap;
use ruhi::router::morpheme_ontology::MorphemeOntology;
use ruhi::router::neural_reranker::score_candidates_bidirectional_fast;
use ruhi::router::ngram_lm::NgramLanguageModel;
use ruhi::router::rlnm::{RlnmModel, RlnmThreadPool};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum OneOrMany {
    One(String),
    Many(Vec<String>),
}

impl OneOrMany {
    fn to_normalized_vec(&self) -> Vec<String> {
        let raw: Vec<&str> = match self {
            OneOrMany::One(s) => vec![s.as_str()],
            OneOrMany::Many(v) => v.iter().map(|s| s.as_str()).collect(),
        };
        let mut out = Vec::with_capacity(raw.len());
        for item in raw {
            let norm = normalize_zhuyin(item);
            if !norm.is_empty() && !out.contains(&norm) {
                out.push(norm);
            }
        }
        out
    }
}

#[derive(Debug, Clone, Deserialize)]
struct RawWordOverride {
    h: Option<OneOrMany>,
    t: Option<OneOrMany>,
}

#[derive(Debug, Clone)]
struct WordOverride {
    head: Vec<String>,
    tail: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct RawHeadBucket {
    #[allow(dead_code)]
    py: String,
    w: Vec<(String, String, u32, u32, String)>,
}

#[derive(Debug, Clone)]
struct CharZhuyinInfo {
    primary: String,
    pinyin: String,
    readings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoryEntry {
    pub pinyin: String,
    pub origin: String,
    pub story: String,
    pub usage: String,
}

#[derive(Debug, Clone)]
pub struct LexEntry {
    pub word: String,
    pub head_char: char,
    pub tail_char: char,
    pub tail_str: String,
    pub exact_outdeg: u32,
    pub weight: u32,
    pub tag: String,
    pub has_story: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhoneticMatchResult {
    pub r#match: bool,
    pub is_exact: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub desc: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub matching_zhuyin: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_zhuyin: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveCounts {
    pub exact_count: usize,
    pub total_count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NaturalnessReport {
    pub verdict: String,
    pub in_game_lexicon: bool,
    pub in_ruhi_core: bool,
    pub is_true_pun: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ngram_word_logp: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ngram_char_avg_logp: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub neural_avg_logp: Option<f32>,
    pub has_ontology_anchor: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TruePunInfo {
    pub is_pun: bool,
    pub original: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidateResponse {
    pub source: &'static str,
    pub word: String,
    pub check: PhoneticMatchResult,
    pub in_game_lexicon: bool,
    pub in_ruhi_core: bool,
    pub true_pun: Option<TruePunInfo>,
    pub naturalness: NaturalnessReport,
    pub moves: MoveCounts,
    pub head_zhuyins: Vec<String>,
    pub tail_zhuyins: Vec<String>,
    pub latency_ms: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HintEntry {
    pub word: String,
    pub tail_char: String,
    pub exact_outdeg: u32,
    pub weight: u32,
    pub tag: String,
    pub neural_score: Option<f32>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveDecision {
    pub entry: HintEntry,
    pub strategy: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveResponse {
    pub source: &'static str,
    pub decision: Option<MoveDecision>,
    pub top_hints: Vec<HintEntry>,
    pub available_count: usize,
    pub neural_reranked: bool,
    pub latency_ms: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LookupResponse {
    pub source: &'static str,
    pub word: String,
    pub in_game_lexicon: bool,
    pub in_ruhi_core: bool,
    pub head_zhuyins: Vec<String>,
    pub tail_zhuyins: Vec<String>,
    pub pinyin: String,
    pub story: Option<StoryEntry>,
    pub true_pun: Option<TruePunInfo>,
    pub moves: MoveCounts,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthResponse {
    pub status: &'static str,
    pub service: &'static str,
    pub has_core_mmap: bool,
    pub has_ngram: bool,
    pub has_l2r: bool,
    pub has_r2l: bool,
    pub ruhi_core_entries: u32,
    pub lexicon_heads: usize,
    pub lexicon_words: usize,
    pub zhuyin_chars: usize,
    pub overrides_count: usize,
    pub story_count: usize,
    pub rlnm_threads: usize,
    pub startup_ms: f64,
}

pub struct WordChainEngine {
    core_mmap: Option<CoreLexiconMmap>,
    ngram: Option<NgramLanguageModel>,
    l2r_model: Option<RlnmModel>,
    r2l_model: Option<RlnmModel>,
    pool: Option<RlnmThreadPool>,
    ontology: MorphemeOntology,

    entries: Vec<LexEntry>,
    word_to_idx: HashMap<String, usize>,
    by_head_char: HashMap<char, Vec<usize>>,
    by_exact_zhuyin: HashMap<String, Vec<usize>>,
    by_base_zhuyin: HashMap<String, Vec<usize>>,

    zhuyin_map: HashMap<char, CharZhuyinInfo>,
    overrides: HashMap<String, WordOverride>,
    stories: HashMap<String, StoryEntry>,
    pun_map: HashMap<&'static str, &'static str>,

    startup_ms: f64,
}

const SLANG_CHARS: &[char] = &['乜', '嘢', '喐', '嘅', '啲', '咗', '唔', '喺', '嬲', '哋'];

pub fn normalize_zhuyin(zhuyin: &str) -> String {
    let s = zhuyin.trim();
    if s.is_empty() {
        return String::new();
    }
    if s.contains('˙') {
        let mut out = String::with_capacity(s.len());
        out.push('˙');
        for ch in s.chars() {
            if ch != '˙' {
                out.push(ch);
            }
        }
        out
    } else {
        s.to_string()
    }
}

pub fn parse_zhuyin_tone(zhuyin: &str) -> u8 {
    if zhuyin.contains('ˊ') {
        2
    } else if zhuyin.contains('ˇ') {
        3
    } else if zhuyin.contains('ˋ') {
        4
    } else if zhuyin.contains('˙') {
        5
    } else {
        1
    }
}

pub fn base_zhuyin(zhuyin: &str) -> String {
    zhuyin
        .chars()
        .filter(|&c| !matches!(c, 'ˊ' | 'ˇ' | 'ˋ' | '˙'))
        .collect()
}

pub fn clean_input_word(text: &str) -> String {
    text.chars()
        .filter(|c| {
            !c.is_whitespace()
                && !matches!(
                    c,
                    '\u{3000}'
                        | '。'
                        | '，'
                        | '！'
                        | '？'
                        | '、'
                        | '；'
                        | '：'
                        | '…'
                        | '—'
                        | '～'
                        | '~'
                        | '·'
                        | '「'
                        | '」'
                        | '『'
                        | '』'
                        | '《'
                        | '》'
                        | '〈'
                        | '〉'
                        | '（'
                        | '）'
                        | '('
                        | ')'
                        | '['
                        | ']'
                        | '{'
                        | '}'
                        | '【'
                        | '】'
                        | '"'
                        | '\''
                        | '“'
                        | '”'
                        | '‘'
                        | '’'
                )
        })
        .collect()
}

fn is_cjk(c: char) -> bool {
    ('\u{4e00}'..='\u{9fff}').contains(&c) || ('\u{3400}'..='\u{4dbf}').contains(&c)
}

pub fn get_head_char(word: &str) -> Option<char> {
    word.chars().find(|&c| is_cjk(c)).or_else(|| word.chars().next())
}

pub fn get_tail_char(word: &str) -> Option<char> {
    word.chars().rev().find(|&c| is_cjk(c)).or_else(|| word.chars().next_back())
}

fn is_playable_word(word: &str) -> bool {
    if word.chars().count() < 2 || word.contains('的') {
        return false;
    }
    !word.chars().any(|c| SLANG_CHARS.contains(&c))
}

fn build_taiwan_pun_map() -> HashMap<&'static str, &'static str> {
    HashMap::from([
        ("無蟹可及", "無懈可擊"),
        ("深得茗心", "深得民心"),
        ("鹽陣以待", "嚴陣以待"),
        ("諧教", "邪教"),
        ("薪痛", "心痛"),
        ("童心協力", "同心協力"),
        ("難兄男弟", "難兄難弟"),
        ("一童享受", "一同享受"),
        ("朝三暮適", "朝三暮四"),
        ("鴨梨山大", "壓力山大"),
        ("泰想念你", "太想念你"),
        ("香煎恨晚", "相見恨晚"),
        ("別苣一格", "別具一格"),
        ("大橘已定", "大局已定"),
        ("萬柿具備", "萬事具備"),
        ("好事花生", "好事發生"),
        ("洗出望外", "喜出望外"),
        ("辛照不宣", "心照不宣"),
        ("投桃報理", "投桃報李"),
        ("食全食美", "十全十美"),
        ("百衣百順", "百依百順"),
        ("一茗驚人", "一鳴驚人"),
        ("衣網打盡", "一網打盡"),
        ("衣見鍾情", "一見鍾情"),
        ("衣衣不捨", "依依不捨"),
        ("大展烘圖", "大展宏圖"),
        ("金芋良言", "金玉良言"),
        ("甜言蜜芋", "甜言蜜語"),
        ("點食成金", "點石成金"),
        ("步步為贏", "步步為營"),
        ("飲以為傲", "引以為傲"),
        ("悲水車薪", "杯水車薪"),
        ("潔盡全力", "竭盡全力"),
        ("晶益求精", "精益求精"),
        ("如獲炙寶", "如獲至寶"),
        ("寶石終日", "飽食終日"),
        ("烤出狂言", "口出狂言"),
        ("名列前貓", "名列前茅"),
        ("喵不可言", "妙不可言"),
        ("舞與倫比", "無與倫比"),
        ("健微知著", "見微知著"),
        ("柏步穿楊", "百步穿楊"),
        ("喵手回春", "妙手回春"),
        ("辛曠神怡", "心曠神怡"),
        ("添衣無縫", "天衣無縫"),
        ("雞不可失", "機不可失"),
        ("前鋪後繼", "前仆後繼"),
        ("投棋所好", "投其所好"),
        ("步步糕陞", "步步高陞"),
        ("胸有成豬", "胸有成竹"),
        ("笙笙不息", "生生不息"),
        ("一夜知秋", "一葉知秋"),
        ("隨芋而安", "隨遇而安"),
        ("香淨如賓", "相敬如賓"),
        ("油求必應", "有求必應"),
        ("開卷有義", "開卷有益"),
        ("忘梅止渴", "望梅止渴"),
        ("掌上名豬", "掌上明珠"),
        ("獸比南山", "壽比南山"),
        ("富貴吉香", "富貴吉祥"),
        ("如日鍾天", "如日中天"),
        ("仙發制人", "先發制人"),
        ("順李成章", "順理成章"),
        ("李所當然", "理所當然"),
        ("金疲力竭", "精疲力竭"),
        ("一鷹俱全", "一應俱全"),
        ("雞會難得", "機會難得"),
        ("茶言觀色", "察言觀色"),
        ("有茗有姓", "有名有姓"),
        ("相敬如冰", "相敬如賓"),
        ("大器碗成", "大器晚成"),
        ("字戀狂", "自戀狂"),
        ("字作自受", "自作自受"),
        ("字鳴得意", "自鳴得意"),
        ("字高自大", "自高自大"),
        ("字私自利", "自私自利"),
        ("字顧不暇", "自顧不暇"),
        ("字圓其說", "自圓其說"),
        ("字給自足", "自給自足"),
        ("字成一家", "自成一家"),
        ("字吹自擂", "自吹自擂"),
        ("字怨自艾", "自怨自艾"),
        ("字慚形穢", "自慚形穢"),
        ("字欺欺人", "自欺欺人"),
        ("字投羅網", "自投羅網"),
        ("字生自滅", "自生自滅"),
        ("字由自在", "自由自在"),
        ("字命不凡", "自命不凡"),
        ("字暴自棄", "自暴自棄"),
        ("字始至終", "自始至終"),
        ("字相矛盾", "自相矛盾"),
        ("字得其樂", "自得其樂"),
        ("字作主張", "自作主張"),
        ("字作多情", "自作多情"),
        ("字立更生", "自力更生"),
    ])
}

fn load_stories(wordchain_dir: &Path) -> HashMap<String, StoryEntry> {
    let cache_json = wordchain_dir.join("story_cache.json");
    if cache_json.is_file() {
        if let Ok(raw) = fs::read_to_string(&cache_json) {
            if let Ok(parsed) = serde_json::from_str::<HashMap<String, StoryEntry>>(&raw) {
                return parsed;
            }
        }
    }
    let js_path = wordchain_dir.join("story_data.js");
    if js_path.is_file() {
        if let Ok(raw) = fs::read_to_string(&js_path) {
            let trimmed = raw.trim();
            let without_prefix = trimmed.strip_prefix("window.STORY_CACHE = ").unwrap_or(trimmed);
            let json_str = without_prefix.trim_end().strip_suffix(';').unwrap_or(without_prefix).trim();
            if let Ok(parsed) = serde_json::from_str::<HashMap<String, StoryEntry>>(json_str) {
                return parsed;
            }
        }
    }
    HashMap::new()
}

pub fn resolve_default_ruhi_data_dir() -> PathBuf {
    if let Ok(v) = std::env::var("RUHI_DATA_DIR") {
        let p = PathBuf::from(v.trim());
        if p.is_dir() {
            return p;
        }
    }
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for cand in [
        PathBuf::from("./ruhi_data"),
        PathBuf::from("./data"),
        manifest.join("..").join("ruhi_lexicon").join("data"),
        manifest.join("..").join("data"),
    ] {
        if cand.join("lexicon_core.bin").is_file() || cand.join("morpheme_ontology.json").is_file() {
            return cand;
        }
    }
    manifest.join("..").join("ruhi_lexicon").join("data")
}

pub fn resolve_default_wordchain_data_dir() -> PathBuf {
    if let Ok(v) = std::env::var("WORDCHAIN_DATA_DIR") {
        let p = PathBuf::from(v.trim());
        if p.is_dir() {
            return p;
        }
    }
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for cand in [
        PathBuf::from("./wordchain_data"),
        PathBuf::from("./data"),
        manifest.join("..").join("..").join("Yuktesha.github.io").join("wordchain"),
    ] {
        if cand.join("lexicon_scored.json").is_file() {
            return cand;
        }
    }
    manifest.join("..").join("..").join("Yuktesha.github.io").join("wordchain")
}

impl WordChainEngine {
    pub fn load(ruhi_data_dir: &Path, wordchain_data_dir: &Path, rlnm_threads: usize) -> Result<Self, String> {
        let t0 = Instant::now();

        let core_bin = ruhi_data_dir.join("lexicon_core.bin");
        let core_mmap = if core_bin.is_file() {
            CoreLexiconMmap::open(&core_bin).ok()
        } else {
            None
        };

        let ngram_bin = ruhi_data_dir.join("ngram_zh_tw.bin");
        let ngram = if ngram_bin.is_file() {
            NgramLanguageModel::open(&ngram_bin).ok()
        } else {
            None
        };

        let l2r_bin = ruhi_data_dir.join("rlnm_zh_tw.bin");
        let l2r_model = if l2r_bin.is_file() {
            RlnmModel::open(&l2r_bin).ok()
        } else {
            None
        };

        let r2l_bin = ruhi_data_dir.join("rlnm_zh_tw_r2l.bin");
        let r2l_model = if l2r_model.is_some() && r2l_bin.is_file() {
            RlnmModel::open(&r2l_bin).ok()
        } else {
            None
        };

        let pool = if l2r_model.is_some() {
            Some(RlnmThreadPool::new(rlnm_threads.max(1)))
        } else {
            None
        };

        let onto_path = ruhi_data_dir.join("morpheme_ontology.json");
        let ontology = if onto_path.is_file() {
            MorphemeOntology::load_from_path(&onto_path).unwrap_or_else(|| MorphemeOntology::global().clone())
        } else {
            MorphemeOntology::global().clone()
        };

        // Load zhuyin_map.json
        let zm_path = wordchain_data_dir.join("zhuyin_map.json");
        let zm_raw = fs::read_to_string(&zm_path)
            .map_err(|e| format!("failed to read {}: {}", zm_path.display(), e))?;
        let zm_parsed: HashMap<char, (String, String, Option<Vec<(String, String)>>)> =
            serde_json::from_str(&zm_raw).map_err(|e| format!("failed to parse zhuyin_map.json: {}", e))?;
        let mut zhuyin_map = HashMap::with_capacity(zm_parsed.len());
        for (ch, (prim, py, readings_opt)) in zm_parsed {
            let mut readings = Vec::new();
            if let Some(rs) = readings_opt {
                for (r, _) in rs {
                    let nr = normalize_zhuyin(&r);
                    if !nr.is_empty() && !readings.contains(&nr) {
                        readings.push(nr);
                    }
                }
            }
            let nprim = normalize_zhuyin(&prim);
            if readings.is_empty() && !nprim.is_empty() {
                readings.push(nprim.clone());
            }
            zhuyin_map.insert(
                ch,
                CharZhuyinInfo {
                    primary: nprim,
                    pinyin: py,
                    readings,
                },
            );
        }

        // Load word_overrides.json
        let wo_path = wordchain_data_dir.join("word_overrides.json");
        let wo_raw = fs::read_to_string(&wo_path)
            .map_err(|e| format!("failed to read {}: {}", wo_path.display(), e))?;
        let wo_parsed: HashMap<String, RawWordOverride> =
            serde_json::from_str(&wo_raw).map_err(|e| format!("failed to parse word_overrides.json: {}", e))?;
        let mut overrides = HashMap::with_capacity(wo_parsed.len());
        for (w, raw_ov) in wo_parsed {
            overrides.insert(
                w,
                WordOverride {
                    head: raw_ov.h.map(|v| v.to_normalized_vec()).unwrap_or_default(),
                    tail: raw_ov.t.map(|v| v.to_normalized_vec()).unwrap_or_default(),
                },
            );
        }

        // Load stories
        let stories = load_stories(wordchain_data_dir);

        // Load lexicon_scored.json
        let lex_path = wordchain_data_dir.join("lexicon_scored.json");
        let lex_raw = fs::read_to_string(&lex_path)
            .map_err(|e| format!("failed to read {}: {}", lex_path.display(), e))?;
        let lex_parsed: HashMap<char, RawHeadBucket> =
            serde_json::from_str(&lex_raw).map_err(|e| format!("failed to parse lexicon_scored.json: {}", e))?;

        let mut entries = Vec::with_capacity(180_000);
        let mut word_to_idx = HashMap::with_capacity(180_000);
        let mut by_head_char: HashMap<char, Vec<usize>> = HashMap::with_capacity(lex_parsed.len());
        let mut by_exact_zhuyin: HashMap<String, Vec<usize>> = HashMap::with_capacity(2048);
        let mut by_base_zhuyin: HashMap<String, Vec<usize>> = HashMap::with_capacity(512);

        for (hc, bucket) in lex_parsed {
            for (word, tail_str, outdeg, weight, tag) in bucket.w {
                let tail_char = get_tail_char(&word).unwrap_or(hc);
                let has_story = stories.contains_key(&word);
                let idx = entries.len();
                word_to_idx.insert(word.clone(), idx);
                by_head_char.entry(hc).or_default().push(idx);

                if is_playable_word(&word) {
                    let has_head_explicit = overrides
                        .get(&word)
                        .map(|ov| !ov.head.is_empty())
                        .unwrap_or(false);

                    let mut exact_keys: Vec<String> = Vec::new();
                    let mut base_keys: Vec<String> = Vec::new();

                    let head_zhs = Self::head_zhuyins_with(&zhuyin_map, &overrides, &word);
                    for z in head_zhs {
                        if !z.is_empty() && !exact_keys.contains(&z) {
                            exact_keys.push(z);
                        }
                    }
                    if !has_head_explicit {
                        if let Some(info) = zhuyin_map.get(&hc) {
                            for rz in &info.readings {
                                if !rz.is_empty() && !exact_keys.contains(rz) {
                                    exact_keys.push(rz.clone());
                                }
                            }
                        }
                    }
                    for ek in &exact_keys {
                        let b = base_zhuyin(ek);
                        if !b.is_empty() && !base_keys.contains(&b) {
                            base_keys.push(b);
                        }
                    }
                    for ek in exact_keys {
                        by_exact_zhuyin.entry(ek).or_default().push(idx);
                    }
                    for bk in base_keys {
                        by_base_zhuyin.entry(bk).or_default().push(idx);
                    }
                }

                entries.push(LexEntry {
                    word,
                    head_char: hc,
                    tail_char,
                    tail_str,
                    exact_outdeg: outdeg,
                    weight,
                    tag,
                    has_story,
                });
            }
        }

        let startup_ms = t0.elapsed().as_secs_f64() * 1000.0;

        Ok(Self {
            core_mmap,
            ngram,
            l2r_model,
            r2l_model,
            pool,
            ontology,
            entries,
            word_to_idx,
            by_head_char,
            by_exact_zhuyin,
            by_base_zhuyin,
            zhuyin_map,
            overrides,
            stories,
            pun_map: build_taiwan_pun_map(),
            startup_ms,
        })
    }

    pub fn health_info(&self) -> HealthResponse {
        HealthResponse {
            status: "ok",
            service: "ruhi-wordchain-api",
            has_core_mmap: self.core_mmap.is_some(),
            has_ngram: self.ngram.is_some(),
            has_l2r: self.l2r_model.is_some(),
            has_r2l: self.r2l_model.is_some(),
            ruhi_core_entries: self.core_mmap.as_ref().map(|m| m.num_entries).unwrap_or(0),
            lexicon_heads: self.by_head_char.len(),
            lexicon_words: self.entries.len(),
            zhuyin_chars: self.zhuyin_map.len(),
            overrides_count: self.overrides.len(),
            story_count: self.stories.len(),
            rlnm_threads: self.pool.as_ref().map(|p| p.num_workers()).unwrap_or(0),
            startup_ms: (self.startup_ms * 100.0).round() / 100.0,
        }
    }

    fn char_primary_zhuyin(&self, ch: char) -> String {
        self.zhuyin_map
            .get(&ch)
            .map(|info| info.primary.clone())
            .unwrap_or_default()
    }

    fn char_all_readings(&self, ch: char) -> &[String] {
        self.zhuyin_map
            .get(&ch)
            .map(|info| info.readings.as_slice())
            .unwrap_or(&[])
    }

    fn head_zhuyins_with(
        zhuyin_map: &HashMap<char, CharZhuyinInfo>,
        overrides: &HashMap<String, WordOverride>,
        word: &str,
    ) -> Vec<String> {
        if let Some(ov) = overrides.get(word) {
            if !ov.head.is_empty() {
                return ov.head.clone();
            }
        }
        if let Some(hc) = get_head_char(word) {
            if let Some(info) = zhuyin_map.get(&hc) {
                if !info.primary.is_empty() {
                    return vec![info.primary.clone()];
                }
            }
        }
        Vec::new()
    }

    pub fn get_word_head_zhuyins(&self, word: &str) -> Vec<String> {
        Self::head_zhuyins_with(&self.zhuyin_map, &self.overrides, word)
    }

    pub fn get_word_tail_zhuyins(&self, word: &str) -> Vec<String> {
        if let Some(ov) = self.overrides.get(word) {
            if !ov.tail.is_empty() {
                return ov.tail.clone();
            }
        }
        if let Some(tc) = get_tail_char(word) {
            let p = self.char_primary_zhuyin(tc);
            if !p.is_empty() {
                return vec![p];
            }
        }
        Vec::new()
    }

    pub fn check_true_pun(&self, word: &str) -> Option<TruePunInfo> {
        self.pun_map.get(word).map(|&orig| TruePunInfo {
            is_pun: true,
            original: orig.to_string(),
        })
    }

    pub fn check_phonetic_match(
        &self,
        target_char: char,
        head_char: char,
        allow_homo: bool,
        strict_tone: bool,
        target_word: &str,
        head_word: &str,
    ) -> PhoneticMatchResult {
        let target_zhs = if !target_word.is_empty() {
            self.get_word_tail_zhuyins(target_word)
        } else {
            let p = self.char_primary_zhuyin(target_char);
            if p.is_empty() { vec![] } else { vec![p] }
        };
        let head_zhs = if !head_word.is_empty() {
            self.get_word_head_zhuyins(head_word)
        } else {
            let p = self.char_primary_zhuyin(head_char);
            if p.is_empty() { vec![] } else { vec![p] }
        };

        if target_char == head_char {
            let disp = head_zhs
                .first()
                .or_else(|| target_zhs.first())
                .cloned()
                .unwrap_or_default();
            let t_disp = target_zhs.first().cloned().unwrap_or_else(|| disp.clone());
            return PhoneticMatchResult {
                r#match: true,
                is_exact: true,
                desc: Some("👑同字直咬".to_string()),
                matching_zhuyin: Some(disp),
                target_zhuyin: Some(t_disp),
                reason: None,
            };
        }

        if !allow_homo {
            return PhoneticMatchResult {
                r#match: false,
                is_exact: false,
                desc: None,
                matching_zhuyin: None,
                target_zhuyin: None,
                reason: Some(format!("本局設定「僅限同字直咬」，首字必須為「{}」！", target_char)),
            };
        }

        let has_head_explicit = !head_word.is_empty()
            && self
                .overrides
                .get(head_word)
                .map(|ov| !ov.head.is_empty())
                .unwrap_or(false);
        let has_target_explicit = !target_word.is_empty()
            && self
                .overrides
                .get(target_word)
                .map(|ov| !ov.tail.is_empty())
                .unwrap_or(false);

        let mut tone_mismatch: Option<(String, u8, String, u8)> = None;

        if !target_zhs.is_empty() && !head_zhs.is_empty() {
            for t_zh in &target_zhs {
                let t_base = base_zhuyin(t_zh);
                let t_tone = parse_zhuyin_tone(t_zh);
                if t_base.is_empty() {
                    continue;
                }
                for h_zh in &head_zhs {
                    let h_base = base_zhuyin(h_zh);
                    let h_tone = parse_zhuyin_tone(h_zh);
                    if !h_base.is_empty() && t_base == h_base {
                        if t_tone == h_tone {
                            return PhoneticMatchResult {
                                r#match: true,
                                is_exact: false,
                                desc: Some(format!(
                                    "🎵同音同調 ({}:{} ⇋ {}:{})",
                                    head_char, h_zh, target_char, t_zh
                                )),
                                matching_zhuyin: Some(h_zh.clone()),
                                target_zhuyin: Some(t_zh.clone()),
                                reason: None,
                            };
                        } else if tone_mismatch.is_none() {
                            tone_mismatch = Some((t_zh.clone(), t_tone, h_zh.clone(), h_tone));
                        }
                    }
                }
            }

            if !has_head_explicit {
                for t_zh in &target_zhs {
                    let t_base = base_zhuyin(t_zh);
                    let t_tone = parse_zhuyin_tone(t_zh);
                    for h_zh in self.char_all_readings(head_char) {
                        if base_zhuyin(h_zh) == t_base {
                            let h_tone = parse_zhuyin_tone(h_zh);
                            if h_tone == t_tone {
                                return PhoneticMatchResult {
                                    r#match: true,
                                    is_exact: false,
                                    desc: Some(format!(
                                        "🎵同音同調 ({}:{} ⇋ {}:{})",
                                        head_char, h_zh, target_char, t_zh
                                    )),
                                    matching_zhuyin: Some(h_zh.clone()),
                                    target_zhuyin: Some(t_zh.clone()),
                                    reason: None,
                                };
                            } else if tone_mismatch.is_none() {
                                tone_mismatch = Some((t_zh.clone(), t_tone, h_zh.clone(), h_tone));
                            }
                        }
                    }
                }
            }

            if !has_target_explicit {
                for h_zh in &head_zhs {
                    let h_base = base_zhuyin(h_zh);
                    let h_tone = parse_zhuyin_tone(h_zh);
                    for t_zh in self.char_all_readings(target_char) {
                        if base_zhuyin(t_zh) == h_base {
                            let t_tone = parse_zhuyin_tone(t_zh);
                            if t_tone == h_tone {
                                return PhoneticMatchResult {
                                    r#match: true,
                                    is_exact: false,
                                    desc: Some(format!(
                                        "🎵同音同調 ({}:{} ⇋ {}:{})",
                                        head_char, h_zh, target_char, t_zh
                                    )),
                                    matching_zhuyin: Some(h_zh.clone()),
                                    target_zhuyin: Some(t_zh.clone()),
                                    reason: None,
                                };
                            } else if tone_mismatch.is_none() {
                                tone_mismatch = Some((t_zh.clone(), t_tone, h_zh.clone(), h_tone));
                            }
                        }
                    }
                }
            }

            if !has_head_explicit && !has_target_explicit {
                for t_zh in self.char_all_readings(target_char) {
                    let t_base = base_zhuyin(t_zh);
                    let t_tone = parse_zhuyin_tone(t_zh);
                    for h_zh in self.char_all_readings(head_char) {
                        if base_zhuyin(h_zh) == t_base {
                            let h_tone = parse_zhuyin_tone(h_zh);
                            if t_tone == h_tone {
                                return PhoneticMatchResult {
                                    r#match: true,
                                    is_exact: false,
                                    desc: Some(format!(
                                        "🎵同音同調 ({}:{} ⇋ {}:{})",
                                        head_char, h_zh, target_char, t_zh
                                    )),
                                    matching_zhuyin: Some(h_zh.clone()),
                                    target_zhuyin: Some(t_zh.clone()),
                                    reason: None,
                                };
                            } else if tone_mismatch.is_none() {
                                tone_mismatch = Some((t_zh.clone(), t_tone, h_zh.clone(), h_tone));
                            }
                        }
                    }
                }
            }
        } else {
            let t_pool: Vec<String> = if has_target_explicit {
                target_zhs.clone()
            } else {
                self.char_all_readings(target_char).to_vec()
            };
            let h_pool: Vec<String> = if has_head_explicit {
                head_zhs.clone()
            } else {
                self.char_all_readings(head_char).to_vec()
            };
            for t_zh in &t_pool {
                let t_base = base_zhuyin(t_zh);
                let t_tone = parse_zhuyin_tone(t_zh);
                for h_zh in &h_pool {
                    let h_base = base_zhuyin(h_zh);
                    let h_tone = parse_zhuyin_tone(h_zh);
                    if !t_base.is_empty() && t_base == h_base {
                        if t_tone == h_tone {
                            return PhoneticMatchResult {
                                r#match: true,
                                is_exact: false,
                                desc: Some(format!(
                                    "🎵同音同調 ({}:{} ⇋ {}:{})",
                                    head_char, h_zh, target_char, t_zh
                                )),
                                matching_zhuyin: Some(h_zh.clone()),
                                target_zhuyin: Some(t_zh.clone()),
                                reason: None,
                            };
                        } else if tone_mismatch.is_none() {
                            tone_mismatch = Some((t_zh.clone(), t_tone, h_zh.clone(), h_tone));
                        }
                    }
                }
            }
        }

        if let Some((t_zh, t_tone, h_zh, h_tone)) = tone_mismatch {
            if !strict_tone {
                return PhoneticMatchResult {
                    r#match: true,
                    is_exact: false,
                    desc: Some(format!(
                        "🎶同音通押 ({}:{} ⇋ {}:{})",
                        head_char, h_zh, target_char, t_zh
                    )),
                    matching_zhuyin: Some(h_zh),
                    target_zhuyin: Some(t_zh),
                    reason: None,
                };
            }
            return PhoneticMatchResult {
                r#match: false,
                is_exact: false,
                desc: None,
                matching_zhuyin: None,
                target_zhuyin: None,
                reason: Some(format!(
                    "開啟「嚴格同調」！「{}」為第 {} 聲 ({})，而「{}」為第 {} 聲 ({})，聲調不符！",
                    target_char, t_tone, t_zh, head_char, h_tone, h_zh
                )),
            };
        }

        let head_disp = if head_zhs.is_empty() {
            self.char_primary_zhuyin(head_char)
        } else {
            head_zhs.join(" / ")
        };
        let target_disp = if target_zhs.is_empty() {
            self.char_primary_zhuyin(target_char)
        } else {
            target_zhs.join(" / ")
        };

        PhoneticMatchResult {
            r#match: false,
            is_exact: false,
            desc: None,
            matching_zhuyin: None,
            target_zhuyin: None,
            reason: Some(format!(
                "首字「{}」({}) 與目標「{}」({}) 聲韻不合！",
                head_char, head_disp, target_char, target_disp
            )),
        }
    }

    fn collect_candidates(
        &self,
        tail_char: char,
        allow_homo: bool,
        strict_tone: bool,
        used_words: &HashSet<String>,
        current_word: &str,
    ) -> Vec<usize> {
        let mut seen_idx = HashSet::new();
        let mut out = Vec::new();

        if let Some(list) = self.by_head_char.get(&tail_char) {
            for &idx in list {
                let e = &self.entries[idx];
                if !is_playable_word(&e.word) || used_words.contains(&e.word) {
                    continue;
                }
                if seen_idx.insert(idx) {
                    out.push(idx);
                }
            }
        }

        if !allow_homo {
            return out;
        }

        let has_target_explicit = !current_word.is_empty()
            && self
                .overrides
                .get(current_word)
                .map(|ov| !ov.tail.is_empty())
                .unwrap_or(false);

        let mut target_zhs = if !current_word.is_empty() {
            self.get_word_tail_zhuyins(current_word)
        } else {
            let p = self.char_primary_zhuyin(tail_char);
            if p.is_empty() { vec![] } else { vec![p] }
        };
        if !has_target_explicit {
            for rz in self.char_all_readings(tail_char) {
                if !rz.is_empty() && !target_zhs.contains(rz) {
                    target_zhs.push(rz.clone());
                }
            }
        }

        if strict_tone {
            for tz in &target_zhs {
                if let Some(list) = self.by_exact_zhuyin.get(tz) {
                    for &idx in list {
                        if seen_idx.contains(&idx) {
                            continue;
                        }
                        let e = &self.entries[idx];
                        if used_words.contains(&e.word) {
                            continue;
                        }
                        let m = self.check_phonetic_match(
                            tail_char,
                            e.head_char,
                            true,
                            true,
                            current_word,
                            &e.word,
                        );
                        if m.r#match && seen_idx.insert(idx) {
                            out.push(idx);
                        }
                    }
                }
            }
        } else {
            let mut target_bases = Vec::new();
            for tz in &target_zhs {
                let b = base_zhuyin(tz);
                if !b.is_empty() && !target_bases.contains(&b) {
                    target_bases.push(b);
                }
            }
            for tb in &target_bases {
                if let Some(list) = self.by_base_zhuyin.get(tb) {
                    for &idx in list {
                        if seen_idx.contains(&idx) {
                            continue;
                        }
                        let e = &self.entries[idx];
                        if used_words.contains(&e.word) {
                            continue;
                        }
                        let m = self.check_phonetic_match(
                            tail_char,
                            e.head_char,
                            true,
                            false,
                            current_word,
                            &e.word,
                        );
                        if m.r#match && seen_idx.insert(idx) {
                            out.push(idx);
                        }
                    }
                }
            }
        }

        out
    }

    pub fn count_available_moves(
        &self,
        tail_char: char,
        allow_homo: bool,
        strict_tone: bool,
        used_words: &HashSet<String>,
        current_word: &str,
    ) -> MoveCounts {
        let exact_count = self
            .by_head_char
            .get(&tail_char)
            .map(|list| {
                list.iter()
                    .filter(|&&idx| {
                        let w = &self.entries[idx].word;
                        is_playable_word(w) && !used_words.contains(w)
                    })
                    .count()
            })
            .unwrap_or(0);

        let total_count = self
            .collect_candidates(tail_char, allow_homo, strict_tone, used_words, current_word)
            .len();

        MoveCounts {
            exact_count,
            total_count,
        }
    }

    pub fn is_in_game_lexicon(&self, word: &str) -> bool {
        self.word_to_idx.contains_key(word)
    }

    pub fn is_in_ruhi_core(&self, word: &str) -> bool {
        self.core_mmap.as_ref().map(|m| m.has_word(word)).unwrap_or(false)
    }

    pub fn evaluate_naturalness(&self, word: &str) -> NaturalnessReport {
        let in_game_lexicon = self.is_in_game_lexicon(word);
        let in_ruhi_core = self.is_in_ruhi_core(word);
        let is_true_pun = self.check_true_pun(word).is_some();

        let chars: Vec<char> = word.chars().collect();
        let all_cjk = !chars.is_empty() && chars.iter().all(|&c| is_cjk(c));
        let all_same_char = chars.len() >= 3 && chars.iter().all(|&c| c == chars[0]);
        let has_ontology_anchor = chars.iter().any(|&c| {
            let mut buf = [0u8; 4];
            let s = c.encode_utf8(&mut buf);
            let m = self.ontology.mask_of(s);
            m != Default::default()
        });

        let (ngram_word_logp, ngram_char_avg_logp) = if let Some(ng) = &self.ngram {
            let w_lp = ng.word_unigram_logp(word);
            let char_avg = if chars.len() >= 2 {
                let mut sum = 0.0;
                for pair in chars.windows(2) {
                    sum += ng.char_bigram_logp(pair[0], pair[1]);
                }
                Some(sum / (chars.len() - 1) as f64)
            } else {
                None
            };
            (Some(w_lp), char_avg)
        } else {
            (None, None)
        };

        let neural_avg_logp = if let Some(l2r) = &self.l2r_model {
            if chars.is_empty() {
                None
            } else {
                let raw = l2r.score_candidate("", word, self.pool.as_ref());
                Some(raw / (chars.len() as f32))
            }
        } else {
            None
        };

        let verdict = if in_game_lexicon || in_ruhi_core || is_true_pun {
            "standard".to_string()
        } else if !all_cjk || all_same_char {
            "suspicious_gibberish".to_string()
        } else {
            let neural_ok = neural_avg_logp.map(|v| v >= -5.5).unwrap_or(true);
            let ngram_ok = ngram_char_avg_logp.map(|v| v >= -4.8).unwrap_or(true);
            if neural_ok && ngram_ok {
                "natural_creative".to_string()
            } else {
                "suspicious_gibberish".to_string()
            }
        };

        NaturalnessReport {
            verdict,
            in_game_lexicon,
            in_ruhi_core,
            is_true_pun,
            ngram_word_logp,
            ngram_char_avg_logp,
            neural_avg_logp,
            has_ontology_anchor,
        }
    }

    pub fn validate_move(
        &self,
        target_char_opt: Option<char>,
        head_char_opt: Option<char>,
        allow_homo: bool,
        strict_tone: bool,
        current_word: &str,
        raw_word: &str,
        used_words: &HashSet<String>,
    ) -> ValidateResponse {
        let t0 = Instant::now();
        let word = clean_input_word(raw_word);
        let target_char = target_char_opt.or_else(|| get_tail_char(current_word)).unwrap_or('\0');
        let head_char = head_char_opt.or_else(|| get_head_char(&word)).unwrap_or('\0');

        let check = self.check_phonetic_match(
            target_char,
            head_char,
            allow_homo,
            strict_tone,
            current_word,
            &word,
        );
        let naturalness = self.evaluate_naturalness(&word);
        let true_pun = self.check_true_pun(&word);

        let tail_char = get_tail_char(&word).unwrap_or('\0');
        let mut next_used = used_words.clone();
        if !word.is_empty() {
            next_used.insert(word.clone());
        }
        let moves = if tail_char != '\0' {
            self.count_available_moves(tail_char, allow_homo, strict_tone, &next_used, &word)
        } else {
            MoveCounts {
                exact_count: 0,
                total_count: 0,
            }
        };

        let head_zhuyins = self.get_word_head_zhuyins(&word);
        let tail_zhuyins = self.get_word_tail_zhuyins(&word);

        ValidateResponse {
            source: "cloud-run-ruhi",
            word,
            check,
            in_game_lexicon: naturalness.in_game_lexicon,
            in_ruhi_core: naturalness.in_ruhi_core,
            true_pun,
            naturalness,
            moves,
            head_zhuyins,
            tail_zhuyins,
            latency_ms: (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0,
        }
    }

    fn base_literary_score(e: &LexEntry) -> i64 {
        let char_len = e.word.chars().count();
        let mut s = 0i64;
        if e.has_story {
            s += 10_000;
        }
        s += (e.weight as i64) * 5;
        if char_len >= 4 && e.has_story {
            s += 3_500;
        } else if char_len == 4 {
            s += 3_000;
        }
        s += ((e.exact_outdeg.min(40)) as i64) * 10;
        s
    }

    pub fn choose_ai_move(
        &self,
        current_word: &str,
        allow_homo: bool,
        strict_tone: bool,
        difficulty: &str,
        used_words: &HashSet<String>,
        learned_words: &[String],
    ) -> MoveResponse {
        let t0 = Instant::now();
        let tail_char = match get_tail_char(current_word) {
            Some(c) => c,
            None => {
                return MoveResponse {
                    source: "cloud-run-ruhi",
                    decision: None,
                    top_hints: vec![],
                    available_count: 0,
                    neural_reranked: false,
                    latency_ms: 0.0,
                };
            }
        };

        let cand_indices =
            self.collect_candidates(tail_char, allow_homo, strict_tone, used_words, current_word);
        let available_count = cand_indices.len();
        if cand_indices.is_empty() {
            return MoveResponse {
                source: "cloud-run-ruhi",
                decision: None,
                top_hints: vec![],
                available_count: 0,
                neural_reranked: false,
                latency_ms: (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0,
            };
        }

        // Sort all candidates by literary score desc
        let mut scored: Vec<(usize, i64)> = cand_indices
            .iter()
            .map(|&idx| (idx, Self::base_literary_score(&self.entries[idx])))
            .collect();
        scored.sort_by(|a, b| b.1.cmp(&a.1));

        // 1. Learned word counterattack priority ("學以致用：原物奉還！")
        if !learned_words.is_empty() {
            for lw in learned_words {
                if let Some(&(idx, _)) = scored.iter().find(|&&(i, _)| self.entries[i].word == *lw) {
                    let e = &self.entries[idx];
                    let top_hints = scored
                        .iter()
                        .take(4)
                        .map(|&(i, _)| {
                            let he = &self.entries[i];
                            HintEntry {
                                word: he.word.clone(),
                                tail_char: he.tail_str.clone(),
                                exact_outdeg: he.exact_outdeg,
                                weight: he.weight,
                                tag: he.tag.clone(),
                                neural_score: None,
                            }
                        })
                        .collect();
                    return MoveResponse {
                        source: "cloud-run-ruhi",
                        decision: Some(MoveDecision {
                            entry: HintEntry {
                                word: e.word.clone(),
                                tail_char: e.tail_str.clone(),
                                exact_outdeg: e.exact_outdeg,
                                weight: e.weight,
                                tag: e.tag.clone(),
                                neural_score: None,
                            },
                            strategy: "學以致用：原物奉還！".to_string(),
                        }),
                        top_hints,
                        available_count,
                        neural_reranked: false,
                        latency_ms: (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0,
                    };
                }
            }
        }

        // 2. Build difficulty tactical pool
        let pool_indices: Vec<usize> = match difficulty {
            "easy" => {
                let p: Vec<usize> = scored
                    .iter()
                    .filter(|&&(i, _)| self.entries[i].exact_outdeg >= 15)
                    .map(|&(i, _)| i)
                    .collect();
                if p.is_empty() {
                    scored.iter().map(|&(i, _)| i).collect()
                } else {
                    p
                }
            }
            "hard" => {
                let kill: Vec<usize> = scored
                    .iter()
                    .filter(|&&(i, _)| self.entries[i].exact_outdeg == 0)
                    .map(|&(i, _)| i)
                    .collect();
                if !kill.is_empty() {
                    kill
                } else {
                    let mut by_min = scored.clone();
                    by_min.sort_by(|a, b| {
                        self.entries[a.0]
                            .exact_outdeg
                            .cmp(&self.entries[b.0].exact_outdeg)
                            .then_with(|| b.1.cmp(&a.1))
                    });
                    by_min.into_iter().map(|(i, _)| i).collect()
                }
            }
            _ => {
                let p: Vec<usize> = scored
                    .iter()
                    .filter(|&&(i, _)| {
                        let d = self.entries[i].exact_outdeg;
                        (4..=20).contains(&d)
                    })
                    .map(|&(i, _)| i)
                    .collect();
                if p.is_empty() {
                    scored.iter().map(|&(i, _)| i).collect()
                } else {
                    p
                }
            }
        };

        // 3. Rerank top-16 tactical candidates using RuhI C6 Bidirectional Neural Model + N-gram
        let rerank_cap = pool_indices.len().min(16);
        let top_pool = &pool_indices[..rerank_cap];

        let mut neural_scores: Vec<Option<f32>> = vec![None; top_pool.len()];
        let mut neural_reranked = false;
        let mut combined_ranked: Vec<(usize, f64, Option<f32>)> = Vec::with_capacity(top_pool.len());

        if let Some(l2r) = &self.l2r_model {
            if top_pool.len() > 1 {
                let cand_strs: Vec<&str> = top_pool.iter().map(|&i| self.entries[i].word.as_str()).collect();
                let prefix = if current_word.is_empty() {
                    String::new()
                } else {
                    format!("{}，", current_word)
                };
                let mut l2r_cache = l2r.alloc_kv_cache();
                let mut r2l_cache = self.r2l_model.as_ref().map(|m| m.alloc_kv_cache());
                let raw_scores = score_candidates_bidirectional_fast(
                    l2r,
                    self.r2l_model.as_ref(),
                    &prefix,
                    &cand_strs,
                    &mut l2r_cache,
                    r2l_cache.as_mut(),
                    self.pool.as_ref(),
                );
                if raw_scores.len() == top_pool.len() {
                    neural_reranked = true;
                    for (pos, &s) in raw_scores.iter().enumerate() {
                        let clen = (self.entries[top_pool[pos]].word.chars().count().max(1)) as f32;
                        neural_scores[pos] = Some(s / clen);
                    }
                }
            }
        }

        for (pos, &idx) in top_pool.iter().enumerate() {
            let e = &self.entries[idx];
            let lit = Self::base_literary_score(e) as f64;
            let ng_bonus = self
                .ngram
                .as_ref()
                .map(|ng| ng.score_word_bigram(current_word, &e.word) * 180.0)
                .unwrap_or(0.0);
            let nn_bonus = neural_scores[pos].map(|ns| (ns as f64) * 350.0).unwrap_or(0.0);
            combined_ranked.push((idx, lit + ng_bonus + nn_bonus, neural_scores[pos]));
        }

        combined_ranked.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));

        let (chosen_idx, _, chosen_nn) = combined_ranked[0];
        let chosen = &self.entries[chosen_idx];
        let strategy = match difficulty {
            "easy" => format!("寬大為懷：留有 {} 步生路", chosen.exact_outdeg),
            "hard" if chosen.exact_outdeg == 0 => "💀地獄絕殺：一擊必殺！".to_string(),
            "hard" => format!("地獄壓迫：對手僅剩 {} 步生路", chosen.exact_outdeg),
            _ => {
                if neural_reranked {
                    format!("如喜神經文采共鳴：留有 {} 條活路", chosen.exact_outdeg)
                } else {
                    format!("攻守兼備：留有 {} 條活路", chosen.exact_outdeg)
                }
            }
        };

        let mut top_hints = Vec::with_capacity(4);
        for &(idx, _, ns) in combined_ranked.iter().take(4) {
            let e = &self.entries[idx];
            top_hints.push(HintEntry {
                word: e.word.clone(),
                tail_char: e.tail_str.clone(),
                exact_outdeg: e.exact_outdeg,
                weight: e.weight,
                tag: e.tag.clone(),
                neural_score: ns,
            });
        }
        if top_hints.len() < 4 {
            for &(idx, _) in &scored {
                if top_hints.len() >= 4 {
                    break;
                }
                let e = &self.entries[idx];
                if !top_hints.iter().any(|h| h.word == e.word) {
                    top_hints.push(HintEntry {
                        word: e.word.clone(),
                        tail_char: e.tail_str.clone(),
                        exact_outdeg: e.exact_outdeg,
                        weight: e.weight,
                        tag: e.tag.clone(),
                        neural_score: None,
                    });
                }
            }
        }

        MoveResponse {
            source: "cloud-run-ruhi",
            decision: Some(MoveDecision {
                entry: HintEntry {
                    word: chosen.word.clone(),
                    tail_char: chosen.tail_str.clone(),
                    exact_outdeg: chosen.exact_outdeg,
                    weight: chosen.weight,
                    tag: chosen.tag.clone(),
                    neural_score: chosen_nn,
                },
                strategy,
            }),
            top_hints,
            available_count,
            neural_reranked,
            latency_ms: (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0,
        }
    }

    pub fn lookup_word(&self, raw_word: &str, allow_homo: bool, strict_tone: bool) -> LookupResponse {
        let word = clean_input_word(raw_word);
        let in_game_lexicon = self.is_in_game_lexicon(&word);
        let in_ruhi_core = self.is_in_ruhi_core(&word);
        let head_zhuyins = self.get_word_head_zhuyins(&word);
        let tail_zhuyins = self.get_word_tail_zhuyins(&word);
        let story = self.stories.get(&word).cloned();
        let true_pun = self.check_true_pun(&word);

        let pinyin = story
            .as_ref()
            .map(|s| s.pinyin.clone())
            .filter(|p| !p.is_empty())
            .unwrap_or_else(|| {
                word.chars()
                    .filter_map(|c| self.zhuyin_map.get(&c).map(|i| i.pinyin.as_str()))
                    .filter(|p| !p.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ")
            });

        let moves = if let Some(tc) = get_tail_char(&word) {
            let mut used = HashSet::new();
            used.insert(word.clone());
            self.count_available_moves(tc, allow_homo, strict_tone, &used, &word)
        } else {
            MoveCounts {
                exact_count: 0,
                total_count: 0,
            }
        };

        LookupResponse {
            source: "cloud-run-ruhi",
            word,
            in_game_lexicon,
            in_ruhi_core,
            head_zhuyins,
            tail_zhuyins,
            pinyin,
            story,
            true_pun,
            moves,
        }
    }
}
