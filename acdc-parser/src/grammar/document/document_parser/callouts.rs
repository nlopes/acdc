use super::{
    Block, BlockParsingMetadata, CalloutItem, CalloutItemHead, CalloutListItem, CalloutScope,
    Cursor, Error, ListEntry, ListKind, OrdinaryListKind, ParserState, build_callout_list,
    calculate_item_end,
    descriptions::{
        read_check_line_is_description_list, read_list_dangling_continuation,
        read_list_explicit_continuation_ancestor, read_list_explicit_continuation_immediate,
        read_parent_item_continuation,
    },
    list_markers::{
        read_at_list_separator, read_at_ordinary_parent_item, read_attribute_or_anchor_line_match,
        read_callout_list_marker, read_ordered_list_marker, read_parsed_nested_list_metadata,
        read_unordered_list_marker,
    },
    list_steps::{read_description_list_ahead, read_native_list_entry},
    macros::read_structural_block_boundaries,
    ordinary_lists::read_list_item_principal,
    tokens::{read_eol, read_whitespace},
};

// Only a column-one marker with nonempty text starts a callout item.
// This probe is also used by list boundaries without parsing child macros.
pub(super) fn read_at_callout_list_item(reader: &mut Cursor<'_>) -> Option<()> {
    reader.ahead(|reader| {
        read_callout_list_marker(reader)?;
        reader.skip(1, usize::MAX, |reader| read_whitespace(reader))?;
        reader.character(
            |c| !matches!(c, ' ' | '\t' | '\r' | '\n'),
            "[^' ' | '\\t' | '\\r' | '\\n']",
        )?;
        Some(())
    })
}

// Stop child lists and attached paragraphs before the next parent item,
// leaving its marker for callout_list_rest_item. The offset check keeps
// markers in reparsed delimited blocks outside this boundary.
pub(super) fn read_at_callout_parent_item<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
) -> Option<()> {
    read_at_callout_list_item(reader)?;
    reader.check(
        (state.callout_list_offset == Some(state.list_scope_offset(offset)))
            .then_some(())
            .ok_or("not a callout parent"),
    )
}

// Save the enclosing scope for callout_list to restore after parsing its
// items. Keep pending verbatim references local for validation,
// since child listings add their own references to the shared catalog.
pub(super) fn read_enter_callout_list(state: &mut ParserState<'_>, offset: usize) -> CalloutScope {
    let parent = state
        .callout_list_offset
        .replace(state.list_scope_offset(offset));
    (parent, std::mem::take(&mut state.pending_callouts))
}

pub(super) fn read_callout_list<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    start: usize,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
) -> Option<Result<Block<'input>, Error>> {
    read_at_callout_list_item(reader)?;
    read_structural_block_boundaries(reader, state, block_metadata)?;
    let scope = read_enter_callout_list(state, offset);
    let first = read_callout_list_item(reader, state, offset, block_metadata)?;
    let rest = reader.collect(0, usize::MAX, |reader| {
        read_callout_list_rest_item(reader, state, offset, block_metadata)
    })?;
    let span_end = reader.pos;
    Some((|| {
        let (parent, callouts) = scope;
        state.callout_list_offset = parent;
        state.pending_callouts.clear();
        tracing::debug!("Found callout list block");
        let mut content = vec![first?];
        for item in rest {
            content.push(item?);
        }
        let end = content
            .last()
            .map_or(span_end, |(_, _, item_end)| *item_end);

        Ok(build_callout_list(
            state,
            block_metadata,
            state.create_location(start + offset, end + offset),
            content,
            &callouts,
        ))
    })())
}

// A dropped `+` before this item leaves no line break to consume.
fn read_callout_list_rest_item<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
) -> Option<Result<(CalloutListItem<'input>, String, usize), Error>> {
    reader.skip_newlines();
    let item = read_callout_list_item(reader, state, offset, block_metadata)?;
    reader.check(Ok(item))
}

// Probe for an implicit child without consuming input. A parent marker
// takes precedence even when its text contains a description delimiter,
// and an item of an enclosing ordinary list ends the callout list.
fn read_callout_child_marker<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
) -> Option<()> {
    reader.absent(|reader| read_at_callout_parent_item(reader, state, offset))?;
    reader.absent(|reader| read_at_ordinary_parent_item(reader, state, offset))?;
    reader
        .attempt(|reader| {
            reader.ahead(|reader| {
                reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
                reader
                    .attempt(|reader| read_unordered_list_marker(reader).map(|_| ()))
                    .or_else(|| read_ordered_list_marker(reader).map(|_| ()))?;
                read_whitespace(reader)?;
                Some(())
            })
        })
        .or_else(|| read_check_line_is_description_list(reader, state, offset))?;
    Some(())
}

// Attach an implicit child before callout_list_item handles explicit `+`
// blocks. Metadata must be adjacent to the principal text; a blank line
// before metadata starts a separate list.
fn read_callout_list_nested<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
) -> Option<Result<Block<'input>, Error>> {
    let entry = read_callout_child_after_principal(reader, state, offset, block_metadata)?;
    read_native_list_entry(reader, state, offset, &entry, block_metadata)
}

pub(super) fn read_callout_child_after_principal<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
) -> Option<ListEntry<'input>> {
    read_eol(reader)?;
    reader
        .attempt(|reader| {
            reader.ahead(|reader| {
                reader.skip(1, usize::MAX, |reader| {
                    read_attribute_or_anchor_line_match(reader, state)?;
                    reader.skip_newlines();
                    Some(())
                })?;
                read_callout_child_marker(reader, state, offset)?;
                Some(())
            })?;
            let start = reader.pos;
            let metadata = read_parsed_nested_list_metadata(
                reader,
                state,
                offset,
                block_metadata.parent_section_level,
            )?;
            let kind = read_callout_child_kind(reader, state, offset)?;
            let body_offset = reader.pos;
            Some(ListEntry {
                start,
                body_offset,
                metadata: Some(Box::new(metadata)),
                kind,
            })
        })
        .or_else(|| {
            reader.skip_newlines();
            read_callout_child_marker(reader, state, offset)?;
            let start = reader.pos;
            let metadata = read_nested_list_content_metadata(block_metadata);
            let kind = read_callout_child_kind(reader, state, offset)?;
            let body_offset = reader.pos;
            Some(ListEntry {
                start,
                body_offset,
                metadata: Some(Box::new(metadata)),
                kind,
            })
        })
}

fn read_callout_child_kind<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
) -> Option<ListKind<'input>> {
    reader
        .attempt(|reader| {
            reader.ahead(|reader| {
                reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
                read_unordered_list_marker(reader)?;
                read_whitespace(reader)?;
                Some(())
            })?;
            Some(ListKind::Unordered(OrdinaryListKind {
                parent_other: None,
                parent_same: None,
                allow_continuation: false,
                has_own_metadata: true,
            }))
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.ahead(|reader| {
                    reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
                    read_ordered_list_marker(reader)?;
                    read_whitespace(reader)?;
                    Some(())
                })?;
                Some(ListKind::Ordered(OrdinaryListKind {
                    parent_other: None,
                    parent_same: None,
                    allow_continuation: false,
                    has_own_metadata: true,
                }))
            })
        })
        .or_else(|| {
            reader.ahead(|reader| read_description_list_ahead(reader, state, offset))?;
            Some(ListKind::Description)
        })
}

// Inherit section context and text settings without copying the parent's
// ID, title, or style onto a child that has no metadata of its own.
pub(super) fn read_nested_list_content_metadata<'input>(
    parent: &BlockParsingMetadata<'input>,
) -> BlockParsingMetadata<'input> {
    BlockParsingMetadata {
        parent_section_level: parent.parent_section_level,
        substitutions: parent.substitutions,
        hardbreaks: parent.hardbreaks,
        ..BlockParsingMetadata::default()
    }
}

fn read_callout_list_item<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
) -> Option<Result<CalloutItem<'input>, Error>> {
    let head = read_callout_list_head(reader, state, offset, block_metadata)?;
    let nested = reader.attempt(|reader| {
        reader.absent(|reader| read_at_list_separator(reader))?;
        read_callout_list_nested(reader, state, offset, block_metadata)
    });
    let explicit_continuations = reader.collect(0, usize::MAX, |reader| {
        reader.absent(|reader| read_at_list_separator(reader))?;
        reader
            .attempt(|reader| {
                read_list_explicit_continuation_immediate(
                    reader,
                    state,
                    offset,
                    block_metadata,
                    None,
                )
            })
            .or_else(|| {
                read_list_explicit_continuation_ancestor(
                    reader,
                    state,
                    offset,
                    block_metadata,
                    None,
                )
            })
    })?;
    reader.attempt(|reader| read_list_dangling_continuation(reader, state));
    reader.attempt(|reader| read_parent_item_continuation(reader, state, offset));
    let span_end = reader.pos;
    Some({
        let blocks = nested.into_iter().chain(explicit_continuations).collect();
        head.finish(state, blocks, span_end, offset)
    })
}

pub(super) fn read_callout_list_head<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
) -> Option<CalloutItemHead<'input>> {
    let span_start = reader.pos;
    read_at_callout_list_item(reader)?;
    let marker = read_callout_list_marker(reader)?;
    read_whitespace(reader)?;
    let first_line_start = reader.pos;
    // Parse first line (principal text)
    let first_line = reader.line();
    // Parse continuation lines that are part of the same paragraph
    // Stop at list markers, explicit continuations, blank lines, or block attributes.
    let continuation_lines = reader.collect(0, usize::MAX, |reader| {
        read_eol(reader)?;
        read_callout_list_principal_line(reader, state, offset)
    })?;
    let first_line_end = reader.pos;
    let principal = read_list_item_principal(
        state,
        offset,
        block_metadata,
        first_line_start,
        first_line_end,
        first_line,
        &continuation_lines,
    );
    Some({
        CalloutItemHead {
            principal,
            marker,
            start: span_start,
            end: calculate_item_end(
                first_line.is_empty() && continuation_lines.is_empty(),
                span_start,
                first_line_end,
            ),
        }
    })
}

pub(super) fn read_callout_list_principal_line<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
) -> Option<&'input str> {
    reader.absent(|reader| read_at_callout_list_item(reader))?;
    reader.absent(|reader| read_check_line_is_description_list(reader, state, offset))?;
    reader.absent(|reader| {
        reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
        reader
            .attempt(|reader| read_unordered_list_marker(reader).map(|_| ()))
            .or_else(|| reader.attempt(|reader| read_ordered_list_marker(reader).map(|_| ())))
            .or_else(|| reader.literal("["))
            .or_else(|| {
                reader.attempt(|reader| {
                    reader.literal("+")?;
                    reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
                    read_eol(reader)?;
                    Some(())
                })
            })
            .or_else(|| read_eol(reader))?;
        Some(())
    })?;
    Some(reader.line())
}
