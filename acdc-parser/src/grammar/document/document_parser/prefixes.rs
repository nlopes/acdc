use super::{
    AttributeBlockForm, AttributeDeclaration, Block, BlockAttributeMode, BlockMetadataLine,
    BlockParsingMetadata, Comment, CommentKind, Cursor, Error, Location, MetadataComment,
    ParsedAttributeList, ParserState, SectionLevel, Substitution, TitleSlot, TitleSource,
    attributes::{read_anchor, read_attribute_list_content, read_raw_attributes_line},
    callouts::read_at_callout_list_item,
    delimited::{
        read_block_close_delim, read_block_open, read_comment_block_params, read_comment_delimiter,
        read_markdown_code_delimiter, read_table_delimiter, read_until_block_close,
    },
    descriptions::read_check_line_is_description_list,
    finish_block_parsing_metadata,
    list_markers::{read_at_list_item_start, read_attribute_or_anchor_line_match},
    macros::{read_media_block_ahead, read_thematic_break_marker},
    media_attributes_ahead, metadata_comment, parse_block_attribute_list, push_metadata_anchor,
    resolve_block_content_attributes, resolve_title, route_block_positions, select_heading_style,
    style_overrides_block_form,
    tokens::{read_comment_line, read_document_attribute_match, read_eol, read_period},
};

pub(super) fn read_block_metadata<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    parent_section_level: Option<SectionLevel>,
) -> Option<Result<BlockParsingMetadata<'input>, Error>> {
    read_block_metadata_with_title(reader, state, offset, parent_section_level, true)
}

// Headings display their own text, so ignore macros in preceding dot-titles.
pub(super) fn read_heading_metadata<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    parent_section_level: Option<SectionLevel>,
) -> Option<Result<BlockParsingMetadata<'input>, Error>> {
    read_block_metadata_with_title(reader, state, offset, parent_section_level, false)
}

#[expect(
    clippy::too_many_lines,
    reason = "keep alternatives in recognition order with their commit points"
)]
fn read_block_metadata_with_title<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    parent_section_level: Option<SectionLevel>,
    parse_title: bool,
) -> Option<Result<BlockParsingMetadata<'input>, Error>> {
    reader
        .attempt(|reader| {
            reader.absent(|reader| read_block_metadata_line_match(reader, state))?;
            reader.absent(|reader| read_media_block_ahead_true(reader, state))?;
            reader.absent(|reader| read_markdown_code_delimiter(reader))?;
            Some({
                let mut metadata = BlockParsingMetadata::new(state.options.compatibility_mode);
                if let Some(context) = crate::extensions::SourceContext::capture(state) {
                    metadata.metadata.source_context = Some(context);
                }
                metadata.parent_section_level = parent_section_level;
                metadata.hardbreaks = state.hardbreaks
                    && metadata
                        .substitutions
                        .enabled(Substitution::PostReplacements);
                Ok(metadata)
            })
        })
        .or_else(|| {
            let meta_start = reader.pos;
            let lines = read_block_metadata_lines(reader, state, offset)?;
            let block_start = reader.pos;
            let media_ahead = read_media_block_ahead(reader, state)?;
            let form = read_attribute_block_form(reader, state, offset)?;
            Some((|| {
                let mut attributes = ParsedAttributeList::default();
                let meta_end = lines.last().map_or(meta_start, |(_, end)| *end);

                for (line, _) in lines {
                    match line {
                        BlockMetadataLine::Anchor(value) => {
                            push_metadata_anchor(state, &mut attributes.metadata, value)?;
                        }
                        BlockMetadataLine::Attributes(raw) => {
                            let parsed = parse_block_attribute_list(
                                state,
                                raw.source,
                                raw.start,
                                BlockAttributeMode::Block,
                                offset,
                            )?;
                            attributes.merge(parsed, state.options.compatibility_mode);
                        }
                        BlockMetadataLine::DocumentAttribute(declaration, location) => {
                            if state.is_untitled_header_entry(location.absolute_start) {
                                state.apply_untitled_header_entry(&declaration, location);
                            } else if let Some(event) =
                                state.apply_document_attribute(&declaration, false, location)
                            {
                                attributes
                                    .metadata
                                    .push_prefix_event(Block::DocumentAttribute(event));
                            }
                        }
                        BlockMetadataLine::Comment(comment) => {
                            let comment = metadata_comment(state, comment)?;
                            attributes.metadata.push_prefix_event(comment);
                        }
                        BlockMetadataLine::Title { source, start, end } => {
                            attributes.title = Some(TitleSource::Dot { source, start, end });
                        }
                    }
                }
                let media_ahead = media_ahead
                    && !style_overrides_block_form(
                        state.options.compatibility_mode,
                        attributes.metadata.style.as_deref(),
                    );
                let media_attributes = if media_ahead {
                    media_attributes_ahead(state, block_start, offset)
                        .map(|raw| -> Result<_, Error> {
                            let parsed = parse_block_attribute_list(
                                state,
                                raw.source,
                                raw.start,
                                BlockAttributeMode::Macro,
                                offset,
                            )?;
                            attributes.title = parsed.title.or_else(|| attributes.title.take());
                            Ok(Box::new(parsed.metadata))
                        })
                        .transpose()?
                } else {
                    None
                };
                if parse_title {
                    if !media_ahead {
                        route_block_positions(state, &mut attributes, form);
                    }
                } else {
                    let style = attributes
                        .metadata
                        .style
                        .as_ref()
                        .map(|style| state.intern_text(style));
                    attributes.metadata.style = select_heading_style(
                        attributes
                            .metadata
                            .first_source
                            .as_ref()
                            .map(|source| source.source),
                        style,
                        state.options.compatibility_mode,
                    )
                    .map(Into::into);
                }
                let image_ahead = media_ahead
                    && state
                        .source_tail(block_start + offset)
                        .is_some_and(|tail| tail.starts_with("image::"));
                let style_alt = attributes.take_style_alt(state, form);
                let image_alt = resolve_block_content_attributes(
                    state,
                    &mut attributes,
                    media_attributes.as_deref(),
                    image_ahead,
                )?;
                attributes.metadata.alt_source = style_alt;
                // Titles use the completed metadata attributes, including entries
                // after the title line. Only the last authored title is displayed.
                let title = if let Some(source) = attributes.title.take().filter(|_| parse_title) {
                    match resolve_title(state, source, offset) {
                        Ok(title) => title,
                        Err(error) => {
                            state.add_warning(crate::Warning::new(
                                crate::WarningKind::ContentRecovery {
                                    message: format!(
                                        "failed to parse block title, skipping: {error:?}"
                                    )
                                    .into(),
                                },
                                error.location().cloned(),
                            ));
                            TitleSlot::default()
                        }
                    }
                } else {
                    TitleSlot::default()
                };
                if meta_start != meta_end {
                    attributes.metadata.location =
                        Some(state.create_block_location(meta_start, meta_end, offset));
                }
                let mut result =
                    finish_block_parsing_metadata(state, attributes, title, parent_section_level)?;
                result.media_attributes = media_attributes;
                result.image_alt = image_alt;
                Ok(result)
            })())
        })
}

// Comments carry metadata forward only after an authored metadata line.
fn read_block_metadata_lines<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
) -> Option<Vec<(BlockMetadataLine<'input>, usize)>> {
    reader
        .attempt(|reader| {
            reader.ahead(|reader| read_block_metadata_line_match(reader, state))?;
            reader.collect(0, usize::MAX, |reader| {
                let line = reader
                    .attempt(|reader| read_block_metadata_line(reader, state, offset))
                    .or_else(|| {
                        let comment = read_metadata_comment_line(reader, state, offset)?;
                        Some(BlockMetadataLine::Comment(comment))
                    })?;
                let end = reader.pos;
                reader.skip_newlines();
                Some((line, end))
            })
        })
        .or_else(|| Some(Vec::new()))
}

fn read_block_metadata_line<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
) -> Option<BlockMetadataLine<'input>> {
    reader
        .attempt(|reader| {
            reader.ahead(|reader| reader.character(|c| matches!(c, '['), "['[']"))?;
            let anchor = read_anchor(reader, state, offset)?;
            Some(BlockMetadataLine::Anchor(anchor))
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.ahead(|reader| reader.character(|c| matches!(c, '['), "['[']"))?;
                let attr = read_raw_attributes_line(reader, state)?;
                Some(BlockMetadataLine::Attributes(attr))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.ahead(|reader| reader.character(|c| matches!(c, ':'), "[':']"))?;
                let doc_attr = read_document_attribute_line(reader, state, offset)?;
                Some(BlockMetadataLine::DocumentAttribute(doc_attr.0, doc_attr.1))
            })
        })
        .or_else(|| {
            reader.ahead(|reader| reader.character(|c| matches!(c, '.'), "['.']"))?;
            read_title_line(reader)
        })
}

pub(super) fn read_metadata_comment_line<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
) -> Option<MetadataComment<'input>> {
    reader
        .attempt(|reader| {
            let start = reader.pos;
            reader.literal("//")?;
            reader.absent(|reader| reader.literal("/"))?;
            let content = reader.capture(|reader| {
                reader.until(0, "[^'\\n']", |bytes| memchr::memchr(b'\n', bytes))
            })?;
            let end = reader.pos;
            reader
                .attempt(|reader| read_eol(reader))
                .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
            Some(MetadataComment::Line(Comment {
                kind: CommentKind::Line,
                prefix_events: None,
                content: content.into(),
                location: state.create_location(start + offset, end + offset),
            }))
        })
        .or_else(|| {
            let start = reader.pos;
            let params = read_comment_block_params(reader, start, offset)?;
            Some(MetadataComment::Delimited(params))
        })
}

pub(super) fn read_block_metadata_sequence_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader.skip(0, usize::MAX, |reader| {
        read_block_metadata_line_match(reader, state)?;
        reader.skip_newlines();
        reader.skip(0, usize::MAX, |reader| {
            read_metadata_comment_match(reader)?;
            reader.skip_newlines();
            Some(())
        })?;
        Some(())
    })
}

pub(super) fn read_metadata_comment_match(reader: &mut Cursor<'_>) -> Option<()> {
    reader
        .attempt(|reader| read_comment_line(reader))
        .or_else(|| read_comment_block_match(reader))
}

// A delimited comment block, through its closing delimiter when present.
pub(super) fn read_comment_block_match(reader: &mut Cursor<'_>) -> Option<()> {
    let delimiter = read_comment_delimiter(reader)?;
    reader
        .attempt(|reader| read_eol(reader))
        .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
    read_until_block_close(reader, delimiter)?;
    reader.attempt(|reader| {
        read_eol(reader)?;
        reader.ahead(|reader| read_block_close_delim(reader, delimiter))?;
        Some(())
    });
    reader.attempt(|reader| read_block_close_delim(reader, delimiter));
    Some(())
}

// Reuse block-start rules before selected attributes can register inline content.
fn read_attribute_block_form<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
) -> Option<AttributeBlockForm<'input>> {
    reader
        .attempt(|reader| {
            reader.ahead(|reader| {
                let open = read_block_open(reader)?;
                reader
                    .attempt(|reader| read_eol(reader))
                    .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
                Some(AttributeBlockForm::Delimited(open.0, open.2))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.ahead(|reader| {
                    read_table_delimiter(reader)?;
                    reader
                        .attempt(|reader| read_eol(reader))
                        .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
                    Some(())
                })?;
                Some(AttributeBlockForm::Table)
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.ahead(|reader| {
                    reader
                        .attempt(|reader| read_media_block_ahead_true(reader, state))
                        .or_else(|| reader.attempt(|reader| read_at_list_item_start(reader)))
                        .or_else(|| reader.attempt(|reader| read_at_callout_list_item(reader)))
                        .or_else(|| {
                            reader.attempt(|reader| {
                                read_check_line_is_description_list(reader, state, offset)
                            })
                        })
                        .or_else(|| reader.attempt(|reader| read_toc_block_ahead(reader, state)))
                        .or_else(|| {
                            reader.attempt(|reader| {
                                reader.literal("<<<")?;
                                reader
                                    .skip(2, 2, |reader| reader.ahead(|reader| read_eol(reader)))?;
                                Some(())
                            })
                        })
                        .or_else(|| reader.literal("> "))
                        .or_else(|| read_thematic_break_marker(reader))
                })?;
                Some(AttributeBlockForm::NonParagraph)
            })
        })
        .or(Some(AttributeBlockForm::Paragraph))
}

pub(super) fn read_media_block_ahead_true<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader
        .literal("image::")
        .or_else(|| reader.literal("audio::"))
        .or_else(|| reader.literal("video::"))?;
    reader.until(1, "[^'[' | '\\n' | '\\r']", |bytes| {
        memchr::memchr3(b'[', b'\n', b'\r', bytes)
    })?;
    reader.literal("[")?;
    read_attribute_list_content(reader, state, BlockAttributeMode::Macro)?;
    read_block_macro_end(reader)?;
    Some(())
}

pub(super) fn read_toc_block_ahead<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader.literal("toc::")?;
    reader.literal("[")?;
    read_attribute_list_content(reader, state, BlockAttributeMode::Macro)?;
    read_block_macro_end(reader)?;
    Some(())
}

pub(super) fn read_block_macro_end(reader: &mut Cursor<'_>) -> Option<()> {
    reader.skip(0, usize::MAX, |reader| {
        reader.character(|c| matches!(c, ' ' | '\t' | '\r'), "[' ' | '\\t' | '\\r']")
    })?;
    reader.ahead(|reader| {
        reader
            .attempt(|reader| read_eol(reader))
            .or_else(|| reader.absent(crate::cursor::Cursor::any))
    })?;
    Some(())
}

// Match metadata in lookahead without expanding attributes or titles.
pub(super) fn read_block_metadata_line_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader
        .attempt(|reader| {
            reader.ahead(|reader| reader.character(|c| matches!(c, '['), "['[']"))?;
            read_attribute_or_anchor_line_match(reader, state)?;
            Some(())
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.ahead(|reader| reader.character(|c| matches!(c, ':'), "[':']"))?;
                read_document_attribute_match(reader, state)?;
                reader
                    .attempt(|reader| read_eol(reader))
                    .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
                Some(())
            })
        })
        .or_else(|| {
            reader.ahead(|reader| reader.character(|c| matches!(c, '.'), "['.']"))?;
            read_title_line_match(reader)?;
            Some(())
        })
}

pub(super) fn read_title_line_match(reader: &mut Cursor<'_>) -> Option<()> {
    read_period(reader)?;
    reader.absent(|reader| {
        reader.character(
            |c| matches!(c, ' ' | '\t' | '\n' | '\r' | '.'),
            "[' ' | '\\t' | '\\n' | '\\r' | '.']",
        )
    })?;
    reader.until(1, "[^'\\n']", |bytes| memchr::memchr(b'\n', bytes))?;
    reader
        .attempt(|reader| read_eol(reader))
        .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
    Some(())
}

fn read_title_line<'input>(reader: &mut Cursor<'input>) -> Option<BlockMetadataLine<'input>> {
    read_period(reader)?;
    let start = reader.pos;
    let title = reader.capture(|reader| {
        reader.absent(|reader| {
            reader.character(
                |c| matches!(c, ' ' | '\t' | '\n' | '\r' | '.'),
                "[' ' | '\\t' | '\\n' | '\\r' | '.']",
            )
        })?;
        reader.until(0, "[^'\\n']", |bytes| memchr::memchr(b'\n', bytes))?;
        Some(())
    })?;
    let end = reader.pos;
    read_eol(reader)?;
    Some({
        tracing::debug!(start, end, "Found title line in block metadata");
        BlockMetadataLine::Title {
            source: title,
            start,
            end,
        }
    })
}

// A document attribute line in block metadata context
// This allows document attributes to be set between block attributes and the block content
// Uses the same parsing logic as document attributes in the header
fn read_document_attribute_line<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
) -> Option<(AttributeDeclaration<'input>, Location)> {
    let start = reader.pos;
    let attr = read_document_attribute_match(reader, state)?;
    let end = reader.pos;
    read_eol(reader)?;
    Some({
        tracing::debug!("Found document attribute in block metadata");
        (attr, state.create_block_location(start, end, offset))
    })
}
