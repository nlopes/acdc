//! Import Markdown as editable `AsciiDoc` source without resolving external resources.

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet, hash_map::Entry},
    fmt::Write as _,
    ops::Range,
};

use acdc_converters_core::{Diagnostics, Warning, WarningSource};
use acdc_parser::{NestingLimits, Position, SourceLocation};
use pulldown_cmark::{CowStr, Event, HeadingLevel, Options, Parser, Tag, TagEnd, TextMergeStream};
use unicase::UniCase;

mod autolink;
mod block;
mod html;
mod inline;

use block::Block;

/// The Markdown syntax to recognize in the input.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Variant {
    /// GitHub Flavored Markdown, including GitHub alerts and footnotes.
    #[default]
    Gfm,
    /// `CommonMark` without GitHub extensions.
    CommonMark,
}

/// Generated source and any lossy conversions to review before publishing.
#[derive(Debug)]
pub struct Import {
    /// A complete `AsciiDoc` document.
    pub asciidoc: String,
    /// Nonfatal diagnostics for the caller to present.
    pub warnings: Vec<Warning>,
}

/// Import one Markdown document.
///
/// In `CommonMark` mode, the first table, task list, GitHub alert and footnote
/// definition each produce a warning. The selected dialect still controls the output.
///
/// ```
/// use acdc_import_markdown::{Variant, import};
///
/// let result = import("# Hello\n\nA **small** example.", Variant::CommonMark);
/// assert_eq!(result.asciidoc, "= Hello\n\nA *small* example.\n");
/// ```
#[must_use]
pub fn import(markdown: &str, variant: Variant) -> Import {
    // Both passes and the source ranges used for autolinks need the same text.
    let mut markdown = Cow::Borrowed(markdown.strip_prefix('\u{feff}').unwrap_or(markdown));
    if markdown.contains('\r') {
        markdown = Cow::Owned(markdown.replace("\r\n", "\n").replace('\r', "\n"));
    }
    if markdown.contains('\0') {
        markdown = Cow::Owned(markdown.replace('\0', "\u{fffd}"));
    }
    let source = WarningSource::new("Markdown import");
    let mut warnings = Vec::new();
    let mut diagnostics = Diagnostics::new(&source, &mut warnings);
    let options = match variant {
        Variant::CommonMark => {
            warn_gfm_blocks(&markdown, &mut diagnostics);
            Options::empty()
        }
        Variant::Gfm => gfm_options(),
    };
    let autolinks = variant == Variant::Gfm && markdown.contains(['.', '@']);
    let events = collect_events(&markdown, options, autolinks, &mut diagnostics);
    // Definitions may themselves contain definitions. Keep both streams
    // balanced so block rendering stays inside each document.
    let mut body = Vec::new();
    let mut definitions = Vec::new();
    let mut depth = 0;
    let mut events = TextMergeStream::new(events.into_iter()).peekable();
    while let Some(mut event) = events.next() {
        if let Event::InlineHtml(raw) = &event
            && matches!(
                raw.to_ascii_lowercase().as_str(),
                "<br>" | "<br/>" | "<br />"
            )
        {
            events.next_if(|e| *e == Event::SoftBreak);
            if let Some(Event::Text(text)) = events.peek_mut()
                && text.starts_with([' ', '\t'])
            {
                *text = text.trim_start_matches([' ', '\t']).to_owned().into();
            }
            event = Event::HardBreak;
        }

        if matches!(event, Event::Start(Tag::FootnoteDefinition(_))) {
            depth += 1;
        }
        let stream = if depth == 0 {
            &mut body
        } else {
            &mut definitions
        };
        if event == Event::End(TagEnd::FootnoteDefinition) {
            depth -= 1;
        }
        if event == Event::Start(Tag::HtmlBlock) {
            html::collect_block(&mut events, stream);
        } else {
            stream.push(event);
        }
    }
    let mut renderer = Renderer::new(diagnostics);
    if !definitions.is_empty() {
        let mut notes = Renderer::new(renderer.diagnostics.reborrow());
        notes.render(definitions);
        renderer.notes = notes.notes;
        renderer.fragments = notes.fragments;
    }
    renderer.render(body);
    if !renderer.document.text.is_empty() {
        renderer.document.text.push('\n');
    }
    Import {
        asciidoc: renderer.document.text,
        warnings,
    }
}

fn collect_events<'a>(
    markdown: &'a str,
    options: Options,
    autolinks: bool,
    diagnostics: &mut Diagnostics<'_>,
) -> Vec<Event<'a>> {
    let mut events = Vec::new();
    let mut ranges = Vec::<Range<usize>>::new();
    // A list may add a wrapper. A heading inside it needs two blocks,
    // and up to five sections can precede the outermost list or quote.
    let max_sections = HeadingLevel::H6 as usize - 1;
    let limit = NestingLimits::default().block;
    let mut depth = 0;
    let mut check_depth = false;
    for (event, range) in Parser::new_ext(markdown, options).into_offset_iter() {
        if matches!(event, Event::Start(Tag::BlockQuote(_) | Tag::List(_))) {
            depth += 1;
            check_depth |= max_sections + 2 * depth + 2 > limit;
        } else if matches!(event, Event::End(TagEnd::BlockQuote(_) | TagEnd::List(_))) {
            depth -= 1;
        }
        // An HTML link after prose is inline Markdown even when the link
        // spans several lines. Keep its original text until the complete
        // image and caption have passed the same checks as a raw block.
        if depth == 0
            && event == Event::End(TagEnd::Paragraph)
            && let Some(index) = html::trailing_image_link(&events)
            && let (Some(first), Some(last)) = (ranges.get(index), ranges.last())
            && let Some(raw) = markdown.get(first.start..last.end)
        {
            let span = first.start..last.end;
            events.truncate(index);
            ranges.truncate(index);
            events.push(Event::InlineHtml(raw.into()));
            ranges.push(span);
        }
        events.push(event);
        ranges.push(range);
    }
    if check_depth {
        (events, ranges) = block::limit_nesting(markdown, events, ranges, diagnostics);
    }
    // Pair HTML links before scanning so their labels cannot become links.
    if events.iter().any(|e| matches!(e, Event::InlineHtml(_))) {
        html::inline_tags(&mut events);
    }
    if autolinks {
        autolink::expand(markdown, events, ranges)
    } else {
        events
    }
}

fn gfm_options() -> Options {
    Options::ENABLE_GFM
        | Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_FOOTNOTES
}

fn warn_gfm_blocks(markdown: &str, diagnostics: &mut Diagnostics<'_>) {
    // Every supported GFM block needs a pipe or an opening bracket. Let the
    // same parser that imports GFM distinguish real blocks from examples.
    if !markdown.contains(['|', '[']) {
        return;
    }

    let mut seen = HashSet::new();
    for (event, range) in Parser::new_ext(markdown, gfm_options()).into_offset_iter() {
        let message = if matches!(event, Event::Start(Tag::Table(_))) {
            "CommonMark treats this table as paragraph text"
        } else if matches!(event, Event::TaskListMarker(_)) {
            "CommonMark treats this task list as an ordinary list"
        } else if matches!(event, Event::Start(Tag::BlockQuote(Some(_)))) {
            "CommonMark treats this GitHub alert as a block quote"
        } else if matches!(event, Event::Start(Tag::FootnoteDefinition(_))) {
            "CommonMark does not recognize this footnote definition"
        } else {
            continue;
        };
        if !seen.insert(message) {
            continue;
        }

        let prefix = markdown.get(..range.start).unwrap_or_default();
        let line = 1 + prefix.matches('\n').count();
        let column = prefix
            .rsplit('\n')
            .next()
            .unwrap_or_default()
            .chars()
            .count()
            + 1;
        let position = Position::from_line_col(line, column);
        diagnostics.emit(
            Warning::new(diagnostics.source().clone(), message)
                .at(SourceLocation::at_position(None, position))
                .with_advice("Use --variant gfm to recognize GitHub extensions."),
        );
    }
}

// A frame buffers only the contents of an open element. Close elements
// iteratively so deeply nested input does not recurse on the Rust stack.
struct Frame<'a> {
    tag: Tag<'a>,
    double: bool,
    separate_list: bool,
    content: Content,
}

#[derive(Default)]
struct Content {
    text: String,
    last: Option<Block>,
    task: Option<bool>,
}

struct Footnote {
    id: usize,
    // None means the definition has already been written, even if it was empty.
    body: Option<String>,
}

struct Renderer<'a, 'd> {
    diagnostics: Diagnostics<'d>,
    stack: Vec<Frame<'a>>,
    document: Content,
    notes: HashMap<UniCase<CowStr<'a>>, Footnote>,
    fragments: HashSet<String>,
    next_suffix: HashMap<String, usize>,
    section_level: usize,
}

impl<'a, 'd> Renderer<'a, 'd> {
    fn new(diagnostics: Diagnostics<'d>) -> Self {
        Self {
            diagnostics,
            stack: Vec::new(),
            document: Content::default(),
            notes: HashMap::new(),
            fragments: HashSet::new(),
            next_suffix: HashMap::new(),
            section_level: 1,
        }
    }

    fn output(&mut self) -> &mut String {
        let Some(frame) = self.stack.last_mut() else {
            return &mut self.document.text;
        };
        // Tight lists omit paragraph events, including the paragraph
        // immediately following a fenced listing.
        if frame.tag == Tag::Item
            && let Some(previous) = frame.content.last
            && !matches!(previous, Block::TightParagraph(_))
        {
            if previous == Block::List {
                frame.content.text.push('\n');
            }
            frame.content.text.push_str("\n+\n");
            frame.content.last = Some(Block::TightParagraph(frame.content.text.len()));
        }
        &mut frame.content.text
    }

    // Links may follow their headings. Only collect destinations
    // after the entire fragment has passed validation.
    fn collect_links(
        &mut self,
        events: &[Event<'_>],
        names: &mut html::NamedAnchors,
    ) -> Vec<(usize, html::fragments::Group)> {
        let mut groups = Vec::new();
        let mut nested = 0;
        for (index, event) in events.iter().enumerate() {
            if let Event::Start(Tag::Link { dest_url, .. }) = event
                && let Some(id) = inline::fragment(dest_url)
            {
                self.fragments.insert(id);
            }
            if matches!(
                event,
                Event::Start(Tag::Link { .. } | Tag::Image { .. } | Tag::FootnoteDefinition(_))
            ) {
                nested += 1;
            } else if matches!(
                event,
                Event::End(TagEnd::Link | TagEnd::Image | TagEnd::FootnoteDefinition)
            ) {
                nested -= 1;
            } else if nested == 0
                && matches!(event, Event::Start(Tag::HtmlBlock) | Event::InlineHtml(_))
                && let Some(rest) = events.get(index..)
            {
                if let Some(group) = html::fragments::prepare(rest, self) {
                    groups.push((index, group));
                } else if let Event::InlineHtml(raw) = event {
                    names.record(index, raw);
                }
            }
        }
        groups
    }

    fn render(&mut self, mut events: Vec<Event<'a>>) {
        if events.iter().any(|e| matches!(e, Event::Html(_))) {
            html::join_tables(&mut events);
        }
        let mut names = html::NamedAnchors::default();
        let mut groups = self
            .collect_links(&events, &mut names)
            .into_iter()
            .peekable();
        self.assign_heading_ids(&mut events, &names);
        let mut anchors = names.resolve(&events);
        let separate_lists = block::separate_lists(&events);
        let mut events = events.into_iter().enumerate().peekable();
        let mut image_depth = 0;
        while let Some((index, event)) = events.next() {
            if !anchors.is_empty()
                && let Some(name) = anchors.remove(&index)
            {
                // Consume both tags and the paragraph end.
                events.nth(2);
                if let Some((_, Event::Start(Tag::Heading { id, .. }))) = events.peek_mut() {
                    *id = Some(name.into());
                } else {
                    self.terminal_anchor(&name);
                }
                continue;
            }
            if let Some((_, group)) = groups.next_if(|(at, _)| *at == index) {
                // Both a collected HTML block and an inline image link span three events.
                events.nth(1);
                group.emit(self);
                continue;
            }
            if event == Event::HardBreak {
                let out = self.output();
                out.truncate(out.trim_end_matches([' ', '\t']).len());
            }
            // Only the outer image needs a frame. Its description is the
            // plain text of all descendants, including nested images.
            let in_image = image_depth > 0;
            if matches!(event, Event::Start(Tag::Image { .. })) {
                image_depth += 1;
            } else if matches!(event, Event::End(TagEnd::Image)) {
                image_depth -= 1;
            }
            if in_image && image_depth > 0 {
                if let Event::InlineHtml(raw) = &event {
                    if !self.html_image(raw) {
                        self.warn_html();
                        self.output().push_str(raw);
                    }
                } else {
                    plain_text(self.output(), &event);
                }
                continue;
            }
            let separate =
                matches!(event, Event::Start(Tag::List(_))) && separate_lists.contains(&index);
            self.event(event, events.peek().map(|(_, e)| e), separate);
        }
    }

    fn event(&mut self, event: Event<'a>, next: Option<&Event<'_>>, separate_list: bool) {
        match event {
            Event::Start(tag) => {
                let double = matches!(tag, Tag::Strong | Tag::Emphasis | Tag::Strikethrough)
                    && self.stack.iter().rev().find(|f| f.tag == tag).map_or_else(
                        || {
                            self.stack.last().is_some_and(|p| {
                                inline::needs_double(&p.content.text)
                                    || tag == Tag::Strong
                                        && matches!(p.tag, Tag::Emphasis | Tag::Strikethrough)
                            })
                        },
                        |f| !f.double,
                    );
                self.stack.push(Frame {
                    tag,
                    double,
                    separate_list,
                    content: Content::default(),
                });
            }
            Event::End(_) => {
                if let Some(frame) = self.stack.pop() {
                    self.close(frame, next);
                }
            }
            Event::Text(text) => {
                if matches!(
                    self.stack.last().map(|frame| &frame.tag),
                    Some(Tag::CodeBlock(_) | Tag::HtmlBlock)
                ) {
                    self.output().push_str(&text);
                } else {
                    self.text_event(&text, next);
                }
            }
            Event::Code(code) => {
                let nested = self.stack.last().is_some_and(|f| {
                    matches!(f.tag, Tag::Emphasis | Tag::Strong | Tag::Strikethrough)
                });
                let context = self.inline_context();
                inline::code(
                    self.output(),
                    &code,
                    nested || inline::before_word_or_span(next),
                    context,
                );
            }
            Event::SoftBreak | Event::HardBreak => self.line_break(event == Event::HardBreak),
            Event::Rule if self.in_footnote() => self.warn_footnote_block(),
            Event::Rule => self.block("'''", Block::Other),
            Event::TaskListMarker(checked) if self.in_footnote() => {
                self.text(if checked { "[x] " } else { "[ ] " });
            }
            Event::TaskListMarker(checked) => {
                // In loose lists the marker can be inside the first paragraph.
                if let Some(item) = self.stack.iter_mut().rev().find(|f| f.tag == Tag::Item) {
                    item.content.task = Some(checked);
                }
            }
            Event::Html(html) => {
                if self.stack.last().is_some_and(|f| f.tag == Tag::HtmlBlock) {
                    self.output().push_str(&html);
                } else {
                    self.text(&html);
                }
            }
            Event::InlineHtml(html) => {
                if !self.html_image(&html) {
                    self.warn_html();
                    self.text(&html);
                }
            }
            Event::FootnoteReference(label) => self.footnote_reference(label),
            // Math parsing is disabled for both dialects.
            Event::InlineMath(text) | Event::DisplayMath(text) => {
                self.text(&text);
            }
        }
    }

    fn line_break(&mut self, hard: bool) {
        let single_line = self.stack.iter().rev().any(|frame| {
            matches!(
                frame.tag,
                Tag::Link { .. } | Tag::Heading { .. } | Tag::FootnoteDefinition(_)
            )
        });
        let out = self.output();
        if single_line {
            out.push(' ');
        } else if hard {
            if out.is_empty() || out.ends_with('\n') {
                out.push_str("{empty}");
            }
            out.push_str(" +\n");
        } else if !out.ends_with(" +\n") {
            out.push('\n');
        }
    }

    fn warn_html(&mut self) {
        self.diagnostics.warn_once_with_advice(
            "Raw HTML was preserved as literal text",
            "Review the HTML and replace it with native AsciiDoc where appropriate.",
        );
    }

    fn close(&mut self, frame: Frame<'a>, next: Option<&Event<'_>>) {
        let Frame {
            tag,
            content,
            double,
            separate_list,
        } = frame;
        let text = content.text.as_str();
        match tag {
            Tag::Paragraph
            | Tag::Heading { .. }
            | Tag::BlockQuote(_)
            | Tag::CodeBlock(_)
            | Tag::HtmlBlock
            | Tag::List(_)
            | Tag::Item
            | Tag::Table(_)
            | Tag::TableHead
            | Tag::TableRow
            | Tag::TableCell
                if self.in_footnote() =>
            {
                self.footnote_block(&tag, text);
            }
            Tag::Paragraph => self.block(text, Block::Paragraph),
            Tag::Heading {
                level, id, classes, ..
            } => {
                self.heading(
                    level,
                    id.as_deref(),
                    classes.first().map(AsRef::as_ref),
                    text,
                );
            }
            Tag::BlockQuote(kind) => self.quote(kind, text),
            Tag::CodeBlock(kind) => self.listing(&kind, text),
            Tag::HtmlBlock => self.html_block(text),
            Tag::List(start) => self.list(start, text, separate_list),
            Tag::Item => self.item(content),
            Tag::Table(columns) => self.table(&columns, text),
            Tag::TableHead | Tag::TableRow => {
                let table = self.output();
                if !table.is_empty() {
                    table.push('\n');
                }
                table.push_str(text);
            }
            Tag::TableCell => {
                let row = self.output();
                if !row.is_empty() {
                    row.push(' ');
                }
                row.push('|');
                row.push_str(&text.replace('|', "\\|"));
            }
            Tag::Emphasis | Tag::Strong | Tag::Strikethrough => {
                self.span(&tag, text, double, next);
            }
            Tag::Link {
                link_type,
                dest_url,
                title,
                ..
            } => self.link(link_type, &dest_url, &title, text),
            Tag::Image {
                dest_url, title, ..
            } => self.image(&dest_url, &title, text),
            Tag::FootnoteDefinition(label) => {
                let next_id = self.notes.len() + 1;
                let body = Some(content.text);
                match self.notes.entry(UniCase::new(label)) {
                    Entry::Vacant(entry) => {
                        entry.insert(Footnote { id: next_id, body });
                    }
                    Entry::Occupied(mut entry) => {
                        self.diagnostics.warn(format!(
                            "Duplicate footnote definition for [^{}]. Using the last definition.",
                            entry.key()
                        ));
                        entry.get_mut().body = body;
                    }
                }
            }
            // These extensions aren't enabled in either dialect.
            Tag::DefinitionList
            | Tag::DefinitionListTitle
            | Tag::DefinitionListDefinition
            | Tag::MetadataBlock(_)
            | Tag::Superscript
            | Tag::Subscript => self.output().push_str(text),
        }
    }

    fn in_footnote(&self) -> bool {
        self.stack
            .first()
            .is_some_and(|f| matches!(f.tag, Tag::FootnoteDefinition(_)))
    }

    fn in_link(&self) -> bool {
        self.stack
            .iter()
            .rev()
            .any(|f| matches!(f.tag, Tag::Link { .. }))
    }

    fn warn_footnote_block(&mut self) {
        self.diagnostics.warn_once_with_advice(
            "Block formatting inside footnotes was flattened to inline content",
            "Move blocks into the document body to keep their layout.",
        );
    }

    fn footnote_block(&mut self, tag: &Tag<'_>, text: &str) {
        // A quote can be empty after extracting a nested definition.
        if matches!(tag, Tag::BlockQuote(_)) && text.is_empty() {
            return;
        }
        if *tag != Tag::Paragraph || !self.output().is_empty() {
            self.warn_footnote_block();
        }
        let out = self.output();
        if !out.is_empty() {
            out.push_str(if matches!(tag, Tag::Item | Tag::TableRow) {
                "; "
            } else if *tag == Tag::TableCell {
                " | "
            } else {
                " "
            });
        }
        if matches!(tag, Tag::CodeBlock(_)) {
            let code = text.strip_suffix('\n').unwrap_or(text).replace('\n', " ");
            if !code.is_empty() {
                inline::code(out, &code, false, inline::Context::Footnote);
            }
        } else if *tag == Tag::HtmlBlock {
            self.warn_html();
            self.text(text.trim_end());
        } else {
            out.push_str(text);
        }
    }

    fn footnote_reference(&mut self, label: CowStr<'a>) {
        let key = UniCase::new(label);
        if self.in_footnote() {
            // A nested macro would also consume the definition before its
            // first reference in the document.
            self.diagnostics.warn_once_with_advice(
                "Footnote references inside footnotes were preserved as text",
                "Move these references into the document body.",
            );
        } else if let Some(note) = self.notes.get_mut(&key) {
            let id = note.id;
            let body = note.body.take();
            let text = match body.as_deref() {
                Some("") => "pass:c[]",
                Some(text) => text,
                None => "",
            };
            let _ = write!(self.output(), "footnote:md-{id}[{text}]");
            return;
        }
        self.text(&format!("[^{key}]"));
    }
}

fn plain_text(out: &mut String, event: &Event<'_>) {
    if let Event::Text(text) | Event::Code(text) = event {
        out.push_str(text);
    } else if matches!(event, Event::SoftBreak | Event::HardBreak) {
        out.push(' ');
    }
}
