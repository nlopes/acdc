//! Convert a complete navigation paragraph to the same inline events as Markdown.

use html5ever::tokenizer::{EndTag, Token};
use pulldown_cmark::{Event, Tag, TagEnd, TextMergeStream};

use super::{attr, checked_url, start};
use crate::{
    Renderer,
    block::directive,
    html::{formatting, link_tag},
};

fn opening(token: &Token, name: &str) -> Option<Tag<'static>> {
    if name == "a" {
        let link = start(token, name, &["href", "title"])?;
        let href = checked_url(attr(link, "href")?)?;
        let title = attr(link, "title");
        if title.is_some_and(|t| t.contains('\r')) {
            return None;
        }
        Some(link_tag(href, title))
    } else {
        start(token, name, &[])?;
        formatting(name)
    }
}

fn events(tokens: &[Token]) -> Option<Vec<Event<'static>>> {
    let mut events = vec![Event::Start(Tag::Paragraph)];
    let mut open: Vec<(&str, TagEnd)> = Vec::new();
    let mut space = false;
    let mut after_text = None;
    let mut formatted = false;
    for token in tokens {
        if let Token::CharacterTokens(text) = token {
            if text.lines().any(|line| directive(line.trim_ascii_start())) {
                return None;
            }
            let words = text.split_ascii_whitespace().collect::<Vec<_>>().join(" ");
            if words.is_empty() {
                space = true;
                continue;
            }
            // Collapse indentation across tags. Keep the space outside the
            // next link or emphasis span, even when it came from inside it.
            if let Some(index) = after_text
                && (space || text.trim_ascii_start().len() != text.len())
            {
                events.insert(index, Event::Text(" ".into()));
            }
            events.push(Event::Text(words.into()));
            after_text = Some(events.len());
            space = text.trim_ascii_end().len() != text.len();
            continue;
        }
        let Token::TagToken(tag) = token else {
            return None;
        };
        let name = tag.name.as_ref();
        if tag.kind == EndTag {
            let (expected, end) = open.pop()?;
            if name != expected || matches!(events.last(), Some(Event::Start(_))) {
                return None;
            }
            events.push(Event::End(end));
            after_text = Some(events.len());
        } else if start(token, "br", &[]).is_some() {
            if !open.is_empty() || after_text.is_none() {
                return None;
            }
            events.push(Event::HardBreak);
            after_text = None;
            space = false;
        } else {
            let tag = opening(token, name)?;
            let end = tag.to_end();
            // Forbid nested links and repeated formatting. This also bounds
            // the number of pending opening tags before the next word.
            if open.iter().any(|&(_, parent)| parent == end) {
                return None;
            }
            formatted = true;
            open.push((name, end));
            events.push(Event::Start(tag));
        }
    }
    if !formatted || !open.is_empty() || after_text.is_none() {
        return None;
    }
    events.push(Event::End(TagEnd::Paragraph));
    // The paragraph renderer must see the space in a prefix such as "1. "
    // before it decides whether the first character needs escaping.
    Some(TextMergeStream::new(events.into_iter()).collect())
}

pub(super) fn render(
    tokens: &[Token],
    align: &str,
    renderer: &mut Renderer<'_, '_>,
) -> Option<String> {
    let events = events(tokens)?;
    let mut paragraph = Renderer::new(renderer.diagnostics.reborrow());
    paragraph.render(events);
    renderer.fragments.extend(paragraph.fragments);
    Some(format!("[.text-{align}]\n{}", paragraph.document.text))
}
