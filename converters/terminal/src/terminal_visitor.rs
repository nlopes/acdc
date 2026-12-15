//! Visitor implementation for terminal output.

use std::{
    io::Write,
    mem::{replace, take},
};

use acdc_converters_core::{
    Diagnostics, TraversalContext,
    output::CaptureOutput,
    substitutions::TextBoundaries,
    visitor::{BlockVisitor, DocumentVisitor},
    xref::{CaptionPrefix, CaptionTail},
};
use acdc_parser::{
    CaptionKind, SectionKind,
    ast::{
        AttributeValueRef, AttributesRef, BlockKind, BlockRef, ContentRef, DocumentRef,
        FootnoteDefinitionRef, HeaderRef, InlineKind, InlineRef,
    },
};
use crossterm::{
    QueueableCommand,
    style::{Color, PrintStyledContent, SetBackgroundColor, SetForegroundColor, Stylize, style},
};

use crate::{Converter, Error};

pub(crate) fn has_token(attributes: AttributesRef<'_>, name: &str, token: &str) -> bool {
    matches!(attributes.get(name), Some(AttributeValueRef::Tokens(tokens)) if tokens.iter().any(|value| value == token))
}

/// Terminal visitor that generates terminal output from `AsciiDoc` AST
pub(crate) struct TerminalVisitor<'a, 'd, W: Write> {
    pub(crate) writer: CaptureOutput<W>,
    pub(crate) converter: &'d Converter<'a>,

    /// Per-conversion diagnostics handle.
    pub(crate) diagnostics: Diagnostics<'d>,
    /// Whether we are inside an inline formatting span (bold, italic, etc.).
    /// When true, em-dash boundary replacement at string start/end is suppressed.
    in_inline_span: bool,
    pub(crate) text_boundaries: TextBoundaries,
    /// Colors of the inline spans currently open, innermost last. A span
    /// restores the colors of the span around it on exit instead of resetting
    /// the terminal, so text after a nested span keeps the outer color.
    colors: Vec<SpanColors>,
    /// Colors already written to the writer, so only a channel that changes
    /// produces an escape sequence.
    applied_colors: SpanColors,
}

/// Foreground and background color of an inline span. `None` means the span
/// leaves that channel to the span around it.
type SpanColors = (Option<Color>, Option<Color>);

impl<'a, 'd, W: Write> TerminalVisitor<'a, 'd, W> {
    pub(crate) fn render_footnotes(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        footnotes: impl Iterator<Item = FootnoteDefinitionRef<'a>>,
    ) -> Result<(), Error> {
        let mut footnotes = footnotes.peekable();
        if footnotes.peek().is_some() {
            writeln!(self.writer)?;
            writeln!(self.writer, "─────")?;
            for footnote in footnotes {
                self.writer.queue(PrintStyledContent(
                    style(format_args!("[{}]", footnote.number()))
                        .with(self.converter.appearance.colors.footnote)
                        .bold(),
                ))?;
                write!(self.writer, " ")?;

                self.write_content(traversal, footnote.content())?;
                writeln!(self.writer)?;
            }
        }
        Ok(())
    }

    pub(super) fn new(
        writer: W,
        converter: &'d Converter<'a>,
        diagnostics: Diagnostics<'d>,
    ) -> Self {
        Self {
            writer: CaptureOutput::new(writer),
            converter,

            diagnostics,
            in_inline_span: false,
            text_boundaries: TextBoundaries::BOTH,
            colors: Vec::new(),
            applied_colors: (None, None),
        }
    }

    pub(crate) fn writer_mut(&mut self) -> &mut dyn Write {
        &mut self.writer
    }

    /// Render through this visitor into a temporary buffer and return the text.
    ///
    /// The converter, diagnostics and traversal stay shared. State tied to the
    /// output position starts fresh in the buffer and is restored afterward:
    /// the text boundaries, inline-span state and span colors, since the
    /// caller wraps, indents or styles the text before it places it.
    pub(crate) fn capture(
        &mut self,
        render: impl FnOnce(&mut Self) -> Result<(), Error>,
    ) -> Result<String, Error> {
        self.writer.push_capture();
        let in_inline_span = replace(&mut self.in_inline_span, false);
        let text_boundaries = replace(&mut self.text_boundaries, TextBoundaries::BOTH);
        let colors = take(&mut self.colors);
        let applied_colors = take(&mut self.applied_colors);
        let result = render(self);
        self.applied_colors = applied_colors;
        self.colors = colors;
        self.text_boundaries = text_boundaries;
        self.in_inline_span = in_inline_span;
        let output = self.writer.pop_capture();
        result?;
        Ok(String::from_utf8(output)?)
    }

    /// Render into a temporary buffer, as [`Self::capture`] does, for a
    /// container that takes `columns` of the width around what it renders.
    /// The blocks inside lay out in the width that is left, and lists inside
    /// indent from the container's edge.
    pub(crate) fn capture_within(
        &mut self,
        columns: usize,
        render: impl FnOnce(&mut Self) -> Result<(), Error>,
    ) -> Result<String, Error> {
        let converter = self.converter;
        let width = converter
            .terminal_width
            .replace(converter.terminal_width().saturating_sub(columns));
        let list_indent = converter.list_indent.replace(0);
        let result = self.capture(render);
        converter.list_indent.set(list_indent);
        converter.terminal_width.set(width);
        result
    }

    /// Warn that a block could not be rendered.
    fn visit_unhandled_block(
        &mut self,
        _traversal: &mut TraversalContext<'a>,
        _block: BlockRef<'a>,
    ) {
        self.warn_unsupported_parser_variant("block");
    }

    pub(crate) fn render_title_with_wrapper(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        title: Option<ContentRef<'_>>,
        prefix: &str,
        suffix: &str,
    ) -> Result<(), Error> {
        if let Some(title) = title {
            write!(self.writer_mut(), "{prefix}")?;
            self.write_content(traversal, title)?;
            write!(self.writer_mut(), "{suffix}")?;
        }
        Ok(())
    }

    pub(crate) fn write_content(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        content: ContentRef<'_>,
    ) -> Result<(), Error> {
        acdc_converters_core::visitor::InlineVisitor::visit_inline_nodes(self, traversal, content)
    }

    pub(crate) fn write_inline(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        node: InlineRef<'_>,
    ) -> Result<(), Error> {
        acdc_converters_core::visitor::InlineVisitor::visit_inline_node(self, traversal, node)
    }

    pub(crate) fn write_inlines<'inline>(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        nodes: impl DoubleEndedIterator<Item = InlineRef<'inline>> + ExactSizeIterator + Clone,
    ) -> Result<(), Error> {
        let outer = self.inline_run_boundaries();
        self.write_inlines_within(traversal, nodes, outer)
    }

    /// The boundaries a run of inlines renders inside. A formatting span's
    /// text edges are not paragraph edges.
    fn inline_run_boundaries(&self) -> TextBoundaries {
        let boundaries = if self.in_inline_span {
            TextBoundaries::NONE
        } else {
            self.text_boundaries
        };
        boundaries.with_ordinary_replacements(false)
    }

    fn write_inlines_within<'inline>(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        nodes: impl DoubleEndedIterator<Item = InlineRef<'inline>> + ExactSizeIterator + Clone,
        outer: TextBoundaries,
    ) -> Result<(), Error> {
        let previous_boundaries = self.text_boundaries;
        let siblings = nodes.clone();
        let result = (|| {
            for (index, node) in nodes.enumerate() {
                if let InlineKind::Plain(text) = node.kind() {
                    self.write_plain_text(text.text())?;
                    continue;
                }
                self.text_boundaries = outer.for_inline_refs(
                    Some(node),
                    siblings.clone().take(index).rev(),
                    siblings.clone().skip(index + 1),
                );
                self.write_inline(traversal, node)?;
            }
            Ok(())
        })();
        self.text_boundaries = previous_boundaries;
        result
    }

    /// Write a custom caption prefix as one run of inlines.
    pub(crate) fn write_caption_prefix(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        prefix: CaptionPrefix<'_>,
    ) -> Result<(), Error> {
        let outer = self.inline_run_boundaries();
        self.write_inlines_within(
            traversal,
            prefix.leading(),
            prefix.leading_boundaries(outer),
        )?;
        let Some(tail) = prefix.tail() else {
            return Ok(());
        };
        let previous_boundaries = replace(&mut self.text_boundaries, prefix.tail_boundaries(outer));
        let result = match tail {
            CaptionTail::Plain { text, .. } => self.write_plain_text(text),
            CaptionTail::Raw { node, text } => {
                crate::inlines::write_raw_text(&mut self.writer, node, text, self.text_boundaries)
            }
        };
        self.text_boundaries = previous_boundaries;
        result
    }

    pub(crate) fn render_captioned_title_with_wrapper(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        title: Option<ContentRef<'_>>,
        attributes: AttributesRef<'_>,
        fallback: Option<CaptionKind>,
        prefix: &str,
        suffix: &str,
    ) -> Result<(), Error> {
        if title.is_none() {
            return Ok(());
        }
        if let Some(AttributeValueRef::Content(caption)) = attributes.get("caption") {
            write!(self.writer_mut(), "{prefix}")?;
            self.write_content(traversal, caption)?;
            return self.render_title_with_wrapper(traversal, title, "", suffix);
        }
        let caption = self
            .converter
            .caption_prefix(attributes, fallback)
            .unwrap_or_default();
        self.render_title_with_wrapper(traversal, title, &format!("{prefix}{caption}"), suffix)
    }

    /// Open an inline span that sets colors.
    ///
    /// Pair every call with [`Self::pop_colors`].
    pub(crate) fn push_colors(
        &mut self,
        fg: Option<Color>,
        bg: Option<Color>,
    ) -> Result<(), Error> {
        let outer = self.current_colors();
        let colors = (fg.or(outer.0), bg.or(outer.1));
        self.colors.push(colors);
        self.apply_colors(colors)
    }

    /// Close the span opened by [`Self::push_colors`], restoring the colors of
    /// the span around it.
    pub(crate) fn pop_colors(&mut self) -> Result<(), Error> {
        self.colors.pop();
        let colors = self.current_colors();
        self.apply_colors(colors)
    }

    fn current_colors(&self) -> SpanColors {
        self.colors.last().copied().unwrap_or((None, None))
    }

    /// Write the channels that change, using the terminal default for a channel
    /// no open span sets. `Color::Reset` addresses one channel only (`SGR 39` /
    /// `SGR 49`), unlike a full reset, so bold and italic survive.
    fn apply_colors(&mut self, colors: SpanColors) -> Result<(), Error> {
        let (fg, bg) = colors;
        let applied = self.applied_colors;
        self.applied_colors = colors;
        let w = self.writer_mut();
        if fg != applied.0 {
            w.queue(SetForegroundColor(fg.unwrap_or(Color::Reset)))?;
        }
        if bg != applied.1 {
            w.queue(SetBackgroundColor(bg.unwrap_or(Color::Reset)))?;
        }
        Ok(())
    }

    /// Consume the visitor and return the writer
    #[cfg(any(test, feature = "images"))]
    pub(super) fn into_writer(self) -> W {
        self.writer.into_inner()
    }

    pub(crate) fn warn_unsupported_parser_variant(&mut self, kind: &str) {
        self.diagnostics.warn_with_advice(
            format!("an unsupported parser {kind} variant was omitted from terminal output"),
            "Use another backend for this document and report the unsupported construct.",
        );
    }
}

impl<'a, W: Write> BlockVisitor<'a> for TerminalVisitor<'a, '_, W> {
    type Error = Error;
    fn visit_block(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        block: BlockRef<'a>,
    ) -> Result<(), Error> {
        match block.kind() {
            BlockKind::Section(section) => {
                let render_catalog = section.kind() == SectionKind::Index
                    && self.converter.has_valid_index_section();
                self.render_section(traversal, section)?;
                traversal.visit_blocks(self, section.blocks())?;
                if render_catalog {
                    let converter = self.converter;
                    crate::index::render(self.writer_mut(), converter)?;
                }
                Ok(())
            }
            BlockKind::Paragraph(node) => self.render_paragraph(traversal, node),
            BlockKind::OrderedList(node) => self.render_ordered_list(traversal, node),
            BlockKind::UnorderedList(node) => self.render_unordered_list(traversal, node),
            BlockKind::DescriptionList(node) => self.render_description_list(traversal, node),
            BlockKind::CalloutList(node) => self.render_callout_list(traversal, node),
            BlockKind::Admonition(node) => self.render_admonition(traversal, node),
            BlockKind::Image(node) => self.render_image(traversal, node),
            BlockKind::Audio(node) => self.render_audio(traversal, node),
            BlockKind::Video(node) => self.render_video(traversal, node),
            BlockKind::DiscreteHeading(node) => self.render_discrete_header(node),
            BlockKind::TableOfContents(node) => self.render_toc(traversal, Some(node), "macro"),
            BlockKind::ThematicBreak(_) => {
                writeln!(
                    self.writer,
                    "{}",
                    "─".repeat(self.converter.terminal_width())
                )?;
                Ok(())
            }
            BlockKind::PageBreak(_) => {
                writeln!(
                    self.writer,
                    "\n{}\n",
                    "═".repeat(self.converter.terminal_width())
                )?;
                Ok(())
            }
            BlockKind::DocumentAttribute(_) | BlockKind::Comment(_) => Ok(()),
            BlockKind::DelimitedExample(_)
            | BlockKind::DelimitedOpen(_)
            | BlockKind::DelimitedSidebar(_)
            | BlockKind::DelimitedQuote(_)
            | BlockKind::DelimitedVerse(_)
            | BlockKind::DelimitedListing(_)
            | BlockKind::DelimitedLiteral(_)
            | BlockKind::DelimitedPassthrough(_)
            | BlockKind::DelimitedTable(_)
            | BlockKind::DelimitedStem(_)
            | BlockKind::DelimitedComment(_) => self.render_delimited_block(traversal, block),
            BlockKind::Extension(_) | _ => {
                self.visit_unhandled_block(traversal, block);
                Ok(())
            }
        }
    }
}

impl<'a, W: Write> DocumentVisitor<'a> for TerminalVisitor<'a, '_, W> {
    fn visit_header(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        header: HeaderRef<'a>,
    ) -> Result<(), Self::Error> {
        // In embedded mode, skip header output (title, authors, revision info)
        if self.converter.options.embedded() {
            return Ok(());
        }
        self.render_header(traversal, header)
    }

    fn visit_body_content_start(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        _doc: DocumentRef<'a>,
    ) -> Result<(), Self::Error> {
        self.render_toc(traversal, None, "auto")?;
        Ok(())
    }

    fn visit_preamble_end(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        _doc: DocumentRef<'a>,
    ) -> Result<(), Self::Error> {
        self.render_toc(traversal, None, "preamble")?;
        Ok(())
    }

    fn visit_document_supplements(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        doc: DocumentRef<'a>,
    ) -> Result<(), Self::Error> {
        self.render_footnotes(traversal, doc.footnotes())?;
        Ok(())
    }
}

impl<'a, W: Write> acdc_converters_core::visitor::InlineVisitor<'a> for TerminalVisitor<'a, '_, W> {
    type Error = Error;
    fn visit_inline_nodes(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        content: ContentRef<'_>,
    ) -> Result<(), Error> {
        self.write_inlines(traversal, content.inlines())
    }
    fn visit_inline_node(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        node: InlineRef<'_>,
    ) -> Result<(), Error> {
        let saved = self.in_inline_span;
        if matches!(node.kind(), InlineKind::Formatted(_)) {
            self.in_inline_span = true;
        }
        let result = self.render_inline_node(traversal, node);
        self.in_inline_span = saved;
        result
    }
}

#[cfg(test)]
mod tests;
