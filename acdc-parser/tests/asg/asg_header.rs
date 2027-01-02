#![cfg(feature = "asg")]
use acdc_parser::{CompatibilityMode, Options, asg, parse, parse_file};
use serde_json::{Value, json};
use std::{fs, path::Path};
type Error = Box<dyn std::error::Error + Send + Sync>;
#[test]
fn header_fields_remain_separate_and_references_are_reconstructible() -> Result<(), Error> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/asg/header.adoc");
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let parsed = parse_file(
            &source,
            &Options::builder().with_compatibility_mode(mode).build()?,
        )?;
        let before = serde_json::to_value(parsed.document())?;
        let value = asg::export_document_with_profile(parsed.document(), asg::Profile::Acdc)?;
        let expected: Value =
            serde_json::from_str(&fs::read_to_string(source.with_extension("json"))?)?;
        assert_eq!(value, expected, "{mode:?}");
        assert_eq!(serde_json::to_value(parsed.document())?, before);
        for (path, expected) in [
            ("/header/id", json!("guide")),
            ("/header/title/1/variant", json!("strong")),
            ("/header/subtitle/1/variant", json!("emphasis")),
            ("/header/reftext/1/variant", json!("strong")),
            ("/header/metadata/roles", json!(["notice"])),
            ("/header/metadata/options", json!(["compact"])),
            ("/header/metadata/attributes/custom", json!("kept")),
            ("/attributes/audience", json!("readers")),
            ("/blocks/1/assignment/value", json!("authors")),
            ("/header/authors/0/firstname", json!("Ada")),
        ] {
            assert_eq!(value.pointer(path), Some(&expected), "{path}");
        }
    }
    Ok(())
}

#[test]
fn plain_caller_revision_fields_remain_exportable() -> Result<(), Error> {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder()
            .with_compatibility_mode(mode)
            .with_attribute("stamp", "2026")
            .build()?;
        let parsed = parse(
            ":alias: {stamp}\n= Title\nJane Doe\nv1, {stamp}: Released {alias}\n\nBody.",
            &options,
        )?;
        for profile in [asg::Profile::Upstream, asg::Profile::Acdc] {
            let graph = asg::export_document_with_profile(parsed.document(), profile)?;
            assert_eq!(graph.pointer("/attributes/revdate"), Some(&json!("2026")));
            assert_eq!(
                graph.pointer("/attributes/revremark"),
                Some(&json!("Released 2026"))
            );
        }
    }
    Ok(())
}

#[test]
fn plain_aliases_export_as_scalars_but_passthroughs_stay_protected() -> Result<(), Error> {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder()
            .with_compatibility_mode(mode)
            .with_attribute("caller", "<em>OK</em>")
            .build()?;
        let parsed = parse(
            ":shortcut: {lt}\n:key: {shortcut}Enter{gt} {amp} {caller}\n= T\nJane Doe\nv1, D: {shortcut}K{gt} & <Key>\n\n{shortcut}\n\n{revremark}",
            &options,
        )?;
        let protected = parse(":shortcut: pass:[<]\n\nHi", &options)?;
        for profile in [asg::Profile::Upstream, asg::Profile::Acdc] {
            let graph = asg::export_document_with_profile(parsed.document(), profile)?;
            assert_eq!(graph.pointer("/attributes/shortcut"), Some(&json!("<")));
            assert_eq!(
                graph.pointer("/attributes/key"),
                Some(&json!("<Enter> & <em>OK</em>"))
            );
            assert_eq!(
                graph.pointer("/attributes/revremark"),
                Some(&json!("<K> & <Key>"))
            );
            for (block, raw, text) in [(0, "<", ""), (1, "<K>", " & <Key>")] {
                let (first, rest) = graph
                    .pointer(&format!("/blocks/{block}/inlines"))
                    .and_then(Value::as_array)
                    .and_then(|nodes| nodes.split_first())
                    .ok_or("missing expanded text")?;
                assert_eq!(first.get("name"), Some(&json!("raw")));
                assert_eq!(first.get("value"), Some(&json!(raw)));
                let mut suffix = String::new();
                for node in rest {
                    assert_eq!(node.get("name"), Some(&json!("text")));
                    suffix.push_str(node.get("value").and_then(Value::as_str).ok_or("text")?);
                }
                assert_eq!(suffix, text);
            }
            assert!(matches!(
                asg::export_document_with_profile(protected.document(), profile),
                Err(asg::Error::Unsupported { path, .. }) if path == "/attributes/shortcut"
            ));
        }
    }
    Ok(())
}

#[test]
fn aliases_and_revisions_keep_authored_characters_out_of_raw_tags() -> Result<(), Error> {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        let parsed = parse(
            ":x: {lt} <Enter> {gt}\n= T\nJane Doe\nv1, D: {lt} <Enter> {gt}\n\n{x}\n\n{revremark}",
            &options,
        )?;
        for profile in [asg::Profile::Upstream, asg::Profile::Acdc] {
            let graph = asg::export_document_with_profile(parsed.document(), profile)?;
            for block in [0, 1] {
                let nodes = graph
                    .pointer(&format!("/blocks/{block}/inlines"))
                    .and_then(Value::as_array)
                    .ok_or("missing expanded text")?;
                let mut authored = String::new();
                let mut raw = Vec::new();
                for node in nodes {
                    let value = node.get("value").and_then(Value::as_str).ok_or("value")?;
                    match node.get("name").and_then(Value::as_str) {
                        Some("text") => authored.push_str(value),
                        Some("raw") => raw.push(value),
                        _ => return Err(format!("unexpected inline {node}").into()),
                    }
                }
                assert_eq!(authored, " <Enter> ");
                assert_eq!(raw, ["<", ">"]);
            }
        }
    }
    Ok(())
}

#[test]
fn raw_tags_after_escaped_characters_stay_intact() -> Result<(), Error> {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        for (value, expected) in [
            ("{lt}!-- x <test> {lt}!-- OK --{gt}", "<!-- OK -->"),
            (
                "{lt}![CDATA[ x & {lt}![CDATA[{lt}K{gt}]]{gt}",
                "<![CDATA[<K>]]>",
            ),
            (
                r#"{lt} <K> {lt}k title="a {gt} b"{gt}"#,
                r#"<k title="a > b">"#,
            ),
        ] {
            let source = format!(":v: {value}\n\n[subs=\"attributes\"]\n{{v}}");
            let parsed = parse(&source, &options)?;
            for profile in [asg::Profile::Upstream, asg::Profile::Acdc] {
                let graph = asg::export_document_with_profile(parsed.document(), profile)?;
                let last = graph
                    .pointer("/blocks/0/inlines")
                    .and_then(Value::as_array)
                    .and_then(|nodes| nodes.last())
                    .ok_or("missing expanded text")?;
                assert_eq!(last.get("name"), Some(&json!("raw")));
                assert_eq!(last.get("value"), Some(&json!(expected)));
            }
        }
    }
    Ok(())
}

#[test]
fn header_extension_is_closed_and_keeps_content_arrays() -> Result<(), Error> {
    let schema: Value = serde_json::from_str(include_str!("../../schemas/asg/acdc-v1.json"))?;
    let validator = jsonschema::validator_for(&schema)?;
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/asg/header.adoc");
    let parsed = parse_file(&source, &Options::default())?;
    let valid = asg::export_document_with_profile(parsed.document(), asg::Profile::Acdc)?;
    assert!(validator.is_valid(&valid));
    for (field, value) in [
        ("subtitle", json!("flattened")),
        ("reftext", json!("flattened")),
        ("unknown", json!(true)),
        ("metadata", json!({"unknown":true})),
        ("id", json!(7)),
    ] {
        let mut invalid = valid.clone();
        invalid
            .get_mut("header")
            .and_then(Value::as_object_mut)
            .ok_or("header")?
            .insert(field.into(), value);
        assert!(!validator.is_valid(&invalid), "{field}");
    }
    Ok(())
}
