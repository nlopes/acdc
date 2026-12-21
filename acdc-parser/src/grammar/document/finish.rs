//! Finalization over the accepted document tree.

use std::collections::HashMap;

use crate::{
    Block, CommentKind, DelimitedComment, Document, DocumentAttributes, Error, Header, Location,
    Position, Warning, WarningKind,
    grammar::{ParserState, helpers::PositionWithOffset, reference_text::NaturalTargets},
    model::{caption, section},
    storage::Body,
};

use super::{
    block_macros::warn_unknown_block_macros,
    doctype::is_book_doctype,
    header::ParsedHeader,
    references::{
        CrossReferenceUse, ReferenceCatalog, ReferenceIds, collect_header_references,
        collect_references, finalize_inline_semantics, normalize_bibliography_lists,
        register_document_references, resolve_source_target, resolve_xref_target,
    },
};

pub(super) fn finish<'a>(
    state: &mut ParserState<'a>,
    start: PositionWithOffset,
    end: usize,
    parsed_header: ParsedHeader<'a>,
    attributes: Option<DocumentAttributes<'a>>,
    mut blocks: Vec<Block<'a>>,
    direct: Option<&crate::storage::Direct<'a>>,
) -> Result<Document<'a>, Error> {
    let attributes = attributes.unwrap_or_else(|| state.take_untitled_header_attributes());
    let ParsedHeader {
        mut header,
        untitled_location: untitled_header_location,
    } = parsed_header;
    let has_preamble = direct.is_some_and(crate::storage::Direct::has_preamble);
    warn_section_levels(state, header.as_ref(), &attributes, &blocks, has_preamble);
    normalize_bibliography_lists(state, &mut blocks);
    crate::grammar::reference_text::resolve_tree(state, &mut header, &mut blocks)?;
    super::table::finalize_footnotes(&mut blocks);
    caption::renumber_captions(&mut blocks);

    let header_has_anchor = header
        .as_ref()
        .is_some_and(|header| header.metadata.id.is_some() || !header.metadata.anchors.is_empty());
    // Inline registration is complete. Move the definitions with their
    // resolved content into the document before finalizing references.
    let mut footnotes = std::mem::take(&mut state.footnote_tracker.borrow_mut().footnotes);
    footnotes.shrink_to_fit();
    let mut document = Document {
        has_inline_macros: state.retained_inline.as_ref().is_some_and(|v| v.get()),
        generated_displays: crate::extensions::DisplayState::default(),
        header,
        untitled_header_location,
        location: document_location(state, start, end),
        attributes,
        blocks: Body::Nodes(blocks),
        footnotes,
        toc_entries: std::mem::take(&mut state.toc_entries),
        references: HashMap::new(),
    };
    crate::grammar::reference_normalization::normalize_document(state, &mut document)?;
    let mut references =
        ReferenceCatalog::new(&document.toc_entries, direct.is_some(), header_has_anchor);
    let mut xrefs = Vec::new();
    if let Some(header) = &document.header {
        collect_header_references(
            state,
            header,
            &document.attributes,
            &mut references,
            &mut xrefs,
        );
    }
    collect_references(
        state,
        document.blocks.editable_nodes_mut(),
        &mut references,
        &mut xrefs,
    );
    let ReferenceCatalog {
        mut entries,
        mut headings,
        mut natural_targets,
        ..
    } = references;
    section::number_parsed_sections(
        document.blocks.editable_nodes_mut(),
        &mut document.toc_entries,
        &mut entries,
        &mut headings,
        is_book_doctype(&document.attributes),
    );

    document.references = entries;
    register_document_references(state, &mut document, &xrefs, &mut natural_targets)?;
    let reference_ids = ReferenceIds {
        targets: document
            .references
            .keys()
            .map(|id| state.intern_text(id))
            .collect(),
        headings: &headings,
    };
    validate_references(
        state,
        &mut document,
        xrefs,
        &reference_ids,
        &natural_targets,
    );
    finalize_inline_semantics(state, &mut document, &reference_ids, &natural_targets)?;
    if let Some(direct) = direct {
        direct.set_headings(headings);
    }
    if state.options.unknown_block_macro_warnings {
        warn_unknown_block_macros(state, document.blocks.editable_nodes());
    }
    Ok(document)
}

fn document_location(state: &ParserState<'_>, start: PositionWithOffset, end: usize) -> Location {
    let mut end = state.source_snap(
        state.visible_end(end),
        crate::grammar::utf8_utils::RoundDirection::Forward,
    );
    if end != 0 {
        end = state.source_step(end, crate::grammar::utf8_utils::RoundDirection::Backward);
    }
    // Whitespace-only input can put the start beyond the last content byte.
    let absolute_end = end.max(start.offset);
    let (start_position, end_position) =
        if state.source_len() == 0 || (start.offset == 0 && absolute_end == 0) {
            (Position::new(1, 0), Position::new(1, 0))
        } else {
            (start.position, state.source_position(absolute_end))
        };
    Location {
        absolute_start: start.offset,
        absolute_end,
        start: start_position,
        end: end_position,
    }
}

fn warn_section_levels(
    state: &ParserState<'_>,
    header: Option<&Header<'_>>,
    attributes: &DocumentAttributes<'_>,
    blocks: &[Block<'_>],
    has_preamble: bool,
) {
    if state.toc_entries.is_empty() || attributes.contains_key("fragment") {
        return;
    }
    let mut anchored = has_preamble
        || header.is_some_and(|header| !header.title.is_empty())
        || attributes
            .text("doctitle")
            .is_some_and(|title| !title.is_empty());
    for block in blocks {
        if let Block::Section(section) = block {
            // Without a title or preamble, the first section establishes the base level.
            if !anchored {
                break;
            }
            if section.level > 1 {
                state.add_warning(Warning::new(
                    WarningKind::SectionLevelOutOfSequence {
                        expected: 1,
                        got: section.level,
                    },
                    Some(state.create_error_source_location(section.heading_location.clone())),
                ));
            }
        } else if !anchored {
            // Asciidoctor skips slash comments before reading a block. A
            // [comment] style hides a block that the reader already counted.
            anchored = !is_slash_comment(block);
        }
    }
}

fn is_slash_comment(block: &Block<'_>) -> bool {
    matches!(block, Block::Comment(comment) if comment.kind == CommentKind::Line)
        || matches!(
            block,
            Block::DelimitedComment(DelimitedComment(comment)) if comment.delimiter.starts_with('/')
        )
}

fn validate_references<'a>(
    state: &ParserState<'a>,
    document: &mut Document<'a>,
    xrefs: Vec<CrossReferenceUse<'a>>,
    reference_ids: &ReferenceIds<'_, 'a>,
    natural_targets: &NaturalTargets<'a>,
) {
    for xref in xrefs {
        let source_target = resolve_source_target(state, xref.target, xref.source_syntax);
        let target = source_target.unwrap_or_else(|| {
            resolve_xref_target(
                state,
                xref.target,
                xref.resolve_natural_target,
                reference_ids,
                natural_targets,
            )
        });
        let local = source_target.is_some() || xref.source_syntax.target_is_local(target);
        if local
            && xref.automatic
            && let Some(reference) = document.references.get_mut(target)
            && reference.is_bibliography()
        {
            reference.automatic_citation = true;
        }
        if local && !reference_ids.contains(target) {
            state.add_warning(Warning::new(
                WarningKind::UnresolvedReference {
                    target: target.to_owned(),
                },
                Some(state.create_error_source_location(xref.location)),
            ));
        }
    }
}
