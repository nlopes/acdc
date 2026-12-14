//! Block recognition and construction.

use crate::{
    Anchor, Audio, Author, Block, BlockMetadata, CalloutListItem, Comment, CommentKind,
    CompatibilityMode, Content, DescriptionListItem, DiscreteHeading, DocumentAttribute,
    DocumentAttributes, Error, Header, Image, InlineNode, ListItem, ListItemCheckedStatus,
    Location, PageBreak, Paragraph, Plain, Section, Source, TableOfContents, ThematicBreak,
    TitleSlot, Video, Warning, WarningKind,
    compact::Direct,
    cursor::{Cursor, SyntaxError},
    document_attribute::{
        AttributeDeclaration, RawAttributeValue, join_wrapped_value, starts_like_entry_name,
    },
    grammar::{
        ParserState,
        attributes::{
            BlockAttributeMode, block_attribute_list_allowed, resolve_block_anchor_reftext,
            style_overrides_block_form,
        },
        document::{
            author::{derive_author_attrs, register_author_attrs},
            construction::{
                AcceptedBlock, ConstructionMode, DelimitedConstruction, QuoteConstruction,
                commit_content,
            },
            coordinator::{BlockParent, BlockStep, BlockStepKind, DocumentPrefix, NestedPrefix},
            delimited::{DelimitedKind, DelimitedParams, block_content, build_delimited_block},
            doctype::{is_book_doctype, is_manpage_doctype},
            header::{ParsedHeader, header_span, merge_header_metadata},
            lists::{
                CalloutItem, CalloutItemHead, CalloutScope, DescriptionItemHead,
                DescriptionItemSource, DescriptionListScope, DescriptionStep,
                DescriptionTermSource, ListEntry, ListItemHead, ListItems, ListKind, ListMarker,
                ListPhase, ListStep, ListStepKind, OrdinaryListKind, OrdinaryListLayout,
                OrdinaryListScope, assemble_principal_text, build_callout_list,
                build_description_list, build_ordinary_list, calculate_item_end,
                description_term_end,
            },
            manpage::{
                ManpageNameSection, derive_manpage_header_attrs, derive_name_section_attrs,
                prepare_manpage_name_attributes,
            },
            metadata::{
                AttributeBlockForm, AttributeOrAnchorLine, BlockMetadataLine, MetadataComment,
                ParsedAttributeList, RawAttributeList, TitleSource, assign_block_caption,
                finish_block_parsing_metadata, media_attributes_ahead, merge_macro_metadata,
                metadata_comment, metadata_marks_discrete_heading, order_block_prefix_events,
                parse_block_attribute_list, push_metadata_anchor, resolve_block_content_attributes,
                resolve_title, route_block_positions, route_media_attributes, select_heading_style,
                thematic_break_anchors,
            },
            paragraph::{
                ParagraphParams, build_paragraph, paragraph_text_end, plain_line, short_paragraph,
            },
            quotes::{QuoteAttribution, QuoteParams, QuoteSource, build_quote},
            references::{ParsedSectionHeader, heading_reference_text, register_section_header},
            revision::{IgnoredRevisionFields, RevisionInfo, process_revision_info},
            sections::{
                HeadingTitle, apply_leveloffset, attach_heading_anchor, expected_child_level,
                parse_heading_title,
            },
            source::{SourceLine, ordinary_kind},
            table::{
                InitialAttributes, PreparedTableCellParagraph, TableClosing, TableParseParams,
                construction::TableConstruction, parse_table_block_impl,
            },
        },
        helpers::{
            BlockParsingMetadata, PositionWithOffset, restore_url_path,
            title_looks_like_description_list,
        },
        inline_preprocessing,
        inline_preprocessor::InlinePreprocessorParserState,
        inline_processing::process_inlines,
        setext,
        state::{BlockContext, UntitledHeaderEntries},
    },
    model::{ListLevel, SectionKind, SectionLevel, Substitution, section},
};
use std::{borrow::Cow, ops::Range, rc::Rc};

mod attributes;
mod callouts;
mod delimited;
mod descriptions;
mod headers;
mod headings;
mod lines;
mod list_markers;
mod list_steps;
mod macros;
mod ordinary_lists;
mod paragraphs;
mod prefixes;
mod tokens;

#[cfg(test)]
use attributes::read_attributes;
use callouts::read_at_callout_list_item;
use delimited::{
    read_block_close_delim, read_comment_block, read_comment_delimiter, read_delimited_block,
    read_generic_delimited_params, read_table_params, read_until_block_close,
};
use descriptions::read_check_line_is_description_list;
#[cfg(test)]
use headers::{read_author, read_document_title};
use headers::{
    read_authors, read_header, read_header_attribute_snapshot, read_prepare_manpage_front_matter,
    read_revision, read_untitled_header_entry,
};
use headings::{
    read_block_generic, read_comment_line_block_keep_eol, read_discrete_header,
    read_document_attribute_block, read_same_or_higher_level_section, read_section,
    read_section_setext,
};
use lines::{
    read_ordered_construction, read_recursive_construction, read_source_block_close,
    read_source_document_title, read_source_document_underline, read_source_line,
    read_source_paragraph_boundary, read_source_principal_line, read_source_quoted_paragraph,
    read_source_setext_underline,
};
use list_markers::{
    read_at_list_item_start, read_attribute_or_anchor_line_match, read_excessive_list_item,
};
use list_steps::{
    read_committed_list_kind, read_description_list_next, read_first_callout_list_item,
    read_first_description_list_item, read_first_ordinary_list_item, read_list_item_end,
    read_list_next, read_list_with_continuation, read_next_callout_list_item,
    read_next_description_list_item,
};
use macros::{
    read_audio, read_extension_macro, read_image, read_page_break, read_thematic_break, read_toc,
    read_video,
};
use paragraphs::{
    read_attached_list_marker, read_markdown_blockquote, read_markdown_blockquote_params,
    read_paragraph, read_paragraph_with_list_boundary, read_quoted_paragraph,
    read_quoted_paragraph_params, read_styled_verbatim_paragraph,
};
use prefixes::{
    read_block_metadata, read_block_metadata_sequence_match, read_metadata_comment_line,
    read_title_line_match,
};
use tokens::{read_comment_line, read_eol, read_position, read_whitespace};

pub(in crate::grammar::document) fn document_prefix<'input>(
    input: &'input str,
    state: &mut ParserState<'input>,
) -> Result<Result<DocumentPrefix<'input>, Error>, SyntaxError> {
    Cursor::parse(input, false, |reader| read_document_prefix(reader, state))
}

fn read_document_prefix<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<Result<DocumentPrefix<'input>, Error>> {
    reader.skip_newlines();
    let start = read_position(reader, state);
    let comments = reader.collect(0, usize::MAX, |reader| {
        let comment = read_leading_comment(reader, state)?;
        reader.skip_newlines();
        Some(comment)
    })?;
    let header = read_header(reader, state)?;
    read_prepare_manpage_front_matter(reader, state)?;
    let attributes = read_header_attribute_snapshot(state);
    let body_offset = reader.pos;
    Some((|| {
        Ok(DocumentPrefix {
            start,
            header: header?,
            attributes,
            comments: comments.into_iter().collect::<Result<_, _>>()?,
            body_offset,
        })
    })())
}

// Jump to an accepted boundary without rescanning or copying its prefix.
fn read_resume_at(reader: &mut Cursor<'_>, offset: usize) -> Option<()> {
    reader.scan(|input, _| {
        if input.is_char_boundary(offset) {
            Some((offset, ()))
        } else {
            None
        }
    })
}

// Inactive source handling can collect the complete body directly.
// Reuse ordinary construction without moving each accepted block
// through the ordered driver's larger construction-request enum.
pub(in crate::grammar::document) fn remaining_blocks<'input>(
    input: &'input str,
    state: &mut ParserState<'input>,
    offset: usize,
) -> Result<Result<(Vec<Block<'input>>, usize), Error>, SyntaxError> {
    Cursor::parse(input, true, |reader| {
        read_remaining_blocks(reader, state, offset)
    })
}

fn read_remaining_blocks<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
) -> Option<Result<(Vec<Block<'input>>, usize), Error>> {
    read_resume_at(reader, offset)?;
    let blocks = read_blocks(reader, state, 0, None, None)?;
    let end = reader.pos;
    reader.skip_newlines();
    Some(blocks.map(|blocks| (blocks, end)))
}

pub(in crate::grammar::document) fn compact_body<'input>(
    input: &'input str,
    state: &mut ParserState<'input>,
    offset: usize,
    builder: &Direct<'input>,
) -> Result<Result<(Vec<Block<'input>>, usize), Error>, SyntaxError> {
    Cursor::parse(input, true, |reader| {
        read_compact_body(reader, state, offset, builder)
    })
}

fn read_compact_body<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    builder: &Direct<'input>,
) -> Option<Result<(Vec<Block<'input>>, usize), Error>> {
    read_resume_at(reader, offset)?;
    let blocks = read_compact_blocks(reader, state, builder, 0, None, None);
    let end = reader.pos;
    reader.skip_newlines();
    Some(blocks.map(|blocks| (blocks, end)))
}

// Only a complete block commits. Embedded grammars use blocks() with
// their own source coordinates, and never write to this builder.
fn read_compact_blocks<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    builder: &Direct<'input>,
    offset: usize,
    level: Option<SectionLevel>,
    kind: Option<SectionKind>,
) -> Result<Vec<Block<'input>>, Error> {
    let parent = builder.enter();
    loop {
        // An isolated word-led line has no metadata or section delimiter.
        // Consume it without entering the general block dispatcher. A failed
        // probe must leave leading blank lines for the enclosing section.
        let checkpoint = reader.pos;
        if offset == 0 && state.options.extensions.is_none() {
            let tail = reader.rest();
            let line_start = tail.trim_start_matches('\n');
            if let Some((line, tokens)) = plain_line(line_start, state) {
                let start = checkpoint + tail.len() - line_start.len();
                reader.pos = start;
                if let Some(_depth) = read_enter_block(reader, state, offset) {
                    let end = start + line.len();
                    let mut paragraph =
                        Paragraph::new(Vec::new(), state.create_block_location(start, end, 0));
                    paragraph.source_text = Some(line);
                    if builder.short(&paragraph, tokens) {
                        reader.pos = end;
                        builder.accept(
                            Ok(Block::Paragraph(paragraph)),
                            state.options.unknown_block_macro_warnings,
                        );
                        continue;
                    }
                }
                reader.pos = checkpoint;
            }
        }
        let Some(block) = reader.attempt(|reader| {
            reader.absent(|reader| read_trailing_block_metadata_match(reader, state))?;
            read_block(reader, state, offset, level, kind, Some(builder))
        }) else {
            break;
        };
        builder.accept(block, state.options.unknown_block_macro_warnings);
    }
    let trailing = reader.attempt(|reader| read_trailing_block_metadata(reader, state, offset));
    builder.leave(parent, trailing.transpose())
}

// Write the result only in the terminal action of an accepted branch.
// This public no_eof rule has no later match that can fail. Handlers run
// in the coordinator after success, outside the parser.
pub(in crate::grammar::document) fn next_block<'input>(
    input: &'input str,
    state: &mut ParserState<'input>,
    offset: usize,
    base_offset: usize,
    parent: BlockParent,
    mode: ConstructionMode,
    output: &mut BlockStep<'input>,
) -> Result<Result<(), Error>, SyntaxError> {
    Cursor::parse(input, false, |reader| {
        read_next_block(reader, state, offset, base_offset, parent, mode, output)
    })
}

fn read_next_block<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    base_offset: usize,
    parent: BlockParent,
    mode: ConstructionMode,
    output: &mut BlockStep<'input>,
) -> Option<Result<(), Error>> {
    read_resume_at(reader, offset)?;
    reader
        .attempt(|reader| {
            reader.absent(|reader| read_trailing_block_metadata_match(reader, state))?;
            let block = reader
                .attempt(|reader| {
                    read_ordered_construction(reader, mode)?;
                    read_recognized_block(
                        reader,
                        state,
                        base_offset,
                        parent.level,
                        parent.kind,
                        mode,
                    )
                })
                .or_else(|| {
                    read_recursive_construction(reader, mode)?;
                    let block =
                        read_block(reader, state, base_offset, parent.level, parent.kind, None)?;
                    Some(block.map(BlockStepKind::Block))
                })?;
            let end = reader.pos;
            Some({
                block.map(|kind| {
                    *output = BlockStep { kind, end };
                })
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.skip_newlines();
                reader.ahead(|reader| {
                    read_same_or_higher_level_section(reader, state, base_offset, parent.level)
                })?;
                Some({
                    *output = BlockStep::end(Vec::new(), offset);
                    Ok(())
                })
            })
        })
        .or_else(|| {
            let trailing =
                reader.attempt(|reader| read_trailing_block_metadata(reader, state, base_offset));
            let end = reader.pos;
            reader.skip_newlines();
            reader.absent(crate::cursor::Cursor::any)?;
            Some({
                trailing.transpose().map(|blocks| {
                    *output = BlockStep::end(blocks.unwrap_or_default(), end);
                })
            })
        })
}

// Read-only line probes share the actual block recognizers. The source
// driver uses them to collect one unit, then constructs that unit once.
pub(in crate::grammar::document) fn source_line<'input>(
    input: &'input str,
    state: &mut ParserState<'input>,
) -> Result<SourceLine<'input>, SyntaxError> {
    Cursor::parse(input, true, |reader| read_source_line(reader, state))
}

pub(in crate::grammar::document) fn source_block_close<'input>(
    input: &'input str,
    _state: &mut ParserState<'input>,
    expected: &str,
    table: bool,
) -> Result<(), SyntaxError> {
    Cursor::parse(input, true, |reader| {
        read_source_block_close(reader, expected, table)
    })
}

pub(in crate::grammar::document) fn source_paragraph_boundary<'input>(
    input: &'input str,
    state: &mut ParserState<'input>,
    offset: usize,
    parent: Option<ListMarker<'input>>,
) -> Result<(), SyntaxError> {
    Cursor::parse(input, true, |reader| {
        read_source_paragraph_boundary(reader, state, offset, parent)
    })
}

pub(in crate::grammar::document) fn source_principal_line<'input>(
    input: &'input str,
    state: &mut ParserState<'input>,
    offset: usize,
    kind: ListKind<'input>,
    marker: &str,
) -> Result<(), SyntaxError> {
    Cursor::parse(input, false, |reader| {
        read_source_principal_line(reader, state, offset, kind, marker)
    })
}

pub(in crate::grammar::document) fn source_setext_underline<'input>(
    input: &'input str,
    state: &mut ParserState<'input>,
    width: usize,
) -> Result<(), SyntaxError> {
    Cursor::parse(input, true, |reader| {
        read_source_setext_underline(reader, state, width)
    })
}

pub(in crate::grammar::document) fn source_document_underline<'input>(
    input: &'input str,
    state: &mut ParserState<'input>,
    width: usize,
) -> Result<(), SyntaxError> {
    Cursor::parse(input, true, |reader| {
        read_source_document_underline(reader, state, width)
    })
}

pub(in crate::grammar::document) fn source_document_title<'input>(
    input: &'input str,
    _state: &mut ParserState<'input>,
) -> Result<(), SyntaxError> {
    Cursor::parse(input, true, |reader| read_source_document_title(reader))
}

pub(in crate::grammar::document) fn source_quoted_paragraph<'input>(
    input: &'input str,
    _state: &mut ParserState<'input>,
) -> Result<(), SyntaxError> {
    Cursor::parse(input, true, |reader| read_source_quoted_paragraph(reader))
}

// Locate a section boundary after the last accepted child, using the
// same level and metadata rules as block recognition.
pub(in crate::grammar::document) fn content_section_boundary<'input>(
    input: &'input str,
    state: &mut ParserState<'input>,
    offset: usize,
    parent: Option<SectionLevel>,
) -> Result<usize, SyntaxError> {
    Cursor::parse(input, false, |reader| {
        read_content_section_boundary(reader, state, offset, parent)
    })
}

fn read_content_section_boundary<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    parent: Option<SectionLevel>,
) -> Option<usize> {
    reader.skip_newlines();
    let start = reader.pos;
    reader.ahead(|reader| read_same_or_higher_level_section(reader, state, offset, parent))?;
    Some(offset + start)
}

pub(in crate::grammar::document) fn block_sequence_end<'input>(
    input: &'input str,
    _state: &mut ParserState<'input>,
    offset: usize,
) -> Result<(), SyntaxError> {
    Cursor::parse(input, true, |reader| {
        read_block_sequence_end(reader, offset)
    })
}

fn read_block_sequence_end(reader: &mut Cursor<'_>, offset: usize) -> Option<()> {
    read_resume_at(reader, offset)?;
    reader.skip_newlines();
    Some(())
}

// After the document title, the first empty line ends the header in
// both modes. Before the title, Asciidoctor mode ignores empty lines
// between attribute entries, comments and block metadata, so a document
// without a title keeps every leading attribute entry in its header,
// including the entries among the first block's metadata.
// Draft mode follows the language docs: the first empty line ends the
// header, with or without a title. Empty lines inside an atomic comment
// block do not end the surrounding header.
#[cfg(test)]
pub(in crate::grammar::document) fn header<'input>(
    input: &'input str,
    state: &mut ParserState<'input>,
) -> Result<Result<ParsedHeader<'input>, Error>, SyntaxError> {
    Cursor::parse(input, true, |reader| read_header(reader, state))
}

#[cfg(test)]
pub(in crate::grammar::document) fn document_title<'input>(
    input: &'input str,
    state: &mut ParserState<'input>,
) -> Result<(TitleSlot<'input>, Option<Content<'input>>), SyntaxError> {
    Cursor::parse(input, true, |reader| read_document_title(reader, state))
}

pub(in crate::grammar::document) fn authors<'input>(
    input: &'input str,
    state: &mut ParserState<'input>,
) -> Result<Vec<Author<'input>>, SyntaxError> {
    Cursor::parse(input, true, |reader| read_authors(reader, state))
}

// Parse an author in various formats:
// - "First Middle Last <email>"
// - "First Last <email>"
// - "First <email>"
// - "First Last"
#[cfg(test)]
pub(in crate::grammar::document) fn author<'input>(
    input: &'input str,
    state: &mut ParserState<'input>,
) -> Result<Author<'input>, SyntaxError> {
    Cursor::parse(input, true, |reader| read_author(reader, state))
}

pub(in crate::grammar::document) fn revision<'input>(
    input: &'input str,
    state: &mut ParserState<'input>,
) -> Result<(), SyntaxError> {
    Cursor::parse(input, true, |reader| read_revision(reader, state))
}

pub(in crate::grammar::document) fn blocks<'input>(
    input: &'input str,
    state: &mut ParserState<'input>,
    offset: usize,
    parent_section_level: Option<SectionLevel>,
    direct_parent_section_kind: Option<SectionKind>,
) -> Result<Result<Vec<Block<'input>>, Error>, SyntaxError> {
    Cursor::parse(input, true, |reader| {
        read_blocks(
            reader,
            state,
            offset,
            parent_section_level,
            direct_parent_section_kind,
        )
    })
}

fn read_blocks<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    parent_section_level: Option<SectionLevel>,
    direct_parent_section_kind: Option<SectionKind>,
) -> Option<Result<Vec<Block<'input>>, Error>> {
    let blocks = reader.collect(0, usize::MAX, |reader| {
        reader.absent(|reader| read_trailing_block_metadata_match(reader, state))?;
        read_block(
            reader,
            state,
            offset,
            parent_section_level,
            direct_parent_section_kind,
            None,
        )
    })?;
    let trailing = reader.attempt(|reader| read_trailing_block_metadata(reader, state, offset));
    Some((|| {
        let mut blocks = blocks.into_iter().collect::<Result<Vec<_>, Error>>()?;
        if let Some(trailing) = trailing {
            blocks.extend(trailing?);
        }
        Ok(order_block_prefix_events(blocks))
    })())
}

pub(in crate::grammar::document) fn compound_blocks<'input>(
    input: &'input str,
    state: &mut ParserState<'input>,
    offset: usize,
    parent_section_level: Option<SectionLevel>,
) -> Result<Result<Vec<Block<'input>>, Error>, SyntaxError> {
    Cursor::parse(input, true, |reader| {
        read_compound_blocks(reader, state, offset, parent_section_level)
    })
}

fn read_compound_blocks<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    parent_section_level: Option<SectionLevel>,
) -> Option<Result<Vec<Block<'input>>, Error>> {
    let content = read_blocks(reader, state, offset, parent_section_level, None)?;
    reader.skip_newlines();
    Some(content)
}

fn read_trailing_block_metadata_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader.skip_newlines();
    reader.ahead(|reader| reader.literal("[").or_else(|| reader.literal(".")))?;
    read_block_metadata_sequence_match(reader, state)?;
    reader.absent(crate::cursor::Cursor::any)?;
    Some(())
}

// Unused block metadata has no inline effects; document attributes still take effect.
fn read_trailing_block_metadata<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
) -> Option<Result<Vec<Block<'input>>, Error>> {
    reader.ahead(|reader| read_trailing_block_metadata_match(reader, state))?;
    reader.skip_newlines();
    let events = reader.collect(1, usize::MAX, |reader| {
        reader
            .attempt(|reader| {
                read_untitled_header_entry(reader, state, offset)?;
                reader
                    .attempt(|reader| read_eol(reader))
                    .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
                reader.skip_newlines();
                Some(None)
            })
            .or_else(|| {
                reader.attempt(|reader| {
                    let event = read_document_attribute_block(reader, state, offset)?;
                    reader
                        .attempt(|reader| read_eol(reader))
                        .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
                    reader.skip_newlines();
                    Some(Some(event))
                })
            })
            .or_else(|| {
                reader.attempt(|reader| {
                    let comment = read_metadata_comment_line(reader, state, offset)?;
                    reader.skip_newlines();
                    Some(Some(metadata_comment(state, comment)))
                })
            })
            .or_else(|| {
                reader
                    .attempt(|reader| read_attribute_or_anchor_line_match(reader, state))
                    .or_else(|| read_title_line_match(reader))?;
                reader.skip_newlines();
                Some(None)
            })
    })?;
    Some(events.into_iter().flatten().collect())
}

pub(in crate::grammar::document) fn nested_document_blocks<'input>(
    input: &'input str,
    state: &mut ParserState<'input>,
    offset: usize,
    initial_attributes: &mut InitialAttributes<'input>,
) -> Result<Result<Vec<Block<'input>>, Error>, SyntaxError> {
    Cursor::parse(input, true, |reader| {
        read_nested_document_blocks(reader, state, offset, initial_attributes)
    })
}

fn read_nested_document_blocks<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    initial_attributes: &mut InitialAttributes<'input>,
) -> Option<Result<Vec<Block<'input>>, Error>> {
    let prefix = read_nested_document_prefix(reader, state, offset, initial_attributes)?;
    let body = read_blocks(reader, state, offset, None, None)?;
    Some((|| {
        let mut blocks = prefix?.blocks;
        let body = body?;
        if blocks.is_empty() {
            Ok(order_block_prefix_events(body))
        } else {
            blocks.extend(body);
            Ok(order_block_prefix_events(blocks))
        }
    })())
}

pub(in crate::grammar::document) fn nested_document_prefix<'input>(
    input: &'input str,
    state: &mut ParserState<'input>,
    offset: usize,
    initial_attributes: &mut InitialAttributes<'input>,
) -> Result<Result<NestedPrefix<'input>, Error>, SyntaxError> {
    Cursor::parse(input, false, |reader| {
        read_nested_document_prefix(reader, state, offset, initial_attributes)
    })
}

fn read_nested_document_prefix<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    initial_attributes: &mut InitialAttributes<'input>,
) -> Option<Result<NestedPrefix<'input>, Error>> {
    reader.skip_newlines();
    let header = reader.collect(0, usize::MAX, |reader| {
        reader
            .attempt(|reader| {
                let comment = read_comment_line_block(reader, state, offset)?;
                reader.skip_newlines();
                Some(comment)
            })
            .or_else(|| {
                let attribute = read_document_attribute_block(reader, state, offset)?;
                reader
                    .attempt(|reader| read_eol(reader))
                    .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
                Some(attribute)
            })
    })?;
    let header = read_normalize_nested_header(state, header, initial_attributes);
    let body_offset = reader.pos;
    Some(header.map(|blocks| NestedPrefix {
        blocks,
        body_offset,
    }))
}

fn read_normalize_nested_header<'input>(
    state: &mut ParserState<'input>,
    header: Vec<Result<Block<'input>, Error>>,
    initial_attributes: &mut InitialAttributes<'input>,
) -> Result<Vec<Block<'input>>, Error> {
    crate::grammar::document::table::normalize_nested_header(state, header, initial_attributes)
}

// Parse normal cell paragraphs; only blank lines separate them.
pub(in crate::grammar::document) fn blocks_for_table_cell<'input>(
    input: &'input str,
    state: &mut ParserState<'input>,
    offset: usize,
    prepared: &mut Option<Vec<PreparedTableCellParagraph<'input>>>,
) -> Result<Result<Vec<Block<'input>>, Error>, SyntaxError> {
    Cursor::parse(input, true, |reader| {
        read_blocks_for_table_cell(reader, state, offset, prepared)
    })
}

fn read_blocks_for_table_cell<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    prepared: &mut Option<Vec<PreparedTableCellParagraph<'input>>>,
) -> Option<Result<Vec<Block<'input>>, Error>> {
    reader.skip_newlines();
    let first = reader.attempt(|reader| read_cell_paragraph(reader, state, offset, prepared));
    let rest = reader.collect(0, usize::MAX, |reader| {
        read_cell_paragraph(reader, state, offset, prepared)
    })?;
    Some((|| {
        // Most cells contain one paragraph. Avoid the spare block slots
        // of a growing Vec in each cell, including the first row.
        let mut blocks = Vec::with_capacity(usize::from(first.is_some()) + rest.len());
        for block in first.into_iter().chain(rest) {
            blocks.push(block?);
        }
        Ok(blocks)
    })())
}

fn read_cell_paragraph<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    prepared: &mut Option<Vec<PreparedTableCellParagraph<'input>>>,
) -> Option<Result<Block<'input>, Error>> {
    let start = reader.pos;
    let content = reader.capture(|reader| {
        reader.skip(1, usize::MAX, |reader| {
            reader
                .attempt(|reader| reader.until(1, "[^'\\n']", |bytes| memchr::memchr(b'\n', bytes)))
                .or_else(|| {
                    reader.absent(|reader| {
                        reader
                            .attempt(|reader| reader.skip(2, usize::MAX, |reader| read_eol(reader)))
                            .or_else(|| {
                                reader.skip_newlines();
                                reader.absent(crate::cursor::Cursor::any)?;
                                Some(())
                            })
                    })?;
                    reader.any()?;
                    Some(())
                })
        })
    })?;
    let end = reader.pos;
    reader.skip_newlines();
    Some((|| {
        // Block-looking lines are text in normal cells. Keep inline
        // substitutions without invoking document block recognition.
        if let Some(prepared) = prepared.as_mut() {
            let mut paragraph =
                PreparedTableCellParagraph::new(state, start, end, offset, content)?;
            let parsed = paragraph.parse(state);
            if let Ok(block) = &parsed {
                paragraph.retain_simple_content(block);
            }
            prepared.push(paragraph);
            parsed
        } else {
            let content = process_inlines(
                state,
                &BlockParsingMetadata::new(state.options.compatibility_mode),
                start,
                end,
                offset,
                content,
            )?;
            Ok(Block::Paragraph(Paragraph::new(
                content,
                state.create_block_location(start, end, offset),
            )))
        }
    })())
}

fn read_enter_block<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
) -> Option<crate::grammar::state::BlockDepth<'input>> {
    reader.ahead(crate::cursor::Cursor::any)?;
    let pos = reader.pos;
    reader.check((|| {
        if state.block_nesting_error.is_some() {
            return Err("block nesting limit");
        }
        state.enter_block(offset + pos).map_err(|error| {
            state.block_nesting_error = Some(Box::new(error));
            "block nesting limit"
        })
    })())
}

// Ordinary children return blocks directly instead of copying them
// through the ordered driver's deferred-construction representation.
// Both dispatchers use the same syntax recognizers and node builders.
fn read_block<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    parent_section_level: Option<SectionLevel>,
    direct_parent_section_kind: Option<SectionKind>,
    direct: Option<&Direct<'input>>,
) -> Option<Result<Block<'input>, Error>> {
    reader.skip_newlines();
    reader.absent(|reader| {
        read_same_or_higher_level_section(reader, state, offset, parent_section_level)
    })?;
    let depth = read_enter_block(reader, state, offset)?;
    let block = reader
        .attempt(|reader| read_comment_line_block(reader, state, offset))
        .or_else(|| reader.attempt(|reader| read_document_attribute_block(reader, state, offset)))
        .or_else(|| {
            reader.attempt(|reader| {
                reader.ahead(|reader| reader.literal("["))?;
                read_discrete_header(reader, state, offset)
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                read_section(
                    reader,
                    state,
                    offset,
                    parent_section_level,
                    direct_parent_section_kind,
                    ConstructionMode::Recursive,
                    direct,
                )
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                read_section_setext(
                    reader,
                    state,
                    offset,
                    parent_section_level,
                    direct_parent_section_kind,
                    ConstructionMode::Recursive,
                    direct,
                )
            })
        })
        .or_else(|| read_block_generic(reader, state, offset, parent_section_level, direct))?;
    Some({
        drop(depth);
        block
    })
}

#[expect(
    clippy::too_many_lines,
    reason = "keep alternatives in recognition order with their commit points"
)]
fn read_recognized_block<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    parent_section_level: Option<SectionLevel>,
    direct_parent_section_kind: Option<SectionKind>,
    mode: ConstructionMode,
) -> Option<Result<BlockStepKind<'input>, Error>> {
    reader.skip_newlines();
    // First check: if we're at a same-or-higher-level section, fail the entire block
    // This prevents section content from consuming sibling/parent sections as paragraphs
    reader.absent(|reader| {
        read_same_or_higher_level_section(reader, state, offset, parent_section_level)
    })?;
    reader
        .attempt(|reader| {
            let value = read_comment_line_block(reader, state, offset)?;
            Some(value.map(BlockStepKind::Block))
        })
        .or_else(|| {
            reader.attempt(|reader| {
                let value = read_document_attribute_block(reader, state, offset)?;
                Some(value.map(BlockStepKind::Block))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                // A discrete heading is introduced by an attribute line (`[discrete]`,
                // `[#id,discrete]`, `[float]`, …) or an anchor preceding one, so only
                // attempt it when the block starts with `[`. The rule itself backtracks
                // to `section`/`block_generic` when the metadata isn't a discrete marker.
                reader.ahead(|reader| reader.literal("["))?;
                let dh = read_discrete_header(reader, state, offset)?;
                Some(dh.map(BlockStepKind::Block))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                let section = read_section(
                    reader,
                    state,
                    offset,
                    parent_section_level,
                    direct_parent_section_kind,
                    mode,
                    None,
                )?;
                Some(section.map(BlockStepKind::Block))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                // Legacy underlined sections are recognized in Asciidoctor mode.
                let section_setext = read_section_setext(
                    reader,
                    state,
                    offset,
                    parent_section_level,
                    direct_parent_section_kind,
                    mode,
                    None,
                )?;
                Some(section_setext.map(BlockStepKind::Block))
            })
        })
        .or_else(|| {
            let start = reader.pos;
            let block_metadata = {
                let bm = read_block_metadata(reader, state, offset, parent_section_level)?;
                reader.check({
                    bm.map_err(|_| {
                        tracing::error!("error parsing block metadata in block_generic");
                        "block metadata parse error"
                    })
                })
            }?;
            let block = reader
                .attempt(|reader| {
                    read_ordered_construction(reader, mode)?;
                    let params = read_generic_delimited_params(reader, start, offset)?;
                    Some(Ok(BlockStepKind::Delimited(DelimitedConstruction {
                        metadata: BlockParsingMetadata::default(),
                        params,
                    })))
                })
                .or_else(|| {
                    reader.attempt(|reader| {
                        read_ordered_construction(reader, mode)?;
                        let params = read_table_params(reader, start, offset)?;
                        Some(Ok(BlockStepKind::Table(TableConstruction {
                            metadata: BlockParsingMetadata::default(),
                            params,
                        })))
                    })
                })
                .or_else(|| {
                    reader.attempt(|reader| {
                        let verbatim = read_styled_verbatim_paragraph(
                            reader,
                            state,
                            start,
                            offset,
                            &block_metadata,
                        )?;
                        Some(verbatim.map(BlockStepKind::Block))
                    })
                })
                .or_else(|| {
                    reader.attempt(|reader| {
                        let recovered = read_excessive_list_item(
                            reader,
                            state,
                            start,
                            offset,
                            &block_metadata,
                        )?;
                        Some(recovered.map(BlockStepKind::Block))
                    })
                })
                .or_else(|| {
                    reader.attempt(|reader| {
                        let extension =
                            read_extension_macro(reader, state, start, offset, &block_metadata)?;
                        Some(extension.map(BlockStepKind::Block))
                    })
                })
                .or_else(|| {
                    reader.attempt(|reader| {
                        let image = read_image(reader, state, start, offset, &block_metadata)?;
                        Some(image.map(BlockStepKind::Block))
                    })
                })
                .or_else(|| {
                    reader.attempt(|reader| {
                        let audio = read_audio(reader, state, start, offset, &block_metadata)?;
                        Some(audio.map(BlockStepKind::Block))
                    })
                })
                .or_else(|| {
                    reader.attempt(|reader| {
                        let video = read_video(reader, state, start, offset, &block_metadata)?;
                        Some(video.map(BlockStepKind::Block))
                    })
                })
                .or_else(|| {
                    reader.attempt(|reader| {
                        let toc = read_toc(reader, state, start, offset, &block_metadata)?;
                        Some(toc.map(BlockStepKind::Block))
                    })
                })
                .or_else(|| {
                    reader.attempt(|reader| {
                        let thematic_break =
                            read_thematic_break(reader, state, start, offset, &block_metadata)?;
                        Some(thematic_break.map(BlockStepKind::Block))
                    })
                })
                .or_else(|| {
                    reader.attempt(|reader| {
                        let page_break =
                            read_page_break(reader, state, start, offset, &block_metadata)?;
                        Some(page_break.map(BlockStepKind::Block))
                    })
                })
                .or_else(|| {
                    reader.attempt(|reader| {
                        read_ordered_construction(reader, mode)?;
                        let body_offset = reader.pos;
                        let kind =
                            read_committed_list_kind(reader, state, offset, &block_metadata, true)?;
                        Some(Ok(BlockStepKind::List(ListEntry {
                            start,
                            body_offset,
                            metadata: None,
                            kind,
                        })))
                    })
                })
                .or_else(|| {
                    reader.attempt(|reader| {
                        read_ordered_construction(reader, mode)?;
                        let params = read_quoted_paragraph_params(reader, start, offset)?;
                        Some(Ok(BlockStepKind::Quote(QuoteConstruction {
                            metadata: BlockParsingMetadata::default(),
                            params,
                        })))
                    })
                })
                .or_else(|| {
                    reader.attempt(|reader| {
                        read_ordered_construction(reader, mode)?;
                        let params = read_markdown_blockquote_params(reader, start, offset)?;
                        Some(Ok(BlockStepKind::Quote(QuoteConstruction {
                            metadata: BlockParsingMetadata::default(),
                            params,
                        })))
                    })
                })
                .or_else(|| {
                    let paragraph = read_paragraph(reader, state, start, offset, &block_metadata)?;
                    Some(paragraph.map(BlockStepKind::Block))
                })?;
            Some(block.map(|content| commit_content(state, block_metadata, content)))
        })
}

// Single-line comment that becomes a block in the AST.
// Line comments begin with `//` (but not `//` or `///` which are block comment delimiters).
fn read_comment_line_block<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
) -> Option<Result<Block<'input>, Error>> {
    let span_start = reader.pos;
    read_comment_line_prefix(reader)?;
    let content = reader
        .capture(|reader| reader.until(0, "[^'\\n']", |bytes| memchr::memchr(b'\n', bytes)))?;
    let end = reader.pos;
    reader
        .attempt(|reader| read_eol(reader))
        .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
    Some({
        // `end` is captured before consuming the trailing newline so the
        // comment's location doesn't include it.
        Ok(Block::Comment(Comment {
            kind: CommentKind::Line,
            prefix_events: None,
            content: content.into(),
            location: state.create_location(span_start + offset, end + offset),
        }))
    })
}

fn read_comment_line_prefix(reader: &mut Cursor<'_>) -> Option<()> {
    reader.literal("//")?;
    reader.absent(|reader| reader.literal("/"))?;
    Some(())
}

fn read_leading_comment<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<Result<Block<'input>, Error>> {
    reader
        .attempt(|reader| read_comment_line_block(reader, state, 0))
        .or_else(|| {
            let start = reader.pos;
            read_comment_block(
                reader,
                state,
                start,
                0,
                &BlockParsingMetadata::new(state.options.compatibility_mode),
            )
        })
}

// Block parsing for continuation context - lists inside continuations cannot consume
// further continuations (those belong to the parent item that started the continuation)
// Comments before attached content do not consume its continuation.
// Keep comment-only and next-item cases on the existing path.
fn read_block_in_continuation<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    parent_section_level: Option<SectionLevel>,
    parent_marker: Option<ListMarker<'input>>,
) -> Option<Result<Block<'input>, Error>> {
    let depth = read_enter_block(reader, state, offset)?;
    let value = read_recognized_block_in_continuation(
        reader,
        state,
        offset,
        parent_section_level,
        parent_marker,
        ConstructionMode::Recursive,
    )?;
    Some({
        drop(depth);
        value.and_then(|value| value.into_ready(state))
    })
}

fn read_recognized_block_in_continuation<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    parent_section_level: Option<SectionLevel>,
    parent_marker: Option<ListMarker<'input>>,
    mode: ConstructionMode,
) -> Option<Result<BlockStepKind<'input>, Error>> {
    reader
        .attempt(|reader| {
            read_continuation_comments(reader)?;
            reader.absent(|reader| read_eol(reader))?;
            reader.absent(|reader| read_at_list_item_start(reader))?;
            reader.absent(|reader| read_at_callout_list_item(reader))?;
            reader.absent(|reader| read_check_line_is_description_list(reader, state, offset))?;
            reader.absent(|reader| {
                reader.literal("+")?;
                reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
                reader
                    .attempt(|reader| read_eol(reader))
                    .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
                Some(())
            })?;
            read_recognized_continuation_block(
                reader,
                state,
                offset,
                parent_section_level,
                parent_marker,
                mode,
            )
        })
        .or_else(|| {
            read_recognized_continuation_block(
                reader,
                state,
                offset,
                parent_section_level,
                parent_marker,
                mode,
            )
        })
}

fn read_continuation_comments(reader: &mut Cursor<'_>) -> Option<()> {
    reader.skip_newlines();
    reader
        .attempt(|reader| reader.skip(1, usize::MAX, |reader| read_comment_line(reader)))
        .or_else(|| {
            let delimiter = read_comment_delimiter(reader)?;
            read_eol(reader)?;
            read_until_block_close(reader, delimiter)?;
            reader.attempt(|reader| read_eol(reader));
            read_block_close_delim(reader, delimiter)?;
            reader.attempt(|reader| read_eol(reader));
            Some(())
        })?;
    Some(())
}

#[expect(
    clippy::too_many_lines,
    reason = "keep alternatives in recognition order with their commit points"
)]
fn read_recognized_continuation_block<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    offset: usize,
    parent_section_level: Option<SectionLevel>,
    parent_marker: Option<ListMarker<'input>>,
    mode: ConstructionMode,
) -> Option<Result<BlockStepKind<'input>, Error>> {
    reader.absent(|reader| read_trailing_block_metadata_match(reader, state))?;
    let start = reader.pos;
    let block_metadata = {
        let bm = read_block_metadata(reader, state, offset, parent_section_level)?;
        reader.check({
            bm.map_err(|_| {
                tracing::error!("error parsing block metadata in block_in_continuation");
                "block metadata parse error"
            })
        })
    }?;
    let block = reader
        .attempt(|reader| {
            // A `//` line comment or `///` block comment in a continuation
            // produces a comment node (which renders to nothing), matching
            // asciidoctor. Absorb optional leading blank lines: a trailing `+`
            // leaves a blank-line newline before the comment, while an immediate
            // comment sits directly at the delimiter. Without this, the `+` would
            // backtrack and leak a stray `+` paragraph. Must precede `paragraph`,
            // which would otherwise gobble the `//` line.
            let comment = {
                reader.skip_newlines();
                let comment_start = reader.pos;
                reader
                    .attempt(|reader| read_comment_line_block_keep_eol(reader, state, offset))
                    .or_else(|| {
                        read_comment_block(reader, state, comment_start, offset, &block_metadata)
                    })
            }?;
            Some(comment.map(BlockStepKind::Block))
        })
        .or_else(|| {
            reader.attempt(|reader| {
                read_ordered_construction(reader, mode)?;
                let params = read_generic_delimited_params(reader, start, offset)?;
                Some(Ok(BlockStepKind::Delimited(DelimitedConstruction {
                    metadata: BlockParsingMetadata::default(),
                    params,
                })))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                read_ordered_construction(reader, mode)?;
                let params = read_table_params(reader, start, offset)?;
                Some(Ok(BlockStepKind::Table(TableConstruction {
                    metadata: BlockParsingMetadata::default(),
                    params,
                })))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                read_recursive_construction(reader, mode)?;
                let delimited_block =
                    read_delimited_block(reader, state, start, offset, &block_metadata)?;
                Some(delimited_block.map(BlockStepKind::Block))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                let verbatim =
                    read_styled_verbatim_paragraph(reader, state, start, offset, &block_metadata)?;
                Some(verbatim.map(BlockStepKind::Block))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                let recovered =
                    read_excessive_list_item(reader, state, start, offset, &block_metadata)?;
                Some(recovered.map(BlockStepKind::Block))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                let extension =
                    read_extension_macro(reader, state, start, offset, &block_metadata)?;
                Some(extension.map(BlockStepKind::Block))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                let image = read_image(reader, state, start, offset, &block_metadata)?;
                Some(image.map(BlockStepKind::Block))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                let audio = read_audio(reader, state, start, offset, &block_metadata)?;
                Some(audio.map(BlockStepKind::Block))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                let video = read_video(reader, state, start, offset, &block_metadata)?;
                Some(video.map(BlockStepKind::Block))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                let toc = read_toc(reader, state, start, offset, &block_metadata)?;
                Some(toc.map(BlockStepKind::Block))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                let thematic_break =
                    read_thematic_break(reader, state, start, offset, &block_metadata)?;
                Some(thematic_break.map(BlockStepKind::Block))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                let page_break = read_page_break(reader, state, start, offset, &block_metadata)?;
                Some(page_break.map(BlockStepKind::Block))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                // Lists in continuation context cannot consume further continuations
                read_ordered_construction(reader, mode)?;
                let body_offset = reader.pos;
                let kind = read_committed_list_kind(reader, state, offset, &block_metadata, false)?;
                Some(Ok(BlockStepKind::List(ListEntry {
                    start,
                    body_offset,
                    metadata: None,
                    kind,
                })))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                read_recursive_construction(reader, mode)?;
                let list = read_list_with_continuation(
                    reader,
                    state,
                    start,
                    offset,
                    &block_metadata,
                    false,
                    None,
                )?;
                Some(list.map(BlockStepKind::Block))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                read_ordered_construction(reader, mode)?;
                let params = read_quoted_paragraph_params(reader, start, offset)?;
                Some(Ok(BlockStepKind::Quote(QuoteConstruction {
                    metadata: BlockParsingMetadata::default(),
                    params,
                })))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                read_recursive_construction(reader, mode)?;
                let quoted_paragraph =
                    read_quoted_paragraph(reader, state, start, offset, &block_metadata)?;
                Some(quoted_paragraph.map(BlockStepKind::Block))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                read_ordered_construction(reader, mode)?;
                let params = read_markdown_blockquote_params(reader, start, offset)?;
                Some(Ok(BlockStepKind::Quote(QuoteConstruction {
                    metadata: BlockParsingMetadata::default(),
                    params,
                })))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                read_recursive_construction(reader, mode)?;
                let markdown_blockquote =
                    read_markdown_blockquote(reader, state, start, offset, &block_metadata)?;
                Some(markdown_blockquote.map(BlockStepKind::Block))
            })
        })
        .or_else(|| {
            reader.absent(|reader| {
                reader.skip(1, usize::MAX, |reader| read_eol(reader))?;
                read_attached_list_marker(reader)?;
                Some(())
            })?;
            let paragraph = read_paragraph_with_list_boundary(
                reader,
                state,
                start,
                offset,
                &block_metadata,
                parent_marker,
                None,
            )?;
            Some(paragraph.map(BlockStepKind::Block))
        })?;
    Some(block.map(|content| commit_content(state, block_metadata, content)))
}

pub(in crate::grammar::document) fn first_callout_list_item<'input>(
    input: &'input str,
    state: &mut ParserState<'input>,
    offset: usize,
    base: usize,
    metadata: &BlockParsingMetadata<'input>,
) -> Result<(CalloutItemHead<'input>, CalloutScope, usize), SyntaxError> {
    Cursor::parse(input, false, |reader| {
        read_first_callout_list_item(reader, state, offset, base, metadata)
    })
}

pub(in crate::grammar::document) fn next_callout_list_item<'input>(
    input: &'input str,
    state: &mut ParserState<'input>,
    offset: usize,
    base: usize,
    metadata: &BlockParsingMetadata<'input>,
) -> Result<(Option<CalloutItemHead<'input>>, usize), SyntaxError> {
    Cursor::parse(input, false, |reader| {
        read_next_callout_list_item(reader, state, offset, base, metadata)
    })
}

pub(in crate::grammar::document) fn first_description_list_item<'input>(
    input: &'input str,
    state: &mut ParserState<'input>,
    offset: usize,
    base: usize,
    metadata: &BlockParsingMetadata<'input>,
) -> Result<
    (
        DescriptionItemHead<'input>,
        Option<DescriptionListScope<'input>>,
        usize,
    ),
    SyntaxError,
> {
    Cursor::parse(input, false, |reader| {
        read_first_description_list_item(reader, state, offset, base, metadata)
    })
}

pub(in crate::grammar::document) fn next_description_list_item<'input>(
    input: &'input str,
    state: &mut ParserState<'input>,
    offset: usize,
    base: usize,
    metadata: &BlockParsingMetadata<'input>,
    parent: Option<DescriptionListScope<'input>>,
) -> Result<(Option<DescriptionItemHead<'input>>, usize), SyntaxError> {
    Cursor::parse(input, false, |reader| {
        read_next_description_list_item(reader, state, offset, base, metadata, parent)
    })
}

pub(in crate::grammar::document) fn description_list_next<'input>(
    input: &'input str,
    state: &mut ParserState<'input>,
    offset: usize,
    base: usize,
    metadata: &BlockParsingMetadata<'input>,
    delimiter: &'input str,
    continuing: bool,
) -> Result<DescriptionStep<'input>, SyntaxError> {
    Cursor::parse(input, false, |reader| {
        read_description_list_next(reader, state, offset, base, metadata, delimiter, continuing)
    })
}

pub(in crate::grammar::document) fn first_ordinary_list_item<'input>(
    input: &'input str,
    state: &mut ParserState<'input>,
    offset: usize,
    base: usize,
    kind: ListKind<'input>,
    metadata: &BlockParsingMetadata<'input>,
) -> Result<
    (
        ListItemHead<'input>,
        Option<OrdinaryListScope<'input>>,
        usize,
    ),
    SyntaxError,
> {
    Cursor::parse(input, false, |reader| {
        read_first_ordinary_list_item(reader, state, offset, base, kind, metadata)
    })
}

#[expect(
    clippy::too_many_arguments,
    reason = "list readers carry the cursor, parser state, current marker and parent context"
)]
pub(in crate::grammar::document) fn list_next<'input>(
    input: &'input str,
    state: &mut ParserState<'input>,
    offset: usize,
    base: usize,
    kind: ListKind<'input>,
    base_marker: &'input str,
    marker: &'input str,
    metadata: &BlockParsingMetadata<'input>,
    phase: ListPhase,
) -> Result<ListStep<'input>, SyntaxError> {
    Cursor::parse(input, false, |reader| {
        read_list_next(
            reader,
            state,
            offset,
            base,
            kind,
            base_marker,
            marker,
            metadata,
            phase,
        )
    })
}

pub(in crate::grammar::document) fn list_item_end<'input>(
    input: &'input str,
    state: &mut ParserState<'input>,
    offset: usize,
    base: usize,
    allow: bool,
) -> Result<usize, SyntaxError> {
    Cursor::parse(input, false, |reader| {
        read_list_item_end(reader, state, offset, base, allow)
    })
}

#[cfg(test)]
pub(in crate::grammar::document) fn attributes<'input>(
    input: &'input str,
    state: &mut ParserState<'input>,
) -> Result<ParsedAttributeList<'input>, SyntaxError> {
    Cursor::parse(input, true, |reader| read_attributes(reader, state))
}
