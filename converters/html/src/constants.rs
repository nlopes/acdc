//! HTML entity constants for Unicode character encoding.

use std::borrow::Cow;

/// Raw text and passthroughs handle ampersands in an earlier substitution.
#[derive(Clone, Copy)]
pub(crate) enum Ampersands {
    Escape,
    AlreadyHandled,
}

/// Copy unchanged runs once, borrowing the whole input when nothing needs escaping.
pub(crate) fn encode_html_entities(text: &str, ampersands: Ampersands) -> Cow<'_, str> {
    // Ordinary ASCII text cannot contain any of the typographic entities.
    if text.is_ascii()
        && !text.contains('<')
        && !text.contains('>')
        && (matches!(ampersands, Ampersands::AlreadyHandled) || !text.contains('&'))
    {
        return Cow::Borrowed(text);
    }
    let mut result = String::new();
    let mut start = 0;
    for (offset, ch) in text.char_indices() {
        let entity = match ch {
            '&' if matches!(ampersands, Ampersands::Escape) => "&amp;",
            '<' => "&lt;",
            '>' => "&gt;",
            '\u{00a0}' => "&#160;",
            '\u{200b}' => "&#8203;",
            '\u{2060}' => "&#8288;",
            '\u{2018}' => "&#8216;",
            '\u{2019}' => "&#8217;",
            '\u{201c}' => "&#8220;",
            '\u{201d}' => "&#8221;",
            '\u{00b0}' => "&#176;",
            '\u{00a6}' => "&#166;",
            _ => continue,
        };
        if start == 0 {
            result.reserve(text.len() + entity.len());
        }
        result.push_str(&text[start..offset]);
        result.push_str(entity);
        start = offset + ch.len_utf8();
    }
    if start == 0 {
        return Cow::Borrowed(text);
    }
    result.push_str(&text[start..]);
    Cow::Owned(result)
}

/// Check if bytes starting at `start` (which should point to `&`) form a valid
/// HTML entity reference, returning the index of the closing `;` if so.
fn html_entity_end(bytes: &[u8], start: usize) -> Option<usize> {
    let after_amp = start + 1;
    let first = *bytes.get(after_amp)?;

    if first == b'#' {
        // Numeric character reference: &#digits; or &#xhex;
        let next = *bytes.get(after_amp + 1)?;
        if next == b'x' || next == b'X' {
            // Hex NCR: &#x[0-9a-fA-F]+;
            let digit_start = after_amp + 2;
            let i = run_end(bytes, digit_start, u8::is_ascii_hexdigit);
            if i > digit_start && bytes.get(i) == Some(&b';') {
                return Some(i);
            }
        } else if next.is_ascii_digit() {
            // Decimal NCR: &#[0-9]+;
            let i = run_end(bytes, after_amp + 1, u8::is_ascii_digit);
            if bytes.get(i) == Some(&b';') {
                return Some(i);
            }
        }
    } else if first.is_ascii_alphabetic() {
        // Named entity: &[a-zA-Z][a-zA-Z0-9]*;
        let i = run_end(bytes, after_amp + 1, u8::is_ascii_alphanumeric);
        if bytes.get(i) == Some(&b';') {
            return Some(i);
        }
    }

    None
}

/// Index just past the run of bytes from `start` that satisfy `accept`.
fn run_end(bytes: &[u8], start: usize, accept: fn(&u8) -> bool) -> usize {
    let run = bytes
        .get(start..)
        .map_or(0, |rest| rest.iter().take_while(|&b| accept(b)).count());
    start + run
}

/// Escape bare `&` characters to `&amp;`, preserving valid HTML entity references.
///
/// Named entities (`&euro;`), decimal NCRs (`&#167;`), and hex NCRs (`&#x00A7;`)
/// are passed through unchanged. Only `&` that does not begin a valid entity is escaped.
#[must_use]
pub(crate) fn escape_ampersands(text: &str) -> Cow<'_, str> {
    escape_preserving_references(text, false)
}

/// Escape a quoted HTML attribute that can already contain character references.
pub(crate) fn escape_attribute_preserving_references(text: &str) -> Cow<'_, str> {
    escape_preserving_references(text, true)
}

fn escape_preserving_references(text: &str, attribute: bool) -> Cow<'_, str> {
    let mut result = String::new();
    let mut start = 0;
    for (offset, byte) in text.bytes().enumerate() {
        let entity = match byte {
            b'&' if html_entity_end(text.as_bytes(), offset).is_none() => "&amp;",
            b'<' if attribute => "&lt;",
            b'>' if attribute => "&gt;",
            b'"' if attribute => "&quot;",
            _ => continue,
        };
        // All delimiters are ASCII, so both sides are UTF-8 boundaries.
        if start == 0 {
            result.reserve(text.len() + entity.len());
        }
        result.push_str(&text[start..offset]);
        result.push_str(entity);
        start = offset + 1;
    }
    if start == 0 {
        return Cow::Borrowed(text);
    }
    result.push_str(&text[start..]);
    Cow::Owned(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_encode_html_entities() {
        let encode = |text| encode_html_entities(text, Ampersands::Escape);
        assert!(matches!(encode("plain café"), Cow::Borrowed(_)));
        assert_eq!(
            encode("λ<>&\u{00a0}\u{200b}\u{2060}‘’“”°¦あ"),
            "λ&lt;&gt;&amp;&#160;&#8203;&#8288;&#8216;&#8217;&#8220;&#8221;&#176;&#166;あ"
        );
        assert_eq!(encode("&gt;"), "&amp;gt;");
        assert_eq!(
            encode_html_entities("&gt; <&>°", Ampersands::AlreadyHandled),
            "&gt; &lt;&&gt;&#176;"
        );
    }

    #[test]
    fn quoted_attributes_borrow_unchanged_values_and_preserve_references() {
        let escape = escape_attribute_preserving_references;
        for value in ["rust", "", "ü&amp;&#167;&#x00A7;"] {
            assert!(matches!(escape(value), Cow::Borrowed(_)));
        }
        assert_eq!(
            escape("λ<&amp;\"&>&#x;😃"),
            "λ&lt;&amp;&quot;&amp;&gt;&amp;#x;😃"
        );
        assert_eq!(escape_ampersands("<\"&>"), "<\"&amp;>");
    }

    #[test]
    fn test_escape_ampersands_bare() {
        assert_eq!(escape_ampersands("a & b"), "a &amp; b");
        assert_eq!(escape_ampersands("&"), "&amp;");
        assert_eq!(escape_ampersands("&&"), "&amp;&amp;");
        assert_eq!(escape_ampersands("trailing &"), "trailing &amp;");
        assert_eq!(escape_ampersands(""), "");
    }

    #[test]
    fn test_escape_ampersands_named_entities() {
        assert_eq!(escape_ampersands("&euro;"), "&euro;");
        assert_eq!(escape_ampersands("&amp;"), "&amp;");
        assert_eq!(escape_ampersands("&lt;"), "&lt;");
        assert_eq!(escape_ampersands("&gt;"), "&gt;");
        assert_eq!(escape_ampersands("&copy;"), "&copy;");
        assert_eq!(escape_ampersands("&mdash;"), "&mdash;");
    }

    #[test]
    fn test_escape_ampersands_decimal_ncr() {
        assert_eq!(escape_ampersands("&#167;"), "&#167;");
        assert_eq!(escape_ampersands("&#8212;"), "&#8212;");
    }

    #[test]
    fn test_escape_ampersands_hex_ncr() {
        assert_eq!(escape_ampersands("&#x00A7;"), "&#x00A7;");
        assert_eq!(escape_ampersands("&#X2014;"), "&#X2014;");
        assert_eq!(escape_ampersands("&#xABcd;"), "&#xABcd;");
    }

    #[test]
    fn test_escape_ampersands_invalid_entities() {
        // &; — empty name
        assert_eq!(escape_ampersands("&;"), "&amp;;");
        // &#; — no digits
        assert_eq!(escape_ampersands("&#;"), "&amp;#;");
        // &#x; — no hex digits
        assert_eq!(escape_ampersands("&#x;"), "&amp;#x;");
        // &123; — starts with digit, not alpha
        assert_eq!(escape_ampersands("&123;"), "&amp;123;");
    }

    #[test]
    fn test_escape_ampersands_edge_cases() {
        // & immediately before a valid entity
        assert_eq!(escape_ampersands("&&euro;"), "&amp;&euro;");
        // Mixed content with UTF-8
        assert_eq!(
            escape_ampersands("Price: 10 &euro; — résumé & CV"),
            "Price: 10 &euro; — résumé &amp; CV"
        );
        // Multiple entities in sequence
        assert_eq!(escape_ampersands("&lt;&gt;"), "&lt;&gt;");
    }
}
