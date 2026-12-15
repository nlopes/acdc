use std::{cell::Cell, rc::Rc, sync::Arc};

use crate::{Position, model::SourceRange};

/// Pre-calculated line position map for efficient offset-to-position conversion.
///
/// `LineMap` scans the input once to build a sorted list of line start offsets
/// plus a per-line ASCII flag, then provides `O(log n)` line lookups and
/// `O(1)` column computation for the common all-ASCII case. Unicode columns
/// count from the last queried position on the same line, in either direction.
///
/// # Key Properties
///
/// - **Immutable**: Safe for use in PEG action blocks and backtracking parsers
/// - **Efficient**: `O(n)` construction, `O(log n)` line lookup, `O(1)` column
///   for ASCII lines, `O(line_length)` column for lines with non-ASCII content
/// - **UTF-8 aware**: Handles multi-byte characters correctly by falling back
///   to `chars().count()` on lines that are not pure ASCII
///
/// # Usage
///
/// ```ignore
/// let line_map = LineMap::new(input);
/// let position = line_map.offset_to_position(byte_offset, input);
/// ```
#[derive(Debug, Clone)]
pub(crate) struct LineMap {
    /// Byte offsets where each line starts in the input
    line_starts: Starts,
    pub(crate) dense: Option<Arc<DenseLines>>,
    /// Per-line flag: `true` when every byte of the line is ASCII (< 0x80).
    /// For ASCII lines, column is just `offset - line_start_byte` (no scan).
    /// Empty for all-ASCII input. Otherwise indexed by zero-based line number.
    line_is_ascii: Vec<bool>,
    /// Monotonic-access cache: the last resolved line index and the byte
    /// range `[start, end)` of that line. PEG parsing advances mostly
    /// forward, so consecutive lookups usually land on the same line or
    /// the next one — letting us skip the `O(log n)` binary search.
    /// Set to `None` before the first lookup.
    last_line: Cell<Option<CachedLine>>,
}

/// Inline parsing usually has just one line. Document-sized indexes can
/// be shared with the finished tree. Larger inputs still use full offsets.
#[derive(Debug, Clone)]
enum Starts {
    Single,
    Shared(Arc<[u32]>),
    Wide(Vec<usize>),
}

#[derive(Debug, Clone, Copy)]
struct CachedLine {
    line_idx: usize,
    range_start: usize,
    range_end: usize,
    /// Last UTF-8 boundary and its zero-based character column. Nearby lookups
    /// can count forward or backward instead of rescanning a long Unicode line.
    column_offset: usize,
    characters_before: usize,
}

/// Index dense ASCII by 64-byte chunks. A bit marks a newline. The
/// preceding line count and most recent line start allow random access
/// without walking earlier chunks, even for offsets after the last byte.
#[derive(Debug)]
pub(crate) struct DenseLines(Vec<Chunk>);

#[derive(Debug, Clone, Copy, Default)]
struct Chunk {
    mask: u64,
    line: u32,
    start: u32,
}

impl DenseLines {
    #[expect(
        clippy::indexing_slicing,
        reason = "there is always a chunk for the end of input"
    )]
    pub(crate) fn at(&self, offset: usize) -> (u32, u32) {
        let index = (offset / 64).min(self.0.len() - 1);
        let chunk = self.0[index];
        let before = if offset / 64 == index {
            chunk.mask & ((1u64 << (offset % 64)) - 1)
        } else {
            chunk.mask
        };
        let start = if before == 0 {
            chunk.start
        } else {
            u32::try_from(index * 64).unwrap_or_default() + (64 - before.leading_zeros())
        };
        (chunk.line + before.count_ones(), start)
    }
}

impl LineMap {
    /// At more than one newline per 16 bytes the bitmap costs less than
    /// storing each start as a u32. Share either index with the result.
    #[expect(
        clippy::indexing_slicing,
        reason = "chunks cover every byte and the end position"
    )]
    pub(crate) fn for_document(input: &str) -> Self {
        if input.len() >= u32::MAX as usize || (input.len() < 256 && !input.contains('\n')) {
            return Self::new(input);
        }
        let ascii = input.is_ascii();
        let newlines = memchr::memchr_iter(b'\n', input.as_bytes()).count();
        // Small ASCII documents can share the line index without first
        // allocating a growable buffer of offsets.
        if ascii && newlines < 16 {
            let mut starts = [0; 16];
            for (slot, i) in starts[1..]
                .iter_mut()
                .zip(memchr::memchr_iter(b'\n', input.as_bytes()))
            {
                *slot = u32::try_from(i + 1).unwrap_or_default();
            }
            return Self {
                line_starts: Starts::Shared(Arc::from(&starts[..=newlines])),
                line_is_ascii: Vec::new(),
                last_line: Cell::new(None),
                dense: None,
            };
        }
        if input.len() < 256 || !ascii || newlines <= input.len() / 16 {
            let mut starts = Vec::with_capacity(newlines + 1);
            let mut flags = Vec::new();
            starts.push(0);
            let breaks = memchr::memchr_iter(b'\n', input.as_bytes());
            if ascii {
                starts.extend(breaks.map(|i| u32::try_from(i + 1).unwrap_or_default()));
            } else {
                flags.reserve_exact(newlines + 1);
                let mut start = 0;
                for i in breaks {
                    flags.push(input.as_bytes()[start..i].is_ascii());
                    start = i + 1;
                    starts.push(u32::try_from(start).unwrap_or_default());
                }
                flags.push(input.as_bytes()[start..].is_ascii());
            }
            return Self {
                line_starts: Starts::Shared(starts.into()),
                line_is_ascii: flags,
                last_line: Cell::new(None),
                dense: None,
            };
        }
        let mut chunks = vec![Chunk::default(); input.len() / 64 + 1];
        for i in memchr::memchr_iter(b'\n', input.as_bytes()) {
            chunks[i / 64].mask |= 1 << (i % 64);
        }
        let mut start = 0;
        let mut line = 0;
        for (i, c) in chunks.iter_mut().enumerate() {
            c.line = line;
            c.start = start;
            line += c.mask.count_ones();
            if c.mask != 0 {
                start = u32::try_from(i * 64).unwrap_or_default() + (64 - c.mask.leading_zeros());
            }
        }
        Self {
            line_starts: Starts::Single,
            line_is_ascii: Vec::new(),
            last_line: Cell::new(None),
            dense: Some(Arc::new(DenseLines(chunks))),
        }
    }

    /// A single ASCII line has no offsets or column cache. Its map depends
    /// on neither the length nor the contents of the particular inline.
    pub(super) fn for_inline(input: &str) -> Rc<Self> {
        thread_local! {
            static SINGLE: Rc<LineMap> = Rc::new(LineMap::new(""));
        }
        let map = Self::new(input);
        if matches!(map.line_starts, Starts::Single)
            && let Ok(shared) = SINGLE.try_with(Rc::clone)
        {
            return shared;
        }
        Rc::new(map)
    }

    pub(crate) fn new(input: &str) -> Self {
        if input.is_ascii() {
            let mut lines = memchr::memchr_iter(b'\n', input.as_bytes());
            let line_starts = if let Some(first) = lines.next() {
                let mut starts = vec![0, first + 1];
                starts.extend(lines.map(|i| i + 1));
                Starts::Wide(starts)
            } else {
                Starts::Single
            };
            return Self {
                line_starts,
                dense: None,
                line_is_ascii: Vec::new(),
                last_line: Cell::new(None),
            };
        }
        let mut line_starts = vec![0];
        let mut line_is_ascii = Vec::new();
        let mut current_line_ascii = true;

        // Iterate raw bytes rather than char_indices: `\n` is always a
        // single-byte character in UTF-8, so we can't miss a line break,
        // and we can incrementally track ASCII-ness per line without a
        // second pass.
        for (i, &b) in input.as_bytes().iter().enumerate() {
            if b >= 0x80 {
                current_line_ascii = false;
            }
            if b == b'\n' {
                line_is_ascii.push(current_line_ascii);
                line_starts.push(i + 1); // Next line starts after the newline
                current_line_ascii = true;
            }
        }
        // Flush the trailing line (or the only line, if there is no newline).
        line_is_ascii.push(current_line_ascii);

        Self {
            line_starts: Starts::Wide(line_starts),
            dense: None,
            line_is_ascii,
            last_line: Cell::new(None),
        }
    }

    /// Share line starts with the finished document. All offsets
    /// have been checked to fit in `u32` before construction.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "input length checked before construction"
    )]
    pub(crate) fn shared_starts(&self) -> Arc<[u32]> {
        match &self.line_starts {
            Starts::Single => Arc::from([0]),
            Starts::Shared(starts) => Arc::clone(starts),
            Starts::Wide(starts) => starts.iter().map(|&start| start as u32).collect(),
        }
    }

    fn lookup<T: Copy>(
        starts: &[T],
        offset: usize,
        expand: impl Fn(T) -> usize,
    ) -> (usize, usize, usize) {
        let line = starts
            .partition_point(|&v| expand(v) <= offset)
            .saturating_sub(1);
        (
            line,
            starts.get(line).copied().map_or(0, &expand),
            starts.get(line + 1).copied().map_or(usize::MAX, expand),
        )
    }

    /// Resolve `offset` to a zero-based line index and its starting byte.
    ///
    /// Fast path: consecutive lookups on the same line hit the cache and skip
    /// the binary search. When the cache misses, falls back to
    /// `binary_search` and refreshes the cache so the next call on the same
    /// (or adjacent) line is O(1).
    fn line_for_offset(&self, offset: usize) -> (usize, usize) {
        if let Some(index) = &self.dense {
            let (line, start) = index.at(offset);
            return (line as usize, start as usize);
        }
        if let Some(cached) = self.last_line.get()
            && offset >= cached.range_start
            && offset < cached.range_end
        {
            return (cached.line_idx, cached.range_start);
        }

        let (line_idx, range_start, range_end) = match &self.line_starts {
            Starts::Single => return (0, 0),
            Starts::Shared(starts) => {
                // In a forward walk we already know the next line's start.
                // A blank line between paragraphs is common, so look one
                // line further before searching the entire document.
                if let Some(last) = self
                    .last_line
                    .get()
                    .filter(|last| offset >= last.range_end && last.range_end != usize::MAX)
                {
                    let next = last.line_idx + 1;
                    let end = starts.get(next + 1).map_or(usize::MAX, |&v| v as usize);
                    if offset < end {
                        (next, last.range_end, end)
                    } else if let Some(&v) = starts.get(next + 2)
                        && offset < v as usize
                    {
                        (next + 1, end, v as usize)
                    } else {
                        Self::lookup(starts, offset, |v| v as usize)
                    }
                } else {
                    Self::lookup(starts, offset, |v| v as usize)
                }
            }
            Starts::Wide(starts) => Self::lookup(starts, offset, |v| v),
        };

        self.last_line.set(Some(CachedLine {
            line_idx,
            range_start,
            range_end,
            column_offset: range_start,
            characters_before: 0,
        }));

        (line_idx, range_start)
    }

    /// Resolve a line number without calculating a character column.
    pub(super) fn offset_to_line(&self, offset: usize) -> u32 {
        let (line_idx, _) = self.line_for_offset(offset);
        u32::try_from(line_idx + 1).unwrap_or(u32::MAX)
    }

    /// Convert byte offset to `Position` using binary search — `O(log n)`
    /// line lookup, `O(1)` column for ASCII lines, `O(line_length)` column
    /// for lines with non-ASCII content in the worst case. Nearby Unicode
    /// lookups reuse the last character column. Safe for PEG backtracking.
    #[tracing::instrument(level = "trace", skip_all, fields(offset = offset))]
    pub(super) fn offset_to_position(&self, offset: usize, input: &str) -> Position {
        let (line_idx, line_start_byte) = self.line_for_offset(offset);
        let line = line_idx + 1;

        // Ensure the offset doesn't land in the middle of a multi-byte UTF-8 character.
        // If it does, round backward to the start of the current character.
        let adjusted_offset = if offset > input.len() {
            input.len()
        } else if input.is_char_boundary(offset) {
            offset
        } else {
            // Find the previous valid character boundary (start of current char)
            (0..=offset)
                .rev()
                .find(|&i| input.is_char_boundary(i))
                .unwrap_or(0)
        };

        // Fast path: if the containing line is pure ASCII, char count equals
        // byte count, so column is a subtraction. This avoids the per-call
        // `is_ascii()` scan (which itself is O(line_length)) plus the
        // `chars().count()` fallback scan — together the dominant hot spot
        // in large-document parses, accounting for ~24% of parser self-time
        // before this optimization.
        let chars_in_line = if self.line_is_ascii.is_empty()
            || self.line_is_ascii.get(line_idx).copied().unwrap_or(false)
        {
            adjusted_offset - line_start_byte
        } else {
            self.non_ascii_column(adjusted_offset, line_start_byte, input)
        };

        Position::new(
            u32::try_from(line).unwrap_or(u32::MAX),
            u32::try_from(chars_in_line + 1).unwrap_or(u32::MAX),
        )
    }

    fn non_ascii_column(&self, offset: usize, line_start: usize, input: &str) -> usize {
        let Some(mut cached) = self.last_line.get() else {
            return input
                .get(line_start..offset)
                .map_or(0, |text| text.chars().count());
        };
        let characters = if offset >= cached.column_offset {
            cached.characters_before
                + input
                    .get(cached.column_offset..offset)
                    .map_or(0, |text| text.chars().count())
        } else {
            cached.characters_before
                - input
                    .get(offset..cached.column_offset)
                    .map_or(0, |text| text.chars().count())
        };
        cached.column_offset = offset;
        cached.characters_before = characters;
        self.last_line.set(Some(cached));
        characters
    }

    /// Source line (1-indexed) for a preprocessed `offset` in a span that begins at
    /// origin line `start_line` and preprocessed line `preproc_start_line`: `start_line`
    /// plus the number of lines between the span start and `offset`.
    ///
    /// The remap and the diagnostics both call this (the latter via
    /// [`source_line`](Self::source_line)), so they count lines the same way and can't
    /// disagree for the same byte. Callers with the start line already cached (the remap,
    /// once per range) save a lookup by calling this instead of `source_line`.
    pub(super) fn source_line_from(
        &self,
        start_line: u32,
        preproc_start_line: u32,
        offset: usize,
    ) -> u32 {
        let offset_line = self.offset_to_line(offset);
        start_line + offset_line.saturating_sub(preproc_start_line)
    }

    /// Original-source line for a preprocessed `offset` inside `range`, deriving the
    /// range's preprocessed start line on the fly. Convenience over
    /// [`source_line_from`](Self::source_line_from) for callers without a cached start
    /// line (the rare diagnostic paths).
    pub(crate) fn source_line(&self, range: &SourceRange, offset: usize) -> u32 {
        let preproc_start_line = self.offset_to_line(range.start_offset);
        self.source_line_from(
            u32::try_from(range.start_line).unwrap_or(u32::MAX),
            preproc_start_line,
            offset,
        )
    }
}

#[cfg(test)]
mod tests;
