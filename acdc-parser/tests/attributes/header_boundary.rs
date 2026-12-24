//! Where the document header ends in each compatibility mode.
//!
//! Asciidoctor mode follows asciidoctor: empty lines before the document
//! title are ignored, so attribute entries above the title, or in a document
//! without one, stay in the header. Draft mode follows the language docs: the
//! first empty line ends the header, with or without a title. After the title,
//! the first empty line ends the header in both modes.

use acdc_parser::{
    CompatibilityMode, DocumentAttributeValue, Options,
    ast::{BlockKind, BlockRef, ContentRef, ElementIdRef, HeaderRef, InlineKind},
    parse,
};

type Error = Box<dyn std::error::Error>;

const ASCIIDOCTOR: CompatibilityMode = CompatibilityMode::Asciidoctor;
const DRAFT: CompatibilityMode = CompatibilityMode::Draft;

fn options(mode: CompatibilityMode) -> Result<Options, Error> {
    Ok(Options::builder().with_compatibility_mode(mode).build()?)
}

/// The observable header boundary: the document title, the attribute entries
/// in the end-of-header snapshot, the body attribute entries in source order,
/// and the first content block.
#[derive(Debug, PartialEq)]
struct Boundary {
    title: Option<String>,
    header: Vec<String>,
    body: Vec<String>,
    first: Option<String>,
}

fn expected(title: Option<&str>, header: &[&str], body: &[&str], first: Option<&str>) -> Boundary {
    Boundary {
        title: title.map(str::to_owned),
        header: header.iter().map(|name| (*name).to_owned()).collect(),
        body: body.iter().map(|name| (*name).to_owned()).collect(),
        first: first.map(str::to_owned),
    }
}

fn text(content: ContentRef<'_>) -> Result<String, Error> {
    let mut result = String::new();
    for inline in content.inlines() {
        let InlineKind::Plain(node) = inline.kind() else {
            return Err("unexpected title content".into());
        };
        result.push_str(node.text());
    }
    Ok(result)
}

fn label(block: BlockRef<'_>) -> Result<String, Error> {
    let kind = block.kind();
    Ok(if let BlockKind::Section(section) = kind {
        format!(
            "section {}: {}",
            section.level(),
            text(section.title().ok_or("section title")?)?
        )
    } else if matches!(kind, BlockKind::Paragraph(_)) {
        "paragraph".to_owned()
    } else if matches!(kind, BlockKind::Comment(_)) {
        "comment".to_owned()
    } else {
        "other".to_owned()
    })
}

/// Read the boundary, considering only the `names` the case declares.
fn boundary(source: &str, mode: CompatibilityMode, names: &[&str]) -> Result<Boundary, Error> {
    let parsed = parse(
        source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let document = parsed.document();
    let title = document
        .header()
        .and_then(HeaderRef::title)
        .map(text)
        .transpose()?;
    let snapshot = document.attributes();
    let header = names
        .iter()
        .filter(|name| snapshot.is_explicit(name))
        .map(|name| (*name).to_owned())
        .collect();
    let mut body = Vec::new();
    let mut first = None;
    for block in document.blocks() {
        if let BlockKind::DocumentAttribute(attribute) = block.kind() {
            body.push(attribute.name().to_owned());
        } else if first.is_none() {
            first = Some(label(block)?);
        }
    }
    Ok(Boundary {
        title,
        header,
        body,
        first,
    })
}

fn assert_boundary(
    source: &str,
    names: &[&str],
    asciidoctor: &Boundary,
    draft: &Boundary,
) -> Result<(), Error> {
    assert_eq!(
        &boundary(source, ASCIIDOCTOR, names)?,
        asciidoctor,
        "asciidoctor mode"
    );
    assert_eq!(&boundary(source, DRAFT, names)?, draft, "draft mode");
    Ok(())
}

#[test]
fn attribute_entry_before_title_keeps_the_title_only_in_asciidoctor_mode() -> Result<(), Error> {
    assert_boundary(
        ":foo: bar\n\n= Title\n\nBody\n",
        &["foo"],
        &expected(Some("Title"), &["foo"], &[], Some("paragraph")),
        &expected(None, &["foo"], &[], Some("section 0: Title")),
    )
}

#[test]
fn untitled_header_spans_one_empty_line_only_in_asciidoctor_mode() -> Result<(), Error> {
    assert_boundary(
        ":a: 1\n\n:c: 3\n\nPara\n",
        &["a", "c"],
        &expected(None, &["a", "c"], &[], Some("paragraph")),
        &expected(None, &["a"], &["c"], Some("paragraph")),
    )
}

#[test]
fn untitled_header_spans_two_empty_lines_only_in_asciidoctor_mode() -> Result<(), Error> {
    assert_boundary(
        ":a: 1\n\n\n:c: 3\n\nPara\n",
        &["a", "c"],
        &expected(None, &["a", "c"], &[], Some("paragraph")),
        &expected(None, &["a"], &["c"], Some("paragraph")),
    )
}

#[test]
fn first_empty_line_after_title_ends_the_header_in_both_modes() -> Result<(), Error> {
    let both = expected(Some("Title"), &["a"], &["c"], Some("paragraph"));
    assert_boundary(
        "= Title\n:a: 1\n\n:c: 3\n\nPara\n",
        &["a", "c"],
        &both,
        &both,
    )?;
    // Leading attribute entries and an author line do not move the boundary.
    assert_boundary(
        ":a: 1\n\n= Title\nJane Doe <jane@example.org>\n:b: 2\n\n:c: 3\n\nPara\n",
        &["a", "b", "c"],
        &expected(Some("Title"), &["a", "b"], &["c"], Some("paragraph")),
        &expected(None, &["a"], &[], Some("section 0: Title")),
    )
}

#[test]
fn untitled_attribute_entry_followed_by_paragraph() -> Result<(), Error> {
    let both = expected(None, &["a"], &[], Some("paragraph"));
    assert_boundary(":a: 1\n\nPara\n", &["a"], &both, &both)
}

const GROUP_NAMES: &[&str] = &[
    "description",
    "doctype",
    "toc",
    "sectnums",
    "icons",
    "source-highlighter",
];

#[test]
fn grouped_attributes_after_title_leave_the_header_in_both_modes() -> Result<(), Error> {
    let both = expected(
        Some("User Guide"),
        &["description"],
        &["doctype", "toc", "sectnums", "icons", "source-highlighter"],
        Some("section 1: Install"),
    );
    assert_boundary(
        "= User Guide\n:description: How to install the product.\n\n:doctype: book\n:toc: left\n:sectnums:\n\n:icons: font\n:source-highlighter: rouge\n\n== Install\n\nText.\n",
        GROUP_NAMES,
        &both,
        &both,
    )
}

#[test]
fn grouped_attributes_with_comment_lines_stay_in_the_header_in_both_modes() -> Result<(), Error> {
    let both = expected(
        Some("User Guide"),
        GROUP_NAMES,
        &[],
        Some("section 1: Install"),
    );
    assert_boundary(
        "= User Guide\n:description: How to install the product.\n// layout\n:doctype: book\n:toc: left\n:sectnums:\n// layout\n:icons: font\n:source-highlighter: rouge\n\n== Install\n\nText.\n",
        GROUP_NAMES,
        &both,
        &both,
    )
}

#[test]
fn grouped_attributes_above_title_stay_in_the_header_only_in_asciidoctor_mode() -> Result<(), Error>
{
    assert_boundary(
        ":description: How to install the product.\n\n:doctype: book\n:toc: left\n\n= User Guide\n\n== Install\n\nText.\n",
        &["description", "doctype", "toc"],
        &expected(
            Some("User Guide"),
            &["description", "doctype", "toc"],
            &[],
            Some("section 1: Install"),
        ),
        &expected(
            None,
            &["description"],
            &["doctype", "toc"],
            Some("section 0: User Guide"),
        ),
    )
}

#[test]
fn comments_and_empty_lines_before_title() -> Result<(), Error> {
    assert_boundary(
        ":a: 1\n\n// note\n\n////\nblock\n\nmore\n////\n\n:b: 2\n\n= Title\n\nBody\n",
        &["a", "b"],
        &expected(Some("Title"), &["a", "b"], &[], Some("paragraph")),
        &expected(None, &["a"], &["b"], Some("comment")),
    )
}

#[test]
fn block_metadata_and_empty_lines_before_title() -> Result<(), Error> {
    let source = "[[top]]\n\n:a: 1\n\n[role=lead]\n\n= Title\n\nBody\n";
    assert_boundary(
        source,
        &["a"],
        &expected(Some("Title"), &["a"], &[], Some("paragraph")),
        &expected(None, &[], &["a"], Some("section 0: Title")),
    )?;
    let parsed = parse(source, &Options::default())?;
    let header = parsed.document().header().ok_or("header")?;
    assert_eq!(header.id().map(ElementIdRef::as_str), Some("top"));
    assert!(header.roles().contains("lead"));
    Ok(())
}

#[test]
fn attribute_entry_between_anchor_and_title() -> Result<(), Error> {
    // Without empty lines, both modes accept the lines above the title in any
    // order. The language docs don't separate the modes here.
    let both = expected(Some("Title"), &["a"], &[], Some("paragraph"));
    assert_boundary("[[top]]\n:a: 1\n= Title\n\nBody\n", &["a"], &both, &both)?;
    // An empty line still ends the Draft header before the title.
    assert_boundary(
        "[[top]]\n:a: 1\n\n= Title\n\nBody\n",
        &["a"],
        &both,
        &expected(None, &[], &["a"], Some("section 0: Title")),
    )
}

#[rstest::rstest]
fn metadata_interleaved_with_entries_keeps_document_title(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let source = "[[top]]\n:a: 1\n// comment\n[.role]\n= Title\n\nPara\n";
    let parsed = parse(source, &options(mode)?)?;
    let doc = parsed.document();
    assert!(doc.header().ok_or("header")?.roles().contains("role"));
    assert_eq!(
        doc.header().ok_or("header")?.id().ok_or("id")?.as_str(),
        "top"
    );
    assert_eq!(
        doc.attributes()
            .get("a")
            .and_then(DocumentAttributeValue::text),
        Some("1")
    );
    Ok(())
}

#[test]
fn block_title_above_title_is_not_a_document_title() -> Result<(), Error> {
    // asciidoctor carries the block title to the body instead.
    let both = expected(None, &["a"], &[], Some("section 0: Title"));
    assert_boundary(":a: 1\n\n.Foo\n= Title\n\nBody\n", &["a"], &both, &both)
}

#[test]
fn attribute_references_resolve_in_source_order_before_title() -> Result<(), Error> {
    assert_boundary(
        ":a: 1\n:b: {a}2\n\n:c: {b}3\n\n= T {c}\n\nPara\n",
        &["a", "b", "c"],
        &expected(Some("T 123"), &["a", "b", "c"], &[], Some("paragraph")),
        &expected(None, &["a", "b"], &["c"], Some("section 0: T 123")),
    )
}

#[test]
fn whitespace_only_line_counts_as_empty() -> Result<(), Error> {
    assert_boundary(
        ":a: 1\n   \n:b: 2\n\nPara\n",
        &["a", "b"],
        &expected(None, &["a", "b"], &[], Some("paragraph")),
        &expected(None, &["a"], &["b"], Some("paragraph")),
    )
}

#[test]
fn untitled_header_comment_after_empty_line() -> Result<(), Error> {
    // Comments are part of the header in Asciidoctor mode and are not retained.
    assert_boundary(
        ":a: 1\n\n// about the paragraph\nPara\n",
        &["a"],
        &expected(None, &["a"], &[], Some("paragraph")),
        &expected(None, &["a"], &[], Some("comment")),
    )
}

#[test]
fn untitled_header_without_body() -> Result<(), Error> {
    for source in [":a: 1\n\n:b: 2", ":a: 1\n\n:b: 2\n\n\n"] {
        assert_boundary(
            source,
            &["a", "b"],
            &expected(None, &["a", "b"], &[], None),
            &expected(None, &["a"], &["b"], None),
        )?;
    }
    Ok(())
}

#[test]
fn untitled_header_before_level_one_section() -> Result<(), Error> {
    assert_boundary(
        ":toc:\n\n:sectnums:\n\n== One\n\nText\n",
        &["toc", "sectnums"],
        &expected(None, &["toc", "sectnums"], &[], Some("section 1: One")),
        &expected(None, &["toc"], &["sectnums"], Some("section 1: One")),
    )
}

#[test]
fn book_title_above_part_after_empty_line() -> Result<(), Error> {
    assert_boundary(
        ":doctype: book\n\n= Book\n\n= Part One\n\n== Chapter\n\nText\n",
        &["doctype"],
        &expected(Some("Book"), &["doctype"], &[], Some("section 0: Part One")),
        &expected(None, &["doctype"], &[], Some("section 0: Book")),
    )
}

#[test]
fn conditional_entries_before_title() -> Result<(), Error> {
    assert_boundary(
        ":a: 1\n\nifdef::a[]\n:b: 2\nendif::[]\n\n= Title\n\nPara\n",
        &["a", "b"],
        &expected(Some("Title"), &["a", "b"], &[], Some("paragraph")),
        &expected(None, &["a"], &[], Some("section 0: Title")),
    )?;
    // An excluded region removes its empty line before the header boundary applies.
    let both = expected(None, &["a", "b"], &[], Some("paragraph"));
    assert_boundary(
        ":a: 1\nifdef::nope[]\n\nendif::[]\n:b: 2\n\nPara\n",
        &["a", "b"],
        &both,
        &both,
    )
}

/// A block's ID, roles and title.
type Metadata = (Option<String>, Vec<String>, Option<String>);

/// The first paragraph or section's metadata.
fn first_metadata(source: &str, mode: CompatibilityMode) -> Result<Metadata, Error> {
    let parsed = parse(source, &options(mode)?)?;
    let (id, roles, title) = parsed
        .document()
        .blocks()
        .find_map(|block| {
            if let BlockKind::Paragraph(paragraph) = block.kind() {
                Some((
                    paragraph.metadata().id(),
                    paragraph.metadata().roles(),
                    paragraph.metadata().title(),
                ))
            } else if let BlockKind::Section(section) = block.kind() {
                Some((
                    section.metadata().id(),
                    section.metadata().roles(),
                    section.title(),
                ))
            } else {
                None
            }
        })
        .ok_or("no paragraph or section")?;
    Ok((
        id.map(|id| id.as_str().to_owned()),
        roles.iter().map(str::to_owned).collect(),
        title.map(text).transpose()?,
    ))
}

/// In a document without a title, Asciidoctor reads the attribute entries
/// among the first block's anchors, attribute lists and block titles into the
/// header. The metadata stays with the first block. Draft mode keeps these
/// entries in the body, because the language docs don't list block metadata
/// as header lines.
#[rstest::rstest]
#[case::anchor_then_entry("[[x]]\n:a: 1\n\nPara\n", "paragraph")]
#[case::after_leading_entries(":z: 0\n\n[[x]]\n:a: 1\n\nPara\n", "paragraph")]
#[case::comment_between("[[x]]\n// note\n:a: 1\nPara\n", "paragraph")]
// The comment block comes first, as a delimited block.
#[case::comment_block_between("[[x]]\n////\nnote\n////\n:a: 1\nPara\n", "other")]
#[case::empty_lines_between("[[x]]\n\n:a: 1\n\nPara\n", "paragraph")]
#[case::wrapped_value("[[x]]\n:a: one \\\ntwo\nPara\n", "paragraph")]
#[case::section("[[x]]\n:a: 1\n\n== Sec\n\nBody\n", "section 1: Sec")]
fn untitled_header_reads_entries_among_first_block_metadata(
    #[case] source: &str,
    #[case] first: &str,
) -> Result<(), Error> {
    let leading: &[&str] = if source.starts_with(":z:") {
        &["z"]
    } else {
        &[]
    };
    let header = [leading, &["a"]].concat();
    assert_boundary(
        source,
        &["z", "a"],
        &expected(None, &header, &[], Some(first)),
        &expected(None, leading, &["a"], Some(first)),
    )?;
    for mode in [ASCIIDOCTOR, DRAFT] {
        assert_eq!(
            first_metadata(source, mode)?.0.as_deref(),
            Some("x"),
            "{mode}"
        );
    }
    Ok(())
}

#[test]
fn untitled_header_reads_entries_after_a_block_title() -> Result<(), Error> {
    let source = ":a: 1\n\n.Title\n:b: 2\n\nPara\n";
    assert_boundary(
        source,
        &["a", "b"],
        &expected(None, &["a", "b"], &[], Some("paragraph")),
        &expected(None, &["a"], &["b"], Some("paragraph")),
    )?;
    for mode in [ASCIIDOCTOR, DRAFT] {
        assert_eq!(
            first_metadata(source, mode)?.2.as_deref(),
            Some("Title"),
            "{mode}"
        );
    }
    // A block title above `= Title` keeps it from being the document title.
    assert_boundary(
        ":a: 1\n\n.Foo\n:b: 2\n= Title\n\nPara\n",
        &["a", "b"],
        &expected(None, &["a", "b"], &[], Some("section 0: Title")),
        &expected(None, &["a"], &["b"], Some("section 0: Title")),
    )
}

#[test]
fn untitled_header_reads_entries_among_metadata_without_a_block() -> Result<(), Error> {
    for source in [":a: 1\n[.role]\n:b: 2\n", ":a: 1\n[.role]\n:b: 2"] {
        assert_boundary(
            source,
            &["a", "b"],
            &expected(None, &["a", "b"], &[], None),
            &expected(None, &["a"], &["b"], None),
        )?;
    }
    Ok(())
}

#[test]
fn entries_after_the_first_block_stay_in_the_body() -> Result<(), Error> {
    let both = expected(None, &[], &["a"], Some("paragraph"));
    assert_boundary("[[x]]\nPara\n\n:a: 1\n", &["a"], &both, &both)
}

/// The body applies the entries in source order, so an attribute list before
/// an entry still sees the earlier value, as in Asciidoctor. The
/// `compatibility_title_snapshots` fixture covers a `title` attribute.
#[test]
fn untitled_header_entries_apply_in_source_order() -> Result<(), Error> {
    let source = ":word: Before\n\n[role=\"{word}\"]\n:word: After\n:both: {word}\nPara\n";
    for (mode, header_word, header_both) in [
        (ASCIIDOCTOR, "After", Some("After")),
        (DRAFT, "Before", None),
    ] {
        let parsed = parse(source, &options(mode)?)?;
        let attributes = parsed.document().attributes();
        assert_eq!(
            attributes
                .get("word")
                .and_then(DocumentAttributeValue::text),
            Some(header_word),
            "{mode}"
        );
        assert_eq!(
            attributes
                .get("both")
                .and_then(DocumentAttributeValue::text),
            header_both,
            "{mode}"
        );
        assert_eq!(first_metadata(source, mode)?.1, ["Before"], "{mode}");
    }
    Ok(())
}

/// The header attributes are taken after the last entry, so header settings
/// such as the table of contents position take effect.
#[test]
fn untitled_header_entries_set_header_attributes() -> Result<(), Error> {
    let source = "[[x]]\n:toc: right\n\nPara\n";
    let parsed = parse(source, &options(ASCIIDOCTOR)?)?;
    let attributes = parsed.document().attributes();
    assert_eq!(
        attributes
            .get("toc-position")
            .and_then(DocumentAttributeValue::text),
        Some("right")
    );
    let parsed = parse(source, &options(DRAFT)?)?;
    assert!(!parsed.document().attributes().contains("toc"));
    Ok(())
}

#[test]
fn title_footnote_is_registered_once() -> Result<(), Error> {
    for source in [
        "= Title footnote:[Header note.]\n\nBody\n",
        "[[top]]\n= Title footnote:[Header note.]\n\nBody\n",
        ":a: 1\n\n[[top]]\n\n= Title footnote:[Header note.]\n\nBody\n",
    ] {
        for mode in [ASCIIDOCTOR, DRAFT] {
            let parsed = parse(
                source,
                &Options::builder().with_compatibility_mode(mode).build()?,
            )?;
            assert_eq!(parsed.document().footnotes().count(), 1, "{mode}: {source}");
        }
    }
    Ok(())
}

#[rstest::rstest]
fn empty_lines_before_title_follow_mode(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values(1, 2, 5)] blanks: usize,
    #[values(":a: 1", "[[top]]", "[#top.role]", ":a: 1\n// comment")] prefix: &str,
) -> Result<(), Error> {
    let source = format!("{prefix}\n{}= Title\n\nPara\n", "\n".repeat(blanks));
    let parsed = parse(&source, &options(mode)?)?;
    let doc = parsed.document();
    let compatible = mode == CompatibilityMode::Asciidoctor;
    assert_eq!(doc.header().is_some(), compatible, "{source}");
    if compatible {
        assert!(matches!(
            doc.blocks().next().ok_or("body")?.kind(),
            BlockKind::Paragraph(_)
        ));
        if prefix.contains("top") {
            assert_eq!(
                doc.header().ok_or("header")?.id().ok_or("id")?.as_str(),
                "top"
            );
        }
        assert_eq!(doc.header_location(), doc.header().map(HeaderRef::location));
    } else {
        assert!(
            doc.blocks()
                .any(|block| matches!(block.kind(), BlockKind::Section(_)))
        );
        assert_eq!(doc.header_location().is_some(), prefix.starts_with(':'));
    }
    Ok(())
}

#[rstest::rstest]
fn untitled_attributes_stop_at_mode_boundary(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values(0, 1, 2, 5)] blanks: usize,
) -> Result<(), Error> {
    let source = format!(
        ":a: 1\n{}:c: 3\n\nPara\n\n:later: body\n",
        "\n".repeat(blanks)
    );
    let parsed = parse(&source, &options(mode)?)?;
    let doc = parsed.document();
    let c_in_header = blanks == 0 || mode == CompatibilityMode::Asciidoctor;
    assert!(doc.header().is_none());
    assert_eq!(doc.attributes().contains("c"), c_in_header);
    assert!(!doc.attributes().contains("later"));
    assert_eq!(
        doc.blocks()
            .filter(|block| matches!(block.kind(), BlockKind::DocumentAttribute(_)))
            .count(),
        if c_in_header { 1 } else { 2 }
    );
    let location = doc.header_location().ok_or("header span")?;
    assert_eq!(location.absolute_start(), 0);
    assert_eq!(
        location.absolute_end(),
        if c_in_header {
            source.find("3\n").ok_or("c")?
        } else {
            4
        }
    );
    assert!(
        doc.blocks()
            .any(|block| matches!(block.kind(), BlockKind::Paragraph(_)))
    );
    Ok(())
}

#[rstest::rstest]
fn titled_header_stops_at_first_empty_line(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values(1, 2, 5)] blanks: usize,
) -> Result<(), Error> {
    let source = format!("= Title\n:a: 1\n{}:c: 3\n\nPara\n", "\n".repeat(blanks));
    let parsed = parse(&source, &options(mode)?)?;
    let doc = parsed.document();
    assert!(doc.header().is_some());
    assert!(doc.attributes().contains("a"));
    assert!(!doc.attributes().contains("c"));
    assert_eq!(doc.header_location().ok_or("span")?.absolute_end(), 12);
    assert!(matches!(
        doc.blocks().next().ok_or("body")?.kind(),
        BlockKind::DocumentAttribute(_)
    ));
    Ok(())
}

#[rstest::rstest]
fn atomic_comments_and_continuations_keep_header_open(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values("", "= Title\n")] title: &str,
) -> Result<(), Error> {
    let source =
        format!("{title}:a: first \\\ncontinued\n//// \n:fake: hidden\n\n//// \n:b: two\n\nPara\n");
    let parsed = parse(&source, &options(mode)?)?;
    let doc = parsed.document();
    assert!(doc.attributes().contains("a"));
    assert!(doc.attributes().contains("b"));
    assert!(!doc.attributes().contains("fake"));
    assert_eq!(
        doc.header_location().ok_or("span")?.end().line(),
        if title.is_empty() { 7 } else { 8 }
    );
    Ok(())
}

#[rstest::rstest]
fn whitespace_only_lines_end_only_draft_pretitle_headers(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values(" ", "\t", " \t ")] gap: &str,
) -> Result<(), Error> {
    let source = format!(":a: 1\n{gap}\n= Title\n\nPara\n");
    let parsed = parse(&source, &options(mode)?)?;
    assert_eq!(
        parsed.document().header().is_some(),
        mode == CompatibilityMode::Asciidoctor
    );
    Ok(())
}

#[test]
fn author_after_title_and_attribute_depends_on_mode() -> Result<(), Error> {
    let source = "= Document Title\n:toc:\nfirst paragraph\n";
    let parsed = parse(source, &options(DRAFT)?)?;
    let doc = parsed.document();
    let header = doc.header().ok_or("header")?;
    assert!(doc.attributes().contains("toc"));
    assert!(!doc.attributes().contains("author"));
    assert_eq!(header.authors().count(), 0);
    let span = header.location();
    assert_eq!((span.start().line(), span.start().column()), (1, 1));
    assert_eq!((span.end().line(), span.end().column()), (2, 5));
    let mut blocks = doc.blocks();
    let BlockKind::Paragraph(paragraph) = blocks.next().ok_or("paragraph")?.kind() else {
        return Err("expected a paragraph".into());
    };
    assert_eq!(paragraph.location().start().line(), 3);
    assert_eq!(text(paragraph.content())?, "first paragraph");
    assert!(blocks.next().is_none());

    let parsed = parse(source, &options(ASCIIDOCTOR)?)?;
    let doc = parsed.document();
    assert!(doc.attributes().contains("toc"));
    assert_eq!(
        doc.attributes()
            .get("author")
            .and_then(DocumentAttributeValue::text),
        Some("first paragraph")
    );
    assert_eq!(doc.header().ok_or("header")?.authors().count(), 1);
    assert!(doc.blocks().next().is_none());
    Ok(())
}

#[rstest::rstest]
fn revision_after_an_attribute_requires_asciidoctor_mode(
    #[values(ASCIIDOCTOR, DRAFT)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let source = "= Title\nAda Lovelace\n:note: 2, draft\nv1.2, 2026-11-14\n";
    let parsed = parse(source, &options(mode)?)?;
    let doc = parsed.document();
    assert_eq!(doc.header().ok_or("header")?.authors().count(), 1);
    assert!(doc.attributes().contains("note"));
    assert_eq!(doc.attributes().contains("revnumber"), mode == ASCIIDOCTOR);
    if mode == DRAFT {
        let BlockKind::Paragraph(paragraph) = doc.blocks().next().ok_or("paragraph")?.kind() else {
            return Err("expected a paragraph".into());
        };
        assert_eq!(text(paragraph.content())?, "v1.2, 2026-11-14");
    } else {
        assert!(doc.blocks().next().is_none());
    }
    Ok(())
}

#[rstest::rstest]
fn comments_between_implicit_header_lines_preserve_the_byline(
    #[values(ASCIIDOCTOR, DRAFT)] mode: CompatibilityMode,
    #[values("// v2, draft", "////\n:author: Hidden\n\n////")] comment: &str,
) -> Result<(), Error> {
    let source = format!("= Title\n{comment}\nAda Lovelace\n{comment}\nv1.2, 2026-11-14\n");
    let parsed = parse(&source, &options(mode)?)?;
    let doc = parsed.document();
    let attrs = doc.attributes();
    assert_eq!(
        attrs.get("author").and_then(DocumentAttributeValue::text),
        Some("Ada Lovelace")
    );
    assert_eq!(
        attrs
            .get("revnumber")
            .and_then(DocumentAttributeValue::text),
        Some("1.2")
    );
    assert!(doc.blocks().next().is_none());
    Ok(())
}

#[rstest::rstest]
#[case::anchor("[[intro]]", Some("intro"), None)]
#[case::id("[#intro]", Some("intro"), None)]
#[case::title(".Caption", None, Some("Caption"))]
#[case::empty_list("[]", None, None)]
fn draft_block_metadata_starts_the_body(
    #[values("", "Ada Lovelace\n")] author: &str,
    #[case] metadata: &str,
    #[case] id: Option<&str>,
    #[case] title: Option<&str>,
) -> Result<(), Error> {
    let source = format!("= Title\n{author}{metadata}\nBody.\n");
    let parsed = parse(&source, &options(DRAFT)?)?;
    let doc = parsed.document();
    assert_eq!(doc.attributes().contains("author"), !author.is_empty());
    assert!(!doc.attributes().contains("revnumber"));
    let BlockKind::Paragraph(p) = doc.blocks().next().ok_or("body")?.kind() else {
        return Err("expected a paragraph".into());
    };
    assert_eq!(p.metadata().id().map(ElementIdRef::as_str), id);
    assert_eq!(
        p.metadata().title().map(text).transpose()?.as_deref(),
        title
    );
    assert_eq!(text(p.content())?, "Body.");
    Ok(())
}

#[rstest::rstest]
fn draft_styled_comments_start_the_body(
    #[values("", "Ada Lovelace\n")] author: &str,
    #[values("Hidden", "--\nHidden\n--")] content: &str,
) -> Result<(), Error> {
    let source = format!("= Title\n{author}[comment]\n{content}\n\nBody.\n");
    let parsed = parse(&source, &options(DRAFT)?)?;
    let doc = parsed.document();
    assert_eq!(doc.attributes().contains("author"), !author.is_empty());
    assert!(!doc.attributes().contains("revnumber"));
    assert!(matches!(
        doc.blocks().next().ok_or("comment")?.kind(),
        BlockKind::Comment(_) | BlockKind::DelimitedComment(_)
    ));
    Ok(())
}

#[rstest::rstest]
fn author_recognition_distinguishes_block_metadata_from_text(
    #[values(ASCIIDOCTOR, DRAFT)] mode: CompatibilityMode,
    #[values("[Draft] Guide", "[#intro]", ".Caption", "[]")] line: &str,
) -> Result<(), Error> {
    let source = format!("= Title\n{line}\n\nBody.\n");
    let parsed = parse(&source, &options(mode)?)?;
    let author = parsed
        .document()
        .attributes()
        .get("author")
        .and_then(DocumentAttributeValue::text);
    assert_eq!(
        author,
        (mode == ASCIIDOCTOR || line == "[Draft] Guide").then_some(line)
    );
    Ok(())
}

#[rstest::rstest]
fn draft_empty_attribute_list_keeps_the_next_entry_in_the_body(
    #[values("", "Ada Lovelace\n")] author: &str,
) -> Result<(), Error> {
    let source = format!("= Title\n{author}[]\n:custom: value\n\nBody.\n");
    let parsed = parse(&source, &options(DRAFT)?)?;
    let doc = parsed.document();
    assert!(!doc.attributes().contains("custom"));
    assert!(matches!(
        doc.blocks().next().ok_or("body entry")?.kind(),
        BlockKind::DocumentAttribute(entry) if entry.name() == "custom"
    ));
    Ok(())
}

#[rstest::rstest]
fn header_entries_around_the_title_follow_the_mode(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    for prefix in [":a: 1\n", ":a: 1\n\n"] {
        let source = format!(
            "{prefix}= Title\n:before-author: yes\n// author follows\nAda Lovelace\n:before-revision: yes\nv1.2, 2026-11-14: Stable\n:after-revision: yes\n\n:body: yes\n\nPara\n"
        );
        let parsed = parse(&source, &options(mode)?)?;
        let doc = parsed.document();
        if mode == ASCIIDOCTOR {
            assert_eq!(
                doc.header()
                    .ok_or("header")?
                    .authors()
                    .next()
                    .ok_or("author")?
                    .first_name(),
                "Ada"
            );
            for name in [
                "before-author",
                "before-revision",
                "after-revision",
                "revnumber",
            ] {
                assert!(doc.attributes().contains(name), "{name}");
            }
            assert!(!doc.attributes().contains("body"));
        } else if prefix.ends_with("\n\n") {
            assert!(doc.header().is_none());
            assert!(!doc.attributes().contains("revnumber"));
        } else {
            assert_eq!(doc.header().ok_or("header")?.authors().count(), 0);
            assert!(doc.attributes().contains("before-author"));
            assert!(!doc.attributes().contains("before-revision"));
            assert!(!doc.attributes().contains("revnumber"));
        }
    }
    Ok(())
}
