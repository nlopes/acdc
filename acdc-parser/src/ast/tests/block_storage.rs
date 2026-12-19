use crate::{
    Block, CompatibilityMode, Document, Location, Options, Section, SectionKind, TitleSlot,
    ast::{ContentRef, SectionRef},
    editable::parse,
    extensions::Registry,
    parse as parse_direct, parse_inline,
    storage::Body,
};
use rstest::rstest;
use serde_json::to_value;
use std::borrow::Cow;

type Error = Box<dyn std::error::Error>;

#[rstest]
fn typed_section_numbers_read_stored_values_without_renumbering(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let options = Options::builder().with_compatibility_mode(mode).build()?;
    let number = {
        let source = String::from("= Manual\n:sectnums:\n\n== First\n");
        let parsed = parse(&source, &options)?;
        let Some(Block::Section(section)) =
            parsed.document_storage().blocks.editable_nodes().first()
        else {
            return Err("expected section".into());
        };
        let mut section = section.as_ref().clone();
        section.level = 3;
        section.kind = SectionKind::Appendix;
        assert_eq!(SectionRef::from(&section).number(), section.number());
        SectionRef::from(&section).number().map(str::to_owned)
    };
    assert_eq!(number.as_deref(), Some("1"));
    let section = Section::new(
        crate::Content::default(),
        1,
        Vec::new(),
        Location::default(),
    );
    assert_eq!(SectionRef::from(&section).number(), None);
    let section = section.with_numbering(true);
    assert_eq!(SectionRef::from(&section).number(), None);
    Ok(())
}

#[rstest]
fn typed_heading_ids_preserve_assigned_collisions_and_owner_edits(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let options = Options::builder().with_compatibility_mode(mode).build()?;
    let parsed = parse("= Manual\n\n== Same\n\n== Same\n", &options)?;
    let before = to_value(parsed.document_storage())?;
    let mut ids = Vec::new();
    for block in parsed.document_storage().blocks.editable_nodes() {
        let Block::Section(section) = block else {
            return Err("expected section".into());
        };
        let read = SectionRef::from(section.as_ref());
        let id = read.resolve_id();
        assert!(matches!(id, Cow::Borrowed(_)));
        assert_eq!(id, section.id());
        assert_eq!(
            Some(id.as_ref()),
            read.metadata().id().map(crate::ast::ElementIdRef::as_str)
        );
        ids.push(id.into_owned());

        let mut edited = section.as_ref().clone();
        edited.title = TitleSlot::default();
        assert_eq!(SectionRef::from(&edited).resolve_id(), section.id());
        edited.metadata.id = Some(Box::new(crate::Anchor::new("", Location::default())));
        assert_eq!(SectionRef::from(&edited).resolve_id(), "");
    }
    let [first, second] = ids.as_slice() else {
        return Err("expected two section IDs".into());
    };
    assert_ne!(first, second);
    assert_eq!(to_value(parsed.document_storage())?, before);
    Ok(())
}

#[rstest]
fn typed_heading_ids_keep_constructed_fallbacks_and_heading_precedence(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let options = Options::builder().with_compatibility_mode(mode).build()?;
    let parsed = parse("[discrete]\n== Heading\n", &options)?;
    let Some(Block::DiscreteHeading(original)) =
        parsed.document_storage().blocks.editable_nodes().first()
    else {
        return Err("expected discrete heading".into());
    };
    for (text, expected) in [("", ""), ("!!!", ""), ("*Héading* _text_", "_héading_text")] {
        let inlines = (!text.is_empty())
            .then(|| parse_inline(text, &options))
            .transpose()?;
        let title = crate::Content::new(
            inlines
                .as_ref()
                .map(|parsed| parsed.inlines())
                .unwrap_or_default()
                .to_vec(),
        );
        for (primary, anchors, expected_id) in [
            (None, false, expected),
            (None, true, "last"),
            (Some("primary"), true, "primary"),
            (Some(""), true, ""),
        ] {
            let mut section = Section::new(title.clone(), 1, Vec::new(), Location::default());
            section.metadata.id =
                primary.map(|id| Box::new(crate::Anchor::new(id, Location::default())));
            if anchors {
                section.metadata.anchors = vec![
                    crate::Anchor::new("first", Location::default()),
                    crate::Anchor::new("last", Location::default()),
                ];
            }
            let mut header = original.clone();
            // A parsed heading keeps its assigned ID across title edits; model a
            // constructed heading, which has none.
            header.id = None;
            header.title = TitleSlot::from(Some(title.clone()));
            header.metadata = section.metadata.clone();
            let before = to_value((&section, &header))?;
            let section_id = SectionRef::from(&section).resolve_id();
            let header_id = crate::ast::DiscreteHeadingRef::new(&header).resolve_id();
            assert_eq!(section_id, expected_id);
            assert_eq!(header_id, expected_id);
            assert_eq!(section_id, section.id());
            assert_eq!(
                header_id,
                Section::generate_id_string(&header.metadata, header.title.as_inlines())
            );
            assert_eq!(
                matches!(section_id, Cow::Borrowed(_)),
                primary.is_some() || anchors
            );
            assert_eq!(
                matches!(header_id, Cow::Borrowed(_)),
                primary.is_some() || anchors
            );
            assert_eq!(to_value((&section, &header))?, before);
            if primary.is_none() && !anchors {
                assert!(SectionRef::from(&section).metadata().id().is_none());
                assert!(
                    crate::ast::DiscreteHeadingRef::new(&header)
                        .metadata()
                        .id()
                        .is_none()
                );
            }
        }
    }
    Ok(())
}

#[test]
fn native_paragraphs_keep_only_unresolved_inline_nodes_in_the_model() -> Result<(), Error> {
    use crate::storage::{BlockRow, InlineRow};

    let source = "First.\n\nText *before* <<heading>> and footnote:[Note] after.\n\n[#heading]\n== Heading\n\nLast.";
    let result = parse_direct(source, &Options::default())?;
    let store = result.document().store().ok_or("missing native document")?;
    let [
        _,
        BlockRow::Paragraph {
            body,
            pending: false,
            ..
        },
        BlockRow::Section { .. },
    ] = store.blocks(store.root)
    else {
        return Err("expected a resolved paragraph before the section".into());
    };
    let rows = store.inlines(*body);
    assert_eq!(
        rows.iter()
            .filter(|r| matches!(r, InlineRow::Rich(_) | InlineRow::Definition(_)))
            .count(),
        2
    );
    assert!(
        rows.iter()
            .any(|r| matches!(r, InlineRow::Formatted { .. }))
    );
    assert_eq!(store.other_blocks, []);
    assert_eq!(result.document().blocks().count(), 3);
    Ok(())
}

#[test]
fn shared_headings_keep_toc_order_and_independent_reference_numbers() -> Result<(), Error> {
    let source = "= Book\n:sectnums:\n:sectnumlevels: 1\n\n== First\n\nText.\n\n=== Child\n\nMore.\n\n== Last\n\nEnd.";
    let parsed = parse_direct(source, &Options::default())?;
    let doc = parsed.document();
    let store = doc.store().ok_or("missing native document")?;
    assert_eq!(store.toc_order().len(), 3);
    assert!(
        store
            .sections
            .iter()
            .all(|section| section.plain_title.is_some())
    );
    let mut entries = doc.toc_entries();
    assert_eq!(entries.next_back().ok_or("last")?.id(), "_last");
    assert_eq!(entries.next().ok_or("first")?.id(), "_first");
    let child = entries.next().ok_or("child")?;
    assert_eq!(child.id(), "_child");
    assert_eq!(child.number(), None);
    let reference = doc
        .references()
        .get(child.id())
        .ok_or("missing reference")?;
    assert_eq!(reference.section_number(), Some("1.1"));
    assert!(reference.matches_toc_entry(child));
    let owned = Document::from(doc);
    assert_eq!(owned.toc_entries.len(), 3);
    assert_eq!(owned.toc_entries.get(1), Some(&child.into()));
    assert_eq!(owned.references.get("_child"), Some(&reference.model()));
    Ok(())
}

#[test]
fn authored_reference_labels_keep_their_own_catalog() -> Result<(), Error> {
    let source = "= Book\n\n[[one,Custom label]]\n== First\n\nText.\n\n== Second\n\nLast.";
    let parsed = parse_direct(source, &Options::default())?;
    let doc = parsed.document();
    assert!(doc.store().is_some());
    assert_eq!(doc.node.toc_entries.len(), 2);
    let first = doc.toc_entries().next().ok_or("missing first entry")?;
    assert_eq!(first.id(), "one");
    assert!(first.xreflabel().is_some());
    assert_eq!(
        first.xreflabel(),
        doc.references()
            .get("one")
            .ok_or("missing label")?
            .xreflabel()
    );
    Ok(())
}

#[test]
fn native_rows_retain_attached_blocks_and_share_defining_notes() -> Result<(), Error> {
    use crate::{
        ast::{BlockKind, InlineKind},
        storage::{BlockRow, InlineRow},
    };
    let source = "A footnote:key[Shared *note*.] and footnote:key[].\n\n|===\n|A |B\n|C |*D*\n|===\n\n[source,rust]\n----\nfn main() {}\n----\n\n* First\n+\nA continuation.\n\n* Second\n";
    let result = parse_direct(source, &Options::default())?;
    let doc = result.document();
    let store = doc.store().ok_or("missing native document")?;
    let [
        _,
        BlockRow::Table { grid, .. },
        BlockRow::Text { body, .. },
        BlockRow::List { items, .. },
    ] = store.blocks(store.root)
    else {
        return Err("missing table, listing or list".into());
    };
    assert_eq!(grid.cells.range().len(), 4);
    assert!(grid.single);
    assert!(matches!(store.inlines(*body), [InlineRow::Verbatim { .. }]));
    assert_eq!(
        store
            .items(*items)
            .first()
            .ok_or("first item")?
            .attached(store)
            .range()
            .len(),
        1
    );
    let BlockKind::Paragraph(p) = doc.blocks().next().ok_or("paragraph")?.kind() else {
        return Err("expected paragraph".into());
    };
    let mut notes = p.content().inlines().filter_map(|inline| {
        if let InlineKind::Footnote(note) = inline.kind() {
            Some(note)
        } else {
            None
        }
    });
    let defining = notes.next().ok_or("definition")?;
    let definition = doc.footnotes().next().ok_or("catalog")?;
    assert_eq!(store.notes.len(), 1);
    let BlockRow::Paragraph { body, .. } = store.blocks(store.root).first().ok_or("paragraph")?
    else {
        return Err("unpacked paragraph".into());
    };
    assert!(
        store
            .inlines(*body)
            .iter()
            .any(|row| matches!(row, InlineRow::Definition(0)))
    );
    assert_eq!(defining.content(), Some(definition.content()));
    let mut expanded = Document::from(doc);
    let edited = expanded
        .footnotes
        .first_mut()
        .ok_or("expanded definition")?;
    std::sync::Arc::make_mut(&mut edited.content)
        .inlines_mut()
        .clear();
    assert!(edited.content.is_empty());
    assert!(!defining.content().ok_or("shared body")?.is_empty());
    assert!(notes.next().ok_or("reference")?.content().is_none());
    Ok(())
}

#[test]
fn list_prefix_survives_a_late_continuation() -> Result<(), Error> {
    use crate::storage::BlockRow;

    let source =
        "* one *bold*\n* two\n* last\n+\ncontinuation\n\nAnother paragraph.\n\n. first\n. second\n";
    let result = parse_direct(source, &Options::default())?;
    let doc = result.document();
    let store = doc.store().ok_or("missing native document")?;
    let [
        BlockRow::List { items, .. },
        _,
        BlockRow::List { items: other, .. },
    ] = store.blocks(store.root)
    else {
        return Err("missing lists".into());
    };
    let [first, second, last] = store.items(*items) else {
        return Err("missing list items".into());
    };
    assert!(store.item_tokens(first).is_some());
    assert!(store.item_tokens(second).is_some());
    assert_eq!(last.attached(store).range().len(), 1);
    assert_eq!(store.items(*other).len(), 2);
    Ok(())
}

#[rstest]
fn direct_inlines_match_the_full_grammar(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let builder = || Options::builder().with_compatibility_mode(mode);
    let native = builder().build()?;
    // Even an empty extension registry selects the extensible grammar.
    let grammar = builder()
        .with_extension_registry(Registry::builder().build())
        .build()?;
    for text in [
        "Normal *strong* text _and_ #marked# text. `Code`!",
        "Double **strong** and __italic__ with ##highlight##.",
        "日本語 *Café* and `x` naïve.\nNext line with a hyphenated-word.",
        "First\nnext line\nmore words",
        ":hardbreaks:\n\nFirst\nnext line",
        "word--pair ... (C) (TM) don't (R) -> <= &lt;-",
        "Mixed *bold* with _unfinished and footnote:[*more*].",
        "See https://example.org/a/b or <<missing>> and ((index)).",
        "Mixed *a _b_ c*, `+pass+`, {empty} and \\*escaped*.",
        "== Title with *one*\n\n. A *strong* item\n. And _another_",
        "== Section\n\n=== Child\n\nA paragraph.\n\n== 第二章\n\nFinal.",
    ] {
        let direct = parse_direct(text, &native)?;
        let full = parse_direct(text, &grammar)?;
        assert_eq!(
            to_value(direct.document())?,
            to_value(full.document())?,
            "{text}"
        );
        assert_eq!(direct.warnings(), full.warnings(), "{text}");
    }
    Ok(())
}

#[test]
fn autolinks_preserve_the_authored_target_and_file_name() -> Result<(), Error> {
    use crate::{
        ast::{BlockKind, InlineKind, SourceKind},
        storage::{BlockRow, InlineRow},
    };
    let text = ":hide-uri-scheme:\n\nSee https://example.org/docs/start and https://example.org/path/ and https://example.org/doc?q=1 or https://EXAMPLE.org/Case.";
    let result = parse_direct(text, &Options::default())?;
    let doc = result.document();
    let store = doc.store().ok_or("missing native document")?;
    let BlockRow::Paragraph { body, .. } = store.blocks(store.root).last().ok_or("body")? else {
        return Err("paragraph".into());
    };
    assert_eq!(
        store
            .inlines(*body)
            .iter()
            .filter(|n| matches!(n, InlineRow::Autolink { .. }))
            .count(),
        2
    );
    let BlockKind::Paragraph(p) = doc.blocks().last().ok_or("paragraph")?.kind() else {
        return Err("paragraph".into());
    };
    let mut links = p.content().inlines().filter_map(|node| {
        if let InlineKind::Autolink(link) = node.kind() {
            Some(link)
        } else {
            None
        }
    });
    for (url, name) in [
        ("https://example.org/docs/start", Some("start")),
        ("https://example.org/path/", None),
        ("https://example.org/doc?q=1", Some("doc")),
        ("https://EXAMPLE.org/Case", Some("Case")),
    ] {
        let link = links.next().ok_or("autolink")?;
        assert!(link.hides_uri_scheme());
        assert!(!link.is_bracketed());
        assert_eq!(link.target().kind(), SourceKind::Url(url));
        assert_eq!(link.target().file_name(), name);
        assert_eq!(link.target().to_string(), url);
        let location = link.location();
        assert_eq!(
            text.get(location.absolute_start()..=location.absolute_end()),
            Some(url)
        );
    }
    assert!(links.next().is_none());
    Ok(())
}

#[test]
fn shared_heading_index_checks_ids_and_preserves_catalog_order() -> Result<(), Error> {
    let source = "= Book\n\n== Zebra\n\n=== Child\n\n== Apple\n\n== Zebra\n";
    let parsed = parse_direct(source, &Options::default())?;
    let doc = parsed.document();
    let ids = ["_zebra", "_child", "_apple", "_zebra_2"];
    assert!(doc.store().ok_or("document store")?.indexed_headings());
    assert!(doc.toc_entries().map(crate::ast::TocEntryRef::id).eq(ids));
    let references = doc.references();
    let expanded = Document::from(doc);
    assert_eq!(references.len(), expanded.references.len());
    assert!(!references.contains("_zebra_3"));
    for entry in doc.toc_entries() {
        let target = references.get(entry.id()).ok_or("section missing")?;
        assert!(target.matches_toc_entry(entry));
        assert_eq!(target.section_category(), Some("section"));
        assert_eq!(expanded.references.get(entry.id()), Some(&target.model()));
    }
    let mut iter = references.iter();
    for remaining in (0..references.len()).rev() {
        let (id, item) = iter.next().ok_or("short reference iterator")?;
        assert_eq!(iter.len(), remaining);
        assert_eq!(
            references
                .get(id)
                .map(crate::ast::ReferenceTargetRef::model),
            Some(item.model())
        );
    }
    assert!(iter.next().is_none());
    Ok(())
}

#[test]
fn short_documents_use_rows_with_or_without_extensions() -> Result<(), Error> {
    for source in ["short", "----\ncode\n----\n"] {
        let options = Options::default();
        let direct = parse_direct(source, &options)?;
        let session = Registry::default().start_session(source, &options)?;
        let finished = session.finish()?;
        for parsed in [&direct, &finished] {
            let doc = parsed.document();
            assert!(doc.store().is_some(), "{source}");
            let Body::Indexed(index) = &doc.node.blocks else {
                return Err("expected an indexed document body".into());
            };
            assert_eq!(index.blocks(index.root).len(), 1);
            assert_eq!(doc.blocks().count(), 1);
        }
        assert_eq!(to_value(direct.document())?, to_value(finished.document())?);
    }
    Ok(())
}

#[test]
fn listing_headers_retain_captions_and_share_their_body_rows() -> Result<(), Error> {
    use crate::{CaptionKind, storage::BlockRow};
    let source = "= Guide\n:listing-caption: Listing\n\n.First\n----\none\n----\n\n.Second\n----\ntwo\n----\n";
    let parsed = parse_direct(source, &Options::default())?;
    let doc = parsed.document();
    let store = doc.store().ok_or("missing listing rows")?;
    assert!(matches!(
        store.blocks(store.root),
        [BlockRow::Text { .. }, BlockRow::Text { .. }]
    ));
    assert_eq!(store.other_blocks, []);
    assert_eq!(doc.highest_caption_number(CaptionKind::Listing), 2);
    Ok(())
}

#[test]
fn wide_list_marker_spacing_preserves_the_principal() -> Result<(), Error> {
    let input = format!("*{}first *item*\n* last\n", " ".repeat(260));
    let regular = parse(&input, &Options::default())?;
    let direct = parse_direct(&input, &Options::default())?;
    assert_eq!(to_value(direct.document())?, to_value(regular.document())?);
    Ok(())
}

#[test]
fn list_and_text_headers_stay_small() {
    use crate::storage::{Item, TextBlock};
    assert!(size_of::<Item>() <= 20);
    assert!(size_of::<TextBlock<'_>>() <= 2 * size_of::<usize>());
}

#[test]
fn sparse_listing_indexes_only_what_readers_need() -> Result<(), Error> {
    use crate::storage::BlockRow;
    let listing = format!("----\n{}----\n", "café 世界\n".repeat(1024));
    for input in [&listing, &format!("{listing}\nA following paragraph.\n")] {
        let direct = parse_direct(input, &Options::default())?;
        let original = parse(input, &Options::default())?;
        let doc = direct.document();
        let store = doc.store().ok_or("missing listing")?;
        assert!(matches!(
            store.blocks(store.root).first(),
            Some(BlockRow::Text { .. })
        ));
        assert_eq!(to_value(doc)?, to_value(original.document())?);
    }
    Ok(())
}

#[test]
fn rich_paragraphs_and_admonitions_keep_their_authored_bodies() -> Result<(), Error> {
    let source = ".Title\n[.role]\nA *styled* paragraph.\n\nNOTE: Don't lose _this_.\n\n[WARNING]\n====\nAn *important* warning.\n====\n";
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        let original = parse(source, &options)?;
        let direct = parse_direct(source, &options)?;
        let doc = direct.document();
        let expected = to_value(original.document())?;
        assert_eq!(to_value(doc)?, expected);
        assert_eq!(to_value(Document::from(doc))?, expected);
        let mut blocks = doc.blocks();
        let crate::ast::BlockKind::Admonition(note) = blocks.nth(1).ok_or("note")?.kind() else {
            return Err("expected note".into());
        };
        assert_eq!(
            note.simple_paragraph().ok_or("body")?.source_text(),
            Some("Don't lose _this_.")
        );
        assert_eq!(note.blocks().count(), 1);
    }
    Ok(())
}

#[rstest]
fn document_body_preserves_the_public_walk_through_finalization(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    use crate::ast::{BlockKind, DocumentRef, StructuralRef, TocEntryRef};

    let options = Options::builder().with_compatibility_mode(mode).build()?;
    for source in [
        "",
        "<<<\n",
        "= Book\n:sectnums:\n\n[#intro]\n== Intro\n\nA *paragraph* footnote:[One].\n\n<<<\n\nSee <<intro>>.\n",
        "* item\n+\n----\ncode\n----\n\n|===\n|A |B\n|===\n",
    ] {
        let direct = parse_direct(source, &options)?;
        let session = Registry::default().start_session(source, &options)?;
        let check = |doc: DocumentRef<'_>| -> Result<(), Error> {
            let expected = direct.document();
            let walk = |doc: DocumentRef<'_>| {
                doc.descendants()
                    .filter_map(|node| {
                        let StructuralRef::Block(block) = node else {
                            return None;
                        };
                        let at = block.location();
                        Some((at.absolute_start(), at.absolute_end()))
                    })
                    .collect::<Vec<_>>()
            };
            assert_eq!(walk(doc), walk(expected), "{source}");
            assert_eq!(to_value(doc)?, to_value(expected)?, "{source}");
            assert_eq!(doc.footnotes().count(), expected.footnotes().count());
            assert!(
                doc.toc_entries()
                    .map(TocEntryRef::id)
                    .eq(expected.toc_entries().map(TocEntryRef::id))
            );
            if source.contains("<<<") {
                assert!(doc.descendants().any(|node| matches!(node, StructuralRef::Block(b) if matches!(b.kind(), BlockKind::PageBreak(_)))));
            }
            if source.contains("<<intro>>") {
                assert!(doc.references().contains("intro"));
                assert_eq!(doc.footnotes().count(), 1);
            }
            Ok(())
        };
        check(session.unfinished_document())?;
        let edited = session.finish()?;
        check(edited.document())?;
        assert_eq!(direct.warnings(), edited.warnings());
        if source == "<<<\n" {
            // A row that only points to the same node would buy nothing.
            for parsed in [&direct, &edited] {
                assert!(matches!(parsed.document().node.blocks, Body::Nodes(_)));
            }
        }
    }
    Ok(())
}

#[rstest]
fn sparse_preparation_preserves_unedited_blocks_and_numbered_sections(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    use crate::{
        CaptionKind,
        ast::{DocumentRef, StructuralRef},
        extensions::{
            DisplayLabel, Extension, InlineConversionContext, InlineInvocation, InlineMatcher,
            InlineSpec, PrepareOptions, PreparedDocument,
        },
    };
    let mut builder = Registry::builder();
    builder.register(Extension::inline_macro(
        "mark",
        InlineMatcher::Short,
        |_: &InlineInvocation<'_>, _: &mut InlineConversionContext<'_>| {
            Ok(InlineSpec::Text("expanded".into()))
        },
    ))?;
    let registry = builder.build();
    let options = Options::builder()
        .with_compatibility_mode(mode)
        .with_extension_registry(registry.clone())
        .build()?;
    let source = "= Guide\n:sectnums:\n\n[#intro]\n== Introduction\n\nFirst.\n\n* One\n* Two\n\n----\ncode\n----\n\n|===\n|one |two\n|===\n\n====\nInside.\n\nAnother *paragraph*.\n====\n\n.Picture\nimage::a.svg[]\n\n== End\n\nmark:[convert]\n\nAfter.";
    let parsed = parse_direct(source, &options)?;
    let original = parsed.document();
    let settings = PrepareOptions::new("html").with_registry(&registry);
    let (prepared, _) = PreparedDocument::prepare(original, &settings, |_| DisplayLabel::Title)?;
    let doc = prepared.document();
    assert!(matches!(doc.node.blocks, Body::Prepared(_)));
    let walk = |doc: DocumentRef<'_>| {
        doc.descendants()
            .filter_map(|node| {
                let StructuralRef::Block(block) = node else {
                    return None;
                };
                let location = block.location();
                Some((location.absolute_start(), location.absolute_end()))
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(walk(doc), walk(original));
    assert_eq!(
        doc.references()
            .get("intro")
            .ok_or("section")?
            .section_number(),
        Some("1")
    );
    assert_eq!(doc.highest_caption_number(CaptionKind::Figure), 1);
    let json = to_value(doc)?;
    let before = to_value(original)?;
    let unchanged = before.pointer("/blocks/0").ok_or("first section")?;
    assert_eq!(json.pointer("/blocks/0"), Some(unchanged));
    assert_eq!(json, to_value(Document::from(doc))?);
    Ok(())
}

fn check_inline_search(content: ContentRef<'_>) -> Result<(), Error> {
    let len = content.inlines().len();
    for stop in 0..=len {
        let mut reference = content.inlines();
        let mut nodes = content.inlines();
        let mut visited = 0;
        let found = nodes.find_map(|node| {
            assert!(
                reference
                    .next()
                    .is_some_and(|expected| node.same_value(expected))
            );
            visited += 1;
            (visited > stop).then_some(visited)
        });
        assert_eq!(found, (stop < len).then_some(stop + 1));
        assert_eq!(visited, (stop + 1).min(len));
        assert_eq!(nodes.len(), reference.len());
        for node in nodes.rev() {
            assert!(node.same_value(reference.next_back().ok_or("missing inline")?));
        }
        assert_eq!(reference.len(), 0);
    }
    Ok(())
}

#[test]
fn inline_search_stops_at_the_match_and_resumes_after_it() -> Result<(), Error> {
    use crate::ast::BlockKind;

    let options = Options::default();
    let fragment = parse_inline("First *bold* last.", &options)?;
    check_inline_search(fragment.content())?;
    let parsed = parse_direct(
        "First *bold* last.\n\nText footnote:[note] after.",
        &options,
    )?;
    for block in parsed.document().blocks() {
        let BlockKind::Paragraph(p) = block.kind() else {
            return Err("expected paragraph".into());
        };
        check_inline_search(p.content())?;
    }
    Ok(())
}

#[rstest]
fn shared_paragraph_reads_match_the_editable_document(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    use crate::{
        ast::{BlockKind, DocumentRef},
        extensions::{
            DisplayLabel, Extension, InlineConversionContext, InlineInvocation, InlineMatcher,
            InlineSpec, PrepareOptions, PreparedDocument,
        },
    };
    let mut builder = Registry::builder();
    builder.register(Extension::inline_macro(
        "mark",
        InlineMatcher::Short,
        |call: &InlineInvocation<'_>, context: &mut InlineConversionContext<'_>| {
            let count = context.increment("marks");
            context.warn(format!("{count} {}", call.body));
            Ok(if call.body.is_empty() {
                InlineSpec::Sequence(Vec::new())
            } else {
                InlineSpec::from([
                    InlineSpec::Strong(format!("{count} {}", call.body)),
                    InlineSpec::LineBreak,
                    InlineSpec::Emphasis("end".into()),
                ])
            })
        },
    ))?;
    let registry = builder.build();
    let options = Options::builder()
        .with_compatibility_mode(mode)
        .with_extension_registry(registry.clone())
        .build()?;
    let source = "mark:[]\n\nπ *bold* mark:[one] mark:[] _after_ mark:[two].\n\n[#named]\nAnchor mark:[three].\n\nBefore *nested mark:[four]* after.\n\nmark:[]mark:[five]mark:[]mark:[]mark:[six]mark:[]";
    let parsed = parse_direct(source, &options)?;
    let original = parsed.document();
    let before = to_value(original)?;
    // The editable model runs the ordinary recursive expansion on every call.
    let model = Document::from(original);
    let settings = PrepareOptions::new("html").with_registry(&registry);
    let (expected, known) =
        PreparedDocument::prepare(DocumentRef::from(&model), &settings, |_| {
            DisplayLabel::Title
        })?;
    let (prepared, warnings) =
        PreparedDocument::prepare(original, &settings, |_| DisplayLabel::Title)?;
    let doc = prepared.document();
    assert_eq!(warnings.len(), 12);
    assert_eq!(warnings, known);
    assert_eq!(to_value(doc)?, to_value(expected.document())?);
    assert_eq!(to_value(Document::from(doc))?, to_value(doc)?);
    assert_eq!(to_value(original)?, before);
    assert_eq!(doc.blocks().count(), 5);
    for (actual, reference) in doc.blocks().zip(expected.document().blocks()) {
        let (BlockKind::Paragraph(p), BlockKind::Paragraph(q)) = (actual.kind(), reference.kind())
        else {
            return Err("expected paragraphs".into());
        };
        assert_eq!(p.source_text(), q.source_text());
        assert_eq!(p.location(), q.location());
        assert_eq!(p.content(), q.content());
        check_inline_search(p.content())?;
        let inlines = p.content().inlines();
        assert_eq!(inlines.len(), q.content().inlines().len());
        for (index, node) in q.content().inlines().enumerate() {
            let forward = inlines.clone().nth(index).ok_or("forward")?;
            let back = inlines
                .clone()
                .nth_back(inlines.len() - index - 1)
                .ok_or("backward")?;
            assert!(forward.same_value(node) && back.same_value(node));
            assert_eq!(forward.location(), node.location());
        }
        let mut both = inlines.clone();
        let mut expected = q.content().inlines();
        while both.len() > 0 {
            assert!(
                both.next()
                    .ok_or("first")?
                    .same_value(expected.next().ok_or("first")?)
            );
            if let Some(last) = both.next_back() {
                assert!(last.same_value(expected.next_back().ok_or("last")?));
            }
        }
        assert_eq!(expected.len(), 0);
    }
    Ok(())
}
