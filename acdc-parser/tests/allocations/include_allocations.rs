//! Allocation budgets for ordinary parsing of unchanged selected includes.

use std::{fmt::Write as _, hint::black_box, process::Command};

use acdc_parser::{CompatibilityMode, IncludeLoader, Options, SafeMode, parse_file};
use stats_alloc::Region;

use super::ALLOCATOR;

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
    std::fs::write(
        directory.path().join("part.adoc"),
        "ignored\n// tag::body[]\nFirst selected line.\nSecond selected line.\n// end::body[]\nignored\n",
    )?;
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder()
            .with_compatibility_mode(mode)
            .with_safe_mode(SafeMode::Safe)
            .with_include_loader(IncludeLoader::System)
            .build()?;
        for selection in ["tag=body", "lines=3..4"] {
            // Main's include-attribute decoding adds two allocations per include.
            // These bounds retain the fixed overhead and match the updated baseline.
            for (includes, budget) in [(1, 132), (10, 627), (50, 2_827), (200, 11_077)] {
                let mut source = String::from("= Includes\n\n");
                for _ in 0..includes {
                    writeln!(source, "include::part.adoc[{selection}]\n")?;
                }
                std::fs::write(&path, source)?;
                let _ = black_box(parse_file(&path, &options)?);
                let region = Region::new(ALLOCATOR);
                let parsed = parse_file(&path, &options)?;
                let stats = region.change();
                assert!(
                    stats.allocations <= budget,
                    "{mode:?}, {selection}, {includes} includes: {stats:?}"
                );
                assert_eq!(parsed.document().blocks().count(), includes);
                let _ = black_box(parsed);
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
