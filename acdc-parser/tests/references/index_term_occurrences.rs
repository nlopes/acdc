//! Index-term collection visits authored occurrences once.

use acdc_parser::{
    CompatibilityMode, Options, SafeMode,
    ast::{ContentRef, DocumentRef, IndexTermRef, InlineKind},
    parse_file,
};

type Error = Box<dyn std::error::Error>;
const MODES: [CompatibilityMode; 2] = [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft];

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
