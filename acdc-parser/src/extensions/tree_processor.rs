use std::sync::Arc;

use super::{
    DocumentEditor, Extension, ExtensionKind, ProcessorError,
    registry::{ProcessorFactory, Registration},
};

/// Implement this trait or pass a closure to [`Extension::tree_processor`].
/// The parser calls the processor once after block macros finish.
///
/// Processors run in registration order. Each sees earlier edits; later edits
/// do not repeat an earlier processor's selection or side effects.
///
/// This is how a document changes after parsing: each [`DocumentEditor`] edit is
/// checked first and repairs footnotes and references afterwards.
///
/// ```
/// use acdc_parser::{
///     Options,
///     extensions::{
///         BlockBuilder, BlockContext, DocumentEditor, Extension, ProcessorError, Registry,
///         TreeProcessor,
///     },
/// };
///
/// #[derive(Clone)]
/// struct DraftNotice;
///
/// impl TreeProcessor for DraftNotice {
///     fn process(&mut self, editor: &mut DocumentEditor<'_>) -> Result<(), ProcessorError> {
///         let first = editor
///             .query()
///             .select(BlockContext::Paragraph)
///             .next()
///             .map(|paragraph| paragraph.target().clone());
///         if let Some(target) = first {
///             editor.insert_before(&target, BlockBuilder::paragraph("Draft."))?;
///         }
///         Ok(())
///     }
/// }
///
/// let mut builder = Registry::builder();
/// builder.register(Extension::tree_processor("draft", DraftNotice))?;
/// let options = Options::builder().with_extension_registry(builder.build()).build()?;
/// let parsed = acdc_parser::parse("First paragraph.", &options)?;
/// assert_eq!(parsed.document().blocks().count(), 2);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub trait TreeProcessor {
    /// Inspect and edit the accepted document through the host.
    ///
    /// # Errors
    /// Return an error to stop processing and discard the document result.
    fn process(&mut self, document: &mut DocumentEditor<'_>) -> Result<(), ProcessorError>;
}

impl<F> TreeProcessor for F
where
    F: FnMut(&mut DocumentEditor<'_>) -> Result<(), ProcessorError>,
{
    fn process(&mut self, document: &mut DocumentEditor<'_>) -> Result<(), ProcessorError> {
        self(document)
    }
}

#[derive(Clone, Debug)]
pub(super) struct TreeRegistration {
    pub(super) handler: ProcessorFactory<dyn TreeProcessor>,
    pub(super) handles_deferred: bool,
}

impl TreeRegistration {
    pub(super) fn kind(&self) -> ExtensionKind {
        if self.handles_deferred {
            ExtensionKind::DeferredProcessor
        } else {
            ExtensionKind::TreeProcessor
        }
    }

    fn new<P: TreeProcessor + 'static>(
        name: impl Into<String>,
        factory: impl Fn() -> P + Send + Sync + 'static,
        handles_deferred: bool,
    ) -> Self {
        Self {
            handler: ProcessorFactory {
                name: name.into(),
                factory: Arc::new(move || Box::new(factory())),
            },
            handles_deferred,
        }
    }
}

impl Extension {
    /// Inspect or edit the document once after parsing, in registration order.
    pub fn tree_processor(
        name: impl Into<String>,
        processor: impl TreeProcessor + Clone + Send + Sync + 'static,
    ) -> Self {
        Self::tree_processor_with_factory(name, move || processor.clone())
    }

    /// As [`Self::tree_processor`], with a factory called once per document.
    pub fn tree_processor_with_factory<P: TreeProcessor + 'static>(
        name: impl Into<String>,
        factory: impl Fn() -> P + Send + Sync + 'static,
    ) -> Self {
        Self(Registration::TreeProcessor(TreeRegistration::new(
            name, factory, false,
        )))
    }

    /// Resolve surviving requests from a previously registered block macro.
    /// This processor runs in tree registration order and can query the entire document.
    pub fn deferred_processor(
        macro_name: impl Into<String>,
        processor: impl TreeProcessor + Clone + Send + Sync + 'static,
    ) -> Self {
        Self::deferred_processor_with_factory(macro_name, move || processor.clone())
    }

    /// As [`Self::deferred_processor`], with a factory called once per document.
    pub fn deferred_processor_with_factory<P: TreeProcessor + 'static>(
        macro_name: impl Into<String>,
        factory: impl Fn() -> P + Send + Sync + 'static,
    ) -> Self {
        Self(Registration::TreeProcessor(TreeRegistration::new(
            macro_name, factory, true,
        )))
    }
}
