use std::borrow::Cow;

use crate::{
    BlockMetadata, CompatibilityMode, ProcessedContent, Source, TitleSlot,
    document_attribute::is_name_word_char,
    grammar::{ParserState, passthrough_processing::replace_passthrough_placeholders},
    model::{SectionLevel, substitution::SubstitutionPlan},
};

/// Recognize a document or section heading before reading its inline content.
pub(crate) fn atx_marker_width(input: &str) -> Option<usize> {
    let tail = input.trim_start_matches(['=', '#']);
    let width = input.len() - tail.len();
    if !(1..=6).contains(&width) || !tail.starts_with([' ', '\t']) {
        return None;
    }
    let text = tail.trim_start_matches([' ', '\t']);
    (!text.is_empty() && !text.starts_with('\n')).then_some(width)
}

/// Keep the complete data URI together up to the image's attribute list.
/// The converter decides whether it can decode the payload.
pub(super) fn image_data_uri(input: &str, start: usize) -> peg::RuleResult<&str> {
    let Some(tail) = input.get(start..).filter(|tail| Source::is_data_uri(tail)) else {
        return peg::RuleResult::Failed;
    };
    let Some((target, rest)) = tail
        .find(|c: char| c == '[' || c.is_ascii_whitespace())
        .and_then(|end| tail.split_at_checked(end))
    else {
        return peg::RuleResult::Failed;
    };
    if target.len() <= "data:".len() || !rest.starts_with('[') {
        return peg::RuleResult::Failed;
    }
    peg::RuleResult::Matched(start + target.len(), target)
}

/// The ID at the start of a bracket anchor, before its label or closing brackets.
pub(super) fn bracket_anchor_id(text: &str) -> Option<&str> {
    let mut chars = text.char_indices();
    let (_, first) = chars.next()?;
    if !(first.is_alphabetic() || matches!(first, '_' | ':')) {
        return None;
    }
    let end = chars
        .find(|&(_, c)| !(is_name_word_char(c) || matches!(c, '-' | ':' | '.')))
        .map_or(text.len(), |(i, _)| i);
    Some(&text[..end])
}

#[derive(Debug)]
pub(super) struct PositionWithOffset {
    pub(crate) offset: usize,
    pub(crate) position: crate::Position,
}

// Used purely in the grammar to represent the parsed block details
#[derive(Clone, Debug, Default)]
pub(crate) struct BlockParsingMetadata<'input> {
    pub(crate) metadata: BlockMetadata<'input>,
    pub(crate) title: TitleSlot<'input>,
    pub(super) image_alt: Option<crate::Content<'input>>,
    pub(super) parent_section_level: Option<SectionLevel>,
    pub(crate) substitutions: SubstitutionPlan,
    pub(crate) hardbreaks: bool,
    /// Set when the attribute line marks the block as a discrete heading,
    /// either via the `discrete`/`float` block style (`[discrete]`) or as a
    /// bare positional attribute (`[#id,discrete]`).
    pub(super) discrete: bool,
    pub(super) media_attributes: Option<Box<BlockMetadata<'input>>>,
}

impl BlockParsingMetadata<'_> {
    pub(crate) fn new(mode: CompatibilityMode) -> Self {
        Self {
            substitutions: SubstitutionPlan::for_mode(mode),
            ..Self::default()
        }
    }
}

pub(super) const RESERVED_NAMED_ATTRIBUTE_ID: &str = "id";
pub(super) const RESERVED_NAMED_ATTRIBUTE_ROLE: &str = "role";
pub(super) const RESERVED_NAMED_ATTRIBUTE_OPTIONS: &str = "opts";
pub(super) const RESERVED_NAMED_ATTRIBUTE_SUBS: &str = "subs";

pub(super) fn is_valid_bibliography_id(id: &str) -> bool {
    let mut chars = id.chars();
    chars
        .next()
        .is_some_and(|first| first.is_alphabetic() || matches!(first, '_' | ':'))
        && chars.all(|character| {
            character.is_alphanumeric() || matches!(character, '_' | '-' | ':' | '.')
        })
}

/// Strip backslash escapes from URL paths.
///
/// In `AsciiDoc`, backslash escapes prevent typography substitutions.
/// For example, `\...` prevents ellipsis conversion. Since URLs are
/// parsed by the `url` crate which normalizes backslashes to forward slashes,
/// we need to strip these escapes before URL parsing.
///
/// This handles:
/// - `\...` → `...` (ellipsis escape)
/// - `\->` → `->` (right arrow escape)
/// - `\<-` → `<-` (left arrow escape)
/// - `\=>` → `=>` (right double arrow escape)
/// - `\<=` → `<=` (left double arrow escape)
/// - `\--` → `--` (em-dash escape)
pub(super) fn strip_url_backslash_escapes(text: &str) -> Cow<'_, str> {
    if !text.contains('\\') {
        return Cow::Borrowed(text);
    }
    Cow::Owned(
        text.replace("\\...", "...")
            .replace("\\->", "->")
            .replace("\\<-", "<-")
            .replace("\\=>", "=>")
            .replace("\\<=", "<=")
            .replace("\\--", "--"),
    )
}

/// Restore URL passthroughs and remove escapes before URL parsing can normalize them.
pub(super) fn restore_url_path(processed: ProcessedContent<'_>) -> String {
    let text = if processed.passthroughs.is_empty() {
        processed.text
    } else {
        replace_passthrough_placeholders(&processed.text, &processed).into()
    };
    strip_url_backslash_escapes(&text).into_owned()
}

/// Split decoded comma-separated option values and intern each nonempty entry.
pub(super) fn parse_comma_separated_values<'a>(
    state: &ParserState<'a>,
    value: &str,
) -> Vec<&'a str> {
    value
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| state.intern_str(s))
        .collect()
}

/// Check if a title line looks like a description list item.
///
/// Description list items have the form `term::`, `term:::`, `term::::`, or `term;;`
/// optionally followed by content. This check prevents these from being matched
/// as setext section titles.
pub(crate) fn title_looks_like_description_list(title: &str) -> bool {
    // Setext detection calls this for ordinary prose as well as list terms.
    if title.len() < 3 || memchr::memchr2(b':', b';', title.as_bytes()).is_none() {
        return false;
    }
    // Check for :: ;; ::: :::: markers that indicate description list items
    // The marker must appear after some term text, optionally followed by content
    let trimmed = title.trim();
    // Look for description list markers: ::::, :::, ::, ;;
    for marker in &["::::", ":::", "::", ";;"] {
        if let Some(pos) = trimmed.find(marker) &&
            // Marker must not be at the start (there must be a term before it)
            pos > 0 &&
            // After the marker, must be end of string, space, or tab
            let Some(after) = trimmed.get(pos + marker.len()..)
                && (after.is_empty() || after.starts_with(' ') || after.starts_with('\t'))
        {
            return true;
        }
    }
    false
}
