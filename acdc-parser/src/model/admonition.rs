//! Admonition types for `AsciiDoc` documents.

use std::{fmt::Display, mem, str::FromStr};

use serde::{
    Serialize,
    ser::{SerializeMap, Serializer},
};

use crate::{Error, SourceLocation};

use super::{
    Block, Paragraph,
    location::{Location, Position},
    metadata::BlockMetadata,
    title::TitleSlot,
};

/// An `Admonition` represents an admonition in a document.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub(crate) struct Admonition<'a> {
    pub(crate) metadata: BlockMetadata<'a>,
    pub(crate) variant: AdmonitionVariant,
    pub(crate) blocks: Vec<Block<'a>>,
    pub(crate) title: TitleSlot<'a>,
    pub(crate) location: Location,
    pub(crate) form: AdmonitionForm<'a>,
}

/// The authored form of an admonition, independent of its semantic category.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum AdmonitionForm<'a> {
    /// A library-built admonition without source-form information.
    Unspecified,
    /// An ordinary or styled paragraph.
    Paragraph,
    /// A styled indented paragraph.
    Indented,
    /// A delimited block with its actual opening token.
    Delimited(&'a str),
}

/// The variant/type of an admonition block.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum AdmonitionVariant {
    Note,
    Tip,
    Important,
    Caution,
    Warning,
}

impl Display for AdmonitionVariant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AdmonitionVariant::Note => write!(f, "note"),
            AdmonitionVariant::Tip => write!(f, "tip"),
            AdmonitionVariant::Important => write!(f, "important"),
            AdmonitionVariant::Caution => write!(f, "caution"),
            AdmonitionVariant::Warning => write!(f, "warning"),
        }
    }
}

impl FromStr for AdmonitionVariant {
    type Err = Error;

    fn from_str(variant: &str) -> Result<Self, Self::Err> {
        match variant.to_lowercase().as_str() {
            "note" => Ok(AdmonitionVariant::Note),
            "tip" => Ok(AdmonitionVariant::Tip),
            "important" => Ok(AdmonitionVariant::Important),
            "caution" => Ok(AdmonitionVariant::Caution),
            "warning" => Ok(AdmonitionVariant::Warning),
            _ => Err(Error::Parse(
                Box::new(SourceLocation {
                    file: None,
                    location: crate::Location::point(Position::default()),
                }),
                format!("unknown admonition variant: {variant}"),
            )),
        }
    }
}

impl<'a> Admonition<'a> {
    /// Create a compound admonition without source-form information.
    #[must_use]
    pub(crate) fn new(
        variant: AdmonitionVariant,
        blocks: Vec<Block<'a>>,
        location: Location,
    ) -> Self {
        Self {
            metadata: BlockMetadata::default(),
            variant,
            blocks,
            title: TitleSlot::default(),
            location,
            form: AdmonitionForm::Unspecified,
        }
    }

    /// Create a paragraph-form admonition with the paragraph's title and attributes.
    /// Body substitution settings remain on the paragraph as well.
    #[must_use]
    pub(crate) fn from_paragraph(
        variant: AdmonitionVariant,
        mut paragraph: Paragraph<'a>,
        location: Location,
    ) -> Self {
        let form = if paragraph
            .source_text()
            .is_some_and(|source| source.starts_with([' ', '\t']))
        {
            AdmonitionForm::Indented
        } else {
            AdmonitionForm::Paragraph
        };
        let metadata = mem::take(&mut paragraph.metadata);
        let title = mem::take(&mut paragraph.title);
        paragraph
            .metadata
            .substitutions
            .clone_from(&metadata.substitutions);
        Self {
            metadata,
            title,
            form,
            ..Self::new(variant, vec![Block::Paragraph(paragraph)], location)
        }
    }

    /// Set source form without rewriting children or locations.
    #[must_use]
    pub(crate) fn with_form(mut self, form: AdmonitionForm<'a>) -> Self {
        self.set_form(form);
        self
    }

    /// Replace source-form information without rewriting children or locations.
    pub(crate) fn set_form(&mut self, form: AdmonitionForm<'a>) {
        self.form = form;
    }
}

impl Serialize for Admonition<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut state = serializer.serialize_map(None)?;
        state.serialize_entry("name", "admonition")?;
        state.serialize_entry("type", "block")?;
        state.serialize_entry("variant", &self.variant)?;
        match self.form {
            AdmonitionForm::Unspecified => {}
            AdmonitionForm::Paragraph => state.serialize_entry("form", "paragraph")?,
            AdmonitionForm::Indented => state.serialize_entry("form", "indented")?,
            AdmonitionForm::Delimited(delimiter) => {
                state.serialize_entry("form", "delimited")?;
                state.serialize_entry("delimiter", delimiter)?;
            }
        }
        if !self.metadata.is_empty_for_serialization() {
            state.serialize_entry("metadata", &self.metadata)?;
        }
        if self.title.is_present() {
            state.serialize_entry("title", &self.title)?;
        }

        if !self.blocks.is_empty() {
            state.serialize_entry("blocks", &self.blocks)?;
        }
        state.serialize_entry("location", &self.location)?;
        state.end()
    }
}
