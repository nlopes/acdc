use std::{
    error::Error,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use acdc_converters_core::{
    ConversionResult, Options, TimingFormat,
    pipeline::{Extensions, Pipeline, PipelineTimings},
};
use acdc_parser::{OptionsBuilder, ParseResult, Warning};
use miette::Result as MietteResult;
use rayon::prelude::*;

use super::{
    Args, ConversionSummary, DiagnosticSummary, TimingMode, WarningRenderContext, WarningRenderer,
    attempt_timings, configure_pipeline, detailed_parser_timings, parse_with_report,
    report_extension_timings, selected_input_files,
};
#[cfg(feature = "pdf")]
use super::{BackendArg, configure_single_pdf_workers};
use crate::{
    error,
    timing::{
        batch::{TimingEntry, render_summary},
        convert::render_extension_timings,
        parser_report,
    },
};

/// Run a converter against the inputs. The factory supplies backend-specific
/// settings, such as HTML or Markdown variants.
#[tracing::instrument(skip(base_options, document_attributes, make_converter))]
pub(super) fn run_converter<P, F>(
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
        return convert_reader(args, &converter, std::io::stdin().lock());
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

pub(super) fn convert_reader<P>(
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
pub(super) fn map_batch<T: Send, E: Send>(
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
