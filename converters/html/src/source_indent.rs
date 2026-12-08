use std::{borrow::Borrow, io::Write};

use acdc_converters_core::{Diagnostics, TraversalContext};
use acdc_parser::ast::{AttributeValueRef, AttributesRef, ContentRef};

use crate::source::SourceInline;

const MAX_INDENT: u16 = 1024;

impl<'a, W: Write> crate::HtmlVisitor<'a, '_, W> {
    pub(crate) fn visit_indented_inlines(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        content: ContentRef<'_>,
        element_attributes: Option<AttributesRef<'_>>,
    ) -> Result<(), crate::Error> {
        let width = resolve(element_attributes, traversal, &mut self.diagnostics);
        crate::source::with_source_inlines(
            content,
            element_attributes,
            crate::callouts::font_icons(traversal),
            width,
            |inlines| self.visit_source_inlines(traversal, inlines),
        )
    }
}

pub(crate) fn resolve(
    element_attributes: Option<AttributesRef<'_>>,
    attributes: &TraversalContext<'_>,
    diagnostics: &mut Diagnostics<'_>,
) -> Option<u16> {
    let local = match element_attributes.and_then(|attributes| attributes.get("indent")) {
        Some(AttributeValueRef::Text(value)) => Some(value),
        _ => None,
    };
    let value = local.or_else(|| {
        matches!(
            element_attributes.and_then(|attributes| attributes.get("style")),
            Some(AttributeValueRef::Text("source"))
        )
        .then(|| {
            attributes
                .get("source-indent")
                .and_then(|value| value.text())
        })
        .flatten()
    })?;
    match value.trim().parse::<i128>() {
        Ok(value) if value < 0 => None,
        Ok(value) if value <= i128::from(MAX_INDENT) => u16::try_from(value).ok(),
        _ => {
            diagnostics.warn_with_advice(
                format!("unsupported source indentation {value:?}; keeping the original indentation"),
                "Use an integer from 0 to 1024, or a negative value to keep the original indentation.",
            );
            None
        }
    }
}

fn common_indent<'inline>(inlines: impl Iterator<Item = SourceInline<'inline>>) -> usize {
    let mut minimum = None;
    let mut leading = true;
    let mut width = 0;
    for node in inlines {
        if let Some(text) = node.text() {
            for byte in text.bytes() {
                match byte {
                    b'\n' => {
                        leading = true;
                        width = 0;
                    }
                    b' ' | b'\t' if leading => width += 1,
                    _ if leading => {
                        minimum = Some(minimum.map_or(width, |minimum: usize| minimum.min(width)));
                        leading = false;
                    }
                    _ => {}
                }
            }
        } else if leading {
            minimum = Some(minimum.map_or(width, |minimum: usize| minimum.min(width)));
            leading = false;
        }
    }
    minimum.unwrap_or(0)
}

/// Own only the replacement text; the replacement pieces borrow this buffer.
pub(crate) struct IndentedSource {
    text: Vec<Option<String>>,
}

impl IndentedSource {
    pub(crate) fn new<'inline>(
        inlines: impl Iterator<Item = SourceInline<'inline>> + Clone,
        width: Option<u16>,
    ) -> Option<Self> {
        let width = usize::from(width?);
        let common = common_indent(inlines.clone());
        if width == common
            && !inlines
                .clone()
                .filter_map(SourceInline::text)
                .any(|text| text.contains('\t'))
        {
            return None;
        }
        let indent = " ".repeat(width);
        let mut leading = true;
        let mut trim = common;
        let text = inlines
            .map(|node| {
                let Some(text) = node.text() else {
                    let prefix = leading.then(|| indent.clone());
                    leading = false;
                    return prefix;
                };
                let mut output = String::with_capacity(text.len());
                for part in text.split_inclusive('\n') {
                    let part = if leading {
                        let count = part
                            .bytes()
                            .take_while(|byte| matches!(byte, b' ' | b'\t'))
                            .count()
                            .min(trim);
                        trim -= count;
                        part.split_at(count).1
                    } else {
                        part
                    };
                    if leading && !part.is_empty() && part != "\n" {
                        output.push_str(&indent);
                        leading = false;
                    }
                    output.push_str(part);
                    if part.ends_with('\n') {
                        leading = true;
                        trim = common;
                    }
                }
                Some(output)
            })
            .collect();
        Some(Self { text })
    }

    /// Each piece with its indented text. Text pieces render their new text;
    /// a structured piece at a line start follows its indentation as verbatim text.
    pub(crate) fn apply<'s>(
        &'s self,
        inlines: impl IntoIterator<Item = impl Borrow<SourceInline<'s>>>,
    ) -> Vec<SourceInline<'s>> {
        let mut output = Vec::with_capacity(self.text.len());
        for (inline, text) in inlines.into_iter().zip(&self.text) {
            let &inline = inline.borrow();
            let Some(text) = text.as_deref() else {
                output.push(inline);
                continue;
            };
            if let Some(replacement) = inline.with_text(text) {
                output.push(replacement);
            } else {
                if !text.is_empty() {
                    output.push(SourceInline::verbatim(text));
                }
                output.push(inline);
            }
        }
        output
    }
}

#[cfg(test)]
mod tests {
    use acdc_converters_core::WarningSource;
    use acdc_parser::{
        AttributeValue, CompatibilityMode, ElementAttributes, Options, ParseResult,
        ast::{InlineKind, InlineRef},
        extensions::InlineSpec,
    };

    use super::*;
    use crate::{
        source::{SourceText, TextKind},
        test_support::{
            TestError, defaulted_listing, first_attributes, first_inlines, generated_paragraph,
            parse,
        },
    };

    /// How a listing sets its local `indent`.
    enum Local {
        Absent,
        /// A value no attribute list spells.
        Unset(AttributeValue<'static>),
        /// `indent=<source>`, which reads back as `value`.
        Written {
            source: &'static str,
            value: &'static str,
        },
    }

    impl Local {
        fn listing(&self, style: Option<&'static str>) -> Result<ParseResult, TestError> {
            let attributes = match self {
                Self::Absent => style.map(String::from),
                Self::Unset(value) => {
                    let mut defaults = ElementAttributes::default();
                    defaults.insert_if_absent("indent".into(), value.clone());
                    return defaulted_listing(defaults, style);
                }
                Self::Written { source, .. } => Some(
                    style.map_or_else(String::new, |style| format!("{style},"))
                        + "indent="
                        + source,
                ),
            };
            parse(&attributes.map_or_else(
                || String::from("----\ncode\n----\n"),
                |attributes| format!("[{attributes}]\n----\ncode\n----\n"),
            ))
        }

        fn value(&self) -> Option<AttributeValueRef<'static>> {
            match self {
                Self::Absent => None,
                Self::Unset(AttributeValue::Bool(value)) => Some(AttributeValueRef::Bool(*value)),
                Self::Unset(_) => Some(AttributeValueRef::None),
                Self::Written { value, .. } => Some(AttributeValueRef::Text(value)),
            }
        }
    }

    fn parsed(inlines: Vec<InlineRef<'_>>) -> Vec<SourceInline<'_>> {
        inlines.into_iter().map(SourceInline::Parsed).collect()
    }

    fn text_kind(inline: SourceInline<'_>) -> Option<TextKind<'_>> {
        match inline {
            SourceInline::Text(SourceText { kind, .. }) => Some(kind),
            SourceInline::Parsed(_) => None,
        }
    }

    #[test]
    fn local_indent_preserves_quoting_presence_limits_and_source_default() -> Result<(), TestError>
    {
        let document = parse(":source-indent: 4\n\nText.")?;
        let traversal = TraversalContext::new(document.document().attributes());
        let source = WarningSource::new("html");
        let written = |source, value| Local::Written { source, value };
        for style in [None, Some("source"), Some("literal")] {
            for (local, expected, warning) in [
                (Local::Absent, None, false),
                (Local::Unset(AttributeValue::None), None, false),
                (Local::Unset(AttributeValue::Bool(false)), None, false),
                (written("2", "2"), Some(2), false),
                (written("'\"2\"'", "\"2\""), None, true),
                (written("\"' 2 '\"", "' 2 '"), None, true),
                (written("0", "0"), Some(0), false),
                (written("-1", "-1"), None, false),
                (written("1024", "1024"), Some(1024), false),
                (written("1025", "1025"), None, true),
                (written("", ""), None, true),
            ] {
                let listing = local.listing(style)?;
                let attributes = first_attributes(&listing)?;
                assert_eq!(attributes.get("indent"), local.value());
                assert_eq!(attributes.get("style"), style.map(AttributeValueRef::Text));
                let fallback = matches!(local, Local::Absent | Local::Unset(_));
                let expected = if fallback && style == Some("source") {
                    Some(4)
                } else {
                    expected
                };
                let mut warnings = Vec::new();
                assert_eq!(
                    resolve(
                        Some(attributes),
                        &traversal,
                        &mut Diagnostics::new(&source, &mut warnings)
                    ),
                    expected
                );
                assert_eq!(warnings.len(), usize::from(warning));
            }
        }
        let mut warnings = Vec::new();
        assert_eq!(
            resolve(
                None,
                &traversal,
                &mut Diagnostics::new(&source, &mut warnings)
            ),
            None
        );
        assert_eq!(warnings.len(), 0);
        Ok(())
    }

    #[test]
    fn normalization_retains_relative_indent_across_node_boundaries() -> Result<(), TestError> {
        let document = generated_paragraph(
            ["  ", "  α\n    ", "\n      β\n    γ"].map(|text| InlineSpec::Text(text.into())),
        )?;
        let inlines = parsed(first_inlines(&document)?);
        assert_eq!(inlines.len(), 3);
        for (width, expected) in [(0, "α\n\n  β\nγ"), (2, "  α\n\n    β\n  γ")] {
            let normalized = IndentedSource::new(inlines.iter().copied(), Some(width))
                .ok_or("expected indentation to change")?;
            let output = normalized.apply(&inlines);
            assert_eq!(
                output
                    .iter()
                    .copied()
                    .filter_map(SourceInline::text)
                    .collect::<String>(),
                expected
            );
            assert_eq!(output.len(), inlines.len());
            assert!(
                output
                    .iter()
                    .all(|&inline| matches!(text_kind(inline), Some(TextKind::Plain)))
            );
        }
        Ok(())
    }

    #[test]
    fn unchanged_indentation_needs_no_replacement_buffer() -> Result<(), TestError> {
        let document = parse("----\n  first\n    second\n----\n")?;
        let inlines = parsed(first_inlines(&document)?);
        assert_eq!(texts(&inlines), [Some("  first\n    second")]);
        assert!(IndentedSource::new(inlines.iter().copied(), None).is_none());
        assert!(IndentedSource::new(inlines.iter().copied(), Some(2)).is_none());
        Ok(())
    }

    fn texts<'a>(inlines: &[SourceInline<'a>]) -> Vec<Option<&'a str>> {
        inlines.iter().map(|inline| inline.text()).collect()
    }

    #[test]
    fn normalization_preserves_text_kinds_and_profiles() -> Result<(), TestError> {
        let prefix = generated_paragraph([InlineSpec::Text("  ".into())])?;
        let listing =
            parse("[subs=\"+macros\"]\n----\npass:c,r[  α\n    ]\n      β\n    γ\n----\n")?;
        let inlines = parsed(
            first_inlines(&prefix)?
                .into_iter()
                .chain(first_inlines(&listing)?)
                .collect(),
        );
        assert_eq!(
            texts(&inlines),
            [Some("  "), Some("  α\n    "), Some("\n      β\n    γ")]
        );
        let Some(InlineKind::Raw(original_raw)) = inlines
            .get(1)
            .and_then(|inline| inline.parsed())
            .map(InlineRef::kind)
        else {
            return Err("expected a raw piece".into());
        };
        let profile = original_raw.substitutions().collect::<Vec<_>>();
        assert_ne!(profile, []);
        for (width, expected) in [(0, "α\n\n  β\nγ"), (2, "  α\n\n    β\n  γ")] {
            let normalized = IndentedSource::new(inlines.iter().copied(), Some(width))
                .ok_or("expected indentation to change")?;
            let output = normalized.apply(&inlines);
            assert_eq!(
                output
                    .iter()
                    .copied()
                    .filter_map(SourceInline::text)
                    .collect::<String>(),
                expected
            );
            let kinds = output.iter().copied().map(text_kind).collect::<Vec<_>>();
            let [
                Some(TextKind::Plain),
                Some(TextKind::Raw(raw)),
                Some(TextKind::Verbatim),
            ] = kinds.as_slice()
            else {
                return Err("text kinds changed".into());
            };
            assert_eq!(raw.substitutions().collect::<Vec<_>>(), profile);
        }
        Ok(())
    }

    #[test]
    fn structured_content_starts_a_line_after_its_indentation() -> Result<(), TestError> {
        for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
            let options = Options::builder().with_compatibility_mode(mode).build()?;
            let document = acdc_parser::parse(
                "[subs=\"+quotes\"]\n----\n\t*bold*\n  after\n----\n",
                &options,
            )?;
            let inlines = parsed(first_inlines(&document)?);
            assert_eq!(texts(&inlines), [Some("\t"), None, Some("\n  after")]);
            let normalized = IndentedSource::new(inlines.iter().copied(), Some(2))
                .ok_or("expected indentation to change")?;
            assert!(normalized.text.get(1).is_some_and(Option::is_some));
            let output = normalized.apply(&inlines);
            assert_eq!(
                texts(&output),
                [Some(""), Some("  "), None, Some("\n   after")]
            );
            let [first, prefix, span, tail] = output.as_slice() else {
                return Err("unexpected normalized fragments".into());
            };
            for text in [first, prefix, tail] {
                assert!(matches!(text_kind(*text), Some(TextKind::Verbatim)));
            }
            let Some(InlineKind::Formatted(span)) = span.parsed().map(InlineRef::kind) else {
                return Err("expected the formatting span".into());
            };
            assert_eq!(span.content().inlines().count(), 1);
        }
        Ok(())
    }
}
