use acdc_parser::{
    Options,
    ast::{ContentRef, InlineKind, InlineRef},
    parse, parse_inline,
};

type Error = Box<dyn std::error::Error>;

fn kinds(content: ContentRef<'_>) -> Vec<InlineKind<'_>> {
    content.inlines().map(InlineRef::kind).collect()
}

#[test]
fn named_index_delimiters_register_notes_and_anchors_once() -> Result<(), Error> {
    let source = include_str!("../../fixtures/tests/named_index_delimiters.adoc");
    let parsed = parse(source, &Options::default())?;
    let mut definitions = parsed.document().footnotes();
    let (Some(note), None) = (definitions.next(), definitions.next()) else {
        return Err("expected one footnote definition".into());
    };
    assert_eq!(note.id(), Some("one"));
    let mut content = note.content().inlines().map(InlineRef::kind);
    let (Some(InlineKind::Plain(body)), None) = (content.next(), content.next()) else {
        return Err("expected complete footnote body".into());
    };
    assert_eq!(body.text(), "Only note.");
    assert!(parsed.document().references().contains("inner"));
    assert!(parsed.warnings().is_empty(), "{:?}", parsed.warnings());
    Ok(())
}

#[test]
fn named_index_delimiters_preserve_registration_time_macro_text() -> Result<(), Error> {
    let label = "Before https://example.org[Link] after";
    let source = format!("indexterm2:[{label}]");
    let parsed = parse_inline(&source, &Options::default())?;
    let [InlineKind::IndexTerm(term)] = kinds(parsed.content())[..] else {
        return Err("expected index term".into());
    };
    let [InlineKind::Raw(catalog)] = kinds(term.catalog().term())[..] else {
        return Err("expected literal catalog text".into());
    };
    assert_eq!(catalog.text(), label);
    assert_eq!(
        catalog.substitutions().collect::<Vec<_>>(),
        [acdc_parser::Substitution::SpecialChars]
    );
    assert_eq!(
        &source[catalog.location().absolute_start()..=catalog.location().absolute_end()],
        label
    );
    Ok(())
}

#[test]
fn named_index_delimiters_register_only_visible_targets() -> Result<(), Error> {
    let source =
        "indexterm2:[anchor:visible[]Shown] indexterm:[anchor:hidden[]Hidden]\n\n<<visible>>.";
    let parsed = parse(source, &Options::default())?;
    assert!(parsed.document().references().contains("visible"));
    assert!(!parsed.document().references().contains("hidden"));
    assert!(parsed.warnings().is_empty(), "{:?}", parsed.warnings());
    Ok(())
}

#[rstest::rstest]
fn named_index_delimiters_preserve_complete_children_and_source_spans(
    #[values("indexterm2:", "indexterm:")] outer: &str,
    #[values(
        "https://example.org[*café*]",
        "link:manual.html[café]",
        "mailto:a@example.org[café]",
        "xref:target[café]",
        "<<target,café] text>>",
        "footnote:one[café]",
        "anchor:inner[café]",
        "image:missing.png[café]",
        "icon:heart[café]",
        "https://example.org[outer mailto:a@example.org[inner] tail]"
    )]
    child: &str,
) -> Result<(), Error> {
    let label = format!("Before {child} after");
    let label = if outer == "indexterm:" {
        format!("\"{label}\"")
    } else {
        label
    };
    let source = format!("α {outer}[{label}] ω");
    let parsed = parse_inline(&source, &Options::default())?;
    let [_, InlineKind::IndexTerm(term), InlineKind::Plain(tail)] = kinds(parsed.content())[..]
    else {
        return Err(format!("expected complete index term: {:?}", parsed.content()).into());
    };
    assert_eq!(tail.text(), " ω");
    assert_eq!(
        &source[term.location().absolute_start()..=term.location().absolute_end()],
        format!("{outer}[{label}]")
    );
    let content: Vec<_> = term.term().inlines().collect();
    let [first, node, after] = content[..] else {
        return Err(format!("expected complete child macro: {:?}", term.term()).into());
    };
    assert!(matches!(first.kind(), InlineKind::Plain(_)));
    let InlineKind::Plain(after) = after.kind() else {
        return Err(format!("expected trailing text: {after:?}").into());
    };
    assert_eq!(after.text(), " after");
    let location = node.location();
    assert_eq!(
        &source[location.absolute_start()..=location.absolute_end()],
        child
    );
    assert_eq!(
        usize::try_from(location.start().column())?,
        source[..location.absolute_start()].chars().count() + 1
    );
    Ok(())
}
