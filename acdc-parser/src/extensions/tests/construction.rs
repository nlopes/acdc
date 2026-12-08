use super::{TestResult, support};
use crate::FormatKind;
use acdc_parser::{
    CompatibilityMode, Options, WarningKind,
    ast::{BlockKind, CaptionRef, InlineKind},
    extensions::{BlockBuilder, BlockContext, DocumentEditor, InlineSpec},
};

#[test]
fn extensions_generated_paragraph_has_explicit_located_line_breaks() -> TestResult {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        let mut result = support::registry().parse("Before.\n\nReplace me.", &options)?;
        let target = result
            .query()
            .blocks()
            .last()
            .ok_or("target")?
            .target()
            .clone();
        let origin = result
            .query()
            .get(&target)
            .ok_or("target")?
            .source_location();
        DocumentEditor::new(&mut result).replace_block(
            &target,
            BlockBuilder::paragraph_inlines([
                InlineSpec::Text("*literal* <&>".into()),
                InlineSpec::LineBreak,
                InlineSpec::Text("Second".into()),
                InlineSpec::LineBreak,
            ]),
        )?;
        result.normalize()?;
        let parsed = result.finish()?;
        let BlockKind::Paragraph(paragraph) =
            parsed.document().blocks().last().ok_or("paragraph")?.kind()
        else {
            return Err("paragraph kind".into());
        };
        let nodes: Vec<_> = paragraph.content().inlines().collect();
        assert_eq!(nodes.len(), 4);
        assert!(
            matches!(nodes[0].kind(), InlineKind::Plain(text) if text.text() == "*literal* <&>")
        );
        for node in [nodes[1], nodes[3]] {
            assert!(matches!(node.kind(), InlineKind::LineBreak(_)));
            assert_eq!(
                acdc_parser::Location::from(node.location()),
                origin.location
            );
        }
    }
    Ok(())
}

#[test]
fn extensions_inline_sequences_preserve_paragraph_order_and_literal_text() -> TestResult {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        let mut result = support::registry().parse("Replace me.", &options)?;
        let target = result
            .query()
            .blocks()
            .next()
            .ok_or("target")?
            .target()
            .clone();
        let collected: InlineSpec = [
            InlineSpec::Text("*literal* <&> {counter:x}".into()),
            InlineSpec::LineBreak,
        ]
        .into_iter()
        .collect();
        DocumentEditor::new(&mut result).replace_block(
            &target,
            BlockBuilder::paragraph_inlines([
                InlineSpec::from("Before "),
                InlineSpec::Sequence(vec![
                    InlineSpec::Sequence(Vec::new()),
                    InlineSpec::Sequence(vec![collected]),
                ]),
                InlineSpec::from([InlineSpec::from("after")]),
            ]),
        )?;
        let parsed = result.finish()?;
        assert_eq!(parsed.warnings(), []);
        let BlockKind::Paragraph(paragraph) =
            parsed.document().blocks().next().ok_or("output")?.kind()
        else {
            return Err("paragraph".into());
        };
        let mut content = paragraph.content().inlines();
        for expected in ["Before ", "*literal* <&> {counter:x}"] {
            assert!(
                matches!(content.next().ok_or("literal")?.kind(), InlineKind::Plain(text) if text.text() == expected)
            );
        }
        assert!(matches!(
            content.next().ok_or("break")?.kind(),
            InlineKind::LineBreak(_)
        ));
        assert!(
            matches!(content.next().ok_or("suffix")?.kind(), InlineKind::Plain(text) if text.text() == "after")
        );
        assert!(content.next().is_none());
    }
    Ok(())
}

#[test]
fn extensions_located_warnings_survive_edits_and_reject_foreign_targets() -> TestResult {
    let options = Options::default();
    let mut result = support::registry().parse("Before.\n\n== Remove\n\nBody.", &options)?;
    let other = support::registry().parse("Foreign.", &options)?;
    let foreign = other
        .query()
        .blocks()
        .next()
        .ok_or("foreign")?
        .target()
        .clone();
    let target = result
        .query()
        .select(BlockContext::Section)
        .next()
        .ok_or("section")?
        .target()
        .clone();
    let origin = result
        .query()
        .get(&target)
        .ok_or("target")?
        .source_location();
    let mut editor = DocumentEditor::new(&mut result);
    assert!(editor.warn(&foreign, "foreign warning").is_err());
    editor.warn(&target, "recoverable extension problem")?;
    editor.warn(&target, "recoverable extension problem")?;
    editor.remove_section(&target)?;
    assert!(editor.warn(&target, "removed warning").is_err());
    result.normalize()?;
    let parsed = result.finish()?;
    assert_eq!(parsed.warnings().len(), 1);
    assert_eq!(parsed.warnings()[0].source_location(), Some(&origin));
    assert!(
        matches!(&parsed.warnings()[0].kind, WarningKind::Other(message) if message == "recoverable extension problem")
    );
    Ok(())
}

#[test]
fn extensions_image_replacement_preserves_identity_title_and_source_context() -> TestResult {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        let source = "= Document\n:label: Early\n:figure-caption: Picture\n\n.Original *{label}*\n[#diagram.keep%nowrap,reftext='{label} *label*']\n[source,rust]\n----\noriginal\n----\n\n:label: Late\n:figure-caption: Later\n\n.Existing\nimage::existing.svg[]";
        let mut result = support::registry().parse(source, &options)?;
        let target = result
            .query()
            .select(BlockContext::Listing)
            .next()
            .ok_or("listing")?
            .target()
            .clone();
        let before = result.query().get(&target).ok_or("original")?;
        let title = serde_json::to_value(before.title())?;
        let location = before.source_location();
        let mut editor = DocumentEditor::new(&mut result);
        editor.replace_block(
            &target,
            BlockBuilder::image("generated.svg")
                .with_default_attributes("'Default alt',100,200,title='Default',role=weak")
                .with_attributes("'Chosen alt',320,240,width=640,link=target.html"),
        )?;
        let query = editor.query();
        let view = query.get(&target).ok_or("replacement")?;
        assert_eq!(view.output_id(), Some("diagram"));
        assert_eq!(view.source_location(), location);
        assert_eq!(serde_json::to_value(view.title())?, title);
        assert!(
            matches!(view.caption(), Some(CaptionRef::Numbered { label: "Picture", number: Some(number), .. }) if number.get() == 2)
        );
        let BlockKind::Image(image) = view.block().kind() else {
            return Err("image".into());
        };
        assert!(image.roles().iter().any(|role| role == "keep"));
        assert!(image.options().iter().any(|option| option == "nowrap"));
        let stored = view.storage().metadata().ok_or("metadata")?;
        assert_eq!(
            stored
                .attributes
                .get("width")
                .map(ToString::to_string)
                .as_deref(),
            Some("640")
        );
        assert_eq!(
            stored
                .attributes
                .get("height")
                .map(ToString::to_string)
                .as_deref(),
            Some("240")
        );
        let parsed = result.finish()?;
        let label = parsed
            .document()
            .references()
            .get("diagram")
            .and_then(crate::ast::ReferenceTargetRef::xreflabel)
            .ok_or("reference label")?;
        assert!(
            label
                .inlines()
                .any(|inline| matches!(inline.kind(), InlineKind::Formatted(span) if span.kind() == FormatKind::Bold))
        );
    }
    Ok(())
}

#[test]
fn extensions_repair_failure_does_not_publish_edits_or_consume_caption_numbers() -> TestResult {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        let mut result = support::registry().parse(
            "= Document\n:sectnums:\n\n== Section\n\n.Existing\nimage::existing.svg[]\n\n[#body]\nOriginal footnote:cycle[Original definition].",
            &options,
        )?;
        let target = result
            .query()
            .select(BlockContext::Paragraph)
            .next()
            .ok_or("body")?
            .target()
            .clone();
        let before = serde_json::to_value(result.parsed.document())?;
        let warnings = format!("{:?}", result.warnings());
        let mut editor = DocumentEditor::new(&mut result);
        let error = editor.replace_block(
            &target,
            BlockBuilder::image("new.svg")
                .with_attributes("title='footnote:cycle[footnote:cycle[]]'"),
        );
        assert!(error.is_err(), "cyclic retained footnote must fail repair");
        assert_eq!(serde_json::to_value(editor.document_storage())?, before);
        assert_eq!(
            editor.query().get(&target).ok_or("unchanged")?.context(),
            BlockContext::Paragraph
        );
        editor.replace_block(
            &target,
            BlockBuilder::image("new.svg").with_attributes("title='Valid'"),
        )?;
        assert!(
            matches!(editor.query().get(&target).and_then(|view| view.caption()), Some(CaptionRef::Numbered {number: Some(number), ..}) if number.get() == 2)
        );
        assert_eq!(format!("{:?}", result.warnings()), warnings);
        let _ = result.finish()?;
    }
    Ok(())
}
