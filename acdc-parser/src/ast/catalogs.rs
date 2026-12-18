use std::{borrow::Cow, collections::HashMap, iter::FusedIterator};

use crate::{
    ReferenceTarget, SectionKind, TocEntry,
    model::SectionOccurrence,
    storage::{Heading, RowStore},
};

use super::{CaptionRef, ContentRef, DocumentRef, SectionRef};

/// A registered cross-reference target.
#[derive(Clone, Copy, Debug)]
pub struct ReferenceTargetRef<'doc> {
    node: Target<'doc>,
}

#[derive(Clone, Copy, Debug)]
enum Target<'doc> {
    Stored(&'doc ReferenceTarget<'doc>),
    Heading(TocEntryRef<'doc>, &'doc Heading<'doc>),
    Section(TocEntryRef<'doc>),
}

/// A registered table-of-contents entry.
#[derive(Clone, Copy, Debug)]
pub struct TocEntryRef<'doc> {
    node: Entry<'doc>,
}

#[derive(Clone, Copy, Debug)]
enum Entry<'doc> {
    Stored(&'doc TocEntry<'doc>),
    Section(&'doc crate::storage::SectionRow<'doc>, &'doc RowStore<'doc>),
}

#[derive(Clone, Copy, Debug)]
enum Toc<'doc> {
    Stored(&'doc [TocEntry<'doc>]),
    Shared(&'doc RowStore<'doc>),
}

impl<'doc> Toc<'doc> {
    fn indexed_len(self) -> usize {
        match self {
            Self::Shared(store) if store.indexed_headings() => store.toc_order().len(),
            Self::Shared(_) | Self::Stored(_) => 0,
        }
    }

    fn len(self) -> usize {
        match self {
            Self::Stored(entries) => entries.len(),
            Self::Shared(store) => store.toc_order().len(),
        }
    }

    #[expect(
        clippy::indexing_slicing,
        reason = "indices refer to immutable TOC order"
    )]
    fn entry(self, index: usize) -> TocEntryRef<'doc> {
        match self {
            Self::Stored(entries) => TocEntryRef::from(&entries[index]),
            Self::Shared(store) => TocEntryRef {
                node: {
                    let row = store.section(store.toc_order()[index]);
                    Entry::Section(row, store)
                },
            },
        }
    }
}

/// Registered cross-reference targets, keyed by ID.
///
/// Reads use the stored catalog. They do not register tree occurrences or repair
/// the catalog after an edit. An absent target differs from a registered target
/// whose title and reference label are both absent.
#[derive(Clone, Copy, Debug)]
pub struct ReferencesRef<'doc> {
    references: &'doc HashMap<Cow<'doc, str>, ReferenceTarget<'doc>>,
    headings: Option<&'doc HashMap<&'doc str, Heading<'doc>>>,
    toc: Toc<'doc>,
}

impl<'doc> DocumentRef<'doc> {
    fn toc(self) -> Toc<'doc> {
        match self.store() {
            Some(store) if !store.toc_order().is_empty() => Toc::Shared(store),
            _ => Toc::Stored(&self.node.toc_entries),
        }
    }

    /// Registered cross-reference targets, including aliases and the document target.
    #[must_use]
    pub fn references(self) -> ReferencesRef<'doc> {
        ReferencesRef {
            references: &self.node.references,
            headings: self.store().map(|store| &store.headings),
            toc: self.toc(),
        }
    }

    /// Stored TOC entries in catalog order. This does not discover new headings
    /// or refresh entries after an edit; TOC membership is separate from registration.
    pub fn toc_entries(
        self,
    ) -> impl DoubleEndedIterator<Item = TocEntryRef<'doc>>
    + ExactSizeIterator
    + FusedIterator
    + Send
    + Sync
    + 'doc {
        let toc = self.toc();
        (0..toc.len()).map(move |index| toc.entry(index))
    }
}

impl<'doc> ReferencesRef<'doc> {
    /// The registered target, or `None` if the ID is absent.
    #[must_use]
    pub fn get(self, id: &str) -> Option<ReferenceTargetRef<'doc>> {
        self.references
            .get(id)
            .map(ReferenceTargetRef::from)
            .or_else(|| {
                if let Toc::Shared(store) = self.toc
                    && let Some(i) = store.heading_index(id)
                {
                    return Some(ReferenceTargetRef {
                        node: Target::Section(self.toc.entry(i)),
                    });
                }
                self.headings?.get(id).map(|h| self.heading(h))
            })
    }

    fn heading(self, h: &'doc Heading<'doc>) -> ReferenceTargetRef<'doc> {
        ReferenceTargetRef {
            node: Target::Heading(self.toc.entry(h.index()), h),
        }
    }

    /// Whether the ID is registered, even if it has no display content.
    #[must_use]
    pub fn contains(self, id: &str) -> bool {
        self.get(id).is_some()
    }

    /// Number of registered IDs, including aliases and the document target.
    #[must_use]
    pub fn len(self) -> usize {
        self.references.len() + self.headings.map_or(0, HashMap::len) + self.toc.indexed_len()
    }

    /// Whether no targets are registered.
    #[must_use]
    pub fn is_empty(self) -> bool {
        self.len() == 0
    }

    /// Each registered ID and target in unspecified order.
    pub fn iter(
        self,
    ) -> impl ExactSizeIterator<Item = (&'doc str, ReferenceTargetRef<'doc>)>
    + FusedIterator
    + Send
    + Sync
    + 'doc {
        Targets {
            stored: self.references.iter(),
            indexed: 0..self.toc.indexed_len(),
            headings: self.headings.map(HashMap::iter).unwrap_or_default(),
            toc: self.toc,
        }
    }
}

struct Targets<'doc> {
    indexed: std::ops::Range<usize>,
    stored: std::collections::hash_map::Iter<'doc, Cow<'doc, str>, ReferenceTarget<'doc>>,
    headings: std::collections::hash_map::Iter<'doc, &'doc str, Heading<'doc>>,
    toc: Toc<'doc>,
}

impl<'doc> Iterator for Targets<'doc> {
    type Item = (&'doc str, ReferenceTargetRef<'doc>);

    fn next(&mut self) -> Option<Self::Item> {
        if let Some((id, target)) = self.stored.next() {
            return Some((id, ReferenceTargetRef::from(target)));
        }
        if let Some(i) = self.indexed.next() {
            let entry = self.toc.entry(i);
            return Some((
                entry.id(),
                ReferenceTargetRef {
                    node: Target::Section(entry),
                },
            ));
        }
        self.headings.next().map(|(id, h)| {
            (
                *id,
                ReferenceTargetRef {
                    node: Target::Heading(self.toc.entry(h.index()), h),
                },
            )
        })
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let len = self.stored.len() + self.headings.len() + self.indexed.len();
        (len, Some(len))
    }
}
impl FusedIterator for Targets<'_> {}
impl ExactSizeIterator for Targets<'_> {}

impl<'doc> ReferenceTargetRef<'doc> {
    /// The source span of the registered target.
    #[must_use]
    pub fn location(self) -> super::LocationRef<'doc> {
        match self.node {
            Target::Stored(target) => (&target.location).into(),
            Target::Section(entry) | Target::Heading(entry, _) => entry.location(),
        }
    }

    fn occurrence(self) -> Option<&'doc SectionOccurrence> {
        match self.node {
            Target::Stored(target) => target.occurrence.as_ref(),
            Target::Section(entry) | Target::Heading(entry, _) => entry.occurrence(),
        }
    }

    #[cfg(test)]
    pub(super) fn model(self) -> ReferenceTarget<'doc> {
        match self.node {
            Target::Stored(target) => target.clone(),
            Target::Heading(entry, h) => h.expand(&entry.into()),
            Target::Section(entry) => Heading::section_target(&entry.into()),
        }
    }

    /// Whether this target is the document top or its explicit header ID.
    #[must_use]
    pub fn is_document(self) -> bool {
        matches!(self.node,Target::Stored(t) if t.document_label.is_some())
    }

    /// The registered resolved caption, including empty prefixes and unset ordinals.
    /// Reads keep the catalog snapshot even if the target block has since changed.
    ///
    /// ```
    /// use acdc_parser::{Options, ast::CaptionRef, parse};
    ///
    /// let parsed = parse("[#picture]\n.A bird\nimage::bird.svg[]\n", &Options::default())?;
    /// let reference = parsed.document().references().get("picture").ok_or("picture")?;
    /// assert!(matches!(reference.caption(), Some(CaptionRef::Numbered { label: "Figure", .. })));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn caption(self) -> Option<CaptionRef<'doc>> {
        match self.node {
            Target::Stored(t) => t.caption.as_ref().map(CaptionRef::from),
            Target::Section(_) | Target::Heading(..) => None,
        }
    }

    /// The canonical destination ID, independently of the catalog lookup key.
    #[must_use]
    pub fn target(self) -> &'doc str {
        match self.node {
            Target::Stored(t) => &t.target,
            Target::Section(e) | Target::Heading(e, _) => e.id(),
        }
    }

    /// Whether this record identifies the heading snapshot stored in a TOC entry.
    #[must_use]
    pub fn matches_toc_entry(self, entry: TocEntryRef<'_>) -> bool {
        self.target() == entry.id()
            && match (self.occurrence(), entry.occurrence()) {
                (Some(reference), Some(entry)) => reference == entry,
                (None, None) => true,
                _ => false,
            }
            && self.title().is_some()
            && self.title() == entry.title()
            && self.location().end() == entry.location().end()
            && self.location().absolute_end() == entry.location().absolute_end()
    }

    /// The registered title, including present empty content.
    #[must_use]
    pub fn title(self) -> Option<ContentRef<'doc>> {
        match self.node {
            Target::Stored(t) => t.title.as_ref().map(ContentRef::from),
            Target::Section(e) | Target::Heading(e, _) => e.title(),
        }
    }

    /// The registered reference label, including an explicitly empty label.
    #[must_use]
    pub fn xreflabel(self) -> Option<ContentRef<'doc>> {
        match self.node {
            Target::Stored(t) => t.xreflabel.as_ref().map(ContentRef::from),
            Target::Section(_) | Target::Heading(..) => None,
        }
    }

    /// The section's reference category; absent for other targets.
    #[must_use]
    pub fn section_category(self) -> Option<&'doc str> {
        match self.node {
            Target::Stored(t) => t.section_category(),
            Target::Heading(_, h) => h.category(),
            Target::Section(_) => Some("section"),
        }
    }

    /// The assigned reference number without a signifier or trailing punctuation.
    #[must_use]
    pub fn section_number(self) -> Option<&'doc str> {
        match self.node {
            Target::Stored(t) => t.section_number(),
            Target::Heading(entry, h) => h.number(entry),
            Target::Section(entry) => entry.number(),
        }
    }

    /// Whether this target is a bibliography entry.
    #[must_use]
    pub fn is_bibliography(self) -> bool {
        matches!(self.node,Target::Stored(t) if t.is_bibliography())
    }

    /// Whether the catalog records an automatic citation to this target.
    #[must_use]
    pub fn has_automatic_citation(self) -> bool {
        matches!(self.node,Target::Stored(t) if t.has_automatic_citation())
    }
}

impl<'doc> TocEntryRef<'doc> {
    /// The source span of this node.
    #[must_use]
    pub fn location(self) -> super::LocationRef<'doc> {
        match self.node {
            Entry::Stored(entry) => (&entry.location).into(),
            Entry::Section(row, store) => row.locations.heading(&store.lines),
        }
    }

    fn occurrence(self) -> Option<&'doc SectionOccurrence> {
        match self.node {
            Entry::Stored(entry) => entry.occurrence.as_ref(),
            Entry::Section(row, _) => row.record.occurrence(),
        }
    }

    /// Whether this entry records the section's heading occurrence or source location.
    /// Repeated inclusions can have identical source locations. Match those in document order.
    #[must_use]
    pub fn records_heading(self, section: SectionRef<'_>) -> bool {
        match (self.occurrence(), section.record().occurrence()) {
            (Some(entry), Some(section)) => entry == section,
            _ => self.location() == section.heading_location(),
        }
    }

    /// The registered section ID.
    #[must_use]
    pub fn id(self) -> &'doc str {
        match self.node {
            Entry::Stored(entry) => &entry.id,
            Entry::Section(row, _) => row.record.id.as_deref().unwrap_or_default(),
        }
    }

    /// The stored section title, including a present empty title.
    #[must_use]
    pub fn title(self) -> Option<ContentRef<'doc>> {
        match self.node {
            Entry::Stored(entry) => entry.title.content(),
            Entry::Section(row, store) => row.plain_title.map_or_else(
                || row.record.title.content(),
                |span| {
                    Some(ContentRef::short(crate::storage::Tokens::plain(
                        store, span,
                    )))
                },
            ),
        }
    }

    /// The stored reference label, including an explicitly empty label.
    #[must_use]
    pub fn xreflabel(self) -> Option<ContentRef<'doc>> {
        match self.node {
            Entry::Stored(entry) => entry.xreflabel.as_ref().map(ContentRef::from),
            Entry::Section(..) => None,
        }
    }

    /// The stored section level.
    #[must_use]
    pub fn level(self) -> u8 {
        match self.node {
            Entry::Stored(entry) => entry.level,
            Entry::Section(row, _) => row.record.level,
        }
    }

    /// The section's structural category.
    #[must_use]
    pub fn kind(self) -> SectionKind {
        match self.node {
            Entry::Stored(entry) => entry.kind,
            Entry::Section(row, _) => row.record.kind,
        }
    }

    /// The assigned heading number without a signifier or trailing punctuation.
    #[must_use]
    pub fn number(self) -> Option<&'doc str> {
        match self.node {
            Entry::Stored(entry) => entry.number(),
            Entry::Section(row, _) => row.record.number(),
        }
    }
}

impl<'doc> From<&'doc ReferenceTarget<'doc>> for ReferenceTargetRef<'doc> {
    fn from(reference: &'doc ReferenceTarget<'doc>) -> Self {
        Self {
            node: Target::Stored(reference),
        }
    }
}

impl<'doc> From<&'doc TocEntry<'doc>> for TocEntryRef<'doc> {
    fn from(entry: &'doc TocEntry<'doc>) -> Self {
        Self {
            node: Entry::Stored(entry),
        }
    }
}

/// Copies the stored TOC entry, including its assigned number and source location.
/// Source text remains borrowed. The copy does not discover or refresh headings.
impl<'doc> From<TocEntryRef<'doc>> for TocEntry<'doc> {
    fn from(entry: TocEntryRef<'doc>) -> Self {
        match entry.node {
            Entry::Stored(entry) => entry.clone(),
            Entry::Section(row, store) => {
                let section = &row.record;
                let title = if row.plain_title.is_some() {
                    crate::TitleSlot::from(entry.title().map(Into::into))
                } else {
                    section.title.clone()
                };
                let mut entry = Self::for_section(
                    section.id.clone().unwrap_or_default(),
                    title,
                    section.level,
                    None,
                    section.kind,
                    row.locations.heading(&store.lines).into(),
                );
                entry.occurrence = section.occurrence().cloned();
                section.preserve_toc_number(&mut entry);
                entry
            }
        }
    }
}
