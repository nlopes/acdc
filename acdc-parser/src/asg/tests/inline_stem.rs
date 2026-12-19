use serde_json::json;

use crate::{
    Block, Content, Document, InlineNode, Location, Options, Stem, StemBlock, StemNotation, asg,
    parse_inline, storage::Body,
};

type Error = Box<dyn std::error::Error + Send + Sync>;

#[test]
fn prepared_empty_and_literal_formulas_share_the_block_content_policy() -> Result<(), Error> {
    for notation in [StemNotation::Asciimath, StemNotation::Latexmath] {
        for formula in ["", "$x$ *bold* {attribute} &amp; <x> α"] {
            let content = Content::new(vec![InlineNode::Stem(Stem::new(
                formula,
                notation,
                Location::default(),
            ))]);
            let value = asg::export_inlines_with_profile((&content).into(), asg::Profile::Acdc)?;
            let document = Document {
                blocks: Body::Nodes(vec![Block::DelimitedStem(StemBlock::new(
                    formula,
                    notation,
                    Location::default(),
                ))]),
                ..Document::default()
            };
            let block = asg::export_document_with_profile((&document).into(), asg::Profile::Acdc)?;
            assert_eq!(
                value.pointer("/0/inlines"),
                block.pointer("/blocks/0/inlines")
            );
            assert_eq!(
                value.pointer("/0/notation"),
                block.pointer("/blocks/0/notation")
            );
            assert!(value.pointer("/0/location").is_none());
            if !formula.is_empty() {
                assert_eq!(value.pointer("/0/inlines/0/value"), Some(&json!(formula)));
            }
        }
    }
    let parsed = parse_inline("latexmath:[$x$]", &Options::default())?;
    let value = asg::export_inlines_with_profile(parsed.content(), asg::Profile::Acdc)?;
    assert_eq!(value.pointer("/0/inlines/0/value"), Some(&json!("x")));
    Ok(())
}
