use super::super::{
    BlockBuilder, SourceContext, TargetId,
    finalization::repair_document,
    query::{TargetIndex, output_id},
    traversal::{BlockPath, highest_footnote},
};
use super::DocumentEditor;
use crate::{
    Block, BlockMetadata, Caption, Document, SourceLocation, TitleSlot, Warning,
    extensions::EditError, grammar::GeneratedContext, parsed::OwnedInput,
};

pub(super) enum Edit {
    Insert(BlockBuilder),
    Replace(BlockBuilder),
    Remove,
}

impl DocumentEditor<'_> {
    pub(super) fn apply(&mut self, target: &TargetId, edit: &Edit) -> Result<TargetId, EditError> {
        let path = self.path(target)?;
        let origin = self.location(target);
        let settings = (self.result.mode, self.result.nesting_limits);
        let identity = self.result.session.identity().clone();
        let index = self
            .result
            .targets
            .get_mut()
            .ok_or_else(|| failure(&origin, "query index is absent"))?;
        let (new_target, reference_warnings, construction_warnings) =
            self.result.parsed.with_document_mut(|owner, document| {
                let prepared = prepare(owner, document, &path, edit, settings, &origin, &identity)?;
                let mut candidate_index = index.clone();
                candidate_index.prepare_edit(document);
                let outcome = transact(
                    document,
                    &mut candidate_index,
                    target,
                    &path,
                    edit,
                    prepared,
                    &origin,
                )?;
                *index = candidate_index;
                Ok::<_, EditError>(outcome)
            })?;
        self.result.session.deferred.retain(|request| {
            index
                .entry(request.target())
                .and_then(|entry| {
                    entry
                        .path
                        .get(self.result.parsed.document_storage().blocks.nodes())
                })
                .is_some_and(|block| matches!(block, Block::Extension(_)))
        });
        self.result
            .parsed
            .replace_reference_warnings(reference_warnings);
        self.result
            .parsed
            .append_extension_warnings(construction_warnings);
        index.reserve_warnings(&self.result.parsed);
        Ok(new_target)
    }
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
    edit: &Edit,
    (mode, nesting_limits): (crate::CompatibilityMode, crate::NestingLimits),
    origin: &SourceLocation,
    identity: &super::super::target::DocumentIdentity,
) -> Result<Option<Prepared<'a>>, EditError> {
    let (builder, replacing) = match edit {
        Edit::Insert(builder) => (builder, false),
        Edit::Replace(builder) => (builder, true),
        Edit::Remove => return Ok(None),
    };
    let original = path
        .get(document.blocks.nodes())
        .ok_or_else(|| failure(origin, "target is absent"))?;
    if original.metadata().is_none() {
        return Err(failure(origin, "target has no block construction context"));
    }
    if replacing && matches!(original, Block::Section(_)) {
        return Err(failure(
            origin,
            "target is not a replaceable ordinary block",
        ));
    }
    if builder.id.as_deref() == Some("") {
        return Err(failure(origin, "output ID must not be empty"));
    }
    let context = original
        .metadata()
        .and_then(|metadata| metadata.source_context.as_deref())
        .cloned()
        .unwrap_or_else(|| SourceContext {
            attributes: document.attributes.clone(),
            mode,
        });
    let inline_context = GeneratedContext {
        nesting_limits,
        source: &context,
        footnotes: path.footnotes(document),
        next_footnote: highest_footnote(document)
            .checked_add(1)
            .ok_or_else(|| failure(origin, "too many footnotes"))?,
    };
    let arena = owner.edit_arena();
    if builder.source_body {
        return prepare_source(arena, original, builder, &inline_context, origin).map(Some);
    }
    let (mut inherited, title) = if replacing {
        (
            original.metadata().cloned().unwrap_or_default(),
            original.title().cloned().unwrap_or_default(),
        )
    } else {
        (BlockMetadata::default(), TitleSlot::default())
    };
    inherited.prefix_events = None;
    let mut attributes = crate::grammar::prepare_generated(
        arena,
        builder,
        inherited,
        title,
        origin,
        &origin.location,
        |input| Ok(inline_context.state(input, arena)),
    )
    .map_err(|error| error.into_edit_error(origin))?;
    attributes.metadata.source_context = Some(std::sync::Arc::new(context));
    let kind = builder.caption_kind(attributes.metadata.style.as_deref());
    let id = builder
        .id
        .as_deref()
        .or_else(|| attributes.metadata.id_anchor().map(|anchor| &*anchor.id));
    check_id(document, original, id, replacing, origin)?;
    let mut block = builder
        .clone()
        .build(
            arena,
            origin.location.clone(),
            attributes.metadata,
            attributes.title,
            |inline| {
                inline.build(arena, &origin.location, |request, nodes| {
                    request.build_into(document, identity, origin, nodes)
                })
            },
        )
        .map_err(|error| failure(origin, &error.to_string()))?;
    if let Block::Image(image) = &mut block {
        let inherited_alt = if replacing && let Block::Image(image) = original {
            image.alt.clone()
        } else {
            None
        };
        image.alt = if attributes.explicit_alt {
            attributes.alt
        } else {
            inherited_alt.or(attributes.alt)
        };
    }
    Ok(Some(Prepared {
        block,
        kind,
        warnings: attributes.warnings,
        recaption: true,
        displays: builder.has_displays(),
    }))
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
    if let Some(metadata) = block.metadata_mut() {
        metadata.source_context = Some(std::sync::Arc::new(context.source.clone()));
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

type Outcome = (TargetId, Vec<Warning>, Vec<Warning>);

fn transact<'a>(
    document: &mut Document<'a>,
    index: &mut TargetIndex,
    target: &TargetId,
    path: &BlockPath,
    edit: &Edit,
    mut prepared: Option<Prepared<'a>>,
    origin: &SourceLocation,
) -> Result<Outcome, EditError> {
    let displays = prepared.as_ref().is_some_and(|prepared| prepared.displays);
    if let Some(prepared) = &mut prepared
        && prepared.recaption
    {
        caption(&mut prepared.block, prepared.kind, index, origin)?;
    }
    let (blocks, position) = path
        .container_mut(document.blocks.nodes_mut())
        .ok_or_else(|| failure(origin, "target container is absent"))?;
    let warnings = prepared
        .as_mut()
        .map_or_else(Vec::new, |prepared| std::mem::take(&mut prepared.warnings));
    // The staged index can be discarded. Keep the displaced block so an
    // unsuccessful catalog repair only needs to undo this one splice.
    let (handle, previous) = match edit {
        Edit::Insert(_) => {
            let handle = index
                .insert_before(target)
                .ok_or_else(|| failure(origin, "target is absent"))?;
            blocks.insert(
                position,
                prepared
                    .ok_or_else(|| failure(origin, "construction is absent"))?
                    .block,
            );
            (handle, None)
        }
        Edit::Replace(_) => {
            let old = blocks
                .get_mut(position)
                .ok_or_else(|| failure(origin, "target is absent"))?;
            let previous = std::mem::replace(
                old,
                prepared
                    .ok_or_else(|| failure(origin, "construction is absent"))?
                    .block,
            );
            index.replace(target);
            (target.clone(), Some(previous))
        }
        Edit::Remove => {
            index.remove(target);
            (target.clone(), Some(blocks.remove(position)))
        }
    };
    let references = match repair_document(document, Some(index)) {
        Ok(warnings) => warnings,
        Err(error) => {
            // Repair is atomic and cannot move the parent container.
            let (blocks, position) = path
                .container_mut(document.blocks.nodes_mut())
                .ok_or_else(|| failure(origin, "target container is absent"))?;
            let inserted = usize::from(!matches!(edit, Edit::Remove));
            blocks.splice(position..position + inserted, previous);
            return Err(error);
        }
    };
    if displays {
        document.generated_displays.activate();
    }
    Ok((handle, references, warnings))
}

fn caption(
    block: &mut Block<'_>,
    kind: Option<crate::CaptionKind>,
    index: &mut TargetIndex,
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
            index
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
