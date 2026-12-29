//! Visitor implementation for manpage (roff/troff) conversion.

use std::{io::Write, mem::replace};

use acdc_converters_core::{
    Diagnostics, TraversalContext, document_attribute_text,
    output::CaptureOutput,
    substitutions::TextBoundaries,
    visitor::{BlockVisitor, DocumentVisitor},
    xref::{CaptionPrefix, CaptionTail},
};
use acdc_parser::ast::{
    AttributeValueRef, AttributesRef, BlockKind, BlockRef, CaptionRef, ContentRef, DocumentRef,
    InlineKind, InlineRef,
};

use crate::{
    Converter, Error,
    escape::{EscapeMode, escape_roff_macro_argument, manify},
    inlines::LinkLabel,
};

#[derive(Clone, Copy)]
pub(crate) enum TextCase {
    Preserve,
    Uppercase,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum IndexCollection {
    Enabled,
    Disabled,
}

/// Manpage visitor that generates roff/troff output from `AsciiDoc` AST.
pub(crate) struct ManpageVisitor<'a, 'd, W: Write> {
    pub(crate) writer: CaptureOutput<W>,
    pub(crate) converter: &'d Converter<'a>,

    /// Per-conversion diagnostics handle.
    pub(crate) diagnostics: Diagnostics<'d>,
    /// Whether the current section supplies the manpage name metadata.
    pub(crate) in_name_section: bool,
    /// Strip ASCII indentation from the next text node after a hard break.
    pub(crate) strip_next_leading_space: bool,
    /// Whether we are inside an inline formatting span (bold, italic, etc.).
    /// When true, em-dash boundary replacement at string start/end is suppressed.
    pub(crate) in_inline_span: bool,
    pub(crate) index_collection: IndexCollection,
    pub(crate) text_boundaries: TextBoundaries,
    /// Text casing applied while preserving inline markup.
    pub(crate) text_case: TextCase,
    pub(crate) text_escape_mode: EscapeMode,
    /// Buffer the current label so nested links can be emitted as separate commands.
    pub(crate) link_label: Option<LinkLabel>,
    /// Font selected by the enclosing generated formatting scope.
    pub(crate) current_font: &'static str,
    /// Title of the first level-1 section for name-section validation.
    first_section_title: Option<String>,
    /// Title of the second level-1 section (for SYNOPSIS validation).
    second_section_title: Option<String>,
}

impl<'a, 'd, W: Write> ManpageVisitor<'a, 'd, W> {
    /// Create a new manpage visitor.
    pub(super) fn new(
        writer: W,
        converter: &'d Converter<'a>,
        diagnostics: Diagnostics<'d>,
    ) -> Self {
        Self {
            writer: CaptureOutput::new(writer),
            converter,

            diagnostics,
            in_name_section: false,
            strip_next_leading_space: false,
            in_inline_span: false,
            index_collection: IndexCollection::Enabled,
            text_boundaries: TextBoundaries::BOTH,
            text_case: TextCase::Preserve,
            text_escape_mode: EscapeMode::Normalize,
            link_label: None,
            current_font: "\\fR",
            first_section_title: None,
            second_section_title: None,
        }
    }

    pub(crate) fn writer_mut(&mut self) -> &mut dyn Write {
        match self.link_label.as_mut() {
            Some(label) => &mut label.content,
            None => &mut self.writer,
        }
    }

    /// Warn that a block could not be rendered.
    fn visit_unhandled_block(
        &mut self,
        _traversal: &mut TraversalContext<'a>,
        _block: BlockRef<'a>,
    ) {
        self.warn_unsupported_parser_variant("block");
    }

    pub(crate) fn write_content(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        content: ContentRef<'_>,
    ) -> Result<(), Error> {
        acdc_converters_core::visitor::InlineVisitor::visit_inline_nodes(self, traversal, content)
    }

    fn write_inline(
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
        self.write_inlines_within(traversal, nodes, outer)?;
        Ok(())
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

    /// Write a run of inlines inside `outer`. Returns whether the run ends
    /// after a hard line break, whose following text drops its leading space.
    fn write_inlines_within<'inline>(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        nodes: impl DoubleEndedIterator<Item = InlineRef<'inline>> + ExactSizeIterator + Clone,
        outer: TextBoundaries,
    ) -> Result<bool, Error> {
        let previous_boundaries = self.text_boundaries;
        let context_nodes = nodes.clone();
        let result = (|| {
            let mut after_hard_break = false;
            for (i, node) in nodes.enumerate() {
                let kind = node.kind();
                if let InlineKind::Plain(text) = kind {
                    self.strip_after_hard_break(after_hard_break);
                    self.render_plain_text(text.text())?;
                    after_hard_break = false;
                    continue;
                }
                self.text_boundaries = outer.for_inline_refs(
                    Some(node),
                    context_nodes.clone().take(i).rev(),
                    context_nodes.clone().skip(i + 1),
                );
                if matches!(kind, InlineKind::Raw(_)) {
                    self.strip_after_hard_break(after_hard_break);
                }
                let invisible = matches!(kind, InlineKind::Anchor(_))
                    || matches!(kind, InlineKind::IndexTerm(term) if !term.is_visible());
                after_hard_break =
                    matches!(kind, InlineKind::LineBreak(_)) || (after_hard_break && invisible);

                self.write_inline(traversal, node)?;
            }
            Ok(after_hard_break)
        })();
        self.text_boundaries = previous_boundaries;
        result
    }

    /// Drop the leading space of text that follows a hard line break.
    fn strip_after_hard_break(&mut self, after_hard_break: bool) {
        if after_hard_break && !matches!(self.text_escape_mode, EscapeMode::Preserve) {
            self.strip_next_leading_space = true;
        }
    }

    /// Write a custom caption prefix as one run of inlines.
    pub(crate) fn write_caption_prefix(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        prefix: CaptionPrefix<'_>,
    ) -> Result<(), Error> {
        let outer = self.inline_run_boundaries();
        let after_hard_break = self.write_inlines_within(
            traversal,
            prefix.leading(),
            prefix.leading_boundaries(outer),
        )?;
        let Some(tail) = prefix.tail() else {
            return Ok(());
        };
        let previous_boundaries = replace(&mut self.text_boundaries, prefix.tail_boundaries(outer));
        self.strip_after_hard_break(after_hard_break);
        let result = match tail {
            CaptionTail::Plain { text, .. } => self.render_plain_text(text),
            CaptionTail::Raw { node, text } => self.render_raw_inline(node, text),
        };
        self.text_boundaries = previous_boundaries;
        result
    }

    /// Render `content` with the given casing, restoring the previous casing
    /// afterwards.
    pub(crate) fn with_text_case(
        &mut self,
        text_case: TextCase,
        content: impl FnOnce(&mut Self) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let previous = self.text_case;
        self.text_case = text_case;
        let result = content(self);
        self.text_case = previous;
        result
    }

    /// Render through this visitor into a temporary buffer and return the roff.
    ///
    /// Document context stays live: diagnostics, index collection and the
    /// section titles checked for order. State tied to the output position
    /// starts fresh in the buffer and is restored afterward: the font,
    /// casing, whitespace handling, text boundaries, inline-span and
    /// hard-break state, whether paragraphs are the NAME line, and the link
    /// label. The caller places the text, so a link inside it is written to
    /// the buffer as its own command rather than into a label the caller has
    /// open.
    pub(crate) fn capture(
        &mut self,
        render: impl FnOnce(&mut Self) -> Result<(), Error>,
    ) -> Result<String, Error> {
        self.writer.push_capture();
        let link_label = self.link_label.take();
        let current_font = replace(&mut self.current_font, "\\fR");
        let text_case = replace(&mut self.text_case, TextCase::Preserve);
        let text_escape_mode = replace(&mut self.text_escape_mode, EscapeMode::Normalize);
        let text_boundaries = replace(&mut self.text_boundaries, TextBoundaries::BOTH);
        let in_inline_span = replace(&mut self.in_inline_span, false);
        let strip_next_leading_space = replace(&mut self.strip_next_leading_space, false);
        let in_name_section = replace(&mut self.in_name_section, false);
        let result = render(self);
        self.in_name_section = in_name_section;
        self.strip_next_leading_space = strip_next_leading_space;
        self.in_inline_span = in_inline_span;
        self.text_boundaries = text_boundaries;
        self.text_escape_mode = text_escape_mode;
        self.text_case = text_case;
        self.current_font = current_font;
        self.link_label = link_label;
        let output = self.writer.pop_capture();
        result?;
        Ok(String::from_utf8(output)
            .unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned()))
    }

    /// Record a level-1 section title for validation.
    pub(crate) fn record_section_title(&mut self, title: &str) {
        if self.first_section_title.is_none() {
            self.first_section_title = Some(title.to_string());
        } else if self.second_section_title.is_none() {
            self.second_section_title = Some(title.to_string());
        }
    }

    pub(crate) fn warn_unsupported_parser_variant(&mut self, kind: &str) {
        self.diagnostics.warn_with_advice(
            format!("an unsupported parser {kind} variant was omitted from manpage output"),
            "Use another backend for this document and report the unsupported construct.",
        );
    }

    /// Write a blank line for spacing.
    pub(crate) fn write_sp(&mut self) -> Result<(), Error> {
        writeln!(self.writer, ".sp")?;
        Ok(())
    }

    pub(crate) fn render_title_inlines(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        title: Option<ContentRef<'_>>,
    ) -> Result<(), Error> {
        // Titles use collapsed whitespace; their bodies retain authored spacing.
        let previous = replace(&mut self.text_escape_mode, EscapeMode::Collapse);
        let result = title.map_or(Ok(()), |title| self.write_content(traversal, title));
        self.text_escape_mode = previous;
        result
    }

    /// Render a block title with the caption resolved by the parser.
    pub(crate) fn render_captioned_title(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        title: Option<ContentRef<'_>>,
        attributes: AttributesRef<'_>,
    ) -> Result<(), Error> {
        if title.is_none() {
            return Ok(());
        }

        let prefix = match CaptionRef::resolve(
            attributes,
            self.converter.parser_options.document_attributes().into(),
            None,
        ) {
            Some(CaptionRef::Numbered {
                label,
                number: Some(number),
                ..
            }) => Some(format!("{label} {number}. ")),
            Some(CaptionRef::Custom(prefix)) => Some(prefix.to_string()),
            Some(_) | None => None,
        };
        self.render_font("\\fB", false, |visitor| {
            if let Some(AttributeValueRef::Content(content)) = attributes.get("caption") {
                visitor.write_content(traversal, content)?;
            } else if let Some(prefix) = prefix {
                write!(
                    visitor.writer_mut(),
                    "{}",
                    manify(&prefix, EscapeMode::Collapse)
                )?;
            }
            visitor.render_title_inlines(traversal, title)
        })?;
        writeln!(self.writer_mut())?;
        writeln!(self.writer_mut(), ".br")?;
        Ok(())
    }
}

impl<'a, W: Write> BlockVisitor<'a> for ManpageVisitor<'a, '_, W> {
    type Error = Error;

    fn visit_block(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        block: BlockRef<'a>,
    ) -> Result<(), Error> {
        match block.kind() {
            BlockKind::Section(node) => self.render_section(traversal, node),
            BlockKind::Paragraph(node) => self.render_paragraph(traversal, node),
            BlockKind::OrderedList(node) => self.render_ordered_list(traversal, node),
            BlockKind::UnorderedList(node) => self.render_unordered_list(traversal, node),
            BlockKind::DescriptionList(node) => self.render_description_list(traversal, node),
            BlockKind::CalloutList(node) => self.render_callout_list(traversal, node),
            BlockKind::Admonition(node) => self.render_admonition(traversal, node),
            BlockKind::Image(node) => self.render_image(traversal, node),
            BlockKind::Audio(node) => self.render_audio(traversal, node),
            BlockKind::Video(node) => self.render_video(traversal, node),
            BlockKind::DiscreteHeading(node) => {
                self.write_sp()?;
                self.render_font("\\fB", false, |visitor| {
                    visitor.render_title_inlines(traversal, node.title())
                })?;
                writeln!(self.writer)?;
                Ok(())
            }
            BlockKind::ThematicBreak(_) => {
                self.write_sp()?;
                writeln!(self.writer, ".ce")?;
                writeln!(self.writer, "* * *")?;
                writeln!(self.writer, ".ce 0")?;
                Ok(())
            }
            BlockKind::PageBreak(_) => {
                writeln!(self.writer, ".bp")?;
                Ok(())
            }
            BlockKind::TableOfContents(_)
            | BlockKind::DocumentAttribute(_)
            | BlockKind::Comment(_) => Ok(()),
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

impl<'a, W: Write> DocumentVisitor<'a> for ManpageVisitor<'a, '_, W> {
    fn visit_document_start(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        doc: DocumentRef<'a>,
    ) -> Result<(), Self::Error> {
        self.render_document_start(traversal, doc)
    }

    fn visit_document_supplements(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        doc: DocumentRef<'a>,
    ) -> Result<(), Self::Error> {
        // In embedded mode, skip NOTES and AUTHOR(S) sections (matches asciidoctor --embedded)
        if self.converter.options.embedded() {
            return Ok(());
        }

        // Render footnotes as NOTES section (matching asciidoctor)
        if doc.footnotes().next().is_some() {
            let w = self.writer_mut();
            writeln!(w, ".SH \"NOTES\"")?;

            for footnote in doc.footnotes() {
                let w = self.writer_mut();
                writeln!(w, ".IP [{}] 4", footnote.number())?;
                self.write_content(traversal, footnote.content())?;
                let w = self.writer_mut();
                writeln!(w)?;
            }
        }

        // Render AUTHOR(S) section if document has authors
        if let Some(header) = doc.header()
            && header.authors().next().is_some()
        {
            let w = self.writer_mut();
            if header.authors().count() == 1 {
                writeln!(w, ".SH \"AUTHOR\"")?;
            } else {
                writeln!(w, ".SH \"AUTHORS\"")?;
            }
            for author in header.authors() {
                let w = self.writer_mut();
                writeln!(w, ".sp")?;
                let name = crate::document::format_author_name(author);
                write!(w, "\\fB{}\\fP", manify(&name, EscapeMode::Normalize))?;
                if let Some(email) = author.email() {
                    let escaped_email = escape_roff_macro_argument(email).replace('@', "\\(at");
                    writeln!(w, " \\c\n.MTO \"{escaped_email}\" \"\" \"\"")?;
                } else {
                    writeln!(w)?;
                }
            }
        }

        Ok(())
    }

    fn visit_document_end(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        _doc: DocumentRef<'a>,
    ) -> Result<(), Self::Error> {
        // Validate manpage section order conventions
        const SECTION_ORDER_ADVICE: &str =
            "Manpage output conventionally starts with the name section followed by SYNOPSIS.";

        let name_section_title =
            document_attribute_text((traversal).get("manname-title")).unwrap_or("Name");
        if let Some(ref first) = self.first_section_title
            && !first.eq_ignore_ascii_case("Name")
            && !first.eq_ignore_ascii_case(name_section_title)
        {
            self.diagnostics.warn_with_advice(
                format!("manpage convention: name section should be first, got `{first}`"),
                SECTION_ORDER_ADVICE,
            );
        }
        if let Some(ref second) = self.second_section_title
            && !second.eq_ignore_ascii_case("SYNOPSIS")
        {
            self.diagnostics.warn_with_advice(
                format!(
                    "manpage convention: SYNOPSIS should be the second section, got `{second}`"
                ),
                SECTION_ORDER_ADVICE,
            );
        }
        Ok(())
    }
}

impl<'a, W: Write> acdc_converters_core::visitor::InlineVisitor<'a> for ManpageVisitor<'a, '_, W> {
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
    ) -> Result<(), Self::Error> {
        let saved = self.in_inline_span;
        if acdc_converters_core::visitor::is_formatting_span(node) {
            self.in_inline_span = true;
        }

        let result = self.render_inline_node(traversal, node);

        self.in_inline_span = saved;
        result
    }
}

#[cfg(test)]
mod tests;
