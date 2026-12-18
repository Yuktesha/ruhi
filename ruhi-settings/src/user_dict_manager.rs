//! # `user_dict_manager` — 如喜自訂詞庫與縮略碼純 Rust 資料管理層
//!
//! 負責 `user_dict.tsv` 之解析、格式化、重複詞條清理、縮略碼正規化與原子寫入，
//! 並直接呼叫 `ruhi::lexicon::LexiconEntry` 之注音正規化與頭碼解析函式，
//! 確保設定中心介面與 `ruhi-core` 解碼引擎維持 100% 語意同構。

use ruhi::lexicon::LexiconEntry;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

/// 單筆使用者自建詞條
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserDictEntry {
    pub word: String,
    pub bopomofo: String,
    pub weight: u32,
    pub category: String,
    pub note: String,
    pub headcode: String,
    pub custom_abbrevs: Vec<String>,
}

/// 完整使用者自建詞庫文件（保留檔案頂端 `#` 註解列）
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UserDictDocument {
    pub header_comments: Vec<String>,
    pub entries: Vec<UserDictEntry>,
}

/// 標準三行標頭註解
pub fn default_header_comments() -> Vec<String> {
    vec![
        "# RuhI 使用者自建詞庫 (User Custom Lexicon)".to_string(),
        "# 格式規範: WORD\tBOPOMOFO\tWEIGHT\tCATEGORY\tNOTE\tHEADCODE\tABBREVIATIONS".to_string(),
        "# 說明: 第 6 欄 HEADCODE 自動補上注音頭碼；第 7 欄起可自由輸入多個自訂縮略語（支援以 Tab 或連續空格隔開）".to_string(),
    ]
}

/// 解析 `user_dict.tsv` 路徑（Windows 或隨身可攜模式下位於根目錄；Linux / macOS 一般安裝使用 `$XDG_DATA_HOME/ruhi/user_dict.tsv` 與輸入法即時同步）
pub fn resolve_user_dict_path(root: &Path) -> PathBuf {
    if let Ok(user_dir) = std::env::var("RUHI_USER_DATA_DIR") {
        let trimmed = user_dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed).join("user_dict.tsv");
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let is_portable = std::env::var("RUHI_ROOT_DIR")
            .map(|v| !v.trim().is_empty())
            .unwrap_or(false)
            || root
                .parent()
                .map(|p| p.join("ruhi_portable.json").is_file())
                .unwrap_or(false);
        if !is_portable && !root.starts_with(std::env::temp_dir()) {
            let xdg_data_ruhi = crate::config_sync::linux_xdg_data_dir();
            if xdg_data_ruhi.is_dir() {
                return xdg_data_ruhi.join("user_dict.tsv");
            }
        }
    }
    root.join("user_dict.tsv")
}

/// 計算安全中立先驗權重（遵守不隨意打高或壓低單字先驗權重原則）
pub fn calculate_safe_weight(word: &str) -> u32 {
    match word.trim().chars().count() {
        0 | 1 => 600,
        2 => 750,
        3 => 820,
        _ => 880,
    }
}

/// 解析使用者輸入之自訂縮略碼字串（支援空白、逗號、分號、Tab 分隔）
pub fn parse_abbrev_input(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for token in raw.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '，' | '；')) {
        let t = token.trim();
        if t.is_empty() {
            continue;
        }
        let norm = if t.is_ascii() {
            t.to_ascii_lowercase()
        } else {
            t.to_string()
        };
        if seen.insert(norm.clone()) {
            out.push(norm);
        }
    }
    out
}

/// 解析 `user_dict.tsv` 純文字內容
pub fn parse_user_dict_str(raw: &str) -> UserDictDocument {
    let mut header_comments = Vec::new();
    let mut entries = Vec::new();

    for (idx, line) in raw.lines().enumerate() {
        let cleaned_line = line.trim_start_matches('\u{feff}');
        let trimmed = cleaned_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with('#') {
            if entries.is_empty() {
                header_comments.push(trimmed.to_string());
            }
            continue;
        }
        if idx == 0 && (trimmed.contains("WORD") || trimmed.contains("詞彙")) {
            continue;
        }

        let parts: Vec<&str> = cleaned_line.trim_end_matches('\r').split('\t').collect();
        let word = parts.first().map(|s| s.trim_start_matches('\u{feff}').trim()).unwrap_or("");
        if word.is_empty() {
            continue;
        }
        let raw_bpm = parts.get(1).map(|s| s.trim()).unwrap_or("");
        let norm_bpm = if raw_bpm.is_empty() {
            String::new()
        } else {
            LexiconEntry::normalize_bpm(raw_bpm)
        };
        let weight: u32 = parts
            .get(2)
            .and_then(|s| s.trim().parse::<u32>().ok())
            .unwrap_or_else(|| calculate_safe_weight(word));
        let raw_cat = parts.get(3).map(|s| s.trim()).unwrap_or("");
        let category = if raw_cat.is_empty() {
            "user".to_string()
        } else {
            raw_cat.to_string()
        };
        let raw_note = parts.get(4).map(|s| s.trim()).unwrap_or("");
        let note = if raw_note.is_empty() {
            "TSF-Selection".to_string()
        } else {
            raw_note.to_string()
        };

        let auto_hc = LexiconEntry::extract_bpm_headcode(&norm_bpm);
        let (_hc, custom_abbrevs) = LexiconEntry::parse_user_dict_extra_columns(&parts, &auto_hc);

        entries.push(UserDictEntry {
            word: word.to_string(),
            bopomofo: norm_bpm,
            weight,
            category,
            note,
            headcode: auto_hc,
            custom_abbrevs,
        });
    }

    if header_comments.is_empty() {
        header_comments = default_header_comments();
    }

    UserDictDocument {
        header_comments,
        entries,
    }
}

/// 將 `UserDictDocument` 格式化為無 BOM UTF-8 TSV 字串（`\n` 換行）
pub fn format_user_dict(doc: &UserDictDocument) -> String {
    let mut out = String::new();
    let headers = if doc.header_comments.is_empty() {
        default_header_comments()
    } else {
        doc.header_comments.clone()
    };
    for h in headers {
        out.push_str(h.trim_end_matches('\r'));
        out.push('\n');
    }

    for entry in &doc.entries {
        let word = entry.word.trim();
        if word.is_empty() {
            continue;
        }
        let norm_bpm = if entry.bopomofo.trim().is_empty() {
            String::new()
        } else {
            LexiconEntry::normalize_bpm(entry.bopomofo.trim())
        };
        let auto_hc = LexiconEntry::extract_bpm_headcode(&norm_bpm);
        let weight = if entry.weight == 0 {
            calculate_safe_weight(word)
        } else {
            entry.weight
        };
        let cat = if entry.category.trim().is_empty() {
            "user"
        } else {
            entry.category.trim()
        };
        let note = if entry.note.trim().is_empty() {
            "TSF-Selection"
        } else {
            entry.note.trim()
        };

        // 正規化與過濾和 auto_hc 重複的縮略碼
        let mut clean_abbrevs = Vec::new();
        let mut seen = HashSet::new();
        for ab in &entry.custom_abbrevs {
            let t = ab.trim();
            if t.is_empty() {
                continue;
            }
            let norm = if t.is_ascii() {
                t.to_ascii_lowercase()
            } else {
                t.to_string()
            };
            if norm != auto_hc && seen.insert(norm.clone()) {
                clean_abbrevs.push(norm);
            }
        }

        let line = match (!auto_hc.is_empty(), !clean_abbrevs.is_empty()) {
            (true, true) => format!(
                "{word}\t{norm_bpm}\t{weight}\t{cat}\t{note}\t{auto_hc}\t{}",
                clean_abbrevs.join(" ")
            ),
            (true, false) => format!("{word}\t{norm_bpm}\t{weight}\t{cat}\t{note}\t{auto_hc}"),
            (false, true) => {
                format!("{word}\t\t{weight}\t{cat}\t{note}\t{}", clean_abbrevs.join(" "))
            }
            (false, false) => format!("{word}\t\t{weight}\t{cat}\t{note}\t"),
        };
        out.push_str(&line);
        out.push('\n');
    }

    out
}

/// 自磁碟讀取 `user_dict.tsv`；若檔案不存在則回傳含標準標頭的空文件
pub fn load_user_dict(path: &Path) -> UserDictDocument {
    match fs::read_to_string(path) {
        Ok(raw) => parse_user_dict_str(&raw),
        Err(_) => UserDictDocument {
            header_comments: default_header_comments(),
            entries: Vec::new(),
        },
    }
}

/// 以暫存檔先寫後換的原子策略寫入 `user_dict.tsv`（受保護目錄自動回退直接覆寫）
pub fn save_user_dict_atomic(path: &Path, doc: &UserDictDocument) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("建立自訂詞庫目錄失敗 ({}): {e}", parent.display()))?;
    }
    let formatted = format_user_dict(doc);
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("user_dict.tsv");
    let tmp_path = path.with_file_name(format!("{file_name}.tmp.{}", std::process::id()));

    if fs::write(&tmp_path, formatted.as_bytes()).is_ok() {
        if fs::rename(&tmp_path, path).is_ok() {
            return Ok(());
        }
        let _ = fs::remove_file(&tmp_path);
    }

    fs::write(path, formatted.as_bytes())
        .map_err(|e| format!("寫入自訂詞庫檔案失敗 ({}): {e}", path.display()))
}

fn note_priority(note: &str) -> u8 {
    let t = note.trim();
    if t.is_empty() {
        0
    } else if t == "TSF-Selection" || t == "Settings-UI" {
        1
    } else {
        2
    }
}

/// 合併相同 `word` 之重複列（保留最高權重、聯集自訂縮略碼、優先保留非空注音與較具體註記），回傳移除列數
pub fn deduplicate_entries(doc: &mut UserDictDocument) -> usize {
    let mut index_by_word: HashMap<String, usize> = HashMap::new();
    let mut deduped: Vec<UserDictEntry> = Vec::with_capacity(doc.entries.len());
    let mut removed = 0usize;

    for mut entry in doc.entries.drain(..) {
        entry.word = entry.word.trim().to_string();
        if entry.word.is_empty() {
            removed += 1;
            continue;
        }
        if let Some(&pos) = index_by_word.get(&entry.word) {
            removed += 1;
            let existing = &mut deduped[pos];
            if existing.bopomofo.trim().is_empty() && !entry.bopomofo.trim().is_empty() {
                existing.bopomofo = entry.bopomofo.clone();
                existing.headcode = LexiconEntry::extract_bpm_headcode(&existing.bopomofo);
            }
            if entry.weight > existing.weight {
                existing.weight = entry.weight;
            }
            if note_priority(&entry.note) > note_priority(&existing.note) {
                existing.note = entry.note.clone();
            }
            for ab in entry.custom_abbrevs {
                if !existing.custom_abbrevs.contains(&ab) {
                    existing.custom_abbrevs.push(ab);
                }
            }
        } else {
            index_by_word.insert(entry.word.clone(), deduped.len());
            deduped.push(entry);
        }
    }

    doc.entries = deduped;
    removed
}

/// 匯入外部 TSV 內容並與現有文件合併，回傳 `(新增筆數, 合併更新縮略碼筆數)`
pub fn import_tsv_merge(doc: &mut UserDictDocument, raw: &str) -> (usize, usize) {
    let parsed = parse_user_dict_str(raw);
    let mut index_by_word: HashMap<String, usize> = HashMap::new();
    for (idx, e) in doc.entries.iter().enumerate() {
        index_by_word.insert(e.word.clone(), idx);
    }

    let mut added = 0usize;
    let mut merged = 0usize;
    for incoming in parsed.entries {
        if let Some(&pos) = index_by_word.get(&incoming.word) {
            let existing = &mut doc.entries[pos];
            let mut changed = false;
            if existing.bopomofo.trim().is_empty() && !incoming.bopomofo.trim().is_empty() {
                existing.bopomofo = incoming.bopomofo.clone();
                existing.headcode = LexiconEntry::extract_bpm_headcode(&existing.bopomofo);
                changed = true;
            }
            if incoming.weight > existing.weight {
                existing.weight = incoming.weight;
                changed = true;
            }
            for ab in incoming.custom_abbrevs {
                if !existing.custom_abbrevs.contains(&ab) {
                    existing.custom_abbrevs.push(ab);
                    changed = true;
                }
            }
            if changed {
                merged += 1;
            }
        } else {
            index_by_word.insert(incoming.word.clone(), doc.entries.len());
            doc.entries.push(incoming);
            added += 1;
        }
    }
    (added, merged)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ruhi::lexicon::LexiconManager;

    fn make_temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "ruhi_udm_{tag}_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn test_bom_parse_and_deduplicate_entries() {
        let raw = "\u{feff}# 自訂詞庫\n\
            舶塢\tㄅㄛˊ ㄨˋ\t750\tuser\tTSF-Selection\tㄅㄨ\n\
            舶塢\tㄅㄛˊ ㄨˋ\t750\tuser\tTSF-Selection\tㄅㄨ\tbu\n\
            舶塢\tㄅㄛˊ ㄨˋ\t800\tuser\t自訂地名\tㄅㄨ\tbowu\n\
            CorelDRAW\t\t880\tuser\tTSF-Selection\tcdr\n";
        let mut doc = parse_user_dict_str(raw);
        assert_eq!(doc.entries.len(), 4);
        assert_eq!(doc.entries[3].word, "CorelDRAW");
        assert_eq!(doc.entries[3].headcode, "");
        assert_eq!(doc.entries[3].custom_abbrevs, vec!["cdr".to_string()]);

        let removed = deduplicate_entries(&mut doc);
        assert_eq!(removed, 2);
        assert_eq!(doc.entries.len(), 2);
        assert_eq!(doc.entries[0].weight, 800);
        assert_eq!(doc.entries[0].note, "自訂地名");
        assert_eq!(
            doc.entries[0].custom_abbrevs,
            vec!["bu".to_string(), "bowu".to_string()]
        );
    }

    #[test]
    fn test_roundtrip_with_ruhi_core_lexicon_manager() {
        let dir = make_temp_dir("roundtrip");
        let path = resolve_user_dict_path(&dir);

        let mut doc = UserDictDocument {
            header_comments: default_header_comments(),
            entries: vec![
                UserDictEntry {
                    word: "CorelDRAW".to_string(),
                    bopomofo: String::new(),
                    weight: 880,
                    category: "user".to_string(),
                    note: "Settings-UI".to_string(),
                    headcode: String::new(),
                    custom_abbrevs: parse_abbrev_input("cdr, C4D"),
                },
                UserDictEntry {
                    word: "微服務".to_string(),
                    bopomofo: "ㄨㄟˊ ㄈㄨˊ ㄨˋ".to_string(),
                    weight: 820,
                    category: "user".to_string(),
                    note: "TSF-Selection".to_string(),
                    headcode: "ㄨㄈㄨ".to_string(),
                    custom_abbrevs: parse_abbrev_input("wfw ms"),
                },
            ],
        };
        save_user_dict_atomic(&path, &doc).expect("原子存檔失敗");

        // 重新讀回並確認無 BOM 且縮略碼完整
        let raw_saved = fs::read_to_string(&path).unwrap();
        assert!(!raw_saved.starts_with('\u{feff}'));
        doc = load_user_dict(&path);
        assert_eq!(doc.entries.len(), 2);
        assert_eq!(
            doc.entries[0].custom_abbrevs,
            vec!["cdr".to_string(), "c4d".to_string()]
        );
        assert_eq!(doc.entries[1].headcode, "ㄨㄈㄨ");
        assert_eq!(
            doc.entries[1].custom_abbrevs,
            vec!["wfw".to_string(), "ms".to_string()]
        );

        // 透過 ruhi-core LexiconManager 實際載入驗證 100% 語意同構
        let mut mgr = LexiconManager::new();
        let loaded = mgr.load_tsv(&path, "user").expect("LexiconManager 載入失敗");
        assert_eq!(loaded, 2);

        let corel = mgr
            .entries
            .iter()
            .find(|e| e.word == "CorelDRAW")
            .expect("應載入 CorelDRAW");
        assert_eq!(
            corel.custom_abbrevs,
            vec!["cdr".to_string(), "c4d".to_string()]
        );

        let micro = mgr
            .entries
            .iter()
            .find(|e| e.word == "微服務")
            .expect("應載入 微服務");
        assert_eq!(
            micro.custom_abbrevs,
            vec!["wfw".to_string(), "ms".to_string()]
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_import_tsv_merge_avoids_duplicates() {
        let mut doc = parse_user_dict_str(
            "CorelDRAW\t\t880\tuser\tTSF-Selection\tcdr\n極簡\tㄐㄧˊ ㄐㄧㄢˇ\t750\tuser\tTSF-Selection\tㄐㄐ\n",
        );
        let incoming = "CorelDRAW\t\t900\tuser\t匯入\tcdr\tcdraw\n新詞彙\tㄒㄧㄣ ㄘˊ ㄏㄨㄟˋ\t820\tuser\t匯入\tㄒㄘㄏ\txch\n";
        let (added, merged) = import_tsv_merge(&mut doc, incoming);
        assert_eq!(added, 1);
        assert_eq!(merged, 1);
        assert_eq!(doc.entries.len(), 3);
        assert_eq!(doc.entries[0].weight, 900);
        assert_eq!(
            doc.entries[0].custom_abbrevs,
            vec!["cdr".to_string(), "cdraw".to_string()]
        );
        assert_eq!(doc.entries[2].word, "新詞彙");
        assert_eq!(doc.entries[2].custom_abbrevs, vec!["xch".to_string()]);
    }
}
