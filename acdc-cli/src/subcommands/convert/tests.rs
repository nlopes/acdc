#[cfg(feature = "pdf")]
use crate::Commands;
use std::{convert::Infallible, error::Error};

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
            batch::map_batch(&args, |path| {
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
fn fail_on_warnings_counts_pager_diagnostics_after_all_inputs_finish() -> Result<(), Box<dyn Error>>
{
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
        let options = cli_attributes(&values.map(str::to_string)).build()?;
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
fn repeated_flags_match_asciidoctor_before_and_after_a_document_entry() -> Result<(), Box<dyn Error>>
{
    for (flags, initial, assigned) in [
        (["x=a", "x@=b", "x=c"], Some("b"), Some("document")),
        (["x=a", "x!", "x=c@"], None, None),
        (["x=a", "!x=@", "x=c"], None, Some("document")),
        (["x=a", "x!=@", "x=c"], None, Some("document")),
        (["x=a", "X=b", "x=c"], Some("b"), Some("b")),
        (["x=a", "x=b@", "x=c"], Some("c"), Some("c")),
        (["x=a", "x!", "x@=c@"], Some("c@"), Some("document")),
    ] {
        let options = cli_attributes(&flags.map(str::to_string)).build()?;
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
    let parsed = parse_attribute("max-include-depth", Some("064"));
    assert_eq!(parsed.value, AttributeValue::from("064"));

    let attributes = cli_attributes(&["max-include-depth=064".to_string()])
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
