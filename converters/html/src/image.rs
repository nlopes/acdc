use std::{io::Write, string::ToString};

use acdc_converters_core::{TraversalContext, media::resolve_target};
use acdc_parser::{
    CaptionKind,
    ast::{AttributeValueRef, AttributesRef, ImageRef, TokensRef},
};

use crate::{
    Error, HtmlVariant, HtmlVisitor, image_helpers::attribute_scalar, inlines::escape_attribute,
};

impl<'a, W: Write> HtmlVisitor<'a, '_, W> {
    pub(crate) fn render_image(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        img: ImageRef<'_>,
    ) -> Result<(), Error> {
        let converter = self.converter.clone();
        if converter.variant() == HtmlVariant::Semantic {
            return self.render_image_semantic(traversal, img);
        }

        // Build class list: imageblock + alignment + float + roles
        let mut classes = vec!["imageblock".to_string()];

        // align=left|center|right → text-left|text-center|text-right
        if let Some(align) = img
            .metadata()
            .attributes()
            .get("align")
            .and_then(AttributeValueRef::as_str)
        {
            classes.push(format!("text-{align}"));
        }

        // float=left|right → left|right
        if let Some(float) = img
            .metadata()
            .attributes()
            .get("float")
            .and_then(AttributeValueRef::as_str)
        {
            classes.push(float.to_owned());
        }

        // roles → added as classes
        for role in img.metadata().roles().iter() {
            classes.push(role.to_string());
        }

        write!(self.writer, "<div")?;
        crate::write_element_id(&mut self.writer, img.metadata().id())?;
        write!(
            self.writer,
            " class=\"{}\">",
            crate::inlines::escape_attribute_preserving_references(&classes.join(" "))
        )?;
        write!(self.writer, "<div class=\"content\">")?;
        // Get alt text from attribute or generate from filename

        // Wrap in link if link attribute exists
        let link = img
            .metadata()
            .attributes()
            .get("link")
            .and_then(attribute_scalar);
        let image = img;
        let link_controls = image_link_control_attributes(
            image.metadata().attributes(),
            image.metadata().options(),
        );
        if let Some(link) = link {
            write!(
                self.writer,
                "<a class=\"image\" href=\"{}\"{link_controls}>",
                escape_attribute(link),
            )?;
        }

        let markup = self.image_markup(
            traversal,
            image.source(),
            image.metadata().attributes(),
            image.metadata().options(),
            image.alt(),
            None,
        )?;
        write!(self.writer, "{markup}")?;

        if link.is_some() {
            write!(self.writer, "</a>")?;
        }
        write!(self.writer, "</div>")?; // close content

        // Render title with figure caption if title exists
        // Caption can be disabled with :figure-caption!:
        if img.metadata().title().is_some() {
            self.render_captioned_title_with_wrapper(
                traversal,
                img.metadata().title(),
                Some(image.metadata().attributes()),
                Some(CaptionKind::Figure),
                "<div class=\"title\">",
                "</div>",
            )?;
        }

        write!(self.writer, "</div>")?; // close imageblock
        Ok(())
    }

    fn render_image_semantic(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        img: ImageRef<'_>,
    ) -> Result<(), Error> {
        let metadata = img.metadata();
        let has_title = metadata.title().is_some();
        let attributes = metadata.attributes();

        // Build class and style for wrapper
        let mut classes = vec!["image-block".to_string()];
        for role in metadata.roles().iter() {
            classes.push(role.to_string());
        }

        let mut styles = Vec::new();
        if let Some(align) = attributes.get("align").and_then(AttributeValueRef::as_str) {
            styles.push(format!("text-align: {align}"));
        }
        if let Some(float) = attributes.get("float").and_then(AttributeValueRef::as_str) {
            styles.push(format!("float: {float}"));
        }

        // Wrapper: figure for titled, div for untitled
        let tag = if has_title { "figure" } else { "div" };
        write!(
            self.writer,
            "<{tag} class=\"{}\"",
            crate::inlines::escape_attribute_preserving_references(&classes.join(" "))
        )?;
        crate::write_element_id(&mut self.writer, metadata.id())?;
        if !styles.is_empty() {
            write!(
                self.writer,
                " style=\"{}\"",
                escape_attribute(&styles.join("; "))
            )?;
        }
        writeln!(self.writer, ">")?;

        let source = escape_attribute(&resolve_target(&img.source().to_string(), traversal));

        // Check for link=self, link=none, or html5s-image-default-link=self
        let link = attributes.get("link").and_then(attribute_scalar);
        let image = img;
        let link_controls = image_link_control_attributes(attributes, metadata.options());
        let link_str = link.as_ref().map(ToString::to_string);
        let is_link_none = link_str.as_deref() == Some("none");
        let is_link_self = link_str.as_deref() == Some("self");

        let use_self_link = is_link_self
            || (!is_link_none
                && link.is_none()
                && traversal
                    .get("html5s-image-default-link")
                    .and_then(|value| value.text())
                    == Some("self"));

        // Check if default-link=self but explicit link=none should suppress
        let suppress_default_self = is_link_none
            && traversal
                .get("html5s-image-default-link")
                .and_then(|value| value.text())
                == Some("self");

        if use_self_link && !suppress_default_self {
            let label = traversal
                .get("html5s-image-self-link-label")
                .and_then(|value| value.text())
                .map_or_else(
                    || "Open the image in full size".to_string(),
                    escape_attribute,
                );
            write!(
                self.writer,
                "<a class=\"image bare\" href=\"{source}\"{link_controls} title=\"{label}\" aria-label=\"{label}\">",
            )?;
        } else if !is_link_none
            && !is_link_self
            && let Some(ref link_str) = link_str
        {
            write!(
                self.writer,
                "<a class=\"image\" href=\"{}\"{link_controls}>",
                escape_attribute(link_str),
            )?;
        }

        let markup = self.image_markup(
            traversal,
            image.source(),
            attributes,
            metadata.options(),
            image.alt(),
            None,
        )?;
        write!(self.writer, "{markup}")?;

        // Close link tag if we opened one
        let has_link = (use_self_link && !suppress_default_self)
            || (!is_link_none && !is_link_self && link_str.is_some());
        if has_link {
            write!(self.writer, "</a>")?;
        }

        if has_title {
            self.render_captioned_title_with_wrapper(
                traversal,
                metadata.title(),
                Some(attributes),
                Some(CaptionKind::Figure),
                "<figcaption>",
                "</figcaption>\n",
            )?;
        }

        writeln!(self.writer, "</{tag}>")?;
        Ok(())
    }
}

pub(crate) fn image_link_control_attributes(
    attributes: AttributesRef<'_>,
    options: TokensRef<'_>,
) -> String {
    let window = attributes
        .get("window")
        .and_then(|value| {
            if let AttributeValueRef::Text(text) = value {
                Some(text)
            } else {
                None
            }
        })
        .filter(|window| !window.is_empty());
    let nofollow = options.contains("nofollow");
    let noopener = window.is_some_and(|window| window == "_blank" || options.contains("noopener"));

    let mut attributes = window.map_or_else(String::new, |window| {
        format!(" target=\"{}\"", escape_attribute(window))
    });
    match (nofollow, noopener) {
        (true, true) => attributes.push_str(" rel=\"nofollow noopener\""),
        (true, false) => attributes.push_str(" rel=\"nofollow\""),
        (false, true) => attributes.push_str(" rel=\"noopener\""),
        (false, false) => {}
    }
    attributes
}
