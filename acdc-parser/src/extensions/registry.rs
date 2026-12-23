use std::{collections::HashMap, fmt, path::Path, sync::Arc};

use crate::{Error, Options, ParseResult};

use super::{
    BlockMacro, BlockMacroProcessor, BlockStyle, CompoundBlockProcessor, DocumentEditor,
    ExtensionParseResult, InlineMatcher, RawBlockContext, RawBlockProcessor, ReferenceNormalizer,
    Session, late_inline::InlineMacro, tree_processor::TreeRegistration,
};

pub(super) struct ProcessorFactory<P: ?Sized> {
    pub(super) name: String,
    pub(super) factory: Arc<dyn Fn() -> Box<P> + Send + Sync>,
}

impl<P: ?Sized> Clone for ProcessorFactory<P> {
    fn clone(&self) -> Self {
        Self {
            name: self.name.clone(),
            factory: Arc::clone(&self.factory),
        }
    }
}

impl<P: ?Sized> fmt::Debug for ProcessorFactory<P> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("ProcessorFactory").field(&self.name).finish()
    }
}

/// A namespace for extension names. A macro can have one deferred processor
/// in addition to a general tree processor with the same name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ExtensionKind {
    BlockMacro,
    BlockStyle,
    TreeProcessor,
    DeferredProcessor,
    InlineMacro,
    ReferenceNormalizer,
}

impl fmt::Display for ExtensionKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::BlockMacro => "block macro",
            Self::BlockStyle => "block style",
            Self::TreeProcessor => "tree processor",
            Self::DeferredProcessor => "deferred processor",
            Self::InlineMacro => "inline macro",
            Self::ReferenceNormalizer => "reference normalizer",
        })
    }
}

/// One registration for [`RegistryBuilder::register`].
///
/// Pass a processor or closure to a constructor. Its prototype is cloned per
/// document, or per conversion for inline macros. Use the corresponding
/// `_with_factory` constructor to build a processor that cannot be cloned
/// or shared between threads.
///
/// For additional syntax settings, pass a configured [`BlockMacro`] or
/// [`BlockStyle`] directly to the builder.
#[derive(Clone, Debug)]
pub struct Extension(pub(super) Registration);

#[derive(Clone, Debug)]
pub(super) enum Registration {
    BlockMacro(BlockMacro),
    BlockStyle(BlockStyle),
    TreeProcessor(TreeRegistration),
    InlineMacro(InlineMacro),
    ReferenceNormalizer(ProcessorFactory<dyn ReferenceNormalizer>),
}

impl From<BlockMacro> for Extension {
    fn from(descriptor: BlockMacro) -> Self {
        Self(Registration::BlockMacro(descriptor))
    }
}

impl From<BlockStyle> for Extension {
    fn from(descriptor: BlockStyle) -> Self {
        Self(Registration::BlockStyle(descriptor))
    }
}

impl Extension {
    /// Process a block macro with the default syntax. Use [`BlockMacro::new`]
    /// to configure its contexts, target, or attributes.
    pub fn block_macro(
        name: impl Into<String>,
        processor: impl BlockMacroProcessor + Clone + Send + Sync + 'static,
    ) -> Self {
        BlockMacro::new(name, processor).into()
    }

    /// As [`Self::block_macro`], with a factory called once per document.
    pub fn block_macro_with_factory<P: BlockMacroProcessor + 'static>(
        name: impl Into<String>,
        factory: impl Fn() -> P + Send + Sync + 'static,
    ) -> Self {
        BlockMacro::with_factory(name, factory).into()
    }

    /// Process a raw listing or literal. Use [`BlockStyle::raw`] to configure attributes.
    pub fn raw_block(
        name: impl Into<String>,
        contexts: impl IntoIterator<Item = RawBlockContext>,
        processor: impl RawBlockProcessor + Clone + Send + Sync + 'static,
    ) -> Self {
        BlockStyle::raw(name, contexts, processor).into()
    }

    /// As [`Self::raw_block`], with a factory called once per document.
    pub fn raw_block_with_factory<P: RawBlockProcessor + 'static>(
        name: impl Into<String>,
        contexts: impl IntoIterator<Item = RawBlockContext>,
        factory: impl Fn() -> P + Send + Sync + 'static,
    ) -> Self {
        BlockStyle::raw_with_factory(name, contexts, factory).into()
    }

    /// Let a style request child parsing. Use [`BlockStyle::compound`] to configure attributes.
    pub fn compound_block(
        name: impl Into<String>,
        contexts: impl IntoIterator<Item = RawBlockContext>,
        processor: impl CompoundBlockProcessor + Clone + Send + Sync + 'static,
    ) -> Self {
        BlockStyle::compound(name, contexts, processor).into()
    }

    /// As [`Self::compound_block`], with a factory called once per document.
    pub fn compound_block_with_factory<P: CompoundBlockProcessor + 'static>(
        name: impl Into<String>,
        contexts: impl IntoIterator<Item = RawBlockContext>,
        factory: impl Fn() -> P + Send + Sync + 'static,
    ) -> Self {
        BlockStyle::compound_with_factory(name, contexts, factory).into()
    }
}

/// A registration rejected before any document is parsed.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[non_exhaustive]
pub enum RegistrationError {
    #[error("invalid extension name: {0}")]
    InvalidName(String),
    #[error("block macro name is reserved: {0}")]
    ReservedName(String),
    #[error("{kind} is already registered: {name}")]
    Duplicate { kind: ExtensionKind, name: String },
    #[error("block macro is not registered: {0}")]
    UnknownName(String),
    #[error("inline macro delimiters must be nonempty")]
    EmptyInlineDelimiter,
    #[error("block style has no contexts: {0}")]
    EmptyStyleContexts(String),
}

/// Builds a registry without modifying existing registry snapshots.
#[derive(Debug, Default)]
pub struct RegistryBuilder {
    styles: Vec<BlockStyle>,
    macros: Vec<BlockMacro>,
    names: HashMap<String, usize>,
    trees: Vec<TreeRegistration>,
    normalizers: Vec<ProcessorFactory<dyn ReferenceNormalizer>>,
    inlines: Vec<InlineMacro>,
    source_order_reader: bool,
}

impl RegistryBuilder {
    /// Append another immutable registry in its registration order.
    ///
    /// # Errors
    /// Rejects duplicate registrations without changing this builder.
    pub fn extend(&mut self, registry: &Registry) -> Result<&mut Self, RegistrationError> {
        for style in &registry.0.styles {
            self.check_name(ExtensionKind::BlockStyle, &style.handler.name)?;
        }
        for descriptor in &registry.0.macros {
            self.check_name(ExtensionKind::BlockMacro, &descriptor.name)?;
        }
        for descriptor in &registry.0.trees {
            self.check_name(descriptor.kind(), &descriptor.handler.name)?;
        }
        for registration in &registry.0.inlines {
            self.check_name(ExtensionKind::InlineMacro, registration.name())?;
        }
        for entry in &registry.0.normalizers {
            self.check_name(ExtensionKind::ReferenceNormalizer, &entry.name)?;
        }
        self.inlines.extend_from_slice(&registry.0.inlines);
        self.normalizers.extend_from_slice(&registry.0.normalizers);
        self.source_order_reader |= registry.0.source_order_reader;
        self.styles.extend_from_slice(&registry.0.styles);
        let offset = self.macros.len();
        self.names.extend(
            registry
                .0
                .macros
                .iter()
                .enumerate()
                .map(|(index, entry)| (entry.name.clone(), offset + index)),
        );
        self.macros.extend(registry.0.macros.iter().cloned());
        self.trees.extend(registry.0.trees.iter().cloned());
        Ok(self)
    }

    fn check_name(&self, kind: ExtensionKind, name: &str) -> Result<(), RegistrationError> {
        validate_identifier(name)?;
        let duplicate = match kind {
            ExtensionKind::BlockMacro => {
                if matches!(
                    name,
                    "image"
                        | "audio"
                        | "video"
                        | "toc"
                        | "include"
                        | "ifdef"
                        | "ifndef"
                        | "ifeval"
                        | "endif"
                ) {
                    return Err(RegistrationError::ReservedName(name.to_owned()));
                }
                self.names.contains_key(name)
            }
            ExtensionKind::BlockStyle => self.styles.iter().any(|entry| entry.handler.name == name),
            ExtensionKind::InlineMacro => self.inlines.iter().any(|entry| entry.name() == name),
            ExtensionKind::ReferenceNormalizer => {
                self.normalizers.iter().any(|entry| entry.name == name)
            }
            ExtensionKind::TreeProcessor | ExtensionKind::DeferredProcessor => self
                .trees
                .iter()
                .any(|entry| entry.kind() == kind && entry.handler.name == name),
        };
        if duplicate {
            return Err(RegistrationError::Duplicate {
                kind,
                name: name.to_owned(),
            });
        }
        Ok(())
    }

    /// Read every document through the source-order reader, even when no
    /// registered processor can run. Parity tests use it to compare that reader
    /// with the ordinary parser. Not part of the supported API.
    #[doc(hidden)]
    pub fn always_read_in_source_order(&mut self) -> &mut Self {
        self.source_order_reader = true;
        self
    }

    /// Register an extension after the existing registrations.
    ///
    /// Names must match `[A-Za-z][A-Za-z0-9_-]*` and be unique within each [`ExtensionKind`].
    /// Register a block macro before its deferred processor. Registration and
    /// registry composition never clone a processor or run a factory.
    ///
    /// ```
    /// use acdc_parser::extensions::{
    ///     DocumentEditor, Extension, ReferenceContext, Registry,
    /// };
    ///
    /// let mut builder = Registry::builder();
    /// builder
    ///     .register(Extension::reference_normalizer("aliases", |reference: &ReferenceContext<'_>| {
    ///         Ok((reference.target() == "intro").then(|| "introduction".into()))
    ///     }))?
    ///     .register(Extension::tree_processor("check", |editor: &mut DocumentEditor<'_>| {
    ///         if editor.query().blocks().next().is_none() {
    ///             return Err("expected at least one block".into());
    ///         }
    ///         Ok(())
    ///     }))?;
    /// let options = acdc_parser::Options::builder().with_extension_registry(builder.build()).build()?;
    /// let _parsed = acdc_parser::parse("See <<intro>>.", &options)?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    /// Rejects invalid or duplicate names, built-in block macro names, unknown
    /// macros for deferred processors, empty inline delimiters, and block styles
    /// without contexts.
    pub fn register(
        &mut self,
        extension: impl Into<Extension>,
    ) -> Result<&mut Self, RegistrationError> {
        match extension.into().0 {
            Registration::BlockMacro(descriptor) => {
                self.check_name(ExtensionKind::BlockMacro, &descriptor.name)?;
                self.names
                    .insert(descriptor.name.clone(), self.macros.len());
                self.macros.push(descriptor);
            }
            Registration::BlockStyle(style) => {
                self.check_name(ExtensionKind::BlockStyle, &style.handler.name)?;
                if style.contexts.is_empty() {
                    return Err(RegistrationError::EmptyStyleContexts(style.handler.name));
                }
                self.styles.push(style);
            }
            Registration::TreeProcessor(registration) => {
                self.check_name(registration.kind(), &registration.handler.name)?;
                if registration.handles_deferred
                    && !self.names.contains_key(&registration.handler.name)
                {
                    return Err(RegistrationError::UnknownName(registration.handler.name));
                }
                self.trees.push(registration);
            }
            Registration::InlineMacro(inline) => {
                self.check_name(ExtensionKind::InlineMacro, inline.name())?;
                if let InlineMatcher::Delimited { open, close } = &inline.matcher
                    && (open.is_empty() || close.is_empty())
                {
                    return Err(RegistrationError::EmptyInlineDelimiter);
                }
                self.inlines.push(inline);
            }
            Registration::ReferenceNormalizer(normalizer) => {
                self.check_name(ExtensionKind::ReferenceNormalizer, &normalizer.name)?;
                self.normalizers.push(normalizer);
            }
        }
        Ok(self)
    }

    /// Replace a registered block macro by name, keeping its position and deferred processor.
    ///
    /// ```
    /// use acdc_parser::extensions::{
    ///     BlockMacro, BlockMacroOutput, MacroExecutionContext, MacroInvocation, MacroTarget, Registry,
    /// };
    ///
    /// let greet = |call: &MacroInvocation<'_>, _: &mut MacroExecutionContext| {
    ///     Ok(BlockMacroOutput::paragraph(format!("Hello, {}!", call.target)))
    /// };
    /// let mut builder = Registry::builder();
    /// builder.register(BlockMacro::new("greet", greet))?;
    /// builder.replace_block_macro(BlockMacro::new("greet", greet).with_target(MacroTarget::Required))?;
    /// let options = acdc_parser::Options::builder().with_extension_registry(builder.build()).build()?;
    /// assert!(acdc_parser::parse("greet::[]", &options).is_err());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    /// Returns [`RegistrationError::UnknownName`] if the block macro is not registered.
    pub fn replace_block_macro(
        &mut self,
        descriptor: BlockMacro,
    ) -> Result<&mut Self, RegistrationError> {
        let index = *self
            .names
            .get(&descriptor.name)
            .ok_or_else(|| RegistrationError::UnknownName(descriptor.name.clone()))?;
        if let Some(entry) = self.macros.get_mut(index) {
            *entry = descriptor;
        }
        Ok(self)
    }

    #[must_use]
    pub fn build(self) -> Registry {
        let mut inline_names = HashMap::new();
        let mut custom_inlines = Vec::new();
        for (index, entry) in self.inlines.iter().enumerate() {
            if matches!(entry.matcher, InlineMatcher::Delimited { .. }) {
                custom_inlines.push(index);
            }
            inline_names.insert(entry.name().to_owned(), index);
        }
        Registry(Arc::new(RegistryData {
            inline_names,
            custom_inlines,
            styles: self.styles,
            macros: self.macros,
            names: self.names,
            trees: self.trees,
            normalizers: self.normalizers,
            inlines: self.inlines,
            source_order_reader: self.source_order_reader,
        }))
    }
}

fn validate_identifier(name: &str) -> Result<(), RegistrationError> {
    let mut bytes = name.bytes();
    if !bytes.next().is_some_and(|byte| byte.is_ascii_alphabetic())
        || !bytes.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    {
        return Err(RegistrationError::InvalidName(name.to_owned()));
    }
    Ok(())
}

#[derive(Debug, Default)]
struct RegistryData {
    inline_names: HashMap<String, usize>,
    custom_inlines: Vec<usize>,
    styles: Vec<BlockStyle>,
    macros: Vec<BlockMacro>,
    names: HashMap<String, usize>,
    trees: Vec<TreeRegistration>,
    normalizers: Vec<ProcessorFactory<dyn ReferenceNormalizer>>,
    inlines: Vec<InlineMacro>,
    source_order_reader: bool,
}

/// A cheap-to-clone, immutable collection of extension descriptors.
#[derive(Clone, Debug, Default)]
pub struct Registry(Arc<RegistryData>);

impl Registry {
    #[must_use]
    pub fn builder() -> RegistryBuilder {
        RegistryBuilder::default()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        !self.has_input_processors()
            && self.0.trees.is_empty()
            && self.0.normalizers.is_empty()
            && self.0.inlines.is_empty()
    }

    /// Check a registration without constructing its processor. A block macro
    /// and its deferred processor can have the same name.
    #[must_use]
    pub fn contains(&self, kind: ExtensionKind, name: &str) -> bool {
        match kind {
            ExtensionKind::BlockMacro => self.0.names.contains_key(name),
            ExtensionKind::BlockStyle => {
                self.0.styles.iter().any(|entry| entry.handler.name == name)
            }
            ExtensionKind::InlineMacro => self.0.inlines.iter().any(|entry| entry.name() == name),
            ExtensionKind::ReferenceNormalizer => {
                self.0.normalizers.iter().any(|entry| entry.name == name)
            }
            ExtensionKind::TreeProcessor | ExtensionKind::DeferredProcessor => self
                .0
                .trees
                .iter()
                .any(|entry| entry.kind() == kind && entry.handler.name == name),
        }
    }

    pub(crate) fn inline_macros(&self) -> &[InlineMacro] {
        &self.0.inlines
    }

    pub(crate) fn named_inline(&self, name: &str) -> Option<usize> {
        self.inline_registration(name).and_then(|(index, entry)| {
            (!matches!(entry.matcher, InlineMatcher::Delimited { .. })).then_some(index)
        })
    }

    pub(crate) fn inline_registration(&self, name: &str) -> Option<(usize, &InlineMacro)> {
        let index = *self.0.inline_names.get(name)?;
        Some((index, self.0.inlines.get(index)?))
    }

    pub(crate) fn custom_inlines(&self) -> impl Iterator<Item = (usize, &InlineMacro)> {
        self.0
            .custom_inlines
            .iter()
            .filter_map(|&i| self.0.inlines.get(i).map(|r| (i, r)))
    }

    fn has_input_processors(&self) -> bool {
        self.0.source_order_reader || !(self.0.styles.is_empty() && self.0.macros.is_empty())
    }

    pub(crate) fn reference_normalizers(
        &self,
    ) -> impl Iterator<Item = (&str, Box<dyn ReferenceNormalizer>)> + '_ {
        self.0
            .normalizers
            .iter()
            .map(|entry| (entry.name.as_str(), (entry.factory)()))
    }

    pub(crate) fn has_tree_processors(&self) -> bool {
        !self.0.trees.is_empty()
    }

    /// Parse with fresh processors and retain this document's deferred requests.
    ///
    /// This registry takes precedence over any registry in the options.
    /// Timings stop when the session is returned, before manual edits or [`ExtensionParseResult::finish`].
    /// Macro processors run once at committed block boundaries. Attribute changes
    /// follow normal document assignment policy. They can affect later directives
    /// in Asciidoctor mode. Draft finishes preprocessing before the first callback.
    /// Reference normalizers run once
    /// the document is parsed. Tree processors then run once in registration
    /// order, with catalog repair after each edit. Effects from completed
    /// callbacks are not rolled back if a later block fails.
    ///
    /// An empty registry runs no processors and reads the source with the
    /// ordinary recognizers. It still records each heading and block title's
    /// raw source and the attributes in effect there, for
    /// [`BlockView::title_source`](super::BlockView::title_source). Use
    /// [`crate::parse`] when you need neither queries nor title sources.
    ///
    /// # Errors
    /// Returns preprocessing, parsing, or processor errors with source locations.
    pub fn start_session(
        &self,
        input: &str,
        options: &Options,
    ) -> Result<ExtensionParseResult, Error> {
        self.parse_using(options, |options, session, timer| {
            crate::parse_source(
                input,
                options,
                crate::document_attribute::InputKind::String,
                session,
                None,
                timer,
            )
        })
    }

    /// Parse a file with the same session contract as [`Self::start_session`].
    ///
    /// # Errors
    /// Returns file, preprocessing, parsing, or processor errors.
    pub fn start_file_session(
        &self,
        path: impl AsRef<Path>,
        options: &Options,
    ) -> Result<ExtensionParseResult, Error> {
        self.parse_using(options, |options, session, timer| {
            crate::parse_file_with_session(path.as_ref(), options, session, timer)
        })
    }

    /// Parse a reader with the same session and source-order contract as [`Self::start_session`].
    /// Reader input keeps the ordinary reader attribute and include-origin policy.
    ///
    /// # Errors
    /// Returns input, preprocessing, parsing, or processor errors.
    pub fn start_reader_session<R: std::io::Read>(
        &self,
        reader: R,
        options: &Options,
    ) -> Result<ExtensionParseResult, Error> {
        self.parse_using(options, |options, session, timer| {
            crate::parse_reader_with_session(reader, options, session, timer)
        })
    }

    fn parse_using(
        &self,
        options: &Options,
        parse: impl FnOnce(
            &Options,
            Option<&mut Session>,
            &mut crate::Timer,
        ) -> Result<ParseResult, Error>,
    ) -> Result<ExtensionParseResult, Error> {
        let mut timer = crate::Timer::new(options.timings(), !self.is_empty());
        let mut options = options.clone();
        options.extensions = Some(self.clone());
        let result = self.run_session(&options, &mut timer, |session, timer| {
            parse(&options, session, timer)
        });
        timer.finish(result, |session, timings| {
            session.parsed.set_timings(timings);
        })
    }

    pub(crate) fn run_session(
        &self,
        options: &Options,
        timer: &mut crate::Timer,
        parse: impl FnOnce(Option<&mut Session>, &mut crate::Timer) -> Result<ParseResult, Error>,
    ) -> Result<ExtensionParseResult, Error> {
        let mut session = self.session();
        let parsed = parse(self.has_input_processors().then_some(&mut session), timer)?;
        let mut result = ExtensionParseResult::new(parsed, session, options);
        if result.session.processed_blocks {
            result.repair_after_edit()?;
        }
        let mut processors = std::mem::take(&mut result.session.tree_processors);
        for (processor, registration) in processors.iter_mut().zip(&self.0.trees) {
            let owner = registration
                .handles_deferred
                .then_some(registration.handler.name.as_str());
            timer
                .processors
                .measure(registration.kind(), &registration.handler.name, || {
                    processor.process(&mut DocumentEditor::new(&mut result, owner))
                })
                .map_err(|source| Error::tree_processor(&registration.handler.name, source))?;
        }
        result.session.tree_processors = processors;
        Ok(result)
    }

    pub(crate) fn find(&self, name: &str) -> Option<(usize, &BlockMacro)> {
        let index = *self.0.names.get(name)?;
        self.0
            .macros
            .get(index)
            .map(|descriptor| (index, descriptor))
    }

    pub(crate) fn raw_style(
        &self,
        name: &str,
        context: RawBlockContext,
    ) -> Option<(usize, &BlockStyle)> {
        self.0
            .styles
            .iter()
            .enumerate()
            .find(|(_, style)| style.handler.name == name && style.contexts.contains(&context))
    }

    /// A conservative dispatch filter, not a syntax recognizer. Includes can
    /// introduce registered names that are absent from the entry source.
    pub(crate) fn may_execute(&self, source: &str) -> bool {
        self.0.source_order_reader
            || (!self.0.styles.is_empty()
                && (source.contains("----") || source.contains("....") || source.contains("```")))
            || source.match_indices("::").any(|(end, _)| {
                let name = source[..end]
                    .rsplit(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-')
                    .next()
                    .unwrap_or_default();
                name == "include" || self.0.names.contains_key(name)
            })
    }

    pub(crate) fn session(&self) -> Session {
        Session::new(
            self.0
                .macros
                .iter()
                .map(|entry| (entry.factory)())
                .collect(),
            self.0
                .styles
                .iter()
                .map(|entry| (entry.handler.factory)())
                .collect(),
            self.0
                .trees
                .iter()
                .map(|entry| (entry.handler.factory)())
                .collect(),
        )
    }
}
