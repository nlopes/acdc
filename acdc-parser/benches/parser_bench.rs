use std::{fmt::Write as _, fs, hint::black_box, time::Duration};

use acdc_parser::{
    Options,
    extensions::{
        BlockMacroOutput, BlockMacroProcessor, DisplayLabel, Extension, InlineConversionContext,
        InlineInvocation, InlineMacroProcessor, InlineMatcher, InlineSpec, MacroInvocation,
        PrepareOptions, PreparedDocument, ProcessorError, Registry,
    },
    parse, parse_file, parse_inline,
};
use criterion::{
    BenchmarkGroup, BenchmarkId, Criterion, criterion_group, criterion_main, measurement::WallTime,
};

#[allow(clippy::expect_used)]
fn parse_benchmark(c: &mut Criterion) {
    let mut group = c.benchmark_group("parser");

    group.bench_function("parse_inline/control", |b| {
        b.iter(|| {
            black_box(parse_inline(
                black_box("Plain words with *strong* and _emphasis_."),
                &Options::default(),
            ))
        });
    });

    let fixture_files_without_ext = vec![
        "basic_header",
        "stem_blocks",
        "video_comprehensive",
        "inline_heavy",
        "document_attributes_nested",
        "passthrough_nested_markup",
        "table_cell_styles",
        "table_cell_colspan",
        "table_cell_duplication",
        "table_cell_span_combined",
        "table_csv_multiline",
        "table_nested_basic",
    ];

    for name in fixture_files_without_ext {
        let content = fs::read_to_string(format!("fixtures/tests/{name}.adoc"))
            .expect("Failed to read benchmark fixture file");
        group.bench_with_input(BenchmarkId::new("parse", name), &content, |b, input| {
            b.iter(|| black_box(parse(black_box(input), &Options::default())));
        });
    }

    for pairs in [960, 1920] {
        let content = format!(
            "* First\n{}More text.",
            "[.style]\n// comment\n".repeat(pairs)
        );
        group.bench_with_input(
            BenchmarkId::new("list_attribute_run", pairs),
            &content,
            |b, input| b.iter(|| black_box(parse(black_box(input), &Options::default()))),
        );
    }

    let duplicated_table = format!(
        ":name: World\n\n[cols=\"3*\"]\n|===\n{}|===\n",
        "3*|Hello *{name}* and _text_.\n".repeat(500)
    );
    assert!(parse(&duplicated_table, &Options::default()).is_ok());
    group.bench_with_input(
        BenchmarkId::new("parse", "table_duplication_500"),
        &duplicated_table,
        |b, input| b.iter(|| black_box(parse(black_box(input), &Options::default()))),
    );

    // Additional benchmark with a larger file
    let content =
        fs::read_to_string("../ARCHITECTURE.adoc").expect("Failed to read benchmark fixture file");
    group.bench_with_input(
        BenchmarkId::new("parse", "ARCHITECTURE"),
        &content,
        |b, input| {
            b.iter(|| black_box(parse(black_box(input), &Options::default())));
        },
    );

    // Large-document size ladder: isolates pure parser time (no CLI startup,
    // no file IO, no HTML rendering) so we can measure the asymptotic gap
    // against asciidoctor without the noise of a full `convert` pipeline.
    for size in &["5KB", "50KB", "macros_50KB", "250KB", "500KB", "1MB"] {
        let path = format!("fixtures/samples/different-sizes/test_sample_{size}.adoc");
        if let Ok(content) = fs::read_to_string(&path) {
            if *size == "1MB" {
                group.measurement_time(Duration::from_secs(10));
            }
            group.bench_with_input(
                BenchmarkId::new("parse", format!("sample_{size}")),
                &content,
                |b, input| {
                    b.iter(|| black_box(parse(black_box(input), &Options::default())));
                },
            );
        } else {
            eprintln!("skipping missing fixture: {path}");
        }
    }

    group.finish();
}

fn inline_scanning_benchmark(c: &mut Criterion) {
    let mut group = c.benchmark_group("inline_scanning");
    for (name, input) in [
        (
            "plain_ascii",
            "Ordinary words and punctuation, with 123 numbers. ".repeat(64),
        ),
        (
            "macro_near_misses",
            "anchors: imagery: keyboards: menus: stems: xreferences: ".repeat(64),
        ),
        (
            "incomplete_nested_icons",
            r"See link:page[icon:flag[Label\]] now. ".repeat(256),
        ),
        (
            "sparse_typography",
            format!(
                "{}Copyright (C), a word--pair, and an arrow ->.",
                "Ordinary words and numbers 123. ".repeat(64)
            ),
        ),
        (
            "dense_typography",
            "(C) (R) (TM) ... word--pair don't -> <= &lt;- ".repeat(64),
        ),
        (
            "unicode",
            "Élan, Ελληνικά, 日本語 and *formatted* text. ".repeat(64),
        ),
    ] {
        assert!(parse_inline(&input, &Options::default()).is_ok());
        group.bench_with_input(
            BenchmarkId::new("parse_inline", name),
            &input,
            |b, input| {
                b.iter(|| black_box(parse_inline(black_box(input), &Options::default())));
            },
        );
    }
    group.finish();
}

#[allow(clippy::expect_used)]
fn attribute_declaration_benchmark(c: &mut Criterion) {
    let mut group = c.benchmark_group("document_attributes");
    let header = format!(
        "= Attributes\n:source: value\n{}\nParagraph.\n",
        ":value: {source}\n".repeat(200)
    );
    let metadata_text = format!(
        "= Attributes\n:source: value\n\n{}",
        "[.role]\n:value: {source}\nParagraph {value}.\n\n".repeat(200)
    );
    let metadata_presence = format!(
        "= Attributes\n\n{}",
        "[.role]\n:flag:\n:!flag:\nParagraph.\n\n".repeat(200)
    );
    for (name, input) in [
        ("header_200", header),
        ("metadata_text_200", metadata_text),
        ("metadata_presence_200", metadata_presence),
        (
            "word_after_closing_marker",
            format!(
                ":v: pass:q[D]\n\n[subs=\"attributes,quotes,macros\"]\n{}",
                "See *word*{v} now. ".repeat(512)
            ),
        ),
    ] {
        assert!(parse(&input, &Options::default()).is_ok());
        group.bench_with_input(BenchmarkId::new("parse", name), &input, |b, input| {
            b.iter(|| black_box(parse(black_box(input), &Options::default())));
        });
    }
    for (name, author) in [("single_name", "Jane"), ("full_name", "Jane Doe")] {
        for count in [400, 800, 1600] {
            let input = format!("= Title\n{}\n\nBody.", vec![author; count].join("; "));
            let options = Options::default();
            assert!(parse(&input, &options).is_ok());
            group.bench_with_input(BenchmarkId::new(name, count), &input, |b, input| {
                b.iter(|| black_box(parse(black_box(input), &options)));
            });
        }
    }
    for (name, body) in [
        ("revision_warnings", "ifndef::skip[ok]\n"),
        ("revision_warnings_plain", "ok\n"),
    ] {
        for count in [500, 1000, 2000] {
            let input = format!(
                ":attribute-missing: warn\n= Title\nJane Doe\nv1, Today: {}\n\n{}",
                "{x}".repeat(count),
                body.repeat(count)
            );
            let options = Options::default();
            assert!(parse(&input, &options).is_ok_and(|doc| doc.warnings().len() == count));
            group.bench_with_input(BenchmarkId::new(name, count), &input, |b, input| {
                b.iter(|| black_box(parse(black_box(input), &options)));
            });
        }
    }
    for (name, span) in [("bold", "*abc* "), ("bold_passthrough", "*pass:[x]* ")] {
        for count in [512, 1024, 2048] {
            let input = format!(":x: pass:normal[{}]\n\n{{x}}", span.repeat(count));
            assert!(parse(&input, &Options::default()).is_ok());
            group.bench_with_input(BenchmarkId::new(name, count), &input, |b, input| {
                b.iter(|| black_box(parse(black_box(input), &Options::default())));
            });
        }
    }
    let options = Options::builder()
        .with_attribute("max-attribute-value-size", "65536")
        .build()
        .expect("valid benchmark options");
    attribute_alias_benchmarks(&mut group, &options);
    for (name, later) in [
        ("revision_frozen", "other"),
        ("revision_unchanged", "first"),
    ] {
        for count in [512, 1024, 2048] {
            let input = format!(
                ":x: first\n:f: pass:q,a[_ok_ {{x}}]\n:x: {later}\n= T\nJane Doe\nv1, D: {}\n\nBody {{revremark}}",
                "{f} ".repeat(count)
            );
            assert!(parse(&input, &options).is_ok_and(|parsed| {
                parsed
                    .document()
                    .attributes()
                    .get("revremark")
                    .and_then(|value| value.text())
                    .is_some_and(|text| text.matches("_ok_ first").count() == count)
            }));
            group.bench_with_input(BenchmarkId::new(name, count), &input, |b, input| {
                b.iter(|| black_box(parse(black_box(input), &options)));
            });
        }
    }
    group.finish();
}

fn attribute_alias_benchmarks(group: &mut BenchmarkGroup<'_, WallTime>, options: &Options) {
    // Grow the surrounding map with the number of uses. Copying that map
    // on every expansion is not visible with a fixed set of declarations.
    for (name, value, later) in [
        ("replay_lt", "pass:q,a[_ok_ {lt}]", "Z"),
        ("replay_text", "pass:q,a[_ok_ {plain}]", "Z"),
        ("replay_macro", "pass:a,m[{plain} {amp}]", "later"),
        ("replay_macro_control", "pass:a,m[{plain} {amp}]", "Z"),
        ("replay_target", "pass:m,a[link:{plain}.html[go]]", "later"),
        (
            "replay_target_control",
            "pass:m,a[link:{plain}.html[go]]",
            "Z",
        ),
    ] {
        for count in [800, 1600, 3200] {
            let mut input = String::new();
            for i in 0..count {
                let _ = writeln!(input, ":a{i}: first");
            }
            let _ = writeln!(input, ":plain: Z\n:f: {value}\n:plain: {later}\n");
            input.push_str(&"{f}\n\n".repeat(count));
            assert!(
                parse(&input, options)
                    .is_ok_and(|parsed| { parsed.document().blocks().count() == count })
            );
            group.bench_with_input(BenchmarkId::new(name, count), &input, |b, input| {
                b.iter(|| black_box(parse(black_box(input), options)));
            });
        }
    }
    for (name, unit) in [
        ("reference_tail", "{head}{end} "),
        ("reference_tail_control", "{word}{end} "),
        ("adjacent_words", "{word}"),
    ] {
        for count in [1024, 2048, 4096] {
            let input = format!(
                ":head: pass:q[&co]\n:end: pass:q[py;X]\n:word: pass:q[title]\n\n\
                 [subs=\"attributes,specialchars,replacements\"]\n{}",
                unit.repeat(count)
            );
            assert!(parse(&input, options).is_ok_and(|parsed| parsed.warnings().is_empty()));
            group.bench_with_input(BenchmarkId::new(name, count), &input, |b, input| {
                b.iter(|| black_box(parse(black_box(input), options)));
            });
        }
    }
    for (name, unit) in [
        ("alias_lt", "{lt} "),
        ("alias_amp", "{amp} "),
        ("alias_comment", "{lt}!-- "),
        ("alias_literal", "& "),
    ] {
        for count in [1024, 2048, 4096] {
            let input = format!(":x: {}\n\n{{x}}", unit.repeat(count));
            assert!(parse(&input, options).is_ok_and(|parsed| {
                parsed
                    .document()
                    .attributes()
                    .get("x")
                    .and_then(|value| value.text())
                    .is_some_and(|text| text.split_whitespace().count() == count)
            }));
            group.bench_with_input(BenchmarkId::new(name, count), &input, |b, input| {
                b.iter(|| black_box(parse(black_box(input), options)));
            });
        }
    }
}

#[allow(clippy::expect_used)]
fn diagnostic_collection_benchmark(c: &mut Criterion) {
    let mut group = c.benchmark_group("diagnostic_collection");
    let options = Options::default();
    for (name, source, warnings) in [
        (
            "quiet",
            "A paragraph with *bold*, _emphasis_, and `code`.\n\n".repeat(1000),
            0,
        ),
        (
            "duplicate_ids",
            "[[duplicate]]\nA *formatted* paragraph.\n\n".repeat(1000),
            999,
        ),
    ] {
        let file = tempfile::NamedTempFile::new().expect("create benchmark input");
        fs::write(file.path(), &source).expect("write benchmark input");
        assert_eq!(
            parse(&source, &options)
                .expect("valid benchmark")
                .warnings()
                .len(),
            warnings
        );
        assert_eq!(
            parse_file(file.path(), &options)
                .expect("valid benchmark file")
                .warnings()
                .len(),
            warnings
        );
        group.bench_with_input(BenchmarkId::new("string", name), &source, |b, input| {
            b.iter(|| black_box(parse(black_box(input), &options)));
        });
        group.bench_with_input(BenchmarkId::new("file", name), file.path(), |b, input| {
            b.iter(|| black_box(parse_file(black_box(input), &options)));
        });
    }
    group.finish();
}

#[derive(Clone)]
struct CheapMacro;

impl BlockMacroProcessor for CheapMacro {
    fn process(
        &mut self,
        invocation: &MacroInvocation<'_>,
        _: &mut acdc_parser::extensions::MacroExecutionContext,
    ) -> Result<BlockMacroOutput, ProcessorError> {
        black_box(invocation);
        Ok(BlockMacroOutput::None)
    }
}

impl InlineMacroProcessor for CheapMacro {
    fn process(
        &mut self,
        _: &InlineInvocation<'_>,
        _: &mut InlineConversionContext<'_>,
    ) -> Result<InlineSpec, ProcessorError> {
        Ok(InlineSpec::LineBreak)
    }
}

#[allow(clippy::expect_used)]
fn extension_benchmark(c: &mut Criterion) {
    let mut group = c.benchmark_group("extensions");
    let options = Options::default();
    let ordinary = include_str!("../fixtures/tests/basic_header.adoc");
    let empty = Options::builder()
        .with_extension_registry(Registry::default())
        .build()
        .expect("valid benchmark options");
    let mut builder = Registry::builder();
    for index in 0..100 {
        builder
            .register(Extension::block_macro(format!("cheap{index}"), CheapMacro))
            .expect("valid benchmark registration");
    }
    let registered = Options::builder()
        .with_extension_registry(builder.build())
        .build()
        .expect("valid benchmark options");
    group.bench_function("empty_registry", |b| {
        b.iter(|| black_box(parse(black_box(ordinary), &empty)));
    });
    group.bench_function("unused_registrations_100", |b| {
        b.iter(|| black_box(parse(black_box(ordinary), &registered)));
    });
    let mut inlines = Registry::builder();
    for index in 0..100 {
        inlines
            .register(Extension::inline_macro(
                format!("cheap{index}"),
                InlineMatcher::Full,
                CheapMacro,
            ))
            .expect("valid inline registration");
    }
    let inlines = Options::builder()
        .with_extension_registry(inlines.build())
        .build()
        .expect("valid benchmark options");
    group.bench_function("unused_inline_registrations_100", |b| {
        b.iter(|| black_box(parse(black_box(ordinary), &inlines)));
    });
    let macros = "cheap0::target[]\n\n".repeat(1000);
    assert!(parse(&macros, &registered).is_ok());
    group.bench_function("cheap_callbacks_1000", |b| {
        b.iter(|| black_box(parse(black_box(&macros), &registered)));
    });
    let mut nested = String::new();
    for section in 0..1000 {
        writeln!(
            nested,
            "== Section {section}\n\n====\n****\n* Parent\n** Child\n****\n====\n"
        )
        .expect("write benchmark input");
    }
    assert!(parse(&nested, &options).is_ok());
    group.bench_function("large_nested", |b| {
        b.iter(|| black_box(parse(black_box(&nested), &options)));
    });
    group.finish();
}

// Hold the parsed document across iterations. The number of paragraphs
// stays fixed as the number of authored macro calls increases.
#[allow(clippy::expect_used)]
fn preparation_benchmark(c: &mut Criterion) {
    let mut builder = Registry::builder();
    builder
        .register(Extension::inline_macro(
            "tag",
            InlineMatcher::Short,
            CheapMacro,
        ))
        .expect("valid inline registration");
    let registry = builder.build();
    let options = Options::builder()
        .with_extension_registry(registry.clone())
        .build()
        .expect("valid benchmark options");
    let settings = PrepareOptions::new("html5").with_registry(&registry);
    let mut group = c.benchmark_group("extensions/prepare");
    for (calls, per_paragraph) in [(0, 1), (1, 1), (512, 1), (8192, 1), (8192, 8)] {
        let affected = calls / per_paragraph;
        let macros = vec!["tag:[one]"; per_paragraph].join(" ");
        let mut source = String::new();
        for index in 0..8192 {
            if index % 4096 == 0 {
                writeln!(source, "== Part {index}\n").expect("write heading");
            }
            let value = if affected != 0 && index % (8192 / affected) == 0 {
                macros.as_str()
            } else {
                "ninebytes"
            };
            writeln!(
                source,
                "A *small* paragraph {index} with {value} and ordinary text.\n"
            )
            .expect("write paragraph");
        }
        let parsed = parse(&source, &options).expect("parse benchmark document");
        let doc = parsed.document();
        assert_eq!(doc.has_inline_macros(), calls != 0);
        let id = if per_paragraph == 1 {
            calls.to_string()
        } else {
            format!("{calls}-grouped")
        };
        group.bench_function(BenchmarkId::from_parameter(id), |b| {
            b.iter(|| {
                PreparedDocument::prepare(black_box(doc), &settings, |_| DisplayLabel::Title)
                    .expect("prepare benchmark document")
            });
        });
    }
    group.finish();
}

// This only uses the standard library. It controls for machine drift and
// binary layout without exercising the parser's changed coordinate adapters.
#[inline(never)]
fn source_line_lengths(input: &str) -> usize {
    input.lines().map(str::len).sum()
}

#[inline(never)]
fn source_checksum(input: &str) -> u64 {
    input.bytes().fold(0_u64, |checksum, byte| {
        checksum.wrapping_mul(31).wrapping_add(u64::from(byte))
    })
}

fn unchanged_control_benchmark(c: &mut Criterion) {
    let input = include_str!("../../ARCHITECTURE.adoc");
    c.bench_function("unchanged/source_line_lengths", |b| {
        b.iter(|| black_box(source_line_lengths(black_box(input))));
    });
    c.bench_function("unchanged/source_checksum", |b| {
        b.iter(|| black_box(source_checksum(black_box(input))));
    });
}

criterion_group!(
    benches,
    parse_benchmark,
    inline_scanning_benchmark,
    attribute_declaration_benchmark,
    diagnostic_collection_benchmark,
    extension_benchmark,
    preparation_benchmark,
    unchanged_control_benchmark
);
criterion_main!(benches);
