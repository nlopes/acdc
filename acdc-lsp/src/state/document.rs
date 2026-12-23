//! Single document state management

use std::{collections::HashMap, path::PathBuf, sync::Arc};

use acdc_parser::{
    CompatibilityMode, Location, ParseResult, Position, SourceLocation, ast::DocumentAttributesRef,
};
use tower_lsp_server::ls_types::{Diagnostic, Uri};

/// Owned copy of a parsed media target (`acdc_parser::ast::SourceKind`: a path,
/// URL or name), detached from the parser arena so it can live in
/// `DocumentState` alongside other extracted index data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum OwnedSource {
    Path(PathBuf),
    Url(String),
    Name(String),
    /// A data URI has no external path. Keep its position without the payload.
    Embedded,
}

/// Editor text and the optional parser result.
///
/// Keep the original text for cursor positions and edits. The parser's text
/// has already expanded or removed preprocessor directives.
#[derive(Debug)]
pub(crate) struct ParsedText {
    /// Keep the original allocation when sharing editor text with include readers.
    source: Arc<String>,
    /// One immutable result, shared by readers of this revision.
    result: Option<Arc<ParseResult>>,
}

impl ParsedText {
    /// Wrap a successfully parsed document along with the raw (pre-
    /// preprocessor) source text the LSP was given. We keep the raw text
    /// because LSP features (include/conditional scans, formatting,
    /// position-to-offset math) need the text the editor is showing —
    /// the parser's own source has directives already expanded or
    /// consumed. The caller is expected to have already drained warnings
    /// out of the `ParseResult` (via `take_warnings()`) before calling
    /// this, so the stored value carries the AST alone.
    pub(super) fn from_parsed(raw_source: Arc<String>, parsed: ParseResult) -> Self {
        Self {
            source: raw_source,
            result: Some(Arc::new(parsed)),
        }
    }

    /// Wrap raw source text (used when parsing failed).
    pub(super) fn from_source(source: Arc<String>) -> Self {
        Self {
            source,
            result: None,
        }
    }

    /// Borrow the original editor text.
    pub(crate) fn text(&self) -> &str {
        &self.source
    }

    pub(super) fn text_snapshot(&self) -> Arc<String> {
        Arc::clone(&self.source)
    }

    pub(crate) fn ast(&self) -> Option<&ParseResult> {
        self.result.as_deref()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ConditionalDirectiveKind {
    Ifdef,
    Ifndef,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ConditionalOperation {
    And,
    Or,
}

/// A conditional directive block extracted from raw source text.
///
/// The preprocessor flattens these before the AST is built, so we scan raw text
/// to recover them for editor features (graying out inactive branches).
#[derive(Debug, Clone)]
pub(crate) struct ConditionalBlock {
    pub(crate) kind: ConditionalDirectiveKind,
    pub(crate) attributes: Vec<String>,
    pub(crate) operation: Option<ConditionalOperation>,
    pub(crate) is_active: bool,
    /// 0-indexed line of the opening directive
    pub(crate) start_line: usize,
    /// 0-indexed line of the closing endif (None for single-line form)
    pub(crate) end_line: Option<usize>,
}

/// Represents a parsed document's state.
///
/// The source text and the parsed AST are bound together via [`ParsedText`]
/// because the AST borrows slices of the source string from its arena. Other
/// index data (anchors, xrefs, media sources, etc.) are extracted into owned
/// `String`/`'static` forms so they can be queried independently of the AST.
#[derive(Debug)]
pub(crate) struct DocumentState {
    /// Source text + parsed AST. Access the AST via [`ParsedText::ast`].
    pub(crate) parsed: ParsedText,
    /// Set only for a PDF analysis that did not try to open any includes.
    #[cfg(feature = "preview-pdf")]
    pub(super) pdf_mode: Option<CompatibilityMode>,
    /// Version from the editor (for sync validation)
    pub(crate) version: i32,
    /// Current parser and workspace diagnostics for the entry file.
    pub(crate) diagnostics: Vec<Diagnostic>,
    /// Diagnostics from included files, owned by this document's analysis.
    pub(super) included_diagnostics: HashMap<Uri, Vec<Diagnostic>>,
    /// Retain parser diagnostics when workspace references are checked again.
    pub(super) parse_diagnostics: Vec<(
        Option<SourceLocation>,
        crate::capabilities::diagnostics::DiagnosticMessage,
    )>,
    pub(super) check_raw_includes: bool,
    /// Anchor definitions with their original source files and positions.
    pub(crate) anchors: HashMap<String, SourceLocation>,
    /// Cross-references with their original source files and positions.
    pub(crate) xrefs: Vec<(String, SourceLocation)>,
    /// Include directives: (`target_path`, location)
    pub(crate) includes: Vec<(String, Location)>,
    /// Attribute references: (`attr_name`, location) extracted from source text
    pub(crate) attribute_refs: Vec<(String, Location)>,
    /// Attribute definitions: (`attr_name`, location) extracted from source text
    pub(crate) attribute_defs: Vec<(String, Location)>,
    /// Media sources: (source, location) for images, audio, and video
    pub(crate) media_sources: Vec<(OwnedSource, SourceLocation)>,
    /// Conditional directive blocks (ifdef/ifndef) extracted from source text
    pub(crate) conditionals: Vec<ConditionalBlock>,
}

impl DocumentState {
    pub(super) fn diagnostic_uris(&self, document_uri: &Uri) -> Vec<Uri> {
        std::iter::once(document_uri.clone())
            .chain(self.included_diagnostics.keys().cloned())
            .collect()
    }

    /// Borrow the source text.
    #[must_use]
    pub(crate) fn text(&self) -> &str {
        self.parsed.text()
    }

    /// Borrow the immutable result of a successful parse.
    pub(crate) fn ast(&self) -> Option<&ParseResult> {
        self.parsed.ast()
    }

    #[cfg(feature = "preview-pdf")]
    fn can_share_pdf_parse(&self, mode: CompatibilityMode) -> bool {
        const TIMESTAMPS: [&str; 8] = [
            "docdate",
            "docdatetime",
            "doctime",
            "docyear",
            "localdate",
            "localdatetime",
            "localtime",
            "localyear",
        ];
        if self.pdf_mode != Some(mode) || !self.parse_diagnostics.is_empty() {
            return false;
        }
        // For string inputs the parser reads the clock for both the document
        // and local timestamps. A preview may come long after the last edit.
        !self.attribute_refs.iter().any(|(name, _)| {
            TIMESTAMPS
                .iter()
                .any(|attr| name.eq_ignore_ascii_case(attr))
        })
    }

    /// A queued preview must not keep an old document alive.
    #[cfg(feature = "preview-pdf")]
    pub(super) fn pdf_snapshot(
        &self,
        mode: CompatibilityMode,
    ) -> Option<std::sync::Weak<ParseResult>> {
        if !self.can_share_pdf_parse(mode) {
            return None;
        }
        self.parsed.result.as_ref().map(Arc::downgrade)
    }

    /// Full synchronization can deliver the same buffer at a newer version.
    #[cfg(feature = "preview-pdf")]
    pub(super) fn advance_pdf_revision(
        &mut self,
        text: &str,
        version: i32,
        mode: CompatibilityMode,
    ) -> bool {
        if version <= self.version
            || self.text() != text
            || !self.includes.is_empty()
            || !self.can_share_pdf_parse(mode)
        {
            return false;
        }
        // A preview identifies a revision by its weak reference. Move the
        // parse to a new Arc so queued previews lose access to the old one.
        // If a render already holds the parse, leave it alone and reparse.
        let Some(previous) = self.parsed.result.take() else {
            return false;
        };
        match Arc::try_unwrap(previous) {
            Ok(parsed) => self.parsed.result = Some(Arc::new(parsed)),
            Err(shared) => {
                self.parsed.result = Some(shared);
                return false;
            }
        }
        self.version = version;
        true
    }

    /// Construct a `DocumentState` representing a parse failure.
    ///
    /// Used by tests that need to model "we have text but no AST". The
    /// production failure path lives inline in [`Workspace::parse_and_index`]
    /// where it shares the [`ParsedText`] cell with the success path.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn new_failure(text: String, version: i32) -> Self {
        let parsed = ParsedText::from_source(Arc::new(text));
        let raw_text = parsed.text();
        let definitions = extract_attribute_defs(raw_text);
        let references = extract_attribute_refs(raw_text, CompatibilityMode::default());
        let raw_includes = extract_includes(raw_text);
        let raw_conditionals = extract_conditionals(
            raw_text,
            (&acdc_parser::DocumentAttributes::default()).into(),
        );

        Self {
            parsed,
            #[cfg(feature = "preview-pdf")]
            pdf_mode: None,
            version,
            parse_diagnostics: Vec::new(),
            check_raw_includes: true,
            diagnostics: Vec::new(),
            included_diagnostics: HashMap::new(),
            anchors: HashMap::new(),
            xrefs: vec![],
            includes: raw_includes,
            attribute_refs: references,
            attribute_defs: definitions,
            media_sources: vec![],
            conditionals: raw_conditionals,
        }
    }
}

fn is_attribute_name_candidate(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '\u{200C}' | '\u{200D}'))
}

/// Extract attribute definitions (`:name: value`) from raw text.
pub(super) fn extract_attribute_defs(text: &str) -> Vec<(String, Location)> {
    let mut defs = Vec::new();
    let mut line_start = 0usize;

    for (line_idx, raw_line) in text.split_inclusive('\n').enumerate() {
        let line = raw_line.trim_end_matches(['\r', '\n']);
        let this_line_start = line_start;
        line_start += raw_line.len();

        let trimmed = line.trim();
        let after_colon = if let Some(rest) = trimmed.strip_prefix(":!") {
            rest
        } else if let Some(rest) = trimmed.strip_prefix(':') {
            rest
        } else {
            continue;
        };

        let Some(end) = after_colon.find(':') else {
            continue;
        };
        if let Some(name_candidate) = after_colon.get(..end)
            && is_attribute_name_candidate(name_candidate)
        {
            let col_offset = line.find(':').unwrap_or(0);
            let line_end = line.len();

            let mut location = Location::default();
            location.start =
                Position::from_line_col(line_idx + 1, line[..col_offset].chars().count() + 1);
            location.end = Position::from_line_col(line_idx + 1, line.chars().count());
            location.absolute_start = this_line_start + col_offset;
            location.absolute_end = this_line_start + line_end - 1;

            defs.push((name_candidate.to_string(), location));
        }
    }

    defs
}

/// Extract attribute references (`{name}`) from raw text.
///
/// Skips escaped references (`\{name}`) and includes references in attribute
/// values. Names follow the rule of `mode`.
pub(super) fn extract_attribute_refs(
    text: &str,
    mode: CompatibilityMode,
) -> Vec<(String, Location)> {
    let mut refs = Vec::new();
    let mut line_start = 0usize;

    for (line_idx, raw_line) in text.split_inclusive('\n').enumerate() {
        let line = raw_line.trim_end_matches(['\r', '\n']);
        let this_line_start = line_start;
        line_start += raw_line.len();

        let trimmed = line.trim();
        // Check if this is an attribute definition: :name: value
        if let Some(after_colon) = trimmed.strip_prefix(':')
            && let Some(end) = after_colon.find(':')
            && let Some(name_candidate) = after_colon.get(..end)
            && is_attribute_name_candidate(name_candidate)
        {
            if let Some(value_part) = after_colon.get(end + 1..) {
                extract_refs_from_line(
                    this_line_start,
                    line,
                    line_idx,
                    value_part,
                    mode,
                    &mut refs,
                );
            }
            continue;
        }
        extract_refs_from_line(this_line_start, line, line_idx, line, mode, &mut refs);
    }

    refs
}

/// Extract `{name}` references from a text segment within a line.
fn extract_refs_from_line(
    line_start: usize,
    line: &str,
    line_idx: usize,
    segment: &str,
    mode: CompatibilityMode,
    refs: &mut Vec<(String, Location)>,
) {
    // segment is always a substring of line (either line itself or a suffix)
    let segment_offset_in_line = segment.as_ptr() as usize - line.as_ptr() as usize;

    for (range, name) in mode.attribute_references(segment) {
        let col_in_line = segment_offset_in_line + range.start;
        let col_end = segment_offset_in_line + range.end;

        let mut location = Location::default();
        location.start =
            Position::from_line_col(line_idx + 1, line[..col_in_line].chars().count() + 1);
        location.end = Position::from_line_col(line_idx + 1, line[..col_end].chars().count());
        location.absolute_start = line_start + col_in_line;
        location.absolute_end = line_start + col_end - 1;

        refs.push((name.to_string(), location));
    }
}

/// Pending conditional for matching with endif.
struct PendingConditional {
    kind: ConditionalDirectiveKind,
    attributes: Vec<String>,
    operation: Option<ConditionalOperation>,
    is_active: bool,
    start_line: usize,
}

/// Parse attribute names and operation from a conditional directive's attribute part.
///
/// Examples: `"attr"` → (`["attr"]`, None), `"a,b"` → (`["a","b"]`, Some(Or)), `"a+b"` → (`["a","b"]`, Some(And))
fn parse_conditional_attributes(attr_part: &str) -> (Vec<String>, Option<ConditionalOperation>) {
    if let Some((first, rest)) = attr_part.split_once(',') {
        let mut attrs = vec![first.to_string()];
        attrs.extend(rest.split(',').map(String::from));
        (attrs, Some(ConditionalOperation::Or))
    } else if let Some((first, rest)) = attr_part.split_once('+') {
        let mut attrs = vec![first.to_string()];
        attrs.extend(rest.split('+').map(String::from));
        (attrs, Some(ConditionalOperation::And))
    } else {
        (vec![attr_part.to_string()], None)
    }
}

/// Evaluate an ifdef/ifndef condition against document attributes.
fn evaluate_condition(
    attributes: &[String],
    operation: Option<&ConditionalOperation>,
    is_ifndef: bool,
    doc_attrs: DocumentAttributesRef<'_>,
) -> bool {
    let result = match operation {
        Some(ConditionalOperation::Or) => {
            attributes.iter().any(|name| doc_attrs.get(name).is_some())
        }
        _ => attributes.iter().all(|name| doc_attrs.get(name).is_some()),
    };
    if is_ifndef { !result } else { result }
}

/// Recover primary-source spellings with the decisions made by preprocessing.
pub(crate) fn evaluated_conditionals(text: &str, parsed: &ParseResult) -> Vec<ConditionalBlock> {
    let lines: Vec<_> = text.lines().collect();
    parsed
        .conditionals()
        .filter_map(|evaluation| {
            if evaluation.source_file().is_some()
                || (!evaluation.is_inline() && evaluation.end_line().is_none())
            {
                return None;
            }
            let start_line = evaluation.start_line().checked_sub(1)?;
            let line = lines.get(start_line)?.trim();
            let (rest, kind) = if let Some(rest) = line.strip_prefix("ifdef::") {
                (rest, ConditionalDirectiveKind::Ifdef)
            } else {
                (
                    line.strip_prefix("ifndef::")?,
                    ConditionalDirectiveKind::Ifndef,
                )
            };
            let (attributes, operation) = parse_conditional_attributes(rest.split_once('[')?.0);
            Some(ConditionalBlock {
                kind,
                attributes,
                operation,
                is_active: evaluation.is_active(),
                start_line,
                end_line: evaluation.end_line().and_then(|line| line.checked_sub(1)),
            })
        })
        .collect()
}

/// Extract conditional directive blocks (ifdef/ifndef/endif) from raw text.
///
/// Used when parsing failed or was skipped. Successful parses use the recorded
/// preprocessing decisions, which include source-ordered attribute changes.
pub(super) fn extract_conditionals(
    text: &str,
    attrs: DocumentAttributesRef<'_>,
) -> Vec<ConditionalBlock> {
    let mut blocks = Vec::new();
    let mut pending: Vec<PendingConditional> = Vec::new();

    for (line_idx, line) in text.lines().enumerate() {
        let trimmed = line.trim();

        // Skip escaped directives
        if trimmed.starts_with("\\ifdef")
            || trimmed.starts_with("\\ifndef")
            || trimmed.starts_with("\\ifeval")
        {
            continue;
        }

        // Skip ifeval (deferred — requires expression evaluation)
        if trimmed.starts_with("ifeval::") {
            continue;
        }

        // Check for ifdef:: or ifndef::
        let (rest, is_ifndef) = if let Some(rest) = trimmed.strip_prefix("ifdef::") {
            (rest, false)
        } else if let Some(rest) = trimmed.strip_prefix("ifndef::") {
            (rest, true)
        } else if trimmed.starts_with("endif::") {
            // Close the most recent pending conditional
            if let Some(pending_cond) = pending.pop() {
                blocks.push(ConditionalBlock {
                    kind: pending_cond.kind,
                    attributes: pending_cond.attributes,
                    operation: pending_cond.operation,
                    is_active: pending_cond.is_active,
                    start_line: pending_cond.start_line,
                    end_line: Some(line_idx),
                });
            }
            continue;
        } else {
            continue;
        };

        // Parse: attributes[optional content]
        let Some(bracket_start) = rest.find('[') else {
            continue;
        };
        let attr_part = &rest[..bracket_start];
        if attr_part.is_empty() {
            continue;
        }

        let (attributes, operation) = parse_conditional_attributes(attr_part);
        let kind = if is_ifndef {
            ConditionalDirectiveKind::Ifndef
        } else {
            ConditionalDirectiveKind::Ifdef
        };
        let is_active = evaluate_condition(&attributes, operation.as_ref(), is_ifndef, attrs);

        // Check for single-line form: ifdef::attr[content]
        let bracket_content = rest.get(bracket_start + 1..rest.len().saturating_sub(1));
        if bracket_content.is_some_and(|c| !c.is_empty()) {
            // Single-line form
            blocks.push(ConditionalBlock {
                kind,
                attributes,
                operation,
                is_active,
                start_line: line_idx,
                end_line: None,
            });
        } else {
            // Block form — push to pending stack
            pending.push(PendingConditional {
                kind,
                attributes,
                operation,
                is_active,
                start_line: line_idx,
            });
        }
    }

    blocks
}

/// Extract include directives from raw text via line-by-line scan.
///
/// The preprocessor consumes `include::` directives so they don't appear in the AST.
/// We scan the raw text to find them for document link support, call hierarchy, and
/// file rename operations.
pub(crate) fn extract_includes(text: &str) -> Vec<(String, Location)> {
    let mut includes = Vec::new();
    let mut line_start = 0usize;

    for (line_idx, raw_line) in text.split_inclusive('\n').enumerate() {
        let line = raw_line.trim_end_matches(['\r', '\n']);
        let this_line_start = line_start;
        line_start += raw_line.len();

        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("include::")
            && let Some(bracket_pos) = rest.find('[')
        {
            let target = &rest[..bracket_pos];
            if !target.is_empty() {
                let col_offset = line.find("include::").unwrap_or(0);
                let target_start = col_offset + "include::".len();
                let target_end = target_start + target.len();

                let mut location = Location::default();
                location.start =
                    Position::from_line_col(line_idx + 1, line[..target_start].chars().count() + 1);
                location.end =
                    Position::from_line_col(line_idx + 1, line[..target_end].chars().count());
                location.absolute_start = this_line_start + target_start;
                location.absolute_end = this_line_start + target_end - 1;

                includes.push((target.to_string(), location));
            }
        }
    }

    includes
}

#[cfg(test)]
mod tests {
    use super::*;
    use acdc_parser::{AttributeValue, DocumentAttributes, Options};
    use std::{borrow::Cow, error::Error};

    #[test]
    fn test_extract_includes_basic() {
        let text = "= Document\n\ninclude::chapter1.adoc[]\n\nSome text.\n";
        let includes = extract_includes(text);
        assert_eq!(includes.len(), 1);
        assert_eq!(
            includes.first().map(|(t, _)| t.as_str()),
            Some("chapter1.adoc")
        );
    }

    #[test]
    fn test_extract_includes_with_attributes() {
        let text = "include::partial.adoc[leveloffset=+1]\n";
        let includes = extract_includes(text);
        assert_eq!(includes.len(), 1);
        assert_eq!(
            includes.first().map(|(t, _)| t.as_str()),
            Some("partial.adoc")
        );
    }

    #[test]
    fn test_extract_includes_multiple() {
        let text = "include::a.adoc[]\nSome text\ninclude::b.adoc[]\n";
        let includes = extract_includes(text);
        assert_eq!(includes.len(), 2);
        assert_eq!(includes.first().map(|(t, _)| t.as_str()), Some("a.adoc"));
        assert_eq!(includes.get(1).map(|(t, _)| t.as_str()), Some("b.adoc"));
    }

    #[test]
    fn test_extract_includes_with_path() {
        let text = "include::docs/chapters/intro.adoc[]\n";
        let includes = extract_includes(text);
        assert_eq!(includes.len(), 1);
        assert_eq!(
            includes.first().map(|(t, _)| t.as_str()),
            Some("docs/chapters/intro.adoc")
        );
    }

    #[test]
    fn test_extract_includes_no_includes() {
        let text = "= Document\n\nJust regular text.\n";
        let includes = extract_includes(text);
        assert_eq!(includes, []);
    }

    #[test]
    fn test_extract_includes_location() -> Result<(), Box<dyn Error>> {
        let text = "= Doc\n\ninclude::file.adoc[]\n";
        let includes = extract_includes(text);
        assert_eq!(includes.len(), 1);
        let (_, loc) = includes.first().ok_or("expected at least one include")?;
        // Line 3 (index 2), 1-indexed = 3
        assert_eq!(loc.start.line, 3);
        Ok(())
    }

    #[test]
    fn test_extract_attribute_refs_basic() {
        let text = "== Section\n\nSee {my-attr} here.\n";
        let refs = extract_attribute_refs(text, CompatibilityMode::Asciidoctor);
        assert_eq!(refs.len(), 1);
        assert_eq!(refs.first().map(|(n, _)| n.as_str()), Some("my-attr"));
    }

    #[test]
    fn test_extract_attribute_refs_multiple_on_same_line() {
        let text = "The {foo} and {bar} values.\n";
        let refs = extract_attribute_refs(text, CompatibilityMode::Asciidoctor);
        assert_eq!(refs.len(), 2);
        assert_eq!(refs.first().map(|(n, _)| n.as_str()), Some("foo"));
        assert_eq!(refs.get(1).map(|(n, _)| n.as_str()), Some("bar"));
    }

    #[test]
    fn test_extract_attribute_refs_escaped() {
        let text = "Not a ref: \\{escaped} but {real} is.\n";
        let refs = extract_attribute_refs(text, CompatibilityMode::Asciidoctor);
        assert_eq!(refs.len(), 1);
        assert_eq!(refs.first().map(|(n, _)| n.as_str()), Some("real"));
    }

    #[test]
    fn test_extract_attribute_refs_skips_definition_name() {
        let text = ":my-attr: some value\n\n{my-attr} is used here.\n";
        let refs = extract_attribute_refs(text, CompatibilityMode::Asciidoctor);
        // Should find the ref on line 3, not the definition on line 1
        assert_eq!(refs.len(), 1);
        assert_eq!(refs.first().map(|(n, _)| n.as_str()), Some("my-attr"));
        assert_eq!(refs.first().map(|(_, l)| l.start.line), Some(3));
    }

    #[test]
    fn test_extract_attribute_refs_in_definition_value() {
        let text = ":derived: prefix-{base}\n";
        let refs = extract_attribute_refs(text, CompatibilityMode::Asciidoctor);
        // Should find {base} in the value part of the definition
        assert_eq!(refs.len(), 1);
        assert_eq!(refs.first().map(|(n, _)| n.as_str()), Some("base"));
    }

    #[test]
    fn test_extract_attribute_refs_location() {
        let text = "= Doc\n\n{version} is the version.\n";
        let refs = extract_attribute_refs(text, CompatibilityMode::Asciidoctor);
        assert_eq!(refs.len(), 1);
        assert_eq!(refs.first().map(|(n, _)| n.as_str()), Some("version"));
        assert_eq!(refs.first().map(|(_, l)| l.start.line), Some(3));
        assert_eq!(refs.first().map(|(_, l)| l.start.column), Some(1));
    }

    #[test]
    fn test_extract_attribute_refs_ignores_invalid_names() {
        let text = "{} and {with spaces} and {-x} and {x²} and {valid-name}\n";
        let refs = extract_attribute_refs(text, CompatibilityMode::Asciidoctor);
        assert_eq!(refs.len(), 1);
        assert_eq!(refs.first().map(|(n, _)| n.as_str()), Some("valid-name"));
    }

    #[test]
    fn attribute_definitions_and_references_preserve_join_controls() {
        let text = ":a\u{200D}b: {a\u{200C}b}\n\n{a\u{200D}b} and {ab}\n";
        let defs = extract_attribute_defs(text);
        assert_eq!(
            defs.first().map(|(name, _)| name.as_str()),
            Some("a\u{200D}b")
        );
        for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
            let refs = extract_attribute_refs(text, mode);
            let names: Vec<_> = refs.iter().map(|(name, _)| name.as_str()).collect();
            assert_eq!(names, ["a\u{200C}b", "a\u{200D}b", "ab"], "{mode:?}");
        }
    }

    #[test]
    fn test_extract_attribute_refs_unicode_names() {
        let text = "{café} and {a {b}\n";
        let refs = extract_attribute_refs(text, CompatibilityMode::Asciidoctor);
        let found: Vec<_> = refs
            .iter()
            .map(|(name, location)| (name.as_str(), location.start.column, location.end.column))
            .collect();
        assert_eq!(found, [("café", 1, 6), ("b", 15, 17)]);
    }

    fn attr_set(name: &str) -> (Cow<'static, str>, AttributeValue<'static>) {
        (
            Cow::Owned(name.to_string()),
            AttributeValue::String(Cow::Owned(String::new())),
        )
    }

    #[test]
    fn test_extract_conditionals_ifdef_active() -> Result<(), Box<dyn Error>> {
        let mut attrs = HashMap::<Cow<'_, str>, AttributeValue<'_>>::new();
        let (k, v) = attr_set("backend-html");
        attrs.insert(k, v);
        let attrs = Options::builder()
            .with_defaults(attrs)
            .build()?
            .into_document_attributes();
        let text = ":backend-html:\n\nifdef::backend-html[]\nHTML content\nendif::[]";
        let conds = extract_conditionals(text, (&attrs).into());
        assert_eq!(conds.len(), 1);
        assert_eq!(
            conds.first().map(|c| &c.kind),
            Some(&ConditionalDirectiveKind::Ifdef)
        );
        assert_eq!(
            conds.first().map(|c| c.attributes.as_slice()),
            Some(["backend-html".to_string()].as_slice())
        );
        assert_eq!(conds.first().map(|c| c.is_active), Some(true));
        assert_eq!(conds.first().map(|c| c.start_line), Some(2));
        assert_eq!(conds.first().map(|c| c.end_line), Some(Some(4)));
        Ok(())
    }

    #[test]
    fn test_extract_conditionals_ifdef_inactive() {
        let attrs = DocumentAttributes::default();
        let text = "ifdef::backend-html[]\nHTML content\nendif::[]";
        let conds = extract_conditionals(text, (&attrs).into());
        assert_eq!(conds.len(), 1);
        assert_eq!(conds.first().map(|c| c.is_active), Some(false));
        assert_eq!(conds.first().map(|c| c.start_line), Some(0));
        assert_eq!(conds.first().map(|c| c.end_line), Some(Some(2)));
    }

    #[test]
    fn test_extract_conditionals_ifndef() {
        let attrs = DocumentAttributes::default();
        let text = "ifndef::draft[]\nPublished content\nendif::[]";
        let conds = extract_conditionals(text, (&attrs).into());
        assert_eq!(conds.len(), 1);
        assert_eq!(
            conds.first().map(|c| &c.kind),
            Some(&ConditionalDirectiveKind::Ifndef)
        );
        // draft is NOT defined, so ifndef is active
        assert_eq!(conds.first().map(|c| c.is_active), Some(true));
    }

    #[test]
    fn test_extract_conditionals_ifndef_inactive() -> Result<(), Box<dyn Error>> {
        let mut attrs = HashMap::<Cow<'_, str>, AttributeValue<'_>>::new();
        let (k, v) = attr_set("draft");
        attrs.insert(k, v);
        let attrs = Options::builder()
            .with_defaults(attrs)
            .build()?
            .into_document_attributes();
        let text = "ifndef::draft[]\nDraft content\nendif::[]";
        let conds = extract_conditionals(text, (&attrs).into());
        assert_eq!(conds.len(), 1);
        // draft IS defined, so ifndef is inactive
        assert_eq!(conds.first().map(|c| c.is_active), Some(false));
        Ok(())
    }

    #[test]
    fn test_extract_conditionals_or_operation() -> Result<(), Box<dyn Error>> {
        let mut attrs = HashMap::<Cow<'_, str>, AttributeValue<'_>>::new();
        let (k, v) = attr_set("b");
        attrs.insert(k, v);
        let attrs = Options::builder()
            .with_defaults(attrs)
            .build()?
            .into_document_attributes();
        let text = "ifdef::a,b[]\ncontent\nendif::[]";
        let conds = extract_conditionals(text, (&attrs).into());
        assert_eq!(conds.len(), 1);
        assert_eq!(
            conds.first().map(|c| &c.operation),
            Some(&Some(ConditionalOperation::Or))
        );
        // Only b is defined, but OR means any → active
        assert_eq!(conds.first().map(|c| c.is_active), Some(true));
        Ok(())
    }

    #[test]
    fn test_extract_conditionals_and_operation() -> Result<(), Box<dyn Error>> {
        let mut attrs = HashMap::<Cow<'_, str>, AttributeValue<'_>>::new();
        let (k, v) = attr_set("a");
        attrs.insert(k, v);
        let attrs = Options::builder()
            .with_defaults(attrs)
            .build()?
            .into_document_attributes();
        let text = "ifdef::a+b[]\ncontent\nendif::[]";
        let conds = extract_conditionals(text, (&attrs).into());
        assert_eq!(conds.len(), 1);
        assert_eq!(
            conds.first().map(|c| &c.operation),
            Some(&Some(ConditionalOperation::And))
        );
        // Only a is defined, AND requires both → inactive
        assert_eq!(conds.first().map(|c| c.is_active), Some(false));
        Ok(())
    }

    #[test]
    fn test_extract_conditionals_single_line() {
        let attrs = DocumentAttributes::default();
        let text = "ifdef::attr[inline content]";
        let conds = extract_conditionals(text, (&attrs).into());
        assert_eq!(conds.len(), 1);
        assert_eq!(conds.first().map(|c| c.is_active), Some(false));
        assert_eq!(conds.first().map(|c| c.start_line), Some(0));
        assert_eq!(conds.first().map(|c| c.end_line), Some(None));
    }

    #[test]
    fn test_extract_conditionals_escaped() {
        let attrs = DocumentAttributes::default();
        let text = "\\ifdef::attr[]\ncontent\nendif::[]";
        let conds = extract_conditionals(text, (&attrs).into());
        assert!(conds.is_empty());
    }

    #[test]
    fn test_extract_conditionals_multiple() -> Result<(), Box<dyn Error>> {
        let mut attrs = HashMap::<Cow<'_, str>, AttributeValue<'_>>::new();
        let (k, v) = attr_set("html");
        attrs.insert(k, v);
        let attrs = Options::builder()
            .with_defaults(attrs)
            .build()?
            .into_document_attributes();
        let text = "ifdef::html[]\nHTML\nendif::[]\nifdef::pdf[]\nPDF\nendif::[]";
        let conds = extract_conditionals(text, (&attrs).into());
        assert_eq!(conds.len(), 2);
        assert_eq!(conds.first().map(|c| c.is_active), Some(true)); // html defined
        assert_eq!(conds.get(1).map(|c| c.is_active), Some(false)); // pdf not defined
        Ok(())
    }
}
