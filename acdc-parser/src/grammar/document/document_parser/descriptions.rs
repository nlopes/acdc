use super::{
    Block, BlockParsingMetadata, Cursor, DescriptionItemHead, DescriptionItemSource,
    DescriptionListItem, DescriptionListScope, DescriptionTermSource, Error, InlineNode, ListEntry,
    ListKind, ListMarker, OrdinaryListKind, ParserState, build_description_list,
    callouts::{
        read_at_callout_list_item, read_at_callout_parent_item, read_nested_list_content_metadata,
    },
    delimited::{
        read_comment_delimiter, read_example_delimiter, read_listing_delimiter,
        read_literal_delimiter, read_markdown_code_delimiter, read_open_delimiter,
        read_pass_delimiter, read_quote_delimiter, read_sidebar_delimiter, read_table_delimiter,
    },
    description_term_end,
    list_markers::{
        read_at_dlist_block_boundary, read_at_list_item_start, read_at_nested_ordered_marker,
        read_at_nested_unordered_marker, read_at_ordinary_parent_item,
        read_attribute_or_anchor_line_match, read_description_list_marker,
        read_ordered_list_marker, read_ordinary_list_scope, read_parsed_nested_list_metadata,
        read_unordered_list_marker,
    },
    list_steps::read_native_list_entry,
    macros::read_structural_block_boundaries,
    ordinary_lists::{read_parent_is_none, read_parent_is_some},
    prefixes::{read_block_metadata_line_match, read_metadata_comment_match},
    process_inlines, read_block_in_continuation, read_trailing_block_metadata_match,
    tokens::{read_eol, read_whitespace},
};

/// Stopping at a marker is successful lookahead. Only reaching the end
/// of the input or an excluded newline contributes a character expectation.
pub(super) fn read_term(reader: &mut Cursor<'_>, allow_tab: bool) -> Option<()> {
    let bytes = reader.rest().as_bytes();
    let end = description_term_end(bytes, allow_tab).unwrap_or(bytes.len());
    reader.pos += end;
    if allow_tab && matches!(bytes.get(end), None | Some(b'\n')) {
        reader.reject::<()>("[^'\\n']");
    } else if end == bytes.len() {
        reader.reject::<()>("[_]");
    }
    (end > 0).then_some(())
}

pub(super) fn read_check_line_is_description_list<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
) -> Option<()> {
    let pos = reader.pos;
    reader.check({
        if state.source_tail(pos + offset).is_some_and(|tail| {
            // The lookahead needs at least one byte before a possible marker.
            let Some((first, rest)) = tail.as_bytes().split_first() else {
                return false;
            };
            *first != b'\n'
                && description_term_end(rest, false)
                    .is_some_and(|end| rest.get(end) != Some(&b'\n'))
        }) {
            Ok(())
        } else {
            Err("no dlist marker on current line")
        }
    })
}

pub(super) fn read_at_description_parent_item<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
) -> Option<()> {
    read_at_description_scope_item(reader, state, offset, state.description_list_scope)
}

fn read_at_description_scope_item<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    parent: Option<DescriptionListScope<'input>>,
) -> Option<()> {
    let scope = {
        reader.check(
            parent
                .filter(|scope| scope.offset == state.list_scope_offset(offset))
                .ok_or("no description parent"),
        )
    }?;
    read_term(reader, false)?;
    let marker = read_description_list_marker(reader)?;
    reader.ahead(|reader| {
        reader
            .attempt(|reader| read_eol(reader))
            .or_else(|| reader.literal(" "))
            .or_else(|| reader.absent(crate::cursor::Cursor::any))
    })?;
    reader.check(
        scope
            .contains(marker)
            .then_some(())
            .ok_or("not a description parent item"),
    )
}

pub(super) fn read_enter_description_list<'input>(
    state: &mut ParserState<'input>,
    offset: usize,
) -> Option<DescriptionListScope<'input>> {
    let parent = state.description_list_scope;
    state.description_list_scope = Some(
        parent
            .filter(|scope| scope.offset == state.list_scope_offset(offset))
            .unwrap_or_else(|| DescriptionListScope::new(state.list_scope_offset(offset))),
    );
    parent
}

fn read_select_description_marker<'input>(state: &mut ParserState<'input>, marker: &'input str) {
    if let Some(scope) = state.description_list_scope.as_mut() {
        scope.select(marker);
    }
}

pub(super) fn read_description_list<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    start: usize,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
) -> Option<Result<Block<'input>, Error>> {
    reader.absent(|reader| read_at_list_item_start(reader))?;
    reader.absent(|reader| read_at_callout_list_item(reader))?;
    reader.absent(|reader| read_at_description_parent_item(reader, state, offset))?;
    read_check_line_is_description_list(reader, state, offset)?;
    let parent_scope = read_enter_description_list(state, offset);
    let first_item = read_description_list_item(reader, state, offset, block_metadata)?;
    let additional_items = reader.collect(0, usize::MAX, |reader| {
        read_description_list_additional_items(reader, state, offset, block_metadata, parent_scope)
    })?;
    let span_end = reader.pos;
    Some((|| {
        state.description_list_scope = parent_scope;
        tracing::debug!("Found description list block with auto-attachment support");
        let mut items = vec![first_item?];

        for additional in additional_items {
            items.push(additional?);
        }

        let actual_end = items.last().map_or(span_end, |item| {
            let loc_end = item.location.absolute_end;
            loc_end - offset
        });

        Ok(build_description_list(
            block_metadata,
            state.create_location(start + offset, actual_end + offset),
            items,
        ))
    })())
}

// Parse additional description list items (after potential auto-attached content)
//
// !at_dlist_block_boundary() prevents continuing the list when a blank line is
// followed by block attributes. This allows attributes to apply to a new list.
pub(super) fn read_description_list_additional_prefix<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    parent_scope: Option<DescriptionListScope<'input>>,
) -> Option<()> {
    reader.absent(|reader| read_at_dlist_block_boundary(reader))?;
    reader.skip_newlines();
    reader.absent(|reader| read_at_description_scope_item(reader, state, offset, parent_scope))?;
    reader.absent(|reader| read_attribute_or_anchor_line_match(reader, state))?;
    reader.absent(|reader| read_at_callout_list_item(reader))?;
    reader.absent(|reader| read_at_list_item_start(reader))?;
    read_check_line_is_description_list(reader, state, offset)?;
    Some(())
}

fn read_description_list_additional_items<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
    parent_scope: Option<DescriptionListScope<'input>>,
) -> Option<Result<DescriptionListItem<'input>, Error>> {
    read_description_list_additional_prefix(reader, state, offset, parent_scope)?;
    read_description_list_item(reader, state, offset, block_metadata)
}

// A missing principal can start after blank lines, with the same list boundaries.
pub(super) fn read_description_list_principal_line<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
) -> Option<()> {
    reader.absent(|reader| read_eol(reader))?;
    reader.absent(|reader| read_at_callout_list_item(reader))?;
    reader.absent(|reader| read_check_line_is_description_list(reader, state, offset))?;
    reader.absent(|reader| {
        reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
        reader
            .attempt(|reader| read_unordered_list_marker(reader).map(|_| ()))
            .or_else(|| read_ordered_list_marker(reader).map(|_| ()))?;
        read_whitespace(reader)?;
        Some(())
    })?;
    reader.absent(|reader| {
        reader.literal("+")?;
        reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
        reader
            .attempt(|reader| read_eol(reader))
            .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
        Some(())
    })?;
    reader.absent(|reader| {
        read_example_delimiter(reader)?;
        reader
            .attempt(|reader| read_eol(reader))
            .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
        Some(())
    })?;
    reader.absent(|reader| read_listing_delimiter(reader))?;
    reader.absent(|reader| read_literal_delimiter(reader))?;
    reader.absent(|reader| read_sidebar_delimiter(reader))?;
    reader.absent(|reader| read_quote_delimiter(reader))?;
    reader.absent(|reader| read_pass_delimiter(reader))?;
    reader.absent(|reader| read_comment_delimiter(reader))?;
    reader.absent(|reader| read_table_delimiter(reader))?;
    reader.absent(|reader| {
        read_open_delimiter(reader)?;
        {
            reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
            read_eol(reader)?;
            Some(())
        }?;
        Some(())
    })?;
    reader.absent(|reader| read_markdown_code_delimiter(reader))?;
    reader.absent(|reader| read_attribute_or_anchor_line_match(reader, state))?;
    Some(())
}

pub(super) fn read_description_list_term_source<'input>(
    reader: &mut Cursor<'input>,
) -> Option<DescriptionTermSource<'input>> {
    let term_start = reader.pos;
    let term = reader.capture(|reader| read_term(reader, false))?;
    let term_end = reader.pos;
    let delim_start = reader.pos;
    let delimiter = read_description_list_marker(reader)?;
    let delim_end = reader.pos;
    Some(DescriptionTermSource {
        raw: term,
        start: term_start,
        end: term_end,
        delimiter_start: delim_start,
        delimiter_end: delim_end,
        delimiter,
    })
}

pub(super) fn read_description_list_head<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
) -> Option<DescriptionItemHead<'input>> {
    let term = read_description_list_term_source(reader)?;
    read_select_description_marker(state, term.delimiter);
    reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
    let principal_start = reader.pos;
    let principal_content = reader.capture(|reader| {
        reader.attempt(|reader| {
            reader.skip(1, usize::MAX, |reader| read_eol(reader))?;
            reader.ahead(|reader| read_description_list_principal_line(reader, state, offset))?;
            Some(())
        });
        reader.skip(0, usize::MAX, |reader| {
            reader.absent(|reader| read_eol(reader))?;
            reader.any()?;
            Some(())
        })?;
        // Implicit text continuation: consume subsequent non-blank lines that
        // aren't new dlist entries, list items, continuation markers, or block
        // delimiters. This mirrors paragraph multi-line handling but with
        // dlist-specific stop conditions.
        reader.skip(0, usize::MAX, |reader| {
            read_eol(reader)?;
            read_description_list_principal_line(reader, state, offset)?;
            reader.skip(1, usize::MAX, |reader| {
                reader.absent(|reader| read_eol(reader))?;
                reader.any()?;
                Some(())
            })?;
            Some(())
        })?;
        Some(())
    })?;
    // continuation line content
    let principal = read_description_list_principal(
        state,
        offset,
        block_metadata,
        term.raw,
        term.start,
        term.end,
        principal_content,
        principal_start,
    );
    Some(DescriptionItemHead {
        source: DescriptionItemSource {
            term,
            principal_content,
            principal_start,
        },
        principal,
    })
}

fn read_description_list_item<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
) -> Option<Result<DescriptionListItem<'input>, Error>> {
    let head = read_description_list_head(reader, state, offset, block_metadata)?;
    let attached = reader.collect(0, usize::MAX, |reader| {
        read_description_list_attached_content(
            reader,
            state,
            offset,
            block_metadata,
            head.source.term.delimiter,
        )
    })?;
    reader.attempt(|reader| read_parent_item_continuation(reader, state, offset));
    Some(head.finish(state, attached, offset))
}

#[expect(
    clippy::too_many_arguments,
    reason = "list readers carry the cursor, parser state, current marker and parent context"
)]
// As with list_item_principal, process parent macros before attachments.
fn read_description_list_principal<'input>(
    state: &mut ParserState<'input>,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
    term: &'input str,
    term_start: usize,
    term_end: usize,
    principal_content: &'input str,
    principal_start: usize,
) -> Result<(Vec<InlineNode<'input>>, Vec<InlineNode<'input>>), Error> {
    let trimmed_term = term.trim();
    let leading_whitespace = term.len() - term.trim_start().len();
    let term_start = term_start + leading_whitespace;
    let term_end = term_end - (term.len() - term.trim_end().len());
    let term = process_inlines(
        state,
        block_metadata,
        term_start,
        term_end,
        offset,
        trimmed_term,
    )?;

    let trimmed_principal = principal_content.trim();
    let principal_text = if trimmed_principal.is_empty() {
        Vec::new()
    } else {
        let content_start =
            principal_start + principal_content.len() - principal_content.trim_start().len();
        process_inlines(
            state,
            block_metadata,
            content_start,
            content_start + trimmed_principal.len(),
            offset,
            trimmed_principal,
        )?
    };

    Ok((term, principal_text))
}

fn read_description_list_attached_content<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
    delimiter: &'input str,
) -> Option<Result<Vec<Block<'input>>, Error>> {
    read_eol(reader)?;
    reader
        .attempt(|reader| {
            // Explicit continuation - this uses +, allows any content including delimited
            // blocks
            read_description_list_explicit_continuation(
                reader,
                state,
                offset,
                block_metadata,
                delimiter,
            )
        })
        .or_else(|| {
            // Auto-attach lists (even with blank lines before them)
            read_description_list_auto_attached_list(reader, state, offset, block_metadata)
        })
}

fn read_description_list_auto_attached_list<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
) -> Option<Result<Vec<Block<'input>>, Error>> {
    let entry = read_description_auto_entry(reader, state, offset, block_metadata)?;
    let list = read_native_list_entry(reader, state, offset, &entry, block_metadata)?;
    Some((|| Ok(vec![list?]))())
}

pub(super) fn read_description_auto_entry<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
) -> Option<ListEntry<'input>> {
    reader
        .attempt(|reader| {
            reader.skip_newlines();
            read_description_auto_entry_with_metadata(reader, state, offset, block_metadata)
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.skip_newlines();
                reader.absent(|reader| read_at_ordinary_parent_item(reader, state, offset))?;
                let start = reader.pos;
                let kind = read_description_ordinary_child_kind(reader, state, offset, false)?;
                let body_offset = reader.pos;
                Some(ListEntry {
                    start,
                    body_offset,
                    metadata: None,
                    kind,
                })
            })
        })
        .or_else(|| {
            reader.absent(|reader| read_at_callout_parent_item(reader, state, offset))?;
            reader.ahead(|reader| read_at_callout_list_item(reader))?;
            let start = reader.pos;
            let metadata = read_nested_list_content_metadata(block_metadata);
            Some(ListEntry {
                start,
                body_offset: start,
                metadata: Some(Box::new(metadata)),
                kind: ListKind::Callout,
            })
        })
}

fn read_description_ordinary_child_kind<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    own: bool,
) -> Option<ListKind<'input>> {
    let scope = read_ordinary_list_scope(state, offset);
    reader
        .attempt(|reader| {
            read_parent_is_some(reader, scope.unordered)?;
            reader.ahead(|reader| {
                read_at_nested_unordered_marker(
                    reader,
                    state,
                    offset,
                    scope.unordered.unwrap_or_default(),
                )
            })?;
            Some(ListKind::Unordered(OrdinaryListKind {
                parent_other: scope.ordered,
                parent_same: scope.unordered,
                allow_continuation: false,
                has_own_metadata: own,
            }))
        })
        .or_else(|| {
            reader.attempt(|reader| {
                read_parent_is_none(reader, scope.unordered)?;
                reader.ahead(|reader| {
                    reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
                    read_unordered_list_marker(reader)?;
                    read_whitespace(reader)?;
                    Some(())
                })?;
                Some(ListKind::Unordered(OrdinaryListKind {
                    parent_other: scope.ordered,
                    parent_same: None,
                    allow_continuation: true,
                    has_own_metadata: own,
                }))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                read_parent_is_some(reader, scope.ordered)?;
                reader.ahead(|reader| {
                    read_at_nested_ordered_marker(
                        reader,
                        state,
                        offset,
                        scope.ordered.unwrap_or_default(),
                    )
                })?;
                Some(ListKind::Ordered(OrdinaryListKind {
                    parent_other: scope.unordered,
                    parent_same: scope.ordered,
                    allow_continuation: false,
                    has_own_metadata: own,
                }))
            })
        })
        .or_else(|| {
            read_parent_is_none(reader, scope.ordered)?;
            reader.ahead(|reader| {
                reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
                read_ordered_list_marker(reader)?;
                read_whitespace(reader)?;
                Some(())
            })?;
            Some(ListKind::Ordered(OrdinaryListKind {
                parent_other: scope.unordered,
                parent_same: None,
                allow_continuation: true,
                has_own_metadata: own,
            }))
        })
}

fn read_description_auto_entry_with_metadata<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
) -> Option<ListEntry<'input>> {
    reader.ahead(|reader| {
        reader.skip(1, usize::MAX, |reader| {
            read_attribute_or_anchor_line_match(reader, state)?;
            reader.skip_newlines();
            Some(())
        })?;
        reader.absent(|reader| read_at_ordinary_parent_item(reader, state, offset))?;
        reader
            .attempt(|reader| read_at_list_item_start(reader))
            .or_else(|| {
                reader.absent(|reader| read_at_callout_parent_item(reader, state, offset))?;
                read_at_callout_list_item(reader)?;
                Some(())
            })?;
        Some(())
    })?;
    let start = reader.pos;
    let metadata = read_parsed_nested_list_metadata(
        reader,
        state,
        offset,
        block_metadata.parent_section_level,
    )?;
    let kind = reader
        .attempt(|reader| {
            reader.ahead(|reader| read_at_callout_list_item(reader))?;
            read_structural_block_boundaries(reader, state, &metadata)?;
            Some(ListKind::Callout)
        })
        .or_else(|| read_description_ordinary_child_kind(reader, state, offset, true))?;
    let body_offset = reader.pos;
    Some(ListEntry {
        start,
        body_offset,
        metadata: Some(Box::new(metadata)),
        kind,
    })
}

// A blank line before `+` returns from a nested description to its ordinary parent.
fn read_description_continuation_gap<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
) -> Option<()> {
    let gap = reader.capture(|reader| reader.skip(0, usize::MAX, |reader| read_eol(reader)))?;
    reader.check({
        (gap.is_empty()
            || state
                .ordinary_list_scope
                .is_none_or(|scope| scope.offset != state.list_scope_offset(offset)))
        .then_some(())
        .ok_or("continuation belongs to ordinary parent")
    })
}

pub(super) fn read_description_continuation_prefix<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
) -> Option<()> {
    read_description_continuation_gap(reader, state, offset)?;
    reader.literal("+")?;
    read_eol(reader)?;
    reader.absent(|reader| read_at_open_list_item_after_metadata(reader, state, offset))?;
    Some(())
}

// Parse one or more explicit continuations for description lists
// Same pattern as list_explicit_continuation: + marker followed by a single block
// Uses block_in_continuation to prevent lists inside continuations from consuming
// further continuations that belong to the parent item
fn read_description_list_explicit_continuation<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
    delimiter: &'input str,
) -> Option<Result<Vec<Block<'input>>, Error>> {
    let continuations = reader.collect(1, usize::MAX, |reader| {
        read_description_continuation_prefix(reader, state, offset)?;
        read_block_in_continuation(
            reader,
            state,
            offset,
            block_metadata.parent_section_level,
            Some(ListMarker::Description(delimiter)),
        )
    })?;
    Some({
        tracing::debug!(
            count = continuations.len(),
            "Description list explicit continuation blocks"
        );
        Ok(continuations.into_iter().filter_map(Result::ok).collect())
    })
}

// Parse a single immediate continuation (0 empty lines before +)
// These attach to the current (most recent) list item per AsciiDoc spec.
// Uses block_in_continuation to prevent lists inside continuations from consuming
// further continuations that belong to the parent item.
// Pattern: exactly one newline before + (content\n+\nblock)
pub(super) fn read_list_explicit_continuation_immediate<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
    parent_marker: Option<ListMarker<'input>>,
) -> Option<Result<Block<'input>, Error>> {
    read_list_continuation_immediate_prefix(reader, state, offset)?;
    let block = read_block_in_continuation(
        reader,
        state,
        offset,
        block_metadata.parent_section_level,
        parent_marker,
    )?;
    Some({
        tracing::debug!("List immediate continuation block (0 empty lines)");
        block
    })
}

// Parse a single ancestor continuation (1+ empty lines before +)
// Per AsciiDoc spec: each empty line before + moves attachment up one nesting level.
// 1 empty line = parent, 2 empty lines = grandparent, etc.
// Uses block_in_continuation to prevent lists inside continuations from consuming
// further continuations that belong to the parent item.
// Pattern: two or more newlines before + (content\n\n+\nblock)
pub(super) fn read_list_explicit_continuation_ancestor<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
    parent_marker: Option<ListMarker<'input>>,
) -> Option<Result<Block<'input>, Error>> {
    read_list_continuation_ancestor_prefix(reader, state, offset)?;
    let block = read_block_in_continuation(
        reader,
        state,
        offset,
        block_metadata.parent_section_level,
        parent_marker,
    )?;
    Some({
        tracing::debug!("List ancestor continuation block (1+ empty lines)");
        block
    })
}

pub(super) fn read_list_continuation_immediate_prefix<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
) -> Option<()> {
    read_eol(reader)?;
    reader.absent(|reader| read_eol(reader))?;
    reader.literal("+")?;
    read_eol(reader)?;
    reader.absent(|reader| read_at_open_list_item_after_metadata(reader, state, offset))?;
    Some(())
}

pub(super) fn read_list_continuation_ancestor_prefix<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
) -> Option<()> {
    read_eol(reader)?;
    reader.skip(1, usize::MAX, |reader| read_eol(reader))?;
    reader.literal("+")?;
    read_eol(reader)?;
    reader.absent(|reader| read_at_open_list_item_after_metadata(reader, state, offset))?;
    Some(())
}

// Asciidoctor drops a `+` that comes before an item of an open list,
// together with any block metadata between them, and the list continues
// with that item. Comments without metadata stay attached as comment nodes.
pub(super) fn read_parent_item_continuation<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
) -> Option<()> {
    reader.skip(1, usize::MAX, |reader| read_eol(reader))?;
    reader.literal("+")?;
    reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
    read_eol(reader)?;
    reader.ahead(|reader| read_at_open_list_item_after_metadata(reader, state, offset))?;
    read_dropped_continuation_metadata(reader, state)?;
    Some(())
}

fn read_at_open_list_item_after_metadata<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
) -> Option<()> {
    read_dropped_continuation_metadata(reader, state)?;
    reader
        .attempt(|reader| read_at_description_parent_item(reader, state, offset))
        .or_else(|| reader.attempt(|reader| read_at_ordinary_parent_item(reader, state, offset)))
        .or_else(|| read_at_callout_parent_item(reader, state, offset))?;
    Some(())
}

// Block metadata, and comments around it, with no block to apply to.
fn read_dropped_continuation_metadata<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    Some(reader.attempt(|reader| {
        reader.skip(0, usize::MAX, |reader| {
            read_metadata_comment_match(reader)?;
            reader.skip_newlines();
            Some(())
        })?;
        read_block_metadata_line_match(reader, state)?;
        reader.skip_newlines();
        reader.skip(0, usize::MAX, |reader| {
            reader
                .attempt(|reader| read_block_metadata_line_match(reader, state))
                .or_else(|| read_metadata_comment_match(reader))?;
            reader.skip_newlines();
            Some(())
        })?;
        Some(())
    }))
    .map(|_| ())
}

// Asciidoctor drops a continuation with no attachable block, including one
// followed only by unused metadata. Leave that metadata for the block sequence
// so any document-attribute events are retained.
pub(super) fn read_list_dangling_continuation<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader.skip(1, usize::MAX, |reader| read_eol(reader))?;
    reader.literal("+")?;
    reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
    reader.attempt(|reader| read_eol(reader));
    reader.ahead(|reader| {
        reader
            .attempt(|reader| read_eol(reader))
            .or_else(|| reader.attempt(|reader| reader.absent(crate::cursor::Cursor::any)))
            .or_else(|| read_trailing_block_metadata_match(reader, state))
    })?;
    {
        tracing::debug!("Dropped dangling list continuation marker");

        Some(())
    }
}
