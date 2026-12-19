use std::path::{Path, PathBuf};

use acdc_converters_core::{
    Converter as _, Diagnostics, Options as ConverterOptions, WarningSource,
    xref::ReferenceResolution,
};
use acdc_converters_dev::output::remove_lines_trailing_whitespace;
use acdc_converters_manpage::Converter;
use acdc_parser::{CompatibilityMode, Options as ParserOptions, parse, parse_file};

mod support;

type Error = Box<dyn std::error::Error>;

#[test]
fn resolved_text_and_substitution_profiles_work_in_every_build() -> Result<(), Error> {
    let source = include_str!("fixtures/source/subs_resolved_text.adoc");
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let parsed = parse(
            source,
            &ParserOptions::builder()
                .with_compatibility_mode(mode)
                .build()?,
        )?;
        let converter = Converter::new(
            ConverterOptions::builder().embedded(true).build(),
            ParserOptions::builder().with_compatibility_mode(mode),
        )?;
        let mut output = Vec::new();
        let mut warnings = Vec::new();
        let warning_source = WarningSource::new("manpage");
        converter.write_to(
            parsed.document(),
            &mut output,
            None,
            None,
            &mut Diagnostics::new(&warning_source, &mut warnings),
        )?;
        let output = String::from_utf8(output)?;
        for expected in [
            r"R02 X \e*word* (C) \-> *literal*.",
            r"R03 X \e*word* (C) \-> *literal*.",
            r"R04 tail \(co \(-> \(em",
            r"R05 X \e*word* (C) \->",
            r"R07 Body (C) *literal*.",
            r"Title \(co",
            r"R08 Normal \(co \(-> \(em end.",
            r"R09 \e*literal* \e\(aqword\e\(aq \(co \(->",
        ] {
            assert!(output.contains(expected), "missing {expected}: {output}");
        }
        assert!(!output.contains('\u{e000}'), "{output}");
        assert!(warnings.is_empty(), "{warnings:?}");
    }
    Ok(())
}

#[rstest::rstest]
fn styled_titles_keep_substitutions_separate_from_the_body(
    #[values("quote", "verse")] style: &str,
    #[values(true, false)] embedded: bool,
) -> Result<(), Error> {
    let source = format!(
        "= title-subs(1)\n:doctype: manpage\n:revdate: 2026-10-04\n\n== Name\n\ntitle-subs - title substitutions\n\n== Synopsis\n\n.Title (C) *Bold* footnote:named[Title note.]\n[{style},subs=\"none\"]\nBody (C) *Bold* footnote:[Inactive note.].\n\nAfter (C).\n"
    );
    let parsed = parse(&source, &ParserOptions::default())?;
    assert_eq!(parsed.document().footnotes().count(), 1);
    let converter = Converter::new(
        ConverterOptions::builder().embedded(embedded).build(),
        ParserOptions::builder(),
    )?;
    let mut output = Vec::new();
    let mut warnings = Vec::new();
    let warning_source = WarningSource::new("manpage");
    let mut diagnostics = Diagnostics::new(&warning_source, &mut warnings);
    converter.write_to(parsed.document(), &mut output, None, None, &mut diagnostics)?;
    let output = String::from_utf8(output)?;
    assert!(output.contains("Title \\(co"), "{style}: {output}");
    assert!(output.contains("\\fBBold\\fB"), "{style}: {output}");
    assert!(
        output.contains("Body (C) *Bold* footnote:[Inactive note.]."),
        "{style}: {output}"
    );
    assert!(output.contains("After \\(co\\&."), "{style}: {output}");
    assert_eq!(
        output.matches("Title note.").count(),
        usize::from(!embedded),
        "{style}: {output}"
    );
    Ok(())
}

#[test]
fn code_typography_omits_generated_trailing_space() -> Result<(), Error> {
    for (subs, input, expected) in [
        ("+replacements", "Tail --", "Tail \\(em"),
        ("+replacements", "Tail  --", "Tail  \\(em"),
        ("+replacements", "Tail \\--", "Tail \\-\\-"),
        ("-replacements", "Tail --", "Tail \\-\\-"),
    ] {
        let source = format!(
            "= spaces(1)\n:doctype: manpage\n:revdate: 2026-10-03\n\n== Name\n\nspaces - whitespace in code\n\n== Description\n\n[subs=\"{subs}\"]\n----\n{input}\n----\n"
        );
        let parsed = parse(&source, &ParserOptions::default())?;
        let converter = Converter::new(
            ConverterOptions::builder().embedded(true).build(),
            ParserOptions::builder(),
        )?;
        let mut output = Vec::new();
        let mut warnings = Vec::new();
        let warning_source = WarningSource::new("manpage");
        let mut diagnostics = Diagnostics::new(&warning_source, &mut warnings);
        converter.write_to(parsed.document(), &mut output, None, None, &mut diagnostics)?;
        let output = String::from_utf8(output)?;
        assert_eq!(
            output.lines().find(|line| line.starts_with("Tail ")),
            Some(expected),
            "{source}"
        );
    }
    Ok(())
}

#[test]
fn verbatim_links_keep_roff_commands_outside_arguments() -> Result<(), Error> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/source/subs_verbatim_links_nested.adoc");
    let parsed = parse_file(&path, &ParserOptions::default())?;
    let converter = Converter::new(
        ConverterOptions::builder().embedded(true).build(),
        ParserOptions::builder().with_attributes(
            acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
        ),
    )?;
    let mut output = Vec::new();
    let mut warnings = Vec::new();
    let source = WarningSource::new("manpage");
    let mut diagnostics = Diagnostics::new(&source, &mut warnings);
    converter.write_to(
        parsed.document(),
        &mut output,
        Some(&path),
        None,
        &mut diagnostics,
    )?;
    let output = String::from_utf8(output)?;
    let commands = output
        .lines()
        .filter(|line| line.starts_with(".URL ") || line.starts_with(".MTO "))
        .collect::<Vec<_>>();
    for target in [
        "https://outer.example",
        "https://image.example",
        "first\\(atexample.org",
        "second\\(atexample.org",
    ] {
        assert!(
            commands.iter().any(|command| command.contains(target)),
            "missing nested code target {target}: {output}"
        );
    }
    for command in commands {
        assert_eq!(
            command.matches('"').count(),
            6,
            "invalid roff arguments: {command}"
        );
    }
    Ok(())
}

#[test]
fn nested_links_keep_roff_commands_outside_arguments() -> Result<(), Error> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/source/embedded/nested_links.adoc");
    let parsed = parse_file(&path, &ParserOptions::default())?;
    let converter = Converter::new(
        ConverterOptions::builder().embedded(true).build(),
        ParserOptions::builder(),
    )?;
    let mut output = Vec::new();
    let mut warnings = Vec::new();
    let source = WarningSource::new("manpage");
    let mut diagnostics = Diagnostics::new(&source, &mut warnings);
    converter.write_to(
        parsed.document(),
        &mut output,
        Some(&path),
        None,
        &mut diagnostics,
    )?;
    let output = String::from_utf8(output)?;
    let mut commands = 0;
    for line in output
        .lines()
        .filter(|line| line.starts_with(".URL ") || line.starts_with(".MTO "))
    {
        assert_eq!(
            line.matches('"').count(),
            6,
            "invalid roff arguments: {line}"
        );
        assert!(
            !line.contains("\\n.URL") && !line.contains("\\n.MTO"),
            "nested command: {line}"
        );
        commands += 1;
    }
    assert!(commands > 30, "missing links: {output}");
    Ok(())
}

#[test]
fn index_terms_repeated_by_a_reference_keep_their_catalog_label() -> Result<(), Error> {
    let input = "= tool(1)\n:doctype: manpage\n\n== Name\n\ntool - does things\n\n\
                 == Synopsis\n\n*tool*\n\n[#widgets]\n== The ((Widget)) part\n\n\
                 See <<widgets>>.\n\n[index]\n== Index\n";
    let parsed = parse(input, &ParserOptions::default())?;
    let doc = parsed.document();
    let converter = Converter::new(
        ConverterOptions::builder().embedded(true).build(),
        ParserOptions::builder()
            .with_attributes(acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs()),
    )?;
    let mut output = Vec::new();
    let mut warnings = Vec::new();
    let source = WarningSource::new("manpage");
    converter.write_to(
        doc,
        &mut output,
        None,
        None,
        &mut Diagnostics::new(&source, &mut warnings),
    )?;
    let output = String::from_utf8(output)?;

    // The reference reads as the upper-case `.SH` heading it points to.
    assert!(output.contains("See THE WIDGET PART"), "{output}");
    let (_, catalog) = output
        .split_once(".SH \"INDEX\"")
        .ok_or("missing index section")?;
    assert_eq!(
        catalog, "\n.SS \"W\"\n.RS 4\nWidget\n.br\n.RE\n",
        "{output}"
    );
    assert!(warnings.is_empty(), "{warnings:?}");
    Ok(())
}

#[test]
fn sections_in_asciidoc_table_cells_do_not_count_for_section_order() -> Result<(), Error> {
    let input = "= tool(1)\n:doctype: manpage\n\n[cols=\"1a\"]\n|===\n|\n== Inner\n\nCell.\n|===\n\n\
                 == Name\n\ntool - does things\n\n== Synopsis\n\n*tool*\n";
    let parsed = parse(input, &ParserOptions::default())?;
    let doc = parsed.document();
    let converter = Converter::new(
        ConverterOptions::default(),
        ParserOptions::builder()
            .with_attributes(acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs()),
    )?;
    let mut output = Vec::new();
    let mut warnings = Vec::new();
    let source = WarningSource::new("manpage");
    converter.write_to(
        doc,
        &mut output,
        None,
        None,
        &mut Diagnostics::new(&source, &mut warnings),
    )?;
    let output = String::from_utf8(output)?;

    assert!(output.contains(".SH \"INNER\""), "{output}");
    assert!(warnings.is_empty(), "{warnings:?}");
    Ok(())
}

fn temp_output_path(name: &str, extension: &str) -> PathBuf {
    std::env::temp_dir().join(format!("acdc-{name}-{}.{extension}", std::process::id()))
}

fn run_manpage_fixture(
    path: &Path,
    expected_dir: &Path,
    embedded: bool,
    mode: CompatibilityMode,
) -> Result<(), Error> {
    let file_name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or("Invalid fixture file name")?;

    let expected_path = expected_dir.join(file_name).with_extension("man");

    let rendered = support::render(path, embedded, mode)?;

    // Read expected output
    let expected = std::fs::read_to_string(&expected_path)?;

    // Compare (with normalization)
    let actual = String::from_utf8(rendered.output)?;
    let expected_normalized = remove_lines_trailing_whitespace(&expected);
    let actual_normalized = remove_lines_trailing_whitespace(&actual);

    pretty_assertions::assert_eq!(
        expected_normalized,
        actual_normalized,
        "Manpage output mismatch for fixture: {file_name}",
    );

    Ok(())
}

/// Parses the input `.adoc` file, converts to manpage output, and compares with expected output.
#[rstest::rstest]
#[tracing_test::traced_test]
fn test_with_fixtures(#[files("tests/fixtures/source/*.adoc")] path: PathBuf) -> Result<(), Error> {
    run_manpage_fixture(
        &path,
        Path::new("tests/fixtures/expected"),
        false,
        CompatibilityMode::Asciidoctor,
    )
}

#[rstest::rstest]
#[tracing_test::traced_test]
fn draft_manpage_fixtures(
    #[files("tests/fixtures/source/draft/*.adoc")] path: PathBuf,
) -> Result<(), Error> {
    run_manpage_fixture(
        &path,
        Path::new("tests/fixtures/expected/draft"),
        false,
        CompatibilityMode::Draft,
    )
}

/// Parses the input `.adoc` file, converts to embedded manpage output, and compares with expected.
#[rstest::rstest]
#[tracing_test::traced_test]
fn test_embedded_with_fixtures(
    #[files("tests/fixtures/source/embedded/*.adoc")] path: PathBuf,
) -> Result<(), Error> {
    run_manpage_fixture(
        &path,
        Path::new("tests/fixtures/expected/embedded"),
        true,
        CompatibilityMode::Asciidoctor,
    )
}

#[test]
fn section_order_warning_is_returned_in_conversion_result() -> Result<(), Error> {
    let parser_options = ParserOptions::default();
    let parsed = parse(
        "= cmd(1)\n:doctype: manpage\n\n== OVERVIEW\n\ntext\n",
        &parser_options,
    )?;
    let doc = parsed.document();
    let converter = Converter::new(
        ConverterOptions::default(),
        ParserOptions::builder()
            .with_attributes(acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs()),
    )?;
    let output_path = temp_output_path("manpage-warning", "1");

    let result = converter.convert_to_file(doc, None, &output_path)?;
    let _ = std::fs::remove_file(&output_path);

    assert!(result.warnings().iter().any(|warning| {
        warning.source.converter == "manpage"
            && warning
                .message
                .contains("name section should be first, got `OVERVIEW`")
    }));
    Ok(())
}

#[test]
fn custom_name_section_title_is_not_out_of_order() -> Result<(), Error> {
    let source_path = Path::new("tests/fixtures/source/manpage_name_front_matter.adoc");
    let parser_options = ParserOptions::default();
    let parsed = parse_file(source_path, &parser_options)?;
    let doc = parsed.document();
    let converter = Converter::new(
        ConverterOptions::default(),
        ParserOptions::builder()
            .with_attributes(acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs()),
    )?;
    let output_path = temp_output_path("manpage-custom-name-section", "1");

    let result = converter.convert_to_file(doc, Some(source_path), &output_path)?;
    let _ = std::fs::remove_file(&output_path);

    assert!(result.warnings().is_empty(), "{:?}", result.warnings());
    Ok(())
}

#[test]
fn static_media_playback_warning_is_deduplicated() -> Result<(), Error> {
    let input = include_str!("fixtures/source/video_audio.adoc");
    let parsed = parse(input, &ParserOptions::default())?;
    let doc = parsed.document();
    let converter = Converter::new(
        ConverterOptions::default(),
        ParserOptions::builder()
            .with_attributes(acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs()),
    )?;
    let mut output = Vec::new();
    let mut warnings = Vec::new();
    let source = WarningSource::new("manpage");
    let mut diagnostics = Diagnostics::new(&source, &mut warnings);

    converter.write_to(doc, &mut output, None, None, &mut diagnostics)?;

    assert_eq!(warnings.len(), 1, "unexpected warnings: {warnings:?}");
    let warning = warnings.first().ok_or("missing playback warning")?;
    assert!(
        warning
            .message
            .contains("audio and video playback are not available"),
        "unexpected warning: {warnings:?}"
    );
    assert!(warning.advice().is_some(), "missing advice: {warnings:?}");
    Ok(())
}

#[test]
fn table_fallback_warnings_are_deduplicated() -> Result<(), Error> {
    let input = r"= table-warnings(1)
:doctype: manpage

== NAME

table-warnings - test table fallbacks

== SYNOPSIS

table-warnings

== DESCRIPTION

[stripes=odd,float=right]
|===
| one
|===

[stripes=even,float=right]
|===
| two
|===

[align=right]
|===
| three
|===
";
    let parsed = parse(input, &ParserOptions::default())?;
    let doc = parsed.document();
    let converter = Converter::new(
        ConverterOptions::default(),
        ParserOptions::builder()
            .with_attributes(acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs()),
    )?;
    let mut output = Vec::new();
    let mut warnings = Vec::new();
    let source = WarningSource::new("manpage");
    let mut diagnostics = Diagnostics::new(&source, &mut warnings);

    converter.write_to(doc, &mut output, None, None, &mut diagnostics)?;

    assert_eq!(warnings.len(), 3, "unexpected warnings: {warnings:?}");
    for expected in [
        "table row stripes are not supported",
        "table floats are not supported",
        "right table alignment is not supported",
    ] {
        let warning = warnings
            .iter()
            .find(|warning| warning.message.contains(expected))
            .ok_or_else(|| format!("missing warning containing {expected:?}: {warnings:?}"))?;
        assert!(warning.advice().is_some(), "missing advice: {warning:?}");
    }
    Ok(())
}

#[test]
fn roles_split_only_on_spaces_tabs_and_line_breaks() -> Result<(), Error> {
    let source = "[red\u{a0}underline]#R01# \
                  https://example.org[R02,role=\"red\u{a0}underline\"] \
                  [red underline]#R03#\n";
    let parsed = parse(source, &ParserOptions::default())?;
    let converter = Converter::new(
        ConverterOptions::builder().embedded(true).build(),
        ParserOptions::builder(),
    )?;
    let mut output = Vec::new();
    let mut warnings = Vec::new();
    let warning_source = WarningSource::new("manpage");
    converter.write_to(
        parsed.document(),
        &mut output,
        None,
        None,
        &mut Diagnostics::new(&warning_source, &mut warnings),
    )?;
    let output = String::from_utf8(output)?;

    assert!(!output.contains(r"\fIR01"), "{output}");
    assert!(!output.contains(r"\fIR02"), "{output}");
    assert!(output.contains(r"\fIR03"), "{output}");
    Ok(())
}

#[test]
fn inline_role_fallback_warning_is_deduplicated() -> Result<(), Error> {
    let source_path = Path::new("tests/fixtures/source/sections_inline_roles.adoc");
    let parsed = parse_file(source_path, &ParserOptions::default())?;
    let doc = parsed.document();
    let converter = Converter::new(
        ConverterOptions::default(),
        ParserOptions::builder()
            .with_attributes(acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs()),
    )?;
    let mut output = Vec::new();
    let mut warnings = Vec::new();
    let source = WarningSource::new("manpage");
    let mut diagnostics = Diagnostics::new(&source, &mut warnings);

    converter.write_to(doc, &mut output, Some(source_path), None, &mut diagnostics)?;

    assert_eq!(warnings.len(), 1, "unexpected warnings: {warnings:?}");
    let warning = warnings.first().ok_or("missing inline role warning")?;
    assert!(
        warning
            .message
            .contains("inline roles have no exact portable roff styling"),
        "unexpected warning: {warning:?}"
    );
    assert!(warning.advice().is_some(), "missing advice: {warning:?}");
    Ok(())
}

#[test]
fn captioned_cross_references_honor_source_order_xrefstyle() -> Result<(), Error> {
    let input = r"= xrefstyle(1)
:doctype: manpage
:figure-caption: BeforeFigure
:table-caption: BeforeTable

== NAME

xrefstyle - test captioned references

== DESCRIPTION

:xrefstyle: basic

Forward basic: <<figure-target>> and <<table-target>>.

:xrefstyle: short

Forward short: <<figure-target>> and <<table-target>>.

:xrefstyle: full

Forward full: <<figure-target>> and <<table-target>>.

:figure-caption: TargetFigure
:table-caption: TargetTable

[[figure-target]]
.A figure title
image::figure.svg[]

[[table-target]]
.A table title
|===
|Cell
|===

:figure-caption: AfterFigure
:table-caption: AfterTable
:xrefstyle: basic

Backward basic: <<figure-target>> and <<table-target>>.

:xrefstyle: short

Backward short: <<figure-target>> and <<table-target>>.

:xrefstyle: full

Backward full: <<figure-target>> and <<table-target>>.
";
    let parser_options = ParserOptions::default();
    let parsed = parse(input, &parser_options)?;
    let doc = parsed.document();
    let mut output = Vec::new();
    let converter = Converter::new(
        ConverterOptions::default(),
        ParserOptions::builder()
            .with_attributes(acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs()),
    )?;
    let mut warnings = Vec::new();
    let source = WarningSource::new("manpage");
    let mut diagnostics = Diagnostics::new(&source, &mut warnings);
    converter.write_to(doc, &mut output, None, None, &mut diagnostics)?;
    let output = String::from_utf8(output)?;

    for expected in [
        "Forward basic: A figure title and A table title",
        "Forward short: TargetFigure 1 and BeforeTable 1",
        "Forward full: TargetFigure 1, \\(lqA figure title\\(rq and BeforeTable 1, \\(lqA table title\\(rq",
        "\\fBTargetFigure 1. A figure title",
        "\\fBTargetTable 1. A table title",
        "Backward basic: A figure title and A table title",
        "Backward short: TargetFigure 1 and AfterTable 1",
        "Backward full: TargetFigure 1, \\(lqA figure title\\(rq and AfterTable 1, \\(lqA table title\\(rq",
    ] {
        assert!(
            output.contains(expected),
            "expected {expected:?} in {output}"
        );
    }
    Ok(())
}

#[rstest::rstest]
fn interdocument_xrefs_use_syntax_specific_file_keys(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let input = r#"= xref-targets(1)
:doctype: manpage
:relfileprefix: ../
:relfilesuffix: /

== NAME

xref-targets - verify xref targets

== SYNOPSIS

Empty: xref:Other.adoc[].

Explicit: xref:Other.adoc[Other].

Shorthand: <<Other.adoc>>.

Fragment: xref:Foo#Bar[].

Missing: <<missing.asciidoc#setup>> and xref:missing.asciidoc#setup[].

[id="guide#setup",reftext="Stem label"]
First target.

[id="guide.asciidoc#setup",reftext="Filename label"]
Second target.

Labels: <<guide.asciidoc#setup>> and xref:guide.asciidoc#setup[].

== Other.adoc

== Foo#Bar
"#;
    let parsed = parse(
        input,
        &ParserOptions::builder()
            .with_compatibility_mode(mode)
            .build()?,
    )?;
    let doc = parsed.document();
    let mut output = Vec::new();
    let converter = Converter::new(
        ConverterOptions::default(),
        ParserOptions::builder()
            .with_attributes(acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs()),
    )?;
    let mut warnings = Vec::new();
    let source = WarningSource::new("manpage");
    let mut diagnostics = Diagnostics::new(&source, &mut warnings);
    converter.write_to(doc, &mut output, None, None, &mut diagnostics)?;
    let output = String::from_utf8(output)?;

    for expected in [
        "Empty: [Other]\\&.",
        "Explicit: Other\\&.",
        "Shorthand: OTHER.ADOC\\&.",
        "Fragment: [Foo#Bar]\\&.",
        r"Missing: [missing#setup] and [missing.asciidoc#setup]\&.",
        r"Labels: Stem label and Filename label\&.",
    ] {
        assert!(
            output.contains(expected),
            "expected {expected:?} in {output}"
        );
    }
    Ok(())
}

#[test]
fn passthroughs_are_restored_before_natural_xref_resolution() -> Result<(), Error> {
    let input = "= passthrough-xrefs(1)\n:doctype: manpage\n\n== NAME\n\npassthrough-xrefs - verify passthrough natural references\n\n== SYNOPSIS\n\nTitle macro: <<Pass raw Title>>.\nTitle plus: <<Plus raw Title>>.\nTarget macro: <<Target pass:[raw] Title>>.\nTarget plus: <<Target +raw+ Title>>.\nMissing macro: <<Missing pass:[raw] Title>>.\nMissing plus: <<Missing +raw+ Title>>.\nControl: <<Control Title>>.\n\n== Pass pass:[raw] Title\n\n== Plus +raw+ Title\n\n== Target raw Title\n\n== Control Title\n";
    let parsed = parse(input, &ParserOptions::default())?;
    let doc = parsed.document();
    let mut output = Vec::new();
    let converter = Converter::new(
        ConverterOptions::default(),
        ParserOptions::builder()
            .with_attributes(acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs()),
    )?;
    let mut warnings = Vec::new();
    let source = WarningSource::new("manpage");
    let mut diagnostics = Diagnostics::new(&source, &mut warnings);
    converter.write_to(doc, &mut output, None, None, &mut diagnostics)?;
    let output = String::from_utf8(output)?;

    for expected in [
        "Title macro: PASS RAW TITLE\\&.",
        "Title plus: PLUS RAW TITLE\\&.",
        "Target macro: [Target raw Title]\\&.",
        "Target plus: [Target raw Title]\\&.",
        "Missing macro: [Missing raw Title]\\&.",
        "Missing plus: [Missing raw Title]\\&.",
        "Control: CONTROL TITLE\\&.",
    ] {
        assert!(
            output.contains(expected),
            "expected {expected:?} in {output}"
        );
    }
    assert!(!output.contains('\u{fffd}'), "{output}");
    Ok(())
}

#[test]
fn explicit_ordered_list_numbering_styles() -> Result<(), Error> {
    // An explicit `[<style>]` on an ordered list drives the `.IP` tag text. The
    // indent grows past 4 ens only when the widest tag, here `iii.`, needs it.
    let cases = [
        ("upperalpha", [".IP A. 4", ".IP B. 4", ".IP C. 4"]),
        ("lowerroman", [".IP i. 5", ".IP ii. 5", ".IP iii. 5"]),
        ("lowergreek", [".IP α. 4", ".IP β. 4", ".IP γ. 4"]),
    ];
    for (style, expected_tags) in cases {
        let input = format!("[{style}]\n. one\n. two\n. three\n");
        let parser_options = ParserOptions::default();
        let parsed = parse(&input, &parser_options)?;
        let doc = parsed.document();
        let mut output = Vec::new();
        let converter_options = ConverterOptions::builder().embedded(true).build();
        let converter = Converter::new(
            converter_options,
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
            ),
        )?;
        let mut warnings = Vec::new();
        let source = WarningSource::new("manpage");
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);
        converter.write_to(doc, &mut output, None, None, &mut diagnostics)?;
        let actual = String::from_utf8(output)?;
        for tag in expected_tags {
            assert!(
                actual.contains(tag),
                "style `{style}` should render `{tag}`:\n{actual}"
            );
        }
    }
    Ok(())
}

#[test]
fn character_references_render_in_plain_and_formatted_content() -> Result<(), Error> {
    let parsed = parse(
        "&#169;&amp;&unknown; *&#169;&amp;&unknown;*\n",
        &ParserOptions::default(),
    )?;
    let converter = Converter::new(
        ConverterOptions::builder().embedded(true).build(),
        ParserOptions::builder(),
    )?;
    let mut output = Vec::new();
    let mut warnings = Vec::new();
    let warning_source = WarningSource::new("manpage");
    converter.write_to(
        parsed.document(),
        &mut output,
        None,
        None,
        &mut Diagnostics::new(&warning_source, &mut warnings),
    )?;
    let output = String::from_utf8(output)?;
    assert!(output.contains(r"\(co&&unknown;"), "{output}");
    assert!(warnings.is_empty(), "{warnings:?}");
    Ok(())
}

#[test]
fn site_references_keep_author_labels_and_literal_text() -> Result<(), Error> {
    let parsed = parse(
        "= tool(1)\n:doctype: manpage\n\n== Name\n\ntool - demo\n\n== Synopsis\n\nSee <<knuth84>> and xref:guide.adoc[Chosen].",
        &ParserOptions::default(),
    )?;
    let options = ConverterOptions::builder()
        .embedded(true)
        .reference_resolver(|_| {
            Some(ReferenceResolution {
                url: Some("https://example.org/books".into()),
                text: Some("*Knuth* &amp;".into()),
            })
        })
        .build();
    let converter = Converter::new(options, ParserOptions::builder())?;
    let mut output = Vec::new();
    let mut warnings = Vec::new();
    converter.write_to(
        parsed.document(),
        &mut output,
        None,
        None,
        &mut Diagnostics::new(&WarningSource::new("manpage"), &mut warnings),
    )?;

    let output = String::from_utf8(output)?;
    assert!(
        output.contains(r"See *Knuth* &amp; and Chosen\&."),
        "{output}"
    );
    assert!(!output.contains("example.org"), "{output}");
    Ok(())
}
