#[cfg(any(feature = "inspect", feature = "execute"))]
use std::io::{self, Write};
use std::{ops::AddAssign, process::ExitCode};

use acdc_parser::DiagnosticSeverity;
#[cfg(any(feature = "inspect", feature = "execute"))]
use acdc_parser::Warning;

pub(super) mod json;
pub(super) mod parse;

#[cfg(any(
    feature = "html",
    feature = "manpage",
    feature = "markdown",
    feature = "pdf",
    feature = "terminal"
))]
pub(super) mod convert;

#[cfg(feature = "execute")]
pub(super) mod execute;

#[cfg(feature = "import-markdown")]
pub(super) mod import;

#[cfg(feature = "inspect")]
pub(super) mod inspect;

#[cfg(feature = "lint")]
pub(super) mod lint;

#[cfg(feature = "tck")]
pub(super) mod tck;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, clap::ValueEnum)]
enum FailureLevel {
    Info,
    #[value(alias = "warning")]
    Warn,
    Error,
    Fatal,
}

impl From<DiagnosticSeverity> for FailureLevel {
    fn from(severity: DiagnosticSeverity) -> Self {
        if severity == DiagnosticSeverity::Info {
            Self::Info
        } else if severity == DiagnosticSeverity::Error {
            Self::Error
        } else {
            Self::Warn
        }
    }
}

#[derive(Default)]
struct DiagnosticSummary {
    highest: Option<FailureLevel>,
    // Keep the count for the existing --fail-on-warnings summary.
    warning_count: usize,
}

impl DiagnosticSummary {
    fn record(&mut self, level: FailureLevel) {
        self.highest = self.highest.max(Some(level));
        self.warning_count += usize::from(level >= FailureLevel::Warn);
    }

    fn fails(&self, threshold: FailureLevel) -> bool {
        self.highest.is_some_and(|level| level >= threshold)
    }

    fn exit_code(&self, threshold: FailureLevel) -> ExitCode {
        if self.fails(threshold) {
            ExitCode::FAILURE
        } else {
            ExitCode::SUCCESS
        }
    }
}

impl AddAssign for DiagnosticSummary {
    fn add_assign(&mut self, other: Self) {
        self.highest = self.highest.max(other.highest);
        self.warning_count += other.warning_count;
    }
}

#[cfg(any(feature = "inspect", feature = "execute"))]
fn report_parser_diagnostics(warnings: &[Warning]) -> io::Result<DiagnosticSummary> {
    use crate::error::warning::{WarningReport, WarningReportContext};

    let mut context = WarningReportContext::new();
    let mut stderr = io::stderr().lock();
    let mut diagnostics = DiagnosticSummary::default();
    for warning in warnings {
        writeln!(stderr, "{:?}", warning.to_report(&mut context))?;
        diagnostics.record(warning.severity().into());
    }
    Ok(diagnostics)
}

#[derive(Debug, clap::Args)]
struct NestingArgs {
    /// Maximum inline grammar depth. Deeper markup stays as text and produces a warning
    #[arg(long, value_name = "LEVELS", default_value_t = acdc_parser::NestingLimits::default().inline)]
    max_inline_depth: usize,

    /// Maximum block depth, counting a top-level block as one. Deeper blocks are errors
    #[arg(long, value_name = "LEVELS", default_value_t = acdc_parser::NestingLimits::default().block)]
    max_block_depth: usize,
}

impl NestingArgs {
    fn limits(&self) -> acdc_parser::NestingLimits {
        acdc_parser::NestingLimits {
            inline: self.max_inline_depth,
            block: self.max_block_depth,
        }
    }
}
