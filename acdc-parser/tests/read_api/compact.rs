use acdc_parser::{
    CompatibilityMode, Options, ParseResult, SafeMode,
    ast::{BlockKind, DocumentRef, InlineKind, InlineRef, StructuralRef},
    extensions::{BlockBuilder, BlockStyle, RawBlockContext, RawBlockInput, Registry},
    parse, parse_file,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn compare(before: DocumentRef<'_>, after: DocumentRef<'_>) -> TestResult {
    assert_eq!(serde_json::to_vec(&before)?, serde_json::to_vec(&after)?);
    for kind in [
        acdc_parser::CaptionKind::Example,
        acdc_parser::CaptionKind::Figure,
        acdc_parser::CaptionKind::Table,
        acdc_parser::CaptionKind::Listing,
    ] {
        assert_eq!(
            before.highest_caption_number(kind),
            after.highest_caption_number(kind)
        );
    }
    assert_eq!(before.footnotes().count(), after.footnotes().count());
    for (a, b) in before.footnotes().zip(after.footnotes()) {
        assert_eq!(a.id(), b.id());
        assert_eq!(a.number(), b.number());
        assert_eq!(a.location(), b.location());
        assert_eq!(a.content(), b.content());
    }
    assert_eq!(before.toc_entries().len(), after.toc_entries().len());
    for (a, b) in before.toc_entries().rev().zip(after.toc_entries().rev()) {
        assert_eq!(a.id(), b.id());
        assert_eq!(a.level(), b.level());
        assert_eq!(a.kind(), b.kind());
        assert_eq!(a.number(), b.number());
        assert_eq!(a.title(), b.title());
        assert_eq!(a.xreflabel(), b.xreflabel());
        assert_eq!(a.location(), b.location());
        if let Some(target) = after.references().get(b.id()) {
            assert_eq!(target.matches_toc_entry(a), target.matches_toc_entry(b));
        }
    }
    assert_eq!(before.references().len(), after.references().iter().len());
    for (id, b) in after.references().iter() {
        let a = before
            .references()
            .get(id)
            .ok_or("missing original target")?;
        assert_eq!(a.title(), b.title());
        assert_eq!(a.xreflabel(), b.xreflabel());
        assert_eq!(a.target(), b.target());
        assert_eq!(a.section_category(), b.section_category());
        assert_eq!(a.section_number(), b.section_number());
        assert_eq!(a.location(), b.location());
        assert!(after.references().contains(id));
    }
    assert_eq!(before.descendants().count(), after.descendants().count());
    assert_eq!(
        before.content_occurrences().count(),
        after.content_occurrences().count()
    );
    for (a, b) in before
        .content_occurrences()
        .zip(after.content_occurrences())
    {
        assert_eq!(a.role(), b.role());
        assert_eq!(a.content(), b.content());
        assert_eq!(
            serde_json::to_vec(&a.content())?,
            serde_json::to_vec(&b.content())?
        );
        let left = a.content().inlines();
        let right = b.content().inlines();
        assert_eq!(left.len(), right.len());
        for (x, y) in left.rev().zip(right.rev()) {
            assert_eq!(x.location(), y.location());
            assert_eq!(
                std::mem::discriminant(&x.kind()),
                std::mem::discriminant(&y.kind())
            );
        }
    }
    for (a, b) in before.descendants().zip(after.descendants()) {
        if let (StructuralRef::ListItem(x), StructuralRef::ListItem(y)) = (a, b) {
            assert_eq!(x.location(), y.location());
            assert_eq!(x.level(), y.level());
            assert_eq!(x.marker(), y.marker());
            assert_eq!(x.checked(), y.checked());
            assert_eq!(x.principal(), y.principal());
            assert_eq!(x.blocks().count(), y.blocks().count());
        }
        if let (StructuralRef::Block(x), StructuralRef::Block(y)) = (a, b) {
            assert_eq!(x.location(), y.location());
            if let (BlockKind::Paragraph(p), BlockKind::Paragraph(q)) = (x.kind(), y.kind()) {
                assert_eq!(p.source_text(), q.source_text());
                assert_eq!(p.metadata().title(), q.metadata().title());
                assert_eq!(p.metadata().style(), q.metadata().style());
            }
        }
    }
    Ok(())
}

#[test]
fn compact_preserves_the_public_tree() -> TestResult {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder()
            .with_compatibility_mode(mode)
            .with_compact_document(false)
            .build()?;
        for source in [
            "",
            "= Title\n:toc:\n\n== One\n\nPlain *bold _nested_* ... (C) and `code`.\n\n=== Two\n\nMore text.\n\n== Three\n\nLast.\n",
            ":word: replacement\n\n{word} with café 🌍 *after*.\n\nNext paragraph.\n",
            "A first line\r\nand a *second* line.\r\n\r\nEnd.\r\n",
            "= Guide\n:sectnums:\n:sectnumlevels: 1\n\n== One\n\n*bold* and **double** with _italic *nested*_ and #é#.\n\n=== Child\n\n<<_one>>.\n\n== Next\n\nLast.\n",
            "= Guide\n:sectids!:\n\n== One\n\nSome *text*.\n\n== Two\n\nMore.\n",
            "= Guide\n\n[[one,Custom label]]\n== One\n\nSee <<one>>.\n\n== Two\n\nLast.\n",
            ":word: replacement\n\nA *{word}* and *longer than sixteen characters* then *🌍*.\n",
            "Text [.hot]*bold* and link:https://example.org[link] footnote:[a *note*].\n\n.Title\n[#named]\nAnother.\n\n* One\n* Two\n",
            "= Title\n:sectnums:\n\n== A\n\nFirst.\n\n.Image\nimage::bird.svg[]\n\n=== B\n\nBack to <<_a>>.\n",
            "= Test\n:sectnums:\n\n== One\n\n== One\n\nSee <<_one>>, <<_one_2>>, and <<One>>.\n\n[[_one]]\n== Duplicate\n",
            "= Test\n\n== First\n\nFirst footnote:key[Body with *bold* and <<_next>>.] and footnote:key[].\n\n== Next\n\nAnother footnote:[More].\n",
            "[cols=\"1,2\",options=\"header,footer\"]\n|===\n|A |B\n|é |*β*\n|plain |second _word_\n|1 |2\n|===\n",
            "* [x] First <<target>>\n+\n.Attached\n----\ncode\n----\n\n* Second\n** Nested\n\n[[target]]\n== Last\n",
            ".Example\n====\nFirst child.\n\nAnother *paragraph*.\n====\n\n[source,rust]\n----\nlet n = 1;\n----\n\n....\n A literal.\n....\n\n++++\n<x>\n++++\n\n////\nComment.\n////\n",
            "Start.\n\n----\ncode\n----\n\n|===\n|A |B\n|===\n\nEnd.\n",
            "|===\n|one |*α*\n|é |_β_\n|one *more* |footnote:[*Body*]\n|===\n\n|===\n|あ |z\n|===\n",
            "|===\n|first |last\n2+|span\n|===\n\nTail.\n",
            "* one\n** two\n*** deep\n+\ncontinuation\n** three\n* four\n+\n----\ncode\n----\n\n. One\n.. Nested *bold*\n. Two\n",
            "* one *bold*\n* two\n* last\n+\ncontinuation\n\n. first\n. second <<target>>\n.. nested\n. end\n\n[[target]]\n== Last\n",
            "1. first\n2. second\n3. final footnote:key[Body]\n+\n----\nlisting\n----\n\nSee footnote:key[].\n",
            ":enable:\n\nifdef::enable[]\nEnabled.\nendif::[]\nifndef::enable[]\nAbsent.\nendif::[]\n\nTerm;; a definition\n",
            ":url: https://example.org\n\nlink:{url}/a[text] mailto:name@example.org[hi] \\https://example.org link:++a b++[c]\n",
            "[.hot.other%hardbreaks]\nText [.special]#markup# and link:https://example.org[role,role=more].\n",
            ":idprefix: custom-\n:idseparator: -\n\n== First title\n\nText.\n\n:sectids!:\n\n== Another title\n\nText.\n",
            "Title.\n\n[cols=\"1,1,1\",options=\"header,footer\"]\n|===\n|A |B |C\n|é |*β* |x\\|y\n|plain l|_literal_ a|Nested footnote:[note]\n|1 |2 |3\n|===\n\nEnd.\n",
            "Start.\n\nVisit https://example.org/a or link:path[here]. See <<_next>> footnote:[one].\n\n== Next\n\nimage:bird.svg[Bird] pass:[<b>] indexterm:[term]\n",
            "Text.\n\nifdef::missing[]\nRemoved.\nendif::[]\n\nAfter *remapping*.\n",
        ] {
            let original = parse(source, &options)?;
            let packed = parse(source, &options)?.into_compact().into_compact();
            assert_eq!(original.warnings(), packed.warnings());
            assert_eq!(original.preprocessed_source(), packed.preprocessed_source());
            compare(original.document(), packed.document())?;
            let direct = parse(
                source,
                &Options::builder().with_compatibility_mode(mode).build()?,
            )?;
            assert_eq!(original.warnings(), direct.warnings());
            assert_eq!(original.preprocessed_source(), direct.preprocessed_source());
            compare(original.document(), direct.document())?;
        }
    }
    Ok(())
}

#[test]
fn compact_preserves_character_columns_and_plain_line_boundaries() -> TestResult {
    // Split a multibyte character across a 256-byte checkpoint. Exercise
    // both short and long lines, including a non-ASCII final character.
    let mut source = format!("{}🌍 *café* {}終\n\n", "a".repeat(255), "β".repeat(300));
    source.push_str(&"日本語 *Été* café\n\n".repeat(32));
    source.push_str("One word.\n\nNext\n\n1. Item\n\na. Item\n\nTerm;; Definition\n\n");
    source.push_str("Title\n-----\n\nFirst line\nSecond line\n\nTrailing spaces  \n\nEnd.");
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        let native = parse(&source, &options)?;
        let regular = options
            .into_builder()
            .with_compact_document(false)
            .build()?;
        let original = parse(&source, &regular)?;
        assert_eq!(original.warnings(), native.warnings());
        compare(original.document(), native.document())?;
        let packed = parse(&source, &regular)?.into_compact();
        compare(original.document(), packed.document())?;
    }
    Ok(())
}

#[test]
fn compact_preserves_included_source_positions() -> TestResult {
    let dir = tempfile::tempdir()?;
    let main = dir.path().join("main.adoc");
    std::fs::write(
        &main,
        "A *first* paragraph.\n\nMore text.\n\ninclude::part.adoc[]\n",
    )?;
    std::fs::write(dir.path().join("part.adoc"), "Café *after*.\n")?;
    let options = Options::builder()
        .with_compact_document(false)
        .with_safe_mode(SafeMode::Unsafe)
        .build()?;
    let regular = parse_file(&main, &options)?;
    let compact = parse_file(&main, &options)?.into_compact();
    compare(regular.document(), compact.document())?;
    let direct = parse_file(
        &main,
        &options.into_builder().with_compact_document(true).build()?,
    )?;
    compare(regular.document(), direct.document())?;
    let last = compact
        .document()
        .blocks()
        .last()
        .ok_or("included paragraph")?;
    assert_eq!(
        last.location()
            .start()
            .include_chain()
            .ok_or("chain")?
            .collect::<Vec<_>>(),
        ["part.adoc"]
    );
    Ok(())
}

#[test]
fn compact_reads_are_shareable() -> TestResult {
    fn read(result: &ParseResult) -> Result<(), &'static str> {
        let mut blocks = result.document().blocks();
        let BlockKind::Section(section) = blocks.next().ok_or("missing node")?.kind() else {
            return Err("section");
        };
        let BlockKind::Section(again) = result
            .document()
            .blocks()
            .next()
            .ok_or("missing node")?
            .kind()
        else {
            return Err("same section");
        };
        assert_eq!(section, again);
        let entry = result
            .document()
            .toc_entries()
            .next()
            .ok_or("missing node")?;
        assert!(entry.records_heading(section));
        assert!(
            result
                .document()
                .references()
                .get(&section.effective_id().ok_or("ID")?)
                .ok_or("reference")?
                .matches_toc_entry(entry)
        );
        let BlockKind::Paragraph(p) = section.blocks().next().ok_or("missing node")?.kind() else {
            return Err("paragraph");
        };
        let mut inlines = p.content().inlines();
        let InlineKind::Formatted(span) = inlines.next().ok_or("missing node")?.kind() else {
            return Err("formatted");
        };
        let InlineKind::Plain(text) = span
            .content()
            .inlines()
            .next()
            .ok_or("missing node")?
            .kind()
        else {
            return Err("plain");
        };
        assert_eq!(text.text(), "first");
        assert_eq!(text.location().start().column(), 2);
        assert_eq!(
            result.resolve_location(text.location()).location.start.line,
            3
        );
        assert!(matches!(
            inlines.next_back().ok_or("missing symbol")?.kind(),
            InlineKind::Symbol(_)
        ));
        Ok(())
    }
    let parsed = parse("== Section\n\n*first* (C)\n", &Options::default())?.into_compact();
    let direct = parse(
        "== Section\n\n*first* (C)\n",
        &Options::builder().with_compact_document(true).build()?,
    )?;
    for parsed in [parsed, direct] {
        std::thread::scope(|scope| {
            let worker = scope.spawn(|| read(&parsed));
            assert_eq!(read(&parsed), Ok(()));
            assert_eq!(worker.join().ok(), Some(Ok(())));
        });
    }
    Ok(())
}

#[cfg(feature = "asg")]
#[test]
fn compact_exports_both_profiles() -> TestResult {
    use acdc_parser::asg::{self, Profile};

    let source = "== Section\n\nA *bold* word.\n\nAnother paragraph.\n\n. First\n. *Second*\n\n* More\n* Items\n";
    let editable = Options::builder().with_compact_document(false).build()?;
    let regular = parse(source, &editable)?;
    let compact = parse(source, &editable)?.into_compact();
    let direct = parse(
        source,
        &Options::builder().with_compact_document(true).build()?,
    )?;
    for profile in [Profile::Upstream, Profile::Acdc] {
        let export =
            |parsed: &ParseResult| asg::export_document_with_profile(parsed.document(), profile);
        assert_eq!(export(&regular)?, export(&compact)?);
        assert_eq!(export(&regular)?, export(&direct)?);
        for (a, b) in regular
            .document()
            .content_occurrences()
            .zip(compact.document().content_occurrences())
        {
            assert_eq!(
                asg::export_inlines_with_profile(a.content(), profile)?,
                asg::export_inlines_with_profile(b.content(), profile)?
            );
        }
    }
    Ok(())
}

#[cfg(feature = "asg")]
#[test]
fn compact_cells_preserve_asg_blocks() -> TestResult {
    use acdc_parser::asg::{self, Profile};

    let source = "[cols=\"1,1\"]\n|===\n|_one_ |*two*\n|é |three\n|===\n\n[cols=\"1,1,1\"]\n|===\n|plain |*bold* l|*literal*\n|two *words* |x _y_ |a *b* c\n|é |x\\|y a|Nested\n|===\n";
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let export = |compact| -> Result<_, Box<dyn std::error::Error>> {
            let options = Options::builder()
                .with_compatibility_mode(mode)
                .with_compact_document(compact)
                .build()?;
            let parsed = parse(source, &options)?;
            Ok(asg::export_document_with_profile(
                parsed.document(),
                Profile::Acdc,
            )?)
        };
        assert_eq!(export(false)?, export(true)?);
    }
    Ok(())
}

#[test]
fn compact_preserves_interleaved_blocks_and_diagnostics() -> TestResult {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder()
            .with_compatibility_mode(mode)
            .with_compact_document(false)
            .with_unknown_block_macro_warnings(true)
            .build()?;
        let direct = options
            .clone()
            .into_builder()
            .with_compact_document(true)
            .build()?;
        assert!(!options.compact_document());
        assert!(direct.compact_document());
        for source in [
            "Preamble.\n\n=== Deep\n\nSimple *text*.\n\n==== Child\n\nLater.\n",
            "// before\n\n= Title\n\nabc\n\ncustom::thing[]\n\nxyz\n\n== Section\n\ncustom::next[]",
            "= Title\n:sectnums:\n\n== One\n\nAlpha\n\n[#k]\nFirst\n\nBeta\n\n<<k>> <<missing>>\n\nGamma\n\n=== Inner\n\n_Italic_\n\n== One\n\nThe end.",
            "One\n\n* List\n* Another\n\nTwo\n\n----\ncode\n----\n\nThree\n\n[cols=\"a\"]\n|===\n|Inside\n\nCell\n|===\n\nFour",
            "A\n\n== First\n\n=== Empty\n\n=== Next\n\nEnd\n\n== Second",
            "abc\n\n== Heading\n\nfootnote:[Note]\n\nParagraph.\n\n.Title\n// prefix\nimage::example.png[]\n\nAfter",
            "* [x] First\n* [ ] Second *item*\n\n. Ordered\n. Next\n\n* Parent\n** Nested\n* Last\n+\nText",
            "[bibliography]\n== Sources\n\n* [[[a]]] Book\n* [[[b]]] Another\n\n<<a>>",
            "== *A title*\n\n* item one\n* item two\n\n== Section with (C)\n\n. footnote:[One]\n. End",
            "Top\n===\n\nFirst\n\nSection\n-------\n\nNext\n\nSibling\n-------\n\nLast",
        ] {
            let a = parse(source, &options)?;
            let b = parse(source, &direct)?;
            assert_eq!(a.warnings(), b.warnings(), "{source}");
            compare(a.document(), b.document())?;
        }
    }
    Ok(())
}

#[test]
fn compact_short_runs_keep_positions_and_double_ended_reads() -> TestResult {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder()
            .with_compatibility_mode(mode)
            .with_compact_document(false)
            .build()?;
        let direct = options
            .clone()
            .into_builder()
            .with_compact_document(true)
            .build()?;
        for source in [
            "a\n\nbcd\n\nxx\n\n\nmore\n\n=== Child\n\ny\n\nzz\n\n== Next\n\nend".to_owned(),
            "a\n\nbb\n\n".repeat(145),
            "*x* ".repeat(128),
            "This is *bold* with _italic_ and **double** `code` #mark#".to_owned(),
            "A *longer than sixteen* tail\n\n*bold _nested_*\n\n*unfinished".to_owned(),
            "a\n\n*ok*\n\n*not closed\n\nend".to_owned(),
            "x\n\n".repeat(400) + "*one* and *two*\n\nlast",
            "A\n\n".repeat(100) + "語\n\nÉ *accent*",
            "abc\n\n".repeat(15000) + "*one* and *two*",
        ] {
            let a = parse(&source, &options)?;
            let b = parse(&source, &direct)?;
            compare(a.document(), b.document())?;
            assert_eq!(a.warnings(), b.warnings());
            for (a, b) in a
                .document()
                .content_occurrences()
                .zip(b.document().content_occurrences())
            {
                let mut left = a.content().inlines();
                let mut right = b.content().inlines();
                while left.len() > 0 {
                    assert_eq!(left.len(), right.len());
                    let (l, r) = if left.len() % 2 == 0 {
                        (left.next(), right.next())
                    } else {
                        (left.next_back(), right.next_back())
                    };
                    assert_eq!(
                        l.ok_or("original")?.location(),
                        r.ok_or("compact")?.location()
                    );
                }
                assert!(right.next().is_none());
                assert!(right.next_back().is_none());
            }
        }
    }
    Ok(())
}

#[test]
fn compact_after_extension_session() -> TestResult {
    let mut registry = Registry::builder();
    registry.register(BlockStyle::raw(
        "replace",
        [RawBlockContext::Listing],
        |_: RawBlockInput<'_>| Ok(Some(BlockBuilder::paragraph("Replaced."))),
    ))?;
    let normal = Options::builder()
        .with_compact_document(false)
        .with_extension_registry(registry.build())
        .build()?;
    let direct = normal
        .clone()
        .into_builder()
        .with_compact_document(true)
        .build()?;
    let source = "First\n\n[replace]\n----\nbody\n----\n\nLast *one*\n";
    let regular = parse(source, &normal)?;
    let compact = parse(source, &direct)?;
    let session = direct
        .extension_registry()
        .ok_or("missing registry")?
        .start_session(source, &direct)?;
    compare(regular.document(), session.finish()?.document())?;
    compare(regular.document(), compact.document())?;
    assert_eq!(regular.warnings(), compact.warnings());
    assert!(serde_json::to_string(&compact.document())?.contains("Replaced."));
    Ok(())
}

#[test]
fn compact_respects_nesting_limits() -> TestResult {
    for limit in 1..=3 {
        let options = Options::builder()
            .with_compact_document(false)
            .with_max_inline_depth(limit)
            .with_max_block_depth(limit)
            .build()?;
        let direct = options
            .clone()
            .into_builder()
            .with_compact_document(true)
            .build()?;
        for source in [
            "Text *bold* and _italic_",
            "*nested _italic_*",
            "A\n\nB\n\n*nested _italic_*",
            "A\n\nB\n\nC\n\nLonger\n\nD\n\nE\n\nF\n\n== Next\n\nG\n\nH\n\nLonger",
            "== Parent\n\n=== Child\n\n==== More\n\nText",
        ] {
            match (parse(source, &options), parse(source, &direct)) {
                (Ok(a), Ok(b)) => {
                    compare(a.document(), b.document())?;
                    assert_eq!(a.warnings(), b.warnings());
                }
                (Err(a), Err(b)) => assert_eq!(a.to_string(), b.to_string()),
                _ => return Err(format!("different results at depth {limit} for {source}").into()),
            }
        }
    }
    Ok(())
}

#[test]
fn compact_is_native_for_all_document_inputs() -> TestResult {
    use acdc_parser::parse_from_reader;
    let native = Options::default();
    assert!(native.compact_document());
    assert!(Options::builder().build()?.compact_document());
    let editable = native
        .clone()
        .into_builder()
        .with_compact_document(false)
        .build()?;
    assert!(!editable.compact_document());
    let text = "= Book\n:sectnums:\n\nSee <<a>> and <<missing>> in *bold*.\n\n[#a]\n== *One*\n\nBefore footnote:[A *note*.] after <<a>>.\n\nA [[id]] target and <<id>>.\n";
    let regular = parse(text, &editable)?;
    let from_string = parse(text, &native)?;
    let from_reader = parse_from_reader(text.as_bytes(), &native)?.into_compact();
    for doc in [&from_string, &from_reader] {
        assert_eq!(doc.warnings(), regular.warnings());
        compare(regular.document(), doc.document())?;
    }
    Ok(())
}

#[test]
fn compact_across_nested_and_indented_sources() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("main.adoc");
    std::fs::write(&root, "= Doc\n\nOne\n\ninclude::a.adoc[]\n\nLast *one*\n")?;
    std::fs::write(
        dir.path().join("a.adoc"),
        "== Child\n\nA *bold* word\n\ninclude::b.adoc[indent=0]\n\nText.\n\nSee <<_child>>.\n",
    )?;
    std::fs::write(
        dir.path().join("b.adoc"),
        "  Hello *world*\n\n  Another line\n\n  中文\n",
    )?;
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder()
            .with_compatibility_mode(mode)
            .with_safe_mode(SafeMode::Unsafe)
            .build()?;
        let native = parse_file(&root, &options)?;
        let regular = parse_file(
            &root,
            &options
                .into_builder()
                .with_compact_document(false)
                .build()?,
        )?;
        compare(regular.document(), native.document())?;
        assert_eq!(native.warnings(), regular.warnings());
    }
    Ok(())
}

#[test]
fn compact_inline_windows_agree_in_both_directions() -> TestResult {
    for source in [
        "Some *short* and _simple_ text.",
        "A *longer than sixteen* span and <<label>> with **nested _style_**.",
        "A *bold* word with #色# and *café*.",
    ] {
        for compact in [true, false] {
            let options = Options::builder().with_compact_document(compact).build()?;
            let parsed = parse(source, &options)?;
            let BlockKind::Paragraph(p) =
                parsed.document().blocks().next().ok_or("paragraph")?.kind()
            else {
                return Err("expected paragraph".into());
            };
            let nodes = p.content().inlines();
            let locations = nodes.clone().map(InlineRef::location).collect::<Vec<_>>();
            for index in 0..=locations.len() {
                let mut forward = nodes.clone();
                assert_eq!(
                    forward.nth(index).map(InlineRef::location),
                    locations.get(index).copied()
                );
                assert_eq!(forward.len(), locations.len().saturating_sub(index + 1));
                let mut backward = nodes.clone();
                assert_eq!(
                    backward.nth_back(index).map(InlineRef::location),
                    locations.iter().rev().nth(index).copied()
                );
                assert_eq!(backward.len(), forward.len());
            }
        }
    }
    Ok(())
}
