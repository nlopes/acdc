use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    sync::Arc,
};

use crate::{
    Anchor, Block, BlockMetadata, Caption, Content, CrossReference, DiscreteHeading, Document,
    Header, Location, ReferenceRepairError, ReferenceTarget, Section, TitleSlot, TocEntry,
    grammar::reference_walk::{self, ReferenceVisitor},
    model::{DocumentReferenceLabel, SectionOccurrence, displayed_reference_label},
};

struct RebuiltReferences<'a> {
    entries: HashMap<Cow<'a, str>, ReferenceTarget<'a>>,
    toc: Vec<TocEntry<'a>>,
    occurrences: Occurrences,
    automatic: Vec<Cow<'a, str>>,
    needs_document_top: bool,
    preserve_numbers: bool,
}

impl<'a> ReferenceVisitor<'a> for RebuiltReferences<'a> {
    type Error = ReferenceRepairError;

    fn header(&mut self, header: &Header<'a>) -> Result<(), Self::Error> {
        if let Some(anchor) = header.metadata.heading_anchor() {
            self.anchor(
                anchor,
                reference_walk::metadata_xreflabel(&header.metadata),
                Some(&header.metadata),
                Some(reference_walk::header_title(header)),
                None,
            )?;
        }
        Ok(())
    }

    fn section(&mut self, section: &mut Section<'a>, record_toc: bool) -> Result<(), Self::Error> {
        let id = Section::explicit_id(&section.metadata)
            .or(section.id.as_ref())
            .cloned();
        // A section parsed while `sectids` was unset has no ID and no target.
        let id = if id.is_none() && !section.id_settings.sectids {
            None
        } else {
            Some(id.ok_or_else(|| ReferenceRepairError::UnassignedSectionId {
                location: Box::new(section.location.clone()),
            })?)
        };
        // Every section takes an occurrence, in the order `AssignSections` uses.
        let occurrence = self.occurrences.key(section);
        let label = reference_walk::metadata_xreflabel(&section.metadata);
        if let Some(id) = &id {
            self.entries.entry(id.clone()).or_insert_with(|| {
                let mut location = section.location.clone();
                location.end.clone_from(&section.heading_location.end);
                location.absolute_end = section
                    .heading_location
                    .absolute_end
                    .max(location.absolute_start);
                let mut reference = ReferenceTarget::new(id.clone(), location);
                reference.occurrence = Some(occurrence.clone());
                reference.title = Some(Content::new(section.title.clone().into_inlines()));
                reference.xreflabel = displayed_reference_label(label);
                reference
            });
        }
        if record_toc {
            // A section without an ID has a TOC entry with an empty ID.
            let mut entry = TocEntry::for_section(
                id.unwrap_or_default(),
                section.title.clone(),
                section.level,
                label.cloned(),
                section.kind,
                section.heading_location.clone(),
            );
            entry.occurrence = Some(occurrence);
            if self.preserve_numbers {
                section.preserve_toc_number(&mut entry);
            }
            self.toc.push(entry);
        }
        Ok(())
    }

    fn discrete_heading(&mut self, heading: &mut DiscreteHeading<'a>) -> Result<(), Self::Error> {
        if reference_walk::discrete_heading_anchor(self, heading)? {
            return Ok(());
        }
        if let Some(id) = &heading.id {
            self.entries.entry(id.clone()).or_insert_with(|| {
                let mut reference = ReferenceTarget::new(id.clone(), heading.location.clone());
                reference.xreflabel = displayed_reference_label(
                    reference_walk::metadata_xreflabel(&heading.metadata),
                );
                reference.title = Some(Content::new(heading.title.clone().into_inlines()));
                reference
            });
        }
        Ok(())
    }

    fn anchor(
        &mut self,
        anchor: &Anchor<'a>,
        label: Option<&Content<'a>>,
        _metadata: Option<&BlockMetadata<'a>>,
        title: Option<TitleSlot<'a>>,
        caption: Option<Caption<'a>>,
    ) -> Result<(), Self::Error> {
        self.entries
            .entry(anchor.id.clone())
            .or_insert_with(|| ReferenceTarget::for_anchor(anchor, label, title, caption));
        Ok(())
    }

    fn untitled(&mut self, id: &Cow<'a, str>, location: &Location) -> Result<(), Self::Error> {
        self.entries
            .entry(id.clone())
            .or_insert_with(|| ReferenceTarget::new(id.clone(), location.clone()));
        Ok(())
    }

    fn cross_reference(&mut self, reference: &CrossReference<'a>) -> Result<(), Self::Error> {
        if reference.text.is_empty() {
            self.automatic.push(reference.target.clone());
        }
        self.needs_document_top |= reference.target.is_empty() && reference.target_is_local;
        Ok(())
    }
}

#[derive(Default)]
struct Occurrences {
    namespace: Option<Arc<()>>,
    seen: HashSet<SectionOccurrence>,
    next: usize,
}

impl Occurrences {
    fn key(&mut self, section: &Section<'_>) -> SectionOccurrence {
        if let Some(existing) = &section.occurrence
            && self.seen.insert(existing.clone())
        {
            return existing.clone();
        }
        let namespace = self.namespace.get_or_insert_with(|| Arc::new(())).clone();
        let occurrence = SectionOccurrence::new(namespace, self.next);
        self.next += 1;
        occurrence
    }
}

struct AssignSections {
    occurrences: Occurrences,
}

impl<'a> ReferenceVisitor<'a> for AssignSections {
    type Error = std::convert::Infallible;

    fn section(&mut self, section: &mut Section<'a>, _record_toc: bool) -> Result<(), Self::Error> {
        section.occurrence = Some(self.occurrences.key(section));
        if let Some(id) = Section::explicit_id(&section.metadata) {
            section.id = Some(id.clone());
            section.id_generated = false;
        }
        Ok(())
    }
}

fn document_reference<'a>(
    document: &Document<'a>,
) -> Result<ReferenceTarget<'a>, ReferenceRepairError> {
    let previous = document.references.get("").or_else(|| {
        document
            .references
            .values()
            .find(|reference| reference.document_label == Some(DocumentReferenceLabel::Attribute))
    });
    let origin = previous.and_then(|reference| reference.document_label);
    if (document.attributes.assignment("reftext").is_some()
        || document.attributes.contains_key("reftext"))
        && origin != Some(DocumentReferenceLabel::Attribute)
    {
        return Err(ReferenceRepairError::MissingDocumentReftext {
            location: Box::new(document.location.clone()),
        });
    }
    let title = document
        .header
        .as_ref()
        .map(reference_walk::header_title)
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
    let mut reference = ReferenceTarget::new("", location);
    reference.title = title.map(|title| Content::new(title.into_inlines()));
    reference.document_label = Some(origin.unwrap_or(DocumentReferenceLabel::Header));
    reference.xreflabel = if origin == Some(DocumentReferenceLabel::Attribute) {
        previous.and_then(|reference| reference.xreflabel.clone())
    } else {
        document.header.as_ref().and_then(|header| {
            displayed_reference_label(reference_walk::metadata_xreflabel(&header.metadata))
        })
    };
    Ok(reference)
}

impl Document<'_> {
    /// Rebuild reference and TOC membership from the current prepared tree and
    /// reassign section numbers. The first occurrence of an ID owns its target.
    ///
    /// Assigned generated IDs are retained. New sections need an explicit ID;
    /// this operation does not generate source text, parse labels, or retarget
    /// cross-reference uses. Headings parsed while `sectids` was unset keep
    /// having no ID and no target; their TOC entries have an empty ID. Existing aliases follow surviving canonical targets.
    /// Document `reftext` retains its prepared declaration snapshot. Caption,
    /// footnote, index and author registrations remain unchanged.
    ///
    /// After structural edits, run [`Self::rebuild_footnotes`] first: it can restore
    /// definition bodies containing anchors. Run [`Self::rebuild_captions`] afterward
    /// to refresh caption ordinals and their snapshots on the rebuilt references.
    ///
    /// # Errors
    /// Returns an error without changing the document if a section that needs an ID
    /// has no assigned or explicit ID, or a document reference label lacks prepared
    /// attribute context.
    pub fn rebuild_references_and_toc(&mut self) -> Result<(), ReferenceRepairError> {
        self.rebuild_membership(true)
    }

    pub(crate) fn rebuild_extension_references(&mut self) -> Result<(), ReferenceRepairError> {
        self.rebuild_membership(false)
    }

    fn rebuild_membership(&mut self, renumber: bool) -> Result<(), ReferenceRepairError> {
        let mut rebuilt = RebuiltReferences {
            entries: HashMap::new(),
            toc: Vec::new(),
            occurrences: Occurrences::default(),
            automatic: Vec::new(),
            needs_document_top: false,
            preserve_numbers: !renumber,
        };
        if let Some(header) = &self.header {
            reference_walk::header(&mut rebuilt, header)?;
            if let Some(anchor) = header.metadata.heading_anchor()
                && let Some(reference) = rebuilt.entries.get_mut(&*anchor.id)
            {
                let prepared = document_reference(self)?;
                reference.xreflabel = prepared.xreflabel;
                reference.document_label = prepared.document_label;
            }
        }
        reference_walk::blocks(&mut rebuilt, &mut self.blocks, true)?;
        if rebuilt.needs_document_top {
            rebuilt
                .entries
                .insert(Cow::Borrowed(""), document_reference(self)?);
        }
        for target in &rebuilt.automatic {
            let canonical = rebuilt
                .entries
                .get(&**target)
                .map(|reference| reference.target.clone())
                .or_else(|| {
                    self.references
                        .get(&**target)
                        .filter(|reference| reference.target != *target)
                        .map(|reference| reference.target.clone())
                });
            if let Some(reference) = canonical.and_then(|target| rebuilt.entries.get_mut(&*target))
                && reference.bibliography
            {
                reference.automatic_citation = true;
            }
        }
        for (alias, reference) in &self.references {
            if *alias != reference.target
                && !rebuilt.entries.contains_key(&**alias)
                && let Some(canonical) = rebuilt.entries.get(&*reference.target).cloned()
            {
                rebuilt.entries.insert(alias.clone(), canonical);
            }
        }
        reference_walk::blocks(
            &mut AssignSections {
                occurrences: Occurrences {
                    namespace: rebuilt.occurrences.namespace.clone(),
                    ..Occurrences::default()
                },
            },
            &mut self.blocks,
            true,
        )
        .unwrap_or_else(|never| match never {});
        if !renumber {
            let previous: HashMap<_, _> = self
                .references
                .values()
                .filter_map(|reference| {
                    Some((reference.occurrence.as_ref()?, reference.section.as_ref()?))
                })
                .collect();
            for reference in rebuilt.entries.values_mut() {
                if let Some(occurrence) = &reference.occurrence {
                    reference.section = previous.get(occurrence).map(|section| (*section).clone());
                }
            }
        }
        self.references = rebuilt.entries;
        self.toc_entries = rebuilt.toc;
        if renumber {
            self.renumber_sections();
        }
        Ok(())
    }
}
