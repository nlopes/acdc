use acdc_parser::{
    CompatibilityMode, Options, ParseResult, SafeMode,
    ast::{BlockKind, DocumentRef, InlineKind, StructuralRef},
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
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        for source in [
            "",
            "= Title\n:toc:\n\n== One\n\nPlain *bold _nested_* ... (C) and `code`.\n\n=== Two\n\nMore text.\n\n== Three\n\nLast.\n",
            ":word: replacement\n\n{word} with café 🌍 *after*.\n\nNext paragraph.\n",
            "A first line\r\nand a *second* line.\r\n\r\nEnd.\r\n",
            "Text [.hot]*bold* and link:https://example.org[link] footnote:[a *note*].\n\n.Title\n[#named]\nAnother.\n\n* One\n* Two\n",
            "= Title\n:sectnums:\n\n== A\n\nFirst.\n\n.Image\nimage::bird.svg[]\n\n=== B\n\nBack to <<_a>>.\n",
            "Start.\n\n----\ncode\n----\n\n|===\n|A |B\n|===\n\nEnd.\n",
            "Text.\n\nifdef::missing[]\nRemoved.\nendif::[]\n\nAfter *remapping*.\n",
        ] {
            let original = parse(source, &options)?;
            let packed = parse(source, &options)?.into_compact().into_compact();
            assert_eq!(original.warnings(), packed.warnings());
            assert_eq!(original.preprocessed_source(), packed.preprocessed_source());
            compare(original.document(), packed.document())?;
        }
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
        .with_safe_mode(SafeMode::Unsafe)
        .build()?;
    let regular = parse_file(&main, &options)?;
    let compact = parse_file(&main, &options)?.into_compact();
    compare(regular.document(), compact.document())?;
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
    std::thread::scope(|scope| {
        let worker = scope.spawn(|| read(&parsed));
        assert_eq!(read(&parsed), Ok(()));
        assert_eq!(worker.join().ok(), Some(Ok(())));
    });
    Ok(())
}

#[cfg(feature = "asg")]
#[test]
fn compact_exports_both_profiles() -> TestResult {
    use acdc_parser::asg::{self, Profile};

    let source = "== Section\n\nA *bold* word.\n\nAnother paragraph.\n";
    let regular = parse(source, &Options::default())?;
    let compact = parse(source, &Options::default())?.into_compact();
    for profile in [Profile::Upstream, Profile::Acdc] {
        let export =
            |parsed: &ParseResult| asg::export_document_with_profile(parsed.document(), profile);
        assert_eq!(export(&regular)?, export(&compact)?);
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
