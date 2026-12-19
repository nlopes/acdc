use std::{
    fmt,
    hash::{Hash, Hasher},
    sync::Arc,
};

use crate::{Anchor, Block, ReferenceTarget, SourceLocation, grammar::reference_walk};

use super::{ExtensionParseResult, ProcessorError};

#[derive(Clone, Debug, Default)]
pub(super) struct DocumentIdentity(Arc<()>);

impl PartialEq for DocumentIdentity {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for DocumentIdentity {}

impl Hash for DocumentIdentity {
    fn hash<H: Hasher>(&self, state: &mut H) {
        Arc::as_ptr(&self.0).hash(state);
    }
}

/// An opaque block identity belonging to one parsed document.
///
/// Assigning an output ID does not change this handle. Handles from separate
/// parses are distinct, even when the inputs and output IDs are identical.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct TargetId {
    pub(super) document: DocumentIdentity,
    pub(super) slot: usize,
}

impl fmt::Debug for TargetId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TargetId").finish_non_exhaustive()
    }
}

/// A failed target lookup, document edit, or display preparation.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum EditError {
    #[error("target does not belong to this document or is no longer present")]
    UnknownTarget,
    #[error("this block cannot carry an output ID")]
    NotReferenceable,
    #[error("Extension error: {message}, position: {location}")]
    Rejected {
        location: Box<SourceLocation>,
        message: String,
    },
    /// A callback failed during an edit or inline preparation. Read the
    /// callback's error from [`std::error::Error::source`].
    #[error(
        "Extension error{} at {location}",
        .name.as_ref().map_or_else(String::new, |name| format!(" in {name}"))
    )]
    Processor {
        location: Box<SourceLocation>,
        /// The inline macro whose callback failed, when one did.
        name: Option<String>,
        #[source]
        source: ProcessorError,
    },
}

impl EditError {
    /// Report a failure at the source of the edit or processor request.
    #[must_use]
    pub fn new(location: SourceLocation, message: impl Into<String>) -> Self {
        Self::Rejected {
            location: Box::new(location),
            message: message.into(),
        }
    }

    /// The source position of a failed edit, when available.
    #[must_use]
    pub fn location(&self) -> Option<&SourceLocation> {
        match self {
            Self::Rejected { location, .. } | Self::Processor { location, .. } => Some(location),
            Self::UnknownTarget | Self::NotReferenceable => None,
        }
    }
}

impl ExtensionParseResult {
    /// Return the target's output ID, assigning one when it has none.
    ///
    /// Existing authored and generated IDs are preserved. New IDs avoid all
    /// registered targets and unresolved reference names, so a previously broken
    /// reference cannot accidentally bind to this block. IDs are deterministic
    /// for identical conversions, independent of request order.
    /// The reference catalog is updated without rerunning extension callbacks.
    ///
    /// # Errors
    /// Rejects foreign or removed targets and blocks that cannot carry an ID.
    pub fn ensure_id(&mut self, target: &TargetId) -> Result<&str, EditError> {
        let entry = self
            .target_index()
            .entry(target)
            .ok_or(EditError::UnknownTarget)?;
        let block = entry
            .path
            .get(self.parsed.blocks())
            .ok_or(EditError::UnknownTarget)?;
        if super::query::output_id(block).is_none() {
            if block.metadata().is_none() && !matches!(block, Block::ThematicBreak(_)) {
                return Err(EditError::NotReferenceable);
            }
            let path = entry.path.clone();
            let is_section = matches!(block, Block::Section(_));
            if is_section && let Some(index) = self.targets.get_mut() {
                self.parsed
                    .with_document_mut(|_, document| index.prepare_edit(document));
            }
            let section_reference = self.target_index().section_reference(target).cloned();
            let base = format!("_acdc_{}", target.slot + 1);
            let mut id = base.clone();
            let mut suffix = 2;
            while self
                .parsed
                .document_storage()
                .references
                .contains_key(id.as_str())
                || self.target_index().reserves_id(&id)
            {
                id = format!("{base}_{suffix}");
                suffix += 1;
            }
            self.parsed.with_document_mut(|owner, document| {
                let id: &str = owner.edit_arena().alloc_str(&id);
                let block = path
                    .get_mut(document.blocks.editable_nodes_mut())
                    .ok_or(EditError::UnknownTarget)?;
                let anchor = Anchor::new(id, block.location().clone());
                if let Block::ThematicBreak(block) = block {
                    block.anchors.push(anchor);
                } else {
                    block.metadata_mut().ok_or(EditError::NotReferenceable)?.id =
                        Some(Box::new(anchor));
                }
                if let Block::Section(section) = block {
                    section.id = Some(id.into());
                    if document.references.get("").is_some_and(|reference| {
                        reference.section_category().is_some()
                            && reference.location.start == section.location.start
                            && reference.location.absolute_start == section.location.absolute_start
                    }) {
                        document.references.remove("");
                    }
                    for entry in &mut document.toc_entries {
                        if entry.id.is_empty()
                            && entry.level == section.level
                            && entry.kind == section.kind
                            && entry.title == section.title
                            && entry.location.start.file == section.location.start.file
                            && section.location.absolute_start <= entry.location.absolute_start
                            && section.location.absolute_end >= entry.location.absolute_end
                        {
                            entry.id = id.into();
                        }
                    }
                }
                let mut reference = ReferenceTarget::for_anchor(
                    &Anchor::new(id, block.location().clone()),
                    block
                        .metadata()
                        .and_then(reference_walk::metadata_xreflabel),
                    block.title().cloned(),
                    block
                        .metadata()
                        .and_then(|metadata| metadata.caption.clone()),
                );
                reference.section = section_reference;
                document.references.insert(id.into(), reference);
                Ok(())
            })?;
            // This new reference has not gone through full repair yet. For
            // example, a section needs its occurrence linked to the TOC.
            if let Some(index) = self.targets.get_mut() {
                index.repaired_catalogs = None;
            }
        }
        self.query()
            .get(target)
            .and_then(|view| view.output_id())
            .ok_or(EditError::UnknownTarget)
    }
}
