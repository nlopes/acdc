//! Select block content and retain the original locations of the selected lines.

use std::{ops::Range, rc::Rc};

use bumpalo::collections::String as BumpString;

use crate::{
    Block, CompatibilityMode, Error, InlineNode,
    grammar::{
        InlineRules, ParserState,
        helpers::BlockParsingMetadata,
        inline_preprocessor::{ProcessedKind, SourceMap},
        inline_processing::{decoded_cell_text, process_inlines, process_mapped_inlines},
        location_walk::walk_block_locations_mut,
        source::{LineOrigin, MappedLines, SourceView},
    },
    preprocessor::{is_line_comment, is_tag_directive_line},
};

/// Paragraph or list text and its extent before removing interior comments.
pub(super) struct Prose<'a> {
    pub(super) text: &'a str,
    pub(super) source: &'a str,
    pub(super) start: usize,
    map: Option<SourceMap>,
}

impl<'a> Prose<'a> {
    pub(super) fn unfiltered(source: &'a str, start: usize) -> Self {
        Self {
            text: source,
            source,
            start,
            map: None,
        }
    }

    pub(super) fn new(state: &mut ParserState<'a>, raw: &'a str, start: usize) -> Self {
        Self::filter(state, raw, start, 0..0)
    }

    pub(super) fn filter(
        state: &mut ParserState<'a>,
        raw: &'a str,
        start: usize,
        gap: Range<usize>,
    ) -> Self {
        let mut prose = Self::select_lines(state, raw, start, gap);
        if let Some((text, map)) = decoded_cell_text(state, prose.text, 0) {
            prose.text = text;
            prose.map = Some(prose.map_to_source(map));
        }
        prose
    }

    fn select_lines(
        state: &mut ParserState<'a>,
        raw: &'a str,
        start: usize,
        gap: Range<usize>,
    ) -> Self {
        if gap.is_empty() && !raw.contains("\n//") {
            return Self::unfiltered(raw, start);
        }

        // Trailing comments do not extend the block's source location.
        let draft = state.options.compatibility_mode == CompatibilityMode::Draft;
        let comment = |line: &str| is_line_comment(line) && !(draft && is_tag_directive_line(line));
        let mut source = raw;
        while let Some((before, last)) = source.rsplit_once('\n')
            && comment(last)
        {
            source = before;
        }
        // A bare description term can have blank lines before the comments.
        if source.starts_with('\n') && source.trim().is_empty() {
            source = "";
        }
        if source.len() < raw.len() && state.line_origin.is_none() {
            state.trailing_comments = start + source.len()..start + raw.len();
        }

        // The first line can start in the middle of a physical line, as in
        // `* // text`. Only continuation lines can be comments here.
        let mut map = SourceMap::default();
        let mut text = BumpString::new_in(state.arena);
        let mut copied = 0;
        let mut pos = 0;
        let indent = if gap.is_empty() {
            0
        } else {
            super::paragraph::line_indent(raw[gap.end..].lines().filter(|line| !comment(line)))
        };
        for line in source.split_inclusive('\n') {
            let next = pos + line.len();
            if gap.contains(&pos) || (pos > 0 && comment(line)) {
                text.push_str(&source[copied..pos]);
                copied = next;
                map.add_replacement(pos, next, 0, ProcessedKind::DroppedLine);
            } else if indent > 0 && pos >= gap.end {
                let trim = indent.min(line.len() - line.trim_start_matches([' ', '\t']).len());
                if trim > 0 {
                    text.push_str(&source[copied..pos]);
                    copied = pos + trim;
                    map.add_replacement(pos, copied, 0, ProcessedKind::Indentation);
                }
            }
            pos = next;
        }
        if copied == 0 {
            return Self::unfiltered(source, start);
        }
        text.push_str(&source[copied..]);
        Self {
            text: text.into_bump_str(),
            source,
            start,
            map: Some(map.with_origin(SourceMap::default(), start)),
        }
    }

    pub(super) fn end(&self) -> usize {
        self.start + self.source.len()
    }

    pub(super) fn retained_start(&self) -> Result<usize, Error> {
        self.map
            .as_ref()
            .map_or(Ok(self.start), |map| map.map_position(0))
    }

    /// Map a second transformation through any skipped lines.
    pub(super) fn map_to_source(&mut self, map: SourceMap) -> SourceMap {
        if let Some(lines) = self.map.take() {
            map.with_origin(lines, 0)
        } else {
            map.with_origin(SourceMap::default(), self.start)
        }
    }

    pub(super) fn inlines(
        &self,
        state: &mut ParserState<'a>,
        metadata: &BlockParsingMetadata<'a>,
    ) -> Result<Vec<InlineNode<'a>>, Error> {
        if let Some(map) = &self.map {
            process_mapped_inlines(
                state,
                self.text,
                map,
                metadata,
                &state.document_attributes,
                InlineRules::default(),
            )
        } else {
            process_inlines(state, metadata, self.start, self.end(), 0, self.text)
        }
    }
}

/// A Markdown quote can omit markers and a table cell can skip comments.
/// Parse the retained lines locally, then restore their document positions.
pub(super) fn parse_mapped_blocks<'a>(
    state: &mut ParserState<'a>,
    source: &'a str,
    lines: MappedLines<'a>,
    parse: impl FnOnce(&mut ParserState<'a>) -> Result<Vec<Block<'a>>, Error>,
) -> Result<Vec<Block<'a>>, Error> {
    let origin = Rc::new(LineOrigin {
        lines,
        source: state.source_view(),
        parent: state.line_origin.take(),
    });
    let toc_start = state.toc_entries.len();
    let footnotes_start = state.footnote_tracker.borrow().footnotes.len();
    let attributes_start = state.attribute_sources.borrow().len();
    let references_start = state.reference_text_sources.borrow().len();
    // List nesting is keyed by offsets within one input. The local body starts at zero.
    let outer_ordinary = state.ordinary_list_scope.take();
    let outer_description = state.description_list_scope.take();
    let outer_callout = state.callout_list_offset.take();
    let outer_boundary = state.list_boundary.take();
    state.set_source_view(SourceView::local(source));
    state.line_origin = Some(Rc::clone(&origin));
    let mut result = parse(state);
    state.set_source_view(origin.source.clone());
    state.line_origin.clone_from(&origin.parent);
    state.ordinary_list_scope = outer_ordinary;
    state.description_list_scope = outer_description;
    state.callout_list_offset = outer_callout;
    state.list_boundary = outer_boundary;
    if let Ok(blocks) = &mut result {
        walk_block_locations_mut(
            blocks,
            state.toc_entries.get_mut(toc_start..).unwrap_or_default(),
            state
                .footnote_tracker
                .borrow_mut()
                .footnotes
                .get_mut(footnotes_start..)
                .unwrap_or_default(),
            &mut |loc| {
                lines.location(loc, &origin.source);
            },
        );
    }
    for value in state
        .attribute_sources
        .borrow_mut()
        .iter_mut()
        .skip(attributes_start)
    {
        lines.map_attribute(value);
    }
    for reference in state
        .reference_text_sources
        .borrow_mut()
        .iter_mut()
        .skip(references_start)
    {
        reference.map_lines(lines, &origin.source);
    }
    result
}
