use std::io::Write;

use acdc_converters_core::{TraversalContext, media::resolve_target, video::TryUrl};
use acdc_parser::ast::{AttributeValueRef, VideoRef};

use crate::{Error, TerminalVisitor, inlines};

impl<'a, W: Write> TerminalVisitor<'a, '_, W> {
    pub(crate) fn render_video(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        video: VideoRef<'_>,
    ) -> Result<(), Error> {
        if video.source().to_string().is_empty() {
            if self.converter.mark_fallback("video-missing-source") {
                self.diagnostics.warn_with_advice(
                    "video has no source and cannot be represented in terminal output",
                    "Add at least one source to the `video::` macro.",
                );
            }
            return Ok(());
        }

        let title = if let Some(title) = video.metadata().title() {
            acdc_converters_core::InlineTextTransform::default()
                .decode_char_refs(true)
                .content_to_string(title)
        } else {
            video
                .source()
                .file_name()
                .map_or("video", |name| name)
                .to_string()
        };
        let converter = self.converter;
        let target = resolve_target(&video.try_url(false)?, traversal);
        let label = format!("[Video: {title}]");
        inlines::maybe_render_osc8_link(&target, &label, self.writer_mut(), converter)?;
        writeln!(self.writer_mut())?;
        if let Some(AttributeValueRef::Text(poster)) = video.metadata().attributes().get("poster")
            && !matches!(poster, "youtube" | "vimeo")
        {
            writeln!(self.writer_mut(), "[Poster: {poster}]")?;
        }
        Ok(())
    }
}
