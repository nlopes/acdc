use super::{
    BlockBuilder, DeferredBlock, DocumentQuery, ExtensionParseResult, TargetId, query::EditSite,
    traversal::BlockPath,
};
use crate::{Block, SourceLocation, Warning, WarningKind, extensions::EditError};
mod transaction;
use transaction::Edit;

/// Scoped queries and checked edits. Successful edits repair catalogs before the
/// next observation. Validation and repair failures preserve the tree, handles,
/// assigned numbers, and diagnostics. Surviving targets retain their identity.
pub struct DocumentEditor<'doc> {
    owner: Option<&'doc str>,
    pub(super) result: &'doc mut ExtensionParseResult,
}

impl<'doc> DocumentEditor<'doc> {
    pub(super) const fn new(
        result: &'doc mut ExtensionParseResult,
        owner: Option<&'doc str>,
    ) -> Self {
        Self { owner, result }
    }
    #[must_use]
    pub fn query(&self) -> DocumentQuery<'_> {
        self.result.query()
    }
    #[cfg(test)]
    pub(super) fn document_storage(&self) -> &crate::Document<'_> {
        self.result.parsed.document_storage()
    }
    /// Surviving requests for this processor's macro, in source order.
    /// A general tree processor has no deferred requests.
    pub fn deferred_blocks(&self) -> impl Iterator<Item = &DeferredBlock> {
        self.owner.into_iter().flat_map(|owner| {
            self.result
                .deferred_blocks()
                .iter()
                .filter(move |request| request.invocation.name == owner)
        })
    }

    /// Record a recoverable problem at a live target's source location.
    /// Identical messages at the same location are coalesced. Later edits retain
    /// the diagnostic, including when its target is removed.
    ///
    /// # Errors
    /// Rejects foreign or removed targets without adding a warning.
    pub fn warn(&mut self, target: &TargetId, message: impl Into<String>) -> Result<(), EditError> {
        self.path(target)?;
        let warning = Warning::new(
            WarningKind::Other(message.into().into()),
            Some(self.location(target)),
        );
        warning.emit_trace();
        self.result.parsed.append_extension_warnings(vec![warning]);
        Ok(())
    }

    /// Return or assign an output ID without changing identity or numbering.
    ///
    /// # Errors
    /// Rejects foreign, removed, or unreferenceable targets.
    pub fn ensure_id(&mut self, target: &TargetId) -> Result<&str, EditError> {
        let location = self.location(target);
        self.result
            .ensure_id(target)
            .map_err(|error| EditError::new(location, error.to_string()))
    }
    /// Insert content before an ordinary block or section in its own container,
    /// with a new handle.
    /// The target supplies its location and source-position attribute context.
    ///
    /// # Errors
    /// Rejects foreign/removed targets, comments, attribute events, invalid
    /// metadata, and duplicate IDs.
    pub fn insert_before(
        &mut self,
        target: &TargetId,
        content: BlockBuilder,
    ) -> Result<TargetId, EditError> {
        self.apply(target, &Edit::Insert(content))
    }
    /// Replace an ordinary block, retaining its handle, location, title, and
    /// metadata unless overridden. Descendant handles and requests are removed.
    ///
    /// # Errors
    /// Rejects placeholders owned by another registration, foreign/removed targets,
    /// sections, attribute events, and invalid content.
    pub fn replace_block(
        &mut self,
        target: &TargetId,
        content: BlockBuilder,
    ) -> Result<(), EditError> {
        if let Some(Block::Extension(block)) = self.query().get(target).map(|view| view.storage()) {
            self.check_owner(target, block)?;
        }
        self.apply(target, &Edit::Replace(content)).map(|_| ())
    }
    /// Replace a pending placeholder through the shared construction and repair path.
    ///
    /// # Errors
    /// Rejects targets outside this processor's pending requests and invalid content.
    pub fn replace_placeholder(
        &mut self,
        target: &TargetId,
        content: BlockBuilder,
    ) -> Result<(), EditError> {
        self.pending(target)?;
        self.apply(target, &Edit::Replace(content)).map(|_| ())
    }
    /// Replace retained paragraph or listing/literal source. Inline substitutions
    /// use the captured context and `subs=`. No block grammar or callbacks run.
    ///
    /// # Errors
    /// Rejects unsupported, foreign, or removed targets and invalid inline content.
    pub fn replace_source(
        &mut self,
        target: &TargetId,
        source: impl Into<String>,
    ) -> Result<(), EditError> {
        let source = source.into();
        let view = self
            .query()
            .get(target)
            .ok_or_else(|| self.error(target, "target is absent"))?;
        let mut builder = match view.storage() {
            Block::Paragraph(_) => BlockBuilder::paragraph(source),
            Block::DelimitedListing(_) => BlockBuilder::listing(source),
            Block::DelimitedLiteral(_) => BlockBuilder::literal(source),
            Block::Admonition(_)
            | Block::Audio(_)
            | Block::CalloutList(_)
            | Block::Comment(_)
            | Block::DelimitedComment(_)
            | Block::DescriptionList(_)
            | Block::DiscreteHeading(_)
            | Block::DocumentAttribute(_)
            | Block::DelimitedExample(_)
            | Block::Extension(_)
            | Block::Image(_)
            | Block::DelimitedOpen(_)
            | Block::OrderedList(_)
            | Block::PageBreak(_)
            | Block::DelimitedPassthrough(_)
            | Block::DelimitedQuote(_)
            | Block::Section(_)
            | Block::DelimitedSidebar(_)
            | Block::DelimitedStem(_)
            | Block::DelimitedTable(_)
            | Block::TableOfContents(_)
            | Block::ThematicBreak(_)
            | Block::UnorderedList(_)
            | Block::DelimitedVerse(_)
            | Block::Video(_) => {
                return Err(self.error(target, "target has no replaceable inline source body"));
            }
        };
        builder.source_body = true;
        self.replace_block(target, builder)
    }
    /// Remove a section and its subtree without selecting an empty-section policy.
    /// Descendant handles and requests are removed.
    ///
    /// # Errors
    /// Rejects foreign/removed targets and targets that are not sections.
    pub fn remove_section(&mut self, target: &TargetId) -> Result<(), EditError> {
        if !self
            .query()
            .get(target)
            .is_some_and(|view| matches!(view.storage(), Block::Section(_)))
        {
            return Err(self.error(target, "target is not a section"));
        }
        self.apply(target, &Edit::Remove).map(|_| ())
    }
    /// Remove a pending placeholder and consume its request.
    ///
    /// # Errors
    /// Rejects targets outside this processor's pending requests.
    pub fn discard_placeholder(&mut self, target: &TargetId) -> Result<(), EditError> {
        self.pending(target)?;
        self.apply(target, &Edit::Remove).map(|_| ())
    }
    fn pending(&self, target: &TargetId) -> Result<(), EditError> {
        match self.query().get(target).map(|view| view.storage()) {
            Some(Block::Extension(block)) => self.check_owner(target, block),
            _ => Err(self.error(target, "target is not a pending placeholder")),
        }
    }

    fn check_owner(
        &self,
        target: &TargetId,
        block: &super::ExtensionBlock<'_>,
    ) -> Result<(), EditError> {
        if let super::Invocation::Macro(call) = &block.invocation
            && self.owner == Some(call.name.as_ref())
        {
            Ok(())
        } else {
            Err(self.error(
                target,
                "only the owning macro's deferred processor can resolve this placeholder",
            ))
        }
    }
    pub(super) fn path(&self, target: &TargetId) -> Result<BlockPath, EditError> {
        self.edit_site(target).map(|site| site.path)
    }
    fn edit_site(&self, target: &TargetId) -> Result<EditSite, EditError> {
        self.result.target_index().edit_site(target).ok_or_else(|| {
            self.error(
                target,
                "target does not belong to this document or is no longer present",
            )
        })
    }
    pub(super) fn location(&self, target: &TargetId) -> SourceLocation {
        self.query().get(target).map_or_else(
            || {
                self.result
                    .parsed
                    .source_location(&self.result.parsed.document_storage().location)
            },
            |view| view.source_location(),
        )
    }
    fn error(&self, target: &TargetId, message: &str) -> EditError {
        EditError::new(self.location(target), message)
    }
}
