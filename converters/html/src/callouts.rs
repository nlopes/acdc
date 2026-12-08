use acdc_converters_core::TraversalContext;
use acdc_parser::ast::{AttributeValueRef, AttributesRef, InlineKind};

use crate::source::{SourceInline, SourceInlines, SourceText, TextKind};

pub(crate) fn font_icons(attributes: &TraversalContext<'_>) -> bool {
    attributes.get("icons").and_then(|value| value.text()) == Some("font")
}

/// A callout marker. Its icon carries `style` inline, when given; text
/// markers inherit their color, so they take no style.
pub(crate) fn marker_html(number: usize, font_icons: bool, style: Option<&str>) -> String {
    match (font_icons, style) {
        (true, None) => {
            format!("<i class=\"conum\" data-value=\"{number}\"></i><b>({number})</b>")
        }
        (true, Some(style)) => format!(
            "<i class=\"conum\" data-value=\"{number}\" style=\"{style}\"></i><b>({number})</b>"
        ),
        (false, _) => format!("<b class=\"conum\">({number})</b>"),
    }
}

/// Only parsed callouts permit removal of a neighboring comment guard.
///
/// Returns `None` when no guard changes. Otherwise returns the guarded
/// sequence without empty plain or verbatim text.
pub(crate) fn strip_guards<'a>(
    inlines: SourceInlines<'a>,
    attributes: Option<AttributesRef<'_>>,
    font_icons: bool,
) -> Option<Vec<SourceInline<'a>>> {
    if !font_icons {
        return None;
    }
    let prefix = match attributes.and_then(|attributes| attributes.get("line-comment")) {
        Some(AttributeValueRef::Text(value)) => Some(value),
        _ => None,
    };
    let mut guarded = None;
    for (index, inline) in inlines.iter().enumerate() {
        let replacement = text(Some(inline)).and_then(|original| {
            let mut content = original;
            if index
                .checked_sub(1)
                .is_some_and(|previous| is_xml_callout(inlines, previous))
            {
                content = content.strip_prefix("-->").unwrap_or(content);
            }
            if inlines.get(index + 1).is_some_and(is_callout) {
                if is_xml_callout(inlines, index + 1) {
                    content = content.strip_suffix("<!--").unwrap_or(content);
                }
                content = strip_line_guard(content, prefix);
            }
            if content.len() == original.len() {
                return None;
            }
            inline.with_text(content)
        });
        if let Some(changed) = replacement {
            let pieces = guarded.get_or_insert_with(|| {
                let mut pieces = Vec::with_capacity(inlines.len());
                pieces.extend(inlines.iter().take(index));
                pieces
            });
            pieces.push(changed);
        } else if let Some(pieces) = &mut guarded {
            pieces.push(inline);
        }
    }
    if let Some(pieces) = &mut guarded {
        pieces.retain(|&inline| text(Some(inline)) != Some(""));
    }
    guarded
}

/// The text of a plain or verbatim piece, which a guard can surround.
fn text(inline: Option<SourceInline<'_>>) -> Option<&str> {
    match inline? {
        SourceInline::Text(SourceText {
            kind: TextKind::Plain | TextKind::Verbatim,
            text,
        }) => Some(text),
        SourceInline::Text(_) => None,
        SourceInline::Parsed(node) => {
            if let InlineKind::Verbatim(node) = node.kind() {
                Some(node.text())
            } else if let InlineKind::Plain(node) = node.kind() {
                Some(node.text())
            } else {
                None
            }
        }
    }
}

fn is_callout(inline: SourceInline<'_>) -> bool {
    inline
        .parsed()
        .is_some_and(|node| matches!(node.kind(), InlineKind::Callout(_)))
}

fn is_xml_callout(inlines: SourceInlines<'_>, index: usize) -> bool {
    inlines.get(index).is_some_and(is_callout)
        && index
            .checked_sub(1)
            .and_then(|previous| text(inlines.get(previous)))
            .is_some_and(|text| text.ends_with("<!--"))
        && text(inlines.get(index + 1)).is_some_and(|text| text.starts_with("-->"))
}

fn strip_line_guard<'text>(text: &'text str, prefix: Option<&str>) -> &'text str {
    // Try one optional ASCII space; the prefix itself may also end in spaces.
    let candidate = text.strip_suffix(' ').unwrap_or(text);
    if let Some(prefix) = prefix {
        if prefix.is_empty() {
            text
        } else {
            candidate
                .strip_suffix(prefix)
                .or_else(|| text.strip_suffix(prefix))
                .unwrap_or(text)
        }
    } else {
        ["//", "#", "--", ";;"]
            .into_iter()
            .find_map(|prefix| candidate.strip_suffix(prefix))
            .unwrap_or(text)
    }
}

#[cfg(test)]
mod tests {
    use acdc_parser::{AttributeValue, ElementAttributes, ParseResult};

    use super::*;
    use crate::test_support::{
        TestError, defaulted_listing, first_attributes, first_content, parse,
    };

    fn listing(attributes: &str) -> Result<ParseResult, TestError> {
        parse(&format!("[{attributes}]\n----\ncode\n----\n"))
    }

    fn line_comment(value: AttributeValue<'static>) -> Result<ParseResult, TestError> {
        let mut defaults = ElementAttributes::default();
        defaults.insert_if_absent("line-comment".into(), value);
        defaulted_listing(defaults, Some("source"))
    }

    #[test]
    fn callout_guards_preserve_nontext_empty_quoted_and_disabled_controls() -> Result<(), TestError>
    {
        let content = parse("[source]\n----\nvalue # <1>\n----\n")?;
        let original = SourceInlines::Parsed(first_content(&content)?);
        for (block, prefix, expected) in [
            (listing("source")?, None, "value "),
            (
                line_comment(AttributeValue::None)?,
                Some(AttributeValueRef::None),
                "value ",
            ),
            (
                line_comment(AttributeValue::Bool(false))?,
                Some(AttributeValueRef::Bool(false)),
                "value ",
            ),
            (
                listing("source,line-comment=#")?,
                Some(AttributeValueRef::Text("#")),
                "value ",
            ),
            (
                listing("source,line-comment=\"'#'\"")?,
                Some(AttributeValueRef::Text("'#'")),
                "value # ",
            ),
            (
                listing("source,line-comment='\"#\"'")?,
                Some(AttributeValueRef::Text("\"#\"")),
                "value # ",
            ),
            (
                listing("source,line-comment=")?,
                Some(AttributeValueRef::Text("")),
                "value # ",
            ),
            (
                listing("source,line-comment=?")?,
                Some(AttributeValueRef::Text("?")),
                "value # ",
            ),
        ] {
            let attributes = first_attributes(&block)?;
            assert_eq!(attributes.get("line-comment"), prefix);
            let attributes = Some(attributes);
            let guarded = strip_guards(original, attributes, true);
            let output = guarded.as_deref().map_or(original, SourceInlines::pieces);
            assert_eq!(text(output.get(0)), Some(expected));
            assert_eq!(guarded.is_none(), expected == "value # ");
            assert!(strip_guards(original, attributes, false).is_none());
            assert_eq!(output.len(), 2);
            assert!(output.get(1).is_some_and(is_callout));
        }
        Ok(())
    }
}
