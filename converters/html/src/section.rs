use std::io::Write;

use acdc_converters_core::{
    TraversalContext,
    section::{
        appendix_number_prefix, book_chapter_signifier, effective_section_level,
        part_number_prefix, section_number_prefix,
    },
};
use acdc_parser::{
    SectionKind,
    ast::{DiscreteHeadingRef, SectionRef},
};

use crate::{Error, HtmlVariant, HtmlVisitor, build_class};

impl<'a, W: Write> HtmlVisitor<'a, '_, W> {
    /// Render the section and its authored content, then any opted-in catalog.
    pub(crate) fn render_section(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        section: SectionRef<'a>,
    ) -> Result<(), Error> {
        self.render_section_header(traversal, section)?;
        self.render_section_body(traversal, section)?;
        self.render_section_footer(section)?;
        Ok(())
    }

    /// Render a section's blocks, then the generated catalog of an index section.
    pub(crate) fn render_section_body(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        section: SectionRef<'a>,
    ) -> Result<(), Error> {
        let render_catalog =
            section.kind() == SectionKind::Index && self.converter.generate_index();
        // Keep authored content before the generated catalog.
        for nested_block in section.blocks() {
            traversal.visit_block(self, nested_block)?;
        }
        if render_catalog {
            crate::index::render(self)?;
        }
        Ok(())
    }

    /// Render the section header (opening tags and title)
    ///
    /// Call this before walking the section's nested blocks.
    fn render_section_header(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        section: SectionRef<'_>,
    ) -> Result<(), Error> {
        let converter = self.converter.clone();
        // A heading without an ID (`sectids` unset) gets no `id` attribute.
        let id = section.effective_id();
        let effective_level = effective_section_level(section.level(), section.kind());

        let is_appendix = section.kind() == SectionKind::Appendix;
        let is_part = section.level() == 0 && section.kind() == SectionKind::Normal;
        let heading_level = effective_level + 1; // Level 1 = h2

        let prefix = if is_part {
            // Parts (level 0) in book doctype: standalone h1 with class="sect0", no wrapper div
            let class = build_class("sect0", section.metadata().roles().iter());
            write!(self.writer, "<h{heading_level}")?;
            crate::write_id(&mut self.writer, id.as_deref())?;
            write!(self.writer, " class=\"{class}\">")?;

            section.number().map(|number| {
                part_number_prefix(number, string_attribute(traversal, "part-signifier"))
            })
        } else {
            if converter.variant() == HtmlVariant::Semantic {
                let class = build_class(
                    &format!("doc-section level-{effective_level}"),
                    section.metadata().roles().iter(),
                );
                writeln!(self.writer, "<section class=\"{class}\">")?;
            } else {
                let class = build_class(
                    &format!("sect{effective_level}"),
                    section.metadata().roles().iter(),
                );
                writeln!(self.writer, "<div class=\"{class}\">")?;
            }
            write!(self.writer, "<h{heading_level}")?;
            crate::write_id(&mut self.writer, id.as_deref())?;
            write!(self.writer, ">")?;

            section.number().map(|number| {
                if is_appendix {
                    appendix_number_prefix(number, string_attribute(traversal, "appendix-caption"))
                } else {
                    let signifier = (section.level() == 1 && section.kind() == SectionKind::Normal)
                        .then(|| book_chapter_signifier(traversal, None))
                        .flatten();
                    section_number_prefix(number, signifier)
                }
            })
        };

        let anchor = anchor_placement(traversal, converter.variant())
            .zip(id.as_deref().filter(|id| !id.is_empty()));
        if let Some((AnchorPlacement::BeforeTitle, id)) = anchor {
            write_section_anchor(&mut self.writer, id, converter.variant())?;
        }
        if let Some(prefix) = prefix {
            write!(self.writer, "{}", crate::inlines::escape_pcdata(&prefix))?;
        }
        self.visit_title(traversal, section.title())?;
        if let Some((AnchorPlacement::AfterTitle, id)) = anchor {
            write_section_anchor(&mut self.writer, id, converter.variant())?;
        }
        writeln!(self.writer, "</h{heading_level}>")?;

        // sect1 (or appendix demoted to sect1) gets a sectionbody wrapper in standard mode
        if converter.variant() == HtmlVariant::Standard && effective_level == 1 {
            writeln!(self.writer, "<div class=\"sectionbody\">")?;
        }
        Ok(())
    }

    /// Render the section footer (closing tags)
    ///
    /// Call this after walking the section's nested blocks.
    fn render_section_footer(&mut self, section: SectionRef<'_>) -> Result<(), Error> {
        let converter = self.converter.clone();
        let effective_level = effective_section_level(section.level(), section.kind());
        let is_part = section.level() == 0 && section.kind() == SectionKind::Normal;

        // Normal level-0 parts have no wrapper element to close.
        if is_part {
            return Ok(());
        }

        if converter.variant() == HtmlVariant::Semantic {
            writeln!(self.writer, "</section>")?;
        } else {
            // sect1 (or appendix demoted to sect1) has a sectionbody wrapper to close
            if effective_level == 1 {
                writeln!(self.writer, "</div>")?; // Close sectionbody
            }
            writeln!(self.writer, "</div>")?; // Close sectN
        }
        Ok(())
    }
}

fn string_attribute<'a>(attributes: &'a TraversalContext<'_>, name: &str) -> Option<&'a str> {
    attributes.get(name).and_then(|value| value.text())
}

/// Where `sectanchors` puts a section heading's self-link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AnchorPlacement {
    BeforeTitle,
    AfterTitle,
}

/// The `sectanchors` placement at this position, if set. `sectanchors=after` moves the link after
/// the title, as in asciidoctor; `html5s` always puts it first.
fn anchor_placement(
    attributes: &TraversalContext<'_>,
    variant: HtmlVariant,
) -> Option<AnchorPlacement> {
    let value = attributes.get("sectanchors")?;
    match variant {
        HtmlVariant::Standard if value.as_str() == Some("after") => {
            Some(AnchorPlacement::AfterTitle)
        }
        HtmlVariant::Standard | HtmlVariant::Semantic => Some(AnchorPlacement::BeforeTitle),
    }
}

/// Write the empty self-link `sectanchors` adds to a section heading.
fn write_section_anchor(
    writer: &mut impl Write,
    id: &str,
    variant: HtmlVariant,
) -> std::io::Result<()> {
    // asciidoctor-html5s hides the link from assistive technology.
    let hidden = match variant {
        HtmlVariant::Standard => "",
        HtmlVariant::Semantic => " aria-hidden=\"true\"",
    };
    let id = crate::inlines::escape_attribute(id);
    write!(writer, "<a class=\"anchor\" href=\"#{id}\"{hidden}></a>")
}

pub(crate) fn visit_discrete_header<'a, W: Write>(
    traversal: &mut TraversalContext<'a>,
    header: DiscreteHeadingRef<'_>,
    visitor: &mut HtmlVisitor<'a, '_, W>,
) -> Result<(), Error> {
    // A heading without an ID (`sectids` unset) gets no `id` attribute.
    let id = header.effective_id();
    let level = header.level() + 1; // Level 1 = h2

    // asciidoctor emits a `class` only when the discreteness came from the
    // `discrete`/`float` block style (`[discrete]` → `class="discrete"`, plus any
    // roles). The bare positional form (`[#id,discrete]`) renders no class at all.
    let class = match header.metadata().style() {
        Some(style @ ("discrete" | "float")) => {
            Some(build_class(style, header.metadata().roles().iter()))
        }
        _ => None,
    };

    let mut w = visitor.writer_mut();
    write!(w, "<h{level}")?;
    crate::write_id(w, id.as_deref())?;
    if let Some(class) = class {
        write!(w, " class=\"{class}\"")?;
    }
    write!(w, ">")?;
    let _ = w;
    visitor.visit_title(traversal, header.title())?;
    w = visitor.writer_mut();
    writeln!(w, "</h{level}>")?;
    Ok(())
}
