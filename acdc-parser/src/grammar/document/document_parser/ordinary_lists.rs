use super::{
    Block, BlockParsingMetadata, Cursor, Direct, Error, InlineNode, ListEntry, ListItem,
    ListItemCheckedStatus, ListItemHead, ListItems, ListMarker, OrdinaryListLayout, ParserState,
    assemble_principal_text, build_ordinary_list, calculate_item_end,
    callouts::read_at_callout_list_item,
    descriptions::{
        read_list_dangling_continuation, read_list_explicit_continuation_ancestor,
        read_list_explicit_continuation_immediate, read_parent_item_continuation,
    },
    list_markers::{
        read_at_enclosing_ordered_marker, read_at_enclosing_unordered_marker,
        read_at_list_separator, read_at_nested_ordered_marker, read_at_nested_unordered_marker,
        read_at_ordered_marker_ahead, read_at_unordered_marker_ahead,
        read_nested_ordered_child_after_metadata, read_nested_unordered_child_after_metadata,
        read_ordered_list_marker, read_ordered_list_prefix,
        read_ordered_list_principal_continuation, read_unordered_list_marker,
        read_unordered_list_prefix, read_unordered_list_principal_continuation,
    },
    list_steps::{
        read_list_continuation_allowed, read_native_list_entry, read_ordered_child_entry,
        read_ordered_child_entry_with_metadata, read_unordered_child_entry,
        read_unordered_child_entry_with_metadata,
    },
    process_inlines,
    tokens::{read_comment_line, read_eol, read_whitespace},
};

#[expect(
    clippy::too_many_arguments,
    reason = "list readers carry the cursor, parser state, current marker and parent context"
)]
pub(super) fn read_unordered_list<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    start: usize,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
    parent_ordered_marker: Option<&'input str>,
    allow_continuation: bool,
    is_nested: bool,
    direct: Option<&Direct<'input>>,
) -> Option<Result<Block<'input>, Error>> {
    let prefix = read_unordered_list_prefix(reader, state, offset)?;
    let batch = {
        let item = read_unordered_list_item_after_marker(
            reader,
            state,
            offset,
            block_metadata,
            allow_continuation,
            prefix.0,
            prefix.1,
            parent_ordered_marker,
        )?;
        Some(ListItems::first(item, direct))
    }?;
    reader.skip(0, usize::MAX, |reader| {
        let item = read_unordered_list_rest_item(
            reader,
            state,
            offset,
            block_metadata,
            parent_ordered_marker,
            allow_continuation,
            prefix.0,
        )?;
        {
            batch.borrow_mut().push(item, direct);

            Some(())
        }
    })?;
    Some((|| {
        tracing::debug!("Found unordered list block");
        state.ordinary_list_scope = prefix.2;
        let (items, end) = batch.into_inner().finish()?;

        Ok(build_ordinary_list(
            state,
            block_metadata,
            OrdinaryListLayout {
                start,
                end,
                offset,
                ordered: false,
                has_own_metadata: !is_nested,
            },
            items,
        ))
    })())
}

#[expect(
    clippy::too_many_arguments,
    reason = "list readers carry the cursor, parser state, current marker and parent context"
)]
// Parse first item content after marker has been consumed by unordered_list
// marker_start is the position where the marker began, for correct location tracking
fn read_unordered_list_item_after_marker<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
    allow_continuation: bool,
    marker: &'input str,
    marker_start: usize,
    parent_ordered_marker: Option<&'input str>,
) -> Option<Result<(ListItem<'input>, usize), Error>> {
    reader
        .attempt(|reader| {
            read_list_continuation_allowed(reader, allow_continuation)?;
            read_unordered_list_item_with_continuation_after_marker(
                reader,
                state,
                offset,
                block_metadata,
                marker,
                marker_start,
                parent_ordered_marker,
            )
        })
        .or_else(|| {
            read_unordered_list_item_no_continuation_after_marker(
                reader,
                state,
                offset,
                block_metadata,
                marker,
                marker_start,
                parent_ordered_marker,
            )
        })
}

// Zero-cost guards for the front-of-alternative branch selector in
// `*_list_rest_item`. Keeps the expensive item parse out of the branch
// whose trailing semantic action would have just discarded it.
pub(super) fn read_parent_is_some<'input>(
    reader: &mut Cursor<'input>,
    parent: Option<&'input str>,
) -> Option<()> {
    reader.check(if parent.is_some() {
        Ok(())
    } else {
        Err("parent_is_none")
    })
}

pub(super) fn read_parent_is_none<'input>(
    reader: &mut Cursor<'input>,
    parent: Option<&'input str>,
) -> Option<()> {
    reader.check(if parent.is_none() {
        Ok(())
    } else {
        Err("parent_is_some")
    })
}

pub(super) fn read_unordered_list_rest_prefix<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    parent_ordered_marker: Option<&'input str>,
    base_marker: &str,
) -> Option<()> {
    reader
        .attempt(|reader| {
            read_parent_is_some(reader, parent_ordered_marker)?;
            reader.absent(|reader| read_at_list_separator(reader))?;
            reader.absent(|reader| read_eol(reader))?;
            reader.skip(0, usize::MAX, |reader| read_comment_line(reader))?;
            reader.absent(|reader| {
                read_at_enclosing_unordered_marker(reader, state, offset, base_marker)
            })?;
            reader.absent(|reader| read_at_ordered_marker_ahead(reader))?;
            Some(())
        })
        .or_else(|| {
            reader.attempt(|reader| {
                read_parent_is_some(reader, parent_ordered_marker)?;
                reader.absent(|reader| read_at_list_separator(reader))?;
                reader.skip(1, usize::MAX, |reader| read_eol(reader))?;
                reader.skip(0, usize::MAX, |reader| read_comment_line(reader))?;
                reader.absent(|reader| {
                    read_at_enclosing_unordered_marker(reader, state, offset, base_marker)
                })?;
                reader.absent(|reader| read_at_ordered_marker_ahead(reader))?;
                Some(())
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                // Branch: no ordered parent
                read_parent_is_none(reader, parent_ordered_marker)?;
                reader.absent(|reader| read_at_list_separator(reader))?;
                reader.absent(|reader| read_eol(reader))?;
                reader.skip(0, usize::MAX, |reader| read_comment_line(reader))?;
                reader.absent(|reader| {
                    read_at_enclosing_unordered_marker(reader, state, offset, base_marker)
                })?;
                Some(())
            })
        })
        .or_else(|| {
            read_parent_is_none(reader, parent_ordered_marker)?;
            reader.absent(|reader| read_at_list_separator(reader))?;
            reader.skip(1, usize::MAX, |reader| read_eol(reader))?;
            reader.skip(0, usize::MAX, |reader| read_comment_line(reader))?;
            reader.absent(|reader| {
                read_at_enclosing_unordered_marker(reader, state, offset, base_marker)
            })?;
            Some(())
        })
}

fn read_unordered_list_rest_item<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
    parent_ordered_marker: Option<&'input str>,
    allow_continuation: bool,
    base_marker: &str,
) -> Option<Result<(ListItem<'input>, usize), Error>> {
    read_unordered_list_rest_prefix(reader, state, offset, parent_ordered_marker, base_marker)?;
    read_unordered_list_item(
        reader,
        state,
        offset,
        block_metadata,
        allow_continuation,
        parent_ordered_marker,
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "list readers carry the cursor, parser state, current marker and parent context"
)]
pub(super) fn read_ordered_list<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    start: usize,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
    parent_unordered_marker: Option<&'input str>,
    allow_continuation: bool,
    is_nested: bool,
    direct: Option<&Direct<'input>>,
) -> Option<Result<Block<'input>, Error>> {
    let prefix = read_ordered_list_prefix(reader, state, offset)?;
    let batch = {
        let item = read_ordered_list_item_after_marker(
            reader,
            state,
            offset,
            block_metadata,
            allow_continuation,
            prefix.0,
            prefix.1,
            parent_unordered_marker,
        )?;
        Some(ListItems::first(item, direct))
    }?;
    reader.skip(0, usize::MAX, |reader| {
        let item = read_ordered_list_rest_item(
            reader,
            state,
            offset,
            block_metadata,
            parent_unordered_marker,
            allow_continuation,
            prefix.0,
        )?;
        {
            batch.borrow_mut().push(item, direct);

            Some(())
        }
    })?;
    Some((|| {
        tracing::debug!("Found ordered list block");
        state.ordinary_list_scope = prefix.2;
        let (items, end) = batch.into_inner().finish()?;

        Ok(build_ordinary_list(
            state,
            block_metadata,
            OrdinaryListLayout {
                start,
                end,
                offset,
                ordered: true,
                has_own_metadata: !is_nested,
            },
            items,
        ))
    })())
}

#[expect(
    clippy::too_many_arguments,
    reason = "list readers carry the cursor, parser state, current marker and parent context"
)]
// Parse first item content after marker has been consumed by ordered_list
// marker_start is the position where the marker began, for correct location tracking
fn read_ordered_list_item_after_marker<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
    allow_continuation: bool,
    marker: &'input str,
    marker_start: usize,
    parent_unordered_marker: Option<&'input str>,
) -> Option<Result<(ListItem<'input>, usize), Error>> {
    reader
        .attempt(|reader| {
            read_list_continuation_allowed(reader, allow_continuation)?;
            read_ordered_list_item_with_continuation_after_marker(
                reader,
                state,
                offset,
                block_metadata,
                marker,
                marker_start,
                parent_unordered_marker,
            )
        })
        .or_else(|| {
            read_ordered_list_item_no_continuation_after_marker(
                reader,
                state,
                offset,
                block_metadata,
                marker,
                marker_start,
                parent_unordered_marker,
            )
        })
}

pub(super) fn read_ordered_list_rest_prefix<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    parent_unordered_marker: Option<&'input str>,
    base_marker: &str,
) -> Option<()> {
    reader
        .attempt(|reader| {
            read_parent_is_some(reader, parent_unordered_marker)?;
            reader.absent(|reader| read_at_list_separator(reader))?;
            reader.absent(|reader| read_eol(reader))?;
            reader.skip(0, usize::MAX, |reader| read_comment_line(reader))?;
            reader.absent(|reader| {
                read_at_enclosing_ordered_marker(reader, state, offset, base_marker)
            })?;
            reader.absent(|reader| read_at_unordered_marker_ahead(reader))?;
            Some(())
        })
        .or_else(|| {
            reader.attempt(|reader| {
                read_parent_is_some(reader, parent_unordered_marker)?;
                reader.absent(|reader| read_at_list_separator(reader))?;
                reader.skip(1, usize::MAX, |reader| read_eol(reader))?;
                reader.skip(0, usize::MAX, |reader| read_comment_line(reader))?;
                reader.absent(|reader| {
                    read_at_enclosing_ordered_marker(reader, state, offset, base_marker)
                })?;
                reader.absent(|reader| read_at_unordered_marker_ahead(reader))?;
                Some(())
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                // Branch: no unordered parent
                read_parent_is_none(reader, parent_unordered_marker)?;
                reader.absent(|reader| read_at_list_separator(reader))?;
                reader.absent(|reader| read_eol(reader))?;
                reader.skip(0, usize::MAX, |reader| read_comment_line(reader))?;
                reader.absent(|reader| {
                    read_at_enclosing_ordered_marker(reader, state, offset, base_marker)
                })?;
                Some(())
            })
        })
        .or_else(|| {
            read_parent_is_none(reader, parent_unordered_marker)?;
            reader.absent(|reader| read_at_list_separator(reader))?;
            reader.skip(1, usize::MAX, |reader| read_eol(reader))?;
            reader.skip(0, usize::MAX, |reader| read_comment_line(reader))?;
            reader.absent(|reader| {
                read_at_enclosing_ordered_marker(reader, state, offset, base_marker)
            })?;
            Some(())
        })
}

fn read_ordered_list_rest_item<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
    parent_unordered_marker: Option<&'input str>,
    allow_continuation: bool,
    base_marker: &str,
) -> Option<Result<(ListItem<'input>, usize), Error>> {
    read_ordered_list_rest_prefix(reader, state, offset, parent_unordered_marker, base_marker)?;
    read_ordered_list_item(
        reader,
        state,
        offset,
        block_metadata,
        allow_continuation,
        parent_unordered_marker,
    )
}

// Note: The `*_with_continuation` and `*_no_continuation` variants exist because
// The list parser is greedy - nested items must NOT consume explicit continuations
// that belong to their parent. Attempting to handle this in semantic actions
// (by always parsing continuations then discarding them) would consume input
// needed by the parent rule. This structural duplication is intentional.
fn read_unordered_list_item<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
    allow_continuation: bool,
    parent_ordered_marker: Option<&'input str>,
) -> Option<Result<(ListItem<'input>, usize), Error>> {
    reader
        .attempt(|reader| {
            read_list_continuation_allowed(reader, allow_continuation)?;
            read_unordered_list_item_with_continuation(
                reader,
                state,
                offset,
                block_metadata,
                parent_ordered_marker,
            )
        })
        .or_else(|| {
            read_unordered_list_item_no_continuation(
                reader,
                state,
                offset,
                block_metadata,
                parent_ordered_marker,
            )
        })
}

fn read_unordered_list_item_with_continuation<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
    parent_ordered_marker: Option<&'input str>,
) -> Option<Result<(ListItem<'input>, usize), Error>> {
    let item_start = reader.pos;
    reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
    let marker = read_unordered_list_marker(reader)?;
    let head = read_unordered_list_head(
        reader,
        state,
        offset,
        block_metadata,
        marker,
        item_start,
        item_start,
        parent_ordered_marker,
    )?;
    // Try to parse nested list (ordered, or unordered with deeper markers)
    // Don't consume newlines if we're at a list separator (comment or [])
    // Nested items cannot consume parent-level continuations (allow_continuation: false)
    // NOTE: nested_content is NOT optional here - if no nested content matches, the entire
    // alternative fails and backtracks, leaving eol() unconsumed for explicit_continuation
    let nested = reader.attempt(|reader| {
        reader.absent(|reader| read_at_list_separator(reader))?;
        read_unordered_list_item_nested_after_principal(
            reader,
            state,
            offset,
            block_metadata,
            marker,
            parent_ordered_marker,
        )
    });
    // Try to parse explicit continuations (+ marker)
    // Don't consume newlines if we're at a list separator (comment or [])
    // Parent items accept both:
    // - Immediate continuations (0 empty lines) for content directly after principal text
    // - Ancestor continuations (1+ empty lines) for content that bubbles up from nested items
    // Use * to match a mixed sequence of immediate and ancestor continuations
    let explicit_continuations = reader.collect(0, usize::MAX, |reader| {
        reader.absent(|reader| read_at_list_separator(reader))?;
        reader
            .attempt(|reader| {
                read_list_explicit_continuation_immediate(
                    reader,
                    state,
                    offset,
                    block_metadata,
                    Some(ListMarker::Unordered(marker)),
                )
            })
            .or_else(|| {
                reader.attempt(|reader| {
                    read_list_explicit_continuation_ancestor(
                        reader,
                        state,
                        offset,
                        block_metadata,
                        Some(ListMarker::Unordered(marker)),
                    )
                })
            })
            .or_else(|| {
                read_unordered_list_nested_after_attachment(
                    reader,
                    state,
                    offset,
                    block_metadata,
                    marker,
                    parent_ordered_marker,
                )
            })
    })?;
    reader.attempt(|reader| read_list_dangling_continuation(reader, state));
    reader.attempt(|reader| read_parent_item_continuation(reader, state, offset));
    let span_end = reader.pos;
    Some(head.finish_attached(
        state,
        nested.flatten(),
        explicit_continuations,
        span_end,
        offset,
    ))
}

// Version with immediate continuations only (for nested items)
// Nested items consume continuations with 0 empty lines (immediate attachment).
// Continuations with 1+ empty lines bubble up to ancestor items.
fn read_unordered_list_item_no_continuation<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
    parent_ordered_marker: Option<&'input str>,
) -> Option<Result<(ListItem<'input>, usize), Error>> {
    let item_start = reader.pos;
    reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
    let marker = read_unordered_list_marker(reader)?;
    let head = read_unordered_list_head(
        reader,
        state,
        offset,
        block_metadata,
        marker,
        item_start,
        item_start,
        parent_ordered_marker,
    )?;
    // Nested items can still have nested lists, but those also cannot consume parent continuations
    // NOTE: nested_content is NOT optional here - if no nested content matches, the entire
    // alternative fails and backtracks, leaving eol() unconsumed for immediate_continuation
    let nested = reader.attempt(|reader| {
        reader.absent(|reader| read_at_list_separator(reader))?;
        read_unordered_list_item_nested_after_principal(
            reader,
            state,
            offset,
            block_metadata,
            marker,
            parent_ordered_marker,
        )
    });
    // Parse immediate continuations (0 empty lines) - these attach to this item
    // Ancestor continuations (1+ empty lines) bubble up to parent items
    let immediate_continuations = reader.collect(0, usize::MAX, |reader| {
        reader.absent(|reader| read_at_list_separator(reader))?;
        reader
            .attempt(|reader| {
                read_list_explicit_continuation_immediate(
                    reader,
                    state,
                    offset,
                    block_metadata,
                    Some(ListMarker::Unordered(marker)),
                )
            })
            .or_else(|| {
                read_unordered_list_nested_after_attachment(
                    reader,
                    state,
                    offset,
                    block_metadata,
                    marker,
                    parent_ordered_marker,
                )
            })
    })?;
    reader.attempt(|reader| read_parent_item_continuation(reader, state, offset));
    let span_end = reader.pos;
    Some(head.finish_attached(
        state,
        nested.flatten(),
        immediate_continuations,
        span_end,
        offset,
    ))
}

// After-marker variants: used when marker has already been consumed by parent rule
// These are identical to the regular variants except they take marker as a parameter
// instead of parsing it, and start after the marker position
fn read_unordered_list_item_with_continuation_after_marker<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
    marker: &'input str,
    marker_start: usize,
    parent_ordered_marker: Option<&'input str>,
) -> Option<Result<(ListItem<'input>, usize), Error>> {
    let empty_start = reader.pos;
    let head = read_unordered_list_head(
        reader,
        state,
        offset,
        block_metadata,
        marker,
        marker_start,
        empty_start,
        parent_ordered_marker,
    )?;
    let nested = reader.attempt(|reader| {
        reader.absent(|reader| read_at_list_separator(reader))?;
        read_unordered_list_item_nested_after_principal(
            reader,
            state,
            offset,
            block_metadata,
            marker,
            parent_ordered_marker,
        )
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
                    Some(ListMarker::Unordered(marker)),
                )
            })
            .or_else(|| {
                reader.attempt(|reader| {
                    read_list_explicit_continuation_ancestor(
                        reader,
                        state,
                        offset,
                        block_metadata,
                        Some(ListMarker::Unordered(marker)),
                    )
                })
            })
            .or_else(|| {
                read_unordered_list_nested_after_attachment(
                    reader,
                    state,
                    offset,
                    block_metadata,
                    marker,
                    parent_ordered_marker,
                )
            })
    })?;
    reader.attempt(|reader| read_list_dangling_continuation(reader, state));
    reader.attempt(|reader| read_parent_item_continuation(reader, state, offset));
    let span_end = reader.pos;
    Some(head.finish_attached(
        state,
        nested.flatten(),
        explicit_continuations,
        span_end,
        offset,
    ))
}

fn read_unordered_list_item_no_continuation_after_marker<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
    marker: &'input str,
    marker_start: usize,
    parent_ordered_marker: Option<&'input str>,
) -> Option<Result<(ListItem<'input>, usize), Error>> {
    let empty_start = reader.pos;
    let head = read_unordered_list_head(
        reader,
        state,
        offset,
        block_metadata,
        marker,
        marker_start,
        empty_start,
        parent_ordered_marker,
    )?;
    let nested = reader.attempt(|reader| {
        reader.absent(|reader| read_at_list_separator(reader))?;
        read_unordered_list_item_nested_after_principal(
            reader,
            state,
            offset,
            block_metadata,
            marker,
            parent_ordered_marker,
        )
    });
    let immediate_continuations = reader.collect(0, usize::MAX, |reader| {
        reader.absent(|reader| read_at_list_separator(reader))?;
        reader
            .attempt(|reader| {
                read_list_explicit_continuation_immediate(
                    reader,
                    state,
                    offset,
                    block_metadata,
                    Some(ListMarker::Unordered(marker)),
                )
            })
            .or_else(|| {
                read_unordered_list_nested_after_attachment(
                    reader,
                    state,
                    offset,
                    block_metadata,
                    marker,
                    parent_ordered_marker,
                )
            })
    })?;
    reader.attempt(|reader| read_parent_item_continuation(reader, state, offset));
    let span_end = reader.pos;
    Some(head.finish_attached(
        state,
        nested.flatten(),
        immediate_continuations,
        span_end,
        offset,
    ))
}

// Parse nested content within an unordered list item (e.g., nested ordered or unordered list)
// Note: allow_continuation is false to prevent nested items from consuming parent-level continuations
// current_marker: the marker of the parent unordered list item (e.g., "*" or "**")
// parent_ordered_marker: the marker of an ancestor ordered list (if any), to prevent
// consuming sibling ordered markers that belong to a parent ordered list context
#[expect(
    clippy::option_option,
    reason = "distinguish a failed match from a match with no value"
)]
fn read_unordered_list_item_nested_after_principal<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
    current_marker: &'input str,
    parent_ordered_marker: Option<&'input str>,
) -> Option<Option<Result<Block<'input>, Error>>> {
    let entry = read_unordered_child_after_principal(
        reader,
        state,
        offset,
        block_metadata,
        current_marker,
        parent_ordered_marker,
    )?;
    let list = read_native_list_entry(reader, state, offset, &entry, block_metadata)?;
    Some(Some(list))
}

pub(super) fn read_unordered_child_after_principal<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
    current_marker: &'input str,
    parent_ordered_marker: Option<&'input str>,
) -> Option<ListEntry<'input>> {
    reader
        .attempt(|reader| {
            read_eol(reader)?;
            reader.skip(0, usize::MAX, |reader| read_comment_line(reader))?;
            reader
                .attempt(|reader| {
                    read_unordered_child_entry_with_metadata(
                        reader,
                        state,
                        offset,
                        block_metadata,
                        current_marker,
                        parent_ordered_marker,
                    )
                })
                .or_else(|| {
                    read_unordered_child_entry(
                        reader,
                        state,
                        offset,
                        block_metadata,
                        current_marker,
                        parent_ordered_marker,
                    )
                })
        })
        .or_else(|| {
            reader.skip(1, usize::MAX, |reader| read_eol(reader))?;
            reader.absent(|reader| read_at_callout_list_item(reader))?;
            read_unordered_child_entry(
                reader,
                state,
                offset,
                block_metadata,
                current_marker,
                parent_ordered_marker,
            )
        })
}

// A list after an item's attached blocks nests in the item, as it does
// directly after the principal text.
fn read_unordered_list_nested_after_attachment<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
    marker: &'input str,
    parent_ordered_marker: Option<&'input str>,
) -> Option<Result<Block<'input>, Error>> {
    let entry = read_unordered_child_after_attachment(
        reader,
        state,
        offset,
        block_metadata,
        marker,
        parent_ordered_marker,
    )?;
    read_native_list_entry(reader, state, offset, &entry, block_metadata)
}

pub(super) fn read_unordered_child_after_attachment<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
    marker: &'input str,
    parent_ordered_marker: Option<&'input str>,
) -> Option<ListEntry<'input>> {
    reader
        .attempt(|reader| {
            read_eol(reader)?;
            reader.ahead(|reader| {
                read_nested_unordered_child_after_metadata(
                    reader,
                    state,
                    offset,
                    marker,
                    parent_ordered_marker,
                )
            })?;
            read_unordered_child_entry_with_metadata(
                reader,
                state,
                offset,
                block_metadata,
                marker,
                parent_ordered_marker,
            )
        })
        .or_else(|| {
            read_unordered_child_after_principal(
                reader,
                state,
                offset,
                block_metadata,
                marker,
                parent_ordered_marker,
            )
        })
}

#[expect(
    clippy::too_many_arguments,
    reason = "list readers carry the cursor, parser state, current marker and parent context"
)]
// Parse a nested unordered list where all items have markers deeper than parent_marker.
// This is used to parse same-type nesting (e.g., ** inside *) as hierarchical content
// rather than flat siblings, enabling proper ancestor continuation handling.
// Uses allow_continuation=false to prevent nested items from consuming parent continuations.
pub(super) fn read_unordered_list_nested<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    start: usize,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
    parent_marker: &str,
    parent_ordered_marker: Option<&'input str>,
    has_own_metadata: bool,
) -> Option<Result<Block<'input>, Error>> {
    reader.ahead(|reader| read_at_nested_unordered_marker(reader, state, offset, parent_marker))?;
    let prefix = read_unordered_list_prefix(reader, state, offset)?;
    let batch = {
        let item = read_unordered_list_item_after_marker(
            reader,
            state,
            offset,
            block_metadata,
            false,
            prefix.0,
            prefix.1,
            parent_ordered_marker,
        )?;
        Some(ListItems::first(item, None))
    }?;
    // Parse rest items - only those at same level as prefix.0 (not deeper, not shallower than parent)
    reader.skip(0, usize::MAX, |reader| {
        let item = read_unordered_list_nested_rest_item(
            reader,
            state,
            offset,
            block_metadata,
            parent_marker,
            prefix.0,
            parent_ordered_marker,
        )?;
        {
            batch.borrow_mut().push(item, None);

            Some(())
        }
    })?;
    Some((|| {
        tracing::debug!("Found nested unordered list block");
        state.ordinary_list_scope = prefix.2;
        let (items, end) = batch.into_inner().finish()?;

        Ok(build_ordinary_list(
            state,
            block_metadata,
            OrdinaryListLayout {
                start,
                end,
                offset,
                ordered: false,
                has_own_metadata,
            },
            items,
        ))
    })())
}

// Parse rest items in a nested unordered list.
// Matching an enclosing list marker ends this list.
pub(super) fn read_unordered_list_nested_rest_prefix<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    _parent_marker: &str,
    base_marker: &str,
) -> Option<()> {
    reader
        .attempt(|reader| {
            reader.absent(|reader| read_at_list_separator(reader))?;
            reader.absent(|reader| read_eol(reader))?;
            reader.skip(0, usize::MAX, |reader| read_comment_line(reader))?;
            // An item of an enclosing list ends this list.
            reader.absent(|reader| {
                read_at_enclosing_unordered_marker(reader, state, offset, base_marker)
            })?;
            Some(())
        })
        .or_else(|| {
            // Case 2: Blank lines present - only accept same-level items (deeper would be its own nesting)
            reader.absent(|reader| read_at_list_separator(reader))?;
            reader.skip(1, usize::MAX, |reader| read_eol(reader))?;
            reader.skip(0, usize::MAX, |reader| read_comment_line(reader))?;
            // An item of an enclosing list ends this list.
            reader.absent(|reader| {
                read_at_enclosing_unordered_marker(reader, state, offset, base_marker)
            })?;
            // After blank lines, an unopened marker starts a separate list.
            reader.absent(|reader| {
                read_at_nested_unordered_marker(reader, state, offset, base_marker)
            })?;
            Some(())
        })
}

fn read_unordered_list_nested_rest_item<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
    parent_marker: &str,
    base_marker: &str,
    parent_ordered_marker: Option<&'input str>,
) -> Option<Result<(ListItem<'input>, usize), Error>> {
    read_unordered_list_nested_rest_prefix(reader, state, offset, parent_marker, base_marker)?;
    read_unordered_list_item(
        reader,
        state,
        offset,
        block_metadata,
        false,
        parent_ordered_marker,
    )
}

// See comment on unordered_list_item for why *_with/without_continuation variants exist.
fn read_ordered_list_item<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
    allow_continuation: bool,
    parent_unordered_marker: Option<&'input str>,
) -> Option<Result<(ListItem<'input>, usize), Error>> {
    reader
        .attempt(|reader| {
            read_list_continuation_allowed(reader, allow_continuation)?;
            read_ordered_list_item_with_continuation(
                reader,
                state,
                offset,
                block_metadata,
                parent_unordered_marker,
            )
        })
        .or_else(|| {
            read_ordered_list_item_no_continuation(
                reader,
                state,
                offset,
                block_metadata,
                parent_unordered_marker,
            )
        })
}

fn read_ordered_list_item_with_continuation<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
    parent_unordered_marker: Option<&'input str>,
) -> Option<Result<(ListItem<'input>, usize), Error>> {
    let item_start = reader.pos;
    reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
    let marker = read_ordered_list_marker(reader)?;
    let head = read_ordered_list_head(
        reader,
        state,
        offset,
        block_metadata,
        marker,
        item_start,
        item_start,
        parent_unordered_marker,
    )?;
    // Try to parse nested list (unordered, or ordered with deeper markers)
    // Don't consume newlines if we're at a list separator (comment or [])
    // Nested items cannot consume parent-level continuations (allow_continuation: false)
    // NOTE: nested_content is NOT optional here - if no nested content matches, the entire
    // alternative fails and backtracks, leaving eol() unconsumed for explicit_continuation
    let nested = reader.attempt(|reader| {
        reader.absent(|reader| read_at_list_separator(reader))?;
        read_ordered_list_item_nested_after_principal(
            reader,
            state,
            offset,
            block_metadata,
            marker,
            parent_unordered_marker,
        )
    });
    // Try to parse explicit continuations (+ marker)
    // Don't consume newlines if we're at a list separator (comment or [])
    // Parent items accept both:
    // - Immediate continuations (0 empty lines) for content directly after principal text
    // - Ancestor continuations (1+ empty lines) for content that bubbles up from nested items
    // Use * to match a mixed sequence of immediate and ancestor continuations
    let explicit_continuations = reader.collect(0, usize::MAX, |reader| {
        reader.absent(|reader| read_at_list_separator(reader))?;
        reader
            .attempt(|reader| {
                read_list_explicit_continuation_immediate(
                    reader,
                    state,
                    offset,
                    block_metadata,
                    Some(ListMarker::Ordered(marker)),
                )
            })
            .or_else(|| {
                reader.attempt(|reader| {
                    read_list_explicit_continuation_ancestor(
                        reader,
                        state,
                        offset,
                        block_metadata,
                        Some(ListMarker::Ordered(marker)),
                    )
                })
            })
            .or_else(|| {
                read_ordered_list_nested_after_attachment(
                    reader,
                    state,
                    offset,
                    block_metadata,
                    marker,
                    parent_unordered_marker,
                )
            })
    })?;
    reader.attempt(|reader| read_list_dangling_continuation(reader, state));
    reader.attempt(|reader| read_parent_item_continuation(reader, state, offset));
    let span_end = reader.pos;
    Some(head.finish_attached(
        state,
        nested.flatten(),
        explicit_continuations,
        span_end,
        offset,
    ))
}

// Version with immediate continuations only (for nested items)
// Nested items consume continuations with 0 empty lines (immediate attachment).
// Continuations with 1+ empty lines bubble up to ancestor items.
fn read_ordered_list_item_no_continuation<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
    parent_unordered_marker: Option<&'input str>,
) -> Option<Result<(ListItem<'input>, usize), Error>> {
    let item_start = reader.pos;
    reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
    let marker = read_ordered_list_marker(reader)?;
    let head = read_ordered_list_head(
        reader,
        state,
        offset,
        block_metadata,
        marker,
        item_start,
        item_start,
        parent_unordered_marker,
    )?;
    // Nested items can still have nested lists, but those also cannot consume parent continuations
    // NOTE: nested_content is NOT optional here - if no nested content matches, the entire
    // alternative fails and backtracks, leaving eol() unconsumed for immediate_continuation
    let nested = reader.attempt(|reader| {
        reader.absent(|reader| read_at_list_separator(reader))?;
        read_ordered_list_item_nested_after_principal(
            reader,
            state,
            offset,
            block_metadata,
            marker,
            parent_unordered_marker,
        )
    });
    // Parse immediate continuations (0 empty lines) - these attach to this item
    // Ancestor continuations (1+ empty lines) bubble up to parent items
    let immediate_continuations = reader.collect(0, usize::MAX, |reader| {
        reader.absent(|reader| read_at_list_separator(reader))?;
        reader
            .attempt(|reader| {
                read_list_explicit_continuation_immediate(
                    reader,
                    state,
                    offset,
                    block_metadata,
                    Some(ListMarker::Ordered(marker)),
                )
            })
            .or_else(|| {
                read_ordered_list_nested_after_attachment(
                    reader,
                    state,
                    offset,
                    block_metadata,
                    marker,
                    parent_unordered_marker,
                )
            })
    })?;
    reader.attempt(|reader| read_parent_item_continuation(reader, state, offset));
    let span_end = reader.pos;
    Some(head.finish_attached(
        state,
        nested.flatten(),
        immediate_continuations,
        span_end,
        offset,
    ))
}

// After-marker variants for ordered lists: used when marker has already been consumed by parent rule
fn read_ordered_list_item_with_continuation_after_marker<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
    marker: &'input str,
    marker_start: usize,
    parent_unordered_marker: Option<&'input str>,
) -> Option<Result<(ListItem<'input>, usize), Error>> {
    let empty_start = reader.pos;
    let head = read_ordered_list_head(
        reader,
        state,
        offset,
        block_metadata,
        marker,
        marker_start,
        empty_start,
        parent_unordered_marker,
    )?;
    let nested = reader.attempt(|reader| {
        reader.absent(|reader| read_at_list_separator(reader))?;
        read_ordered_list_item_nested_after_principal(
            reader,
            state,
            offset,
            block_metadata,
            marker,
            parent_unordered_marker,
        )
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
                    Some(ListMarker::Ordered(marker)),
                )
            })
            .or_else(|| {
                reader.attempt(|reader| {
                    read_list_explicit_continuation_ancestor(
                        reader,
                        state,
                        offset,
                        block_metadata,
                        Some(ListMarker::Ordered(marker)),
                    )
                })
            })
            .or_else(|| {
                read_ordered_list_nested_after_attachment(
                    reader,
                    state,
                    offset,
                    block_metadata,
                    marker,
                    parent_unordered_marker,
                )
            })
    })?;
    reader.attempt(|reader| read_list_dangling_continuation(reader, state));
    reader.attempt(|reader| read_parent_item_continuation(reader, state, offset));
    let span_end = reader.pos;
    Some(head.finish_attached(
        state,
        nested.flatten(),
        explicit_continuations,
        span_end,
        offset,
    ))
}

fn read_ordered_list_item_no_continuation_after_marker<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
    marker: &'input str,
    marker_start: usize,
    parent_unordered_marker: Option<&'input str>,
) -> Option<Result<(ListItem<'input>, usize), Error>> {
    let empty_start = reader.pos;
    let head = read_ordered_list_head(
        reader,
        state,
        offset,
        block_metadata,
        marker,
        marker_start,
        empty_start,
        parent_unordered_marker,
    )?;
    let nested = reader.attempt(|reader| {
        reader.absent(|reader| read_at_list_separator(reader))?;
        read_ordered_list_item_nested_after_principal(
            reader,
            state,
            offset,
            block_metadata,
            marker,
            parent_unordered_marker,
        )
    });
    let immediate_continuations = reader.collect(0, usize::MAX, |reader| {
        reader.absent(|reader| read_at_list_separator(reader))?;
        reader
            .attempt(|reader| {
                read_list_explicit_continuation_immediate(
                    reader,
                    state,
                    offset,
                    block_metadata,
                    Some(ListMarker::Ordered(marker)),
                )
            })
            .or_else(|| {
                read_ordered_list_nested_after_attachment(
                    reader,
                    state,
                    offset,
                    block_metadata,
                    marker,
                    parent_unordered_marker,
                )
            })
    })?;
    reader.attempt(|reader| read_parent_item_continuation(reader, state, offset));
    let span_end = reader.pos;
    Some(head.finish_attached(
        state,
        nested.flatten(),
        immediate_continuations,
        span_end,
        offset,
    ))
}

// Parse nested content within an ordered list item (e.g., nested unordered or ordered list)
// Note: allow_continuation is false to prevent nested items from consuming parent-level continuations
// current_marker: the marker of the parent ordered list item (e.g., "." or "..")
// parent_unordered_marker: the marker of an ancestor unordered list (if any), to prevent
// consuming sibling unordered markers that belong to a parent unordered list context
#[expect(
    clippy::option_option,
    reason = "distinguish a failed match from a match with no value"
)]
fn read_ordered_list_item_nested_after_principal<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
    current_marker: &'input str,
    parent_unordered_marker: Option<&'input str>,
) -> Option<Option<Result<Block<'input>, Error>>> {
    let entry = read_ordered_child_after_principal(
        reader,
        state,
        offset,
        block_metadata,
        current_marker,
        parent_unordered_marker,
    )?;
    let list = read_native_list_entry(reader, state, offset, &entry, block_metadata)?;
    Some(Some(list))
}

pub(super) fn read_ordered_child_after_principal<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
    current_marker: &'input str,
    parent_unordered_marker: Option<&'input str>,
) -> Option<ListEntry<'input>> {
    reader
        .attempt(|reader| {
            read_eol(reader)?;
            reader.skip(0, usize::MAX, |reader| read_comment_line(reader))?;
            reader
                .attempt(|reader| {
                    read_ordered_child_entry_with_metadata(
                        reader,
                        state,
                        offset,
                        block_metadata,
                        current_marker,
                        parent_unordered_marker,
                    )
                })
                .or_else(|| {
                    read_ordered_child_entry(
                        reader,
                        state,
                        offset,
                        block_metadata,
                        current_marker,
                        parent_unordered_marker,
                    )
                })
        })
        .or_else(|| {
            reader.skip(1, usize::MAX, |reader| read_eol(reader))?;
            reader.absent(|reader| read_at_callout_list_item(reader))?;
            read_ordered_child_entry(
                reader,
                state,
                offset,
                block_metadata,
                current_marker,
                parent_unordered_marker,
            )
        })
}

// A list after an item's attached blocks nests in the item, as it does
// directly after the principal text.
fn read_ordered_list_nested_after_attachment<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
    marker: &'input str,
    parent_unordered_marker: Option<&'input str>,
) -> Option<Result<Block<'input>, Error>> {
    let entry = read_ordered_child_after_attachment(
        reader,
        state,
        offset,
        block_metadata,
        marker,
        parent_unordered_marker,
    )?;
    read_native_list_entry(reader, state, offset, &entry, block_metadata)
}

pub(super) fn read_ordered_child_after_attachment<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
    marker: &'input str,
    parent_unordered_marker: Option<&'input str>,
) -> Option<ListEntry<'input>> {
    reader
        .attempt(|reader| {
            read_eol(reader)?;
            reader.ahead(|reader| {
                read_nested_ordered_child_after_metadata(
                    reader,
                    state,
                    offset,
                    marker,
                    parent_unordered_marker,
                )
            })?;
            read_ordered_child_entry_with_metadata(
                reader,
                state,
                offset,
                block_metadata,
                marker,
                parent_unordered_marker,
            )
        })
        .or_else(|| {
            read_ordered_child_after_principal(
                reader,
                state,
                offset,
                block_metadata,
                marker,
                parent_unordered_marker,
            )
        })
}

#[expect(
    clippy::too_many_arguments,
    reason = "list readers carry the cursor, parser state, current marker and parent context"
)]
// Parse a nested ordered list where all items have markers deeper than parent_marker.
// This is used to parse same-type nesting (e.g., .. inside .) as hierarchical content
// rather than flat siblings, enabling proper ancestor continuation handling.
// Uses allow_continuation=false to prevent nested items from consuming parent continuations.
pub(super) fn read_ordered_list_nested<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    start: usize,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
    parent_marker: &str,
    parent_unordered_marker: Option<&'input str>,
    has_own_metadata: bool,
) -> Option<Result<Block<'input>, Error>> {
    reader.ahead(|reader| read_at_nested_ordered_marker(reader, state, offset, parent_marker))?;
    let prefix = read_ordered_list_prefix(reader, state, offset)?;
    let batch = {
        let item = read_ordered_list_item_after_marker(
            reader,
            state,
            offset,
            block_metadata,
            false,
            prefix.0,
            prefix.1,
            parent_unordered_marker,
        )?;
        Some(ListItems::first(item, None))
    }?;
    // Parse rest items - only those at same level as prefix.0 (not deeper, not shallower than parent)
    reader.skip(0, usize::MAX, |reader| {
        let item = read_ordered_list_nested_rest_item(
            reader,
            state,
            offset,
            block_metadata,
            parent_marker,
            prefix.0,
            parent_unordered_marker,
        )?;
        {
            batch.borrow_mut().push(item, None);

            Some(())
        }
    })?;
    Some((|| {
        tracing::debug!("Found nested ordered list block");
        state.ordinary_list_scope = prefix.2;
        let (items, end) = batch.into_inner().finish()?;

        Ok(build_ordinary_list(
            state,
            block_metadata,
            OrdinaryListLayout {
                start,
                end,
                offset,
                ordered: true,
                has_own_metadata,
            },
            items,
        ))
    })())
}

// Parse rest items in a nested ordered list.
// Matching an enclosing list marker ends this list.
pub(super) fn read_ordered_list_nested_rest_prefix<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    _parent_marker: &str,
    base_marker: &str,
) -> Option<()> {
    reader
        .attempt(|reader| {
            reader.absent(|reader| read_at_list_separator(reader))?;
            reader.absent(|reader| read_eol(reader))?;
            reader.skip(0, usize::MAX, |reader| read_comment_line(reader))?;
            // An item of an enclosing list ends this list.
            reader.absent(|reader| {
                read_at_enclosing_ordered_marker(reader, state, offset, base_marker)
            })?;
            Some(())
        })
        .or_else(|| {
            // Case 2: Blank lines present - only accept same-level items (deeper would be its own nesting)
            reader.absent(|reader| read_at_list_separator(reader))?;
            reader.skip(1, usize::MAX, |reader| read_eol(reader))?;
            reader.skip(0, usize::MAX, |reader| read_comment_line(reader))?;
            // An item of an enclosing list ends this list.
            reader.absent(|reader| {
                read_at_enclosing_ordered_marker(reader, state, offset, base_marker)
            })?;
            // After blank lines, an unopened marker starts a separate list.
            reader.absent(|reader| {
                read_at_nested_ordered_marker(reader, state, offset, base_marker)
            })?;
            Some(())
        })
}

fn read_ordered_list_nested_rest_item<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
    parent_marker: &str,
    base_marker: &str,
    parent_unordered_marker: Option<&'input str>,
) -> Option<Result<(ListItem<'input>, usize), Error>> {
    read_ordered_list_nested_rest_prefix(reader, state, offset, parent_marker, base_marker)?;
    read_ordered_list_item(
        reader,
        state,
        offset,
        block_metadata,
        false,
        parent_unordered_marker,
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "list readers carry the cursor, parser state, current marker and parent context"
)]
pub(super) fn read_unordered_list_head<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    metadata: &BlockParsingMetadata<'input>,
    marker: &'input str,
    item_start: usize,
    empty_start: usize,
    parent_ordered_marker: Option<&'input str>,
) -> Option<ListItemHead<'input>> {
    read_whitespace(reader)?;
    let checked = reader.attempt(|reader| read_checklist_item(reader));
    let first_line_start = reader.pos;
    let first_line = reader.line();
    let continuation_lines = reader.collect(0, usize::MAX, |reader| {
        read_unordered_list_principal_continuation(
            reader,
            state,
            offset,
            marker,
            parent_ordered_marker,
        )
    })?;
    let first_line_end = reader.pos;
    let principal = read_list_item_principal(
        state,
        offset,
        metadata,
        first_line_start,
        first_line_end,
        first_line,
        &continuation_lines,
    );
    Some({
        ListItemHead {
            principal,
            marker,
            checked,
            start: item_start,
            end: calculate_item_end(
                first_line.is_empty() && continuation_lines.is_empty(),
                empty_start,
                first_line_end,
            ),
        }
    })
}

#[expect(
    clippy::too_many_arguments,
    reason = "list readers carry the cursor, parser state, current marker and parent context"
)]
pub(super) fn read_ordered_list_head<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    metadata: &BlockParsingMetadata<'input>,
    marker: &'input str,
    item_start: usize,
    empty_start: usize,
    parent_unordered_marker: Option<&'input str>,
) -> Option<ListItemHead<'input>> {
    read_whitespace(reader)?;
    let first_line_start = reader.pos;
    let first_line = reader.line();
    let continuation_lines = reader.collect(0, usize::MAX, |reader| {
        read_ordered_list_principal_continuation(
            reader,
            state,
            offset,
            marker,
            parent_unordered_marker,
        )
    })?;
    let first_line_end = reader.pos;
    let principal = read_list_item_principal(
        state,
        offset,
        metadata,
        first_line_start,
        first_line_end,
        first_line,
        &continuation_lines,
    );
    Some({
        ListItemHead {
            principal,
            marker,
            checked: None,
            start: item_start,
            end: calculate_item_end(
                first_line.is_empty() && continuation_lines.is_empty(),
                empty_start,
                first_line_end,
            ),
        }
    })
}

// Run before child parsing to register footnotes in source order;
// the item's final action runs after its children are parsed.
pub(super) fn read_list_item_principal<'input>(
    state: &mut ParserState<'input>,
    offset: usize,
    metadata: &BlockParsingMetadata<'input>,
    start: usize,
    end: usize,
    first: &'input str,
    rest: &[&'input str],
) -> Result<Vec<InlineNode<'input>>, Error> {
    let text = assemble_principal_text(state, first, rest);
    if text.trim().is_empty() {
        Ok(Vec::new())
    } else {
        process_inlines(state, metadata, start, end, offset, text)
    }
}

fn read_checklist_item(reader: &mut Cursor<'_>) -> Option<ListItemCheckedStatus> {
    let checked = reader
        .attempt(|reader| {
            reader
                .literal("[x]")
                .or_else(|| reader.literal("[X]"))
                .or_else(|| reader.literal("[*]"))?;
            Some(ListItemCheckedStatus::Checked)
        })
        .or_else(|| {
            reader.literal("[ ]")?;
            Some(ListItemCheckedStatus::Unchecked)
        })?;
    read_whitespace(reader)?;
    Some(checked)
}
