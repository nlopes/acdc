//! Source-block content after callout guards and indentation change its text.
//!
//! The parsed tree stays untouched: changed text is a converter-local
//! [`SourceText`] that renders like the parsed inline it replaces.

use acdc_converters_core::substitutions::TextBoundaries;
use acdc_parser::ast::{AttributesRef, ContentRef, InlineKind, InlineRef, RawRef};

use crate::{callouts, source_indent::IndentedSource};

/// One piece of source-block content.
#[derive(Clone, Copy, Debug)]
pub(crate) enum SourceInline<'a> {
    /// A parsed inline, rendered as parsed.
    Parsed(InlineRef<'a>),
    /// Text rendered in place of, or just before, a parsed inline.
    Text(SourceText<'a>),
}

/// Text rendered in place of, or just before, a parsed inline.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SourceText<'a> {
    pub(crate) kind: TextKind<'a>,
    pub(crate) text: &'a str,
}

/// How [`SourceText`] renders.
#[derive(Clone, Copy, Debug)]
pub(crate) enum TextKind<'a> {
    /// Plain text, escaped by the block's substitutions.
    Plain,
    /// Verbatim text, escaped by the block's substitutions.
    Verbatim,
    /// Passthrough text with the parsed node's substitutions, ID, and roles.
    Raw(RawRef<'a>),
}

impl<'a> SourceInline<'a> {
    /// Verbatim text that renders before a parsed inline or in its place.
    pub(crate) fn verbatim(text: &'a str) -> Self {
        Self::Text(SourceText {
            kind: TextKind::Verbatim,
            text,
        })
    }

    /// The parsed inline, unless this piece is replacement text.
    pub(crate) fn parsed(self) -> Option<InlineRef<'a>> {
        match self {
            Self::Parsed(node) => Some(node),
            Self::Text(_) => None,
        }
    }

    /// The text of a plain, verbatim, or raw piece.
    pub(crate) fn text(self) -> Option<&'a str> {
        match self {
            Self::Text(text) => Some(text.text),
            Self::Parsed(node) => match node.kind() {
                InlineKind::Plain(node) => Some(node.text()),
                InlineKind::Verbatim(node) => Some(node.text()),
                InlineKind::Raw(node) => Some(node.text()),
                InlineKind::Formatted(_)
                | InlineKind::StandaloneCurvedApostrophe(_)
                | InlineKind::CharacterReference(_)
                | InlineKind::Symbol(_)
                | InlineKind::LineBreak(_)
                | InlineKind::Anchor(_)
                | InlineKind::Callout(_)
                | InlineKind::Footnote(_)
                | InlineKind::Icon(_)
                | InlineKind::Image(_)
                | InlineKind::KeyboardShortcut(_)
                | InlineKind::Button(_)
                | InlineKind::MenuPath(_)
                | InlineKind::UrlMacro(_)
                | InlineKind::Link(_)
                | InlineKind::Mailto(_)
                | InlineKind::Autolink(_)
                | InlineKind::CrossReference(_)
                | InlineKind::Passthrough(_)
                | InlineKind::Stem(_)
                | InlineKind::IndexTerm(_)
                | _ => None,
            },
        }
    }

    /// The raw node and current text of a raw piece.
    #[cfg(feature = "highlighting")]
    pub(crate) fn raw(self) -> Option<(RawRef<'a>, &'a str)> {
        match self {
            Self::Text(SourceText {
                kind: TextKind::Raw(raw),
                text,
            }) => Some((raw, text)),
            Self::Text(_) => None,
            Self::Parsed(node) => {
                if let InlineKind::Raw(raw) = node.kind() {
                    Some((raw, raw.text()))
                } else {
                    None
                }
            }
        }
    }

    /// Render `text` the way this plain, verbatim, or raw piece renders.
    /// Returns `None` for structured inlines.
    pub(crate) fn with_text(self, text: &'a str) -> Option<Self> {
        let kind = match self {
            Self::Text(replaced) => replaced.kind,
            Self::Parsed(node) => match node.kind() {
                InlineKind::Plain(_) => TextKind::Plain,
                InlineKind::Verbatim(_) => TextKind::Verbatim,
                InlineKind::Raw(raw) => TextKind::Raw(raw),
                InlineKind::Formatted(_)
                | InlineKind::StandaloneCurvedApostrophe(_)
                | InlineKind::CharacterReference(_)
                | InlineKind::Symbol(_)
                | InlineKind::LineBreak(_)
                | InlineKind::Anchor(_)
                | InlineKind::Callout(_)
                | InlineKind::Footnote(_)
                | InlineKind::Icon(_)
                | InlineKind::Image(_)
                | InlineKind::KeyboardShortcut(_)
                | InlineKind::Button(_)
                | InlineKind::MenuPath(_)
                | InlineKind::UrlMacro(_)
                | InlineKind::Link(_)
                | InlineKind::Mailto(_)
                | InlineKind::Autolink(_)
                | InlineKind::CrossReference(_)
                | InlineKind::Passthrough(_)
                | InlineKind::Stem(_)
                | InlineKind::IndexTerm(_)
                | _ => return None,
            },
        };
        Some(Self::Text(SourceText { kind, text }))
    }
}

/// Apply callout guards and indentation, then render the resulting pieces.
pub(crate) fn with_source_inlines<R>(
    content: ContentRef<'_>,
    attributes: Option<AttributesRef<'_>>,
    font_icons: bool,
    width: Option<u16>,
    render: impl FnOnce(SourceInlines<'_>) -> R,
) -> R {
    let original = SourceInlines::Parsed(content);
    let guarded = callouts::strip_guards(original, attributes, font_icons);
    let inlines = guarded.as_deref().map_or(original, SourceInlines::pieces);
    let indentation = IndentedSource::new(inlines.iter(), width);
    let indented = indentation
        .as_ref()
        .map(|source| source.apply(inlines.iter()));
    render(indented.as_deref().map_or(inlines, SourceInlines::pieces))
}

/// A source block borrows its parsed content until an edit changes its pieces.
#[derive(Clone, Copy, Debug)]
pub(crate) enum SourceInlines<'a> {
    Parsed(ContentRef<'a>),
    Pieces {
        inlines: &'a [SourceInline<'a>],
        all_parsed: bool,
    },
}

impl<'a> SourceInlines<'a> {
    pub(crate) fn pieces(inlines: &'a [SourceInline<'a>]) -> Self {
        Self::Pieces {
            inlines,
            all_parsed: inlines.iter().all(|inline| inline.parsed().is_some()),
        }
    }

    pub(crate) fn iter(self) -> impl Iterator<Item = SourceInline<'a>> + Clone {
        let (content, pieces) = match self {
            Self::Parsed(content) => (Some(content), [].as_slice()),
            Self::Pieces { inlines, .. } => (None, inlines),
        };
        content
            .into_iter()
            .flat_map(ContentRef::inlines)
            .map(SourceInline::Parsed)
            .chain(pieces.iter().copied())
    }

    pub(crate) fn get(self, index: usize) -> Option<SourceInline<'a>> {
        match self {
            Self::Parsed(content) => content.inlines().nth(index).map(SourceInline::Parsed),
            Self::Pieces { inlines, .. } => inlines.get(index).copied(),
        }
    }

    pub(crate) fn len(self) -> usize {
        match self {
            Self::Parsed(content) => content.inlines().len(),
            Self::Pieces { inlines, .. } => inlines.len(),
        }
    }

    /// The boundaries for the piece at `index`, inside `outer`.
    ///
    /// Matches [`TextBoundaries::for_inline_refs`] over the pieces' current
    /// text. Neighboring text is never replaceable here, so a replacement reads
    /// only the nearest character on each side, or the boundary behind it when
    /// there is none. Replacement text has no parsed node, so these
    /// boundaries are rebuilt from those characters. Outer neighbors are
    /// unavailable to a rebuild; source blocks start at block level, where
    /// `outer` has none.
    pub(crate) fn boundaries(self, outer: TextBoundaries, index: usize) -> TextBoundaries {
        let outer = outer.with_ordinary_replacements(false);
        let (inlines, all_parsed) = match self {
            Self::Parsed(content) => {
                let mut after = content.inlines();
                let Some(node) = after.nth(index) else {
                    return outer;
                };
                return outer.for_inline_refs(
                    Some(node),
                    content.inlines().take(index).rev(),
                    after,
                );
            }
            Self::Pieces {
                inlines,
                all_parsed,
            } => (inlines, all_parsed),
        };
        let Some(&inline) = inlines.get(index) else {
            return outer;
        };
        let before = inlines.get(..index).unwrap_or_default().iter().rev();
        let after = inlines.get(index + 1..).unwrap_or_default().iter();
        if all_parsed && let SourceInline::Parsed(node) = inline {
            return outer.for_inline_refs(
                Some(node),
                before.copied().filter_map(SourceInline::parsed),
                after.copied().filter_map(SourceInline::parsed),
            );
        }
        let node = inline.parsed();
        let invisible = node.is_some_and(|node| {
            matches!(node.kind(), InlineKind::Anchor(anchor) if !anchor.is_bibliography())
                || matches!(node.kind(), InlineKind::IndexTerm(term) if !term.is_visible())
        });
        let previous = edge(before.copied(), Direction::Backward);
        let next = edge(after.copied(), Direction::Forward);
        if invisible || matches!((previous, next), (Edge::Exhausted, Edge::Exhausted)) {
            // Nothing else to read: the outer context stays whole.
            return node.map_or(outer, |node| {
                outer.for_inline_refs(Some(node), std::iter::empty(), std::iter::empty())
            });
        }
        let continuous = node.is_none_or(|node| {
            matches!(
                node.kind(),
                InlineKind::Plain(_)
                    | InlineKind::Verbatim(_)
                    | InlineKind::Raw(_)
                    | InlineKind::IndexTerm(_)
            )
        });
        let (previous, at_start) = previous.neighbor(outer.at_paragraph_start());
        let (next, at_end) = next.neighbor(outer.at_paragraph_end());
        TextBoundaries::new(at_start, at_end)
            .with_ordinary_replacements(false)
            .with_neighbors(previous.filter(|_| continuous), next.filter(|_| continuous))
    }
}

#[derive(Clone, Copy)]
enum Direction {
    Backward,
    Forward,
}

/// What a scan away from a piece meets first.
#[derive(Clone, Copy)]
enum Edge {
    Character(char),
    /// A line break, which is a paragraph boundary, or a structured inline,
    /// which is not.
    Stop {
        line_break: bool,
    },
    /// No text before the end of the sequence.
    Exhausted,
}

impl Edge {
    /// The neighboring character and whether the piece touches a paragraph boundary.
    fn neighbor(self, outer_boundary: bool) -> (Option<char>, bool) {
        match self {
            Self::Character(character) => (Some(character), character == '\n'),
            Self::Stop { line_break } => (None, line_break),
            Self::Exhausted => (None, outer_boundary),
        }
    }
}

/// Scan neighbors the way [`TextBoundaries::for_inline_refs`] does: hidden
/// anchors and index terms are skipped, visible index terms contribute their
/// label, and other structured inlines stop the scan.
fn edge<'a>(inlines: impl Iterator<Item = SourceInline<'a>>, direction: Direction) -> Edge {
    for inline in inlines {
        let text = match inline {
            SourceInline::Text(text) => text.text,
            SourceInline::Parsed(node) => match node.kind() {
                InlineKind::Plain(text) => text.text(),
                InlineKind::Verbatim(text) => text.text(),
                InlineKind::Raw(text) => text.text(),
                InlineKind::Symbol(symbol) => symbol.text(),
                InlineKind::LineBreak(_) => return Edge::Stop { line_break: true },
                InlineKind::Anchor(anchor) if !anchor.is_bibliography() => continue,
                InlineKind::IndexTerm(term) => {
                    if term.is_visible() {
                        let label = term.term().inlines().map(SourceInline::Parsed);
                        let edge = match direction {
                            Direction::Backward => edge(label.rev(), direction),
                            Direction::Forward => edge(label, direction),
                        };
                        if !matches!(edge, Edge::Exhausted) {
                            return edge;
                        }
                    }
                    continue;
                }
                InlineKind::CharacterReference(_)
                | InlineKind::Formatted(_)
                | InlineKind::StandaloneCurvedApostrophe(_)
                | InlineKind::Anchor(_)
                | InlineKind::Callout(_)
                | InlineKind::Footnote(_)
                | InlineKind::Icon(_)
                | InlineKind::Image(_)
                | InlineKind::KeyboardShortcut(_)
                | InlineKind::Button(_)
                | InlineKind::MenuPath(_)
                | InlineKind::UrlMacro(_)
                | InlineKind::Link(_)
                | InlineKind::Mailto(_)
                | InlineKind::Autolink(_)
                | InlineKind::CrossReference(_)
                | InlineKind::Passthrough(_)
                | InlineKind::Stem(_)
                | _ => return Edge::Stop { line_break: false },
            },
        };
        let character = match direction {
            Direction::Backward => text.chars().next_back(),
            Direction::Forward => text.chars().next(),
        };
        if let Some(character) = character {
            return Edge::Character(character);
        }
    }
    Edge::Exhausted
}

#[cfg(test)]
mod tests {
    use acdc_converters_core::{
        Converter as _,
        substitutions::{Replacements, apply_passthrough_replacements_iter},
    };
    use acdc_parser::{Substitution, extensions::InlineSpec};

    use super::*;
    use crate::test_support::{
        TestError, first_content, first_inlines, generated_paragraph, parse,
    };

    fn texts(inlines: SourceInlines<'_>) -> Vec<Option<&str>> {
        inlines.iter().map(SourceInline::text).collect()
    }

    fn is_callout(inline: SourceInline<'_>) -> bool {
        inline
            .parsed()
            .is_some_and(|node| matches!(node.kind(), InlineKind::Callout(_)))
    }

    #[test]
    fn source_guards_remove_empty_text_only_after_an_edit() -> Result<(), TestError> {
        let guarded = parse("[source,subs=\"+macros\"]\n----\n<!--1-->\npass:[]\n----\n")?;
        let content = first_content(&guarded)?;
        for font_icons in [false, true] {
            with_source_inlines(content, None, font_icons, None, |inlines| {
                if font_icons {
                    // Both guards empty their text, which goes; the empty raw stays.
                    assert_eq!(texts(inlines), [None, Some("\n"), Some("")]);
                    let SourceInlines::Pieces {
                        inlines: [callout, line_end, raw],
                        ..
                    } = inlines
                    else {
                        return Err("expected a callout, a line end, and a raw piece");
                    };
                    assert!(is_callout(*callout));
                    assert!(line_end.parsed().is_none());
                    assert!(matches!(
                        raw.parsed().map(InlineRef::kind),
                        Some(InlineKind::Raw(_))
                    ));
                } else {
                    assert_eq!(
                        texts(inlines),
                        [Some("<!--"), None, Some("-->\n"), Some("")]
                    );
                    assert!(inlines.iter().all(|inline| inline.parsed().is_some()));
                }
                Ok(())
            })?;
        }

        let generated = generated_paragraph([
            InlineSpec::Text(String::new()),
            InlineSpec::Text("text".into()),
            InlineSpec::Text(String::new()),
        ])?;
        let unguarded = parse("[source]\n----\ntext <1>\n----\n")?;
        for (parsed, expected) in [
            (&generated, vec![Some(""), Some("text"), Some("")]),
            (&unguarded, vec![Some("text "), None]),
        ] {
            let content = first_content(parsed)?;
            for font_icons in [false, true] {
                with_source_inlines(content, None, font_icons, None, |inlines| {
                    assert_eq!(texts(inlines), expected);
                    assert!(inlines.iter().all(|inline| inline.parsed().is_some()));
                    assert!(callouts::strip_guards(inlines, None, font_icons).is_none());
                });
            }
        }
        Ok(())
    }

    #[test]
    fn unchanged_source_renders_from_parsed_content() -> Result<(), TestError> {
        let listing = parse("[source]\n----\n  text <1>\n----\n")?;
        let content = first_content(&listing)?;
        for font_icons in [false, true] {
            for width in [None, Some(2)] {
                with_source_inlines(content, None, font_icons, width, |inlines| {
                    assert!(
                        matches!(inlines, SourceInlines::Parsed(original) if original == content)
                    );
                });
            }
        }
        Ok(())
    }

    /// `source` as embedded HTML.
    fn render(source: &str) -> Result<String, TestError> {
        let parsed = parse(source)?;
        let converter = crate::Converter::new(
            acdc_converters_core::Options::default(),
            acdc_parser::Options::builder(),
        )?;
        Ok(converter.convert_to_string(
            parsed.document(),
            &crate::RenderOptions {
                embedded: true,
                ..crate::RenderOptions::default()
            },
        )?)
    }

    #[test]
    fn changed_source_text_renders_like_source_written_that_way() -> Result<(), TestError> {
        let highlighters = ["", ":source-highlighter: giallo\n"];
        for header in highlighters
            .iter()
            .filter(|header| cfg!(feature = "highlighting") || header.is_empty())
        {
            for (changed, written) in [
                (
                    "[source,indent=0,subs=\"+macros,+replacements\"]\n----\n    a -- pass:[--]--b\n      'c' ... pass:[x]\n----\n",
                    "[source,subs=\"+macros,+replacements\"]\n----\na -- pass:[--]--b\n  'c' ... pass:[x]\n----\n",
                ),
                (
                    "[source,indent=1,subs=\"+macros\"]\n----\n  pass:[--]-- it's\n    *x* --'y'\n----\n",
                    "[source,subs=\"+macros\"]\n----\n pass:[--]-- it's\n   *x* --'y'\n----\n",
                ),
                (
                    "[source,indent=2,subs=\"+quotes\"]\n----\n\t*bold*\n  after\n----\n",
                    "[source,subs=\"+quotes\"]\n----\n  *bold*\n   after\n----\n",
                ),
                (
                    ":icons: font\n\n[source]\n----\nvalue # <1>\nnext <!--2-->\n----\n",
                    ":icons: font\n\n[source]\n----\nvalue <1>\nnext <2>\n----\n",
                ),
            ] {
                let changed = render(&format!("{header}{changed}"))?;
                let written = render(&format!("{header}{written}"))?;
                assert!(written.contains("<pre"), "{written}");
                assert_eq!(changed, written, "{header:?}");
            }
        }
        Ok(())
    }

    /// `inline` with its own text as replacement text, when it has text.
    fn replace(inline: SourceInline<'_>) -> SourceInline<'_> {
        inline
            .text()
            .and_then(|text| inline.with_text(text))
            .unwrap_or(inline)
    }

    /// Typography that reads boundaries, applied to `probe`.
    fn typography(probe: &str, boundaries: TextBoundaries) -> (String, String, String, bool, bool) {
        let replacements = Replacements::unicode();
        (
            replacements.apply(probe, boundaries),
            replacements.transform_verbatim(probe, boundaries),
            apply_passthrough_replacements_iter(
                probe,
                [Substitution::Replacements].into_iter(),
                &replacements,
                boundaries,
            )
            .into_owned(),
            boundaries.at_paragraph_start(),
            boundaries.at_paragraph_end(),
        )
    }

    #[test]
    fn replacement_text_reads_the_boundaries_of_the_parsed_text_it_replaces()
    -> Result<(), TestError> {
        let documents = [
            parse(
                "[subs=\"+macros,+replacements\"]\n----\nété -- pass:[--] 日本語 +\nnext\n----\n",
            )?,
            parse("[subs=\"+macros\"]\n----\nx (((a,b)))-- y ((visible))--z\n----\n")?,
            parse("[subs=\"+macros\"]\n----\n((--)) pass:[]--((x--))\n----\n")?,
            parse("[source,subs=\"+macros\"]\n----\npass:[--] <1>\n--pass:[]--\n----\n")?,
            parse("[subs=\"+quotes\"]\n----\nx--*y*--z\n----\n")?,
            parse("a-- +\n--b [[anchor]]-- c\n")?,
            generated_paragraph([
                InlineSpec::Text("--".into()),
                InlineSpec::LineBreak,
                InlineSpec::Text("a ".into()),
                InlineSpec::Text("-- b".into()),
            ])?,
        ];
        let probes = ["--", "-- ", " --", "x--y", "'", "it's", "...", "->", "(C)"];
        for document in &documents {
            let content = SourceInlines::Parsed(first_content(document)?);
            let parsed = first_inlines(document)?
                .into_iter()
                .map(SourceInline::Parsed)
                .collect::<Vec<_>>();
            // Every text piece replaced, then only the first non-empty one.
            let replaced = parsed.iter().copied().map(replace).collect::<Vec<_>>();
            let first = parsed
                .iter()
                .position(|inline| inline.text().is_some_and(|text| !text.is_empty()));
            let first_replaced = parsed
                .iter()
                .enumerate()
                .map(|(index, &inline)| {
                    if Some(index) == first {
                        replace(inline)
                    } else {
                        inline
                    }
                })
                .collect::<Vec<_>>();
            assert!(replaced.iter().any(|inline| inline.parsed().is_none()));
            assert!(
                first_replaced
                    .iter()
                    .any(|inline| inline.parsed().is_none())
            );
            for outer in [TextBoundaries::BOTH, TextBoundaries::NONE] {
                for (index, piece) in parsed.iter().enumerate() {
                    let expected = content.boundaries(outer, index);
                    // A raw label reads its boundaries again as a lone node.
                    let relabeled = piece
                        .parsed()
                        .filter(|node| matches!(node.kind(), InlineKind::Raw(_)))
                        .map(|node| {
                            expected.for_inline_refs(
                                Some(node),
                                std::iter::empty(),
                                std::iter::empty(),
                            )
                        });
                    for sequence in [&parsed, &replaced, &first_replaced] {
                        let actual = SourceInlines::pieces(sequence).boundaries(outer, index);
                        for probe in probes {
                            for expected in std::iter::once(expected).chain(relabeled) {
                                assert_eq!(
                                    typography(probe, actual),
                                    typography(probe, expected),
                                    "{probe:?} at {index} of {parsed:?}"
                                );
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }
}
