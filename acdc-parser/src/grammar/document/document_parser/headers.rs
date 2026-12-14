use super::{
    AttributeDeclaration, AttributeOrAnchorLine, Author, BlockAttributeMode, BlockMetadata,
    BlockParsingMetadata, Content, Cow, Cursor, DocumentAttributes, Error, Header,
    IgnoredRevisionFields, ManpageNameSection, ParsedHeader, ParserState, PositionWithOffset,
    Range, Rc, RevisionInfo, TitleSlot, UntitledHeaderEntries, Warning, WarningKind,
    attributes::{
        read_anchor, read_attribute_list_content, read_attributes_line, read_empty_list_separator,
        read_open_square_bracket,
    },
    authors, derive_author_attrs, derive_manpage_header_attrs, derive_name_section_attrs,
    header_span,
    headings::{
        read_atx_heading_prefix, read_header_comment, read_section_level, read_setext_section_level,
    },
    is_manpage_doctype,
    list_markers::{read_attribute_or_anchor_line_match, read_block_attribute_start},
    merge_header_metadata,
    prefixes::{
        read_block_metadata_line_match, read_comment_block_match, read_metadata_comment_match,
        read_title_line_match,
    },
    prepare_manpage_name_attributes, process_inlines, process_revision_info, register_author_attrs,
    revision, setext, title_looks_like_description_list,
    tokens::{read_comment, read_digits, read_document_attribute_match, read_eol, read_whitespace},
};

// Header entries among the first block's metadata are applied by the body.
// Defer the snapshot until those entries have been processed.
pub(super) fn read_header_attribute_snapshot<'input>(
    state: &mut ParserState<'input>,
) -> Option<DocumentAttributes<'input>> {
    if state.untitled_header_entries.is_some() {
        None
    } else {
        crate::document_attribute::normalize_toc_attributes(Rc::make_mut(
            &mut state.document_attributes,
        ));
        Some(DocumentAttributes::clone(&state.document_attributes))
    }
}

pub(super) fn read_prepare_manpage_front_matter<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader
        .attempt(|reader| {
            read_manpage_name_section_required(reader, state)?;
            let section = reader.ahead(|reader| read_manpage_name_section(reader, state))?;
            {
                prepare_manpage_name_attributes(state, Some(section));

                Some(())
            }
        })
        .or_else(|| {
            prepare_manpage_name_attributes(state, None);

            Some(())
        })
}

fn read_manpage_name_section_required<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader.check({
        if is_manpage_doctype(&state.document_attributes)
            && !(state.document_attributes.text("manname").is_some()
                && state.document_attributes.text("manpurpose").is_some())
        {
            Ok(())
        } else {
            Err("manpage name section is not required")
        }
    })
}

// The first manpage section supplies header attributes. Inspect it without
// consuming it so the regular block grammar still builds the AST.
fn read_manpage_name_section<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<ManpageNameSection<'input>> {
    reader.skip_newlines();
    let metadata_attributes = reader.collect(0, usize::MAX, |reader| {
        let attribute = read_manpage_name_metadata(reader, state)?;
        reader.skip_newlines();
        Some(attribute)
    })?;
    let title = read_manpage_level_one_title(reader, state)?;
    reader.skip_newlines();
    let lines = reader.collect(1, usize::MAX, |reader| read_manpage_name_body_line(reader))?;
    reader.check({
        derive_name_section_attrs(lines)
            .map(|attributes| ManpageNameSection {
                title,
                attributes,
                metadata_attributes: metadata_attributes.into_iter().flatten().collect(),
            })
            .ok_or("non-conforming manpage name section body")
    })
}

fn read_manpage_level_one_title<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<&'input str> {
    reader
        .attempt(|reader| {
            let level = read_section_level(reader, state, 0, None)?;
            reader.skip(1, usize::MAX, |reader| read_whitespace(reader))?;
            let title = reader.capture(|reader| {
                reader.until(1, "[^'\\n']", |bytes| memchr::memchr(b'\n', bytes))
            })?;
            reader
                .attempt(|reader| read_eol(reader))
                .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
            reader.check({
                (level.1 == 1)
                    .then_some(title.trim())
                    .ok_or("not a level-one manpage name section")
            })
        })
        .or_else(|| {
            let title = read_setext_title_text(reader, state)?;
            read_eol(reader)?;
            let level =
                read_setext_section_level(reader, state, title.trim().chars().count(), None)?;
            reader.check({
                (level == 1 && !title_looks_like_description_list(title))
                    .then_some(title.trim())
                    .ok_or("not a level-one Setext manpage name section")
            })
        })
}

#[expect(
    clippy::option_option,
    reason = "distinguish a failed match from a match with no value"
)]
fn read_manpage_name_metadata<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<Option<AttributeDeclaration<'input>>> {
    reader
        .attempt(|reader| {
            read_manpage_comment_block(reader)?;
            Some(None)
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.literal("//")?;
                reader.absent(|reader| reader.literal("/"))?;
                reader.until(0, "[^'\\n']", |bytes| memchr::memchr(b'\n', bytes))?;
                reader
                    .attempt(|reader| read_eol(reader))
                    .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
                Some(None)
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.literal("[[")?;
                reader.skip(1, usize::MAX, |reader| {
                    reader.absent(|reader| reader.literal("]]"))?;
                    reader.character(|c| !matches!(c, '\n'), "[^'\\n']")?;
                    Some(())
                })?;
                reader.literal("]]")?;
                reader
                    .attempt(|reader| read_eol(reader))
                    .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
                Some(None)
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.absent(|reader| read_empty_list_separator(reader))?;
                read_block_attribute_start(reader, state)?;
                read_open_square_bracket(reader)?;
                read_attribute_list_content(reader, state, BlockAttributeMode::Block)?;
                reader
                    .attempt(|reader| read_eol(reader))
                    .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
                Some(None)
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.literal(".")?;
                reader.absent(|reader| {
                    reader.character(
                        |c| matches!(c, ' ' | '\t' | '\n' | '\r' | '.'),
                        "[' ' | '\\t' | '\\n' | '\\r' | '.']",
                    )
                })?;
                reader.until(0, "[^'\\n']", |bytes| memchr::memchr(b'\n', bytes))?;
                reader
                    .attempt(|reader| read_eol(reader))
                    .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
                Some(None)
            })
        })
        .or_else(|| {
            let attribute = read_document_attribute_match(reader, state)?;
            reader
                .attempt(|reader| read_eol(reader))
                .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
            Some(Some(attribute))
        })
}

fn read_manpage_comment_block(reader: &mut Cursor<'_>) -> Option<()> {
    let delimiter = reader.capture(|reader| {
        reader.skip(4, usize::MAX, |reader| {
            reader.character(|c| matches!(c, '/'), "['/']")
        })
    })?;
    read_eol(reader)?;
    reader.skip(0, usize::MAX, |reader| {
        reader.absent(|reader| read_manpage_comment_delimiter(reader, delimiter))?;
        reader.until(0, "[^'\\n']", |bytes| memchr::memchr(b'\n', bytes))?;
        read_eol(reader)?;
        Some(())
    })?;
    read_manpage_comment_delimiter(reader, delimiter)?;
    Some(())
}

fn read_manpage_comment_delimiter(reader: &mut Cursor<'_>, delimiter: &str) -> Option<()> {
    let candidate = reader.capture(|reader| {
        reader.skip(4, usize::MAX, |reader| {
            reader.character(|c| matches!(c, '/'), "['/']")
        })
    })?;
    reader
        .attempt(|reader| read_eol(reader))
        .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
    reader.check({
        (candidate == delimiter)
            .then_some(())
            .ok_or("not the matching comment delimiter")
    })
}

#[expect(
    clippy::option_option,
    reason = "distinguish a failed match from a match with no value"
)]
fn read_manpage_name_body_line<'input>(reader: &mut Cursor<'input>) -> Option<Option<&'input str>> {
    reader
        .attempt(|reader| {
            reader.literal("//")?;
            reader.absent(|reader| reader.literal("/"))?;
            reader.until(0, "[^'\\n']", |bytes| memchr::memchr(b'\n', bytes))?;
            reader
                .attempt(|reader| read_eol(reader))
                .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
            Some(None)
        })
        .or_else(|| {
            let line = reader.capture(|reader| {
                reader.until(1, "[^'\\n']", |bytes| memchr::memchr(b'\n', bytes))
            })?;
            reader
                .attempt(|reader| read_eol(reader))
                .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
            Some(Some(line))
        })
}

pub(super) fn read_header<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<Result<ParsedHeader<'input>, Error>> {
    let start = reader.pos;
    let leading_end = read_header_leading_lines(reader, state)?;
    let metadata = read_header_metadata(reader, state)?;
    let titled = reader.attempt(|reader| {
        let title_authors = read_title_authors(reader, state)?;
        reader.skip(0, usize::MAX, |reader| {
            read_eol(reader)?;
            reader
                .attempt(|reader| read_document_attribute(reader, state))
                .or_else(|| read_header_comment(reader, state))?;
            Some(())
        })?;
        let end = reader.pos;
        Some((title_authors, end))
    });
    let entries = read_untitled_header_entries(reader, state, titled.is_none())?;
    reader
        .attempt(|reader| reader.skip(0, 2, |reader| read_eol(reader)))
        .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
    Some((|| {
        if let Some(((title, subtitle, authors), end)) = titled {
            let mut metadata = metadata?;
            crate::grammar::reference_text::resolve_metadata(state, &mut metadata)?;
            let location = header_span(state, start, end);
            let mut header = Header {
                metadata,
                title,
                subtitle,
                authors,
                location,
            };

            derive_author_attrs(
                state.arena,
                &mut header,
                Rc::make_mut(&mut state.document_attributes),
                &state.options,
            );

            // Derive manpage attributes from header if doctype=manpage
            // This must happen during parsing so {mantitle} etc. work in body
            if is_manpage_doctype(&state.document_attributes) {
                let warning = derive_manpage_header_attrs(
                    Some(&header),
                    Rc::make_mut(&mut state.document_attributes),
                    state.options.strict,
                    state
                        .current_file
                        .as_deref()
                        .map(std::path::PathBuf::as_path),
                )?;
                if let Some(warning) = warning {
                    state.add_warning(Warning::new(
                        warning,
                        Some(state.create_error_source_location(header.location.clone())),
                    ));
                }
            }

            Ok(ParsedHeader {
                header: Some(header),
                untitled_location: None,
            })
        } else {
            tracing::debug!("No document title found in the document header.");
            let end = entries
                .as_ref()
                .map(|entries| entries.range.end)
                .or(leading_end);
            let untitled_location = end.map(|end| header_span(state, start, end));
            state.untitled_header_entries = entries;
            Ok(ParsedHeader {
                header: None,
                untitled_location,
            })
        }
    })())
}

// Attribute entries and comments at the start of the header. Returns the
// end of the last line. Trailing empty lines are left for the caller.
#[expect(
    clippy::option_option,
    reason = "distinguish a failed match from a match with no value"
)]
fn read_header_leading_lines<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<Option<usize>> {
    let ends = reader.collect(0, usize::MAX, |reader| {
        read_header_leading_gap(reader, state)?;
        read_header_leading_line(reader, state)
    })?;
    Some(ends.last().copied())
}

fn read_header_leading_gap<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    Some(reader.attempt(|reader| {
        read_asciidoctor_mode(reader, state)?;
        reader.skip_newlines();
        Some(())
    }))
    .map(|_| ())
}

// Once an attribute entry matches, the rest of the line always matches,
// so backtracking cannot apply the entry twice.
fn read_header_leading_line<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<usize> {
    reader
        .attempt(|reader| read_document_attribute(reader, state))
        .or_else(|| read_header_comment(reader, state))?;
    let end = reader.pos;
    reader
        .attempt(|reader| read_eol(reader))
        .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
    Some(end)
}

fn read_asciidoctor_mode<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader.check({
        (state.options.compatibility_mode == crate::CompatibilityMode::Asciidoctor)
            .then_some(())
            .ok_or("draft mode")
    })
}

// In Asciidoctor mode, a document without a title also reads the
// attribute entries among the first block's anchors, attribute lists
// and block titles into its header, like Asciidoctor. The metadata
// still belongs to the first block. This only finds the entries: the
// body applies them in source order, so an attribute list before an
// entry still sees the earlier value.
#[expect(
    clippy::option_option,
    reason = "distinguish a failed match from a match with no value"
)]
fn read_untitled_header_entries<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    untitled: bool,
) -> Option<Option<UntitledHeaderEntries<'input>>> {
    reader
        .attempt(|reader| {
            read_untitled_header(reader, untitled)?;
            read_asciidoctor_mode(reader, state)?;
            let entries = reader.ahead(|reader| {
                reader.skip_newlines();
                reader.ahead(|reader| read_block_metadata_line_match(reader, state))?;
                reader.collect(0, usize::MAX, |reader| {
                    read_untitled_metadata_line(reader, state)
                })
            })?;
            Some({
                let mut entries = entries.into_iter().flatten();
                entries.next().map(|first| {
                    let last = entries.last().unwrap_or_else(|| first.clone());
                    UntitledHeaderEntries {
                        range: first.start..last.end,
                        last_start: last.start,
                        attributes: None,
                    }
                })
            })
        })
        .or(Some(None))
}

fn read_untitled_header(reader: &mut Cursor<'_>, untitled: bool) -> Option<()> {
    reader.check(untitled.then_some(()).ok_or("titled document"))
}

// One line of the first block's metadata, matched like
// `block_metadata_lines` without applying it. Returns an attribute
// entry's range.
#[expect(
    clippy::option_option,
    reason = "distinguish a failed match from a match with no value"
)]
fn read_untitled_metadata_line<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<Option<Range<usize>>> {
    let line = reader
        .attempt(|reader| {
            let start = reader.pos;
            read_document_attribute_match(reader, state)?;
            let end = reader.pos;
            reader.ahead(|reader| {
                reader
                    .attempt(|reader| read_eol(reader))
                    .or_else(|| reader.absent(crate::cursor::Cursor::any))
            })?;
            Some(Some(start..end))
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader
                    .attempt(|reader| read_attribute_or_anchor_line_match(reader, state))
                    .or_else(|| read_title_line_match(reader))?;
                Some(None)
            })
        })
        .or_else(|| {
            read_metadata_comment_match(reader)?;
            Some(None)
        })?;
    reader.skip_newlines();
    Some(line)
}

// An entry the header of a document without a title reads, applied as
// a header attribute. See `untitled_header_entries`.
pub(super) fn read_untitled_header_entry<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
) -> Option<()> {
    let start = reader.pos;
    read_untitled_header_entry_at(reader, state, start + offset)?;
    let att = read_document_attribute_match(reader, state)?;
    let end = reader.pos;
    {
        let location = state.create_block_location(start, end, offset);
        state.apply_untitled_header_entry(&att, location);

        Some(())
    }
}

fn read_untitled_header_entry_at<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
) -> Option<()> {
    reader.check({
        state
            .is_untitled_header_entry(offset)
            .then_some(())
            .ok_or("not an untitled header entry")
    })
}

// Parse block metadata lines (anchors and attributes) that can appear before a document title.
// Only consumes metadata if followed by a document title to avoid stealing attributes
// meant for the first block when there's no document title.
//
// Attribute entries and comments can sit between those lines in either
// order. Asciidoctor mode also accepts empty lines between them; in Draft
// mode an empty line ends the header. A side-effect-free lookahead checks
// for the title first, so attribute entries are applied once, in source
// order, and only as header attributes.
fn read_header_metadata<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<Result<BlockMetadata<'input>, Error>> {
    reader
        .attempt(|reader| {
            reader.ahead(|reader| {
                reader.skip(0, usize::MAX, |reader| {
                    read_header_metadata_line_match(reader, state)
                })?;
                read_document_title_match(reader, state)?;
                Some(())
            })?;
            let lines = reader.collect(0, usize::MAX, |reader| {
                reader
                    .attempt(|reader| {
                        read_header_empty_line(reader, state)?;
                        Some(None)
                    })
                    .or_else(|| {
                        reader.attempt(|reader| {
                            read_document_attribute(reader, state)?;
                            reader
                                .attempt(|reader| read_eol(reader))
                                .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
                            Some(None)
                        })
                    })
                    .or_else(|| {
                        reader.attempt(|reader| {
                            read_header_comment(reader, state)?;
                            reader
                                .attempt(|reader| read_eol(reader))
                                .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
                            Some(None)
                        })
                    })
                    .or_else(|| {
                        let line = read_header_metadata_line(reader, state)?;
                        Some(Some(line))
                    })
            })?;
            reader.ahead(|reader| read_document_title_match(reader, state))?;
            Some(merge_header_metadata(state, lines.into_iter().flatten()))
        })
        .or_else(|| Some(Ok(BlockMetadata::default())))
}

fn read_header_metadata_line<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<AttributeOrAnchorLine<'input>> {
    reader
        .attempt(|reader| {
            let anchor = read_anchor(reader, state, 0)?;
            Some(AttributeOrAnchorLine::Anchor(anchor))
        })
        .or_else(|| {
            let attr = read_attributes_line(reader, state)?;
            Some(AttributeOrAnchorLine::Attributes(Box::new(attr)))
        })
}

fn read_header_empty_line<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    read_asciidoctor_mode(reader, state)?;
    read_eol(reader)?;
    Some(())
}

// Match a line above the document title without applying it.
fn read_header_metadata_line_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader
        .attempt(|reader| read_header_empty_line(reader, state))
        .or_else(|| {
            reader.attempt(|reader| {
                read_document_attribute_match(reader, state)?;
                reader
                    .attempt(|reader| read_eol(reader))
                    .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
                Some(())
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                read_comment(reader)?;
                reader
                    .attempt(|reader| read_eol(reader))
                    .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
                Some(())
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                read_comment_block_match(reader)?;
                reader
                    .attempt(|reader| read_eol(reader))
                    .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
                Some(())
            })
        })
        .or_else(|| read_attribute_or_anchor_line_match(reader, state))
}

fn read_title_authors<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<(
    TitleSlot<'input>,
    Option<Content<'input>>,
    Vec<Author<'input>>,
)> {
    let title_and_subtitle = read_document_title(reader, state)?;
    reader.skip(0, usize::MAX, |reader| {
        read_eol(reader)?;
        reader
            .attempt(|reader| read_document_attribute(reader, state))
            .or_else(|| read_header_comment(reader, state))?;
        Some(())
    })?;
    let authors = reader.attempt(|reader| {
        read_eol(reader)?;
        read_authors_and_revision(reader, state)
    });
    reader.ahead(|reader| {
        reader
            .attempt(|reader| read_eol(reader))
            .or_else(|| reader.absent(crate::cursor::Cursor::any))
    })?;
    Some({
        let (title, subtitle) = title_and_subtitle;
        tracing::debug!("Found title and authors in the document header.");
        (title, subtitle, authors.unwrap_or_default())
    })
}

pub(super) fn read_document_title<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<(TitleSlot<'input>, Option<Content<'input>>)> {
    reader
        .attempt(|reader| read_document_title_atx(reader, state))
        .or_else(|| read_document_title_setext(reader, state))
}

// Match a document title without processing its inlines. Lookaheads use
// this because inline processing registers footnotes and other state.
fn read_document_title_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader
        .attempt(|reader| {
            reader.ahead(|reader| read_atx_heading_prefix(reader))?;
            read_document_title_token(reader)?;
            read_whitespace(reader)?;
            Some(())
        })
        .or_else(|| {
            let title = read_setext_title_text(reader, state)?;
            read_eol(reader)?;
            let underline = reader
                .capture(|reader| reader.skip(1, usize::MAX, |reader| reader.literal("=")))?;
            reader.ahead(|reader| {
                reader
                    .attempt(|reader| read_eol(reader))
                    .or_else(|| reader.absent(crate::cursor::Cursor::any))
            })?;
            reader.check({
                setext::is_document_title(state.options.compatibility_mode, title, underline)
                    .then_some(())
                    .ok_or("not a setext document title")
            })
        })
}

// ATX-style document title: `= Title` or `# Title`
fn read_document_title_atx<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<(TitleSlot<'input>, Option<Content<'input>>)> {
    reader.ahead(|reader| read_atx_heading_prefix(reader))?;
    read_document_title_token(reader)?;
    read_whitespace(reader)?;
    let start = reader.pos;
    let title = reader
        .capture(|reader| reader.until(0, "[^'\\n']", |bytes| memchr::memchr(b'\n', bytes)))?;
    let end = reader.pos;
    reader.check((|| {
        tracing::debug!("Processing ATX document title");
        let block_metadata = BlockParsingMetadata::new(state.options.compatibility_mode);

        let (title_inlines, subtitle) = if let Some(colon_pos) = title.rfind(": ") {
            let subtitle_raw = &title[colon_pos + 1..];
            let subtitle_text = subtitle_raw.trim();
            if subtitle_text.is_empty() {
                // Empty subtitle after colon, treat whole text as title
                let inlines = process_inlines(state, &block_metadata, start, end, 0, title)
                    .map_err(|_| "could not process document title")?;
                (inlines, None)
            } else {
                let title_raw = &title[..colon_pos];
                let title_text = title_raw.trim_end();
                let title_end = start + title_text.len();
                let inlines =
                    process_inlines(state, &block_metadata, start, title_end, 0, title_text)
                        .map_err(|_| "could not process document title")?;

                let sub_leading = subtitle_raw.len() - subtitle_raw.trim_start().len();
                let sub_start_offset = start + colon_pos + 1 + sub_leading;
                let subtitle_start = PositionWithOffset {
                    offset: sub_start_offset,
                    position: state.source_position(sub_start_offset),
                };
                let sub_end = sub_start_offset + subtitle_text.len();
                let subtitle_inlines = process_inlines(
                    state,
                    &block_metadata,
                    subtitle_start.offset,
                    sub_end,
                    0,
                    subtitle_text,
                )
                .map_err(|_| "could not process document subtitle")?;

                (inlines, Some(Content::new(subtitle_inlines)))
            }
        } else {
            let inlines = process_inlines(state, &block_metadata, start, end, 0, title)
                .map_err(|_| "could not process document title")?;
            (inlines, None)
        };

        Ok((TitleSlot::new(title_inlines), subtitle))
    })())
}

pub(super) fn read_setext_title_text<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<&'input str> {
    reader.absent(|reader| read_block_metadata_line_match(reader, state))?;
    let title = reader.scan(|input, start| {
        let tail = &input[start..];
        let len = tail.find('\n').unwrap_or(tail.len());
        if len == 0 {
            None
        } else {
            Some((start + len, &tail[..len]))
        }
    })?;
    reader.check(
        setext::is_title(title)
            .then_some(title)
            .ok_or("not a Setext title"),
    )
}

// Setext-style document title: Title underlined with `=` characters
//
// ```text
// Document Title
// ==============
// ```
//
// The underline must be within one character of the title width.
// Recognized in Asciidoctor mode.
pub(super) fn read_document_title_underline<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    title_width: usize,
) -> Option<()> {
    let underline =
        reader.capture(|reader| reader.skip(1, usize::MAX, |reader| reader.literal("=")))?;
    reader.ahead(|reader| {
        reader
            .attempt(|reader| read_eol(reader))
            .or_else(|| reader.absent(crate::cursor::Cursor::any))
    })?;
    reader.check({
        if !setext::is_enabled(state.options.compatibility_mode) {
            Err("setext mode not enabled")
        } else if !setext::width_ok(title_width, underline.chars().count()) {
            Err("underline width out of tolerance")
        } else {
            Ok(())
        }
    })
}

fn read_document_title_setext<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<(TitleSlot<'input>, Option<Content<'input>>)> {
    let span_start = reader.pos;
    let title = read_setext_title_text(reader, state)?;
    let end = reader.pos;
    read_eol(reader)?;
    read_document_title_underline(reader, state, title.trim().chars().count())?;
    reader.check((|| {
        let _title_text = title.trim();
        tracing::debug!("Processing setext document title");
        let block_metadata = BlockParsingMetadata::new(state.options.compatibility_mode);

        let (title_inlines, subtitle) = if let Some(colon_pos) = title.rfind(": ") {
            let subtitle_raw = &title[colon_pos + 1..];
            let subtitle_text = subtitle_raw.trim();
            if subtitle_text.is_empty() {
                let inlines = process_inlines(state, &block_metadata, span_start, end, 0, title)
                    .map_err(|_| "could not process setext document title")?;
                (inlines, None)
            } else {
                let title_raw = &title[..colon_pos];
                let title_text = title_raw.trim_end();
                let title_end = span_start + title_text.len();
                let inlines =
                    process_inlines(state, &block_metadata, span_start, title_end, 0, title_text)
                        .map_err(|_| "could not process setext document title")?;

                let sub_leading = subtitle_raw.len() - subtitle_raw.trim_start().len();
                let sub_start_offset = span_start + colon_pos + 1 + sub_leading;
                let subtitle_start = PositionWithOffset {
                    offset: sub_start_offset,
                    position: state.source_position(sub_start_offset),
                };
                let sub_end = sub_start_offset + subtitle_text.len();
                let subtitle_inlines = process_inlines(
                    state,
                    &block_metadata,
                    subtitle_start.offset,
                    sub_end,
                    0,
                    subtitle_text,
                )
                .map_err(|_| "could not process setext document subtitle")?;

                (inlines, Some(Content::new(subtitle_inlines)))
            }
        } else {
            let inlines = process_inlines(state, &block_metadata, span_start, end, 0, title)
                .map_err(|_| "could not process setext document title")?;
            (inlines, None)
        };

        Ok((TitleSlot::new(title_inlines), subtitle))
    })())
}

pub(super) fn read_document_title_token(reader: &mut Cursor<'_>) -> Option<()> {
    reader.literal("=").or_else(|| reader.literal("#"))
}

fn read_authors_and_revision<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<Vec<Author<'input>>> {
    let authors = read_author_line(reader, state)?;
    reader.skip(0, usize::MAX, |reader| {
        read_eol(reader)?;
        reader
            .attempt(|reader| read_document_attribute(reader, state))
            .or_else(|| read_header_comment(reader, state))?;
        Some(())
    })?;
    reader.attempt(|reader| {
        read_eol(reader)?;
        read_revision_pre_substitution(reader, state)?;
        Some(())
    });
    Some(authors)
}

fn read_author_line<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<Vec<Author<'input>>> {
    reader.absent(|reader| read_document_attribute_match(reader, state))?;
    reader.absent(|reader| read_comment(reader))?;
    let start = reader.pos;
    let author_line = reader
        .capture(|reader| reader.until(1, "[^'\\n']", |bytes| memchr::memchr(b'\n', bytes)))?;
    let end = reader.pos;
    reader.check({
        let substituted_cow = state
            .document_attributes
            .substitute_attributes(author_line.trim());
        // Intern any owned substitution result so the downstream
        // `authors()` parse can yield `Author<'input>` that outlives
        // this action block.
        let substituted: &'input str = match substituted_cow {
            Cow::Borrowed(s) => s,
            Cow::Owned(s) => state.intern_str(&s),
        };
        tracing::debug!("Processing author line with substitution");

        let mut temp_state = ParserState::for_inline_parsing(substituted, state, state.inline_ctx);

        // `asciidoctor` always consumes the line after the title as the author
        // line; when it doesn't parse as structured "firstname [middle] [last]
        // [<email>]" authors (e.g. it contains parentheses, commas, or an
        // "Author:" prefix), the whole line becomes a single author's full name.
        let authors = if let Ok(authors) = authors(substituted, &mut temp_state) {
            tracing::debug!("Parsed authors from line");
            authors
        } else {
            tracing::debug!(
                "Author line did not parse structurally; using whole line as a single author"
            );
            let location = state.create_error_source_location(state.create_location(start, end));
            state.add_warning(Warning::new(
                WarningKind::NonStandardAuthorLine {
                    line: substituted.to_string(),
                },
                Some(location),
            ));
            vec![Author::parsed(state.arena, substituted, None, None)]
        };
        // Following entries may reference author metadata, but cannot
        // change the substitutions already applied to this author line.
        register_author_attrs(&authors, Rc::make_mut(&mut state.document_attributes));
        Ok(authors)
    })
}

pub(super) fn read_authors<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<Vec<Author<'input>>> {
    {
        let mut first = true;
        reader.collect(1, usize::MAX, |reader| {
            if !first {
                {
                    reader.literal(";")?;
                    reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
                    Some(())
                }?;
            }
            first = false;
            read_author(reader, state)
        })
    }
}

pub(super) fn read_author<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<Author<'input>> {
    let name = read_author_name(reader, state)?;
    let email = reader.attempt(|reader| read_author_email(reader));
    Some({
        let mut author = name;
        if let Some(email_addr) = email {
            author.email = Some(email_addr.into());
        }
        author
    })
}

// Parse author name in format: "First [Middle] Last" or just "First"
fn read_author_name<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<Author<'input>> {
    reader
        .attempt(|reader| {
            let first = read_name_part(reader)?;
            reader.skip(1, usize::MAX, |reader| read_whitespace(reader))?;
            let middle = read_name_part(reader)?;
            reader.skip(1, usize::MAX, |reader| read_whitespace(reader))?;
            let last = reader.capture(|reader| {
                let mut first = true;
                reader.skip(1, usize::MAX, |reader| {
                    if !first {
                        read_whitespace(reader)?;
                    }
                    first = false;
                    read_name_part(reader)
                })
            })?;
            Some(Author::parsed(state.arena, first, Some(middle), Some(last)))
        })
        .or_else(|| {
            reader.attempt(|reader| {
                let first = read_name_part(reader)?;
                reader.skip(1, usize::MAX, |reader| read_whitespace(reader))?;
                let last = read_name_part(reader)?;
                Some(Author::parsed(state.arena, first, None, Some(last)))
            })
        })
        .or_else(|| {
            let first = read_name_part(reader)?;
            Some(Author::parsed(state.arena, first, None, None))
        })
}

// Parse email address in format: " <email@domain>"
fn read_author_email<'input>(reader: &mut Cursor<'input>) -> Option<&'input str> {
    reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
    reader.literal("<")?;
    let email =
        reader.capture(|reader| reader.until(0, "[^'>']", |bytes| memchr::memchr(b'>', bytes)))?;
    reader.literal(">")?;
    Some(email)
}

fn read_name_part<'input>(reader: &mut Cursor<'input>) -> Option<&'input str> {
    reader.capture(|reader| {
        reader.skip(1, usize::MAX, |reader| {
            reader.character(
                |c| c.is_alphanumeric() || c == '.' || c == '-' || c == '\'',
                "[c if c.is_alphanumeric() || c == '.' || c == '-' || c == '\\'']",
            )
        })?;
        reader.skip(0, usize::MAX, |reader| {
            reader.literal("_")?;
            reader.skip(1, usize::MAX, |reader| {
                reader.character(
                    |c| c.is_alphanumeric() || c == '.' || c == '-' || c == '\'',
                    "[c if c.is_alphanumeric() || c == '.' || c == '-' || c == '\\'']",
                )
            })?;
            Some(())
        })?;
        Some(())
    })
}

pub(super) fn read_revision<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    let span_start = reader.pos;
    reader.attempt(|reader| reader.literal("v"));
    let number = reader.capture(|reader| {
        let mut first = true;
        reader.skip(1, usize::MAX, |reader| {
            if !first {
                reader.literal(".")?;
            }
            first = false;
            read_digits(reader)
        })
    })?;
    let date = reader.attempt(|reader| read_revision_date(reader));
    let remark = reader.attempt(|reader| read_revision_remark(reader));
    let span_end = reader.pos;
    let _: () = (|| {
        let revision_info = RevisionInfo {
            number: Cow::Owned(number.to_string()),
            date: date.map(|d| Cow::Owned(d.to_string())),
            remark: remark.map(|r| Cow::Owned(r.to_string())),
        };
        if revision_info.number.is_empty() {
            return;
        }
        let revision_location = state.create_location(span_start, span_end);
        let ignored: IgnoredRevisionFields = {
            let document_attributes = Rc::make_mut(&mut state.document_attributes);
            process_revision_info(revision_info, document_attributes)
        };
        if ignored.number {
            state.add_generic_warning_at(
                        "Revision number found in revision line but ignoring due to being set through attribute entries.".to_string(),
                        revision_location.clone(),
                    );
        }
        if ignored.date {
            state.add_generic_warning_at(
                        "Revision date found in revision line but ignoring due to being set through attribute entries.".to_string(),
                        revision_location.clone(),
                    );
        }
        if ignored.remark {
            state.add_generic_warning_at(
                        "Revision remark found in revision line but ignoring due to being set through attribute entries.".to_string(),
                        revision_location,
                    );
        }
    })();
    Some(())
}

// Parse revision line with attribute reference support
fn read_revision_pre_substitution<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    let rev_line = reader
        .capture(|reader| reader.until(1, "[^'\\n']", |bytes| memchr::memchr(b'\n', bytes)))?;
    reader.check({
        let substituted_cow = state
            .document_attributes
            .substitute_attributes(rev_line.trim());
        let substituted: &'input str = match substituted_cow {
            Cow::Borrowed(s) => s,
            Cow::Owned(s) => state.intern_str(&s),
        };
        tracing::debug!("Processing revision line with substitution");

        let mut temp_state = ParserState::for_inline_parsing(substituted, state, state.inline_ctx);

        match revision(substituted, &mut temp_state) {
            Ok(()) => {
                for key in ["revnumber", "revdate", "revremark"] {
                    if let Some(value) = temp_state.document_attributes.text(key) {
                        let value = state.intern_str(value);
                        Rc::make_mut(&mut state.document_attributes)
                            .insert_text(key.into(), value.into());
                    }
                }
                tracing::debug!("Parsed revision from line");
                Ok(())
            }
            Err(_) => Err("line did not parse as revision"),
        }
    })
}

fn read_revision_date<'input>(reader: &mut Cursor<'input>) -> Option<&'input str> {
    reader.literal(", ")?;
    reader.capture(|reader| {
        reader.until(1, "[^ (':'|'\\n')]", |bytes| {
            memchr::memchr2(b':', b'\n', bytes)
        })
    })
}

fn read_revision_remark<'input>(reader: &mut Cursor<'input>) -> Option<&'input str> {
    reader.literal(": ")?;
    reader.capture(|reader| reader.until(1, "[^'\\n']", |bytes| memchr::memchr(b'\n', bytes)))
}

fn read_document_attribute<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    let start = reader.pos;
    let att = read_document_attribute_match(reader, state)?;
    let end = reader.pos;
    reader
        .attempt(|reader| reader.ahead(|reader| read_eol(reader)))
        .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
    {
        tracing::debug!("Found document attribute in the document header");
        let location = state.create_block_location(start, end, 0);
        state.apply_document_attribute(&att, true, location);

        Some(())
    }
}
