//! Generates the document preamble: the `#set`/`#show`/`#let` rules that encode
//! the theme's design tokens.

use std::fmt::Write as _;

use acdc_pdf_theme::{
    CaptionAlignment, CaptionFontStyle, EMOJI_FONT_FAMILY, FontStack, Footer, Header,
    HeaderAlignment, PageNumberPosition, Palette, Theme,
};

use crate::{
    DocumentMetadata, EmitOptions, PageOrientation, PageSize,
    escape::{escape_markup, escape_string},
    writer::Writer,
};

const TYPST_RAW_SIZE_EM: f64 = 0.8;

/// Write the whole preamble (page setup, text/heading rules, and the `#let`
/// helpers) into `writer`.
pub fn write(writer: &mut Writer, theme: &Theme, options: &EmitOptions) {
    writer.write_raw_markup(&generate(theme, options, Usage::All));
}

/// Finish an acdc document with the rules its generated body uses.
///
/// acdc spells out its helper invocations in the markup. Looking for a
/// literal call also covers nested tables, copied titles and generated
/// links. A match in a string literal can only keep an extra definition.
/// For arbitrary Typst markup with aliases or shorthand, use [`write`].
#[must_use]
pub fn prepend(body: Writer, theme: &Theme, options: &EmitOptions) -> String {
    let mut source = body.into_string();
    let preamble = generate(theme, options, Usage::Generated(&source));
    source.insert_str(0, &preamble);
    source
}

#[derive(Clone, Copy)]
enum Usage<'a> {
    All,
    Generated(&'a str),
}

impl Usage<'_> {
    fn needs(self, call: &str) -> bool {
        match self {
            Self::All => true,
            Self::Generated(body) => body.contains(call),
        }
    }
}

fn generate(theme: &Theme, options: &EmitOptions, usage: Usage<'_>) -> String {
    let mut out = String::new();
    write_document(&mut out, &options.metadata);
    write_page(&mut out, theme, options);
    write_text(&mut out, theme, options, usage);
    if usage.needs("raw(") || usage.needs("#tablemonospace[") {
        write_code(&mut out, theme, options, usage);
    }
    write_helpers(&mut out, theme, usage);
    out.push('\n');
    out
}

/// `#set document(...)`: metadata embedded in the PDF without rendering it.
fn write_document(out: &mut String, metadata: &DocumentMetadata) {
    if metadata.is_empty() {
        return;
    }

    out.push_str("#set document(\n");
    if let Some(title) = &metadata.title {
        out.push_str("  title: ");
        write_string_literal(out, title);
        out.push_str(",\n");
    }
    if !metadata.authors.is_empty() {
        out.push_str("  author: (");
        for author in &metadata.authors {
            write_string_literal(out, author);
            out.push_str(", ");
        }
        out.push_str("),\n");
    }
    if let Some(description) = &metadata.description {
        out.push_str("  description: ");
        write_string_literal(out, description);
        out.push_str(",\n");
    }
    if let Some(keywords) = &metadata.keywords {
        out.push_str("  keywords: ");
        write_string_literal(out, keywords);
        out.push_str(",\n");
    }
    out.push_str(")\n");
}

fn write_string_literal(out: &mut String, value: &str) {
    out.push('"');
    escape_string(out, value);
    out.push('"');
}

/// `#set page(...)`: geometry, plus (when branded) background, header, footer,
/// and any watermark.
fn write_page(out: &mut String, theme: &Theme, options: &EmitOptions) {
    let palette = &theme.palette;
    let spacing = &theme.spacing;

    if let Some(paper_name) = typst_paper_name(options.page) {
        let _ = write!(out, "#set page(paper: \"{paper_name}\"");
        if options.page_layout == PageOrientation::Landscape {
            out.push_str(", flipped: true");
        }
    } else {
        let dimensions = options.page.dimensions(options.page_layout);
        let _ = write!(
            out,
            "#set page(width: {}pt, height: {}pt",
            dimensions.width_points(),
            dimensions.height_points(),
        );
    }
    if let Some(margin) = options.page_margin {
        let _ = write!(
            out,
            ", margin: (top: {}pt, right: {}pt, bottom: {}pt, left: {}pt)",
            margin.top_points(),
            margin.right_points(),
            margin.bottom_points(),
            margin.left_points(),
        );
    } else {
        let _ = write!(
            out,
            ", margin: (x: {}cm, y: {}cm)",
            spacing.margin_x_cm, spacing.margin_y_cm,
        );
    }
    if !options.plain {
        let _ = write!(out, ", fill: {}", color(&palette.page_bg));
        if let Some(header) = header_content(options, palette, &theme.header) {
            let _ = write!(out, ", header: {header}");
        }
    }
    // The watermark annotations show even under `--plain`.
    if let Some(footer) = footer_content(
        palette,
        &theme.footer,
        options.watermark.as_deref(),
        options.watermark_timestamp.as_deref(),
        !options.plain,
    ) {
        let _ = write!(out, ", footer: {footer}");
    }
    if let Some(watermark) = &options.watermark {
        let _ = write!(
            out,
            ", background: {}",
            watermark_background(watermark, palette)
        );
    }
    out.push_str(")\n");
}

const fn typst_paper_name(page: PageSize) -> Option<&'static str> {
    match page {
        PageSize::A3 => Some("a3"),
        PageSize::A4 => Some("a4"),
        PageSize::A5 => Some("a5"),
        PageSize::Executive => Some("us-executive"),
        PageSize::Legal => Some("us-legal"),
        PageSize::Letter => Some("us-letter"),
        PageSize::Tabloid => Some("us-tabloid"),
        PageSize::Custom(_) => None,
    }
}

/// Base text, paragraph, heading, and inline-span styling.
fn write_text(out: &mut String, theme: &Theme, options: &EmitOptions, usage: Usage<'_>) {
    let palette = &theme.palette;
    let typography = &theme.typography;

    let _ = write!(
        out,
        "#set text(font: {}, size: {}pt, weight: {}, fill: {}, tracking: {}em, lang: {}",
        font_tuple(&typography.body_font, options.brand_fonts),
        typography.body_size_pt,
        typography.body_weight,
        color(&palette.body_text),
        typography.tracking_em,
        string_literal(&options.locale.language),
    );
    if let Some(region) = &options.locale.region {
        let _ = write!(out, ", region: {}", string_literal(region));
    }
    // Inline code sets hyphenation to false. In a ragged paragraph,
    // auto also means false, but mixing the two settings makes Typst
    // search every word for hyphenation points it will then discard.
    // Leave automatic hyphenation alone for justified paragraphs.
    // Both raw and _acdc_plain_raw end with the same call syntax.
    if usage.needs("raw(\"") && !usage.needs("justify:") {
        out.push_str(", hyphenate: false");
    }
    out.push_str(")\n");
    let _ = writeln!(
        out,
        "#set par(leading: {}em, spacing: {}pt, justify: false)",
        typography.body_leading_em,
        typst_block_spacing(theme),
    );
    let _ = writeln!(out, "#set block(spacing: {}pt)", typst_block_spacing(theme));
    // The converter has already applied text substitutions.
    out.push_str("#set smartquote(enabled: false)\n");
    // Spacing accents must not attach to the preceding letter. IBM Plex Serif
    // applies mark positioning to these glyphs as well as combining accents.
    // Check the header, footer and watermark as well as the body.
    if out.contains(['`', '´']) || usage.needs("`") || usage.needs("´") {
        out.push_str("#show regex(\"[`´]\"): set text(features: (\"mark\": 0))\n");
    }
    if usage.needs("#heading(") {
        let _ = writeln!(
            out,
            "#show heading: set text(font: {}, weight: {}, fill: {})",
            font_tuple(&typography.heading_font, options.brand_fonts),
            typography.heading_weight,
            color(&palette.heading),
        );
        for (index, size) in typography.heading_pt.iter().enumerate() {
            let level = index + 1;
            // The document title can rely on Typst's default level 1.
            // Every other generated heading spells out its level.
            if level > 1 && !usage.needs(&format!("#heading(level: {level}")) {
                continue;
            }
            let _ = writeln!(
                out,
                "#show heading.where(level: {level}): set text(size: {size}pt)",
            );
        }
    }
    // Images and footnotes can create links without a literal link call.
    if usage.needs("link(") || usage.needs("#docimage(") || usage.needs("#footnote") {
        let _ = writeln!(out, "#show link: set text(fill: {})", color(&palette.link));
    }
    // A syntax theme can mark a token as strong.
    if usage.needs("#strong[") || usage.needs(", lang:") {
        let _ = writeln!(
            out,
            "#show strong: set text(fill: {}, weight: {})",
            color(&palette.heading),
            typography.strong_weight,
        );
    }
}

/// Style inline code and listings, with highlighting for language-tagged code.
fn write_code(out: &mut String, theme: &Theme, options: &EmitOptions, usage: Usage<'_>) {
    let palette = &theme.palette;
    let typography = &theme.typography;
    let spacing = &theme.spacing;

    let _ = writeln!(
        out,
        "#show raw: set text(font: {})",
        font_tuple(&typography.mono_font, options.brand_fonts),
    );
    // Typst otherwise loads its syntax definitions even for plain text.
    // Both listings and the autofit helper pass the language by name.
    if usage.needs(", lang:") {
        let _ = writeln!(
            out,
            "#set raw(theme: \"{}\")",
            acdc_pdf_theme::HIGHLIGHT_THEME_PATH
        );
    } else {
        out.push_str("#set raw(theme: none)\n");
    }
    if usage.needs("#_acdc_plain_raw(") {
        out.push_str("#let _acdc_plain_raw = raw.with(theme: none)\n");
    }
    let _ = writeln!(
        out,
        "#show raw.where(block: false): set text(fill: {})",
        color(&palette.heading),
    );
    if usage.needs("#tablemonospace[") {
        let _ = writeln!(
            out,
            "#let tablemonospace(body) = text(font: {}, fill: {}, body)",
            font_tuple(&typography.mono_font, options.brand_fonts),
            color(&palette.heading),
        );
    }
    if !usage.needs("raw(block: true") {
        return;
    }
    if (typography.code_size_em - TYPST_RAW_SIZE_EM).abs() < f64::EPSILON {
        let _ = writeln!(
            out,
            "#show raw.where(block: true): it => block(width: 100%, fill: {}, radius: {}pt, inset: {}pt, text(fill: {}, it))",
            color(&palette.code_bg),
            spacing.code_radius_pt,
            spacing.code_pad_pt,
            color(&palette.code_fg),
        );
    } else {
        let size = typography.code_size_em / TYPST_RAW_SIZE_EM;
        let _ = writeln!(
            out,
            "#show raw.where(block: true): it => block(width: 100%, fill: {}, radius: {}pt, inset: {}pt, text(size: {size}em, fill: {}, it))",
            color(&palette.code_bg),
            spacing.code_radius_pt,
            spacing.code_pad_pt,
            color(&palette.code_fg),
        );
    }
}

/// Write the Typst helpers for quotes, verse, and block containers.
fn write_block_helpers(out: &mut String, theme: &Theme) {
    let palette = &theme.palette;
    let spacing = &theme.spacing;
    let typography = &theme.typography;
    let caption = &theme.caption;

    // Asciidoctor PDF derives abstract body text from its lead size and the
    // abstract title from its fourth heading size.
    let abstract_body_size = typography.body_size_pt * 1.25;
    let abstract_title_size = typography.heading_pt[3];

    let caption_align = match caption.align {
        CaptionAlignment::Left => "left",
        CaptionAlignment::Center => "center",
        CaptionAlignment::Right => "right",
    };
    let caption_style = match caption.font_style {
        CaptionFontStyle::Normal => "normal",
        CaptionFontStyle::Italic => "italic",
    };
    let caption_color = caption.font_color.as_deref().unwrap_or(&palette.body_text);
    let _ = writeln!(
        out,
        "#let captiontext(body) = {{\n  show strong: set text(fill: {color}, weight: {strong_weight}, style: \"normal\")\n  show emph: it => text(style: \"italic\", it.body)\n  text(size: {size}em, weight: {weight}, style: \"{style}\", fill: {color}, body)\n}}\n#let blocktitle(body) = {{\n  block(width: 100%, above: {outside}pt, below: 0pt, align({align}, captiontext(body)))\n  block(height: {inside}pt, above: 0pt, below: 0pt)\n}}\n#let imagecaption(body) = {{\n  block(height: {inside}pt, above: 0pt, below: 0pt)\n  block(width: 100%, above: 0pt, below: {outside}pt, align({align}, captiontext(body)))\n}}",
        outside = typst_block_spacing(theme) + caption.margin_outside_pt,
        inside = caption.margin_inside_pt,
        align = caption_align,
        size = caption.font_size_em,
        weight = caption.font_weight,
        strong_weight = typography.strong_weight,
        style = caption_style,
        color = color(caption_color),
    );
    let _ = writeln!(
        out,
        "#let admonitiontitle(body) = {{\n  block(width: 100%, above: 0pt, below: 0pt, align({align}, captiontext(body)))\n  block(height: {inside}pt, above: 0pt, below: 0pt)\n}}",
        align = caption_align,
        inside = caption.margin_inside_pt,
    );

    let _ = writeln!(
        out,
        "#let abstract(body) = block(width: 100%, text(size: {abstract_body_size}pt, style: \"italic\", fill: {}, body))",
        color(&palette.quote_text),
    );
    let _ = writeln!(
        out,
        "#let abstracttitle(body) = block(width: 100%, below: 0.5em, align(center, text(size: {abstract_title_size}pt, weight: {}, fill: {}, body)))",
        typography.heading_weight,
        color(&palette.heading),
    );

    let _ = writeln!(
        out,
        "#let blockquote(body) = block(width: 100%, inset: (left: {}pt), stroke: (left: {}pt + {}), text(style: \"italic\", fill: {}, body))",
        spacing.quote_indent_pt,
        spacing.quote_rule_pt,
        color(&palette.quote_rule),
        color(&palette.quote_text),
    );
    // Example, sidebar, and open blocks each get their own treatment so a reader
    // can tell them apart: a light frame, a shaded box with a centered title, and
    // no frame at all.
    let _ = writeln!(
        out,
        "#let examplebox(body) = block(width: 100%, fill: {bg}, radius: {radius}pt, inset: (x: {px}pt, y: {py}pt), body)",
        bg = color(&palette.callout_bg),
        radius = spacing.callout_radius_pt,
        px = spacing.callout_pad_x_pt,
        py = spacing.callout_pad_y_pt,
    );
    let _ = writeln!(
        out,
        "#let sidebarbox(body) = block(width: 100%, fill: {bg}, stroke: {border}pt + {rule}, radius: {radius}pt, inset: (x: {px}pt, y: {py}pt), body)",
        bg = color(&palette.callout_bg),
        border = spacing.border_pt,
        rule = color(&palette.border),
        radius = spacing.callout_radius_pt,
        px = spacing.callout_pad_x_pt,
        py = spacing.callout_pad_y_pt,
    );
    let _ = writeln!(
        out,
        "#let sidebartitle(body) = align(center, text(weight: \"bold\", body))",
    );
    // Verse keeps the poet's line breaks and stays proportional, so it reads as
    // verse rather than as code. It takes the quote indent, without the rule.
    let _ = writeln!(
        out,
        "#let verse(body) = block(inset: (left: {}pt), text(fill: {}, body))",
        spacing.quote_indent_pt,
        color(&palette.quote_text),
    );
    // The attribution under a quote or verse: an em dash, the author, and the
    // cited work, set quieter than the body.
    let _ = writeln!(
        out,
        "#let attribution(body) = block(inset: (left: {}pt), above: 0.6em, text(size: 0.9em, fill: {})[\u{2014} #body])",
        spacing.quote_indent_pt,
        color(&palette.quote_text),
    );
}

fn typst_block_spacing(theme: &Theme) -> f64 {
    // Typst measures paragraph spacing from the text baseline. Include the
    // body's added leading so the visible block margin keeps the theme value.
    theme.spacing.block_margin_bottom_pt
        + theme.typography.body_size_pt * theme.typography.body_leading_em
}

/// The `#let` helpers and list/table styling.
fn write_helpers(out: &mut String, theme: &Theme, usage: Usage<'_>) {
    let palette = &theme.palette;
    let typography = &theme.typography;
    let spacing = &theme.spacing;

    if [
        "#captiontext[",
        "#blocktitle[",
        "#imagecaption[",
        "#admonitiontitle[",
        "#abstract",
        "#blockquote[",
        "#examplebox[",
        "#sidebarbox[",
        "#verse[",
        "#attribution[",
    ]
    .iter()
    .any(|name| usage.needs(name))
    {
        write_block_helpers(out, theme);
    }
    if usage.needs("#callout(") {
        // The label is centered against the complete body. The stroked content
        // cell makes the divider span titles and multi-paragraph admonitions.
        let _ = writeln!(
            out,
            "#let callout(kind, body) = pad(left: {indent}pt, block(width: 100%, inset: (x: {pad}pt, y: 4pt), grid(columns: (auto, 1fr), column-gutter: {pad}pt, align: (x, _) => if x == 0 {{ center + horizon }} else {{ left + top }}, text(fill: {title}, weight: {weight}, upper(kind)), grid.cell(stroke: (left: {border}pt + {rule}), inset: (left: {pad}pt), body))))",
            indent = spacing.callout_indent_pt,
            pad = spacing.callout_pad_x_pt,
            title = color(&palette.callout_title),
            weight = typography.strong_weight,
            border = spacing.border_pt,
            rule = color(&palette.border),
        );
    }
    if usage.needs("#checkbox(") {
        let _ = writeln!(
            out,
            "#let checkbox(checked) = box(height: 0.85em, width: 0.85em, baseline: 0.15em, radius: 2pt, stroke: 0.75pt + {counter}, fill: if checked {{ {accent} }} else {{ white }})",
            counter = color(&palette.counter),
            accent = color(&palette.accent),
        );
    }
    if usage.needs("#hr(") {
        let _ = writeln!(
            out,
            "#let hr() = block(above: 1.2em, below: 1.2em, line(length: 100%, stroke: {}pt + {}))",
            spacing.border_pt,
            color(&palette.border),
        );
    }
    if usage.needs("#docimage(") {
        let _ = writeln!(
            out,
            "#let docimage(path, alt: none, width: none, ratio: none, destination: none) = block(width: 100%, radius: {}pt, clip: true, layout(size => {{\n  let resolved-width = if ratio != none {{ ratio * size.width }} else if width != none {{ calc.min(width, size.width) }} else {{ auto }}\n  let content = image(path, alt: alt, width: resolved-width)\n  if destination == none {{ content }} else {{ link(destination, content) }}\n}}))",
            spacing.image_radius_pt,
        );
    }
    // acdc indents even the outermost list by two spaces. Include the
    // indent so “body + parbreak()” doesn't look like a list item.
    if usage.needs("  - ") {
        // List markers are drawn as shapes (disc / hollow circle / square) so they
        // never depend on a font having bullet glyphs, and take the brand color.
        let bullet = color(&palette.bullet);
        // Negative baselines lift the markers up to sit against the top of the
        // first line (a positive shift would drop them toward the baseline).
        let _ = writeln!(
            out,
            "#set list(marker: (box(baseline: -0.2em, circle(radius: 0.14em, fill: {bullet})), box(baseline: -0.2em, circle(radius: 0.13em, stroke: 0.6pt + {bullet})), box(baseline: -0.2em, rect(width: 0.24em, height: 0.24em, fill: {bullet}))))",
        );
    }
    if usage.needs("  + ") {
        let _ = writeln!(
            out,
            "#set enum(numbering: (..n) => text(fill: {})[#numbering(\"1.\", ..n.pos())])",
            color(&palette.counter),
        );
    }

    if !usage.needs("#table(") {
        return;
    }
    // Converter-emitted tables override this rule per cell.
    let _ = writeln!(
        out,
        "#set table(stroke: (_, y) => (bottom: {border}pt + {color}), inset: (x: 0.6em, y: 0.45em))",
        border = spacing.border_pt,
        color = color(&palette.border),
    );
    let _ = writeln!(
        out,
        "#let tableemphasis(body) = {{\n  show strong: set text(style: \"normal\")\n  text(style: \"italic\", body)\n}}",
    );
    let _ = writeln!(
        out,
        "#let tablestrong(body) = {{\n  show emph: set text(weight: {})\n  text(weight: {}, body)\n}}",
        typography.body_weight, typography.strong_weight,
    );
    let _ = writeln!(
        out,
        "#let tableheader(body) = {{\n  show emph: set text(weight: {})\n  text(weight: {}, body)\n}}",
        typography.body_weight, typography.table_header_weight,
    );
}

/// Builds a page header from the configured logo and title.
fn header_content(options: &EmitOptions, palette: &Palette, header: &Header) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    if let Some(logo) = &options.logo {
        let mut path = String::new();
        // The virtual path is a controlled string, but escape it defensively.
        path.push('"');
        crate::escape::escape_string(&mut path, logo);
        path.push('"');
        parts.push(format!(
            "#box(baseline: 30%, image({path}, height: {}pt))",
            header.logo_height_pt
        ));
    }
    if let Some(title) = &options.page_header_title {
        let mut escaped = String::new();
        escape_markup(&mut escaped, title, true);
        parts.push(format!(
            "#text(fill: {}, weight: {}, size: {}pt)[{escaped}]",
            color(&palette.accent),
            header.font_weight,
            header.font_size_pt,
        ));
    }
    if parts.is_empty() {
        return None;
    }
    let content = format!(
        "align({} + horizon)[{}]",
        header_alignment(header.align),
        parts.join(" #h(0.6em) ")
    );
    if header.show_on_page_one {
        Some(content)
    } else {
        Some(format!(
            "context if counter(page).get().first() > 1 {{ {content} }}"
        ))
    }
}

/// Build a diagonal, semi-transparent gray watermark placed behind the page
/// body (via `page(background: …)`), centered and rotated across the page.
fn watermark_background(text: &str, palette: &Palette) -> String {
    let mut escaped = String::new();
    escape_markup(&mut escaped, text, true);
    let paint = color_with_alpha(&palette.counter, "40");
    format!(
        "align(center + horizon, rotate(-45deg, text(size: 48pt, weight: 700, fill: {paint})[{escaped}]))"
    )
}

/// Build the page footer: an optional watermark label (left), the themed page
/// number (only when branded), and an optional timestamp (right), all muted.
/// Returns `None` when there is nothing to show.
fn footer_content(
    palette: &Palette,
    footer: &Footer,
    watermark: Option<&str>,
    timestamp: Option<&str>,
    show_page: bool,
) -> Option<String> {
    if watermark.is_none() && timestamp.is_none() {
        if !show_page {
            return None;
        }
        if matches!(footer.page_number_position, PageNumberPosition::Center) {
            return Some(format!(
                "text(fill: {}, size: {}pt)[#align(center)[#context counter(page).display()]]",
                color(&palette.counter),
                footer.font_size_pt,
            ));
        }
    }
    let mut left = Vec::new();
    let mut center = Vec::new();
    let mut right = Vec::new();
    if let Some(watermark) = watermark {
        left.push(escaped_content(watermark));
    }
    if show_page {
        let page_number_slot = match footer.page_number_position {
            PageNumberPosition::Left => &mut left,
            PageNumberPosition::Center => &mut center,
            PageNumberPosition::Right => &mut right,
        };
        page_number_slot.push("#context counter(page).display()".to_owned());
    }
    if let Some(timestamp) = timestamp {
        right.push(escaped_content(timestamp));
    }
    let left = left.join(" #h(0.6em) ");
    let center = center.join(" #h(0.6em) ");
    let right = right.join(" #h(0.6em) ");
    Some(format!(
        "text(fill: {}, size: {}pt)[#grid(columns: (1fr, 1fr, 1fr), align(left)[{left}], align(center)[{center}], align(right)[{right}])]",
        color(&palette.counter),
        footer.font_size_pt,
    ))
}

const fn header_alignment(alignment: HeaderAlignment) -> &'static str {
    match alignment {
        HeaderAlignment::Left => "left",
        HeaderAlignment::Center => "center",
        HeaderAlignment::Right => "right",
    }
}

fn escaped_content(text: &str) -> String {
    let mut escaped = String::new();
    escape_markup(&mut escaped, text, true);
    escaped
}

/// Format a color string as a safely quoted Typst `rgb(…)` call.
fn color(hex: &str) -> String {
    format!("rgb({})", string_literal(hex))
}

fn color_with_alpha(hex: &str, alpha: &str) -> String {
    let mut rgba = String::with_capacity(9);
    rgba.push('#');
    match hex.strip_prefix('#') {
        Some(short) if short.len() == 3 => {
            for character in short.chars() {
                rgba.push(character);
                rgba.push(character);
            }
        }
        Some(value) => rgba.push_str(value),
        None => rgba.push_str(hex),
    }
    rgba.push_str(alpha);
    color(&rgba)
}

/// Format a font stack as a Typst tuple of string literals. The brand family is
/// only included when `brand_fonts` is set, so the default output never names a
/// font that isn't loaded. The bundled emoji family is always appended last so
/// emoji fall through to it after the text faces, whatever the theme.
fn font_tuple(stack: &FontStack, brand_fonts: bool) -> String {
    let mut families: Vec<&str> = Vec::new();
    if brand_fonts {
        families.extend(stack.brand.as_deref());
    }
    families.extend(stack.fallback.iter().map(String::as_str));
    families.push(EMOJI_FONT_FAMILY);
    let inner = families
        .iter()
        .map(|family| string_literal(family))
        .collect::<Vec<_>>()
        .join(", ");
    format!("({inner})")
}

fn string_literal(value: &str) -> String {
    let mut literal = String::with_capacity(value.len() + 2);
    literal.push('"');
    crate::escape::escape_string(&mut literal, value);
    literal.push('"');
    literal
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PageGeometryError, PageMargins, PageSize};

    fn stack(brand: Option<&str>, fallback: &[&str]) -> FontStack {
        FontStack {
            brand: brand.map(str::to_owned),
            fallback: fallback.iter().map(|s| (*s).to_owned()).collect(),
        }
    }

    #[test]
    fn generated_styles_follow_heading_levels_lists_and_code() {
        let render = |markup| {
            let mut body = Writer::new();
            body.write_raw_markup(markup);
            prepend(body, &Theme::default(), &EmitOptions::default())
        };
        let inline = render(
            r#"#show: body => block(body + parbreak())
#heading(outlined: false)[Title] #raw("code")"#,
        );
        assert!(inline.contains("heading.where(level: 1)"));
        for unused in [
            "heading.where(level: 2)",
            "#show strong:",
            "#set list(",
            "#set enum(",
            "raw.where(block: true)",
            "#let tablemonospace(",
        ] {
            assert!(!inline.contains(unused), "{unused}");
        }
        let nested = render(
            "#heading(level: 4)[Section]\n  - #strong[Parent]\n    + Child\n#tablemonospace[Code]",
        );
        for rule in [
            "heading.where(level: 4)",
            "#show strong:",
            "#set list(",
            "#set enum(",
            "#let tablemonospace(",
        ] {
            assert!(nested.contains(rule), "{rule}");
        }
        assert!(!nested.contains("heading.where(level: 3)"));
        assert!(render(r#"#raw(block: true, "listing")"#).contains("raw.where(block: true)"));
        assert!(
            render(r#"#raw(block: true, lang: "rust", "let x = 1;")"#).contains("#show strong:")
        );
    }

    #[test]
    fn generated_documents_keep_rules_for_nested_and_indirect_uses() {
        let render = |text, options: &EmitOptions| {
            let mut body = Writer::new();
            body.write_raw_markup(text);
            let document = prepend(body, &Theme::default(), options);
            assert!(document.ends_with(text));
            document
        };
        let options = EmitOptions::default();
        let plain = render("Plain text", &options);
        for rule in [
            "#show regex",
            "#show heading",
            "#show link",
            "#show raw",
            "#let blocktitle",
            "#set table",
        ] {
            assert!(!plain.contains(rule), "{rule}");
        }

        let nested = render(
            "#table([#heading(level: 2)[A] #raw(\"B\") #footnote[C]])",
            &options,
        );
        for rule in ["#show heading", "#show raw", "#show link", "#set table"] {
            assert!(nested.contains(rule), "{rule}");
        }
        let image = render("#docimage(\"logo.png\")", &options);
        assert!(image.contains("#let docimage("));
        assert!(image.contains("#show link"));
        let caption = render("#imagecaption[Photo]", &options);
        assert!(caption.contains("#let captiontext("));
        assert!(caption.contains("#let imagecaption("));
        assert!(render("a´", &options).contains("#show regex"));
        let branded = EmitOptions {
            watermark: Some("a´".into()),
            ..options
        };
        assert!(render("Plain text", &branded).contains("#show regex"));
    }

    #[test]
    fn generated_paragraphs_preserve_automatic_hyphenation_for_justified_text() {
        let text = r#"See #link("https://example.org")[the manual] for #raw("acdc")."#;
        let theme = Theme::default();
        let options = EmitOptions::default();
        let mut body = Writer::new();
        body.write_raw_markup(text);
        let article = prepend(body, &theme, &options);
        assert!(article.contains("hyphenate: false"));

        let mut body = Writer::new();
        body.write_raw_markup(text);
        body.write_raw_markup("\n#par(justify: true)[A longer paragraph.]");
        let justified = prepend(body, &theme, &options);
        assert!(!justified.contains("hyphenate:"));

        let mut plain = Writer::new();
        plain.write_raw_markup("Plain text");
        assert!(!prepend(plain, &theme, &options).contains("hyphenate:"));

        let mut standalone = Writer::new();
        write(&mut standalone, &theme, &options);
        assert!(!standalone.into_string().contains("hyphenate:"));
    }

    #[test]
    fn highlighted_listings_can_share_a_page_with_plain_inline_code() {
        let mut body = Writer::new();
        body.write_raw_markup(r#"#_acdc_plain_raw("main")"#);
        body.write_raw_markup(r#"#raw(block: true, lang: "rust", "fn main() {}")"#);
        let document = prepend(body, &Theme::default(), &EmitOptions::default());
        assert!(document.contains(acdc_pdf_theme::HIGHLIGHT_THEME_PATH));
        assert!(document.contains("#let _acdc_plain_raw = raw.with(theme: none)"));
        assert!(document.contains("hyphenate: false"));
    }

    #[test]
    fn generated_code_loads_highlighting_only_when_a_language_is_used() {
        for (markup, highlight) in [
            ("#raw(\"command\")", false),
            ("#raw(block: true, \"plain\")", false),
            ("#raw(block: true, lang: \"rust\", \"fn main() {}\")", true),
            (
                "#let show-line(line, language) = raw(line, lang: language)",
                true,
            ),
        ] {
            let mut body = Writer::new();
            body.write_raw_markup(markup);
            let document = prepend(body, &Theme::default(), &EmitOptions::default());
            assert_eq!(
                document.contains(acdc_pdf_theme::HIGHLIGHT_THEME_PATH),
                highlight,
                "{markup}"
            );
            assert_eq!(
                document.contains("#set raw(theme: none)"),
                !highlight,
                "{markup}"
            );
        }
    }

    #[test]
    fn document_metadata_is_emitted_as_escaped_string_literals() {
        let metadata = DocumentMetadata {
            title: Some("A \"quoted\" title".to_owned()),
            authors: vec!["Ada Lovelace".to_owned(), "Grace\\Hopper".to_owned()],
            description: Some("First line\nSecond line".to_owned()),
            keywords: Some("alpha, beta".to_owned()),
        };
        let mut out = String::new();

        write_document(&mut out, &metadata);

        assert_eq!(
            out,
            concat!(
                "#set document(\n",
                "  title: \"A \\\"quoted\\\" title\",\n",
                "  author: (\"Ada Lovelace\", \"Grace\\\\Hopper\", ),\n",
                "  description: \"First line\\nSecond line\",\n",
                "  keywords: \"alpha, beta\",\n",
                ")\n",
            )
        );
    }

    #[test]
    fn landscape_page_setup_flips_the_named_paper() {
        let options = EmitOptions {
            page: PageSize::Legal,
            page_layout: PageOrientation::Landscape,
            ..EmitOptions::default()
        };
        let mut out = String::new();

        write_page(&mut out, &Theme::default(), &options);

        assert!(out.starts_with("#set page(paper: \"us-legal\", flipped: true, margin:"));
    }

    #[test]
    fn custom_page_setup_emits_dimensions_and_margins() -> Result<(), PageGeometryError> {
        let options = EmitOptions {
            page: PageSize::try_custom(612.0, 792.0)?,
            page_layout: PageOrientation::Landscape,
            page_margin: Some(PageMargins::try_new(36.0, 54.0, 72.0, 90.0)?),
            ..EmitOptions::default()
        };
        let mut out = String::new();

        write_page(&mut out, &Theme::default(), &options);

        assert!(out.starts_with(concat!(
            "#set page(width: 792pt, height: 612pt, ",
            "margin: (top: 36pt, right: 54pt, bottom: 72pt, left: 90pt)",
        )));
        Ok(())
    }

    #[test]
    fn page_header_uses_theme_placement_and_typography() {
        let mut theme = Theme::default();
        theme.header.align = HeaderAlignment::Right;
        theme.header.font_size_pt = 10.0;
        theme.header.font_weight = 600;
        theme.header.logo_height_pt = 18.0;
        theme.header.show_on_page_one = true;
        let options = EmitOptions {
            logo: Some("logo.svg".to_owned()),
            page_header_title: Some("Manual".to_owned()),
            ..EmitOptions::default()
        };

        assert_eq!(
            header_content(&options, &theme.palette, &theme.header),
            Some(
                concat!(
                    "align(right + horizon)[",
                    "#box(baseline: 30%, image(\"logo.svg\", height: 18pt)) ",
                    "#h(0.6em) #text(fill: rgb(\"#374151\"), weight: 600, ",
                    "size: 10pt)[Manual]]",
                )
                .to_owned()
            )
        );
    }

    #[test]
    fn only_a_centered_page_number_can_skip_the_footer_grid() {
        let theme = Theme::default();
        let footer = |position, watermark, timestamp| {
            let mut footer = theme.footer.clone();
            footer.page_number_position = position;
            footer_content(&theme.palette, &footer, watermark, timestamp, true)
        };
        assert!(
            footer(PageNumberPosition::Center, None, None).is_some_and(|s| {
                s.contains("#align(center)[#context counter(page).display()]")
                    && !s.contains("#grid")
            })
        );
        for content in [
            footer(PageNumberPosition::Center, Some("DRAFT"), None),
            footer(PageNumberPosition::Center, None, Some("2026-12-15")),
            footer(PageNumberPosition::Left, None, None),
            footer(PageNumberPosition::Right, None, None),
        ] {
            assert!(content.is_some_and(|s| s.contains("#grid")));
        }
    }

    #[test]
    fn page_footer_uses_theme_size_and_page_number_position() {
        let mut theme = Theme::default();
        theme.footer.font_size_pt = 8.0;
        theme.footer.page_number_position = PageNumberPosition::Left;

        assert_eq!(
            footer_content(
                &theme.palette,
                &theme.footer,
                Some("DRAFT"),
                Some("2026-08-26"),
                true,
            ),
            Some(
                concat!(
                    "text(fill: rgb(\"#9ca3af\"), size: 8pt)[",
                    "#grid(columns: (1fr, 1fr, 1fr), ",
                    "align(left)[DRAFT #h(0.6em) #context counter(page).display()], ",
                    "align(center)[], align(right)[2026-08-26])]",
                )
                .to_owned()
            )
        );
    }

    #[test]
    fn emoji_family_is_always_the_last_fallback() {
        // Even a theme that never mentions an emoji font gets one appended, so
        // emoji resolve after the text faces instead of becoming tofu.
        let s = stack(Some("Brand Sans"), &["IBM Plex Serif"]);
        assert_eq!(
            font_tuple(&s, false),
            format!("(\"IBM Plex Serif\", \"{EMOJI_FONT_FAMILY}\")")
        );
        assert_eq!(
            font_tuple(&s, true),
            format!("(\"Brand Sans\", \"IBM Plex Serif\", \"{EMOJI_FONT_FAMILY}\")")
        );
    }

    #[test]
    fn font_family_names_are_emitted_as_string_literals() {
        let hostile = r#"Acme"), size: 1pt)#undefined_function()//"#;
        let stack = stack(None, &[hostile, r"Back\slash"]);

        assert_eq!(
            font_tuple(&stack, false),
            format!(
                r#"("Acme\"), size: 1pt)#undefined_function()//", "Back\\slash", "{EMOJI_FONT_FAMILY}")"#
            )
        );
    }

    #[test]
    fn body_weight_is_applied_to_base_text() {
        let mut theme = Theme::default();
        theme.typography.body_weight = 500;
        let mut out = String::new();

        write_text(&mut out, &theme, &EmitOptions::default(), Usage::All);

        assert!(out.contains("size: 11pt, weight: 500, fill:"));
    }

    #[test]
    fn block_spacing_keeps_the_margin_outside_body_leading() {
        let mut theme = Theme::default();
        theme.typography.body_size_pt = 10.0;
        theme.typography.body_leading_em = 0.5;
        theme.spacing.block_margin_bottom_pt = 12.0;
        let mut out = String::new();

        write_text(&mut out, &theme, &EmitOptions::default(), Usage::All);

        assert!(out.contains("#set par(leading: 0.5em, spacing: 17pt, justify: false)"));
        assert!(out.contains("#set block(spacing: 17pt)"));
    }

    #[test]
    fn table_header_helper_uses_the_theme_weight() {
        let mut theme = Theme::default();
        theme.typography.body_weight = 450;
        theme.typography.table_header_weight = 600;
        let mut out = String::new();

        write_helpers(&mut out, &theme, Usage::All);

        assert!(out.contains(concat!(
            "#let tableheader(body) = {\n",
            "  show emph: set text(weight: 450)\n",
            "  text(weight: 600, body)\n",
            "}",
        )));
        assert!(!out.contains("table.cell.where(y: 0)"));
    }

    #[test]
    fn table_monospace_helper_uses_the_theme_font() {
        let mut theme = Theme::default();
        theme.typography.mono_font = stack(None, &["Test Mono"]);
        theme.palette.heading = "#123456".to_owned();
        let mut out = String::new();

        write_code(&mut out, &theme, &EmitOptions::default(), Usage::All);

        assert!(out.contains(concat!(
            "#let tablemonospace(body) = text(font: (\"Test Mono\", ",
            "\"Noto Color Emoji\"), fill: rgb(\"#123456\"), body)",
        )));
    }

    #[test]
    fn block_code_uses_the_theme_size() {
        let mut theme = Theme::default();
        theme.typography.code_size_em = 0.9;
        let mut out = String::new();

        write_code(&mut out, &theme, &EmitOptions::default(), Usage::All);

        assert!(out.contains("text(size: 1.125em, fill:"), "{out}");
    }

    #[test]
    fn callout_helper_uses_text_labels_and_a_divider() {
        let mut theme = Theme::default();
        theme.palette.callout_title = "#123456".to_owned();
        theme.palette.border = "#abcdef".to_owned();
        theme.typography.strong_weight = 600;
        theme.spacing.callout_indent_pt = 3.0;
        theme.spacing.callout_pad_x_pt = 9.0;
        theme.spacing.border_pt = 0.5;
        let mut out = String::new();

        write_helpers(&mut out, &theme, Usage::All);

        assert!(out.contains(concat!(
            "#let callout(kind, body) = pad(left: 3pt, block(width: 100%, ",
            "inset: (x: 9pt, y: 4pt), grid(columns: (auto, 1fr), ",
            "column-gutter: 9pt, align: (x, _) => if x == 0 ",
            "{ center + horizon } else { left + top }, ",
            "text(fill: rgb(\"#123456\"), weight: 600, upper(kind)), ",
            "grid.cell(stroke: (left: 0.5pt + rgb(\"#abcdef\")), ",
            "inset: (left: 9pt), body))))",
        )));
        assert!(!out.contains("_cicon"));
    }

    #[test]
    fn block_title_helpers_use_caption_theme() {
        let mut theme = Theme::default();
        theme.caption.align = CaptionAlignment::Center;
        theme.caption.font_color = Some("#123456".to_owned());
        theme.caption.font_size_em = 1.2;
        theme.caption.font_weight = 600;
        theme.caption.font_style = CaptionFontStyle::Normal;
        theme.caption.margin_inside_pt = 8.0;
        theme.caption.margin_outside_pt = 3.0;
        let mut out = String::new();

        write_block_helpers(&mut out, &theme);

        assert!(out.contains(concat!(
            "#let captiontext(body) = {\n",
            "  show strong: set text(fill: rgb(\"#123456\"), weight: 700, ",
            "style: \"normal\")\n",
            "  show emph: it => text(style: \"italic\", it.body)\n",
            "  text(size: 1.2em, weight: 600, style: \"normal\", ",
            "fill: rgb(\"#123456\"), body)\n",
            "}\n",
            "#let blocktitle(body) = {\n",
            "  block(width: 100%, above: 22.15pt, below: 0pt, ",
            "align(center, captiontext(body)))\n",
            "  block(height: 8pt, above: 0pt, below: 0pt)\n",
            "}",
        )));
        assert!(out.contains(concat!(
            "#let imagecaption(body) = {\n",
            "  block(height: 8pt, above: 0pt, below: 0pt)\n",
            "  block(width: 100%, above: 0pt, below: 22.15pt, ",
            "align(center, captiontext(body)))\n",
            "}",
        )));
        assert!(out.contains(concat!(
            "#let admonitiontitle(body) = {\n",
            "  block(width: 100%, above: 0pt, below: 0pt, ",
            "align(center, captiontext(body)))\n",
            "  block(height: 8pt, above: 0pt, below: 0pt)\n",
            "}",
        )));
    }
}
