//! HTML renders a list's items in order, whatever level each item retains.

use acdc_converters_core::{Converter as _, Options};
use acdc_converters_html::{Converter, HtmlVariant, RenderOptions};
use acdc_parser::{
    Options as ParserOptions,
    ast::{BlockKind, DocumentRef, ListItemRef},
    edit::{Block, Document, ListItem},
    parse,
};

type Error = Box<dyn std::error::Error>;

const LEVELS: [u8; 3] = [1, 2, 0];

fn set_levels(items: &mut [ListItem<'_>]) {
    for (item, level) in items.iter_mut().zip(LEVELS) {
        item.set_level(level);
    }
}

fn relevel(block: &mut Block<'_>) {
    if let Block::UnorderedList(list) = block {
        set_levels(list.items_mut());
    } else if let Block::OrderedList(list) = block {
        set_levels(list.items_mut());
    }
}

fn item_levels(document: DocumentRef<'_>) -> Vec<u8> {
    document
        .blocks()
        .flat_map(|block| {
            let levels: Vec<u8> = if let BlockKind::UnorderedList(list) = block.kind() {
                list.items().map(ListItemRef::level).collect()
            } else if let BlockKind::OrderedList(list) = block.kind() {
                list.items().map(ListItemRef::level).collect()
            } else {
                Vec::new()
            };
            levels
        })
        .collect()
}

#[rstest::rstest]
fn edited_item_levels_neither_nest_nor_drop_items(
    #[values("* One\n* Two\n* Three\n", ". One\n. Two\n. Three\n")] source: &str,
    #[values(HtmlVariant::Standard, HtmlVariant::Semantic)] variant: HtmlVariant,
) -> Result<(), Error> {
    let converter =
        Converter::new_with_variant(Options::default(), ParserOptions::builder(), variant)?;
    let parsed = parse(source, converter.parser_options())?;
    let mut document = Document::from(parsed.document());
    for block in document.blocks_mut() {
        relevel(block);
    }
    assert_eq!(item_levels(DocumentRef::from(&document)), LEVELS);

    let options = RenderOptions {
        embedded: true,
        ..RenderOptions::default()
    };
    let expected = converter.convert_to_string(parsed.document(), &options)?;
    assert_eq!(
        converter.convert_to_string(DocumentRef::from(&document), &options)?,
        expected
    );
    for text in ["One", "Two", "Three"] {
        assert!(expected.contains(text), "{text}: {expected}");
    }
    Ok(())
}
