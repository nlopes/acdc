use std::error::Error;

use acdc_import_markdown::{Variant, import};
use acdc_parser::{
    CompatibilityMode, ListItemCheckedStatus, NestingLimits, Options,
    ast::{BlockKind, ListItemRef},
    parse,
};
use pretty_assertions::assert_eq;

type TestResult = Result<(), Box<dyn Error>>;

const GFM: &str = include_str!("fixtures/gfm.md");
const COMMONMARK: &str = include_str!("fixtures/commonmark.md");

#[test]
fn commonmark_preserves_structure_and_list_continuations() -> TestResult {
    for variant in [Variant::CommonMark, Variant::Gfm] {
        let result = import(COMMONMARK, variant);
        assert_eq!(result.warnings, []);
        assert_eq!(result.asciidoc, include_str!("fixtures/commonmark.adoc"));
        let parsed = parse(&result.asciidoc, &Options::default())?;
        assert_eq!(parsed.warnings(), []);
        let doc = parsed.document();
        assert!(doc.title().is_some());
        let BlockKind::Section(section) = doc.blocks().last().ok_or("section")?.kind() else {
            return Err("missing section".into());
        };
        let BlockKind::OrderedList(list) = section.blocks().next().ok_or("list")?.kind() else {
            return Err("missing ordered list".into());
        };
        let mut items = list.items();
        let mut attached = items.next().ok_or("first item")?.blocks();
        assert!(matches!(
            attached.next().ok_or("code")?.kind(),
            BlockKind::DelimitedListing(_)
        ));
        assert!(matches!(
            attached.next().ok_or("prose")?.kind(),
            BlockKind::Paragraph(_)
        ));
        assert_eq!(items.count(), 1);
    }
    Ok(())
}

#[test]
fn github_extensions_parse_as_native_asciidoc() -> TestResult {
    let result = import(GFM, Variant::Gfm);
    assert_eq!(result.warnings, []);
    assert_eq!(result.asciidoc, include_str!("fixtures/gfm.adoc"));
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        let parsed = parse(&result.asciidoc, &options)?;
        assert_eq!(parsed.warnings(), []);
        let doc = parsed.document();
        let mut blocks = doc.blocks();
        let BlockKind::UnorderedList(list) = blocks.next().ok_or("list")?.kind() else {
            return Err("missing checklist".into());
        };
        assert_eq!(
            list.items()
                .filter_map(ListItemRef::checked)
                .collect::<Vec<_>>(),
            [
                ListItemCheckedStatus::Checked,
                ListItemCheckedStatus::Unchecked
            ]
        );
        assert!(matches!(
            blocks.next().ok_or("alert")?.kind(),
            BlockKind::Admonition(_)
        ));
        let BlockKind::DelimitedTable(table) = blocks.next().ok_or("table")?.kind() else {
            return Err("missing table".into());
        };
        assert_eq!(table.header().ok_or("header")?.cells().count(), 3);
        assert_eq!(table.rows().next().ok_or("row")?.cells().count(), 3);
        assert_eq!(doc.footnotes().count(), 1);
    }
    Ok(())
}

#[test]
fn commonmark_does_not_activate_github_extensions() -> TestResult {
    let result = import(GFM, Variant::CommonMark);
    assert!(!result.asciidoc.contains("[line-through]"));
    let parsed = parse(&result.asciidoc, &Options::default())?;
    let doc = parsed.document();
    let mut blocks = doc.blocks();
    let BlockKind::UnorderedList(list) = blocks.next().ok_or("list")?.kind() else {
        return Err("missing list".into());
    };
    assert!(list.items().all(|item| item.checked().is_none()));
    assert!(matches!(
        blocks.next().ok_or("quote")?.kind(),
        BlockKind::DelimitedQuote(_)
    ));
    assert!(blocks.all(|block| !matches!(block.kind(), BlockKind::DelimitedTable(_))));
    assert_eq!(doc.footnotes().count(), 0);
    Ok(())
}

#[test]
fn commonmark_warns_once_per_gfm_block_kind_at_the_first_occurrence() -> TestResult {
    let source = format!("{GFM}\n\n| A | B |\n|---|---|\n| 1 | 2 |\n");
    let result = import(&source, Variant::CommonMark);
    let expected = [
        ("task list", 3),
        ("GitHub alert", 6),
        ("table", 9),
        ("footnote", 15),
    ];
    assert_eq!(result.warnings.len(), expected.len());
    for (warning, (kind, line)) in result.warnings.iter().zip(expected) {
        assert!(warning.message.contains(kind), "{warning}");
        assert!(warning.advice().ok_or("advice")?.contains("--variant gfm"));
        assert_eq!(
            warning
                .source_location()
                .ok_or("location")?
                .location
                .start
                .line,
            line
        );
    }
    assert_eq!(import(&source, Variant::Gfm).warnings, []);
    Ok(())
}

#[test]
fn leading_bom_does_not_change_the_first_block_or_its_diagnostics() {
    for variant in [Variant::CommonMark, Variant::Gfm] {
        for source in [
            "# Title\r\n\r\nBody",
            "```js\nlog()\n```\n\nAfter",
            "- [x] Done\n",
        ] {
            let expected = import(source, variant);
            let result = import(&format!("\u{feff}{source}"), variant);
            assert_eq!(result.asciidoc, expected.asciidoc);
            assert_eq!(result.warnings, expected.warnings);
        }
        assert_eq!(import("a\u{feff}b", variant).asciidoc, "a\u{feff}b\n");
    }
}

#[test]
fn nul_characters_are_replaced_before_parsing() {
    let source = "a\0b www.example.org\r\n\r\n```\r\nx\0y\r\n```\r\n";
    for variant in [Variant::CommonMark, Variant::Gfm] {
        let result = import(source, variant);
        assert_eq!(result.warnings, []);
        assert_eq!(
            result.asciidoc,
            import(
                "a\u{fffd}b www.example.org\n\n```\nx\u{fffd}y\n```\n",
                variant
            )
            .asciidoc
        );
        assert!(!result.asciidoc.contains('\0'));
    }
}

#[test]
fn markdown_line_endings_preserve_fences_and_warning_locations() -> TestResult {
    let source = "```rust\nlet x = 1;\n```\n\nNext\n\n- [x] Done\n";
    for variant in [Variant::CommonMark, Variant::Gfm] {
        let expected = import(source, variant);
        for ending in ["\r", "\r\n"] {
            let result = import(&source.replace('\n', ending), variant);
            assert_eq!(result.asciidoc, expected.asciidoc);
            assert_eq!(result.warnings, expected.warnings);
        }
        if variant == Variant::CommonMark {
            let warning = expected.warnings.first().ok_or("missing task warning")?;
            assert_eq!(
                warning
                    .source_location()
                    .ok_or("location")?
                    .location
                    .start
                    .line,
                7
            );
        }
    }
    Ok(())
}

#[test]
fn commonmark_ignores_examples_and_ordinary_markdown() {
    let source = r"Ordinary | prose and `- [x] example`.

- [A link](https://example.com)
- An ordinary item with [x] inside it

> A quote with [!NOTE] inside it.

    | A | B |
    |---|---|
    | 1 | 2 |

```markdown
| Name | Status |
| ---- | ------ |
| Foo  | Done   |

- [x] Done

> [!NOTE]
> Example

[^note]: Footnote
```";
    assert_eq!(import(source, Variant::CommonMark).warnings, []);
}

#[test]
fn nested_quotes_reserve_space_for_the_innermost_block() -> TestResult {
    let outer = ">".repeat(NestingLimits::default().block - 1);
    for variant in [Variant::CommonMark, Variant::Gfm] {
        let at_limit = import(&format!("{outer} ok"), variant);
        assert_eq!(at_limit.warnings, []);
        assert_eq!(at_limit.asciidoc.matches("[quote]").count(), outer.len());
        assert_eq!(
            parse(&at_limit.asciidoc, &Options::default())?.warnings(),
            []
        );

        for depth in [outer.len() + 1, 400] {
            let source = format!("{} **ok**\n\nAfter.", ">".repeat(depth));
            let result = import(&source, variant);
            assert!(matches!(result.warnings.as_slice(), [w] if w.message.contains("quote")));
            assert!(result.asciidoc.len() < source.len() + 512);
            assert!(
                result
                    .asciidoc
                    .contains(&format!("{} **ok**", ">".repeat(depth - outer.len())))
            );
            assert!(result.asciidoc.ends_with("\n\nAfter.\n"));
            let parsed = parse(&result.asciidoc, &Options::default())?;
            assert_eq!(parsed.warnings(), []);
            assert_eq!(parsed.document().blocks().count(), 2);
        }

        let source = format!("{outer}> First\n{outer}> Second\n\n## Section\n\n- {outer}> Third");
        let result = import(&source, variant);
        assert_eq!(result.warnings.len(), 1);
        assert!(result.asciidoc.contains("> First\n> Second"));
        assert!(result.asciidoc.contains(">>> Third"));
        assert_eq!(parse(&result.asciidoc, &Options::default())?.warnings(), []);
    }
    Ok(())
}

#[test]
fn nested_lists_count_sections_and_generated_blocks_toward_the_limit() -> TestResult {
    let limit = NestingLimits::default().block;
    let list = |levels, marker: &str, separator: &str| {
        (0..levels)
            .map(|i| format!("{}{marker}item {i}", " ".repeat(i * marker.len())))
            .collect::<Vec<_>>()
            .join(separator)
    };
    for variant in [Variant::CommonMark, Variant::Gfm] {
        for (prefix, marker, separator, levels) in [
            ("", "- ", "\n", limit),
            ("## Section\n\n", "1. ", "\n", limit - 1),
            ("", "3. ", "\n\n", limit / 2),
        ] {
            for extra in [0, 1, 5] {
                let source = format!(
                    "{prefix}{}\n\nAfter.",
                    list(levels + extra, marker, separator)
                );
                let result = import(&source, variant);
                assert_eq!(
                    result.warnings.len(),
                    usize::from(extra != 0),
                    "{source}\n{}",
                    result.asciidoc
                );
                assert!(
                    result
                        .asciidoc
                        .contains(&format!("item {}", levels + extra - 1))
                );
                assert!(result.asciidoc.ends_with("\n\nAfter.\n"));
                for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
                    let options = Options::builder().with_compatibility_mode(mode).build()?;
                    assert_eq!(parse(&result.asciidoc, &options)?.warnings(), []);
                }
            }
        }
        for levels in [limit - 2, limit - 1, limit] {
            let source = format!(
                "{}\n\n{}# Heading",
                list(levels, "- ", "\n"),
                "  ".repeat(levels)
            );
            let result = import(&source, variant);
            assert_eq!(result.warnings.len(), usize::from(levels + 2 > limit));
            assert!(result.asciidoc.contains("Heading"));
            assert_eq!(parse(&result.asciidoc, &Options::default())?.warnings(), []);
        }
    }
    Ok(())
}

#[test]
fn directives_and_fences_remain_literal() -> TestResult {
    let source = ":toc:\n\ninclude::missing.adoc[]\n\n```adoc\n----\ninclude::missing.adoc[]\nifdef::x[]\n----\n```";
    let result = import(source, Variant::Gfm);
    assert_eq!(
        result.asciidoc,
        "&#58;toc:\n\n\\include::missing.adoc[]\n\n[source,adoc]\n-----\n----\n\\include::missing.adoc[]\n\\ifdef::x[]\n----\n-----\n"
    );
    let parsed = parse(&result.asciidoc, &Options::default())?;
    assert_eq!(parsed.warnings(), []);
    assert_eq!(parsed.document().blocks().count(), 3);
    assert!(parsed.document().attributes().get("toc").is_none());
    Ok(())
}

#[test]
fn preserves_linked_images_and_repeated_heading_targets() {
    let result = import(
        "[![Build](a.svg)](https://example.com)\n\n[Go](#more-1)\n\n## More\n\n## More",
        Variant::Gfm,
    );
    assert_eq!(
        result.asciidoc,
        "image:a.svg[alt=\"Build\",link=\"https://example.com\"]\n\nxref:more-1[Go]\n\n== More\n\n[[more-1]]\n== More\n"
    );
}

#[test]
fn repeated_headings_skip_suffixes_already_used_as_slugs() {
    let source = "[A](#fixed-1) [B](#fixed-2) [C](#fixed-2-1) [D](#fixed-3)\n\n## Fixed\n\n## Fixed-1\n\n## Fixed\n\n## Fixed-2\n\n## Fixed";
    let result = import(source, Variant::Gfm);
    assert!(result.asciidoc.ends_with(
        "== Fixed\n\n[[fixed-1]]\n== Fixed-1\n\n[[fixed-2]]\n== Fixed\n\n[[fixed-2-1]]\n== Fixed-2\n\n[[fixed-3]]\n== Fixed\n"
    ));
}

#[test]
fn raw_html_warns_once_and_is_not_a_passthrough() {
    let result = import(
        "a <span>word</span>\n\n<div>\ninclude::x[]\n</div>",
        Variant::CommonMark,
    );
    assert_eq!(result.warnings.len(), 1);
    assert_eq!(
        result.asciidoc,
        "a <span>word</span>\n\n....\n<div>\n\\include::x[]\n</div>\n....\n"
    );
}

#[test]
fn empty_input_stays_empty() {
    assert_eq!(import("", Variant::Gfm).asciidoc, "");
}

#[test]
fn formatting_can_start_or_end_inside_words() {
    let source = "*em*phasis pre**fix**ed ***both*** and [one, two](<a b.md> \"title\").";
    assert_eq!(
        import(source, Variant::CommonMark).asciidoc,
        "__em__phasis pre**fix**ed _**both**_ and link:++a%20b.md++[\"one, two\",title=\"title\"].\n"
    );
}

#[test]
fn skipped_levels_and_adjacent_lists_keep_their_structure() -> TestResult {
    let source = "# Doc\n\n### Deep\n\n- Apples\n\n1. Pears\n\n# Second";
    let result = import(source, Variant::Gfm);
    assert!(result.asciidoc.contains("[discrete]\n=== Deep"));
    assert!(result.asciidoc.contains("[discrete]\n= Second"));
    let parsed = parse(&result.asciidoc, &Options::default())?;
    assert_eq!(parsed.warnings(), []);
    let lists = parsed
        .document()
        .blocks()
        .filter(|b| {
            matches!(
                b.kind(),
                BlockKind::OrderedList(_) | BlockKind::UnorderedList(_)
            )
        })
        .count();
    assert_eq!(lists, 2);
    Ok(())
}

#[test]
fn inline_code_cannot_register_anchors() -> TestResult {
    let source = "Examples: `= Doc [[top]]` and `[[top]]`.";
    let result = import(source, Variant::CommonMark);
    assert!(!result.asciidoc.contains("[[top]]"));
    let parsed = parse(&result.asciidoc, &Options::default())?;
    assert_eq!(parsed.warnings(), []);
    assert!(!parsed.document().references().contains("top"));
    Ok(())
}

#[test]
fn gfm_links_only_plain_text_outside_existing_links_and_code() {
    let source = "Read https://example.com or ask team@example.com.\n\n[www.example.com](guide.md) and `www.example.com`\n\n```\nwww.example.com\n```";
    let result = import(source, Variant::Gfm);
    assert_eq!(result.warnings, []);
    assert_eq!(
        result.asciidoc,
        "Read link:https://example.com[] or ask mailto:team@example.com[].\n\nlink:guide.md[www.example.com] and `www.example.com`\n\n----\nwww.example.com\n----\n"
    );
    let plain = import(source, Variant::CommonMark);
    assert!(!plain.asciidoc.contains("mailto:"));
    assert!(!plain.asciidoc.contains("link:https://"));
}

#[test]
fn gfm_keeps_addresses_in_urls_and_xmpp_resources() {
    let source =
        "HTTPS://example.org/a@b.io, WWW.example.org and MaIlTo:a@b.co, XmPp:hi@b.co/foo@bar.baz!";
    assert_eq!(
        import(source, Variant::Gfm).asciidoc,
        "link:HTTPS://example.org/a@b.io[], link:http://WWW.example.org[WWW.example.org] and link:MaIlTo:a@b.co[], link:XmPp:hi@b.co/foo@bar.baz[]!\n"
    );
}

#[test]
fn gfm_does_not_link_part_of_an_address_that_overlaps_an_xmpp_resource() {
    let source = "xmpp:a@b.co/joe-bloggs@example.com back@example.com";
    assert_eq!(
        import(source, Variant::Gfm).asciidoc,
        "link:xmpp:a@b.co/joe[]-bloggs&#64;example.com mailto:back@example.com[]\n"
    );
}

#[test]
fn gfm_keeps_www_inside_email_addresses() {
    let source = "dev.www.team@example.com mailto:www.team@example.com";
    assert_eq!(
        import(source, Variant::Gfm).asciidoc,
        "mailto:dev.www.team@example.com[] link:mailto:www.team@example.com[]\n"
    );
}

#[test]
fn gfm_keeps_literal_brackets_in_bare_link_labels() {
    let result = import("www.example.com/[abc]", Variant::Gfm);
    assert_eq!(
        result.asciidoc,
        "link:++http://www.example.com/%5Babc%5D++[www.example.com/&#91;abc&#93;]\n"
    );
}

#[test]
fn gfm_preserves_case_folded_characters_in_autolinks() {
    let source = "\u{212a}@e.\u{017f}t http\u{017f}://ex.org";
    assert_eq!(
        import(source, Variant::Gfm).asciidoc,
        "link:pass:c[mailto:%E2%84%AA@e.%C5%BFt][\u{212a}&#64;e.\u{017f}t] link:++http%C5%BF://ex.org++[http\u{017f}&#58;//ex.org]\n"
    );
}

#[test]
fn gfm_skips_invalid_domains_and_continues_to_the_next_address() {
    let source = "xwww.foo.com http://a_b.net a@b.com_ foo@a.b- hi@bad..com end@ok.org";
    assert_eq!(
        import(source, Variant::Gfm).asciidoc,
        "xwww.foo.com http&#58;//a_b.net a&#64;b.com&#95; foo&#64;a.b- hi&#64;bad..com mailto:end@ok.org[]\n"
    );
}

#[test]
fn only_complete_html_with_known_attributes_becomes_markup() {
    let source = r#"See <a href="guide.md">the <strong>guide</strong></a> and <img src="a.png" alt="photo">.

<table><tr><th>One</th><th>Two</th></tr>
<tr><td>a|b</td><td>c</td></tr></table>"#;
    let result = import(source, Variant::Gfm);
    assert_eq!(result.warnings, []);
    assert_eq!(
        result.asciidoc,
        r#"See link:guide.md[the *guide*] and image:a.png[alt="photo"].

[cols="2*",options="header"]
|===
|One |Two
|a\|b |c
|===
"#
    );
    let unknown = import(
        "A <strong>fragment\n\nLater </strong> and <img src=\"a.png\" width=\"10\">.",
        Variant::Gfm,
    );
    assert_eq!(unknown.warnings.len(), 1);
    assert!(
        unknown
            .asciidoc
            .contains("A <strong>fragment\n\nLater </strong>")
    );
    assert!(unknown.asciidoc.contains("width=\"10\""));
}

#[test]
fn alphabetic_list_markers_in_prose_are_escaped() {
    let result = import(
        "Q. How do I install this?\n\nA. Use cargo install.\n\na. Lowercase",
        Variant::CommonMark,
    );
    assert_eq!(
        result.asciidoc,
        "&#81;. How do I install this?\n\n&#65;. Use cargo install.\n\n&#97;. Lowercase\n"
    );
}

#[test]
fn protect_line_starts_only_where_blocks_can_begin() {
    for variant in [Variant::CommonMark, Variant::Gfm] {
        let result = import(
            "# .NET\n\n[.NET](guide.md) with --variant gfm\n\n[see [notes](notes.md)]",
            variant,
        );
        assert_eq!(
            result.asciidoc,
            "= .NET\n\nlink:guide.md[.NET] with --variant gfm\n\n&#91;see link:notes.md[notes]]\n"
        );
    }
}

#[test]
fn nested_footnotes_do_not_absorb_the_document() -> TestResult {
    let source = "[^a]: A\n\n    > [^b]: B\n\nText <br>after.";
    let result = import(source, Variant::Gfm);
    assert_eq!(result.warnings, []);
    assert_eq!(result.asciidoc, "Text +\nafter.\n");

    let result = import(&format!("{source} See [^a] and [^b]."), Variant::Gfm);
    let parsed = parse(&result.asciidoc, &Options::default())?;
    assert_eq!(parsed.warnings(), []);
    assert_eq!(parsed.document().footnotes().count(), 2);
    assert!(result.asciidoc.contains("[A] and footnote:"));
    assert!(result.asciidoc.ends_with("[B].\n"));
    Ok(())
}

#[test]
fn nested_references_leave_the_definition_for_the_document() {
    let result = import(
        "See [^a] and [^b].\n\n[^a]: A\n\n[^b]: Inside [^a].",
        Variant::Gfm,
    );
    assert_eq!(result.warnings.len(), 1);
    assert_eq!(
        result.asciidoc,
        "See footnote:md-1[A] and footnote:md-2[Inside &#91;&#94;a&#93;.].\n"
    );
}

#[test]
fn footnote_labels_use_unicode_case_folding_and_stable_ids() -> TestResult {
    let source = "Text[^ref] [^REF] [^STRASSE] [^b]\n\n[^Ref]: More\n\n[^Straße]: First\n\n[^strasse]: Another\n\n[^b]: Second";
    let result = import(source, Variant::Gfm);
    assert_eq!(result.warnings.len(), 1);
    assert!(
        result
            .warnings
            .first()
            .is_some_and(|w| w.message.contains("Duplicate footnote"))
    );
    assert_eq!(
        result.asciidoc,
        "Textfootnote:md-1[More] footnote:md-1[] footnote:md-2[Another] footnote:md-3[Second]\n"
    );
    let parsed = parse(&result.asciidoc, &Options::default())?;
    assert_eq!(parsed.warnings(), []);
    assert_eq!(parsed.document().footnotes().count(), 3);
    Ok(())
}

#[test]
fn local_links_match_visible_heading_text_in_both_directions() -> TestResult {
    let source = r##"[Go](#quick-start) [More](#1-more) [Code](#c)

## *Quick* **Start**

## 1 More

## C++

## Quick [Links](guide.md)

## `Next`

See <a href="#quick-links">links</a>.

<p><a href="#next">
Next
</a></p>"##;
    for variant in [Variant::CommonMark, Variant::Gfm] {
        let result = import(source, variant);
        assert_eq!(result.warnings, []);
        assert!(result.asciidoc.contains("[#1-more]\n== 1 More"));
        let parsed = parse(&result.asciidoc, &Options::default())?;
        assert_eq!(parsed.warnings(), []);
        for id in ["quick-start", "1-more", "c", "quick-links", "next"] {
            assert!(result.asciidoc.contains(&format!("xref:{id}[")), "{id}");
            assert!(parsed.document().references().contains(id), "{id}");
        }
    }
    Ok(())
}

#[test]
fn heading_links_retain_combining_marks() -> TestResult {
    let source = "## हिन्दी\n\n[Go](#हिन्दी)\n\n## Cafe\u{301}\n\n[Café](#cafe%CC%81)";
    for variant in [Variant::CommonMark, Variant::Gfm] {
        let result = import(source, variant);
        let parsed = parse(&result.asciidoc, &Options::default())?;
        assert_eq!(parsed.warnings(), []);
        for id in ["हिन्दी", "cafe\u{301}"] {
            assert!(result.asciidoc.contains(&format!("xref:{id}[")), "{id}");
            assert!(parsed.document().references().contains(id), "{id}");
        }
    }
    Ok(())
}

#[test]
fn local_fragments_decode_unicode_but_keep_delimiters_encoded() -> TestResult {
    for dest in ["#caf%C3%A9", "#café"] {
        let source = format!("## Café\n\n[Go]({dest})");
        let result = import(&source, Variant::Gfm);
        assert_eq!(result.asciidoc, "[[café]]\n== Café\n\nxref:café[Go]\n");
        let parsed = parse(&result.asciidoc, &Options::default())?;
        assert_eq!(parsed.warnings(), []);
        assert!(parsed.document().references().contains("café"));
    }
    assert_eq!(
        import("[Go](#a%0Ab%5D)", Variant::CommonMark).asciidoc,
        "link:++#a%0Ab%5D++[Go]\n"
    );
    Ok(())
}

#[test]
fn empty_tasks_keep_their_state_and_ordered_tasks_warn_once() -> TestResult {
    let result = import("- [x]\n- [ ]\n- [x] [Guide](guide.md)\n", Variant::Gfm);
    assert_eq!(result.warnings, []);
    let parsed = parse(&result.asciidoc, &Options::default())?;
    let BlockKind::UnorderedList(list) = parsed.document().blocks().next().ok_or("list")?.kind()
    else {
        return Err("missing checklist".into());
    };
    assert_eq!(
        list.items().map(ListItemRef::checked).collect::<Vec<_>>(),
        [
            Some(ListItemCheckedStatus::Checked),
            Some(ListItemCheckedStatus::Unchecked),
            Some(ListItemCheckedStatus::Checked)
        ]
    );

    let ordered = import("1. [x] Done\n2. [ ] Next\n", Variant::Gfm);
    assert_eq!(ordered.asciidoc, ". [x] Done\n. [ ] Next\n");
    assert_eq!(ordered.warnings.len(), 1);
    assert!(
        ordered
            .warnings
            .first()
            .is_some_and(|w| w.message.contains("Ordered task"))
    );
    Ok(())
}
