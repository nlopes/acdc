use std::{error::Error, hint::black_box};

use acdc_parser::{
    Options, ParseResult,
    ast::{BlockKind, DocumentRef, StructuralRef},
    parse,
};
use stats_alloc::{Region, Stats};

use super::ALLOCATOR;

fn direct_field_reads_do_not_allocate() -> Result<(), Box<dyn Error>> {
    let parsed = parse(
        ":experimental:\n\n.Title\n[attribution='Credit',citetitle='Cite',caption='Prefix',reftext='Reference']\nimage:bird[Alt,title=Tip] kbd:[Ctrl+A] menu:File[Open > Recent] indexterm:[One,Two,Three,see-also=\"Four,Five\"]\n\n[[anchor,Label]]\nParagraph.\n",
        &Options::default(),
    )?;
    let block = parsed.document().blocks().next().ok_or("block")?;
    let BlockKind::Paragraph(paragraph) = block.kind() else {
        return Err("paragraph".into());
    };
    let anchor_block = parsed.document().blocks().nth(1).ok_or("anchor block")?;
    let anchor = anchor_block.metadata().primary_anchor().ok_or("anchor")?;
    let region = Region::new(ALLOCATOR);
    for _ in 0..32 {
        for field in StructuralRef::from(block)
            .content_fields()
            .chain(anchor.content_fields())
        {
            black_box(field.owner());
            black_box(field.role());
            for inline in field.content().inlines() {
                black_box(inline);
            }
        }
        for inline in paragraph.content().inlines() {
            for field in inline.content_fields() {
                black_box(field);
                for child in field.content().inlines() {
                    black_box(child);
                }
            }
        }
    }
    let stats = region.change();
    assert_eq!(stats.allocations, 0);
    assert_eq!(stats.reallocations, 0);
    assert_eq!(stats.deallocations, 0);
    Ok(())
}

fn typed_content_reads_do_not_allocate() -> Result<(), Box<dyn Error>> {
    let parsed = parse(".title\ncontent\n", &Options::default())?;
    let block = parsed.document().blocks().next().ok_or("block")?;
    let BlockKind::Paragraph(paragraph) = block.kind() else {
        return Err("paragraph".into());
    };
    let content = paragraph.content();
    let title = block.metadata().title().ok_or("title")?;
    let region = Region::new(ALLOCATOR);
    for _ in 0..32 {
        black_box(content.inlines().count());
        black_box(title.inlines().count());
        black_box(content.is_empty());
        black_box(title.is_empty());
    }
    let stats = region.change();
    assert_eq!(stats.allocations, 0);
    assert_eq!(stats.reallocations, 0);
    assert_eq!(stats.deallocations, 0);
    Ok(())
}

fn native_content_serialization_does_not_clone_the_tree() -> Result<(), Box<dyn Error>> {
    let parsed = parse(&"λ *literal* ".repeat(500), &Options::default())?;
    let block = parsed.document().blocks().next().ok_or("block")?;
    let BlockKind::Paragraph(paragraph) = block.kind() else {
        return Err("paragraph".into());
    };
    let read = paragraph.content();
    assert!(read.inlines().count() >= 1_000);
    let region = Region::new(ALLOCATOR);
    let result = serde_json::to_writer(std::io::sink(), &read);
    let stats = region.change();
    result?;
    assert_eq!(stats.allocations, 0);
    assert_eq!(
        Some(&serde_json::to_value(read)?),
        serde_json::to_value(parsed.document())?.pointer("/blocks/0/inlines")
    );
    Ok(())
}

fn flat_document(width: usize) -> Result<ParseResult, acdc_parser::Error> {
    parse(&"Text.\n\n".repeat(width), &Options::default())
}

fn measure(doc: DocumentRef<'_>) -> (usize, Stats) {
    let region = Region::new(ALLOCATOR);
    let mut count = 0;
    for field in doc.content_occurrences() {
        black_box(field);
        count += 1;
    }
    (count, region.change())
}

fn traversal_storage_does_not_grow_with_sibling_count() -> Result<(), Box<dyn Error>> {
    let narrow = flat_document(1)?;
    let wide = flat_document(4096)?;
    let (narrow_count, narrow_stats) = measure(narrow.document());
    let (wide_count, wide_stats) = measure(wide.document());
    assert_eq!(narrow_count, 1);
    assert_eq!(wide_count, 4096);
    assert_eq!(narrow_stats.allocations, wide_stats.allocations);
    assert_eq!(narrow_stats.reallocations, wide_stats.reallocations);
    assert_eq!(narrow_stats.bytes_allocated, wide_stats.bytes_allocated);
    Ok(())
}

fn skipping_nested_inline_fields_avoids_walk_storage() -> Result<(), Box<dyn Error>> {
    // Distinct delimiters nest; repeating one would close the outer span early.
    let parsed = parse("**__``##x##``__**", &Options::default())?;
    let root = parsed.document().blocks().next().ok_or("paragraph")?;
    let region = Region::new(ALLOCATOR);
    let mut skipped = root.content_occurrences();
    assert!(skipped.next().is_some());
    skipped.skip_descendants();
    assert!(skipped.next().is_none());
    drop(skipped);
    let skipped_stats = region.change();
    let region = Region::new(ALLOCATOR);
    let count = root.content_occurrences().count();
    let full_stats = region.change();
    assert_eq!(count, 5);
    assert!(full_stats.bytes_allocated > skipped_stats.bytes_allocated);
    Ok(())
}

pub(super) fn trials() -> Vec<libtest_mimic::Trial> {
    trials! {
        tests: [direct_field_reads_do_not_allocate, typed_content_reads_do_not_allocate, native_content_serialization_does_not_clone_the_tree, traversal_storage_does_not_grow_with_sibling_count, skipping_nested_inline_fields_avoids_walk_storage],
    }
}
