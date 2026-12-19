//! A document owns its blocks throughout parsing, editing and reading.
//!
//! The grammar can fill rows early for blocks that need no edits. Extension
//! sessions keep editable nodes until their last processor finishes. Both
//! feed the same row writer and install a single body on the document.
//! Children occupy consecutive rows even when they have descendants.
//! A block without a specialized row keeps its model value in `Other`.
//! Readers always walk the document through `DocumentRef::blocks`.

mod direct;
mod short;
pub(crate) use direct::Direct;
pub(crate) use short::{BlockRows, Token, Tokens};

use std::{
    borrow::Cow,
    collections::HashMap,
    fmt::{Debug, Formatter, Result as FmtResult},
    mem::take,
    ops::Range,
    sync::Arc,
};

use crate::{
    Block, Document, FormatKind, FormattingForm, InlineNode, Location, Paragraph, Position,
    ReferenceTarget, SymbolKind, TocEntry,
    ast::{LocationRef, PreparedBody, RichInline},
    model::{DefinitionOrigin, SectionReference},
};

/// A document owns exactly one sequence of root blocks. Keep ordinary nodes
/// during editing and when an index would only point back to those same nodes.
#[derive(Debug)]
pub(crate) enum Body<'a> {
    Nodes(Vec<Block<'a>>),
    Indexed(Box<RowStore<'a>>),
    /// A conversion borrows unchanged blocks from the parsed document.
    Prepared(Box<PreparedBody<'a>>),
}

impl Default for Body<'_> {
    fn default() -> Self {
        Self::Nodes(Vec::new())
    }
}

impl<'a> Body<'a> {
    /// Only the grammar and unfinished extension sessions work on model nodes.
    /// Readers of a finished document go through `DocumentRef::blocks`.
    #[expect(clippy::unreachable, reason = "only the editable model exposes nodes")]
    pub(crate) fn editable_nodes(&self) -> &[Block<'a>] {
        let Self::Nodes(nodes) = self else {
            unreachable!("indexed blocks must be read through DocumentRef::blocks")
        };
        nodes
    }

    #[expect(clippy::unreachable, reason = "only the editable model exposes nodes")]
    pub(crate) fn editable_nodes_mut(&mut self) -> &mut Vec<Block<'a>> {
        let Self::Nodes(nodes) = self else {
            unreachable!("indexed blocks must be read through DocumentRef::blocks")
        };
        nodes
    }
}

impl<'a> Document<'a> {
    // An extension can replace any block until its last processor finishes.
    // Once edits settle, use the same row writer as nested block bodies.
    pub(crate) fn finish_edits(&mut self, source: &'a str) {
        if self.blocks.editable_nodes().is_empty() || u32::try_from(source.len()).is_err() {
            return;
        }
        let mut packed = RowStore {
            source,
            lines: Lines::new(source),
            ..RowStore::default()
        };
        let mut counts = Counts::default();
        if counts
            .blocks(self.blocks.editable_nodes(), &packed)
            .is_none()
        {
            return;
        }
        packed.blocks.reserve_exact(counts.blocks as usize);
        packed.inlines.reserve_exact(counts.inlines as usize);
        packed.sections.reserve_exact(counts.sections);
        packed.other_blocks.reserve_exact(counts.other_blocks);
        packed.rich_inlines.reserve_exact(counts.rich_inlines);
        packed.other_inlines.reserve_exact(counts.other_inlines);
        packed.nested.reserve_exact(counts.nested);
        packed.root = packed.push_blocks(take(self.blocks.editable_nodes_mut()));
        self.install(packed);
    }

    fn install(&mut self, mut packed: RowStore<'a>) {
        // An identity index adds a lookup to every read. Keep the nodes
        // themselves when all root rows point at them in order.
        if packed.root.len as usize == packed.other_blocks.len()
            && packed.headings.is_empty()
            && packed
                .blocks(packed.root)
                .iter()
                .enumerate()
                .all(|(i, row)| matches!(row, BlockRow::Other(id) if *id as usize == i))
        {
            self.blocks = Body::Nodes(packed.other_blocks);
            return;
        }
        packed.trim();
        self.index_catalogs(&mut packed);
        self.blocks = Body::Indexed(Box::new(packed));
    }

    fn index_catalogs(&mut self, packed: &mut RowStore<'a>) {
        packed.pack_notes(&mut self.footnotes);
        let toc = &mut self.toc_entries;
        packed.headings.reserve(
            toc.len()
                .saturating_sub(packed.headings.len())
                .min(self.references.len()),
        );
        if !self.references.is_empty() {
            for (index, entry) in toc.iter().enumerate() {
                if let Some((Cow::Borrowed(id), target)) =
                    self.references.get_key_value(entry.id.as_ref())
                    && Heading::matches(entry, target)
                    && let id = *id
                    && let Some(target) = self.references.remove(id)
                {
                    let mut heading = Heading::new(index, target.origin);
                    if let Some(section) = target.section {
                        heading.set_section(section, entry);
                    }
                    packed.headings.insert(id, heading);
                }
            }
        }
        // Sections are stored in postorder. Preserve catalog order separately
        // only if every entry can be read from its original section.
        let mut order = if packed.headings.len() == toc.len() {
            vec![u32::MAX; toc.len()]
        } else {
            Vec::new()
        };
        for (row, stored) in packed.sections.iter_mut().enumerate() {
            let section = &mut stored.record;
            if let Some(id) = section.id.as_deref()
                && let Some(heading) = packed.headings.get(id)
                && let Some(entry) = toc.get(heading.index())
            {
                let same_location = stored
                    .locations
                    .matches_heading(&entry.location, &packed.lines);
                if !entry.records_heading(section.occurrence(), same_location) {
                    continue;
                }
                section.title.share_content(&entry.title);
                if let Some(slot) = order.get_mut(heading.index())
                    && entry.occurrence.as_ref() == section.occurrence()
                    && same_location
                    && entry.level == section.level
                    && entry.kind == section.kind
                    && entry.number() == section.number()
                    && entry.xreflabel.is_none()
                    && entry.title.shares_storage(&section.title)
                {
                    *slot = index(row);
                }
            }
        }
        if !order.is_empty() && !order.contains(&u32::MAX) {
            packed.catalog = Some(Box::new(SectionOrder {
                toc: order.into_boxed_slice(),
                slots: Box::default(),
            }));
            *toc = Vec::new();
            packed.pack_titles();
            packed.index_headings();
        } else {
            toc.shrink_to_fit();
        }
        packed.headings.shrink_to_fit();
        self.references.shrink_to_fit();
    }
}

// Check every index before consuming any part of the tree. A result too
// large for a 32-bit row number stays in its original representation.
#[derive(Default)]
struct Counts {
    blocks: u32,
    inlines: u32,
    sections: usize,
    other_blocks: usize,
    other_inlines: usize,
    nested: usize,
    rich_inlines: usize,
}

impl Counts {
    fn blocks(&mut self, blocks: &[Block<'_>], packed: &RowStore<'_>) -> Option<()> {
        self.blocks = self.blocks.checked_add(u32::try_from(blocks.len()).ok()?)?;
        for block in blocks {
            if let Block::Section(section) = block
                && section.metadata.caption.is_none()
            {
                self.sections += 1;
                self.blocks(&section.content, packed)?;
            } else if let Block::Paragraph(p) = block
                && packed.paragraph_span(p).is_some()
            {
                self.inlines(p.content.inlines(), packed)?;
            } else {
                self.other_blocks += 1;
            }
        }
        Some(())
    }

    fn inlines(&mut self, nodes: &[InlineNode<'_>], packed: &RowStore<'_>) -> Option<()> {
        self.inlines = self.inlines.checked_add(u32::try_from(nodes.len()).ok()?)?;
        for node in nodes {
            match (packed.inline_span(node), node) {
                (None, _) if RichInline::supports(node) => self.rich_inlines += 1,
                (None, _) => self.other_inlines += 1,
                (Some(span), InlineNode::Formatted(f))
                    if !packed.simple_format(span, f.form, &f.content) =>
                {
                    self.nested += 1;
                    self.inlines(f.content.inlines(), packed)?;
                }
                (Some(_), _) => {}
            }
        }
        Some(())
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Rows {
    start: u32,
    len: u32,
}

impl Rows {
    pub(crate) fn range(self) -> Range<usize> {
        self.start as usize..(self.start + self.len) as usize
    }

    pub(crate) fn indices(self) -> Range<u32> {
        self.start..self.start + self.len
    }

    fn reserve<T: Copy>(rows: &mut Vec<T>, len: usize, placeholder: T) -> Self {
        let start = rows.len();
        rows.resize(start + len, placeholder);
        Self {
            start: index(start),
            len: index(len),
        }
    }
}

#[expect(
    clippy::expect_used,
    reason = "source length bounds structural rows, expanded inlines are checked separately"
)]
fn index(value: usize) -> u32 {
    u32::try_from(value).expect("row counts and input length checked before packing")
}

const COLUMN_CHUNK: usize = 256;

/// Character offsets at fixed byte intervals bound the work of resolving
/// a column, even on a single long line. Counting leading UTF-8 bytes also
/// works when a chunk splits a character. ASCII documents need no index.
#[derive(Debug)]
struct Columns<'a> {
    source: &'a str,
    starts: Vec<u32>,
}

impl<'a> Columns<'a> {
    fn new(source: &'a str) -> Option<Box<Self>> {
        if source.is_ascii() {
            return None;
        }
        let mut starts = Vec::with_capacity(source.len() / COLUMN_CHUNK + 1);
        starts.push(0);
        let mut chars = 0;
        for chunk in source.as_bytes().as_chunks::<COLUMN_CHUNK>().0 {
            chars += Self::count(chunk);
            starts.push(chars);
        }
        Some(Box::new(Self { source, starts }))
    }

    fn count(bytes: &[u8]) -> u32 {
        index(bytes.iter().filter(|&&b| b & 0xc0 != 0x80).count())
    }

    #[expect(
        clippy::indexing_slicing,
        reason = "a checkpoint exists for each chunk and EOF"
    )]
    fn before(&self, offset: usize) -> u32 {
        let chunk = offset / COLUMN_CHUNK;
        self.starts[chunk] + Self::count(&self.source.as_bytes()[chunk * COLUMN_CHUNK..offset])
    }

    fn column(&self, start: usize, offset: usize) -> u32 {
        if offset - start <= COLUMN_CHUNK {
            index(self.source[start..offset].chars().count()) + 1
        } else {
            self.before(offset) - self.before(start) + 1
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct Lines<'a> {
    columns: Option<Box<Columns<'a>>>,
    starts: Arc<[u32]>,
    dense: Option<std::sync::Arc<crate::grammar::DenseLines>>,
    // Only remapped sources need an index of original positions.
    origins: Option<Box<crate::grammar::Origins>>,
}

impl<'a> Lines<'a> {
    fn new(source: &'a str) -> Self {
        let mut starts = vec![0];
        starts.extend(source.match_indices('\n').map(|(i, _)| index(i + 1)));
        Self {
            starts: starts.into(),
            columns: Columns::new(source),
            ..Self::default()
        }
    }

    fn direct(map: &crate::grammar::LineMap, ranges: &[crate::model::SourceRange]) -> Self {
        Self {
            starts: Arc::default(),
            columns: None,
            dense: map.dense.clone(),
            origins: (!ranges.is_empty())
                .then(|| Box::new(crate::grammar::Origins::new(ranges, map))),
        }
    }

    pub(crate) fn absolute(&self, offset: u32) -> usize {
        let offset = offset as usize;
        self.origins
            .as_ref()
            .map_or(offset, |map| map.absolute(offset))
    }

    pub(crate) fn original_position(
        &self,
        offset: u32,
    ) -> (u32, u32, Option<&std::sync::Arc<Vec<String>>>) {
        let (line, column) = self.position(offset);
        self.origins.as_ref().map_or((line, column, None), |map| {
            map.position(offset as usize, line, column)
        })
    }

    fn column(&self, start: u32, offset: u32) -> u32 {
        self.columns.as_ref().map_or_else(
            || offset - start + 1,
            |columns| columns.column(start as usize, offset as usize),
        )
    }

    fn matches(&self, pos: &Position, offset: u32) -> bool {
        if self.dense.is_some() {
            return pos.file.is_none() && (pos.line, pos.column) == self.position(offset);
        }
        let Some(line) = pos.line.checked_sub(1).map(|line| line as usize) else {
            return false;
        };
        pos.file.is_none()
            && self.starts.get(line).is_some_and(|&start| {
                offset >= start
                    && self
                        .columns
                        .as_ref()
                        .is_none_or(|columns| columns.source.is_char_boundary(offset as usize))
                    && self.column(start, offset) == pos.column
            })
            && self.starts.get(line + 1).is_none_or(|&next| offset < next)
    }

    #[expect(
        clippy::indexing_slicing,
        reason = "line zero starts at offset zero, so partition_point cannot be zero"
    )]
    pub(crate) fn position(&self, offset: u32) -> (u32, u32) {
        if let Some(index) = &self.dense {
            let (line, start) = index.at(offset as usize);
            return (line + 1, offset - start + 1);
        }
        let line = self.starts.partition_point(|&start| start <= offset);
        (index(line), self.column(self.starts[line - 1], offset))
    }
}

/// Inclusive byte endpoints. Store these only when the line index reproduces
/// both original positions exactly, including their Unicode column numbers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Span {
    pub(crate) start: u32,
    pub(crate) end: u32,
}

impl Span {
    fn validated(location: &Location) -> Self {
        Self {
            start: index(location.absolute_start),
            end: index(location.absolute_end),
        }
    }

    fn delimiter_width(form: FormattingForm) -> u32 {
        1 + u32::from(form == FormattingForm::Unconstrained)
    }

    pub(crate) fn inner(self, form: FormattingForm) -> Self {
        let width = Self::delimiter_width(form);
        Self {
            start: self.start + width,
            end: self.end - width,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum BlockRow {
    Section {
        section: u32,
        children: Rows,
    },
    Paragraph {
        span: Span,
        body: Rows,
        pending: bool,
    },
    Short {
        span: Span,
        tokens: Rows,
    },
    PlainRun {
        span: Span,
        lengths: Rows,
        width: Option<std::num::NonZeroU8>,
    },
    List {
        block: u32,
        items: Rows,
    },
    Text {
        header: u32,
        body: Rows,
    },
    WithBody {
        block: u32,
        body: Rows,
    },
    Table {
        block: u32,
        grid: Grid,
    },
    Other(u32),
}

// All these kinds already own a boxed header. Keep the pointers together
// instead of reserving a full Block slot for each listing or literal.
#[derive(Debug)]
pub(crate) enum TextBlock<'a> {
    Listing(crate::model::Listing<'a>),
    Literal(crate::model::Literal<'a>),
    Verse(crate::model::Verse<'a>),
    Passthrough(crate::model::Passthrough<'a>),
    Comment(crate::model::DelimitedComment<'a>),
}

impl<'a> TextBlock<'a> {
    pub(crate) fn metadata(&self) -> &crate::BlockMetadata<'a> {
        match self {
            Self::Listing(node) => &node.0.metadata,
            Self::Literal(node) => &node.0.metadata,
            Self::Verse(node) => &node.0.metadata,
            Self::Passthrough(node) => &node.0.metadata,
            Self::Comment(node) => &node.0.metadata,
        }
    }
}

/// Single-inline cells can use the inline's own location. Other grids
/// retain a paragraph span and a range of children for each cell.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Grid {
    pub(crate) cells: Rows,
    pub(crate) width: u16,
    pub(crate) single: bool,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum InlineRow {
    Autolink {
        span: Span,
        suffix: u16,
        hide_uri_scheme: bool,
    },
    Verbatim {
        span: Span,
    },
    Plain {
        span: Span,
        escaped: bool,
    },
    Symbol {
        span: Span,
        kind: SymbolKind,
    },
    Formatted {
        span: Span,
        kind: FormatKind,
        form: FormattingForm,
    },
    Nested {
        id: u32,
        kind: FormatKind,
        form: FormattingForm,
    },
    Definition(u32),
    Rich(u32),
    Other(u32),
}

pub(crate) type Headings<'a> = HashMap<&'a str, Heading<'a>>;

/// A registered heading can share its title, ID, occurrence and location
/// with its TOC entry. The reference number can differ from the TOC number.
#[derive(Debug)]
pub(crate) enum Heading<'a> {
    Pending(usize),
    Section(usize),
    Separate(Box<HeadingDetails<'a>>),
}

#[derive(Debug)]
pub(crate) struct HeadingDetails<'a> {
    index: usize,
    origin: DefinitionOrigin<'a>,
    reference: Option<SectionReference>,
}

impl<'a> Heading<'a> {
    pub(crate) fn new(index: usize, origin: DefinitionOrigin<'a>) -> Self {
        if origin.is_recorded() {
            Self::Separate(Box::new(HeadingDetails {
                index,
                origin,
                reference: None,
            }))
        } else {
            Self::Pending(index)
        }
    }

    pub(crate) fn index(&self) -> usize {
        match self {
            Self::Pending(index) | Self::Section(index) => *index,
            Self::Separate(details) => details.index,
        }
    }

    pub(crate) fn origin(&self) -> DefinitionOrigin<'a> {
        if let Self::Separate(details) = self {
            details.origin
        } else {
            DefinitionOrigin::default()
        }
    }

    pub(crate) fn set_section(&mut self, reference: SectionReference, entry: &TocEntry<'_>) {
        if let Self::Separate(details) = self {
            details.reference = Some(reference);
        } else if reference.name == "section" && reference.number() == entry.number() {
            *self = Self::Section(self.index());
        } else {
            *self = Self::Separate(Box::new(HeadingDetails {
                index: self.index(),
                origin: DefinitionOrigin::default(),
                reference: Some(reference),
            }));
        }
    }

    pub(crate) fn category(&self) -> Option<&'static str> {
        match self {
            Self::Pending(_) => None,
            Self::Section(_) => Some("section"),
            Self::Separate(details) => Some(details.reference.as_ref()?.name),
        }
    }

    pub(crate) fn number<'doc>(
        &'doc self,
        entry: crate::ast::TocEntryRef<'doc>,
    ) -> Option<&'doc str> {
        match self {
            Self::Pending(_) => None,
            Self::Section(_) => entry.number(),
            Self::Separate(details) => details.reference.as_ref()?.number(),
        }
    }

    // Unresolved title nodes can still change in the semantic passes.
    pub(crate) fn settled(entry: &TocEntry<'_>) -> bool {
        direct::resolved_end(0, entry.title.as_inlines()).is_some()
    }

    fn matches(entry: &TocEntry<'_>, target: &ReferenceTarget<'_>) -> bool {
        target.document_label.is_none()
            && !target.bibliography
            && !target.automatic_citation
            && target.caption.is_none()
            && target.xreflabel.is_none()
            && target.target == entry.id
            && target.location == entry.location
            && target.occurrence == entry.occurrence
            && target.title.as_ref() == entry.title.as_content()
            && Self::settled(entry)
    }

    pub(crate) fn section_target(entry: &TocEntry<'a>) -> ReferenceTarget<'a> {
        let mut target = Self::target(entry);
        target.section = Some(entry.section_reference());
        target
    }

    fn target(entry: &TocEntry<'a>) -> ReferenceTarget<'a> {
        let mut target = ReferenceTarget::new(entry.id.clone(), entry.location.clone());
        target.title = entry.title.as_content().cloned();
        target.occurrence.clone_from(&entry.occurrence);
        target
    }

    pub(crate) fn expand(&self, entry: &TocEntry<'a>) -> ReferenceTarget<'a> {
        let mut target = Self::target(entry);
        target.origin = self.origin();
        target.section = match self {
            Self::Pending(_) => None,
            Self::Section(_) => Some(entry.section_reference()),
            Self::Separate(details) => details.reference.clone(),
        };
        target
    }
}

// The common item has an eight-byte body. Only items with child blocks or
// unusually long inline sequences need a second pair of full-width ranges.
#[derive(Debug)]
pub(crate) struct Item {
    pub(crate) span: Span,
    pub(crate) marker_len: u16,
    pub(crate) level: u8,
    pub(crate) checked: Option<crate::ListItemCheckedStatus>,
    body: ItemBody,
}

#[derive(Clone, Copy, Debug)]
enum ItemBody {
    // The text runs to the end of the item. Zero tokens means plain text.
    Tokens { skip: u8, len: u16, start: u32 },
    Inlines { len: u16, start: u32 },
    Extended(u32),
}

#[derive(Debug)]
struct ItemDetails {
    principal: Rows,
    attached: Rows,
}

impl Item {
    pub(crate) fn attached(&self, store: &RowStore<'_>) -> Rows {
        match self.body {
            ItemBody::Extended(id) => store.details(id).attached,
            ItemBody::Tokens { .. } | ItemBody::Inlines { .. } => Rows::default(),
        }
    }

    pub(crate) fn principal(&self, store: &RowStore<'_>) -> Rows {
        match self.body {
            ItemBody::Extended(id) => store.details(id).principal,
            ItemBody::Tokens { start, len, .. } | ItemBody::Inlines { start, len } => Rows {
                start,
                len: u32::from(len),
            },
        }
    }
}

#[derive(Debug)]
pub(crate) struct SectionRow<'a> {
    pub(crate) record: crate::model::section::SectionData<'a>,
    pub(crate) locations: SectionLocations,
    pub(crate) plain_title: Option<Span>,
}

/// Keep the original pair when a section crosses files or its endpoints
/// cannot be represented exactly by the document's line index.
#[derive(Debug)]
pub(crate) enum SectionLocations {
    Indexed { body: Span, heading: Span },
    Original(Box<(Location, Location)>),
}

impl SectionLocations {
    // The catalog already knows the line numbers. Verify the offsets
    // directly instead of searching the line index twice per heading.
    fn matches_heading(&self, location: &Location, lines: &Lines<'_>) -> bool {
        match self {
            Self::Indexed { heading, .. } => {
                location.absolute_start == heading.start as usize
                    && location.absolute_end == heading.end as usize
                    && lines.matches(&location.start, heading.start)
                    && lines.matches(&location.end, heading.end)
            }
            Self::Original(pair) => pair.1 == *location,
        }
    }

    pub(crate) fn body<'a>(&'a self, lines: &'a Lines<'a>) -> LocationRef<'a> {
        match self {
            Self::Indexed { body, .. } => LocationRef::indexed(lines, *body),
            Self::Original(pair) => (&pair.0).into(),
        }
    }

    pub(crate) fn heading<'a>(&'a self, lines: &'a Lines<'a>) -> LocationRef<'a> {
        match self {
            Self::Indexed { heading, .. } => LocationRef::indexed(lines, *heading),
            Self::Original(pair) => (&pair.1).into(),
        }
    }
}

impl<'a> RowStore<'a> {
    fn push_section(&mut self, record: crate::model::section::SectionRecord<'a>) {
        let locations = if self.lines.origins.is_none()
            && let Some(body) = self.span(&record.location)
            && let Some(heading) = self.span(&record.heading_location)
        {
            SectionLocations::Indexed { body, heading }
        } else {
            SectionLocations::Original(Box::new((record.location, record.heading_location)))
        };
        self.sections.push(SectionRow {
            record: record.data,
            locations,
            plain_title: None,
        });
    }
}

#[derive(Debug)]
pub(crate) struct Note<'a> {
    location: NoteLocation,
    pub(crate) id: Option<Cow<'a, str>>,
    pub(crate) number: u32,
    pub(crate) body: Rows,
}

#[derive(Debug)]
enum NoteLocation {
    Indexed(Span),
    Original(Box<Location>),
}

impl Note<'_> {
    pub(crate) fn location<'a>(&'a self, store: &'a RowStore<'a>) -> LocationRef<'a> {
        match &self.location {
            NoteLocation::Indexed(span) => LocationRef::indexed(&store.lines, *span),
            NoteLocation::Original(location) => location.as_ref().into(),
        }
    }
}

struct SectionOrder {
    toc: Box<[u32]>,
    slots: Box<[u32]>,
}

#[derive(Default)]
pub(crate) struct RowStore<'a> {
    /// Pending nodes have already been mapped to their original source.
    locations_remapped: bool,
    source: &'a str,
    catalog: Option<Box<SectionOrder>>,
    pub(crate) headings: Headings<'a>,
    pub(crate) lines: Lines<'a>,
    pub(crate) root: Rows,
    blocks: Vec<BlockRow>,
    tokens: Vec<Token>,
    lengths: Vec<u8>,
    items: Vec<Item>,
    item_details: Vec<ItemDetails>,
    inlines: Vec<InlineRow>,
    nested: Vec<(Span, Rows)>,
    pub(crate) sections: Vec<SectionRow<'a>>,
    pub(crate) text_blocks: Vec<TextBlock<'a>>,
    pub(crate) other_blocks: Vec<Block<'a>>,
    pub(crate) notes: Box<[Note<'a>]>,
    rich_inlines: Vec<RichInline<'a>>,
    other_inlines: Vec<InlineNode<'a>>,
}

// Debugging one handle should not print every other node and its source.
impl Debug for RowStore<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
        f.debug_struct("RowStore")
            .field("blocks", &self.blocks.len())
            .field("inlines", &self.inlines.len())
            .finish_non_exhaustive()
    }
}

impl<'a> RowStore<'a> {
    fn trim(&mut self) {
        self.items.shrink_to_fit();
        self.item_details.shrink_to_fit();
        // Avoid reallocating tiny row buffers solely to trim a few bytes.
        if self.blocks.capacity() > 4 {
            self.blocks.shrink_to_fit();
        }
        self.lengths.shrink_to_fit();
        self.tokens.shrink_to_fit();
        self.sections.shrink_to_fit();
        if self.inlines.capacity() > 4 {
            self.inlines.shrink_to_fit();
        }
        self.nested.shrink_to_fit();
        self.text_blocks.shrink_to_fit();
        self.other_blocks.shrink_to_fit();
        self.other_inlines.shrink_to_fit();
        self.rich_inlines.shrink_to_fit();
    }

    #[expect(
        clippy::indexing_slicing,
        reason = "item ranges are assigned at insertion"
    )]
    pub(crate) fn items(&self, rows: Rows) -> &[Item] {
        &self.items[rows.range()]
    }

    #[expect(
        clippy::indexing_slicing,
        reason = "only extended items have a details index"
    )]
    fn details(&self, id: u32) -> &ItemDetails {
        &self.item_details[id as usize]
    }

    pub(crate) fn item_tokens(&self, item: &Item) -> Option<Tokens<'_>> {
        let ItemBody::Tokens { skip, start, len } = item.body else {
            return None;
        };
        Some(Tokens::new(
            self,
            Span {
                start: item.span.start + u32::from(skip),
                end: item.span.end,
            },
            Rows {
                start,
                len: u32::from(len),
            },
        ))
    }

    pub(crate) fn marker(&self, item: &Item) -> &'a str {
        let start = item.span.start as usize;
        &self.source[start..start + usize::from(item.marker_len)]
    }

    #[expect(
        clippy::indexing_slicing,
        reason = "private row ranges are reserved together and never removed"
    )]
    pub(crate) fn blocks(&self, rows: Rows) -> &[BlockRow] {
        &self.blocks[rows.range()]
    }

    #[expect(
        clippy::indexing_slicing,
        reason = "private row ranges are reserved together and never removed"
    )]
    pub(crate) fn inlines(&self, rows: Rows) -> &[InlineRow] {
        &self.inlines[rows.range()]
    }

    #[expect(
        clippy::indexing_slicing,
        reason = "section rows contain the index assigned at insertion"
    )]
    pub(crate) fn section(&self, id: u32) -> &SectionRow<'a> {
        &self.sections[id as usize]
    }

    #[expect(
        clippy::indexing_slicing,
        reason = "text headers are indexed at insertion"
    )]
    pub(crate) fn text_block(&self, id: u32) -> &TextBlock<'a> {
        &self.text_blocks[id as usize]
    }

    #[expect(
        clippy::indexing_slicing,
        reason = "fallback rows contain the index assigned at insertion"
    )]
    pub(crate) fn block(&self, id: u32) -> &Block<'a> {
        &self.other_blocks[id as usize]
    }

    #[expect(
        clippy::indexing_slicing,
        reason = "fallback rows contain the index assigned at insertion"
    )]
    pub(crate) fn inline(&self, id: u32) -> &InlineNode<'a> {
        &self.other_inlines[id as usize]
    }

    #[expect(clippy::indexing_slicing, reason = "row IDs are assigned at insertion")]
    pub(crate) fn rich(&self, id: u32) -> &RichInline<'a> {
        &self.rich_inlines[id as usize]
    }

    #[expect(
        clippy::indexing_slicing,
        reason = "nested formats receive their index at insertion"
    )]
    #[inline]
    pub(crate) fn nested(&self, id: u32) -> (Span, Rows) {
        self.nested[id as usize]
    }

    #[expect(
        clippy::indexing_slicing,
        clippy::unreachable,
        reason = "a grid reserves all cells together and checks single-inline spans at insertion"
    )]
    #[inline]
    pub(crate) fn cell(&self, single: bool, at: u32) -> (Span, Rows) {
        if single {
            let (InlineRow::Plain { span, .. } | InlineRow::Formatted { span, .. }) =
                self.inlines[at as usize]
            else {
                unreachable!("invalid grid cell")
            };
            (span, Rows { start: at, len: 1 })
        } else {
            self.nested(at)
        }
    }

    // Most formatting wraps a single run of unescaped source text. Only
    // elide that child if its complete span and text can be reproduced.
    fn simple_format(
        &self,
        span: Span,
        form: FormattingForm,
        content: &crate::Content<'_>,
    ) -> bool {
        let [InlineNode::Plain(plain)] = content.inlines() else {
            return false;
        };
        !plain.escaped
            && span.end - span.start >= 2 * Span::delimiter_width(form)
            && self.text_span(&plain.location, &plain.content) == Some(span.inner(form))
    }

    fn push_format(
        &mut self,
        span: Span,
        kind: FormatKind,
        form: FormattingForm,
        content: crate::Content<'a>,
    ) -> InlineRow {
        if self.simple_format(span, form, &content) {
            return InlineRow::Formatted { span, kind, form };
        }
        let body = self.push_inlines(content.into_inlines());
        let id = index(self.nested.len());
        self.nested.push((span, body));
        InlineRow::Nested { id, kind, form }
    }

    #[expect(
        clippy::indexing_slicing,
        reason = "definition indices are assigned by pack_notes"
    )]
    pub(crate) fn note(&self, id: u32) -> &Note<'a> {
        &self.notes[id as usize]
    }

    // Only the final semantic pass knows whether a defining occurrence and
    // its catalog entry agree. Keep other occurrences independent, including
    // references to the same named note and notes in cell-local catalogs.
    #[expect(
        clippy::indexing_slicing,
        reason = "rich rows refer to the original payload order"
    )]
    fn pack_notes(&mut self, definitions: &mut Vec<crate::FootnoteDefinition<'a>>) {
        if definitions.is_empty() || u32::try_from(definitions.len()).is_err() {
            return;
        }
        let mut counts = Counts {
            inlines: index(self.inlines.len()),
            ..Counts::default()
        };
        for definition in &*definitions {
            if definition.registration_substitutions.is_some()
                || counts.inlines(definition.content.inlines(), self).is_none()
            {
                return;
            }
        }
        if self
            .nested
            .len()
            .checked_add(counts.nested)
            .is_none_or(|n| u32::try_from(n).is_err())
        {
            return;
        }
        let mut replacements = Vec::with_capacity(self.rich_inlines.len());
        let mut kept = 0;
        self.rich_inlines.retain(|node| {
            if let RichInline::Footnote(note) = node
                && let Some(body) = &note.content
                && note.definition_source.is_none()
                && note.registration_substitutions.is_none()
                && let Ok(i) = definitions.binary_search_by_key(&note.number, |d| d.number)
                && let Some(definition) = definitions.get(i)
                && definition.id == note.id
                && definition.location == note.location
                && *body == definition.content
            {
                replacements.push(InlineRow::Definition(index(i)));
                return false;
            }
            replacements.push(InlineRow::Rich(kept));
            kept += 1;
            true
        });
        if self.rich_inlines.len() != replacements.len() {
            for row in &mut self.inlines {
                if let InlineRow::Rich(id) = *row {
                    *row = replacements[id as usize];
                }
            }
        }
        drop(replacements);
        self.inlines
            .reserve_exact(counts.inlines as usize - self.inlines.len());
        self.notes = take(definitions)
            .into_iter()
            .map(|note| Note {
                location: if self.lines.origins.is_none()
                    && let Some(span) = self.span(&note.location)
                {
                    NoteLocation::Indexed(span)
                } else {
                    NoteLocation::Original(Box::new(note.location))
                },
                id: note.id,
                number: note.number,
                body: self
                    .push_inlines(std::sync::Arc::unwrap_or_clone(note.content).into_inlines()),
            })
            .collect();
        self.rich_inlines.shrink_to_fit();
    }

    fn keep_inline(&mut self, node: InlineNode<'a>) -> InlineRow {
        if let InlineNode::Autolink(link) = &node
            && !link.bracketed
            && let crate::Source::Url(url) = &link.url
            && let Some(suffix) = url.file_suffix_len()
            && let Some(span) = self.text_span(&link.location, url.as_str())
        {
            return InlineRow::Autolink {
                span,
                suffix,
                hide_uri_scheme: link.hide_uri_scheme,
            };
        }
        match RichInline::pack(node) {
            Ok(rich) => {
                let id = index(self.rich_inlines.len());
                if self.rich_inlines.is_empty() {
                    self.rich_inlines.reserve_exact(1);
                }
                self.rich_inlines.push(rich);
                InlineRow::Rich(id)
            }
            Err(other) => {
                let id = index(self.other_inlines.len());
                if self.other_inlines.is_empty() {
                    self.other_inlines.reserve_exact(1);
                }
                self.other_inlines.push(other);
                InlineRow::Other(id)
            }
        }
    }

    pub(crate) fn toc_order(&self) -> &[u32] {
        self.catalog.as_ref().map_or(&[], |catalog| &catalog.toc)
    }

    pub(crate) fn indexed_headings(&self) -> bool {
        self.catalog
            .as_ref()
            .is_some_and(|catalog| !catalog.slots.is_empty())
    }

    // When each heading is its section, keep just TOC indices in the
    // lookup table. Reuse the original randomized hasher and always check
    // the actual ID. Other references need the full map.
    #[expect(
        clippy::indexing_slicing,
        reason = "slots wrap modulo the nonempty table length"
    )]
    fn index_headings(&mut self) {
        if !self
            .headings
            .values()
            .all(|h| matches!(h, Heading::Section(_)))
        {
            return;
        }
        let count = self.toc_order().len();
        // Keep at least a third of the buckets empty to bound the load.
        let mut slots = vec![u32::MAX; count + count / 2 + 1];
        for (id, heading) in &self.headings {
            let mut slot = self.first_slot(id, slots.len());
            while slots[slot] != u32::MAX {
                slot = (slot + 1) % slots.len();
            }
            slots[slot] = index(heading.index());
        }
        if let Some(catalog) = &mut self.catalog {
            catalog.slots = slots.into_boxed_slice();
        }
        self.headings.clear();
    }

    fn first_slot(&self, id: &str, len: usize) -> usize {
        use std::hash::BuildHasher;
        usize::try_from(self.headings.hasher().hash_one(id) % len as u64).unwrap_or_default()
    }

    #[expect(
        clippy::indexing_slicing,
        reason = "only indices from the verified TOC are stored"
    )]
    pub(crate) fn heading_index(&self, id: &str) -> Option<usize> {
        let catalog = self.catalog.as_ref()?;
        if catalog.slots.is_empty() {
            return None;
        }
        let start = self.first_slot(id, catalog.slots.len());
        let (before, after) = catalog.slots.split_at(start);
        for &slot in after.iter().chain(before) {
            if slot == u32::MAX {
                return None;
            }
            let section = self.section(catalog.toc[slot as usize]);
            if section.record.id.as_deref() == Some(id) {
                return Some(slot as usize);
            }
        }
        None
    }

    // Only shared TOC entries reach here. Both the heading and its target
    // can now read the same text without keeping a one-element inline vector.
    fn pack_titles(&mut self) {
        if self.lines.origins.is_some() {
            return;
        }
        let mut sections = take(&mut self.sections);
        for row in &mut sections {
            let section = &mut row.record;
            if section.id.is_some()
                && section.title.source().is_none()
                && let [InlineNode::Plain(plain)] = section.title.as_inlines()
                && !plain.escaped
                && let Some(span) = self.text_span(&plain.location, &plain.content)
                && self
                    .source
                    .get(span.start as usize..=span.end as usize)
                    .is_some()
            {
                row.plain_title = Some(span);
                section.title = crate::TitleSlot::default();
            }
        }
        self.sections = sections;
    }

    fn span(&self, location: &Location) -> Option<Span> {
        let start = u32::try_from(location.absolute_start).ok()?;
        let end = u32::try_from(location.absolute_end).ok()?;
        (start <= end
            && (end as usize) < self.source.len()
            && self.lines.origins.as_ref().is_none_or(|map| {
                map.covers(start as usize, end as usize, self.locations_remapped)
            })
            && self.lines.matches(&location.start, start)
            && self.lines.matches(&location.end, end))
        .then_some(Span { start, end })
    }

    fn paragraph_span(&self, p: &Paragraph<'_>) -> Option<Span> {
        if !p.metadata.is_default() || p.title.is_present() {
            return None;
        }
        self.text_span(&p.location, p.source_text?)
    }

    fn inline_span(&self, node: &InlineNode<'_>) -> Option<Span> {
        if let InlineNode::Plain(p) = node {
            self.text_span(&p.location, &p.content)
        } else if let InlineNode::Verbatim(text) = node {
            self.text_span(&text.location, &text.content)
        } else if matches!(node, InlineNode::Symbol(_))
            || matches!(node, InlineNode::Formatted(s) if s.id().is_none() && s.role().is_none())
        {
            self.span(node.location())
        } else {
            None
        }
    }

    fn text_span(&self, location: &Location, text: &str) -> Option<Span> {
        let span = self.span(location)?;
        (self.text(span) == text).then_some(span)
    }

    #[inline]
    pub(crate) fn text(&self, span: Span) -> &'a str {
        let start = span.start as usize;
        let end = span.end as usize;
        if let Some(text) = self.source.get(start..=end) {
            return text;
        }
        // Locations end at the first byte of the final character.
        let width = self.source[end..].chars().next().map_or(0, char::len_utf8);
        &self.source[start..end + width]
    }

    #[expect(
        clippy::indexing_slicing,
        reason = "the loop visits exactly the rows just reserved"
    )]
    fn push_inlines(&mut self, inlines: Vec<InlineNode<'a>>) -> Rows {
        let rows = Rows::reserve(&mut self.inlines, inlines.len(), InlineRow::Other(0));
        for (i, inline) in rows.range().zip(inlines) {
            self.inlines[i] = self.pack_inline(inline);
        }
        rows
    }

    fn pack_inline(&mut self, inline: InlineNode<'a>) -> InlineRow {
        let span = self.inline_span(&inline);
        match (inline, span) {
            (InlineNode::Plain(p), Some(span)) => InlineRow::Plain {
                span,
                escaped: p.escaped,
            },
            (InlineNode::Verbatim(_), Some(span)) => InlineRow::Verbatim { span },
            (InlineNode::Symbol(s), Some(span)) => InlineRow::Symbol { span, kind: s.kind },
            (InlineNode::Formatted(s), Some(span)) => {
                self.push_format(span, s.kind, s.form, s.content)
            }
            (other, _) => self.keep_inline(other),
        }
    }
}
