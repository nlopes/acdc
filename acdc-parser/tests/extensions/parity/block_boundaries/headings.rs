use std::fs;

use acdc_parser::{
    CompatibilityMode::{self, Asciidoctor, Draft},
    Options, SafeMode, WarningKind,
    ast::{BlockKind, BlockRef, ElementIdRef, InlineKind, InlineRef},
    extensions::{BlockBuilder, Extension, MacroExecutionContext, MacroInvocation, Registry},
};

use super::{
    super::{assert_streamed_parity_with, first_section_warning, section_levels},
    TestResult, assert_streamed_parity,
};

#[rstest::rstest]
#[case(Asciidoctor, "= Title")]
#[case(Asciidoctor, "# Title")]
#[case(Asciidoctor, "Title\n=====")]
#[case(Draft, "= Title")]
#[case(Draft, "# Title")]
fn body_title_keeps_the_first_paragraph_and_listing(
    #[case] mode: CompatibilityMode,
    #[case] title: &str,
    #[values(
        "[discrete]",
        "[float]",
        "[discrete]\n[.abc]",
        "[discrete]\n[[id]]",
        ":kind: discrete\n[{kind}]",
        "[title=Example]",
        "[title=\"Intro\"]"
    )]
    metadata: &str,
) -> TestResult {
    let source = format!(
        "{metadata}\n{title}\nJane Doe\n----\ncode\n----\n\nAfter.\n\nifdef::author,revdate[Unexpected]"
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let doc = parsed.document();
    assert!(doc.header().is_none(), "{source}");
    assert!(!doc.attributes().contains("author"));
    assert!(!doc.attributes().contains("revdate"));
    assert!(!parsed.preprocessed_source().contains("Unexpected"));
    let mut blocks = doc.blocks().map(BlockRef::kind);
    let first = blocks.next();
    let mut items = Vec::new();
    if metadata.starts_with("[title=") {
        let Some(BlockKind::Section(section)) = first else {
            return Err(format!("missing section in {source}").into());
        };
        assert_eq!(section.level(), 0);
        items.extend(section.blocks().map(BlockRef::kind));
    } else {
        assert!(
            matches!(first, Some(BlockKind::DiscreteHeading(_))),
            "{source}"
        );
        items.extend(blocks);
    }
    assert!(
        matches!(items.as_slice(),
        [BlockKind::Paragraph(p), BlockKind::DelimitedListing(code), BlockKind::Paragraph(after)]
        if p.source_text() == Some("Jane Doe") && code.source_text() == Some("code\n") && after.source_text() == Some("After.")),
        "{source}: {items:?}"
    );
    Ok(())
}

#[rstest::rstest]
fn draft_heading_keeps_its_style_before_a_possible_byline(
    #[values("[style=discrete]", "[discrete]\n[,x]")] metadata: &str,
) -> TestResult {
    let source = format!("{metadata}\n= Title\nJane Doe\n2026: Published");
    let parsed = assert_streamed_parity(&source, Draft)?;
    let doc = parsed.document();
    assert!(doc.header().is_none());
    let mut blocks = doc.blocks().map(BlockRef::kind);
    assert!(matches!(blocks.next(), Some(BlockKind::DiscreteHeading(_))));
    assert!(
        matches!(blocks.next(), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Jane Doe\n2026: Published"))
    );
    Ok(())
}

#[rstest::rstest]
#[case(Asciidoctor, "= Book")]
#[case(Asciidoctor, "Book\n====")]
#[case(Draft, "= Book")]
fn ignored_heading_title_keeps_the_byline(
    #[case] mode: CompatibilityMode,
    #[case] title: &str,
    #[values(
        "[title=None]",
        "[title={v}]",
        "[role=guide,title=None]",
        "[title = None]"
    )]
    metadata: &str,
) -> TestResult {
    let source = format!(
        ":v: None\n{metadata}\n{title}\nJane\nv1, D: Good\n\nifdef::author+revnumber[Present]"
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let doc = parsed.document();
    let header = mode == Asciidoctor;
    assert_eq!(doc.header().is_some(), header, "{source}");
    assert_eq!(
        parsed.preprocessed_source().contains("Present"),
        header,
        "{source}"
    );
    assert_eq!(
        doc.attributes().get("author").and_then(|v| v.text()),
        header.then_some("Jane")
    );
    assert_eq!(
        doc.attributes().get("revnumber").and_then(|v| v.text()),
        header.then_some("1")
    );
    Ok(())
}

#[rstest::rstest]
#[case(Asciidoctor, "= Title")]
#[case(Asciidoctor, "# Title")]
#[case(Asciidoctor, "Title\n=====")]
#[case(Draft, "= Title")]
#[case(Draft, "# Title")]
fn expanded_heading_title_keeps_the_leveloffset_after_the_byline(
    #[case] mode: CompatibilityMode,
    #[case] title: &str,
    #[values("[title={v}]", "[role=guide,title={v}]", "[title=\"{v}\"]")] metadata: &str,
    #[values("", "\n\nifdef::notset[]\nUnused\nendif::[]")] tail: &str,
) -> TestResult {
    let source =
        format!(":v: None\n{metadata}\n{title}\nJane\n:leveloffset: +1\n\n== Last\n\nEnd.{tail}");
    let parsed = assert_streamed_parity(&source, mode)?;
    let doc = parsed.document();
    let byline = mode == Asciidoctor && !metadata.contains('"');
    assert_eq!(doc.header().is_some(), byline, "{source}");
    assert_eq!(
        doc.attributes()
            .get("author")
            .and_then(|value| value.text()),
        byline.then_some("Jane")
    );
    let mut levels = Vec::new();
    section_levels(doc.blocks(), &mut levels);
    if byline {
        assert_eq!(levels, [2], "{source}");
        let warning = first_section_warning(&parsed)?;
        assert_eq!(
            warning.location.start.line,
            u32::try_from(title.lines().count())? + 6
        );
    } else {
        assert_eq!(levels, [0, 1], "{source}");
        assert_eq!(parsed.warnings(), []);
    }
    Ok(())
}

#[rstest::rstest]
fn ignored_heading_title_keeps_the_previous_value(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values(
        "[title=\"None\"]",
        "[title='None']",
        "[title=]",
        "[title=First]\n[title=None]",
        "[title=First,title=None]",
        "[title=none]"
    )]
    metadata: &str,
) -> TestResult {
    let source =
        format!("{metadata}\n= Book\nJane\nv1, D: Good\n\nifdef::author,revnumber[Unexpected]");
    let parsed = assert_streamed_parity(&source, mode)?;
    let doc = parsed.document();
    assert!(doc.header().is_none(), "{source}");
    assert!(!doc.attributes().contains("author"));
    assert!(!doc.attributes().contains("revnumber"));
    assert!(!parsed.preprocessed_source().contains("Unexpected"));
    Ok(())
}

#[rstest::rstest]
#[case(Asciidoctor, "= Title")]
#[case(Asciidoctor, "Title\n=====")]
#[case(Draft, "= Title")]
fn shifted_heading_accepts_an_emitted_blank_at_the_end(
    #[case] mode: CompatibilityMode,
    #[case] title: &str,
    #[values("", "\n", "\n\n")] tail: &str,
) -> TestResult {
    let source = format!(":leveloffset: +1\n{title}\nifndef::skip[ \t ]{tail}");
    let parsed = assert_streamed_parity(&source, mode)?;
    let Some(BlockKind::Section(first)) = parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err(format!("missing first section in {source}").into());
    };
    assert_eq!(first.blocks().count(), 0);
    Ok(())
}

#[rstest::rstest]
#[case(Asciidoctor, "= Title")]
#[case(Asciidoctor, "# Title")]
#[case(Asciidoctor, "Title\n=====")]
#[case(Draft, "= Title")]
#[case(Draft, "# Title")]
fn shifted_heading_keeps_the_entry_after_an_emitted_blank(
    #[case] mode: CompatibilityMode,
    #[case] title: &str,
    #[values("ifndef::skip[  ]", "ifndef::skip[\t]\nifndef::skip[ ]")] blank: &str,
) -> TestResult {
    let source = format!(
        ":leveloffset: +1\n{title}\n{blank}\n:flag: yes\n:leveloffset: -1\n\n=== First\n\nifdef::flag[Used]\nBody."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let doc = parsed.document();
    assert!(doc.header().is_none());
    assert_eq!(
        parsed.preprocessed_source().contains("Used"),
        mode == Asciidoctor
    );
    let Some(BlockKind::Section(first)) = doc.blocks().next().map(BlockRef::kind) else {
        return Err(format!("missing first section in {source}").into());
    };
    assert!(matches!(
        first.blocks().next().map(BlockRef::kind),
        Some(BlockKind::DocumentAttribute(_))
    ));
    assert_eq!(doc.toc_entries().len(), 2);
    assert!(
        matches!(doc.blocks().last().map(BlockRef::kind), Some(BlockKind::Section(section)) if section.level() == 1)
    );
    Ok(())
}

#[rstest::rstest]
#[case(Asciidoctor, "= Title")]
#[case(Asciidoctor, "# Title")]
#[case(Asciidoctor, "Title\n=====")]
#[case(Draft, "= Title")]
#[case(Draft, "# Title")]
fn shifted_heading_keeps_both_body_lines(
    #[case] mode: CompatibilityMode,
    #[case] title: &str,
    #[values(":leveloffset: +1\n", "[#part]\n:leveloffset: +1\n", "")] prefix: &str,
) -> TestResult {
    let mut builder = Options::builder().with_compatibility_mode(mode);
    if prefix.is_empty() {
        builder = builder.with_attribute("leveloffset", "+1");
    }
    let options = builder.build()?;
    for tail in ["", "\n\nifdef::author,revdate[Unexpected]\nBody."] {
        let source = format!("{prefix}{title}\nFirst line\nSecond line{tail}");
        let parsed = assert_streamed_parity_with(&source, &options)?;
        let doc = parsed.document();
        assert!(doc.header().is_none());
        assert!(!doc.attributes().contains("author"));
        assert!(!doc.attributes().contains("revdate"));
        assert!(!parsed.preprocessed_source().contains("Unexpected"));
        let mut blocks = doc.blocks().map(BlockRef::kind);
        if mode == Draft && prefix.starts_with('[') {
            assert!(matches!(
                blocks.next(),
                Some(BlockKind::DocumentAttribute(_))
            ));
        }
        let Some(BlockKind::Section(section)) = blocks.next() else {
            return Err("missing shifted section".into());
        };
        if prefix.starts_with('[') {
            assert_eq!(
                section.metadata().id().ok_or("missing anchor")?.as_str(),
                "part"
            );
        }
        assert_eq!(section.level(), 1);
        assert!(matches!(section.blocks().next().map(BlockRef::kind),
            Some(BlockKind::Paragraph(p)) if p.source_text() == Some("First line\nSecond line")));
        assert_eq!(parsed.warnings(), []);
    }
    Ok(())
}

#[rstest::rstest]
#[case(Asciidoctor, "= Title")]
#[case(Asciidoctor, "Title\n=====")]
#[case(Draft, "= Title")]
fn shifted_heading_does_not_consume_a_listing(
    #[case] mode: CompatibilityMode,
    #[case] title: &str,
) -> TestResult {
    let source = format!(
        ":leveloffset: +1\n{title}\nFirst line\n----\n:active: yes\n----\n\nifdef::active[Unexpected]\nBody."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let doc = parsed.document();
    assert!(!parsed.preprocessed_source().contains("Unexpected"));
    let Some(BlockKind::Section(section)) = doc.blocks().next().map(BlockRef::kind) else {
        return Err("missing shifted section".into());
    };
    assert!(matches!(
        section.blocks().nth(1).map(BlockRef::kind),
        Some(BlockKind::DelimitedListing(_))
    ));
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case(":leveloffset!:", "==", false)]
#[case(":leveloffset: 0", "==", false)]
#[case(":leveloffset: -1", "==", false)]
#[case(":delta: 0\n:leveloffset: {delta}", "==", false)]
#[case(":leveloffset: +1", "=", true)]
#[case(":leveloffset: +1\n:leveloffset: -1", "==", true)]
#[case("////\n:leveloffset!:\n////", "==", true)]
fn shifted_heading_previews_entries_before_choosing_the_parent(
    #[case] entry: &str,
    #[case] marker: &str,
    #[case] nested: bool,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!(":leveloffset: +1\n= Title\n\n[#next]\n{entry}\n{marker} Next\n\nBody.");
    let parsed = assert_streamed_parity(&source, mode)?;
    let doc = parsed.document();
    let sections = |block: BlockRef<'_>| matches!(block.kind(), BlockKind::Section(_));
    let mut roots = doc.blocks().filter(|block| sections(*block));
    let Some(BlockKind::Section(title)) = roots.next().map(BlockRef::kind) else {
        return Err("missing title section".into());
    };
    assert_eq!(title.level(), 1);
    let mut children = title.blocks().filter(|block| sections(*block));
    let next = if nested {
        children.next()
    } else {
        roots.next()
    };
    let Some(BlockKind::Section(next)) = next.map(BlockRef::kind) else {
        return Err("wrong parent for Next".into());
    };
    assert_eq!(next.level(), if nested { 2 } else { 1 });
    assert_eq!(
        next.metadata().id().ok_or("missing next ID")?.as_str(),
        "next"
    );
    assert!(matches!(next.blocks().next().map(BlockRef::kind),
        Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Body.")));
    assert!(roots.next().is_none() && children.next().is_none());
    assert_eq!(doc.toc_entries().len(), 2);
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case(Asciidoctor, "= Next")]
#[case(Asciidoctor, "Next\n====")]
#[case(Draft, "= Next")]
fn shifted_heading_style_sees_only_preceding_entries(
    #[case] mode: CompatibilityMode,
    #[case] heading: &str,
    #[values("[#next]", ".Dot")] prefix: &str,
) -> TestResult {
    let source = format!(
        ":leveloffset: +1\n= Title\n\n{prefix}\n:kind: discrete\n[{{kind}}]\n:kind: changed\n{heading}\n\nBody {{kind}}."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let doc = parsed.document();
    let mut blocks = doc.blocks().map(BlockRef::kind);
    let Some(BlockKind::Section(title)) = blocks.next() else {
        return Err("missing title section".into());
    };
    assert!(blocks.next().is_none());
    let mut children = title.blocks().map(BlockRef::kind);
    assert!(matches!(
        children.next(),
        Some(BlockKind::DocumentAttribute(_))
    ));
    assert!(matches!(
        children.next(),
        Some(BlockKind::DocumentAttribute(_))
    ));
    assert!(matches!(
        children.next(),
        Some(BlockKind::DiscreteHeading(_))
    ));
    let Some(BlockKind::Paragraph(body)) = children.next() else {
        return Err("missing paragraph after the discrete heading".into());
    };
    assert!(
        matches!(body.content().inlines().next().map(InlineRef::kind),
        Some(InlineKind::Plain(text)) if text.text() == "Body changed.")
    );
    assert!(children.next().is_none());
    assert_eq!(doc.toc_entries().len(), 1);
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case(Asciidoctor, "== Next")]
#[case(Asciidoctor, "Next\n----")]
#[case(Draft, "== Next")]
fn dot_title_before_discrete_style_stays_inside_example(
    #[case] mode: CompatibilityMode,
    #[case] heading: &str,
) -> TestResult {
    let source = format!(
        "== Part\n\n====\n.Ignored footnote:ignored[Hidden]\n:kind: discrete\n[{{kind}}]\n{heading}\n\nBody.\n====\n\n== After"
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let doc = parsed.document();
    let mut roots = doc.blocks().map(BlockRef::kind);
    let Some(BlockKind::Section(part)) = roots.next() else {
        return Err("missing parent section".into());
    };
    let Some(BlockKind::DelimitedExample(example)) = part.blocks().next().map(BlockRef::kind)
    else {
        return Err("missing example".into());
    };
    let mut children = example.blocks().map(BlockRef::kind);
    assert!(matches!(
        children.next(),
        Some(BlockKind::DocumentAttribute(_))
    ));
    assert!(matches!(
        children.next(),
        Some(BlockKind::DiscreteHeading(_))
    ));
    assert!(
        matches!(children.next(), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Body."))
    );
    assert!(children.next().is_none());
    assert!(matches!(roots.next(), Some(BlockKind::Section(_))));
    assert!(roots.next().is_none());
    assert_eq!(doc.footnotes().count(), 0);
    assert_eq!(doc.toc_entries().len(), 2);
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case("== Next", "")]
#[case("Text", "\n----\ncode\n----")]
fn rejected_section_in_example_applies_metadata_once(
    #[case] title: &str,
    #[case] listing: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values(".Dot", "[#id]")] prefix: &str,
) -> TestResult {
    let source =
        format!(":a: X\n\n====\n{prefix}\n:a: {{a}}Y\n{title}{listing}\n====\n\nAfter {{a}}.");
    let parsed = assert_streamed_parity(&source, mode)?;
    let doc = parsed.document();
    let mut roots = doc.blocks().map(BlockRef::kind);
    let Some(BlockKind::DelimitedExample(example)) = roots.next() else {
        return Err("missing example".into());
    };
    let mut children = example.blocks().map(BlockRef::kind);
    assert!(matches!(
        children.next(),
        Some(BlockKind::DocumentAttribute(_))
    ));
    assert!(
        matches!(children.next(), Some(BlockKind::Paragraph(p)) if p.source_text() == Some(title))
    );
    if !listing.is_empty() {
        assert!(matches!(
            children.next(),
            Some(BlockKind::DelimitedListing(_))
        ));
    }
    let Some(BlockKind::Paragraph(body)) = roots.next() else {
        return Err("missing paragraph after the example".into());
    };
    assert!(
        matches!(body.content().inlines().next().map(InlineRef::kind),
        Some(InlineKind::Plain(text)) if text.text() == "After XY.")
    );
    assert!(roots.next().is_none());
    assert!(children.next().is_none());
    assert_eq!(doc.toc_entries().len(), 0);
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn rejected_setext_heading_leaves_one_assignment_for_the_list(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = ":a: X\n\n== Part\n\n[#id]\n:a: {a}Y\nT::\n---\n\nAfter {a}.";
    let parsed = assert_streamed_parity(source, mode)?;
    let doc = parsed.document();
    let Some(BlockKind::Section(part)) = doc.blocks().next().map(BlockRef::kind) else {
        return Err("missing parent section".into());
    };
    let mut children = part.blocks().map(BlockRef::kind);
    assert!(matches!(
        children.next(),
        Some(BlockKind::DocumentAttribute(_))
    ));
    assert!(matches!(
        children.next(),
        Some(BlockKind::DescriptionList(_))
    ));
    let Some(BlockKind::Paragraph(body)) = children.next() else {
        return Err("missing paragraph after the list".into());
    };
    assert!(
        matches!(body.content().inlines().next().map(InlineRef::kind),
        Some(InlineKind::Plain(text)) if text.text() == "After XY.")
    );
    assert!(children.next().is_none());
    assert_eq!(doc.toc_entries().len(), 1);
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn setext_underline_after_a_comment_keeps_the_example_in_its_section(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = "== Part\n\n:leveloffset: +1\n// abc\n======\nbody text\n======\n\n== Child\n";
    let parsed = assert_streamed_parity(source, mode)?;
    let mut roots = parsed.document().blocks().map(BlockRef::kind);
    let Some(BlockKind::Section(part)) = roots.next() else {
        return Err("missing parent section".into());
    };
    let mut children = part.blocks().map(BlockRef::kind);
    assert!(matches!(
        children.next(),
        Some(BlockKind::DocumentAttribute(_))
    ));
    assert!(matches!(children.next(), Some(BlockKind::Comment(_))));
    let Some(BlockKind::DelimitedExample(example)) = children.next() else {
        return Err("expected an example inside Part".into());
    };
    assert_eq!(example.source_text(), Some("body text\n"));
    assert!(matches!(children.next(), Some(BlockKind::Section(child)) if child.level() == 2));
    assert!(roots.next().is_none() && children.next().is_none());
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case("T::", "---")]
#[case("T;;", "---")]
#[case("* X", "X\n---")]
#[case("1. A", "A\n---")]
fn discrete_setext_probe_keeps_the_list_text(
    #[case] marker: &str,
    #[case] expected: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("[discrete]", ".Dot\n[float]")] metadata: &str,
) -> TestResult {
    let source = format!("== Parent\n\n{metadata}\n{marker}\n---\n\nAfter.");
    let parsed = assert_streamed_parity(&source, mode)?;
    let Some(BlockKind::Section(parent)) = parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing parent section".into());
    };
    let mut children = parent.blocks();
    let block = children.next().ok_or("missing list")?;
    assert_eq!(
        block.metadata().title().is_some(),
        metadata.starts_with(".Dot")
    );
    let content = match (marker, block.kind()) {
        ("T::" | "T;;", BlockKind::DescriptionList(list)) => list
            .items()
            .next()
            .ok_or("missing term")?
            .definition()
            .ok_or("missing definition")?
            .principal()
            .ok_or("missing list item text")?,
        ("* X", BlockKind::UnorderedList(list)) => {
            list.items().next().ok_or("missing bullet")?.principal()
        }
        ("1. A", BlockKind::OrderedList(list)) => list
            .items()
            .next()
            .ok_or("missing numbered item")?
            .principal(),
        _ => return Err(format!("expected a list for {marker}").into()),
    };
    assert!(matches!(content.inlines().next().map(InlineRef::kind),
        Some(InlineKind::Plain(text)) if text.text() == expected));
    assert!(
        matches!(children.next().map(BlockRef::kind), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("After."))
    );
    assert!(children.next().is_none());
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn discrete_setext_probe_keeps_a_block_macro_and_listing(
    #[values("image::a[]", "audio::a[]", "video::a[]", "toc::[]")] line: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let fence = "-".repeat(line.len());
    let source = format!("== Parent\n\n[discrete]\n{line}\n{fence}\nabc\n{fence}\n\nAfter.");
    let parsed = assert_streamed_parity(&source, mode)?;
    let Some(BlockKind::Section(parent)) = parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing parent section".into());
    };
    let mut children = parent.blocks().map(BlockRef::kind);
    assert!(matches!(
        (line, children.next()),
        ("image::a[]", Some(BlockKind::Image(_)))
            | ("audio::a[]", Some(BlockKind::Audio(_)))
            | ("video::a[]", Some(BlockKind::Video(_)))
            | ("toc::[]", Some(BlockKind::TableOfContents(_)))
    ));
    assert!(
        matches!(children.next(), Some(BlockKind::DelimitedListing(listing)) if listing.source_text() == Some("abc\n"))
    );
    assert!(
        matches!(children.next(), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("After."))
    );
    assert!(children.next().is_none());
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn discrete_setext_probe_keeps_a_fenced_listing_and_its_callout(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = "== Parent\n\n[discrete]\n```ruby\n-------\ncode <1>\n```\n\n.Dot\n[discrete]\n<1> X\n-----\nabc\n-----\n\nAfter.";
    let parsed = assert_streamed_parity(source, mode)?;
    let Some(BlockKind::Section(parent)) = parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing parent section".into());
    };
    let mut children = parent.blocks().map(BlockRef::kind);
    assert!(
        matches!(children.next(), Some(BlockKind::DelimitedListing(listing)) if listing.source_text() == Some("-------\ncode <1>\n"))
    );
    assert!(
        matches!(children.next(), Some(BlockKind::CalloutList(list)) if list.items().count() == 1)
    );
    assert!(
        matches!(children.next(), Some(BlockKind::DelimitedListing(listing)) if listing.source_text() == Some("abc\n"))
    );
    assert!(
        matches!(children.next(), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("After."))
    );
    assert!(children.next().is_none());
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn nested_list_styles_stop_at_the_blank_before_a_heading(
    #[values(
        "* Outer\nItem:: Child",
        ". Outer\nItem:: Child",
        "----\noutput <1>\n----\n\n<1> Child",
        "----\noutput <1>\n----\n\n<1> Outer\nItem:: Child"
    )]
    item: &str,
    #[values(
        "[discrete]",
        "[float]",
        "[discrete#stale]",
        ".Title\n[discrete]",
        "[discrete]\n// note",
        "// note\n[discrete]"
    )]
    metadata: &str,
    #[values("\n", "\n\n")] gap: &str,
) -> TestResult {
    let source = format!("{item}\n{metadata}\n{gap}Heading\n-------\n\nTail.");
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let doc = parsed.document();
    assert_eq!(doc.toc_entries().len(), 1, "{source}");
    let Some(BlockKind::Section(section)) = doc.blocks().last().map(BlockRef::kind) else {
        return Err(format!("missing section in {source}").into());
    };
    assert_eq!(section.level(), 1);
    assert_ne!(
        section.metadata().id().map(ElementIdRef::as_str),
        Some("stale")
    );
    assert!(matches!(section.blocks().next().map(BlockRef::kind),
        Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Tail.")));
    assert_eq!(parsed.warnings(), [], "{source}");
    Ok(())
}

#[rstest::rstest]
#[case("Item:: Child", "\n")]
#[case("Item:: Child", "\n\n")]
#[case("Item:: Child\nSub::: Child", "\n\n")]
#[case("* Outer\nItem:: Child\n", "\n\n")]
fn nested_list_styles_keep_independent_heading_metadata(
    #[case] item: &str,
    #[case] gap: &str,
) -> TestResult {
    let source = format!("{item}\n[discrete]{gap}Heading\n-------\n\nTail.");
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let doc = parsed.document();
    assert_eq!(doc.toc_entries().len(), 0, "{source}");
    assert!(
        doc.blocks()
            .any(|b| matches!(b.kind(), BlockKind::DiscreteHeading(_))),
        "{source}"
    );
    Ok(())
}

#[rstest::rstest]
fn nested_list_styles_keep_an_id_after_the_blank(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = "* Outer\nItem:: Child\n[discrete#stale]\n\n[[new]]\n== Heading\n\nTail.";
    let parsed = assert_streamed_parity(source, mode)?;
    let doc = parsed.document();
    assert_eq!(doc.toc_entries().len(), 1);
    assert!(doc.references().contains("new"));
    assert!(!doc.references().contains("stale"));
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn discrete_setext_preserves_a_listing_after_alternate_block_markers(
    #[values(
        "A. Foo",
        "a.\tFoo",
        "iv) Go",
        "I) Foo",
        "• Foo",
        "T::\tFoo",
        "T;;B;;\tFoo",
        "``` ruby"
    )]
    line: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let fence = "-".repeat(line.chars().count());
    let source = format!("== Parent\n\n[discrete]\n{line}\n{fence}\ncode\n{fence}\n\nAfter.");
    let parsed = assert_streamed_parity(&source, mode)?;
    let Some(BlockKind::Section(parent)) = parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing parent section".into());
    };
    let mut children = parent.blocks().map(BlockRef::kind);
    assert!(
        matches!(children.next(), Some(BlockKind::Paragraph(p)) if p.source_text() == Some(line))
    );
    assert!(
        matches!(children.next(), Some(BlockKind::DelimitedListing(listing)) if listing.source_text() == Some("code\n"))
    );
    assert!(
        matches!(children.next(), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("After."))
    );
    assert!(children.next().is_none());
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn discrete_setext_titles_can_contain_marker_text(
    #[values(
        "*Bold* words",
        "A::B",
        "unknown::a[]",
        "/// abc",
        "Ab. Go",
        "A) Foo",
        "iv)Go",
        "⦿ Foo"
    )]
    title: &str,
) -> TestResult {
    let source = format!(
        "== Parent\n\n[discrete]\n{title}\n{}\n\nAfter.",
        "-".repeat(title.chars().count())
    );
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let Some(BlockKind::Section(parent)) = parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing parent section".into());
    };
    let mut children = parent.blocks().map(BlockRef::kind);
    assert!(matches!(
        children.next(),
        Some(BlockKind::DiscreteHeading(_))
    ));
    assert!(
        matches!(children.next(), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("After."))
    );
    assert!(children.next().is_none());
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn shifted_discrete_heading_does_not_open_a_section(
    #[values("= Five", "Five\n====")] heading: &str,
) -> TestResult {
    let source = format!(":leveloffset: +1\n[discrete]\n{heading}\nFirst line\nSecond line");
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let doc = parsed.document();
    let mut blocks = doc.blocks().map(BlockRef::kind);
    assert!(matches!(blocks.next(), Some(BlockKind::DiscreteHeading(_))));
    assert!(matches!(blocks.next(),
        Some(BlockKind::Paragraph(p)) if p.source_text() == Some("First line\nSecond line")));
    assert_eq!(doc.toc_entries().len(), 0);
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn shifted_setext_section_keeps_following_entry_active(
    #[values("= Doc\n:leveloffset: +1\n\n", ":leveloffset: +1\n")] prefix: &str,
) -> TestResult {
    let source = format!("{prefix}Title\n=====\n:flag: yes\n\nifdef::flag[Used]\nBody.");
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let mut levels = Vec::new();
    section_levels(parsed.document().blocks(), &mut levels);
    assert_eq!(levels, [1]);
    assert!(parsed.preprocessed_source().contains("Used"));
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn body_heading_leaves_the_first_macro_in_the_body(
    #[values(
        ":leveloffset: +1",
        "[discrete]",
        "[float]",
        "[title=Example]",
        ":kind: discrete\n[{kind}]"
    )]
    metadata: &str,
    #[values("= Title", "Title\n=====")] title: &str,
) -> TestResult {
    let mut builder = Registry::builder();
    builder.register(Extension::block_macro(
        "configure",
        |_: &MacroInvocation<'_>, context: &mut MacroExecutionContext| {
            context.set_attribute("seen", "yes");
            Ok(BlockBuilder::paragraph("Configured").into())
        },
    ))?;
    let source = format!("{metadata}\n{title}\nconfigure::[]\n\nifdef::seen[Used]\nBody.");
    let options = Options::builder()
        .with_compatibility_mode(Asciidoctor)
        .build()?;
    let parsed = builder.build().start_session(&source, &options)?.finish()?;
    assert!(parsed.preprocessed_source().contains("Used"));
    if metadata == "[float]" {
        assert!(
            matches!(parsed.warnings(), [warning] if matches!(warning.kind, WarningKind::LegacyFloatDiscreteHeading))
        );
    } else {
        assert_eq!(parsed.warnings(), []);
    }
    Ok(())
}

#[rstest::rstest]
fn shifted_heading_in_an_include_keeps_the_byline_in_the_body(
    #[values("= Title", "Title\n=====")] title: &str,
) -> TestResult {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("part.adoc"),
        format!("{title}\nFirst\nSecond"),
    )?;
    let options = Options::builder()
        .with_safe_mode(SafeMode::Safe)
        .with_compatibility_mode(Asciidoctor)
        .with_base_dir(dir.path())
        .build()?;
    let parsed = assert_streamed_parity_with(
        "include::part.adoc[leveloffset=+1]\n\nifdef::author,revdate[Unexpected]\nBody.",
        &options,
    )?;
    let doc = parsed.document();
    assert!(doc.header().is_none());
    assert!(!parsed.preprocessed_source().contains("Unexpected"));
    let Some(BlockKind::Section(section)) = doc.blocks().next().map(BlockRef::kind) else {
        return Err("missing included section".into());
    };
    assert_eq!(section.level(), 1);
    assert!(matches!(section.blocks().next().map(BlockRef::kind),
        Some(BlockKind::Paragraph(p)) if p.source_text() == Some("First\nSecond")));
    assert_eq!(parsed.warnings(), []);
    Ok(())
}
