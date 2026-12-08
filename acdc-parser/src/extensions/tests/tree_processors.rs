use super::{TestResult, paragraph_text};
use acdc_parser::{
    Block, Error, InlineNode, Options, WarningKind,
    extensions::{
        BlockBuilder, BlockContext, DocumentEditor, Registry, TreeProcessor,
        TreeProcessorRegistration,
    },
};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

struct CheckedEdits;

impl TreeProcessor for CheckedEdits {
    fn process(&mut self, editor: &mut DocumentEditor<'_>) -> Result<(), Error> {
        let target = editor
            .query()
            .select(BlockContext::Paragraph)
            .next()
            .expect("paragraph")
            .target()
            .clone();
        let before = serde_json::to_string(editor.document_storage()).expect("document JSON");
        let foreign = Registry::default().parse("Foreign", &Options::default())?;
        let foreign_target = foreign
            .query()
            .blocks()
            .next()
            .expect("foreign")
            .target()
            .clone();
        assert!(editor.remove_section(&target).is_err());
        assert!(
            editor
                .insert_before(&foreign_target, BlockBuilder::paragraph("bad"))
                .is_err()
        );
        assert!(
            editor
                .insert_before(&target, BlockBuilder::paragraph("bad").with_id(""))
                .is_err()
        );
        assert!(
            editor
                .insert_before(&target, BlockBuilder::paragraph("bad").with_id("existing"))
                .is_err()
        );
        assert_eq!(
            serde_json::to_string(editor.document_storage()).expect("document JSON"),
            before
        );
        let new = editor.insert_before(
            &target,
            BlockBuilder::paragraph("*literal* <&> {counter:x}").with_id("new"),
        )?;
        assert_eq!(
            paragraph_text(editor.query().get(&new).expect("inserted").storage()),
            "*literal* <&> {counter:x}"
        );
        assert!(editor.document_storage().references.contains_key("new"));
        Ok(())
    }
}

#[test]
fn extensions_tree_only_registry_preserves_parsing_and_checks_edits_before_mutation() -> TestResult
{
    let mut builder = Registry::builder();
    builder.register_tree_processor(TreeProcessorRegistration::new("checked", || CheckedEdits))?;
    assert!(
        builder
            .register_tree_processor(TreeProcessorRegistration::new("checked", || CheckedEdits))
            .is_err()
    );
    assert!(
        builder
            .register_tree_processor(TreeProcessorRegistration::new("bad:name", || CheckedEdits))
            .is_err()
    );
    let result = builder
        .build()
        .parse("[#existing]\nOriginal", &Options::default())?;
    assert_eq!(result.parsed.document_storage().blocks.len(), 2);
    Ok(())
}

struct Remove(Arc<AtomicUsize>);

struct RemoveFirstAndAssign;

impl TreeProcessor for RemoveFirstAndAssign {
    fn process(&mut self, editor: &mut DocumentEditor<'_>) -> Result<(), Error> {
        let first = editor
            .query()
            .select(BlockContext::Section)
            .next()
            .expect("first")
            .target()
            .clone();
        editor.remove_section(&first)?;
        let unnamed = editor
            .query()
            .select(BlockContext::Section)
            .find(|view| view.output_id().is_none())
            .expect("unnamed child")
            .target()
            .clone();
        let id = editor.ensure_id(&unnamed)?.to_owned();
        assert_eq!(
            editor.document_storage().references[id.as_str()].section_number(),
            Some("2.1")
        );
        Ok(())
    }
}

#[test]
fn extensions_tree_removal_preserves_duplicate_and_hidden_section_numbers() -> TestResult {
    let mut builder = Registry::builder();
    builder.register_tree_processor(TreeProcessorRegistration::new("remove", || {
        RemoveFirstAndAssign
    }))?;
    let result = builder.build().parse("= Guide\n:sectnums:\n:sectnumlevels: 1\n:idprefix:\n\n[#duplicate]\n== First\n\n[#duplicate]\n== Second\n\n=== !!!\n\nSee <<duplicate>>.", &Options::default())?;
    let document = result.parsed.document_storage();
    assert_eq!(document.references["duplicate"].section_number(), Some("2"));
    assert_eq!(document.toc_entries.len(), 2);
    assert_eq!(document.toc_entries[0].number(), Some("2"));
    assert_eq!(document.toc_entries[1].number(), None);
    assert!(
        !result
            .parsed
            .warnings()
            .iter()
            .any(|warning| matches!(warning.kind, WarningKind::DuplicateId { .. }))
    );
    Ok(())
}

impl TreeProcessor for Remove {
    fn process(&mut self, editor: &mut DocumentEditor<'_>) -> Result<(), Error> {
        self.0.fetch_add(1, Ordering::Relaxed);
        let targets: Vec<_> = editor
            .query()
            .select(BlockContext::Section)
            .filter(|view| view.output_id() == Some("gone"))
            .map(|view| view.target().clone())
            .collect();
        for target in targets {
            editor.remove_section(&target)?;
            assert!(editor.query().get(&target).is_none());
        }
        Ok(())
    }
}

#[test]
fn extensions_removal_repairs_catalogs_without_renumbering_survivors() -> TestResult {
    let mut builder = Registry::builder();
    builder.register_tree_processor(TreeProcessorRegistration::new("remove", || {
        Remove(Arc::new(AtomicUsize::new(0)))
    }))?;
    let result = builder.build().parse(
        include_str!("../../../fixtures/tests/includes/extensions/extension-tree-numbering.adoc"),
        &Options::default(),
    )?;
    let document = result.parsed.document_storage();
    assert_eq!(document.toc_entries.len(), 1);
    assert_eq!(document.toc_entries[0].number(), Some("2"));
    let section = result
        .query()
        .select(BlockContext::Section)
        .next()
        .ok_or("missing section")?;
    let Block::Section(section) = section.storage() else {
        panic!("expected section")
    };
    assert_eq!(section.number(), Some("2"));
    assert_eq!(document.references["stay"].section_number(), Some("2"));
    assert!(!document.references.contains_key("gone"));
    assert!(!document.references.contains_key("inline-gone"));
    assert!(!document.references.contains_key("figure-gone"));
    assert!(!document.references.contains_key("_removed_child"));
    assert_eq!(
        document.references["figure-stay"].caption,
        result
            .query()
            .select(BlockContext::Image)
            .next()
            .and_then(|view| view
                .storage()
                .metadata()
                .and_then(|metadata| metadata.caption.as_ref()))
            .cloned()
    );
    assert!(matches!(document.references["figure-stay"].caption,
        Some(acdc_parser::Caption::Numbered { number: Some(number), .. }) if number.get() == 2));
    assert_eq!(document.footnotes.len(), 1);
    assert_eq!(document.footnotes[0].number, 1);
    assert!(result.parsed.warnings().iter().any(|warning| matches!(&warning.kind, WarningKind::UnresolvedReference { target } if target == "gone")));
    assert!(!result.parsed.warnings().iter().any(|warning| matches!(&warning.kind, WarningKind::UnresolvedReference { target } if target == "only-in-removed")));
    let mut footnotes = Vec::new();
    for block in &section.content {
        if let Block::Paragraph(paragraph) = block {
            for inline in paragraph.content.inlines() {
                if let InlineNode::Footnote(note) = inline {
                    footnotes.push(note.number);
                }
            }
        }
    }
    assert_eq!(footnotes, [1]);
    Ok(())
}
