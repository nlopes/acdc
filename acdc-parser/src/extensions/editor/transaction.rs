use std::{
    mem::{replace, take},
    sync::Arc,
};

use super::super::{
    BlockBuilder, SourceContext, TargetId, XrefLabel,
    finalization::{reference_warnings, repair_catalogs},
    query::{CaptionNumbers, EditSite, RepairedCatalogs, TargetIndex, output_id},
    traversal::{BlockPath, highest_footnote},
};
use super::DocumentEditor;
use crate::{
    Block, BlockMetadata, Caption, Document, InlineNode, SourceLocation, TitleSlot, Warning,
    extensions::EditError, grammar::GeneratedContext, parsed::OwnedInput,
};

pub(super) enum Edit<T> {
    Insert(T),
    Replace(T),
    Remove,
}

impl DocumentEditor<'_> {
    pub(super) fn apply(
        &mut self,
        target: &TargetId,
        edit: Edit<BlockBuilder>,
    ) -> Result<TargetId, EditError> {
        let site = self.edit_site(target)?;
        let origin = self.location(target);
        let settings = (self.result.mode, self.result.nesting_limits);
        let no_warnings = self.result.parsed.warnings().is_empty();
        let index = self
            .result
            .targets
            .get_mut()
            .ok_or_else(|| failure(&origin, "query index is absent"))?;
        let (new_target, reference_warnings, construction_warnings) =
            self.result.parsed.with_document_mut(|owner, document| {
                let prepared =
                    prepare(owner, document, &site.path, edit, settings, &origin, index)?;
                // Validate the initial catalogs once. Preserve the existing
                // diagnostic ordering whenever a warning needs to be rebuilt.
                let local = no_warnings
                    && index.repaired_catalogs.is_some()
                    && independent_edit(document, &site.path, &prepared);
                transact(document, index, site, prepared, &origin, local)
            })?;
        self.result.session.deferred.retain(|request| {
            index
                .entry(request.target())
                .and_then(|entry| entry.path.get(self.result.parsed.blocks()))
                .is_some_and(|block| matches!(block, Block::Extension(_)))
        });
        self.result
            .parsed
            .replace_reference_warnings(reference_warnings);
        self.result
            .parsed
            .append_extension_warnings(construction_warnings);
        index.reserve_warnings(&self.result.parsed);
        Ok(new_target.unwrap_or_else(|| target.clone()))
    }
}

/// A leaf edit can leave all catalogs untouched. Both sides of a
/// replacement must qualify, including the content being removed.
fn independent_edit(document: &Document<'_>, path: &BlockPath, edit: &Edit<Prepared<'_>>) -> bool {
    let old = || {
        path.get(document.blocks.editable_nodes())
            .is_some_and(|block| independent_leaf(block, document))
    };
    let new = |prepared: &Prepared<'_>| {
        prepared.kind.is_none() && independent_leaf(&prepared.block, document)
    };
    match edit {
        Edit::Insert(block) => new(block),
        Edit::Replace(block) => new(block) && old(),
        Edit::Remove => old(),
    }
}

fn independent_leaf(block: &Block<'_>, document: &Document<'_>) -> bool {
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "only known leaves can skip catalog repair"
    )]
    let metadata = match block {
        Block::Paragraph(paragraph)
            if independent_inlines(paragraph.content.inlines(), document) =>
        {
            &paragraph.metadata
        }
        Block::Extension(extension) if extension.placeholder().is_some() => &extension.metadata,
        _ => return false,
    };
    block.title().is_none()
        && metadata.id_anchor().is_none()
        && metadata.caption.is_none()
        && metadata.reftext.is_none()
        && metadata.attribution.is_none()
        && metadata.citetitle.is_none()
        && metadata.attributes.is_empty()
        && !metadata.has_prefix_events()
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "unrecognized inlines require catalog repair"
)]
fn independent_inlines(nodes: &[InlineNode<'_>], document: &Document<'_>) -> bool {
    nodes.iter().all(|node| match node {
        InlineNode::Plain(_)
        | InlineNode::LineBreak(_)
        | InlineNode::CharacterReference(_)
        | InlineNode::Symbol(_) => true,
        InlineNode::Formatted(span) => {
            span.id().is_none() && independent_inlines(span.content.inlines(), document)
        }
        // A generated link to an existing ordinary target does not create a
        // document-top reference, mark a bibliography entry or need a warning.
        InlineNode::CrossReference(link) => {
            matches!(link.generated_display, XrefLabel::Deferred(_))
                && !link.target.is_empty()
                && document
                    .references
                    .get(&*link.target)
                    .is_some_and(|reference| {
                        !reference.bibliography && reference.target == link.target
                    })
        }
        _ => false,
    })
}

struct Prepared<'a> {
    block: Block<'a>,
    kind: Option<crate::CaptionKind>,
    warnings: Vec<Warning>,
    recaption: bool,
    displays: bool,
}

fn prepare<'a>(
    owner: &'a OwnedInput,
    document: &Document<'a>,
    path: &BlockPath,
    edit: Edit<BlockBuilder>,
    (mode, nesting_limits): (crate::CompatibilityMode, crate::NestingLimits),
    origin: &SourceLocation,
    index: &TargetIndex,
) -> Result<Edit<Prepared<'a>>, EditError> {
    let (builder, replacing) = match edit {
        Edit::Insert(builder) => (builder, false),
        Edit::Replace(builder) => (builder, true),
        Edit::Remove => return Ok(Edit::Remove),
    };
    let original = path
        .get(document.blocks.editable_nodes())
        .ok_or_else(|| failure(origin, "target is absent"))?;
    let metadata = original
        .metadata()
        .ok_or_else(|| failure(origin, "target has no block construction context"))?;
    if replacing && matches!(original, Block::Section(_)) {
        return Err(failure(
            origin,
            "target is not a replaceable ordinary block",
        ));
    }
    if builder.id.as_deref() == Some("") {
        return Err(failure(origin, "output ID must not be empty"));
    }
    let context = metadata.source_context.clone().unwrap_or_else(|| {
        Arc::new(SourceContext {
            attributes: document.attributes.clone(),
            mode,
        })
    });
    let inline_context = GeneratedContext {
        nesting_limits,
        source: &context,
        footnotes: path.footnotes(document),
        next_footnote: index
            .next_footnote(document)
            .ok_or_else(|| failure(origin, "too many footnotes"))?,
    };
    let arena = owner.edit_arena();
    if builder.source_body {
        return prepare_source(arena, original, &builder, &inline_context, origin)
            .map(Edit::Replace);
    }
    let (inherited, title) = if replacing {
        replacement_metadata(metadata, original.title())
    } else {
        (BlockMetadata::default(), TitleSlot::default())
    };
    let mut attributes = crate::grammar::prepare_generated(
        arena,
        &builder,
        inherited,
        title,
        origin,
        &origin.location,
        |input| Ok(inline_context.state(input, arena)),
    )
    .map_err(|error| error.into_edit_error(origin))?;
    attributes.metadata.source_context = Some(context);
    let kind = builder.caption_kind(attributes.metadata.style.as_deref());
    let id = builder
        .id
        .as_deref()
        .or_else(|| attributes.metadata.id_anchor().map(|anchor| &*anchor.id));
    check_id(document, original, id, replacing, origin)?;
    let displays = builder.has_displays();
    let mut block = builder
        .build(
            arena,
            origin.location.clone(),
            attributes.metadata,
            attributes.title,
            |inline| {
                inline.build(arena, &origin.location, |request, nodes| {
                    request.build_into(document, &index.document, origin, nodes)
                })
            },
        )
        .map_err(|error| failure(origin, &error.to_string()))?;
    if let Block::Image(image) = &mut block {
        image.alt = if replacing
            && !attributes.explicit_alt
            && let Block::Image(previous) = original
        {
            previous.alt.clone().or(attributes.alt)
        } else {
            attributes.alt
        };
    }
    let prepared = Prepared {
        block,
        kind,
        warnings: attributes.warnings,
        recaption: true,
        displays,
    };
    Ok(if replacing {
        Edit::Replace(prepared)
    } else {
        Edit::Insert(prepared)
    })
}

fn replacement_metadata<'a>(
    metadata: &BlockMetadata<'a>,
    title: Option<&TitleSlot<'a>>,
) -> (BlockMetadata<'a>, TitleSlot<'a>) {
    let mut inherited = metadata.clone();
    if inherited.has_prefix_events() {
        inherited.prefix_events = None;
    }
    (inherited, title.cloned().unwrap_or_default())
}

fn check_id(
    document: &Document<'_>,
    original: &Block<'_>,
    id: Option<&str>,
    replacing: bool,
    origin: &SourceLocation,
) -> Result<(), EditError> {
    let Some(id) = id else {
        return Ok(());
    };
    if id.is_empty() {
        return Err(failure(origin, "output ID must not be empty"));
    }
    if document.references.contains_key(id) && !(replacing && output_id(original) == Some(id)) {
        return Err(failure(
            origin,
            &format!("output ID is already in use: {id}"),
        ));
    }
    Ok(())
}

fn prepare_source<'a>(
    arena: &'a bumpalo::Bump,
    original: &Block<'a>,
    builder: &BlockBuilder,
    context: &GeneratedContext<'_, 'a>,
    origin: &SourceLocation,
) -> Result<Prepared<'a>, EditError> {
    let source = match &builder.content {
        super::super::builder::BuilderBody::Paragraph(source)
        | super::super::builder::BuilderBody::Literal(source)
        | super::super::builder::BuilderBody::Listing(source) => arena.alloc_str(source),
        super::super::builder::BuilderBody::Image(_)
        | super::super::builder::BuilderBody::UnorderedList(_)
        | super::super::builder::BuilderBody::ParagraphInlines(_) => {
            return Err(failure(origin, "source body is unsupported"));
        }
    };
    let mut block = original.clone();
    if let Some(metadata) = block.metadata_mut()
        && metadata.source_context.is_none()
    {
        metadata.source_context = Some(Arc::new(context.source.clone()));
    }
    let warnings =
        crate::grammar::replace_generated_source(arena, &mut block, source, context, origin)
            .map_err(|error| failure(origin, &error.to_string()))?;
    Ok(Prepared {
        block,
        kind: None,
        warnings,
        recaption: false,
        displays: false,
    })
}

/// After splicing, the only blocks we need to own are those needed for rollback.
enum Applied<'a> {
    Insert,
    Replace(Block<'a>),
    Remove(Block<'a>),
}

type Outcome = (Option<TargetId>, Vec<Warning>, Vec<Warning>);

fn transact<'a>(
    document: &mut Document<'a>,
    index: &mut TargetIndex,
    site: EditSite,
    mut edit: Edit<Prepared<'a>>,
    origin: &SourceLocation,
    local: bool,
) -> Result<Outcome, EditError> {
    let numbers = index.prepare_edit(document);
    let mut staged = *numbers;
    let (displays, warnings) = match &mut edit {
        Edit::Insert(prepared) | Edit::Replace(prepared) => {
            if prepared.recaption {
                caption(&mut prepared.block, prepared.kind, &mut staged, origin)?;
            }
            (prepared.displays, take(&mut prepared.warnings))
        }
        Edit::Remove => (false, Vec::new()),
    };
    let (blocks, position) = site
        .path
        .container_mut(document.blocks.editable_nodes_mut())
        .ok_or_else(|| failure(origin, "target container is absent"))?;
    // Catalog repair can fail. Until it succeeds the index still describes
    // the original tree, so only the splice needs to be undone.
    let applied = match edit {
        Edit::Insert(prepared) => {
            blocks.insert(position, prepared.block);
            Applied::Insert
        }
        Edit::Replace(prepared) => {
            let old = blocks
                .get_mut(position)
                .ok_or_else(|| failure(origin, "target is absent"))?;
            Applied::Replace(replace(old, prepared.block))
        }
        Edit::Remove => Applied::Remove(blocks.remove(position)),
    };
    if !local && let Err(error) = repair_catalogs(document) {
        // Repair is atomic and cannot move the parent container.
        let (blocks, position) = site
            .path
            .container_mut(document.blocks.editable_nodes_mut())
            .ok_or_else(|| failure(origin, "target container is absent"))?;
        match applied {
            Applied::Insert => {
                blocks.remove(position);
            }
            Applied::Replace(previous) => {
                let current = blocks
                    .get_mut(position)
                    .ok_or_else(|| failure(origin, "target is absent"))?;
                *current = previous;
            }
            Applied::Remove(previous) => blocks.insert(position, previous),
        }
        return Err(error);
    }
    *numbers = staged;
    let handle = match applied {
        Applied::Insert => Some(index.insert_before(site)),
        Applied::Replace(_) => {
            index.replace(&site);
            None
        }
        Applied::Remove(_) => {
            index.remove(&site.path);
            None
        }
    };
    let references = if local {
        Vec::new()
    } else {
        index.repaired_catalogs = Some(RepairedCatalogs {
            highest_footnote: highest_footnote(document),
        });
        reference_warnings(document, Some(index))
    };
    if displays {
        document.generated_displays.activate();
    }
    Ok((handle, references, warnings))
}

fn caption(
    block: &mut Block<'_>,
    kind: Option<crate::CaptionKind>,
    numbers: &mut CaptionNumbers,
    origin: &SourceLocation,
) -> Result<(), EditError> {
    let titled = block.title().is_some();
    let Some(metadata) = block.metadata_mut() else {
        return Ok(());
    };
    let Some(kind) = kind else {
        return Ok(());
    };
    if matches!(metadata.caption, Some(Caption::Numbered { kind: previous, number, .. }) if previous == kind && (number.is_some() || !titled))
    {
        return Ok(());
    }
    let Some(context) = &metadata.source_context else {
        return Ok(());
    };
    let mut caption = Caption::resolve(metadata, &context.attributes, kind);
    if let Caption::Numbered { number, .. } = &mut caption
        && titled
    {
        *number = Some(
            numbers
                .next_caption(kind, kind.source_counter(&context.attributes))
                .ok_or_else(|| failure(origin, "caption counter overflow"))?,
        );
    }
    metadata.caption = Some(caption);
    Ok(())
}

fn failure(origin: &SourceLocation, message: &str) -> EditError {
    EditError::new(origin.clone(), message)
}
