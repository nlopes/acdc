//! Reference registration and document finalization.

use crate::{
    Anchor, Block, BlockMetadata, Content, DiscreteHeading, Document, DocumentAttributes, Header,
    InlineNode, Location, ReferenceTarget, Section, TitleSlot, TocEntry, Warning,
    grammar::{
        ParserState,
        document::sections::{HeadingTitle, warn_for_nested_special_section},
        helpers::{BlockParsingMetadata, is_valid_bibliography_id},
        location_walk::try_walk_registered_inlines_mut,
        reference_text::NaturalTargets,
        reference_walk::{
            self, ReferenceVisitor, header_title as header_reference_title, metadata_xreflabel,
        },
    },
    model::{
        Caption, NaturalLookup, SectionKind, SectionLevel, Substitution, displayed_reference_label,
        section, substitution::SubstitutionPlan,
    },
};
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    mem::take,
};

/// Insert an anchor into the cross-reference catalog with optional reference text.
///
/// The first registration of an id wins, matching asciidoctor: when two elements
/// claim the same id, `<<id>>` uses the reference text of the one that claimed it
/// first.
fn insert_reference<'a>(
    state: &mut ParserState<'a>,
    refs: &mut ReferenceCatalog<'_, 'a>,
    anchor: &Anchor<'a>,
    label: Option<&Content<'a>>,
    natural_label: Option<&'a str>,
    title: Option<TitleSlot<'a>>,
    caption: Option<Caption<'a>>,
) {
    if refs.duplicate(state, &anchor.id, anchor.origin, &anchor.location) {
        return;
    }
    if !anchor.is_bibliography()
        && let Some(source) = natural_label.filter(|label| !label.trim().is_empty())
    {
        let content = label
            .filter(|label| !label.is_empty())
            .map(Content::inlines)
            .or_else(|| title.as_ref().map(TitleSlot::as_inlines))
            .unwrap_or_default();
        let id = state.intern_text(&anchor.id);
        refs.natural_targets
            .register(state.input, source, content, id);
    }
    refs.entries.insert(
        anchor.id.clone(),
        ReferenceTarget::for_anchor(anchor, label, title, caption),
    );
}

pub(super) struct ReferenceCatalog<'toc, 'a> {
    pub(super) headings: crate::compact::Headings<'a>,
    toc: &'toc [TocEntry<'a>],
    next_heading: usize,
    pub(super) entries: HashMap<Cow<'a, str>, ReferenceTarget<'a>>,
    pub(super) next_suffix: HashMap<(&'a str, Option<char>), usize>,
    pub(super) natural_targets: NaturalTargets<'a>,
}

impl<'toc, 'a> ReferenceCatalog<'toc, 'a> {
    pub(super) fn new(toc: &'toc [TocEntry<'a>], compact: bool, header: bool) -> Self {
        Self {
            entries: HashMap::with_capacity(
                if compact { 0 } else { toc.len() } + usize::from(header),
            ),
            headings: HashMap::with_capacity(if compact { toc.len() } else { 0 }),
            toc: if compact { toc } else { &[] },
            next_heading: 0,
            next_suffix: HashMap::new(),
            natural_targets: NaturalTargets::default(),
        }
    }

    fn contains(&self, id: &str) -> bool {
        self.headings.contains_key(id) || self.entries.contains_key(id)
    }

    fn duplicate(
        &self,
        state: &mut ParserState<'a>,
        id: &str,
        origin: crate::model::DefinitionOrigin<'_>,
        location: &Location,
    ) -> bool {
        let (first_origin, first_location) = if let Some(first) = self.entries.get(id) {
            (first.origin, &first.location)
        } else if let Some(heading) = self.headings.get(id)
            && let Some(entry) = self.toc.get(heading.index)
        {
            (heading.origin, &entry.location)
        } else {
            return false;
        };
        // Synthetic children can share their parent's source anchor.
        if !first_origin.same_definition(first_location, origin, location) {
            state.add_warning(Warning::duplicate_id(
                id,
                state.create_error_source_location(first_location.clone()),
                state.create_error_source_location(location.clone()),
            ));
        }
        true
    }

    /// Select a heading's explicit ID, or generate one that avoids registered IDs.
    ///
    /// Returns `None` when `sectids` was unset at the heading and it has no
    /// explicit ID. Such a heading has no ID, as in Asciidoctor.
    fn heading_id(
        &mut self,
        state: &ParserState<'a>,
        metadata: &BlockMetadata<'a>,
        title: &[InlineNode<'a>],
        settings: section::SectionIdSettings<'a>,
    ) -> Option<&'a str> {
        if let Some(id) = Section::explicit_id(metadata) {
            return Some(state.intern_text(id));
        }
        if !settings.sectids {
            return None;
        }
        let base = settings.generate(state.arena, metadata, title);
        if !self.contains(base) {
            return Some(base);
        }
        let separator = settings.separator;
        let next = self.next_suffix.entry((base, separator)).or_insert(2);
        loop {
            let candidate = if let Some(separator) = separator {
                format!("{base}{separator}{next}")
            } else {
                format!("{base}{next}")
            };
            *next += 1;
            if !self.headings.contains_key(candidate.as_str())
                && !self.entries.contains_key(candidate.as_str())
            {
                return Some(state.intern_str(&candidate));
            }
        }
    }
}

pub(super) struct CrossReferenceUse<'a> {
    pub(super) target: &'a str,
    pub(super) location: Location,
    pub(super) automatic: bool,
    pub(super) resolve_natural_target: NaturalLookup,
    pub(super) source_syntax: crate::model::XrefSourceSyntax,
}

fn insert_untitled_reference<'a>(
    state: &mut ParserState<'a>,
    refs: &mut ReferenceCatalog<'_, 'a>,
    element: &crate::ElementId<'a>,
    location: &Location,
) {
    let id = element.id.clone();
    if refs.duplicate(state, &id, element.origin, location) {
        return;
    }
    refs.entries.insert(
        id.clone(),
        ReferenceTarget {
            origin: element.origin,
            occurrence: None,
            document_label: None,
            target: id,
            xreflabel: None,
            title: None,
            location: location.clone(),
            caption: None,
            section: None,
            bibliography: false,
            automatic_citation: false,
        },
    );
}

pub(super) fn finalize_inline_semantics<'a>(
    state: &ParserState<'a>,
    document: &mut Document<'a>,
    reference_ids: &ReferenceIds<'_, 'a>,
    natural_targets: &NaturalTargets<'a>,
) -> Result<(), crate::Error> {
    // Only a cross-reference with a captured snapshot reads these labels.
    let mut document_targets = HashSet::new();
    let mut caption_kinds = HashMap::new();
    let mut section_names = HashMap::new();
    if state.has_xref_snapshots() {
        for (target, heading) in reference_ids.headings {
            if let Some(section) = &heading.section {
                section_names.insert(state.intern_text(target), section.name);
            }
        }
        for (target, reference) in &document.references {
            if reference.document_label.is_some() {
                document_targets.insert(state.intern_text(target));
            }
            if let Some(Caption::Numbered { kind, .. }) = &reference.caption {
                caption_kinds.insert(state.intern_text(target), *kind);
            }
            if let Some(section) = &reference.section {
                section_names.insert(state.intern_text(target), section.name);
            }
        }
    }

    for footnote in &mut document.footnotes {
        finalize_footnote_text(
            &mut footnote.registration_substitutions,
            std::sync::Arc::make_mut(&mut footnote.content).inlines_mut(),
        );
    }
    try_walk_registered_inlines_mut(document, &mut |inline| {
        finalize_registered_inline(state, inline);
        let InlineNode::CrossReference(xref) = inline else {
            return Ok(());
        };
        let current = state.intern_text(&xref.target);
        if let Some(target) = resolve_source_target(state, current, xref.source_syntax) {
            xref.target = target.into();
            xref.target_is_local = true;
        } else {
            let target = resolve_xref_target(
                state,
                current,
                xref.resolve_natural_target,
                reference_ids,
                natural_targets,
            );
            if target != xref.target {
                xref.target_is_local = true;
            }
            xref.target = target.into();
        }
        let Some(snapshot) = xref.caption_label_snapshot_id.take() else {
            return Ok(());
        };
        if let Some(kind) = caption_kinds.get(&*xref.target) {
            xref.caption_label = state.xref_caption_label(snapshot, *kind);
        }
        if xref.target_is_local
            && document_targets.contains(&*xref.target)
            && let Some(source) = state.xref_document_reftext(snapshot)
        {
            xref.document_reftext = Some(crate::grammar::reference_text::resolve_shared(
                state, source,
            )?);
        }
        xref.section_signifiers = state.xref_signifiers(snapshot);
        xref.refresh_signifier(section_names.get(&*xref.target).copied());
        Ok(())
    })
}

fn metadata_natural_label<'a>(
    state: &ParserState<'a>,
    metadata: &BlockMetadata<'a>,
) -> Option<&'a str> {
    let source = metadata.reftext_source.or_else(|| {
        metadata
            .anchors
            .last()
            .and_then(|anchor| anchor.reftext_source)
    });
    crate::grammar::reference_text::text(state, source)
}

/// Select the text that a reference by title matches for a heading.
///
/// As in Asciidoctor, this is the heading's reference text, else its title.
/// The reference text of an anchor that ends the heading line replaces the
/// metadata's.
pub(super) fn heading_reference_text<'a>(
    state: &ParserState<'a>,
    metadata: &BlockMetadata<'a>,
    anchor: Option<&Anchor<'a>>,
    natural_title: &'a str,
) -> &'a str {
    anchor
        .and_then(|anchor| crate::grammar::reference_text::text(state, anchor.reftext_source))
        .or_else(|| metadata_natural_label(state, metadata))
        .filter(|label| !label.trim().is_empty())
        .unwrap_or(natural_title)
}

pub(super) struct ParsedSectionHeader<'a> {
    pub(super) heading_location: Location,
    pub(super) title: TitleSlot<'a>,
    /// The anchor that ended the heading line, if it gives the section its ID.
    pub(super) anchor: Option<Anchor<'a>>,
    pub(super) numbering: section::SectionNumbering,
    pub(super) reference_text: &'a str,
    pub(super) id_settings: section::SectionIdSettings<'a>,
}

pub(super) fn register_section_header<'a>(
    state: &mut ParserState<'a>,
    block_metadata: &BlockParsingMetadata<'a>,
    heading: HeadingTitle<'a>,
    level: SectionLevel,
    location: Location,
    direct_parent_section_kind: Option<SectionKind>,
) -> ParsedSectionHeader<'a> {
    let HeadingTitle {
        title,
        natural: natural_title,
        anchor,
    } = heading;
    let reference_text = heading_reference_text(
        state,
        &block_metadata.metadata,
        anchor.as_ref(),
        natural_title,
    );

    let kind = SectionKind::from_style(block_metadata.metadata.style.as_deref());
    state.toc_entries.push(TocEntry::for_section(
        "",
        title.clone(),
        level,
        None,
        kind,
        location.clone(),
    ));
    warn_for_nested_special_section(state, direct_parent_section_kind, location.clone());

    let numbering = section::SectionNumbering::from_attributes(&state.document_attributes);
    let id_settings =
        section::SectionIdSettings::from_attributes(state.arena, &state.document_attributes);
    ParsedSectionHeader {
        heading_location: location,
        title,
        anchor,
        numbering,
        reference_text,
        id_settings,
    }
}

// Resolve against files that preprocessing already included. Cross-references never
// load their targets, and xref paths are compared as written, as in Asciidoctor.
pub(super) fn resolve_source_target<'a>(
    state: &ParserState<'_>,
    target: &'a str,
    syntax: crate::model::XrefSourceSyntax,
) -> Option<&'a str> {
    use crate::model::XrefSourceSyntax;

    if matches!(
        syntax,
        XrefSourceSyntax::Literal | XrefSourceSyntax::LocalFragment
    ) {
        return None;
    }
    if let Some(fragment) = target.strip_prefix('#') {
        return Some(fragment);
    }
    let (stem, fragment) = syntax.source_target(target)?;
    (state.document_attributes.text("docname") == Some(stem) || state.included_files.contains(stem))
        .then_some(fragment)
}

pub(super) fn register_document_references<'a>(
    state: &mut ParserState<'a>,
    document: &mut Document<'a>,
    xrefs: &[CrossReferenceUse<'a>],
    natural_targets: &mut NaturalTargets<'a>,
) -> Result<(), crate::Error> {
    let needs_top = xrefs
        .iter()
        .any(|xref| resolve_source_target(state, xref.target, xref.source_syntax) == Some(""));
    let header_id = document.header.as_ref().and_then(|header| {
        header
            .metadata
            .heading_anchor()
            .map(|anchor| anchor.id.clone())
    });
    if !needs_top && header_id.is_none() {
        return Ok(());
    }
    let title = document
        .header
        .as_ref()
        .map(header_reference_title)
        .or_else(|| {
            document.blocks.iter().find_map(|block| {
                if let Block::Section(section) = block {
                    Some(section.title.clone())
                } else {
                    None
                }
            })
        });
    let location = document.header.as_ref().map_or_else(
        || document.location.clone(),
        |header| header.location.clone(),
    );
    let has_attribute = document.attributes.assignment("reftext").is_some()
        || document.attributes.contains_key("reftext");
    let label = if has_attribute {
        let label = document.attributes.text("reftext").unwrap_or("");
        let source = state.header_reftext_source.unwrap_or_else(|| {
            crate::grammar::reference_text::capture_unknown(state, state.intern_str(label))
        });
        let content = crate::grammar::reference_text::resolve(state, source)?;
        displayed_reference_label(Some(&content))
    } else {
        document
            .header
            .as_ref()
            .and_then(|header| displayed_reference_label(metadata_xreflabel(&header.metadata)))
    };
    let origin = if has_attribute {
        crate::model::DocumentReferenceLabel::Attribute
    } else {
        crate::model::DocumentReferenceLabel::Header
    };
    if let Some(id) = header_id {
        if let Some(reference) = document.references.get_mut(&*id) {
            reference.xreflabel.clone_from(&label);
            reference.document_label = Some(origin);
        }
        if has_attribute
            && let Some(source) = document
                .attributes
                .text("reftext")
                .filter(|label| !label.trim().is_empty())
        {
            natural_targets.register_document(
                state.input,
                state.intern_str(source),
                label.as_ref(),
                state.intern_text(&id),
            );
        }
    }
    if !needs_top {
        return Ok(());
    }
    document.references.insert(
        "".into(),
        ReferenceTarget {
            origin: crate::model::DefinitionOrigin::default(),
            occurrence: None,
            document_label: Some(origin),
            target: "".into(),
            xreflabel: label,
            title: title.map(|title| Content::new(title.into_inlines())),
            location,
            caption: None,
            section: None,
            bibliography: false,
            automatic_citation: false,
        },
    );
    Ok(())
}

/// Finalize a cross-reference target after IDs and reference-text aliases are known.
///
// The immutable heading index already owns these IDs. Only the remaining
// reference keys need a snapshot while the semantic walk edits the document.
pub(super) struct ReferenceIds<'h, 'a> {
    pub(super) targets: HashSet<&'a str>,
    pub(super) headings: &'h crate::compact::Headings<'a>,
}

impl ReferenceIds<'_, '_> {
    pub(super) fn contains(&self, id: &str) -> bool {
        self.headings.contains_key(id) || self.targets.contains(id)
    }
}

/// Exact IDs are kept. Reference-text lookup applies only when enabled at the
/// reference's source position. Missing aliases leave the target unchanged.
pub(super) fn resolve_xref_target<'a>(
    state: &ParserState<'a>,
    target: &'a str,
    resolve_natural_target: NaturalLookup,
    reference_ids: &ReferenceIds<'_, 'a>,
    natural_targets: &NaturalTargets<'a>,
) -> &'a str {
    if resolve_natural_target == NaturalLookup::Disabled || reference_ids.contains(target) {
        return target;
    }
    let resembles_reference_text = target.contains(' ') || target.chars().any(char::is_uppercase);
    if resembles_reference_text {
        natural_targets
            .resolve(state, target, resolve_natural_target)
            .unwrap_or(target)
    } else {
        target
    }
}

fn register_section_reference<'a>(
    state: &mut ParserState<'a>,
    section: &mut Section<'a>,
    record_toc: bool,
    refs: &mut ReferenceCatalog<'_, 'a>,
) {
    // Advance for every recorded heading, including unregistered and duplicate IDs.
    let index = refs.next_heading;
    if record_toc {
        refs.next_heading += 1;
    }
    let reference_text = section.reference_text.take();
    let Some(id) = refs.heading_id(
        state,
        &section.metadata,
        section.title.as_inlines(),
        section.id_settings,
    ) else {
        return;
    };
    section.id = Some(id.into());
    section.id_generated = Section::explicit_id(&section.metadata).is_none();
    let xreflabel = metadata_xreflabel(&section.metadata);
    let location = section.definition_location();
    let origin = section
        .metadata
        .heading_anchor()
        .map(|anchor| anchor.origin)
        .unwrap_or_default();
    if !refs.duplicate(state, id, origin, &location) {
        if let Some(text) = reference_text.filter(|text| !text.is_empty()) {
            refs.natural_targets.register(
                state.input,
                text,
                xreflabel
                    .filter(|label| !label.is_empty())
                    .map_or_else(|| section.title.as_inlines(), Content::inlines),
                id,
            );
        }
        // Register matching headings directly against the ordered catalog. Keep
        // a full target for independent labels, locations and unresolved titles.
        if record_toc
            && !id.is_empty()
            && xreflabel.is_none()
            && let Some(entry) = refs.toc.get(index)
            && entry.location == location
            && entry.occurrence.is_none()
            && section.occurrence.is_none()
            && location.absolute_start == section.location.absolute_start
            && location.start == section.location.start
            && entry.kind == section.kind
            && entry.level == section.level
            && entry.title == section.title
            && crate::compact::Heading::settled(entry)
        {
            refs.headings.insert(
                Cow::Borrowed(id),
                crate::compact::Heading {
                    index,
                    origin,
                    section: None,
                },
            );
            return;
        }
        refs.entries.insert(
            Cow::Borrowed(id),
            ReferenceTarget {
                origin,
                occurrence: None,
                document_label: None,
                target: Cow::Borrowed(id),
                xreflabel: displayed_reference_label(xreflabel),
                title: Some(Content::new(section.title.clone().into_inlines())),
                location,
                caption: None,
                section: None,
                bibliography: false,
                automatic_citation: false,
            },
        );
    }
}

/// Register a discrete heading, assigning a generated ID when it has no explicit one.
///
/// References by title match the heading's reference text, else its title.
fn register_discrete_heading_reference<'a>(
    state: &mut ParserState<'a>,
    heading: &mut DiscreteHeading<'a>,
    refs: &mut ReferenceCatalog<'_, 'a>,
) {
    let reference_text = heading
        .reference_text
        .take()
        .filter(|text| !text.trim().is_empty());
    if let Some(anchor) = heading.metadata.heading_anchor() {
        let label = metadata_xreflabel(&heading.metadata).or(anchor.xreflabel.as_ref());
        insert_reference(
            state,
            refs,
            anchor,
            label,
            reference_text,
            heading.title.is_present().then(|| heading.title.clone()),
            heading.metadata.caption.clone(),
        );
        return;
    }
    let Some(id) = refs.heading_id(
        state,
        &heading.metadata,
        heading.title.as_inlines(),
        heading.id_settings,
    ) else {
        return;
    };
    heading.id = Some(id.into());
    // Generated IDs avoid every registered ID, so this never replaces a target.
    if let Some(text) = reference_text {
        refs.natural_targets.register(
            state.input,
            text,
            metadata_xreflabel(&heading.metadata)
                .filter(|label| !label.is_empty())
                .map_or_else(|| heading.title.as_inlines(), Content::inlines),
            id,
        );
    }
    let mut reference = ReferenceTarget::new(id, heading.location.clone());
    reference.xreflabel = displayed_reference_label(metadata_xreflabel(&heading.metadata));
    reference.title = Some(Content::new(heading.title.clone().into_inlines()));
    refs.entries.insert(Cow::Borrowed(id), reference);
}

struct ParsingReferences<'s, 'toc, 'a> {
    state: &'s mut ParserState<'a>,
    references: &'s mut ReferenceCatalog<'toc, 'a>,
    uses: &'s mut Vec<CrossReferenceUse<'a>>,
}

impl<'a> ReferenceVisitor<'a> for ParsingReferences<'_, '_, 'a> {
    type Error = std::convert::Infallible;

    fn section(&mut self, section: &mut Section<'a>, record_toc: bool) -> Result<(), Self::Error> {
        register_section_reference(self.state, section, record_toc, self.references);
        Ok(())
    }

    // Visit explicit IDs here too, so references by title can match the heading title.
    fn discrete_heading(&mut self, heading: &mut DiscreteHeading<'a>) -> Result<(), Self::Error> {
        register_discrete_heading_reference(self.state, heading, self.references);
        Ok(())
    }

    fn anchor(
        &mut self,
        anchor: &Anchor<'a>,
        label: Option<&Content<'a>>,
        metadata: Option<&BlockMetadata<'a>>,
        title: Option<TitleSlot<'a>>,
        caption: Option<Caption<'a>>,
    ) -> Result<(), Self::Error> {
        let natural = metadata
            .and_then(|metadata| metadata_natural_label(self.state, metadata))
            .or_else(|| crate::grammar::reference_text::text(self.state, anchor.reftext_source));
        insert_reference(
            self.state,
            self.references,
            anchor,
            label,
            natural,
            title,
            caption,
        );
        Ok(())
    }

    fn untitled(
        &mut self,
        id: &crate::ElementId<'a>,
        location: &Location,
    ) -> Result<(), Self::Error> {
        insert_untitled_reference(self.state, self.references, id, location);
        Ok(())
    }

    fn cross_reference(
        &mut self,
        reference: &crate::CrossReference<'a>,
    ) -> Result<(), Self::Error> {
        self.uses.push(CrossReferenceUse {
            target: self.state.intern_text(&reference.target),
            location: reference.location.clone(),
            automatic: reference.text.is_empty(),
            resolve_natural_target: reference.resolve_natural_target,
            source_syntax: reference.source_syntax,
        });
        Ok(())
    }
}

pub(super) fn collect_header_references<'a>(
    state: &mut ParserState<'a>,
    header: &Header<'a>,
    attributes: &DocumentAttributes<'a>,
    references: &mut ReferenceCatalog<'_, 'a>,
    uses: &mut Vec<CrossReferenceUse<'a>>,
) {
    if let Some(anchor) = header.metadata.heading_anchor() {
        let natural =
            if attributes.assignment("reftext").is_some() || attributes.contains_key("reftext") {
                None
            } else {
                metadata_natural_label(state, &header.metadata)
            };
        insert_reference(
            state,
            references,
            anchor,
            metadata_xreflabel(&header.metadata),
            natural,
            Some(header_reference_title(header)),
            None,
        );
    }
    reference_walk::header(
        &mut ParsingReferences {
            state,
            references,
            uses,
        },
        header,
    )
    .unwrap_or_else(|never| match never {});
}

pub(super) fn collect_references<'a>(
    state: &mut ParserState<'a>,
    blocks: &mut [Block<'a>],
    references: &mut ReferenceCatalog<'_, 'a>,
    uses: &mut Vec<CrossReferenceUse<'a>>,
) {
    reference_walk::blocks(
        &mut ParsingReferences {
            state,
            references,
            uses,
        },
        blocks,
        true,
    )
    .unwrap_or_else(|never| match never {});
}

pub(super) fn normalize_bibliography_lists<'a>(state: &ParserState<'a>, blocks: &mut [Block<'a>]) {
    for block in blocks {
        match block {
            Block::Section(section) => {
                if section.kind == SectionKind::Bibliography {
                    for child in &mut section.content {
                        if let Block::UnorderedList(list) = child
                            && list.metadata.style.is_none()
                        {
                            list.metadata.style = Some("bibliography".into());
                        }
                    }
                }
                normalize_bibliography_lists(state, &mut section.content);
            }
            Block::UnorderedList(list) => {
                if list.metadata.style.as_deref() == Some("bibliography") {
                    for item in &mut list.items {
                        promote_bibliography_anchor(state, item.principal.inlines_mut());
                    }
                }
                for item in &mut list.items {
                    normalize_bibliography_lists(state, &mut item.blocks);
                }
            }
            Block::OrderedList(list) => {
                for item in &mut list.items {
                    normalize_bibliography_lists(state, &mut item.blocks);
                }
            }
            Block::CalloutList(list) => {
                for item in &mut list.items {
                    normalize_bibliography_lists(state, &mut item.blocks);
                }
            }
            Block::DescriptionList(list) => {
                for item in &mut list.items {
                    if let Some(definition) = &mut item.definition {
                        normalize_bibliography_lists(state, &mut definition.blocks);
                    }
                }
            }
            Block::Admonition(admonition) => {
                normalize_bibliography_lists(state, &mut admonition.blocks);
            }
            Block::DelimitedExample(crate::model::Example(block))
            | Block::DelimitedOpen(crate::model::Open(block))
            | Block::DelimitedSidebar(crate::model::Sidebar(block))
            | Block::DelimitedQuote(crate::model::Quote(block)) => {
                let blocks = &mut block.body;
                normalize_bibliography_lists(state, blocks);
            }
            Block::DelimitedTable(crate::model::Table(block)) => {
                let table = &mut block.body;
                for row in table
                    .header
                    .iter_mut()
                    .chain(table.rows.iter_mut())
                    .chain(table.footer.iter_mut())
                {
                    for column in &mut row.columns {
                        normalize_bibliography_lists(state, column.content.explicit_blocks_mut());
                    }
                }
            }
            Block::DelimitedListing(_)
            | Block::DelimitedLiteral(_)
            | Block::DelimitedPassthrough(_)
            | Block::DelimitedVerse(_)
            | Block::DelimitedComment(_)
            | Block::DelimitedStem(_)
            | Block::Paragraph(_)
            | Block::DiscreteHeading(_)
            | Block::ThematicBreak(_)
            | Block::PageBreak(_)
            | Block::Image(_)
            | Block::Audio(_)
            | Block::Video(_)
            | Block::TableOfContents(_)
            | Block::DocumentAttribute(_)
            | Block::Extension(_)
            | Block::Comment(_) => {}
        }
    }
}

fn promote_bibliography_anchor<'a>(state: &ParserState<'a>, principal: &mut Vec<InlineNode<'a>>) {
    let [
        InlineNode::Plain(open),
        InlineNode::Anchor(anchor),
        InlineNode::Plain(close),
        ..,
    ] = principal.as_mut_slice()
    else {
        return;
    };
    if open.content != "["
        || !close.content.starts_with(']')
        || !is_valid_bibliography_id(&anchor.id)
        || open.location.absolute_start + 1 != anchor.location.absolute_start
        || anchor.location.absolute_end + 1 != close.location.absolute_start
    {
        return;
    }

    anchor.bibliography = true;
    if let Some(label) = &mut anchor.bibliography_label {
        anchor.xreflabel = None;
        anchor.reftext_source = label.source.take().map(|text| {
            let after_comma = anchor.location.absolute_start + anchor.id.len() + 3;
            let whitespace = state
                .input
                .get(after_comma..anchor.location.absolute_end.saturating_sub(1))
                .map_or(0, |authored| {
                    authored.len()
                        - crate::grammar::inline_processing::trim_bibliography_label(authored).len()
                });
            crate::grammar::reference_text::capture_inline(
                state,
                text,
                after_comma + whitespace,
                false,
            )
        });
    }
    anchor.location =
        state.create_location(open.location.absolute_start, close.location.absolute_start);
    let remove_close = if close.content == "]" {
        true
    } else {
        close.content = crate::model::sub_text(&close.content, 1..);
        close.location = state.create_location(
            close.location.absolute_start + 1,
            close.location.absolute_end,
        );
        false
    };

    principal.remove(0);
    if remove_close {
        principal.remove(1);
    }
}

fn finalize_registered_inline<'a>(state: &ParserState<'a>, node: &mut InlineNode<'a>) {
    if let InlineNode::IndexTerm(term) = node {
        crate::grammar::passthrough_processing::prepare_index_catalog(term, state);
        if let Some(catalog) = &mut term.catalog {
            catalog.for_each_label_mut(|nodes| {
                *nodes = crate::grammar::passthrough_processing::resolve_registered_text(
                    take(nodes),
                    state,
                );
            });
        }
    } else if let InlineNode::Footnote(footnote) = node
        && let Some(content) = &mut footnote.content
    {
        finalize_footnote_text(
            &mut footnote.registration_substitutions,
            std::sync::Arc::make_mut(content).inlines_mut(),
        );
    }
}

pub(super) fn finalize_footnote_text(
    plan: &mut Option<SubstitutionPlan>,
    content: &mut [InlineNode<'_>],
) {
    if let Some(plan) = plan.take() {
        freeze_registered_text(content, plan);
    }
}

fn freeze_registered_text(nodes: &mut [InlineNode<'_>], plan: SubstitutionPlan) {
    let mut substitutions = vec![Substitution::SpecialChars];
    if plan.precedes(Substitution::Replacements, Substitution::Macros) {
        substitutions.push(Substitution::Replacements);
    }
    for node in nodes {
        crate::grammar::passthrough_processing::convert_plain_to_raw(node, &substitutions);
    }
}
