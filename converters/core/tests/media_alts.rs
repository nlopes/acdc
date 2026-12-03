//! Alternative text retains content, fallback, and ownership rules across input forms.

use std::borrow::Cow;

use acdc_converters_core::{icon, media};
use acdc_parser::{
    Options, ParseInlineResult, Substitution,
    ast::{IconRef, InlineImageRef, InlineKind, SourceKind, SourceRef},
    parse_inline,
};

type TestError = Box<dyn std::error::Error>;

fn only_inline(parsed: &ParseInlineResult) -> Result<InlineKind<'_>, TestError> {
    let mut inlines = parsed.content().inlines();
    let (Some(inline), None) = (inlines.next(), inlines.next()) else {
        return Err("expected one inline".into());
    };
    Ok(inline.kind())
}

fn icon(parsed: &ParseInlineResult) -> Result<IconRef<'_>, TestError> {
    let InlineKind::Icon(icon) = only_inline(parsed)? else {
        return Err("expected an icon".into());
    };
    Ok(icon)
}

fn image(parsed: &ParseInlineResult) -> Result<InlineImageRef<'_>, TestError> {
    let InlineKind::Image(image) = only_inline(parsed)? else {
        return Err("expected an inline image".into());
    };
    Ok(image)
}

/// The target of a parsed icon (a symbolic name) or inline image (a path or URL).
fn target(parsed: &ParseInlineResult) -> Result<SourceRef<'_>, TestError> {
    match only_inline(parsed)? {
        InlineKind::Icon(icon) => Ok(icon.target()),
        InlineKind::Image(image) => Ok(image.source()),
        InlineKind::Plain(_)
        | InlineKind::Symbol(_)
        | InlineKind::CharacterReference(_)
        | InlineKind::Raw(_)
        | InlineKind::Verbatim(_)
        | InlineKind::Formatted(_)
        | InlineKind::StandaloneCurvedApostrophe(_)
        | InlineKind::LineBreak(_)
        | InlineKind::Anchor(_)
        | InlineKind::Callout(_)
        | InlineKind::Footnote(_)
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
        | InlineKind::IndexTerm(_)
        | _ => Err("expected an icon or inline image".into()),
    }
}

#[test]
fn image_and_icon_fallbacks_keep_distinct_target_policies() -> Result<(), TestError> {
    for (markup, kind, image, icon) in [
        ("icon:heart[]", "name", "heart", "heart"),
        ("icon:arrow_left[]", "name", "arrow left", "arrow left"),
        ("icon:folder/name.svg[]", "path", "name", "folder/name.svg"),
        (
            "image:images/my_photo.jpeg[]",
            "path",
            "my photo",
            "images/my photo.jpeg",
        ),
        (
            "image:https://example.test/a/../my_photo.svg?download=1#part[]",
            "url",
            "my photo",
            "https://example.test/a/../my photo.svg?download=1#part",
        ),
        (
            "image:https://example.test/a%20b_c.png?x=1#frag[]",
            "url",
            "a%20b c",
            "https://example.test/a%20b c.png?x=1#frag",
        ),
        (
            "image:https://example.test/[]",
            "url",
            "",
            "https://example.test/",
        ),
    ] {
        let parsed = parse_inline(markup, &Options::default())?;
        let target = target(&parsed)?;
        let parsed_kind = match target.kind() {
            SourceKind::Name(_) => "name",
            SourceKind::Path(_) => "path",
            SourceKind::Url(_) | _ => "url",
        };
        assert_eq!(parsed_kind, kind, "{markup}");
        assert_eq!(
            media::image_alt_from_content(target, None),
            image,
            "{markup}"
        );
        assert_eq!(icon::alt_from_content(target, None), icon, "{markup}");
    }
    Ok(())
}

#[test]
fn explicit_and_empty_alternatives_outlive_temporary_sources() -> Result<(), TestError> {
    for (markup, expected) in [
        ("", ""),
        ("*Bird* &amp; ->", "Bird & →"),
        ("*Bird* &#38; ->", "Bird & →"),
    ] {
        let (typed_image, typed_icon) = {
            let image_markup = format!("image:fallback-name[alt=\"{markup}\"]");
            let parsed_image = parse_inline(&image_markup, &Options::default())?;
            let image = image(&parsed_image)?;
            let icon_markup = format!("icon:fallback-name[alt=\"{markup}\"]");
            let parsed_icon = parse_inline(&icon_markup, &Options::default())?;
            let icon = icon(&parsed_icon)?;
            (
                media::image_alt_from_content(image.source(), image.alt()),
                icon::alt_from_content(icon.target(), icon.alt()).into_owned(),
            )
        };
        assert_eq!(typed_image, expected);
        assert_eq!(typed_icon, expected);
    }
    Ok(())
}

#[test]
fn typed_icon_alternatives_do_not_borrow_temporary_content() -> Result<(), TestError> {
    let parsed = parse_inline("icon:heart[]", &Options::default())?;
    let target = icon(&parsed)?.target();
    let fallback = {
        let source = target;
        icon::alt_from_content(source, None)
    };
    assert!(matches!(fallback, Cow::Borrowed("heart")));
    let alt = {
        let markup = String::from("*Bird* ->");
        let parsed = parse_inline(&markup, &Options::default())?;
        icon::alt_from_content(target, Some(parsed.content()))
    };
    assert!(matches!(alt, Cow::Owned(_)));
    assert_eq!(alt, "Bird →");
    Ok(())
}

#[test]
fn raw_alternatives_decode_only_unescaped_numeric_references() -> Result<(), TestError> {
    let parsed = parse_inline("icon:fallback[]", &Options::default())?;
    let target = icon(&parsed)?.target();
    for (markup, subs, expected) in [
        ("pass:[Bird &#38;]", vec![], "Bird &"),
        (
            "pass:c[Bird &#38;]",
            vec![Substitution::SpecialChars],
            "Bird &#38;",
        ),
    ] {
        let alt = parse_inline(markup, &Options::default())?;
        let InlineKind::Raw(raw) = only_inline(&alt)? else {
            return Err(format!("expected raw text: {markup}").into());
        };
        assert_eq!(raw.text(), "Bird &#38;");
        assert_eq!(raw.substitutions().collect::<Vec<_>>(), subs);
        let content = Some(alt.content());
        assert_eq!(media::image_alt_from_content(target, content), expected);
        assert_eq!(icon::alt_from_content(target, content), expected);
    }
    Ok(())
}

#[test]
fn image_alternatives_preserve_parser_selected_boundaries() -> Result<(), TestError> {
    for mode in [
        acdc_parser::CompatibilityMode::Asciidoctor,
        acdc_parser::CompatibilityMode::Draft,
    ] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        let parsed = parse_inline(
            "image:bird.png[alt=\"(C) -> --\",title=\"(C) -> --\"]",
            &options,
        )?;
        let image = image(&parsed)?;
        let alt = image.alt().ok_or("missing alt")?;
        let tooltip = image.tooltip().ok_or("missing tooltip")?;
        let expected = "© → --";
        assert_eq!(
            media::image_alt_from_content(image.source(), Some(alt)),
            expected
        );
        assert_eq!(
            acdc_converters_core::InlineTextTransform::default()
                .rendered()
                .decode_char_refs(true)
                .content_to_string(tooltip),
            expected
        );
    }
    Ok(())
}

#[test]
fn icon_alternatives_preserve_parser_selected_boundaries() -> Result<(), TestError> {
    for mode in [
        acdc_parser::CompatibilityMode::Asciidoctor,
        acdc_parser::CompatibilityMode::Draft,
    ] {
        let parsed = parse_inline(
            "icon:heart[alt=\"(C) -> --\",title=\"(C) -> --\"]",
            &Options::builder().with_compatibility_mode(mode).build()?,
        )?;
        let icon = icon(&parsed)?;
        let alt = icon.alt().ok_or("missing alt")?;
        assert_eq!(
            acdc_converters_core::icon::alt_from_content(icon.target(), Some(alt)),
            "© → --"
        );
    }
    Ok(())
}
