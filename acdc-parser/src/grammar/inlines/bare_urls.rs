//! Where a bare autolink's path ends.

#[cfg(test)]
mod tests;

use crate::model::substitution::entry_reference_prefix;

pub(super) fn target_reference_len(rest: &str) -> Option<usize> {
    entry_reference_prefix(rest).map(|(_, length)| length)
}

/// Surrounds the number of a passthrough extracted before inline parsing.
const PLACEHOLDER_FENCE: &str = "\u{FFFD}\u{FFFD}\u{FFFD}";

/// One step of a bare URL path.
#[derive(Clone, Copy)]
enum PathUnit {
    /// A character, or a passthrough placeholder, that can end the URL.
    Safe(usize),
    Open,
    Close,
    /// Punctuation that stays in the URL only when more of the path follows.
    Trailing,
}

/// Return where a bare URL path ends, scanning from `start`, the byte after
/// the path's first character.
///
/// A `)` belongs to the URL only when it closes an earlier `(` of the path, so
/// `Foo_(bar_(baz))` keeps its groups and `(see https://example.org)` leaves
/// the sentence's `)` outside. A depth count replaces nested group parsing:
/// an unclosed `(` must not make the parser backtrack, and document-controlled
/// nesting must not consume call stack space.
pub(super) fn bare_url_path_end(input: &str, start: usize, late_attributes: bool) -> usize {
    let mut position = start;
    let mut depth = 0usize;
    while let Some(rest) = input.get(position..)
        && let Some(unit) = path_unit(rest, late_attributes)
    {
        let length = match unit {
            PathUnit::Safe(length) => length,
            PathUnit::Open => {
                depth += 1;
                1
            }
            PathUnit::Close if depth > 0 => {
                depth -= 1;
                1
            }
            PathUnit::Close => break,
            PathUnit::Trailing => match rest
                .get(1..)
                .and_then(|next| path_unit(next, late_attributes))
            {
                Some(PathUnit::Safe(_) | PathUnit::Open | PathUnit::Trailing) => 1,
                Some(PathUnit::Close) if depth > 0 => 1,
                Some(PathUnit::Close) | None => break,
            },
        };
        position += length;
    }
    position
}

fn path_unit(rest: &str, late_attributes: bool) -> Option<PathUnit> {
    match rest.as_bytes().first()? {
        b'A'..=b'Z'
        | b'a'..=b'z'
        | b'0'..=b'9'
        | b'-'
        | b'_'
        | b'~'
        | b'/'
        | b'#'
        | b'@'
        | b'$'
        | b'&'
        | b'+'
        | b'='
        | b'%'
        | b'\\' => Some(PathUnit::Safe(1)),
        b'(' => Some(PathUnit::Open),
        b')' => Some(PathUnit::Close),
        b'.' | b',' | b';' | b'!' | b'?' | b':' | b'\'' | b'*' => Some(PathUnit::Trailing),
        b'{' if late_attributes => target_reference_len(rest).map(PathUnit::Safe),
        _ => placeholder_length(rest).map(PathUnit::Safe),
    }
}

fn placeholder_length(rest: &str) -> Option<usize> {
    let number = rest.strip_prefix(PLACEHOLDER_FENCE)?;
    let digits = number.bytes().take_while(u8::is_ascii_digit).count();
    (digits > 0 && number.get(digits..)?.starts_with(PLACEHOLDER_FENCE))
        .then_some(2 * PLACEHOLDER_FENCE.len() + digits)
}
