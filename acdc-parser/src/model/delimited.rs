//! Delimited block kinds.
//!
//! Each public kind wraps a crate-private [`Delimited`] with a typed body, so a
//! listing cannot hold blocks and an example cannot hold inline content. Kinds
//! with the same body type bind to the same `Delimited` type, which lets
//! internal code group them in one or-pattern (see [`compound_block`] and
//! [`verbatim_block`]).

use std::borrow::Cow;

use super::Content;
use serde::{
    Serialize,
    ser::{SerializeMap, Serializer},
};

use super::{Block, BlockMetadata, StemContent, StemNotation, TableContent, TitleSlot};
use crate::edit::{DerivedFromMetadata, MetadataMut};
use crate::{ColumnFormat, Location, TableRow};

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
    pub(crate) fn with_body<B>(self, body: B) -> Delimited<'a, B> {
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
        Delimited {
            metadata,
            body,
            delimiter,
            title,
            location,
            open_delimiter_location,
            close_delimiter_location,
            source_text,
        }
    }
}

/// Behavior that depends on a delimited block's body type.
pub(crate) trait DelimitedBody {
    /// React to replaced block metadata. Tables re-resolve local decoration.
    fn metadata_changed(&mut self, _metadata: &BlockMetadata<'_>) {}
}

impl DelimitedBody for Vec<Block<'_>> {}
impl DelimitedBody for Content<'_> {}
impl DelimitedBody for StemContent<'_> {}

impl DelimitedBody for TableContent<'_> {
    fn metadata_changed(&mut self, metadata: &BlockMetadata<'_>) {
        self.refresh_presentation(metadata);
    }
}

impl<'a, B> Delimited<'a, B> {
    pub(crate) fn new(body: B, delimiter: &'a str, location: Location) -> Self {
        Self {
            metadata: BlockMetadata::default(),
            body,
            delimiter: delimiter.into(),
            title: TitleSlot::default(),
            location,
            open_delimiter_location: None,
            close_delimiter_location: None,
            source_text: None,
        }
    }
}

impl<'a, B: DelimitedBody> Delimited<'a, B> {
    fn metadata_mut(&mut self) -> MetadataMut<'_, 'a> {
        MetadataMut::new(
            &mut self.metadata,
            DerivedFromMetadata::Body(&mut self.body),
        )
    }

    /// Serialize the shared fields around a body written by `body`.
    fn serialize_with<S: Serializer>(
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

/// Implement the methods every delimited kind shares.
///
/// The kinds are declared as ordinary structs so the ASG model audit, which
/// reads declarations with `syn`, sees them. `$body` selects the `new` of a
/// compound or inline kind.
macro_rules! delimited_kind {
    (
        $kind:ident, name = $name:literal, delimiter = $delimiter:literal
        $(, serialize = $key:literal)? $(, body = $body:ident)?;
        $($groups:tt)+
    ) => {
        impl<'a> $kind<'a> {
            #[doc = concat!("The delimiter used when none is set: `", $delimiter, "`.")]
            pub const DEFAULT_DELIMITER: &'static str = $delimiter;

            delimited_kind!(@methods [$($body)?] $($groups)+);
        }

        $(
            impl Serialize for $kind<'_> {
                fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                    self.0.serialize_with(serializer, $name, |state| {
                        state.serialize_entry($key, &self.0.body)
                    })
                }
            }
        )?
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
    (@ with_title $ctx:tt [$(#[$attr:meta])* $vis:vis]) => {
        /// Set the title.
        $(#[$attr])*
        #[must_use]
        $vis fn with_title(mut self, title: impl Into<Content<'a>>) -> Self {
            self.set_title(Some(title.into()));
            self
        }
    };
    (@ set_title $ctx:tt [$(#[$attr:meta])* $vis:vis]) => {
        /// Replace the title, including an explicitly empty value.
        $(#[$attr])*
        $vis fn set_title(&mut self, title: Option<Content<'a>>) {
            self.0.title = TitleSlot::from(title);
        }
    };
    (@ set_delimiter $ctx:tt [$(#[$attr:meta])* $vis:vis]) => {
        /// Replace delimiter spelling without reparsing the body or relocating its spans.
        $(#[$attr])*
        $vis fn set_delimiter(&mut self, delimiter: impl Into<Cow<'a, str>>) {
            self.0.delimiter = delimiter.into();
        }
    };
    (@ new [compound] [$(#[$attr:meta])* $vis:vis]) => {
        /// Create a block with the default delimiter.
        $(#[$attr])*
        #[must_use]
        $vis fn new(blocks: Vec<Block<'a>>, location: Location) -> Self {
            Self(Delimited::new(blocks, Self::DEFAULT_DELIMITER, location))
        }
    };
    (@ new [inline] [$(#[$attr:meta])* $vis:vis]) => {
        /// Create a block with the default delimiter.
        $(#[$attr])*
        #[must_use]
        $vis fn new(content: impl Into<Content<'a>>, location: Location) -> Self {
            let content = content.into();
            Self(Delimited::new(content, Self::DEFAULT_DELIMITER, location))
        }
    };
}

/// Define a delimited kind whose body is child blocks.
macro_rules! compound_kind {
    ($kind:ident, name = $name:literal, delimiter = $delimiter:literal; $($groups:tt)+) => {
        delimited_kind! {
            $kind, name = $name, delimiter = $delimiter, serialize = "blocks", body = compound;
            $($groups)+
        }
    };
}

/// Define a delimited kind whose body is inline content.
macro_rules! inline_kind {
    (
        $kind:ident, name = $name:literal, delimiter = $delimiter:literal, serialize = $key:literal;
        $($groups:tt)+
    ) => {
        delimited_kind! {
            $kind, name = $name, delimiter = $delimiter, serialize = $key, body = inline;
            $($groups)+
        }
    };
}

/// An example block (`====`) containing child blocks.
#[derive(Clone, Debug, PartialEq)]
pub struct Example<'a>(pub(crate) Delimited<'a, Vec<Block<'a>>>);

compound_kind! {
    Example, name = "example", delimiter = "====";
    pub [new, with_metadata, with_title]
    pub(crate) [metadata_mut, set_title]
}

/// An open block (`--`) containing child blocks.
#[derive(Clone, Debug, PartialEq)]
pub struct Open<'a>(pub(crate) Delimited<'a, Vec<Block<'a>>>);

compound_kind! {
    Open, name = "open", delimiter = "--";
    pub [new, with_metadata, with_title]
    pub(crate) [metadata_mut, set_title]
}

/// A quote block (`____`) containing child blocks.
#[derive(Clone, Debug, PartialEq)]
pub struct Quote<'a>(pub(crate) Delimited<'a, Vec<Block<'a>>>);

compound_kind! {
    Quote, name = "quote", delimiter = "____";
    pub [new, with_metadata, with_title]
    pub(crate) [metadata_mut, set_title]
    #[cfg(all(test, feature = "asg"))] pub(crate) [set_delimiter]
}

/// A sidebar block (`****`) containing child blocks.
#[derive(Clone, Debug, PartialEq)]
pub struct Sidebar<'a>(pub(crate) Delimited<'a, Vec<Block<'a>>>);

compound_kind! {
    Sidebar, name = "sidebar", delimiter = "****";
    pub [new, with_metadata, with_title]
    pub(crate) [metadata_mut, set_title]
}

/// A listing block (`----`), typically source code.
#[derive(Clone, Debug, PartialEq)]
pub struct Listing<'a>(pub(crate) Delimited<'a, Content<'a>>);

inline_kind! {
    Listing, name = "listing", delimiter = "----", serialize = "inlines";
    pub [new, with_metadata, metadata, with_title]
    pub(crate) [metadata_mut, set_title]
    #[cfg(test)] pub(crate) [source_text, set_delimiter]
}

/// A literal block (`....`) rendered with its whitespace preserved.
#[derive(Clone, Debug, PartialEq)]
pub struct Literal<'a>(pub(crate) Delimited<'a, Content<'a>>);

inline_kind! {
    Literal, name = "literal", delimiter = "....", serialize = "inlines";
    pub [new, with_metadata, with_title]
    pub(crate) [metadata_mut, set_title]
}

/// A passthrough block (`++++`) passed to the output without substitutions.
#[derive(Clone, Debug, PartialEq)]
pub struct Passthrough<'a>(pub(crate) Delimited<'a, Content<'a>>);

inline_kind! {
    Passthrough, name = "pass", delimiter = "++++", serialize = "inlines";
    pub [new]
}

/// A verse block (`____` with the `verse` style) that preserves line breaks.
#[derive(Clone, Debug, PartialEq)]
pub struct Verse<'a>(pub(crate) Delimited<'a, Content<'a>>);

inline_kind! {
    Verse, name = "verse", delimiter = "____", serialize = "inlines";
    pub [new, with_title]
    pub(crate) [set_title]
}

// The retained comment body keeps its historical `blocks` key in serialized output.
/// A delimited comment block (`////`), which is not rendered.
#[derive(Clone, Debug, PartialEq)]
pub struct DelimitedComment<'a>(pub(crate) Delimited<'a, Content<'a>>);

inline_kind! {
    DelimitedComment, name = "comment", delimiter = "////", serialize = "blocks";
    pub [new]
}

/// A STEM block containing a formula in LaTeX or `AsciiMath` notation.
#[derive(Clone, Debug, PartialEq)]
pub struct StemBlock<'a>(pub(crate) Delimited<'a, StemContent<'a>>);

delimited_kind! {
    StemBlock, name = "stem", delimiter = "++++";
    #[cfg(all(test, feature = "asg"))] pub(crate) [set_delimiter]
}

impl<'a> StemBlock<'a> {
    /// Create a STEM block with the default delimiter.
    #[must_use]
    pub fn new(text: impl Into<Cow<'a, str>>, notation: StemNotation, location: Location) -> Self {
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
pub struct Table<'a>(pub(crate) Delimited<'a, TableContent<'a>>);

delimited_kind! {
    Table, name = "table", delimiter = "|===", serialize = "content";
    #[cfg(test)] pub(crate) [with_metadata, metadata, metadata_mut]
}

impl<'a> Table<'a> {
    /// Create a table with the default delimiter.
    ///
    /// `location` is used for both the block span and the delimited span.
    #[must_use]
    pub fn new(rows: Vec<TableRow<'a>>, location: Location) -> Self {
        Self(Delimited::new(
            TableContent::new(rows, location.clone()),
            "|===",
            location,
        ))
    }

    /// Set the header row.
    #[must_use]
    pub fn with_header(mut self, header: Option<TableRow<'a>>) -> Self {
        self.0.body.header = header;
        self
    }

    /// Set the footer row.
    #[must_use]
    pub fn with_footer(mut self, footer: Option<TableRow<'a>>) -> Self {
        self.0.body.footer = footer;
        self
    }

    /// Set the column format specifications.
    #[must_use]
    pub fn with_columns(mut self, columns: Vec<ColumnFormat>) -> Self {
        self.0.body.columns = columns;
        self
    }

    /// Replace the header, preserving a present empty row.
    pub fn set_header(&mut self, header: Option<TableRow<'a>>) {
        self.0.body.header = header;
    }

    /// Remove the header without moving a body row into its place.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn take_header(&mut self) -> Option<TableRow<'a>> {
        self.0.body.header.take()
    }

    /// Replace the footer, preserving a present empty row.
    pub fn set_footer(&mut self, footer: Option<TableRow<'a>>) {
        self.0.body.footer = footer;
    }

    /// Edit body rows in place. Cell positions and spans are not recalculated.
    pub fn rows_mut(&mut self) -> &mut Vec<TableRow<'a>> {
        &mut self.0.body.rows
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
