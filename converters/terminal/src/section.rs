#[cfg(test)]
use std::collections::HashMap;
use std::io::Write;

use acdc_converters_core::{
    TraversalContext,
    section::{
        appendix_number_prefix, book_chapter_signifier, effective_section_level,
        part_number_prefix, section_number_prefix,
    },
};
use acdc_parser::{
    SectionKind,
    ast::{DiscreteHeadingRef, SectionRef},
};
use crossterm::{
    QueueableCommand,
    style::{PrintStyledContent, Stylize},
};

use crate::TerminalVisitor;

impl<'a, W: Write> TerminalVisitor<'a, '_, W> {
    pub(crate) fn render_section(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        section: SectionRef<'a>,
    ) -> Result<(), crate::Error> {
        if section.options().iter().any(|value| value == "notitle") {
            return Ok(());
        }

        let converter = self.converter;
        let effective_level = effective_section_level(section.level(), section.kind());
        let is_appendix = section.kind() == SectionKind::Appendix;
        let is_part = section.level() == 0 && section.kind() == SectionKind::Normal;

        let prefix = section.number().map_or_else(String::new, |number| {
            if is_appendix {
                appendix_number_prefix(number, string_attribute(traversal, "appendix-caption"))
            } else if is_part {
                part_number_prefix(number, string_attribute(traversal, "part-signifier"))
            } else if section.level() == 1 && section.kind() == SectionKind::Normal {
                let signifier = book_chapter_signifier(traversal, Some("Chapter"));
                section_number_prefix(number, signifier)
            } else {
                section_number_prefix(number, None)
            }
        });

        let raw_title = crate::extract_heading_content(section.title(), &converter.references);
        let title = format!("{prefix}{raw_title}");

        let tw = converter.terminal_width;
        let w = self.writer_mut();
        writeln!(w)?;

        match effective_level {
            0 | 1 => {
                // Level 0/1: Full-width rule above, bold title, rule below
                let color = converter.appearance.colors.section_h1;
                let rule = "━".repeat(tw);
                w.queue(PrintStyledContent(rule.clone().with(color)))?;
                writeln!(w)?;
                w.queue(PrintStyledContent(title.bold().with(color)))?;
                writeln!(w)?;
                w.queue(PrintStyledContent(rule.with(color)))?;
                writeln!(w)?;
            }
            2 => {
                // Level 2: Half-width rule + bold title
                let color = converter.appearance.colors.section_h2;
                let rule = "─".repeat(tw / 2);
                w.queue(PrintStyledContent(rule.with(color)))?;
                writeln!(w)?;
                w.queue(PrintStyledContent(title.bold().with(color)))?;
                writeln!(w)?;
            }
            3 => {
                // Level 3: Short rule prefix + bold title
                let color = converter.appearance.colors.section_h3;
                w.queue(PrintStyledContent("─── ".with(color)))?;
                w.queue(PrintStyledContent(title.bold().with(color)))?;
                writeln!(w)?;
            }
            4 => {
                // Level 4: Bold only (no separator)
                let styled = title.bold().with(converter.appearance.colors.section_h4);
                QueueableCommand::queue(w, PrintStyledContent(styled))?;
                writeln!(w)?;
            }
            5 => {
                // Level 5: Bold + Italic (no separator)
                let styled = title
                    .bold()
                    .italic()
                    .with(converter.appearance.colors.section_h5);
                QueueableCommand::queue(w, PrintStyledContent(styled))?;
                writeln!(w)?;
            }
            _ => {
                // Level 6+: Italic only (no separator)
                let styled = title.italic().with(converter.appearance.colors.section_h6);
                QueueableCommand::queue(w, PrintStyledContent(styled))?;
                writeln!(w)?;
            }
        }

        Ok(())
    }

    pub(crate) fn render_discrete_header(
        &mut self,
        header: DiscreteHeadingRef<'_>,
    ) -> Result<(), crate::Error> {
        let converter = self.converter;
        let w = self.writer_mut();
        // Discrete headers render similar to level 4 sections (bold only)
        let styled = crate::extract_heading_content(header.title(), &converter.references)
            .bold()
            .with(converter.appearance.colors.section_h4);
        QueueableCommand::queue(w, PrintStyledContent(styled))?;
        writeln!(w)?;
        writeln!(w)?;
        Ok(())
    }
}

fn string_attribute<'a>(attributes: &'a TraversalContext<'_>, name: &str) -> Option<&'a str> {
    attributes.get(name).and_then(|value| value.text())
}

#[cfg(test)]
fn extract_title_text(
    title: &[acdc_parser::edit::InlineNode<'_>],
    references: &HashMap<&str, acdc_parser::edit::ReferenceTarget<'_>>,
) -> String {
    acdc_converters_core::InlineTextTransform::default()
        .decode_char_refs(true)
        .references(references.into())
        .to_string(title)
}

#[cfg(test)]
mod tests {
    use super::*;
    use acdc_parser::{
        FormatKind, FormattingForm, Location,
        edit::{CalloutMarker, Formatted, InlineNode, Link, Plain, Source, Verbatim},
    };

    fn plain(s: &str) -> InlineNode<'_> {
        InlineNode::Plain(Plain::new(s, Location::default()))
    }

    fn verbatim(s: &str) -> InlineNode<'_> {
        InlineNode::Verbatim(Verbatim::new(s, Location::default()))
    }

    fn bold(nodes: Vec<InlineNode>) -> InlineNode {
        InlineNode::Formatted(Formatted::new(
            FormatKind::Bold,
            FormattingForm::Constrained,
            nodes,
            Location::default(),
        ))
    }

    /// A catalog is only consulted for a cross-reference with no text of its
    /// own; these cases hold none.
    fn no_references() -> HashMap<&'static str, acdc_parser::edit::ReferenceTarget<'static>> {
        HashMap::new()
    }

    #[test]
    fn extract_bold_wrapping_plain_text() {
        let title = [bold(vec![plain("bold title")])];
        assert_eq!(extract_title_text(&title, &no_references()), "bold title");
    }

    #[test]
    fn extract_verbatim_text_in_title() {
        let title = [plain("Title with "), verbatim("code"), plain(" text")];
        assert_eq!(
            extract_title_text(&title, &no_references()),
            "Title with code text"
        );
    }

    #[test]
    fn extract_link_macro_with_text() {
        let link = InlineNode::Link(Box::new(
            Link::new(Source::name("https://example.com"), Location::default())
                .with_text(vec![plain("Example")]),
        ));
        let title = [plain("See "), link];
        assert_eq!(extract_title_text(&title, &no_references()), "See Example");
    }

    #[test]
    fn extract_link_macro_without_text() {
        let link = InlineNode::Link(Box::new(Link::new(
            Source::name("https://example.com"),
            Location::default(),
        )));
        let title = [link];
        assert_eq!(
            extract_title_text(&title, &no_references()),
            "https://example.com"
        );
    }

    #[test]
    fn extract_mixed_content() {
        let title = [bold(vec![plain("bold")]), plain(" and "), verbatim("code")];
        assert_eq!(
            extract_title_text(&title, &no_references()),
            "bold and code"
        );
    }

    #[test]
    fn extract_callout_ref() {
        let title = [
            plain("Code "),
            InlineNode::Callout(CalloutMarker::explicit(1, Location::default())),
        ];
        assert_eq!(extract_title_text(&title, &no_references()), "Code <1>");
    }

    #[test]
    fn extract_standalone_curved_apostrophe() {
        let title = [
            plain("it"),
            InlineNode::StandaloneCurvedApostrophe(
                acdc_parser::edit::StandaloneCurvedApostrophe::new(Location::default()),
            ),
            plain("s"),
        ];
        assert_eq!(extract_title_text(&title, &no_references()), "it\u{2019}s");
    }
}
