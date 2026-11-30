//! Prepared UI and reference edits preserve content and registration snapshots.

use acdc_parser::{
    CompatibilityMode, Location, Options,
    ast::{ButtonRef, ContentRef, InlineKind, KeyboardShortcutRef, MenuPathRef},
    edit::{Button, Content, InlineNode, KeyboardShortcut, MenuPath, Plain},
};
use stats_alloc::Region;

use super::ALLOCATOR;

type Error = Box<dyn std::error::Error>;

fn label(text: &str) -> Content<'_> {
    Content::new(vec![InlineNode::Plain(Plain::new(
        text,
        Location::default(),
    ))])
}

fn text(content: ContentRef<'_>) -> Result<String, Error> {
    content
        .inlines()
        .map(|node| {
            if let InlineKind::Plain(plain) = node.kind() {
                Ok(plain.text().to_owned())
            } else {
                Err(format!("expected prepared plain content: {node:?}").into())
            }
        })
        .collect()
}

fn button_transfers_prepared_label_without_parsing() -> Result<(), Error> {
    let authored = String::from("*Save* {entry} footnote:[literal]");
    let mut inlines = Vec::with_capacity(2);
    inlines.push(InlineNode::Plain(Plain::new(
        &authored,
        Location::default(),
    )));
    let pointer = inlines.as_ptr();
    let mut button = Button::new(Content::new(inlines), Location::default());
    assert_eq!(text(ButtonRef::from(&button).label())?, authored);
    let old = button.replace_label(Content::default()).into_inlines();
    assert_eq!(old.as_ptr(), pointer);
    assert!(ButtonRef::from(&button).label().is_empty());
    let mut old = old;
    old.push(InlineNode::Plain(Plain::new("!", Location::default())));
    assert_eq!(old.as_ptr(), pointer);
    button.replace_label(Content::new(old));
    assert_eq!(
        text(ButtonRef::from(&button).label())?,
        format!("{authored}!")
    );
    Ok(())
}

fn menu_target_and_item_transfers_preserve_empty_positions() -> Result<(), Error> {
    let mut items = Vec::with_capacity(4);
    items.extend([label("Open"), Content::default(), label("Close")]);
    let pointer = items.as_ptr();
    let mut menu = MenuPath::new(label("File"), items, Location::default());
    assert_eq!(text(MenuPathRef::from(&menu).target())?, "File");
    assert_eq!(
        MenuPathRef::from(&menu)
            .items()
            .map(text)
            .collect::<Result<Vec<_>, _>>()?,
        ["Open", "", "Close"]
    );
    let target = menu.replace_target(Content::default());
    assert_eq!(text(ContentRef::from(&target))?, "File");
    assert!(MenuPathRef::from(&menu).target().is_empty());
    menu.items_mut().push(label("Save"));
    let items = std::mem::take(menu.items_mut());
    assert_eq!(items.as_ptr(), pointer);
    assert_eq!(items.len(), 4);
    assert_eq!(MenuPathRef::from(&menu).items().count(), 0);
    let empty = std::mem::replace(menu.items_mut(), items);
    assert_eq!(empty, []);
    assert_eq!(
        MenuPathRef::from(&menu)
            .items()
            .map(text)
            .collect::<Result<Vec<_>, _>>()?,
        ["Open", "", "Close", "Save"]
    );
    Ok(())
}

fn keyboard_transfers_prepared_keys_without_splitting() -> Result<(), Error> {
    let mut keys = Vec::with_capacity(4);
    keys.extend([label("Ctrl+Alt"), Content::default(), label("É")]);
    let pointer = keys.as_ptr();
    let mut keyboard = KeyboardShortcut::new(keys, Location::default());
    keyboard.keys_mut().push(label("Enter"));
    let keys = std::mem::take(keyboard.keys_mut());
    assert_eq!(keys.as_ptr(), pointer);
    assert_eq!(KeyboardShortcutRef::from(&keyboard).keys().count(), 0);
    assert_eq!(std::mem::replace(keyboard.keys_mut(), keys), []);
    assert_eq!(
        KeyboardShortcutRef::from(&keyboard)
            .keys()
            .map(text)
            .collect::<Result<Vec<_>, _>>()?,
        ["Ctrl+Alt", "", "É", "Enter"]
    );
    Ok(())
}

fn selected_ui_copies_keep_originals_and_source_lifetimes() -> Result<(), Error> {
    let input = String::from("Shared *literal*");
    {
        let button = Button::new(label(&input), Location::default());
        let menu = MenuPath::new(label(&input), vec![label(&input)], Location::default());
        let keyboard = KeyboardShortcut::new(vec![label(&input)], Location::default());
        let mut copied_button = Button::from(ButtonRef::from(&button));
        let copied_menu = MenuPath::from(MenuPathRef::from(&menu));
        let copied_keyboard = KeyboardShortcut::from(KeyboardShortcutRef::from(&keyboard));
        assert_eq!(copied_button, button);
        assert_eq!(copied_menu, menu);
        assert_eq!(copied_keyboard, keyboard);
        let button_label = copied_button.replace_label(Content::default());
        let menu_items = copied_menu.items();
        let keys = copied_keyboard.keys();
        assert_eq!(text(ButtonRef::from(&button).label())?, input);
        assert_eq!(MenuPathRef::from(&menu).items().count(), 1);
        assert_eq!(KeyboardShortcutRef::from(&keyboard).keys().count(), 1);
        assert_eq!(text(ContentRef::from(&button_label))?, input);
        assert_eq!(
            menu_items
                .iter()
                .map(ContentRef::from)
                .map(text)
                .collect::<Result<Vec<_>, _>>()?,
            [input.as_str()]
        );
        assert_eq!(
            keys.iter()
                .map(ContentRef::from)
                .map(text)
                .collect::<Result<Vec<_>, _>>()?,
            [input.as_str()]
        );
    }
    let (button, menu, keyboard) = {
        let mut button = Button::new(label(&input), Location::default());
        let mut menu = MenuPath::new(label(&input), vec![label(&input)], Location::default());
        let mut keyboard = KeyboardShortcut::new(vec![label(&input)], Location::default());
        (
            button.replace_label(Content::default()),
            std::mem::take(menu.items_mut()),
            std::mem::take(keyboard.keys_mut()),
        )
    };
    assert_eq!(text(ContentRef::from(&button))?, input);
    assert_eq!(
        menu.iter()
            .map(ContentRef::from)
            .map(text)
            .collect::<Result<Vec<_>, _>>()?,
        [input.as_str()]
    );
    assert_eq!(
        keyboard
            .iter()
            .map(ContentRef::from)
            .map(text)
            .collect::<Result<Vec<_>, _>>()?,
        [input.as_str()]
    );
    Ok(())
}

fn ui_span_edits_leave_child_locations_independent() -> Result<(), Error> {
    let source = "label";
    let child_location = Location::default();
    let mut location = Location::default();
    location.absolute_start = 42;
    location.absolute_end = 49;
    let mut button = Button::new(label(source), child_location.clone());
    let mut menu = MenuPath::new(label(source), vec![label(source)], child_location.clone());
    let mut keyboard = KeyboardShortcut::new(vec![label(source)], child_location.clone());
    button.set_location(location.clone());
    menu.set_location(location.clone());
    keyboard.set_location(location.clone());
    assert_eq!(
        Location::from(ButtonRef::from(&button).location()),
        location
    );
    assert_eq!(
        Location::from(MenuPathRef::from(&menu).location()),
        location
    );
    assert_eq!(
        Location::from(KeyboardShortcutRef::from(&keyboard).location()),
        location
    );
    assert_eq!(
        Location::from(
            ButtonRef::from(&button)
                .label()
                .inlines()
                .next()
                .ok_or("label")?
                .location()
        ),
        child_location
    );
    assert_eq!(
        Location::from(
            MenuPathRef::from(&menu)
                .target()
                .inlines()
                .next()
                .ok_or("target")?
                .location()
        ),
        child_location
    );
    assert_eq!(
        Location::from(
            KeyboardShortcutRef::from(&keyboard)
                .keys()
                .next()
                .ok_or("key")?
                .inlines()
                .next()
                .ok_or("key content")?
                .location()
        ),
        child_location
    );
    Ok(())
}

fn parsed_ui_copies_preserve_native_output_and_nested_content(
    mode: CompatibilityMode,
) -> Result<(), Error> {
    let options = Options::builder()
        .with_compatibility_mode(mode)
        .with_attribute("experimental", "")
        .build()?;
    let parsed = acdc_parser::parse_inline(
        "btn:[*Save*] kbd:[*Ctrl*+Enter] menu:*File*[_Open_ > Close]",
        &options,
    )?;
    let before = serde_json::to_value(parsed.content())?;
    let mut kinds = Vec::new();
    for (index, node) in parsed.content().inlines().enumerate() {
        let owned = if let InlineKind::Button(button) = node.kind() {
            kinds.push("button");
            InlineNode::Button(Button::from(button))
        } else if let InlineKind::KeyboardShortcut(keyboard) = node.kind() {
            kinds.push("keyboard");
            InlineNode::KeyboardShortcut(KeyboardShortcut::from(keyboard))
        } else if let InlineKind::MenuPath(menu) = node.kind() {
            kinds.push("menu");
            InlineNode::MenuPath(MenuPath::from(menu))
        } else {
            continue;
        };
        assert_eq!(
            before.pointer(&format!("/{index}")),
            Some(&serde_json::to_value(owned)?)
        );
    }
    assert_eq!(kinds, ["button", "keyboard", "menu"]);
    assert_eq!(serde_json::to_value(parsed.content())?, before);
    Ok(())
}

fn copying_empty_macro_owners_allocates_nothing() {
    let button = Button::new(Content::default(), Location::default());
    let menu = MenuPath::new(Content::default(), Vec::new(), Location::default());
    let keyboard = KeyboardShortcut::new(Vec::new(), Location::default());
    let xref = acdc_parser::edit::CrossReference::new("target", Location::default());
    let index = acdc_parser::edit::IndexTerm::new(
        acdc_parser::edit::IndexTermKind::Flow(Vec::new().into()),
        Location::default(),
    );
    let region = Region::new(ALLOCATOR);
    let copies = std::hint::black_box((
        Button::from(ButtonRef::from(&button)),
        MenuPath::from(MenuPathRef::from(&menu)),
        KeyboardShortcut::from(KeyboardShortcutRef::from(&keyboard)),
        acdc_parser::edit::CrossReference::from(acdc_parser::ast::CrossReferenceRef::from(&xref)),
        acdc_parser::edit::IndexTerm::from(acdc_parser::ast::IndexTermRef::from(&index)),
    ));
    let allocations = region.change();
    assert_eq!(allocations.allocations, 0);
    assert_eq!(copies.0, button);
    assert_eq!(copies.1, menu);
    assert_eq!(copies.2, keyboard);
    assert_eq!(copies.3, xref);
    assert_eq!(copies.4, index);
}

fn remaining_control_replacement_is_checked_and_atomic() -> Result<(), Error> {
    use acdc_parser::{
        AttributeValue, ElementAttributes,
        edit::{CrossReference, IndexTerm, IndexTermKind, InlineMetadata},
    };
    macro_rules! check {
        ($owner:expr, $reserved:expr, $extensions:expr) => {{
            let mut node = $owner;
            let mut metadata = InlineMetadata::default();
            metadata.roles.push("role");
            *node.metadata_mut() = metadata;
            node.push_option("option");
            node.set_attribute("kept".into(), "value".into())?;
            for name in $reserved {
                let before = node.clone();
                let mut attributes = ElementAttributes::default();
                attributes.set("new".into(), "unapplied".into());
                attributes.set(name.into(), "shadow".into());
                assert_eq!(
                    node.set_attributes(attributes)
                        .err()
                        .ok_or("reserved replacement")?
                        .name,
                    name
                );
                assert_eq!(node, before);
                assert_eq!(
                    node.set_attribute(name.into(), "shadow".into())
                        .err()
                        .ok_or("reserved set")?
                        .name,
                    name
                );
                assert_eq!(
                    node.remove_attribute(name)
                        .err()
                        .ok_or("reserved removal")?
                        .name,
                    name
                );
                assert_eq!(node, before);
            }
            let mut attributes = ElementAttributes::default();
            attributes.set("false".into(), AttributeValue::Bool(false));
            attributes.set("valueless".into(), AttributeValue::None);
            for name in $extensions {
                attributes.set(name.into(), "".into());
            }
            node.set_attributes(attributes)?;
            assert!(!node.attributes().contains_key("kept"));
            assert_eq!(
                node.attributes().get("false"),
                Some(&AttributeValue::Bool(false))
            );
            let controls = node.take_attributes();
            assert_eq!(controls.get("valueless"), Some(&AttributeValue::None));
            assert!(node.attributes().is_empty());
            assert_eq!(
                node.metadata().clone().roles.into_tokens().ok_or("roles")?,
                ["role"]
            );
            assert_eq!(
                node.take_options().into_tokens().ok_or("options")?,
                ["option"]
            );
            assert_eq!(
                std::mem::take(node.metadata_mut())
                    .roles
                    .into_tokens()
                    .ok_or("roles")?,
                ["role"]
            );
            assert_eq!(node.metadata(), &InlineMetadata::default());
        }};
    }
    check!(
        CrossReference::new("target", Location::default()),
        ["xrefstyle", "id", "role", "roles", "opts", "options"],
        ["title", "reftext", "caption_label"]
    );
    check!(
        IndexTerm::new(IndexTermKind::Flow(Vec::new().into()), Location::default()),
        [
            "terms", "see", "see-also", "id", "role", "roles", "opts", "options"
        ],
        ["kind", "relationship", "catalog"]
    );
    Ok(())
}

fn xref_transfers_keep_buffers_source_lifetimes_and_display_snapshots() -> Result<(), Error> {
    use acdc_parser::{XrefCaptionLabel, XrefStyle, ast::CrossReferenceRef, edit::CrossReference};
    let authored = String::from("*label* {entry} footnote:[literal]");
    let destination = String::from("chapter.adoc");
    let (content, options, target) = {
        let mut node = CrossReference::new(&destination, Location::default());
        assert!(!CrossReferenceRef::from(&node).target_is_local());
        node.set_target_is_local(true);
        let mut content = Vec::with_capacity(2);
        content.push(InlineNode::Plain(Plain::new(
            &authored,
            Location::default(),
        )));
        let pointer = content.as_ptr();
        assert!(std::mem::replace(node.text_mut(), content.into()).is_empty());
        node.text_mut()
            .inlines_mut()
            .push(InlineNode::Plain(Plain::new("!", Location::default())));
        let content = std::mem::take(node.text_mut()).into_inlines();
        assert_eq!(content.as_ptr(), pointer);
        assert!(CrossReferenceRef::from(&node).text().is_empty());
        let mut options: Vec<std::borrow::Cow<'_, str>> = Vec::with_capacity(2);
        options.push("first".into());
        let pointer = options.as_ptr();
        assert!(
            node.replace_options(acdc_parser::edit::TokenAssignment::new(options))
                .is_absent()
        );
        node.push_option("");
        let options = node.take_options().into_tokens().ok_or("options")?;
        assert_eq!(options.as_ptr(), pointer);
        node.set_xrefstyle(XrefStyle::Short);
        node.set_caption_label(XrefCaptionLabel::AtReference(""));
        let copied = CrossReference::from(CrossReferenceRef::from(&node));
        assert_eq!(copied, node);
        let target = node.replace_target("other.adoc");
        assert_eq!(CrossReferenceRef::from(&node).target(), "other.adoc");
        assert!(CrossReferenceRef::from(&node).target_is_local());
        assert_eq!(CrossReferenceRef::from(&node).xrefstyle(), XrefStyle::Short);
        assert_eq!(
            CrossReferenceRef::from(&node).caption_label(),
            XrefCaptionLabel::AtReference("")
        );
        node.set_target_is_local(false);
        assert!(!CrossReferenceRef::from(&node).target_is_local());
        (content, options, target)
    };
    assert_eq!(target, destination);
    assert_eq!(options, ["first", ""]);
    assert_eq!(
        text(ContentRef::from(&Content::new(content)))?,
        format!("{authored}!")
    );
    Ok(())
}

fn index_transfers_keep_empty_hierarchy_relationship_and_source_values() -> Result<(), Error> {
    use acdc_parser::{
        ast::IndexTermRef,
        edit::{IndexTerm, IndexTermKind, IndexTermRelationship},
    };
    let authored = String::from("*Term* {entry}");
    let (kind, relationship) = {
        let term = vec![InlineNode::Plain(Plain::new(
            &authored,
            Location::default(),
        ))];
        let pointer = term.as_ptr();
        let mut node = IndexTerm::new(IndexTermKind::Flow(term.into()), Location::default());
        let kind = node.replace_kind(IndexTermKind::Concealed {
            term: Vec::new().into(),
            secondary: Some(Vec::new().into()),
            tertiary: None,
        });
        let kind = if let IndexTermKind::Flow(term) = kind {
            let term = term.into_inlines();
            assert_eq!(term.as_ptr(), pointer);
            IndexTermKind::Flow(term.into())
        } else {
            return Err("flow transfer".into());
        };
        let read = IndexTermRef::from(&node);
        assert!(!read.is_visible());
        assert!(read.term().is_empty());
        assert!(
            read.secondary()
                .ok_or("present empty secondary")?
                .is_empty()
        );
        assert!(read.tertiary().is_none());
        let target = vec![InlineNode::Plain(Plain::new(
            &authored,
            Location::default(),
        ))];
        let pointer = target.as_ptr();
        assert!(
            node.replace_relationship(Some(IndexTermRelationship::See {
                target: target.into()
            }))
            .is_none()
        );
        let relationship = node.take_relationship().ok_or("relationship")?;
        let relationship = if let IndexTermRelationship::See { target } = relationship {
            let target = target.into_inlines();
            assert_eq!(target.as_ptr(), pointer);
            IndexTermRelationship::See {
                target: target.into(),
            }
        } else {
            return Err("see transfer".into());
        };
        assert!(IndexTermRef::from(&node).relationship().is_none());
        (kind, relationship)
    };
    if let IndexTermKind::Flow(term) = kind {
        assert_eq!(
            text(ContentRef::from(&Content::new(term.into_inlines())))?,
            authored
        );
    } else {
        return Err("flow".into());
    }
    if let IndexTermRelationship::See { target } = relationship {
        assert_eq!(
            text(ContentRef::from(&Content::new(target.into_inlines())))?,
            authored
        );
    } else {
        return Err("see".into());
    }
    Ok(())
}

fn selected_index_copies_keep_registered_labels_after_display_edits(
    mode: CompatibilityMode,
) -> Result<(), Error> {
    use acdc_parser::{
        ast::{BlockKind, IndexTermRef},
        edit::{IndexTerm, IndexTermKind},
    };
    let parsed = acdc_parser::parse(
        include_str!("../../fixtures/tests/subs_index_control_snapshots.adoc"),
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let before = serde_json::to_value(parsed.document())?;
    let mut snapshots = 0;
    for block in parsed.document().blocks() {
        let BlockKind::Paragraph(paragraph) = block.kind() else {
            continue;
        };
        for inline in paragraph.content().inlines() {
            let InlineKind::IndexTerm(term) = inline.kind() else {
                continue;
            };
            let catalog = Content::from(term.catalog().term());
            let displayed = Content::from(term.term());
            let mut copied = IndexTerm::from(term);
            assert_eq!(Content::from(IndexTermRef::from(&copied).term()), displayed);
            assert_eq!(
                Content::from(IndexTermRef::from(&copied).catalog().term()),
                catalog
            );
            if displayed != catalog {
                snapshots += 1;
            }
            copied.replace_kind(IndexTermKind::Flow(
                vec![InlineNode::Plain(Plain::new("Edited", Location::default()))].into(),
            ));
            assert_eq!(
                Content::from(IndexTermRef::from(&copied).catalog().term()),
                catalog
            );
        }
    }
    assert!(snapshots > 0);
    assert_eq!(serde_json::to_value(parsed.document())?, before);
    Ok(())
}

pub(super) fn trials() -> Vec<libtest_mimic::Trial> {
    trials! {
        tests: [button_transfers_prepared_label_without_parsing, menu_target_and_item_transfers_preserve_empty_positions, keyboard_transfers_prepared_keys_without_splitting, selected_ui_copies_keep_originals_and_source_lifetimes, ui_span_edits_leave_child_locations_independent, copying_empty_macro_owners_allocates_nothing, remaining_control_replacement_is_checked_and_atomic, xref_transfers_keep_buffers_source_lifetimes_and_display_snapshots, index_transfers_keep_empty_hierarchy_relationship_and_source_values],
        modes: [parsed_ui_copies_preserve_native_output_and_nested_content, selected_index_copies_keep_registered_labels_after_display_edits],
    }
}
