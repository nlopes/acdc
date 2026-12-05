//! Escaping for text that comes from merge requests and ends up in `acdc convert` input.

/// Appends `text` to `out`: control characters become spaces, `&`, `<`, `>`, `"` and `'` become
/// entities, and `extra` maps any further character to its replacement.
fn push_escaped(out: &mut String, text: &str, extra: fn(char) -> Option<&'static str>) {
    for c in text.chars() {
        if c.is_control() {
            out.push(' ');
            continue;
        }
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => match extra(c) {
                Some(replacement) => out.push_str(replacement),
                None => out.push(c),
            },
        }
    }
}

/// Escapes `text` for use as the value of a `-a name=value` attribute that a docinfo file
/// inserts without escaping.
///
/// `&`, `<`, `>`, `"` and `'` become entities. `@` becomes `&#64;`, so a value can't turn into an
/// email link. Every control character, including CR, LF, TAB and NUL, becomes a space, so a
/// value stays on one line and can go into argv.
#[must_use]
pub fn escape_attribute(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    push_escaped(&mut out, text, |c| (c == '@').then_some("&#64;"));
    out
}

/// Wraps `text` in a `pass:[…]` inline passthrough, which applies no substitutions.
///
/// `AsciiDoc` has no escape for a backslash inside the macro, so no character that could close
/// it, escape it or start another construct reaches the parser. Beyond the entities of
/// [`escape_attribute`], `\`, `]`, `[`, `+`, `{` and `}` become numeric references, which the
/// browser shows as the characters themselves.
#[must_use]
pub fn passthrough(text: &str) -> String {
    let mut out = String::from("pass:[");
    push_escaped(&mut out, text, |c| match c {
        '\\' => Some("&#92;"),
        ']' => Some("&#93;"),
        '[' => Some("&#91;"),
        '+' => Some("&#43;"),
        '{' => Some("&#123;"),
        '}' => Some("&#125;"),
        _ => None,
    });
    out.push(']');
    out
}
