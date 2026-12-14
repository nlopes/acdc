//! Immutable storage for completed parses. Children occupy consecutive rows,
//! even when they have descendants of their own. Exceptions keep their original
//! model values, so reads never have to parse source text a second time.

mod direct;
mod short;
pub(crate) use direct::Direct;
pub(crate) use short::{BlockRows, Token, Tokens};

use std::{borrow::Cow, collections::HashMap, fmt, mem, ops::Range};

use crate::{
    Block, Document, FormatKind, FormattingForm, InlineNode, Location, Paragraph, Position,
    ReferenceTarget, SymbolKind, TocEntry,
    ast::RichInline,
    model::{DefinitionOrigin, SectionReference},
};

#[derive(Debug)]
pub(crate) struct Tree<'a> {
    pub(crate) document: Document<'a>,
    pub(crate) packed: Option<Box<Packed<'a>>>,
}

impl<'a> From<Document<'a>> for Tree<'a> {
    fn from(document: Document<'a>) -> Self {
        Self {
            document,
            packed: None,
        }
    }
}

impl<'a> Tree<'a> {
    pub(crate) fn compact(&mut self, source: &'a str) {
        if self.packed.is_some()
            || u32::try_from(source.len()).is_err()
            || !self
                .document
                .blocks
                .iter()
                .any(|b| matches!(b, Block::Paragraph(_) | Block::Section(_)))
        {
            return;
        }
        let mut packed = Packed {
            source,
            lines: Lines::new(source),
            ..Packed::default()
        };
        let mut counts = Counts::default();
        if counts.blocks(&self.document.blocks, &packed).is_none() || !counts.saves_space(&packed) {
            return;
        }
        packed.blocks.reserve_exact(counts.blocks as usize);
        packed.inlines.reserve_exact(counts.inlines as usize);
        packed.sections.reserve_exact(counts.sections);
        packed.other_blocks.reserve_exact(counts.other_blocks);
        packed.rich_inlines.reserve_exact(counts.rich_inlines);
        packed.other_inlines.reserve_exact(counts.other_inlines);
        packed.nested.reserve_exact(counts.nested);
        packed.root = packed.push_blocks(mem::take(&mut self.document.blocks));
        self.install(packed);
    }

    fn install(&mut self, mut packed: Packed<'a>) {
        // Source mapping and inline substitutions can edit each copy independently.
        // Share only the finished, identical body of a defining occurrence.
        let definitions = &self.document.footnotes;
        if !definitions.is_empty() {
            for node in &mut packed.rich_inlines {
                if let RichInline::Footnote(note) = node
                    && let Some(body) = &mut note.content
                    && let Ok(i) = definitions.binary_search_by_key(&note.number, |d| d.number)
                    && let Some(definition) = definitions.get(i)
                    && definition.id == note.id
                    && definition.location == note.location
                    && *body == definition.content
                {
                    body.clone_from(&definition.content);
                }
            }
        }
        let toc = &mut self.document.toc_entries;
        packed.headings.reserve(
            toc.len()
                .saturating_sub(packed.headings.len())
                .min(self.document.references.len()),
        );
        if !self.document.references.is_empty() {
            for (index, entry) in toc.iter().enumerate() {
                if let Some(target) = self.document.references.get(entry.id.as_ref())
                    && Heading::matches(entry, target)
                    && let Some((id, target)) =
                        self.document.references.remove_entry(entry.id.as_ref())
                {
                    packed.headings.insert(
                        id,
                        Heading {
                            index,
                            origin: target.origin,
                            section: target.section,
                        },
                    );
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
        for (row, section) in packed.sections.iter_mut().enumerate() {
            if let Some(id) = section.id.as_deref()
                && let Some(heading) = packed.headings.get(id)
                && let Some(entry) = toc.get(heading.index)
                && entry.records_heading(section.occurrence.as_ref(), &section.heading_location)
            {
                section.title.share_content(&entry.title);
                if let Some(slot) = order.get_mut(heading.index)
                    && entry.occurrence == section.occurrence
                    && entry.location == section.heading_location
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
            packed.toc_order = order.into_boxed_slice();
            *toc = Vec::new();
        } else {
            toc.shrink_to_fit();
        }
        packed.headings.shrink_to_fit();
        self.document.references.shrink_to_fit();
        self.packed = Some(Box::new(packed));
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
    // Ignore spare capacity and possible catalog savings. Tables can cost
    // more than they save on a small document or one dominated by rich blocks.
    fn saves_space(&self, packed: &Packed<'_>) -> bool {
        let saved = (self.blocks as usize - self.other_blocks) * size_of::<Block<'_>>()
            + (self.inlines as usize - self.other_inlines) * size_of::<InlineNode<'_>>();
        let cost = size_of::<Packed<'_>>()
            + packed.lines.starts.len() * size_of::<u32>()
            + self.blocks as usize * size_of::<BlockRow>()
            + self.inlines as usize * size_of::<InlineRow>()
            + self.nested * size_of::<(Span, Rows)>()
            + self.rich_inlines * size_of::<RichInline<'_>>();
        saved > cost
    }

    fn blocks(&mut self, blocks: &[Block<'_>], packed: &Packed<'_>) -> Option<()> {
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

    fn inlines(&mut self, nodes: &[InlineNode<'_>], packed: &Packed<'_>) -> Option<()> {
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
    starts: Vec<u32>,
    dense: Option<std::sync::Arc<crate::grammar::DenseLines>>,
    origins: crate::grammar::Origins,
}

impl<'a> Lines<'a> {
    fn new(source: &'a str) -> Self {
        let mut starts = vec![0];
        starts.extend(source.match_indices('\n').map(|(i, _)| index(i + 1)));
        starts.shrink_to_fit();
        Self {
            starts,
            columns: Columns::new(source),
            ..Self::default()
        }
    }

    fn direct(map: &crate::grammar::LineMap, ranges: &[crate::model::SourceRange]) -> Self {
        Self {
            starts: Vec::new(),
            columns: None,
            dense: map.dense.clone(),
            origins: crate::grammar::Origins::new(ranges, map),
        }
    }

    pub(crate) fn absolute(&self, offset: u32) -> usize {
        let offset = offset as usize;
        self.origins.absolute(offset)
    }

    pub(crate) fn original_position(
        &self,
        offset: u32,
    ) -> (u32, u32, Option<&std::sync::Arc<Vec<String>>>) {
        let (line, column) = self.position(offset);
        self.origins.position(offset as usize, line, column)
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
    Delimited {
        block: u32,
        body: Rows,
    },
    Table {
        block: u32,
        cells: Rows,
        width: u32,
    },
    Other(u32),
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum InlineRow {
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
    Rich(u32),
    Other(u32),
}

pub(crate) type Headings<'a> = HashMap<Cow<'a, str>, Heading<'a>>;

/// A registered heading can share its title, ID, occurrence and location
/// with its TOC entry. The reference number can differ from the TOC number.
#[derive(Debug)]
pub(crate) struct Heading<'a> {
    pub(crate) index: usize,
    pub(crate) origin: DefinitionOrigin<'a>,
    pub(crate) section: Option<SectionReference>,
}

impl<'a> Heading<'a> {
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

    pub(crate) fn expand(&self, entry: &TocEntry<'a>) -> ReferenceTarget<'a> {
        let mut target = ReferenceTarget::new(entry.id.clone(), entry.location.clone());
        target.title = entry.title.as_content().cloned();
        target.occurrence.clone_from(&entry.occurrence);
        target.origin = self.origin;
        target.section.clone_from(&self.section);
        target
    }
}

#[derive(Debug)]
pub(crate) struct Item {
    pub(crate) span: Span,
    pub(crate) marker_len: u16,
    pub(crate) attached: Rows,
    pub(crate) level: u8,
    pub(crate) checked: Option<crate::ListItemCheckedStatus>,
    pub(crate) principal: Rows,
}

#[derive(Default)]
pub(crate) struct Packed<'a> {
    source: &'a str,
    pub(crate) toc_order: Box<[u32]>,
    pub(crate) headings: Headings<'a>,
    pub(crate) lines: Lines<'a>,
    pub(crate) root: Rows,
    blocks: Vec<BlockRow>,
    tokens: Vec<Token>,
    lengths: Vec<u8>,
    items: Vec<Item>,
    inlines: Vec<InlineRow>,
    nested: Vec<(Span, Rows)>,
    pub(crate) sections: Vec<crate::model::section::SectionRecord<'a>>,
    pub(crate) other_blocks: Vec<Block<'a>>,
    rich_inlines: Vec<RichInline<'a>>,
    other_inlines: Vec<InlineNode<'a>>,
}

// Debugging one handle should not print every other node and its source.
impl fmt::Debug for Packed<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Packed")
            .field("blocks", &self.blocks.len())
            .field("inlines", &self.inlines.len())
            .finish_non_exhaustive()
    }
}

impl<'a> Packed<'a> {
    #[expect(
        clippy::indexing_slicing,
        reason = "item ranges are assigned at insertion"
    )]
    pub(crate) fn items(&self, rows: Rows) -> &[Item] {
        &self.items[rows.range()]
    }

    #[expect(
        clippy::indexing_slicing,
        reason = "each item records its own range at insertion"
    )]
    pub(crate) fn attachments(&self, rows: Rows) -> &[Block<'a>] {
        &self.other_blocks[rows.range()]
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
    pub(crate) fn section(&self, id: u32) -> &crate::model::section::SectionRecord<'a> {
        &self.sections[id as usize]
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
    pub(crate) fn nested(&self, id: u32) -> (Span, Rows) {
        self.nested[id as usize]
    }

    // A compact table cell and a nested formatting span both describe
    // a source range and its inline children.
    #[expect(
        clippy::indexing_slicing,
        reason = "cell ranges are reserved as a unit"
    )]
    pub(crate) fn cells(&self, rows: Rows) -> &[(Span, Rows)] {
        &self.nested[rows.range()]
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

    fn keep_inline(&mut self, node: InlineNode<'a>) -> InlineRow {
        match RichInline::pack(node) {
            Ok(rich) => {
                let id = index(self.rich_inlines.len());
                self.rich_inlines.push(rich);
                InlineRow::Rich(id)
            }
            Err(other) => {
                let id = index(self.other_inlines.len());
                self.other_inlines.push(other);
                InlineRow::Other(id)
            }
        }
    }

    fn span(&self, location: &Location) -> Option<Span> {
        let start = u32::try_from(location.absolute_start).ok()?;
        let end = u32::try_from(location.absolute_end).ok()?;
        (start <= end
            && (end as usize) < self.source.len()
            && self.lines.origins.covers(start as usize, end as usize)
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
    fn push_blocks(&mut self, blocks: Vec<Block<'a>>) -> Rows {
        let rows = Rows::reserve(&mut self.blocks, blocks.len(), BlockRow::Other(0));
        for (i, block) in rows.range().zip(blocks) {
            let span = if let Block::Paragraph(p) = &block {
                self.paragraph_span(p)
            } else {
                None
            };
            self.blocks[i] = match (block, span) {
                (Block::Section(mut section), _) if section.metadata.caption.is_none() => {
                    let children = self.push_blocks(mem::take(&mut section.content));
                    let id = index(self.sections.len());
                    self.sections.push(section.record);
                    BlockRow::Section {
                        section: id,
                        children,
                    }
                }
                (Block::Paragraph(p), Some(span)) => BlockRow::Paragraph {
                    pending: false,
                    span,
                    body: self.push_inlines(p.content.into_inlines()),
                },
                (other, _) => {
                    let id = index(self.other_blocks.len());
                    self.other_blocks.push(other);
                    BlockRow::Other(id)
                }
            };
        }
        rows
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
