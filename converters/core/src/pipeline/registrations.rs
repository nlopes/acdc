use std::sync::{Arc, Mutex};

use super::{PipelineTimings, timing::Package};
use acdc_parser::{
    Error,
    ast::DocumentRef,
    extensions::{PrepareOptions, PreparedDocument, Registry},
};

use crate::{
    Converter, Diagnostics, Warning, display,
    docinfo::{DocinfoHook, DocinfoProcessor},
    render::{BlockRenderer, RenderSession},
};

/// Immutable parser and renderer registrations, available or explicitly selected.
/// Cloning shares factories; every parse and conversion gets fresh mutable processors.
#[derive(Clone, Debug, Default)]
pub struct Extensions {
    pub(super) packages: Option<Arc<[Package]>>,
    pub(super) timings: Option<Arc<Mutex<PipelineTimings>>>,
    pub(super) parser: Option<Registry>,
    pub(super) docinfo: Vec<DocinfoHook>,
    pub(super) renderers: Vec<BlockRenderer>,
}

impl From<Registry> for Extensions {
    fn from(registry: Registry) -> Self {
        Self {
            parser: (!registry.is_empty()).then_some(registry),
            ..Self::default()
        }
    }
}

impl Extensions {
    /// Append a renderer without constructing or executing it.
    #[must_use]
    pub fn with_renderer(mut self, registration: BlockRenderer) -> Self {
        self.renderers.push(registration);
        self
    }

    /// Append a docinfo hook. At each insertion point hooks run in selection
    /// and registration order, following any file-based docinfo.
    #[must_use]
    pub fn with_docinfo(mut self, hook: DocinfoHook) -> Self {
        self.docinfo.push(hook);
        self
    }

    /// Whether a backend family has selected renderers or supported docinfo hooks.
    #[must_use]
    pub fn has_render_hooks(&self, backend: &str, full_document: bool) -> bool {
        self.renderers.iter().any(|r| r.backend == backend)
            || (full_document && self.docinfo.iter().any(|r| r.backend == backend))
    }

    /// Instantiate docinfo processors for a backend's available insertion points.
    #[must_use]
    pub fn docinfo_processors(&self, backend: &str) -> Vec<Box<DocinfoProcessor>> {
        self.docinfo
            .iter()
            .enumerate()
            .filter(|(_, r)| r.backend == backend)
            .map(|(index, r)| -> Box<DocinfoProcessor> {
                let mut processor = (r.factory)();
                let Some(recorder) = self.recorder(|p| p.docinfo.contains(&index)) else {
                    return processor;
                };
                Box::new(move |context, diagnostics| {
                    recorder.measure("docinfo", || processor(context, diagnostics))
                })
            })
            .collect()
    }

    /// Prepare one conversion's document for `converter`: resolve
    /// extension-generated caption and title links, and expand the selected
    /// inline macros. Processors read the backend name and its configured
    /// attributes; their warnings go to `diagnostics`. The shared parsed
    /// document is never changed, and a prepared document prepares again as is.
    ///
    /// Backends call this before traversal, so pipelines and direct calls to
    /// [`Converter::write_to_with_extensions`] render the same output.
    ///
    /// # Errors
    /// Returns a located error for a failing processor or an unresolved display.
    pub fn prepare<'doc, 'options>(
        &self,
        converter: &impl Converter<'options>,
        document: DocumentRef<'doc>,
        diagnostics: &mut Diagnostics<'_>,
    ) -> Result<PreparedDocument<'doc>, Error> {
        let mut options = PrepareOptions::new(converter.name())
            .with_attributes(converter.parser_options().document_attributes());
        if let Some(registry) = self
            .parser_registry()
            .or_else(|| converter.parser_options().extension_registry())
        {
            options = options.with_registry(registry);
        }
        let mut warnings = Vec::new();
        let prepared = if self.timings.is_some() {
            let mut timings = Vec::new();
            let result = PreparedDocument::prepare_timed_into(
                document,
                &options,
                display::resolve,
                &mut warnings,
                &mut timings,
            );
            self.record_processors(&timings);
            result
        } else {
            PreparedDocument::prepare_into(document, &options, display::resolve, &mut warnings)
        };
        for warning in warnings {
            let mut diagnostic =
                Warning::new(diagnostics.source().clone(), warning.kind.to_string());
            diagnostic.location = warning.location;
            diagnostics.emit(diagnostic);
        }
        prepared.map_err(Error::from)
    }

    /// Parser registrations, for callers that need a working edit session.
    #[must_use]
    pub fn parser_registry(&self) -> Option<&Registry> {
        self.parser.as_ref()
    }

    /// Whether this collection has no parser or rendering capabilities.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.parser.is_none() && self.renderers.is_empty() && self.docinfo.is_empty()
    }

    /// Trusted script hashes requested by selected HTML block renderers.
    pub fn html_script_hashes(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.renderers
            .iter()
            .filter(|r| r.backend == "html")
            .flat_map(|r| r.html_script_hashes().iter().copied())
    }

    /// Construct document-local renderers for a backend family, in registration order.
    /// Other backends invoke no factories. Empty selections allocate no session.
    #[must_use]
    pub fn render_session(&self, backend: &str) -> Option<RenderSession> {
        let processors: Vec<_> = self
            .renderers
            .iter()
            .enumerate()
            .filter(|(_, registration)| registration.backend == backend)
            .map(|(index, registration)| {
                registration.instantiate(self.recorder(|p| p.renderers.contains(&index)))
            })
            .collect();
        (!processors.is_empty()).then_some(RenderSession::new(processors))
    }
}
