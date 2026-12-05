//! An index term kept only in another term's catalog is not an authored occurrence.

use crate::{
    Block, IndexTerm, IndexTermKind, InlineNode, Location, Paragraph, Plain,
    ast::{BlockRef, ContentRef, InlineKind},
};

type Error = Box<dyn std::error::Error>;

fn nodes(text: &'static str) -> Vec<InlineNode<'static>> {
    vec![InlineNode::Plain(Plain::new(text, Location::default()))]
}

fn text(content: ContentRef<'_>) -> Result<String, Error> {
    content.inlines().try_fold(String::new(), |mut text, node| {
        let InlineKind::Plain(plain) = node.kind() else {
            return Err("expected plain label".into());
        };
        text.push_str(plain.text());
        Ok(text)
    })
}

#[test]
fn an_index_term_kept_only_in_a_catalog_is_not_an_authored_occurrence() -> Result<(), Error> {
    let inner = IndexTerm::new(
        IndexTermKind::Flow(nodes("Inner").into()),
        Location::default(),
    );
    let mut outer = IndexTerm::new(
        IndexTermKind::Flow(vec![InlineNode::IndexTerm(Box::new(inner))].into()),
        Location::default(),
    );
    outer.replace_kind(IndexTermKind::Flow(nodes("Displayed").into()));
    let block = Block::Paragraph(Paragraph::new(
        vec![InlineNode::IndexTerm(Box::new(outer))],
        Location::default(),
    ));
    let occurrences: Vec<_> = BlockRef::from(&block)
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter_map(|node| {
            if let InlineKind::IndexTerm(term) = node.kind() {
                Some(term)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(occurrences.len(), 1);
    let outer = occurrences.first().ok_or("outer")?;
    assert_eq!(text(outer.term())?, "Displayed");
    assert!(matches!(
        outer
            .catalog()
            .term()
            .inlines()
            .next()
            .ok_or("catalog child")?
            .kind(),
        InlineKind::IndexTerm(_)
    ));
    Ok(())
}
