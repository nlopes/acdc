//! Limit early SVG parsing to self-contained drawings with a fixed size.
//! Typst and the image resolver currently use different versions of usvg.
//! They share an XML parser, but can infer different sizes from a viewBox.
//! The renderer still has to parse the complete SVG successfully.

use quick_xml::{
    Reader,
    events::{BytesStart, Event},
};

use crate::detect;

const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_ELEMENTS: usize = 32_000;

#[derive(Default)]
pub(super) struct Drawings {
    bytes: usize,
    elements: usize,
}

impl Drawings {
    // Limit both the source data and the number of shapes across the
    // document. Even a very short SVG tag can produce a full tree node.
    pub(super) fn select(&mut self, data: &[u8]) -> bool {
        if !(8192..=1024 * 1024).contains(&data.len()) || data.len() > MAX_BYTES - self.bytes {
            return false;
        }
        let Ok(text) = std::str::from_utf8(data) else {
            return false;
        };
        if !detect::looks_like_svg(data) || text.contains("href") {
            return false;
        }
        let Some(elements) = count_elements(text, MAX_ELEMENTS - self.elements) else {
            return false;
        };
        self.bytes += data.len();
        self.elements += elements;
        true
    }
}

// Read the XML events without building a second copy of the tree. Leave
// references, style sheets, embedded images and large trees to usvg.
fn count_elements(text: &str, limit: usize) -> Option<usize> {
    let mut reader = Reader::from_str(text);
    let mut depth = 0_u32;
    let mut count = 0;
    loop {
        let event = reader.read_event().ok()?;
        let tag = match &event {
            Event::Start(tag) | Event::Empty(tag) => tag,
            Event::End(_) => {
                depth = depth.checked_sub(1)?;
                continue;
            }
            Event::Eof => return (depth == 0 && count > 0).then_some(count),
            Event::DocType(_) => return None,
            Event::Text(_)
            | Event::CData(_)
            | Event::Comment(_)
            | Event::Decl(_)
            | Event::PI(_)
            | Event::GeneralRef(_) => continue,
        };
        if count == 0 && !fixed_size(tag) {
            return None;
        }
        if count == limit
            || depth > 64
            || matches!(
                tag.local_name().as_ref(),
                "style" | "image" | "use" | "foreignObject"
            )
        {
            return None;
        }
        count += 1;
        if matches!(event, Event::Start(_)) {
            depth += 1;
        }
    }
}

fn fixed_size(tag: &BytesStart<'_>) -> bool {
    if tag.name().as_ref() != "svg" || tag.attributes_raw().len() > 4096 {
        return false;
    }
    let mut svg = false;
    let mut width = false;
    let mut height = false;
    for attr in tag.attributes() {
        let Ok(attr) = attr else {
            return false;
        };
        match attr.key.as_ref() {
            "xmlns" => svg = attr.value == "http://www.w3.org/2000/svg",
            "width" => width = absolute(&attr.value),
            "height" => height = absolute(&attr.value),
            "style" => return false,
            _ => {}
        }
    }
    svg && width && height
}

fn absolute(text: &str) -> bool {
    let text = text.trim();
    let number = ["px", "pt", "mm", "cm", "in"]
        .iter()
        .find_map(|unit| text.strip_suffix(unit))
        .unwrap_or(text);
    number.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        && number
            .parse::<f32>()
            .is_ok_and(|v| (0.01..=1_000_000.0).contains(&v))
}

#[cfg(test)]
mod tests {
    use super::{Drawings, MAX_BYTES, MAX_ELEMENTS};

    fn chart(size: &str, body: &str) -> String {
        let lines = "<rect width=\"20\" height=\"12\"/>".repeat(300);
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" {size}>{body}{lines}</svg>"#)
    }

    #[test]
    fn only_fixed_self_contained_drawings_are_prepared() {
        let size = r#"width="123.4px" height="40mm""#;
        let mut drawings = Drawings::default();
        assert!(drawings.select(chart(size, "<text>Área</text>").as_bytes()));
        for dimensions in [
            "",
            r#"width="120" viewBox="0 0 24 96""#,
            r#"width="25%" height="80""#,
            r#"width="0" height="40""#,
            r#"width="100" height="40" style="height:0""#,
            r#"width="NaN" height="40""#,
            r#"width="1e50" height="40""#,
        ] {
            assert!(
                !drawings.select(chart(dimensions, "").as_bytes()),
                "{dimensions}"
            );
        }
        for content in [
            "<g>",
            r#"<image width="10" height="10"/>"#,
            r#"<use href="remote.svg"/>"#,
            "<style>svg {width:0}</style>",
            r#"<s:style xmlns:s="http://www.w3.org/2000/svg">svg {height:0}</s:style>"#,
        ] {
            assert!(
                !drawings.select(chart(size, content).as_bytes()),
                "{content}"
            );
        }
        let deep = format!("{}{}", "<g>".repeat(65), "</g>".repeat(65));
        assert!(!drawings.select(chart(size, &deep).as_bytes()));
        let svg = chart(size, "");
        let dtd = format!("<?xml version=\"1.0\"?><!DOCTYPE svg>{svg}");
        assert!(!drawings.select(dtd.as_bytes()));
        assert!(
            !drawings.select(
                svg.replace("http://www.w3.org/2000/svg", "other")
                    .as_bytes()
            )
        );
        assert_eq!(drawings.elements, 302);
    }

    #[test]
    fn svg_limits_cover_all_the_drawings_in_the_document() {
        let data = chart(r#"width="90" height="120""#, "");
        let mut drawings = Drawings {
            bytes: MAX_BYTES - data.len(),
            ..Drawings::default()
        };
        assert!(drawings.select(data.as_bytes()));
        assert!(!drawings.select(data.as_bytes()));
        let mut drawings = Drawings {
            elements: MAX_ELEMENTS - 301,
            ..Drawings::default()
        };
        assert!(drawings.select(data.as_bytes()));
        assert!(!drawings.select(data.as_bytes()));
        assert!(!Drawings::default().select(b"<svg/>"));
    }
}
