use acdc_parser::{
    Location, Options, SymbolKind,
    ast::{BlockKind, InlineKind},
    parse,
};

type Error = Box<dyn std::error::Error>;

#[test]
fn symbol_reads_and_native_json_project_one_semantic_value() -> Result<(), Error> {
    let parsed = parse("First\n\n(C)", &Options::default())?;
    let block = parsed
        .document()
        .blocks()
        .last()
        .ok_or("missing source block")?;
    let BlockKind::Paragraph(paragraph) = block.kind() else {
        return Err("expected paragraph".into());
    };
    let content = paragraph.content();
    let mut nodes = content.inlines();
    let (Some(node), None) = (nodes.next(), nodes.next()) else {
        return Err("expected one symbol".into());
    };
    let InlineKind::Symbol(symbol) = node.kind() else {
        return Err("wrong semantic kind".into());
    };
    assert_eq!(symbol.kind(), SymbolKind::Copyright);
    assert_eq!(symbol.text(), "©");
    assert_eq!(symbol.location().absolute_start(), 7);
    assert_eq!(symbol.location().absolute_end(), 9);
    assert_eq!(node.location().absolute_start(), 7);
    let location = Location::from(symbol.location());
    let json = serde_json::to_value(content)?;
    assert_eq!(
        json,
        serde_json::json!([{
            "name": "symbol",
            "type": "string",
            "value": "©",
            "location": serde_json::to_value(&location)?,
        }])
    );
    Ok(())
}

#[test]
fn symbol_reads_keep_the_shared_handle_traits() {
    fn assert_handle<T: Copy + Send + Sync>() {}
    assert_handle::<acdc_parser::ast::SymbolRef<'_>>();
    assert_handle::<SymbolKind>();
}
