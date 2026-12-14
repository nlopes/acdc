use super::{
    Anchor, BlockAttributeMode, BlockParsingMetadata, Cursor, ParsedAttributeList, ParserState,
    RawAttributeList, Rc, block_attribute_list_allowed,
    list_markers::read_block_attribute_start,
    parse_block_attribute_list, resolve_block_anchor_reftext,
    tokens::{
        read_comma, read_double_close_square_bracket, read_double_open_square_bracket, read_eol,
        read_last_close_square_bracket, read_whitespace,
    },
};

// Lookahead rule that warns about anchor ID-like patterns containing whitespace.
//
// This uses negative lookahead and emits a warning if it detects whitespace. It
// does not consume the input.
fn read_warn_anchor_id_with_whitespace<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
) -> Option<()> {
    let id = reader.rest().split(['\'', ',', ']', '.', '#']).next()?;
    if id.chars().any(char::is_whitespace) {
        let span_start = reader.pos;
        let span_end = span_start + id.len();
        let location = state.create_location(span_start + offset, span_end + offset);
        state.add_generic_warning_at(
            format!("anchor id '{id}' contains whitespace which is not allowed, treating as literal text"),
            location,
        );
    }
    // Leave the invalid anchor for the literal text reader.
    None
}

pub(super) fn read_anchor<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
) -> Option<Anchor<'input>> {
    let span_start = reader.pos;
    let result = reader
        .attempt(|reader| {
            // Double-bracket [[id]] syntax - allows dots in ID since no role shorthand
            // possible.
            //
            // Whitespace is excluded per AsciiDoc documentation at
            // https://docs.asciidoctor.org/asciidoc/latest/attributes/id/#valid-id-characters
            read_double_open_square_bracket(reader)?;
            reader.attempt(|reader| read_warn_anchor_id_with_whitespace(reader, state, offset));
            let id = reader.capture(|reader| {
                reader.skip(1, usize::MAX, |reader| {
                    reader.character(
                        |c| !matches!(c, '\'' | ',' | ']' | '[' | ' ' | '\t' | '\n' | '\r'),
                        "[^'\\'' | ',' | ']' | '[' | ' ' | '\\t' | '\\n' | '\\r']",
                    )
                })
            })?;
            read_comma(reader)?;
            let reftext = read_block_anchor_reftext(reader, state, offset)?;
            Some((id, Some(reftext)))
        })
        .or_else(|| {
            reader.attempt(|reader| {
                read_double_open_square_bracket(reader)?;
                reader.attempt(|reader| read_warn_anchor_id_with_whitespace(reader, state, offset));
                let id = reader.capture(|reader| {
                    reader.skip(1, usize::MAX, |reader| {
                        reader.character(
                            |c| !matches!(c, '\'' | ',' | ']' | '[' | ' ' | '\t' | '\n' | '\r'),
                            "[^'\\'' | ',' | ']' | '[' | ' ' | '\\t' | '\\n' | '\\r']",
                        )
                    })
                })?;
                read_double_close_square_bracket(reader)?;
                Some((id, None))
            })
        })
        .or_else(|| {
            // Single-bracket [#id] shorthand - exclude '.', '%' as they start role/option
            // shorthands.
            //
            // Only the bare `[#id]` form is an anchor here; `[#id,...]` is NOT — the
            // comma introduces further block attributes (e.g. `[#id,discrete]`), so it
            // must fall through to the attribute-line parser where `#id` becomes the id
            // and the rest are positional/named attributes. Unlike `[[id,reftext]]`, a
            // single-bracket comma does not set a reftext (matching asciidoctor).
            //
            // Whitespace is excluded per AsciiDoc documentation at
            // https://docs.asciidoctor.org/asciidoc/latest/attributes/id/#valid-id-characters
            read_open_square_bracket(reader)?;
            reader.literal("#")?;
            reader.attempt(|reader| read_warn_anchor_id_with_whitespace(reader, state, offset));
            let id = reader.capture(|reader| {
                reader.skip(1, usize::MAX, |reader| {
                    reader.character(
                        |c| !matches!(c, '\'' | ',' | ']' | '.' | '%' | ' ' | '\t' | '\n' | '\r'),
                        "[^'\\'' | ',' | ']' | '.' | '%' | ' ' | '\\t' | '\\n' | '\\r']",
                    )
                })
            })?;
            read_close_square_bracket(reader)?;
            Some((id, None))
        })?;
    let end = reader.pos;
    read_eol(reader)?;
    Some({
        let (id, reftext) = result;
        let substituted_id = state.intern_cow(state.document_attributes.substitute_attributes(id));
        // `end` is captured before the trailing eol() so the anchor's
        // location doesn't include the newline.
        Anchor {
            id: substituted_id.into(),
            location: state.create_location(span_start + offset, end + offset),
            reftext_source: reftext,
            ..Anchor::default()
        }
    })
}

fn read_block_anchor_reftext<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
) -> Option<usize> {
    let start = reader.pos;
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
            .map(|(value, source_map)| {
                let source_end = start + offset + text.len() - 2;
                let text = state.intern_cow(value);
                crate::grammar::reference_text::capture_block(
                    state,
                    crate::grammar::attributes::ResolvedContentAttribute {
                        text,
                        quote: crate::grammar::attributes::AttributeQuote::Unquoted,
                        source_map: source_map.with_origin(
                            crate::grammar::inline_preprocessor::SourceMap::default(),
                            start + offset,
                        ),
                        source_range: start + offset..source_end,
                        attributes: Rc::clone(&state.document_attributes),
                    },
                )
            })
            .ok_or("block anchor reference text")
    })
}

pub(super) fn read_attributes_line<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<ParsedAttributeList<'input>> {
    read_attributes_line_at(reader, state, 0)
}

pub(super) fn read_attributes_line_at<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
) -> Option<ParsedAttributeList<'input>> {
    reader.absent(|reader| read_empty_list_separator(reader))?;
    let attributes = read_attributes_at(reader, state, offset)?;
    read_eol(reader)?;
    Some(attributes)
}

pub(super) fn read_raw_attributes_line<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<RawAttributeList<'input>> {
    reader.absent(|reader| read_empty_list_separator(reader))?;
    read_block_attribute_start(reader, state)?;
    let attributes = read_raw_attribute_list(reader, state, BlockAttributeMode::Block)?;
    read_eol(reader)?;
    Some(attributes)
}

fn read_raw_attribute_list<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    context: BlockAttributeMode,
) -> Option<RawAttributeList<'input>> {
    read_open_square_bracket(reader)?;
    let start = reader.pos;
    let source = read_attribute_list_content(reader, state, context)?;
    Some(RawAttributeList { source, start })
}

// Empty brackets followed by a blank line is a list separator
pub(super) fn read_empty_list_separator(reader: &mut Cursor<'_>) -> Option<()> {
    reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
    reader.literal("[")?;
    reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
    reader.literal("]")?;
    reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
    read_eol(reader)?;
    read_eol(reader)?;
    Some(())
}

#[cfg(test)]
pub(super) fn read_attributes<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<ParsedAttributeList<'input>> {
    read_attributes_at(reader, state, 0)
}

fn read_attributes_at<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
) -> Option<ParsedAttributeList<'input>> {
    read_block_attribute_start(reader, state)?;
    read_open_square_bracket(reader)?;
    let content_start = reader.pos;
    let content = read_attribute_list_content(reader, state, BlockAttributeMode::Block)?;
    reader.check({
        parse_block_attribute_list(
            state,
            content,
            content_start,
            BlockAttributeMode::Block,
            offset,
        )
        .map_err(|_| "cannot map block attribute locations")
    })
}

// Macro attribute parsing - simpler than block attributes.
//
// Does NOT support shorthand syntax (.role, #id, %option).
// Shorthands are only valid in block-level attributes, not inside macro brackets.
//
// Asciidoctor behavior:
// - `image::photo.jpg[.role]` -> alt=".role" (literal text, NOT a role)
// - `image::photo.jpg[Diablo 4 picture of Lilith.]` -> alt="Diablo 4 picture of Lilith."
pub(super) fn read_macro_attributes<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<ParsedAttributeList<'input>> {
    read_macro_attributes_for(reader, state)
}

pub(super) fn read_cached_macro_attributes<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    block_metadata: &BlockParsingMetadata<'input>,
) -> Option<ParsedAttributeList<'input>> {
    let attributes = read_raw_attribute_list(reader, state, BlockAttributeMode::Macro)?;
    reader.check({
        if let Some(metadata) = &block_metadata.media_attributes {
            Ok(ParsedAttributeList::from_metadata((**metadata).clone()))
        } else {
            parse_block_attribute_list(
                state,
                attributes.source,
                attributes.start,
                BlockAttributeMode::Macro,
                0,
            )
            .map_err(|_| "cannot map block macro attribute locations")
        }
    })
}

fn read_macro_attributes_for<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<ParsedAttributeList<'input>> {
    read_open_square_bracket(reader)?;
    let content_start = reader.pos;
    let content = read_attribute_list_content(reader, state, BlockAttributeMode::Macro)?;
    reader.check({
        parse_block_attribute_list(state, content, content_start, BlockAttributeMode::Macro, 0)
            .map_err(|_| "cannot map block macro attribute locations")
    })
}

pub(super) fn read_open_square_bracket(reader: &mut Cursor<'_>) -> Option<()> {
    reader.literal("[")
}

fn read_close_square_bracket(reader: &mut Cursor<'_>) -> Option<()> {
    reader.literal("]")
}

pub(super) fn read_attribute_list_content<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    mode: BlockAttributeMode,
) -> Option<&'input str> {
    let content = reader.capture(|reader| {
        reader.skip(0, usize::MAX, |reader| {
            reader
                .attempt(|reader| {
                    reader.until(1, "[^']' | '\\n' | '\\r']", |bytes| {
                        memchr::memchr3(b']', b'\n', b'\r', bytes)
                    })
                })
                .or_else(|| {
                    reader.absent(|reader| read_last_close_square_bracket(reader))?;
                    reader.literal("]")?;
                    Some(())
                })
        })
    })?;
    read_close_square_bracket(reader)?;
    reader.check({
        block_attribute_list_allowed(
            content,
            &state.document_attributes,
            state.options.compatibility_mode,
            mode,
        )
        .then_some(content)
        .ok_or("attribute list without outer whitespace")
    })
}
