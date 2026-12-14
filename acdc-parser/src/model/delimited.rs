//! Delimited block kinds.
//!
//! Each public kind wraps a crate-private [`Delimited`] with a typed body, so a
//! listing cannot hold blocks and an example cannot hold inline content. Kinds
//! with the same body type bind to the same `Delimited` type, which lets
//! internal code group them in one or-pattern (see [`compound_block`] and
//! [`verbatim_block`]).

use std::borrow::Cow;

use serde::{
    Serialize,
    ser::{SerializeMap, Serializer},
};

#[cfg(test)]
use super::metadata::guard::{DelimitedBody, DerivedFromMetadata, MetadataMut};
use super::{Block, BlockMetadata, Content, StemContent, TableContent, TitleSlot};
#[cfg(all(test, feature = "asg"))]
use super::{ColumnFormat, StemNotation};
use crate::Location;
#[cfg(test)]
use crate::TableRow;

/// Fields shared by every delimited block, with a typed body.
#[derive(Clone, Debug)]
pub(crate) struct Delimited<'a, B> {
    pub(crate) metadata: BlockMetadata<'a>,
    pub(crate) body: B,
    pub(crate) delimiter: Cow<'a, str>,
    pub(crate) title: TitleSlot<'a>,
    pub(crate) location: Location,
    pub(crate) open_delimiter_location: Option<Location>,
    pub(crate) close_delimiter_location: Option<Location>,
    /// The body after document preprocessing, before inline substitutions.
    /// Not part of serialization or semantic equality.
    pub(crate) source_text: Option<&'a str>,
}

impl<B: PartialEq> PartialEq for Delimited<'_, B> {
    fn eq(&self, other: &Self) -> bool {
        let Self {
            metadata,
            body,
            delimiter,
            title,
            location,
            open_delimiter_location,
            close_delimiter_location,
            source_text: _not_semantic,
        } = self;
        *metadata == other.metadata
            && *body == other.body
            && *delimiter == other.delimiter
            && *title == other.title
            && *location == other.location
            && *open_delimiter_location == other.open_delimiter_location
            && *close_delimiter_location == other.close_delimiter_location
    }
}

impl<'a> Delimited<'a, ()> {
    /// Attach a body to fields assembled before the grammar chose the block's kind.
    pub(crate) fn with_body<B>(self, body: B) -> Box<Delimited<'a, B>> {
        let Self {
            metadata,
            body: (),
            delimiter,
            title,
            location,
            open_delimiter_location,
            close_delimiter_location,
            source_text,
        } = self;
        Box::new(Delimited {
            metadata,
            body,
            delimiter,
            title,
            location,
            open_delimiter_location,
            close_delimiter_location,
            source_text,
        })
    }
}

impl<'a, B> Delimited<'a, B> {
    pub(crate) fn new(body: B, delimiter: &'a str, location: Location) -> Box<Self> {
        Box::new(Self {
            metadata: BlockMetadata::default(),
            body,
            delimiter: delimiter.into(),
            title: TitleSlot::default(),
            location,
            open_delimiter_location: None,
            close_delimiter_location: None,
            source_text: None,
        })
    }
}

#[cfg(test)]
impl<'a, B: DelimitedBody> Delimited<'a, B> {
    fn metadata_mut(&mut self) -> MetadataMut<'_, 'a> {
        MetadataMut::new(
            &mut self.metadata,
            DerivedFromMetadata::Body(&mut self.body),
        )
    }
}

impl<B> Delimited<'_, B> {
    /// Serialize the shared fields around a body written by `body`.
    pub(crate) fn serialize_with<S: Serializer>(
        &self,
        serializer: S,
        name: &str,
        body: impl FnOnce(&mut S::SerializeMap) -> Result<(), S::Error>,
    ) -> Result<S::Ok, S::Error> {
        let mut state = serializer.serialize_map(None)?;
        state.serialize_entry("name", name)?;
        state.serialize_entry("type", "block")?;
        state.serialize_entry("form", "delimited")?;
        state.serialize_entry("delimiter", &self.delimiter)?;
        if !self.metadata.is_empty_for_serialization() {
            state.serialize_entry("metadata", &self.metadata)?;
        }
        body(&mut state)?;
        if self.title.is_present() {
            state.serialize_entry("title", &self.title)?;
        }
        state.serialize_entry("location", &self.location)?;
        state.end()
    }
}

/// Implement serialization and the requested methods of a delimited kind.
///
/// The kinds are declared as ordinary structs so the ASG model audit, which
/// reads declarations with `syn`, sees them. `$body` selects the `new` of a
/// compound or inline kind.
macro_rules! delimited_kind {
    (
        $kind:ident, name = $name:literal, delimiter = $delimiter:literal
        $(, serialize = $key:literal)? $(, body = $body:ident)?;
        $($groups:tt)*
    ) => {
        delimited_kind!(@impl $kind [$($body)? $delimiter] $($groups)*);

        $(
            impl Serialize for $kind<'_> {
                fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                    self.serialize_body(serializer, &self.0.body)
                }
            }

            impl $kind<'_> {
                pub(crate) fn serialize_body<S: Serializer>(&self, serializer:S, body: &impl Serialize) -> Result<S::Ok,S::Error> {
                    self.0.serialize_with(serializer, $name, |state| state.serialize_entry($key, body))
                }
            }
        )?
    };
    (@impl $kind:ident $ctx:tt) => {};
    (@impl $kind:ident $ctx:tt $($groups:tt)+) => {
        impl<'a> $kind<'a> {
            delimited_kind!(@methods $ctx $($groups)+);
        }
    };
    // Each group is `#[attr]* visibility [method, ...]`; its methods take those
    // attributes and that visibility. `$ctx` selects the body-specific arms.
    (@methods $ctx:tt $($(#[$attr:meta])* $vis:vis [$($method:ident),+ $(,)?])+) => {
        $(delimited_kind!(@group $ctx [$(#[$attr])* $vis] $($method)+);)+
    };
    (@group $ctx:tt $attrs:tt $($method:ident)+) => {
        $(delimited_kind!(@ $method $ctx $attrs);)+
    };
    (@ source_text $ctx:tt [$(#[$attr:meta])* $vis:vis]) => {
        /// The body after document preprocessing, before inline substitutions.
        ///
        /// Delimiters and metadata are excluded; a newline before the closing delimiter
        /// is retained. Absent for programmatically constructed or synthetic blocks.
        /// This text is not part of ASG serialization or semantic equality.
        $(#[$attr])*
        #[must_use]
        $vis fn source_text(&self) -> Option<&'a str> {
            self.0.source_text
        }
    };
    (@ with_metadata $ctx:tt [$(#[$attr:meta])* $vis:vis]) => {
        /// Attach metadata without interpreting the body.
        $(#[$attr])*
        #[must_use]
        $vis fn with_metadata(mut self, metadata: BlockMetadata<'a>) -> Self {
            *self.metadata_mut() = metadata;
            self
        }
    };
    (@ metadata $ctx:tt [$(#[$attr:meta])* $vis:vis]) => {
        /// The metadata, without the title or content.
        $(#[$attr])*
        #[must_use]
        $vis fn metadata(&self) -> &BlockMetadata<'a> {
            &self.0.metadata
        }
    };
    (@ metadata_mut $ctx:tt [$(#[$attr:meta])* $vis:vis]) => {
        /// Edit the metadata in place. A table resolves its local decoration
        /// again when the guard is dropped.
        $(#[$attr])*
        $vis fn metadata_mut(&mut self) -> MetadataMut<'_, 'a> {
            self.0.metadata_mut()
        }
    };
    (@ set_delimiter $ctx:tt [$(#[$attr:meta])* $vis:vis]) => {
        /// Replace delimiter spelling without reparsing the body or relocating its spans.
        $(#[$attr])*
        $vis fn set_delimiter(&mut self, delimiter: impl Into<Cow<'a, str>>) {
            self.0.delimiter = delimiter.into();
        }
    };
    (@ new [compound $delimiter:literal] [$(#[$attr:meta])* $vis:vis]) => {
        #[doc = concat!("Create a block with the default delimiter, `", $delimiter, "`.")]
        $(#[$attr])*
        #[must_use]
        $vis fn new(blocks: Vec<Block<'a>>, location: Location) -> Self {
            Self(Delimited::new(blocks, $delimiter, location))
        }
    };
    (@ new [inline $delimiter:literal] [$(#[$attr:meta])* $vis:vis]) => {
        #[doc = concat!("Create a block with the default delimiter, `", $delimiter, "`.")]
        $(#[$attr])*
        #[must_use]
        $vis fn new(content: impl Into<Content<'a>>, location: Location) -> Self {
            let content = content.into();
            Self(Delimited::new(content, $delimiter, location))
        }
    };
}

/// Define a delimited kind whose body is child blocks.
macro_rules! compound_kind {
    ($kind:ident, name = $name:literal, delimiter = $delimiter:literal; $($groups:tt)*) => {
        delimited_kind! {
            $kind, name = $name, delimiter = $delimiter, serialize = "blocks", body = compound;
            $($groups)*
        }
    };
}

/// Define a delimited kind whose body is inline content.
macro_rules! inline_kind {
    (
        $kind:ident, name = $name:literal, delimiter = $delimiter:literal, serialize = $key:literal;
        $($groups:tt)*
    ) => {
        delimited_kind! {
            $kind, name = $name, delimiter = $delimiter, serialize = $key, body = inline;
            $($groups)*
        }
    };
}

/// An example block (`====`) containing child blocks.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Example<'a>(pub(crate) Box<Delimited<'a, Vec<Block<'a>>>>);

compound_kind! {
    Example, name = "example", delimiter = "====";
}

/// An open block (`--`) containing child blocks.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Open<'a>(pub(crate) Box<Delimited<'a, Vec<Block<'a>>>>);

compound_kind! {
    Open, name = "open", delimiter = "--";
    #[cfg(test)] pub(crate) [new]
}

/// A quote block (`____`) containing child blocks.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Quote<'a>(pub(crate) Box<Delimited<'a, Vec<Block<'a>>>>);

compound_kind! {
    Quote, name = "quote", delimiter = "____";
    #[cfg(all(test, feature = "asg"))] pub(crate) [new, set_delimiter]
}

/// A sidebar block (`****`) containing child blocks.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Sidebar<'a>(pub(crate) Box<Delimited<'a, Vec<Block<'a>>>>);

compound_kind! {
    Sidebar, name = "sidebar", delimiter = "****";
}

/// A listing block (`----`), typically source code.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Listing<'a>(pub(crate) Box<Delimited<'a, Content<'a>>>);

inline_kind! {
    Listing, name = "listing", delimiter = "----", serialize = "inlines";
    #[cfg(test)] pub(crate) [new, with_metadata, metadata_mut, source_text, set_delimiter]
}

/// A literal block (`....`) rendered with its whitespace preserved.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Literal<'a>(pub(crate) Box<Delimited<'a, Content<'a>>>);

inline_kind! {
    Literal, name = "literal", delimiter = "....", serialize = "inlines";
}

/// A passthrough block (`++++`) passed to the output without substitutions.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Passthrough<'a>(pub(crate) Box<Delimited<'a, Content<'a>>>);

inline_kind! {
    Passthrough, name = "pass", delimiter = "++++", serialize = "inlines";
}

/// A verse block (`____` with the `verse` style) that preserves line breaks.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Verse<'a>(pub(crate) Box<Delimited<'a, Content<'a>>>);

inline_kind! {
    Verse, name = "verse", delimiter = "____", serialize = "inlines";
}

// The retained comment body keeps its historical `blocks` key in serialized output.
/// A delimited comment block (`////`), which is not rendered.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DelimitedComment<'a>(pub(crate) Box<Delimited<'a, Content<'a>>>);

inline_kind! {
    DelimitedComment, name = "comment", delimiter = "////", serialize = "blocks";
}

/// A STEM block containing a formula in LaTeX or `AsciiMath` notation.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct StemBlock<'a>(pub(crate) Box<Delimited<'a, StemContent<'a>>>);

delimited_kind! {
    StemBlock, name = "stem", delimiter = "++++";
    #[cfg(all(test, feature = "asg"))] pub(crate) [set_delimiter]
}

#[cfg(all(test, feature = "asg"))]
impl<'a> StemBlock<'a> {
    /// Create a STEM block with the default delimiter.
    #[must_use]
    pub(crate) fn new(
        text: impl Into<Cow<'a, str>>,
        notation: StemNotation,
        location: Location,
    ) -> Self {
        let text = text.into();
        Self(Delimited::new(
            StemContent::new(text, notation),
            "++++",
            location,
        ))
    }
}

impl Serialize for StemBlock<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize_with(serializer, "stem", |state| {
            state.serialize_entry("content", &self.0.body.content)?;
            state.serialize_entry("notation", &self.0.body.notation)
        })
    }
}

/// A table block (`|===`), with its rows and column formats.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Table<'a>(pub(crate) Box<Delimited<'a, TableContent<'a>>>);

delimited_kind! {
    Table, name = "table", delimiter = "|===", serialize = "content";
    #[cfg(test)] pub(crate) [with_metadata, metadata, metadata_mut]
}

#[cfg(test)]
impl<'a> Table<'a> {
    /// Create a table with the default delimiter.
    ///
    /// `location` is used for both the block span and the delimited span.
    #[must_use]
    pub(crate) fn new(rows: Vec<TableRow<'a>>, location: Location) -> Self {
        Self(Delimited::new(
            TableContent::new(
                rows,
                location.clone(),
                &crate::BlockMetadata::default(),
                crate::TablePresentation::default(),
            ),
            "|===",
            location,
        ))
    }

    /// Set the header row.
    #[cfg(feature = "asg")]
    #[must_use]
    pub(crate) fn with_header(mut self, header: Option<TableRow<'a>>) -> Self {
        self.0.body.header = header;
        self
    }

    /// Set the footer row.
    #[cfg(feature = "asg")]
    #[must_use]
    pub(crate) fn with_footer(mut self, footer: Option<TableRow<'a>>) -> Self {
        self.0.body.footer = footer;
        self
    }

    /// Set the column format specifications.
    #[cfg(feature = "asg")]
    #[must_use]
    pub(crate) fn with_columns(mut self, columns: Vec<ColumnFormat>) -> Self {
        self.0.body.columns = columns;
        self
    }

    /// Replace the header, preserving a present empty row.
    pub(crate) fn set_header(&mut self, header: Option<TableRow<'a>>) {
        self.0.body.header = header;
    }

    /// Remove the header without moving a body row into its place.
    #[must_use]
    pub(crate) fn take_header(&mut self) -> Option<TableRow<'a>> {
        self.0.body.header.take()
    }
}

/// Match the delimited kinds whose body is child blocks, binding their shared
/// `Delimited<'_, Vec<Block>>`.
macro_rules! compound_block {
    ($binding:pat) => {
        $crate::Block::DelimitedExample($crate::model::Example($binding))
            | $crate::Block::DelimitedOpen($crate::model::Open($binding))
            | $crate::Block::DelimitedQuote($crate::model::Quote($binding))
            | $crate::Block::DelimitedSidebar($crate::model::Sidebar($binding))
    };
}

/// Match the delimited kinds whose body is rendered inline content, binding
/// their shared `Delimited<'_, Content>`. Delimited comments are
/// matched separately because they are not rendered.
macro_rules! verbatim_block {
    ($binding:pat) => {
        $crate::Block::DelimitedListing($crate::model::Listing($binding))
            | $crate::Block::DelimitedLiteral($crate::model::Literal($binding))
            | $crate::Block::DelimitedPassthrough($crate::model::Passthrough($binding))
            | $crate::Block::DelimitedVerse($crate::model::Verse($binding))
    };
}

/// Match every delimited kind whose body is inline content, including
/// delimited comments, binding their shared `Delimited<'_, Content>`.
macro_rules! inline_body_block {
    ($binding:pat) => {
        $crate::Block::DelimitedComment($crate::model::DelimitedComment($binding))
            | $crate::Block::DelimitedListing($crate::model::Listing($binding))
            | $crate::Block::DelimitedLiteral($crate::model::Literal($binding))
            | $crate::Block::DelimitedPassthrough($crate::model::Passthrough($binding))
            | $crate::Block::DelimitedVerse($crate::model::Verse($binding))
    };
}

pub(crate) use {compound_block, inline_body_block, verbatim_block};
