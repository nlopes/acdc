use std::{io, rc::Rc};

use acdc_converters_core::{
    Diagnostics, Options as ConverterOptions, TraversalContext, WarningSource,
    visitor::InlineVisitor,
};
use acdc_parser::{
    DocumentAttributes, Options, ParseInlineResult, Substitution, SymbolKind,
    ast::{InlineKind, InlinePassthroughRef, InlineRef},
    parse_inline,
};

use crate::{
    Converter, Error, HtmlVariant, HtmlVisitor, RenderOptions,
    test_support::{TestError, first_inlines},
};

/// The retained passthrough that `parsed` starts with.
fn first_passthrough(parsed: &ParseInlineResult) -> Result<InlinePassthroughRef<'_>, TestError> {
    let Some(InlineKind::Passthrough(pass)) =
        parsed.content().inlines().next().map(InlineRef::kind)
    else {
        return Err("expected a retained passthrough".into());
    };
    Ok(pass)
}

#[test]
fn leaf_inputs_can_be_dropped_before_the_visitor() -> Result<(), TestError> {
    let attributes = DocumentAttributes::default();
    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        let converter = Rc::new(Converter::new_with_variant(
            ConverterOptions::default(),
            Options::builder(),
            variant,
        )?);
        let source = WarningSource::new("html");
        let mut warnings = Vec::new();
        let mut visitor = HtmlVisitor::new(
            Vec::new(),
            converter,
            RenderOptions::default(),
            Diagnostics::new(&source, &mut warnings),
        );
        let mut traversal = TraversalContext::new(&attributes);
        let options = RenderOptions::default();
        {
            let text = String::from("temporary <text>");
            visitor.render_plain(&text, &options, &[Substitution::Replacements])?;
            visitor.render_verbatim(&text, &[])?;
            let source = String::from("[source]\n----\ncode <3>\n----\n");
            let listing = acdc_parser::parse(&source, &Options::default())?;
            let callout = first_inlines(&listing)?
                .into_iter()
                .find_map(|node| {
                    if let InlineKind::Callout(callout) = node.kind() {
                        Some(callout)
                    } else {
                        None
                    }
                })
                .ok_or("expected a callout")?;
            visitor.render_callout_ref(&traversal, callout)?;
            let source = String::from(
                r"pass:m[pass:[temporary-pass\]] latexmath:[x < y] https://example.test footnote:temporary[Note]",
            );
            let fragment = parse_inline(&source, &Options::default())?;
            let mut macros = 0;
            for node in fragment.content().inlines() {
                let kind = node.kind();
                if let InlineKind::Passthrough(pass) = kind {
                    visitor.render_pass(pass)?;
                    macros += 1;
                } else if let InlineKind::Stem(stem) = kind {
                    visitor.render_stem(&mut traversal, stem)?;
                    macros += 1;
                } else if let InlineKind::Autolink(link) = kind {
                    visitor.render_autolink(link, &options)?;
                    macros += 1;
                } else if let InlineKind::Footnote(note) = kind {
                    visitor.render_footnote(&traversal, note, &options)?;
                    macros += 1;
                }
            }
            assert_eq!(macros, 4);
        }
        let output = String::from_utf8(visitor.into_writer())?;
        assert!(output.contains("temporary-pass"), "{output}");
        assert!(output.contains("x &lt; y"), "{output}");
        assert!(output.contains("<b class=\"conum\">(3)</b>"), "{output}");
        if variant == HtmlVariant::Standard {
            assert!(output.contains("id=\"_footnote_temporary\""), "{output}");
        }
        assert!(warnings.is_empty(), "{warnings:?}");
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
fn raw_capture_owns_text_even_when_writing_its_placeholder_fails() -> Result<(), TestError> {
    let converter = Rc::new(Converter::new_with_variant(
        ConverterOptions::default(),
        Options::builder(),
        HtmlVariant::Standard,
    )?);
    let source = WarningSource::new("html");
    let mut warnings = Vec::new();
    let mut visitor = HtmlVisitor::new(
        RefusingWriter,
        converter,
        RenderOptions::default(),
        Diagnostics::new(&source, &mut warnings),
    );
    visitor.captured_raw_fragments = Some(Vec::new());
    {
        let source = String::from("pass:[temporary <raw>]");
        let parsed = parse_inline(&source, &Options::default())?;
        let Some(InlineKind::Raw(raw)) = parsed.content().inlines().next().map(InlineRef::kind)
        else {
            return Err("expected raw text".into());
        };
        assert!(matches!(
            visitor.render_raw(raw, raw.text()),
            Err(Error::Io(_))
        ));
    }
    let captured = visitor
        .captured_raw_fragments
        .as_ref()
        .ok_or("expected raw capture")?;
    assert_eq!(captured.len(), 1);
    assert_eq!(
        captured.first().map(String::as_str),
        Some("temporary <raw>")
    );
    Ok(())
}

#[test]
fn retained_pass_skips_empty_text_but_propagates_write_errors() -> Result<(), TestError> {
    let converter = Rc::new(Converter::new_with_variant(
        ConverterOptions::default(),
        Options::builder(),
        HtmlVariant::Standard,
    )?);
    let source = WarningSource::new("html");
    let mut warnings = Vec::new();
    let mut visitor = HtmlVisitor::new(
        RefusingWriter,
        converter,
        RenderOptions::default(),
        Diagnostics::new(&source, &mut warnings),
    );
    let empty = parse_inline(r"pass:m[pass:[\]]", &Options::default())?;
    let empty = first_passthrough(&empty)?;
    assert_eq!(empty.text(), Some(""));
    visitor.render_pass(empty)?;
    let content = parse_inline(r"pass:m[pass:[content\]]", &Options::default())?;
    let content = first_passthrough(&content)?;
    assert_eq!(content.text(), Some("content"));
    assert!(matches!(visitor.render_pass(content), Err(Error::Io(_))));
    Ok(())
}

#[test]
fn span_warning_order_and_inline_state_survive_a_write_error() -> Result<(), TestError> {
    let attributes = DocumentAttributes::default();
    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        let converter = Rc::new(Converter::new_with_variant(
            ConverterOptions::default(),
            Options::builder(),
            variant,
        )?);
        let source = WarningSource::new("html");
        let mut warnings = Vec::new();
        let mut visitor = HtmlVisitor::new(
            RefusingWriter,
            converter,
            RenderOptions::default(),
            Diagnostics::new(&source, &mut warnings),
        );
        let mut traversal = TraversalContext::new(&attributes);
        {
            let source = String::from("[big \t small big]#highlight#");
            let parsed = parse_inline(&source, &Options::default())?;
            let node = parsed.content().inlines().next().ok_or("expected a span")?;
            let InlineKind::Formatted(span) = node.kind() else {
                return Err("expected a span".into());
            };
            assert_eq!(
                span.roles().iter().collect::<Vec<_>>(),
                ["big", "small", "big"]
            );
            assert!(matches!(
                visitor.visit_inline_node(&mut traversal, node),
                Err(Error::Io(_))
            ));
        }
        assert!(!visitor.render_options.in_inline_span);
        drop(visitor);
        assert_eq!(
            warnings
                .iter()
                .map(|warning| warning.message.as_ref())
                .collect::<Vec<_>>(),
            [
                "deprecated role `big`",
                "deprecated role `small`",
                "deprecated role `big`"
            ]
        );
    }
    Ok(())
}

#[test]
fn rich_inline_sequences_restore_context_after_write_errors() -> Result<(), TestError> {
    let attributes = DocumentAttributes::default();
    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        let converter = Rc::new(Converter::new_with_variant(
            ConverterOptions::default(),
            Options::builder(),
            variant,
        )?);
        let source = WarningSource::new("html");
        let mut warnings = Vec::new();
        let mut visitor = HtmlVisitor::new(
            RefusingWriter,
            converter,
            RenderOptions::default(),
            Diagnostics::new(&source, &mut warnings),
        );
        let mut traversal = TraversalContext::new(&attributes);
        let boundaries = acdc_converters_core::substitutions::TextBoundaries::NONE;
        visitor.text_boundaries = boundaries;
        {
            let source = String::from("*bold _nested_* link:https://example.test[label]");
            let parsed = parse_inline(&source, &Options::default())?;
            assert!(
                acdc_converters_core::visitor::InlineVisitor::visit_inline_nodes(
                    &mut visitor,
                    &mut traversal,
                    parsed.content()
                )
                .is_err()
            );
        }
        assert_eq!(visitor.text_boundaries, boundaries);
        assert!(!visitor.render_options.in_inline_span);
        assert!(visitor.inline_link.is_none());
        drop(visitor);
        assert!(warnings.is_empty(), "{warnings:?}");
    }
    Ok(())
}

#[test]
fn typed_content_can_be_dropped_before_the_visitor_in_each_render_mode() -> Result<(), TestError> {
    let attributes = DocumentAttributes::default();
    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        for (basic, toc) in [(false, false), (true, false), (false, true)] {
            let converter = Rc::new(Converter::new_with_variant(
                ConverterOptions::default(),
                Options::builder(),
                variant,
            )?);
            let source = WarningSource::new("html");
            let mut warnings = Vec::new();
            let mut visitor = HtmlVisitor::new(
                Vec::new(),
                converter,
                RenderOptions {
                    inlines_basic: basic,
                    toc_mode: toc,
                    ..RenderOptions::default()
                },
                Diagnostics::new(&source, &mut warnings),
            );
            let mut traversal = TraversalContext::new(&attributes);
            let boundaries = visitor.text_boundaries;
            {
                let source = String::from(
                    "*bold _nested_* link:https://example.test[*label*] image:photo.png[Alt] \
                     btn:[Save] kbd:[Ctrl+X] menu:File[Open > Recent] icon:heart[alt=Heart] \
                     ((index label)) pass:[<i>raw</i>] latexmath:[x < y]",
                );
                let options = Options::builder()
                    .with_attribute("experimental", "")
                    .build()?;
                let parsed = parse_inline(&source, &options)?;
                acdc_converters_core::visitor::InlineVisitor::visit_inline_nodes(
                    &mut visitor,
                    &mut traversal,
                    parsed.content(),
                )?;
            }
            assert_eq!(visitor.text_boundaries, boundaries);
            assert!(!visitor.render_options.in_inline_span);
            {
                let source = String::from(" trailing fragment");
                let parsed = parse_inline(&source, &Options::default())?;
                for node in parsed.content().inlines() {
                    acdc_converters_core::visitor::InlineVisitor::visit_inline_node(
                        &mut visitor,
                        &mut traversal,
                        node,
                    )?;
                }
            }
            let output = String::from_utf8(visitor.into_writer())?;
            for text in [
                "bold",
                "nested",
                "label",
                "photo.png",
                "Save",
                "Ctrl",
                "Open",
                "index label",
                "trailing fragment",
            ] {
                assert!(
                    output.contains(text),
                    "{variant:?}, basic={basic}, toc={toc}: {output}"
                );
            }
            assert!(
                !output.contains("<a href=\"https://example.test\"><a"),
                "{output}"
            );
            assert!(warnings.is_empty(), "{warnings:?}");
        }
    }
    Ok(())
}

#[test]
fn resolved_symbols_keep_html_encoding_without_reinterpreting_source() -> Result<(), TestError> {
    let symbols = parse_inline(
        "a -- b a--b ... (C) (R) (TM) it's -> <- => <= x",
        &Options::default(),
    )?;
    let attributes = DocumentAttributes::default();
    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        let converter = Rc::new(Converter::new_with_variant(
            ConverterOptions::default(),
            Options::builder(),
            variant,
        )?);
        let source = WarningSource::new("html");
        let mut warnings = Vec::new();
        let mut visitor = HtmlVisitor::new(
            Vec::new(),
            converter,
            RenderOptions::default(),
            Diagnostics::new(&source, &mut warnings),
        );
        let mut traversal = TraversalContext::new(&attributes);
        let options = RenderOptions::default();
        let mut expected_output = String::new();
        let mut nodes = symbols
            .content()
            .inlines()
            .filter(|node| matches!(node.kind(), InlineKind::Symbol(_)));
        for (kind, expected) in [
            (SymbolKind::SpacedEmDash, "&thinsp;&mdash;&thinsp;"),
            (SymbolKind::WordBoundedEmDash, "&#8212;&#8203;"),
            (SymbolKind::Ellipsis, "&#8230;&#8203;"),
            (SymbolKind::Copyright, "&#169;"),
            (SymbolKind::RegisteredTrademark, "&#174;"),
            (SymbolKind::Trademark, "&#8482;"),
            (SymbolKind::CurvedApostrophe, "&#8217;"),
            (SymbolKind::RightArrow, "&#8594;"),
            (SymbolKind::LeftArrow, "&#8592;"),
            (SymbolKind::RightDoubleArrow, "&#8658;"),
            (SymbolKind::LeftDoubleArrow, "&#8656;"),
        ] {
            let node = nodes.next().ok_or("expected a symbol")?;
            assert!(matches!(node.kind(), InlineKind::Symbol(symbol) if symbol.kind() == kind));
            expected_output.push_str(expected);
            visitor.render_inline_node_content(&mut traversal, node, &options, &[])?;
        }
        assert!(nodes.next().is_none());
        assert_eq!(String::from_utf8(visitor.into_writer())?, expected_output);
        assert!(warnings.is_empty(), "{warnings:?}");
    }
    Ok(())
}

#[test]
fn escaped_text_keeps_html_character_escaping() -> Result<(), TestError> {
    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        let converter = Rc::new(Converter::new_with_variant(
            ConverterOptions::default(),
            Options::builder(),
            variant,
        )?);
        let source = WarningSource::new("html");
        let mut warnings = Vec::new();
        let mut visitor = HtmlVisitor::new(
            Vec::new(),
            converter,
            RenderOptions::default(),
            Diagnostics::new(&source, &mut warnings),
        );
        visitor.render_plain(
            r"Keep (C) \=> <tag> & raw",
            &RenderOptions::default(),
            &[
                Substitution::SpecialChars,
                Substitution::Quotes,
                Substitution::Replacements,
            ],
        )?;
        let output = String::from_utf8(visitor.into_writer())?;
        assert!(output.contains("(C)"), "{output}");
        assert!(output.contains(r"\=&gt;"), "{output}");
        assert!(output.contains("&lt;tag&gt;"), "{output}");
        assert!(output.contains("&amp; raw"), "{output}");
        assert!(warnings.is_empty(), "{warnings:?}");
    }
    Ok(())
}

#[test]
fn retained_pass_uses_its_own_escaping_setting() -> Result<(), TestError> {
    let converter = Rc::new(Converter::new_with_variant(
        ConverterOptions::default(),
        Options::builder(),
        HtmlVariant::Standard,
    )?);
    let source = WarningSource::new("html");
    let mut warnings = Vec::new();
    let mut visitor = HtmlVisitor::new(
        Vec::new(),
        converter,
        RenderOptions::default(),
        Diagnostics::new(&source, &mut warnings),
    );
    let fragment = parse_inline(r"pass:m[pass:c[<tag> & raw\]]", &Options::default())?;
    visitor.render_pass(first_passthrough(&fragment)?)?;
    let output = String::from_utf8(visitor.into_writer())?;
    assert!(output.contains("&lt;tag&gt; &amp; raw"), "{output}");
    assert!(warnings.is_empty(), "{warnings:?}");
    Ok(())
}
