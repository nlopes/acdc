use super::{
    Cursor, InlineAttributes, InlineNode, ParserState, Plain, Shorthand,
    anchors::{read_anchor_macro_pattern, read_inline_anchor_match},
    autolink_start,
    breaks::{read_hard_wrap_match, read_inline_line_break_match, read_line_break_eol},
    escapes::{
        read_escaped_label_character_match, read_escaped_syntax_match, read_footnote_match,
        read_index_label_bracket_match,
    },
    formatting::{
        read_bold_text_constrained_match, read_bold_text_unconstrained_match,
        read_curved_apostrophe_text_match, read_curved_quotation_text_match,
        read_highlight_text_constrained_match, read_highlight_text_unconstrained_match,
        read_italic_text_constrained_match, read_italic_text_unconstrained_match,
        read_monospace_text_constrained_match, read_monospace_text_unconstrained_match,
        read_standalone_curved_apostrophe_match, read_subscript_text_match,
        read_superscript_text_match,
    },
    hyperlinks::{
        read_cross_reference_macro_match, read_cross_reference_shorthand_match,
        read_inline_icon_match, read_inline_image_match, read_inline_stem_match,
        read_link_macro_match, read_literal_link_target_match,
    },
    index::read_index_term_match,
    passthroughs::read_inline_pass_match,
    plain_text_end, plain_text_start, read_attributed_passthrough_match,
    read_escaped_passthrough_attributes_match, read_profiled_attribute_match,
    tokens::{
        read_close_square_bracket, read_inline_id, read_open_square_bracket, read_paragraph_break,
        read_whitespace,
    },
    ui_macros::{
        read_inline_button_match, read_inline_implicit_menu_match, read_inline_keyboard_match,
        read_inline_menu_match,
    },
    urls::{
        read_check_autolinks, read_check_hardbreaks, read_check_index_terms, read_check_macros,
        read_check_post_replacements, read_check_quotes, read_inline_autolink_match,
        read_mailto_macro_match, read_url_macro_match,
    },
};

pub(super) fn read_autolink_ahead<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader.scan(|_input, start| {
        if autolink_start(state, start) {
            Some((start, ()))
        } else {
            None
        }
    })
}

pub(super) fn read_ordinary_text_start<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader.scan(|_input, start| {
        if plain_text_start(state, start) {
            Some((start, ()))
        } else {
            None
        }
    })
}

fn read_ordinary_text<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader.scan(|_input, start| {
        let end = plain_text_end(state, start);
        if end > start { Some((end, ())) } else { None }
    })
}

pub(super) fn read_plain_text<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    text_run(reader, state, false)
}

pub(super) fn text_run<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    quotes_only: bool,
) -> Option<InlineNode<'input>> {
    let start = reader.pos;
    let content = reader.capture(|reader| {
        while let Some(&first) = reader.rest().as_bytes().first() {
            if first == b'\\'
                && let Some(&mark @ (b'^' | b'~')) = reader.rest().as_bytes().get(1)
            {
                let mut tail = reader.rest().bytes().skip(2);
                let width = tail
                    .clone()
                    .take_while(|&b| b != mark && !matches!(b, b' ' | b'\t' | b'\n'))
                    .count();
                if width == 0 || tail.nth(width) != Some(mark) {
                    reader.pos += 2;
                    continue;
                }
            }
            if quotes_only {
                if reader
                    .ahead(|reader| match first {
                        0xef => read_profiled_attribute_match(reader, state).map(|_| ()),
                        b'\n' => read_paragraph_break(reader, state),
                        b'\\' => read_escaped_syntax_match(reader, state),
                        _ => read_quote_boundary(reader, state),
                    })
                    .is_some()
                {
                    break;
                }
                reader.any()?;
                continue;
            }
            if matches!(
                first,
                b'\t'
                    | b','
                    | b';'
                    | b'.'
                    | b'?'
                    | b'!'
                    | b':'
                    | b'/'
                    | b'>'
                    | b')'
                    | b']'
                    | b'}'
                    | b'|'
                    | b'@'
                    | b'&'
                    | b'='
                    | b'{'
                    | b'-'
            ) {
                reader.pos += 1;
                continue;
            }
            if !first.is_ascii()
                && let Some(ch @ ('\u{00A0}'..='\u{FFFC}' | '\u{FFFE}'..='\u{10FFFF}')) =
                    reader.rest().chars().next()
            {
                reader.pos += ch.len_utf8();
                continue;
            }
            if read_ordinary_text(reader, state).is_some() {
                continue;
            }
            if read_text_boundary(reader, state).is_some() {
                break;
            }
            reader.any()?;
        }
        (reader.pos > start).then_some(())
    })?;
    Some(InlineNode::Plain(Plain {
        content: content.into(),
        location: state.create_block_location(start, reader.pos, state.inline_ctx.offset),
        escaped: false,
    }))
}

// The next byte may introduce markup. Probe without consuming it.
fn read_text_boundary<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    let first = *reader.rest().as_bytes().first()?;
    reader.ahead(|reader| {
        let special = match first {
            b'\n' => reader
                .attempt(|reader| {
                    read_check_post_replacements(reader, state)?;
                    read_paragraph_break(reader, state)
                })
                .or_else(|| {
                    read_check_hardbreaks(reader, state)?;
                    read_line_break_eol(reader, state)
                }),
            0xef => reader
                .attempt(|reader| read_profiled_attribute_match(reader, state))
                .map(|_| ()),
            b'\\' => read_escape_boundary(reader, state),
            b'[' => reader.attempt(|reader| read_attributed_passthrough_match(reader, state)),
            b' ' => reader.attempt(|reader| {
                read_check_post_replacements(reader, state)?;
                reader
                    .attempt(read_hard_wrap_match)
                    .or_else(|| read_inline_line_break_match(reader, state))
            }),
            _ => None,
        };
        if special.is_some() {
            return special;
        }
        if matches!(
            first,
            b'"' | b'['
                | b'('
                | b'<'
                | b'a'
                | b'b'
                | b'f'
                | b'h'
                | b'i'
                | b'k'
                | b'l'
                | b'm'
                | b'p'
                | b's'
                | b'x'
        ) && reader
            .attempt(|reader| read_macro_boundary(reader, state))
            .is_some()
        {
            return Some(());
        }
        if autolink_start(state, reader.pos)
            && reader
                .attempt(|reader| {
                    read_check_macros(reader, state)?;
                    read_check_autolinks(reader, state)?;
                    read_inline_autolink_match(reader, state, false)
                })
                .is_some()
        {
            return Some(());
        }
        read_quote_boundary(reader, state)
    })
}

fn read_escape_boundary<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader
        .attempt(|reader| read_escaped_passthrough_attributes_match(reader, state))
        .or_else(|| {
            reader.attempt(|reader| {
                read_check_macros(reader, state)?;
                reader.literal("\\")?;
                read_anchor_macro_pattern(reader, state).map(|_| ())
            })
        })
        .or_else(|| reader.attempt(|reader| read_index_label_bracket_match(reader, state)))
        .or_else(|| reader.attempt(|reader| read_escaped_label_character_match(reader, state)))
        .or_else(|| reader.attempt(|reader| read_escaped_syntax_match(reader, state)))
}

fn read_macro_boundary<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    read_check_macros(reader, state)?;
    match *reader.rest().as_bytes().first()? {
        b'[' => reader.attempt(|reader| read_inline_anchor_match(reader, state)),
        b'a' => reader
            .attempt(|reader| read_inline_anchor_match(reader, state))
            .or_else(|| reader.attempt(read_inline_stem_match)),
        b'(' => reader.attempt(|reader| {
            read_check_index_terms(reader, state)?;
            read_index_term_match(reader, state)
        }),
        b'i' => reader
            .attempt(|reader| {
                read_check_index_terms(reader, state)?;
                read_index_term_match(reader, state)
            })
            .or_else(|| reader.attempt(|reader| read_inline_image_match(reader, state)))
            .or_else(|| reader.attempt(|reader| read_inline_icon_match(reader, state)))
            .or_else(|| reader.attempt(|reader| read_url_macro_match(reader, state, false))),
        b'<' => reader.attempt(read_cross_reference_shorthand_match),
        b'x' => reader.attempt(|reader| read_cross_reference_macro_match(reader, state)),
        b'f' => reader
            .attempt(read_footnote_match)
            .map(|_| ())
            .or_else(|| reader.attempt(|reader| read_url_macro_match(reader, state, false))),
        b's' => reader.attempt(read_inline_stem_match),
        b'l' => reader
            .attempt(read_inline_stem_match)
            .or_else(|| reader.attempt(|reader| read_link_macro_match(reader, state)))
            .or_else(|| reader.attempt(|reader| read_literal_link_target_match(reader, state))),
        b'k' => reader.attempt(|reader| read_inline_keyboard_match(reader, state)),
        b'b' => reader.attempt(|reader| read_inline_button_match(reader, state)),
        b'm' => reader
            .attempt(|reader| read_inline_menu_match(reader, state))
            .or_else(|| reader.attempt(read_mailto_macro_match)),
        b'"' => reader.attempt(|reader| read_inline_implicit_menu_match(reader, state)),
        b'h' => reader.attempt(|reader| read_url_macro_match(reader, state, false)),
        b'p' => reader.attempt(|reader| read_inline_pass_match(reader, state)),
        _ => None,
    }
}

fn read_quote_boundary<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    if !matches!(
        reader.rest().as_bytes().first(),
        Some(b'*' | b'_' | b'\x60' | b'#' | b'^' | b'~' | b'"' | b'\'' | b'[')
    ) {
        return None;
    }
    read_check_quotes(reader, state)?;
    reader
        .attempt(|reader| read_bold_text_unconstrained_match(reader, state))
        .or_else(|| reader.attempt(|reader| read_bold_text_constrained_match(reader, state)))
        .or_else(|| reader.attempt(|reader| read_italic_text_unconstrained_match(reader, state)))
        .or_else(|| reader.attempt(|reader| read_italic_text_constrained_match(reader, state)))
        .or_else(|| reader.attempt(|reader| read_monospace_text_unconstrained_match(reader, state)))
        .or_else(|| reader.attempt(|reader| read_monospace_text_constrained_match(reader, state)))
        .or_else(|| reader.attempt(|reader| read_highlight_text_unconstrained_match(reader, state)))
        .or_else(|| reader.attempt(|reader| read_highlight_text_constrained_match(reader, state)))
        .or_else(|| reader.attempt(|reader| read_superscript_text_match(reader, state)))
        .or_else(|| reader.attempt(|reader| read_subscript_text_match(reader, state)))
        .or_else(|| reader.attempt(|reader| read_curved_quotation_text_match(reader, state)))
        .or_else(|| reader.attempt(|reader| read_curved_apostrophe_text_match(reader, state)))
        .or_else(|| reader.attempt(|reader| read_standalone_curved_apostrophe_match(reader, state)))
}

pub(super) fn read_inline_attributes<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineAttributes<'input>> {
    reader
        .attempt(|reader| {
            read_open_square_bracket(reader)?;
            let role = read_bare_inline_role(reader)?;
            reader.until(0, "[^']']", |bytes| memchr::memchr(b']', bytes))?;
            read_close_square_bracket(reader)?;
            Some((vec![role], None))
        })
        .or_else(|| {
            read_open_square_bracket(reader)?;
            reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
            let shorthands =
                reader.collect(1, usize::MAX, |reader| read_inline_shorthand(reader, state))?;
            reader.until(0, "[^']']", |bytes| memchr::memchr(b']', bytes))?;
            read_close_square_bracket(reader)?;
            Some({
                let mut roles: Vec<&'input str> = Vec::new();
                let mut id = None;

                for s in shorthands {
                    match s {
                        Shorthand::Role(r) => roles.push(state.intern_cow(r)),
                        Shorthand::Id(i) => {
                            // If multiple IDs are specified, last one wins
                            id = Some(i);
                        }
                    }
                }

                (roles, id)
            })
        })
}

// Parse inline .role and #id shorthand, preserving % as literal text.
fn read_inline_shorthand<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<Shorthand<'input>> {
    reader
        .attempt(|reader| {
            reader.literal("#")?;
            let start = reader.pos;
            let id = read_inline_id(reader)?;
            let end = reader.pos;
            Some(Shorthand::Id(crate::ElementId::new(
                id,
                state.create_block_location(start, end, state.inline_ctx.offset),
            )))
        })
        .or_else(|| {
            reader.literal(".")?;
            let role = read_inline_role(reader)?;
            Some(Shorthand::Role(role.into()))
        })
}

// Bare roles are positional text, not CSS identifiers. Preserve Unicode,
// spaces and punctuation instead of silently discarding an unmatched tail.
fn read_bare_inline_role<'input>(reader: &mut Cursor<'input>) -> Option<&'input str> {
    let role = reader.capture(|reader| {
        reader.until(1, "[^(',' | ']')]", |bytes| {
            memchr::memchr2(b',', b']', bytes)
        })
    })?;
    reader.check({
        let role = role.trim();
        (!role.is_empty() && !role.starts_with(['.', '#']))
            .then_some(role)
            .ok_or("bare inline role")
    })
}

// Role pattern for inline contexts - allows % as literal character
fn read_inline_role<'input>(reader: &mut Cursor<'input>) -> Option<&'input str> {
    reader.capture(|reader| {
        reader.skip(1, usize::MAX, |reader| {
            reader.character(
                |c| !matches!(c, ',' | ']' | '#' | '.'),
                "[^(',' | ']' | '#' | '.')]",
            )
        })
    })
}
