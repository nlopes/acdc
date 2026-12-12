use std::sync::Arc;

use crate::SourceLocation;

use super::{
    Extension, ExtensionError,
    registry::{ProcessorFactory, Registration},
};

/// One cross-reference target passed to [`ReferenceNormalizer::normalize`].
///
/// Normalizers run once the whole document is parsed, so anchors defined after
/// the reference already exist. They run before the parser builds its reference
/// catalog and before tree processors, and they can't read that catalog. A
/// normalizer can't tell whether a bare target such as `knuth84` names a local
/// anchor.
#[derive(Debug)]
pub struct ReferenceContext<'a> {
    target: &'a str,
    location: &'a SourceLocation,
}

impl<'a> ReferenceContext<'a> {
    pub(crate) fn new(target: &'a str, location: &'a SourceLocation) -> Self {
        Self { target, location }
    }

    /// The target as authored, or as the previous normalizer rewrote it.
    /// Attribute references and passthroughs are already resolved.
    #[must_use]
    pub fn target(&self) -> &str {
        self.target
    }

    /// The authored reference in its original file. A reference inside an
    /// include points into the included file.
    #[must_use]
    pub fn location(&self) -> &SourceLocation {
        self.location
    }
}

/// Implement this trait or pass a closure to [`Extension::reference_normalizer`].
/// Each document gets a fresh instance.
pub trait ReferenceNormalizer {
    /// Return `Ok(Some(target))` to replace the target or `Ok(None)` to keep it.
    ///
    /// # Errors
    /// An error stops parsing at the reference.
    fn normalize(
        &mut self,
        reference: &ReferenceContext<'_>,
    ) -> Result<Option<String>, ExtensionError>;
}

impl<F> ReferenceNormalizer for F
where
    F: FnMut(&ReferenceContext<'_>) -> Result<Option<String>, ExtensionError>,
{
    fn normalize(
        &mut self,
        reference: &ReferenceContext<'_>,
    ) -> Result<Option<String>, ExtensionError> {
        self(reference)
    }
}

impl Extension {
    /// Clone this normalizer once per document.
    ///
    /// Rewrite cross-reference targets before the parser resolves them, for
    /// example relative to the file that holds each reference.
    ///
    /// Normalizers run in registration order once the whole document is parsed,
    /// and each document gets fresh instances. Each one receives a
    /// [`ReferenceContext`] with the current target and
    /// the authored reference's source location, inside includes too. Return
    /// `Ok(Some(target))` to rewrite the target or `Ok(None)` to keep it. Targets
    /// with a URI scheme or starting with `//` skip the remaining normalizers.
    /// [`with_force_local_file_xrefs()`](crate::OptionsBuilder::with_force_local_file_xrefs)
    /// applies after the last one. Display text stays as authored.
    ///
    /// Normalizers run before the reference catalog is built and before tree
    /// processors, and can't read the catalog. They can't decide whether a target
    /// such as `knuth84` resolves to a local anchor.
    ///
    /// ```
    /// use acdc_parser::{
    ///     Options,
    ///     ast::{BlockKind, BlockRef, InlineKind},
    ///     extensions::{Extension, ReferenceContext, Registry},
    /// };
    ///
    /// let mut builder = Registry::builder();
    /// builder.register(Extension::reference_normalizer("chapter-move",
    ///     |reference: &ReferenceContext<'_>| {
    ///         Ok(reference
    ///             .target()
    ///             .strip_prefix("old.adoc#")
    ///             .map(|id| format!("new.adoc#{id}")))
    ///     }
    /// ))?;
    /// let parsed = builder
    ///     .build()
    ///     .parse("xref:old.adoc#intro[Introduction]", &Options::default())?
    ///     .finish()?;
    /// let Some(BlockKind::Paragraph(paragraph)) =
    ///     parsed.document().blocks().next().map(BlockRef::kind)
    /// else {
    ///     return Err("expected a paragraph".into());
    /// };
    /// let targets: Vec<_> = paragraph
    ///     .content()
    ///     .inlines()
    ///     .filter_map(|inline| {
    ///         let InlineKind::CrossReference(xref) = inline.kind() else {
    ///             return None;
    ///         };
    ///         Some(xref.target())
    ///     })
    ///     .collect();
    /// assert_eq!(targets, ["new.adoc#intro"]);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn reference_normalizer(
        name: impl Into<String>,
        processor: impl ReferenceNormalizer + Clone + Send + Sync + 'static,
    ) -> Self {
        Self::reference_normalizer_with_factory(name, move || processor.clone())
    }

    /// Create a document-local normalizer that need not be `Clone`, `Send` or `Sync`.
    pub fn reference_normalizer_with_factory<P: ReferenceNormalizer + 'static>(
        name: impl Into<String>,
        factory: impl Fn() -> P + Send + Sync + 'static,
    ) -> Self {
        Self(Registration::ReferenceNormalizer(ProcessorFactory {
            name: name.into(),
            factory: Arc::new(move || Box::new(factory())),
        }))
    }
}
