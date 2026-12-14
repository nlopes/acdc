use super::{
    Block, BlockParsingMetadata, CompatibilityMode, Cursor, Direct, Error, ListMarker,
    ParagraphParams, ParserState, QuoteAttribution, QuoteParams, QuoteSource,
    attributes::read_raw_attributes_line,
    build_paragraph, build_quote,
    callouts::read_at_callout_parent_item,
    delimited::{
        read_comment_delimiter, read_example_delimiter, read_listing_delimiter,
        read_literal_delimiter, read_markdown_code_delimiter, read_open_delimiter,
        read_pass_delimiter, read_quote_delimiter, read_sidebar_delimiter, read_table_delimiter,
    },
    descriptions::read_term,
    headings::read_at_line_start,
    list_markers::{
        read_anchor_line_match, read_description_list_marker, read_excessive_list_marker,
        read_ordered_list_marker, read_unordered_list_marker,
    },
    macros::read_structural_block_boundaries,
    paragraph_text_end, short_paragraph,
    tokens::{read_eol, read_whitespace},
};

// Parse a quoted paragraph: "content" followed by `-- attribution[, citation]`
//
// This matches the AsciiDoc shorthand syntax for blockquotes:
// ```
// "I hold it that a little rebellion now and then is a good thing."
// -- Thomas Jefferson, Papers of Thomas Jefferson
// ```
pub(super) fn read_quoted_paragraph<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    start: usize,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
) -> Option<Result<Block<'input>, Error>> {
    let params = read_quoted_paragraph_params(reader, start, offset)?;
    Some(build_quote(state, block_metadata, &params))
}

pub(super) fn read_quoted_paragraph_params<'input>(
    reader: &mut Cursor<'input>,
    start: usize,
    offset: usize,
) -> Option<QuoteParams<'input>> {
    let content_start = reader.pos;
    reader.literal("\"")?;
    let content = reader.capture(|reader| {
        reader.skip(1, usize::MAX, |reader| {
            reader.absent(|reader| reader.literal("\""))?;
            reader.any()?;
            Some(())
        })
    })?;
    reader.literal("\"")?;
    read_eol(reader)?;
    reader.literal("-- ")?;
    let attr_start = reader.pos;
    let attribution_line = reader
        .capture(|reader| reader.until(1, "[^'\\n']", |bytes| memchr::memchr(b'\n', bytes)))?;
    let span_end = reader.pos;
    Some({
        QuoteParams {
            start,
            end: span_end,
            offset,
            source: QuoteSource::Shorthand {
                content,
                content_start,
            },
            attribution: Some(QuoteAttribution::from_line(attribution_line, attr_start)),
        }
    })
}

pub(super) fn read_markdown_blockquote<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    start: usize,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
) -> Option<Result<Block<'input>, Error>> {
    let params = read_markdown_blockquote_params(reader, start, offset)?;
    Some(build_quote(state, block_metadata, &params))
}

pub(super) fn read_markdown_blockquote_params<'input>(
    reader: &mut Cursor<'input>,
    start: usize,
    offset: usize,
) -> Option<QuoteParams<'input>> {
    let lines = reader.collect(1, usize::MAX, |reader| {
        read_markdown_blockquote_content_line(reader)
    })?;
    let attribution = reader.attempt(|reader| read_markdown_blockquote_attribution(reader));
    let span_end = reader.pos;
    Some(QuoteParams {
        start,
        end: span_end,
        offset,
        source: QuoteSource::Markdown(lines),
        attribution,
    })
}

// Match a content line of a markdown-style blockquote
// A line is content if:
// 1. It's followed by another `>` line (so `> -- ...` mid-blockquote is content)
// 2. OR it doesn't start with `-- ` (so it can't be attribution)
fn read_markdown_blockquote_content_line<'input>(
    reader: &mut Cursor<'input>,
) -> Option<(usize, &'input str)> {
    reader
        .attempt(|reader| {
            reader.literal("> ")?;
            let start = reader.pos;
            let content = reader.capture(|reader| {
                reader.until(0, "[^'\\n']", |bytes| memchr::memchr(b'\n', bytes))
            })?;
            read_eol(reader)?;
            reader.ahead(|reader| reader.literal(">"))?;
            Some((start, content))
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.literal("> ")?;
                reader.absent(|reader| reader.literal("-- "))?;
                let start = reader.pos;
                let content = reader.capture(|reader| {
                    reader.until(0, "[^'\\n']", |bytes| memchr::memchr(b'\n', bytes))
                })?;
                reader
                    .attempt(|reader| read_eol(reader))
                    .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
                Some((start, content))
            })
        })
        .or_else(|| {
            reader.literal(">")?;
            let start = reader.pos;
            reader
                .attempt(|reader| read_eol(reader))
                .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
            Some((start, ""))
        })
}

// Match an attribution line: `> -- Author[, Citation]`
// Only matches at the END of a blockquote (not followed by more `>` lines)
// Returns (author, author_start, Option<(citation, cite_start)>)
fn read_markdown_blockquote_attribution<'input>(
    reader: &mut Cursor<'input>,
) -> Option<QuoteAttribution<'input>> {
    reader
        .attempt(|reader| {
            reader.literal("> -- ")?;
            let author_start = reader.pos;
            let author = reader.capture(|reader| {
                reader.until(1, "[^(',' | '\\n')]", |bytes| {
                    memchr::memchr2(b',', b'\n', bytes)
                })
            })?;
            reader.literal(", ")?;
            let cite_start = reader.pos;
            let citation = reader.capture(|reader| {
                reader.until(1, "[^'\\n']", |bytes| memchr::memchr(b'\n', bytes))
            })?;
            reader
                .attempt(|reader| {
                    read_eol(reader)?;
                    reader.absent(|reader| reader.literal(">"))?;
                    Some(())
                })
                .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
            Some(QuoteAttribution {
                author: author.trim(),
                author_start,
                citation: Some((citation.trim(), cite_start)),
            })
        })
        .or_else(|| {
            reader.literal("> -- ")?;
            let author_start = reader.pos;
            let author = reader.capture(|reader| {
                reader.until(1, "[^'\\n']", |bytes| memchr::memchr(b'\n', bytes))
            })?;
            reader
                .attempt(|reader| {
                    read_eol(reader)?;
                    reader.absent(|reader| reader.literal(">"))?;
                    Some(())
                })
                .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
            Some(QuoteAttribution {
                author: author.trim(),
                author_start,
                citation: None,
            })
        })
}

// Asciidoctor lets verbatim styles override list and macro syntax.
// Draft matches those forms before interpreting the style.
pub(super) fn read_styled_verbatim_paragraph<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    start: usize,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
) -> Option<Result<Block<'input>, Error>> {
    reader.absent(|reader| read_structural_block_boundaries(reader, state, block_metadata))?;
    read_paragraph(reader, state, start, offset, block_metadata)
}

// Asciidoctor keeps apparent headings, delimiters, and metadata inside
// a styled verbatim paragraph until a blank line or list continuation.
fn read_verbatim_paragraph_content<'input>(reader: &mut Cursor<'input>) -> Option<&'input str> {
    reader.capture(|reader| {
        reader.skip(1, usize::MAX, |reader| {
            reader.absent(|reader| {
                reader
                    .attempt(|reader| reader.skip(2, usize::MAX, |reader| read_eol(reader)))
                    .or_else(|| {
                        reader.attempt(|reader| {
                            reader.skip_newlines();
                            reader.absent(crate::cursor::Cursor::any)?;
                            Some(())
                        })
                    })
                    .or_else(|| {
                        read_eol(reader)?;
                        reader.literal("+")?;
                        reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
                        reader
                            .attempt(|reader| read_eol(reader))
                            .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
                        Some(())
                    })
            })?;
            reader.any()?;
            Some(())
        })
    })
}

pub(super) fn read_paragraph<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    start: usize,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
) -> Option<Result<Block<'input>, Error>> {
    read_paragraph_with_list_boundary(reader, state, start, offset, block_metadata, None, None)
}

// Only Asciidoctor lets a sibling/ancestor interrupt an attached paragraph.
// Draft uses the same paragraph boundaries inside and outside a list.
fn read_attached_list_boundary<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    parent_marker: Option<ListMarker<'input>>,
) -> Option<()> {
    let parent = {
        reader.check({
            if state.options.compatibility_mode == CompatibilityMode::Asciidoctor {
                parent_marker.ok_or("no parent list")
            } else {
                Err("list items do not interrupt attached Draft paragraphs")
            }
        })
    }?;
    let candidate = read_attached_list_marker(reader)?;
    reader.check({
        let open_list_item = state
            .ordinary_list_scope
            .filter(|scope| scope.offset == state.list_scope_offset(offset))
            .is_some_and(|scope| scope.open.contains(candidate));
        (parent.is_sibling_or_ancestor(candidate)
            || parent.same_ordinary_list(candidate)
            || open_list_item)
            .then_some(())
            .ok_or("not a sibling list item")
    })
}

pub(super) fn read_attached_list_marker<'input>(
    reader: &mut Cursor<'input>,
) -> Option<ListMarker<'input>> {
    reader
        .attempt(|reader| {
            reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
            let marker = read_unordered_list_marker(reader)?;
            read_whitespace(reader)?;
            Some(ListMarker::Unordered(marker))
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
                let marker = read_ordered_list_marker(reader)?;
                read_whitespace(reader)?;
                Some(ListMarker::Ordered(marker))
            })
        })
        .or_else(|| {
            read_term(reader, true)?;
            let marker = read_description_list_marker(reader)?;
            reader.ahead(|reader| {
                reader
                    .attempt(|reader| read_whitespace(reader))
                    .or_else(|| reader.attempt(|reader| read_eol(reader)))
                    .or_else(|| reader.absent(crate::cursor::Cursor::any))
            })?;
            Some(ListMarker::Description(marker))
        })
}

fn read_paragraph_text_run<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
) -> Option<()> {
    reader.absent(|reader| read_at_line_start(reader, state, offset))?;
    reader.scan(|input, start| {
        // Match only forward progress, so the enclosing repetition always ends.
        let end = paragraph_text_end(input, start);
        if end > start { Some((end, ())) } else { None }
    })?;
    Some(())
}

pub(super) fn read_paragraph_line_boundary<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    parent_marker: Option<ListMarker<'input>>,
) -> Option<()> {
    reader
        .attempt(|reader| read_excessive_list_marker(reader))
        .or_else(|| {
            reader.attempt(|reader| {
                reader
                    .ahead(|reader| read_raw_attributes_line(reader, state))
                    .map(|_| ())
            })
        })
        .or_else(|| {
            reader.attempt(|reader| reader.ahead(|reader| read_anchor_line_match(reader, state)))
        })
        .or_else(|| {
            reader.attempt(|reader| {
                read_example_delimiter(reader)?;
                reader.ahead(|reader| {
                    reader
                        .attempt(|reader| read_eol(reader))
                        .or_else(|| reader.absent(crate::cursor::Cursor::any))
                })?;
                Some(())
            })
        })
        .or_else(|| reader.attempt(|reader| read_listing_delimiter(reader).map(|_| ())))
        .or_else(|| reader.attempt(|reader| read_literal_delimiter(reader).map(|_| ())))
        .or_else(|| reader.attempt(|reader| read_sidebar_delimiter(reader).map(|_| ())))
        .or_else(|| reader.attempt(|reader| read_quote_delimiter(reader).map(|_| ())))
        .or_else(|| reader.attempt(|reader| read_pass_delimiter(reader).map(|_| ())))
        .or_else(|| reader.attempt(|reader| read_table_delimiter(reader).map(|_| ())))
        .or_else(|| reader.attempt(|reader| read_markdown_code_delimiter(reader).map(|_| ())))
        .or_else(|| reader.attempt(|reader| read_comment_delimiter(reader).map(|_| ())))
        .or_else(|| {
            reader.attempt(|reader| {
                read_open_delimiter(reader)?;
                reader.ahead(|reader| {
                    reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
                    read_eol(reader)?;
                    Some(())
                })?;
                Some(())
            })
        })
        .or_else(|| reader.attempt(|reader| read_at_callout_parent_item(reader, state, offset)))
        .or_else(|| {
            reader
                .attempt(|reader| read_attached_list_boundary(reader, state, offset, parent_marker))
        })
        .or_else(|| {
            reader.ahead(|reader| {
                reader.literal("+")?;
                reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
                reader
                    .attempt(|reader| read_eol(reader))
                    .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
                Some(())
            })
        })
}

// Only a standalone plus continues a list.
pub(super) fn read_paragraph_with_list_boundary<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    start: usize,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
    parent_marker: Option<ListMarker<'input>>,
    direct: Option<&Direct<'input>>,
) -> Option<Result<Block<'input>, Error>> {
    let admonition = reader.attempt(|reader| {
        read_structural_block_boundaries(reader, state, block_metadata)?;
        read_admonition(reader)
    });
    let content_start = reader.pos;
    let content = reader
        .attempt(|reader| {
            reader
                .absent(|reader| read_structural_block_boundaries(reader, state, block_metadata))?;
            read_verbatim_paragraph_content(reader)
        })
        .or_else(|| {
            reader.capture(|reader| {
                reader.skip(1, usize::MAX, |reader| {
                    reader
                        .attempt(|reader| {
                            reader.literal("[[")?;
                            reader.skip(0, usize::MAX, |reader| {
                                reader.absent(|reader| read_eol(reader))?;
                                reader.any()?;
                                Some(())
                            })?;
                            Some(())
                        })
                        .or_else(|| {
                            reader.attempt(|reader| {
                                // Only line starts and newlines need block-boundary lookahead.
                                // Stop at '[' to retain the anchor-line alternative above.
                                read_paragraph_text_run(reader, state, offset)
                            })
                        })
                        .or_else(|| {
                            reader.absent(|reader| {
                                reader
                                    .attempt(|reader| {
                                        reader.skip(2, usize::MAX, |reader| read_eol(reader))
                                    })
                                    .or_else(|| {
                                        reader.attempt(|reader| {
                                            reader
                                                .skip(0, usize::MAX, |reader| read_eol(reader))?;
                                            reader.absent(crate::cursor::Cursor::any)?;
                                            Some(())
                                        })
                                    })
                                    .or_else(|| {
                                        read_eol(reader)?;
                                        read_paragraph_line_boundary(
                                            reader,
                                            state,
                                            offset,
                                            parent_marker,
                                        )?;
                                        Some(())
                                    })
                            })?;
                            reader.any()?;
                            Some(())
                        })
                })
            })
        })?;
    let span_end = reader.pos;
    Some({
        let params = ParagraphParams {
            start,
            content_start,
            end: span_end,
            offset,
            content,
            admonition,
        };
        if let Some(builder) = direct
            && let Some(paragraph) = short_paragraph(state, block_metadata, builder, &params)
        {
            Ok(Block::Paragraph(paragraph))
        } else {
            build_paragraph(state, block_metadata, params)
        }
    })
}

fn read_admonition(reader: &mut Cursor<'_>) -> Option<(String, usize, usize)> {
    let span_start = reader.pos;
    let variant = reader.capture(|reader| {
        reader
            .literal("NOTE")
            .or_else(|| reader.literal("WARNING"))
            .or_else(|| reader.literal("TIP"))
            .or_else(|| reader.literal("IMPORTANT"))
            .or_else(|| reader.literal("CAUTION"))
    })?;
    reader.literal(": ")?;
    let span_end = reader.pos;
    Some((variant.to_string(), span_start, span_end))
}
