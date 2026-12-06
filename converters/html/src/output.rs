//! The HTML visitor's output: its destination writer and a stack of capture buffers.

use std::io::{self, Write};

/// Writes to the destination, or to the innermost capture buffer while one is open.
///
/// Capturing belongs to the output rather than to the visitor. A caller pushes a
/// buffer, renders through the same visitor and pops the buffer, so rendering
/// state stays live while the HTML lands somewhere else.
pub(crate) struct HtmlOutput<W> {
    writer: W,
    captures: Vec<Vec<u8>>,
}

impl<W> HtmlOutput<W> {
    pub(crate) const fn new(writer: W) -> Self {
        Self {
            writer,
            captures: Vec::new(),
        }
    }

    /// Send later writes to a new buffer until the matching [`Self::pop_capture`].
    pub(crate) fn push_capture(&mut self) {
        self.captures.push(Vec::new());
    }

    /// Close the innermost capture and return what was written to it.
    ///
    /// Returns an empty buffer when no capture is open.
    pub(crate) fn pop_capture(&mut self) -> Vec<u8> {
        self.captures.pop().unwrap_or_default()
    }

    /// The destination writer.
    #[cfg(test)]
    pub(crate) const fn get_ref(&self) -> &W {
        &self.writer
    }

    /// The destination writer, for tests that reset it between renders.
    #[cfg(test)]
    pub(crate) fn get_mut(&mut self) -> &mut W {
        &mut self.writer
    }

    /// Return the destination writer, discarding any open capture.
    #[cfg(test)]
    pub(crate) fn into_inner(self) -> W {
        self.writer
    }
}

impl<W: Write> Write for HtmlOutput<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self.captures.last_mut() {
            Some(capture) => capture.write(buf),
            None => self.writer.write(buf),
        }
    }

    fn write_all(&mut self, buf: &[u8]) -> io::Result<()> {
        match self.captures.last_mut() {
            Some(capture) => capture.write_all(buf),
            None => self.writer.write_all(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        if self.captures.is_empty() {
            self.writer.flush()
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::HtmlOutput;

    #[test]
    fn writes_go_to_the_innermost_capture_until_it_is_popped() -> std::io::Result<()> {
        let mut output = HtmlOutput::new(Vec::new());
        write!(output, "a")?;
        output.push_capture();
        write!(output, "b")?;
        output.push_capture();
        write!(output, "c")?;
        assert_eq!(output.pop_capture(), b"c");
        write!(output, "d")?;
        assert_eq!(output.pop_capture(), b"bd");
        write!(output, "e")?;
        assert_eq!(output.pop_capture(), b"");
        output.flush()?;
        assert_eq!(output.into_inner(), b"ae");
        Ok(())
    }
}
