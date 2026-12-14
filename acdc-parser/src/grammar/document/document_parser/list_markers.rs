use super::{
    AttributeOrAnchorLine, Block, BlockAttributeMode, BlockParsingMetadata, Cursor, Error,
    InlineNode, ListItem, ListLevel, ListMarker, OrdinaryListScope, Paragraph, ParsedAttributeList,
    ParserState, Plain, SectionLevel, TitleSlot, Warning, WarningKind,
    attributes::{
        read_anchor, read_attribute_list_content, read_attributes_line_at,
        read_empty_list_separator, read_open_square_bracket,
    },
    callouts::{read_at_callout_list_item, read_at_callout_parent_item},
    descriptions::read_check_line_is_description_list,
    finish_block_parsing_metadata,
    list_steps::read_raw_unordered_list_marker,
    push_metadata_anchor, resolve_block_anchor_reftext,
    tokens::{
        read_comma, read_comment_line, read_digits, read_double_close_square_bracket,
        read_double_open_square_bracket, read_eol, read_whitespace,
    },
};

#[inline]
fn read_raw_ordered_list_marker<'input>(reader: &mut Cursor<'input>) -> Option<&'input str> {
    reader.capture(|reader| {
        reader.attempt(|reader| read_digits(reader));
        reader.skip(1, usize::MAX, |reader| reader.literal("."))?;
        Some(())
    })
}

pub(super) fn read_unordered_list_marker<'input>(
    reader: &mut Cursor<'input>,
) -> Option<&'input str> {
    let marker = read_raw_unordered_list_marker(reader)?;
    reader.check({
        ListLevel::try_from(ListItem::parse_depth_from_marker(marker).unwrap_or(1))
            .map(|_| marker)
            .map_err(|_| "supported list depth")
    })
}

pub(super) fn read_ordered_list_marker<'input>(reader: &mut Cursor<'input>) -> Option<&'input str> {
    let marker = read_raw_ordered_list_marker(reader)?;
    reader.check({
        ListLevel::try_from(ListItem::parse_depth_from_marker(marker).unwrap_or(1))
            .map(|_| marker)
            .map_err(|_| "supported list depth")
    })
}

pub(super) fn read_excessive_list_marker(reader: &mut Cursor<'_>) -> Option<()> {
    reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
    let marker = reader
        .attempt(|reader| read_raw_unordered_list_marker(reader))
        .or_else(|| read_raw_ordered_list_marker(reader))?;
    reader.ahead(|reader| read_whitespace(reader))?;
    reader.check({
        (ListItem::parse_depth_from_marker(marker).unwrap_or(1) > usize::from(ListLevel::MAX))
            .then_some(())
            .ok_or("excessive list depth")
    })
}

pub(super) fn read_excessive_list_item<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    start: usize,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
) -> Option<Result<Block<'input>, Error>> {
    let span_start = reader.pos;
    reader.ahead(|reader| read_excessive_list_marker(reader))?;
    let content = reader
        .capture(|reader| reader.until(1, "[^'\\n']", |bytes| memchr::memchr(b'\n', bytes)))?;
    let span_end = reader.pos;
    Some({
        let location = state.create_block_location(span_start, span_end, offset);
        state.add_warning(Warning::new(
            WarningKind::ContentRecovery {
                message: "list marker depth exceeds 255; preserving item as literal text".into(),
            },
            Some(state.create_error_source_location(location.clone())),
        ));
        Ok(Block::Paragraph(Paragraph {
            metadata: block_metadata.metadata.clone(),
            title: block_metadata.title.clone(),
            content: vec![InlineNode::Plain(Plain {
                content: content.into(),
                location,
                escaped: false,
            })]
            .into(),
            location: state.create_block_location(start, span_end, offset),
            source_text: Some(content),
        }))
    })
}

pub(super) fn read_description_list_marker<'input>(
    reader: &mut Cursor<'input>,
) -> Option<&'input str> {
    reader.capture(|reader| {
        reader
            .literal("::::")
            .or_else(|| reader.literal(":::"))
            .or_else(|| reader.literal("::"))
            .or_else(|| reader.literal(";;"))
    })
}

pub(super) fn read_callout_list_marker<'input>(reader: &mut Cursor<'input>) -> Option<&'input str> {
    reader.capture(|reader| {
        reader.literal("<")?;
        reader
            .attempt(|reader| read_digits(reader))
            .or_else(|| reader.literal("."))?;
        reader.literal(">")?;
        Some(())
    })
}

// This restricted form excludes titles and document attributes, which
// asciidoctor does not assign to an automatically nested list.
fn read_nested_list_metadata<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    parent_section_level: Option<SectionLevel>,
) -> Option<Result<BlockParsingMetadata<'input>, Error>> {
    let meta_start = reader.pos;
    let lines = reader.collect(1, usize::MAX, |reader| {
        let line = reader
            .attempt(|reader| {
                let anchor = read_anchor(reader, state, offset)?;
                Some(AttributeOrAnchorLine::Anchor(anchor))
            })
            .or_else(|| {
                let attr = read_attributes_line_at(reader, state, offset)?;
                Some(AttributeOrAnchorLine::Attributes(Box::new(attr)))
            })?;
        let end = reader.pos;
        reader.skip_newlines();
        Some((line, end))
    })?;
    Some((|| {
        let mut attributes = ParsedAttributeList::default();
        let meta_end = lines.last().map_or(meta_start, |(_, end)| *end);
        for (line, _) in lines {
            match line {
                AttributeOrAnchorLine::Anchor(anchor) => {
                    push_metadata_anchor(state, &mut attributes.metadata, anchor)?;
                }
                AttributeOrAnchorLine::Attributes(parsed) => {
                    attributes.merge(*parsed, state.options.compatibility_mode);
                }
            }
        }
        attributes.metadata.location =
            Some(state.create_block_location(meta_start, meta_end, offset));
        finish_block_parsing_metadata(
            state,
            attributes,
            TitleSlot::default(),
            parent_section_level,
        )
    })())
}

pub(super) fn read_parsed_nested_list_metadata<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    parent_section_level: Option<SectionLevel>,
) -> Option<BlockParsingMetadata<'input>> {
    let metadata = read_nested_list_metadata(reader, state, offset, parent_section_level)?;
    reader.check({
        metadata.map_err(|_| {
            tracing::error!("error parsing nested list metadata");
            "nested list metadata parse error"
        })
    })
}

pub(super) fn read_block_attribute_start<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader
        .attempt(|reader| reader.absent(|reader| read_double_open_square_bracket(reader)))
        .or_else(|| {
            reader.ahead(|reader| {
                reader.literal("[[")?;
                reader.absent(|reader| reader.literal("["))?;
                Some(())
            })?;
            reader.check({
                (state.options.compatibility_mode == crate::CompatibilityMode::Draft)
                    .then_some(())
                    .ok_or("draft anchor shorthand")
            })
        })
}

fn read_attributes_line_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader.absent(|reader| read_empty_list_separator(reader))?;
    read_block_attribute_start(reader, state)?;
    read_open_square_bracket(reader)?;
    read_attribute_list_content(reader, state, BlockAttributeMode::Block)?;
    reader
        .attempt(|reader| read_eol(reader))
        .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
    Some(())
}

pub(super) fn read_anchor_line_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    read_double_open_square_bracket(reader)?;
    reader.skip(1, usize::MAX, |reader| {
        reader.character(
            |c| !matches!(c, '\'' | ',' | ']' | '[' | ' ' | '\t' | '\n' | '\r'),
            "[^'\\'' | ',' | ']' | '[' | ' ' | '\\t' | '\\n' | '\\r']",
        )
    })?;
    reader
        .attempt(|reader| {
            read_comma(reader)?;
            read_block_anchor_reftext_match(reader, state)?;
            Some(())
        })
        .or_else(|| read_double_close_square_bracket(reader))?;
    reader
        .attempt(|reader| read_eol(reader))
        .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
    Some(())
}

fn read_block_anchor_reftext_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    let text = reader.capture(|reader| {
        reader.until(1, "[^'\\n' | '\\r']", |bytes| {
            memchr::memchr2(b'\n', b'\r', bytes)
        })
    })?;
    reader.check({
        text.strip_suffix("]]")
            .and_then(|source| {
                resolve_block_anchor_reftext(
                    source,
                    &state.document_attributes,
                    state.options.compatibility_mode,
                )
            })
            .map(|_| ())
            .ok_or("block anchor reference text")
    })
}

pub(super) fn read_attribute_or_anchor_line_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader
        .attempt(|reader| read_anchor_line_match(reader, state))
        .or_else(|| read_attributes_line_match(reader, state))
}

pub(super) fn read_nested_list_metadata_gap(reader: &mut Cursor<'_>) -> Option<()> {
    reader
        .attempt(|reader| read_eol(reader))
        .or_else(|| read_comment_line(reader))
}

pub(super) fn read_nested_unordered_child_after_metadata<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    current_marker: &str,
    _parent_ordered_marker: Option<&'input str>,
) -> Option<()> {
    reader.skip(1, usize::MAX, |reader| {
        read_attribute_or_anchor_line_match(reader, state)?;
        reader.skip_newlines();
        Some(())
    })?;
    reader.skip(0, usize::MAX, |reader| {
        read_nested_list_metadata_gap(reader)
    })?;
    reader
        .attempt(|reader| {
            reader.absent(|reader| read_at_open_ordered_marker(reader, state, offset))?;
            reader.ahead(|reader| {
                reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
                read_ordered_list_marker(reader)?;
                read_whitespace(reader)?;
                Some(())
            })?;
            Some(())
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.ahead(|reader| {
                    read_at_nested_unordered_marker(reader, state, offset, current_marker)
                })
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.absent(|reader| read_at_callout_parent_item(reader, state, offset))?;
                read_at_callout_list_item(reader)?;
                Some(())
            })
        })
        .or_else(|| {
            reader.absent(|reader| read_at_list_item_start(reader))?;
            reader.absent(|reader| read_at_callout_list_item(reader))?;
            read_check_line_is_description_list(reader, state, offset)?;
            Some(())
        })?;
    Some(())
}

pub(super) fn read_nested_ordered_child_after_metadata<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    current_marker: &str,
    _parent_unordered_marker: Option<&'input str>,
) -> Option<()> {
    reader.skip(1, usize::MAX, |reader| {
        read_attribute_or_anchor_line_match(reader, state)?;
        reader.skip_newlines();
        Some(())
    })?;
    reader.skip(0, usize::MAX, |reader| {
        read_nested_list_metadata_gap(reader)
    })?;
    reader
        .attempt(|reader| {
            reader.absent(|reader| read_at_open_unordered_marker(reader, state, offset))?;
            reader.ahead(|reader| {
                reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
                read_unordered_list_marker(reader)?;
                read_whitespace(reader)?;
                Some(())
            })?;
            Some(())
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.ahead(|reader| {
                    read_at_nested_ordered_marker(reader, state, offset, current_marker)
                })
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.absent(|reader| read_at_callout_parent_item(reader, state, offset))?;
                read_at_callout_list_item(reader)?;
                Some(())
            })
        })
        .or_else(|| {
            reader.absent(|reader| read_at_list_item_start(reader))?;
            reader.absent(|reader| read_at_callout_list_item(reader))?;
            read_check_line_is_description_list(reader, state, offset)?;
            Some(())
        })?;
    Some(())
}

// Helper rule to check if we're at the start of a new list item (lookahead)
pub(super) fn read_at_list_item_start(reader: &mut Cursor<'_>) -> Option<()> {
    reader
        .attempt(|reader| read_excessive_list_marker(reader))
        .or_else(|| {
            reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
            reader
                .attempt(|reader| read_unordered_list_marker(reader).map(|_| ()))
                .or_else(|| read_ordered_list_marker(reader).map(|_| ()))?;
            read_whitespace(reader)?;
            Some(())
        })
}

fn read_enter_ordinary_list<'input>(
    state: &mut ParserState<'input>,
    offset: usize,
    unordered: Option<&'input str>,
    ordered: Option<&'input str>,
) -> Option<OrdinaryListScope<'input>> {
    let parent = state.ordinary_list_scope;
    let mut scope = parent
        .filter(|scope| scope.offset == state.list_scope_offset(offset))
        .unwrap_or(OrdinaryListScope {
            offset: state.list_scope_offset(offset),
            ..OrdinaryListScope::default()
        });
    scope.unordered = unordered.or(scope.unordered);
    scope.ordered = ordered.or(scope.ordered);
    if let Some(marker) = unordered {
        scope.open.insert(ListMarker::Unordered(marker));
    }
    if let Some(marker) = ordered {
        scope.open.insert(ListMarker::Ordered(marker));
    }
    state.ordinary_list_scope = Some(scope);
    parent
}

pub(super) fn read_ordinary_list_scope<'input>(
    state: &mut ParserState<'input>,
    offset: usize,
) -> OrdinaryListScope<'input> {
    state
        .ordinary_list_scope
        .filter(|scope| scope.offset == state.list_scope_offset(offset))
        .unwrap_or_default()
}

fn read_ordinary_list_marker<'input>(reader: &mut Cursor<'input>) -> Option<ListMarker<'input>> {
    reader
        .attempt(|reader| {
            reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
            let marker = read_unordered_list_marker(reader)?;
            read_whitespace(reader)?;
            Some(ListMarker::Unordered(marker))
        })
        .or_else(|| {
            reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
            let marker = read_ordered_list_marker(reader)?;
            read_whitespace(reader)?;
            Some(ListMarker::Ordered(marker))
        })
}

// An item whose marker matches an ordinary list open at this offset.
pub(super) fn read_at_ordinary_parent_item<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
) -> Option<()> {
    let candidate = read_ordinary_list_marker(reader)?;
    let scope = read_ordinary_list_scope(state, offset);
    reader.check(
        scope
            .open
            .contains(candidate)
            .then_some(())
            .ok_or("not an ordinary parent item"),
    )
}

// An item of an open list of the other type, for a list nested across types.
pub(super) fn read_at_open_ordered_marker<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
) -> Option<()> {
    reader.ahead(|reader| {
        reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
        read_ordered_list_marker(reader)?;
        read_whitespace(reader)?;
        Some(())
    })?;
    read_at_ordinary_parent_item(reader, state, offset)?;
    Some(())
}

pub(super) fn read_at_open_unordered_marker<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
) -> Option<()> {
    reader.ahead(|reader| {
        reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
        read_unordered_list_marker(reader)?;
        read_whitespace(reader)?;
        Some(())
    })?;
    read_at_ordinary_parent_item(reader, state, offset)?;
    Some(())
}

// As in Asciidoctor, an item continues the list whose marker it matches.
// An item that matches an enclosing list ends the list marked
// `base_marker`; any other marker starts a list nested in its item.
pub(super) fn read_at_enclosing_unordered_marker<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    base_marker: &str,
) -> Option<()> {
    reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
    let marker = read_unordered_list_marker(reader)?;
    read_whitespace(reader)?;
    let scope = read_ordinary_list_scope(state, offset);
    reader.check({
        let candidate = ListMarker::Unordered(marker);
        (scope.open.contains(candidate)
            && !ListMarker::Unordered(base_marker).same_ordinary_list(candidate))
        .then_some(())
        .ok_or("not an enclosing list item")
    })
}

pub(super) fn read_at_enclosing_ordered_marker<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    base_marker: &str,
) -> Option<()> {
    reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
    let marker = read_ordered_list_marker(reader)?;
    read_whitespace(reader)?;
    let scope = read_ordinary_list_scope(state, offset);
    reader.check({
        let candidate = ListMarker::Ordered(marker);
        (scope.open.contains(candidate)
            && !ListMarker::Ordered(base_marker).same_ordinary_list(candidate))
        .then_some(())
        .ok_or("not an enclosing list item")
    })
}

pub(super) fn read_at_nested_unordered_marker<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    base_marker: &str,
) -> Option<()> {
    reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
    let marker = read_unordered_list_marker(reader)?;
    read_whitespace(reader)?;
    let scope = read_ordinary_list_scope(state, offset);
    reader.check({
        let candidate = ListMarker::Unordered(marker);
        (!scope.open.contains(candidate)
            && !ListMarker::Unordered(base_marker).same_ordinary_list(candidate))
        .then_some(())
        .ok_or("not a nested list item")
    })
}

pub(super) fn read_at_nested_ordered_marker<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    base_marker: &str,
) -> Option<()> {
    reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
    let marker = read_ordered_list_marker(reader)?;
    read_whitespace(reader)?;
    let scope = read_ordinary_list_scope(state, offset);
    reader.check({
        let candidate = ListMarker::Ordered(marker);
        (!scope.open.contains(candidate)
            && !ListMarker::Ordered(base_marker).same_ordinary_list(candidate))
        .then_some(())
        .ok_or("not a nested list item")
    })
}

// Helper rule to check if we're at an ordered list marker ahead (after newlines)
pub(super) fn read_at_ordered_marker_ahead(reader: &mut Cursor<'_>) -> Option<()> {
    reader.skip(1, usize::MAX, |reader| read_eol(reader))?;
    reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
    read_ordered_list_marker(reader)?;
    Some(())
}

// Helper rule to check if we're at an unordered list marker ahead (after newlines)
pub(super) fn read_at_unordered_marker_ahead(reader: &mut Cursor<'_>) -> Option<()> {
    reader.skip(1, usize::MAX, |reader| read_eol(reader))?;
    reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
    read_unordered_list_marker(reader)?;
    Some(())
}

// Helper rule to check if we're at a list separator (forces list termination)
// Matches either a line comment (//) or empty block attributes ([]) on their own line
// Note: Separator must be preceded by at least one blank line (2+ newlines)
// Without a blank line before it, a comment is just skipped, not a separator
pub(super) fn read_at_list_separator(reader: &mut Cursor<'_>) -> Option<()> {
    reader.skip(2, usize::MAX, |reader| read_eol(reader))?;
    read_at_list_separator_content(reader)?;
    Some(())
}

// Helper rule to check for separator content at current position (no leading newlines)
// Used by continuation_lines to stop at separators
fn read_at_list_separator_content(reader: &mut Cursor<'_>) -> Option<()> {
    reader
        .attempt(|reader| {
            reader.literal("//")?;
            reader.until(0, "[^'\\n']", |bytes| memchr::memchr(b'\n', bytes))?;
            reader
                .attempt(|reader| reader.ahead(|reader| read_eol(reader)))
                .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
            Some(())
        })
        .or_else(|| {
            // Line comment separator
            reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
            reader.literal("[")?;
            reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
            reader.literal("]")?;
            reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
            reader
                .attempt(|reader| reader.ahead(|reader| read_eol(reader)))
                .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
            Some(())
        })
}

// Empty block attributes
pub(super) fn read_unordered_list_principal_continuation<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    current_marker: &str,
    parent_ordered_marker: Option<&'input str>,
) -> Option<&'input str> {
    read_eol(reader)?;
    read_unordered_list_principal_line(reader, state, offset, current_marker, parent_ordered_marker)
}

pub(super) fn read_unordered_list_principal_line<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    current_marker: &str,
    parent_ordered_marker: Option<&'input str>,
) -> Option<&'input str> {
    reader.absent(|reader| {
        reader
            .attempt(|reader| reader.ahead(|reader| read_eol(reader)))
            .or_else(|| {
                reader.attempt(|reader| reader.ahead(|reader| read_at_list_item_start(reader)))
            })
            .or_else(|| {
                reader.attempt(|reader| {
                    reader.ahead(|reader| {
                        reader.literal("+")?;
                        reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
                        reader
                            .attempt(|reader| read_eol(reader))
                            .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
                        Some(())
                    })
                })
            })
            .or_else(|| {
                reader
                    .attempt(|reader| reader.ahead(|reader| read_at_list_separator_content(reader)))
            })
            .or_else(|| {
                reader.attempt(|reader| {
                    reader.ahead(|reader| {
                        read_nested_unordered_child_after_metadata(
                            reader,
                            state,
                            offset,
                            current_marker,
                            parent_ordered_marker,
                        )
                    })
                })
            })
            .or_else(|| reader.attempt(|reader| read_at_callout_list_item(reader)))
            .or_else(|| read_check_line_is_description_list(reader, state, offset))
    })?;
    Some(reader.line())
}

pub(super) fn read_ordered_list_principal_continuation<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    current_marker: &str,
    parent_unordered_marker: Option<&'input str>,
) -> Option<&'input str> {
    read_eol(reader)?;
    read_ordered_list_principal_line(
        reader,
        state,
        offset,
        current_marker,
        parent_unordered_marker,
    )
}

pub(super) fn read_ordered_list_principal_line<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    current_marker: &str,
    parent_unordered_marker: Option<&'input str>,
) -> Option<&'input str> {
    reader.absent(|reader| {
        reader
            .attempt(|reader| reader.ahead(|reader| read_eol(reader)))
            .or_else(|| {
                reader.attempt(|reader| reader.ahead(|reader| read_at_list_item_start(reader)))
            })
            .or_else(|| {
                reader.attempt(|reader| {
                    reader.ahead(|reader| {
                        reader.literal("+")?;
                        reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
                        reader
                            .attempt(|reader| read_eol(reader))
                            .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
                        Some(())
                    })
                })
            })
            .or_else(|| {
                reader
                    .attempt(|reader| reader.ahead(|reader| read_at_list_separator_content(reader)))
            })
            .or_else(|| {
                reader.attempt(|reader| {
                    reader.ahead(|reader| {
                        read_nested_ordered_child_after_metadata(
                            reader,
                            state,
                            offset,
                            current_marker,
                            parent_unordered_marker,
                        )
                    })
                })
            })
            .or_else(|| reader.attempt(|reader| read_at_callout_list_item(reader)))
            .or_else(|| read_check_line_is_description_list(reader, state, offset))
    })?;
    Some(reader.line())
}

// Block metadata in column one after a blank line starts a new description list.
// Indented metadata-like text remains part of the current item.
pub(super) fn read_at_dlist_block_boundary(reader: &mut Cursor<'_>) -> Option<()> {
    reader.skip(2, usize::MAX, |reader| read_eol(reader))?;
    reader.ahead(|reader| {
        reader
            .attempt(|reader| {
                reader.literal("[")?;
                reader
                    .absent(|reader| reader.character(|c| matches!(c, ']' | '['), "[']' | '[']"))?;
                reader.until(1, "[^']' | '\\n']", |bytes| {
                    memchr::memchr2(b']', b'\n', bytes)
                })?;
                reader.literal("]")?;
                reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
                read_eol(reader)?;
                Some(())
            })
            .or_else(|| {
                reader.attempt(|reader| {
                    reader.literal("[[")?;
                    reader.until(1, "[^']']", |bytes| memchr::memchr(b']', bytes))?;
                    reader.literal("]]")?;
                    reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
                    read_eol(reader)?;
                    Some(())
                })
            })
            .or_else(|| {
                reader.literal(".")?;
                reader.absent(|reader| {
                    reader.character(
                        |c| matches!(c, ' ' | '\t' | '\n' | '\r' | '.'),
                        "[' ' | '\\t' | '\\n' | '\\r' | '.']",
                    )
                })?;
                reader.until(0, "[^'\\n']", |bytes| memchr::memchr(b'\n', bytes))?;
                read_eol(reader)?;
                Some(())
            })
    })?;
    Some(())
}

pub(super) fn read_unordered_list_prefix<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
) -> Option<(&'input str, usize, Option<OrdinaryListScope<'input>>)> {
    reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
    let marker_start = reader.pos;
    let marker = reader.capture(|reader| read_unordered_list_marker(reader))?;
    reader.ahead(|reader| read_whitespace(reader))?;
    let parent = read_enter_ordinary_list(state, offset, Some(marker), None);
    Some((marker, marker_start, parent))
}

pub(super) fn read_ordered_list_prefix<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
) -> Option<(&'input str, usize, Option<OrdinaryListScope<'input>>)> {
    reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
    let marker_start = reader.pos;
    let marker = reader.capture(|reader| read_ordered_list_marker(reader))?;
    reader.ahead(|reader| read_whitespace(reader))?;
    let parent = read_enter_ordinary_list(state, offset, None, Some(marker));
    Some((marker, marker_start, parent))
}
