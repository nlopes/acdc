//! Document-level rendering for manpages.
//!
//! Handles the `.TH` title header macro and document preamble.

use std::{borrow::Cow, io::Write};

use acdc_converters_core::{InlineTextTransform, TraversalContext, document_attribute_text};
use acdc_parser::ast::{AuthorRef, ContentRef, DocumentRef, HeaderRef, ReferencesRef};

use crate::{Error, ManpageVisitor, escape::escape_quoted};

const SEE_THE_AUTHOR_SECTION: &str = r#"[see the "AUTHOR(S)" section]"#;

/// Format an author's full name for display.
pub(crate) fn format_author_name(author: AuthorRef<'_>) -> String {
    acdc_converters_core::author_name(author)
}

/// Format the author line for the comment header.
///
/// Returns all author names comma-separated if available, otherwise a
/// reference to the AUTHOR(S) section.
fn format_author_line<'doc>(authors: impl Iterator<Item = AuthorRef<'doc>>) -> String {
    let mut authors = authors.peekable();
    if authors.peek().is_none() {
        SEE_THE_AUTHOR_SECTION.to_string()
    } else {
        authors
            .map(format_author_name)
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// Write a comment line with a right-aligned label (12 chars total width).
fn write_comment_line<W: Write + ?Sized>(
    w: &mut W,
    label: &str,
    value: &str,
) -> std::io::Result<()> {
    // Labels are right-aligned to 11 characters (including the colon)
    // This matches asciidoctor's comment header alignment
    let separator = if value.is_empty() { "" } else { " " };
    writeln!(w, r#".\"{:>11}{separator}{value}"#, format!("{label}:"))
}

/// Write URL and MTO macro definitions for link handling.
fn write_url_macros<W: Write + ?Sized>(w: &mut W, linkstyle: &str) -> std::io::Result<()> {
    writeln!(w, ".de URL")?;
    writeln!(w, r"\fI\\$2\fP <\\$1>\\$3")?;
    writeln!(w, "..")?;
    writeln!(w, ".als MTO URL")?;
    writeln!(w, ".if \\n[.g] \\{{\\")?;
    writeln!(w, ".  mso www.tmac")?;
    writeln!(w, ".  am URL")?;
    writeln!(w, ".    ad l")?;
    writeln!(w, ".  .")?;
    writeln!(w, ".  am MTO")?;
    writeln!(w, ".    ad l")?;
    writeln!(w, ".  .")?;
    writeln!(w, ".  LINKSTYLE {linkstyle}")?;
    writeln!(w, r".\}}")?;
    Ok(())
}

/// Plain text for verbatim block content.
///
/// Hard line breaks are newlines, and numeric character references decode to
/// characters because roff output carries no HTML entities. Passthroughs apply
/// their own typography settings, independently of the surrounding block.
pub(crate) fn extract_verbatim_text(nodes: ContentRef<'_>) -> String {
    InlineTextTransform::default()
        .line_break("\n")
        .decode_char_refs(true)
        .rendered()
        .content_to_string(nodes)
}

/// Plain text for a roff line that cannot carry markup, such as `.SH` or `.TH`.
///
/// Every node contributes its text: a link contributes its link text, and a
/// cross-reference contributes its target's reference text, matching
/// `asciidoctor`.
pub(crate) fn extract_heading_text(
    nodes: Option<ContentRef<'_>>,
    references: Option<ReferencesRef<'_>>,
) -> String {
    nodes.map_or_else(String::new, |nodes| {
        reference_text_transform(references).content_to_string(nodes)
    })
}

/// Plain-text extraction that decodes character references and, once a
/// document is being converted, resolves cross-references through its catalog.
pub(crate) fn reference_text_transform(
    references: Option<ReferencesRef<'_>>,
) -> InlineTextTransform<'static, '_> {
    let transform = InlineTextTransform::default().decode_char_refs(true);
    references.map_or(transform, |references| transform.references(references))
}

impl<'a, W: Write> ManpageVisitor<'a, '_, W> {
    /// Visit document start - generates the .TH header and preamble.
    ///
    /// Reads manpage attributes that were derived by the parser:
    /// - `mantitle`: The program name from the document title
    /// - `manvolnum`: The volume number from the document title
    /// - `manname`: From NAME section (or falls back to mantitle)
    /// - `manpurpose`: From NAME section (after ` - `)
    /// - `_manpage_title_conforming`: Whether the title conforms to name(volume) format
    pub(crate) fn render_document_start(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        doc: DocumentRef<'a>,
    ) -> Result<(), Error> {
        if let Some(title) = doc.header().and_then(HeaderRef::title) {
            self.collect_index_terms_from_inlines(traversal, title)?;
        }

        // In embedded mode, skip the entire preamble (comment block, .TH, macros, settings)
        // This matches asciidoctor's --embedded behavior for manpages
        if self.converter.options.embedded() {
            return Ok(());
        }

        // Ensure we have a header
        if doc.header().is_none() {
            return Err(Error::MissingHeader);
        }

        let mantitle = document_attribute_text((doc.attributes()).get("mantitle"))
            .ok_or_else(|| Error::InvalidManpageTitle("missing mantitle attribute".to_string()))?;
        let manvolnum = document_attribute_text((doc.attributes()).get("manvolnum")).unwrap_or("1");

        let mansource = document_attribute_text((doc.attributes()).get("mansource"))
            .or_else(|| document_attribute_text((doc.attributes()).get("man source")))
            .or_else(|| document_attribute_text((doc.attributes()).get("man-source")))
            .unwrap_or_default();
        let manmanual = document_attribute_text((doc.attributes()).get("manmanual"))
            .or_else(|| document_attribute_text((doc.attributes()).get("man manual")))
            .or_else(|| document_attribute_text((doc.attributes()).get("man-manual")))
            .unwrap_or_default();
        let date = if doc.attributes().contains("reproducible") {
            None
        } else {
            document_attribute_text(doc.attributes().get("docdate"))
        };

        self.write_preamble_header(doc, mantitle, manvolnum, date, mansource, manmanual)?;

        Ok(())
    }

    /// Write the full roff preamble: comment block, .TH, settings, and URL macros.
    fn write_preamble_header(
        &mut self,
        doc: DocumentRef<'a>,
        mantitle: &str,
        manvolnum: &str,
        date: Option<&str>,
        mansource: &str,
        manmanual: &str,
    ) -> Result<(), Error> {
        let references = self.converter.references;
        let generator = self.converter.options.generator_metadata();
        let w = self.writer_mut();
        writeln!(w, r#"'\" t"#)?;

        let title_for_comment = doc.header().map_or_else(
            || mantitle.to_string(),
            |h| {
                let full_title = extract_heading_text(h.title(), references);
                full_title
                    .rsplit_once('(')
                    .filter(|(_, vol)| vol.ends_with(')') && vol.len() <= 3)
                    .map_or(full_title.clone(), |(name, _)| name.to_string())
            },
        );
        let author_line = doc.header().map_or_else(
            || SEE_THE_AUTHOR_SECTION.to_string(),
            |h| format_author_line(h.authors()),
        );
        let manual_display = if manmanual.is_empty() {
            r"\ \&".to_string()
        } else {
            manmanual.to_string()
        };
        let source_display = if mansource.is_empty() {
            r"\ \&".to_string()
        } else {
            mansource.to_string()
        };

        write_comment_line(w, "Title", &title_for_comment)?;
        write_comment_line(w, "Author", &author_line)?;
        // The caller identifies itself; with no name there is nothing to credit.
        match (generator.name(), generator.version()) {
            ("", _) => {}
            (name, "") => write_comment_line(w, "Generator", name)?,
            (name, version) => write_comment_line(w, "Generator", &format!("{name} {version}"))?,
        }
        if let Some(date) = date {
            write_comment_line(w, "Date", date)?;
        }
        write_comment_line(w, "Manual", &manual_display)?;
        write_comment_line(w, "Source", &source_display)?;
        write_comment_line(w, "Language", "English")?;
        writeln!(w, r#".\""#)?;

        let th_source = if mansource.is_empty() {
            Cow::Borrowed(r"\ \&")
        } else {
            escape_quoted(mansource)
        };
        let th_manual = if manmanual.is_empty() {
            Cow::Borrowed(r"\ \&")
        } else {
            escape_quoted(manmanual)
        };
        let uppercase_title = mantitle.to_uppercase();
        let quoted_title = escape_quoted(&uppercase_title);
        let escaped_title = quoted_title.replace('-', r"\-");
        writeln!(
            w,
            ".TH \"{}\" \"{}\" \"{}\" \"{}\" \"{}\"",
            escaped_title,
            escape_quoted(manvolnum),
            escape_quoted(date.unwrap_or_default()),
            th_source,
            th_manual
        )?;

        writeln!(w, r".ie \n(.g .ds Aq \(aq")?;
        writeln!(w, r".el       .ds Aq '")?;
        writeln!(w, r".ss \n[.ss] 0")?;
        writeln!(w, ".nh")?;
        writeln!(w, ".ad l")?;

        let linkstyle = document_attribute_text((doc.attributes()).get("man-linkstyle"))
            .unwrap_or("blue R < >");
        write_url_macros(w, linkstyle)?;

        Ok(())
    }
}
