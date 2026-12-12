//! Admonition rendering for manpages.
//!
//! Admonitions (NOTE, TIP, WARNING, etc.) are rendered with a bold label
//! followed by indented content.

use std::io::Write;

use acdc_converters_core::TraversalContext;
use acdc_parser::ast::{AdmonitionRef, CaptionRef};

use crate::{Error, ManpageVisitor};

impl<'a, W: Write> ManpageVisitor<'a, '_, W> {
    /// Visit an admonition block.
    pub(crate) fn render_admonition(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        admon: AdmonitionRef<'a>,
    ) -> Result<(), Error> {
        let w = self.writer_mut();

        // Spacing before admonition
        writeln!(w, ".sp")?;

        // Label (bold, uppercase)
        let label = format!("{:?}", admon.variant()).to_uppercase();
        if let Some(CaptionRef::CustomContent(content)) = admon.metadata().caption() {
            let _ = w;
            write!(self.writer_mut(), "\\fB")?;
            self.write_content(traversal, content)?;
            write!(self.writer_mut(), ":\\fP")?;
        } else {
            write!(w, "\\fB{label}:\\fP")?;
        }
        let w = self.writer_mut();

        // Optional title
        if admon.metadata().title().is_some() {
            write!(w, " ")?;
            self.render_title_inlines(traversal, admon.metadata().title())?;
        }

        let w = self.writer_mut();
        writeln!(w)?;

        // Indented content
        writeln!(w, ".RS 4")?;

        for block in admon.blocks() {
            traversal.visit_block(self, block)?;
        }

        let w = self.writer_mut();
        writeln!(w, ".RE")?;

        Ok(())
    }
}
