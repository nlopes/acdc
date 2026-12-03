use std::io::{self, BufWriter, Write};

use acdc_converters_core::{Converter as _, TraversalContext};
use acdc_parser::ast::{AuthorRef, ContentRef, HeaderRef};
use crossterm::{
    QueueableCommand,
    style::{Print, PrintStyledContent, Stylize},
};

use crate::{Error, TerminalVisitor};

impl<'a, W: Write> TerminalVisitor<'a, '_, W> {
    pub(crate) fn render_header(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        header: HeaderRef<'_>,
    ) -> Result<(), Error> {
        let cloned_converter = self.converter;
        let buffer = Vec::new();
        let inner = BufWriter::new(buffer);
        let mut temp_visitor =
            TerminalVisitor::new(inner, cloned_converter, self.diagnostics.reborrow());

        for node in header.title().into_iter().flat_map(ContentRef::inlines) {
            temp_visitor.write_inline(traversal, node)?;
        }
        if let Some(subtitle) = header.subtitle() {
            write!(temp_visitor.writer, ": ")?;
            for node in subtitle.inlines() {
                temp_visitor.write_inline(traversal, node)?;
            }
        }

        let buffer = temp_visitor
            .into_writer()
            .into_inner()
            .map_err(io::IntoInnerError::into_error)?;
        let title_content = String::from_utf8(buffer)
            .map_err(|e| {
                tracing::debug!(?e, "failed to convert document title to UTF-8 string");
                e
            })
            .unwrap_or_default()
            .trim()
            .to_string();

        let converter = self.converter;
        let w = self.writer_mut();
        w.queue(PrintStyledContent(title_content.bold().underlined()))?;

        let mut authors = header.authors().peekable();
        if authors.peek().is_some() {
            writeln!(w)?;
            w.queue(PrintStyledContent("by ".italic()))?;
            while let Some(author) = authors.next() {
                visit_author(author, w)?;
                if authors.peek().is_some() {
                    w.queue(Print(", "))?;
                }
            }
            writeln!(w)?;
        }

        // Render revision info if present
        let text_attribute = |name| {
            converter
                .document_attributes()
                .get(name)
                .and_then(|value| value.text())
        };
        let revnumber = text_attribute("revnumber");
        let revdate = text_attribute("revdate");
        let revremark = text_attribute("revremark");

        if revnumber.is_some() || revdate.is_some() {
            if let Some(revnumber) = revnumber {
                let label = converter
                    .document_attributes()
                    .get("version-label")
                    .and_then(|value| value.text())
                    .filter(|label| !label.is_empty());
                let revision = label.map_or_else(
                    || revnumber.to_string(),
                    |label| format!("{label} {revnumber}"),
                );
                w.queue(PrintStyledContent(revision.dim()))?;
                if revdate.is_some() {
                    w.queue(PrintStyledContent(", ".dim()))?;
                }
            }
            if let Some(revdate) = revdate {
                w.queue(PrintStyledContent(revdate.to_string().dim()))?;
            }
            writeln!(w)?;
            if let Some(revremark) = revremark {
                w.queue(PrintStyledContent(revremark.to_string().dim().italic()))?;
                writeln!(w)?;
            }
        }

        w.queue(Print("\n"))?;
        Ok(())
    }
}

fn visit_author<W: Write + ?Sized>(author: AuthorRef<'_>, w: &mut W) -> Result<(), io::Error> {
    w.queue(PrintStyledContent(
        acdc_converters_core::author_name(author).italic(),
    ))?;
    if let Some(email) = author.email() {
        w.queue(PrintStyledContent(format!(" <{email}>").italic()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::create_test_converter_with;
    use acdc_converters_core::{Diagnostics, WarningSource, visitor::DocumentVisitor};
    use acdc_parser::{Options, parse};

    fn render(source: &str) -> Result<Vec<u8>, Error> {
        let parsed = parse(source, &Options::default())?;
        let converter = create_test_converter_with(acdc_parser::DocumentAttributes::from(
            parsed.document().attributes(),
        ));
        let mut warnings = Vec::new();
        let warning_source = WarningSource::new("terminal");
        let mut diagnostics = Diagnostics::new(&warning_source, &mut warnings);
        let attribute_header =
            acdc_converters_core::Converter::document_attributes(&converter).clone();
        let mut traversal = TraversalContext::new(&attribute_header);
        let mut visitor = TerminalVisitor::new(Vec::new(), &converter, diagnostics.reborrow());
        visitor.visit_document(&mut traversal, parsed.document())?;
        Ok(visitor.into_writer())
    }

    #[test]
    fn test_render_document() -> Result<(), Error> {
        assert_eq!(render("")?, b"");
        Ok(())
    }

    #[test]
    fn test_render_document_with_header() -> Result<(), Error> {
        let buffer = render("= Title\nJohn M Doe <johndoe@example.com>\n")?;
        assert_eq!(buffer, b"\x1b[1m\x1b[4mTitle\x1b[0m\n\x1b[3mby \x1b[0m\x1b[3mJohn M Doe\x1b[0m\x1b[3m <johndoe@example.com>\x1b[0m\n\n");
        Ok(())
    }

    #[test]
    fn test_render_document_with_blocks() -> Result<(), Error> {
        let buffer = render("Hello, world!\n\n== Section\n\nHello, section!\n")?;
        let output = String::from_utf8_lossy(&buffer);

        // Verify output contains expected content (with new section formatting)
        assert!(
            output.contains("Hello, world!"),
            "Should contain paragraph text"
        );
        assert!(output.contains("Section"), "Should contain section title");
        assert!(
            output.contains("Hello, section!"),
            "Should contain section content"
        );

        Ok(())
    }
}
