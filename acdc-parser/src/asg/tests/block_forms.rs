use std::error::Error as StdError;

use serde_json::json;

use crate::{
    Admonition, AdmonitionForm, AdmonitionVariant, Block, Document, Location, Options,
    asg::{Error as AsgError, Profile, export_document_with_profile},
    parse,
    storage::Body,
};

type Error = Box<dyn StdError + Send + Sync>;

#[test]
fn unknown_forms_and_nested_unsupported_content_remain_explicit_errors() -> Result<(), Error> {
    for form in [
        AdmonitionForm::Delimited(""),
        AdmonitionForm::Delimited(">"),
        AdmonitionForm::Delimited("\""),
    ] {
        let owner = Admonition::new(
            AdmonitionVariant::Tip,
            form,
            Vec::new(),
            Location::default(),
        );
        let document = Document {
            blocks: Body::Nodes(vec![Block::Admonition(owner)]),
            ..Document::default()
        };
        for profile in [Profile::Upstream, Profile::Acdc] {
            assert!(
                matches!(export_document_with_profile((&document).into(), profile), Err(AsgError::Unsupported {path, construct:Some("admonition"), ..}) if path == "/blocks/0/delimiter")
            );
        }
    }
    for (source, path) in [
        (
            "[TIP]\n====\nicon:heart[]\n====",
            "/blocks/0/blocks/0/inlines/0",
        ),
        ("[sidebar]\nicon:heart[]", "/blocks/0/inlines/0"),
        ("> icon:heart[]", "/blocks/0/blocks/0/inlines/0"),
    ] {
        let parsed = parse(source, &Options::default())?;
        let value = export_document_with_profile(parsed.document(), Profile::Acdc)?;
        assert_eq!(
            value.pointer(&format!("{path}/target")),
            Some(&json!("heart"))
        );
    }
    Ok(())
}
