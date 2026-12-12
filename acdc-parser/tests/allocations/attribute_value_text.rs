//! `AttributeValueRef::as_str` does not allocate for any value kind.

use std::hint::black_box;

use acdc_parser::{
    Options,
    ast::{AttributeValueRef, BlockKind, InlineKind},
    parse, parse_inline,
};
use stats_alloc::Region;

use super::ALLOCATOR;

type Error = Box<dyn std::error::Error>;

const SOURCE: &str = "(((Root,Secondary))) image:bird.png[role=\"one two\"]\n\n\
    [subs=none]\nPlain.\n";

fn all_value_kinds_keep_their_semantics_without_allocating() -> Result<(), Error> {
    let parsed = parse(SOURCE, &Options::default())?;
    let mut blocks = parsed.document().blocks();
    let (Some(first), Some(second)) = (blocks.next(), blocks.next()) else {
        return Err("two paragraphs".into());
    };
    let (BlockKind::Paragraph(macros), BlockKind::Paragraph(substituted)) =
        (first.kind(), second.kind())
    else {
        return Err("paragraphs".into());
    };
    let mut index = None;
    let mut image = None;
    for inline in macros.content().inlines() {
        if let InlineKind::IndexTerm(term) = inline.kind() {
            index = Some(term);
        } else if let InlineKind::Image(node) = inline.kind() {
            image = Some(node);
        }
    }
    let (index, image) = (index.ok_or("index term")?, image.ok_or("image")?);
    let empty = parse_inline("", &Options::default())?;
    assert!(empty.content().is_empty());
    let values = [
        AttributeValueRef::Text(""),
        AttributeValueRef::Text("exact"),
        AttributeValueRef::Bool(false),
        AttributeValueRef::Bool(true),
        AttributeValueRef::None,
        AttributeValueRef::Content(empty.content()),
        AttributeValueRef::Content(substituted.content()),
        index.attributes().get("terms").ok_or("terms")?,
        AttributeValueRef::Tokens(image.roles()),
        substituted
            .metadata()
            .attributes()
            .get("subs")
            .ok_or("substitutions")?,
    ];
    assert!(matches!(
        values.get(7),
        Some(AttributeValueRef::ContentList(_))
    ));
    assert!(matches!(
        values.get(9),
        Some(AttributeValueRef::Substitutions(_))
    ));
    for value in values.iter().skip(2) {
        assert_eq!(value.as_str(), None);
    }
    let region = Region::new(ALLOCATOR);
    let mut count = 0;
    for _ in 0..100 {
        for value in black_box(values) {
            if black_box(value).as_str().is_some() {
                count += 1;
            }
        }
    }
    let stats = region.change();
    assert_eq!(count, 200);
    assert_eq!(stats.allocations, 0);
    assert_eq!(stats.reallocations, 0);
    assert_eq!(stats.deallocations, 0);
    Ok(())
}

pub(super) fn trials() -> Vec<libtest_mimic::Trial> {
    trials! {
        tests: [all_value_kinds_keep_their_semantics_without_allocating],
    }
}
