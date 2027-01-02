use acdc_parser::{
    CompatibilityMode::{self, Asciidoctor, Draft},
    Options, SafeMode, Substitution, WarningKind,
    ast::{BlockKind, BlockRef, InlineKind, InlineRef},
};

use super::{super::assert_streamed_parity_with, TestResult, assert_streamed_parity};

#[rstest::rstest]
fn nested_profile_break_maps_to_the_alias_or_revision(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("p", "normal", "q,p", "p,q", "q")] profile: &str,
    #[values("alias", "revremark")] name: &str,
) -> TestResult {
    let reference = format!("{{{name}}}");
    let source = format!(
        ":part: pass:{profile}[café +]\n:alias: prefix {{part}} suffix\n\
         = Book\nJane\n2026: prefix {{part}} suffix\n\nSee {reference} now."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let doc = parsed.document();
    assert_eq!(
        doc.attributes().get(name).and_then(|v| v.text()),
        Some("prefix café + suffix")
    );
    let mut breaks = doc
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter(|node| matches!(node.kind(), InlineKind::LineBreak(_)));
    if profile != "q" {
        let location = breaks.next().ok_or("missing line break")?.location();
        let start = source.rfind(&reference).ok_or("missing reference")?;
        assert_eq!(location.absolute_start(), start);
        assert_eq!(location.absolute_end() + 1, start + reference.len());
    }
    assert!(breaks.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn formatted_revision_link_keeps_the_label_and_use_site(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("alias", "revremark")] name: &str,
) -> TestResult {
    let value = "link:guide.html#{key}[{label}] {target}";
    let reference = format!("{{{name}}}");
    let source = format!(
        ":key: intro\n:target: pass:m,a[link:guide.html#part-{{key}}[Part]]\n\
         :label: pass:q[_Read_]\n:alias: {value}\n:key: next\n\
         = Doc\nJane Doe\nv1, D: {value}\n\n{reference}"
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let links: Vec<_> = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter_map(InlineRef::as_hyperlink)
        .collect();
    let [first, second] = links.as_slice() else {
        return Err(format!("expected two links in {source}").into());
    };
    let key = if name == "alias" { "intro" } else { "next" };
    assert_eq!(first.target().to_string(), format!("guide.html#{key}"));
    assert_eq!(second.target().to_string(), "guide.html#part-intro");
    let label = first.text().inlines().next().ok_or("missing link label")?;
    assert!(matches!(label.kind(), InlineKind::Formatted(_)));
    for location in [first.location(), label.location(), second.location()] {
        assert_eq!(location.absolute_start(), source.len() - reference.len());
        assert_eq!(location.absolute_end(), source.len() - 1);
    }
    Ok(())
}

#[rstest::rstest]
#[case("image", "report@2x.png[Chart]")]
#[case("image", "a+b[Alt]")]
#[case("link", "guide?download=1[Read]")]
#[case("link", "report@2x.png[Chart]")]
#[case("xref", "abc:xyz[Read]")]
fn escaped_macro_with_a_labeled_file_keeps_both_bracket_pairs(
    #[case] name: &str,
    #[case] value: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!(":file: pass:q[{value}]\n\n\\{name}:{{file}}[More]");
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut text = String::new();
    for inline in parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
    {
        let part = if let InlineKind::Plain(part) = inline.kind() {
            part.text()
        } else if let InlineKind::Raw(part) = inline.kind() {
            part.text()
        } else {
            return Err(format!("unexpected inline macro in {source}").into());
        };
        text.push_str(part);
    }
    assert_eq!(text, format!("{name}:{value}[More]"));
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case("{x}__now__")]
#[case("{revremark}__now__")]
#[case("link:{page}{open}Read]__now__")]
#[case("link:{page}[Read{close}__now__")]
#[case("link:{page}{brackets}__now__")]
fn expanded_brackets_belong_to_the_link_when_quotes_run_first(
    #[case] body: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!(
        ":x: link:guide.html[Read]\n:page: guide.html\n:open: [\n:close: ]\n\
         :brackets: [Read]\n= Doc\nJane\n2026: {{x}}\n\n\
         [subs=\"quotes,attributes,macros\"]\n{body}"
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let Some(BlockKind::Paragraph(paragraph)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err(format!("missing paragraph in {body}").into());
    };
    let nodes: Vec<_> = paragraph.content().inlines().collect();
    let [link, emphasis] = nodes.as_slice() else {
        return Err(format!("expected a link followed by emphasis in {body}").into());
    };
    let link = link.as_hyperlink().ok_or("missing link")?;
    assert_eq!(link.target().to_string(), "guide.html");
    assert!(matches!(emphasis.kind(), InlineKind::Formatted(_)));
    let marker = source.rfind("__now__").ok_or("missing emphasis marker")?;
    assert_eq!(link.location().absolute_end() + 1, marker);
    assert_eq!(emphasis.location().absolute_start(), marker);
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn formatted_revision_keeps_the_quote_boundary_after_a_reference(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("label", "revremark")] name: &str,
    #[values("", "quotes,attributes,macros", "attributes,quotes,macros")] order: &str,
) -> TestResult {
    let subs = if order.is_empty() {
        String::new()
    } else {
        format!("[subs=\"{order}\"]\n")
    };
    let source = format!(
        ":label: pass:q[[More]]\n= Doc\nJane\nv1, D: {{label}}\n\n\
         {subs}See \\https://example.org{{{name}}}*next*."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let doc = parsed.document();
    let mut spans = doc
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter(|node| matches!(node.kind(), InlineKind::Formatted(_)));
    if order.starts_with("attributes") || order.is_empty() && mode == Draft {
        let span = spans.next().ok_or("missing bold text after the label")?;
        let start = source.find("*next*").ok_or("missing bold markers")?;
        assert_eq!(span.location().absolute_start(), start);
        assert_eq!(span.location().absolute_end() + 1, start + "*next*".len());
    }
    assert!(spans.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn formatted_address_keeps_its_outer_markers_at_the_macro_stage(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("_", "__")] marker: &str,
    #[values("{user}", "{revremark}", "{revremark}{empty}", "{site}_ok")] body: &str,
) -> TestResult {
    let span = format!("{marker}{body}{marker}");
    let source = format!(
        ":user: pass:q[jane@ex.org]\n:site: pass:q[https://ex.org]\n:empty: pass:q[]\n\
         = Book\nJane\n2026: {{user}}\n\n[subs=\"attributes,macros,quotes\"]\nSee {span}."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut spans = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter_map(|node| {
            let InlineKind::Formatted(span) = node.kind() else {
                return None;
            };
            Some(span)
        });
    let emphasis = spans.next().ok_or("missing outer emphasis")?;
    assert!(spans.next().is_none(), "{source}");
    assert!(
        !emphasis.content().inlines().any(|node| matches!(
            node.kind(),
            InlineKind::Autolink(_) | InlineKind::UrlMacro(_)
        )),
        "{source}"
    );
    let location = emphasis.location();
    assert_eq!(
        source.get(location.absolute_start()..=location.absolute_end()),
        Some(span.as_str())
    );
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn quote_before_an_earlier_macro_keeps_both_source_ranges(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("{gap}", "{revremark}")] gap: &str,
    #[values(
        "link:doc[Hi]",
        "mailto:a@site.org[Hi]",
        "image:pic[Hi]",
        "icon:flag[Hi]",
        "stem:[x]",
        "footnote:[Note]",
        "xref:doc.adoc[Hi]",
        "kbd:[Ctrl]",
        "btn:[Next]",
        "menu:File[Open]"
    )]
    following: &str,
) -> TestResult {
    let source = format!(
        ":experimental:\n:gap: pass:q[]\n= Book\nJane\n2026: {{gap}}\n\n\
         [subs=\"attributes,macros,quotes\"]\n*See*{gap}{following}"
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let doc = parsed.document();
    let mut nodes = doc
        .content_occurrences()
        .flat_map(|field| field.content().inlines());
    let quote = nodes
        .find(|node| matches!(node.kind(), InlineKind::Formatted(_)))
        .ok_or("missing bold text before macro")?;
    let next = nodes.next().ok_or("missing macro after bold text")?;
    assert!(
        !matches!(next.kind(), InlineKind::Plain(_) | InlineKind::Raw(_)),
        "{source}"
    );
    for (node, expected) in [(quote, "*See*"), (next, following)] {
        let span = node.location();
        assert_eq!(
            source.get(span.absolute_start()..=span.absolute_end()),
            Some(expected),
            "{source}"
        );
    }
    assert_eq!(
        doc.footnotes().count(),
        usize::from(following.starts_with("footnote:"))
    );
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn highlight_before_italics_skips_an_empty_reference(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("_next_", "__next__")] italic: &str,
) -> TestResult {
    let source =
        format!(":gap: pass:q[]\n\n[subs=\"attributes,quotes,macros\"]\n#Hi#{{gap}}{italic}");
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut spans = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter(|node| matches!(node.kind(), InlineKind::Formatted(_)));
    for expected in ["#Hi#", italic] {
        let span = spans
            .next()
            .ok_or("missing adjacent formatting")?
            .location();
        assert_eq!(
            source.get(span.absolute_start()..=span.absolute_end()),
            Some(expected)
        );
    }
    assert!(spans.next().is_none());
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn automatic_url_after_a_character_reference_starts_at_the_scheme(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("&amp;", "&copy;", "&#60;")] reference: &str,
    #[values("{v}", "{revremark}{gap}")] prefix: &str,
) -> TestResult {
    let source = format!(
        ":v: pass:q[{reference}]\n:gap: pass:q[]\n= Book\nJane\n2026: {{v}}\n\n\
         [subs=\"attributes,specialchars,replacements,macros\"]\nSee {prefix}https://docs.org."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut links = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter_map(InlineRef::as_hyperlink);
    let link = links
        .next()
        .ok_or("missing URL after character reference")?;
    let span = link.location();
    assert_eq!(
        source.get(span.absolute_start()..=span.absolute_end()),
        Some("https://docs.org"),
        "{source}"
    );
    assert!(links.next().is_none());
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn later_empty_reference_separates_a_label_from_formatting(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("{gap}", "{revremark}", "{gap}{revremark}")] gap: &str,
    #[values("__yes__", "**yes**")] span: &str,
) -> TestResult {
    let source = format!(
        ":doc: pass:q[doc]\n:gap: pass:q[]\n= Notes\nJane\n2026: {{gap}}\n\n\
         [subs=\"quotes,attributes,macros\"]\nSee link:{{doc}}[.red]{gap}{span} now."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut nodes = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines());
    let link = nodes
        .find_map(InlineRef::as_hyperlink)
        .ok_or("missing link before span")?;
    assert_eq!(link.target().to_string(), "doc");
    let formatted = nodes
        .find(|node| matches!(node.kind(), InlineKind::Formatted(_)))
        .ok_or("missing formatted text")?;
    for (location, expected) in [
        (link.location(), "link:{doc}[.red]"),
        (formatted.location(), span),
    ] {
        assert_eq!(
            source.get(location.absolute_start()..=location.absolute_end()),
            Some(expected),
            "{source}"
        );
    }
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case("{name}.{empty}doe@b.co", "jane.doe")]
#[case("{name}.{gap}{part}@b.co", "jane.doe")]
#[case("{tail}+tag@b.co", "jane+tag")]
#[case("{tail}.{gap}doe@b.co", "jane.doe")]
#[case("{alias}@b.co", "jane.doe")]
#[case("{revremark}@b.co", "jane.doe")]
fn email_continues_across_parts_of_a_name(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[case] address: &str,
    #[case] local: &str,
) -> TestResult {
    let source = format!(
        ":name: pass:q[jane]\n:empty:\n:gap: pass:q[]\n:part: pass:q[doe]\n\
         :tail: pass:q[*Guide* jane]\n:alias: {{tail}}.{{gap}}doe\n\
         = Notes\nJane\n2026: {{tail}}.{{gap}}doe\n\nSee {address} now."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut links = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter_map(InlineRef::as_hyperlink);
    let link = links.next().ok_or("missing address across references")?;
    let span = link.location();
    assert_eq!(
        link.target().to_string(),
        format!("mailto:{local}@b.co"),
        "{source}"
    );
    assert_eq!(
        source.get(span.absolute_start()..=span.absolute_end()),
        Some(address),
        "{source}"
    );
    assert!(links.next().is_none());
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case("macros,attributes", "{revremark}.", "")]
#[case("macros,quotes,attributes", "{revremark}-", "")]
#[case("quotes,macros,attributes", "{revremark}+", "")]
#[case("macros,attributes", "{alias}%", "")]
#[case("attributes,macros", "{revremark}.+", "j_ane.+")]
#[case("attributes,quotes,macros", "{revremark}_{empty}", "j_ane_")]
#[case("quotes,attributes,macros", "{alias}_", "j_ane_")]
#[case("attributes,quotes,macros", "_{revremark}", "_j_ane")]
#[case("quotes,attributes,macros", "_{alias}", "_j_ane")]
fn email_name_starts_at_the_macro_boundary(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[case] order: &str,
    #[case] prefix: &str,
    #[case] visible: &str,
) -> TestResult {
    let source = format!(
        ":name: pass:q[j_ane]\n:alias: {{name}}\n:empty:\n= Notes\nJane\n2026: {{name}}\n\n\
         [subs=\"{order}\"]\nSee {prefix}a@b.co now."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut links = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter_map(InlineRef::as_hyperlink);
    let link = links.next().ok_or("missing address after a reference")?;
    let span = link.location();
    let start = if visible.is_empty() { "" } else { prefix };
    assert_eq!(
        link.target().to_string(),
        format!("mailto:{visible}a@b.co"),
        "{source}"
    );
    assert_eq!(
        &source[span.absolute_start()..=span.absolute_end()],
        format!("{start}a@b.co"),
        "{source}"
    );
    assert!(links.next().is_none());
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn quote_after_mail_and_an_empty_reference_keeps_its_source(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("attributes,macros,quotes", "macros,attributes,quotes")] order: &str,
    #[values("{empty}", "{revremark}", "{empty}{revremark}")] gap: &str,
) -> TestResult {
    let source = format!(
        ":empty: pass:q[]\n= Book\nJane\n2026: {{empty}}\n\n\
         [subs=\"{order}\"]\nSee a@ex.org{gap}*Hello*."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut nodes = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines());
    let email = nodes
        .find(|node| matches!(node.kind(), InlineKind::Autolink(_)))
        .ok_or("missing address")?;
    let bold = nodes
        .find(|node| matches!(node.kind(), InlineKind::Formatted(_)))
        .ok_or("missing bold text after address")?;
    for (node, expected) in [(email, "a@ex.org"), (bold, "*Hello*")] {
        let location = node.location();
        let range = location.absolute_start()..=location.absolute_end();
        assert_eq!(source.get(range), Some(expected), "{source}");
    }
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case("{mail}", "")]
#[case("{alias}", ".")]
#[case("{revremark}", "")]
#[case("{team}", ".")]
#[case("{query}", ".")]
#[case("jane.doe@docs.org", "")]
fn incomplete_mailto_leaves_the_following_image(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("mailto:", r"\mailto:")] prefix: &str,
    #[values("", "[subs=\"macros,attributes\"]\n")] order: &str,
    #[case] recipient: &str,
    #[case] separator: &str,
) -> TestResult {
    let source = format!(
        ":mail: pass:q[jane.doe@docs.org]\n:alias: {{mail}}\n:team: pass:q[team@local]\n\
         :query: pass:q[jane@docs.org?subject=info]\n= Book\nJane\n2026: {{mail}}\n\n\
         {order}See {prefix}{recipient}{separator}image:logo[Hi]."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut nodes = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter(|node| !matches!(node.kind(), InlineKind::Plain(_) | InlineKind::Raw(_)));
    let image = nodes.next().ok_or("missing image after mailto")?;
    assert!(matches!(image.kind(), InlineKind::Image(_)), "{source}");
    let span = image.location();
    assert_eq!(
        source.get(span.absolute_start()..=span.absolute_end()),
        Some("image:logo[Hi]"),
        "{source}"
    );
    assert!(nodes.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case("jane@docs.org123")]
#[case("jane+qa@ex.co9")]
#[case("jane.doe@ex.co3rd")]
#[case("pkg@1.2")]
#[case("pkg@1.2.3-beta")]
fn numeric_email_suffixes_stay_plain_after_an_escaped_url(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("part", "revremark")] name: &str,
    #[case] candidate: &str,
) -> TestResult {
    let source = format!(
        ":part: pass:q[a b]\n= Book\nJane\n2026: {{part}}\n\n\
         See \\https://docs.org/{{{name}}}({candidate}) or jane@docs.42.net."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut links = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter_map(InlineRef::as_hyperlink);
    let link = links
        .next()
        .ok_or("missing address with numeric subdomain")?;
    assert_eq!(
        link.target().to_string(),
        "mailto:jane@docs.42.net",
        "{source}"
    );
    let span = link.location();
    assert_eq!(
        source.get(span.absolute_start()..=span.absolute_end()),
        Some("jane@docs.42.net")
    );
    assert!(links.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case("_", "ENV_", "HOME")]
#[case("*", "file.*", "")]
#[case("#", "C#", "")]
#[case("__", "ENV_", "")]
#[case("**", "file.**", "txt")]
#[case("##", "tag#", "")]
#[case("^", "x^", "2")]
#[case("~", "H~", "2")]
#[case("``", "abc`", "")]
fn quote_markers_inside_adjacent_attributes_stay_in_the_span(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("prefix", "revremark")] name: &str,
    #[case] marker: &str,
    #[case] prefix: &str,
    #[case] word: &str,
) -> TestResult {
    let span = format!("{marker}{{{name}}}{{word}}{marker}");
    let entry = format!(":word: {word}");
    let entry = entry.trim_end();
    let source = format!(
        ":prefix: {prefix}\n{entry}\n= Book\nJane\n2026: {{prefix}}\n\n\
         [subs=\"quotes,attributes\"]\nSee {span} now."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut spans = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter(|node| matches!(node.kind(), InlineKind::Formatted(_)));
    let location = spans.next().ok_or("missing outer formatting")?.location();
    assert_eq!(
        source.get(location.absolute_start()..=location.absolute_end()),
        Some(span.as_str()),
        "{source}"
    );
    assert!(spans.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case("q[[.blue]*Guide*]", "span")]
#[case("q[[#key]_Intro_]", "span")]
#[case("m[image:logo.png[Guide]]", "image")]
#[case("m[kbd:[Esc]]", "key")]
fn label_brackets_inside_a_formatted_value_keep_their_owner(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("label", "alias", "revremark")] name: &str,
    #[case] declaration: &str,
    #[case] kind: &str,
) -> TestResult {
    let reference = format!("{{{name}}}");
    let link = format!("link:guide.html[{reference}]");
    let source = format!(
        ":experimental:\n:label: pass:{declaration}\n:alias: {{label}}\n\
         = Book\nJane\n2026: {{label}}\n\nSee {link} now."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    assert_eq!(parsed.warnings(), []);
    let mut links = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter_map(InlineRef::as_hyperlink);
    let item = links.next().ok_or("lost the outer link")?;
    assert!(links.next().is_none(), "{source}");
    let mut text = item.text().inlines();
    let label = text.next().ok_or("missing label")?;
    assert!(text.next().is_none(), "{source}");
    assert!(
        matches!(
            (kind, label.kind()),
            ("span", InlineKind::Formatted(_))
                | ("image", InlineKind::Image(_))
                | ("key", InlineKind::KeyboardShortcut(_))
        ),
        "{source}: {label:?}"
    );
    for (location, expected) in [(item.location(), link), (label.location(), reference)] {
        assert_eq!(
            source.get(location.absolute_start()..=location.absolute_end()),
            Some(expected.as_str()),
            "{source}"
        );
    }
    Ok(())
}

#[rstest::rstest]
#[case("image", "")]
#[case("icon", "")]
#[case("link", "link:page")]
fn empty_prefix_keeps_an_escaped_attribute_target_literal(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("name", "revremark")] name: &str,
    #[values("{gap}", "{gap}{alias}")] prefix: &str,
    #[case] kind: &str,
    #[case] suffix: &str,
) -> TestResult {
    let reference = format!("{{{name}}}");
    let source = format!(
        ":gap: pass:q[]\n:alias: {{gap}}\n:name: pass:q[*here*]\n= Book\nJane\n2026: {{name}}\n\n\
         See \\{kind}:{prefix}{reference}{suffix}[Hi]."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let Some(BlockKind::Paragraph(paragraph)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing paragraph".into());
    };
    let mut text = String::new();
    for node in paragraph.content().inlines() {
        if let InlineKind::Plain(part) = node.kind() {
            text.push_str(part.text());
        } else if let InlineKind::Formatted(span) = node.kind() {
            let location = span.location();
            assert_eq!(
                source.get(location.absolute_start()..=location.absolute_end()),
                Some(reference.as_str()),
                "{source}"
            );
            text.push_str(&reference);
        } else {
            return Err(format!("unexpected inline in {source}: {node:?}").into());
        }
    }
    assert_eq!(text, format!("See {kind}:{reference}{suffix}[Hi]."));
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case("mailto", "*here*", "", "footnote:[Note]")]
#[case("link", "*here*", "", "footnote:n[Note]")]
#[case("xref", "page", "", "footnote:n[Note]")]
#[case("mailto", "jane@ex.org", ".", "footnote:[Note]")]
#[case("mailto", "jane@ex.org", "", "footnote:n[Note]")]
fn escaped_target_keeps_a_following_footnote(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("p", "revremark")] name: &str,
    #[values("", "[subs=\"macros,attributes\"]\n")] order: &str,
    #[case] kind: &str,
    #[case] value: &str,
    #[case] separator: &str,
    #[case] note: &str,
) -> TestResult {
    let source = format!(
        ":p: pass:q[{value}]\n= Book\nJane\n2026: {{p}}\n\n\
         {order}See \\{kind}:{{{name}}}{separator}{note} now."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let doc = parsed.document();
    assert_eq!(doc.footnotes().count(), 1, "{source}");
    let span = doc
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .find(|node| matches!(node.kind(), InlineKind::Footnote(_)))
        .ok_or("missing footnote after escaped target")?
        .location();
    assert_eq!(
        source.get(span.absolute_start()..=span.absolute_end()),
        Some(note),
        "{source}"
    );
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn link_before_an_earlier_macro_keeps_the_macro_source(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("link:", r"\link:")] prefix: &str,
    #[values("{path}", "{revremark}")] value: &str,
    #[values(
        "image:logo[Hi]",
        "kbd:[Esc]",
        "btn:[Go]",
        "menu:File[Open]",
        "stem:[x]",
        "indexterm:[A]"
    )]
    following: &str,
) -> TestResult {
    let source = format!(
        ":experimental:\n:path: pass:q[my file]\n= Book\nJane\n2026: {{path}}\n\n\
         [subs=\"macros,attributes\"]\nSee {prefix}{value}{following}."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut nodes = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter(|node| !matches!(node.kind(), InlineKind::Plain(_) | InlineKind::Raw(_)));
    let node = nodes.next().ok_or("missing macro after link prefix")?;
    assert!(!matches!(node.kind(), InlineKind::Link(_)), "{source}");
    let span = node.location();
    assert_eq!(
        source.get(span.absolute_start()..=span.absolute_end()),
        Some(following),
        "{source}"
    );
    assert!(nodes.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn literal_underscore_keeps_the_xref_label_before_a_span(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("id", "revremark")] name: &str,
    #[values("ENV_", "名_", "end__")] id: &str,
    #[values("*next*", "_next_", "`next`")] span: &str,
) -> TestResult {
    let link = format!("xref:{{{name}}}[Read]");
    let source = format!(
        ":id: pass:q[{id}]\n= Book\nJane\n2026: {{id}}\n\n\
         [[{id}]]\nTarget.\n\n[subs=\"attributes,quotes,macros\"]\nSee {link}{span}."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut nodes = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines());
    let xref = nodes
        .find(|node| matches!(node.kind(), InlineKind::CrossReference(_)))
        .ok_or("missing cross-reference before formatted text")?;
    assert!(matches!(xref.kind(), InlineKind::CrossReference(item) if item.target() == id));
    let formatted = nodes
        .next()
        .ok_or("missing formatted text after the link")?;
    assert!(matches!(formatted.kind(), InlineKind::Formatted(_)));
    for (node, text) in [(xref, link.as_str()), (formatted, span)] {
        let loc = node.location();
        assert_eq!(
            source.get(loc.absolute_start()..=loc.absolute_end()),
            Some(text),
            "{source}"
        );
    }
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn adjacent_macro_stays_out_of_the_email_domain(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("{mail}", "{alias}", "{revremark}", "jane@ex.org")] address: &str,
    #[values("", "{gap}")] gap: &str,
    #[values(
        "xref:book.adoc[Guide]",
        "footnote:[Note]",
        "footnote:n[Note]",
        "anchor:key[Label]"
    )]
    following: &str,
) -> TestResult {
    let source = format!(
        ":mail: pass:q[jane@ex.org]\n:alias: {{mail}}\n:gap: pass:q[]\n\
         = Book\nJane\n2026: {{mail}}\n\nSee {address}{gap}{following}."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let doc = parsed.document();
    let mut nodes = doc
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter(|node| !matches!(node.kind(), InlineKind::Plain(_) | InlineKind::Raw(_)));
    let item = nodes.next().ok_or("missing macro after the address")?;
    let kind = following.split_once(':').ok_or("missing macro name")?.0;
    let kept = match (kind, item.kind()) {
        ("xref", InlineKind::CrossReference(xref)) => xref.target() == "book.adoc",
        ("footnote", InlineKind::Footnote(_)) => doc.footnotes().count() == 1,
        ("anchor", InlineKind::Anchor(_)) => doc.references().contains("key"),
        _ => false,
    };
    assert!(kept, "{source}");
    let loc = item.location();
    assert_eq!(
        source.get(loc.absolute_start()..=loc.absolute_end()),
        Some(following),
        "{source}"
    );
    assert!(nodes.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn adjacent_expanded_url_keeps_the_following_macro(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values(
        "https://a.org[Hi]",
        "link:https://a.org[Hi]",
        "link:{addr}[Hi]",
        "<https://a.org>"
    )]
    first: &str,
    #[values("{addr}", "{alias}", "{revremark}")] second: &str,
    #[values("[[key,Label]]", "footnote:[Note]")] following: &str,
) -> TestResult {
    let source = format!(
        ":addr: pass:q[https://docs.org]\n:alias: {{addr}}\n= Book\nJane\n2026: {{addr}}\n\n\
         See {first}{second}{following}."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let doc = parsed.document();
    let mut nodes = doc
        .content_occurrences()
        .flat_map(|field| field.content().inlines());
    let item = nodes
        .find(|node| matches!(node.kind(), InlineKind::Anchor(_) | InlineKind::Footnote(_)))
        .ok_or("missing macro after adjacent URLs")?;
    if following.starts_with('[') {
        assert!(doc.references().contains("key"));
    } else {
        assert_eq!(doc.footnotes().count(), 1);
    }
    let loc = item.location();
    assert_eq!(
        source.get(loc.absolute_start()..=loc.absolute_end()),
        Some(following),
        "{source}"
    );
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case("##tomorrow##", "revremark")]
#[case("#", "user")]
#[case("?query", "user")]
fn invalid_host_in_a_late_named_url_keeps_the_following_link(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("macros,quotes,attributes", "macros,attributes,quotes")] order: &str,
    #[case] user: &str,
    #[case] name: &str,
) -> TestResult {
    let source = format!(
        ":user: pass:q[{user}]\n= Book\nJane\n2026: {{user}}\n\n\
         [subs=\"{order}\"]\nSee \\link:https://{{{name}}}@ex.org[Help] and link:doc[Next]."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut links = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter_map(InlineRef::as_hyperlink);
    let next = links.next().ok_or("missing link after the invalid host")?;
    assert_eq!(next.target().to_string(), "doc", "{source}");
    let loc = next.location();
    assert_eq!(
        source.get(loc.absolute_start()..=loc.absolute_end()),
        Some("link:doc[Next]"),
        "{source}"
    );
    assert!(links.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case("https://{revremark}", "https://docs.org", "Read")]
#[case("http://{alias}/guide", "http://docs.org/guide", "Read")]
#[case("ftp://{host}", "ftp://docs.org", "*Read*")]
#[case("irc://{revremark}/a", "irc://docs.org/a", "Go")]
#[case("https://a.org/{host}", "https://a.org/docs.org", "Read")]
#[case("https://{revremark}.test", "https://docs.org.test", "")]
fn uri_pass_precedes_named_link_escapes_with_late_values(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("macros,quotes,attributes", "macros,attributes,quotes")] order: &str,
    #[case] raw: &str,
    #[case] target: &str,
    #[case] label: &str,
) -> TestResult {
    let literal = format!("link:{raw}[{label}]");
    let source = format!(
        ":host: pass:q[docs.org]\n:alias: {{host}}\n= Doc\nJane\n2026: {{host}}\n\n\
         [subs=\"{order}\"]\nSee \\{literal} here."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut links = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter_map(InlineRef::as_hyperlink);
    let link = links.next().ok_or("missing link after the backslash")?;
    assert_eq!(link.target().to_string(), target, "{source}");
    let loc = link.location();
    assert_eq!(
        source.get(loc.absolute_start()..=loc.absolute_end()),
        Some(literal.as_str()),
        "{source}"
    );
    assert!(links.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn escaped_plain_path_keeps_one_text_node_before_a_role(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = ":p: pass:q[name]\n\n[subs=\"attributes,macros,quotes\"]\n\
                  See \\https://ex.org/{p}[.red]**Bold**.";
    let parsed = assert_streamed_parity(source, mode)?;
    let mut nodes = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines());
    let path = nodes.find(|node| matches!(node.kind(), InlineKind::Plain(text) if text.text() == "https://ex.org/name"))
        .ok_or("missing complete URL text")?;
    let loc = path.location();
    assert_eq!(
        source.get(loc.absolute_start()..=loc.absolute_end()),
        Some(r"\https://ex.org/{p}"),
    );
    let span = nodes.next().ok_or("missing span after the URL")?;
    assert!(matches!(span.kind(), InlineKind::Formatted(text) if text.roles().contains("red")));
    Ok(())
}

#[rstest::rstest]
#[case("attributes,macros,quotes", false)]
#[case("attributes,quotes,macros", true)]
#[case("macros,attributes,quotes", false)]
fn escaped_host_before_span_attributes_observes_quote_order(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("{code}", "{revremark}/a")] host: &str,
    #[case] order: &str,
    #[case] keep_escape: bool,
) -> TestResult {
    let source = format!(
        ":code: pass:q[*here*]\n= Book\nJane\n2026: {{code}}\n\n\
         [subs=\"{order}\"]\nSee \\https://{host}[.blue]__new__."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut leading = String::new();
    let mut spans = Vec::new();
    for node in parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
    {
        assert!(node.as_hyperlink().is_none(), "{source}");
        if matches!(node.kind(), InlineKind::Formatted(_)) {
            spans.push(node.location());
        } else if spans.is_empty() {
            if let InlineKind::Plain(text) = node.kind() {
                leading.push_str(text.text());
            } else if let InlineKind::Raw(text) = node.kind() {
                leading.push_str(text.text());
            }
        }
    }
    assert_eq!(leading.contains('\\'), keep_escape, "{source}");
    let [_, next] = spans.as_slice() else {
        return Err(format!("expected bold and italic spans in {source}").into());
    };
    assert_eq!(
        source.get(next.absolute_start()..=next.absolute_end()),
        Some("__new__"),
        "{source}"
    );
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case("https://{revremark}", "https://docs.org", "__now__")]
#[case("https://{site}/p", "https://docs.org/p", "__1____2__")]
#[case("https://docs.org", "https://docs.org", "__{more}__")]
fn automatic_url_ends_before_adjacent_italics(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[case] raw: &str,
    #[case] target: &str,
    #[case] italic: &str,
) -> TestResult {
    let source = format!(
        ":site: pass:q[docs.org]\n:more: next\n= Doc\nJane\n2026: {{site}}\n\n\
         See {raw}{italic}[.blue]_item_."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut nodes = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines());
    let link = nodes
        .find_map(InlineRef::as_hyperlink)
        .ok_or("missing URL")?;
    assert_eq!(link.target().to_string(), target, "{source}");
    let loc = link.location();
    assert_eq!(
        source.get(loc.absolute_start()..=loc.absolute_end()),
        Some(raw),
        "{source}"
    );
    assert!(matches!(
        nodes.next().map(InlineRef::kind),
        Some(InlineKind::Formatted(_))
    ));
    assert!(nodes.any(
        |node| matches!(node.kind(), InlineKind::Formatted(span) if span.roles().contains("blue"))
    ));
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case("link:https://{site}", "__now__", "_item_")]
#[case(r"\link:https://{revremark}", "__now__", "_item_")]
#[case("link:{site}", "__1____2__", "#item#")]
#[case("image:https://{site}/p", "__a b__", "_item_")]
#[case("link:https://{site}", "__{more}__", "_item_")]
#[case(r"\link:{code}", "__now__", "#item#")]
fn role_after_an_italic_target_stays_on_the_next_span(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("attributes,quotes,macros", "quotes,attributes,macros")] order: &str,
    #[case] target: &str,
    #[case] italic: &str,
    #[case] second: &str,
) -> TestResult {
    let source = format!(
        ":site: pass:q[docs.org]\n:code: pass:q[*here*]\n:more: next\n= Doc\nJane\n2026: {{site}}\n\n\
         [subs=\"{order}\"]\nSee {target}{italic}[.blue]{second}."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut marked = None;
    for node in parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
    {
        assert!(
            node.as_hyperlink().is_none() && !matches!(node.kind(), InlineKind::Image(_)),
            "{source}"
        );
        if let InlineKind::Formatted(span) = node.kind()
            && span.roles().contains("blue")
        {
            assert!(marked.replace(span.location()).is_none(), "{source}");
        }
    }
    let loc = marked.ok_or("missing attributed span")?;
    assert_eq!(
        source.get(loc.absolute_start()..=loc.absolute_end()),
        Some(second),
        "{source}"
    );
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case(r"\https://{empty}", "**here**", "")]
#[case(r"\http://{gap}", "__now__", "[Open")]
#[case(r"\ftp://{revremark}", "~2~", "")]
#[case(r"\https://{empty}", "##go##", "")]
#[case(r"\https://{empty}", "**here**", "[Go]")]
#[case(r"\https://{gap}", "^2^", "[Go]")]
#[case(r"\https://{alias}", "``code``", "[Go]")]
fn empty_host_before_a_span_retains_the_original_marker_positions(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values(
        "",
        "attributes,macros,quotes",
        "quotes,attributes,macros",
        "macros,attributes,quotes"
    )]
    order: &str,
    #[case] scheme: &str,
    #[case] span: &str,
    #[case] suffix: &str,
) -> TestResult {
    let subs = if order.is_empty() {
        String::new()
    } else {
        format!("[subs=\"{order}\"]\n")
    };
    let source = format!(
        ":empty:\n:gap: pass:q[]\n:alias: {{gap}}\n= Doc\nJane\n2026: {{gap}}\n\n\
         {subs}See {scheme}{span}{suffix} now."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut formatted = None;
    for node in parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
    {
        assert!(node.as_hyperlink().is_none(), "{source}");
        if matches!(node.kind(), InlineKind::Formatted(_)) {
            assert!(formatted.replace(node.location()).is_none(), "{source}");
        }
    }
    let loc = formatted.ok_or("missing span after the scheme")?;
    assert_eq!(
        source.get(loc.absolute_start()..=loc.absolute_end()),
        Some(span),
        "{source}"
    );
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case("link:https://{host}/", "image:logo[Hi]")]
#[case(r"\link:https://{host}/", "image:file.svg[Logo]")]
#[case("link:http://{alias}/", "icon:flag[Tip]")]
#[case("link:https://{host}/", "indexterm:[Term]")]
#[case("link:https://{host}/", "kbd:[Ctrl]")]
#[case("link:https://{alias}/", "btn:[Click]")]
#[case("link:https://{revremark}/a{gap}", "image:logo[Hi]")]
#[case("link:https://{revremark}/", "image:https://ex.org/pix.svg[File]")]
#[case("link:https://{host}/a-", "menu:File[Open]")]
fn url_before_an_earlier_macro_keeps_the_macro_source(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("", "attributes,macros", "macros,attributes")] order: &str,
    #[case] before: &str,
    #[case] following: &str,
) -> TestResult {
    let subs = if order.is_empty() {
        String::new()
    } else {
        format!("[subs=\"{order}\"]\n")
    };
    let source = format!(
        ":experimental:\n:host: pass:q[docs.org]\n:alias: {{host}}\n:gap: pass:q[]\n\
         = Book\nJane\n2026: {{host}}\n\n{subs}See {before}{following}."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut nodes = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter(|node| !matches!(node.kind(), InlineKind::Plain(_) | InlineKind::Raw(_)));
    let item = nodes.next().ok_or("missing macro after the URL")?;
    assert!(item.as_hyperlink().is_none(), "{source}");
    let loc = item.location();
    assert_eq!(
        source.get(loc.absolute_start()..=loc.absolute_end()),
        Some(following),
        "{source}"
    );
    assert!(nodes.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case("{user}@", "docs.org_test@example.org", "docs.org_test@example.org")]
#[case("jane@{gap}", "docs.org_test@example.org", "docs.org_test@example.org")]
#[case("{revremark}@", "docs.org_test+tag@ex.org", "docs.org_test+tag@ex.org")]
#[case("jane.doe@", "first.second.org_@a.io", "first.second.org_@a.io")]
#[case("{user}@", "{host}_test@example.org", "docs.org_test@example.org")]
#[case("{user}@", "docs.org_{name}@example.org", "docs.org_test@example.org")]
#[case("{user}@", "docs.org_test@{host}", "docs.org_test@docs.org")]
#[case(
    "{user}@",
    "docs.org_test.abcdef@{host}",
    "docs.org_test.abcdef@docs.org"
)]
#[case("{user}@", "docs.org_x-y.z@ex.org", "docs.org_x-y.z@ex.org")]
#[case("{user}@", "docs.museum@ex.org", "docs.museum@ex.org")]
fn second_recipient_keeps_the_name_after_a_rejected_domain(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("", "attributes,quotes,macros", "attributes,macros")] order: &str,
    #[case] prefix: &str,
    #[case] address: &str,
    #[case] expected: &str,
) -> TestResult {
    let subs = if order.is_empty() {
        String::new()
    } else {
        format!("[subs=\"{order}\"]\n")
    };
    let source = format!(
        ":user: pass:q[Q]\n:gap: pass:q[]\n:host: pass:q[docs.org]\n:name: pass:q[test]\n\
         = Book\nJane\n2026: {{user}}\n\n{subs}See {prefix}{address}."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut links = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter_map(InlineRef::as_hyperlink);
    let link = links.next().ok_or("missing recipient")?;
    assert_eq!(
        link.target().to_string(),
        format!("mailto:{expected}"),
        "{source}"
    );
    let span = link.location();
    assert_eq!(
        source.get(span.absolute_start()..=span.absolute_end()),
        Some(address),
        "{source}"
    );
    assert!(links.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case("link:https://{host}/~", "name@ex.org", "")]
#[case(r"\link:https://{host}/#", "section@ex.org", "")]
#[case("link:http://{revremark}/~", "name@ex.org", "[Open")]
#[case("link:https://{host}#", "u.v@ex.org", "?test")]
#[case("link:ftp://{host}/~", "name@ex.org", "/doc")]
fn email_in_an_unfinished_named_url_keeps_its_own_range(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("", "attributes,macros", "macros,attributes")] order: &str,
    #[case] prefix: &str,
    #[case] address: &str,
    #[case] suffix: &str,
) -> TestResult {
    let subs = if order.is_empty() {
        String::new()
    } else {
        format!("[subs=\"{order}\"]\n")
    };
    let source = format!(
        ":host: pass:q[docs.org]\n= Book\nJane\n2026: {{host}}\n\n\
         {subs}See {prefix}{address}{suffix} now."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut links = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter_map(InlineRef::as_hyperlink);
    let link = links.next().ok_or("missing address in unfinished link")?;
    let span = link.location();
    assert_eq!(
        link.target().to_string(),
        format!("mailto:{address}"),
        "{source}"
    );
    assert_eq!(
        source.get(span.absolute_start()..=span.absolute_end()),
        Some(address),
        "{source}"
    );
    assert!(links.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case("", "sam@example.org", "...", "jane@example.org")]
#[case("", "sam@example.org", "....", "jane@example.org")]
#[case("", "sam@example.org", "...", "jane@work")]
#[case("", "{revremark}@example.org", "...", "jane.smith@example.org")]
#[case("", "sam@example.org", "{dots}", "jane@example.org")]
#[case(
    "attributes,replacements,macros",
    "sam@example.org",
    "{dots}",
    "jane@example.org"
)]
#[case("replacements,macros", "sam@example.org", "...", "jane@example.org")]
fn ellipsis_between_addresses_ends_the_first_domain(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[case] order: &str,
    #[case] first: &str,
    #[case] dots: &str,
    #[case] last: &str,
) -> TestResult {
    let subs = if order.is_empty() {
        String::new()
    } else {
        format!("[subs=\"{order}\"]\n")
    };
    let source = format!(
        ":dots: ...\n:user: pass:q[sam]\n= Book\nJane\n2026: {{user}}\n\n\
         {subs}See {first}{dots}{last}."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut links = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter_map(InlineRef::as_hyperlink);
    let link = links.next().ok_or("missing first address")?;
    let span = link.location();
    assert_eq!(
        link.target().to_string(),
        "mailto:sam@example.org",
        "{source}"
    );
    assert_eq!(
        source.get(span.absolute_start()..=span.absolute_end()),
        Some(first),
        "{source}"
    );
    if last != "jane@work" {
        let next = links.next().ok_or("missing second address")?;
        let span = next.location();
        assert_eq!(
            next.target().to_string(),
            format!("mailto:{last}"),
            "{source}"
        );
        assert_eq!(
            source.get(span.absolute_start()..=span.absolute_end()),
            Some(last),
            "{source}"
        );
    }
    assert!(links.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case("link:https://{revremark}#", "__name@ex.org", true)]
#[case("link:https://{host}/~", "___user@ex.org", true)]
#[case("link:ftp://{host}/", "__name@ex.org", false)]
#[case("link:https://{plain}/", "__user@ex.org", false)]
#[case("link:http://{host}#", "_name@ex.org", true)]
fn leading_underscores_in_a_url_keep_the_complete_recipient(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("", "attributes,macros")] order: &str,
    #[case] prefix: &str,
    #[case] address: &str,
    #[case] linked: bool,
) -> TestResult {
    let subs = if order.is_empty() {
        String::new()
    } else {
        format!("[subs=\"{order}\"]\n")
    };
    let source = format!(
        ":host: pass:q[docs.org]\n:plain: docs.org\n= Book\nJane\n2026: {{host}}\n\n\
         {subs}See {prefix}{address} now."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut links = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter_map(InlineRef::as_hyperlink);
    if linked {
        let link = links.next().ok_or("missing email after URL punctuation")?;
        assert_eq!(
            link.target().to_string(),
            format!("mailto:{address}"),
            "{source}"
        );
        let span = link.location();
        assert_eq!(
            source.get(span.absolute_start()..=span.absolute_end()),
            Some(address)
        );
    }
    assert!(links.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case("system:", "system:")]
#[case("stem:", "stem:")]
#[case("asciimath:", "asciimath:")]
#[case("latexmath:", "latexmath:")]
#[case("kbd:", "kbd:")]
#[case("btn:", "btn:")]
#[case("kbd:", "{revremark}")]
#[case("doc:", "doc:")]
fn empty_xref_label_belongs_to_the_complete_target(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[case] id: &str,
    #[case] target: &str,
) -> TestResult {
    let source_macro = format!("xref:{target}[]");
    let source = format!(
        ":experimental:\n:target: {id}\n= Book\nJane\n2026: {{target}}\n\n\
         [[{id},Help]]\n== Help\n\nSee {source_macro}."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let xref = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .find(|node| matches!(node.kind(), InlineKind::CrossReference(_)))
        .ok_or("missing cross-reference to an ID ending in a colon")?;
    assert!(matches!(xref.kind(), InlineKind::CrossReference(item) if item.target() == id));
    let span = xref.location();
    assert_eq!(
        source.get(span.absolute_start()..=span.absolute_end()),
        Some(source_macro.as_str())
    );
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn incomplete_macro_names_in_a_url_leave_the_image_intact(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("host", "revremark")] name: &str,
    #[values(
        "system:linux",
        "kbd:path",
        "btn:foo",
        "indexterm:bar",
        "indexterm2:term",
        "stem:x/latexmath:y/asciimath:z",
        "api:linux",
        "pass:normal"
    )]
    path: &str,
) -> TestResult {
    let source = format!(
        ":experimental:\n:host: pass:q[docs.org]\n= Book\nJane\n2026: {{host}}\n\n\
         See link:https://{{{name}}}/{path}/image:logo[Hi]."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut found = false;
    for node in parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
    {
        assert!(node.as_hyperlink().is_none(), "{source}");
        if let InlineKind::Image(image) = node.kind() {
            assert!(!found, "{source}");
            found = true;
            assert_eq!(image.source().to_string(), "logo");
            let span = node.location();
            assert_eq!(
                source.get(span.absolute_start()..=span.absolute_end()),
                Some("image:logo[Hi]")
            );
        }
    }
    assert!(found, "{source}");
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case("empty", "__now__", "**here**[Go]", true)]
#[case("host", "**here**", "/guide[Go]", true)]
#[case("revremark", "^2^", "/guide[Go]", true)]
#[case("host", "**here**", "?[Go]", true)]
#[case("host", "__now__", "[Go]", true)]
#[case("host", "**here**", "/guide[Go", false)]
#[case("host", "**here**", " /guide[Go]", false)]
#[case("host", "**two words**", "[Go]", false)]
#[case("empty", "__now__", "^2^[Go]", true)]
#[case("empty", "__now__", "/ü[Go]", true)]
#[case("host", "__now__", "/guide[.red]__label__", false)]
fn escaped_empty_host_label_keeps_the_first_span(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[case] name: &str,
    #[case] span: &str,
    #[case] tail: &str,
    #[case] labeled: bool,
) -> TestResult {
    let source = format!(
        ":empty:\n:host: pass:q[]\n= Notes\nJane\n2026: {{host}}\n\n\
         See \\https://{{{name}}}{span}{tail}."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut nodes = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines());
    let scheme = nodes
        .find_map(|node| {
            let InlineKind::Plain(text) = node.kind() else {
                return None;
            };
            text.text().ends_with("https://").then_some(text.text())
        })
        .ok_or("lost the URL scheme")?;
    assert_eq!(scheme.ends_with(r"\https://"), !labeled, "{source}");
    let first = nodes
        .find(|node| matches!(node.kind(), InlineKind::Formatted(_)))
        .ok_or("lost the formatted text in the URL")?;
    let loc = first.location();
    assert_eq!(
        source.get(loc.absolute_start()..=loc.absolute_end()),
        Some(span),
        "{source}"
    );
    assert!(nodes.all(|node| node.as_hyperlink().is_none()), "{source}");
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case("", "{revremark}")]
#[case(" {gap}", "{revremark}")]
#[case("", "{empty}")]
#[case("", "{gap}")]
fn late_empty_host_keeps_the_following_link(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("macros,attributes", "attributes,macros")] order: &str,
    #[values("/", "/[Read]")] tail: &str,
    #[case] remark: &str,
    #[case] host: &str,
) -> TestResult {
    let source = format!(
        ":gap: pass:q[]\n:empty:\n= Book\nJane Doe\nv1, 2026:{remark}\n\n\
         [subs=\"{order}\"]\nSee https://{host}{tail} and link:doc[Next]."
    );
    assert_only_following_link(&source, mode)
}

fn assert_only_following_link(source: &str, mode: CompatibilityMode) -> TestResult {
    let parsed = assert_streamed_parity(source, mode)?;
    let mut links = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter_map(InlineRef::as_hyperlink);
    let next = links.next().ok_or("lost the following link")?;
    assert_eq!(next.target().to_string(), "doc", "{source}");
    let span = next.location();
    assert_eq!(
        source.get(span.absolute_start()..=span.absolute_end()),
        Some("link:doc[Next]"),
        "{source}"
    );
    assert!(links.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn unclosed_angle_url_leaves_the_nested_link_in_place(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("https", "ftp")] scheme: &str,
    #[values("{plain}", "{host}", "{revremark}")] host: &str,
) -> TestResult {
    let source = format!(
        ":plain: docs.org\n:host: pass:q[docs.org]\n= Book\nJane\n2026: {{host}}\n\n\
         See <{scheme}://{host}[Open and link:doc[Next]."
    );
    assert_only_following_link(&source, mode)
}

#[rstest::rstest]
#[case("{gap}?a", "irc://?a")]
#[case("{empty}?a", "irc://?a")]
#[case("{revremark}?a", "irc://?a")]
#[case("{host}#room", "irc://chat.example.org#room")]
fn expanded_irc_link_keeps_its_label_and_location(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[case] path: &str,
    #[case] target: &str,
) -> TestResult {
    let literal = format!("irc://{path}[Read]");
    let source = format!(
        ":gap: pass:q[]\n:empty:\n:host: chat.example.org\n= Book\nJane\n2026: {{gap}}\n\n\
         See {literal} and link:doc[Next]."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut links = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter_map(InlineRef::as_hyperlink);
    for (expected, text) in [(target, literal.as_str()), ("doc", "link:doc[Next]")] {
        let link = links.next().ok_or("lost a link")?;
        assert_eq!(link.target().to_string(), expected, "{source}");
        let span = link.location();
        assert_eq!(
            source.get(span.absolute_start()..=span.absolute_end()),
            Some(text),
            "{source}"
        );
    }
    assert!(links.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case(r"\https://{gap}?[Read link:doc[Next]]")]
#[case(r"\irc://{revremark}?[Read link:doc[Next]]")]
#[case(r"\https://{gap}?[Open and link:doc[Next]")]
#[case(r"\\https://{gap}?[Open and link:doc[Next]")]
#[case(r"\ftp://{gap},[Read link:doc[Next]]")]
#[case(r"\https://{empty}![Read link:doc[Next]]")]
#[case(r"\https://{gap}:[Read link:doc[Next]]")]
#[case(r"\https://{host}?[Read link:doc[Next]]")]
fn escaped_url_with_an_empty_host_leaves_later_links_in_the_label(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[case] body: &str,
) -> TestResult {
    let source = format!(
        ":gap: pass:q[]\n:empty:\n:host: pass:q[docs.org]\n= Book\nJane\n2026: {{gap}}\n\n\
         See {body} now."
    );
    assert_only_following_link(&source, mode)
}

#[rstest::rstest]
#[case(")?")]
#[case(")/faq")]
#[case(")?q=1")]
#[case("/(faq)?")]
fn escaped_url_punctuation_keeps_the_nested_uri_literal(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[case] tail: &str,
) -> TestResult {
    let source = format!(
        ":host: docs.org\n= Book\nJane\n2026: {{host}}\n\n\
         See \\https://{{revremark}}{tail}[Open https://example.org[Help]] and link:doc[Next]."
    );
    assert_only_following_link(&source, mode)
}

#[rstest::rstest]
#[case(r"\https://docs.org)?{path}[Open link:doc[Next]]")]
#[case(r"\https://docs.org)){path}[Open link:doc[Next]]")]
#[case(r"\https://docs.org?{path}[Open link:doc[Next]]")]
fn escaped_url_punctuation_can_precede_the_first_reference(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[case] body: &str,
) -> TestResult {
    let source = format!(":path: pass:q[user]\n\nSee {body} now.");
    assert_only_following_link(&source, mode)
}

#[rstest::rstest]
#[case("https://{gap}", "__now__")]
#[case("http://{alias}", "**here**")]
#[case("ftp://{revremark}", "~2~")]
#[case("https://{gap}docs.org", "##now##")]
#[case("https://docs.{gap}org", "__now__")]
#[case("https://docs.org/{gap}", "__now__")]
#[case("https://{site}/", "_here_")]
#[case("https://{site}/", "*here*")]
#[case("https://{site}/", "#here#")]
#[case("https://{site}/~name", "__now__")]
#[case("https://{user}", "__now__")]
fn unfinished_link_preserves_the_next_complete_span(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("", "attributes,macros,quotes", "quotes,attributes,macros")] order: &str,
    #[case] target: &str,
    #[case] span: &str,
) -> TestResult {
    let subs = if order.is_empty() {
        String::new()
    } else {
        format!("[subs=\"{order}\"]\n")
    };
    let source = format!(
        ":gap: pass:q[]\n:alias: {{gap}}\n:site: pass:q[docs.org]\n:user: pass:q[@]\n\
         = Doc\nJane\n2026: {{gap}}\n\n\
         {subs}See link:{target}{span} and link:doc[Next]."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut nodes = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter(|node| {
            matches!(node.kind(), InlineKind::Formatted(_)) || node.as_hyperlink().is_some()
        });
    let formatted = nodes
        .next()
        .ok_or("missing formatting after the reference")?;
    assert!(
        matches!(formatted.kind(), InlineKind::Formatted(_)),
        "{source}"
    );
    let loc = formatted.location();
    assert_eq!(
        source.get(loc.absolute_start()..=loc.absolute_end()),
        Some(span),
        "{source}"
    );
    let next = nodes
        .next()
        .and_then(InlineRef::as_hyperlink)
        .ok_or("missing next link")?;
    assert_eq!(next.target().to_string(), "doc");
    assert!(nodes.next().is_none());
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case("link:https://{host}", "__now__", "")]
#[case("link:http://{alias}", "##done##", "[Open")]
#[case(r"\link:https://{host}", "__now__", "")]
#[case("link:ftp://{revremark}/a", "~2~", "")]
#[case("link:https://{host}/a", "__x__", "@ex.org")]
#[case("link:https://{host}/a", "__x__", "@ex.org[Open")]
#[case("link:https://d.org/{host}", "**here**", "")]
#[case("link:irc://{host}", "__to day__", "")]
fn incomplete_url_keeps_the_span_after_an_attribute(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("", "quotes,attributes,macros", "attributes,macros,quotes")] order: &str,
    #[case] target: &str,
    #[case] span: &str,
    #[case] suffix: &str,
) -> TestResult {
    let subs = if order.is_empty() {
        String::new()
    } else {
        format!("[subs=\"{order}\"]\n")
    };
    let source = format!(
        ":host: pass:q[docs.org]\n:alias: {{host}}\n= Doc\nJane\n2026: {{host}}\n\n\
         {subs}See {target}{span}{suffix}."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let nodes = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines());
    let mut span_location = None;
    for node in nodes {
        assert!(node.as_hyperlink().is_none(), "{source}");
        if matches!(node.kind(), InlineKind::Formatted(_)) {
            assert!(span_location.replace(node.location()).is_none());
        }
    }
    let loc = span_location.ok_or("missing formatting after an unfinished link")?;
    assert_eq!(
        source.get(loc.absolute_start()..=loc.absolute_end()),
        Some(span),
        "{source}"
    );
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn expanded_url_before_a_span_ends_at_its_reference(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("{addr}", "{alias}", "{revremark}")] reference: &str,
    #[values("__today__", "__to day__", "##today##", "~2~")] span: &str,
) -> TestResult {
    let source = format!(
        ":addr: pass:q[https://docs.org]\n:alias: {{addr}}\n= Book\nJane\n2026: {{addr}}\n\n\
         See {reference}{span}."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut nodes = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines());
    let link = nodes
        .find_map(InlineRef::as_hyperlink)
        .ok_or("missing URL before a span")?;
    assert_eq!(link.target().to_string(), "https://docs.org", "{source}");
    let formatted = nodes.next().ok_or("missing span after the URL")?;
    assert!(matches!(formatted.kind(), InlineKind::Formatted(_)));
    for (loc, text) in [(link.location(), reference), (formatted.location(), span)] {
        assert_eq!(
            source.get(loc.absolute_start()..=loc.absolute_end()),
            Some(text),
            "{source}"
        );
    }
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn anchor_after_a_formatted_url_keeps_its_label_and_location(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("{addr}", "{alias}", "{revremark}")] reference: &str,
    #[values("", "/page")] suffix: &str,
) -> TestResult {
    let anchor = "[[key,See [more] here]]";
    let source = format!(
        ":addr: pass:q[https://docs.org]\n:alias: {{addr}}\n= Book\nJane\n2026: {{addr}}\n\n\
         See {reference}{suffix}{anchor} and <<key>>."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let doc = parsed.document();
    assert!(doc.references().contains("key"), "{source}");
    let mut nodes = doc
        .content_occurrences()
        .flat_map(|field| field.content().inlines());
    let item = nodes
        .find(|node| matches!(node.kind(), InlineKind::Anchor(_)))
        .ok_or("missing anchor after a formatted URL")?;
    let loc = item.location();
    assert_eq!(
        source.get(loc.absolute_start()..=loc.absolute_end()),
        Some(anchor),
        "{source}"
    );
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case("{email}", "__now__")]
#[case("{revremark}", "__now__")]
#[case("jane@{host}", "{italics}")]
#[case("{name}@example.org", "__next__@other.org")]
fn expanded_email_stops_before_italics(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[case] address: &str,
    #[case] suffix: &str,
) -> TestResult {
    let source = format!(
        ":email: jane@example.org\n:name: pass:q[jane]\n:host: pass:q[example.org]\n\
         :italics: pass:q[__now__]\n= Book\nJane\n2026: {{email}}\n\nSee {address}{suffix}."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut nodes = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines());
    let email = nodes
        .find(|node| matches!(node.kind(), InlineKind::Autolink(_)))
        .ok_or("missing address before italics")?;
    let italic = nodes
        .find(|node| matches!(node.kind(), InlineKind::Formatted(_)))
        .ok_or("missing italics after address")?;
    for (node, expected) in [
        (email, address),
        (italic, suffix.trim_end_matches("@other.org")),
    ] {
        let span = node.location();
        assert_eq!(
            source.get(span.absolute_start()..=span.absolute_end()),
            Some(expected),
            "{source}"
        );
    }
    assert!(!nodes.any(|node| matches!(node.kind(), InlineKind::Autolink(_))));
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case("{revremark} ", "pass:[doc]", "-")]
#[case("{alias} ", "++doc++", ".")]
#[case("{x} ", "+++doc+++", "&")]
#[case("", "pass:q[*here*]", "%")]
#[case("", "pass:[doc]", "+")]
#[case("link:doc[Help]", "pass:[x]", "-")]
fn email_after_inline_passthrough_keeps_its_own_name(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[case] before: &str,
    #[case] passthrough: &str,
    #[case] separator: &str,
) -> TestResult {
    let source = format!(
        ":x: pass:q[here]\n:alias: {{x}}\n= Doc\nJane\n2026: {{x}}\n\n\
         See {before}{passthrough}{separator}a@example.org{}.",
        if before.is_empty() {
            " {revremark}"
        } else {
            ""
        }
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut links = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter_map(InlineRef::as_hyperlink);
    if before.starts_with("link:") {
        assert_eq!(
            links
                .next()
                .ok_or("missing first link")?
                .target()
                .to_string(),
            "doc"
        );
    }
    let email = links.next().ok_or("missing address after passthrough")?;
    assert_eq!(
        email.target().to_string(),
        "mailto:a@example.org",
        "{source}"
    );
    let loc = email.location();
    assert_eq!(
        source.get(loc.absolute_start()..=loc.absolute_end()),
        Some("a@example.org")
    );
    assert!(links.next().is_none());
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case("link:doc[Help]", "", "__doc__", "-a@{host}")]
#[case("link:doc[Help]", "", "_doc_", ".first.last@{alias}")]
#[case("https://d.org[Help]", "", "__doc__", "+{user}@example.org")]
#[case("link:doc[Help]", "z", "__doc__", "a@{revremark}")]
#[case("link:doc[Help]", "", "__doc__", "{user}@example.org")]
#[case("https://d.org[Help]", "", "__doc__", "{gap}-a@{host}")]
fn unlinked_address_keeps_later_italics(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[case] first: &str,
    #[case] prefix: &str,
    #[case] italic: &str,
    #[case] tail: &str,
) -> TestResult {
    let source = format!(
        ":host: pass:q[example.org]\n:alias: {{host}}\n:user: pass:q[a]\n:gap: pass:q[]\n\
         = Doc\nJane\n2026: {{host}}\n\n[subs=\"attributes,macros,quotes\"]\n\
         See {first}{prefix}{italic}{tail} and b@example.org."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut nodes = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter(|node| {
            node.as_hyperlink().is_some() || matches!(node.kind(), InlineKind::Formatted(_))
        });
    let link = nodes
        .next()
        .and_then(InlineRef::as_hyperlink)
        .ok_or("missing first link")?;
    let span = nodes.next().ok_or("missing italic span")?;
    assert!(matches!(span.kind(), InlineKind::Formatted(_)), "{source}");
    let next = nodes
        .next()
        .and_then(InlineRef::as_hyperlink)
        .ok_or("missing separate email")?;
    assert_eq!(
        next.target().to_string(),
        "mailto:b@example.org",
        "{source}"
    );
    for (loc, text) in [
        (link.location(), first),
        (span.location(), italic),
        (next.location(), "b@example.org"),
    ] {
        assert_eq!(
            source.get(loc.absolute_start()..=loc.absolute_end()),
            Some(text),
            "{source}"
        );
    }
    assert!(nodes.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn email_after_formatted_text_excludes_the_separator(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("*x*", "_x_")] prefix: &str,
    #[values("-", "+", ".")] separator: &str,
) -> TestResult {
    let source = format!(
        ":prefix: pass:q[{prefix}]\n:gap: pass:q[]\n= Book\nJane\n2026: {{prefix}}\n\n\
         See {{revremark}}{separator}{{gap}}a@b.co."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut links = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter_map(InlineRef::as_hyperlink);
    let link = links.next().ok_or("missing address after formatted text")?;
    let span = link.location();
    assert_eq!(link.target().to_string(), "mailto:a@b.co", "{source}");
    assert_eq!(
        source.get(span.absolute_start()..=span.absolute_end()),
        Some("a@b.co"),
        "{source}"
    );
    assert!(links.next().is_none());
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn punctuation_between_addresses_stays_out_of_both_recipients(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("-", ".", "+", "%", ",")] separator: &str,
    #[values("v", "alias", "revremark")] name: &str,
) -> TestResult {
    let source = format!(
        ":v: pass:q[{separator}]\n:alias: {{v}}\n= Book\nJane\n2026: {{v}}\n\n\
         See a@docs.org{{{name}}}b@docs.org."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let links = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter_map(|node| {
            let InlineKind::Autolink(link) = node.kind() else {
                return None;
            };
            Some((link.target().to_string(), link.location()))
        })
        .collect::<Vec<_>>();
    assert_eq!(links.len(), 2, "{source}: {links:?}");
    for (address, (target, location)) in ["a@docs.org", "b@docs.org"].into_iter().zip(links) {
        assert_eq!(target, format!("mailto:{address}"), "{source}");
        let range = location.absolute_start()..=location.absolute_end();
        assert_eq!(source.get(range), Some(address), "{source}");
    }
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn inline_anchor_precedes_a_footnote_with_an_expanded_id(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("{name}", "{revremark}", "doc")] id: &str,
    #[values("[[key]]", "[[key,Guide]]")] anchor: &str,
) -> TestResult {
    let source = format!(
        ":name: pass:q[doc]\n= Book\nJane\n2026: {{name}}\n\n\
         See footnote:{id}{anchor} and <<key>>.\n\n\
         Note footnote:{id}[Body] and footnote:{id}[]."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let doc = parsed.document();
    assert_eq!(doc.footnotes().count(), 1);
    assert!(doc.references().contains("key"), "{source}");
    let node = doc
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .find(|node| matches!(node.kind(), InlineKind::Anchor(_)))
        .ok_or("missing anchor after footnote prefix")?;
    let start = source.find(anchor).ok_or("missing source anchor")?;
    assert_eq!(node.location().absolute_start(), start);
    assert_eq!(node.location().absolute_end() + 1, start + anchor.len());
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn expanded_brackets_stay_with_the_link_before_a_plus_passthrough(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("[#key]", "pass:q[[#key]]")] label: &str,
    #[values("{label}", "{revremark}", "[#key]{gap}")] suffix: &str,
    #[values("++now++", "+++now+++")] span: &str,
) -> TestResult {
    let source = format!(
        ":label: {label}\n:gap:\n= Book\nJane\n2026: {{label}}\n\n\
         [subs=\"attributes,quotes,macros\"]\nSee link:doc{suffix}{span}."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let doc = parsed.document();
    let mut links = doc
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter_map(InlineRef::as_hyperlink);
    let link = links.next().ok_or("missing link before passthrough")?;
    assert_eq!(link.target().to_string(), "doc");
    assert_eq!(
        link.location().absolute_start(),
        source.find("link:doc").ok_or("link source")?
    );
    assert_eq!(
        link.location().absolute_end() + 1,
        link.location().absolute_start()
            + "link:doc".len()
            + suffix.trim_end_matches("{gap}").len()
    );
    assert!(links.next().is_none());
    assert!(!doc.references().contains("key"));
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn passthrough_keeps_the_id_inside_authored_brackets(
    #[values("macros,attributes", "attributes,quotes,macros")] order: &str,
    #[values("label", "revremark")] name: &str,
) -> TestResult {
    let token = format!("{{{name}}}");
    let source = format!(
        ":label: pass:q[#key.red]\n= Book\nJane\n2026: {{label}}\n\n\
         [subs=\"{order}\"]\nSee link:doc[{token}]++now++."
    );
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let doc = parsed.document();
    assert!(doc.references().contains("key"));
    let raw = doc
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .find_map(|node| {
            if let InlineKind::Raw(raw) = node.kind() {
                (raw.text() == "now").then_some(raw)
            } else {
                None
            }
        })
        .ok_or("missing attributed passthrough")?;
    let id = raw.id().ok_or("missing passthrough ID")?;
    assert_eq!(id.as_str(), "key");
    let location = id.location().ok_or("missing ID location")?;
    assert_eq!(
        source.get(location.absolute_start()..=location.absolute_end()),
        Some(token.as_str())
    );
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn escaped_url_leaves_the_following_passthrough_id_on_its_span(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("host", "revremark")] name: &str,
    #[values("+A+", "++A++", "+++A+++")] span: &str,
) -> TestResult {
    let source = format!(
        ":host: pass:q[docs.org]\n= Book\nJane\n2026: {{host}}\n\n\
         See \\https://{{{name}}}[#key]{span}."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let doc = parsed.document();
    let attributed = mode == Asciidoctor;
    assert_eq!(doc.references().contains("key"), attributed, "{source}");
    let node = doc
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .find(|node| matches!(node.kind(), InlineKind::Raw(raw) if raw.text() == "A"))
        .ok_or("missing passthrough after URL")?;
    let start = source.find(span).ok_or("missing source passthrough")?;
    if attributed {
        assert_eq!(node.location().absolute_start(), start - "[#key]".len());
        assert_eq!(node.location().absolute_end() + 1, start + span.len());
        let InlineKind::Raw(raw) = node.kind() else {
            return Err("missing passthrough".into());
        };
        let id = raw.id().ok_or("missing passthrough ID")?;
        let location = id.location().ok_or("missing ID location")?;
        assert_eq!(
            source.get(location.absolute_start()..=location.absolute_end()),
            Some("key")
        );
    } else {
        let content = source.find('A').ok_or("missing passthrough content")?;
        assert_eq!(node.location().absolute_start(), content);
        assert_eq!(node.location().absolute_end(), content);
    }
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn anchor_after_an_escaped_expanded_target_keeps_its_source(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("https://{host}", "http://{revremark}/a", "mailto:m@{host}")] target: &str,
    #[values("[[key]]", "[[key,Guide]]")] syntax: &str,
) -> TestResult {
    let source = format!(
        ":host: pass:q[example.org]\n= T\nJane\nv1, D: {{host}}\n\n\
         See \\{target}{syntax} and <<key>>."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let doc = parsed.document();
    assert!(doc.references().contains("key"), "{source}");
    let anchor = doc
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .find(|node| matches!(node.kind(), InlineKind::Anchor(_)))
        .ok_or("missing inline anchor")?;
    let start = source.find(syntax).ok_or("missing anchor in the source")?;
    assert_eq!(anchor.location().absolute_start(), start);
    assert_eq!(anchor.location().absolute_end() + 1, start + syntax.len());
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn escaped_address_uses_the_anchor_id_at_the_macro_stage(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("macros,attributes", "attributes,macros")] order: &str,
    #[values("mailto:u@example.org", "mailto:u@{host}", "https://{host}")] target: &str,
) -> TestResult {
    let source = format!(
        ":id: key\n:e:\n:end: ]]\n:host: pass:q[example.org]\n= Doc\nJane\n2026: {{id}}\n\n\
         [subs=\"{order}\"]\n\
         See \\{target}[[{{id}}]], \\{target}[[{{e}}first]], \\{target}[[last{{e}}]], \
         \\{target}[[a{{revremark}}b]], \\{target}[[name,See {{id}}]], \
         \\{target}[[alias,Text {{end}} here]] and \\{target}[[final{{end}}."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let doc = parsed.document();
    for id in ["key", "first", "last", "akeyb", "final"] {
        assert_eq!(
            doc.references().contains(id),
            order.starts_with("attributes"),
            "{id} in {source}"
        );
    }
    assert!(doc.references().contains("name"), "{source}");
    assert!(doc.references().contains("alias"), "{source}");
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn mail_recipient_uses_the_opening_bracket_at_the_macro_stage(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("macros,attributes", "quotes,macros,attributes", "attributes,macros")] order: &str,
    #[values("query", "revremark")] name: &str,
) -> TestResult {
    let target = format!("mailto:u@example.org{{{name}}}");
    let source = format!(
        ":query: ?subject=[INFO]\n= Notes\nJane\n2026: {{query}}\n\n\
         [subs=\"{order}\"]\nSee {target}[Write] and \\{target}[Ask]."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let doc = parsed.document();
    let mut links = doc
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter_map(|node| {
            if let InlineKind::Mailto(mail) = node.kind() {
                Some((mail.target().to_string(), node.location()))
            } else {
                None
            }
        });
    let (recipient, location) = links.next().ok_or("missing mail link")?;
    let early = order.starts_with("attributes");
    let suffix = if early { "" } else { "[INFO]" };
    assert_eq!(recipient, format!("mailto:u@example.org?subject={suffix}"));
    let start = source.find(&target).ok_or("missing macro")?;
    let end = start + target.len() + if early { 0 } else { "[Write]".len() };
    assert_eq!(location.absolute_start(), start);
    assert_eq!(location.absolute_end() + 1, end);
    assert!(links.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn formatted_target_and_escaped_label_have_separate_source_spans(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("image", "icon", "link", "mailto")] prefix: &str,
    #[values("file", "revremark")] name: &str,
) -> TestResult {
    let target = format!("{{{name}}}");
    let source = format!(
        ":file: pass:q[*hello*]\n= Book\nJane\n2026: {{file}}\n\n\
         See \\{prefix}:{target}[Hi \\] *now*]."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let Some(BlockKind::Paragraph(paragraph)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing paragraph".into());
    };
    let mut formatted = paragraph
        .content()
        .inlines()
        .filter(|node| matches!(node.kind(), InlineKind::Formatted(_)));
    for expected in [target.as_str(), "*now*"] {
        let location = formatted.next().ok_or("missing bold text")?.location();
        assert_eq!(
            &source[location.absolute_start()..=location.absolute_end()],
            expected
        );
    }
    assert!(formatted.next().is_none());
    assert!(
        paragraph
            .content()
            .inlines()
            .all(|node| node.as_hyperlink().is_none())
    );
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn formatted_label_uses_the_brackets_visible_to_each_substitution(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("label", "revremark")] name: &str,
    #[values(
        "attributes,quotes,macros",
        "attributes,macros,quotes",
        "macros,attributes,quotes"
    )]
    order: &str,
) -> TestResult {
    let target = if order.starts_with("macros") {
        "doc"
    } else {
        "{path}"
    };
    let link = format!("link:{target}[{{{name}}}]");
    let source = format!(
        ":path: pass:q[doc]\n:label: pass:q[hello \\] ok]\n= Book\nJane\n2026: {{label}}\n\n\
         [subs=\"{order}\"]\nSee {link}__tail__."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut links = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter_map(InlineRef::as_hyperlink);
    let item = links.next().ok_or("lost the link before the italic span")?;
    assert_eq!(item.target().to_string(), "doc");
    let label = item.text().inlines().next().ok_or("missing link text")?;
    let expected = if order.starts_with("macros") {
        r"hello \] ok"
    } else {
        "hello ] ok"
    };
    assert!(
        matches!(label.kind(), InlineKind::Raw(text) if text.text() == expected),
        "{source}: {label:?}"
    );
    let start = source.find(&link).ok_or("missing macro")?;
    assert_eq!(item.location().absolute_start(), start);
    assert_eq!(item.location().absolute_end() + 1, start + link.len());
    assert!(links.next().is_none());
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn escaped_label_checks_url_angles_at_the_macro_stage(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("image:logo", "icon:flag", "link:doc", "mailto:u@example.org")] target: &str,
    #[values("macros", "macros,specialchars", "specialchars,macros")] order: &str,
) -> TestResult {
    let source =
        format!("[subs=\"{order}\"]\nSee \\{target}[<https://ex.org>] then https://after.org.");
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut links = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter_map(InlineRef::as_hyperlink);
    if order.starts_with("specialchars") {
        let link = links.next().ok_or("missing angle URL")?;
        assert_eq!(link.target().to_string(), "https://ex.org");
        let location = link.location();
        assert_eq!(
            &source[location.absolute_start()..=location.absolute_end()],
            "<https://ex.org>"
        );
    }
    let after = links.next().ok_or("missing URL after the label")?;
    assert_eq!(after.target().to_string(), "https://after.org", "{source}");
    assert!(links.next().is_none());
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn nested_icon_owns_the_bracket_after_an_escape(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values(
        "link:page",
        "link:{revremark}",
        "https://docs.org",
        "mailto:u@example.org",
        "anchor:{name}"
    )]
    outer: &str,
    #[values("", " more]")] suffix: &str,
) -> TestResult {
    let icon = r"icon:flag[Label\]]";
    let source = format!(
        ":name: pass:q[docs]\n= Book\nJane\n2026: {{name}}\n\nSee {outer}[{icon}{suffix} now."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let doc = parsed.document();
    let mut icons = doc
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter(|node| matches!(node.kind(), InlineKind::Icon(_)));
    if !suffix.is_empty() && outer.starts_with("anchor:") {
        assert!(icons.next().is_none(), "{source}");
    } else {
        let location = icons.next().ok_or("missing icon")?.location();
        let start = source.find(icon).ok_or("missing source")?;
        assert_eq!(location.absolute_start(), start);
        assert_eq!(location.absolute_end() + 1, start + icon.len());
        assert!(icons.next().is_none(), "{source}");
    }
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn escaped_media_labels_preserve_emphasis_spans(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("image:logo", "icon:logo", "image:{revremark}", "icon:{file}")] target: &str,
    #[values("", "quotes,macros,attributes", "macros,attributes,quotes")] order: &str,
) -> TestResult {
    let (subs, bracket) = if order.is_empty() {
        (String::new(), r"\]")
    } else {
        (format!("[subs=\"{order}\"]\n"), "{tag}")
    };
    let source = format!(
        ":tag: ]\n:file: pass:q[logo]\n= Notes\nJane\n2026: {{file}}\n\n\
         {subs}See \\{target}[é {bracket} *café*]."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let doc = parsed.document();
    let mut spans = doc
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter(|node| matches!(node.kind(), InlineKind::Formatted(_)));
    let span = spans
        .next()
        .ok_or("missing bold text in the escaped label")?;
    let start = source.find("*café*").ok_or("missing bold markers")?;
    assert_eq!(span.location().absolute_start(), start);
    assert_eq!(span.location().absolute_end() + 1, start + "*café*".len());
    assert!(spans.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case("a b", "/jane@ex.org", "")]
#[case("a b", ":jane@ex.org", "")]
#[case("a[Go]", "dir/jane@ex.org", "")]
#[case("a *bold*", "jane@ex.org", "")]
#[case("a _word_", "jane@ex.org", "")]
#[case("a b", "(jane@ex.org__now__)", "attributes,macros")]
#[case("a b", "(jane@ex.org__now__)", "macros,attributes")]
#[case("a b", "(jane@ex.org_tag)", "")]
#[case("a b", "(jane@ex.orgé)", "")]
#[case("a[Go]", "jane@ex.org_", "")]
fn email_after_an_escaped_url_needs_a_boundary(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("part", "revremark")] name: &str,
    #[case] value: &str,
    #[case] suffix: &str,
    #[case] order: &str,
) -> TestResult {
    let subs = if order.is_empty() {
        String::new()
    } else {
        format!("[subs=\"{order}\"]\n")
    };
    let source = format!(
        ":part: pass:q[{value}]\n= Book\nJane\n2026: {{part}}\n\n\
         {subs}See \\https://docs.org/{{{name}}}{suffix} or other@ex.org."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut links = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter(|node| matches!(node.kind(), InlineKind::Autolink(_)));
    let span = links
        .next()
        .ok_or("missing separate email address")?
        .location();
    assert_eq!(
        source.get(span.absolute_start()..=span.absolute_end()),
        Some("other@ex.org"),
        "{source}"
    );
    assert!(links.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case("a[Go]", "https://b.co", "attributes,quotes,macros")]
#[case("a[Go]", "http://b.co[Read]", "attributes,macros")]
#[case("a[Go]", "ftp://b.co[Read]", "quotes,attributes,macros")]
#[case("a b", "(https://b.co", "quotes,macros,attributes")]
#[case("a b", ";https://b.co[Read]", "macros,attributes")]
fn url_after_an_escaped_target_needs_a_separate_opener(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("part", "revremark")] name: &str,
    #[case] value: &str,
    #[case] suffix: &str,
    #[case] order: &str,
) -> TestResult {
    let source = format!(
        ":part: pass:q[{value}]\n= Book\nJane\n2026: {{part}}\n\n\
         [subs=\"{order}\"]\nSee \\https://docs.org/{{{name}}}{suffix} and https://next.org now."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut links = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter(|node| {
            matches!(
                node.kind(),
                InlineKind::UrlMacro(_) | InlineKind::Autolink(_)
            )
        });
    let span = links.next().ok_or("missing separate URL")?.location();
    assert_eq!(
        source.get(span.absolute_start()..=span.absolute_end()),
        Some("https://next.org"),
        "{source}"
    );
    assert!(links.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case("https://b.org[Two]")]
#[case("ftp://b.co[OK]")]
#[case("image:logo[Hi]")]
#[case("stem:[x]")]
#[case("btn:[Help]")]
#[case("kbd:[Esc]")]
#[case("menu:File[Open]")]
fn escaped_named_link_leaves_an_earlier_macro_at_its_source(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("part", "revremark")] name: &str,
    #[values("link", "mailto")] kind: &str,
    #[case] other: &str,
) -> TestResult {
    let source = format!(
        ":experimental:\n:part: pass:q[*here*]\n= Book\nJane\n2026: {{part}}\n\n\
         See \\{kind}:{{{name}}}{other}."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut nodes = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter(|node| !matches!(node.kind(), InlineKind::Plain(_) | InlineKind::Raw(_)));
    let word = nodes.next().ok_or("missing formatted prefix")?;
    assert!(matches!(word.kind(), InlineKind::Formatted(_)));
    let span = nodes.next().ok_or("missing following macro")?.location();
    assert_eq!(
        source.get(span.absolute_start()..=span.absolute_end()),
        Some(other),
        "{source}"
    );
    assert!(nodes.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case("image", "stem:[x]")]
#[case("icon", "btn:[Help]")]
#[case("image", "kbd:[Ctrl]")]
#[case("icon", "menu:File[Open]")]
#[case("image", "link:page[Go]")]
#[case("icon", "xref:book.adoc[Read]")]
#[case("image", "https://docs.org[Read]")]
#[case("image", "anchor:ref[Here]")]
#[case("icon", "mailto:me@ex.org[Write]")]
fn escaped_media_target_leaves_the_other_macro_at_its_source(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("part", "revremark")] name: &str,
    #[case] media: &str,
    #[case] other: &str,
) -> TestResult {
    let source = format!(
        ":experimental:\n:part: pass:q[my photo.jpg]\n= Book\nJane\n2026: {{part}}\n\n\
         See \\{media}:{{{name}}} and {other}."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut macros = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter(|node| !matches!(node.kind(), InlineKind::Plain(_) | InlineKind::Raw(_)));
    let span = macros.next().ok_or("missing adjacent macro")?.location();
    assert_eq!(
        source.get(span.absolute_start()..=span.absolute_end()),
        Some(other),
        "{source}"
    );
    assert!(macros.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn empty_formatted_value_keeps_the_space_before_a_media_label(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("icon", "image")] kind: &str,
    #[values("flag {gap}", "flag {gap}{alias}", "{tail}{gap}")] path: &str,
) -> TestResult {
    let source = format!(
        ":gap: pass:q[]\n:alias: {{gap}}\n:tail: pass:q[flag ]\n\n\
         See \\{kind}:{path}[Hi]."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut text = String::new();
    for node in parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
    {
        if let InlineKind::Plain(part) = node.kind() {
            text.push_str(part.text());
        } else if let InlineKind::Raw(part) = node.kind() {
            text.push_str(part.text());
        } else {
            return Err(format!("unexpected inline macro in {source}").into());
        }
    }
    assert_eq!(text, format!("See \\{kind}:flag [Hi]."));
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn invalid_media_label_leaves_the_following_anchor_at_its_source(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("part", "revremark")] name: &str,
    #[values("icon", "image")] media: &str,
) -> TestResult {
    let source = format!(
        ":part: pass:q[my file.jpg [Caption]]\n= Book\nJane\n2026: {{part}}\n\n\
         See {media}:{{{name}}}/[[key,Hi]] and <<key>>."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let doc = parsed.document();
    assert!(doc.references().contains("key"), "{source}");
    let mut inlines = doc
        .content_occurrences()
        .flat_map(|field| field.content().inlines());
    let span = inlines
        .find(|node| matches!(node.kind(), InlineKind::Anchor(_)))
        .ok_or("missing anchor after a rejected filename")?
        .location();
    assert_eq!(
        source.get(span.absolute_start()..=span.absolute_end()),
        Some("[[key,Hi]]"),
        "{source}"
    );
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn escaped_url_stops_before_the_suffix_of_a_formatted_reference(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("part", "revremark")] name: &str,
    #[values(
        "__two words__",
        "link:page[Go]",
        "image:smile[Happy]",
        "xref:page[More]"
    )]
    suffix: &str,
) -> TestResult {
    let source = format!(
        ":part: pass:q[a b]\n= Book\nJane\n2026: {{part}}\n\n\
         See \\https://docs.org/{{{name}}}{suffix} now."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let start = source.find(suffix).ok_or("missing suffix")?;
    let node = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .find(|node| node.location().absolute_start() == start)
        .ok_or("escaped URL consumed the following inline")?;
    assert_eq!(node.location().absolute_end() + 1, start + suffix.len());
    assert!(matches!(
        (suffix, node.kind()),
        ("__two words__", InlineKind::Formatted(_))
            | ("link:page[Go]", InlineKind::Link(_))
            | ("image:smile[Happy]", InlineKind::Image(_))
            | ("xref:page[More]", InlineKind::CrossReference(_))
    ));
    if suffix.starts_with("xref:") {
        let [warning] = parsed.warnings() else {
            return Err("expected one warning for the missing page".into());
        };
        assert!(matches!(
            &warning.kind,
            WarningKind::UnresolvedReference { target } if target == "page"
        ));
    } else {
        assert_eq!(parsed.warnings(), []);
    }
    Ok(())
}

#[rstest::rstest]
#[case("image", "my photo.jpg")]
#[case("xref", "my guide.adoc")]
#[case("image", "my\tphoto.jpg")]
#[case("xref", "my\tguide.adoc")]
fn spaced_filename_and_label_come_from_one_reference(
    #[case] kind: &str,
    #[case] path: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("file", "revremark")] name: &str,
    #[values("", "docs/")] folder: &str,
) -> TestResult {
    let source_macro = format!("{kind}:{folder}{{{name}}}");
    let source = format!(
        ":file: pass:q[{path}[Caption]]\n= Notes\nJane\n2026: {{file}}\n\n\
         See {source_macro}[After]."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let (location, target, label) = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .find_map(|node| match (kind, node.kind()) {
            ("image", InlineKind::Image(image)) => {
                Some((node.location(), image.source().to_string(), image.alt()?))
            }
            ("xref", InlineKind::CrossReference(xref)) => {
                Some((node.location(), xref.target().to_owned(), xref.text()))
            }
            _ => None,
        })
        .ok_or("missing labeled file")?;
    assert_eq!(target, format!("{folder}{path}"));
    assert_eq!(
        source.get(location.absolute_start()..=location.absolute_end()),
        Some(source_macro.as_str())
    );
    let mut nodes = label.inlines();
    let caption = nodes.next().ok_or("missing caption")?;
    let text = if let InlineKind::Plain(text) = caption.kind() {
        text.text()
    } else if let InlineKind::Raw(text) = caption.kind() {
        text.text()
    } else {
        return Err("unexpected caption markup".into());
    };
    assert_eq!(text, "Caption");
    assert!(nodes.next().is_none());
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn xref_leaves_an_anchor_after_a_formatted_filename(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("", "\\")] escape: &str,
    #[values("{file}", "{revremark}", "guide.adoc")] target: &str,
    #[values("[[key,Hi]]", "[[key]]")] anchor: &str,
) -> TestResult {
    let source = format!(
        ":file: pass:q[my guide.adoc]\n= Book\nJane\n2026: {{file}}\n\n\
         See {escape}xref:{target}{anchor} and <<key>>."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let doc = parsed.document();
    assert!(doc.references().contains("key"));
    let mut inlines = doc
        .content_occurrences()
        .flat_map(|field| field.content().inlines());
    let node = inlines
        .find(|node| matches!(node.kind(), InlineKind::Anchor(_)))
        .ok_or("missing anchor")?;
    let start = source.find(anchor).ok_or("missing source anchor")?;
    assert_eq!(node.location().absolute_start(), start);
    assert_eq!(node.location().absolute_end() + 1, start + anchor.len());
    assert!(inlines.any(|item| matches!(
        item.kind(), InlineKind::CrossReference(xref) if xref.target() == "key"
    )));
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn xref_leaves_the_label_of_a_following_macro(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("xref:{revremark}", "\\xref:{file}", "\\xref:{revremark} or ")] prefix: &str,
    #[values("link:page[Go]", "image:logo[Hi]", "mailto:a@site.org[Write]")] following: &str,
) -> TestResult {
    let source = format!(
        ":file: pass:q[my guide.adoc]\n= Notes\nJane\n2026: {{file}}\n\n\
         See {prefix}{following}."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut nodes = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines());
    let node = nodes
        .find(|node| {
            matches!(
                node.kind(),
                InlineKind::Image(_) | InlineKind::Link(_) | InlineKind::Mailto(_)
            )
        })
        .ok_or("missing macro after xref")?;
    assert_eq!(
        source.get(node.location().absolute_start()..=node.location().absolute_end()),
        Some(following)
    );
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn formatted_revision_maps_escaped_url_label_formatting_to_the_source(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("host", "revremark")] name: &str,
    #[values("", "/more")] suffix: &str,
) -> TestResult {
    let source = format!(
        ":host: pass:q[example.org]\n= Doc\nJane\nv1, D: {{host}}\n\n\
         See \\https://{{{name}}}{suffix}[Read _here_]."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let Some(BlockKind::Paragraph(paragraph)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing paragraph".into());
    };
    let mut spans = paragraph
        .content()
        .inlines()
        .filter(|node| matches!(node.kind(), InlineKind::Formatted(_)));
    let span = spans.next().ok_or("missing emphasis inside the brackets")?;
    let start = source.find("_here_").ok_or("missing emphasis marker")?;
    assert_eq!(span.location().absolute_start(), start);
    assert_eq!(span.location().absolute_end() + 1, start + "_here_".len());
    assert!(spans.next().is_none());
    assert!(
        paragraph
            .content()
            .inlines()
            .all(|node| node.as_hyperlink().is_none())
    );
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn formatted_revision_uses_the_resolved_anchor_id(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("alias", "revremark")] name: &str,
    #[values("guide", "user_guide", "été")] id: &str,
) -> TestResult {
    let value = "[[key-{id}]] <<{id},Read>> xref:{id}[Read]";
    let source = format!(
        ":id: pass:q[{id}]\n:alias: {value}\n= Doc\nJane Doe\nv1, D: {value}\n\n\
         [[{id}]]\n== First\n\nSee {{{name}}} here."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let doc = parsed.document();
    assert!(doc.references().contains(&format!("key-{id}")));
    let targets: Vec<_> = doc
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter_map(|node| {
            let InlineKind::CrossReference(xref) = node.kind() else {
                return None;
            };
            Some(xref.target())
        })
        .collect();
    assert_eq!(targets, [id, id]);
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn formatted_revision_registers_only_the_attributed_spans(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("name", "revremark")] reference: &str,
) -> TestResult {
    let source = format!(
        ":name: pass:q[guide]\n= Doc\nJane\n2026: {{name}}\n\n\
         See anchor:{{{reference}}}[#key]__Email__. Go <<key>>.\n\
         See footnote:{{{reference}}}[#part]**Title**. Go <<part>>.\n\
         See \\https://x.org/{{{reference}}}[#url]__Text__. Go <<url>>."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let doc = parsed.document();
    for id in ["key", "part", "url"] {
        assert!(doc.references().contains(id), "{id} in {source}");
    }
    assert!(!doc.references().contains("guide"));
    assert_eq!(doc.footnotes().count(), 0);
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn formatted_revision_checks_the_word_after_a_closing_marker(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("letter", "alias", "revremark")] name: &str,
    #[values("*", "#", "`")] marker: &str,
) -> TestResult {
    let address = format!("{{{name}}}a@docs.org");
    let source = format!(
        ":letter: pass:q[D]\n:alias: {{letter}}\n= Doc\nJane\n2026: {{letter}}\n\n\
         [subs=\"attributes,quotes,macros\"]\nSee {marker}Strong{marker}{address}."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let doc = parsed.document();
    let inlines = doc
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .collect::<Vec<_>>();
    assert!(
        !inlines
            .iter()
            .any(|node| matches!(node.kind(), InlineKind::Formatted(_)))
    );
    let recipient = inlines
        .into_iter()
        .find_map(InlineRef::as_hyperlink)
        .ok_or("missing recipient")?;
    assert_eq!(recipient.target().to_string(), "mailto:Da@docs.org");
    let start = source.find(&address).ok_or("missing source")?;
    assert_eq!(recipient.location().absolute_start(), start);
    assert_eq!(
        recipient.location().absolute_end() + 1,
        start + address.len()
    );
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn formatted_mail_separator_keeps_the_recipient_source(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("+", "++", "%", "-", ".", "R&")] value: &str,
    #[values("", "*Strong*", "link:doc[Label]", "image:logo[]")] prefix: &str,
) -> TestResult {
    let address = "a@docs.org";
    let source = format!(
        ":p: pass:q[{value}]\n= Book\nJane\n2026: {{p}}\n\nSee {prefix}{{revremark}}{address} now."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let doc = parsed.document();
    let mut recipients = doc
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter_map(InlineRef::as_hyperlink)
        .filter(|link| link.target().to_string().starts_with("mailto:"));
    let recipient = recipients.next().ok_or("missing recipient")?;
    assert_eq!(recipient.target().to_string(), format!("mailto:{address}"));
    let start = source.find(address).ok_or("missing source")?;
    assert_eq!(recipient.location().absolute_start(), start);
    assert_eq!(
        recipient.location().absolute_end() + 1,
        start + address.len()
    );
    assert!(recipients.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn formatted_revision_never_links_the_tail_of_a_recipient(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("empty", "revremark")] reference: &str,
) -> TestResult {
    let source = format!(
        ":empty: pass:q[]\n:host: pass:q[example.org]\n= Doc\nJane\n2026: {{empty}}\n\n\
         See José.Silva{{{reference}}}@example.org and O'Neil@{{host}}.\n\
         See files/jane{{{reference}}}@example.org and jane@example{{{reference}}}.org_name.\n\
         See \\jane@{{host}} and jane{{{reference}}}@example.org."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let targets: Vec<_> = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter_map(InlineRef::as_hyperlink)
        .map(|link| link.target().to_string())
        .collect();
    assert_eq!(targets, ["mailto:jane@example.org"]);
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn formatted_revision_reports_the_authored_anchor_text(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = ":id: pass:q[_guide_]\n= Doc\nJane Doe\nv1, D: [[1{id}]] [[a {id}]]\n\nSee {revremark} here.";
    let parsed = assert_streamed_parity(source, mode)?;
    let [invalid, space] = parsed.warnings() else {
        return Err(format!("expected two anchor warnings, got {:?}", parsed.warnings()).into());
    };
    assert!(matches!(&invalid.kind, WarningKind::InvalidInlineAnchor { id } if id == "1_guide_"));
    assert!(space.to_string().contains("anchor id 'a _guide_'"));
    Ok(())
}

#[rstest::rstest]
fn formatted_revision_retains_target_values_and_reference_locations(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("m,a", "q,m,a", "a,m")] profile: &str,
) -> TestResult {
    let source = format!(
        ":name: first\n:fmt: pass:{profile}[anchor:{{name}}[] xref:{{name}}[See] \
         link:https://example.org/{{name}}?a=1{{amp}}b=2[Go]]\n:name: later\n\
         = Doc\nJane Doe\nv1, D: {{fmt}}\n\n{{revremark}}"
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let doc = parsed.document();
    assert!(doc.references().contains("first"));
    assert!(!doc.references().contains("later"));
    let targets: Vec<_> = doc
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter_map(|node| {
            let target = if let InlineKind::CrossReference(xref) = node.kind() {
                xref.target().to_owned()
            } else if let InlineKind::Link(link) = node.kind() {
                link.target().to_string()
            } else {
                return None;
            };
            Some((target, node.location()))
        })
        .collect();
    let start = source.len() - "{revremark}".len();
    assert_eq!(targets.len(), 2);
    for ((target, location), expected) in targets
        .iter()
        .zip(["first", "https://example.org/first?a=1&b=2"])
    {
        assert_eq!(target, expected);
        assert_eq!(location.absolute_start(), start);
        assert_eq!(location.absolute_end(), source.len() - 1);
    }
    Ok(())
}

#[rstest::rstest]
#[case("link:", "a.htm")]
#[case("image:", "logo.png")]
#[case("icon:", "note")]
#[case("xref:", "page.adoc")]
#[case("mailto:", "user@example.org")]
#[case("https://docs.org/", "guide")]
fn formatted_revision_keeps_ids_consumed_by_the_declaration(
    #[case] prefix: &str,
    #[case] path: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("q", "m")] profile: &str,
) -> TestResult {
    let markup = if profile == "q" {
        "[#key]__go__"
    } else {
        "[[key]]"
    };
    let source = format!(
        ":v: pass:{profile}[{path}{markup}]\n= Doc\nJane\nv1, D: {{v}}\n\n\
         See {prefix}{{revremark}}."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let doc = parsed.document();
    assert!(doc.references().contains("key"), "{source}");
    let links: Vec<_> = doc
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter_map(InlineRef::as_hyperlink)
        .map(|link| link.target().to_string())
        .collect();
    if prefix.starts_with("https://") || prefix == "mailto:" && profile == "m" {
        assert_eq!(links, [format!("{prefix}{path}")]);
    } else {
        assert!(links.is_empty(), "{source}: {links:?}");
    }
    Ok(())
}

#[rstest::rstest]
#[case("mailto:", "jane@example.org", "mailto:jane@example.org")]
#[case("mailto:jane@", "example.org", "mailto:jane@example.org")]
#[case("link:", "guide.html", "guide.html")]
#[case("https://docs.org/", "guide", "https://docs.org/guide")]
fn formatted_revision_separates_a_supplied_label_from_later_text(
    #[case] prefix: &str,
    #[case] path: &str,
    #[case] target: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("", ".", " today.")] suffix: &str,
) -> TestResult {
    let source = format!(
        ":v: pass:q[{path}[_Read_]]\n= Doc\nJane\nv1, D: {{v}}{suffix}\n\n\
         See {prefix}{{revremark}}[More]."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let links: Vec<_> = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter_map(InlineRef::as_hyperlink)
        .collect();
    let [link] = links.as_slice() else {
        return Err(format!("expected one link in {source}").into());
    };
    assert_eq!(link.target().to_string(), target);
    let label = link.text().inlines().next().ok_or("missing label")?;
    assert!(matches!(label.kind(), InlineKind::Formatted(_)));
    let end = source.rfind("[More]").ok_or("missing suffix")?;
    assert_eq!(link.location().absolute_end() + 1, end);
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn formatted_revision_expands_the_mail_target_without_reparsing_arguments(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("m,a", "q,m,a")] profile: &str,
) -> TestResult {
    let source = format!(
        ":name: first\n:domain: example.org\n:fmt: pass:{profile}[\
         mailto:{{name}}@{{domain}}[Go,{{name}},{{domain}}] \
         mailto:info@example.org?subject={{name}}[Subject]]\n\
         :name: later\n:domain: later.org\n= Doc\nJane Doe\nv1, D: {{fmt}}\n\n\
         [subs=\"attributes\"]\n{{revremark}}"
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mails: Vec<_> = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter_map(|node| {
            if let InlineKind::Mailto(mail) = node.kind() {
                Some((mail.target().to_string(), mail.subject(), mail.body()))
            } else {
                None
            }
        })
        .collect();
    assert_eq!(
        mails,
        [
            (
                "mailto:first@example.org".to_owned(),
                Some("{name}"),
                Some("{domain}")
            ),
            (
                "mailto:info@example.org?subject=first".to_owned(),
                None,
                None
            ),
        ]
    );
    Ok(())
}

#[rstest::rstest]
#[case("&copy", ";", "&copy;")]
#[case("&", "copy;X", "&copy;")]
#[case("&co", "py;_ok_", "&copy;")]
#[case("&#16", "9;X", "&#169;")]
#[case("&#xA", "9;X", "&#169;")]
#[case("&am", "p;X", "&amp;")]
fn split_character_reference_ends_in_the_next_attribute(
    #[case] prefix: &str,
    #[case] suffix: &str,
    #[case] expected: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("v", "alias", "revremark")] name: &str,
) -> TestResult {
    let token = format!("{{{name}}}{{tail}}");
    let source = format!(
        ":v: pass:q[{prefix}]\n:alias: {{v}}\n:tail: pass:q[{suffix}]\n= Book\nJane\n2026: {{v}}\n\n\
         [subs=\"attributes,specialchars,replacements\"]\nSee {token} now."
    );
    assert_split_reference(&source, &token, expected, mode)
}

#[rstest::rstest]
#[case("&", "copy;", "&copy;")]
#[case("&copy", ";", "&copy;")]
#[case("&", "#169;", "&#169;")]
#[case("&#x", "A9;", "&#169;")]
fn split_character_reference_covers_the_complete_source(
    #[case] prefix: &str,
    #[case] suffix: &str,
    #[case] expected: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("v", "alias", "revremark")] name: &str,
) -> TestResult {
    let token = format!("{{{name}}}{suffix}");
    let source = format!(
        ":v: pass:q[{prefix}]\n:alias: {{v}}\n= Book\nJane\n2026: {{v}}\n\n\
         [subs=\"attributes,specialchars,replacements\"]\nSee {token} now."
    );
    assert_split_reference(&source, &token, expected, mode)
}

#[rstest::rstest]
#[case("{ampersand}{gap}copy;", "&copy;")]
#[case("{alias}co{gap}py;", "&copy;")]
#[case("{revremark}{gap}{gap}{name}", "&copy;")]
#[case("&{gap}copy;", "&copy;")]
#[case("{ampersand}#x{gap}A9;", "&#169;")]
#[case("{ampersand}#16{gap}9;", "&#169;")]
fn split_character_reference_crosses_empty_formatted_values(
    #[case] token: &str,
    #[case] expected: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!(
        ":ampersand: pass:q[&]\n:alias: {{ampersand}}\n:gap: pass:q[]\n:name: pass:q[copy;]\n\
         = Book\nJane\n2026: {{ampersand}}\n\n\
         [subs=\"attributes,specialchars,replacements\"]\nSee {token} now."
    );
    assert_split_reference(&source, token, expected, mode)
}

fn assert_split_reference(
    source: &str,
    token: &str,
    expected: &str,
    mode: CompatibilityMode,
) -> TestResult {
    let parsed = assert_streamed_parity(source, mode)?;
    let doc = parsed.document();
    let mut references = doc
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter_map(|node| {
            let InlineKind::CharacterReference(reference) = node.kind() else {
                return None;
            };
            Some((reference.kind().to_string(), node.location()))
        });
    let (kind, location) = references.next().ok_or("missing character reference")?;
    assert_eq!(kind, expected);
    let start = source.rfind(token).ok_or("missing reference token")?;
    assert_eq!(location.absolute_start(), start);
    assert_eq!(location.absolute_end() + 1, start + token.len());
    assert!(references.next().is_none(), "{source}");
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn formatted_revision_distinguishes_character_references_from_passthroughs(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = ":fmt: pass:q[_ok_]\n:literal: pass:[&copy;]\n:alias: {fmt} {amp}lt; {literal} {amp}#169;\n= T\nJane Doe\nv1, D: {alias}\n\n{revremark}";
    let parsed = assert_streamed_parity(source, mode)?;
    let references: Vec<_> = parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter_map(|node| {
            if let InlineKind::CharacterReference(reference) = node.kind() {
                Some(reference.kind().to_string())
            } else {
                None
            }
        })
        .collect();
    assert_eq!(references, ["&lt;", "&copy;", "&#169;"]);

    let inline = assert_streamed_parity("pass:[&copy;]", mode)?;
    let mut nodes = inline
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines());
    assert!(matches!(nodes.next().map(InlineRef::kind),
        Some(InlineKind::Raw(text)) if text.text() == "&copy;" && text.substitutions().next().is_none()));
    assert!(nodes.next().is_none());
    Ok(())
}

#[rstest::rstest]
fn revision_remembers_caller_markup_before_a_document_override(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values(true, false)] locked: bool,
) -> TestResult {
    let builder = Options::builder().with_compatibility_mode(mode);
    let options = if locked {
        builder.with_attribute("key", "<K>")
    } else {
        builder.with_default_attribute("key", "<K>")
    }
    .build()?;
    let source = ":early: {key}\n:key: <New>\n= Doc\nJane Doe\nv1, D: {early} {key}\n\nBody.";
    let parsed = assert_streamed_parity_with(source, &options)?;
    let remark = parsed
        .document()
        .attributes()
        .get("revremark")
        .ok_or("missing remark")?;
    let parts: Vec<_> = remark
        .parts()
        .map(|part| (part.text(), part.substitutions().count()))
        .collect();
    if locked {
        assert_eq!(parts, [("<K>", 0), (" ", 1), ("<K>", 0)]);
    } else {
        assert_eq!(parts, [("<K>", 0), (" <New>", 1)]);
    }
    Ok(())
}

#[rstest::rstest]
fn revision_field_fragments_follow_their_text(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = ":raw: pass:[<é>]\n:release: v2, Day {raw}: Use {raw}\n= T\nJane Doe\n{release} & {revdate}\n:copy: {revremark}\n\nBody.";
    let parsed = assert_streamed_parity(source, mode)?;
    let attrs = parsed.document().attributes();
    for key in ["revremark", "copy"] {
        let value = attrs.get(key).ok_or("missing remark")?;
        assert_eq!(value.text(), Some("Use <é> & Day <é>"));
        let actual: Vec<_> = value
            .parts()
            .map(|part| (part.text(), part.substitutions().collect::<Vec<_>>()))
            .collect();
        assert_eq!(
            actual,
            [
                ("Use ", vec![Substitution::SpecialChars]),
                ("<é>", vec![]),
                (" & Day ", vec![Substitution::SpecialChars]),
                ("<é>", vec![]),
            ]
        );
    }
    Ok(())
}

#[rstest::rstest]
fn revision_field_fragments_respect_the_byte_limit(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let options = Options::builder()
        .with_compatibility_mode(mode)
        .with_attribute("max-attribute-value-size", "5")
        .build()?;
    let parsed = assert_streamed_parity_with(
        ":raw: pass:[éé]\n= T\nA B\nv1, D: X {raw} later\n\nBody.",
        &options,
    )?;
    let value = parsed
        .document()
        .attributes()
        .get("revremark")
        .ok_or("missing remark")?;
    let parts: Vec<_> = value
        .parts()
        .map(|part| (part.text(), part.substitutions().count()))
        .collect();
    assert_eq!(parts, [("X ", 1), ("é", 0)]);
    Ok(())
}

#[rstest::rstest]
#[case("Wed 31.12.2025, 12:34")]
#[case("Wed 12.31.2025, 12:34")]
#[case("02.14.2026, 9:05")]
#[case("Wed 31.12.25, 12:34")]
#[case("31.12.2025, Wed 12:34")]
#[case("2025.02.03, Tue 9:34")]
#[case("Wednesday 2025.12.31, 9:34")]
#[case("Miércoles 31.12.2025, 12:34:56")]
fn weekday_timestamp_stays_in_the_date(
    #[case] stamp: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!(
        ":stamp: {stamp}\n= T\nJane Doe\n{{stamp}}: Published\n:copy: {{revdate}}\n\nifeval::[\"{{revdate}}\" == \"{stamp}\"]\nSelected\nendif::[]"
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let attrs = parsed.document().attributes();
    assert!(!attrs.contains("revnumber"));
    for key in ["revdate", "copy"] {
        assert_eq!(attrs.get(key).and_then(|v| v.text()), Some(stamp));
    }
    assert_eq!(
        attrs.get("revremark").and_then(|v| v.text()),
        Some("Published")
    );
    assert_eq!(
        parsed.preprocessed_source().contains("Selected"),
        mode == Asciidoctor
    );
    Ok(())
}

#[rstest::rstest]
#[case("v31.12.2025, 12:34", "31.12.2025")]
#[case("v12.31.2025, 12:34", "12.31.2025")]
#[case("Version 2025.12.31, 9:34", "2025.12.31")]
#[case("Release 2.4.1, 12:34", "2.4.1")]
#[case("Release 2.4.10, 12:34", "2.4.10")]
#[case("v31.12.25, 12:34", "31.12.25")]
#[case("0.3.15, 12:34", "0.3.15")]
#[case("2.14.27, 12:34", "2.14.27")]
fn explicit_version_can_look_like_a_timestamp(
    #[case] value: &str,
    #[case] number: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!(":release: {value}\n= T\nJane Doe\n{{release}}\n\nBody");
    let parsed = assert_streamed_parity(&source, mode)?;
    let attrs = parsed.document().attributes();
    assert_eq!(attrs.get("revnumber").and_then(|v| v.text()), Some(number));
    assert_eq!(attrs.get("revremark").and_then(|v| v.text()), Some("34"));
    Ok(())
}

#[rstest::rstest]
fn revision_recognition_respects_body_metadata(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = include_str!("../../../../fixtures/tests/revision_body_anchor.adoc");
    let parsed = assert_streamed_parity(source, mode)?;
    let document = parsed.document();
    assert_eq!(document.references().contains("r1"), mode == Draft);
    assert_eq!(
        document.attributes().contains("revnumber"),
        mode == Asciidoctor
    );
    let table = "= Doc\nJane Doe\n[cols=\"1,2\"]\n|===\n|a |b\n|===";
    let parsed = assert_streamed_parity(table, mode)?;
    assert_eq!(
        parsed.document().attributes().contains("revnumber"),
        mode == Asciidoctor
    );
    Ok(())
}

#[rstest::rstest]
#[case("Today: released", None, Some("Today"), Some("released"))]
#[case(" ,:Released", None, None, Some("Released"))]
#[case(",:Released", None, Some(","), Some("Released"))]
#[case("vnext", Some("next"), None, None)]
#[case(
    "v1, \u{a0}May\u{a0}: \u{a0}Ready\u{a0}",
    Some("1"),
    Some("\u{a0}May\u{a0}"),
    Some("\u{a0}Ready\u{a0}")
)]
#[case("v1.0, 2020\u{a0}", Some("1.0"), Some("2020\u{a0}"), None)]
#[case("v1, {revnumber}: {revdate}", Some("1"), Some("1"), Some("1"))]
#[case("{release}", Some("2.0"), None, None)]
#[case("{release},:a, b", Some("v2.0,:a"), Some("b"), None)]
#[case("{release}: tested", Some("2.0"), None, Some("tested"))]
#[case("{rc}, Today", Some("v1.0-rc.2, Today: ready"), Some("Today"), None)]
#[case("{rc}, {release}", Some("v1.0-rc.2, Today: ready"), Some("v2.0"), None)]
#[case("{rc}", Some("1.0-rc.2"), Some("Today"), Some("ready"))]
#[case("{calendar}: sent", None, Some("2025.02.01, 12:30"), Some("sent"))]
#[case("{stamp}: sent", None, Some("1, July 2025 10:00"), Some("sent"))]
#[case("{release}, Today", Some("v2.0"), Some("Today"), None)]
#[case("{release} beta, Today", Some("v2.0 beta"), Some("Today"), None)]
#[case("Release, 2025", Some(""), Some("2025"), None)]
#[case("v{version}", Some("v1.2"), None, None)]
#[case("v1.0-rc.2: tested", Some("1.0-rc.2"), None, Some("tested"))]
#[case("2025-01-01 10:00", None, Some("2025-01-01 10"), Some("00"))]
#[case("Version 2.3,: tested", None, Some("Version 2.3"), Some("tested"))]
#[case("1.2: testing, docs", Some("1.2: testing"), Some("docs"), None)]
#[case(
    "v1.2, 2025,: test, docs",
    Some("1.2"),
    Some("2025"),
    Some("test, docs")
)]
fn revision_boundaries_are_decided_before_field_substitution(
    #[case] revision: &str,
    #[case] number: Option<&str>,
    #[case] date: Option<&str>,
    #[case] remark: Option<&str>,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!(
        ":version: v1.2\n:release: v2.0\n:rc: v1.0-rc.2, Today: ready\n:stamp: 1, July 2025 10:00\n:calendar: 2025.02.01, 12:30\n= Doc\nJane Doe\n{revision}\n:after: OK\n\nBody"
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let attrs = parsed.document().attributes();
    for (name, value) in [
        ("revnumber", number),
        ("revdate", date),
        ("revremark", remark),
        ("after", Some("OK")),
    ] {
        assert_eq!(
            attrs.get(name).and_then(|v| v.text()),
            value,
            "{name} in {revision}"
        );
    }
    Ok(())
}

#[rstest::rstest]
fn a_date_reference_keeps_its_own_separators(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = include_str!("../../../../fixtures/tests/revision_date_reference.adoc");
    let parsed = assert_streamed_parity(source, mode)?;
    let attrs = parsed.document().attributes();
    assert!(!attrs.contains("revnumber"));
    for key in ["revdate", "published"] {
        assert_eq!(
            attrs.get(key).and_then(|v| v.text()),
            Some("July 1, 2025 10:00")
        );
    }
    assert_eq!(
        attrs.get("revremark").and_then(|v| v.text()),
        Some("Published")
    );
    Ok(())
}

#[rstest::rstest]
#[case("[.role]")]
#[case("[[intro]]")]
#[case("[]")]
#[case(".Phase 1, part 2")]
fn body_metadata_cannot_introduce_a_draft_revision(
    #[case] metadata: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("= Title\n// comment\n{metadata}\nDetail 1, part 2\n");
    let parsed = assert_streamed_parity(&source, mode)?;
    let doc = parsed.document();
    assert_eq!(doc.attributes().contains("author"), mode == Asciidoctor);
    assert_eq!(doc.attributes().contains("revnumber"), mode == Asciidoctor);
    assert_eq!(doc.blocks().count(), usize::from(mode == Draft));
    Ok(())
}

#[rstest::rstest]
fn revision_fields_use_the_effective_number(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = ":revnumber: 7\n= T\nJane Doe\nv1, Day {revnumber}: {revdate}\n:copy: {revremark}\n\nifeval::[\"{revremark}\" == \"Day 7\"]\nSelected\nendif::[]";
    let parsed = assert_streamed_parity(source, mode)?;
    let attrs = parsed.document().attributes();
    for key in ["revdate", "revremark", "copy"] {
        assert_eq!(attrs.get(key).and_then(|v| v.text()), Some("Day 7"));
    }
    assert_eq!(
        parsed.preprocessed_source().contains("Selected"),
        mode == Asciidoctor
    );
    let [warning] = parsed.warnings() else {
        return Err(format!("{:?}", parsed.warnings()).into());
    };
    assert_eq!(
        warning.source_location().map(|loc| loc.location.start.line),
        Some(4)
    );
    Ok(())
}

#[rstest::rstest]
#[case(
    "v2.0:beta, candidate",
    "{tag}, Today: sent",
    "v2.0:beta, candidate",
    "Today",
    "sent"
)]
#[case(
    "v2.0, beta: candidate",
    "{tag}, Today: sent",
    "v2.0, beta: candidate",
    "Today",
    "sent"
)]
#[case("v2, Today: Ready", "  {tag}", "2", "Today", "Ready")]
#[case("v1, Today", "{tag},:Ready", "1", "Today", "Ready")]
#[case("1.2, 2025 10:00", "{tag}", "1.2", "2025 10", "00")]
#[case(
    "v2, Today: Done",
    "{tag}, by {author_2}",
    "2",
    "Today",
    "Done, by Grace Hopper"
)]
#[case(
    "1.2.2026, 2026-01-03 12:00",
    "{tag}",
    "1.2.2026",
    "2026-01-03 12",
    "00"
)]
#[case("Version 2, Today: sent", "{tag}", "2", "Today", "sent")]
#[case("v1, Today", "{tag}: by Jane, Doe", "1", "Today", "by Jane, Doe")]
#[case(
    "v1, Today: déjà \\{name}",
    "{tag}, by {name}",
    "1",
    "Today",
    "déjà {name}, by Zoë"
)]
fn revision_reference_and_authored_suffix(
    #[case] value: &str,
    #[case] line: &str,
    #[case] number: &str,
    #[case] date: &str,
    #[case] remark: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!(":tag: {value}\n:name: Zoë\n= T\nJane Doe; Grace Hopper\n{line}\n\nBody");
    let parsed = assert_streamed_parity(&source, mode)?;
    let attrs = parsed.document().attributes();
    for (name, value) in [
        ("revnumber", number),
        ("revdate", date),
        ("revremark", remark),
    ] {
        assert_eq!(
            attrs.get(name).and_then(|v| v.text()),
            Some(value),
            "{name} in {line}"
        );
    }
    Ok(())
}

#[test]
fn revision_text_cannot_open_a_body_scope() -> TestResult {
    for revision in ["----", "|===", "....", "[source,1,rust]"] {
        let source =
            format!("= Title\nJane Doe\n{revision}\n:ready: yes\n\nifdef::ready[Selected]\n");
        let parsed = assert_streamed_parity(&source, Asciidoctor)?;
        assert!(
            parsed.document().attributes().contains("revdate"),
            "{revision}"
        );
        assert!(
            parsed.preprocessed_source().contains("Selected"),
            "{revision}"
        );
    }
    let source = "= Title\nJane Doe\n[comment,r1,n]\n--\nifdef::revdate[Selected]\n--\n";
    let parsed = assert_streamed_parity(source, Asciidoctor)?;
    assert!(parsed.preprocessed_source().contains("\nSelected\n"));
    Ok(())
}

#[rstest::rstest]
#[case(include_str!("../../../../fixtures/tests/revision_timestamp_reference.adoc"), None, Some("31.12.2025, 12:34"), Some("Published"))]
#[case(include_str!("../../../../fixtures/tests/revision_unset.adoc"), None, Some("2026"), Some("Released in 2026"))]
#[case(include_str!("../../../../fixtures/tests/revision_missing_fields.adoc"), Some("2"), Some(""), Some("By Jane Doe"))]
#[case(include_str!("../../../../fixtures/tests/revision_number_punctuation.adoc"), Some("v2.0, beta: candidate"), Some("January 2025"), None)]
fn revision_source_precedence(
    #[case] source: &str,
    #[case] number: Option<&str>,
    #[case] date: Option<&str>,
    #[case] remark: Option<&str>,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let parsed = assert_streamed_parity(source, mode)?;
    let attrs = parsed.document().attributes();
    for (name, value) in [
        ("revnumber", number),
        ("revdate", date),
        ("revremark", remark),
    ] {
        assert_eq!(attrs.get(name).and_then(|v| v.text()), value, "{name}");
    }
    Ok(())
}

#[rstest::rstest]
#[case("Ada", "lastname")]
#[case("Ada Lovelace; Grace", "lastname_2")]
fn revision_uses_the_same_missing_surname_as_the_reader(
    #[case] author: &str,
    #[case] field: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!(
        "= T\n{author}\n2026: {{{field}}}\n\nifeval::[\"{{revremark}}\" == \"\"]\nEmpty\nendif::[]"
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let attrs = parsed.document().attributes();
    let reference = format!("{{{field}}}");
    assert_eq!(
        attrs.get("revremark").and_then(|v| v.text()),
        Some(reference.as_str())
    );
    assert_eq!(attrs.get(field).and_then(|v| v.text()), Some(""));
    if mode == Asciidoctor {
        assert!(!parsed.preprocessed_source().contains("Empty"));
    }
    Ok(())
}

#[rstest::rstest]
#[case("drop", "By  and {absent}")]
#[case("drop-line", "")]
#[case("skip", "By {missing} and {absent}")]
#[case("warn", "By {missing} and {absent}")]
fn revision_missing_policy_applies_only_to_source(
    #[case] policy: &str,
    #[case] expected: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!(
        ":release: v2, Noël\n:attribute-missing: {policy}\n= T\nJane Doe\n{{release}}: By {{missing}} and \\{{absent}}\n\nBody"
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let attrs = parsed.document().attributes();
    assert_eq!(
        attrs.get("revremark").and_then(|v| v.text()),
        Some(expected)
    );
    if policy == "warn" {
        let [warning] = parsed.warnings() else {
            return Err(format!("{:?}", parsed.warnings()).into());
        };
        assert!(
            matches!(&warning.kind, WarningKind::MissingAttribute { name } if name == "missing")
        );
        let loc = &warning.source_location().ok_or("missing source")?.location;
        assert_eq!(
            (loc.start.line, loc.start.column, loc.end.column),
            (5, 15, 23)
        );
    } else {
        assert_eq!(parsed.warnings(), []);
    }
    Ok(())
}

#[rstest::rstest]
fn revision_preserves_the_spelling_of_typed_attributes(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let builder = Options::builder().with_compatibility_mode(mode);
    for (options, expected) in [
        (builder.clone(), "64"),
        (
            builder.clone().with_attribute("max-include-depth", true),
            "",
        ),
        (
            builder.clone().with_attribute("max-include-depth", "0"),
            "0",
        ),
        (builder.with_attribute("max-include-depth", "004"), "004"),
    ] {
        let parsed = assert_streamed_parity_with(
            "= T\nJane Doe\nv1, {max-include-depth}: {revdate}\n\nBody",
            &options.build()?,
        )?;
        let attrs = parsed.document().attributes();
        for key in ["revdate", "revremark"] {
            assert_eq!(attrs.get(key).and_then(|v| v.text()), Some(expected));
        }
    }
    Ok(())
}

#[rstest::rstest]
fn revision_limit_applies_before_the_next_field(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for (limit, expected) in [("0", ""), ("5", "éé"), ("8", "éééé")] {
        let options = Options::builder()
            .with_compatibility_mode(mode)
            .with_attribute("max-attribute-value-size", limit)
            .build()?;
        let source = "= T\nJane Doe\nv1, ééééé: {revdate}{revdate}X\n\nBody";
        let parsed = assert_streamed_parity_with(source, &options)?;
        let attrs = parsed.document().attributes();
        for name in ["revdate", "revremark"] {
            assert_eq!(
                attrs.get(name).and_then(|v| v.text()),
                Some(expected),
                "{limit} {name}"
            );
        }
    }
    Ok(())
}

#[rstest::rstest]
fn revision_respects_locked_and_soft_unsets(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values(true, false)] locked: bool,
) -> TestResult {
    let builder = Options::builder().with_compatibility_mode(mode);
    let options = if locked {
        builder.with_attribute("revdate", false)
    } else {
        builder.with_default_attribute("revdate", false)
    }
    .build()?;
    let parsed = assert_streamed_parity_with(
        "= T\nJane Doe\n2026: Published\n\nifdef::revdate[Selected]",
        &options,
    )?;
    assert_eq!(parsed.document().attributes().contains("revdate"), !locked);
    assert_eq!(
        parsed.preprocessed_source().contains("Selected"),
        !locked && mode == Asciidoctor
    );
    Ok(())
}

#[rstest::rstest]
fn revision_warning_ends_on_last_character(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("", "\n\nBody")] tail: &str,
) -> TestResult {
    let source = format!(":revdate: custom\n= T\nJane Doe\n2026: Café{tail}");
    let parsed = assert_streamed_parity(&source, mode)?;
    let [warning] = parsed.warnings() else {
        return Err(format!("{:?}", parsed.warnings()).into());
    };
    let loc = &warning.source_location().ok_or("missing source")?.location;
    assert_eq!((loc.start.line, loc.end.line, loc.end.column), (4, 4, 10));
    Ok(())
}

#[rstest::rstest]
fn secure_revision_fields_are_limited_individually(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let options = Options::builder()
        .with_compatibility_mode(mode)
        .with_safe_mode(SafeMode::Secure)
        .build()?;
    let number = "1".repeat(4095);
    let source =
        format!("= Doc\nJane Doe\nv{number}é, {{revnumber}}{{revnumber}}: {{revdate}}x\n\nBody");
    let parsed = assert_streamed_parity_with(&source, &options)?;
    for (name, len) in [("revnumber", 4095), ("revdate", 4096), ("revremark", 4096)] {
        assert_eq!(
            parsed
                .document()
                .attributes()
                .get(name)
                .and_then(|v| v.text())
                .map(str::len),
            Some(len),
            "{name}"
        );
    }
    Ok(())
}
