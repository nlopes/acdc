//! Labels rendered into a temporary buffer, such as button, keyboard and menu
//! labels, keep the rendering state of their position in the document.

use acdc_converters_core::{Diagnostics, Options, Warning, WarningSource};
use acdc_converters_html::{Converter, HtmlVariant, RenderOptions};
use acdc_parser::{DocumentAttributes, Options as ParserOptions, SafeMode, parse};

type Error = Box<dyn std::error::Error>;

fn convert(source: &str, embedded: bool) -> Result<(String, Vec<Warning>), Error> {
    let parsed = parse(source, &ParserOptions::default())?;
    let converter = Converter::new_with_variant(
        Options::builder().safe_mode(SafeMode::Safe).build(),
        ParserOptions::builder().with_attributes(
            DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
        ),
        HtmlVariant::Standard,
    )?;
    let options = RenderOptions {
        embedded,
        ..RenderOptions::default()
    };
    let mut output = Vec::new();
    let mut warnings = Vec::new();
    let source = WarningSource::new("html");
    converter.convert_to_writer(
        parsed.document(),
        &mut output,
        &options,
        &mut Diagnostics::new(&source, &mut warnings),
    )?;
    Ok((String::from_utf8(output)?, warnings))
}

#[test]
fn index_terms_in_macro_labels_link_back_to_their_section() -> Result<(), Error> {
    let (html, _) = convert(
        "= Doc\n:acdc-index:\n:experimental:\n\n== Shortcuts\n\n\
         Press btn:[((Save))] or kbd:[((Ctrl))+S] and ((Plain)).\n\n\
         [index]\n== Index\n",
        true,
    )?;
    for (term, anchor) in [("Ctrl", 1), ("Plain", 2), ("Save", 0)] {
        let entry = format!("<dt>{term}\n <a href=\"#_indexterm_{anchor}\">Shortcuts</a></dt>");
        assert!(html.contains(&entry), "missing {entry:?} in:\n{html}");
    }
    Ok(())
}

#[test]
fn standalone_labels_report_docinfo_warnings_once() -> Result<(), Error> {
    let (_, warnings) = convert(
        "= Doc\n:docinfo: bogus\n:experimental:\n\nPress btn:[Save] or kbd:[Ctrl+S].\n",
        false,
    )?;
    let docinfo = warnings
        .iter()
        .filter(|warning| warning.message.contains("unknown docinfo value"))
        .count();
    assert_eq!(docinfo, 1, "{warnings:?}");
    Ok(())
}
