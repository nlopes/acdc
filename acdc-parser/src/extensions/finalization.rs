use std::{borrow::Cow, collections::HashMap, convert::Infallible};

use super::ExtensionParseResult;
use crate::{
    Anchor, BlockMetadata, Caption, Content, DiscreteHeading, ElementId, Header, Location, Section,
    SourceLocation, TitleSlot, Warning, WarningKind,
    extensions::EditError,
    grammar::reference_walk::{self, ReferenceVisitor, blocks as walk_blocks},
    model::DefinitionOrigin,
};

#[derive(Default)]
struct Uses<'a> {
    seen: HashMap<Cow<'a, str>, (Location, DefinitionOrigin<'a>)>,
    warnings: Vec<Warning>,
}

impl<'a> Uses<'a> {
    fn register(&mut self, id: Cow<'a, str>, origin: DefinitionOrigin<'a>, location: &Location) {
        if let Some((first, first_origin)) = self.seen.get(id.as_ref()) {
            if !first_origin.same_definition(first, origin, location) {
                self.warnings.push(Warning::duplicate_id(
                    &id,
                    SourceLocation::at_location(None, first.clone()),
                    SourceLocation::at_location(None, location.clone()),
                ));
            }
        } else {
            self.seen.insert(id, (location.clone(), origin));
        }
    }
}

impl<'a> ReferenceVisitor<'a> for Uses<'a> {
    type Error = Infallible;

    fn header(&mut self, header: &Header<'a>) -> Result<(), Self::Error> {
        if let Some(anchor) = header.metadata.heading_anchor() {
            self.register(anchor.id.clone(), anchor.origin, &anchor.location);
        }
        Ok(())
    }

    fn section(&mut self, section: &mut Section<'a>, _: bool) -> Result<(), Self::Error> {
        if let Some(id) = &section.id {
            let origin = section
                .metadata
                .heading_anchor()
                .map(|anchor| anchor.origin)
                .unwrap_or_default();
            self.register(id.clone(), origin, &section.definition_location());
        }
        Ok(())
    }

    fn discrete_heading(&mut self, heading: &mut DiscreteHeading<'a>) -> Result<(), Self::Error> {
        if !reference_walk::discrete_heading_anchor(self, heading)?
            && let Some(id) = &heading.id
        {
            self.register(id.clone(), DefinitionOrigin::default(), &heading.location);
        }
        Ok(())
    }

    fn anchor(
        &mut self,
        anchor: &Anchor<'a>,
        _: Option<&Content<'a>>,
        _: Option<&BlockMetadata<'a>>,
        _: Option<TitleSlot<'a>>,
        _: Option<Caption<'a>>,
    ) -> Result<(), Self::Error> {
        self.register(anchor.id.clone(), anchor.origin, &anchor.location);
        Ok(())
    }

    fn untitled(
        &mut self,
        element: &ElementId<'a>,
        location: &Location,
    ) -> Result<(), Self::Error> {
        self.register(element.id.clone(), element.origin, location);
        Ok(())
    }
}

impl ExtensionParseResult {
    pub(super) fn repair_after_edit(&mut self) -> Result<(), EditError> {
        let warnings = self.parsed.with_document_mut(|_, document| {
            repair_catalogs(document)?;
            Ok::<_, EditError>(reference_warnings(
                document,
                self.targets.get().map(Box::as_ref),
            ))
        })?;
        self.parsed.replace_reference_warnings(warnings);
        if let Some(index) = self.targets.get_mut() {
            index.reserve_warnings(&self.parsed);
        }
        Ok(())
    }
}

pub(super) fn repair_catalogs(document: &mut crate::Document<'_>) -> Result<(), EditError> {
    document
        .repair_catalogs()
        .map_err(|error| failure(document, error))
}

pub(super) fn reference_warnings(
    document: &mut crate::Document<'_>,
    index: Option<&super::query::TargetIndex>,
) -> Vec<Warning> {
    if let Some(index) = index {
        index.repair_section_references(document);
    }
    let mut uses = Uses::default();
    if let Some(header) = &document.header {
        reference_walk::header(&mut uses, header).unwrap_or_else(|never| match never {});
    }
    walk_blocks(&mut uses, document.blocks.editable_nodes_mut(), true)
        .unwrap_or_else(|never| match never {});
    let ids: std::collections::HashSet<_> = document.references.keys().cloned().collect();
    crate::grammar::walk_document_inline_nodes_mut(document, &mut |inline| {
        if let crate::InlineNode::CrossReference(reference) = inline
            && (reference.target_is_local
                || reference.source_syntax.target_is_local(&reference.target))
            && !ids.contains(&*reference.target)
        {
            uses.warnings.push(Warning::new(
                WarningKind::UnresolvedReference {
                    target: reference.target.clone().into(),
                },
                Some(crate::SourceLocation::at_location(
                    None,
                    reference.location.clone(),
                )),
            ));
        }
    });
    uses.warnings
}

fn failure(document: &crate::Document<'_>, error: impl std::fmt::Display) -> EditError {
    EditError::new(
        crate::SourceLocation::at_location(None, document.location.clone()),
        error.to_string(),
    )
}
