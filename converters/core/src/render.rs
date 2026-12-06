//! Native block rendering with fresh processors for each conversion.
//!
//! A [`BlockRenderer`] declares the block contexts it wants with
//! [`BlockRenderer::with_contexts`]. Without a declaration, it's offered
//! paragraphs and delimited listing and literal blocks. The backend offers each
//! wanted block to the selected renderers in order. The first that accepts
//! replaces the block, or wraps the output of the rest of the chain through
//! [`Next::render`].
//!
//! Dispatch is re-entrant. Blocks nested in a delegated or replaced block are
//! offered again from the head of the chain, so the same renderers see them,
//! as Asciidoctor's `node.content` converts children through the same converter.
//! Processors take `&self` and keep per-conversion state in `Cell` or
//! `RefCell`. Never hold a `RefCell` borrow across [`Next::render`] or
//! [`HtmlRenderHost::render_children`]: a nested block can call the same
//! processor again.

use std::{fmt, io::Write, sync::Arc};

use acdc_parser::{
    ast::{BlockKind, BlockRef},
    extensions::BlockContext,
};

use crate::{Diagnostics, Options, TraversalContext};

/// A native renderer or host-service failure, preserving its original source.
pub type RenderError = Box<dyn std::error::Error + Send + Sync>;

/// A backend-specific renderer factory. Constructing it executes no processor.
#[derive(Clone)]
pub struct BlockRenderer {
    pub(crate) backend: &'static str,
    html_script_hashes: &'static [&'static str],
    contexts: Option<Vec<BlockContext>>,
    factory: Arc<dyn Fn() -> Box<dyn BlockRenderProcessor> + Send + Sync>,
}

impl fmt::Debug for BlockRenderer {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("BlockRenderer")
            .field("backend", &self.backend)
            .field("contexts", &self.contexts)
            .finish_non_exhaustive()
    }
}

impl BlockRenderer {
    /// Register a factory for a backend family such as `html`.
    /// Processors may contain non-`Send` state; factories must be shareable.
    pub fn new<P: BlockRenderProcessor + 'static>(
        backend: &'static str,
        factory: impl Fn() -> P + Send + Sync + 'static,
    ) -> Self {
        Self {
            backend,
            html_script_hashes: &[],
            contexts: None,
            factory: Arc::new(move || Box::new(factory())),
        }
    }

    /// Declare trusted inline scripts for the HTML host's Content Security Policy.
    #[must_use]
    pub fn with_html_script_hashes(mut self, hashes: &'static [&'static str]) -> Self {
        self.html_script_hashes = hashes;
        self
    }

    /// Offer this renderer the blocks [`BlockContext::of`] classifies as one of
    /// `contexts`. Repeated calls add to the declaration.
    ///
    /// Without a declaration, a renderer is offered paragraphs of any style, and
    /// delimited listing and literal blocks. The first declaration replaces that
    /// default: declare [`BlockContext::Paragraph`], [`BlockContext::Listing`] and
    /// [`BlockContext::Literal`] too to keep them. Note that contexts follow block
    /// styles, so a `[quote]` paragraph is a [`BlockContext::Quote`]. Undeclared
    /// blocks never reach [`BlockRenderProcessor::accepts`].
    ///
    /// Attribute entries and comments produce no output and are never offered.
    /// Declaring them has no effect.
    ///
    /// ```
    /// use acdc_converters_core::render::{
    ///     BlockRenderProcessor, BlockRenderer, Next, RenderContext, RenderError,
    /// };
    /// use acdc_parser::{ast::{BlockKind, BlockRef}, extensions::BlockContext};
    ///
    /// struct Callout;
    /// impl BlockRenderProcessor for Callout {
    ///     fn accepts(&self, block: BlockRef<'_>, _: &mut dyn RenderContext) -> Result<bool, RenderError> {
    ///         // A `[sidebar]` paragraph has inline content, not child blocks.
    ///         Ok(!matches!(block.kind(), BlockKind::Paragraph(_)))
    ///     }
    ///     fn render(&self, block: BlockRef<'_>, mut next: Next<'_, '_>) -> Result<(), RenderError> {
    ///         let host = next.host();
    ///         host.open_block(block, "aside", "callout")?;
    ///         host.title(block, "<header>", "</header>\n")?;
    ///         host.render_children()?;
    ///         host.write(b"</aside>\n")
    ///     }
    /// }
    ///
    /// let renderer = BlockRenderer::new("html", || Callout)
    ///     .with_contexts([BlockContext::Admonition, BlockContext::Sidebar]);
    /// ```
    #[must_use]
    pub fn with_contexts(mut self, contexts: impl IntoIterator<Item = BlockContext>) -> Self {
        let declared = self.contexts.get_or_insert_with(Vec::new);
        for context in contexts {
            if !matches!(
                context,
                BlockContext::DocumentAttribute | BlockContext::Comment
            ) && !declared.contains(&context)
            {
                declared.push(context);
            }
        }
        self
    }

    pub(crate) fn html_script_hashes(&self) -> &'static [&'static str] {
        self.html_script_hashes
    }

    pub(crate) fn instantiate(&self) -> Registered {
        Registered {
            selection: Selection::declared(self.contexts.as_deref()),
            processor: (self.factory)(),
        }
    }
}

/// The blocks a renderer is offered.
#[derive(Clone, Debug, Default)]
struct Selection {
    /// Paragraphs of any style, and delimited listing and literal blocks, by kind.
    defaults: bool,
    contexts: Vec<BlockContext>,
}

impl Selection {
    fn declared(contexts: Option<&[BlockContext]>) -> Self {
        contexts.map_or(
            Self {
                defaults: true,
                contexts: Vec::new(),
            },
            |contexts| Self {
                defaults: false,
                contexts: contexts.to_vec(),
            },
        )
    }

    fn extend(&mut self, other: &Self) {
        self.defaults |= other.defaults;
        for context in &other.contexts {
            if !self.contexts.contains(context) {
                self.contexts.push(*context);
            }
        }
    }

    /// Default-only selections never classify the block.
    fn matches(&self, block: BlockRef<'_>) -> bool {
        (self.defaults
            && matches!(
                block.kind(),
                BlockKind::Paragraph(_)
                    | BlockKind::DelimitedListing(_)
                    | BlockKind::DelimitedLiteral(_)
            ))
            || (!self.contexts.is_empty() && self.contexts.contains(&BlockContext::of(block)))
    }
}

pub(crate) struct Registered {
    selection: Selection,
    processor: Box<dyn BlockRenderProcessor>,
}

/// A renderer for one conversion, offered the blocks its [`BlockRenderer`] declares.
///
/// Methods take `&self` because dispatch is re-entrant: blocks nested in a block
/// this processor renders, through [`Next::render`] or
/// [`HtmlRenderHost::render_children`], are offered to it again. Keep mutable
/// state in `Cell` or `RefCell`, and don't hold a borrow across those calls.
pub trait BlockRenderProcessor {
    /// Select this block before gaining access to output. A decline can warn.
    ///
    /// # Errors
    /// Stops conversion on a selection failure.
    fn accepts(
        &self,
        block: BlockRef<'_>,
        context: &mut dyn RenderContext,
    ) -> Result<bool, RenderError>;

    /// Replace the selected block, or decorate the remaining chain with [`Next::render`].
    ///
    /// # Errors
    /// An error stops the chain. Earlier writes and external effects are observable.
    fn render(&self, block: BlockRef<'_>, next: Next<'_, '_>) -> Result<(), RenderError>;
}

#[doc(hidden)]
pub mod sealed {
    /// Seals [`super::RenderContext`] and [`super::HtmlRenderHost`], so host
    /// services can be added as required methods without a breaking change.
    ///
    /// Only acdc backends implement it. It's hidden, outside the API and its
    /// semver guarantees, and can change in any release. Rust can't limit an
    /// implementation to named sibling crates, so this is a contract, not a
    /// compiler check.
    pub trait Sealed {}
}

/// Services available during selection. Output becomes available only on acceptance.
///
/// Only acdc backends implement this trait.
pub trait RenderContext: sealed::Sealed {
    /// Canonical variant of the active backend, such as `standard` or `semantic`.
    fn variant(&self) -> &str;
    /// Attributes at the current block, including nested scopes.
    fn document_attributes(&self) -> &TraversalContext<'_>;
    /// Validated converter options and safe mode.
    fn options(&self) -> &Options;
    /// Borrow this conversion’s diagnostic sink.
    fn diagnostics(&mut self) -> Diagnostics<'_>;
}

/// HTML-specific output services. The HTML host owns element wrappers, CSS
/// classes, title rendering, and escaping document metadata.
///
/// Only acdc backends implement this trait.
pub trait HtmlRenderHost: RenderContext {
    /// Open a backend element with the block's ID, roles, and default classes.
    /// Native renderers supply trusted target markup; the host escapes document metadata.
    ///
    /// # Errors
    /// Returns output or metadata errors.
    fn open_block(
        &mut self,
        block: BlockRef<'_>,
        element: &str,
        classes: &str,
    ) -> Result<(), RenderError>;
    /// Render the block's caption and title between target-specific wrappers.
    ///
    /// # Errors
    /// Returns title-rendering or output errors.
    fn title(&mut self, block: BlockRef<'_>, prefix: &str, suffix: &str)
    -> Result<(), RenderError>;
    /// Render the current block's child blocks as the built-in output does,
    /// offering each child to the renderers from the head of the chain. Use it to
    /// replace a container's own markup and keep its content.
    ///
    /// Sections, admonitions, and example, open, sidebar and quote blocks have
    /// child blocks. While a section is offered, its style and title are in
    /// effect, as for the built-in heading and body: index terms in a title
    /// written with [`Self::title`] belong to the section, and an index section
    /// adds its catalog after its children. An admonition whose body is one
    /// paragraph renders it inline, as the built-in output does, without
    /// offering it to renderers.
    ///
    /// # Errors
    /// Fails for a block without child blocks, such as a list or a styled
    /// paragraph. Returns renderer and output errors.
    fn render_children(&mut self) -> Result<(), RenderError>;
    /// Borrow output, structured diagnostics, and the current traversal together.
    fn output(&mut self) -> (&mut dyn Write, Diagnostics<'_>, &TraversalContext<'_>);
    /// Write trusted backend output.
    ///
    /// # Errors
    /// Returns output errors.
    fn write(&mut self, bytes: &[u8]) -> Result<(), RenderError> {
        let (writer, _, _) = self.output();
        Ok(writer.write_all(bytes)?)
    }
}

/// A one-shot continuation for an accepted block. Write a prefix through
/// [`Self::host`], delegate, then write a suffix through the returned host.
/// Dropping the continuation replaces the block. A delegated error propagates
/// without trying another handler or replaying any writes.
pub struct Next<'a, 'doc> {
    host: &'a mut dyn DispatchHost,
    remaining: &'a [Registered],
    block: BlockRef<'doc>,
}

impl<'a> Next<'a, '_> {
    /// Write output before delegating, or implement a complete replacement.
    pub fn host(&mut self) -> &mut dyn HtmlRenderHost {
        self.host.output_host()
    }

    /// Run the rest of the chain, falling back to the built-in output. Blocks
    /// nested in this one are offered to every renderer again.
    ///
    /// # Errors
    /// Returns the delegated processor or backend failure.
    pub fn render(self) -> Result<&'a mut dyn HtmlRenderHost, RenderError> {
        dispatch(self.remaining, self.block, self.host)?;
        Ok(self.host.output_host())
    }
}

trait DispatchHost {
    fn output_host(&mut self) -> &mut dyn HtmlRenderHost;
    fn base(&mut self) -> Result<(), RenderError>;
}

struct Host<'a, H, F> {
    host: &'a mut H,
    base: F,
}

impl<H: HtmlRenderHost, F: FnMut(&mut H) -> Result<(), RenderError>> DispatchHost
    for Host<'_, H, F>
{
    fn output_host(&mut self) -> &mut dyn HtmlRenderHost {
        self.host
    }
    fn base(&mut self) -> Result<(), RenderError> {
        (self.base)(self.host)
    }
}

fn dispatch(
    processors: &[Registered],
    block: BlockRef<'_>,
    host: &mut dyn DispatchHost,
) -> Result<(), RenderError> {
    let mut remaining = processors;
    while let Some((entry, rest)) = remaining.split_first() {
        remaining = rest;
        if entry.selection.matches(block) && entry.processor.accepts(block, host.output_host())? {
            return entry.processor.render(
                block,
                Next {
                    host,
                    remaining,
                    block,
                },
            );
        }
    }
    host.base()
}

/// Fresh handlers in package-selection and registration order. The first
/// accepting handler can replace the block or delegate to later handlers.
pub struct RenderSession {
    processors: Vec<Registered>,
    wanted: Selection,
}

impl fmt::Debug for RenderSession {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RenderSession")
            .field("processors", &self.processors.len())
            .finish_non_exhaustive()
    }
}

impl RenderSession {
    pub(crate) fn new(processors: Vec<Registered>) -> Self {
        let mut wanted = Selection::default();
        for entry in &processors {
            wanted.extend(&entry.selection);
        }
        Self { processors, wanted }
    }

    /// Whether any renderer is offered this block. Backends check this before
    /// building a host, so undeclared blocks skip dispatch.
    #[doc(hidden)]
    #[must_use]
    pub fn wants(&self, block: BlockRef<'_>) -> bool {
        self.wanted.matches(block)
    }

    /// Dispatch a wanted block through an acdc backend's host. The fallback
    /// renders the block with the built-in visitor. The host bound requires the
    /// sealed backend trait, so only acdc backends drive dispatch.
    ///
    /// # Errors
    /// Stops at the first selection, processor, or backend failure.
    #[doc(hidden)]
    pub fn render<H: HtmlRenderHost>(
        &self,
        block: BlockRef<'_>,
        host: &mut H,
        base: impl FnMut(&mut H) -> Result<(), RenderError>,
    ) -> Result<(), RenderError> {
        dispatch(&self.processors, block, &mut Host { host, base })
    }
}
