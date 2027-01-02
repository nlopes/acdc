use std::fs;

use acdc_parser::{
    CompatibilityMode::{self, Asciidoctor, Draft},
    Options, SafeMode, WarningKind,
    ast::{BlockKind, BlockRef, DescriptionListRef, ElementIdRef, InlineKind, InlineRef},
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
fn eligible_metadata_keeps_the_document_byline(
    #[values("= Title", "Title\n=====")] title: &str,
    #[values(
        "[role=test]",
        "[style=discrete]",
        "[discrete]\n[,x]",
        "[discrete]\n[normal]"
    )]
    metadata: &str,
) -> TestResult {
    let source =
        format!("{metadata}\n{title}\nJane Doe\n2026: Published\n\nifdef::author+revdate[Present]");
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    assert!(parsed.document().header().is_some(), "{source}");
    assert!(parsed.preprocessed_source().contains("Present"));
    assert_eq!(
        parsed
            .document()
            .attributes()
            .get("revdate")
            .and_then(|v| v.text()),
        Some("2026")
    );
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
#[case("[,foo]", true)]
#[case("[,role=x]", true)]
#[case("[,,,]", true)]
#[case("[\"\"]", true)]
#[case("['',foo]", true)]
#[case("[{empty},foo]", true)]
#[case("[{empty}]", false)]
#[case("[]", false)]
#[case("[role=x,]", false)]
#[case("[#target,foo]", false)]
#[case("[.role,foo]", false)]
fn stacked_discrete_styles_distinguish_empty_and_omitted_slots(
    #[case] attributes: &str,
    #[case] clears: bool,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let headings: &[&str] = if mode == Draft {
        &["== Test"]
    } else {
        &["== Test", "Test\n----", "Test\n~~~~"]
    };
    for heading in headings {
        let source = format!("== Parent\n\n[discrete]\n{attributes}\n{heading}\n\nAfter.");
        let parsed = assert_streamed_parity(&source, mode)?;
        let doc = parsed.document();
        let mut roots = doc.blocks().map(BlockRef::kind);
        let Some(BlockKind::Section(parent)) = roots.next() else {
            return Err("missing parent section".into());
        };
        let mut children = parent.blocks().map(BlockRef::kind);
        let body = if clears && mode == Asciidoctor {
            let nested = heading.ends_with("~~~~");
            let test = if nested {
                children.next()
            } else {
                roots.next()
            };
            let Some(BlockKind::Section(test)) = test else {
                return Err(format!("missing section in {source}").into());
            };
            assert_eq!(doc.toc_entries().len(), 2);
            assert_eq!(test.level(), if nested { 2 } else { 1 });
            test.blocks().next().map(BlockRef::kind)
        } else {
            assert_eq!(doc.toc_entries().len(), 1);
            assert!(
                matches!(children.next(), Some(BlockKind::DiscreteHeading(_))),
                "{source}"
            );
            children.next()
        };
        assert!(matches!(body, Some(BlockKind::Paragraph(p)) if p.source_text() == Some("After.")));
        assert!(roots.next().is_none() && children.next().is_none());
        assert_eq!(parsed.warnings(), []);
    }
    Ok(())
}

#[rstest::rstest]
fn cleared_heading_style_keeps_title_syntax_in_list_paragraphs(
    #[values("[,x]", "[\"\"]", "[paragraph]")] attributes: &str,
    #[values("\n+\n", "\n+\n\n")] gap: &str,
    #[values("Foo\n---", "Foo\n~~~", "Foo\n^^^", "== Foo", "## Foo")] title: &str,
) -> TestResult {
    let source = format!("== Parent\n\n* X{gap}[discrete]\n{attributes}\n{title}\n\nAfter.");
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let doc = parsed.document();
    assert_eq!(doc.toc_entries().len(), 1, "{source}");
    let mut roots = doc.blocks().map(BlockRef::kind);
    let Some(BlockKind::Section(parent)) = roots.next() else {
        return Err("missing parent section".into());
    };
    let mut children = parent.blocks().map(BlockRef::kind);
    let Some(BlockKind::UnorderedList(list)) = children.next() else {
        return Err("missing list".into());
    };
    let item = list.items().next().ok_or("missing item")?;
    let Some(BlockKind::Paragraph(body)) = item.blocks().next().map(BlockRef::kind) else {
        return Err(format!("missing attached paragraph in {source}").into());
    };
    assert_eq!(body.source_text(), Some(title));
    assert!(
        matches!(children.next(), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("After."))
    );
    assert!(children.next().is_none() && roots.next().is_none());
    Ok(())
}

#[rstest::rstest]
fn setext_lookahead_keeps_the_next_list_item_after_a_continuation(
    #[values("\n+\n", "\n+\n\n", "\n\n+\n\n", "\n+  \n\n")] gap: &str,
    #[values("[,x]", "[\"\"]", "[paragraph]", "// Note\n[,x]")] attributes: &str,
    #[values("* B\n---", "* More\n------\ncode\n------")] next: &str,
) -> TestResult {
    let source = format!("== Parent\n\n* A{gap}[discrete]\n{attributes}\n{next}\n\nAfter.");
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let doc = parsed.document();
    assert_eq!(doc.toc_entries().len(), 1, "{source}");
    let Some(BlockKind::Section(parent)) = doc.blocks().next().map(BlockRef::kind) else {
        return Err("missing parent section".into());
    };
    let mut children = parent.blocks().map(BlockRef::kind);
    let Some(BlockKind::UnorderedList(list)) = children.next() else {
        return Err(format!("missing list in {source}").into());
    };
    assert_eq!(list.items().count(), 2, "{source}");
    assert!(
        matches!(children.last(), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("After."))
    );
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn setext_lookahead_recognizes_a_heading_after_the_list_ends(
    #[values("\n\n", "\n+\n\n\n")] gap: &str,
) -> TestResult {
    let source = format!("== Parent\n\n* A{gap}[discrete]\n[,x]\n* B\n---\n\nAfter.");
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let doc = parsed.document();
    assert_eq!(doc.toc_entries().len(), 2, "{source}");
    let Some(BlockKind::Section(section)) = doc.blocks().nth(1).map(BlockRef::kind) else {
        return Err(format!("missing second section in {source}").into());
    };
    assert!(
        matches!(section.blocks().next().map(BlockRef::kind), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("After."))
    );
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn detached_heading_style_leaves_a_separate_callout_list(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("*", ".")] marker: &str,
    #[values("[discrete]", "[float]")] metadata: &str,
) -> TestResult {
    let source =
        format!("----\noutput <1>\n----\n\n{marker} First\n+\n\n{metadata}\n\n\n<1> Next\n");
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut roots = parsed.document().blocks().map(BlockRef::kind);
    assert!(
        matches!(roots.next(), Some(BlockKind::DelimitedListing(_))),
        "{source}"
    );
    let item = match roots.next() {
        Some(BlockKind::UnorderedList(list)) => list.items().next(),
        Some(BlockKind::OrderedList(list)) => list.items().next(),
        _ => return Err(format!("missing parent list in {source}").into()),
    };
    assert!(
        item.ok_or("missing first item")?.blocks().next().is_none(),
        "{source}"
    );
    let Some(BlockKind::CalloutList(callouts)) = roots.next() else {
        return Err(format!("missing sibling callout list in {source}").into());
    };
    assert_eq!(callouts.items().count(), 1, "{source}");
    assert!(roots.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), [], "{source}");
    Ok(())
}

#[rstest::rstest]
fn detached_heading_after_metadata_on_both_sides_of_a_comment(
    #[values("* First", ". First", "Term:: First")] parent: &str,
    #[values("[]", "[.red]")] metadata: &str,
    #[values("// Note", "////\nNote\n////")] comment: &str,
    #[values("Main\n----", "== Main")] heading: &str,
) -> TestResult {
    let source =
        format!("{parent}\n+\n\n{metadata}\n{comment}\n[%hardbreaks]\n\n{heading}\n\nText.");
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let doc = parsed.document();
    assert_eq!(doc.toc_entries().len(), 1, "{source}");
    let Some(BlockKind::Section(section)) = doc.blocks().last().map(BlockRef::kind) else {
        return Err(format!("missing section in {source}").into());
    };
    assert_eq!(section.level(), 1, "{source}");
    assert_eq!(
        section.metadata().id().map(ElementIdRef::as_str),
        Some("_main"),
        "{source}"
    );
    let mut blocks = section.blocks().map(BlockRef::kind);
    assert!(
        matches!(blocks.next(), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Text.")),
        "{source}"
    );
    assert!(blocks.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), [], "{source}");
    Ok(())
}

#[rstest::rstest]
fn detached_heading_style_preserves_the_anchor_before_a_callout_comment(
    #[values("// Later", "////\nLater\n////")] comment: &str,
) -> TestResult {
    let source = format!(
        "----\noutput <1>\n----\n\nTerm:: First\n+\n\n[.red]\n// Note\n[#next]\n\n\n{comment}\n<1> Next"
    );
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let callout = parsed
        .document()
        .blocks()
        .last()
        .ok_or("missing callout list")?;
    assert!(
        matches!(callout.kind(), BlockKind::CalloutList(_)),
        "{source}"
    );
    assert_eq!(
        callout.metadata().id().map(ElementIdRef::as_str),
        Some("next"),
        "{source}"
    );
    assert!(!callout.metadata().roles().contains("red"), "{source}");
    assert_eq!(parsed.warnings(), [], "{source}");
    Ok(())
}

#[rstest::rstest]
fn setext_lookahead_returns_the_list_after_a_nested_callout(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("*", ".")] marker: &str,
    #[values("[#next]", "[[next]]", "[.new]")] metadata: &str,
    #[values("New:: D", "New:::: D")] term: &str,
) -> TestResult {
    let line = "-".repeat(term.len());
    let source = format!(
        "{marker} A\n+\n----\ncode <1>\n----\n<1> B\n+\n\n{metadata}\n{term}\n{line}\ncode\n{line}\n\nTail."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut roots = parsed.document().blocks().map(BlockRef::kind);
    let item = match roots.next() {
        Some(BlockKind::UnorderedList(list)) => list.items().next(),
        Some(BlockKind::OrderedList(list)) => list.items().next(),
        _ => return Err(format!("missing parent list in {source}").into()),
    };
    let mut blocks = item.ok_or("missing first item")?.blocks();
    assert!(matches!(
        blocks.next().map(BlockRef::kind),
        Some(BlockKind::DelimitedListing(_))
    ));
    let Some(BlockKind::CalloutList(callouts)) = blocks.next().map(BlockRef::kind) else {
        return Err(format!("missing callout list in {source}").into());
    };
    let mut callouts = callouts.items();
    assert!(
        callouts
            .next()
            .ok_or("missing callout")?
            .blocks()
            .next()
            .is_none()
    );
    assert!(callouts.next().is_none());
    let next = blocks.next().ok_or("missing description list")?;
    assert!(
        matches!(next.kind(), BlockKind::DescriptionList(_)),
        "{source}"
    );
    if metadata == "[.new]" {
        assert!(next.metadata().roles().contains("new"), "{source}");
    } else {
        assert_eq!(
            next.metadata().id().map(ElementIdRef::as_str),
            Some("next"),
            "{source}"
        );
    }
    assert!(blocks.next().is_none(), "{source}");
    assert!(
        matches!(roots.next(), Some(BlockKind::DelimitedListing(listing)) if listing.source_text() == Some("code\n")),
        "{source}"
    );
    assert!(
        matches!(roots.next(), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Tail.")),
        "{source}"
    );
    assert!(roots.next().is_none());
    assert_eq!(parsed.warnings(), [], "{source}");
    Ok(())
}

#[rstest::rstest]
fn returned_list_metadata_stays_with_the_second_list(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("*", ".")] first: &str,
    #[values("*", ".")] next: &str,
) -> TestResult {
    let source = format!("Term:: A\n{first} B\n\n+\n\n[.red]\n{next} C\n\nAfter.");
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut roots = parsed.document().blocks().map(BlockRef::kind);
    let Some(BlockKind::DescriptionList(list)) = roots.next() else {
        return Err("missing description list".into());
    };
    let mut blocks = first_definition_blocks(list)?;
    for (marker, red) in [(first, false), (next, true)] {
        let block = blocks.next().ok_or("missing nested list")?;
        assert_eq!(block.metadata().roles().contains("red"), red, "{source}");
        let count = match (marker, block.kind()) {
            ("*", BlockKind::UnorderedList(list)) => list.items().count(),
            (".", BlockKind::OrderedList(list)) => list.items().count(),
            _ => return Err(format!("wrong list type in {source}").into()),
        };
        assert_eq!(count, 1, "{source}");
    }
    assert!(blocks.next().is_none(), "{source}");
    assert!(
        matches!(roots.next(), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("After."))
    );
    assert!(roots.next().is_none());
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case("// Note\n[#next]\nNext:: B", false)]
#[case("// Note\n\n[#next]\nNext:: B", false)]
#[case("// Note\n[#next]\n// More\n* Next", false)]
#[case("// Note\n\n<1> B", true)]
#[case("\n\n<1> B", true)]
fn detached_heading_lookahead_discards_the_entry_before_a_separate_list(
    #[case] following: &str,
    #[case] callout: bool,
    #[values("Term:: A", "Term:: A\n* Child")] item: &str,
) -> TestResult {
    let prefix = if callout {
        "----\noutput <1>\n----\n\n"
    } else {
        ""
    };
    let source = format!("{prefix}{item}\n+\n\n:flag: yes\n{following}\n\nTail. {{flag}}");
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let doc = parsed.document();
    assert!(!doc.attributes().contains("flag"), "{source}");
    let mut roots = doc.blocks();
    if callout {
        assert!(matches!(
            roots.next().map(BlockRef::kind),
            Some(BlockKind::DelimitedListing(_))
        ));
    }
    assert!(matches!(
        roots.next().map(BlockRef::kind),
        Some(BlockKind::DescriptionList(_))
    ));
    let next = roots.next().ok_or("missing separate list")?;
    if callout {
        assert!(matches!(next.kind(), BlockKind::CalloutList(_)), "{source}");
    } else {
        assert!(
            matches!(
                next.kind(),
                BlockKind::DescriptionList(_) | BlockKind::UnorderedList(_)
            ),
            "{source}"
        );
        assert_eq!(
            next.metadata().id().map(ElementIdRef::as_str),
            Some("next"),
            "{source}"
        );
    }
    assert!(
        matches!(roots.next().map(BlockRef::kind),
        Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Tail. {flag}")),
        "{source}"
    );
    assert!(roots.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), [], "{source}");
    Ok(())
}

fn first_definition_blocks(
    list: DescriptionListRef<'_>,
) -> Result<impl Iterator<Item = BlockRef<'_>>, &'static str> {
    Ok(list
        .items()
        .next()
        .ok_or("missing term")?
        .definition()
        .ok_or("missing definition")?
        .blocks())
}

#[rstest::rstest]
fn detached_heading_lookahead_keeps_the_anchor_after_a_comment_and_entry(
    #[values("*", ".")] first: &str,
    #[values("*", ".")] second: &str,
    #[values("// Note", "////\nNote\n////")] comment: &str,
    #[values(":flag: yes", ".Old", "[#old]")] metadata: &str,
) -> TestResult {
    let source = format!(
        "{first} A\n+\n\n[]\n{comment}\n{metadata}\n\n[#next]\n{second} Next\n\nSee <<next>>."
    );
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let doc = parsed.document();
    let mut roots = doc.blocks();
    for (marker, id) in [(first, None), (second, Some("next"))] {
        let block = roots.next().ok_or("missing list")?;
        let item = match (marker, block.kind()) {
            ("*", BlockKind::UnorderedList(list)) if list.items().count() == 1 => {
                list.items().next()
            }
            (".", BlockKind::OrderedList(list)) if list.items().count() == 1 => list.items().next(),
            _ => return Err(format!("expected a separate list in {source}").into()),
        };
        assert!(
            item.ok_or("missing item")?.blocks().next().is_none(),
            "{source}"
        );
        assert_eq!(
            block.metadata().id().map(ElementIdRef::as_str),
            id,
            "{source}"
        );
        assert!(block.metadata().title().is_none(), "{source}");
    }
    assert!(
        matches!(roots.next().map(BlockRef::kind),
        Some(BlockKind::Paragraph(p)) if p.source_text() == Some("See <<next>>.")),
        "{source}"
    );
    assert!(roots.next().is_none(), "{source}");
    assert!(!doc.attributes().contains("flag"), "{source}");
    assert_eq!(parsed.warnings(), [], "{source}");
    Ok(())
}

#[rstest::rstest]
fn detached_heading_after_a_comment_can_start_with_a_list_marker(
    #[values("* A", "* A\nTerm:: B", ". A\nTerm:: B")] parent: &str,
    #[values("* Next", "** Next", "Next:: B", "Next::: B")] title: &str,
    #[values("// Note", "////\nNote\n////")] comment: &str,
    #[values("[discrete]", "[float]")] style: &str,
) -> TestResult {
    let underline = "-".repeat(title.len());
    let source = format!("{parent}\n+\n\n{style}\n\n\n{comment}\n{title}\n{underline}\n\nTail.");
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let doc = parsed.document();
    assert_eq!(doc.toc_entries().len(), 1, "{source}");
    let Some(BlockKind::Section(section)) = doc.blocks().last().map(BlockRef::kind) else {
        return Err(format!("missing section in {source}").into());
    };
    assert_eq!(section.level(), 1, "{source}");
    assert!(
        matches!(section.blocks().next().map(BlockRef::kind),
        Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Tail.")),
        "{source}"
    );
    assert_eq!(parsed.warnings(), [], "{source}");
    Ok(())
}

#[rstest::rstest]
#[case(Asciidoctor, "[]\n// Note\n.Title\n[[next]]")]
#[case(Asciidoctor, "[.old]\n////\nA\n////\n.Title\n// More\n[#next]")]
#[case(Asciidoctor, "[]\n// Note\n:entry: value\n.Title\n[[next]]")]
#[case(Draft, "[]\n// Note\n.Title\n[[next]]")]
fn sibling_description_list_keeps_its_anchor_after_a_comment_and_title(
    #[case] mode: CompatibilityMode,
    #[case] metadata: &str,
    #[values("*", ".")] marker: &str,
) -> TestResult {
    assert_sibling_description_list(mode, marker, metadata, "")
}

#[rstest::rstest]
#[case(Asciidoctor, "[]\n// Note\n[[next]]", "\n.Title")]
#[case(
    Asciidoctor,
    "[.old]\n////\nA\n////\n[#next]",
    "\n:entry: value\n.Title"
)]
#[case(Asciidoctor, "[]\n// Note\n[[next]]", "\n.Title\n:entry: value")]
#[case(Draft, "[]\n// Note\n[[next]]", "\n.Title")]
#[case(Draft, "[]\n// Note\n[#next]", "\n.Title\n:entry: value")]
fn sibling_description_list_keeps_its_anchor_before_a_title(
    #[case] mode: CompatibilityMode,
    #[case] metadata: &str,
    #[case] after_anchor: &str,
    #[values("*", ".", "<1>")] marker: &str,
) -> TestResult {
    assert_sibling_description_list(mode, marker, metadata, after_anchor)
}

fn assert_sibling_description_list(
    mode: CompatibilityMode,
    marker: &str,
    metadata: &str,
    after_anchor: &str,
) -> TestResult {
    let code = if marker == "<1>" {
        "----\noutput <1>\n----\n\n"
    } else {
        ""
    };
    let source =
        format!("{code}{marker} A\nB:: X\n+\n\n{metadata}{after_anchor}\nC:: Y\n\n<<next>>");
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut roots = parsed.document().blocks();
    if !code.is_empty() {
        assert!(matches!(
            roots.next().map(BlockRef::kind),
            Some(BlockKind::DelimitedListing(_))
        ));
    }
    let blocks: Vec<_> = match roots.next().map(BlockRef::kind) {
        Some(BlockKind::UnorderedList(list)) => list
            .items()
            .next()
            .ok_or("missing item")?
            .blocks()
            .collect(),
        Some(BlockKind::OrderedList(list)) => list
            .items()
            .next()
            .ok_or("missing item")?
            .blocks()
            .collect(),
        Some(BlockKind::CalloutList(list)) => list
            .items()
            .next()
            .ok_or("missing callout")?
            .blocks()
            .collect(),
        _ => return Err(format!("missing parent list in {source}").into()),
    };
    let mut children = blocks.into_iter();
    assert!(
        matches!(children.next().map(BlockRef::kind),
            Some(BlockKind::DescriptionList(list)) if list.items().count() == 1),
        "{source}"
    );
    let mut next_block = || {
        if mode == Draft {
            roots.next()
        } else {
            children.next()
        }
    };
    if after_anchor.contains(":entry:") {
        assert!(
            matches!(next_block().map(BlockRef::kind),
                Some(BlockKind::DocumentAttribute(entry)) if entry.name() == "entry"),
            "{source}"
        );
    }
    let next = next_block().ok_or("missing second description list")?;
    assert!(
        matches!(next.kind(), BlockKind::DescriptionList(list) if list.items().count() == 1),
        "{source}"
    );
    assert_eq!(
        next.metadata().id().map(ElementIdRef::as_str),
        Some("next"),
        "{source}"
    );
    let title = next.metadata().title();
    if mode == Draft || after_anchor.contains(".Title") {
        assert!(
            matches!(title.and_then(|t| t.inlines().next()).map(InlineRef::kind),
                Some(InlineKind::Plain(text)) if text.text() == "Title"),
            "{source}"
        );
    } else {
        assert!(title.is_none(), "{source}");
    }
    assert!(!next.metadata().roles().contains("old"), "{source}");
    assert!(children.next().is_none(), "{source}");
    assert!(
        matches!(roots.next().map(BlockRef::kind),
            Some(BlockKind::Paragraph(p)) if p.source_text() == Some("<<next>>")),
        "{source}"
    );
    assert!(roots.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), [], "{source}");
    Ok(())
}

#[rstest::rstest]
fn detached_heading_lookahead_keeps_sibling_description_lists_in_the_parent(
    #[values("*", ".")] marker: &str,
    #[values("[]", ":flag: yes")] entry: &str,
    #[values("", "// Note\n", "////\nNote\n////\n")] comment: &str,
    #[values(
        "",
        "// More\n",
        "// More\n[.role]\n",
        "\n",
        "// More\n\n",
        "// More\n[.role]\n\n"
    )]
    after: &str,
) -> TestResult {
    let source =
        format!("{marker} A\nTerm:: B\n+\n\n{entry}\n{comment}[#next]\n{after}New:: C\n\nTail.");
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let mut roots = parsed.document().blocks().map(BlockRef::kind);
    let item = match roots.next() {
        Some(BlockKind::UnorderedList(list)) => list.items().next(),
        Some(BlockKind::OrderedList(list)) => list.items().next(),
        _ => return Err(format!("missing parent list in {source}").into()),
    };
    let mut children = item.ok_or("missing list item")?.blocks();
    let first = children.next().ok_or("missing first description list")?;
    let BlockKind::DescriptionList(list) = first.kind() else {
        return Err(format!("expected description list in {source}").into());
    };
    assert!(first.metadata().id().is_none(), "{source}");
    // A comment separates the list attributes on either side of it.
    if comment.is_empty() && !after.contains(".role") {
        assert_eq!(list.items().count(), 2, "{source}");
    } else {
        assert_eq!(list.items().count(), 1, "{source}");
        let next = children.next().ok_or("missing second description list")?;
        assert!(
            matches!(next.kind(), BlockKind::DescriptionList(list) if list.items().count() == 1),
            "{source}"
        );
        assert_eq!(
            next.metadata().roles().contains("role"),
            after.contains(".role"),
            "{source}"
        );
        assert_eq!(
            next.metadata().id().map(ElementIdRef::as_str),
            (!comment.is_empty()).then_some("next"),
            "{source}"
        );
    }
    assert!(children.next().is_none(), "{source}");
    assert!(
        matches!(roots.next(), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Tail.")),
        "{source}"
    );
    assert!(roots.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), [], "{source}");
    Ok(())
}

#[rstest::rstest]
fn returned_list_after_interrupted_attributes_starts_outside_the_definition(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("* inner", ". inner")] item: &str,
    #[values("B::: next", "+\nbody")] attachment: &str,
    #[values("[#next]", "[[next]]")] anchor: &str,
    #[values(". number", "** nested", "E::: inner", "J;; suffix")] next: &str,
) -> TestResult {
    let source =
        format!("A:: body\n{item}\n{attachment}\n[.red]\n// Note\n{anchor}\n{next}\n\nTail.");
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut roots = parsed.document().blocks();
    let Some(BlockKind::DescriptionList(list)) = roots.next().map(BlockRef::kind) else {
        return Err(format!("missing definition in {source}").into());
    };
    let mut blocks = first_definition_blocks(list)?;
    let first = match blocks.next().map(BlockRef::kind) {
        Some(BlockKind::OrderedList(list)) => list.items().next(),
        Some(BlockKind::UnorderedList(list)) => list.items().next(),
        _ => return Err(format!("missing inner list in {source}").into()),
    };
    assert!(blocks.next().is_none(), "{source}");
    let mut attached = first.ok_or("missing first item")?.blocks();
    assert!(
        matches!(
            (attachment, attached.next().map(BlockRef::kind)),
            ("B::: next", Some(BlockKind::DescriptionList(_)))
                | ("+\nbody", Some(BlockKind::Paragraph(_)))
        ),
        "{source}"
    );
    assert!(attached.next().is_none(), "{source}");
    let separate = roots.next().ok_or("missing separate list")?;
    assert!(
        matches!(
            (next, separate.kind()),
            (". number", BlockKind::OrderedList(_))
                | ("** nested", BlockKind::UnorderedList(_))
                | ("E::: inner" | "J;; suffix", BlockKind::DescriptionList(_))
        ),
        "{source}"
    );
    assert_eq!(
        separate.metadata().id().map(ElementIdRef::as_str),
        Some("next"),
        "{source}"
    );
    assert!(separate.metadata().roles().contains("red"), "{source}");
    assert!(
        matches!(roots.next().map(BlockRef::kind), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Tail.")),
        "{source}"
    );
    assert!(roots.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), [], "{source}");
    Ok(())
}

#[rstest::rstest]
#[case("*", ".", "\n", "", "Next::: item")]
#[case(".", "*", "\n\n", "", "Next;; item")]
#[case("*", ".", "", "// Note\n", "Next:: item")]
#[case(".", "*", "", "// Note\n", "Next:: item")]
fn returned_list_anchor_reaches_the_outer_item(
    #[case] outer: &str,
    #[case] inner: &str,
    #[case] gap: &str,
    #[case] comment: &str,
    #[case] next: &str,
    #[values("[#next]", "[[next]]")] anchor: &str,
) -> TestResult {
    let source = format!(
        "{outer} top\nA:: body\n{inner} inner\n{gap}+\n\n[.red]\n{comment}{anchor}\n{next}\n\nTail."
    );
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let mut roots = parsed.document().blocks().map(BlockRef::kind);
    let item = match roots.next() {
        Some(BlockKind::UnorderedList(list)) => list.items().next(),
        Some(BlockKind::OrderedList(list)) => list.items().next(),
        _ => return Err(format!("missing parent in {source}").into()),
    };
    let mut blocks = item.ok_or("missing outer item")?.blocks();
    let Some(BlockKind::DescriptionList(first)) = blocks.next().map(BlockRef::kind) else {
        return Err(format!("missing first definition in {source}").into());
    };
    assert_eq!(first.items().count(), 1, "{source}");
    let mut children = first_definition_blocks(first)?;
    assert!(
        matches!(
            children.next().map(BlockRef::kind),
            Some(BlockKind::OrderedList(_) | BlockKind::UnorderedList(_))
        ),
        "{source}"
    );
    assert!(children.next().is_none(), "{source}");
    let second = blocks.next().ok_or("missing second definition")?;
    assert!(
        matches!(second.kind(), BlockKind::DescriptionList(_)),
        "{source}"
    );
    assert_eq!(
        second.metadata().id().map(ElementIdRef::as_str),
        Some("next"),
        "{source}"
    );
    assert_eq!(
        second.metadata().roles().contains("red"),
        comment.is_empty(),
        "{source}"
    );
    assert!(blocks.next().is_none(), "{source}");
    assert!(
        matches!(roots.next(), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Tail.")),
        "{source}"
    );
    assert!(roots.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), [], "{source}");
    Ok(())
}

#[rstest::rstest]
#[case(
    "A:: parent\n",
    "B::: child\n* inner",
    "",
    ":flag: yes\n// Note\n",
    "Next::: item"
)]
#[case(
    "----\noutput <1>\n----\n\n<1> parent\n",
    "B:: child\n* inner",
    "\n",
    "",
    "Next:: item"
)]
fn returned_list_anchor_survives_nested_definitions(
    #[case] parent: &str,
    #[case] nested: &str,
    #[case] gap: &str,
    #[case] entry: &str,
    #[case] next: &str,
) -> TestResult {
    let source = format!("{parent}{nested}\n{gap}+\n\n{entry}[#next]\n{next}\n\nTail.");
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let mut roots = parsed.document().blocks().map(BlockRef::kind);
    let children: Vec<_> = match roots.next() {
        Some(BlockKind::DescriptionList(list)) => first_definition_blocks(list)?.collect(),
        Some(BlockKind::DelimitedListing(_)) => {
            let Some(BlockKind::CalloutList(list)) = roots.next() else {
                return Err("missing callout list".into());
            };
            list.items()
                .next()
                .ok_or("missing callout")?
                .blocks()
                .collect()
        }
        _ => return Err(format!("missing parent in {source}").into()),
    };
    let [first, second] = children.as_slice() else {
        return Err(format!("expected two child lists in {source}").into());
    };
    assert!(
        matches!(first.kind(), BlockKind::DescriptionList(_)),
        "{source}"
    );
    assert!(first.metadata().id().is_none(), "{source}");
    assert!(
        matches!(second.kind(), BlockKind::DescriptionList(_)),
        "{source}"
    );
    assert_eq!(
        second.metadata().id().map(ElementIdRef::as_str),
        Some("next"),
        "{source}"
    );
    assert!(
        matches!(roots.next(), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Tail.")),
        "{source}"
    );
    assert!(roots.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), [], "{source}");
    Ok(())
}

#[rstest::rstest]
#[case(Asciidoctor, "", "")]
#[case(Asciidoctor, "\n", "")]
#[case(Asciidoctor, "\n\n", "")]
#[case(Asciidoctor, "", "[.red]\n\n")]
#[case(Asciidoctor, "\n", "[.red]\n\n")]
#[case(Asciidoctor, "\n\n", "[.red]\n\n")]
#[case(Draft, "\n", "")]
fn returned_list_counts_blanks_after_the_continuation(
    #[case] mode: CompatibilityMode,
    #[case] extra_blank: &str,
    #[case] style: &str,
    #[values("[#next]", "[[next]]")] anchor: &str,
    #[values("B::: body", "J;; next")] next: &str,
) -> TestResult {
    let source = format!("A:: outer\n* bullet\n+\n\n{style}{extra_blank}{anchor}\n{next}\n\nTail.");
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut roots = parsed.document().blocks();
    let Some(BlockKind::DescriptionList(list)) = roots.next().map(BlockRef::kind) else {
        return Err(format!("missing parent in {source}").into());
    };
    let mut blocks = first_definition_blocks(list)?;
    let Some(BlockKind::UnorderedList(bullets)) = blocks.next().map(BlockRef::kind) else {
        return Err(format!("missing bullet in {source}").into());
    };
    assert!(blocks.next().is_none(), "{source}");
    let mut children = bullets.items().next().ok_or("missing item")?.blocks();
    let nested = extra_blank.is_empty();
    let following = if nested {
        children.next()
    } else {
        roots.next()
    }
    .ok_or_else(|| format!("missing anchored list in {source}"))?;
    assert!(
        matches!(following.kind(), BlockKind::DescriptionList(_)),
        "{source}"
    );
    assert_eq!(
        following.metadata().id().map(ElementIdRef::as_str),
        Some("next"),
        "{source}"
    );
    assert_eq!(
        following.metadata().roles().contains("red"),
        nested && !style.is_empty(),
        "{source}"
    );
    assert!(children.next().is_none(), "{source}");
    assert!(
        matches!(roots.next().map(BlockRef::kind), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Tail.")),
        "{source}"
    );
    assert!(roots.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), [], "{source}");
    Ok(())
}

#[rstest::rstest]
#[case("* B", "\n+\n\n", "[[ref]]\n", "== Heading")]
#[case(". B", "\n+\n\n", "[#ref]\n// Note\n", "## Heading")]
#[case("Term::: B", "\n+\n\n", "[[ref]]\n", "== Heading")]
#[case("* B", "\n\n+\n\n", "[[ref]]\n////\nNote\n////\n", "== Heading")]
#[case("* B", "\n+\n", "[[ref]]\n", "== Heading")]
#[case("<1> B", "+\n\n", "[[ref]]\n", "== Heading")]
fn heading_text_returns_to_the_definition_after_a_child_list(
    #[case] child: &str,
    #[case] continuation: &str,
    #[case] metadata: &str,
    #[case] text: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let listing = if child == "<1> B" {
        "----\noutput <1>\n----\n\n"
    } else {
        ""
    };
    let source = format!("{listing}A:: outer\n{child}\n{continuation}{metadata}{text}\n\nEnd.");
    let parsed = assert_streamed_parity(&source, mode)?;
    let document = parsed.document();
    let mut roots = document.blocks().map(BlockRef::kind);
    if !listing.is_empty() {
        assert!(matches!(roots.next(), Some(BlockKind::DelimitedListing(_))));
    }
    let Some(BlockKind::DescriptionList(list)) = roots.next() else {
        return Err(format!("missing definition in {source}").into());
    };
    let mut blocks = first_definition_blocks(list)?;
    let nested = blocks.next().ok_or("missing child list")?;
    assert!(matches!(
        nested.kind(),
        BlockKind::UnorderedList(_)
            | BlockKind::OrderedList(_)
            | BlockKind::DescriptionList(_)
            | BlockKind::CalloutList(_)
    ));
    assert_eq!(
        nested.location().end().line(),
        u32::try_from(listing.lines().count())? + 2,
        "{source}"
    );
    if metadata.contains("////") {
        assert!(matches!(
            blocks.next().map(BlockRef::kind),
            Some(BlockKind::DelimitedComment(_))
        ));
    }
    let Some(BlockKind::Paragraph(p)) = blocks.next().map(BlockRef::kind) else {
        return Err(format!("missing paragraph after the nested list in {source}").into());
    };
    assert_eq!(p.metadata().id().map(ElementIdRef::as_str), Some("ref"));
    assert_eq!(p.source_text(), Some(text));
    assert!(
        matches!(roots.next(), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("End."))
    );
    assert!(blocks.next().is_none() && roots.next().is_none());
    assert_eq!(document.toc_entries().len(), 0);
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn heading_after_a_second_delimited_comment_keeps_the_last_role(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("", "\n")] blank: &str,
) -> TestResult {
    let source =
        format!("* A\n+\n\n[.old]\n// note\n////\nblock\n////\n[.new]\n{blank}== Heading\n\nEnd.");
    let parsed = assert_streamed_parity(&source, mode)?;
    let doc = parsed.document();
    let Some(BlockKind::Section(section)) = doc.blocks().last().map(BlockRef::kind) else {
        return Err(format!("missing section in {source}").into());
    };
    assert_eq!(doc.toc_entries().len(), 1);
    let roles = section.metadata().roles();
    assert!(!roles.contains("old"));
    assert!(roles.contains("new"));
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case("* A", "[example]\n// note\n[normal]", "")]
#[case(". A", "[.old]\n// note\n[[ref]]", "")]
#[case("* A\n** B\n", "[.old]\n////\nnote\n////\n[[ref]]", "[[next]]\n")]
#[case("----\noutput <1>\n----\n\n<1> A", "[]\n// note\n[%hardbreaks]", "")]
#[case("* A\nB:: b", "[.old]\n// note\n[[ref]]", "// after\n")]
#[case("* A\nB:: b", "[example]\n// note\n[normal]", "////\nafter\n////\n")]
fn section_after_commented_list_metadata_keeps_its_own_id(
    #[case] item: &str,
    #[case] metadata: &str,
    #[case] prefix: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("{item}\n+\n\n{metadata}\n\n{prefix}== Heading\n\nEnd.");
    let parsed = assert_streamed_parity(&source, mode)?;
    let doc = parsed.document();
    assert_eq!(doc.toc_entries().len(), 1, "{source}");
    let Some(BlockKind::Section(section)) = doc.blocks().last().map(BlockRef::kind) else {
        return Err(format!("missing section in {source}").into());
    };
    assert_eq!(section.level(), 1, "{source}");
    let expected = if prefix.starts_with("[[") {
        "next"
    } else {
        "_heading"
    };
    assert_eq!(
        section.metadata().id().map(ElementIdRef::as_str),
        Some(expected),
        "{source}"
    );
    assert!(!doc.references().contains("ref"), "{source}");
    assert!(!section.metadata().roles().contains("old"), "{source}");
    let mut body = section.blocks().map(BlockRef::kind);
    assert!(
        matches!(body.next(), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("End."))
    );
    assert!(body.next().is_none());
    assert_eq!(parsed.warnings(), [], "{source}");
    Ok(())
}

#[rstest::rstest]
#[case(Asciidoctor, "== Heading")]
#[case(Draft, "== Heading")]
#[case(Asciidoctor, "Foo\n---")]
fn returned_heading_after_a_comment_keeps_only_the_final_anchor(
    #[case] mode: CompatibilityMode,
    #[case] text: &str,
) -> TestResult {
    let source = format!("* A\nTerm:: B\n+\n\n[.old]\n// note\n.Title\n[[ref]]\n{text}\n\nEnd.");
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut roots = parsed.document().blocks().map(BlockRef::kind);
    let Some(BlockKind::UnorderedList(list)) = roots.next() else {
        return Err("missing outer list".into());
    };
    let mut blocks = list.items().next().ok_or("missing item")?.blocks();
    assert!(matches!(
        blocks.next().map(BlockRef::kind),
        Some(BlockKind::DescriptionList(_))
    ));
    let Some(BlockKind::Paragraph(p)) = blocks.next().map(BlockRef::kind) else {
        return Err(format!("missing attachment in {source}").into());
    };
    assert_eq!(p.metadata().id().map(ElementIdRef::as_str), Some("ref"));
    assert!(!p.metadata().roles().contains("old"));
    assert!(p.metadata().title().is_none());
    assert_eq!(p.source_text(), Some(text));
    assert!(blocks.next().is_none());
    assert!(
        matches!(roots.next(), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("End."))
    );
    assert!(roots.next().is_none());
    Ok(())
}

#[rstest::rstest]
#[case(Asciidoctor, "== Heading")]
#[case(Draft, "== Heading")]
#[case(Asciidoctor, "Foo\n---")]
fn callout_keeps_heading_text_after_a_commented_definition(
    #[case] mode: CompatibilityMode,
    #[case] text: &str,
    #[values("// note", "[.old]\n// note", "[.old]\n////\nnote\n////")] comment: &str,
) -> TestResult {
    let source =
        format!("----\noutput <1>\n----\n\n<1> A\nB:: b\n+\n\n{comment}\n[[ref]]\n{text}\n\nEnd.");
    let parsed = assert_streamed_parity(&source, mode)?;
    let doc = parsed.document();
    let mut roots = doc.blocks().map(BlockRef::kind);
    assert!(matches!(roots.next(), Some(BlockKind::DelimitedListing(_))));
    let Some(BlockKind::CalloutList(list)) = roots.next() else {
        return Err(format!("missing callout list in {source}").into());
    };
    let item = list.items().next().ok_or("missing callout")?;
    let mut children = item.blocks().map(BlockRef::kind);
    let Some(BlockKind::DescriptionList(definitions)) = children.next() else {
        return Err(format!("missing definition in {source}").into());
    };
    assert!(first_definition_blocks(definitions)?.next().is_none());
    let Some(BlockKind::Paragraph(p)) = children.next() else {
        return Err(format!("missing callout paragraph in {source}").into());
    };
    assert_eq!(p.metadata().id().map(ElementIdRef::as_str), Some("ref"));
    assert!(!p.metadata().roles().contains("old"));
    assert_eq!(p.source_text(), Some(text));
    assert!(children.next().is_none());
    assert!(
        matches!(roots.next(), Some(BlockKind::Paragraph(end)) if end.source_text() == Some("End."))
    );
    assert!(roots.next().is_none());
    assert_eq!(doc.toc_entries().len(), 0);
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn blank_after_a_returned_anchor_leaves_a_separate_section(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("* A", "----\noutput <1>\n----\n\n<1> A")] parent: &str,
    #[values("// note", "[.old]\n// note")] comment: &str,
    #[values("\n", "\n\n")] gap: &str,
) -> TestResult {
    let source = format!("{parent}\nB:: b\n+\n\n{comment}\n[[ref]]\n{gap}== Heading\n\nEnd.");
    let parsed = assert_streamed_parity(&source, mode)?;
    let doc = parsed.document();
    assert_eq!(doc.toc_entries().len(), 1, "{source}");
    assert!(!doc.references().contains("ref"), "{source}");
    let Some(BlockKind::Section(section)) = doc.blocks().last().map(BlockRef::kind) else {
        return Err(format!("missing section in {source}").into());
    };
    assert_eq!(section.level(), 1);
    assert!(matches!(section.blocks().next().map(BlockRef::kind),
        Some(BlockKind::Paragraph(p)) if p.source_text() == Some("End.")));
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case("+\n\n[[ref]]", false)]
#[case("\n+\n\n\n[[ref]]", true)]
#[case("\n+\n\n[.old]\n// note\n.Title\n[[ref]]", true)]
#[case("\n+\n[.old]\n// note\n[[ref]]", true)]
fn heading_continuation_blanks_distinguish_the_child_from_a_section(
    #[case] gap: &str,
    #[case] section: bool,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("A:: outer\n* B\n{gap}\n== Heading\n\nEnd.");
    let parsed = assert_streamed_parity(&source, mode)?;
    let doc = parsed.document();
    let mut roots = doc.blocks();
    let Some(BlockKind::DescriptionList(list)) = roots.next().map(BlockRef::kind) else {
        return Err("missing outer definition".into());
    };
    let mut blocks = first_definition_blocks(list)?;
    let Some(BlockKind::UnorderedList(bullets)) = blocks.next().map(BlockRef::kind) else {
        return Err("missing child list".into());
    };
    assert!(blocks.next().is_none());
    let mut child = bullets.items().next().ok_or("missing bullet")?.blocks();
    let target = if section {
        assert!(child.next().is_none());
        let next = roots.next().ok_or("missing section")?;
        assert!(matches!(next.kind(), BlockKind::Section(_)), "{source}");
        next
    } else {
        let next = child.next().ok_or("missing child paragraph")?;
        assert!(
            matches!(next.kind(), BlockKind::Paragraph(p) if p.source_text() == Some("== Heading"))
        );
        assert!(
            matches!(roots.next().map(BlockRef::kind), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("End."))
        );
        next
    };
    assert_eq!(
        target.metadata().id().map(ElementIdRef::as_str),
        Some("ref")
    );
    assert!(!target.metadata().roles().contains("old"));
    assert!(roots.next().is_none() && child.next().is_none());
    assert_eq!(doc.toc_entries().len(), usize::from(section));
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn returned_list_after_line_and_block_comments_keeps_its_anchor(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("*", ".", "<1>")] marker: &str,
    #[values("", "[#next]\n", "[[next]]\n")] anchor: &str,
    #[values("// Note\n////\n////", "// Note\n////\nDetails\n////")] comments: &str,
) -> TestResult {
    let code = if marker == "<1>" {
        "----\noutput <1>\n----\n\n"
    } else {
        ""
    };
    let source =
        format!("{code}{marker} First\n+\n\n[]\n{comments}\n{anchor}{marker} Next\n\nTail.");
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut roots = parsed.document().blocks().filter(|block| {
        !matches!(
            block.kind(),
            BlockKind::Comment(_) | BlockKind::DelimitedComment(_)
        )
    });
    if !code.is_empty() {
        assert!(matches!(
            roots.next().map(BlockRef::kind),
            Some(BlockKind::DelimitedListing(_))
        ));
    }
    for id in [None, (!anchor.is_empty()).then_some("next")] {
        let block = roots
            .next()
            .ok_or_else(|| format!("missing list in {source}"))?;
        let count = match (marker, block.kind()) {
            ("*", BlockKind::UnorderedList(list)) => list.items().count(),
            (".", BlockKind::OrderedList(list)) => list.items().count(),
            ("<1>", BlockKind::CalloutList(list)) => list.items().count(),
            _ => return Err(format!("wrong list type in {source}").into()),
        };
        assert_eq!(count, 1, "{source}");
        assert_eq!(
            block.metadata().id().map(ElementIdRef::as_str),
            id,
            "{source}"
        );
    }
    assert!(
        matches!(roots.next().map(BlockRef::kind), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Tail.")),
        "{source}"
    );
    assert!(roots.next().is_none(), "{source}");
    Ok(())
}

#[rstest::rstest]
fn returned_list_with_one_comment_keeps_the_continuation(
    #[values("*", ".")] marker: &str,
    #[values("// Note", "////\nNote\n////")] comment: &str,
) -> TestResult {
    let source = format!("{marker} First\n+\n\n[]\n{comment}\n[#next]\n{marker} Next");
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let mut roots = parsed.document().blocks();
    let list = roots.next().ok_or("missing list")?;
    let count = match (marker, list.kind()) {
        ("*", BlockKind::UnorderedList(list)) => list.items().count(),
        (".", BlockKind::OrderedList(list)) => list.items().count(),
        _ => return Err(format!("wrong list type in {source}").into()),
    };
    assert_eq!(count, 2, "{source}");
    assert!(list.metadata().id().is_none(), "{source}");
    assert!(roots.next().is_none(), "{source}");
    Ok(())
}

#[rstest::rstest]
fn returned_list_after_comments_allows_an_underlined_section(
    #[values("* First", ". First", ". Outer\n* First")] first: &str,
) -> TestResult {
    let source = format!("{first}\n+\n\n[]\n// Note\n////\n////\nB::: child\n----------\n\nBody.");
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let doc = parsed.document();
    let Some(BlockKind::Section(section)) = doc.blocks().last().map(BlockRef::kind) else {
        return Err(format!("missing section in {source}").into());
    };
    assert_eq!(section.level(), 1, "{source}");
    assert_eq!(doc.toc_entries().len(), 1, "{source}");
    assert!(
        matches!(section.blocks().next().map(BlockRef::kind), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Body.")),
        "{source}"
    );
    assert_eq!(parsed.warnings(), [], "{source}");
    Ok(())
}

#[rstest::rstest]
fn returned_list_after_mixed_comments_keeps_the_section_id(
    #[values("* First", ". First")] first: &str,
    #[values("[]", ".Title", "[.stale]")] metadata: &str,
    #[values("Next topic\n----------", "== Next topic")] heading: &str,
) -> TestResult {
    let source = format!(
        "{first}\n+\n\n{metadata}\n// Note\n////\nDetails\n////\n[[next]]\n{heading}\n\nBody."
    );
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let doc = parsed.document();
    let Some(BlockKind::Section(section)) = doc.blocks().last().map(BlockRef::kind) else {
        return Err(format!("missing section in {source}").into());
    };
    assert_eq!(doc.toc_entries().len(), 1, "{source}");
    assert_eq!(
        section.metadata().id().map(ElementIdRef::as_str),
        Some("next"),
        "{source}"
    );
    assert!(!section.metadata().roles().contains("stale"), "{source}");
    assert!(
        matches!(section.blocks().next().map(BlockRef::kind), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Body.")),
        "{source}"
    );
    assert_eq!(parsed.warnings(), [], "{source}");
    Ok(())
}

#[rstest::rstest]
fn returned_list_keeps_both_comments_and_starts_a_new_block(
    #[values("// First", "////\nFirst\n////")] comment: &str,
    #[values("[]", "[]\n", "[.stale]", "[[old]]", "[discrete]", ".Old")] metadata: &str,
    #[values("", "\n")] gap: &str,
    #[values("== Next", "Next\n----", "* Next")] next: &str,
) -> TestResult {
    let source = format!(
        "* Item\n+\n\n[]\n{gap}{comment}\n{metadata}\n////\nSecond\n////\n[[current]]\n{next}\n\nBody."
    );
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let doc = parsed.document();
    let mut blocks = doc.blocks();
    assert!(
        matches!(blocks.next().map(BlockRef::kind), Some(BlockKind::UnorderedList(list)) if list.items().count() == 1),
        "{source}"
    );
    for expected in [comment, "////\nSecond\n////"] {
        let block = blocks.next().ok_or("missing comment")?;
        assert!(
            matches!(
                block.kind(),
                BlockKind::Comment(_) | BlockKind::DelimitedComment(_)
            ),
            "{source}"
        );
        let location = block.location();
        assert!(
            source[location.absolute_start()..].starts_with(expected),
            "{source}"
        );
        assert_eq!(
            location.end().line() - location.start().line() + 1,
            u32::try_from(expected.lines().count())?,
            "{source}"
        );
    }
    let block = blocks.next().ok_or("missing block after comments")?;
    assert_eq!(
        block.metadata().id().map(ElementIdRef::as_str),
        Some("current"),
        "{source}"
    );
    assert!(!block.metadata().roles().contains("stale"), "{source}");
    let body = if next.starts_with('*') {
        assert!(
            matches!(block.kind(), BlockKind::UnorderedList(list) if list.items().count() == 1)
        );
        blocks.next()
    } else {
        let BlockKind::Section(section) = block.kind() else {
            return Err(format!("missing section in {source}").into());
        };
        assert_eq!(doc.toc_entries().len(), 1, "{source}");
        section.blocks().next()
    };
    assert!(
        matches!(body.map(BlockRef::kind), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Body.")),
        "{source}"
    );
    assert!(blocks.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), [], "{source}");
    Ok(())
}

#[rstest::rstest]
fn returned_list_in_an_outer_definition_keeps_the_intervening_role(
    #[values("Term:: Item", "Term:: Item\n* First")] first: &str,
    #[values("// A", "////\nA\n////")] comment: &str,
) -> TestResult {
    let source =
        format!("{first}\n+\n\n[]\n{comment}\n[.blue]\n////\nB\n////\n[[current]]\n* Next");
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let next = parsed.document().blocks().last().ok_or("missing list")?;
    assert!(
        matches!(next.kind(), BlockKind::UnorderedList(_)),
        "{source}"
    );
    assert_eq!(
        next.metadata().id().map(ElementIdRef::as_str),
        Some("current")
    );
    assert!(next.metadata().roles().contains("blue"), "{source}");
    Ok(())
}

#[rstest::rstest]
fn returned_list_after_an_entry_and_delimited_comment_keeps_its_anchor(
    #[values("// A", "////\nA\n////")] comment: &str,
    #[values(":flag: yes", ".Old")] metadata: &str,
    #[values("* Next", "<1> Next")] next: &str,
) -> TestResult {
    let source = format!(
        "----\noutput <1>\n----\n\nTerm:: Item\n* First\n+\n\n[]\n{comment}\n{metadata}\n\
         ////\nB\n////\n[[current]]\n\n{next}\n\nTail."
    );
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let mut blocks = parsed.document().blocks().collect::<Vec<_>>();
    assert!(
        matches!(blocks.pop().map(BlockRef::kind), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Tail.")),
        "{source}"
    );
    let list = blocks.pop().ok_or("missing list")?;
    assert!(
        matches!(
            (next, list.kind()),
            ("* Next", BlockKind::UnorderedList(_)) | ("<1> Next", BlockKind::CalloutList(_))
        ),
        "{source}"
    );
    assert_eq!(
        list.metadata().id().map(ElementIdRef::as_str),
        Some("current"),
        "{source}"
    );
    Ok(())
}

#[rstest::rstest]
fn returned_list_keeps_an_anchor_after_a_comment_gap(
    #[values("* A", "* A\nTerm:: B")] first: &str,
    #[values("// Note", "////\nNote\n////")] comment: &str,
    #[values("", "\n", "\n\n")] gap: &str,
) -> TestResult {
    let source = format!(
        "{first}\n+\n\n[]\n{comment}\n{gap}[#next]\n////\nMore\n////\nNext:: B\n\nSee <<next>>."
    );
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let next = parsed
        .document()
        .blocks()
        .find(|block| matches!(block.kind(), BlockKind::DescriptionList(_)))
        .ok_or_else(|| format!("missing description list in {source}"))?;
    assert_eq!(
        next.metadata().id().map(ElementIdRef::as_str),
        (!gap.is_empty()).then_some("next"),
        "{source}"
    );
    Ok(())
}

#[rstest::rstest]
fn returned_list_keeps_the_role_when_a_child_reuses_its_delimiter(
    #[values("B::: B", "B::: B\nC:::: C", "B::: B\n* C")] child: &str,
    #[values("// Note", "////\nNote\n////")] comment: &str,
    #[values("", "\n", "\n\n")] gap: &str,
) -> TestResult {
    let source =
        format!("A:: text\n{child}\n\n+\n\n[.red]\n{comment}\n{gap}[#next]\nD::: item\n\nTail.");
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let mut roots = parsed.document().blocks();
    let Some(BlockKind::DescriptionList(parent)) = roots.next().map(BlockRef::kind) else {
        return Err(format!("missing parent in {source}").into());
    };
    let mut children = first_definition_blocks(parent)?;
    assert!(
        matches!(
            children.next().map(BlockRef::kind),
            Some(BlockKind::DescriptionList(_))
        ),
        "{source}"
    );
    let detached = gap == "\n\n";
    if !detached && comment.starts_with("////") {
        assert!(
            matches!(
                children.next().map(BlockRef::kind),
                Some(BlockKind::DelimitedComment(_))
            ),
            "{source}"
        );
    }
    let next = if detached {
        roots.next()
    } else {
        children.next()
    }
    .ok_or_else(|| format!("missing second list in {source}"))?;
    assert!(
        matches!(next.kind(), BlockKind::DescriptionList(_)),
        "{source}"
    );
    assert_eq!(
        next.metadata().id().map(ElementIdRef::as_str),
        Some("next"),
        "{source}"
    );
    assert_eq!(
        next.metadata().roles().contains("red"),
        !detached,
        "{source}"
    );
    assert!(children.next().is_none(), "{source}");
    assert!(
        matches!(roots.next().map(BlockRef::kind), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Tail.")),
        "{source}"
    );
    assert!(roots.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), [], "{source}");
    Ok(())
}

#[rstest::rstest]
#[case(Asciidoctor, "")]
#[case(Asciidoctor, "\n")]
#[case(Draft, "\n")]
fn returned_list_distinguishes_a_bullet_from_a_thematic_break(
    #[case] mode: CompatibilityMode,
    #[case] gap: &str,
    #[values("**", "***", "****")] marker: &str,
) -> TestResult {
    let source = format!("A:: text\n* B\n{gap}[.red]\n// Note\n{marker} Next\n\n***\n\nTail.");
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut roots = parsed.document().blocks();
    let Some(BlockKind::DescriptionList(parent)) = roots.next().map(BlockRef::kind) else {
        return Err(format!("missing definition in {source}").into());
    };
    let Some(BlockKind::UnorderedList(first)) =
        first_definition_blocks(parent)?.next().map(BlockRef::kind)
    else {
        return Err(format!("missing first list in {source}").into());
    };
    let first_item = first.items().next().ok_or("missing first item")?;
    assert!(first_item.blocks().next().is_none(), "{source}");
    let next = roots
        .next()
        .ok_or_else(|| format!("missing second list in {source}"))?;
    assert!(next.metadata().roles().contains("red"), "{source}");
    let BlockKind::UnorderedList(list) = next.kind() else {
        return Err(format!("expected a bullet in {source}").into());
    };
    let text = list.items().next().ok_or("missing bullet")?.principal();
    assert!(
        matches!(text.inlines().next().map(InlineRef::kind), Some(InlineKind::Plain(t)) if t.text() == "Next"),
        "{source}"
    );
    assert!(
        matches!(
            roots.next().map(BlockRef::kind),
            Some(BlockKind::ThematicBreak(_))
        ),
        "{source}"
    );
    assert!(
        matches!(roots.next().map(BlockRef::kind), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Tail.")),
        "{source}"
    );
    assert!(roots.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), [], "{source}");
    Ok(())
}

#[rstest::rstest]
fn returned_list_keeps_the_anchor_on_the_next_nested_definition(
    #[values("B::: child", "B;; child", "B::: child\nC:::: deep")] child: &str,
    #[values("[#next]", "[[next]]")] anchor: &str,
    #[values("New::: item", "New;; item", "New:::: item")] next: &str,
) -> TestResult {
    let source = format!("A:: text\n{child}\n\n+\n\n{anchor}\n{next}\n\nSee <<next>>.");
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let mut roots = parsed.document().blocks().map(BlockRef::kind);
    let Some(BlockKind::DescriptionList(list)) = roots.next() else {
        return Err(format!("missing parent in {source}").into());
    };
    assert_eq!(list.items().count(), 1, "{source}");
    let mut blocks = first_definition_blocks(list)?;
    for id in [None, Some("next")] {
        let block = blocks
            .next()
            .ok_or_else(|| format!("missing child in {source}"))?;
        assert!(
            matches!(block.kind(), BlockKind::DescriptionList(child) if child.items().count() == 1),
            "{source}"
        );
        assert_eq!(
            block.metadata().id().map(ElementIdRef::as_str),
            id,
            "{source}"
        );
    }
    assert!(blocks.next().is_none(), "{source}");
    assert!(
        matches!(roots.next(), Some(BlockKind::Paragraph(_))),
        "{source}"
    );
    assert!(roots.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), [], "{source}");
    Ok(())
}

#[rstest::rstest]
#[case("", "\n", "[#next]\n", true)]
#[case("", "\n\n", "[#next]\n", false)]
#[case("", "\n\n", "", true)]
#[case("\n. Item\nChild::: term", "\n", "[#next]\n", true)]
#[case("\n. Item\nChild::: term", "\n\n", "[#next]\n", false)]
fn detached_heading_lookahead_respects_the_gap_before_an_anchored_term(
    #[case] previous: &str,
    #[case] blank: &str,
    #[case] anchor: &str,
    #[case] nested: bool,
) -> TestResult {
    let source = format!("A:: text{previous}\n{blank}{anchor}B;; child\n\nTail.");
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let mut roots = parsed.document().blocks();
    let Some(BlockKind::DescriptionList(list)) = roots.next().map(BlockRef::kind) else {
        return Err(format!("missing parent in {source}").into());
    };
    let mut blocks = first_definition_blocks(list)?;
    if !previous.is_empty() {
        assert!(
            matches!(
                blocks.next().map(BlockRef::kind),
                Some(BlockKind::OrderedList(_))
            ),
            "{source}"
        );
    }
    let child = if nested { blocks.next() } else { roots.next() }.ok_or("missing list")?;
    assert!(
        matches!(child.kind(), BlockKind::DescriptionList(_)),
        "{source}"
    );
    assert_eq!(
        child.metadata().id().map(ElementIdRef::as_str),
        (!anchor.is_empty()).then_some("next"),
        "{source}"
    );
    assert!(blocks.next().is_none(), "{source}");
    assert!(
        matches!(
            roots.next().map(BlockRef::kind),
            Some(BlockKind::Paragraph(_))
        ),
        "{source}"
    );
    assert!(roots.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), [], "{source}");
    Ok(())
}

#[rstest::rstest]
#[case("* parent")]
#[case(". parent")]
#[case("<1> parent")]
fn detached_heading_lookahead_closes_the_parent_before_an_anchored_term(
    #[case] parent: &str,
) -> TestResult {
    let source = format!(
        "----\ncode <1>\n----\n\n{parent}\nB:: child\n\n[#next]\nC::: item\n\nSee <<next>>."
    );
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let mut roots = parsed.document().blocks();
    assert!(matches!(
        roots.next().map(BlockRef::kind),
        Some(BlockKind::DelimitedListing(_))
    ));
    assert!(
        matches!(
            roots.next().map(BlockRef::kind),
            Some(
                BlockKind::UnorderedList(_) | BlockKind::OrderedList(_) | BlockKind::CalloutList(_)
            )
        ),
        "{source}"
    );
    let next = roots.next().ok_or("missing next list")?;
    assert!(
        matches!(next.kind(), BlockKind::DescriptionList(_)),
        "{source}"
    );
    assert_eq!(
        next.metadata().id().map(ElementIdRef::as_str),
        Some("next"),
        "{source}"
    );
    assert!(matches!(
        roots.next().map(BlockRef::kind),
        Some(BlockKind::Paragraph(_))
    ));
    assert!(roots.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), [], "{source}");
    Ok(())
}

#[rstest::rstest]
#[case("[.red]", "* next", true, false)]
#[case("[.red]", "New::: item", true, false)]
#[case(":flag: yes\n[.red]", "* next", true, false)]
#[case("[.red]\n:flag: yes", "* next", false, true)]
#[case("[.red]", "Next:: item", false, true)]
fn detached_heading_lookahead_keeps_the_next_list_attributes_in_order(
    #[case] middle: &str,
    #[case] next: &str,
    #[case] nested: bool,
    #[case] red: bool,
    #[values("", "\n")] after: &str,
    #[values("// Next", "////\nNext\n////")] comment: &str,
) -> TestResult {
    let source = format!(
        "A:: text\n* child\n+\n\n[]\n{comment}\n{middle}\n\n[#next]\n{after}{next}\n\nSee <<next>>."
    );
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let mut roots = parsed.document().blocks();
    let Some(BlockKind::DescriptionList(list)) = roots.next().map(BlockRef::kind) else {
        return Err(format!("missing outer list in {source}").into());
    };
    let mut children = first_definition_blocks(list)?;
    assert!(
        matches!(
            children.next().map(BlockRef::kind),
            Some(BlockKind::UnorderedList(_))
        ),
        "{source}"
    );
    if middle.ends_with(":flag: yes") {
        assert!(
            matches!(roots.next().map(BlockRef::kind),
                Some(BlockKind::DocumentAttribute(entry)) if entry.name() == "flag"),
            "{source}"
        );
    }
    let block = if nested {
        children.next()
    } else {
        roots.next()
    }
    .ok_or_else(|| format!("missing anchored list in {source}"))?;
    assert_eq!(
        block.metadata().id().map(ElementIdRef::as_str),
        Some("next"),
        "{source}"
    );
    assert_eq!(block.metadata().roles().contains("red"), red, "{source}");
    assert!(children.next().is_none(), "{source}");
    assert!(
        matches!(
            roots.next().map(BlockRef::kind),
            Some(BlockKind::Paragraph(_))
        ),
        "{source}"
    );
    assert!(roots.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), [], "{source}");
    Ok(())
}

#[rstest::rstest]
fn setext_lookahead_keeps_an_anchored_list_in_the_outer_definition(
    #[values("<1> B", "* AB", ". AB", "New::: B", "New:::: B")] marker: &str,
    #[values("", "\n* Item", "\n. Item\nSubterm::: C")] child: &str,
    #[values(":flag: yes", ".Title")] entry: &str,
    #[values("// Note", "////\nNote\n////")] comment: &str,
) -> TestResult {
    let prefix = if marker.starts_with('<') {
        "----\noutput <1>\n----\n\n"
    } else {
        ""
    };
    let fence = "-".repeat(marker.len());
    let source = format!(
        "{prefix}Term:: A{child}\n+\n\n{entry}\n{comment}\n\n[#next]\n{marker}\n{fence}\ncode\n{fence}\n\nTail."
    );
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let mut roots = parsed.document().blocks().map(BlockRef::kind);
    if !prefix.is_empty() {
        assert!(matches!(roots.next(), Some(BlockKind::DelimitedListing(_))));
    }
    let Some(BlockKind::DescriptionList(list)) = roots.next() else {
        return Err(format!("missing description list in {source}").into());
    };
    let mut blocks = first_definition_blocks(list)?;
    if !child.is_empty() {
        assert!(
            matches!(
                blocks.next().map(BlockRef::kind),
                Some(BlockKind::UnorderedList(_) | BlockKind::OrderedList(_))
            ),
            "{source}"
        );
    }
    if child.is_empty() && entry.starts_with(':') {
        assert!(
            matches!(blocks.next().map(BlockRef::kind),
            Some(BlockKind::DocumentAttribute(attribute)) if attribute.name() == "flag"),
            "{source}"
        );
    }
    if child.is_empty() && comment.starts_with("////") {
        assert!(
            matches!(
                blocks.next().map(BlockRef::kind),
                Some(BlockKind::DelimitedComment(_))
            ),
            "{source}"
        );
    }
    let nested = blocks
        .next()
        .ok_or_else(|| format!("missing child list in {source}"))?;
    assert!(
        matches!(
            (marker, nested.kind()),
            ("<1> B", BlockKind::CalloutList(_))
                | ("* AB", BlockKind::UnorderedList(_))
                | (". AB", BlockKind::OrderedList(_))
                | ("New::: B" | "New:::: B", BlockKind::DescriptionList(_))
        ),
        "{source}"
    );
    assert_eq!(
        nested.metadata().id().map(ElementIdRef::as_str),
        Some("next"),
        "{source}"
    );
    assert_eq!(
        nested.metadata().title().is_some(),
        child.is_empty() && entry == ".Title",
        "{source}"
    );
    assert!(blocks.next().is_none(), "{source}");
    assert!(
        matches!(roots.next(), Some(BlockKind::DelimitedListing(listing)) if listing.source_text() == Some("code\n")),
        "{source}"
    );
    assert!(
        matches!(roots.next(), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Tail.")),
        "{source}"
    );
    assert!(roots.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), [], "{source}");
    Ok(())
}

#[rstest::rstest]
fn setext_lookahead_stops_the_attached_list_before_a_delimited_block(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values(". Blue", "** Blue")] line: &str,
    #[values("----", "====")] fence: &str,
) -> TestResult {
    let source = format!("* A\n+\n\n.T\n{line}\n{fence}\ncode\n{fence}\n\nTail.");
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut roots = parsed.document().blocks().map(BlockRef::kind);
    let Some(BlockKind::UnorderedList(list)) = roots.next() else {
        return Err(format!("missing parent in {source}").into());
    };
    if mode == Asciidoctor {
        let mut blocks = list.items().next().ok_or("missing item")?.blocks();
        let child = blocks.next().ok_or("missing nested list")?;
        assert!(child.metadata().title().is_some(), "{source}");
        let item = match (line, child.kind()) {
            (". Blue", BlockKind::OrderedList(list)) => list.items().next(),
            ("** Blue", BlockKind::UnorderedList(list)) => list.items().next(),
            _ => return Err(format!("missing child list in {source}").into()),
        };
        let principal = item.ok_or("missing nested item")?.principal();
        assert!(
            matches!(principal.inlines().next().map(InlineRef::kind), Some(InlineKind::Plain(text)) if text.text() == "Blue"),
            "{source}"
        );
        assert!(blocks.next().is_none(), "{source}");
    }
    match (fence, roots.next()) {
        ("----", Some(BlockKind::DelimitedListing(listing))) => {
            assert_eq!(listing.source_text(), Some("code\n"));
        }
        ("====", Some(BlockKind::DelimitedExample(example))) => assert!(
            matches!(example.blocks().next().map(BlockRef::kind), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("code"))
        ),
        _ => return Err(format!("missing delimited block in {source}").into()),
    }
    assert!(
        matches!(roots.next(), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Tail.")),
        "{source}"
    );
    assert!(roots.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), [], "{source}");
    Ok(())
}

#[rstest::rstest]
fn detached_list_continuation_keeps_the_next_description_list(
    #[values("A:: B", "A:: B\n* C", "A:: B\n. C", "A:: B\n* C\n** D")] item: &str,
    #[values("[#old]", "[.stale]", ".Title")] before: &str,
    #[values("// Note", "////\nNote\n////")] comment: &str,
    #[values("[[next]]", "[#next]")] after: &str,
) -> TestResult {
    let source = format!("{item}\n+\n\n{before}\n{comment}\n{after}\nNext:: def\n\nTail.");
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let mut roots = parsed.document().blocks();
    for expected in [None, Some("next")] {
        let block = roots.next().ok_or("missing list")?;
        let BlockKind::DescriptionList(list) = block.kind() else {
            return Err(format!("missing description list in {source}").into());
        };
        assert_eq!(list.items().count(), 1, "{source}");
        let metadata = block.metadata();
        assert_eq!(
            metadata.id().map(ElementIdRef::as_str),
            expected,
            "{source}"
        );
        assert!(!metadata.roles().contains("stale"), "{source}");
        assert!(metadata.title().is_none(), "{source}");
    }
    assert!(
        matches!(roots.next().map(BlockRef::kind),
        Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Tail.")),
        "{source}"
    );
    assert!(roots.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case("", "New:: X", '-', 1)]
#[case("== Parent\n\n", "New:: X", '~', 2)]
#[case("", "** New", '-', 1)]
#[case("", "<1> New", '-', 1)]
#[case("", "1. New", '-', 1)]
fn detached_heading_metadata_stays_outside_the_parent_list(
    #[case] prefix: &str,
    #[case] title: &str,
    #[case] marker: char,
    #[case] level: u8,
    #[values("* B", ". B")] parent: &str,
    #[values("[discrete]", "[float]")] style: &str,
    #[values("[#next]", "[[next]]", "[.new]")] metadata: &str,
) -> TestResult {
    let line = marker.to_string().repeat(title.chars().count());
    let source =
        format!("{prefix}{parent}\nA:: C\n+\n\n{style}\n\n\n{metadata}\n{title}\n{line}\n\nTail.");
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let doc = parsed.document();
    let mut roots = doc.blocks().map(BlockRef::kind);
    let next = if prefix.is_empty() {
        assert!(matches!(
            roots.next(),
            Some(BlockKind::UnorderedList(_) | BlockKind::OrderedList(_))
        ));
        roots.next()
    } else {
        let Some(BlockKind::Section(section)) = roots.next() else {
            return Err(format!("missing parent section in {source}").into());
        };
        section.blocks().last().map(BlockRef::kind)
    };
    let Some(BlockKind::Section(section)) = next else {
        return Err(format!("missing detached section in {source}").into());
    };
    assert_eq!(section.level(), level, "{source}");
    if metadata == "[.new]" {
        assert!(section.metadata().roles().contains("new"), "{source}");
    } else {
        assert_eq!(
            section.metadata().id().map(ElementIdRef::as_str),
            Some("next"),
            "{source}"
        );
    }
    assert!(
        matches!(section.blocks().next().map(BlockRef::kind),
        Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Tail.")),
        "{source}"
    );
    assert!(roots.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), [], "{source}");
    Ok(())
}

#[rstest::rstest]
fn detached_heading_can_start_with_a_macro_or_a_callout(
    #[values("* B", "* B\nTerm:: C", ". B\nTerm:: C", "Term:: C")] item: &str,
    #[values("<1> New", "image::hi[]", "toc::[]")] title: &str,
) -> TestResult {
    let line = "-".repeat(title.len());
    let source = format!("{item}\n+\n\n[discrete]\n\n\n{title}\n{line}\n\nTail.");
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let doc = parsed.document();
    assert_eq!(doc.toc_entries().len(), 1, "{source}");
    let Some(BlockKind::Section(section)) = doc.blocks().last().map(BlockRef::kind) else {
        return Err(format!("missing section in {source}").into());
    };
    assert_eq!(section.level(), 1);
    assert!(
        matches!(section.blocks().next().map(BlockRef::kind),
        Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Tail.")),
        "{source}"
    );
    assert_eq!(parsed.warnings(), [], "{source}");
    Ok(())
}

#[rstest::rstest]
#[case("[#next]", "== Main")]
#[case("[[next]]", "Main\n----")]
#[case("[#next]\n// More", "Main\n----")]
#[case(".Old\n[#next]", "T:: Second")]
#[case("[#next]", "T:: Second")]
#[case("[#next]\n:second: value", "New::: Second")]
#[case("[#next]\n:second: value", "* Second")]
fn detached_heading_or_list_keeps_the_anchor_after_an_entry(
    #[case] metadata: &str,
    #[case] target: &str,
    #[values("T:: First", "T:: First\n* Child")] item: &str,
    #[values("// Note", "////\nNote\n////")] comment: &str,
) -> TestResult {
    let source = format!(
        "{item}\n+\n\n:flag: yes\n{comment}\n{metadata}\n\n{target}\n\nText.\n\nifdef::flag[Used]"
    );
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    assert!(parsed.preprocessed_source().contains("Used"), "{source}");
    let doc = parsed.document();
    let mut roots = doc.blocks();
    assert!(matches!(
        roots.next().map(BlockRef::kind),
        Some(BlockKind::DescriptionList(_))
    ));
    assert!(
        matches!(roots.next().map(BlockRef::kind),
        Some(BlockKind::DocumentAttribute(entry)) if entry.name() == "flag"),
        "{source}"
    );
    if metadata.contains(":second:") {
        assert!(
            matches!(roots.next().map(BlockRef::kind),
            Some(BlockKind::DocumentAttribute(entry)) if entry.name() == "second"),
            "{source}"
        );
    }
    let next = roots.next().ok_or("missing block after comment")?;
    assert_eq!(
        next.metadata().id().map(ElementIdRef::as_str),
        Some("next"),
        "{source}"
    );
    let title = next.metadata().title();
    if target.contains("Main") {
        let BlockKind::Section(section) = next.kind() else {
            return Err(format!("missing section in {source}").into());
        };
        assert!(
            matches!(title.and_then(|t| t.inlines().next()).map(InlineRef::kind),
                Some(InlineKind::Plain(text)) if text.text() == "Main"),
            "{source}"
        );
        assert_eq!(doc.toc_entries().len(), 1, "{source}");
        assert!(
            matches!(section.blocks().next().map(BlockRef::kind),
                Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Text.")),
            "{source}"
        );
    } else {
        assert!(title.is_none(), "{source}");
        if target.contains("::") {
            assert!(
                matches!(next.kind(), BlockKind::DescriptionList(list) if list.items().count() == 1),
                "{source}"
            );
        } else {
            assert!(
                matches!(next.kind(), BlockKind::UnorderedList(list) if list.items().count() == 1),
                "{source}"
            );
        }
    }
    assert_eq!(parsed.warnings(), [], "{source}");
    Ok(())
}

#[rstest::rstest]
fn detached_heading_with_a_macro_title_after_a_comment(
    #[values("* First", ". First", "Term:: First")] item: &str,
    #[values("// Note", "////\nNote\n////")] comment: &str,
    #[values("toc::[]", "image::x[]", "audio::x[]", "video::x[]")] title: &str,
) -> TestResult {
    let line = "-".repeat(title.len());
    let source = format!("{item}\n+\n\n[]\n{comment}\n[%hardbreaks]\n\n{title}\n{line}\n\nText.");
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let doc = parsed.document();
    assert_eq!(doc.toc_entries().len(), 1, "{source}");
    let Some(BlockKind::Section(section)) = doc.blocks().last().map(BlockRef::kind) else {
        return Err(format!("missing section in {source}").into());
    };
    assert_eq!(section.level(), 1, "{source}");
    assert!(
        matches!(section.blocks().next().map(BlockRef::kind),
        Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Text.")),
        "{source}"
    );
    assert_eq!(parsed.warnings(), [], "{source}");
    Ok(())
}

#[rstest::rstest]
fn detached_heading_after_a_description_list_comment(
    #[values("Term:: A", "Term:: A\n* B", "Term:: A\n. B")] item: &str,
    #[values("// Comment", "////\nComment\n////")] comment: &str,
    #[values("[.role]", "[[key]]")] metadata: &str,
    #[values("Main\n----", "Main\n~~~~", "== Main")] heading: &str,
) -> TestResult {
    let source =
        format!("{item}\n+\n\n[discrete#stale]\n{comment}\n{metadata}\n{heading}\n\nTail.");
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let doc = parsed.document();
    assert_eq!(doc.toc_entries().len(), 1, "{source}");
    let Some(BlockKind::Section(section)) = doc.blocks().last().map(BlockRef::kind) else {
        return Err(format!("missing section in {source}").into());
    };
    let id = section.metadata().id().map(ElementIdRef::as_str);
    assert_ne!(id, Some("stale"), "{source}");
    if metadata == "[[key]]" {
        assert_eq!(id, Some("key"), "{source}");
    } else {
        assert!(section.metadata().roles().contains("role"), "{source}");
    }
    assert!(
        matches!(section.blocks().next().map(BlockRef::kind),
        Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Tail.")),
        "{source}"
    );
    Ok(())
}

#[rstest::rstest]
fn detached_heading_keeps_entries_on_both_sides_of_a_comment(
    #[values("Term:: A", "Term:: A\n* B")] item: &str,
    #[values(
        ":flag: yes\n// Note",
        "// Note\n:flag: yes",
        ":flag: yes\n////\nNote\n////\n:second: value"
    )]
    between: &str,
    #[values("Main\n----", "== Main")] heading: &str,
) -> TestResult {
    let source = format!(
        "{item}\n+\n\n[.before]\n{between}\n[[key]]\n{heading}\n\nTail.\n\nifdef::flag[Used]"
    );
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let doc = parsed.document();
    assert!(parsed.preprocessed_source().contains("Used"), "{source}");
    assert_eq!(
        doc.blocks()
            .filter(|block| matches!(
                block.kind(), BlockKind::DocumentAttribute(entry) if entry.name() == "flag"
            ))
            .count(),
        1,
        "{source}"
    );
    assert_eq!(doc.toc_entries().len(), 1, "{source}");
    let Some(BlockKind::Section(section)) = doc.blocks().last().map(BlockRef::kind) else {
        return Err(format!("missing section in {source}").into());
    };
    assert_eq!(
        section.metadata().id().map(ElementIdRef::as_str),
        Some("key"),
        "{source}"
    );
    assert!(!section.metadata().roles().contains("before"), "{source}");
    assert!(
        matches!(section.blocks().next().map(BlockRef::kind),
        Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Tail.")),
        "{source}"
    );
    Ok(())
}

#[rstest::rstest]
fn detached_heading_depends_on_the_outer_list(
    #[values("* A", "* A\nTerm:: B")] item: &str,
) -> TestResult {
    let source = format!("{item}\n+\n\n[discrete]\n// Comment\n[.role]\nMain\n~~~~\n\nTail.");
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    assert_eq!(parsed.document().toc_entries().len(), 0, "{source}");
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
fn setext_heading_after_detached_metadata_starts_a_section(
    #[values("* A", ". A", "<1> A", "Term:: A")] item: &str,
    #[values("[discrete]", "[float]", "[discrete#stale]")] metadata: &str,
    #[values(
        "\n\n",
        "// Comment\n\n",
        "\n\n// Note\n",
        "\n\n////\nNote\n////\n",
        "\n\n// First\n\n////\nNote\n////\n// Last\n\n"
    )]
    gap: &str,
) -> TestResult {
    let source = format!("{item}\n+\n\n{metadata}\n{gap}Main\n----\n\nBody.");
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
    assert!(
        matches!(section.blocks().next().map(BlockRef::kind), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Body."))
    );
    Ok(())
}

#[rstest::rstest]
#[case(". Item", "* Item")]
#[case("----\nprior <1>\n----\n<1> Item", "- Item")]
#[case("* Item", "a. Item")]
#[case("* Item", "• Item")]
#[case("* Item", "II) Item")]
fn detached_heading_style_preserves_other_list_markers(
    #[case] first: &str,
    #[case] second: &str,
    #[values("[discrete]", "[float]")] style: &str,
    #[values("\n\n", "// Comment\n\n", "[,x]\n\n\n")] gap: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let fence = "-".repeat(second.chars().count());
    let source = format!(
        "== Parent\n\n{first}\n+\n\n{style}\n{gap}{second}\n{fence}\ncode example\n{fence}\n\nBody.\n\n== Next\n\nLast."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let doc = parsed.document();
    assert_eq!(doc.toc_entries().len(), 2, "{source}");
    let mut roots = doc.blocks().map(BlockRef::kind);
    let Some(BlockKind::Section(parent)) = roots.next() else {
        return Err("missing parent section".into());
    };
    assert!(
        matches!(parent.blocks().last().map(BlockRef::kind), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Body.")),
        "{source}"
    );
    if first == "* Item" {
        assert!(parent.blocks().any(|b| matches!(b.kind(), BlockKind::DelimitedListing(listing) if listing.source_text() == Some("code example\n"))), "{source}");
    }
    let Some(BlockKind::Section(next)) = roots.next() else {
        return Err("missing next section".into());
    };
    assert!(
        matches!(next.blocks().next().map(BlockRef::kind), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Last.")),
        "{source}"
    );
    assert_eq!(parsed.warnings(), [], "{source}");
    Ok(())
}

#[rstest::rstest]
fn detached_heading_keeps_the_assignment_beside_a_discrete_style(
    #[values("* A", ". A", "<1> A", "Term:: A")] item: &str,
    #[values("", "// Note\n", "////\nNote\n////\n\n")] comment: &str,
    #[values(
        "[discrete]\n:flag: yes",
        ":flag: yes\n[discrete]",
        "[discrete]\n:flag: yes\n[float]",
        ":flag: yes\n// comment\n[discrete]"
    )]
    metadata: &str,
) -> TestResult {
    let source = format!(
        "== Parent\n\n{item}\n+\n\n{metadata}\n\n\n{comment}Foo\n~~~\n\nifdef::flag[Used]\nBody."
    );
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let doc = parsed.document();
    // A comment in an outer description list ends the continuation.
    // The following style then belongs to Foo.
    let discrete = item == "Term:: A" && metadata.ends_with("// comment\n[discrete]");
    assert_eq!(
        doc.toc_entries().len(),
        if discrete { 1 } else { 2 },
        "{source}"
    );
    assert!(parsed.preprocessed_source().contains("Used"));
    let Some(BlockKind::Section(parent)) = doc.blocks().next().map(BlockRef::kind) else {
        return Err(format!("missing parent in {source}").into());
    };
    assert!(
        parent
            .blocks()
            .any(|b| matches!(b.kind(), BlockKind::DocumentAttribute(_)))
    );
    if discrete {
        let heading = parent
            .blocks()
            .find(|b| matches!(b.kind(), BlockKind::DiscreteHeading(_)))
            .ok_or("missing discrete heading after comment")?;
        assert!(
            matches!(heading.metadata().title().and_then(|t| t.inlines().next()).map(InlineRef::kind),
            Some(InlineKind::Plain(text)) if text.text() == "Foo"),
            "{source}"
        );
    }
    Ok(())
}

#[rstest::rstest]
fn setext_lookahead_stops_at_a_detached_heading(
    #[values("* A", ". A", "<1> A")] item: &str,
    #[values("== Next", "Foo\n---")] heading: &str,
    #[values("[,x]", "[discrete]\n[,x]", "[[next]]")] metadata: &str,
    #[values("", "\n", "\n\n")] gap: &str,
) -> TestResult {
    let source = format!("== Parent\n\n{item}\n+\n\n{metadata}\n{gap}{heading}\n\nAfter.");
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let doc = parsed.document();
    let detached = gap == "\n\n";
    assert_eq!(
        doc.toc_entries().len(),
        if detached { 2 } else { 1 },
        "{source}"
    );
    let Some(BlockKind::Section(last)) = doc.blocks().last().map(BlockRef::kind) else {
        return Err(format!("missing section in {source}").into());
    };
    assert!(
        matches!(last.blocks().last().map(BlockRef::kind), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("After."))
    );
    Ok(())
}

#[rstest::rstest]
fn setext_lookahead_keeps_the_listing_after_a_list_continuation(
    #[values("* Item", ". Item", "Term:: Item", "<1> Item")] item: &str,
    #[values("\n+\n", "\n+\n\n", "\n\n+\n\n")] gap: &str,
) -> TestResult {
    let source =
        format!("== Parent\n\n{item}{gap}[discrete]\nTest\n----\ncode text\n----\n\nAfter.");
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let Some(BlockKind::Section(parent)) = parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing parent section".into());
    };
    let mut children = parent.blocks().map(BlockRef::kind);
    let attached = match children.next() {
        Some(BlockKind::UnorderedList(list)) => {
            list.items().next().ok_or("missing bullet")?.blocks().next()
        }
        Some(BlockKind::OrderedList(list)) => {
            list.items().next().ok_or("missing item")?.blocks().next()
        }
        Some(BlockKind::DescriptionList(list)) => list
            .items()
            .next()
            .ok_or("missing term")?
            .definition()
            .ok_or("missing definition")?
            .blocks()
            .next(),
        Some(BlockKind::CalloutList(list)) => list
            .items()
            .next()
            .ok_or("missing callout")?
            .blocks()
            .next(),
        _ => return Err("missing list".into()),
    };
    assert!(
        matches!(attached.map(BlockRef::kind), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Test"))
    );
    assert!(
        matches!(children.next(), Some(BlockKind::DelimitedListing(listing)) if listing.source_text() == Some("code text\n"))
    );
    assert!(
        matches!(children.next(), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("After."))
    );
    assert!(children.next().is_none());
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
