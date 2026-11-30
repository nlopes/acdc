use std::collections::HashSet;

use acdc_parser::{
    ast::{DocumentRef, ElementIdRef, IdOrigin, StructuralRef},
    edit::{Block, Caption, Document},
};
use serde_json::Value;

use super::Error;

// The current TCK compares a smaller graph than regular ASG export. Prepare a
// private copy so caption snapshots and generated identities remain in the AST.
pub(super) fn document(document: DocumentRef<'_>) -> Result<Value, Error> {
    let generated = document
        .descendants()
        .filter_map(|node| {
            if let StructuralRef::Block(block) = node {
                block.id()
            } else {
                None
            }
        })
        .filter(|id| id.origin() == IdOrigin::Generated)
        .map(ElementIdRef::as_str)
        .collect::<HashSet<_>>();
    let mut copy = Document::from(document);
    prepare_blocks(copy.blocks_mut())?;
    let references = copy
        .take_references()
        .map(|(id, mut reference)| {
            let mut caption = reference.take_caption();
            omit_derived_caption(&mut caption);
            reference.set_caption(caption);
            (id, reference)
        })
        .collect::<Vec<_>>();
    copy.set_references(references);
    let mut value = acdc_parser::asg::export_document((&copy).into())?;
    let mut required = HashSet::new();
    reference_targets(&value, &mut required);
    omit_generated_ids(&mut value, &generated, &required);
    Ok(value)
}

fn omit_derived_caption(caption: &mut Option<Caption<'_>>) {
    if matches!(
        caption,
        Some(Caption::Numbered { .. } | Caption::Unnumbered)
    ) {
        *caption = None;
    }
}

// Drop a block's derived caption in place.
macro_rules! prepare_metadata {
    ($block:ident) => {
        omit_derived_caption(&mut $block.metadata_mut().caption)
    };
}

// Prepare a delimited block's metadata, then its child blocks.
macro_rules! prepare_compound {
    ($block:ident) => {{
        prepare_metadata!($block);
        prepare_blocks($block.blocks_mut())?;
    }};
}

fn prepare_blocks(blocks: &mut [Block<'_>]) -> Result<(), Error> {
    for block in blocks {
        match block {
            Block::Section(section) => prepare_blocks(section.blocks_mut())?,
            Block::Paragraph(paragraph) => prepare_metadata!(paragraph),
            Block::Image(image) => {
                // Images check their alt attribute, so their metadata is replaced whole.
                let mut metadata = image.take_metadata();
                omit_derived_caption(&mut metadata.caption);
                image.set_metadata(metadata)?;
            }
            Block::DelimitedExample(example) => prepare_compound!(example),
            Block::DelimitedOpen(open) => prepare_compound!(open),
            Block::DelimitedSidebar(sidebar) => prepare_compound!(sidebar),
            Block::DelimitedQuote(quote) => prepare_compound!(quote),
            Block::DelimitedComment(comment) => prepare_metadata!(comment),
            Block::DelimitedListing(listing) => prepare_metadata!(listing),
            Block::DelimitedLiteral(literal) => prepare_metadata!(literal),
            Block::DelimitedPassthrough(passthrough) => prepare_metadata!(passthrough),
            Block::DelimitedVerse(verse) => prepare_metadata!(verse),
            Block::DelimitedStem(stem) => prepare_metadata!(stem),
            Block::DelimitedTable(table) => prepare_metadata!(table),
            Block::Admonition(admonition) => prepare_blocks(admonition.blocks_mut())?,
            Block::UnorderedList(list) => {
                for item in list.items_mut() {
                    prepare_blocks(item.blocks_mut())?;
                }
            }
            Block::OrderedList(list) => {
                for item in list.items_mut() {
                    prepare_blocks(item.blocks_mut())?;
                }
            }
            Block::DescriptionList(list) => {
                for item in list.items_mut() {
                    if let Some(mut definition) = item.take_definition() {
                        prepare_blocks(definition.blocks_mut())?;
                        item.set_definition(Some(definition));
                    }
                }
            }
            Block::CalloutList(list) => {
                for item in list.items_mut() {
                    prepare_blocks(item.blocks_mut())?;
                }
            }
            Block::TableOfContents(_)
            | Block::DiscreteHeading(_)
            | Block::DocumentAttribute(_)
            | Block::ThematicBreak(_)
            | Block::PageBreak(_)
            | Block::Audio(_)
            | Block::Video(_)
            | Block::Comment(_)
            | Block::Extension(_)
            | _ => {}
        }
    }
    Ok(())
}

fn reference_targets(value: &Value, targets: &mut HashSet<String>) {
    match value {
        Value::Object(node) => {
            if node.get("name").and_then(Value::as_str) == Some("ref")
                && let Some(target) = node.get("target").and_then(Value::as_str)
            {
                targets.insert(target.rsplit_once('#').map_or(target, |(_, id)| id).into());
            }
            for value in node.values() {
                reference_targets(value, targets);
            }
        }
        Value::Array(values) => {
            for value in values {
                reference_targets(value, targets);
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
    }
}

fn omit_generated_ids(value: &mut Value, generated: &HashSet<&str>, required: &HashSet<String>) {
    match value {
        Value::Object(node) => {
            if matches!(
                node.get("name").and_then(Value::as_str),
                Some("section" | "heading")
            ) && node
                .get("id")
                .and_then(Value::as_str)
                .is_some_and(|id| generated.contains(id) && !required.contains(id))
            {
                node.remove("id");
            }
            for value in node.values_mut() {
                omit_generated_ids(value, generated, required);
            }
        }
        Value::Array(values) => {
            for value in values {
                omit_generated_ids(value, generated, required);
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use acdc_parser::{CompatibilityMode, Options, asg, parse};

    #[test]
    fn projection_preserves_the_original_tree_and_prepared_catalogs()
    -> Result<(), Box<dyn std::error::Error>> {
        let parsed = parse(
            "= Doc\n\n== Section\n\n[#code]\n.Title\n----\nCode\n----\n\nSee <<code>> and <<_section>>.",
            &Options::builder()
                .with_compatibility_mode(CompatibilityMode::Draft)
                .build()?,
        )?;
        let document = parsed.document();
        let native = serde_json::to_value(document)?;
        let rich = asg::export_document_with_profile(document, asg::Profile::Acdc)?;
        let smaller = super::document(document)?;
        assert_eq!(
            smaller.pointer("/blocks/0/id"),
            Some(&serde_json::json!("_section"))
        );
        assert!(smaller.pointer("/blocks/0/blocks/0/caption").is_none());
        assert_eq!(native, serde_json::to_value(document)?);
        assert_eq!(
            rich,
            asg::export_document_with_profile(document, asg::Profile::Acdc)?
        );
        assert!(
            matches!(asg::export_document(document), Err(asg::Error::Unsupported { path, .. }) if path.ends_with("/caption"))
        );
        Ok(())
    }
}
