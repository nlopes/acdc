//! Table blocks and cell content.

pub(super) mod construction;
mod streaming;
#[cfg(test)]
mod tests;

use crate::{
    AttributeValue, Block, ColumnFormat, ColumnStyle, ColumnWidth, DocumentAttribute,
    DocumentAttributes, Error, FormatKind, HorizontalAlignment, InlineNode, Location, Paragraph,
    TableCell, TablePresentation, TableRow, Verbatim, VerticalAlignment, Warning, WarningKind,
    blocks::table::{CellSpecifier, MAX_TABLE_COLUMNS, ParsedCell},
    grammar::{
        ParserState,
        document::{
            delimited::{ContentParser, GrammarContent, check_delimiters},
            lines::parse_mapped_blocks,
        },
        document_parser,
        helpers::BlockParsingMetadata,
        inline_processing::{PreparedInlines, adjust_and_log_parse_error, plain_text},
        source::{MappedLine, MappedLines},
        state::BlockContext,
    },
    model::{CellContent, CellScope, Delimited, TableContent},
    preprocessor::is_line_comment,
};
use bumpalo::collections::Vec as BumpVec;
use std::{borrow::Cow, cell::RefCell, rc::Rc, sync::Arc};

use super::RecognitionError;
pub(super) use crate::model::InitialAttributes;

// Duplicates can share inline parsing within one source cell. Nested
// documents can share their starting attributes across the whole table.
#[derive(Default)]
struct CellCache<'a> {
    prepared: Option<Vec<PreparedTableCellParagraph<'a>>>,
    nested: Option<NestedDefaults<'a>>,
}

struct NestedDefaults<'a> {
    parent: Rc<DocumentAttributes<'a>>,
    attributes: Rc<DocumentAttributes<'a>>,
    initial: InitialAttributes<'a>,
}

impl<'a> CellCache<'a> {
    fn enter_nested(
        &mut self,
        attributes: &mut Rc<DocumentAttributes<'a>>,
    ) -> InitialAttributes<'a> {
        // Keeping the parent alive forces any edits through Rc::make_mut.
        // A different parent (e.g. after an extension edit) needs fresh defaults.
        self.nested
            .take_if(|cached| !Rc::ptr_eq(attributes, &cached.parent));
        let defaults = self.nested.get_or_insert_with(|| {
            let mut nested = (**attributes).clone();
            let initial = crate::document_attribute::initialize_nested_attributes(&mut nested);
            NestedDefaults {
                parent: Rc::clone(attributes),
                attributes: Rc::new(nested),
                initial: Arc::new(initial),
            }
        });
        *attributes = Rc::clone(&defaults.attributes);
        Arc::clone(&defaults.initial)
    }
}

/// The matched closing delimiter, or an unterminated table.
/// An unterminated table ends at end of input and produces a warning.
#[derive(Clone, Copy)]
pub(super) enum TableClosing<'a> {
    Terminated {
        close_delim: &'a str,
        close_start: usize,
    },
    Unterminated,
}

/// Source ranges and delimiters for a table block.
pub(super) struct TableParseParams<'a> {
    pub(super) start: usize,
    pub(super) offset: usize,
    pub(super) table_start: usize,
    pub(super) content_start: usize,
    pub(super) end: usize,
    pub(super) open_delim: &'a str,
    pub(super) content: &'a str,
    pub(super) default_separator: &'a str,
    pub(super) closing: TableClosing<'a>,
}

pub(super) struct TableSettings {
    pub(super) separator: String,
    pub(super) ncols: Option<usize>,
    pub(super) column_formats: Vec<ColumnFormat>,
}

pub(super) fn table_settings(
    state: &ParserState<'_>,
    block_metadata: &BlockParsingMetadata<'_>,
    table_location: &Location,
    default_separator: &str,
    report_warnings: bool,
) -> Result<TableSettings, Error> {
    let separator = if let Some(AttributeValue::String(sep)) =
        block_metadata.metadata.attributes.get("separator")
    {
        sep.to_string()
    } else if let Some(AttributeValue::String(format)) =
        block_metadata.metadata.attributes.get("format")
    {
        match &**format {
            "csv" => ",",
            "dsv" => ":",
            "tsv" => "\t",
            unknown_format => {
                if report_warnings {
                    state.add_warning(Warning::new(
                        WarningKind::TableUnknownFormat {
                            format: unknown_format.to_string(),
                        },
                        Some(state.create_error_source_location(table_location.clone())),
                    ));
                }
                default_separator
            }
        }
        .to_string()
    } else {
        default_separator.to_string()
    };

    let (ncols, column_formats) = if let Some(AttributeValue::String(cols)) =
        block_metadata.metadata.attributes.get("cols")
    {
        let cols = if cols.contains(' ') {
            Cow::Owned(cols.replace(' ', ""))
        } else {
            Cow::Borrowed(cols.as_ref())
        };
        let mut specs = Vec::new();
        let count_only = !cols.is_empty()
            && cols.bytes().all(|byte| byte.is_ascii_digit())
            && (cols.len() == 1 || !cols.starts_with('0'));
        if count_only {
            let count = cols.parse::<usize>().unwrap_or(MAX_TABLE_COLUMNS + 1);
            if count > MAX_TABLE_COLUMNS {
                return Err(table_limit_error(
                    state,
                    table_location.clone(),
                    "column count",
                    count,
                    MAX_TABLE_COLUMNS,
                ));
            }
            specs.resize(count, ColumnFormat::default());
        } else {
            for input in cols.split(if cols.contains(',') { ',' } else { ';' }) {
                let Some((multiplier, spec, width_error)) = parse_column_spec(input) else {
                    continue;
                };
                if report_warnings && let Some(width) = width_error {
                    state.add_warning(Warning::new(
                        WarningKind::ContentRecovery {
                            message: format!(
                                "table column width `{width}` exceeds the maximum of {}; using proportional width 1",
                                u32::MAX,
                            ).into(),
                        },
                        Some(state.create_error_source_location(table_location.clone())),
                    ));
                }
                let column_count = specs.len().saturating_add(multiplier);
                if column_count > MAX_TABLE_COLUMNS {
                    return Err(table_limit_error(
                        state,
                        table_location.clone(),
                        "column count",
                        column_count,
                        MAX_TABLE_COLUMNS,
                    ));
                }
                specs.extend(std::iter::repeat_n(spec, multiplier));
            }
        }

        ((!specs.is_empty()).then_some(specs.len()), specs)
    } else {
        (None, Vec::new())
    };

    Ok(TableSettings {
        separator,
        ncols,
        column_formats,
    })
}

fn table_limit_error(
    state: &ParserState<'_>,
    location: Location,
    resource: &str,
    requested: impl std::fmt::Display,
    limit: impl std::fmt::Display,
) -> Error {
    Error(crate::error::Detail::ResourceLimit(
        Box::new(state.create_error_source_location(location)),
        format!("table {resource} request of {requested} exceeds the maximum of {limit}"),
    ))
}

/// Read a complete `[multiplier*][halign][.valign][width][style]` record.
/// Invalid records contribute no columns, matching Asciidoctor.
/// Oversized widths retain the default width and return the authored value for a warning.
fn parse_column_spec(input: &str) -> Option<(usize, ColumnFormat, Option<&str>)> {
    let (multiplier, input) = if let Some((count, rest)) = input.split_once('*') {
        if count.is_empty() || !count.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        (count.parse().unwrap_or(MAX_TABLE_COLUMNS + 1), rest)
    } else {
        (1, input)
    };
    let alignment_end = input.len() - input.trim_start_matches(['<', '^', '>', '.']).len();
    let (alignment, mut rest) = input.split_at(alignment_end);
    let (horizontal, vertical) = match alignment.as_bytes() {
        [] => (None, None),
        [h @ (b'<' | b'^' | b'>')] | [h @ (b'<' | b'^' | b'>'), b'.'] => (Some(*h), None),
        [b'.', v @ (b'<' | b'^' | b'>')] => (None, Some(*v)),
        [h @ (b'<' | b'^' | b'>'), b'.', v @ (b'<' | b'^' | b'>')] => (Some(*h), Some(*v)),
        _ => return None,
    };
    let mut format = ColumnFormat {
        halign: match horizontal {
            Some(b'^') => HorizontalAlignment::Center,
            Some(b'>') => HorizontalAlignment::Right,
            _ => HorizontalAlignment::Left,
        },
        valign: match vertical {
            Some(b'^') => VerticalAlignment::Middle,
            Some(b'>') => VerticalAlignment::Bottom,
            _ => VerticalAlignment::Top,
        },
        ..ColumnFormat::default()
    };
    let mut width_error = None;
    if let Some(tail) = rest.strip_prefix('~') {
        format.width = ColumnWidth::Auto;
        rest = tail;
    } else {
        let width_end = rest.bytes().take_while(u8::is_ascii_digit).count();
        let (width, tail) = rest.split_at(width_end);
        let percentage = tail.starts_with('%') && !width.is_empty();
        rest = if percentage {
            tail.strip_prefix('%').unwrap_or(tail)
        } else {
            tail
        };
        if !width.is_empty() {
            match width.parse() {
                Ok(width) => {
                    format.width = if percentage {
                        ColumnWidth::Percentage(width)
                    } else {
                        ColumnWidth::Proportional(width)
                    };
                }
                Err(_) => width_error = Some(width),
            }
        }
    }
    format.style = match rest.as_bytes() {
        [] => ColumnStyle::Default,
        [style] if style.is_ascii_lowercase() => match style {
            b'a' => ColumnStyle::AsciiDoc,
            b'e' => ColumnStyle::Emphasis,
            b'h' => ColumnStyle::Header,
            b'l' => ColumnStyle::Literal,
            b'm' => ColumnStyle::Monospace,
            b's' => ColumnStyle::Strong,
            _ => ColumnStyle::Default,
        },
        _ => return None,
    };
    Some((multiplier, format, width_error))
}

/// Parse a table block with the selected separator and source ranges.
pub(super) fn parse_table_block_impl<'input>(
    params: &TableParseParams<'_>,
    state: &mut ParserState<'input>,
    block_metadata: &BlockParsingMetadata<'input>,
    direct: Option<&crate::storage::Direct<'input>>,
) -> Result<Block<'input>, Error> {
    parse_table_with_cells(params, state, block_metadata, &mut NativeCells(direct))
}

#[derive(Clone, Copy)]
struct CellSource<'a> {
    text: &'a str,
    offset: usize,
    lines: Option<MappedLines<'a>>,
}

impl<'a> CellSource<'a> {
    fn new(
        cell: &ParsedCell<'_>,
        separator: &str,
        table: MappedLines<'_>,
        state: &ParserState<'a>,
    ) -> Self {
        let content = cell.content.as_ref();
        let offset = cell.content_start;
        let start = table.offset(offset);
        let text = state
            .input
            .get(start..start + content.len())
            .filter(|text| *text == content)
            .unwrap_or_else(|| state.intern_str(content));
        let lines = if text.contains('\n') {
            Self::line_map(cell, separator, table, state)
        } else {
            None
        };
        Self {
            text,
            offset: start,
            lines,
        }
    }

    // Merge comment gaps (in the table body) and escaped separators (in
    // decoded cell text) in source order. The resulting map is cell-local.
    fn line_map(
        cell: &ParsedCell<'_>,
        separator: &str,
        table: MappedLines<'_>,
        state: &ParserState<'a>,
    ) -> Option<MappedLines<'a>> {
        let start = cell.content_start;
        let first = table.0.partition_point(|line| line.body <= start);
        let mut comments = table.0.iter().skip(first).peekable();
        let mut escapes = cell.escaped_positions(separator).peekable();
        let mut removed = 0;
        let mut retained = BumpVec::new_in(state.arena);
        loop {
            let until = escapes.peek().map_or(cell.content.len(), |pos| pos + 1);
            let next =
                if let Some(line) = comments.next_if(|line| line.body < start + until + removed) {
                    MappedLine {
                        body: line.body - start - removed,
                        source: line.source,
                    }
                } else if let Some(body) = escapes.next() {
                    removed += 1;
                    MappedLine {
                        body,
                        source: table.offset(start + body + removed),
                    }
                } else {
                    break;
                };
            if retained.is_empty() {
                retained.push(MappedLine {
                    body: 0,
                    source: table.offset(start),
                });
            }
            retained.push(next);
        }
        (!retained.is_empty()).then(|| MappedLines(retained.into_bump_slice()))
    }

    fn location(self, state: &ParserState<'a>) -> Location {
        if self.text.is_empty() {
            return state.create_location(self.offset, self.offset);
        }
        let end = self.lines.map_or(self.offset + self.text.len(), |map| {
            map.offset(self.text.len())
        });
        state.create_block_location(self.offset, end, 0)
    }

    fn parse_blocks(
        self,
        state: &mut ParserState<'a>,
        parse: impl FnOnce(
            &mut ParserState<'a>,
            usize,
        ) -> Result<Result<Vec<Block<'a>>, Error>, RecognitionError>,
    ) -> Result<Result<Vec<Block<'a>>, Error>, RecognitionError> {
        let Some(lines) = self.lines else {
            return parse(state, self.offset);
        };
        // Recovery uses the outer input and rolls back cell-local footnotes.
        let mut failure = None;
        let blocks = parse_mapped_blocks(state, self.text, lines, |state| {
            parse(state, 0).unwrap_or_else(|mut error| {
                error.location.offset = lines.offset(error.location.offset) - self.offset;
                failure = Some(error);
                Ok(Vec::new())
            })
        });
        failure.map_or(Ok(blocks), Err)
    }
}

/// Draft preserves line comments under SDR-10. Removing quote markers can
/// also expose comments in either mode. Filter before splitting cells.
fn table_body(content: &str, offset: usize) -> (Cow<'_, str>, Vec<MappedLine>) {
    if !(content.starts_with("//") || content.contains("\n//")) {
        return (Cow::Borrowed(content), Vec::new());
    }
    let mut text = String::new();
    let mut positions = vec![MappedLine { body: 0, source: 0 }];
    let mut copied = 0;
    let mut start = 0;
    for line in content.split_inclusive('\n') {
        let end = start + line.len();
        if is_line_comment(line) {
            text.push_str(&content[copied..start]);
            copied = end;
            positions.push(MappedLine {
                body: offset + text.len(),
                source: offset + end,
            });
        }
        start = end;
    }
    if copied == 0 {
        return (Cow::Borrowed(content), Vec::new());
    }
    text.push_str(&content[copied..]);
    (Cow::Owned(text), positions)
}

trait CellParser<'a> {
    fn store_direct(&self, _rows: &mut Vec<TableRow<'a>>, _columns: &[TableCell<'a>]) -> bool {
        false
    }
    fn begin_row(&mut self, _state: &ParserState<'a>) {}
    fn begin_cell(&mut self) {}
    fn parse(
        &mut self,
        source: CellSource<'a>,
        state: &mut ParserState<'a>,
        spec: &CellSpecifier,
        cache: &mut CellCache<'a>,
    ) -> Result<TableCell<'a>, Error>;
    fn finish_row(&mut self, _state: &mut ParserState<'a>, _destination: Option<RowDestination>) {}
}

#[derive(Clone, Copy)]
struct RowDestination {
    part: crate::extensions::TablePart,
    row: usize,
}

struct NativeCells<'b, 'a>(Option<&'b crate::storage::Direct<'a>>);

impl<'a> CellParser<'a> for NativeCells<'_, 'a> {
    fn store_direct(&self, rows: &mut Vec<TableRow<'a>>, columns: &[TableCell<'a>]) -> bool {
        self.0.is_some_and(|direct| direct.table_row(rows, columns))
    }

    fn parse(
        &mut self,
        source: CellSource<'a>,
        state: &mut ParserState<'a>,
        spec: &CellSpecifier,
        cache: &mut CellCache<'a>,
    ) -> Result<TableCell<'a>, Error> {
        parse_table_cell(source, state, spec, cache)
    }
}

#[allow(clippy::too_many_lines)]
fn parse_table_with_cells<'input>(
    params: &TableParseParams<'_>,
    state: &mut ParserState<'input>,
    block_metadata: &BlockParsingMetadata<'input>,
    cells: &mut impl CellParser<'input>,
) -> Result<Block<'input>, Error> {
    let &TableParseParams {
        start,
        offset,
        table_start,
        content_start,
        end,
        open_delim,
        content,
        default_separator,
        closing,
    } = params;

    let mut metadata = block_metadata.metadata.clone();
    metadata.move_positional_attributes_to_attributes();
    let presentation_defaults = TablePresentation::from_document(&state.document_attributes);
    let location = state.create_block_location(start, end, offset);
    let table_location = state.create_block_location(table_start, end, offset);
    let open_delimiter_location = state.create_location(
        table_start + offset,
        table_start + offset + open_delim.len().saturating_sub(1),
    );
    let close_delimiter_location = match closing {
        TableClosing::Terminated {
            close_delim,
            close_start,
        } => {
            check_delimiters(
                open_delim,
                close_delim,
                "table",
                state.create_error_source_location(state.create_block_location(start, end, offset)),
            )?;
            Some(state.create_block_location(close_start, end, offset))
        }
        TableClosing::Unterminated => {
            state.add_warning(Warning::new(
                WarningKind::UnterminatedTable {
                    delimiter: open_delim.to_string(),
                },
                Some(state.create_error_source_location(open_delimiter_location.clone())),
            ));
            None
        }
    };

    let TableSettings {
        separator,
        ncols,
        column_formats,
    } = table_settings(
        state,
        block_metadata,
        &table_location,
        default_separator,
        true,
    )?;

    let mut has_header = block_metadata.metadata.options.contains("header");

    // Keep the source span of an incomplete row for the warning.
    let mut dropped_span = None;
    let (body, positions) = table_body(content, content_start + offset);
    let lines = MappedLines(&positions);
    let raw_rows = TableContent::parse_rows_with_positions(
        &body,
        &separator,
        &mut has_header,
        content_start + offset,
        ncols,
        &mut dropped_span,
    )
    .map_err(|violation| {
        table_limit_error(
            state,
            state.create_location(lines.offset(violation.start), lines.offset(violation.end)),
            violation.resource,
            violation.requested,
            violation.limit,
        )
    })?;

    if let Some((start, end)) = dropped_span {
        state.add_warning(Warning::new(
            WarningKind::TableIncompleteRow,
            Some(state.create_error_source_location(
                state.create_location(lines.offset(start), lines.offset(end)),
            )),
        ));
    }

    // An explicit `noheader` overrides header detection.
    if block_metadata.metadata.options.contains("noheader") {
        has_header = false;
    }
    let has_footer = block_metadata.metadata.options.contains("footer");

    let mut header = None;
    let mut footer = None;

    let row_count = raw_rows.len();
    let mut rows = Vec::new();
    let mut scratch = Vec::new();

    // Track rowspan state: maps column positions to remaining rowspan count.
    // When a cell has rowspan > 1, we track how many more rows it occupies.
    // Each entry: (column_position, remaining_rows, colspan_width)
    let mut active_rowspans: Vec<(usize, usize, usize)> = Vec::new();

    let mut cache = CellCache::default();
    for (i, row) in raw_rows.into_iter().enumerate() {
        cells.begin_row(state);
        let is_header_row = has_header;
        // Each raw cell produces at least one `columns` entry; duplication
        // produces more but is bounded by the table's column limit.
        let mut columns = std::mem::take(&mut scratch);
        columns.reserve_exact(row.len());
        for cell in &row {
            let cell_count = if cell.spec.is_duplication {
                cell.spec.duplication_count
            } else {
                1
            };
            if cell_count == 0 {
                continue;
            }
            // Escaped separators and continuations can change the text.
            let source = CellSource::new(cell, &separator, lines, state);
            cells.begin_cell();
            cache.prepared = None;
            // Duplicates share source text, but each parse must apply its own
            // footnote and document-attribute effects.
            for _ in 0..cell_count {
                // Column defaults follow generated cell order; spans do not
                // advance this source-row index in asciidoctor.
                let column_index = columns.len();
                let mut spec = cell.spec;
                if is_header_row {
                    // Semantic header rows always use normal substitutions.
                    spec.style = None;
                } else if spec.style.is_none()
                    && let Some(col_format) = column_formats.get(column_index)
                    && col_format.style != ColumnStyle::Default
                {
                    spec.style = Some(col_format.style);
                }
                let parsed = cells.parse(source, state, &spec, &mut cache)?;
                columns.push(parsed);
            }
        }

        // Row location from first cell (falls back to the table location
        // if the row is empty, which shouldn't happen in practice).
        let row_location = if let Some(first) = row.first() {
            state.create_location(lines.offset(first.start), lines.offset(first.end))
        } else {
            table_location.clone()
        };

        let occupied_from_rowspans: usize = active_rowspans
            .iter()
            .map(|(_pos, _remaining, width)| *width)
            .sum();

        // Logical column count = columns occupied by rowspans + colspans of new cells
        let logical_col_count: usize =
            occupied_from_rowspans + columns.iter().map(|c| c.colspan).sum::<usize>();
        if logical_col_count > MAX_TABLE_COLUMNS {
            return Err(table_limit_error(
                state,
                row_location.clone(),
                "column count",
                logical_col_count.to_string(),
                MAX_TABLE_COLUMNS,
            ));
        }

        if let Some(ncols) = ncols
            && logical_col_count != ncols
        {
            let has_overflow = columns.iter().any(|c| c.colspan > ncols);
            if has_overflow {
                state.add_warning(Warning::new(
                    WarningKind::TableCellOverflow {
                        actual: logical_col_count,
                        expected: ncols,
                    },
                    Some(state.create_error_source_location(row_location)),
                ));
            } else {
                state.add_warning(Warning::new(
                    WarningKind::TableColumnCount {
                        actual: logical_col_count,
                        expected: ncols,
                        occupied_from_rowspans,
                    },
                    Some(state.create_error_source_location(row_location)),
                ));
            }
            cells.finish_row(state, None);
            continue;
        }

        // Update active rowspans for this row:
        // 1. Decrement remaining count for existing rowspans
        // 2. Remove rowspans that are now exhausted
        active_rowspans.retain_mut(|(_pos, remaining, _width)| {
            *remaining -= 1;
            *remaining > 0
        });

        // 3. Add new rowspans from current row's cells
        let mut col_position = 0;
        for (_, active_pos, _, colspan) in active_rowspans.iter().map(|(p, r, c)| (*p, *p, *r, *c))
        {
            if col_position == active_pos {
                col_position += colspan;
            }
        }
        for cell in &columns {
            // Skip over positions occupied by rowspans. Each skip moves past the
            // rowspan it hit, so no rowspan can be hit twice.
            for _ in 0..active_rowspans.len() {
                let Some((_, _, width)) = active_rowspans
                    .iter()
                    .find(|(pos, _, width)| col_position >= *pos && col_position < pos + width)
                else {
                    break;
                };
                col_position += width;
            }
            if cell.rowspan > 1 {
                active_rowspans.push((col_position, cell.rowspan - 1, cell.colspan));
            }
            col_position += cell.colspan;
        }

        if is_header_row {
            cells.finish_row(
                state,
                Some(RowDestination {
                    part: crate::extensions::TablePart::Head,
                    row: 0,
                }),
            );
            header = Some(TableRow { columns });
            has_header = false;
            continue;
        }

        if has_footer && i == row_count - 1 {
            cells.finish_row(
                state,
                Some(RowDestination {
                    part: crate::extensions::TablePart::Foot,
                    row: 0,
                }),
            );
            footer = Some(TableRow { columns });
            continue;
        }

        cells.finish_row(
            state,
            Some(RowDestination {
                part: crate::extensions::TablePart::Body,
                row: rows.len(),
            }),
        );
        if rows.is_empty() && cells.store_direct(&mut rows, &columns) {
            columns.clear();
            scratch = columns;
        } else {
            if rows.is_empty() {
                rows.reserve_exact(row_count);
            }
            rows.push(TableRow { columns });
        }
    }

    let mut table = TableContent::new(rows, table_location, &metadata, presentation_defaults);
    table.header = header;
    table.footer = footer;
    table.columns = column_formats;

    Ok(Block::DelimitedTable(crate::model::Table(Box::new(
        Delimited {
            source_text: None,
            metadata,
            delimiter: state.intern_str(open_delim).into(),
            body: table,
            title: block_metadata.title.clone(),
            location,
            open_delimiter_location: Some(open_delimiter_location),
            close_delimiter_location,
        },
    ))))
}

pub(super) fn finalize_footnotes(blocks: &mut [Block<'_>]) {
    crate::grammar::location_walk::try_walk_table_cells_mut(blocks, &mut |cell| {
        if let Some(scope) = &mut cell.scope {
            for definition in &mut scope.footnotes {
                super::references::finalize_footnote_text(
                    &mut definition.registration_substitutions,
                    std::sync::Arc::make_mut(&mut definition.content).inlines_mut(),
                );
            }
        }
        Ok(true)
    })
    .unwrap_or_else(|never: std::convert::Infallible| match never {});
}

/// Prepared content shared only by copies of one authored normal cell.
pub(super) struct PreparedTableCellParagraph<'a> {
    content: PreparedCellContent<'a>,
    location: Location,
}

enum PreparedCellContent<'a> {
    Inlines(PreparedInlines<'a>),
    Simple(Vec<InlineNode<'a>>),
}

impl<'a> PreparedTableCellParagraph<'a> {
    pub(super) fn new(
        state: &mut ParserState<'a>,
        start: usize,
        end: usize,
        offset: usize,
        content: &'a str,
    ) -> Result<Self, Error> {
        let metadata = BlockParsingMetadata::new(state.options.compatibility_mode);
        let prepared = PreparedCellContent::Inlines(PreparedInlines::new(
            state, &metadata, start, end, offset, content,
        )?);
        Ok(Self {
            content: prepared,
            location: state.create_block_location(start, end, offset),
        })
    }

    pub(super) fn parse(&self, state: &mut ParserState<'a>) -> Result<Block<'a>, Error> {
        let metadata = BlockParsingMetadata::new(state.options.compatibility_mode);
        let content = match &self.content {
            PreparedCellContent::Inlines(inlines) => inlines.parse(state, &metadata, false)?,
            PreparedCellContent::Simple(content) => content.clone(),
        };
        Ok(Block::Paragraph(Paragraph::new(
            content,
            self.location.clone(),
        )))
    }

    pub(super) fn retain_simple_content(&mut self, block: &Block<'a>) {
        if let PreparedCellContent::Inlines(inlines) = &self.content
            && inlines.is_simple_text()
            && let Block::Paragraph(paragraph) = block
            && simple_cell_nodes(paragraph.content.inlines())
        {
            self.content = PreparedCellContent::Simple(paragraph.content.clone().into_inlines());
        }
    }
}

fn simple_cell_nodes(nodes: &[InlineNode<'_>]) -> bool {
    nodes.iter().all(|node| match node {
        InlineNode::Plain(_) => true,
        InlineNode::Formatted(text)
            if matches!(
                text.kind,
                FormatKind::Bold | FormatKind::Italic | FormatKind::Monospace
            ) =>
        {
            text.id().is_none() && simple_cell_nodes(text.content.inlines())
        }
        InlineNode::Autolink(_)
        | InlineNode::Button(_)
        | InlineNode::CrossReference(_)
        | InlineNode::Footnote(_)
        | InlineNode::Icon(_)
        | InlineNode::Image(_)
        | InlineNode::IndexTerm(_)
        | InlineNode::KeyboardShortcut(_)
        | InlineNode::Link(_)
        | InlineNode::Mailto(_)
        | InlineNode::MenuPath(_)
        | InlineNode::Passthrough(_)
        | InlineNode::Stem(_)
        | InlineNode::UrlMacro(_)
        | InlineNode::Extension(_)
        | InlineNode::Symbol(_)
        | InlineNode::CharacterReference(_)
        | InlineNode::Raw(_)
        | InlineNode::Verbatim(_)
        | InlineNode::Formatted(_)
        | InlineNode::StandaloneCurvedApostrophe(_)
        | InlineNode::LineBreak(_)
        | InlineNode::Anchor(_)
        | InlineNode::Callout(_) => false,
    })
}

fn parse_normal_cell<'a>(
    content: &'a str,
    state: &mut ParserState<'a>,
    offset: usize,
    reuse: bool,
    prepared: &mut Option<Vec<PreparedTableCellParagraph<'a>>>,
) -> Result<CellContent<'a>, Error> {
    let allow_single = state.options.extensions.is_none();
    if let Some(paragraphs) = prepared {
        // Run every paragraph action before collecting errors, as the grammar does.
        return paragraphs
            .iter()
            .map(|paragraph| paragraph.parse(state))
            .collect::<Vec<_>>()
            .into_iter()
            .collect::<Result<Vec<_>, _>>()
            .map(|blocks| normal_cell_content(blocks, allow_single));
    }
    // A single, untransformed line has identical block and text spans.
    // Repeated cells, escaped separators and nested inputs need the source map.
    if !reuse
        && state.options.extensions.is_none()
        && state.input_origin.is_none()
        && plain_text(content)
        && !content.trim().is_empty()
        && state.input.get(offset..offset + content.len()) == Some(content)
    {
        let location = state.create_block_location(0, content.len(), offset);
        let text = InlineNode::Plain(crate::Plain {
            content: content.into(),
            escaped: false,
            location,
        });
        return Ok(CellContent::single(text, allow_single));
    }
    let mut capture = reuse.then(Vec::new);
    let result = document_parser::blocks_for_table_cell(content, state, offset, &mut capture);
    if result.as_ref().is_ok_and(Result::is_ok) {
        *prepared = capture;
    }
    result
        .unwrap_or_else(|error| {
            adjust_and_log_parse_error(
                &error,
                offset,
                state,
                "Failed parsing table cell content as blocks",
            );
            Ok(Vec::new())
        })
        .map(|blocks| normal_cell_content(blocks, allow_single))
}

// A plain or simply formatted cell has no anchors, references, footnotes
// or other context that needs a block during document finalization.
fn normal_cell_content(mut blocks: Vec<Block<'_>>, allow_single: bool) -> CellContent<'_> {
    if allow_single
        && let [Block::Paragraph(p)] = blocks.as_mut_slice()
        && p.metadata.is_default()
        && !p.title.is_present()
        && p.source_text.is_none()
        && simple_cell_nodes(p.content.inlines())
    {
        if let [node] = p.content.inlines()
            && node.location() == &p.location
            && let Some(node) = p.content.inlines_mut().pop()
        {
            return CellContent::Inline(node);
        }
        return CellContent::Paragraph {
            content: std::mem::take(&mut p.content),
            location: p.location.clone(),
        };
    }
    CellContent::Blocks(blocks)
}

fn parse_table_cell<'a>(
    source: CellSource<'a>,
    state: &mut ParserState<'a>,
    spec: &CellSpecifier,
    cache: &mut CellCache<'a>,
) -> Result<TableCell<'a>, Error> {
    parse_table_cell_with_parser(source, state, spec, cache, &mut GrammarContent)
}

fn nested_cell_content(mut blocks: Vec<Block<'_>>) -> CellContent<'_> {
    // A nested document often has just one block. Release the spare capacity
    // of the grammar's working list before retaining the row.
    blocks.shrink_to_fit();
    CellContent::Blocks(blocks)
}

fn parse_table_cell_with_parser<'a>(
    source: CellSource<'a>,
    state: &mut ParserState<'a>,
    spec: &CellSpecifier,
    cache: &mut CellCache<'a>,
    parser: &mut impl ContentParser<'a>,
) -> Result<TableCell<'a>, Error> {
    let make_cell = |blocks| {
        TableCell::with_format(
            blocks,
            spec.colspan,
            spec.rowspan,
            spec.halign,
            spec.valign,
            spec.style,
        )
    };
    // Literal cells keep their source text intact. Unlike listing blocks, they
    // do not run attribute, macro, quote, or callout substitutions.
    if spec.style == Some(ColumnStyle::Literal) {
        let text = InlineNode::Verbatim(Verbatim {
            content: source.text.into(),
            location: source.location(state),
        });
        let blocks = CellContent::single(text, state.options.extensions.is_none());
        return Ok(make_cell(blocks));
    }

    // Markdown blockquotes are only parsed when cell has AsciiDoc style ('a' prefix).
    // This matches asciidoctor behavior where `> text` is only a blockquote in 'a' style cells.
    let mut scope = None;
    let blocks = if spec.style == Some(ColumnStyle::AsciiDoc) {
        // Nested documents have their own attributes and parsing context.
        cache.prepared = None;
        // An AsciiDoc-style cell is a nested document. It inherits the outer
        // attributes, but its local attributes, section catalog, hard-break
        // state, and pending callout references do not escape into sibling cells or the
        // outer document.
        let next_number = state.footnote_tracker.borrow().next_number();
        let nested_tracker = Rc::new(RefCell::new(state.footnote_tracker.borrow_mut().nested()));
        let outer_tracker = std::mem::replace(&mut state.footnote_tracker, nested_tracker);
        let outer_attributes = Rc::clone(&state.document_attributes);
        let outer_parent_attributes = state
            .nested_parent_attributes
            .replace(Rc::clone(&state.document_attributes));
        let outer_hardbreaks = state.hardbreaks;
        let outer_reftext = state.body_reftext_source;
        let outer_context = std::mem::replace(&mut state.block_context, BlockContext::Document);
        let outer_toc_len = state.toc_entries.len();
        let outer_scope = state.source_scope_offset;
        if state.input_origin.is_some() {
            state.source_scope_offset = source.offset;
        }
        let outer_pending_callouts = std::mem::take(&mut state.pending_callouts);

        let mut initial_attributes = cache.enter_nested(&mut state.document_attributes);

        let outer_separator =
            std::mem::replace(&mut state.raw_cell_separator, parser.raw_cell_separator());
        let result = source.parse_blocks(state, |state, offset| {
            parser.nested_document(state, source.text, offset, &mut initial_attributes)
        });
        state.raw_cell_separator = outer_separator;

        if result.is_err() {
            state.footnote_tracker.borrow_mut().discard_definitions();
            outer_tracker.borrow_mut().set_next_number(next_number);
        }
        scope = Some(Box::new(CellScope {
            footnotes: std::mem::take(&mut state.footnote_tracker.borrow_mut().footnotes),
            initial_attributes,
        }));
        state.footnote_tracker = outer_tracker;
        state.document_attributes = outer_attributes;
        state.nested_parent_attributes = outer_parent_attributes;
        state.hardbreaks = outer_hardbreaks;
        state.body_reftext_source = outer_reftext;
        state.block_context = outer_context;
        state.toc_entries.truncate(outer_toc_len);
        state.source_scope_offset = outer_scope;
        state.pending_callouts = outer_pending_callouts;
        result.map(|blocks| blocks.map(nested_cell_content))
    } else if source.lines.is_some() {
        source
            .parse_blocks(state, |state, offset| {
                document_parser::blocks_for_table_cell(source.text, state, offset, &mut None)
            })
            .map(|blocks| {
                blocks.map(|blocks| normal_cell_content(blocks, state.options.extensions.is_none()))
            })
    } else {
        Ok(parse_normal_cell(
            source.text,
            state,
            source.offset,
            spec.is_duplication && spec.duplication_count > 1,
            &mut cache.prepared,
        ))
    }
    .unwrap_or_else(|error| {
        adjust_and_log_parse_error(
            &error,
            source.offset,
            state,
            "Failed parsing table cell content as blocks",
        );
        Ok(CellContent::Blocks(Vec::new()))
    })?;
    let mut column = make_cell(blocks);
    column.scope = scope;
    Ok(column)
}

pub(super) fn normalize_nested_header<'a>(
    state: &mut ParserState<'a>,
    header: Vec<Result<Block<'a>, Error>>,
    initial_attributes: &mut InitialAttributes<'a>,
) -> Result<Vec<Block<'a>>, Error> {
    let mut header = header.into_iter().collect::<Result<Vec<_>, _>>()?;
    // Avoid copying the shared snapshot when there is no TOC to normalize.
    if !state.document_attributes.contains_key("toc")
        && !state.document_attributes.contains_key("toc2")
    {
        return Ok(header);
    }
    let normalized = crate::document_attribute::normalize_toc_attributes(Rc::make_mut(
        &mut state.document_attributes,
    ));
    // Header entries replay their normalized values when converters enter the cell.
    for block in &mut header {
        if let Block::DocumentAttribute(event) = block
            && event.is_accepted()
            && let Some((_, assignment)) = normalized.iter().find(|(name, _)| *name == event.name)
        {
            *event = DocumentAttribute::accepted(
                event.name.clone(),
                assignment.clone(),
                event.location.clone(),
            );
        }
    }
    if !normalized.is_empty() {
        Arc::make_mut(initial_attributes).extend(normalized);
    }
    Ok(header)
}
