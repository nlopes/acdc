//! Block metadata types for `AsciiDoc` documents.

use std::{
    borrow::Cow,
    collections::BTreeMap,
    ops::{Deref, DerefMut},
    sync::LazyLock,
};

use serde::Serialize;

use crate::{CompatibilityMode, TokenAssignment};

use super::{
    Block,
    anchor::Anchor,
    attributes::{AttributeValue, ElementAttributes},
    caption::Caption,
    content::Content,
    location::Location,
    substitution::SubstitutionSpec,
};

/// Order in the expanded input, independent of remapped source locations.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct AttributePosition {
    pub(crate) list_start: usize,
    pub(crate) slot: usize,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct AttributePositions<'a> {
    pub(crate) first: Option<AttributePosition>,
    pub(crate) named: BTreeMap<&'a str, AttributePosition>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct PositionalAttribute<'a> {
    pub(crate) position: Option<AttributePosition>,
    pub(crate) value: &'a str,
    pub(crate) quoted_empty: bool,
    pub(crate) location: Option<Location>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct BlockPrefixEvents<'a>(Vec<Block<'a>>);

impl<'a> BlockPrefixEvents<'a> {
    pub(crate) fn into_blocks(self) -> Vec<Block<'a>> {
        self.0
    }
}

/// A `BlockMetadata` represents the metadata of a block in a document.
///
/// Equality includes the values and empty slots of positional attributes, but not
/// their source locations. The block's own location still participates.
///
/// Most blocks have no metadata. Share a read-only default until a field is
/// written, then give that block its own storage.
#[derive(Clone, Default)]
pub(crate) struct BlockMetadata<'a>(Option<Box<BlockMetadataFields<'a>>>);

impl<'a> Deref for BlockMetadata<'a> {
    type Target = BlockMetadataFields<'a>;

    fn deref(&self) -> &Self::Target {
        static EMPTY: LazyLock<BlockMetadataFields<'static>> =
            LazyLock::new(BlockMetadataFields::default);
        match &self.0 {
            Some(fields) => fields,
            None => &EMPTY,
        }
    }
}

impl DerefMut for BlockMetadata<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.0.get_or_insert_with(Default::default)
    }
}

impl std::fmt::Debug for BlockMetadata<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.deref().fmt(formatter)
    }
}

impl Serialize for BlockMetadata<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.deref().serialize(serializer)
    }
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename = "BlockMetadata")]
pub(crate) struct BlockMetadataFields<'a> {
    /// Discard this media block after retaining any preceding attribute entries.
    #[serde(skip)]
    pub(crate) drop_line: bool,
    #[serde(skip)]
    pub(crate) source_context: Option<std::sync::Arc<crate::extensions::SourceContext<'a>>>,
    #[serde(skip)]
    pub(crate) attribute_positions: Option<Box<AttributePositions<'a>>>,
    // Store uncommon parser events separately to keep each block's metadata small.
    #[serde(skip)]
    pub(crate) prefix_events: Option<Box<BlockPrefixEvents<'a>>>,
    /// Caption behavior resolved from the document attributes in effect at this block's
    /// source position, and the ordinal assigned to it. `None` means caller-built metadata
    /// or a block that takes no caption.
    #[serde(
        skip_serializing_if = "caption_has_no_content",
        serialize_with = "serialize_caption_content"
    )]
    pub caption: Option<Caption<'a>>,
    #[serde(skip)]
    pub(crate) alt_source: Option<Box<super::content::PendingContentAttribute<'a>>>,
    #[serde(skip)]
    pub(crate) first_source: Option<Box<super::content::PendingContentAttribute<'a>>>,
    #[serde(
        default,
        skip_serializing_if = "ElementAttributes::is_empty",
        serialize_with = "serialize_block_attributes"
    )]
    pub(crate) attributes: ElementAttributes<'a>,
    /// Explicit reference label, interpreted independently of the block body.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reftext: Option<Content<'a>>,
    #[serde(skip)]
    // Key into parser-owned input, cleared before returning the AST.
    pub(crate) reftext_source: Option<usize>,
    /// Parser working slots, consumed as attributes are routed to their block context.
    #[serde(default, skip_serializing)]
    pub(crate) positional_attributes: Vec<PositionalAttribute<'a>>,
    // Preserve the original slots before routing consumes working slots.
    #[serde(skip)]
    pub(crate) retained_positional_attributes: Option<Vec<PositionalAttribute<'a>>>,
    #[serde(default, skip_serializing_if = "TokenAssignment::is_absent")]
    pub roles: TokenAssignment<'a>,
    #[serde(default, skip_serializing_if = "TokenAssignment::is_absent")]
    pub options: TokenAssignment<'a>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<Cow<'a, str>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<Box<Anchor<'a>>>,
    #[serde(flatten)]
    pub(crate) extra: Option<Box<AdditionalMetadata<'a>>>,
    #[serde(skip)]
    pub location: Option<Location>,
}

/// Most attribute lists only supply a style, positional slots, or roles.
#[derive(Clone, Debug, Default, Serialize)]
pub(crate) struct AdditionalMetadata<'a> {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub anchors: Vec<Anchor<'a>>,
    /// Substitution settings for block content, available in every build.
    ///
    /// - `None` uses block defaults such as `Substitution::VERBATIM` for
    ///   listings and literals or `Substitution::NORMAL` for paragraphs.
    /// - `Some(Source(entries))`: Preserve authored entries; resolve against block defaults as needed
    /// - `Some(Explicit([]))`: No substitutions (equivalent to `subs=none`)
    /// - `Some(Explicit(list))`: Use the explicit list of substitutions
    /// - `Some(Modifiers(ops))`: Apply modifier operations to block-type defaults
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub substitutions: Option<SubstitutionSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribution: Option<Content<'a>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub citetitle: Option<Content<'a>>,
}

impl<'a> Deref for BlockMetadataFields<'a> {
    type Target = AdditionalMetadata<'a>;

    fn deref(&self) -> &Self::Target {
        static EMPTY: LazyLock<AdditionalMetadata<'static>> =
            LazyLock::new(AdditionalMetadata::default);
        match &self.extra {
            Some(extra) => extra,
            None => &EMPTY,
        }
    }
}

impl DerefMut for BlockMetadataFields<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.extra.get_or_insert_with(Default::default)
    }
}

impl PartialEq for BlockMetadata<'_> {
    fn eq(&self, other: &Self) -> bool {
        let BlockMetadataFields {
            drop_line: _,
            source_context: _,
            attribute_positions: _,
            prefix_events,
            caption,
            alt_source: _,
            first_source: _,
            attributes,
            reftext,
            reftext_source: _,
            positional_attributes: _,
            retained_positional_attributes: _,
            roles,
            options,
            style,
            id,
            extra: _,
            location,
        } = &**self;
        let AdditionalMetadata {
            anchors,
            substitutions,
            attribution,
            citetitle,
        } = &***self;
        prefix_events == &other.prefix_events
            && caption == &other.caption
            && attributes == &other.attributes
            && reftext == &other.reftext
            && roles == &other.roles
            && options == &other.options
            && style == &other.style
            && id == &other.id
            && anchors == &other.anchors
            && substitutions == &other.substitutions
            && attribution == &other.attribution
            && citetitle == &other.citetitle
            && location == &other.location
            && self
                .positional_attributes()
                .eq(other.positional_attributes())
    }
}

impl<'a> BlockMetadata<'a> {
    pub(crate) const EMPTY: &'static BlockMetadata<'static> = &BlockMetadata(None);

    pub(crate) fn is_default(&self) -> bool {
        self.0.is_none()
    }

    /// Visit existing fields without allocating metadata for a bare block.
    pub(crate) fn existing_mut(&mut self) -> Option<&mut BlockMetadataFields<'a>> {
        self.0.as_deref_mut()
    }

    pub(crate) fn into_fields(self) -> BlockMetadataFields<'a> {
        self.0
            .map_or_else(BlockMetadataFields::default, |fields| *fields)
    }

    /// Explicit caption content, independent of generated labels and counters.
    #[must_use]
    pub(crate) fn caption_content(&self) -> Option<&super::Content<'a>> {
        match &self.caption {
            Some(Caption::CustomContent(content)) => Some(content),
            _ => None,
        }
    }

    /// Create a new block metadata with default values.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// The selected explicit ID, otherwise the last retained block anchor.
    pub(crate) fn id_anchor(&self) -> Option<&Anchor<'a>> {
        let fields = self.0.as_ref()?;
        fields.id.as_deref().or_else(|| fields.anchors.last())
    }

    pub(crate) fn heading_anchor(&self) -> Option<&Anchor<'a>> {
        self.id_anchor()
    }

    /// Replace scalar attributes without shadowing dedicated metadata.
    ///
    /// # Errors
    /// Rejects identity, roles, options, style, title, caption, reference text,
    /// substitutions, attribution, and citation title. Aliases are checked too.
    #[cfg(all(test, feature = "asg"))]
    pub(crate) fn with_attributes(
        mut self,
        attributes: ElementAttributes<'a>,
    ) -> Result<Self, ReservedAttribute> {
        self.set_attributes(attributes)?;
        Ok(self)
    }

    /// Set a scalar attribute.
    ///
    /// # Errors
    /// Rejects identity, roles, options, style, title, caption, reference text,
    /// substitutions, attribution, and citation title, including aliases. Use the
    /// dedicated fields instead.
    #[cfg(test)]
    pub(crate) fn set_attribute(
        &mut self,
        name: Cow<'a, str>,
        value: AttributeValue<'a>,
    ) -> Result<(), ReservedAttribute> {
        check_attribute_name(&name, BLOCK_DEDICATED_ATTRIBUTES)?;
        self.attributes.set(name, value);
        Ok(())
    }

    /// Remove a scalar attribute.
    ///
    /// # Errors
    /// Rejects the dedicated names listed by [`Self::set_attribute`].
    #[cfg(all(test, feature = "asg"))]
    pub(crate) fn remove_attribute(
        &mut self,
        name: &str,
    ) -> Result<Option<AttributeValue<'a>>, ReservedAttribute> {
        check_attribute_name(name, BLOCK_DEDICATED_ATTRIBUTES)?;
        Ok(self.attributes.remove(name))
    }

    /// Replace scalar attributes after validating the complete map.
    ///
    /// # Errors
    /// Rejects the dedicated names listed by [`Self::set_attribute`]. On error,
    /// the metadata stays unchanged.
    #[cfg(all(test, feature = "asg"))]
    pub(crate) fn set_attributes(
        &mut self,
        attributes: ElementAttributes<'a>,
    ) -> Result<(), ReservedAttribute> {
        Self::validate_attribute_map(&attributes, &[])?;
        self.attributes = attributes;
        Ok(())
    }

    pub(crate) fn validate_attributes(&self, dedicated: &[&str]) -> Result<(), ReservedAttribute> {
        Self::validate_attribute_map(&self.attributes, dedicated)
    }

    fn validate_attribute_map(
        attributes: &ElementAttributes<'_>,
        dedicated: &[&str],
    ) -> Result<(), ReservedAttribute> {
        for (name, _) in attributes.iter() {
            check_attribute_name(name, BLOCK_DEDICATED_ATTRIBUTES)?;
            check_attribute_name(name, dedicated)?;
        }
        Ok(())
    }

    /// Set prepared roles, including an explicit empty assignment.
    #[cfg(all(test, feature = "asg"))]
    #[must_use]
    pub(crate) fn with_roles(mut self, roles: impl Into<TokenAssignment<'a>>) -> Self {
        self.roles = roles.into();
        self
    }

    /// Set the style.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn with_style(mut self, style: impl Into<Cow<'a, str>>) -> Self {
        self.style = Some(style.into());
        self
    }

    /// Set the block style, returning the previous one like [`Option::replace`].
    #[cfg(test)]
    pub(crate) fn replace_style(&mut self, style: impl Into<Cow<'a, str>>) -> Option<Cow<'a, str>> {
        self.style.replace(style.into())
    }

    /// Set the ID.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn with_id(mut self, id: Option<Anchor<'a>>) -> Self {
        self.id = id.map(Box::new);
        self
    }

    /// Return a non-empty retained positional attribute by its zero-based slot.
    ///
    /// Returns `None` when the slot is empty or absent. See
    /// [`Self::positional_attributes`] for ordering, substitution, and merge behavior.
    #[must_use]
    pub(crate) fn positional_attribute(&self, index: usize) -> Option<&'a str> {
        self.raw_positional_attributes()
            .get(index)
            .map(|attribute| attribute.value)
            .filter(|value| !value.is_empty())
    }

    /// Iterate over retained positional slots after the first attribute-list entry.
    ///
    /// The first entry is usually a block style, or alt text or a poster in a media
    /// macro. It is excluded even when parsing consumes or clears `style`.
    ///
    /// For block attribute lists, surrounding quotes are removed and document-attribute
    /// references are expanded; inline markup remains literal. Empty strings (quoted
    /// or unquoted) and gaps before later positional values yield `None`. For example,
    /// `[tikz,target=x,svg]` yields `[None, Some("svg")]`; trailing named attributes do
    /// not extend the iterator.
    /// Consecutive lists merge by slot. Named entries leave earlier positional values
    /// intact. Asciidoctor mode lets an empty position clear an earlier value; Draft
    /// keeps the earlier value. Earlier trailing slots remain in both modes.
    ///
    /// Values remain available after context-specific routing. This positional view
    /// is not added to JSON. Markdown fence languages do not add positional slots.
    ///
    /// This is a snapshot of the parsed, merged slots. Changing `attributes`
    /// or `style` afterward does not update it. For example, after parsing
    /// `[source,rust]`, setting the named `language` attribute to `python` leaves
    /// positional slot 0 as `Some("rust")`. Metadata created with [`Self::new`] or
    /// [`Self::default`] has no positional slots; setting attributes does not add them.
    pub(crate) fn positional_attributes(
        &self,
    ) -> impl ExactSizeIterator<Item = Option<&'a str>> + '_ {
        self.raw_positional_attributes()
            .iter()
            .map(|attribute| (!attribute.value.is_empty()).then_some(attribute.value))
    }

    pub(crate) fn raw_positional_attributes(&self) -> &[PositionalAttribute<'a>] {
        self.retained_positional_attributes
            .as_deref()
            .unwrap_or(&self.positional_attributes)
    }

    fn retain_positional_attributes(&mut self) {
        let fields = &mut **self;
        fields
            .retained_positional_attributes
            .get_or_insert_with(|| fields.positional_attributes.clone());
    }

    pub(crate) fn take_next_positional_attribute(&mut self) -> Option<PositionalAttribute<'a>> {
        self.0.as_ref()?;
        self.retain_positional_attributes();
        if self.positional_attributes.is_empty() {
            None
        } else {
            Some(self.positional_attributes.remove(0))
        }
    }

    pub(crate) fn move_positional_attributes_to_attributes(&mut self) {
        let Some(fields) = self.existing_mut() else {
            return;
        };
        let positional_attributes = std::mem::take(&mut fields.positional_attributes);
        if fields.style.as_deref() != Some("source") {
            for attribute in &positional_attributes {
                if !attribute.value.is_empty() {
                    fields.attributes.insert_if_absent(
                        std::borrow::Cow::Borrowed(attribute.value),
                        AttributeValue::None,
                    );
                }
            }
        }
        // Moving at finalization avoids cloning slots that routing did not consume.
        if fields.retained_positional_attributes.is_none() {
            fields.retained_positional_attributes = Some(positional_attributes);
        }
    }

    pub(crate) fn needs_ordering(&self) -> bool {
        self.drop_line || self.has_prefix_events()
    }

    pub(crate) fn has_prefix_events(&self) -> bool {
        self.prefix_events.is_some()
    }

    pub(crate) fn push_prefix_event(&mut self, block: Block<'a>) {
        self.prefix_events
            .get_or_insert_with(Default::default)
            .0
            .push(block);
    }

    pub(crate) fn take_prefix_events(&mut self) -> Vec<Block<'a>> {
        self.existing_mut()
            .and_then(|fields| fields.prefix_events.take())
            .map_or_else(Vec::new, |events| events.0)
    }

    pub(crate) fn append_prefix_events(&mut self, mut events: Vec<Block<'a>>) {
        if events.is_empty() {
            return;
        }
        self.prefix_events
            .get_or_insert_with(Default::default)
            .0
            .append(&mut events);
    }

    pub(crate) fn overlay_positional_attributes(
        &mut self,
        other: &BlockMetadata<'a>,
        mode: CompatibilityMode,
    ) {
        if self.retained_positional_attributes.is_some()
            || other.retained_positional_attributes.is_some()
        {
            self.retain_positional_attributes();
            if let Some(retained) = &mut self.retained_positional_attributes {
                overlay_positional_slots(retained, other.raw_positional_attributes(), mode);
            }
        }
        overlay_positional_slots(
            &mut self.positional_attributes,
            &other.positional_attributes,
            mode,
        );
    }

    /// Whether this metadata serializes to nothing.
    ///
    /// This gates `skip_serializing_if` on every block's `metadata` field, so it covers only
    /// the serialized fields. Only authored caption content is serialized; generated
    /// caption labels and ordinals do not make metadata nonempty.
    #[must_use]
    pub(crate) fn is_empty_for_serialization(&self) -> bool {
        if self.0.is_none() {
            return true;
        }
        self.roles.is_absent()
            && self.options.is_absent()
            && self.style.is_none()
            && self.id.is_none()
            && self.anchors.is_empty()
            && self.attributes.is_empty()
            && self.reftext.is_none()
            && self.substitutions.is_none()
            && caption_has_no_content(&self.caption)
            && self.attribution.is_none()
            && self.citetitle.is_none()
    }
}

/// Attribute names stored in dedicated block metadata fields, in addition to the
/// identity, role, and option names that every element reserves.
const BLOCK_DEDICATED_ATTRIBUTES: &[&str] = &[
    "style",
    "title",
    "caption",
    "reftext",
    "subs",
    "attribution",
    "citetitle",
];

fn overlay_positional_slots<'a>(
    destination: &mut Vec<PositionalAttribute<'a>>,
    source: &[PositionalAttribute<'a>],
    mode: CompatibilityMode,
) {
    if destination.len() < source.len() {
        // A source block often keeps just its language. Each spare slot
        // would also keep space for a full source location.
        destination.reserve_exact(source.len() - destination.len());
        destination.resize(source.len(), PositionalAttribute::default());
    }
    for (destination, attribute) in destination.iter_mut().zip(source) {
        if (attribute.position.is_some() || !attribute.value.is_empty())
            && (mode == CompatibilityMode::Asciidoctor || !attribute.value.is_empty())
        {
            destination.clone_from(attribute);
        }
    }
}

fn serialize_block_attributes<S: serde::Serializer>(
    attributes: &ElementAttributes<'_>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    BlockMetadata::validate_attribute_map(attributes, &[]).map_err(serde::ser::Error::custom)?;
    attributes.serialize(serializer)
}

#[expect(clippy::ref_option, reason = "Serde passes a reference to the field")]
fn caption_has_no_content(caption: &Option<Caption<'_>>) -> bool {
    !matches!(caption, Some(Caption::CustomContent(_)))
}

#[expect(clippy::ref_option, reason = "Serde passes a reference to the field")]
fn serialize_caption_content<S: serde::Serializer>(
    caption: &Option<Caption<'_>>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    if let Some(Caption::CustomContent(content)) = caption {
        content.serialize(serializer)
    } else {
        serializer.serialize_none()
    }
}

/// An element ID and the source that supplied it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[non_exhaustive]
pub(crate) struct ElementId<'a> {
    #[serde(skip)]
    pub(crate) origin: super::DefinitionOrigin<'a>,
    pub id: Cow<'a, str>,
    #[serde(skip_serializing_if = "Location::is_unknown")]
    pub location: Location,
}

impl<'a> ElementId<'a> {
    /// Create an ID at its source location.
    #[must_use]
    pub(crate) fn new(id: impl Into<Cow<'a, str>>, location: Location) -> Self {
        let id = id.into();
        Self {
            id,
            location,
            origin: super::DefinitionOrigin::default(),
        }
    }
}

/// Identity and roles shared by inline elements.
///
/// Content and macro-specific attributes belong to the owning node.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[non_exhaustive]
pub(crate) struct InlineMetadata<'a> {
    #[serde(skip_serializing_if = "TokenAssignment::is_absent")]
    pub roles: TokenAssignment<'a>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<Box<ElementId<'a>>>,
}

impl InlineMetadata<'_> {
    pub(crate) fn is_empty(&self) -> bool {
        self.roles.is_absent() && self.id.is_none()
    }
}

/// An attribute name belongs to a dedicated field.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("attribute `{name}` has a dedicated field")]
pub(crate) struct ReservedAttribute {
    /// The rejected attribute name, including any alias used by the caller.
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct MacroAttributes<'a> {
    pub(crate) attributes: ElementAttributes<'a>,
    pub(crate) options: TokenAssignment<'a>,
}

impl MacroAttributes<'_> {
    pub(crate) fn is_empty(&self) -> bool {
        self.attributes.is_empty() && self.options.is_absent()
    }
}

#[cfg(test)]
impl<'a> MacroAttributes<'a> {
    pub(crate) fn set(
        &mut self,
        name: Cow<'a, str>,
        value: AttributeValue<'a>,
        reserved: &[&str],
    ) -> Result<(), ReservedAttribute> {
        check_attribute_name(&name, reserved)?;
        self.attributes.set(name, value);
        Ok(())
    }

    pub(crate) fn remove(
        &mut self,
        name: &str,
        reserved: &[&str],
    ) -> Result<Option<AttributeValue<'a>>, ReservedAttribute> {
        check_attribute_name(name, reserved)?;
        Ok(self.attributes.remove(name))
    }
}

fn check_attribute_name(name: &str, reserved: &[&str]) -> Result<(), ReservedAttribute> {
    let canonical = super::attributes::canonical_attribute_name(name);
    if matches!(canonical, "id" | "role" | "opts") || reserved.contains(&canonical) {
        Err(ReservedAttribute {
            name: name.to_owned(),
        })
    } else {
        Ok(())
    }
}

#[derive(Serialize)]
pub(super) struct InlineMetadataView<'node, 'a> {
    #[serde(skip_serializing_if = "ElementAttributes::is_empty")]
    pub(crate) attributes: &'node ElementAttributes<'a>,
    #[serde(skip_serializing_if = "TokenAssignment::is_absent")]
    pub(crate) roles: &'node TokenAssignment<'a>,
    #[serde(skip_serializing_if = "TokenAssignment::is_absent")]
    pub(crate) options: &'node TokenAssignment<'a>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) id: Option<&'node ElementId<'a>>,
}

/// Metadata edits that keep a block's derived state in step. Only unit tests
/// edit metadata through a guard.
#[cfg(test)]
pub(super) mod guard {
    use std::borrow::Cow;

    use super::BlockMetadata;
    use crate::model::{Block, Content, Section, SectionKind, StemContent, TableContent};

    /// Mutable access to the metadata of a block that derives state from it.
    ///
    /// Dereferences to [`BlockMetadata`]. Dropping the guard updates what the block
    /// derives from its metadata: a section's kind and authored ID assignment, or a
    /// table's decoration. Like other edits, it does not update document catalogs.
    pub(crate) struct MetadataMut<'n, 'a> {
        metadata: &'n mut BlockMetadata<'a>,
        derived: DerivedFromMetadata<'n, 'a>,
    }

    pub(crate) enum DerivedFromMetadata<'n, 'a> {
        Section(SectionMetadataSync<'n, 'a>),
        Body(&'n mut (dyn DelimitedBody + 'n)),
    }

    impl<'n, 'a> MetadataMut<'n, 'a> {
        pub(crate) fn new(
            metadata: &'n mut BlockMetadata<'a>,
            derived: DerivedFromMetadata<'n, 'a>,
        ) -> Self {
            Self { metadata, derived }
        }
    }

    impl<'a> std::ops::Deref for MetadataMut<'_, 'a> {
        type Target = BlockMetadata<'a>;

        fn deref(&self) -> &Self::Target {
            self.metadata
        }
    }

    impl std::ops::DerefMut for MetadataMut<'_, '_> {
        fn deref_mut(&mut self) -> &mut Self::Target {
            self.metadata
        }
    }

    impl Drop for MetadataMut<'_, '_> {
        fn drop(&mut self) {
            match &mut self.derived {
                DerivedFromMetadata::Section(section) => section.metadata_changed(self.metadata),
                DerivedFromMetadata::Body(body) => body.metadata_changed(self.metadata),
            }
        }
    }

    impl std::fmt::Debug for MetadataMut<'_, '_> {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_tuple("MetadataMut").field(&self.metadata).finish()
        }
    }

    /// Section state derived from metadata, updated when a metadata edit ends.
    pub(crate) struct SectionMetadataSync<'n, 'a> {
        pub(crate) kind: &'n mut SectionKind,
        pub(crate) id: &'n mut Option<Cow<'a, str>>,
        pub(crate) id_generated: &'n mut bool,
        pub(crate) previous_id: Option<Cow<'a, str>>,
    }

    impl<'a> SectionMetadataSync<'_, 'a> {
        fn metadata_changed(&mut self, metadata: &BlockMetadata<'a>) {
            if Section::explicit_id(metadata) != self.previous_id.as_ref() {
                *self.id = None;
                *self.id_generated = false;
            }
            *self.kind = SectionKind::from_style(metadata.style.as_deref());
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
}

#[cfg(test)]
mod serialization_tests {
    use super::{BlockMetadata, PositionalAttribute};

    #[test]
    fn parser_working_slots_do_not_make_native_metadata_nonempty() -> Result<(), serde_json::Error>
    {
        let mut metadata = BlockMetadata::default();
        metadata.positional_attributes.push(PositionalAttribute {
            value: "parser working slot",
            ..PositionalAttribute::default()
        });
        assert!(metadata.is_empty_for_serialization());
        assert_eq!(serde_json::to_value(metadata)?, serde_json::json!({}));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{Block, BlockMetadata};

    #[test]
    fn bare_paragraphs_share_empty_metadata() -> Result<(), crate::Error> {
        assert_eq!(size_of::<BlockMetadata<'_>>(), size_of::<usize>());
        let parsed = crate::editable::parse("one\n\ntwo\n", &crate::Options::default())?;
        let blocks = parsed.document_storage().blocks.editable_nodes();
        assert_eq!(blocks.len(), 2);
        for block in blocks {
            assert!(matches!(block, Block::Paragraph(paragraph) if paragraph.metadata.0.is_none()));
        }
        Ok(())
    }

    #[test]
    fn metadata_writes_are_local_to_each_clone() -> Result<(), serde_json::Error> {
        let empty = BlockMetadata::default();
        assert_eq!(serde_json::to_string(&empty)?, "{}");
        let mut edited = empty.clone().with_style("source");
        let original = edited.clone();
        edited.style = None;
        assert_eq!(original.style.as_deref(), Some("source"));
        assert_eq!(edited, empty);
        assert_eq!(serde_json::to_string(&edited)?, "{}");
        assert!(empty.0.is_none());
        Ok(())
    }
}
