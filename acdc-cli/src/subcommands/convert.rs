use miette::Result as MietteResult;
use std::{
    borrow::Cow,
    collections::HashMap,
    error::Error,
    fmt::Display,
    io::BufReader,
    path::{Path, PathBuf},
    process::ExitCode,
    time::{Duration, Instant},
};

// `Converter::new` on these backends' converters, and in tests, needs the trait in scope; HTML
// has its own constructor.
#[cfg(any(
    test,
    feature = "manpage",
    feature = "markdown",
    feature = "pdf",
    feature = "terminal"
))]
use acdc_converters_core::Converter as _;
use acdc_converters_core::{
    ConversionResult, Doctype, GeneratorMetadata, Options, OutputDestination, TimingFormat,
    pipeline::{ExtensionCatalog, Extensions, Pipeline, PipelineTimings},
};
#[cfg(feature = "html")]
use acdc_converters_html::HtmlVariant;
#[cfg(feature = "markdown")]
use acdc_converters_markdown::MarkdownVariant;
#[cfg(feature = "pdf")]
use acdc_converters_pdf::{PageOrientation, PageSize, PdfOptions, ThemeFormat};
#[cfg(feature = "terminal")]
use acdc_converters_terminal::Error as TerminalError;
use acdc_parser::{
    AttributeValue, CompatibilityMode, Options as ParserOptions, OptionsBuilder, ParseResult,
    ParseTimings, SafeMode, Warning,
};

use clap::{ArgAction, Args as ClapArgs, ValueEnum};
use indexmap::IndexMap;
use rayon::prelude::*;

use super::{DiagnosticSummary, FailureLevel};
use crate::{
    error::{self, WarningReport, WarningReportContext},
    timing::{
        convert::{TimingEntry, render_extension_timings, render_summary},
        parser_report, report_timings, timing_format,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum TimingMode {
    Summary,
    Detailed,
}

#[cfg(test)]
#[path = "convert/pipeline_tests.rs"]
mod pipeline_tests;

/// Convert `AsciiDoc` documents to various output formats
#[derive(ClapArgs, Debug)]
#[cfg_attr(feature = "pdf", command(group(clap::ArgGroup::new("theme_or_export").args(["theme", "emit_theme_config"]).multiple(true))))]
#[allow(clippy::struct_excessive_bools)] // CLI flags are naturally booleans
pub(crate) struct Args {
    /// Language rules: asciidoctor or draft
    #[arg(long, value_name = "MODE", default_value_t = CompatibilityMode::default())]
    compatibility_mode: CompatibilityMode,

    /// Input from stdin
    #[arg(long, conflicts_with = "files")]
    stdin: bool,

    /// Output file (default: based on path of input file); use - to output to STDOUT
    ///
    /// When specified, output is written to this file instead of deriving
    /// the output path from the input file. If multiple input files are
    /// provided with this option, only the first file is processed.
    #[arg(short = 'o', long = "out-file", value_name = "FILE")]
    out_file: Option<String>,

    /// Files to convert.
    #[arg(conflicts_with = "stdin", required_unless_present = "stdin")]
    files: Vec<PathBuf>,

    /// Enable a compiled extension for each document (repeatable)
    // Hidden until this build accepts an extension package name.
    #[arg(
        long = "extension",
        value_name = "NAME",
        action = ArgAction::Append,
        hide = extension_flag_hidden()
    )]
    extensions: Vec<String>,

    /// Backend output format
    ///
    /// `html` is the default when its feature is compiled in; otherwise
    /// `--backend` must be supplied explicitly.
    #[arg(short = 'b', long, value_enum)]
    #[cfg_attr(feature = "html", arg(default_value_t = BackendArg::Html))]
    backend: BackendArg,

    /// Backend output variant
    ///
    /// Selects an alternative output style for the chosen backend.
    #[cfg_attr(any(feature = "html", feature = "markdown"), arg(long, value_enum))]
    #[cfg_attr(not(any(feature = "html", feature = "markdown")), arg(skip))]
    variant: Option<VariantArg>,

    /// Document type to use when converting document
    #[arg(short = 'd', long, value_parser = clap::value_parser!(Doctype), default_value = "article")]
    doctype: Doctype,

    /// Set safe mode to safe
    #[arg(long, conflicts_with = "safe_mode")]
    safe: bool,

    /// Safe mode to use when converting document
    #[arg(short = 'S', long, value_parser = clap::value_parser!(SafeMode), default_value = "unsafe", conflicts_with = "safe")]
    safe_mode: SafeMode,

    /// Maximum selected include text per document, in bytes (64 MiB by default)
    ///
    /// Zero permits only empty selections. The 10 MiB per-include limit still applies.
    #[arg(long, value_name = "BYTES", default_value_t = ParserOptions::default().max_total_include_bytes())]
    max_total_include_bytes: usize,

    #[command(flatten)]
    nesting: super::NestingArgs,

    /// Show timings in nanoseconds. Use --timings=detailed for parser stages and extension callbacks
    #[arg(short = 't', long, value_enum, num_args = 0..=1, require_equals = true, default_missing_value = "summary")]
    timings: Option<TimingMode>,

    /// Choose ns, µs, ms or s for each duration instead of exact nanoseconds
    #[arg(long, requires = "timings")]
    human_readable: bool,

    /// Extra directory of PDF fonts (`ttf`, `otf`, `ttc`, `otc`). Repeatable.
    #[cfg(feature = "pdf")]
    #[arg(long, value_name = "DIR")]
    font_dir: Vec<PathBuf>,

    /// Maximum simultaneous remote PDF image fetches (default: 2).
    ///
    /// Use 1 for sequential fetching. Source and byte quotas can reduce the batch
    /// size. Local images remain sequential. Remote fetching requires a build
    /// with the network feature.
    #[cfg(feature = "pdf")]
    #[arg(long, value_name = "COUNT")]
    image_concurrency: Option<std::num::NonZeroUsize>,

    /// Logo image (SVG or raster) shown in the PDF running header.
    #[cfg(feature = "pdf")]
    #[arg(long, value_name = "FILE")]
    logo: Option<PathBuf>,

    /// Title shown in the PDF running header.
    #[cfg(feature = "pdf")]
    #[arg(long, value_name = "TEXT")]
    title: Option<String>,

    /// Diagonal gray PDF watermark text stamped on every page.
    #[cfg(feature = "pdf")]
    #[arg(long, value_name = "TEXT")]
    watermark: Option<String>,

    /// Show the current date and time in the PDF footer watermark metadata.
    #[cfg(feature = "pdf")]
    #[arg(long)]
    watermark_timestamp: bool,

    /// PDF page size.
    #[cfg(feature = "pdf")]
    #[arg(long, value_enum, value_name = "SIZE")]
    page: Option<PdfPageArg>,

    /// PDF page layout.
    #[cfg(feature = "pdf")]
    #[arg(long, value_enum, value_name = "LAYOUT")]
    page_layout: Option<PdfPageLayoutArg>,

    /// PDF theme YAML file. Defaults to the bundled neutral theme.
    #[cfg(feature = "pdf")]
    #[arg(long, value_name = "FILE")]
    theme: Option<PathBuf>,

    /// PDF theme format. Asciidoctor settings are converted with warnings for unsupported styles.
    #[cfg(feature = "pdf")]
    #[arg(long, value_enum, value_name = "FORMAT", requires = "theme_or_export")]
    theme_format: Option<PdfThemeFormatArg>,

    /// Also write the full resolved PDF theme as native acdc YAML.
    ///
    /// Conversion still requires a document or --stdin. Document attributes
    /// and caller page overrides are not included in the file.
    #[cfg(feature = "pdf")]
    #[arg(long, value_name = "FILE")]
    emit_theme_config: Option<PathBuf>,

    /// Strip PDF branding chrome (page background, header, footer).
    #[cfg(feature = "pdf")]
    #[arg(long)]
    plain: bool,

    /// Prepend a PDF table of contents built from headings.
    #[cfg(feature = "pdf")]
    #[arg(long)]
    toc: bool,

    /// Also write the generated Typst markup to this path for debugging.
    #[cfg(feature = "pdf")]
    #[arg(long, value_name = "FILE")]
    emit_typst: Option<PathBuf>,

    /// Attributes to pass to the backend
    #[arg(
        short = 'a',
        long = "attribute",
        value_name = "NAME[=VALUE | !]",
        action = ArgAction::Append
    )]
    attributes: Vec<String>,

    /// Force file-qualified cross-references to resolve within this document
    ///
    /// Use for combined or partial sources that keep references to the original
    /// files. A nonempty fragment is required. Multi-letter URI schemes and //
    /// prefixes keep normal behavior; single-letter prefixes are Windows drives.
    /// Anchors must identify the intended local targets. This also redirects
    /// genuine external file references. It does not scope duplicate IDs,
    /// resolve Antora resource IDs, or change page-only references.
    #[arg(long = "force-local-file-xrefs")]
    force_local_file_xrefs: bool,

    /// Strict mode
    ///
    /// When enabled, some errors related with non-conformance (but still recoverable)
    /// will not allow conversion. For example, non-conforming manpage titles and
    /// unresolved PDF images or logos will cause conversion to fail instead of using
    /// fallback values.
    #[arg(long)]
    strict: bool,

    /// Exit with status 1 at or above this diagnostic level. Keep output and finish all selected inputs
    #[arg(
        long,
        value_enum,
        ignore_case = true,
        value_name = "LEVEL",
        default_value = "fatal"
    )]
    failure_level: FailureLevel,

    /// Equivalent to --failure-level warn
    ///
    /// Successful output is retained. Warnings do not stop other selected inputs.
    /// Pager warnings appear after the pager exits. This option can be used with
    /// --strict.
    #[arg(long, conflicts_with = "failure_level")]
    fail_on_warnings: bool,

    /// Warn about paragraphs that start with an unknown block macro
    ///
    /// A line such as `pagelsit::posts[]` has the block macro form, but acdc has
    /// no block macro with that name, so it renders as paragraph text. This
    /// reports the line's file and line. Built-in macros, escaped lines, and
    /// verbatim content don't warn.
    #[arg(long)]
    warn_unknown_block_macros: bool,

    /// Suppress enclosing document structure and output an embedded document
    ///
    /// The exact wrapper content omitted depends on the selected backend.
    #[arg(short = 'e', long)]
    embedded: bool,

    /// Disable automatic pager for terminal output
    ///
    /// By default, when using the terminal backend and stdout is a TTY,
    /// output is piped through a pager. Respects PAGER env var.
    /// Defaults to `less -FRX` on Unix, `more` on Windows.
    /// Set PAGER="" to disable without this flag.
    #[cfg(feature = "terminal")]
    #[arg(long)]
    no_pager: bool,

    /// When the terminal backend displays images
    ///
    /// `auto` displays images in kitty, Ghostty and Rex, recognized from
    /// `TERM`, `TERM_PROGRAM` or `KITTY_WINDOW_ID` without asking the
    /// terminal, and not inside tmux, screen or Zellij. `always` displays them
    /// in any terminal. `never` shows `[Image: alt]` instead, linked when the
    /// image has a `link` attribute and the terminal supports hyperlinks.
    /// Output written to a file always shows the alternative text.
    #[cfg(feature = "terminal-images")]
    #[arg(long, value_enum, value_name = "WHEN", default_value_t = ImageMode::Auto)]
    images: ImageMode,

    /// Open the output file(s) after conversion
    ///
    /// Uses the system's default application to open generated files.
    /// For HTML output, this typically opens a web browser.
    /// Ignored when output is stdout (`-o -`).
    #[arg(long)]
    open: bool,
}

impl Args {
    fn output_destination(&self) -> OutputDestination {
        self.out_file
            .as_ref()
            .map_or(OutputDestination::Derived, |s| {
                if s == "-" {
                    OutputDestination::Stdout
                } else {
                    OutputDestination::File(PathBuf::from(s))
                }
            })
    }

    #[cfg(feature = "pdf")]
    fn has_pdf_only_options(&self) -> bool {
        !self.font_dir.is_empty()
            || self.image_concurrency.is_some()
            || self.logo.is_some()
            || self.title.is_some()
            || self.watermark.is_some()
            || self.watermark_timestamp
            || self.page.is_some()
            || self.page_layout.is_some()
            || self.theme.is_some()
            || self.theme_format.is_some()
            || self.emit_theme_config.is_some()
            || self.plain
            || self.toc
            || self.emit_typst.is_some()
    }
}

/// An extension package compiled into this build: the name `--extension` takes and
/// the function that loads its registrations.
type BuiltInExtension = (&'static str, fn() -> MietteResult<Extensions>);

/// Packages `run` registers in the extension catalog.
const BUILT_IN_EXTENSIONS: &[BuiltInExtension] = &[
    // One `#[cfg(feature = "...")]` entry per package.
    #[cfg(feature = "lists")]
    ("lists", || {
        acdc_extensions_lists::registry()
            .map(Extensions::from)
            .map_err(|error| error::display(&error))
    }),
    #[cfg(feature = "html-terminal")]
    (
        "terminal",
        || Ok(acdc_converters_html::terminal_extension()),
    ),
];

/// `--extension` names handled outside the catalog, for packages configured per
/// input from their own options.
const CONFIGURED_EXTENSIONS: &[&str] = &[];

/// Keep `--extension` out of `--help` until the build accepts a package name.
const fn extension_flag_hidden() -> bool {
    BUILT_IN_EXTENSIONS.is_empty() && CONFIGURED_EXTENSIONS.is_empty()
}

fn built_in_catalog() -> MietteResult<ExtensionCatalog> {
    let mut catalog = ExtensionCatalog::default();
    for (name, load) in BUILT_IN_EXTENSIONS {
        catalog
            .register(*name, load()?)
            .map_err(|error| error::display(&error))?;
    }
    Ok(catalog)
}

pub(crate) fn run(args: &Args) -> MietteResult<ExitCode> {
    let available = if args.extensions.is_empty() {
        ExtensionCatalog::default()
    } else {
        built_in_catalog()?
    };
    run_with_extensions(args, &available)
}

fn run_with_extensions(args: &Args, available: &ExtensionCatalog) -> MietteResult<ExitCode> {
    let backend = args.backend.resolve(args.variant)?;

    let extensions = available
        .select(&args.extensions)
        .map_err(|error| error::display(&error))?;

    #[cfg(feature = "pdf")]
    validate_pdf_options(args, backend)?;

    let safe_mode = if args.safe {
        SafeMode::Safe
    } else {
        args.safe_mode
    };

    let output_destination = args.output_destination();

    let options = Options::builder()
        .generator_metadata(GeneratorMetadata::new(
            env!("CARGO_BIN_NAME"),
            env!("CARGO_PKG_VERSION"),
        ))
        .doctype(args.doctype)
        .safe_mode(safe_mode)
        .timings(args.timings.is_some())
        .timing_format(timing_format(args.human_readable))
        .embedded(args.embedded)
        .output_destination(output_destination.clone())
        .build();

    let document_attributes = build_parser_options(args, &options);
    let summary = match backend {
        #[cfg(feature = "html")]
        Backend::Html(variant) => run_converter::<acdc_converters_html::Converter, _>(
            args,
            &options,
            document_attributes,
            extensions.as_ref(),
            move |opts, attrs| {
                acdc_converters_html::Converter::new_with_variant(opts, attrs, variant)
            },
        ),

        #[cfg(feature = "terminal")]
        Backend::Terminal => {
            // Terminal outputs to stdout with optional pager support
            run_terminal_with_pager(args, &options, document_attributes, extensions.as_ref())
                .map_err(|e| error::display(&e))
        }

        #[cfg(feature = "manpage")]
        Backend::Manpage => run_converter::<acdc_converters_manpage::Converter, _>(
            args,
            &options,
            document_attributes,
            extensions.as_ref(),
            acdc_converters_manpage::Converter::new,
        ),

        #[cfg(feature = "markdown")]
        Backend::Markdown(variant) => run_converter::<acdc_converters_markdown::Converter, _>(
            args,
            &options,
            document_attributes,
            extensions.as_ref(),
            move |opts, attrs| {
                acdc_converters_markdown::Converter::new(opts, attrs)
                    .map(|converter| converter.with_variant(variant))
            },
        ),

        #[cfg(feature = "pdf")]
        Backend::Pdf => {
            // Stdin and --out-file both convert just one document.
            let batch = if args.files.len() <= 1 || args.out_file.is_some() {
                None
            } else {
                let concurrent = args.files.len().min(rayon::current_num_threads());
                Some(acdc_converters_pdf::ImageBatch::new(concurrent))
            };
            let pdf_options = pdf_options_from_args(args);
            run_converter::<acdc_converters_pdf::Converter, _>(
                args,
                &options,
                document_attributes,
                extensions.as_ref(),
                move |opts, attrs| {
                    let mut converter = acdc_converters_pdf::Converter::new(opts, attrs)?
                        .with_pdf_options(pdf_options.clone());
                    if let Some(batch) = &batch {
                        converter = converter.with_image_batch(batch);
                    }
                    Ok(converter)
                },
            )
        }
    };

    summary?.finish(args, &output_destination)
}

#[cfg(feature = "pdf")]
fn validate_pdf_options(args: &Args, backend: Backend) -> MietteResult<()> {
    if matches!(backend, Backend::Pdf) {
        if args.emit_typst.is_some() && !args.stdin && args.files.len() > 1 {
            return Err(miette::miette!(
                "--emit-typst can only be used with a single input file"
            ));
        }
        if let Some(path) = &args.emit_theme_config {
            for source in args
                .files
                .iter()
                .chain(args.theme.iter())
                .chain(args.emit_typst.iter())
            {
                if paths_match(path, source) {
                    return Err(miette::miette!(
                        "--emit-theme-config must use a different path from input and Typst files"
                    ));
                }
            }
            if args
                .out_file
                .as_deref()
                .filter(|path| *path != "-")
                .is_some_and(|output| paths_match(path, Path::new(output)))
                || args.out_file.is_none()
                    && args
                        .files
                        .iter()
                        .any(|file| paths_match(path, &file.with_extension("pdf")))
            {
                return Err(miette::miette!(
                    "--emit-theme-config must use a different path from PDF output"
                ));
            }
        }
        return Ok(());
    }

    if args.has_pdf_only_options() {
        return Err(miette::miette!(
            "PDF-only options such as --font-dir, --logo, --title, --watermark, \
             --watermark-timestamp, --page, --page-layout, --theme, --plain, --toc, \
             --emit-typst, --emit-theme-config, and --image-concurrency require `--backend pdf`"
        ));
    }
    Ok(())
}

#[cfg(feature = "pdf")]
fn pdf_options_from_args(args: &Args) -> PdfOptions {
    PdfOptions {
        font_dirs: args.font_dir.clone(),
        remote_image_concurrency: args.image_concurrency.map(std::num::NonZeroUsize::get),
        logo: args.logo.clone(),
        title: args.title.clone(),
        watermark: args.watermark.clone(),
        watermark_timestamp: args
            .watermark_timestamp
            .then(|| chrono::Local::now().format("%Y-%m-%d %H:%M").to_string()),
        page: args.page.map(PdfPageArg::to_page_size),
        page_layout: args.page_layout.map(PdfPageLayoutArg::to_page_layout),
        page_margin: None,
        theme: args.theme.clone(),
        theme_format: args
            .theme_format
            .map_or(ThemeFormat::Acdc, PdfThemeFormatArg::to_theme_format),
        emit_theme_config: args.emit_theme_config.clone(),
        plain: args.plain,
        toc: args.toc,
        strict_assets: args.strict,
        emit_typst: args.emit_typst.clone(),
    }
}

#[cfg(feature = "pdf")]
fn paths_match(first: &Path, second: &Path) -> bool {
    let resolved = |path: &Path| {
        path.canonicalize().ok().or_else(|| {
            let parent = path
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."));
            Some(parent.canonicalize().ok()?.join(path.file_name()?))
        })
    };
    first == second
        || matches!((resolved(first), resolved(second)), (Some(first), Some(second)) if first == second)
}

fn open_output_files<E>(
    paths: &[PathBuf],
    output_destination: &OutputDestination,
    mut opener: impl FnMut(&Path) -> Result<(), E>,
) where
    E: Display,
{
    if matches!(output_destination, OutputDestination::Stdout) {
        tracing::warn!("--open ignored when output is stdout");
        eprintln!("Warning: --open ignored when output is stdout");
        return;
    }

    if paths.is_empty() {
        tracing::warn!("--open ignored because conversion produced no output file");
        eprintln!("Warning: --open ignored because conversion produced no output file");
        return;
    }

    for path in paths {
        if let Err(error) = opener(path) {
            tracing::error!(%error, path = %path.display(), "could not open output file");
            eprintln!("Warning: could not open {}: {error}", path.display());
        }
    }
}

#[cfg(feature = "pdf")]
fn single_pdf_workers(args: &Args, source: &str) -> usize {
    // Export can process images and whole pages in parallel, even when
    // the input is short. These are scheduling hints only. A match in a
    // code example just leaves more workers available to Typst.
    if source.len() > 128 * 1024
        || args.logo.is_some()
        || args.doctype == Doctype::Book
        || ["image:", "video:", "icon:", "<<<"]
            .iter()
            .any(|marker| source.contains(marker))
    {
        8
    } else if source.len() <= 1024 {
        1
    } else {
        2
    }
}

#[cfg(feature = "pdf")]
fn configure_single_pdf_workers(args: &Args, parsed: &ParseResult) {
    if args.backend != BackendArg::Pdf
        || std::env::var_os("RAYON_NUM_THREADS").is_some()
        || std::env::var_os("RAYON_RS_NUM_CPUS").is_some()
    {
        return;
    }
    // An include can turn a short file into a book.
    let workers = single_pdf_workers(args, parsed.preprocessed_source());
    if !std::thread::available_parallelism().is_ok_and(|n| n.get() > workers) {
        return;
    }

    // This CLI runs one command. Count the calling thread as a worker and
    // leave an already initialized pool alone.
    let _ = rayon::ThreadPoolBuilder::new()
        .num_threads(workers)
        .use_current_thread()
        .build_global();
}

fn selected_input_files(args: &Args) -> &[PathBuf] {
    match (args.out_file.as_ref(), args.files.as_slice()) {
        (Some(_), [first, _, ..]) => {
            eprintln!(
                "Warning: --out-file specified with multiple input files; only processing first file"
            );
            std::slice::from_ref(first)
        }
        _ => &args.files,
    }
}

fn configure_pipeline<P: acdc_converters_core::Converter<'static>>(
    converter: P,
    extensions: Option<&Extensions>,
    timed: bool,
) -> Pipeline<P> {
    let mut pipeline = Pipeline::new(converter);
    if let Some(registrations) = extensions {
        pipeline = pipeline.with_extensions(registrations.clone());
        if timed {
            pipeline = pipeline.with_timings(true);
        }
    }
    pipeline
}

/// Run a converter against the inputs. The factory supplies backend-specific
/// settings, such as HTML or Markdown variants.
#[tracing::instrument(skip(base_options, document_attributes, make_converter))]
fn run_converter<P, F>(
    args: &Args,
    base_options: &Options,
    document_attributes: OptionsBuilder,
    extensions: Option<&Extensions>,
    make_converter: F,
) -> MietteResult<ConversionSummary>
where
    P: acdc_converters_core::Converter<'static>,
    P::Error: Send + 'static,
    F: Fn(Options, OptionsBuilder) -> Result<P, P::Error> + Send + Sync,
{
    // Handle stdin separately (no parallelization)
    if args.stdin {
        let converter = configure_pipeline(
            make_converter(base_options.clone(), document_attributes)
                .map_err(|e| error::display(&e))?,
            extensions,
            base_options.timings(),
        );
        let stdin = std::io::stdin();
        return convert_reader(args, &converter, BufReader::new(stdin.lock()));
    }

    // When --out-file is specified with multiple files, only process the first file
    // (matches asciidoctor behavior)
    let files_to_process = selected_input_files(args);

    // Single-file fast path: skip rayon thread pool overhead entirely
    if let [file] = files_to_process {
        let converter = configure_pipeline(
            make_converter(base_options.clone(), document_attributes)
                .map_err(|e| error::display(&e))?,
            extensions,
            base_options.timings(),
        );
        let parse_result = parse_with_report(&converter, file, || converter.parse_file(file));
        let mut parser_diagnostics = DiagnosticSummary::default();
        let parse_result = parse_result.map(|mut parsed| {
            #[cfg(feature = "pdf")]
            configure_single_pdf_workers(args, &parsed);
            parser_diagnostics = parsed
                .take_warnings()
                .render(WarningRenderContext::new().with_file(file));
            parsed
        });
        let mut summary = vec![convert_parse_result(
            (file.clone(), parse_result, None),
            &converter,
        )]
        .report(args.timings, base_options.timing_format())?;
        summary.diagnostics += parser_diagnostics;
        return Ok(summary);
    }

    run_multi_file::<P, _>(
        args,
        base_options,
        &document_attributes,
        extensions,
        make_converter,
    )
}

fn report_extension_timings<P: acdc_converters_core::Converter<'static>>(
    pipeline: &Pipeline<P>,
    mode: Option<TimingMode>,
) {
    if let Some(timings) = pipeline.timings() {
        render_extension_timings(
            &timings,
            mode == Some(TimingMode::Detailed),
            pipeline.converter().options().timing_format(),
        );
    }
}

fn detailed_parser_timings<P: acdc_converters_core::Converter<'static>>(
    pipeline: &Pipeline<P>,
) -> bool {
    // The pipeline also collects parser timings for extensions in summary mode.
    pipeline.converter().parser_options().timings()
}

fn attempt_timings(result: &Result<ParseResult, acdc_parser::Error>) -> Option<&ParseTimings> {
    match result {
        Ok(parsed) => parsed.timings(),
        Err(error) => error.timings(),
    }
}

fn parse_with_report<P: acdc_converters_core::Converter<'static>>(
    pipeline: &Pipeline<P>,
    input: &Path,
    parse: impl FnOnce() -> Result<ParseResult, acdc_parser::Error>,
) -> Result<ParseResult, acdc_parser::Error> {
    let options = pipeline.converter().options();
    if !options.timings() {
        return parse();
    }
    let start = Instant::now();
    let result = parse();
    if detailed_parser_timings(pipeline) {
        report_timings(input, attempt_timings(&result), options.timing_format());
    } else if result.is_err() || input != Path::new("-") {
        let label = if result.is_ok() {
            "Parsed"
        } else {
            "Failed to parse"
        };
        eprintln!(
            "  {label} {} in {}",
            input.display(),
            options.timing_format().format(start.elapsed())
        );
    }
    result
}

fn convert_reader<P>(
    args: &Args,
    converter: &Pipeline<P>,
    reader: impl std::io::Read,
) -> MietteResult<ConversionSummary>
where
    P: acdc_converters_core::Converter<'static>,
    P::Error: 'static,
{
    let result = parse_with_report(converter, Path::new("-"), || {
        converter.parse_from_reader(reader)
    })
    .map_err(|error| error::display(&error))
    .and_then(|parsed| {
        #[cfg(feature = "pdf")]
        configure_single_pdf_workers(args, &parsed);
        let mut summary = ConversionSummary {
            diagnostics: parsed.warnings().render(WarningRenderContext::new()),
            ..ConversionSummary::default()
        };
        let result = converter
            .convert(parsed.document(), None)
            .map_err(|error| error::display(&error))?;
        summary.record(result, WarningRenderContext::new());
        Ok(summary)
    });
    report_extension_timings(converter, args.timings);
    result
}

// The single-file path above has already handled --out-file.
fn map_batch<T: Send, E: Send>(
    args: &Args,
    convert: impl Fn(&PathBuf) -> Result<T, E> + Sync + Send,
) -> Result<Vec<T>, E> {
    #[cfg(feature = "pdf")]
    if args.backend == BackendArg::Pdf && args.files.len() > rayon::current_num_threads() {
        // PDF export yields to Rayon while waiting for its own jobs. A split
        // slice can start another document on that same stack. The bridge
        // pulls work only from the outermost loop on each worker, so a slow
        // file doesn't hold up other workers or keep more documents alive.
        let mut results = args
            .files
            .iter()
            .enumerate()
            .par_bridge()
            .map(|(index, file)| convert(file).map(|result| (index, result)))
            .collect::<Result<Vec<_>, _>>()?;
        // par_bridge does not preserve input order. Diagnostics, timings and
        // --open must still follow the command line.
        results.sort_unstable_by_key(|(index, _)| *index);
        return Ok(results.into_iter().map(|(_, result)| result).collect());
    }

    args.files.par_iter().map(convert).collect()
}

fn run_multi_file<P, F>(
    args: &Args,
    base_options: &Options,
    document_attributes: &OptionsBuilder,
    extensions: Option<&Extensions>,
    make_converter: F,
) -> MietteResult<ConversionSummary>
where
    P: acdc_converters_core::Converter<'static>,
    P::Error: Send + 'static,
    F: Fn(Options, OptionsBuilder) -> Result<P, P::Error> + Send + Sync,
{
    let show_timings = base_options.timings();
    let multi_file = args.files.len() > 1;
    let wall_clock_start = show_timings.then(Instant::now);

    // Parse and convert each document in one worker so parsed arenas are bounded
    // by the active Rayon worker set rather than retained for the whole batch.
    //
    // For multi-file + timings: suppress the converter's per-file timing output since
    // we'll print a summary table instead.
    let converter_options = if show_timings && multi_file {
        base_options.clone().into_builder().timings(false).build()
    } else {
        base_options.clone()
    };

    let file_results = map_batch(args, |file| -> Result<_, P::Error> {
        let converter = configure_pipeline(
            make_converter(converter_options.clone(), document_attributes.clone())?,
            extensions,
            show_timings,
        );
        let entry = if show_timings {
            let now = Instant::now();
            let result = converter.parse_file(file);
            (file.clone(), result, Some(now.elapsed()))
        } else {
            let result = converter.parse_file(file);
            (file.clone(), result, None)
        };
        Ok(convert_parse_result(entry, &converter))
    })
    .map_err(|e| error::display(&e))?;

    if show_timings && multi_file {
        let wall_clock = wall_clock_start.map(|s| s.elapsed());
        let timing_entries: Vec<_> = file_results
            .iter()
            .filter_map(FileResult::timing_entry)
            .collect();
        render_summary(&timing_entries, wall_clock, base_options.timing_format());
    }

    file_results.report(args.timings, base_options.timing_format())
}

fn convert_parse_result<P>(
    (file, parse_result, parse_dur): TimedParseResult,
    converter: &Pipeline<P>,
) -> FileResult<P::Error>
where
    P: acdc_converters_core::Converter<'static>,
{
    // Single-file runs already reported parser timings in parse_with_report.
    let timed = parse_dur.is_some();
    let parser_timings = if timed && detailed_parser_timings(converter) {
        attempt_timings(&parse_result).map(|timings| {
            parser_report(
                &file,
                timings,
                converter.converter().options().timing_format(),
            )
        })
    } else {
        None
    };
    let now = (timed && parse_result.is_ok()).then(Instant::now);
    let (result, parser_warnings) = match parse_result {
        Ok(mut parsed) => {
            let parser_warnings = parsed.take_warnings();
            let result = converter.convert(parsed.document(), Some(&file));
            (result, parser_warnings)
        }
        Err(error) => (Err(error.into()), Vec::new()),
    };
    let convert_dur = now.map(|start| start.elapsed());

    FileResult {
        path: file,
        result,
        parser_warnings,
        parser_timings,
        extension_timings: converter.timings(),
        parse_dur,
        convert_dur,
    }
}

struct FileResult<E> {
    path: PathBuf,
    result: Result<ConversionResult, E>,
    parser_warnings: Vec<Warning>,
    parser_timings: Option<String>,
    extension_timings: Option<PipelineTimings>,
    parse_dur: Option<Duration>,
    convert_dur: Option<Duration>,
}

impl<E> FileResult<E> {
    fn timing_entry(&self) -> Option<TimingEntry> {
        Some(TimingEntry {
            path: self.path.clone(),
            parse: self.parse_dur?,
            convert: self.convert_dur,
        })
    }
}

#[derive(Default)]
struct ConversionSummary {
    output_paths: Vec<PathBuf>,
    diagnostics: DiagnosticSummary,
}

impl ConversionSummary {
    fn record(&mut self, result: ConversionResult, context: WarningRenderContext<'_>) {
        let (output_path, warnings) = result.into_parts();
        self.diagnostics += warnings.render(context);
        self.output_paths.extend(output_path);
    }

    fn finish(&self, args: &Args, destination: &OutputDestination) -> MietteResult<ExitCode> {
        if args.fail_on_warnings && self.diagnostics.fails(FailureLevel::Warn) {
            let count = self.diagnostics.warning_count;
            let label = if count == 1 { "warning" } else { "warnings" };
            return Err(miette::miette!(
                "conversion emitted {count} {label}; --fail-on-warnings is set"
            ));
        }
        if self.diagnostics.fails(args.failure_level) {
            return Ok(ExitCode::FAILURE);
        }
        if args.open {
            open_output_files(&self.output_paths, destination, |path| open::that(path));
        }
        Ok(ExitCode::SUCCESS)
    }
}

trait FileResultsReporter {
    fn report(
        self,
        mode: Option<TimingMode>,
        units: TimingFormat,
    ) -> MietteResult<ConversionSummary>;
}

impl<E> FileResultsReporter for Vec<FileResult<E>>
where
    E: Error + 'static,
{
    fn report(
        self,
        mode: Option<TimingMode>,
        units: TimingFormat,
    ) -> MietteResult<ConversionSummary> {
        let mut summary = ConversionSummary::default();
        let mut errors = Vec::new();

        let mut timings = PipelineTimings::default();
        for file_result in self {
            if let Some(snapshot) = file_result.extension_timings {
                timings.merge(snapshot);
            }
            if let Some(line) = file_result.parser_timings {
                eprintln!("{line}");
            }
            summary.diagnostics += file_result
                .parser_warnings
                .render(WarningRenderContext::new().with_file(&file_result.path));
            match file_result.result {
                Ok(result) => {
                    summary.record(
                        result,
                        WarningRenderContext::new().with_file(&file_result.path),
                    );
                }
                Err(error) => errors.push((file_result.path, error)),
            }
        }

        render_extension_timings(&timings, mode == Some(TimingMode::Detailed), units);
        if !errors.is_empty() {
            eprintln!("\nFailed to process {} file(s):", errors.len());
            for (idx, (file, err)) in errors.iter().enumerate() {
                eprintln!("\n{}. File: {}", idx + 1, file.display());
                let report = error::display(err);
                eprintln!("{report:?}");
            }
            return Err(miette::miette!(
                "failed to process {} file(s)",
                errors.len()
            ));
        }

        Ok(summary)
    }
}

/// A parsed document paired with its source path and optional parse timing.
/// Used by the timing-aware multi-file path.
type TimedParseResult = (
    PathBuf,
    Result<ParseResult, acdc_parser::Error>,
    Option<Duration>,
);

#[derive(Debug, Clone, Copy)]
struct WarningRenderContext<'a> {
    file: Option<&'a Path>,
}

impl<'a> WarningRenderContext<'a> {
    const fn new() -> Self {
        Self { file: None }
    }

    const fn with_file(mut self, file: &'a Path) -> Self {
        self.file = Some(file);
        self
    }
}

trait WarningRenderer {
    fn render(&self, context: WarningRenderContext<'_>) -> DiagnosticSummary;
}

impl WarningRenderer for [Warning] {
    fn render(&self, context: WarningRenderContext<'_>) -> DiagnosticSummary {
        let mut context = WarningReportContext::new().with_optional_file(context.file);
        let mut diagnostics = DiagnosticSummary::default();
        for warning in self {
            eprintln!("{:?}", warning.to_report(&mut context));
            diagnostics.record(warning.severity().into());
        }
        diagnostics
    }
}

impl WarningRenderer for [acdc_converters_core::Warning] {
    fn render(&self, context: WarningRenderContext<'_>) -> DiagnosticSummary {
        let mut context = WarningReportContext::new().with_optional_file(context.file);
        let mut diagnostics = DiagnosticSummary::default();
        for warning in self {
            eprintln!("{:?}", warning.to_report(&mut context));
            diagnostics.record(FailureLevel::Warn);
        }
        diagnostics
    }
}

#[cfg(test)]
mod tests {
    #[cfg(feature = "pdf")]
    use crate::Commands;
    use std::convert::Infallible;

    #[cfg(feature = "pdf")]
    use clap::{CommandFactory, Parser};

    use super::*;

    #[cfg(feature = "pdf")]
    fn parse_pdf_args<const N: usize>(raw: [&str; N]) -> MietteResult<Args> {
        let cli = crate::Cli::try_parse_from(raw).map_err(|error| miette::miette!(error))?;
        match cli.command {
            Commands::Parse(_) => Err(miette::miette!("test command selected parse")),
            Commands::Convert(args) => Ok(args),
            #[cfg(feature = "execute")]
            Commands::Execute(_) => Err(miette::miette!("test command selected execute")),
            #[cfg(feature = "import-markdown")]
            Commands::Import(_) => Err(miette::miette!("test command selected import")),
            #[cfg(feature = "inspect")]
            Commands::Inspect(_) => Err(miette::miette!("test command selected inspect")),
            #[cfg(feature = "lint")]
            Commands::Lint(_) => Err(miette::miette!("test command selected lint")),
            #[cfg(feature = "tck")]
            Commands::Tck(_) => Err(miette::miette!("test command selected tck")),
        }
    }

    #[cfg(feature = "pdf")]
    #[test]
    fn single_pdf_worker_limit_allows_parallel_pages_and_images() -> MietteResult<()> {
        let mut args = parse_pdf_args(["acdc", "convert", "-b", "pdf", "--stdin"])?;
        assert_eq!(single_pdf_workers(&args, &"a".repeat(1024)), 1);
        assert_eq!(single_pdf_workers(&args, &"a".repeat(1025)), 2);
        assert_eq!(single_pdf_workers(&args, &"a".repeat(128 * 1024)), 2);
        assert_eq!(single_pdf_workers(&args, &"a".repeat(128 * 1024 + 1)), 8);
        for source in [
            "image::plot.png[]",
            "An image:plot.png[].",
            "video::clip.mp4[]",
            "icon:edit[]",
            "First\n\n<<<\n\nSecond",
        ] {
            assert_eq!(single_pdf_workers(&args, source), 8, "{source}");
        }
        args.doctype = Doctype::Book;
        assert_eq!(single_pdf_workers(&args, "== Chapter"), 8);
        args.doctype = Doctype::Article;
        args.logo = Some("cover.png".into());
        assert_eq!(single_pdf_workers(&args, "Title"), 8);
        Ok(())
    }

    #[cfg(feature = "pdf")]
    #[test]
    fn single_pdf_worker_limit_counts_included_content() -> Result<(), Box<dyn std::error::Error>> {
        let args = parse_pdf_args(["acdc", "convert", "-b", "pdf", "file.adoc"])
            .map_err(|error| error.to_string())?;
        let dir = tempfile::tempdir()?;
        std::fs::write(
            dir.path().join("chapter.adoc"),
            "A paragraph.\n\n".repeat(100),
        )?;
        let options = ParserOptions::builder()
            .with_safe_mode(acdc_parser::SafeMode::Safe)
            .with_base_dir(dir.path())
            .build()?;
        let parsed = acdc_parser::parse("include::chapter.adoc[]\n", &options)?;
        assert_eq!(single_pdf_workers(&args, parsed.preprocessed_source()), 2);
        Ok(())
    }

    #[cfg(feature = "pdf")]
    #[test]
    fn pdf_batch_bounds_nested_work_and_reports_in_input_order() -> MietteResult<()> {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let mut args = parse_pdf_args(["acdc", "convert", "-b", "pdf", "file.adoc"])?;
        args.files = (0..32)
            .map(|n| PathBuf::from(format!("{n}.adoc")))
            .collect();
        for workers in [1, 4] {
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(workers)
                .build()
                .map_err(|error| miette::miette!(error))?;
            let active = AtomicUsize::new(0);
            let results = pool.install(|| {
                map_batch(&args, |path| {
                    assert!(active.fetch_add(1, Ordering::Relaxed) < workers);
                    // Model the PDF exporter yielding while the document is live.
                    rayon::yield_now();
                    active.fetch_sub(1, Ordering::Relaxed);
                    Ok::<_, miette::Report>(path.clone())
                })
            })?;
            assert_eq!(results, args.files);
        }
        Ok(())
    }

    #[cfg(feature = "pdf")]
    #[test]
    fn pdf_feature_exposes_convert_command() {
        assert!(
            crate::Cli::command()
                .get_subcommands()
                .any(|command| command.get_name() == "convert")
        );
    }

    #[cfg(feature = "pdf")]
    #[test]
    fn maps_pdf_command_line_options() -> MietteResult<()> {
        let args = parse_pdf_args([
            "acdc",
            "convert",
            "--backend",
            "pdf",
            "--font-dir",
            "fonts/primary",
            "--font-dir",
            "fonts/secondary",
            "--logo",
            "assets/logo.svg",
            "--title",
            "Architecture",
            "--watermark",
            "Draft",
            "--watermark-timestamp",
            "--page",
            "a3",
            "--page-layout",
            "landscape",
            "--image-concurrency",
            "4",
            "--theme",
            "theme.yml",
            "--plain",
            "--toc",
            "--strict",
            "--emit-typst",
            "debug.typ",
            "document.adoc",
        ])?;
        let options = pdf_options_from_args(&args);

        assert_eq!(
            options.font_dirs,
            [
                PathBuf::from("fonts/primary"),
                PathBuf::from("fonts/secondary")
            ]
        );
        assert_eq!(options.logo, Some(PathBuf::from("assets/logo.svg")));
        assert_eq!(options.title.as_deref(), Some("Architecture"));
        assert_eq!(options.watermark.as_deref(), Some("Draft"));
        assert!(options.watermark_timestamp.is_some());
        assert_eq!(options.page, Some(PageSize::A3));
        assert_eq!(options.page_layout, Some(PageOrientation::Landscape));
        assert_eq!(options.remote_image_concurrency, Some(4));
        assert_eq!(options.theme, Some(PathBuf::from("theme.yml")));
        assert!(options.plain);
        assert!(options.toc);
        assert!(options.strict_assets);
        assert_eq!(options.emit_typst, Some(PathBuf::from("debug.typ")));
        Ok(())
    }

    #[cfg(feature = "pdf")]
    #[test]
    fn pdf_image_concurrency_uses_default_or_sequential_override() -> MietteResult<()> {
        let args = parse_pdf_args(["acdc", "convert", "--backend", "pdf", "document.adoc"])?;
        assert_eq!(pdf_options_from_args(&args).remote_image_concurrency, None);

        let args = parse_pdf_args([
            "acdc",
            "convert",
            "--backend",
            "pdf",
            "--image-concurrency",
            "1",
            "document.adoc",
        ])?;
        assert_eq!(
            pdf_options_from_args(&args).remote_image_concurrency,
            Some(1)
        );
        Ok(())
    }

    #[cfg(feature = "pdf")]
    #[test]
    fn rejects_zero_image_concurrency() {
        assert!(
            parse_pdf_args([
                "acdc",
                "convert",
                "--backend",
                "pdf",
                "--image-concurrency",
                "0",
                "document.adoc"
            ])
            .is_err()
        );
    }

    #[cfg(all(feature = "pdf", feature = "html"))]
    #[test]
    fn image_concurrency_requires_pdf_backend() -> MietteResult<()> {
        let args = parse_pdf_args([
            "acdc",
            "convert",
            "--backend",
            "html",
            "--image-concurrency",
            "2",
            "document.adoc",
        ])?;
        let backend = args.backend.resolve(args.variant)?;
        assert!(validate_pdf_options(&args, backend).is_err());
        Ok(())
    }

    #[cfg(feature = "pdf")]
    #[test]
    fn rejects_emit_typst_for_multiple_inputs() -> MietteResult<()> {
        let args = parse_pdf_args([
            "acdc",
            "convert",
            "--backend",
            "pdf",
            "--emit-typst",
            "debug.typ",
            "first.adoc",
            "second.adoc",
        ])?;
        let backend = args.backend.resolve(args.variant)?;
        let Err(error) = validate_pdf_options(&args, backend) else {
            return Err(miette::miette!(
                "--emit-typst unexpectedly accepted multiple inputs"
            ));
        };

        assert!(error.to_string().contains("single input file"));
        Ok(())
    }

    #[cfg(all(feature = "pdf", feature = "html"))]
    #[test]
    fn rejects_pdf_options_for_other_backends() -> MietteResult<()> {
        let args = parse_pdf_args([
            "acdc",
            "convert",
            "--backend",
            "html",
            "--title",
            "Architecture",
            "document.adoc",
        ])?;
        let backend = args.backend.resolve(args.variant)?;
        let Err(error) = validate_pdf_options(&args, backend) else {
            return Err(miette::miette!(
                "PDF-only option unexpectedly accepted by HTML"
            ));
        };
        let message = error.to_string();

        assert!(message.contains("--title"));
        assert!(message.contains("--theme"));
        assert!(message.contains("--backend pdf"));
        Ok(())
    }

    #[test]
    fn opens_reported_paths_for_derived_outputs() {
        let paths = vec![PathBuf::from("doc.html"), PathBuf::from("other.md")];
        let mut opened = Vec::new();

        open_output_files(&paths, &OutputDestination::Derived, |path| {
            opened.push(path.to_path_buf());
            Ok::<(), Infallible>(())
        });

        assert_eq!(opened, paths);
    }

    #[cfg(feature = "terminal-images")]
    #[test]
    fn images_option_selects_the_image_mode() -> MietteResult<()> {
        use clap::Parser as _;

        for (raw, mode) in [
            (None, ImageMode::Auto),
            (Some("auto"), ImageMode::Auto),
            (Some("always"), ImageMode::Always),
            (Some("never"), ImageMode::Never),
        ] {
            let mut command_line = vec!["acdc", "convert", "--backend", "terminal"];
            command_line.extend(raw.into_iter().flat_map(|value| ["--images", value]));
            command_line.push("document.adoc");
            let cli =
                crate::Cli::try_parse_from(command_line).map_err(|error| miette::miette!(error))?;
            let crate::Commands::Convert(args) = cli.command else {
                return Err(miette::miette!("test command selected another subcommand"));
            };
            assert_eq!(args.images, mode);
        }
        Ok(())
    }

    /// A terminal detection that records whether it ran.
    #[cfg(feature = "terminal-images")]
    fn detection(answer: bool, ran: &std::cell::Cell<bool>) -> impl FnOnce() -> bool + '_ {
        move || {
            ran.set(true);
            answer
        }
    }

    #[cfg(feature = "terminal-images")]
    #[test]
    fn auto_images_follow_terminal_detection() {
        let ran = std::cell::Cell::new(false);
        assert!(shows_images(ImageMode::Auto, false, detection(true, &ran)));
        assert!(ran.get());
        assert!(!shows_images(
            ImageMode::Auto,
            false,
            detection(false, &ran)
        ));
    }

    #[cfg(feature = "terminal-images")]
    #[test]
    fn always_and_never_images_skip_terminal_detection() {
        let ran = std::cell::Cell::new(false);
        assert!(shows_images(
            ImageMode::Always,
            false,
            detection(false, &ran)
        ));
        assert!(!shows_images(
            ImageMode::Never,
            false,
            detection(true, &ran)
        ));
        assert!(!ran.get());
    }

    #[cfg(feature = "terminal-images")]
    #[test]
    fn file_output_never_shows_images() {
        let ran = std::cell::Cell::new(false);
        for mode in [ImageMode::Auto, ImageMode::Always, ImageMode::Never] {
            assert!(!shows_images(mode, true, detection(true, &ran)));
        }
        assert!(!ran.get());
    }

    #[cfg(all(feature = "terminal", unix))]
    #[test]
    fn fail_on_warnings_counts_pager_diagnostics_after_all_inputs_finish()
    -> Result<(), Box<dyn Error>> {
        use std::process::{Command, Stdio};

        let directory = tempfile::tempdir()?;
        let warning = directory.path().join("warning.adoc");
        let clean = directory.path().join("clean.adoc");
        let captured = directory.path().join("pager.txt");
        std::fs::write(
            &warning,
            "= Warnings\n\n== First\n\n==== Skipped\n\nRetained body.\n\n[source,php,options=mixed]\n----\n<?php echo 1; ?>\n----\n",
        )?;
        std::fs::write(&clean, "Clean pager body.\n")?;
        let options = Options::builder()
            .safe_mode(SafeMode::Unsafe)
            .output_destination(OutputDestination::Stdout)
            .build();
        let converter = Pipeline::new(acdc_converters_terminal::Converter::new(
            options,
            ParserOptions::builder(),
        )?);
        let mut pager = Command::new("/bin/sh");
        pager
            .args([
                "-c",
                r#"while IFS= read -r line; do printf '%s\n' "$line"; done > "$1"; printf 'pager finished\n' >> "$1""#,
                "pager",
            ])
            .arg(&captured)
            .stdin(Stdio::piped())
            .stdout(Stdio::null());

        let diagnostics = run_terminal_through_pager(&converter, &[warning, clean], pager)?;

        assert_eq!(diagnostics.warning_count, 2);
        let rendered = std::fs::read_to_string(captured)?;
        assert!(rendered.contains("Retained body."));
        assert!(rendered.contains("Clean pager body."));
        assert!(rendered.ends_with("pager finished\n"));
        Ok(())
    }

    #[test]
    fn repeated_flags_select_both_value_and_lock() -> Result<(), Box<dyn Error>> {
        for (values, expected) in [
            (["probe=first", "probe=last@"], Some("document")),
            (["probe!", "!probe=@"], Some("document")),
            (["probe=first", "probe@=last"], Some("document")),
            (["probe=first@", "probe=last"], Some("last")),
            (["probe=first@", "probe!"], None),
            (["probe=first", "probe=last"], Some("last")),
            (["probe=first", "PROBE=last@"], Some("document")),
            (["probe=first", "probe!=@"], Some("document")),
            (["!probe=@", "probe=last"], Some("last")),
        ] {
            let options =
                cli_attributes(&values.map(str::to_string), CompatibilityMode::Asciidoctor)
                    .build()?;
            let parsed = acdc_parser::parse(":probe: document\n\n{probe}\n", &options)?;
            assert_eq!(
                parsed
                    .document()
                    .attributes()
                    .get("probe")
                    .and_then(|value| value.text()),
                expected,
                "{values:?}"
            );
        }
        Ok(())
    }

    #[test]
    fn repeated_flags_match_asciidoctor_before_and_after_a_document_entry()
    -> Result<(), Box<dyn Error>> {
        for (flags, initial, assigned) in [
            (["x=a", "x@=b", "x=c"], Some("b"), Some("document")),
            (["x=a", "x!", "x=c@"], None, None),
            (["x=a", "!x=@", "x=c"], None, Some("document")),
            (["x=a", "x!=@", "x=c"], None, Some("document")),
            (["x=a", "X=b", "x=c"], Some("b"), Some("b")),
            (["x=a", "x=b@", "x=c"], Some("c"), Some("c")),
            (["x=a", "x!", "x@=c@"], Some("c@"), Some("document")),
        ] {
            let options =
                cli_attributes(&flags.map(str::to_string), CompatibilityMode::Asciidoctor)
                    .build()?;
            for (input, expected) in [("Text.", initial), (":x: document\n\nText.", assigned)] {
                let parsed = acdc_parser::parse(input, &options)?;
                let attrs = parsed.document().attributes();
                assert_eq!(
                    attrs.get("x").and_then(|value| value.text()),
                    expected,
                    "{flags:?} {input}"
                );
            }
        }
        Ok(())
    }

    #[test]
    fn cli_attribute_input_keeps_text_and_typed_numeric_values() -> Result<(), Box<dyn Error>> {
        let parsed = asciidoctor_attribute("max-include-depth", Some("064"));
        assert_eq!(parsed.value, AttributeValue::from("064"));

        let attributes = cli_attributes(
            &["max-include-depth=064".to_string()],
            CompatibilityMode::Asciidoctor,
        )
        .build()?
        .into_document_attributes();
        assert_eq!(
            attributes
                .get("max-include-depth")
                .and_then(acdc_parser::DocumentAttributeValue::as_integer),
            Some(64)
        );
        assert_eq!(
            attributes
                .get("max-include-depth")
                .and_then(|value| value.text()),
            Some("064")
        );
        Ok(())
    }

    #[test]
    fn opens_reported_path_for_explicit_output_file() {
        let paths = vec![PathBuf::from("custom.out")];
        let destination = OutputDestination::File(PathBuf::from("custom.out"));
        let mut opened = Vec::new();

        open_output_files(&paths, &destination, |path| {
            opened.push(path.to_path_buf());
            Ok::<(), Infallible>(())
        });

        assert_eq!(opened, paths);
    }

    #[test]
    fn opens_dynamic_manpage_style_output_path() {
        let paths = vec![PathBuf::from("cmd.7")];
        let mut opened = Vec::new();

        open_output_files(&paths, &OutputDestination::Derived, |path| {
            opened.push(path.to_path_buf());
            Ok::<(), Infallible>(())
        });

        assert_eq!(opened, paths);
    }

    #[test]
    fn skips_stdout_output() {
        let paths = vec![PathBuf::from("doc.html")];
        let mut opened = Vec::new();

        open_output_files(&paths, &OutputDestination::Stdout, |path| {
            opened.push(path.to_path_buf());
            Ok::<(), Infallible>(())
        });

        assert_eq!(opened, [] as [std::path::PathBuf; 0]);
    }

    #[test]
    fn skips_when_conversion_produced_no_file() {
        let mut opened = Vec::new();

        open_output_files(&[], &OutputDestination::Derived, |path| {
            opened.push(path.to_path_buf());
            Ok::<(), Infallible>(())
        });

        assert_eq!(opened, [] as [std::path::PathBuf; 0]);
    }
}

/// Build the pager command for terminal output.
/// Returns None if pager is disabled or stdout is not a TTY.
///
/// Uses shell interpretation for the pager command (like git), allowing:
/// - Paths with spaces: `"/Program Files/Git/usr/bin/less.exe" -FRX`
/// - Complex commands: `less -R | head -100`
///
/// Platform defaults:
/// - Unix: `less -FRX` (quit if fits, raw ANSI, don't clear)
/// - Windows: `more` (built-in, always available)
///
/// On Unix, sets `LESSCHARSET=utf-8` if not already defined to ensure
/// proper UTF-8 display in less, and adds the character that displays kitty
/// images to `LESSUTFCHARDEF` so less shows it instead of `<U+10EEEE>`.
#[cfg(feature = "terminal")]
fn pager_command(no_pager: bool) -> Option<std::process::Command> {
    use std::io::IsTerminal;

    // Platform-specific defaults
    #[cfg(windows)]
    const DEFAULT_PAGER: &str = "more";
    #[cfg(not(windows))]
    const DEFAULT_PAGER: &str = "less -FRX";

    // Skip if disabled or not a TTY
    if no_pager || !std::io::stdout().is_terminal() {
        return None;
    }

    // Check PAGER env var, use platform default if not set
    // Empty PAGER means no pager
    let pager_cmd = std::env::var("PAGER").unwrap_or_else(|_| DEFAULT_PAGER.to_string());
    if pager_cmd.is_empty() {
        return None;
    }

    // Use shell to interpret the command (like git does)
    // This handles paths with spaces, quoted arguments, and complex commands
    #[cfg(windows)]
    {
        let mut cmd = std::process::Command::new("cmd");
        cmd.args(["/c", &pager_cmd])
            .stdin(std::process::Stdio::piped());
        Some(cmd)
    }
    #[cfg(not(windows))]
    {
        let mut cmd = std::process::Command::new("sh");
        cmd.args(["-c", &pager_cmd])
            .stdin(std::process::Stdio::piped());

        // Set LESSCHARSET=utf-8 for proper UTF-8 display in less
        //
        // Only set if not already defined (respect user preferences)
        if std::env::var("LESSCHARSET").is_err() {
            cmd.env("LESSCHARSET", "utf-8");
        }

        // Keep the user's character definitions and mark the kitty image
        // placeholder, a private-use character, as printable.
        let definitions = match std::env::var("LESSUTFCHARDEF") {
            Ok(user) if !user.is_empty() => format!("{user},10EEEE:p"),
            _ => String::from("10EEEE:p"),
        };
        cmd.env("LESSUTFCHARDEF", definitions);

        Some(cmd)
    }
}

/// Show `text` in the pager after writing `graphics` to the terminal.
///
/// Pagers do not forward kitty graphics commands, so the images are stored in
/// the terminal before the pager starts and the text only refers to them. If
/// the pager cannot start, the text goes to stdout instead.
#[cfg(feature = "terminal")]
fn show_in_pager(
    mut pager: std::process::Command,
    graphics: &[u8],
    text: &[u8],
) -> std::io::Result<()> {
    use std::io::{ErrorKind, Write};

    let mut stdout = std::io::stdout().lock();
    stdout.write_all(graphics)?;
    stdout.flush()?;
    let mut child = match pager.spawn() {
        Ok(child) => child,
        Err(error) => {
            tracing::error!(%error, ?pager, "Could not spawn the pager");
            stdout.write_all(text)?;
            return stdout.flush();
        }
    };
    drop(stdout);
    let written = child
        .stdin
        .take()
        .map_or(Ok(()), |mut stdin| stdin.write_all(text));
    // Ignore the exit status: the reader may quit with `q`, which also closes
    // the pipe before all of the text is written.
    let _ = child.wait()?;
    match written {
        Err(error) if error.kind() != ErrorKind::BrokenPipe => Err(error),
        Ok(()) | Err(_) => Ok(()),
    }
}

/// Create the terminal converter, with images as `--images` selects.
#[cfg(feature = "terminal")]
#[cfg_attr(
    not(feature = "terminal-images"),
    expect(unused_variables, reason = "only `--images` reads them")
)]
fn terminal_converter(
    args: &Args,
    base_options: &Options,
    document_attributes: OptionsBuilder,
    output_to_file: bool,
) -> Result<acdc_converters_terminal::Converter<'static>, TerminalError> {
    let converter =
        acdc_converters_terminal::Converter::new(base_options.clone(), document_attributes)?;
    #[cfg(feature = "terminal-images")]
    let converter = {
        use std::io::IsTerminal as _;

        let kitty_graphics = shows_images(args.images, output_to_file, || {
            std::io::stdout().is_terminal()
                && acdc_converters_terminal::Capabilities::detect_kitty_graphics()
        });
        let capabilities = acdc_converters_terminal::Capabilities {
            kitty_graphics,
            ..converter.terminal_capabilities().clone()
        };
        converter.with_terminal_capabilities(capabilities)
    };
    Ok(converter)
}

/// Whether the terminal backend displays images, for `--images`.
///
/// `detect` judges the terminal, and runs only when `auto` needs it. It must
/// not read from the terminal: keys typed before the pager starts are the
/// pager's. Images are commands for the terminal, so a file never gets them.
#[cfg(feature = "terminal-images")]
fn shows_images(mode: ImageMode, output_to_file: bool, detect: impl FnOnce() -> bool) -> bool {
    if output_to_file {
        return false;
    }
    match mode {
        ImageMode::Auto => detect(),
        ImageMode::Always => true,
        ImageMode::Never => false,
    }
}

/// When the terminal backend displays images.
#[cfg(feature = "terminal-images")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum ImageMode {
    /// Display images in kitty, Ghostty and Rex, outside a multiplexer
    Auto,
    /// Display images in any terminal
    Always,
    /// Show alternative text and links instead of images
    Never,
}

#[cfg(feature = "terminal")]
fn run_terminal_reader(
    converter: &Pipeline<acdc_converters_terminal::Converter<'static>>,
    reader: impl std::io::Read,
    pager: Option<std::process::Command>,
) -> Result<ConversionSummary, TerminalError> {
    let parsed = parse_with_report(converter, Path::new("-"), || {
        converter.parse_from_reader(reader)
    })?;

    // Try pager. The pager's screen takeover would visually bury anything we
    // eprintln! before it exits, so we drain warnings up front and print them
    // after the pager exits.
    if let Some(pager) = pager {
        let mut parsed = parsed;
        let parser_warnings = parsed.take_warnings();
        let mut converter_warnings = Vec::new();
        let mut text = Vec::new();
        let source = converter.converter().warning_source();
        let mut diagnostics =
            acdc_converters_core::Diagnostics::new(&source, &mut converter_warnings);
        converter.write_to(parsed.document(), &mut text, None, None, &mut diagnostics)?;
        // `parsed` and its arena drop here; the output is already rendered.
        drop(parsed);
        show_in_pager(pager, &converter.converter().take_graphics(), &text)?;
        let mut diagnostics = parser_warnings.render(WarningRenderContext::new());
        diagnostics += converter_warnings.render(WarningRenderContext::new());
        return Ok(ConversionSummary {
            diagnostics,
            ..ConversionSummary::default()
        });
    }
    let mut summary = ConversionSummary {
        diagnostics: parsed.warnings().render(WarningRenderContext::new()),
        ..ConversionSummary::default()
    };
    summary.record(
        converter.convert(parsed.document(), None)?,
        WarningRenderContext::new(),
    );
    Ok(summary)
}

/// Write terminal output through the pager. Show warnings after the pager exits
/// so they remain visible.
///
/// The output is rendered before the pager starts, so the converter's deferred
/// image commands can reach the terminal first.
#[cfg(feature = "terminal")]
fn run_terminal_through_pager(
    converter: &Pipeline<acdc_converters_terminal::Converter<'static>>,
    files: &[PathBuf],
    pager: std::process::Command,
) -> Result<DiagnosticSummary, TerminalError> {
    let mut deferred: Vec<(Vec<Warning>, PathBuf)> = Vec::new();
    let mut converter_warnings = Vec::new();
    let mut text = Vec::new();
    let source = converter.converter().warning_source();
    let mut diagnostics = acdc_converters_core::Diagnostics::new(&source, &mut converter_warnings);
    // Show what was rendered before reporting an input that failed.
    let rendered = files
        .iter()
        .try_for_each(|file| -> Result<(), TerminalError> {
            let mut parsed = parse_with_report(converter, file, || converter.parse_file(file))?;
            let parser_warnings = parsed.take_warnings();
            converter.write_to(
                parsed.document(),
                &mut text,
                Some(file),
                None,
                &mut diagnostics,
            )?;
            deferred.push((parser_warnings, file.clone()));
            Ok(())
        });
    show_in_pager(pager, &converter.converter().take_graphics(), &text)?;
    rendered?;
    let mut summary = DiagnosticSummary::default();
    for (warnings, file) in &deferred {
        summary += warnings.render(WarningRenderContext::new().with_file(file));
    }
    summary += converter_warnings.render(WarningRenderContext::new());
    Ok(summary)
}

#[cfg(feature = "terminal")]
fn run_terminal_with_pager(
    args: &Args,
    base_options: &Options,
    document_attributes: OptionsBuilder,
    extensions: Option<&Extensions>,
) -> Result<ConversionSummary, TerminalError> {
    // Check if --out-file specifies a file (not stdout)
    // If so, write directly to file without pager
    let output_to_file = matches!(
        base_options.output_destination(),
        OutputDestination::File(_)
    );

    let pager = pager_command(args.no_pager || output_to_file);
    let converter = configure_pipeline(
        terminal_converter(args, base_options, document_attributes, output_to_file)?
            .with_deferred_graphics(pager.is_some()),
        extensions,
        base_options.timings(),
    );
    let result = if args.stdin {
        run_terminal_reader(&converter, BufReader::new(std::io::stdin().lock()), pager)
    } else {
        run_terminal_files(&converter, selected_input_files(args), pager)
    };
    report_extension_timings(&converter, args.timings);
    result
}

#[cfg(feature = "terminal")]
fn run_terminal_files(
    converter: &Pipeline<acdc_converters_terminal::Converter<'static>>,
    files_to_process: &[PathBuf],
    pager: Option<std::process::Command>,
) -> Result<ConversionSummary, TerminalError> {
    let mut summary = ConversionSummary::default();

    if let Some(pager) = pager {
        summary.diagnostics = run_terminal_through_pager(converter, files_to_process, pager)?;
    } else {
        for file in files_to_process {
            let parsed = parse_with_report(converter, file, || converter.parse_file(file))?;
            summary.diagnostics += parsed
                .warnings()
                .render(WarningRenderContext::new().with_file(file));
            summary.record(
                converter.convert(parsed.document(), Some(file))?,
                WarningRenderContext::new().with_file(file),
            );
        }
    }

    Ok(summary)
}

/// CLI-local enum mirroring the surface form of `--backend`.
///
/// Each arm is feature-gated so disabling a converter cleanly removes
/// it from the parser, the resolver, and the dispatch match. `Html5s`
/// stays in this enum (rather than being normalized to `Html`) so the
/// resolver can reject the contradictory `--backend html5s --variant
/// <anything>` form before lowering it to the typed [`Backend`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum BackendArg {
    #[cfg(feature = "html")]
    Html,
    /// Shortcut for `--backend html --variant semantic`. Rejects an explicit variant.
    #[cfg(feature = "html")]
    Html5s,
    #[cfg(feature = "manpage")]
    Manpage,
    #[cfg(feature = "terminal")]
    Terminal,
    #[cfg(feature = "markdown")]
    #[value(alias = "md")]
    Markdown,
    #[cfg(feature = "pdf")]
    Pdf,
}

/// Input schema selected by `--theme-format`.
#[cfg(feature = "pdf")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum PdfThemeFormatArg {
    Acdc,
    Asciidoctor,
}

#[cfg(feature = "pdf")]
impl PdfThemeFormatArg {
    const fn to_theme_format(self) -> ThemeFormat {
        match self {
            Self::Acdc => ThemeFormat::Acdc,
            Self::Asciidoctor => ThemeFormat::Asciidoctor,
        }
    }
}

/// PDF page size parsed from `--page`.
#[cfg(feature = "pdf")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum PdfPageArg {
    A3,
    A4,
    A5,
    Executive,
    Legal,
    Letter,
    Tabloid,
}

#[cfg(feature = "pdf")]
impl PdfPageArg {
    const fn to_page_size(self) -> PageSize {
        match self {
            Self::A3 => PageSize::A3,
            Self::A4 => PageSize::A4,
            Self::A5 => PageSize::A5,
            Self::Executive => PageSize::Executive,
            Self::Legal => PageSize::Legal,
            Self::Letter => PageSize::Letter,
            Self::Tabloid => PageSize::Tabloid,
        }
    }
}

/// PDF page layout parsed from `--page-layout`.
#[cfg(feature = "pdf")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum PdfPageLayoutArg {
    Portrait,
    Landscape,
}

#[cfg(feature = "pdf")]
impl PdfPageLayoutArg {
    const fn to_page_layout(self) -> PageOrientation {
        match self {
            Self::Portrait => PageOrientation::Portrait,
            Self::Landscape => PageOrientation::Landscape,
        }
    }
}

/// Variant spellings accepted by this CLI build.
#[derive(Debug, Clone, Copy, ValueEnum)]
enum VariantArg {
    /// HTML (default).
    #[cfg(feature = "html")]
    #[value(name = HtmlVariant::Standard.as_str())]
    Standard,
    /// HTML.
    #[cfg(feature = "html")]
    #[value(name = HtmlVariant::Semantic.as_str())]
    Semantic,
    /// Markdown.
    #[cfg(feature = "markdown")]
    #[value(name = MarkdownVariant::CommonMark.as_str(), alias = "cm")]
    CommonMark,
    /// Markdown (default).
    #[cfg(feature = "markdown")]
    #[value(name = MarkdownVariant::GitHubFlavored.as_str(), alias = "github", alias = "github-flavored")]
    Gfm,
}

/// The user's `--backend`/`--variant` pair after validation, lowered into
/// the strongly-typed combination accepted by the converter crates.
///
/// Each arm carries the converter's own variant payload (or no payload
/// for backends that have none). This is the boundary at which CLI
/// surface concerns (the `html5s` alias, cross-backend mismatches) are
/// resolved — downstream code only ever sees a well-typed choice. New
/// variant-bearing backends simply gain a payload here without
/// rearranging anything else.
#[derive(Debug, Clone, Copy)]
enum Backend {
    #[cfg(feature = "html")]
    Html(HtmlVariant),
    #[cfg(feature = "manpage")]
    Manpage,
    #[cfg(feature = "terminal")]
    Terminal,
    #[cfg(feature = "markdown")]
    Markdown(MarkdownVariant),
    #[cfg(feature = "pdf")]
    Pdf,
}

impl Display for BackendArg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.to_possible_value().ok_or(std::fmt::Error)?.get_name())
    }
}

impl BackendArg {
    fn resolve(self, variant: Option<VariantArg>) -> MietteResult<Backend> {
        match (self, variant) {
            #[cfg(feature = "html")]
            (Self::Html, variant) => self.parse_variant(variant).map(Backend::Html),
            #[cfg(feature = "markdown")]
            (Self::Markdown, variant) => self.parse_variant(variant).map(Backend::Markdown),
            #[cfg(feature = "html")]
            (Self::Html5s, Some(_)) => Err(miette::miette!(
                "--backend html5s does not accept a variant — it is a backwards-compat \
                 alias for `--backend html --variant semantic`. Drop --variant, or use \
                 `--backend html` with the variant of your choice."
            )),
            #[cfg(feature = "html")]
            (Self::Html5s, None) => Ok(Backend::Html(HtmlVariant::Semantic)),
            #[cfg(feature = "manpage")]
            (Self::Manpage, None) => Ok(Backend::Manpage),
            #[cfg(feature = "terminal")]
            (Self::Terminal, None) => Ok(Backend::Terminal),
            #[cfg(feature = "pdf")]
            (Self::Pdf, None) => Ok(Backend::Pdf),
            #[cfg(any(feature = "manpage", feature = "terminal", feature = "pdf"))]
            (backend, Some(_)) => Err(miette::miette!(
                "backend '{backend}' does not accept a variant"
            )),
        }
    }

    #[cfg(any(feature = "html", feature = "markdown"))]
    fn parse_variant<V: Default + std::str::FromStr>(
        self,
        variant: Option<VariantArg>,
    ) -> MietteResult<V> {
        let Some(value) = variant.and_then(|v| v.to_possible_value()) else {
            return Ok(V::default());
        };
        let name = value.get_name();
        name.parse()
            .map_err(|_| miette::miette!("variant '{name}' is not supported by backend '{self}'"))
    }
}

fn cli_attributes(values: &[String], mode: CompatibilityMode) -> OptionsBuilder {
    let mut assignments = HashMap::with_capacity(values.len());
    if mode == CompatibilityMode::Asciidoctor {
        // Repeating a raw key changes its value in place. Only after that
        // does Asciidoctor resolve modifiers and case in first-seen order.
        let mut flags = IndexMap::with_capacity(values.len());
        for raw in values {
            let raw = raw.trim_end_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c', '\0']);
            if !matches!(raw, "" | "=") {
                let (name, value) = raw
                    .split_once('=')
                    .map_or((raw, None), |(n, v)| (n, Some(v)));
                flags.insert(name, value);
            }
        }
        for (name, value) in flags {
            let attr = asciidoctor_attribute(name, value);
            assignments.insert(Cow::Owned(attr.name.to_lowercase()), attr);
        }
    } else {
        for raw in values {
            let attr = draft_attribute(raw);
            assignments.insert(Cow::Borrowed(attr.name), attr);
        }
    }
    let mut builder = ParserOptions::builder().with_compatibility_mode(mode);
    for (name, attr) in assignments {
        builder = if attr.locked {
            builder.with_attribute(name, attr.value)
        } else {
            builder.with_default_attribute(name, attr.value)
        };
    }
    builder
}

struct ParsedAttribute<'a> {
    name: &'a str,
    value: AttributeValue<'a>,
    locked: bool,
}

fn strip_soft_modifier(value: &str) -> (&str, bool) {
    value
        .strip_suffix('@')
        .map_or((value, false), |value| (value, true))
}

fn asciidoctor_attribute<'a>(name: &'a str, value: Option<&'a str>) -> ParsedAttribute<'a> {
    let (name, soft_name) = strip_soft_modifier(name);
    if let Some(name) = name.strip_prefix('!').or_else(|| name.strip_suffix('!')) {
        let soft = soft_name || value == Some("@");
        return ParsedAttribute {
            name,
            value: if soft {
                AttributeValue::Bool(false)
            } else {
                AttributeValue::None
            },
            locked: !soft,
        };
    }
    // A name modifier protects a literal trailing @ in the value.
    let (value, soft) = match value {
        None => (AttributeValue::Bool(true), soft_name),
        Some(text) if soft_name => (text.into(), true),
        Some(text) => {
            let (text, soft) = strip_soft_modifier(text);
            (text.into(), soft)
        }
    };
    ParsedAttribute {
        name,
        value,
        locked: !soft,
    }
}

fn draft_attribute(raw_attr: &str) -> ParsedAttribute<'_> {
    let (name, value, locked) = if let Some((raw_name, raw_value)) = raw_attr.split_once('=') {
        let (name, name_is_soft) = strip_soft_modifier(raw_name);
        let (value, value_is_soft) = strip_soft_modifier(raw_value);

        if value_is_soft
            && value.is_empty()
            && let Some(name) = name.strip_prefix('!')
        {
            (name, AttributeValue::Bool(false), false)
        } else {
            (
                name,
                AttributeValue::String(value.into()),
                !(name_is_soft || value_is_soft),
            )
        }
    } else {
        let (raw_attr, is_soft) = strip_soft_modifier(raw_attr);

        if let Some(name) = raw_attr
            .strip_prefix('!')
            .or_else(|| raw_attr.strip_suffix('!'))
        {
            let value = if is_soft {
                AttributeValue::Bool(false)
            } else {
                AttributeValue::None
            };
            (name, value, !is_soft)
        } else {
            (raw_attr, AttributeValue::Bool(true), !is_soft)
        }
    };

    ParsedAttribute {
        name,
        value,
        locked,
    }
}

/// Build parser options from CLI args and base options
fn build_parser_options(args: &Args, base_options: &Options) -> OptionsBuilder {
    cli_attributes(&args.attributes, args.compatibility_mode)
        .with_safe_mode(base_options.safe_mode())
        .with_max_total_include_bytes(args.max_total_include_bytes)
        .with_nesting_limits(args.nesting.limits())
        .with_timings(args.timings == Some(TimingMode::Detailed))
        .with_strict(args.strict)
        .with_force_local_file_xrefs(args.force_local_file_xrefs)
        .with_unknown_block_macro_warnings(args.warn_unknown_block_macros)
}
