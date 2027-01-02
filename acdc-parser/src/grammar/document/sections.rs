//! Section levels, nesting checks and heading anchors.

use std::ops::Range;

use crate::{
    Anchor, BlockMetadata, CompatibilityMode, Error, Location, TitleSlot, Warning, WarningKind,
    document_attribute::ruby_to_isize,
    grammar::{
        ParserState,
        helpers::{BlockParsingMetadata, bracket_anchor_id},
        inline_processing::heading_inlines,
        reference_text,
    },
    model::{SectionKind, SectionLevel, calculate_leveloffset_at},
};

use super::{construction::ConstructionMode, metadata::retain_heading_title};

/// Apply the effective `leveloffset` at this source position.
/// Keep the result within the supported levels, 0 through 5.
pub(super) fn apply_leveloffset(
    state: &ParserState<'_>,
    base_level: SectionLevel,
    heading_start: usize,
    preview: Option<isize>,
) -> SectionLevel {
    let total_offset = calculate_leveloffset_at(
        &state.leveloffset_ranges,
        state.document_offset(heading_start),
    );

    let total_offset = if state.options.compatibility_mode == CompatibilityMode::Draft {
        let document = preview.unwrap_or_else(|| {
            state
                .document_attributes
                .text("leveloffset")
                .map_or(0, ruby_to_isize)
        });
        document.saturating_add(total_offset)
    } else {
        total_offset
    };

    if total_offset != 0 {
        let adjusted = isize::from(base_level).saturating_add(total_offset);

        let clamped = adjusted.clamp(0, 5);

        SectionLevel::try_from(clamped)
            .inspect_err(|_| {
                tracing::error!(clamped, "not a valid section after applying leveloffset");
            })
            .unwrap_or(0)
    } else {
        base_level
    }
}

pub(super) fn warn_for_skipped_level(
    state: &mut ParserState<'_>,
    mode: ConstructionMode,
    expected: SectionLevel,
    got: SectionLevel,
    heading: Location,
) {
    // Ordered construction completes a section after its children. Key
    // the deferred warning by the heading offset before source remapping.
    let start = heading.absolute_start;
    let warning = Warning::new(
        WarningKind::SectionLevelOutOfSequence { expected, got },
        Some(state.create_error_source_location(heading)),
    );
    if mode == ConstructionMode::Ordered {
        state.defer_section_warning(start, warning);
    } else {
        state.add_warning(warning);
    }
}

/// Expected `parent_section_level` (one-based, i.e. own level + 1) for a
/// section's nested content.
///
/// A nestable level-0 special section in a book is rendered at level 1, so its
/// first subsection must be level 2 (`===`). A level-1 (`==`) heading closes the
/// special section instead of nesting under it. Every other section expects
/// children one level deeper than itself.
pub(super) fn expected_child_level(
    level: SectionLevel,
    kind: SectionKind,
    is_book: bool,
) -> SectionLevel {
    if level == 0
        && is_book
        && matches!(
            kind,
            SectionKind::Preface | SectionKind::Abstract | SectionKind::Appendix
        )
    {
        2
    } else {
        level + 1
    }
}

pub(super) fn warn_for_nested_special_section(
    state: &ParserState<'_>,
    direct_parent_section_kind: Option<SectionKind>,
    heading_location: Location,
) {
    let kind = match direct_parent_section_kind {
        Some(SectionKind::Bibliography) => WarningKind::NestedSectionInBibliography,
        Some(SectionKind::Index) => WarningKind::NestedSectionInIndex,
        _ => return,
    };
    let location = state.create_error_source_location(heading_location);
    state.add_warning(Warning::new(kind, Some(location)));
}

/// An anchor that ends a heading line, as in `== Title [[id]]`.
#[derive(Debug, PartialEq)]
struct TrailingAnchor<'a> {
    /// The title before the anchor and the space in front of it.
    title_len: usize,
    /// The `[[...]]` span, relative to the title start.
    span: Range<usize>,
    id: &'a str,
    /// The reference text and its start, relative to the title start.
    reftext: Option<(usize, &'a str)>,
}

/// Find the anchor that ends a heading line, as Asciidoctor's
/// `InlineSectionAnchorRx` does: a space, `[[`, an ID that starts with a
/// letter, `_` or `:`, optional `,` and reference text, then `]]` at the end of
/// the line. Trailing whitespace is ignored. An escaped anchor, `\[[id]]`,
/// doesn't count.
fn trailing_anchor(title: &str) -> Option<TrailingAnchor<'_>> {
    let line = title.trim_end_matches(|character: char| character.is_ascii_whitespace());
    if !line.ends_with("]]") {
        return None;
    }
    // The leftmost match wins, as with the regular expression.
    for (space, _) in line.match_indices(' ') {
        let open = space + 1;
        let (escaped, open) = match line[open..].strip_prefix('\\') {
            Some(_) => (true, open + 1),
            None => (false, open),
        };
        let Some(rest) = line[open..].strip_prefix("[[") else {
            continue;
        };
        let Some(id) = bracket_anchor_id(rest) else {
            continue;
        };
        let id_end = open + 2 + id.len();
        let after_id = &line[id_end..];
        let reftext = if after_id == "]]" {
            None
        } else if let Some(label) = after_id
            .strip_prefix(',')
            .and_then(|label| label.strip_suffix("]]"))
            .filter(|label| !label.is_empty())
        {
            // Leading spaces are dropped, but the label keeps one character.
            let trimmed = label.trim_start_matches(' ');
            let text = if trimmed.is_empty() {
                &label[label.len() - 1..]
            } else {
                trimmed
            };
            Some((line.len() - 2 - text.len(), text))
        } else {
            continue;
        };
        if escaped {
            return None;
        }
        return Some(TrailingAnchor {
            title_len: space,
            span: open..line.len(),
            id,
            reftext,
        });
    }
    None
}

/// The document title uses the same trailing syntax as a section, but the
/// document takes its reference text from the header, never from this label.
pub(super) fn split_document_anchor<'a>(
    state: &ParserState<'a>,
    title: &'a str,
    start: usize,
) -> (&'a str, Option<Anchor<'a>>) {
    let Some(found) = trailing_anchor(title) else {
        return (title, None);
    };
    let anchor = Anchor {
        id: found.id.into(),
        location: state.create_block_location(found.span.start, found.span.end, start),
        ..Anchor::default()
    };
    (&title[..found.title_len], Some(anchor))
}

// ATX diagnostics cover the marker. Setext diagnostics cover the title
// above the underline. Both forms use the full title for the heading span.
pub(super) struct HeadingLine<'a> {
    pub(super) title: Result<HeadingTitle<'a>, Error>,
    pub(super) level: SectionLevel,
    pub(super) marker: Range<usize>,
    pub(super) title_end: usize,
}

/// A heading's parsed title and the anchor that ended its line.
pub(super) struct HeadingTitle<'a> {
    pub(super) title: TitleSlot<'a>,
    /// The title text that natural cross-references match.
    pub(super) natural: &'a str,
    /// The anchor that gives the heading its ID; see [`split_heading_anchor`].
    pub(super) anchor: Option<Anchor<'a>>,
}

/// Parse a heading title that starts at `start`, relative to `offset`.
pub(super) fn parse_heading_title<'a>(
    state: &mut ParserState<'a>,
    block_metadata: &BlockParsingMetadata<'a>,
    raw: &'a str,
    start: usize,
    offset: usize,
) -> Result<HeadingTitle<'a>, Error> {
    let (text, anchor) =
        split_heading_anchor(state, &block_metadata.metadata, raw, start + offset)?;
    let end = start + text.len();
    let retained = retain_heading_title(
        state,
        text,
        || state.create_block_location(start, end, offset),
        block_metadata.substitutions,
    );
    let (content, natural) = heading_inlines(state, block_metadata, start, end, offset, text)?;
    Ok(HeadingTitle {
        title: TitleSlot::new(content).with_source(retained),
        natural,
        anchor,
    })
}

/// Split the anchor that ends a heading line from the title, as Asciidoctor
/// does. The anchor gives the heading its ID, and its reference text, unless
/// the heading's metadata already sets an ID.
///
/// `start` is the absolute position of the title. Returns the title to parse
/// and the anchor.
fn split_heading_anchor<'a>(
    state: &ParserState<'a>,
    metadata: &BlockMetadata<'a>,
    title: &'a str,
    start: usize,
) -> Result<(&'a str, Option<Anchor<'a>>), Error> {
    let Some(found) = (metadata.heading_anchor().is_none())
        .then(|| trailing_anchor(title))
        .flatten()
    else {
        return Ok((title, None));
    };
    // Unlike a block anchor, the label doesn't expand attribute references.
    let reftext_source = found
        .reftext
        .map(|(at, text)| reference_text::capture_inline(state, text, start + at, false));
    let xreflabel = reftext_source
        .map(|id| reference_text::resolve(state, id))
        .transpose()?;
    let anchor = Anchor {
        id: found.id.into(),
        xreflabel,
        location: state.create_location(start + found.span.start, start + found.span.end),
        reftext_source,
        ..Anchor::default()
    };
    Ok((&title[..found.title_len], Some(anchor)))
}

/// Give a heading the anchor that ended its title. Its reference text
/// replaces a `reftext` attribute, as in Asciidoctor.
pub(super) fn attach_heading_anchor<'a>(
    metadata: &mut BlockMetadata<'a>,
    anchor: Option<Anchor<'a>>,
) {
    let Some(mut anchor) = anchor else {
        return;
    };
    if anchor.reftext_source.is_some()
        && (metadata.reftext_source.is_some() || metadata.reftext.is_some())
    {
        metadata.reftext_source = anchor.reftext_source.take();
        metadata.reftext = anchor.xreflabel.take();
    }
    metadata.anchors.push(anchor);
}

#[cfg(test)]
mod tests {
    use super::{TrailingAnchor, trailing_anchor};

    fn anchor<'a>(
        title_len: usize,
        span: std::ops::Range<usize>,
        id: &'a str,
        reftext: Option<(usize, &'a str)>,
    ) -> TrailingAnchor<'a> {
        TrailingAnchor {
            title_len,
            span,
            id,
            reftext,
        }
    }

    #[test]
    fn trailing_anchors_follow_asciidoctor() {
        assert_eq!(
            trailing_anchor("Target [[myid]]"),
            Some(anchor(6, 7..15, "myid", None))
        );
        assert_eq!(
            trailing_anchor("Ref [[id,Custom Text]]"),
            Some(anchor(3, 4..22, "id", Some((9, "Custom Text"))))
        );
        assert_eq!(
            trailing_anchor("Ref [[id,   Spaced ]]"),
            Some(anchor(3, 4..21, "id", Some((12, "Spaced "))))
        );
        assert_eq!(
            trailing_anchor("Ref [[id,  ]]"),
            Some(anchor(3, 4..13, "id", Some((10, " "))))
        );
        assert_eq!(
            trailing_anchor("Trail [[t]] \t "),
            Some(anchor(5, 6..11, "t", None))
        );
        assert_eq!(
            trailing_anchor("Multi [[first]] [[multi]]"),
            Some(anchor(15, 16..25, "multi", None))
        );
        assert_eq!(
            trailing_anchor("A [[x, foo]] [[y]]"),
            Some(anchor(1, 2..18, "x", Some((7, "foo]] [[y"))))
        );
        assert_eq!(
            trailing_anchor("Names [[_:a-b.c\u{e9}1]]"),
            Some(anchor(5, 6..20, "_:a-b.c\u{e9}1", None))
        );
        assert_eq!(
            trailing_anchor("\u{e9}t\u{e9} [[\u{e9}t\u{e9}]]"),
            Some(anchor(5, 6..15, "\u{e9}t\u{e9}", None))
        );
    }

    #[test]
    fn other_trailing_brackets_are_not_heading_anchors() {
        for title in [
            "No space[[id]]",
            "Escaped \\[[id]]",
            "Middle [[id]] text",
            "Tabbed\t[[id]]",
            "Bad [[1abc]]",
            "Bad [[my id]]",
            "Empty [[id,]]",
            "Attribute [[{id}]]",
            "Symmetric [[id]] ==",
            "[[lead]] Leading",
            " [[]]",
        ] {
            assert_eq!(trailing_anchor(title), None, "{title}");
        }
    }
}
