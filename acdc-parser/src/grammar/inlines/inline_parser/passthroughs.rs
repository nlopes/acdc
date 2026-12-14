use super::{
    Cursor, InlineNode, InlinePassthrough, ParserState, PassthroughKind, byte_came_from_attribute,
    parse_substitution, tokens::read_comma,
};

pub(super) fn read_inline_pass<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let span_start = reader.pos;
    read_check_pass_token(reader, state)?;
    reader.literal("pass:")?;
    let substitutions = {
        let mut first = true;
        reader.collect(0, usize::MAX, |reader| {
            if !first {
                read_comma(reader)?;
            }
            first = false;
            reader.capture(|reader| {
                reader.until(1, "[^('[' | ']' | ',')]", |bytes| {
                    memchr::memchr3(b'[', b']', b',', bytes)
                })
            })
        })
    }?;
    reader.literal("[")?;
    let content = reader.capture(|reader| {
        reader.skip(0, usize::MAX, |reader| {
            reader.literal("\\]").or_else(|| {
                reader
                    .character(|c| !matches!(c, ']'), "[^']']")
                    .map(|_| ())
            })
        })
    })?;
    reader.literal("]")?;
    let span_end = reader.pos;
    Some({
        tracing::debug!("Found pass inline");
        let location = state.create_block_location(span_start, span_end, state.inline_ctx.offset);
        InlineNode::Passthrough(Box::new(InlinePassthrough {
            attribute_fragments: Box::default(),
            text: Some(content.into()),
            substitutions: substitutions
                .into_iter()
                .filter_map(|s| parse_substitution(s.trim()))
                .collect(),
            location,
            kind: PassthroughKind::Macro,
        }))
    })
}

// Match inline pass without consuming - for use in negative lookaheads.
pub(super) fn read_inline_pass_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    read_check_pass_token(reader, state)?;
    reader.literal("pass:")?;
    reader.attempt(|reader| {
        reader.until(1, "[^('[' | ']' | ',')]", |bytes| {
            memchr::memchr3(b'[', b']', b',', bytes)
        })?;
        reader.skip(0, usize::MAX, |reader| {
            reader.literal(",")?;
            reader.until(1, "[^('[' | ']' | ',')]", |bytes| {
                memchr::memchr3(b'[', b']', b',', bytes)
            })?;
            Some(())
        })?;
        Some(())
    });
    reader.literal("[")?;
    reader.skip(0, usize::MAX, |reader| {
        reader.literal("\\]").or_else(|| {
            reader
                .character(|c| !matches!(c, ']'), "[^']']")
                .map(|_| ())
        })
    })?;
    reader.literal("]")?;
    Some(())
}

// Whole-value pass wrappers are resolved at definition time. Substitution must
// not activate a wrapper that remains inside the stored attribute value.
fn read_check_pass_token<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    let start = reader.pos;
    reader.check({
        if let Some((names, _)) = state.input[start..]
            .strip_prefix("pass:")
            .and_then(|tail| tail.split_once('['))
            && (start..start + 6 + names.len()).any(|pos| byte_came_from_attribute(state, pos))
        {
            Err("passthrough introduced by attribute")
        } else {
            Ok(())
        }
    })
}
