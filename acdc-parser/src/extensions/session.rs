#[cfg(test)]
use crate::ast::DocumentRef;
use std::{
    cell::{Cell, OnceCell},
    fmt,
};

use crate::{
    Block, Error, ParseResult, Warning, WarningKind, grammar::ParserState, parsed::EditableDocument,
};

use super::{
    BlockMacroOutput, BlockMacroProcessor, BlockStyleOutput, CompoundBlockProcessor, DeferredBlock,
    DocumentQuery, ExtensionKind, Invocation, PlaceholderId, RawBlockInput, TargetId,
    TreeProcessor, query::TargetIndex, target::DocumentIdentity,
};

pub(crate) struct Session {
    processors: Vec<Box<dyn BlockMacroProcessor>>,
    styles: Box<[Box<dyn CompoundBlockProcessor>]>,
    pub(super) tree_processors: Vec<Box<dyn TreeProcessor>>,
    pub(super) deferred: Vec<DeferredBlock>,
    pub(super) processed_blocks: bool,
    identity: OnceCell<DocumentIdentity>,
}

impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Session")
            .field("deferred", &self.deferred)
            .finish_non_exhaustive()
    }
}

/// A parsed document and the processors and requests that belong to it.
///
/// Keep this working session on its originating thread. Its processors may
/// hold thread-local state. Call [`Self::finish`] to share the resulting
/// [`ParseResult`] across threads.
#[derive(Debug)]
#[must_use]
pub struct ExtensionParseResult {
    pub(super) mode: crate::CompatibilityMode,
    pub(super) nesting_limits: crate::NestingLimits,
    pub(super) parsed: EditableDocument,
    pub(super) session: Session,
    // Keep unqueried extension results small.
    pub(super) targets: OnceCell<Box<TargetIndex>>,
}

impl ExtensionParseResult {
    pub(super) fn new(parsed: ParseResult, session: Session, options: &crate::Options) -> Self {
        Self {
            mode: options.compatibility_mode,
            nesting_limits: options.nesting_limits,
            parsed: EditableDocument::new(parsed),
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
    /// Finishing consumes the session, even when the document keeps its original nodes.
    ///
    /// ```compile_fail,E0382
    /// use acdc_parser::{Options, extensions::Registry};
    ///
    /// let session = Registry::default().start_session("<<<", &Options::default()).unwrap();
    /// let parsed = session.finish().unwrap();
    /// let query = session.query();
    /// ```
    ///
    /// # Errors
    /// Returns a located error if a deferred request remains unresolved.
    pub fn finish(mut self) -> Result<ParseResult, Error> {
        let result = if let Some(request) = self.session.deferred.first() {
            Err(Error::extension(
                request.invocation.location.clone(),
                "unresolved deferred block".into(),
            ))
        } else {
            self.bind_displays()
        };
        if let Err(error) = result {
            return Err(match self.parsed.into_timings() {
                Some(timings) => error.with_timings(*timings),
                None => error,
            });
        }
        Ok(self.parsed.finish())
    }

    #[cfg(test)]
    pub(crate) fn unfinished_document(&self) -> DocumentRef<'_> {
        self.parsed.document()
    }

    #[cfg(test)]
    pub(crate) fn into_unfinished(self) -> ParseResult {
        self.parsed.into_unfinished()
    }

    #[cfg(test)]
    pub(super) fn normalize(&mut self) -> Result<(), super::EditError> {
        self.target_index();
        if let Some(index) = self.targets.get_mut() {
            self.parsed
                .with_document_mut(|_, document| index.prepare_edit(document));
        }
        self.repair_after_edit()
    }

    #[must_use]
    pub fn deferred_blocks(&self) -> &[DeferredBlock] {
        &self.session.deferred
    }

    /// Query blocks and their document-local identities.
    ///
    /// The host builds the query index on first use. Parsing without queries
    /// does not allocate an index.
    #[must_use]
    pub fn query(&self) -> DocumentQuery<'_> {
        DocumentQuery::new(&self.parsed, self.target_index())
    }

    pub(super) fn target_index(&self) -> &TargetIndex {
        self.targets
            .get_or_init(|| Box::new(TargetIndex::new(&self.parsed, &self.session)))
    }
}

impl Session {
    pub(super) fn new(
        processors: Vec<Box<dyn BlockMacroProcessor>>,
        styles: Box<[Box<dyn CompoundBlockProcessor>]>,
        tree_processors: Vec<Box<dyn TreeProcessor>>,
    ) -> Self {
        Self {
            processors,
            styles,
            tree_processors,
            deferred: Vec::new(),
            processed_blocks: false,
            identity: OnceCell::new(),
        }
    }

    pub(super) fn identity(&self) -> &DocumentIdentity {
        self.identity.get_or_init(DocumentIdentity::default)
    }

    fn process_macro<'a>(
        &mut self,
        processor: usize,
        call: &super::MacroInvocation<'a>,
        state: &ParserState<'a>,
        assignments: &mut crate::grammar::SourceAssignments<'a>,
        budget: &Cell<usize>,
    ) -> Result<BlockMacroOutput, Error> {
        let mut context = super::MacroExecutionContext {
            file: Some(super::block_macro::LocalTarget {
                call,
                options: &state.options,
                entry: state
                    .current_file
                    .as_deref()
                    .map(std::path::PathBuf::as_path),
                budget,
            }),
            ..Default::default()
        };
        let processor = self
            .processors
            .get_mut(processor)
            .ok_or_else(|| missing_processor(&call.location))?;
        let output = state
            .processor_timer
            .measure(ExtensionKind::BlockMacro, &call.name, || {
                processor.process(call, &mut context)
            })
            .map_err(|source| Error::processor(call.location.clone(), source))?;
        *assignments = context.assignments;
        for message in context.warnings {
            state.add_warning(Warning::new(
                WarningKind::Other(message.into()),
                Some(call.location.clone()),
            ));
        }
        Ok(output)
    }

    fn block<'a>(
        &mut self,
        block: &mut Block<'a>,
        state: &ParserState<'a>,
        assignments: &mut crate::grammar::SourceAssignments<'a>,
        budget: &Cell<usize>,
    ) -> Result<bool, Error> {
        if let Block::Extension(extension) = block {
            self.processed_blocks = true;

            let builder = match &mut extension.invocation {
                Invocation::Style {
                    context,
                    body,
                    body_location,
                    location: origin,
                    parse_children,
                } => {
                    let processor = self
                        .styles
                        .get_mut(extension.processor)
                        .ok_or_else(|| missing_processor(origin))?;
                    let mut warnings = Vec::new();
                    let raw = RawBlockInput {
                        context: *context,
                        body,
                        body_location,
                        location: origin,
                        document_attributes: state.document_attributes.as_ref().into(),
                        metadata: &extension.metadata,
                        title: extension.title.source(),
                        warnings: &mut warnings,
                    };
                    let style = extension
                        .metadata
                        .style
                        .as_deref()
                        .ok_or_else(|| missing_processor(origin))?;
                    let output = state
                        .processor_timer
                        .measure(ExtensionKind::BlockStyle, style, || processor.process(raw))
                        .map_err(|source| Error::processor(origin.clone(), source))?;
                    for message in warnings {
                        state.add_warning(Warning::new(
                            WarningKind::Other(message.into()),
                            Some(origin.clone()),
                        ));
                    }
                    extension.metadata.style = None;
                    if !matches!(&output, BlockStyleOutput::Block(builder) if builder.is_image()) {
                        extension.metadata.alt_source = None;
                    }
                    match output {
                        BlockStyleOutput::ParseChildren => {
                            *parse_children = true;
                            return Ok(true);
                        }
                        BlockStyleOutput::None => return Ok(false),
                        BlockStyleOutput::Block(builder) => builder,
                    }
                }
                Invocation::Macro(call) => {
                    let output =
                        self.process_macro(extension.processor, call, state, assignments, budget)?;
                    match output {
                        BlockMacroOutput::Block(builder) => builder,
                        BlockMacroOutput::None => return Ok(false),
                        BlockMacroOutput::Deferred => {
                            let placeholder = PlaceholderId(self.deferred.len());
                            extension.placeholder = Some(placeholder);
                            self.deferred.push(DeferredBlock {
                                placeholder,
                                invocation: call.to_owned_invocation(),
                                target: TargetId {
                                    document: self.identity().clone(),
                                    slot: placeholder.0,
                                },
                            });
                            return Ok(true);
                        }
                    }
                }
            };
            *block = builder
                .build_at_invocation(extension, state)
                .map_err(|error| error.at_invocation(extension.invocation.location()))?;
        }
        Ok(true)
    }
}

/// The registry dispatched to a processor this session does not hold. This is a
/// host failure, so it carries no processor error.
fn missing_processor(location: &crate::SourceLocation) -> Error {
    Error::extension(
        location.clone(),
        "processor is absent from the document session".into(),
    )
}

impl crate::grammar::SourceHandler for Session {
    fn construct<'a>(
        &mut self,
        block: &mut Block<'a>,
        state: &mut ParserState<'a>,
        budget: &Cell<usize>,
    ) -> Result<(bool, crate::grammar::SourceAssignments<'a>), Error> {
        let mut assignments = Vec::new();
        let keep = self.block(block, state, &mut assignments, budget)?;
        Ok((keep, assignments))
    }
}
