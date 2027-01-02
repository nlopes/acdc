use acdc_parser::{
    CompatibilityMode::{self, Asciidoctor, Draft},
    WarningKind,
    ast::{InlineKind, InlineRef},
};

use super::{TestResult, assert_streamed_parity};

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
#[case("Ada", "lastname")]
#[case("Ada Lovelace; Grace", "lastname_2")]
fn revision_uses_the_same_missing_surname_as_the_reader(
    #[case] author: &str,
    #[case] field: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!(
        "= T\n{author}\n:revremark: {{{field}}}\n\nifeval::[\"{{revremark}}\" == \"\"]\nEmpty\nendif::[]"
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
