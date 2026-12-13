use std::{
    io::{self, Read},
    path::{Path, PathBuf},
};

use acdc_parser::{CompatibilityMode, Options, ParseTimings, SafeMode};

use super::json::{self, Error, Format};

/// Parse a document or inline fragment into native JSON or checked ASG
#[derive(clap::Args)]
pub(crate) struct Args {
    /// Input file, or - for stdin
    #[arg(default_value = "-")]
    input: PathBuf,
    /// Native AST JSON, pinned upstream ASG, or the acdc ASG v1 extension
    #[arg(long, value_enum, default_value = "native-json")]
    format: Format,
    /// Document blocks or an inline fragment
    #[arg(long = "type", value_enum, default_value = "block")]
    kind: InputKind,
    /// Language rules: asciidoctor or draft
    #[arg(long, value_name = "MODE", default_value_t = CompatibilityMode::default())]
    compatibility_mode: CompatibilityMode,
    /// Safe mode to use while parsing
    #[arg(short = 'S', long, default_value = "unsafe")]
    safe_mode: SafeMode,
    /// Maximum selected include text per document, in bytes
    #[arg(long, value_name = "BYTES", default_value_t = Options::default().max_total_include_bytes())]
    max_total_include_bytes: usize,

    #[command(flatten)]
    nesting: super::NestingArgs,

    /// Report elapsed parser stages in nanoseconds on stderr
    #[arg(short = 't', long)]
    timings: bool,

    /// Output file, or - for stdout
    #[arg(short = 'o', long, default_value = "-")]
    output: PathBuf,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum InputKind {
    Block,
    Inline,
}

pub(crate) fn run(args: &Args) -> Result<(), Error> {
    args.format.check_available()?;
    let options = Options::builder()
        .with_compatibility_mode(args.compatibility_mode)
        .with_safe_mode(args.safe_mode)
        .with_timings(args.timings)
        .with_max_total_include_bytes(args.max_total_include_bytes)
        .with_nesting_limits(args.nesting.limits())
        .build()
        .map_err(acdc_parser::Error::from)?;
    let value = match args.kind {
        InputKind::Block => {
            let parsed = if args.input == Path::new("-") {
                acdc_parser::parse_from_reader(io::stdin().lock(), &options)?
            } else {
                acdc_parser::parse_file(&args.input, &options)?
            };
            report_timings(&args.input, parsed.timings());
            json::warnings(parsed.warnings())?;
            json::document(parsed.document(), args.format)?
        }
        InputKind::Inline => {
            let mut source = String::new();
            if args.input == Path::new("-") {
                io::stdin().lock().read_to_string(&mut source)?;
            } else {
                source = std::fs::read_to_string(&args.input)?;
            }
            let parsed = acdc_parser::parse_inline(&source, &options)?;
            report_timings(&args.input, parsed.timings());
            json::warnings(parsed.warnings())?;
            json::inlines(&parsed, args.format)?
        }
    };
    json::write(&value, &args.output)
}

pub(super) fn report_timings(input: &Path, timings: Option<&ParseTimings>) {
    let Some(timings) = timings else { return };
    let read = timings
        .read
        .map(|d| format!(" read={}ns", d.as_nanos()))
        .unwrap_or_default();
    let stages = match timings.preprocess {
        Some(duration) => format!(
            "preprocess={}ns parse={}ns",
            duration.as_nanos(),
            timings.parse.as_nanos()
        ),
        None if timings.read.is_some() => {
            format!("preprocess+parse={}ns", timings.parse.as_nanos())
        }
        None => format!("parse={}ns", timings.parse.as_nanos()),
    };
    eprintln!(
        "  Parser {}{read} {stages} total={}ns",
        input.display(),
        timings.total.as_nanos()
    );
}
