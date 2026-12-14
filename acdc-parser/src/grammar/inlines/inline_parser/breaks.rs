use super::{
    Cursor, InlineNode, InlineRules, LineBreak, ParserState, has_inline_line_break_prefix,
    tokens::read_eol, urls::read_check_replacements_before_post_replacements,
};

fn read_replacement_consumes_eol<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    read_check_replacements_before_post_replacements(reader, state)?;
    read_eol(reader)?;
    reader.literal("--")?;
    reader
        .literal(" ")
        .or_else(|| reader.attempt(|reader| read_eol(reader)))
        .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
    Some(())
}

pub(super) fn read_line_break_eol<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader.absent(|reader| read_replacement_consumes_eol(reader, state))?;
    read_eol(reader)?;
    Some(())
}

// End of a hard line break: either a newline, or — only in a top-level
// block-content parse — end of input. The block-level gate keeps a
// nested span ending in ` +` (e.g. `` `code +` ``, a footnote/link)
// literal, since `process_inlines` re-parses that inner content and
// would otherwise see its trailing ` +` as ending the input.
fn read_inline_line_break_end<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader
        .attempt(|reader| read_line_break_eol(reader, state))
        .or_else(|| {
            reader.absent(crate::cursor::Cursor::any)?;
            reader.check(
                if state.inline_ctx.rules.contains(InlineRules::EOI_HARD_BREAK) {
                    Ok(())
                } else {
                    Err("hard line break at EOI requires block level")
                },
            )
        })
}

pub(super) fn read_inline_line_break<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let span_start = reader.pos;
    reader.literal(" +")?;
    let end = reader.pos;
    read_inline_line_break_end(reader, state)?;
    reader.check((|| {
        // `end` captures position before the trailing eol so the line break's
        // location doesn't include the newline.
        if !has_inline_line_break_prefix(state, span_start) {
            return Err("hard line break requires preceding content or an empty attribute");
        }

        tracing::debug!("Found inline line break");
        Ok(InlineNode::LineBreak(LineBreak {
            location: state.create_block_location(span_start, end, state.inline_ctx.offset),
        }))
    })())
}

// Match inline line break without consuming - for use in negative lookaheads.
pub(super) fn read_inline_line_break_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    let span_start = reader.pos;
    reader.literal(" +")?;
    read_inline_line_break_end(reader, state)?;
    reader.check({
        if has_inline_line_break_prefix(state, span_start) {
            Ok(())
        } else {
            Err("hard line break requires preceding content or an empty attribute")
        }
    })
}

pub(super) fn read_automatic_line_break<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let span_start = reader.pos;
    read_line_break_eol(reader, state)?;
    let span_end = reader.pos;
    Some({
        InlineNode::LineBreak(LineBreak {
            location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
        })
    })
}

pub(super) fn read_hard_wrap<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let span_start = reader.pos;
    reader.literal(" + \\")?;
    reader.ahead(|reader| read_eol(reader))?;
    let span_end = reader.pos;
    Some({
        tracing::debug!("Found hard wrap inline");
        // The trailing `&eol()` is a zero-width lookahead, so `span_end` matches
        // the position right after `\` (before the newline).
        InlineNode::LineBreak(LineBreak {
            location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
        })
    })
}

// Match hard wrap without consuming - for use in negative lookaheads.
pub(super) fn read_hard_wrap_match(reader: &mut Cursor<'_>) -> Option<()> {
    reader.literal(" + \\")?;
    reader.ahead(|reader| read_eol(reader))?;
    Some(())
}
