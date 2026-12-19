//! ASG export rejects malformed catalogs that no public API can build.
//!
//! The parser and extension edits derive every catalog, so these states only arise
//! from direct field writes. The exporter keeps validating them as a safety net.

use std::borrow::Cow;

use crate::{Document, FootnoteDefinition, ReferenceTarget};

fn set_footnotes<'a>(
    document: &mut Document<'a>,
    footnotes: impl IntoIterator<Item = FootnoteDefinition<'a>>,
) {
    document.footnotes = footnotes.into_iter().collect();
}

fn set_references<'a, K: Into<Cow<'a, str>>>(
    document: &mut Document<'a>,
    references: impl IntoIterator<Item = (K, ReferenceTarget<'a>)>,
) {
    document.references = references
        .into_iter()
        .map(|(id, reference)| (id.into(), reference))
        .collect();
}

mod footnotes {
    use super::set_footnotes;
    use crate::{
        Block, Document, Footnote, FootnoteDefinition, InlineNode, Location, Paragraph, Plain, asg,
    };
    use serde_json::json;

    type Error = Box<dyn std::error::Error + Send + Sync>;

    fn document(
        notes: Vec<FootnoteDefinition<'static>>,
        occurrences: Vec<Footnote<'static>>,
    ) -> Document<'static> {
        let mut document = Document::default();
        set_footnotes(&mut document, notes);
        document
            .blocks
            .editable_nodes_mut()
            .push(Block::Paragraph(Paragraph::new(
                occurrences
                    .into_iter()
                    .map(|note| InlineNode::Footnote(Box::new(note)))
                    .collect::<Vec<_>>(),
                Location::default(),
            )));
        document
    }

    #[test]
    fn empty_and_catalog_only_definitions_keep_number_and_presence() -> Result<(), Error> {
        let mut definition = FootnoteDefinition::new(Vec::new(), 7, Location::default());
        definition.replace_id("empty");
        let mut note = Footnote::new(Vec::new(), 7, Location::default());
        note.replace_id("empty");
        let document = document(
            vec![definition.clone()],
            vec![
                note,
                Footnote::reference(7, Location::default()).with_id("empty"),
                Footnote::reference(0, Location::default()).with_id("empty"),
            ],
        );
        let value = asg::export_document_with_profile((&document).into(), asg::Profile::Acdc)?;
        assert_eq!(
            value.get("footnotes"),
            Some(&json!([{"number":7,"id":"empty","inlines":[]}]))
        );
        assert_eq!(
            value.pointer("/blocks/0/inlines/0/form"),
            Some(&json!("definition"))
        );
        assert_eq!(
            value.pointer("/blocks/0/inlines/1/form"),
            Some(&json!("reference"))
        );
        assert_eq!(value.pointer("/blocks/0/inlines/2/number"), Some(&json!(0)));
        let mut only = Document::default();
        set_footnotes(&mut only, [definition]);
        let only = asg::export_document_with_profile((&only).into(), asg::Profile::Acdc)?;
        assert_eq!(only.get("footnotes"), value.get("footnotes"));
        Ok(())
    }

    #[test]
    fn stale_and_duplicate_registrations_reject_without_repair() -> Result<(), Error> {
        let definition = FootnoteDefinition::new(Vec::new(), 1, Location::default());
        let text = vec![InlineNode::Plain(Plain::new(
            "Different",
            Location::default(),
        ))];
        for document in [
            document(
                Vec::new(),
                vec![Footnote::new(Vec::new(), 1, Location::default())],
            ),
            document(
                vec![definition.clone()],
                vec![Footnote::new(text, 1, Location::default())],
            ),
            document(vec![definition.clone(), definition], Vec::new()),
            document(
                vec![FootnoteDefinition::new(Vec::new(), 0, Location::default())],
                Vec::new(),
            ),
            document(
                vec![
                    FootnoteDefinition::new(
                        vec![InlineNode::Footnote(Box::new(Footnote::reference(
                            2,
                            Location::default(),
                        )))],
                        1,
                        Location::default(),
                    ),
                    FootnoteDefinition::new(
                        vec![InlineNode::Footnote(Box::new(Footnote::reference(
                            1,
                            Location::default(),
                        )))],
                        2,
                        Location::default(),
                    ),
                ],
                Vec::new(),
            ),
        ] {
            let before = serde_json::to_value(&document)?;
            assert!(
                matches!(asg::export_document_with_profile((&document).into(),asg::Profile::Acdc),Err(asg::Error::Unsupported{path,..}) if path.starts_with("/footnotes"))
            );
            assert_eq!(serde_json::to_value(&document)?, before);
        }
        Ok(())
    }
}

mod icons {
    use super::set_footnotes;
    use crate::{
        AttributeValue, Block, Document, Footnote, FootnoteDefinition, Icon, InlineNode, Location,
        Options, Paragraph, Source, asg, parse,
    };
    use serde_json::Value;

    type Error = Box<dyn std::error::Error + Send + Sync>;

    fn export(document: &Document<'_>) -> Result<Value, asg::Error> {
        asg::export_document_with_profile(document.into(), asg::Profile::Acdc)
    }

    #[test]
    fn canonical_note_icon_errors_and_strict_rejection_remain_explicit() -> Result<(), Error> {
        let mut icon = Icon::new(Source::name("star"), Location::default());
        icon.set_attribute("custom".into(), AttributeValue::Bool(false))?;
        let mut document = Document::default();
        set_footnotes(
            &mut document,
            [FootnoteDefinition::new(
                vec![InlineNode::Icon(Box::new(icon))],
                1,
                Location::default(),
            )],
        );
        document
            .blocks
            .editable_nodes_mut()
            .push(Block::Paragraph(Paragraph::new(
                vec![InlineNode::Footnote(Box::new(Footnote::reference(
                    1,
                    Location::default(),
                )))],
                Location::default(),
            )));
        assert!(
            matches!(export(&document), Err(asg::Error::Unsupported{path,..}) if path == "/footnotes/0/inlines/0/metadata/attributes/custom")
        );
        let parsed = parse("icon:star[]", &Options::default())?;
        assert!(
            matches!(asg::export_document(parsed.document()), Err(asg::Error::Unsupported{path,construct:Some("icon"),..}) if path == "/blocks/0/inlines/0")
        );
        Ok(())
    }
}

mod integration {
    use super::{set_footnotes, set_references};
    use crate::{
        Anchor, Block, Content, Document, Footnote, FootnoteDefinition, IndexTerm, IndexTermKind,
        InlineNode, Location, Options, Paragraph, Plain, asg, parse,
    };
    use serde_json::{Value, json};

    type Error = Box<dyn std::error::Error + Send + Sync>;

    fn text(value: &'static str) -> Vec<InlineNode<'static>> {
        vec![InlineNode::Plain(Plain::new(value, Location::default()))]
    }

    fn note(number: u32, id: Option<&'static str>) -> InlineNode<'static> {
        let mut note = Footnote::reference(number, Location::default());
        if let Some(id) = id {
            note.replace_id(id);
        }
        InlineNode::Footnote(Box::new(note))
    }

    fn document(content: Vec<InlineNode<'static>>) -> Document<'static> {
        let mut document = Document::default();
        document
            .blocks
            .editable_nodes_mut()
            .push(Block::Paragraph(Paragraph::new(
                content,
                Location::default(),
            )));
        document
    }

    fn captured(content: Vec<InlineNode<'static>>) -> InlineNode<'static> {
        let mut term = IndexTerm::new(IndexTermKind::Flow(content.into()), Location::default());
        term.replace_kind(IndexTermKind::Flow(text("Current").into()));
        InlineNode::IndexTerm(Box::new(term))
    }

    fn export(document: &Document<'_>) -> Result<Value, asg::Error> {
        asg::export_document_with_profile(document.into(), asg::Profile::Acdc)
    }

    #[test]
    fn captured_footnotes_require_matching_canonical_links() {
        for (number, id, definitions, suffix) in [
            (7, Some("note"), Vec::new(), "number"),
            (
                7,
                Some("other"),
                vec![FootnoteDefinition::new(Vec::new(), 7, Location::default())],
                "id",
            ),
        ] {
            let mut document = document(vec![captured(vec![note(number, id)])]);
            set_footnotes(&mut document, definitions);
            assert!(
                matches!(export(&document), Err(asg::Error::Unsupported{path,construct:Some("footnote"),..}) if path == format!("/blocks/0/inlines/0/catalog/term/0/{suffix}"))
            );
        }
        let definition =
            InlineNode::Footnote(Box::new(Footnote::new(Vec::new(), 0, Location::default())));
        assert!(
            matches!(export(&document(vec![captured(vec![definition])])), Err(asg::Error::Unsupported{path,..}) if path == "/blocks/0/inlines/0/catalog/term/0/number")
        );
    }

    #[test]
    fn historical_bodies_do_not_replace_canonical_bodies_or_resolve_zero() -> Result<(), Error> {
        let mut old = Footnote::new(text("Old"), 7, Location::default());
        old.replace_id("note");
        let mut definition = FootnoteDefinition::new(text("Canonical"), 7, Location::default());
        definition.replace_id("note");
        let mut document = document(vec![captured(vec![
            InlineNode::Footnote(Box::new(old)),
            note(0, Some("unresolved")),
        ])]);
        set_footnotes(&mut document, [definition]);
        let before = serde_json::to_value(&document)?;
        let value = export(&document)?;
        assert_eq!(
            value.pointer("/footnotes/0/inlines/0/value"),
            Some(&json!("Canonical"))
        );
        assert_eq!(
            value.pointer("/blocks/0/inlines/0/catalog/term/0/number"),
            Some(&json!(7))
        );
        assert!(
            value
                .pointer("/blocks/0/inlines/0/catalog/term/0/inlines")
                .is_none()
        );
        assert_eq!(
            value.pointer("/blocks/0/inlines/0/catalog/term/1/number"),
            Some(&json!(0))
        );
        assert_eq!(serde_json::to_value(&document)?, before);
        Ok(())
    }

    #[test]
    fn independent_labels_and_extra_anchors_cannot_hide_dangling_notes() -> Result<(), Error> {
        let parsed = parse("[#target]\nBody.", &Options::default())?;
        let primary = parsed
            .document()
            .references()
            .get("target")
            .ok_or("target")?
            .model();
        let mut alias = primary.clone();
        alias.set_xreflabel(Some(Content::new(vec![note(9, Some("missing"))])));
        let mut value = Document::from(parsed.document());
        set_references(&mut value, [("target", primary), ("alias/~", alias)]);
        assert!(
            matches!(export(&value), Err(asg::Error::Unsupported{path,..}) if path == "/references/alias~1~0/reftext/0/number")
        );
        let mut paragraph = Paragraph::new(Vec::new(), Location::default());
        let metadata = paragraph.metadata_mut();
        metadata.id = Some(Box::new(Anchor::new("primary", Location::default())));
        metadata.reftext = Some(Content::new(text("Selected")));
        metadata.anchors = vec![
            Anchor::new("extra", Location::default())
                .with_reftext(Some(Content::new(vec![note(9, Some("missing"))]))),
        ];
        let mut value = Document::default();
        value
            .blocks
            .editable_nodes_mut()
            .push(Block::Paragraph(paragraph));
        let result = export(&value);
        assert!(
            matches!(&result, Err(asg::Error::Unsupported{path,..}) if path == "/footnotes"),
            "{result:?}"
        );
        Ok(())
    }
}

mod reference_graph {
    use super::set_references;
    use crate::{
        Anchor, Block, Content, DescriptionList, DescriptionListItem, Document, InlineNode,
        Location, Options, Plain, ReferenceTarget, asg, parse,
    };
    use serde_json::{Value, json};

    type Error = Box<dyn std::error::Error + Send + Sync>;

    fn text(value: &'static str) -> Content<'static> {
        Content::new(vec![InlineNode::Plain(Plain::new(
            value,
            Location::default(),
        ))])
    }

    #[test]
    fn prepared_alias_labels_keep_absent_empty_and_formatted_meanings() -> Result<(), Error> {
        let parsed = parse(
            "[#target,reftext='Primary']\n.Titled\nBody.",
            &Options::default(),
        )?;
        for label in [None, Some(Content::default()), Some(text("*literal*"))] {
            let primary = parsed
                .document()
                .references()
                .get("target")
                .ok_or("primary")?
                .model();
            let mut alias = primary.clone();
            alias.set_xreflabel(label.clone());
            alias.set_location(Location::default());
            let mut document = Document::from(parsed.document());
            set_references(&mut document, [("target", primary), ("alias/~", alias)]);
            let before = serde_json::to_value(&document)?;
            let value = asg::export_document_with_profile((&document).into(), asg::Profile::Acdc)?;
            assert_eq!(
                value.pointer("/references/alias~1~0/target"),
                Some(&json!("target"))
            );
            assert_eq!(
                value.pointer("/references/alias~1~0/owner"),
                Some(&json!("/blocks/0"))
            );
            let expected = match label {
                None => Value::Null,
                Some(label) if label.is_empty() => json!([]),
                Some(_) => json!([{"name":"text","type":"string","value":"*literal*"}]),
            };
            assert_eq!(
                value.pointer("/references/alias~1~0/reftext"),
                Some(&expected)
            );
            assert!(value.pointer("/references/alias~1~0/location").is_none());
            assert_eq!(serde_json::to_value(&document)?, before);
            assert!(asg::export_document((&document).into()).is_err());
        }
        Ok(())
    }

    #[test]
    fn description_item_declarations_keep_separate_registered_labels() -> Result<(), Error> {
        let mut term = crate::DescriptionListTerm::new(Vec::new(), "::", Location::default());
        *term.anchors_mut() = vec![
            Anchor::new("first", Location::default()).with_reftext(Some(text("First"))),
            Anchor::new("second", Location::default()).with_reftext(Some(text("Second"))),
        ];
        let mut document = Document::default();
        document
            .blocks
            .editable_nodes_mut()
            .push(Block::DescriptionList(DescriptionList::new(
                vec![DescriptionListItem::new(vec![term], Location::default())],
                Location::default(),
            )));
        set_references(
            &mut document,
            [
                ("first", {
                    let mut reference = ReferenceTarget::new("first", Location::default());
                    reference.set_xreflabel(Some(text("First")));
                    reference
                }),
                ("second", {
                    let mut reference = ReferenceTarget::new("second", Location::default());
                    reference.set_xreflabel(Some(text("Second")));
                    reference
                }),
            ],
        );
        let value = asg::export_document_with_profile((&document).into(), asg::Profile::Acdc)?;
        for (id, owner, label) in [
            ("first", "/blocks/0/items/0/term_metadata/0", "First"),
            (
                "second",
                "/blocks/0/items/0/term_metadata/0/anchors/0",
                "Second",
            ),
        ] {
            assert_eq!(
                value.pointer(&format!("/references/{id}/owner")),
                Some(&json!(owner))
            );
            assert_eq!(
                value.pointer(&format!("{owner}/reftext/0/value")),
                Some(&json!(label))
            );
        }
        Ok(())
    }

    #[test]
    fn dangling_aliases_and_stale_primary_labels_are_rejected() -> Result<(), Error> {
        let parsed = parse("[#target]\n.Titled\nBody.", &Options::default())?;
        for (key, target, title) in [
            ("alias", "missing", Some(text("Titled"))),
            ("target", "target", Some(text("Stale"))),
        ] {
            let mut document = Document::from(parsed.document());
            let mut reference = ReferenceTarget::new(target, Location::default());
            reference.set_title(title);
            set_references(&mut document, [(key, reference)]);
            assert!(
                matches!(asg::export_document_with_profile((&document).into(), asg::Profile::Acdc),
                Err(asg::Error::Unsupported{path,..}) if path == format!("/references/{key}"))
            );
        }
        let mut document = Document::from(parsed.document());
        let mut reference = parsed
            .document()
            .references()
            .get("target")
            .ok_or("target")?
            .model();
        reference.set_xreflabel(Some(text("Stale")));
        set_references(&mut document, [("target", reference)]);
        assert!(
            matches!(asg::export_document_with_profile((&document).into(), asg::Profile::Acdc),
            Err(asg::Error::Unsupported{path,..}) if path == "/references/target")
        );
        Ok(())
    }
}

mod reference_identity {
    use crate::{Document, Options, asg, ast::DocumentRef, parse};

    type Error = Box<dyn std::error::Error + Send + Sync>;

    #[test]
    fn checked_asg_export_rejects_a_reference_with_a_different_canonical_target()
    -> Result<(), Error> {
        let parsed = parse("[#target]\nA paragraph.\n", &Options::default())?;
        let mut document = Document::from(parsed.document());
        asg::export_document(DocumentRef::from(&document))?;
        document
            .references
            .get_mut("target")
            .ok_or("target")?
            .replace_target("other");
        assert!(asg::export_document(DocumentRef::from(&document)).is_err());
        Ok(())
    }
}
