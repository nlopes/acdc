use std::{
    borrow::Cow,
    collections::{HashMap, HashSet, VecDeque},
    iter,
};

use acdc_parser::{
    SectionKind,
    ast::{
        BlockKind, BlockRef, DocumentRef, InlineRef, ReferenceTargetRef, SectionRef, StructuralRef,
        TocEntryRef,
    },
    edit::ReferenceTarget,
};

use crate::encode_label;

/// Identifies a section across preparation, the TOC and conversion.
///
/// A section without an ID (`sectids` unset) has only a title-derived
/// fallback. Keep the node itself to distinguish repeated includes.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum SectionKey<'a> {
    Id(String),
    Unnamed(SectionRef<'a>),
}

impl<'a> SectionKey<'a> {
    pub(crate) fn of(section: SectionRef<'a>) -> Self {
        section
            .effective_id()
            .map_or_else(|| Self::Unnamed(section), |id| Self::Id(id.into_owned()))
    }
}

// Keep public IDs unique while giving each section its own TOC destination.
pub(crate) struct Anchors<'a> {
    emitted: HashSet<String>,
    sections: HashMap<Cow<'a, str>, VecDeque<String>>,
    pub(crate) toc_labels: Vec<String>,
    // The section each TOC entry stands for.
    pub(crate) toc_sections: Vec<SectionKey<'a>>,
    next_private: usize,
    pub(crate) suspended: bool,
}

impl<'a> Anchors<'a> {
    /// Prepare TOC destinations.
    ///
    /// `sections_without_id` lists, in document order, the sections that have
    /// no ID because `sectids` was unset. Their TOC entries have an empty ID,
    /// so each one is matched to its section, which keeps a title-derived label.
    pub(crate) fn new(
        entries: impl ExactSizeIterator<Item = TocEntryRef<'a>>,
        references: &HashMap<&'a str, ReferenceTarget<'a>>,
        sections_without_id: impl IntoIterator<Item = SectionRef<'a>>,
    ) -> Self {
        let mut anchors = Self {
            emitted: HashSet::new(),
            sections: HashMap::new(),
            toc_labels: Vec::with_capacity(entries.len()),
            toc_sections: Vec::with_capacity(entries.len()),
            next_private: 0,
            suspended: false,
        };
        let mut sections_without_id: VecDeque<_> = sections_without_id.into_iter().collect();
        let mut seen = HashSet::new();
        for entry in entries {
            let (id, key) = if entry.id().is_empty()
                && let Some(section) = take_section_for(&mut sections_without_id, entry)
            {
                (section.resolve_id(), SectionKey::of(section))
            } else {
                (
                    Cow::Borrowed(entry.id()),
                    SectionKey::Id(entry.id().to_owned()),
                )
            };
            let first = references.get(id.as_ref()).is_none_or(|reference| {
                ReferenceTargetRef::from(reference).matches_toc_entry(entry)
            });
            let label = if first && seen.insert(id.clone()) {
                encode_label(&id)
            } else {
                anchors.private_label()
            };
            anchors.toc_labels.push(label.clone());
            anchors.toc_sections.push(key);
            anchors.sections.entry(id).or_default().push_back(label);
        }
        anchors
    }

    pub(crate) fn claim(&mut self, id: &str) -> Option<String> {
        if self.suspended || !self.emitted.insert(id.to_owned()) {
            return None;
        }
        Some(encode_label(id))
    }

    pub(crate) fn section(&mut self, section: SectionRef<'_>, in_table_cell: bool) -> String {
        let id = section.resolve_id();
        let toc_label = if in_table_cell {
            None
        } else {
            self.sections
                .get_mut(id.as_ref())
                .and_then(VecDeque::pop_front)
        };
        match toc_label {
            Some(label) if label != encode_label(&id) => label,
            // A section without an ID (`sectids` unset) uses its title-derived
            // ID only for the destination its TOC entry was given. Elsewhere,
            // such as in a table cell, that ID can belong to another element.
            None if section.effective_id().is_none() => self.private_label(),
            Some(_) | None => self.claim(&id).unwrap_or_else(|| self.private_label()),
        }
    }

    fn private_label(&mut self) -> String {
        let label = format!("acdc-section-{}", self.next_private);
        self.next_private += 1;
        label
    }
}

/// Collect the sections that have no ID, in document order.
pub(crate) fn sections_without_id<'a>(
    blocks: impl Iterator<Item = BlockRef<'a>>,
    sections: &mut Vec<SectionRef<'a>>,
) {
    for block in blocks {
        if let BlockKind::Section(section) = block.kind() {
            if section.effective_id().is_none() {
                sections.push(section);
            }
            sections_without_id(section.blocks(), sections);
        }
    }
}

/// IDs that index sections keep out of the PDF.
///
/// An index writes its catalog in place of its blocks, so IDs declared inside
/// it have no destination. An index without entries isn't written at all.
#[derive(Default)]
pub(crate) struct IndexIds {
    /// IDs declared inside index sections.
    pub(crate) inside: HashSet<String>,
    /// The IDs of the index sections themselves.
    pub(crate) sections: HashSet<String>,
}

impl IndexIds {
    pub(crate) fn new(document: DocumentRef<'_>) -> Self {
        let mut ids = Self::default();
        for node in document.descendants() {
            if let StructuralRef::Block(block) = node
                && let BlockKind::Section(section) = block.kind()
                && section.kind() == SectionKind::Index
            {
                ids.sections
                    .extend(section.effective_id().map(Cow::into_owned));
                for child in section.blocks() {
                    collect_declared_ids(child, &mut ids.inside);
                }
            }
        }
        ids
    }
}

/// Collect the IDs declared by a block, its descendants and their content.
fn collect_declared_ids(block: BlockRef<'_>, ids: &mut HashSet<String>) {
    for node in iter::once(StructuralRef::Block(block)).chain(block.descendants()) {
        if let StructuralRef::Block(block) = node {
            ids.extend(block.anchors().map(|anchor| anchor.id().to_owned()));
            let heading_id = if let BlockKind::Section(section) = block.kind() {
                section.effective_id()
            } else if let BlockKind::DiscreteHeading(heading) = block.kind() {
                heading.effective_id()
            } else {
                None
            };
            ids.extend(heading_id.map(Cow::into_owned));
        } else if let StructuralRef::DescriptionListTerm(term) = node {
            ids.extend(term.anchors().map(|anchor| anchor.id().to_owned()));
        }
    }
    ids.extend(
        block
            .content_occurrences()
            .flat_map(|field| field.content().inlines())
            .filter_map(InlineRef::id)
            .map(|id| id.as_str().to_owned()),
    );
}

/// Remove and return the section whose heading this TOC entry records.
fn take_section_for<'a>(
    sections: &mut VecDeque<SectionRef<'a>>,
    entry: TocEntryRef<'_>,
) -> Option<SectionRef<'a>> {
    let index = sections
        .iter()
        .position(|section| entry.records_heading(*section))?;
    sections.remove(index)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use acdc_parser::{
        Location,
        edit::{ContentAttribute, ReferenceTarget, Title, TocEntry},
    };

    use super::Anchors;

    #[test]
    fn constructed_title_presence_has_one_boundary_for_public_destinations() {
        for entry_title in [Title::default(), Title::new(Vec::new())] {
            for reference_title in [None, Some(Title::default()), Some(Title::new(Vec::new()))] {
                let matches = reference_title.is_some() && entry_title.is_present();
                let mut reference = ReferenceTarget::new("target", Location::default());
                reference.set_title(
                    reference_title.map(|title| ContentAttribute::new(title.into_inlines())),
                );
                let entry = TocEntry::new("target", entry_title.clone(), 1, Location::default());
                let entries = [entry];
                let references = HashMap::from([("target", reference)]);
                let anchors = Anchors::new(
                    entries.iter().map(acdc_parser::ast::TocEntryRef::from),
                    &references,
                    [],
                );
                let expected = if matches {
                    crate::encode_label("target")
                } else {
                    String::from("acdc-section-0")
                };
                assert_eq!(anchors.toc_labels, [expected]);
            }
        }
    }
}
