use super::{
    Block, BlockParsingMetadata, BlockStepKind, CalloutItemHead, CalloutScope, ConstructionMode,
    Cursor, DescriptionItemHead, DescriptionListScope, DescriptionStep, Direct, Error, ListEntry,
    ListItemHead, ListKind, ListMarker, ListPhase, ListStep, ListStepKind, OrdinaryListKind,
    OrdinaryListScope, ParserState,
    callouts::{
        read_at_callout_list_item, read_at_callout_parent_item, read_callout_child_after_principal,
        read_callout_list, read_callout_list_head, read_enter_callout_list,
        read_nested_list_content_metadata,
    },
    descriptions::{
        read_at_description_parent_item, read_check_line_is_description_list,
        read_description_auto_entry, read_description_continuation_prefix, read_description_list,
        read_description_list_additional_prefix, read_description_list_head,
        read_description_list_term_source, read_enter_description_list,
        read_list_continuation_ancestor_prefix, read_list_continuation_immediate_prefix,
        read_list_dangling_continuation, read_parent_item_continuation,
    },
    list_markers::{
        read_at_list_item_start, read_at_list_separator, read_at_nested_ordered_marker,
        read_at_nested_unordered_marker, read_at_open_ordered_marker,
        read_at_open_unordered_marker, read_callout_list_marker, read_excessive_list_item,
        read_nested_list_metadata_gap, read_ordered_list_marker, read_ordered_list_prefix,
        read_ordinary_list_scope, read_parsed_nested_list_metadata, read_unordered_list_marker,
        read_unordered_list_prefix,
    },
    macros::read_structural_block_boundaries,
    ordinary_lists::{
        read_ordered_child_after_attachment, read_ordered_child_after_principal, read_ordered_list,
        read_ordered_list_head, read_ordered_list_nested, read_ordered_list_nested_rest_prefix,
        read_ordered_list_rest_prefix, read_parent_is_none, read_unordered_child_after_attachment,
        read_unordered_child_after_principal, read_unordered_list, read_unordered_list_head,
        read_unordered_list_nested, read_unordered_list_nested_rest_prefix,
        read_unordered_list_rest_prefix,
    },
    read_enter_block, read_recognized_block_in_continuation, read_resume_at,
    tokens::{read_eol, read_whitespace},
};

// Reject disabled alternatives before they can register inline macros;
// Backtracking does not undo those registrations.
pub(super) fn read_list_continuation_allowed(reader: &mut Cursor<'_>, allow: bool) -> Option<()> {
    reader.check(allow.then_some(()).ok_or("continuation belongs to parent"))
}

// Parameterized list rule - allow_continuation controls whether list items can consume
// explicit continuations. Set to false when parsing lists inside continuation blocks
// to prevent nested lists from consuming parent-level continuations.
//
// A list attached to an item with `+` ends at an item of an enclosing
// list of the other type, as a nested list does.
pub(super) fn read_list_with_continuation<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    start: usize,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
    allow_continuation: bool,
    direct: Option<&Direct<'input>>,
) -> Option<Result<Block<'input>, Error>> {
    reader
        .attempt(|reader| read_excessive_list_item(reader, state, start, offset, block_metadata))
        .or_else(|| {
            reader.attempt(|reader| read_callout_list(reader, state, start, offset, block_metadata))
        })
        .or_else(|| {
            reader.attempt(|reader| {
                let scope = read_ordinary_list_scope(state, offset);
                reader
                    .attempt(|reader| {
                        read_unordered_list(
                            reader,
                            state,
                            start,
                            offset,
                            block_metadata,
                            scope.ordered,
                            allow_continuation,
                            false,
                            direct,
                        )
                    })
                    .or_else(|| {
                        read_ordered_list(
                            reader,
                            state,
                            start,
                            offset,
                            block_metadata,
                            scope.unordered,
                            allow_continuation,
                            false,
                            direct,
                        )
                    })
            })
        })
        .or_else(|| read_description_list(reader, state, start, offset, block_metadata))
}

pub(super) fn read_unordered_kind<'input>(
    reader: &mut Cursor<'input>,
    kind: ListKind<'input>,
) -> Option<OrdinaryListKind<'input>> {
    reader.check(if let ListKind::Unordered(kind) = kind {
        Ok(kind)
    } else {
        Err("not unordered")
    })
}

pub(super) fn read_ordered_kind<'input>(
    reader: &mut Cursor<'input>,
    kind: ListKind<'input>,
) -> Option<OrdinaryListKind<'input>> {
    reader.check(if let ListKind::Ordered(kind) = kind {
        Ok(kind)
    } else {
        Err("not ordered")
    })
}

pub(super) fn read_callout_kind<'input>(
    reader: &mut Cursor<'input>,
    kind: ListKind<'input>,
) -> Option<()> {
    reader.check(
        matches!(kind, ListKind::Callout)
            .then_some(())
            .ok_or("not callout"),
    )
}

pub(super) fn read_description_kind<'input>(
    reader: &mut Cursor<'input>,
    kind: ListKind<'input>,
) -> Option<()> {
    reader.check(
        matches!(kind, ListKind::Description)
            .then_some(())
            .ok_or("not description"),
    )
}

fn read_nested_same<'input>(
    reader: &mut Cursor<'input>,
    kind: OrdinaryListKind<'input>,
) -> Option<&'input str> {
    reader.check(kind.parent_same.ok_or("no same-type parent"))
}

pub(super) fn read_native_list_entry<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    entry: &ListEntry<'input>,
    parent_metadata: &BlockParsingMetadata<'input>,
) -> Option<Result<Block<'input>, Error>> {
    let depth = read_enter_block(reader, state, offset)?;
    let list = read_native_list_body(reader, state, offset, entry, parent_metadata)?;
    Some({
        drop(depth);
        list
    })
}

fn read_native_list_body<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    entry: &ListEntry<'input>,
    parent_metadata: &BlockParsingMetadata<'input>,
) -> Option<Result<Block<'input>, Error>> {
    reader
        .attempt(|reader| {
            let kind = read_unordered_kind(reader, entry.kind)?;
            let parent = read_nested_same(reader, kind)?;
            read_unordered_list_nested(
                reader,
                state,
                entry.start,
                offset,
                entry.metadata.as_deref().unwrap_or(parent_metadata),
                parent,
                kind.parent_other,
                kind.has_own_metadata,
            )
        })
        .or_else(|| {
            reader.attempt(|reader| {
                let kind = read_unordered_kind(reader, entry.kind)?;
                read_parent_is_none(reader, kind.parent_same)?;
                read_unordered_list(
                    reader,
                    state,
                    entry.start,
                    offset,
                    entry.metadata.as_deref().unwrap_or(parent_metadata),
                    kind.parent_other,
                    kind.allow_continuation,
                    !kind.has_own_metadata,
                    None,
                )
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                let kind = read_ordered_kind(reader, entry.kind)?;
                let parent = read_nested_same(reader, kind)?;
                read_ordered_list_nested(
                    reader,
                    state,
                    entry.start,
                    offset,
                    entry.metadata.as_deref().unwrap_or(parent_metadata),
                    parent,
                    kind.parent_other,
                    kind.has_own_metadata,
                )
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                let kind = read_ordered_kind(reader, entry.kind)?;
                read_parent_is_none(reader, kind.parent_same)?;
                read_ordered_list(
                    reader,
                    state,
                    entry.start,
                    offset,
                    entry.metadata.as_deref().unwrap_or(parent_metadata),
                    kind.parent_other,
                    kind.allow_continuation,
                    !kind.has_own_metadata,
                    None,
                )
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                read_callout_kind(reader, entry.kind)?;
                read_callout_list(
                    reader,
                    state,
                    entry.start,
                    offset,
                    entry.metadata.as_deref().unwrap_or(parent_metadata),
                )
            })
        })
        .or_else(|| {
            read_description_kind(reader, entry.kind)?;
            read_description_list(
                reader,
                state,
                entry.start,
                offset,
                entry.metadata.as_deref().unwrap_or(parent_metadata),
            )
        })
}

pub(super) fn read_description_list_ahead<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
) -> Option<()> {
    reader.absent(|reader| read_at_list_item_start(reader))?;
    reader.absent(|reader| read_at_callout_list_item(reader))?;
    reader.absent(|reader| read_at_description_parent_item(reader, state, offset))?;
    read_check_line_is_description_list(reader, state, offset)?;
    Some(())
}

fn read_nested_kind_allowed<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    kind: ListKind<'input>,
    metadata: &BlockParsingMetadata<'input>,
) -> Option<()> {
    reader
        .attempt(|reader| {
            read_callout_kind(reader, kind)?;
            read_structural_block_boundaries(reader, state, metadata)?;
            Some(())
        })
        .or_else(|| reader.absent(|reader| read_callout_kind(reader, kind)))
}

fn read_unordered_child_kind<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    current_marker: &'input str,
    parent_ordered_marker: Option<&'input str>,
    own: bool,
) -> Option<ListKind<'input>> {
    reader
        .attempt(|reader| {
            reader.absent(|reader| read_at_open_ordered_marker(reader, state, offset))?;
            reader.ahead(|reader| {
                reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
                read_ordered_list_marker(reader)?;
                read_whitespace(reader)?;
                Some(())
            })?;
            Some(ListKind::Ordered(OrdinaryListKind {
                parent_other: Some(current_marker),
                parent_same: None,
                allow_continuation: false,
                has_own_metadata: own,
            }))
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.ahead(|reader| {
                    read_at_nested_unordered_marker(reader, state, offset, current_marker)
                })?;
                Some(ListKind::Unordered(OrdinaryListKind {
                    parent_other: parent_ordered_marker,
                    parent_same: Some(current_marker),
                    allow_continuation: false,
                    has_own_metadata: own,
                }))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.absent(|reader| read_at_callout_parent_item(reader, state, offset))?;
                reader.ahead(|reader| read_at_callout_list_item(reader))?;
                Some(ListKind::Callout)
            })
        })
        .or_else(|| {
            reader.ahead(|reader| read_description_list_ahead(reader, state, offset))?;
            Some(ListKind::Description)
        })
}

pub(super) fn read_unordered_child_entry_with_metadata<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    metadata: &BlockParsingMetadata<'input>,
    current_marker: &'input str,
    parent_ordered_marker: Option<&'input str>,
) -> Option<ListEntry<'input>> {
    let start = reader.pos;
    let own =
        read_parsed_nested_list_metadata(reader, state, offset, metadata.parent_section_level)?;
    reader.skip(0, usize::MAX, |reader| {
        read_nested_list_metadata_gap(reader)
    })?;
    let kind = read_unordered_child_kind(
        reader,
        state,
        offset,
        current_marker,
        parent_ordered_marker,
        true,
    )?;
    read_nested_kind_allowed(reader, state, kind, &own)?;
    let span_end = reader.pos;
    Some(ListEntry {
        start,
        body_offset: span_end,
        metadata: Some(Box::new(own)),
        kind,
    })
}

pub(super) fn read_unordered_child_entry<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    metadata: &BlockParsingMetadata<'input>,
    current_marker: &'input str,
    parent_ordered_marker: Option<&'input str>,
) -> Option<ListEntry<'input>> {
    let start = reader.pos;
    let kind = read_unordered_child_kind(
        reader,
        state,
        offset,
        current_marker,
        parent_ordered_marker,
        false,
    )?;
    let content_metadata = reader
        .attempt(|reader| {
            read_callout_kind(reader, kind)?;
            let child = read_nested_list_content_metadata(metadata);
            Some(Some(Box::new(child)))
        })
        .or_else(|| {
            reader.attempt(|reader| {
                read_description_kind(reader, kind)?;
                let child = read_nested_list_content_metadata(metadata);
                Some(Some(Box::new(child)))
            })
        })
        .or(Some(None))?;
    Some(ListEntry {
        start,
        body_offset: start,
        metadata: content_metadata,
        kind,
    })
}

fn read_ordered_child_kind<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    current_marker: &'input str,
    parent_unordered_marker: Option<&'input str>,
    own: bool,
) -> Option<ListKind<'input>> {
    reader
        .attempt(|reader| {
            reader.absent(|reader| read_at_open_unordered_marker(reader, state, offset))?;
            reader.ahead(|reader| {
                reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
                read_unordered_list_marker(reader)?;
                read_whitespace(reader)?;
                Some(())
            })?;
            Some(ListKind::Unordered(OrdinaryListKind {
                parent_other: Some(current_marker),
                parent_same: None,
                allow_continuation: false,
                has_own_metadata: own,
            }))
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.ahead(|reader| {
                    read_at_nested_ordered_marker(reader, state, offset, current_marker)
                })?;
                Some(ListKind::Ordered(OrdinaryListKind {
                    parent_other: parent_unordered_marker,
                    parent_same: Some(current_marker),
                    allow_continuation: false,
                    has_own_metadata: own,
                }))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.absent(|reader| read_at_callout_parent_item(reader, state, offset))?;
                reader.ahead(|reader| read_at_callout_list_item(reader))?;
                Some(ListKind::Callout)
            })
        })
        .or_else(|| {
            reader.ahead(|reader| read_description_list_ahead(reader, state, offset))?;
            Some(ListKind::Description)
        })
}

pub(super) fn read_ordered_child_entry_with_metadata<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    metadata: &BlockParsingMetadata<'input>,
    current_marker: &'input str,
    parent_unordered_marker: Option<&'input str>,
) -> Option<ListEntry<'input>> {
    let start = reader.pos;
    let own =
        read_parsed_nested_list_metadata(reader, state, offset, metadata.parent_section_level)?;
    reader.skip(0, usize::MAX, |reader| {
        read_nested_list_metadata_gap(reader)
    })?;
    let kind = read_ordered_child_kind(
        reader,
        state,
        offset,
        current_marker,
        parent_unordered_marker,
        true,
    )?;
    read_nested_kind_allowed(reader, state, kind, &own)?;
    let span_end = reader.pos;
    Some(ListEntry {
        start,
        body_offset: span_end,
        metadata: Some(Box::new(own)),
        kind,
    })
}

pub(super) fn read_ordered_child_entry<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    metadata: &BlockParsingMetadata<'input>,
    current_marker: &'input str,
    parent_unordered_marker: Option<&'input str>,
) -> Option<ListEntry<'input>> {
    let start = reader.pos;
    let kind = read_ordered_child_kind(
        reader,
        state,
        offset,
        current_marker,
        parent_unordered_marker,
        false,
    )?;
    let content_metadata = reader
        .attempt(|reader| {
            read_callout_kind(reader, kind)?;
            let child = read_nested_list_content_metadata(metadata);
            Some(Some(Box::new(child)))
        })
        .or_else(|| {
            reader.attempt(|reader| {
                read_description_kind(reader, kind)?;
                let child = read_nested_list_content_metadata(metadata);
                Some(Some(Box::new(child)))
            })
        })
        .or(Some(None))?;
    Some(ListEntry {
        start,
        body_offset: start,
        metadata: content_metadata,
        kind,
    })
}

pub(super) fn read_committed_list_kind<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    metadata: &BlockParsingMetadata<'input>,
    allow: bool,
) -> Option<ListKind<'input>> {
    reader
        .attempt(|reader| {
            read_at_callout_list_item(reader)?;
            read_structural_block_boundaries(reader, state, metadata)?;
            read_callout_list_marker(reader)?;
            Some(ListKind::Callout)
        })
        .or_else(|| reader.attempt(|reader| read_ordinary_list_kind(reader, state, offset, allow)))
        .or_else(|| {
            read_description_list_ahead(reader, state, offset)?;
            read_description_list_term_source(reader)?;
            Some(ListKind::Description)
        })
}

pub(super) fn read_first_callout_list_item<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    base: usize,
    metadata: &BlockParsingMetadata<'input>,
) -> Option<(CalloutItemHead<'input>, CalloutScope, usize)> {
    read_resume_at(reader, offset)?;
    read_at_callout_list_item(reader)?;
    read_structural_block_boundaries(reader, state, metadata)?;
    let scope = read_enter_callout_list(state, base);
    let head = read_callout_list_head(reader, state, base, metadata)?;
    let end = reader.pos;
    Some((head, scope, end))
}

pub(super) fn read_next_callout_list_item<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    base: usize,
    metadata: &BlockParsingMetadata<'input>,
) -> Option<(Option<CalloutItemHead<'input>>, usize)> {
    read_resume_at(reader, offset)?;
    let head = reader.attempt(|reader| {
        reader.skip_newlines();
        read_callout_list_head(reader, state, base, metadata)
    });
    let end = reader.pos;
    Some((head, end))
}

pub(super) fn read_first_description_list_item<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    base: usize,
    metadata: &BlockParsingMetadata<'input>,
) -> Option<(
    DescriptionItemHead<'input>,
    Option<DescriptionListScope<'input>>,
    usize,
)> {
    read_resume_at(reader, offset)?;
    read_description_list_ahead(reader, state, base)?;
    let parent = read_enter_description_list(state, base);
    let head = reader
        .attempt(|reader| read_description_list_head(reader, state, base, metadata))
        .or_else(|| reader.reject("description list term"))?;
    let end = reader.pos;
    Some((head, parent, end))
}

pub(super) fn read_next_description_list_item<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    base: usize,
    metadata: &BlockParsingMetadata<'input>,
    parent: Option<DescriptionListScope<'input>>,
) -> Option<(Option<DescriptionItemHead<'input>>, usize)> {
    read_resume_at(reader, offset)?;
    reader.attempt(|reader| read_parent_item_continuation(reader, state, base));
    let head = reader.attempt(|reader| {
        read_description_list_additional_prefix(reader, state, base, parent)?;
        read_description_list_head(reader, state, base, metadata)
    });
    let end = reader.pos;
    Some((head, end))
}

fn read_continuing_description(reader: &mut Cursor<'_>, actual: bool) -> Option<()> {
    reader.check(
        actual
            .then_some(())
            .ok_or("no active description continuation group"),
    )
}

pub(super) fn read_description_list_next<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    base: usize,
    metadata: &BlockParsingMetadata<'input>,
    delimiter: &'input str,
    continuing: bool,
) -> Option<DescriptionStep<'input>> {
    read_resume_at(reader, offset)?;
    reader
        .attempt(|reader| {
            read_continuing_description(reader, continuing)?;
            read_description_continuation_prefix(reader, state, base)?;
            let block = read_recognized_block_in_continuation(
                reader,
                state,
                base,
                metadata.parent_section_level,
                Some(ListMarker::Description(delimiter)),
                ConstructionMode::Ordered,
            )?;
            let end = reader.pos;
            Some(DescriptionStep {
                child: Some(block),
                end,
                continuing: true,
                warn_on_error: false,
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                read_eol(reader)?;
                read_description_continuation_prefix(reader, state, base)?;
                let block = read_recognized_block_in_continuation(
                    reader,
                    state,
                    base,
                    metadata.parent_section_level,
                    Some(ListMarker::Description(delimiter)),
                    ConstructionMode::Ordered,
                )?;
                let end = reader.pos;
                Some(DescriptionStep {
                    child: Some(block),
                    end,
                    continuing: true,
                    warn_on_error: false,
                })
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                read_eol(reader)?;
                let entry = read_description_auto_entry(reader, state, base, metadata)?;
                let end = reader.pos;
                Some(DescriptionStep {
                    child: Some(Ok(BlockStepKind::List(entry))),
                    end,
                    continuing: false,
                    warn_on_error: true,
                })
            })
        })
        .or_else(|| {
            Some(DescriptionStep {
                child: None,
                end: offset,
                continuing: false,
                warn_on_error: false,
            })
        })
}

fn read_ordinary_list_kind<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    allow: bool,
) -> Option<ListKind<'input>> {
    let scope = read_ordinary_list_scope(state, offset);
    reader
        .attempt(|reader| {
            reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
            read_unordered_list_marker(reader)?;
            reader.ahead(|reader| read_whitespace(reader))?;
            Some(ListKind::Unordered(OrdinaryListKind {
                parent_other: scope.ordered,
                parent_same: None,
                allow_continuation: allow,
                has_own_metadata: true,
            }))
        })
        .or_else(|| {
            reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
            read_ordered_list_marker(reader)?;
            reader.ahead(|reader| read_whitespace(reader))?;
            Some(ListKind::Ordered(OrdinaryListKind {
                parent_other: scope.unordered,
                parent_same: None,
                allow_continuation: allow,
                has_own_metadata: true,
            }))
        })
}

fn read_list_phase(reader: &mut Cursor<'_>, actual: ListPhase, expected: ListPhase) -> Option<()> {
    reader.check(
        (actual == expected)
            .then_some(())
            .ok_or("different list phase"),
    )
}

pub(super) fn read_first_ordinary_list_item<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    base: usize,
    kind: ListKind<'input>,
    metadata: &BlockParsingMetadata<'input>,
) -> Option<(
    ListItemHead<'input>,
    Option<OrdinaryListScope<'input>>,
    usize,
)> {
    read_resume_at(reader, offset)?;
    reader
        .attempt(|reader| {
            let kind = read_unordered_kind(reader, kind)?;
            let prefix = read_unordered_list_prefix(reader, state, base)?;
            let empty_start = reader.pos;
            let head = read_unordered_list_head(
                reader,
                state,
                base,
                metadata,
                prefix.0,
                prefix.1,
                empty_start,
                kind.parent_other,
            )?;
            let end = reader.pos;
            Some((head, prefix.2, end))
        })
        .or_else(|| {
            let kind = read_ordered_kind(reader, kind)?;
            let prefix = read_ordered_list_prefix(reader, state, base)?;
            let empty_start = reader.pos;
            let head = read_ordered_list_head(
                reader,
                state,
                base,
                metadata,
                prefix.0,
                prefix.1,
                empty_start,
                kind.parent_other,
            )?;
            let end = reader.pos;
            Some((head, prefix.2, end))
        })
}

#[expect(
    clippy::too_many_arguments,
    reason = "list readers carry the cursor, parser state, current marker and parent context"
)]
#[expect(
    clippy::too_many_lines,
    reason = "keep alternatives in recognition order with their commit points"
)]
pub(super) fn read_list_next<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    base: usize,
    kind: ListKind<'input>,
    base_marker: &'input str,
    marker: &'input str,
    metadata: &BlockParsingMetadata<'input>,
    phase: ListPhase,
) -> Option<ListStep<'input>> {
    read_resume_at(reader, offset)?;
    reader
        .attempt(|reader| {
            read_list_phase(reader, phase, ListPhase::AfterPrincipal)?;
            let entry = reader
                .attempt(|reader| {
                    let kind = read_unordered_kind(reader, kind)?;
                    read_unordered_child_after_principal(
                        reader,
                        state,
                        base,
                        metadata,
                        marker,
                        kind.parent_other,
                    )
                })
                .or_else(|| {
                    reader.attempt(|reader| {
                        let kind = read_ordered_kind(reader, kind)?;
                        read_ordered_child_after_principal(
                            reader,
                            state,
                            base,
                            metadata,
                            marker,
                            kind.parent_other,
                        )
                    })
                })
                .or_else(|| {
                    read_callout_kind(reader, kind)?;
                    read_callout_child_after_principal(reader, state, base, metadata)
                })?;
            let end = reader.pos;
            Some(ListStep {
                kind: ListStepKind::List(entry),
                end,
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                read_list_phase(reader, phase, ListPhase::Attachments)?;
                reader.absent(|reader| read_at_list_separator(reader))?;
                reader
                    .attempt(|reader| {
                        let parent = reader
                            .attempt(|reader| {
                                let kind = read_unordered_kind(reader, kind)?;
                                Some((Some(ListMarker::Unordered(marker)), kind.allow_continuation))
                            })
                            .or_else(|| {
                                reader.attempt(|reader| {
                                    let kind = read_ordered_kind(reader, kind)?;
                                    Some((
                                        Some(ListMarker::Ordered(marker)),
                                        kind.allow_continuation,
                                    ))
                                })
                            })
                            .or_else(|| {
                                read_callout_kind(reader, kind)?;
                                Some((None, true))
                            })?;
                        reader
                            .attempt(|reader| {
                                read_list_continuation_immediate_prefix(reader, state, base)
                            })
                            .or_else(|| {
                                read_list_continuation_allowed(reader, parent.1)?;
                                read_list_continuation_ancestor_prefix(reader, state, base)?;
                                Some(())
                            })?;
                        let block = read_recognized_block_in_continuation(
                            reader,
                            state,
                            base,
                            metadata.parent_section_level,
                            parent.0,
                            ConstructionMode::Ordered,
                        )?;
                        let end = reader.pos;
                        Some(ListStep {
                            kind: ListStepKind::block(block),
                            end,
                        })
                    })
                    .or_else(|| {
                        let entry = reader
                            .attempt(|reader| {
                                let kind = read_unordered_kind(reader, kind)?;
                                read_unordered_child_after_attachment(
                                    reader,
                                    state,
                                    base,
                                    metadata,
                                    marker,
                                    kind.parent_other,
                                )
                            })
                            .or_else(|| {
                                let kind = read_ordered_kind(reader, kind)?;
                                read_ordered_child_after_attachment(
                                    reader,
                                    state,
                                    base,
                                    metadata,
                                    marker,
                                    kind.parent_other,
                                )
                            })?;
                        let end = reader.pos;
                        Some(ListStep {
                            kind: ListStepKind::List(entry),
                            end,
                        })
                    })
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                read_list_phase(reader, phase, ListPhase::Sibling)?;
                let head = reader
                    .attempt(|reader| {
                        let kind = read_unordered_kind(reader, kind)?;
                        reader
                            .attempt(|reader| {
                                let parent = read_nested_same(reader, kind)?;
                                read_unordered_list_nested_rest_prefix(
                                    reader,
                                    state,
                                    base,
                                    parent,
                                    base_marker,
                                )?;
                                Some(())
                            })
                            .or_else(|| {
                                read_parent_is_none(reader, kind.parent_same)?;
                                read_unordered_list_rest_prefix(
                                    reader,
                                    state,
                                    base,
                                    kind.parent_other,
                                    base_marker,
                                )?;
                                Some(())
                            })?;
                        let item_start = reader.pos;
                        reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
                        let marker = read_unordered_list_marker(reader)?;
                        read_unordered_list_head(
                            reader,
                            state,
                            base,
                            metadata,
                            marker,
                            item_start,
                            item_start,
                            kind.parent_other,
                        )
                    })
                    .or_else(|| {
                        let kind = read_ordered_kind(reader, kind)?;
                        reader
                            .attempt(|reader| {
                                let parent = read_nested_same(reader, kind)?;
                                read_ordered_list_nested_rest_prefix(
                                    reader,
                                    state,
                                    base,
                                    parent,
                                    base_marker,
                                )?;
                                Some(())
                            })
                            .or_else(|| {
                                read_parent_is_none(reader, kind.parent_same)?;
                                read_ordered_list_rest_prefix(
                                    reader,
                                    state,
                                    base,
                                    kind.parent_other,
                                    base_marker,
                                )?;
                                Some(())
                            })?;
                        let item_start = reader.pos;
                        reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
                        let marker = read_ordered_list_marker(reader)?;
                        read_ordered_list_head(
                            reader,
                            state,
                            base,
                            metadata,
                            marker,
                            item_start,
                            item_start,
                            kind.parent_other,
                        )
                    })?;
                let end = reader.pos;
                Some(ListStep {
                    kind: ListStepKind::Continue(Some(head)),
                    end,
                })
            })
        })
        .or_else(|| {
            Some(ListStep {
                kind: ListStepKind::Continue(None),
                end: offset,
            })
        })
}

pub(super) fn read_list_item_end<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    base: usize,
    allow: bool,
) -> Option<usize> {
    read_resume_at(reader, offset)?;
    reader.attempt(|reader| {
        read_list_continuation_allowed(reader, allow)?;
        read_list_dangling_continuation(reader, state)?;
        Some(())
    });
    reader.attempt(|reader| read_parent_item_continuation(reader, state, base));
    let end = reader.pos;
    Some(end)
}

#[inline]
pub(super) fn read_raw_unordered_list_marker<'input>(
    reader: &mut Cursor<'input>,
) -> Option<&'input str> {
    reader.capture(|reader| {
        reader
            .attempt(|reader| reader.skip(1, usize::MAX, |reader| reader.literal("*")))
            .or_else(|| reader.literal("-"))
    })
}
