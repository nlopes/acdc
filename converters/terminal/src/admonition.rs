use std::io::Write;

use acdc_converters_core::{TraversalContext, icon::IconMode};
use acdc_parser::{
    AdmonitionVariant,
    ast::{AdmonitionRef, CaptionRef},
};
use crossterm::{
    QueueableCommand,
    style::{PrintStyledContent, Stylize},
};

use crate::{Error, TerminalVisitor, delimited::BAR_COLUMNS};

impl<'a, W: Write> TerminalVisitor<'a, '_, W> {
    /// Visit an admonition block (NOTE, TIP, IMPORTANT, WARNING, CAUTION).
    ///
    /// Renders with bold caption and left border.
    pub(crate) fn render_admonition(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        admon: AdmonitionRef<'a>,
    ) -> Result<(), Error> {
        let converter = self.converter;

        // Get icon, caption attribute, and theme color for this admonition type
        let (glyph, caption_attr, color) = match admon.variant() {
            AdmonitionVariant::Note => {
                ("ℹ️", "note-caption", converter.appearance.colors.admon_note)
            }
            AdmonitionVariant::Tip => ("💡", "tip-caption", converter.appearance.colors.admon_tip),
            AdmonitionVariant::Important => (
                "❗",
                "important-caption",
                converter.appearance.colors.admon_important,
            ),
            AdmonitionVariant::Warning => (
                "⚠️",
                "warning-caption",
                converter.appearance.colors.admon_warning,
            ),
            AdmonitionVariant::Caution => (
                "🔥",
                "caution-caption",
                converter.appearance.colors.admon_caution,
            ),
        };
        let icon = (IconMode::from_attributes(traversal) != IconMode::Text
            && converter.appearance.capabilities.unicode)
            .then_some(glyph);

        let caption = traversal
            .get(caption_attr)
            .and_then(|value| value.text())
            .ok_or(Error::InvalidAdmonitionCaption(caption_attr.to_string()))?
            .to_string();

        let caption = if let Some(CaptionRef::CustomContent(content)) = admon.metadata().caption() {
            self.capture(|visitor| visitor.write_content(traversal, content))?
        } else {
            caption
        };

        // Border character based on terminal capabilities
        let border = if converter.appearance.capabilities.unicode {
            "│"
        } else {
            "|"
        };

        // Header line with icon, bold caption, and left border
        let w = self.writer_mut();
        writeln!(w)?;
        write!(w, "{} ", border.with(color))?;
        if let Some(icon) = icon {
            write!(w, "{icon} ")?;
        }
        let styled_caption = format!("{caption}:").bold();
        QueueableCommand::queue(w, PrintStyledContent(styled_caption))?;

        // Title on same line if present
        if let Some(title) = admon.metadata().title() {
            write!(w, " ")?;
            let title = self.capture(|visitor| visitor.write_content(traversal, title))?;
            writeln!(self.writer_mut(), "{}", title.trim())?;
        } else {
            writeln!(w)?;
        }

        // Render content blocks with left border
        for block in admon.blocks() {
            let content =
                self.capture_within(BAR_COLUMNS, |visitor| traversal.visit_block(visitor, block))?;

            // Word-wrap content to fit within the "│ " prefix
            let available = converter.terminal_width().saturating_sub(BAR_COLUMNS);
            let wrapped = crate::wrap::wrap_ansi_text(&content, available);

            let w = self.writer_mut();
            for line in wrapped.lines() {
                write!(w, "{} ", border.with(color))?;
                writeln!(w, "{line}")?;
            }
        }

        // End border
        let w = self.writer_mut();
        writeln!(w, "{}", border.with(color))?;

        Ok(())
    }
}
