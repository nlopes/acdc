//! Document assembly from the grammar's header prefix and body.

use crate::{
    Block, Document, DocumentAttributes, Error,
    grammar::{ParserState, helpers::PositionWithOffset},
};

use super::{
    RecognitionError, document_parser, finish, header::ParsedHeader,
    metadata::order_block_prefix_events,
};

pub(super) struct DocumentPrefix<'a> {
    pub(super) start: PositionWithOffset,
    pub(super) header: ParsedHeader<'a>,
    pub(super) attributes: Option<DocumentAttributes<'a>>,
    pub(super) comments: Vec<Block<'a>>,
    pub(super) body_offset: usize,
}

pub(crate) fn document<'a>(
    input: &'a str,
    state: &mut ParserState<'a>,
) -> Result<Result<Document<'a>, Error>, RecognitionError> {
    let prefix = match document_parser::document_prefix(input, state)? {
        Ok(prefix) => prefix,
        Err(error) => return Ok(Err(error)),
    };
    let mut blocks = prefix.comments;
    let end = match document_parser::remaining_blocks(input, state, prefix.body_offset)? {
        Ok((body, end)) => {
            if blocks.is_empty() {
                blocks = body;
            } else {
                blocks.extend(body);
            }
            end
        }
        Err(error) => return Ok(Err(error)),
    };
    Ok(finish::finish(
        state,
        prefix.start,
        end,
        prefix.header,
        prefix.attributes,
        order_block_prefix_events(blocks),
    ))
}
