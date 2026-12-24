use acdc_parser::{
    CompatibilityMode, DocumentAttributeAssignment, DocumentAttributeValue, DocumentAttributes,
    FormatKind, Options, SafeMode,
    ast::{AttributeValueRef, BlockKind, ContentRef, DocumentRef, InlineKind},
    parse, parse_file,
};

type Error = Box<dyn std::error::Error>;

fn text(content: ContentRef<'_>) -> Result<String, Error> {
    let mut result = String::new();
    for inline in content.inlines() {
        if let InlineKind::Plain(node) = inline.kind() {
            result.push_str(node.text());
        } else if let InlineKind::Formatted(node) = inline.kind()
            && node.kind() == FormatKind::Bold
        {
            result.push_str(&text(node.content())?);
        } else if let InlineKind::Raw(node) = inline.kind() {
            result.push_str(node.text());
        } else {
            return Err("unexpected test content".into());
        }
    }
    Ok(result)
}

#[rstest::rstest]
fn header_reads_keep_title_subtitle_authors_and_revision_values(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let parsed = parse(
        "[#book.role,options=custom]\n= Main: *Subtitle*\nÉlodie Marie Durand <elodie@example.org>; José García\nv2.5, 2026-10-29: Reviewed\n\nBody.\n",
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let before = serde_json::to_value(parsed.document())?;
    let document: DocumentRef<'_> = parsed.document();
    let header = document.header().ok_or("header")?;
    assert_eq!(text(header.title().ok_or("title")?)?, "Main");
    assert_eq!(header.title(), document.title());
    assert_eq!(text(header.subtitle().ok_or("subtitle")?)?, "Subtitle");
    assert_eq!(header.id().ok_or("id")?.as_str(), "book");
    assert!(header.roles().contains("role"));
    assert!(header.options().contains("custom"));
    assert_eq!(
        header.attributes().get("title"),
        header.title().map(AttributeValueRef::Content)
    );
    let mut authors = header.authors();
    let first = authors.next().ok_or("first author")?;
    assert_eq!(first.first_name(), "Élodie");
    assert_eq!(first.middle_name(), Some("Marie"));
    assert_eq!(first.last_name(), "Durand");
    assert_eq!(first.initials(), "ÉMD");
    assert_eq!(first.email(), Some("elodie@example.org"));
    let second = authors.next().ok_or("second author")?;
    assert_eq!(second.first_name(), "José");
    assert_eq!(second.middle_name(), None);
    assert_eq!(second.email(), None);
    assert!(authors.next().is_none());
    for (name, expected) in [
        ("revnumber", "2.5"),
        ("revdate", "2026-10-29"),
        ("revremark", "Reviewed"),
    ] {
        assert_eq!(
            document
                .attributes()
                .get(name)
                .and_then(DocumentAttributeValue::text),
            Some(expected)
        );
    }
    assert_eq!(serde_json::to_value(parsed.document())?, before);
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn document_values_keep_defaults_explicit_unsets_and_their_own_namespace(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let parsed = parse(
        ":flag:\n:removed!:\n:role: single\n:roles: plural\n:options: document options\n\nText.\n",
        &Options::builder()
            .with_compatibility_mode(mode)
            .with_attribute("max-include-depth", "064")
            .with_attribute("empty", "")
            .build()?,
    )?;
    let attributes = parsed.document().attributes();
    assert!(attributes.get("flag").ok_or("flag")?.is_presence());
    assert!(matches!(
        attributes.assignment("removed"),
        Some(DocumentAttributeAssignment::Unset)
    ));
    assert!(attributes.is_explicit("removed"));
    assert!(!attributes.contains("removed"));
    assert!(attributes.assignment("missing").is_none());
    assert!(attributes.contains("figure-caption"));
    assert!(!attributes.is_explicit("figure-caption"));
    assert_eq!(
        attributes
            .get("role")
            .and_then(DocumentAttributeValue::text),
        Some("single")
    );
    assert_eq!(
        attributes
            .get("roles")
            .and_then(DocumentAttributeValue::text),
        Some("plural")
    );
    assert!(attributes.get("opts").is_none());
    assert_eq!(
        attributes
            .get("options")
            .and_then(DocumentAttributeValue::text),
        Some("document options")
    );
    assert_eq!(
        attributes
            .get("empty")
            .and_then(DocumentAttributeValue::as_str),
        Some("")
    );
    let depth = attributes.get("max-include-depth").ok_or("depth")?;
    assert_eq!(depth.as_integer(), Some(64));
    assert_eq!(depth.as_str(), None);
    assert_eq!(depth.text(), Some("064"));
    let mut written = String::new();
    depth.write_text(&mut written)?;
    assert_eq!(written, "064");
    assert!(!attributes.is_empty());
    for (name, value) in attributes.iter() {
        assert_eq!(attributes.get(name), Some(value));
    }
    assert!(!attributes.iter().any(|(name, _)| name == "removed"));
    assert!(
        attributes
            .assignments()
            .any(|(name, value)| name == "removed"
                && matches!(value, DocumentAttributeAssignment::Unset))
    );
    Ok(())
}

#[rstest::rstest]
fn home_and_ordinary_attributes_follow_caller_precedence(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values(SafeMode::Unsafe, SafeMode::Safe, SafeMode::Server, SafeMode::Secure)] safe: SafeMode,
) -> Result<(), Error> {
    let builder = Options::builder()
        .with_safe_mode(safe)
        .with_compatibility_mode(mode)
        .with_default_attribute("state", "default");
    let baseline = parse("{user-home}", &builder.clone().build()?)?;
    let home = baseline
        .document()
        .attributes()
        .get("user-home")
        .and_then(DocumentAttributeValue::text)
        .ok_or("missing home")?;
    for (options, [header, unset, body]) in [
        (builder.clone(), [home; 3]),
        (builder.clone().with_attribute("user-home", ()), [home; 3]),
        (
            builder.clone().with_default_attribute("user-home", false),
            [home; 3],
        ),
        (
            builder.clone().with_default_attribute("user-home", "soft"),
            ["document", "{user-home}", "body"],
        ),
        (
            builder.clone().with_attribute("user-home", "locked"),
            ["locked"; 3],
        ),
    ] {
        let parsed = parse(
            concat!(
                "= T\n:user-home: document\n:state: header\n\n{user-home} {state}\n\n",
                ":user-home!:\n:state!:\n\n{user-home} {state}\n\n",
                ":user-home: body\n:state: body\n\n{user-home} {state}",
            ),
            &options.build()?,
        )?;
        let document = parsed.document();
        let attributes = document.attributes();
        assert_eq!(
            attributes
                .get("user-home")
                .and_then(DocumentAttributeValue::text),
            Some(header)
        );
        assert_eq!(
            attributes
                .get("state")
                .and_then(DocumentAttributeValue::text),
            Some("header")
        );
        let paragraphs = document
            .blocks()
            .filter_map(|block| {
                if let BlockKind::Paragraph(p) = block.kind() {
                    Some(text(p.content()))
                } else {
                    None
                }
            })
            .collect::<Result<Vec<_>, _>>()?;
        assert_eq!(
            paragraphs,
            [
                format!("{header} header"),
                format!("{unset} {{state}}"),
                format!("{body} body")
            ]
        );
    }
    Ok(())
}

#[rstest::rstest]
fn snapshot_keeps_a_document_unset_of_user_home(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values(SafeMode::Unsafe, SafeMode::Safe, SafeMode::Server, SafeMode::Secure)] safe: SafeMode,
    #[values(false, true)] conceal: bool,
) -> Result<(), Error> {
    let builder = Options::builder()
        .with_compatibility_mode(mode)
        .with_safe_mode(safe)
        .with_conceal_paths(conceal);
    let first = parse(
        "= First\n:user-home!:\n\nText",
        &builder
            .clone()
            .with_default_attribute("user-home", "soft")
            .build()?,
    )?;
    let snapshot = DocumentAttributes::from(first.document().attributes());
    let options = builder.build_with_document_attributes(snapshot);
    let second = parse(
        "= Second\n\n{user-home}\n\n:user-home: later\n\n{user-home}",
        &options,
    )?;
    let header = second.document().attributes();
    assert!(header.has_document_assignment("user-home"));
    assert!(matches!(
        header.assignment("user-home"),
        Some(DocumentAttributeAssignment::Unset)
    ));
    assert!(header.get("user-home").is_none());
    let paragraphs = second
        .document()
        .blocks()
        .filter_map(|block| {
            if let BlockKind::Paragraph(p) = block.kind() {
                Some(text(p.content()))
            } else {
                None
            }
        })
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(paragraphs, ["{user-home}", "later"]);

    let reset = parse("= Third\n:user-home: header\n\nText", &options)?;
    assert_eq!(
        reset
            .document()
            .attributes()
            .get("user-home")
            .and_then(DocumentAttributeValue::text),
        Some("header")
    );
    Ok(())
}

#[rstest::rstest]
fn snapshots_stay_fixed_while_accepted_body_assignments_replay_in_order(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let parsed = parse(
        "= T\n:state: header\n\nBefore.\n\n:locked: rejected\n:state: body\n\nAfter.\n\n:state!:\n\nUnset.\n",
        &Options::builder()
            .with_compatibility_mode(mode)
            .with_attribute("locked", "caller")
            .build()?,
    )?;
    let document = parsed.document();
    let attributes = document.attributes();
    let mut active = attributes.get("state");
    let mut paragraphs = Vec::new();
    let mut events = Vec::new();
    for block in document.blocks() {
        if let BlockKind::DocumentAttribute(event) = block.kind() {
            assert_eq!(event.name(), "state");
            active = event.assignment().value();
            events.push(event.location().start().line());
        } else if let BlockKind::Paragraph(_) = block.kind() {
            paragraphs.push(active.and_then(DocumentAttributeValue::text));
        } else {
            return Err("unexpected body block".into());
        }
    }
    assert_eq!(paragraphs, [Some("header"), Some("body"), None]);
    assert_eq!(events, [7, 11]);
    assert_eq!(
        attributes
            .get("state")
            .and_then(DocumentAttributeValue::text),
        Some("header")
    );
    assert_eq!(
        attributes
            .get("locked")
            .and_then(DocumentAttributeValue::text),
        Some("caller")
    );
    Ok(())
}

#[rstest::rstest]
fn included_assignments_keep_authored_unicode_coordinates(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let directory = tempfile::tempdir()?;
    let main = directory.path().join("main.adoc");
    let include = directory.path().join("body.adoc");
    std::fs::write(&main, "= T\n:enabled:\n\ninclude::body.adoc[]\n")?;
    std::fs::write(
        &include,
        "ifdef::enabled[]\n:value: café\n\n{value}\nendif::[]\n",
    )?;
    let parsed = parse_file(
        &main,
        &Options::builder()
            .with_compatibility_mode(mode)
            .with_default_attribute("enabled", true)
            .with_safe_mode(SafeMode::Unsafe)
            .build()?,
    )?;
    let mut blocks = parsed.document().blocks();
    let BlockKind::DocumentAttribute(event) = blocks.next().ok_or("event")?.kind() else {
        return Err("attribute event".into());
    };
    assert_eq!(event.name(), "value");
    assert_eq!(
        event
            .assignment()
            .value()
            .and_then(DocumentAttributeValue::text),
        Some("café")
    );
    let location = parsed.resolve_location(event.location());
    assert_eq!(location.file, Some(include));
    assert_eq!(
        (location.location.start.line, location.location.start.column),
        (2, 1)
    );
    let BlockKind::Paragraph(paragraph) = blocks.next().ok_or("paragraph")?.kind() else {
        return Err("paragraph".into());
    };
    assert_eq!(text(paragraph.content())?, "café");
    assert!(blocks.next().is_none());
    Ok(())
}

#[test]
fn headers_keep_optional_content_and_shared_authors() -> Result<(), Error> {
    fn shared<T: Copy + Send + Sync>(_: T) {}
    let parsed = parse("= Main: Sub\nAda Lovelace\n\nBody.", &Options::default())?;
    let header = parsed.document().header().ok_or("header")?;
    assert_eq!(text(header.title().ok_or("title")?)?, "Main");
    assert_eq!(text(header.subtitle().ok_or("subtitle")?)?, "Sub");
    assert_eq!(
        header.authors().next().ok_or("author")?.last_name(),
        "Lovelace"
    );
    shared(header);
    std::thread::scope(|scope| {
        let authors = header.authors();
        scope.spawn(move || assert_eq!(authors.count(), 1));
    });
    let parsed = parse("= Title\n\nBody.", &Options::default())?;
    assert!(
        parsed
            .document()
            .header()
            .ok_or("header")?
            .subtitle()
            .is_none()
    );
    let parsed = parse(
        "= {empty}: {empty}\nAda Lovelace\n\nBody.",
        &Options::default(),
    )?;
    let header = parsed.document().header().ok_or("header")?;
    assert!(header.title().ok_or("empty title")?.is_empty());
    assert!(header.subtitle().ok_or("empty subtitle")?.is_empty());
    let empty = parse("", &Options::default())?;
    let document = empty.document();
    assert!(document.header().is_none());
    let attributes = document.attributes();
    shared(attributes);
    std::thread::scope(|scope| {
        let values = attributes.iter();
        scope.spawn(move || assert!(values.count() > 0));
    });
    Ok(())
}
