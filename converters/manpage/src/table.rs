//! Table rendering for manpages using the tbl preprocessor.
//!
//! Tables are rendered using `.TS`/`.TE` macros which are processed by the
//! `tbl` preprocessor before groff. Colspan and rowspan are supported via
//! per-row format lines using `s` (horizontal span) and `^` (vertical span).

use std::io::Write;

use acdc_converters_core::{
    Diagnostics, TraversalContext,
    table::{CellKind, GridRow, column_count, column_widths, grid_rows},
};
use acdc_parser::{
    ColumnStyle, ColumnWidth, HorizontalAlignment, TableFrame, TableGrid, TablePresentation,
    TableStripes, VerticalAlignment,
    ast::{
        AttributeValueRef, AttributesRef, BlockKind, ColumnFormatRef, TableCellRef, TableRef,
        TableRowRef,
    },
};

use crate::{Error, ManpageVisitor};

/// Map horizontal alignment to tbl format character.
fn alignment_prefix(halign: HorizontalAlignment) -> &'static str {
    match halign {
        HorizontalAlignment::Left => "l",
        HorizontalAlignment::Center => "c",
        HorizontalAlignment::Right => "r",
    }
}

fn vertical_alignment_modifier(valign: VerticalAlignment) -> &'static str {
    match valign {
        VerticalAlignment::Top => "t",
        VerticalAlignment::Middle => "",
        VerticalAlignment::Bottom => "d",
    }
}

fn effective_halign(
    cell: TableCellRef<'_>,
    column: Option<ColumnFormatRef<'_>>,
) -> HorizontalAlignment {
    cell.halign()
        .unwrap_or_else(|| column.map_or(HorizontalAlignment::Left, ColumnFormatRef::halign))
}

fn effective_valign(
    cell: TableCellRef<'_>,
    column: Option<ColumnFormatRef<'_>>,
) -> VerticalAlignment {
    cell.valign()
        .unwrap_or_else(|| column.map_or(VerticalAlignment::Top, ColumnFormatRef::valign))
}

fn effective_style(cell: TableCellRef<'_>, column: Option<ColumnFormatRef<'_>>) -> ColumnStyle {
    cell.style()
        .unwrap_or_else(|| column.map_or(ColumnStyle::Default, ColumnFormatRef::style))
}

fn push_format_entry(
    output: &mut String,
    kind: &CellKind,
    cell: Option<TableCellRef<'_>>,
    column: Option<ColumnFormatRef<'_>>,
    width: &str,
    is_header: bool,
) {
    match kind {
        CellKind::Content { .. } => {
            let Some(cell) = cell else {
                output.push('l');
                return;
            };
            output.push_str(alignment_prefix(effective_halign(cell, column)));
            output.push_str(vertical_alignment_modifier(effective_valign(cell, column)));
            if is_header {
                output.push('B');
            }
            output.push_str(width);
        }
        CellKind::HSpan => output.push('s'),
        CellKind::VSpan => output.push('^'),
    }
}

fn has_hspan_origin(
    grid: &[GridRow<TableRowRef<'_>>],
    row_index: usize,
    column_index: usize,
) -> bool {
    // Walk upward through VSpan cells. A row index past the grid has nothing
    // above it to trace.
    let Some(rows_above) = grid.get(..row_index) else {
        return false;
    };
    for row in rows_above.iter().rev() {
        match row.cells.get(column_index) {
            Some(CellKind::VSpan) => {}
            Some(CellKind::HSpan) => return true,
            Some(CellKind::Content { .. }) | None => return false,
        }
    }
    false
}

fn format_row(
    output: &mut String,
    grid: &[GridRow<TableRowRef<'_>>],
    row_index: usize,
    table: TableRef<'_>,
    width_modifiers: &[String],
    presentation: TablePresentation,
    allbox: bool,
) {
    let Some(row) = grid.get(row_index) else {
        return;
    };
    let side_frame = !allbox && matches!(presentation.frame(), TableFrame::Sides);
    let column_rules =
        !allbox && matches!(presentation.grid(), TableGrid::All | TableGrid::Columns);
    if side_frame {
        output.push_str("| ");
    }
    let mut cells = row.ast_row.cells().enumerate();
    let mut columns = table.columns();
    for (column_index, kind) in row.cells.iter().enumerate() {
        if column_index > 0 {
            let spans_boundary = matches!(kind, CellKind::HSpan)
                || matches!(kind, CellKind::VSpan)
                    && has_hspan_origin(grid, row_index, column_index);
            if column_rules && !spans_boundary {
                output.push_str("| ");
            }
        }
        let column = columns.next();
        let cell = if let CellKind::Content { cell_index } = kind {
            cells
                .find(|(index, _)| index == cell_index)
                .map(|(_, cell)| cell)
        } else {
            None
        };
        push_format_entry(
            output,
            kind,
            cell,
            column,
            width_modifiers.get(column_index).map_or("", String::as_str),
            row.is_header,
        );
        if column_index + 1 < row.cells.len() {
            output.push(' ');
        }
    }
    if side_frame {
        output.push_str(" |");
    }
}

fn warn_once(diagnostics: &mut Diagnostics<'_>, message: &'static str, advice: &'static str) {
    if !diagnostics
        .warnings()
        .iter()
        .any(|warning| warning.message == message)
    {
        diagnostics.warn_with_advice(message, advice);
    }
}

fn parse_table_width(
    attributes: AttributesRef<'_>,
    diagnostics: &mut Diagnostics<'_>,
) -> Option<u32> {
    let width = attributes
        .get("width")
        .and_then(AttributeValueRef::as_str)?;
    let value = width.trim().trim_end_matches('%');
    match value.parse::<u32>() {
        Ok(width) if width > 0 => Some(width.min(100)),
        Ok(_) | Err(_) => {
            warn_once(
                diagnostics,
                "table width is not a positive percentage; using content-determined width",
                "Set `width` to a percentage from 1% through 100%, or use `%autowidth`.",
            );
            None
        }
    }
}

struct WidthPlan {
    modifiers: Vec<String>,
    expand: bool,
}

fn width_plan(
    table: TableRef<'_>,
    num_cols: usize,
    attributes: AttributesRef<'_>,
    diagnostics: &mut Diagnostics<'_>,
) -> WidthPlan {
    let has_width_attribute = attributes.contains("width");
    let requested_width = parse_table_width(attributes, diagnostics);
    let autowidth = matches!(attributes.get("opts"), Some(acdc_parser::ast::AttributeValueRef::Tokens(tokens)) if tokens.iter().any(|value| value == "autowidth"))
        && !matches!(attributes.get("role"), Some(acdc_parser::ast::AttributeValueRef::Tokens(tokens)) if tokens.iter().any(|value| value == "stretch"))
        && !has_width_attribute;
    let stretches = matches!(attributes.get("role"), Some(acdc_parser::ast::AttributeValueRef::Tokens(tokens)) if tokens.iter().any(|value| value == "stretch"))
        || !autowidth && (!has_width_attribute || requested_width == Some(100));
    let has_nondefault_column_width = table
        .columns()
        .any(|column| column.width() != ColumnWidth::default());

    if autowidth && !has_nondefault_column_width {
        return WidthPlan {
            modifiers: vec![String::new(); num_cols],
            expand: false,
        };
    }
    if stretches && !has_nondefault_column_width {
        return WidthPlan {
            modifiers: vec!["x".to_string(); num_cols],
            expand: false,
        };
    }
    if !has_nondefault_column_width && requested_width.is_none() {
        return WidthPlan {
            modifiers: vec![String::new(); num_cols],
            expand: false,
        };
    }

    let widths = if table.columns().next().is_none() {
        let divisor = f64::from(u32::try_from(num_cols.max(1)).unwrap_or(u32::MAX));
        vec![Some(100.0 / divisor); num_cols]
    } else {
        column_widths(table.columns())
    };
    let nominal_width = 60.0 * f64::from(requested_width.unwrap_or(100)) / 100.0;
    let modifiers = (0..num_cols)
        .map(|index| {
            widths
                .get(index)
                .copied()
                .flatten()
                .map_or_else(String::new, |width| {
                    format!("w({:.0}n)", (nominal_width * width / 100.0).max(1.0))
                })
        })
        .collect();

    WidthPlan {
        modifiers,
        expand: stretches,
    }
}

fn table_is_centered(attributes: AttributesRef<'_>, diagnostics: &mut Diagnostics<'_>) -> bool {
    let alignment = attributes.get("align").and_then(AttributeValueRef::as_str);
    let float = attributes.get("float").and_then(AttributeValueRef::as_str);
    if attributes.contains("float") {
        warn_once(
            diagnostics,
            "table floats are not supported by portable roff; preserving table alignment without text wrapping",
            "Use `align=left` or `align=center` when text wrapping around the table is not required.",
        );
    }

    let Some(value) = alignment.or(float) else {
        return false;
    };
    match value {
        "left" => false,
        "center" => true,
        "right" if alignment.is_none() => false,
        "right" => {
            warn_once(
                diagnostics,
                "right table alignment is not supported by portable tbl; using left alignment",
                "Use `align=left` or `align=center` for consistent GNU groff and mandoc output.",
            );
            false
        }
        _ => {
            warn_once(
                diagnostics,
                "unsupported table alignment; using left alignment",
                "Set `align` to `left` or `center` for portable manpage output.",
            );
            false
        }
    }
}

fn has_rowspans(table: TableRef<'_>) -> bool {
    table
        .header()
        .into_iter()
        .chain(table.rows())
        .chain(table.footer())
        .flat_map(TableRowRef::cells)
        .any(|cell| cell.rowspan() > 1)
}

/// Write cells as they are rendered. A horizontal span extends the preceding
/// cell in the format line and takes no place in the colon-separated data.
fn render_grid_row<'a, W: Write>(
    grid_row: &GridRow<TableRowRef<'a>>,
    table: TableRef<'_>,
    visitor: &mut ManpageVisitor<'a, '_, W>,
    traversal: &mut TraversalContext<'a>,
) -> Result<(), Error> {
    let mut cells = grid_row.ast_row.cells().enumerate();
    let mut columns = table.columns();
    let mut first = true;
    for kind in &grid_row.cells {
        let column = columns.next();
        let text = match kind {
            CellKind::Content { cell_index } => {
                if let Some((_, cell)) = cells.find(|(index, _)| index == cell_index) {
                    format_cell_with_inlines(cell, column, grid_row.is_header, visitor, traversal)?
                } else {
                    String::new()
                }
            }
            CellKind::HSpan => continue,
            CellKind::VSpan => "\\^".to_owned(),
        };
        let w = visitor.writer_mut();
        if !first {
            w.write_all(b":")?;
        }
        first = false;
        w.write_all(text.as_bytes())?;
    }
    writeln!(visitor.writer_mut())?;
    Ok(())
}

pub(crate) fn visit_table<'a, W: Write>(
    traversal: &mut TraversalContext<'a>,
    table: TableRef<'a>,
    visitor: &mut ManpageVisitor<'a, '_, W>,
) -> Result<(), Error> {
    let num_cols = column_count(table);
    let grid = grid_rows(table, num_cols);
    let presentation = table.presentation();
    if presentation.stripes() != TableStripes::None {
        warn_once(
            &mut visitor.diagnostics,
            "table row stripes are not supported by portable roff; rendering rows without shading",
            "Use table rules or explicit text labels when row grouping must remain visible in a manpage.",
        );
    }
    let allbox = presentation.frame() == TableFrame::All && presentation.grid() == TableGrid::All;
    let row_rules = !allbox && matches!(presentation.grid(), TableGrid::All | TableGrid::Rows);
    if row_rules && has_rowspans(table) {
        warn_once(
            &mut visitor.diagnostics,
            "row rules across row-spanning cells are not exact in portable tbl; drawing full-width rules",
            "Use `grid=cols` or avoid row spans when uninterrupted spanning cells are required.",
        );
    }
    let centered = table_is_centered(table.metadata().attributes(), &mut visitor.diagnostics);
    let width_plan = width_plan(
        table,
        num_cols,
        table.metadata().attributes(),
        &mut visitor.diagnostics,
    );

    let w = visitor.writer_mut();
    writeln!(w, ".TS")?;
    let mut options = Vec::with_capacity(4);
    if allbox {
        options.push("allbox");
    } else if presentation.frame() == TableFrame::All {
        options.push("box");
    }
    if centered {
        options.push("center");
    }
    if width_plan.expand {
        options.push("expand");
    }
    options.push("tab(:)");
    writeln!(w, "{};", options.join(" "))?;

    // tbl needs every format line before its first data row. Only the span
    // grid has to survive both passes.
    let mut format = String::new();
    for row_index in 0..grid.len() {
        format.clear();
        format_row(
            &mut format,
            &grid,
            row_index,
            table,
            &width_plan.modifiers,
            presentation,
            allbox,
        );
        if row_index + 1 == grid.len() {
            format.push('.');
        }
        writeln!(w, "{format}")?;
    }

    let ends_frame = !allbox && presentation.frame() == TableFrame::Ends;
    if ends_frame {
        writeln!(w, "_")?;
    }
    for (row_index, row) in grid.iter().enumerate() {
        render_grid_row(row, table, visitor, traversal)?;
        if row_rules && row_index + 1 < grid.len() {
            writeln!(visitor.writer_mut(), "_")?;
        }
    }
    if ends_frame {
        writeln!(visitor.writer_mut(), "_")?;
    }
    writeln!(visitor.writer_mut(), ".TE")?;

    Ok(())
}

/// Format a table cell with inline formatting preserved.
fn format_cell_with_inlines<'a, W: Write>(
    cell: TableCellRef<'a>,
    column: Option<ColumnFormatRef<'_>>,
    is_header: bool,
    visitor: &mut ManpageVisitor<'a, '_, W>,
    traversal: &mut TraversalContext<'a>,
) -> Result<String, Error> {
    let style = effective_style(cell, column);
    let scoped = style == ColumnStyle::AsciiDoc;
    let font = match style {
        ColumnStyle::Strong => Some("\\fB"),
        ColumnStyle::Emphasis => Some("\\fI"),
        ColumnStyle::Monospace => Some("\\f(CR"),
        ColumnStyle::AsciiDoc
        | ColumnStyle::Default
        | ColumnStyle::Header
        | ColumnStyle::Literal
        | _ => None,
    };
    let mut render = |traversal: &mut TraversalContext<'a>| {
        let mut content = |visitor: &mut ManpageVisitor<'a, '_, W>| {
            cell.blocks().enumerate().try_for_each(|(index, block)| {
                if let BlockKind::Paragraph(para) = block.kind()
                    && !scoped
                {
                    // tbl needs an explicit break between normal cell paragraphs;
                    // concatenating inline output would join their boundary words.
                    if index > 0 {
                        visitor.writer_mut().write_all(b"\n.sp\n")?;
                    }
                    visitor.write_content(traversal, para.content())
                } else {
                    traversal.visit_block(visitor, block)
                }
            })?;
            for note in cell.footnotes() {
                writeln!(visitor.writer_mut(), ".sp\n.IP [{}] 4", note.number())?;
                visitor.write_content(traversal, note.content())?;
                writeln!(visitor.writer_mut())?;
            }
            Ok(())
        };
        visitor.capture(|visitor| {
            if is_header {
                // tbl selects bold for the header before it renders the cell's inlines.
                visitor.current_font = "\\fB";
            }
            if let Some(font) = font {
                visitor.render_font(font, false, content)
            } else {
                content(visitor)
            }
        })
    };
    let text = if scoped {
        traversal.with_table_cell(cell, render)
    } else {
        render(traversal)
    }?;

    let text = match style {
        ColumnStyle::Literal => format!(".nf\n{text}\n.fi"),
        ColumnStyle::AsciiDoc | ColumnStyle::Default | ColumnStyle::Header | _ => text,
    };

    // Wrap in T{ T} if content contains tbl special characters or formatting
    if text.contains(':') || text.contains('\n') || text.contains("\\f") {
        Ok(format!("T{{\n{text}\nT}}"))
    } else {
        Ok(text)
    }
}
