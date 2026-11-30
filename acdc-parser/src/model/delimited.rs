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
use crate::{ColumnFormat, Location, TablePresentation, TableRow};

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
/// reads declarations with `syn`, sees them.
macro_rules! delimited_kind {
    (
        $kind:ident as $variant:ident, name = $name:literal, delimiter = $delimiter:literal
        $(, serialize = $key:literal)?
    ) => {
        impl<'a> $kind<'a> {
            #[doc = concat!("The delimiter used when none is set: `", $delimiter, "`.")]
            pub const DEFAULT_DELIMITER: &'static str = $delimiter;

            /// The body after document preprocessing, before inline substitutions.
            ///
            /// Delimiters and metadata are excluded; a newline before the closing delimiter
            /// is retained. Absent for programmatically constructed or synthetic blocks.
            /// This text is not part of ASG serialization or semantic equality.
            #[must_use]
            pub fn source_text(&self) -> Option<&'a str> {
                self.0.source_text
            }

            /// Attach metadata without interpreting the body.
            #[must_use]
            pub fn with_metadata(mut self, metadata: BlockMetadata<'a>) -> Self {
                *self.metadata_mut() = metadata;
                self
            }

            /// The metadata, without the title or content.
            #[must_use]
            pub fn metadata(&self) -> &BlockMetadata<'a> {
                &self.0.metadata
            }

            /// Edit the metadata in place. A table resolves its local decoration
            /// again when the guard is dropped.
            pub fn metadata_mut(&mut self) -> MetadataMut<'_, 'a> {
                self.0.metadata_mut()
            }

            /// Set the title.
            #[must_use]
            pub fn with_title(mut self, title: impl Into<Content<'a>>) -> Self {
                self.set_title(Some(title.into()));
                self
            }

            /// The title, which may be explicitly empty.
            #[must_use]
            pub fn title(&self) -> Option<&Content<'a>> {
                self.0.title.as_content()
            }

            /// Replace the title, including an explicitly empty value.
            pub fn set_title(&mut self, title: Option<Content<'a>>) {
                self.0.title = TitleSlot::from(title);
            }

            /// Remove the title, leaving it absent.
            #[must_use]
            pub fn take_title(&mut self) -> Option<Content<'a>> {
                std::mem::take(&mut self.0.title).into_content()
            }

            /// The delimiter spelling, such as `====` or `!===`.
            #[must_use]
            pub fn delimiter(&self) -> &str {
                &self.0.delimiter
            }

            /// Replace delimiter spelling without reparsing the body or relocating its spans.
            pub fn set_delimiter(&mut self, delimiter: impl Into<Cow<'a, str>>) {
                self.0.delimiter = delimiter.into();
            }

            /// The opening delimiter span, or `None` for a constructed block.
            #[must_use]
            pub fn open_delimiter_location(&self) -> Option<&Location> {
                self.0.open_delimiter_location.as_ref()
            }

            /// The closing delimiter span, or `None` for a constructed block.
            #[must_use]
            pub fn close_delimiter_location(&self) -> Option<&Location> {
                self.0.close_delimiter_location.as_ref()
            }

            /// Replace the opening delimiter span without relocating the body or the
            /// block span. `None` leaves it absent, as for a constructed block.
            pub fn set_open_delimiter_location(&mut self, location: Option<Location>) {
                self.0.open_delimiter_location = location;
            }

            /// Replace the closing delimiter span without relocating the body or the
            /// block span. `None` leaves it absent, as for a constructed block.
            pub fn set_close_delimiter_location(&mut self, location: Option<Location>) {
                self.0.close_delimiter_location = location;
            }

            /// The block span, including delimiters.
            #[must_use]
            pub fn location(&self) -> &Location {
                &self.0.location
            }

            /// Replace the block span without relocating its body or delimiters.
            pub fn set_location(&mut self, location: Location) {
                self.0.location = location;
            }
        }

        impl<'a> From<$kind<'a>> for Block<'a> {
            fn from(block: $kind<'a>) -> Self {
                Self::$variant(block)
            }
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
}

/// Define a delimited kind whose body is child blocks.
macro_rules! compound_kind {
    ($kind:ident as $variant:ident, name = $name:literal, delimiter = $delimiter:literal) => {
        delimited_kind! {
            $kind as $variant, name = $name, delimiter = $delimiter, serialize = "blocks"
        }

        impl<'a> $kind<'a> {
            /// Create a block with the default delimiter.
            #[must_use]
            pub fn new(blocks: Vec<Block<'a>>, location: Location) -> Self {
                Self(Delimited::new(blocks, $delimiter, location))
            }

            /// Child blocks in content order.
            #[must_use]
            pub fn blocks(&self) -> &[Block<'a>] {
                &self.0.body
            }

            /// Edit child blocks in place without reinterpreting them.
            pub fn blocks_mut(&mut self) -> &mut Vec<Block<'a>> {
                &mut self.0.body
            }
        }
    };
}

/// Define a delimited kind whose body is inline content.
macro_rules! inline_kind {
    ($kind:ident as $variant:ident, name = $name:literal, delimiter = $delimiter:literal, serialize = $key:literal) => {
        delimited_kind! {
            $kind as $variant, name = $name, delimiter = $delimiter, serialize = $key
        }

        impl<'a> $kind<'a> {
            /// Create a block with the default delimiter.
            #[must_use]
            pub fn new(content: impl Into<Content<'a>>, location: Location) -> Self {
                let content = content.into();
                Self(Delimited::new(content, $delimiter, location))
            }

            /// The block body.
            #[must_use]
            pub fn content(&self) -> &Content<'a> {
                &self.0.body
            }

            /// Edit the body in place without reapplying substitutions.
            pub fn content_mut(&mut self) -> &mut Content<'a> {
                &mut self.0.body
            }
        }
    };
}

/// An example block (`====`) containing child blocks.
#[derive(Clone, Debug, PartialEq)]
pub struct Example<'a>(pub(crate) Delimited<'a, Vec<Block<'a>>>);

compound_kind!(
    Example as DelimitedExample,
    name = "example",
    delimiter = "===="
);

/// An open block (`--`) containing child blocks.
#[derive(Clone, Debug, PartialEq)]
pub struct Open<'a>(pub(crate) Delimited<'a, Vec<Block<'a>>>);

compound_kind!(Open as DelimitedOpen, name = "open", delimiter = "--");

/// A quote block (`____`) containing child blocks.
#[derive(Clone, Debug, PartialEq)]
pub struct Quote<'a>(pub(crate) Delimited<'a, Vec<Block<'a>>>);

compound_kind!(Quote as DelimitedQuote, name = "quote", delimiter = "____");

/// A sidebar block (`****`) containing child blocks.
#[derive(Clone, Debug, PartialEq)]
pub struct Sidebar<'a>(pub(crate) Delimited<'a, Vec<Block<'a>>>);

compound_kind!(
    Sidebar as DelimitedSidebar,
    name = "sidebar",
    delimiter = "****"
);

/// A listing block (`----`), typically source code.
#[derive(Clone, Debug, PartialEq)]
pub struct Listing<'a>(pub(crate) Delimited<'a, Content<'a>>);

inline_kind!(
    Listing as DelimitedListing,
    name = "listing",
    delimiter = "----",
    serialize = "inlines"
);

/// A literal block (`....`) rendered with its whitespace preserved.
#[derive(Clone, Debug, PartialEq)]
pub struct Literal<'a>(pub(crate) Delimited<'a, Content<'a>>);

inline_kind!(
    Literal as DelimitedLiteral,
    name = "literal",
    delimiter = "....",
    serialize = "inlines"
);

/// A passthrough block (`++++`) passed to the output without substitutions.
#[derive(Clone, Debug, PartialEq)]
pub struct Passthrough<'a>(pub(crate) Delimited<'a, Content<'a>>);

inline_kind!(
    Passthrough as DelimitedPassthrough,
    name = "pass",
    delimiter = "++++",
    serialize = "inlines"
);

/// A verse block (`____` with the `verse` style) that preserves line breaks.
#[derive(Clone, Debug, PartialEq)]
pub struct Verse<'a>(pub(crate) Delimited<'a, Content<'a>>);

inline_kind!(
    Verse as DelimitedVerse,
    name = "verse",
    delimiter = "____",
    serialize = "inlines"
);

// The retained comment body keeps its historical `blocks` key in serialized output.
/// A delimited comment block (`////`), which is not rendered.
#[derive(Clone, Debug, PartialEq)]
pub struct DelimitedComment<'a>(pub(crate) Delimited<'a, Content<'a>>);

inline_kind!(
    DelimitedComment as DelimitedComment,
    name = "comment",
    delimiter = "////",
    serialize = "blocks"
);

/// A STEM block containing a formula in LaTeX or `AsciiMath` notation.
#[derive(Clone, Debug, PartialEq)]
pub struct StemBlock<'a>(pub(crate) Delimited<'a, StemContent<'a>>);

delimited_kind!(
    StemBlock as DelimitedStem,
    name = "stem",
    delimiter = "++++"
);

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

    /// The prepared formula text.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.0.body.content
    }

    /// The stored formula notation.
    #[must_use]
    pub fn notation(&self) -> StemNotation {
        self.0.body.notation
    }

    /// Replace protected formula text and return its previous value.
    pub fn replace_text(&mut self, text: impl Into<Cow<'a, str>>) -> Cow<'a, str> {
        let text = text.into();
        std::mem::replace(&mut self.0.body.content, text)
    }

    /// Replace the notation without translating the formula text.
    pub fn replace_notation(&mut self, notation: StemNotation) -> StemNotation {
        std::mem::replace(&mut self.0.body.notation, notation)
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

delimited_kind!(
    Table as DelimitedTable,
    name = "table",
    delimiter = "|===",
    serialize = "content"
);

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

    /// Table decoration that overrides converter defaults, if present.
    #[must_use]
    pub const fn presentation(&self) -> Option<TablePresentation> {
        self.0.body.presentation()
    }

    /// The header row, if any. A present row may be empty.
    #[must_use]
    pub fn header(&self) -> Option<&TableRow<'a>> {
        self.0.body.header.as_ref()
    }

    /// The footer row, if any. A present row may be empty.
    #[must_use]
    pub fn footer(&self) -> Option<&TableRow<'a>> {
        self.0.body.footer.as_ref()
    }

    /// Replace the header, preserving a present empty row.
    pub fn set_header(&mut self, header: Option<TableRow<'a>>) {
        self.0.body.header = header;
    }

    /// Remove the header without moving a body row into its place.
    #[must_use]
    pub fn take_header(&mut self) -> Option<TableRow<'a>> {
        self.0.body.header.take()
    }

    /// Replace the footer, preserving a present empty row.
    pub fn set_footer(&mut self, footer: Option<TableRow<'a>>) {
        self.0.body.footer = footer;
    }

    /// Remove the footer without moving a body row into its place.
    #[must_use]
    pub fn take_footer(&mut self) -> Option<TableRow<'a>> {
        self.0.body.footer.take()
    }

    /// Body rows, excluding the header and footer.
    #[must_use]
    pub fn rows(&self) -> &[TableRow<'a>] {
        &self.0.body.rows
    }

    /// Edit body rows in place. Cell positions and spans are not recalculated.
    pub fn rows_mut(&mut self) -> &mut Vec<TableRow<'a>> {
        &mut self.0.body.rows
    }

    /// Column formats in column order.
    #[must_use]
    pub fn columns(&self) -> &[ColumnFormat] {
        &self.0.body.columns
    }

    /// Edit column formats in place. Existing cell content isn't reinterpreted.
    pub fn columns_mut(&mut self) -> &mut Vec<ColumnFormat> {
        &mut self.0.body.columns
    }

    /// The span from the opening delimiter through the end.
    #[must_use]
    pub fn delimited_location(&self) -> &Location {
        &self.0.body.location
    }

    /// Replace the span from the opening delimiter through the end, without
    /// relocating cells or the enclosing block.
    pub fn set_delimited_location(&mut self, location: Location) {
        self.0.body.location = location;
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
