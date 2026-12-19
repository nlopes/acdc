//! Non-fatal parser diagnostics.
//!
//! Read full warnings through [`ParseResult::warnings`](crate::ParseResult::warnings)
//! or [`ParseInlineResult::warnings`](crate::ParseInlineResult::warnings).
//! Tracing records only their categories and line/column positions. Warning
//! messages and file paths can contain document data, so they stay in the result.

use std::{borrow::Cow, fmt};

use crate::{
    CompatibilityMode, IncludeSourceError, IncludeSourceErrorKind, IncludeSourceTarget,
    SourceLocation,
};

mod collection;
pub(crate) use collection::WarningCollection;

/// Severity of a diagnostic returned alongside a usable parse result.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum DiagnosticSeverity {
    /// Informational notice that does not count as a warning.
    Info,
    /// Parsing recovered from an error.
    Error,
    /// A warning about the source or its interpretation.
    Warning,
}

/// A non-fatal condition detected during parsing.
///
/// Use [`Warning::source_location`] to map to a location for diagnostic
/// rendering, and [`Warning::advice`] for help text mirroring
/// [`Error::advice`](crate::Error::advice).
#[derive(Debug, PartialEq, Hash)]
#[non_exhaustive]
pub struct Warning {
    /// The specific non-fatal condition.
    pub kind: WarningKind,
    /// Where the condition was detected, when known. Absent for warnings
    /// raised outside any source context (e.g. preprocessor configuration).
    pub location: Option<SourceLocation>,
}

impl Warning {
    /// Severity is independent of whether parsing can continue.
    #[must_use]
    pub fn severity(&self) -> DiagnosticSeverity {
        if matches!(self.kind, WarningKind::IgnoredIfevalTarget) {
            DiagnosticSeverity::Info
        } else if matches!(self.kind, WarningKind::ConditionalError { .. }) {
            DiagnosticSeverity::Error
        } else {
            DiagnosticSeverity::Warning
        }
    }

    /// Keep document data out of logs. Record only the category and line/column.
    pub(crate) fn emit_trace(&self) {
        let kind = match self.kind {
            WarningKind::SectionLevelOutOfSequence { .. } => "section-level-out-of-sequence",
            WarningKind::NestedSectionInBibliography => "nested-section-in-bibliography",
            WarningKind::NestedSectionInIndex => "nested-section-in-index",
            WarningKind::UnterminatedTable { .. } => "unterminated-table",
            WarningKind::UnterminatedDelimitedBlock { .. } => "unterminated-delimited-block",
            WarningKind::TableUnknownFormat { .. } => "table-unknown-format",
            WarningKind::TableIncompleteRow => "table-incomplete-row",
            WarningKind::TableCellOverflow { .. } => "table-cell-overflow",
            WarningKind::TableColumnCount { .. } => "table-column-count",
            WarningKind::NonStandardAuthorLine { .. } => "non-standard-author-line",
            WarningKind::NonConformingManpageTitle { .. } => "non-conforming-manpage-title",
            WarningKind::UnresolvedReference { .. } => "unresolved-reference",
            WarningKind::InvalidInlineAnchor { .. } => "invalid-inline-anchor",
            WarningKind::DuplicateId { .. } => "duplicate-id",
            WarningKind::ConflictingFootnote { .. } => "conflicting-footnote",
            WarningKind::LegacyFloatDiscreteHeading => "legacy-float-discrete-heading",
            WarningKind::DeprecatedHeadingMarker { .. } => "deprecated-heading-marker",
            WarningKind::DeprecatedToc2Attribute => "deprecated-toc2-attribute",
            WarningKind::UnsupportedCompatMode => "unsupported-compat-mode",
            WarningKind::UnsupportedCounter { .. } => "unsupported-counter",
            WarningKind::InvalidDocumentAttribute { .. } => "invalid-document-attribute",
            WarningKind::HeaderOnlyAttribute { .. } => "header-only-attribute",
            WarningKind::UnsetAttributeValue { .. } => "unset-attribute-value",
            WarningKind::AttributeNameNotNormalized { .. } => "attribute-name-not-normalized",
            WarningKind::UnknownBlockMacro { .. } => "unknown-block-macro",
            WarningKind::MissingAttribute { .. } => "missing-attribute",
            WarningKind::IncludeSource { .. } => "include-source",
            WarningKind::IgnoredIfevalTarget => "ignored-ifeval-target",
            WarningKind::ConditionalError { .. } => "conditional-error",
            WarningKind::ContentRecovery { .. } => "content-recovery",
            WarningKind::Other(_) => "other",
        };
        if self.severity() == DiagnosticSeverity::Info {
            tracing::info!(
                kind,
                line = self
                    .location
                    .as_ref()
                    .map(|source| source.location.start.line),
                "parser information"
            );
            return;
        }
        if self.severity() == DiagnosticSeverity::Error {
            tracing::error!(
                kind,
                line = self
                    .location
                    .as_ref()
                    .map(|source| source.location.start.line),
                "parser error recovered"
            );
            return;
        }
        tracing::warn!(
            kind,
            line = self
                .location
                .as_ref()
                .map(|source| source.location.start.line),
            column = self
                .location
                .as_ref()
                .map(|source| source.location.start.column),
            "parser warning; see returned diagnostics"
        );
    }

    /// Construct a warning tied to a specific source location.
    #[must_use]
    pub(crate) fn new(kind: WarningKind, location: Option<SourceLocation>) -> Self {
        Self { kind, location }
    }

    pub(crate) fn duplicate_id(id: &str, first: SourceLocation, duplicate: SourceLocation) -> Self {
        Self::new(
            WarningKind::DuplicateId {
                id: id.to_owned(),
                first: Box::new(first),
            },
            Some(duplicate),
        )
    }

    /// Source location for this warning, when available.
    #[must_use]
    pub fn source_location(&self) -> Option<&SourceLocation> {
        self.location.as_ref()
    }

    /// Advice text mirroring [`Error::advice`](crate::Error::advice).
    /// Returns `None` when there is no canned guidance for this kind.
    #[must_use]
    pub fn advice(&self) -> Option<&'static str> {
        match &self.kind {
            WarningKind::SectionLevelOutOfSequence { .. } => Some(
                "Section levels must increment by at most one. Renumber the heading so it is one level deeper than its parent (the document title counts as level 0).",
            ),
            WarningKind::NestedSectionInIndex => Some(
                "Move the nested section outside the index or replace its heading with a non-section block.",
            ),
            WarningKind::NestedSectionInBibliography => Some(
                "Move the nested section outside the bibliography section or replace its heading with a non-section block.",
            ),
            WarningKind::UnterminatedTable { .. }
            | WarningKind::UnterminatedDelimitedBlock { .. } => Some(
                "The opening delimiter was found but no matching closing delimiter was seen before end of document. Add the closing delimiter on its own line, or remove the opening delimiter if not intended.",
            ),
            WarningKind::TableUnknownFormat { .. } => Some(
                "Use a supported table format (`csv`, `dsv`, or `tsv`) or remove the `format` attribute to use the table delimiter's default separator.",
            ),
            WarningKind::TableIncompleteRow => Some(
                "Complete the final table row or remove the trailing cells that do not fill the configured column count.",
            ),
            WarningKind::TableCellOverflow { .. } | WarningKind::TableColumnCount { .. } => Some(
                "Adjust the `cols` attribute or the row's cells/spans so each row occupies the configured number of columns.",
            ),
            WarningKind::NonConformingManpageTitle { .. } => {
                Some("Use a manpage title in the form name(volume), such as command(1).")
            }
            WarningKind::NonStandardAuthorLine { .. } => Some(
                "Author lines use `firstname [middlename] [lastname] [<email>]`, with multiple authors separated by `;`. Keeping the whole line as a single author name.",
            ),
            WarningKind::UnresolvedReference { .. } => Some(
                "Define an anchor with this id (e.g. `[[id]]` or `[#id]` on a block or section), or fix the reference to point at an existing id.",
            ),
            WarningKind::InvalidInlineAnchor { .. } => Some(
                "Start the ID with a letter, an underscore or a colon. Use word characters, hyphens, colons or periods after that.",
            ),
            WarningKind::DuplicateId { .. } => Some(
                "Assign a unique id to each target. Cross-references use the first definition.",
            ),
            WarningKind::ConflictingFootnote { .. } => Some(
                "Use footnote:id[] to reuse the first definition, or choose a different id for a new footnote.",
            ),
            WarningKind::LegacyFloatDiscreteHeading => Some(
                "Replace the `float` attribute with `discrete` (e.g. `[discrete]`). `float` here does not control layout; it is an older name for a discrete (free-floating) heading.",
            ),
            WarningKind::DeprecatedHeadingMarker { .. } => {
                Some("Remove the closing marker. Write `== Title` instead of `== Title ==`.")
            }
            WarningKind::DeprecatedToc2Attribute => {
                Some("Use `:toc: left` in the document or `-a toc=left` on the command line.")
            }
            WarningKind::UnsupportedCompatMode => Some(
                "Remove `compat-mode`, or select CompatibilityMode::Asciidoctor through the parser API for supported legacy behavior.",
            ),
            WarningKind::InvalidDocumentAttribute { .. } => {
                Some("Use a value in the attribute's documented domain")
            }
            WarningKind::HeaderOnlyAttribute { .. } => Some(
                "Move the entry into the document header. An empty line ends the header, so separate groups of header attributes with a comment line such as `// layout` instead.",
            ),
            WarningKind::UnsetAttributeValue { .. } => Some(
                "An unset entry such as `:!name:` or `:name!:` takes no value. Remove the text after it, or use `:name: value` to set the attribute.",
            ),
            WarningKind::AttributeNameNotNormalized { .. } => Some(
                "Start attribute names with a letter, a digit, or `_`, and write them in lowercase using only letters, digits, `_`, and `-`. Asciidoctor mode removes other characters and lowercases the rest, as Asciidoctor does; Draft mode keeps names as written.",
            ),
            WarningKind::UnknownBlockMacro { .. } => Some(
                "Check the macro name for a typo. acdc's block macros are `image`, `video`, `audio`, and `toc`; any other `name::target[]` line renders as paragraph text.",
            ),
            WarningKind::IncludeSource { .. }
            | WarningKind::IgnoredIfevalTarget
            | WarningKind::ConditionalError { .. }
            | WarningKind::ContentRecovery { .. }
            | WarningKind::MissingAttribute { .. }
            | WarningKind::UnsupportedCounter { .. }
            | WarningKind::Other(_) => None,
        }
    }
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Some(loc) = &self.location else {
            return write!(f, "{}", self.kind);
        };
        if let Some(name) = loc
            .file
            .as_ref()
            .and_then(|p| p.file_name())
            .and_then(|s| s.to_str())
        {
            write!(f, "{name}: {}: {}", loc, self.kind)
        } else {
            write!(f, "{}: {}", loc, self.kind)
        }
    }
}

/// Categorized non-fatal conditions.
///
/// `Other` is an escape hatch for ad-hoc messages the parser has not yet
/// been taught to categorize. New variants should be added as callers need
/// to assert on them programmatically (e.g. LSP mapping `kind` to LSP
/// diagnostic codes, or tests matching on specific conditions without
/// resorting to string comparison).
#[derive(Debug, Clone, PartialEq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum WarningKind {
    /// A section title skips a level relative to its parent — either the first
    /// section after the document title is deeper than level 1, or a nested
    /// section jumps more than one level below its parent. Matches asciidoctor's
    /// "section title out of sequence" check; the section is still rendered at
    /// its literal level.
    #[error("section title out of sequence: expected level {expected}, got level {got}")]
    SectionLevelOutOfSequence {
        /// The level the section was expected to be (one deeper than its
        /// parent; `1` for the first section under a document title).
        expected: u8,
        /// The observed section level (e.g. `2` for `===`).
        got: u8,
    },

    /// A bibliography section contains a direct child section. The child is
    /// retained in the document, matching Asciidoctor's recovery behavior.
    #[error("bibliography sections do not support nested sections")]
    NestedSectionInBibliography,

    /// An index contains a direct child section. The child remains in the AST;
    /// each converter applies its usual index-content policy.
    #[error("index sections do not support nested sections")]
    NestedSectionInIndex,

    /// A table's opening delimiter was matched but no corresponding
    /// closing delimiter was found before end of input. Matches
    /// asciidoctor's "unterminated table block" warning.
    ///
    /// `delimiter` is the literal opening token as it appeared in the
    /// source (e.g. `"|==="`, `"!====="`).
    #[error("unterminated table block (opened by `{delimiter}`)")]
    UnterminatedTable {
        /// The opening delimiter that was left unmatched.
        delimiter: String,
    },

    /// A delimited block's opening delimiter was matched but no corresponding
    /// closing delimiter was found before end of input. Matches asciidoctor's
    /// "unterminated `<kind>` block" warning; the block is still rendered,
    /// closed at end of input. Tables use the separate [`UnterminatedTable`]
    /// variant.
    ///
    /// `delimiter` is the literal opening token as it appeared in the source
    /// (e.g. `"===="`, `"----"`).
    ///
    /// [`UnterminatedTable`]: WarningKind::UnterminatedTable
    #[error("unterminated {kind} block (opened by `{delimiter}`)")]
    UnterminatedDelimitedBlock {
        /// The block kind: `"example"`, `"listing"`, `"literal"`,
        /// `"sidebar"`, `"quote"`, `"open"`, `"comment"`, or `"pass"`.
        kind: &'static str,
        /// The opening delimiter that was left unmatched.
        delimiter: String,
    },

    /// A table declared an unsupported `format` attribute, so the parser fell
    /// back to the table delimiter's default separator.
    #[error("unknown table format `{format}`, using default separator")]
    TableUnknownFormat {
        /// The unsupported format value.
        format: String,
    },

    /// A table ended with cells that could not fill a complete row, so those
    /// trailing cells were dropped.
    #[error("dropping cells from incomplete row detected end of table")]
    TableIncompleteRow,

    /// A table row contained a cell/span that exceeded the configured column
    /// count, so the row was dropped.
    #[error(
        "dropping cell because it exceeds specified number of columns: actual={actual}, expected={expected}"
    )]
    TableCellOverflow {
        /// The row's logical column count.
        actual: usize,
        /// The configured column count.
        expected: usize,
    },

    /// A table row's logical column count did not match the configured column
    /// count, so the row was dropped.
    #[error(
        "table row has incorrect column count: actual={actual}, expected={expected}, occupied_from_rowspans={occupied_from_rowspans}"
    )]
    TableColumnCount {
        /// The row's logical column count.
        actual: usize,
        /// The configured column count.
        expected: usize,
        /// Columns already occupied by active rowspans.
        occupied_from_rowspans: usize,
    },

    /// A document header author line did not match the structured
    /// `firstname [middlename] [lastname] [<email>]` form, so the whole line
    /// was kept as a single author's name. asciidoctor accepts this silently;
    /// acdc surfaces it so a malformed author line is easy to spot.
    #[error(
        "author line `{line}` is not in `firstname [middlename] [lastname] [<email>]` form; using the whole line as a single author name"
    )]
    NonStandardAuthorLine {
        /// The author line as parsed (after attribute substitution).
        line: String,
    },

    /// A manpage title needs the filename or sanitized title and volume 1 as fallbacks.
    /// Explicit strict mode rejects this condition instead.
    #[error("non-conforming manpage title `{title}`; using fallback name and volume 1")]
    NonConformingManpageTitle {
        /// The title that did not match `name(volume)`.
        title: String,
    },

    /// A cross-reference (`<<id>>` / `xref:id[]`) points at an id that is not
    /// defined anywhere in the document. Matches asciidoctor's "invalid
    /// reference" warning.
    #[error("invalid reference: {target}")]
    UnresolvedReference {
        /// The unresolved target id.
        target: String,
    },

    /// An inline bracket anchor has an invalid ID and remains literal text.
    #[error("invalid inline anchor ID '{id}', treating the anchor as literal text")]
    InvalidInlineAnchor {
        /// The ID after attribute substitution.
        id: String,
    },

    /// More than one source definition uses the same ID. References keep the first.
    #[error("id already in use: {id} (first defined at {})", first_definition(.first))]
    DuplicateId {
        /// The original, unencoded ID.
        id: String,
        /// The first definition, including its original file and position.
        first: Box<SourceLocation>,
    },

    /// A named footnote is repeated with different text. The first body is retained.
    #[error("footnote '{id}' has different text from its first definition at {}; keeping the first definition", first_definition(.first))]
    ConflictingFootnote {
        /// The repeated footnote ID.
        id: String,
        /// The first definition, including its original file and position.
        first: Box<SourceLocation>,
    },

    /// A discrete heading was marked with the legacy `float` attribute rather
    /// than `discrete`. `float` is only supported because an older version of
    /// `AsciiDoc` called discrete headings "floating titles"; the current spec
    /// prefers `discrete`.
    #[error("`float` is a legacy alias for a discrete heading; prefer `discrete`")]
    LegacyFloatDiscreteHeading,

    /// A heading ends with a whitespace-separated copy of its opening marker.
    #[error("{}", heading_marker_message(*.mode))]
    DeprecatedHeadingMarker {
        /// Asciidoctor mode strips the marker. Draft keeps it in the title.
        mode: CompatibilityMode,
    },

    /// An explicit `toc2` setting uses the deprecated left-sidebar TOC alias.
    #[error("`toc2` is deprecated; use `:toc: left` instead")]
    DeprecatedToc2Attribute,

    /// Draft preserves `compat-mode` without applying its legacy language effects.
    #[error("`compat-mode` has no effect in Draft mode; the attribute is preserved")]
    UnsupportedCompatMode,

    /// A document attribute value did not match its documented domain.
    /// The previous effective value remains active.
    #[error("invalid document attribute `{name}` value `{value}`: expected {expected}")]
    InvalidDocumentAttribute {
        /// Document attribute name.
        name: String,
        /// Value as supplied by the document.
        value: String,
        /// Short description of the registered value domain.
        expected: &'static str,
    },

    /// A body attribute entry sets or unsets an attribute that only takes
    /// effect in the document header. The entry still applies for later
    /// attribute references, but the feature the attribute controls is
    /// unchanged. Asciidoctor doesn't warn.
    #[error("attribute `{name}` only takes effect in the document header")]
    HeaderOnlyAttribute {
        /// Document attribute name.
        name: String,
    },

    /// An unset attribute entry (`:!name:` or `:name!:`) has text after the
    /// separator. The entry still unsets the attribute and the text is ignored.
    /// Asciidoctor ignores the text without a warning.
    #[error("unset attribute entry `{name}` ignores the text `{value}`")]
    UnsetAttributeValue {
        /// Document attribute name.
        name: String,
        /// The ignored text.
        value: String,
    },

    /// An attribute entry's name has uppercase letters, or characters other
    /// than letters, digits, `_`, and `-`. Asciidoctor mode removes those
    /// characters and lowercases the rest, as Asciidoctor does, and the entry
    /// sets the result. Draft mode keeps the name as written, and also warns
    /// about a name that doesn't start with a letter, a digit, or `_`, which
    /// Asciidoctor mode doesn't read as an entry. Asciidoctor doesn't warn.
    #[error("{}", unnormalized_name_message(.name, .normalized.as_deref(), *.applied))]
    AttributeNameNotNormalized {
        /// The name as written.
        name: String,
        /// The name Asciidoctor mode gives the entry, or `None` when Asciidoctor
        /// mode reads the line as text because the name doesn't start with a
        /// letter, a digit, or `_`.
        normalized: Option<String>,
        /// Whether the entry sets `normalized`, as in Asciidoctor mode.
        applied: bool,
    },

    /// A paragraph starts with a line in Asciidoctor's custom block macro
    /// form, `name::target[attributes]`, but acdc has no block macro called
    /// `name`, so the line is paragraph text. Only reported with
    /// [`OptionsBuilder::with_unknown_block_macro_warnings`]. Asciidoctor
    /// reads the line the same way and logs it only at debug level.
    ///
    /// [`OptionsBuilder::with_unknown_block_macro_warnings`]: crate::OptionsBuilder::with_unknown_block_macro_warnings
    #[error("unknown name for block macro: {name}")]
    UnknownBlockMacro {
        /// The macro name as written.
        name: String,
    },

    /// An unsupported counter reference was omitted from the output.
    #[error("Counters ({reference}) are not supported and will be removed from output")]
    UnsupportedCounter {
        /// Counter kind and name, such as `{counter:items}`.
        reference: String,
    },

    /// An undefined reference encountered with `attribute-missing=warn`.
    #[error("skipping reference to missing attribute: {name}")]
    MissingAttribute {
        /// Referenced name without the braces.
        name: String,
    },

    /// The include provider could not open a target and parsing continued.
    ///
    /// The displayed warning omits provider details except for unsupported URIs.
    /// Inspect `error.kind()` and `error.to_string()` for the provider's reason.
    #[error("{}", include_source_message(.target, .error))]
    IncludeSource {
        /// The resolved target passed to the provider.
        target: IncludeSourceTarget,
        /// The original failure, which may contain application-specific details.
        error: IncludeSourceError,
    },

    /// Draft reserves the target for future use and evaluates only the expression.
    #[error("the ifeval target has no effect and is reserved for future use. Remove the target")]
    IgnoredIfevalTarget,

    /// Asciidoctor rejected a conditional directive and continued reading.
    #[error("{message}")]
    ConditionalError {
        /// Reason the directive was ignored.
        message: &'static str,
    },

    /// Requested source content or substitutions were omitted, replaced, or recovered.
    ///
    /// Rendering can continue, but consumers that require complete source content
    /// must handle this condition before using the recovered document.
    #[error("{message}")]
    ContentRecovery {
        /// The recovery and the source content it affected.
        message: Cow<'static, str>,
    },

    /// Ad-hoc message not yet categorized into a typed variant.
    #[error("{0}")]
    Other(Cow<'static, str>),
}

fn heading_marker_message(mode: CompatibilityMode) -> &'static str {
    match mode {
        CompatibilityMode::Asciidoctor => {
            "closing heading markers are unnecessary. acdc will remove support for them when the AsciiDoc draft stabilizes."
        }
        CompatibilityMode::Draft => {
            "closing heading markers are deprecated. Draft mode displays them as title text."
        }
    }
}

fn include_source_message(target: &IncludeSourceTarget, error: &IncludeSourceError) -> String {
    match target {
        IncludeSourceTarget::File(path) if error.kind() == IncludeSourceErrorKind::NotFound => {
            format!("include file not found: {}", path.display())
        }
        IncludeSourceTarget::File(path) => format!("include file not readable: {}", path.display()),
        IncludeSourceTarget::Uri(url) if error.kind() == IncludeSourceErrorKind::Unsupported => {
            format!("{error}, cannot fetch remote includes: {url}")
        }
        IncludeSourceTarget::Uri(url) => format!("include uri not readable: {url}"),
    }
}

fn unnormalized_name_message(name: &str, normalized: Option<&str>, applied: bool) -> String {
    match (normalized, applied) {
        (Some(normalized), true) => format!("attribute entry `{name}` sets `{normalized}`"),
        (Some(normalized), false) => format!(
            "attribute name `{name}` isn't normalized: Asciidoctor mode sets `{normalized}`"
        ),
        (None, _) => format!(
            "attribute name `{name}` doesn't start with a letter, a digit, or `_`: Asciidoctor mode reads the entry as text"
        ),
    }
}

fn first_definition(location: &SourceLocation) -> String {
    let file = location
        .file
        .as_deref()
        .map_or_else(|| "<input>".into(), std::path::Path::to_string_lossy);
    format!(
        "{file}:{}:{}",
        location.location.start.line, location.location.start.column
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Position;

    #[test]
    fn display_without_location() {
        let w = Warning::new(WarningKind::Other("something happened".into()), None);
        assert_eq!(format!("{w}"), "something happened");
    }

    #[test]
    fn display_with_location_no_file() {
        let loc = SourceLocation {
            file: None,
            location: crate::Location::point(Position::new(5, 1)),
        };
        let w = Warning::new(
            WarningKind::SectionLevelOutOfSequence {
                expected: 2,
                got: 3,
            },
            Some(loc),
        );
        assert_eq!(
            format!("{w}"),
            "line: 5, column: 1: section title out of sequence: expected level 2, got level 3",
        );
    }

    #[test]
    fn display_with_location_and_file() {
        let loc = SourceLocation {
            file: Some(std::path::PathBuf::from("/docs/guide.adoc")),
            location: crate::Location::point(Position::new(5, 1)),
        };
        let w = Warning::new(
            WarningKind::SectionLevelOutOfSequence {
                expected: 2,
                got: 3,
            },
            Some(loc),
        );
        assert_eq!(
            format!("{w}"),
            "guide.adoc: line: 5, column: 1: section title out of sequence: expected level 2, got level 3",
        );
    }

    #[test]
    fn equality_holds_on_kind_and_location() {
        let a = Warning::new(WarningKind::Other("x".into()), None);
        let b = Warning::new(WarningKind::Other("x".into()), None);
        let c = Warning::new(WarningKind::Other("y".into()), None);
        assert_eq!(a, b);
        assert_ne!(a, c);
    }

    #[test]
    fn unterminated_table_display_renders_original_token() {
        let w = Warning::new(
            WarningKind::UnterminatedTable {
                delimiter: "|===".into(),
            },
            None,
        );
        assert_eq!(
            format!("{w}"),
            "unterminated table block (opened by `|===`)",
        );
    }

    #[test]
    fn unterminated_table_display_preserves_longer_tokens() {
        let w = Warning::new(
            WarningKind::UnterminatedTable {
                delimiter: "!=====".into(),
            },
            None,
        );
        assert_eq!(
            format!("{w}"),
            "unterminated table block (opened by `!=====`)",
        );
    }
}
