use std::{fs, path::PathBuf};

use acdc_parser::{
    CompatibilityMode, Options, SafeMode, Warning, WarningKind, ast::InlineKind, parse, parse_file,
};

type Error = Box<dyn std::error::Error>;

#[rstest::rstest]
fn inline_bracket_anchors_keep_inner_closing_brackets_in_the_label(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values(
        "Label [nested] tail",
        "link:https://example.org[Link] footnote:[Note] (C)",
        "*Bold [nested]* label",
        "λ🚀 [first] [second] tail",
        "Label, with comma [nested] tail"
    )]
    label: &str,
) -> Result<(), Error> {
    let source = format!("Earlier.\n\nBefore [[target,{label}]] after.\n\n<<target>>.");
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let reference = parsed
        .document()
        .references()
        .get("target")
        .ok_or("recognized anchor")?;
    assert!(reference.xreflabel().is_some());
    assert_eq!(parsed.document().footnotes().count(), 0);
    let anchor = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .find_map(|node| {
            if let InlineKind::Anchor(anchor) = node.kind() {
                Some(anchor)
            } else {
                None
            }
        })
        .ok_or("anchor occurrence")?;
    assert_eq!(
        source.get(anchor.location().absolute_start()..=anchor.location().absolute_end()),
        Some(format!("[[target,{label}]]").as_str())
    );
    assert_eq!(parsed.document().references().len(), 1);
    assert!(parsed.warnings().is_empty(), "{:?}", parsed.warnings());
    Ok(())
}

#[rstest::rstest]
fn escaped_or_incomplete_anchors_do_not_create_targets(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values(
        "Before \\[[target,Label [nested] tail]] after.",
        "Before [[target,Label [nested] tail"
    )]
    source: &str,
) -> Result<(), Error> {
    let parsed = parse(
        source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    assert_eq!(parsed.document().references().len(), 0);
    assert!(parsed.warnings().is_empty(), "{:?}", parsed.warnings());
    Ok(())
}

#[rstest::rstest]
fn nested_anchor_labels_keep_source_coordinates_in_includes_and_cells(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/tests");
    let included = root.join("includes/anchor_labels_selected.adoc");
    let source = fs::read_to_string(&included)?;
    let parsed = parse_file(
        root.join("compatibility_anchor_label_contexts.adoc"),
        &Options::builder()
            .with_compatibility_mode(mode)
            .with_safe_mode(SafeMode::Unsafe)
            .build()?,
    )?;
    let references = parsed.document().references();
    assert!(references.contains("included-label"));
    assert!(references.contains("cell-label"));
    let anchor = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .find_map(|node| {
            if let InlineKind::Anchor(anchor) = node.kind() {
                (anchor.id() == "included-label").then_some(anchor)
            } else {
                None
            }
        })
        .ok_or("included anchor")?;
    let start = source.find("[[included-label").ok_or("authored ID")?;
    let prefix = source.get(..start).ok_or("prefix")?;
    assert_eq!(
        anchor.location().start().line() as usize,
        prefix.bytes().filter(|byte| *byte == b'\n').count() + 1
    );
    assert_eq!(
        anchor.location().start().column() as usize,
        prefix.rsplit('\n').next().ok_or("line")?.chars().count() + 1
    );
    assert_eq!(
        parsed
            .resolve_location(anchor.location())
            .file
            .as_ref()
            .map(|path| path.canonicalize())
            .transpose()?,
        Some(included.canonicalize()?)
    );
    assert_eq!(parsed.document().footnotes().count(), 0);
    assert!(parsed.warnings().is_empty(), "{:?}", parsed.warnings());
    Ok(())
}

#[rstest::rstest]
fn nested_anchor_labels_support_natural_reference_targets(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let parsed = parse(
        "Before [[target,Label [nested] tail]] after.\n\n<<Label [nested] tail>>.",
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let target = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .find_map(|node| {
            if let InlineKind::CrossReference(reference) = node.kind() {
                Some(reference.target())
            } else {
                None
            }
        })
        .ok_or("cross-reference")?;
    assert_eq!(target, "target");
    assert!(parsed.warnings().is_empty(), "{:?}", parsed.warnings());
    Ok(())
}

#[rstest::rstest]
#[case::example("====\n[[not an anchor]]\nText.\n====", 2)]
#[case::sidebar_in_section("== S\n\n****\nBefore.\n\n[[not an anchor]]\nText.\n****", 6)]
#[case::open_in_example("====\n--\n[#not an anchor]\nText.\n--\n====", 3)]
#[case::asciidoc_cell("[cols=\"1a\"]\n|===\n|Before.\n\n[[not an anchor]]\nText.\n|===", 5)]
fn whitespace_anchor_warnings_point_at_the_id(
    #[case] source: &str,
    #[case] line: u32,
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let parsed = parse(
        source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let positions: Vec<_> = parsed
        .warnings()
        .iter()
        .filter_map(|warning| warning.location.as_ref())
        .map(|location| (location.location.start.line, location.location.start.column))
        .collect();
    assert_eq!(positions, [(line, 3)], "{:?}", parsed.warnings());
    Ok(())
}

#[rstest::rstest]
fn bracket_anchor_ids_use_heading_syntax(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let source = "= Doc\n:prefix: valid\n\n\
        Text [[1abc]] [[2bad,Label]] [[a/b]] [[.bad]] anchor:3bad[] end.\n\n\
        Valid [[_one]] [[:two]] [[λ-3.a:b]] [[{prefix}-4]].\n\n\
        [#5block]\nBlock.\n\n== Bad id [[1abc]]\n";
    let parsed = parse(
        source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let mut invalid_ids = Vec::new();
    for warning in parsed.warnings() {
        let span = &warning.source_location().ok_or("missing ID span")?.location;
        let id = source
            .get(span.absolute_start..=span.absolute_end)
            .ok_or("invalid ID span")?;
        assert!(
            matches!(&warning.kind, WarningKind::InvalidInlineAnchor { id: reported } if reported == id),
            "{warning:?}"
        );
        assert!(warning.advice().is_some());
        invalid_ids.push((span.start.line, id));
    }
    assert_eq!(
        invalid_ids,
        [
            (4, "1abc"),
            (4, "2bad"),
            (4, "a/b"),
            (4, ".bad"),
            (11, "1abc")
        ]
    );
    let refs = parsed.document().references();
    for invalid in ["1abc", "2bad", "a/b", ".bad", "3bad"] {
        assert!(refs.get(invalid).is_none(), "{invalid}");
    }
    for valid in [
        "_one",
        ":two",
        "λ-3.a:b",
        "valid-4",
        "5block",
        "_bad_id_1abc",
    ] {
        assert!(refs.get(valid).is_some(), "{valid}");
    }
    Ok(())
}

#[rstest::rstest]
fn invalid_bracket_anchors_warn_only_in_active_complete_syntax(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let source = "= Doc\n:prefix: 42\n\n\
        Literal \\[[1escaped]] and +[[2pass]]+.\n\n\
        Incomplete [[3unfinished\n\n\
        ----\n[[4code]]\n----\n\n\
        Before [[{prefix}bad,Label]] after.\n\n\
        [listing,subs=+macros]\n----\nSee [[5code]].\n----\n";
    let parsed = parse(
        source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let positions: Vec<_> = parsed
        .warnings()
        .iter()
        .filter_map(Warning::source_location)
        .map(|source| {
            (
                source.location.start.line,
                source.location.start.column,
                source.location.end.column,
            )
        })
        .collect();
    assert_eq!(
        positions,
        [(12, 10, 20), (16, 7, 11)],
        "{:?}",
        parsed.warnings()
    );
    Ok(())
}
