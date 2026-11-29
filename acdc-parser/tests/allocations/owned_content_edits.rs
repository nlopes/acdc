//! Content copies and consuming transfers preserve inline values and title presence.

use std::{fmt::Write, hint::black_box};

use acdc_parser::{
    CompatibilityMode, Location, Options,
    ast::{BlockKind, ContentRef, InlineKind},
    edit::{Content, InlineNode, Plain},
    parse,
};
use stats_alloc::Region;

use super::ALLOCATOR;

type Error = Box<dyn std::error::Error>;

const SOURCE: &str = "= Doc\n\n.Title *bold*\n[#target,reftext='Ref _label_']\nimage:bird.svg[Alt *bold*,title='Tip _text_',id=pic] link:https://example.org[label] <<target>> footnote:[Note] ((term)).\n";

fn selected_copies_preserve_inline_content_identity_and_locations(
    mode: CompatibilityMode,
) -> Result<(), Error> {
    let parsed = parse(
        SOURCE,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let original_json = serde_json::to_value(parsed.document())?;
    let block = parsed.document().blocks().next().ok_or("block")?;
    let BlockKind::Paragraph(paragraph) = block.kind() else {
        return Err("paragraph".into());
    };
    let content = paragraph.content();
    assert!(
        content
            .inlines()
            .any(|node| matches!(node.kind(), InlineKind::Image(_)))
    );
    assert!(
        content
            .inlines()
            .any(|node| matches!(node.kind(), InlineKind::Footnote(_)))
    );
    let copy = Content::from(content);
    assert_eq!(ContentRef::from(&copy), content);
    let original = copy.clone();
    let nodes = copy.into_inlines();
    assert_eq!(Content::new(nodes), original);
    let title = block.title().ok_or("title")?;
    let title_copy = Content::from(title);
    assert_eq!(ContentRef::from(&title_copy), title);
    let original = title_copy.clone();
    assert_eq!(Content::new(title_copy.into_inlines()), original);
    assert_eq!(serde_json::to_value(parsed.document())?, original_json);
    Ok(())
}

fn empty_content_copies_remain_present_titles() {
    let empty = Content::default();
    let content = ContentRef::from(&empty);
    let copy = Content::from(content);
    assert!(copy.is_empty());
    assert_eq!(copy.len(), 0);
    let title = Some(Content::from(content));
    assert!(title.as_ref().is_some_and(Content::is_empty));
}

fn optional_title_copies_keep_absence_separate_from_empty() {
    for title in [None, Some(Content::default())] {
        let copied = title.as_ref().map(ContentRef::from).map(Content::from);
        assert_eq!(copied.is_some(), title.is_some());
        assert_eq!(copied, title);
    }
}

fn text(source: &str) -> InlineNode<'_> {
    InlineNode::Plain(Plain::new(source, Location::default()).with_escaped(true))
}

fn consuming_transfers_outlive_the_previous_content_owner() -> Result<(), Error> {
    let source = String::from("λ *literal*");
    let (content, title) = {
        let content = Content::new(vec![text(&source)]);
        let title = Content::new(vec![text(&source)]);
        (content.into_inlines(), title.into_inlines())
    };
    let content = Content::new(content);
    let title = Content::new(title);
    for value in [ContentRef::from(&content), ContentRef::from(&title)] {
        let InlineKind::Plain(plain) = value.inlines().next().ok_or("plain")?.kind() else {
            return Err("plain".into());
        };
        assert_eq!(plain.text(), source);
        assert_eq!(plain.text().as_ptr(), source.as_ptr());
        assert!(plain.is_escaped());
    }
    Ok(())
}

fn consuming_transfers_move_the_existing_node_allocation() {
    let nodes = vec![text("content")];
    let original = nodes.as_ptr();
    let content = Content::new(nodes);
    let region = Region::new(ALLOCATOR);
    let nodes = content.into_inlines();
    let title = Content::new(nodes);
    let nodes = title.into_inlines();
    let stats = region.change();
    assert_eq!(nodes.as_ptr(), original);
    assert_eq!(stats.allocations, 0);
    assert_eq!(stats.reallocations, 0);
    assert_eq!(stats.deallocations, 0);
}

fn typed_content_reads_do_not_allocate() {
    let content = Content::new(vec![text("content")]);
    let title = Content::new(vec![text("title")]);
    let region = Region::new(ALLOCATOR);
    for _ in 0..32 {
        black_box(ContentRef::from(&content).inlines().count());
        black_box(ContentRef::from(&title).inlines().count());
        black_box(content.is_empty());
        black_box(content.len());
        black_box(title.is_empty());
        black_box(title.len());
    }
    let stats = region.change();
    assert_eq!(stats.allocations, 0);
    assert_eq!(stats.reallocations, 0);
    assert_eq!(stats.deallocations, 0);
}

fn cost<T>(copy: impl FnOnce() -> T) -> (usize, usize) {
    let region = Region::new(ALLOCATOR);
    let value = black_box(copy());
    let stats = region.change();
    drop(value);
    (stats.allocations, stats.bytes_allocated)
}

fn selected_content_copy_cost_ignores_unrelated_blocks() -> Result<(), Error> {
    let mut contents = Vec::new();
    let mut titles = Vec::new();
    for others in [0, 1000] {
        let mut source = String::from(".Title *bold*\nFirst _content_.\n\n");
        for index in 0..others {
            write!(source, "Paragraph {index}.\n\n")?;
        }
        let parsed = parse(&source, &Options::default())?;
        assert_eq!(parsed.document().blocks().count(), 1 + others);
        let block = parsed.document().blocks().next().ok_or("block")?;
        let BlockKind::Paragraph(paragraph) = block.kind() else {
            return Err("paragraph".into());
        };
        contents.push(cost(|| Content::from(paragraph.content())));
        let title = block.title().ok_or("title")?;
        titles.push(cost(|| Content::from(title)));
    }
    assert_eq!(contents.first(), contents.last());
    assert_eq!(titles.first(), titles.last());
    Ok(())
}

fn copying_empty_content_and_titles_does_not_allocate() {
    let content = Content::default();
    let view = ContentRef::from(&content);
    assert_eq!(cost(|| Content::from(view)), (0, 0));
    assert_eq!(cost(|| Content::from(view)), (0, 0));
}

pub(super) fn trials() -> Vec<libtest_mimic::Trial> {
    trials! {
        tests: [empty_content_copies_remain_present_titles, optional_title_copies_keep_absence_separate_from_empty, consuming_transfers_outlive_the_previous_content_owner, consuming_transfers_move_the_existing_node_allocation, typed_content_reads_do_not_allocate, selected_content_copy_cost_ignores_unrelated_blocks, copying_empty_content_and_titles_does_not_allocate],
        modes: [selected_copies_preserve_inline_content_identity_and_locations],
    }
}
