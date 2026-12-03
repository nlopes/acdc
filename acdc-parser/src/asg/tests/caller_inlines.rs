//! Checked export of caller-built inline values that no source produces.

use serde_json::{Value, json};

use crate::{
    CharacterReferenceKind, FormatKind, FormattingForm, Location, asg,
    edit::{
        Button, CharacterReference, Content, ElementId, Formatted, InlineMetadata, InlineNode,
        MenuPath, Plain, Raw,
    },
};

type Error = Box<dyn std::error::Error + Send + Sync>;

fn export(content: &Content<'_>, profile: asg::Profile) -> Result<Value, asg::Error> {
    asg::export_inlines_with_profile(content.into(), profile)
}

fn invalid() -> Result<Content<'static>, Error> {
    Ok(Content::new(vec![InlineNode::CharacterReference(
        CharacterReference::new(CharacterReferenceKind::Numeric(0), Location::default())
            .ok_or("numeric reference")?,
    )]))
}

#[test]
fn empty_span_ids_keep_their_presence() -> Result<(), Error> {
    let mut span = Formatted::new(
        FormatKind::Bold,
        FormattingForm::Unconstrained,
        Vec::new(),
        Location::default(),
    );
    span.id = Some(Box::new(ElementId::new("", Location::default())));
    let value = export(
        &Content::new(vec![InlineNode::Formatted(span)]),
        asg::Profile::Acdc,
    )?;
    assert_eq!(value.pointer("/0/id"), Some(&json!("")));
    assert_eq!(value.pointer("/0/form"), Some(&json!("unconstrained")));
    Ok(())
}

#[test]
fn empty_passthrough_roles_have_no_mapping() {
    let mut raw = Raw::new("text", Vec::new(), Location::default());
    raw.metadata = Some(Box::new(InlineMetadata {
        roles: Vec::new().into(),
        id: None,
    }));
    let content = Content::new(vec![InlineNode::Raw(raw)]);
    for profile in [asg::Profile::Upstream, asg::Profile::Acdc] {
        assert!(
            matches!(export(&content, profile), Err(asg::Error::Unsupported { path, .. }) if path == "/0/metadata/roles")
        );
    }
}

#[test]
fn nested_label_errors_keep_their_owners() -> Result<(), Error> {
    let plain = Content::new(vec![InlineNode::Plain(Plain::new(
        "File",
        Location::default(),
    ))]);
    for (value, path) in [
        (
            InlineNode::Button(Button::new(invalid()?, Location::default())),
            "/0/inlines/0",
        ),
        (
            InlineNode::MenuPath(MenuPath::new(invalid()?, Vec::new(), Location::default())),
            "/0/target/0",
        ),
        (
            InlineNode::MenuPath(MenuPath::new(plain, vec![invalid()?], Location::default())),
            "/0/items/0/0",
        ),
    ] {
        let content = Content::new(vec![value]);
        assert!(
            matches!(export(&content, asg::Profile::Acdc), Err(asg::Error::Unsupported { path: actual, .. }) if actual == path)
        );
    }
    Ok(())
}
