//! Active and inactive block-conditional preprocessing benchmark.
//!
//! Disabled by default (`bench = false` / `test = false` in `Cargo.toml`). Run
//! it explicitly when changing conditional preprocessing:
//!
//! ```text
//! cargo bench --bench conditional_bench
//! ```
//!
//! `active` and `inactive` parse byte-identical inputs with only the document
//! attributes changed. `plain_control` bypasses preprocessing, while
//! `slow_path_control` forces the ordinary preprocessor rebuild without using a
//! conditional. Keep the controls when comparing revisions so uniform machine
//! or codegen shifts are distinguishable from conditional-path changes.
//! `conditional_files` repeats empty conditionals through `parse_file` to measure
//! file-path overhead separately from parsing their contents.
//!
//! For an acceptance comparison, put this same benchmark in the old and new
//! worktrees, then run
//! `python3 acdc-parser/benches/compare_conditionals.py --old OLD --new NEW`.
//! The runner performs seven alternating pairs and fails unless both active and
//! inactive cases improve by at least 2% after adjustment by `plain_control`.

use std::{fmt::Write as _, fs, hint::black_box};

use acdc_parser::{CompatibilityMode, Options, parse, parse_file};
use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};

const LINE_COUNTS: [usize; 2] = [1_000, 10_000];

fn push_listing(document: &mut String, line_count: usize) {
    document.push_str("....\n");
    for line in 0..line_count {
        let _ = writeln!(
            document,
            "line {line:05}: fixed conditional benchmark payload"
        );
    }
    document.push_str("....\n");
}

fn conditional_document(line_count: usize) -> String {
    let mut document = String::with_capacity(line_count * 50);
    document.push_str("ifdef::bench-active[]\n");
    push_listing(&mut document, line_count);
    document.push_str("endif::bench-active[]\n");
    document
}

fn plain_control_document(line_count: usize) -> String {
    let mut document = String::with_capacity(line_count * 50);
    push_listing(&mut document, line_count);
    document
}

fn slow_path_control_document(line_count: usize) -> String {
    let mut document = String::with_capacity(line_count * 50);
    document.push_str(":bench-note: fixed \\\ncontinuation\n\n");
    push_listing(&mut document, line_count);
    document
}

#[allow(
    clippy::expect_used,
    reason = "Invalid benchmark setup must fail the run"
)]
fn conditional_benchmark(c: &mut Criterion) {
    let mut group = c.benchmark_group("conditionals");

    let active_options = Options::builder()
        .with_attribute("bench-active", true)
        .build()
        .expect("valid benchmark attributes");
    let inactive_options = Options::default();

    for line_count in LINE_COUNTS {
        let conditional = conditional_document(line_count);
        let plain_control = plain_control_document(line_count);
        let slow_path_control = slow_path_control_document(line_count);

        assert!(parse(&conditional, &active_options).is_ok());
        assert!(parse(&conditional, &inactive_options).is_ok());
        assert!(parse(&plain_control, &inactive_options).is_ok());
        assert!(parse(&slow_path_control, &inactive_options).is_ok());

        group.bench_with_input(
            BenchmarkId::new("active", line_count),
            &conditional,
            |b, input| b.iter(|| black_box(parse(black_box(input), &active_options))),
        );
        group.bench_with_input(
            BenchmarkId::new("inactive", line_count),
            &conditional,
            |b, input| b.iter(|| black_box(parse(black_box(input), &inactive_options))),
        );
        group.bench_with_input(
            BenchmarkId::new("plain_control", line_count),
            &plain_control,
            |b, input| b.iter(|| black_box(parse(black_box(input), &inactive_options))),
        );
        group.bench_with_input(
            BenchmarkId::new("slow_path_control", line_count),
            &slow_path_control,
            |b, input| b.iter(|| black_box(parse(black_box(input), &inactive_options))),
        );
    }

    group.finish();

    let mut group = c.benchmark_group("conditional_files");
    let path = std::env::temp_dir().join(format!(
        "acdc-conditional-benchmark-{}.adoc",
        std::process::id()
    ));
    drop(fs::File::create_new(&path).expect("create benchmark file"));
    for count in LINE_COUNTS {
        let input = "ifdef::bench-active[]\nendif::bench-active[]\n".repeat(count);
        fs::write(&path, input).expect("write file conditionals");
        for (name, options) in [("active", &active_options), ("inactive", &inactive_options)] {
            assert!(parse_file(&path, options).is_ok());
            group.bench_with_input(BenchmarkId::new(name, count), options, |b, options| {
                b.iter(|| black_box(parse_file(black_box(&path), options)));
            });
        }
    }
    fs::remove_file(path).expect("remove benchmark file");
    group.finish();
}

#[allow(
    clippy::expect_used,
    reason = "Invalid benchmark setup must fail the run"
)]
fn ifeval_benchmark(c: &mut Criterion) {
    // Empty bodies isolate the cost of parsing and comparing operands. Both
    // modes make the same decisions for this mix of strings and decimals.
    let mut group = c.benchmark_group("ifeval");
    let expressions = concat!(
        "ifeval::[\"{level}\" == \"high\"]\nendif::[]\n",
        "ifeval::[{number} < 2.5]\nendif::[]\n",
    )
    .repeat(500);
    for (name, mode) in [
        ("asciidoctor", CompatibilityMode::Asciidoctor),
        ("draft", CompatibilityMode::Draft),
    ] {
        let options = Options::builder()
            .with_compatibility_mode(mode)
            .with_attributes([("level", "high"), ("number", "3.25")])
            .build()
            .expect("valid ifeval attributes");
        let result = parse(&expressions, &options).expect("valid ifeval input");
        assert_eq!(result.conditionals().len(), 1000);
        assert_eq!(result.conditionals().filter(|d| d.is_active()).count(), 500);
        assert!(result.warnings().is_empty());
        group.bench_function(name, |b| {
            b.iter(|| black_box(parse(black_box(&expressions), &options)));
        });
    }
    group.finish();
}

criterion_group!(benches, conditional_benchmark, ifeval_benchmark);
criterion_main!(benches);
