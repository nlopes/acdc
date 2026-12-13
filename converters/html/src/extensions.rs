//! Host services for explicitly selected native block renderers.

use std::{
    io::Write,
    rc::Rc,
    time::{Duration, Instant},
};

use acdc_converters_core::{
    Diagnostics, Options, TraversalContext,
    render::{DispatchHost, HtmlRenderHost, RenderContext, RenderError, sealed},
};
use acdc_parser::{
    CaptionKind,
    ast::{BlockKind, BlockRef},
    extensions::BlockContext,
};

use crate::{
    Error, HtmlVariant, HtmlVisitor,
    admonition::render_admonition_body,
    delimited::{write_block_div_open, write_semantic_tag_open},
};

/// Identifies a host failure propagated through a renderer's error channel.
#[derive(Debug, thiserror::Error)]
#[error(transparent)]
struct HostError(Error);

impl From<RenderError> for Error {
    fn from(error: RenderError) -> Self {
        match error.downcast::<HostError>() {
            Ok(host) => host.0,
            Err(processor) => Self::Extension(processor),
        }
    }
}

impl<'doc, W: Write> HtmlVisitor<'doc, '_, W> {
    /// Offer a block to the selected renderers. Without renderers this is one
    /// `Option` check; blocks no renderer declared skip the host and dispatch.
    /// Dispatch is re-entrant: children rendered by a renderer or by the
    /// built-in fallback come back here and start again at the head of the chain.
    pub(super) fn render_extension(
        &mut self,
        traversal: &mut TraversalContext<'doc>,
        block: BlockRef<'doc>,
    ) -> Result<bool, Error> {
        let session = match &self.converter.render_session {
            Some(session) if session.wants(block) => Rc::clone(session),
            Some(_) | None => return Ok(false),
        };
        let mut dispatch = |visitor: &mut Self| {
            let mut host = Host {
                visitor,
                traversal,
                block,
                visited_body: false,
                delegated: None,
            };
            session.render(block, &mut host)
        };
        // As for the built-in heading, a section's style and title are current
        // while renderers write it, so index terms in its title belong to it.
        if let BlockKind::Section(section) = block.kind() {
            self.with_section_state(section, dispatch)?;
        } else {
            dispatch(self)?;
        }
        Ok(true)
    }

    /// Render a container's children with the state its built-in rendering
    /// sets. Dispatch already made a section's state current.
    fn render_child_blocks(
        &mut self,
        traversal: &mut TraversalContext<'doc>,
        block: BlockRef<'doc>,
    ) -> Result<(), Error> {
        match block.kind() {
            BlockKind::Section(section) => self.render_section_body(traversal, section)?,
            BlockKind::Admonition(admonition) => {
                let semantic = self.converter.variant == HtmlVariant::Semantic;
                render_admonition_body(traversal, self, admonition, semantic)?;
            }
            BlockKind::DelimitedExample(data) => self.with_delimited_state(block, |visitor| {
                traversal.visit_blocks(visitor, data.blocks())
            })?,
            BlockKind::DelimitedOpen(data) => self.with_delimited_state(block, |visitor| {
                traversal.visit_blocks(visitor, data.blocks())
            })?,
            BlockKind::DelimitedSidebar(data) => self.with_delimited_state(block, |visitor| {
                traversal.visit_blocks(visitor, data.blocks())
            })?,
            BlockKind::DelimitedQuote(data) => self.with_delimited_state(block, |visitor| {
                traversal.visit_blocks(visitor, data.blocks())
            })?,
            BlockKind::Extension(_)
            | BlockKind::TableOfContents(_)
            | BlockKind::DiscreteHeading(_)
            | BlockKind::DocumentAttribute(_)
            | BlockKind::ThematicBreak(_)
            | BlockKind::PageBreak(_)
            | BlockKind::UnorderedList(_)
            | BlockKind::OrderedList(_)
            | BlockKind::CalloutList(_)
            | BlockKind::DescriptionList(_)
            | BlockKind::Paragraph(_)
            | BlockKind::Image(_)
            | BlockKind::Audio(_)
            | BlockKind::Video(_)
            | BlockKind::Comment(_)
            | BlockKind::DelimitedComment(_)
            | BlockKind::DelimitedListing(_)
            | BlockKind::DelimitedLiteral(_)
            | BlockKind::DelimitedTable(_)
            | BlockKind::DelimitedPassthrough(_)
            | BlockKind::DelimitedVerse(_)
            | BlockKind::DelimitedStem(_)
            | _ => {
                // A `[quote]` paragraph is a quote, but still has only inline content.
                let blocks = if let BlockKind::Paragraph(_) = block.kind() {
                    "paragraphs, whatever their style,".to_owned()
                } else {
                    format!("{:?} blocks", BlockContext::of(block))
                };
                return Err(Error::Extension(format!(
                    "{blocks} have no child blocks to render; delegate with `Next::render` instead"
                )
                .into()));
            }
        }
        Ok(())
    }
}

struct Host<'host, 'doc, 'diagnostics, W: Write> {
    visitor: &'host mut HtmlVisitor<'doc, 'diagnostics, W>,
    traversal: &'host mut TraversalContext<'doc>,
    block: BlockRef<'doc>,
    visited_body: bool,
    delegated: Option<Duration>,
}

impl<W: Write> DispatchHost for Host<'_, '_, '_, W> {
    fn delegated_time(&mut self) -> &mut Option<Duration> {
        &mut self.delegated
    }

    fn render_builtin(&mut self) -> Result<(), RenderError> {
        self.visited_body = true;
        Ok(self
            .visitor
            .render_builtin_block(self.traversal, self.block)
            .map_err(HostError)?)
    }

    fn finish_block(&mut self) {
        if !self.visited_body {
            self.visitor.replaced_blocks = true;
            self.traversal.apply_block_entries(self.block);
            self.visited_body = true;
        }
    }
}

impl<W: Write> sealed::Sealed for Host<'_, '_, '_, W> {}

impl<W: Write> RenderContext for Host<'_, '_, '_, W> {
    fn variant(&self) -> &str {
        self.visitor.converter.variant.as_str()
    }
    fn document_attributes(&self) -> &TraversalContext<'_> {
        self.traversal
    }
    fn options(&self) -> &Options {
        &self.visitor.converter.options
    }

    fn diagnostics(&mut self) -> Diagnostics<'_> {
        self.visitor.diagnostics.reborrow()
    }
}

impl<W: Write> HtmlRenderHost for Host<'_, '_, '_, W> {
    fn open_block(
        &mut self,
        block: BlockRef<'_>,
        element: &str,
        classes: &str,
    ) -> Result<(), RenderError> {
        if self.visitor.converter.variant == HtmlVariant::Semantic || element != "div" {
            write_semantic_tag_open(
                &mut self.visitor.writer,
                element,
                Some(block.metadata().attributes()),
                classes,
            )
            .map_err(HostError)?;
        } else {
            write_block_div_open(
                &mut self.visitor.writer,
                Some(block.metadata().attributes()),
                classes,
            )
            .map_err(HostError)?;
        }
        Ok(())
    }

    fn title(
        &mut self,
        block: BlockRef<'_>,
        prefix: &str,
        suffix: &str,
    ) -> Result<(), RenderError> {
        self.visitor
            .render_captioned_title_with_wrapper(
                self.traversal,
                block.metadata().title(),
                Some(block.metadata().attributes()),
                CaptionKind::for_block(block),
                prefix,
                suffix,
            )
            .map_err(HostError)?;
        Ok(())
    }

    fn render_children(&mut self) -> Result<(), RenderError> {
        self.visitor.replaced_blocks = true;
        let start = self.delegated.map(|_| Instant::now());
        let result = self.visitor.render_child_blocks(self.traversal, self.block);
        if let (Some(start), Some(elapsed)) = (start, &mut self.delegated) {
            *elapsed += start.elapsed();
        }
        result.map_err(HostError)?;
        self.visited_body = true;
        Ok(())
    }

    fn output(&mut self) -> (&mut dyn Write, Diagnostics<'_>, &TraversalContext<'_>) {
        (
            &mut self.visitor.writer,
            self.visitor.diagnostics.reborrow(),
            self.traversal,
        )
    }
}
