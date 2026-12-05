//! Block export uses retained forms, content and targets without invented delimiters.
#![cfg(feature = "asg")]

use acdc_parser::{CompatibilityMode, Options, asg, parse};
use serde_json::{Value, json};

type Error = Box<dyn std::error::Error + Send + Sync>;

#[test]
fn real_delimited_blocks_preserve_names_and_delimiters() -> Result<(), Error> {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        for (source, name, delimiter, body, text) in [
            (
                "....\nLiteral\n....",
                "literal",
                "....",
                "inlines",
                "Literal",
            ),
            ("--\nText.\n--", "open", "--", "blocks/0/inlines", "Text."),
            (
                "****\nText.\n****",
                "sidebar",
                "****",
                "blocks/0/inlines",
                "Text.",
            ),
            (
                "____\nText.\n____",
                "quote",
                "____",
                "blocks/0/inlines",
                "Text.",
            ),
            (
                "++++\n<b>Raw</b>\n++++",
                "pass",
                "++++",
                "inlines",
                "<b>Raw</b>",
            ),
        ] {
            let parsed = parse(source, &options)?;
            let before = serde_json::to_value(parsed.document())?;
            let value = asg::export_document(parsed.document())?;
            assert_eq!(
                value.pointer("/blocks/0/name"),
                Some(&json!(name)),
                "{source}"
            );
            assert_eq!(value.pointer("/blocks/0/form"), Some(&json!("delimited")));
            assert_eq!(
                value.pointer("/blocks/0/delimiter"),
                Some(&json!(delimiter))
            );
            assert_eq!(
                value
                    .pointer(&format!("/blocks/0/{body}/0/value"))
                    .and_then(Value::as_str)
                    .map(str::trim_end),
                Some(text)
            );
            assert_eq!(serde_json::to_value(parsed.document())?, before);
        }
    }
    Ok(())
}

#[test]
fn paragraph_and_indented_leaf_forms_have_no_delimiters() -> Result<(), Error> {
    for (source, name, form) in [
        ("[literal]\n*Literal*", "literal", "paragraph"),
        ("  Indented literal", "literal", "indented"),
        ("[verse]\nLine one\nLine two", "verse", "paragraph"),
        ("[pass]\n<b>Raw</b>", "pass", "paragraph"),
    ] {
        let parsed = parse(source, &Options::default())?;
        let value = asg::export_document(parsed.document())?;
        assert_eq!(
            value.pointer("/blocks/0/name"),
            Some(&json!(name)),
            "{source}"
        );
        assert_eq!(
            value.pointer("/blocks/0/form"),
            Some(&json!(form)),
            "{source}"
        );
        assert!(value.pointer("/blocks/0/delimiter").is_none());
    }
    Ok(())
}

#[test]
fn toc_discrete_heading_and_breaks_use_their_schema_forms() -> Result<(), Error> {
    for (source, name, property, expected) in [
        ("toc::[]", "toc", "form", json!("macro")),
        ("[discrete]\n== *Heading*", "heading", "level", json!(1)),
        ("<<<", "break", "variant", json!("page")),
        ("'''", "break", "variant", json!("thematic")),
    ] {
        let parsed = parse(source, &Options::default())?;
        let value = asg::export_document(parsed.document())?;
        assert_eq!(
            value.pointer("/blocks/0/name"),
            Some(&json!(name)),
            "{source}"
        );
        assert_eq!(
            value.pointer(&format!("/blocks/0/{property}")),
            Some(&expected),
            "{source}"
        );
    }
    Ok(())
}

#[test]
fn nested_block_failures_keep_their_paths_and_owner() -> Result<(), Error> {
    let parsed = parse("--\nimage:photo.png[Alt]\n--", &Options::default())?;
    assert!(
        matches!(asg::export_document(parsed.document()), Err(asg::Error::Unsupported {path, construct: Some("inline image"), ..})
        if path == "/blocks/0/blocks/0/inlines/0")
    );
    Ok(())
}
