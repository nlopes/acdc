use acdc_parser::{
    CompatibilityMode, FormatKind, Options, PassthroughKind, SafeMode, Substitution,
    ast::{BlockKind, ContentRef, DocumentRef, InlineKind, InlineRef},
    parse, parse_file, parse_inline,
};

type Error = Box<dyn std::error::Error>;

fn shared<T: Send + Sync>(_: T) {}

fn paragraph(document: DocumentRef<'_>) -> Result<ContentRef<'_>, Error> {
    document
        .blocks()
        .find_map(|block| {
            if let BlockKind::Paragraph(paragraph) = block.kind() {
                Some(paragraph.content())
            } else {
                None
            }
        })
        .ok_or_else(|| "paragraph".into())
}

#[rstest::rstest]
fn text_reads_keep_escapes_and_character_reference_identity(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let source = ":value: expanded\n\né \\^literal^ &amp; &#169; &#x3c;\n\n{value}\n";
    let parsed = parse(
        source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let before = serde_json::to_value(parsed.document())?;
    let mut text = String::new();
    let mut escaped = false;
    for inline in paragraph(parsed.document())?.inlines() {
        if let InlineKind::Plain(plain) = inline.kind() {
            shared(plain);
            text.push_str(plain.text());
            if plain.is_escaped() {
                assert!(plain.text().contains('^'));
                escaped = true;
            }
        } else if let InlineKind::CharacterReference(reference) = inline.kind() {
            shared(reference);
            text.push_str(&reference.kind().to_string());
        } else {
            return Err("expected text or a character reference".into());
        }
    }
    assert_eq!(text, "é ^literal^ &amp; &#169; &#60;");
    assert!(escaped);
    let BlockKind::Paragraph(expanded) = parsed
        .document()
        .blocks()
        .nth(1)
        .ok_or("expanded paragraph")?
        .kind()
    else {
        return Err("expanded paragraph".into());
    };
    let inline = expanded.content().inlines().next().ok_or("expanded text")?;
    let InlineKind::Plain(plain) = inline.kind() else {
        return Err("expanded text".into());
    };
    assert_eq!(plain.text(), "expanded");
    assert_eq!(
        source.get(plain.location().absolute_start()..=plain.location().absolute_end()),
        Some("{value}")
    );
    assert_eq!(serde_json::to_value(parsed.document())?, before);
    Ok(())
}

#[rstest::rstest]
#[case("+<é> *raw*+", vec![Substitution::SpecialChars])]
#[case("++<é> *raw*++", vec![Substitution::SpecialChars])]
#[case("+++<é> *raw*+++", vec![])]
#[case("pass:[<é> *raw*]", vec![])]
#[case("pass:c[<é> *raw*]", vec![Substitution::SpecialChars])]
fn document_passthroughs_expose_lowered_text_and_remaining_substitutions(
    #[case] source: &str,
    #[case] substitutions: Vec<Substitution>,
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let parsed = parse(
        source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let before = serde_json::to_value(parsed.document())?;
    let nodes = paragraph(parsed.document())?.inlines().collect::<Vec<_>>();
    let [inline] = nodes.as_slice() else {
        return Err(format!("expected one raw node: {nodes:?}").into());
    };
    let InlineKind::Raw(raw) = inline.kind() else {
        return Err("expected lowered passthrough".into());
    };
    shared(raw);
    shared(raw.substitutions());
    assert_eq!(raw.text(), "<é> *raw*");
    assert_eq!(raw.substitutions().collect::<Vec<_>>(), substitutions);
    let part = raw.text_part();
    shared(part);
    shared(part.substitutions());
    assert_eq!(part.text(), "<é> *raw*");
    assert_eq!(part.substitutions().collect::<Vec<_>>(), substitutions);
    assert_eq!(
        source.get(raw.location().absolute_start()..=raw.location().absolute_end()),
        Some("<é> *raw*")
    );
    assert_eq!(serde_json::to_value(parsed.document())?, before);
    Ok(())
}

#[rstest::rstest]
fn document_passthrough_substitutions_can_produce_structure(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let source = "pass:q[*bold*]";
    let parsed = parse(
        source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let inline = paragraph(parsed.document())?
        .inlines()
        .next()
        .ok_or("bold")?;
    let InlineKind::Formatted(bold) = inline.kind() else {
        return Err("expected parsed bold content, not a pass macro".into());
    };
    assert_eq!(bold.kind(), FormatKind::Bold);
    assert_eq!(
        source.get(bold.location().absolute_start()..=bold.location().absolute_end()),
        Some("*bold*")
    );
    assert_eq!(bold.content().inlines().count(), 1);
    Ok(())
}

#[rstest::rstest]
fn retained_pass_reads_preserve_content_and_empty_values(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let source = r"pass:m[pass:q[*bold*\] pass:[\]]";
    let parsed = parse_inline(
        source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let inlines = parsed
        .content()
        .inlines()
        .map(InlineRef::kind)
        .collect::<Vec<_>>();
    let [
        InlineKind::Passthrough(pass),
        _,
        InlineKind::Passthrough(empty),
    ] = inlines.as_slice()
    else {
        return Err("expected retained pass macros".into());
    };
    shared(*pass);
    shared(pass.substitutions());
    assert_eq!(pass.text(), Some("*bold*"));
    assert_eq!(pass.kind(), PassthroughKind::Macro);
    assert_eq!(
        pass.substitutions().collect::<Vec<_>>(),
        [Substitution::Quotes]
    );
    assert_eq!(
        source.get(pass.location().absolute_start()..=pass.location().absolute_end()),
        Some(r"pass:q[*bold*\]")
    );
    assert_eq!(empty.text(), Some(""));
    assert!(empty.substitutions().next().is_none());
    let serialized = serde_json::to_value(parsed.content())?;
    let pass_json = serialized.get(0).ok_or("pass JSON")?;
    let empty_json = serialized.get(2).ok_or("empty pass JSON")?;
    assert_eq!(pass_json.get("name"), Some(&serde_json::json!("pass")));
    assert_eq!(pass_json.get("text"), Some(&serde_json::json!("*bold*")));
    assert_eq!(
        pass_json.get("substitutions"),
        Some(&serde_json::to_value([Substitution::Quotes])?)
    );
    assert_eq!(empty_json.get("text"), Some(&serde_json::json!("")));
    Ok(())
}

#[rstest::rstest]
fn typography_and_breaks_keep_semantic_kinds_and_authored_locations(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let source = "é \"`double`\" '`single`' `' +\nnext";
    let parsed = parse(
        source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let mut spans = Vec::new();
    for inline in paragraph(parsed.document())?.inlines() {
        if let InlineKind::Formatted(span) = inline.kind()
            && span.kind() == FormatKind::DoubleQuoted
        {
            assert_eq!(span.content().inlines().count(), 1);
            spans.push("\"`double`\"");
        } else if let InlineKind::Formatted(span) = inline.kind()
            && span.kind() == FormatKind::SingleQuoted
        {
            assert_eq!(span.content().inlines().count(), 1);
            spans.push("'`single`'");
        } else if let InlineKind::StandaloneCurvedApostrophe(marker) = inline.kind() {
            shared(marker);
            spans.push("`'");
        } else if let InlineKind::LineBreak(marker) = inline.kind() {
            shared(marker);
            spans.push(" +");
        } else {
            assert!(matches!(inline.kind(), InlineKind::Plain(_)));
            continue;
        }
        assert_eq!(
            source.get(inline.location().absolute_start()..=inline.location().absolute_end()),
            spans.last().copied()
        );
    }
    assert_eq!(spans.len(), 4);
    Ok(())
}

#[test]
fn text_kinds_keep_distinct_text_policies_and_ordered_substitutions() -> Result<(), Error> {
    let parsed = parse(
        "\\^x^ pass:c,r[*x*]\n\n----\n  *x*\n----\n",
        &Options::default(),
    )?;
    let mut blocks = parsed.document().blocks();
    let BlockKind::Paragraph(paragraph) = blocks.next().ok_or("paragraph")?.kind() else {
        return Err("paragraph".into());
    };
    let mut escaped = None;
    let mut raw = None;
    for inline in paragraph.content().inlines() {
        let kind = inline.kind();
        if let InlineKind::Plain(plain) = kind
            && plain.is_escaped()
        {
            escaped = Some(plain);
        } else if let InlineKind::Raw(node) = kind {
            raw = Some(node);
        }
    }
    let (escaped, raw) = (escaped.ok_or("escaped text")?, raw.ok_or("raw text")?);
    assert!(escaped.text().contains('^'));
    assert_eq!(raw.text(), "*x*");
    let ordered = [Substitution::SpecialChars, Substitution::Replacements];
    let part_substitutions = {
        let part = raw.text_part();
        assert_eq!(part.text(), "*x*");
        part.substitutions()
    };
    assert_eq!(part_substitutions.collect::<Vec<_>>(), ordered);
    let substitutions = {
        let read = raw;
        read.substitutions()
    };
    assert_eq!(substitutions.collect::<Vec<_>>(), ordered);
    let BlockKind::DelimitedListing(listing) = blocks.next().ok_or("listing")?.kind() else {
        return Err("listing".into());
    };
    let InlineKind::Verbatim(verbatim) =
        listing.content().inlines().next().ok_or("verbatim")?.kind()
    else {
        return Err("verbatim".into());
    };
    assert_eq!(verbatim.text(), "  *x*");
    Ok(())
}

#[rstest::rstest]
fn text_reads_preserve_includes_table_cells_and_listing_whitespace(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let directory = tempfile::tempdir()?;
    let main = directory.path().join("main.adoc");
    let include = directory.path().join("text.adoc");
    std::fs::write(
        &main,
        "include::text.adoc[]\n\n[cols=a]\n|===\n|é +<cell>+\n|===\n\n----\n  <literal> *code*\n----\n",
    )?;
    std::fs::write(&include, "é +<included>+\n")?;
    let parsed = parse_file(
        &main,
        &Options::builder()
            .with_compatibility_mode(mode)
            .with_safe_mode(SafeMode::Unsafe)
            .build()?,
    )?;
    let before = serde_json::to_value(parsed.document())?;
    let raw = paragraph(parsed.document())?
        .inlines()
        .find_map(|inline| {
            if let InlineKind::Raw(raw) = inline.kind() {
                Some(raw)
            } else {
                None
            }
        })
        .ok_or("included raw text")?;
    assert_eq!(raw.text(), "<included>");
    let location = parsed.resolve_location(raw.location());
    assert_eq!(location.file, Some(include));
    assert_eq!(location.location.start.column, 4);
    let mut blocks = parsed.document().blocks().skip(1);
    let BlockKind::DelimitedTable(table) = blocks.next().ok_or("table")?.kind() else {
        return Err("table".into());
    };
    let cell = table
        .rows()
        .next()
        .ok_or("row")?
        .cells()
        .next()
        .ok_or("cell")?;
    let BlockKind::Paragraph(paragraph) = cell.blocks().next().ok_or("cell paragraph")?.kind()
    else {
        return Err("cell paragraph".into());
    };
    let raw = paragraph
        .content()
        .inlines()
        .find_map(|inline| {
            if let InlineKind::Raw(raw) = inline.kind() {
                Some(raw)
            } else {
                None
            }
        })
        .ok_or("cell raw text")?;
    assert_eq!(raw.text(), "<cell>");
    assert_eq!(parsed.resolve_location(raw.location()).file, Some(main));
    let BlockKind::DelimitedListing(listing) = blocks.next().ok_or("listing")?.kind() else {
        return Err("listing".into());
    };
    let text = listing
        .content()
        .inlines()
        .map(|inline| {
            if let InlineKind::Verbatim(text) = inline.kind() {
                Ok(text.text())
            } else {
                Err("verbatim text")
            }
        })
        .collect::<Result<String, _>>()?;
    assert_eq!(text, "  <literal> *code*");
    assert_eq!(serde_json::to_value(parsed.document())?, before);
    Ok(())
}
