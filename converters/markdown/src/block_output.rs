//! Output that separates blocks only once they write.

use std::io::{self, Write};

use acdc_converters_core::output::CaptureOutput;

/// The state of one output destination: the writer or a capture.
#[derive(Debug, Default)]
struct Scope {
    /// Bytes written to this destination.
    written: u64,
    /// Separators to write before the next byte. A block that writes nothing
    /// never flushes them.
    deferred: String,
}

/// A [`CaptureOutput`] that holds block separators until the block writes.
#[derive(Debug)]
pub(crate) struct BlockOutput<W> {
    inner: CaptureOutput<W>,
    root: Scope,
    captures: Vec<Scope>,
}

impl<W> BlockOutput<W> {
    pub(crate) const fn new(writer: W) -> Self {
        Self {
            inner: CaptureOutput::new(writer),
            root: Scope {
                written: 0,
                deferred: String::new(),
            },
            captures: Vec::new(),
        }
    }

    fn scope(&self) -> &Scope {
        self.captures.last().unwrap_or(&self.root)
    }

    fn scope_mut(&mut self) -> &mut Scope {
        self.captures.last_mut().unwrap_or(&mut self.root)
    }

    /// Send later writes to a new buffer, with nothing written or deferred.
    pub(crate) fn push_capture(&mut self) {
        self.inner.push_capture();
        self.captures.push(Scope::default());
    }

    /// Close the innermost capture and return what was written to it. Its
    /// deferred separators are dropped.
    pub(crate) fn pop_capture(&mut self) -> Vec<u8> {
        self.captures.pop();
        self.inner.pop_capture()
    }

    /// Bytes written to the current destination.
    pub(crate) fn written(&self) -> u64 {
        self.scope().written
    }

    /// Length of the separators deferred in the current destination.
    pub(crate) fn deferred_len(&self) -> usize {
        self.scope().deferred.len()
    }

    /// Write `separator` before the next byte, after any already deferred.
    pub(crate) fn defer(&mut self, separator: &str) {
        self.scope_mut().deferred.push_str(separator);
    }

    /// Drop the separators deferred since `written` bytes and `deferred_len`
    /// deferred bytes: those of blocks that wrote nothing.
    pub(crate) fn drop_deferred_since(&mut self, written: u64, deferred_len: usize) {
        let scope = self.scope_mut();
        if scope.written == written {
            scope.deferred.truncate(deferred_len);
        } else {
            scope.deferred.clear();
        }
    }
}

impl<W: Write> BlockOutput<W> {
    fn flush_deferred(&mut self) -> io::Result<()> {
        let scope = self.captures.last_mut().unwrap_or(&mut self.root);
        if !scope.deferred.is_empty() {
            self.inner.write_all(scope.deferred.as_bytes())?;
            scope.written += scope.deferred.len() as u64;
            scope.deferred.clear();
        }
        Ok(())
    }
}

impl<W: Write> Write for BlockOutput<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        self.flush_deferred()?;
        let count = self.inner.write(buf)?;
        self.scope_mut().written += count as u64;
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

#[cfg(test)]
mod tests {
    use std::io::{self, Write};

    use super::BlockOutput;

    #[test]
    fn a_separator_waits_for_the_next_byte() -> io::Result<()> {
        let mut buffer = Vec::new();
        let mut output = BlockOutput::new(&mut buffer);
        output.write_all(b"a\n")?;
        output.defer("\n");
        output.write_all(b"")?;
        assert_eq!(output.written(), 2);
        output.write_all(b"b\n")?;
        assert_eq!(output.written(), 5);
        output.defer("\n");
        drop(output);
        assert_eq!(buffer, b"a\n\nb\n");
        Ok(())
    }

    #[test]
    fn a_sibling_that_writes_nothing_loses_its_separator() -> io::Result<()> {
        let mut buffer = Vec::new();
        let mut output = BlockOutput::new(&mut buffer);
        output.defer("\n");
        let (written, deferred_len) = (output.written(), output.deferred_len());
        output.defer("> ");
        output.drop_deferred_since(written, deferred_len);
        output.defer(">\n> ");
        output.drop_deferred_since(written, deferred_len);
        output.write_all(b"x")?;
        output.defer("\n");
        output.drop_deferred_since(written, deferred_len);
        output.write_all(b"y")?;
        drop(output);
        // The container's separator survives its siblings; the stale one
        // deferred after `x` is dropped.
        assert_eq!(buffer, b"\nxy");
        Ok(())
    }

    #[test]
    fn a_capture_keeps_its_separators_to_itself() -> io::Result<()> {
        let mut buffer = Vec::new();
        let mut output = BlockOutput::new(&mut buffer);
        output.write_all(b"a")?;
        output.defer("\n");
        output.push_capture();
        assert_eq!((output.written(), output.deferred_len()), (0, 0));
        output.write_all(b"b")?;
        output.defer("\n");
        assert_eq!(output.pop_capture(), b"b");
        assert_eq!(output.written(), 1);
        output.write_all(b"c")?;
        drop(output);
        assert_eq!(buffer, b"a\nc");
        Ok(())
    }
}
