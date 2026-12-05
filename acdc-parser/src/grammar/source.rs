//! Input text with the line map that locates its offsets.

use std::{ops::Range, rc::Rc};

use crate::Position;

use super::{
    LineMap,
    utf8_utils::{self, RoundDirection},
};

/// An owned location context for inline input that outlives its parser state.
#[derive(Clone, Debug)]
pub(super) struct SourceView<'a> {
    pub(super) input: &'a str,
    pub(super) line_map: Rc<LineMap>,
}

impl<'a> SourceView<'a> {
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
