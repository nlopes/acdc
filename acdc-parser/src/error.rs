use std::{fmt, path::PathBuf};

use crate::{
    IncludeSourceError, ParseTimings,
    extensions::{EditError, ProcessorError},
    model::{Location, Position, SectionLevel},
};

/// An unrecognized value for [`SafeMode`](crate::SafeMode),
/// [`CompatibilityMode`](crate::CompatibilityMode), [`StemNotation`](crate::StemNotation),
/// or [`AdmonitionVariant`](crate::AdmonitionVariant).
///
/// Conversion to [`Error`] preserves the cause and sets [`ErrorKind::InvalidValue`].
///
/// ```
/// use acdc_parser::{Error, ParseEnumError, SafeMode};
///
/// let mode: Result<SafeMode, ParseEnumError> = "secure".parse();
/// assert_eq!(mode?, SafeMode::Secure);
/// # Ok::<(), Error>(())
/// ```
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct ParseEnumError(String);

impl ParseEnumError {
    pub(crate) fn new(message: String) -> Self {
        Self(message)
    }
}

/// A configuration rejected by [`OptionsBuilder::build`](crate::OptionsBuilder::build)
/// or [`Options::from_attributes`](crate::Options::from_attributes).
///
/// ```
/// use acdc_parser::{Options, OptionsError};
///
/// let result = Options::from_attributes([("max-include-depth", "2junk")]);
/// assert!(matches!(
///     result,
///     Err(OptionsError::InvalidAttribute { name, value, .. })
///         if name == "max-include-depth" && value == "2junk"
/// ));
/// ```
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[non_exhaustive]
pub enum OptionsError {
    /// An attribute supplied by the caller or as a default has an invalid value.
    #[error("Invalid document attribute `{name}` value `{value}`: expected {expected}")]
    InvalidAttribute {
        name: String,
        /// Value as supplied.
        value: String,
        expected: &'static str,
    },
}

/// The category of a parser failure.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ErrorKind {
    Io,
    Syntax,
    /// Heading levels used to report the expected and actual marker counts.
    SectionLevelMismatch {
        found: u8,
        expected: u8,
    },
    Include,
    InvalidAttribute,
    /// An enum's `FromStr` implementation did not recognize the supplied value.
    InvalidValue,
    ResourceLimit,
    Network,
    Extension,
}

/// A parser diagnostic. Use [`Error::kind`] for control flow and
/// [`std::error::Error::source`] for the underlying cause.
#[derive(thiserror::Error)]
#[error(transparent)]
pub struct Error(#[from] pub(crate) Detail);

impl fmt::Debug for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Detail::Timed(failure) = &self.0 {
            fmt::Debug::fmt(&failure.error, formatter)
        } else {
            fmt::Debug::fmt(&self.0, formatter)
        }
    }
}

#[derive(Debug)]
pub(crate) struct TimedFailure {
    error: Error,
    timings: ParseTimings,
}

impl fmt::Display for TimedFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.error, f)
    }
}

impl std::error::Error for TimedFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.error.source()
    }
}

// A variant with a `#[source]` describes only its own context. Reporters print
// the cause from `source()`, so repeating it here would print it twice.
#[derive(thiserror::Error, Debug)]
pub(crate) enum Detail {
    #[error(transparent)]
    Timed(Box<TimedFailure>),

    #[error("Invalid value")]
    InvalidValue(#[source] ParseEnumError),

    #[error("Invalid parser options")]
    Options(#[source] OptionsError),

    #[error("Extension error: {1}, position: {0}")]
    Extension(Box<SourceLocation>, String),

    #[cfg(test)]
    #[error("Invalid include path: {1}, position: {0}")]
    InvalidIncludePath(Box<SourceLocation>, PathBuf),

    #[error("Invalid line range: {1}, position: {0}")]
    InvalidLineRange(Box<SourceLocation>, String),

    #[error("Parsing error: {1}, position: {0}")]
    Parse(Box<SourceLocation>, String),

    /// The cause reports the same position as the error, so the message omits it.
    #[error("PEG parsing error")]
    PegParse(
        Box<SourceLocation>,
        #[source] peg::error::ParseError<peg::str::LineCol>,
    ),

    /// The cause reports the same position as the error, so the message omits it.
    #[error("Parsing error")]
    Grammar(
        Box<SourceLocation>,
        #[source] peg::error::ParseError<peg::str::LineCol>,
    ),

    #[error("Invalid URL at {0}")]
    InvalidUrl(Box<SourceLocation>, #[source] url::ParseError),

    #[error("Parsing error: {1}, position: {0}")]
    ResourceLimit(Box<SourceLocation>, String),

    #[error("section level mismatch: {1} (expected '{2}'), position: {0}")]
    NestedSectionLevelMismatch(Box<SourceLocation>, SectionLevel, SectionLevel),

    #[error("mismatched delimiters: {1}, position: {0}")]
    MismatchedDelimiters(Box<SourceLocation>, String),

    #[error("Invalid admonition variant: {1}, position: {0}")]
    InvalidAdmonitionVariant(Box<SourceLocation>, String),

    #[error("Invalid conditional directive, position: {0}")]
    InvalidConditionalDirective(Box<SourceLocation>),

    /// A document attribute value did not match its documented domain.
    #[error("Invalid document attribute `{name}` value `{value}`: expected {expected}")]
    InvalidDocumentAttribute {
        /// Document attribute name.
        name: String,
        /// Value as supplied in the document.
        value: String,
        /// Short description of the accepted value domain.
        expected: &'static str,
        /// Source location for a document entry, when available.
        location: Option<Box<SourceLocation>>,
    },

    #[error("I/O error")]
    Io(#[source] std::io::Error),

    #[error("Include source error")]
    IncludeSource(#[source] IncludeSourceError),

    #[error("Selected include text exceeds the 10 MiB limit: {0}")]
    IncludeSourceTooLarge(String),

    /// Selected text from repeated or nested includes exceeded the per-parse budget.
    /// Carries the directive's location and the configured limit in bytes.
    #[error("Total selected include text exceeds the limit of {1} bytes, position: {0}")]
    IncludeExpansionTooLarge(Box<SourceLocation>, usize),

    #[error("Include tag metadata exceeds the 10 MiB limit: {0}")]
    IncludeSelectionTooComplex(String),

    #[error("URL error")]
    Url(#[source] url::ParseError),

    #[error("Parsing error")]
    ParseGrammar(#[source] peg::error::ParseError<peg::str::LineCol>),

    #[error("Document edit failed")]
    Edit(#[source] EditError),

    #[error("Extension error at {0}")]
    Processor(Box<SourceLocation>, #[source] ProcessorError),

    #[error("Tree processor {0} failed")]
    TreeProcessor(String, #[source] ProcessorError),

    #[error("Invalid ifeval directive, position: {0}")]
    InvalidIfEvalDirectiveMismatchedTypes(Box<SourceLocation>),

    #[error("Unrecognized encoding in file: {0}")]
    UnrecognizedEncodingInFile(String),

    #[cfg(feature = "network")]
    #[error("Unable to retrieve HTTP response: {0}")]
    HttpRequest(String),

    #[error("Could not convert from int")]
    TryFromIntError(#[source] std::num::TryFromIntError),

    #[error("Non-conforming manpage title: {1}, position: {0}")]
    NonConformingManpageTitle(Box<SourceLocation>, String),
}

impl From<ParseEnumError> for Error {
    fn from(error: ParseEnumError) -> Self {
        Self(Detail::InvalidValue(error))
    }
}

impl From<OptionsError> for Error {
    fn from(error: OptionsError) -> Self {
        Self(Detail::Options(error))
    }
}

impl From<EditError> for Error {
    fn from(error: EditError) -> Self {
        Self(Detail::Edit(error))
    }
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self(Detail::Io(error))
    }
}

impl From<IncludeSourceError> for Error {
    fn from(error: IncludeSourceError) -> Self {
        Self(Detail::IncludeSource(error))
    }
}

impl Error {
    /// Time spent before a timed parse failed, including the incomplete stage.
    #[must_use]
    pub fn timings(&self) -> Option<&ParseTimings> {
        if let Detail::Timed(failure) = &self.0 {
            Some(&failure.timings)
        } else {
            None
        }
    }

    pub(crate) fn with_timings(self, timings: ParseTimings) -> Self {
        Self(Detail::Timed(Box::new(TimedFailure {
            error: self,
            timings,
        })))
    }

    /// Create a syntax diagnostic at the supplied source location.
    #[must_use]
    pub fn syntax(location: SourceLocation, message: String) -> Self {
        Self(Detail::Parse(Box::new(location), message))
    }

    pub(crate) fn extension(location: SourceLocation, message: String) -> Self {
        Self(Detail::Extension(Box::new(location), message))
    }

    pub(crate) fn processor(location: SourceLocation, source: ProcessorError) -> Self {
        Self(Detail::Processor(Box::new(location), source))
    }

    /// A document grammar failure at `location`.
    pub(crate) fn grammar(location: SourceLocation, mut cause: PegError) -> Self {
        align_peg_position(&mut cause, &location);
        Self(Detail::Grammar(Box::new(location), cause))
    }

    /// An inline grammar failure at `location`.
    pub(crate) fn peg_parse(location: SourceLocation, mut cause: PegError) -> Self {
        align_peg_position(&mut cause, &location);
        Self(Detail::PegParse(Box::new(location), cause))
    }

    /// A located parser error the processor returned also gives the failure's
    /// location; see [`Self::location`].
    pub(crate) fn tree_processor(name: &str, source: ProcessorError) -> Self {
        // An editor failure already identifies the affected target and its location.
        match source.downcast::<EditError>() {
            Ok(error) => Self::from(*error),
            Err(error) => Self(Detail::TreeProcessor(name.to_owned(), error)),
        }
    }

    pub(crate) fn at_invocation(self, origin: &SourceLocation) -> Self {
        if self.kind() == ErrorKind::Extension {
            return self;
        }
        let message = if let Detail::Parse(_, message) | Detail::ResourceLimit(_, message) = self.0
        {
            message
        } else if let Detail::PegParse(_, cause) = self.0 {
            format!("expected {}", cause.expected)
        } else if let Detail::InvalidUrl(_, cause) = self.0 {
            format!("invalid URL: {cause}")
        } else if let Detail::Grammar(_, cause) = self.0 {
            cause.to_string()
        } else {
            error_message(&self)
        };
        Self::extension(origin.clone(), message)
    }

    pub(crate) fn into_edit_error(self, origin: &SourceLocation) -> EditError {
        if let Detail::Extension(location, message) = self.0 {
            EditError::Rejected { location, message }
        } else if let Detail::Processor(location, source) = self.0 {
            EditError::Processor {
                location,
                name: None,
                source,
            }
        } else if let Detail::Edit(error) = self.0 {
            error
        } else {
            EditError::new(origin.clone(), error_message(&self))
        }
    }

    /// The category of this failure, independent of its diagnostic text.
    #[must_use]
    pub fn kind(&self) -> ErrorKind {
        match self.0 {
            Detail::Timed(ref failure) => failure.error.kind(),
            Detail::Io(_) => ErrorKind::Io,
            Detail::InvalidValue(_) => ErrorKind::InvalidValue,
            Detail::NestedSectionLevelMismatch(_, found, expected) => {
                ErrorKind::SectionLevelMismatch { found, expected }
            }
            Detail::Extension(..)
            | Detail::Processor(..)
            | Detail::TreeProcessor(..)
            | Detail::Edit(_) => ErrorKind::Extension,
            Detail::Options(OptionsError::InvalidAttribute { .. })
            | Detail::InvalidDocumentAttribute { .. } => ErrorKind::InvalidAttribute,
            #[cfg(test)]
            Detail::InvalidIncludePath(..) => ErrorKind::Include,
            Detail::InvalidLineRange(..)
            | Detail::IncludeSource(_)
            | Detail::UnrecognizedEncodingInFile(_)
            | Detail::Url(_) => ErrorKind::Include,
            Detail::IncludeSourceTooLarge(_)
            | Detail::IncludeExpansionTooLarge(..)
            | Detail::IncludeSelectionTooComplex(_)
            | Detail::ResourceLimit(..) => ErrorKind::ResourceLimit,
            #[cfg(feature = "network")]
            Detail::HttpRequest(_) => ErrorKind::Network,
            Detail::Parse(..)
            | Detail::PegParse(..)
            | Detail::Grammar(..)
            | Detail::InvalidUrl(..)
            | Detail::MismatchedDelimiters(..)
            | Detail::InvalidAdmonitionVariant(..)
            | Detail::InvalidConditionalDirective(_)
            | Detail::InvalidIfEvalDirectiveMismatchedTypes(_)
            | Detail::NonConformingManpageTitle(..)
            | Detail::ParseGrammar(_)
            | Detail::TryFromIntError(_) => ErrorKind::Syntax,
        }
    }

    #[must_use]
    pub(crate) fn mismatched_delimiters(detail: SourceLocation, block_type: &str) -> Self {
        Self(Detail::MismatchedDelimiters(
            Box::new(detail),
            block_type.to_string(),
        ))
    }

    /// The source position or span, when available.
    #[must_use]
    pub fn location(&self) -> Option<&SourceLocation> {
        match &self.0 {
            Detail::Timed(failure) => failure.error.location(),
            #[cfg(test)]
            Detail::InvalidIncludePath(detail, ..) => Some(detail),
            Detail::Edit(error) => error.location(),
            Detail::Processor(detail, ..)
            | Detail::Extension(detail, ..)
            | Detail::NestedSectionLevelMismatch(detail, ..)
            | Detail::MismatchedDelimiters(detail, ..)
            | Detail::InvalidAdmonitionVariant(detail, ..)
            | Detail::Grammar(detail, ..)
            | Detail::InvalidUrl(detail, ..)
            | Detail::ResourceLimit(detail, ..)
            | Detail::Parse(detail, ..)
            | Detail::PegParse(detail, ..)
            | Detail::InvalidLineRange(detail, ..)
            | Detail::InvalidConditionalDirective(detail)
            | Detail::IncludeExpansionTooLarge(detail, ..)
            | Detail::InvalidIfEvalDirectiveMismatchedTypes(detail)
            | Detail::NonConformingManpageTitle(detail, ..) => Some(detail),
            Detail::InvalidDocumentAttribute { location, .. } => location.as_deref(),
            Detail::TreeProcessor(_, source) => {
                source.downcast_ref::<Self>().and_then(Self::location)
            }
            Detail::Options(_)
            | Detail::InvalidValue(_)
            | Detail::Io(_)
            | Detail::IncludeSource(_)
            | Detail::IncludeSourceTooLarge(_)
            | Detail::IncludeSelectionTooComplex(_)
            | Detail::Url(_)
            | Detail::ParseGrammar(_)
            | Detail::UnrecognizedEncodingInFile(_)
            | Detail::TryFromIntError(_) => None,
            #[cfg(feature = "network")]
            Detail::HttpRequest(_) => None,
        }
    }

    /// Guidance for resolving the error, when available.
    #[must_use]
    pub fn advice(&self) -> Option<&'static str> {
        match &self.0 {
            Detail::Timed(failure) => failure.error.advice(),
            Detail::NestedSectionLevelMismatch(..) => Some(
                "Section levels must increment by at most 1. For example, level 2 (==) cannot be followed directly by level 4 (====)",
            ),
            Detail::MismatchedDelimiters(..) => Some(
                "Delimited blocks must use the same delimiter to open and close (e.g., '====' to open, '====' to close)",
            ),
            Detail::InvalidAdmonitionVariant(..) => {
                Some("Valid admonition types are: NOTE, TIP, IMPORTANT, WARNING, CAUTION")
            }
            Detail::InvalidIfEvalDirectiveMismatchedTypes(..) => Some(
                "ifeval expressions must compare values of the same type (both numbers or both strings)",
            ),
            Detail::InvalidConditionalDirective(..) => Some(
                "Valid conditional directives are: ifdef, ifndef, ifeval, endif. Check the syntax of your conditional block.",
            ),
            Detail::InvalidLineRange(..) => Some(
                "Line ranges must be in the format 'start..end' where start and end are positive integers",
            ),
            Detail::Options(OptionsError::InvalidAttribute { .. })
            | Detail::InvalidDocumentAttribute { .. } => {
                Some("Use a value in the attribute's documented domain")
            }
            #[cfg(test)]
            Detail::InvalidIncludePath(..) => Some(
                "Include paths must have a valid parent directory. Check that the path is not empty or relative to a non-existent location",
            ),
            Detail::Parse(..)
            | Detail::Grammar(..)
            | Detail::ResourceLimit(..)
            | Detail::InvalidUrl(..) => Some(
                "Check the AsciiDoc syntax at the indicated location. Common issues: incorrect block delimiters, malformed section headings, or invalid attribute syntax",
            ),
            Detail::PegParse(..) => Some(
                "The parser encountered unexpected syntax. Verify that block delimiters match, section levels increment correctly, and all syntax follows AsciiDoc specification",
            ),
            Detail::Url(..) => Some(
                "Verify the URL syntax is correct (e.g., https://example.com/file.adoc). Check for typos in the protocol, domain, or path",
            ),
            #[cfg(feature = "network")]
            Detail::HttpRequest(..) => Some(
                "Check that the URL is accessible, the server is reachable, and you have network connectivity. For includes, consider using safe mode restrictions",
            ),
            Detail::NonConformingManpageTitle(..) => Some(
                "Manpage document titles must be in the format 'name(volume)', e.g., 'git-commit(1)'. Remove --strict flag to use fallback values.",
            ),
            Detail::IncludeSourceTooLarge(..) => Some(
                "Use lines=, tag=, or tags= to select less text. You can also split the include into smaller files.",
            ),
            Detail::IncludeSelectionTooComplex(..) => Some(
                "Use shorter tag names or fewer nested tags. Correct invalid tag markers in the include source.",
            ),
            Detail::IncludeExpansionTooLarge(..) => Some(
                "Select less include text with lines=, tag=, or tags=. For trusted input, the caller can raise max_total_include_bytes (CLI: --max-total-include-bytes).",
            ),
            Detail::UnrecognizedEncodingInFile(_) => Some(
                "Ensure the source bytes match the declared encoding and form valid Unicode after transcoding",
            ),
            Detail::Edit(_)
            | Detail::Processor(..)
            | Detail::TreeProcessor(..)
            | Detail::Extension(..)
            | Detail::InvalidValue(_)
            | Detail::Io(_)
            | Detail::IncludeSource(_)
            | Detail::ParseGrammar(_)
            | Detail::TryFromIntError(_) => None,
        }
    }
}

/// Format `error` followed by each of its causes, separated by `: `.
///
/// An [`Error`] message describes only that error and leaves its cause to
/// [`std::error::Error::source`]. Use this to show both in one line. A cause
/// whose text the message already contains is skipped, so a wrapper that
/// prints its cause in its own message does not repeat it.
///
/// ```
/// let error = acdc_parser::Error::from(std::io::Error::other("disk unplugged"));
/// assert_eq!(error.to_string(), "I/O error");
/// assert_eq!(acdc_parser::error_message(&error), "I/O error: disk unplugged");
/// ```
#[must_use]
pub fn error_message(error: &dyn std::error::Error) -> String {
    let mut message = error.to_string();
    let mut cause = error.source();
    while let Some(current) = cause {
        let text = current.to_string();
        if !message.contains(&text) {
            message.push_str(": ");
            message.push_str(&text);
        }
        cause = current.source();
    }
    message
}

pub(crate) type PegError = peg::error::ParseError<peg::str::LineCol>;

/// Give a grammar failure the line and column of `location`. A failure in a
/// substring or an included file otherwise reports a position relative to the
/// text the grammar read, which differs from [`Error::location`].
pub(crate) fn align_peg_position(cause: &mut PegError, location: &SourceLocation) {
    let start = &location.location.start;
    cause.location.line = usize::try_from(start.line).unwrap_or(usize::MAX);
    cause.location.column = usize::try_from(start.column).unwrap_or(usize::MAX);
}

/// Source location information combining a file path with a [`Location`] span.
///
/// A point diagnostic (one that only knows a line/column) is a zero-width span with
/// `location.start == location.end` (see [`Location::point`]).
#[derive(Clone, Debug, PartialEq, Hash)]
#[non_exhaustive]
pub struct SourceLocation {
    /// The file containing the start. Cross-file spans also carry endpoint
    /// include chains in `location`.
    pub file: Option<PathBuf>,
    pub location: Location,
}

impl SourceLocation {
    /// A diagnostic at a single `position` (line/column) in `file`.
    #[must_use]
    pub fn at_position(file: Option<PathBuf>, position: Position) -> Self {
        Self {
            file,
            location: Location::point(position),
        }
    }

    /// A diagnostic spanning `location` in `file`.
    #[must_use]
    pub fn at_location(file: Option<PathBuf>, location: Location) -> Self {
        Self { file, location }
    }
}

impl fmt::Display for SourceLocation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Location { start, end, .. } = &self.location;
        // A zero-width span renders as a single point; a real span shows both ends.
        if start == end {
            write!(f, "line: {}, column: {}", start.line, start.column)
        } else {
            write!(
                f,
                "start(line: {}, column: {}), end(line: {}, column: {})",
                start.line, start.column, end.line, end.column
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enum_parse_errors_report_invalid_value() -> Result<(), &'static str> {
        use std::error::Error as _;

        fn check<T: std::str::FromStr<Err = ParseEnumError>>(
            expected: &str,
        ) -> Result<(), &'static str> {
            let error = "bad"
                .parse::<T>()
                .err()
                .ok_or("accepted an invalid value")?;
            assert_eq!(error.to_string(), expected);
            let error = Error::from(error);
            assert_eq!(error.kind(), ErrorKind::InvalidValue);
            assert_eq!(error.to_string(), "Invalid value");
            let source = error
                .source()
                .and_then(|source| source.downcast_ref::<ParseEnumError>())
                .ok_or("missing enum parse error")?;
            assert_eq!(source.to_string(), expected);
            assert!(error.location().is_none());
            assert!(error.advice().is_none());
            Ok(())
        }

        check::<crate::SafeMode>(
            "invalid safe mode: 'bad', expected: unsafe, safe, server, secure",
        )?;
        check::<crate::CompatibilityMode>(
            "invalid compatibility mode: 'bad', expected asciidoctor or draft",
        )?;
        check::<crate::StemNotation>("unknown stem notation: bad")?;
        check::<crate::AdmonitionVariant>("unknown admonition variant: bad")
    }

    #[test]
    fn enum_parse_errors_compare_and_clone() {
        let error = "bad".parse::<crate::SafeMode>();
        assert_eq!(error.clone(), "bad".parse::<crate::SafeMode>());
        assert_ne!(error, "other".parse::<crate::SafeMode>());
    }

    #[test]
    fn error_messages_skip_causes_a_wrapper_already_prints() {
        #[derive(Debug, thiserror::Error)]
        #[error("Parsing error: {0}")]
        struct Wrapper(#[source] Error);

        let error = Wrapper(Error::from(std::io::Error::other("disk unplugged")));
        assert_eq!(
            error_message(&error),
            "Parsing error: I/O error: disk unplugged"
        );
    }

    #[test]
    fn wrapper_messages_leave_their_causes_to_source() -> Result<(), &'static str> {
        use std::error::Error as _;

        let location = SourceLocation::at_position(None, Position::new(2, 3));
        let grammar_failure = || {
            let mut failure = peg::error::ErrorState::new(0);
            failure.reparse_for_error();
            failure.mark_failure(0, "a closing delimiter");
            failure.into_parse_error("text")
        };
        let overflow = u8::try_from(300_u16).err().ok_or("300 fits in u8")?;
        let errors = [
            Error::from(ParseEnumError::new("unknown widget".into())),
            Error::from(OptionsError::InvalidAttribute {
                name: "max-include-depth".into(),
                value: "x".into(),
                expected: "a number",
            }),
            Error(Detail::PegParse(
                Box::new(location.clone()),
                grammar_failure(),
            )),
            Error(Detail::Grammar(
                Box::new(location.clone()),
                grammar_failure(),
            )),
            Error(Detail::InvalidUrl(
                Box::new(location.clone()),
                url::ParseError::EmptyHost,
            )),
            Error::from(std::io::Error::other("disk unplugged")),
            Error::from(IncludeSourceError::new(
                crate::IncludeSourceErrorKind::NotFound,
                "missing chapter",
            )),
            Error(Detail::Url(url::ParseError::RelativeUrlWithoutBase)),
            Error(Detail::ParseGrammar(grammar_failure())),
            Error::from(EditError::new(location.clone(), "rejected edit")),
            Error::from(EditError::Processor {
                location: Box::new(location.clone()),
                name: Some("tag".into()),
                source: "edit exploded".into(),
            }),
            Error::processor(location.clone(), "processor exploded".into()),
            Error::tree_processor("check", "tree exploded".into()),
            Error(Detail::TryFromIntError(overflow)),
        ];
        for error in &errors {
            assert!(error.source().is_some(), "{error:?}");
            let mut level: Option<&dyn std::error::Error> = Some(error);
            while let Some(current) = level {
                let cause = current.source();
                if let Some(cause) = cause {
                    let (message, cause) = (current.to_string(), cause.to_string());
                    assert!(!message.contains(&cause), "{message:?} repeats {cause:?}");
                }
                level = cause;
            }
        }
        assert_eq!(
            error_message(&Error::from(std::io::Error::other("disk unplugged"))),
            "I/O error: disk unplugged"
        );
        assert_eq!(
            error_message(&Error::processor(location, "processor exploded".into())),
            "Extension error at line: 2, column: 3: processor exploded"
        );
        Ok(())
    }

    #[test]
    fn url_syntax_errors_retain_the_original_cause_and_position() -> Result<(), &'static str> {
        use std::error::Error as _;

        let error = crate::Source::from_str_borrowed("http://[invalid")
            .err()
            .ok_or("expected an invalid host")?;
        assert_eq!(error.kind(), ErrorKind::Syntax);
        let location = error.location().ok_or("URL location")?;
        assert_eq!(location.location.start, Position::default());
        let cause = error
            .source()
            .and_then(|cause| cause.downcast_ref::<url::ParseError>())
            .ok_or("original URL error")?;
        assert_eq!(error.to_string(), format!("Invalid URL at {location}"));
        assert_eq!(
            error_message(&error),
            format!("Invalid URL at {location}: {cause}")
        );
        assert!(error.advice().is_some());
        Ok(())
    }

    #[test]
    fn test_error_detail_display() {
        let detail = SourceLocation {
            file: None,
            location: Location {
                absolute_start: 2,
                absolute_end: 20,
                start: Position::new(1, 2),
                end: Position::new(3, 4),
            },
        };
        assert_eq!(
            format!("{detail}"),
            "start(line: 1, column: 2), end(line: 3, column: 4)"
        );
    }

    #[test]
    fn test_error_nested_section_level_mismatch_display() {
        let error = Error(Detail::NestedSectionLevelMismatch(
            Box::new(SourceLocation {
                file: None,
                location: Location {
                    absolute_start: 2,
                    absolute_end: 20,
                    start: Position::new(1, 2),
                    end: Position::new(3, 4),
                },
            }),
            1,
            2,
        ));
        assert_eq!(
            error.kind(),
            ErrorKind::SectionLevelMismatch {
                found: 1,
                expected: 2
            }
        );
        assert_eq!(
            format!("{error}"),
            "section level mismatch: 1 (expected '2'), position: start(line: 1, column: 2), end(line: 3, column: 4)"
        );
    }

    #[test]
    fn test_error_invalid_admonition_variant_display() {
        let error = Error(Detail::InvalidAdmonitionVariant(
            Box::new(SourceLocation {
                file: None,
                location: Location {
                    absolute_start: 10,
                    absolute_end: 25,
                    start: Position::new(2, 1),
                    end: Position::new(2, 15),
                },
            }),
            "INVALID".to_string(),
        ));
        assert_eq!(
            format!("{error}"),
            "Invalid admonition variant: INVALID, position: start(line: 2, column: 1), end(line: 2, column: 15)"
        );
    }

    #[test]
    fn test_error_mismatched_delimiters_display() {
        let error = Error(Detail::MismatchedDelimiters(
            Box::new(SourceLocation {
                file: None,
                location: Location {
                    absolute_start: 0,
                    absolute_end: 50,
                    start: Position::new(1, 1),
                    end: Position::new(5, 5),
                },
            }),
            "example".to_string(),
        ));
        assert_eq!(
            format!("{error}"),
            "mismatched delimiters: example, position: start(line: 1, column: 1), end(line: 5, column: 5)"
        );
    }

    #[test]
    fn test_error_parse_display() {
        let error = Error::syntax(
            SourceLocation {
                file: None,
                location: crate::Location::point(Position::new(1, 6)),
            },
            "unexpected token".to_string(),
        );
        assert_eq!(
            format!("{error}"),
            "Parsing error: unexpected token, position: line: 1, column: 6"
        );
    }
}

/// Catalog repair after an extension edit cannot proceed without guessing. The
/// document is unchanged.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub(crate) enum RebuildError {
    /// A footnote reference has no definition in the tree or the retained catalog.
    #[error("footnote {id:?} (number {number}) has no retained definition")]
    MissingFootnoteDefinition {
        /// The footnote's ID, if it is named.
        id: Option<String>,
        /// The footnote's number before the rebuild.
        number: u32,
        /// The footnote's span.
        location: Box<Location>,
    },
    /// An anonymous footnote reference's number identifies more than one definition.
    #[error("anonymous footnote number {number} identifies multiple definitions")]
    AmbiguousFootnoteDefinition {
        /// The footnote's number before the rebuild.
        number: u32,
        /// The footnote's span.
        location: Box<Location>,
    },
    /// A footnote definition contains a reference to itself.
    #[error("footnote {id:?} (number {number}) has a cyclic definition")]
    CyclicFootnoteDefinition {
        /// The footnote's ID, if it is named.
        id: Option<String>,
        /// The footnote's number before the rebuild.
        number: u32,
        /// The footnote's span.
        location: Box<Location>,
    },
    /// A copied footnote, such as one in a TOC entry or index label, matches notes in
    /// more than one scope that received different numbers.
    #[error("footnote {id:?} (number {number}) belongs to multiple retained scopes")]
    AmbiguousFootnoteOwner {
        /// The footnote's ID, if it is named.
        id: Option<String>,
        /// The footnote's number before the rebuild.
        number: u32,
        /// The footnote's span.
        location: Box<Location>,
    },
    /// The document has more footnote definitions than a `u32` can number.
    #[error("too many footnote definitions")]
    FootnoteNumberOverflow {
        /// The span of the footnote that could not be numbered.
        location: Box<Location>,
    },
    /// A new heading needs an explicit ID or a new source parse to assign one.
    #[error("section has no assigned ID; supply an explicit ID or reparse its source")]
    UnassignedSectionId {
        /// The section's span.
        location: Box<Location>,
    },
    /// A document `reftext` attribute has no retained reference-label snapshot.
    #[error("document reftext has no prepared label; reparse its source")]
    MissingDocumentReftext {
        /// The document's span.
        location: Box<Location>,
    },
}
