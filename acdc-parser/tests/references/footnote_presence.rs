use acdc_parser::{
    Options,
    ast::{BlockKind, BlockRef, InlineKind},
    parse,
};

type Error = Box<dyn std::error::Error>;

#[test]
fn references_and_definitions_have_distinct_content_and_json() -> Result<(), Error> {
    let parsed = parse("A footnote:key[Body] B footnote:key[]", &Options::default())?;
    let Some(BlockKind::Paragraph(paragraph)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("paragraph".into());
    };
    let notes = paragraph
        .content()
        .inlines()
        .filter_map(|inline| {
            if let InlineKind::Footnote(note) = inline.kind() {
                Some(note)
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    let [definition, reference] = notes[..] else {
        return Err("definition and reference".into());
    };
    assert!(
        definition
            .content()
            .is_some_and(|content| content.inlines().count() == 1)
    );
    assert!(reference.content().is_none());
    let json = serde_json::to_value(parsed.document())?;
    let inlines = json
        .pointer("/blocks/0/inlines")
        .and_then(serde_json::Value::as_array)
        .ok_or("paragraph inlines")?;
    let notes = inlines
        .iter()
        .filter(|inline| inline.get("name") == Some(&serde_json::json!("footnote")))
        .collect::<Vec<_>>();
    let [definition, reference] = notes[..] else {
        return Err("serialized definition and reference".into());
    };
    assert!(definition.get("inlines").is_some());
    assert!(reference.get("inlines").is_none());
    Ok(())
}
