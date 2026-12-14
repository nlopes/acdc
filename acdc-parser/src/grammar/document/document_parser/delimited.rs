use super::{
    Block, BlockParsingMetadata, Cursor, DelimitedKind, DelimitedParams, Direct, Error,
    ParserState, TableClosing, TableParseParams, block_content, build_delimited_block,
    parse_table_block_impl, tokens::read_eol,
};

pub(super) fn read_delimited_block<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    start: usize,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
) -> Option<Result<Block<'input>, Error>> {
    reader
        .attempt(|reader| {
            read_generic_delimited_block(reader, state, start, offset, block_metadata)
        })
        .or_else(|| read_table_block(reader, state, start, offset, block_metadata, None))
}

// Every non-table delimited block shares one open/content/optional-close
// skeleton. `block_open` recognizes which kind a delimiter introduces and
// `build_delimited_block` constructs the right block — the same split tables
// use (`*_table_block` rules + `parse_table_block_impl`). The optional close
// and the `(eol() / ![_])` after the open delimiter let an opener that runs
// to end of input still produce a block, closed at EOF (asciidoctor's
// recovery; `build_delimited_block` emits the unterminated warning).
fn read_generic_delimited_block<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    start: usize,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
) -> Option<Result<Block<'input>, Error>> {
    let params = read_generic_delimited_params(reader, start, offset)?;
    Some(build_delimited_block(
        state,
        block_metadata.clone(),
        &params,
    ))
}

pub(super) fn read_generic_delimited_params<'input>(
    reader: &mut Cursor<'input>,
    start: usize,
    offset: usize,
) -> Option<DelimitedParams<'input>> {
    let open_start = reader.pos;
    let open = read_block_open(reader)?;
    reader
        .attempt(|reader| read_eol(reader))
        .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
    let content_start = reader.pos;
    let source_text = reader.capture(|reader| {
        read_until_block_close(reader, open.1)?;
        reader.attempt(|reader| {
            read_eol(reader)?;
            reader.ahead(|reader| read_block_close_delim(reader, open.1))?;
            Some(())
        });
        Some(())
    })?;
    let body_end = reader.pos;
    let close = reader.attempt(|reader| {
        let close_start = reader.pos;
        let close_delim = read_block_close_delim(reader, open.1)?;
        Some((close_start, close_delim))
    });
    let span_end = reader.pos;
    Some({
        let content = if close.is_some() {
            source_text.strip_suffix('\n').unwrap_or(source_text)
        } else {
            source_text
        };
        let content_end = body_end - (source_text.len() - content.len());
        DelimitedParams {
            kind: open.0,
            open_delim: open.1,
            content,
            source_text,
            open_start,
            start,
            content_start,
            content_end,
            end: span_end,
            offset,
            close,
        }
    })
}

// Recognize a non-table delimited-block opening delimiter, returning its
// kind, the literal delimiter, and (for a Markdown ``` fence) an optional
// language. Listing (`-`×4+) is tried before open (`--`) so `----` is a
// listing, not a too-short open block.
pub(super) fn read_block_open<'input>(
    reader: &mut Cursor<'input>,
) -> Option<(DelimitedKind, &'input str, Option<&'input str>)> {
    reader
        .attempt(|reader| {
            let d = read_comment_delimiter(reader)?;
            Some((DelimitedKind::Comment, d, None))
        })
        .or_else(|| {
            reader.attempt(|reader| {
                let d = read_example_delimiter(reader)?;
                Some((DelimitedKind::Example, d, None))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                let d = read_listing_delimiter(reader)?;
                Some((DelimitedKind::Listing, d, None))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                let d = read_literal_delimiter(reader)?;
                Some((DelimitedKind::Literal, d, None))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                let d = read_open_delimiter(reader)?;
                Some((DelimitedKind::Open, d, None))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                let d = read_sidebar_delimiter(reader)?;
                Some((DelimitedKind::Sidebar, d, None))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                let d = read_pass_delimiter(reader)?;
                Some((DelimitedKind::Passthrough, d, None))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                let d = read_quote_delimiter(reader)?;
                Some((DelimitedKind::Quote, d, None))
            })
        })
        .or_else(|| {
            let d = read_markdown_code_delimiter(reader)?;
            let lang = reader.attempt(|reader| read_markdown_language(reader));
            Some((DelimitedKind::Listing, d, lang))
        })
}

pub(super) fn read_until_block_close<'input>(
    reader: &mut Cursor<'input>,
    expected: &str,
) -> Option<&'input str> {
    reader.scan(|input, start| {
        let content = block_content(&input[start..], expected);
        Some((start + content.len(), content))
    })
}

// Match a complete delimiter line equal to `expected`.
// Separate alternatives prevent mixed delimiter characters from matching.
pub(super) fn read_block_close_delim<'input>(
    reader: &mut Cursor<'input>,
    expected: &str,
) -> Option<&'input str> {
    let delim = reader.capture(|reader| {
        reader
            .attempt(|reader| reader.skip(1, usize::MAX, |reader| reader.literal("=")))
            .or_else(|| {
                reader.attempt(|reader| reader.skip(1, usize::MAX, |reader| reader.literal("/")))
            })
            .or_else(|| {
                reader.attempt(|reader| reader.skip(1, usize::MAX, |reader| reader.literal("-")))
            })
            .or_else(|| {
                reader.attempt(|reader| reader.skip(1, usize::MAX, |reader| reader.literal(".")))
            })
            .or_else(|| {
                reader.attempt(|reader| reader.skip(1, usize::MAX, |reader| reader.literal("*")))
            })
            .or_else(|| {
                reader.attempt(|reader| reader.skip(1, usize::MAX, |reader| reader.literal("_")))
            })
            .or_else(|| {
                reader.attempt(|reader| reader.skip(1, usize::MAX, |reader| reader.literal("+")))
            })
            .or_else(|| {
                reader.attempt(|reader| reader.skip(1, usize::MAX, |reader| reader.literal("~")))
            })
            .or_else(|| reader.skip(1, usize::MAX, |reader| reader.literal("`")))
    })?;
    reader.ahead(|reader| {
        reader
            .attempt(|reader| read_eol(reader))
            .or_else(|| reader.absent(crate::cursor::Cursor::any))
    })?;
    reader.check(if delim == expected {
        Ok(delim)
    } else {
        Err("delimiter mismatch")
    })
}

// A `///` comment block specifically. The generic `delimited_block` covers
// this in normal flow, but a list/description-list continuation needs to
// match *only* a comment block (to absorb it after a `+`), so this gated
// entry point reuses the shared skeleton and builder.
pub(super) fn read_comment_block<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    start: usize,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
) -> Option<Result<Block<'input>, Error>> {
    let params = read_comment_block_params(reader, start, offset)?;
    Some(build_delimited_block(
        state,
        block_metadata.clone(),
        &params,
    ))
}

pub(super) fn read_comment_block_params<'input>(
    reader: &mut Cursor<'input>,
    start: usize,
    offset: usize,
) -> Option<DelimitedParams<'input>> {
    let open_start = reader.pos;
    let open_delim = read_comment_delimiter(reader)?;
    reader
        .attempt(|reader| read_eol(reader))
        .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
    let content_start = reader.pos;
    let source_text = reader.capture(|reader| {
        read_until_block_close(reader, open_delim)?;
        reader.attempt(|reader| {
            read_eol(reader)?;
            reader.ahead(|reader| read_block_close_delim(reader, open_delim))?;
            Some(())
        });
        Some(())
    })?;
    let body_end = reader.pos;
    let close = reader.attempt(|reader| {
        let close_start = reader.pos;
        let close_delim = read_block_close_delim(reader, open_delim)?;
        Some((close_start, close_delim))
    });
    let span_end = reader.pos;
    Some({
        let content = if close.is_some() {
            source_text.strip_suffix('\n').unwrap_or(source_text)
        } else {
            source_text
        };
        let content_end = body_end - (source_text.len() - content.len());
        DelimitedParams {
            kind: DelimitedKind::Comment,
            open_delim,
            content,
            source_text,
            open_start,
            start,
            content_start,
            content_end,
            end: span_end,
            offset,
            close,
        }
    })
}

// Delimiter recognition rules
pub(super) fn read_comment_delimiter<'input>(reader: &mut Cursor<'input>) -> Option<&'input str> {
    reader.capture(|reader| reader.skip(4, usize::MAX, |reader| reader.literal("/")))
}

pub(super) fn read_example_delimiter<'input>(reader: &mut Cursor<'input>) -> Option<&'input str> {
    reader.capture(|reader| reader.skip(4, usize::MAX, |reader| reader.literal("=")))
}

pub(super) fn read_listing_delimiter<'input>(reader: &mut Cursor<'input>) -> Option<&'input str> {
    reader.capture(|reader| reader.skip(4, usize::MAX, |reader| reader.literal("-")))
}

pub(super) fn read_literal_delimiter<'input>(reader: &mut Cursor<'input>) -> Option<&'input str> {
    reader.capture(|reader| reader.skip(4, usize::MAX, |reader| reader.literal(".")))
}

pub(super) fn read_open_delimiter<'input>(reader: &mut Cursor<'input>) -> Option<&'input str> {
    reader.capture(|reader| {
        reader
            .attempt(|reader| reader.skip(2, 2, |reader| reader.literal("-")))
            .or_else(|| reader.skip(4, usize::MAX, |reader| reader.literal("~")))
    })
}

pub(super) fn read_sidebar_delimiter<'input>(reader: &mut Cursor<'input>) -> Option<&'input str> {
    reader.capture(|reader| reader.skip(4, usize::MAX, |reader| reader.literal("*")))
}

pub(super) fn read_table_delimiter<'input>(reader: &mut Cursor<'input>) -> Option<&'input str> {
    reader.capture(|reader| {
        reader.character(
            |c| matches!(c, '|' | ',' | ':' | '!'),
            "['|' | ',' | ':' | '!']",
        )?;
        reader.skip(3, usize::MAX, |reader| reader.literal("="))?;
        Some(())
    })
}

pub(super) fn read_pass_delimiter<'input>(reader: &mut Cursor<'input>) -> Option<&'input str> {
    reader.capture(|reader| reader.skip(4, usize::MAX, |reader| reader.literal("+")))
}

pub(super) fn read_markdown_code_delimiter<'input>(
    reader: &mut Cursor<'input>,
) -> Option<&'input str> {
    reader.capture(|reader| reader.skip(3, usize::MAX, |reader| reader.literal("`")))
}

pub(super) fn read_quote_delimiter<'input>(reader: &mut Cursor<'input>) -> Option<&'input str> {
    reader.capture(|reader| reader.skip(4, usize::MAX, |reader| reader.literal("_")))
}

// A table closes only on an exact delimiter on its own line.
// Different lengths and delimiter-looking cell text remain in its body.
fn read_matching_table_delimiter<'input>(
    reader: &mut Cursor<'input>,
    open_delim: &str,
) -> Option<&'input str> {
    let delim = read_table_delimiter(reader)?;
    reader.ahead(|reader| {
        reader
            .attempt(|reader| read_eol(reader))
            .or_else(|| reader.absent(crate::cursor::Cursor::any))
    })?;
    reader.check(
        (delim == open_delim)
            .then_some(delim)
            .ok_or("matching table delimiter"),
    )
}

fn read_markdown_language<'input>(reader: &mut Cursor<'input>) -> Option<&'input str> {
    reader.capture(|reader| {
        reader.skip(1, usize::MAX, |reader| {
            reader
                .character(|c: char| c.is_ascii_lowercase(), "['a'..='z']")
                .map(|_| ())
                .or_else(|| {
                    reader
                        .character(|c: char| c.is_ascii_uppercase(), "['A'..='Z']")
                        .map(|_| ())
                })
                .or_else(|| {
                    reader
                        .character(|c: char| c.is_ascii_digit(), "['0'..='9']")
                        .map(|_| ())
                })
                .or_else(|| reader.literal("_"))
                .or_else(|| reader.literal("+"))
                .or_else(|| reader.literal("-"))
        })
    })
}

pub(super) fn read_table_block<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    start: usize,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
    direct: Option<&Direct<'input>>,
) -> Option<Result<Block<'input>, Error>> {
    let params = read_table_params(reader, start, offset)?;
    Some(parse_table_block_impl(
        &params,
        state,
        block_metadata,
        direct,
    ))
}

// A matching delimiter closes even an empty table. Without one the
// body runs to EOF, including when the opener itself is the last line.
pub(super) fn read_table_params<'input>(
    reader: &mut Cursor<'input>,
    start: usize,
    offset: usize,
) -> Option<TableParseParams<'input>> {
    let table_start = reader.pos;
    let open_delim = read_table_delimiter(reader)?;
    reader
        .attempt(|reader| read_eol(reader))
        .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
    let content_start = reader.pos;
    let content = read_until_block_close(reader, open_delim)?;
    let closing = reader.attempt(|reader| {
        reader.attempt(|reader| read_eol(reader));
        let close_start = reader.pos;
        let close_delim = read_matching_table_delimiter(reader, open_delim)?;
        Some(TableClosing::Terminated {
            close_delim,
            close_start,
        })
    });
    let span_end = reader.pos;
    Some({
        TableParseParams {
            start,
            offset,
            table_start,
            content_start,
            end: span_end,
            open_delim,
            content,
            default_separator: &open_delim[..1],
            closing: closing.unwrap_or(TableClosing::Unterminated),
        }
    })
}
