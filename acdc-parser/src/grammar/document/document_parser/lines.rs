use super::{
    ConstructionMode, Cursor, DelimitedKind, ListKind, ListMarker, ParserState, SourceLine,
    callouts::read_callout_list_principal_line,
    delimited::{read_block_close_delim, read_block_open, read_table_delimiter},
    descriptions::{read_description_list_principal_line, read_description_list_term_source},
    headers::{read_document_title_token, read_document_title_underline},
    headings::{read_atx_heading_match, read_atx_heading_prefix, read_setext_section_level},
    list_markers::{
        read_attribute_or_anchor_line_match, read_callout_list_marker, read_ordered_list_marker,
        read_ordered_list_principal_line, read_unordered_list_marker,
        read_unordered_list_principal_line,
    },
    list_steps::{
        read_callout_kind, read_description_kind, read_ordered_kind, read_unordered_kind,
    },
    macros::read_extension_macro_source,
    ordinary_kind,
    paragraphs::{read_paragraph_line_boundary, read_quoted_paragraph_params},
    prefixes::{read_media_block_ahead_true, read_title_line_match, read_toc_block_ahead},
    read_comment_line_prefix,
    tokens::{read_document_attribute_match, read_eol, read_whitespace},
};

#[expect(
    clippy::too_many_lines,
    reason = "keep alternatives in recognition order with their commit points"
)]
pub(super) fn read_source_line<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<SourceLine<'input>> {
    reader
        .attempt(|reader| {
            read_eol(reader)?;
            Some(SourceLine::Blank)
        })
        .or_else(|| {
            reader.attempt(|reader| {
                read_document_attribute_match(reader, state)?;
                reader
                    .attempt(|reader| read_eol(reader))
                    .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
                Some(SourceLine::Attribute)
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                read_comment_line_prefix(reader)?;
                read_source_line_tail(reader)?;
                Some(SourceLine::Comment)
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.ahead(|reader| read_atx_heading_match(reader, state))?;
                read_source_line_tail(reader)?;
                Some(SourceLine::Heading)
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                let open = read_block_open(reader)?;
                reader
                    .attempt(|reader| read_eol(reader))
                    .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
                Some(SourceLine::Delimited {
                    delimiter: open.1,
                    kind: Some(open.0),
                    table: false,
                    comment: matches!(open.0, DelimitedKind::Comment),
                })
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                let delimiter = read_table_delimiter(reader)?;
                reader
                    .attempt(|reader| read_eol(reader))
                    .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
                Some(SourceLine::Delimited {
                    delimiter,
                    kind: None,
                    table: true,
                    comment: false,
                })
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader
                    .attempt(|reader| read_attribute_or_anchor_line_match(reader, state))
                    .or_else(|| read_title_line_match(reader))?;
                Some(SourceLine::Metadata)
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                read_extension_macro_source(reader, state)?;
                reader
                    .attempt(|reader| read_eol(reader))
                    .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
                Some(SourceLine::Macro)
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader
                    .attempt(|reader| read_media_block_ahead_true(reader, state))
                    .or_else(|| read_toc_block_ahead(reader, state))?;
                read_source_line_tail(reader)?;
                Some(SourceLine::Macro)
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
                let marker = read_unordered_list_marker(reader)?;
                read_whitespace(reader)?;
                let text = reader.capture(|reader| {
                    reader.until(0, "[^'\\n']", |bytes| memchr::memchr(b'\n', bytes))
                })?;
                reader
                    .attempt(|reader| read_eol(reader))
                    .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
                Some(SourceLine::List {
                    kind: ordinary_kind(false),
                    marker,
                    empty: text.trim().is_empty(),
                })
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
                let marker = read_ordered_list_marker(reader)?;
                read_whitespace(reader)?;
                let text = reader.capture(|reader| {
                    reader.until(0, "[^'\\n']", |bytes| memchr::memchr(b'\n', bytes))
                })?;
                reader
                    .attempt(|reader| read_eol(reader))
                    .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
                Some(SourceLine::List {
                    kind: ordinary_kind(true),
                    marker,
                    empty: text.trim().is_empty(),
                })
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                let marker = read_callout_list_marker(reader)?;
                read_whitespace(reader)?;
                let text = reader.capture(|reader| {
                    reader.until(0, "[^'\\n']", |bytes| memchr::memchr(b'\n', bytes))
                })?;
                reader
                    .attempt(|reader| read_eol(reader))
                    .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
                Some(SourceLine::List {
                    kind: ListKind::Callout,
                    marker,
                    empty: text.trim().is_empty(),
                })
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                let term = read_description_list_term_source(reader)?;
                reader.ahead(|reader| {
                    reader
                        .attempt(|reader| read_whitespace(reader))
                        .or_else(|| reader.attempt(|reader| read_eol(reader)))
                        .or_else(|| reader.absent(crate::cursor::Cursor::any))
                })?;
                let text = reader.capture(|reader| {
                    reader.until(0, "[^'\\n']", |bytes| memchr::memchr(b'\n', bytes))
                })?;
                reader
                    .attempt(|reader| read_eol(reader))
                    .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
                Some(SourceLine::List {
                    kind: ListKind::Description,
                    marker: term.delimiter,
                    empty: text.trim().is_empty(),
                })
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.literal("+")?;
                reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
                reader
                    .attempt(|reader| read_eol(reader))
                    .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
                Some(SourceLine::Continuation)
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.literal(">")?;
                reader.ahead(|reader| {
                    reader
                        .attempt(|reader| read_whitespace(reader))
                        .or_else(|| reader.attempt(|reader| read_eol(reader)))
                        .or_else(|| reader.absent(crate::cursor::Cursor::any))
                })?;
                read_source_line_tail(reader)?;
                Some(SourceLine::Markdown)
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.literal("\"")?;
                read_source_line_tail(reader)?;
                Some(SourceLine::Quoted)
            })
        })
        .or_else(|| {
            read_source_line_tail(reader)?;
            Some(SourceLine::Text)
        })
}

fn read_source_line_tail(reader: &mut Cursor<'_>) -> Option<()> {
    reader.until(0, "[^'\\n']", |bytes| memchr::memchr(b'\n', bytes))?;
    reader
        .attempt(|reader| read_eol(reader))
        .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
    Some(())
}

pub(super) fn read_source_block_close(
    reader: &mut Cursor<'_>,
    expected: &str,
    table: bool,
) -> Option<()> {
    reader
        .attempt(|reader| {
            { reader.check(table.then_some(()).ok_or("ordinary delimiter")) }?;
            let delimiter = read_table_delimiter(reader)?;
            reader
                .attempt(|reader| read_eol(reader))
                .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
            reader.check(
                (delimiter == expected)
                    .then_some(())
                    .ok_or("different table delimiter"),
            )
        })
        .or_else(|| {
            read_block_close_delim(reader, expected)?;
            reader
                .attempt(|reader| read_eol(reader))
                .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
            Some(())
        })
}

pub(super) fn read_source_paragraph_boundary<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    parent: Option<ListMarker<'input>>,
) -> Option<()> {
    reader.ahead(|reader| {
        reader
            .attempt(|reader| read_eol(reader))
            .or_else(|| reader.attempt(|reader| reader.absent(crate::cursor::Cursor::any)))
            .or_else(|| read_paragraph_line_boundary(reader, state, offset, parent))
    })?;
    read_source_line_tail(reader)?;
    Some(())
}

pub(super) fn read_source_principal_line<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    kind: ListKind<'input>,
    marker: &str,
) -> Option<()> {
    reader
        .attempt(|reader| {
            let kind = read_unordered_kind(reader, kind)?;
            read_unordered_list_principal_line(reader, state, offset, marker, kind.parent_other)?;
            reader
                .attempt(|reader| read_eol(reader))
                .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
            Some(())
        })
        .or_else(|| {
            reader.attempt(|reader| {
                let kind = read_ordered_kind(reader, kind)?;
                read_ordered_list_principal_line(reader, state, offset, marker, kind.parent_other)?;
                reader
                    .attempt(|reader| read_eol(reader))
                    .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
                Some(())
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                read_callout_kind(reader, kind)?;
                read_callout_list_principal_line(reader, state, offset)?;
                reader
                    .attempt(|reader| read_eol(reader))
                    .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
                Some(())
            })
        })
        .or_else(|| {
            read_description_kind(reader, kind)?;
            read_description_list_principal_line(reader, state, offset)?;
            reader.until(1, "[^'\\n']", |bytes| memchr::memchr(b'\n', bytes))?;
            reader
                .attempt(|reader| read_eol(reader))
                .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
            Some(())
        })
}

pub(super) fn read_source_setext_underline<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    width: usize,
) -> Option<()> {
    read_setext_section_level(reader, state, width, None)?;
    reader
        .attempt(|reader| read_eol(reader))
        .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
    Some(())
}

pub(super) fn read_source_document_underline<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    width: usize,
) -> Option<()> {
    read_document_title_underline(reader, state, width)?;
    reader
        .attempt(|reader| read_eol(reader))
        .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
    Some(())
}

pub(super) fn read_source_document_title(reader: &mut Cursor<'_>) -> Option<()> {
    reader.ahead(|reader| read_atx_heading_prefix(reader))?;
    read_document_title_token(reader)?;
    read_whitespace(reader)?;
    read_source_line_tail(reader)?;
    Some(())
}

pub(super) fn read_source_quoted_paragraph(reader: &mut Cursor<'_>) -> Option<()> {
    read_quoted_paragraph_params(reader, 0, 0)?;
    reader
        .attempt(|reader| read_eol(reader))
        .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
    Some(())
}

pub(super) fn read_ordered_construction(
    reader: &mut Cursor<'_>,
    mode: ConstructionMode,
) -> Option<()> {
    reader.scan(|_, position| {
        if matches!(mode, ConstructionMode::Ordered) {
            Some((position, ()))
        } else {
            None
        }
    })
}

pub(super) fn read_recursive_construction(
    reader: &mut Cursor<'_>,
    mode: ConstructionMode,
) -> Option<()> {
    reader.scan(|_, position| {
        if matches!(mode, ConstructionMode::Recursive) {
            Some((position, ()))
        } else {
            None
        }
    })
}
