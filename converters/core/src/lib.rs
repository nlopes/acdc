//! Core traits and utilities for acdc document converters.
//!
//! This crate provides the shared infrastructure used by all acdc converters
//! (HTML, terminal, manpage, etc.):
//!
//! - [`Converter`] - trait that all converters implement
//! - [`visitor`] - document, block, and inline callbacks
//! - [`Options`] - configuration for conversion
//!
//! # Example
//!
//! ```ignore
//! use acdc_converters_core::{Options, Converter, Doctype};
//!
//! let options = Options::builder()
//!     .doctype(Doctype::Article)
//!     .embedded(true)
//!     .build();
//! ```
//!
//! # Shared utilities
//!
//! - [`code`] - Programming language detection for syntax highlighting
//! - [`icon`] - Icon rendering mode configuration
//! - [`InlineTextTransform`] - Plain-text extraction from inline nodes
//! - [`media`] - Media target resolution for URI-producing converters
//! - [`substitutions`] - Text substitution utilities for escape handling
//! - [`table`] - Table column width calculations
//! - [`toc`] - Table of contents configuration
//! - [`video`] - Video URL generation for `YouTube`, `Vimeo`, etc.
//! - [`visitor`] - Visitor pattern infrastructure for AST traversal
//! - [`xref`] - Automatic cross-reference display-text resolution

use std::{
    borrow::Cow,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
    time::Instant,
};

use acdc_parser::{
    AttributeValue, DocumentAttributeValue, DocumentAttributes, Error, Options as ParserOptions,
    OptionsBuilder as ParserOptionsBuilder, SafeMode,
    ast::{AuthorRef, DocumentRef},
};

mod backend;
/// Source code syntax highlighting and callouts support.
pub mod code;
mod color_scheme;
pub mod display;
pub mod docinfo;
mod doctype;
mod document_attributes;
pub mod icon;
pub mod index;
mod inline_text;
pub mod link;
pub mod list;
pub mod media;
pub mod pipeline;
pub mod postprocess;
pub mod registry;
pub mod render;
pub mod role;
pub mod section;
pub mod substitutions;
pub mod table;
#[cfg(test)]
mod test_support;
pub mod toc;
pub mod video;
pub mod visitor;
mod warning;
pub mod xref;

pub use backend::{BackendProfile, BackendTarget};
pub use color_scheme::ColorScheme;
pub use doctype::Doctype;
pub use document_attributes::TraversalContext;
pub use inline_text::InlineTextTransform;
pub use warning::{Diagnostics, Warning, WarningSource};

/// An author's full name: the first, middle, and last names that are present,
/// separated by single spaces. A single-name author has only a first name.
#[must_use]
pub fn author_name(author: AuthorRef<'_>) -> String {
    [
        Some(author.first_name()),
        author.middle_name(),
        Some(author.last_name()),
    ]
    .into_iter()
    .flatten()
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join(" ")
}

/// Return stored text, or empty text for presence.
/// Integer values return none.
#[must_use]
pub fn document_attribute_text<'a>(
    value: Option<&'a DocumentAttributeValue<'_>>,
) -> Option<&'a str> {
    let value = value?;
    value.as_str().or_else(|| value.is_presence().then_some(""))
}

/// Unicode text for a parsed character reference.
///
/// Known HTML names use the entity dictionary. Unknown names and invalid numeric
/// characters retain their reference spelling.
#[must_use]
pub fn character_reference_text(
    reference: acdc_parser::CharacterReferenceKind<'_>,
) -> Cow<'static, str> {
    match reference {
        acdc_parser::CharacterReferenceKind::Named(name) => {
            if let Ok(index) = html_escape::NAMED_ENTITIES
                .binary_search_by(|(candidate, _)| candidate.cmp(&name.as_bytes()))
                && let Some((_, text)) = html_escape::NAMED_ENTITIES.get(index)
            {
                return Cow::Borrowed(text);
            }
        }
        acdc_parser::CharacterReferenceKind::Numeric(value) => {
            if let Some(character) = char::from_u32(value)
                .filter(|ch| !matches!(ch, '\0'..='\u{8}' | '\u{b}' | '\u{e}'..='\u{1f}'))
            {
                return Cow::Owned(character.to_string());
            }
        }
        _ => {}
    }
    Cow::Owned(reference.to_string())
}

/// Decode HTML numeric character references (`&#NNN;` and `&#xHH;`) to Unicode characters.
///
/// Non-HTML converters (terminal, manpage) should call this on `Raw` content
/// so that character replacement attributes like `{apos}` (`&#39;`) render as
/// literal characters instead of HTML entities.
///
/// # Examples
///
/// ```
/// use acdc_converters_core::decode_numeric_char_refs;
///
/// assert_eq!(&*decode_numeric_char_refs("&#39;"), "\'");
/// assert_eq!(&*decode_numeric_char_refs("&#34;"), "\"");
/// assert_eq!(&*decode_numeric_char_refs("&#169;"), "\u{00A9}");
/// assert_eq!(&*decode_numeric_char_refs("&#x27;"), "\'");
/// assert_eq!(&*decode_numeric_char_refs("no refs"), "no refs");
/// ```
#[must_use]
pub fn decode_numeric_char_refs(text: &str) -> Cow<'_, str> {
    if !text.contains("&#") {
        return Cow::Borrowed(text);
    }

    let mut result = String::with_capacity(text.len());
    let mut rest = text;

    // Each iteration moves `rest` to a suffix of `after_amp`, so it always
    // shrinks.
    while let Some((before, after_amp)) = rest.split_once("&#") {
        result.push_str(before);

        if let Some((ref_body, after_ref)) = after_amp.split_once(';') {
            let decoded = if let Some(hex) = ref_body
                .strip_prefix('x')
                .or_else(|| ref_body.strip_prefix('X'))
            {
                u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
            } else {
                ref_body.parse::<u32>().ok().and_then(char::from_u32)
            };

            if let Some(ch) = decoded {
                result.push(ch);
                rest = after_ref;
            } else {
                result.push_str("&#");
                rest = after_amp;
            }
        } else {
            result.push_str("&#");
            rest = after_amp;
        }
    }

    result.push_str(rest);
    Cow::Owned(result)
}

/// Output destination for conversion.
///
/// This enum explicitly represents the three possible output modes:
/// - `Derived`: No explicit output specified, derive from input filename
/// - `Stdout`: Explicitly output to stdout (via `-o -`)
/// - `File`: Output to a specific file (via `-o path`)
#[derive(Debug, Clone, Default)]
pub enum OutputDestination {
    /// Derive output path from input file (default behavior).
    /// For HTML: `input.adoc` → `input.html`
    /// For manpage: `cmd.adoc` → `cmd.1`
    #[default]
    Derived,
    /// Write to stdout (equivalent to `-o -`).
    Stdout,
    /// Write to a specific file.
    File(PathBuf),
}

/// Result metadata for a completed conversion.
///
/// Not `Clone` / `Eq`: `Warning` carries a `SourceLocation` from `acdc-parser`
/// which is intentionally non-cloneable. If you need to inspect both warnings
/// and the output path, destructure with [`Self::into_parts`].
#[derive(Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct ConversionResult {
    output_path: Option<PathBuf>,
    warnings: Vec<Warning>,
}

impl ConversionResult {
    /// Conversion wrote to stdout or another non-file destination.
    #[must_use]
    pub fn stdout(warnings: Vec<Warning>) -> Self {
        Self {
            output_path: None,
            warnings,
        }
    }

    /// Conversion wrote to a file at `path`.
    #[must_use]
    pub fn file(path: PathBuf, warnings: Vec<Warning>) -> Self {
        Self {
            output_path: Some(path),
            warnings,
        }
    }

    /// Get the file path written by this conversion, if any.
    #[must_use]
    pub fn output_path(&self) -> Option<&Path> {
        self.output_path.as_deref()
    }

    /// Return the resolved `outdir` value for this conversion.
    ///
    /// This is conversion metadata. It is not a parser-visible document
    /// attribute and therefore cannot be referenced from source content.
    #[must_use]
    pub fn outdir(&self) -> Option<&Path> {
        self.output_path().and_then(Path::parent)
    }

    /// Borrow collected converter warnings.
    #[must_use]
    pub fn warnings(&self) -> &[Warning] {
        &self.warnings
    }

    /// Consume the result, returning `(output_path, warnings)`.
    #[must_use]
    pub fn into_parts(self) -> (Option<PathBuf>, Vec<Warning>) {
        (self.output_path, self.warnings)
    }

    /// Consume the result and return the file path written by this conversion, if any.
    #[must_use]
    pub fn into_output_path(self) -> Option<PathBuf> {
        self.output_path
    }
}

/// Converter options.
///
/// Safe mode defaults to [`SafeMode::Secure`]. The CLI sets its own defaults.
///
/// Use [`Options::builder()`] to construct an instance. This struct is marked
/// `#[non_exhaustive]` to allow adding new fields in future minor versions.
///
/// # Example
///
/// ```
/// use acdc_converters_core::{Options, Doctype, GeneratorMetadata};
///
/// let options = Options::builder()
///     .doctype(Doctype::Article)
///     .embedded(true)
///     .generator_metadata(GeneratorMetadata::new("my-converter", "1.0.0"))
///     .build();
/// ```
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct Options {
    generator_metadata: GeneratorMetadata,
    doctype: Doctype,
    safe_mode: SafeMode,
    timings: bool,
    embedded: bool,
    /// Output destination for conversion.
    output_destination: OutputDestination,
}

impl Options {
    /// Create a new builder with default values.
    #[must_use]
    pub fn builder() -> OptionsBuilder {
        OptionsBuilder::default()
    }

    /// Get the generator metadata.
    #[must_use]
    pub fn generator_metadata(&self) -> &GeneratorMetadata {
        &self.generator_metadata
    }

    /// Get the document type.
    #[must_use]
    pub fn doctype(&self) -> Doctype {
        self.doctype
    }

    /// Get the safe mode.
    #[must_use]
    pub fn safe_mode(&self) -> SafeMode {
        self.safe_mode
    }

    /// Get whether timing information should be output.
    #[must_use]
    pub fn timings(&self) -> bool {
        self.timings
    }

    /// Get whether to output an embeddable document.
    ///
    /// When true, converters should output content without document wrappers
    /// (e.g., no DOCTYPE, html, head, body tags for HTML).
    #[must_use]
    pub fn embedded(&self) -> bool {
        self.embedded
    }

    /// Get the output destination.
    ///
    /// See [`OutputDestination`] for the possible values.
    #[must_use]
    pub fn output_destination(&self) -> &OutputDestination {
        &self.output_destination
    }
}

/// Builder for [`Options`].
///
/// Use [`Options::builder()`] to create a new builder.
#[derive(Debug, Default, Clone)]
pub struct OptionsBuilder {
    generator_metadata: GeneratorMetadata,
    doctype: Doctype,
    safe_mode: SafeMode,
    timings: bool,
    embedded: bool,
    output_destination: OutputDestination,
}

impl OptionsBuilder {
    /// Set the generator metadata (name and version).
    #[must_use]
    pub fn generator_metadata(mut self, meta: GeneratorMetadata) -> Self {
        self.generator_metadata = meta;
        self
    }

    /// Set the document type (Article, Book, Manpage, Inline).
    #[must_use]
    pub fn doctype(mut self, doctype: Doctype) -> Self {
        self.doctype = doctype;
        self
    }

    /// Set the safe mode for processing.
    #[must_use]
    pub fn safe_mode(mut self, mode: SafeMode) -> Self {
        self.safe_mode = mode;
        self
    }

    /// Enable or disable timing output.
    #[must_use]
    pub fn timings(mut self, timings: bool) -> Self {
        self.timings = timings;
        self
    }

    /// Enable or disable embedded output mode.
    ///
    /// When true, converters should output content without document wrappers.
    #[must_use]
    pub fn embedded(mut self, embedded: bool) -> Self {
        self.embedded = embedded;
        self
    }

    /// Set the output destination.
    ///
    /// See [`OutputDestination`] for the possible values.
    /// If this is not called, converters will derive output path from input file.
    #[must_use]
    pub fn output_destination(mut self, destination: OutputDestination) -> Self {
        self.output_destination = destination;
        self
    }

    /// Build the [`Options`] instance.
    #[must_use]
    pub fn build(self) -> Options {
        Options {
            generator_metadata: self.generator_metadata,
            doctype: self.doctype,
            safe_mode: self.safe_mode,
            timings: self.timings,
            embedded: self.embedded,
            output_destination: self.output_destination,
        }
    }
}

/// Extension trait for formatting [`Duration`](std::time::Duration) in human-readable form.
pub trait PrettyDuration {
    /// Returns a human-readable string representation of the duration.
    ///
    /// - Automatically selects appropriate unit (ns, µs, ms, s)
    /// - Rounds to 2 decimal places
    /// - Strips trailing zeros
    fn format_human(&self) -> String;

    /// Returns a detailed timing string with specified precision.
    ///
    /// # Arguments
    /// * `precision` - Number of decimal places (0-9)
    fn format_human_with_precision(&self, precision: u8) -> String;
}

impl PrettyDuration for std::time::Duration {
    fn format_human(&self) -> String {
        let nanos = self.as_nanos();

        match nanos {
            0..=999 => format!("{nanos}ns"),
            1_000..=999_999 => format!("{:.2}µs", f64::from(self.subsec_nanos()) / 1_000.0),
            1_000_000..=999_999_999 => {
                format!("{:.2}ms", f64::from(self.subsec_nanos()) / 1_000_000.0)
            }
            _ => format!("{:.2}s", self.as_secs_f64()),
        }
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_string()
    }

    fn format_human_with_precision(&self, precision: u8) -> String {
        let precision = precision.min(9);
        let nanos = self.as_nanos();
        let precision = usize::from(precision);
        match nanos {
            0..=999 => format!("{nanos}ns"),
            1_000..=999_999 => format!("{:.1$}µs", nanos / 1_000, precision),
            1_000_000..=999_999_999 => {
                format!("{:.1$}ms", nanos / 1_000_000, precision)
            }
            _ => format!("{:.1$}s", self.as_secs_f64(), precision),
        }
    }
}

/// Generator metadata for tracking which tool produced the output.
///
/// This is embedded in generated output (e.g., HTML meta tags, man page comments)
/// for debugging and identification purposes.
#[derive(Debug, Default, Clone)]
#[non_exhaustive]
pub struct GeneratorMetadata {
    name: String,
    version: String,
}

impl GeneratorMetadata {
    /// Create new generator metadata.
    #[must_use]
    pub fn new<S: AsRef<str>>(name: S, version: S) -> Self {
        Self {
            name: name.as_ref().to_string(),
            version: version.as_ref().to_string(),
        }
    }

    /// Get the generator name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Get the generator version.
    #[must_use]
    pub fn version(&self) -> &str {
        &self.version
    }
}

impl std::fmt::Display for GeneratorMetadata {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} v{}", self.name, self.version)
    }
}

/// Trait for document converters (HTML, Terminal, Manpage, etc.)
///
/// ## Attribute layering
///
/// Document attributes follow a layered precedence system (lowest to highest priority):
///
/// 1. **Base `AsciiDoc` defaults** - from [`DocumentAttributes::default()`]
/// 2. **Converter-specific defaults** - from [`Converter::document_attributes_defaults()`] (e.g., `man-linkstyle` for manpage)
/// 3. **Document attributes** - `:name: value` in document header or body
/// 4. **Application overrides** - including CLI `-a name=value`
///
/// Intrinsic backend attributes are an exception to this precedence: converters
/// apply their [`BackendProfile`] when constructed, replacing conflicting values.
///
/// ## Attributes and parsing
///
/// Configure application attributes and defaults with the parser options builder,
/// then pass it to the converter constructor. Parse with the converter's
/// [`parser_options`](Converter::parser_options) so preprocessing sees the selected
/// backend and the same validated configuration as conversion.
pub trait Converter<'a>: Sized {
    /// The error type for this converter.
    ///
    /// Converts configuration and I/O errors for construction and output.
    type Error: std::error::Error + From<std::io::Error> + From<Error>;

    /// Returns converter-specific default attributes.
    ///
    /// Override this in converters that need backend-specific defaults.
    /// These defaults are merged into the attribute map in `new()`, but won't
    /// overwrite user-provided values (CLI or document attributes).
    ///
    /// # Examples
    ///
    /// - HTML: `stylesdir`, `toc-class`, `webfonts`
    /// - Manpage: `man-linkstyle`, `manname-title`
    /// - Terminal: (none - uses environment detection)
    #[must_use]
    fn document_attributes_defaults() -> &'static [(&'static str, AttributeValue<'static>)] {
        &[]
    }

    /// Create a converter from application-supplied attribute values.
    ///
    /// Stored attributes borrow with lifetime `'a`; each conversion accepts a
    /// `DocumentRef<'_>` of any lifetime, independent of `'a`.
    ///
    /// # Errors
    ///
    /// Returns an error if an attribute value is invalid.
    fn new(options: Options, parser_options: ParserOptionsBuilder<'a>)
    -> Result<Self, Self::Error>;

    /// Get a reference to the converter options.
    fn options(&self) -> &Options;

    /// Borrow the validated configuration to use when parsing input.
    #[must_use]
    fn parser_options(&self) -> &ParserOptions<'a>;

    /// Return the validated attributes used to configure parsing.
    #[must_use]
    fn document_attributes(&self) -> &DocumentAttributes<'a> {
        self.parser_options().document_attributes()
    }

    /// Derive output path from input path (e.g., "doc.adoc" → "doc.html").
    ///
    /// Returns `Ok(None)` if this converter doesn't support derived output paths
    /// (e.g., terminal converter always outputs to stdout by default).
    ///
    /// Returns `Err` if derivation fails (e.g., output path would overwrite input).
    ///
    /// # Arguments
    ///
    /// * `input` - The input file path
    /// * `doc` - The parsed document (for attributes like `manvolnum`)
    ///
    /// # Errors
    ///
    /// Returns an error if the derived output path is invalid (e.g., same as input).
    fn derive_output_path(
        &self,
        input: &Path,
        doc: DocumentRef<'_>,
    ) -> Result<Option<PathBuf>, Self::Error>;

    /// Convert the document and produce all output for one conversion.
    ///
    /// Writes the primary serialized form into `writer`. When `output_path` is
    /// `Some`, the conversion is bound to that file path: backends that produce
    /// companion artifacts on disk (for example HTML's stylesheet sidecar) use
    /// it as the anchor for their dest directory. When `output_path` is `None`,
    /// the conversion is going to stdout or an in-memory buffer and no
    /// file-adjacent side effects happen.
    ///
    /// # Arguments
    ///
    /// * `doc` - The parsed document.
    /// * `writer` - Where the primary output goes.
    /// * `source_file` - Optional source path (for metadata such as last-modified).
    /// * `output_path` - Optional destination path on disk for the primary output.
    /// * `diagnostics` - Per-conversion diagnostics handle (source tag + sink).
    ///
    /// # Errors
    ///
    /// Returns an error if conversion or writing fails.
    fn write_to<W: Write>(
        &self,
        doc: DocumentRef<'_>,
        writer: W,
        source_file: Option<&Path>,
        output_path: Option<&Path>,
        diagnostics: &mut Diagnostics<'_>,
    ) -> Result<(), Self::Error>;

    /// Whether this backend handles any selected hooks during its own traversal.
    /// The pipeline preserves backend-specific destination routing for other selections.
    fn uses_render_extensions(&self, _extensions: &pipeline::Extensions) -> bool {
        false
    }

    /// Write with explicitly selected native rendering extensions.
    /// Backends without rendering hooks retain their ordinary output.
    ///
    /// # Errors
    /// Returns processor, conversion, or output errors.
    fn write_to_with_extensions<W: std::io::Write>(
        &self,
        doc: DocumentRef<'_>,
        writer: W,
        source_file: Option<&Path>,
        output_path: Option<&Path>,
        _extensions: &pipeline::Extensions,
        diagnostics: &mut Diagnostics<'_>,
    ) -> Result<(), Self::Error> {
        self.write_to(doc, writer, source_file, output_path, diagnostics)
    }

    /// Returns the converter's display name (e.g. `"html"`, `"html5s"`,
    /// `"manpage"`, `"markdown"`, `"terminal"`).
    ///
    /// Used by the provided methods for logging and the "Generated X file"
    /// message. Implementations may return different names for different
    /// internal states (e.g. the html converter returns `"html5s"` when in
    /// semantic mode).
    #[must_use]
    fn name(&self) -> &'static str;

    /// Canonical family and active variant for output-hook selection.
    /// Converters with variants override this independently of their display name.
    #[must_use]
    fn hook_target(&self) -> BackendTarget<'_> {
        BackendTarget::family(self.name())
    }

    /// Whether completed output can be delivered to a selected UTF-8 text processor.
    /// The default keeps opaque and binary converters on their own output paths.
    fn supports_text_output(&self) -> bool {
        false
    }

    /// Tag used on warnings emitted by this converter.
    ///
    /// The default uses [`Self::name`] verbatim, which suits backends with a
    /// single output flavour (manpage, terminal). Backends with variants
    /// (html standard/semantic, markdown commonmark/gfm) override this to
    /// split the variant out into [`WarningSource::variant`].
    #[must_use]
    fn warning_source(&self) -> WarningSource {
        WarningSource::new(self.name())
    }

    /// Convert to stdout.
    ///
    /// # Errors
    ///
    /// Returns an error if conversion or writing fails.
    fn convert_to_stdout(
        &self,
        doc: DocumentRef<'_>,
        source_file: Option<&Path>,
    ) -> Result<ConversionResult, Self::Error> {
        let stdout = std::io::stdout();
        let source = self.warning_source();
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);
        let mut writer = BufWriter::new(stdout.lock());
        self.write_to(doc, &mut writer, source_file, None, &mut diagnostics)?;
        // Dropping the writer would discard a failed final write.
        writer.flush()?;
        Ok(ConversionResult::stdout(warnings))
    }

    /// Convert to a specific file path.
    ///
    /// Handles timing output and success messages automatically.
    ///
    /// # Errors
    ///
    /// Returns an error if file creation, conversion, or writing fails.
    fn convert_to_file(
        &self,
        doc: DocumentRef<'_>,
        source_file: Option<&Path>,
        output_path: &Path,
    ) -> Result<ConversionResult, Self::Error> {
        report_file_conversion(self, source_file, output_path, |diagnostics| {
            let mut writer = create_output(output_path)?;
            self.write_to(
                doc,
                &mut writer,
                source_file,
                Some(output_path),
                diagnostics,
            )?;
            // Dropping the writer would discard a failed final write.
            Ok(writer.flush()?)
        })
    }

    /// Main entry point: route based on [`OutputDestination`].
    ///
    /// This method handles all output routing logic:
    /// - `Stdout`: Write to stdout
    /// - `File(path)`: Write to specific file
    /// - `Derived`: Derive path from input or fall back to stdout
    ///
    /// # Errors
    ///
    /// Returns an error if conversion or writing fails.
    fn convert(
        &self,
        doc: DocumentRef<'_>,
        source_file: Option<&Path>,
    ) -> Result<ConversionResult, Self::Error> {
        match self.options().output_destination() {
            OutputDestination::Stdout => self.convert_to_stdout(doc, source_file),
            OutputDestination::File(path) => self.convert_to_file(doc, source_file, path),
            OutputDestination::Derived => {
                if let Some(input) = source_file
                    && let Some(output) = self.derive_output_path(input, doc)?
                {
                    return self.convert_to_file(doc, source_file, &output);
                }
                self.convert_to_stdout(doc, source_file)
            }
        }
    }
}

fn create_output(path: &Path) -> std::io::Result<std::io::BufWriter<std::fs::File>> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    Ok(std::io::BufWriter::new(std::fs::File::create(path)?))
}

fn report_file_conversion<'a, C: Converter<'a>>(
    converter: &C,
    source_file: Option<&Path>,
    output_path: &Path,
    write: impl FnOnce(&mut Diagnostics<'_>) -> Result<(), C::Error>,
) -> Result<ConversionResult, C::Error> {
    let start = converter.options().timings().then(Instant::now);

    if let Some(f) = source_file.filter(|_| converter.options().timings()) {
        println!("Input file: {}", f.display());
    }

    tracing::debug!(
        source = ?source_file,
        destination = ?output_path,
        "converting document to {}",
        converter.name()
    );

    let source = converter.warning_source();
    let mut warnings = Vec::new();
    write(&mut Diagnostics::new(&source, &mut warnings))?;

    if let Some(start) = start {
        let elapsed = start.elapsed();
        tracing::debug!(
            time = elapsed.format_human_with_precision(3),
            source = ?source_file,
            destination = ?output_path,
            "time to convert document"
        );
        println!("  Time to convert document: {}", elapsed.format_human());
    }

    println!(
        "Generated {} file: {}",
        converter.name(),
        output_path.display()
    );
    Ok(ConversionResult::file(output_path.to_path_buf(), warnings))
}

/// Walk the error source chain to find a parser error.
///
/// This utility function searches through the error chain looking for
/// an [`acdc_parser::Error`] instance, which allows the CLI to provide
/// rich error displays with source code context.
///
/// # How it works
///
/// Uses the standard [`Error::source()`](std::error::Error::source) chain walking pattern to traverse
/// the error hierarchy. At each level, attempts to downcast to
/// `acdc_parser::Error`. Returns the first match found, or None if no
/// parser error exists in the chain.
///
/// This approach leverages Rust's built-in error handling mechanisms and
/// works automatically with any error type that uses `#[error(transparent)]`
/// or implements `source()` correctly.
///
/// # Example
///
/// ```ignore
/// if let Some(parser_error) = find_parser_error(&converter_error) {
///     // Display rich error with source location
/// }
/// ```
pub fn find_parser_error<'e>(e: &'e (dyn std::error::Error + 'static)) -> Option<&'e Error> {
    // Try to downcast the error directly first
    if let Some(parser_error) = e.downcast_ref::<Error>() {
        return Some(parser_error);
    }

    // Walk the source chain
    let mut current = e.source();
    while let Some(err) = current {
        if let Some(parser_error) = err.downcast_ref::<Error>() {
            return Some(parser_error);
        }
        current = err.source();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversion_result_exposes_post_conversion_output_attributes() {
        let result = ConversionResult::file(PathBuf::from("build/book.html"), Vec::new());

        assert_eq!(result.output_path(), Some(Path::new("build/book.html")));
        assert_eq!(result.outdir(), Some(Path::new("build")));

        let stdout = ConversionResult::stdout(Vec::new());
        assert_eq!(stdout.output_path(), None);
        assert_eq!(stdout.outdir(), None);
    }

    #[cfg(target_os = "linux")]
    mod output_errors {
        use super::*;

        #[derive(Debug, thiserror::Error)]
        enum TestError {
            #[error(transparent)]
            Io(#[from] std::io::Error),
            #[error(transparent)]
            Parser(#[from] Error),
        }

        /// Writes a short line and leaves flushing to the caller, like the
        /// html, markdown and manpage converters.
        struct ShortOutput {
            options: Options,
            parser_options: ParserOptions<'static>,
        }

        impl Converter<'static> for ShortOutput {
            type Error = TestError;

            fn new(
                options: Options,
                parser_options: ParserOptionsBuilder<'static>,
            ) -> Result<Self, Self::Error> {
                Ok(Self {
                    options,
                    parser_options: parser_options.build()?,
                })
            }

            fn options(&self) -> &Options {
                &self.options
            }

            fn parser_options(&self) -> &ParserOptions<'static> {
                &self.parser_options
            }

            fn derive_output_path(
                &self,
                _input: &Path,
                _doc: DocumentRef<'_>,
            ) -> Result<Option<PathBuf>, Self::Error> {
                Ok(None)
            }

            fn write_to<W: Write>(
                &self,
                _doc: DocumentRef<'_>,
                mut writer: W,
                _source_file: Option<&Path>,
                _output_path: Option<&Path>,
                _diagnostics: &mut Diagnostics<'_>,
            ) -> Result<(), Self::Error> {
                writer.write_all(b"short output\n")?;
                Ok(())
            }

            fn name(&self) -> &'static str {
                "short"
            }
        }

        #[test]
        fn convert_to_file_reports_a_failed_final_write() -> Result<(), TestError> {
            let converter = ShortOutput::new(Options::default(), ParserOptions::builder())?;
            let parsed = acdc_parser::parse("text", &ParserOptions::default())?;

            // `/dev/full` accepts the open and fails every write with ENOSPC.
            let result = converter.convert_to_file(parsed.document(), None, Path::new("/dev/full"));

            assert!(
                matches!(result, Err(TestError::Io(ref error)) if error.raw_os_error() == Some(28)),
                "{result:?}"
            );
            Ok(())
        }
    }
}
