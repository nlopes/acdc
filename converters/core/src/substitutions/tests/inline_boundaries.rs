//! Typography context survives temporary inputs and retains sibling order.

use std::cell::Cell;

use crate::substitutions::{Replacements, TextBoundaries};
use acdc_parser::{
    Options, ParseResult,
    ast::{BlockKind, ContentRef, InlineKind, InlineRef},
    parse, parse_inline,
};

type TestError = Box<dyn std::error::Error>;

fn paragraph(parsed: &ParseResult) -> Result<ContentRef<'_>, TestError> {
    let block = parsed
        .document()
        .blocks()
        .next()
        .ok_or("missing paragraph")?;
    let BlockKind::Paragraph(paragraph) = block.kind() else {
        return Err("expected a paragraph".into());
    };
    Ok(paragraph.content())
}

#[test]
fn sibling_context_preserves_invisible_nodes_and_formatting_barriers() -> Result<(), TestError> {
    for (source, expected) in [
        ("before[[hidden]]--after", "—\u{200b}after"),
        ("beforeindexterm:[hidden]--after", "—\u{200b}after"),
        ("((before))--after", "—\u{200b}after"),
        ("*before*--after", "--after"),
        ("before[[a]] [[b]]--[[c]] after", "\u{2009}—\u{2009}"),
    ] {
        // Without replacements, the plain text keeps its dashes, so the boundary
        // helper runs before replacements consume the source.
        let parsed = parse(
            &format!("[subs=\"quotes,macros\"]\n{source}\n"),
            &Options::default(),
        )?;
        let body = paragraph(&parsed)?;
        let (index, text) = body
            .inlines()
            .enumerate()
            .find_map(|(index, node)| {
                if let InlineKind::Plain(text) = node.kind()
                    && text.text().contains("--")
                {
                    Some((index, text.text()))
                } else {
                    None
                }
            })
            .ok_or_else(|| format!("missing dash fragment: {source}"))?;
        let siblings = body.inlines();
        let context = TextBoundaries::BOTH.for_inline_refs(
            siblings.clone().nth(index),
            siblings.clone().take(index).rev(),
            siblings.clone().skip(index + 1),
        );
        assert_eq!(context, TextBoundaries::BOTH.for_inline(body, index));
        assert_eq!(
            Replacements::unicode().apply(text, context),
            expected,
            "{source}"
        );
    }
    Ok(())
}

#[test]
fn raw_context_keeps_adjacent_spaces_and_outlives_its_inputs() -> Result<(), TestError> {
    for (source, expected) in [
        ("before +++--+++ after", "--"),
        ("before+++--+++after", "—\u{200b}"),
    ] {
        let (text, context) = {
            let parsed = parse_inline(source, &Options::default())?;
            let fragment = parsed.content();
            let mut kinds = fragment.inlines().map(InlineRef::kind);
            let (
                Some(InlineKind::Plain(_)),
                Some(InlineKind::Raw(raw)),
                Some(InlineKind::Plain(_)),
                None,
            ) = (kinds.next(), kinds.next(), kinds.next(), kinds.next())
            else {
                return Err(format!("expected text around a raw fragment: {source}").into());
            };
            assert_eq!(raw.substitutions().count(), 0);
            let siblings = fragment.inlines();
            let context = TextBoundaries::BOTH.for_inline_refs(
                siblings.clone().nth(1),
                siblings.clone().take(1).rev(),
                siblings.clone().skip(2),
            );
            assert_eq!(context, TextBoundaries::BOTH.for_inline(fragment, 1));
            (raw.text().to_owned(), context)
        };
        assert_eq!(Replacements::unicode().apply(&text, context), expected);
    }
    Ok(())
}

#[test]
fn invisible_fragments_do_not_scan_their_siblings() -> Result<(), TestError> {
    let parsed = parse_inline(
        "left[[id]]right indexterm:[hidden] end",
        &Options::default(),
    )?;
    let mut checked = 0;
    for node in parsed.content().inlines() {
        if matches!(
            node.kind(),
            InlineKind::Anchor(_) | InlineKind::IndexTerm(_)
        ) {
            let reads = Cell::new(0);
            let siblings = || {
                parsed.content().inlines().inspect(|_| {
                    reads.set(reads.get() + 1);
                })
            };
            let context = TextBoundaries::BOTH.for_inline_refs(Some(node), siblings(), siblings());
            assert_eq!(context, TextBoundaries::NONE);
            assert_eq!(reads.get(), 0);
            checked += 1;
        }
    }
    assert_eq!(checked, 2);
    Ok(())
}
