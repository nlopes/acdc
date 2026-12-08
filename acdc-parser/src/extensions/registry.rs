use std::{path::Path, sync::Arc};

use crate::{Error, Options, ParseResult};

use super::{DocumentEditor, ExtensionParseResult, Session, TreeProcessorRegistration};

/// A registration rejected before any document is parsed.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[non_exhaustive]
pub enum RegistrationError {
    #[error("invalid extension name: {0}")]
    InvalidName(String),
    #[error("tree processor is already registered: {0}")]
    DuplicateTreeProcessor(String),
}

/// Builds a registry without modifying existing registry snapshots.
#[derive(Debug, Default)]
pub struct RegistryBuilder {
    trees: Vec<TreeProcessorRegistration>,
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
        self.trees.extend_from_slice(&registry.0.trees);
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
        Registry(Arc::new(RegistryData { trees: self.trees }))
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
    trees: Vec<TreeProcessorRegistration>,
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
        self.0.trees.is_empty()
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
