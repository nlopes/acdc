use acdc_parser::{
    AttributeValue, ElementAttributes, Options, ParseInlineResult, ParseResult,
    ast::{AttributeValueRef, BlockKind, BlockRef, ImageRef, InlineKind, InlineRef, LinkRef},
    extensions::BlockBuilder,
    parse_inline,
};

use super::{link_class_attr, link_control_attributes, link_id_attr, tooltip_attribute};
use crate::{
    image::image_link_control_attributes,
    test_support::{TestError, defaulted_block, defaulted_listing, first_attributes, parse},
};

fn link(attributes: &str) -> Result<ParseInlineResult, TestError> {
    Ok(parse_inline(
        &format!("link:destination[label,{attributes}]"),
        &Options::default(),
    )?)
}

fn first_link(parsed: &ParseInlineResult) -> Result<LinkRef<'_>, TestError> {
    let Some(InlineKind::Link(link)) = parsed.content().inlines().next().map(InlineRef::kind)
    else {
        return Err("expected a link".into());
    };
    Ok(link)
}

fn first_image(parsed: &ParseResult) -> Result<ImageRef<'_>, TestError> {
    let Some(BlockKind::Image(image)) = parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("expected an image".into());
    };
    Ok(image)
}

fn defaults(
    attributes: [(&'static str, AttributeValue<'static>); 2],
) -> ElementAttributes<'static> {
    let mut defaults = ElementAttributes::default();
    for (name, value) in attributes {
        defaults.insert_if_absent(name.into(), value);
    }
    defaults
}

/// A `window` value that a link or image attribute list spells, or one that
/// only block style defaults supply.
enum Window {
    Written(&'static str),
    Unset(AttributeValue<'static>),
}

#[test]
fn link_attributes_keep_empty_nontext_and_quoted_values() -> Result<(), TestError> {
    for (window, expected) in [
        (
            Window::Unset(AttributeValue::Bool(false)),
            " target=\"'alias'\"",
        ),
        (
            Window::Unset(AttributeValue::Bool(true)),
            " target=\"'alias'\"",
        ),
        (Window::Unset(AttributeValue::None), " target=\"'alias'\""),
        (Window::Written("window=\"\""), " target=\"'alias'\""),
        (Window::Written("window=\"''\""), " target=\"''\""),
        (
            Window::Written("window='\"_blank\"'"),
            " target=\"&quot;_blank&quot;\"",
        ),
        (
            Window::Written("window=\"'review'\""),
            " target=\"'review'\"",
        ),
        (Window::Written("window=\" \""), " target=\" \""),
    ] {
        // Links take text values only; block attributes carry the others to the same read.
        let controls = match &window {
            Window::Written(window) => {
                let parsed = link(&format!("{window},target=\"'alias'\""))?;
                link_control_attributes(first_link(&parsed)?.attributes())
            }
            Window::Unset(value) => {
                let parsed = defaulted_listing(
                    defaults([
                        ("window", value.clone()),
                        ("target", AttributeValue::from("'alias'")),
                    ]),
                    None,
                )?;
                link_control_attributes(first_attributes(&parsed)?)
            }
        };
        assert_eq!(controls, expected);
    }

    let identified = link("id=\"'explicit'\",role=\"'first second'\"")?;
    let identified = first_link(&identified)?;
    assert_eq!(link_id_attr(identified.id()), " id=\"'explicit'\"");
    assert_eq!(
        link_class_attr(identified.roles(), true),
        " class=\"bare 'first second'\""
    );
    let duplicated = link("role=\"duplicate duplicate\"")?;
    assert_eq!(
        link_class_attr(first_link(&duplicated)?.roles(), false),
        " class=\"duplicate duplicate\""
    );
    let bare = parse_inline("link:destination[label]", &Options::default())?;
    let bare = first_link(&bare)?;
    assert_eq!(link_id_attr(bare.id()), "");
    assert_eq!(link_class_attr(bare.roles(), false), "");
    assert_eq!(link_class_attr(bare.roles(), true), " class=\"bare\"");
    Ok(())
}

#[test]
fn media_link_controls_keep_their_own_window_and_option_rules() -> Result<(), TestError> {
    let image = |window: &Option<Window>, options: &str| {
        let options = format!("opts=\"{options}\"");
        match window {
            None => parse(&format!("image::sample.png[target=alias,{options}]\n")),
            Some(Window::Written(window)) => parse(&format!(
                "image::sample.png[{window},target=alias,{options}]\n"
            )),
            Some(Window::Unset(value)) => defaulted_block(
                defaults([
                    ("window", value.clone()),
                    ("target", AttributeValue::from("alias")),
                ]),
                move || BlockBuilder::image("sample.png").with_attributes(options.clone()),
            ),
        }
    };
    for (window, expected) in [
        (None, " rel=\"nofollow\""),
        (
            Some(Window::Unset(AttributeValue::Bool(false))),
            " rel=\"nofollow\"",
        ),
        (
            Some(Window::Unset(AttributeValue::None)),
            " rel=\"nofollow\"",
        ),
        (Some(Window::Written("window=\"\"")), " rel=\"nofollow\""),
        (
            Some(Window::Written("window=\"''\"")),
            " target=\"''\" rel=\"nofollow noopener\"",
        ),
        (
            Some(Window::Written("window=\"'_blank'\"")),
            " target=\"'_blank'\" rel=\"nofollow noopener\"",
        ),
        (
            Some(Window::Written("window=\"'review'\"")),
            " target=\"'review'\" rel=\"nofollow noopener\"",
        ),
    ] {
        let both = image(&window, "nofollow,noopener")?;
        let both = first_image(&both)?;
        assert_eq!(
            both.metadata().options().iter().collect::<Vec<_>>(),
            ["nofollow", "noopener"]
        );
        assert_eq!(
            image_link_control_attributes(both.metadata().attributes(), both.metadata().options()),
            expected
        );
        let noopener = image(&window, "noopener")?;
        let noopener = first_image(&noopener)?;
        assert_eq!(
            noopener.metadata().options().iter().collect::<Vec<_>>(),
            ["noopener"]
        );
        if expected == " rel=\"nofollow\"" {
            assert_eq!(
                image_link_control_attributes(
                    noopener.metadata().attributes(),
                    noopener.metadata().options()
                ),
                ""
            );
        }
    }
    Ok(())
}

#[test]
fn tooltip_attributes_keep_absent_and_present_empty_content_distinct() -> Result<(), TestError> {
    let empty = parse_inline("", &Options::default())?;
    assert_eq!(empty.content().inlines().count(), 0);
    assert_eq!(tooltip_attribute(None), "");
    assert_eq!(tooltip_attribute(Some(empty.content())), " title=\"\"");
    Ok(())
}

#[test]
fn hyperlink_options_control_rel_without_changing_window_fallbacks() -> Result<(), TestError> {
    for (window, options, expected) in [
        (None, "nofollow", " rel=\"nofollow\""),
        (None, "noopener", ""),
        (
            Some("_blank"),
            "nofollow",
            " target=\"_blank\" rel=\"nofollow noopener\"",
        ),
        (
            Some("reading"),
            "noopener",
            " target=\"reading\" rel=\"noopener\"",
        ),
        (
            Some("reading"),
            "nofollow",
            " target=\"reading\" rel=\"nofollow\"",
        ),
        (
            Some("reading"),
            "nofollow,noopener,unknown",
            " target=\"reading\" rel=\"nofollow noopener\"",
        ),
        (Some(""), "nofollow", " rel=\"nofollow\""),
        (
            Some("review\" & <pane>"),
            "",
            " target=\"review&quot; &amp; &lt;pane&gt;\"",
        ),
    ] {
        let attributes = window
            .map(|window| format!("window='{window}'"))
            .into_iter()
            .chain((!options.is_empty()).then(|| format!("opts=\"{options}\"")))
            .collect::<Vec<_>>()
            .join(",");
        let parsed = link(&attributes)?;
        let parsed = first_link(&parsed)?;
        assert_eq!(
            parsed.attributes().get("window"),
            window.map(AttributeValueRef::Text)
        );
        assert_eq!(link_control_attributes(parsed.attributes()), expected);
    }
    Ok(())
}

#[test]
fn shared_scalar_reads_preserve_decoded_text() -> Result<(), TestError> {
    for (align, value) in [
        ("\"\"", ""),
        ("\"'\"", "'"),
        ("'\"'", "\""),
        ("\"'literal'\"", "'literal'"),
        ("'\"literal\"'", "\"literal\""),
        ("'\"α\"tail'", "\"α\"tail"),
        ("\"é😀 & <pane>\"", "é😀 & <pane>"),
    ] {
        let parsed = parse(&format!("image::sample.png[align={align}]\n"))?;
        assert_eq!(
            first_image(&parsed)?
                .metadata()
                .attributes()
                .get("align")
                .and_then(AttributeValueRef::as_str),
            Some(value)
        );
    }
    Ok(())
}
