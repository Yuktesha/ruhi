//! # `wiki_lookup` — Strict Opt-In 公開維基百科人物簡介輔助模組
//!
//! 隱私鐵律：
//! - 預設 100% 離線，絕不於背景自動傳送任何自建詞彙至網路；
//! - 僅當使用者針對已標記 `[ 公眾人物／名人 ]` 的詞條主動按下
//!   `[ 從維基百科帶入簡介 ]` 按鈕時，才單次查詢中文維基百科公開 REST 摘要 API，
//!   試填性別、西元出生年與職稱標籤供使用者確認後儲存。

use crate::http_client::http_get_with_headers;
use ruhi::router::user_sem_profile::EntityGender;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WikiPersonHint {
    pub gender: EntityGender,
    pub birth_year: u16,
    pub title_hint: String,
    pub summary: String,
}

/// UTF-8 URL 百分號編碼（RFC 3986 unreserved 字元保留，其餘位元組轉 `%XX`）
pub fn percent_encode_utf8(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 3);
    for b in input.as_bytes() {
        let is_unreserved =
            b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~');
        if is_unreserved {
            out.push(*b as char);
        } else {
            out.push('%');
            out.push_str(&format!("{b:02X}"));
        }
    }
    out
}

fn extract_birth_year_from_text(text: &str) -> u16 {
    let chars: Vec<char> = text.chars().collect();
    for i in 0..chars.len().saturating_sub(4) {
        if chars[i..i + 4].iter().all(|c| c.is_ascii_digit()) {
            let prev_is_digit = i > 0 && chars[i - 1].is_ascii_digit();
            let next_ch = chars.get(i + 4).copied();
            if !prev_is_digit && matches!(next_ch, Some('年' | '－' | '-' | '—' | '–')) {
                let s: String = chars[i..i + 4].iter().collect();
                if let Ok(yr) = s.parse::<u16>() {
                    if (1900..=2025).contains(&yr) {
                        return yr;
                    }
                }
            }
        }
    }
    0
}

fn extract_gender_from_text(text: &str) -> EntityGender {
    let female_cues = [
        "女性", "女政治", "女演員", "女歌手", "女主持人", "女作家", "女導演", "女運動員",
        "女律師", "女醫師", "女教師", "女法官", "女記者", "女人", "她",
    ];
    let male_cues = [
        "男性", "男政治", "男演員", "男歌手", "男主持人", "男作家", "男導演", "男運動員",
        "男律師", "男醫師", "男教師", "男法官", "男記者", "男人", "他",
    ];
    let f_hit = female_cues.iter().any(|kw| text.contains(kw));
    let m_hit = male_cues.iter().any(|kw| text.contains(kw));
    match (m_hit, f_hit) {
        (true, false) => EntityGender::Male,
        (false, true) => EntityGender::Female,
        _ => EntityGender::Unknown,
    }
}

fn clean_title_hint(description: &str, extract: &str) -> String {
    let role_keywords = [
        "立法委員", "議員", "總統", "副總統", "院長", "部長", "市長", "縣長", "主席",
        "法官", "律師", "檢察官", "學者", "教授", "研究者", "科學家", "醫師", "醫生",
        "工程師", "創辦人", "執行長", "董事長", "導演", "編劇", "演員", "歌手", "作曲家",
        "作家", "藝術家", "主播", "主持人", "記者", "運動員", "選手", "教練",
    ];
    let mut picked: Vec<&str> = Vec::new();
    for kw in role_keywords {
        if description.contains(kw) || extract.contains(kw) {
            if !picked.contains(&kw) {
                picked.push(kw);
                if picked.len() >= 2 {
                    break;
                }
            }
        }
    }
    if !picked.is_empty() {
        return picked.join("、");
    }
    let raw = description.trim();
    if raw.is_empty() {
        return String::new();
    }
    let first_part = raw.split(['，', ',', '；', ';']).next().unwrap_or(raw).trim();
    let mut end = first_part.len().min(32);
    while end > 0 && !first_part.is_char_boundary(end) {
        end -= 1;
    }
    first_part[..end].to_string()
}

/// 解析中文維基百科 REST summary JSON 回應，抽出性別、出生西元年與職稱短標籤
pub fn parse_zh_wiki_summary_json(json_raw: &str) -> Option<WikiPersonHint> {
    let val: serde_json::Value = serde_json::from_str(json_raw).ok()?;
    let description = val
        .get("description")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    let extract = val
        .get("extract")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    if description.is_empty() && extract.is_empty() {
        return None;
    }
    let combined = format!("{description}\n{extract}");
    let gender = extract_gender_from_text(&combined);
    let birth_year = extract_birth_year_from_text(&combined);
    let title_hint = clean_title_hint(description, extract);
    let summary = if !description.is_empty() {
        description.to_string()
    } else {
        extract.chars().take(64).collect()
    };
    Some(WikiPersonHint {
        gender,
        birth_year,
        title_hint,
        summary,
    })
}

/// Opt-In 單次查詢中文維基百科公開人物摘要（僅於使用者明確點擊按鈕時呼叫）
pub fn fetch_zh_wiki_person_hint(name: &str) -> Result<WikiPersonHint, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("請先輸入欲查詢的公眾人物名稱。".to_string());
    }
    let encoded = percent_encode_utf8(trimmed);
    let url = format!("https://zh.wikipedia.org/api/rest_v1/page/summary/{encoded}");
    let resp = http_get_with_headers(
        &url,
        "RuhI-Settings/1.0 (https://github.com/ruhos; opt-in-lookup)",
        &[("Accept", "application/json")],
        6,
    )?;
    if resp.status == 404 {
        return Err(format!("中文維基百科查無「{trimmed}」條目。"));
    }
    if !(200..300).contains(&resp.status) {
        return Err(format!("維基百科回應狀態碼 {}", resp.status));
    }
    let text = resp.text();
    parse_zh_wiki_summary_json(&text)
        .ok_or_else(|| format!("無法自「{trimmed}」的維基摘要解析出簡介欄位。"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_percent_encode_utf8() {
        assert_eq!(percent_encode_utf8("ABC_1"), "ABC_1");
        assert_eq!(
            percent_encode_utf8("沈伯洋"),
            "%E6%B2%88%E4%BC%AF%E6%B4%8B"
        );
    }

    #[test]
    fn test_parse_zh_wiki_summary_json_person_fields() {
        let male_json = r#"{
            "title": "沈伯洋",
            "description": "臺灣犯罪學學者、政治人物",
            "extract": "沈伯洋（1982年6月7日—），中華民國男性學者、政治人物，現任第十一屆立法委員。"
        }"#;
        let h1 = parse_zh_wiki_summary_json(male_json).expect("should parse male legislator");
        assert_eq!(h1.gender, EntityGender::Male);
        assert_eq!(h1.birth_year, 1982);
        assert!(h1.title_hint.contains("立法委員"));

        let female_json = r#"{
            "title": "範例女星",
            "description": "臺灣女演員",
            "extract": "某女星（1990年1月2日—），臺灣女演員與主持人，代表作為《某電影》。"
        }"#;
        let h2 = parse_zh_wiki_summary_json(female_json).expect("should parse female actor");
        assert_eq!(h2.gender, EntityGender::Female);
        assert_eq!(h2.birth_year, 1990);
        assert!(h2.title_hint.contains("演員"));

        assert!(parse_zh_wiki_summary_json(r#"{"title":"empty"}"#).is_none());
    }
}
