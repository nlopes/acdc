use serde_json::json;

use crate::{Block, Document, Location, Options, StemBlock, StemNotation, asg, parse};

type Error = Box<dyn std::error::Error + Send + Sync>;

#[test]
fn prepared_formula_text_and_empty_presence_are_not_reparsed() -> Result<(), Error> {
    for notation in [StemNotation::Latexmath, StemNotation::Asciimath] {
        for formula in ["", "*bold* _italic_ {word} &amp; <x> α"] {
            let document =
                Document {
                    blocks: crate::storage::Body::Nodes(vec![Block::DelimitedStem(
                        StemBlock::new(formula, notation, Location::default()),
                    )]),
                    ..Document::default()
                };
            let value = asg::export_document_with_profile((&document).into(), asg::Profile::Acdc)?;
            assert_eq!(
                value.pointer("/blocks/0/notation"),
                Some(&json!(notation.to_string()))
            );
            if formula.is_empty() {
                assert_eq!(value.pointer("/blocks/0/inlines"), Some(&json!([])));
            } else {
                assert_eq!(
                    value.pointer("/blocks/0/inlines/0/value"),
                    Some(&json!(formula))
                );
            }
            assert!(value.pointer("/blocks/0/location").is_none());
            assert!(value.pointer("/blocks/0/inlines/0/location").is_none());
        }
    }
    Ok(())
}

#[test]
fn undelimited_styles_stay_paragraphs_and_strict_notation_rejects() -> Result<(), Error> {
    for style in ["stem", "latexmath", "asciimath"] {
        let parsed = parse(&format!("[{style}]\nx+y"), &Options::default())?;
        let value = asg::export_document_with_profile(parsed.document(), asg::Profile::Acdc)?;
        assert_eq!(value.pointer("/blocks/0/name"), Some(&json!("paragraph")));
        assert_eq!(
            value.pointer("/blocks/0/metadata/attributes/style"),
            Some(&json!(style))
        );
        assert!(value.pointer("/blocks/0/notation").is_none());
        assert!(asg::export_document(parsed.document()).is_ok());
    }
    let parsed = parse("[stem]\n++++\nx+y\n++++", &Options::default())?;
    assert!(
        matches!(asg::export_document(parsed.document()), Err(asg::Error::Unsupported{path,construct:Some("STEM block"),..}) if path == "/blocks/0/notation")
    );
    let mut stem = StemBlock::new("x", StemNotation::Asciimath, Location::default());
    stem.set_delimiter("");
    let document = Document {
        blocks: crate::storage::Body::Nodes(vec![Block::DelimitedStem(stem)]),
        ..Document::default()
    };
    assert!(
        matches!(asg::export_document_with_profile((&document).into(), asg::Profile::Acdc), Err(asg::Error::Unsupported{path,..}) if path == "/blocks/0/delimiter")
    );
    Ok(())
}
