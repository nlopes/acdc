//! Captions resolved by the parser: which blocks take one, from which attributes, and in what
//! order they are numbered.
//!
//! Generated labels and counters are omitted from native JSON, so these tests use the API.

use std::num::NonZeroU32;

use acdc_parser::{
    AttributeValue, CaptionKind, Options,
    ast::{BlockKind, BlockRef, CaptionRef, ContentRef, DocumentRef, InlineKind},
    extensions::{BlockBuilder, BlockStyle, RawBlockContext, RawBlockInput, Registry},
    parse,
};

type Error = Box<dyn std::error::Error>;

/// A caption read back from a block, with custom content flattened to its text.
#[derive(Debug, PartialEq)]
enum Caption {
    Numbered {
        kind: CaptionKind,
        label: String,
        number: Option<NonZeroU32>,
    },
    Custom(String),
    CustomContent(String),
    Unnumbered,
}

/// The text of a custom caption prefix.
fn text(content: ContentRef<'_>) -> String {
    content
        .inlines()
        .map(|node| {
            let node = node.kind();
            assert!(matches!(node, InlineKind::Plain(_) | InlineKind::Raw(_)));
            if let InlineKind::Plain(text) = node {
                text.text()
            } else if let InlineKind::Raw(text) = node {
                text.text()
            } else {
                ""
            }
        })
        .collect()
}

/// Whether `block` is a paragraph, an image or one of the delimited block kinds.
fn takes_caption(block: BlockRef<'_>) -> bool {
    matches!(
        block.kind(),
        BlockKind::Paragraph(_)
            | BlockKind::Image(_)
            | BlockKind::DelimitedComment(_)
            | BlockKind::DelimitedExample(_)
            | BlockKind::DelimitedListing(_)
            | BlockKind::DelimitedLiteral(_)
            | BlockKind::DelimitedOpen(_)
            | BlockKind::DelimitedPassthrough(_)
            | BlockKind::DelimitedQuote(_)
            | BlockKind::DelimitedSidebar(_)
            | BlockKind::DelimitedStem(_)
            | BlockKind::DelimitedTable(_)
            | BlockKind::DelimitedVerse(_)
    )
}

/// The caption the parser stored on `block`, without resolving a fallback.
fn caption(document: DocumentRef<'_>, block: &BlockRef<'_>) -> Option<Caption> {
    if !takes_caption(*block) {
        return None;
    }
    Some(
        match CaptionRef::resolve(block.metadata().attributes(), document.attributes(), None)? {
            CaptionRef::Numbered {
                kind,
                label,
                number,
            } => Caption::Numbered {
                kind,
                label: label.to_owned(),
                number,
            },
            CaptionRef::Custom(prefix) => Caption::Custom(prefix.to_owned()),
            CaptionRef::CustomContent(content) => Caption::CustomContent(text(content)),
            CaptionRef::Unnumbered | _ => Caption::Unnumbered,
        },
    )
}

/// The caption of a captioned block, as `(kind, label, ordinal)`.
fn numbered(
    document: DocumentRef<'_>,
    block: &BlockRef<'_>,
) -> Option<(CaptionKind, String, Option<u32>)> {
    if let Caption::Numbered {
        kind,
        label,
        number,
    } = caption(document, block)?
    {
        return Some((kind, label, number.map(NonZeroU32::get)));
    }
    None
}

#[test]
fn classification_follows_the_effective_block_context() -> Result<(), Error> {
    // A delimiter that carries a caption context of its own keeps it; a style only promotes the
    // verbatim delimiters and the open block, which carry none. Verified against `asciidoctor`.
    let cases: [(&str, Option<CaptionKind>); 14] = [
        ("====\nc\n====", Some(CaptionKind::Example)),
        ("[listing]\n====\nc\n====", Some(CaptionKind::Example)),
        ("[source,rust]\n====\nc\n====", Some(CaptionKind::Example)),
        ("----\nc\n----", Some(CaptionKind::Listing)),
        ("[example]\n----\nc\n----", Some(CaptionKind::Listing)),
        ("[literal]\n----\nc\n----", None),
        ("....\nc\n....", None),
        ("[listing]\n....\nc\n....", Some(CaptionKind::Listing)),
        ("[source,rust]\n....\nc\n....", Some(CaptionKind::Listing)),
        ("[example]\n....\nc\n....", None),
        ("[example]\n--\nc\n--", Some(CaptionKind::Example)),
        ("[listing]\n--\nc\n--", Some(CaptionKind::Listing)),
        ("--\nc\n--", None),
        ("[example]\n****\nc\n****", None),
    ];

    for (body, expected) in cases {
        let source = format!("= T\n:listing-caption: Listing\n\n.Title\n{body}\n");
        let parsed = parse(&source, &Options::default())?;
        let document = parsed.document();
        let blocks: Vec<_> = document.blocks().collect();
        let block = blocks.first().ok_or("expected a block")?;
        let kind = numbered(document, block).map(|(kind, _, _)| kind);
        assert_eq!(kind, expected, "source: {body:?}");
    }
    Ok(())
}

#[test]
fn styled_paragraphs_take_the_caption_their_style_names() -> Result<(), Error> {
    let cases: [(&str, Option<CaptionKind>); 5] = [
        ("[example]\ntext", Some(CaptionKind::Example)),
        ("[listing]\ntext", Some(CaptionKind::Listing)),
        ("[source,rust]\ntext", Some(CaptionKind::Listing)),
        ("[literal]\ntext", None),
        ("text", None),
    ];

    for (body, expected) in cases {
        let source = format!("= T\n:listing-caption: Listing\n\n.Title\n{body}\n");
        let parsed = parse(&source, &Options::default())?;
        let document = parsed.document();
        let blocks: Vec<_> = document.blocks().collect();
        let block = blocks.first().ok_or("expected a block")?;
        assert_eq!(
            numbered(document, block).map(|(kind, _, _)| kind),
            expected,
            "source: {body:?}"
        );
    }
    Ok(())
}

#[test]
fn nested_examples_are_numbered_inner_first() -> Result<(), Error> {
    // Asciidoctor parses a block's content before captioning the block, so an inner example
    // takes the lower ordinal.
    let parsed = parse(
        "= T\n\n.Outer\n====\n.Inner\n[example]\nInner body.\n====\n\n.After\n====\nx\n====\n",
        &Options::default(),
    )?;
    let document = parsed.document();
    let views: Vec<_> = document.blocks().collect();
    let [outer_view, _] = views.as_slice() else {
        return Err(format!("expected two blocks, got {views:?}").into());
    };
    let BlockKind::DelimitedExample(delimited) = outer_view.kind() else {
        return Err("expected a delimited example".into());
    };
    let inner = delimited.blocks().next().ok_or("expected an inner block")?;
    let blocks = views;
    let [outer, after] = blocks.as_slice() else {
        return Err(format!("expected two blocks, got {blocks:?}").into());
    };

    assert_eq!(numbered(document, &inner).and_then(|(_, _, n)| n), Some(1));
    assert_eq!(numbered(document, outer).and_then(|(_, _, n)| n), Some(2));
    assert_eq!(numbered(document, after).and_then(|(_, _, n)| n), Some(3));
    Ok(())
}

#[test]
fn collapsible_examples_do_not_consume_example_numbers() -> Result<(), Error> {
    let parsed = parse(
        "= T\n\n.Before\n====\none\n====\n\n.Collapsible block\n[%collapsible,caption=\"Ignored: \"]\n====\ntwo\n====\n\n.Collapsible paragraph\n[example%collapsible]\nthree\n\n.Collapsible open block\n[example%collapsible]\n--\nfour\n--\n\n.After\n====\nfive\n====\n",
        &Options::default(),
    )?;
    let document = parsed.document();
    let blocks: Vec<_> = document.blocks().collect();
    let [before, block, paragraph, open, after] = blocks.as_slice() else {
        return Err(format!("expected five blocks, got {blocks:?}").into());
    };

    assert_eq!(numbered(document, before).and_then(|(_, _, n)| n), Some(1));
    for collapsible in [block, paragraph, open] {
        assert_eq!(
            caption(document, collapsible),
            Some(Caption::Custom(String::new()))
        );
    }
    assert_eq!(numbered(document, after).and_then(|(_, _, n)| n), Some(2));
    Ok(())
}

#[test]
fn a_list_continuation_block_takes_a_caption() -> Result<(), Error> {
    // Continuation blocks come from their own grammar rule, not the one plain blocks use.
    let parsed = parse(
        "= T\n\n* Item\n+\n.Continued\n====\nContent.\n====\n",
        &Options::default(),
    )?;
    let document = parsed.document();
    let Some(BlockKind::UnorderedList(list)) = document.blocks().next().map(BlockRef::kind) else {
        return Err("expected a list".into());
    };
    let block = list
        .items()
        .next()
        .and_then(|item| item.blocks().next())
        .ok_or("expected a continuation block")?;

    assert_eq!(
        numbered(document, &block),
        Some((CaptionKind::Example, "Example".to_string(), Some(1)))
    );
    Ok(())
}

#[test]
fn table_headers_do_not_consume_body_and_footer_caption_numbers() -> Result<(), Error> {
    let parsed = parse(
        "= T\n\n[cols=\"1a\",options=\"header,footer\"]\n|===\n|.In header\n[example]\none\n\n|.In body\n[example]\ntwo\n\n|.In footer\n[example]\nthree\n|===\n",
        &Options::default(),
    )?;
    let document = parsed.document();
    let Some(BlockKind::DelimitedTable(table)) = document.blocks().next().map(BlockRef::kind)
    else {
        return Err("expected a table".into());
    };

    let mut seen = Vec::new();
    let header = table.header().ok_or("expected a header row")?;
    assert!(
        header
            .cells()
            .flat_map(acdc_parser::ast::TableCellRef::blocks)
            .all(|block| {
                matches!(block.kind(), BlockKind::Paragraph(_))
                    && caption(document, &block).is_none()
            })
    );
    for row in table
        .header()
        .into_iter()
        .chain(table.rows())
        .chain(table.footer())
    {
        for column in row.cells() {
            for block in column.blocks() {
                if let Some((_, _, Some(number))) = numbered(document, &block) {
                    seen.push(number);
                }
            }
        }
    }
    // Source order: the footer sits last in the source even though it renders above the body.
    assert_eq!(seen, vec![1, 2]);
    Ok(())
}

#[test]
fn an_attribute_inside_a_block_changes_that_blocks_own_caption() -> Result<(), Error> {
    // A block is captioned once its content is parsed, so an entry inside it applies to it.
    let parsed = parse(
        "= T\n:example-caption: Outer\n\n.Inner attr\n====\n:example-caption: Inner\ncontent\n====\n\n.After\n====\nmore\n====\n",
        &Options::default(),
    )?;
    let document = parsed.document();
    let blocks: Vec<_> = document.blocks().collect();
    let [first, second] = blocks.as_slice() else {
        return Err(format!("expected two blocks, got {blocks:?}").into());
    };

    assert_eq!(
        numbered(document, first),
        Some((CaptionKind::Example, "Inner".to_string(), Some(1)))
    );
    assert_eq!(
        numbered(document, second),
        Some((CaptionKind::Example, "Inner".to_string(), Some(2)))
    );
    Ok(())
}

#[test]
fn blocks_keep_the_caption_active_at_their_source_position() -> Result<(), Error> {
    let parsed = parse(
        "= T\n:example-caption: Header\n\n.First\n[example]\none\n\n:example-caption!:\n\n.Second\n[example]\ntwo\n\n:example-caption: Later\n\n.Third\n[example]\nthree\n",
        &Options::default(),
    )?;
    let document = parsed.document();
    let blocks: Vec<_> = document.blocks().collect();
    assert_eq!(
        document
            .attributes()
            .get("example-caption")
            .and_then(|value| value.text()),
        Some("Header")
    );

    let captions: Vec<_> = blocks
        .iter()
        .filter(|block| matches!(block.kind(), BlockKind::Paragraph(_)))
        .map(|block| caption(document, block).map(caption_value))
        .collect();
    assert_eq!(
        captions,
        vec![
            Some(Caption::Numbered {
                kind: CaptionKind::Example,
                label: "Header".into(),
                number: NonZeroU32::new(1),
            }),
            // An unset label takes no caption and consumes no ordinal.
            Some(Caption::Unnumbered),
            Some(Caption::Numbered {
                kind: CaptionKind::Example,
                label: "Later".into(),
                number: NonZeroU32::new(2),
            }),
        ]
    );
    Ok(())
}

#[test]
fn a_metadata_line_applies_to_its_own_block() -> Result<(), Error> {
    // An accepted attribute entry between a title and its block becomes an ordered event and
    // still applies to the block it sits on.
    let parsed = parse(
        "= T\n:example-caption: Header\n\n.First\n:example-caption: Metadata\n[example]\none\n\n.Second\n[example]\ntwo\n",
        &Options::default(),
    )?;
    let document = parsed.document();
    assert!(matches!(
        document.blocks().next().map(BlockRef::kind),
        Some(BlockKind::DocumentAttribute(attribute))
            if attribute.name() == "example-caption"
                && attribute.assignment().value().and_then(acdc_parser::DocumentAttributeValue::text) == Some("Metadata")
    ));
    let blocks: Vec<_> = document.blocks().collect();

    let labels: Vec<_> = blocks
        .iter()
        .filter_map(|block| numbered(document, block).map(|(_, label, number)| (label, number)))
        .collect();
    assert_eq!(
        labels,
        vec![
            ("Metadata".to_string(), Some(1)),
            ("Metadata".to_string(), Some(2)),
        ]
    );
    Ok(())
}

#[test]
fn untitled_caption_capable_blocks_consume_no_ordinal() -> Result<(), Error> {
    let parsed = parse(
        "= T\n\n[example]\nuntitled\n\n.Titled\n[example]\ntitled\n",
        &Options::default(),
    )?;
    let document = parsed.document();
    let blocks: Vec<_> = document.blocks().collect();
    let [untitled, titled] = blocks.as_slice() else {
        return Err(format!("expected two blocks, got {blocks:?}").into());
    };

    // The label still comes from the untitled block's own source position, so a consumer that
    // adds a title later does not lose it.
    assert_eq!(
        numbered(document, untitled),
        Some((CaptionKind::Example, "Example".to_string(), None))
    );
    assert_eq!(numbered(document, titled).and_then(|(_, _, n)| n), Some(1));
    Ok(())
}

#[test]
fn a_listing_takes_no_caption_until_its_label_is_set() -> Result<(), Error> {
    // Unlike `example-caption`, `listing-caption` has no default.
    let parsed = parse(
        "= T\n\n.Untitled label\n[listing]\nc\n",
        &Options::default(),
    )?;
    let document = parsed.document();
    let blocks: Vec<_> = document.blocks().collect();
    let block = blocks.first().ok_or("expected a block")?;
    assert_eq!(caption(document, block), Some(Caption::Unnumbered));

    let parsed = parse(
        "= T\n:listing-caption: Listing\n\n.Set label\n[listing]\nc\n",
        &Options::default(),
    )?;
    let document = parsed.document();
    let blocks: Vec<_> = document.blocks().collect();
    let block = blocks.first().ok_or("expected a block")?;
    assert_eq!(
        numbered(document, block),
        Some((CaptionKind::Listing, "Listing".to_string(), Some(1)))
    );
    Ok(())
}

#[test]
fn caption_precedence_covers_element_generic_and_type_specific() -> Result<(), Error> {
    let parsed = parse(
        "= Captions\n:listing-caption: Listing\n\n.Type specific\n[listing]\none\n\n:caption: Generic: \n\n.Generic\n[listing]\ntwo\n\n.Element\n[listing,caption=Element: ]\nthree\n\n:caption:\n\n.Blank generic\n[listing]\nfour\n\n:caption!:\n\n.Fallback\n[listing]\nfive\n\n:listing-caption!:\n\n.Unnumbered\n[source,rust]\nsix\n",
        &Options::default(),
    )?;
    let document = parsed.document();
    let blocks: Vec<_> = document.blocks().collect();
    let captions: Vec<_> = blocks
        .iter()
        .filter(|block| matches!(block.kind(), BlockKind::Paragraph(_)))
        .map(|block| caption(document, block).map(caption_value))
        .collect();

    assert_eq!(
        captions,
        vec![
            Some(Caption::Numbered {
                kind: CaptionKind::Listing,
                label: "Listing".into(),
                number: NonZeroU32::new(1),
            }),
            // A generic `caption` wins over the type-specific label and takes no ordinal.
            Some(Caption::Custom("Generic:".into())),
            // A block's own `caption=` wins over both.
            Some(Caption::Custom("Element:".into())),
            Some(Caption::Custom(String::new())),
            // Unsetting the generic one falls back to the type-specific label, which resumes
            // numbering where it left off.
            Some(Caption::Numbered {
                kind: CaptionKind::Listing,
                label: "Listing".into(),
                number: NonZeroU32::new(2),
            }),
            Some(Caption::Unnumbered),
        ]
    );
    Ok(())
}

#[test]
fn figures_and_tables_count_separately() -> Result<(), Error> {
    let parsed = parse(
        "= T\n\n.A figure\nimage::one.png[]\n\n.An example\n====\nc\n====\n\n.A table\n|===\n|cell\n|===\n\n.Another figure\nimage::two.png[]\n",
        &Options::default(),
    )?;
    let document = parsed.document();
    let blocks: Vec<_> = document.blocks().collect();
    let captions: Vec<_> = blocks
        .iter()
        .filter_map(|block| numbered(document, block))
        .collect();

    assert_eq!(
        captions,
        vec![
            (CaptionKind::Figure, "Figure".to_string(), Some(1)),
            (CaptionKind::Example, "Example".to_string(), Some(1)),
            (CaptionKind::Table, "Table".to_string(), Some(1)),
            (CaptionKind::Figure, "Figure".to_string(), Some(2)),
        ]
    );
    Ok(())
}

#[test]
fn caption_labels_keep_their_quote_characters() -> Result<(), Error> {
    // A document attribute's value is literal text, and the block-attribute parser has already
    // removed the syntactic quotes around an element value. Asciidoctor renders these as
    // `'Sample' 1.` and `'Snippet': `.
    let parsed = parse(
        "= T\n:example-caption: 'Sample'\n:listing-caption: \"Code\"\n\n.A\n[example]\none\n\n.B\n[listing]\ntwo\n\n.C\n[listing,caption=\"'Snippet': \"]\nthree\n",
        &Options::default(),
    )?;
    let document = parsed.document();
    let blocks: Vec<_> = document.blocks().collect();
    let labels: Vec<_> = blocks
        .iter()
        .filter_map(|block| match caption(document, block)? {
            Caption::Numbered { label, .. }
            | Caption::Custom(label)
            | Caption::CustomContent(label) => Some(label),
            Caption::Unnumbered => None,
        })
        .collect();

    assert_eq!(
        labels,
        vec![
            "'Sample'".to_string(),
            "\"Code\"".to_string(),
            "'Snippet': ".to_string(),
        ]
    );
    Ok(())
}

#[test]
fn a_bare_caption_marker_is_ignored() -> Result<(), Error> {
    // `[listing,caption]` leaves a stray positional that asciidoctor ignores; only `caption=`
    // gives an empty custom caption. A bare marker must not swallow the label or the ordinal.
    let parsed = parse(
        "= T\n:listing-caption: Listing\n\n.Bare marker\n[listing,caption]\none\n\n.Next\n[listing]\ntwo\n\n.Empty value\n[listing,caption=]\nthree\n",
        &Options::default(),
    )?;
    let document = parsed.document();
    let blocks: Vec<_> = document.blocks().collect();
    let captions: Vec<_> = blocks
        .iter()
        .filter_map(|block| caption(document, block))
        .collect();

    assert_eq!(
        captions,
        vec![
            Caption::Numbered {
                kind: CaptionKind::Listing,
                label: "Listing".into(),
                number: NonZeroU32::new(1),
            },
            Caption::Numbered {
                kind: CaptionKind::Listing,
                label: "Listing".into(),
                number: NonZeroU32::new(2),
            },
            Caption::CustomContent(String::new()),
        ]
    );
    Ok(())
}

#[test]
fn generated_blocks_carry_no_caption() -> Result<(), Error> {
    // Nothing knows the attributes at a source position a block never had, so a converter's own
    // fallback owns it.
    let mut registry = Registry::builder();
    registry.register_block_style(BlockStyle::raw(
        "generated",
        [RawBlockContext::Listing],
        || |_: RawBlockInput<'_>| Ok(Some(BlockBuilder::paragraph("Generated."))),
    ))?;
    let parsed = registry
        .build()
        .parse(
            "= T\n\n.Generated\n[generated]\n----\nc\n----\n",
            &Options::default(),
        )?
        .finish()?;
    let document = parsed.document();
    let block = document.blocks().next().ok_or("expected a block")?;
    assert!(matches!(block.kind(), BlockKind::Paragraph(_)));
    assert!(block.metadata().title().is_some());
    assert_eq!(caption(document, &block), None);
    Ok(())
}

#[test]
fn parsed_blocks_carry_their_caption() -> Result<(), Error> {
    let parsed = parse("= T\n\n.Parsed\n====\nc\n====\n", &Options::default())?;
    let document = parsed.document();
    let blocks: Vec<_> = document.blocks().collect();
    let block = blocks.first().ok_or("expected a block")?;
    assert!(caption(document, block).is_some());
    assert_eq!(document.highest_caption_number(CaptionKind::Example), 1);
    assert_eq!(document.highest_caption_number(CaptionKind::Listing), 0);
    Ok(())
}

#[test]
fn an_empty_element_caption_takes_no_prefix_and_no_ordinal() -> Result<(), Error> {
    let parsed = parse(
        "= T\n\n.Empty\n[example,caption=]\none\n\n.After\n[example]\ntwo\n",
        &Options::default(),
    )?;
    let document = parsed.document();
    let blocks: Vec<_> = document.blocks().collect();
    let [empty, after] = blocks.as_slice() else {
        return Err(format!("expected two blocks, got {blocks:?}").into());
    };

    assert_eq!(
        caption(document, empty),
        Some(Caption::CustomContent(String::new()))
    );
    assert_eq!(numbered(document, after).and_then(|(_, _, n)| n), Some(1));
    Ok(())
}

#[test]
fn caption_labels_come_from_api_supplied_attributes() -> Result<(), Error> {
    let mut attributes = std::collections::HashMap::<
        std::borrow::Cow<'_, str>,
        acdc_parser::AttributeValue<'_>,
    >::new();
    attributes.insert("example-caption".into(), AttributeValue::from("Sample"));
    let parsed = parse(
        "= T\n\n.Titled\n====\nc\n====\n",
        &Options::builder().with_attributes(attributes).build()?,
    )?;
    let document = parsed.document();
    let blocks: Vec<_> = document.blocks().collect();
    let block = blocks.first().ok_or("expected a block")?;
    assert_eq!(
        numbered(document, block),
        Some((CaptionKind::Example, "Sample".to_string(), Some(1)))
    );
    Ok(())
}

/// Each container that can hold blocks holds a captioned one, checked one container at a
/// time so a gap cannot hide behind another container's number.
///
/// This pins the *read-back* walk (`visit_captions`, behind `DocumentRef::highest_caption_number`).
/// Each document below has exactly one numbered block, so a container missing from that walk
/// reads back 0 rather than 1. Checking them together would not work: the read-back returns the
/// highest number, not a count, so a missing container is invisible unless it happened to hold
/// the highest one.
#[test]
fn every_container_is_read_back() -> Result<(), Error> {
    let containers: [(&str, &str); 13] = [
        ("top level", "= T\n\n.T\n[example]\none\n"),
        ("section", "= T\n\n== Section\n\n.T\n[example]\none\n"),
        (
            "admonition",
            "= T\n\n[NOTE]\n====\n.T\n[example]\none\n====\n",
        ),
        (
            "unordered list item",
            "= T\n\n* Item\n+\n.T\n[example]\none\n",
        ),
        (
            "ordered list item",
            "= T\n\n. Item\n+\n.T\n[example]\none\n",
        ),
        (
            "callout list item",
            "= T\n\n----\ncode <1>\n----\n<1> Callout\n+\n.T\n[example]\none\n",
        ),
        (
            "description list item",
            "= T\n\nterm:: description\n+\n.T\n[example]\none\n",
        ),
        ("example block", "= T\n\n====\n.T\n[example]\none\n====\n"),
        ("open block", "= T\n\n--\n.T\n[example]\none\n--\n"),
        ("sidebar block", "= T\n\n****\n.T\n[example]\none\n****\n"),
        ("quote block", "= T\n\n____\n.T\n[example]\none\n____\n"),
        (
            "table body cell",
            "= T\n\n[cols=\"1a\",options=\"header,footer\"]\n|===\n|header\n\n|.T\n[example]\none\n\n|footer\n|===\n",
        ),
        (
            "table footer cell",
            "= T\n\n[cols=\"1a\",options=\"header,footer\"]\n|===\n|header\n\n|body\n\n|.T\n[example]\none\n|===\n",
        ),
    ];

    for (container, source) in containers {
        let parsed = parse(source, &Options::default())?;
        assert_eq!(
            parsed
                .document()
                .highest_caption_number(CaptionKind::Example),
            1,
            "a captioned block in a {container} is not reached by `visit_captions` in \
             model/caption.rs"
        );
    }
    Ok(())
}

/// The same containers, all in one document, pinning the *numbering* walk
/// (`renumber_captions`). Ordinals are handed out in sequence, so a container that walk never
/// reaches leaves every later block one number short and the highest number falls below the
/// count written below.
///
/// The expected values are literal counts of the captioned blocks in the source, deliberately
/// so that this test does not repeat the traversal it is checking.
#[test]
fn every_container_is_numbered() -> Result<(), Error> {
    const EXAMPLES_IN_SOURCE: u32 = 13;
    const LISTINGS_IN_SOURCE: u32 = 2;

    let source = "\
= Every container
:listing-caption: Listing

.Top level
[example]
top

.Top listing
[listing]
top listing

[NOTE]
====
.In admonition
[example]
admonition
====

* Item
+
.In unordered list
[example]
unordered

. Item
+
.In ordered list
[example]
ordered

term:: description
+
.In description list
[example]
description

----
code <1>
----
<1> Callout
+
.In callout list
[example]
callout

====
.In example block
[example]
example
====

--
.In open block
[example]
open
--

****
.In sidebar
[example]
sidebar
****

____
.In quote
[example]
quote
____

== Section

.In section
[example]
section

.In section listing
[listing]
section listing

[cols=\"1a\",options=\"header,footer\"]
|===
|.In table header
[example]
header

|.In table body
[example]
body

|.In table footer
[example]
footer
|===
";

    let parsed = parse(source, &Options::default())?;
    let document = parsed.document();

    assert_eq!(
        document.highest_caption_number(CaptionKind::Example),
        EXAMPLES_IN_SOURCE,
        "a container is missing from `renumber_captions` in model/caption.rs"
    );
    assert_eq!(
        document.highest_caption_number(CaptionKind::Listing),
        LISTINGS_IN_SOURCE,
        "a container is missing from `renumber_captions` in model/caption.rs"
    );
    Ok(())
}

fn caption_value(caption: Caption) -> Caption {
    if let Caption::CustomContent(text) = caption {
        Caption::Custom(text)
    } else {
        caption
    }
}
