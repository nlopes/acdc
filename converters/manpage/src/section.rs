//! Section rendering for manpages.
//!
//! Handles `.SH` (section) and `.SS` (subsection) macros.

use std::io::Write;

use acdc_converters_core::{TraversalContext, document_attribute_text};
use acdc_parser::{SectionKind, ast::SectionRef};

use crate::{
    Error, ManpageVisitor,
    document::extract_heading_text,
    escape::{escape_quoted, uppercase_title},
};

impl<'a, W: Write> ManpageVisitor<'a, '_, W> {
    /// Visit a section and its content.
    pub(crate) fn render_section(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        section: SectionRef<'a>,
    ) -> Result<(), Error> {
        if let Some(title) = section.title() {
            self.collect_index_terms_from_inlines(traversal, title)?;
        }
        let title_text = extract_heading_text(section.title(), self.converter.references);

        // Track level-1 section titles for convention validation. A section in
        // an AsciiDoc table cell belongs to the cell's nested document.
        if section.level() == 1 && !traversal.is_nested_document() {
            self.record_section_title(&title_text);
        }

        let name_section_title =
            document_attribute_text((traversal).get("manname-title")).unwrap_or("Name");
        let is_name_section =
            section.level() == 1 && title_text.eq_ignore_ascii_case(name_section_title);

        // In embedded mode, skip the name section (matches asciidoctor --embedded).
        if self.converter.options.embedded() && is_name_section {
            return Ok(());
        }

        if !section
            .metadata()
            .options()
            .iter()
            .any(|option| option == "notitle")
        {
            // Level 1 sections use .SH, level 2+ use .SS
            // Manpage convention: uppercase section titles for level 1
            let w = self.writer_mut();

            if section.level() == 1 {
                // Main section - .SH with uppercase title
                writeln!(
                    w,
                    ".SH \"{}\"",
                    escape_quoted(&uppercase_title(&title_text))
                )?;
            } else if section.level() <= 2 {
                // Subsection - .SS (preserve original case, matching asciidoctor)
                writeln!(w, ".SS \"{}\"", escape_quoted(&title_text))?;
            } else {
                // Levels 3+ - no roff section macro exists; render as bold paragraph heading
                writeln!(w, ".sp")?;
                self.render_font("\\fB", false, |visitor| {
                    visitor.render_title_inlines(traversal, section.title())
                })?;
                writeln!(self.writer_mut())?;
            }
        }

        if is_name_section {
            self.in_name_section = true;
        }

        // Keep authored content before the generated catalog.
        for block in section.blocks() {
            traversal.visit_block(self, block)?;
        }
        if section.kind() == SectionKind::Index && self.converter.has_valid_index_section {
            self.render_index_catalog()?;
        }

        if is_name_section {
            self.in_name_section = false;
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::escape::uppercase_title;

    #[test]
    fn test_uppercase_section() {
        assert_eq!(uppercase_title("description"), "DESCRIPTION");
        assert_eq!(uppercase_title("See Also"), "SEE ALSO");
        assert_eq!(uppercase_title("NAME"), "NAME");
    }
}
