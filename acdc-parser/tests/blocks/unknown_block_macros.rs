use std::path::Path;

use acdc_parser::{CompatibilityMode, Options, SafeMode, Warning, WarningKind, parse, parse_file};

type Error = Box<dyn std::error::Error>;

fn options(mode: CompatibilityMode) -> Result<Options<'static>, acdc_parser::OptionsError> {
    Options::builder()
        .with_compatibility_mode(mode)
        .with_unknown_block_macro_warnings()
        .build()
}

/// The unknown block macro warnings as `(name, start line, start column)`.
fn unknown_block_macros(warnings: &[Warning]) -> Vec<(&str, u32, u32)> {
    warnings
        .iter()
        .filter_map(|warning| {
            let WarningKind::UnknownBlockMacro { name } = &warning.kind else {
                return None;
            };
            let start = &warning.source_location()?.location.start;
            Some((name.as_str(), start.line, start.column))
        })
        .collect()
}

#[rstest::rstest]
fn typos_warn_at_their_line_in_entry_and_included_files(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/tests");
    let options = options(mode)?
        .into_builder()
        .with_safe_mode(SafeMode::Unsafe)
        .build()?;
    let parsed = parse_file(root.join("unknown_block_macro.adoc"), &options)?;
    let [entry, included] = parsed.warnings() else {
        return Err(format!("expected two warnings, got {:?}", parsed.warnings()).into());
    };
    for (warning, file, line, last_column) in [
        (entry, root.join("unknown_block_macro.adoc"), 3, 17),
        (
            included,
            root.join("includes/unknown_block_macro.adoc"),
            5,
            28,
        ),
    ] {
        assert_eq!(
            warning.kind,
            WarningKind::UnknownBlockMacro {
                name: "pagelsit".into()
            }
        );
        assert_eq!(
            warning.kind.to_string(),
            "unknown name for block macro: pagelsit"
        );
        assert!(warning.advice().is_some());
        let location = warning.source_location().ok_or("missing location")?;
        assert_eq!(location.file.as_deref(), Some(file.as_path()));
        assert_eq!(
            (location.location.start.line, location.location.start.column),
            (line, 1)
        );
        assert_eq!(
            (location.location.end.line, location.location.end.column),
            (line, last_column)
        );
    }
    Ok(())
}

#[rstest::rstest]
fn typos_warn_at_their_line_in_tagged_and_nested_includes(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let directory = tempfile::tempdir()?;
    let main = directory.path().join("main.adoc");
    let tagged = directory.path().join("tagged.adoc");
    let nested = directory.path().join("nested.adoc");
    std::fs::write(
        &main,
        "Intro.\n\ninclude::tagged.adoc[tag=posts]\n\ninclude::nested.adoc[leveloffset=+1]\n",
    )?;
    std::fs::write(
        &tagged,
        "Skipped.\n// tag::posts[]\n\npagelsit::posts[]\n// end::posts[]\n\narchivelsit::posts[]\n",
    )?;
    std::fs::write(&nested, "= Archive\n\ninclude::tagged.adoc[lines=7]\n")?;
    let options = options(mode)?
        .into_builder()
        .with_safe_mode(SafeMode::Unsafe)
        .build()?;
    let parsed = parse_file(&main, &options)?;
    let located = parsed
        .warnings()
        .iter()
        .map(|warning| {
            let WarningKind::UnknownBlockMacro { name } = &warning.kind else {
                return None;
            };
            let location = warning.source_location()?;
            Some((
                name.as_str(),
                location.file.clone()?,
                location.location.start.line,
            ))
        })
        .collect::<Option<Vec<_>>>()
        .ok_or("unexpected warning")?;
    assert_eq!(
        located,
        [("pagelsit", tagged.clone(), 4), ("archivelsit", tagged, 7)],
        "{:?}",
        parsed.warnings()
    );
    Ok(())
}

#[rstest::rstest]
#[case::paragraph("pagelsit::posts[]\n", "pagelsit", (1, 1))]
#[case::after_a_paragraph("Intro.\n\npagelsit::posts[]\nMore text.\n", "pagelsit", (3, 1))]
#[case::after_block_metadata(".Posts\n[.role]\npagelsit::posts[]\n", "pagelsit", (3, 1))]
#[case::in_a_section("== Posts\n\npagelsit::posts[]\n", "pagelsit", (3, 1))]
#[case::empty_target("posts::[]\n", "posts", (1, 1))]
#[case::target_with_spaces("pagelsit::my posts[]\n", "pagelsit", (1, 1))]
#[case::bracketed_target("pagelsit::a[b][sort=date]\n", "pagelsit", (1, 1))]
#[case::attribute_list("pagelsit::posts[sort=date,limit=5]\n", "pagelsit", (1, 1))]
#[case::dash_and_underscore("post_list-v2::posts[]\n", "post_list-v2", (1, 1))]
#[case::unicode_name("café-list::posts[]\n", "café-list", (1, 1))]
#[case::uppercase_built_in("IMAGE::cover.png[]\n", "IMAGE", (1, 1))]
#[case::trailing_whitespace("pagelsit::posts[]  \t\n", "pagelsit", (1, 1))]
#[case::crlf("pagelsit::posts[]\r\nMore text.\r\n", "pagelsit", (1, 1))]
#[case::no_trailing_newline("pagelsit::posts[]", "pagelsit", (1, 1))]
#[case::block_anchor("[[posts]]\npagelsit::posts[]\n", "pagelsit", (2, 1))]
#[case::trailing_line_comment("pagelsit::posts[]\n// note\nMore text.\n", "pagelsit", (1, 1))]
#[case::after_a_list("* Item\n\npagelsit::posts[]\n", "pagelsit", (3, 1))]
#[case::scope_operator("std::vec[0]\n", "std", (1, 1))]
#[case::pass_style("[pass]\npagelsit::posts[]\n", "pagelsit", (2, 1))]
#[case::admonition_style("[NOTE]\npagelsit::posts[]\n", "pagelsit", (2, 1))]
#[case::quote_style("[quote]\npagelsit::posts[]\n", "pagelsit", (2, 1))]
#[case::sidebar_style("[sidebar]\npagelsit::posts[]\n", "pagelsit", (2, 1))]
#[case::example_block("====\npagelsit::posts[]\n====\n", "pagelsit", (2, 1))]
#[case::open_block("--\npagelsit::posts[]\n--\n", "pagelsit", (2, 1))]
#[case::sidebar_block("****\nText.\n\npagelsit::posts[]\n****\n", "pagelsit", (4, 1))]
#[case::list_continuation("* Item\n+\npagelsit::posts[]\n", "pagelsit", (3, 1))]
#[case::open_block_in_list("* Item\n+\n--\npagelsit::posts[]\n--\n", "pagelsit", (4, 1))]
#[case::description_continuation("Term:: Definition\n+\npagelsit::posts[]\n", "pagelsit", (3, 1))]
#[case::asciidoc_cell("|===\na|pagelsit::posts[]\n|===\n", "pagelsit", (2, 3))]
#[case::asciidoc_cell_next_line("|===\na|\npagelsit::posts[]\n|===\n", "pagelsit", (3, 1))]
#[case::asciidoc_cell_after_space("|===\na| pagelsit::posts[]\n|===\n", "pagelsit", (2, 4))]
#[case::asciidoc_column("[cols=\"a\"]\n|===\n|pagelsit::posts[]\n|===\n", "pagelsit", (3, 2))]
fn unknown_names_warn_at_the_macro_line(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[case] input: &str,
    #[case] name: &str,
    #[case] position: (u32, u32),
) -> Result<(), Error> {
    let parsed = parse(input, &options(mode)?)?;
    assert_eq!(
        unknown_block_macros(parsed.warnings()),
        [(name, position.0, position.1)],
        "{:?}",
        parsed.warnings()
    );
    let warning = parsed
        .warnings()
        .iter()
        .find(|warning| matches!(warning.kind, WarningKind::UnknownBlockMacro { .. }))
        .ok_or("missing warning")?;
    assert_eq!(
        warning
            .source_location()
            .and_then(|location| location.file.as_ref()),
        None
    );
    Ok(())
}

#[rstest::rstest]
#[case::image("image::cover.png[]\n")]
#[case::video("video::intro.mp4[]\n")]
#[case::audio("audio::intro.mp3[]\n")]
#[case::toc(":toc: macro\n\ntoc::[]\n")]
#[case::malformed_built_in("image::[]\n")]
#[case::escaped("\\pagelsit::posts[]\n")]
#[case::escaped_include("\\include::posts.adoc[]\n")]
#[case::escaped_conditional("\\ifdef::draft[]\n")]
#[case::mid_paragraph("Intro text.\npagelsit::posts[]\n")]
#[case::inline_admonition("NOTE: pagelsit::posts[]\n")]
#[case::indented(" pagelsit::posts[]\n")]
#[case::listing_block("----\npagelsit::posts[]\n----\n")]
#[case::literal_block("....\npagelsit::posts[]\n....\n")]
#[case::pass_block("++++\npagelsit::posts[]\n++++\n")]
#[case::comment_block("////\npagelsit::posts[]\n////\n")]
#[case::comment_style("[comment]\npagelsit::posts[]\n")]
#[case::source_style("[source]\npagelsit::posts[]\n")]
#[case::listing_style("[listing]\npagelsit::posts[]\n")]
#[case::literal_style("[literal]\npagelsit::posts[]\n")]
#[case::verse_style("[verse]\npagelsit::posts[]\n")]
#[case::inactive_conditional("ifdef::missing[]\npagelsit::posts[]\nendif::[]\n")]
#[case::list_item_text("* pagelsit::posts[]\n")]
#[case::list_item_continued_text("* Item\npagelsit::posts[]\n")]
#[case::description_text("Term::\npagelsit::posts[]\n")]
#[case::description_text_after_empty_line("Term::\n\npagelsit::posts[]\n")]
#[case::normal_cell("|===\n|pagelsit::posts[]\n|===\n")]
#[case::asciidoc_header_cell("[%header,cols=\"a\"]\n|===\n|pagelsit::posts[]\n\n|Body.\n|===\n")]
#[case::quoted_paragraph("\"pagelsit::posts[]\"\n-- Someone\n")]
#[case::quoted_paragraph_text("\"Posts.\n\npagelsit::posts[]\"\n-- Someone\n")]
#[case::heading("== pagelsit::posts[]\n")]
#[case::no_attribute_list("pagelsit::posts\n")]
#[case::space_before_attribute_list("pagelsit::posts [sort=date]\n")]
#[case::target_starting_with_space("pagelsit:: posts[]\n")]
#[case::text_after_attribute_list("pagelsit::posts[] and more\n")]
#[case::single_colon("pagelsit:posts[]\n")]
#[case::name_starting_with_dash("-pagelsit::posts[]\n")]
#[case::attribute_reference_name("{name}::posts[]\n")]
#[case::name_with_space("page list::posts[]\n")]
fn lines_asciidoctor_does_not_read_as_unknown_block_macros_do_not_warn(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[case] input: &str,
) -> Result<(), Error> {
    let parsed = parse(input, &options(mode)?)?;
    assert_eq!(
        unknown_block_macros(parsed.warnings()),
        [],
        "{:?}",
        parsed.warnings()
    );
    Ok(())
}

#[rstest::rstest]
fn unknown_block_macros_do_not_warn_by_default(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let options = Options::builder().with_compatibility_mode(mode).build()?;
    assert!(!options.unknown_block_macro_warnings);
    let parsed = parse(
        "pagelsit::posts[]\n\n====\npagelsit::posts[]\n====\n\n|===\na|pagelsit::posts[]\n|===\n",
        &options,
    )?;
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn each_asciidoc_cell_starts_a_block(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let parsed = parse(
        "[cols=\"a,a\"]\n|===\n|first::x[] |second::x[]\n2*|repeated::x[]\n|===\n",
        &options(mode)?,
    )?;
    assert_eq!(
        unknown_block_macros(parsed.warnings()),
        [("first", 3, 2), ("second", 3, 14), ("repeated", 4, 4)],
        "{:?}",
        parsed.warnings()
    );
    Ok(())
}

#[test]
fn rebuilt_options_keep_unknown_block_macro_warnings() -> Result<(), Error> {
    let options = options(CompatibilityMode::Asciidoctor)?;
    assert!(options.unknown_block_macro_warnings);
    let rebuilt = options.into_builder().build()?;
    assert!(rebuilt.unknown_block_macro_warnings);
    assert!(rebuilt.into_static().unknown_block_macro_warnings);
    Ok(())
}
