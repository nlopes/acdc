use std::borrow::Cow;

use acdc_parser::{
    CompatibilityMode, Options, ParseResult, SafeMode, WarningKind,
    ast::{
        BlockKind, BlockRef, ContentRef, DocumentRef, ElementIdRef, HeaderRef, IdOrigin,
        InlineKind, ReferenceTargetRef, StructuralRef, TocEntryRef,
    },
    extensions::{
        BlockBuilder, BlockContext, DocumentEditor, Extension, ProcessorError, Registry,
        TreeProcessor,
    },
    parse, parse_file,
};

type Error = Box<dyn std::error::Error>;

const MODES: [CompatibilityMode; 2] = [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft];

#[test]
fn section_identity_uses_the_settings_at_each_heading() -> Result<(), Error> {
    for mode in MODES {
        let parsed = parse(
            include_str!("../../fixtures/tests/section_id_controls.adoc"),
            &Options::builder().with_compatibility_mode(mode).build()?,
        )?;
        let document = parsed.document();
        let ids: Vec<_> = document.toc_entries().map(TocEntryRef::id).collect();
        assert_eq!(
            ids,
            [
                "custom_same-words-2",
                "custom_same-words-3",
                "emptywords",
                "emptywords2",
                "FINAL.tail.words",
                "FINAL.tail.words.2",
                "authored_id",
                "",
                "2",
            ],
        );
        for id in ids {
            assert!(document.references().contains(id), "{id}");
        }
        let paragraph = document
            .blocks()
            .filter_map(|block| {
                if let BlockKind::Paragraph(paragraph) = block.kind() {
                    Some(paragraph)
                } else {
                    None
                }
            })
            .find(|paragraph| {
                paragraph
                    .content()
                    .inlines()
                    .any(|inline| matches!(inline.kind(), InlineKind::CrossReference(_)))
            })
            .ok_or("missing forward references")?;
        let targets: Vec<_> = paragraph
            .content()
            .inlines()
            .filter_map(|inline| {
                if let InlineKind::CrossReference(xref) = inline.kind() {
                    Some(xref.target())
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(
            targets,
            ["custom_same-words-2", "emptywords", "FINAL.tail.words"]
        );
        assert!(parsed.warnings().is_empty(), "{:?}", parsed.warnings());
    }
    Ok(())
}

#[test]
fn separators_preserve_literal_underscores_and_prefix_case() -> Result<(), Error> {
    for mode in MODES {
        for (prefix, separator, expected) in [
            ("PREFIX_", "-", "PREFIX_über_word-a-b"),
            ("", ".", "über_word.a.b"),
            ("", "", "über_worda-b"),
            ("UP-", "--", "UP-über_word-a-b"),
            ("", "é", "über_wordéaéb"),
        ] {
            let source = format!(
                "= T\n:idprefix: {prefix}\n:idseparator: {separator}\n\n== Über_word A-B\n"
            );
            let parsed = parse(
                &source,
                &Options::builder().with_compatibility_mode(mode).build()?,
            )?;
            assert_eq!(
                parsed
                    .document()
                    .toc_entries()
                    .next()
                    .ok_or("missing heading")?
                    .id(),
                expected
            );
        }
    }
    Ok(())
}

#[test]
fn collision_suffixes_follow_the_current_separator() -> Result<(), Error> {
    for mode in MODES {
        let parsed = parse(
            "= T\n:idprefix:\n:idseparator: -\n\n== Same\n\n== Same\n\n:idseparator: .\n\n== Same\n\n== Same\n\n:idseparator:\n\n== Same\n\n:idprefix!:\n:idseparator!:\n\n== Same\n",
            &Options::builder().with_compatibility_mode(mode).build()?,
        )?;
        assert_eq!(
            parsed
                .document()
                .toc_entries()
                .map(TocEntryRef::id)
                .collect::<Vec<_>>(),
            ["same", "same-2", "same.2", "same.3", "same2", "_same"]
        );
    }
    Ok(())
}

#[test]
fn nested_headings_keep_their_own_settings() -> Result<(), Error> {
    for mode in MODES {
        let parsed = parse(
            "= T\n:idprefix: parent_\n:idseparator: -\n\n== Parent Words\n\n:idprefix: child.\n:idseparator: .\n\n=== Child Words\n\n[cols=a]\n|===\n|== Cell Words\n\ncell\n|===\n\n== Tail Words\n",
            &Options::builder().with_compatibility_mode(mode).build()?,
        )?;
        let document = parsed.document();
        assert_eq!(
            document
                .toc_entries()
                .map(TocEntryRef::id)
                .collect::<Vec<_>>(),
            [
                "parent_parent-words",
                "child.child.words",
                "child.tail.words"
            ]
        );
        assert!(document.references().contains("child.cell.words"));
    }
    Ok(())
}

#[test]
fn included_and_table_headings_use_their_declaration_context() -> Result<(), Error> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/tests/section_id_contexts.adoc");
    for mode in MODES {
        let parsed = parse_file(
            &path,
            &Options::builder()
                .with_safe_mode(SafeMode::Unsafe)
                .with_compatibility_mode(mode)
                .build()?,
        )?;
        let document = parsed.document();
        assert_eq!(
            document
                .toc_entries()
                .map(TocEntryRef::id)
                .collect::<Vec<_>>(),
            [
                "Before_parent-words",
                "Nested.included.words",
                "Nested.tail.words"
            ]
        );
        for id in [
            "Before_parent-words",
            "Nested.included.words",
            "Nested.cell.words",
            "Nested.tail.words",
        ] {
            assert!(document.references().contains(id), "{id}");
        }
        assert!(parsed.warnings().is_empty(), "{:?}", parsed.warnings());
    }
    Ok(())
}

#[test]
fn custom_id_settings_apply_to_setext_headings() -> Result<(), Error> {
    let parsed = parse(
        "= T\n:idprefix: SET_\n:idseparator: -\n\nSame Words\n----------\n\n== Same Words\n",
        &Options::default(),
    )?;
    assert_eq!(
        parsed
            .document()
            .toc_entries()
            .map(TocEntryRef::id)
            .collect::<Vec<_>>(),
        ["SET_same-words", "SET_same-words-2"]
    );
    Ok(())
}

const SECTIDS_UNSET: &str = concat!(
    "= Doc\n",
    ":sectids!:\n",
    ":toc:\n",
    "\n",
    "== Plain section\n",
    "\n",
    "See <<_plain_section>>, <<explicit>> and <<_later_section>>.\n",
    "\n",
    "[[explicit]]\n",
    "== Explicit id\n",
    "\n",
    "[discrete]\n",
    "== Discrete heading\n",
    "\n",
    "=== Nested plain\n",
    "\n",
    ":sectids:\n",
    "\n",
    "== Later section\n",
    "\n",
    "[discrete]\n",
    "== Later discrete\n",
);

/// With `sectids` unset, headings without an explicit ID get none and register no reference.
/// Setting `sectids` again restores generated IDs for the headings that follow, as in Asciidoctor.
#[test]
fn unset_sectids_leave_headings_without_generated_ids() -> Result<(), Error> {
    for mode in MODES {
        let parsed = parse(
            SECTIDS_UNSET,
            &Options::builder().with_compatibility_mode(mode).build()?,
        )?;
        let document = parsed.document();
        assert_eq!(
            document
                .toc_entries()
                .map(TocEntryRef::id)
                .collect::<Vec<_>>(),
            ["", "explicit", "", "_later_section"],
            "{mode:?}"
        );
        let section_ids: Vec<_> = document
            .blocks()
            .filter_map(|block| {
                if let BlockKind::Section(section) = block.kind() {
                    Some(section.metadata().id().map(ElementIdRef::as_str))
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(
            section_ids,
            [None, Some("explicit"), Some("_later_section")],
            "{mode:?}"
        );
        let references = document.references();
        for id in ["explicit", "_later_section", "_later_discrete"] {
            assert!(
                references.contains(id),
                "{mode:?}: {id} should be registered"
            );
        }
        for id in ["_plain_section", "_discrete_heading", "_nested_plain"] {
            assert!(
                !references.contains(id),
                "{mode:?}: {id} must not be registered with sectids unset"
            );
        }
    }
    Ok(())
}

/// Headings without an ID take no part in collision suffixes; discrete headings
/// with generated IDs do. The prefix and separator in effect at each heading
/// apply to discrete headings too. All of this matches Asciidoctor.
#[test]
fn unset_sectids_skip_collision_suffixes_and_keep_id_settings() -> Result<(), Error> {
    for mode in MODES {
        let parsed = parse(
            concat!(
                "= Doc\n",
                "\n",
                "== Same\n",
                "\n",
                ":sectids!:\n",
                "\n",
                "== Same\n",
                "\n",
                "[discrete]\n",
                "== Same\n",
                "\n",
                ":sectids:\n",
                "\n",
                "== Same\n",
                "\n",
                "[discrete]\n",
                "== Same\n",
                "\n",
                ":idprefix: pre-\n",
                ":idseparator: -\n",
                "\n",
                "[discrete]\n",
                "== Other words\n",
            ),
            &Options::builder().with_compatibility_mode(mode).build()?,
        )?;
        let document = parsed.document();
        assert_eq!(
            document
                .toc_entries()
                .map(TocEntryRef::id)
                .collect::<Vec<_>>(),
            ["_same", "", "_same_2"],
            "{mode:?}"
        );
        let mut discrete_ids = Vec::new();
        for node in document.descendants() {
            if let StructuralRef::Block(block) = node
                && let BlockKind::DiscreteHeading(heading) = block.kind()
            {
                discrete_ids.push(heading.effective_id().map(Cow::into_owned));
            }
        }
        assert_eq!(
            discrete_ids,
            [
                None,
                Some("_same_3".to_owned()),
                Some("pre-other-words".to_owned())
            ],
            "{mode:?}"
        );
        for id in ["_same", "_same_2", "_same_3", "pre-other-words"] {
            assert!(document.references().contains(id), "{mode:?}: {id}");
        }
        assert!(!document.references().contains("_same_4"), "{mode:?}");
    }
    Ok(())
}

/// A natural-title reference to a heading without an ID stays unresolved, as in
/// Asciidoctor. An explicit ID keeps its natural title.
#[test]
fn unset_sectids_leave_natural_titles_unresolved() -> Result<(), Error> {
    for mode in MODES {
        let parsed = parse(
            "= Doc\n:sectids!:\n\n== Plain section\n\nSee <<Plain section>> and <<Named section>>.\n\n[#named]\n== Named section\n",
            &Options::builder().with_compatibility_mode(mode).build()?,
        )?;
        let document = parsed.document();
        let Some(BlockKind::Section(section)) = document.blocks().next().map(BlockRef::kind) else {
            return Err("expected section".into());
        };
        assert_eq!(section.effective_id(), None, "{mode:?}");
        assert_eq!(section.resolve_id(), "_plain_section", "{mode:?}");
        let paragraph = section
            .blocks()
            .find_map(|block| {
                if let BlockKind::Paragraph(paragraph) = block.kind() {
                    Some(paragraph)
                } else {
                    None
                }
            })
            .ok_or("missing paragraph")?;
        let targets: Vec<_> = paragraph
            .content()
            .inlines()
            .filter_map(|inline| {
                if let InlineKind::CrossReference(xref) = inline.kind() {
                    Some(xref.target())
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(targets, ["Plain section", "named"], "{mode:?}");
        assert_eq!(parsed.warnings().len(), 1, "{mode:?}");
    }
    Ok(())
}

fn plain_text(content: ContentRef<'_>) -> String {
    content
        .inlines()
        .filter_map(|inline| {
            if let InlineKind::Plain(plain) = inline.kind() {
                Some(plain.text())
            } else if let InlineKind::Raw(raw) = inline.kind() {
                Some(raw.text())
            } else {
                None
            }
        })
        .collect()
}

fn toc_titles_and_numbers(document: DocumentRef<'_>) -> Vec<(String, Option<String>)> {
    document
        .toc_entries()
        .map(|entry| {
            (
                entry.title().map(plain_text).unwrap_or_default(),
                entry.number().map(str::to_owned),
            )
        })
        .collect()
}

// SC-616
/// Repairing the catalogs after an edit that leaves the sections alone keeps the
/// section category and number of a named section that follows a section without
/// an ID in an `AsciiDoc` table cell.
#[test]
fn rebuild_keeps_named_section_numbers_after_an_id_less_cell_section() -> Result<(), Error> {
    for mode in MODES {
        let source = concat!(
            "= Doc\n",
            ":sectnums:\n",
            ":sectids!:\n",
            "\n",
            "[cols=a]\n",
            "|===\n",
            "|\n",
            "== In cell\n",
            "|===\n",
            "\n",
            "See <<named>>.\n",
            "\n",
            "[#named]\n",
            "== Named\n",
        );
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        let parsed = parse(source, &options)?;
        let parsed_named = parsed
            .document()
            .references()
            .get("named")
            .ok_or("named target after parsing")?;
        let expected = (
            parsed_named.section_category(),
            parsed_named.section_number(),
        );
        assert_eq!(expected, (Some("section"), Some("1")), "{mode:?}");

        let edited = edit(source, &options, InsertBefore(BlockContext::Paragraph))?;
        let named = edited
            .document()
            .references()
            .get("named")
            .ok_or("named target after rebuilding")?;
        assert_eq!(
            (named.section_category(), named.section_number()),
            expected,
            "{mode:?}: rebuilding an unchanged document must keep the named section's number"
        );
    }
    Ok(())
}

// SC-617
/// Repairing the catalogs after an edit that leaves the sections alone keeps the
/// custom `reftext` of a section without an ID in its TOC entry.
#[test]
fn rebuild_keeps_custom_toc_reftext_of_an_id_less_section() -> Result<(), Error> {
    for mode in MODES {
        let source = "= Doc\n:sectids!:\n\n[reftext=Custom]\n== Target\n";
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        let parsed = parse(source, &options)?;
        let labels = |document: DocumentRef<'_>| -> Vec<Option<String>> {
            document
                .toc_entries()
                .map(|entry| entry.xreflabel().map(plain_text))
                .collect()
        };
        let parsed_labels = labels(parsed.document());
        assert_eq!(parsed_labels, [Some("Custom".to_owned())], "{mode:?}");

        let edited = edit(source, &options, InsertBefore(BlockContext::Section))?;
        assert_eq!(
            labels(edited.document()),
            parsed_labels,
            "{mode:?}: rebuilding an unchanged document must keep the TOC reftext"
        );
    }
    Ok(())
}

// SC-618
/// Removing a section without an ID keeps each remaining TOC entry's number with
/// its own section. Repair keeps surviving numbers instead of renumbering.
#[test]
fn removing_an_id_less_section_keeps_toc_numbers_with_their_sections() -> Result<(), Error> {
    for mode in MODES {
        let source = "= Doc\n:sectnums:\n:sectids!:\n\n== A\n\n== B\n";
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        let parsed = parse(source, &options)?;
        assert_eq!(
            toc_titles_and_numbers(parsed.document()),
            [
                ("A".to_owned(), Some("1".to_owned())),
                ("B".to_owned(), Some("2".to_owned())),
            ],
            "{mode:?}"
        );

        let edited = edit(source, &options, RemoveFirstSection)?;
        assert_eq!(
            toc_titles_and_numbers(edited.document()),
            [("B".to_owned(), Some("2".to_owned()))],
            "{mode:?}: each TOC entry must keep its own section's number"
        );
    }
    Ok(())
}

/// Parse `source` with one tree processor, which edits the document and so
/// repairs its catalogs.
fn edit(
    source: &str,
    options: &Options,
    processor: impl TreeProcessor + Clone + Send + Sync + 'static,
) -> Result<ParseResult, Error> {
    let mut builder = Registry::builder();
    builder.register(Extension::tree_processor("edit", processor))?;
    Ok(builder.build().start_session(source, options)?.finish()?)
}

/// Inserts a paragraph before the first block of one context, leaving the
/// sections alone.
#[derive(Clone)]
struct InsertBefore(BlockContext);

impl TreeProcessor for InsertBefore {
    fn process(&mut self, editor: &mut DocumentEditor<'_>) -> Result<(), ProcessorError> {
        let target = editor
            .query()
            .select(self.0)
            .next()
            .map(|view| view.target().clone());
        if let Some(target) = target {
            editor.insert_before(&target, BlockBuilder::paragraph("Inserted."))?;
        }
        Ok(())
    }
}

/// Removes the first section.
#[derive(Clone)]
struct RemoveFirstSection;

impl TreeProcessor for RemoveFirstSection {
    fn process(&mut self, editor: &mut DocumentEditor<'_>) -> Result<(), ProcessorError> {
        let target = editor
            .query()
            .select(BlockContext::Section)
            .next()
            .map(|view| view.target().clone());
        if let Some(target) = target {
            editor.remove_section(&target)?;
        }
        Ok(())
    }
}

// SC-615
/// `BlockRef::id()` reads the ID the parser generated for a discrete heading, as
/// for a section.
#[test]
fn block_ids_include_generated_discrete_heading_ids() -> Result<(), Error> {
    for mode in MODES {
        let parsed = parse(
            "= Doc\n\n[discrete]\n== Same\n\n== Same\n\n:sectids!:\n\n[discrete]\n== Plain\n",
            &Options::builder().with_compatibility_mode(mode).build()?,
        )?;
        let ids: Vec<_> = parsed
            .document()
            .descendants()
            .filter_map(|node| {
                if let StructuralRef::Block(block) = node
                    && matches!(
                        block.kind(),
                        BlockKind::Section(_) | BlockKind::DiscreteHeading(_)
                    )
                {
                    Some(block.metadata().id().map(|id| (id.as_str(), id.origin())))
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(
            ids,
            [
                Some(("_same", IdOrigin::Generated)),
                Some(("_same_2", IdOrigin::Generated)),
                None,
            ],
            "{mode:?}"
        );
    }

    Ok(())
}

#[test]
fn auxiliary_anchors_stay_in_headings_and_out_of_the_catalog() -> Result<(), Error> {
    let source = concat!(
        "= [[top,Extra]]Doc: Subtitle[[end]] [[book]]\n\n",
        "See <<book>>, <<top>>, <<primary>>, <<_generated>> and <<body>>.\n\n",
        "== [[first]][[second]]Generated\n\n",
        "[#primary]\n== Section[[alias,Other]]\n\n",
        "[discrete]\n== **[[nested]]Aside**\n\n",
        "An inline [[body,Body]] anchor.\n",
    );
    for mode in MODES {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        for parsed in [
            parse(source, &options)?,
            edit(source, &options, InsertBefore(BlockContext::Paragraph))?,
        ] {
            let document = parsed.document();
            let anchors: Vec<_> = document
                .content_occurrences()
                .flat_map(|field| field.content().inlines())
                .filter_map(|inline| {
                    let InlineKind::Anchor(anchor) = inline.kind() else {
                        return None;
                    };
                    Some(anchor.id())
                })
                .collect();
            assert_eq!(
                anchors,
                ["top", "end", "first", "second", "alias", "nested", "body"]
            );
            let refs = document.references();
            for id in ["top", "end", "first", "second", "alias", "nested"] {
                assert!(!refs.contains(id), "{mode:?} registered auxiliary ID {id}");
            }
            for id in ["book", "_generated", "primary", "_aside", "body"] {
                assert!(refs.contains(id), "{mode:?} missing {id}");
            }
            assert!(
                matches!(parsed.warnings(), [warning]
                    if matches!(&warning.kind, WarningKind::UnresolvedReference { target } if target == "top")
                ),
                "{mode:?} {:?}",
                parsed.warnings()
            );
        }
    }
    Ok(())
}

#[test]
fn auxiliary_anchors_do_not_hide_cross_references_in_headings() -> Result<(), Error> {
    let source = "= [[top]]Doc\n\n== [[alias,Extra]]See <<missing>>\n\nSee <<Extra>>.\n";
    for mode in MODES {
        let parsed = parse(
            source,
            &Options::builder().with_compatibility_mode(mode).build()?,
        )?;
        let missing: Vec<_> = parsed
            .warnings()
            .iter()
            .filter_map(|warning| {
                if let WarningKind::UnresolvedReference { target } = &warning.kind {
                    Some(target.as_str())
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(missing, ["missing", "Extra"], "{mode:?}");
    }
    Ok(())
}

/// Headings whose title ends with `<space>[[id]]`, with `sectids` set and unset.
const TRAILING_ANCHORS: &str = concat!(
    "See <<myid>>, <<Ref Text>> and <<disc>>.\n",
    "\n",
    "== Target [[myid]]\n",
    "\n",
    "== With label [[withref,  Ref Text]]\n",
    "\n",
    "[reftext=Attr]\n",
    "== Override [[ovr,Over *ride*]]\n",
    "\n",
    "[reftext=Kept]\n",
    "== Keep [[keep]]   \n",
    "\n",
    "[#explicit]\n",
    "== Explicit [[ignored]]\n",
    "\n",
    "== No space[[nospace]]\n",
    "\n",
    "== Escaped \\[[escaped]]\n",
    "\n",
    "== Middle [[middle]] text\n",
    "\n",
    "[discrete]\n",
    "== Discrete [[disc]]\n",
);

// SC-614
/// An anchor at the end of a heading line gives the heading its ID, as in
/// Asciidoctor, whether `sectids` is set or not. Its label replaces `reftext`.
/// The anchor must follow a space and must not be escaped. A heading with an explicit ID keeps the anchor in its title.
#[test]
fn trailing_anchors_give_headings_their_ids() -> Result<(), Error> {
    for mode in MODES {
        for (sectids, unnamed) in [(":sectids:", false), (":sectids!:", true)] {
            let source = format!("= Doc\n{sectids}\n\n{TRAILING_ANCHORS}");
            let parsed = parse(
                &source,
                &Options::builder().with_compatibility_mode(mode).build()?,
            )?;
            let document = parsed.document();
            let generated = |id: &'static str| if unnamed { "" } else { id };
            assert_eq!(
                document
                    .toc_entries()
                    .map(TocEntryRef::id)
                    .collect::<Vec<_>>(),
                [
                    "myid",
                    "withref",
                    "ovr",
                    "keep",
                    "explicit",
                    generated("_no_space"),
                    generated("_escaped_escaped"),
                    generated("_middle_text"),
                ],
                "{mode:?} {sectids}"
            );
            let titles: Vec<_> = toc_titles_and_numbers(document)
                .into_iter()
                .map(|(title, _)| title)
                .collect();
            assert_eq!(
                titles,
                [
                    "Target",
                    "With label",
                    "Override",
                    "Keep",
                    "Explicit ",
                    "No space",
                    "Escaped [[escaped]]",
                    "Middle  text",
                ],
                "{mode:?} {sectids}"
            );
            let label = |id| {
                document
                    .references()
                    .get(id)
                    .and_then(ReferenceTargetRef::xreflabel)
                    .map(plain_text)
            };
            assert_eq!(label("withref").as_deref(), Some("Ref Text"));
            assert_eq!(label("ovr").as_deref(), Some("Over "), "{mode:?}");
            assert_eq!(label("keep").as_deref(), Some("Kept"), "{mode:?}");
            assert_eq!(label("myid"), None, "{mode:?}");

            let mut heading_ids = Vec::new();
            for node in document.descendants() {
                if let StructuralRef::Block(block) = node
                    && matches!(block.kind(), BlockKind::DiscreteHeading(_))
                {
                    heading_ids.push(block.metadata().id().map(|id| (id.as_str(), id.origin())));
                }
            }
            assert_eq!(heading_ids, [Some(("disc", IdOrigin::Explicit))]);

            let targets: Vec<_> = document
                .blocks()
                .find_map(|block| {
                    if let BlockKind::Paragraph(paragraph) = block.kind() {
                        Some(paragraph)
                    } else {
                        None
                    }
                })
                .ok_or("missing paragraph")?
                .content()
                .inlines()
                .filter_map(|inline| {
                    if let InlineKind::CrossReference(xref) = inline.kind() {
                        Some(xref.target())
                    } else {
                        None
                    }
                })
                .collect();
            assert_eq!(targets, ["myid", "withref", "disc"], "{mode:?} {sectids}");
            assert!(parsed.warnings().is_empty(), "{:?}", parsed.warnings());
        }
    }
    Ok(())
}

// SC-614
/// Setext headings take a trailing anchor as their ID too, as in Asciidoctor.
#[test]
fn trailing_anchors_name_setext_headings() -> Result<(), Error> {
    let parsed = parse(
        "= Doc\n:sectids!:\n\nSee <<setext>>.\n\nSetext title [[setext]]\n-----------------------\n",
        &Options::default(),
    )?;
    let document = parsed.document();
    let Some(BlockKind::Section(section)) = document.blocks().nth(1).map(BlockRef::kind) else {
        return Err("expected section".into());
    };
    assert_eq!(section.effective_id().as_deref(), Some("setext"));
    assert_eq!(
        section.title().map(plain_text).as_deref(),
        Some("Setext title")
    );
    assert_eq!(
        document
            .toc_entries()
            .map(TocEntryRef::id)
            .collect::<Vec<_>>(),
        ["setext"]
    );
    assert!(parsed.warnings().is_empty(), "{:?}", parsed.warnings());
    Ok(())
}

#[test]
fn symmetric_headings_follow_compatibility_mode() -> Result<(), Error> {
    let source = "= Doc =\n\n[discrete]\n== Aside ==\n\n\
                  == Closing Title  ==\n\n## Hash\t##\n\n\
                  == Longer ===\n\n== Shorter =\n\n== Other ##\n\n== Joined==\n\n\
                  == ==\n\n== Anchored [[an]] ==\n\nSee <<an>>.\n";
    for mode in MODES {
        let parsed = parse(
            source,
            &Options::builder().with_compatibility_mode(mode).build()?,
        )?;
        let document = parsed.document();
        let compatible = mode == CompatibilityMode::Asciidoctor;
        check_closing_markers(source, &parsed, mode)?;
        let title = document
            .header()
            .and_then(HeaderRef::title)
            .ok_or("title")?;
        assert_eq!(plain_text(title), if compatible { "Doc" } else { "Doc =" });
        let Some(BlockKind::DiscreteHeading(discrete)) =
            document.blocks().next().map(BlockRef::kind)
        else {
            return Err("expected discrete heading".into());
        };
        assert_eq!(
            plain_text(discrete.title().ok_or("discrete title")?),
            if compatible { "Aside" } else { "Aside ==" }
        );
        let titles: Vec<_> = toc_titles_and_numbers(document)
            .into_iter()
            .map(|(title, _)| title)
            .collect();
        assert_eq!(
            titles,
            [
                if compatible {
                    "Closing Title"
                } else {
                    "Closing Title  =="
                },
                if compatible { "Hash" } else { "Hash\t##" },
                "Longer ===",
                "Shorter =",
                "Other ##",
                "Joined==",
                "==",
                if compatible {
                    "Anchored"
                } else {
                    "Anchored  =="
                },
            ],
            "{mode:?}"
        );
        let last = document.toc_entries().last().ok_or("anchored section")?;
        assert_eq!(last.id(), if compatible { "an" } else { "_anchored" });
        assert_eq!(document.references().contains("an"), compatible, "{mode:?}");
    }
    Ok(())
}

fn check_closing_markers(
    source: &str,
    parsed: &ParseResult,
    mode: CompatibilityMode,
) -> Result<(), Error> {
    let mut markers = Vec::new();
    let mut unresolved = Vec::new();
    for warning in parsed.warnings() {
        if let WarningKind::UnresolvedReference { target } = &warning.kind {
            unresolved.push(target.as_str());
            continue;
        }
        let location = &warning
            .source_location()
            .ok_or("missing marker location")?
            .location;
        let marker = source
            .get(location.absolute_start..=location.absolute_end)
            .ok_or("marker span")?;
        markers.push((location.start.line, location.start.column, marker));
        assert_eq!(warning.kind, WarningKind::DeprecatedHeadingMarker { mode });
        let message = warning.kind.to_string();
        if mode == CompatibilityMode::Asciidoctor {
            assert!(
                message.contains("unnecessary") && message.contains("stabilizes"),
                "{message}"
            );
        } else {
            assert!(
                message.contains("deprecated") && message.contains("title text"),
                "{message}"
            );
        }
        assert!(
            warning
                .advice()
                .is_some_and(|advice| advice.contains("Remove"))
        );
    }
    // Draft keeps the closing marker, so [[an]] remains inside the title.
    if mode == CompatibilityMode::Draft {
        assert_eq!(unresolved, ["an"]);
    } else {
        assert!(unresolved.is_empty(), "{unresolved:?}");
    }
    assert_eq!(
        markers,
        [
            (1, 7, "="),
            (4, 10, "=="),
            (6, 19, "=="),
            (8, 9, "##"),
            (20, 20, "==")
        ],
        "{mode:?}"
    );
    Ok(())
}
