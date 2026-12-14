use super::{
    AttributeQuote, Button, Cursor, IndexTermSegment, InlineNode, KeyboardShortcut, MenuPath,
    ParserState, Separator,
    escapes::read_escaped_balanced_bracket_content,
    hyperlinks::{
        read_bracket_label_macro_match, read_check_macro_delimiters,
        read_cross_reference_shorthand_match,
    },
    index::read_index_term_match,
    is_implicit_menu, menu_character_separator_enabled, menu_entity_separator_enabled,
    parse_content, parse_keyboard_keys, parse_menu_items,
    urls::{read_check_index_terms, read_check_macros, read_check_ui_macros},
};

pub(super) fn read_ui_separators<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<Vec<Separator>> {
    let separators = reader.collect(0, usize::MAX, |reader| {
        reader
            .attempt(|reader| {
                read_bracket_label_macro_match(reader, state)?;
                Some(None)
            })
            .or_else(|| {
                reader.attempt(|reader| {
                    read_check_macros(reader, state)?;
                    read_cross_reference_shorthand_match(reader)?;
                    Some(None)
                })
            })
            .or_else(|| {
                reader.attempt(|reader| {
                    read_check_macros(reader, state)?;
                    read_check_index_terms(reader, state)?;
                    read_index_term_match(reader, state)?;
                    Some(None)
                })
            })
            .or_else(|| {
                reader.attempt(|reader| {
                    reader.literal("[")?;
                    read_escaped_balanced_bracket_content(reader)?;
                    reader.literal("]")?;
                    Some(None)
                })
            })
            .or_else(|| {
                reader.attempt(|reader| {
                    reader.literal("\\")?;
                    reader.character(|c| matches!(c, '[' | ']'), "['[' | ']']")?;
                    Some(None)
                })
            })
            .or_else(|| {
                reader.attempt(|reader| {
                    let start = reader.pos;
                    let character = reader
                        .attempt(|reader| {
                            reader.literal("&gt;")?;
                            Some(menu_entity_separator_enabled(state).then_some('>'))
                        })
                        .or_else(|| {
                            reader.attempt(|reader| {
                                reader.literal(">")?;
                                Some(menu_character_separator_enabled(state).then_some('>'))
                            })
                        })
                        .or_else(|| {
                            reader.attempt(|reader| {
                                reader.literal("+")?;
                                Some(Some('+'))
                            })
                        })
                        .or_else(|| {
                            reader.literal(",")?;
                            Some(Some(','))
                        })?;
                    let end = reader.pos;
                    Some(character.map(|character| Separator {
                        range: start..end,
                        character,
                    }))
                })
            })
            .or_else(|| {
                reader.any()?;
                Some(None)
            })
    })?;
    Some(separators.into_iter().flatten().collect())
}

pub(super) fn read_inline_menu<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let span_start = reader.pos;
    read_check_ui_macros(reader, state)?;
    reader.literal("menu:")?;
    let target =
        reader.capture(|reader| reader.until(1, "[^'[']", |bytes| memchr::memchr(b'[', bytes)))?;
    reader.literal("[")?;
    let start = reader.pos;
    let items = read_escaped_balanced_bracket_content(reader)?;
    reader.literal("]")?;
    let span_end = reader.pos;
    reader.check((|| {
        let target = parse_content(state, target, span_start + 5, AttributeQuote::Unquoted)
            .map_err(|_| "invalid menu target")?;
        let items = parse_menu_items(state, items, start).map_err(|_| "invalid menu items")?;
        Ok(InlineNode::MenuPath(Box::new(MenuPath {
            target,
            items,
            location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
        })))
    })())
}

// Match inline menu without consuming.
pub(super) fn read_inline_menu_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    read_check_ui_macros(reader, state)?;
    reader.literal("menu:")?;
    reader.until(1, "[^'[']", |bytes| memchr::memchr(b'[', bytes))?;
    reader.literal("[")?;
    read_escaped_balanced_bracket_content(reader)?;
    reader.literal("]")?;
    Some(())
}

pub(super) fn read_inline_implicit_menu<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let span_start = reader.pos;
    let content = read_implicit_menu_source(reader, state)?;
    let span_end = reader.pos;
    reader.check((|| {
        let mut labels = parse_menu_items(state, content.text, content.start)
            .map_err(|_| "invalid implicit menu labels")?
            .into_iter();
        let target = labels.next().ok_or("missing implicit menu target")?;
        Ok(InlineNode::MenuPath(Box::new(MenuPath {
            target,
            items: labels.collect(),
            location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
        })))
    })())
}

pub(super) fn read_inline_implicit_menu_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    read_implicit_menu_source(reader, state)?;
    Some(())
}

fn read_implicit_menu_source<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<IndexTermSegment<'input>> {
    read_check_ui_macros(reader, state)?;
    let open = reader.pos;
    reader.literal("\"")?;
    let start = reader.pos;
    let content = reader.capture(|reader| {
        reader.skip(0, usize::MAX, |reader| {
            reader.absent(|reader| reader.character(|c| matches!(c, '"'), "['\"']"))?;
            reader
                .attempt(|reader| read_bracket_label_macro_match(reader, state))
                .or_else(|| reader.any().map(|_| ()))?;
            Some(())
        })
    })?;
    let close = reader.pos;
    reader.literal("\"")?;
    read_check_macro_delimiters(reader, state, open, close)?;
    reader.check({
        is_implicit_menu(state, content, start)
            .then_some(IndexTermSegment {
                text: content,
                start,
            })
            .ok_or("not an implicit menu")
    })
}

pub(super) fn read_inline_button<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let span_start = reader.pos;
    read_check_ui_macros(reader, state)?;
    reader.literal("btn:[")?;
    let start = reader.pos;
    let label = reader.capture(|reader| read_escaped_balanced_bracket_content(reader))?;
    reader.literal("]")?;
    let span_end = reader.pos;
    reader.check((|| {
        let start = start + label.len() - label.trim_start().len();
        let label = label.trim();
        let label = parse_content(
            state,
            label,
            start,
            crate::grammar::attributes::AttributeQuote::Unquoted,
        )
        .map_err(|_| "invalid button label")?;
        Ok(InlineNode::Button(Button {
            label,
            location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
        }))
    })())
}

// Match inline button without consuming - for use in negative lookaheads.
pub(super) fn read_inline_button_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    read_check_ui_macros(reader, state)?;
    reader.literal("btn:[")?;
    read_escaped_balanced_bracket_content(reader)?;
    reader.literal("]")?;
    Some(())
}

pub(super) fn read_inline_keyboard<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let span_start = reader.pos;
    read_check_ui_macros(reader, state)?;
    reader.literal("kbd:[")?;
    let start = reader.pos;
    let source = read_escaped_balanced_bracket_content(reader)?;
    reader.literal("]")?;
    let span_end = reader.pos;
    reader.check((|| {
        let keys =
            parse_keyboard_keys(state, source, start).map_err(|_| "invalid keyboard labels")?;
        Ok(InlineNode::KeyboardShortcut(KeyboardShortcut {
            keys,
            location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
        }))
    })())
}

// Match inline keyboard without consuming.
pub(super) fn read_inline_keyboard_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    read_check_ui_macros(reader, state)?;
    reader.literal("kbd:[")?;
    read_escaped_balanced_bracket_content(reader)?;
    reader.literal("]")?;
    Some(())
}
