//! Translate complete elements with native counterparts. Unknown HTML remains literal.
pub(super) mod fragments;

use std::collections::{HashMap, HashSet};

use pulldown_cmark::{CodeBlockKind, Event, LinkType, Tag, TagEnd};
use roxmltree::{Document, Node};

use super::{
    Renderer,
    block::{Block, directive, table_block},
    inline,
};

// A blank line ends a Markdown HTML block, including in the middle
// of a table. Only join consecutive raw blocks with a matching end tag.
// Intervening Markdown (including indented code) must keep its own meaning.
pub(super) fn join_tables(events: &mut [Event<'_>]) {
    let mut start = None;
    for i in 0..events.len() {
        if let Some(Event::Html(raw)) = events.get(i) {
            if raw.trim_start().starts_with("<table>") {
                start = Some(i);
            }
            if raw.trim_end().ends_with("</table>")
                && let Some(first) = start.take()
                && let Some(parts) = events.get_mut(first..i)
            {
                for part in parts {
                    if *part == Event::End(TagEnd::HtmlBlock) {
                        *part = Event::Html("\n".into());
                    } else if *part == Event::Start(Tag::HtmlBlock) {
                        *part = Event::Html("".into());
                    }
                }
            }
        } else if !matches!(
            events.get(i),
            Some(Event::Start(Tag::HtmlBlock) | Event::End(TagEnd::HtmlBlock))
        ) {
            start = None;
        }
    }
}

#[derive(Default)]
pub(super) struct NamedAnchors(HashMap<String, Option<usize>>);

impl NamedAnchors {
    pub(super) fn contains(&self, name: &str) -> bool {
        self.0.contains_key(name)
    }

    pub(super) fn record(&mut self, index: usize, raw: &str) {
        if let Some(name) = fragments::anchor_name(raw) {
            // A later duplicate also disqualifies the first occurrence.
            self.0
                .entry(name)
                .and_modify(|slot| *slot = None)
                .or_insert(Some(index));
        }
    }

    // Only remove a paragraph containing exactly one empty anchor.
    pub(super) fn resolve(self, events: &[Event<'_>]) -> HashMap<usize, String> {
        let mut anchors = HashMap::new();
        if self.0.is_empty() {
            return anchors;
        }
        let occupied: HashSet<&str> = events
            .iter()
            .filter_map(|event| {
                if let Event::Start(Tag::Heading { id, .. }) = event {
                    id.as_deref()
                } else {
                    None
                }
            })
            .collect();
        for (name, index) in self.0 {
            let Some(start) = index.and_then(|i| i.checked_sub(1)) else {
                continue;
            };
            let Some(
                [
                    Event::Start(Tag::Paragraph),
                    _,
                    Event::InlineHtml(close),
                    Event::End(TagEnd::Paragraph),
                    rest @ ..,
                ],
            ) = events.get(start..)
            else {
                continue;
            };
            if !close.eq_ignore_ascii_case("</a>") {
                continue;
            }
            let available = !occupied.contains(name.as_str());
            let accept = match rest {
                [Event::Start(Tag::Heading { id, .. }), ..] => {
                    id.as_deref().map_or(available, |existing| existing == name)
                }
                [] => available,
                _ => false,
            };
            if accept {
                anchors.insert(start, name);
            }
        }
        anchors
    }
}

fn formatting(name: &str) -> Option<Tag<'static>> {
    match name {
        "em" | "i" => Some(Tag::Emphasis),
        "strong" | "b" => Some(Tag::Strong),
        "del" | "s" | "strike" => Some(Tag::Strikethrough),
        _ => None,
    }
}

fn link(node: Node<'_, '_>) -> Option<Tag<'static>> {
    if !node.has_tag_name("a")
        || !node
            .attributes()
            .all(|a| matches!(a.name(), "href" | "title"))
    {
        return None;
    }
    Some(link_tag(node.attribute("href")?, node.attribute("title")))
}

fn link_tag(href: &str, title: Option<&str>) -> Tag<'static> {
    Tag::Link {
        link_type: LinkType::Inline,
        dest_url: href.to_owned().into(),
        title: title.unwrap_or_default().to_owned().into(),
        id: "".into(),
    }
}

fn opening_link(raw: &str) -> Option<Tag<'static>> {
    let source = format!("{}/>", raw.strip_suffix('>')?);
    let doc = Document::parse(&source).ok()?;
    link(doc.root_element())
}

pub(super) fn trailing_image_link(events: &[Event<'_>]) -> Option<usize> {
    let [prefix @ .., Event::InlineHtml(close)] = events else {
        return None;
    };
    if !close.eq_ignore_ascii_case("</a>") {
        return None;
    }
    let index = prefix.iter().rposition(|event| {
        if let Event::InlineHtml(raw) = event {
            raw.starts_with("<a ") || raw.eq_ignore_ascii_case("</a>")
        } else {
            !matches!(event, Event::Text(_) | Event::SoftBreak)
        }
    })?;
    let [
        Event::InlineHtml(open),
        Event::SoftBreak,
        Event::InlineHtml(img),
        rest @ ..,
    ] = prefix.get(index..)?
    else {
        return None;
    };
    (matches!(
        prefix.get(index.checked_sub(1)?),
        Some(Event::SoftBreak | Event::HardBreak)
    ) && open.starts_with("<a ")
        && img.starts_with("<img ")
        && rest
            .iter()
            .any(|e| matches!(e, Event::InlineHtml(raw) if fragments::standalone_break(raw))))
    .then_some(index)
}

struct OpenTag {
    index: usize,
    depth: usize,
    name: String,
    tag: Tag<'static>,
}

// Pair tags within one Markdown container. An incomplete pair must not
// consume the following paragraph or the end of a Markdown span.
pub(super) fn inline_tags(events: &mut [Event<'_>]) {
    let mut open: Vec<OpenTag> = Vec::new();
    let mut depth = 0;
    for i in 0..events.len() {
        let Some(event) = events.get(i) else {
            break;
        };
        let Event::InlineHtml(raw) = event else {
            if matches!(event, Event::Start(_)) {
                depth += 1;
            }
            if matches!(event, Event::End(_)) {
                depth -= 1;
                while open.last().is_some_and(|o| o.depth > depth) {
                    open.pop();
                }
            }
            continue;
        };
        let Some(name) = raw.strip_prefix('<').and_then(|s| s.strip_suffix('>')) else {
            continue;
        };
        let lower = name.to_ascii_lowercase();
        if let Some(close) = lower.strip_prefix('/') {
            if open
                .last()
                .is_some_and(|o| o.depth == depth && o.name == close)
                && let Some(o) = open.pop()
            {
                if let Some(end) = events.get_mut(i) {
                    *end = Event::End(o.tag.to_end());
                }
                if let Some(start) = events.get_mut(o.index) {
                    *start = Event::Start(o.tag);
                }
            }
        } else if let Some(tag) = formatting(&lower) {
            open.push(OpenTag {
                index: i,
                depth,
                name: lower,
                tag,
            });
        } else if lower.starts_with("a ")
            && let Some(tag) = opening_link(raw)
        {
            open.push(OpenTag {
                index: i,
                depth,
                name: "a".to_owned(),
                tag,
            });
        }
    }
}

// Translate complete HTML headings and paragraphs before collecting fragment targets.
// An HTML block may span several raw events, even for a single link.
pub(super) fn collect_block<'a>(
    source: &mut impl Iterator<Item = Event<'a>>,
    events: &mut Vec<Event<'a>>,
) {
    let mut raw = String::new();
    for event in source.take_while(|e| *e != Event::End(TagEnd::HtmlBlock)) {
        // pulldown-cmark emits indentation separately from the raw HTML.
        if let Event::Html(text) | Event::Text(text) = event {
            raw.push_str(&text);
        }
    }
    let fragment = raw.trim();
    if let Some((tag, text)) =
        fragments::aligned_heading(fragment).or_else(|| fragments::plain_div(raw.trim_ascii()))
    {
        let end = tag.to_end();
        events.extend([Event::Start(tag), Event::Text(text.into()), Event::End(end)]);
    } else if !fragment.starts_with("<table")
        && !fragment.starts_with("<pre")
        && let Ok(doc) = Document::parse(fragment)
        && doc.root().children().count() == 1
        && let Some((tag, text)) = paragraph(doc.root_element())
    {
        events.push(Event::Start(Tag::Paragraph));
        // Text inside a raw block is literal, even if it looks like a GFM autolink.
        if let Some(tag) = tag {
            let end = tag.to_end();
            events.push(Event::Start(tag));
            events.push(Event::Html(text.into()));
            events.push(Event::End(end));
        } else {
            events.push(Event::Html(text.into()));
        }
        events.push(Event::End(TagEnd::Paragraph));
    } else {
        events.push(Event::Start(Tag::HtmlBlock));
        events.push(Event::Html(raw.into()));
        events.push(Event::End(TagEnd::HtmlBlock));
    }
}

fn paragraph(root: Node<'_, '_>) -> Option<(Option<Tag<'static>>, String)> {
    let node = if root.attributes().len() == 0 && matches!(root.tag_name().name(), "div" | "p") {
        root.first_child().filter(|n| n.next_sibling().is_none())?
    } else {
        root
    };
    // Text-only divs must pass the HTML tokenizer's checks above. XML
    // parsing would also accept CDATA as ordinary text.
    if root.has_tag_name("div") && node.is_text() {
        return None;
    }
    let tag = if node.is_text() {
        None
    } else if let Some(tag) = link(node) {
        Some(tag)
    } else if node.attributes().len() == 0
        && let Some(tag) = formatting(node.tag_name().name())
    {
        Some(tag)
    } else {
        return None;
    };
    let value = node.text().filter(|s| !s.trim().is_empty())?;
    if !node.children().all(|n| n.is_text()) || value.lines().any(directive) {
        return None;
    }
    let text = value.split_ascii_whitespace().collect::<Vec<_>>().join(" ");
    Some((tag, text))
}

impl Renderer<'_, '_> {
    pub(super) fn terminal_anchor(&mut self, name: &str) {
        let id = inline::heading_id(name);
        // A bare block ID needs content. Supply an empty paragraph only
        // when an inline anchor would lose its ID to parsing or emphasis.
        if id.starts_with(|c: char| c.is_ascii_digit()) || inline::needs_fragment_protection(&id) {
            self.block(&format!("[#{id}]\n{{empty}}"), Block::Other);
        } else {
            self.block(&format!("anchor:{id}[]"), Block::Paragraph);
        }
    }

    pub(super) fn html_image(&mut self, raw: &str) -> bool {
        if raw.starts_with("<a ")
            && raw.contains('\n')
            && let Some(link) = fragments::captioned_link(raw)
        {
            self.output().push_str(&link);
            return true;
        }
        // A plain HTML anchor has already become a Markdown link. Its
        // image may still have dimensions or an unescaped query string.
        if self
            .stack
            .last()
            .is_some_and(|frame| matches!(frame.tag, Tag::Link { .. }))
            && let Some(image) = fragments::linked_image(raw)
        {
            self.output().push_str(&image);
            return true;
        }
        let Some(tag) = raw.strip_prefix("<img ").and_then(|s| s.strip_suffix('>')) else {
            return false;
        };
        let source = format!("<img {}/>", tag.trim_end_matches('/'));
        let Ok(doc) = Document::parse(&source) else {
            return false;
        };
        let image = doc.root_element();
        if image
            .attributes()
            .all(|a| matches!(a.name(), "src" | "title" | "alt"))
            && let Some(src) = image.attribute("src")
        {
            let alt = image.attribute("alt").unwrap_or_default();
            if self
                .stack
                .last()
                .is_some_and(|frame| matches!(frame.tag, Tag::Image { .. }))
            {
                self.output().push_str(alt);
            } else {
                self.image(src, image.attribute("title").unwrap_or_default(), alt);
            }
            return true;
        }
        false
    }

    pub(super) fn html_block(&mut self, text: &str) {
        if fragments::standalone_break(text.trim_ascii()) {
            // A hard break needs content on both lines to survive parsing.
            self.block("{empty} +\n{empty}", Block::Paragraph);
            return;
        }
        let raw = text.trim();
        if let Some(comment) = raw.strip_prefix("<!--").and_then(|s| s.strip_suffix("-->"))
            && !comment.contains("-->")
        {
            let lines = comment
                .lines()
                .map(|line| format!("// {line}"))
                .collect::<Vec<_>>()
                .join("\n");
            self.block(if lines.is_empty() { "//" } else { &lines }, Block::Other);
            return;
        }
        // Only accept complete, well-formed fragments. Recovering a partial
        // HTML tree here could silently drop unknown tags, attributes or text.
        if raw.starts_with('<')
            && raw.ends_with('>')
            && let Ok(doc) = Document::parse(raw)
            && doc.root().children().count() == 1
        {
            let root = doc.root_element();
            if root.has_tag_name("table")
                && root.attributes().len() == 0
                && let Some(table) = table(root)
            {
                self.block(&table, Block::Other);
                return;
            }
            if root.has_tag_name("pre")
                && root.attributes().all(|a| a.name() == "language")
                && let Some(node) = root.first_child().filter(|n| n.next_sibling().is_none())
                && (node.is_text()
                    || node.has_tag_name("code")
                        && node.attributes().len() == 0
                        && node.children().all(|n| n.is_text()))
                && let Some(code) = node.text()
            {
                let info = root.attribute("language").unwrap_or_default();
                if !info.contains(char::is_whitespace) {
                    self.listing(&CodeBlockKind::Fenced(info.into()), code);
                    return;
                }
            }
        }
        self.warn_html();
        self.verbatim("", '.', text);
    }
}

fn table(root: Node<'_, '_>) -> Option<String> {
    let mut rows = Vec::new();
    let mut width = None;
    let mut header = false;
    for row in root.children().filter(|n| !blank(*n)) {
        if !row.has_tag_name("tr") || row.attributes().len() != 0 {
            return None;
        }
        let mut cells = Vec::new();
        for cell in row.children().filter(|n| !blank(*n)) {
            if cell.attributes().len() != 0 || !cell.children().all(|n| n.is_text()) {
                return None;
            }
            if rows.is_empty() && cells.is_empty() {
                header = cell.has_tag_name("th");
            }
            if !cell.has_tag_name(if rows.is_empty() && header {
                "th"
            } else {
                "td"
            }) {
                return None;
            }
            let value = cell
                .text()
                .unwrap_or_default()
                .split_ascii_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            cells.push(inline::table_cell(&value));
        }
        if cells.is_empty() || *width.get_or_insert(cells.len()) != cells.len() {
            return None;
        }
        rows.push(cells.join(" "));
    }
    let columns = width?;
    let option = if header { "header" } else { "noheader" };
    Some(table_block(
        &format!("{columns}*"),
        option,
        &rows.join("\n"),
    ))
}

fn blank(node: Node<'_, '_>) -> bool {
    node.is_text() && node.text().is_some_and(|s| s.trim().is_empty())
}
