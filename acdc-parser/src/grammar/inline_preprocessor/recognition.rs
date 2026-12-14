//! Find inline preprocessing triggers and single-plus passthrough boundaries.

use regex_syntax::is_word_character;

pub(super) fn constrained_passthrough_start(previous: Option<char>) -> bool {
    previous.is_none_or(|character| {
        !is_word_character(character) && !matches!(character, ';' | ':' | '\\')
    })
}

pub(super) fn constrained_passthrough_end(source: &str, start: usize) -> Option<usize> {
    let content_start = start + 1;
    let first = source[content_start..].chars().next()?;
    // These content edges exclude ASCII whitespace, including VT/FF, but accept NBSP.
    if matches!(first, ' ' | '\t'..='\r') {
        return None;
    }

    for (relative_end, character) in source[content_start..].char_indices() {
        if character != '+' || relative_end == 0 {
            continue;
        }
        let end = content_start + relative_end;
        let last = source[content_start..end].chars().next_back()?;
        let next = source[end + 1..].chars().next();
        if !matches!(last, ' ' | '\t'..='\r') && next.is_none_or(|value| !is_word_character(value))
        {
            return Some(end);
        }
    }
    None
}

/// Search for the shared delimiter once. Ordinary links often contain
/// colons but need neither passthrough extraction nor formula controls.
pub(in crate::grammar) fn needs_macro_preprocessing(source: &str) -> bool {
    let bytes = source.as_bytes();
    memchr::memchr_iter(b':', bytes).any(|colon| {
        let (prefix, tail) = bytes.split_at(colon);
        if prefix.ends_with(b"pass") {
            return true;
        }
        if !(prefix.ends_with(b"stem")
            || prefix.ends_with(b"asciimath")
            || prefix.ends_with(b"latexmath"))
        {
            return false;
        }
        let mut controls = tail.iter().copied().skip(1).peekable();
        if controls.peek() == Some(&b'[') {
            return false;
        }
        controls
            .find(|byte| !byte.is_ascii_alphabetic() && !matches!(byte, b',' | b'+' | b'-' | b'_'))
            == Some(b'[')
    })
}

/// Skip text up to an exact macro prefix or a possible substitution.
/// Only ASCII bytes can trigger a rule, so every stop is a UTF-8 boundary.
#[expect(
    clippy::indexing_slicing,
    reason = "both scan windows are bounded by the input and markers lie within the first window"
)]
pub(super) fn unprocessed_end(input: &str, start: usize) -> usize {
    let bytes = input.as_bytes();
    // Short gaps between substitutions are common. A colon might belong
    // to a macro, so defer that case to the full window below.
    for (pos, &byte) in bytes.iter().enumerate().skip(start).take(8) {
        match byte {
            b'{' | b'+' | b'\\' | b'`' => return pos,
            b':' => break,
            _ => {}
        }
    }
    let mut pos = start;
    // Search a bounded window, including enough lookahead for a macro
    // straddling its end. Never rescan an arbitrarily long suffix after a
    // failed production. The nearest single-byte trigger bounds the search.
    while pos < bytes.len() {
        let end = (pos + 256).min(bytes.len());
        let window = &bytes[pos..end];
        let first = memchr::memchr3(b'{', b'+', b'\\', window).unwrap_or(window.len());
        let marker = memchr::memchr(b'`', &window[..first]).unwrap_or(first);
        let limit = (pos + marker + "latexmath:".len()).min(bytes.len());
        let lookahead = &bytes[pos..limit];
        for colon in memchr::memchr_iter(b':', lookahead) {
            let (prefix, rest) = lookahead.split_at(colon);
            let name = match prefix.last() {
                Some(b'd') if rest.starts_with(b":[") => "kbd",
                Some(b's') => "pass",
                Some(b'h') if prefix.ends_with(b"latexmath") => "latexmath",
                Some(b'h') => "asciimath",
                Some(b'm') => "stem",
                _ => continue,
            };
            if let Some(before) = prefix.strip_suffix(name.as_bytes())
                && before.len() < marker
            {
                return pos + before.len();
            }
        }
        if marker < window.len() {
            return pos + marker;
        }
        pos = end;
    }
    input.len()
}

#[test]
fn preprocessing_stops_only_at_possible_syntax() {
    let prefix = "passes plus keyboard shortcuts and λ ";
    for tail in [
        "asciimath:[",
        "latexmath:[",
        "stem:[",
        "kbd:[",
        "pass:",
        "{",
        "+",
        "`",
        "\\",
    ] {
        let input = format!("{prefix}{tail}");
        assert_eq!(unprocessed_end(&input, 0), prefix.len());
    }
}

#[test]
fn preprocessing_recognizes_macros_across_windows_and_stops_before_markers() {
    for width in 245..=260 {
        let prefix = "x".repeat(width);
        for tail in ["asciimath:[", "latexmath:[", "kbd:[", "stem:[", "pass:"] {
            let input = format!("{prefix}{tail}x+");
            assert_eq!(unprocessed_end(&input, 0), width);
            let earlier = format!("{prefix}{{var}}{tail}");
            assert_eq!(unprocessed_end(&earlier, 0), width);
        }
        let plain = format!("{prefix}λkbd:no passable: and other: text");
        assert_eq!(unprocessed_end(&plain, 0), plain.len());
    }
}

#[test]
fn preprocessing_distinguishes_literal_formulas_from_macro_controls() {
    for source in [
        "λ: pass:[x]",
        "a:stem:quotes[x]",
        "asciimath:-quotes,attributes[y]",
        "latexmath:abc_def[π]",
    ] {
        assert!(needs_macro_preprocessing(source), "{source}");
    }
    for source in [
        "passive:[]",
        "λ:stem:[x]",
        "latexmath: quotes[x]",
        "asciimath:ä[x]",
        "stem:quoted",
    ] {
        assert!(!needs_macro_preprocessing(source), "{source}");
    }
}
