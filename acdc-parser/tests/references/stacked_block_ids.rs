use acdc_parser::{
    CompatibilityMode, Options, WarningKind,
    ast::{AnchorRef, ContentRef, InlineKind, ReferenceTargetRef},
    parse,
};

type Error = Box<dyn std::error::Error>;

#[rstest::rstest]
#[case::anchors("[[first,Earlier]]\n[[second,Selected]]\n", true)]
#[case::retained_label("[[first,Selected]]\n[[second]]\n", true)]
#[case::named_first("[id=first,reftext=\"Earlier\"]\n[[second,Selected]]\n", false)]
#[case::named_last("[[first,Earlier]]\n[id=second,reftext=\"Selected\"]\n", true)]
#[case::named_ids("[id=first]\n[id=second,reftext=\"Selected\"]\n", false)]
fn the_last_source_id_selects_the_registered_block(
    #[case] metadata: &str,
    #[case] retains_first: bool,
    #[values("Paragraph.", "== Heading\n\nBody.", "----\nCode.\n----", "* Item")] body: &str,
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let source = format!("= Document\n\n{metadata}{body}\n");
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let document = parsed.document();
    let before = serde_json::to_value(document)?;
    let block = document.blocks().next().ok_or("block")?;
    assert_eq!(
        block.metadata().id().ok_or("selected ID")?.as_str(),
        "second"
    );
    let selected = block.metadata().primary_anchor().ok_or("selected anchor")?;
    assert_eq!(selected.id(), "second");
    let location = selected.location();
    assert!(
        source
            .get(location.absolute_start()..=location.absolute_end())
            .ok_or("selected source range")?
            .contains("second")
    );
    let mut declarations: Vec<_> = block.metadata().anchors().map(AnchorRef::id).collect();
    declarations.sort_unstable();
    assert_eq!(
        declarations,
        if retains_first {
            vec!["first", "second"]
        } else {
            vec!["second"]
        }
    );
    assert!(!document.references().contains("first"));
    let reference = document
        .references()
        .get("second")
        .ok_or("selected registration")?;
    assert_eq!(reference.target(), "second");
    assert_eq!(
        label_text(reference.xreflabel().ok_or("label")?),
        "Selected"
    );
    assert_eq!(parsed.warnings(), []);
    assert_eq!(serde_json::to_value(document)?, before);
    #[cfg(feature = "asg")]
    {
        let value = acdc_parser::asg::export_document_with_profile(
            document,
            acdc_parser::asg::Profile::Acdc,
        )?;
        assert_eq!(
            value
                .pointer("/blocks/0/id")
                .and_then(serde_json::Value::as_str),
            Some("second")
        );
        assert_eq!(
            value
                .pointer("/blocks/0/anchors/0/id")
                .and_then(serde_json::Value::as_str),
            retains_first.then_some("first")
        );
        assert!(value.pointer("/blocks/0/id_location").is_some());
        assert_eq!(serde_json::to_value(document)?, before);
    }
    Ok(())
}

#[rstest::rstest]
fn duplicate_selected_ids_keep_the_first_registration(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let parsed = parse(
        "[[unused-first]]\n[[shared,First label]]\nFirst.\n\n[[unused-second]]\n[[shared,Second label]]\nSecond.\n",
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let references = parsed.document().references();
    assert!(!references.contains("unused-first"));
    assert!(!references.contains("unused-second"));
    let label = references
        .get("shared")
        .and_then(ReferenceTargetRef::xreflabel)
        .ok_or("first label")?;
    assert_eq!(label_text(label), "First label");
    assert_eq!(parsed.warnings().iter().filter(|warning| matches!(&warning.kind, WarningKind::DuplicateId { id, .. } if id == "shared")).count(), 1);
    Ok(())
}

fn label_text(label: ContentRef<'_>) -> String {
    label
        .inlines()
        .filter_map(|inline| {
            if let InlineKind::Plain(plain) = inline.kind() {
                Some(plain.text())
            } else if let InlineKind::Raw(raw) = inline.kind() {
                Some(raw.text())
            } else {
                None
            }
        })
        .collect()
}
