use std::{io, rc::Rc};

use acdc_converters_core::{
    Diagnostics, Options as ConverterOptions, TraversalContext, WarningSource,
    visitor::DocumentVisitor,
};
use acdc_parser::{Options, parse};

use crate::{Converter, Error, HtmlVariant, HtmlVisitor, RenderOptions};

type TestError = Box<dyn std::error::Error>;

#[test]
fn frame_preserves_document_converter_and_replay_snapshots() -> Result<(), TestError> {
    let replay = parse(
        ":lang: es\n:toc: right\n:toc-class: replay-toc\n\nBody.\n",
        &Options::default(),
    )?;
    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        for (title_attributes, expected_id) in [
            ("[.alpha.beta.alpha]", "last"),
            ("[#first.alpha.beta.alpha]", "first"),
        ] {
            let parsed = parse(
                &format!(
                    "[[first]]\n[[last]]\n{title_attributes}\n= Frame\n:lang: fr\n:toc: left\n:toc-class: header-toc\n:revnumber: 1.0\n\nBody.\n"
                ),
                &Options::default(),
            )?;
            let converter = Converter::new_with_variant(
                ConverterOptions::default(),
                Options::builder()
                    .with_attribute("lang", "de")
                    .with_attribute("doctype", "book")
                    .with_attribute("dark-mode", true)
                    .with_attribute("toc", true)
                    .with_attribute("toc-position", "right")
                    .with_attribute("toc-class", "processor-toc")
                    .with_attribute("revnumber", "9.1")
                    .with_attribute("version-label", "Build")
                    .with_attribute("stylesheet", false)
                    .with_attribute("webfonts", false),
                variant,
            )?;
            let source = WarningSource::new("html");
            let mut warnings = Vec::new();
            let mut visitor = HtmlVisitor::new(
                Vec::new(),
                Rc::new(converter),
                RenderOptions::default(),
                Diagnostics::new(&source, &mut warnings),
            );
            let mut traversal = TraversalContext::new(replay.document().attributes());
            visitor.visit_document_start(&mut traversal, parsed.document())?;
            visitor.render_footer_version()?;
            let output = String::from_utf8(visitor.into_writer())?;
            assert!(output.contains("<html lang=\"fr\">"), "{output}");
            assert!(output.contains(&format!("<body id=\"{expected_id}\" class=\"book dark header-toc toc-left alpha beta alpha\">")), "{output}");
            assert!(output.ends_with("Build 9.1<br>\n"), "{output}");
            assert!(warnings.is_empty(), "{warnings:?}");
        }
    }
    Ok(())
}

#[test]
fn frame_keeps_embedded_return_and_css_signature_error() -> Result<(), TestError> {
    let parsed = parse("= Frame\n\nBody.\n", &Options::default())?;
    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        for embedded in [false, true] {
            let converter = Converter::new_with_variant(
                ConverterOptions::default(),
                Options::builder()
                    .with_attribute("css-signature", "old-id")
                    .with_attribute("stylesheet", false)
                    .with_attribute("webfonts", false),
                variant,
            )?;
            let source = WarningSource::new("html");
            let mut warnings = Vec::new();
            let mut visitor = HtmlVisitor::new(
                Vec::new(),
                Rc::new(converter),
                RenderOptions {
                    embedded,
                    ..RenderOptions::default()
                },
                Diagnostics::new(&source, &mut warnings),
            );
            let mut traversal = TraversalContext::new(parsed.document().attributes());
            let result = visitor.visit_document_start(&mut traversal, parsed.document());
            let output = String::from_utf8(visitor.into_writer())?;
            if embedded {
                result?;
                assert!(output.is_empty(), "{output}");
            } else {
                assert!(matches!(result, Err(Error::UnsupportedCssSignature)));
                assert!(output.starts_with("<!DOCTYPE html>\n"));
                assert!(output.ends_with("</head>\n"), "{output}");
                assert!(!output.contains("<body"), "{output}");
            }
            assert!(warnings.is_empty(), "{warnings:?}");
        }
    }
    Ok(())
}

struct RefusingWriter;

impl io::Write for RefusingWriter {
    fn write(&mut self, _bytes: &[u8]) -> io::Result<usize> {
        Err(io::Error::other("closed"))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn frame_propagates_writer_failure_before_css_signature_validation() -> Result<(), TestError> {
    let parsed = parse("= Frame\n\nBody.\n", &Options::default())?;
    let converter = Converter::new_with_variant(
        ConverterOptions::default(),
        Options::builder().with_attribute("css-signature", "old-id"),
        HtmlVariant::Standard,
    )?;
    let source = WarningSource::new("html");
    let mut warnings = Vec::new();
    let mut visitor = HtmlVisitor::new(
        RefusingWriter,
        Rc::new(converter),
        RenderOptions::default(),
        Diagnostics::new(&source, &mut warnings),
    );
    let mut traversal = TraversalContext::new(parsed.document().attributes());
    let result = visitor.visit_document_start(&mut traversal, parsed.document());
    assert!(matches!(result, Err(Error::Io(error)) if error.to_string() == "closed"));
    Ok(())
}

#[test]
fn headerless_frame_uses_converter_toc_placement_for_its_wrapper() -> Result<(), TestError> {
    let parsed = parse("== Section\n\nBody.\n", &Options::default())?;
    assert!(parsed.document().header().is_none());
    assert_eq!(parsed.document().toc_entries().len(), 1);
    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        for (converter_placement, replay_placement, has_wrapper) in
            [("left", "preamble", true), ("preamble", "left", false)]
        {
            let replay = parse(
                &format!(":toc: {replay_placement}\n\nBody.\n"),
                &Options::default(),
            )?;
            let mut converter = Converter::new_with_variant(
                ConverterOptions::default(),
                Options::builder()
                    .with_attribute("toc", true)
                    .with_attribute("toc-placement", converter_placement),
                variant,
            )?;
            converter.toc_entries.clone_from(
                &parsed
                    .document()
                    .toc_entries()
                    .map(acdc_parser::edit::TocEntry::from)
                    .collect(),
            );
            let source = WarningSource::new("html");
            let mut warnings = Vec::new();
            let mut visitor = HtmlVisitor::new(
                Vec::new(),
                Rc::new(converter),
                RenderOptions::default(),
                Diagnostics::new(&source, &mut warnings),
            );
            let mut traversal = TraversalContext::new(replay.document().attributes());
            visitor.visit_body_content_start(&mut traversal, parsed.document())?;
            let output = String::from_utf8(visitor.into_writer())?;
            let opener = if variant == HtmlVariant::Standard {
                "<div id=\"header\">"
            } else {
                "<header id=\"header\">"
            };
            assert_eq!(output.starts_with(opener), has_wrapper, "{output}");
            assert!(warnings.is_empty(), "{warnings:?}");
        }
    }
    Ok(())
}
