use std::{collections::HashMap, fmt, sync::Arc};

use super::{
    BlockMacro, BlockStyle, InlineMacroProcessor, InlineMatcher, late_inline::Registration,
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
    #[error("block macro name is reserved: {0}")]
    ReservedName(String),
    #[error("block macro is already registered: {0}")]
    DuplicateName(String),
    #[error("block macro is not registered: {0}")]
    UnknownName(String),
    #[error("block style is already registered: {0}")]
    DuplicateBlockStyle(String),
    #[error("inline macro is already registered: {0}")]
    DuplicateInlineMacro(String),
    #[error("inline macro delimiters must be nonempty")]
    EmptyInlineDelimiter,
}

/// Builds a registry without modifying existing registry snapshots.
#[derive(Debug, Default)]
pub struct RegistryBuilder {
    styles: Vec<BlockStyle>,
    macros: Vec<BlockMacro>,
    names: HashMap<String, usize>,
    inlines: Vec<Registration>,
}

impl RegistryBuilder {
    /// Append another immutable registry in its registration order.
    ///
    /// # Errors
    /// Rejects duplicate registrations without changing this builder.
    pub fn extend(&mut self, registry: &Registry) -> Result<&mut Self, RegistrationError> {
        for style in &registry.0.styles {
            self.check_style_name(&style.handler.name)?;
        }
        for descriptor in &registry.0.macros {
            if self.names.contains_key(&descriptor.name) {
                return Err(RegistrationError::DuplicateName(descriptor.name.clone()));
            }
        }
        for registration in &registry.0.inlines {
            self.check_inline_name(&registration.handler.name)?;
        }
        self.inlines.extend_from_slice(&registry.0.inlines);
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

    /// Register a style for the selected raw delimited block contexts.
    /// Each document gets a fresh processor. Style names are independent of macro names.
    ///
    /// # Errors
    /// Rejects invalid identifiers and duplicate style names.
    pub fn register_block_style(
        &mut self,
        style: BlockStyle,
    ) -> Result<&mut Self, RegistrationError> {
        self.check_style_name(&style.handler.name)?;
        self.styles.push(style);
        Ok(self)
    }

    fn check_style_name(&self, name: &str) -> Result<(), RegistrationError> {
        validate_identifier(name)?;
        if self.styles.iter().any(|style| style.handler.name == name) {
            return Err(RegistrationError::DuplicateBlockStyle(name.to_owned()));
        }
        Ok(())
    }

    /// Register a macro after the existing registrations.
    ///
    /// Names match `[A-Za-z][A-Za-z0-9_-]*`. Built-in macro names are reserved.
    ///
    /// # Errors
    /// Rejects invalid names, built-in names, and duplicate registrations.
    pub fn register(&mut self, descriptor: BlockMacro) -> Result<&mut Self, RegistrationError> {
        validate_name(&descriptor.name)?;
        if self.names.contains_key(&descriptor.name) {
            return Err(RegistrationError::DuplicateName(descriptor.name));
        }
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
        Registry(Arc::new(RegistryData {
            styles: self.styles,
            macros: self.macros,
            inlines: self.inlines,
        }))
    }
}

fn validate_name(name: &str) -> Result<(), RegistrationError> {
    validate_identifier(name)?;
    if matches!(
        name,
        "image" | "audio" | "video" | "toc" | "include" | "ifdef" | "ifndef" | "ifeval" | "endif"
    ) {
        return Err(RegistrationError::ReservedName(name.to_owned()));
    }
    Ok(())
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
    styles: Vec<BlockStyle>,
    macros: Vec<BlockMacro>,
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
        !self.has_input_processors() && self.0.inlines.is_empty()
    }

    fn has_input_processors(&self) -> bool {
        !(self.0.styles.is_empty() && self.0.macros.is_empty())
    }
}
