//! Naming for Notion pages that have no title.
//!
//! The tree carries metadata only, so such a page can only be named after
//! its Markdown is fetched: blank pages are dropped, the rest take a short
//! snippet of their text. The id-based fallback stays stable across runs
//! (page ids never change), which keeps resume working.

/// Snippet length shared by the tree preview and the export fallback name,
/// so a page looks the same in the tree and on disk.
pub const PREVIEW_CHARS: usize = 48;

/// Stable fallback name: the first 8 characters of the page id.
pub fn fallback(id: &str) -> String {
    format!("untitled-{}", id.chars().take(8).collect::<String>())
}

/// A page is blank when its Markdown holds no content at all. Lines that
/// carry only bare HTML tags (e.g. `<p />`, what Notion emits for an empty
/// paragraph) count as empty too.
pub fn is_blank(md: &str) -> bool {
    md.lines().all(|l| l.trim().is_empty() || is_html_stub(l))
}

/// True when a line holds only whitespace and/or bare HTML tags such as
/// `<p />` or `<br />` — no visible text at all.
fn is_html_stub(line: &str) -> bool {
    let mut rest = line.trim();
    loop {
        let Some(start) = rest.find('<') else {
            return rest.trim().is_empty();
        };
        if !rest[..start].trim().is_empty() {
            return false; // visible text before the tag
        }
        let Some(end) = rest[start..].find('>') else {
            return false; // unclosed tag: treat conservatively as content
        };
        rest = rest[start + end + 1..].trim();
    }
}

/// First `max_chars` characters of plain prose in `md`, for naming untitled
/// pages. Markdown decoration is stripped so the name reads like text, not
/// markup. Returns None when nothing extractable is found (e.g. images only).
pub fn snippet(md: &str, max_chars: usize) -> Option<String> {
    let mut text = String::new();
    for line in md.lines() {
        let clean = clean_line(line);
        if clean.is_empty() {
            continue;
        }
        if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(&clean);
        if text.chars().count() >= max_chars {
            break;
        }
    }
    // Cut at max_chars, backing off to the last space so words stay whole.
    let mut chars: Vec<char> = text.chars().collect();
    if chars.len() > max_chars {
        let mut cut = max_chars;
        while cut > 0 && !chars[cut].is_whitespace() {
            cut -= 1;
        }
        if cut == 0 {
            cut = max_chars; // single long token (e.g. CJK): hard-cut
        }
        chars.truncate(cut);
    }
    let out: String = chars.into_iter().collect();
    let out = out.trim();
    if out.is_empty() {
        None
    } else {
        Some(out.to_string())
    }
}

/// One line of Markdown -> plain prose ("" when the line carries none).
fn clean_line(line: &str) -> String {
    let mut s = line.trim();
    // Fences, rules, table rows and bare HTML stubs are not prose.
    if s.is_empty() || s.starts_with("```") || s.starts_with("---") || s.starts_with('|')
        || is_html_stub(s)
    {
        return String::new();
    }
    // Leading block markers: heading hashes, quotes, list bullets.
    s = s.trim_start_matches(['#', '>']).trim_start();
    for m in ["- ", "* ", "+ "] {
        if let Some(rest) = s.strip_prefix(m) {
            s = rest;
            break;
        }
    }
    clean_inline(s).trim().to_string()
}

/// Strip inline decoration: emphasis/code marks, image drops, link labels.
fn clean_inline(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    loop {
        let Some(i) = rest.find(['[', '!']) else {
            out.push_str(&strip_marks(rest));
            return out;
        };
        out.push_str(&strip_marks(&rest[..i]));
        if rest[i..].starts_with("![") {
            rest = after_target(&rest[i + 1..]);
        } else if rest[i..].starts_with('[') {
            match label_and_tail(&rest[i..]) {
                Some((label, tail)) => {
                    out.push_str(label);
                    rest = tail;
                }
                None => {
                    out.push('[');
                    rest = &rest[i + 1..];
                }
            }
        } else {
            out.push('!');
            rest = &rest[i + 1..];
        }
    }
}

fn strip_marks(s: &str) -> String {
    s.chars().filter(|c| !matches!(c, '*' | '`' | '~')).collect()
}

/// Given "[alt](target)" (string starts at '['), return what follows ")".
fn after_target(s: &str) -> &str {
    match s.find(']') {
        Some(j) => {
            let after = &s[j + 1..];
            match after.strip_prefix('(') {
                Some(t) => t.split_once(')').map(|(_, r)| r).unwrap_or(after),
                None => after,
            }
        }
        None => s,
    }
}

/// Given "[label](target)", return (label, what follows ")").
fn label_and_tail(s: &str) -> Option<(&str, &str)> {
    let j = s.find(']')?;
    let label = &s[1..j];
    let after = &s[j + 1..];
    let tail = match after.strip_prefix('(') {
        Some(t) => t.split_once(')').map(|(_, r)| r).unwrap_or(after),
        None => after,
    };
    Some((label, tail))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fallback_uses_first_eight_id_chars() {
        assert_eq!(fallback("abcdef1234567890"), "untitled-abcdef12");
        assert_eq!(fallback("xy"), "untitled-xy");
    }

    #[test]
    fn blank_detection() {
        assert!(is_blank(""));
        assert!(is_blank("  \n\t "));
        assert!(!is_blank("text"));
        assert!(!is_blank("# heading"));
    }

    #[test]
    fn snippet_strips_markdown_decoration() {
        let md = "# Meeting notes\n\nSee **the docs** and [guide](https://x.y) now.\n\n- first item\n- second item";
        assert_eq!(
            snippet(md, 80).unwrap(),
            "Meeting notes See the docs and guide now. first item second item"
        );
    }

    #[test]
    fn snippet_drops_images_fences_and_tables() {
        assert_eq!(snippet("![photo](p.png)", 40), None);
        assert_eq!(snippet("", 40), None);
        // Bare HTML stubs (Notion's empty-paragraph output) carry no prose.
        assert_eq!(snippet("<p />", 40), None);
        assert_eq!(snippet("<p />\nReal words here", 40).as_deref(), Some("Real words here"));
        assert!(is_blank("<p />"));
        assert!(is_blank("<p />\n\n<br />  \n"));
        assert!(!is_blank("<p />hello"));
        assert!(!is_blank("a < b > c"));
        assert_eq!(snippet("```\nhello\n```", 40).as_deref(), Some("hello"));
        assert_eq!(snippet("| a | b |", 40), None);
    }

    #[test]
    fn snippet_truncates_at_word_boundary() {
        // Accumulation stops at the first line reaching max: exactly 16.
        assert_eq!(snippet("alpha beta gamma delta", 16).unwrap(), "alpha beta gamma");
        // One long line: back off to the last space so words stay whole.
        let s = snippet("alpha beta gamma delta epsilon", 14).unwrap();
        assert_eq!(s, "alpha beta");
        assert!(s.chars().count() <= 14);
    }

    #[test]
    fn snippet_hard_cuts_single_long_tokens() {
        let s = snippet(&"一".repeat(30), 10).unwrap();
        assert_eq!(s.chars().count(), 10);
    }
}
