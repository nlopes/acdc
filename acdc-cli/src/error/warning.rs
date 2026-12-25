use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};

#[cfg(any(
    feature = "html",
    feature = "manpage",
    feature = "markdown",
    feature = "pdf",
    feature = "terminal"
))]
use acdc_converters_core::Warning as ConverterWarning;
use acdc_parser::{DiagnosticSeverity, SourceLocation, Warning as ParserWarning};
use miette::{LabeledSpan, MietteDiagnostic, Severity};

use super::{
    Diagnostic, NamedSource, Report, SourceSpan, source::IndexedSource, source_location_line_column,
};

#[derive(Debug, Default)]
pub(crate) struct SourceCache {
    sources: HashMap<PathBuf, Option<Arc<IndexedSource>>>,
}

impl SourceCache {
    pub(super) fn load(&mut self, path: &Path) -> Option<Arc<IndexedSource>> {
        if let Some(source) = self.sources.get(path) {
            return source.clone();
        }
        let source = std::fs::read_to_string(path)
            .ok()
            .map(IndexedSource::new)
            .map(Arc::new);
        self.sources.insert(path.to_owned(), source.clone());
        source
    }
}

/// Rich warning wrapper: same shape as `RichError` but with `severity = Warning` so
/// miette renders it in the warning palette (yellow, `⚠`) rather than the error palette
/// (red, `✗`).
#[derive(Debug, Diagnostic, thiserror::Error)]
#[error("{message}")]
#[diagnostic(severity(Warning))]
struct RichWarning {
    message: String,

    #[help]
    advice: Option<String>,

    #[source_code]
    src: NamedSource<Arc<IndexedSource>>,

    #[label("{position_advice}")]
    span: SourceSpan,
    position_advice: String,
}

/// Minimal warning with no attached source span. Used when the warning has no location,
/// or when we can't read the source file to build a rich span.
#[derive(Debug, Diagnostic, thiserror::Error)]
#[error("{message}")]
#[diagnostic(severity(Warning))]
struct PlainWarning {
    message: String,

    #[help]
    advice: Option<String>,
}

#[derive(Debug, Default)]
pub(crate) struct WarningReportContext<'a> {
    file: Option<&'a Path>,
    sources: SourceCache,
}

impl<'a> WarningReportContext<'a> {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    #[cfg(any(
        feature = "html",
        feature = "manpage",
        feature = "markdown",
        feature = "pdf",
        feature = "terminal"
    ))]
    pub(crate) const fn with_optional_file(mut self, file: Option<&'a Path>) -> Self {
        self.file = file;
        self
    }
}

pub(crate) trait WarningReport {
    fn to_report(&self, context: &mut WarningReportContext<'_>) -> Report;
}

/// Attach a source snippet when the warning's file or the context's fallback is readable.
/// Warnings in one context share source text; missing files remain source-less.
fn build_warning_report(
    message: String,
    advice: Option<String>,
    location: Option<&SourceLocation>,
    context: &mut WarningReportContext<'_>,
) -> Report {
    let rich = location.and_then(|loc| {
        let path = loc.file.as_deref().or(context.file)?;
        let source_str = context.sources.load(path)?;
        let span = source_str.span(loc);
        let (line, column) = source_location_line_column(loc);
        Some(RichWarning {
            message: message.clone(),
            advice: advice.clone(),
            src: NamedSource::new(path.display().to_string(), source_str),
            span,
            position_advice: format!("warning occurred here (line {line}, column {column})"),
        })
    });

    match rich {
        Some(rich) => Report::new(rich),
        None => Report::new(PlainWarning { message, advice }),
    }
}

impl WarningReport for ParserWarning {
    fn to_report(&self, context: &mut WarningReportContext<'_>) -> Report {
        if self.severity() != DiagnosticSeverity::Warning {
            let level = if self.severity() == DiagnosticSeverity::Error {
                Severity::Error
            } else {
                Severity::Advice
            };
            let diagnostic = MietteDiagnostic::new(self.kind.to_string()).with_severity(level);
            if let Some(loc) = self.source_location()
                && let Some(path) = loc.file.as_deref().or(context.file)
                && let Some(source) = context.sources.load(path)
            {
                let label = LabeledSpan::new_primary_with_span(None, source.span(loc));
                return Report::new(diagnostic.with_label(label))
                    .with_source_code(NamedSource::new(path.display().to_string(), source));
            }
            return Report::new(diagnostic);
        }
        build_warning_report(
            self.kind.to_string(),
            self.advice().map(str::to_string),
            self.source_location(),
            context,
        )
    }
}

#[cfg(any(
    feature = "html",
    feature = "manpage",
    feature = "markdown",
    feature = "pdf",
    feature = "terminal"
))]
impl WarningReport for ConverterWarning {
    fn to_report(&self, context: &mut WarningReportContext<'_>) -> Report {
        build_warning_report(
            self.to_string(),
            self.advice().map(str::to_string),
            self.source_location(),
            context,
        )
    }
}

#[cfg(test)]
mod tests {
    use acdc_parser::Position;

    use super::*;
    #[cfg(feature = "execute")]
    use crate::error::LocatedError;

    #[test]
    fn warning_reports_reuse_the_first_source_snapshot() -> Result<(), Box<dyn std::error::Error>> {
        let file = tempfile::NamedTempFile::new()?;
        std::fs::write(file.path(), "original source\n")?;
        let location =
            SourceLocation::at_position(Some(file.path().to_owned()), Position::new(1, 1));
        let mut context = WarningReportContext::new();
        let first = build_warning_report("first".into(), None, Some(&location), &mut context);
        std::fs::write(file.path(), "changed source\n")?;
        let second = build_warning_report("second".into(), None, Some(&location), &mut context);
        let first = first
            .downcast_ref::<RichWarning>()
            .ok_or("missing first source")?;
        let second = second
            .downcast_ref::<RichWarning>()
            .ok_or("missing second source")?;
        assert_eq!(second.src.inner().as_str(), "original source\n");
        assert!(Arc::ptr_eq(first.src.inner(), second.src.inner()));
        Ok(())
    }

    #[test]
    fn warning_reports_cache_unreadable_sources() -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("missing.adoc");
        let location = SourceLocation::at_position(Some(path.clone()), Position::new(1, 1));
        let mut context = WarningReportContext::new();
        let first = build_warning_report("first".into(), None, Some(&location), &mut context);
        std::fs::write(path, "created later\n")?;
        let second = build_warning_report("second".into(), None, Some(&location), &mut context);
        assert!(first.downcast_ref::<PlainWarning>().is_some());
        assert!(second.downcast_ref::<PlainWarning>().is_some());
        Ok(())
    }

    #[cfg(feature = "execute")]
    #[test]
    fn execution_failures_share_one_source_allocation_per_file()
    -> Result<(), Box<dyn std::error::Error>> {
        let file = tempfile::NamedTempFile::new()?;
        std::fs::write(file.path(), "first\nsecond\n")?;
        let location =
            SourceLocation::at_position(Some(file.path().to_owned()), Position::new(1, 1));
        let mut cache = SourceCache::default();
        let first =
            LocatedError::with_cached_source(std::io::Error::other("first"), &location, &mut cache);
        let second = LocatedError::with_cached_source(
            std::io::Error::other("second"),
            &location,
            &mut cache,
        );
        let first = first
            .locations
            .first()
            .and_then(|context| context.src.as_ref())
            .ok_or("missing first source")?;
        let second = second
            .locations
            .first()
            .and_then(|context| context.src.as_ref())
            .ok_or("missing second source")?;

        assert!(Arc::ptr_eq(first.inner(), second.inner()));
        assert_eq!(cache.sources.len(), 1);
        Ok(())
    }
}
