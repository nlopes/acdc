use std::{collections::HashMap, fmt, path::Path, sync::Arc};

use crate::{Error, Options, ParseResult};

use super::{
    BlockMacro, BlockStyle, DocumentEditor, ExtensionParseResult, InlineMacroProcessor,
    InlineMatcher, RawBlockContext, ReferenceNormalizer, Session, TreeProcessorRegistration,
    late_inline::Registration,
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
}

/// Builds a registry without modifying existing registry snapshots.
#[derive(Debug, Default)]
pub struct RegistryBuilder {
    styles: Vec<BlockStyle>,
    macros: Vec<BlockMacro>,
    names: HashMap<String, usize>,
    trees: Vec<TreeProcessorRegistration>,
    normalizers: Vec<ProcessorFactory<dyn ReferenceNormalizer>>,
    inlines: Vec<Registration>,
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
            self.check_name(descriptor.kind(), &descriptor.name)?;
        }
        for registration in &registry.0.inlines {
            self.check_name(ExtensionKind::InlineMacro, &registration.handler.name)?;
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
            ExtensionKind::InlineMacro => {
                self.inlines.iter().any(|entry| entry.handler.name == name)
            }
            ExtensionKind::ReferenceNormalizer => {
                self.normalizers.iter().any(|entry| entry.name == name)
            }
            ExtensionKind::TreeProcessor | ExtensionKind::DeferredProcessor => self
                .trees
                .iter()
                .any(|entry| entry.kind() == kind && entry.name == name),
        };
        if duplicate {
            return Err(RegistrationError::Duplicate {
                kind,
                name: name.to_owned(),
            });
        }
        Ok(())
    }

    /// Register a conversion-time inline macro and its instance factory.
    /// The parser retains matching calls in macro-enabled spans. Conversion
    /// creates the processor after tree edits, on its first surviving call.
    /// For overlapping custom delimiters, the first matching registration wins.
    ///
    /// ```
    /// use acdc_parser::extensions::{
    ///     InlineConversionContext, InlineInvocation, InlineMacroOutput, InlineMatcher, Registry,
    /// };
    ///
    /// let mut builder = Registry::builder();
    /// builder.register_inline_macro("step", InlineMatcher::Short, || {
    ///     |call: &InlineInvocation<'_>, ctx: &mut InlineConversionContext<'_>| {
    ///         let number = ctx.increment("steps");
    ///         Ok(InlineMacroOutput::Strong(format!("{number}. {}", call.body)))
    ///     }
    /// })?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    /// Rejects duplicate or invalid names and empty custom delimiters.
    pub fn register_inline_macro<P: InlineMacroProcessor + 'static>(
        &mut self,
        name: impl Into<String>,
        matcher: InlineMatcher,
        factory: impl Fn() -> P + Send + Sync + 'static,
    ) -> Result<&mut Self, RegistrationError> {
        let name = name.into();
        self.check_name(ExtensionKind::InlineMacro, &name)?;
        let prefix = match &matcher {
            InlineMatcher::Full | InlineMatcher::Short => format!("{name}:"),
            InlineMatcher::Delimited { open, close } => {
                if open.is_empty() || close.is_empty() {
                    return Err(RegistrationError::EmptyInlineDelimiter);
                }
                open.clone()
            }
        };
        self.inlines.push(Registration {
            matcher,
            prefix,
            handler: ProcessorFactory {
                name,
                factory: Arc::new(move || Box::new(factory())),
            },
        });
        Ok(self)
    }

    /// Register a style for the selected raw delimited block contexts.
    /// Each document gets a fresh processor. Style names are independent of macro names.
    ///
    /// # Errors
    /// Rejects invalid identifiers and duplicate style names.
    pub fn register_block_style(
        &mut self,
        style: BlockStyle,
    ) -> Result<&mut Self, RegistrationError> {
        self.check_name(ExtensionKind::BlockStyle, &style.handler.name)?;
        self.styles.push(style);
        Ok(self)
    }

    /// Rewrite cross-reference targets before the parser resolves them, for
    /// example relative to the file that holds each reference.
    ///
    /// Normalizers run in registration order once the whole document is parsed,
    /// and each document gets fresh instances. Each one receives a
    /// [`ReferenceContext`](super::ReferenceContext) with the current target and
    /// the authored reference's source location, inside includes too. Return
    /// `Ok(Some(target))` to rewrite the target or `Ok(None)` to keep it. Targets
    /// with a URI scheme or starting with `//` skip the remaining normalizers.
    /// [`with_force_local_file_xrefs()`](crate::OptionsBuilder::with_force_local_file_xrefs)
    /// applies after the last one. Display text stays as authored.
    ///
    /// Normalizers run before the reference catalog is built and before tree
    /// processors, and can't read the catalog. They can't decide whether a target
    /// such as `knuth84` resolves to a local anchor.
    ///
    /// ```
    /// use acdc_parser::{
    ///     Options,
    ///     ast::{BlockKind, BlockRef, InlineKind},
    ///     extensions::{ReferenceContext, Registry},
    /// };
    ///
    /// let mut builder = Registry::builder();
    /// builder.register_reference_normalizer("chapter-move", || {
    ///     |reference: &ReferenceContext<'_>| {
    ///         Ok(reference
    ///             .target()
    ///             .strip_prefix("old.adoc#")
    ///             .map(|id| format!("new.adoc#{id}")))
    ///     }
    /// })?;
    /// let parsed = builder
    ///     .build()
    ///     .parse("xref:old.adoc#intro[Introduction]", &Options::default())?
    ///     .finish()?;
    /// let Some(BlockKind::Paragraph(paragraph)) =
    ///     parsed.document().blocks().next().map(BlockRef::kind)
    /// else {
    ///     return Err("expected a paragraph".into());
    /// };
    /// let targets: Vec<_> = paragraph
    ///     .content()
    ///     .inlines()
    ///     .filter_map(|inline| {
    ///         let InlineKind::CrossReference(xref) = inline.kind() else {
    ///             return None;
    ///         };
    ///         Some(xref.target())
    ///     })
    ///     .collect();
    /// assert_eq!(targets, ["new.adoc#intro"]);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    /// Rejects invalid identifiers and duplicate normalizer names. A callback
    /// error stops parsing with [`crate::ErrorKind::Extension`] at the reference.
    pub fn register_reference_normalizer<N: ReferenceNormalizer + 'static>(
        &mut self,
        name: impl Into<String>,
        factory: impl Fn() -> N + Send + Sync + 'static,
    ) -> Result<&mut Self, RegistrationError> {
        let name = name.into();
        self.check_name(ExtensionKind::ReferenceNormalizer, &name)?;
        self.normalizers.push(ProcessorFactory {
            name,
            factory: Arc::new(move || Box::new(factory())),
        });
        Ok(self)
    }

    /// Read every document through the source-order reader, even when no
    /// registered processor can run. Parity tests use it to compare that reader
    /// with the ordinary parser. Not part of the supported API.
    #[doc(hidden)]
    pub fn always_read_in_source_order(&mut self) -> &mut Self {
        self.source_order_reader = true;
        self
    }

    /// Register a tree processor after the existing tree processors.
    ///
    /// General tree processor names are independent of macro names.
    /// Use [`TreeProcessorRegistration::for_macro`] for deferred requests.
    ///
    /// # Errors
    /// Rejects invalid or duplicate registrations. A macro must be registered
    /// before its deferred processor and can have only one such processor.
    pub fn register_tree_processor(
        &mut self,
        registration: TreeProcessorRegistration,
    ) -> Result<&mut Self, RegistrationError> {
        self.check_name(registration.kind(), &registration.name)?;
        if registration.handles_deferred && !self.names.contains_key(&registration.name) {
            return Err(RegistrationError::UnknownName(registration.name));
        }
        self.trees.push(registration);
        Ok(self)
    }

    /// Register a macro after the existing registrations.
    ///
    /// Names match `[A-Za-z][A-Za-z0-9_-]*`. Built-in macro names are reserved.
    ///
    /// # Errors
    /// Rejects invalid names, built-in names, and duplicate registrations.
    pub fn register(&mut self, descriptor: BlockMacro) -> Result<&mut Self, RegistrationError> {
        self.check_name(ExtensionKind::BlockMacro, &descriptor.name)?;
        self.names
            .insert(descriptor.name.clone(), self.macros.len());
        self.macros.push(descriptor);
        Ok(self)
    }

    /// Replace a macro explicitly, preserving its registration position and deferred processor.
    ///
    /// # Errors
    /// Rejects names that have not been registered.
    pub fn replace(&mut self, descriptor: BlockMacro) -> Result<&mut Self, RegistrationError> {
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
    trees: Vec<TreeProcessorRegistration>,
    normalizers: Vec<ProcessorFactory<dyn ReferenceNormalizer>>,
    inlines: Vec<Registration>,
    source_order_reader: bool,
}

/// A cheap-to-clone, immutable collection of extension factories.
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

    pub(crate) fn inline_macros(&self) -> &[Registration] {
        &self.0.inlines
    }

    pub(crate) fn named_inline(&self, name: &str) -> Option<usize> {
        self.inline_registration(name).and_then(|(index, entry)| {
            (!matches!(entry.matcher, InlineMatcher::Delimited { .. })).then_some(index)
        })
    }

    pub(crate) fn inline_registration(&self, name: &str) -> Option<(usize, &Registration)> {
        let index = *self.0.inline_names.get(name)?;
        Some((index, self.0.inlines.get(index)?))
    }

    pub(crate) fn custom_inlines(&self) -> impl Iterator<Item = (usize, &Registration)> {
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
    ) -> impl Iterator<Item = Box<dyn ReferenceNormalizer>> + '_ {
        self.0.normalizers.iter().map(|entry| (entry.factory)())
    }

    pub(crate) fn has_tree_processors(&self) -> bool {
        !self.0.trees.is_empty()
    }

    /// Parse with fresh processors and retain this document's deferred requests.
    ///
    /// Macro processors run once at committed block boundaries, before the
    /// reader advances to later conditionals and includes. Attribute changes
    /// follow normal document assignment policy. Reference normalizers run once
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
    pub fn parse(&self, input: &str, options: &Options<'_>) -> Result<ExtensionParseResult, Error> {
        self.parse_using(options, |options, session| {
            crate::parse_with_session(input, options, session)
        })
    }

    /// Parse a file with the same session contract as [`Self::parse`].
    ///
    /// # Errors
    /// Returns file, preprocessing, parsing, or processor errors.
    pub fn parse_file(
        &self,
        path: impl AsRef<Path>,
        options: &Options<'_>,
    ) -> Result<ExtensionParseResult, Error> {
        self.parse_using(options, |options, session| {
            crate::parse_file_with_session(path.as_ref(), options, session)
        })
    }

    /// Parse a reader with the same session and source-order contract as [`Self::parse`].
    /// Reader input keeps the ordinary reader attribute and include-origin policy.
    ///
    /// # Errors
    /// Returns input, preprocessing, parsing, or processor errors.
    pub fn parse_from_reader<R: std::io::Read>(
        &self,
        reader: R,
        options: &Options<'_>,
    ) -> Result<ExtensionParseResult, Error> {
        self.parse_using(options, |options, session| {
            crate::parse_reader_with_session(reader, options, session)
        })
    }

    fn parse_using(
        &self,
        options: &Options<'_>,
        parse: impl FnOnce(&Options<'_>, Option<&mut Session>) -> Result<ParseResult, Error>,
    ) -> Result<ExtensionParseResult, Error> {
        let mut session = self.session();
        let mut options = options.clone();
        // Retain title sources for queries even when nothing is registered, so
        // an empty registry still snapshots attributes at each title. The
        // ordinary recognizers and inactive source-reader path remain shared.
        options.extensions = Some(self.clone());
        let parsed = parse(
            &options,
            self.has_input_processors().then_some(&mut session),
        )?;
        let mut result = ExtensionParseResult::new(parsed, session, &options);
        if result.session.processed_blocks {
            result.repair_after_edit()?;
        }
        let mut processors = std::mem::take(&mut result.session.tree_processors);
        for (processor, registration) in processors.iter_mut().zip(&self.0.trees) {
            let owner = registration
                .handles_deferred
                .then_some(registration.name.as_str());
            processor
                .process(&mut DocumentEditor::new(&mut result, owner))
                .map_err(|source| Error::tree_processor(&registration.name, source))?;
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
            self.0.trees.iter().map(|entry| (entry.factory)()).collect(),
        )
    }
}
