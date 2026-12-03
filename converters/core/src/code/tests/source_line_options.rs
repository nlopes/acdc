//! Source line controls preserve numbering and highlights for source-style blocks.

use crate::code::SourceLineOptions;
use acdc_parser::{CompatibilityMode, Options, parse};

type Error = Box<dyn std::error::Error>;

/// Resolve line options from a paragraph with the given attribute list.
fn resolve(attributes: &str, source: &str) -> Result<SourceLineOptions, Error> {
    let parsed = parse(&format!("[{attributes}]\ntext\n"), &Options::default())?;
    let block = parsed.document().blocks().next().ok_or("block")?;
    Ok(SourceLineOptions::from_attributes(
        block.attributes().ok_or("attributes")?,
        source,
    ))
}

#[test]
fn source_line_controls_require_the_exact_source_style() -> Result<(), Error> {
    for style in [
        None,
        Some("listing"),
        Some("literal"),
        Some("Source"),
        Some("source"),
    ] {
        let attributes = format!(
            "{}%linenums,start=10,highlight=\"10;12\"",
            style.unwrap_or_default()
        );
        let options = resolve(&attributes, "one\ntwo\nthree\n")?;
        assert_eq!(
            options,
            if style == Some("source") {
                SourceLineOptions {
                    line_number_start: Some(10),
                    highlighted_lines: vec![1, 3],
                }
            } else {
                SourceLineOptions::default()
            },
            "{attributes}"
        );
    }
    Ok(())
}

#[test]
fn resolves_numbering_start_and_visible_highlight_numbers() -> Result<(), Error> {
    assert_eq!(
        resolve(
            "source,linenums=\"\",start=10,highlight=\"10;12\"",
            "ten\neleven\ntwelve"
        )?,
        SourceLineOptions {
            line_number_start: Some(10),
            highlighted_lines: vec![1, 3],
        }
    );
    assert_eq!(
        resolve("source,highlight=\"1..,!2,4\"", "one\ntwo\nthree\nfour")?.highlighted_lines,
        [1, 3, 4]
    );
    assert_eq!(
        resolve("source%linenums", "source")?.line_number_start,
        Some(1)
    );
    Ok(())
}

#[test]
fn source_numbering_uses_presence_and_exact_start_text() -> Result<(), Error> {
    let values = [
        ("", 1),
        (",start=\"\"", 1),
        (",start=0", 1),
        (",start=-1", 1),
        (",start=\" 10 \"", 1),
        (",start=\"'10'\"", 1),
        (",start=999999999999999999999999999999", 1),
        (",start=10", 10),
    ];
    for (start, expected) in values {
        for linenums in [
            ",linenums=\"\"",
            ",linenums=false",
            ",linenums=true",
            ",rust,linenums",
            "%linenums",
        ] {
            assert_eq!(
                resolve(&format!("source{linenums}{start}"), "line")?.line_number_start,
                Some(expected),
                "{linenums}{start}"
            );
        }
        assert_eq!(
            resolve(&format!("source{start}"), "line")?.line_number_start,
            None,
            "{start}"
        );
    }
    Ok(())
}

#[test]
fn highlight_selectors_preserve_order_separators_and_number_offsets() -> Result<(), Error> {
    for (start, selector, expected) in [
        (None, "1..4,!2,2", vec![1, 2, 3, 4]),
        (None, "1;3;!1", vec![3]),
        (None, " 1 - 3 , ! 2 ", vec![1, 3]),
        (None, "1..", vec![1, 2, 3, 4]),
        (None, "0,99,garbage", vec![]),
        (None, "'1'", vec![]),
        (Some("10"), "10;12", vec![1, 3]),
        (Some("10"), "10..12,!11", vec![1, 3]),
    ] {
        let numbering = start.map_or_else(String::new, |start| format!("%linenums,start={start}"));
        let options = resolve(
            &format!("source{numbering},highlight=\"{selector}\""),
            "α\nbeta\ngamma\ndelta\n\n",
        )?;
        assert_eq!(options.highlighted_lines, expected, "{start:?} {selector}");
    }
    assert!(resolve("source", "one\ntwo")?.is_empty());
    Ok(())
}

#[test]
fn parsed_source_line_options_keep_modes_and_block_forms() -> Result<(), Error> {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        for body in ["one\ntwo\nthree", "----\none\ntwo\nthree\n----"] {
            let source = format!("[source,rust,linenums,start=10,highlight=\"10;12\"]\n{body}\n");
            let options = {
                let parsed = parse(
                    &source,
                    &Options::builder().with_compatibility_mode(mode).build()?,
                )?;
                let block = parsed.document().blocks().next().ok_or("source block")?;
                let attributes = block.attributes().ok_or("attributes")?;
                SourceLineOptions::from_attributes(attributes, "one\ntwo\nthree")
            };
            assert_eq!(
                options,
                SourceLineOptions {
                    line_number_start: Some(10),
                    highlighted_lines: vec![1, 3]
                }
            );
        }
    }
    Ok(())
}
