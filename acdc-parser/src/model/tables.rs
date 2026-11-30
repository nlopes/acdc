//! Table types for `AsciiDoc` documents.

use serde::{Serialize, Serializer};
use std::borrow::Cow;

use crate::ast::AttributeValueRef;

use super::{
    Block, BlockMetadata, DocumentAttributeAssignment, FootnoteDefinition, location::Location,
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
    /// Resolve local table decoration and the document defaults in effect.
    #[must_use]
    pub fn from_attributes<'value>(
        metadata: &'value BlockMetadata<'_>,
        lookup: impl FnMut(&str) -> Option<&'value crate::DocumentAttributeValue<'value>>,
    ) -> Self {
        Self::from_attribute_values(
            |name| metadata.attributes.get(name).map(AttributeValueRef::from),
            lookup,
        )
    }

    pub(crate) fn from_attribute_values<'value>(
        mut local: impl FnMut(&str) -> Option<AttributeValueRef<'value>>,
        mut lookup: impl FnMut(&str) -> Option<&'value crate::DocumentAttributeValue<'value>>,
    ) -> Self {
        Self {
            frame: resolve_table_attribute(local("frame"), &mut lookup, "table-frame").map_or(
                TableFrame::All,
                |value| match value {
                    "all" => TableFrame::All,
                    "ends" | "topbot" => TableFrame::Ends,
                    "sides" => TableFrame::Sides,
                    _ => TableFrame::None,
                },
            ),
            grid: resolve_table_attribute(local("grid"), &mut lookup, "table-grid").map_or(
                TableGrid::All,
                |value| match value {
                    "all" => TableGrid::All,
                    "rows" => TableGrid::Rows,
                    "cols" => TableGrid::Columns,
                    _ => TableGrid::None,
                },
            ),
            stripes: resolve_table_attribute(local("stripes"), &mut lookup, "table-stripes")
                .map_or(TableStripes::None, |value| match value {
                    "all" => TableStripes::All,
                    "odd" => TableStripes::Odd,
                    "even" => TableStripes::Even,
                    "hover" => TableStripes::Hover,
                    _ => TableStripes::None,
                }),
        }
    }

    fn with_local_attributes(self, metadata: &BlockMetadata<'_>) -> Self {
        let local = Self::from_attributes(metadata, |_| None);
        Self {
            frame: if metadata.attributes.contains_key("frame") {
                local.frame
            } else {
                self.frame
            },
            grid: if metadata.attributes.contains_key("grid") {
                local.grid
            } else {
                self.grid
            },
            stripes: if metadata.attributes.contains_key("stripes") {
                local.stripes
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

fn resolve_table_attribute<'value>(
    local: Option<AttributeValueRef<'value>>,
    lookup: &mut impl FnMut(&str) -> Option<&'value crate::DocumentAttributeValue<'value>>,
    document_name: &str,
) -> Option<&'value str> {
    if let Some(value) = local {
        return match value {
            AttributeValueRef::Text(value) => Some(value),
            AttributeValueRef::Bool(true) => Some(""),
            AttributeValueRef::Bool(false)
            | AttributeValueRef::None
            | AttributeValueRef::Content(_)
            | AttributeValueRef::ContentList(_)
            | AttributeValueRef::Tokens(_)
            | AttributeValueRef::Substitutions(_) => None,
        };
    }
    let value = lookup(document_name)?;
    if value.is_presence() {
        Some("")
    } else {
        value.text()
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
pub struct ColumnFormat {
    #[serde(default, skip_serializing_if = "is_default_halign")]
    pub(crate) halign: HorizontalAlignment,
    #[serde(default, skip_serializing_if = "is_default_valign")]
    pub(crate) valign: VerticalAlignment,
    #[serde(default, skip_serializing_if = "is_default_width")]
    pub(crate) width: ColumnWidth,
    #[serde(default, skip_serializing_if = "is_default_style")]
    pub(crate) style: ColumnStyle,
}

impl ColumnFormat {
    /// Horizontal alignment.
    #[must_use]
    pub fn halign(&self) -> HorizontalAlignment {
        self.halign
    }

    /// Vertical alignment.
    #[must_use]
    pub fn valign(&self) -> VerticalAlignment {
        self.valign
    }

    /// The column width.
    #[must_use]
    pub fn width(&self) -> ColumnWidth {
        self.width
    }

    /// How cells in this column are interpreted.
    #[must_use]
    pub fn style(&self) -> ColumnStyle {
        self.style
    }

    /// Create a new column format with default values.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the horizontal alignment.
    #[must_use]
    pub fn with_halign(mut self, halign: HorizontalAlignment) -> Self {
        self.halign = halign;
        self
    }

    /// Set the vertical alignment.
    #[must_use]
    pub fn with_valign(mut self, valign: VerticalAlignment) -> Self {
        self.valign = valign;
        self
    }

    /// Set the column width.
    #[must_use]
    pub fn with_width(mut self, width: ColumnWidth) -> Self {
        self.width = width;
        self
    }

    /// Set the column style.
    #[must_use]
    pub fn with_style(mut self, style: ColumnStyle) -> Self {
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
#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct TableContent<'a> {
    pub(crate) header: Option<TableRow<'a>>,
    pub(crate) footer: Option<TableRow<'a>>,
    pub(crate) rows: Vec<TableRow<'a>>,
    /// Column format specification for each column (alignment, width, style)
    /// Skipped if all columns have default format
    #[serde(default, skip_serializing_if = "are_all_columns_default")]
    pub(crate) columns: Vec<ColumnFormat>,
    #[serde(skip)]
    presentation: Option<ResolvedTablePresentation>,
    pub(crate) location: Location,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ResolvedTablePresentation {
    defaults: TablePresentation,
    value: TablePresentation,
}

impl<'a> TableContent<'a> {
    /// Create table content with the given rows and delimited span.
    #[must_use]
    pub(crate) fn new(rows: Vec<TableRow<'a>>, location: Location) -> Self {
        Self {
            header: None,
            footer: None,
            rows,
            columns: Vec::new(),
            presentation: None,
            location,
        }
    }

    #[must_use]
    pub(crate) fn with_presentation(
        mut self,
        metadata: &BlockMetadata<'_>,
        defaults: TablePresentation,
    ) -> Self {
        self.presentation = Some(ResolvedTablePresentation {
            defaults,
            value: defaults.with_local_attributes(metadata),
        });
        self
    }

    pub(super) fn refresh_presentation(&mut self, metadata: &BlockMetadata<'_>) {
        if let Some(presentation) = &mut self.presentation {
            presentation.value = presentation.defaults.with_local_attributes(metadata);
        }
    }

    /// Table decoration that overrides converter defaults, if present.
    #[must_use]
    pub(crate) const fn presentation(&self) -> Option<TablePresentation> {
        match &self.presentation {
            Some(presentation) => Some(presentation.value),
            None => None,
        }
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
pub struct TableRow<'a> {
    /// The cells in this row (one per table column).
    pub(crate) columns: Vec<TableCell<'a>>,
}

impl<'a> TableRow<'a> {
    /// Create a new table row with the given cells.
    #[must_use]
    pub fn new(cells: Vec<TableCell<'a>>) -> Self {
        Self { columns: cells }
    }
}

/// A cell within a table row.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[non_exhaustive]
pub struct TableCell<'a> {
    // Native occurrences own bodies; this marker preserves the catalog boundary.
    #[serde(
        rename = "footnote_scope",
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_footnote_scope"
    )]
    pub(crate) footnotes: Option<Vec<FootnoteDefinition<'a>>>,
    #[serde(skip)]
    pub(crate) initial_attributes: Vec<(Cow<'a, str>, DocumentAttributeAssignment<'a>)>,
    pub(crate) content: Vec<Block<'a>>,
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
    scope: &Option<Vec<FootnoteDefinition<'_>>>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_bool(scope.is_some())
}

#[allow(clippy::trivially_copy_pass_by_ref)]
const fn is_default_span(span: &usize) -> bool {
    *span == 1
}

impl<'a> TableCell<'a> {
    /// The number of columns this cell spans.
    #[must_use]
    pub fn colspan(&self) -> usize {
        self.colspan
    }

    /// The number of rows this cell spans.
    #[must_use]
    pub fn rowspan(&self) -> usize {
        self.rowspan
    }

    /// Horizontal alignment, if the cell sets one.
    #[must_use]
    pub fn halign(&self) -> Option<HorizontalAlignment> {
        self.halign
    }

    /// Vertical alignment, if the cell sets one.
    #[must_use]
    pub fn valign(&self) -> Option<VerticalAlignment> {
        self.valign
    }

    /// The cell style, if the cell sets one.
    #[must_use]
    pub fn style(&self) -> Option<ColumnStyle> {
        self.style
    }

    /// Footnotes this `AsciiDoc` cell owns, if it owns any.
    #[must_use]
    pub fn footnotes(&self) -> Option<&[FootnoteDefinition<'a>]> {
        self.footnotes.as_deref()
    }

    /// Attribute assignments applied before this `AsciiDoc` cell's content.
    ///
    /// These initialize the nested scope; they do not change the parent document.
    pub fn initial_attributes(
        &self,
    ) -> impl Iterator<Item = (&str, &DocumentAttributeAssignment<'a>)> {
        self.initial_attributes
            .iter()
            .map(|(name, assignment)| (name.as_ref(), assignment))
    }

    /// Create a new table column with full cell specifier options.
    #[must_use]
    pub(crate) fn with_format(
        content: Vec<Block<'a>>,
        colspan: usize,
        rowspan: usize,
        halign: Option<HorizontalAlignment>,
        valign: Option<VerticalAlignment>,
        style: Option<ColumnStyle>,
    ) -> Self {
        Self {
            initial_attributes: Vec::new(),
            footnotes: None,
            content,
            colspan,
            rowspan,
            halign,
            valign,
            style,
        }
    }
}

impl<'a> TableRow<'a> {
    /// Cells in row order.
    #[must_use]
    pub fn cells(&self) -> &[TableCell<'a>] {
        &self.columns
    }

    /// Edit cells in place. Span placeholders and neighboring positions are not
    /// recalculated.
    pub fn cells_mut(&mut self) -> &mut Vec<TableCell<'a>> {
        &mut self.columns
    }
}

impl<'a> TableCell<'a> {
    /// Replace this cell's prepared footnote catalog without registering occurrences.
    /// `Some`, including an empty catalog, makes the cell an independent owner.
    /// `None` uses the containing owner. Style changes do not change this boundary.
    pub fn set_footnotes(&mut self, definitions: Option<Vec<FootnoteDefinition<'a>>>) {
        self.footnotes = definitions;
    }

    /// Remove the cell's footnote ownership and return its retained definitions.
    #[must_use]
    pub fn take_footnotes(&mut self) -> Option<Vec<FootnoteDefinition<'a>>> {
        self.footnotes.take()
    }

    /// Construct an unspanned cell from prepared blocks, without a nested scope snapshot.
    #[must_use]
    pub fn new(content: Vec<Block<'a>>) -> Self {
        Self::with_format(content, 1, 1, None, None, None)
    }

    /// Child blocks in content order.
    #[must_use]
    pub fn blocks(&self) -> &[Block<'a>] {
        &self.content
    }

    /// Edit child blocks in place. The cell's initial assignments are not replayed.
    pub fn blocks_mut(&mut self) -> &mut Vec<Block<'a>> {
        &mut self.content
    }

    /// Replace the retained column span without rebuilding the table grid.
    pub fn set_colspan(&mut self, colspan: usize) {
        self.colspan = colspan;
    }

    /// Replace the retained row span without rebuilding the table grid.
    pub fn set_rowspan(&mut self, rowspan: usize) {
        self.rowspan = rowspan;
    }

    /// Replace the cell's horizontal alignment override.
    pub fn set_halign(&mut self, halign: Option<HorizontalAlignment>) {
        self.halign = halign;
    }

    /// Replace the cell's vertical alignment override.
    pub fn set_valign(&mut self, valign: Option<VerticalAlignment>) {
        self.valign = valign;
    }

    /// Replace the retained style without reinterpreting already prepared content.
    pub fn set_style(&mut self, style: Option<ColumnStyle>) {
        self.style = style;
    }
}
