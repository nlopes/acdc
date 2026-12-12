use acdc_parser::Location;

type Error = Box<dyn std::error::Error + Send + Sync>;

#[test]
fn parsed_ids_distinguish_authored_ranges_from_generated_values() -> Result<(), Error> {
    use acdc_parser::{
        CompatibilityMode, Options, SafeMode,
        ast::{BlockKind, IdOrigin},
        parse_file,
    };
    use std::path::Path;
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/tests/anchor_provenance.adoc");
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let parsed = parse_file(
            &path,
            &Options::builder()
                .with_safe_mode(SafeMode::Unsafe)
                .with_compatibility_mode(mode)
                .build()?,
        )?;
        let before = serde_json::to_value(parsed.document())?;
        let mut found = Vec::new();
        for block in parsed.document().blocks() {
            let Some(id) = block.metadata().id() else {
                continue;
            };
            found.push(id.as_str());
            if id.origin() == IdOrigin::Generated {
                assert_eq!(id.as_str(), "_generated_title");
                assert!(id.location().is_none());
                assert!(block.location().start().line() > 0);
                assert!(block.metadata().primary_anchor().is_none());
            } else {
                let location = id.location().ok_or("authored ID location")?;
                assert!(location.start().line() > 0);
                if id.as_str() == "included-é" {
                    assert_eq!(location.start().line(), 3);
                    assert!(location.start().include_chain().is_some());
                    assert!(
                        parsed
                            .resolve_location(location)
                            .file
                            .is_some_and(|file| file.ends_with("includes/anchor_provenance.adoc"))
                    );
                }
            }
            if let BlockKind::Section(section) = block.kind() {
                assert!(section.title().is_some());
            }
        }
        assert_eq!(found, ["authored", "_generated_title", "included-é"]);
        assert_eq!(serde_json::to_value(parsed.document())?, before);
    }
    Ok(())
}

#[test]
fn only_a_fully_unset_location_is_unknown() {
    let mut partial = Location::default();
    partial.end.line = 1;
    assert!(!partial.is_unknown());
    assert!(Location::default().is_unknown());
}

#[test]
#[cfg(feature = "asg")]
fn generated_ids_have_no_token_spans() -> Result<(), Error> {
    use acdc_parser::{Options, asg, parse};
    use serde_json::json;
    let parsed = parse("== Generated\n\nBody.", &Options::default())?;
    let value = asg::export_document_with_profile(parsed.document(), asg::Profile::Acdc)?;
    assert_eq!(value.pointer("/blocks/0/id"), Some(&json!("_generated")));
    assert!(value.pointer("/blocks/0/id_location").is_none());
    assert!(value.pointer("/references/_generated/location").is_some());
    Ok(())
}
