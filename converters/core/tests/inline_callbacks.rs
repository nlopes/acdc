//! Inline callbacks keep document attributes while visiting temporary content.

use acdc_converters_core::{
    TraversalContext,
    visitor::{BlockVisitor, DocumentVisitor, InlineVisitor, is_formatting_span},
};
use acdc_parser::{
    CompatibilityMode, FormatKind, Options,
    ast::{BlockKind, BlockRef, HeaderRef, InlineKind, InlineRef},
    parse, parse_inline,
};

type Error = Box<dyn std::error::Error>;

const SOURCE: &str = "*Bold* footnote:[Hidden]";

#[derive(Default)]
struct Trace<'doc> {
    entries: Vec<(&'static str, Option<&'doc str>)>,
    text: String,
    fail_at: Option<usize>,
}

impl<'doc> Trace<'doc> {
    fn record(
        &mut self,
        context: &TraversalContext<'doc>,
        node: InlineRef<'_>,
    ) -> Result<(), &'static str> {
        let label = if let InlineKind::Plain(plain) = node.kind() {
            self.text.push_str(plain.text());
            "plain"
        } else if matches!(node.kind(), InlineKind::Formatted(span) if span.kind() == FormatKind::Bold)
        {
            "bold"
        } else if matches!(node.kind(), InlineKind::Footnote(_)) {
            "footnote"
        } else {
            "other"
        };
        let index = self.entries.len();
        self.entries
            .push((label, context.get("marker").and_then(|value| value.text())));
        if self.fail_at == Some(index) {
            Err("stop")
        } else {
            Ok(())
        }
    }
}

#[derive(Default)]
struct TypedTrace<'doc>(Trace<'doc>);

impl<'doc> InlineVisitor<'doc> for TypedTrace<'doc> {
    type Error = &'static str;

    fn visit_inline_node(
        &mut self,
        context: &mut TraversalContext<'doc>,
        node: InlineRef<'_>,
    ) -> Result<(), Self::Error> {
        self.0.record(context, node)
    }
}

#[test]
fn inline_sequence_visits_only_selected_direct_nodes() -> Result<(), Error> {
    let document = parse("= Doc\n:marker: retained\n\nBody.\n", &Options::default())?;
    let mut context = TraversalContext::new(document.document().attributes());
    let mut visitor = TypedTrace::default();
    {
        let fragment = parse_inline(SOURCE, &Options::default())?;
        visitor.visit_inline_nodes(&mut context, fragment.content())?;
    }
    assert_eq!(
        visitor.0.entries,
        [
            ("bold", Some("retained")),
            ("plain", Some("retained")),
            ("footnote", Some("retained")),
        ]
    );
    assert_eq!(visitor.0.text, " ");
    Ok(())
}

#[test]
fn inline_errors_stop_the_sequence_and_retain_attribute_borrows() -> Result<(), Error> {
    let document = parse("= Doc\n:marker: retained\n\nBody.\n", &Options::default())?;
    let mut context = TraversalContext::new(document.document().attributes());
    for fail_at in 0..3 {
        let mut visitor = TypedTrace(Trace {
            fail_at: Some(fail_at),
            ..Trace::default()
        });
        {
            let fragment = parse_inline(SOURCE, &Options::default())?;
            assert_eq!(
                visitor.visit_inline_nodes(&mut context, fragment.content()),
                Err("stop")
            );
        }
        assert_eq!(visitor.0.entries.len(), fail_at + 1);
        assert!(
            visitor
                .0
                .entries
                .iter()
                .all(|entry| entry.1 == Some("retained"))
        );
    }
    Ok(())
}

const SPANS: &[(&str, bool)] = &[
    ("*bold*", true),
    ("_italic_", true),
    ("`monospace`", true),
    ("#highlight#", true),
    ("~subscript~", true),
    ("^superscript^", true),
    ("\"`quotation`\"", true),
    ("'`apostrophe`'", true),
    ("plain", false),
    ("é 😀", false),
    ("word's", false),
    ("image:photo.png[Alt]", false),
    ("footnote:[*Nested*]", false),
    ("https://example.org[*Label*]", false),
];

#[test]
fn typed_document_block_and_inline_callbacks_compose_in_one_converter() -> Result<(), Error> {
    #[derive(Default)]
    struct Rendered(String);

    impl<'doc> BlockVisitor<'doc> for Rendered {
        type Error = &'static str;

        fn visit_block(
            &mut self,
            context: &mut TraversalContext<'doc>,
            block: BlockRef<'doc>,
        ) -> Result<(), Self::Error> {
            if let BlockKind::Paragraph(paragraph) = block.kind() {
                self.visit_inline_nodes(context, paragraph.content())?;
            }
            Ok(())
        }
    }

    impl<'doc> DocumentVisitor<'doc> for Rendered {
        fn visit_header(
            &mut self,
            context: &mut TraversalContext<'doc>,
            header: HeaderRef<'doc>,
        ) -> Result<(), Self::Error> {
            if let Some(title) = header.title() {
                self.visit_inline_nodes(context, title)?;
            }
            Ok(())
        }
    }

    impl<'doc> InlineVisitor<'doc> for Rendered {
        type Error = &'static str;

        fn visit_inline_node(
            &mut self,
            context: &mut TraversalContext<'doc>,
            node: InlineRef<'_>,
        ) -> Result<(), Self::Error> {
            if let InlineKind::Plain(plain) = node.kind() {
                self.0.push_str(plain.text());
            } else if let InlineKind::Formatted(bold) = node.kind()
                && bold.kind() == FormatKind::Bold
            {
                self.visit_inline_nodes(context, bold.content())?;
            }
            Ok(())
        }
    }

    let parsed = parse("= Header\n\nBody *Bold*.\n", &Options::default())?;
    let mut rendered = Rendered::default();
    rendered.visit_document(
        &mut TraversalContext::new(parsed.document().attributes()),
        parsed.document(),
    )?;
    assert_eq!(rendered.0, "HeaderBody Bold.");
    Ok(())
}

#[test]
fn document_and_fragment_inline_sequences_agree_after_temporary_fragments_are_dropped()
-> Result<(), Error> {
    let document = parse("= Doc\n:marker: retained\n\nBody.\n", &Options::default())?;
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        for fail_at in [None, Some(0), Some(1), Some(2)] {
            let trace = || Trace {
                fail_at,
                ..Trace::default()
            };
            let mut paragraph = TypedTrace(trace());
            let mut fragment = TypedTrace(trace());
            let mut context = TraversalContext::new(document.document().attributes());
            {
                let source = String::from(SOURCE);
                let parsed = parse(&source, &options)?;
                let Some(BlockKind::Paragraph(body)) =
                    parsed.document().blocks().next().map(BlockRef::kind)
                else {
                    return Err("expected a paragraph".into());
                };
                let expected = paragraph.visit_inline_nodes(&mut context, body.content());
                let inline = parse_inline(&source, &options)?;
                let actual = fragment.visit_inline_nodes(&mut context, inline.content());
                assert_eq!(actual, expected);
            }
            assert_eq!(fragment.0.entries, paragraph.0.entries);
            assert_eq!(fragment.0.text, paragraph.0.text);
            assert!(
                fragment
                    .0
                    .entries
                    .iter()
                    .all(|entry| entry.1 == Some("retained"))
            );
        }
    }
    Ok(())
}

#[test]
fn typed_trait_objects_accept_fragments_shorter_than_the_document() -> Result<(), Error> {
    let document = parse("= Doc\n:marker: retained\n\nBody.\n", &Options::default())?;
    let mut context = TraversalContext::new(document.document().attributes());
    let mut trace = TypedTrace::default();
    let visitor: &mut dyn InlineVisitor<'_, Error = &'static str> = &mut trace;
    {
        let normalized = String::from("normalized");
        let fragment = parse_inline(&normalized, &Options::default())?;
        visitor.visit_inline_nodes(&mut context, fragment.content())?;
    }
    {
        let fragment = parse_inline(" fragment", &Options::default())?;
        visitor.visit_inline_nodes(&mut context, fragment.content())?;
    }
    let empty = parse_inline("", &Options::default())?;
    visitor.visit_inline_nodes(&mut context, empty.content())?;
    assert_eq!(trace.0.text, "normalized fragment");
    assert_eq!(trace.0.entries.len(), 2);
    assert!(
        trace
            .0
            .entries
            .iter()
            .all(|entry| entry.1 == Some("retained"))
    );
    Ok(())
}

#[test]
fn typed_callbacks_choose_span_children_without_visiting_footnote_bodies() -> Result<(), Error> {
    #[derive(Default)]
    struct Selected<'doc>(Trace<'doc>);

    impl<'doc> InlineVisitor<'doc> for Selected<'doc> {
        type Error = &'static str;

        fn visit_inline_node(
            &mut self,
            context: &mut TraversalContext<'doc>,
            node: InlineRef<'_>,
        ) -> Result<(), Self::Error> {
            self.0.record(context, node)?;
            if let InlineKind::Formatted(span) = node.kind()
                && span.kind() == FormatKind::Bold
            {
                self.visit_inline_nodes(context, span.content())?;
            }
            Ok(())
        }
    }

    let document = parse("Body.\n", &Options::default())?;
    let mut context = TraversalContext::new(document.document().attributes());
    let mut selected = Selected::default();
    let fragment = parse_inline(SOURCE, &Options::default())?;
    selected.visit_inline_nodes(&mut context, fragment.content())?;
    assert_eq!(selected.0.text, "Bold ");
    assert_eq!(
        selected
            .0
            .entries
            .iter()
            .map(|entry| entry.0)
            .collect::<Vec<_>>(),
        ["bold", "plain", "plain", "footnote"]
    );
    Ok(())
}

#[test]
fn standalone_content_reads_preserve_source_spans_and_borrowed_text() -> Result<(), Error> {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        for (source, expected) in SPANS {
            let fragment = parse_inline(source, &options)?;
            let read = fragment.content();
            for (first, second) in read.inlines().zip(fragment.content().inlines()) {
                assert_eq!(first.location(), second.location());
                assert!(first.location().absolute_end() <= source.len());
                if let (InlineKind::Plain(first), InlineKind::Plain(second)) =
                    (first.kind(), second.kind())
                {
                    // Reads borrow the parsed text instead of copying it.
                    assert!(std::ptr::eq(first.text(), second.text()));
                }
            }
            assert_eq!(
                read.inlines().any(is_formatting_span),
                *expected,
                "{mode:?}: {source}"
            );
        }
    }
    Ok(())
}
