//! Select the lines a block passes to inline substitutions.

use bumpalo::collections::String as BumpString;

use crate::{
    CompatibilityMode, Error, InlineNode,
    grammar::{
        InlineRules, ParserState,
        helpers::BlockParsingMetadata,
        inline_preprocessor::{ProcessedKind, SourceMap},
        inline_processing::{process_inlines, process_mapped_inlines},
    },
    preprocessor::{is_line_comment, is_tag_directive_line},
};

/// Paragraph or list text and its extent before removing interior comments.
pub(super) struct Prose<'a> {
    pub(super) text: &'a str,
    pub(super) source: &'a str,
    pub(super) start: usize,
    map: Option<SourceMap>,
}

impl<'a> Prose<'a> {
    pub(super) fn unfiltered(source: &'a str, start: usize) -> Self {
        Self {
            text: source,
            source,
            start,
            map: None,
        }
    }

    pub(super) fn new(state: &mut ParserState<'a>, raw: &'a str, start: usize) -> Self {
        Self::filter(state, raw, start, true)
    }

    /// A verse block or table cell owns its trailing comments. They cannot
    /// become separate blocks after the closing delimiter.
    pub(super) fn enclosed(state: &mut ParserState<'a>, raw: &'a str, start: usize) -> Self {
        Self::filter(state, raw, start, false)
    }

    fn filter(state: &mut ParserState<'a>, raw: &'a str, start: usize, paragraph: bool) -> Self {
        if !raw.contains("\n//") {
            return Self::unfiltered(raw, start);
        }

        // Trailing comments do not extend the block's source location.
        let draft = state.options.compatibility_mode == CompatibilityMode::Draft;
        let comment = |line: &str| is_line_comment(line) && !(draft && is_tag_directive_line(line));
        let mut source = raw;
        while let Some((before, last)) = source.rsplit_once('\n')
            && comment(last)
        {
            source = before;
        }
        // A bare description term can have blank lines before the comments.
        if paragraph && source.starts_with('\n') && source.trim().is_empty() {
            source = "";
        }
        if paragraph && source.len() < raw.len() && state.quote_origin.is_none() {
            state.trailing_comments = start + source.len()..start + raw.len();
        }

        // The first line can start in the middle of a physical line, as in
        // `* // text`. Only continuation lines can be comments here.
        let mut map = SourceMap::default();
        let mut text = BumpString::new_in(state.arena);
        let mut copied = 0;
        let mut pos = 0;
        for line in source.split_inclusive('\n') {
            let next = pos + line.len();
            if pos > 0 && comment(line) {
                text.push_str(&source[copied..pos]);
                copied = next;
                map.add_replacement(pos, next, 0, ProcessedKind::DroppedLine);
            }
            pos = next;
        }
        if copied == 0 {
            return Self::unfiltered(source, start);
        }
        text.push_str(&source[copied..]);
        Self {
            text: text.into_bump_str(),
            source,
            start,
            map: Some(map.with_origin(SourceMap::default(), start)),
        }
    }

    pub(super) fn end(&self) -> usize {
        self.start + self.source.len()
    }

    /// Map indentation removal through any skipped lines.
    pub(super) fn map_indentation(self, map: SourceMap) -> SourceMap {
        if let Some(lines) = self.map {
            map.with_origin(lines, 0)
        } else {
            map.with_origin(SourceMap::default(), self.start)
        }
    }

    pub(super) fn inlines(
        &self,
        state: &mut ParserState<'a>,
        metadata: &BlockParsingMetadata<'a>,
    ) -> Result<Vec<InlineNode<'a>>, Error> {
        if let Some(map) = &self.map {
            process_mapped_inlines(
                state,
                self.text,
                map,
                metadata,
                &state.document_attributes,
                InlineRules::default(),
            )
        } else {
            process_inlines(state, metadata, self.start, self.end(), 0, self.text)
        }
    }
}
