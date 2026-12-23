// SPDX-License-Identifier: Apache-2.0
// ruhi-core/src/router/neural_reranker.rs — v1.0 神經重排序二進位 IPC 用戶端與 15 ms 硬逾時回退管理器
//
// 依據 docs/RUHI_V1_NEURAL_RERANKER_SPEC.md 實作：
// - 以全域 OnceLock 旁表管理選配狀態與連線退避，嚴格維持 RuhiEngine / TransitionEngine / RuhiTextService 二進位佈局不變；
// - 預設關閉；開啟時透過 Windows Named Pipe (FILE_FLAG_OVERLAPPED + 15 ms 硬逾時) 查詢 ruhi_reranker.exe，
//   服務未啟動或逾時立即靜默回退原 Viterbi / Discourse 結果，並進入 2,000 ms 失敗退避快取；
// - 另支援 `in_process_model` 供 `ruhi_eval --neural-rerank` 零 IPC 執行純 Rust INT8 全量基準評估。

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::{Duration, Instant};

pub use super::glmb::ProbeSlotPosResult;
use super::lattice::LatticeNode;
use super::rlnm::{RlnmKvCache, RlnmLowRankAdapter, RlnmModel, RlnmNeuralFactorPack, RlnmThreadPool};

pub const DEFAULT_PIPE_NAME: &str = r"\\.\pipe\RuhI_NeuralReranker_v1";
pub const SINGLETON_MUTEX_NAME: &str = r"Local\RuhI_NeuralReranker_Singleton_v1";
pub const REQ_MAGIC: &[u8; 4] = b"RNQ1";
pub const RESP_MAGIC: &[u8; 4] = b"RNR1";
pub const REQ_MAGIC_PROBE: &[u8; 4] = b"RNP1";
pub const RESP_MAGIC_PROBE: &[u8; 4] = b"RNP2";
pub const REQ_MAGIC_BISEM_CRITIC: &[u8; 4] = b"RNC1";
pub const RESP_MAGIC_BISEM_CRITIC: &[u8; 4] = b"RNC2";
pub const MAX_IPC_FRAME_BYTES: usize = 1_048_576;
const CONNECT_FAIL_BACKOFF_MS: u64 = 2_000;
const SPAWN_COOLDOWN_SECS: u64 = 30;
pub const MAX_CROSS_SENTENCE_PREFIX_CHARS: usize = 96;
const MAX_TRACKED_CONTEXT_ENGINES: usize = 64;
pub const DEFAULT_R2L_WEIGHT_COLD: f32 = 0.50;
pub const DEFAULT_R2L_WEIGHT_WITH_PREFIX: f32 = 0.35;
pub const DEFAULT_BIDIR_DISAGREE_DAMP: f32 = 0.50;
pub const MAX_R2L_CANDS: usize = 8;
pub const MAX_R2L_TRIE_NODES: usize = 120;
pub const DEFAULT_MAX_TRIE_NODES: usize = 200;

#[inline]
pub fn r2l_blend_weight(prefix: &str) -> f32 {
    if prefix.is_empty() {
        DEFAULT_R2L_WEIGHT_COLD
    } else {
        DEFAULT_R2L_WEIGHT_WITH_PREFIX
    }
}

/// 依 `top1_scores` 計算雙向加權與方向分歧阻尼（L2R 與 R2L 對勝負方向相反時以 `DEFAULT_BIDIR_DISAGREE_DAMP` 收斂）
#[inline]
pub fn blend_bidirectional_score(
    sl: f32,
    sr: f32,
    top1_scores: Option<(f32, f32)>,
    w: f32,
) -> f32 {
    let mut comb = (1.0 - w) * sl + w * sr;
    if let Some((sl0, sr0)) = top1_scores {
        if (sl - sl0) * (sr - sr0) < 0.0 {
            let comb0 = (1.0 - w) * sl0 + w * sr0;
            comb = comb0 + DEFAULT_BIDIR_DISAGREE_DAMP * (comb - comb0);
        }
    }
    comb
}

pub fn resolve_sibling_r2l_model_path(l2r_path: &std::path::Path) -> Option<std::path::PathBuf> {
    let p = l2r_path.parent()?.join("rlnm_zh_tw_r2l.bin");
    p.is_file().then_some(p)
}

/// 依主模型路徑探尋同目錄對應之雙向語意分析師 `bisem_zh_tw.glmb` 模型檔。
pub fn resolve_sibling_bisem_model_path(l2r_path: &std::path::Path) -> Option<std::path::PathBuf> {
    let p = l2r_path.parent()?.join("bisem_zh_tw.glmb");
    p.is_file().then_some(p)
}

/// 依 L2R 因子包路徑自動探尋同目錄對應之 `_r2l` 因子包（支援 `.glmf` 與 `.rlna`）。
pub fn resolve_sibling_r2l_factors_path(l2r_factors: &std::path::Path) -> Option<std::path::PathBuf> {
    let stem = l2r_factors.file_stem()?.to_str()?;
    let ext = l2r_factors.extension()?.to_str()?;
    if stem.ends_with("_r2l") {
        return None;
    }
    let cand = l2r_factors
        .parent()?
        .join(format!("{}_r2l.{}", stem, ext));
    cand.is_file().then_some(cand)
}

/// 依 `prefix` 與 Top-1 候選句自動計算層構式因子包（Layer 1 語系 + Layer 2 領域 + Layer 3 個人）之啟動索引與係數。
pub fn route_factor_weights(
    prefix: &str,
    cands: &[&str],
    pack: &RlnmNeuralFactorPack,
) -> Vec<(usize, f32)> {
    const KW_TECH: &[&str] = &[
        "系統", "程式", "軟體", "硬體", "架構", "演算法", "模型", "資料", "網路", "伺服器",
        "晶片", "記憶體", "介面", "運算", "編譯", "模組", "效能", "引擎", "測試", "版本",
        "開發", "檔案", "技術", "工程", "科學", "向量", "矩陣", "語法", "量子", "人工",
    ];
    const KW_CIVIC: &[&str] = &[
        "政府", "行政", "立法", "政策", "法案", "法律", "法院", "憲法", "選舉", "制度",
        "社會", "經濟", "金融", "市場", "貿易", "國際", "外交", "國防", "教育", "醫療",
        "公共", "財政", "預算", "企業", "統計", "新聞", "國家", "人民", "機構",
    ];
    const KW_LIT: &[&str] = &[
        "心中", "內心", "靈魂", "命運", "孤獨", "溫柔", "微笑", "眼淚", "記憶", "時光",
        "歲月", "天空", "微風", "月光", "風景", "森林", "大海", "季節", "春天", "故事",
        "小說", "散文", "文學", "藝術", "音樂", "人生", "宇宙", "彷彿", "夜晚", "眼睛",
    ];

    if pack.factors.is_empty() {
        return Vec::new();
    }
    let top1 = cands.first().copied().unwrap_or("");
    let mut ascii_alpha = 0usize;
    let mut cjk_cnt = 0usize;
    for ch in prefix.chars().chain(top1.chars()) {
        if ch.is_ascii_alphabetic() {
            ascii_alpha += 1;
        } else if ('\u{4E00}'..='\u{9FFF}').contains(&ch) {
            cjk_cnt += 1;
        }
    }
    let latin_ratio = (ascii_alpha as f32) / ((ascii_alpha + cjk_cnt).max(1) as f32);
    let has_mixed_en = ascii_alpha >= 3 || latin_ratio >= 0.08;

    let count_hits = |kws: &[&str]| -> usize {
        kws.iter()
            .filter(|&&kw| prefix.contains(kw) || top1.contains(kw))
            .count()
    };
    let h_tech = count_hits(KW_TECH);
    let h_civic = count_hits(KW_CIVIC);
    let h_lit = count_hits(KW_LIT);
    let active_domain = if h_tech > h_civic && h_tech > h_lit && h_tech >= 1 {
        Some("tech")
    } else if h_civic > h_tech && h_civic > h_lit && h_civic >= 1 {
        Some("civic")
    } else if h_lit > h_tech && h_lit > h_civic && h_lit >= 1 {
        Some("lit")
    } else {
        None
    };

    let mut out = Vec::new();
    for (idx, f) in pack.factors.iter().enumerate() {
        if f.default_alpha == 0.0 {
            continue;
        }
        let id_low = f.id.to_ascii_lowercase();
        let kind_low = f.kind.to_ascii_lowercase();
        let keep = if kind_low == "user_continual"
            || id_low == "core"
            || id_low.ends_with("::core")
            || id_low == "lang::zh_tw"
        {
            true
        } else if id_low.contains("zh_en") || id_low.contains("mixed") {
            has_mixed_en
        } else if id_low.contains("tech") {
            active_domain == Some("tech")
        } else if id_low.contains("civic") {
            active_domain == Some("civic")
        } else if id_low.contains("lit") {
            active_domain == Some("lit")
        } else {
            false
        };
        if keep {
            out.push((idx, f.default_alpha));
        }
    }
    out
}

/// 解析 Unix Domain Socket 路徑（以 `/` 開頭供測試隔離使用；否則優先取 `RUHI_RERANKER_SOCKET` 隨身隔離覆寫、非空且存在之 `XDG_RUNTIME_DIR`，回退至 `std::env::temp_dir()`）
pub fn resolve_unix_socket_path(pipe_name: &str) -> std::path::PathBuf {
    if pipe_name.starts_with('/') {
        return std::path::PathBuf::from(pipe_name);
    }
    if let Ok(sock) = std::env::var("RUHI_RERANKER_SOCKET") {
        let trimmed = sock.trim();
        if !trimmed.is_empty() {
            return std::path::PathBuf::from(trimmed);
        }
    }
    if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") {
        if !dir.is_empty() {
            let p = std::path::PathBuf::from(dir);
            if p.is_dir() {
                return p.join("ruhi_neural_reranker_v1.sock");
            }
        }
    }
    std::env::temp_dir().join("ruhi_neural_reranker_v1.sock")
}

/// 雙向（L2R + R2L）前綴／後綴 Trie 級聯評分與前文自適應混合（Top-8 / 120-Node R2L 級聯）
pub fn score_candidates_bidirectional(
    l2r: &RlnmModel,
    r2l: Option<&RlnmModel>,
    prefix: &str,
    cands: &[&str],
    l2r_cache: &mut RlnmKvCache,
    r2l_cache: Option<&mut RlnmKvCache>,
    pool: Option<&RlnmThreadPool>,
) -> Vec<f32> {
    score_candidates_bidirectional_impl(l2r, r2l, prefix, cands, l2r_cache, r2l_cache, pool, false)
}

/// 快速雙向評分（L2R 與 R2L 皆啟用共用無分歧主幹 LM-Head 免算剪枝，嚴格保持候選相對分數差與排序不變）
pub fn score_candidates_bidirectional_fast(
    l2r: &RlnmModel,
    r2l: Option<&RlnmModel>,
    prefix: &str,
    cands: &[&str],
    l2r_cache: &mut RlnmKvCache,
    r2l_cache: Option<&mut RlnmKvCache>,
    pool: Option<&RlnmThreadPool>,
) -> Vec<f32> {
    score_candidates_bidirectional_impl(l2r, r2l, prefix, cands, l2r_cache, r2l_cache, pool, true)
}

/// 共用雙向（L2R + Top-8 R2L 級聯）評分主幹，供 CPU SIMD 與 GPU Compute 後端共用。
pub fn score_candidates_bidirectional_with_fn<FL, FR>(
    has_r2l: bool,
    prefix: &str,
    cands: &[&str],
    score_l2r: FL,
    score_r2l: FR,
) -> Result<Vec<f32>, String>
where
    FL: FnOnce(&str, &[&str]) -> Result<Vec<f32>, String>,
    FR: FnOnce(&[&str]) -> Result<Vec<f32>, String>,
{
    let l2r_scores = score_l2r(prefix, cands)?;
    if !has_r2l || cands.is_empty() {
        return Ok(l2r_scores);
    }

    let mut prio_indices: Vec<usize> = Vec::with_capacity(cands.len().min(MAX_R2L_CANDS));
    prio_indices.push(0);
    let mut rest_indices: Vec<usize> = (1..cands.len()).collect();
    rest_indices.sort_by(|&a, &b| {
        let sa = l2r_scores[a];
        let sb = l2r_scores[b];
        match (sa.is_finite(), sb.is_finite()) {
            (true, true) => sb
                .partial_cmp(&sa)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.cmp(&b)),
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
            (false, false) => a.cmp(&b),
        }
    });
    for idx in rest_indices {
        if prio_indices.len() >= MAX_R2L_CANDS {
            break;
        }
        prio_indices.push(idx);
    }

    let rev_prio_owned: Vec<String> = prio_indices
        .iter()
        .map(|&idx| cands[idx].chars().rev().collect())
        .collect();
    let rev_prio_refs: Vec<&str> = rev_prio_owned.iter().map(|s| s.as_str()).collect();
    let (selected_sub_indices, _) =
        select_candidates_with_trie_budget("", &rev_prio_refs, MAX_R2L_TRIE_NODES);
    if selected_sub_indices.is_empty() {
        return Ok(l2r_scores);
    }
    let rev_budget_refs: Vec<&str> = selected_sub_indices
        .iter()
        .map(|&sub_idx| rev_prio_refs[sub_idx])
        .collect();
    let r2l_sub_scores = score_r2l(&rev_budget_refs)?;

    let mut r2l_by_cand: Vec<Option<f32>> = vec![None; cands.len()];
    let mut delta_sum: f64 = 0.0;
    let mut delta_count: usize = 0;
    for (&sub_idx, &s_r2l) in selected_sub_indices.iter().zip(r2l_sub_scores.iter()) {
        let cand_idx = prio_indices[sub_idx];
        let s_l2r = l2r_scores[cand_idx];
        if s_r2l.is_finite() && s_l2r.is_finite() {
            r2l_by_cand[cand_idx] = Some(s_r2l);
            delta_sum += (s_r2l - s_l2r) as f64;
            delta_count += 1;
        }
    }
    let mean_delta: f32 = if delta_count > 0 {
        (delta_sum / delta_count as f64) as f32
    } else {
        0.0
    };

    let w = r2l_blend_weight(prefix);
    let top1_scores = match (l2r_scores.first().copied(), r2l_by_cand.first().copied().flatten()) {
        (Some(sl0), Some(sr0)) if sl0.is_finite() => Some((sl0, sr0)),
        _ => None,
    };
    Ok(l2r_scores
        .into_iter()
        .enumerate()
        .map(|(idx, sl)| {
            if !sl.is_finite() {
                sl
            } else if let Some(sr) = r2l_by_cand[idx] {
                let anchor = if idx > 0 { top1_scores } else { None };
                blend_bidirectional_score(sl, sr, anchor, w)
            } else {
                sl + w * mean_delta
            }
        })
        .collect())
}

fn score_candidates_bidirectional_impl(
    l2r: &RlnmModel,
    r2l: Option<&RlnmModel>,
    prefix: &str,
    cands: &[&str],
    l2r_cache: &mut RlnmKvCache,
    r2l_cache: Option<&mut RlnmKvCache>,
    pool: Option<&RlnmThreadPool>,
    fast_relative: bool,
) -> Vec<f32> {
    let has_r2l = r2l.is_some() && r2l_cache.is_some();
    score_candidates_bidirectional_with_fn(
        has_r2l,
        prefix,
        cands,
        |p, cs| {
            Ok(if fast_relative {
                l2r.score_candidates_trie_fast_relative(p, cs, l2r_cache, pool)
            } else {
                l2r.score_candidates_trie(p, cs, l2r_cache, pool)
            })
        },
        |rev_cs| {
            if let (Some(r2l_m), Some(r2l_c)) = (r2l, r2l_cache) {
                Ok(if fast_relative {
                    r2l_m.score_candidates_trie_fast_relative("", rev_cs, r2l_c, pool)
                } else {
                    r2l_m.score_candidates_trie("", rev_cs, r2l_c, pool)
                })
            } else {
                Ok(Vec::new())
            }
        },
    )
    .unwrap_or_else(|_| vec![0.0; cands.len()])
}

#[derive(Debug, Clone)]
pub struct NeuralRerankerConfig {
    pub enabled: bool,
    pub lambda: f64,
    pub timeout_ms: u16,
    pub pipe_name: String,
    pub min_syllables: usize,
    pub score_margin: f64,
    pub max_trie_nodes: usize,
}

impl Default for NeuralRerankerConfig {
    fn default() -> Self {
        let env_enabled = std::env::var("RUHI_NEURAL_RERANK")
            .map(|v| matches!(v.trim(), "1" | "true" | "TRUE" | "yes"))
            .unwrap_or(false);
        Self {
            enabled: env_enabled,
            lambda: 4.5,
            timeout_ms: 35,
            pipe_name: DEFAULT_PIPE_NAME.to_string(),
            min_syllables: 4,
            score_margin: 25.0,
            max_trie_nodes: DEFAULT_MAX_TRIE_NODES,
        }
    }
}

struct RuntimeState {
    cfg: NeuralRerankerConfig,
    in_process_model: Option<Arc<RlnmModel>>,
    in_process_r2l_model: Option<Arc<RlnmModel>>,
    in_process_bisem_model: Option<Arc<super::glmb::GlmbModel>>,
    in_process_bisem_weight: f32,
    in_process_loaded_dir: Option<std::path::PathBuf>,
    in_process_pool: Option<Arc<RlnmThreadPool>>,
    in_process_factors: Option<Arc<RlnmNeuralFactorPack>>,
    in_process_r2l_factors: Option<Arc<RlnmNeuralFactorPack>>,
    last_pipe_failure: Option<Instant>,
    exe_path: Option<std::path::PathBuf>,
    model_path: Option<std::path::PathBuf>,
    last_spawn_attempt: Option<Instant>,
}

static STATE: OnceLock<RwLock<RuntimeState>> = OnceLock::new();
static ENGINE_COMMITTED_CONTEXT: OnceLock<RwLock<HashMap<usize, String>>> = OnceLock::new();
static NEXT_REQ_ID: AtomicU64 = AtomicU64::new(1);

thread_local! {
    static TLS_INPROC_CACHES: RefCell<HashMap<usize, RlnmKvCache>> = RefCell::new(HashMap::new());
    static TLS_INPROC_R2L_CACHES: RefCell<HashMap<usize, RlnmKvCache>> = RefCell::new(HashMap::new());
    static TLS_SCOPED_PREFIX: RefCell<Option<String>> = const { RefCell::new(None) };
}

fn context_map() -> &'static RwLock<HashMap<usize, String>> {
    ENGINE_COMMITTED_CONTEXT.get_or_init(|| RwLock::new(HashMap::new()))
}

fn trim_last_chars(s: &str, max_chars: usize) -> String {
    let total = s.chars().count();
    if total <= max_chars {
        s.to_string()
    } else {
        s.chars().skip(total - max_chars).collect()
    }
}

/// 依字元邊界去重疊合併 `a`（既有長前文）與 `b`（最近單詞），並裁切至最多 `max_chars` 字
fn merge_prefix_with_overlap(a: &str, b: &str, max_chars: usize) -> String {
    if a.is_empty() {
        return trim_last_chars(b, max_chars);
    }
    if b.is_empty() || a.ends_with(b) {
        return trim_last_chars(a, max_chars);
    }
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    let max_k = a_chars.len().min(b_chars.len());
    let mut overlap = 0usize;
    for k in (1..=max_k).rev() {
        if a_chars[a_chars.len() - k..] == b_chars[..k] {
            overlap = k;
            break;
        }
    }
    let mut merged = String::with_capacity(a.len() + b.len());
    merged.push_str(a);
    for &ch in &b_chars[overlap..] {
        merged.push(ch);
    }
    trim_last_chars(&merged, max_chars)
}

/// 紀錄 `engine_id` 剛送出的跨句前文（旁表維持 `RuhiEngine` ABI 不變；連續換行／段落清空時重置）
pub fn push_committed_context(engine_id: usize, text: &str) {
    let is_para_break = text.contains("\n\n")
        || text.contains("\r\n\r\n")
        || (text.trim().is_empty() && (text.contains('\n') || text.contains('\r')));
    let Ok(mut map) = context_map().write() else {
        return;
    };
    if is_para_break {
        map.remove(&engine_id);
        return;
    }
    let clean: String = text
        .chars()
        .filter(|&c| !c.is_control() && c != '\t')
        .collect();
    if clean.is_empty() {
        return;
    }
    if !map.contains_key(&engine_id) && map.len() >= MAX_TRACKED_CONTEXT_ENGINES {
        map.clear();
    }
    let entry = map.entry(engine_id).or_default();
    let merged = if entry.ends_with(&clean) {
        trim_last_chars(entry, MAX_CROSS_SENTENCE_PREFIX_CHARS)
    } else {
        merge_prefix_with_overlap(entry, &clean, MAX_CROSS_SENTENCE_PREFIX_CHARS)
    };
    *entry = merged;
}

/// 正規化宿主端回傳之游標前文字：統一換行、僅保留最後一個空白行（段落分隔）之後的內容、去除控制字元與 Tab，並裁切至最後 `MAX_CROSS_SENTENCE_PREFIX_CHARS` 字元。
pub fn normalize_surrounding_prefix_text(text: &str) -> String {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    let start_idx = lines
        .iter()
        .rposition(|line| line.trim().is_empty())
        .map(|i| i + 1)
        .unwrap_or(0);
    let after_para = lines[start_idx..].join("");
    let clean: String = after_para
        .chars()
        .filter(|&c| !c.is_control() && c != '\t')
        .collect();
    trim_last_chars(&clean, MAX_CROSS_SENTENCE_PREFIX_CHARS)
}

/// 直接設定 `engine_id` 的跨句前文快照（供 Windows TSF、Linux IBus／Fcitx5 與 Android IME 等宿主端讀取游標前文字後同步；空白或段落分隔後無內容時移除）
pub fn set_committed_context(engine_id: usize, text: &str) {
    let Ok(mut map) = context_map().write() else {
        return;
    };
    let clean = normalize_surrounding_prefix_text(text);
    if clean.trim().is_empty() {
        map.remove(&engine_id);
        return;
    }
    if !map.contains_key(&engine_id) && map.len() >= MAX_TRACKED_CONTEXT_ENGINES {
        map.clear();
    }
    map.insert(engine_id, clean);
}

pub fn clear_committed_context(engine_id: usize) {
    if let Ok(mut map) = context_map().write() {
        map.remove(&engine_id);
    }
}

pub fn get_committed_context(engine_id: usize) -> Option<String> {
    context_map()
        .read()
        .ok()
        .and_then(|m| m.get(&engine_id).cloned())
        .filter(|s| !s.is_empty())
}

/// 執行緒區域 RAII 前文守衛，使 `viterbi.rs` 透過現行介面自動取得跨句前文而不更動公開簽章
pub struct ScopedContextPrefix {
    prev: Option<String>,
}

impl ScopedContextPrefix {
    pub fn for_engine(engine_id: usize) -> Self {
        Self::with_prefix(get_committed_context(engine_id).as_deref())
    }

    pub fn for_engine_with_pending(engine_id: usize, pending_left: Option<&str>) -> Self {
        let engine_ctx = get_committed_context(engine_id);
        let merged = match (
            engine_ctx.as_deref().filter(|s| !s.is_empty()),
            pending_left.filter(|s| !s.is_empty()),
        ) {
            (Some(ec), Some(pl)) => Some(merge_prefix_with_overlap(
                ec,
                pl,
                MAX_CROSS_SENTENCE_PREFIX_CHARS,
            )),
            (Some(ec), None) => Some(trim_last_chars(ec, MAX_CROSS_SENTENCE_PREFIX_CHARS)),
            (None, Some(pl)) => Some(trim_last_chars(pl, MAX_CROSS_SENTENCE_PREFIX_CHARS)),
            (None, None) => None,
        };
        Self::with_prefix(merged.as_deref())
    }

    pub fn with_prefix(prefix: Option<&str>) -> Self {
        let next = prefix
            .map(|s| trim_last_chars(s, MAX_CROSS_SENTENCE_PREFIX_CHARS))
            .filter(|s| !s.is_empty());
        let prev = TLS_SCOPED_PREFIX.with(|cell| cell.borrow_mut().replace(next.unwrap_or_default()));
        if TLS_SCOPED_PREFIX.with(|cell| cell.borrow().as_deref() == Some("")) {
            TLS_SCOPED_PREFIX.with(|cell| *cell.borrow_mut() = None);
        }
        Self { prev }
    }
}

/// 組合執行緒區域跨句前文與緊鄰前詞（供語篇重排與神經重排共用，維持最多 48 字）
pub fn effective_context_prefix(prefix_word: Option<&str>) -> String {
    let scoped = TLS_SCOPED_PREFIX.with(|cell| cell.borrow().clone());
    match scoped.as_deref() {
        Some(sc) if !sc.is_empty() => merge_prefix_with_overlap(
            sc,
            prefix_word.unwrap_or(""),
            MAX_CROSS_SENTENCE_PREFIX_CHARS,
        ),
        _ => prefix_word.unwrap_or("").to_string(),
    }
}

impl Drop for ScopedContextPrefix {
    fn drop(&mut self) {
        let prev = self.prev.take();
        TLS_SCOPED_PREFIX.with(|cell| {
            *cell.borrow_mut() = prev;
        });
    }
}

fn state() -> &'static RwLock<RuntimeState> {
    STATE.get_or_init(|| {
        RwLock::new(RuntimeState {
            cfg: NeuralRerankerConfig::default(),
            in_process_model: None,
            in_process_r2l_model: None,
            in_process_bisem_model: None,
            in_process_bisem_weight: 0.08,
            in_process_loaded_dir: None,
            in_process_pool: None,
            in_process_factors: None,
            in_process_r2l_factors: None,
            last_pipe_failure: None,
            exe_path: None,
            model_path: None,
            last_spawn_attempt: None,
        })
    })
}

pub fn set_sidecar_paths(
    exe_path: Option<std::path::PathBuf>,
    model_path: Option<std::path::PathBuf>,
) {
    if let Ok(mut g) = state().write() {
        g.exe_path = exe_path;
        g.model_path = model_path;
    }
}

pub fn is_sidecar_running() -> bool {
    win_pipe_client::is_singleton_mutex_present()
}

pub fn ensure_sidecar_running_async() -> bool {
    let (enabled, exe_opt, model_opt, in_cooldown) = match state().read() {
        Ok(g) => {
            let cooldown = g
                .last_spawn_attempt
                .is_some_and(|t| t.elapsed() < Duration::from_secs(SPAWN_COOLDOWN_SECS));
            (g.cfg.enabled, g.exe_path.clone(), g.model_path.clone(), cooldown)
        }
        Err(_) => return false,
    };
    if !enabled {
        return false;
    }
    let (Some(exe), Some(model)) = (exe_opt, model_opt) else {
        return false;
    };
    if !exe.is_file() || !model.is_file() {
        return false;
    }
    if is_sidecar_running() {
        return true;
    }
    if in_cooldown {
        return false;
    }
    {
        let Ok(mut g) = state().write() else {
            return false;
        };
        if let Some(t) = g.last_spawn_attempt {
            if t.elapsed() < Duration::from_secs(SPAWN_COOLDOWN_SECS) {
                return false;
            }
        }
        g.last_spawn_attempt = Some(Instant::now());
    }
    win_pipe_client::spawn_windowless_sidecar(&exe, &model)
}

pub fn set_runtime_config(enabled: bool, lambda: f64, timeout_ms: u16) {
    if let Ok(mut g) = state().write() {
        g.cfg.enabled = enabled;
        g.cfg.lambda = lambda.clamp(0.0, 10.0);
        g.cfg.timeout_ms = timeout_ms.clamp(1, 500);
        if enabled {
            g.last_pipe_failure = None;
        }
    }
}

pub fn set_pipe_name_for_test(pipe_name: &str) {
    if let Ok(mut g) = state().write() {
        g.cfg.pipe_name = pipe_name.to_string();
        g.last_pipe_failure = None;
    }
}

pub fn set_in_process_model(model: Option<Arc<RlnmModel>>, lambda: f64) {
    if let Ok(mut g) = state().write() {
        g.cfg.enabled = model.is_some();
        g.cfg.lambda = lambda.clamp(0.0, 10.0);
        if model.is_none() {
            g.in_process_r2l_model = None;
            g.in_process_bisem_model = None;
            g.in_process_loaded_dir = None;
            g.in_process_pool = None;
            g.in_process_factors = None;
            g.in_process_r2l_factors = None;
        }
        g.in_process_model = model;
        g.last_pipe_failure = None;
    }
}

pub fn set_in_process_bisem_model(
    model: Option<Arc<super::glmb::GlmbModel>>,
    weight: f32,
) {
    if let Ok(mut g) = state().write() {
        g.in_process_bisem_model = model;
        g.in_process_bisem_weight = if weight.is_finite() {
            weight.clamp(0.0, 1.0)
        } else {
            0.08
        };
    }
}

/// 依本機資料目錄載入或卸載純行程內雙專家 GLMs（`rlnm_zh_tw.bin` + 選配 `rlnm_zh_tw_r2l.bin` / `bisem_zh_tw.glmb`），
/// 供行動裝置（Android ARM64 NEON）免 IPC 側車執行；缺檔或讀取失敗一律靜默停用並回傳 `false`。
pub fn configure_in_process_from_data_dir(
    data_dir: &std::path::Path,
    enabled: bool,
    lambda: f64,
    bisem_weight: f32,
    force_reload: bool,
) -> bool {
    let clamped_lambda = if lambda.is_finite() {
        lambda.clamp(0.0, 10.0)
    } else {
        4.5
    };
    let clamped_bisem_w = if bisem_weight.is_finite() {
        bisem_weight.clamp(0.0, 1.0)
    } else {
        0.08
    };
    if !enabled {
        if let Ok(mut g) = state().write() {
            g.cfg.enabled = false;
            g.cfg.lambda = clamped_lambda;
            g.in_process_model = None;
            g.in_process_r2l_model = None;
            g.in_process_bisem_model = None;
            g.in_process_bisem_weight = clamped_bisem_w;
            g.in_process_loaded_dir = None;
            g.in_process_pool = None;
            g.in_process_factors = None;
            g.in_process_r2l_factors = None;
            g.last_pipe_failure = None;
        }
        return false;
    }

    if !force_reload {
        if let Ok(mut g) = state().write() {
            if g.in_process_loaded_dir.as_deref() == Some(data_dir) && g.in_process_model.is_some() {
                g.cfg.enabled = true;
                g.cfg.lambda = clamped_lambda;
                g.in_process_bisem_weight = clamped_bisem_w;
                if clamped_bisem_w <= 0.0 {
                    g.in_process_bisem_model = None;
                }
                if g.in_process_pool.is_none() {
                    let n_threads = std::thread::available_parallelism()
                        .map(|n| n.get())
                        .unwrap_or(4)
                        .clamp(2, 4);
                    g.in_process_pool = Some(Arc::new(RlnmThreadPool::new(n_threads)));
                }
                #[cfg(target_os = "android")]
                {
                    g.cfg.max_trie_nodes = g.cfg.max_trie_nodes.min(48);
                }
                return true;
            }
        }
    }

    let l2r_path = data_dir.join("rlnm_zh_tw.bin");
    let l2r_model = match RlnmModel::open(&l2r_path) {
        Ok(m) => Arc::new(m),
        Err(_) => {
            if let Ok(mut g) = state().write() {
                g.cfg.enabled = false;
                g.in_process_model = None;
                g.in_process_r2l_model = None;
                g.in_process_bisem_model = None;
                g.in_process_loaded_dir = None;
                g.in_process_pool = None;
            }
            return false;
        }
    };
    let r2l_path = data_dir.join("rlnm_zh_tw_r2l.bin");
    let r2l_model = if r2l_path.is_file() {
        RlnmModel::open(&r2l_path).ok().map(Arc::new)
    } else {
        None
    };
    let bisem_path = data_dir.join("bisem_zh_tw.glmb");
    let bisem_model = if clamped_bisem_w > 0.0 && bisem_path.is_file() {
        super::glmb::GlmbModel::open(&bisem_path).ok().map(Arc::new)
    } else {
        None
    };

    if let Ok(mut g) = state().write() {
        g.cfg.enabled = true;
        g.cfg.lambda = clamped_lambda;
        g.in_process_model = Some(l2r_model);
        g.in_process_r2l_model = r2l_model;
        g.in_process_bisem_model = bisem_model;
        g.in_process_bisem_weight = clamped_bisem_w;
        g.in_process_loaded_dir = Some(data_dir.to_path_buf());
        if g.in_process_pool.is_none() {
            let n_threads = std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(4)
                .clamp(2, 4);
            g.in_process_pool = Some(Arc::new(RlnmThreadPool::new(n_threads)));
        }
        #[cfg(target_os = "android")]
        {
            g.cfg.max_trie_nodes = g.cfg.max_trie_nodes.min(48);
        }
        g.in_process_factors = None;
        g.in_process_r2l_factors = None;
        g.last_pipe_failure = None;
        true
    } else {
        false
    }
}

fn select_top_inproc_bisem_indices(scores: &[f32]) -> Vec<usize> {
    const INPROC_BISEM_MAX_CANDS: usize = 4;
    let mut rest: Vec<usize> = (1..scores.len()).collect();
    rest.sort_by(|&a, &b| {
        scores[b]
            .partial_cmp(&scores[a])
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.cmp(&b))
    });
    let mut kept = Vec::with_capacity(scores.len().min(INPROC_BISEM_MAX_CANDS));
    kept.push(0);
    for idx in rest {
        if kept.len() >= INPROC_BISEM_MAX_CANDS {
            break;
        }
        kept.push(idx);
    }
    kept
}

pub fn set_in_process_r2l_model(model: Option<Arc<RlnmModel>>) {
    if let Ok(mut g) = state().write() {
        g.in_process_r2l_model = model;
    }
}

pub fn set_in_process_factors(
    l2r: Option<Arc<RlnmNeuralFactorPack>>,
    r2l: Option<Arc<RlnmNeuralFactorPack>>,
) {
    if let Ok(mut g) = state().write() {
        g.in_process_factors = l2r;
        g.in_process_r2l_factors = r2l;
    }
}

pub fn set_tuning_overrides(score_margin: Option<f64>, max_trie_nodes: Option<usize>) {
    if let Ok(mut g) = state().write() {
        if let Some(m) = score_margin {
            g.cfg.score_margin = m.clamp(0.0, 200.0);
        }
        if let Some(n) = max_trie_nodes {
            g.cfg.max_trie_nodes = n.clamp(2, 4096);
        }
    }
}

pub fn current_config() -> NeuralRerankerConfig {
    state()
        .read()
        .map(|g| g.cfg.clone())
        .unwrap_or_default()
}

#[inline]
pub fn is_enabled() -> bool {
    if let Ok(g) = state().read() {
        g.cfg.enabled
    } else {
        false
    }
}

#[inline]
pub fn is_enabled_for_syllables(n_syllables: usize) -> bool {
    if let Ok(g) = state().read() {
        g.cfg.enabled && n_syllables >= g.cfg.min_syllables
    } else {
        false
    }
}

/// 編碼含 4-byte 小端長度前綴之 `RNQ1` 請求幀
pub fn encode_request(req_id: u64, timeout_ms: u16, prefix: &str, cands: &[&str]) -> Vec<u8> {
    let pref_bytes = prefix.as_bytes();
    let pref_len = pref_bytes.len().min(u16::MAX as usize);
    let k = cands.len().min(u16::MAX as usize);

    let mut payload = Vec::with_capacity(16 + pref_len + k * 24);
    payload.extend_from_slice(REQ_MAGIC);
    payload.extend_from_slice(&req_id.to_le_bytes());
    payload.extend_from_slice(&timeout_ms.to_le_bytes());
    payload.extend_from_slice(&(pref_len as u16).to_le_bytes());
    payload.extend_from_slice(&pref_bytes[..pref_len]);
    payload.extend_from_slice(&(k as u16).to_le_bytes());
    for &c in &cands[..k] {
        let cb = c.as_bytes();
        let clen = cb.len().min(u16::MAX as usize);
        payload.extend_from_slice(&(clen as u16).to_le_bytes());
        payload.extend_from_slice(&cb[..clen]);
    }

    let mut framed = Vec::with_capacity(4 + payload.len());
    framed.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    framed.extend_from_slice(&payload);
    framed
}

/// 解碼不含 4-byte 長度前綴之 `RNQ1` 請求載荷
pub fn decode_request(payload: &[u8]) -> Option<(u64, u16, String, Vec<String>)> {
    if payload.len() < 16 || &payload[0..4] != REQ_MAGIC {
        return None;
    }
    let req_id = u64::from_le_bytes(payload[4..12].try_into().ok()?);
    let timeout_ms = u16::from_le_bytes(payload[12..14].try_into().ok()?);
    let pref_len = u16::from_le_bytes(payload[14..16].try_into().ok()?) as usize;
    let mut off = 16usize;
    if payload.len() < off + pref_len + 2 {
        return None;
    }
    let prefix = std::str::from_utf8(&payload[off..off + pref_len]).ok()?.to_string();
    off += pref_len;
    let k = u16::from_le_bytes(payload[off..off + 2].try_into().ok()?) as usize;
    off += 2;
    let mut cands = Vec::with_capacity(k);
    for _ in 0..k {
        if payload.len() < off + 2 {
            return None;
        }
        let clen = u16::from_le_bytes(payload[off..off + 2].try_into().ok()?) as usize;
        off += 2;
        if payload.len() < off + clen {
            return None;
        }
        let s = std::str::from_utf8(&payload[off..off + clen]).ok()?.to_string();
        off += clen;
        cands.push(s);
    }
    Some((req_id, timeout_ms, prefix, cands))
}

/// 編碼含 4-byte 小端長度前綴之 `RNR1` 回應幀
pub fn encode_response(req_id: u64, status: u8, scores: &[f32]) -> Vec<u8> {
    let k = scores.len().min(u16::MAX as usize);
    let mut payload = Vec::with_capacity(15 + k * 4);
    payload.extend_from_slice(RESP_MAGIC);
    payload.extend_from_slice(&req_id.to_le_bytes());
    payload.push(status);
    payload.extend_from_slice(&(k as u16).to_le_bytes());
    for &sc in &scores[..k] {
        payload.extend_from_slice(&sc.to_le_bytes());
    }
    let mut framed = Vec::with_capacity(4 + payload.len());
    framed.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    framed.extend_from_slice(&payload);
    framed
}

/// 解碼不含 4-byte 長度前綴之 `RNR1` 回應載荷
pub fn decode_response(payload: &[u8]) -> Option<(u64, u8, Vec<f32>)> {
    if payload.len() < 15 || &payload[0..4] != RESP_MAGIC {
        return None;
    }
    let req_id = u64::from_le_bytes(payload[4..12].try_into().ok()?);
    let status = payload[12];
    let k = u16::from_le_bytes(payload[13..15].try_into().ok()?) as usize;
    let expected_len = 15usize.checked_add(k.checked_mul(4)?)?;
    if payload.len() != expected_len {
        return None;
    }
    let mut scores = Vec::with_capacity(k);
    for idx in 0..k {
        let pos = 15 + idx * 4;
        scores.push(f32::from_le_bytes(payload[pos..pos + 4].try_into().ok()?));
    }
    Some((req_id, status, scores))
}

/// 編碼含 4-byte 小端長度前綴之 `RNP1` (`ProbeSlotPos`) 請求幀。
pub fn encode_probe_request(
    req_id: u64,
    timeout_ms: u16,
    prefix: &str,
    left_ctx: &str,
    right_ctx: &str,
) -> Vec<u8> {
    let pb = prefix.as_bytes();
    let lb = left_ctx.as_bytes();
    let rb = right_ctx.as_bytes();
    let plen = pb.len().min(u16::MAX as usize);
    let llen = lb.len().min(u16::MAX as usize);
    let rlen = rb.len().min(u16::MAX as usize);

    let mut payload = Vec::with_capacity(20 + plen + llen + rlen);
    payload.extend_from_slice(REQ_MAGIC_PROBE);
    payload.extend_from_slice(&req_id.to_le_bytes());
    payload.extend_from_slice(&timeout_ms.to_le_bytes());
    payload.extend_from_slice(&(plen as u16).to_le_bytes());
    payload.extend_from_slice(&(llen as u16).to_le_bytes());
    payload.extend_from_slice(&(rlen as u16).to_le_bytes());
    payload.extend_from_slice(&pb[..plen]);
    payload.extend_from_slice(&lb[..llen]);
    payload.extend_from_slice(&rb[..rlen]);

    let mut framed = Vec::with_capacity(4 + payload.len());
    framed.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    framed.extend_from_slice(&payload);
    framed
}

/// 解碼不含 4-byte 長度前綴之 `RNP1` 請求載荷：`(req_id, timeout_ms, prefix, left_ctx, right_ctx)`。
pub fn decode_probe_request(payload: &[u8]) -> Option<(u64, u16, String, String, String)> {
    if payload.len() < 20 || &payload[0..4] != REQ_MAGIC_PROBE {
        return None;
    }
    let req_id = u64::from_le_bytes(payload[4..12].try_into().ok()?);
    let timeout_ms = u16::from_le_bytes(payload[12..14].try_into().ok()?);
    let plen = u16::from_le_bytes(payload[14..16].try_into().ok()?) as usize;
    let llen = u16::from_le_bytes(payload[16..18].try_into().ok()?) as usize;
    let rlen = u16::from_le_bytes(payload[18..20].try_into().ok()?) as usize;
    let expected = 20usize.checked_add(plen)?.checked_add(llen)?.checked_add(rlen)?;
    if payload.len() != expected {
        return None;
    }
    let mut off = 20;
    let prefix = std::str::from_utf8(&payload[off..off + plen]).ok()?.to_string();
    off += plen;
    let left_ctx = std::str::from_utf8(&payload[off..off + llen]).ok()?.to_string();
    off += llen;
    let right_ctx = std::str::from_utf8(&payload[off..off + rlen]).ok()?.to_string();
    Some((req_id, timeout_ms, prefix, left_ctx, right_ctx))
}

/// 編碼含 4-byte 小端長度前綴之 `RNP2` (`ProbeSlotPos`) 回應幀。
pub fn encode_probe_response(
    req_id: u64,
    status: u8,
    result: Option<&ProbeSlotPosResult>,
) -> Vec<u8> {
    let has_res = status == 0 && result.is_some();
    let cap = if has_res { 78 } else { 13 };
    let mut payload = Vec::with_capacity(cap);
    payload.extend_from_slice(RESP_MAGIC_PROBE);
    payload.extend_from_slice(&req_id.to_le_bytes());
    payload.push(if has_res { 0 } else { status.max(1) });
    if let Some(res) = result.filter(|_| has_res) {
        payload.push(res.top_pos);
        for &p in &res.pos_probs {
            payload.extend_from_slice(&p.to_le_bytes());
        }
        for &r in &res.role_probs {
            payload.extend_from_slice(&r.to_le_bytes());
        }
    }
    let mut framed = Vec::with_capacity(4 + payload.len());
    framed.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    framed.extend_from_slice(&payload);
    framed
}

/// 解碼不含 4-byte 長度前綴之 `RNP2` 回應載荷。
pub fn decode_probe_response(payload: &[u8]) -> Option<(u64, u8, Option<ProbeSlotPosResult>)> {
    if payload.len() < 13 || &payload[0..4] != RESP_MAGIC_PROBE {
        return None;
    }
    let req_id = u64::from_le_bytes(payload[4..12].try_into().ok()?);
    let status = payload[12];
    if status != 0 {
        return Some((req_id, status, None));
    }
    if payload.len() != 78 {
        return None;
    }
    let top_pos = payload[13];
    let mut pos_probs = [0.0f32; 6];
    for (i, dst) in pos_probs.iter_mut().enumerate() {
        let pos = 14 + i * 4;
        *dst = f32::from_le_bytes(payload[pos..pos + 4].try_into().ok()?);
    }
    let mut role_probs = [0.0f32; 10];
    for (i, dst) in role_probs.iter_mut().enumerate() {
        let pos = 38 + i * 4;
        *dst = f32::from_le_bytes(payload[pos..pos + 4].try_into().ok()?);
    }
    Some((
        req_id,
        0,
        Some(ProbeSlotPosResult {
            pos_probs,
            role_probs,
            top_pos,
        }),
    ))
}

/// 透過本機側車 IPC（Unix Socket / Windows Named Pipe）非同步/逾時查詢 `[SPAN]` 詞性與語素本體（無側車或逾時靜默回傳 `None`）。
pub fn query_probe_slot_pos_ipc(
    prefix: &str,
    left_ctx: &str,
    right_ctx: &str,
    timeout_ms: u16,
) -> Option<ProbeSlotPosResult> {
    let (pipe_name, inproc_bisem) = {
        let g = state().read().ok()?;
        let bm = if g.cfg.enabled {
            g.in_process_bisem_model.clone()
        } else {
            None
        };
        (g.cfg.pipe_name.clone(), bm)
    };
    if let Some(bm) = inproc_bisem {
        return Some(bm.probe_slot_pos(prefix, left_ctx, right_ctx));
    }
    #[cfg(target_os = "android")]
    {
        let _ = (pipe_name, timeout_ms);
        return None;
    }
    #[cfg(not(target_os = "android"))]
    query_probe_slot_pos_ipc_on(&pipe_name, prefix, left_ctx, right_ctx, timeout_ms)
}

pub fn query_probe_slot_pos_ipc_on(
    pipe_name: &str,
    prefix: &str,
    left_ctx: &str,
    right_ctx: &str,
    timeout_ms: u16,
) -> Option<ProbeSlotPosResult> {
    let req_id = NEXT_REQ_ID.fetch_add(1, Ordering::Relaxed);
    let eff_tmo = timeout_ms.max(5);
    let framed = encode_probe_request(req_id, eff_tmo, prefix, left_ctx, right_ctx);
    let payload = win_pipe_client::query_named_pipe(pipe_name, &framed, eff_tmo)?;
    let (resp_id, status, res) = decode_probe_response(&payload)?;
    if resp_id != req_id || status != 0 {
        return None;
    }
    res
}

/// 編碼含 4-byte 小端長度前綴之 `RNC1` (`BiSemCritic`) 請求幀。
pub fn encode_bisem_critic_request(
    req_id: u64,
    timeout_ms: u16,
    prefix: &str,
    cands: &[&str],
) -> Vec<u8> {
    let pref_bytes = prefix.as_bytes();
    let pref_len = pref_bytes.len().min(u16::MAX as usize);
    let k = cands.len().min(u16::MAX as usize);

    let mut payload = Vec::with_capacity(16 + pref_len + k * 24);
    payload.extend_from_slice(REQ_MAGIC_BISEM_CRITIC);
    payload.extend_from_slice(&req_id.to_le_bytes());
    payload.extend_from_slice(&timeout_ms.to_le_bytes());
    payload.extend_from_slice(&(pref_len as u16).to_le_bytes());
    payload.extend_from_slice(&pref_bytes[..pref_len]);
    payload.extend_from_slice(&(k as u16).to_le_bytes());
    for &c in cands.iter().take(k) {
        let cb = c.as_bytes();
        let clen = cb.len().min(u16::MAX as usize);
        payload.extend_from_slice(&(clen as u16).to_le_bytes());
        payload.extend_from_slice(&cb[..clen]);
    }

    let mut framed = Vec::with_capacity(4 + payload.len());
    framed.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    framed.extend_from_slice(&payload);
    framed
}

/// 解碼不含 4-byte 長度前綴之 `RNC1` 請求載荷。
pub fn decode_bisem_critic_request(payload: &[u8]) -> Option<(u64, u16, String, Vec<String>)> {
    if payload.len() < 16 || &payload[0..4] != REQ_MAGIC_BISEM_CRITIC {
        return None;
    }
    let req_id = u64::from_le_bytes(payload[4..12].try_into().ok()?);
    let timeout_ms = u16::from_le_bytes(payload[12..14].try_into().ok()?);
    let pref_len = u16::from_le_bytes(payload[14..16].try_into().ok()?) as usize;
    let mut off = 16usize;
    if payload.len() < off.checked_add(pref_len)?.checked_add(2)? {
        return None;
    }
    let prefix = std::str::from_utf8(&payload[off..off + pref_len])
        .ok()?
        .to_string();
    off += pref_len;
    let k = u16::from_le_bytes(payload[off..off + 2].try_into().ok()?) as usize;
    off += 2;
    let mut cands = Vec::with_capacity(k);
    for _ in 0..k {
        if payload.len() < off.checked_add(2)? {
            return None;
        }
        let clen = u16::from_le_bytes(payload[off..off + 2].try_into().ok()?) as usize;
        off += 2;
        if payload.len() < off.checked_add(clen)? {
            return None;
        }
        let s = std::str::from_utf8(&payload[off..off + clen])
            .ok()?
            .to_string();
        off += clen;
        cands.push(s);
    }
    Some((req_id, timeout_ms, prefix, cands))
}

/// 編碼含 4-byte 小端長度前綴之 `RNC2` (`BiSemCritic`) 回應幀。
pub fn encode_bisem_critic_response(req_id: u64, status: u8, scores: &[f32]) -> Vec<u8> {
    let k = scores.len().min(u16::MAX as usize);
    let mut payload = Vec::with_capacity(15 + k * 4);
    payload.extend_from_slice(RESP_MAGIC_BISEM_CRITIC);
    payload.extend_from_slice(&req_id.to_le_bytes());
    payload.push(status);
    payload.extend_from_slice(&(k as u16).to_le_bytes());
    for &s in scores.iter().take(k) {
        payload.extend_from_slice(&s.to_le_bytes());
    }
    let mut framed = Vec::with_capacity(4 + payload.len());
    framed.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    framed.extend_from_slice(&payload);
    framed
}

/// 解碼不含 4-byte 長度前綴之 `RNC2` 回應載荷。
pub fn decode_bisem_critic_response(payload: &[u8]) -> Option<(u64, u8, Vec<f32>)> {
    if payload.len() < 15 || &payload[0..4] != RESP_MAGIC_BISEM_CRITIC {
        return None;
    }
    let req_id = u64::from_le_bytes(payload[4..12].try_into().ok()?);
    let status = payload[12];
    let k = u16::from_le_bytes(payload[13..15].try_into().ok()?) as usize;
    let expected_len = 15usize.checked_add(k.checked_mul(4)?)?;
    if payload.len() != expected_len {
        return None;
    }
    let mut scores = Vec::with_capacity(k);
    for idx in 0..k {
        let pos = 15 + idx * 4;
        scores.push(f32::from_le_bytes(payload[pos..pos + 4].try_into().ok()?));
    }
    Some((req_id, status, scores))
}

/// 透過本機側車 IPC 單獨查詢 BiSem-70M Critic 評分（離線／停用／逾時靜默回傳 `None`）。
pub fn query_bisem_critic_ipc(prefix: &str, cands: &[&str], timeout_ms: u16) -> Option<Vec<f32>> {
    if cands.is_empty() {
        return None;
    }
    let (pipe_name, inproc_bisem) = {
        let g = state().read().ok()?;
        if !g.cfg.enabled {
            return None;
        }
        (g.cfg.pipe_name.clone(), g.in_process_bisem_model.clone())
    };
    if let Some(bm) = inproc_bisem {
        return Some(bm.score_critic_batch(prefix, cands));
    }
    #[cfg(target_os = "android")]
    {
        let _ = (pipe_name, timeout_ms);
        return None;
    }
    #[cfg(not(target_os = "android"))]
    query_bisem_critic_ipc_on(&pipe_name, prefix, cands, timeout_ms)
}

pub fn query_bisem_critic_ipc_on(
    pipe_name: &str,
    prefix: &str,
    cands: &[&str],
    timeout_ms: u16,
) -> Option<Vec<f32>> {
    if cands.is_empty() {
        return None;
    }
    let req_id = NEXT_REQ_ID.fetch_add(1, Ordering::Relaxed);
    let eff_tmo = timeout_ms.max(5);
    let framed = encode_bisem_critic_request(req_id, eff_tmo, prefix, cands);
    let payload = win_pipe_client::query_named_pipe(pipe_name, &framed, eff_tmo)?;
    let (resp_id, status, scores) = decode_bisem_critic_response(&payload)?;
    if resp_id != req_id || status != 0 || scores.len() != cands.len() {
        return None;
    }
    Some(scores)
}

/// 將連續 2 字元以上之拉丁字母（含擴充拉丁字母變音符號）折疊為 `"[SPAN]"`；
/// 單一字母（如 `A`、`B`、`C`）保留原樣，使 `BiSem-70M v3` 得以零清單辨識中歐同碼實體。
pub fn collapse_latin_runs_to_span(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut run = String::new();
    let flush_run = |r: &mut String, dst: &mut String| {
        if r.is_empty() {
            return;
        }
        if r.chars().count() >= 2 {
            dst.push_str("[SPAN]");
        } else {
            dst.push_str(r);
        }
        r.clear();
    };
    for ch in text.chars() {
        if ch.is_ascii_alphabetic() || matches!(ch, '\u{00C0}'..='\u{024F}') {
            run.push(ch);
        } else {
            flush_run(&mut run, &mut out);
            out.push(ch);
        }
    }
    flush_run(&mut run, &mut out);
    out
}

/// 以 `BiSem-70M v3` 雙頭聯合公式（`Critic margin + 2.0 * (P_entity - 0.5) > 0`）仲裁中歐同碼
/// 切分候選（`[SPAN] + R` 實體 vs `[SPAN] + tail_char + R` 中文拆字）；側車離線／逾時回傳 `None`。
pub fn arbitrate_bilingual_span_via_bisem(
    left_ctx: &str,
    tail_char: char,
    right_after_tail: &str,
    timeout_ms: u16,
) -> Option<bool> {
    if !is_enabled() {
        return None;
    }
    let l_norm = collapse_latin_runs_to_span(left_ctx);
    let r_norm = collapse_latin_runs_to_span(right_after_tail);
    let ent_cand = format!("[SPAN]{}", r_norm);
    let spl_cand = format!("[SPAN]{}{}", tail_char, r_norm);
    let scores = query_bisem_critic_ipc(&l_norm, &[&ent_cand, &spl_cand], timeout_ms)?;
    if scores.len() != 2 || !scores[0].is_finite() || !scores[1].is_finite() {
        return None;
    }
    let critic_margin = scores[0] - scores[1];
    let p_ent = query_probe_slot_pos_ipc("", &l_norm, &r_norm, timeout_ms)
        .map(|r| r.pos_probs[0] + r.pos_probs[1] + r.pos_probs[2])
        .unwrap_or(0.5);
    Some((critic_margin + 2.0 * (p_ent - 0.5)) > 0.0)
}

#[cfg(target_os = "windows")]
mod win_pipe_client {
    use super::{MAX_IPC_FRAME_BYTES, SINGLETON_MUTEX_NAME};
    use std::ffi::c_void;
    use std::path::Path;
    use std::time::{Duration, Instant};

    const GENERIC_READ: u32 = 0x8000_0000;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const OPEN_EXISTING: u32 = 3;
    const FILE_FLAG_OVERLAPPED: u32 = 0x4000_0000;
    const INVALID_HANDLE_VALUE: isize = -1;
    const ERROR_IO_PENDING: u32 = 997;
    const ERROR_PIPE_BUSY: u32 = 231;
    const WAIT_OBJECT_0: u32 = 0;
    const SYNCHRONIZE: u32 = 0x0010_0000;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const STARTF_USESHOWWINDOW: u32 = 0x0000_0001;

    #[repr(C)]
    struct StartupInfoW {
        cb: u32,
        lp_reserved: *mut u16,
        lp_desktop: *mut u16,
        lp_title: *mut u16,
        dw_x: u32,
        dw_y: u32,
        dw_x_size: u32,
        dw_y_size: u32,
        dw_x_count_chars: u32,
        dw_y_count_chars: u32,
        dw_fill_attribute: u32,
        dw_flags: u32,
        w_show_window: u16,
        cb_reserved2: u16,
        lp_reserved2: *mut u8,
        h_std_input: isize,
        h_std_output: isize,
        h_std_error: isize,
    }

    #[repr(C)]
    struct ProcessInformation {
        h_process: isize,
        h_thread: isize,
        dw_process_id: u32,
        dw_thread_id: u32,
    }

    #[repr(C)]
    struct Overlapped {
        internal: usize,
        internal_high: usize,
        offset: u32,
        offset_high: u32,
        h_event: isize,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateFileW(
            lpFileName: *const u16,
            dwDesiredAccess: u32,
            dwShareMode: u32,
            lpSecurityAttributes: *const c_void,
            dwCreationDisposition: u32,
            dwFlagsAndAttributes: u32,
            hTemplateFile: isize,
        ) -> isize;
        fn WaitNamedPipeW(lpNamedPipeName: *const u16, nTimeOut: u32) -> i32;
        fn CreateEventW(
            lpEventAttributes: *const c_void,
            bManualReset: i32,
            bInitialState: i32,
            lpName: *const u16,
        ) -> isize;
        fn ResetEvent(hEvent: isize) -> i32;
        fn WriteFile(
            hFile: isize,
            lpBuffer: *const u8,
            nNumberOfBytesToWrite: u32,
            lpNumberOfBytesWritten: *mut u32,
            lpOverlapped: *mut Overlapped,
        ) -> i32;
        fn ReadFile(
            hFile: isize,
            lpBuffer: *mut u8,
            nNumberOfBytesToRead: u32,
            lpNumberOfBytesRead: *mut u32,
            lpOverlapped: *mut Overlapped,
        ) -> i32;
        fn WaitForSingleObject(hHandle: isize, dwMilliseconds: u32) -> u32;
        fn GetOverlappedResult(
            hFile: isize,
            lpOverlapped: *mut Overlapped,
            lpNumberOfBytesTransferred: *mut u32,
            bWait: i32,
        ) -> i32;
        fn CancelIoEx(hFile: isize, lpOverlapped: *mut Overlapped) -> i32;
        fn CloseHandle(hObject: isize) -> i32;
        fn GetLastError() -> u32;
        fn OpenMutexW(dwDesiredAccess: u32, bInheritHandle: i32, lpName: *const u16) -> isize;
        fn CreateProcessW(
            lpApplicationName: *const u16,
            lpCommandLine: *mut u16,
            lpProcessAttributes: *const c_void,
            lpThreadAttributes: *const c_void,
            bInheritHandles: i32,
            dwCreationFlags: u32,
            lpEnvironment: *const c_void,
            lpCurrentDirectory: *const u16,
            lpStartupInfo: *const StartupInfoW,
            lpProcessInformation: *mut ProcessInformation,
        ) -> i32;
    }

    pub fn is_singleton_mutex_present() -> bool {
        let mut wide: Vec<u16> = SINGLETON_MUTEX_NAME.encode_utf16().collect();
        wide.push(0);
        let h = unsafe { OpenMutexW(SYNCHRONIZE, 0, wide.as_ptr()) };
        if h != 0 {
            unsafe {
                CloseHandle(h);
            }
            true
        } else {
            false
        }
    }

    pub fn spawn_windowless_sidecar(exe: &Path, model: &Path) -> bool {
        let mut cmd_wide: Vec<u16> = format!("\"{}\" --model \"{}\"", exe.display(), model.display())
            .encode_utf16()
            .collect();
        cmd_wide.push(0);
        let si = StartupInfoW {
            cb: std::mem::size_of::<StartupInfoW>() as u32,
            lp_reserved: core::ptr::null_mut(),
            lp_desktop: core::ptr::null_mut(),
            lp_title: core::ptr::null_mut(),
            dw_x: 0,
            dw_y: 0,
            dw_x_size: 0,
            dw_y_size: 0,
            dw_x_count_chars: 0,
            dw_y_count_chars: 0,
            dw_fill_attribute: 0,
            dw_flags: STARTF_USESHOWWINDOW,
            w_show_window: 0,
            cb_reserved2: 0,
            lp_reserved2: core::ptr::null_mut(),
            h_std_input: 0,
            h_std_output: 0,
            h_std_error: 0,
        };
        let mut pi = ProcessInformation {
            h_process: 0,
            h_thread: 0,
            dw_process_id: 0,
            dw_thread_id: 0,
        };
        let ok = unsafe {
            CreateProcessW(
                core::ptr::null(),
                cmd_wide.as_mut_ptr(),
                core::ptr::null(),
                core::ptr::null(),
                0,
                CREATE_NO_WINDOW,
                core::ptr::null(),
                core::ptr::null(),
                &si,
                &mut pi,
            )
        };
        if ok != 0 {
            unsafe {
                if pi.h_thread != 0 {
                    CloseHandle(pi.h_thread);
                }
                if pi.h_process != 0 {
                    CloseHandle(pi.h_process);
                }
            }
            true
        } else {
            false
        }
    }

    struct HandleGuard(isize);
    impl Drop for HandleGuard {
        fn drop(&mut self) {
            if self.0 != 0 && self.0 != INVALID_HANDLE_VALUE {
                unsafe {
                    CloseHandle(self.0);
                }
            }
        }
    }

    fn write_all_timed(h_pipe: isize, h_event: isize, buf: &[u8], deadline: Instant) -> bool {
        let mut written = 0usize;
        while written < buf.len() {
            let now = Instant::now();
            if now >= deadline {
                return false;
            }
            let rem_ms = deadline.duration_since(now).as_millis().clamp(1, u32::MAX as u128) as u32;
            unsafe {
                ResetEvent(h_event);
            }
            let mut ov = Overlapped {
                internal: 0,
                internal_high: 0,
                offset: 0,
                offset_high: 0,
                h_event,
            };
            let mut n_xfer = 0u32;
            let ok = unsafe {
                WriteFile(
                    h_pipe,
                    buf[written..].as_ptr(),
                    (buf.len() - written) as u32,
                    &mut n_xfer,
                    &mut ov,
                )
            };
            if ok == 0 {
                let err = unsafe { GetLastError() };
                if err != ERROR_IO_PENDING {
                    return false;
                }
                let wait = unsafe { WaitForSingleObject(h_event, rem_ms) };
                if wait != WAIT_OBJECT_0 {
                    unsafe {
                        CancelIoEx(h_pipe, &mut ov);
                    }
                    return false;
                }
                let res = unsafe { GetOverlappedResult(h_pipe, &mut ov, &mut n_xfer, 0) };
                if res == 0 || n_xfer == 0 {
                    return false;
                }
            }
            written += n_xfer as usize;
        }
        true
    }

    fn read_exact_timed(h_pipe: isize, h_event: isize, dst: &mut [u8], deadline: Instant) -> bool {
        let mut read_total = 0usize;
        while read_total < dst.len() {
            let now = Instant::now();
            if now >= deadline {
                return false;
            }
            let rem_ms = deadline.duration_since(now).as_millis().clamp(1, u32::MAX as u128) as u32;
            unsafe {
                ResetEvent(h_event);
            }
            let mut ov = Overlapped {
                internal: 0,
                internal_high: 0,
                offset: 0,
                offset_high: 0,
                h_event,
            };
            let mut n_xfer = 0u32;
            let ok = unsafe {
                ReadFile(
                    h_pipe,
                    dst[read_total..].as_mut_ptr(),
                    (dst.len() - read_total) as u32,
                    &mut n_xfer,
                    &mut ov,
                )
            };
            if ok == 0 {
                let err = unsafe { GetLastError() };
                if err != ERROR_IO_PENDING {
                    return false;
                }
                let wait = unsafe { WaitForSingleObject(h_event, rem_ms) };
                if wait != WAIT_OBJECT_0 {
                    unsafe {
                        CancelIoEx(h_pipe, &mut ov);
                    }
                    return false;
                }
                let res = unsafe { GetOverlappedResult(h_pipe, &mut ov, &mut n_xfer, 0) };
                if res == 0 || n_xfer == 0 {
                    return false;
                }
            } else if n_xfer == 0 {
                return false;
            }
            read_total += n_xfer as usize;
        }
        true
    }

    pub fn query_named_pipe(pipe_name: &str, req_framed: &[u8], timeout_ms: u16) -> Option<Vec<u8>> {
        let mut wide: Vec<u16> = pipe_name.encode_utf16().collect();
        wide.push(0);
        let deadline = Instant::now() + Duration::from_millis(timeout_ms.max(1) as u64);

        let mut h_pipe = unsafe {
            CreateFileW(
                wide.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                0,
                core::ptr::null(),
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                0,
            )
        };
        if h_pipe == INVALID_HANDLE_VALUE {
            let err = unsafe { GetLastError() };
            if err == ERROR_PIPE_BUSY {
                let now = Instant::now();
                if now < deadline {
                    let wait_ms = deadline.duration_since(now).as_millis().min(5) as u32;
                    if unsafe { WaitNamedPipeW(wide.as_ptr(), wait_ms.max(1)) } != 0 {
                        h_pipe = unsafe {
                            CreateFileW(
                                wide.as_ptr(),
                                GENERIC_READ | GENERIC_WRITE,
                                0,
                                core::ptr::null(),
                                OPEN_EXISTING,
                                FILE_FLAG_OVERLAPPED,
                                0,
                            )
                        };
                    }
                }
            }
        }
        if h_pipe == INVALID_HANDLE_VALUE {
            return None;
        }
        let _pipe_guard = HandleGuard(h_pipe);

        let h_event = unsafe { CreateEventW(core::ptr::null(), 1, 0, core::ptr::null()) };
        if h_event == 0 {
            return None;
        }
        let _ev_guard = HandleGuard(h_event);

        if !write_all_timed(h_pipe, h_event, req_framed, deadline) {
            return None;
        }
        let mut len_buf = [0u8; 4];
        if !read_exact_timed(h_pipe, h_event, &mut len_buf, deadline) {
            return None;
        }
        let resp_len = u32::from_le_bytes(len_buf) as usize;
        if resp_len == 0 || resp_len > MAX_IPC_FRAME_BYTES {
            return None;
        }
        let mut resp_payload = vec![0u8; resp_len];
        if !read_exact_timed(h_pipe, h_event, &mut resp_payload, deadline) {
            return None;
        }
        Some(resp_payload)
    }
}

#[cfg(all(unix, not(target_os = "android")))]
mod win_pipe_client {
    use std::io::{Read, Write};
    use std::os::unix::net::UnixStream;
    use std::path::Path;
    use std::process::{Command, Stdio};
    use std::time::Duration;

    pub fn query_named_pipe(pipe_name: &str, req_framed: &[u8], timeout_ms: u16) -> Option<Vec<u8>> {
        let sock_path = super::resolve_unix_socket_path(pipe_name);
        let mut stream = UnixStream::connect(&sock_path).ok()?;
        let timeout = Duration::from_millis(timeout_ms.max(1) as u64);
        stream.set_write_timeout(Some(timeout)).ok()?;
        stream.set_read_timeout(Some(timeout)).ok()?;

        stream.write_all(req_framed).ok()?;
        let _ = stream.flush();

        let mut len_buf = [0u8; 4];
        stream.read_exact(&mut len_buf).ok()?;
        let resp_len = u32::from_le_bytes(len_buf) as usize;
        if resp_len == 0 || resp_len > super::MAX_IPC_FRAME_BYTES {
            return None;
        }
        let mut resp_payload = vec![0u8; resp_len];
        stream.read_exact(&mut resp_payload).ok()?;
        Some(resp_payload)
    }

    pub fn is_singleton_mutex_present() -> bool {
        let sock_path = super::resolve_unix_socket_path(super::DEFAULT_PIPE_NAME);
        UnixStream::connect(&sock_path).is_ok()
    }

    pub fn spawn_windowless_sidecar(exe: &Path, model: &Path) -> bool {
        Command::new(exe)
            .arg("--model")
            .arg(model)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .is_ok()
    }
}

#[cfg(all(not(target_os = "windows"), any(not(unix), target_os = "android")))]
mod win_pipe_client {
    use std::path::Path;

    pub fn query_named_pipe(_pipe_name: &str, _req_framed: &[u8], _timeout_ms: u16) -> Option<Vec<u8>> {
        None
    }

    pub fn is_singleton_mutex_present() -> bool {
        false
    }

    pub fn spawn_windowless_sidecar(_exe: &Path, _model: &Path) -> bool {
        false
    }
}

fn score_via_pipe(cfg: &NeuralRerankerConfig, prefix: &str, cands: &[&str]) -> Option<Vec<f32>> {
    // 若處於連線失敗冷卻窗內，立即跳過（< 0.01 ms），避免拖慢每鍵組字
    if let Ok(g) = state().read() {
        if let Some(failed_at) = g.last_pipe_failure {
            if failed_at.elapsed() < Duration::from_millis(CONNECT_FAIL_BACKOFF_MS) {
                return None;
            }
        }
    }

    let req_id = NEXT_REQ_ID.fetch_add(1, Ordering::Relaxed);
    let framed = encode_request(req_id, cfg.timeout_ms, prefix, cands);
    let payload_opt = win_pipe_client::query_named_pipe(&cfg.pipe_name, &framed, cfg.timeout_ms);
    let Some(payload) = payload_opt else {
        let _ = ensure_sidecar_running_async();
        if let Ok(mut g) = state().write() {
            g.last_pipe_failure = Some(Instant::now());
        }
        return None;
    };
    let (resp_id, status, scores) = decode_response(&payload)?;
    if resp_id != req_id || status != 0 || scores.len() != cands.len() {
        return None;
    }
    Some(scores)
}

/// 漸進式字元前綴樹非葉節點統計器（對齊 `rlnm.rs::score_candidates_trie` 批次張量維度 `m_batch`）
struct PrefixTrieBudget {
    children: Vec<Vec<(char, usize)>>,
    base_prefix_nodes: usize,
}

impl PrefixTrieBudget {
    fn new(prefix: &str) -> Self {
        Self {
            children: vec![Vec::new()],
            base_prefix_nodes: 1 + prefix.chars().count().min(16),
        }
    }

    #[inline]
    fn current_nodes(&self) -> usize {
        self.base_prefix_nodes + self.children.len().saturating_sub(1)
    }

    /// 計算插入 `cand`（僅前 `L - 1` 字元為非葉節點）所新增之節點數
    fn count_additional_nodes(&self, cand: &str) -> usize {
        let len = cand.chars().count();
        if len <= 1 {
            return 0;
        }
        let mut cur = 0usize;
        let mut diverged = false;
        let mut added = 0usize;
        for ch in cand.chars().take(len - 1) {
            if !diverged {
                if let Some(&(_, next_idx)) = self.children[cur].iter().find(|&&(c, _)| c == ch) {
                    cur = next_idx;
                    continue;
                }
                diverged = true;
            }
            added += 1;
        }
        added
    }

    fn insert(&mut self, cand: &str) {
        let len = cand.chars().count();
        if len <= 1 {
            return;
        }
        let mut cur = 0usize;
        for ch in cand.chars().take(len - 1) {
            if let Some(&(_, next_idx)) = self.children[cur].iter().find(|&&(c, _)| c == ch) {
                cur = next_idx;
            } else {
                let next_idx = self.children.len();
                self.children.push(Vec::new());
                self.children[cur].push((ch, next_idx));
                cur = next_idx;
            }
        }
    }
}

/// 估算給定前文與候選清單於 `RlnmModel::score_candidates_trie` 中所需之非葉節點總數（含 `<bos>` 與 `prefix`）
pub fn estimate_trie_non_leaf_nodes(prefix: &str, cands: &[&str]) -> usize {
    let mut budget = PrefixTrieBudget::new(prefix);
    for &c in cands {
        budget.insert(c);
    }
    budget.current_nodes()
}

/// 依 `max_trie_nodes` 預算由前至後漸進篩選候選子集（保底保留前 2 名），回傳 `(入選索引, 實際非葉節點數)`
pub fn select_candidates_with_trie_budget(
    prefix: &str,
    cands: &[&str],
    max_trie_nodes: usize,
) -> (Vec<usize>, usize) {
    let mut budget = PrefixTrieBudget::new(prefix);
    let mut kept = Vec::with_capacity(cands.len());
    for (idx, &c) in cands.iter().enumerate() {
        let extra = budget.count_additional_nodes(c);
        if kept.len() >= 2 && budget.current_nodes() + extra > max_trie_nodes {
            continue;
        }
        budget.insert(c);
        kept.push(idx);
    }
    (kept, budget.current_nodes())
}

/// 依首個差異字元位置多樣性與 `max_trie_nodes` 預算兩階段篩選候選索引，並維持升冪排序以保留 Top-1 與基礎分序
pub fn select_position_diverse_indices_with_trie_budget(
    prefix: &str,
    cands: &[&str],
    max_trie_nodes: usize,
) -> (Vec<usize>, usize) {
    if cands.is_empty() {
        return (Vec::new(), 0);
    }
    let mut budget = PrefixTrieBudget::new(prefix);
    let mut kept = Vec::with_capacity(cands.len());
    let mut used = vec![false; cands.len()];

    budget.insert(cands[0]);
    kept.push(0);
    used[0] = true;

    let mut seen_diff_positions: Vec<usize> = Vec::new();
    let c0_len = cands[0].chars().count();
    for idx in 1..cands.len() {
        let dp = cands[0]
            .chars()
            .zip(cands[idx].chars())
            .position(|(a, b)| a != b)
            .unwrap_or_else(|| c0_len.min(cands[idx].chars().count()));
        if !seen_diff_positions.contains(&dp)
            && (kept.len() < 2
                || budget.current_nodes() + budget.count_additional_nodes(cands[idx])
                    <= max_trie_nodes)
        {
            budget.insert(cands[idx]);
            kept.push(idx);
            used[idx] = true;
            seen_diff_positions.push(dp);
        }
    }

    for idx in 1..cands.len() {
        if !used[idx] {
            let extra = budget.count_additional_nodes(cands[idx]);
            if kept.len() < 2 || budget.current_nodes() + extra <= max_trie_nodes {
                budget.insert(cands[idx]);
                kept.push(idx);
                used[idx] = true;
            }
        }
    }

    kept.sort_unstable();
    (kept, budget.current_nodes())
}

/// D1-B 5 折交叉驗證校準之結構融合加分（無須變更 IPC 協定，隨 `lambda` 平滑縮放）
#[inline]
pub fn structural_fusion_bonus(nodes: &[LatticeNode], discourse_delta: f64, lambda: f64) -> f64 {
    if nodes.is_empty() || lambda <= 0.0 {
        return 0.0;
    }
    let scale = (lambda / 2.25).clamp(0.0, 2.0);
    let wc = nodes.len() as f64;
    let single_char = nodes.iter().filter(|n| n.word.chars().count() == 1).count() as f64;
    let min_w = nodes.iter().map(|n| n.weight).min().unwrap_or(0) as f64;
    let avg_w = nodes.iter().map(|n| n.weight as f64).sum::<f64>() / wc;
    scale
        * (-0.0545 * wc
            - 0.2223 * single_char
            + 1.7879 * min_w.max(0.0).ln_1p()
            + 5.5713 * avg_w.max(0.0).ln_1p()
            + 2.3295 * discourse_delta)
}

/// 神經重排序總分融合（含語篇、個人糾正保護與文件主題詞快取；當 `cache_delta == 0` 且 `topic_delta == 0` 時與原式完全等價）
#[inline]
pub fn compute_fused_candidate_score(
    base_score: f64,
    neural_logp: f64,
    nodes: &[LatticeNode],
    discourse_delta: f64,
    cache_delta: f64,
    topic_delta: f64,
    lambda: f64,
) -> f64 {
    let eff_lambda = lambda * (2.3024 / 2.25);
    let cache_scale = ((eff_lambda - 1.0) * 0.75).clamp(0.0, 3.0);
    let topic_scale = ((eff_lambda - 1.0) * 0.20).clamp(0.0, 1.0);
    base_score
        + eff_lambda * neural_logp
        + structural_fusion_bonus(nodes, discourse_delta, lambda)
        + cache_scale * cache_delta
        + topic_scale * topic_delta
}

#[derive(Debug, Clone)]
struct DisjointIsland {
    diff_start: usize,
    diff_end: usize,
    replacement_nodes: Vec<LatticeNode>,
    base_delta: f64,
    disc_delta: f64,
    gain: f64,
}

/// 抽取候選 `cand` 相對於 `p_star` 之單一連續差異區間 `[diff_start, diff_end)`；若屬多段分散或整句替換則回傳 `None`
fn extract_single_diff_island(
    p_star: &[LatticeNode],
    cand: &[LatticeNode],
    base_delta: f64,
    disc_delta: f64,
    gain: f64,
) -> Option<DisjointIsland> {
    let n_syl = p_star.last().map(|n| n.end_idx).unwrap_or(0);
    if n_syl == 0 || cand.last().map(|n| n.end_idx) != Some(n_syl) {
        return None;
    }
    let eq_node = |a: &LatticeNode, b: &LatticeNode| -> bool {
        a.start_idx == b.start_idx && a.end_idx == b.end_idx && a.word == b.word
    };
    let mut pref = 0usize;
    while pref < p_star.len() && pref < cand.len() && eq_node(&p_star[pref], &cand[pref]) {
        pref += 1;
    }
    let mut suff = 0usize;
    while pref + suff < p_star.len()
        && pref + suff < cand.len()
        && eq_node(
            &p_star[p_star.len() - 1 - suff],
            &cand[cand.len() - 1 - suff],
        )
    {
        suff += 1;
    }
    let p_end_idx = p_star.len() - suff;
    let c_end_idx = cand.len() - suff;
    if pref >= p_end_idx || pref >= c_end_idx {
        return None;
    }
    let diff_start = p_star[pref].start_idx;
    let diff_end = p_star[p_end_idx - 1].end_idx;
    if cand[pref].start_idx != diff_start || cand[c_end_idx - 1].end_idx != diff_end {
        return None;
    }
    if diff_start >= diff_end || (diff_end - diff_start) >= n_syl {
        return None;
    }
    Some(DisjointIsland {
        diff_start,
        diff_end,
        replacement_nodes: cand[pref..c_end_idx].to_vec(),
        base_delta,
        disc_delta,
        gain,
    })
}

/// D2-B 互不重疊多島重組：於基準 `P*` 上貪婪拼接最多 3 組互不重疊（且間隔 >= 1 音節）之已改善區間，
/// 回傳 `(重組節點序列, 估計基準分數累加, 估計語篇分數累加)`。
pub fn try_build_disjoint_multi_island_recombination(
    p_star: &[LatticeNode],
    p_star_base: f64,
    p_star_disc: f64,
    improved_candidates: &[(&[LatticeNode], f64, f64, f64)],
) -> Option<(Vec<LatticeNode>, f64, f64)> {
    let n_syl = p_star.last().map(|n| n.end_idx).unwrap_or(0);
    if n_syl < 4 || improved_candidates.len() < 2 {
        return None;
    }

    let mut islands: Vec<DisjointIsland> = improved_candidates
        .iter()
        .filter_map(|&(nodes, c_base, c_disc, gain)| {
            if gain <= 0.5 {
                return None;
            }
            extract_single_diff_island(p_star, nodes, c_base - p_star_base, c_disc - p_star_disc, gain)
        })
        .collect();

    if islands.len() < 2 {
        return None;
    }
    islands.sort_by(|a, b| {
        b.gain
            .partial_cmp(&a.gain)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut picked: Vec<DisjointIsland> = Vec::with_capacity(3);
    for isl in islands {
        let disjoint = picked.iter().all(|p| {
            isl.diff_end + 1 <= p.diff_start || p.diff_end + 1 <= isl.diff_start
        });
        if disjoint {
            picked.push(isl);
            if picked.len() >= 3 {
                break;
            }
        }
    }
    if picked.len() < 2 {
        return None;
    }
    picked.sort_by_key(|p| p.diff_start);

    let mut recomb_nodes: Vec<LatticeNode> = Vec::with_capacity(p_star.len() + 4);
    let mut est_base = p_star_base;
    let mut est_disc = p_star_disc;
    let mut p_idx = 0usize;
    let mut i_idx = 0usize;

    while p_idx < p_star.len() {
        if i_idx < picked.len() && p_star[p_idx].start_idx == picked[i_idx].diff_start {
            let isl = &picked[i_idx];
            recomb_nodes.extend(isl.replacement_nodes.iter().cloned());
            est_base += isl.base_delta;
            est_disc += isl.disc_delta;
            while p_idx < p_star.len() && p_star[p_idx].start_idx < isl.diff_end {
                p_idx += 1;
            }
            i_idx += 1;
        } else {
            recomb_nodes.push(p_star[p_idx].clone());
            p_idx += 1;
        }
    }
    if i_idx != picked.len() {
        return None;
    }

    // 驗證合成節點序列完整無斷層涵蓋 `0..n_syl`
    let mut cur_pos = 0usize;
    for nd in &recomb_nodes {
        if nd.start_idx != cur_pos || nd.end_idx <= nd.start_idx {
            return None;
        }
        cur_pos = nd.end_idx;
    }
    if cur_pos != n_syl {
        return None;
    }

    Some((recomb_nodes, est_base, est_disc))
}

/// 若已啟用（且在行程內模型或背景 Sidecar 可回應於逾時限制內），以多特徵結構＋神經分數重排競爭候選（含 D2-B 多島重組）；
/// 否則回傳 `None` 讓呼端無縫沿用既定 Top-1 結果。
pub fn rerank_nbest_if_enabled(
    prefix_word: Option<&str>,
    candidates: &[(Vec<LatticeNode>, f64)],
) -> Option<(Vec<LatticeNode>, f64)> {
    rerank_nbest_if_enabled_with_discourse(prefix_word, candidates, None)
}

/// 支援傳入語篇代詞重排加分之神經重排序介面（D1-B ＋ D2-B）
pub fn rerank_nbest_if_enabled_with_discourse(
    prefix_word: Option<&str>,
    candidates: &[(Vec<LatticeNode>, f64)],
    discourse_deltas: Option<&[f64]>,
) -> Option<(Vec<LatticeNode>, f64)> {
    rerank_nbest_if_enabled_with_context(prefix_word, candidates, discourse_deltas, None, None)
}

/// D2-B 兩候選複評比較：以同一次 `[best_cand, recomb_text]` 評分結果 `pair_scores[0]` 與 `pair_scores[1]` 比較，
/// 消除跨次呼叫之共用前綴對數常數偏移（例如 fast_relative 剪枝或 R2L 子集變化）。
#[inline]
fn d2b_recombination_beats_best(
    best_base: f64,
    best_nodes: &[LatticeNode],
    best_disc: f64,
    best_cache: f64,
    best_topic: f64,
    best_pass1_total: f64,
    recomb_base: f64,
    recomb_nodes: &[LatticeNode],
    recomb_disc: f64,
    recomb_cache: f64,
    recomb_topic: f64,
    pair_scores: &[f32],
    lambda: f64,
) -> Option<f64> {
    if pair_scores.len() != 2 || !pair_scores[0].is_finite() || !pair_scores[1].is_finite() {
        return None;
    }
    let best_pair_total = compute_fused_candidate_score(
        best_base,
        pair_scores[0] as f64,
        best_nodes,
        best_disc,
        best_cache,
        best_topic,
        lambda,
    );
    let recomb_total = compute_fused_candidate_score(
        recomb_base,
        pair_scores[1] as f64,
        recomb_nodes,
        recomb_disc,
        recomb_cache,
        recomb_topic,
        lambda,
    );
    (recomb_total > best_pair_total)
        .then_some(best_pass1_total + (recomb_total - best_pair_total))
}

/// 支援傳入語篇代詞、個人線上快取保護及文件主題快取之完整神經重排序介面
pub fn rerank_nbest_if_enabled_with_context(
    prefix_word: Option<&str>,
    candidates: &[(Vec<LatticeNode>, f64)],
    discourse_deltas: Option<&[f64]>,
    cache_lm_snap: Option<&super::cache_lm::CacheLmSnapshot>,
    topic_cache_snap: Option<&super::topic_cache::TopicCacheSnapshot>,
) -> Option<(Vec<LatticeNode>, f64)> {
    if candidates.len() < 2 {
        return None;
    }

    let (
        cfg,
        inproc_opt,
        inproc_r2l_opt,
        inproc_bisem_opt,
        inproc_bisem_w,
        inproc_pool_opt,
        inproc_fac_opt,
        inproc_r2l_fac_opt,
    ) = {
        let g = state().read().ok()?;
        if !g.cfg.enabled {
            return None;
        }
        (
            g.cfg.clone(),
            g.in_process_model.clone(),
            g.in_process_r2l_model.clone(),
            g.in_process_bisem_model.clone(),
            g.in_process_bisem_weight,
            g.in_process_pool.clone(),
            g.in_process_factors.clone(),
            g.in_process_r2l_factors.clone(),
        )
    };
    if cfg.lambda <= 0.0 {
        return None;
    }

    // 依基礎分數由高至低排序索引，確保高分候選優先佔用 Trie 節點延遲預算
    let mut ordered: Vec<usize> = (0..candidates.len()).collect();
    ordered.sort_by(|&a, &b| {
        candidates[b]
            .1
            .partial_cmp(&candidates[a].1)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let prefix_storage = effective_context_prefix(prefix_word);
    let prefix_clean = prefix_storage.as_str();
    let top1_score = candidates[ordered[0]].1;
    let mut eligible_indices = Vec::with_capacity(candidates.len());
    let mut eligible_texts: Vec<String> = Vec::with_capacity(candidates.len());

    for idx in ordered {
        let (nodes, sc) = &candidates[idx];
        if top1_score - *sc > cfg.score_margin {
            break;
        }
        eligible_indices.push(idx);
        eligible_texts.push(nodes.iter().map(|n| n.word.as_str()).collect());
    }
    if eligible_indices.len() < 2 {
        return None;
    }

    let eligible_refs: Vec<&str> = eligible_texts.iter().map(|s| s.as_str()).collect();
    let (selected_pos, _) = select_position_diverse_indices_with_trie_budget(
        prefix_clean,
        &eligible_refs,
        cfg.max_trie_nodes,
    );
    let active_indices: Vec<usize> = selected_pos.iter().map(|&p| eligible_indices[p]).collect();
    let cand_texts: Vec<String> = selected_pos
        .iter()
        .map(|&p| eligible_texts[p].clone())
        .collect();
    if active_indices.len() < 2 {
        return None;
    }

    let cand_refs: Vec<&str> = cand_texts.iter().map(|s| s.as_str()).collect();
    let neural_scores = if let Some(ref model) = inproc_opt {
        let active_l2r: Vec<(&RlnmLowRankAdapter, f32)> = inproc_fac_opt
            .as_ref()
            .map(|pack| {
                route_factor_weights(prefix_clean, &cand_refs, pack)
                    .into_iter()
                    .map(|(i, a)| (&pack.factors[i], a))
                    .collect()
            })
            .unwrap_or_default();
        let active_r2l: Vec<(&RlnmLowRankAdapter, f32)> = if let (Some(rfac), false) =
            (inproc_r2l_fac_opt.as_ref(), active_l2r.is_empty())
        {
            active_l2r
                .iter()
                .filter_map(|(adp, alpha)| rfac.get_factor(&adp.id).map(|ra| (ra, *alpha)))
                .collect()
        } else {
            Vec::new()
        };
        let model_key = Arc::as_ptr(model) as usize;
        let neural_scores_inproc = TLS_INPROC_CACHES.with(|cell| {
            let mut map = cell.borrow_mut();
            let cache = map.entry(model_key).or_insert_with(|| model.alloc_kv_cache());
            if let Some(ref r2l_model) = inproc_r2l_opt {
                let r2l_key = Arc::as_ptr(r2l_model) as usize;
                TLS_INPROC_R2L_CACHES.with(|rcell| {
                    let mut rmap = rcell.borrow_mut();
                    let rcache = rmap
                        .entry(r2l_key)
                        .or_insert_with(|| r2l_model.alloc_kv_cache());
                    if active_l2r.is_empty() && active_r2l.is_empty() {
                        score_candidates_bidirectional_fast(
                            model,
                            Some(r2l_model.as_ref()),
                            prefix_clean,
                            &cand_refs,
                            cache,
                            Some(rcache),
                            inproc_pool_opt.as_deref(),
                        )
                    } else {
                        score_candidates_bidirectional_with_fn(
                            true,
                            prefix_clean,
                            &cand_refs,
                            |p, cs| {
                                Ok(model.score_candidates_trie_fast_relative_with_adapters(
                                    p,
                                    cs,
                                    cache,
                                    inproc_pool_opt.as_deref(),
                                    &active_l2r,
                                ))
                            },
                            |rev_cs| {
                                Ok(r2l_model.score_candidates_trie_fast_relative_with_adapters(
                                    "",
                                    rev_cs,
                                    rcache,
                                    inproc_pool_opt.as_deref(),
                                    &active_r2l,
                                ))
                            },
                        )
                        .unwrap_or_default()
                    }
                })
            } else if active_l2r.is_empty() {
                model.score_candidates_trie_fast_relative(
                    prefix_clean,
                    &cand_refs,
                    cache,
                    inproc_pool_opt.as_deref(),
                )
            } else {
                model.score_candidates_trie_fast_relative_with_adapters(
                    prefix_clean,
                    &cand_refs,
                    cache,
                    inproc_pool_opt.as_deref(),
                    &active_l2r,
                )
            }
        });
        let mut combined_scores = neural_scores_inproc;
        if let Some(ref bm) = inproc_bisem_opt {
            if inproc_bisem_w > 0.0 && cand_refs.len() >= 2 && combined_scores.len() == cand_refs.len() {
                let top_indices = select_top_inproc_bisem_indices(&combined_scores);
                let top_cands: Vec<&str> = top_indices.iter().map(|&i| cand_refs[i]).collect();
                let bi = bm.score_critic_batch(prefix_clean, &top_cands);
                if bi.len() == top_indices.len() && bi[0].is_finite() {
                    let b0 = bi[0];
                    for (&orig_idx, &bv) in top_indices.iter().zip(bi.iter()) {
                        if orig_idx > 0 && bv.is_finite() {
                            combined_scores[orig_idx] += inproc_bisem_w * (bv - b0);
                        }
                    }
                }
            }
        }
        combined_scores
    } else {
        score_via_pipe(&cfg, prefix_clean, &cand_refs)?
    };

    if neural_scores.len() != active_indices.len() {
        return None;
    }

    let span_peers: Option<std::collections::HashMap<(usize, usize), Vec<&str>>> =
        if cache_lm_snap.is_some() && active_indices.len() >= 2 {
            let mut m: std::collections::HashMap<(usize, usize), Vec<&str>> =
                std::collections::HashMap::new();
            for &ci in &active_indices {
                for n in &candidates[ci].0 {
                    let list = m.entry((n.start_idx, n.end_idx)).or_default();
                    let w = n.word.as_str();
                    if !list.iter().any(|&x| x == w) {
                        list.push(w);
                    }
                }
            }
            Some(m)
        } else {
            None
        };

    let mut best_pos = 0usize;
    let mut best_idx = active_indices[0];
    let mut best_total = f64::NEG_INFINITY;
    let mut pass1_totals: Vec<f64> = Vec::with_capacity(active_indices.len());
    for (pos, (&cand_idx, &nl_sc)) in active_indices.iter().zip(neural_scores.iter()).enumerate() {
        let disc_d = discourse_deltas.and_then(|v| v.get(cand_idx).copied()).unwrap_or(0.0);
        let cache_d = cache_lm_snap.map_or(0.0, |clm| {
            clm.score_sentence_with_peers(&candidates[cand_idx].0, prefix_word, span_peers.as_ref())
        });
        let topic_d = topic_cache_snap
            .map_or(0.0, |tc| tc.score_sentence(&candidates[cand_idx].0));
        let total = if nl_sc.is_finite() {
            compute_fused_candidate_score(
                candidates[cand_idx].1,
                nl_sc as f64,
                &candidates[cand_idx].0,
                disc_d,
                cache_d,
                topic_d,
                cfg.lambda,
            )
        } else {
            f64::NEG_INFINITY
        };
        pass1_totals.push(total);
        if total > best_total {
            best_total = total;
            best_idx = cand_idx;
            best_pos = pos;
        }
    }

    if best_total == f64::NEG_INFINITY {
        return None;
    }

    // D2-B：若有多個互不重疊區間同時勝過 P*，合成重組候選並僅執行 1 次輕量 2 候選複評（善用前綴 KV 快取）
    let p_star_idx = active_indices[0];
    let p_star_total = pass1_totals[0];
    let p_star_disc = discourse_deltas.and_then(|v| v.get(p_star_idx).copied()).unwrap_or(0.0);
    if p_star_total.is_finite() {
        let mut improved: Vec<(&[LatticeNode], f64, f64, f64)> = Vec::new();
        for (pos, &cand_idx) in active_indices.iter().enumerate().skip(1) {
            let tot = pass1_totals[pos];
            if tot > p_star_total + 0.5 {
                let c_disc = discourse_deltas.and_then(|v| v.get(cand_idx).copied()).unwrap_or(0.0);
                improved.push((
                    &candidates[cand_idx].0,
                    candidates[cand_idx].1,
                    c_disc,
                    tot - p_star_total,
                ));
            }
        }
        if let Some((recomb_nodes, recomb_base, recomb_disc)) = try_build_disjoint_multi_island_recombination(
            &candidates[p_star_idx].0,
            candidates[p_star_idx].1,
            p_star_disc,
            &improved,
        ) {
            let recomb_text: String = recomb_nodes.iter().map(|n| n.word.as_str()).collect();
            if !cand_texts.iter().any(|t| t == &recomb_text) {
                let pair_refs = [cand_texts[best_pos].as_str(), recomb_text.as_str()];
                let pair_scores = if let Some(ref model) = inproc_opt {
                    let model_key = Arc::as_ptr(model) as usize;
                    Some(TLS_INPROC_CACHES.with(|cell| {
                        let mut map = cell.borrow_mut();
                        let cache = map.entry(model_key).or_insert_with(|| model.alloc_kv_cache());
                        if let Some(ref r2l_model) = inproc_r2l_opt {
                            let r2l_key = Arc::as_ptr(r2l_model) as usize;
                            TLS_INPROC_R2L_CACHES.with(|rcell| {
                                let mut rmap = rcell.borrow_mut();
                                let rcache = rmap
                                    .entry(r2l_key)
                                    .or_insert_with(|| r2l_model.alloc_kv_cache());
                                score_candidates_bidirectional_fast(
                                    model,
                                    Some(r2l_model.as_ref()),
                                    prefix_clean,
                                    &pair_refs,
                                    cache,
                                    Some(rcache),
                                    inproc_pool_opt.as_deref(),
                                )
                            })
                        } else {
                            model.score_candidates_trie_fast_relative(
                                prefix_clean,
                                &pair_refs,
                                cache,
                                inproc_pool_opt.as_deref(),
                            )
                        }
                    }))
                } else {
                    score_via_pipe(&cfg, prefix_clean, &pair_refs)
                };
                if let Some(scores) = pair_scores {
                    let best_disc = discourse_deltas
                        .and_then(|v| v.get(best_idx).copied())
                        .unwrap_or(0.0);
                    let pair_peers: Option<std::collections::HashMap<(usize, usize), Vec<&str>>> =
                        if cache_lm_snap.is_some() {
                            let mut m: std::collections::HashMap<(usize, usize), Vec<&str>> =
                                std::collections::HashMap::new();
                            for n in candidates[best_idx].0.iter().chain(recomb_nodes.iter()) {
                                let list = m.entry((n.start_idx, n.end_idx)).or_default();
                                let w = n.word.as_str();
                                if !list.iter().any(|&x| x == w) {
                                    list.push(w);
                                }
                            }
                            Some(m)
                        } else {
                            None
                        };
                    let best_cache = cache_lm_snap.map_or(0.0, |clm| {
                        clm.score_sentence_with_peers(
                            &candidates[best_idx].0,
                            prefix_word,
                            pair_peers.as_ref(),
                        )
                    });
                    let best_topic = topic_cache_snap
                        .map_or(0.0, |tc| tc.score_sentence(&candidates[best_idx].0));
                    let recomb_cache = cache_lm_snap.map_or(0.0, |clm| {
                        clm.score_sentence_with_peers(
                            &recomb_nodes,
                            prefix_word,
                            pair_peers.as_ref(),
                        )
                    });
                    let recomb_topic = topic_cache_snap
                        .map_or(0.0, |tc| tc.score_sentence(&recomb_nodes));
                    let recomb_disc = if discourse_deltas.is_some()
                        && super::discourse_reranker::count_surface_third_person_pronouns(&recomb_text)
                            > 0
                    {
                        super::discourse_reranker::score_discourse_sentence_with_prefix(
                            &recomb_nodes,
                            prefix_clean,
                        )
                    } else {
                        recomb_disc
                    };
                    if let Some(adjusted_total) = d2b_recombination_beats_best(
                        candidates[best_idx].1,
                        &candidates[best_idx].0,
                        best_disc,
                        best_cache,
                        best_topic,
                        best_total,
                        recomb_base,
                        &recomb_nodes,
                        recomb_disc,
                        recomb_cache,
                        recomb_topic,
                        &scores,
                        cfg.lambda,
                    ) {
                        return Some((recomb_nodes, adjusted_total));
                    }
                }
            }
        }
    }

    Some((candidates[best_idx].0.clone(), best_total))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ipc_frame_roundtrip_and_malformed_rejection() {
        let cands = ["再補上三句", "在補上三句", "已取消南下旅程"];
        let framed = encode_request(42, 15, "我們", &cands);
        assert!(framed.len() > 4);
        let plen = u32::from_le_bytes(framed[0..4].try_into().unwrap()) as usize;
        assert_eq!(plen, framed.len() - 4);

        let (rid, tmo, pref, dec_cands) =
            decode_request(&framed[4..]).expect("valid RNQ1 frame must decode");
        assert_eq!(rid, 42);
        assert_eq!(tmo, 15);
        assert_eq!(pref, "我們");
        assert_eq!(dec_cands, vec!["再補上三句", "在補上三句", "已取消南下旅程"]);

        assert!(decode_request(b"BAD1\x00\x00").is_none());
        assert!(decode_request(&framed[4..12]).is_none());

        let resp = encode_response(42, 0, &[-25.4, -29.7, -42.1]);
        let rlen = u32::from_le_bytes(resp[0..4].try_into().unwrap()) as usize;
        assert_eq!(rlen, resp.len() - 4);
        let (rrid, status, scores) = decode_response(&resp[4..]).expect("valid RNR1 frame must decode");
        assert_eq!(rrid, 42);
        assert_eq!(status, 0);
        assert_eq!(scores.len(), 3);
        assert!((scores[0] - (-25.4)).abs() < 1e-5);
        assert!(decode_response(b"RNR1truncated").is_none());
    }

    fn lock_reranker_test() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();
        LOCK.get_or_init(|| std::sync::Mutex::new(()))
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    #[cfg(unix)]
    const NONEXISTENT_TEST_PIPE: &str = "/tmp/ruhi_nonexistent_test_pipe_99999.sock";
    #[cfg(not(unix))]
    const NONEXISTENT_TEST_PIPE: &str = r"\\.\pipe\RuhI_NonExistent_TestPipe_99999";

    #[test]
    fn test_missing_pipe_graceful_fallback_and_backoff() {
        let _guard = lock_reranker_test();
        set_pipe_name_for_test(NONEXISTENT_TEST_PIPE);
        set_runtime_config(true, 0.5, 15);

        let mk = |w: &str| vec![LatticeNode::new(0, w.chars().count(), w, 500, "")];
        let cands = vec![(mk("在補上三句"), 95.0), (mk("再補上三句"), 90.0)];

        let t0 = Instant::now();
        let res1 = rerank_nbest_if_enabled(None, &cands);
        let el1 = t0.elapsed();
        assert!(res1.is_none());
        assert!(el1 < Duration::from_millis(20), "missing pipe took too long: {:?}", el1);

        // 退避快取生效期間應極速回傳 (< 1 ms)
        let t1 = Instant::now();
        let res2 = rerank_nbest_if_enabled(None, &cands);
        let el2 = t1.elapsed();
        assert!(res2.is_none());
        assert!(el2 < Duration::from_millis(5), "backoff should be immediate: {:?}", el2);

        // 還原預設關閉狀態
        set_runtime_config(false, 0.5, 15);
        set_pipe_name_for_test(DEFAULT_PIPE_NAME);
    }

    #[test]
    fn test_sidecar_paths_and_missing_binary_safe_noop() {
        let _guard = lock_reranker_test();
        set_pipe_name_for_test(NONEXISTENT_TEST_PIPE);
        set_runtime_config(true, 0.5, 25);
        set_sidecar_paths(
            Some(std::path::PathBuf::from(r"C:\__ruhi_nonexistent__\ruhi_reranker.exe")),
            Some(std::path::PathBuf::from(r"C:\__ruhi_nonexistent__\rlnm_zh_tw.bin")),
        );
        assert!(!ensure_sidecar_running_async());
        set_sidecar_paths(None, None);
        set_runtime_config(false, 0.5, 25);
        set_pipe_name_for_test(DEFAULT_PIPE_NAME);
    }

    #[test]
    fn test_trie_node_budget_caps_long_candidates_safely_261125() {
        // 驗證多組高度分歧長句在 max_trie_nodes 預算下仍至少保留 Top-2 且總非葉節點數不超標
        let prefix = "我們";
        let cands = [
            "此刻視力模糊難以便是滑鼠底下大概只有",
            "此刻視力模糊難以辨識滑鼠底下大概只有",
            "斯客事理模式難以便是化屬地夏大改只有",
            "思科事例模胡難以便是畫書底夏大該只有",
            "私課試力磨糊難以便是話術底霞大蓋只有",
        ];
        let full_nodes = estimate_trie_non_leaf_nodes(prefix, &cands);
        assert!(full_nodes > 50);

        let mut budget = PrefixTrieBudget::new(prefix);
        let mut kept: Vec<&str> = Vec::new();
        let max_nodes = 45usize;
        for &c in &cands {
            let extra = budget.count_additional_nodes(c);
            if kept.len() >= 2 && budget.current_nodes() + extra > max_nodes {
                continue;
            }
            budget.insert(c);
            kept.push(c);
        }
        assert!(kept.len() >= 2 && kept.len() < cands.len());
        assert!(budget.current_nodes() <= max_nodes);

        // 即使 max_nodes 極小，前 2 名候選仍應保底入選以維持比較資格
        let mut tiny_budget = PrefixTrieBudget::new(prefix);
        let mut tiny_kept: Vec<&str> = Vec::new();
        for &c in &cands {
            let extra = tiny_budget.count_additional_nodes(c);
            if tiny_kept.len() >= 2 && tiny_budget.current_nodes() + extra > 10 {
                continue;
            }
            tiny_budget.insert(c);
            tiny_kept.push(c);
        }
        assert_eq!(tiny_kept.len(), 2);
    }

    #[test]
    fn test_disjoint_multi_island_recombination_helper_261125() {
        let mk = |s: usize, e: usize, w: &str| LatticeNode::new(s, e, w, 400, "");
        // P* = "在補上 這台 以取消 南下 行程" (total syllables = 10)
        let p_star = vec![
            mk(0, 1, "在"),
            mk(1, 3, "補上"),
            mk(3, 5, "這台"),
            mk(5, 8, "以取消"),
            mk(8, 10, "行程"),
        ];
        // Island 1: "在" -> "再" ([0, 1))
        let c1 = vec![
            mk(0, 1, "再"),
            mk(1, 3, "補上"),
            mk(3, 5, "這台"),
            mk(5, 8, "以取消"),
            mk(8, 10, "行程"),
        ];
        // Island 2: "以取消" -> "已取消" ([5, 8))
        let c2 = vec![
            mk(0, 1, "在"),
            mk(1, 3, "補上"),
            mk(3, 5, "這台"),
            mk(5, 8, "已取消"),
            mk(8, 10, "行程"),
        ];
        // 重疊對比：涵蓋 [0, 3) 與 Island 1 重疊，必須被拒絕（若僅傳 c1 + overlap，不得合成）
        let c_overlap = vec![
            mk(0, 3, "再捕尚"),
            mk(3, 5, "這台"),
            mk(5, 8, "以取消"),
            mk(8, 10, "行程"),
        ];

        let res = try_build_disjoint_multi_island_recombination(
            &p_star,
            100.0,
            0.0,
            &[(&c1, 98.0, 0.0, 4.0), (&c2, 97.5, 1.0, 3.5)],
        )
        .expect("two disjoint islands separated by >=1 syllable should recombine");
        let text: String = res.0.iter().map(|n| n.word.as_str()).collect();
        assert_eq!(text, "再補上這台已取消行程");
        assert!((res.1 - 95.5).abs() < 1e-6);
        assert!((res.2 - 1.0).abs() < 1e-6);

        let rej = try_build_disjoint_multi_island_recombination(
            &p_star,
            100.0,
            0.0,
            &[(&c1, 98.0, 0.0, 4.0), (&c_overlap, 97.0, 0.0, 3.0)],
        );
        assert!(rej.is_none(), "overlapping diff islands must not recombine");
    }

    #[test]
    fn test_fused_candidate_score_invariance_and_cache_topic_protection() {
        let mk = |s: usize, e: usize, w: &str| LatticeNode::new(s, e, w, 450, "");
        let nodes_a = vec![mk(0, 1, "請"), mk(1, 2, "卓"), mk(2, 3, "參")];
        let nodes_b = vec![mk(0, 1, "請"), mk(1, 2, "著"), mk(2, 3, "參")];

        // 1. cache_delta=0 且 topic_delta=0 時與原線性公式位元等價
        let lambda = 6.0;
        let eff_lambda = lambda * (2.3024 / 2.25);
        let nl = -5.5;
        let expected_plain = 100.0 + eff_lambda * nl + structural_fusion_bonus(&nodes_a, 1.5, lambda);
        let actual_plain = compute_fused_candidate_score(100.0, nl, &nodes_a, 1.5, 0.0, 0.0, lambda);
        assert!((actual_plain - expected_plain).abs() < 1e-12);

        // 2. 使用者個人糾正（cache_delta=+18 vs -14）在 lambda=6.0 下必須穩勝強烈神經偏好（Δlogp = -8.0）
        let score_user_fix = compute_fused_candidate_score(
            118.0, -10.0, &nodes_a, 0.0, 18.0, 0.0, lambda,
        );
        let score_rejected = compute_fused_candidate_score(
            86.0, -2.0, &nodes_b, 0.0, -14.0, 0.0, lambda,
        );
        assert!(
            score_user_fix > score_rejected,
            "user cache correction ({score_user_fix:.2}) must beat strong neural preference ({score_rejected:.2}) at lambda=6.0"
        );

        // 3. 文件主題詞快取加權應具界且有效提升復現專詞
        let s_with_topic = compute_fused_candidate_score(
            100.0, -4.0, &nodes_a, 0.0, 0.0, 5.5, lambda,
        );
        let s_no_topic = compute_fused_candidate_score(
            100.0, -4.0, &nodes_a, 0.0, 0.0, 0.0, lambda,
        );
        assert!((s_with_topic - s_no_topic - 5.5).abs() < 1e-9);
    }

    #[test]
    fn test_bidirectional_blend_weights_and_real_model_if_present_261126() {
        assert!((r2l_blend_weight("") - 0.50).abs() < 1e-6);
        assert!((r2l_blend_weight("伺服器") - 0.35).abs() < 1e-6);

        let data_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("ruhi_lexicon")
            .join("data");
        let l2r_path = data_dir.join("rlnm_zh_tw.bin");
        let r2l_path = data_dir.join("rlnm_zh_tw_r2l.bin");
        if l2r_path.is_file() && r2l_path.is_file() {
            let l2r = RlnmModel::open(&l2r_path).unwrap();
            let r2l = RlnmModel::open(&r2l_path).unwrap();
            let mut l2r_cache = l2r.alloc_kv_cache();
            let mut r2l_cache = r2l.alloc_kv_cache();

            let cold_cands = ["武士社會", "五世社會", "一原子有一核心", "一元子有一核心"];
            let bi_cold = score_candidates_bidirectional(
                &l2r,
                Some(&r2l),
                "",
                &cold_cands,
                &mut l2r_cache,
                Some(&mut r2l_cache),
                None,
            );
            let s_l2r_cold = l2r.score_candidates_trie("", &cold_cands, &mut l2r_cache, None);
            let rev_cands: Vec<String> = cold_cands.iter().map(|s| s.chars().rev().collect()).collect();
            let rev_refs: Vec<&str> = rev_cands.iter().map(|s| s.as_str()).collect();
            let s_r2l_cold = r2l.score_candidates_trie("", &rev_refs, &mut r2l_cache, None);
            for i in 0..cold_cands.len() {
                assert!(bi_cold[i].is_finite());
                let anchor = (i > 0).then_some((s_l2r_cold[0], s_r2l_cold[0]));
                let exp = blend_bidirectional_score(s_l2r_cold[i], s_r2l_cold[i], anchor, 0.50);
                assert!((bi_cold[i] - exp).abs() < 1e-5);
            }
            assert!(
                bi_cold[0] > bi_cold[1],
                "武士社會 ({:.3}) must outrank 五世社會 ({:.3})",
                bi_cold[0],
                bi_cold[1]
            );
            assert!(
                bi_cold[2] > bi_cold[3],
                "一原子有一核心 ({:.3}) must outrank 一元子有一核心 ({:.3})",
                bi_cold[2],
                bi_cold[3]
            );

            let pref_cands = ["已取消南下旅程", "以取消南下旅程"];
            let bi_pref = score_candidates_bidirectional(
                &l2r,
                Some(&r2l),
                "今天",
                &pref_cands,
                &mut l2r_cache,
                Some(&mut r2l_cache),
                None,
            );
            let s_l2r_pref = l2r.score_candidates_trie("今天", &pref_cands, &mut l2r_cache, None);
            let rev_pref: Vec<String> = pref_cands.iter().map(|s| s.chars().rev().collect()).collect();
            let rev_pref_refs: Vec<&str> = rev_pref.iter().map(|s| s.as_str()).collect();
            let s_r2l_pref = r2l.score_candidates_trie("", &rev_pref_refs, &mut r2l_cache, None);
            for i in 0..pref_cands.len() {
                let anchor = (i > 0).then_some((s_l2r_pref[0], s_r2l_pref[0]));
                let exp = blend_bidirectional_score(s_l2r_pref[i], s_r2l_pref[i], anchor, 0.35);
                assert!((bi_pref[i] - exp).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn test_select_position_diverse_indices_with_trie_budget_261126() {
        assert_eq!(select_position_diverse_indices_with_trie_budget("", &[], 100), (Vec::new(), 0));

        // prefix "測試" -> base_prefix_nodes = 1 + 2 = 3
        // cands[0] adds 11 nodes -> total 14.
        // cands[1], cands[2], cands[3] all differ at char index 0 (each adds ~11 nodes),
        // while cands[4] differs at char index 8 (shares prefix up to 8, adds only 3 nodes)
        // and cands[5] differs at char index 10 (adds only 1 node).
        // Budget = 29: cands[0] (14) + cands[1] (11 -> 25) + cands[4] (3 -> 28) fits!
        // Repeated diff_pos=0 variants cands[2] & cands[3] would blow budget and must not crowd out cands[4]/cands[5].
        let prefix = "測試";
        let cands = [
            "甲乙丙丁戊己庚辛壬癸子丑",
            "假乙丙丁戊己庚辛壬癸子丑",
            "賈乙丙丁戊己庚辛壬癸子丑",
            "鉀乙丙丁戊己庚辛壬癸子丑",
            "甲乙丙丁戊己庚辛壬的丑寅",
            "甲乙丙丁戊己庚辛壬癸子卯",
        ];
        let (kept, nodes) = select_position_diverse_indices_with_trie_budget(prefix, &cands, 29);
        assert!(nodes <= 29, "trie nodes {nodes} exceeded budget 29");
        assert_eq!(kept[0], 0);
        assert!(kept.windows(2).all(|w| w[0] < w[1]), "kept must be sorted ascending: {kept:?}");
        assert!(kept.contains(&1), "top2 fallback must be kept: {kept:?}");
        assert!(kept.contains(&4) || kept.contains(&5), "Pass 1 must prioritize later diff positions: {kept:?}");
        assert!(!kept.contains(&2) && !kept.contains(&3), "repeated diff_pos=0 variants must be skipped under tight budget: {kept:?}");
    }

    #[test]
    fn test_bidirectional_agreement_damping_formula_261126() {
        assert!((DEFAULT_BIDIR_DISAGREE_DAMP - 0.50).abs() < 1e-6);

        let w = 0.50_f32;
        let sl0 = -10.0_f32;
        let sr0 = -10.0_f32;
        let comb0 = (1.0 - w) * sl0 + w * sr0; // -10.0

        // 1. Disagreement: L2R prefers cand (+4.0), R2L dislikes cand (-2.0) => (4)*(-2) < 0
        // raw comb = 0.5*(-6) + 0.5*(-12) = -9.0; damped = -10.0 + 0.50 * (-9.0 - (-10.0)) = -9.5
        let damped = blend_bidirectional_score(-6.0, -12.0, Some((sl0, sr0)), w);
        let expected_damped = comb0 + DEFAULT_BIDIR_DISAGREE_DAMP * (-9.0 - comb0);
        assert!((damped - expected_damped).abs() < 1e-6);
        assert!((damped - (-9.5)).abs() < 1e-6);

        // 2. Agreement: both L2R and R2L prefer cand (+4.0, +2.0) => no damping
        let agreed = blend_bidirectional_score(-6.0, -8.0, Some((sl0, sr0)), w);
        assert!((agreed - (-7.0)).abs() < 1e-6);

        // 3. No anchor (idx == 0) => no damping
        let anchor = blend_bidirectional_score(sl0, sr0, None, w);
        assert!((anchor - comb0).abs() < 1e-6);
    }

    #[test]
    fn test_d2b_baseline_invariance_with_constant_offsets_261126() {
        let mk = |s: usize, e: usize, w: &str| LatticeNode::new(s, e, w, 450, "");
        let best_nodes = vec![mk(0, 2, "在補"), mk(2, 5, "上三句")];
        let recomb_nodes = vec![mk(0, 2, "再補"), mk(2, 5, "上三句")];

        let lambda = 4.5;
        let pass1_best_total = 120.0;
        let base_s0 = -12.5_f32;
        let base_s1 = -10.0_f32;

        let ref_win = d2b_recombination_beats_best(
            100.0, &best_nodes, 0.0, 0.0, 0.0, pass1_best_total,
            99.0, &recomb_nodes, 0.0, 0.0, 0.0,
            &[base_s0, base_s1], lambda,
        )
        .expect("recomb must beat best on baseline");

        // 加上任意常數平移 (+137.25 與 -912.5) 必須維持完全相同之勝負與分數增量
        for offset in [137.25_f32, -912.5_f32] {
            let shifted_win = d2b_recombination_beats_best(
                100.0, &best_nodes, 0.0, 0.0, 0.0, pass1_best_total,
                99.0, &recomb_nodes, 0.0, 0.0, 0.0,
                &[base_s0 + offset, base_s1 + offset], lambda,
            )
            .expect("constant additive offset must preserve D2-B win decision");
            assert!(
                (shifted_win - ref_win).abs() < 1e-4,
                "D2-B adjusted total drifted under offset {}: {} vs {}",
                offset, shifted_win, ref_win
            );
        }

        // 若未勝過 best（base_s1 太差），即使加上常數偏移亦不得勝出
        for offset in [0.0_f32, 500.0_f32, -500.0_f32] {
            assert!(
                d2b_recombination_beats_best(
                    100.0, &best_nodes, 0.0, 0.0, 0.0, pass1_best_total,
                    99.0, &recomb_nodes, 0.0, 0.0, 0.0,
                    &[-10.0 + offset, -15.0 + offset], lambda,
                )
                .is_none()
            );
        }

        // 非有限值安全防線（scores[0] 或 scores[1] 為 NaN / -inf 時必須拒絕）
        assert!(
            d2b_recombination_beats_best(
                100.0, &best_nodes, 0.0, 0.0, 0.0, pass1_best_total,
                99.0, &recomb_nodes, 0.0, 0.0, 0.0,
                &[f32::NEG_INFINITY, -10.0], lambda,
            )
            .is_none()
        );
        assert!(
            d2b_recombination_beats_best(
                100.0, &best_nodes, 0.0, 0.0, 0.0, pass1_best_total,
                99.0, &recomb_nodes, 0.0, 0.0, 0.0,
                &[-10.0, f32::NAN], lambda,
            )
            .is_none()
        );
    }

    #[test]
    fn test_score_candidates_bidirectional_fast_parity_if_present_261126() {
        let data_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("ruhi_lexicon")
            .join("data");
        let l2r_path = data_dir.join("rlnm_zh_tw.bin");
        let r2l_path = data_dir.join("rlnm_zh_tw_r2l.bin");
        if !(l2r_path.is_file() && r2l_path.is_file()) {
            return;
        }
        let l2r = RlnmModel::open(&l2r_path).unwrap();
        let r2l = RlnmModel::open(&r2l_path).unwrap();
        let mut exact_l2r_cache = l2r.alloc_kv_cache();
        let mut exact_r2l_cache = r2l.alloc_kv_cache();
        let mut fast_l2r_cache = l2r.alloc_kv_cache();
        let mut fast_r2l_cache = r2l.alloc_kv_cache();

        // 同時具備長共同前綴與長共同後綴（R2L 反轉後即為長共同前綴主幹）
        let shared_both = [
            "此刻視力模糊難以辨識滑鼠底下大概只有",
            "此刻視力模糊難以便是滑鼠底下大概只有",
            "此刻視力模糊難以辨是滑鼠底下大概只有",
            "此刻視力模糊難以變是滑鼠底下大概只有",
        ];
        let root_split = ["武士社會", "五世社會", "一原子有一核心", "一元子有一核心"];

        for (pref, cands) in [("", &shared_both[..]), ("今天", &shared_both[..]), ("", &root_split[..])] {
            let exact = score_candidates_bidirectional(
                &l2r,
                Some(&r2l),
                pref,
                cands,
                &mut exact_l2r_cache,
                Some(&mut exact_r2l_cache),
                None,
            );
            let fast = score_candidates_bidirectional_fast(
                &l2r,
                Some(&r2l),
                pref,
                cands,
                &mut fast_l2r_cache,
                Some(&mut fast_r2l_cache),
                None,
            );
            for i in 0..cands.len() {
                let rel_exact = exact[i] - exact[0];
                let rel_fast = fast[i] - fast[0];
                assert!(
                    (rel_fast - rel_exact).abs() < 1e-4,
                    "bidirectional_fast parity drift pref=`{}` idx={}: {} vs {}",
                    pref, i, rel_fast, rel_exact
                );
            }
        }
    }

    static UNIX_SOCK_ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn test_resolve_unix_socket_path_conventions() {
        let _guard = UNIX_SOCK_ENV_LOCK.lock().unwrap();
        let prev = std::env::var_os("RUHI_RERANKER_SOCKET");
        std::env::remove_var("RUHI_RERANKER_SOCKET");
        let custom = "/tmp/ruhi_test_isolated_12345.sock";
        assert_eq!(
            resolve_unix_socket_path(custom),
            std::path::PathBuf::from(custom)
        );
        let default_sock = resolve_unix_socket_path(DEFAULT_PIPE_NAME);
        assert_eq!(
            default_sock.file_name().and_then(|s| s.to_str()),
            Some("ruhi_neural_reranker_v1.sock")
        );
        if let Some(v) = prev {
            std::env::set_var("RUHI_RERANKER_SOCKET", v);
        } else {
            std::env::remove_var("RUHI_RERANKER_SOCKET");
        }
    }

    #[test]
    fn test_resolve_unix_socket_path_env_override() {
        let _guard = UNIX_SOCK_ENV_LOCK.lock().unwrap();
        let prev = std::env::var_os("RUHI_RERANKER_SOCKET");
        let portable_sock = "/tmp/ruhi_portable_usb_test.sock";
        std::env::set_var("RUHI_RERANKER_SOCKET", portable_sock);

        // 顯式 `/` 路徑仍優先，預設名稱則採用隨身隔離 socket
        assert_eq!(
            resolve_unix_socket_path("/tmp/explicit_path.sock"),
            std::path::PathBuf::from("/tmp/explicit_path.sock")
        );
        assert_eq!(
            resolve_unix_socket_path(DEFAULT_PIPE_NAME),
            std::path::PathBuf::from(portable_sock)
        );

        if let Some(v) = prev {
            std::env::set_var("RUHI_RERANKER_SOCKET", v);
        } else {
            std::env::remove_var("RUHI_RERANKER_SOCKET");
        }
    }

    #[test]
    fn test_probe_slot_pos_ipc_framing_roundtrip() {
        let req = encode_probe_request(9876, 40, "前文。", "把", "打開");
        let len = u32::from_le_bytes(req[0..4].try_into().unwrap()) as usize;
        assert_eq!(len + 4, req.len());
        let (rid, tmo, pfx, left, right) = decode_probe_request(&req[4..]).unwrap();
        assert_eq!((rid, tmo), (9876, 40));
        assert_eq!((pfx.as_str(), left.as_str(), right.as_str()), ("前文。", "把", "打開"));

        let sample = ProbeSlotPosResult {
            pos_probs: [0.85, 0.02, 0.01, 0.06, 0.04, 0.02],
            role_probs: [0.9, 0.1, 0.0, 0.2, 0.0, 0.0, 0.8, 0.0, 0.0, 0.0],
            top_pos: 0,
        };
        let resp_ok = encode_probe_response(9876, 0, Some(&sample));
        let rlen = u32::from_le_bytes(resp_ok[0..4].try_into().unwrap()) as usize;
        assert_eq!(rlen + 4, resp_ok.len());
        let (rrid, st, decoded) = decode_probe_response(&resp_ok[4..]).unwrap();
        assert_eq!((rrid, st), (9876, 0));
        assert_eq!(decoded.unwrap(), sample);

        let resp_err = encode_probe_response(9876, 1, None);
        let (erid, est, edec) = decode_probe_response(&resp_err[4..]).unwrap();
        assert_eq!((erid, est, edec), (9876, 1, None));
    }

    #[test]
    fn test_bisem_critic_ipc_framing_and_span_collapse() {
        let req = encode_bisem_critic_request(42, 25, "據說", &["[SPAN]昨天回來", "[SPAN]沒昨天回來"]);
        let len = u32::from_le_bytes(req[0..4].try_into().unwrap()) as usize;
        assert_eq!(len + 4, req.len());
        let (rid, tmo, pfx, cands) = decode_bisem_critic_request(&req[4..]).unwrap();
        assert_eq!((rid, tmo), (42, 25));
        assert_eq!(pfx, "據說");
        assert_eq!(cands, vec!["[SPAN]昨天回來", "[SPAN]沒昨天回來"]);

        let resp = encode_bisem_critic_response(42, 0, &[1.25, -2.5]);
        let rlen = u32::from_le_bytes(resp[0..4].try_into().unwrap()) as usize;
        assert_eq!(rlen + 4, resp.len());
        let (rrid, st, scores) = decode_bisem_critic_response(&resp[4..]).unwrap();
        assert_eq!((rrid, st), (42, 0));
        assert_eq!(scores.len(), 2);
        assert!((scores[0] - 1.25).abs() < 1e-6);
        assert!((scores[1] - (-2.5)).abs() < 1e-6);

        assert_eq!(collapse_latin_runs_to_span("有A沒有B"), "有A沒有B");
        assert_eq!(collapse_latin_runs_to_span("印度男孩Amad和Silvae"), "印度男孩[SPAN]和[SPAN]");
        assert_eq!(collapse_latin_runs_to_span("這個小女孩很喜歡Monyo。"), "這個小女孩很喜歡[SPAN]。");
        assert_eq!(collapse_latin_runs_to_span("Á沒是個青年"), "Á沒是個青年");
        assert_eq!(collapse_latin_runs_to_span("Ámad是個青年"), "[SPAN]是個青年");
    }

    #[test]
    fn test_in_process_from_data_dir_fallback_unload_and_bisem_dispatch() {
        let _guard = lock_reranker_test();
        let empty_dir = std::env::temp_dir().join(format!(
            "ruhi_inproc_empty_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&empty_dir);
        std::fs::create_dir_all(&empty_dir).unwrap();

        assert!(!configure_in_process_from_data_dir(&empty_dir, true, 4.5, 0.08, true));
        assert!(!is_enabled());
        assert!(!configure_in_process_from_data_dir(&empty_dir, false, 4.5, 0.08, false));
        assert!(!is_enabled());
        let _ = std::fs::remove_dir_all(&empty_dir);

        let bisem_path = std::path::Path::new("../ruhi_lexicon/data/bisem_zh_tw.glmb");
        if bisem_path.is_file() {
            let bm = Arc::new(super::super::glmb::GlmbModel::open(bisem_path).unwrap());
            set_runtime_config(true, 4.5, 35);
            set_in_process_bisem_model(Some(bm), 0.08);
            let scores = query_bisem_critic_ipc("據說", &["Amad昨天回來", "A沒昨天回來"], 35)
                .expect("in-process bisem critic should serve without IPC");
            assert_eq!(scores.len(), 2);
            assert!(scores[0].is_finite() && scores[1].is_finite());
            let probe = query_probe_slot_pos_ipc("", "據說", "昨天回來", 35)
                .expect("in-process bisem probe should serve without IPC");
            assert_eq!(probe.pos_probs.len(), 6);
            set_in_process_model(None, 4.5);
            assert!(!is_enabled());
        }

        let data_dir = std::path::Path::new("../ruhi_lexicon/data");
        if data_dir.join("rlnm_zh_tw.bin").is_file() {
            assert!(configure_in_process_from_data_dir(data_dir, true, 4.5, 0.0, true));
            {
                let g = state().read().unwrap();
                assert!(g.in_process_model.is_some());
                assert!(g.in_process_pool.is_some(), "enabled in-process GLM must allocate thread pool");
                assert!(g.in_process_bisem_model.is_none(), "bisem_weight=0.0 must skip loading bisem_zh_tw.glmb");
            }
            assert!(!configure_in_process_from_data_dir(data_dir, false, 4.5, 0.0, false));
            {
                let g = state().read().unwrap();
                assert!(g.in_process_model.is_none());
                assert!(g.in_process_pool.is_none(), "disabling in-process GLM must release thread pool");
            }
        }
    }
}
