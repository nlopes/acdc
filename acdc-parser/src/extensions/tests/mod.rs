#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

mod construction;
mod display;
mod queries;
mod support;
mod title_sources;
mod tree_processors;

use crate::{Block, InlineNode};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn paragraph_text(block: &Block<'_>) -> String {
    let Block::Paragraph(paragraph) = block else {
        panic!("expected paragraph, got {block:?}");
    };
    paragraph
        .content
        .inlines()
        .iter()
        .filter_map(|node| {
            if let InlineNode::Plain(text) = node {
                Some(text.content.clone())
            } else {
                None
            }
        })
        .collect()
}
