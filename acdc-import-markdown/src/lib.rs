//! Import Markdown as editable `AsciiDoc` source without resolving external resources.

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
};

use acdc_converters_core::{Diagnostics, Warning, WarningSource};
use acdc_parser::NestingLimits;
use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd, TextMergeStream};

mod block;
mod inline;

use block::Block;

/// The Markdown syntax to recognize in the input.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Variant {
    #[default]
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
/// ```
/// use acdc_import_markdown::{Variant, import};
///
/// let result = import("# Hello\n\nA **small** example.", Variant::CommonMark);
/// assert_eq!(result.asciidoc, "= Hello\n\nA *small* example.\n");
/// ```
#[must_use]
pub fn import(markdown: &str, variant: Variant) -> Import {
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
        Variant::CommonMark => Options::empty(),
    };
    let events = collect_events(&markdown, options, &mut diagnostics);
    let body = TextMergeStream::new(events.into_iter()).collect();
    let mut renderer = Renderer::new(diagnostics);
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
    diagnostics: &mut Diagnostics<'_>,
) -> Vec<Event<'a>> {
    let mut events = Vec::new();
    let mut ranges = Vec::new();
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
        events.push(event);
        ranges.push(range);
    }
    if check_depth {
        return block::limit_nesting(markdown, events, ranges, diagnostics).0;
    }
    events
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
}

struct Renderer<'a, 'd> {
    diagnostics: Diagnostics<'d>,
    stack: Vec<Frame<'a>>,
    document: Content,
    fragments: HashSet<String>,
    next_suffix: HashMap<String, usize>,
    heading_text: Option<String>,
    section_level: usize,
}

impl<'a, 'd> Renderer<'a, 'd> {
    fn new(diagnostics: Diagnostics<'d>) -> Self {
        Self {
            diagnostics,
            stack: Vec::new(),
            document: Content::default(),
            fragments: HashSet::new(),
            next_suffix: HashMap::new(),
            heading_text: None,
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

    fn render(&mut self, events: Vec<Event<'a>>) {
        for event in &events {
            if let Event::Start(Tag::Link { dest_url, .. }) = event
                && let Some(id) = inline::fragment(dest_url)
            {
                self.fragments.insert(id);
            }
        }
        let separate_lists = block::separate_lists(&events);
        let mut events = events.into_iter().enumerate().peekable();
        let mut image_depth = 0;
        while let Some((index, event)) = events.next() {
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
                    self.warn_html();
                    self.output().push_str(raw);
                } else {
                    plain_text(self.output(), &event);
                }
                continue;
            }
            if let Some(plain) = &mut self.heading_text {
                plain_text(plain, &event);
            }
            let separate =
                matches!(event, Event::Start(Tag::List(_))) && separate_lists.contains(&index);
            self.event(event, events.peek().map(|(_, e)| e), separate);
        }
    }

    fn event(&mut self, event: Event<'a>, next: Option<&Event<'_>>, separate_list: bool) {
        match event {
            Event::Start(tag) => {
                if matches!(tag, Tag::Heading { .. }) && !self.fragments.is_empty() {
                    self.heading_text = Some(String::new());
                }
                let double = matches!(tag, Tag::Strong | Tag::Emphasis)
                    && self.stack.iter().rev().find(|f| f.tag == tag).map_or_else(
                        || {
                            self.stack.last().is_some_and(|p| {
                                inline::needs_double(&p.content.text)
                                    || tag == Tag::Strong && p.tag == Tag::Emphasis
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
                let nested = self
                    .stack
                    .last()
                    .is_some_and(|f| matches!(f.tag, Tag::Emphasis | Tag::Strong));
                let in_link = self.in_link();
                inline::code(
                    self.output(),
                    &code,
                    nested || inline::before_word_or_span(next),
                    in_link,
                );
            }
            Event::SoftBreak | Event::HardBreak => self.line_break(event == Event::HardBreak),
            Event::Rule => self.block("'''", Block::Other),
            Event::TaskListMarker(_) | Event::FootnoteReference(_) => {}
            Event::Html(html) => {
                if self.stack.last().is_some_and(|f| f.tag == Tag::HtmlBlock) {
                    self.output().push_str(&html);
                } else {
                    self.text(&html);
                }
            }
            Event::InlineHtml(html) => {
                self.warn_html();
                self.text(&html);
            }
            // Math parsing is disabled.
            Event::InlineMath(text) | Event::DisplayMath(text) => {
                self.text(&text);
            }
        }
    }

    fn line_break(&mut self, hard: bool) {
        let single_line = self
            .stack
            .iter()
            .rev()
            .any(|frame| matches!(frame.tag, Tag::Link { .. } | Tag::Heading { .. }));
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
            Tag::Paragraph => self.block(text, Block::Paragraph),
            Tag::Heading { level, .. } => self.heading(level, text),
            Tag::BlockQuote(_) => self.quote(text),
            Tag::CodeBlock(kind) => self.listing(&kind, text),
            Tag::HtmlBlock => {
                self.warn_html();
                self.verbatim("", '.', text);
            }
            Tag::List(start) => self.list(start, text, separate_list),
            Tag::Item => self.item(content),
            Tag::Emphasis | Tag::Strong => {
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
            // These extensions are disabled in CommonMark.
            Tag::FootnoteDefinition(_)
            | Tag::Table(_)
            | Tag::TableHead
            | Tag::TableRow
            | Tag::TableCell
            | Tag::Strikethrough
            | Tag::DefinitionList
            | Tag::DefinitionListTitle
            | Tag::DefinitionListDefinition
            | Tag::MetadataBlock(_)
            | Tag::Superscript
            | Tag::Subscript => self.output().push_str(text),
        }
    }

    fn in_link(&self) -> bool {
        self.stack
            .iter()
            .rev()
            .any(|f| matches!(f.tag, Tag::Link { .. }))
    }
}

fn plain_text(out: &mut String, event: &Event<'_>) {
    if let Event::Text(text) | Event::Code(text) = event {
        out.push_str(text);
    } else if matches!(event, Event::SoftBreak | Event::HardBreak) {
        out.push(' ');
    }
}
