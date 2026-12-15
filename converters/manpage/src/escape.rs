//! Roff character escaping utilities.
//!
//! This module provides the `manify` function that escapes text for safe inclusion
//! in roff/troff output. It handles special characters, escape sequences, and
//! whitespace normalization.
//!
//! The implementation is equivalent to Asciidoctor's `manify` method but targets
//! modern GNU groff only, avoiding portability conditionals.

use std::borrow::Cow;

/// Escape modes for different content types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum EscapeMode {
    /// Remove horizontal whitespace around wrapped newlines.
    /// Preserve repeated spaces and tabs within each line.
    /// Retain a leading separator when text continues an inline fragment.
    #[default]
    Normalize,

    /// Preserve whitespace (for code blocks, literals).
    /// Expands tabs and preserves multiple spaces.
    Preserve,

    /// Collapse all whitespace including wrapped lines.
    /// Used for inline content.
    Collapse,
}

/// Escape text for safe inclusion in roff output.
///
/// This is the main text processing function for manpage output, equivalent
/// to Asciidoctor's `manify` method.
///
/// # Arguments
///
/// * `text` - The text to escape
/// * `mode` - How to handle whitespace
///
/// # Returns
///
/// The escaped text safe for roff output.
#[must_use]
pub(crate) fn manify(text: &str, mode: EscapeMode) -> Cow<'_, str> {
    let prefix = plain_prefix(text, mode);
    if prefix == text.len() {
        return Cow::Borrowed(text);
    }
    let mut result = String::new();
    let mut start = 0;
    let mut line_start = if text[..prefix].ends_with('\n') {
        prefix
    } else {
        0
    };
    for (offset, ch) in text[prefix..].char_indices() {
        let i = offset + prefix;
        let replacement = match ch {
            '\\' => "\\e",
            '\'' => "\\(aq",
            '-' => "\\-",
            '.' if i == line_start => "\\&.",
            // A replacement that begins with a period can also start a request.
            '…' if i == line_start => "\\&.\\|.\\|.",
            '\t' if mode == EscapeMode::Preserve => "        ",
            '\n' if mode == EscapeMode::Preserve => {
                line_start = i + 1;
                continue;
            }
            '\n' if mode == EscapeMode::Normalize => {
                line_start = i + 1;
                "\n"
            }
            ' ' | '\t' if mode == EscapeMode::Normalize && i == line_start && i > 0 => {
                // Skip wrapped indentation, keeping the next glyph at the line start.
                line_start += 1;
                start = line_start;
                continue;
            }
            c if mode == EscapeMode::Collapse && c.is_ascii_whitespace() => {
                if i > 0
                    && text
                        .as_bytes()
                        .get(i - 1)
                        .is_some_and(u8::is_ascii_whitespace)
                {
                    ""
                } else if c == ' ' {
                    continue;
                } else {
                    " "
                }
            }
            _ if ch.is_ascii() => continue,
            _ => {
                let Some(glyph) = roff_glyph(ch) else {
                    continue;
                };
                glyph
            }
        };

        // Copy unchanged spans only when we encounter the first replacement.
        // Trim the source span, never a space emitted by a previous roff escape.
        if start == 0 {
            result.reserve(text.len() + text.len() / 4);
        }
        let span = &text[start..i];
        if ch == '\n' && mode == EscapeMode::Normalize {
            result.push_str(span.trim_end_matches([' ', '\t']));
        } else {
            result.push_str(span);
        }
        result.push_str(replacement);
        start = i + ch.len_utf8();
    }

    if start == 0 {
        Cow::Borrowed(text)
    } else {
        result.push_str(&text[start..]);
        Cow::Owned(result)
    }
}

/// Stop at the first byte that might affect the output. In preserved text a
/// newline is cheap, but a period after it could start a roff request. In
/// normalized text the newline itself always takes us to the full scanner.
fn plain_prefix(text: &str, mode: EscapeMode) -> usize {
    if mode == EscapeMode::Collapse || text.starts_with('.') {
        return 0;
    }
    let boundary = if mode == EscapeMode::Preserve {
        b'.'
    } else {
        b'\n'
    };
    #[expect(
        clippy::needless_bitwise_bool,
        reason = "short-circuiting prevents vectorization of the byte comparisons"
    )]
    let special = |b: u8| {
        !b.is_ascii() | (b == boundary) | (b == b'\\') | (b == b'\'') | (b == b'-') | (b == b'\t')
    };

    // Evaluate the whole group so LLVM can compare bytes in parallel.
    let mut prefix = 0;
    for chunk in text.as_bytes().as_chunks::<32>().0 {
        if chunk.iter().fold(false, |any, &b| any | special(b)) {
            break;
        }
        prefix += 32;
    }
    prefix + text[prefix..].bytes().take_while(|&b| !special(b)).count()
}

fn roff_glyph(ch: char) -> Option<&'static str> {
    Some(match ch {
        '—' => "\\(em",
        '–' => "\\(en",
        '‘' => "\\(oq",
        '’' => "\\(cq",
        '“' => "\\(lq",
        '”' => "\\(rq",
        '…' => ".\\|.\\|.",
        '©' => "\\(co",
        '®' => "\\(rg",
        '™' => "\\(tm",
        '°' => "\\(de",
        '\u{00a0}' => "\\ ",
        '•' => "\\(bu",
        '→' => "\\(->",
        '←' => "\\(<-",
        '⇒' => "\\(rA",
        '⇐' => "\\(lA",
        '\u{2009}' => "\\|",
        '\u{200b}' => "\\&",
        _ => return None,
    })
}

/// Escape text for use in double-quoted strings.
///
/// Used for `.TH` arguments and other contexts requiring quoted strings.
#[must_use]
pub(crate) fn escape_quoted(text: &str) -> Cow<'_, str> {
    if !text.contains(['"', '\\', '\'']) {
        return Cow::Borrowed(text);
    }

    let result = text
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\'', "\\(aq");

    Cow::Owned(result)
}

/// Escape untrusted text for a double-quoted roff macro argument.
#[must_use]
pub(crate) fn escape_roff_macro_argument(text: &str) -> String {
    let rendered = manify(text, EscapeMode::Collapse);
    match escape_rendered_roff_macro_argument(&rendered) {
        Cow::Borrowed(_) => rendered.into_owned(),
        Cow::Owned(escaped) => escaped,
    }
}

/// Keep converter-produced roff escapes while making a quoted argument atomic.
#[must_use]
pub(crate) fn escape_rendered_roff_macro_argument(text: &str) -> Cow<'_, str> {
    if !text.contains(['"', '\n', '\r']) {
        return Cow::Borrowed(text);
    }

    Cow::Owned(text.replace('"', "\\(dq").replace(['\n', '\r'], " "))
}

/// Convert text to uppercase for section titles.
///
/// Manpage convention is to uppercase level-1 section titles (NAME, SYNOPSIS, etc.).
/// A numeric character reference is markup rather than prose, so `&#x2019;`
/// keeps its lowercase `x`, matching asciidoctor's PCDATA upper-casing.
#[must_use]
pub(crate) fn uppercase_title(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("&#") {
        let (before, reference) = rest.split_at(start);
        result.push_str(&before.to_uppercase());
        let Some(end) = reference.find(';') else {
            // Not a character reference after all: upper-case it with the rest.
            rest = reference;
            break;
        };
        result.push_str(&reference[..=end]);
        rest = &reference[end + 1..];
    }
    result.push_str(&rest.to_uppercase());
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_manify_plain_text() {
        assert_eq!(manify("hello world", EscapeMode::Normalize), "hello world");
    }

    #[test]
    fn test_manify_backslash() {
        assert_eq!(
            manify("path\\to\\file", EscapeMode::Normalize),
            "path\\eto\\efile"
        );
    }

    #[test]
    fn test_manify_hyphen() {
        assert_eq!(manify("--option", EscapeMode::Normalize), "\\-\\-option");
    }

    #[test]
    fn test_manify_leading_period() {
        assert_eq!(manify(".hidden", EscapeMode::Normalize), "\\&.hidden");
    }

    #[test]
    fn manify_protects_replaced_ellipsis_at_line_start() {
        assert_eq!(
            manify("…\n…", EscapeMode::Preserve),
            "\\&.\\|.\\|.\n\\&.\\|.\\|."
        );
        assert_eq!(manify("word…", EscapeMode::Preserve), "word.\\|.\\|.");
    }

    #[test]
    fn test_manify_em_dash() {
        assert_eq!(
            manify("foo\u{2014}bar", EscapeMode::Normalize),
            "foo\\(embar"
        );
    }

    #[test]
    fn test_manify_quotes() {
        assert_eq!(
            manify("\u{201C}quoted\u{201D}", EscapeMode::Normalize),
            "\\(lqquoted\\(rq"
        );
    }

    #[test]
    fn manify_keeps_literal_apostrophes_distinct_from_curly_quotes() {
        for mode in [
            EscapeMode::Normalize,
            EscapeMode::Preserve,
            EscapeMode::Collapse,
        ] {
            for (source, expected) in [
                ("'", "\\(aq"),
                ("3'4", "3\\(aq4"),
                ("_'s", "_\\(aqs"),
                ("Sam's", "Sam\\(aqs"),
                ("pré'été", "pré\\(aqété"),
                ("‘Sam’s’", "\\(oqSam\\(cqs\\(cq"),
                ("'Sam’s'", "\\(aqSam\\(cqs\\(aq"),
            ] {
                assert_eq!(manify(source, mode), expected, "{mode:?}: {source}");
            }
        }
        assert_eq!(
            manify("'first\n'second", EscapeMode::Preserve),
            "\\(aqfirst\n\\(aqsecond"
        );
        assert!(matches!(
            manify("plain prose", EscapeMode::Normalize),
            Cow::Borrowed(_)
        ));
    }

    #[test]
    fn test_manify_preserve_whitespace() {
        assert_eq!(manify("a\tb", EscapeMode::Preserve), "a        b");
    }

    #[test]
    fn unchanged_text_stays_borrowed() {
        for mode in [
            EscapeMode::Normalize,
            EscapeMode::Preserve,
            EscapeMode::Collapse,
        ] {
            for source in ["", "the quick brown fox", "naïve 東京."] {
                assert!(matches!(manify(source, mode), Cow::Borrowed(_)));
            }
        }
    }

    #[test]
    fn protect_requests_after_non_ascii_text_and_wrapped_indentation() {
        assert_eq!(manify("é\n.SH", EscapeMode::Preserve), "é\n\\&.SH");
        assert_eq!(manify("é\n \t.SH", EscapeMode::Normalize), "é\n\\&.SH");
        assert_eq!(manify("é\n \t.SH", EscapeMode::Collapse), "é .SH");
        assert_eq!(manify("é\n \t.SH", EscapeMode::Preserve), "é\n         .SH");
    }

    #[test]
    fn adjacent_escapes_preserve_authored_spacing() {
        let text = "a\u{a0} \t\n\t…--→\\'\n  .b";
        assert_eq!(
            manify(text, EscapeMode::Normalize),
            "a\\ \n\\&.\\|.\\|.\\-\\-\\(->\\e\\(aq\n\\&.b"
        );
        assert_eq!(
            manify(text, EscapeMode::Collapse),
            "a\\  .\\|.\\|.\\-\\-\\(->\\e\\(aq .b"
        );
    }

    #[test]
    fn ascii_prefix_keeps_utf8_and_line_boundaries() {
        for len in [0, 1, 30, 31, 32, 33, 63, 64, 65] {
            let prefix = "a".repeat(len);
            for (input, escaped) in [
                ("é→", "é\\(->"),
                ("--", "\\-\\-"),
                ("\\'", "\\e\\(aq"),
                ("\n.SH", "\n\\&.SH"),
                ("\n…", "\n\\&.\\|.\\|."),
            ] {
                for mode in [EscapeMode::Normalize, EscapeMode::Preserve] {
                    assert_eq!(
                        manify(&format!("{prefix}{input}"), mode),
                        format!("{prefix}{escaped}")
                    );
                }
            }
        }
    }

    #[test]
    fn test_escape_quoted() {
        assert_eq!(escape_quoted("simple"), "simple");
        assert_eq!(escape_quoted("has \"quotes\""), "has \\\"quotes\\\"");
        assert_eq!(escape_quoted("3'4 and Sam’s"), "3\\(aq4 and Sam’s");
        assert_eq!(
            escape_quoted("\\path's \"title\""),
            "\\\\path\\(aqs \\\"title\\\""
        );
    }

    #[test]
    fn roff_macro_argument_escapes_hostile_text() {
        assert_eq!(
            escape_roff_macro_argument(".target\n\"quote\\path"),
            "\\&.target \\(dqquote\\epath"
        );
        assert_eq!(escape_roff_macro_argument("'break"), "\\(aqbreak");
        assert_eq!(
            escape_roff_macro_argument("https://example.org/quote's"),
            "https://example.org/quote\\(aqs"
        );
    }

    #[test]
    fn rendered_roff_macro_argument_preserves_converter_escapes() {
        assert_eq!(
            escape_rendered_roff_macro_argument("\\fB\"label\"\n\\fP"),
            "\\fB\\(dqlabel\\(dq \\fP"
        );
    }

    #[test]
    fn test_uppercase_title() {
        assert_eq!(uppercase_title("description"), "DESCRIPTION");
        assert_eq!(uppercase_title("See Also"), "SEE ALSO");
        assert_eq!(
            uppercase_title("chars &#39; and &#x2019; here"),
            "CHARS &#39; AND &#x2019; HERE"
        );
        assert_eq!(uppercase_title("a & b"), "A & B");
        assert_eq!(uppercase_title("bare &# marker"), "BARE &# MARKER");
    }

    #[test]
    fn normalize_removes_wrapped_line_indentation() {
        assert_eq!(
            manify("line one\n  line two", EscapeMode::Normalize),
            "line one\nline two"
        );
        assert_eq!(
            manify("first\n   second\n\tthird", EscapeMode::Normalize),
            "first\nsecond\nthird"
        );
    }

    #[test]
    fn normalize_keeps_inline_spacing_and_removes_only_wrapped_indentation() {
        for (source, expected) in [
            ("a  b", "a  b"),
            ("a\tb", "a\tb"),
            ("  fragment  ", "  fragment  "),
            ("\tfragment\t", "\tfragment\t"),
            ("a \t\n \tb", "a\nb"),
            ("a\n\t  b  c", "a\nb  c"),
            ("a\n\n\tb", "a\n\nb"),
            ("\n\t.fragment", "\n\\&.fragment"),
        ] {
            assert_eq!(
                manify(source, EscapeMode::Normalize),
                expected,
                "{source:?}"
            );
        }
    }
}
