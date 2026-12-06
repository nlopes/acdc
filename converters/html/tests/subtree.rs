//! A subtree renders as the matching slice of the whole document's embedded
//! output, with the definitions of the footnotes it links to.

use acdc_converters_core::Options;
use acdc_converters_html::{
    Converter, Error as HtmlError, HtmlVariant, RenderOptions, Subtree, SubtreeError,
};
use acdc_parser::{
    Block, DelimitedBlockType, Document, Options as ParserOptions,
    ast::{BlockKind, DocumentRef, SectionRef},
    parse,
};

type Error = Box<dyn std::error::Error>;

const FOOTNOTES_OPEN: &str = "<div id=\"footnotes\">\n<hr>\n";

/// A fresh converter: a converter's index term anchors keep counting across
/// conversions.
fn converter(variant: HtmlVariant) -> Result<Converter<'static>, Error> {
    Ok(Converter::new_with_variant(
        Options::default(),
        ParserOptions::builder(),
        variant,
    )?)
}

fn render_full(document: DocumentRef<'_>) -> Result<String, Error> {
    Ok(converter(HtmlVariant::Standard)?.convert_to_string(document, &embedded())?)
}

fn render_part<'doc>(document: DocumentRef<'doc>, subtree: Subtree<'doc>) -> Result<String, Error> {
    Ok(converter(HtmlVariant::Standard)?.convert_subtree_to_string(
        document,
        subtree,
        &embedded(),
    )?)
}

fn embedded() -> RenderOptions {
    RenderOptions {
        embedded: true,
        ..RenderOptions::default()
    }
}

/// Split standard output into its body and its footnote definitions.
fn split_footnotes(html: &str) -> (&str, Vec<&str>) {
    let Some((body, notes)) = html.split_once(FOOTNOTES_OPEN) else {
        return (html, Vec::new());
    };
    let notes = notes.strip_suffix("</div>\n").unwrap_or(notes);
    (body, notes.split_inclusive("</div>\n").collect())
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

/// Render `subtree` and check it against the whole document's output: its
/// body is a slice of the whole body, and it defines exactly the footnotes
/// numbered `footnotes`, as the whole document defines them.
fn assert_slice(
    document: DocumentRef<'_>,
    subtree: Subtree<'_>,
    footnotes: &[u32],
) -> Result<String, Error> {
    let full = render_full(document)?;
    let part = render_part(document, subtree)?;
    let (full_body, full_notes) = split_footnotes(&full);
    let (body, notes) = split_footnotes(&part);
    assert!(!body.is_empty(), "empty part of:\n{full}");
    assert!(
        full_body.contains(body),
        "part:\n{body}\nis not a slice of:\n{full_body}"
    );
    let expected: Vec<_> = footnotes
        .iter()
        .map(|number| format!("<div class=\"footnote\" id=\"_footnotedef_{number}\">\n"))
        .collect();
    let starts: Vec<_> = notes
        .iter()
        .map(|note| note.lines().next().unwrap_or_default().to_owned() + "\n")
        .collect();
    assert_eq!(starts, expected, "footnotes of:\n{part}");
    for note in notes {
        assert!(full_notes.contains(&note), "{note:?} not in:\n{full}");
    }
    Ok(part)
}

/// The document's top-level blocks, rendered one at a time, add up to the
/// whole body and its footnotes.
fn assert_top_level_blocks_partition(document: DocumentRef<'_>) -> Result<(), Error> {
    let full = render_full(document)?;
    let (full_body, full_notes) = split_footnotes(&full);
    let mut body = String::new();
    let mut notes = Vec::new();
    for index in 0..document.blocks().count() {
        let part = render_part(document, Subtree::Blocks(index..index + 1))?;
        let (part_body, part_notes) = split_footnotes(&part);
        body.push_str(part_body);
        notes.extend(part_notes.into_iter().map(str::to_owned));
    }
    assert_eq!(body, full_body);
    notes.sort();
    notes.dedup();
    let mut full_notes: Vec<_> = full_notes.into_iter().map(str::to_owned).collect();
    full_notes.sort();
    assert_eq!(notes, full_notes);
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
fn footnotes_keep_their_numbers_and_only_linked_ones_are_defined() -> Result<(), Error> {
    let parsed = parse(FOOTNOTES, &ParserOptions::default())?;
    let document = parsed.document();
    let two = assert_slice(
        document,
        Subtree::Section(section(document, "_two")?),
        &[2, 3],
    )?;
    assert!(two.contains("id=\"_footnoteref_3\""), "{two}");
    assert!(two.contains("<a href=\"#_one\">One</a>"), "{two}");
    assert!(two.contains("<a href=\"#_three\">Three</a>"), "{two}");
    assert_slice(
        document,
        Subtree::Section(section(document, "_three")?),
        &[4],
    )?;
    assert_top_level_blocks_partition(document)
}

#[test]
fn footnote_definitions_see_the_attributes_at_the_document_end() -> Result<(), Error> {
    let parsed = parse(
        "= Doc\n\n== One\n\nLoved.footnote:[A icon:heart[] note.]\n\n\
         == Two\n\n:icons: font\n\nText.\n",
        &ParserOptions::default(),
    )?;
    let document = parsed.document();
    let one = assert_slice(document, Subtree::Section(section(document, "_one")?), &[1])?;
    assert!(
        one.contains("A <span class=\"icon\"><i class=\"fa-solid fa-heart\"></i></span> note."),
        "{one}"
    );
    Ok(())
}

#[test]
fn semantic_footnotes_keep_their_list_numbers() -> Result<(), Error> {
    let parsed = parse(FOOTNOTES, &ParserOptions::default())?;
    let document = parsed.document();
    let two = converter(HtmlVariant::Semantic)?.convert_subtree_to_string(
        document,
        Subtree::Section(section(document, "_two")?),
        &embedded(),
    )?;
    assert!(
        two.contains("<li class=\"footnote\" id=\"_footnote_2\" role=\"doc-endnote\" value=\"2\">"),
        "{two}"
    );
    assert!(
        two.contains("<li class=\"footnote\" id=\"_footnote_3\" role=\"doc-endnote\">"),
        "{two}"
    );
    assert!(!two.contains("id=\"_footnote_1\""), "{two}");
    assert!(!two.contains("id=\"_footnote_4\""), "{two}");
    Ok(())
}

#[test]
fn a_part_without_footnotes_defines_none() -> Result<(), Error> {
    let parsed = parse(
        "= Doc\n\n== One\n\nNoted.footnote:[Note.]\n\n== Two\n\nPlain.\n",
        &ParserOptions::default(),
    )?;
    let document = parsed.document();
    let two = assert_slice(document, Subtree::Section(section(document, "_two")?), &[])?;
    assert!(!two.contains("footnotes"), "{two}");
    Ok(())
}

const SECTANCHORS: &str = "= Doc

== One

:sectanchors:

[cols=1a]
|===
|Cell.
|===

== Two

Text.
";

#[test]
fn attribute_entries_before_the_part_apply() -> Result<(), Error> {
    let parsed = parse(SECTANCHORS, &ParserOptions::default())?;
    let document = parsed.document();
    let two = assert_slice(document, Subtree::Section(section(document, "_two")?), &[])?;
    assert!(
        two.contains("<h2 id=\"_two\"><a class=\"anchor\" href=\"#_two\"></a>Two</h2>"),
        "{two}"
    );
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
    let parsed = parse(SECTANCHORS, &ParserOptions::default())?;
    let mut owned = Document::from(parsed.document());
    let mut blocks: Vec<_> = owned.take_blocks().collect();
    move_entry_into_cell(&mut blocks)?;
    owned.set_blocks(blocks);
    let document = DocumentRef::from(&owned);
    let two = assert_slice(document, Subtree::Section(section(document, "_two")?), &[])?;
    assert!(two.contains("<h2 id=\"_two\">Two</h2>"), "{two}");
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
    let two = assert_slice(document, Subtree::Section(section(document, "_two")?), &[])?;
    for caption in [
        "<div class=\"title\">Figure 3. Third</div>",
        "<caption class=\"title\">Table 2. Another table</caption>",
        "<div class=\"title\">Example 2. Another example</div>",
    ] {
        assert!(two.contains(caption), "missing {caption:?} in:\n{two}");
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
    let two = assert_slice(document, Subtree::Section(section(document, "_two")?), &[])?;
    for heading in [
        "<h2 id=\"_two\">2. Two</h2>",
        "<h3 id=\"_two_a\">2.1. Two A</h3>",
        "<h4 id=\"_deep\">2.1.1. Deep</h4>",
    ] {
        assert!(two.contains(heading), "missing {heading:?} in:\n{two}");
    }
    let two_a = assert_slice(
        document,
        Subtree::Section(section(document, "_two_a")?),
        &[],
    )?;
    assert!(
        two_a.starts_with("<div class=\"sect2\">\n<h3 id=\"_two_a\">2.1. Two A</h3>"),
        "{two_a}"
    );
    let extra_a = assert_slice(
        document,
        Subtree::Section(section(document, "_extra_a")?),
        &[],
    )?;
    assert!(
        extra_a.contains("<h3 id=\"_extra_a\">A.1. Extra A</h3>"),
        "{extra_a}"
    );
    assert_top_level_blocks_partition(document)
}

#[test]
fn parts_outside_the_document_are_rejected() -> Result<(), Error> {
    let parsed = parse("= Doc\n\n== One\n\nText.\n", &ParserOptions::default())?;
    let other = parse("= Other\n\n== One\n\nText.\n", &ParserOptions::default())?;
    let document = parsed.document();
    let converter = converter(HtmlVariant::Standard)?;
    let foreign = section(other.document(), "_one")?;
    let result =
        converter.convert_subtree_to_string(document, Subtree::Section(foreign), &embedded());
    assert!(
        matches!(
            result,
            Err(HtmlError::Subtree(SubtreeError::SectionNotFound))
        ),
        "{result:?}"
    );
    let result = converter.convert_subtree_to_string(document, Subtree::Blocks(0..2), &embedded());
    assert!(
        matches!(
            result,
            Err(HtmlError::Subtree(SubtreeError::BlocksOutOfRange {
                len: 1,
                ..
            }))
        ),
        "{result:?}"
    );
    Ok(())
}
