use super::{
    AcceptedBlock, Block, BlockContext, BlockParsingMetadata, Comment, CommentKind,
    ConstructionMode, Cursor, Direct, DiscreteHeading, DocumentAttribute, Error, HeadingTitle,
    ParsedSectionHeader, ParserState, Section, SectionKind, SectionLevel, Warning, WarningKind,
    apply_leveloffset, assign_block_caption, attach_heading_anchor, build_delimited_block,
    delimited::{read_comment_block, read_generic_delimited_params, read_table_block},
    descriptions::read_check_line_is_description_list,
    expected_child_level,
    headers::read_setext_title_text,
    heading_reference_text, is_book_doctype,
    lines::read_recursive_construction,
    list_markers::read_excessive_list_item,
    macros::{
        read_audio, read_extension_macro, read_image, read_list, read_page_break,
        read_thematic_break, read_toc, read_video,
    },
    metadata_marks_discrete_heading,
    paragraphs::{
        read_markdown_blockquote, read_paragraph_with_list_boundary, read_quoted_paragraph,
        read_styled_verbatim_paragraph,
    },
    parse_heading_title,
    prefixes::{read_block_metadata, read_block_metadata_sequence_match, read_heading_metadata},
    read_blocks, read_comment_line_prefix, read_compact_blocks, register_section_header, section,
    setext, title_looks_like_description_list,
    tokens::{read_comment, read_document_attribute_match, read_eol, read_whitespace},
};

// Consume a block comment as a whole so its contents cannot become
// header attributes, author information or revision information.
pub(super) fn read_header_comment<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader.attempt(|reader| read_comment(reader)).or_else(|| {
        let start = reader.pos;
        let result = read_comment_block(
            reader,
            state,
            start,
            0,
            &BlockParsingMetadata::new(state.options.compatibility_mode),
        )?;
        reader.check(result.map(|_| ()).map_err(|_| "invalid header comment"))
    })
}

// Like `comment_line_block` but leaves the trailing newline unconsumed
// (lookahead instead of consume). Used in list continuations so that a
// `+` continuation following the comment can still match, since
// continuation markers expect a leading newline before the `+`.
pub(super) fn read_comment_line_block_keep_eol<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
) -> Option<Result<Block<'input>, Error>> {
    let span_start = reader.pos;
    read_comment_line_prefix(reader)?;
    let content = reader
        .capture(|reader| reader.until(0, "[^'\\n']", |bytes| memchr::memchr(b'\n', bytes)))?;
    let end = reader.pos;
    reader.ahead(|reader| {
        reader
            .attempt(|reader| read_eol(reader))
            .or_else(|| reader.absent(crate::cursor::Cursor::any))
    })?;
    Some({
        Ok(Block::Comment(Comment {
            kind: CommentKind::Line,
            prefix_events: None,
            content: content.into(),
            location: state.create_location(span_start + offset, end + offset),
        }))
    })
}

// Check if the upcoming content is a section at same or higher level (which
// should not be parsed as content)
//
// This rule skips optional metadata (anchors, attributes, etc.) before checking
// the section level, so that `[[anchor]]\n== Section` is correctly identified as
// a sibling section.
//
// Checks both ATX-style (= or #) and setext-style (underlined) sections.
pub(super) fn read_same_or_higher_level_section<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    parent_section_level: Option<SectionLevel>,
) -> Option<()> {
    read_check_section_blocks(reader, state)?;
    reader.absent(|reader| read_document_attribute_match(reader, state))?;
    {
        let metadata =
            reader.capture(|reader| read_block_metadata_sequence_match(reader, state))?;
        reader.check(if metadata_marks_discrete_heading(metadata, state) {
            Err("discrete heading belongs to its parent")
        } else {
            Ok(())
        })
    }?;
    reader
        .attempt(|reader| {
            // ATX-style section check - require whitespace after marker to avoid matching
            // description list items like `#term::` as sections
            let level = read_section_level(reader, state, offset, parent_section_level)?;
            reader.ahead(|reader| read_whitespace(reader))?;
            reader.check({
                if let Some(parent_level) = parent_section_level {
                    let upcoming_level = level.1 + 1; // Convert to 1-based
                    if upcoming_level <= parent_level {
                        Ok(()) // This IS a same or higher level section
                    } else {
                        Err("not a same or higher level section")
                    }
                } else {
                    Err("no parent section level to compare")
                }
            })
        })
        .or_else(|| {
            // Setext-style section check (title followed by underline)
            reader
                .ahead(|reader| read_setext_section_lookahead(reader, state, parent_section_level))
        })?;
    Some(())
}

// Lookahead rule to detect setext sections at same or higher level.
// Used by same_or_higher_level_section to properly terminate sections.
// Excludes description list items (e.g., `term:: content`) which would otherwise
// match as setext titles.
fn read_setext_section_lookahead<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    parent_section_level: Option<SectionLevel>,
) -> Option<()> {
    let title = read_setext_title_text(reader, state)?;
    read_eol(reader)?;
    let underline = reader.capture(|reader| {
        reader.skip(1, usize::MAX, |reader| {
            reader.character(
                |c| matches!(c, '-' | '~' | '^' | '+'),
                "['-' | '~' | '^' | '+']",
            )
        })
    })?;
    reader.ahead(|reader| {
        reader
            .attempt(|reader| read_eol(reader))
            .or_else(|| reader.absent(crate::cursor::Cursor::any))
    })?;
    reader.check((|| {
        if title_looks_like_description_list(title) {
            return Err("title looks like a description list item");
        }
        if !setext::is_enabled(state.options.compatibility_mode) {
            return Err("setext mode not enabled");
        }

        let title_width = title.trim().chars().count();
        let underline_width = underline.chars().count();
        if !setext::width_ok(title_width, underline_width) {
            return Err("underline width out of tolerance");
        }

        let underline_char = underline.chars().next().ok_or("empty underline")?;
        let level = setext::char_to_level(underline_char).ok_or("invalid setext char")?;

        // Level 0 (=) is document title, not section — unless doctype is book (parts)
        if level == 0 && !is_book_doctype(&state.document_attributes) {
            return Err("not a section, seems like you're trying to define a document title");
        }

        if let Some(parent_level) = parent_section_level {
            if level < parent_level {
                Ok(()) // This IS a same or higher level setext section
            } else {
                Err("not a same or higher level section")
            }
        } else {
            Err("no parent section level to compare")
        }
    })())
}

// Marker-only lines can close inline formatting. Require a separator and
// title before recognizing a heading or consuming heading metadata.
pub(super) fn read_atx_heading_prefix(reader: &mut Cursor<'_>) -> Option<()> {
    reader.skip(1, 6, |reader| {
        reader.literal("=").or_else(|| reader.literal("#"))
    })?;
    reader.skip(1, usize::MAX, |reader| read_whitespace(reader))?;
    reader.absent(|reader| read_eol(reader))?;
    reader.ahead(crate::cursor::Cursor::any)?;
    Some(())
}

// Recognize heading syntax before metadata can register title macros.
pub(super) fn read_atx_heading_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    read_block_metadata_sequence_match(reader, state)?;
    read_atx_heading_prefix(reader)?;
    Some(())
}

pub(super) fn read_discrete_header<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
) -> Option<Result<Block<'input>, Error>> {
    let span_start = reader.pos;
    reader.ahead(|reader| read_atx_heading_match(reader, state))?;
    let block_metadata = {
        let bm = read_heading_metadata(reader, state, offset, None)?;
        reader.check((|| {
            let bm = bm.map_err(|_| {
                tracing::error!("error parsing block metadata in discrete_header");
                "block metadata parse error"
            })?;
            // Backtrack to the regular `section` rule unless the attribute line
            // actually marks this as a discrete heading; a discrete heading is
            // exempt from section-level sequencing, so it must not reach `section`.
            if !bm.discrete {
                return Err("not a discrete heading");
            }
            Ok(bm)
        })())
    }?;
    let section_level = read_section_level(reader, state, offset, None)?;
    read_whitespace(reader)?;
    let title_start = reader.pos;
    let title = read_section_title(reader, state, offset, &block_metadata)?;
    let title_end = reader.pos;
    reader.ahead(|reader| {
        reader
            .attempt(|reader| reader.skip(1, 2, |reader| read_eol(reader)))
            .or_else(|| reader.absent(crate::cursor::Cursor::any))
    })?;
    let span_end = reader.pos;
    Some((|| {
        let HeadingTitle {
            title,
            natural,
            anchor,
        } = title?;
        tracing::debug!(title_start, title_end, "parsing discrete header block");

        let level = section_level.1;
        // `span_end` lands at title_end here because the trailing `&(...)` is a
        // zero-width lookahead.
        let location = state.create_block_location(span_start, span_end, offset);

        // `float` is a legacy alias for the `discrete` block style (older
        // AsciiDoc called these "floating titles"). Surface its use so authors
        // can migrate to `discrete`. Only the style form reaches this rule.
        if block_metadata.metadata.style.as_deref() == Some("float") {
            let warning_location = state.create_error_source_location(
                state.create_block_location(span_start, span_end, offset),
            );
            state.add_warning(Warning::new(
                WarningKind::LegacyFloatDiscreteHeading,
                Some(warning_location),
            ));
        }

        let id_settings =
            section::SectionIdSettings::from_attributes(state.arena, &state.document_attributes);
        let reference_text =
            heading_reference_text(state, &block_metadata.metadata, anchor.as_ref(), natural);
        let mut metadata = block_metadata.metadata;
        attach_heading_anchor(&mut metadata, anchor);
        let mut heading = DiscreteHeading::parsed(metadata, title, level, id_settings, location);
        heading.reference_text = Some(reference_text);
        Ok(Block::DiscreteHeading(Box::new(heading)))
    })())
}

pub(super) fn read_document_attribute_block<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
) -> Option<Result<Block<'input>, Error>> {
    let span_start = reader.pos;
    let att = read_document_attribute_match(reader, state)?;
    let span_end = reader.pos;
    Some({
        let name = att.attribute_name(state.options.compatibility_mode);
        let location = state.create_block_location(span_start, span_end, offset);
        let event = state
            .apply_document_attribute(&att, false, location.clone())
            .unwrap_or_else(|| DocumentAttribute::rejected(name, location));
        Ok(Block::DocumentAttribute(event))
    })
}

#[expect(
    clippy::too_many_lines,
    reason = "keep alternatives in recognition order with their commit points"
)]
pub(super) fn read_section<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    parent_section_level: Option<SectionLevel>,
    direct_parent_section_kind: Option<SectionKind>,
    mode: ConstructionMode,
    direct: Option<&Direct<'input>>,
) -> Option<Result<Block<'input>, Error>> {
    let span_start = reader.pos;
    read_check_section_blocks(reader, state)?;
    reader.ahead(|reader| read_atx_heading_match(reader, state))?;
    let block_metadata = {
        let bm = read_heading_metadata(reader, state, offset, parent_section_level)?;
        reader.check({
            bm.map_err(|_| {
                tracing::error!("error parsing block metadata in section");
                "block metadata parse error"
            })
        })
    }?;
    let section_level_start = reader.pos;
    let section_level = read_section_level(reader, state, offset, parent_section_level)?;
    let section_level_end = reader.pos;
    read_whitespace(reader)?;
    let section_header = {
        let title = read_section_title(reader, state, offset, &block_metadata)?;
        let title_end = reader.pos;
        reader.ahead(|reader| {
            reader
                .attempt(|reader| reader.skip(1, 2, |reader| read_eol(reader)))
                .or_else(|| reader.absent(crate::cursor::Cursor::any))
        })?;
        Some((|| {
            let location = state.create_block_location(section_level_start, title_end, offset);
            Ok::<ParsedSectionHeader<'input>, Error>(register_section_header(
                state,
                &block_metadata,
                title?,
                section_level.1,
                location,
                direct_parent_section_kind,
            ))
        })())
    }?;
    let content = reader.attempt(|reader| {
        read_section_content(
            reader,
            state,
            mode,
            direct,
            offset,
            Some(expected_child_level(
                section_level.1,
                SectionKind::from_style(block_metadata.metadata.style.as_deref()),
                is_book_doctype(&state.document_attributes),
            )),
            Some(SectionKind::from_style(
                block_metadata.metadata.style.as_deref(),
            )),
        )
    });
    let span_end = reader.pos;
    Some((|| {
        let ParsedSectionHeader {
            title,
            anchor,
            numbering,
            reference_text,
            id_settings,
            heading_location,
        } = section_header?;
        tracing::debug!(offset, "parsing section block");

        if let Some(parent_level) = parent_section_level {
            if section_level.1 < parent_level || section_level.1 > 5 {
                return Err(Error(crate::error::Detail::NestedSectionLevelMismatch(
                    Box::new(
                        state.create_error_source_location(state.create_block_location(
                            section_level_start,
                            section_level_end,
                            offset,
                        )),
                    ),
                    section_level.1 + 1,
                    parent_level + 1,
                )));
            }
            // A section that skips a level (deeper than one below its parent)
            // is "out of sequence". asciidoctor warns but still renders it at
            // its literal level rather than aborting, so we do the same.
            if section_level.1 > parent_level {
                let heading =
                    state.create_block_location(section_level_start, section_level_end, offset);
                // Key by the preprocessed offset that `heading_location` also uses;
                // the reported location is remapped to the original source.
                let start = heading.absolute_start;
                let location = state.create_error_source_location(heading);
                let warning = Warning::new(
                    WarningKind::SectionLevelOutOfSequence {
                        expected: parent_level,
                        got: section_level.1,
                    },
                    Some(location),
                );
                if mode == ConstructionMode::Ordered {
                    state.defer_section_warning(start, warning);
                } else {
                    state.add_warning(warning);
                }
            }
        }

        let level = section_level.1;
        let location = state.create_block_location(span_start, span_end, offset);

        // Classify the section before the post-parse numbering pass applies
        // special-section rules to the complete section tree.
        let kind = SectionKind::from_style(block_metadata.metadata.style.as_deref());

        let mut metadata = block_metadata.metadata;
        attach_heading_anchor(&mut metadata, anchor);
        let mut section = Section::parsed(
            metadata,
            title,
            level,
            content.unwrap_or(Ok(Vec::new()))?,
            kind,
            numbering,
            location,
        );
        section.reference_text = Some(reference_text);
        section.set_id_settings(id_settings);
        section.heading_location = heading_location;
        Ok(Block::Section(Box::new(section)))
    })())
}

// Setext-style section header: Title underlined with `-`, `~`, `^`, or `+`
//
// ```text
// Section Title
// -------------
// ```
//
// The underline character determines the section level:
// - `-` = Level 1
// - `~` = Level 2
// - `^` = Level 3
// - `+` = Level 4
//
// The underline must be within one character of the title width.
// Recognized in Asciidoctor mode.
// Parse a setext section level from the underline character.
// Returns the level (1-4) corresponding to -, ~, ^, +
pub(super) fn read_setext_section_level<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    title_width: usize,
    parent_section_level: Option<SectionLevel>,
) -> Option<u8> {
    let underline = reader.capture(|reader| {
        reader.skip(1, usize::MAX, |reader| {
            reader.character(
                |c| matches!(c, '-' | '~' | '^' | '+'),
                "['-' | '~' | '^' | '+']",
            )
        })
    })?;
    reader.ahead(|reader| {
        reader
            .attempt(|reader| read_eol(reader))
            .or_else(|| reader.absent(crate::cursor::Cursor::any))
    })?;
    reader.check((|| {
        if !setext::is_enabled(state.options.compatibility_mode) {
            return Err("setext mode not enabled");
        }

        let underline_width = underline.chars().count();

        if !setext::width_ok(title_width, underline_width) {
            return Err("underline width out of tolerance");
        }

        let underline_char = underline.chars().next().ok_or("empty underline")?;
        let level =
            setext::char_to_level(underline_char).ok_or("invalid setext underline character")?;

        // Document title (level 0) uses =, not allowed here — unless doctype is book (parts)
        if level == 0 && !is_book_doctype(&state.document_attributes) {
            return Err("use = underline for document title, not section");
        }

        if let Some(parent_level) = parent_section_level
            && (level < parent_level || level > parent_level + 1 || level > 5)
        {
            return Err("section level mismatch with parent");
        }

        Ok(level)
    })())
}

fn read_setext_section_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    parent_section_level: Option<SectionLevel>,
) -> Option<()> {
    read_block_metadata_sequence_match(reader, state)?;
    let title = read_setext_title_text(reader, state)?;
    read_eol(reader)?;
    read_setext_section_level(
        reader,
        state,
        title.trim().chars().count(),
        parent_section_level,
    )?;
    Some(())
}

// Parse a setext-style section (title followed by underline).
// Excludes description list items (e.g., `term:: content`) which would otherwise
// match as setext titles.
pub(super) fn read_section_setext<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    parent_section_level: Option<SectionLevel>,
    direct_parent_section_kind: Option<SectionKind>,
    mode: ConstructionMode,
    direct: Option<&Direct<'input>>,
) -> Option<Result<Block<'input>, Error>> {
    let span_start = reader.pos;
    read_check_section_blocks(reader, state)?;
    reader.absent(|reader| read_check_line_is_description_list(reader, state, offset))?;
    reader.ahead(|reader| read_setext_section_match(reader, state, parent_section_level))?;
    let block_metadata = {
        let bm = read_heading_metadata(reader, state, offset, parent_section_level)?;
        reader.check({
            bm.map_err(|_| {
                tracing::error!("error parsing block metadata in section_setext");
                "block metadata parse error"
            })
        })
    }?;
    let title_start = reader.pos;
    let title = read_setext_title_text(reader, state)?;
    let title_end = reader.pos;
    read_eol(reader)?;
    let setext_level = read_setext_section_level(
        reader,
        state,
        title.trim().chars().count(),
        parent_section_level,
    )?;
    let section_header = {
        Some((|| {
            let title = parse_heading_title(state, &block_metadata, title, title_start, offset)?;
            let location = state.create_block_location(title_start, title_end, offset);
            Ok::<ParsedSectionHeader<'input>, Error>(register_section_header(
                state,
                &block_metadata,
                title,
                setext_level,
                location,
                direct_parent_section_kind,
            ))
        })())
    }?;
    let content = reader.attempt(|reader| {
        read_section_content(
            reader,
            state,
            mode,
            direct,
            offset,
            Some(expected_child_level(
                setext_level,
                SectionKind::from_style(block_metadata.metadata.style.as_deref()),
                is_book_doctype(&state.document_attributes),
            )),
            Some(SectionKind::from_style(
                block_metadata.metadata.style.as_deref(),
            )),
        )
    });
    let span_end = reader.pos;
    Some((|| {
        let ParsedSectionHeader {
            title,
            anchor,
            numbering,
            reference_text,
            id_settings,
            heading_location,
        } = section_header?;
        let location = state.create_block_location(span_start, span_end, offset);

        // Classify the section by its style (see the ATX section rule).
        let kind = SectionKind::from_style(block_metadata.metadata.style.as_deref());

        let mut metadata = block_metadata.metadata;
        attach_heading_anchor(&mut metadata, anchor);
        let mut section = Section::parsed(
            metadata,
            title,
            setext_level,
            content.unwrap_or(Ok(Vec::new()))?,
            kind,
            numbering,
            location,
        );
        section.reference_text = Some(reference_text);
        section.set_id_settings(id_settings);
        section.heading_location = heading_location;
        Ok(Block::Section(Box::new(section)))
    })())
}

fn read_check_section_blocks<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader.check(
        (state.block_context == BlockContext::Document)
            .then_some(())
            .ok_or("section blocks are not allowed in compound content"),
    )
}

pub(super) fn read_section_level<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    _parent_section_level: Option<SectionLevel>,
) -> Option<(&'input str, SectionLevel)> {
    let span_start = reader.pos;
    let level = reader.capture(|reader| {
        reader.skip(1, 6, |reader| {
            reader.literal("=").or_else(|| reader.literal("#"))
        })
    })?;
    Some({
        let base_level: SectionLevel = level.len().try_into().unwrap_or(1) - 1;
        let byte_offset = state.document_offset(span_start + offset);
        (
            level,
            apply_leveloffset(
                base_level,
                byte_offset,
                &state.leveloffset_ranges,
                &state.document_attributes,
            ),
        )
    })
}

pub(super) fn read_at_line_start<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
) -> Option<()> {
    let pos = reader.pos;
    reader.check((|| {
        let absolute_pos = pos + offset;
        let at_line_start = absolute_pos == 0 || {
            let prev_byte_pos = absolute_pos.saturating_sub(1);
            state.source_byte(prev_byte_pos).is_some_and(|b| b == b'\n')
        };

        if !at_line_start {
            return Err("expected line start");
        }

        Ok(())
    })())
}

// An anchor that ends the line becomes the heading's ID.
fn read_section_title<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
) -> Option<Result<HeadingTitle<'input>, Error>> {
    let span_start = reader.pos;
    let title = reader
        .capture(|reader| reader.until(0, "[^'\\n']", |bytes| memchr::memchr(b'\n', bytes)))?;
    let span_end = reader.pos;
    Some({
        tracing::debug!(
            title_start = span_start,
            title_end = span_end,
            "Found section title"
        );
        parse_heading_title(state, block_metadata, title, span_start, offset)
    })
}

fn read_direct_storage<'input, 'a>(
    reader: &mut Cursor<'input>,
    direct: Option<&'a Direct<'input>>,
) -> Option<&'a Direct<'input>> {
    reader.scan(|_, pos| direct.map(|builder| (pos, builder)))
}

fn read_section_content<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    mode: ConstructionMode,
    direct: Option<&Direct<'input>>,
    offset: usize,
    parent_section_level: Option<SectionLevel>,
    direct_parent_section_kind: Option<SectionKind>,
) -> Option<Result<Vec<Block<'input>>, Error>> {
    reader
        .attempt(|reader| {
            let builder = read_direct_storage(reader, direct)?;
            Some(read_compact_blocks(
                reader,
                state,
                builder,
                offset,
                parent_section_level,
                direct_parent_section_kind,
            ))
        })
        .or_else(|| {
            reader.attempt(|reader| {
                read_recursive_construction(reader, mode)?;
                read_blocks(
                    reader,
                    state,
                    offset,
                    parent_section_level,
                    direct_parent_section_kind,
                )
            })
        })
        .or_else(|| Some(Ok(vec![])))
}

#[expect(
    clippy::too_many_lines,
    reason = "keep alternatives in recognition order with their commit points"
)]
pub(super) fn read_block_generic<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    parent_section_level: Option<SectionLevel>,
    direct: Option<&Direct<'input>>,
) -> Option<Result<Block<'input>, Error>> {
    let start = reader.pos;
    let block_metadata = {
        let metadata = read_block_metadata(reader, state, offset, parent_section_level)?;
        reader.check({
            metadata.map_err(|_| {
                tracing::error!("error parsing block metadata in block_generic");
                "block metadata parse error"
            })
        })
    }?;
    let accepted = reader
        .attempt(|reader| {
            let params = read_generic_delimited_params(reader, start, offset)?;
            Some(AcceptedBlock::Delimited(params))
        })
        .or_else(|| {
            let block = reader
                .attempt(|reader| {
                    read_table_block(reader, state, start, offset, &block_metadata, direct)
                })
                .or_else(|| {
                    reader.attempt(|reader| {
                        read_styled_verbatim_paragraph(
                            reader,
                            state,
                            start,
                            offset,
                            &block_metadata,
                        )
                    })
                })
                .or_else(|| {
                    reader.attempt(|reader| {
                        read_excessive_list_item(reader, state, start, offset, &block_metadata)
                    })
                })
                .or_else(|| {
                    reader.attempt(|reader| {
                        read_extension_macro(reader, state, start, offset, &block_metadata)
                    })
                })
                .or_else(|| {
                    reader
                        .attempt(|reader| read_image(reader, state, start, offset, &block_metadata))
                })
                .or_else(|| {
                    reader
                        .attempt(|reader| read_audio(reader, state, start, offset, &block_metadata))
                })
                .or_else(|| {
                    reader
                        .attempt(|reader| read_video(reader, state, start, offset, &block_metadata))
                })
                .or_else(|| {
                    reader.attempt(|reader| read_toc(reader, state, start, offset, &block_metadata))
                })
                .or_else(|| {
                    reader.attempt(|reader| {
                        read_thematic_break(reader, state, start, offset, &block_metadata)
                    })
                })
                .or_else(|| {
                    reader.attempt(|reader| {
                        read_page_break(reader, state, start, offset, &block_metadata)
                    })
                })
                .or_else(|| {
                    reader.attempt(|reader| {
                        read_list(reader, state, start, offset, &block_metadata, direct)
                    })
                })
                .or_else(|| {
                    reader.attempt(|reader| {
                        read_quoted_paragraph(reader, state, start, offset, &block_metadata)
                    })
                })
                .or_else(|| {
                    reader.attempt(|reader| {
                        read_markdown_blockquote(reader, state, start, offset, &block_metadata)
                    })
                })
                .or_else(|| {
                    read_paragraph_with_list_boundary(
                        reader,
                        state,
                        start,
                        offset,
                        &block_metadata,
                        None,
                        direct,
                    )
                })?;
            Some(AcceptedBlock::Ready(block))
        })?;
    Some((|| {
        let mut block = match accepted {
            AcceptedBlock::Delimited(params) => {
                build_delimited_block(state, block_metadata, &params)?
            }
            AcceptedBlock::Ready(block) => block?,
        };
        assign_block_caption(state, &mut block);
        Ok(block)
    })())
}
