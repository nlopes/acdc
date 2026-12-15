//! Table types for `AsciiDoc` documents.

use serde::{Serialize, Serializer};
use std::{borrow::Cow, sync::Arc};

use crate::ast::AttributeValueRef;

use super::{
    Block, BlockMetadata, DocumentAttributeAssignment, FootnoteDefinition, InlineNode, Paragraph,
    location::Location,
};

/// The outer border applied to a table.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum TableFrame {
    /// Draw all four outer edges.
    #[default]
    All,
    /// Draw only the top and bottom edges.
    Ends,
    /// Draw only the left and right edges.
    Sides,
    /// Draw no outer edge.
    None,
}

/// The rules drawn between table cells.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum TableGrid {
    /// Draw rules between rows and columns.
    #[default]
    All,
    /// Draw rules only between rows.
    Rows,
    /// Draw rules only between columns.
    Columns,
    /// Draw no rules between cells.
    None,
}

/// The body rows that receive a background fill.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum TableStripes {
    /// Do not fill body rows.
    #[default]
    None,
    /// Fill every body row.
    All,
    /// Fill odd body rows.
    Odd,
    /// Fill even body rows.
    Even,
    /// Fill the body row under the pointer in interactive output.
    Hover,
}

/// Table decoration resolved from the attributes at the table's source position.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct TablePresentation {
    frame: TableFrame,
    grid: TableGrid,
    stripes: TableStripes,
}

impl TablePresentation {
    pub(crate) fn from_document(attributes: &crate::DocumentAttributes<'_>) -> Self {
        let value = |name| {
            attributes.get(name).and_then(|value| {
                if value.is_presence() {
                    Some("")
                } else {
                    value.text()
                }
            })
        };
        Self::from_values(
            value("table-frame"),
            value("table-grid"),
            value("table-stripes"),
        )
    }

    fn from_values(frame: Option<&str>, grid: Option<&str>, stripes: Option<&str>) -> Self {
        Self {
            frame: match frame {
                None | Some("all") => TableFrame::All,
                Some("ends" | "topbot") => TableFrame::Ends,
                Some("sides") => TableFrame::Sides,
                _ => TableFrame::None,
            },
            grid: match grid {
                None | Some("all") => TableGrid::All,
                Some("rows") => TableGrid::Rows,
                Some("cols") => TableGrid::Columns,
                _ => TableGrid::None,
            },
            stripes: match stripes {
                Some("all") => TableStripes::All,
                Some("odd") => TableStripes::Odd,
                Some("even") => TableStripes::Even,
                Some("hover") => TableStripes::Hover,
                _ => TableStripes::None,
            },
        }
    }

    fn with_local_attributes(self, metadata: &BlockMetadata<'_>) -> Self {
        let local = |name| metadata.attributes.get(name).map(AttributeValueRef::from);
        let frame = local("frame");
        let grid = local("grid");
        let stripes = local("stripes");
        let values = Self::from_values(
            frame.and_then(local_text),
            grid.and_then(local_text),
            stripes.and_then(local_text),
        );
        Self {
            frame: if frame.is_some() {
                values.frame
            } else {
                self.frame
            },
            grid: if grid.is_some() {
                values.grid
            } else {
                self.grid
            },
            stripes: if stripes.is_some() {
                values.stripes
            } else {
                self.stripes
            },
        }
    }

    /// The outer border applied to the table.
    #[must_use]
    pub const fn frame(self) -> TableFrame {
        self.frame
    }

    /// The rules drawn between table cells.
    #[must_use]
    pub const fn grid(self) -> TableGrid {
        self.grid
    }

    /// The body rows that receive a background fill.
    #[must_use]
    pub const fn stripes(self) -> TableStripes {
        self.stripes
    }
}

// A present non-text declaration masks the document default.
fn local_text(value: AttributeValueRef<'_>) -> Option<&str> {
    match value {
        AttributeValueRef::Text(value) => Some(value),
        AttributeValueRef::Bool(true) => Some(""),
        AttributeValueRef::Bool(false)
        | AttributeValueRef::None
        | AttributeValueRef::Content(_)
        | AttributeValueRef::ContentList(_)
        | AttributeValueRef::Tokens(_)
        | AttributeValueRef::Substitutions(_) => None,
    }
}

/// Horizontal alignment for table cells
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum HorizontalAlignment {
    #[default]
    Left,
    Center,
    Right,
}

/// Vertical alignment for table cells
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum VerticalAlignment {
    #[default]
    Top,
    Middle,
    Bottom,
}

/// Column width specification
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum ColumnWidth {
    /// Proportional width (e.g., 1, 2, 3 - relative to other columns)
    Proportional(u32),
    /// Percentage width (e.g., 15%, 30%, 55%)
    Percentage(u32),
    /// Auto-width - content determines width (~)
    Auto,
}

impl Default for ColumnWidth {
    fn default() -> Self {
        ColumnWidth::Proportional(1)
    }
}

/// Column content style
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum ColumnStyle {
    /// `AsciiDoc` block content (a) - supports lists, blocks, macros
    #[serde(rename = "asciidoc")]
    AsciiDoc,
    /// Default paragraph-level markup (d)
    #[default]
    Default,
    /// Emphasis/italic (e)
    Emphasis,
    /// Header styling (h)
    Header,
    /// Literal block text (l)
    Literal,
    /// Monospace font (m)
    Monospace,
    /// Strong/bold (s)
    Strong,
}

/// Column format specification for table formatting
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[non_exhaustive]
pub(crate) struct ColumnFormat {
    #[serde(default, skip_serializing_if = "is_default_halign")]
    pub(crate) halign: HorizontalAlignment,
    #[serde(default, skip_serializing_if = "is_default_valign")]
    pub(crate) valign: VerticalAlignment,
    #[serde(default, skip_serializing_if = "is_default_width")]
    pub(crate) width: ColumnWidth,
    #[serde(default, skip_serializing_if = "is_default_style")]
    pub(crate) style: ColumnStyle,
}

#[cfg(all(test, feature = "asg"))]
impl ColumnFormat {
    /// Create a new column format with default values.
    #[must_use]
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Set the column width.
    #[must_use]
    pub(crate) fn with_width(mut self, width: ColumnWidth) -> Self {
        self.width = width;
        self
    }

    /// Set the column style.
    #[must_use]
    pub(crate) fn with_style(mut self, style: ColumnStyle) -> Self {
        self.style = style;
        self
    }
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_default_halign(h: &HorizontalAlignment) -> bool {
    *h == HorizontalAlignment::default()
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_default_valign(v: &VerticalAlignment) -> bool {
    *v == VerticalAlignment::default()
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_default_width(w: &ColumnWidth) -> bool {
    *w == ColumnWidth::default()
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_default_style(s: &ColumnStyle) -> bool {
    *s == ColumnStyle::default()
}

fn are_all_columns_default(specs: &[ColumnFormat]) -> bool {
    specs.iter().all(|s| *s == ColumnFormat::default())
}

/// Rows, header, footer and column formats stored in a [`super::Table`].
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TableContent<'a> {
    pub(crate) header: Option<TableRow<'a>>,
    pub(crate) footer: Option<TableRow<'a>>,
    pub(crate) rows: Vec<TableRow<'a>>,
    /// Column format specification for each column (alignment, width, style)
    /// Skipped if all columns have default format
    pub(crate) columns: Vec<ColumnFormat>,
    presentation: ResolvedTablePresentation,
    pub(crate) location: Location,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ResolvedTablePresentation {
    // Only the test editor can replace a parsed table's local declarations.
    #[cfg(test)]
    defaults: TablePresentation,
    value: TablePresentation,
}

impl Serialize for TableContent<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.serialize_rows(serializer, &self.rows)
    }
}

impl<'a> TableContent<'a> {
    pub(crate) fn serialize_rows<S: Serializer>(
        &self,
        serializer: S,
        rows: &impl Serialize,
    ) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let columns = !are_all_columns_default(&self.columns);
        let mut table = serializer.serialize_struct("TableContent", 4 + usize::from(columns))?;
        table.serialize_field("header", &self.header)?;
        table.serialize_field("footer", &self.footer)?;
        table.serialize_field("rows", rows)?;
        if columns {
            table.serialize_field("columns", &self.columns)?;
        }
        table.serialize_field("location", &self.location)?;
        table.end()
    }

    pub(crate) fn new(
        rows: Vec<TableRow<'a>>,
        location: Location,
        metadata: &BlockMetadata<'_>,
        defaults: TablePresentation,
    ) -> Self {
        Self {
            header: None,
            footer: None,
            rows,
            columns: Vec::new(),
            presentation: ResolvedTablePresentation {
                #[cfg(test)]
                defaults,
                value: defaults.with_local_attributes(metadata),
            },
            location,
        }
    }

    #[cfg(test)]
    pub(super) fn refresh_presentation(&mut self, metadata: &BlockMetadata<'_>) {
        self.presentation.value = self.presentation.defaults.with_local_attributes(metadata);
    }

    pub(crate) const fn presentation(&self) -> TablePresentation {
        self.presentation.value
    }
}

/// A row in a table, containing one or more columns (cells).
///
/// ```
/// # use acdc_parser::ast::TableRowRef;
/// fn count_cells(row: TableRowRef<'_>) -> usize {
///     row.cells().count()
/// }
/// ```
#[derive(Clone, Debug, PartialEq, Serialize)]
#[non_exhaustive]
pub(crate) struct TableRow<'a> {
    /// The cells in this row (one per table column).
    pub(crate) columns: Vec<TableCell<'a>>,
}

#[cfg(test)]
impl<'a> TableRow<'a> {
    /// Create a new table row with the given cells.
    #[must_use]
    pub(crate) fn new(cells: Vec<TableCell<'a>>) -> Self {
        Self { columns: cells }
    }

    /// Edit cells in place. Span placeholders and neighboring positions are not
    /// recalculated.
    pub(crate) fn cells_mut(&mut self) -> &mut Vec<TableCell<'a>> {
        &mut self.columns
    }
}

/// A simple paragraph can borrow its location from a single inline.
/// Other simple paragraphs retain the span separately. Nested documents
/// and paragraphs that still need semantic work keep their full blocks.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum CellContent<'a> {
    Inline(InlineNode<'a>),
    Paragraph {
        content: super::Content<'a>,
        location: Location,
    },
    Blocks(Vec<Block<'a>>),
}

impl<'a> CellContent<'a> {
    pub(crate) fn paragraph(&self) -> Option<CellParagraph<'_>> {
        match self {
            Self::Inline(node) => Some(CellParagraph {
                inlines: std::slice::from_ref(node),
                location: node.location(),
            }),
            Self::Paragraph { content, location } => Some(CellParagraph {
                inlines: content.inlines(),
                location,
            }),
            Self::Blocks(_) => None,
        }
    }

    /// Blocks for passes over nested structure, IDs and captions. Inline
    /// visitors also visit the implicit paragraph through its own content.
    pub(crate) fn explicit_blocks(&self) -> &[Block<'a>] {
        match self {
            Self::Inline(_) | Self::Paragraph { .. } => &[],
            Self::Blocks(blocks) => blocks,
        }
    }

    pub(crate) fn explicit_blocks_mut(&mut self) -> &mut [Block<'a>] {
        self.blocks_mut().map_or(&mut [], Vec::as_mut_slice)
    }

    pub(crate) fn single(node: InlineNode<'a>, allow_single: bool) -> Self {
        if allow_single {
            Self::Inline(node)
        } else {
            let location = node.location().clone();
            Self::Blocks(vec![Block::Paragraph(Paragraph::new(vec![node], location))])
        }
    }

    pub(crate) fn blocks_mut(&mut self) -> Option<&mut Vec<Block<'a>>> {
        match self {
            Self::Inline(_) | Self::Paragraph { .. } => None,
            Self::Blocks(blocks) => Some(blocks),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct CellParagraph<'a> {
    pub(crate) inlines: &'a [InlineNode<'a>],
    pub(crate) location: &'a Location,
}

impl Serialize for CellParagraph<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        Paragraph::new(Vec::new(), self.location.clone())
            .serialize_content(serializer, &self.inlines)
    }
}

impl Serialize for CellContent<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if let Some(paragraph) = self.paragraph() {
            serializer.collect_seq([paragraph])
        } else {
            self.explicit_blocks().serialize(serializer)
        }
    }
}

pub(crate) type InitialAttributes<'a> = Arc<Vec<(Cow<'a, str>, DocumentAttributeAssignment<'a>)>>;

/// Only a nested document needs a catalog and an attribute snapshot.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct CellScope<'a> {
    pub(crate) footnotes: Vec<FootnoteDefinition<'a>>,
    pub(crate) initial_attributes: InitialAttributes<'a>,
}

/// A cell within a table row.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[non_exhaustive]
pub(crate) struct TableCell<'a> {
    // Native occurrences own bodies; this marker preserves the catalog boundary.
    #[serde(
        rename = "footnote_scope",
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_footnote_scope"
    )]
    pub(crate) scope: Option<Box<CellScope<'a>>>,
    pub(crate) content: CellContent<'a>,
    /// Number of columns this cell spans (default 1).
    /// Specified in `AsciiDoc` with `n+|` syntax (e.g., `2+|` for colspan=2).
    #[serde(skip_serializing_if = "is_default_span")]
    pub(crate) colspan: usize,
    /// Number of rows this cell spans (default 1).
    /// Specified in `AsciiDoc` with `.n+|` syntax (e.g., `.2+|` for rowspan=2).
    #[serde(skip_serializing_if = "is_default_span")]
    pub(crate) rowspan: usize,
    /// Cell-level horizontal alignment override.
    /// Specified with `<`, `^`, or `>` in cell specifier (e.g., `^|` for center).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) halign: Option<HorizontalAlignment>,
    /// Cell-level vertical alignment override.
    /// Specified with `.<`, `.^`, or `.>` in cell specifier (e.g., `.>|` for bottom).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) valign: Option<VerticalAlignment>,
    /// Cell-level style override.
    /// Specified with style letter after operator (e.g., `s|` for strong/bold).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) style: Option<ColumnStyle>,
}

#[allow(
    clippy::ref_option,
    reason = "serde passes the original field by reference"
)]
fn serialize_footnote_scope<S: Serializer>(
    scope: &Option<Box<CellScope<'_>>>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_bool(scope.is_some())
}

#[allow(clippy::trivially_copy_pass_by_ref)]
const fn is_default_span(span: &usize) -> bool {
    *span == 1
}

impl<'a> TableCell<'a> {
    /// Attribute assignments applied before this `AsciiDoc` cell's content.
    ///
    /// These initialize the nested scope; they do not change the parent document.
    pub(crate) fn initial_attributes(
        &self,
    ) -> impl Iterator<Item = (&str, &DocumentAttributeAssignment<'a>)> {
        self.scope
            .iter()
            .flat_map(|scope| scope.initial_attributes.iter())
            .map(|(name, assignment)| (name.as_ref(), assignment))
    }

    /// Create a new table column with full cell specifier options.
    #[must_use]
    pub(crate) fn with_format(
        content: CellContent<'a>,
        colspan: usize,
        rowspan: usize,
        halign: Option<HorizontalAlignment>,
        valign: Option<VerticalAlignment>,
        style: Option<ColumnStyle>,
    ) -> Self {
        Self {
            scope: None,
            content,
            colspan,
            rowspan,
            halign,
            valign,
            style,
        }
    }
}

#[cfg(test)]
impl<'a> TableCell<'a> {
    /// Replace this cell's prepared footnote catalog without registering occurrences.
    /// `Some`, including an empty catalog, makes the cell an independent owner.
    /// `None` uses the containing owner. Style changes do not change this boundary.
    pub(crate) fn set_footnotes(&mut self, definitions: Option<Vec<FootnoteDefinition<'a>>>) {
        if let Some(notes) = definitions {
            self.scope.get_or_insert_with(Default::default).footnotes = notes;
        } else {
            self.scope = None;
        }
    }

    /// Construct an unspanned cell from prepared blocks, without a nested scope snapshot.
    #[cfg(feature = "asg")]
    #[must_use]
    pub(crate) fn new(content: Vec<Block<'a>>) -> Self {
        Self::with_format(CellContent::Blocks(content), 1, 1, None, None, None)
    }

    /// Edits require a concrete paragraph even for a single inline.
    #[expect(
        clippy::expect_used,
        reason = "an implicit paragraph was expanded above"
    )]
    pub(crate) fn blocks_mut(&mut self) -> &mut Vec<Block<'a>> {
        let paragraph = match &self.content {
            CellContent::Inline(node) => {
                Some(Paragraph::new(vec![node.clone()], node.location().clone()))
            }
            CellContent::Paragraph { content, location } => {
                Some(Paragraph::new(content.clone(), location.clone()))
            }
            CellContent::Blocks(_) => None,
        };
        if let Some(p) = paragraph {
            self.content = CellContent::Blocks(vec![Block::Paragraph(p)]);
        }
        self.content.blocks_mut().expect("explicit cell blocks")
    }

    /// Replace the retained column span without rebuilding the table grid.
    #[cfg(feature = "asg")]
    pub(crate) fn set_colspan(&mut self, colspan: usize) {
        self.colspan = colspan;
    }

    /// Replace the retained row span without rebuilding the table grid.
    #[cfg(feature = "asg")]
    pub(crate) fn set_rowspan(&mut self, rowspan: usize) {
        self.rowspan = rowspan;
    }
}
