use super::{
    Cursor, IndexTermForm, IndexTermSegment, InlineNode, ParserState, Plain, Range,
    formatting::read_formatting_link_match, hyperlinks::read_bracket_label_macro_match,
    index_content_present, macro_token_allowed, parse_index_term, tokens::read_whitespace,
    trimmed_index_term_segment,
};

pub(super) fn read_index_term_concealed<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let span_start = reader.pos;
    let content = read_index_term_concealed_content(reader, state)?;
    let span_end = reader.pos;
    reader.check({
        let location = state.create_block_location(span_start, span_end, state.inline_ctx.offset);
        parse_index_term(state, content, IndexTermForm::Concealed, location)
    })
}

pub(super) fn read_index_term_flow<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let span_start = reader.pos;
    let content = read_index_term_flow_content(reader, state)?;
    let span_end = reader.pos;
    reader.check({
        let location = state.create_block_location(span_start, span_end, state.inline_ctx.offset);
        parse_index_term(state, content, IndexTermForm::Flow, location)
    })
}

pub(super) fn read_indexterm_macro<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let span_start = reader.pos;
    let start = reader.pos;
    reader.literal("indexterm:")?;
    let content = read_index_term_macro_content(reader, state)?;
    read_check_index_token(reader, state, start, 11)?;
    let span_end = reader.pos;
    reader.check({
        let location = state.create_block_location(span_start, span_end, state.inline_ctx.offset);
        parse_index_term(state, content, IndexTermForm::NamedConcealed, location)
    })
}

pub(super) fn read_indexterm2_macro<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let span_start = reader.pos;
    let start = reader.pos;
    reader.literal("indexterm2:")?;
    let content = read_index_term_macro_content(reader, state)?;
    read_check_index_token(reader, state, start, 12)?;
    let span_end = reader.pos;
    reader.check({
        let location = state.create_block_location(span_start, span_end, state.inline_ctx.offset);
        parse_index_term(state, content, IndexTermForm::NamedFlow, location)
    })
}

pub(super) fn read_index_term_attribute_ranges<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<Vec<Range<usize>>> {
    let parts = reader.collect(0, usize::MAX, |reader| {
        reader
            .attempt(|reader| {
                let start = reader.pos;
                reader
                    .attempt(|reader| read_formatting_link_match(reader, state))
                    .or_else(|| read_bracket_label_macro_match(reader, state))?;
                let end = reader.pos;
                Some(Some(start..end))
            })
            .or_else(|| {
                reader.any()?;
                Some(None)
            })
    })?;
    Some(parts.into_iter().flatten().collect())
}

pub(super) fn read_named_index_term_list<'input>(
    reader: &mut Cursor<'input>,
    base: usize,
) -> Option<Vec<IndexTermSegment<'input>>> {
    {
        let mut first = true;
        reader.collect(0, usize::MAX, |reader| {
            if !first {
                reader.literal(",")?;
            }
            first = false;
            read_index_term_segment(reader, base)
        })
    }
}

pub(super) fn read_index_term_list<'input>(
    reader: &mut Cursor<'input>,
    base: usize,
) -> Option<Vec<IndexTermSegment<'input>>> {
    let terms = {
        let mut first = true;
        reader.collect(0, usize::MAX, |reader| {
            if !first {
                reader.literal(",")?;
            }
            first = false;
            read_index_term_segment(reader, base)
        })
    }?;
    Some(
        terms
            .into_iter()
            .filter(|segment| !segment.text.is_empty())
            .collect(),
    )
}

// Parse a single index term segment, either quoted or unquoted
fn read_index_term_segment<'input>(
    reader: &mut Cursor<'input>,
    base: usize,
) -> Option<IndexTermSegment<'input>> {
    reader.attempt(|reader| read_whitespace(reader));
    let segment = reader
        .attempt(|reader| read_index_term_quoted(reader, base))
        .or_else(|| read_index_term_unquoted(reader, base))?;
    reader.attempt(|reader| read_whitespace(reader));
    Some(segment)
}

// Quotes group commas; the macro delimiter can leave the quote unclosed.
fn read_index_term_quoted<'input>(
    reader: &mut Cursor<'input>,
    base: usize,
) -> Option<IndexTermSegment<'input>> {
    reader.literal("\"")?;
    let start = reader.pos;
    let content =
        reader.capture(|reader| reader.until(0, "[^'\"']", |bytes| memchr::memchr(b'"', bytes)))?;
    reader.attempt(|reader| reader.literal("\""));
    reader.ahead(|reader| {
        reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
        reader
            .literal(",")
            .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
        Some(())
    })?;
    Some(trimmed_index_term_segment(content, base + start))
}

// Unquoted segment: term without comma
fn read_index_term_unquoted<'input>(
    reader: &mut Cursor<'input>,
    base: usize,
) -> Option<IndexTermSegment<'input>> {
    let start = reader.pos;
    let content =
        reader.capture(|reader| reader.until(1, "[^',']", |bytes| memchr::memchr(b',', bytes)))?;
    Some(trimmed_index_term_segment(content, base + start))
}

fn read_check_index_token<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    start: usize,
    len: usize,
) -> Option<()> {
    reader.check(
        macro_token_allowed(state, start, len)
            .then_some(())
            .ok_or("index syntax introduced after macros"),
    )
}

fn read_index_term_shorthand_close<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    let start = reader.pos;
    reader.literal("))")?;
    read_check_index_token(reader, state, start, 2)?;
    reader.absent(|reader| reader.literal(")"))?;
    Some(())
}

fn read_index_term_concealed_close<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    let start = reader.pos;
    reader.literal(")")?;
    read_index_term_shorthand_close(reader, state)?;
    read_check_index_token(reader, state, start, 3)?;
    Some(())
}

// Concealed shorthand retains its legacy delimiter precedence.
fn read_index_term_concealed_content<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<IndexTermSegment<'input>> {
    reader.absent(|reader| read_escaped_index_inner(reader, state))?;
    let open = reader.pos;
    reader.literal("(((")?;
    read_check_index_token(reader, state, open, 3)?;
    let start = reader.pos;
    let content = reader.capture(|reader| {
        reader.skip(0, usize::MAX, |reader| {
            reader.absent(|reader| {
                reader
                    .attempt(|reader| read_index_term_concealed_close(reader, state))
                    .or_else(|| read_index_term_shorthand_close(reader, state))
            })?;
            reader.any()?;
            Some(())
        })
    })?;
    read_index_term_concealed_close(reader, state)?;
    Some(IndexTermSegment {
        text: content,
        start,
    })
}

// Fallback for literal, unbalanced parentheses in pre-spec labels.
fn read_index_term_flow_close<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    let start = reader.pos;
    reader.literal("))")?;
    read_check_index_token(reader, state, start, 2)?;
    reader.absent(|reader| reader.literal("))"))?;
    Some(())
}

fn read_index_term_flow_content<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<IndexTermSegment<'input>> {
    reader
        .attempt(|reader| read_escaped_index_inner(reader, state))
        .or_else(|| reader.absent(|reader| reader.literal("(((")))?;
    let open = reader.pos;
    reader.literal("((")?;
    read_check_index_token(reader, state, open, 2)?;
    let start = reader.pos;
    let content = read_index_term_flow_body(reader, state)?;
    reader.check({
        index_content_present(state, start, content)
            .then_some(IndexTermSegment {
                text: content,
                start,
            })
            .ok_or("empty index term")
    })
}

// Preserve internal pairs before selecting the outer delimiter. If the
// label is not balanced, retain the existing literal-parenthesis rules.
fn read_index_term_flow_body<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<&'input str> {
    reader
        .attempt(|reader| {
            let content = reader.capture(|reader| {
                reader.skip(0, usize::MAX, |reader| {
                    reader
                        .attempt(|reader| read_index_term_parenthesis_group(reader))
                        .or_else(|| {
                            reader.attempt(|reader| {
                                reader.literal("\\")?;
                                reader.any()?;
                                Some(())
                            })
                        })
                        .or_else(|| {
                            reader
                                .character(
                                    |c| !matches!(c, '(' | ')' | '\\'),
                                    "[^'(' | ')' | '\\\\']",
                                )
                                .map(|_| ())
                        })
                })
            })?;
            let close = reader.pos;
            reader.literal("))")?;
            read_check_index_token(reader, state, close, 2)?;
            Some(content)
        })
        .or_else(|| {
            let content = reader.capture(|reader| {
                reader.skip(0, usize::MAX, |reader| {
                    reader.absent(|reader| read_index_term_flow_close(reader, state))?;
                    reader.any()?;
                    Some(())
                })
            })?;
            read_index_term_flow_close(reader, state)?;
            Some(content)
        })
}

fn read_index_term_parenthesis_group(reader: &mut Cursor<'_>) -> Option<()> {
    reader.literal("(")?;
    reader.skip(0, usize::MAX, |reader| {
        reader
            .attempt(|reader| read_index_term_parenthesis_group(reader))
            .or_else(|| {
                reader.attempt(|reader| {
                    reader.literal("\\")?;
                    reader.any()?;
                    Some(())
                })
            })
            .or_else(|| {
                reader
                    .character(|c| !matches!(c, '(' | ')' | '\\'), "[^'(' | ')' | '\\\\']")
                    .map(|_| ())
            })
    })?;
    reader.literal(")")?;
    Some(())
}

// Escaping a concealed shorthand leaves its inner visible term active.
pub(super) fn read_escaped_index_prefix<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let span_start = reader.pos;
    let escapes =
        reader.capture(|reader| reader.skip(1, usize::MAX, |reader| reader.literal("\\")))?;
    reader.ahead(|reader| read_index_term_concealed_content(reader, state))?;
    reader.literal("(")?;
    let span_end = reader.pos;
    Some({
        InlineNode::Plain(Plain {
            content: state
                .intern_fmt(format_args!("{}(", &escapes[..escapes.len() - 1]))
                .into(),
            location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
            escaped: false,
        })
    })
}

fn read_escaped_index_inner<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    let pos = reader.pos;
    reader.check(
        state.input[..pos]
            .ends_with("\\(")
            .then_some(())
            .ok_or("unescaped index term"),
    )
}

fn read_index_term_macro_content<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<IndexTermSegment<'input>> {
    reader.literal("[")?;
    let start = reader.pos;
    let content = read_index_term_macro_body(reader, state)?;
    reader.check({
        index_content_present(state, start, content)
            .then_some(IndexTermSegment {
                text: content,
                start,
            })
            .ok_or("empty index term")
    })
}

// Complete child macros own their delimiters. If no outer close remains,
// preserve the legacy interpretation, including escaped child brackets.
// Index terms themselves stay disabled inside an index label.
fn read_index_term_macro_body<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<&'input str> {
    reader
        .attempt(|reader| {
            let content = reader.capture(|reader| {
                reader.skip(0, usize::MAX, |reader| {
                    reader
                        .literal("\\]")
                        .or_else(|| {
                            reader.attempt(|reader| read_formatting_link_match(reader, state))
                        })
                        .or_else(|| {
                            reader.attempt(|reader| read_bracket_label_macro_match(reader, state))
                        })
                        .or_else(|| {
                            reader.absent(|reader| read_index_term_macro_close(reader, state))?;
                            reader.any()?;
                            Some(())
                        })
                })
            })?;
            read_index_term_macro_close(reader, state)?;
            Some(content)
        })
        .or_else(|| {
            let content = reader.capture(|reader| {
                reader.skip(0, usize::MAX, |reader| {
                    reader.literal("\\]").or_else(|| {
                        reader.absent(|reader| read_index_term_macro_close(reader, state))?;
                        reader.any()?;
                        Some(())
                    })
                })
            })?;
            read_index_term_macro_close(reader, state)?;
            Some(content)
        })
}

fn read_index_term_macro_close<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    let start = reader.pos;
    reader.literal("]")?;
    read_check_index_token(reader, state, start, 1)?;
    Some(())
}

// Match index term patterns without consuming (for negative lookahead in plain_text)
pub(super) fn read_index_term_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader
        .attempt(|reader| {
            read_index_term_concealed_content(reader, state)?;
            Some(())
        })
        .or_else(|| {
            reader.attempt(|reader| {
                read_index_term_flow_content(reader, state)?;
                Some(())
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                let start = reader.pos;
                reader.literal("indexterm:")?;
                read_index_term_macro_content(reader, state)?;
                read_check_index_token(reader, state, start, 11)?;
                Some(())
            })
        })
        .or_else(|| {
            let start = reader.pos;
            reader.literal("indexterm2:")?;
            read_index_term_macro_content(reader, state)?;
            read_check_index_token(reader, state, start, 12)?;
            Some(())
        })
}
