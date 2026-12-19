//! Index term collection follows tree membership. Catalog copies in references and
//! footnotes are not authored occurrences, and labels keep their prepared text.

use std::mem::take;

use crate::{
    CompatibilityMode, Document, Options,
    ast::{ContentRef, DocumentRef, InlineKind},
    parse,
};

type Error = Box<dyn std::error::Error>;

fn text(content: ContentRef<'_>) -> Result<String, Error> {
    content.inlines().try_fold(String::new(), |mut text, node| {
        let InlineKind::Plain(plain) = node.kind() else {
            return Err("expected plain label".into());
        };
        text.push_str(plain.text());
        Ok(text)
    })
}

fn labels(document: DocumentRef<'_>) -> Result<Vec<String>, Error> {
    document
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter_map(|node| {
            if let InlineKind::IndexTerm(term) = node.kind() {
                Some(text(term.catalog().term()))
            } else {
                None
            }
        })
        .collect()
}

#[rstest::rstest]
fn collection_follows_tree_membership_without_visiting_reference_or_footnote_copies(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let parsed = parse(
        "= Document ((Header))\n:label: Registered\n\n[#paragraph]\n.Title ((Caption))\nBody ((Body {label})) footnote:[((Note))].\n",
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    assert_eq!(
        labels(parsed.document())?,
        ["Header", "Caption", "Body Registered", "Note"]
    );
    let mut document = Document::from(parsed.document());
    let body = take(document.blocks.editable_nodes_mut())
        .pop()
        .ok_or("paragraph")?;
    assert_eq!(labels(DocumentRef::from(&document))?, ["Header"]);
    assert!(
        DocumentRef::from(&document)
            .references()
            .contains("paragraph")
    );
    assert_eq!(DocumentRef::from(&document).footnotes().count(), 1);
    *document.blocks.editable_nodes_mut() = vec![body.clone(), body];
    document.attributes =
        Options::from_attributes([("label", "Wrong")])?.into_document_attributes();
    assert_eq!(
        labels(DocumentRef::from(&document))?,
        [
            "Header",
            "Caption",
            "Body Registered",
            "Note",
            "Caption",
            "Body Registered",
            "Note"
        ]
    );
    Ok(())
}
