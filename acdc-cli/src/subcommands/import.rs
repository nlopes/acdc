use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};

use acdc_import_markdown::{Variant, import};
use clap::ValueEnum;
use miette::{Context, IntoDiagnostic, Result, miette};

use super::{DiagnosticSummary, FailureLevel};

#[derive(Clone, Copy, ValueEnum)]
enum MarkdownVariant {
    /// GitHub Flavored Markdown, including tables, task lists and alerts
    Gfm,
    /// `CommonMark` without GitHub extensions
    #[value(name = "commonmark")]
    CommonMark,
}

/// Import Markdown as editable `AsciiDoc` source
#[derive(clap::Args)]
pub(crate) struct Args {
    /// Input Markdown dialect
    #[arg(long, value_enum, default_value_t = MarkdownVariant::Gfm)]
    variant: MarkdownVariant,

    /// Markdown input file, or - for stdin
    #[arg(required_unless_present = "stdin", conflicts_with = "stdin")]
    input: Option<PathBuf>,

    /// Read Markdown from stdin
    #[arg(long)]
    stdin: bool,

    /// Write to a new file, or - for stdout. Defaults to a sibling .adoc file or stdout for stdin
    #[arg(short = 'o', long = "out-file", value_name = "FILE")]
    out_file: Option<PathBuf>,

    /// Exit with status 1 at or above this diagnostic level. Keep the imported document
    #[arg(
        long,
        value_enum,
        ignore_case = true,
        value_name = "LEVEL",
        default_value = "fatal"
    )]
    failure_level: FailureLevel,

    /// Equivalent to --failure-level warn
    #[arg(long, conflicts_with = "failure_level")]
    fail_on_warnings: bool,
}

pub(crate) fn run(args: &Args) -> Result<ExitCode> {
    let input = args.input.as_deref().filter(|path| *path != Path::new("-"));
    let markdown = if let Some(path) = input {
        fs::read_to_string(path)
            .into_diagnostic()
            .wrap_err_with(|| format!("Cannot read {}", path.display()))?
    } else {
        let mut source = String::new();
        io::stdin()
            .lock()
            .read_to_string(&mut source)
            .into_diagnostic()?;
        source
    };
    let variant = match args.variant {
        MarkdownVariant::Gfm => Variant::Gfm,
        MarkdownVariant::CommonMark => Variant::CommonMark,
    };
    let result = import(&markdown, variant);
    let mut diagnostics = DiagnosticSummary::default();
    for warning in &result.warnings {
        diagnostics.record(FailureLevel::Warn);
        if let Some(location) = warning.source_location() {
            let path = input.unwrap_or_else(|| Path::new("<stdin>"));
            let start = &location.location.start;
            eprintln!(
                "warning: {}:{}:{}: {}",
                path.display(),
                start.line,
                start.column,
                warning.message
            );
        } else {
            eprintln!("warning: {}", warning.message);
        }
        if let Some(advice) = warning.advice() {
            eprintln!("  {advice}");
        }
    }

    let output = args
        .out_file
        .clone()
        .or_else(|| input.map(|path| path.with_extension("adoc")))
        .filter(|path| path != Path::new("-"));
    if let Some(path) = output {
        // Imported sources may already have hand edits. Never truncate them.
        File::create_new(&path)
            .and_then(|mut file| file.write_all(result.asciidoc.as_bytes()))
            .into_diagnostic()
            .wrap_err_with(|| format!("Cannot write new file {}", path.display()))?;
    } else {
        let mut stdout = io::stdout().lock();
        stdout
            .write_all(result.asciidoc.as_bytes())
            .into_diagnostic()?;
        stdout.flush().into_diagnostic()?;
    }
    if args.fail_on_warnings && diagnostics.fails(FailureLevel::Warn) {
        return Err(miette!(
            "import emitted warnings and --fail-on-warnings is set"
        ));
    }
    Ok(diagnostics.exit_code(args.failure_level))
}
