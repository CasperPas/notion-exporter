//! Windows-safe filename helpers — ported from `notion-export.py`.
//!
//! Notion titles can contain characters that are illegal in Windows paths,
//! exceed length limits, or collide with each other. These helpers make every
//! exported filename writable and unique inside one directory.

use std::collections::HashSet;

/// Windows-reserved base names; a trailing underscore keeps them writable.
fn is_reserved(lower: &str) -> bool {
    if matches!(lower, "con" | "prn" | "aux" | "nul") {
        return true;
    }
    let bytes = lower.as_bytes();
    if bytes.len() == 4 && bytes[3].is_ascii_digit() && bytes[1..3] == *b"om" && bytes[0] == b'c'
    {
        return true; // com1..com9
    }
    bytes.len() == 4 && bytes[3].is_ascii_digit() && bytes[..3] == *b"lpt"
}

/// Make a Notion title safe as a Windows file or folder name.
///
/// Notion API returns NFC-normalized titles, so no explicit normalization
/// pass is needed (keeps the dependency list minimal).
pub fn sanitize(name: &str, fallback: &str) -> String {
    let mut s = String::with_capacity(name.len());
    let mut pending_space = false;
    for ch in name.chars() {
        let bad = matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
            || (ch as u32) < 0x20
            || ch.is_whitespace();
        if bad {
            pending_space = !s.is_empty();
        } else {
            if pending_space {
                s.push(' ');
            }
            pending_space = false;
            s.push(ch);
        }
    }
    let mut s = s.trim_matches(|c| c == ' ' || c == '.').to_string();
    if s.is_empty() {
        s = fallback.to_string();
    }
    if is_reserved(&s.to_lowercase()) {
        s.push('_');
    }
    s.chars().take(120).collect()
}

/// First free name in one directory; tracks both files and folders.
/// Mirrors Python's `unique_name`: "Foo", then "Foo 2", "Foo 3", ...
pub fn unique_name(base: &str, taken: &mut HashSet<String>) -> String {
    let mut name = base.to_string();
    let mut i = 2;
    while taken.contains(&name.to_lowercase()) {
        name = format!("{base} {i}");
        i += 1;
    }
    taken.insert(name.to_lowercase());
    name
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reserved_names_get_underscore() {
        // Case is preserved (like the Python exporter), only "_" is appended.
        assert_eq!(sanitize("con", "x"), "con_");
        assert_eq!(sanitize("COM1", "x"), "COM1_");
        assert_eq!(sanitize("Lpt9", "x"), "Lpt9_");
        assert_eq!(sanitize("console", "x"), "console"); // only exact names
    }

    #[test]
    fn illegal_chars_become_spaces_and_collapse() {
        assert_eq!(sanitize("a<b>:c/d\\e|f?g*h", "x"), "a b c d e f g h");
        assert_eq!(sanitize("  hello   world  ", "x"), "hello world");
        assert_eq!(sanitize("...", "x"), "x"); // dots trimmed -> fallback
        assert_eq!(sanitize("  ", "x"), "x");
    }

    #[test]
    fn cjk_titles_are_preserved() {
        assert_eq!(sanitize("生成AI 開発 コンサル", "x"), "生成AI 開発 コンサル");
        assert_eq!(sanitize("その他", "x"), "その他");
        assert_eq!(
            sanitize("WebRTC(hospitalia voice support)", "x"),
            "WebRTC(hospitalia voice support)"
        );
    }

    #[test]
    fn long_names_are_truncated_to_120() {
        let long = "x".repeat(200);
        assert_eq!(sanitize(&long, "x").chars().count(), 120);
    }

    #[test]
    fn unique_names_do_not_collide() {
        let mut taken = HashSet::new();
        assert_eq!(unique_name("Foo", &mut taken), "Foo");
        assert_eq!(unique_name("Foo", &mut taken), "Foo 2");
        assert_eq!(unique_name("foo", &mut taken), "foo 3"); // case-insensitive
        // "Foo 2" is taken; the counter restarts at 2 for the new base name.
        assert_eq!(unique_name("Foo 2", &mut taken), "Foo 2 2");
    }
}