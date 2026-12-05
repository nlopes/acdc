//! Manpage converter for `AsciiDoc` documents.
//!
//! This converter outputs native roff/troff format suitable for the `man` command.
//! It targets modern GNU groff and produces semantically equivalent output to
//! Asciidoctor's manpage backend.
//!
//! # Example
//!
//! ```no_run
//! use std::path::Path;
//! use acdc_converters_manpage::Converter;
//! use acdc_converters_core::{Converter as _, Options};
//!
//! let options = Options::default();
//! let converter = Converter::new(options, acdc_parser::Options::builder())?;
//! let parsed = acdc_parser::parse(
//!     "= cmd(1)\n\n== Name\n\ncmd - run a command\n",
//!     converter.parser_options(),
//! )?;
//! converter.convert(parsed.document(), Some(Path::new("cmd.adoc")))?;
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! # Output Format
//!
//! The converter generates roff output with:
//! - `.TH` header with program name, volume, date, source, and manual
//! - `.SH` and `.SS` macros for section headings
//! - `.PP`, `.IP`, `.TP` for paragraphs and list items
//! - `.EX`/`.EE` for code examples
//! - `.TS`/`.TE` for tables (tbl preprocessor format)
//! - `\fB`, `\fI`, `\fP` for inline formatting

use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    collections::HashSet,
    io::Write,
    path::{Path, PathBuf},
    rc::Rc,
};

use acdc_converters_core::{
    BackendProfile, Diagnostics, Doctype, Options, TraversalContext, registry::ConverterSpec,
    section::contains_index_section, visitor::DocumentVisitor, xref::XrefGuard,
};

use acdc_parser::{
    AttributeValue, DocumentAttributes, Options as ParserOptions,
    ast::{DocumentRef, ReferencesRef, TocEntryRef},
};

/// Static backend selection offered to applications before parsing.
pub const REGISTRATION: ConverterSpec<()> = ConverterSpec::new("manpage", ());

mod admonition;
mod delimited;
mod document;
mod error;
mod escape;
mod index;
mod inlines;
mod list;
mod manpage_visitor;
mod media;
mod paragraph;
mod section;
mod table;

pub use error::Error;
use manpage_visitor::ManpageVisitor;

const MANPAGE_BACKEND: BackendProfile = BackendProfile::new("manpage", "manpage", "man", ".man");

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct IndexTermLabel {
    plain: String,
    rendered: String,
}

#[derive(Clone, Debug)]
struct IndexTermEntry {
    primary: IndexTermLabel,
    secondary: Option<IndexTermLabel>,
    tertiary: Option<IndexTermLabel>,
    relationship: IndexCatalogRelationship,
}

#[derive(Clone, Debug)]
enum IndexCatalogRelationship {
    None,
    See(IndexTermLabel),
    SeeAlso(Vec<IndexTermLabel>),
}

/// A converter from `AsciiDoc` to manpage output.
#[derive(Clone, Debug)]
pub struct Converter<'a> {
    options: Options,
    parser_options: ParserOptions<'a>,
    /// The document's cross-reference targets; absent until a document is converted.
    references: Option<ReferencesRef<'a>>,
    /// Keeps a cross-reference inside a resolved target's text from recursing.
    xref_guard: XrefGuard,
    top_level_section_ids: Rc<HashSet<&'a str>>,
    static_media_warning: Rc<Cell<bool>>,
    inline_role_warning: Rc<Cell<bool>>,
    index_entries: Rc<RefCell<Vec<IndexTermEntry>>>,
    has_valid_index_section: bool,
}

impl Converter<'_> {
    /// Convert a document to manpage output, writing to the provided writer.
    /// Date fields use the document's resolved `docdate` unless `reproducible` is set.
    ///
    /// # Errors
    ///
    /// Returns an error if conversion or writing fails.
    pub fn write_document<W: Write>(
        &self,
        doc: DocumentRef<'_>,
        writer: W,
        _source_file: Option<&Path>,
        diagnostics: &mut Diagnostics<'_>,
    ) -> Result<(), Error> {
        let prepared = acdc_converters_core::display::prepare(doc)?;
        let document = prepared.document();
        let attrs: DocumentAttributes<'_> = document.attributes().into();

        // This converter borrows from `doc`; its lifetime is independent of `self`.
        let converter: Converter<'_> = Converter {
            options: self.options.clone(),
            parser_options: ParserOptions::default().with_document_attributes(attrs),
            references: Some(document.references()),
            xref_guard: XrefGuard::default(),
            top_level_section_ids: Rc::new(
                document
                    .toc_entries()
                    .filter(|entry| entry.level() == 1)
                    .map(TocEntryRef::id)
                    .collect(),
            ),
            static_media_warning: Rc::new(Cell::new(false)),
            inline_role_warning: Rc::new(Cell::new(false)),
            index_entries: Rc::new(RefCell::new(Vec::new())),
            has_valid_index_section: contains_index_section(document.blocks()),
        };
        let mut traversal = TraversalContext::new(document.attributes());
        let mut visitor = ManpageVisitor::new(writer, &converter, diagnostics.reborrow());
        visitor.visit_document(&mut traversal, document)
    }

    /// Determine the output file extension based on the volume number.
    fn output_extension(doc: DocumentRef<'_>) -> String {
        // Read manvolnum from document attributes (set by parser)
        acdc_converters_core::document_attribute_text(doc.attributes().get("manvolnum"))
            .map_or_else(|| String::from("1"), str::to_owned)
    }
}

impl<'a> acdc_converters_core::Converter<'a> for Converter<'a> {
    type Error = Error;

    fn document_attributes_defaults() -> &'static [(&'static str, AttributeValue<'static>)] {
        &[(
            "man-linkstyle",
            AttributeValue::String(Cow::Borrowed("blue R < >")),
        )]
    }

    fn new(
        options: Options,
        parser_options: acdc_parser::OptionsBuilder<'a>,
    ) -> Result<Self, Self::Error> {
        let mut parser_options = parser_options;
        for (name, value) in Self::document_attributes_defaults() {
            if parser_options.attribute(name).is_none() {
                parser_options = parser_options.with_default_attribute(*name, value.clone());
            }
        }
        parser_options = parser_options.with_attribute("doctype", Doctype::Manpage.as_str());
        parser_options =
            MANPAGE_BACKEND.apply(parser_options, Doctype::Manpage, options.embedded());

        let parser_options = parser_options.build()?;
        Ok(Self {
            options,
            parser_options,
            references: None,
            xref_guard: XrefGuard::default(),
            top_level_section_ids: Rc::new(HashSet::new()),
            static_media_warning: Rc::new(Cell::new(false)),
            inline_role_warning: Rc::new(Cell::new(false)),
            index_entries: Rc::new(RefCell::new(Vec::new())),
            has_valid_index_section: false,
        })
    }

    fn options(&self) -> &Options {
        &self.options
    }

    fn parser_options(&self) -> &ParserOptions<'a> {
        &self.parser_options
    }

    fn derive_output_path(
        &self,
        input: &Path,
        doc: DocumentRef<'_>,
    ) -> Result<Option<PathBuf>, Error> {
        let extension = Self::output_extension(doc);
        let manpage_path = input.with_extension(&extension);
        // Avoid overwriting the input file
        if manpage_path == input {
            return Err(Error::OutputPathSameAsInput(input.to_path_buf()));
        }
        Ok(Some(manpage_path))
    }

    fn write_to<W: Write>(
        &self,
        doc: DocumentRef<'_>,
        writer: W,
        source_file: Option<&Path>,
        _output_path: Option<&Path>,
        diagnostics: &mut Diagnostics<'_>,
    ) -> Result<(), Self::Error> {
        self.write_document(doc, writer, source_file, diagnostics)
    }

    fn supports_text_output(&self) -> bool {
        true
    }

    fn name(&self) -> &'static str {
        "manpage"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acdc_converters_core::Converter as _;

    #[test]
    fn constructor_applies_manpage_backend_profile() -> Result<(), Box<dyn std::error::Error>> {
        let converter = Converter::new(Options::default(), ParserOptions::builder())?;

        assert_eq!(
            converter
                .document_attributes()
                .get("backend")
                .and_then(|value| value.text()),
            Some("manpage")
        );
        assert_eq!(
            converter
                .document_attributes()
                .get("doctype")
                .and_then(|value| value.text()),
            Some("manpage")
        );
        assert_eq!(
            converter
                .document_attributes()
                .get("man-linkstyle")
                .and_then(|value| value.text()),
            Some("blue R < >")
        );
        assert!(
            converter
                .document_attributes()
                .contains_key("backend-manpage-doctype-manpage")
        );
        Ok(())
    }

    #[test]
    fn canonical_body_attributes_apply_in_source_order() -> Result<(), Box<dyn std::error::Error>> {
        let parsed = acdc_parser::parse(
            "= attr-order(1)\n:doctype: manpage\n:manname: attr-order\n:manpurpose: show attribute source order\n:imagesdir: images/header\n\n== Name\n\naudio::before.mp3[]\n\n:imagesdir: images/body\n\naudio::after.mp3[]\n",
            &ParserOptions::default(),
        )?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?;
        let source = converter.warning_source();
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);
        let mut output = Vec::new();

        converter.write_to(parsed.document(), &mut output, None, None, &mut diagnostics)?;

        let manpage = String::from_utf8(output)?;
        assert!(manpage.contains("images/header/before.mp3"));
        assert!(manpage.contains("images/body/after.mp3"));
        Ok(())
    }
}
