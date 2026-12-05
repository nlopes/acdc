//! Index discovery keeps occurrence order, byte offsets, and label boundaries.

use acdc_converters_core::{InlineTextTransform, index::visit_index_inlines};
use acdc_parser::{
    CompatibilityMode, Options,
    ast::{ContentRef, InlineKind, InlineRef},
    parse_inline,
};

type Error = Box<dyn std::error::Error>;

fn collect(content: ContentRef<'_>) -> Vec<(String, usize)> {
    let mut found = Vec::new();
    visit_index_inlines(content.inlines(), &mut |term, offset| {
        let text = InlineTextTransform::default().content_to_string(term.term());
        found.push((text, offset));
        Ok::<(), std::convert::Infallible>(())
    })
    .unwrap_or_else(|never| match never {});
    found
}

#[test]
fn discovery_preserves_utf8_offsets_visibility_and_newlines() -> Result<(), Error> {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        for (source, expected) in [
            (
                "é indexterm2:[first] indexterm:[hidden] indexterm2:[last]",
                vec![("first", 3), ("hidden", 9), ("last", 10)],
            ),
            (
                "a\nindexterm:[hidden]\nindexterm2:[visible]",
                vec![("hidden", 2), ("visible", 3)],
            ),
        ] {
            let parsed = parse_inline(source, &options)?;
            assert_eq!(
                collect(parsed.content()),
                expected
                    .into_iter()
                    .map(|(text, offset)| (text.to_owned(), offset))
                    .collect::<Vec<_>>()
            );
        }
    }
    Ok(())
}

#[test]
fn discovery_descends_only_into_the_supported_display_content() -> Result<(), Error> {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        for source in [
            "*indexterm:[term]*",
            "_indexterm:[term]_",
            "`indexterm:[term]`",
            "#indexterm:[term]#",
            "~indexterm:[term]~",
            "^indexterm:[term]^",
            "\"`indexterm:[term]`\"",
            "'`indexterm:[term]`'",
            "link:page.html[indexterm:[term]]",
            "https://example.org[indexterm:[term]]",
            "mailto:someone@example.org[indexterm:[term]]",
            "xref:target[indexterm:[term]]",
            "footnote:[indexterm:[term]]",
        ] {
            let parsed = parse_inline(source, &options)?;
            assert_eq!(
                collect(parsed.content()),
                [(String::from("term"), 0)],
                "{mode:?} {source:?}"
            );
        }
    }
    Ok(())
}

#[test]
fn discovery_does_not_register_label_hierarchy_or_relationship_content() -> Result<(), Error> {
    // Labels, subentries and relationship targets keep their text; none of it
    // is discovered as another term or counted as body text.
    let parsed = parse_inline(
        "é indexterm2:[x ((Nested))] indexterm:[Hidden,((Nested)),((Nested)),see-also=\"((Nested))\"] indexterm:[Seen,see=\"((Nested))\"] indexterm2:[Last]",
        &Options::default(),
    )?;
    assert_eq!(
        collect(parsed.content()),
        [
            (String::from("x ((Nested))"), "é ".len()),
            (String::from("Hidden"), "é x ((Nested)) ".len()),
            (String::from("Seen"), "é x ((Nested))  ".len()),
            (String::from("Last"), "é x ((Nested))   ".len()),
        ]
    );
    Ok(())
}

#[test]
fn callback_stops_at_the_first_error() -> Result<(), Error> {
    let parsed = parse_inline(
        "indexterm:[first] *indexterm:[second]* indexterm:[last]",
        &Options::default(),
    )?;
    let mut found = Vec::new();
    let result = visit_index_inlines(parsed.content().inlines(), &mut |term, offset| {
        found.push((
            InlineTextTransform::default().content_to_string(term.term()),
            offset,
        ));
        if found.len() == 2 {
            Err("stop")
        } else {
            Ok(())
        }
    });
    assert_eq!(result, Err("stop"));
    assert_eq!(
        found,
        [(String::from("first"), 0), (String::from("second"), 1)]
    );
    Ok(())
}

#[test]
fn callbacks_receive_the_original_terms() -> Result<(), Error> {
    let parsed = parse_inline("indexterm:[first] indexterm:[second]", &Options::default())?;
    let mut expected = parsed.content().inlines().filter_map(|node| {
        if let InlineKind::IndexTerm(term) = node.kind() {
            Some(term)
        } else {
            None
        }
    });
    visit_index_inlines(parsed.content().inlines(), &mut |term, _| {
        let original = expected.next().ok_or("unexpected term")?;
        assert_eq!(term.location(), original.location());
        assert_eq!(term.term(), original.term());
        Ok::<(), Error>(())
    })?;
    assert!(expected.next().is_none());
    Ok(())
}

#[test]
fn typed_discovery_stops_without_consuming_later_input() -> Result<(), Error> {
    let parsed = parse_inline(
        "é indexterm:[First]unused indexterm:[Last]",
        &Options::default(),
    )?;
    let pulled = std::cell::Cell::new(0);
    let input = parsed
        .content()
        .inlines()
        .inspect(|_| pulled.set(pulled.get() + 1));
    let result = visit_index_inlines(input, &mut |term, offset| {
        assert_eq!(
            InlineTextTransform::default().content_to_string(term.term()),
            "First"
        );
        assert_eq!(offset, 3);
        Err("stop")
    });
    assert_eq!(result, Err("stop"));
    assert_eq!(pulled.get(), 2);
    Ok(())
}

#[test]
fn typed_discovery_accepts_temporary_input_and_empty_iterators() -> Result<(), Error> {
    let mut found = Vec::new();
    {
        let source = String::from("é indexterm2:[Temporary] indexterm:[Hidden]");
        let parsed = parse_inline(&source, &Options::default())?;
        visit_index_inlines(parsed.content().inlines(), &mut |term, offset| {
            found.push((
                InlineTextTransform::default().content_to_string(term.term()),
                offset,
            ));
            Ok::<(), Error>(())
        })?;
    }
    assert_eq!(
        found,
        [(String::from("Temporary"), 3), (String::from("Hidden"), 13)]
    );
    visit_index_inlines(std::iter::empty::<InlineRef<'_>>(), &mut |_, _| {
        Err("unexpected term")
    })?;
    Ok(())
}

#[test]
fn discovery_offsets_count_resolved_reference_characters() -> Result<(), Error> {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let parsed = parse_inline(
            r"&#169; indexterm2:[&#65;lpha] \&#169; indexterm:[hidden] *&#x1f600;* indexterm2:[last]",
            &Options::builder().with_compatibility_mode(mode).build()?,
        )?;
        assert_eq!(
            collect(parsed.content()),
            [
                ("&#65;lpha".to_owned(), "© ".len()),
                ("hidden".to_owned(), "© Alpha &#169; ".len()),
                ("last".to_owned(), "© Alpha &#169;  😀 ".len()),
            ]
        );
    }
    Ok(())
}
