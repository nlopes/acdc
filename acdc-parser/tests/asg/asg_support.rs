//! Semantic coverage of the checked upstream subset and its omission policy.
#![cfg(feature = "asg")]

use acdc_parser::{
    CompatibilityMode, Options, asg,
    ast::{BlockKind, BlockRef},
    parse,
};
use serde_json::json;

type Error = Box<dyn std::error::Error + Send + Sync>;

#[test]
fn unsupported_block_owners_do_not_acquire_invented_forms() -> Result<(), Error> {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        for (source, owner, suffix) in [
            ("NOTE: Text.", "admonition", "form"),
            ("image::photo.png[Alt]", "block image", "alt"),
            ("====\nText.\n====", "example", "metadata/caption"),
            ("----\nText.\n----", "listing", "metadata/caption"),
            ("|===\n|Cell\n|===", "table", "inner"),
            ("[stem]\n++++\nx+y\n++++", "STEM block", "notation"),
        ] {
            let parsed = parse(source, &options)?;
            assert!(
                matches!(asg::export_document(parsed.document()), Err(asg::Error::Unsupported {
                path, construct: Some(actual), ..
            }) if path == format!("/blocks/0/{suffix}") && actual == owner),
                "{mode:?}: {owner}: {source}"
            );
        }
    }
    Ok(())
}

#[test]
fn unsupported_inline_owners_are_rejected_inside_supported_paragraphs() -> Result<(), Error> {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        for (source, owner) in [
            ("~sub~", "subscript span"),
            ("^super^", "superscript span"),
            ("\"`quote`\"", "curved quotation"),
            ("'`quote`'", "curved apostrophe"),
            ("[[target]]", "inline anchor"),
            ("icon:heart[]", "icon"),
            ("image:photo.png[Alt]", "inline image"),
            ("kbd:[Ctrl+C]", "keyboard"),
            ("btn:[Save]", "button"),
            ("menu:File[Save]", "menu"),
            ("stem:[x+y]", "STEM"),
            ("((Term))", "index term"),
            ("footnote:[Note]", "footnote"),
            ("Text +\nNext", "line break"),
        ] {
            let parsed = parse(
                &format!("= Guide\n:experimental:\n:stem:\n\nBefore {source} after."),
                &options,
            )?;
            let Some(BlockKind::Paragraph(paragraph)) =
                parsed.document().blocks().next().map(BlockRef::kind)
            else {
                return Err(format!("missing paragraph: {source}").into());
            };
            assert!(
                matches!(asg::export_inlines(paragraph.content()), Err(asg::Error::Unsupported {
                construct: Some(actual), ..
            }) if actual == owner),
                "{mode:?}: {owner}: {source}"
            );
        }
    }
    Ok(())
}

#[test]
fn source_comments_are_omitted_without_dropping_their_neighbors() -> Result<(), Error> {
    for source in [
        "// comment\n\nBefore.\n\n// another\n\nAfter.",
        "////\ncomment\n////\n\nBefore.\n\nAfter.",
    ] {
        let parsed = parse(source, &Options::default())?;
        let value = asg::export_document(parsed.document())?;
        let blocks = value
            .get("blocks")
            .and_then(serde_json::Value::as_array)
            .ok_or("blocks")?;
        assert_eq!(blocks.len(), 2);
        assert_eq!(
            blocks
                .first()
                .ok_or("first paragraph")?
                .pointer("/inlines/0/value"),
            Some(&json!("Before."))
        );
        assert_eq!(
            blocks
                .get(1)
                .ok_or("second paragraph")?
                .pointer("/inlines/0/value"),
            Some(&json!("After."))
        );
    }
    Ok(())
}

#[test]
fn styled_comment_metadata_cannot_disappear_with_source_comments() -> Result<(), Error> {
    for (source, property) in [
        (".Title\n[comment]\n--\ncomment\n--", "title"),
        ("[.review]\n[comment]\n--\ncomment\n--", "metadata/roles"),
    ] {
        let parsed = parse(source, &Options::default())?;
        assert!(
            matches!(asg::export_document(parsed.document()), Err(asg::Error::Unsupported {path, ..})
            if path == format!("/blocks/0/{property}"))
        );
    }
    Ok(())
}
