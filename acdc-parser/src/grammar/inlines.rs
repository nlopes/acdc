//! Inline grammar and its supporting modules.

use crate::{InlineNode, Plain, Warning, WarningKind};

use super::ParserState;

mod attributes;
mod bare_urls;
pub(super) mod extensions;
mod index_terms;
mod links;
mod peg;
mod recognition;
#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests;
mod text;
pub(super) mod typography;
mod ui;

pub(crate) use peg::inline_parser;
pub(super) use recognition::EMAIL_LOCAL_PART_MAX;

type InlineParse<'a> = Result<Vec<InlineNode<'a>>, ::peg::error::ParseError<::peg::str::LineCol>>;

pub(super) fn parse_nested_inlines<'a>(
    text: &'a str,
    state: &mut ParserState<'a>,
    parse: impl FnOnce(&'a str, &mut ParserState<'a>) -> InlineParse<'a>,
) -> InlineParse<'a> {
    let limit = state.options.nesting_limits.inline;
    if state.inline_depth >= limit {
        let location = state.create_block_location(0, text.len(), 0);
        state.add_warning(Warning::new(
            WarningKind::ContentRecovery {
                message: format!(
                    "inline nesting exceeds the limit of {limit}. Preserving content as text"
                )
                .into(),
            },
            Some(state.create_error_source_location(location.clone())),
        ));
        return Ok(vec![InlineNode::Plain(Plain {
            content: text.into(),
            location,
            escaped: false,
        })]);
    }
    state.inline_depth += 1;
    let result = parse(text, state);
    state.inline_depth -= 1;
    result
}
