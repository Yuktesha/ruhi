// SPDX-License-Identifier: Apache-2.0
//! 漢語／通用拼音免切換雙拼相容輸入模組（零 `RuhiEngine` 結構體 ABI 變動）
//!
//! 透過 `OnceLock<Mutex<HashMap<usize, ...>>>` 旁表索引 `eng_key`（即 `engine.symbol_tree_key()`）
//! 保存各引擎實例的拼音緩衝、候選清單與階段選字記憶；底層詞格與解碼完全共用
//! `LexiconManager`、`LatticeDAG`、`ViterbiRouter`、`TransitionEngine` 與 C6 神經重排器。

pub mod segmenter;
pub mod table;

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

use crate::engine::EngineResponse;
use crate::fsm::HsuSyllable;
use crate::lexicon::LexiconManager;
use crate::router::lattice::{LatticeDAG, PinyinSlot};
use crate::router::{TransitionEngine, ViterbiRouter};

use segmenter::segment_pinyin;

const MAX_PINYIN_ENGINES: usize = 256;
const MAX_PREF_KEYS_PER_ENGINE: usize = 512;

#[derive(Debug, Clone, Default)]
struct PinyinRuntimeState {
    raw_pinyin: String,
    seg_key: String,
    pending_tail: String,
    candidates: Vec<String>,
    candidate_idx: usize,
}

fn state_store() -> &'static Mutex<HashMap<usize, PinyinRuntimeState>> {
    static STORE: OnceLock<Mutex<HashMap<usize, PinyinRuntimeState>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn prefs_store() -> &'static Mutex<HashMap<usize, HashMap<String, String>>> {
    static PREFS: OnceLock<Mutex<HashMap<usize, HashMap<String, String>>>> = OnceLock::new();
    PREFS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn with_state_mut<R>(eng_key: usize, f: impl FnOnce(&mut PinyinRuntimeState) -> R) -> R {
    let mut guard = state_store().lock().unwrap_or_else(|e| e.into_inner());
    if !guard.contains_key(&eng_key) && guard.len() >= MAX_PINYIN_ENGINES {
        if let Some(&evict) = guard.keys().next() {
            guard.remove(&evict);
        }
    }
    let st = guard.entry(eng_key).or_default();
    f(st)
}

fn with_state_ref<R>(eng_key: usize, f: impl FnOnce(&PinyinRuntimeState) -> R) -> R {
    let guard = state_store().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(st) = guard.get(&eng_key) {
        f(st)
    } else {
        let empty = PinyinRuntimeState::default();
        f(&empty)
    }
}

fn record_session_choice(eng_key: usize, seg_key: &str, chosen: &str) {
    let k = seg_key.trim();
    let v = chosen.trim();
    if k.is_empty() || v.is_empty() {
        return;
    }
    if let Ok(mut guard) = prefs_store().lock() {
        if !guard.contains_key(&eng_key) && guard.len() >= MAX_PINYIN_ENGINES {
            if let Some(&evict) = guard.keys().next() {
                guard.remove(&evict);
            }
        }
        let map = guard.entry(eng_key).or_default();
        if !map.contains_key(k) && map.len() >= MAX_PREF_KEYS_PER_ENGINE {
            if let Some(evict_k) = map.keys().next().cloned() {
                map.remove(&evict_k);
            }
        }
        map.insert(k.to_string(), v.to_string());
    }
}

fn preferred_session_choice(eng_key: usize, seg_key: &str) -> Option<String> {
    let k = seg_key.trim();
    if k.is_empty() {
        return None;
    }
    prefs_store()
        .lock()
        .ok()
        .and_then(|g| g.get(&eng_key).and_then(|m| m.get(k).cloned()))
}

pub fn has_buffer(eng_key: usize) -> bool {
    with_state_ref(eng_key, |st| !st.raw_pinyin.is_empty())
}

pub fn reset_state(eng_key: usize) {
    if let Ok(mut guard) = state_store().lock() {
        if let Some(st) = guard.get_mut(&eng_key) {
            *st = PinyinRuntimeState::default();
        }
    }
}

pub fn clear_engine_state(eng_key: usize) {
    if let Ok(mut guard) = state_store().lock() {
        guard.remove(&eng_key);
    }
    if let Ok(mut pguard) = prefs_store().lock() {
        pguard.remove(&eng_key);
    }
}

pub fn make_preedit(eng_key: usize) -> String {
    with_state_ref(eng_key, |st| format_preedit(st))
}

pub fn active_commit_text(eng_key: usize) -> String {
    with_state_ref(eng_key, |st| format_active_text(st))
}

fn format_preedit(st: &PinyinRuntimeState) -> String {
    if st.raw_pinyin.is_empty() {
        return String::new();
    }
    if st.seg_key.is_empty() {
        return st.raw_pinyin.clone();
    }
    if st.pending_tail.is_empty() {
        st.seg_key.clone()
    } else {
        format!("{}'{}", st.seg_key, st.pending_tail)
    }
}

fn format_active_text(st: &PinyinRuntimeState) -> String {
    if st.raw_pinyin.is_empty() {
        return String::new();
    }
    let head = st
        .candidates
        .get(st.candidate_idx)
        .cloned()
        .unwrap_or_else(|| st.raw_pinyin.clone());
    if st.pending_tail.is_empty() || head == st.raw_pinyin {
        head
    } else {
        format!("{}{}", head, st.pending_tail)
    }
}

fn recompute_candidates(
    st: &mut PinyinRuntimeState,
    eng_key: usize,
    lexicon: &LexiconManager,
    router: &ViterbiRouter,
    transitions: &mut TransitionEngine,
    last_committed_word: &str,
) {
    st.candidates.clear();
    st.candidate_idx = 0;
    st.seg_key.clear();
    st.pending_tail.clear();

    if st.raw_pinyin.is_empty() {
        return;
    }

    let seg = segment_pinyin(&st.raw_pinyin);
    st.pending_tail = seg.pending_tail.clone();

    if !seg.syllables.is_empty() {
        let key_parts: Vec<String> = seg
            .syllables
            .iter()
            .map(|s| match s.explicit_tone {
                Some(t) => format!("{}'{}", s.raw, t),
                None => s.raw.clone(),
            })
            .collect();
        st.seg_key = key_parts.join("'");
    }

    if seg.syllables.is_empty() || seg.has_unmatched {
        st.candidates.push(st.raw_pinyin.clone());
        return;
    }

    let slots: Vec<PinyinSlot> = seg
        .syllables
        .iter()
        .map(|s| PinyinSlot {
            bases: s.bases.clone(),
            explicit_tone: s.explicit_tone,
        })
        .collect();
    let n = slots.len();

    let dag_builder = LatticeDAG::new(lexicon);
    let dag = dag_builder.build_dag_from_pinyin_slots(&slots);
    let prefix = (!last_committed_word.is_empty()).then_some(last_committed_word);
    let _neural_ctx_guard = crate::router::neural_reranker::ScopedContextPrefix::for_engine(eng_key);

    let (best_nodes, _) =
        router.solve_best_path_with_prefix(n, &dag, Some(transitions), prefix);
    let top1_word: String = best_nodes.iter().map(|nd| nd.word.as_str()).collect();

    let mut seen: HashSet<String> = HashSet::new();
    if let Some(pref) = preferred_session_choice(eng_key, &st.seg_key) {
        if !pref.is_empty() && seen.insert(pref.clone()) {
            st.candidates.push(pref);
        }
    }
    if !top1_word.is_empty() && seen.insert(top1_word.clone()) {
        st.candidates.push(top1_word);
    }

    // 1. 若為 1～4 音節，優先納入詞庫完全匹配詞條（依權重排序，確保單字／雙字詞選字齊全）
    if n <= 4 {
        let mut exact_matches: Vec<(String, u32)> = Vec::new();
        let mut combos: Vec<Vec<&str>> = vec![Vec::with_capacity(n)];
        for slot in &slots {
            let mut next_c = Vec::new();
            for p in &combos {
                for b in &slot.bases {
                    if next_c.len() >= 16 {
                        break;
                    }
                    let mut c = p.clone();
                    c.push(b.as_str());
                    next_c.push(c);
                }
            }
            combos = next_c;
        }
        let has_tone = slots.iter().any(|s| s.explicit_tone.is_some());
        for combo in combos {
            let notone = combo.join(" ");
            lexicon.for_each_bopomofo_match(&notone, false, |entry| {
                if n >= 2 && (entry.weight < 90 || entry.category == "moe_unattested2") {
                    return;
                }
                if has_tone {
                    let mut es = entry.bopomofo.split_whitespace();
                    for slot in &slots {
                        let Some(sb) = es.next() else { return };
                        if let Some(t) = slot.explicit_tone {
                            let ok = HsuSyllable::from_bopomofo_display(sb)
                                .map(|hs| hs.tone == t)
                                .unwrap_or(false);
                            if !ok {
                                return;
                            }
                        }
                    }
                    if es.next().is_some() {
                        return;
                    }
                }
                exact_matches.push((entry.word.to_string(), entry.weight));
            });
        }
        exact_matches.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        for (w, _) in exact_matches {
            if st.candidates.len() >= 40 {
                break;
            }
            if seen.insert(w.clone()) {
                st.candidates.push(w);
            }
        }
    }

    // 2. 多音節補充 Diverse N-Best 整句候選
    let nbest = router.solve_diverse_nbest_paths_with_prefix(
        n,
        &dag,
        Some(transitions),
        prefix,
        8,
        16,
    );
    for (nodes, _) in nbest {
        if st.candidates.len() >= 44 {
            break;
        }
        let sentence: String = nodes.iter().map(|nd| nd.word.as_str()).collect();
        if !sentence.is_empty() && seen.insert(sentence.clone()) {
            st.candidates.push(sentence);
        }
    }

    // 3. 最後附帶原始拼音字串（方便偶發英文混打救援）
    if seen.insert(st.raw_pinyin.clone()) {
        st.candidates.push(st.raw_pinyin.clone());
    }
}

fn build_resp(st: &PinyinRuntimeState, action: &str, mode: &str, committed: &str) -> EngineResponse {
    let composed = if committed.is_empty() {
        format_active_text(st)
    } else {
        String::new()
    };
    let cursor_pos = composed.chars().count();
    let active_cand = st
        .candidates
        .get(st.candidate_idx)
        .cloned()
        .unwrap_or_default();
    EngineResponse {
        action: action.to_string(),
        mode: mode.to_string(),
        preedit: if committed.is_empty() {
            format_preedit(st)
        } else {
            String::new()
        },
        composed,
        candidates: if committed.is_empty() {
            st.candidates.clone()
        } else {
            Vec::new()
        },
        active_candidate: if committed.is_empty() {
            active_cand
        } else {
            String::new()
        },
        candidate_idx: if committed.is_empty() { st.candidate_idx } else { 0 },
        cursor_pos,
        q_press_count: 0,
        committed_chunk: committed.to_string(),
    }
}

pub fn process_key(
    eng_key: usize,
    ch: char,
    lexicon: &LexiconManager,
    router: &ViterbiRouter,
    transitions: &mut TransitionEngine,
    last_committed_word: &str,
) -> EngineResponse {
    with_state_mut(eng_key, |st| {
        if ch == ' ' {
            if st.raw_pinyin.is_empty() {
                return build_resp(st, "pass", "pinyin", " ");
            }
            let chosen_core = st
                .candidates
                .get(st.candidate_idx)
                .cloned()
                .unwrap_or_else(|| st.raw_pinyin.clone());
            if !st.seg_key.is_empty() && chosen_core != st.raw_pinyin {
                record_session_choice(eng_key, &st.seg_key, &chosen_core);
            }
            let commit_text = format_active_text(st);
            *st = PinyinRuntimeState::default();
            return build_resp(st, "commit", "pinyin", &commit_text);
        }

        if ch == '\n' || ch == '\r' {
            if st.raw_pinyin.is_empty() {
                return build_resp(st, "pass", "pinyin", "");
            }
            let chosen_core = st
                .candidates
                .get(st.candidate_idx)
                .cloned()
                .unwrap_or_else(|| st.raw_pinyin.clone());
            if !st.seg_key.is_empty() && chosen_core != st.raw_pinyin {
                record_session_choice(eng_key, &st.seg_key, &chosen_core);
            }
            let commit_text = format_active_text(st);
            *st = PinyinRuntimeState::default();
            return build_resp(st, "commit", "pinyin", &commit_text);
        }

        if ch == '\x08' {
            if st.raw_pinyin.pop().is_none() {
                return build_resp(st, "pass", "pinyin", "");
            }
            if st.raw_pinyin.is_empty() {
                *st = PinyinRuntimeState::default();
                return build_resp(st, "clear", "pinyin", "");
            }
            recompute_candidates(st, eng_key, lexicon, router, transitions, last_committed_word);
            return build_resp(st, "update_preedit", "pinyin", "");
        }

        if ch == '\x1b' {
            if st.raw_pinyin.is_empty() {
                return build_resp(st, "pass", "pinyin", "");
            }
            *st = PinyinRuntimeState::default();
            return build_resp(st, "clear", "pinyin", "");
        }

        // `'` 後接 1..=5 作為顯式聲調濾波（如 `si'4`）
        if st.raw_pinyin.ends_with('\'') && ('1'..='5').contains(&ch) {
            st.raw_pinyin.push(ch);
            recompute_candidates(st, eng_key, lexicon, router, transitions, last_committed_word);
            return build_resp(st, "update_preedit", "pinyin", "");
        }

        // 候選清單非空時，數字鍵 1..=9 直接選取目前分頁第 k 項候選並上屏
        if ('1'..='9').contains(&ch) && !st.candidates.is_empty() {
            let offset = (ch as usize) - ('1' as usize);
            let page_base = (st.candidate_idx / 9) * 9;
            let pick_idx = page_base + offset;
            if let Some(chosen) = st.candidates.get(pick_idx).cloned() {
                if !st.seg_key.is_empty() && chosen != st.raw_pinyin {
                    record_session_choice(eng_key, &st.seg_key, &chosen);
                }
                let commit_text = if st.pending_tail.is_empty() || chosen == st.raw_pinyin {
                    chosen
                } else {
                    format!("{}{}", chosen, st.pending_tail)
                };
                *st = PinyinRuntimeState::default();
                return build_resp(st, "commit", "pinyin", &commit_text);
            }
        }

        if ch.is_ascii_alphabetic() || ch == '\'' || matches!(ch, 'ü' | 'Ü' | 'ǖ' | 'ǘ' | 'ǚ' | 'ǜ') {
            if st.raw_pinyin.len() < 96 {
                st.raw_pinyin.push(ch);
                recompute_candidates(st, eng_key, lexicon, router, transitions, last_committed_word);
            }
            return build_resp(st, "update_preedit", "pinyin", "");
        }

        // 其他非拼音字元：先將緩衝結算，交由外層引擎決定標點或直出
        build_resp(st, "pass", "pinyin", "")
    })
}

pub fn process_key_str(
    eng_key: usize,
    key_str: &str,
    from_popup: bool,
    lexicon: &LexiconManager,
    router: &ViterbiRouter,
    transitions: &mut TransitionEngine,
    last_committed_word: &str,
) -> EngineResponse {
    if key_str.chars().count() == 1 {
        let ch = key_str.chars().next().unwrap();
        return process_key(eng_key, ch, lexicon, router, transitions, last_committed_word);
    }
    match key_str {
        "Backspace" | "backspace" => {
            process_key(eng_key, '\x08', lexicon, router, transitions, last_committed_word)
        }
        "Escape" | "escape" | "Esc" | "esc" => {
            process_key(eng_key, '\x1b', lexicon, router, transitions, last_committed_word)
        }
        "Return" | "return" | "Enter" | "enter" => {
            process_key(eng_key, '\n', lexicon, router, transitions, last_committed_word)
        }
        "Space" | "space" => {
            process_key(eng_key, ' ', lexicon, router, transitions, last_committed_word)
        }
        "Down" | "down" | "Right" | "right" => with_state_mut(eng_key, |st| {
            if st.candidates.is_empty() {
                return build_resp(st, "none", "pinyin", "");
            }
            if from_popup {
                st.candidate_idx = (st.candidate_idx + 1) % st.candidates.len();
            }
            build_resp(st, "show_candidate_popup", "candidates", "")
        }),
        "Up" | "up" | "Left" | "left" => with_state_mut(eng_key, |st| {
            if st.candidates.is_empty() {
                return build_resp(st, "none", "pinyin", "");
            }
            if from_popup && st.candidate_idx > 0 {
                st.candidate_idx -= 1;
                return build_resp(st, "show_candidate_popup", "candidates", "");
            }
            build_resp(st, "update_preedit", "pinyin", "")
        }),
        "PageDown" | "pagedown" | "Next" | "next" => with_state_mut(eng_key, |st| {
            if st.candidates.is_empty() {
                return build_resp(st, "none", "pinyin", "");
            }
            let step = 9.min(st.candidates.len());
            st.candidate_idx = (st.candidate_idx + step) % st.candidates.len();
            build_resp(st, "show_candidate_popup", "candidates", "")
        }),
        "PageUp" | "pageup" | "Prior" | "prior" => with_state_mut(eng_key, |st| {
            if st.candidates.is_empty() {
                return build_resp(st, "none", "pinyin", "");
            }
            let step = 9 % st.candidates.len();
            st.candidate_idx = (st.candidate_idx + st.candidates.len() - step) % st.candidates.len();
            build_resp(st, "show_candidate_popup", "candidates", "")
        }),
        _ => with_state_ref(eng_key, |st| build_resp(st, "none", "pinyin", "")),
    }
}

/// 由 `RuhiEngine::select_candidate` 呼叫：套用候選索引而不重複觸發緩衝清除（交由上層統一結算或更新）
pub fn set_candidate_idx(eng_key: usize, idx: usize) -> Option<String> {
    with_state_mut(eng_key, |st| {
        if idx < st.candidates.len() {
            st.candidate_idx = idx;
            let chosen = st.candidates[idx].clone();
            if !st.seg_key.is_empty() && chosen != st.raw_pinyin {
                record_session_choice(eng_key, &st.seg_key, &chosen);
            }
            Some(chosen)
        } else {
            None
        }
    })
}
