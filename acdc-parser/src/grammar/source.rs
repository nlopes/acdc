//! Input text with the line map that locates its offsets.

use std::{ops::Range, rc::Rc};

use crate::{Location, Position, model::SourceRange};

use super::{
    LineMap,
    inline_preprocessor::{ProcessedKind, SourceMap},
    utf8_utils::{self, RoundDirection},
};

/// A retained line starts at these byte offsets before and after its quote marker is removed.
#[derive(Clone, Copy, Debug)]
pub(super) struct QuoteLine {
    pub(super) body: usize,
    pub(super) source: usize,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct QuoteLines<'a>(pub(super) &'a [QuoteLine]);

impl QuoteLines<'_> {
    fn line_index(self, offset: usize) -> usize {
        self.0
            .partition_point(|line| line.body <= offset)
            .saturating_sub(1)
    }

    pub(super) fn offset(self, offset: usize) -> usize {
        self.0
            .get(self.line_index(offset))
            .map_or(offset, |line| line.source + (offset - line.body))
    }

    /// Extend a captured attribute's substitution map through the quote lines it spans.
    pub(super) fn map_attribute(self, value: &mut super::attributes::ResolvedContentAttribute<'_>) {
        let range = &mut value.source_range;
        let Some(lines) = self.0.get(
            self.line_index(range.start)
                ..=self.line_index(range.end.saturating_sub(1).max(range.start)),
        ) else {
            return;
        };
        let Some((first, rest)) = lines.split_first() else {
            return;
        };
        let base = first.source - first.body;
        let mut map = SourceMap::default();
        let mut shift = base;
        for line in rest {
            map.add_replacement(
                line.body + shift - base,
                line.source - base,
                0,
                ProcessedKind::Indentation,
            );
            shift = line.source - line.body;
        }
        value
            .source_map
            .append_origin(map.with_origin(SourceMap::default(), base));
        *range = self.offset(range.start)..range.end + shift;
    }

    pub(super) fn location(self, location: &mut Location, parent: &SourceView<'_>) {
        if location.start.line == 0 {
            return;
        }
        location.absolute_start = self.offset(location.absolute_start);
        location.absolute_end = self.offset(location.absolute_end);
        location.start = parent.position(location.absolute_start);
        location.end = parent.position(location.absolute_end);
    }
}

/// Diagnostics can escape a nested child parse before it returns its blocks.
#[derive(Debug)]
pub(super) struct QuoteOrigin<'a> {
    pub(super) lines: QuoteLines<'a>,
    pub(super) source: SourceView<'a>,
    pub(super) parent: Option<Rc<QuoteOrigin<'a>>>,
}

impl<'a> QuoteOrigin<'a> {
    pub(super) fn document_offset(&self, offset: usize) -> usize {
        let offset = self.lines.offset(offset);
        self.parent
            .as_ref()
            .map_or(offset, |outer| outer.document_offset(offset))
    }

    pub(super) fn document_location(&self, location: &mut Location) -> &SourceView<'a> {
        self.lines.location(location, &self.source);
        self.parent
            .as_ref()
            .map_or(&self.source, |outer| outer.document_location(location))
    }
}

/// An owned location context for inline input that outlives its parser state.
#[derive(Clone, Debug)]
pub(super) struct SourceView<'a> {
    pub(super) input: &'a str,
    pub(super) line_map: Rc<LineMap>,
}

impl<'a> SourceView<'a> {
    pub(super) fn local(input: &'a str) -> Self {
        Self {
            input,
            line_map: Rc::new(LineMap::new(input)),
        }
    }

    pub(super) fn len(&self) -> usize {
        self.input.len()
    }

    pub(super) fn source_line(&self, range: &SourceRange, offset: usize) -> u32 {
        self.line_map.source_line(range, offset)
    }

    #[inline]
    pub(super) fn get(&self, range: Range<usize>) -> Option<&'a str> {
        self.input.get(range)
    }
    #[inline]
    pub(super) fn position(&self, offset: usize) -> Position {
        self.line_map.offset_to_position(offset, self.input)
    }
    #[inline]
    pub(super) fn snap(&self, offset: usize, direction: RoundDirection) -> usize {
        utf8_utils::snap_to_boundary(self.input, offset, direction)
    }
    #[inline]
    pub(super) fn step(&self, offset: usize, direction: RoundDirection) -> usize {
        utf8_utils::step_char(self.input, offset, direction)
    }

    #[inline]
    pub(super) fn previous_char(&self, offset: usize) -> Option<char> {
        let end = self.snap(offset, RoundDirection::Backward);
        let start = self.step(end, RoundDirection::Backward);
        self.get(start..end)?.chars().next_back()
    }
}
