//! Pango markup generation with word-aware Latin wrapping and exact UTF-8 caret byte offset.

fn is_word_run_char(ch: char) -> bool {
    let o = ch as u32;
    if o < 128 {
        ch.is_ascii_alphanumeric() || matches!(ch, '\'' | '-' | '_')
    } else {
        (0x00C0..=0x024F).contains(&o)
    }
}

fn char_display_units(ch: char) -> f64 {
    if (ch as u32) < 128 {
        0.55
    } else {
        1.0
    }
}

pub fn escape_pango_markup(ch: char, out: &mut String) {
    match ch {
        '&' => out.push_str("&amp;"),
        '<' => out.push_str("&lt;"),
        '>' => out.push_str("&gt;"),
        '"' => out.push_str("&quot;"),
        '\'' => out.push_str("&apos;"),
        _ => out.push(ch),
    }
}

pub fn format_comp_markup_and_caret(
    text: &str,
    cursor_pos: usize,
    sel_start: i32,
    sel_end: i32,
    max_units: f64,
) -> (String, Option<usize>) {
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    let cpos = cursor_pos.min(n);
    let has_sel = sel_start >= 0 && sel_end > sel_start;
    let s = if has_sel {
        (sel_start as usize).min(n)
    } else {
        0
    };
    let e = if has_sel {
        (sel_end as usize).clamp(s, n)
    } else {
        0
    };

    let mut parts = String::with_capacity(text.len() * 2);
    let mut plain = String::with_capacity(text.len() + 8);
    let mut caret_byte_idx: Option<usize> = None;
    let mut col_units = 0.0f64;

    let mut idx = 0usize;
    while idx < n {
        let ch = chars[idx];
        if ch == '\n' {
            if idx == cpos && !has_sel {
                caret_byte_idx = Some(plain.len());
            }
            parts.push('\n');
            plain.push('\n');
            col_units = 0.0;
            idx += 1;
            continue;
        }

        let is_word_start = is_word_run_char(ch) && (idx == 0 || !is_word_run_char(chars[idx - 1]));
        if is_word_start {
            let mut end = idx + 1;
            let mut run_w = char_display_units(ch);
            while end < n && is_word_run_char(chars[end]) {
                run_w += char_display_units(chars[end]);
                end += 1;
            }
            if col_units > 0.0 && col_units + run_w > max_units && run_w <= max_units {
                parts.push('\n');
                plain.push('\n');
                col_units = 0.0;
            }
            for (k, &wch) in chars[idx..end].iter().enumerate() {
                let abs_k = idx + k;
                let wch_w = char_display_units(wch);
                if col_units > 0.0 && col_units + wch_w > max_units {
                    parts.push('\n');
                    plain.push('\n');
                    col_units = 0.0;
                }
                if abs_k == cpos && !has_sel {
                    caret_byte_idx = Some(plain.len());
                }
                if has_sel && abs_k >= s && abs_k < e {
                    parts.push_str("<span background=\"#D2AE6D\" foreground=\"#111111\">");
                    escape_pango_markup(wch, &mut parts);
                    parts.push_str("</span>");
                } else {
                    escape_pango_markup(wch, &mut parts);
                }
                plain.push(wch);
                col_units += wch_w;
            }
            idx = end;
            continue;
        }

        let ch_w = char_display_units(ch);
        if col_units > 0.0 && col_units + ch_w > max_units {
            parts.push('\n');
            plain.push('\n');
            col_units = 0.0;
        }
        if idx == cpos && !has_sel {
            caret_byte_idx = Some(plain.len());
        }
        if has_sel && idx >= s && idx < e {
            parts.push_str("<span background=\"#D2AE6D\" foreground=\"#111111\">");
            escape_pango_markup(ch, &mut parts);
            parts.push_str("</span>");
        } else {
            escape_pango_markup(ch, &mut parts);
        }
        plain.push(ch);
        col_units += ch_w;
        idx += 1;
    }

    if cpos == n && !has_sel {
        caret_byte_idx = Some(plain.len());
    }
    (parts, caret_byte_idx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_markup_word_wrap_selection_and_caret_bytes() {
        // CJK + English word stays unbroken when moved to next line
        let (markup, caret) = format_comp_markup_and_caret("今天hello", 7, -1, -1, 4.0);
        assert_eq!(markup, "今天\nhello");
        // "今天\nhello" = 6 + 1 + 5 = 12 bytes
        assert_eq!(caret, Some(12));

        // Selection span disables caret and highlights selected range
        let (sel_m, sel_c) = format_comp_markup_and_caret("a<b&c", 2, 1, 3, 20.0);
        assert_eq!(sel_c, None);
        assert!(sel_m.contains("&lt;"));
        assert!(sel_m.contains("<span background=\"#D2AE6D\" foreground=\"#111111\">"));
    }
}
