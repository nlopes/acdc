use acdc_parser::{
    Location,
    ast::{
        BlockKind, DescriptionListTermRef, DocumentRef, IdOrigin, InlineRef, SectionRef,
        StructuralRef,
    },
};

/// A retained ID occurrence, independent of reference-catalog registration.
pub(crate) struct IdOccurrence<'doc> {
    pub(crate) id: &'doc str,
    pub(super) origin: IdOrigin,
    pub(crate) location: Location,
}

/// Visit every retained ID, including duplicate declarations.
pub(crate) fn occurrences(doc: DocumentRef<'_>) -> impl Iterator<Item = IdOccurrence<'_>> {
    let header = doc.anchors().map(|anchor| (anchor.element_id(), None));
    let blocks = doc
        .descendants()
        .filter_map(|node| {
            if let StructuralRef::Block(block) = node {
                Some(block)
            } else {
                None
            }
        })
        .flat_map(|block| {
            // Sections and discrete headings carry parser-generated IDs.
            let generated = block
                .id()
                .filter(|id| id.origin() == IdOrigin::Generated)
                .map(|id| {
                    let location = if let BlockKind::Section(section) = block.kind() {
                        heading_location(section)
                    } else {
                        block.location().into()
                    };
                    (id, Some(location))
                });
            generated
                .into_iter()
                .chain(block.anchors().map(|anchor| (anchor.element_id(), None)))
        });
    let terms = doc
        .descendants()
        .filter_map(|node| {
            if let StructuralRef::DescriptionListTerm(item) = node {
                Some(item)
            } else {
                None
            }
        })
        .flat_map(DescriptionListTermRef::anchors)
        .map(|anchor| (anchor.element_id(), None));
    let inlines = doc
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter_map(InlineRef::id)
        .map(|id| (id, None));
    header
        .chain(blocks)
        .chain(terms)
        .chain(inlines)
        .filter_map(|(id, location)| {
            Some(IdOccurrence {
                id: id.as_str(),
                origin: id.origin(),
                location: location.or_else(|| id.location().map(Location::from))?,
            })
        })
}

/// Generated IDs select the heading, without treating its body as an ID spelling.
pub(super) fn heading_location(section: SectionRef<'_>) -> Location {
    let mut location: Location = section.location().into();
    if let Some(last) = section.title().and_then(|title| title.inlines().last()) {
        let end: Location = last.location().into();
        location.absolute_end = end.absolute_end;
        location.end = end.end;
    }
    location
}

#[cfg(test)]
mod tests {
    use acdc_parser::{
        Location,
        edit::{Anchor, Block, Document, InlineNode, Paragraph},
    };

    #[test]
    fn ids_without_source_ranges_do_not_create_navigation_targets() {
        let mut document = Document::default();
        document.blocks_mut().push(Block::Paragraph(Paragraph::new(
            vec![InlineNode::Anchor(Anchor::new(
                "unlocated",
                Location::default(),
            ))],
            Location::default(),
        )));
        assert!(super::occurrences((&document).into()).next().is_none());
    }
}
