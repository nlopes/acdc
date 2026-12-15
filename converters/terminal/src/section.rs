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
    style::{PrintStyledContent, Stylize, style},
};

use crate::TerminalVisitor;

impl<'a, W: Write> TerminalVisitor<'a, '_, W> {
    pub(crate) fn render_section(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        section: SectionRef<'a>,
    ) -> Result<(), crate::Error> {
        if section
            .metadata()
            .options()
            .iter()
            .any(|value| value == "notitle")
        {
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

        let raw_title = crate::extract_heading_content(section.title(), converter.references);
        let title = format_args!("{prefix}{raw_title}");
        let title = style(title);

        let tw = converter.terminal_width();
        let w = self.writer_mut();
        writeln!(w)?;

        match effective_level {
            0 | 1 => {
                // Level 0/1: Full-width rule above, bold title, rule below
                let color = converter.appearance.colors.section_h1;
                let rule = "━".repeat(tw);
                w.queue(PrintStyledContent(rule.as_str().with(color)))?;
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
        let styled = crate::extract_heading_content(header.title(), converter.references)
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
mod tests {
    use acdc_parser::{Options, ast::BlockKind, parse};

    use crate::extract_heading_content;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    /// Heading text of the only block in `source`, read through the
    /// document's reference catalog as the converter reads it.
    fn heading_text(source: &str) -> Result<String, Box<dyn std::error::Error>> {
        let parsed = parse(source, &Options::default())?;
        let document = parsed.document();
        let mut blocks = document.blocks();
        let (Some(block), None) = (blocks.next(), blocks.next()) else {
            return Err(format!("expected one block in {source:?}").into());
        };
        let content = if let BlockKind::Section(section) = block.kind() {
            section.title()
        } else if let BlockKind::DelimitedListing(listing) = block.kind() {
            Some(listing.content())
        } else {
            return Err(format!("expected a section or listing in {source:?}").into());
        };
        Ok(extract_heading_content(
            content,
            Some(document.references()),
        ))
    }

    #[test]
    fn extract_bold_wrapping_plain_text() -> TestResult {
        assert_eq!(heading_text("== *bold title*")?, "bold title");
        Ok(())
    }

    #[test]
    fn extract_passthrough_text_in_title() -> TestResult {
        assert_eq!(
            heading_text("== Title with +code+ text")?,
            "Title with code text"
        );
        Ok(())
    }

    #[test]
    fn extract_link_macro_with_text() -> TestResult {
        assert_eq!(
            heading_text("== See link:https://example.com[Example]")?,
            "See Example"
        );
        Ok(())
    }

    #[test]
    fn extract_link_macro_without_text() -> TestResult {
        assert_eq!(
            heading_text("== link:https://example.com[]")?,
            "https://example.com"
        );
        Ok(())
    }

    #[test]
    fn extract_mixed_content() -> TestResult {
        assert_eq!(heading_text("== *bold* and +code+")?, "bold and code");
        Ok(())
    }

    /// A title cannot hold a callout marker, so read listing content, which
    /// can, through the same heading extraction.
    #[test]
    fn extract_callout_ref() -> TestResult {
        assert_eq!(heading_text("----\nCode <1>\n----")?, "Code <1>");
        Ok(())
    }

    #[test]
    fn extract_standalone_curved_apostrophe() -> TestResult {
        assert_eq!(heading_text("== it`'s")?, "it\u{2019}s");
        Ok(())
    }
}
