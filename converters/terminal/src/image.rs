use std::io::Write;

use acdc_converters_core::{
    TraversalContext,
    media::{is_data_uri, resolve_target},
};
use acdc_parser::{
    CaptionKind,
    ast::{AttributeValueRef, ImageRef},
};
use crossterm::{
    QueueableCommand,
    style::{PrintStyledContent, Stylize},
};

#[cfg(feature = "images")]
use crate::graphics::Fit;
use crate::{Error, TerminalVisitor, inlines};

impl<'a, W: Write> TerminalVisitor<'a, '_, W> {
    pub(crate) fn render_image(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        image: ImageRef<'_>,
    ) -> Result<(), Error> {
        let alt = acdc_converters_core::media::image_alt_from_content(image.source(), image.alt());
        let link = image
            .metadata()
            .attributes()
            .get("link")
            .and_then(AttributeValueRef::as_str);
        let source = resolve_target(&image.source().to_string(), traversal);

        #[cfg(feature = "images")]
        let displayed = self.render_image_placeholders(traversal, image, &source, link)?;
        #[cfg(not(feature = "images"))]
        let displayed = false;

        // A displayed image carries its link only as an OSC 8 hyperlink.
        if !displayed || (link.is_some() && !self.converter.appearance.capabilities.osc8_links) {
            let rendered_alt = match image.alt() {
                Some(content) => self.render_content_with_styles_to_owned(traversal, content)?,
                None => alt.clone(),
            };
            let text = format!("[Image: {rendered_alt}]");
            if let Some(target) = link {
                let converter = self.converter;
                inlines::maybe_render_osc8_link(target, &text, self.writer_mut(), converter)?;
            } else {
                self.writer_mut().queue(PrintStyledContent(text.italic()))?;
                if source != alt && !is_data_uri(&source) {
                    self.writer_mut()
                        .queue(PrintStyledContent(format!(" ({source})").dim()))?;
                }
            }
            writeln!(self.writer_mut())?;
        }

        self.render_captioned_title_with_wrapper(
            traversal,
            image.metadata().title(),
            image.metadata().attributes(),
            Some(CaptionKind::Figure),
            "  ",
            "\n",
        )
    }

    /// Write the image's placeholder rows when the terminal can display it.
    #[cfg(feature = "images")]
    fn render_image_placeholders(
        &mut self,
        traversal: &TraversalContext<'a>,
        image: ImageRef<'_>,
        source: &str,
        link: Option<&str>,
    ) -> Result<bool, Error> {
        let max_cols = self.converter.image_columns();
        let fit = Fit::Block {
            width: dimension(image, "width"),
            height: dimension(image, "height"),
            max_cols,
        };
        let Some(placement) = self.converter.place_image(source, traversal, fit) else {
            return Ok(false);
        };
        let padding = match alignment(image) {
            Some("center") => max_cols.saturating_sub(placement.cols) / 2,
            Some("right") => max_cols.saturating_sub(placement.cols),
            _ => 0,
        };
        let padding = " ".repeat(usize::try_from(padding).unwrap_or(0));
        let link = link.filter(|_| self.converter.appearance.capabilities.osc8_links);
        let w = self.writer_mut();
        for row in 0..placement.rows {
            let cells = placement.row(row);
            match link {
                Some(target) => {
                    writeln!(w, "{padding}\x1b]8;;{target}\x1b\\{cells}\x1b]8;;\x1b\\")?;
                }
                None => writeln!(w, "{padding}{cells}")?,
            }
        }
        Ok(true)
    }
}

#[cfg(feature = "images")]
fn alignment(image: ImageRef<'_>) -> Option<&str> {
    image
        .metadata()
        .attributes()
        .get("float")
        .and_then(AttributeValueRef::as_str)
        .or_else(|| {
            image
                .metadata()
                .attributes()
                .get("align")
                .and_then(AttributeValueRef::as_str)
        })
}

/// A positive integer dimension, in pixels.
#[cfg(feature = "images")]
fn dimension(image: ImageRef<'_>, name: &str) -> Option<u32> {
    image
        .metadata()
        .attributes()
        .get(name)
        .and_then(AttributeValueRef::as_str)
        .and_then(|value| value.parse().ok())
        .filter(|value| *value > 0)
}

#[cfg(all(test, feature = "images"))]
mod tests {
    use acdc_parser::{Options, ast::BlockKind, parse};

    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    #[test]
    fn dimensions_are_positive_integers() -> TestResult {
        let source = "image::image.png[width=20,height=50%,align=right]";
        let parsed = parse(source, &Options::default())?;
        let block = parsed
            .document()
            .blocks()
            .next()
            .ok_or("missing image block")?;
        let BlockKind::Image(image) = block.kind() else {
            return Err(format!("expected an image block in {source:?}").into());
        };

        assert_eq!(dimension(image, "width"), Some(20));
        assert_eq!(dimension(image, "height"), None);
        assert_eq!(alignment(image), Some("right"));
        Ok(())
    }
}
