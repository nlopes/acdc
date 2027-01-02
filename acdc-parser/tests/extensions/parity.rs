//! An active registry must not change how ordinary content parses.

mod block_boundaries;

use std::{
    error::Error,
    fs,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use acdc_parser::{
    AttributeValue, CompatibilityMode, Options, ParseResult, SafeMode, SourceLocation, WarningKind,
    ast::{BlockKind, BlockRef, StructuralRef},
    extensions::{BlockBuilder, Extension, MacroExecutionContext, MacroInvocation, Registry},
};

use super::TestResult;

/// A skipped conditional keeps the reader from passing the source through, so
/// the parse goes through the streaming source reader.
const STREAMED_TAIL: &str = "\n\nifdef::not-set[]\nHidden.\nendif::[]\n";

/// A registry that forces the streaming reader without changing the document.
fn streaming_registry() -> Registry {
    let mut builder = Registry::builder();
    builder.always_read_in_source_order();
    builder.build()
}

/// Parse `source` both ways in `mode`, require identical results, and return
/// the ordinary result for further checks.
fn assert_streamed_parity(
    source: &str,
    mode: CompatibilityMode,
) -> Result<ParseResult, Box<dyn std::error::Error>> {
    assert_streamed_parity_with(
        source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )
}

/// [`assert_streamed_parity`] with caller-selected options.
fn assert_streamed_parity_with(
    source: &str,
    options: &Options,
) -> Result<ParseResult, Box<dyn std::error::Error>> {
    let mode = options.compatibility_mode();
    let ordinary = acdc_parser::parse(source, options)?;
    let options = options
        .clone()
        .into_builder()
        .with_extension_registry(streaming_registry())
        .build()?;
    let streamed = acdc_parser::parse(source, &options)?;
    pretty_assertions::assert_eq!(
        serde_json::to_value(streamed.document())?,
        serde_json::to_value(ordinary.document())?,
        "{mode:?}: {source:?}"
    );
    pretty_assertions::assert_eq!(
        streamed.warnings(),
        ordinary.warnings(),
        "{mode:?}: {source:?}"
    );
    pretty_assertions::assert_eq!(
        streamed.preprocessed_source(),
        ordinary.preprocessed_source(),
        "{mode:?}: {source:?}"
    );
    Ok(ordinary)
}

fn greet_registry(calls: &Arc<AtomicUsize>) -> Result<Registry, Box<dyn std::error::Error>> {
    let calls = Arc::clone(calls);
    let mut builder = Registry::builder();
    builder.register(Extension::block_macro(
        "greet",
        move |invocation: &MacroInvocation<'_>, _: &mut MacroExecutionContext| {
            calls.fetch_add(1, Ordering::SeqCst);
            // Echo the source so parity tests can compare the entire document.
            Ok(BlockBuilder::paragraph(invocation.source.to_string()).into())
        },
    ))?;
    Ok(builder.build())
}

fn section_levels<'doc>(blocks: impl Iterator<Item = BlockRef<'doc>>, levels: &mut Vec<u8>) {
    for block in blocks {
        if let BlockKind::Section(section) = block.kind() {
            levels.push(section.level());
            section_levels(section.blocks(), levels);
        }
    }
}

fn out_of_sequence(warnings: &[acdc_parser::Warning]) -> usize {
    warnings
        .iter()
        .filter(|warning| matches!(warning.kind, WarningKind::SectionLevelOutOfSequence { .. }))
        .count()
}

#[rstest::rstest]
fn conditional_entries_see_implicit_header_fields(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values("drop", "drop-line")] policy: &str,
) -> TestResult {
    let source = format!(
        r#":attribute-missing: {policy}
:early: {{author}}
:writer: Ada
= Doc
// Byline
{{writer}} Lovelace <ada@example.org>
v2.1, 2026-01-01
:writer: Grace
:byline: {{author}}
:credit: {{firstname}} {{revnumber}}

ifeval::["{{early}}" == ""]
ifeval::["{{byline}}" == "Ada Lovelace"]
ifeval::["{{credit}}" == "Ada 2.1"]
Visible.
endif::[]
endif::[]
endif::[]"#
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    assert_eq!(
        parsed.preprocessed_source().contains("Visible."),
        mode == CompatibilityMode::Asciidoctor
    );
    let attrs = parsed.document().attributes();
    assert_eq!(
        attrs.get("byline").and_then(|v| v.text()),
        Some("Ada Lovelace")
    );
    assert_eq!(attrs.get("credit").and_then(|v| v.text()), Some("Ada 2.1"));
    Ok(())
}

#[rstest::rstest]
#[case("Doc\n===\nAda Lovelace")]
#[case("= Doc\nifdef::backend[Ada Lovelace]")]
#[case("= Doc\n:writer: Grace\nifdef::backend[:writer: Ada]\n{writer} Lovelace")]
#[case("= Doc\n:writer: Ada\nifndef::backend[:writer: Grace]\n{writer} Lovelace")]
#[case("= Doc\n:writer: Ada\nifdef::backend[:by: {writer}]\n:writer: Grace\n{by} Lovelace")]
#[case("= Doc\n:writer: Grace\ninclude::writer.inc[]")]
#[case("= Doc\ninclude::author.adoc[]")]
#[case("include::title.adoc[]\nAda Lovelace")]
#[case("= Doc\ninclude::author.inc[]\nv2.0, 2026-01-02")]
#[case("include::header.inc[]\nv2.0, 2026-01-02")]
fn conditional_entries_follow_the_emitted_header(#[case] header: &str) -> TestResult {
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join("title.adoc"), "= Doc\n")?;
    fs::write(dir.path().join("author.adoc"), "Ada Lovelace\n")?;
    fs::write(
        dir.path().join("writer.inc"),
        ":writer: Ada\n{writer} Lovelace\n",
    )?;
    fs::write(dir.path().join("author.inc"), "Ada Lovelace\n")?;
    fs::write(dir.path().join("header.inc"), "= Doc\nAda Lovelace\n")?;
    let options = Options::builder()
        .with_safe_mode(SafeMode::Safe)
        .with_base_dir(dir.path())
        .with_attribute("backend", "html5")
        .build()?;
    let source = format!(
        "{header}\n:attribute-missing: drop\n:byline: {{author}}\n\nifeval::[\"{{byline}}\" == \"Ada Lovelace\"]\nVisible.\nendif::[]"
    );
    let parsed = assert_streamed_parity_with(&source, &options)?;
    assert!(parsed.preprocessed_source().contains("Visible."));
    Ok(())
}

#[rstest::rstest]
#[case("[comment]\n--\nHidden\n--", false)]
#[case("////\nHidden\n////", true)]
#[case("Body.\n\n////\nHidden\n////", false)]
fn book_author_condition_follows_the_header_boundary(
    #[case] prefix: &str,
    #[case] has_author: bool,
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!(
        "{prefix}\n\n= Part\nIntro\n\n== Chapter\n\nifdef::author[]\nHas author.\nendif::[]"
    );
    let options = Options::builder()
        .with_compatibility_mode(mode)
        .with_attribute("doctype", "book")
        .build()?;
    let parsed = assert_streamed_parity_with(&source, &options)?;
    assert_eq!(
        parsed.preprocessed_source().contains("Has author."),
        has_author && mode == CompatibilityMode::Asciidoctor
    );
    assert_eq!(
        parsed.document().attributes().contains("author"),
        has_author
    );
    Ok(())
}

#[rstest::rstest]
fn conditional_entries_do_not_derive_authors_in_the_body(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = "= Doc\n\nAda Lovelace\n\n:attribute-missing: drop\n:byline: {author}\n\nifeval::[\"{byline}\" == \"\"]\nMissing.\nendif::[]";
    let parsed = assert_streamed_parity(source, mode)?;
    assert_eq!(
        parsed.preprocessed_source().contains("Missing."),
        mode == CompatibilityMode::Asciidoctor
    );
    Ok(())
}

#[rstest::rstest]
#[case::line("// Hidden", None, None)]
#[case::block("////\nHidden\n////", None, None)]
#[case::long_block("//////\nHidden\n//////", None, None)]
#[case::paragraph("[comment]\nHidden", None, Some(4))]
#[case::open("[comment]\n--\nHidden\n--", None, Some(6))]
#[case::paragraph_then_block("[comment]\nHidden\n\n////\nHidden\n////", None, Some(8))]
#[case::fragment("[comment]\nHidden", Some(("fragment", true.into())), None)]
#[case::header_fragment(":fragment:\n\n[comment]\nHidden", None, None)]
#[case::unset_fragment("[comment]\nHidden", Some(("fragment", false.into())), Some(4))]
#[case::doctitle("////\nHidden\n////", Some(("doctitle", "Doc".into())), Some(5))]
#[case::empty_doctitle("////\nHidden\n////", Some(("doctitle", "".into())), None)]
#[case::empty_title("////\nHidden\n////\n\n= {empty}", None, Some(7))]
#[case::empty_title_with_subtitle("////\nHidden\n////\n\n= {empty}: Guide", None, Some(7))]
#[case::header_doctitle(":doctitle: Doc\n\n////\nHidden\n////", None, Some(7))]
#[case::empty_pass(":doctitle: pass:normal[pass:[]]", None, None)]
#[case::empty_macros(":doctitle: pass:m[pass:[]pass:c[]]", None, None)]
#[case::literal_pass(":doctitle: pass:q[pass:[]]", None, Some(3))]
#[case::partial_pass(":doctitle: pass:normal[Guide pass:[]]", None, Some(3))]
#[case::missing_title(":doctitle: {optional-title}", None, Some(3))]
#[case::drop_title(":attribute-missing: drop\n:doctitle: {optional-title}", None, None)]
#[case::drop_title_line(
    ":attribute-missing: drop-line\n:doctitle: {optional-title}",
    None,
    None
)]
#[case::drop_part(":attribute-missing: drop\n:doctitle: Guide{suffix}", None, Some(4))]
#[case::drop_line(":attribute-missing: drop-line\n:doctitle: Guide{suffix}", None, None)]
#[case::protected_title(
    ":attribute-missing: drop-line\n:doctitle: pass:normal[Keep pass:[{missing}] text]",
    None,
    Some(4)
)]
#[case::expanded_title(
    ":attribute-missing: drop-line\n:part: A + \\\nGuide\n:doctitle: {missing}{part}",
    None,
    Some(6)
)]
#[case::titled_fragment(":fragment:\n\n////\nHidden\n////", Some(("doctitle", "Doc".into())), None)]
fn first_section_level_after_comments(
    #[case] prefix: &str,
    #[case] attribute: Option<(&str, AttributeValue<'_>)>,
    #[case] warning_line: Option<u32>,
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("{prefix}\n\n=== Two{STREAMED_TAIL}");
    let options = Options::builder()
        .with_compatibility_mode(mode)
        .with_attributes(attribute)
        .build()?;
    let parsed = assert_streamed_parity_with(&source, &options)?;
    if let Some(line) = warning_line {
        assert_eq!(first_section_warning(&parsed)?.location.start.line, line);
    } else {
        assert_eq!(parsed.warnings(), &[]);
    }
    Ok(())
}

#[rstest::rstest]
fn first_section_warning_points_to_the_included_heading_after_an_anchor(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> TestResult {
    let directory = tempfile::tempdir()?;
    let child = directory.path().join("child.adoc");
    fs::write(&child, "=== Two\n\nText.\n")?;
    let options = Options::builder()
        .with_compatibility_mode(mode)
        .with_safe_mode(SafeMode::Safe)
        .with_base_dir(directory.path())
        .build()?;
    let parsed = assert_streamed_parity_with(
        "[comment]\nHidden\n\n[#id]\ninclude::child.adoc[]\n",
        &options,
    )?;
    let location = first_section_warning(&parsed)?;
    let file = location.file.as_ref().ok_or("missing source file")?;
    assert_eq!(file.canonicalize()?, child.canonicalize()?);
    assert_eq!(location.location.start.line, 1);
    Ok(())
}

fn first_section_warning(parsed: &ParseResult) -> Result<&SourceLocation, Box<dyn Error>> {
    let [warning] = parsed.warnings() else {
        return Err(format!("expected one section warning, got {:?}", parsed.warnings()).into());
    };
    assert!(matches!(
        warning.kind,
        WarningKind::SectionLevelOutOfSequence {
            expected: 1,
            got: 2
        }
    ));
    warning
        .source_location()
        .ok_or_else(|| "missing warning location".into())
}

#[test]
fn out_of_sequence_warnings_survive_preprocessor_offset_shifts() -> TestResult {
    let source = "greet::x[]\n\nifdef::nothing[]\nhidden\nendif::[]\n\n== A\n\n==== B\n";
    for mode in [CompatibilityMode::Draft, CompatibilityMode::Asciidoctor] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        let ordinary = acdc_parser::parse(source, &options)?;
        assert_eq!(out_of_sequence(ordinary.warnings()), 1);
        let calls = Arc::new(AtomicUsize::new(0));
        let extended = greet_registry(&calls)?
            .start_session(source, &options)?
            .finish()?;
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(out_of_sequence(extended.warnings()), 1, "{mode:?}");
    }
    Ok(())
}

fn duplicate_ids(warnings: &[acdc_parser::Warning]) -> Vec<&acdc_parser::Warning> {
    warnings
        .iter()
        .filter(|warning| matches!(warning.kind, WarningKind::DuplicateId { .. }))
        .collect()
}

#[rstest::rstest]
#[case("[discrete]\n== Heading\n\n[#_heading]\nA paragraph.", 1)]
#[case(include_str!("../../fixtures/tests/xref_nested_duplicate_ids.adoc"), 3)]
#[case("[[same]]\nNOTE: Content.", 0)]
#[case("[cols=a,a]\n|===\n2*a|[#same]\nParagraph.\n|===", 0)]
fn duplicate_ids_survive_empty_registries_and_an_unrelated_macro(
    #[case] input: &str,
    #[case] expected: usize,
) -> TestResult {
    let source = format!("{input}\n\ngreet::World[]\n");
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        let ordinary = acdc_parser::parse(&source, &options)?;
        let original = duplicate_ids(ordinary.warnings());
        assert_eq!(original.len(), expected);
        let empty = options
            .clone()
            .into_builder()
            .with_extension_registry(Registry::default())
            .build()?;
        let normalized = acdc_parser::parse(&source, &empty)?;
        assert_eq!(duplicate_ids(normalized.warnings()), original, "{mode:?}");

        let calls = Arc::new(AtomicUsize::new(0));
        let options = options
            .into_builder()
            .with_extension_registry(greet_registry(&calls)?)
            .build()?;
        let edited = acdc_parser::parse(&source, &options)?;
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(duplicate_ids(edited.warnings()), original, "{mode:?}");
    }
    Ok(())
}

#[rstest::rstest]
#[case::different_includes("duplicate_ids_second.adoc")]
#[case::repeated_include("duplicate_ids_first.adoc")]
fn duplicate_ids_in_included_files_keep_both_source_locations(#[case] second: &str) -> TestResult {
    let directory = tempfile::tempdir()?;
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/preprocessor");
    let main = directory.path().join("duplicate_ids_root.adoc");
    let mut input = std::fs::read_to_string(fixtures.join("duplicate_ids_root.adoc"))?
        .replace("duplicate_ids_second.adoc", second);
    input.push_str("\n\ngreet::World[]\n");
    std::fs::write(&main, input)?;
    for file in ["duplicate_ids_first.adoc", "duplicate_ids_second.adoc"] {
        std::fs::copy(fixtures.join(file), directory.path().join(file))?;
    }
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder()
            .with_compatibility_mode(mode)
            .with_safe_mode(acdc_parser::SafeMode::Unsafe)
            .build()?;
        let ordinary = acdc_parser::parse_file(&main, &options)?;
        let original = duplicate_ids(ordinary.warnings());
        assert_eq!(original.len(), 1);
        let empty = options
            .clone()
            .into_builder()
            .with_extension_registry(Registry::default())
            .build()?;
        let normalized = acdc_parser::parse_file(&main, &empty)?;
        assert_eq!(duplicate_ids(normalized.warnings()), original, "{mode:?}");
        let calls = Arc::new(AtomicUsize::new(0));
        let options = options
            .into_builder()
            .with_extension_registry(greet_registry(&calls)?)
            .build()?;
        let edited = acdc_parser::parse_file(&main, &options)?;
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(duplicate_ids(edited.warnings()), original, "{mode:?}");
    }
    Ok(())
}

#[test]
fn caller_leveloffset_applies_in_extension_sessions() -> TestResult {
    for source in [
        "greet::x[]\n\n== Section\n",
        "ifdef::nothing[]\nhidden\nendif::[]\ngreet::x[]\n\n== Section\n",
    ] {
        let options = Options::builder()
            .with_attribute("leveloffset", "1")
            .build()?;
        let mut ordinary = Vec::new();
        section_levels(
            acdc_parser::parse(source, &options)?.document().blocks(),
            &mut ordinary,
        );
        assert_eq!(ordinary, [2]);
        let calls = Arc::new(AtomicUsize::new(0));
        let extended = greet_registry(&calls)?
            .start_session(source, &options)?
            .finish()?;
        let mut levels = Vec::new();
        section_levels(extended.document().blocks(), &mut levels);
        assert_eq!(levels, ordinary, "{source:?}");
    }
    Ok(())
}

#[test]
fn macro_lines_with_trailing_text_or_spaced_targets_stay_ordinary_content() -> TestResult {
    for mode in [CompatibilityMode::Draft, CompatibilityMode::Asciidoctor] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        for source in ["greet::World[] says hello", "greet:: some term[x]"] {
            let calls = Arc::new(AtomicUsize::new(0));
            let extended = greet_registry(&calls)?
                .start_session(source, &options)?
                .finish()?;
            assert_eq!(calls.load(Ordering::SeqCst), 0, "{source:?}");
            let ordinary = acdc_parser::parse(source, &options)?;
            let kinds = |blocks: Vec<BlockRef<'_>>| {
                blocks
                    .into_iter()
                    .map(|block| format!("{:?}", std::mem::discriminant(&block.kind())))
                    .collect::<Vec<_>>()
            };
            assert_eq!(
                kinds(extended.document().blocks().collect()),
                kinds(ordinary.document().blocks().collect()),
                "{source:?}"
            );
            assert_eq!(extended.warnings(), ordinary.warnings(), "{source:?}");
        }
    }
    Ok(())
}

#[test]
fn unquoted_none_arguments_follow_compatibility_mode() -> TestResult {
    for (mode, expected) in [
        (CompatibilityMode::Draft, Some("None".to_owned())),
        (CompatibilityMode::Asciidoctor, None),
    ] {
        let seen = Arc::new(std::sync::Mutex::new(None));
        let mut builder = Registry::builder();
        let record = Arc::clone(&seen);
        builder.register(Extension::block_macro(
            "greet",
            move |call: &MacroInvocation<'_>, _: &mut MacroExecutionContext| {
                *record.lock().map_err(|e| e.to_string())? =
                    Some(call.attributes.get("mode").map(ToString::to_string));
                Ok(BlockBuilder::paragraph("hello").into())
            },
        ))?;
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        let _parsed = builder
            .build()
            .start_session("greet::x[mode=None]", &options)?
            .finish()?;
        assert_eq!(
            seen.lock().map_err(|e| e.to_string())?.clone(),
            Some(expected),
            "{mode:?}"
        );
    }
    Ok(())
}

#[test]
fn streamed_styled_quote_recovers_at_its_parent_section_boundary() -> TestResult {
    let calls = Arc::new(AtomicUsize::new(0));
    let registry = greet_registry(&calls)?;
    for mode in [CompatibilityMode::Draft, CompatibilityMode::Asciidoctor] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        for (intro, ending) in [
            ("\\greet::[]", "____\n\nAfter."),
            ("=== Child\n\n\\greet::[]", "____\n\nAfter."),
            ("\\greet::[]", ""),
        ] {
            let source = format!(
                "= Doc\n\n== A\n\n[quote]\n____\n{intro}\n\nifdef::x[]\nX.\nendif::[]\n\n== B\n\ngreet::discarded[]\n{ending}"
            );
            let ordinary = acdc_parser::parse(&source, &options)?;
            let extended = registry.start_session(&source, &options)?.finish()?;
            assert!(
                ordinary
                    .warnings()
                    .iter()
                    .any(|w| matches!(w.kind, WarningKind::ContentRecovery { .. }))
            );
            assert_eq!(extended.warnings(), ordinary.warnings(), "{mode:?}");
            assert_eq!(
                serde_json::to_value(extended.document())?,
                serde_json::to_value(ordinary.document())?,
                "{mode:?}"
            );
            assert_eq!(extended.document().toc_entries().len(), 1);
            assert_eq!(ordinary.document().toc_entries().len(), 1);
        }
    }
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    Ok(())
}

#[test]
fn streamed_styled_quote_retains_a_deeper_section() -> TestResult {
    let source = "== A\n\n[quote]\n____\n\\greet::[]\n\nifdef::x[]\nX.\nendif::[]\n\n=== Child\n\ntext\n____\n\nAfter.";
    let calls = Arc::new(AtomicUsize::new(0));
    let registry = greet_registry(&calls)?;
    for mode in [CompatibilityMode::Draft, CompatibilityMode::Asciidoctor] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        let ordinary = acdc_parser::parse(source, &options)?;
        let extended = registry.start_session(source, &options)?.finish()?;
        assert_eq!(ordinary.document().toc_entries().len(), 2);
        assert_eq!(extended.document().toc_entries().len(), 2);
        assert_eq!(extended.warnings(), ordinary.warnings(), "{mode:?}");
        assert_eq!(
            serde_json::to_value(extended.document())?,
            serde_json::to_value(ordinary.document())?,
            "{mode:?}"
        );
    }
    Ok(())
}

#[rstest::rstest]
#[case::unordered("* item")]
#[case::description("term:: def")]
fn table_in_streamed_list_attachment(
    #[case] item: &str,
    #[values(
        "|===\n|===",
        "|===",
        "|===\n|Cell",
        "[cols=a]\n|===\n|Cell",
        "[separator=;]\n|===\n;Cell",
        ",===\nCell",
        "|===\n|===="
    )]
    table: &str,
    #[values(CompatibilityMode::Draft, CompatibilityMode::Asciidoctor)] mode: CompatibilityMode,
) -> TestResult {
    let calls = Arc::new(AtomicUsize::new(0));
    let registry = greet_registry(&calls)?;
    let options = Options::builder().with_compatibility_mode(mode).build()?;
    let source =
        format!("{item}\n+\n====\nifdef::x[]\nX.\nendif::[]\ngreet::[]\n{table}\n====\n\nAfter.");
    let ordinary = acdc_parser::parse(&source, &options)?;
    let extended = registry.start_session(&source, &options)?.finish()?;
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    if table.ends_with("\n|===") {
        assert_eq!(ordinary.warnings(), &[]);
    } else {
        assert!(
            matches!(ordinary.warnings(), [warning] if matches!(warning.kind, WarningKind::UnterminatedTable { .. }))
        );
    }
    assert_eq!(extended.warnings(), ordinary.warnings());
    assert_eq!(
        serde_json::to_value(extended.document())?,
        serde_json::to_value(ordinary.document())?
    );
    Ok(())
}

#[rstest::rstest]
#[case::example_admonition("[TIP]\n======\nA tip.\n======")]
#[case::open_admonition("[WARNING]\n--\nbody\n--")]
#[case::attached_open_admonition("* item\n+\n[WARNING]\n--\nbody\n--\n\nAfter.")]
#[case::attached_example_admonition("* First\n* Second\n+\n[NOTE]\n====\nNoted.\n====\n\nAfter.")]
fn streamed_delimited_admonitions_keep_their_body(
    #[case] body: &str,
    #[values(CompatibilityMode::Draft, CompatibilityMode::Asciidoctor)] mode: CompatibilityMode,
) -> TestResult {
    let ordinary = assert_streamed_parity(&format!("{body}{STREAMED_TAIL}"), mode)?;
    assert!(ordinary.warnings().is_empty(), "{:?}", ordinary.warnings());
    Ok(())
}

#[rstest::rstest]
#[case::unordered("[cols=\"1a\"]\n|===\n|* one\n* two\n|===")]
#[case::ordered("[cols=\"1a\"]\n|===\n|. one\n. two\n|Next\n|===")]
#[case::description("[cols=\"1a\"]\n|===\n|term:: definition\n|===")]
#[case::bibliography("[cols=\"1a\"]\n|===\na|[bibliography]\n* [[[ref]]] Padded in a cell.\n|===")]
#[case::inline_boundary("[cols=\"2*1a\"]\n|===\n|* one\n* two |Next\n|===")]
#[case::trailing_blank("[cols=\"1a\"]\n|===\n|* one\n* two\n\n|===")]
#[case::literal_paragraph("[cols=\"1a\"]\n|===\n| literal line\n|===")]
#[case::inside_example("====\n[cols=\"1a\"]\n|===\n|* one\n* two\n|===\n====")]
fn streamed_cell_list_items_drop_the_cell_line_break(
    #[case] body: &str,
    #[values(CompatibilityMode::Draft, CompatibilityMode::Asciidoctor)] mode: CompatibilityMode,
) -> TestResult {
    let _ordinary = assert_streamed_parity(&format!("{body}{STREAMED_TAIL}"), mode)?;
    Ok(())
}

#[rstest::rstest]
#[case::attribute_before_title(":a: 1\n\n= Title\n\nBody.")]
#[case::metadata_before_title(
    ":a: 1\n\n[[top]]\n\n:b: 2\n// comment\n\n[.role]\n\n= Title\n\nPara."
)]
#[case::comment_block_before_title(":a: 1\n\n////\nskip\n\n////\n\n= Title\n\nPara.")]
#[case::untitled_first_block_entry(":x: 0\n\n[quote]\n:x: 1\n____\nQ\n____")]
#[case::untitled_spaced_entries(":x: 0\n\n[[id]]\n\n:x: 1\n.Title\n:y: 2\n\nPara.")]
#[case::titled_first_block_entry("= Title\n:x: 0\n\n[quote]\n:x: 1\n____\nQ\n____")]
#[case::manpage_name_section(
    "= cmd(1)\n:doctype: manpage\n\n== NAME\n\ncmd - does things\n\n== SYNOPSIS\n\nUsage."
)]
#[case::manpage_name_metadata(
    "= cmd(1)\n:doctype: manpage\n\n[[name]]\n// note\n:manname-title: Name\n\n== NAME\n\ncmd - does\nthings\n\n== SYNOPSIS\n\nUsage."
)]
#[case::manpage_setext_name(
    "= cmd(1)\n:doctype: manpage\n\nNAME\n----\n\ncmd - does things\n\nSYNOPSIS\n--------\n\nUsage."
)]
fn streamed_header_matches_ordinary(
    #[case] body: &str,
    #[values(CompatibilityMode::Draft, CompatibilityMode::Asciidoctor)] mode: CompatibilityMode,
) -> TestResult {
    let _ordinary = assert_streamed_parity(&format!("{body}{STREAMED_TAIL}"), mode)?;
    Ok(())
}

/// Asciidoctor reads entries among an untitled document's first block metadata
/// into the header; a title or Draft mode leaves them as body events.
#[rstest::rstest]
#[case::asciidoctor_untitled(CompatibilityMode::Asciidoctor, "", "1", 0)]
#[case::asciidoctor_titled(CompatibilityMode::Asciidoctor, "= Title\n", "0", 1)]
#[case::draft_untitled(CompatibilityMode::Draft, "", "0", 1)]
fn streamed_first_block_entries_follow_the_header_policy(
    #[case] mode: CompatibilityMode,
    #[case] title: &str,
    #[case] header_value: &str,
    #[case] body_events: usize,
) -> TestResult {
    let source = format!("{title}:x: 0\n\n[quote]\n:x: 1\n____\nQ\n____{STREAMED_TAIL}");
    let parsed = assert_streamed_parity(&source, mode)?;
    let document = serde_json::to_value(parsed.document())?;
    assert_eq!(
        document
            .pointer("/attributes/x")
            .and_then(serde_json::Value::as_str),
        Some(header_value)
    );
    let events = parsed
        .document()
        .blocks()
        .filter(|block| matches!(block.kind(), BlockKind::DocumentAttribute(_)))
        .count();
    assert_eq!(events, body_events);
    Ok(())
}

#[test]
fn streamed_manpage_reads_its_name_section() -> TestResult {
    let source = format!(
        "= cmd(1)\n:doctype: manpage\n\n== NAME\n\ncmd - does things\n\n== SYNOPSIS\n\nUsage.{STREAMED_TAIL}"
    );
    for mode in [CompatibilityMode::Draft, CompatibilityMode::Asciidoctor] {
        let parsed = assert_streamed_parity(&source, mode)?;
        let document = serde_json::to_value(parsed.document())?;
        for (name, value) in [
            ("manname", "cmd"),
            ("manpurpose", "does things"),
            ("manname-title", "NAME"),
        ] {
            assert_eq!(
                document
                    .pointer(&format!("/attributes/{name}"))
                    .and_then(serde_json::Value::as_str),
                Some(value),
                "{mode:?} {name}"
            );
        }
    }
    Ok(())
}

#[rstest::rstest]
#[case::cell_multibyte(
    "[cols=\"a\"]\n|===\n| Unicode βx pass:r[-&gt; &lt;-] and pass:r[\\-&gt;].\n|==="
)]
#[case::cell_ascii(
    "[cols=\"a\"]\n|===\n| Unicode x pass:r[-&gt; &lt;-] and pass:r[\\-&gt;].\n|==="
)]
#[case::paragraph_multibyte("Unicode βx pass:r[-&gt; &lt;-] and pass:r[\\-&gt;].")]
#[case::second_paragraph_multibyte("First.\n\nα🚀 Sam'pass:[s]; pass:r[left--]right.")]
fn streamed_replacement_symbols_keep_their_locations(
    #[case] body: &str,
    #[values(CompatibilityMode::Draft, CompatibilityMode::Asciidoctor)] mode: CompatibilityMode,
) -> TestResult {
    let _ordinary = assert_streamed_parity(&format!("{body}{STREAMED_TAIL}"), mode)?;
    Ok(())
}

#[rstest::rstest]
#[case::styled_open("[quote]\n--\nEnd of quote.\n[pass]\n--\n\nAfter.")]
#[case::example("====\nText.\n[pass]\n====")]
#[case::anchor("****\nText.\n[[id]]\n****")]
#[case::cell("[cols=\"1a\"]\n|===\n|Text.\n[pass]\n|===")]
#[case::cell_before_next("[cols=\"2*1a\"]\n|===\n|Text.\n[pass]\n|Next\n|===")]
fn streamed_last_body_line_keeps_attribute_text(
    #[case] body: &str,
    #[values(CompatibilityMode::Draft, CompatibilityMode::Asciidoctor)] mode: CompatibilityMode,
) -> TestResult {
    let _ordinary = assert_streamed_parity(&format!("{body}{STREAMED_TAIL}"), mode)?;
    Ok(())
}

#[rstest::rstest]
#[case::body_entry(
    "= Title\n\n:compat-mode: x\n\ninclude::https://example.invalid/blocked.adoc[]\n"
)]
#[case::cell_entry(
    "= Title\n\n[cols=\"a\"]\n|===\n|:compat-mode: x\n\nCell.\n|===\n\ninclude::https://example.invalid/blocked.adoc[]\n"
)]
fn streamed_reader_warnings_precede_grammar_warnings(#[case] source: &str) -> TestResult {
    let options = Options::builder()
        .with_compatibility_mode(CompatibilityMode::Draft)
        .with_safe_mode(acdc_parser::SafeMode::Unsafe)
        .build()?;
    let ordinary = assert_streamed_parity_with(source, &options)?;
    assert_eq!(ordinary.warnings().len(), 2, "{:?}", ordinary.warnings());
    Ok(())
}

#[rstest::rstest]
#[case::section("== S\n\nBefore.\n\n[[not an anchor]]\nText.", 5)]
#[case::styled_paragraph("== S\n\n[quote[x], Ada]\nQuoted.\n\n[[not an anchor]]\nText.", 6)]
#[case::shorthand("== S\n\nBefore.\n\n[#not an anchor]\nText.", 5)]
fn streamed_block_anchor_warnings_keep_their_location(
    #[case] body: &str,
    #[case] line: u32,
    #[values(CompatibilityMode::Draft, CompatibilityMode::Asciidoctor)] mode: CompatibilityMode,
) -> TestResult {
    let ordinary = assert_streamed_parity(&format!("{body}{STREAMED_TAIL}"), mode)?;
    let [warning] = ordinary.warnings() else {
        return Err(format!("expected one warning: {:?}", ordinary.warnings()).into());
    };
    let location = &warning
        .location
        .as_ref()
        .ok_or("unplaced warning")?
        .location;
    assert_eq!((location.start.line, location.start.column), (line, 3));
    Ok(())
}

#[rstest::rstest]
#[case::inside(
    "include::part.adoc[]",
    "____\n:trialflag:\n\nifdef::trialflag[Inner.]\n____"
)]
#[case::opening(
    "include::part.adoc[]\n\nifdef::trialflag[Inner.]\n____",
    "____\n:trialflag:"
)]
#[case::closing(
    "____\ninclude::part.adoc[]",
    ":trialflag:\n\nifdef::trialflag[Inner.]\n____"
)]
#[case::nested(
    "include::chapter.adoc[]",
    "____\n:trialflag:\n\nifdef::trialflag[Inner.]\n____"
)]
fn buffered_entries_cross_include_boundaries(
    #[case] source: &str,
    #[case] part: &str,
) -> TestResult {
    let directory = tempfile::tempdir()?;
    std::fs::write(
        directory.path().join("chapter.adoc"),
        "Chapter.\n\ninclude::part.adoc[]\n",
    )?;
    std::fs::write(directory.path().join("part.adoc"), part)?;
    let options = Options::builder()
        .with_safe_mode(SafeMode::Safe)
        .with_base_dir(directory.path())
        .build()?;
    let parsed = assert_streamed_parity_with(
        &format!("Before.\n\n{source}\n\nifdef::trialflag[Outer.]"),
        &options,
    )?;
    assert!(!parsed.preprocessed_source().contains("Inner."));
    assert!(parsed.preprocessed_source().ends_with("Outer."));
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case::top_level("")]
#[case::quote("____")]
#[case::open("--")]
#[case::sidebar("****")]
#[case::example("====")]
fn tables_in_compound_blocks_filter_cell_comments(
    #[case] delimiter: &str,
    #[values("", "\n")] blank: &str,
) -> TestResult {
    let source = format!(
        "{delimiter}\n|===\n|First\n{blank}// Hidden\n*Last*\n|===\n{delimiter}{STREAMED_TAIL}"
    );
    let parsed = assert_streamed_parity(&source, CompatibilityMode::Asciidoctor)?;
    let document = serde_json::to_string(&parsed.document())?;
    assert!(!document.contains("Hidden"), "{document}");
    assert!(document.contains("Last"));
    Ok(())
}

#[rstest::rstest]
#[case::before_include("Text\n// tag::x[]\ninclude::part.adoc[]", "----\nlong content\n----")]
#[case::inside_include("Text\ninclude::part.adoc[]\n----\nlong content\n----", "// tag::x[]")]
#[case::after_include("include::part.adoc[]\n----\nlong content\n----", "Text\n// tag::x[]")]
#[case::whole_include("include::part.adoc[]", "Text\n// tag::x[]\n----\nlong content\n----")]
fn comments_interrupt_setext_across_includes(
    #[case] source: &str,
    #[case] included: &str,
) -> TestResult {
    let directory = tempfile::tempdir()?;
    std::fs::write(directory.path().join("part.adoc"), included)?;
    let options = Options::builder()
        .with_safe_mode(SafeMode::Safe)
        .with_base_dir(directory.path())
        .build()?;
    let parsed = assert_streamed_parity_with(source, &options)?;
    assert_eq!(
        parsed.preprocessed_source(),
        "Text\n// tag::x[]\n----\nlong content\n----"
    );
    let mut blocks = parsed.document().blocks().map(BlockRef::kind);
    assert!(matches!(blocks.next(), Some(BlockKind::Paragraph(_))));
    assert!(matches!(
        blocks.next(),
        Some(BlockKind::DelimitedListing(_))
    ));
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[test]
fn indented_list_attachments_keep_list_markers_and_tag_comments() -> TestResult {
    let text = "  code\n// tag::x[]\n  more\n* still literal\n// end::x[]\ntail";
    let source = format!("* Item\n+\n{text}\n\nOutside\n// end::outside[]");
    let parsed = assert_streamed_parity(&source, CompatibilityMode::Asciidoctor)?;
    let mut blocks = parsed.document().blocks().map(BlockRef::kind);
    let Some(BlockKind::UnorderedList(list)) = blocks.next() else {
        return Err("expected list".into());
    };
    assert_eq!(list.items().count(), 1);
    let item = list.items().next().ok_or("missing item")?;
    let Some(BlockKind::Paragraph(body)) = item.blocks().next().map(BlockRef::kind) else {
        return Err("expected attached paragraph".into());
    };
    assert_eq!(body.metadata().style(), Some("literal"));
    assert_eq!(body.source_text(), Some(text));
    assert!(
        matches!(blocks.next(), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Outside"))
    );
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case::ordinary("|First\n// Hidden | extra\nLast")]
#[case::literal("l|First\n// Hidden\nLast")]
#[case::asciidoc("a|----\nFirst\n// Hidden\nLast\n----")]
fn nested_tables_drop_comments_before_cell_selection(#[case] cell: &str) -> TestResult {
    let source = format!("====\n|===\n{cell}\n|===\n====");
    let parsed = assert_streamed_parity(&source, CompatibilityMode::Asciidoctor)?;
    assert_eq!(
        parsed.preprocessed_source(),
        source
            .replace("// Hidden | extra\n", "")
            .replace("// Hidden\n", "")
    );
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case::unlocked(false, "Later.")]
#[case::locked(true, "Original.")]
fn include_targets_follow_accepted_body_entries(
    #[case] locked: bool,
    #[case] after: &str,
) -> TestResult {
    let dir = tempfile::tempdir()?;
    std::fs::write(dir.path().join("original.adoc"), "Original.")?;
    std::fs::write(dir.path().join("later.adoc"), "Later.")?;
    let builder = Options::builder()
        .with_safe_mode(SafeMode::Safe)
        .with_base_dir(dir.path());
    let options = if locked {
        builder.with_attribute("target", "original").build()?
    } else {
        builder
            .with_default_attribute("target", "original")
            .build()?
    };
    let source =
        "____\n:target: later\n\ninclude::{target}.adoc[]\n____\n\ninclude::{target}.adoc[]";
    let parsed = assert_streamed_parity_with(source, &options)?;
    assert_eq!(parsed.warnings(), []);
    assert_eq!(
        parsed.preprocessed_source(),
        format!("____\n:target: later\n\nOriginal.\n____\n\n{after}")
    );
    Ok(())
}

#[rstest::rstest]
#[case("ifndef::missing[:flag: set]")]
#[case(":flag: set")]
#[case(":flag: set + \\\nnext")]
#[case(":flag: set \\\nnext")]
fn conditional_entries_require_a_paragraph_boundary(
    #[case] entry: &str,
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> TestResult {
    for (separator, accepted) in [("\n", false), ("\n\n", true)] {
        let source = format!("Ordinary.{separator}{entry}\nifdef::flag[Branch.]\n\n{{flag}}");
        let parsed = assert_streamed_parity(&source, mode)?;
        assert_eq!(
            parsed.preprocessed_source().contains("Branch."),
            accepted && mode == CompatibilityMode::Asciidoctor,
            "{source}"
        );
        assert!(parsed.preprocessed_source().contains(":flag: set"));
    }
    Ok(())
}

#[rstest::rstest]
fn conditional_end_does_not_separate_an_unset_from_its_paragraph(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = ":flag:\n\nifdef::flag[]\nOrdinary.\nendif::[]\nifndef::missing[:flag!:]\nifdef::flag[Still set.]";
    let parsed = assert_streamed_parity(source, mode)?;
    if mode == CompatibilityMode::Draft {
        assert_eq!(parsed.preprocessed_source(), ":flag:\n\n:flag!:");
    } else {
        assert!(
            parsed
                .preprocessed_source()
                .contains("Ordinary.\n:flag!:\nStill set.")
        );
    }
    Ok(())
}

#[rstest::rstest]
#[case("Ada Lovelace\n", "Ada")]
#[case("Ada Lovelace\nv1.0, 2026-01-01\n", "Ada")]
#[case("", "{firstname}")]
fn conditional_entries_refresh_author_fields_after_the_header(
    #[case] byline: &str,
    #[case] early: &str,
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!(
        "= Doc\n{byline}:author: Grace Hopper\n:early: {{firstname}}\n:lastname: Custom\n\nifeval::[\"{{firstname}} {{lastname}}\" == \"Grace Custom\"]\nVisible.\nendif::[]"
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let attrs = parsed.document().attributes();
    assert_eq!(attrs.get("early").and_then(|v| v.text()), Some(early));
    assert_eq!(attrs.get("firstname").and_then(|v| v.text()), Some("Grace"));
    assert_eq!(
        parsed.preprocessed_source().contains("Visible."),
        mode == CompatibilityMode::Asciidoctor
    );
    Ok(())
}

#[rstest::rstest]
#[case("= Guide\n", "== Chapter\n\nBody.", "")]
#[case("", "= Guide", "Ada Lovelace\n")]
fn leveloffset_blank_lines_end_the_header(
    #[case] prefix: &str,
    #[case] chapter: &str,
    #[case] suffix: &str,
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> TestResult {
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join("chapter.adoc"), chapter)?;
    let options = Options::builder()
        .with_safe_mode(SafeMode::Safe)
        .with_compatibility_mode(mode)
        .with_base_dir(dir.path())
        .build()?;
    let source = format!(
        "{prefix}include::chapter.adoc[leveloffset=+1]\n{suffix}\nifdef::author[Has author.]\n\nEnd."
    );
    let parsed = assert_streamed_parity_with(&source, &options)?;
    assert_eq!(
        parsed.document().attributes().contains("author"),
        mode == CompatibilityMode::Draft
    );
    assert!(!parsed.preprocessed_source().contains("Has author."));
    Ok(())
}

#[rstest::rstest]
#[case("<<<", true)]
#[case("<<<<", true)]
#[case("'''", true)]
#[case("---", true)]
#[case("* * *", true)]
#[case("==\tPart", true)]
#[case("======= Deep", false)]
#[case("|===\n| A\n|===", true)]
#[case("////\n////", true)]
#[case("image::dot.png[]", true)]
#[case("image::[]", false)]
#[case("image:: dot.png[]", false)]
#[case("image::a b.png[]", true)]
#[case("image::https://example.org/a.png?x=1[]", true)]
#[case("image::data:image/png;base64,++ab++cd[dot]", true)]
#[case("audio:: song.ogg[]", false)]
#[case("audio::song.ogg[]", true)]
#[case("video::[]", false)]
#[case("toc::[]", true)]
#[case("toc::target[]", false)]
#[case("+", false)]
#[case("* Item\n+", true)]
#[case("* Item\n+\nText\n+", true)]
#[case("* Item\n+\n----\nCode\n----\n+", true)]
#[case("* Item\n+\nimage::a.png[]\n+", true)]
#[case("* Item\n** Nested\n\n+", true)]
#[case("* Item\n\nOrdinary\n+", false)]
#[case(". Item\n+", true)]
#[case("Term:: Item\n+", true)]
#[case("Text\n<<<", false)]
#[case("Text\n== Part", false)]
#[case("Text\n[[anchor]]", true)]
#[case("Text\n[.role]", true)]
#[case("Text\n[role=notice]", true)]
#[case("Text\n[[anchor,Reference]]\n[.role]", true)]
#[case("Text\n[.role]\n// comment", true)]
#[case("Text\n[[incomplete", false)]
#[case("Text\n[.role] more", false)]
#[case("* Item\n[[anchor]]", false)]
#[case(". Item\n[.role]", false)]
#[case("* Item\n[]", true)]
#[case("* Item\n+\nText\n[[anchor]]", true)]
#[case("* Item\n+\n== Heading\n[[anchor]]", true)]
#[case(". Item\n+\nText\n[.role]", true)]
#[case("Term:: Item\n+\nText\n[.role]", true)]
#[case("* Item\n+\nText\nWrapped text", false)]
#[case("Term:: Description\n[[anchor]]", true)]
#[case("Term;; Description\n[.role]", true)]
#[case("Term:: Description\n[source]", true)]
#[case("Term:: Description\nWrapped text", false)]
#[case("* Item\n\n* X\n---", false)]
#[case(". Item\n\n. X\n---", false)]
#[case("* Item\n+\n== Attached text", false)]
#[case("* Item\n+\n+", false)]
#[case("Text\nFoo\n---", false)]
#[case("* Item\n+\nFoo\n---", false)]
#[case("Text\n\nFoo\n===", false)]
#[case("---- text", false)]
fn generated_entries_follow_block_boundaries(
    #[case] before: &str,
    #[case] accepted: bool,
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> TestResult {
    for entry in ["ifndef::gone[:flag: Green]", ":flag: Green \\\nlight"] {
        let source = format!("= T\n\n{before}\n{entry}\n\nifdef::flag[HitFlag]\n\n{{flag}}");
        let parsed = assert_streamed_parity(&source, mode)?;
        let assigned = parsed.document().descendants().any(|node| {
            matches!(node, StructuralRef::Block(block)
                if matches!(block.kind(), BlockKind::DocumentAttribute(attr) if attr.name() == "flag"))
        });
        assert_eq!(assigned, accepted, "{source}");
        assert_eq!(
            parsed.preprocessed_source().contains("HitFlag"),
            assigned && mode == CompatibilityMode::Asciidoctor,
            "{source}"
        );
    }
    Ok(())
}

#[rstest::rstest]
#[case("* Item")]
#[case(". Item")]
#[case("Term:: Description")]
fn indented_text_after_a_list_cannot_start_a_setext_section(#[case] item: &str) -> TestResult {
    for underline in ["-----", "~~~~~", "^^^", "+++"] {
        let source = format!(
            "= T\n\n{item}\n\n Foo\n{underline}\nifndef::gone[:flag: Green]\n\nifdef::flag[HitFlag]\n\nEndValue {{flag}}."
        );
        let parsed = assert_streamed_parity(&source, CompatibilityMode::Asciidoctor)?;
        assert_eq!(parsed.document().toc_entries().count(), 0, "{source}");
        assert!(
            !parsed.preprocessed_source().contains("HitFlag"),
            "{source}"
        );
    }
    Ok(())
}

#[rstest::rstest]
#[case("* Item\n+\n[source]")]
#[case("* Item\n+\nText\n[source]")]
#[case(". Item\n+\n[listing]")]
#[case(". Item\n+\nText\n[[anchor]]\n[literal]")]
#[case("Term:: Description\n+\n[[id]]\n[literal]")]
fn generated_entries_in_attached_verbatim_blocks_follow_the_mode(
    #[case] before: &str,
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> TestResult {
    for entry in ["ifndef::gone[:flag: Green]", ":flag: Green \\\nlight"] {
        let source =
            format!("= T\n\n{before}\n{entry}\n\nifdef::flag[HitFlag]\n\nEndValue {{flag}}.");
        let parsed = assert_streamed_parity(&source, mode)?;
        assert!(!parsed.preprocessed_source().contains("HitFlag"));
    }
    Ok(())
}

#[rstest::rstest]
fn metadata_in_a_styled_paragraph_follows_the_mode(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = "= T\n\n[source]\nText\n[[anchor]]\n:flag: Green \\\nlight\n\nifdef::flag[HitFlag]\n\n{flag}";
    let parsed = assert_streamed_parity(source, mode)?;
    assert!(!parsed.preprocessed_source().contains("HitFlag"));
    Ok(())
}

#[rstest::rstest]
#[case("////\n////")]
#[case("----\nCode\n----")]
#[case("image::dot.png[]")]
#[case("<<<")]
#[case("[.role]")]
#[case("Text\n[[anchor]]")]
#[case("* Item\n+\nText\n[[anchor]]")]
#[case(":name: Name")]
#[case("* Item\n")]
fn setext_at_block_boundaries_precedes_generated_entries(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[case] before: &str,
) -> TestResult {
    for entry in ["ifndef::gone[:flag: Green]", ":flag: Green \\\nlight"] {
        let source =
            format!("= T\n\n{before}\nÉté\n---\n{entry}\n\nifdef::flag[HitFlag]\n\n{{flag}}");
        let parsed = assert_streamed_parity(&source, mode)?;
        let mut levels = Vec::new();
        section_levels(parsed.document().blocks(), &mut levels);
        let heading = mode == CompatibilityMode::Asciidoctor;
        assert_eq!(
            levels.as_slice(),
            if heading { &[1][..] } else { &[] },
            "{source}"
        );
        assert_eq!(
            parsed.preprocessed_source().contains("HitFlag"),
            heading,
            "{source}"
        );
    }
    Ok(())
}

#[rstest::rstest]
#[case("  Foo", "---", false)]
#[case("  Foo", "----", true)]
#[case("[.role]\nFoo::", "-----", true)]
#[case("[[anchor]]\nFoo:: x", "-------", true)]
#[case("Foo", "--+", false)]
#[case("Foo", "~-^", false)]
fn setext_underline_must_match_the_title_after_a_block(
    #[case] title: &str,
    #[case] underline: &str,
    #[case] accepted: bool,
) -> TestResult {
    let source = format!(
        "= Doc\n\n////\n////\n{title}\n{underline}\nifndef::gone[:flag: Green]\n\nifdef::flag[HitFlag]\n\n{{flag}}"
    );
    let parsed = assert_streamed_parity(&source, CompatibilityMode::Asciidoctor)?;
    assert_eq!(
        parsed.document().toc_entries().count(),
        usize::from(accepted)
    );
    assert_eq!(parsed.preprocessed_source().contains("HitFlag"), accepted);
    Ok(())
}

#[test]
fn nested_setext_level_jump_keeps_the_heading_and_warns() -> TestResult {
    let source = "= Doc\n\n== Parent\n////\n////\nCafé\n++++\n:flag: Green \\\nlight\n\nifdef::flag[HitFlag]";
    let parsed = assert_streamed_parity(source, CompatibilityMode::Asciidoctor)?;
    let mut levels = Vec::new();
    section_levels(parsed.document().blocks(), &mut levels);
    assert_eq!(levels, [1, 4]);
    assert!(parsed.preprocessed_source().contains("HitFlag"));
    let [warning] = parsed.warnings() else {
        return Err(format!("expected one section warning, got {:?}", parsed.warnings()).into());
    };
    assert!(matches!(
        warning.kind,
        WarningKind::SectionLevelOutOfSequence {
            expected: 2,
            got: 4
        }
    ));
    assert_eq!(
        warning
            .source_location()
            .map(|source| source.location.start.line),
        Some(6)
    );
    Ok(())
}

#[rstest::rstest]
fn generated_entry_after_invalid_anchor(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = "= T\n\n[[ ]]\nifndef::gone[:flag: Green]\n\nifdef::flag[HitFlag]\n\n{flag}";
    let parsed = assert_streamed_parity(source, mode)?;
    assert!(!parsed.preprocessed_source().contains("HitFlag"));
    Ok(())
}

#[rstest::rstest]
#[case("=\tT", CompatibilityMode::Asciidoctor)]
#[case("=\tT", CompatibilityMode::Draft)]
#[case("Doc\n===", CompatibilityMode::Asciidoctor)]
#[case("Guide\n=====", CompatibilityMode::Asciidoctor)]
fn generated_header_entries_follow_the_title(
    #[case] title: &str,
    #[case] mode: CompatibilityMode,
) -> TestResult {
    let source = format!(
        ":writer: Ada\n{title}\nifndef::gone[:writer: Grace]\n{{writer}} Lovelace\nifndef::gone[:revnumber: 2]\nv1.2, 2026-01-02\n\nifeval::[\"{{author}} {{revnumber}}\" == \"Grace Lovelace 2\"]\nRight.\nendif::[]"
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let attrs = parsed.document().attributes();
    assert_eq!(attrs.get("writer").and_then(|v| v.text()), Some("Grace"));
    let implicit = mode == CompatibilityMode::Asciidoctor;
    assert_eq!(
        attrs.get("author").and_then(|v| v.text()),
        implicit.then_some("Grace Lovelace")
    );
    assert_eq!(
        attrs.get("revnumber").and_then(|v| v.text()),
        implicit.then_some("2")
    );
    assert_eq!(parsed.preprocessed_source().contains("Right."), implicit);
    Ok(())
}

#[rstest::rstest]
#[case("ifndef::gone[:flag: Green {wrap}]\nlight")]
#[case("include::first.inc[]\nlight")]
#[case("include::first.adoc[]\nlight")]
#[case("include::outer.adoc[]\nlight")]
#[case(":flag: Green {wrap}\ninclude::last.adoc[]")]
#[case("include::first.adoc[]\ninclude::last.inc[]")]
#[case("include::first.inc[]\nifdef::gone[ignore]\nlight")]
#[case("include::first.adoc[]\nifndef::gone[light]")]
fn attribute_continuations_follow_emitted_lines(
    #[case] entry: &str,
    #[values(false, true)] hard: bool,
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> TestResult {
    let dir = tempfile::tempdir()?;
    let wrap = if hard { "+ \\" } else { "\\" };
    for ext in ["inc", "adoc"] {
        fs::write(
            dir.path().join(format!("first.{ext}")),
            format!(":flag: Green {wrap}\n"),
        )?;
        fs::write(dir.path().join(format!("last.{ext}")), "light\n")?;
    }
    fs::write(dir.path().join("outer.adoc"), "include::first.inc[]\n")?;
    let options = Options::builder()
        .with_compatibility_mode(mode)
        .with_safe_mode(SafeMode::Safe)
        .with_base_dir(dir.path())
        .build()?;
    let entry = entry.replace("{wrap}", wrap);
    let source = format!("= T\n{entry}\n\nifdef::author[Wrong.]\nifdef::flag[Right.]\n\n{{flag}}");
    let parsed = assert_streamed_parity_with(&source, &options)?;
    let expected = if hard {
        "Green + \\\nlight"
    } else {
        "Green light"
    };
    let attrs = parsed.document().attributes();
    assert_eq!(attrs.get("flag").and_then(|v| v.text()), Some(expected));
    assert!(!attrs.contains("author"));
    assert!(!parsed.preprocessed_source().contains("Wrong."));
    assert_eq!(
        parsed.preprocessed_source().contains("Right."),
        mode == CompatibilityMode::Asciidoctor
    );
    Ok(())
}

#[rstest::rstest]
#[case("====", true)]
#[case("____", true)]
#[case("****", true)]
#[case("--", true)]
#[case("----", false)]
#[case("....", false)]
#[case("++++", false)]
fn plain_includes_in_delimited_blocks_update_the_reader_after_the_fence(
    #[case] fence: &str,
    #[case] accepts: bool,
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> TestResult {
    let dir = tempfile::tempdir()?;
    let options = Options::builder()
        .with_compatibility_mode(mode)
        .with_safe_mode(SafeMode::Safe)
        .with_base_dir(dir.path())
        .build()?;
    fs::write(dir.path().join("outer.adoc"), "include::child.inc[]\n")?;
    for (header, entry, selected) in [
        ("", ":flag: Green", accepts),
        ("", ":flag: Green \\\nlight", accepts),
        (":flag: Old\n", ":flag!:", !accepts),
    ] {
        fs::write(dir.path().join("child.inc"), entry)?;
        fs::write(
            dir.path().join("whole.inc"),
            format!("{fence}\n{entry}\n{fence}"),
        )?;
        for body in [
            format!("{fence}\ninclude::child.inc[]\n{fence}"),
            format!("{fence}\ninclude::outer.adoc[]\n{fence}"),
            "include::whole.inc[]".to_owned(),
        ] {
            let source = format!("= T\n{header}\n{body}\n\nifdef::flag[HitFlag]\n\n{{flag}}");
            let parsed = assert_streamed_parity_with(&source, &options)?;
            assert_eq!(
                parsed.preprocessed_source().contains("HitFlag"),
                selected && mode == CompatibilityMode::Asciidoctor,
                "{source}"
            );
        }
    }
    Ok(())
}

#[rstest::rstest]
fn completed_entry_selects_the_include(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> TestResult {
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join("Green light.adoc"), "Complete\n")?;
    let options = Options::builder()
        .with_compatibility_mode(mode)
        .with_safe_mode(SafeMode::Safe)
        .with_base_dir(dir.path())
        .build()?;
    let source = "ifndef::gone[:flag: Green \\]\nlight\n\ninclude::{flag}.adoc[]";
    let parsed = assert_streamed_parity_with(source, &options)?;
    assert_eq!(
        parsed.preprocessed_source().contains("Complete"),
        mode == CompatibilityMode::Asciidoctor
    );
    Ok(())
}

#[rstest::rstest]
fn unread_include_completes_a_pending_entry(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = "= T\nifndef::gone[:flag: Green \\]\ninclude::unknown.adoc[]\n:another: hi\n\nifdef::another[Right.]";
    let options = Options::builder()
        .with_compatibility_mode(mode)
        .with_safe_mode(SafeMode::Safe)
        .with_attribute("max-include-depth", "0")
        .build()?;
    let parsed = assert_streamed_parity_with(source, &options)?;
    assert_eq!(
        parsed
            .document()
            .attributes()
            .get("flag")
            .and_then(|v| v.text()),
        Some("Green include::unknown.adoc[]")
    );
    assert_eq!(
        parsed.preprocessed_source().contains("Right."),
        mode == CompatibilityMode::Asciidoctor
    );
    Ok(())
}

#[rstest::rstest]
fn atx_section_before_an_example_is_not_a_setext_document_title(
    #[values("== T", "## T")] title: &str,
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("{title}\n====\nAda Lovelace\n====\n\nifdef::author[Wrong.]\n\nText.");
    let parsed = assert_streamed_parity(&source, mode)?;
    assert!(!parsed.preprocessed_source().contains("Wrong."));
    assert!(!parsed.document().attributes().contains("author"));
    assert!(matches!(
        parsed.document().blocks().next().map(BlockRef::kind),
        Some(BlockKind::Section(_))
    ));
    assert!(parsed.warnings().is_empty(), "{:?}", parsed.warnings());
    Ok(())
}
