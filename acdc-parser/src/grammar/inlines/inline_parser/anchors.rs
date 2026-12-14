use super::{
    Anchor, Cursor, InlineNode, ParserState, Plain, is_valid_bibliography_id, macro_token_allowed,
    tokens::{
        read_comma, read_double_close_square_bracket, read_double_open_square_bracket, read_eol,
    },
};

fn read_warn_anchor_id_with_whitespace<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    let id = reader.rest().split(['\'', ',', ']', '.', '#']).next()?;
    if id.chars().any(char::is_whitespace) {
        let span_start = reader.pos;
        let span_end = span_start + id.len();
        let location = state.create_block_location(span_start, span_end, state.inline_ctx.offset);
        state.add_generic_warning_at(
            format!("anchor id '{id}' contains whitespace which is not allowed, treating as literal text"),
            location,
        );
    }
    // Leave the invalid anchor for the literal text reader.
    None
}

// Consume only one escape and only for complete syntax. Invalid or disabled
// anchor macros must retain their backslash instead of using the generic escape.
pub(super) fn read_escaped_anchor_macro<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let span_start = reader.pos;
    reader.literal("\\")?;
    let content = reader.capture(|reader| read_anchor_macro_pattern(reader, state))?;
    let span_end = reader.pos;
    Some({
        InlineNode::Plain(Plain {
            content: content.into(),
            location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
            escaped: false,
        })
    })
}

fn read_anchor_macro<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let span_start = reader.pos;
    let parts = read_anchor_macro_pattern(reader, state)?;
    let span_end = reader.pos;
    reader.check((|| {
        let (id, text, start) = parts;
        let mut anchor = Anchor::new(
            id,
            state.create_block_location(span_start, span_end, state.inline_ctx.offset),
        );
        if !text.is_empty() {
            let source = crate::grammar::reference_text::capture_macro(
                state,
                text,
                start + state.inline_ctx.offset,
            );
            anchor.xreflabel = Some(
                crate::grammar::reference_text::resolve(state, source)
                    .map_err(|_| "reference label")?,
            );
            anchor.reftext_source = Some(source);
        }
        Ok(InlineNode::Anchor(Box::new(anchor)))
    })())
}

// Share recognition with lookaheads so plain text and xref labels stop at
// exactly the syntax that creates an anchor. Labels are text, not attributes.
pub(super) fn read_anchor_macro_pattern<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<(&'input str, &'input str, usize)> {
    let start = reader.pos;
    reader.literal("anchor:")?;
    let id = read_anchor_macro_id(reader)?;
    reader.literal("[")?;
    let open_end = reader.pos;
    read_check_anchor_macro_token(reader, state, start, open_end - start)?;
    let text_start = reader.pos;
    let text = reader.capture(|reader| {
        reader.skip(0, usize::MAX, |reader| {
            reader.literal("\\]").or_else(|| {
                reader.absent(|reader| read_anchor_macro_close(reader, state))?;
                reader.absent(|reader| read_eol(reader))?;
                reader.any()?;
                Some(())
            })
        })
    })?;
    read_anchor_macro_close(reader, state)?;
    Some((id, text, text_start))
}

// Keep combining marks and other non-ASCII ID characters without category
// tables. This is broader than Asciidoctor's word class; ASCII syntax,
// whitespace, controls, and the first character remain constrained.
fn read_anchor_macro_id<'input>(reader: &mut Cursor<'input>) -> Option<&'input str> {
    reader.capture(|reader| {
        read_anchor_id_start_char(reader)?;
        reader.skip(0, usize::MAX, |reader| {
            reader
                .character(
                    |c| matches!(c,'a'..='z' | 'A'..='Z' | '0'..='9' | '_' | '-' | ':' | '.'),
                    "['a'..='z' | 'A'..='Z' | '0'..='9' | '_' | '-' | ':' | '.']",
                )
                .map(|_| ())
                .or_else(|| read_non_ascii_id_char(reader))
        })?;
        Some(())
    })
}

pub(super) fn read_anchor_id_start_char(reader: &mut Cursor<'_>) -> Option<()> {
    reader
        .character(|c| matches!(c, '_' | ':'), "['_' | ':']")
        .map(|_| ())
        .or_else(|| {
            let c = reader.any()?;
            reader.check(c.is_alphabetic().then_some(()).ok_or("anchor ID start"))
        })
}

pub(super) fn read_non_ascii_id_char(reader: &mut Cursor<'_>) -> Option<()> {
    let c = reader.character(
        |c| matches!(c, '\u{80}'..='\u{10FFFF}'),
        "['\\u{80}'..='\\u{10FFFF}']",
    )?;
    reader.check({
        (!c.is_whitespace() && !c.is_control())
            .then_some(())
            .ok_or("anchor ID character")
    })
}

fn read_check_anchor_macro_token<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    start: usize,
    len: usize,
) -> Option<()> {
    reader.check(
        macro_token_allowed(state, start, len)
            .then_some(())
            .ok_or("anchor syntax introduced after macros"),
    )
}

fn read_anchor_macro_close<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    let start = reader.pos;
    reader.literal("]")?;
    read_check_anchor_macro_token(reader, state, start, 1)?;
    Some(())
}

pub(super) fn read_inline_anchor<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    reader
        .attempt(|reader| read_anchor_macro(reader, state))
        .or_else(|| {
            let span_start = reader.pos;
            let start = reader.pos;
            read_double_open_square_bracket(reader)?;
            // Whitespace is excluded - IDs must not contain spaces
            reader.attempt(|reader| read_warn_anchor_id_with_whitespace(reader, state));
            let id = reader.capture(|reader| {
                reader.skip(1, usize::MAX, |reader| {
                    reader.character(
                        |c| !matches!(c, '\'' | ',' | ']' | '[' | ' ' | '\t' | '\n' | '\r'),
                        "[^'\\'' | ',' | ']' | '[' | ' ' | '\\t' | '\\n' | '\\r']",
                    )
                })
            })?;
            let reftext = reader
                .attempt(|reader| {
                    read_comma(reader)?;
                    let text_start = reader.pos;
                    let reftext = read_anchor_reftext(reader, state, start)?;
                    Some(Some((text_start, reftext)))
                })
                .or(Some(None))?;
            read_double_close_square_bracket(reader)?;
            let span_end = reader.pos;
            reader.check((|| {
                let substituted_id =
                    state.intern_cow(state.document_attributes.substitute_attributes(id));
                let source = reftext.map(|(start, text)| {
                    crate::grammar::reference_text::capture_inline(
                        state,
                        text,
                        start + state.inline_ctx.offset,
                        true,
                    )
                });
                let xreflabel = source
                    .map(|id| crate::grammar::reference_text::resolve(state, id))
                    .transpose()
                    .map_err(|_| "reference label")?;
                Ok(InlineNode::Anchor(Box::new(Anchor {
                    id: substituted_id.into(),
                    xreflabel,
                    location: state.create_block_location(
                        span_start,
                        span_end,
                        state.inline_ctx.offset,
                    ),
                    reftext_source: source,
                    ..Anchor::default()
                })))
            })())
        })
}

pub(super) fn read_inline_anchor_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader
        .attempt(|reader| {
            read_anchor_macro_pattern(reader, state)?;
            Some(())
        })
        .or_else(|| {
            let start = reader.pos;
            read_double_open_square_bracket(reader)?;
            reader.skip(1, usize::MAX, |reader| {
                reader.character(
                    |c| !matches!(c, '\'' | ',' | ']' | '[' | ' ' | '\t' | '\n' | '\r'),
                    "[^'\\'' | ',' | ']' | '[' | ' ' | '\\t' | '\\n' | '\\r']",
                )
            })?;
            reader.attempt(|reader| {
                read_comma(reader)?;
                read_anchor_reftext(reader, state, start)?;
                Some(())
            });
            read_double_close_square_bracket(reader)?;
            Some(())
        })
}

fn read_bibliography_anchor_start<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    start: usize,
) -> Option<()> {
    reader.check({
        start
            .checked_sub(1)
            .and_then(|offset| state.input.get(offset..start))
            .filter(|previous| *previous == "[")
            .map(|_| ())
            .ok_or("not a bibliography anchor")
    })
}

fn read_anchor_reftext<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    start: usize,
) -> Option<&'input str> {
    reader
        .attempt(|reader| {
            read_bibliography_anchor_start(reader, state, start)?;
            reader.capture(|reader| {
                reader.skip(0, usize::MAX, |reader| {
                    reader.absent(|reader| {
                        reader.literal("]]]")?;
                        reader.absent(|reader| reader.literal("]"))?;
                        Some(())
                    })?;
                    reader.character(|c| !matches!(c, '\n' | '\r'), "[^'\\n' | '\\r']")?;
                    Some(())
                })
            })
        })
        .or_else(|| {
            reader.absent(|reader| read_bibliography_anchor_start(reader, state, start))?;
            reader.capture(|reader| {
                reader.skip(1, usize::MAX, |reader| {
                    reader.absent(|reader| reader.literal("]]"))?;
                    reader.any()?;
                    Some(())
                })
            })
        })
}

pub(super) fn read_invalid_bibliography_anchor<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let span_start = reader.pos;
    let syntax = reader.capture(|reader| {
        reader.literal("[[[")?;
        reader.until(0, "[^']' | '\\n']", |bytes| {
            memchr::memchr2(b']', b'\n', bytes)
        })?;
        reader.literal("]]]")?;
        Some(())
    })?;
    let span_end = reader.pos;
    reader.check({
        let body = &syntax[3..syntax.len() - 3];
        let id = body.split_once(',').map_or(body, |(id, _)| id);
        if is_valid_bibliography_id(id) {
            Err("valid bibliography anchor")
        } else {
            Ok(InlineNode::Plain(Plain {
                content: syntax.into(),
                location: state.create_block_location(
                    span_start,
                    span_end,
                    state.inline_ctx.offset,
                ),
                escaped: false,
            }))
        }
    })
}
