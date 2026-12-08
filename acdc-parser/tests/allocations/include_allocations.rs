//! Allocation budgets for ordinary parsing of unchanged selected includes.

use std::{fmt::Write as _, hint::black_box, path::Path, process::Command};

use acdc_parser::{
    CompatibilityMode, IncludeLoader, Options, SafeMode, ast::BlockKind, parse_file,
};
use stats_alloc::Region;

use super::ALLOCATOR;

const SELECTED: &str = "First selected line.\nSecond selected line.";
const TAGGED: &str = "ignored\n// tag::body[]\nFirst selected line.\nSecond selected line.\n// end::body[]\nignored\n";

fn parse_allocations(
    path: &Path,
    options: &Options<'_>,
    includes: usize,
    selection: &str,
    part: &str,
) -> Result<usize, Box<dyn std::error::Error>> {
    std::fs::write(path.with_file_name("part.adoc"), part)?;
    let mut source = String::from("= Includes\n\n");
    for _ in 0..includes {
        writeln!(source, "include::part.adoc[{selection}]\n")?;
    }
    std::fs::write(path, source)?;
    let _ = black_box(parse_file(path, options)?);
    let region = Region::new(ALLOCATOR);
    let parsed = parse_file(path, options)?;
    let allocations = region.change().allocations;
    assert_eq!(parsed.document().blocks().count(), includes);
    for block in parsed.document().blocks() {
        let BlockKind::Paragraph(paragraph) = block.kind() else {
            return Err("expected a selected paragraph".into());
        };
        assert_eq!(paragraph.source_text(), Some(SELECTED));
    }
    Ok(allocations)
}

fn unchanged_selected_include_allocation_budgets() -> Result<(), Box<dyn std::error::Error>> {
    // Pin time in a child process so timestamp-cache refreshes cannot enter
    // the measured region, without changing this process's environment.
    if std::env::var("SOURCE_DATE_EPOCH").as_deref() != Ok("0") {
        let name = format!(
            "{}::unchanged_selected_include_allocation_budgets",
            crate::module_name(module_path!())
        );
        let output = Command::new(std::env::current_exe()?)
            .args(["--exact", &name, "--nocapture"])
            .env("SOURCE_DATE_EPOCH", "0")
            .output()?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "{stdout}");
        // A filter that matches nothing also exits successfully.
        assert!(stdout.contains("1 passed"), "child ran no test:\n{stdout}");
        return Ok(());
    }

    let directory = tempfile::tempdir()?;
    let path = directory.path().join("main.adoc");
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder()
            .with_compatibility_mode(mode)
            .with_safe_mode(SafeMode::Safe)
            .with_include_loader(IncludeLoader::System)
            .build()?;
        for (includes, file_budget) in [(1, 132), (10, 627), (50, 2_827), (200, 11_077)] {
            // The control opens the same files and produces the same paragraphs. Its
            // allocation count includes the platform's filesystem and path handling.
            let whole = parse_allocations(&path, &options, includes, "", SELECTED)?;
            for (selection, limit) in [("tag=body", whole + 11 * includes), ("lines=3..4", whole)] {
                let limit = if cfg!(windows) {
                    limit
                } else {
                    limit.min(file_budget)
                };
                let selected = parse_allocations(&path, &options, includes, selection, TAGGED)?;
                assert!(
                    selected <= limit,
                    "{mode:?}, {selection}, {includes} includes: {selected} allocations, limit {limit}, whole-file control {whole}"
                );
            }
        }
    }
    Ok(())
}

pub(super) fn trials() -> Vec<libtest_mimic::Trial> {
    trials! {
        tests: [unchanged_selected_include_allocation_budgets],
    }
}
