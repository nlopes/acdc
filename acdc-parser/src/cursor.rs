//! Byte cursor shared by the block, inline and preprocessor parsers.
//!
//! A successful read advances the cursor. Only choices, optional reads and
//! lookahead need checkpoints. Rewinding restores the input position, never
//! semantic state. Mutate the document only after a branch is accepted.

use std::{collections::BTreeSet, fmt};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Point {
    pub(crate) offset: usize,
    pub(crate) line: usize,
    pub(crate) column: usize,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Expected(BTreeSet<std::borrow::Cow<'static, str>>);

impl fmt::Display for Expected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.is_empty() {
            return f.write_str("<unreported>");
        }
        if self.0.len() > 1 {
            f.write_str("one of ")?;
        }
        for (i, label) in self.0.iter().enumerate() {
            if i != 0 {
                f.write_str(", ")?;
            }
            f.write_str(label)?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SyntaxError {
    pub(crate) location: Point,
    pub(crate) expected: Expected,
}

impl fmt::Display for SyntaxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "error at {}:{}: expected {}",
            self.location.line, self.location.column, self.expected
        )
    }
}

impl std::error::Error for SyntaxError {}

impl SyntaxError {
    fn new(input: &str, offset: usize, expected: Expected) -> Self {
        let prefix = input.get(..offset).unwrap_or_default();
        let line = memchr::memchr_iter(b'\n', prefix.as_bytes()).count() + 1;
        let column = prefix
            .rsplit('\n')
            .next()
            .unwrap_or_default()
            .chars()
            .count()
            + 1;
        Self {
            location: Point {
                offset,
                line,
                column,
            },
            expected,
        }
    }

    #[cfg(test)]
    pub(crate) fn at(input: &str, offset: usize, label: &'static str) -> Self {
        Self::new(input, offset, Expected(BTreeSet::from([label.into()])))
    }
}

pub(crate) struct Cursor<'a> {
    text: &'a str,
    pub(crate) pos: usize,
    furthest: usize,
    quiet: bool,
    diagnostics: Option<Expected>,
}

impl<'a> Cursor<'a> {
    pub(crate) fn parse<T>(
        text: &'a str,
        complete: bool,
        mut read: impl FnMut(&mut Self) -> Option<T>,
    ) -> Result<T, SyntaxError> {
        let mut cursor = Self {
            text,
            pos: 0,
            furthest: 0,
            quiet: false,
            diagnostics: None,
        };
        let mut run = |cursor: &mut Self| {
            let result = read(cursor)?;
            if complete && cursor.pos != cursor.text.len() {
                cursor.reject("EOF")
            } else {
                Some(result)
            }
        };
        // Collect the expected tokens only on the diagnostic pass.
        if let Some(value) = run(&mut cursor) {
            return Ok(value);
        }
        cursor.pos = 0;
        cursor.diagnostics = Some(Expected::default());
        if let Some(value) = run(&mut cursor) {
            return Ok(value);
        }
        Err(SyntaxError::new(
            text,
            cursor.furthest,
            cursor.diagnostics.unwrap_or_default(),
        ))
    }

    #[cold]
    fn report(&mut self, label: &'static str, literal: bool) {
        if self.quiet || self.pos < self.furthest {
            return;
        }
        if let Some(tokens) = &mut self.diagnostics {
            if self.pos > self.furthest {
                tokens.0.clear();
                self.furthest = self.pos;
            }
            tokens.0.insert(if literal {
                // Keep placeholder sentinels escaped in human-readable diagnostics.
                format!("{label:?}")
                    .replace(char::REPLACEMENT_CHARACTER, "\\u{FFFD}")
                    .into()
            } else {
                label.into()
            });
        }
    }

    #[inline]
    pub(crate) fn reject<T>(&mut self, label: &'static str) -> Option<T> {
        if self.diagnostics.is_some() {
            self.report(label, false);
        }
        None
    }

    #[inline]
    pub(crate) fn check<T>(&mut self, result: Result<T, &'static str>) -> Option<T> {
        match result {
            Ok(value) => Some(value),
            Err(expected) => self.reject(expected),
        }
    }

    #[inline]
    pub(crate) fn literal(&mut self, word: &'static str) -> Option<()> {
        if self.rest().starts_with(word) {
            self.pos += word.len();
            Some(())
        } else {
            if self.diagnostics.is_some() {
                self.report(word, true);
            }
            None
        }
    }

    // One, two and three ASCII terminators use memchr's vectorized
    // search. No terminator can fall inside a UTF-8 code point.
    #[inline]
    pub(crate) fn until(
        &mut self,
        min: usize,
        label: &'static str,
        find: impl FnOnce(&[u8]) -> Option<usize>,
    ) -> Option<()> {
        let bytes = self.rest().as_bytes();
        let count = find(bytes).unwrap_or(bytes.len());
        self.pos += count;
        self.reject::<()>(label);
        (count >= min).then_some(())
    }

    #[inline]
    pub(crate) fn rest(&self) -> &'a str {
        &self.text[self.pos..]
    }

    // Whitespace and line endings are silent in diagnostics. Match them
    // without saving the diagnostic state for every character.
    #[inline]
    pub(crate) fn whitespace(&mut self) -> Option<()> {
        if matches!(self.text.as_bytes().get(self.pos), Some(b' ' | b'\t')) {
            self.pos += 1;
            Some(())
        } else {
            None
        }
    }

    #[inline]
    pub(crate) fn eol(&mut self) -> Option<()> {
        if self.text.as_bytes().get(self.pos) == Some(&b'\n') {
            self.pos += 1;
            Some(())
        } else {
            None
        }
    }

    #[inline]
    pub(crate) fn skip_newlines(&mut self) {
        while self.text.as_bytes().get(self.pos) == Some(&b'\n') {
            self.pos += 1;
        }
    }

    /// Consume the current line without its terminator. A list principal
    /// may be empty even when its marker consumed input.
    #[inline]
    pub(crate) fn line(&mut self) -> &'a str {
        let rest = self.rest();
        let end = memchr::memchr(b'\n', rest.as_bytes()).unwrap_or(rest.len());
        self.pos += end;
        if end == rest.len() {
            self.reject::<()>("[_]");
        }
        &rest[..end]
    }

    #[inline]
    pub(crate) fn character(
        &mut self,
        accepts: impl FnOnce(char) -> bool,
        expected: &'static str,
    ) -> Option<char> {
        if let Some(ch) = self.rest().chars().next().filter(|&ch| accepts(ch)) {
            self.pos += ch.len_utf8();
            Some(ch)
        } else {
            self.reject(expected)
        }
    }

    #[inline]
    pub(crate) fn any(&mut self) -> Option<char> {
        self.character(|_| true, "[_]")
    }

    #[inline]
    pub(crate) fn scan<T>(
        &mut self,
        read: impl FnOnce(&'a str, usize) -> Option<(usize, T)>,
    ) -> Option<T> {
        let (end, value) = read(self.text, self.pos)?;
        debug_assert!(self.text.is_char_boundary(end));
        self.pos = end;
        Some(value)
    }

    #[inline]
    pub(crate) fn capture<T>(
        &mut self,
        read: impl FnOnce(&mut Self) -> Option<T>,
    ) -> Option<&'a str> {
        let start = self.pos;
        read(self)?;
        self.text.get(start..self.pos)
    }

    #[inline]
    pub(crate) fn attempt<T>(&mut self, read: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        let start = self.pos;
        let result = read(self);
        if result.is_none() {
            self.pos = start;
        }
        result
    }

    #[inline]
    pub(crate) fn quiet<T>(&mut self, read: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        let quiet = std::mem::replace(&mut self.quiet, true);
        let result = read(self);
        self.quiet = quiet;
        result
    }

    #[inline]
    pub(crate) fn ahead<T>(&mut self, read: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        let start = self.pos;
        let result = self.quiet(read);
        self.pos = start;
        result
    }

    #[inline]
    pub(crate) fn absent<T>(&mut self, read: impl FnOnce(&mut Self) -> Option<T>) -> Option<()> {
        self.ahead(read).is_none().then_some(())
    }

    #[inline]
    fn repeat<T>(
        &mut self,
        min: usize,
        max: usize,
        mut read: impl FnMut(&mut Self) -> Option<T>,
        mut emit: impl FnMut(T),
    ) -> Option<()> {
        let mut count = 0;
        while count < max {
            let start = self.pos;
            let Some(value) = read(self) else {
                self.pos = start;
                break;
            };
            emit(value);
            count += 1;
            if self.pos == start && max == usize::MAX {
                break;
            }
        }
        (count >= min).then_some(())
    }

    #[inline]
    pub(crate) fn skip<T>(
        &mut self,
        min: usize,
        max: usize,
        read: impl FnMut(&mut Self) -> Option<T>,
    ) -> Option<()> {
        self.repeat(min, max, read, |_| {})
    }

    #[inline]
    pub(crate) fn collect<T>(
        &mut self,
        min: usize,
        max: usize,
        read: impl FnMut(&mut Self) -> Option<T>,
    ) -> Option<Vec<T>> {
        let mut items = Vec::new();
        self.repeat(min, max, read, |item| items.push(item))?;
        Some(items)
    }
}

#[cfg(test)]
mod tests;
