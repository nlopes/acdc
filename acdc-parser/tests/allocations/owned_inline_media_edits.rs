//! Prepared image and icon edits keep content separate from checked macro controls.

use std::{borrow::Cow, hint::black_box};

use acdc_parser::{
    AttributeValue, CompatibilityMode, ElementAttributes, Location, Options, Position,
    ast::{
        AttributeValueRef, BlockKind, ContentRef, IconRef, InlineImageRef, InlineKind, SourceKind,
    },
    edit::{
        Content, ElementId, Icon, InlineImage, InlineMetadata, InlineNode, Plain, Source,
        TokenAssignment,
    },
    parse,
};
use stats_alloc::Region;

use super::ALLOCATOR;

type Error = Box<dyn std::error::Error>;

macro_rules! all_media {
    ($check:ident) => {
        $check!(InlineImage, InlineImageRef, Image, replace_source, source);
        $check!(Icon, IconRef, Icon, replace_target, target);
    };
}

fn plain(text: &str) -> InlineNode<'_> {
    InlineNode::Plain(Plain::new(text, Location::default()).with_escaped(true))
}

fn media_labels_transfer_without_formatting_or_losing_empty_presence() -> Result<(), Error> {
    let source = String::from("{unexpanded} *prepared*");
    macro_rules! check {
        ($owner:ident, $read:ident, $variant:ident, $replace:ident, $source:ident) => {
            let nodes = vec![plain(&source)];
            let pointer = nodes.as_ptr();
            let (alt, tooltip) = {
                let mut node = $owner::new(Source::name("target"), Location::default());
                assert!($read::from(&node).alt().is_none());
                assert!($read::from(&node).tooltip().is_none());
                node.set_alt(Some(Content::new(nodes)));
                node.set_tooltip(Some(Content::default()));
                assert!(
                    $read::from(&node)
                        .tooltip()
                        .is_some_and(ContentRef::is_empty)
                );
                (node.take_alt(), node.take_tooltip())
            };
            let alt = alt.ok_or("alt")?.into_inlines();
            assert_eq!(alt.as_ptr(), pointer);
            assert_eq!(alt, [plain(&source)]);
            assert_eq!(tooltip, Some(Content::default()));
        };
    }
    all_media!(check);
    Ok(())
}

fn media_bulk_controls_are_checked_atomically_with_all_reserved_aliases() -> Result<(), Error> {
    macro_rules! check {
        ($owner:ident, $read:ident, $variant:ident, $replace:ident, $source:ident) => {
            let mut node = $owner::new(Source::name("target"), Location::default());
            node.set_attribute("width".into(), AttributeValue::from("12"))?;
            node.set_alt(Some(Content::default()));
            node.set_tooltip(Some(Content::new(vec![plain("Tooltip")])));
            node.replace_options(vec!["first", "first", ""]);
            let mut metadata = InlineMetadata::default();
            metadata.id = Some(ElementId::new("id", Location::default()));
            metadata.roles = vec!["one", "two"].into();
            *node.metadata_mut() = metadata;
            for key in ["alt", "title", "id", "role", "roles", "opts", "options"] {
                let before = node.clone();
                let mut attributes = ElementAttributes::default();
                attributes.set("height".into(), AttributeValue::from("20"));
                attributes.set(key.into(), AttributeValue::from("invalid"));
                assert_eq!(
                    node.set_attributes(attributes)
                        .err()
                        .map(|error| error.name),
                    Some(key.to_owned())
                );
                assert_eq!(node, before);
                assert!(
                    node.set_attribute(key.into(), AttributeValue::None)
                        .is_err()
                );
                assert_eq!(node, before);
                assert!(node.remove_attribute(key).is_err());
                assert_eq!(node, before);
            }
            let mut attributes = ElementAttributes::default();
            attributes.set("extension".into(), AttributeValue::None);
            attributes.set("empty".into(), AttributeValue::from(""));
            attributes.set("disabled".into(), AttributeValue::Bool(false));
            node.set_attributes(attributes.clone())?;
            let read = $read::from(&node);
            assert_eq!(
                read.attributes().get("extension"),
                Some(AttributeValueRef::None)
            );
            assert_eq!(
                read.attributes().get("empty"),
                Some(AttributeValueRef::Text(""))
            );
            assert_eq!(
                read.attributes().get("disabled"),
                Some(AttributeValueRef::Bool(false))
            );
            assert!(read.attributes().get("width").is_none());
            assert_eq!(node.attributes(), &attributes);
            assert_eq!(node.take_attributes(), attributes);
            assert!(node.attributes().is_empty());
            assert!($read::from(&node).alt().is_some());
            assert_eq!(
                $read::from(&node).options().iter().collect::<Vec<_>>(),
                ["first", "first", ""]
            );
        };
    }
    all_media!(check);
    Ok(())
}

fn media_option_and_metadata_transfers_keep_buffers_and_source_lifetimes() {
    let source = String::from("original");
    let replacement = String::from("replacement");
    macro_rules! check {
        ($owner:ident, $read:ident, $variant:ident, $replace:ident, $source:ident) => {
            let options: Vec<Cow<'_, str>> =
                vec![source.as_str().into(), "".into(), source.as_str().into()];
            let pointer = options.as_ptr();
            let roles: Vec<Cow<'_, str>> = vec![replacement.as_str().into()];
            let roles_pointer = roles.as_ptr();
            let (old, roles) = {
                let mut node = $owner::new(Source::name("target"), Location::default());
                node.replace_options(TokenAssignment::new(options));
                let old = node.replace_options(vec![replacement.as_str()]);
                node.push_option("");
                assert_eq!(
                    node.take_options().into_tokens().unwrap_or_default(),
                    [replacement.as_str(), ""]
                );
                assert!($read::from(&node).options().is_empty());
                let mut metadata = InlineMetadata::default();
                metadata.roles = TokenAssignment::new(roles);
                *node.metadata_mut() = metadata;
                let copy = node.metadata().clone();
                assert_eq!(
                    copy.roles.into_tokens().unwrap_or_default(),
                    [replacement.as_str()]
                );
                let taken = std::mem::take(node.metadata_mut());
                assert!($read::from(&node).roles().is_empty());
                (old, taken.roles)
            };
            let old = old.into_tokens().unwrap_or_default();
            let roles = roles.into_tokens().unwrap_or_default();
            assert_eq!(old.as_ptr(), pointer);
            assert_eq!(old, [source.as_str(), "", source.as_str()]);
            assert_eq!(roles.as_ptr(), roles_pointer);
            assert_eq!(roles, [replacement.as_str()]);
        };
    }
    all_media!(check);
}

fn media_target_replacement_keeps_original_url_spelling_and_does_not_fetch() -> Result<(), Error> {
    let source = String::from("HTTPS://example.invalid/a?key=Value#part");
    // SourceUrl accepts the original spelling; prepared replacement does not classify it again.
    let url = acdc_parser::edit::SourceUrl::new(&source)?;
    macro_rules! check {
        ($owner:ident, $read:ident, $variant:ident, $replace:ident, $source:ident) => {
            let old = {
                let mut node = $owner::new(Source::name("old"), Location::default());
                assert_eq!(node.$replace(Source::Url(url.clone())), Source::name("old"));
                assert_eq!(
                    $read::from(&node).$source().kind(),
                    SourceKind::Url(source.as_str())
                );
                node.$replace(Source::name("new"))
            };
            assert_eq!(old, Source::Url(url.clone()));
            assert_eq!(old.to_string(), source);
        };
    }
    all_media!(check);
    Ok(())
}

fn media_location_edits_keep_id_and_content_locations() -> Result<(), Error> {
    let original = Location::point(Position::new(2, 3));
    let id_location = Location::point(Position::new(1, 4));
    let replacement = Location::point(Position::new(8, 9));
    macro_rules! check {
        ($owner:ident, $read:ident, $variant:ident, $replace:ident, $source:ident) => {
            let mut node = $owner::new(Source::name("target"), original.clone());
            node.set_alt(Some(Content::new(vec![InlineNode::Plain(Plain::new(
                "Alt",
                original.clone(),
            ))])));
            let mut metadata = InlineMetadata::default();
            metadata.id = Some(ElementId::new("id", id_location.clone()));
            *node.metadata_mut() = metadata;
            node.set_location(replacement.clone());
            let read = $read::from(&node);
            assert_eq!(Location::from(read.location()), replacement);
            assert_eq!(
                read.id().and_then(|id| id.location()).map(Location::from),
                Some(id_location.clone())
            );
            assert_eq!(
                Location::from(
                    read.alt()
                        .ok_or("alt")?
                        .inlines()
                        .next()
                        .ok_or("inline")?
                        .location()
                ),
                original
            );
        };
    }
    all_media!(check);
    Ok(())
}

fn selected_media_copies_keep_native_json_and_do_not_register_edits(
    mode: CompatibilityMode,
) -> Result<(), Error> {
    let parsed = parse(
        "image:bird.svg[Bird,title=Tip,width=12,id=bird,role=one,opts=first,extension=value] icon:heart[2x,alt=Heart,title=Tip,id=heart,role=two,opts=second,extension=icon]",
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let before = serde_json::to_value(parsed.document())?;
    let BlockKind::Paragraph(paragraph) =
        parsed.document().blocks().next().ok_or("paragraph")?.kind()
    else {
        return Err("paragraph".into());
    };
    let mut kinds = Vec::new();
    for (index, inline) in paragraph.content().inlines().enumerate() {
        macro_rules! check {
            ($owner:ident, $read:ident, $variant:ident, $value:expr) => {{
                let original = $owner::from($value);
                let mut copy = $owner::from($value);
                assert_eq!(
                    &serde_json::to_value(InlineNode::$variant(copy.clone().into()))?,
                    before
                        .pointer(&format!("/blocks/0/inlines/{index}"))
                        .ok_or("native inline")?
                );
                copy.set_alt(Some(Content::default()));
                copy.set_tooltip(None);
                drop(std::mem::take(copy.metadata_mut()));
                drop(copy.take_options());
                drop(copy.take_attributes());
                assert_eq!($owner::from($value), original);
                kinds.push(stringify!($owner));
            }};
        }
        if let InlineKind::Image(image) = inline.kind() {
            check!(InlineImage, InlineImageRef, Image, image);
        } else if let InlineKind::Icon(icon) = inline.kind() {
            check!(Icon, IconRef, Icon, icon);
        }
    }
    assert_eq!(kinds, ["InlineImage", "Icon"]);
    assert_eq!(serde_json::to_value(parsed.document())?, before);
    Ok(())
}

fn selected_empty_named_media_copies_allocate_nothing() {
    let image = InlineImage::new(Source::name("image"), Location::default());
    let icon = Icon::new(Source::name("icon"), Location::default());
    let region = Region::new(ALLOCATOR);
    let copies = black_box((
        InlineImage::from(InlineImageRef::from(&image)),
        Icon::from(IconRef::from(&icon)),
    ));
    let stats = region.change();
    assert_eq!(stats.allocations, 0);
    assert_eq!(copies.0, image);
    assert_eq!(copies.1, icon);
}

fn scalar_control_transfers_keep_the_original_name_and_value_lifetimes() -> Result<(), Error> {
    let name = String::from("extension");
    let source = String::from("{unexpanded} *literal*");
    macro_rules! check {
        ($owner:ident, $read:ident, $variant:ident, $replace:ident, $source:ident) => {
            let mut attributes = ElementAttributes::default();
            attributes.set(name.as_str().into(), AttributeValue::from(source.as_str()));
            let pointer = std::ptr::from_ref(attributes.get(&name).ok_or("prepared control")?);
            let transferred = {
                let mut node = $owner::new(Source::name("target"), Location::default());
                node.set_attributes(attributes)?;
                node.take_attributes()
            };
            let value = transferred.get(&name).ok_or("transferred control")?;
            assert_eq!(std::ptr::from_ref(value), pointer);
            assert_eq!(value, &AttributeValue::from(source.as_str()));
            if let AttributeValue::String(text) = value {
                assert_eq!(text.as_ptr(), source.as_ptr());
            } else {
                return Err("expected borrowed scalar text".into());
            }
        };
    }
    all_media!(check);
    Ok(())
}

pub(super) fn trials() -> Vec<libtest_mimic::Trial> {
    trials! {
        tests: [media_labels_transfer_without_formatting_or_losing_empty_presence, media_bulk_controls_are_checked_atomically_with_all_reserved_aliases, media_option_and_metadata_transfers_keep_buffers_and_source_lifetimes, media_target_replacement_keeps_original_url_spelling_and_does_not_fetch, media_location_edits_keep_id_and_content_locations, selected_empty_named_media_copies_allocate_nothing, scalar_control_transfers_keep_the_original_name_and_value_lifetimes],
        modes: [selected_media_copies_keep_native_json_and_do_not_register_edits],
    }
}
