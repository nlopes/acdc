use super::ExtensionError;
use crate::SourceLocation;

/// One cross-reference target, as a [`ReferenceNormalizer`] receives it.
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

/// Rewrites cross-reference targets. Each document gets a fresh instance.
pub trait ReferenceNormalizer {
    /// Return `Ok(Some(target))` to replace the target or `Ok(None)` to keep it.
    ///
    /// # Errors
    /// Return a message to stop parsing with an error at the reference.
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
