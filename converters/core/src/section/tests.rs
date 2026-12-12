//! Index discovery boundaries and compatibility with existing style queries.

use crate::section::contains_index_section;
use acdc_parser::{
    CompatibilityMode, Options,
    ast::{BlockKind, DocumentRef},
    parse,
};

type Error = Box<dyn std::error::Error>;

fn detect(source: &str, options: &Options<'_>) -> Result<bool, Error> {
    let parsed = parse(source, options)?;
    Ok(contains_index_section(parsed.document().blocks()))
}

fn assert_detection(source: &str, expected: bool) -> Result<(), Error> {
    assert_eq!(detect(source, &Options::default())?, expected, "{source}");
    Ok(())
}

fn last_section_style(document: DocumentRef<'_>) -> Option<&str> {
    document
        .blocks()
        .filter_map(|block| {
            if let BlockKind::Section(section) = block.kind() {
                Some(section)
            } else {
                None
            }
        })
        .last()
        .and_then(|section| section.metadata().style())
}

#[test]
fn index_detection_is_independent_of_last_section_style() -> Result<(), Error> {
    let source = "= Manual\n\n[index]\n== Index\n\n[bibliography]\n== References\n";
    let parsed = parse(source, &Options::default())?;
    assert!(contains_index_section(parsed.document().blocks()));
    assert_eq!(last_section_style(parsed.document()), Some("bibliography"));
    Ok(())
}

#[test]
fn index_detection_reaches_sections_inside_book_parts() -> Result<(), Error> {
    assert_detection(
        "= Manual\n:doctype: book\n\n= Part\n\n== Chapter\n\nText.\n\n[index]\n== Index\n\n= Later Part\n\n== Later Chapter\n",
        true,
    )
}

#[test]
fn index_detection_excludes_styled_paragraphs_and_plain_cells() -> Result<(), Error> {
    for input in [
        "= Manual\n\n[index]\nParagraph.\n",
        "= Manual\n\n--\n[index]\n== Not a section\n--\n",
        "= Manual\n\n[cols=l]\n|===\n| [index]\n== Cell Index\n|===\n",
        "= Manual\n\n== Section\n\nText.\n",
    ] {
        assert_detection(input, false)?;
    }
    Ok(())
}

/// Sections only nest inside compound blocks and lists through `AsciiDoc`
/// table cells, so each container is reached through such a cell.
#[test]
fn index_detection_reaches_asciidoc_table_cells() -> Result<(), Error> {
    for columns in ["[cols=a]", "[cols=1]"] {
        let cell_prefix = if columns == "[cols=a]" { "|" } else { "a|" };
        let table = format!("{columns}\n|===\n{cell_prefix} [index]\n== Cell Index\n|===\n");
        for (prefix, suffix) in [
            ("", ""),
            ("--\n", "\n--"),
            ("====\n", "\n===="),
            ("____\n", "\n____"),
            ("****\n", "\n****"),
            ("[NOTE]\n====\n", "\n===="),
            ("* Item\n+\n", ""),
            (". Item\n+\n", ""),
            ("Term:: Text\n+\n", ""),
            ("----\ncode <1>\n----\n\n<1> Explanation\n+\n", ""),
            ("== Section\n\n", ""),
        ] {
            let input = format!("= Manual\n\n{prefix}{table}{suffix}\n");
            assert_detection(&input, true)?;
        }
    }
    Ok(())
}

#[test]
fn index_detection_preserves_list_boundaries() -> Result<(), Error> {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        for source in [
            "* Unordered item\n",
            ". Ordered item\n",
            "Term:: Description\n",
            "----\ncode <1>\n----\n\n<1> Explanation\n",
        ] {
            assert!(!detect(source, &options)?, "{mode:?} {source}");
        }
    }
    Ok(())
}

#[test]
fn index_detection_preserves_stored_cell_style_fallback_in_body_and_footer_rows()
-> Result<(), Error> {
    // Cell and column style specifiers, and whether each selects `AsciiDoc`.
    let column_styles = [("d", false), ("a", true), ("l", false)];
    let cell_styles = [
        (None, None),
        (Some("d"), Some(false)),
        (Some("a"), Some(true)),
        (Some("l"), Some(false)),
    ];
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        for (fallback, fallback_asciidoc) in column_styles {
            for (local, local_asciidoc) in cell_styles {
                let expected = local_asciidoc.unwrap_or(fallback_asciidoc);
                let row = format!(
                    "2+d| First\n{}| [index]\n== Cell Index\n",
                    local.unwrap_or_default()
                );
                let other = "d| One\nd| Two\nd| Three\n";
                // Header cells never hold parsed `AsciiDoc` content, so only the
                // body and footer groups can hold an index section.
                for (table_options, rows) in [
                    ("", format!("{other}\n{row}")),
                    ("footer", format!("{other}\n{row}")),
                    ("header", format!("{other}\n{row}\n{other}")),
                    ("header,footer", format!("{other}\n{row}\n{other}")),
                ] {
                    let source = format!(
                        "[cols=\"a,{fallback},d\",options=\"{table_options}\"]\n|===\n{rows}|===\n"
                    );
                    assert_eq!(detect(&source, &options)?, expected, "{mode:?}\n{source}");
                }
            }
        }
    }
    Ok(())
}

#[test]
fn header_cells_never_hold_an_index_section() -> Result<(), Error> {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        for (columns, cell) in [("a,d", "|"), ("d,d", "a|"), ("a,d", "a|")] {
            let source = format!(
                "[cols=\"{columns}\",options=\"header\"]\n|===\n{cell} [index]\n== Cell Index\n| x\n\n| y\n| z\n|===\n"
            );
            assert!(!detect(&source, &options)?, "{mode:?}\n{source}");
        }
    }
    Ok(())
}

#[test]
fn typed_index_detection_accepts_short_lived_and_single_pass_inputs() -> Result<(), Error> {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        let found = {
            let source = String::from("= Manual\n\n[index]\n== Index\n");
            let parsed = parse(&source, &options)?;
            contains_index_section(parsed.document().blocks())
        };
        assert!(found);
    }
    let parsed = parse(
        "== Section\n\n[index]\n== Index\n\n[index]\n== Later Index\n",
        &Options::default(),
    )?;
    assert_eq!(parsed.document().blocks().count(), 3);
    let mut remaining = parsed.document().blocks();
    let mut pulled = 0;
    let input = std::iter::from_fn(|| {
        let node = remaining.next()?;
        pulled += 1;
        Some(node)
    });
    assert!(contains_index_section(input));
    assert_eq!(pulled, 2);
    assert!(remaining.next().is_some());
    assert!(!contains_index_section(std::iter::empty()));
    Ok(())
}
