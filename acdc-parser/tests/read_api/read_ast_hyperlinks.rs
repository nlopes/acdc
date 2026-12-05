use acdc_parser::{
    CompatibilityMode, FormatKind, Options,
    ast::{AttributeValueRef, BlockKind, BlockRef, InlineKind, InlineRef},
    parse_inline,
};

type Error = Box<dyn std::error::Error>;

fn shared<T: Copy + Send + Sync>(_: T) {}

#[rstest::rstest]
fn hyperlink_reads_preserve_metadata_and_content(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values("link:guide.adoc", "https://example.org", "mailto:team@example.org")] target: &str,
) -> Result<(), Error> {
    let source = format!(
        "{target}[*Label*,id=étoile中,role=\"one two\",opts=\"first,second\",title='_Tip_',window=reading,custom=kept]"
    );
    let parsed = parse_inline(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let inlines = parsed.content().inlines().collect::<Vec<_>>();
    let [inline] = inlines.as_slice() else {
        return Err("one inline".into());
    };
    macro_rules! check {
        ($node:expr) => {{
            let node = $node;
            shared(node);
            assert!(matches!(
                node.text().inlines().next().ok_or("label")?.kind(),
                InlineKind::Formatted(span) if span.kind() == FormatKind::Bold
            ));
            assert!(matches!(
                node.tooltip()
                    .ok_or("tooltip")?
                    .inlines()
                    .next()
                    .ok_or("tip")?
                    .kind(),
                InlineKind::Formatted(span) if span.kind() == FormatKind::Italic
            ));
            assert_eq!(node.window(), Some("reading"));
            assert_eq!(node.roles().iter().collect::<Vec<_>>(), ["one", "two"]);
            assert_eq!(
                node.options().iter().collect::<Vec<_>>(),
                ["first", "second"]
            );
            let id = node.id().ok_or("ID")?;
            assert_eq!(id.as_str(), "étoile中");
            let start = source.find("étoile中").ok_or("ID source")?;
            assert_eq!(
                id.location().ok_or("ID source location")?.absolute_start(),
                start
            );
            assert_eq!(
                id.location().ok_or("ID source location")?.absolute_end(),
                start + "étoile".len()
            );
            let attributes = node.attributes();
            assert_eq!(
                attributes.get("title"),
                node.tooltip().map(AttributeValueRef::Content)
            );
            assert_eq!(attributes.get("roles"), attributes.get("role"));
            assert_eq!(attributes.get("options"), attributes.get("opts"));
            assert_eq!(
                attributes.get("custom"),
                Some(AttributeValueRef::Text("kept"))
            );
            for (name, value) in attributes.iter() {
                assert_eq!(attributes.get(name), Some(value));
                assert_eq!(attributes.iter().filter(|(key, _)| *key == name).count(), 1);
            }
            shared(node.target());
        }};
    }
    let kind = inline.kind();
    if let InlineKind::Link(node) = kind {
        check!(node);
    } else if let InlineKind::UrlMacro(node) = kind {
        check!(node);
    } else if let InlineKind::Mailto(node) = kind {
        check!(node);
    } else {
        return Err("hyperlink".into());
    }
    let native = serde_json::to_value(parsed.content())?;
    let tree = native.get(0).ok_or("hyperlink JSON")?;
    assert_eq!(
        tree.pointer("/metadata/attributes/custom"),
        Some(&serde_json::json!("kept"))
    );
    assert!(tree.get("attributes").is_none());
    Ok(())
}

#[test]
fn mail_payload_remains_unencoded_and_separate_from_named_extensions() -> Result<(), Error> {
    for (source, subject, body) in [
        ("mailto:team@example.org[]", None, None),
        ("mailto:team@example.org[,\"\",\"\"]", Some(""), Some("")),
        (
            "mailto:team@example.org[Team,Hello & café,Body + text]",
            Some("Hello & café"),
            Some("Body + text"),
        ),
        (
            "mailto:team@example.org[Team,subject=extension,body=extension]",
            None,
            None,
        ),
    ] {
        let parsed = parse_inline(source, &Options::default())?;
        let inlines = parsed
            .content()
            .inlines()
            .map(InlineRef::kind)
            .collect::<Vec<_>>();
        let [InlineKind::Mailto(mail)] = inlines.as_slice() else {
            return Err("mailto".into());
        };
        assert_eq!(mail.subject(), subject);
        assert_eq!(mail.body(), body);
        let native = serde_json::to_value(parsed.content())?;
        let json = native.get(0).ok_or("mailto inline")?;
        assert_eq!(
            json.get("subject"),
            subject.map(serde_json::Value::from).as_ref()
        );
        assert_eq!(json.get("body"), body.map(serde_json::Value::from).as_ref());
        if source.contains("subject=extension") {
            assert_eq!(
                mail.attributes().get("subject"),
                Some(AttributeValueRef::Text("extension"))
            );
        }
    }
    Ok(())
}

#[test]
fn empty_link_text_keeps_automatic_display_policy() -> Result<(), Error> {
    let parsed = acdc_parser::parse(
        ":hide-uri-scheme:\n\nlink:https://example.org[title=\"\"]",
        &Options::default(),
    )?;
    let Some(BlockKind::Paragraph(paragraph)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("paragraph".into());
    };
    let InlineKind::Link(link) = paragraph
        .content()
        .inlines()
        .next()
        .ok_or("link inline")?
        .kind()
    else {
        return Err("link".into());
    };
    assert!(link.text().is_empty());
    assert!(link.hides_uri_scheme());
    assert!(link.tooltip().ok_or("empty tooltip")?.is_empty());
    Ok(())
}
