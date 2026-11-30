//! List types for `AsciiDoc` documents.

use std::borrow::Cow;

use super::Content;
use serde::{
    Serialize,
    ser::{SerializeMap, Serializer},
};

use super::{
    Block, anchor::Anchor, inlines::CalloutMarker, location::Location, metadata::BlockMetadata,
    title::TitleSlot,
};

pub(crate) type ListLevel = u8;

/// A `ListItemCheckedStatus` represents the checked status of a list item.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum ListItemCheckedStatus {
    Checked,
    Unchecked,
}

/// A `ListItem` represents a list item in a document.
///
/// List items have principal text (inline content immediately after the marker) and
/// optionally attached blocks (via continuation or nesting). This matches Asciidoctor's
/// AST structure where principal text renders as bare `<p>` and attached blocks render
/// with their full wrapper divs.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ListItem<'a> {
    pub(crate) level: ListLevel,
    pub(crate) marker: Cow<'a, str>,
    pub(crate) checked: Option<ListItemCheckedStatus>,
    /// Principal text - inline content that appears immediately after the list marker
    pub(crate) principal: Content<'a>,
    /// Attached blocks - blocks attached via continuation (+) or nesting
    pub(crate) blocks: Vec<Block<'a>>,
    pub(crate) location: Location,
}

/// A `DescriptionList` represents a description list in a document.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct DescriptionList<'a> {
    pub(crate) title: TitleSlot<'a>,
    pub(crate) metadata: BlockMetadata<'a>,
    pub(crate) items: Vec<DescriptionListItem<'a>>,
    pub(crate) location: Location,
}

/// An ordered group of terms that share one optional definition.
///
/// Read the shared body through [`crate::ast::DescriptionListItemRef::definition`].
///
/// ```
/// # use acdc_parser::ast::DescriptionListItemRef;
/// fn has_attached_blocks(item: DescriptionListItemRef<'_>) -> bool {
///     item.definition()
///         .is_some_and(|definition| definition.blocks().next().is_some())
/// }
/// ```
#[derive(Clone, Debug, PartialEq, Serialize)]
#[non_exhaustive]
pub struct DescriptionListItem<'a> {
    pub(crate) terms: Vec<DescriptionListTerm<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) definition: Option<DescriptionListDefinition<'a>>,
    pub(crate) location: Location,
}

/// One authored term, with its own anchors, delimiter, and source location.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[non_exhaustive]
pub struct DescriptionListTerm<'a> {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) anchors: Vec<Anchor<'a>>,
    pub(crate) content: Content<'a>,
    pub(crate) delimiter: Cow<'a, str>,
    #[serde(skip)]
    pub(crate) delimiter_location: Option<Location>,
    pub(crate) location: Location,
}

/// The single definition shared by a description item's terms.
///
/// An absent principal differs from authored text that expands to empty.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[non_exhaustive]
pub struct DescriptionListDefinition<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) principal: Option<Content<'a>>,
    pub(crate) blocks: Vec<Block<'a>>,
    pub(crate) location: Location,
}

/// A `UnorderedList` represents an unordered list in a document.
///
/// Edit items in place with [`Self::items_mut`].
///
/// ```compile_fail,E0616
/// use acdc_parser::{Location, edit::UnorderedList};
/// let mut list = UnorderedList::new(Vec::new(), "*", Location::default());
/// list.items.clear();
/// ```
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct UnorderedList<'a> {
    pub(crate) title: TitleSlot<'a>,
    pub(crate) metadata: BlockMetadata<'a>,
    pub(crate) items: Vec<ListItem<'a>>,
    pub(crate) marker: Cow<'a, str>,
    pub(crate) location: Location,
}

/// An `OrderedList` represents an ordered list in a document.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct OrderedList<'a> {
    pub(crate) title: TitleSlot<'a>,
    pub(crate) metadata: BlockMetadata<'a>,
    pub(crate) items: Vec<ListItem<'a>>,
    pub(crate) marker: Cow<'a, str>,
    pub(crate) location: Location,
}

/// A `CalloutList` represents a callout list in a document.
///
/// Callout lists are used to annotate code blocks with numbered references.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct CalloutList<'a> {
    pub(crate) title: TitleSlot<'a>,
    pub(crate) metadata: BlockMetadata<'a>,
    pub(crate) items: Vec<CalloutListItem<'a>>,
    pub(crate) location: Location,
}

/// A `CalloutListItem` represents an item in a callout list.
///
/// Unlike [`ListItem`], callout list items have a structured [`CalloutMarker`] that
/// preserves whether the original marker was explicit (`<1>`) or auto-numbered (`<.>`).
///
/// # Example
///
/// ```asciidoc
/// <1> First explanation
/// <.> Auto-numbered explanation
/// ```
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct CalloutListItem<'a> {
    /// The callout reference (explicit or auto-numbered), numbered by item position.
    pub(crate) callout: CalloutMarker,
    /// Principal text - inline content that appears after the callout marker.
    pub(crate) principal: Content<'a>,
    /// Attached blocks - blocks attached via continuation (though rarely used for callouts).
    pub(crate) blocks: Vec<Block<'a>>,
    /// Source location of this item.
    pub(crate) location: Location,
}

macro_rules! list_edits {
    ($($owner:ident, $item:ident);+ $(;)?) => {
        $(
            impl<'a> $owner<'a> {
                /// Attach metadata without interpreting the content.
                #[must_use]
                pub fn with_metadata(mut self, metadata: BlockMetadata<'a>) -> Self {
                    self.metadata = metadata;
                    self
                }

                /// The metadata, without the title or content.
                #[must_use]
                pub fn metadata(&self) -> &BlockMetadata<'a> {
                    &self.metadata
                }

                /// Edit the metadata in place. Document registrations are not updated.
                pub fn metadata_mut(&mut self) -> &mut BlockMetadata<'a> {
                    &mut self.metadata
                }

                /// The title, which may be explicitly empty.
                #[must_use]
                pub fn title(&self) -> Option<&Content<'a>> {
                    self.title.as_content()
                }

                /// The source span.
                #[must_use]
                pub fn location(&self) -> &Location {
                    &self.location
                }

                /// Replace the prepared title, including an explicitly empty value.
                pub fn set_title(&mut self, title: Option<Content<'a>>) {
                    self.title = TitleSlot::from(title);
                }

                /// Attach a prepared title without parsing or registering content.
                #[must_use]
                pub fn with_title(mut self, title: impl Into<Content<'a>>) -> Self {
                    self.set_title(Some(title.into()));
                    self
                }

                /// Remove the title, leaving it absent.
                #[must_use]
                pub fn take_title(&mut self) -> Option<Content<'a>> {
                    std::mem::take(&mut self.title).into_content()
                }

                /// Items in list order.
                #[must_use]
                pub fn items(&self) -> &[$item<'a>] {
                    &self.items
                }

                /// Edit items in place. Items are not renumbered and registrations
                /// are not rebuilt.
                pub fn items_mut(&mut self) -> &mut Vec<$item<'a>> {
                    &mut self.items
                }

                /// Replace the list span without relocating items or their attached blocks.
                pub fn set_location(&mut self, location: Location) {
                    self.location = location;
                }
            }
        )+
    };
}

list_edits!(
    UnorderedList, ListItem;
    OrderedList, ListItem;
    CalloutList, CalloutListItem;
    DescriptionList, DescriptionListItem;
);

macro_rules! marked_lists {
    ($($name:ident),+ $(,)?) => {
        $(
            impl<'a> $name<'a> {
                /// Construct a list from prepared items and retained marker spelling.
                #[must_use]
                pub fn new(items: Vec<ListItem<'a>>, marker: impl Into<Cow<'a, str>>, location: Location) -> Self {
                    let marker = marker.into();
                    Self {
                        title: TitleSlot::default(),
                        metadata: BlockMetadata::default(),
                        items,
                        marker: marker.into(),
                        location,
                    }
                }

                /// The marker spelling, such as `*` or `.`.
                #[must_use]
                pub fn marker(&self) -> &str {
                    &self.marker
                }

                /// Replace marker spelling without changing item markers, levels or numbering.
                pub fn replace_marker(&mut self, marker: impl Into<Cow<'a, str>>) -> Cow<'a, str> {
                    let marker = marker.into();
                    std::mem::replace(&mut self.marker, marker)
                }
            }
        )+
    };
}

marked_lists!(UnorderedList, OrderedList);

impl<'a> DescriptionList<'a> {
    /// Construct a description list from prepared entries without registering their content.
    #[must_use]
    pub fn new(items: Vec<DescriptionListItem<'a>>, location: Location) -> Self {
        Self {
            title: TitleSlot::default(),
            metadata: BlockMetadata::default(),
            items,
            location,
        }
    }
}

impl<'a> CalloutList<'a> {
    /// Construct a callout list without recomputing the supplied item numbers.
    #[must_use]
    pub fn new(items: Vec<CalloutListItem<'a>>, location: Location) -> Self {
        Self {
            title: TitleSlot::default(),
            metadata: BlockMetadata::default(),
            items,
            location,
        }
    }
}

macro_rules! item_content_edits {
    ($($owner:ident, $principal:ident, $blocks:ident);+ $(;)?) => {
        $(
            impl<'a> $owner<'a> {
                /// The item's principal text.
                #[must_use]
                pub fn principal(&self) -> &Content<'a> {
                    &self.$principal
                }

                /// Edit the principal text in place. Registrations are not rebuilt.
                pub fn principal_mut(&mut self) -> &mut Content<'a> {
                    &mut self.$principal
                }

                /// Attached blocks in content order.
                #[must_use]
                pub fn blocks(&self) -> &[Block<'a>] {
                    &self.$blocks
                }

                /// Edit attached blocks in place. Blocks are not renested and
                /// registrations are not rebuilt.
                pub fn blocks_mut(&mut self) -> &mut Vec<Block<'a>> {
                    &mut self.$blocks
                }

                /// Replace the item span without relocating its content, markers or anchors.
                pub fn set_location(&mut self, location: Location) {
                    self.location = location;
                }
            }
        )+
    };
}

item_content_edits!(
    ListItem, principal, blocks;
    CalloutListItem, principal, blocks;
);

impl<'a> ListItem<'a> {
    /// The nesting level.
    #[must_use]
    pub fn level(&self) -> u8 {
        self.level
    }

    /// The marker text, such as `*` or `.`.
    #[must_use]
    pub fn marker(&self) -> &str {
        &self.marker
    }

    /// The checklist state, if this is a checklist item.
    #[must_use]
    pub fn checked(&self) -> Option<ListItemCheckedStatus> {
        self.checked
    }

    /// The source span.
    #[must_use]
    pub fn location(&self) -> &Location {
        &self.location
    }

    /// Construct a list item without deriving nesting or checklist state from its marker.
    #[must_use]
    pub fn new(
        principal: impl Into<Content<'a>>,
        level: ListLevel,
        marker: impl Into<Cow<'a, str>>,
        location: Location,
    ) -> Self {
        let marker = marker.into();
        let principal = principal.into();
        Self {
            principal,
            level,
            marker,
            checked: None,
            blocks: Vec::new(),
            location,
        }
    }

    /// Replace the retained level without moving or renesting attached blocks.
    pub fn set_level(&mut self, level: ListLevel) {
        self.level = level;
    }

    /// Replace marker spelling without deriving a new level or checklist state.
    pub fn replace_marker(&mut self, marker: impl Into<Cow<'a, str>>) -> Cow<'a, str> {
        let marker = marker.into();
        std::mem::replace(&mut self.marker, marker)
    }

    /// Replace checklist state; `None` restores an ordinary list item.
    pub fn set_checked(&mut self, checked: Option<ListItemCheckedStatus>) {
        self.checked = checked;
    }
}

impl<'a> CalloutListItem<'a> {
    /// The callout this item explains.
    #[must_use]
    pub fn callout(&self) -> &CalloutMarker {
        &self.callout
    }

    /// The source span.
    #[must_use]
    pub fn location(&self) -> &Location {
        &self.location
    }

    /// Construct an explanation with a prepared marker and number.
    #[must_use]
    pub fn new(
        callout: CalloutMarker,
        principal: impl Into<Content<'a>>,
        location: Location,
    ) -> Self {
        let principal = principal.into();
        Self {
            callout,
            principal,
            blocks: Vec::new(),
            location,
        }
    }

    /// Replace the prepared marker without changing other items or source-code references.
    pub fn replace_callout(&mut self, callout: CalloutMarker) -> CalloutMarker {
        std::mem::replace(&mut self.callout, callout)
    }
}

impl<'a> DescriptionListItem<'a> {
    /// The definition, if any.
    #[must_use]
    pub fn definition(&self) -> Option<&DescriptionListDefinition<'a>> {
        self.definition.as_ref()
    }

    /// The source span.
    #[must_use]
    pub fn location(&self) -> &Location {
        &self.location
    }

    /// Construct a group without a definition, reparsing terms, or rebuilding
    /// registrations. Add the shared definition with [`Self::with_definition`].
    #[must_use]
    pub fn new(terms: Vec<DescriptionListTerm<'a>>, location: Location) -> Self {
        Self {
            terms,
            definition: None,
            location,
        }
    }

    /// Set the shared definition.
    #[must_use]
    pub fn with_definition(mut self, definition: DescriptionListDefinition<'a>) -> Self {
        self.definition = Some(definition);
        self
    }

    /// Terms in source order. They share one definition.
    #[must_use]
    pub fn terms(&self) -> &[DescriptionListTerm<'a>] {
        &self.terms
    }

    /// Edit terms in place without changing the shared definition.
    pub fn terms_mut(&mut self) -> &mut Vec<DescriptionListTerm<'a>> {
        &mut self.terms
    }

    /// Replace the shared definition; `None` leaves it absent.
    pub fn set_definition(&mut self, definition: Option<DescriptionListDefinition<'a>>) {
        self.definition = definition;
    }

    /// Remove the shared definition without copying its content.
    #[must_use]
    pub fn take_definition(&mut self) -> Option<DescriptionListDefinition<'a>> {
        self.definition.take()
    }

    /// Replace the group span without relocating terms or the definition.
    pub fn set_location(&mut self, location: Location) {
        self.location = location;
    }
}

impl<'a> DescriptionListDefinition<'a> {
    /// Text on the term's line or the next, if any.
    #[must_use]
    pub fn principal(&self) -> Option<&Content<'a>> {
        self.principal.as_ref()
    }

    /// The source span.
    #[must_use]
    pub fn location(&self) -> &Location {
        &self.location
    }

    /// Construct a definition from prepared attached blocks, without principal
    /// text. Add it with [`Self::with_principal`].
    #[must_use]
    pub fn new(blocks: Vec<Block<'a>>, location: Location) -> Self {
        Self {
            principal: None,
            blocks,
            location,
        }
    }

    /// Set the principal text, which may be explicitly empty.
    #[must_use]
    pub fn with_principal(mut self, principal: impl Into<Content<'a>>) -> Self {
        self.principal = Some(principal.into());
        self
    }

    /// Replace principal content, preserving absent versus explicitly empty content.
    pub fn set_principal(&mut self, principal: Option<Content<'a>>) {
        self.principal = principal;
    }

    /// Remove the principal without copying its content.
    #[must_use]
    pub fn take_principal(&mut self) -> Option<Content<'a>> {
        self.principal.take()
    }

    /// Attached blocks in content order.
    #[must_use]
    pub fn blocks(&self) -> &[Block<'a>] {
        &self.blocks
    }

    /// Edit attached blocks in place. Blocks are not renested and registrations
    /// are not rebuilt.
    pub fn blocks_mut(&mut self) -> &mut Vec<Block<'a>> {
        &mut self.blocks
    }

    /// Replace the definition span without relocating its content.
    pub fn set_location(&mut self, location: Location) {
        self.location = location;
    }
}

impl<'a> DescriptionListTerm<'a> {
    /// The term delimiter, such as `::`.
    #[must_use]
    pub fn delimiter(&self) -> &str {
        &self.delimiter
    }

    /// The delimiter's source span, if known.
    #[must_use]
    pub fn delimiter_location(&self) -> Option<&Location> {
        self.delimiter_location.as_ref()
    }

    /// The source span.
    #[must_use]
    pub fn location(&self) -> &Location {
        &self.location
    }

    /// Construct a term with prepared content and retained delimiter spelling.
    #[must_use]
    pub fn new(
        term: impl Into<Content<'a>>,
        delimiter: impl Into<Cow<'a, str>>,
        location: Location,
    ) -> Self {
        let delimiter = delimiter.into();
        let term = term.into();
        Self {
            content: term,
            delimiter,
            location,
            anchors: Vec::new(),
            delimiter_location: None,
        }
    }

    /// The term text.
    #[must_use]
    pub fn content(&self) -> &Content<'a> {
        &self.content
    }

    /// Edit the term text in place. Anchor and reference registrations are not
    /// rebuilt.
    pub fn content_mut(&mut self) -> &mut Content<'a> {
        &mut self.content
    }

    /// Replace the term span without relocating its content or anchors.
    pub fn set_location(&mut self, location: Location) {
        self.location = location;
    }

    /// Replace delimiter spelling without relocating its span or reparsing the entry.
    pub fn replace_delimiter(&mut self, delimiter: impl Into<Cow<'a, str>>) -> Cow<'a, str> {
        let delimiter = delimiter.into();
        std::mem::replace(&mut self.delimiter, delimiter)
    }

    /// Replace the delimiter span without relocating term or principal content.
    pub fn set_delimiter_location(&mut self, location: Option<Location>) {
        self.delimiter_location = location;
    }

    /// Anchors in source order.
    #[must_use]
    pub fn anchors(&self) -> &[Anchor<'a>] {
        &self.anchors
    }

    /// Edit anchors in place. Registered targets are not rebuilt.
    pub fn anchors_mut(&mut self) -> &mut Vec<Anchor<'a>> {
        &mut self.anchors
    }
}

// =============================================================================
// Serialization
// =============================================================================

impl Serialize for UnorderedList<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut state = serializer.serialize_map(None)?;
        state.serialize_entry("name", "list")?;
        state.serialize_entry("type", "block")?;
        state.serialize_entry("variant", "unordered")?;
        state.serialize_entry("marker", &self.marker)?;
        if self.title.is_present() {
            state.serialize_entry("title", &self.title)?;
        }
        if !self.metadata.is_empty_for_serialization() {
            state.serialize_entry("metadata", &self.metadata)?;
        }
        state.serialize_entry("items", &self.items)?;
        state.serialize_entry("location", &self.location)?;
        state.end()
    }
}

impl Serialize for OrderedList<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut state = serializer.serialize_map(None)?;
        state.serialize_entry("name", "list")?;
        state.serialize_entry("type", "block")?;
        state.serialize_entry("variant", "ordered")?;
        state.serialize_entry("marker", &self.marker)?;
        if self.title.is_present() {
            state.serialize_entry("title", &self.title)?;
        }
        if !self.metadata.is_empty_for_serialization() {
            state.serialize_entry("metadata", &self.metadata)?;
        }
        state.serialize_entry("items", &self.items)?;
        state.serialize_entry("location", &self.location)?;
        state.end()
    }
}

impl Serialize for CalloutList<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut state = serializer.serialize_map(None)?;
        state.serialize_entry("name", "list")?;
        state.serialize_entry("type", "block")?;
        state.serialize_entry("variant", "callout")?;
        if self.title.is_present() {
            state.serialize_entry("title", &self.title)?;
        }
        if !self.metadata.is_empty_for_serialization() {
            state.serialize_entry("metadata", &self.metadata)?;
        }
        state.serialize_entry("items", &self.items)?;
        state.serialize_entry("location", &self.location)?;
        state.end()
    }
}

impl Serialize for DescriptionList<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut state = serializer.serialize_map(None)?;
        state.serialize_entry("name", "dlist")?;
        state.serialize_entry("type", "block")?;
        if self.title.is_present() {
            state.serialize_entry("title", &self.title)?;
        }
        if !self.metadata.is_empty_for_serialization() {
            state.serialize_entry("metadata", &self.metadata)?;
        }
        state.serialize_entry("items", &self.items)?;
        state.serialize_entry("location", &self.location)?;
        state.end()
    }
}

impl Serialize for ListItem<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut state = serializer.serialize_map(None)?;
        state.serialize_entry("name", "listItem")?;
        state.serialize_entry("type", "block")?;
        state.serialize_entry("marker", &self.marker)?;
        if let Some(checked) = &self.checked {
            state.serialize_entry("checked", checked)?;
        }
        // The TCK doesn't contain level information for list items, so we don't serialize
        // it.
        //
        // Uncomment the line below if level information is added in the future.
        //
        // state.serialize_entry("level", &self.level)?;
        state.serialize_entry("principal", &self.principal)?;
        if !self.blocks.is_empty() {
            state.serialize_entry("blocks", &self.blocks)?;
        }
        state.serialize_entry("location", &self.location)?;
        state.end()
    }
}

impl Serialize for ListItemCheckedStatus {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match &self {
            ListItemCheckedStatus::Checked => serializer.serialize_bool(true),
            ListItemCheckedStatus::Unchecked => serializer.serialize_bool(false),
        }
    }
}

impl Serialize for CalloutListItem<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut state = serializer.serialize_map(None)?;
        state.serialize_entry("name", "listItem")?;
        state.serialize_entry("type", "block")?;
        state.serialize_entry("callout", &self.callout)?;
        state.serialize_entry("principal", &self.principal)?;
        if !self.blocks.is_empty() {
            state.serialize_entry("blocks", &self.blocks)?;
        }
        state.serialize_entry("location", &self.location)?;
        state.end()
    }
}
