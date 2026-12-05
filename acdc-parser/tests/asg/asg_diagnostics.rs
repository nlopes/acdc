//! Strict export identifies unsupported owner properties without changing the AST.
#![cfg(feature = "asg")]

use acdc_parser::asg;

type Error = Box<dyn std::error::Error + Send + Sync>;

#[test]
fn unsupported_nested_content_keeps_its_own_source() -> Result<(), Error> {
    for mode in [
        acdc_parser::CompatibilityMode::Asciidoctor,
        acdc_parser::CompatibilityMode::Draft,
    ] {
        let source = "é *Before image:photo.png[Alt] after*.";
        let parsed = acdc_parser::parse(
            source,
            &acdc_parser::Options::builder()
                .with_compatibility_mode(mode)
                .build()?,
        )?;
        let before = serde_json::to_value(parsed.document())?;
        let Err(asg::Error::Unsupported {
            path,
            construct,
            location,
            ..
        }) = asg::export_document(parsed.document())
        else {
            return Err("wrong error category".into());
        };
        assert_eq!(path, "/blocks/0/inlines/1/inlines/1");
        assert_eq!(construct, Some("inline image"));
        let location = location.ok_or("image source")?;
        assert_eq!(
            source.get(location.absolute_start..=location.absolute_end),
            Some("image:photo.png[Alt]")
        );
        assert_eq!(serde_json::to_value(parsed.document())?, before);
    }
    Ok(())
}

#[test]
fn omitted_comments_do_not_shift_error_paths() -> Result<(), Error> {
    let parsed = acdc_parser::parse(
        "// Source comment\n\nimage::photo.png[Alt]",
        &acdc_parser::Options::default(),
    )?;
    assert!(
        matches!(asg::export_document(parsed.document()), Err(asg::Error::Unsupported {
        path, construct: Some("block image"), location: Some(_), ..
    }) if path == "/blocks/0/alt")
    );
    Ok(())
}

#[test]
fn unsupported_source_keeps_include_chains() -> Result<(), Error> {
    let directory = tempfile::tempdir()?;
    let included = directory.path().join("included.adoc");
    std::fs::write(&included, "é *Before image:photo.png[Alt] after*.\n")?;
    let source = directory.path().join("main.adoc");
    std::fs::write(&source, "include::included.adoc[]\n")?;
    let parsed = acdc_parser::parse_file(
        &source,
        &acdc_parser::Options::builder()
            .with_safe_mode(acdc_parser::SafeMode::Unsafe)
            .build()?,
    )?;
    let Err(asg::Error::Unsupported {
        construct,
        location,
        ..
    }) = asg::export_document(parsed.document())
    else {
        return Err("wrong error category".into());
    };
    assert_eq!(construct, Some("inline image"));
    let location = location.ok_or("included image location")?;
    assert_eq!(location.start.line, 1);
    assert!(
        location
            .start
            .file
            .as_ref()
            .is_some_and(|chain| chain.iter().any(|part| part.ends_with("included.adoc")))
    );
    Ok(())
}

#[test]
fn protected_document_values_have_no_invented_declaration_range() -> Result<(), Error> {
    let parsed = acdc_parser::parse(
        "= Guide\n:protected: pass:q[*Bold*]\n\nText.",
        &acdc_parser::Options::default(),
    )?;
    assert!(
        matches!(asg::export_document(parsed.document()), Err(asg::Error::Unsupported {
        path, construct: Some("document attribute"), location: None, ..
    }) if path == "/attributes/protected")
    );
    Ok(())
}
