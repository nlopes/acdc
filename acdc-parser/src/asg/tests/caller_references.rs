//! Checked export of caller-built references that no source produces.

use crate::{
    AttributeValue, Content, CrossReference, InlineNode, Link, Location, Source, XrefStyle, asg,
};

type Error = Box<dyn std::error::Error + Send + Sync>;

fn export(node: InlineNode<'_>) -> Result<serde_json::Value, asg::Error> {
    asg::export_inlines((&Content::new(vec![node])).into())
}

#[test]
fn unsupported_attribute_paths_escape_pointer_characters() -> Result<(), Error> {
    let mut link = Link::new(Source::name("target"), Location::default());
    link.set_attribute("custom/~".into(), AttributeValue::Bool(false))?;
    assert!(
        matches!(export(InlineNode::Link(Box::new(link))), Err(asg::Error::Unsupported { path, .. })
        if path == "/0/metadata/attributes/custom~1~0")
    );
    Ok(())
}

#[test]
fn target_classification_cannot_be_silently_changed() {
    let mut xref = CrossReference::new("file.adoc", Location::default());
    xref.set_target_is_local(true);
    xref.set_xrefstyle(XrefStyle::Default);
    assert!(
        matches!(export(InlineNode::CrossReference(Box::new(xref))), Err(asg::Error::Unsupported { path, .. })
        if path == "/0/target_is_local")
    );
}

#[cfg(unix)]
#[test]
fn non_utf8_reference_targets_are_not_lossily_stringified() {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt, path::PathBuf};

    let source = Source::Path(PathBuf::from(OsString::from_vec(vec![b'x', 0xff])));
    let link = Link::new(source, Location::default());
    assert!(
        matches!(export(InlineNode::Link(Box::new(link))), Err(asg::Error::Unsupported { path, .. })
        if path == "/0/target")
    );
}
