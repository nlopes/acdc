//! Self-referential wrappers returned by the public `parse_*` entry points.
//!
//! `ParseResult` pins the preprocessed source, the `bumpalo::Bump` arena
//! that backs parser-allocated strings, the `Document<'_>` AST that borrows
//! from both, and any warnings the parser produced — all bound together so
//! callers can hold the AST past the caller's input slice without any
//! `into_static()` copy. Drop releases the arena, source, and warnings in
//! one shot. `ParseInlineResult` plays the same role for standalone inline content.
//!
//! Consumers reach the AST via `.document()` or `.content()`; bumpalo never
//! appears in a public signature.

use std::{
    borrow::Cow,
    cell::RefCell,
    collections::HashMap,
    mem::take,
    ops::Deref,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, OnceLock},
};

use bumpalo::Bump;
use self_cell::MutBorrow;
use thread_local::ThreadLocal;

use crate::{
    Block, Document, InlineNode, Location, ParseTimings, SourceLocation, Warning, WarningKind,
    model::SourceRange, storage::Body, warning::WarningCollection,
};

#[derive(Debug, Default)]
pub(crate) struct SourceFiles {
    primary: Option<PathBuf>,
    included: HashMap<Vec<String>, PathBuf>,
}

impl SourceFiles {
    pub(crate) fn new(primary: Option<PathBuf>, ranges: &[SourceRange]) -> Self {
        let mut included = HashMap::new();
        for range in ranges {
            if !range.file_chain.is_empty()
                && let Some(file) = &range.file
                && !included.contains_key(range.file_chain.as_slice())
            {
                included.insert(range.file_chain.clone(), file.clone());
            }
        }
        Self { primary, included }
    }

    fn location(&self, location: &Location) -> SourceLocation {
        let file = match location
            .start
            .file
            .as_deref()
            .filter(|chain| !chain.is_empty())
        {
            Some(chain) => self.included.get(chain.as_slice()),
            None => self.primary.as_ref(),
        };
        SourceLocation::at_location(file.cloned(), location.clone())
    }

    fn duplicate_id_location(&self, location: &Location) -> SourceLocation {
        let mut source = self.location(location);
        // Parse-time diagnostics keep endpoint chains only for cross-file spans.
        if source.location.start.file == source.location.end.file {
            source.location.start.file = None;
            source.location.end.file = None;
        }
        source
    }
}

/// Owner-side of the self-referential parse cell: holds the preprocessed
/// source text and the arena that parser-allocated strings live in. The
/// AST dependent borrows from both fields simultaneously via their shared
/// owner lifetime.
pub(crate) struct OwnedInput {
    pub(crate) source: Box<str>,
    // The cell builder borrows the arena exactly once. MutBorrow keeps it
    // alive but prevents any later access, including through shared reads.
    arena: MutBorrow<Bump>,
    processed_source: OnceLock<Box<str>>,
    edits: OnceLock<Box<ThreadLocal<Bump>>>,
}

impl std::fmt::Debug for OwnedInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OwnedInput")
            .field("source", &self.source)
            .field("processed_source", &self.processed_source)
            .finish_non_exhaustive()
    }
}

impl OwnedInput {
    pub(crate) fn new(source: Box<str>) -> Self {
        // Most text borrows the source directly. Grow the arena only when
        // substitutions or other generated strings actually need storage.
        Self {
            source,
            arena: MutBorrow::new(Bump::new()),
            processed_source: OnceLock::new(),
            edits: OnceLock::new(),
        }
    }

    // Extension edits can still intern text between parsing and finish().
    // ThreadLocal lends a Bump only to its own thread, but owns the chunks
    // until the cell drops, even if the editing thread exits first. Ordinary
    // parses and reads never allocate this storage.
    pub(crate) fn edit_arena(&self) -> &Bump {
        self.edits.get_or_init(Box::default).get_or_default()
    }

    pub(crate) fn finish_source<'a>(&'a self, source: Cow<'a, str>) -> &'a str {
        match source {
            Cow::Borrowed(source) if std::ptr::eq(source, self.source.as_ref()) => &self.source,
            source @ (Cow::Borrowed(_) | Cow::Owned(_)) => self
                .processed_source
                .get_or_init(|| source.into_owned().into_boxed_str()),
        }
    }

    pub(crate) fn preprocessed_source(&self) -> &str {
        self.processed_source
            .get()
            .map_or(&self.source, AsRef::as_ref)
    }
}

#[cfg(test)]
mod source_storage_tests {
    #[test]
    fn ordered_pass_through_keeps_one_complete_source_buffer() -> Result<(), crate::Error> {
        for paragraphs in [100, 1000] {
            let input = "A *formatted* paragraph.\n\n".repeat(paragraphs);
            let parsed = crate::parse_with_source_handler(
                &input,
                &crate::Options::default(),
                None,
                Some(&mut ()),
            )?;
            let owner = parsed.cell.borrow_owner();
            assert!(owner.processed_source.get().is_none());
            assert!(std::ptr::eq(
                parsed.preprocessed_source(),
                owner.source.as_ref()
            ));
            assert!(owner.edits.get().is_none());
            let arena = parsed.cell.into_owner().arena.into_inner();
            assert!(arena.allocated_bytes() <= 8 * input.len() + 16_384);
        }
        Ok(())
    }
}

// `self_cell!`'s `dependent:` slot takes a bare identifier and expands it
// internally as `$Dependent<'a>`. Standalone inlines need a type alias.
type InlineAst<'a> = Vec<InlineNode<'a>>;

self_cell::self_cell! {
    struct ParsedDocumentCell {
        owner: OwnedInput,
        #[covariant]
        dependent: Document,
    }

    impl {Debug}
}

self_cell::self_cell! {
    struct ParsedInlineCell {
        owner: OwnedInput,
        #[covariant]
        dependent: InlineAst,
    }

    impl {Debug}
}

/// A conditional decision made while reading the source, before block parsing.
///
/// The result uses attributes at the directive and all enclosing conditions.
/// It describes this parse and does not change when an extension edits the document.
#[derive(Clone, Debug)]
pub struct ConditionalEvaluation {
    pub(crate) file: Option<Arc<PathBuf>>,
    pub(crate) start_line: usize,
    pub(crate) active: bool,
    pub(crate) inline: bool,
    pub(crate) end_line: Option<usize>,
}

impl ConditionalEvaluation {
    /// Original source file, absent for primary string or reader input.
    #[must_use]
    pub fn source_file(&self) -> Option<&Path> {
        self.file.as_deref().map(PathBuf::as_path)
    }

    /// One-based opening line in the original source.
    #[must_use]
    pub fn start_line(&self) -> usize {
        self.start_line
    }

    /// Whether the condition and all enclosing conditions selected its content.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Whether the directive contains its content on the opening line.
    #[must_use]
    pub fn is_inline(&self) -> bool {
        self.inline
    }

    /// One-based closing line in the same file, absent for inline or unclosed directives.
    #[must_use]
    pub fn end_line(&self) -> Option<usize> {
        self.end_line
    }
}

/// Owns a parsed document, its backing text, and non-fatal warnings.
///
/// Share a finished result between reader threads with [`Arc`].
/// A successful parse can contain recovered content. Check [`Self::source_recovery`]
/// when the application requires complete input, and [`Self::warnings`] for all diagnostics.
#[derive(Debug)]
#[must_use = "ignoring a ParseResult drops any warnings the parser produced"]
pub struct ParseResult {
    pub(crate) timings: Option<Box<ParseTimings>>,
    cell: ParsedDocumentCell,
    warnings: Vec<Warning>,
    source_recovery: Option<Box<Warning>>,
    source_files: SourceFiles,
    conditionals: Vec<ConditionalEvaluation>,
}

/// The document owned by an unfinished extension session. Shared reads can
/// borrow the result, but only the session can edit it. Finishing consumes
/// the wrapper even when the final body stays in node form.
#[derive(Debug)]
pub(crate) struct EditableDocument {
    result: ParseResult,
}

impl Deref for EditableDocument {
    type Target = ParseResult;

    fn deref(&self) -> &ParseResult {
        &self.result
    }
}

impl EditableDocument {
    pub(crate) fn new(parsed: ParseResult) -> Self {
        assert!(
            matches!(parsed.document_storage().blocks, Body::Nodes(_)),
            "extension sessions must start with editable blocks"
        );
        Self { result: parsed }
    }

    pub(crate) fn blocks(&self) -> &[Block<'_>] {
        self.document_storage().blocks.editable_nodes()
    }

    pub(crate) fn with_document_mut<R>(
        &mut self,
        edit: impl for<'a> FnOnce(&'a OwnedInput, &mut Document<'a>) -> R,
    ) -> R {
        self.result.cell.with_dependent_mut(edit)
    }

    pub(crate) fn finish(mut self) -> ParseResult {
        self.with_document_mut(|owner, document| {
            document.finish_edits(owner.preprocessed_source());
        });
        self.result
    }

    #[cfg(test)]
    pub(crate) fn into_unfinished(self) -> ParseResult {
        self.result
    }

    pub(crate) fn into_timings(self) -> Option<Box<ParseTimings>> {
        self.result.timings
    }

    pub(crate) fn set_timings(&mut self, timings: Box<ParseTimings>) {
        self.result.timings = Some(timings);
    }

    pub(crate) fn replace_reference_warnings(&mut self, warnings: Vec<Warning>) {
        self.result.warnings.retain(|warning| {
            !matches!(
                warning.kind,
                WarningKind::UnresolvedReference { .. } | WarningKind::DuplicateId { .. }
            )
        });
        let mut combined = WarningCollection::default();
        for warning in take(&mut self.result.warnings) {
            combined.push(warning);
        }
        for mut warning in warnings {
            if let WarningKind::DuplicateId { first, .. } = &mut warning.kind {
                **first = self.source_files.duplicate_id_location(&first.location);
                if let Some(source) = &mut warning.location {
                    *source = self.source_files.duplicate_id_location(&source.location);
                }
            } else if let Some(source) = &mut warning.location {
                *source = self.source_location(&source.location);
            }
            combined.push_unique_from(warning, 0);
        }
        self.result.warnings = combined.into_vec();
    }

    pub(crate) fn extension_warnings_mut(&mut self) -> &mut [Warning] {
        &mut self.result.warnings
    }

    pub(crate) fn append_extension_warnings(&mut self, warnings: Vec<Warning>) {
        let mut combined = WarningCollection::default();
        for warning in take(&mut self.result.warnings).into_iter().chain(warnings) {
            combined.push_unique_from(warning, 0);
        }
        self.result.warnings = combined.into_vec();
    }
}

impl ParseResult {
    /// Elapsed times when enabled with [`crate::OptionsBuilder::with_timings`]
    /// and supported by the host.
    #[must_use]
    pub fn timings(&self) -> Option<&ParseTimings> {
        self.timings.as_deref()
    }

    /// Build the document with its source map and collect warnings after construction.
    pub(crate) fn try_new<E>(
        owner: OwnedInput,
        warnings_handle: Rc<RefCell<WarningCollection>>,
        source_files: SourceFiles,
        conditionals: Vec<ConditionalEvaluation>,
        builder: impl for<'a> FnOnce(&'a OwnedInput, &'a Bump) -> Result<Document<'a>, E>,
    ) -> Result<Self, E> {
        let cell =
            ParsedDocumentCell::try_new(owner, |input| builder(input, input.arena.borrow_mut()))?;
        Ok(Self::from_cell(
            cell,
            warnings_handle,
            source_files,
            conditionals,
        ))
    }

    pub(crate) fn try_new_with_metadata<E>(
        owner: OwnedInput,
        warnings_handle: Rc<RefCell<WarningCollection>>,
        builder: impl for<'a> FnOnce(
            &'a OwnedInput,
            &'a Bump,
            &mut SourceFiles,
            &mut Vec<ConditionalEvaluation>,
        ) -> Result<Document<'a>, E>,
    ) -> Result<Self, E> {
        let mut source_files = SourceFiles::default();
        let mut conditionals = Vec::new();
        let cell = ParsedDocumentCell::try_new(owner, |owner| {
            builder(
                owner,
                owner.arena.borrow_mut(),
                &mut source_files,
                &mut conditionals,
            )
        })?;
        Ok(Self::from_cell(
            cell,
            warnings_handle,
            source_files,
            conditionals,
        ))
    }

    #[inline]
    fn from_cell(
        cell: ParsedDocumentCell,
        warnings_handle: Rc<RefCell<WarningCollection>>,
        source_files: SourceFiles,
        conditionals: Vec<ConditionalEvaluation>,
    ) -> Self {
        let warnings = recover_warnings(warnings_handle);
        let source_recovery = warnings
            .iter()
            .find(|warning| {
                matches!(
                    warning.kind,
                    WarningKind::ConditionalError { .. }
                        | WarningKind::ContentRecovery { .. }
                        | WarningKind::IncludeSource { .. }
                        | WarningKind::UnsupportedCounter { .. }
                        | WarningKind::UnterminatedDelimitedBlock { .. }
                        | WarningKind::UnterminatedTable { .. }
                        | WarningKind::TableUnknownFormat { .. }
                        | WarningKind::TableIncompleteRow
                        | WarningKind::TableCellOverflow { .. }
                        | WarningKind::TableColumnCount { .. }
                )
            })
            .map(|warning| Box::new(Warning::new(warning.kind.clone(), warning.location.clone())));
        Self {
            timings: None,
            cell,
            warnings,
            source_recovery,
            source_files,
            conditionals,
        }
    }

    /// Read the document through typed handles and iterators.
    ///
    /// The document cannot outlive this parse result:
    ///
    /// ```compile_fail,E0597
    /// use acdc_parser::{Options, parse};
    ///
    /// let document = {
    ///     let parsed = parse("A paragraph.", &Options::default()).unwrap();
    ///     parsed.document()
    /// };
    /// println!("{}", document.blocks().count());
    /// ```
    #[must_use]
    pub fn document(&self) -> crate::ast::DocumentRef<'_> {
        crate::ast::DocumentRef::from(self.cell.borrow_dependent())
    }

    pub(crate) fn document_storage(&self) -> &Document<'_> {
        self.cell.borrow_dependent()
    }

    /// Borrow the preprocessed source the AST was parsed from.
    ///
    /// Draft retains ordinary lines, including comments and document entries.
    /// Asciidoctor mode retains adjacent `//` lines outside buffered tables. Use
    /// [`ParagraphRef::source_text`](crate::ast::ParagraphRef::source_text)
    /// for the paragraph body before inline substitutions.
    #[must_use]
    pub fn preprocessed_source(&self) -> &str {
        self.cell.borrow_owner().preprocessed_source()
    }

    /// Resolve a location from this result's AST to its original source file and position.
    ///
    /// Includes use the file resolved during preprocessing, even when selection
    /// or indentation changed the parsed text. A span crossing files is anchored
    /// in the file containing its start. Unknown include chains have no file.
    #[must_use]
    pub fn source_location(&self, location: &Location) -> SourceLocation {
        self.source_files.location(location)
    }

    /// Resolve a location from this parse to its original file and position.
    ///
    /// This has the same source-mapping rules as [`Self::source_location`] and
    /// returns an owned location, which may copy its file path.
    #[must_use]
    pub fn resolve_location(&self, location: crate::ast::LocationRef<'_>) -> SourceLocation {
        self.source_location(&location.into())
    }

    /// Conditional decisions in preprocessing order, including selected include sources.
    ///
    /// Each decision retains original file and line numbers, including directives
    /// whose content was omitted. These records describe the parsed source and
    /// remain separate from authored AST content.
    pub fn conditionals(&self) -> impl ExactSizeIterator<Item = &ConditionalEvaluation> {
        self.conditionals.iter()
    }

    /// Borrow the collected warnings.
    #[must_use]
    pub fn warnings(&self) -> &[Warning] {
        &self.warnings
    }

    /// The first warning for recovered source content or structure, when present.
    ///
    /// This includes omitted content, ignored substitutions, and unmatched block
    /// boundaries, but excludes presentation warnings. It remains available after
    /// [`Self::take_warnings`].
    #[must_use]
    pub fn source_recovery(&self) -> Option<&Warning> {
        self.source_recovery.as_deref()
    }

    /// Take the warnings, leaving [`Self::warnings`] empty.
    ///
    /// The document and [`Self::source_recovery`] remain available.
    pub fn take_warnings(&mut self) -> Vec<Warning> {
        take(&mut self.warnings)
    }
}

/// Inline content and its source text, with any nonfatal warnings.
///
/// Share a finished result between reader threads with [`Arc`].
/// Read content through [`Self::content`]. The backing slice is private:
///
/// ```compile_fail,E0624
/// use acdc_parser::{Options, parse_inline};
/// let parsed = parse_inline("Text", &Options::default()).unwrap();
/// let _ = parsed.inlines();
/// ```
#[derive(Debug)]
#[must_use = "ignoring a ParseInlineResult drops any warnings the parser produced"]
pub struct ParseInlineResult {
    pub(crate) timings: Option<Box<ParseTimings>>,
    cell: ParsedInlineCell,
    warnings: Vec<Warning>,
}

impl ParseInlineResult {
    /// Elapsed times when enabled with [`crate::OptionsBuilder::with_timings`]
    /// and supported by the host.
    #[must_use]
    pub fn timings(&self) -> Option<&ParseTimings> {
        self.timings.as_deref()
    }

    /// Internal constructor. Counterpart to [`ParseResult::try_new`].
    pub(crate) fn try_new<E>(
        owner: OwnedInput,
        warnings_handle: Rc<RefCell<WarningCollection>>,
        builder: impl for<'a> FnOnce(&'a OwnedInput, &'a Bump) -> Result<Vec<InlineNode<'a>>, E>,
    ) -> Result<Self, E> {
        let cell =
            ParsedInlineCell::try_new(owner, |input| builder(input, input.arena.borrow_mut()))?;
        Ok(Self {
            timings: None,
            cell,
            warnings: recover_warnings(warnings_handle),
        })
    }

    /// Build inline content with recoverable diagnostics.
    /// Used by [`crate::parse_inline_formatting`].
    pub(crate) fn from_infallible(
        owner: OwnedInput,
        builder: impl for<'a> FnOnce(&'a OwnedInput, &'a Bump) -> (Vec<InlineNode<'a>>, Vec<Warning>),
    ) -> Self {
        let mut warnings = Vec::new();
        let cell = ParsedInlineCell::new(owner, |input| {
            let (nodes, collected) = builder(input, input.arena.borrow_mut());
            warnings = collected;
            nodes
        });
        Self {
            timings: None,
            cell,
            warnings,
        }
    }

    /// Borrow the inline-node slice.
    #[must_use]
    pub(crate) fn inlines(&self) -> &[InlineNode<'_>] {
        self.cell.borrow_dependent()
    }

    /// Borrow the preprocessed source the nodes were parsed from.
    #[must_use]
    pub fn preprocessed_source(&self) -> &str {
        &self.cell.borrow_owner().source
    }

    /// Borrow the collected warnings.
    #[must_use]
    pub fn warnings(&self) -> &[Warning] {
        &self.warnings
    }

    /// Take the warnings out of this result, leaving an empty slice
    /// behind. See [`ParseResult::take_warnings`].
    pub fn take_warnings(&mut self) -> Vec<Warning> {
        take(&mut self.warnings)
    }
}

/// Unwrap the `Rc` the `ParserState` shared with the outer scope. The
/// state is dropped before `try_new`'s builder returns, so the outer
/// clone is normally unique and `try_unwrap` succeeds. If any other clone
/// lingers (e.g. a future code path keeps one alive), we fall back to
/// draining through the `RefCell` rather than losing the warnings.
fn recover_warnings(handle: Rc<RefCell<WarningCollection>>) -> Vec<Warning> {
    Rc::try_unwrap(handle)
        .map_or_else(
            |shared| take(&mut *shared.borrow_mut()),
            RefCell::into_inner,
        )
        .into_vec()
}
