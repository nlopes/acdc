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
pub(crate) struct ListItem<'a> {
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
pub(crate) struct DescriptionList<'a> {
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
pub(crate) struct DescriptionListItem<'a> {
    pub(crate) terms: Vec<DescriptionListTerm<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) definition: Option<DescriptionListDefinition<'a>>,
    pub(crate) location: Location,
}

/// One authored term, with its own anchors, delimiter, and source location.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[non_exhaustive]
pub(crate) struct DescriptionListTerm<'a> {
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
pub(crate) struct DescriptionListDefinition<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) principal: Option<Content<'a>>,
    pub(crate) blocks: Vec<Block<'a>>,
    pub(crate) location: Location,
}

/// A `UnorderedList` represents an unordered list in a document.
///
/// Edit items in place with [`Self::items_mut`].
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub(crate) struct UnorderedList<'a> {
    pub(crate) title: TitleSlot<'a>,
    pub(crate) metadata: BlockMetadata<'a>,
    pub(crate) items: Vec<ListItem<'a>>,
    pub(crate) marker: Cow<'a, str>,
    pub(crate) location: Location,
}

/// An `OrderedList` represents an ordered list in a document.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub(crate) struct OrderedList<'a> {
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
pub(crate) struct CalloutList<'a> {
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
pub(crate) struct CalloutListItem<'a> {
    /// The callout reference (explicit or auto-numbered), numbered by item position.
    pub(crate) callout: CalloutMarker,
    /// Principal text - inline content that appears after the callout marker.
    pub(crate) principal: Content<'a>,
    /// Attached blocks - blocks attached via continuation (though rarely used for callouts).
    pub(crate) blocks: Vec<Block<'a>>,
    /// Source location of this item.
    pub(crate) location: Location,
}

#[cfg(test)]
impl<'a> DescriptionList<'a> {
    /// Edit items in place. Items are not renumbered and registrations are not
    /// rebuilt.
    pub(crate) fn items_mut(&mut self) -> &mut Vec<DescriptionListItem<'a>> {
        &mut self.items
    }
}

#[cfg(all(test, feature = "asg"))]
impl<'a> OrderedList<'a> {
    /// Construct a list from prepared items and retained marker spelling.
    #[must_use]
    pub(crate) fn new(
        items: Vec<ListItem<'a>>,
        marker: impl Into<Cow<'a, str>>,
        location: Location,
    ) -> Self {
        Self {
            title: TitleSlot::default(),
            metadata: BlockMetadata::default(),
            items,
            marker: marker.into(),
            location,
        }
    }
}

#[cfg(test)]
impl<'a> DescriptionList<'a> {
    /// Items in list order.
    #[must_use]
    pub(crate) fn items(&self) -> &[DescriptionListItem<'a>] {
        &self.items
    }

    /// Construct a description list from prepared entries without registering their content.
    #[must_use]
    pub(crate) fn new(items: Vec<DescriptionListItem<'a>>, location: Location) -> Self {
        Self {
            title: TitleSlot::default(),
            metadata: BlockMetadata::default(),
            items,
            location,
        }
    }
}

#[cfg(all(test, feature = "asg"))]
impl<'a> CalloutList<'a> {
    /// Construct a callout list without recomputing the supplied item numbers.
    #[must_use]
    pub(crate) fn new(items: Vec<CalloutListItem<'a>>, location: Location) -> Self {
        Self {
            title: TitleSlot::default(),
            metadata: BlockMetadata::default(),
            items,
            location,
        }
    }
}

#[cfg(all(test, feature = "asg"))]
impl<'a> ListItem<'a> {
    /// Construct a list item without deriving nesting or checklist state from its marker.
    #[must_use]
    pub(crate) fn new(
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

    /// Replace checklist state; `None` restores an ordinary list item.
    pub(crate) fn set_checked(&mut self, checked: Option<ListItemCheckedStatus>) {
        self.checked = checked;
    }
}

#[cfg(all(test, feature = "asg"))]
impl<'a> CalloutListItem<'a> {
    /// Construct an explanation with a prepared marker and number.
    #[must_use]
    pub(crate) fn new(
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
}

#[cfg(test)]
impl<'a> DescriptionListItem<'a> {
    /// Construct a group without a definition, reparsing terms, or rebuilding
    /// registrations. Add the shared definition with [`Self::with_definition`].
    #[must_use]
    pub(crate) fn new(terms: Vec<DescriptionListTerm<'a>>, location: Location) -> Self {
        Self {
            terms,
            definition: None,
            location,
        }
    }

    /// Set the shared definition.
    #[cfg(feature = "asg")]
    #[must_use]
    pub(crate) fn with_definition(mut self, definition: DescriptionListDefinition<'a>) -> Self {
        self.definition = Some(definition);
        self
    }

    /// Replace the shared definition; `None` leaves it absent.
    pub(crate) fn set_definition(&mut self, definition: Option<DescriptionListDefinition<'a>>) {
        self.definition = definition;
    }

    /// Remove the shared definition without copying its content.
    #[must_use]
    pub(crate) fn take_definition(&mut self) -> Option<DescriptionListDefinition<'a>> {
        self.definition.take()
    }
}

impl<'a> DescriptionListDefinition<'a> {
    /// Construct a definition from prepared attached blocks, without principal
    /// text. Add it with [`Self::with_principal`].
    #[must_use]
    pub(crate) fn new(blocks: Vec<Block<'a>>, location: Location) -> Self {
        Self {
            principal: None,
            blocks,
            location,
        }
    }

    /// Edit attached blocks in place. Blocks are not renested and registrations
    /// are not rebuilt.
    #[cfg(test)]
    pub(crate) fn blocks_mut(&mut self) -> &mut Vec<Block<'a>> {
        &mut self.blocks
    }
}

#[cfg(all(test, feature = "asg"))]
impl<'a> DescriptionListTerm<'a> {
    /// Construct a term with prepared content and retained delimiter spelling.
    #[must_use]
    pub(crate) fn new(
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

    /// Edit anchors in place. Registered targets are not rebuilt.
    pub(crate) fn anchors_mut(&mut self) -> &mut Vec<Anchor<'a>> {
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
        self.serialize_items(serializer, &self.items)
    }
}

impl UnorderedList<'_> {
    pub(crate) fn serialize_items<S: Serializer>(
        &self,
        serializer: S,
        items: &impl Serialize,
    ) -> Result<S::Ok, S::Error> {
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
        state.serialize_entry("items", items)?;
        state.serialize_entry("location", &self.location)?;
        state.end()
    }
}

impl Serialize for OrderedList<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        self.serialize_items(serializer, &self.items)
    }
}

impl OrderedList<'_> {
    pub(crate) fn serialize_items<S: Serializer>(
        &self,
        serializer: S,
        items: &impl Serialize,
    ) -> Result<S::Ok, S::Error> {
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
        state.serialize_entry("items", items)?;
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
        self.serialize_principal(
            serializer,
            &self.principal,
            (!self.blocks.is_empty()).then_some(&self.blocks),
        )
    }
}

impl ListItem<'_> {
    pub(crate) fn serialize_principal<S: Serializer>(
        &self,
        serializer: S,
        principal: &impl Serialize,
        blocks: Option<&impl Serialize>,
    ) -> Result<S::Ok, S::Error> {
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
        state.serialize_entry("principal", principal)?;
        if let Some(blocks) = blocks {
            state.serialize_entry("blocks", blocks)?;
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
