use std::sync::Arc;

use crate::{
    Location, Position,
    storage::{Lines, Span},
};

#[derive(Clone, Copy, Debug)]
enum Source<'doc> {
    Stored(&'doc Location),
    Indexed(&'doc Lines<'doc>, Span),
}

/// A source span with inclusive endpoints.
///
/// Equality compares byte offsets, endpoint positions, and include chains.
///
/// Positions use the original source coordinates. Resolve the original
/// file through [`crate::ParseResult::resolve_location`] for a parsed node.
#[derive(Clone, Copy, Debug)]
pub struct LocationRef<'doc> {
    source: Source<'doc>,
}

impl PartialEq for LocationRef<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.absolute_start() == other.absolute_start()
            && self.absolute_end() == other.absolute_end()
            && self.start() == other.start()
            && self.end() == other.end()
    }
}
impl Eq for LocationRef<'_> {}

impl<'doc> LocationRef<'doc> {
    pub(super) fn new(location: &'doc Location) -> Self {
        Self {
            source: Source::Stored(location),
        }
    }

    pub(crate) fn indexed(lines: &'doc Lines<'doc>, span: Span) -> Self {
        Self {
            source: Source::Indexed(lines, span),
        }
    }

    /// The start position, including its include chain.
    #[must_use]
    pub fn start(self) -> PositionRef<'doc> {
        match self.source {
            Source::Stored(location) => PositionRef::new(&location.start),
            Source::Indexed(lines, span) => {
                PositionRef::indexed(lines.original_position(span.start))
            }
        }
    }

    /// The inclusive end position, including its include chain.
    #[must_use]
    pub fn end(self) -> PositionRef<'doc> {
        match self.source {
            Source::Stored(location) => PositionRef::new(&location.end),
            Source::Indexed(lines, span) => PositionRef::indexed(lines.original_position(span.end)),
        }
    }

    /// The start byte offset, normally in the original source file.
    ///
    /// Reindented includes can retain offsets in transformed text. Do not treat
    /// these offsets as indices into [`crate::ParseResult::preprocessed_source`].
    #[must_use]
    pub fn absolute_start(self) -> usize {
        match self.source {
            Source::Stored(location) => location.absolute_start,
            Source::Indexed(lines, span) => lines.absolute(span.start),
        }
    }

    /// The inclusive end byte offset, with the same rules as the start.
    #[must_use]
    pub fn absolute_end(self) -> usize {
        match self.source {
            Source::Stored(location) => location.absolute_end,
            Source::Indexed(lines, span) => lines.absolute(span.end),
        }
    }
}

/// A position in its original source context.
///
/// Equality compares line, column, and the complete include chain by value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PositionRef<'doc> {
    line: u32,
    column: u32,
    file: Option<&'doc Arc<Vec<String>>>,
}

impl<'doc> PositionRef<'doc> {
    pub(super) fn new(position: &'doc Position) -> Self {
        Self {
            line: position.line,
            column: position.column,
            file: position.file.as_ref(),
        }
    }

    fn indexed((line, column, file): (u32, u32, Option<&'doc Arc<Vec<String>>>)) -> Self {
        Self { line, column, file }
    }

    fn to_position(self) -> Position {
        Position {
            line: self.line,
            column: self.column,
            file: self.file.cloned(),
        }
    }

    /// The one-based line number.
    #[must_use]
    pub fn line(self) -> u32 {
        self.line
    }

    /// The one-based column, counted in Unicode scalar values.
    #[must_use]
    pub fn column(self) -> u32 {
        self.column
    }

    /// Include targets as written, outermost first; absent for the primary input.
    #[must_use]
    pub fn include_chain(self) -> Option<impl Iterator<Item = &'doc str> + Send + Sync + 'doc> {
        self.file.map(|chain| chain.iter().map(String::as_str))
    }
}

impl<'doc> From<&'doc Location> for LocationRef<'doc> {
    fn from(location: &'doc Location) -> Self {
        Self::new(location)
    }
}

impl<'doc> From<&'doc Position> for PositionRef<'doc> {
    fn from(position: &'doc Position) -> Self {
        Self::new(position)
    }
}

impl From<LocationRef<'_>> for Location {
    /// Copy the source span, including both endpoints' include chains.
    fn from(location: LocationRef<'_>) -> Self {
        Location {
            absolute_start: location.absolute_start(),
            absolute_end: location.absolute_end(),
            start: location.start().to_position(),
            end: location.end().to_position(),
        }
    }
}
