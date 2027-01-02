use std::{cell::Cell, mem::discriminant};

use crate::{CompatibilityMode, Error, FormatKind, InlineNode, Options, parse, parse_inline};

#[test]
fn ordinary_runs_preserve_inline_constructs_and_locations() -> Result<(), Error> {
    // Cross the email lookahead window and switch between ASCII and Unicode
    // runs before each construct. Compare against the same construct alone.
    let prefix = "alpha beta gamma delta Élan 123; ".repeat(70);
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder()
            .with_compatibility_mode(mode)
            .with_attribute("experimental", "")
            .build()?;
        for syntax in [
            "anchor:here[]",
            "image:photo.png[Photo]",
            "icon:heart[]",
            "footnote:[A note]",
            "xref:there[There]",
            "link:page.html[Page]",
            "mailto:person@example.com[Mail]",
            "https://example.com[Site]",
            "http://example.com",
            "ftp://example.com/file",
            "irc://example.com/channel",
            "person@example.com",
            "\"Jane Doe\"@example.com",
            "_name@example.com",
            "%name@example.com",
            "+name@example.com",
            "<mailto:person@example.com>",
            "kbd:[Ctrl+C]",
            "btn:[Save]",
            "menu:File[Open]",
            "stem:[x]",
            "asciimath:[x]",
            "latexmath:[x]",
            "indexterm:[index]",
            "indexterm2:[index]",
            "*bold*",
            "`code`",
        ] {
            let standalone = parse_inline(syntax, &options)?;
            let input = format!("{prefix}{syntax} trailing text");
            let parsed = parse_inline(&input, &options)?;
            let is_construct = |node: &&InlineNode<'_>| !matches!(node, InlineNode::Plain(_));
            let expected = standalone
                .inlines()
                .iter()
                .find(is_construct)
                .expect(syntax);
            let actual = parsed.inlines().iter().find(is_construct).expect(syntax);
            assert_eq!(
                discriminant(actual),
                discriminant(expected),
                "{syntax} ({mode:?})"
            );
            assert_eq!(
                actual.location().absolute_start,
                prefix.len() + expected.location().absolute_start,
                "{syntax} ({mode:?})"
            );
            assert_eq!(
                actual.location().absolute_end,
                prefix.len() + expected.location().absolute_end,
                "{syntax} ({mode:?})"
            );
        }
    }
    Ok(())
}

#[rstest::rstest]
fn pass_prefix_in_link_targets(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let options = Options::builder()
        .with_compatibility_mode(mode)
        .with_attribute("host", "example.org")
        .build()?;
    for path in [
        "guide/pass:file.jpg",
        "guide/pass:x@ex.org",
        "guide/pass:résumé",
        "guide/pass:q,,a",
        "guide/bypass:a-b",
    ] {
        let parsed = parse_inline(&format!("link:{path}[Photo]"), &options)?;
        assert!(
            matches!(parsed.inlines(), [InlineNode::Link(link)]
            if link.target.to_string() == path
            && matches!(link.text.inlines(), [InlineNode::Plain(label)] if label.content == "Photo")),
            "{path}: {:?}",
            parsed.inlines()
        );
    }
    let url = parse_inline("link:https://{host}/pass:file.jpg[Photo]", &options)?;
    assert!(matches!(url.inlines(), [InlineNode::Link(link)]
        if link.target.to_string() == "https://example.org/pass:file.jpg"));
    let xref = parse_inline("xref:docs/pass:file.adoc[Read]", &options)?;
    assert!(matches!(xref.inlines(), [InlineNode::CrossReference(x)]
        if x.target == "docs/pass:file.adoc"));

    for names in ["", "q", "q,a"] {
        let parsed = parse_inline(&format!("link:guide/pass:{names}[Photo]"), &options)?;
        assert!(
            matches!(parsed.inlines(), [InlineNode::Plain(prefix), InlineNode::Raw(value)]
            if prefix.content == "link:guide/" && value.content == "Photo")
        );
    }
    Ok(())
}

#[test]
fn punctuation_email_starts_keep_existing_plain_text_boundaries() -> Result<(), Error> {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        for punctuation in [".", "-"] {
            for prefix in ["", "ordinary "] {
                let input = format!("{prefix}{punctuation}name@example.com");
                let parsed = parse_inline(&input, &options)?;
                let node = parsed.inlines().last().expect("an email node");
                assert!(matches!(node, InlineNode::Autolink(_)));
                // In an existing plain-text run, punctuation belongs to that
                // run. At the start of input it can belong to the email instead.
                let start = if prefix.is_empty() {
                    0
                } else {
                    prefix.len() + 1
                };
                assert_eq!(node.location().absolute_start, start);
                assert_eq!(node.location().absolute_end, input.len() - 1);
            }
        }
    }
    Ok(())
}

#[test]
fn formatting_runs_preserve_nested_links_and_closing_boundaries() -> Result<(), Error> {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        for input in [
            "*Élan and 日本語 link:page.html[label *with* markers] tail*",
            "*World http://example.com[label *with* markers] tail*",
            "*World mailto:name@example.com[label *with* markers] tail*",
            "*World xref:there[label *with* markers] tail*",
            "*World <<there,label *with* markers>> tail*",
            "*invalid*closer then a valid closer*",
            "*a closing marker after whitespace * stays inside*",
            "*ordinary links: mailtos: xreferences: httpish: words*",
        ] {
            let parsed = parse_inline(input, &options)?;
            let [InlineNode::Formatted(bold)] = parsed.inlines() else {
                return Err(
                    std::io::Error::other(format!("expected one bold span: {input}")).into(),
                );
            };
            assert_eq!(bold.kind(), FormatKind::Bold);
            assert_eq!(bold.location.absolute_start, 0, "{input} ({mode:?})");
            assert_eq!(
                bold.location.absolute_end,
                input.len() - 1,
                "{input} ({mode:?})"
            );
        }
    }
    Ok(())
}

// Count scans on the parsing thread so other tests cannot affect the result.
thread_local! {
    pub(super) static BRACKET_SCANS: Cell<usize> = const { Cell::new(0) };
    pub(super) static LABEL_BYTES: Cell<usize> = const { Cell::new(0) };
    pub(super) static CLOSING_QUOTE_CHECKS: Cell<usize> = const { Cell::new(0) };
    pub(super) static ROLE_SCANS: Cell<usize> = const { Cell::new(0) };
    pub(super) static LATE_CLOSE_SCANS: Cell<usize> = const { Cell::new(0) };
    pub(super) static ANCHOR_SCANS: Cell<usize> = const { Cell::new(0) };
    pub(super) static TARGET_MARKERS: Cell<usize> = const { Cell::new(0) };
    pub(super) static PATH_SPACES: Cell<usize> = const { Cell::new(0) };
    pub(super) static URL_TARGET_BYTES: Cell<usize> = const { Cell::new(0) };
    pub(super) static MAIL_PATH_BYTES: Cell<usize> = const { Cell::new(0) };
}

#[rstest::rstest]
fn unfinished_xrefs_and_footnotes_reuse_failed_label_searches(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values("xref:doc.adoc[", "footnote:[")] open: &str,
    #[values("", r"\] ", "icon:star[] ", "link:page[Go] ")] child: &str,
) -> Result<(), Error> {
    const COUNT: usize = 96;
    let input = format!("See {open}open {child}now. ").repeat(COUNT);
    let options = Options::builder().with_compatibility_mode(mode).build()?;
    LABEL_BYTES.set(0);
    let parsed = parse_inline(&input, &options)?;
    let bytes = LABEL_BYTES.get();
    let children = parsed
        .inlines()
        .iter()
        .filter(|node| matches!(node, InlineNode::Icon(_) | InlineNode::Link(_)))
        .count();
    let has_child = child.contains('[');
    assert_eq!(children, COUNT * usize::from(has_child));
    assert!(
        (COUNT..=input.len() * 12).contains(&bytes),
        "{bytes} bytes for a {} byte input",
        input.len()
    );
    Ok(())
}

#[rstest::rstest]
#[case("D", "alone")]
#[case("one *bold*", "alone")]
#[case("D", "link:doc[~text~]")]
#[case("D", "~~text~~")]
fn rejected_quote_closers_do_not_rescan_the_paragraph(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values("*", "_", "#", "`")] marker: &str,
    #[case] value: &str,
    #[case] tail: &str,
    #[values("attributes,quotes,macros", "attributes,macros,quotes")] order: &str,
) -> Result<(), Error> {
    const COUNT: usize = 96;
    let tail = tail.replace('~', marker);
    let text = format!("See {marker}word{marker}{{v}} now {tail}. ").repeat(COUNT);
    let source = format!(":v: pass:q[{value}]\n\n[subs=\"{order}\"]\n{text}\n\nTail.");
    let options = Options::builder().with_compatibility_mode(mode).build()?;
    CLOSING_QUOTE_CHECKS.set(0);
    let parsed = parse(&source, &options)?;
    let checks = CLOSING_QUOTE_CHECKS.get();
    assert_eq!(parsed.warnings(), []);
    assert!(
        (COUNT..=24 * COUNT).contains(&checks),
        "{checks} checks for {COUNT} references"
    );
    Ok(())
}

#[rstest::rstest]
#[case(r"link:page[icon:flag[Label\]]", 1, 0)]
#[case(r"link:page[icon:flag[Label\]] and link:next[OK]", 1, 1)]
#[case(r"link:a:b[icon:flag[Label\]]", 1, 0)]
#[case(r"https://ex.org[icon:flag[Label\]]", 1, 0)]
#[case(r"mailto:x@example.org[icon:flag[Label\]]", 1, 0)]
#[case(r"anchor:here[icon:flag[Label\]]", 1, 0)]
#[case("anchor:here[link:next[OK]", 0, 1)]
#[case("link:page[icon:flag[Label]", 1, 0)]
#[case("link:page[foo[bar]", 0, 0)]
#[case(r"link:page[icon:flag[Label\]]]", 0, 1)]
fn incomplete_outer_labels_bound_the_search_after_nested_macros(
    #[case] label: &str,
    #[case] icons: usize,
    #[case] links: usize,
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    const COUNT: usize = 128;
    let input = format!("See {label} now. ").repeat(COUNT);
    let options = Options::builder().with_compatibility_mode(mode).build()?;
    LABEL_BYTES.set(0);
    let parsed = parse_inline(&input, &options)?;
    let bytes = LABEL_BYTES.get();
    let nodes = parsed.inlines();
    assert_eq!(
        nodes
            .iter()
            .filter(|n| matches!(n, InlineNode::Icon(_)))
            .count(),
        COUNT * icons
    );
    assert_eq!(
        nodes
            .iter()
            .filter(|n| matches!(n, InlineNode::Link(_)))
            .count(),
        COUNT * links
    );
    assert!(
        bytes <= input.len() * 8,
        "{bytes} bytes for a {} byte input",
        input.len()
    );
    Ok(())
}

#[rstest::rstest]
fn incomplete_spaced_targets_share_the_label_search(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values(
        r"\image:logo and ",
        r"\icon:flag and ",
        r"\xref:page and ",
        r"\link:page and ",
        r"\mailto:user and ",
        r"\image:{v} and ",
        r"\link:{v} and ",
        r"\mailto:{v} and ",
        r"\xref:{v} and ",
        "image:{v} and "
    )]
    part: &str,
) -> Result<(), Error> {
    const COUNT: usize = 64;
    let options = Options::builder().with_compatibility_mode(mode).build()?;
    for tail in [
        "",
        "[",
        " [X]",
        "link:page[Go]",
        "{v}[Logo]",
        "{v}[",
        "stem:[x]",
        "{v} and stem:[x]",
    ] {
        let input = format!(
            ":v: pass:q[logo]\n\nSee {{v}} {}{tail}\n\nTail.",
            part.repeat(COUNT)
        );
        PATH_SPACES.set(0);
        let _ = parse(&input, &options)?;
        let spaces = PATH_SPACES.get();
        assert!(
            spaces <= COUNT * 20,
            "{spaces} path spaces for {part:?} with {tail:?} ({mode:?})"
        );
    }
    Ok(())
}

#[rstest::rstest]
#[case("foo [Bad]", "[Logo]")]
#[case("ends ", "[Logo]")]
#[case("logo", "[[key,Hi]]")]
#[case("logo", "[.red]__word__")]
#[case("logo", "[.red]++word++")]
fn rejected_escaped_targets_share_the_path_scan(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values(
        r"\image:logo and ",
        r"\icon:flag and ",
        r"\xref:page and ",
        r"\image:{part} and "
    )]
    prefix: &str,
    #[case] tail: &str,
    #[case] label: &str,
) -> Result<(), Error> {
    const COUNT: usize = 64;
    let options = Options::builder().with_compatibility_mode(mode).build()?;
    let input = format!(
        ":part: pass:q[logo]\n:v: pass:q[{tail}]\n\nSee {}{{v}}{label}\n\nTail.",
        prefix.repeat(COUNT)
    );
    PATH_SPACES.set(0);
    let _ = parse(&input, &options)?;
    let spaces = PATH_SPACES.get();
    assert!(
        spaces <= COUNT * 20,
        "{spaces} path spaces for {prefix:?} with {tail:?} and {label:?} ({mode:?})"
    );
    Ok(())
}

#[rstest::rstest]
#[case("https://docs.org/logo.png", "foo [Bad]", "[Label]")]
#[case("https://docs.org/logo.png", "*here*", "[Label]")]
#[case("https://docs.org/logo.png", "logo", "[.red]__word__")]
#[case("https://docs.org", "logo", "[Label]")]
#[case("https://bad host/photo", "logo", "[Label]")]
#[case(":bad", "*here*", "[Label]")]
#[case(":bad", "logo", "[Label]")]
#[case(" leading", "*here*", "[Label]")]
#[case("logo", "folder", "[Label]")]
fn rejected_media_urls_share_the_target_scan(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values("image:", r"\image:")] prefix: &str,
    #[case] site: &str,
    #[case] tail: &str,
    #[case] label: &str,
) -> Result<(), Error> {
    const COUNT: usize = 64;
    let options = Options::builder().with_compatibility_mode(mode).build()?;
    let input = format!(
        ":site: pass:q[{site}]\n:t: pass:q[{tail}]\n\nSee {}{{t}}{label}\n\nTail.",
        format!("{prefix}{{site}} and ").repeat(COUNT)
    );
    PATH_SPACES.set(0);
    TARGET_MARKERS.set(0);
    let _ = parse(&input, &options)?;
    for (count, unit) in [
        (PATH_SPACES.get(), "spaces"),
        (TARGET_MARKERS.get(), "markers"),
    ] {
        assert!(
            count <= COUNT * 20,
            "{count} {unit} for {prefix}{site} with {tail}{label} ({mode:?})"
        );
    }
    Ok(())
}

#[rstest::rstest]
fn unclosed_angle_urls_reuse_failed_label_searches(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values("docs.org", "pass:q[docs.org]")] host: &str,
) -> Result<(), Error> {
    const COUNT: usize = 96;
    let options = Options::builder().with_compatibility_mode(mode).build()?;
    let text = "<https://{site}[".repeat(COUNT);
    let input = format!(":site: {host}\n\nSee {text}link:doc[Next].");
    LABEL_BYTES.set(0);
    let parsed = parse(&input, &options)?;
    let bytes = LABEL_BYTES.get();
    assert_eq!(parsed.warnings(), []);
    assert!(
        (COUNT..=input.len() * 12).contains(&bytes),
        "{bytes} label bytes for a {} byte input",
        input.len()
    );
    Ok(())
}

#[rstest::rstest]
fn unfinished_links_stop_scanning_at_the_following_span(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values("", "[Open ")] tail: &str,
) -> Result<(), Error> {
    const COUNT: usize = 96;
    let options = Options::builder().with_compatibility_mode(mode).build()?;
    let text = format!("link:https://{{site}}__now__{tail}").repeat(COUNT);
    let input = format!(":site: pass:q[docs.org]\n\nSee {text} now.");
    URL_TARGET_BYTES.set(0);
    let parsed = parse(&input, &options)?;
    let bytes = URL_TARGET_BYTES.get();
    assert_eq!(parsed.warnings(), []);
    assert!(
        (COUNT..=input.len() * 8).contains(&bytes),
        "{bytes} URL bytes for a {} byte input",
        input.len()
    );
    Ok(())
}

#[test]
fn incomplete_mailto_prefixes_share_the_failed_label_search() -> Result<(), Error> {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        for tail in ["", "[", " [Write]"] {
            let input = format!(
                ":tag: [INFO]\n\n[subs=\"macros,attributes\"]\nSee {}{{tag}}{tail}",
                "mailto:".repeat(128)
            );
            MAIL_PATH_BYTES.set(0);
            let _ = parse(&input, &options)?;
            let bytes = MAIL_PATH_BYTES.get();
            assert!(
                bytes <= input.len() * 4,
                "{bytes} bytes with {tail:?} ({mode:?})"
            );
        }
    }
    Ok(())
}

#[test]
fn incomplete_anchor_labels_share_the_search_for_double_brackets() -> Result<(), Error> {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        for tail in ["", "]]", "]] and [[other,more]]"] {
            let input = format!("{}{tail}", r"\mailto:u@example.org[[k,text] ".repeat(128));
            ANCHOR_SCANS.set(0);
            let _ = parse(&input, &options)?;
            let scans = ANCHOR_SCANS.get();
            assert!(
                (1..=4).contains(&scans),
                "{scans} searches with {tail:?} ({mode:?})"
            );
        }
    }
    Ok(())
}

#[test]
fn expanded_closing_brackets_do_not_rescan_the_paragraph() -> Result<(), Error> {
    const COUNT: usize = 64;
    for (subs, value, body) in [
        (
            "quotes,attributes,macros",
            "pass:q[doc.html[Read]]",
            "See link:{revremark}. ",
        ),
        (
            "quotes,attributes,macros",
            "]",
            "See [Read{revremark}more. ",
        ),
        (
            "macros,attributes",
            "]",
            "See mailto:a@b.org[Read{revremark}more. ",
        ),
        ("macros,attributes", "]", "See link:a[Read{revremark}more. "),
    ] {
        for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
            let options = Options::builder().with_compatibility_mode(mode).build()?;
            for tail in ["", "last]", "last]__open", "last]__ok__"] {
                let input = format!(
                    ":v: {value}\n= Title\nJane\nv1, D: {{v}}\n\n[subs=\"{subs}\"]\n{}{tail}",
                    body.repeat(COUNT)
                );
                LATE_CLOSE_SCANS.set(0);
                let _ = parse(&input, &options)?;
                let scans = LATE_CLOSE_SCANS.get();
                assert!(
                    scans <= COUNT * 4,
                    "{scans} scans for {COUNT} copies of {body} with {tail:?} ({mode:?})"
                );
            }
        }
    }
    Ok(())
}

#[test]
fn expanded_closing_brackets_cannot_finish_an_earlier_attribute_list() -> Result<(), Error> {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        for tail in ["", " and link:x[etc]"] {
            let input = format!(
                ":c: ]\n= T\nJane\nv1, D: {{c}}\n\n[subs=\"quotes,attributes,macros\"]\n\
                 See [#key{{revremark}}++lit++{tail}."
            );
            let parsed = parse(&input, &options)?;
            assert!(!parsed.document().references().contains("key"), "{input}");
        }
    }
    Ok(())
}

#[test]
fn unclosed_brackets_skip_link_and_role_scans() -> Result<(), Error> {
    for opener in ["https://example.org[", "link:https://example.org[", "[a "] {
        BRACKET_SCANS.set(0);
        ROLE_SCANS.set(0);
        let _ = parse(&opener.repeat(32), &Options::default())?;
        assert_eq!(BRACKET_SCANS.get(), 0, "{opener}");
        assert_eq!(ROLE_SCANS.get(), 0, "{opener}");
    }
    Ok(())
}

#[test]
fn unclosed_brackets_with_one_close_scan_each_opener_at_most_once() -> Result<(), Error> {
    // One trailing ] defeats the lookahead. Without memoization, each URL
    // scans the remaining unmatched brackets again (#626).
    const COUNT: usize = 32;
    let input = format!("{}]", "https://example.org[".repeat(COUNT));
    BRACKET_SCANS.set(0);
    let _ = parse(&input, &Options::default())?;
    let scans = BRACKET_SCANS.get();
    assert!(scans <= COUNT, "{scans} scans for {COUNT} openers");
    Ok(())
}
