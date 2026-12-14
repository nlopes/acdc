use super::{
    BlockParsingMetadata, Cursor, FormatKind, Formatted, FormattingForm, InlineNode, ParserState,
    PositionWithOffset, StandaloneCurvedApostrophe, Substitution, byte_came_from_attribute,
    check_code_opening_boundary, check_constrained_closing_at_end,
    check_constrained_opening_boundary, code_followed_by_attribute, formatted_span,
    formatting_link_prefix, formatting_text_end,
    hyperlinks::{
        read_cross_reference_macro_match, read_cross_reference_shorthand_match,
        read_link_macro_content_part, read_link_macro_source,
    },
    process_inlines, process_inlines_or_err,
    text_runs::read_inline_attributes,
    tokens::{read_email_address, read_position, read_url_path_char},
    urls::{
        read_check_macros, read_check_quote_markers, read_empty_quote_content,
        read_url_macro_target_match,
    },
};

pub(super) fn read_bold_text_unconstrained<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let attrs = reader.attempt(|reader| read_inline_attributes(reader, state));
    let start = reader.pos;
    reader.literal("**")?;
    let content_start = reader.pos;
    let content = reader.capture(|reader| {
        reader
            .attempt(|reader| {
                read_empty_quote_content(reader, state)?;
                reader.ahead(|reader| reader.literal("**"))?;
                Some(())
            })
            .or_else(|| {
                reader.skip(1, usize::MAX, |reader| {
                    reader.absent(|reader| reader.literal("**"))?;
                    reader.any()?;
                    Some(())
                })
            })
    })?;
    let close = reader.pos;
    reader.literal("**")?;
    read_check_quote_markers(reader, state, (start, 2), (close, 2))?;
    let end = reader.pos;
    reader.check((|| {
        let bm = BlockParsingMetadata {
            substitutions: state.inline_ctx.substitutions,
            ..BlockParsingMetadata::default()
        };
        tracing::debug!(
            start,
            content_start,
            end,
            offset = state.inline_ctx.offset,
            "Found unconstrained bold text inline"
        );
        let content = process_inlines_or_err!(
            process_inlines(
                state,
                &bm,
                content_start,
                end - 2,
                state.inline_ctx.offset,
                content
            ),
            "could not process unconstrained bold text content"
        )?;
        Ok(formatted_span(
            state,
            attrs,
            Formatted::new(
                FormatKind::Bold,
                FormattingForm::Unconstrained,
                content,
                state.create_block_location(start, end, state.inline_ctx.offset),
            ),
        ))
    })())
}

// Match unconstrained bold without consuming - for use in negative lookaheads.
pub(super) fn read_bold_text_unconstrained_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader.attempt(|reader| read_inline_attributes(reader, state));
    let open = reader.pos;
    reader.literal("**")?;
    reader
        .attempt(|reader| {
            read_empty_quote_content(reader, state)?;
            reader.ahead(|reader| reader.literal("**"))?;
            Some(())
        })
        .or_else(|| {
            reader.skip(1, usize::MAX, |reader| {
                reader.absent(|reader| reader.literal("**"))?;
                reader.any()?;
                Some(())
            })
        })?;
    let close = reader.pos;
    reader.literal("**")?;
    read_check_quote_markers(reader, state, (open, 2), (close, 2))?;
    Some(())
}

// A different non-word character or end of input closes constrained formatting.
// Formatting marks are punctuation too; an underscore remains a word
// character. A repeated marker stays inside its delimiter run. Consuming
// the boundary supports both `&` and `!` lookaheads.
fn read_constrained_boundary_follow<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    marker: char,
) -> Option<()> {
    reader
        .attempt(|reader| {
            {
                let position = reader.pos;
                reader.check({
                    (marker == '`' && code_followed_by_attribute(state, position))
                        .then_some(())
                        .ok_or("code followed by an original attribute reference")
                })
            }?;
            reader
                .any()
                .map(|_| ())
                .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
            Some(())
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.absent(|reader| {
                    reader.character(
                        |c| matches!(c,'a'..='z' | 'A'..='Z' | '0'..='9' | '_'),
                        "['a'..='z' | 'A'..='Z' | '0'..='9' | '_']",
                    )
                })?;
                let c = reader.character(|c| matches!(c, '\0'..='\x7f'), "['\\0'..='\\x7f']")?;
                reader.check(if c == marker {
                    Err("same formatting marker")
                } else {
                    Ok(())
                })
            })
        })
        .or_else(|| reader.attempt(|reader| read_non_word_non_ascii_char(reader)))
        .or_else(|| reader.absent(crate::cursor::Cursor::any))
}

// Non-ASCII text outside Rust's alphabetic and numeric properties.
fn read_non_word_non_ascii_char(reader: &mut Cursor<'_>) -> Option<()> {
    let c = reader.capture(crate::cursor::Cursor::any)?;
    reader.check({
        match c.chars().next() {
            Some(ch) if !ch.is_ascii() && !ch.is_alphanumeric() => Ok(()),
            _ => Err("not a non-word non-ASCII character"),
        }
    })
}

// A complete link owns its label's markers. Recognition has no catalog
// side effects; its content is parsed only after the outer span succeeds.
pub(super) fn read_formatting_link_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader.scan(|input, start| {
        if formatting_link_prefix(&input[start..]) {
            Some((start, ()))
        } else {
            None
        }
    })?;
    read_check_macros(reader, state)?;
    reader
        .attempt(|reader| {
            reader
                .attempt(|reader| read_url_macro_target_match(reader))
                .or_else(|| {
                    reader.attempt(|reader| {
                        reader.literal("link:")?;
                        read_link_macro_source(reader, state)?;
                        Some(())
                    })
                })
                .or_else(|| {
                    reader.literal("mailto:")?;
                    read_email_address(reader)?;
                    reader.attempt(|reader| {
                        reader.literal("?")?;
                        reader.skip(0, usize::MAX, |reader| read_url_path_char(reader))?;
                        Some(())
                    });
                    Some(())
                })?;
            reader.literal("[")?;
            reader.skip(0, usize::MAX, |reader| {
                read_link_macro_content_part(reader, state)
            })?;
            reader.literal("]")?;
            Some(())
        })
        .or_else(|| reader.attempt(|reader| read_cross_reference_macro_match(reader, state)))
        .or_else(|| read_cross_reference_shorthand_match(reader))?;
    Some(())
}

fn read_constrained_formatting_edge<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    content_position: usize,
) -> Option<()> {
    let edge = reader.pos;
    reader.check({
        let whitespace = state
            .input
            .as_bytes()
            .get(content_position)
            .is_some_and(|byte| matches!(byte, b' ' | b'\t'..=b'\r'));
        // Before attribute expansion, the edge was a reference rather than whitespace.
        (!whitespace
            || (state
                .inline_ctx
                .substitutions
                .precedes(Substitution::Quotes, Substitution::Attributes)
                && (byte_came_from_attribute(state, content_position)
                    || state.empty_attribute_offsets.binary_search(&edge).is_ok())))
        .then_some(())
        .ok_or("whitespace at constrained content edge")
    })
}

// Reject invalid closers while scanning so a later marker can close the span.
fn read_constrained_formatting_close<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    marker: char,
) -> Option<()> {
    reader.ahead(|reader| {
        let c = reader.any()?;
        reader.check(
            (c == marker)
                .then_some(())
                .ok_or("constrained formatting delimiter"),
        )
    })?;
    let start = reader.pos;
    read_constrained_formatting_edge(reader, state, start.saturating_sub(1))?;
    let c = reader.any()?;
    let next = reader.pos;
    reader.ahead(|reader| read_constrained_boundary_follow(reader, state, marker))?;
    reader.check({
        (c == marker
            && (c != '`'
                || code_followed_by_attribute(state, next)
                || !matches!(state.input.as_bytes().get(next), Some(b'"' | b'\''))))
        .then_some(())
        .ok_or("constrained formatting delimiter")
    })
}

fn read_constrained_formatting_content<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    marker: char,
) -> Option<()> {
    reader
        .attempt(|reader| {
            read_empty_quote_content(reader, state)?;
            reader.ahead(|reader| read_constrained_formatting_close(reader, state, marker))?;
            Some(())
        })
        .or_else(|| {
            let start = reader.pos;
            read_constrained_formatting_edge(reader, state, start)?;
            reader
                .attempt(|reader| read_formatting_link_match(reader, state))
                .or_else(|| reader.any().map(|_| ()))?;
            reader.skip(0, usize::MAX, |reader| {
                reader
                    .attempt(|reader| read_constrained_formatting_text(reader, marker))
                    .or_else(|| reader.attempt(|reader| read_formatting_link_match(reader, state)))
                    .or_else(|| {
                        reader.absent(|reader| {
                            read_constrained_formatting_close(reader, state, marker)
                        })?;
                        reader.any()?;
                        Some(())
                    })
            })?;
            Some(())
        })
}

fn read_constrained_formatting_text(reader: &mut Cursor<'_>, marker: char) -> Option<()> {
    reader.scan(|input, start| {
        let end = formatting_text_end(input, start, marker);
        if end > start { Some((end, ())) } else { None }
    })
}

pub(super) fn read_bold_text_constrained<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let attrs = reader.attempt(|reader| read_inline_attributes(reader, state));
    let start = reader.pos;
    let content_start = read_position(reader, state);
    reader.literal("*")?;
    let content =
        reader.capture(|reader| read_constrained_formatting_content(reader, state, '*'))?;
    let close = reader.pos;
    reader.literal("*")?;
    read_check_quote_markers(reader, state, (start, 1), (close, 1))?;
    let end = reader.pos;
    reader.ahead(|reader| read_constrained_boundary_follow(reader, state, '*'))?;
    reader.check((|| {
        // Check if we're at start of input OR preceded by word boundary character
        let absolute_pos = start + state.inline_ctx.offset;
        if !check_constrained_opening_boundary(
            absolute_pos,
            state.input.as_bytes(),
            state.outer_constrained_delimiter,
            b'*',
        ) {
            tracing::debug!(absolute_pos, "Invalid word boundary for constrained bold");
            return Err("invalid word boundary for constrained bold");
        }

        // Check closing boundary: if at end of input, validate outer delimiter
        if !check_constrained_closing_at_end(
            end,
            state.input.len(),
            state.outer_constrained_delimiter,
        ) {
            return Err("invalid closing boundary for constrained bold");
        }

        let bm = BlockParsingMetadata {
            substitutions: state.inline_ctx.substitutions,
            ..BlockParsingMetadata::default()
        };
        tracing::debug!(
            offset = state.inline_ctx.offset,
            "Found constrained bold text inline"
        );
        let adjusted_content_start = PositionWithOffset {
            offset: content_start.offset + 1,
            position: content_start.position,
        };
        let saved_delimiter = state.outer_constrained_delimiter;
        state.outer_constrained_delimiter = Some(b'*');
        let result = process_inlines_or_err!(
            process_inlines(
                state,
                &bm,
                adjusted_content_start.offset,
                end - 1,
                state.inline_ctx.offset,
                content
            ),
            "could not process constrained bold text content"
        );
        state.outer_constrained_delimiter = saved_delimiter;
        let content = result?;

        Ok(formatted_span(
            state,
            attrs,
            Formatted::new(
                FormatKind::Bold,
                FormattingForm::Constrained,
                content,
                state.create_block_location(start, end, state.inline_ctx.offset),
            ),
        ))
    })())
}

pub(super) fn read_bold_text_constrained_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    let boundary_pos = reader.pos;
    reader.attempt(|reader| read_inline_attributes(reader, state));
    let open = reader.pos;
    reader.literal("*")?;
    read_constrained_formatting_content(reader, state, '*')?;
    let close = reader.pos;
    reader.literal("*")?;
    read_check_quote_markers(reader, state, (open, 1), (close, 1))?;
    let closing_pos = reader.pos;
    read_constrained_boundary_follow(reader, state, '*')?;
    reader.check({
        let valid_opening = check_constrained_opening_boundary(
            boundary_pos,
            state.input.as_bytes(),
            state.outer_constrained_delimiter,
            b'*',
        );
        let valid_closing = check_constrained_closing_at_end(
            closing_pos,
            state.input.len(),
            state.outer_constrained_delimiter,
        );

        if valid_opening && valid_closing {
            Ok(())
        } else {
            Err("invalid word boundary")
        }
    })
}

pub(super) fn read_italic_text_constrained<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let attrs = reader.attempt(|reader| read_inline_attributes(reader, state));
    let start = reader.pos;
    let content_start = read_position(reader, state);
    reader.literal("_")?;
    let content =
        reader.capture(|reader| read_constrained_formatting_content(reader, state, '_'))?;
    let close = reader.pos;
    reader.literal("_")?;
    read_check_quote_markers(reader, state, (start, 1), (close, 1))?;
    let end = reader.pos;
    reader.ahead(|reader| read_constrained_boundary_follow(reader, state, '_'))?;
    reader.check((|| {
        // Check if we're at start of input OR preceded by word boundary character
        let absolute_pos = start + state.inline_ctx.offset;
        if !check_constrained_opening_boundary(
            absolute_pos,
            state.input.as_bytes(),
            state.outer_constrained_delimiter,
            b'_',
        ) {
            return Err("invalid word boundary for constrained italic");
        }

        // Check closing boundary: if at end of input, validate outer delimiter
        if !check_constrained_closing_at_end(
            end,
            state.input.len(),
            state.outer_constrained_delimiter,
        ) {
            return Err("invalid closing boundary for constrained italic");
        }

        let bm = BlockParsingMetadata {
            substitutions: state.inline_ctx.substitutions,
            ..BlockParsingMetadata::default()
        };
        tracing::debug!(
            offset = state.inline_ctx.offset,
            "Found constrained italic text inline"
        );
        let adjusted_content_start = PositionWithOffset {
            offset: content_start.offset + 1,
            position: content_start.position,
        };
        let saved_delimiter = state.outer_constrained_delimiter;
        state.outer_constrained_delimiter = Some(b'_');
        let result = process_inlines_or_err!(
            process_inlines(
                state,
                &bm,
                adjusted_content_start.offset,
                end - 1,
                state.inline_ctx.offset,
                content
            ),
            "could not process constrained italic text content"
        );
        state.outer_constrained_delimiter = saved_delimiter;
        let content = result?;
        Ok(formatted_span(
            state,
            attrs,
            Formatted::new(
                FormatKind::Italic,
                FormattingForm::Constrained,
                content,
                state.create_block_location(start, end, state.inline_ctx.offset),
            ),
        ))
    })())
}

pub(super) fn read_italic_text_constrained_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    let boundary_pos = reader.pos;
    reader.attempt(|reader| read_inline_attributes(reader, state));
    let open = reader.pos;
    reader.literal("_")?;
    read_constrained_formatting_content(reader, state, '_')?;
    let close = reader.pos;
    reader.literal("_")?;
    read_check_quote_markers(reader, state, (open, 1), (close, 1))?;
    let closing_pos = reader.pos;
    read_constrained_boundary_follow(reader, state, '_')?;
    reader.check({
        let valid_opening = check_constrained_opening_boundary(
            boundary_pos,
            state.input.as_bytes(),
            state.outer_constrained_delimiter,
            b'_',
        );
        let valid_closing = check_constrained_closing_at_end(
            closing_pos,
            state.input.len(),
            state.outer_constrained_delimiter,
        );

        if valid_opening && valid_closing {
            Ok(())
        } else {
            Err("invalid word boundary")
        }
    })
}

pub(super) fn read_italic_text_unconstrained<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let attrs = reader.attempt(|reader| read_inline_attributes(reader, state));
    let start = reader.pos;
    reader.literal("__")?;
    let content_start = reader.pos;
    let content = reader.capture(|reader| {
        reader
            .attempt(|reader| {
                read_empty_quote_content(reader, state)?;
                reader.ahead(|reader| reader.literal("__"))?;
                Some(())
            })
            .or_else(|| {
                reader.skip(1, usize::MAX, |reader| {
                    reader.absent(|reader| reader.literal("__"))?;
                    reader.any()?;
                    Some(())
                })
            })
    })?;
    let close = reader.pos;
    reader.literal("__")?;
    read_check_quote_markers(reader, state, (start, 2), (close, 2))?;
    let end = reader.pos;
    reader.check((|| {
        let bm = BlockParsingMetadata {
            substitutions: state.inline_ctx.substitutions,
            ..BlockParsingMetadata::default()
        };
        tracing::debug!(
            start,
            content_start,
            end,
            offset = state.inline_ctx.offset,
            "Found unconstrained italic text inline"
        );
        let content = process_inlines_or_err!(
            process_inlines(
                state,
                &bm,
                content_start,
                end - 2,
                state.inline_ctx.offset,
                content
            ),
            "could not process unconstrained italic text content"
        )?;
        Ok(formatted_span(
            state,
            attrs,
            Formatted::new(
                FormatKind::Italic,
                FormattingForm::Unconstrained,
                content,
                state.create_block_location(start, end, state.inline_ctx.offset),
            ),
        ))
    })())
}

// Match unconstrained italic without consuming - for use in negative lookaheads.
pub(super) fn read_italic_text_unconstrained_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader.attempt(|reader| read_inline_attributes(reader, state));
    let open = reader.pos;
    reader.literal("__")?;
    reader
        .attempt(|reader| {
            read_empty_quote_content(reader, state)?;
            reader.ahead(|reader| reader.literal("__"))?;
            Some(())
        })
        .or_else(|| {
            reader.skip(1, usize::MAX, |reader| {
                reader.absent(|reader| reader.literal("__"))?;
                reader.any()?;
                Some(())
            })
        })?;
    let close = reader.pos;
    reader.literal("__")?;
    read_check_quote_markers(reader, state, (open, 2), (close, 2))?;
    Some(())
}

pub(super) fn read_monospace_text_unconstrained<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let attrs = reader.attempt(|reader| read_inline_attributes(reader, state));
    let start = reader.pos;
    reader.literal("``")?;
    let content_start = reader.pos;
    let content = reader.capture(|reader| {
        reader
            .attempt(|reader| {
                read_empty_quote_content(reader, state)?;
                reader.ahead(|reader| reader.literal("``"))?;
                Some(())
            })
            .or_else(|| {
                reader.skip(1, usize::MAX, |reader| {
                    reader.absent(|reader| reader.literal("``"))?;
                    reader.any()?;
                    Some(())
                })
            })
    })?;
    let close = reader.pos;
    reader.literal("``")?;
    read_check_quote_markers(reader, state, (start, 2), (close, 2))?;
    let end = reader.pos;
    reader.check((|| {
        let bm = BlockParsingMetadata {
            substitutions: state.inline_ctx.substitutions,
            ..BlockParsingMetadata::default()
        };
        tracing::debug!(
            start,
            content_start,
            end,
            offset = state.inline_ctx.offset,
            "Found unconstrained monospace text inline"
        );
        let content = process_inlines_or_err!(
            process_inlines(
                state,
                &bm,
                content_start,
                end - 2,
                state.inline_ctx.offset,
                content
            ),
            "could not process unconstrained monospace text content"
        )?;
        Ok(formatted_span(
            state,
            attrs,
            Formatted::new(
                FormatKind::Monospace,
                FormattingForm::Unconstrained,
                content,
                state.create_block_location(start, end, state.inline_ctx.offset),
            ),
        ))
    })())
}

// Match unconstrained monospace without consuming - for use in negative lookaheads.
pub(super) fn read_monospace_text_unconstrained_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader.attempt(|reader| read_inline_attributes(reader, state));
    let open = reader.pos;
    reader.literal("``")?;
    reader
        .attempt(|reader| {
            read_empty_quote_content(reader, state)?;
            reader.ahead(|reader| reader.literal("``"))?;
            Some(())
        })
        .or_else(|| {
            reader.skip(1, usize::MAX, |reader| {
                reader.absent(|reader| reader.literal("``"))?;
                reader.any()?;
                Some(())
            })
        })?;
    let close = reader.pos;
    reader.literal("``")?;
    read_check_quote_markers(reader, state, (open, 2), (close, 2))?;
    Some(())
}

// Reserve backticks beside quotes for curved quotation syntax.
fn read_monospace_boundary_follow<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader
        .attempt(|reader| {
            {
                let position = reader.pos;
                reader.check({
                    code_followed_by_attribute(state, position)
                        .then_some(())
                        .ok_or("code followed by an original attribute reference")
                })
            }?;
            reader
                .any()
                .map(|_| ())
                .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
            Some(())
        })
        .or_else(|| {
            reader
                .absent(|reader| reader.character(|c| matches!(c, '"' | '\''), "['\"' | '\\'']"))?;
            read_constrained_boundary_follow(reader, state, '`')?;
            Some(())
        })
}

pub(super) fn read_monospace_text_constrained<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let attrs = reader.attempt(|reader| read_inline_attributes(reader, state));
    let start = reader.pos;
    let content_start = read_position(reader, state);
    reader.literal("`")?;
    let content =
        reader.capture(|reader| read_constrained_formatting_content(reader, state, '`'))?;
    let close = reader.pos;
    reader.literal("`")?;
    read_check_quote_markers(reader, state, (start, 1), (close, 1))?;
    let end = reader.pos;
    reader.ahead(|reader| read_monospace_boundary_follow(reader, state))?;
    reader.check((|| {
        // Check if we're at start of input OR preceded by word boundary character
        let absolute_pos = start + state.inline_ctx.offset;
        if !check_code_opening_boundary(state, absolute_pos) {
            return Err("monospace must be at word boundary");
        }

        // Check closing boundary: if at end of input, validate outer delimiter
        if !check_constrained_closing_at_end(
            end,
            state.input.len(),
            state.outer_constrained_delimiter,
        ) {
            return Err("invalid closing boundary for constrained monospace");
        }

        let bm = BlockParsingMetadata {
            substitutions: state.inline_ctx.substitutions,
            ..BlockParsingMetadata::default()
        };
        tracing::debug!(
            start,
            content_start = content_start.offset,
            end,
            offset = state.inline_ctx.offset,
            "Found constrained monospace text inline"
        );
        let adjusted_content_start = PositionWithOffset {
            offset: content_start.offset + 1,
            position: content_start.position,
        };
        let saved_delimiter = state.outer_constrained_delimiter;
        state.outer_constrained_delimiter = Some(b'`');
        let result = process_inlines_or_err!(
            process_inlines(
                state,
                &bm,
                adjusted_content_start.offset,
                end - 1,
                state.inline_ctx.offset,
                content
            ),
            "could not process constrained monospace text content"
        );
        state.outer_constrained_delimiter = saved_delimiter;
        let content = result?;
        Ok(formatted_span(
            state,
            attrs,
            Formatted::new(
                FormatKind::Monospace,
                FormattingForm::Constrained,
                content,
                state.create_block_location(start, end, state.inline_ctx.offset),
            ),
        ))
    })())
}

pub(super) fn read_monospace_text_constrained_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    let boundary_pos = reader.pos;
    reader.attempt(|reader| read_inline_attributes(reader, state));
    let open = reader.pos;
    reader.literal("`")?;
    read_constrained_formatting_content(reader, state, '`')?;
    let close = reader.pos;
    reader.literal("`")?;
    read_check_quote_markers(reader, state, (open, 1), (close, 1))?;
    let closing_pos = reader.pos;
    read_monospace_boundary_follow(reader, state)?;
    reader.check({
        let valid_opening = check_code_opening_boundary(state, boundary_pos);
        let valid_closing = check_constrained_closing_at_end(
            closing_pos,
            state.input.len(),
            state.outer_constrained_delimiter,
        );

        if valid_opening && valid_closing {
            Ok(())
        } else {
            Err("monospace must be at word boundary")
        }
    })
}

pub(super) fn read_highlight_text_unconstrained<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let attrs = reader.attempt(|reader| read_inline_attributes(reader, state));
    let start = reader.pos;
    reader.literal("##")?;
    let content_start = reader.pos;
    let content = reader.capture(|reader| {
        reader
            .attempt(|reader| {
                read_empty_quote_content(reader, state)?;
                reader.ahead(|reader| reader.literal("##"))?;
                Some(())
            })
            .or_else(|| {
                reader.skip(1, usize::MAX, |reader| {
                    reader.absent(|reader| reader.literal("##"))?;
                    reader.any()?;
                    Some(())
                })
            })
    })?;
    let close = reader.pos;
    reader.literal("##")?;
    read_check_quote_markers(reader, state, (start, 2), (close, 2))?;
    let end = reader.pos;
    reader.check((|| {
        let bm = BlockParsingMetadata {
            substitutions: state.inline_ctx.substitutions,
            ..BlockParsingMetadata::default()
        };
        tracing::debug!(
            start,
            content_start,
            end,
            offset = state.inline_ctx.offset,
            "Found unconstrained highlight text inline"
        );
        let content = process_inlines_or_err!(
            process_inlines(
                state,
                &bm,
                content_start,
                end - 2,
                state.inline_ctx.offset,
                content
            ),
            "could not process unconstrained highlight text content"
        )?;
        Ok(formatted_span(
            state,
            attrs,
            Formatted::new(
                FormatKind::Highlight,
                FormattingForm::Unconstrained,
                content,
                state.create_block_location(start, end, state.inline_ctx.offset),
            ),
        ))
    })())
}

// Match unconstrained highlight without consuming - for use in negative lookaheads.
pub(super) fn read_highlight_text_unconstrained_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader.attempt(|reader| read_inline_attributes(reader, state));
    let open = reader.pos;
    reader.literal("##")?;
    reader
        .attempt(|reader| {
            read_empty_quote_content(reader, state)?;
            reader.ahead(|reader| reader.literal("##"))?;
            Some(())
        })
        .or_else(|| {
            reader.skip(1, usize::MAX, |reader| {
                reader.absent(|reader| reader.literal("##"))?;
                reader.any()?;
                Some(())
            })
        })?;
    let close = reader.pos;
    reader.literal("##")?;
    read_check_quote_markers(reader, state, (open, 2), (close, 2))?;
    Some(())
}

pub(super) fn read_highlight_text_constrained<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let attrs = reader.attempt(|reader| read_inline_attributes(reader, state));
    let start = reader.pos;
    let content_start = read_position(reader, state);
    reader.literal("#")?;
    let content =
        reader.capture(|reader| read_constrained_formatting_content(reader, state, '#'))?;
    let close = reader.pos;
    reader.literal("#")?;
    read_check_quote_markers(reader, state, (start, 1), (close, 1))?;
    let end = reader.pos;
    reader.ahead(|reader| read_constrained_boundary_follow(reader, state, '#'))?;
    reader.check((|| {
        // Check if we're at start of input OR preceded by word boundary character
        let absolute_pos = start + state.inline_ctx.offset;
        if !check_constrained_opening_boundary(
            absolute_pos,
            state.input.as_bytes(),
            state.outer_constrained_delimiter,
            b'#',
        ) {
            tracing::debug!(
                absolute_pos,
                "Invalid word boundary for constrained highlight"
            );
            return Err("invalid word boundary for constrained highlight");
        }

        // Check closing boundary: if at end of input, validate outer delimiter
        if !check_constrained_closing_at_end(
            end,
            state.input.len(),
            state.outer_constrained_delimiter,
        ) {
            return Err("invalid closing boundary for constrained highlight");
        }

        let bm = BlockParsingMetadata {
            substitutions: state.inline_ctx.substitutions,
            ..BlockParsingMetadata::default()
        };
        tracing::debug!(
            start,
            content_start = content_start.offset,
            end,
            offset = state.inline_ctx.offset,
            "Found constrained highlight text inline"
        );
        let adjusted_content_start = PositionWithOffset {
            offset: content_start.offset + 1,
            position: content_start.position,
        };
        let saved_delimiter = state.outer_constrained_delimiter;
        state.outer_constrained_delimiter = Some(b'#');
        let result = process_inlines_or_err!(
            process_inlines(
                state,
                &bm,
                adjusted_content_start.offset,
                end - 1,
                state.inline_ctx.offset,
                content
            ),
            "could not process constrained highlight text content"
        );
        state.outer_constrained_delimiter = saved_delimiter;
        let content = result?;
        Ok(formatted_span(
            state,
            attrs,
            Formatted::new(
                FormatKind::Highlight,
                FormattingForm::Constrained,
                content,
                state.create_block_location(start, end, state.inline_ctx.offset),
            ),
        ))
    })())
}

pub(super) fn read_highlight_text_constrained_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    let boundary_pos = reader.pos;
    reader.attempt(|reader| read_inline_attributes(reader, state));
    let open = reader.pos;
    reader.literal("#")?;
    read_constrained_formatting_content(reader, state, '#')?;
    let close = reader.pos;
    reader.literal("#")?;
    read_check_quote_markers(reader, state, (open, 1), (close, 1))?;
    let closing_pos = reader.pos;
    read_constrained_boundary_follow(reader, state, '#')?;
    reader.check({
        let valid_opening = check_constrained_opening_boundary(
            boundary_pos,
            state.input.as_bytes(),
            state.outer_constrained_delimiter,
            b'#',
        );
        let valid_closing = check_constrained_closing_at_end(
            closing_pos,
            state.input.len(),
            state.outer_constrained_delimiter,
        );

        if valid_opening && valid_closing {
            Ok(())
        } else {
            Err("invalid word boundary")
        }
    })
}

// Parse superscript text (^text^)
pub(super) fn read_superscript_text<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let attrs = reader.attempt(|reader| read_inline_attributes(reader, state));
    let start = reader.pos;
    reader.literal("^")?;
    let content_start = reader.pos;
    let content = reader.capture(|reader| {
        reader
            .attempt(|reader| {
                read_empty_quote_content(reader, state)?;
                reader.ahead(|reader| reader.literal("^"))?;
                Some(())
            })
            .or_else(|| {
                reader.skip(1, usize::MAX, |reader| {
                    reader.character(
                        |c| !matches!(c, '^' | ' ' | '\t' | '\n'),
                        "[^('^' | ' ' | '\\t' | '\\n')]",
                    )
                })
            })
    })?;
    let close = reader.pos;
    reader.literal("^")?;
    read_check_quote_markers(reader, state, (start, 1), (close, 1))?;
    let end = reader.pos;
    reader.check((|| {
        let bm = BlockParsingMetadata {
            substitutions: state.inline_ctx.substitutions,
            ..BlockParsingMetadata::default()
        };
        tracing::debug!(
            start,
            content_start,
            end,
            offset = state.inline_ctx.offset,
            "Found superscript text inline"
        );
        let content = process_inlines_or_err!(
            process_inlines(
                state,
                &bm,
                content_start,
                end - 1,
                state.inline_ctx.offset,
                content
            ),
            "could not process superscript text content"
        )?;
        Ok(formatted_span(
            state,
            attrs,
            Formatted::new(
                FormatKind::Superscript,
                FormattingForm::Unconstrained,
                content,
                state.create_block_location(start, end, state.inline_ctx.offset),
            ),
        ))
    })())
}

// Match superscript text without consuming - for use in negative lookaheads.
pub(super) fn read_superscript_text_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader.attempt(|reader| read_inline_attributes(reader, state));
    let open = reader.pos;
    reader.literal("^")?;
    reader
        .attempt(|reader| {
            read_empty_quote_content(reader, state)?;
            reader.ahead(|reader| reader.literal("^"))?;
            Some(())
        })
        .or_else(|| {
            reader.skip(1, usize::MAX, |reader| {
                reader.character(
                    |c| !matches!(c, '^' | ' ' | '\t' | '\n'),
                    "[^('^' | ' ' | '\\t' | '\\n')]",
                )
            })
        })?;
    let close = reader.pos;
    reader.literal("^")?;
    read_check_quote_markers(reader, state, (open, 1), (close, 1))?;
    Some(())
}

// Parse subscript text (~text~)
pub(super) fn read_subscript_text<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let attrs = reader.attempt(|reader| read_inline_attributes(reader, state));
    let start = reader.pos;
    reader.literal("~")?;
    let content_start = reader.pos;
    let content = reader.capture(|reader| {
        reader
            .attempt(|reader| {
                read_empty_quote_content(reader, state)?;
                reader.ahead(|reader| reader.literal("~"))?;
                Some(())
            })
            .or_else(|| {
                reader.skip(1, usize::MAX, |reader| {
                    reader.character(
                        |c| !matches!(c, '~' | ' ' | '\t' | '\n'),
                        "[^('~' | ' ' | '\\t' | '\\n')]",
                    )
                })
            })
    })?;
    let close = reader.pos;
    reader.literal("~")?;
    read_check_quote_markers(reader, state, (start, 1), (close, 1))?;
    let end = reader.pos;
    reader.check((|| {
        let bm = BlockParsingMetadata {
            substitutions: state.inline_ctx.substitutions,
            ..BlockParsingMetadata::default()
        };
        tracing::debug!(
            start,
            content_start,
            end,
            offset = state.inline_ctx.offset,
            "Found subscript text inline"
        );
        let content = process_inlines_or_err!(
            process_inlines(
                state,
                &bm,
                content_start,
                end - 1,
                state.inline_ctx.offset,
                content
            ),
            "could not process subscript text content"
        )?;
        Ok(formatted_span(
            state,
            attrs,
            Formatted::new(
                FormatKind::Subscript,
                FormattingForm::Unconstrained,
                content,
                state.create_block_location(start, end, state.inline_ctx.offset),
            ),
        ))
    })())
}

// Match subscript text without consuming - for use in negative lookaheads.
pub(super) fn read_subscript_text_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader.attempt(|reader| read_inline_attributes(reader, state));
    let open = reader.pos;
    reader.literal("~")?;
    reader
        .attempt(|reader| {
            read_empty_quote_content(reader, state)?;
            reader.ahead(|reader| reader.literal("~"))?;
            Some(())
        })
        .or_else(|| {
            reader.skip(1, usize::MAX, |reader| {
                reader.character(
                    |c| !matches!(c, '~' | ' ' | '\t' | '\n'),
                    "[^('~' | ' ' | '\\t' | '\\n')]",
                )
            })
        })?;
    let close = reader.pos;
    reader.literal("~")?;
    read_check_quote_markers(reader, state, (open, 1), (close, 1))?;
    Some(())
}

// Parse curved quotation text (`"text"`)
pub(super) fn read_curved_quotation_text<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let attrs = reader.attempt(|reader| read_inline_attributes(reader, state));
    let start = reader.pos;
    reader.literal("\"`")?;
    let content_start = reader.pos;
    let content = reader.capture(|reader| {
        reader
            .attempt(|reader| {
                read_empty_quote_content(reader, state)?;
                reader.ahead(|reader| reader.literal("`\""))?;
                Some(())
            })
            .or_else(|| {
                reader.skip(1, usize::MAX, |reader| {
                    reader.absent(|reader| reader.literal("`\""))?;
                    reader.any()?;
                    Some(())
                })
            })
    })?;
    let close = reader.pos;
    reader.literal("`\"")?;
    read_check_quote_markers(reader, state, (start, 2), (close, 2))?;
    let end = reader.pos;
    reader.check((|| {
        let bm = BlockParsingMetadata {
            substitutions: state.inline_ctx.substitutions,
            ..BlockParsingMetadata::default()
        };
        tracing::debug!(
            start,
            content_start,
            end,
            offset = state.inline_ctx.offset,
            "Found curved quotation text inline"
        );
        let content = process_inlines_or_err!(
            process_inlines(
                state,
                &bm,
                content_start,
                end - 2,
                state.inline_ctx.offset,
                content
            ),
            "could not process curved quotation text content"
        )?;
        Ok(formatted_span(
            state,
            attrs,
            Formatted::new(
                FormatKind::DoubleQuoted,
                FormattingForm::Unconstrained,
                content,
                state.create_block_location(start, end, state.inline_ctx.offset),
            ),
        ))
    })())
}

// Match curved quotation text without consuming - for use in negative lookaheads.
pub(super) fn read_curved_quotation_text_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader.attempt(|reader| read_inline_attributes(reader, state));
    let open = reader.pos;
    reader.literal("\"`")?;
    reader
        .attempt(|reader| {
            read_empty_quote_content(reader, state)?;
            reader.ahead(|reader| reader.literal("`\""))?;
            Some(())
        })
        .or_else(|| {
            reader.skip(1, usize::MAX, |reader| {
                reader.absent(|reader| reader.literal("`\""))?;
                reader.any()?;
                Some(())
            })
        })?;
    let close = reader.pos;
    reader.literal("`\"")?;
    read_check_quote_markers(reader, state, (open, 2), (close, 2))?;
    Some(())
}

// Parse curved apostrophe text (`'text'`)
pub(super) fn read_curved_apostrophe_text<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let attrs = reader.attempt(|reader| read_inline_attributes(reader, state));
    let start = reader.pos;
    reader.literal("'`")?;
    let content_start = reader.pos;
    let content = reader.capture(|reader| {
        reader
            .attempt(|reader| {
                read_empty_quote_content(reader, state)?;
                reader.ahead(|reader| reader.literal("`'"))?;
                Some(())
            })
            .or_else(|| {
                reader.skip(1, usize::MAX, |reader| {
                    reader.absent(|reader| reader.literal("`'"))?;
                    reader.any()?;
                    Some(())
                })
            })
    })?;
    let close = reader.pos;
    reader.literal("`'")?;
    read_check_quote_markers(reader, state, (start, 2), (close, 2))?;
    let end = reader.pos;
    reader.check((|| {
        let bm = BlockParsingMetadata {
            substitutions: state.inline_ctx.substitutions,
            ..BlockParsingMetadata::default()
        };
        tracing::debug!(
            start,
            content_start,
            end,
            offset = state.inline_ctx.offset,
            "Found curved apostrophe text inline"
        );
        let content = process_inlines_or_err!(
            process_inlines(
                state,
                &bm,
                content_start,
                end - 2,
                state.inline_ctx.offset,
                content
            ),
            "could not process curved apostrophe text content"
        )?;
        Ok(formatted_span(
            state,
            attrs,
            Formatted::new(
                FormatKind::SingleQuoted,
                FormattingForm::Unconstrained,
                content,
                state.create_block_location(start, end, state.inline_ctx.offset),
            ),
        ))
    })())
}

// Match curved apostrophe text without consuming - for use in negative lookaheads.
pub(super) fn read_curved_apostrophe_text_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader.attempt(|reader| read_inline_attributes(reader, state));
    let open = reader.pos;
    reader.literal("'`")?;
    reader
        .attempt(|reader| {
            read_empty_quote_content(reader, state)?;
            reader.ahead(|reader| reader.literal("`'"))?;
            Some(())
        })
        .or_else(|| {
            reader.skip(1, usize::MAX, |reader| {
                reader.absent(|reader| reader.literal("`'"))?;
                reader.any()?;
                Some(())
            })
        })?;
    let close = reader.pos;
    reader.literal("`'")?;
    read_check_quote_markers(reader, state, (open, 2), (close, 2))?;
    Some(())
}

// Match standalone curved apostrophe without consuming - for use in negative lookaheads.
pub(super) fn read_standalone_curved_apostrophe_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    let start = reader.pos;
    reader.literal("`'")?;
    read_check_quote_markers(reader, state, (start, 2), (start, 2))?;
    Some(())
}

// Parse standalone curved apostrophe (`')
pub(super) fn read_standalone_curved_apostrophe<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let span_start = reader.pos;
    let start = reader.pos;
    reader.literal("`'")?;
    read_check_quote_markers(reader, state, (start, 2), (start, 2))?;
    let span_end = reader.pos;
    reader.check({
        tracing::debug!(
            start = span_start,
            end = span_end,
            offset = state.inline_ctx.offset,
            "Found standalone curved apostrophe inline"
        );
        Ok(InlineNode::StandaloneCurvedApostrophe(
            StandaloneCurvedApostrophe {
                location: state.create_block_location(
                    span_start,
                    span_end,
                    state.inline_ctx.offset,
                ),
            },
        ))
    })
}
