//! A subtree renders as the matching slice of the whole document's output,
//! with the definitions of the footnotes it references.

use acdc_converters_core::{Converter as _, Diagnostics, Options, WarningSource};
use acdc_converters_markdown::{
    Converter, Error as MarkdownError, MarkdownVariant, Subtree, SubtreeError,
};
use acdc_parser::{
    Block, DelimitedBlockType, Document, Options as ParserOptions,
    ast::{BlockKind, DocumentRef, SectionRef},
    parse,
};

type Error = Box<dyn std::error::Error>;

const VARIANTS: [MarkdownVariant; 2] =
    [MarkdownVariant::GitHubFlavored, MarkdownVariant::CommonMark];

/// Every test document starts with this header and nothing else before its
/// first block.
const HEADER: &str = "# Doc\n\n";

const COMMONMARK_FOOTNOTES: &str = "\n<strong>Footnotes</strong>\n\n";

/// A fresh converter: a converter's index term anchors keep counting across
/// conversions.
fn converter(variant: MarkdownVariant) -> Result<Converter<'static>, Error> {
    Ok(Converter::new(Options::default(), ParserOptions::builder())?.with_variant(variant))
}

fn render_full(document: DocumentRef<'_>, variant: MarkdownVariant) -> Result<String, Error> {
    let converter = converter(variant)?;
    let source = WarningSource::new("markdown");
    let mut warnings = Vec::new();
    let mut output = Vec::new();
    converter.write_to(
        document,
        &mut output,
        None,
        None,
        &mut Diagnostics::new(&source, &mut warnings),
    )?;
    Ok(String::from_utf8(output)?)
}

fn render_part<'doc>(
    document: DocumentRef<'doc>,
    subtree: Subtree<'doc>,
    variant: MarkdownVariant,
) -> Result<String, Error> {
    Ok(converter(variant)?.convert_subtree_to_string(document, subtree)?)
}

/// Split output into its body and its footnote definitions, one per line.
fn split_footnotes(markdown: &str, variant: MarkdownVariant) -> (&str, Vec<&str>) {
    let split = match variant {
        MarkdownVariant::CommonMark => markdown.split_once(COMMONMARK_FOOTNOTES),
        // The definitions are the lines after the last blank line, if they
        // all define footnotes.
        MarkdownVariant::GitHubFlavored => markdown.rfind("\n\n").and_then(|index| {
            let notes = markdown.get(index + 2..)?;
            let defines = !notes.is_empty() && notes.lines().all(|line| line.starts_with("[^"));
            defines.then_some((markdown.get(..=index)?, notes))
        }),
    };
    split.map_or((markdown, Vec::new()), |(body, notes)| {
        (body, notes.split_inclusive('\n').collect())
    })
}

/// The label a footnote definition line defines.
fn footnote_label(line: &str) -> Option<&str> {
    let label = line
        .strip_prefix("[^")
        .and_then(|rest| rest.split_once("]: "))
        .or_else(|| {
            line.split_once("<a id=\"_footnote_")
                .and_then(|(_, rest)| rest.split_once('"'))
        })?;
    Some(label.0)
}

/// The section with `id` in the document's section tree.
fn section<'doc>(document: DocumentRef<'doc>, id: &str) -> Result<SectionRef<'doc>, Error> {
    let mut pending: Vec<_> = document.blocks().collect();
    while let Some(block) = pending.pop() {
        if let BlockKind::Section(section) = block.kind() {
            if section.effective_id().as_deref() == Some(id) {
                return Ok(section);
            }
            pending.extend(section.blocks());
        }
    }
    Err(format!("no section {id}").into())
}

/// Render `subtree` in `variant` and check it against the whole document's
/// output: its body is a slice of the whole body, and it defines exactly the
/// footnotes labeled `footnotes`, in that order, as the whole document
/// defines them.
fn assert_slice(
    document: DocumentRef<'_>,
    subtree: Subtree<'_>,
    variant: MarkdownVariant,
    footnotes: &[&str],
) -> Result<String, Error> {
    let full = render_full(document, variant)?;
    let part = render_part(document, subtree, variant)?;
    let (full_body, full_notes) = split_footnotes(&full, variant);
    let (body, notes) = split_footnotes(&part, variant);
    assert!(!body.is_empty(), "empty part of:\n{full}");
    assert!(
        full_body.contains(body),
        "part:\n{body}\nis not a slice of:\n{full_body}"
    );
    let labels: Vec<_> = notes.iter().map(|note| footnote_label(note)).collect();
    let expected: Vec<_> = footnotes.iter().copied().map(Some).collect();
    assert_eq!(labels, expected, "footnotes of:\n{part}");
    for note in notes {
        assert!(full_notes.contains(&note), "{note:?} not in:\n{full}");
    }
    Ok(part)
}

/// The document's top-level blocks, rendered one at a time and separated by
/// blank lines, add up to the whole body after the header, and their
/// footnotes to the whole document's. Rendered as one part, they're the
/// whole output after the header.
fn assert_top_level_blocks_partition(document: DocumentRef<'_>) -> Result<(), Error> {
    for variant in VARIANTS {
        let full = render_full(document, variant)?;
        let all = render_part(
            document,
            Subtree::Blocks(0..document.blocks().count()),
            variant,
        )?;
        assert_eq!(Some(all.as_str()), full.strip_prefix(HEADER), "{variant:?}");
        let (full_body, full_notes) = split_footnotes(&full, variant);
        let mut bodies = Vec::new();
        let mut notes = Vec::new();
        for index in 0..document.blocks().count() {
            let part = render_part(document, Subtree::Blocks(index..index + 1), variant)?;
            let (part_body, part_notes) = split_footnotes(&part, variant);
            if !part_body.is_empty() {
                bodies.push(part_body.to_owned());
            }
            notes.extend(part_notes.into_iter().map(str::to_owned));
        }
        assert_eq!(
            Some(bodies.join("\n").as_str()),
            full_body.strip_prefix(HEADER),
            "{variant:?}"
        );
        notes.sort();
        notes.dedup();
        let mut full_notes: Vec<_> = full_notes.into_iter().map(str::to_owned).collect();
        full_notes.sort();
        assert_eq!(notes, full_notes, "{variant:?}");
    }
    Ok(())
}

const FOOTNOTES: &str = "= Doc

== One

Alpha.footnote:[First.] Beta.footnote:shared[Shared.]

== Two

Gamma.footnote:[Third.] Again.footnote:shared[] See <<_one>> and <<_three>>.

== Three

Delta.footnote:[Fourth.]
";

#[test]
fn footnotes_keep_their_labels_and_only_referenced_ones_are_defined() -> Result<(), Error> {
    let parsed = parse(FOOTNOTES, &ParserOptions::default())?;
    let document = parsed.document();
    for variant in VARIANTS {
        let two = assert_slice(
            document,
            Subtree::Section(section(document, "_two")?),
            variant,
            &["3", "shared"],
        )?;
        assert!(two.contains("[One](#_one)"), "{two}");
        assert!(two.contains("[Three](#_three)"), "{two}");
        assert_slice(
            document,
            Subtree::Section(section(document, "_three")?),
            variant,
            &["4"],
        )?;
    }
    assert_top_level_blocks_partition(document)
}

#[test]
fn commonmark_footnotes_keep_their_numbers() -> Result<(), Error> {
    let parsed = parse(FOOTNOTES, &ParserOptions::default())?;
    let document = parsed.document();
    let two = render_part(
        document,
        Subtree::Section(section(document, "_two")?),
        MarkdownVariant::CommonMark,
    )?;
    assert!(
        two.ends_with(
            "<strong>Footnotes</strong>\n\n\
             3. <a id=\"_footnote_3\"></a>Third.\n\
             2. <a id=\"_footnote_shared\"></a>Shared.\n"
        ),
        "{two}"
    );
    Ok(())
}

#[test]
fn a_part_without_footnotes_defines_none() -> Result<(), Error> {
    let parsed = parse(
        "= Doc\n\n== One\n\nNoted.footnote:[Note.]\n\n== Two\n\nPlain.\n",
        &ParserOptions::default(),
    )?;
    let document = parsed.document();
    for variant in VARIANTS {
        let two = assert_slice(
            document,
            Subtree::Section(section(document, "_two")?),
            variant,
            &[],
        )?;
        assert!(two.ends_with("Plain.\n"), "{two}");
        assert!(!two.contains("[^"), "{two}");
        assert!(!two.contains("Footnotes"), "{two}");
    }
    Ok(())
}

const APPENDIX_CAPTION: &str = "= Doc
:sectnums:

== One

:appendix-caption: Annex

[cols=1a]
|===
|Cell.
|===

[appendix]
== Extra

More.
";

#[test]
fn attribute_entries_before_the_part_apply() -> Result<(), Error> {
    let parsed = parse(APPENDIX_CAPTION, &ParserOptions::default())?;
    let document = parsed.document();
    for variant in VARIANTS {
        let extra = assert_slice(
            document,
            Subtree::Section(section(document, "_extra")?),
            variant,
            &[],
        )?;
        assert!(extra.contains("## Annex A: Extra\n"), "{extra}");
    }
    assert_top_level_blocks_partition(document)
}

/// Move the first section's attribute entry into its table's first cell, as
/// an edit could. The parser keeps entries in a cell as the cell's initial
/// attributes instead.
fn move_entry_into_cell(blocks: &mut [Block<'_>]) -> Result<(), Error> {
    let Some(Block::Section(section)) = blocks.first_mut() else {
        return Err("no section".into());
    };
    let mut content: Vec<_> = section.take_blocks().collect();
    let entry = content
        .iter()
        .position(|block| matches!(block, Block::DocumentAttribute(_)))
        .ok_or("no attribute entry")?;
    let entry = content.remove(entry);
    for block in &mut content {
        let Block::DelimitedBlock(delimited) = block else {
            continue;
        };
        let DelimitedBlockType::DelimitedTable(mut table) = delimited.clone_body() else {
            continue;
        };
        let mut rows: Vec<_> = table.take_rows().collect();
        let row = rows.first_mut().ok_or("no row")?;
        let mut cells: Vec<_> = row.take_cells().collect();
        cells
            .first_mut()
            .ok_or("no cell")?
            .push_block(entry.clone());
        row.set_cells(cells);
        table.set_rows(rows);
        delimited.replace_body(DelimitedBlockType::DelimitedTable(table));
    }
    section.set_blocks(content);
    Ok(())
}

#[test]
fn attribute_entries_in_a_cell_stay_in_the_cell() -> Result<(), Error> {
    let parsed = parse(APPENDIX_CAPTION, &ParserOptions::default())?;
    let mut owned = Document::from(parsed.document());
    let mut blocks: Vec<_> = owned.take_blocks().collect();
    move_entry_into_cell(&mut blocks)?;
    owned.set_blocks(blocks);
    let document = DocumentRef::from(&owned);
    for variant in VARIANTS {
        let extra = assert_slice(
            document,
            Subtree::Section(section(document, "_extra")?),
            variant,
            &[],
        )?;
        assert!(extra.contains("## Appendix A: Extra\n"), "{extra}");
    }
    assert_top_level_blocks_partition(document)
}

#[test]
fn captions_continue_the_document_numbering() -> Result<(), Error> {
    let parsed = parse(
        "= Doc

== One

.First
image::a.png[]

.A table
|===
|x
|===

.An example
====
Ex.
====

.Second
image::b.png[]

== Two

.Third
image::c.png[]

.Another table
|===
|y
|===

.Another example
====
Ex.
====
",
        &ParserOptions::default(),
    )?;
    let document = parsed.document();
    for variant in VARIANTS {
        let two = assert_slice(
            document,
            Subtree::Section(section(document, "_two")?),
            variant,
            &[],
        )?;
        for caption in ["Figure 3. Third", "Example 2. Another example"] {
            assert!(two.contains(caption), "missing {caption:?} in:\n{two}");
        }
        if variant == MarkdownVariant::GitHubFlavored {
            assert!(two.contains("Table 2. Another table"), "{two}");
        }
    }
    assert_top_level_blocks_partition(document)
}

#[test]
fn sectnums_number_a_section_as_in_the_document() -> Result<(), Error> {
    let parsed = parse(
        "= Doc
:sectnums:

== One

=== One A

== Two

=== Two A

==== Deep

[appendix]
== Extra

=== Extra A
",
        &ParserOptions::default(),
    )?;
    let document = parsed.document();
    for variant in VARIANTS {
        let two = assert_slice(
            document,
            Subtree::Section(section(document, "_two")?),
            variant,
            &[],
        )?;
        for heading in ["## 2. Two\n", "### 2.1. Two A\n", "#### 2.1.1. Deep\n"] {
            assert!(two.contains(heading), "missing {heading:?} in:\n{two}");
        }
        let two_a = assert_slice(
            document,
            Subtree::Section(section(document, "_two_a")?),
            variant,
            &[],
        )?;
        assert!(
            two_a.starts_with("<a id=\"_two_a\"></a>\n### 2.1. Two A\n"),
            "{two_a}"
        );
        let extra_a = assert_slice(
            document,
            Subtree::Section(section(document, "_extra_a")?),
            variant,
            &[],
        )?;
        assert!(extra_a.contains("### A.1. Extra A\n"), "{extra_a}");
    }
    assert_top_level_blocks_partition(document)
}

#[test]
fn parts_outside_the_document_are_rejected() -> Result<(), Error> {
    let parsed = parse("= Doc\n\n== One\n\nText.\n", &ParserOptions::default())?;
    let other = parse("= Other\n\n== One\n\nText.\n", &ParserOptions::default())?;
    let document = parsed.document();
    let converter = converter(MarkdownVariant::GitHubFlavored)?;
    let foreign = section(other.document(), "_one")?;
    let result = converter.convert_subtree_to_string(document, Subtree::Section(foreign));
    assert!(
        matches!(
            result,
            Err(MarkdownError::Subtree(SubtreeError::SectionNotFound))
        ),
        "{result:?}"
    );
    let result = converter.convert_subtree_to_string(document, Subtree::Blocks(0..2));
    assert!(
        matches!(
            result,
            Err(MarkdownError::Subtree(SubtreeError::BlocksOutOfRange {
                len: 1,
                ..
            }))
        ),
        "{result:?}"
    );
    Ok(())
}
