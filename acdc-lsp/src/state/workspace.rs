//! Workspace-level state management

use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{Arc, PoisonError, RwLock},
};

use acdc_parser::{Location, Options, SourceLocation, parse};
use dashmap::{DashMap, mapref::one::Ref};

use tower_lsp_server::ls_types::{Diagnostic, Uri};

#[cfg(test)]
use crate::config::AnalysisBackend;
use crate::{
    capabilities::{
        definition, diagnostics, media,
        workspace_symbols::{IndexedSymbol, extract_workspace_symbols},
    },
    config::{AnalysisConfiguration, ParserProfiles, ServerOptions},
    convert::{file_path_to_uri, location_to_utf16_range, source_uri},
    limits::{MAX_INDEXABLE_FILE_BYTES, read_bounded},
    state::{DocumentState, document::ParsedText},
};

mod includes;

fn source_coordinates(location: &Location) -> ((u32, u32), (u32, u32)) {
    (
        (location.start.line, location.start.column),
        (location.end.line, location.end.column),
    )
}

/// Workspace-level state management
pub(crate) struct Workspace {
    /// Open documents: URI -> `DocumentState`
    documents: DashMap<Uri, DocumentState>,
    /// Each entry keeps the document that indexed it and the anchor's source.
    /// Several documents can index the same included anchor.
    anchor_index: DashMap<String, Vec<(Uri, SourceLocation)>>,
    /// Cached symbols for non-open files (populated by workspace scan)
    symbol_index: DashMap<Uri, Vec<IndexedSymbol>>,
    /// Resolved include paths attempted by each open document, including missing files.
    include_dependencies: DashMap<Uri, HashSet<PathBuf>>,
    /// Resource-scoped analysis configuration.
    analysis_configuration: RwLock<AnalysisConfiguration>,
    /// Prebuilt parser options for each backend and compatibility mode.
    parser_profiles: ParserProfiles,
}

/// Result of applying a runtime analysis configuration change.
pub(crate) struct Reconfiguration {
    pub(crate) changed: bool,
    pub(crate) diagnostic_uris: Vec<Uri>,
}

impl Workspace {
    /// Create a new workspace
    #[must_use]
    pub(crate) fn new() -> Self {
        Self {
            documents: DashMap::new(),
            anchor_index: DashMap::new(),
            symbol_index: DashMap::new(),
            include_dependencies: DashMap::new(),
            analysis_configuration: RwLock::new(AnalysisConfiguration::default()),
            parser_profiles: ParserProfiles::new(),
        }
    }

    /// Set the initialization fallback and initial workspace roots.
    pub(crate) fn initialize_analysis(&self, settings: ServerOptions, roots: Vec<Uri>) {
        let mut configuration = self
            .analysis_configuration
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        *configuration = AnalysisConfiguration::new(settings, roots);
    }

    /// Return a snapshot of the current analysis configuration.
    #[must_use]
    pub(crate) fn analysis_configuration(&self) -> AnalysisConfiguration {
        self.analysis_configuration
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Return the configured workspace roots.
    #[must_use]
    fn workspace_roots(&self) -> Vec<Uri> {
        self.analysis_configuration
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .roots()
    }

    /// Apply configuration and refresh diagnostics against the final indexes.
    /// Reparse open documents only when their effective settings change.
    pub(crate) fn apply_analysis_configuration(
        &self,
        configuration: &AnalysisConfiguration,
    ) -> Reconfiguration {
        let previous = self.analysis_configuration();
        if previous == *configuration {
            return Reconfiguration {
                changed: false,
                diagnostic_uris: Vec::new(),
            };
        }

        let open_documents: Vec<(Uri, String, i32)> = self
            .documents
            .iter()
            .filter(|entry| {
                previous.settings_for(entry.key()) != configuration.settings_for(entry.key())
            })
            .map(|entry| {
                (
                    entry.key().clone(),
                    entry.value().text().to_owned(),
                    entry.value().version,
                )
            })
            .collect();
        let indexed_documents: Vec<Uri> = self
            .symbol_index
            .iter()
            .map(|entry| entry.key().clone())
            .collect();
        let previous_roots = previous.roots();
        let added_roots: Vec<Uri> = configuration
            .roots()
            .into_iter()
            .filter(|root| !previous_roots.contains(root))
            .collect();

        *self
            .analysis_configuration
            .write()
            .unwrap_or_else(PoisonError::into_inner) = configuration.clone();

        for uri in indexed_documents {
            if !configuration.contains(&uri) {
                self.symbol_index.remove(&uri);
            } else if previous.settings_for(&uri) != configuration.settings_for(&uri) {
                self.reindex_file_from_disk(&uri);
            }
        }

        let mut diagnostic_uris = Vec::new();
        // A reference can depend on a document parsed later in this batch.
        // Replace all changed anchors before checking any references.
        for (uri, text, version) in open_documents {
            diagnostic_uris.extend(self.index_with_includes(uri, text, version));
        }
        self.scan_roots(&added_roots);

        // Unchanged documents can refer to anchors that the new settings hide
        // or exposes. Check every open document without reparsing its source.
        let uris: Vec<_> = self
            .documents
            .iter()
            .map(|entry| entry.key().clone())
            .collect();
        for uri in uris {
            diagnostic_uris.extend(self.refresh_document_diagnostics(&uri));
        }
        diagnostic_uris.sort_by(|a, b| a.as_str().cmp(b.as_str()));
        diagnostic_uris.dedup();

        Reconfiguration {
            changed: true,
            diagnostic_uris,
        }
    }

    fn settings_for(&self, uri: &Uri) -> ServerOptions {
        self.analysis_configuration
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .settings_for(uri)
    }

    /// Return resource-scoped parser options with include loading disabled.
    pub(crate) fn parser_options_for(&self, uri: &Uri) -> &Options {
        self.parser_profiles.get(self.settings_for(uri))
    }

    /// Update document state and return files whose diagnostics must be published.
    pub(crate) fn update_document(&self, uri: Uri, text: String, version: i32) -> Vec<Uri> {
        let changed = [uri.clone()];
        let mut affected = self.update_with_includes(uri, text, version);
        affected.extend(self.refresh_include_dependents(&changed, changed.first()));
        affected.sort_by(|a, b| a.as_str().cmp(b.as_str()));
        affected.dedup();
        affected
    }

    #[cfg(test)]
    fn update_document_with_options(
        &self,
        uri: Uri,
        text: String,
        version: i32,
        options: &acdc_parser::Options,
    ) -> Vec<Uri> {
        let diagnostic_uri = uri.clone();
        let state = Self::parse_and_index(Arc::new(text), version, options);
        let mut affected = self.index_document(uri, state);
        affected.extend(self.refresh_document_diagnostics(&diagnostic_uri));
        affected
    }

    fn index_document(&self, uri: Uri, state: DocumentState) -> Vec<Uri> {
        let mut affected = self
            .documents
            .get(&uri)
            .map_or_else(Vec::new, |state| state.diagnostic_uris(&uri));
        // Remove from symbol_index — live AST takes over
        self.symbol_index.remove(&uri);

        // Remove old anchors for this URI from the global index
        self.remove_anchors_for_uri(&uri);

        // Keep all declarations; the per-document lookup selects one per ID.
        if let Some(ast) = state.ast() {
            for id in crate::capabilities::identity::occurrences(ast.document()) {
                self.anchor_index
                    .entry(id.id.to_owned())
                    .or_default()
                    .push((uri.clone(), ast.source_location(&id.location)));
            }
        }

        affected.extend(state.diagnostic_uris(&uri));
        affected.sort_by(|a, b| a.as_str().cmp(b.as_str()));
        affected.dedup();

        self.documents.insert(uri, state);
        affected
    }

    fn refresh_document_diagnostics(&self, uri: &Uri) -> Vec<Uri> {
        // Reference lookup must not run while a document-map lock is held.
        let Some((_, mut state)) = self.documents.remove(uri) else {
            return Vec::new();
        };
        let mut affected = state.diagnostic_uris(uri);
        self.compute_diagnostics(uri, &mut state);
        affected.extend(state.diagnostic_uris(uri));
        self.documents.insert(uri.clone(), state);
        affected
    }

    fn push_diagnostic(
        &self,
        state: &mut DocumentState,
        document_uri: &Uri,
        source: Option<SourceLocation>,
        message: diagnostics::DiagnosticMessage,
    ) {
        let (uri, range) = if let Some(mut source) = source {
            // A span across files can only mark its start in one document.
            let point = source.location.start.file != source.location.end.file;
            if point {
                source.location.end = source.location.start.clone();
                source.location.end.column = source.location.end.column.saturating_sub(1);
            }
            let Some(uri) = source_uri(document_uri, &source) else {
                return;
            };
            let range = if &uri == document_uri {
                location_to_utf16_range(state.text(), &source.location)
            } else {
                self.lsp_location(&uri, &source.location)
                    .map(|location| location.range)
            };
            let Some(range) = range else {
                return;
            };
            (uri, range)
        } else {
            (
                document_uri.clone(),
                tower_lsp_server::ls_types::Range::default(),
            )
        };
        let diagnostic = message.into_diagnostic(range);
        if &uri == document_uri {
            state.diagnostics.push(diagnostic);
        } else {
            state
                .included_diagnostics
                .entry(uri)
                .or_default()
                .push(diagnostic);
        }
    }

    fn compute_diagnostics(&self, uri: &Uri, state: &mut DocumentState) {
        state.diagnostics.clear();
        state.included_diagnostics.clear();
        for (source, diagnostic) in state.parse_diagnostics.clone() {
            self.push_diagnostic(state, uri, source, diagnostic);
        }
        // Compute diagnostics with workspace context for cross-file xref validation
        let cross_file_resolver = |source_uri: &Uri, parsed: &crate::state::XrefTarget| -> bool {
            // Check global anchor index first (open documents)
            if let Some(anchor_id) = &parsed.anchor
                && self.anchor_index.contains_key(anchor_id.as_str())
            {
                return true;
            }
            // Try resolving the file and checking on disk
            if let Some(file_path) = &parsed.file
                && let Some(target_uri) =
                    crate::convert::resolve_relative_uri(source_uri, file_path)
            {
                if let Some(anchor_id) = &parsed.anchor {
                    // An open buffer is authoritative even when it has no anchor.
                    if target_uri == *uri || self.has_document(&target_uri) {
                        return false;
                    }
                    return self
                        .find_anchor_in_file_on_disk(&target_uri, anchor_id)
                        .is_some();
                }
                // File-only reference (no anchor) — just check file exists
                return target_uri.to_file_path().is_some_and(|p| p.exists());
            }
            false
        };
        let mut source_diagnostics = Vec::new();
        for (target, source) in &state.xrefs {
            let Some(source_uri) = source_uri(uri, source) else {
                continue;
            };
            let resolver =
                |parsed: &crate::state::XrefTarget| cross_file_resolver(&source_uri, parsed);
            for diagnostic in diagnostics::compute_warnings(
                &state.anchors,
                std::slice::from_ref(target),
                Some(&resolver),
            ) {
                source_diagnostics.push((source.clone(), diagnostic));
            }
        }

        for (media, source) in &state.media_sources {
            if let Some(source_uri) = source_uri(uri, source)
                && let Some(path) = source_uri.to_file_path()
                && let Some(directory) = path.parent()
            {
                for diagnostic in diagnostics::compute_link_diagnostics(
                    std::slice::from_ref(media),
                    &[],
                    directory,
                    None,
                ) {
                    source_diagnostics.push((source.clone(), diagnostic));
                }
            }
        }

        // When a provider is active, parser warnings account for buffers,
        // attributes, optional targets, and inactive conditional branches.
        if state.check_raw_includes
            && let Some(doc_path) = uri.to_file_path()
            && let Some(doc_dir) = doc_path.parent()
        {
            for (target, location) in &state.includes {
                for diagnostic in diagnostics::compute_link_diagnostics(
                    &[],
                    std::slice::from_ref(target),
                    doc_dir,
                    None,
                ) {
                    source_diagnostics.push((
                        SourceLocation::at_location(None, location.clone()),
                        diagnostic,
                    ));
                }
            }
        }

        let conditional_diags =
            diagnostics::compute_conditional_diagnostics(&state.conditionals, state.text());
        state.diagnostics.extend(conditional_diags);

        // Compute section level diagnostics (skipped heading levels)
        if let Some(ast) = state.ast() {
            source_diagnostics.extend(
                diagnostics::compute_section_level_diagnostics(ast.document())
                    .into_iter()
                    .map(|(location, diagnostic)| (ast.source_location(&location), diagnostic)),
            );
        }
        for (source, diagnostic) in source_diagnostics {
            self.push_diagnostic(state, uri, Some(source), diagnostic);
        }
    }

    /// Get a reference to a document's state
    #[must_use]
    pub(crate) fn get_document(&self, uri: &Uri) -> Option<Ref<'_, Uri, DocumentState>> {
        self.documents.get(uri)
    }

    /// Read editor text when open, or a bounded disk file when closed.
    pub(crate) fn with_document_text<T>(
        &self,
        uri: &Uri,
        read: impl FnOnce(&str) -> T,
    ) -> Option<T> {
        if let Some(document) = self.documents.get(uri) {
            return Some(read(document.text()));
        }
        let path = includes::file_path(uri)?;
        let text = read_bounded(&path)?;
        Some(read(&text))
    }

    /// Convert a resolved physical-file location using editor text or bounded disk text.
    /// Spans need known text in one source file.
    pub(crate) fn lsp_location(
        &self,
        uri: &Uri,
        location: &Location,
    ) -> Option<tower_lsp_server::ls_types::Location> {
        if location.start.file != location.end.file {
            return None;
        }
        // File-only link targets carry a start position but no end position.
        let range = if location.start.line == 1
            && location.start.column == 1
            && location.end.line == 0
            && location.end.column == 0
        {
            tower_lsp_server::ls_types::Range::default()
        } else {
            self.with_document_text(uri, |text| location_to_utf16_range(text, location))??
        };
        Some(tower_lsp_server::ls_types::Location {
            uri: uri.clone(),
            range,
        })
    }

    /// Remove a document and return files whose diagnostics must be published again.
    pub(crate) fn remove_document(&self, uri: &Uri) -> Vec<Uri> {
        self.remove_anchors_for_uri(uri);
        self.include_dependencies.remove(uri);
        let mut affected = self.documents.remove(uri).map_or_else(
            || vec![uri.clone()],
            |(_, state)| state.diagnostic_uris(uri),
        );
        // Re-index from disk for workspace symbols
        self.reindex_file_from_disk(uri);
        affected.extend(self.refresh_include_dependents(std::slice::from_ref(uri), None));
        affected.sort_by(|a, b| a.as_str().cmp(b.as_str()));
        affected.dedup();
        affected
    }

    /// Collect current diagnostics for one physical file across all open documents.
    pub(crate) fn diagnostics_for(&self, uri: &Uri) -> (Vec<Diagnostic>, Option<i32>) {
        let mut diagnostics = Vec::new();
        let mut version = None;
        for entry in &self.documents {
            let state = entry.value();
            let items = if entry.key() == uri {
                version = Some(state.version);
                Some(&state.diagnostics)
            } else {
                state.included_diagnostics.get(uri)
            };
            if let Some(items) = items {
                for item in items {
                    if !diagnostics.contains(item) {
                        diagnostics.push(item.clone());
                    }
                }
            }
        }
        (diagnostics, version)
    }

    /// Find an anchor across all open documents
    #[must_use]
    pub(crate) fn find_anchor_globally(&self, anchor_id: &str) -> Vec<(Uri, Location)> {
        let mut result = Vec::new();
        if let Some(entries) = self.anchor_index.get(anchor_id) {
            for (owner, source) in entries.value() {
                let Some(uri) = source_uri(owner, source) else {
                    continue;
                };
                if !result.iter().any(|(existing_uri, location)| {
                    existing_uri == &uri
                        && source_coordinates(location) == source_coordinates(&source.location)
                }) {
                    result.push((uri, source.location.clone()));
                }
            }
        }
        result
    }

    /// Find an anchor in a specific document (open or on-disk)
    ///
    /// First checks open documents. If the document isn't open, attempts to read
    /// and parse the file from disk to resolve the anchor.
    #[must_use]
    pub(crate) fn find_anchor_in_document(
        &self,
        uri: &Uri,
        anchor_id: &str,
    ) -> Option<(Uri, Location)> {
        // Check open documents first
        if let Some(doc) = self.documents.get(uri) {
            let source = doc.anchors.get(anchor_id)?;
            return Some((source_uri(uri, source)?, source.location.clone()));
        }

        // Try reading from disk if not open
        self.find_anchor_in_file_on_disk(uri, anchor_id)
            .map(|location| (uri.clone(), location))
    }

    /// Read a file from disk and search for an anchor without indexing it
    fn find_anchor_in_file_on_disk(&self, uri: &Uri, anchor_id: &str) -> Option<Location> {
        let path = uri.to_file_path()?;
        tracing::info!(?path, anchor_id, "reading file from disk for anchor lookup");
        let text = read_bounded(path.as_ref())?;
        let parsed = parse(&text, self.parser_options_for(uri)).ok()?;
        let anchors = definition::collect_anchors(parsed.document());
        let result = anchors.get(anchor_id).cloned();
        tracing::info!(
            ?path,
            anchor_id,
            found = result.is_some(),
            all_anchors = ?anchors.keys().collect::<Vec<_>>(),
            "disk anchor lookup result"
        );
        result
    }

    /// Get all anchors across all open documents (for completion)
    #[must_use]
    pub(crate) fn all_anchors(&self) -> Vec<(String, Uri)> {
        let mut result = Vec::new();
        for entry in &self.anchor_index {
            for (owner, source) in entry.value() {
                if let Some(uri) = source_uri(owner, source) {
                    let anchor = (entry.key().clone(), uri);
                    if !result.contains(&anchor) {
                        result.push(anchor);
                    }
                }
            }
        }
        result
    }

    /// Scan workspace roots for `AsciiDoc` files and populate the symbol index.
    pub(crate) fn scan_workspace_files(&self) {
        let roots = self.workspace_roots();
        self.scan_roots(&roots);
    }

    fn scan_roots(&self, roots: &[Uri]) {
        let files = discover_adoc_files(roots);

        for path in files {
            let Some(uri) = file_path_to_uri(&path) else {
                continue;
            };
            // Skip files that are already open in the editor
            if self.documents.contains_key(&uri) || self.symbol_index.contains_key(&uri) {
                continue;
            }
            if let Some(text) = read_bounded(&path)
                && let Ok(parsed) = parse(&text, self.parser_options_for(&uri))
            {
                let symbols = extract_workspace_symbols(parsed.document());
                self.symbol_index.insert(uri, symbols);
            }
        }
    }

    /// Number of files in the symbol index
    #[must_use]
    pub(crate) fn symbol_index_len(&self) -> usize {
        self.symbol_index.len()
    }

    /// Query workspace symbols across all documents (open + indexed).
    ///
    /// Returns `(Uri, IndexedSymbol)` pairs matching the query. Empty query
    /// returns all symbols. Matching is case-insensitive substring.
    #[must_use]
    pub(crate) fn query_workspace_symbols(&self, query: &str) -> Vec<(Uri, IndexedSymbol)> {
        let query_lower = query.to_lowercase();
        let mut results = Vec::new();

        // Symbols from open documents (live AST)
        for entry in &self.documents {
            let uri = entry.key();
            if let Some(ast) = entry.value().ast() {
                let symbols = extract_workspace_symbols(ast.document());
                for symbol in symbols {
                    if (query.is_empty() || symbol.name.to_lowercase().contains(&query_lower))
                        && let Some(source_uri) =
                            source_uri(uri, &ast.source_location(&symbol.location))
                    {
                        results.push((source_uri, symbol));
                    }
                }
            }
        }

        // Symbols from indexed (non-open) files
        for entry in &self.symbol_index {
            let uri = entry.key();
            for symbol in entry.value() {
                if query.is_empty() || symbol.name.to_lowercase().contains(&query_lower) {
                    results.push((uri.clone(), symbol.clone()));
                }
            }
        }

        let mut seen = HashMap::<_, Vec<_>>::new();
        results.retain(|(uri, symbol)| {
            let kinds = seen
                .entry((
                    uri.clone(),
                    symbol.name.clone(),
                    source_coordinates(&symbol.location),
                ))
                .or_default();
            if kinds.contains(&symbol.kind) {
                return false;
            }
            kinds.push(symbol.kind);
            true
        });
        results
    }

    /// Check if a document is currently open
    #[must_use]
    pub(crate) fn has_document(&self, uri: &Uri) -> bool {
        self.documents.contains_key(uri)
    }

    /// Rename a document's URI in all workspace indexes.
    ///
    /// Called after a file rename to keep internal state consistent.
    pub(crate) fn rename_document_uri(&self, old_uri: &Uri, new_uri: &Uri) -> Vec<Uri> {
        self.remove_anchors_for_uri(old_uri);
        self.include_dependencies.remove(old_uri);
        self.symbol_index.remove(old_uri);
        let mut affected = vec![old_uri.clone()];
        if let Some((_, state)) = self.documents.remove(old_uri) {
            affected.extend(state.diagnostic_uris(old_uri));
            affected.extend(self.update_with_includes(
                new_uri.clone(),
                state.text().to_owned(),
                state.version,
            ));
        } else {
            self.reindex_file_from_disk(new_uri);
        }
        affected
    }

    /// Discover all `AsciiDoc` files in the workspace roots.
    #[must_use]
    pub(crate) fn discover_workspace_files(&self) -> Vec<PathBuf> {
        let roots = self.workspace_roots();
        discover_adoc_files(&roots)
    }

    fn reindex_file_from_disk(&self, uri: &Uri) {
        self.symbol_index.remove(uri);
        if let Some(path) = includes::file_path(uri)
            && self.analysis_configuration().contains(uri)
            && let Some(text) = read_bounded(path.as_ref())
            && let Ok(parsed) = parse(&text, self.parser_options_for(uri))
        {
            let symbols = extract_workspace_symbols(parsed.document());
            self.symbol_index.insert(uri.clone(), symbols);
        }
    }

    /// Iterate over all open documents
    pub(crate) fn for_each_document<F>(&self, mut f: F)
    where
        F: FnMut(&Uri, &DocumentState),
    {
        for entry in &self.documents {
            f(entry.key(), entry.value());
        }
    }

    /// Remove all anchor entries for a given URI from the global index
    fn remove_anchors_for_uri(&self, uri: &Uri) {
        // Collect keys to remove empty entries afterward
        let mut empty_keys = Vec::new();

        for mut entry in self.anchor_index.iter_mut() {
            entry.value_mut().retain(|(u, _)| u != uri);
            if entry.value().is_empty() {
                empty_keys.push(entry.key().clone());
            }
        }

        for key in empty_keys {
            // Only remove if still empty (no race with concurrent insert)
            self.anchor_index.remove_if(&key, |_, v| v.is_empty());
        }
    }

    fn oversized_document_message(bytes: usize) -> diagnostics::DiagnosticMessage {
        let mib = u64::try_from(bytes).unwrap_or(u64::MAX) / (1024 * 1024);
        let limit_mib = MAX_INDEXABLE_FILE_BYTES / (1024 * 1024);
        diagnostics::DiagnosticMessage::new(
            format!(
                "Document is {mib} MiB (above the acdc-lsp indexing limit of {limit_mib} MiB); navigation and workspace features are disabled for this file."
            ),
            tower_lsp_server::ls_types::DiagnosticSeverity::INFORMATION,
        )
    }

    /// Parse document and extract all navigation data
    fn parse_and_index(
        text: Arc<String>,
        version: i32,
        options: &acdc_parser::Options,
    ) -> DocumentState {
        let mut anchors: HashMap<String, SourceLocation> = HashMap::new();
        let mut xrefs: Vec<(String, SourceLocation)> = Vec::new();
        let mut media_sources = Vec::new();
        let mut parse_diagnostics = Vec::new();
        let mut conditionals = None;

        // Skip parsing oversized open documents: the parser arena pre-sizes
        // to input length, so a 1 GB file would balloon RSS. Raw-text scans
        // below still run; the diagnostic tells the user why the rest is silent.
        let parsed = if u64::try_from(text.len()).unwrap_or(u64::MAX) > MAX_INDEXABLE_FILE_BYTES {
            tracing::warn!(
                bytes = text.len(),
                limit = MAX_INDEXABLE_FILE_BYTES,
                "document exceeds LSP indexing size limit; skipping parse"
            );
            parse_diagnostics.push((None, Self::oversized_document_message(text.len())));
            ParsedText::from_source(text)
        } else {
            match parse(&text, options) {
                Ok(mut parse_result) => {
                    {
                        let doc = parse_result.document();
                        anchors = definition::collect_anchors(doc)
                            .into_iter()
                            .map(|(id, location)| (id, parse_result.source_location(&location)))
                            .collect();
                        xrefs = definition::collect_xrefs(doc)
                            .into_iter()
                            .map(|(id, location)| (id, parse_result.source_location(&location)))
                            .collect();
                        media_sources = media::collect_media_sources(doc)
                            .into_iter()
                            .map(|(source, location)| {
                                (source, parse_result.source_location(&location))
                            })
                            .collect();
                        conditionals = Some(crate::state::document::evaluated_conditionals(
                            &text,
                            &parse_result,
                        ));
                    }
                    // Keep the diagnostics separate from the shared parse.
                    for warning in parse_result.take_warnings() {
                        parse_diagnostics.push((
                            warning.source_location().cloned(),
                            diagnostics::warning_message(&warning),
                        ));
                    }
                    ParsedText::from_parsed(text, parse_result)
                }
                Err(error) => {
                    parse_diagnostics.push((
                        error.location().cloned(),
                        diagnostics::error_message(&error),
                    ));
                    ParsedText::from_source(text)
                }
            }
        };

        let raw_text = parsed.text();
        let definitions = crate::state::document::extract_attribute_defs(raw_text);
        let references =
            crate::state::document::extract_attribute_refs(raw_text, options.compatibility_mode());
        let raw_includes = crate::state::document::extract_includes(raw_text);
        let raw_conditionals = conditionals.unwrap_or_else(|| {
            crate::state::document::extract_conditionals(
                raw_text,
                options.document_attributes().into(),
            )
        });

        DocumentState {
            parsed,
            #[cfg(feature = "preview-pdf")]
            pdf_mode: None,
            version,
            diagnostics: Vec::new(),
            included_diagnostics: HashMap::new(),
            parse_diagnostics,
            check_raw_includes: matches!(
                options.include_loader(),
                acdc_parser::IncludeLoader::Disabled
            ),
            anchors,
            xrefs,
            includes: raw_includes,
            attribute_refs: references,
            attribute_defs: definitions,
            media_sources,
            conditionals: raw_conditionals,
        }
    }
}

/// Directories to skip during file discovery
const SKIP_DIRS: &[&str] = &[".git", ".svn", ".hg", "target", "node_modules", ".build"];

/// File extensions recognized as `AsciiDoc`
const ADOC_EXTENSIONS: &[&str] = &["adoc", "asciidoc", "asc"];

/// Discover all `AsciiDoc` files under the given workspace roots.
///
/// Walks directories recursively using `std::fs`, skipping hidden directories
/// and common build/dependency directories.
fn discover_adoc_files(roots: &[Uri]) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for root in roots {
        if let Some(path) = root.to_file_path() {
            walk_directory(path.as_ref(), &mut files);
        }
    }
    files
}

fn walk_directory(dir: &std::path::Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if name_str.starts_with('.') || SKIP_DIRS.contains(&name_str.as_ref()) {
                continue;
            }
            walk_directory(&path, files);
        } else if let Some(ext) = path.extension()
            && ADOC_EXTENSIONS.contains(&ext.to_string_lossy().as_ref())
        {
            files.push(path);
        }
    }
}

impl Default for Workspace {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod document_features;

#[cfg(test)]
mod source_locations;

#[cfg(test)]
mod reconfiguration;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::RootConfiguration;
    use std::{env::temp_dir, error::Error, fs::remove_dir_all};

    #[test]
    fn test_anchor_index_updated_on_document_change() -> Result<(), Box<dyn Error>> {
        let workspace = Workspace::new();
        let uri = "file:///test.adoc".parse::<Uri>()?;

        let content = "[[my-anchor]]\n== My Section\n\nSome content.\n";
        workspace.update_document(uri.clone(), content.to_string(), 1);

        let anchors = workspace.find_anchor_globally("my-anchor");
        assert_eq!(anchors.len(), 1);
        assert_eq!(anchors.first().map(|(u, _)| u), Some(&uri));
        Ok(())
    }

    #[test]
    fn test_anchor_index_cleaned_on_document_remove() -> Result<(), Box<dyn Error>> {
        let workspace = Workspace::new();
        let uri = "file:///test.adoc".parse::<Uri>()?;

        let content = "[[my-anchor]]\n== My Section\n\nContent.\n";
        workspace.update_document(uri.clone(), content.to_string(), 1);

        assert_ne!(workspace.find_anchor_globally("my-anchor"), []);

        workspace.remove_document(&uri);

        assert_eq!(workspace.find_anchor_globally("my-anchor"), []);
        Ok(())
    }

    #[test]
    fn test_anchor_index_updated_on_document_reparse() -> Result<(), Box<dyn Error>> {
        let workspace = Workspace::new();
        let uri = "file:///test.adoc".parse::<Uri>()?;

        let content1 = "[[old-anchor]]\n== Old Section\n\nContent.\n";
        workspace.update_document(uri.clone(), content1.to_string(), 1);
        assert_ne!(workspace.find_anchor_globally("old-anchor"), []);

        let content2 = "[[new-anchor]]\n== New Section\n\nContent.\n";
        workspace.update_document(uri.clone(), content2.to_string(), 2);

        assert_eq!(workspace.find_anchor_globally("old-anchor"), []);
        assert_ne!(workspace.find_anchor_globally("new-anchor"), []);
        Ok(())
    }

    #[test]
    fn test_all_anchors_across_documents() -> Result<(), Box<dyn Error>> {
        let workspace = Workspace::new();
        let uri1 = "file:///doc1.adoc".parse::<Uri>()?;
        let uri2 = "file:///doc2.adoc".parse::<Uri>()?;

        workspace.update_document(
            uri1,
            "[[anchor1]]\n== Section 1\n\nContent.\n".to_string(),
            1,
        );
        workspace.update_document(
            uri2,
            "[[anchor2]]\n== Section 2\n\nContent.\n".to_string(),
            1,
        );

        let all = workspace.all_anchors();
        let ids: Vec<&str> = all.iter().map(|(id, _)| id.as_ref()).collect();
        assert!(ids.contains(&"anchor1"));
        assert!(ids.contains(&"anchor2"));
        Ok(())
    }

    /// Parser warnings must flow through `update_document` into the
    /// document's LSP diagnostics as `DiagnosticSeverity::WARNING` — the
    /// wire-through that makes `ParseResult::warnings()` useful to
    /// editors.
    #[test]
    fn test_parser_warning_becomes_lsp_diagnostic() -> Result<(), Box<dyn Error>> {
        use tower_lsp_server::ls_types::DiagnosticSeverity;

        let workspace = Workspace::new();
        let uri = "file:///warn.adoc".parse::<Uri>()?;
        // Has a doc title but first section is level 2 (===) — triggers
        // the SectionLevelOutOfSequence warning.
        let content = "= Doc Title\n\n=== Skipped Level\n\nContent.\n";
        workspace.update_document(uri.clone(), content.to_string(), 1);

        let doc = workspace
            .get_document(&uri)
            .ok_or("document should be indexed")?;
        let has_warning = doc
            .diagnostics
            .iter()
            .any(|d| d.severity == Some(DiagnosticSeverity::WARNING));
        assert!(
            has_warning,
            "expected a WARNING diagnostic from parser, got: {:?}",
            doc.diagnostics,
        );
        Ok(())
    }

    #[test]
    fn default_html5_backend_activates_html_conditionals() -> Result<(), Box<dyn Error>> {
        let workspace = Workspace::new();
        let uri = "file:///backend-default.adoc".parse::<Uri>()?;
        let content = "= Document\n\nifdef::backend-html5[]\n[[html-only]]\n== HTML Only\nendif::[]\n\nifdef::backend-pdf[]\n[[pdf-only]]\n== PDF Only\nendif::[]\n";

        workspace.update_document(uri.clone(), content.to_string(), 1);

        let document = workspace
            .get_document(&uri)
            .ok_or("document should be indexed")?;
        let ast = document.ast().ok_or("document should parse")?;
        assert_eq!(
            ast.document()
                .attributes()
                .get("backend")
                .and_then(|value| value.text()),
            Some("html5")
        );
        assert!(document.anchors.contains_key("html-only"));
        assert!(!document.anchors.contains_key("pdf-only"));
        assert_eq!(
            document
                .conditionals
                .iter()
                .map(|conditional| conditional.is_active)
                .collect::<Vec<_>>(),
            [true, false]
        );
        Ok(())
    }

    #[test]
    fn configured_pdf_backend_activates_reported_or_conditional() -> Result<(), Box<dyn Error>> {
        let workspace = Workspace::new();
        workspace.initialize_analysis(
            crate::config::ServerOptions {
                backend: AnalysisBackend::Pdf,
                ..Default::default()
            },
            Vec::new(),
        );
        let uri = "file:///backend-pdf.adoc".parse::<Uri>()?;
        let content = "= Document\nifdef::backend-pdf,backend-docbook5[]\n:title-page:\nendif::backend-pdf,backend-docbook5[]\n\nifdef::backend-pdf,backend-docbook5[]\n[[pdf-or-docbook]]\n== PDF or DocBook\nendif::backend-pdf,backend-docbook5[]\n";

        workspace.update_document(uri.clone(), content.to_string(), 1);

        let document = workspace
            .get_document(&uri)
            .ok_or("document should be indexed")?;
        let ast = document.ast().ok_or("document should parse")?;
        assert_eq!(
            ast.document()
                .attributes()
                .get("backend")
                .and_then(|value| value.text()),
            Some("pdf")
        );
        assert!(ast.document().attributes().contains("title-page"));
        assert!(document.anchors.contains_key("pdf-or-docbook"));
        assert!(
            document
                .conditionals
                .iter()
                .all(|conditional| conditional.is_active)
        );
        assert!(
            document
                .diagnostics
                .iter()
                .all(|diagnostic| !diagnostic.message.starts_with("Inactive conditional block")),
            "configured backend conditionals should not produce inactive diagnostics: {:?}",
            document.diagnostics
        );
        Ok(())
    }

    #[test]
    fn runtime_configuration_reparses_only_documents_whose_backend_changed()
    -> Result<(), Box<dyn Error>> {
        let workspace = Workspace::new();
        let html_root = "file:///workspace/html".parse::<Uri>()?;
        let pdf_root = "file:///workspace/pdf".parse::<Uri>()?;
        let html_uri = "file:///workspace/html/index.adoc".parse::<Uri>()?;
        let pdf_uri = "file:///workspace/pdf/index.adoc".parse::<Uri>()?;
        let mut configuration = AnalysisConfiguration::new(
            crate::config::ServerOptions {
                backend: AnalysisBackend::Html5,
                ..Default::default()
            },
            Vec::new(),
        );
        configuration.replace_roots(vec![
            RootConfiguration {
                uri: html_root.clone(),
                settings: crate::config::WorkspaceSettings {
                    backend: Some(AnalysisBackend::Html5),
                    ..Default::default()
                },
            },
            RootConfiguration {
                uri: pdf_root.clone(),
                settings: crate::config::WorkspaceSettings {
                    backend: Some(AnalysisBackend::Pdf),
                    ..Default::default()
                },
            },
        ]);
        workspace.apply_analysis_configuration(&configuration);
        let content = "= Document\n\nifdef::backend-html5[]\n[[html-only]]\n== HTML Only\nendif::[]\n\nifdef::backend-pdf[]\n[[pdf-only]]\n== PDF Only\nendif::[]\n";
        workspace.update_document(html_uri.clone(), content.to_string(), 1);
        workspace.update_document(pdf_uri.clone(), content.to_string(), 1);

        configuration.replace_roots(vec![
            RootConfiguration {
                uri: html_root,
                settings: crate::config::WorkspaceSettings {
                    backend: Some(AnalysisBackend::Markdown),
                    ..Default::default()
                },
            },
            RootConfiguration {
                uri: pdf_root,
                settings: crate::config::WorkspaceSettings {
                    backend: Some(AnalysisBackend::Pdf),
                    ..Default::default()
                },
            },
        ]);
        let result = workspace.apply_analysis_configuration(&configuration);

        assert!(result.changed);
        assert_eq!(result.diagnostic_uris, [html_uri, pdf_uri.clone()]);
        assert!(
            workspace
                .get_document(&pdf_uri)
                .is_some_and(|document| document.anchors.contains_key("pdf-only"))
        );
        Ok(())
    }

    #[test]
    fn removing_workspace_root_reapplies_unscoped_backend() -> Result<(), Box<dyn Error>> {
        let workspace = Workspace::new();
        let root = "file:///workspace/pdf".parse::<Uri>()?;
        let uri = "file:///workspace/pdf/index.adoc".parse::<Uri>()?;
        let mut configuration = AnalysisConfiguration::new(
            crate::config::ServerOptions {
                backend: AnalysisBackend::Html5,
                ..Default::default()
            },
            Vec::new(),
        );
        configuration.replace_roots(vec![RootConfiguration {
            uri: root,
            settings: crate::config::WorkspaceSettings {
                backend: Some(AnalysisBackend::Pdf),
                ..Default::default()
            },
        }]);
        workspace.apply_analysis_configuration(&configuration);
        workspace.update_document(
            uri.clone(),
            "= Document\n\nifdef::backend-html5[]\n[[html-only]]\n== HTML Only\nendif::[]\n\nifdef::backend-pdf[]\n[[pdf-only]]\n== PDF Only\nendif::[]\n"
                .to_string(),
            1,
        );
        assert!(
            workspace
                .get_document(&uri)
                .is_some_and(|document| document.anchors.contains_key("pdf-only"))
        );

        configuration.replace_roots(Vec::new());
        let result = workspace.apply_analysis_configuration(&configuration);

        assert_eq!(
            result.diagnostic_uris.as_slice(),
            std::slice::from_ref(&uri)
        );
        let document = workspace
            .get_document(&uri)
            .ok_or("document should remain open")?;
        assert!(document.anchors.contains_key("html-only"));
        assert!(!document.anchors.contains_key("pdf-only"));
        Ok(())
    }

    #[test]
    fn unchanged_configuration_does_not_reparse_documents() -> Result<(), Box<dyn Error>> {
        let workspace = Workspace::new();
        let uri = "file:///workspace/index.adoc".parse::<Uri>()?;
        workspace.update_document(uri, "= Document\n".to_string(), 1);
        let configuration = workspace.analysis_configuration();

        let result = workspace.apply_analysis_configuration(&configuration);

        assert!(!result.changed);
        assert_eq!(result.diagnostic_uris, []);
        Ok(())
    }

    #[test]
    fn runtime_configuration_reindexes_closed_workspace_files() -> Result<(), Box<dyn Error>> {
        use std::fs;

        let directory = temp_dir().join("acdc_lsp_backend_reindex");
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir_all(&directory)?;
        fs::write(
            directory.join("index.adoc"),
            "= Document\n\nifdef::backend-html5[]\n== HTML Only\nendif::[]\n\nifdef::backend-pdf[]\n== PDF Only\nendif::[]\n",
        )?;
        let root = Uri::from_file_path(&directory).ok_or("temporary path should become a URI")?;
        let workspace = Workspace::new();
        workspace.initialize_analysis(
            crate::config::ServerOptions {
                backend: AnalysisBackend::Html5,
                ..Default::default()
            },
            vec![root],
        );
        workspace.scan_workspace_files();
        assert!(
            workspace
                .query_workspace_symbols("HTML Only")
                .iter()
                .any(|(_, symbol)| symbol.name == "HTML Only")
        );

        let mut configuration = workspace.analysis_configuration();
        configuration.set_unscoped(crate::config::WorkspaceSettings {
            backend: Some(AnalysisBackend::Pdf),
            ..Default::default()
        });
        let result = workspace.apply_analysis_configuration(&configuration);

        assert!(result.changed);
        assert_eq!(result.diagnostic_uris, []);
        assert!(workspace.query_workspace_symbols("HTML Only").is_empty());
        assert!(
            workspace
                .query_workspace_symbols("PDF Only")
                .iter()
                .any(|(_, symbol)| symbol.name == "PDF Only")
        );
        fs::remove_dir_all(directory)?;
        Ok(())
    }

    #[test]
    fn test_workspace_symbol_query() -> Result<(), Box<dyn Error>> {
        let workspace = Workspace::new();
        let uri1 = "file:///doc1.adoc".parse::<Uri>()?;
        let uri2 = "file:///doc2.adoc".parse::<Uri>()?;

        // Open doc1 (live AST)
        workspace.update_document(
            uri1.clone(),
            "= Doc One\n\n== Introduction\n\nContent.\n".to_string(),
            1,
        );

        // Manually add doc2 to symbol_index (simulates scanned file)
        let parsed2 = parse(
            "= Doc Two\n\n== TLS Configuration\n\nStuff.\n",
            &acdc_parser::Options::default(),
        )?;
        let symbols = extract_workspace_symbols(parsed2.document());
        workspace.symbol_index.insert(uri2.clone(), symbols);

        // Query for "tls" (case-insensitive)
        let results = workspace.query_workspace_symbols("tls");
        assert!(results.iter().any(|(_, s)| s.name == "TLS Configuration"));

        // Query for "introduction"
        let results = workspace.query_workspace_symbols("introduction");
        assert!(results.iter().any(|(_, s)| s.name == "Introduction"));

        // Empty query returns all
        let results = workspace.query_workspace_symbols("");
        assert!(results.len() >= 4); // at least: 2 doc titles + 2 sections

        Ok(())
    }

    #[test]
    fn test_symbol_index_lifecycle() -> Result<(), Box<dyn Error>> {
        use std::fs;
        let tmp = temp_dir().join("acdc_lsp_test_symbol_idx");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp)?;
        fs::write(
            tmp.join("doc.adoc"),
            "= My Document\n\n== First Section\n\nContent.\n",
        )?;

        let workspace = Workspace::new();
        let root_url = Uri::from_file_path(&tmp).ok_or("bad path")?;
        workspace.initialize_analysis(
            crate::config::ServerOptions {
                backend: AnalysisBackend::Html5,
                ..Default::default()
            },
            vec![root_url],
        );

        // Scan workspace — should populate symbol_index
        workspace.scan_workspace_files();
        assert!(
            workspace.symbol_index_len() > 0,
            "symbol index should have entries after scan"
        );

        // Open the document — should remove from symbol_index
        let doc_url = Uri::from_file_path(tmp.join("doc.adoc")).ok_or("bad path")?;
        workspace.update_document(
            doc_url.clone(),
            "= My Document\n\n== First Section\n\nContent.\n".to_string(),
            1,
        );
        assert!(
            !workspace.symbol_index.contains_key(&doc_url),
            "opened doc should be removed from symbol_index"
        );

        // Close the document — should re-add to symbol_index
        workspace.remove_document(&doc_url);
        assert!(
            workspace.symbol_index.contains_key(&doc_url),
            "closed doc should be re-added to symbol_index"
        );

        let _ = fs::remove_dir_all(&tmp);
        Ok(())
    }

    #[test]
    fn test_discover_adoc_files() -> Result<(), Box<dyn Error>> {
        use std::fs;
        let tmp = temp_dir().join("acdc_lsp_test_discover");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("subdir"))?;
        fs::create_dir_all(tmp.join(".git"))?;
        fs::create_dir_all(tmp.join("target"))?;

        fs::write(tmp.join("doc.adoc"), "= Doc\n")?;
        fs::write(tmp.join("subdir/nested.asciidoc"), "= Nested\n")?;
        fs::write(tmp.join("readme.txt"), "not an adoc file")?;
        fs::write(tmp.join(".git/config"), "git stuff")?;
        fs::write(tmp.join("target/output.adoc"), "build artifact")?;

        let root_url = Uri::from_file_path(&tmp).ok_or("bad path")?;
        let files = discover_adoc_files(&[root_url]);

        let filenames: Vec<String> = files
            .iter()
            .filter_map(|p| p.file_name().map(|f| f.to_string_lossy().to_string()))
            .collect();

        assert!(filenames.contains(&"doc.adoc".to_string()));
        assert!(filenames.contains(&"nested.asciidoc".to_string()));
        assert!(!filenames.contains(&"readme.txt".to_string()));
        assert!(!filenames.contains(&"config".to_string()));
        assert!(!filenames.contains(&"output.adoc".to_string()));

        let _ = fs::remove_dir_all(&tmp);
        Ok(())
    }

    #[test]
    fn test_find_anchor_in_document() -> Result<(), Box<dyn Error>> {
        let workspace = Workspace::new();
        let uri = "file:///test.adoc".parse::<Uri>()?;

        workspace.update_document(
            uri.clone(),
            "[[my-anchor]]\n== Section\n\nContent.\n".to_string(),
            1,
        );

        assert!(
            workspace
                .find_anchor_in_document(&uri, "my-anchor")
                .is_some()
        );
        assert!(
            workspace
                .find_anchor_in_document(&uri, "nonexistent")
                .is_none()
        );
        Ok(())
    }

    #[test]
    fn embedded_media_does_not_generate_missing_file_warnings() -> Result<(), Box<dyn Error>> {
        let workspace = Workspace::new();
        let uri =
            Uri::from_file_path(temp_dir().join("acdc-lsp-embedded.adoc")).ok_or("bad path")?;
        let source = "= Document\n:imagesdir: pictures\n\
                      :chart: data:image/svg+xml,%3Csvg%20width=%221%22%20height=%221%22/%3E\n\n\
                      image::{chart}[First]\n\n\
                      image::{chart}[Second]\n\n\
                      image::data-missing.png[Local]\n";
        workspace.update_document(uri.clone(), source.to_owned(), 1);
        let (diagnostics, _) = workspace.diagnostics_for(&uri);
        let missing: Vec<_> = diagnostics
            .iter()
            .filter(|d| d.message.contains("File not found"))
            .collect();
        assert_eq!(missing.len(), 1, "{diagnostics:?}");
        assert!(
            missing
                .first()
                .is_some_and(|d| d.message.contains("data-missing.png"))
        );
        assert!(
            diagnostics
                .iter()
                .all(|d| !d.message.contains("data:image"))
        );
        Ok(())
    }

    #[test]
    fn test_missing_image_diagnostic() -> Result<(), Box<dyn Error>> {
        let tmp = temp_dir().join("acdc_lsp_test_img_diag");
        let _ = remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp)?;

        let workspace = Workspace::new();
        let uri = Uri::from_file_path(tmp.join("doc.adoc")).ok_or("bad path")?;
        let content = "= Document\n\nimage::nonexistent.png[]\n";
        workspace.update_document(uri.clone(), content.to_string(), 1);

        let doc = workspace.get_document(&uri).ok_or("document not found")?;
        assert!(
            doc.diagnostics
                .iter()
                .any(|d| d.message.contains("nonexistent.png")),
            "expected diagnostic about missing image, got: {:?}",
            doc.diagnostics
                .iter()
                .map(|d| &d.message)
                .collect::<Vec<_>>()
        );

        let _ = remove_dir_all(&tmp);
        Ok(())
    }

    #[test]
    fn test_missing_include_diagnostic() -> Result<(), Box<dyn Error>> {
        let tmp = temp_dir().join("acdc_lsp_test_inc_diag");
        let _ = remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp)?;

        let workspace = Workspace::new();
        let uri = Uri::from_file_path(tmp.join("doc.adoc")).ok_or("bad path")?;
        let content = "= Document\n\ninclude::missing.adoc[]\n";
        workspace.update_document(uri.clone(), content.to_string(), 1);

        let doc = workspace.get_document(&uri).ok_or("document not found")?;
        assert!(
            doc.diagnostics
                .iter()
                .any(|d| d.message.contains("missing.adoc")),
            "expected diagnostic about missing include, got: {:?}",
            doc.diagnostics
                .iter()
                .map(|d| &d.message)
                .collect::<Vec<_>>()
        );

        let _ = remove_dir_all(&tmp);
        Ok(())
    }

    use tower_lsp_server::ls_types::DiagnosticSeverity;

    #[test]
    fn test_section_level_skip_diagnostic() -> Result<(), Box<dyn Error>> {
        let workspace = Workspace::new();
        let uri = "file:///test.adoc".parse::<Uri>()?;

        // First section is === (level 2), skipping == (level 1)
        let content = "= Document Title\n\n=== Skipped Level\n\nSome content.\n";
        workspace.update_document(uri.clone(), content.to_string(), 1);

        let doc = workspace.get_document(&uri).ok_or("document not found")?;
        assert!(
            doc.diagnostics
                .iter()
                .any(|d| d.message.contains("Section level skipped")
                    && d.severity == Some(DiagnosticSeverity::WARNING)),
            "expected section level skip warning, got: {:?}",
            doc.diagnostics
                .iter()
                .map(|d| &d.message)
                .collect::<Vec<_>>()
        );
        Ok(())
    }

    #[test]
    fn test_nested_section_level_skip_diagnostic() -> Result<(), Box<dyn Error>> {
        let workspace = Workspace::new();
        let uri = "file:///test.adoc".parse::<Uri>()?;

        // Nested skip: == followed by ==== (parser error path)
        let content = "= Document Title\n\n== Section\n\n==== Skipped\n";
        workspace.update_document(uri.clone(), content.to_string(), 1);

        let doc = workspace.get_document(&uri).ok_or("document not found")?;
        assert!(
            doc.diagnostics
                .iter()
                .any(|d| d.message.contains("Section level skipped")
                    && d.severity == Some(DiagnosticSeverity::WARNING)),
            "expected section level skip warning from parser error, got: {:?}",
            doc.diagnostics
                .iter()
                .map(|d| (&d.message, &d.severity))
                .collect::<Vec<_>>()
        );
        Ok(())
    }

    #[test]
    fn test_section_level_valid_no_diagnostic() -> Result<(), Box<dyn Error>> {
        let workspace = Workspace::new();
        let uri = "file:///test.adoc".parse::<Uri>()?;

        let content = "= Document Title\n\n== Section 1\n\n=== Subsection\n\n== Section 2\n";
        workspace.update_document(uri.clone(), content.to_string(), 1);

        let doc = workspace.get_document(&uri).ok_or("document not found")?;
        assert!(
            !doc.diagnostics
                .iter()
                .any(|d| d.message.contains("Section level skipped")),
            "should not have section level skip warnings for valid document"
        );
        Ok(())
    }

    /// Replays edits on a URL-heavy document and asserts the workspace keeps
    /// exactly one document and the expected media-source count — catches
    /// any per-edit accumulation reintroduced into `DocumentState`.
    #[test]
    fn update_document_does_not_accumulate_state() -> Result<(), Box<dyn Error>> {
        use std::fmt::Write as _;

        let workspace = Workspace::new();
        let uri = "file:///url_heavy.adoc".parse::<Uri>()?;

        let mut content = String::from("= URL-heavy document\n\n");
        for i in 0..10 {
            write!(
                content,
                "image::https://cdn.example.com/pic-{i}.png[Pic {i}]\n\n"
            )?;
            write!(
                content,
                "See link:https://example.com/page-{i}[page {i}].\n\n"
            )?;
            write!(content, "Raw https://example.com/bare-{i} link.\n\n")?;
        }

        for version in 1..=200 {
            workspace.update_document(uri.clone(), content.clone(), version);
        }

        let doc = workspace.get_document(&uri).ok_or("document missing")?;
        assert_eq!(doc.version, 200);
        assert_eq!(
            doc.media_sources.len(),
            10,
            "media_sources should hold exactly the 10 image URLs from the final \
             parse, not accumulate across edits",
        );
        Ok(())
    }

    /// Oversized open documents skip parsing and emit one informational
    /// diagnostic on line 1 so AST-backed features degrade gracefully.
    #[test]
    fn oversized_open_document_is_gated() -> Result<(), Box<dyn Error>> {
        let workspace = Workspace::new();
        workspace.initialize_analysis(
            crate::config::ServerOptions {
                backend: AnalysisBackend::Pdf,
                ..Default::default()
            },
            Vec::new(),
        );
        let uri = "file:///huge.adoc".parse::<Uri>()?;

        let size = usize::try_from(MAX_INDEXABLE_FILE_BYTES).unwrap_or(usize::MAX) + 1;
        let mut content = String::with_capacity(size);
        content.push_str("= Huge document\n\nifdef::backend-pdf[]\nPDF.\nendif::[]\n\nifdef::backend-html5[]\nHTML.\nendif::[]\n\n");
        content.push_str(&"a".repeat(size - content.len()));

        workspace.update_document(uri.clone(), content, 1);

        let doc = workspace.get_document(&uri).ok_or("document missing")?;
        assert!(
            doc.diagnostics
                .iter()
                .any(|d| d.message.contains("indexing limit")),
            "expected an 'indexing limit' informational diagnostic"
        );
        assert!(doc.ast().is_none());
        assert_eq!(
            doc.conditionals
                .iter()
                .map(|condition| condition.is_active)
                .collect::<Vec<_>>(),
            [true, false]
        );
        assert!(doc.anchors.is_empty());
        assert_eq!(doc.xrefs, []);
        assert_eq!(doc.media_sources, []);
        Ok(())
    }
}

#[cfg(test)]
mod diagnostic_ranges;

#[cfg(test)]
mod annotation_ranges;

#[cfg(test)]
mod selection_highlighting;

#[cfg(test)]
mod source_edits;
