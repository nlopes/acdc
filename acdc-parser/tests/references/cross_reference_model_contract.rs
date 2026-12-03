use acdc_parser::{
    Options, XrefCaptionLabel, XrefStyle,
    ast::{BlockKind, BlockRef, CrossReferenceRef, InlineKind, InlineRef, ReferenceTargetRef},
    parse, parse_inline,
};

type Error = Box<dyn std::error::Error>;

#[test]
fn cross_reference_syntax_classifies_punctuation_before_catalog_lookup() -> Result<(), Error> {
    for (source, target, local) in [
        ("<<:colon,Label>>", ":colon", true),
        ("xref::colon[Label]", ":colon", true),
        ("<<a-b.c:d>>", "a-b.c:d", true),
        ("xref:a-b.c:d[]", "a-b.c:d", false),
        ("xref:#a-b.c:d[]", "#a-b.c:d", true),
        ("xref:http:local[]", "http:local", true),
        ("xref:dir.name/topic:one[]", "dir.name/topic:one", true),
        ("xref:guide.adoc#topic:one[]", "guide.adoc#topic:one", false),
    ] {
        let parsed = parse_inline(source, &Options::default())?;
        let [InlineKind::CrossReference(xref)] = &*parsed
            .content()
            .inlines()
            .map(InlineRef::kind)
            .collect::<Vec<_>>()
        else {
            return Err(format!(
                "expected cross-reference for {source}: {:?}",
                parsed.content()
            )
            .into());
        };
        assert_eq!(
            (xref.target(), xref.target_is_local()),
            (target, local),
            "{source}"
        );
        assert_eq!(xref.location().absolute_start(), 0, "{source}");
        assert_eq!(xref.location().absolute_end(), source.len() - 1, "{source}");
        assert_eq!(
            xref.location().end().column(),
            u32::try_from(source.chars().count())?,
            "{source}"
        );
    }
    Ok(())
}

#[test]
fn passthrough_cross_reference_targets_keep_source_classification() -> Result<(), Error> {
    for (source, target, local) in [
        ("xref:pass:[topic:one][]", "topic:one", true),
        ("xref:pass:[a-b.c:d][]", "a-b.c:d", false),
        ("xref:pass:[#a-b.c:d][]", "a-b.c:d", true),
    ] {
        let parsed = parse(source, &Options::default())?;
        let [BlockKind::Paragraph(paragraph)] = &*parsed
            .document()
            .blocks()
            .map(BlockRef::kind)
            .collect::<Vec<_>>()
        else {
            return Err("expected paragraph".into());
        };
        let [InlineKind::CrossReference(xref)] = &*paragraph
            .content()
            .inlines()
            .map(InlineRef::kind)
            .collect::<Vec<_>>()
        else {
            return Err(format!("expected cross-reference for {source}").into());
        };
        assert_eq!((xref.target(), xref.target_is_local()), (target, local));
        assert_eq!(xref.location().absolute_start(), 0);
        assert_eq!(xref.location().absolute_end(), source.len() - 1);
        assert_eq!(
            xref.location().end().column(),
            u32::try_from(source.chars().count())?
        );
    }
    Ok(())
}

#[test]
fn compatibility_mode_keeps_the_entire_cross_reference_target_local() -> Result<(), Error> {
    let parsed = parse(
        ":compat-mode:\n\n<<topic:one>> xref:topic:one[] xref:a-b.c:d[] xref:#topic:one[] xref:guide.adoc[]\n",
        &Options::default(),
    )?;
    let Some(BlockKind::Paragraph(paragraph)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing paragraph".into());
    };
    let targets = paragraph
        .content()
        .inlines()
        .filter_map(|inline| {
            if let InlineKind::CrossReference(xref) = inline.kind() {
                assert!(xref.target_is_local());
                Some(xref.target())
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    assert_eq!(
        targets,
        [
            "topic:one",
            "topic:one",
            "a-b.c:d",
            "#topic:one",
            "guide.adoc"
        ]
    );
    Ok(())
}

#[test]
fn unused_block_metadata_does_not_register_references_or_footnotes() -> Result<(), Error> {
    // Fixture JSON omits the document's reference and footnote catalogs.
    for source in [
        include_str!("../../fixtures/tests/block_metadata_eof_anchor.adoc"),
        include_str!("../../fixtures/tests/block_metadata_eof_shorthand.adoc"),
        include_str!("../../fixtures/tests/block_metadata_eof_combined.adoc"),
        include_str!("../../fixtures/tests/block_metadata_eof_only_anchor.adoc"),
        include_str!("../../fixtures/tests/block_metadata_eof_title.adoc"),
        include_str!("../../fixtures/tests/block_metadata_eof_events.adoc"),
        include_str!("../../fixtures/tests/block_metadata_eof_contexts.adoc"),
    ] {
        let parsed = parse(source, &Options::default())?;
        assert_eq!(parsed.document().footnotes().count(), 0);
        assert!(
            parsed
                .document()
                .references()
                .iter()
                .all(|(id, _)| !id.starts_with("unused-"))
        );
    }
    Ok(())
}

/// The one cross-reference parsed from `<<id>>`.
fn only_xref(content: acdc_parser::ast::ContentRef<'_>) -> Result<CrossReferenceRef<'_>, Error> {
    let [InlineKind::CrossReference(xref)] =
        &*content.inlines().map(InlineRef::kind).collect::<Vec<_>>()
    else {
        return Err(format!("expected one cross-reference, got {content:?}").into());
    };
    Ok(*xref)
}

#[test]
fn cross_reference_model_debug_ignores_parser_state() -> Result<(), Error> {
    let parsed = parse_inline("<<id>>", &Options::default())?;
    let actual_debug = format!("{:?}", only_xref(parsed.content())?);

    for field in ["target", "text", "location", "xrefstyle", "caption_label"] {
        assert!(actual_debug.contains(field));
    }
    assert!(!actual_debug.contains("caption_label_snapshot_id"));
    assert!(!actual_debug.contains("resolve_natural_target"));
    assert!(!actual_debug.contains("source_syntax"));
    Ok(())
}

#[test]
fn cross_reference_model_serialization_ignores_parser_state() -> Result<(), Error> {
    let parsed = parse_inline("<<id>>", &Options::default())?;
    only_xref(parsed.content())?;

    assert_eq!(
        serde_json::to_value(parsed.content())?,
        serde_json::json!([{
            "name": "xref",
            "type": "inline",
            "target": "id",
            "target_is_local": true,
            "location": [{"line": 1, "col": 1}, {"line": 1, "col": 6}],
        }])
    );
    Ok(())
}

#[test]
fn cross_reference_model_full_document_resolves_caption_label() -> Result<(), Error> {
    let parsed = parse(
        ":table-caption: ReferenceTable\n:xrefstyle: full\n\nSee <<table-target>>.\n\n:table-caption: TargetTable\n\n[[table-target]]\n.A table\n|===\n|Cell\n|===\n",
        &Options::default(),
    )?;
    let Some(xref) = parsed.document().blocks().find_map(|block| {
        let BlockKind::Paragraph(paragraph) = block.kind() else {
            return None;
        };
        paragraph.content().inlines().find_map(|inline| {
            let InlineKind::CrossReference(xref) = inline.kind() else {
                return None;
            };
            Some(xref)
        })
    }) else {
        return Err("expected a cross-reference in the full document".into());
    };

    assert_eq!(xref.target(), "table-target");
    assert_eq!(xref.xrefstyle(), XrefStyle::Full);
    assert_eq!(
        xref.caption_label(),
        XrefCaptionLabel::AtReference("ReferenceTable")
    );
    Ok(())
}

#[test]
fn reference_catalog_covers_rendered_header_title_credits_and_footnotes() -> Result<(), Error> {
    let parsed = parse(
        concat!(
            include_str!("../../fixtures/tests/document_title_anchor_reference.adoc"),
            "\n.Target [[title-anchor]]\nParagraph body.\n\n[quote, 'Author [[attribution-anchor]]', 'Work [[citation-anchor]]']\n____\nQuote body.\n____\n\nA note.footnote:[Footnote [[footnote-anchor]] body.]\n\nSee <<title-anchor>>, <<attribution-anchor>>, <<citation-anchor>>, and <<footnote-anchor>>.\n"
        ),
        &Options::default(),
    )?;
    let document = parsed.document();

    assert!(parsed.warnings().is_empty(), "{:?}", parsed.warnings());
    assert!(!document.references().contains("unused-header-anchor"));
    for id in [
        "document-header",
        "title-anchor",
        "attribution-anchor",
        "citation-anchor",
        "footnote-anchor",
    ] {
        assert!(document.references().contains(id), "missing reference {id}");
    }

    let title = document
        .references()
        .get("document-header")
        .and_then(ReferenceTargetRef::title)
        .ok_or("missing document-title reference text")?;
    assert!(
        title
            .inlines()
            .any(|inline| matches!(inline.kind(), InlineKind::Plain(text) if text.text() == ": "))
    );
    Ok(())
}
