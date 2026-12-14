use std::{
    borrow::Cow,
    fmt,
    path::{Path, PathBuf},
    str::FromStr,
};

use serde::{Deserialize, Serialize};

pub use crate::safe_mode::SafeMode;

use crate::{
    AttributeValue, DocumentAttributes, IncludeLoader, OptionsError,
    document_attribute::{InputKind, initialize_configuration, initialize_intrinsics},
    model::RawAttributes,
};

const DEFAULT_MAX_TOTAL_INCLUDE_BYTES: usize = 64 * 1024 * 1024;

/// Maximum recursive grammar depth for one parse. Larger limits require more
/// stack space on the calling thread. If that stack runs out before a limit is
/// reached, the process can abort. Document attributes cannot change these limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NestingLimits {
    /// Maximum inline grammar depth. At the limit, the remaining content is text.
    /// Zero skips inline grammar even at the top level.
    pub inline: usize,
    /// Maximum block depth, counting a top-level block as one. A deeper block is an error.
    /// Zero rejects the first body block.
    pub block: usize,
}

impl Default for NestingLimits {
    fn default() -> Self {
        Self {
            inline: 8,
            block: 12,
        }
    }
}

/// Selects the supported Asciidoctor or draft language rules for one parse.
///
/// Both modes use the same AST. Reviewed differences cover named block titles,
/// attribute lists and shorthand, anchor escapes, repeated roles and options,
/// ordinary inline attribute ordering, legacy underlined headings, and empty
/// lines before the document title.
/// Neither mode promises complete conformance. The choice does not change safe
/// mode or output format.
/// Explicit block `subs=` controls are shared; Draft supports them as an acdc extension.
/// String parsing, display, and Serde use `asciidoctor` and `draft`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum CompatibilityMode {
    /// Aim for maximum compatibility with Asciidoctor, with documented exceptions
    /// for bug fixes and deliberate improvements to the user experience.
    #[default]
    Asciidoctor,
    /// Resolve attribute references before ordinary inline syntax and apply
    /// other supported draft rules while retaining shared acdc behavior.
    Draft,
}

impl fmt::Display for CompatibilityMode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Asciidoctor => "asciidoctor",
            Self::Draft => "draft",
        })
    }
}

impl FromStr for CompatibilityMode {
    type Err = crate::ParseEnumError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "asciidoctor" => Ok(Self::Asciidoctor),
            "draft" => Ok(Self::Draft),
            _ => Err(Self::Err::new(format!(
                "invalid compatibility mode: '{value}', expected asciidoctor or draft"
            ))),
        }
    }
}

impl CompatibilityMode {
    pub(crate) fn legacy_controls_enabled(self, attributes: &DocumentAttributes<'_>) -> bool {
        self == Self::Asciidoctor && attributes.contains_key("compat-mode")
    }

    pub(crate) fn ui_macros_enabled(self, attributes: &DocumentAttributes<'_>) -> bool {
        self == Self::Draft || attributes.contains_key("experimental")
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum FileXrefMode {
    #[default]
    SourceAware,
    ForceLocal,
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) enum DocumentStorage {
    Standard,
    #[default]
    Compact,
}

/// Owned parser configuration. Reuse it across inputs or call [`Self::into_builder`]
/// to change individual settings.
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct Options {
    pub(crate) extensions: Option<crate::extensions::Registry>,
    pub(crate) compatibility_mode: CompatibilityMode,
    pub(crate) safe_mode: SafeMode,
    pub(crate) document_attributes: DocumentAttributes<'static>,
    pub(crate) include_loader: IncludeLoader,
    pub(crate) max_total_include_bytes: Option<usize>,
    pub(crate) nesting_limits: NestingLimits,
    pub(crate) base_dir: Option<PathBuf>,
    pub(crate) strict: bool,
    pub(crate) timings: bool,
    pub(crate) storage: DocumentStorage,
    pub(crate) unknown_block_macro_warnings: bool,
    pub(crate) file_xref_mode: FileXrefMode,
}

impl Options {
    /// Create a new `OptionsBuilder` for fluent configuration.
    ///
    /// # Example
    ///
    /// ```
    /// use acdc_parser::{Options, SafeMode};
    ///
    /// let options = Options::builder()
    ///     .with_safe_mode(SafeMode::Safe)
    ///     .with_attribute("toc", "left")
    ///     .build()?;
    /// # Ok::<(), acdc_parser::Error>(())
    /// ```
    #[must_use]
    pub fn builder() -> OptionsBuilder {
        OptionsBuilder::default()
    }

    /// Create a new `Options` with default settings.
    ///
    /// Equivalent to `Options::default()`.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Create options from application-supplied attributes.
    ///
    /// # Errors
    ///
    /// Returns [`OptionsError::InvalidAttribute`] for an invalid attribute value.
    pub fn from_attributes<'a, N, V>(
        attributes: impl IntoIterator<Item = (N, V)>,
    ) -> Result<Self, OptionsError>
    where
        N: Into<Cow<'a, str>>,
        V: Into<AttributeValue<'a>>,
    {
        Self::builder().with_attributes(attributes).build()
    }

    /// Defaults to [`CompatibilityMode::Asciidoctor`]. Independent of ASG export.
    #[must_use]
    pub const fn compatibility_mode(&self) -> CompatibilityMode {
        self.compatibility_mode
    }

    /// Defaults to [`SafeMode::Secure`], which prevents include reads.
    #[must_use]
    pub const fn safe_mode(&self) -> SafeMode {
        self.safe_mode
    }

    /// Selects how the parser loads include sources.
    ///
    /// Defaults to [`IncludeLoader::System`], subject to `safe_mode`. Set
    /// [`IncludeLoader::Disabled`] to preserve directives in modes below Secure.
    #[must_use]
    pub const fn include_loader(&self) -> &IncludeLoader {
        &self.include_loader
    }

    /// Limits on inline and block nesting.
    #[must_use]
    pub const fn nesting_limits(&self) -> NestingLimits {
        self.nesting_limits
    }

    /// Directory used to resolve relative includes from the entry input.
    ///
    /// Only consulted when include loading is enabled. String and reader input
    /// default to the current working directory. File input normally uses the
    /// entry file's parent, unless this value overrides it. In Safe and Server
    /// modes this directory is also the local-include boundary.
    #[must_use]
    pub fn base_dir(&self) -> Option<&Path> {
        self.base_dir.as_deref()
    }

    /// Reject a manpage title that does not use the `name(volume)` form.
    ///
    /// This does not promote all warnings to errors. Use
    /// [`crate::ParseResult::source_recovery`] to detect recovered content.
    #[must_use]
    pub const fn strict(&self) -> bool {
        self.strict
    }

    /// Warn about paragraphs that start with a block macro line whose name
    /// acdc doesn't know. Disabled by default.
    ///
    /// See [`OptionsBuilder::with_unknown_block_macro_warnings`].
    #[must_use]
    pub const fn unknown_block_macro_warnings(&self) -> bool {
        self.unknown_block_macro_warnings
    }

    /// Whether document parsing requests compact, read-only storage. Defaults to `true`.
    #[must_use]
    pub const fn compact_document(&self) -> bool {
        matches!(self.storage, DocumentStorage::Compact)
    }

    /// Whether this configuration requests elapsed times for each parse.
    #[must_use]
    pub const fn timings(&self) -> bool {
        self.timings
    }

    /// The registry used for each new parse session.
    #[must_use]
    pub const fn extension_registry(&self) -> Option<&crate::extensions::Registry> {
        self.extensions.as_ref()
    }

    /// Return the validated attributes configured for parsing.
    #[must_use]
    pub const fn document_attributes(&self) -> &DocumentAttributes<'static> {
        &self.document_attributes
    }

    /// Maximum selected include text per parse, in bytes. Defaults to 64 MiB.
    ///
    /// See [`OptionsBuilder::with_max_total_include_bytes`] for what counts.
    #[must_use]
    pub fn max_total_include_bytes(&self) -> usize {
        self.max_total_include_bytes
            .unwrap_or(DEFAULT_MAX_TOTAL_INCLUDE_BYTES)
    }

    /// Whether file cross references always target the current document.
    #[must_use]
    pub const fn force_local_file_xrefs(&self) -> bool {
        matches!(self.file_xref_mode, FileXrefMode::ForceLocal)
    }

    /// Consume the options and return their validated attribute collection.
    #[must_use]
    pub fn into_document_attributes(self) -> DocumentAttributes<'static> {
        self.document_attributes
    }

    /// Reopen configuration while preserving application overrides and defaults.
    #[must_use]
    pub fn into_builder(mut self) -> OptionsBuilder {
        let (attributes, defaults) =
            std::mem::take(&mut self.document_attributes).into_configuration();
        OptionsBuilder {
            options: self,
            attributes,
            defaults,
        }
    }

    pub(crate) fn prepare_for_parse(mut self, input_kind: InputKind<'_>) -> Self {
        // Asciidoctor lowercases caller attribute names and the names that
        // references and conditional directives look up.
        self.document_attributes
            .apply_name_rules(self.compatibility_mode);
        initialize_intrinsics(&mut self.document_attributes, self.safe_mode, input_kind);
        self.document_attributes
            .prepare_attribute_limit(self.safe_mode);
        self
    }
}

/// Builder for `Options` that provides an API for configuration.
///
/// Create an `OptionsBuilder` using `Options::builder()`.
///
/// # Example
///
/// ```
/// use acdc_parser::{Options, SafeMode};
///
/// let options = Options::builder()
///     .with_safe_mode(SafeMode::Safe)
///     .with_attribute("toc", "left")
///     .with_attribute("sectnums", true)
///     .build()?;
/// # Ok::<(), acdc_parser::Error>(())
/// ```
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct OptionsBuilder {
    options: Options,
    attributes: RawAttributes<'static>,
    defaults: RawAttributes<'static>,
}

fn owned_attribute<'a>(
    (name, value): (impl Into<Cow<'a, str>>, impl Into<AttributeValue<'a>>),
) -> (Cow<'static, str>, AttributeValue<'static>) {
    (
        Cow::Owned(name.into().into_owned()),
        value.into().into_static(),
    )
}

impl OptionsBuilder {
    /// Collect [`crate::ParseTimings`] on each document or inline parse, including failures.
    /// Disabled by default. Bare WebAssembly has no system clock and returns no timings.
    ///
    /// ```
    /// use acdc_parser::{Options, parse};
    ///
    /// let options = Options::builder().with_timings(true).build()?;
    /// let parsed = parse("Hello, *world*.", &options)?;
    /// if let Some(timings) = parsed.timings() {
    ///     println!("{} ns", timings.total.as_nanos());
    /// }
    /// # Ok::<(), acdc_parser::Error>(())
    /// ```
    #[must_use]
    pub fn with_timings(mut self, enabled: bool) -> Self {
        self.options.timings = enabled;
        self
    }

    /// Build compact storage while parsing a document. Enabled by default.
    ///
    /// The parser stores ordinary text, formatting and simple list items as
    /// it reads them, including text from included files. Small documents and
    /// complex blocks can keep their original storage. Extension sessions
    /// remain editable until they finish. Set this to `false` to use the
    /// previous storage throughout. Standalone inline parsing is unchanged.
    ///
    /// ```
    /// use acdc_parser::{Options, parse};
    ///
    /// let options = Options::builder().with_compact_document(false).build()?;
    /// let result = parse("One.\n\nTwo.", &options)?;
    /// assert_eq!(result.document().blocks().count(), 2);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn with_compact_document(mut self, enabled: bool) -> Self {
        self.options.storage = if enabled {
            DocumentStorage::Compact
        } else {
            DocumentStorage::Standard
        };
        self
    }

    /// Run the registered extensions on each parse. Pass `None` to clear the registry.
    #[must_use]
    pub fn with_extension_registry(
        mut self,
        registry: impl Into<Option<crate::extensions::Registry>>,
    ) -> Self {
        self.options.extensions = registry.into();
        self
    }

    /// Select the language rules for this parse. Defaults to Asciidoctor.
    #[must_use]
    pub fn with_compatibility_mode(mut self, mode: CompatibilityMode) -> Self {
        self.options.compatibility_mode = mode;
        self
    }

    /// Set the safe mode for parsing.
    ///
    /// # Example
    ///
    /// ```
    /// use acdc_parser::{Options, SafeMode};
    ///
    /// let options = Options::builder()
    ///     .with_safe_mode(SafeMode::Safe)
    ///     .build()?;
    /// # Ok::<(), acdc_parser::Error>(())
    /// ```
    #[must_use]
    pub fn with_safe_mode(mut self, safe_mode: SafeMode) -> Self {
        self.options.safe_mode = safe_mode;
        self
    }

    /// Select how the parser loads include sources.
    ///
    /// Defaults to [`IncludeLoader::System`]. The default Secure mode prevents
    /// include reads even when a provider is supplied. Use [`IncludeLoader::Disabled`]
    /// to disable loading in lower modes, or [`IncludeLoader::custom`] to supply
    /// sources from an editor overlay, virtual filesystem, or custom transport.
    ///
    /// # Example
    ///
    /// ```
    /// use acdc_parser::{IncludeLoader, Options, SafeMode};
    ///
    /// let options = Options::builder()
    ///     .with_safe_mode(SafeMode::Safe)
    ///     .with_include_loader(IncludeLoader::System)
    ///     .build()?;
    /// # Ok::<(), acdc_parser::Error>(())
    /// ```
    #[must_use]
    pub fn with_include_loader(mut self, include_loader: IncludeLoader) -> Self {
        self.options.include_loader = include_loader;
        self
    }

    /// Set the inline nesting limit. The default is eight levels.
    #[must_use]
    pub fn with_max_inline_depth(mut self, levels: usize) -> Self {
        self.options.nesting_limits.inline = levels;
        self
    }

    /// Set the block nesting limit. The default is twelve levels.
    #[must_use]
    pub fn with_max_block_depth(mut self, levels: usize) -> Self {
        self.options.nesting_limits.block = levels;
        self
    }

    /// Set the maximum inline and block nesting depths for this parse.
    /// Defaults to eight inline levels and twelve block levels.
    ///
    /// ```
    /// use acdc_parser::{NestingLimits, Options};
    ///
    /// let limits = NestingLimits { inline: 6, block: 10 };
    /// let options = Options::builder().with_nesting_limits(limits).build()?;
    /// assert_eq!(options.nesting_limits(), limits);
    /// # Ok::<(), acdc_parser::Error>(())
    /// ```
    #[must_use]
    pub fn with_nesting_limits(mut self, limits: NestingLimits) -> Self {
        self.options.nesting_limits = limits;
        self
    }

    /// Set the total selected include text allowed per parse, in bytes.
    ///
    /// Defaults to 64 MiB. Each selection counts after `indent=`, plus one byte
    /// for a separating newline if the text is not empty. This count precedes
    /// nested processing and removal of comments and inactive conditionals.
    /// Nested and repeated includes share the limit. The entry text does not count.
    ///
    /// Zero permits only empty selections. Document attributes cannot change this
    /// limit. The 10 MiB per-include limit and safe-mode permissions still apply.
    ///
    /// # Example
    ///
    /// ```
    /// use acdc_parser::{Options, SafeMode};
    ///
    /// let options = Options::builder()
    ///     .with_safe_mode(SafeMode::Safe)
    ///     .with_max_total_include_bytes(256 * 1024 * 1024)
    ///     .build()?;
    /// # Ok::<(), acdc_parser::Error>(())
    /// ```
    #[must_use]
    pub fn with_max_total_include_bytes(mut self, bytes: usize) -> Self {
        self.options.max_total_include_bytes = Some(bytes);
        self
    }

    /// Set the directory used to resolve relative includes from the entry input.
    ///
    /// Only takes effect when include loading is enabled.
    /// For file input this overrides the entry file's parent directory.
    /// For string or reader input it overrides the current working directory.
    /// Nested includes remain relative to the file that contains them.
    #[must_use]
    pub fn with_base_dir(mut self, base_dir: impl AsRef<Path>) -> Self {
        self.options.base_dir = Some(base_dir.as_ref().to_path_buf());
        self
    }

    /// Reject manpage titles that do not use the `name(volume)` form.
    ///
    /// Other recoverable problems still produce warnings.
    ///
    /// # Example
    ///
    /// ```
    /// use acdc_parser::Options;
    ///
    /// let options = Options::builder()
    ///     .with_strict(true)
    ///     .build()?;
    /// # Ok::<(), acdc_parser::Error>(())
    /// ```
    #[must_use]
    pub fn with_strict(mut self, enabled: bool) -> Self {
        self.options.strict = enabled;
        self
    }

    /// Warn about paragraphs that start with a block macro line whose name
    /// acdc doesn't know.
    ///
    /// A first line in the form `name::target[attributes]`, such as the typo
    /// `pagelsit::posts[]`, adds a [`WarningKind::UnknownBlockMacro`] warning at
    /// that line. The line is still paragraph text, as in Asciidoctor, which
    /// logs it only at debug level. The name follows Asciidoctor's custom block
    /// macro form: a word character, then word characters and `-`.
    ///
    /// Known names are `image`, `video`, `audio`, `toc`, and the preprocessor
    /// directives, which an escape leaves as text. Escaped lines, later lines of
    /// a paragraph, verbatim paragraphs and blocks, comments, list item text,
    /// and normal table cells don't warn. Paragraphs inside Markdown-style `>`
    /// quotes aren't checked. Disabled by default.
    ///
    /// [`WarningKind::UnknownBlockMacro`]: crate::WarningKind::UnknownBlockMacro
    ///
    /// # Example
    ///
    /// ```
    /// use acdc_parser::{Options, WarningKind, parse};
    ///
    /// let options = Options::builder()
    ///     .with_unknown_block_macro_warnings(true)
    ///     .build()?;
    /// let parsed = parse("pagelsit::posts[]\n", &options)?;
    /// assert!(matches!(
    ///     parsed.warnings().first().map(|warning| &warning.kind),
    ///     Some(WarningKind::UnknownBlockMacro { name }) if name == "pagelsit"
    /// ));
    /// # Ok::<(), acdc_parser::Error>(())
    /// ```
    #[must_use]
    pub fn with_unknown_block_macro_warnings(mut self, enabled: bool) -> Self {
        self.options.unknown_block_macro_warnings = enabled;
        self
    }

    /// Force file-qualified cross-references to resolve within the parsed document.
    ///
    /// Use for combined or partially included sources whose references still
    /// name the original files. `<<file.adoc#anchor>>` becomes `<<anchor>>`;
    /// `xref:file.adoc#anchor[text]` keeps its text. A nonempty fragment is required.
    /// Multi-letter URI schemes and `//` prefixes retain normal resolution.
    /// A single letter before `:` is treated as a Windows drive.
    ///
    /// The fragment must identify the intended local anchor. This option also
    /// redirects genuine external file references and does not scope duplicate
    /// IDs. Missing anchors produce unresolved-reference warnings; no target
    /// files are loaded. Antora resource IDs and page-only references are not
    /// resolved by this option. Disabled by default.
    ///
    /// # Example
    ///
    /// ```
    /// use acdc_parser::Options;
    ///
    /// let options = Options::builder()
    ///     .with_force_local_file_xrefs(true)
    ///     .build()?;
    /// # Ok::<(), acdc_parser::Error>(())
    /// ```
    #[must_use]
    pub fn with_force_local_file_xrefs(mut self, enabled: bool) -> Self {
        self.options.file_xref_mode = if enabled {
            FileXrefMode::ForceLocal
        } else {
            FileXrefMode::SourceAware
        };
        self
    }

    /// Supply an application attribute.
    ///
    /// Application values take precedence over document entries, subject to the
    /// attribute's standard assignment rules.
    ///
    /// This is a convenience method that accepts various types for the value:
    /// - `&str` becomes `AttributeValue::String`
    /// - `bool` becomes `AttributeValue::Bool`
    /// - `()` becomes `AttributeValue::None`
    ///
    /// # Example
    ///
    /// ```
    /// use acdc_parser::Options;
    ///
    /// let options = Options::builder()
    ///     .with_attribute("toc", "left")
    ///     .with_attribute("sectnums", true)
    ///     .build()?;
    /// # Ok::<(), acdc_parser::Error>(())
    /// ```
    #[must_use]
    pub fn with_attribute<'a>(
        mut self,
        name: impl Into<Cow<'a, str>>,
        value: impl Into<AttributeValue<'a>>,
    ) -> Self {
        let (name, value) = owned_attribute((name, value));
        self.attributes.insert(name, value);
        self
    }

    /// Replace the application-supplied attributes.
    #[must_use]
    pub fn with_attributes<'a, N, V>(mut self, attributes: impl IntoIterator<Item = (N, V)>) -> Self
    where
        N: Into<Cow<'a, str>>,
        V: Into<AttributeValue<'a>>,
    {
        self.attributes = attributes.into_iter().map(owned_attribute).collect();
        self
    }

    /// Replace defaults for attributes not supplied by the application.
    ///
    /// Document entries can replace these defaults when the attribute permits it.
    /// Intrinsic backend values retain their normal precedence.
    /// Backend, base backend, file type, and document type defaults also determine
    /// their convenience attributes when the options are built.
    #[must_use]
    pub fn with_defaults<'a, N, V>(mut self, defaults: impl IntoIterator<Item = (N, V)>) -> Self
    where
        N: Into<Cow<'a, str>>,
        V: Into<AttributeValue<'a>>,
    {
        self.defaults = defaults.into_iter().map(owned_attribute).collect();
        self
    }

    /// Supply a default without changing an application override.
    #[must_use]
    pub fn with_default_attribute<'a>(
        mut self,
        name: impl Into<Cow<'a, str>>,
        value: impl Into<AttributeValue<'a>>,
    ) -> Self {
        let (name, value) = owned_attribute((name, value));
        self.defaults.insert(name, value);
        self
    }

    /// Inspect a supplied override or default before validation.
    #[must_use]
    pub fn attribute(&self, name: &str) -> Option<&AttributeValue<'static>> {
        self.attributes
            .get(name)
            .or_else(|| self.defaults.get(name))
    }

    /// Build the `Options` from this builder.
    ///
    /// # Example
    ///
    /// ```
    /// use acdc_parser::{Options, SafeMode};
    ///
    /// let options = Options::builder()
    ///     .with_safe_mode(SafeMode::Safe)
    ///     .build()?;
    /// # Ok::<(), acdc_parser::Error>(())
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`OptionsError::InvalidAttribute`] for an invalid attribute or default.
    pub fn build(mut self) -> Result<Options, OptionsError> {
        self.options.document_attributes =
            initialize_configuration(self.attributes, self.defaults)?;
        Ok(self.options)
    }

    /// Use a parsed document's attribute snapshot in place of overrides and defaults.
    /// This preserves prepared substitutions and assignment policy without revalidation.
    #[must_use]
    pub fn build_with_document_attributes(mut self, attributes: DocumentAttributes<'_>) -> Options {
        self.options.document_attributes = attributes.into_static();
        self.options
    }
}
