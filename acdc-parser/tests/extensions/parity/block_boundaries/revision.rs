use acdc_parser::{
    CompatibilityMode::{self, Asciidoctor, Draft},
    Options, SafeMode, Substitution, WarningKind,
    ast::{InlineKind, InlineRef},
};

use super::{super::assert_streamed_parity_with, TestResult, assert_streamed_parity};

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
         = Doc\nJane Doe\n:revremark: {value}\n\n{reference}"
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
fn formatted_revision_uses_the_resolved_anchor_id(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("alias", "revremark")] name: &str,
    #[values("guide", "user_guide", "été")] id: &str,
) -> TestResult {
    let value = "[[key-{id}]] <<{id},Read>> xref:{id}[Read]";
    let source = format!(
        ":id: pass:q[{id}]\n:alias: {value}\n= Doc\nJane Doe\n:revremark: {value}\n\n\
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
        ":name: pass:q[guide]\n= Doc\nJane\n:revremark: {{name}}\n\n\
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
fn formatted_revision_never_links_the_tail_of_a_recipient(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("empty", "revremark")] reference: &str,
) -> TestResult {
    let source = format!(
        ":empty: pass:q[]\n:host: pass:q[example.org]\n= Doc\nJane\n:revremark: {{empty}}\n\n\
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
    let source = ":id: pass:q[_guide_]\n= Doc\nJane Doe\n:revremark: [[1{id}]] [[a {id}]]\n\nSee {revremark} here.";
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
         = Doc\nJane Doe\n:revremark: {{fmt}}\n\n{{revremark}}"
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
fn formatted_revision_expands_the_mail_target_without_reparsing_arguments(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("m,a", "q,m,a")] profile: &str,
) -> TestResult {
    let source = format!(
        ":name: first\n:domain: example.org\n:fmt: pass:{profile}[\
         mailto:{{name}}@{{domain}}[Go,{{name}},{{domain}}] \
         mailto:info@example.org?subject={{name}}[Subject]]\n\
         :name: later\n:domain: later.org\n= Doc\nJane Doe\n:revremark: {{fmt}}\n\n\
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
fn formatted_revision_distinguishes_character_references_from_passthroughs(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = ":fmt: pass:q[_ok_]\n:literal: pass:[&copy;]\n:alias: {fmt} {amp}lt; {literal} {amp}#169;\n= T\nJane Doe\n:revremark: {alias}\n\n{revremark}";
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
