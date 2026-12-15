//! Scan unambiguous inline runs without constructing a nested parser. A
//! candidate either covers the entire input or leaves it to the full grammar.
//! Only the caller commits a successful run. No parser state is modified.

use crate::{
    FormatKind, FormattingForm, InlineNode, Plain,
    grammar::{
        ParserState,
        helpers::BlockParsingMetadata,
        state::{InlineRules, ParserScope},
    },
    model::substitution::SubstitutionPlan,
    storage::Token,
};

/// A plain fragment or a single pair with a plain body.
#[derive(Clone, Copy)]
struct Fragment {
    start: usize,
    end: usize,
    format: Option<(FormatKind, FormattingForm)>,
}

fn scan<T>(
    text: &str,
    allow_newlines: bool,
    omit_plain_run: bool,
    mut emit: impl FnMut(Fragment) -> Option<T>,
) -> Option<Vec<T>> {
    let bytes = text.as_bytes();
    if memchr::memchr3(b':', b'[', b'{', bytes).is_some() {
        return None;
    }
    let mut result = Vec::new();
    let mut plain = 0;
    let mut i = 0;
    while let Some(&byte) = bytes.get(i) {
        let kind = match byte {
            b'*' => FormatKind::Bold,
            b'_' => FormatKind::Italic,
            b'`' => FormatKind::Monospace,
            b'#' => FormatKind::Highlight,
            b'a'..=b'z'
            | b'A'..=b'Z'
            | b'0'..=b'9'
            | b' '
            | b','
            | b';'
            | b'!'
            | b'?'
            | b')'
            | b'/'
            | 0x80..=0xee
            | 0xf0..=0xff => {
                i += 1;
                continue;
            }
            b'(' if !["((", "(C)", "(R)", "(TM)"]
                .iter()
                .any(|token| text[i..].starts_with(token)) =>
            {
                i += 1;
                continue;
            }
            b'\n' if allow_newlines && bytes.get(i + 1) != Some(&b'\n') => {
                i += 1;
                continue;
            }
            b'.' if !bytes.get(i..)?.starts_with(b"...") => {
                i += 1;
                continue;
            }
            b'-' if bytes.get(i + 1) != Some(&b'-') => {
                i += 1;
                continue;
            }
            _ => return None,
        };
        let start = i;
        let (end, form) = pair(bytes, i, byte)?;
        if start > plain {
            result.push(emit(Fragment {
                start: plain,
                end: start,
                format: None,
            })?);
        }
        i = end;
        result.push(emit(Fragment {
            start,
            end: i,
            format: Some((kind, form)),
        })?);
        plain = i;
    }
    if plain < text.len() && !(omit_plain_run && plain == 0) {
        result.push(emit(Fragment {
            start: plain,
            end: text.len(),
            format: None,
        })?);
    }
    Some(result)
}

fn pair(bytes: &[u8], mut i: usize, byte: u8) -> Option<(usize, FormattingForm)> {
    // Use stricter boundaries than the grammar.
    if i != 0 && bytes.get(i - 1) != Some(&b' ') {
        return None;
    }
    i += 1;
    let form = if *bytes.get(i)? == byte {
        i += 1;
        FormattingForm::Unconstrained
    } else {
        FormattingForm::Constrained
    };
    if !bytes.get(i)?.is_ascii_alphanumeric() {
        return None;
    }
    while let Some(&inner) = bytes.get(i) {
        if inner == byte {
            break;
        }
        if !inner.is_ascii_alphanumeric() && inner != b' ' && (inner.is_ascii() || inner == 0xef) {
            return None;
        }
        i += 1;
    }
    if bytes.get(i - 1) == Some(&b' ') {
        return None;
    }
    if form == FormattingForm::Unconstrained {
        i += 1;
        if *bytes.get(i)? != byte {
            return None;
        }
    }
    if i == bytes.len()
        || !matches!(
            bytes.get(i + 1),
            None | Some(b' ' | b',' | b'.' | b'!' | b'?' | b';')
        )
    {
        return None;
    }
    Some((i + 1, form))
}

pub(super) fn allowed(state: &ParserState<'_>, metadata: &BlockParsingMetadata<'_>) -> bool {
    // A bracket label (including a footnote) can also use its own
    // boundaries when the outer parse supplied no substitutions or quotes.
    let isolated = state.inline_ctx.rules.contains(InlineRules::BRACKET_LABEL)
        && state.outer_constrained_delimiter.is_none()
        && state.quote_origin.is_none()
        && state.empty_attribute_offsets.is_empty()
        && state.attribute_value_ranges.is_empty()
        && state.late_attribute_sources.is_empty()
        && state.resolved_reference_ranges.is_empty()
        && !state.quotes_only;
    (state.scope == ParserScope::Document || isolated)
        && state.options.extensions.is_none()
        && state.inline_depth.saturating_add(2) < state.options.nesting_limits.inline
        && metadata.substitutions == SubstitutionPlan::default()
}

pub(super) fn tokens(text: &str, allow_newlines: bool) -> Option<Vec<Token>> {
    // A token's inclusive end must be a character boundary.
    if !text.is_ascii() {
        return None;
    }
    scan(text, allow_newlines, true, |fragment| {
        let width = fragment.end - fragment.start;
        match fragment.format {
            Some((kind, form)) => {
                let double = form == FormattingForm::Unconstrained;
                Token::formatted(kind, double, width - if double { 4 } else { 2 })
            }
            None => Token::plain(width),
        }
    })
}

pub(super) fn nodes<'a>(
    state: &ParserState<'a>,
    text: &'a str,
    base: usize,
    allow_newlines: bool,
) -> Option<Vec<InlineNode<'a>>> {
    let plain = |start, end| {
        InlineNode::Plain(Plain {
            content: text[start..end].into(),
            escaped: false,
            location: state.create_block_location(start, end, base),
        })
    };
    scan(
        text,
        allow_newlines,
        false,
        |Fragment { start, end, format }| {
            Some(if let Some((kind, form)) = format {
                let width = if form == FormattingForm::Unconstrained {
                    2
                } else {
                    1
                };
                InlineNode::Formatted(crate::Formatted::new(
                    kind,
                    form,
                    vec![plain(start + width, end - width)],
                    state.create_block_location(start, end, base),
                ))
            } else {
                plain(start, end)
            })
        },
    )
}

/// The grammar would consume this entire run as one plain node. The
/// replacement pass still needs to see e.g. apostrophes, (C), and arrows.
/// No backtick means an apostrophe cannot open a curved quotation.
pub(super) fn replacement_text(text: &str) -> bool {
    text.bytes().all(|b| {
        b.is_ascii_alphanumeric()
            || matches!(b,
        b' ' | b',' | b';' | b'.' | b'!' | b'?' | b'(' | b')' | b'\'' | b'/' |
        b'-' | b'=' | b'>' | b'<' | b'&' | 0x80..=0xee | 0xf0..=0xff)
    }) && !text.contains("((")
        && !text.contains("<<")
}
