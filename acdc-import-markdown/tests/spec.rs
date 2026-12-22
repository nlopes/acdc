//! Import the published examples and compare what an `AsciiDoc` reader sees.
//! See spec/README.adoc for provenance and licensing.
use std::{collections::HashSet, error::Error, fmt::Write as _};

use acdc_converters_core::{Converter as _, Options};
use acdc_converters_html::{Converter, RenderOptions};
use acdc_import_markdown::{Variant, import};
use acdc_parser::{CompatibilityMode, Options as ParserOptions, SafeMode, parse};
use pulldown_cmark::{
    CodeBlockKind, Event, Options as MarkdownOptions, Parser, Tag, TagEnd, html::push_html,
};
use scraper::{ElementRef, Html, Selector};

type TestResult = Result<(), Box<dyn Error>>;

// Strip presentation wrappers, generated IDs and layout whitespace. Keep nesting,
// text, code whitespace, destinations, titles, list starts and cell alignment.
fn content(element: ElementRef<'_>, out: &mut String, markdown: bool) {
    let name = element.value().name();
    if element.attr("id") == Some("footer") || name == "colgroup" {
        return;
    }
    if name == "pre" || name == "code" {
        code(element, out, markdown);
        return;
    }
    if name == "input" && element.attr("type") == Some("checkbox") {
        out.push(if element.attr("checked").is_some() {
            '✓'
        } else {
            '❏'
        });
        return;
    }
    // A standalone HTML link or deletion has an implicit paragraph.
    let standalone = markdown
        && matches!(name, "a" | "del")
        && element
            .parent()
            .and_then(ElementRef::wrap)
            .is_some_and(|e| e.value().name() == "html");
    if standalone {
        out.push_str("<p>");
    }
    let kind = start_tag(element, out, markdown);
    for node in element.children() {
        if let Some(child) = ElementRef::wrap(node) {
            content(child, out, markdown);
        } else if let Some(text) = node.value().as_text() {
            if name == "li"
                && !text.trim().is_empty()
                && node
                    .prev_siblings()
                    .filter_map(ElementRef::wrap)
                    .any(|e| matches!(e.value().name(), "h1" | "h2" | "h3" | "h4" | "h5" | "h6"))
            {
                // In a tight list, text following a heading has no <p> wrapper.
                let _ = write!(
                    out,
                    "<p>{}</p>",
                    text.split_ascii_whitespace().collect::<Vec<_>>().join(" ")
                );
                continue;
            }
            if text.trim().is_empty()
                && matches!(
                    name,
                    "div"
                        | "blockquote"
                        | "body"
                        | "li"
                        | "ol"
                        | "ul"
                        | "table"
                        | "thead"
                        | "tbody"
                        | "tr"
                        | "td"
                        | "th"
                        | "html"
                )
            {
                continue;
            }
            let mut text: &str = text;
            if standalone || matches!(name, "td" | "th") || markdown && name == "div" {
                if node.prev_sibling().is_none() {
                    text = text.trim_start();
                }
                if node.next_sibling().is_none() {
                    text = text.trim_end();
                }
            }
            for c in text.chars() {
                if c.is_ascii_whitespace() {
                    if !out.ends_with(' ') {
                        out.push(' ');
                    }
                } else {
                    out.push(c);
                }
            }
        }
    }
    if !kind.is_empty() {
        let _ = write!(out, "</{kind}>");
    }
    if standalone {
        out.push_str("</p>");
    }
}

fn code(element: ElementRef<'_>, out: &mut String, markdown: bool) {
    let name = element.value().name();
    let text = element.text().collect::<String>();
    let text = if name == "pre" && markdown {
        text.strip_suffix('\n').unwrap_or(&text)
    } else {
        &text
    };
    let lang = element
        .child_elements()
        .find_map(|e| e.attr("class").and_then(|s| s.strip_prefix("language-")));
    let lang = lang
        .or_else(|| element.attr("language"))
        .filter(|lang| *lang != "text");
    let _ = write!(out, "<{name}{lang:?}>{text:?}</{name}>");
}

fn start_tag<'a>(element: ElementRef<'a>, out: &mut String, markdown: bool) -> &'a str {
    let name = element.value().name();
    let class = element.attr("class").unwrap_or_default();
    let kind = match name {
        "div"
            if markdown
                && element
                    .child_elements()
                    .all(|e| matches!(e.value().name(), "a" | "del" | "em" | "strong")) =>
        {
            "p"
        }
        "span" if class == "line-through" => "del",
        "div" | "html" | "body" | "head" | "thead" | "tbody" | "span" => "",
        "p" if element
            .parent()
            .and_then(ElementRef::wrap)
            .is_some_and(|p| {
                matches!(p.value().name(), "li" | "td" | "th")
                    && p.child_elements().next() == Some(element)
            }) =>
        {
            ""
        }
        _ => name,
    };
    if !kind.is_empty() {
        out.push('<');
        out.push_str(kind);
        match kind {
            "a" | "img" => {
                for attr in ["href", "src", "alt", "title"] {
                    if let Some(value) = element
                        .attr(attr)
                        .filter(|v| attr != "alt" || !v.is_empty())
                    {
                        let _ = write!(out, " {attr}={value:?}");
                    }
                }
            }
            "ol" => out.push_str(element.attr("start").unwrap_or("1")),
            "td" | "th" => out.push_str(
                element
                    .attr("align")
                    .or_else(|| {
                        class
                            .split_whitespace()
                            .find_map(|s| s.strip_prefix("halign-"))
                    })
                    .unwrap_or("left"),
            ),
            _ => {}
        }
        out.push('>');
    }
    kind
}

fn normalized(s: &str, markdown: bool) -> String {
    let mut output = String::new();
    content(
        Html::parse_fragment(s).root_element(),
        &mut output,
        markdown,
    );
    output
        .replace(" <ul>", "<ul>")
        .replace(" <ol", "<ol")
        .replace("</br> ", "</br>")
        .replace(" <blockquote>", "<blockquote>")
}

fn markdown(source: &str, variant: Variant) -> Parser<'_> {
    let options = match variant {
        Variant::CommonMark => MarkdownOptions::empty(),
        Variant::Gfm => {
            MarkdownOptions::ENABLE_GFM
                | MarkdownOptions::ENABLE_TABLES
                | MarkdownOptions::ENABLE_TASKLISTS
                | MarkdownOptions::ENABLE_STRIKETHROUGH
                | MarkdownOptions::ENABLE_FOOTNOTES
        }
    };
    Parser::new_ext(source, options)
}

// For unrepresentable HTML the import contract is to retain the literal
// content and warn. Build that alternative independently from the source
// events and still compare the entire document, including embedded markup.
fn literal_html(source: &str, variant: Variant) -> String {
    let events = markdown(source, variant).map(|event| {
        if let Event::Html(t) | Event::InlineHtml(t) = event {
            Event::Text(t)
        } else if event == Event::Start(Tag::HtmlBlock) {
            Event::Start(Tag::CodeBlock(CodeBlockKind::Indented))
        } else if event == Event::End(TagEnd::HtmlBlock) {
            Event::End(TagEnd::CodeBlock)
        } else {
            event
        }
    });
    let mut html = String::new();
    push_html(&mut html, events);
    html
}

fn check(variant: Variant, corpus: &str, count: usize, literal: &[usize]) -> TestResult {
    let options = ParserOptions::builder()
        .with_safe_mode(SafeMode::Secure)
        .build()?;
    let converter = Converter::new(
        Options::default(),
        ParserOptions::builder().with_safe_mode(SafeMode::Secure),
    )?;
    let mut differences = Vec::new();
    assert_eq!(corpus.lines().count(), count);
    for (index, line) in corpus.lines().enumerate() {
        let (id, source, expected): (usize, String, String) = serde_json::from_str(line)?;
        assert_eq!(id, index + 1);
        let result = import(&source, variant);
        let doc = parse(&result.asciidoc, &options)?;
        let rendered = converter.convert_to_string(
            doc.document(),
            &RenderOptions {
                embedded: false,
                ..RenderOptions::default()
            },
        )?;
        let body = rendered
            .split_once("<body")
            .and_then(|(_, s)| s.split_once('>'))
            .ok_or("missing body")?
            .1;
        let got = normalized(body, false);
        let want = if literal.contains(&id) {
            assert!(
                matches!(result.warnings.as_slice(), [warning] if warning.message.contains("Raw HTML")),
                "{variant:?} #{id} needs review"
            );
            normalized(&literal_html(&source, variant), true)
        } else if variant == Variant::Gfm && matches!(id, 620 | 621) {
            // GFM §6.8 shows the base rules here. §6.9 enables extended
            // autolinks for the same bare URLs and email addresses.
            let plain = import(&source, Variant::CommonMark);
            let parsed = parse(&plain.asciidoc, &options)?;
            let base = converter.convert_to_string(
                parsed.document(),
                &RenderOptions {
                    embedded: true,
                    ..RenderOptions::default()
                },
            )?;
            assert_eq!(normalized(&base, false), normalized(&expected, true));
            let label = source.trim();
            let scheme = if label.contains('@') { "mailto:" } else { "" };
            normalized(
                &format!("<p><a href=\"{scheme}{label}\">{label}</a></p>"),
                true,
            )
        } else {
            assert!(
                result.warnings.is_empty(),
                "{variant:?} #{id}: {:?}",
                result.warnings
            );
            normalized(&expected, true)
        };
        if got != want {
            eprintln!(
                "{variant:?} #{id} {source:?} -> {:?}\n  {want:?}\n  {got:?}",
                result.asciidoc
            );
            differences.push(id);
        }
    }
    assert!(
        differences.is_empty(),
        "{} differences: {differences:?}",
        differences.len()
    );
    Ok(())
}

#[test]
fn commonmark_0_31_2() -> TestResult {
    check(
        Variant::CommonMark,
        include_str!("spec/commonmark.jsonl"),
        652,
        &[
            21, 31, 148, 150, 151, 152, 153, 154, 155, 156, 157, 158, 161, 163, 164, 165, 167, 170,
            171, 172, 173, 174, 175, 176, 177, 178, 180, 181, 182, 184, 186, 187, 188, 191, 201,
            344, 476, 477, 491, 494, 524, 536, 613, 614, 615, 616, 617, 623, 625, 626, 627, 628,
            629, 630, 631, 642, 643,
        ],
    )
}

#[test]
fn gfm_0_29() -> TestResult {
    check(
        Variant::Gfm,
        include_str!("spec/gfm.jsonl"),
        677,
        &[
            118, 120, 121, 122, 123, 124, 125, 126, 127, 128, 131, 133, 134, 135, 137, 140, 141,
            142, 143, 144, 145, 146, 147, 149, 150, 151, 153, 155, 156, 157, 160, 170, 317, 327,
            354, 485, 486, 501, 504, 533, 545, 636, 637, 638, 639, 640, 646, 648, 649, 650, 651,
            652, 653, 654, 655, 657, 667, 668,
        ],
    )
}

#[test]
fn markdown_combinations() -> TestResult {
    let mut ids = HashSet::new();
    let mut differences = Vec::new();
    let mut commonmark = 0;
    let mut gfm = 0;
    let nested_code = Selector::parse("code *")?;
    for line in include_str!("spec/combinations.jsonl").lines() {
        let (name, dialects, source, expected): (&str, Vec<&str>, String, String) =
            serde_json::from_str(line)?;
        assert!(!dialects.is_empty(), "missing dialect for {name}");
        let want = normalized(&expected, true);
        for dialect in dialects {
            let id = format!("{dialect}-{name}");
            assert!(ids.insert((dialect, name)), "duplicate case {id}");
            let variant = match dialect {
                "commonmark" => {
                    commonmark += 1;
                    Variant::CommonMark
                }
                "gfm" => {
                    gfm += 1;
                    Variant::Gfm
                }
                _ => return Err(format!("unknown dialect in {id}").into()),
            };
            let result = import(&source, variant);
            assert_eq!(result.warnings, [], "{id}");
            for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
                let html = render_with_mode(&result.asciidoc, mode)?;
                // Normalization keeps code text but hides nested links and formatting.
                if normalized(&html, false) != want
                    || Html::parse_fragment(&html)
                        .select(&nested_code)
                        .next()
                        .is_some()
                {
                    differences.push(format!(
                        "{id} {mode:?}: {source:?} -> {:?}\n  expected {expected}\n  got {html}",
                        result.asciidoc
                    ));
                }
            }
        }
    }
    assert_eq!((commonmark, gfm), (46, 54));
    assert!(differences.is_empty(), "{}", differences.join("\n"));
    Ok(())
}

fn render_gfm(source: &str) -> Result<String, Box<dyn Error>> {
    let result = import(source, Variant::Gfm);
    assert_eq!(result.warnings, []);
    render_asciidoc(&result.asciidoc)
}

fn render_asciidoc(source: &str) -> Result<String, Box<dyn Error>> {
    render_with_mode(source, CompatibilityMode::Asciidoctor)
}

fn render_with_mode(source: &str, mode: CompatibilityMode) -> Result<String, Box<dyn Error>> {
    let options = ParserOptions::builder()
        .with_compatibility_mode(mode)
        .with_safe_mode(SafeMode::Secure)
        .build()?;
    let parsed = parse(source, &options)?;
    assert_eq!(parsed.warnings(), [], "{source}");
    let converter = Converter::new(
        Options::default(),
        ParserOptions::builder()
            .with_compatibility_mode(mode)
            .with_safe_mode(SafeMode::Secure),
    )?;
    Ok(converter.convert_to_string(
        parsed.document(),
        &RenderOptions {
            embedded: true,
            ..RenderOptions::default()
        },
    )?)
}

#[test]
fn footnote_blocks_use_inline_content_and_warn() -> TestResult {
    let result = import(
        "Text[^a] after.\n\n[^a]: More\n\n    ```js\n    log([1]);\n    log([2]);\n    ```\n\n    - first\n    - **second**\n\n    > Last",
        Variant::Gfm,
    );
    assert!(
        matches!(result.warnings.as_slice(), [warning] if warning.message.contains("inside footnotes"))
    );
    let html = render_asciidoc(&result.asciidoc)?;
    let (main, notes) = html
        .split_once(r#"<div id="footnotes">"#)
        .ok_or("footnotes")?;
    assert!(main.contains("</sup> after."), "{html}");
    assert!(
        normalized(notes, false).contains(
            r#"More <codeNone>"log([1]); log([2]);"</code> first; <strong>second</strong> Last"#
        ),
        "{html}"
    );
    Ok(())
}

#[test]
fn empty_footnote_definitions_resolve_on_first_and_later_use() -> TestResult {
    let html = render_gfm("First[^a] again[^a].\n\n[^a]:")?;
    assert_eq!(html.matches(r##"href="#_footnotedef_1""##).count(), 2);
    assert_eq!(html.matches(r#"id="_footnotedef_1""#).count(), 1);
    Ok(())
}

#[test]
fn hard_breaks_flatten_only_in_single_line_contexts() -> TestResult {
    let source = "## Title<br>here\n\n[click<br>here](guide.md) [go  \nnow](go.md)\n\nFirst  \nsecond[^a].\n\n[^a]: See *this<br>note*.";
    let html = render_gfm(source)?;
    for fragment in [
        ">Title here</h2>",
        ">click here</a>",
        ">go now</a>",
        "First<br>",
        "See <em>this note</em>.",
    ] {
        assert!(html.contains(fragment), "{html}");
    }
    Ok(())
}

#[test]
fn footnotes_keep_links_separate_from_surrounding_text() -> TestResult {
    let html = render_gfm("Text[^1]\n\n[^1]: See [the docs](file.md) for [details].")?;
    assert!(html.contains("class=\"footnote\""), "{html}");
    assert!(
        normalized(&html, false).contains(r#"See <a href="file.md">the docs</a> for [details]."#),
        "{html}"
    );
    Ok(())
}

fn check_gfm(source: &str) -> TestResult {
    let result = import(source, Variant::Gfm);
    assert_eq!(result.warnings, [], "{source}");
    let mut expected = String::new();
    push_html(&mut expected, markdown(source, Variant::Gfm));
    let want = normalized(&expected, true);
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let html = render_with_mode(&result.asciidoc, mode)?;
        // Normalization keeps code text but strips its descendants and link targets.
        assert_eq!(html.matches("<a ").count(), expected.matches("<a ").count());
        assert!(!html.contains("target="), "{html}");
        assert_eq!(normalized(&html, false), want, "{mode:?}: {source}");
    }
    Ok(())
}

#[test]
fn quoted_link_labels_keep_the_text_after_the_first_quote() -> TestResult {
    check_gfm(r#"['foo' and 'bar'](guide.md "Instructions")"#)?;
    check_gfm(r#"['one', then 'two'](guide.md "Steps")"#)?;
    check_gfm(r#"['old' and **new**](guide.md "Compare")"#)?;
    check_gfm("['foo' and 'bar'](guide.md)")
}

#[test]
fn link_labels_preserve_literal_attributes_and_generated_macros() -> TestResult {
    check_gfm(
        r#"[foo=bar](guide.md) [end^](guide.md "title") [a [b]](file.md)

[![Icon](icon.svg) Read](guide.md) [~~old~~](guide.md) [~~gone~~](C++/guide.md)

[![Icon](icon.svg "Image") Read, more](guide.md "Guide")"#,
    )
}

#[test]
fn nested_lists_preserve_sibling_blocks_and_item_ownership() -> TestResult {
    for source in [
        "- - - leaf",
        "- - - leaf\n  - sibling\n- next",
        "1. 1. 1. leaf",
        "- 1. - leaf",
        "- 3. leaf",
        "- one\n\n  3. three\n  4. four\n\n- two",
        "1. one\n\n   0. zero\n   1. first\n\n2. two",
        "- parent\n\n  more\n  - child",
        "- parent\n  - child\n  1. numbered\n- next",
        "1. parent\n   1. numbered\n   - child\n2. next",
        "- outer\n  - inner\n    - deep\n\n    more inner text\n  - next inner",
        "- outer\n  - inner\n    - deep\n\n    more inner text\n- next outer",
        "- outer\n  - inner\n    - deep\n\n    more inner text\n  - next inner\n\n  more outer text\n- next outer",
        "- outer\n  1. inner\n     - deep\n     1. ordered\n  2. next inner",
    ] {
        check_gfm(source)?;
    }
    // The tight item has no Markdown paragraph event after the listing.
    let html = render_gfm("- parent\n  ```\n  code\n  ```\n  more\n  - child\n- next")?;
    assert!(
        normalized(&html, false)
            .contains("</pre><p>more</p><ul><li>child</li></ul></li><li>next</li>"),
        "{html}"
    );
    Ok(())
}

#[test]
fn tight_list_continuations_keep_inline_roles_and_links() -> TestResult {
    for suffix in ["", "\n  ```\n  more\n  ```", "\n- next"] {
        let source = format!("- ```\n  [literal]\n  ```\n  ~~Old~~ [new](guide.md){suffix}");
        let result = import(&source, Variant::Gfm);
        assert_eq!(result.warnings, []);
        for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
            let html = render_with_mode(&result.asciidoc, mode)?;
            assert!(html.contains("<pre>[literal]</pre>"), "{html}");
            assert!(
                normalized(&html, false).contains(r#"<del>Old</del> <a href="guide.md">new</a>"#),
                "{html}"
            );
        }
    }
    Ok(())
}

#[test]
fn tight_list_continuations_end_before_the_next_item() -> TestResult {
    for source in [
        "- a\n  ```\n  code\n  ```\n  after\n- b",
        "1. a\n   ```\n   code\n   ```\n   after\n2. b",
    ] {
        let result = import(source, Variant::Gfm);
        for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
            let html = render_with_mode(&result.asciidoc, mode)?;
            assert!(
                normalized(&html, false).contains("</pre><p>after</p></li><li>b</li>"),
                "{html}"
            );
        }
    }
    Ok(())
}

#[test]
fn macro_attributes_keep_literal_formatting_and_replacements() -> TestResult {
    check_gfm(
        r#"[docs](guide.md "Use *exact* syntax, _underscores_, (C) and ...")

![\*literal\* \_alt\_ (TM) {author}](a.svg "+title+ #tag# (R) -- end")

![**plain** and `*literal*`](b.svg "a [bracket] and \"quotes\"")"#,
    )
}

#[test]
fn ipv6_destinations_keep_host_brackets_only() -> TestResult {
    let source = "[local](http://[::1]:8000/index.html) ![logo](https://[2001:db8::1]/a[b].png) [guide](http://[::1]/C++/guide.md) [path](a/[::1]/b)";
    for variant in [Variant::CommonMark, Variant::Gfm] {
        let result = import(source, variant);
        assert_eq!(result.warnings, []);
        let html = render_asciidoc(&result.asciidoc)?;
        assert!(
            html.contains(r#"href="http://[::1]:8000/index.html""#),
            "{html}"
        );
        assert!(
            html.contains(r#"src="https://[2001:db8::1]/a%5Bb%5D.png""#),
            "{html}"
        );
        assert!(
            html.contains(r#"href="http://[::1]/C%2B%2B/guide.md""#),
            "{html}"
        );
        assert!(html.contains(r#"href="a/%5B::1%5D/b""#), "{html}");
    }
    Ok(())
}

#[test]
fn protected_paths_keep_queries_fragments_and_punctuation() -> TestResult {
    check_gfm("[docs](README.md?plain=1) and [more](docs/what's-new.md)")?;
    check_gfm(
        "![screenshot](<image (1).png>) and ![icon](icon.svg?raw=true) and ![part](icon.svg#part)",
    )?;
    check_gfm("[![icon](icon.svg?raw=1)](README.md?plain=1)")?;
    check_gfm("[![icon](file:name.svg)](docs/what's-new.md)")
}

#[test]
fn link_labels_keep_code_containing_assignments_commas_and_quotes() -> TestResult {
    check_gfm("[`foo(a=1, b=2)`](docs.md) [Read `x=1`, then run](guide.md)")?;
    check_gfm(r#"[`foo(a="hi", b=2)`](docs.md "Docs")"#)?;
    check_gfm(r#"[`print(a, "test")`](api.md "API") [Read `"x"`, then run](guide.md "Guide")"#)?;
    check_gfm(r#"[`printf("{x}", 4)`](api.md "API")"#)
}

#[test]
fn linked_images_keep_protected_paths_titles_and_surrounding_text() -> TestResult {
    for source in [
        r#"[![CI](build_status.svg "Status")](build_log.md)"#,
        r#"[![CI](build_status.svg "Status")](build_log.md "Log")"#,
        r#"[![CI](build_status.svg "Status")](guide.md)"#,
        r#"[![CI, lint](badge.svg?raw=1 "Build, status") Read, more](build_log.md "Log")"#,
        r#"[Check, then ![CI](C++/badge.svg "Status")](build_log.md)"#,
        r#"[![CI](build_status.svg "Status") ~~old~~](build_log.md)"#,
        r#"[~~old~~ ![CI](build_status.svg "Status")](build_log.md)"#,
        r#"[![CI](build_status.svg "Status") `foo(a=1, b=2)`](build_log.md)"#,
    ] {
        check_gfm(source)?;
    }
    Ok(())
}

#[test]
fn heading_fragments_survive_emphasis_substitutions() -> TestResult {
    let source = "[Constructor](#__init__) [Type](#a-_type_-name) [Name](#snake_case)\n\n## `__init__`\n\n## `a-_type_-name`\n\n## `snake_case`";
    for variant in [Variant::CommonMark, Variant::Gfm] {
        let result = import(source, variant);
        assert_eq!(result.warnings, []);
        // Asciidoctor processes quotes before it recognizes an xref.
        assert!(
            result
                .asciidoc
                .contains("link:++#md:__init__++[Constructor]")
        );
        assert!(result.asciidoc.contains("link:++#a-_type_-name++[Type]"));
        assert!(result.asciidoc.contains("xref:snake_case[Name]"));
        for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
            let html = render_with_mode(&result.asciidoc, mode)?;
            for id in ["md:__init__", "a-_type_-name", "snake_case"] {
                assert!(html.contains(&format!(r#"<h2 id="{id}">"#)), "{html}");
                assert!(html.contains(&format!(r##"href="#{id}""##)), "{html}");
            }
        }
    }
    Ok(())
}

#[test]
fn heading_links_avoid_generated_section_and_document_ids() -> TestResult {
    let source = r#"[Jump](#content "Read") [Next](#_hello-1)

## Hello

## _hello

## _hello

## Content

[Go](#_hello)"#;
    let result = import(source, Variant::Gfm);
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let html = render_with_mode(&result.asciidoc, mode)?;
        assert_eq!(html.matches(r#"id="_hello""#).count(), 1);
        for id in ["md:_hello", "md:_hello-1", "md:content"] {
            assert_eq!(
                html.matches(&format!(r#"<h2 id="{id}">"#)).count(),
                1,
                "{html}"
            );
            assert!(html.contains(&format!(r##"href="#{id}""##)), "{html}");
        }
    }
    Ok(())
}

#[test]
fn heading_links_keep_their_anchors_and_titles() -> TestResult {
    let html = render_gfm(
        r#"[Guide](#-setup) [More](#installation--setup) [Again](#installation--setup-1) [Go](#hello "Jump")

## -Setup

## Installation & Setup

## Installation & Setup

## Hello"#,
    )?;
    for id in [
        "md:-setup",
        "md:installation::setup",
        "md:installation::setup-1",
        "hello",
    ] {
        assert!(html.contains(&format!(r#"<h2 id="{id}">"#)), "{html}");
        assert!(html.contains(&format!(r##"href="#{id}""##)), "{html}");
    }
    assert!(
        html.contains(r##"href="#hello" title="Jump">Go</a>"##),
        "{html}"
    );
    check_gfm("## Test ==\n\n### More ===\n\n## Other ===")
}

#[test]
fn invalid_url_authorities_stay_literal_and_do_not_hide_later_links() -> TestResult {
    for bad in [
        "https://example.org[1]",
        r"https://example.org\[Site\]",
        "www.example.org:bad",
        "https://example.org:65536",
        "https://example.org%2Fbad/path",
    ] {
        let source = format!("See {bad} and https://example.org:443/a[b].");
        let result = import(&source, Variant::Gfm);
        assert!(
            matches!(result.warnings.as_slice(), [w] if w.message.contains("URL")),
            "{source}"
        );
        for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
            let html = render_with_mode(&result.asciidoc, mode)?;
            assert_eq!(html.matches("<a ").count(), 1, "{html}");
            assert!(
                html.contains(r#"href="https://example.org:443/a%5Bb%5D""#),
                "{html}"
            );
            assert!(
                Html::parse_fragment(&html)
                    .root_element()
                    .text()
                    .collect::<String>()
                    .contains(bad),
                "{html}"
            );
        }
    }
    for variant in [Variant::CommonMark, Variant::Gfm] {
        let result = import(
            r#"<https://example.org:bad> [docs](https://example.org:bad "Guide") ![logo](https://example.org:bad/logo.svg)"#,
            variant,
        );
        assert_eq!(result.warnings.len(), 1);
        let html = render_asciidoc(&result.asciidoc)?;
        assert_eq!(
            normalized(&html, false),
            r#"<p>https://example.org:bad docs (https://example.org:bad "Guide") logo (https://example.org:bad/logo.svg)</p>"#
        );
    }
    Ok(())
}

#[test]
fn bare_urls_consume_pipe_escapes_only_inside_tables() -> TestResult {
    let source = r"| https://example.org/a\|b |
|---|
| www.example.org/c\|d\|e and https://example.org/f |

https://example.org/a\|b";
    let html = normalized(&render_gfm(source)?, false);
    for link in [
        r#"href="https://example.org/a%7Cb">https://example.org/a|b</a>"#,
        r#"href="http://www.example.org/c%7Cd%7Ce">www.example.org/c|d|e</a>"#,
        r#"href="https://example.org/f">https://example.org/f</a>"#,
        r#"href="https://example.org/a%5C%7Cb">https://example.org/a\|b</a>"#,
    ] {
        assert!(html.contains(link), "{html}");
    }
    Ok(())
}

#[test]
fn gfm_web_autolinks_respect_emphasis_boundaries() -> TestResult {
    let html = render_gfm("Visit _https://example.com_ now. See __www.example.org__, too.")?;
    assert_eq!(
        normalized(&html, false),
        concat!(
            r#"<p>Visit <em><a href="https://example.com">https://example.com</a></em> now. "#,
            r#"See <strong><a href="http://www.example.org">www.example.org</a></strong>, too.</p>"#,
        )
    );
    Ok(())
}

#[test]
fn gfm_bare_urls_leave_the_entire_punctuation_suffix_outside() -> TestResult {
    let html = render_gfm("(https://example.org/docs.) and (https://example.org/a(b)!).")?;
    assert_eq!(
        normalized(&html, false),
        r#"<p>(<a href="https://example.org/docs">https://example.org/docs</a>.) and (<a href="https://example.org/a(b)">https://example.org/a(b)</a>!).</p>"#
    );
    Ok(())
}

#[test]
fn consecutive_plus_signs_and_empty_fragments_keep_distinct_links() -> TestResult {
    check_gfm("[first](C++/guide.md) and [second](C++/other.md) [Back to top](#)")?;
    check_gfm("[![A](a.svg)](C++/one.md) and [![B](b.svg)](C++/two.md)")?;
    check_gfm("[![A](C++/a.svg) Read](one.md) and [![B](C++/b.svg) Read](two.md)")
}

#[test]
fn literal_inline_html_cannot_form_cross_references() -> TestResult {
    for variant in [Variant::CommonMark, Variant::Gfm] {
        let source = "This is <<name>>.";
        let result = import(source, variant);
        assert!(matches!(result.warnings.as_slice(), [w] if w.message.contains("Raw HTML")));
        let html = render_asciidoc(&result.asciidoc)?;
        assert_eq!(normalized(&html, false), "<p>This is <<name>>.</p>");
    }
    Ok(())
}

#[test]
fn literal_delimiters_do_not_pair_across_inline_events() -> TestResult {
    for source in [
        "+1 for [the docs](docs.md) on C++.",
        "#1 [guide](guide.md) on C#",
        "a^b[link](guide.md)c^d and x~y**bold**z~w",
    ] {
        check_gfm(source)?;
    }
    Ok(())
}

#[test]
fn single_character_underlines_stay_in_prose() -> TestResult {
    for mark in ["+", "^", "~", "\\-", "\\="] {
        check_gfm(&format!("A\n{mark}\nB"))?;
    }
    Ok(())
}

#[test]
fn automatic_and_numbered_callouts_remain_prose() -> TestResult {
    for variant in [Variant::CommonMark, Variant::Gfm] {
        let result = import("<.> automatic callout\n\n<1> numbered callout", variant);
        assert_eq!(result.warnings, []);
        for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
            let html = render_with_mode(&result.asciidoc, mode)?;
            assert_eq!(
                normalized(&html, false),
                "<p><.> automatic callout</p><p><1> numbered callout</p>"
            );
        }
    }
    Ok(())
}

#[test]
fn escaped_quote_markers_stay_in_paragraphs() -> TestResult {
    check_gfm("\\> 10 items require approval\n\n\\>\n\n\\> **also bold**\n\n> Actual quote")
}

#[test]
fn prose_stays_in_paragraphs_across_inline_and_block_boundaries() -> TestResult {
    check_gfm("~~old~~ [new](guide.md)\n\nAlso\n~~gone~~ [here](index.md)")?;
    check_gfm("Term::\n\nExplanation.\n\nTerm:: Definition")
}

#[test]
fn leading_hard_breaks_keep_the_paragraph_inline() -> TestResult {
    for start in ["<br>", "\\\n", "<br><br>"] {
        let source = format!("{start}**bold** [docs](a.md)");
        let result = import(&source, Variant::Gfm);
        for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
            let html = render_with_mode(&result.asciidoc, mode)?;
            assert!(html.contains("<p><br>"), "{html}");
            assert!(
                html.contains(r#"<strong>bold</strong> <a href="a.md">docs</a>"#),
                "{html}"
            );
            assert_eq!(
                html.matches("<br>").count(),
                if start == "<br><br>" { 2 } else { 1 }
            );
        }
    }
    Ok(())
}

#[test]
fn image_descriptions_keep_breaks_and_unknown_html() -> TestResult {
    for variant in [Variant::CommonMark, Variant::Gfm] {
        let result = import(
            "![Before<br>after <BR />\n*more* <img src=\"a.png\" alt=\"text\">](comparison.png)",
            variant,
        );
        assert_eq!(result.warnings, []);
        let html = render_asciidoc(&result.asciidoc)?;
        assert!(html.contains(r#"alt="Before after more text""#), "{html}");

        let result = import(
            "![Hello <username> and ![<guest>](g.png)](profile.png)",
            variant,
        );
        assert!(matches!(result.warnings.as_slice(), [w] if w.message.contains("Raw HTML")));
        let html = render_asciidoc(&result.asciidoc)?;
        assert!(
            normalized(&html, false).contains(r#"alt="Hello <username> and <guest>""#),
            "{html}"
        );
    }
    Ok(())
}

#[test]
fn closing_formatting_preserves_trailing_hard_breaks() -> TestResult {
    for (source, expected) in [
        ("**Test<br>** next", "<strong>Test</strong><br></br>next"),
        ("*Test<br/>*\nnext", "<em>Test</em><br></br>next"),
        ("~~Test<br />~~ next", "<del>Test</del><br></br>next"),
        (
            "***Test<br>*** next",
            "<em><strong>Test</strong></em><br></br>next",
        ),
        (
            "<b>Test<br><br></b> next",
            "<strong>Test</strong><br></br><br></br>next",
        ),
        ("<em>Test  \n</em>next", "<em>Test</em><br></br>next"),
        ("before <b><br></b>next", "before <br></br>next"),
    ] {
        let result = import(source, Variant::Gfm);
        assert_eq!(result.warnings, [], "{source}");
        for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
            let html = render_with_mode(&result.asciidoc, mode)?;
            assert_eq!(
                normalized(&html, false),
                format!("<p>{expected}</p>"),
                "{source}\n{}",
                result.asciidoc
            );
        }
    }
    Ok(())
}

#[test]
fn markdown_hard_breaks_consume_horizontal_whitespace() -> TestResult {
    for spaces in ["", " ", "\t", " \t "] {
        let source = format!("First{spaces}\\\nnext");
        for variant in [Variant::CommonMark, Variant::Gfm] {
            let result = import(&source, variant);
            assert_eq!(result.warnings, []);
            for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
                let html = render_with_mode(&result.asciidoc, mode)?;
                assert_eq!(normalized(&html, false), "<p>First<br></br>next</p>");
            }
        }
    }
    Ok(())
}

#[test]
fn plain_html_divs_keep_text_literal_between_paragraphs() -> TestResult {
    let source = "Before\n<DIV>\n  *Emphasized* &amp; &#42;stars&#42;\n  {name} https://example.org\n</DIV>\n\nAfter";
    for variant in [Variant::Gfm, Variant::CommonMark] {
        let result = import(source, variant);
        assert_eq!(result.warnings, []);
        for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
            let html = render_with_mode(&result.asciidoc, mode)?;
            assert_eq!(
                normalized(&html, false),
                "<p>Before</p><p>*Emphasized* & *stars* {name} https://example.org</p><p>After</p>"
            );
        }
    }
    Ok(())
}

#[test]
fn unsupported_html_divs_stay_literal() -> TestResult {
    for source in [
        "<div id=\"intro\">Intro</div>",
        "<div>A<!-- note -->B</div>",
        "<div><![CDATA[text]]></div>",
        "<div>text <em>and markup</em></div>",
        "<div>\ninclude::secret[]\n</div>",
        "<div>Before\n  include&#58;:secret[]\n</div>",
        "<div>   </div>",
        "<div>\n\n*Emphasized* text.\n\n</div>",
        "<div>text</div>\ntrailing",
        "<div>text</div>\n\u{a0}",
    ] {
        for variant in [Variant::Gfm, Variant::CommonMark] {
            let result = import(source, variant);
            assert!(
                matches!(result.warnings.as_slice(), [w] if w.message.contains("Raw HTML")),
                "{source}"
            );
            for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
                let html = render_with_mode(&result.asciidoc, mode)?;
                assert_eq!(
                    normalized(&html, false),
                    normalized(&literal_html(source, variant), true),
                    "{source}"
                );
            }
        }
    }
    Ok(())
}

#[test]
fn standalone_html_breaks_preserve_paragraph_boundaries() -> TestResult {
    for tag in ["<br>", "<BR/>", "  <Br />  ", "<br  />"] {
        let source = format!("Before\n\n{tag}\n\nAfter");
        for variant in [Variant::Gfm, Variant::CommonMark] {
            let result = import(&source, variant);
            assert_eq!(result.warnings, []);
            assert_eq!(result.asciidoc, "Before\n\n{empty} +\n{empty}\n\nAfter\n");
            for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
                let html = render_with_mode(&result.asciidoc, mode)?;
                assert_eq!(
                    normalized(&html, false),
                    "<p>Before</p><p><br></br></p><p>After</p>"
                );
            }
        }
    }
    Ok(())
}

#[test]
fn html_breaks_with_attributes_or_siblings_stay_literal() {
    for source in [
        "<br clear=\"all\">",
        "<br>\ntext",
        "<br>\n<br>",
        "<br>\n\u{a0}",
    ] {
        for variant in [Variant::Gfm, Variant::CommonMark] {
            let result = import(source, variant);
            assert!(
                matches!(result.warnings.as_slice(), [w] if w.message.contains("Raw HTML")),
                "{source}"
            );
            assert_eq!(result.asciidoc, format!("....\n{source}\n....\n"));
        }
    }
}

#[test]
fn html_breaks_consume_adjacent_spaces_and_soft_breaks() -> TestResult {
    for source in [
        "first<br>\nsecond",
        "first <BR/>\nsecond",
        "first <br /> second",
    ] {
        let html = render_gfm(source)?;
        assert_eq!(normalized(&html, false), "<p>first<br></br>second</p>");
    }
    Ok(())
}

#[test]
fn named_macro_examples_stay_visible() -> TestResult {
    check_gfm(
        "A literal anchor:id[] or indexterm:[Term]. Also indexterm2:[Foo], latexmath:[x], asciimath:[y] and footnoteref:[a,b].",
    )?;
    check_gfm("audio::audio.mp3[]\n\nvideo::video.mp4[]\n\ntoc::[]")
}

#[test]
fn description_list_separators_stay_literal_in_code_and_attributes() -> TestResult {
    for separator in ["::", ":::", "::::", ";;"] {
        let value = format!("key{separator} value");
        for source in [
            format!("Use `{value}` here."),
            format!("Use `{{key}}{separator} value` here."),
            format!("![{value}](img.png)"),
            format!(r#"[Guide](guide.md "{value}")"#),
            format!("[`{value}`](guide.md)"),
        ] {
            check_gfm(&source)?;
        }
    }
    check_gfm("Use `std::string`, `key;;value` and `key::\tvalue` here.")
}

#[test]
fn macro_openers_in_prose_and_code_are_literal() -> TestResult {
    check_gfm("`$((count + 1))` and `<<target>>` and `(((index)))` and ((term))")
}

#[test]
fn punctuation_before_inline_formatting_keeps_the_span() -> TestResult {
    check_gfm("`user`:`password` and Step:**important** and {x}*after* and }`code`")
}

#[test]
fn formatting_ends_before_adjacent_macros() -> TestResult {
    check_gfm("**bold**[docs](a.md) *em*[link](b.md) `code`[link](c.md) **see**![alt](a.svg)")?;
    let html = render_gfm("**world**[^1] *see*<img src=\"a.svg\" alt=\"alt\">\n\n[^1]: note")?;
    assert!(html.contains("<strong>world</strong><sup"), "{html}");
    assert!(html.contains("<em>see</em><span class=\"image\""), "{html}");
    Ok(())
}

#[test]
fn strikethrough_keeps_enclosing_emphasis_and_strong_styles() -> TestResult {
    check_gfm("*First ~~old~~* and _~~deleted~~_")?;
    check_gfm("***~~old~~*** and **~~deleted~~** and __*~~removed~~*__")?;
    check_gfm("*~~**old**~~* and *~~new `code`~~* and ~~***old***~~")
}

#[test]
fn inline_roles_and_delimiters_stay_with_their_spans() -> TestResult {
    for source in [
        "Use [~~old~~] labels.",
        "Use [formerly ~~old~~] labels.",
        "[~~old~~] and [**bold** ~~deleted~~]",
        "Use [API]**bold** and [API]`code` and [API]*emphasis*",
        "~~removed~~new and pre~~fix~~ed",
        "~~one~~two ~~three~~",
        "**bold**_italic_ and `code`_italic_ and _italic_**bold**",
    ] {
        check_gfm(source)?;
    }
    Ok(())
}

#[test]
fn html_formatting_keeps_boundary_spaces_outside_the_delimiters() -> TestResult {
    let html = render_gfm("<b> A </b> and <b> B </b>")?;
    assert_eq!(
        normalized(&html, false),
        "<p><strong>A</strong> and <strong>B</strong></p>"
    );
    Ok(())
}

#[test]
fn directives_after_list_and_footnote_prefixes_have_no_visible_escape() -> TestResult {
    check_gfm("- include::sample.adoc[]\n- ifdef::flag[]")?;
    check_gfm("- include::sample.adoc[]\n\n- endif::[]")?;
    let html = render_gfm("See [^a].\n\n[^a]: include::sample.adoc[]")?;
    assert!(
        normalized(&html, false).contains(". include::sample.adoc[]"),
        "{html}"
    );
    Ok(())
}

#[test]
fn directive_escapes_account_for_the_rest_of_the_line() -> TestResult {
    for suffix in ["<br>next", "\\\nnext", "**end**", "`code`", "\nnext"] {
        check_gfm(&format!("include::a[]{suffix}"))?;
        check_gfm(&format!("before\nifdef::flag[]{suffix}"))?;
    }
    check_gfm("- before\n  include::a[]**more**")
}

#[test]
fn incomplete_directives_in_prose_have_no_visible_escape() -> TestResult {
    check_gfm(
        "include::file.adoc[] is an example\n\ninclude::missing[\n\nifdef::name[] and more\n\nendif::[] **example**",
    )
}

#[test]
fn verbatim_directive_examples_preserve_existing_escapes() -> TestResult {
    check_gfm(
        r"```adoc
\include::foo[]
include::foo
include::foo[]
include::missing[
\\include::foo[]
\ifdef::name[]
ifdef::name
\endif::[]
```",
    )?;
    check_gfm("    include::foo\n    include:: foo[]\n    include::foo[]  ")
}

#[test]
fn quotes_and_apostrophes_cannot_consume_code_delimiters() -> TestResult {
    check_gfm(r#"Use "`foo`" or '`bar`' and `foo`'s configuration."#)?;
    check_gfm(r#"Use "`"quoted"`" and [`foo`'s docs](guide.md)"#)
}

#[test]
fn fenced_code_keeps_commas_in_the_language_label() -> TestResult {
    for variant in [Variant::CommonMark, Variant::Gfm] {
        for info in [
            "rust,no_run",
            "rust,no_run,edition2021 extra",
            "rust,linenums",
        ] {
            let source = format!("```{info}\nfn main() {{}}\n```\n");
            check_code(&source, variant, &["fn main() {}"])?;
        }
    }
    Ok(())
}

#[test]
fn fenced_code_rejects_attribute_syntax_in_language_labels() {
    for label in [r#"rust",linenums"#, "rust,role=example", "rust,no_run]"] {
        let result = import(&format!("```{label}\ncode\n```\n"), Variant::Gfm);
        assert_eq!(result.asciidoc, "----\ncode\n----\n");
        assert!(
            matches!(result.warnings.as_slice(), [warning] if warning.message.contains("Code block language"))
        );
    }
}

#[test]
fn inline_and_block_code_stay_literal() -> TestResult {
    check_gfm(
        "`don't` `git@example.com:org/repo.git`\n\n```rust\nlet n = 1; // <1>\n```\n\n    indented <.>\n    <!--2-->",
    )
}

#[test]
fn inline_code_keeps_searchable_punctuation() -> TestResult {
    for variant in [Variant::CommonMark, Variant::Gfm] {
        for value in [
            "BAT_CONFIG_PATH",
            "a && b",
            "[A-Z]+_X",
            "rg -w '[A-Z]+_SUSPEND'",
            r"rg -w 'Sherlock [A-Z]\w+'",
        ] {
            check_code(&format!("`{value}`"), variant, &[value])?;
            check_code(
                &format!("Use `{value}` with *care* and `{{name}}`."),
                variant,
                &[value],
            )?;
        }
        check_code("**Try**`[A-Z]+_X`*now*", variant, &["[A-Z]+_X"])?;
        check_code(
            r#"[`BAT_CONFIG_PATH` and `a && b` and `[A-Z]+_X`](guide.md "Guide")"#,
            variant,
            &["BAT_CONFIG_PATH", "a && b"],
        )?;
        check_code(
            "`https://example.org/a_b` `a -> b` `key:: value` `__init__` `&amp;` `&#95;`",
            variant,
            &[],
        )?;
        check_code(
            "`[x]++` `[x]:: value` `link:page[Go]` `[[id]]` `[x]+` and `{name}`",
            variant,
            &[],
        )?;
    }
    check_code(
        "| Command |\n| --- |\n| `rg -w '[A-Z]+_SUSPEND'` |\n| `make && test` |",
        Variant::Gfm,
        &["rg -w '[A-Z]+_SUSPEND'", "make && test"],
    )
}

#[test]
fn brackets_in_code_do_not_close_a_footnote() -> TestResult {
    let result = import("Note[^1]\n\n[^1]: Use `[A-Z]+_X` here.", Variant::Gfm);
    assert_eq!(result.warnings, []);
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let html = render_with_mode(&result.asciidoc, mode)?;
        let doc = Html::parse_fragment(&html);
        let note = doc
            .select(&Selector::parse("#footnotes .footnote")?)
            .next()
            .ok_or("missing footnote")?;
        assert!(
            note.inner_html()
                .contains("Use <code>[A-Z]+_X</code> here."),
            "{html}"
        );
    }
    Ok(())
}

fn check_code(source: &str, variant: Variant, verbatim: &[&str]) -> TestResult {
    let result = import(source, variant);
    assert_eq!(result.warnings, [], "{source}");
    for value in verbatim {
        assert!(result.asciidoc.contains(value), "{}", result.asciidoc);
    }
    let mut expected = String::new();
    push_html(&mut expected, markdown(source, variant));
    let want = normalized(&expected, true);
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let html = render_with_mode(&result.asciidoc, mode)?;
        assert_eq!(normalized(&html, false), want, "{mode:?}: {source}");
        // Normalization would hide a link or other markup inside the code.
        let doc = Html::parse_fragment(&html);
        assert!(
            doc.select(&Selector::parse("code *")?).next().is_none(),
            "{html}"
        );
    }
    Ok(())
}

#[test]
fn operator_cells_cannot_end_a_table() -> TestResult {
    for source in [
        "| Op |\n| --- |\n| === |\n| ==== |",
        "<table><tr><th>Op</th></tr><tr><td>===</td></tr><tr><td>====</td></tr></table>",
    ] {
        check_gfm(source)?;
    }
    Ok(())
}

#[test]
fn gfm_email_autolinks_respect_emphasis_boundaries() -> TestResult {
    let html = render_gfm(
        "Contact _support@example.com_\n\nAsk __first_last@example.com__, or _help@example.com_ now.\n\n_leading@example.com",
    )?;
    assert_eq!(
        normalized(&html, false),
        concat!(
            r#"<p>Contact <em><a href="mailto:support@example.com">support@example.com</a></em></p>"#,
            r#"<p>Ask <strong><a href="mailto:first_last@example.com">first_last@example.com</a></strong>, "#,
            r#"or <em><a href="mailto:help@example.com">help@example.com</a></em> now.</p>"#,
            r#"<p><a href="mailto:_leading@example.com">_leading@example.com</a></p>"#,
        )
    );
    Ok(())
}

#[test]
fn email_autolinks_outside_the_mailto_grammar_keep_the_full_address() -> TestResult {
    check_gfm("<o'connor@example.org> and <user@localhost> and <a@my--host.org>")?;
    check_gfm("<foo!bar@example.org> <dev++tools@localhost>")?;
    check_gfm("<a__b__c@example.com> <first._a_.last@example.org>")
}

#[test]
fn gfm_recognizes_autolinks_before_decoding_escapes_and_entities() -> TestResult {
    let html = render_gfm(
        r"foo\@example.com https\://example.com foo&#64;example.com https&#58;//example.com https://example.com/doc&copy;",
    )?;
    assert_eq!(
        normalized(&html, false),
        r#"<p>foo@example.com https://example.com foo@example.com https://example.com <a href="https://example.com/doc">https://example.com/doc</a>©</p>"#
    );
    let html =
        render_gfm(r#"See <a href="guide.md">https://example.com</a> and www.example.com."#)?;
    assert_eq!(html.matches("<a ").count(), 2, "{html}");
    assert!(html.contains(r#"href="guide.md""#), "{html}");
    Ok(())
}

#[test]
fn gfm_keeps_interior_formatting_markers_in_bare_urls() -> TestResult {
    for path in ["foo*bar*baz", "foo**bar**baz", "foo~~bar~~baz", "_foo_/bar"] {
        let url = format!("https://example.com/{path}");
        let html = render_gfm(&format!("Read {url} then *this*."))?;
        assert_eq!(
            normalized(&html, false),
            format!(r#"<p>Read <a href="{url}">{url}</a> then <em>this</em>.</p>"#)
        );
    }
    let html = render_gfm("*https://example.com/a* and **www.example.com/b**")?;
    assert_eq!(
        normalized(&html, false),
        r#"<p><em><a href="https://example.com/a">https://example.com/a</a></em> and <strong><a href="http://www.example.com/b">www.example.com/b</a></strong></p>"#
    );
    Ok(())
}

#[test]
fn gfm_keeps_unpaired_url_punctuation_as_text() -> TestResult {
    let html = render_gfm("https://example.com/foo*bar*.")?;
    assert_eq!(
        normalized(&html, false),
        r#"<p><a href="https://example.com/foo*bar">https://example.com/foo*bar</a>*.</p>"#
    );
    Ok(())
}

#[test]
fn linked_html_images_keep_their_destinations_and_layout() -> TestResult {
    let source = r#"*See*<a href="site?a=1&b=2" target="_blank"><img src="a.svg?x=3&amp;y=4" alt="A &amp; B"></a>.
See <a href="docs"><img src="guide.png" width="70"></a>.
<a href="https://example.org/a--b?q=++a++" target="_blank"><img src="c.svg"></a>

<p align="center"><a href="home"><img src="pic.svg" title="Hint"></a></p>

<div align="right">
<a href="https://example.org/run?edition=2018&gist=1" target="_blank">
<img align="center" width="85" src="run.png">
</a>
</div>

<a href="home">
  <img width="60px" height="60px" src="logo.svg" align="right" />
</a>

<img align="right" height="150px" src="mascot.svg" alt="Dino">"#;
    for variant in [Variant::Gfm, Variant::CommonMark] {
        let result = import(source, variant);
        assert_eq!(result.warnings, []);
        for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
            let html = render_with_mode(&result.asciidoc, mode)?;
            let doc = Html::parse_fragment(&html);
            for selector in [
                r#"p > .image > a[href="site?a=1&b=2"][target="_blank"][rel="noopener"] > img[src="a.svg?x=3&y=4"][alt="A & B"]"#,
                "p > em + .image",
                r#"a[href="https://example.org/a--b?q=++a++"] > img[src="c.svg"]"#,
                r#"p > .image > a[href="docs"] > img[src="guide.png"][width="70"]"#,
                r#".paragraph.text-center a[href="home"] > img[src="pic.svg"][title="Hint"]"#,
                r#".imageblock.text-right a[href="https://example.org/run?edition=2018&gist=1"][target="_blank"] > img[src="run.png"][width="85"][alt=""]"#,
                r#".imageblock.right a[href="home"] > img[src="logo.svg"][width="60"][height="60"]"#,
                r#".imageblock.right img[src="mascot.svg"][height="150"][alt="Dino"]"#,
            ] {
                assert_eq!(doc.select(&Selector::parse(selector)?).count(), 1, "{html}");
            }
        }
    }
    Ok(())
}

#[test]
fn html_badge_rows_collect_fragments_and_preserve_breaks() -> TestResult {
    let source = r##"## Before

<p align="center">
  <img src="logo.svg" alt="Logo"><br>
  <a href="#before"><img src="ci.svg" alt="CI"></a>
  <a href="#badge"><img src="b.svg" alt="Build"></a><br/>
  A <i>small</i> example.
</p>

## Badge"##;
    for variant in [Variant::Gfm, Variant::CommonMark] {
        let result = import(source, variant);
        assert_eq!(result.warnings, []);
        assert!(result.asciidoc.contains(" +\nA _small_ example.\n"));
        for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
            let html = render_with_mode(&result.asciidoc, mode)?;
            let doc = Html::parse_fragment(&html);
            let paragraph = doc
                .select(&Selector::parse(".paragraph.text-center p")?)
                .next()
                .ok_or("missing badge row")?;
            assert_eq!(paragraph.select(&Selector::parse("br")?).count(), 2);
            assert_eq!(
                paragraph
                    .select(&Selector::parse("img")?)
                    .map(|i| i.attr("alt"))
                    .collect::<Vec<_>>(),
                [Some("Logo"), Some("CI"), Some("Build")]
            );
            for selector in [
                "h2#before",
                "h2#badge",
                r##"a[href="#before"] > img[src="ci.svg"]"##,
                r##"a[href="#badge"] > img[src="b.svg"]"##,
            ] {
                assert_eq!(doc.select(&Selector::parse(selector)?).count(), 1, "{html}");
            }
            assert!(html.contains("A <em>small</em> example."), "{html}");
        }
    }
    Ok(())
}

#[test]
fn html_badge_rows_reject_incomplete_or_unsupported_content_as_a_unit() -> TestResult {
    for source in [
        r#"<p><a href="ok"><img src="a"></a> <widget>text</widget></p>"#,
        r#"<div><a href="ok"><img src="a" data-extra="x"></a></div>"#,
        r#"<p><a href="ok"><img src="a" width="half"></a></p>"#,
        r#"<p><a href="ok"><img src="a" src="b"></a></p>"#,
        r#"<p><a href="ok"><img src="a"></p>"#,
        r#"<p><a href="ok"><img src="a"></a></p>trailing"#,
        r#"<p><a href="ok"><img src="a"></a>trailing</p>"#,
        r#"<p><a href="ok"><img src="a"></a><br>include::secret[]</p>"#,
        r#"<p><a href="ok"><img src="a"></a><br>include&#58;:secret[]</p>"#,
        r#"<p><a href="data:text/plain,hello"><img src="a"></a></p>"#,
        r#"<p><a href="ok"><img src="data:text/plain,hello"></a></p>"#,
    ] {
        for variant in [Variant::Gfm, Variant::CommonMark] {
            let result = import(source, variant);
            assert!(
                matches!(result.warnings.as_slice(), [w] if w.message.contains("Raw HTML")),
                "{source}"
            );
            assert_eq!(result.asciidoc, format!("....\n{source}\n....\n"));
            for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
                let html = render_with_mode(&result.asciidoc, mode)?;
                assert!(!html.contains("<img ") && !html.contains("<a "), "{html}");
            }
        }
    }
    Ok(())
}

#[test]
fn rejected_image_links_stay_literal_and_do_not_assign_heading_ids() -> TestResult {
    let source = r##"## Badge

See <a href="#badge" target="other"><img src="a"></a>.

<p><a href="#badge"><img src="ok"></a> <span>more</span></p>"##;
    let result = import(source, Variant::Gfm);
    assert_eq!(result.warnings.len(), 1);
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let html = render_with_mode(&result.asciidoc, mode)?;
        let doc = Html::parse_fragment(&html);
        assert!(
            doc.select(&Selector::parse("img, a, #badge")?)
                .next()
                .is_none(),
            "{html}"
        );
        assert!(
            doc.root_element()
                .text()
                .collect::<String>()
                .contains(r##"See <a href="#badge" target="other"><img src="a"></a>."##)
        );
    }
    Ok(())
}

#[test]
fn aligned_html_navigation_keeps_links_labels_and_brackets() -> TestResult {
    let source = r##"## Intro

<p align="center">
  <a href="#intro">Back</a> •
  <a href="#next">Goals, alternatives</a><br>
  [English]
  [<a href="doc/fr.md">Français</a>]
  [<a href="doc/ja.md">日本語</a>]
</p>

<p align="center"><a href="#next"><img src="badge.svg"></a></p>

## Next"##;
    for variant in [Variant::Gfm, Variant::CommonMark] {
        let result = import(source, variant);
        assert_eq!(result.warnings, []);
        for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
            let html = render_with_mode(&result.asciidoc, mode)?;
            let doc = Html::parse_fragment(&html);
            let nav = doc
                .select(&Selector::parse(".paragraph.text-center p")?)
                .next()
                .ok_or("missing navigation")?;
            assert_eq!(nav.select(&Selector::parse("br")?).count(), 1);
            assert_eq!(
                nav.select(&Selector::parse("a")?)
                    .map(|a| (a.attr("href"), a.text().collect::<String>()))
                    .collect::<Vec<_>>(),
                [
                    (Some("#intro"), "Back".into()),
                    (Some("#next"), "Goals, alternatives".into()),
                    (Some("doc/fr.md"), "Français".into()),
                    (Some("doc/ja.md"), "日本語".into())
                ]
            );
            assert_eq!(
                nav.text()
                    .collect::<String>()
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" "),
                "Back • Goals, alternatives [English] [Français] [日本語]"
            );
            for selector in [
                "h2#intro",
                "h2#next",
                r##"a[href="#next"] > img[src="badge.svg"]"##,
            ] {
                assert_eq!(doc.select(&Selector::parse(selector)?).count(), 1, "{html}");
            }
        }
    }
    Ok(())
}

#[test]
fn aligned_html_preserves_emphasis_around_links_and_collapses_indentation() -> TestResult {
    let source = r#"<p align="center">
  <em>
    One
    · Two &amp; Three
  </em>
  <br />
  <em>
    <a href="https://example.org/plugins?a=1&b=2">
      Your favorite language?
    </a>
  </em>
</p>

<div align="right"><strong>Docs</strong> <a href="guide.md" title="Start here">Guide</a></div>"#;
    for variant in [Variant::Gfm, Variant::CommonMark] {
        let result = import(source, variant);
        assert_eq!(result.warnings, []);
        for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
            let html = render_with_mode(&result.asciidoc, mode)?;
            let doc = Html::parse_fragment(&html);
            for (selector, label) in [
                (".text-center p > em:first-child", "One · Two & Three"),
                (
                    r#".text-center br + em > a[href="https://example.org/plugins?a=1&b=2"]"#,
                    "Your favorite language?",
                ),
                (".text-right p > strong", "Docs"),
                (
                    r#".text-right a[href="guide.md"][title="Start here"]"#,
                    "Guide",
                ),
            ] {
                let item = doc
                    .select(&Selector::parse(selector)?)
                    .next()
                    .ok_or_else(|| format!("{selector} missing in {html}"))?;
                assert_eq!(item.text().collect::<String>(), label);
            }
        }
    }
    Ok(())
}

#[test]
fn unsupported_aligned_html_stays_literal_without_registering_links() {
    for body in [
        "<span>other</span>",
        r#"<a href="other" data-extra="x">other</a>"#,
        r#"<a href="other" href="again">other</a>"#,
        r#"<a href="data:text/plain,hello">other</a>"#,
        r#"<a href="outer"><a href="inner">other</a></a>"#,
        "<em>wrong</i>",
        "<em>unclosed",
        "<em>one<br>two</em>",
        r#"<a href="empty"> </a>"#,
        r#"<a href="other">unclosed"#,
        "<br>include&#58;:secret[]",
        r#"<img src="unsupported.svg">"#,
    ] {
        let raw = format!(r##"<p align="center"><a href="#intro">Back</a> {body}</p>"##);
        for variant in [Variant::Gfm, Variant::CommonMark] {
            let result = import(&format!("## Intro\n\n{raw}"), variant);
            assert!(
                matches!(result.warnings.as_slice(), [w] if w.message.contains("Raw HTML")),
                "{raw}"
            );
            assert!(
                result.asciidoc.ends_with(&format!("....\n{raw}\n....\n")),
                "{}",
                result.asciidoc
            );
            assert!(!result.asciidoc.contains("[[intro]]"));
        }
    }
}

#[test]
fn aligned_html_keeps_asciidoc_block_markers_as_paragraph_text() -> TestResult {
    let source = r#"<p align="center">NOTE: <a href="docs">Docs</a></p>

<p align="center">1. <a href="page">Page</a></p>

<p align="center"><del>Old</del> <a href="new">New</a></p>"#;
    let result = import(source, Variant::Gfm);
    assert_eq!(result.warnings, []);
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let html = render_with_mode(&result.asciidoc, mode)?;
        let doc = Html::parse_fragment(&html);
        let paragraphs = doc
            .select(&Selector::parse(".paragraph.text-center p")?)
            .map(|p| p.text().collect::<String>())
            .collect::<Vec<_>>();
        assert_eq!(paragraphs, ["NOTE: Docs", "1. Page", "Old New"], "{html}");
    }
    Ok(())
}

#[test]
fn named_anchors_target_headings_and_the_end_of_the_document() -> TestResult {
    let source = r#"[Jump](#widely-used) [End](#last)

<a name="widely-used"></a>
## A *different* heading

<a name="header"></a>
## Reserved

[Back](#header)

<a name="last"></a>"#;
    for variant in [Variant::Gfm, Variant::CommonMark] {
        let result = import(source, variant);
        assert_eq!(result.warnings, []);
        assert!(
            result
                .asciidoc
                .contains("[[widely-used]]\n== A _different_ heading")
        );
        assert!(result.asciidoc.ends_with("anchor:last[]\n"));
        for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
            let html = render_with_mode(&result.asciidoc, mode)?;
            for id in ["widely-used", "md:header", "last"] {
                assert_eq!(html.matches(&format!(r#"id="{id}""#)).count(), 1, "{html}");
                assert!(html.contains(&format!(r##"href="#{id}""##)), "{html}");
            }
            assert!(
                html.contains(r#"<h2 id="widely-used">A <em>different</em> heading</h2>"#),
                "{html}"
            );
            assert!(html.contains(r#"<a id="last"></a>"#), "{html}");
        }
    }
    Ok(())
}

#[test]
fn named_anchors_keep_existing_heading_targets_and_suffixes() -> TestResult {
    let source = r#"[First](#same) [Second](#same-1) [Third](#same-2)

<a name="same"></a>
## Same

<a name="other"></a>
## Same

## Same"#;
    for variant in [Variant::Gfm, Variant::CommonMark] {
        let result = import(source, variant);
        assert!(matches!(result.warnings.as_slice(), [w] if w.message.contains("Raw HTML")));
        assert!(!result.asciidoc.contains(r#"<a name="same">"#));
        assert!(result.asciidoc.contains(r#"<a name="other"></a>"#));
        assert!(!result.asciidoc.contains("[[other]]"));
        for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
            let html = render_with_mode(&result.asciidoc, mode)?;
            for id in ["same", "same-1", "same-2"] {
                assert_eq!(
                    html.matches(&format!(r#"<h2 id="{id}">"#)).count(),
                    1,
                    "{html}"
                );
            }
        }
    }
    Ok(())
}

#[test]
fn ambiguous_named_anchors_stay_literal() -> TestResult {
    for source in [
        "<a name=\"x\"></a>\n## One\n\n<a name=\"x\"></a>\n## Two",
        "<a name=\"x\"></a>\n## One\n\n<a name=\"x\"></a>",
        "<a name=\"x\"></a>\n## One\n\n## X\n\n[Go](#x)",
        "[Go](#x)\n\n## X\n\n<a name=\"x\"></a>",
        "<a name=\"x\"></a>\n\nSome text\n\n## Heading",
        "See <a name=\"x\"></a>\n## Heading",
        "<a name=\"x\" class=\"other\"></a>\n## Heading",
        "<a name=\"x\">label</a>\n## Heading",
        "<a name=\"with space\"></a>\n## Heading",
        "<a name=\"x]\"></a>\n## Heading",
    ] {
        for variant in [Variant::Gfm, Variant::CommonMark] {
            let result = import(source, variant);
            assert!(
                matches!(result.warnings.as_slice(), [w] if w.message.contains("Raw HTML")),
                "{source}"
            );
            assert_eq!(
                result.asciidoc.matches("<a name=").count(),
                source.matches("<a name=").count(),
                "{source}"
            );
            for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
                let html = render_with_mode(&result.asciidoc, mode)?;
                assert_eq!(
                    html.matches(r#"id="x""#).count(),
                    usize::from(source.contains("[Go](#x)")),
                    "{source}"
                );
            }
        }
    }
    Ok(())
}

#[test]
fn named_anchors_in_flattened_footnotes_remain_literal() {
    let source = "Read[^a].\n\n[^a]: <a name=\"note\"></a>\n    ## Heading";
    let result = import(source, Variant::Gfm);
    assert!(
        result
            .warnings
            .iter()
            .any(|w| w.message.contains("Raw HTML"))
    );
    assert!(result.asciidoc.contains(r#"<a name="note"></a> Heading"#));
}

#[test]
fn named_anchors_use_block_ids_when_inline_syntax_cannot_keep_the_name() -> TestResult {
    for name in ["123", "one-_two_-", "one__two__"] {
        let source = format!(
            r#"[Go](#{name})

<a name="{name}"></a>"#
        );
        let result = import(&source, Variant::Gfm);
        assert_eq!(result.warnings, []);
        for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
            let html = render_with_mode(&result.asciidoc, mode)?;
            assert_eq!(
                html.matches(&format!(r#"id="{name}""#)).count(),
                1,
                "{html}"
            );
            assert!(html.contains(&format!(r##"href="#{name}""##)), "{html}");
        }
    }
    Ok(())
}

#[test]
fn named_anchors_in_image_descriptions_do_not_claim_ids() -> TestResult {
    let source = r#"[Go](#section)

![<a name="section"></a>](pic.png)

<a name="section"></a>
## Landing"#;
    let result = import(source, Variant::Gfm);
    assert!(matches!(result.warnings.as_slice(), [w] if w.message.contains("Raw HTML")));
    let html = render_asciidoc(&result.asciidoc)?;
    assert!(html.contains(r#"<h2 id="section">Landing</h2>"#), "{html}");
    Ok(())
}

#[test]
fn aligned_html_headings_keep_level_and_alignment() -> TestResult {
    for (level, align) in [
        (1, "center"),
        (2, "center"),
        (3, "left"),
        (4, "right"),
        (5, "center"),
        (6, "right"),
    ] {
        let source = format!(r#"<h{level} align="{align}">Tools</h{level}>"#);
        for variant in [Variant::Gfm, Variant::CommonMark] {
            let result = import(&source, variant);
            assert_eq!(result.warnings, []);
            if level == 2 {
                assert_eq!(result.asciidoc, "[discrete.text-center]\n== Tools\n");
            }
            for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
                let html = render_with_mode(&result.asciidoc, mode)?;
                let doc = Html::parse_fragment(&html);
                let selector = Selector::parse(&format!("h{level}.discrete.text-{align}"))
                    .map_err(|e| e.to_string())?;
                let headings = doc
                    .select(&selector)
                    .map(|h| h.text().collect::<String>())
                    .collect::<Vec<_>>();
                assert_eq!(headings, ["Tools"], "{html}");
            }
        }
    }
    Ok(())
}

#[test]
fn aligned_html_headings_leave_the_section_hierarchy_intact() -> TestResult {
    let source = r#"[Jump](#tools)

## Parent

### Child

<a name="tools"></a>
<h2 align="center">Opinionated Code Formatter</h2>

#### Grandchild

After."#;
    for variant in [Variant::Gfm, Variant::CommonMark] {
        let result = import(source, variant);
        assert_eq!(result.warnings, []);
        for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
            let html = render_with_mode(&result.asciidoc, mode)?;
            let doc = Html::parse_fragment(&html);
            for selector in [
                r##"a[href="#tools"]"##,
                ".sect1 .sect2 > h2#tools.discrete.text-center",
                ".sect1 .sect2 > .sect3 > h4",
                ".sect3 p",
            ] {
                assert_eq!(doc.select(&Selector::parse(selector)?).count(), 1, "{html}");
            }
        }
    }
    Ok(())
}

#[test]
fn aligned_html_heading_text_stays_literal() -> TestResult {
    let source = r#"<h2 align="right">
  Tools &amp; scripts
  *literal* {name} link:page[Go] ==
</h2>"#;
    for variant in [Variant::Gfm, Variant::CommonMark] {
        let result = import(source, variant);
        assert_eq!(result.warnings, []);
        for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
            let html = render_with_mode(&result.asciidoc, mode)?;
            let doc = Html::parse_fragment(&html);
            let heading = doc
                .select(&Selector::parse("h2.discrete.text-right")?)
                .next()
                .ok_or("missing aligned heading")?;
            assert_eq!(
                heading.text().collect::<String>(),
                "Tools & scripts *literal* {name} link:page[Go] =="
            );
            assert!(heading.child_elements().next().is_none(), "{html}");
        }
    }
    Ok(())
}

#[test]
fn unsupported_aligned_html_headings_stay_literal() {
    for source in [
        "<h1 align=\"center\">\n  <br>\n  <img src=\"logo.svg\" alt=\"Tool\">\n  <br>\n</h1>",
        r#"<h2 align="right"><em>Tools</em></h2>"#,
        r#"<h2 align="center" id="title">Tools</h2>"#,
        r#"<h2 align="justify">Tools</h2>"#,
        r#"<h2 align="center" align="left">Tools</h2>"#,
        r#"<h2 align="center">Tools</h3>"#,
        r#"<h2 align="center">Tools</h2>trailing"#,
        r#"<h2 align="center">   </h2>"#,
        r#"<h2 align="center">include&#58;:file[]</h2>"#,
    ] {
        for variant in [Variant::Gfm, Variant::CommonMark] {
            let result = import(source, variant);
            assert!(
                matches!(result.warnings.as_slice(), [w] if w.message.contains("Raw HTML")),
                "{source}"
            );
            assert_eq!(result.asciidoc, format!("....\n{source}\n....\n"));
        }
    }
}

#[test]
fn aligned_html_headings_preserve_markdown_link_targets() -> TestResult {
    let source = r#"[First](#tools) [Second](#tools-1) [Guide](#guide) [Next](#next)

<h2 align="center">Tools</h2>

## Tools

## Tools

<h3 align="left">Guide</h3>

<h2 align="center">Next</h2>

<a name="next"></a>
## Details"#;
    for variant in [Variant::Gfm, Variant::CommonMark] {
        let result = import(source, variant);
        assert_eq!(result.warnings, []);
        for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
            let html = render_with_mode(&result.asciidoc, mode)?;
            let doc = Html::parse_fragment(&html);
            for selector in [
                ".sect1 > h2#tools",
                ".sect1 > h2#tools-1",
                "h3.discrete.text-left#guide",
                ".sect1 > h2#next",
            ] {
                assert_eq!(doc.select(&Selector::parse(selector)?).count(), 1, "{html}");
            }
        }
    }
    Ok(())
}

#[test]
fn html_script_phrases_keep_spaces_and_links() -> TestResult {
    let source = r#"<sup>
Licensed under <a href="A">Apache License, Version
2.0</a> or <a href="B">MIT license</a> at your option.
</sup>

<sub>
Terms &amp; conditions apply.
</sub>"#;
    for variant in [Variant::Gfm, Variant::CommonMark] {
        let result = import(source, variant);
        assert_eq!(result.warnings, []);
        assert!(result.asciidoc.contains("Apache License, Version 2.0"));
        for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
            let html = render_with_mode(&result.asciidoc, mode)?;
            assert!(html.contains(r#"<sup>Licensed under <a href="A">Apache License, Version 2.0</a> or <a href="B">MIT license</a> at your option.</sup>"#), "{html}");
            assert!(
                html.contains("<sub>Terms &amp; conditions apply.</sub>"),
                "{html}"
            );
        }
    }
    Ok(())
}

#[test]
fn html_image_links_keep_the_entire_multiline_label() -> TestResult {
    let link = r#"<a href="https://example.org/?a=b&c=d">
  <img width="200" src="logo.svg" alt="Logo">
  <br>
  <strong>Alpha, Beta.</strong>
  <br>
  <sub>First line</sub>
  <br>
  <sup>Second line.</sup>
</a>"#;
    for variant in [Variant::Gfm, Variant::CommonMark] {
        for prefix in ["", "Our *sponsor*:<br>\n"] {
            let result = import(&format!("{prefix}{link}\n\nAfter."), variant);
            assert_eq!(result.warnings, []);
            for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
                let html = render_with_mode(&result.asciidoc, mode)?;
                let doc = Html::parse_fragment(&html);
                let a = doc
                    .select(&Selector::parse("a")?)
                    .next()
                    .ok_or("missing sponsor")?;
                assert_eq!(a.attr("href"), Some("https://example.org/?a=b&c=d"));
                assert_eq!(a.select(&Selector::parse("br")?).count(), 3);
                assert_eq!(
                    a.select(&Selector::parse(
                        "img[width='200'][alt=Logo][src='logo.svg']"
                    )?)
                    .count(),
                    1
                );
                assert!(html.contains("<strong>Alpha, Beta.</strong><br>\n<sub>First line</sub><br>\n<sup>Second line.</sup></a>"),"{html}");
                assert!(html.contains("<p>After.</p>"));
            }
        }
    }
    Ok(())
}

#[test]
fn html_logo_table_keeps_short_last_row_and_image_order() -> TestResult {
    for widths in [[4, 4, 2], [4, 4, 4]] {
        let mut source = String::from("<table>\n<tbody>");
        let mut count = 0;
        for width in widths {
            source.push_str("\n<tr>");
            for _ in 0..width {
                count += 1;
                write!(
                    source,
                    r#"<td align="center"><a href="page{count}"><img width="90" valign="middle" src="{count}.svg?q=1&amp;x=2" alt="a|b"></a></td>"#
                )?;
            }
            source.push_str("</tr>");
        }
        source.push_str("\n</tbody>\n</table>");
        for variant in [Variant::Gfm, Variant::CommonMark] {
            let result = import(&source, variant);
            assert_eq!(result.warnings, []);
            for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
                let html = render_with_mode(&result.asciidoc, mode)?;
                let doc = Html::parse_fragment(&html);
                let rows = Selector::parse("tr")?;
                let cells = Selector::parse("td.halign-center.valign-middle")?;
                assert_eq!(
                    doc.select(&rows)
                        .map(|row| row.select(&cells).count())
                        .collect::<Vec<_>>(),
                    widths
                );
                let images = Selector::parse(r#"img[width="90"][alt="a|b"]"#)?;
                let links = Selector::parse("td a")?;
                assert_eq!(doc.select(&links).count(), count);
                for (i, link) in (1..).zip(doc.select(&links)) {
                    assert_eq!(link.attr("href"), Some(format!("page{i}").as_str()));
                    let image = link.select(&images).next().ok_or("missing logo")?;
                    assert_eq!(image.attr("src"), Some(format!("{i}.svg?q=1&x=2").as_str()));
                }
                assert_eq!(
                    doc.select(&Selector::parse("td[colspan='2']")?).count(),
                    if count == 10 { 2 } else { 0 }
                );
            }
        }
    }
    Ok(())
}

#[test]
fn unsupported_phrases_and_tables_warn_without_partial_conversion() -> TestResult {
    let cell = r##"<td align="center"><a href="#x"><img src="pic.svg" valign="middle"></a></td>"##;
    let full = format!("<tr>{}</tr>", cell.repeat(3));
    let short = format!("<tr>{}</tr>", cell.repeat(2));
    for source in [
        r#"<sup>
See <a href="x">this</a> <i>and more</i>
</sup>"#.to_owned(),
        "<sub>\nA ] bracket\n</sub>".to_owned(),
        "<sup>\n<a href=\"x\">Empty</a><a href=\"y\"></a>\n</sup>".to_owned(),
        "<a href=\"page\">\n<img src=\"logo.svg\"><br><sub>ok</sub><br><span>unsupported</span>\n</a>".to_owned(),
        "<div align=\"center\">\n<img src=\"logo.svg\"><p><sup>Text<br>More</sup></p>\n</div>".to_owned(),
        format!("<table><tbody>{full}{short}</tbody></table>"),
        format!("<table><tbody>{full}<tr>{cell}</tr>{full}</tbody></table>"),
        format!("<table><tbody>{full}<tr>{cell}<td>extra</td></tr></tbody></table>"),
        format!("<table><tbody>{full}</tbody></table>").replace("middle","bottom"),
    ] {
        for variant in [Variant::Gfm, Variant::CommonMark] {
            let result = import(&source,variant);
            assert_eq!(result.warnings.len(),1,"{source}");
            assert_eq!(result.asciidoc,format!("....\n{source}\n....\n"));
            for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
                let html = render_with_mode(&result.asciidoc,mode)?;
                assert!(!html.contains("<img ") && !html.contains("<a ") && !html.contains("<table "),"{html}");
            }
        }
    }
    Ok(())
}
