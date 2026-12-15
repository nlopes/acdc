use std::fmt::Write as _;

use acdc_converters_core::{
    Doctype, TraversalContext, author_name, document_attribute_text,
    icon::IconMode,
    section::{
        appendix_number_prefix, effective_section_level, part_number_prefix, section_number_prefix,
    },
    visitor::{
        BlockVisitor, DocumentVisitor, InlineVisitor, is_formatting_span, is_non_content_block,
    },
};
use acdc_parser::{
    AdmonitionVariant, FormatKind, SectionKind,
    ast::{
        AdmonitionRef, AttributeValueRef, AudioRef, BlockKind, BlockRef, CalloutListRef,
        CaptionRef, ContentRef, DescriptionListRef, DiscreteHeadingRef, DocumentRef, FormattedRef,
        HeaderRef, ImageRef, InlineKind, InlineRef, OrderedListRef, PageBreakRef, ParagraphRef,
        SectionRef, TableOfContentsRef, ThematicBreakRef, UnorderedListRef, VideoRef,
    },
};

use crate::{
    Error, PdfVisitor, admonition_icon_source,
    block_image::BlockImage,
    is_page_breakable_table, is_unbreakable_delimited_block, is_unbreakable_paragraph,
    pdf_visitor::{AutomaticPreambleLeadState, BodyFlow, ExplicitPageBreakState},
};

fn revision_text(attributes: &TraversalContext<'_>) -> Option<String> {
    let revnumber = document_attribute_text((attributes).get("revnumber"));
    let revdate = document_attribute_text((attributes).get("revdate"));
    if revnumber.is_none() && revdate.is_none() {
        return None;
    }

    let mut revision = String::new();
    if let Some(revnumber) = revnumber {
        if let Some(label) = document_attribute_text((attributes).get("version-label"))
            && !label.is_empty()
        {
            revision.push_str(label);
            revision.push(' ');
        }
        revision.push_str(revnumber);
    }
    if let Some(revdate) = revdate {
        if !revision.is_empty() {
            revision.push_str(", ");
        }
        revision.push_str(revdate);
    }
    if let Some(revremark) = document_attribute_text((attributes).get("revremark")) {
        revision.push_str(": ");
        revision.push_str(revremark);
    }
    Some(revision)
}

impl<'a> DocumentVisitor<'a> for PdfVisitor<'a, '_, '_> {
    fn visit_document_start(
        &mut self,
        _traversal: &mut TraversalContext<'a>,
        _doc: DocumentRef<'a>,
    ) -> Result<(), Error> {
        self.page_numbering.write_initial(&mut self.writer);
        Ok(())
    }

    fn visit_body_content_start(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        _doc: DocumentRef<'a>,
    ) -> Result<(), Error> {
        if self.page_numbering.plan.starts_at_body() {
            self.page_numbering.start_arabic(&mut self.writer);
        }
        self.render_toc(traversal, None, "auto")?;
        self.page_numbering.start_arabic(&mut self.writer);
        self.start_body_block(BodyFlow::AfterFrontMatter);
        Ok(())
    }

    fn visit_preamble_start(
        &mut self,
        _traversal: &mut TraversalContext<'a>,
        _doc: DocumentRef<'a>,
    ) -> Result<(), Error> {
        self.automatic_preamble_lead_state = AutomaticPreambleLeadState::Pending;
        Ok(())
    }

    fn visit_preamble_end(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        _doc: DocumentRef<'a>,
    ) -> Result<(), Error> {
        self.automatic_preamble_lead_state = AutomaticPreambleLeadState::Inactive;
        self.render_toc(traversal, None, "preamble")
    }

    fn visit_header(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        header: HeaderRef<'a>,
    ) -> Result<(), Error> {
        let title_page = self.page_numbering.plan.has_title_page();

        if let Some(anchor) = header.primary_anchor() {
            self.write_anchor_target(anchor);
        }

        if self.page_numbering.plan.starts_before_header() {
            self.page_numbering.start_arabic(&mut self.writer);
        }

        // An inline title and its vertical spacing belong to the same flow
        // as the text that follows. A title page or a TOC ends that flow.
        self.start_body_block(BodyFlow::WithTitle);

        if title_page {
            self.writer
                .write_raw_markup("#page(header: none, footer: none)[\n#v(30%)\n");
        }
        self.writer.write_raw_markup("#align(center)[\n");
        self.writer
            .write_raw_markup("#text(size: 22pt, weight: \"bold\")[");
        self.write_title(traversal, header.title())?;
        self.writer.write_raw_markup("]\n");
        if let Some(subtitle) = header.subtitle() {
            self.writer.write_raw_markup("#v(0.2em)\n");
            self.writer
                .write_raw_markup("#text(size: 14pt, weight: \"bold\", style: \"italic\")[");
            self.write_title(traversal, Some(subtitle))?;
            self.writer.write_raw_markup("]\n");
        }
        if title_page && header.authors().next().is_some() {
            self.writer.write_raw_markup("#v(0.4em)\n");
            let authors = header
                .authors()
                .map(author_name)
                .collect::<Vec<_>>()
                .join(", ");
            self.write_text_expr(&authors);
            self.writer.write_raw_markup("\n");
        }
        if title_page && let Some(revision) = revision_text(traversal) {
            self.writer.write_raw_markup("#v(0.4em)\n#text(size: 9pt)[");
            self.write_text_expr(&revision);
            self.writer.write_raw_markup("]\n");
        }
        self.writer.write_raw_markup("]\n");
        if title_page {
            self.writer.write_raw_markup("]\n\n");
        } else {
            self.writer.write_raw_markup("#v(1em)\n\n");
        }
        Ok(())
    }
}

impl<'a> BlockVisitor<'a> for PdfVisitor<'a, '_, '_> {
    type Error = Error;

    fn before_block(
        &mut self,
        _traversal: &mut TraversalContext<'a>,
        block: BlockRef<'a>,
    ) -> Result<(), Error> {
        if is_non_content_block(block) {
            return Ok(());
        }
        if self.automatic_preamble_lead_state == AutomaticPreambleLeadState::Pending
            && !matches!(block.kind(), BlockKind::Paragraph(_))
        {
            self.automatic_preamble_lead_state = AutomaticPreambleLeadState::Inactive;
        }
        if !matches!(block.kind(), BlockKind::PageBreak(_)) {
            self.explicit_page_break_state = ExplicitPageBreakState::Inactive;
        }

        Ok(())
    }

    fn visit_block(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        block: BlockRef<'a>,
    ) -> Result<(), Error> {
        match block.kind() {
            BlockKind::Section(node) => self.visit_section(traversal, node),
            BlockKind::Paragraph(node) => self.visit_paragraph(traversal, node),
            BlockKind::OrderedList(node) => self.visit_ordered_list(traversal, node),
            BlockKind::UnorderedList(node) => self.visit_unordered_list(traversal, node),
            BlockKind::DescriptionList(node) => self.visit_description_list(traversal, node),
            BlockKind::CalloutList(node) => self.visit_callout_list(traversal, node),
            BlockKind::Admonition(node) => self.visit_admonition(traversal, node),
            BlockKind::Image(node) => self.visit_image(traversal, node),
            BlockKind::Video(node) => self.visit_video(traversal, node),
            BlockKind::Audio(node) => self.visit_audio(traversal, node),
            BlockKind::ThematicBreak(node) => {
                self.visit_thematic_break(node);
                Ok(())
            }
            BlockKind::PageBreak(node) => {
                self.visit_page_break(node);
                Ok(())
            }
            BlockKind::TableOfContents(node) => self.visit_table_of_contents(traversal, node),
            BlockKind::DiscreteHeading(node) => self.visit_discrete_header(traversal, node),
            BlockKind::DocumentAttribute(_) | BlockKind::Comment(_) => Ok(()),
            BlockKind::DelimitedExample(_)
            | BlockKind::DelimitedOpen(_)
            | BlockKind::DelimitedSidebar(_)
            | BlockKind::DelimitedQuote(_)
            | BlockKind::DelimitedVerse(_)
            | BlockKind::DelimitedListing(_)
            | BlockKind::DelimitedLiteral(_)
            | BlockKind::DelimitedPassthrough(_)
            | BlockKind::DelimitedTable(_)
            | BlockKind::DelimitedStem(_)
            | BlockKind::DelimitedComment(_) => self.visit_delimited_block(traversal, block),
            BlockKind::Extension(_) | _ => {
                self.warn_unsupported_parser_variant("block", None);
                Ok(())
            }
        }
    }
}

impl<'a> PdfVisitor<'a, '_, '_> {
    fn visit_section(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        section: SectionRef<'a>,
    ) -> Result<(), Error> {
        let is_index_section = section.kind() == SectionKind::Index;
        let id = section.resolve_id();
        let label = self.anchors.section(section, self.in_asciidoc_table_cell());
        if is_index_section && !self.index_section_is_populated(section) {
            return Ok(());
        }
        let in_asciidoc_table_cell = self.in_asciidoc_table_cell();
        let break_before = !in_asciidoc_table_cell && self.section_break_before(section);
        if break_before {
            self.writer.write_raw_markup("#pagebreak(weak: true)\n\n");
        }
        // A chapter that already starts on a fresh page can be laid out
        // separately on subsequent passes. Keep part headings and chapters
        // without a break in the surrounding page flow.
        let wrap_chapter =
            break_before && section.level() == 1 && self.body_flow == BodyFlow::Chapters;
        if wrap_chapter {
            self.writer.write_raw_markup("#block(width: 100%)[\n");
        }

        let level = effective_section_level(section.level(), section.kind());
        let prefix = section.number().map_or_else(String::new, |number| {
            if section.kind() == SectionKind::Appendix {
                appendix_number_prefix(number, appendix_caption(traversal))
            } else if section.level() == 0 && section.kind() == SectionKind::Normal {
                part_number_prefix(number, part_signifier(traversal))
            } else {
                let signifier = (level == 1 && !in_asciidoc_table_cell)
                    .then(|| {
                        acdc_converters_core::section::book_chapter_signifier(
                            traversal,
                            self.chapter_signifier.as_deref(),
                        )
                    })
                    .flatten();
                section_number_prefix(number, signifier)
            }
        });

        let heading_level = level.max(1);
        if self.doctype == Doctype::Article && section.kind() == SectionKind::Abstract {
            self.write_abstract_title(traversal, section.title())?;
            if !id.is_empty() {
                let _ = write!(self.writer, " <{label}>");
            }
            self.writer.write_raw_markup("\n#abstract[\n");
            let previous = self.in_article_abstract;
            self.in_article_abstract = true;
            let result = self.write_blocks(traversal, section.blocks());
            self.in_article_abstract = previous;
            self.writer.write_raw_markup("]\n\n");
            return result;
        }

        let hidden_title = section.metadata().options().contains("notitle");
        if is_index_section && hidden_title {
            if !id.is_empty() {
                let _ = writeln!(self.writer, "#metadata(none) <{label}>");
            }
        } else {
            if hidden_title {
                self.writer.write_raw_markup("#place[#hide[");
            }
            let _ = write!(self.writer, "#heading(level: {heading_level}");
            if self.in_article_abstract || in_asciidoc_table_cell {
                self.writer
                    .write_raw_markup(", outlined: false, bookmarked: false");
            }
            self.writer.write_raw_markup(")[");
            if self.in_article_abstract {
                self.writer.write_raw_markup("#text(style: \"normal\")[");
            }
            if !prefix.is_empty() {
                self.write_text_expr(&prefix);
            }
            self.write_title(traversal, section.title())?;
            if self.in_article_abstract {
                self.writer.write_raw_markup("]");
            }
            self.writer.write_raw_markup("]");
            if !id.is_empty() {
                let _ = write!(self.writer, " <{label}>");
            }
            if hidden_title {
                self.writer.write_raw_markup("]]");
            }
            self.writer.write_raw_markup("\n");
        }
        self.writer.write_raw_markup("\n");
        if is_index_section {
            self.write_index_catalog(traversal);
        } else {
            self.write_blocks(traversal, section.blocks())?;
        }
        if wrap_chapter {
            self.writer.write_raw_markup("\n]\n\n");
        }
        Ok(())
    }

    fn visit_paragraph(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        para: ParagraphRef<'_>,
    ) -> Result<(), Error> {
        let automatic_lead = self.automatic_preamble_lead_state
            == AutomaticPreambleLeadState::Pending
            && para.metadata().roles().is_empty();
        self.automatic_preamble_lead_state = AutomaticPreambleLeadState::Inactive;
        let unbreakable = is_unbreakable_paragraph(para);
        if unbreakable {
            self.writer.write_raw_markup("#_acdc_unbreakable[\n");
        }
        self.write_block_anchor(para.metadata().primary_anchor());
        let result = self.write_paragraph_content(traversal, para, true, automatic_lead);
        if unbreakable {
            self.writer.write_raw_markup("]\n\n");
        }
        result
    }

    fn visit_delimited_block(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        block: BlockRef<'a>,
    ) -> Result<(), Error> {
        let unbreakable = is_unbreakable_delimited_block(block);
        if unbreakable {
            self.writer.write_raw_markup("#_acdc_unbreakable[\n");
        }
        let sticky_anchor =
            is_page_breakable_table(block) && block.metadata().primary_anchor().is_some();
        if sticky_anchor {
            self.writer
                .write_raw_markup("#block(sticky: true, above: 0pt, below: 0pt)[\n");
        }
        self.write_block_anchor(block.metadata().primary_anchor());
        if sticky_anchor {
            self.writer.write_raw_markup("]\n");
        }

        let result = self.write_delimited_block_content(traversal, block);

        if unbreakable {
            self.writer.write_raw_markup("]\n\n");
        }

        result
    }

    fn visit_ordered_list(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        list: OrderedListRef<'a>,
    ) -> Result<(), Error> {
        self.write_block_anchor(list.metadata().primary_anchor());
        self.write_block_title(traversal, list.metadata().title())?;
        self.write_ordered_list_start(Some(list.metadata().attributes()), list.marker());
        self.list_depth += 1;
        for item in list.items() {
            self.write_list_item(traversal, "+", item)?;
        }
        self.list_depth -= 1;
        let indent = "  ".repeat(self.list_depth);
        let _ = writeln!(self.writer, "{indent}]");
        self.write_ordered_list_end(Some(list.metadata().attributes()));
        self.writer.write_raw_markup("\n");
        Ok(())
    }

    fn visit_unordered_list(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        list: UnorderedListRef<'a>,
    ) -> Result<(), Error> {
        self.write_block_anchor(list.metadata().primary_anchor());
        self.write_block_title(traversal, list.metadata().title())?;
        if list.metadata().style() == Some("bibliography") {
            return self.write_bibliography_list(traversal, list);
        }
        let styled = self.write_unordered_list_start(Some(list.metadata().attributes()));
        self.list_depth += 1;
        self.unordered_list_depth += 1;
        for item in list.items() {
            self.write_list_item(traversal, "-", item)?;
        }
        self.unordered_list_depth -= 1;
        self.list_depth -= 1;
        if styled {
            let indent = "  ".repeat(self.list_depth);
            let _ = writeln!(self.writer, "{indent}]");
            self.write_unordered_list_end();
        }
        self.writer.write_raw_markup("\n");
        Ok(())
    }

    fn visit_description_list(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        list: DescriptionListRef<'a>,
    ) -> Result<(), Error> {
        self.write_block_anchor(list.metadata().primary_anchor());
        if matches!(list.metadata().style(), Some("ordered" | "unordered")) {
            return self.write_marker_description_list(traversal, list);
        }
        self.write_block_title(traversal, list.metadata().title())?;
        if list.metadata().style() == Some("horizontal") {
            return self.write_horizontal_description_list(traversal, list);
        }
        if list.metadata().style() == Some("qanda") {
            return self.write_qanda_description_list(traversal, list);
        }
        self.write_description_list(traversal, list)
    }

    fn visit_callout_list(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        list: CalloutListRef<'a>,
    ) -> Result<(), Error> {
        self.write_block_anchor(list.metadata().primary_anchor());
        self.write_block_title(traversal, list.metadata().title())?;
        self.writer.write_raw_markup(
            "#grid(columns: (auto, 1fr), column-gutter: 0.5em, row-gutter: 0.5em, align: (x, _) => if x == 0 { right + top } else { left + top },\n",
        );
        for item in list.items() {
            self.writer.write_raw_markup("[");
            self.write_text_expr(&format!("({})", item.callout().number()));
            self.writer.write_raw_markup("], [");
            self.write_content(traversal, item.principal())?;
            if !item.principal().is_empty() && item.blocks().next().is_some() {
                self.writer.write_raw_markup("\n\n");
            }
            self.write_blocks(traversal, item.blocks())?;
            self.writer.write_raw_markup("],\n");
        }
        self.writer.write_raw_markup(")\n\n");
        Ok(())
    }

    fn visit_admonition(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        admon: AdmonitionRef<'a>,
    ) -> Result<(), Error> {
        let unbreakable = admon.metadata().options().contains("unbreakable");
        if unbreakable {
            self.writer.write_raw_markup("#_acdc_unbreakable[\n");
        }
        let result = (|| {
            self.write_block_anchor(admon.metadata().primary_anchor());
            let kind = match admon.variant() {
                AdmonitionVariant::Note => "note",
                AdmonitionVariant::Tip => "tip",
                AdmonitionVariant::Important => "important",
                AdmonitionVariant::Caution => "caution",
                AdmonitionVariant::Warning => "warning",
            };
            let image_icon = (IconMode::from_attributes(traversal) != IconMode::Text)
                .then(|| {
                    admon
                        .metadata()
                        .attributes()
                        .get("icon")
                        .and_then(AttributeValueRef::as_str)
                })
                .flatten()
                .filter(|icon| !icon.is_empty())
                .map(|icon| admonition_icon_source(traversal, icon))
                .and_then(|source| self.asset_virtual_path(&source));
            if let Some(path) = image_icon {
                self.writer.write_raw_markup("#_acdc_image_callout(image(");
                self.writer.write_string_literal(&path);
                self.writer.write_raw_markup(", width: 36pt, alt: ");
                let alt =
                    if let Some(CaptionRef::CustomContent(content)) = admon.metadata().caption() {
                        Some(
                            acdc_converters_core::InlineTextTransform::default()
                                .decode_char_refs(true)
                                .content_to_string(content),
                        )
                    } else {
                        None
                    };
                self.writer
                    .write_string_literal(alt.as_deref().unwrap_or(kind));
                self.writer.write_raw_markup("))[\n");
            } else if let Some(CaptionRef::CustomContent(content)) = admon.metadata().caption() {
                self.writer.write_raw_markup("#_acdc_image_callout([");
                self.write_content(traversal, content)?;
                self.writer.write_raw_markup("])[\n");
            } else {
                self.writer.write_raw_markup("#callout(");
                self.writer.write_string_literal(kind);
                self.writer.write_raw_markup(")[\n");
            }
            if admon.metadata().title().is_some() {
                self.writer.write_raw_markup("#admonitiontitle[");
                self.write_title(traversal, admon.metadata().title())?;
                self.writer.write_raw_markup("]\n");
            }
            if let Some(paragraph) = admon.simple_paragraph() {
                // Keep the paragraph's substitutions without repeating the wrapper's title and anchor.
                self.write_paragraph_content(traversal, paragraph, false, false)?;
            } else {
                self.write_blocks(traversal, admon.blocks())?;
            }
            self.writer.write_raw_markup("]\n\n");
            Ok(())
        })();
        if unbreakable {
            self.writer.write_raw_markup("]\n\n");
        }
        result
    }

    fn visit_image(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        img: ImageRef<'_>,
    ) -> Result<(), Error> {
        self.write_block_anchor(img.metadata().primary_anchor());
        self.write_block_image(traversal, &BlockImage::from_image(img))
    }

    fn visit_video(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        video: VideoRef<'_>,
    ) -> Result<(), Error> {
        self.write_block_anchor(video.metadata().primary_anchor());
        self.warn_static_media_fallback(&video.location().into());
        let kind = match video
            .metadata()
            .attributes()
            .get("poster")
            .and_then(AttributeValueRef::as_str)
        {
            Some("youtube") => "YouTube video",
            Some("vimeo") => "Vimeo video",
            _ => "video",
        };
        let target = acdc_converters_core::video::TryUrl::try_url(&video, false)
            .map_err(|error| std::io::Error::other(error.to_string()))?;
        let sources = [(Self::static_media_target(traversal, &target), kind)];

        let poster = video
            .metadata()
            .attributes()
            .get("poster")
            .and_then(AttributeValueRef::as_str)
            .filter(|poster| !poster.is_empty() && !matches!(*poster, "youtube" | "vimeo"));
        let poster_target = poster.map(|poster| Self::static_media_target(traversal, poster));
        let poster_rendered = if let (Some(poster), Some(poster_target), Some((target, _))) =
            (poster, poster_target.as_deref(), sources.first())
            && self.has_asset(poster_target)
        {
            let image = BlockImage::poster(video, poster, target)?;
            self.write_block_image(traversal, &image)?;
            true
        } else {
            false
        };

        for (target, kind) in sources.iter().skip(usize::from(poster_rendered)) {
            self.write_static_media_link(target, kind);
            self.writer.write_raw_markup("\n");
        }
        if !poster_rendered {
            self.write_static_media_caption(traversal, video.metadata().title())?;
        }
        self.writer.write_raw_markup("\n\n");
        Ok(())
    }

    fn visit_audio(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        audio: AudioRef<'_>,
    ) -> Result<(), Error> {
        self.write_block_anchor(audio.metadata().primary_anchor());
        self.warn_static_media_fallback(&audio.location().into());
        let target = Self::static_media_source_target(traversal, audio.source());
        self.write_static_media_link(&target, "audio");
        self.writer.write_raw_markup("\n");
        self.write_static_media_caption(traversal, audio.metadata().title())?;
        self.writer.write_raw_markup("\n\n");
        Ok(())
    }

    fn visit_thematic_break(&mut self, br: ThematicBreakRef<'_>) {
        if let Some(anchor) = br.metadata().anchors().next() {
            self.write_anchor_target(anchor);
        }
        self.writer.write_raw_markup("#hr()\n\n");
    }

    fn visit_page_break(&mut self, br: PageBreakRef<'_>) {
        self.write_block_anchor(br.metadata().primary_anchor());
        if br.metadata().options().contains("always") {
            if self.explicit_page_break_state == ExplicitPageBreakState::Weak {
                self.writer.write_raw_markup("#pagebreak()\n");
            }
            self.writer.write_raw_markup("#pagebreak()\n\n");
            self.explicit_page_break_state = ExplicitPageBreakState::Inactive;
        } else {
            self.writer.write_raw_markup("#pagebreak(weak: true)\n\n");
            self.explicit_page_break_state = ExplicitPageBreakState::Weak;
        }
        // Apply the layout after the break so an empty page gets the new geometry.
        self.write_page_layout_change(br);
    }

    fn visit_table_of_contents(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        toc: TableOfContentsRef<'_>,
    ) -> Result<(), Error> {
        self.write_block_anchor(toc.metadata().primary_anchor());
        self.render_toc(traversal, Some(toc), "macro")
    }

    fn visit_discrete_header(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        header: DiscreteHeadingRef<'_>,
    ) -> Result<(), Error> {
        if let Some(anchor) = header.metadata().primary_anchor() {
            self.write_anchor_target(anchor);
        } else if let Some(id) = header.effective_id()
            && self.links_to(&id)
        {
            self.write_generated_anchor(&id);
        }
        let level = header.level().max(1);
        let _ = write!(self.writer, "#heading(level: {level}, outlined: false)[");
        self.write_title(traversal, header.title())?;
        self.writer.write_raw_markup("]\n\n");
        Ok(())
    }
}

impl<'a> InlineVisitor<'a> for PdfVisitor<'a, '_, '_> {
    type Error = Error;

    fn visit_inline_nodes(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        content: ContentRef<'_>,
    ) -> Result<(), Error> {
        self.write_inline_refs(traversal, content.inlines())
    }

    fn visit_inline_node(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        node: InlineRef<'_>,
    ) -> Result<(), Self::Error> {
        let previous_inline_span = self.in_inline_span;
        let formatting = is_formatting_span(node);
        self.in_inline_span |= formatting;
        let result = if formatting {
            self.write_formatting_span(traversal, node)
        } else {
            self.write_inline_node_content(traversal, node)
        };
        self.in_inline_span = previous_inline_span;
        result
    }
}

impl<'a> PdfVisitor<'a, '_, '_> {
    fn write_formatting_span(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        node: InlineRef<'_>,
    ) -> Result<(), Error> {
        let InlineKind::Formatted(span) = node.kind() else {
            self.warn_unsupported_parser_variant("formatting span", Some(&node.location().into()));
            return Ok(());
        };
        let (prefix, suffix) = match span.kind() {
            FormatKind::Monospace => {
                let state = self.write_inline_span_start(
                    span.id().map(acdc_parser::ast::ElementIdRef::as_str),
                    span.roles().iter(),
                );
                self.write_inline_verbatim_nodes(traversal, span.content())?;
                self.write_inline_span_end(state);
                return Ok(());
            }
            FormatKind::DoubleQuoted => {
                return self.write_curved_quotes(traversal, span, "\u{201C}", "\u{201D}");
            }
            FormatKind::SingleQuoted => {
                return self.write_curved_quotes(traversal, span, "\u{2018}", "\u{2019}");
            }
            FormatKind::Highlight if span.id().is_some() || span.roles().is_present() => ("", ""),
            FormatKind::Highlight => ("#highlight[", "]"),
            FormatKind::Bold => ("#strong[", "]"),
            FormatKind::Italic => ("#emph[", "]"),
            FormatKind::Subscript => ("#sub[", "]"),
            FormatKind::Superscript | _ => ("#super[", "]"),
        };
        self.write_quoted_span(
            traversal,
            span.id(),
            span.roles().iter(),
            prefix,
            span.content().inlines(),
            suffix,
        )
    }

    fn write_curved_quotes(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        span: FormattedRef<'_>,
        open: &str,
        close: &str,
    ) -> Result<(), Error> {
        let state = self.write_inline_span_start(
            span.id().map(acdc_parser::ast::ElementIdRef::as_str),
            span.roles().iter(),
        );
        self.write_text_expr(open);
        self.write_inline_refs(traversal, span.content().inlines())?;
        self.write_text_expr(close);
        self.write_inline_span_end(state);
        Ok(())
    }

    fn write_inline_node_content(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        node: InlineRef<'_>,
    ) -> Result<(), Error> {
        match node.kind() {
            InlineKind::Plain(plain) => self.write_plain(plain.text()),
            InlineKind::CharacterReference(reference) => self.write_text_expr(
                &acdc_converters_core::character_reference_text(reference.kind()),
            ),
            InlineKind::Symbol(symbol) => self.write_text_expr(symbol.text()),
            InlineKind::Raw(raw) => self.write_raw(raw, raw.text_part()),
            InlineKind::Verbatim(verbatim) => self.write_text_expr(verbatim.text()),
            InlineKind::StandaloneCurvedApostrophe(_) => self.write_text_expr("\u{2019}"),
            InlineKind::LineBreak(_) => self.writer.write_raw_markup("#linebreak()"),
            InlineKind::Anchor(anchor) => self.write_inline_anchor(anchor.id()),
            InlineKind::Callout(callout) => {
                self.write_text_expr(&format!("({})", callout.number()));
            }
            InlineKind::Footnote(_)
            | InlineKind::Icon(_)
            | InlineKind::Image(_)
            | InlineKind::KeyboardShortcut(_)
            | InlineKind::Button(_)
            | InlineKind::MenuPath(_)
            | InlineKind::UrlMacro(_)
            | InlineKind::Link(_)
            | InlineKind::Mailto(_)
            | InlineKind::Autolink(_)
            | InlineKind::CrossReference(_)
            | InlineKind::Passthrough(_)
            | InlineKind::Stem(_)
            | InlineKind::IndexTerm(_) => self.write_inline_macro(traversal, node)?,
            InlineKind::Formatted(_) | _ => {
                self.warn_unsupported_parser_variant("inline node", Some(&node.location().into()));
            }
        }
        Ok(())
    }
}

fn appendix_caption<'doc>(attributes: &TraversalContext<'doc>) -> Option<&'doc str> {
    match attributes
        .get("appendix-caption")
        .and_then(|value| value.text())
    {
        Some(value) => Some(value),
        None if attributes.is_explicit("appendix-caption") => None,
        None => Some("Appendix"),
    }
}

fn part_signifier<'doc>(attributes: &TraversalContext<'doc>) -> Option<&'doc str> {
    match attributes
        .get("part-signifier")
        .and_then(|value| value.text())
    {
        Some(value) => Some(value),
        None if attributes.is_explicit("part-signifier") => None,
        None => Some("Part"),
    }
}

#[cfg(test)]
mod poster_tests {
    use acdc_converters_core::{Converter as _, Diagnostics, Options, WarningSource};

    const POSTER_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="160" height="90"><rect width="160" height="90" fill="#334155"/></svg>"##;

    /// Render `source` beside a `poster.svg` asset and return the emitted Typst.
    fn poster_typst(source: &str) -> Result<String, Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        std::fs::write(directory.path().join("poster.svg"), POSTER_SVG)?;
        let parser_options =
            || acdc_parser::Options::builder().with_safe_mode(acdc_parser::SafeMode::Unsafe);
        let parsed = acdc_parser::parse(source, &parser_options().build()?)?;
        let typst_path = directory.path().join("poster.typ");
        let converter = crate::Converter::new(
            Options::builder()
                .safe_mode(acdc_parser::SafeMode::Unsafe)
                .build(),
            parser_options(),
        )?
        .with_pdf_options(crate::PdfOptions {
            emit_typst: Some(typst_path.clone()),
            ..crate::PdfOptions::default()
        });
        let warning_source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&warning_source, &mut warnings);
        converter.render_document(
            parsed.document(),
            Some(&directory.path().join("document.adoc")),
            &mut diagnostics,
        )?;
        Ok(std::fs::read_to_string(typst_path)?)
    }

    #[test]
    fn poster_renders_the_video_metadata_with_its_own_alt_link_and_caption()
    -> Result<(), Box<dyn std::error::Error>> {
        let typst = poster_typst(
            "= Posters\n\n.Poster title\n[#clip.wide%loop,caption=\"Custom caption \",reftext=Clip,attribution=Someone,citetitle=Work,subs=normal]\nvideo::clip.mp4[poster=poster.svg,start=2,alt=opaque video extension,width=120,link=old,custom=]\n",
        )?;
        // Width carries over; the link is the video target; alt comes from the poster.
        assert!(
            typst.contains("alt: \"poster\", width: 90pt, destination: \"clip.mp4#t=2\")\n"),
            "{typst}"
        );
        // The title is the poster caption, without the video's numbered or custom label.
        assert!(
            typst.contains("#imagecaption[#\"Poster title\"]\n"),
            "{typst}"
        );
        assert!(!typst.contains("Custom caption"), "{typst}");
        assert!(!typst.contains("Figure 1."), "{typst}");
        assert!(!typst.contains("opaque video extension"), "{typst}");
        assert!(!typst.contains("\"old\""), "{typst}");
        assert!(
            typst.contains(&format!(
                "#metadata(none) <{}>\n#block(width: 100%, breakable: false)[\n#docimage(",
                crate::encode_label("clip")
            )),
            "{typst}"
        );
        Ok(())
    }

    #[test]
    fn poster_follows_the_video_alignment_roles_and_options()
    -> Result<(), Box<dyn std::error::Error>> {
        let typst = poster_typst(
            "[.left.unrelated.right]\nvideo::aligned.mp4[poster=poster.svg]\n\n[%align-to-page]\nvideo::page.mp4[poster=poster.svg]\n",
        )?;
        assert!(
            typst.contains("#align(right)[#link(\"aligned.mp4\")[#image("),
            "{typst}"
        );
        assert!(
            typst.contains("#context layout(available => move(dx: -here().position().x, block("),
            "{typst}"
        );
        assert!(
            typst.contains("clip: false)[#link(\"page.mp4\")[#image("),
            "{typst}"
        );
        Ok(())
    }
}
