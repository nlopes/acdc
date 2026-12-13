use std::{borrow::Cow, io::Write};

use acdc_converters_core::{TraversalContext, substitutions::effective_subs};

use acdc_parser::{
    CaptionKind, StemNotation, Substitution,
    ast::{
        AttributeValueRef, AttributesRef, BlockKind, BlockRef, ContentRef, ExampleRef, ListingRef,
        LiteralRef, StemBlockRef, TokensRef, VerseRef,
    },
};

use crate::{
    Error, HtmlVariant, HtmlVisitor, build_class, inlines::escape_pcdata, write_attribution,
    write_element_id, write_id, write_semantic_attribution,
};

fn block_class(base: &str, attributes: Option<AttributesRef<'_>>) -> String {
    let roles = match attributes.and_then(|attributes| attributes.get("role")) {
        Some(AttributeValueRef::Tokens(roles)) => Some(roles),
        _ => None,
    };
    build_class(base, roles.into_iter().flat_map(TokensRef::iter))
}

/// Write the opening `<div>` tag with optional ID and class attributes.
pub(crate) fn write_block_div_open<W: Write>(
    w: &mut W,
    attributes: Option<AttributesRef<'_>>,
    base_class: &str,
) -> Result<(), Error> {
    write!(w, "<div")?;
    write_id(
        w,
        attributes.and_then(|attributes| attributes.get("id").and_then(AttributeValueRef::as_str)),
    )?;
    let class = block_class(base_class, attributes);
    writeln!(w, " class=\"{class}\">")?;
    Ok(())
}

/// Write an opening tag with optional ID and class for semantic mode.
pub(crate) fn write_semantic_tag_open<W: Write>(
    w: &mut W,
    tag: &str,
    attributes: Option<AttributesRef<'_>>,
    base_class: &str,
) -> Result<(), Error> {
    write!(w, "<{tag}")?;
    let class = block_class(base_class, attributes);
    write!(w, " class=\"{class}\"")?;
    write_id(
        w,
        attributes.and_then(|attributes| attributes.get("id").and_then(AttributeValueRef::as_str)),
    )?;
    writeln!(w, ">")?;
    Ok(())
}

impl<'a, W: Write> HtmlVisitor<'a, '_, W> {
    fn write_example_block(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        block: ExampleRef<'a>,
    ) -> Result<(), Error> {
        let is_collapsible = block.metadata().options().contains("collapsible");

        if is_collapsible {
            return self.write_example_block_collapsible(traversal, block);
        }

        write_block_div_open(
            &mut self.writer,
            Some(block.metadata().attributes()),
            "exampleblock",
        )?;

        if block.metadata().title().is_some() {
            self.render_captioned_title_with_wrapper(
                traversal,
                block.metadata().title(),
                Some(block.metadata().attributes()),
                Some(CaptionKind::Example),
                "<div class=\"title\">",
                "</div>\n",
            )?;
        }

        writeln!(self.writer, "<div class=\"content\">")?;
        for nested_block in block.blocks() {
            traversal.visit_block(self, nested_block)?;
        }
        writeln!(self.writer, "</div>")?;
        writeln!(self.writer, "</div>")?;
        Ok(())
    }

    fn write_example_block_collapsible(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        block: ExampleRef<'a>,
    ) -> Result<(), Error> {
        let is_open = block.metadata().options().contains("open");

        write!(self.writer, "<details")?;
        write_element_id(&mut self.writer, block.metadata().id())?;
        if !block.metadata().roles().is_empty() {
            write!(
                self.writer,
                " class=\"{}\"",
                build_class("", block.metadata().roles().iter())
            )?;
        }
        if is_open {
            writeln!(self.writer, " open>")?;
        } else {
            writeln!(self.writer, ">")?;
        }

        if block.metadata().title().is_some() {
            self.render_title_content(
                traversal,
                block.metadata().title(),
                "<summary class=\"title\">",
                "</summary>\n",
            )?;
        } else {
            writeln!(self.writer, "<summary class=\"title\">Details</summary>")?;
        }

        writeln!(self.writer, "<div class=\"content\">")?;
        for nested_block in block.blocks() {
            traversal.visit_block(self, nested_block)?;
        }
        writeln!(self.writer, "</div>")?;
        writeln!(self.writer, "</details>")?;
        Ok(())
    }

    fn write_example_block_semantic(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        block: ExampleRef<'a>,
    ) -> Result<(), Error> {
        let is_collapsible = block.metadata().options().contains("collapsible");
        let is_open = block.metadata().options().contains("open");

        if is_collapsible {
            // Collapsible: <details> with no class (unless id/roles)
            write!(self.writer, "<details")?;
            if !block.metadata().roles().is_empty() {
                write!(
                    self.writer,
                    " class=\"{}\"",
                    build_class("", block.metadata().roles().iter())
                )?;
            }
            if let Some(id) = block.metadata().id() {
                crate::write_element_id(&mut self.writer, Some(id))?;
            }
            if is_open {
                writeln!(self.writer, " open>")?;
            } else {
                writeln!(self.writer, ">")?;
            }
            if block.metadata().title().is_some() {
                self.render_captioned_title_with_wrapper(
                    traversal,
                    block.metadata().title(),
                    Some(block.metadata().attributes()),
                    Some(CaptionKind::Example),
                    "<summary>",
                    "</summary>\n",
                )?;
            }
            // Collapsible content wrapper
            writeln!(self.writer, "<div class=\"content\">")?;
            for nested_block in block.blocks() {
                traversal.visit_block(self, nested_block)?;
            }
            writeln!(self.writer, "</div>")?;
            writeln!(self.writer, "</details>")?;
        } else if block.metadata().title().is_some() {
            // Titled: use figure/figcaption with inner div.example
            write_semantic_tag_open(
                &mut self.writer,
                "figure",
                Some(block.metadata().attributes()),
                "example-block",
            )?;
            self.render_captioned_title_with_wrapper(
                traversal,
                block.metadata().title(),
                Some(block.metadata().attributes()),
                Some(CaptionKind::Example),
                "<figcaption>",
                "</figcaption>\n",
            )?;
            writeln!(self.writer, "<div class=\"example\">")?;
            for nested_block in block.blocks() {
                traversal.visit_block(self, nested_block)?;
            }
            writeln!(self.writer, "</div>")?;
            writeln!(self.writer, "</figure>")?;
        } else {
            // Untitled: use div with inner div.example
            write_semantic_tag_open(
                &mut self.writer,
                "div",
                Some(block.metadata().attributes()),
                "example-block",
            )?;
            writeln!(self.writer, "<div class=\"example\">")?;
            for nested_block in block.blocks() {
                traversal.visit_block(self, nested_block)?;
            }
            writeln!(self.writer, "</div>")?;
            writeln!(self.writer, "</div>")?;
        }
        Ok(())
    }
}

impl<'a, W: Write> HtmlVisitor<'a, '_, W> {
    /// Render a delimited block to HTML.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn render_delimited_block(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        block: BlockRef<'a>,
    ) -> Result<(), Error> {
        let converter = self.converter.clone();
        let attributes = Some(block.metadata().attributes());
        let caption_kind = CaptionKind::for_block(block);
        match block.kind() {
            BlockKind::DelimitedQuote(data) => {
                if converter.variant() == HtmlVariant::Semantic {
                    let has_title = data.metadata().title().is_some();
                    if has_title {
                        write_semantic_tag_open(
                            &mut self.writer,
                            "section",
                            Some(data.metadata().attributes()),
                            "quote-block",
                        )?;
                        self.render_title_content(
                            traversal,
                            data.metadata().title(),
                            "<h6 class=\"block-title\">",
                            "</h6>\n",
                        )?;
                    } else {
                        write_semantic_tag_open(
                            &mut self.writer,
                            "div",
                            Some(data.metadata().attributes()),
                            "quote-block",
                        )?;
                    }
                    writeln!(self.writer, "<blockquote>")?;
                    for nested_block in data.blocks() {
                        traversal.visit_block(self, nested_block)?;
                    }
                    // Attribution goes inside blockquote as <footer>
                    write_semantic_attribution(
                        traversal,
                        self,
                        Some(data.metadata().attributes()),
                    )?;
                    writeln!(self.writer, "</blockquote>")?;
                    if has_title {
                        writeln!(self.writer, "</section>")?;
                    } else {
                        writeln!(self.writer, "</div>")?;
                    }
                } else {
                    let base_class = if let Some(style) = data.metadata().style() {
                        format!("{style}block")
                    } else {
                        "quoteblock".to_string()
                    };
                    write_block_div_open(
                        &mut self.writer,
                        Some(data.metadata().attributes()),
                        &base_class,
                    )?;
                    self.render_title_content(
                        traversal,
                        data.metadata().title(),
                        "<div class=\"title\">",
                        "</div>\n",
                    )?;
                    writeln!(self.writer, "<blockquote>")?;
                    for nested_block in data.blocks() {
                        traversal.visit_block(self, nested_block)?;
                    }
                    writeln!(self.writer, "</blockquote>")?;
                    write_attribution(traversal, self, Some(data.metadata().attributes()))?;
                    writeln!(self.writer, "</div>")?;
                }
            }
            BlockKind::DelimitedOpen(data) => {
                if converter.variant() == HtmlVariant::Semantic {
                    let is_abstract = data.metadata().style() == Some("abstract");
                    if is_abstract {
                        // Abstract style: render as quote-block abstract
                        let has_title = data.metadata().title().is_some();
                        if has_title {
                            let base =
                                build_class("quote-block abstract", data.metadata().roles().iter());
                            write!(self.writer, "<section class=\"{base}\"")?;
                            if let Some(id) = data.metadata().id() {
                                crate::write_element_id(&mut self.writer, Some(id))?;
                            }
                            writeln!(self.writer, ">")?;
                            self.render_captioned_title_with_wrapper(
                                traversal,
                                data.metadata().title(),
                                Some(data.metadata().attributes()),
                                caption_kind,
                                "<h6 class=\"block-title\">",
                                "</h6>\n",
                            )?;
                        } else {
                            write_semantic_tag_open(
                                &mut self.writer,
                                "div",
                                Some(data.metadata().attributes()),
                                "quote-block abstract",
                            )?;
                        }
                        writeln!(self.writer, "<blockquote>")?;
                        for nested_block in data.blocks() {
                            traversal.visit_block(self, nested_block)?;
                        }
                        writeln!(self.writer, "</blockquote>")?;
                        if has_title {
                            writeln!(self.writer, "</section>")?;
                        } else {
                            writeln!(self.writer, "</div>")?;
                        }
                    } else {
                        // Regular open block in semantic mode
                        let has_title = data.metadata().title().is_some();
                        if has_title {
                            write_semantic_tag_open(
                                &mut self.writer,
                                "section",
                                Some(data.metadata().attributes()),
                                "open-block",
                            )?;
                            self.render_captioned_title_with_wrapper(
                                traversal,
                                data.metadata().title(),
                                Some(data.metadata().attributes()),
                                caption_kind,
                                "<h6 class=\"block-title\">",
                                "</h6>\n",
                            )?;
                        } else {
                            write_semantic_tag_open(
                                &mut self.writer,
                                "div",
                                Some(data.metadata().attributes()),
                                "open-block",
                            )?;
                        }
                        writeln!(self.writer, "<div class=\"content\">")?;
                        for nested_block in data.blocks() {
                            traversal.visit_block(self, nested_block)?;
                        }
                        writeln!(self.writer, "</div>")?;
                        if has_title {
                            writeln!(self.writer, "</section>")?;
                        } else {
                            writeln!(self.writer, "</div>")?;
                        }
                    }
                } else {
                    write_block_div_open(
                        &mut self.writer,
                        Some(data.metadata().attributes()),
                        "openblock",
                    )?;
                    self.render_captioned_title_with_wrapper(
                        traversal,
                        data.metadata().title(),
                        Some(data.metadata().attributes()),
                        caption_kind,
                        "<div class=\"title\">",
                        "</div>\n",
                    )?;
                    writeln!(self.writer, "<div class=\"content\">")?;
                    for nested_block in data.blocks() {
                        traversal.visit_block(self, nested_block)?;
                    }
                    writeln!(self.writer, "</div>")?;
                    writeln!(self.writer, "</div>")?;
                }
            }
            BlockKind::DelimitedExample(data) => {
                if converter.variant() == HtmlVariant::Semantic {
                    self.write_example_block_semantic(traversal, data)?;
                } else {
                    self.write_example_block(traversal, data)?;
                }
            }
            BlockKind::DelimitedSidebar(data) => {
                self.render_sidebar_content(
                    traversal,
                    data.metadata().title(),
                    data.metadata().attributes(),
                    |visitor, traversal| traversal.visit_blocks(visitor, data.blocks()),
                )?;
            }
            // Handle tables
            BlockKind::DelimitedTable(data) => {
                let converter = self.converter.clone();
                crate::table::render_table(traversal, data, self, &converter)?;
            }
            BlockKind::DelimitedPassthrough(data) => {
                if let Some(id) = data.metadata().id() {
                    write!(self.writer, "<a")?;
                    write_element_id(&mut self.writer, Some(id))?;
                    write!(self.writer, "></a>")?;
                }
                self.visit_content(traversal, data.content())?;
            }
            BlockKind::DelimitedListing(data) => {
                self.render_listing_block(traversal, data, caption_kind)?;
            }
            BlockKind::DelimitedLiteral(data) => {
                if converter.variant() == HtmlVariant::Semantic {
                    return self.render_literal_block_semantic(traversal, data, caption_kind);
                }
                self.render_literal_block(traversal, data, caption_kind)?;
            }
            BlockKind::DelimitedStem(data) => {
                if converter.variant() == HtmlVariant::Semantic {
                    return self.render_stem_block_semantic(traversal, data);
                }
                write_block_div_open(&mut self.writer, attributes, "stemblock")?;
                self.render_title_content(
                    traversal,
                    data.metadata().title(),
                    "<div class=\"title\">",
                    "</div>\n",
                )?;
                let converter = self.converter.clone();
                render_stem_content(
                    data,
                    &mut self.writer,
                    converter.variant() == HtmlVariant::Semantic,
                    traversal,
                )?;
                writeln!(self.writer, "</div>")?;
            }
            BlockKind::DelimitedComment(_) => {}
            BlockKind::DelimitedVerse(data) => {
                if converter.variant() == HtmlVariant::Semantic {
                    return self.render_verse_block_semantic(traversal, data);
                }
                write_block_div_open(&mut self.writer, attributes, "verseblock")?;
                self.render_title_content(
                    traversal,
                    data.metadata().title(),
                    "<div class=\"title\">",
                    "</div>\n",
                )?;
                write!(self.writer, "<pre class=\"content\">")?;
                self.visit_content(traversal, data.content())?;
                writeln!(self.writer, "</pre>")?;
                write_attribution(traversal, self, attributes)?;
                writeln!(self.writer, "</div>")?;
            }
            BlockKind::TableOfContents(_)
            | BlockKind::Admonition(_)
            | BlockKind::DiscreteHeading(_)
            | BlockKind::DocumentAttribute(_)
            | BlockKind::ThematicBreak(_)
            | BlockKind::PageBreak(_)
            | BlockKind::UnorderedList(_)
            | BlockKind::OrderedList(_)
            | BlockKind::CalloutList(_)
            | BlockKind::DescriptionList(_)
            | BlockKind::Section(_)
            | BlockKind::Paragraph(_)
            | BlockKind::Image(_)
            | BlockKind::Audio(_)
            | BlockKind::Video(_)
            | BlockKind::Comment(_) => {
                return Err(unsupported_delimited_block(block));
            }
            BlockKind::Extension(_) | _ => return Err(unsupported_delimited_block(block)),
        }
        Ok(())
    }
}

impl<'a, W: Write> HtmlVisitor<'a, '_, W> {
    fn render_listing_code(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        content: ContentRef<'_>,
        attributes: Option<AttributesRef<'_>>,
    ) -> Result<(), Error> {
        let source_indent =
            crate::source_indent::resolve(attributes, traversal, &mut self.diagnostics);
        let subs = effective_subs(
            match attributes.and_then(|attributes| attributes.get("subs")) {
                Some(AttributeValueRef::Substitutions(spec)) => Some(spec),
                _ => None,
            },
            true,
        );

        crate::render_pre_code(traversal, content, attributes, self, &subs, source_indent)
    }

    fn render_listing_block(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        data: ListingRef<'_>,
        caption_kind: Option<CaptionKind>,
    ) -> Result<(), Error> {
        let content = data.content();
        let title = data.metadata().title();
        let attributes = Some(data.metadata().attributes());

        let converter = self.converter.clone();
        if converter.variant() == HtmlVariant::Semantic {
            return self.render_listing_block_semantic(traversal, data, caption_kind);
        }

        write_block_div_open(&mut self.writer, attributes, "listingblock")?;

        self.render_captioned_title_with_wrapper(
            traversal,
            title,
            attributes,
            caption_kind,
            "<div class=\"title\">",
            "</div>\n",
        )?;

        writeln!(self.writer, "<div class=\"content\">")?;
        self.render_listing_code(traversal, content, attributes)?;
        writeln!(self.writer, "</div>")?;
        writeln!(self.writer, "</div>")?;
        Ok(())
    }

    fn render_listing_block_semantic(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        data: ListingRef<'_>,
        caption_kind: Option<CaptionKind>,
    ) -> Result<(), Error> {
        let content = data.content();
        let title = data.metadata().title();
        let attributes = Some(data.metadata().attributes());

        if title.is_some() {
            // Titled: use figure/figcaption
            write_semantic_tag_open(&mut self.writer, "figure", attributes, "listing-block")?;
            self.render_captioned_title_with_wrapper(
                traversal,
                title,
                attributes,
                caption_kind,
                "<figcaption>",
                "</figcaption>\n",
            )?;
            self.render_listing_code(traversal, content, attributes)?;
            writeln!(self.writer, "</figure>")?;
        } else {
            // Untitled: use div
            write_semantic_tag_open(&mut self.writer, "div", attributes, "listing-block")?;
            self.render_listing_code(traversal, content, attributes)?;
            writeln!(self.writer, "</div>")?;
        }
        Ok(())
    }

    pub(crate) fn render_sidebar_content(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        title: Option<ContentRef<'_>>,
        attributes: AttributesRef<'_>,
        body: impl FnOnce(&mut Self, &mut TraversalContext<'a>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        if self.converter.variant() == HtmlVariant::Semantic {
            write_semantic_tag_open(&mut self.writer, "aside", Some(attributes), "sidebar")?;
            self.render_title_content(traversal, title, "<h6 class=\"block-title\">", "</h6>\n")?;
            body(self, traversal)?;
            writeln!(self.writer, "</aside>")?;
        } else {
            write_block_div_open(&mut self.writer, Some(attributes), "sidebarblock")?;
            writeln!(self.writer, "<div class=\"content\">")?;
            self.render_title_content(traversal, title, "<div class=\"title\">", "</div>\n")?;
            body(self, traversal)?;
            writeln!(self.writer, "</div>")?;
            writeln!(self.writer, "</div>")?;
        }
        Ok(())
    }

    fn render_literal_block(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        data: LiteralRef<'_>,
        caption_kind: Option<CaptionKind>,
    ) -> Result<(), Error> {
        let content = data.content();
        let title = data.metadata().title();
        let attributes = Some(data.metadata().attributes());

        let base_class = if let Some(style) = attributes
            .and_then(|attributes| attributes.get("style").and_then(AttributeValueRef::as_str))
            && style != "source"
        {
            format!("{style}block")
        } else {
            "literalblock".to_string()
        };
        write_block_div_open(&mut self.writer, attributes, &base_class)?;
        self.render_captioned_title_with_wrapper(
            traversal,
            title,
            attributes,
            caption_kind,
            "<div class=\"title\">",
            "</div>\n",
        )?;
        writeln!(self.writer, "<div class=\"content\">")?;
        write!(self.writer, "<pre>")?;
        self.visit_indented_inlines(traversal, content, attributes)?;
        writeln!(self.writer, "</pre>")?;
        writeln!(self.writer, "</div>")?;
        writeln!(self.writer, "</div>")?;
        Ok(())
    }
}

fn unsupported_delimited_block(block: BlockRef<'_>) -> Error {
    std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        format!("Unsupported delimited block type: {:?}", block.kind()),
    )
    .into()
}

fn render_stem_content<W: Write + ?Sized>(
    stem: StemBlockRef<'_>,
    w: &mut W,
    semantic: bool,
    attributes: &TraversalContext<'_>,
) -> Result<(), Error> {
    let forced = if semantic {
        attributes
            .get("html5s-force-stem-type")
            .and_then(|value| value.text())
            .and_then(|value| value.parse::<StemNotation>().ok())
    } else {
        None
    };
    let notation = forced.unwrap_or_else(|| stem.notation());
    let content = stem_html(stem);
    writeln!(w, "<div class=\"content\">")?;
    match notation {
        StemNotation::Latexmath => {
            write!(w, "\\[{content}\\]")?;
        }
        StemNotation::Asciimath => {
            write!(w, "\\${content}\\$")?;
        }
    }
    writeln!(w, "</div>")?;
    Ok(())
}

/// Render stem content in semantic mode with `<div class="math" data-lang="...">`.
fn render_stem_content_semantic<W: Write + ?Sized>(
    stem: StemBlockRef<'_>,
    w: &mut W,
    attributes: &TraversalContext<'_>,
) -> Result<(), Error> {
    let forced = attributes
        .get("html5s-force-stem-type")
        .and_then(|value| value.text())
        .and_then(|value| value.parse::<StemNotation>().ok());
    let notation = forced.unwrap_or_else(|| stem.notation());
    let content = stem_html(stem);
    let data_lang = match notation {
        StemNotation::Latexmath => "tex",
        StemNotation::Asciimath => "asciimath",
    };
    write!(w, "<div class=\"math\" data-lang=\"{data_lang}\">")?;
    match notation {
        StemNotation::Latexmath => {
            write!(w, "\\[{content}\\]")?;
        }
        StemNotation::Asciimath => {
            write!(w, "\\${content}\\$")?;
        }
    }
    writeln!(w, "</div>")?;
    Ok(())
}

fn stem_html(stem: StemBlockRef<'_>) -> Cow<'_, str> {
    let special_chars = match stem.metadata().attributes().get("subs") {
        Some(AttributeValueRef::Substitutions(spec)) => spec
            .resolve(&[Substitution::SpecialChars])
            .contains(&Substitution::SpecialChars),
        _ => true,
    };
    if special_chars {
        Cow::Owned(escape_pcdata(stem.text()))
    } else {
        Cow::Borrowed(stem.text())
    }
}

impl<'a, W: Write> HtmlVisitor<'a, '_, W> {
    fn render_literal_block_semantic(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        data: LiteralRef<'_>,
        caption_kind: Option<CaptionKind>,
    ) -> Result<(), Error> {
        let attributes = Some(data.metadata().attributes());
        let has_title = data.metadata().title().is_some();
        if has_title {
            write_semantic_tag_open(&mut self.writer, "section", attributes, "literal-block")?;
            self.render_captioned_title_with_wrapper(
                traversal,
                data.metadata().title(),
                attributes,
                caption_kind,
                "<h6 class=\"block-title\">",
                "</h6>\n",
            )?;
        } else {
            write_semantic_tag_open(&mut self.writer, "div", attributes, "literal-block")?;
        }
        write!(self.writer, "<pre>")?;
        self.visit_indented_inlines(traversal, data.content(), attributes)?;
        writeln!(self.writer, "</pre>")?;
        if has_title {
            writeln!(self.writer, "</section>")?;
        } else {
            writeln!(self.writer, "</div>")?;
        }

        Ok(())
    }

    fn render_stem_block_semantic(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        data: StemBlockRef<'_>,
    ) -> Result<(), Error> {
        let attributes = Some(data.metadata().attributes());
        let has_title = data.metadata().title().is_some();
        if has_title {
            write_semantic_tag_open(&mut self.writer, "figure", attributes, "stem-block")?;
            self.render_title_content(
                traversal,
                data.metadata().title(),
                "<figcaption>",
                "</figcaption>\n",
            )?;
        } else {
            write_semantic_tag_open(&mut self.writer, "div", attributes, "stem-block")?;
        }
        render_stem_content_semantic(data, &mut self.writer, traversal)?;
        if has_title {
            writeln!(self.writer, "</figure>")?;
        } else {
            writeln!(self.writer, "</div>")?;
        }

        Ok(())
    }

    fn render_verse_block_semantic(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        block: VerseRef<'_>,
    ) -> Result<(), Error> {
        let title = block.metadata().title();
        let attributes = Some(block.metadata().attributes());
        let has_title = title.is_some();
        let has_attribution = block.attribution().is_some() || block.citetitle().is_some();

        if has_title {
            write_semantic_tag_open(&mut self.writer, "section", attributes, "verse-block")?;
            self.render_title_content(traversal, title, "<h6 class=\"block-title\">", "</h6>\n")?;
        } else {
            write_semantic_tag_open(&mut self.writer, "div", attributes, "verse-block")?;
        }

        if has_attribution {
            writeln!(self.writer, "<blockquote class=\"verse\">")?;
            write!(self.writer, "<pre class=\"verse\">")?;
            self.visit_content(traversal, block.content())?;
            writeln!(self.writer, "</pre>")?;
            write_semantic_attribution(traversal, self, attributes)?;
            writeln!(self.writer, "</blockquote>")?;
        } else {
            write!(self.writer, "<pre class=\"verse\">")?;
            self.visit_content(traversal, block.content())?;
            writeln!(self.writer, "</pre>")?;
        }

        if has_title {
            writeln!(self.writer, "</section>")?;
        } else {
            writeln!(self.writer, "</div>")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Converter, RenderOptions,
        test_support::{TestError, parse},
    };

    use std::{cell::Cell, rc::Rc};

    use acdc_converters_core::{Diagnostics, Doctype, Options, WarningSource};
    use acdc_parser::{DocumentAttributes, SafeMode, ast::BlockRef};

    fn create_test_converter() -> Rc<Converter<'static>> {
        let options = Options::builder()
            .doctype(Doctype::Article)
            .safe_mode(SafeMode::Unsafe)
            .build();
        let document_attributes = DocumentAttributes::default();
        Rc::new(Converter {
            options,
            parser_options: acdc_parser::Options::builder()
                .build_with_document_attributes(document_attributes),
            toc_entries: Vec::new(),
            references: None,
            xref_guard: acdc_converters_core::xref::XrefGuard::default(),
            example_counter: Rc::new(Cell::new(0)),
            table_counter: Rc::new(Cell::new(0)),
            figure_counter: Rc::new(Cell::new(0)),
            listing_counter: Rc::new(Cell::new(0)),
            index_term_counter: Rc::new(Cell::new(0)),
            index_catalog_counter: Rc::new(Cell::new(0)),
            index_entries: Rc::new(std::cell::RefCell::new(Vec::new())),
            generate_index: false,
            extension_script_hashes: Vec::new(),
            selected_extensions: None,
            render_session: None,
            variant: crate::HtmlVariant::Standard,
            #[cfg(feature = "highlighting")]
            highlight_settings: std::cell::OnceCell::new(),
        })
    }

    fn render_block(
        converter: &Rc<Converter<'static>>,
        block: BlockRef<'_>,
    ) -> Result<String, TestError> {
        let mut warnings = Vec::new();
        let source = WarningSource::new("html");
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);
        let attribute_header =
            acdc_converters_core::Converter::document_attributes(converter.as_ref()).clone();
        let mut traversal = TraversalContext::new(&attribute_header);
        let mut visitor = HtmlVisitor::new(
            Vec::new(),
            Rc::clone(converter),
            RenderOptions::default(),
            diagnostics.reborrow(),
        );
        traversal.visit_block(&mut visitor, block)?;
        Ok(String::from_utf8(visitor.into_writer())?)
    }

    /// Render the only block of `source` with a fresh converter.
    fn render(source: &str) -> Result<String, TestError> {
        let parsed = parse(source)?;
        let block = parsed
            .document()
            .blocks()
            .next()
            .ok_or("expected a block")?;
        render_block(&create_test_converter(), block)
    }

    #[test]
    fn test_listing_block_renders_as_listingblock() -> Result<(), TestError> {
        let html = render("----\ncode here\n----\n")?;
        assert!(
            html.contains("<div class=\"listingblock\">"),
            "Expected listing block to render with 'listingblock' class, got: {html}",
        );
        Ok(())
    }

    #[test]
    fn test_literal_block_renders_as_literalblock() -> Result<(), TestError> {
        let html = render("....\nliteral text\n....\n")?;
        assert!(
            html.contains("<div class=\"literalblock\">"),
            "Expected literal block to render with 'literalblock' class, got: {html}",
        );
        Ok(())
    }

    #[test]
    fn test_listing_block_with_source_style_and_language() -> Result<(), TestError> {
        let html = render("[source,bash]\n----\ncode here\n----\n")?;
        assert!(
            html.contains("<div class=\"listingblock\">"),
            "Expected listing block to always use 'listingblock' class, got: {html}",
        );
        assert!(
            html.contains("<pre class=\"highlight\">"),
            "Expected source block to have 'highlight' class on pre tag, got: {html}",
        );
        assert!(
            html.contains("<code class=\"language-bash\" data-lang=\"bash\">"),
            "Expected source block to have language attributes, got: {html}",
        );
        Ok(())
    }

    #[test]
    fn test_literal_block_with_style_attribute() -> Result<(), TestError> {
        let html = render("[verse]\n....\nliteral text\n....\n")?;
        assert!(
            html.contains("<div class=\"verseblock\">"),
            "Expected literal block with style to render with custom class, got: {html}",
        );
        assert!(
            !html.contains("<div class=\"literalblock\">"),
            "Literal block with style should not have default 'literalblock' class"
        );
        Ok(())
    }

    #[test]
    fn test_listing_block_without_listing_caption_renders_title_without_number()
    -> Result<(), TestError> {
        let parsed = parse(".My Code Example\n----\ncode here\n----\n")?;
        let block = parsed
            .document()
            .blocks()
            .next()
            .ok_or("expected a block")?;
        let converter = create_test_converter();
        let html = render_block(&converter, block)?;

        assert!(
            html.contains("<div class=\"title\">My Code Example</div>"),
            "Expected title without numbering when listing-caption is not set, got: {html}",
        );
        assert!(
            !html.contains("Listing 1"),
            "Should not contain numbering when listing-caption is not set, got: {html}",
        );
        assert_eq!(
            converter.listing_counter.get(),
            0,
            "Counter should not be incremented when listing-caption is not set"
        );
        Ok(())
    }

    #[test]
    fn test_listing_block_with_listing_caption_renders_title_with_number() -> Result<(), TestError>
    {
        let parsed = parse(
            ":listing-caption: Listing\n\n.First Example\n----\ncode 1\n----\n\n\
             .Second Example\n----\ncode 2\n----\n",
        )?;
        let mut blocks = parsed
            .document()
            .blocks()
            .filter(|block| matches!(block.kind(), BlockKind::DelimitedListing(_)));
        let converter = create_test_converter();

        let html1 = render_block(&converter, blocks.next().ok_or("first listing")?)?;
        assert!(
            html1.contains("<div class=\"title\">Listing 1. First Example</div>"),
            "Expected numbered title for first listing block, got: {html1}",
        );

        let html2 = render_block(&converter, blocks.next().ok_or("second listing")?)?;
        assert!(
            html2.contains("<div class=\"title\">Listing 2. Second Example</div>"),
            "Expected numbered title for second listing block, got: {html2}",
        );
        assert_eq!(
            converter.listing_counter.get(),
            0,
            "The parser numbers titled listings, so the fallback counter stays unused"
        );
        Ok(())
    }

    #[test]
    fn test_listing_block_with_id_and_role() -> Result<(), TestError> {
        let html = render("[#my-listing-id.highlight.special]\n----\ncode here\n----\n")?;
        assert!(
            html.contains("<div id=\"my-listing-id\" class=\"listingblock highlight special\">"),
            "Expected listing block with ID and roles, got: {html}",
        );
        Ok(())
    }

    #[test]
    fn test_example_block_with_id_and_role() -> Result<(), TestError> {
        let html = render("[#example-id.special]\n====\n====\n")?;
        assert!(
            html.contains("<div id=\"example-id\" class=\"exampleblock special\">"),
            "Expected example block with ID and role, got: {html}",
        );
        Ok(())
    }

    #[test]
    fn test_quote_block_with_id_and_role() -> Result<(), TestError> {
        let html = render("[#quote-id.highlight]\n____\n____\n")?;
        assert!(
            html.contains("<div id=\"quote-id\" class=\"quoteblock highlight\">"),
            "Expected quote block with ID and role, got: {html}",
        );
        Ok(())
    }

    #[test]
    fn test_sidebar_block_with_id_and_role() -> Result<(), TestError> {
        let html = render("[#sidebar-id.sidebar-role]\n****\n****\n")?;
        assert!(
            html.contains("<div id=\"sidebar-id\" class=\"sidebarblock sidebar-role\">"),
            "Expected sidebar block with ID and role, got: {html}",
        );
        Ok(())
    }

    #[test]
    fn test_open_block_with_id_and_role() -> Result<(), TestError> {
        let html = render("[#open-id.open-role]\n--\n--\n")?;
        assert!(
            html.contains("<div id=\"open-id\" class=\"openblock open-role\">"),
            "Expected open block with ID and role, got: {html}",
        );
        Ok(())
    }

    #[test]
    fn test_example_block_collapsible() -> Result<(), TestError> {
        let html = render(".Click to expand\n[%collapsible]\n====\n====\n")?;
        assert!(
            html.contains("<details>"),
            "Collapsible block should render as <details>, got: {html}",
        );
        assert!(
            html.contains("<summary class=\"title\">"),
            "Collapsible block should have <summary class=\"title\">, got: {html}",
        );
        assert!(
            !html.contains("<div class=\"exampleblock\">"),
            "Collapsible block should not have exampleblock div, got: {html}",
        );
        assert!(
            html.contains("</details>"),
            "Collapsible block should close with </details>, got: {html}",
        );
        Ok(())
    }

    #[test]
    fn test_example_block_collapsible_open() -> Result<(), TestError> {
        let html = render(".Initially open\n[%collapsible%open]\n====\n====\n")?;
        assert!(
            html.contains("<details open>"),
            "Collapsible open block should have open attribute, got: {html}",
        );
        Ok(())
    }

    #[test]
    fn test_example_block_collapsible_without_title() -> Result<(), TestError> {
        let html = render("[%collapsible]\n====\n====\n")?;
        assert!(
            html.contains("<summary class=\"title\">Details</summary>"),
            "Collapsible block without title should use 'Details' as default summary, got: {html}",
        );
        Ok(())
    }

    #[test]
    fn test_block_with_anchor_fallback() -> Result<(), TestError> {
        let parsed = parse("[[anchor-fallback]]\n[.my-role]\n----\ncode\n----\n")?;
        let block = parsed
            .document()
            .blocks()
            .next()
            .ok_or("expected a block")?;
        assert_eq!(
            block
                .metadata()
                .primary_anchor()
                .map(acdc_parser::ast::AnchorRef::id),
            Some("anchor-fallback")
        );
        let html = render_block(&create_test_converter(), block)?;
        assert!(
            html.contains("<div id=\"anchor-fallback\" class=\"listingblock my-role\">"),
            "Expected listing block with anchor fallback ID, got: {html}",
        );
        Ok(())
    }
}
