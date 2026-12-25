use std::borrow::Cow;

use crate::{ColumnStyle, HorizontalAlignment, VerticalAlignment, model::TableContent};

pub(crate) const MAX_TABLE_COLUMNS: usize = 100;
const MAX_TABLE_ROWS: usize = 1_000;

/// A cell part with its unescaped content and original start position.
struct CellPart<'a> {
    /// Unescaped content (e.g., `\|` becomes `|`)
    content: Cow<'a, str>,
    /// Start position in the original line
    start: usize,
}

/// Split a line by separator, respecting backslash escapes.
///
/// For PSV (`|`) and DSV (`:`), a backslash before the separator escapes it.
/// Returns parts with their original byte positions for accurate source mapping.
fn split_escaped(line: &str, separator: char) -> impl Iterator<Item = CellPart<'_>> {
    let mut separators = line.match_indices(separator);
    let mut next = Some(0);
    std::iter::from_fn(move || {
        let start = next.take()?;
        // With a backslash separator the escape consumes every doubled
        // backslash, and a single backslash stays literal.
        if separator == '\\' {
            return Some(CellPart {
                start,
                content: Cow::Owned(line.replace("\\\\", "\\")),
            });
        }
        let mut segment = start;
        let mut decoded = String::new();
        // Keep the original slice up to the first escaped separator. Offsets
        // always advance in the source, even when decoding shortens a cell.
        for (index, marker) in separators.by_ref() {
            let prefix = line.get(segment..index)?;
            if let Some(text) = prefix.strip_suffix('\\') {
                decoded.push_str(text);
                decoded.push(separator);
                segment = index + marker.len();
            } else {
                next = Some(index + marker.len());
                break;
            }
        }
        let end = next.map_or(line.len(), |offset| offset - separator.len_utf8());
        let tail = line.get(segment..end)?;
        let content = if segment == start {
            Cow::Borrowed(tail)
        } else {
            decoded.push_str(tail);
            Cow::Owned(decoded)
        };
        Some(CellPart { content, start })
    })
}

/// Decode escapes through the table lexer before interpreting raw cell syntax.
pub(crate) fn decode_cell_escapes(source: &str, separator: char) -> Cow<'_, str> {
    if !source.match_indices('\\').any(|(index, _)| {
        source
            .get(index + 1..)
            .is_some_and(|tail| tail.starts_with(separator))
    }) {
        return Cow::Borrowed(source);
    }
    let mut decoded = String::with_capacity(source.len());
    for (index, part) in split_escaped(source, separator).enumerate() {
        if index > 0 {
            decoded.push(separator);
        }
        decoded.push_str(&part.content);
    }
    Cow::Owned(decoded)
}

/// Split a single line into cell parts for line-per-row formats (DSV, TSV, or a
/// custom multi-character separator). Single-character separators honor `\`
/// escapes; multi-character separators are matched literally.
fn split_row_line<'a>(line: &'a str, separator: &str) -> Vec<CellPart<'a>> {
    match separator.chars().next() {
        Some(sep_char) if separator.len() == 1 => split_escaped(line, sep_char).collect(),
        Some(_) => split_multi_char(line, separator),
        None => vec![CellPart {
            content: Cow::Borrowed(line),
            start: 0,
        }],
    }
}

/// Split by a multi-character separator (no escape handling).
fn split_multi_char<'a>(line: &'a str, separator: &str) -> Vec<CellPart<'a>> {
    let mut parts = Vec::new();
    let mut last_end = 0;
    for (idx, _) in line.match_indices(separator) {
        parts.push(CellPart {
            content: line.get(last_end..idx).unwrap_or("").into(),
            start: last_end,
        });
        last_end = idx + separator.len();
    }
    parts.push(CellPart {
        content: line.get(last_end..).unwrap_or("").into(),
        start: last_end,
    });
    parts
}

/// Parse a CSV-style table body using the `csv` crate for full RFC 4180
/// compliance. Used for both CSV (`,`) and TSV (`\t`) — `delimiter` selects
/// which.
///
/// This handles multi-line quoted values, escaped quotes, and all CSV edge cases.
/// Returns rows with cells containing their content and accurate byte positions.
fn parse_csv_table(text: &str, base_offset: usize, delimiter: u8) -> Vec<Vec<CellPart<'static>>> {
    let text_bytes = text.as_bytes();
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true) // allow variable column counts
        .delimiter(delimiter)
        .from_reader(text_bytes);

    let mut rows = Vec::new();

    for result in reader.records() {
        let Ok(record) = result else {
            continue;
        };

        // Get the byte position where this record starts in the input
        let record_start = record
            .position()
            .map_or(0, |p| usize::try_from(p.byte()).unwrap_or(0));

        let mut cells = Vec::new();
        // csv reports the position before skipped blank records, including
        // the blank that separates a table header from the body.
        let mut scan_pos = record_start;
        while matches!(text_bytes.get(scan_pos), Some(b'\n' | b'\r')) {
            scan_pos += 1;
        }

        for field in &record {
            // Find actual field position by scanning the original text
            let (field_content_start, next_pos) =
                find_csv_field_position(text_bytes, scan_pos, field, delimiter);

            cells.push(CellPart {
                content: Cow::Owned(field.to_string()),
                start: base_offset + field_content_start,
            });

            scan_pos = next_pos;
        }

        rows.push(cells);
    }

    rows
}

/// Find the actual byte position of a CSV field's content in the original text.
///
/// Returns `(content_start, next_scan_position)` where:
/// - `content_start` is where the field's actual content begins (after opening quote if quoted)
/// - `next_scan_position` is where to start scanning for the next field
fn find_csv_field_position(
    text: &[u8],
    start: usize,
    expected_content: &str,
    delimiter: u8,
) -> (usize, usize) {
    let Some(&first_byte) = text.get(start) else {
        return (start, start);
    };

    if first_byte == b'"' {
        // Quoted field: content starts after the opening quote
        let content_start = start + 1;
        // Find the closing quote (handle escaped quotes "")
        let end_pos = find_closing_quote(text, start + 1);
        // Next field starts after closing quote and delimiter (or newline)
        let next_pos = skip_to_next_field(text, end_pos, delimiter);
        (content_start, next_pos)
    } else {
        // Unquoted field: content starts at current position
        let content_start = start;
        // Find end of field (delimiter or newline)
        let end_pos = find_unquoted_field_end(text, start, expected_content.len(), delimiter);
        // Next field starts after the separator
        let next_pos = skip_to_next_field(text, end_pos, delimiter);
        (content_start, next_pos)
    }
}

/// Find the closing quote of a quoted CSV field, handling escaped quotes (`""`).
fn find_closing_quote(text: &[u8], start: usize) -> usize {
    let mut bytes = text.iter().enumerate().skip(start);
    while let Some((pos, &byte)) = bytes.next() {
        if byte == b'"' {
            // Check if this is an escaped quote ("")
            if text.get(pos + 1) == Some(&b'"') {
                // Escaped quote - skip its second quote and continue
                bytes.next();
            } else {
                // Closing quote found
                return pos;
            }
        }
    }
    // No closing quote found - return end of text
    text.len()
}

/// Find the end of an unquoted CSV field.
fn find_unquoted_field_end(text: &[u8], start: usize, content_len: usize, delimiter: u8) -> usize {
    // The field ends at the delimiter, CR, LF, or content_len bytes (whichever comes first)
    let mut pos = start;
    let mut remaining = content_len;
    while let Some(&byte) = text.get(pos) {
        if byte == delimiter || byte == b'\n' || byte == b'\r' {
            return pos;
        }
        if remaining == 0 {
            return pos;
        }
        remaining = remaining.saturating_sub(1);
        pos += 1;
    }
    text.len()
}

/// Skip past the current field separator to find the start of the next field.
fn skip_to_next_field(text: &[u8], pos: usize, delimiter: u8) -> usize {
    let mut pos = pos;
    // Skip closing quote if present
    if text.get(pos) == Some(&b'"') {
        pos += 1;
    }
    // Skip the delimiter or newline characters
    while let Some(&byte) = text.get(pos) {
        if byte == delimiter {
            return pos + 1;
        }
        if byte == b'\r' || byte == b'\n' {
            // Skip CRLF or just LF
            if byte == b'\r' && text.get(pos + 1) == Some(&b'\n') {
                return pos + 2;
            }
            return pos + 1;
        }
        pos += 1;
    }
    pos
}

/// The delimiter byte for CSV-style (RFC 4180 quoted) formats, or `None` for
/// separators handled line-per-row. asciidoctor parses both CSV (`,`) and TSV
/// (`\t`) with the same quoting rules; DSV (`:`) and custom separators are not
/// quote-aware.
fn csv_style_delimiter(separator: &str) -> Option<u8> {
    match separator {
        "," => Some(b','),
        "\t" => Some(b'\t'),
        _ => None,
    }
}

/// Represents a parsed cell specifier with span, alignment, and style information.
///
/// In `AsciiDoc`, cell specifiers appear before the cell separator with format:
/// `[colspan][.rowspan][op][halign][valign][style]|`. Alignment without a span
/// can appear directly before the style and separator.
///
/// Examples:
/// - `2+|content` → colspan=2
/// - `.3+|content` → rowspan=3
/// - `2.3+|content` → colspan=2, rowspan=3
/// - `2+^.>s|content` → center, bottom, colspan=2, strong style
/// - `3*|content` → duplicate cell 3 times
#[derive(Debug, Clone, Copy)]
pub(crate) struct CellSpecifier {
    pub(crate) colspan: usize,
    pub(crate) rowspan: usize,
    pub(crate) halign: Option<HorizontalAlignment>,
    pub(crate) valign: Option<VerticalAlignment>,
    pub(crate) style: Option<ColumnStyle>,
    /// If true, this is a duplication specifier (`*`) rather than a span (`+`).
    pub(crate) is_duplication: bool,
    /// For duplication, this is the count (e.g., `3*` means 3 copies).
    pub(crate) duplication_count: usize,
}

impl Default for CellSpecifier {
    fn default() -> Self {
        Self {
            colspan: 1,
            rowspan: 1,
            halign: None,
            valign: None,
            style: None,
            is_duplication: false,
            duplication_count: 1,
        }
    }
}

/// Parse a single style letter into a `ColumnStyle`.
fn parse_style_byte(byte: u8) -> Option<ColumnStyle> {
    match byte {
        b'a' => Some(ColumnStyle::AsciiDoc),
        b'd' => Some(ColumnStyle::Default),
        b'e' => Some(ColumnStyle::Emphasis),
        b'h' => Some(ColumnStyle::Header),
        b'l' => Some(ColumnStyle::Literal),
        b'm' => Some(ColumnStyle::Monospace),
        b's' => Some(ColumnStyle::Strong),
        _ => None,
    }
}

impl CellSpecifier {
    /// Parse a cell specifier from the beginning of cell content.
    ///
    /// Returns the specifier and the offset where actual content begins. A
    /// specifier is only ever recognized as the line-leading token before a
    /// cell delimiter, so style-only specifiers (e.g. `s|` for strong) are
    /// always accepted here.
    /// Full pattern: `[colspan][.rowspan][+|*][halign][valign][style]`
    ///
    /// Examples:
    /// - `"2+rest"` → colspan=2
    /// - `".3+rest"` → rowspan=3
    /// - `"2.3+rest"` → colspan=2, rowspan=3
    /// - `"2+^.>srest"` → center, bottom, colspan=2, strong style
    /// - `"3*rest"` → `duplication_count`=3
    /// - `"plain"` → defaults (no specifier found)
    #[must_use]
    fn parse(content: &str) -> (Self, usize) {
        let bytes = content.as_bytes();
        let mut pos = 0;

        // Parse optional alignment markers
        let (halign, valign, align_end) = Self::parse_alignments(bytes, pos);
        pos = align_end;

        // Parse optional `colspan` (digits)
        let (colspan, colspan_end) = Self::parse_number(content, bytes, pos);
        pos = colspan_end;

        // Parse optional `rowspan` (dot followed by digits)
        let (rowspan, rowspan_end) = Self::parse_rowspan(content, bytes, pos);
        pos = rowspan_end;

        // Check for operator and build result
        Self::build(bytes, pos, colspan, rowspan, halign, valign)
    }

    /// Parse alignment markers at the current position.
    /// Returns `(halign, valign, new_position)`.
    fn parse_alignments(
        bytes: &[u8],
        mut pos: usize,
    ) -> (
        Option<HorizontalAlignment>,
        Option<VerticalAlignment>,
        usize,
    ) {
        let mut halign: Option<HorizontalAlignment> = None;
        let mut valign: Option<VerticalAlignment> = None;
        let markers = bytes.get(pos..).unwrap_or_default();
        let mut rest = markers;

        // Each recognized marker shortens `rest`. A dot followed by anything
        // other than `<`, `^` or `>` might be a rowspan, so it ends the scan.
        loop {
            rest = match rest {
                [b'<', tail @ ..] => {
                    halign = Some(HorizontalAlignment::Left);
                    tail
                }
                [b'^', tail @ ..] => {
                    halign = Some(HorizontalAlignment::Center);
                    tail
                }
                [b'>', tail @ ..] => {
                    halign = Some(HorizontalAlignment::Right);
                    tail
                }
                [b'.', b'<', tail @ ..] => {
                    valign = Some(VerticalAlignment::Top);
                    tail
                }
                [b'.', b'^', tail @ ..] => {
                    valign = Some(VerticalAlignment::Middle);
                    tail
                }
                [b'.', b'>', tail @ ..] => {
                    valign = Some(VerticalAlignment::Bottom);
                    tail
                }
                _ => break,
            };
        }

        pos += markers.len() - rest.len();
        (halign, valign, pos)
    }

    /// Return the end of the ASCII digit run starting at `pos`.
    fn digits_end(bytes: &[u8], pos: usize) -> usize {
        let digits = bytes
            .get(pos..)
            .unwrap_or_default()
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count();
        pos + digits
    }

    /// Parse a number (for colspan) at the current position.
    /// Returns `(parsed_value, new_position)`.
    fn parse_number(content: &str, bytes: &[u8], start: usize) -> (Option<usize>, usize) {
        let pos = Self::digits_end(bytes, start);
        let value = if pos > start {
            content
                .get(start..pos)
                .and_then(|s| s.parse::<usize>().ok())
        } else {
            None
        };
        (value, pos)
    }

    /// Parse `rowspan` (dot followed by digits) at the current position.
    /// Returns `(parsed_value, new_position)`.
    fn parse_rowspan(content: &str, bytes: &[u8], dot_pos: usize) -> (Option<usize>, usize) {
        if bytes.get(dot_pos) != Some(&b'.') {
            return (None, dot_pos);
        }

        let start = dot_pos + 1;
        let pos = Self::digits_end(bytes, start);

        if pos > start {
            let value = content
                .get(start..pos)
                .and_then(|s| s.parse::<usize>().ok());
            (value, pos)
        } else {
            // Dot without following digits - not a rowspan specifier
            (None, dot_pos)
        }
    }

    /// Build the final result based on parsed components.
    fn build(
        bytes: &[u8],
        mut pos: usize,
        colspan: Option<usize>,
        rowspan: Option<usize>,
        halign: Option<HorizontalAlignment>,
        valign: Option<VerticalAlignment>,
    ) -> (Self, usize) {
        let has_span_or_dup = colspan.is_some() || rowspan.is_some();
        let is_duplication = bytes.get(pos) == Some(&b'*');
        let is_span = bytes.get(pos) == Some(&b'+');

        if (is_span || is_duplication) && has_span_or_dup {
            pos += 1;

            // Asciidoctor places alignment after the span operator. Keep
            // accepting the older acdc alignment-first order as well.
            let (after_span_horizontal, after_span_vertical, alignment_end) =
                Self::parse_alignments(bytes, pos);
            pos = alignment_end;
            let halign = after_span_horizontal.or(halign);
            let valign = after_span_vertical.or(valign);

            // Parse optional style letter after operator
            let style = bytes.get(pos).and_then(|&b| parse_style_byte(b));
            if style.is_some() {
                pos += 1;
            }

            let spec = if is_duplication {
                Self {
                    colspan: 1,
                    rowspan: 1,
                    halign,
                    valign,
                    style,
                    is_duplication: true,
                    duplication_count: colspan.unwrap_or(1),
                }
            } else {
                Self {
                    colspan: colspan.unwrap_or(1),
                    rowspan: rowspan.unwrap_or(1),
                    halign,
                    valign,
                    style,
                    is_duplication: false,
                    duplication_count: 1,
                }
            };
            (spec, pos)
        } else if halign.is_some() || valign.is_some() {
            // Alignment without span operator - still valid.
            let style = bytes.get(pos).and_then(|&b| parse_style_byte(b));
            if style.is_some() {
                pos += 1;
            }
            (
                Self {
                    colspan: 1,
                    rowspan: 1,
                    halign,
                    valign,
                    style,
                    is_duplication: false,
                    duplication_count: 1,
                },
                pos,
            )
        } else if let Some(style) = bytes.get(pos).and_then(|&b| parse_style_byte(b)) {
            // Style-only specifier (e.g., `s|` for strong).
            pos += 1;
            (
                Self {
                    colspan: 1,
                    rowspan: 1,
                    halign: None,
                    valign: None,
                    style: Some(style),
                    is_duplication: false,
                    duplication_count: 1,
                },
                pos,
            )
        } else {
            // No valid specifier found
            (Self::default(), 0)
        }
    }
}

/// A parsed table cell with position, span, alignment, and style information.
///
/// `start` marks the document offset of the cell as a whole (the byte just
/// past the cell specifier and separator). `content_start` marks the offset
/// of the first byte of `content` in the document — they diverge when the
/// cell's content begins on a continuation line, e.g.:
///
/// ```text
/// a|              <- start points here (end of `a|`)
/// !===            <- content_start points here
/// ```
///
/// Recursive parsers consuming the cell content (in particular the
/// `AsciiDoc`-style `a|` cell) must use `content_start` so that diagnostics
/// resolve to the line of the offending token, not the cell's style prefix.
#[derive(Debug)]
pub(crate) struct ParsedCell<'a> {
    pub(crate) content: Cow<'a, str>,
    pub(crate) start: usize,
    pub(crate) content_start: usize,
    pub(crate) end: usize,
    pub(crate) spec: CellSpecifier,
}

impl ParsedCell<'_> {
    /// Only quoted CSV and TSV fields span lines. Each literal quote in
    /// such a field consumed a doubled quote in the source.
    pub(crate) fn escaped_positions(&self, separator: &str) -> impl Iterator<Item = usize> + '_ {
        let marker = if csv_style_delimiter(separator).is_some() {
            Some('"')
        } else {
            separator
                .chars()
                .next()
                .filter(|_| matches!(self.content, Cow::Owned(_)) && separator.len() == 1)
        };
        marker
            .into_iter()
            .flat_map(|ch| self.content.match_indices(ch).map(|(pos, _)| pos))
    }
}

#[derive(Debug)]
pub(crate) struct TableLimitViolation {
    pub(crate) resource: &'static str,
    pub(crate) requested: usize,
    pub(crate) limit: usize,
    pub(crate) start: usize,
    pub(crate) end: usize,
}

impl TableLimitViolation {
    const fn new(
        resource: &'static str,
        requested: usize,
        limit: usize,
        start: usize,
        end: usize,
    ) -> Self {
        Self {
            resource,
            requested,
            limit,
            start,
            end,
        }
    }
}

/// Check if a blank line after the first row indicates a header.
/// A header is indicated only if the first non-empty line after the blank
/// contains a separator. If it's a continuation line (no separator), it's content
/// that attaches to the previous cell, not a header indicator.
fn detect_header_after_first_row<'a>(
    lines: impl Iterator<Item = &'a str>,
    separator: &str,
) -> bool {
    for line in lines {
        let trimmed = line.trim_end();
        if !trimmed.is_empty() {
            return trimmed.contains(separator);
        }
    }
    false
}

/// Whether cell specifiers (`a|`, `2+|`, `.3+|`, `^|`, ...) are recognized for a
/// separator. Only PSV (`|`) and the nested separator (`!`) carry specifiers; DSV (`:`)
/// cells are always plain content.
fn separator_uses_specifiers(separator: &str) -> bool {
    matches!(separator, "|" | "!")
}

/// Split a part's content into `(content_before_spec, trailing_specifier)`.
///
/// A cell specifier (`2+`, `.3+`, `^`, `a`, ...) is recognized as the trailing token
/// immediately before the delimiter that ends the part, provided it is separated from the
/// cell content by whitespace (or a newline, or the start of the table body). This
/// matches asciidoctor: `cell 2+|next` makes `next` span two columns, while `|2+|`, where
/// `2+` sits flush against the opening delimiter, keeps `2+` as literal cell content. A
/// space *between* the specifier and the delimiter (`2+ |`) likewise makes it literal.
///
/// `allow_at_start` lets a specifier flush against the very start of the table
/// body (the leading part, before the first delimiter) be recognized, so
/// `2+|cell` and `a|cell` at the start of the body work.
fn extract_trailing_spec(content: &str, allow_at_start: bool) -> (&str, Option<CellSpecifier>) {
    // The specifier sits immediately before the delimiter: trailing whitespace
    // means the `|` is a plain cell break, not a spec terminator.
    if content.is_empty() || content.ends_with([' ', '\t']) {
        return (content, None);
    }
    // The candidate is the trailing run of non-whitespace characters.
    let token_start = content.rfind([' ', '\t', '\n']).map_or(0, |i| i + 1);
    let candidate = &content[token_start..];
    let (spec, spec_len) = CellSpecifier::parse(candidate);
    if spec_len == 0 || spec_len != candidate.len() {
        return (content, None);
    }
    // Only recognized when separated from the cell content: preceded by
    // whitespace/newline (`token_start > 0`) or sitting at the very start of the
    // table body (`allow_at_start`). A spec flush against the opening delimiter
    // (`|2+|`) is literal content.
    if token_start > 0 || allow_at_start {
        (&content[..token_start], Some(spec))
    } else {
        (content, None)
    }
}

/// The next cell boundary, using the same escaping and specifier rules as
/// complete table layout. Offsets refer to the original, still-escaped source.
pub(crate) fn next_cell_boundary(
    text: &str,
    separator: char,
    allow_at_start: bool,
) -> Option<(usize, usize, CellSpecifier)> {
    let mut parts = split_escaped(text, separator);
    let first = parts.next()?;
    let next = parts.next()?;
    let (kept, spec) = extract_trailing_spec(&first.content, allow_at_start);
    let marker = next.start.checked_sub(separator.len_utf8())?;
    let end = marker.checked_sub(first.content.len() - kept.len())?;
    Some((end, next.start, spec.unwrap_or_default()))
}

pub(crate) fn inferred_columns(source: &str, separator: &str) -> usize {
    first_line_column_count(source, separator)
}

pub(crate) fn implicit_header(lines: &[&str], separator: &str) -> bool {
    lines.first().is_some_and(|line| !line.trim().is_empty())
        && lines.get(1).is_some_and(|line| line.trim().is_empty())
        && detect_header_after_first_row(lines.iter().copied().skip(2), separator)
}

/// Scan the table body into a flat stream of cells.
///
/// The whole body is split on the separator (respecting `\|` escapes), so
/// newlines and blank lines are insignificant for cell boundaries — a cell's
/// content runs until the next unescaped delimiter, spanning as many physical
/// lines as needed. This mirrors asciidoctor's PSV/DSV model and is what makes
/// multi-line cells and rows split across lines parse correctly.
fn scan_cells(
    text: &str,
    separator: char,
    base_offset: usize,
) -> impl Iterator<Item = ParsedCell<'_>> {
    let mut parts = split_escaped(text, separator).peekable();
    // Only the specifier in front of the opening delimiter belongs to the table.
    let mut carried_spec = parts
        .next()
        .and_then(|part| extract_trailing_spec(&part.content, true).1);
    std::iter::from_fn(move || {
        let part = parts.next()?;
        let spec = carried_spec.take().unwrap_or_default();
        let (kept, trailing) = if parts.peek().is_some() {
            extract_trailing_spec(&part.content, false)
        } else {
            (part.content.as_ref(), None)
        };
        carried_spec = trailing;
        let start = base_offset + part.start;
        let content_start = start + (kept.len() - kept.trim_start().len());
        let content = match &part.content {
            Cow::Borrowed(text) => Cow::Borrowed(text.get(..kept.len())?.trim()),
            Cow::Owned(_) => Cow::Owned(kept.trim().to_owned()),
        };
        Some(ParsedCell {
            spec,
            start,
            content_start,
            end: content_start + content.len().saturating_sub(1),
            content,
        })
    })
}

/// Number of cells on the first non-empty physical line of the body.
///
/// asciidoctor derives the column count from the first line when no `cols`
/// attribute is present (e.g. one `|`-led cell per line with no `cols` yields a
/// single-column table).
fn first_line_column_count(text: &str, separator: &str) -> usize {
    let Some(sep_char) = separator.chars().next() else {
        return 0;
    };
    let first_line = text
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("");
    let parts = split_escaped(first_line, sep_char).count();
    if separator_uses_specifiers(separator) {
        // The leading part before the first delimiter is not a cell.
        parts.saturating_sub(1)
    } else {
        parts
    }
}

impl CellSpecifier {
    pub(crate) fn validate(self, start: usize, end: usize) -> Result<(), TableLimitViolation> {
        for (resource, requested, limit) in [
            ("column span", self.colspan, MAX_TABLE_COLUMNS),
            ("row span", self.rowspan, MAX_TABLE_ROWS),
            (
                "cell duplication",
                self.duplication_count,
                MAX_TABLE_COLUMNS,
            ),
        ] {
            if requested > limit {
                return Err(TableLimitViolation::new(
                    resource, requested, limit, start, end,
                ));
            }
        }
        Ok(())
    }
}

fn validate_row_widths(rows: &[Vec<ParsedCell<'_>>]) -> Result<(), TableLimitViolation> {
    if rows.len() > MAX_TABLE_ROWS {
        let (start, end) = rows
            .get(MAX_TABLE_ROWS)
            .and_then(|row| row.first().zip(row.last()))
            .map_or((0, 0), |(first, last)| (first.start, last.end));
        return Err(TableLimitViolation::new(
            "row count",
            rows.len(),
            MAX_TABLE_ROWS,
            start,
            end,
        ));
    }
    for row in rows {
        if row.len() > MAX_TABLE_COLUMNS {
            let (start, end) = row
                .first()
                .zip(row.last())
                .map_or((0, 0), |(first, last)| (first.start, last.end));
            return Err(TableLimitViolation::new(
                "column count",
                row.len(),
                MAX_TABLE_COLUMNS,
                start,
                end,
            ));
        }
    }
    Ok(())
}

/// Column placement shared by complete and cooperative table construction.
pub(crate) struct CellPlacement {
    columns: usize,
    column: usize,
    generated: usize,
    active: Vec<(usize, usize, usize)>,
    new_spans: Vec<(usize, usize, usize)>,
    filled: bool,
    rows: usize,
}

impl CellPlacement {
    pub(crate) fn new(columns: usize) -> Self {
        Self {
            columns: columns.max(1),
            column: 0,
            generated: 0,
            active: Vec::new(),
            new_spans: Vec::new(),
            filled: false,
            rows: 0,
        }
    }
    pub(crate) fn generated(&self) -> usize {
        self.generated
    }
    pub(crate) fn at_row_end(&mut self) -> bool {
        // Each pass skips at least one column, so `columns` passes always
        // suffice, and the loop ends even if the step is wrong.
        for _ in 0..self.columns {
            if self.column >= self.columns {
                break;
            }
            let Some(&(_, _, width)) = self
                .active
                .iter()
                .find(|(pos, _, width)| self.column >= *pos && self.column < pos + width)
            else {
                break;
            };
            self.column += width;
        }
        self.filled = self.column >= self.columns;
        self.filled
    }
    pub(crate) fn place(&mut self, spec: CellSpecifier) {
        let count = if spec.is_duplication {
            spec.duplication_count
        } else {
            1
        };
        let occupied = count.max(1) * spec.colspan.max(1);
        if spec.rowspan > 1 {
            self.new_spans
                .push((self.column, spec.rowspan - 1, occupied));
        }
        self.column += occupied;
        self.generated += count;
        self.filled = self.column >= self.columns;
    }
    pub(crate) fn finish_row(
        &mut self,
        start: usize,
        end: usize,
    ) -> Result<(), TableLimitViolation> {
        if self.rows == MAX_TABLE_ROWS {
            return Err(TableLimitViolation::new(
                "row count",
                self.rows + 1,
                MAX_TABLE_ROWS,
                start,
                end,
            ));
        }
        self.rows += 1;
        self.active.retain_mut(|(_, remaining, _)| {
            *remaining -= 1;
            *remaining > 0
        });
        self.active.append(&mut self.new_spans);
        self.column = 0;
        self.generated = 0;
        self.filled = false;
        Ok(())
    }
}

/// Group a flat cell stream into rows of `ncols` columns.
///
/// Placement is colspan-, duplication-, and rowspan-aware: a cell spanning
/// columns occupies them, a `k*` cell occupies `k` columns (and is expanded
/// downstream), and a `.n+` rowspan reserves its column position in the next
/// `n - 1` rows so those rows need fewer new cells. A trailing partial row that
/// cannot be completed is dropped, matching asciidoctor; its inclusive
/// `(start, end)` document offsets are written to `dropped` so the caller can
/// warn about it.
fn group_cells_into_rows<'a>(
    mut cells: impl Iterator<Item = ParsedCell<'a>>,
    ncols: usize,
    dropped: &mut Option<(usize, usize)>,
) -> Result<Vec<Vec<ParsedCell<'a>>>, TableLimitViolation> {
    let mut rows = Vec::new();
    let mut placement = CellPlacement::new(ncols);
    let mut next = cells.next();
    while next.is_some() {
        // Most rows have one cell per column. Bound the initial reservation
        // for tables with a large declared width or many spanning cells.
        let mut row = Vec::with_capacity(ncols.min(4));
        while !placement.at_row_end() {
            let Some(cell) = next.take() else {
                break;
            };
            cell.spec.validate(cell.start, cell.end)?;
            next = cells.next();
            placement.place(cell.spec);
            row.push(cell);
        }
        let span = row
            .first()
            .zip(row.last())
            .map(|(first, last)| (first.start, last.end));
        if !placement.filled && next.is_none() {
            *dropped = span;
            break;
        }
        let (start, end) = span.unwrap_or((0, 0));
        if let Err(limit) = placement.finish_row(start, end) {
            // Invalid cell specifiers take precedence over a row limit.
            for cell in next.into_iter().chain(cells) {
                cell.spec.validate(cell.start, cell.end)?;
            }
            return Err(limit);
        }
        rows.push(row);
    }
    Ok(rows)
}

impl TableContent<'_> {
    pub(crate) fn parse_rows_with_positions<'a>(
        text: &'a str,
        separator: &str,
        has_header: &mut bool,
        base_offset: usize,
        ncols: Option<usize>,
        dropped: &mut Option<(usize, usize)>,
    ) -> Result<Vec<Vec<ParsedCell<'a>>>, TableLimitViolation> {
        // CSV-style formats (CSV, TSV) need special handling for multi-line
        // quoted values.
        if let Some(delimiter) = csv_style_delimiter(separator) {
            let rows =
                Self::parse_csv_rows_with_positions(text, has_header, base_offset, delimiter);
            validate_row_widths(&rows)?;
            return Ok(rows);
        }

        // Implicit header: the first physical line is immediately followed by a
        // blank line (with a real row after it). A leading blank line means
        // there is no header. We only ever *set* the header here — an explicit
        // `options="header"` from the caller is left untouched.
        let mut lines = text.lines();
        if lines.next().is_some_and(|l| l.trim().is_empty()) {
            *has_header = false;
        } else if lines.next().is_some_and(|l| l.trim().is_empty())
            && detect_header_after_first_row(lines, separator)
        {
            tracing::debug!("Detected table header via blank line after first row");
            *has_header = true;
        }

        // PSV (`|`) and the nested separator (`!`) follow a flat cell-stream
        // model: newlines are insignificant and cells flow into rows by column
        // count. DSV (`:`), TSV (`\t`), and any custom separator are line-per-row.
        if !separator_uses_specifiers(separator) {
            let rows = Self::parse_delimited_rows(text.lines(), separator, base_offset);
            validate_row_widths(&rows)?;
            return Ok(rows);
        }

        // Column count: the `cols` attribute when given, otherwise the number of
        // cells on the first physical line (asciidoctor's implicit rule).
        let ncols = ncols
            .filter(|&n| n > 0)
            .unwrap_or_else(|| first_line_column_count(text, separator));
        if ncols > MAX_TABLE_COLUMNS {
            return Err(TableLimitViolation::new(
                "column count",
                ncols,
                MAX_TABLE_COLUMNS,
                base_offset,
                base_offset,
            ));
        }

        tracing::debug!(?has_header, ncols, "Starting table parsing");

        let Some(marker) = separator.chars().next() else {
            return Ok(Vec::new());
        };
        let cells = scan_cells(text, marker, base_offset);
        group_cells_into_rows(cells, ncols, dropped)
    }

    /// Parse a line-per-row table body (DSV, TSV, or a custom separator).
    ///
    /// Each non-empty line is one row; the separator splits cells within the
    /// line. These formats do not use cell specifiers.
    fn parse_delimited_rows<'a>(
        lines: impl Iterator<Item = &'a str>,
        separator: &str,
        base_offset: usize,
    ) -> Vec<Vec<ParsedCell<'a>>> {
        let mut rows = Vec::new();
        let mut offset = base_offset;
        for line in lines {
            if !line.trim().is_empty() {
                let cells: Vec<ParsedCell<'_>> = split_row_line(line, separator)
                    .into_iter()
                    .map(|part| {
                        let leading_ws = part.content.len() - part.content.trim_start().len();
                        let content = match part.content {
                            Cow::Borrowed(text) => Cow::Borrowed(text.trim()),
                            Cow::Owned(text) => Cow::Owned(text.trim().to_owned()),
                        };
                        let start = offset + part.start + leading_ws;
                        let end = if content.is_empty() {
                            start
                        } else {
                            start + content.len().saturating_sub(1)
                        };
                        ParsedCell {
                            content,
                            start,
                            content_start: start,
                            end,
                            spec: CellSpecifier::default(),
                        }
                    })
                    .collect();
                if !cells.is_empty() {
                    rows.push(cells);
                }
            }
            offset += line.len() + 1; // +1 for newline
        }
        rows
    }

    /// Parse CSV-style (CSV/TSV) table rows using the `csv` crate for RFC 4180
    /// compliance. `delimiter` is the field separator byte.
    ///
    /// This handles multi-line quoted values correctly by processing the entire
    /// table body at once rather than line-by-line.
    fn parse_csv_rows_with_positions(
        text: &str,
        has_header: &mut bool,
        base_offset: usize,
        delimiter: u8,
    ) -> Vec<Vec<ParsedCell<'static>>> {
        let csv_rows = parse_csv_table(text, base_offset, delimiter);
        // A blank second line can be inside a quoted field. Only a
        // complete first record on line one can be an implicit header.
        if text
            .lines()
            .nth(1)
            .is_some_and(|line| line.trim().is_empty())
            && csv_rows
                .first()
                .is_some_and(|row| row.iter().all(|cell| !cell.content.contains('\n')))
        {
            *has_header = true;
        }

        let mut rows = Vec::new();

        for csv_row in csv_rows {
            let mut cells = Vec::new();
            for part in csv_row {
                let content = part.content.trim();
                let start = part.start + (part.content.len() - part.content.trim_start().len());
                let end = if content.is_empty() {
                    start
                } else {
                    start + content.len().saturating_sub(1)
                };

                cells.push(ParsedCell {
                    content: Cow::Owned(content.to_string()),
                    start,
                    content_start: start,
                    end,
                    spec: CellSpecifier::default(),
                });
            }
            if !cells.is_empty() {
                rows.push(cells);
            }
        }

        rows
    }
}

#[cfg(test)]
#[allow(clippy::panic, clippy::indexing_slicing)]
mod tests {
    use super::*;

    fn parse_rows<'a>(
        input: &'a str,
        separator: &str,
        has_header: &mut bool,
        ncols: Option<usize>,
    ) -> Vec<Vec<ParsedCell<'a>>> {
        match TableContent::parse_rows_with_positions(
            input, separator, has_header, 0, ncols, &mut None,
        ) {
            Ok(rows) => rows,
            Err(error) => panic!("table should parse: {error:?}"),
        }
    }

    #[test]
    fn combined_span_accepts_canonical_and_legacy_alignment_order() {
        for source in ["2.2+^.^e", "^.^2.2+e"] {
            let (specifier, consumed) = CellSpecifier::parse(source);

            assert_eq!(consumed, source.len());
            assert_eq!(specifier.colspan, 2);
            assert_eq!(specifier.rowspan, 2);
            assert_eq!(specifier.halign, Some(HorizontalAlignment::Center));
            assert_eq!(specifier.valign, Some(VerticalAlignment::Middle));
            assert_eq!(specifier.style, Some(ColumnStyle::Emphasis));
            assert!(!specifier.is_duplication);
        }
    }

    #[test]
    fn only_escaped_parts_need_owned_text() {
        let mut parts = split_escaped(r"α|x\|y|β", '|');
        assert!(matches!(
            parts.next(),
            Some(CellPart {
                content: Cow::Borrowed("α"),
                start: 0
            })
        ));
        assert!(
            matches!(parts.next(), Some(CellPart { content: Cow::Owned(text), start: 3 }) if text == "x|y")
        );
        assert!(matches!(
            parts.next(),
            Some(CellPart {
                content: Cow::Borrowed("β"),
                start: 8
            })
        ));
        assert!(parts.next().is_none());
        let decoded: Vec<_> = split_escaped(r"a\\b\c", '\\')
            .map(|part| part.content)
            .collect();
        assert_eq!(decoded, [r"a\b\c"]);
    }

    #[test]
    fn split_escaped_psv_no_escapes() {
        let parts: Vec<_> = split_escaped("| cell1 | cell2 |", '|').collect();
        let [p0, p1, p2, p3] = parts.as_slice() else {
            panic!("expected 4 parts, got {}", parts.len());
        };
        assert_eq!(p0.content, "");
        assert_eq!(p1.content, " cell1 ");
        assert_eq!(p2.content, " cell2 ");
        assert_eq!(p3.content, "");
    }

    #[test]
    fn split_escaped_psv_with_escape() {
        let parts: Vec<_> = split_escaped(r"| cell with \| pipe | normal |", '|').collect();
        let [p0, p1, p2, p3] = parts.as_slice() else {
            panic!("expected 4 parts, got {}", parts.len());
        };
        assert_eq!(p0.content, "");
        assert_eq!(p1.content, " cell with | pipe ");
        assert_eq!(p2.content, " normal ");
        assert_eq!(p3.content, "");
    }

    #[test]
    fn split_escaped_dsv_no_escapes() {
        let parts: Vec<_> = split_escaped("cell1:cell2:cell3", ':').collect();
        let [p0, p1, p2] = parts.as_slice() else {
            panic!("expected 3 parts, got {}", parts.len());
        };
        assert_eq!(p0.content, "cell1");
        assert_eq!(p1.content, "cell2");
        assert_eq!(p2.content, "cell3");
    }

    #[test]
    fn split_escaped_dsv_with_escape() {
        let parts: Vec<_> = split_escaped(r"cell with \: colon:normal", ':').collect();
        let [p0, p1] = parts.as_slice() else {
            panic!("expected 2 parts, got {}", parts.len());
        };
        assert_eq!(p0.content, "cell with : colon");
        assert_eq!(p1.content, "normal");
    }

    #[test]
    fn split_escaped_backslash_not_before_separator() {
        // Backslash before non-separator should be preserved
        let parts: Vec<_> = split_escaped(r"cell\n with backslash|next", '|').collect();
        let [p0, p1] = parts.as_slice() else {
            panic!("expected 2 parts, got {}", parts.len());
        };
        assert_eq!(p0.content, r"cell\n with backslash");
        assert_eq!(p1.content, "next");
    }

    #[test]
    fn split_escaped_multiple_escapes() {
        let parts: Vec<_> = split_escaped(r"\|start\|middle\|end", '|').collect();
        let [p0] = parts.as_slice() else {
            panic!("expected 1 part, got {}", parts.len());
        };
        assert_eq!(p0.content, "|start|middle|end");
    }

    #[test]
    fn split_escaped_positions_tracked() {
        let parts: Vec<_> = split_escaped("ab|cd|ef", '|').collect();
        let [p0, p1, p2] = parts.as_slice() else {
            panic!("expected 3 parts, got {}", parts.len());
        };
        assert_eq!(p0.start, 0);
        assert_eq!(p1.start, 3); // after "ab|"
        assert_eq!(p2.start, 6); // after "ab|cd|"
    }

    /// Trailing content after a completed row — no leading separator — is
    /// attached to the last cell as a continuation paragraph. The blank
    /// line between the row and the trailing text must survive into the
    /// cell's string content so downstream rendering produces a second
    /// paragraph (matching asciidoctor's `<p class="tableblock">...</p>`
    /// pair).
    #[test]
    fn trailing_text_becomes_continuation_paragraph_of_last_cell() {
        let input = "| A | B\n\nTrailing\n";
        let mut has_header = false;
        let rows = parse_rows(input, "|", &mut has_header, None);
        let [row] = rows.as_slice() else {
            panic!("expected 1 row, got {}", rows.len());
        };
        let [a, b] = row.as_slice() else {
            panic!("expected 2 cells, got {}", row.len());
        };
        assert_eq!(a.content, "A");
        // The blank line boundary must be preserved so the cell content,
        // when later parsed as blocks, yields a second paragraph rather
        // than a single joined line.
        assert_eq!(b.content, "B\n\nTrailing");
    }

    /// The outer parse must not collapse a blank line that lives *inside*
    /// an `a`-cell's content. If it did, a nested table's own trailing
    /// continuation paragraph would disappear when the cell is re-parsed
    /// as `AsciiDoc` blocks.
    #[test]
    fn a_cell_preserves_blank_line_inside_nested_table_content() {
        let input = "a|\n!===\n! Inner A ! Inner B\n\nTrailing in inner cell\n!===\n";
        let mut has_header = false;
        let rows = parse_rows(input, "|", &mut has_header, Some(1));
        let [row] = rows.as_slice() else {
            panic!("expected 1 row, got {}", rows.len());
        };
        let [cell] = row.as_slice() else {
            panic!("expected 1 cell, got {}", row.len());
        };
        assert_eq!(
            cell.content,
            "!===\n! Inner A ! Inner B\n\nTrailing in inner cell\n!===",
        );
    }

    /// A cell whose content continues on the next line (no separator on that
    /// line) belongs to the same cell — newlines do not delimit cells.
    #[test]
    fn multiline_cell_content_stays_in_one_cell() {
        let input = "| a | b\nstill b\n| c | d\n";
        let mut has_header = false;
        let rows = parse_rows(input, "|", &mut has_header, Some(2));
        let contents: Vec<Vec<&str>> = rows
            .iter()
            .map(|r| r.iter().map(|c| c.content.as_ref()).collect())
            .collect();
        assert_eq!(contents, vec![vec!["a", "b\nstill b"], vec!["c", "d"]]);
    }

    /// A logical row split so later cells start with a delimiter on their own
    /// line still groups into one row by column count.
    #[test]
    fn row_split_across_lines_groups_by_column_count() {
        let input = "| a\n| b\n| c\n| d\n";
        let mut has_header = false;
        let rows = parse_rows(input, "|", &mut has_header, Some(2));
        let contents: Vec<Vec<&str>> = rows
            .iter()
            .map(|r| r.iter().map(|c| c.content.as_ref()).collect())
            .collect();
        assert_eq!(contents, vec![vec!["a", "b"], vec!["c", "d"]]);
    }

    /// Rowspans reserve their column in following rows, so those rows need
    /// fewer new cells — the flat stream must group accordingly.
    #[test]
    fn rowspan_aware_grouping() {
        let input = ".2+| spans | b | c\n| e | f\n| g | h | i\n";
        let mut has_header = false;
        let rows = parse_rows(input, "|", &mut has_header, Some(3));
        let contents: Vec<Vec<&str>> = rows
            .iter()
            .map(|r| r.iter().map(|c| c.content.as_ref()).collect())
            .collect();
        assert_eq!(
            contents,
            vec![vec!["spans", "b", "c"], vec!["e", "f"], vec!["g", "h", "i"]]
        );
        assert_eq!(rows[0][0].spec.rowspan, 2);
    }

    /// TSV fields use the same RFC 4180 quoting as CSV: a `"…"`-quoted value can
    /// span lines and the quotes are stripped (matching asciidoctor), rather
    /// than being split at the newline.
    #[test]
    fn tsv_quoted_field_spans_lines() {
        let input = "a\t\"line1\nline2\"\nb\tc\n";
        let mut has_header = false;
        let rows = parse_rows(input, "\t", &mut has_header, None);
        let contents: Vec<Vec<&str>> = rows
            .iter()
            .map(|r| r.iter().map(|c| c.content.as_ref()).collect())
            .collect();
        assert_eq!(contents, vec![vec!["a", "line1\nline2"], vec!["b", "c"]]);
    }
}
