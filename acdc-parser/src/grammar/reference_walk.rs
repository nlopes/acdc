use crate::{
    Anchor, Block, BlockMetadata, Caption, ColumnStyle, Content, CrossReference, DiscreteHeading,
    ElementId, Header, InlineMetadata, InlineNode, Location, Plain, Section, TitleSlot,
};

use super::marked_text::MarkedText;

pub(crate) trait ReferenceVisitor<'a> {
    type Error;

    fn header(&mut self, _header: &Header<'a>) -> Result<(), Self::Error> {
        Ok(())
    }

    fn section(
        &mut self,
        _section: &mut Section<'a>,
        _record_toc: bool,
    ) -> Result<(), Self::Error> {
        Ok(())
    }

    /// Visit a discrete heading.
    ///
    /// By default, an explicit ID is visited as the heading's block anchor.
    fn discrete_heading(&mut self, heading: &mut DiscreteHeading<'a>) -> Result<(), Self::Error> {
        discrete_heading_anchor(self, heading).map(drop)
    }

    fn anchor(
        &mut self,
        _anchor: &Anchor<'a>,
        _label: Option<&Content<'a>>,
        _metadata: Option<&BlockMetadata<'a>>,
        _title: Option<TitleSlot<'a>>,
        _caption: Option<Caption<'a>>,
    ) -> Result<(), Self::Error> {
        Ok(())
    }

    fn untitled(&mut self, _id: &ElementId<'a>, _location: &Location) -> Result<(), Self::Error> {
        Ok(())
    }

    fn cross_reference(&mut self, _reference: &CrossReference<'a>) -> Result<(), Self::Error> {
        Ok(())
    }
}

/// Inline anchors in headings provide URL fragments only. Leave the default
/// no-op anchor visitor in place even inside formatting, while forwarding
/// cross-references and IDs on inline elements.
struct HeadingInlines<'v, V>(&'v mut V);

impl<'a, V: ReferenceVisitor<'a>> ReferenceVisitor<'a> for HeadingInlines<'_, V> {
    type Error = V::Error;

    fn untitled(&mut self, id: &ElementId<'a>, location: &Location) -> Result<(), Self::Error> {
        self.0.untitled(id, location)
    }

    fn cross_reference(&mut self, reference: &CrossReference<'a>) -> Result<(), Self::Error> {
        self.0.cross_reference(reference)
    }
}

pub(crate) fn metadata_xreflabel<'a, 'b>(
    metadata: &'b BlockMetadata<'a>,
) -> Option<&'b Content<'a>> {
    metadata.reftext.as_ref().or_else(|| {
        metadata
            .anchors
            .last()
            .and_then(|anchor| anchor.xreflabel.as_ref())
    })
}

/// Visit a discrete heading's explicit ID as its block anchor.
///
/// Returns whether the heading has an explicit ID.
pub(crate) fn discrete_heading_anchor<'a, V: ReferenceVisitor<'a> + ?Sized>(
    visitor: &mut V,
    heading: &DiscreteHeading<'a>,
) -> Result<bool, V::Error> {
    let Some(anchor) = heading.metadata.heading_anchor() else {
        return Ok(false);
    };
    visitor.anchor(
        anchor,
        metadata_xreflabel(&heading.metadata).or(anchor.xreflabel.as_ref()),
        Some(&heading.metadata),
        heading.title.is_present().then(|| heading.title.clone()),
        heading.metadata.caption.clone(),
    )?;
    Ok(true)
}

pub(crate) fn header_title<'a>(header: &Header<'a>) -> TitleSlot<'a> {
    let mut inlines = header.title.clone().into_inlines();
    if let Some(subtitle) = &header.subtitle {
        inlines.push(InlineNode::Plain(Plain::new(": ", header.location.clone())));
        inlines.extend(subtitle.clone().into_inlines());
    }
    TitleSlot::new(inlines)
}

pub(crate) fn header<'a, V: ReferenceVisitor<'a>>(
    visitor: &mut V,
    header: &Header<'a>,
) -> Result<(), V::Error> {
    visitor.header(header)?;
    inlines(&mut HeadingInlines(visitor), header.title.as_inlines())?;
    if let Some(subtitle) = &header.subtitle {
        inlines(&mut HeadingInlines(visitor), subtitle.inlines())?;
    }
    metadata(visitor, &header.metadata)
}

pub(crate) fn metadata<'a, V: ReferenceVisitor<'a>>(
    visitor: &mut V,
    metadata: &BlockMetadata<'a>,
) -> Result<(), V::Error> {
    if let Some(label) = metadata_xreflabel(metadata) {
        inlines(visitor, label.inlines())?;
    }
    if let Some(attribution) = &metadata.attribution {
        inlines(visitor, attribution.inlines())?;
    }
    if let Some(citetitle) = &metadata.citetitle {
        inlines(visitor, citetitle.inlines())?;
    }
    Ok(())
}

pub(crate) fn blocks<'a, V: ReferenceVisitor<'a>>(
    visitor: &mut V,
    blocks: &mut [Block<'a>],
    record_toc: bool,
) -> Result<(), V::Error> {
    for block in blocks {
        if let Block::Section(section) = block {
            visitor.section(section, record_toc)?;
        } else if let Block::DiscreteHeading(heading) = block {
            visitor.discrete_heading(heading)?;
        } else if let Some(anchor) = block.anchor() {
            let metadata = block.metadata();
            let label = metadata
                .and_then(metadata_xreflabel)
                .or(anchor.xreflabel.as_ref());
            visitor.anchor(
                anchor,
                label,
                metadata,
                block.title().cloned(),
                metadata.and_then(|metadata| metadata.caption.clone()),
            )?;
        }
        if let Some(title) = block.title() {
            if matches!(block, Block::Section(_) | Block::DiscreteHeading(_)) {
                inlines(&mut HeadingInlines(visitor), title.as_inlines())?;
            } else {
                inlines(visitor, title.as_inlines())?;
            }
        }
        if let Some(value) = block.metadata() {
            metadata(visitor, value)?;
        }
        match block {
            Block::Section(section) => self::blocks(visitor, &mut section.content, record_toc)?,
            Block::Paragraph(paragraph) => inlines(visitor, paragraph.content.inlines())?,
            Block::Admonition(admonition) => {
                self::blocks(visitor, &mut admonition.blocks, record_toc)?;
            }
            Block::UnorderedList(list) => {
                for item in &mut list.items {
                    inlines(visitor, item.principal.inlines())?;
                    self::blocks(visitor, &mut item.blocks, record_toc)?;
                }
            }
            Block::OrderedList(list) => {
                for item in &mut list.items {
                    inlines(visitor, item.principal.inlines())?;
                    self::blocks(visitor, &mut item.blocks, record_toc)?;
                }
            }
            Block::CalloutList(list) => {
                for item in &mut list.items {
                    inlines(visitor, item.principal.inlines())?;
                    self::blocks(visitor, &mut item.blocks, record_toc)?;
                }
            }
            Block::DescriptionList(list) => {
                for item in &mut list.items {
                    for term in &item.terms {
                        for anchor in &term.anchors {
                            visitor.anchor(anchor, anchor.xreflabel.as_ref(), None, None, None)?;
                        }
                        inlines(visitor, term.content.inlines())?;
                    }
                    if let Some(definition) = &mut item.definition {
                        if let Some(principal) = &definition.principal {
                            inlines(visitor, principal.inlines())?;
                        }
                        self::blocks(visitor, &mut definition.blocks, record_toc)?;
                    }
                }
            }
            crate::model::compound_block!(block) => {
                self::blocks(visitor, &mut block.body, record_toc)?;
            }
            crate::model::inline_body_block!(block) => {
                inlines(visitor, block.body.inlines())?;
            }
            Block::DelimitedTable(crate::Table(block)) => {
                table(visitor, &mut block.body, record_toc)?;
            }
            Block::DelimitedStem(_)
            | Block::DiscreteHeading(_)
            | Block::PageBreak(_)
            | Block::Image(_)
            | Block::Audio(_)
            | Block::Video(_)
            | Block::TableOfContents(_)
            | Block::DocumentAttribute(_)
            | Block::Extension(_)
            | Block::Comment(_) => {}
            Block::ThematicBreak(rule) => {
                if let Some(label) = rule
                    .primary_anchor()
                    .and_then(|anchor| anchor.xreflabel.as_ref())
                {
                    inlines(visitor, label.inlines())?;
                }
            }
        }
    }
    Ok(())
}

fn table<'a, V: ReferenceVisitor<'a>>(
    visitor: &mut V,
    table: &mut crate::model::TableContent<'a>,
    record_toc: bool,
) -> Result<(), V::Error> {
    for row in table
        .header
        .iter_mut()
        .chain(table.rows.iter_mut())
        .chain(table.footer.iter_mut())
    {
        for column in &mut row.columns {
            blocks(
                visitor,
                column.content.explicit_blocks_mut(),
                record_toc && column.style != Some(ColumnStyle::AsciiDoc),
            )?;
        }
    }
    Ok(())
}

fn formatted<'a, V, T>(visitor: &mut V, text: &T) -> Result<(), V::Error>
where
    V: ReferenceVisitor<'a>,
    T: MarkedText<'a>,
{
    if let Some(id) = text.id() {
        visitor.untitled(id, text.location())?;
    }
    inlines(visitor, text.content())
}

fn link<'a, V: ReferenceVisitor<'a>>(
    visitor: &mut V,
    metadata: &InlineMetadata<'a>,
    location: &Location,
    text: &[InlineNode<'a>],
) -> Result<(), V::Error> {
    if let Some(id) = &metadata.id {
        visitor.untitled(id, location)?;
    }
    inlines(visitor, text)
}

pub(crate) fn inlines<'a, V: ReferenceVisitor<'a>>(
    visitor: &mut V,
    content: &[InlineNode<'a>],
) -> Result<(), V::Error> {
    for inline in content {
        match inline {
            InlineNode::Anchor(anchor) => {
                visitor.anchor(anchor, anchor.xreflabel.as_ref(), None, None, None)?;
                if let Some(label) = anchor.bibliography_label() {
                    inlines(visitor, label.inlines())?;
                }
            }
            InlineNode::CrossReference(reference) => {
                visitor.cross_reference(reference)?;
                inlines(visitor, reference.text.inlines())?;
            }
            InlineNode::Footnote(note) => {
                if let Some(content) = &note.content {
                    inlines(visitor, content.inlines())?;
                }
            }
            InlineNode::IndexTerm(term) if term.is_visible() => {
                inlines(visitor, term.term())?;
            }
            InlineNode::Link(node) => {
                link(visitor, &node.metadata, &node.location, node.text.inlines())?;
            }
            InlineNode::UrlMacro(node) => {
                link(visitor, &node.metadata, &node.location, node.text.inlines())?;
            }
            InlineNode::Mailto(node) => {
                link(visitor, &node.metadata, &node.location, node.text.inlines())?;
            }
            InlineNode::Formatted(node) => formatted(visitor, node)?,
            InlineNode::Raw(node) => {
                if let Some(id) = node
                    .metadata
                    .as_ref()
                    .and_then(|metadata| metadata.id.as_ref())
                {
                    visitor.untitled(id, &node.location)?;
                }
            }
            InlineNode::Extension(_)
            | InlineNode::Plain(_)
            | InlineNode::Verbatim(_)
            | InlineNode::StandaloneCurvedApostrophe(_)
            | InlineNode::Symbol(_)
            | InlineNode::CharacterReference(_)
            | InlineNode::LineBreak(_)
            | InlineNode::Autolink(_)
            | InlineNode::Button(_)
            | InlineNode::Icon(_)
            | InlineNode::Image(_)
            | InlineNode::IndexTerm(_)
            | InlineNode::KeyboardShortcut(_)
            | InlineNode::MenuPath(_)
            | InlineNode::Passthrough(_)
            | InlineNode::Stem(_)
            | InlineNode::Callout(_) => {}
        }
    }
    Ok(())
}
