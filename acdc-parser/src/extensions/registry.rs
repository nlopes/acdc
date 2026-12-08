use std::{collections::HashMap, fmt, path::Path, sync::Arc};

use crate::{Error, Options, ParseResult};

use super::{
    DocumentEditor, ExtensionParseResult, InlineMacroProcessor, InlineMatcher, Session,
    TreeProcessorRegistration, late_inline::Registration,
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

/// A registration rejected before any document is parsed.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[non_exhaustive]
pub enum RegistrationError {
    #[error("invalid extension name: {0}")]
    InvalidName(String),
    #[error("tree processor is already registered: {0}")]
    DuplicateTreeProcessor(String),
    #[error("inline macro is already registered: {0}")]
    DuplicateInlineMacro(String),
    #[error("inline macro delimiters must be nonempty")]
    EmptyInlineDelimiter,
}

/// Builds a registry without modifying existing registry snapshots.
#[derive(Debug, Default)]
pub struct RegistryBuilder {
    trees: Vec<TreeProcessorRegistration>,
    inlines: Vec<Registration>,
}

impl RegistryBuilder {
    /// Append registrations in their original order.
    ///
    /// # Errors
    /// Returns a duplicate-name error before adding any registrations.
    pub fn extend(&mut self, registry: &Registry) -> Result<&mut Self, RegistrationError> {
        for entry in &registry.0.trees {
            self.check_tree_name(entry)?;
        }
        for entry in &registry.0.inlines {
            self.check_inline_name(entry.name())?;
        }
        self.trees.extend_from_slice(&registry.0.trees);
        self.inlines.extend_from_slice(&registry.0.inlines);
        Ok(self)
    }

    fn check_inline_name(&self, name: &str) -> Result<(), RegistrationError> {
        validate_identifier(name)?;
        if self.inlines.iter().any(|r| r.handler.name == name) {
            return Err(RegistrationError::DuplicateInlineMacro(name.to_owned()));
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
        self.check_inline_name(&name)?;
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

    /// Register a tree processor after the existing processors.
    ///
    /// # Errors
    /// Returns an error for an invalid or duplicate name.
    pub fn register_tree_processor(
        &mut self,
        registration: TreeProcessorRegistration,
    ) -> Result<&mut Self, RegistrationError> {
        validate_identifier(&registration.name)?;
        self.check_tree_name(&registration)?;
        self.trees.push(registration);
        Ok(self)
    }

    fn check_tree_name(
        &self,
        registration: &TreeProcessorRegistration,
    ) -> Result<(), RegistrationError> {
        if self
            .trees
            .iter()
            .any(|entry| entry.name == registration.name)
        {
            return Err(RegistrationError::DuplicateTreeProcessor(
                registration.name.clone(),
            ));
        }
        Ok(())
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
            trees: self.trees,
            inlines: self.inlines,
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
    trees: Vec<TreeProcessorRegistration>,
    inlines: Vec<Registration>,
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
        self.0.trees.is_empty() && self.0.inlines.is_empty()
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

    pub(crate) fn has_tree_processors(&self) -> bool {
        !self.0.trees.is_empty()
    }

    /// Parse with fresh tree processors, applied once in registration order.
    /// The registry retains the source and attributes of each heading and block title.
    ///
    /// # Errors
    /// Returns preprocessing, parsing, or processor errors.
    pub fn parse(&self, input: &str, options: &Options<'_>) -> Result<ExtensionParseResult, Error> {
        self.parse_using(options, |options| crate::parse(input, options))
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
        self.parse_using(options, |options| crate::parse_file(path, options))
    }
    /// Parse a reader with the same session contract as [`Self::parse`].
    /// Reader input keeps the ordinary reader attribute and include-origin policy.
    ///
    /// # Errors
    /// Returns input, preprocessing, parsing, or processor errors.
    pub fn parse_from_reader<R: std::io::Read>(
        &self,
        reader: R,
        options: &Options<'_>,
    ) -> Result<ExtensionParseResult, Error> {
        self.parse_using(options, |options| crate::parse_from_reader(reader, options))
    }

    fn parse_using(
        &self,
        options: &Options<'_>,
        parse: impl FnOnce(&Options<'_>) -> Result<ParseResult, Error>,
    ) -> Result<ExtensionParseResult, Error> {
        let mut options = options.clone();
        options.extensions = Some(self.clone());
        let mut processors: Vec<_> = self.0.trees.iter().map(|entry| (entry.factory)()).collect();
        let parsed = parse(&options)?;
        let mut result =
            ExtensionParseResult::new(parsed, Session::default(), options.compatibility_mode);
        for processor in &mut processors {
            processor.process(&mut DocumentEditor::new(&mut result))?;
        }
        result.session.tree_processors = processors;
        Ok(result)
    }
}
