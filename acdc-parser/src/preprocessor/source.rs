//! Reader facade used by the ordered source-processing driver.

use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    collections::{HashSet, VecDeque},
    path::Path,
    rc::Rc,
};

use bumpalo::Bump;

use crate::{
    Error, Options,
    model::{LeveloffsetRange, SourceRange},
    warning::WarningCollection,
};

use super::{
    Preprocessor, PreprocessorResult, SourceOrigin,
    cursor::{Advance, Emission, InputCursor},
    has_attribute_driven_styles, normalized_lines, skim_front_matter,
};

pub(crate) struct SourceChunk<'a> {
    pub(crate) start: usize,
    pub(crate) text: &'a str,
    pub(crate) source_ranges: Vec<SourceRange>,
    pub(crate) leveloffset_ranges: Vec<LeveloffsetRange>,
    pub(crate) leveloffset_scopes: Vec<super::LeveloffsetScope>,
}

pub(crate) struct SourceReader<'a> {
    cursor: Option<InputCursor<'a>>,
    prepared: Option<&'a str>,
    result: Option<PreprocessorResult<'a>>,
    pending: VecDeque<Emission<'a>>,
    /// The include byte budget, shared with block macros that read local targets.
    pub(crate) remaining_include_bytes: Rc<Cell<usize>>,
    pub(crate) options: Rc<Options>,
    /// A suspended ordinary read must see nested table openers as blocks commit.
    pub(crate) stream_compounds: bool,
}

impl<'a> SourceReader<'a> {
    #[cfg(test)]
    pub(crate) fn new(
        input: &'a str,
        file: Option<&Path>,
        options: &Options,
        warnings: Rc<RefCell<WarningCollection>>,
        arena: &'a Bump,
    ) -> Result<Self, Error> {
        let normalized = Preprocessor::normalize(input, options.compatibility_mode);
        let normalized = match normalized {
            std::borrow::Cow::Borrowed(text) => text,
            std::borrow::Cow::Owned(text) => arena.alloc_str(&text),
        };
        Self::from_normalized(normalized, file, options.clone(), warnings, arena, |text| {
            arena.alloc_str(&text)
        })
    }

    /// The caller owns normalization so its retained source can be borrowed
    /// directly. Normalization removes one trailing newline and must run once.
    pub(crate) fn from_normalized(
        normalized: &'a str,
        file: Option<&Path>,
        options: Options,
        warnings: Rc<RefCell<WarningCollection>>,
        arena: &'a Bump,
        retain: impl FnOnce(Cow<'a, str>) -> &'a str,
    ) -> Result<Self, Error> {
        let stream_compounds = options.extensions.is_some();
        let mut options = Rc::new(options);
        let origin = match file {
            Some(file) => SourceOrigin::entry_file(file, options.base_dir.as_deref())?,
            None => SourceOrigin::memory(options.base_dir.as_deref()),
        };
        let preprocessor = Preprocessor::new(&options, warnings);
        let remaining_include_bytes =
            Rc::clone(&preprocessor.include_context.remaining_include_bytes);
        if options.compatibility_mode == crate::CompatibilityMode::Draft {
            let mut result = super::draft::process(
                &preprocessor,
                Cow::Borrowed(normalized),
                Some(origin),
                &options,
            )?;
            let prepared = retain(result.text);
            result.text = Cow::Borrowed(prepared);
            return Ok(Self {
                remaining_include_bytes,
                cursor: None,
                prepared: Some(prepared),
                result: Some(result),
                pending: VecDeque::new(),
                options,
                stream_compounds,
            });
        }
        let front_matter = options
            .document_attributes
            .contains_key("skip-front-matter")
            .then(|| skim_front_matter(normalized_lines(normalized)))
            .flatten();
        // A committed callback can change an attribute used by a later style.
        // That can expose directives previously hidden in a comment block, so
        // those sources must keep the scanner resumable even if today's values
        // would allow the complete input to pass through unchanged.
        if front_matter.is_none()
            && !has_attribute_driven_styles(normalized)
            && let Some(scanner) = preprocessor.try_pass_through(
                normalized,
                crate::grammar::setext::is_enabled(options.compatibility_mode),
                &options,
            )
        {
            let initial_leveloffset_ranges =
                Preprocessor::initial_leveloffset_ranges(normalized.len(), &options);
            return Ok(Self {
                remaining_include_bytes,
                cursor: None,
                prepared: Some(normalized),
                result: Some(PreprocessorResult {
                    text: Cow::Borrowed(normalized),
                    leveloffset_ranges: initial_leveloffset_ranges,
                    leveloffset_scopes: Vec::new(),
                    source_ranges: Vec::new(),
                    included_files: HashSet::default(),
                    conditionals: Vec::new(),
                    front_matter: None,
                    comment_context: scanner.block_context(),
                }),
                pending: VecDeque::new(),
                options,
                stream_compounds,
            });
        }
        let cursor = InputCursor::new(
            preprocessor,
            normalized,
            Some(origin),
            Rc::make_mut(&mut options),
            Vec::new(),
            front_matter,
            arena,
        );
        Ok(Self {
            remaining_include_bytes,
            cursor: Some(cursor),
            prepared: None,
            result: None,
            pending: VecDeque::new(),
            options,
            stream_compounds,
        })
    }

    /// Pause an ordinary read only when the body might contain an entry
    /// or table. In either case the grammar decides how to read it.
    pub(crate) fn prepare(&mut self) -> Result<Option<PreprocessorResult<'a>>, Error> {
        if let Some(cursor) = &mut self.cursor {
            if !cursor.drain(Rc::make_mut(&mut self.options), true)? {
                self.stream_compounds = true;
                return Ok(None);
            }
            if let Some(cursor) = self.cursor.take() {
                return cursor.read_all(Rc::make_mut(&mut self.options)).map(Some);
            }
        }
        Ok(self.take_prepared())
    }

    pub(crate) fn begin_table(&mut self, delimiter: &str) {
        if let Some(cursor) = &mut self.cursor {
            cursor.begin_table(delimiter);
        }
    }

    // A structural probe may inspect pending lines but must not execute a
    // directive before the preceding block's extensions have run.
    pub(crate) fn remaining_lines(&self) -> impl Iterator<Item = &'a str> {
        self.pending
            .iter()
            .flat_map(|emission| emission.text.lines())
            .chain(
                self.cursor
                    .iter()
                    .flat_map(|cursor| cursor.remaining_lines(&self.options)),
            )
    }

    pub(crate) fn table_header_lookahead(&self) -> Vec<&'a str> {
        self.cursor
            .as_ref()
            .map_or_else(Vec::new, InputCursor::table_header_lookahead)
    }

    pub(crate) fn options_mut(&mut self) -> &mut Options {
        Rc::make_mut(&mut self.options)
    }

    /// The complete input has already been preprocessed.
    /// No reader advancement is needed while its committed blocks execute.
    pub(crate) fn prepared_input(&self) -> Option<&'a str> {
        self.prepared
    }

    pub(crate) fn take_prepared(&mut self) -> Option<PreprocessorResult<'a>> {
        self.prepared.take()?;
        self.result.take()
    }

    pub(crate) fn next(&mut self) -> Result<Option<SourceChunk<'a>>, Error> {
        if let Some(text) = self.prepared.take() {
            return Ok((!text.is_empty()).then_some(SourceChunk {
                start: 0,
                text,
                source_ranges: self
                    .result
                    .as_ref()
                    .map(|result| result.source_ranges.clone())
                    .unwrap_or_default(),
                leveloffset_ranges: self
                    .result
                    .as_ref()
                    .map(|result| result.leveloffset_ranges.clone())
                    .unwrap_or_default(),
                leveloffset_scopes: Vec::new(),
            }));
        }
        loop {
            if let Some(emission) = self.pending.pop_front() {
                return Ok(Some(SourceChunk {
                    start: emission.start,
                    text: emission.text,
                    source_ranges: emission.source_ranges,
                    leveloffset_ranges: emission.leveloffset_ranges,
                    leveloffset_scopes: emission.leveloffset_scopes,
                }));
            }
            let Some(cursor) = &mut self.cursor else {
                return Ok(None);
            };
            match cursor.advance_emitted(Rc::make_mut(&mut self.options))? {
                Advance::Progress(emissions) => {
                    self.pending.extend(emissions);
                    self.finish_if_exhausted()?;
                }
                Advance::End => return Ok(None),
            }
        }
    }

    fn finish_if_exhausted(&mut self) -> Result<(), Error> {
        if !self
            .cursor
            .as_mut()
            .is_some_and(InputCursor::can_finish_without_reading)
        {
            return Ok(());
        }
        let mut cursor = self
            .cursor
            .take()
            .ok_or_else(|| std::io::Error::other("missing exhausted source cursor"))?;
        while let Advance::Progress(emissions) =
            cursor.advance_emitted(Rc::make_mut(&mut self.options))?
        {
            self.pending.extend(emissions);
        }
        let result = cursor.read_all(Rc::make_mut(&mut self.options))?;
        let end = result.text.len();
        for emission in &mut self.pending {
            emission.text = emission
                .text
                .get(..end.saturating_sub(emission.start).min(emission.text.len()))
                .unwrap_or_default();
            for range in &mut emission.source_ranges {
                range.end_offset = range.end_offset.min(end);
            }
            for range in &mut emission.leveloffset_ranges {
                range.end_offset = range.end_offset.min(end);
            }
            for scope in &mut emission.leveloffset_scopes {
                scope.range.end = scope.range.end.min(end);
            }
        }
        self.pending.retain(|emission| !emission.text.is_empty());
        self.result = Some(result);
        Ok(())
    }

    pub(crate) fn finish(mut self) -> Result<PreprocessorResult<'a>, Error> {
        if let Some(result) = self.result {
            return Ok(result);
        }
        self.cursor
            .ok_or_else(|| std::io::Error::other("missing source cursor"))?
            .read_all(Rc::make_mut(&mut self.options))
    }
}

#[cfg(test)]
mod tests;
