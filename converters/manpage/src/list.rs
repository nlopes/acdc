//! List rendering for manpages.
//!
//! Handles unordered, ordered, description, and callout lists using
//! `.IP`, `.TP`, `.RS`, and `.RE` macros.

use std::io::Write;

use acdc_converters_core::{TraversalContext, list::OrderedListNumbering};
use acdc_parser::{
    ListItemCheckedStatus,
    ast::{
        AttributeValueRef, BlockRef, CalloutListRef, ContentRef, DescriptionListDefinitionRef,
        DescriptionListItemRef, DescriptionListRef, InlineKind, InlineRef, ListItemRef,
        OrderedListRef, UnorderedListRef,
    },
};

use crate::{Error, ManpageVisitor};

/// The default indent, in ens, of ordered list item text.
const ORDERED_ITEM_INDENT: usize = 4;

/// The column where a list item's text starts. The item's attached blocks,
/// including nested lists, start there too, as in Asciidoctor.
#[derive(Clone, Copy)]
enum TextColumn {
    /// This many ens right of where the item starts, such as the indent of the
    /// item's `.IP`.
    Indent(usize),
    /// The indent of the `.TP` that started the item.
    Tagged,
}

fn style_suppresses_marker(style: Option<&str>) -> bool {
    matches!(style, Some("none" | "no-bullet" | "unstyled"))
}

impl<'a, W: Write> ManpageVisitor<'a, '_, W> {
    fn with_list_scope(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        title: Option<ContentRef<'_>>,
        render_items: impl FnOnce(&mut Self, &mut TraversalContext<'a>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        if title.is_some() {
            self.write_sp()?;
            self.render_font("\\fB", false, |visitor| {
                visitor.render_title_inlines(traversal, title)
            })?;
            writeln!(self.writer_mut())?;
        }

        // A nested list starts at the margin set for its parent item's
        // attached blocks, which is already the parent's text column.
        writeln!(self.writer_mut(), ".RS 0")?;
        let result = render_items(self, traversal);
        writeln!(self.writer_mut(), ".RE")?;

        result
    }

    /// Render a list item's attached blocks at the item's text column.
    fn render_attached_blocks(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        blocks: impl Iterator<Item = BlockRef<'a>>,
        column: TextColumn,
    ) -> Result<(), Error> {
        let mut blocks = blocks.peekable();
        if blocks.peek().is_none() {
            return Ok(());
        }
        match column {
            TextColumn::Indent(indent) => writeln!(self.writer_mut(), ".RS {indent}")?,
            // Without a width, `.RS` uses the indent of the preceding `.TP`.
            TextColumn::Tagged => writeln!(self.writer_mut(), ".RS")?,
        }
        for block in blocks {
            traversal.visit_block(self, block)?;
        }
        writeln!(self.writer_mut(), ".RE")?;
        Ok(())
    }

    /// Visit an unordered (bulleted) list.
    pub(crate) fn render_unordered_list(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        list: UnorderedListRef<'a>,
    ) -> Result<(), Error> {
        if list.metadata().style() == Some("bibliography") {
            return self.render_bibliography_list(traversal, list);
        }

        let suppress_marker = style_suppresses_marker(list.metadata().style());
        self.with_list_scope(traversal, list.metadata().title(), |visitor, traversal| {
            for item in list.items() {
                let w = visitor.writer_mut();
                if suppress_marker {
                    writeln!(w, ".IP \"\" 2")?;
                } else {
                    writeln!(w, ".IP \\(bu 2")?;
                }

                // Render checklist marker if applicable
                if let Some(checked) = item.checked() {
                    let w = visitor.writer_mut();
                    match checked {
                        ListItemCheckedStatus::Checked => write!(w, "\\(bu ")?,
                        ListItemCheckedStatus::Unchecked => write!(w, "  ")?,
                        _ => {}
                    }
                }

                // Visit principal text (inline content after marker)
                if !item.principal().is_empty() {
                    visitor.write_content(traversal, item.principal())?;
                    let w = visitor.writer_mut();
                    writeln!(w)?;
                }

                visitor.render_attached_blocks(traversal, item.blocks(), TextColumn::Indent(2))?;
            }

            Ok(())
        })
    }

    /// Visit an ordered (numbered) list.
    ///
    /// The item indent fits the widest marker, so a marker such as `viii.`
    /// stays on the same line as its text.
    pub(crate) fn render_ordered_list(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        list: OrderedListRef<'a>,
    ) -> Result<(), Error> {
        let suppress_marker = style_suppresses_marker(list.metadata().style())
            || list.metadata().style() == Some("unnumbered");
        let numbering = OrderedListNumbering::resolve(list.metadata().style(), list.marker());
        let reversed = list
            .metadata()
            .options()
            .iter()
            .any(|option| option == "reversed");
        let item_count = list.items().count();
        let start = list
            .metadata()
            .attributes()
            .get("start")
            .and_then(AttributeValueRef::as_str)
            .and_then(|start| start.parse::<usize>().ok())
            .filter(|start| *start > 0)
            .unwrap_or(if reversed { item_count } else { 1 });
        let markers: Vec<String> = if suppress_marker {
            Vec::new()
        } else {
            (0..item_count)
                .map(|i| {
                    let number = if reversed {
                        start.saturating_sub(i)
                    } else {
                        start.saturating_add(i)
                    };
                    format!("{}.", numbering.format(number))
                })
                .collect()
        };
        // groff moves the text below the marker unless the marker is narrower
        // than the indent.
        let indent = markers
            .iter()
            .map(|marker| marker.chars().count() + 1)
            .fold(ORDERED_ITEM_INDENT, usize::max);
        self.with_list_scope(traversal, list.metadata().title(), |visitor, traversal| {
            for (i, item) in list.items().enumerate() {
                let w = visitor.writer_mut();
                match markers.get(i) {
                    Some(marker) => writeln!(w, ".IP {marker} {indent}")?,
                    None => writeln!(w, ".IP \"\" {indent}")?,
                }

                // Visit principal text
                if !item.principal().is_empty() {
                    visitor.write_content(traversal, item.principal())?;
                    let w = visitor.writer_mut();
                    writeln!(w)?;
                }

                visitor.render_attached_blocks(
                    traversal,
                    item.blocks(),
                    TextColumn::Indent(indent),
                )?;
            }

            Ok(())
        })
    }

    /// Visit a description list (term/definition pairs).
    pub(crate) fn render_description_list(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        list: DescriptionListRef<'a>,
    ) -> Result<(), Error> {
        self.with_list_scope(traversal, list.metadata().title(), |visitor, traversal| {
            for (index, item) in list.items().enumerate() {
                match list.metadata().style() {
                    Some("horizontal") => {
                        visitor.render_horizontal_description_item(traversal, item)?;
                    }
                    Some("qanda") => visitor.render_qanda_description_item(traversal, item)?,
                    Some("ordered") => visitor.render_tagged_description_item(
                        traversal,
                        item,
                        Some(&format!("{}. ", index + 1)),
                    )?,
                    Some("unordered") => {
                        visitor.render_tagged_description_item(traversal, item, Some("\\(bu "))?;
                    }
                    Some(_) | None => {
                        visitor.render_tagged_description_item(traversal, item, None)?;
                    }
                }
            }

            Ok(())
        })
    }

    fn render_bibliography_list(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        list: UnorderedListRef<'a>,
    ) -> Result<(), Error> {
        self.with_list_scope(traversal, list.metadata().title(), |visitor, traversal| {
            for item in list.items() {
                let mut content = item.principal().inlines();
                let Some(InlineKind::Anchor(anchor)) = content.next().map(InlineRef::kind) else {
                    visitor.render_unordered_item(traversal, item, false)?;
                    continue;
                };
                if !anchor.is_bibliography() {
                    visitor.render_unordered_item(traversal, item, false)?;
                    continue;
                }

                writeln!(visitor.writer_mut(), ".TP")?;
                visitor.render_font("\\fB", false, |visitor| {
                    if let Some(label) = anchor.bibliography_label() {
                        write!(visitor.writer_mut(), "[")?;
                        visitor.write_content(traversal, label)?;
                        write!(visitor.writer_mut(), "]")?;
                    } else {
                        write!(visitor.writer_mut(), "[{}]", anchor.id())?;
                    }
                    Ok(())
                })?;
                writeln!(visitor.writer_mut())?;
                visitor.render_list_item_content(
                    traversal,
                    content,
                    item.blocks(),
                    TextColumn::Tagged,
                )?;
            }
            Ok(())
        })
    }

    fn render_unordered_item(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        item: ListItemRef<'a>,
        suppress: bool,
    ) -> Result<(), Error> {
        if suppress {
            writeln!(self.writer_mut(), ".IP \"\" 2")?;
        } else {
            writeln!(self.writer_mut(), ".IP \\(bu 2")?;
        }
        self.render_list_item_content(
            traversal,
            item.principal().inlines(),
            item.blocks(),
            TextColumn::Indent(2),
        )
    }

    fn render_list_item_content(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        principal: impl DoubleEndedIterator<Item = InlineRef<'a>> + ExactSizeIterator + Clone,
        blocks: impl Iterator<Item = BlockRef<'a>>,
        column: TextColumn,
    ) -> Result<(), Error> {
        if principal.len() != 0 {
            self.write_inlines(traversal, principal)?;
            writeln!(self.writer_mut())?;
        }
        self.render_attached_blocks(traversal, blocks, column)
    }

    fn render_tagged_description_item(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        item: DescriptionListItemRef<'a>,
        marker: Option<&str>,
    ) -> Result<(), Error> {
        writeln!(self.writer_mut(), ".TP")?;
        self.render_font("\\fB", false, |visitor| {
            if let Some(marker) = marker {
                write!(visitor.writer_mut(), "{marker}")?;
            }
            visitor.write_description_terms(traversal, item)
        })?;
        writeln!(self.writer_mut())?;
        self.render_description_content(traversal, item, None)
    }

    fn render_horizontal_description_item(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        item: DescriptionListItemRef<'a>,
    ) -> Result<(), Error> {
        writeln!(self.writer_mut(), ".sp")?;
        self.render_font("\\fB", false, |visitor| {
            visitor.write_description_terms(traversal, item)
        })?;
        if let Some(principal) = item
            .definition()
            .and_then(DescriptionListDefinitionRef::principal)
        {
            write!(self.writer_mut(), " \\(en ")?;
            self.write_content(traversal, principal)?;
        }
        writeln!(self.writer_mut())?;
        if let Some(definition) = item.definition() {
            self.render_attached_blocks(traversal, definition.blocks(), TextColumn::Indent(4))?;
        }
        Ok(())
    }

    fn render_qanda_description_item(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        item: DescriptionListItemRef<'a>,
    ) -> Result<(), Error> {
        writeln!(self.writer_mut(), ".TP")?;
        self.render_font("\\fB", false, |visitor| {
            write!(visitor.writer_mut(), "Q: ")?;
            visitor.write_description_terms(traversal, item)
        })?;
        writeln!(self.writer_mut())?;
        self.render_description_content(traversal, item, Some("\\fBA:\\fP "))
    }

    fn render_description_content(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        item: DescriptionListItemRef<'a>,
        prefix: Option<&str>,
    ) -> Result<(), Error> {
        let Some(definition) = item.definition() else {
            return Ok(());
        };
        if definition.principal().is_some()
            || (definition.blocks().next().is_some() && prefix.is_some())
        {
            if let Some(prefix) = prefix {
                write!(self.writer_mut(), "{prefix}")?;
            }
            if let Some(principal) = definition.principal() {
                self.write_content(traversal, principal)?;
            }
            writeln!(self.writer_mut())?;
        }
        self.render_attached_blocks(traversal, definition.blocks(), TextColumn::Tagged)
    }

    fn write_description_terms(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        item: DescriptionListItemRef<'a>,
    ) -> Result<(), Error> {
        for (index, term) in item.terms().enumerate() {
            if index > 0 {
                write!(self.writer_mut(), "\n.br\n")?;
            }
            self.write_content(traversal, term.content())?;
        }
        Ok(())
    }

    /// Visit a callout list.
    pub(crate) fn render_callout_list(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        list: CalloutListRef<'a>,
    ) -> Result<(), Error> {
        self.with_list_scope(traversal, list.metadata().title(), |visitor, traversal| {
            for item in list.items() {
                let w = visitor.writer_mut();
                writeln!(w, ".IP \\fB({})\\fP 4", item.callout().number())?;

                // Visit principal text
                if !item.principal().is_empty() {
                    visitor.write_content(traversal, item.principal())?;
                    let w = visitor.writer_mut();
                    writeln!(w)?;
                }

                visitor.render_attached_blocks(traversal, item.blocks(), TextColumn::Indent(4))?;
            }

            Ok(())
        })
    }
}
