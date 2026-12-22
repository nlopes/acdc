use std::{borrow::Cow, fmt::Write as _, net::Ipv6Addr};

use percent_encoding::{AsciiSet, CONTROLS, percent_decode_str, utf8_percent_encode};
use pulldown_cmark::{Event, LinkType, Tag, TagEnd};
use unicode_normalization::char::is_combining_mark;
use url::Url;

use super::{
    Renderer,
    block::{complete_directive, directive},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Context {
    Plain,
    Link,
    Footnote,
    Attribute,
}

/// Protect literal Markdown text from becoming an `AsciiDoc` block or macro.
fn text(out: &mut String, text: &str, block: bool, context: Context) {
    for line in text.split_inclusive('\n') {
        let start = block && out.is_empty() || out.ends_with('\n');
        let mut chars = line.char_indices();
        // An unmatched bracket can absorb a role emitted by a later span.
        let last_close = line.rfind(']');
        if start
            && (directive(line) || starts_block(line))
            && let Some((_, c)) = chars.next()
        {
            entity(out, c);
        }
        for (i, c) in chars {
            let tail = line.get(i + c.len_utf8()..).unwrap_or_default();
            match c {
                // Text events already have character references and backslash
                // escapes resolved. Keep these literal across a second parse.
                '\n' | '\r' => out.push(' '),
                // Escape only literal text here. Generated macros inside
                // links and footnotes need their own balanced delimiters.
                '[' | ']' if matches!(context, Context::Link | Context::Footnote) => entity(out, c),
                '=' | '"' | '\'' | ',' if context == Context::Link => entity(out, c),
                '\\' | '{' => entity(out, c),
                '&' if starts_reference(tail) => entity(out, c),
                ';' if out.ends_with(';') => entity(out, c),
                _ if replacement(out, c, tail) => entity(out, c),
                '\'' | '"' if out.ends_with('`') => entity(out, c),
                '\'' if out.ends_with(char::is_alphanumeric)
                    && tail.starts_with(char::is_alphanumeric) =>
                {
                    entity(out, c);
                }
                ':' if tail.starts_with("//") => entity(out, c),
                ':' if out.ends_with(':')
                    && (tail.is_empty() || tail.starts_with(char::is_whitespace)) =>
                {
                    entity(out, c);
                }
                '@' if tail.starts_with(char::is_alphanumeric) => entity(out, c),
                '[' if last_close.is_none_or(|close| close < i)
                    || out.ends_with([']', '['])
                    || tail.starts_with('[') =>
                {
                    entity(out, c);
                }
                ':' if [
                    "anchor",
                    "asciimath",
                    "btn",
                    "footnote",
                    "footnoteref",
                    "icon",
                    "image",
                    "indexterm",
                    "indexterm2",
                    "kbd",
                    "latexmath",
                    "link",
                    "mailto",
                    "menu",
                    "pass",
                    "stem",
                    "xref",
                ]
                .iter()
                .any(|name| out.ends_with(name))
                    && tail.contains('[') =>
                {
                    entity(out, c);
                }
                '*' | '`'
                    if !tail.starts_with(char::is_whitespace)
                        || out.ends_with(char::is_alphanumeric) =>
                {
                    entity(out, c);
                }
                // A matching delimiter may be several events away. A lone
                // ~, ^ or + on the next line can also be a Setext underline.
                '~' | '^' | '#' | '+' => entity(out, c),
                '_' if !inside_word(out, tail) => entity(out, c),
                _ => out.push(c),
            }
        }
    }
}

fn starts_reference(tail: &str) -> bool {
    tail.starts_with('#')
        || tail
            .trim_start_matches(|c: char| c.is_ascii_alphanumeric())
            .starts_with(';')
}

fn inside_word(before: &str, tail: &str) -> bool {
    before.ends_with(char::is_alphanumeric) && tail.starts_with(char::is_alphanumeric)
}

pub(super) fn label(value: &str) -> String {
    let mut escaped = String::new();
    text(&mut escaped, value, false, Context::Link);
    escaped
}

pub(super) fn table_cell(value: &str) -> String {
    let mut escaped = String::new();
    text(&mut escaped, value, false, Context::Plain);
    format!("|{}", escaped.replace('|', "\\|"))
}

// AsciiDoc recognizes macros and typography even inside monospace.
fn replacement(before: &str, c: char, tail: &str) -> bool {
    match c {
        '(' => {
            tail.starts_with('(')
                || tail.starts_with("C)")
                || tail.starts_with("R)")
                || tail.starts_with("TM)")
        }
        '.' => tail.starts_with(".."),
        '<' => before.ends_with('<') || tail.starts_with(['<', '-', '=']),
        '=' => tail.starts_with('>'),
        '-' => {
            tail.starts_with('>')
                || tail.strip_prefix('-').is_some_and(|rest| {
                    (before.ends_with(char::is_alphanumeric)
                        && rest.starts_with(char::is_alphanumeric))
                        || ((before.is_empty() || before.ends_with(char::is_whitespace))
                            && (rest.is_empty() || rest.starts_with(char::is_whitespace)))
                })
        }
        _ => false,
    }
}

fn starts_block(line: &str) -> bool {
    // A literal opening bracket can share a line with a later link or
    // image event. Its closing bracket would make the whole line metadata.
    matches!(line.trim_end(), "-" | "--" | ">")
        || line.starts_with([':', '=', ' ', '\t', '['])
        || line.trim_start_matches('#').starts_with(' ')
        || line.starts_with("<.>")
        || line.starts_with('<')
            && line
                .get(1..)
                .is_some_and(|s| s.starts_with(|c: char| c.is_ascii_digit()))
        || line
            .trim_start_matches(|c: char| c.is_ascii_digit())
            .starts_with(". ")
        || matches!(
            line.as_bytes(),
            [b'a'..=b'z' | b'A'..=b'Z', b'.', b' ' | b'\t', ..]
        )
        || line.starts_with('.')
        || [
            "//",
            "|===",
            "---",
            "____",
            "++++",
            "****",
            "'''",
            "<<<",
            "* ",
            "- ",
            "> ",
            "audio::",
            "video::",
            "toc::",
            "NOTE: ",
            "TIP: ",
            "IMPORTANT: ",
            "WARNING: ",
            "CAUTION: ",
        ]
        .iter()
        .any(|prefix| line.starts_with(prefix))
}

fn entity(out: &mut String, c: char) {
    // Writing to a String is infallible.
    let _ = write!(out, "&#{:02};", u32::from(c));
}

pub(super) fn needs_double(out: &str) -> bool {
    out.ends_with(char::is_alphanumeric) || out.ends_with([':', ';', '}', '_', '*', '`', '#'])
}

pub(super) fn before_word_or_span(next: Option<&Event<'_>>) -> bool {
    matches!(next, Some(Event::Text(s)) if s.starts_with(char::is_alphanumeric))
        || matches!(
            next,
            Some(
                Event::Start(
                    Tag::Strong
                        | Tag::Emphasis
                        | Tag::Strikethrough
                        | Tag::Link { .. }
                        | Tag::Image { .. }
                ) | Event::Code(_)
                    | Event::FootnoteReference(_)
            )
        )
        || matches!(next, Some(Event::InlineHtml(raw)) if raw.starts_with("<img ") || raw.starts_with("<a "))
}

pub(super) fn formatting(out: &mut String, marker: &str, text: &str, double: bool) {
    // Keep literal brackets from supplying a role and adjacent spans from
    // sharing delimiters. A strikethrough needs its own role.
    if marker == "#" {
        out.push_str("[line-through]");
    } else if out.ends_with(']') || out.ends_with(marker) {
        out.push_str("pass:c[]");
    }
    let marks = marker.repeat(if double { 2 } else { 1 });
    out.push_str(&marks);
    if text.starts_with(marker) {
        out.push_str("pass:c[]");
    }
    out.push_str(text);
    if text.ends_with(marker) {
        out.push_str("pass:c[]");
    }
    out.push_str(&marks);
}

// A passthrough cannot nest in a link label or hide a block separator.
// Brackets in a footnote can close the enclosing macro.
fn code_passthrough(code: &str, context: Context) -> Option<&'static str> {
    if context == Context::Link
        || code.contains("::")
        || code.contains(";;")
        || code.contains(['`', '\n'])
        || code.starts_with([' ', '+'])
        || code.ends_with([' ', '+', '\\'])
    {
        return None;
    }
    if code.contains('{') && !code.contains(['+', '[', ']', '\\']) {
        return Some("+");
    }
    // A single + in a pattern such as [A-Z]+_X can pair with a later span.
    // Use double delimiters so the pattern stays searchable as written.
    (context == Context::Plain
        && code.contains('[')
        && code.contains(']')
        && !code.contains("[[")
        && !code.contains("++"))
    .then_some("++")
}

pub(super) fn code(out: &mut String, code: &str, double: bool, context: Context) {
    // A quote adjacent to a backtick forms an AsciiDoc curved quote.
    if out.ends_with(['\'', '"'])
        && let Some(quote) = out.pop()
    {
        entity(out, quote);
    }
    let literal = if let Some(marker) = code_passthrough(code, context) {
        format!("{marker}{code}{marker}")
    } else {
        escaped_literal(code, context)
    };
    formatting(
        out,
        "`",
        &literal,
        double
            || code.contains('<')
            || code.starts_with(' ')
            || code.ends_with(' ')
            || needs_double(out),
    );
}

// Quote substitutions also apply inside macro attributes and monospace.
fn escaped_literal(value: &str, context: Context) -> String {
    let mut literal = String::with_capacity(value.len());
    let has_scheme = value.contains("://");
    for (i, c) in value.char_indices() {
        let tail = value.get(i + c.len_utf8()..).unwrap_or_default();
        if "\\`+{}#*~^[]'@".contains(c)
            || c == '_' && (context == Context::Attribute || !inside_word(&literal, tail))
            || c == '&' && (context == Context::Attribute || starts_reference(tail))
            || c == ',' && matches!(context, Context::Link | Context::Attribute)
            || c == ':' && has_scheme
            || matches!(c, ':' | ';')
                && literal.ends_with(c)
                && tail.starts_with(char::is_whitespace)
            || replacement(&literal, c, tail)
        {
            entity(&mut literal, c);
        } else {
            literal.push(c);
        }
    }
    literal
}

pub(super) fn slug_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '-' | '_') || is_combining_mark(c)
}

// Only decode characters that can occur in a generated slug. A decoded
// bracket, space or newline would change the surrounding AsciiDoc syntax.
pub(super) fn fragment(dest: &str) -> Option<String> {
    let raw = dest.strip_prefix('#').filter(|id| !id.is_empty())?;
    let id = percent_decode_str(raw).decode_utf8().ok()?;
    id.chars().all(slug_char).then(|| id.into_owned())
}

// Double underscores and single underscores at word boundaries can pair
// across macros before the parser reads an inline ID.
pub(super) fn needs_fragment_protection(id: &str) -> bool {
    id.contains("__") || id.contains("-_") || id.contains("_-") || id.ends_with('_')
}

// Colons are valid in AsciiDoc IDs but never occur in a Markdown slug.
// Reserve the default section ID prefix and the standalone HTML wrappers.
// Links can precede their headings, so both must use the same mapping.
pub(super) fn heading_id(slug: &str) -> Cow<'_, str> {
    if slug.starts_with(['-', '_'])
        || slug.contains("--")
        || matches!(
            slug,
            "header"
                | "content"
                | "preamble"
                | "footer"
                | "footer-text"
                | "footnotes"
                | "toc"
                | "toc-title"
                | "toctitle"
        )
    {
        Cow::Owned(format!("md:{}", slug.replace("--", "::")))
    } else {
        Cow::Borrowed(slug)
    }
}

// Split only at host brackets. The same spelling in a path or query still
// needs percent encoding.
fn ipv6_parts(url: &str) -> Option<(&str, &str, &str)> {
    let (prefix, rest) = url.split_once('[')?;
    let (host, suffix) = rest.split_once(']')?;
    let authority = prefix.strip_prefix("//").or_else(|| {
        let (scheme, authority) = prefix.split_once("://")?;
        (!scheme.contains(['/', '?', '#'])).then_some(authority)
    })?;
    if !authority.is_empty() && (!authority.ends_with('@') || authority.contains(['/', '?', '#'])) {
        return None;
    }
    host.parse::<Ipv6Addr>().ok()?;
    (suffix.is_empty() || suffix.starts_with([':', '/', '?', '#']))
        .then_some((prefix, host, suffix))
}

// Percent-encode the bytes Markdown escapes in a destination, including
// delimiters that would otherwise end the AsciiDoc macro.
pub(super) fn target(url: &str) -> String {
    const ESCAPE: &AsciiSet = &CONTROLS
        .add(b' ')
        .add(b'"')
        .add(b'<')
        .add(b'>')
        .add(b'[')
        .add(b']')
        .add(b'\\')
        .add(b'^')
        .add(b'`')
        .add(b'{')
        .add(b'|')
        .add(b'}');
    if let Some((prefix, host, suffix)) = ipv6_parts(url) {
        // The host's closing bracket would terminate pass:c[]. Keep the
        // double-plus passthrough available even for paths such as C++.
        const WITH_PLUS: &AsciiSet = &ESCAPE.add(b'+');
        let escape = if url.contains("++") || url.ends_with('+') {
            WITH_PLUS
        } else {
            ESCAPE
        };
        return format!(
            "{}[{host}]{}",
            utf8_percent_encode(prefix, escape),
            utf8_percent_encode(suffix, escape)
        );
    }
    utf8_percent_encode(url, ESCAPE).to_string()
}

// Restrict unquoted paths to the common link and media grammar. Even valid
// path characters can trigger quotes or typographic substitutions.
pub(super) fn macro_target(url: &str, image: bool) -> Cow<'_, str> {
    if url.is_empty() || url.contains("++") || url.starts_with('+') || url.ends_with('+') {
        return Cow::Owned(format!("pass:c[{url}]"));
    }
    let scheme = if image {
        ["http://", "https://", "ftp://", "irc://"]
            .iter()
            .any(|prefix| url.starts_with(prefix))
    } else {
        url.contains(':') && !url.starts_with(':')
    };
    if !url.contains("--")
        && !url.contains("...")
        && url.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(b, b'-' | b'.' | b'/')
                || scheme && matches!(b, b':' | b'@')
        })
    {
        Cow::Borrowed(url)
    } else {
        Cow::Owned(format!("++{url}++"))
    }
}

fn attribute(text: &str) -> String {
    escaped_literal(text, Context::Attribute)
        .replace('\n', "&#10;")
        .replace('"', "&quot;")
}

pub(super) fn image_start(out: &mut String, url: &str, title: &str, alt: &str, block: bool) {
    out.push_str(if block { "image::" } else { "image:" });
    let _ = write!(
        out,
        "{}[alt=\"{}\"",
        macro_target(url, true),
        attribute(alt)
    );
    if !title.is_empty() {
        let _ = write!(out, ",title=\"{}\"", attribute(title));
    }
}

pub(super) fn html_text(out: &mut String, value: &str) {
    text(out, value, true, Context::Plain);
}

// The native mailto macro requires a dotted domain and a restricted local
// part. Also protect underscores and punctuation runs that can trigger
// substitutions before the macro is read.
fn native_email(url: &str) -> bool {
    let Some((local, domain)) = url.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && !local.contains("++")
        && !local.contains("--")
        && !local.contains("...")
        && local
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".%+-".contains(&b))
        && domain.contains('.')
        && domain
            .split(['.', '-'])
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric()))
}

impl Renderer<'_, '_> {
    // Validate the spelling the parser will see after passthrough expansion.
    // A valid GFM domain prefix does not guarantee a valid host or port.
    fn checked_target(&mut self, dest: &str) -> Option<String> {
        let url = target(dest);
        if let Some((scheme, _)) = url.split_once("://")
            && ["http", "https", "ftp", "irc"]
                .iter()
                .any(|s| scheme.eq_ignore_ascii_case(s))
            && Url::parse(&url).is_err()
        {
            self.diagnostics.warn_once_with_advice(
                "Invalid URLs were preserved as literal text",
                "Check the host and port in each link or image address.",
            );
            return None;
        }
        Some(url)
    }

    fn literal_destination(&mut self, dest: &str, title: &str) {
        if title.is_empty() {
            self.text(&format!(" ({dest})"));
        } else {
            self.text(&format!(" ({dest} \"{title}\")"));
        }
    }

    pub(super) fn span(
        &mut self,
        tag: &Tag<'_>,
        text: &str,
        double: bool,
        next: Option<&Event<'_>>,
    ) {
        let mark = if *tag == Tag::Strong {
            "*"
        } else if *tag == Tag::Emphasis {
            "_"
        } else {
            "#"
        };
        // AsciiDoc has two delimiter widths. A third nested use needs
        // a separate quotes substitution to keep the delimiters local.
        let isolate = self.stack.iter().filter(|f| f.tag == *tag).nth(1).is_some()
            && !text.contains(['[', ']']);
        // Keep a role from consuming the link's opening bracket. Isolate
        // just the span so any adjacent image can use its own passthrough.
        let protect_role = *tag == Tag::Strikethrough && self.in_link();
        let out = self.output();
        // A trailing hard break belongs after the closing delimiter. Carry
        // the complete run through any enclosing formatting spans.
        let body = text.trim_end_matches("{empty} +\n");
        let body = body.strip_suffix(" +\n").unwrap_or(body);
        let (text, breaks) = text.split_at(body.len());
        // HTML tags can enclose whitespace. At the start of a line,
        // a strong delimiter followed by a space is a list marker.
        let body = text.trim_ascii();
        if text.trim_ascii_start().len() != text.len()
            && !out.is_empty()
            && !out.ends_with(char::is_whitespace)
        {
            out.push(' ');
        }
        if body.is_empty() {
            out.push_str(breaks);
            return;
        }
        if isolate {
            out.push_str("pass:c,q[");
        }
        let start = out.len();
        let before_closing_marks = *tag == Tag::Strikethrough
            && matches!(next, Some(Event::End(TagEnd::Emphasis | TagEnd::Strong)));
        formatting(
            out,
            mark,
            body,
            double || before_closing_marks || before_word_or_span(next),
        );
        if protect_role {
            let span = out.split_off(start);
            let _ = write!(out, "pass:normal[{}]", span.replace(']', "\\]"));
        }
        if isolate {
            out.push(']');
        }
        if !breaks.is_empty() {
            out.push_str(breaks);
        } else if text.trim_ascii_end().len() != text.len()
            && !matches!(
                next,
                None | Some(
                    Event::End(TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::Item)
                        | Event::SoftBreak
                        | Event::HardBreak
                )
            )
            && !matches!(next, Some(Event::Text(value)) if value.starts_with(char::is_whitespace))
        {
            out.push(' ');
        }
    }

    pub(super) fn text(&mut self, value: &str) {
        self.text_event(value, None);
    }

    pub(super) fn inline_context(&self) -> Context {
        if self.in_link() {
            Context::Link
        } else if self.in_footnote() {
            Context::Footnote
        } else {
            Context::Plain
        }
    }

    pub(super) fn text_event(&mut self, value: &str, next: Option<&Event<'_>>) {
        let block = self
            .stack
            .last()
            .is_none_or(|frame| matches!(frame.tag, Tag::Item | Tag::Paragraph));
        let context = self.inline_context();
        // A hard break or another span extends the physical line. Only a
        // standalone directive consumes a backslash during preprocessing.
        let standalone = matches!(
            next,
            Some(Event::SoftBreak | Event::End(TagEnd::Paragraph | TagEnd::Item))
        ) && context == Context::Plain
            && directive(value)
            && complete_directive(value)
            && !self
                .stack
                .iter()
                .rev()
                .take(2)
                .any(|frame| frame.tag == Tag::Item && frame.content.text.is_empty());
        let out = self.output();
        if standalone && (block && out.is_empty() || out.ends_with('\n')) {
            out.push('\\');
        }
        let value = if out.ends_with(" +\n") {
            value.trim_start_matches([' ', '\t'])
        } else {
            value
        };
        text(out, value, block, context);
    }

    pub(super) fn image(&mut self, dest: &str, title: &str, alt: &str) {
        let Some(url) = self.checked_target(dest) else {
            self.text(alt);
            self.literal_destination(dest, title);
            return;
        };
        let out = self.output();
        image_start(out, &url, title, alt, false);
        out.push(']');
    }

    pub(super) fn link(&mut self, kind: LinkType, dest: &str, title: &str, label: &str) {
        let Some(url) = self.checked_target(dest) else {
            self.output().push_str(label);
            if kind != LinkType::Autolink {
                self.literal_destination(dest, title);
            }
            return;
        };
        let out = self.output();
        if kind == LinkType::Email && !native_email(&url) {
            let _ = write!(out, "link:pass:c[mailto:{url}][{label}]");
            return;
        }
        let destination = macro_target(&url, false);
        if title.is_empty()
            && matches!(destination, Cow::Borrowed(_))
            && let Some(image) = label
                .strip_prefix("image:")
                .and_then(|s| s.strip_suffix(']'))
            && !image.contains(']')
        {
            let _ = write!(out, "image:{image},link=\"{url}\"]");
            return;
        }
        let mut attributes = if matches!(kind, LinkType::Autolink | LinkType::Email)
            && url == dest
            && label == self::label(dest)
        {
            String::new()
        } else if label.is_empty() {
            // An empty attribute list uses the target as the visible label.
            "pass:c[]".to_owned()
        } else if !title.is_empty() && label.contains("&#44;") && !label.contains(['[', '`']) {
            // Simple labels can use readable quoted text. In a complex
            // label, leave the commas in nested attributes untouched.
            format!("\"{}\"", label.replace("&#44;", ","))
        } else {
            label.to_owned()
        };
        if !title.is_empty() {
            let _ = write!(attributes, ",title=\"{}\"", attribute(title));
        }
        if let Some(id) = fragment(dest) {
            let protect = needs_fragment_protection(&id);
            let id = heading_id(&id);
            if title.is_empty() && !protect {
                let _ = write!(out, "xref:{id}[{attributes}]");
            } else {
                // Only link macros carry the tooltip through to HTML.
                let _ = write!(out, "link:++#{id}++[{attributes}]");
            }
        } else if kind == LinkType::Email {
            let _ = write!(out, "mailto:{url}[{attributes}]");
        } else {
            let _ = write!(out, "link:{destination}[{attributes}]");
        }
    }
}
