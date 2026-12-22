//! Accept complete HTML fragments without repairing malformed markup.
mod logos;
mod navigation;
mod phrases;

use std::{cell::RefCell, fmt::Write as _};

use html5ever::tokenizer::{
    BufferQueue, EndTag, StartTag, Tag, Token, TokenSink, TokenSinkResult, Tokenizer, TokenizerOpts,
};
use pulldown_cmark::{Event, HeadingLevel, Tag as MarkdownTag, TagEnd};
use url::Url;

use crate::{
    Renderer,
    block::{Block, directive},
    inline,
};

#[derive(Default)]
struct Tokens(RefCell<Vec<Token>>);

impl TokenSink for Tokens {
    type Handle = ();

    fn process_token(&self, token: Token, _: u64) -> TokenSinkResult<()> {
        // The tokenizer splits character references from neighboring text.
        // Check for directives and macros on the complete decoded text.
        let mut tokens = self.0.borrow_mut();
        if let Token::CharacterTokens(text) = &token
            && let Some(Token::CharacterTokens(previous)) = tokens.last_mut()
        {
            previous.push_slice(text);
        } else if token != Token::EOFToken {
            tokens.push(token);
        }
        TokenSinkResult::Continue
    }
}

fn tokenize(raw: &str) -> Vec<Token> {
    let queue = BufferQueue::default();
    queue.push_back(raw.into());
    let tokenizer = Tokenizer::new(Tokens::default(), TokenizerOpts::default());
    let _ = tokenizer.feed(&queue);
    tokenizer.end();
    tokenizer.sink.0.into_inner()
}

fn attr<'a>(tag: &'a Tag, name: &str) -> Option<&'a str> {
    tag.attrs
        .iter()
        .find(|a| &*a.name.local == name)
        .map(|a| a.value.as_ref())
}

fn start<'a>(token: &'a Token, name: &str, allowed: &[&str]) -> Option<&'a Tag> {
    let Token::TagToken(tag) = token else {
        return None;
    };
    (tag.kind == StartTag
        && &*tag.name == name
        && (!tag.self_closing || matches!(name, "img" | "br"))
        && !tag.had_duplicate_attributes
        && tag
            .attrs
            .iter()
            .all(|a| allowed.contains(&a.name.local.as_ref())))
    .then_some(tag)
}

fn end(token: &Token, name: &str) -> bool {
    matches!(token, Token::TagToken(tag) if tag.kind == EndTag && &*tag.name == name)
}

fn blank(token: &Token) -> bool {
    matches!(token, Token::CharacterTokens(text) if text.trim_ascii().is_empty())
}

fn trim_start(mut tokens: &[Token]) -> &[Token] {
    while let [first, rest @ ..] = tokens
        && blank(first)
    {
        tokens = rest;
    }
    tokens
}

fn trim(tokens: &[Token]) -> &[Token] {
    let mut tokens = trim_start(tokens);
    while let [rest @ .., last] = tokens
        && blank(last)
    {
        tokens = rest;
    }
    tokens
}

fn checked_url(value: &str) -> Option<&str> {
    if value.is_empty() || value.contains(char::is_control) || value.trim() != value {
        return None;
    }
    if value.split(['/', '?', '#']).next()?.contains(':') {
        let url = Url::parse(value).ok()?;
        if !matches!(url.scheme(), "http" | "https") {
            return None;
        }
    }
    Some(value)
}

#[derive(Default)]
struct Images {
    text: String,
    fragments: Vec<String>,
}

impl Images {
    fn image(
        &mut self,
        tag: &Tag,
        link: Option<&Tag>,
        block: bool,
        align: Option<&str>,
    ) -> Option<()> {
        let src = inline::target(checked_url(attr(tag, "src")?)?);
        let alt = attr(tag, "alt").unwrap_or_default();
        let title = attr(tag, "title").unwrap_or_default();
        if alt.contains('\r') || title.contains('\r') {
            return None;
        }
        inline::image_start(&mut self.text, &src, title, alt, block);
        for key in ["width", "height"] {
            if let Some(size) = attr(tag, key) {
                let pixels = size.strip_suffix("px").unwrap_or(size);
                if !pixels.bytes().all(|b| b.is_ascii_digit()) || pixels.parse::<u32>().ok()? == 0 {
                    return None;
                }
                write!(self.text, ",{key}={pixels}").ok()?;
            }
        }
        if let Some(side) = align {
            write!(self.text, ",align={side}").ok()?;
        }
        match attr(tag, "align") {
            Some("center") if align.is_some() => {}
            Some(side @ ("left" | "right")) if block && align.is_none() => {
                write!(self.text, ",float={side}").ok()?;
            }
            Some(_) => return None,
            None => {}
        }
        if let Some(link) = link {
            let href = attr(link, "href")?;
            let url = if let Some(id) = inline::fragment(href) {
                let url = format!("#{}", inline::heading_id(&id));
                self.fragments.push(id);
                url
            } else {
                inline::target(checked_url(href)?)
            };
            // Inline attributes undergo normal substitutions. Block attributes do not.
            if block {
                write!(self.text, ",link=\"{url}\"").ok()?;
            } else {
                write!(self.text, ",link=\"{}\"", inline::macro_target(&url, false)).ok()?;
            }
            if let Some(target) = attr(link, "target") {
                if target != "_blank" {
                    return None;
                }
                self.text.push_str(",window=_blank");
            }
        }
        self.text.push(']');
        Some(())
    }
}

fn take_image<'a>(tokens: &mut &'a [Token]) -> Option<(&'a Tag, Option<&'a Tag>)> {
    let link = start(tokens.first()?, "a", &["href", "target"]);
    if link.is_some() {
        *tokens = trim_start(tokens.get(1..)?);
    }
    let img = start(
        tokens.first()?,
        "img",
        &["src", "alt", "title", "height", "width", "align"],
    )?;
    *tokens = tokens.get(1..)?;
    if link.is_some() {
        *tokens = trim_start(tokens);
        if !end(tokens.first()?, "a") {
            return None;
        }
        *tokens = tokens.get(1..)?;
    }
    Some((img, link))
}

// A badge row may end with a short description after a line break.
fn caption(out: &mut String, mut tokens: &[Token]) -> Option<()> {
    while let [first, rest @ ..] = tokens {
        if let Token::CharacterTokens(text) = first {
            let text = if out.ends_with('\n') {
                text.trim_ascii_start()
            } else {
                text
            };
            if directive(text) {
                return None;
            }
            inline::html_text(out, text);
            tokens = rest;
        } else if let [open, Token::CharacterTokens(text), close, tail @ ..] = tokens
            && ["i", "em"]
                .iter()
                .any(|name| start(open, name, &[]).is_some() && end(close, name))
            && !text.is_empty()
            && text.trim_ascii() == text.as_ref()
        {
            let double = inline::needs_double(out)
                || matches!(tail.first(), Some(Token::CharacterTokens(t)) if t.starts_with(char::is_alphanumeric));
            let mut escaped = String::new();
            inline::html_text(&mut escaped, text);
            inline::formatting(out, "_", &escaped, double);
            tokens = tail;
        } else {
            return None;
        }
    }
    out.truncate(out.trim_ascii_end().len());
    Some(())
}

fn wrapper(tokens: &[Token]) -> Option<(&[Token], Option<&str>)> {
    let [first, body @ .., last] = tokens else {
        return None;
    };
    for name in ["p", "div"] {
        if let Some(tag) = start(first, name, &["align"]) {
            let align = attr(tag, "align");
            if end(last, name) && matches!(align, None | Some("left" | "right" | "center")) {
                return Some((trim(body), align));
            }
        }
    }
    None
}

fn render_images(tokens: &[Token], block: bool) -> Option<Images> {
    let container = wrapper(tokens);
    let (mut tokens, align) = container.unwrap_or((tokens, None));
    let mut row = Images::default();
    let (img, link) = take_image(&mut tokens)?;
    // A block image turns a tooltip into a numbered caption.
    if tokens.is_empty() && (!block || attr(img, "title").is_none()) {
        row.image(img, link, block, align)?;
        return Some(row);
    }
    if let Some(side) = align {
        writeln!(row.text, "[.text-{side}]").ok()?;
    }
    row.image(img, link, false, None)?;
    let mut linked = link.is_some();
    while !tokens.is_empty() {
        let rest = trim_start(tokens);
        if start(rest.first()?, "br", &[]).is_some() {
            row.text.push_str(" +\n");
            tokens = trim_start(rest.get(1..)?);
            if container.is_some()
                && linked
                && !matches!(tokens.first()?, Token::TagToken(tag) if matches!(&*tag.name, "img" | "a"))
            {
                caption(&mut row.text, tokens)?;
                break;
            }
        } else {
            if tokens.len() != rest.len() {
                row.text.push('\n');
            }
            tokens = rest;
        }
        let (img, link) = take_image(&mut tokens)?;
        linked |= link.is_some();
        row.image(img, link, false, None)?;
    }
    linked.then_some(row)
}

fn opens(raw: &str, name: &str) -> bool {
    raw.strip_prefix('<')
        .and_then(|s| s.split_ascii_whitespace().next())
        .is_some_and(|s| s.eq_ignore_ascii_case(name))
}

pub(super) fn standalone_break(raw: &str) -> bool {
    raw.get(..3).is_some_and(|s| s.eq_ignore_ascii_case("<br"))
        && matches!(tokenize(raw).as_slice(), [token] if start(token, "br", &[]).is_some())
}

fn text_element<'a>(
    tokens: &'a [Token],
    name: &str,
    allowed: &[&str],
) -> Option<(&'a Tag, String)> {
    let [open, Token::CharacterTokens(text), close] = tokens else {
        return None;
    };
    let tag = start(open, name, allowed)?;
    if !end(close, name) || text.lines().any(|line| directive(line.trim_ascii_start())) {
        return None;
    }
    let text = text.split_ascii_whitespace().collect::<Vec<_>>().join(" ");
    (!text.is_empty()).then_some((tag, text))
}

pub(super) fn plain_div(raw: &str) -> Option<(MarkdownTag<'static>, String)> {
    if !raw.get(..4)?.eq_ignore_ascii_case("<div") {
        return None;
    }
    let (_, text) = text_element(&tokenize(raw), "div", &[])?;
    Some((MarkdownTag::Paragraph, text))
}

pub(super) fn aligned_heading(raw: &str) -> Option<(MarkdownTag<'static>, String)> {
    let [b'<', b'h' | b'H', digit @ b'1'..=b'6', ..] = raw.as_bytes() else {
        return None;
    };
    let level = HeadingLevel::try_from(usize::from(digit - b'0')).ok()?;
    let tokens = tokenize(raw);
    let (tag, text) = text_element(&tokens, &level.to_string(), &["align"])?;
    let role = match attr(tag, "align")?.to_ascii_lowercase().as_str() {
        "left" => "text-left",
        "center" => "text-center",
        "right" => "text-right",
        _ => return None,
    };
    let heading = MarkdownTag::Heading {
        level,
        id: None,
        classes: vec![role.into()],
        attrs: Vec::new(),
    };
    Some((heading, text))
}

pub(super) fn anchor_name(raw: &str) -> Option<String> {
    if !opens(raw, "a") {
        return None;
    }
    let tokens = tokenize(raw);
    let [token] = tokens.as_slice() else {
        return None;
    };
    let name = attr(start(token, "a", &["name"])?, "name")?;
    let first = name.chars().next()?;
    (name.chars().all(inline::slug_char)
        && (first.is_alphabetic() || first.is_ascii_digit() || matches!(first, '-' | '_')))
    .then(|| name.to_owned())
}

pub(super) fn captioned_link(raw: &str) -> Option<String> {
    phrases::captioned_link(trim(&tokenize(raw)))
}

pub(super) fn linked_image(raw: &str) -> Option<String> {
    if !opens(raw, "img") {
        return None;
    }
    Some(render_images(&tokenize(raw), false)?.text)
}

pub(crate) enum Group {
    Block(String),
    Inline(String),
    Literal(String),
}

impl Group {
    pub(crate) fn emit(self, renderer: &mut Renderer<'_, '_>) {
        match self {
            Self::Block(text) => renderer.block(&text, Block::Other),
            Self::Inline(text) => renderer.output().push_str(&text),
            Self::Literal(raw) => {
                renderer.warn_html();
                renderer.text(&raw);
            }
        }
    }
}

pub(crate) fn prepare(events: &[Event<'_>], renderer: &mut Renderer<'_, '_>) -> Option<Group> {
    match events {
        [
            Event::Start(MarkdownTag::HtmlBlock),
            Event::Html(raw),
            Event::End(TagEnd::HtmlBlock),
            ..,
        ] if opens(raw.trim_start(), "p")
            || opens(raw.trim_start(), "div")
            || raw.trim_start().get(..4).is_some_and(|s| {
                s.eq_ignore_ascii_case("<sup") || s.eq_ignore_ascii_case("<sub")
            })
            || raw
                .as_bytes()
                .windows(4)
                .any(|s| s.eq_ignore_ascii_case(b"<img")) =>
        {
            let source = tokenize(raw);
            let tokens = trim(&source);
            if let Some(row) = render_images(tokens, true).or_else(|| logos::table(tokens)) {
                renderer.fragments.extend(row.fragments);
                return Some(Group::Block(row.text));
            }
            if let Some(text) = phrases::script(tokens).or_else(|| phrases::captioned_link(tokens))
            {
                return Some(Group::Block(text));
            }
            let (body, align) = wrapper(tokens)?;
            navigation::render(body, align?, renderer).map(Group::Block)
        }
        [
            Event::InlineHtml(a),
            Event::InlineHtml(img),
            Event::InlineHtml(close),
            ..,
        ] if opens(a, "a") && opens(img, "img") && close.eq_ignore_ascii_case("</a>") => {
            let raw = format!("{a}{img}{close}");
            let Some(row) = render_images(&tokenize(&raw), false) else {
                return Some(Group::Literal(raw));
            };
            renderer.fragments.extend(row.fragments);
            Some(Group::Inline(row.text))
        }
        _ => None,
    }
}
