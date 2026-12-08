use super::{DocumentQuery, TreeProcessor, query::TargetIndex, target::DocumentIdentity};
use crate::{Error, ParseResult};
use std::{cell::OnceCell, fmt};

#[derive(Default)]
pub(crate) struct Session {
    pub(super) tree_processors: Vec<Box<dyn TreeProcessor>>,
    identity: OnceCell<DocumentIdentity>,
}
impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Session").finish_non_exhaustive()
    }
}
/// A parsed document and its tree processors.
#[derive(Debug)]
#[must_use]
pub struct ExtensionParseResult {
    pub(super) mode: crate::CompatibilityMode,
    pub(super) parsed: ParseResult,
    pub(super) session: Session,
    // Keep unqueried extension results small.
    pub(super) targets: OnceCell<Box<TargetIndex>>,
}

impl ExtensionParseResult {
    pub(super) fn new(
        parsed: ParseResult,
        session: Session,
        mode: crate::CompatibilityMode,
    ) -> Self {
        Self {
            mode,
            parsed,
            session,
            targets: OnceCell::new(),
        }
    }

    /// Recoverable problems from parsing and subsequent edits.
    #[must_use]
    pub fn warnings(&self) -> &[crate::Warning] {
        self.parsed.warnings()
    }

    /// Finish this session for conversion.
    ///
    /// # Errors
    /// Returns an error if a captured display cannot be bound.
    pub fn finish(mut self) -> Result<ParseResult, Error> {
        self.bind_displays()?;
        Ok(self.parsed)
    }

    /// Repair structural catalogs and diagnostics without invoking processors.
    /// Successful edits already normalize before returning. Repeating this
    /// operation preserves their observable result and assigned numbers.
    ///
    /// # Errors
    /// Returns a located error if retained semantic content cannot be repaired.
    pub fn normalize(&mut self) -> Result<(), Error> {
        self.target_index();
        if let Some(index) = self.targets.get_mut() {
            self.parsed
                .with_document_mut(|_, document| index.prepare_edit(document));
        }
        self.repair_after_edit()
    }

    /// Query blocks and their document-local identities.
    ///
    /// The host builds the query index on first use. Parsing without queries
    /// does not allocate an index.
    #[must_use]
    pub fn query(&self) -> DocumentQuery<'_> {
        DocumentQuery {
            parsed: &self.parsed,
            index: self.target_index(),
        }
    }

    pub(super) fn target_index(&self) -> &TargetIndex {
        self.targets
            .get_or_init(|| Box::new(TargetIndex::new(&self.parsed, &self.session)))
    }
}
impl Session {
    pub(super) fn identity(&self) -> &DocumentIdentity {
        self.identity.get_or_init(DocumentIdentity::default)
    }
}
