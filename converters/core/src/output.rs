//! A converter's output: its destination writer and a stack of capture buffers.
//!
//! Converters render some fragments into a string before they write them, for
//! example a label they post-process or a block they indent or wrap. Rendering
//! those fragments through the visitor that renders everything else keeps the
//! document-wide state it tracks, such as anchors, footnotes and index terms.
//! The visitor pushes a capture, renders and pops the capture to get the text.

use std::io::{self, Write};

/// Writes to the destination, or to the innermost capture buffer while one is open.
///
/// Capturing belongs to the output rather than to the visitor. A caller pushes a
/// buffer, renders through the same visitor and pops the buffer, so rendering
/// state stays live while the output lands somewhere else.
#[derive(Debug)]
pub struct CaptureOutput<W> {
    writer: W,
    captures: Vec<Vec<u8>>,
}

impl<W> CaptureOutput<W> {
    /// Write to `writer` until a capture is pushed.
    pub const fn new(writer: W) -> Self {
        Self {
            writer,
            captures: Vec::new(),
        }
    }

    /// Send later writes to a new buffer until the matching [`Self::pop_capture`].
    pub fn push_capture(&mut self) {
        self.captures.push(Vec::new());
    }

    /// Close the innermost capture and return what was written to it.
    ///
    /// Returns an empty buffer when no capture is open.
    pub fn pop_capture(&mut self) -> Vec<u8> {
        self.captures.pop().unwrap_or_default()
    }

    /// The destination writer.
    pub const fn get_ref(&self) -> &W {
        &self.writer
    }

    /// The destination writer, bypassing any open capture.
    pub const fn get_mut(&mut self) -> &mut W {
        &mut self.writer
    }

    /// Return the destination writer, discarding any open capture.
    pub fn into_inner(self) -> W {
        self.writer
    }
}

impl<W: Write> Write for CaptureOutput<W> {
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

    /// Flush the destination. A capture has nothing to flush, so this does
    /// nothing while one is open.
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

    use super::CaptureOutput;

    #[test]
    fn writes_go_to_the_innermost_capture_until_it_is_popped() -> std::io::Result<()> {
        let mut output = CaptureOutput::new(Vec::new());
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
