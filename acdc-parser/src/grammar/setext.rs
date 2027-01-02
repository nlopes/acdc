use super::helpers::atx_marker_width;
use crate::{CompatibilityMode, preprocessor::is_line_comment};

/// A Setext underline is a run of one marker.
pub(crate) fn underline_level(line: &str) -> Option<u8> {
    let mut chars = line.chars();
    let marker = chars.next()?;
    let level = match marker {
        '=' => 0,
        '-' => 1,
        '~' => 2,
        '^' => 3,
        '+' => 4,
        _ => return None,
    };
    chars.all(|ch| ch == marker).then_some(level)
}

/// Indentation contributes to the width. Trailing whitespace does not.
pub(crate) fn title_width(title: &str) -> usize {
    title.trim_end().chars().count()
}

pub(super) fn source_title_width(title: &str, raw_cell_separator: Option<char>) -> usize {
    let width = title_width(title);
    let Some(separator) = raw_cell_separator else {
        return width;
    };
    width
        - title
            .match_indices('\\')
            .filter(|(pos, _)| title[pos + 1..].starts_with(separator))
            .count()
}

/// Asciidoctor allows at most one character of difference.
pub(crate) fn width_ok(title_width: usize, underline_width: usize) -> bool {
    title_width.abs_diff(underline_width) < 2
}

pub(crate) fn is_enabled(mode: CompatibilityMode) -> bool {
    mode == CompatibilityMode::Asciidoctor
}

/// Whether a title line and its `=` underline form a document title.
pub(crate) fn is_document_title(mode: CompatibilityMode, title: &str, underline: &str) -> bool {
    is_enabled(mode) && width_ok(title_width(title), underline.chars().count())
}

pub(crate) fn is_title(title: &str) -> bool {
    !title.starts_with('.')
        && !is_line_comment(title)
        && atx_marker_width(title).is_none()
        && title.chars().any(char::is_alphanumeric)
}
