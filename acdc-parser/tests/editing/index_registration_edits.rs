//! Index-term collection visits authored occurrences once.

use acdc_parser::{
    CompatibilityMode, Location, Options, SafeMode,
    ast::{BlockRef, ContentRef, DocumentRef, IndexTermRef, InlineKind},
    edit::{Block, IndexTerm, IndexTermKind, InlineNode, Paragraph, Plain},
    parse_file,
};

type Error = Box<dyn std::error::Error>;
const MODES: [CompatibilityMode; 2] = [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft];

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

fn terms(document: DocumentRef<'_>) -> Vec<IndexTermRef<'_>> {
    document
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter_map(|node| {
            if let InlineKind::IndexTerm(term) = node.kind() {
                Some(term)
            } else {
                None
            }
        })
        .collect()
}

fn labels(document: DocumentRef<'_>) -> Result<Vec<String>, Error> {
    terms(document)
        .into_iter()
        .map(|term| text(term.catalog().term()))
        .collect()
}

#[test]
fn selected_repeated_includes_and_asciidoc_cells_keep_separate_occurrences() -> Result<(), Error> {
    for mode in MODES {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("main.adoc");
        std::fs::write(
            directory.path().join("part.adoc"),
            "((Unused))\n\n// tag::selected[]\n((Included {label}))\n// end::selected[]\n",
        )?;
        std::fs::write(
            &path,
            "= T ((Header))\n:label: First\n\ninclude::part.adoc[tag=selected]\n\n:label: Second\n\ninclude::part.adoc[tag=selected]\n\n[cols=a]\n|===\n|Cell ((Cell {label}))\n|===\n",
        )?;
        let parsed = parse_file(
            &path,
            &Options::builder()
                .with_safe_mode(SafeMode::Unsafe)
                .with_compatibility_mode(mode)
                .build()?,
        )?;
        assert_eq!(
            labels(parsed.document())?,
            ["Header", "Included First", "Included Second", "Cell Second"]
        );
    }
    Ok(())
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
