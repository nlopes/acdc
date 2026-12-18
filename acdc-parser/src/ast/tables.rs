use serde::{Serialize, Serializer, ser::SerializeMap};

use crate::{
    ColumnFormat, ColumnStyle, ColumnWidth, DocumentAttributeAssignment, HorizontalAlignment,
    TableCell, TablePresentation, TableRow, VerticalAlignment,
    model::{Delimited, TableContent},
    storage::{Grid, RowStore, Rows, Span},
};

use super::{BlockRef, FootnoteDefinitionRef, LocationRef};

/// A table block, including its title and local declarations.
#[derive(Clone, Copy, Debug)]
pub struct TableRef<'doc> {
    pub(super) block: &'doc Delimited<'doc, TableContent<'doc>>,
    cells: Option<(&'doc RowStore<'doc>, Grid)>,
}

impl<'doc> TableRef<'doc> {
    pub(super) fn new(block: &'doc Delimited<'doc, TableContent<'doc>>) -> Self {
        Self { block, cells: None }
    }

    pub(super) fn packed(store: &'doc RowStore<'doc>, block: u32, grid: Grid) -> Self {
        #[expect(
            clippy::unreachable,
            reason = "table cells are only stored with their own table header"
        )]
        let crate::Block::DelimitedTable(table) = store.block(block) else {
            unreachable!("table rows retain their own table header")
        };
        Self {
            block: &table.0,
            cells: Some((store, grid)),
        }
    }

    pub(super) fn model(self) -> crate::Table<'doc> {
        let mut table = self.block.clone();
        if self.cells.is_some() {
            table.body.rows = self.rows().map(TableRowRef::model).collect();
        }
        crate::Table(Box::new(table))
    }

    #[inline]
    pub(super) fn row_iter(self) -> TableRows<'doc> {
        match self.cells {
            None => TableRows::Stored(self.block.body.rows.iter()),
            Some((store, grid)) => TableRows::Packed {
                store,
                single: grid.single,
                width: u32::from(grid.width),
                cells: grid.cells.indices(),
            },
        }
    }

    /// The source span of the complete table block.
    #[must_use]
    pub fn location(self) -> LocationRef<'doc> {
        LocationRef::from(&self.block.location)
    }

    /// The span from the opening table delimiter through its end, excluding metadata and title.
    #[must_use]
    pub fn delimited_location(self) -> LocationRef<'doc> {
        LocationRef::from(&self.block.body.location)
    }

    /// The retained table delimiter, such as `|===` or `!===`.
    #[must_use]
    pub fn delimiter(self) -> &'doc str {
        &self.block.delimiter
    }

    /// The opening delimiter's source span, if retained.
    #[must_use]
    pub fn open_delimiter_location(self) -> Option<LocationRef<'doc>> {
        self.block
            .open_delimiter_location
            .as_ref()
            .map(LocationRef::from)
    }

    /// The closing delimiter's source span, if retained.
    #[must_use]
    pub fn close_delimiter_location(self) -> Option<LocationRef<'doc>> {
        self.block
            .close_delimiter_location
            .as_ref()
            .map(LocationRef::from)
    }

    /// The header row, including a present empty row.
    #[must_use]
    pub fn header(self) -> Option<TableRowRef<'doc>> {
        self.block.body.header.as_ref().map(TableRowRef::from)
    }

    /// Body rows in source order, excluding the header and footer.
    #[inline]
    pub fn rows(self) -> impl Iterator<Item = TableRowRef<'doc>> + Send + Sync + 'doc {
        self.row_iter()
    }

    /// The footer row, including a present empty row.
    #[must_use]
    pub fn footer(self) -> Option<TableRowRef<'doc>> {
        self.block.body.footer.as_ref().map(TableRowRef::from)
    }

    /// Column formats in table order.
    pub fn columns(
        self,
    ) -> impl Iterator<Item = ColumnFormatRef<'doc>> + Clone + Send + Sync + 'doc {
        self.block.body.columns.iter().map(ColumnFormatRef::from)
    }

    /// Decoration resolved with the document defaults at this table's source position.
    /// Read local declarations with `table.metadata().attributes().get("frame")`,
    /// `"grid"` or `"stripes"`.
    #[must_use]
    pub fn presentation(self) -> TablePresentation {
        self.block.body.presentation()
    }
}

type GridCell = (Span, Rows);

#[derive(Debug)]
pub(super) enum TableRows<'doc> {
    Stored(std::slice::Iter<'doc, TableRow<'doc>>),
    Packed {
        store: &'doc RowStore<'doc>,
        single: bool,
        width: u32,
        cells: std::ops::Range<u32>,
    },
}

impl<'doc> Iterator for TableRows<'doc> {
    type Item = TableRowRef<'doc>;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::Stored(rows) => rows.next().map(TableRowRef::from),
            Self::Packed {
                store,
                single,
                width,
                cells,
            } => {
                if cells.start == cells.end {
                    return None;
                }
                let start = cells.start;
                cells.start += *width;
                Some(TableRowRef {
                    row: Row::Packed(store, *single, start, cells.start),
                })
            }
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        match self {
            Self::Stored(rows) => rows.size_hint(),
            Self::Packed { width, cells, .. } => {
                let len = cells.len() / *width as usize;
                (len, Some(len))
            }
        }
    }
}

impl ExactSizeIterator for TableRows<'_> {}

/// A table row.
#[derive(Clone, Copy, Debug)]
pub struct TableRowRef<'doc> {
    row: Row<'doc>,
}

#[derive(Clone, Copy, Debug)]
enum Row<'doc> {
    Stored(&'doc TableRow<'doc>),
    Packed(&'doc RowStore<'doc>, bool, u32, u32),
}

impl<'doc> TableRowRef<'doc> {
    /// Cells in row order. Spanning cells occur once, without synthetic placeholders.
    #[inline]
    pub fn cells(self) -> impl Iterator<Item = TableCellRef<'doc>> + Send + Sync + 'doc {
        self.cell_iter()
    }

    pub(super) fn cell_iter(self) -> Cells<'doc> {
        match self.row {
            Row::Stored(row) => Cells::Stored(row.columns.iter()),
            Row::Packed(store, single, start, end) => Cells::Packed(store, single, start..end),
        }
    }

    fn model(self) -> TableRow<'doc> {
        TableRow {
            columns: self.cells().map(TableCellRef::model).collect(),
        }
    }
}

impl<'doc> From<&'doc TableRow<'doc>> for TableRowRef<'doc> {
    fn from(row: &'doc TableRow<'doc>) -> Self {
        Self {
            row: Row::Stored(row),
        }
    }
}

#[derive(Debug)]
pub(super) enum Cells<'doc> {
    Stored(std::slice::Iter<'doc, TableCell<'doc>>),
    Packed(&'doc RowStore<'doc>, bool, std::ops::Range<u32>),
}

impl<'doc> Iterator for Cells<'doc> {
    type Item = TableCellRef<'doc>;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::Stored(cells) => cells.next().map(TableCellRef::from),
            Self::Packed(store, single, cells) => Some(TableCellRef {
                cell: Cell::Packed(store, store.cell(*single, cells.next()?)),
            }),
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        match self {
            Self::Stored(cells) => cells.size_hint(),
            Self::Packed(_, _, cells) => cells.size_hint(),
        }
    }
}

impl ExactSizeIterator for Cells<'_> {}

/// A table cell and its parsed formatting.
#[derive(Clone, Copy, Debug)]
pub struct TableCellRef<'doc> {
    cell: Cell<'doc>,
}

#[derive(Clone, Copy, Debug)]
enum Cell<'doc> {
    Stored(&'doc TableCell<'doc>),
    Packed(&'doc RowStore<'doc>, GridCell),
}

impl<'doc> TableCellRef<'doc> {
    fn stored(self) -> Option<&'doc TableCell<'doc>> {
        match self.cell {
            Cell::Stored(cell) => Some(cell),
            Cell::Packed(..) => None,
        }
    }

    #[inline]
    pub(super) fn block_iter(self) -> super::blocks::Blocks<'doc> {
        match self.cell {
            Cell::Stored(cell) => super::blocks::Blocks::cell(cell),
            Cell::Packed(store, (span, body)) => {
                super::blocks::Blocks::packed_cell(store, span, body)
            }
        }
    }

    pub(crate) fn model(self) -> TableCell<'doc> {
        match self.cell {
            Cell::Stored(cell) => cell.clone(),
            Cell::Packed(store, (span, body)) => {
                let content = super::ContentRef::packed(store, body)
                    .as_inlines()
                    .into_owned();
                let location = LocationRef::indexed(&store.lines, span).into();
                let content = crate::model::CellContent::Paragraph {
                    content: content.into(),
                    location,
                };
                TableCell::with_format(content, 1, 1, None, None, None)
            }
        }
    }

    /// Whether this cell owns a footnote catalog, including an empty catalog.
    #[must_use]
    pub fn owns_footnotes(self) -> bool {
        self.stored().is_some_and(|cell| cell.scope.is_some())
    }

    /// Definitions owned by this cell, in retained catalog order.
    /// Cells without an independent owner yield no definitions.
    pub fn footnotes(
        self,
    ) -> impl Iterator<Item = FootnoteDefinitionRef<'doc>> + Send + Sync + 'doc {
        self.stored()
            .and_then(|cell| cell.scope.as_deref())
            .into_iter()
            .flat_map(|scope| &scope.footnotes)
            .map(FootnoteDefinitionRef::from)
    }

    /// Assignments applied before this `AsciiDoc` cell's blocks, in application order.
    ///
    /// They initialize the cell's scope without changing its parent document.
    pub fn initial_attributes(
        self,
    ) -> impl Iterator<Item = (&'doc str, &'doc DocumentAttributeAssignment<'doc>)> + Send + Sync + 'doc
    {
        self.stored()
            .into_iter()
            .flat_map(TableCell::initial_attributes)
    }

    /// Direct blocks in cell order; their locations retain the original source coordinates.
    #[inline]
    pub fn blocks(self) -> impl Iterator<Item = BlockRef<'doc>> + Send + Sync + 'doc {
        self.block_iter()
    }

    /// The number of columns covered by this cell.
    #[must_use]
    pub fn colspan(self) -> usize {
        self.stored().map_or(1, |cell| cell.colspan)
    }

    /// The number of rows covered by this cell.
    #[must_use]
    pub fn rowspan(self) -> usize {
        self.stored().map_or(1, |cell| cell.rowspan)
    }

    /// The retained cell-level horizontal alignment.
    #[must_use]
    pub fn halign(self) -> Option<HorizontalAlignment> {
        self.stored().and_then(|cell| cell.halign)
    }

    /// The retained cell-level vertical alignment.
    #[must_use]
    pub fn valign(self) -> Option<VerticalAlignment> {
        self.stored().and_then(|cell| cell.valign)
    }

    /// The cell's resolved content style, when present.
    #[must_use]
    pub fn style(self) -> Option<ColumnStyle> {
        self.stored().and_then(|cell| cell.style)
    }
}

impl<'doc> From<&'doc TableCell<'doc>> for TableCellRef<'doc> {
    fn from(cell: &'doc TableCell<'doc>) -> Self {
        Self {
            cell: Cell::Stored(cell),
        }
    }
}

/// A table column's format.
#[derive(Clone, Copy, Debug)]
pub struct ColumnFormatRef<'doc> {
    format: &'doc ColumnFormat,
}

impl ColumnFormatRef<'_> {
    /// The column's horizontal alignment.
    #[must_use]
    pub fn halign(self) -> HorizontalAlignment {
        self.format.halign
    }

    /// The column's vertical alignment.
    #[must_use]
    pub fn valign(self) -> VerticalAlignment {
        self.format.valign
    }

    /// The column's relative, percentage or automatic width.
    #[must_use]
    pub fn width(self) -> ColumnWidth {
        self.format.width
    }

    /// The column's content style.
    #[must_use]
    pub fn style(self) -> ColumnStyle {
        self.format.style
    }
}

impl<'doc> From<&'doc ColumnFormat> for ColumnFormatRef<'doc> {
    fn from(format: &'doc ColumnFormat) -> Self {
        Self { format }
    }
}

// Keep the native table shape while serializing at most one row at a time.
pub(super) struct StoredTable<'doc>(pub(super) TableRef<'doc>);

impl Serialize for StoredTable<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.block.serialize_with(serializer, "table", |map| {
            map.serialize_entry("content", &StoredBody(self.0))
        })
    }
}

struct StoredBody<'doc>(TableRef<'doc>);

impl Serialize for StoredBody<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0
            .block
            .body
            .serialize_rows(serializer, &StoredRows(self.0))
    }
}

struct StoredRows<'doc>(TableRef<'doc>);

impl Serialize for StoredRows<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.0.row_iter().map(TableRowRef::model))
    }
}
