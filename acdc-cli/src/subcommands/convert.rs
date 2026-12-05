use miette::Result as MietteResult;
use std::{
    borrow::Cow,
    error::Error,
    fmt::Display,
    io::BufReader,
    path::{Path, PathBuf},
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
    ConversionResult, Doctype, GeneratorMetadata, Options, OutputDestination,
    pipeline::{ExtensionCatalog, Extensions, Pipeline},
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
    AttributeValue, Options as ParserOptions, OptionsBuilder, ParseResult, SafeMode, Warning,
};

use clap::{ArgAction, Args as ClapArgs, ValueEnum};
use rayon::prelude::*;

use crate::{
    error::{self, WarningReport, WarningReportContext},
    timing::{TimingEntry, render_summary},
};

type RawAttributes<'a> = std::collections::HashMap<Cow<'a, str>, AttributeValue<'a>>;

#[cfg(test)]
#[path = "convert/pipeline_tests.rs"]
mod pipeline_tests;

/// Convert `AsciiDoc` documents to various output formats
#[derive(ClapArgs, Debug)]
#[cfg_attr(feature = "pdf", command(group(clap::ArgGroup::new("theme_or_export").args(["theme", "emit_theme_config"]).multiple(true))))]
#[allow(clippy::struct_excessive_bools)] // CLI flags are naturally booleans
pub(crate) struct Args {
    /// Language rules: asciidoctor or draft
    #[arg(long, value_name = "MODE", default_value_t = acdc_parser::CompatibilityMode::default())]
    compatibility_mode: acdc_parser::CompatibilityMode,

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
    #[cfg_attr(feature = "html", arg(default_value = "html"))]
    backend: BackendArg,

    /// Backend output variant
    ///
    /// Selects an alternative output style for the chosen backend.
    ///
    /// Accepted values per backend:
    ///   - html:     standard (default), semantic
    ///   - markdown: commonmark, gfm (default)
    ///
    /// `--backend html5s` is preserved as a shortcut for
    /// `--backend html --variant semantic` and rejects `--variant`.
    #[cfg(any(feature = "html", feature = "markdown"))]
    #[arg(long, value_enum, verbatim_doc_comment)]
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

    /// Show timing information
    #[arg(short = 't', long)]
    timings: bool,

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

    /// Exit with status 1 if parsing or conversion emits a structured warning
    ///
    /// Successful output is retained. Warnings do not stop other selected inputs.
    /// Pager warnings appear after the pager exits. This option can be used with
    /// --strict.
    #[arg(long)]
    fail_on_warnings: bool,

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

pub(crate) fn run(args: &Args) -> MietteResult<()> {
    run_with_extensions(args, &built_in_catalog()?)
}

fn run_with_extensions(args: &Args, available: &ExtensionCatalog) -> MietteResult<()> {
    #[cfg(any(feature = "html", feature = "markdown"))]
    let backend = args.backend.resolve(args.variant)?;
    #[cfg(not(any(feature = "html", feature = "markdown")))]
    let backend = args.backend.resolve();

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
        .timings(args.timings)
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
            let pdf_options = pdf_options_from_args(args);
            run_converter::<acdc_converters_pdf::Converter, _>(
                args,
                &options,
                document_attributes,
                extensions.as_ref(),
                move |opts, attrs| {
                    acdc_converters_pdf::Converter::new(opts, attrs)
                        .map(|converter| converter.with_pdf_options(pdf_options.clone()))
                },
            )
        }
    };

    let summary = summary?;

    if args.fail_on_warnings && summary.warning_count > 0 {
        let count = summary.warning_count;
        let label = if count == 1 { "warning" } else { "warnings" };
        return Err(miette::miette!(
            "conversion emitted {count} {label}; --fail-on-warnings is set"
        ));
    }

    if args.open {
        open_output_files(&summary.output_paths, &output_destination, |path| {
            open::that(path)
        });
    }

    Ok(())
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

fn configure_pipeline<P>(converter: P, extensions: Option<&Extensions>) -> Pipeline<P> {
    let pipeline = Pipeline::new(converter);
    match extensions {
        Some(registrations) => pipeline.with_extensions(registrations.clone()),
        None => pipeline,
    }
}

/// Run a converter against the inputs. The factory supplies backend-specific
/// settings, such as HTML or Markdown variants.
#[tracing::instrument(skip(base_options, document_attributes, make_converter))]
fn run_converter<P, F>(
    args: &Args,
    base_options: &Options,
    document_attributes: OptionsBuilder<'static>,
    extensions: Option<&Extensions>,
    make_converter: F,
) -> MietteResult<ConversionSummary>
where
    P: acdc_converters_core::Converter<'static>,
    P::Error: Send + 'static,
    F: Fn(Options, OptionsBuilder<'static>) -> Result<P, P::Error> + Send + Sync,
{
    // Handle stdin separately (no parallelization)
    if args.stdin {
        let converter = configure_pipeline(
            make_converter(base_options.clone(), document_attributes)
                .map_err(|e| error::display(&e))?,
            extensions,
        );
        let stdin = std::io::stdin();
        let mut reader = BufReader::new(stdin.lock());
        return convert_reader(&converter, &mut reader);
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
        );
        let parse_result = if base_options.timings() {
            let now = Instant::now();
            let result = converter.parse_file(file);
            let elapsed = now.elapsed();
            if result.is_ok() {
                use acdc_converters_core::PrettyDuration;
                eprintln!("  Parsed {} in {}", file.display(), elapsed.format_human());
            }
            result
        } else {
            converter.parse_file(file)
        };
        let mut parser_warning_count = 0;
        let parse_result = parse_result.map(|mut parsed| {
            parser_warning_count = parsed
                .take_warnings()
                .render(WarningRenderContext::new().with_file(file));
            parsed
        });
        let mut summary = vec![convert_parse_result(
            (file.clone(), parse_result, None),
            &converter,
            false,
        )]
        .report()?;
        summary.warning_count += parser_warning_count;
        return Ok(summary);
    }

    run_multi_file::<P, _>(
        base_options,
        &document_attributes,
        files_to_process,
        extensions,
        make_converter,
    )
}

fn convert_reader<P>(
    converter: &Pipeline<P>,
    reader: impl std::io::Read,
) -> MietteResult<ConversionSummary>
where
    P: acdc_converters_core::Converter<'static>,
    P::Error: 'static,
{
    let parsed = converter
        .parse_from_reader(reader)
        .map_err(|error| error::display(&error))?;
    let mut summary = ConversionSummary {
        warning_count: parsed.warnings().render(WarningRenderContext::new()),
        ..ConversionSummary::default()
    };
    let result = converter
        .convert(parsed.document(), None)
        .map_err(|error| error::display(&error))?;
    summary.record(result, WarningRenderContext::new());
    Ok(summary)
}

fn run_multi_file<P, F>(
    base_options: &Options,
    document_attributes: &OptionsBuilder<'static>,
    files_to_process: &[PathBuf],
    extensions: Option<&Extensions>,
    make_converter: F,
) -> MietteResult<ConversionSummary>
where
    P: acdc_converters_core::Converter<'static>,
    P::Error: Send + 'static,
    F: Fn(Options, OptionsBuilder<'static>) -> Result<P, P::Error> + Send + Sync,
{
    let show_timings = base_options.timings();
    let multi_file = files_to_process.len() > 1;
    let wall_clock_start = show_timings.then(Instant::now);

    // Parse and convert each document in one worker so parsed arenas are bounded
    // by the active Rayon worker set rather than retained for the whole batch.
    //
    // For multi-file + timings: suppress the converter's per-file timing output since
    // we'll print a summary table instead.
    let converter_options = if show_timings && multi_file {
        Options::builder()
            .generator_metadata(base_options.generator_metadata().clone())
            .doctype(base_options.doctype())
            .safe_mode(base_options.safe_mode())
            .timings(false)
            .embedded(base_options.embedded())
            .output_destination(base_options.output_destination().clone())
            .build()
    } else {
        base_options.clone()
    };

    let file_results: Vec<FileResult<P::Error>> = files_to_process
        .par_iter()
        .map(|file| -> Result<_, P::Error> {
            let converter = configure_pipeline(
                make_converter(converter_options.clone(), document_attributes.clone())?,
                extensions,
            );
            let entry = if show_timings {
                let now = Instant::now();
                let result = converter.parse_file(file);
                (file.clone(), result, Some(now.elapsed()))
            } else {
                let result = converter.parse_file(file);
                (file.clone(), result, None)
            };
            Ok(convert_parse_result(entry, &converter, show_timings))
        })
        .collect::<Result<_, _>>()
        .map_err(|e| error::display(&e))?;

    if show_timings && multi_file {
        let wall_clock = wall_clock_start.map(|s| s.elapsed());
        let timing_entries: Vec<_> = file_results
            .iter()
            .filter_map(FileResult::timing_entry)
            .collect();
        render_summary(&timing_entries, wall_clock);
    }

    file_results.report()
}

fn convert_parse_result<P>(
    (file, parse_result, parse_dur): TimedParseResult,
    converter: &Pipeline<P>,
    show_timings: bool,
) -> FileResult<P::Error>
where
    P: acdc_converters_core::Converter<'static>,
{
    let now = Instant::now();
    let (result, parser_warnings) = match parse_result {
        Ok(mut parsed) => {
            let parser_warnings = parsed.take_warnings();
            let result = converter.convert(parsed.document(), Some(&file));
            (result, parser_warnings)
        }
        Err(error) => (Err(error.into()), Vec::new()),
    };
    let convert_dur = show_timings.then(|| now.elapsed());

    FileResult {
        path: file,
        result,
        parser_warnings,
        parse_dur,
        convert_dur,
    }
}

struct FileResult<E> {
    path: PathBuf,
    result: Result<ConversionResult, E>,
    parser_warnings: Vec<Warning>,
    parse_dur: Option<Duration>,
    convert_dur: Option<Duration>,
}

impl<E> FileResult<E> {
    fn timing_entry(&self) -> Option<TimingEntry> {
        Some(TimingEntry {
            path: self.path.clone(),
            parse: self.parse_dur?,
            convert: self.convert_dur?,
        })
    }
}

#[derive(Default)]
struct ConversionSummary {
    output_paths: Vec<PathBuf>,
    warning_count: usize,
}

impl ConversionSummary {
    fn record(&mut self, result: ConversionResult, context: WarningRenderContext<'_>) {
        let (output_path, warnings) = result.into_parts();
        self.warning_count += warnings.render(context);
        self.output_paths.extend(output_path);
    }
}

trait FileResultsReporter {
    fn report(self) -> MietteResult<ConversionSummary>;
}

impl<E> FileResultsReporter for Vec<FileResult<E>>
where
    E: Error + 'static,
{
    fn report(self) -> MietteResult<ConversionSummary> {
        let mut summary = ConversionSummary::default();
        let mut errors = Vec::new();

        for file_result in self {
            summary.warning_count += file_result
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
    fn render(&self, context: WarningRenderContext<'_>) -> usize;
}

impl WarningRenderer for [Warning] {
    fn render(&self, context: WarningRenderContext<'_>) -> usize {
        let mut context = WarningReportContext::new().with_optional_file(context.file);
        for warning in self {
            eprintln!("{:?}", warning.to_report(&mut context));
        }
        self.len()
    }
}

impl WarningRenderer for [acdc_converters_core::Warning] {
    fn render(&self, context: WarningRenderContext<'_>) -> usize {
        let mut context = WarningReportContext::new().with_optional_file(context.file);
        for warning in self {
            eprintln!("{:?}", warning.to_report(&mut context));
        }
        self.len()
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
        let backend = {
            #[cfg(any(feature = "html", feature = "markdown"))]
            {
                args.backend.resolve(args.variant)?
            }
            #[cfg(not(any(feature = "html", feature = "markdown")))]
            {
                args.backend.resolve()
            }
        };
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
        use std::{
            fmt::Write as _,
            process::{Command, Stdio},
        };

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
            options.clone(),
            ParserOptions::builder(),
        )?)
        .with_extensions(Extensions::default().with_postprocessor(
            acdc_converters_core::postprocess::TextPostprocessor::new(
                "terminal",
                |text, ctx, _| {
                    let stem = ctx
                        .source_file
                        .and_then(Path::file_stem)
                        .and_then(|name| name.to_str())
                        .ok_or("missing pager source")?;
                    writeln!(text, "completed {stem}")?;
                    Ok(())
                },
            ),
        ));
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

        let warning_count =
            run_terminal_through_pager(&converter, &options, &[warning, clean], pager)?;

        assert_eq!(warning_count, 2);
        let rendered = std::fs::read_to_string(captured)?;
        assert!(rendered.contains("Retained body."));
        assert!(rendered.contains("Clean pager body."));
        assert!(rendered.contains("completed warning"));
        assert!(rendered.ends_with("completed clean\npager finished\n"));
        Ok(())
    }

    #[cfg(feature = "pdf")]
    #[test]
    fn pdf_rejects_a_selected_text_postprocessor_before_writing() -> Result<(), Box<dyn Error>> {
        use acdc_converters_core::postprocess::{PostprocessError, TextPostprocessor};

        let directory = tempfile::tempdir()?;
        let path = directory.path().join("existing.pdf");
        std::fs::write(&path, b"previous output")?;
        let options = Options::builder()
            .output_destination(OutputDestination::File(path.clone()))
            .build();
        let extension = Extensions::default()
            .with_postprocessor(TextPostprocessor::new("pdf", |_, _, _| {
                Err("unexpected PDF callback".into())
            }));
        let pipeline = configure_pipeline(
            acdc_converters_pdf::Converter::new(options, ParserOptions::builder())?,
            Some(&extension),
        );
        let parsed = pipeline.parse("Body")?;
        let Err(acdc_converters_pdf::Error::Io(error)) = pipeline.convert(parsed.document(), None)
        else {
            return Err("expected an unsupported PDF postprocessor".into());
        };
        assert!(matches!(
            error
                .get_ref()
                .and_then(|source| source.downcast_ref::<PostprocessError>()),
            Some(PostprocessError::Unsupported("pdf"))
        ));
        assert_eq!(std::fs::read(path)?, b"previous output");
        Ok(())
    }

    #[cfg(feature = "html")]
    #[test]
    fn postprocessing_sees_one_complete_document_per_reader_and_batch_file() -> MietteResult<()> {
        use acdc_converters_core::postprocess::TextPostprocessor;
        use miette::IntoDiagnostic as _;

        let dir = tempfile::tempdir().into_diagnostic()?;
        let files = ["left.adoc", "right.adoc"].map(|name| dir.path().join(name));
        for file in &files {
            std::fs::write(file, "Document body.").into_diagnostic()?;
        }
        let extension = Extensions::default().with_postprocessor(TextPostprocessor::new(
            "html",
            |text, ctx, _| {
                assert!(text.contains("Document body.") && text.trim_end().ends_with("</html>"));
                let input = ctx
                    .source_file
                    .and_then(Path::file_stem)
                    .and_then(|name| name.to_str())
                    .unwrap_or("stdin");
                let output = ctx
                    .output_path
                    .and_then(Path::file_stem)
                    .and_then(|name| name.to_str())
                    .unwrap_or("stdout");
                *text = format!("{input} to {output}");
                Ok(())
            },
        ));
        let batch = run_multi_file(
            &Options::default(),
            &ParserOptions::builder(),
            &files,
            Some(&extension),
            acdc_converters_html::Converter::new,
        )?;
        assert_eq!(batch.output_paths.len(), 2);
        for name in ["left", "right"] {
            let text = std::fs::read_to_string(dir.path().join(name).with_extension("html"))
                .into_diagnostic()?;
            assert_eq!(text, format!("{name} to {name}"));
        }
        let dst = dir.path().join("reader.html");
        let reader = configure_pipeline(
            acdc_converters_html::Converter::new(
                Options::builder()
                    .output_destination(OutputDestination::File(dst.clone()))
                    .build(),
                ParserOptions::builder(),
            )
            .into_diagnostic()?,
            Some(&extension),
        );
        convert_reader(&reader, "Document body.".as_bytes())?;
        assert_eq!(
            std::fs::read_to_string(dst).into_diagnostic()?,
            "stdin to reader"
        );
        let stdout = configure_pipeline(
            acdc_converters_html::Converter::new(
                Options::builder()
                    .output_destination(OutputDestination::Stdout)
                    .build(),
                ParserOptions::builder(),
            )
            .into_diagnostic()?,
            Some(&extension),
        );
        assert_eq!(
            convert_reader(&stdout, "Document body.".as_bytes())?.warning_count,
            0
        );
        Ok(())
    }

    #[test]
    fn later_cli_defaults_cancel_earlier_overrides() -> Result<(), Box<dyn Error>> {
        for values in [
            ["probe=first", "probe=last@"],
            ["probe!", "!probe=@"],
            ["probe=first", "probe@=last"],
        ] {
            let values = values.map(str::to_string);
            let options = ParserOptions::builder()
                .with_attributes(build_attribute_overrides(&values))
                .with_defaults(build_attributes_map(&values))
                .build()?;
            let parsed = acdc_parser::parse(":probe: document\n\n{probe}\n", &options)?;
            assert_eq!(
                parsed
                    .document()
                    .attributes()
                    .get("probe")
                    .and_then(|value| value.text()),
                Some("document")
            );
        }
        Ok(())
    }

    #[test]
    fn cli_attribute_input_keeps_text_and_typed_numeric_values() -> Result<(), Box<dyn Error>> {
        let parsed = parse_attribute("max-include-depth=064");
        assert_eq!(parsed.value, AttributeValue::String(Cow::Borrowed("064")));

        let attributes = ParserOptions::with_attributes(build_attributes_map(&[
            "max-include-depth=064".to_string(),
        ]))?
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
    document_attributes: OptionsBuilder<'static>,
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
fn parse_terminal_file(
    base_options: &Options,
    converter: &Pipeline<acdc_converters_terminal::Converter<'static>>,
    file: &Path,
) -> Result<ParseResult, acdc_parser::Error> {
    if base_options.timings() {
        let now = Instant::now();
        let result = converter.parse_file(file);
        if result.is_ok() {
            use acdc_converters_core::PrettyDuration;
            eprintln!(
                "  Parsed {} in {}",
                file.display(),
                now.elapsed().format_human()
            );
        }
        result
    } else {
        converter.parse_file(file)
    }
}

/// Convert stdin, using a pager for interactive stdout when enabled.
#[cfg(feature = "terminal")]
fn run_terminal_stdin(
    args: &Args,
    base_options: &Options,
    document_attributes: OptionsBuilder<'static>,
    extensions: Option<&Extensions>,
    output_to_file: bool,
) -> Result<ConversionSummary, TerminalError> {
    let pager = pager_command(args.no_pager || output_to_file);
    let converter = configure_pipeline(
        terminal_converter(args, base_options, document_attributes, output_to_file)?
            .with_deferred_graphics(pager.is_some()),
        extensions,
    );
    let stdin = std::io::stdin();
    let mut reader = BufReader::new(stdin.lock());
    run_terminal_reader(&converter, &mut reader, pager)
}

#[cfg(feature = "terminal")]
fn run_terminal_reader(
    converter: &Pipeline<acdc_converters_terminal::Converter<'static>>,
    reader: impl std::io::Read,
    pager: Option<std::process::Command>,
) -> Result<ConversionSummary, TerminalError> {
    let parsed = converter.parse_from_reader(reader)?;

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
        let warning_count = parser_warnings.render(WarningRenderContext::new())
            + converter_warnings.render(WarningRenderContext::new());
        return Ok(ConversionSummary {
            warning_count,
            ..ConversionSummary::default()
        });
    }
    let mut summary = ConversionSummary {
        warning_count: parsed.warnings().render(WarningRenderContext::new()),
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
    base_options: &Options,
    files: &[PathBuf],
    pager: std::process::Command,
) -> Result<usize, TerminalError> {
    let mut deferred: Vec<(Vec<Warning>, PathBuf)> = Vec::new();
    let mut converter_warnings = Vec::new();
    let mut text = Vec::new();
    let source = converter.converter().warning_source();
    let mut diagnostics = acdc_converters_core::Diagnostics::new(&source, &mut converter_warnings);
    // Show what was rendered before reporting an input that failed.
    let rendered = files
        .iter()
        .try_for_each(|file| -> Result<(), TerminalError> {
            let mut parsed = parse_terminal_file(base_options, converter, file)?;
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
    let mut warning_count = 0;
    for (warnings, file) in &deferred {
        warning_count += warnings.render(WarningRenderContext::new().with_file(file));
    }
    warning_count += converter_warnings.render(WarningRenderContext::new());
    Ok(warning_count)
}

#[cfg(feature = "terminal")]
fn run_terminal_with_pager(
    args: &Args,
    base_options: &Options,
    document_attributes: OptionsBuilder<'static>,
    extensions: Option<&Extensions>,
) -> Result<ConversionSummary, TerminalError> {
    // Check if --out-file specifies a file (not stdout)
    // If so, write directly to file without pager
    let output_to_file = matches!(
        base_options.output_destination(),
        OutputDestination::File(_)
    );

    if args.stdin {
        return run_terminal_stdin(
            args,
            base_options,
            document_attributes,
            extensions,
            output_to_file,
        );
    }

    let files_to_process = selected_input_files(args);
    let pager = pager_command(args.no_pager || output_to_file);
    let converter = configure_pipeline(
        terminal_converter(args, base_options, document_attributes, output_to_file)?
            .with_deferred_graphics(pager.is_some()),
        extensions,
    );
    let mut summary = ConversionSummary::default();

    if let Some(pager) = pager {
        summary.warning_count =
            run_terminal_through_pager(&converter, base_options, files_to_process, pager)?;
    } else {
        for file in files_to_process {
            let parsed = parse_terminal_file(base_options, &converter, file)?;
            summary.warning_count += parsed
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

impl Display for BackendArg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            #[cfg(feature = "html")]
            Self::Html => f.write_str("html"),
            #[cfg(feature = "html")]
            Self::Html5s => f.write_str("html5s"),
            #[cfg(feature = "manpage")]
            Self::Manpage => f.write_str("manpage"),
            #[cfg(feature = "terminal")]
            Self::Terminal => f.write_str("terminal"),
            #[cfg(feature = "markdown")]
            Self::Markdown => f.write_str("markdown"),
            #[cfg(feature = "pdf")]
            Self::Pdf => f.write_str("pdf"),
        }
    }
}

/// CLI-local variant choice, parsed from `--variant` before being combined
/// with the backend into the typed [`Backend`]. Each arm is feature-gated
/// so disabling its converter removes its variant names from `--variant`
/// entirely.
#[cfg(any(feature = "html", feature = "markdown"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum VariantArg {
    #[cfg(feature = "html")]
    Standard,
    #[cfg(feature = "html")]
    Semantic,
    #[cfg(feature = "markdown")]
    #[value(name = "commonmark", alias = "cm")]
    CommonMark,
    #[cfg(feature = "markdown")]
    #[value(alias = "github", alias = "github-flavored")]
    Gfm,
}

#[cfg(any(feature = "html", feature = "markdown"))]
impl Display for VariantArg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            #[cfg(feature = "html")]
            Self::Standard => f.write_str("standard"),
            #[cfg(feature = "html")]
            Self::Semantic => f.write_str("semantic"),
            #[cfg(feature = "markdown")]
            Self::CommonMark => f.write_str("commonmark"),
            #[cfg(feature = "markdown")]
            Self::Gfm => f.write_str("gfm"),
        }
    }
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

/// Reject a `--variant` for a backend that doesn't define any. Interpolating
/// the backend name keeps the error consistent across no-variant backends
/// and means a future addition only needs one `resolve` arm, not a bespoke
/// error string.
#[cfg(all(
    any(feature = "manpage", feature = "pdf", feature = "terminal"),
    any(feature = "html", feature = "markdown")
))]
fn require_no_variant(backend: &'static str, variant: Option<VariantArg>) -> MietteResult<()> {
    if variant.is_some() {
        return Err(miette::miette!(
            "backend '{backend}' does not accept a variant"
        ));
    }
    Ok(())
}

impl BackendArg {
    /// Combine the CLI's separate `--backend` / `--variant` flags into a
    /// fully-typed [`Backend`], rejecting any combination the
    /// converter layer can't honor: the `html5s` alias paired with any
    /// variant, a markdown variant on the html backend (or vice versa),
    /// or any variant on a backend that has none.
    #[cfg(any(feature = "html", feature = "markdown"))]
    fn resolve(self, variant: Option<VariantArg>) -> MietteResult<Backend> {
        match (self, variant) {
            // The `html5s` alias is the surface spelling of "html + semantic".
            // Pairing it with `--variant` would be self-contradicting.
            #[cfg(feature = "html")]
            (Self::Html5s, Some(_)) => Err(miette::miette!(
                "--backend html5s does not accept a variant — it is a backwards-compat \
                 alias for `--backend html --variant semantic`. Drop --variant, or use \
                 `--backend html` with the variant of your choice."
            )),
            #[cfg(feature = "html")]
            (Self::Html5s, None) | (Self::Html, Some(VariantArg::Semantic)) => {
                Ok(Backend::Html(HtmlVariant::Semantic))
            }
            #[cfg(feature = "html")]
            (Self::Html, None | Some(VariantArg::Standard)) => {
                Ok(Backend::Html(HtmlVariant::Standard))
            }
            #[cfg(all(feature = "html", feature = "markdown"))]
            (Self::Html, Some(v @ (VariantArg::CommonMark | VariantArg::Gfm))) => Err(
                miette::miette!("variant '{v}' is not supported by backend 'html'"),
            ),
            #[cfg(feature = "markdown")]
            (Self::Markdown, None) => Ok(Backend::Markdown(MarkdownVariant::default())),
            #[cfg(feature = "markdown")]
            (Self::Markdown, Some(VariantArg::CommonMark)) => {
                Ok(Backend::Markdown(MarkdownVariant::CommonMark))
            }
            #[cfg(feature = "markdown")]
            (Self::Markdown, Some(VariantArg::Gfm)) => {
                Ok(Backend::Markdown(MarkdownVariant::GitHubFlavored))
            }
            #[cfg(all(feature = "markdown", feature = "html"))]
            (Self::Markdown, Some(v @ (VariantArg::Standard | VariantArg::Semantic))) => Err(
                miette::miette!("variant '{v}' is not supported by backend 'markdown'"),
            ),
            #[cfg(feature = "manpage")]
            (Self::Manpage, v) => require_no_variant("manpage", v).map(|()| Backend::Manpage),
            #[cfg(feature = "pdf")]
            (Self::Pdf, v) => require_no_variant("pdf", v).map(|()| Backend::Pdf),
            #[cfg(feature = "terminal")]
            (Self::Terminal, v) => require_no_variant("terminal", v).map(|()| Backend::Terminal),
        }
    }

    /// Resolve the backend when no compiled converter accepts `--variant`.
    #[cfg(not(any(feature = "html", feature = "markdown")))]
    fn resolve(self) -> Backend {
        match self {
            #[cfg(feature = "manpage")]
            Self::Manpage => Backend::Manpage,
            #[cfg(feature = "pdf")]
            Self::Pdf => Backend::Pdf,
            #[cfg(feature = "terminal")]
            Self::Terminal => Backend::Terminal,
        }
    }
}

fn build_attributes_map(values: &[String]) -> RawAttributes<'static> {
    let mut map = RawAttributes::with_capacity(values.len());

    for raw_attr in values {
        let attribute = parse_attribute(raw_attr);
        map.insert(attribute.name, attribute.value);
    }
    map
}

fn build_attribute_overrides(values: &[String]) -> RawAttributes<'static> {
    let mut overrides = RawAttributes::with_capacity(values.len());
    for raw_attr in values {
        let attribute = parse_attribute(raw_attr);
        if attribute.locked {
            overrides.insert(attribute.name, attribute.value);
        } else {
            // A later default cancels an earlier override for the same name.
            overrides.remove(&attribute.name);
        }
    }
    overrides
}

struct ParsedAttribute {
    name: Cow<'static, str>,
    value: AttributeValue<'static>,
    locked: bool,
}

fn strip_soft_modifier(value: &str) -> (&str, bool) {
    value
        .strip_suffix('@')
        .map_or((value, false), |value| (value, true))
}

fn parse_attribute(raw_attr: &str) -> ParsedAttribute {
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
                AttributeValue::String(value.to_string().into()),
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
        name: name.to_string().into(),
        value,
        locked,
    }
}

/// Build parser options from CLI args and base options
fn build_parser_options(args: &Args, base_options: &Options) -> OptionsBuilder<'static> {
    let mut builder = ParserOptions::builder()
        .with_safe_mode(base_options.safe_mode())
        .with_compatibility_mode(args.compatibility_mode)
        .with_max_total_include_bytes(args.max_total_include_bytes)
        .with_attributes(build_attribute_overrides(&args.attributes))
        .with_defaults(build_attributes_map(&args.attributes));

    if base_options.timings() {
        builder = builder.with_timings();
    }

    if args.strict {
        builder = builder.with_strict();
    }

    if args.force_local_file_xrefs {
        builder = builder.with_force_local_file_xrefs();
    }

    builder
}
