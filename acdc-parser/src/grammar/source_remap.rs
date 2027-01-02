//! Post-parse pass that rewrites every AST node's [`Location`] from
//! preprocessed-text coordinates to original-source coordinates.
//!
//! # Why this exists: two coordinate spaces
//!
//! Before parsing, the preprocessor resolves every `include::` (and strips comments,
//! evaluates `ifdef`/`ifndef`/`ifeval`, joins multi-line attribute continuations, ...)
//! into a single flat string: the *preprocessed buffer*. The grammar parses only that
//! buffer, so every node's location is a position **in the merged buffer**, which
//! exists nowhere on disk:
//!
//! ```text
//!  main.adoc           part.adoc      PREPROCESSED BUFFER (the only thing the parser sees)
//!  ─────────           ─────────      ──────────────────────────────────────────────────
//!  = My Doc            inc 1           = My Doc
//!  include::part[]     inc 2           inc 1      <- really part.adoc line 1
//!  After.                              inc 2      <- really part.adoc line 2
//!                                      After.     <- really main.adoc line 3 (directive gone)
//! ```
//!
//! A consumer (e.g: LSP "go to definition", a CLI diagnostic snippet, the ASG's per-node
//! `file`/line) needs the *real* file + line, not the buffer position (`inc 1` is
//! "line 2" of the buffer but line 1 of `part.adoc`). While merging, the preprocessor
//! leaves a receipt for each spliced chunk: a [`SourceRange`] mapping a buffer span back
//! to its origin file + line + byte offset. This pass replays those receipts to
//! translate every node's location from buffer coordinates to origin coordinates.
//!
//! # Why after parsing, not during
//!
//! The preprocessed buffer is the grammar's *only* coordinate system: PEG rules capture
//! positions in the string they scan, and the parser's own offset arithmetic indexes
//! that same string. Locations can't be made origin-relative mid-parse without breaking
//! the parser. PEG also backtracks, so many speculatively-captured locations never reach
//! the final tree. Doing one pass over the finished [`Document`] keeps the translation in
//! a single traversal ([`location_walk`](super::location_walk)) — one place to get right
//! and to test, rather than threaded through every grammar rule — and only touches nodes
//! that actually survived.
//!
//! # How
//!
//! Document rows use the same segment cover on demand. Only spans fully
//! contained in a single authored segment are eligible for this treatment.
//! For every remaining node, this pass rewrites its `absolute_start`/`absolute_end` byte offsets
//! and `start`/`end` line numbers to the original source, and stamps the originating
//! file on each boundary independently (so a span crossing a file boundary reports each
//! endpoint's own file). To recover original columns, restore the prefix removed
//! from directive content and undo any `include::[indent=N]` indentation.
//!
//! Byte offsets are origin-relative only for **1:1** ranges (`column_shift == 0`).
//! An indented include inserts/removes bytes per line, so a single linear map can't
//! recover origin offsets; for such ranges the offsets are left in preprocessed
//! coordinates (line/column are still origin-correct) rather than overrun the shorter
//! origin file. Note that `absolute_*` is not serialized to the ASG — the
//! ASG `locationBoundary` is line/column/file only.
//!
//! When the preprocessor recorded no ranges (the fast path: no includes/edits, so
//! preprocessed == source), the pass is skipped entirely and node locations — whose
//! positions carry no file, matching the primary input — are final.

use std::{cell::Cell, collections::HashMap, sync::Arc};

use crate::{
    grammar::{
        LineMap,
        location_walk::{walk_document_locations_mut, walk_inline_locations_mut},
    },
    model::{Document, InlineNode, Location, SourceRange},
};

/// Rewrite every location in `doc` to original-source coordinates using the
/// preprocessor's `source_ranges`. No-op when there are no ranges.
pub(crate) fn remap_document_to_source<'a>(
    doc: &mut Document<'a>,
    ranges: &[SourceRange],
    input: &'a str,
    line_map: &LineMap,
    retain_id_origins: bool,
    storage: Option<&crate::storage::Direct<'_>>,
) {
    if ranges.is_empty() {
        return;
    }
    let mut visit = |origins: &Origins| {
        let remapper = origins.remapper(ranges, input, line_map);
        walk_document_locations_mut(doc, retain_id_origins.then_some(input), &mut |loc| {
            remapper.remap_one(loc);
        });
    };
    if let Some(builder) = storage {
        builder.with_origins(visit);
    } else {
        visit(&Origins::new(ranges, line_map));
    }
}

/// Rewrite every location in a standalone inline slice (the inline-only parse
/// entry point) to original-source coordinates. No-op when there are no ranges.
pub(crate) fn remap_inlines_to_source(
    inlines: &mut [InlineNode<'_>],
    ranges: &[SourceRange],
    input: &str,
    line_map: &LineMap,
) {
    if ranges.is_empty() {
        return;
    }
    let origins = Origins::new(ranges, line_map);
    let remapper = origins.remapper(ranges, input, line_map);
    for node in inlines {
        walk_inline_locations_mut(node, &mut |loc| remapper.remap_one(loc));
    }
}

struct Remapper<'a> {
    input: &'a str,
    line_map: &'a LineMap,
    ranges: &'a [SourceRange],
    origins: &'a Origins,
    last_segment: Cell<usize>,
}

/// Both eager location rewriting and immutable reads use the same segment
/// cover. Only the former needs the parser's source ranges and lookup cache.
#[derive(Debug, Default)]
pub(crate) struct Origins {
    segments: Box<[Segment]>,
    ranges: Box<[Origin]>,
}

// The last entry is the end boundary and has no owner. Each lookup reads
// the offset and its owner together, including gaps between source files.
#[derive(Debug)]
struct Segment {
    start: usize,
    owner: Option<std::num::NonZeroUsize>,
}

impl Segment {
    fn range(&self) -> Option<usize> {
        self.owner.map(|id| id.get() - 1)
    }
}

#[derive(Debug)]
struct Origin {
    start: usize,
    offset: usize,
    merged_line: u32,
    line: u32,
    shift: isize,
    prefix_columns: u32,
    fallback: bool,
    chain: Option<Arc<Vec<String>>>,
}

impl Origins {
    pub(crate) fn new(ranges: &[SourceRange], line_map: &LineMap) -> Self {
        if ranges.is_empty() {
            return Self::default();
        }
        let mut chains: HashMap<&[String], Arc<Vec<String>>> = HashMap::new();
        // A single include and its line selections all share one chain.
        // Allocate the interning map only when another file appears.
        let mut first_chain: Option<Arc<Vec<String>>> = None;
        // "Which range contains offset X?" is a hot per-node lookup, and ranges can
        // nest/overlap: a nested include records a sub-range inside its parent, and
        // *after* it, so by "last-recorded (highest index) wins" the inner range is the
        // answer. Precompute a coordinate-compressed segment cover so the lookup is a
        // binary search (`map_offset` -> `covering_range_index`) instead of an O(R) scan.
        //
        // ranges (recorded order; r3 is a nested include inside r1):
        //   r0 [0,7)   r1 [7,19)   r2 [19,26)   r3 [10,15)      <- r3 recorded last
        //
        // boundaries = sort+dedup of every start & end:  [0, 7, 10, 15, 19, 26]
        // segments   = consecutive boundary pairs:        [0,7) [7,10) [10,15) [15,19) [19,26)
        // segment_cover (innermost range per segment):     r0    r1     r3      r1      r2
        //
        // Lookup: binary-search the offset to its segment, read that segment's range —
        // e.g. offset 12 -> segment [10,15) -> r3 (the nested include); offset 8 -> r1.
        let segments = Self::build_segment_cover(ranges);
        let ranges = ranges
            .iter()
            .map(|range| Origin {
                start: range.start_offset,
                offset: range.source_start_offset,
                merged_line: line_map.offset_to_line(range.start_offset),
                line: u32::try_from(range.start_line).unwrap_or(u32::MAX),
                shift: range.column_shift,
                prefix_columns: range.prefix_columns,
                fallback: range.include_fallback.is_some(),
                chain: if range.file_chain.is_empty() {
                    None
                } else {
                    let first =
                        first_chain.get_or_insert_with(|| Arc::new(range.file_chain.clone()));
                    let chain = if first.as_slice() == range.file_chain.as_slice() {
                        first
                    } else {
                        chains
                            .entry(range.file_chain.as_slice())
                            .or_insert_with(|| Arc::new(range.file_chain.clone()))
                    };
                    Some(Arc::clone(chain))
                },
            })
            .collect();

        Self { segments, ranges }
    }

    fn remapper<'a>(
        &'a self,
        ranges: &'a [SourceRange],
        input: &'a str,
        line_map: &'a LineMap,
    ) -> Remapper<'a> {
        Remapper {
            input,
            line_map,
            ranges,
            origins: self,
            last_segment: Cell::new(0),
        }
    }

    fn segment(&self, offset: usize) -> Option<usize> {
        self.segments
            .partition_point(|s| s.start <= offset)
            .checked_sub(1)
    }

    // Spans crossing include boundaries or synthetic scope controls need
    // both endpoints rewritten together, so leave those in the location walk.
    pub(crate) fn covers(&self, start: usize, end: usize, remapped: bool) -> bool {
        self.segment(start).is_some_and(|i| {
            let Some(origin) = self
                .segments
                .get(i)
                .and_then(Segment::range)
                .and_then(|index| self.ranges.get(index))
            else {
                return false;
            };
            // The location walk maps generated text to the whole directive.
            if origin.fallback {
                return false;
            }
            // Pending nodes have already gone through the source walk. A byte
            // offset can also be valid in the merged buffer by coincidence.
            // Index it only if looking it up again preserves every coordinate.
            (!remapped
                || (origin.start == origin.offset
                    && origin.merged_line == origin.line
                    && origin.shift == 0
                    && origin.prefix_columns == 0
                    && origin.chain.is_none()))
                && self
                    .segments
                    .get(i + 1)
                    .is_some_and(|next| end < next.start)
        })
    }

    fn origin(&self, offset: usize) -> Option<&Origin> {
        self.ranges
            .get(self.segments.get(self.segment(offset)?)?.range()?)
    }

    pub(crate) fn absolute(&self, offset: usize) -> usize {
        self.origin(offset)
            .filter(|r| r.shift == 0)
            .map_or(offset, |r| r.offset + (offset - r.start))
    }

    pub(crate) fn position(
        &self,
        offset: usize,
        line: u32,
        column: u32,
    ) -> (u32, u32, Option<&Arc<Vec<String>>>) {
        self.origin(offset).map_or((line, column, None), |r| {
            (
                r.line + line.saturating_sub(r.merged_line),
                shift_column(column, r.shift, r.prefix_columns),
                r.chain.as_ref(),
            )
        })
    }

    // Stamp in source order so an inner range replaces its parent. The
    // exclusive end ensures the last boundary never covers any offset.
    fn build_segment_cover(ranges: &[SourceRange]) -> Box<[Segment]> {
        let mut segments: Vec<_> = ranges
            .iter()
            .flat_map(|r| [r.start_offset, r.end_offset])
            .map(|start| Segment { start, owner: None })
            .collect();
        segments.sort_unstable_by_key(|s| s.start);
        segments.dedup_by_key(|s| s.start);
        for (index, range) in ranges.iter().enumerate() {
            let first = segments.partition_point(|s| s.start < range.start_offset);
            let end = segments.partition_point(|s| s.start < range.end_offset);
            if let Some(slots) = segments.get_mut(first..end) {
                for slot in slots {
                    slot.owner = std::num::NonZeroUsize::new(index + 1);
                }
            }
        }
        segments.into_boxed_slice()
    }
}

impl Remapper<'_> {
    /// Map one preprocessed byte offset to `(source_offset, source_line)` within its
    /// innermost containing range, plus that range — via a binary search over the
    /// precomputed segment cover (O(log R)). The source line goes through the shared
    /// [`LineMap::source_line`] so it can't drift from the diagnostic paths.
    fn map_offset(&self, abs: usize) -> Option<(usize, u32, usize)> {
        let range_index = covering_range_index(&self.origins.segments, abs, &self.last_segment)?;
        let range = self.ranges.get(range_index)?;
        let origin = self.origins.ranges.get(range_index)?;
        let source_line = self
            .line_map
            .source_line_from(origin.line, origin.merged_line, abs);
        Some((range.source_offset(abs), source_line, range_index))
    }

    fn source_start(&self, loc: &mut Location) -> Option<usize> {
        // A document can begin with generated include scope controls. Anchor
        // its start to the first authored range within the enclosing span.
        let segments = &self.origins.segments;
        let first = segments.partition_point(|s| s.start < loc.absolute_start);
        let start = segments
            .get(first..)?
            .iter()
            .find(|s| s.owner.is_some())
            .filter(|s| s.start <= loc.absolute_end)?
            .start;
        loc.absolute_start = start;
        loc.start = self.line_map.offset_to_position(start, self.input);
        Some(start)
    }

    fn source_end(&self, loc: &mut Location, probe: usize) -> usize {
        // Generated scope controls have no source. Keep enclosing spans anchored
        // to the last authored character before those controls.
        let segments = &self.origins.segments;
        let before = segments
            .partition_point(|s| s.start <= probe)
            .saturating_sub(1);
        let end = segments
            .get(..before)
            .and_then(|cover| cover.iter().rposition(|s| s.owner.is_some()))
            .and_then(|index| segments.get(index + 1))
            .and_then(|next| self.input.get(..next.start))
            .map(str::trim_end)
            .and_then(|prefix| prefix.char_indices().next_back())
            .map_or(probe, |(offset, _)| offset.max(loc.absolute_start));
        loc.absolute_end = end;
        loc.end = self.line_map.offset_to_position(end, self.input);
        end
    }

    /// Rewrite a single location in place. Start and end are each mapped through
    /// their own containing range — including the `file` — so a node that spans a
    /// file boundary (e.g. the document, or a section containing an `include::`)
    /// reports each endpoint's true file and line.
    fn remap_one(&self, loc: &mut Location) {
        if loc.is_unknown() {
            return;
        }
        let Some((src_start, start_line, start_range)) =
            self.map_offset(loc.absolute_start).or_else(|| {
                self.source_start(loc)
                    .and_then(|start| self.map_offset(start))
            })
        else {
            return;
        };
        // `absolute_end` is inclusive; probe the last byte (clamped) for its range.
        let end_probe = loc
            .absolute_end
            .min(self.input.len().saturating_sub(1))
            .max(loc.absolute_start);
        let (src_end, end_line, end_range) = self
            .map_offset(end_probe)
            .or_else(|| self.map_offset(self.source_end(loc, end_probe)))
            .unwrap_or((src_start, start_line, start_range));

        let Some((start, end)) = self.ranges.get(start_range).zip(self.ranges.get(end_range))
        else {
            return;
        };
        remap_endpoints(
            loc,
            (src_start, start_line, start),
            (src_end, end_line, end),
        );
        loc.start.file = self
            .origins
            .ranges
            .get(start_range)
            .and_then(|r| r.chain.clone());
        loc.end.file = self
            .origins
            .ranges
            .get(end_range)
            .and_then(|r| r.chain.clone());
    }
}

/// Apply each endpoint's source line, column, and byte mapping.
/// Reindented ranges retain their merged byte offsets.
pub(super) fn remap_endpoints(
    location: &mut Location,
    (start_offset, start_line, start_range): (usize, u32, &SourceRange),
    (end_offset, end_line, end_range): (usize, u32, &SourceRange),
) {
    location.start.line = start_line;
    location.end.line = if start_range.file_chain == end_range.file_chain {
        end_line.max(start_line)
    } else {
        end_line
    };
    let (start_offset, start_column) = match &start_range.include_fallback {
        Some(text) if location.absolute_start == start_range.start_offset + text.generated_len => {
            text.line_break
        }
        Some(_) => (start_range.source_start_offset, 1),
        None => (start_offset, location.start.column),
    };
    let (end_offset, end_column) = match &end_range.include_fallback {
        // A whole-line warning can include the separator. Only a span
        // for the break itself ends past the original directive.
        Some(text)
            if location.absolute_start == location.absolute_end
                && location.absolute_end == end_range.start_offset + text.generated_len =>
        {
            text.line_break
        }
        Some(text) => text.directive_end,
        None => (end_offset, location.end.column),
    };
    location.start.column = shift_column(
        start_column,
        start_range.column_shift,
        start_range.prefix_columns,
    );
    location.end.column =
        shift_column(end_column, end_range.column_shift, end_range.prefix_columns);
    if start_range.column_shift == 0 {
        location.absolute_start = start_offset;
    }
    if end_range.column_shift == 0 {
        location.absolute_end = end_offset.max(location.absolute_start);
    } else {
        location.absolute_end = location.absolute_end.max(location.absolute_start);
    }
}

/// Reuse the current segment when both endpoints belong to the same range.
fn covering_range_index(
    segments: &[Segment],
    abs: usize,
    last_segment: &Cell<usize>,
) -> Option<usize> {
    let cached = last_segment.get();
    if let Some(start) = segments.get(cached)
        && let Some(end) = segments.get(cached + 1)
        && abs >= start.start
        && abs < end.start
    {
        return start.range();
    }
    let segment = segments
        .partition_point(|s| s.start <= abs)
        .checked_sub(1)?;
    last_segment.set(segment);
    segments.get(segment)?.range()
}

fn shift_column(column: u32, column_shift: isize, prefix_columns: u32) -> u32 {
    let column = column.saturating_add(prefix_columns);
    if column_shift == 0 {
        return column;
    }
    let shifted = isize::try_from(column)
        .unwrap_or(isize::MAX)
        .saturating_sub(column_shift);
    u32::try_from(shifted.max(1)).unwrap_or(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range(start: usize, end: usize) -> SourceRange {
        SourceRange {
            include_fallback: None,
            start_offset: start,
            end_offset: end,
            file: None,
            file_chain: Vec::new(),
            start_line: 1,
            source_start_offset: 0,
            prefix_columns: 0,
            column_shift: 0,
        }
    }

    #[test]
    fn cross_file_endpoints_keep_independent_source_lines() {
        let input = "one\ntwo";
        let line_map = LineMap::new(input);
        let mut parent = range(0, 4);
        parent.start_line = 20;
        let mut included = range(4, input.len());
        included.start_line = 2;
        included.file_chain.push("part.adoc".into());
        let ranges = [parent, included];
        let origins = Origins::new(&ranges, &line_map);
        let remapper = origins.remapper(&ranges, input, &line_map);
        let mut location = Location {
            absolute_start: 0,
            absolute_end: input.len() - 1,
            start: line_map.offset_to_position(0, input),
            end: line_map.offset_to_position(input.len() - 1, input),
        };
        remapper.remap_one(&mut location);
        assert_eq!(location.start.line, 20);
        assert_eq!(location.end.line, 2);
        assert!(location.start.file.is_none());
        assert_eq!(
            location.end.file.as_deref().map(Vec::as_slice),
            Some(["part.adoc".to_string()].as_slice())
        );
    }

    /// The segment-cover lookup must resolve the same innermost (last-recorded)
    /// containing range as the original `iter().rev().find(contains)` scan, for nested,
    /// partially overlapping, and disjoint ranges alike.
    #[test]
    fn segment_cover_matches_linear_scan() {
        let raw = [
            range(0, 100),   // 0: outer
            range(10, 30),   // 1: nested in 0
            range(20, 25),   // 2: nested in 1
            range(50, 70),   // 3: sibling
            range(60, 110),  // 4: partial overlap with 3, extends past 0
            range(200, 210), // 5: disjoint
            range(40, 40),   // 6: zero-width (never contains)
        ];
        let input = "x".repeat(220);
        let line_map = LineMap::new(&input);
        let origins = Origins::new(&raw, &line_map);
        let remapper = origins.remapper(&raw, &input, &line_map);

        let last_segment = Cell::new(0);
        for abs in (0..220)
            .chain((0..220).rev())
            .chain((0..220).map(|offset| offset * 73 % 220))
            .flat_map(|offset| [offset, offset])
        {
            let got = covering_range_index(&origins.segments, abs, &last_segment);
            let expected = raw
                .iter()
                .enumerate()
                .rev()
                .find(|(_, r)| r.contains(abs))
                .map(|(index, _)| index);
            assert_eq!(got, expected, "offset {abs}");
            if got.is_none() {
                let mut location = Location {
                    absolute_start: abs,
                    absolute_end: input.len() - 1,
                    start: line_map.offset_to_position(abs, &input),
                    end: line_map.offset_to_position(input.len() - 1, &input),
                };
                let next = raw
                    .iter()
                    .filter(|range| {
                        range.start_offset < range.end_offset && range.start_offset >= abs
                    })
                    .map(|range| range.start_offset)
                    .min();
                assert_eq!(
                    remapper.source_start(&mut location),
                    next,
                    "next source at {abs}"
                );
                location.absolute_start = 0;
                let previous = raw
                    .iter()
                    .filter(|range| range.end_offset <= abs)
                    .map(|range| range.end_offset)
                    .max()
                    .map_or(abs, |end| end - 1);
                assert_eq!(
                    remapper.source_end(&mut location, abs),
                    previous,
                    "previous source at {abs}"
                );
            }
        }
    }

    #[test]
    fn generated_edges_keep_authored_unicode_endpoints() -> Result<(), Box<dyn std::error::Error>> {
        let input = "generated\nλ one.\ncontrol\nlast.\ntrailer";
        let start = input.find("λ one.").ok_or("missing first source")?;
        let last = input.find("last.").ok_or("missing last source")?;
        let mut first = range(start, start + "λ one.".len());
        first.start_line = 30;
        first.source_start_offset = 100;
        let mut final_range = range(last, last + "last.".len());
        final_range.start_line = 50;
        final_range.source_start_offset = 200;
        let ranges = [first, final_range];
        let line_map = LineMap::new(input);
        let origins = Origins::new(&ranges, &line_map);
        let remapper = origins.remapper(&ranges, input, &line_map);
        let mut location = Location {
            absolute_start: 0,
            absolute_end: input.len() - 1,
            start: line_map.offset_to_position(0, input),
            end: line_map.offset_to_position(input.len() - 1, input),
        };
        remapper.remap_one(&mut location);
        assert_eq!(
            (
                location.absolute_start,
                location.start.line,
                location.start.column
            ),
            (100, 30, 1)
        );
        assert_eq!(
            (
                location.absolute_end,
                location.end.line,
                location.end.column
            ),
            (204, 50, 5)
        );
        Ok(())
    }
}
