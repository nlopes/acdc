use std::{
    error::Error,
    fs,
    path::{Path, PathBuf},
};

use acdc_parser::{
    CompatibilityMode, Options, ParseResult, SafeMode, WarningKind,
    ast::{
        AttributeValueRef, BlockKind, BlockRef, ListItemRef, ListingRef, TableCellRef, TableRowRef,
    },
    extensions::{BlockBuilder, Extension, RawBlockContext, RawBlockInput, Registry},
    parse, parse_file,
};

type TestResult = Result<(), Box<dyn Error>>;

fn listing(parsed: &ParseResult) -> Result<ListingRef<'_>, Box<dyn Error>> {
    parsed
        .document()
        .blocks()
        .find_map(|block| {
            if let BlockKind::DelimitedListing(listing) = block.kind() {
                Some(listing)
            } else {
                None
            }
        })
        .ok_or_else(|| "expected listing".into())
}

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/preprocessor")
}

#[rstest::rstest]
#[case::empty("", "", "")]
#[case::space(" ", "", "")]
#[case::tab("\t", "", "")]
#[case::no_break_space("\u{a0}", "\u{a0}", "\u{a0}")]
#[case::narrow_no_break_space("\u{202f}", "\u{202f}", "\u{202f}")]
#[case::em_space("\u{2003}", "\u{2003}", "\u{2003}")]
#[case::thin_space("\u{2009}", "\u{2009}", "\u{2009}")]
#[case::ideographic_space("\u{3000}", "\u{3000}", "\u{3000}")]
#[case::zero_width_space("\u{200b}", "\u{200b}", "\u{200b}")]
#[case::line_separator("\u{2028}", "\u{2028}", "\u{2028}")]
#[case::next_line("\u{85}", "\u{85}", "\u{85}")]
#[case::form_feed("\x0c", "", "\x0c")]
#[case::vertical_tab("\x0b", "", "\x0b")]
#[case::nul("\0", "", "\0")]
#[case::extra_cr("\r", "", "\r")]
fn line_end_normalization_by_mode(
    #[case] symbol: &str,
    #[case] asciidoctor: &str,
    #[case] draft: &str,
) -> TestResult {
    let dir = tempfile::tempdir()?;
    let input = format!("a\r\n{symbol}\r\nb");
    fs::write(dir.path().join("part.adoc"), &input)?;
    fs::write(
        dir.path().join("tagged.adoc"),
        format!("// tag::x[]\r\n{input}\r\n// end::x[]"),
    )?;
    for (mode, middle) in [
        (CompatibilityMode::Asciidoctor, asciidoctor),
        (CompatibilityMode::Draft, draft),
    ] {
        let options = Options::builder()
            .with_base_dir(dir.path())
            .with_safe_mode(SafeMode::Safe)
            .with_compatibility_mode(mode)
            .build()?;
        let expected = format!("a\n{middle}\nb");
        for source in [
            input.as_str(),
            "include::part.adoc[]",
            "include::tagged.adoc[tag=x]",
            "include::part.adoc[lines=1..3]",
            "include::part.adoc[lines=1..-1]",
            "include::part.adoc[indent=0]",
        ] {
            let parsed = parse(source, &options)?;
            assert_eq!(parsed.preprocessed_source(), expected, "{mode} {source:?}");
            let blocks = parsed.document().blocks().collect::<Vec<_>>();
            assert_eq!(
                blocks.len(),
                if middle.is_empty() { 2 } else { 1 },
                "{mode} {source:?}"
            );
            for block in blocks {
                assert!(matches!(block.kind(), BlockKind::Paragraph(_)));
            }
        }
    }
    Ok(())
}

#[rstest::rstest]
#[case::form_feed("a\n\x0c\nb", "a\n\nb", "a\n\x0c\nb")]
#[case::vertical_tab("a\n\x0b\nb", "a\n\nb", "a\n\x0b\nb")]
#[case::nul("a\n\0\nb", "a\n\nb", "a\n\0\nb")]
#[case::cr_at_eof("a\r", "a", "a\r")]
#[case::cr_before_space("a\r \nb", "a\nb", "a\r\nb")]
#[case::mixed_endings("a\n\r\nb", "a\n\nb", "a\n\nb")]
#[case::embedded("a\r\x0b\x0c\0b", "a\r\x0b\x0c\0b", "a\r\x0b\x0c\0b")]
#[case::conditional("ifndef::absent[]\na\r\n\r\r\nb\nendif::[]", "a\n\nb", "a\n\r\nb")]
fn line_end_normalization_preserves_content(
    #[case] input: &str,
    #[case] asciidoctor: &str,
    #[case] draft: &str,
) -> TestResult {
    for (mode, expected) in [
        (CompatibilityMode::Asciidoctor, asciidoctor),
        (CompatibilityMode::Draft, draft),
    ] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        let parsed = parse(input, &options)?;
        assert_eq!(parsed.preprocessed_source(), expected, "{mode}");
    }
    Ok(())
}

#[rstest::rstest]
#[case::lf("a\n\u{a0}\nb")]
#[case::crlf("a\r\n\u{a0}\r\nb")]
#[case::space_before("a \n\u{a0}\nb")]
#[case::tab_after("a\n\u{a0}\nb\t")]
#[case::mixed("a\n\u{a0} \t\nb")]
fn normalization_preserves_no_break_spaces(#[case] input: &str) -> TestResult {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        let parsed = parse(input, &options)?;
        assert_eq!(parsed.preprocessed_source(), "a\n\u{a0}\nb", "{mode}");
        let mut blocks = parsed.document().blocks();
        assert!(matches!(
            blocks.next().map(BlockRef::kind),
            Some(BlockKind::Paragraph(_))
        ));
        assert!(blocks.next().is_none());
    }
    Ok(())
}

#[rstest::rstest]
#[case("[source,bash]\n", "----")]
#[case("[source,bash]\n", "--")]
#[case("", "```bash")]
fn retained_listing_body_precedes_inline_substitutions(
    #[case] metadata: &str,
    #[case] delimiter: &str,
) -> TestResult {
    let body = "cat <<'EOF'\n<1>\n\\<2>\n<!--3-->\n{value}\nEOF\n\n";
    let closing = if delimiter.starts_with('`') {
        "```"
    } else {
        delimiter
    };
    let input = format!(":value: replaced\n\n{metadata}{delimiter}\n{body}{closing}\n");
    let parsed = parse(&input, &Options::default())?;
    assert_eq!(listing(&parsed)?.source_text(), Some(body));
    Ok(())
}

#[rstest::rstest]
#[case("normal")]
#[case("attributes")]
#[case("none")]
fn retained_source_paragraph_is_literal(#[case] substitutions: &str) -> TestResult {
    let body = "printf '%s' '{value} *bold* \\<1>'";
    let input = format!(":value: replaced\n\n[source,bash,subs={substitutions}]\n{body}");
    let parsed = parse(&input, &Options::default())?;
    let paragraph = parsed
        .document()
        .blocks()
        .find_map(|block| {
            let BlockKind::Paragraph(paragraph) = block.kind() else {
                return None;
            };
            Some(paragraph)
        })
        .ok_or("expected source paragraph")?;
    assert_eq!(paragraph.source_text(), Some(body));
    Ok(())
}

#[test]
fn retained_table_cell_source_uses_its_nested_input() -> TestResult {
    let parsed = parse(
        "[cols=a]\n|===\n|[source,bash]\n----\ncat <<'EOF'\n<1>\nEOF\n----\n|===",
        &Options::default(),
    )?;
    let Some(BlockKind::DelimitedTable(table)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("expected table".into());
    };
    let inner = table
        .rows()
        .flat_map(TableRowRef::cells)
        .flat_map(TableCellRef::blocks)
        .find_map(|block| {
            if let BlockKind::DelimitedListing(inner) = block.kind() {
                Some(inner)
            } else {
                None
            }
        })
        .ok_or("expected nested listing")?;
    assert_eq!(inner.source_text(), Some("cat <<'EOF'\n<1>\nEOF\n"));
    Ok(())
}

#[test]
fn retained_include_body_contains_transformed_content() -> TestResult {
    let parsed = parse_file(
        fixtures().join("include_indent_main.adoc"),
        &Options::builder()
            .with_safe_mode(acdc_parser::SafeMode::Unsafe)
            .build()?,
    )?;
    assert_eq!(listing(&parsed)?.source_text(), Some("      TARGETLINE\n"));
    Ok(())
}

#[test]
fn retained_comment_in_list_continuation_includes_final_newline() -> TestResult {
    let parsed = parse("* item\n+\n////\ncomment body\n////\n", &Options::default())?;
    let Some(BlockKind::UnorderedList(list)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("expected list".into());
    };
    let comment = list
        .items()
        .flat_map(ListItemRef::blocks)
        .find_map(|block| {
            if let BlockKind::DelimitedComment(comment) = block.kind() {
                Some(comment)
            } else {
                None
            }
        })
        .ok_or("expected attached comment")?;
    assert_eq!(comment.source_text(), Some("comment body\n"));
    Ok(())
}

#[test]
fn source_location_resolves_nested_selected_content() -> TestResult {
    let directory = fixtures();
    let primary = directory.join("include_tag_diagnostics_main.adoc");
    let parsed = parse_file(
        &primary,
        &Options::builder()
            .with_safe_mode(acdc_parser::SafeMode::Unsafe)
            .build()?,
    )?;
    let selected = parsed
        .document()
        .blocks()
        .find_map(|block| {
            let BlockKind::Paragraph(paragraph) = block.kind() else {
                return None;
            };
            (paragraph.source_text() == Some("Selected.")).then_some(paragraph)
        })
        .ok_or("expected selected paragraph")?;
    let source = parsed.resolve_location(selected.location());
    assert_eq!(
        source.file,
        Some(directory.join("include_tag_diagnostics_target.adoc"))
    );
    assert_eq!(source.location.start.line, 2);
    let Some(BlockKind::Paragraph(first)) = parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("expected primary paragraph".into());
    };
    assert_eq!(
        parsed.resolve_location(first.location()).file,
        Some(primary)
    );
    Ok(())
}

#[test]
fn unknown_include_chain_does_not_resolve_to_the_primary_file() -> TestResult {
    let parsed = parse_file(
        fixtures().join("include_indent_main.adoc"),
        &Options::default(),
    )?;
    let mut location = acdc_parser::Location::default();
    location.start.file = Some(std::sync::Arc::new(vec!["unknown.adoc".into()]));
    assert!(parsed.source_location(&location).file.is_none());
    Ok(())
}

#[rstest::rstest]
#[case("include::__missing_recovery_test__.adoc[]", SafeMode::Unsafe)]
#[case("include::include_indent_target.rb[tag=missing]", SafeMode::Unsafe)]
#[case("include::include_indent_target.rb[lines=0]", SafeMode::Unsafe)]
#[case("include::include_indent_target.rb[]", SafeMode::Secure)]
#[case("include::https://example.invalid/script.adoc[]", SafeMode::Safe)]
fn source_loss_has_a_typed_located_warning(
    #[case] input: &str,
    #[case] safe_mode: SafeMode,
) -> TestResult {
    let options = Options::builder()
        .with_base_dir(fixtures())
        .with_safe_mode(safe_mode)
        .build()?;
    let parsed = parse(input, &options)?;
    let warning = parsed
        .warnings()
        .iter()
        .find(|warning| matches!(warning.kind, WarningKind::ContentRecovery { .. }))
        .ok_or("expected content recovery")?;
    assert_eq!(
        warning
            .source_location()
            .ok_or("expected source location")?
            .location
            .start
            .line,
        1
    );
    Ok(())
}

#[test]
fn absent_optional_include_does_not_recover_content() -> TestResult {
    let options = Options::builder()
        .with_safe_mode(acdc_parser::SafeMode::Unsafe)
        .with_base_dir(fixtures())
        .build()?;
    let parsed = parse(
        "include::__missing_recovery_test__.adoc[opts=optional]",
        &options,
    )?;
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[test]
fn disabled_includes_record_content_recovery() -> TestResult {
    let options = Options::builder()
        .with_base_dir(fixtures())
        .with_attribute("max-include-depth", "0")
        .build()?;
    let parsed = parse("include::include_indent_target.rb[]", &options)?;
    assert!(
        parsed
            .warnings()
            .iter()
            .any(|warning| matches!(warning.kind, WarningKind::ContentRecovery { .. }))
    );
    Ok(())
}

#[test]
fn malformed_include_line_selection_preserves_the_directive() -> TestResult {
    let options = Options::builder().with_base_dir(fixtures()).build()?;
    let source = "include::include_indent_target.rb[lines=not-a-number]";
    let parsed = parse(source, &options)?;
    assert_eq!(parsed.preprocessed_source(), source);
    let warning = parsed
        .source_recovery()
        .ok_or("expected selection warning")?;
    assert_eq!(
        warning
            .source_location()
            .ok_or("missing warning location")?
            .location
            .start
            .line,
        1
    );
    Ok(())
}

#[rstest::rstest]
#[case("ifdef::missing[]")]
#[case("ifndef::missing[]")]
fn unclosed_conditionals_record_content_recovery(#[case] directive: &str) -> TestResult {
    let parsed = parse(
        &format!("intro\n\n{directive}\nremaining content"),
        &Options::default(),
    )?;
    let warning = parsed
        .warnings()
        .iter()
        .find(|warning| matches!(warning.kind, WarningKind::ContentRecovery { .. }))
        .ok_or("expected content recovery")?;
    assert_eq!(
        warning
            .source_location()
            .ok_or("expected source location")?
            .location
            .start
            .line,
        3
    );
    Ok(())
}

#[rstest::rstest]
#[case("----\nunterminated")]
#[case("[cols=\"1,1\"]\n|===\n|incomplete row\n|===")]
#[case("ifdef::missing[]\nremaining content")]
fn source_recovery_remains_available_after_warning_routing(#[case] input: &str) -> TestResult {
    let mut parsed = parse(input, &Options::default())?;
    let kind = parsed
        .source_recovery()
        .ok_or("expected source recovery")?
        .kind
        .clone();
    let warnings = parsed.take_warnings();
    assert_ne!(warnings, []);
    assert_eq!(parsed.warnings(), []);
    assert_eq!(
        parsed.source_recovery().ok_or("lost source recovery")?.kind,
        kind
    );
    Ok(())
}

#[test]
fn presentation_warning_is_not_a_source_recovery() -> TestResult {
    let mut parsed = parse("See <<missing>>.", &Options::default())?;
    assert_ne!(parsed.take_warnings(), []);
    assert!(parsed.source_recovery().is_none());
    Ok(())
}

#[rstest::rstest]
#[case(None, false)]
#[case(Some("attributes"), true)]
#[case(Some("+attributes"), true)]
#[case(Some("attributes+"), true)]
#[case(Some("none"), false)]
#[case(Some("-attributes"), false)]
#[case(Some("+normal,-attributes"), false)]
#[case(Some("-normal,+attributes"), true)]
#[case(Some("+attributes,-normal"), false)]
#[case(Some("-attributes,attributes+"), true)]
fn block_substitutions_use_the_supplied_baseline(
    #[case] subs: Option<&str>,
    #[case] attributes_enabled: bool,
) -> TestResult {
    let attribute = subs
        .map(|value| format!(",subs=\"{value}\""))
        .unwrap_or_default();
    let input = format!("[source,sh{attribute}]\n----\n{{shell}} --version\n----\n");
    let parsed = parse(&input, &Options::default())?;
    let substitutions = match listing(&parsed)?.metadata().attributes().get("subs") {
        Some(AttributeValueRef::Substitutions(spec)) => {
            spec.resolve(acdc_parser::Substitution::VERBATIM)
        }
        _ => acdc_parser::Substitution::VERBATIM.to_vec(),
    };
    assert_eq!(
        substitutions.contains(&acdc_parser::Substitution::Attributes),
        attributes_enabled
    );
    Ok(())
}

#[test]
fn unsupported_substitutions_remain_source_recovery_after_warning_routing() -> TestResult {
    let mut parsed = parse(
        "[source,sh,subs=unknown]\n----\n{shell} --version\n----\n",
        &Options::default(),
    )?;
    let warnings = parsed.take_warnings();
    assert!(
        warnings
            .iter()
            .any(|warning| matches!(warning.kind, WarningKind::ContentRecovery { .. }))
    );
    let recovery = parsed
        .source_recovery()
        .ok_or("lost unsupported substitutions")?;
    assert_eq!(
        recovery
            .source_location()
            .ok_or("missing source position")?
            .location
            .start
            .line,
        1
    );
    Ok(())
}

#[rstest::rstest]
#[case(acdc_parser::CompatibilityMode::Asciidoctor)]
#[case(acdc_parser::CompatibilityMode::Draft)]
fn typed_paragraph_retains_literal_body(
    #[case] mode: acdc_parser::CompatibilityMode,
) -> TestResult {
    let body = "printf '%s' '{value} *bold* \\<1>'";
    let input = format!(":value: replaced\n\n[source,bash,subs=normal]\n{body}");
    let options = Options::builder().with_compatibility_mode(mode).build()?;
    let parsed = parse(&input, &options)?;
    let Some(block) = parsed.document().blocks().next() else {
        return Err("expected source paragraph".into());
    };
    let acdc_parser::ast::BlockKind::Paragraph(paragraph) = block.kind() else {
        return Err("expected source paragraph".into());
    };
    assert_eq!(paragraph.source_text(), Some(body));
    Ok(())
}

#[test]
fn generated_paragraph_has_no_source_text() -> TestResult {
    let mut registry = Registry::builder();
    registry.register(Extension::raw_block(
        "generated",
        [RawBlockContext::Listing],
        |_: RawBlockInput<'_>| Ok(Some(BlockBuilder::paragraph("Generated *text*."))),
    ))?;
    let options = Options::builder()
        .with_extension_registry(registry.build())
        .build()?;
    let parsed = acdc_parser::parse("[generated]\n----\nbody\n----\n", &options)?;
    let block = parsed.document().blocks().next().ok_or("generated block")?;
    let BlockKind::Paragraph(paragraph) = block.kind() else {
        return Err("expected generated paragraph".into());
    };
    assert_eq!(paragraph.source_text(), None);
    Ok(())
}
