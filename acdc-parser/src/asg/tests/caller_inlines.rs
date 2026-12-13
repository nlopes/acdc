//! Checked export of caller-built inline values that no source produces.

use serde_json::{Value, json};

use crate::{
    Button, CharacterReference, CharacterReferenceKind, Content, ElementId, FormatKind, Formatted,
    FormattingForm, IndexTerm, IndexTermKind, IndexTermRelationship, InlineMetadata, InlineNode,
    KeyboardShortcut, Location, MenuPath, Plain, Raw, Substitution, asg,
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
    span.set_id(Some(ElementId::new("", Location::default())));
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
    let content = Content::new(vec![InlineNode::raw(raw)]);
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
            InlineNode::MenuPath(Box::new(MenuPath::new(
                invalid()?,
                Vec::new(),
                Location::default(),
            ))),
            "/0/target/0",
        ),
        (
            InlineNode::MenuPath(Box::new(MenuPath::new(
                plain.clone(),
                vec![invalid()?],
                Location::default(),
            ))),
            "/0/items/0/0",
        ),
        (
            InlineNode::KeyboardShortcut(KeyboardShortcut::new(
                vec![plain, invalid()?],
                Location::default(),
            )),
            "/0/keys/1/0",
        ),
    ] {
        let content = Content::new(vec![value]);
        assert!(
            matches!(export(&content, asg::Profile::Acdc), Err(asg::Error::Unsupported { path: actual, .. }) if actual == path)
        );
    }
    Ok(())
}

#[test]
fn blank_span_roles_preserve_generic_highlights() -> Result<(), Error> {
    for role in ["", " \t"] {
        let mut span = Formatted::new(
            FormatKind::Highlight,
            FormattingForm::Constrained,
            Vec::new(),
            Location::default(),
        );
        span.replace_role(role);
        let content = Content::new(vec![InlineNode::Formatted(span)]);
        let value = export(&content, asg::Profile::Acdc)?;
        assert_eq!(
            value.pointer("/0/variant"),
            Some(&json!("generic")),
            "{role:?}"
        );
        assert_eq!(
            value.pointer("/0/metadata/roles"),
            Some(&json!([])),
            "{role:?}"
        );
        assert!(value.pointer("/0/metadata/options").is_none(), "{role:?}");
        assert!(
            export(&content, asg::Profile::Upstream).is_err(),
            "{role:?}"
        );
    }
    Ok(())
}

#[test]
fn asg_does_not_run_pending_passthrough_operations() {
    let content = Content::new(vec![InlineNode::raw(Raw::new(
        "{missing}",
        vec![Substitution::Attributes],
        Location::default(),
    ))]);
    assert!(
        matches!(export(&content, asg::Profile::Upstream), Err(asg::Error::Unsupported { path, .. }) if path == "/0/substitutions")
    );
}

#[test]
fn asg_preserves_endpoint_include_chains_and_unicode_columns() -> Result<(), Error> {
    let mut source = Location::default();
    source.start.line = 2;
    source.start.column = 3;
    source.end.line = 7;
    source.end.column = 9;
    source.start.file = Some(vec!["outer.adoc".into(), "α.adoc".into()].into());
    source.end.file = Some(vec!["end.adoc".into()].into());
    let text = |location| {
        Content::new(vec![InlineNode::Plain(
            Plain::new("α", location).with_escaped(true),
        )])
    };
    let value = export(&text(source.clone()), asg::Profile::Upstream)?;
    assert_eq!(
        value.pointer("/0/location/0/file"),
        Some(&json!(["outer.adoc", "α.adoc"]))
    );
    assert_eq!(
        value.pointer("/0/location/1/file"),
        Some(&json!(["end.adoc"]))
    );
    assert_eq!(value.pointer("/0/location/0/col"), Some(&json!(3)));
    source.start.file = Some(Vec::new().into());
    assert!(matches!(
        export(&text(source), asg::Profile::Upstream),
        Err(asg::Error::InvalidLocation { .. })
    ));
    Ok(())
}

#[test]
fn absent_and_empty_hierarchy_and_relationship_targets_remain_distinct() -> Result<(), Error> {
    let mut term = IndexTerm::new(
        IndexTermKind::Concealed {
            term: Vec::new().into(),
            secondary: None,
            tertiary: Some(Vec::new().into()),
        },
        Location::default(),
    );
    term.replace_relationship(Some(IndexTermRelationship::SeeAlso {
        targets: vec![Vec::new().into()],
    }));
    let content = Content::new(vec![InlineNode::IndexTerm(Box::new(term))]);
    let value = export(&content, asg::Profile::Acdc)?;
    assert_eq!(value.pointer("/0/term"), Some(&json!([])));
    assert!(value.pointer("/0/secondary").is_none());
    assert_eq!(value.pointer("/0/tertiary"), Some(&json!([])));
    assert_eq!(value.pointer("/0/relationship/targets"), Some(&json!([[]])));
    Ok(())
}

#[test]
fn empty_span_roles_stay_distinct_from_absence() -> Result<(), Error> {
    let mut span = Formatted::new(
        FormatKind::Bold,
        FormattingForm::Constrained,
        Vec::new(),
        Location::default(),
    );
    span.replace_role("");
    let content = Content::new(vec![InlineNode::Formatted(span)]);
    let value = export(&content, asg::Profile::Acdc)?;
    assert_eq!(value.pointer("/0/metadata/roles"), Some(&json!([])));
    assert!(
        matches!(export(&content, asg::Profile::Upstream), Err(asg::Error::Unsupported { path, .. }) if path == "/0/role")
    );
    Ok(())
}
