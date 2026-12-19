use acdc_parser::{
    CompatibilityMode, FormatKind, Options,
    ast::{AnchorRef, AttributeValueRef, BlockKind, ContentRef, InlineKind},
    parse,
};

type Error = Box<dyn std::error::Error>;
const MODES: [CompatibilityMode; 2] = [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft];

fn text(content: ContentRef<'_>) -> String {
    content
        .inlines()
        .map(|node| {
            if let InlineKind::Plain(plain) = node.kind() {
                plain.text().to_owned()
            } else if let InlineKind::Raw(raw) = node.kind() {
                raw.text().to_owned()
            } else if let InlineKind::Formatted(span) = node.kind()
                && span.kind() == FormatKind::Bold
            {
                text(span.content())
            } else {
                String::new()
            }
        })
        .collect()
}

#[test]
fn document_reftext_overrides_the_header_label_for_both_targets() -> Result<(), Error> {
    for mode in MODES {
        for (attributes, expected) in [
            ("", Some("Header label")),
            (":reftext: *Document* label", Some("Document label")),
            (":reftext:", None),
            (":reftext!:", None),
        ] {
            let source = format!(
                "[[guide,Header label]]\n= Main: Subtitle\n{attributes}\n\n<<guide>>; xref:#[].\n"
            );
            let parsed = parse(
                &source,
                &Options::builder().with_compatibility_mode(mode).build()?,
            )?;
            assert!(parsed.warnings().is_empty(), "{:?}", parsed.warnings());
            for target in ["guide", ""] {
                let reference = parsed.document().references().get(target).ok_or("target")?;
                assert_eq!(
                    reference.xreflabel().map(text).as_deref(),
                    expected,
                    "{mode:?} {attributes:?} {target}"
                );
                assert_eq!(
                    reference.title().map(text).as_deref(),
                    Some("Main: Subtitle")
                );
            }
            #[cfg(feature = "asg")]
            {
                let asg = acdc_parser::asg::export_document_with_profile(
                    parsed.document(),
                    acdc_parser::asg::Profile::Acdc,
                )?;
                if expected.is_none() {
                    assert_eq!(
                        asg.pointer("/references/guide/reftext"),
                        Some(&serde_json::Value::Null)
                    );
                }
            }
        }
    }
    Ok(())
}

#[rstest::rstest]
fn authored_header_content_survives_export(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values("[[guide,*Header* label]]", "[#guide,reftext='*Header* label']")] metadata: &str,
    #[values("<<guide>>.", "xref:#[].", "<<guide>> and xref:#[].")] body: &str,
) -> Result<(), Error> {
    let source = format!("{metadata}\n= Main: Subtitle\n:reftext: *Document* label\n\n{body}\n");
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let read = parsed.document();
    let before = serde_json::to_value(read)?;
    let header = read.header().ok_or("header")?;
    let authored =
        if let Some(AttributeValueRef::Content(content)) = header.attributes().get("reftext") {
            content
        } else {
            header
                .primary_anchor()
                .and_then(AnchorRef::reftext)
                .ok_or("authored header label")?
        };
    assert_eq!(text(authored), "Header label");
    let label = read
        .references()
        .get("guide")
        .ok_or("header target")?
        .xreflabel()
        .ok_or("document label")?;
    assert_eq!(text(label), "Document label");
    assert!(matches!(
        label.inlines().next().ok_or("label inline")?.kind(),
        InlineKind::Formatted(span) if span.kind() == FormatKind::Bold
    ));
    #[cfg(feature = "asg")]
    {
        let asg =
            acdc_parser::asg::export_document_with_profile(read, acdc_parser::asg::Profile::Acdc)?;
        assert_eq!(
            asg.pointer("/header/reftext/0/inlines/0/value")
                .and_then(serde_json::Value::as_str),
            Some("Header")
        );
        assert_eq!(
            asg.pointer("/references/guide/reftext/0/inlines/0/value")
                .and_then(serde_json::Value::as_str),
            Some("Document")
        );
        assert_eq!(
            asg.pointer("/references/guide/owner")
                .and_then(serde_json::Value::as_str),
            Some("/header")
        );
    }
    assert_eq!(serde_json::to_value(read)?, before);
    Ok(())
}

#[rstest::rstest]
fn document_label_assignment_respects_caller_locks(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let source =
        "[[guide,Header label]]\n= Main\n:reftext: Source label\n\n<<guide>> and xref:#[].\n";
    for (options, expected) in [
        (
            Options::builder()
                .with_compatibility_mode(mode)
                .with_attribute("reftext", "Caller label")
                .build()?,
            Some("Caller label"),
        ),
        (
            Options::builder()
                .with_compatibility_mode(mode)
                .with_attribute("reftext", false)
                .build()?,
            None,
        ),
        (
            Options::builder()
                .with_compatibility_mode(mode)
                .with_default_attribute("reftext", "Caller label")
                .build()?,
            Some("Source label"),
        ),
        (
            Options::builder()
                .with_compatibility_mode(mode)
                .with_default_attribute("reftext", false)
                .build()?,
            Some("Source label"),
        ),
    ] {
        let parsed = parse(source, &options)?;
        for id in ["", "guide"] {
            assert_eq!(
                parsed
                    .document()
                    .references()
                    .get(id)
                    .ok_or("target")?
                    .xreflabel()
                    .map(text)
                    .as_deref(),
                expected
            );
        }
    }
    Ok(())
}

#[rstest::rstest]
fn natural_references_use_the_document_label_without_reserving_the_header_label(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let parsed = parse(
        "[[guide,Header label]]\n= Main\n:reftext: Document label\n\n[[other,Header label]]\nOther.\n\n<<Document label>> and <<Header label>>.\n",
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    assert!(parsed.warnings().is_empty(), "{:?}", parsed.warnings());
    let BlockKind::Paragraph(paragraph) =
        parsed.document().blocks().last().ok_or("paragraph")?.kind()
    else {
        return Err("paragraph".into());
    };
    let targets = paragraph
        .content()
        .inlines()
        .filter_map(|inline| {
            if let InlineKind::CrossReference(xref) = inline.kind() {
                Some(xref.target())
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    assert_eq!(targets, ["guide", "other"]);
    Ok(())
}

#[test]
fn document_title_anchor_precedes_subtitle_parsing_and_uses_document_reftext() -> Result<(), Error>
{
    for mode in MODES {
        for (prefix, id, label) in [
            ("", "top", None),
            ("[#other]\n", "other", None),
            ("[id=other]\n", "other", None),
            ("[[other,Prior]]\n", "other", Some("Prior")),
            ("[reftext=Short]\n", "top", Some("Short")),
        ] {
            let source = format!(
                "{prefix}= Main: Subtitle [[top, Ignored: Label]]\n:id: custom\n\nSee <<{id}>>.\n"
            );
            let parsed = parse(
                &source,
                &Options::builder().with_compatibility_mode(mode).build()?,
            )?;
            let document = parsed.document();
            assert!(parsed.warnings().is_empty(), "{:?}", parsed.warnings());
            assert_eq!(document.id().ok_or("document ID")?.as_str(), id);
            let header = document.header().ok_or("header")?;
            assert_eq!(text(header.title().ok_or("title")?), "Main");
            assert_eq!(text(header.subtitle().ok_or("subtitle")?), "Subtitle");
            let entry = document.references().get(id).ok_or("document reference")?;
            assert_eq!(
                text(entry.title().ok_or("reference title")?),
                "Main: Subtitle"
            );
            assert_eq!(entry.xreflabel().map(text).as_deref(), label);
            assert_eq!(document.references().get("top").is_some(), id == "top");
        }
    }
    Ok(())
}

#[test]
fn document_title_anchor_is_recognized_in_setext_titles() -> Result<(), Error> {
    let source = "Doc [[top]]\n===========\n\nSee <<top>>.\n";
    let parsed = parse(source, &Options::default())?;
    let document = parsed.document();
    let anchor = document
        .header()
        .ok_or("header")?
        .primary_anchor()
        .ok_or("anchor")?;
    assert_eq!(anchor.id(), "top");
    assert_eq!(text(document.title().ok_or("title")?), "Doc");
    assert_eq!(anchor.location().absolute_start(), 4);
    assert_eq!(anchor.location().absolute_end(), 10);
    Ok(())
}
