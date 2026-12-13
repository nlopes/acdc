//! Shared processing from configured backend and explicit registrations to output.
//!
//! Construct the backend first so its attributes govern preprocessing. A pipeline
//! with no active registrations calls the ordinary parser directly. Each active
//! parse creates fresh handlers, runs ordered tree processors, and finalizes once.
//! Returned parse results retain structured parser warnings and can be converted
//! repeatedly. Every conversion prepares fresh display content without modifying
//! the shared document. Backends own their per-conversion render state.
//!
//! With [`Pipeline::with_timings`] enabled, each parse result or error reports
//! its own stage and processor times. [`Pipeline::timings`] also includes later
//! inline expansions, renderer calls and docinfo hooks. Repeated conversions
//! of the same document contribute independently. Direct registrations use
//! their processor names or the label `direct` for backend hooks.
//!
//! # Lifecycle and ownership
//!
//! [`ExtensionCatalog`] describes build availability; only selected registrations
//! execute. Selection order determines package order, followed by registration
//! order within each package. Duplicate selections are ignored. Macro callbacks
//! run once at committed source boundaries; tree processors run once after parsing.
//! Each parse clones the registered prototypes or calls their factories.
//!
//! [`acdc_parser::extensions::Registry`] exposes working sessions for callers that need checked tree edits.
//! Borrowed queries end before editing; query again to observe repairs. Copied
//! selections stay snapshots. Document-local target handles survive insertions and
//! replacement, but removed handles never bind to another block. Normalization is
//! idempotent and never replays callbacks. Finishing consumes the working session,
//! rejects unresolved requests, and binds deferred displays to surviving targets.
//! Pipeline parse methods finish this session before returning a [`ParseResult`].
//!
//! A processor failure stops the sequence. Individual checked edits are atomic;
//! the sequence and external callback effects are not transactions. Parser warnings
//! stay on the parse result; conversion warnings stay in [`Diagnostics`] or
//! [`ConversionResult`]. The application decides how to present them.
//!
//! Selected inline macros run after tree edits, at document preparation for the
//! selected backend. Each processor starts on its first surviving call. Copied
//! title and catalog labels share that invocation's output. Attribute lookups and
//! substitution use application overrides, then the source-position attributes,
//! then backend defaults. Processor failures precede backend output. Returning
//! typed text leaves escaping to the backend.
//!
//! Each conversion resolves a fresh display overlay and uses fresh backend counters
//! and traversal state. Shared parsed storage is never mutated. Custom backends
//! must honor this same per-conversion state contract in [`Converter::write_to`].

use std::{
    io::{Read, Write},
    path::Path,
};

use acdc_parser::{Error, Options as ParserOptions, ParseResult, ast::DocumentRef};

use crate::{ConversionResult, Converter, Diagnostics};

mod extensions;
mod registrations;
mod timing;
pub use extensions::{ExtensionCatalog, ExtensionSelectionError};
pub use registrations::Extensions;
pub(crate) use timing::Recorder;
pub use timing::{CallbackTiming, ExtensionTiming, PipelineTimings};

// Applications build catalogs and selections once and share them across
// parallel conversions. Processors themselves stay per conversion.
const _: () = {
    const fn shared<T: Send + Sync>() {}
    shared::<ExtensionCatalog>();
    shared::<Extensions>();
    shared::<crate::render::BlockRenderer>();
    shared::<crate::docinfo::DocinfoHook>();
};

/// A configured backend and the registrations explicitly active for its documents.
#[derive(Debug)]
pub struct Pipeline<C> {
    converter: C,
    parser_override: Option<Box<ParserOptions>>,
    collect_timings: Option<bool>,
    extensions: Extensions,
}

impl<C> Pipeline<C> {
    /// Use the backend's parser configuration, including its extension registry.
    pub const fn new(converter: C) -> Self {
        Self {
            converter,
            parser_override: None,
            collect_timings: None,
            extensions: Extensions {
                packages: None,
                timings: None,
                parser: None,
                renderers: Vec::new(),
                docinfo: Vec::new(),
            },
        }
    }

    /// Read the backend configuration selected before parsing.
    #[must_use]
    pub const fn converter(&self) -> &C {
        &self.converter
    }
}

impl<'options, C: Converter<'options>> Pipeline<C> {
    /// Select the registrations for subsequent parses and conversions.
    /// A selected parser registry replaces the backend's registry. Renderer-only
    /// selections keep the backend's registry.
    #[must_use]
    pub fn with_extensions(mut self, registrations: impl Into<Extensions>) -> Self {
        self.extensions = registrations.into();
        self.configure();
        self
    }

    /// Collect parser stages and extension calls, including failures.
    /// Reconfiguring the pipeline starts fresh measurements. This setting
    /// does not enable the backend's own timing output.
    #[must_use]
    pub fn with_timings(mut self, enabled: bool) -> Self {
        self.collect_timings = Some(enabled);
        self.configure();
        self
    }

    /// Snapshot of all extension calls made through this pipeline so far.
    /// Individual parse attempts retain their own stage and processor times.
    #[must_use]
    pub fn timings(&self) -> Option<PipelineTimings> {
        self.extensions.snapshot()
    }

    fn configure(&mut self) {
        self.extensions.timings = None;
        if self.collect_timings == Some(true)
            && !cfg!(all(target_family = "wasm", target_os = "unknown"))
        {
            self.extensions.enable_timings();
        }
        self.converter.set_render_extensions(&self.extensions);
        let registry = self.extensions.parser_registry();
        self.parser_override = (registry.is_some() || self.collect_timings.is_some()).then(|| {
            let options = self.converter.parser_options();
            let mut builder = options.clone().into_builder();
            if let Some(registry) = registry {
                builder = builder.with_extension_registry(registry.clone());
            }
            if let Some(enabled) = self.collect_timings {
                builder = builder.with_timings(enabled);
            }
            Box::new(builder.build_with_document_attributes(options.document_attributes().clone()))
        });
    }

    fn record_parse(&self, result: Result<ParseResult, Error>) -> Result<ParseResult, Error> {
        let timings = match &result {
            Ok(parsed) => parsed.timings(),
            Err(error) => error.timings(),
        };
        if let Some(timings) = timings {
            self.extensions.record_processors(timings.processors());
        }
        result
    }

    /// Parse and structurally finalize a source string with fresh document-local handlers.
    ///
    /// # Errors
    /// Returns located input, processor, or finalization errors. Earlier external
    /// callback effects cannot be rolled back when a later stage fails.
    pub fn parse(&self, source: &str) -> Result<ParseResult, Error> {
        self.record_parse(acdc_parser::parse(source, self.parser_options()))
    }

    /// Parse and finalize a file, preserving its path, include policy, and diagnostics.
    ///
    /// # Errors
    /// Returns input, processor, or finalization errors.
    pub fn parse_file(&self, path: impl AsRef<Path>) -> Result<ParseResult, Error> {
        self.record_parse(acdc_parser::parse_file(path, self.parser_options()))
    }

    /// Parse and finalize reader input using the same stages as strings and files.
    ///
    /// # Errors
    /// Returns input, processor, or finalization errors.
    pub fn parse_from_reader(&self, reader: impl Read) -> Result<ParseResult, Error> {
        self.record_parse(acdc_parser::parse_from_reader(
            reader,
            self.parser_options(),
        ))
    }

    fn prepare<'doc>(
        &self,
        document: DocumentRef<'doc>,
        diagnostics: &mut Diagnostics<'_>,
    ) -> Result<acdc_parser::extensions::PreparedDocument<'doc>, Error> {
        self.extensions
            .prepare(&self.converter, document, diagnostics)
    }

    /// Resolve display content and write one conversion with structured diagnostics.
    /// The writer is flushed before this returns, so a buffered writer's final
    /// write error is reported instead of being lost when it's dropped.
    ///
    /// # Errors
    /// Returns display, conversion, or output errors.
    pub fn write_to(
        &self,
        document: DocumentRef<'_>,
        writer: impl Write,
        source_file: Option<&Path>,
        output_path: Option<&Path>,
        diagnostics: &mut Diagnostics<'_>,
    ) -> Result<(), C::Error> {
        self.write_to_with_extensions(
            document,
            writer,
            source_file,
            output_path,
            &self.extensions,
            diagnostics,
        )
    }

    /// Resolve displays and use the backend's configured output destination.
    /// Parser warnings remain on the parse result; conversion warnings remain in the return value.
    ///
    /// # Errors
    /// Returns display, conversion, or output errors.
    pub fn convert(
        &self,
        document: DocumentRef<'_>,
        source_file: Option<&Path>,
    ) -> Result<ConversionResult, C::Error> {
        self.convert_prepared(document, |doc| self.converter.convert(doc, source_file))
    }

    fn convert_prepared(
        &self,
        document: DocumentRef<'_>,
        convert: impl FnOnce(DocumentRef<'_>) -> Result<ConversionResult, C::Error>,
    ) -> Result<ConversionResult, C::Error> {
        let mut warnings = Vec::new();
        let prepared = self.prepare(
            document,
            &mut Diagnostics::new(&self.converter.warning_source(), &mut warnings),
        )?;
        let mut result = convert(prepared.document())?;
        if !warnings.is_empty() {
            warnings.append(&mut result.warnings);
            result.warnings = warnings;
        }
        Ok(result)
    }
}

impl<'options, C: Converter<'options>> Converter<'options> for Pipeline<C> {
    type Error = C::Error;

    fn document_attributes_defaults()
    -> &'static [(&'static str, acdc_parser::AttributeValue<'static>)] {
        C::document_attributes_defaults()
    }

    fn new(
        options: crate::Options,
        parser: acdc_parser::OptionsBuilder,
    ) -> Result<Self, Self::Error> {
        Ok(Self::new(C::new(options, parser)?))
    }

    fn options(&self) -> &crate::Options {
        self.converter.options()
    }
    fn parser_options(&self) -> &ParserOptions {
        self.parser_override
            .as_deref()
            .unwrap_or_else(|| self.converter.parser_options())
    }
    fn name(&self) -> &'static str {
        self.converter.name()
    }
    fn set_render_extensions(&mut self, extensions: &Extensions) {
        self.converter.set_render_extensions(extensions);
    }
    fn warning_source(&self) -> crate::WarningSource {
        self.converter.warning_source()
    }
    fn derive_output_path(
        &self,
        input: &Path,
        document: DocumentRef<'_>,
    ) -> Result<Option<std::path::PathBuf>, Self::Error> {
        self.converter.derive_output_path(input, document)
    }
    fn convert(
        &self,
        doc: DocumentRef<'_>,
        source: Option<&Path>,
    ) -> Result<ConversionResult, C::Error> {
        Self::convert(self, doc, source)
    }

    fn convert_to_file(
        &self,
        doc: DocumentRef<'_>,
        source: Option<&Path>,
        output: &Path,
    ) -> Result<ConversionResult, C::Error> {
        self.convert_prepared(doc, |doc| {
            self.converter.convert_to_file(doc, source, output)
        })
    }

    fn convert_to_stdout(
        &self,
        doc: DocumentRef<'_>,
        source: Option<&Path>,
    ) -> Result<ConversionResult, C::Error> {
        self.convert_prepared(doc, |doc| self.converter.convert_to_stdout(doc, source))
    }

    fn write_to_with_extensions<W: Write>(
        &self,
        document: DocumentRef<'_>,
        mut writer: W,
        source: Option<&Path>,
        output: Option<&Path>,
        extensions: &Extensions,
        diagnostics: &mut Diagnostics<'_>,
    ) -> Result<(), Self::Error> {
        self.converter.write_to_with_extensions(
            document,
            &mut writer,
            source,
            output,
            extensions,
            diagnostics,
        )?;
        Ok(writer.flush()?)
    }

    fn write_to<W: Write>(
        &self,
        document: DocumentRef<'_>,
        writer: W,
        source: Option<&Path>,
        output: Option<&Path>,
        diagnostics: &mut Diagnostics<'_>,
    ) -> Result<(), Self::Error> {
        Self::write_to(self, document, writer, source, output, diagnostics)
    }
}
