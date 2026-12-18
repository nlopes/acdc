use serde_json::json;

use crate::{
    Block, Document, InlineNode, Location, Options, Paragraph, Plain, Substitution, SubstitutionOp,
    SubstitutionSpec, asg, parse,
};

type Error = Box<dyn std::error::Error + Send + Sync>;

#[test]
fn typed_and_source_settings_share_the_same_output_semantics() -> Result<(), Error> {
    for spec in [
        SubstitutionSpec::Explicit(Vec::new()),
        SubstitutionSpec::Modifiers(vec![SubstitutionOp::Remove(Substitution::SpecialChars)]),
        SubstitutionSpec::Source(vec!["none".into()]),
    ] {
        let mut paragraph = Paragraph::new(
            vec![InlineNode::Plain(Plain::new(
                "*prepared* <em>raw</em>",
                Location::default(),
            ))],
            Location::default(),
        );
        paragraph.metadata_mut().substitutions = Some(spec);
        let document = Document {
            blocks: crate::storage::Body::Nodes(vec![Block::Paragraph(paragraph)]),
            ..Document::default()
        };
        let value = asg::export_document((&document).into())?;
        assert_eq!(
            value.pointer("/blocks/0/inlines/0/name"),
            Some(&json!("raw"))
        );
        assert_eq!(
            value.pointer("/blocks/0/inlines/0/value"),
            Some(&json!("*prepared* <em>raw</em>"))
        );
    }
    let parsed = parse("[subs=none]\n....\n<em>raw</em>\n....", &Options::default())?;
    let value = asg::export_document(parsed.document())?;
    assert_eq!(value.pointer("/blocks/0/name"), Some(&json!("literal")));
    assert_eq!(value.pointer("/blocks/0/form"), Some(&json!("delimited")));
    assert_eq!(value.pointer("/blocks/0/delimiter"), Some(&json!("....")));
    assert_eq!(
        value.pointer("/blocks/0/inlines/0/name"),
        Some(&json!("raw"))
    );
    Ok(())
}
