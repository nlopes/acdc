use std::sync::OnceLock;

use acdc_parser::{
    CompatibilityMode, DocumentAttributeAssignment, DocumentAttributeValue,
    ast::{
        BlockKind, BlockRef, DocumentAttributeRef, DocumentAttributesRef, DocumentRef,
        FootnoteDefinitionRef, StructuralRef, TableCellRef,
    },
};
use rustc_hash::{FxHashMap, FxHashSet};

type Overlay<'doc> = FxHashMap<&'doc str, &'doc DocumentAttributeAssignment<'doc>>;

/// Attributes at the current position of a document traversal.
///
/// Values borrow the document. Independent passes use independent contexts.
///
/// ```
/// use std::convert::Infallible;
/// use acdc_converters_core::{TraversalContext, visitor::{BlockVisitor, DocumentVisitor}};
/// use acdc_parser::{Options, ast::{BlockKind, BlockRef}, parse};
///
/// #[derive(Default)]
/// struct Directories<'doc>(Vec<&'doc str>);
///
/// impl<'doc> BlockVisitor<'doc> for Directories<'doc> {
///     type Error = Infallible;
///
///     fn visit_block(
///         &mut self,
///         context: &mut TraversalContext<'doc>,
///         block: BlockRef<'doc>,
///     ) -> Result<(), Self::Error> {
///         if !matches!(block.kind(), BlockKind::Paragraph(_)) {
///             return Ok(());
///         }
///         if let Some(directory) = context.get("imagesdir").and_then(|value| value.as_str()) {
///             self.0.push(directory);
///         }
///         Ok(())
///     }
/// }
///
/// impl<'doc> DocumentVisitor<'doc> for Directories<'doc> {}
///
/// let parsed = parse(
///     "= Title\n:imagesdir: first\n\nOne.\n\n:imagesdir: second\n\nTwo.\n",
///     &Options::default(),
/// )?;
/// let document = parsed.document();
/// let mut context = TraversalContext::new(document.attributes());
/// let mut directories = Directories::default();
/// directories.visit_document(&mut context, document)?;
/// assert_eq!(directories.0, ["first", "second"]);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug)]
pub struct TraversalContext<'doc> {
    header: DocumentAttributesRef<'doc>,
    overlay: Overlay<'doc>,
    scopes: Vec<Overlay<'doc>>,
    footnotes: Vec<RegisteredNote<'doc>>,
}

#[derive(Debug)]
struct RegisteredNote<'doc> {
    definition: FootnoteDefinitionRef<'doc>,
    // Cell labels override the authored ID. Numeric labels are only needed
    // by backends that actually ask for them.
    label: OnceLock<String>,
}

impl<'doc> RegisteredNote<'doc> {
    fn collect(document: DocumentRef<'doc>) -> Vec<Self> {
        let mut labels = None;
        let mut notes = Vec::with_capacity(document.footnotes().count());
        for definition in document.footnotes() {
            notes.push(RegisteredNote {
                definition,
                label: OnceLock::new(),
            });
        }
        for node in document.descendants() {
            if let StructuralRef::TableCell(cell) = node {
                for definition in cell.footnotes() {
                    // Only cell notes need collision detection. A number
                    // cannot collide with the qualified cell prefix.
                    let labels = labels.get_or_insert_with(|| {
                        document
                            .footnotes()
                            .filter_map(FootnoteDefinitionRef::id)
                            .map(str::to_lowercase)
                            .collect::<FxHashSet<_>>()
                    });
                    let mut label = format!("acdc-cell-footnote-{}", definition.number());
                    while !labels.insert(label.clone()) {
                        label.push('_');
                    }
                    notes.push(RegisteredNote {
                        definition,
                        label: OnceLock::from(label),
                    });
                }
            }
        }
        // Root definitions already arrive in numbering order. Merge cell
        // definitions into that order only for documents that contain them.
        if labels.is_some() {
            notes.sort_unstable_by_key(|note| note.definition.number());
        }
        notes
    }
}

impl<'doc> TraversalContext<'doc> {
    /// Provide registered footnote bodies and output labels during a document pass.
    /// Restores the previous registrations on return, including an error return.
    /// Custom document visitors must use this around their traversal.
    pub fn with_document<R>(
        &mut self,
        document: DocumentRef<'doc>,
        operation: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let previous = std::mem::replace(&mut self.footnotes, RegisteredNote::collect(document));
        let result = operation(self);
        self.footnotes = previous;
        result
    }

    fn registered_note(&self, number: u32) -> Option<&RegisteredNote<'doc>> {
        let notes = &self.footnotes;
        // Numbers normally start at one with no gaps. A sparse catalog
        // should never require a correspondingly large allocation.
        if let Some(index) = number.checked_sub(1)
            && let Some(note) = notes.get(index as usize)
            && note.definition.number() == number
        {
            return Some(note);
        }
        let index = notes
            .binary_search_by_key(&number, |note| note.definition.number())
            .ok()?;
        notes.get(index)
    }

    /// Borrow the owning catalog's definition by its document-wide number.
    /// Available during [`crate::visitor::DocumentVisitor::visit_document`].
    #[must_use]
    pub fn footnote_definition(&self, number: u32) -> Option<FootnoteDefinitionRef<'doc>> {
        self.registered_note(number).map(|note| note.definition)
    }

    /// Output label for a registered note. Root labels retain their name or number.
    /// Cell labels are qualified and avoid every registered root label.
    #[must_use]
    pub fn footnote_label(&self, number: u32) -> Option<&str> {
        let note = self.registered_note(number)?;
        Some(
            note.label
                .get()
                .map(String::as_str)
                .or_else(|| note.definition.id())
                .unwrap_or_else(|| note.label.get_or_init(|| number.to_string())),
        )
    }

    /// Apply attribute assignments in a skipped block in source order.
    /// Assignments inside table cells stay in the cell's scope.
    pub fn apply_block_entries(&mut self, block: BlockRef<'doc>) {
        self.apply_node_entries(StructuralRef::Block(block));
    }

    fn apply_node_entries(&mut self, node: StructuralRef<'doc>) {
        // `AsciiDoc` cells scope their entries to the cell; other cells hold only
        // paragraphs.
        if matches!(node, StructuralRef::TableCell(_)) {
            return;
        }
        if let StructuralRef::Block(block) = node
            && let BlockKind::DocumentAttribute(entry) = block.kind()
        {
            self.apply(entry);
        }
        for child in node.children() {
            self.apply_node_entries(child);
        }
    }

    /// Visit blocks in source order through [`Self::visit_block`].
    ///
    /// # Errors
    ///
    /// Returns the first visitor error.
    pub fn visit_blocks<V, B>(
        &mut self,
        visitor: &mut V,
        blocks: impl IntoIterator<Item = B>,
    ) -> Result<(), V::Error>
    where
        V: crate::visitor::BlockVisitor<'doc> + ?Sized,
        B: Into<BlockRef<'doc>>,
    {
        for block in blocks {
            self.visit_block(visitor, block)?;
        }
        Ok(())
    }

    /// Dispatch a block, applying an attribute event after the before hook.
    ///
    /// # Errors
    ///
    /// Returns the first callback error.
    pub fn visit_block<V, B>(&mut self, visitor: &mut V, block: B) -> Result<(), V::Error>
    where
        V: crate::visitor::BlockVisitor<'doc> + ?Sized,
        B: Into<BlockRef<'doc>>,
    {
        let block = block.into();
        visitor.before_block(self, block)?;
        if let BlockKind::DocumentAttribute(event) = block.kind() {
            self.apply(event);
        }
        visitor.visit_block(self, block)
    }

    /// Run a nested document traversal and restore the parent attributes on return.
    ///
    /// Restoration also occurs when the operation returns an error.
    pub fn with_scope<R>(&mut self, operation: impl FnOnce(&mut Self) -> R) -> R {
        self.enter_scope();
        let result = operation(self);
        self.exit_scope();
        result
    }

    /// Initialize an `AsciiDoc` cell's attributes and restore the parent on return.
    pub fn with_table_cell<R>(
        &mut self,
        column: impl Into<TableCellRef<'doc>>,
        operation: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let column = column.into();
        self.with_scope(|context| {
            for (name, assignment) in column.initial_attributes() {
                context.overlay.insert(name, assignment);
            }
            operation(context)
        })
    }

    /// Start at the end of the document header.
    #[must_use]
    pub fn new(header: impl Into<DocumentAttributesRef<'doc>>) -> Self {
        Self {
            header: header.into(),
            overlay: Overlay::default(),
            scopes: Vec::new(),
            footnotes: Vec::new(),
        }
    }

    /// Apply an accepted body assignment at the current traversal position.
    pub fn apply(&mut self, event: impl Into<DocumentAttributeRef<'doc>>) {
        let event = event.into();
        self.overlay.insert(event.name(), event.assignment());
    }

    fn enter_scope(&mut self) {
        self.scopes.push(self.overlay.clone());
    }

    fn exit_scope(&mut self) {
        if let Some(overlay) = self.scopes.pop() {
            self.overlay = overlay;
        }
    }

    /// The immutable header snapshot, independent of traversal position.
    #[must_use]
    pub const fn header(&self) -> DocumentAttributesRef<'doc> {
        self.header
    }

    /// Whether this traversal is inside a nested document scope.
    #[must_use]
    pub fn is_nested_document(&self) -> bool {
        !self.scopes.is_empty()
    }

    fn overlay_assignment(&self, name: &str) -> Option<&'doc DocumentAttributeAssignment<'doc>> {
        if self.overlay.is_empty() {
            return None;
        }
        if self.header.compatibility_mode() == CompatibilityMode::Asciidoctor
            && (!name.is_ascii() || name.bytes().any(|byte| byte.is_ascii_uppercase()))
        {
            self.overlay.get(name.to_lowercase().as_str()).copied()
        } else {
            self.overlay.get(name).copied()
        }
    }

    /// Borrow an effective value at this position.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&'doc DocumentAttributeValue<'doc>> {
        if let Some(assignment) = self.overlay_assignment(name) {
            return assignment.value();
        }
        self.header.get(name)
    }

    /// Borrow an explicit assignment, including an unset that hides the header.
    #[must_use]
    pub fn attribute_assignment(
        &self,
        name: &str,
    ) -> Option<&'doc DocumentAttributeAssignment<'doc>> {
        self.overlay_assignment(name)
            .or_else(|| self.header.assignment(name))
    }

    /// Whether an effective value exists at this position.
    #[must_use]
    pub fn contains_key(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    /// Whether a body entry or a table cell setting overrides the header at this position.
    /// An override can set or unset the attribute.
    #[must_use]
    pub fn overrides_header(&self, name: &str) -> bool {
        self.overlay_assignment(name).is_some()
    }

    /// Whether an explicit assignment is active at this position.
    #[must_use]
    pub fn is_explicit(&self, name: &str) -> bool {
        self.attribute_assignment(name).is_some()
    }
}

#[cfg(test)]
mod tests {
    use std::{convert::Infallible, fmt, ptr::eq};

    use acdc_parser::{DocumentAttributes, Options, ast::BlockRef, parse};

    use super::*;
    use crate::{document_attribute_text, visitor::BlockVisitor};

    type Error = Box<dyn std::error::Error>;

    #[test]
    fn numeric_footnote_labels_and_interleaved_cell_notes() -> Result<(), Error> {
        let parsed = parse(
            "footnote:[Outer.]\n\n[cols=a,options=noheader]\n|===\n|footnote:same[Cell.]\n|===\n\nfootnote:ACDC-cell-footnote-2[Last.]\n",
            &Options::default(),
        )?;
        let document = parsed.document();
        let mut context = TraversalContext::new(document.attributes());
        context.with_document(document, |context| {
            assert_eq!(context.footnote_label(0), None);
            assert_eq!(context.footnote_label(1), Some("1"));
            assert_eq!(context.footnote_label(2), Some("acdc-cell-footnote-2_"));
            assert_eq!(context.footnote_label(3), Some("ACDC-cell-footnote-2"));
            assert!(context.footnote_definition(u32::MAX).is_none());
        });
        Ok(())
    }

    #[test]
    fn cell_footnote_labels_avoid_root_collisions_and_restore_after_errors() -> Result<(), Error> {
        let parsed = parse(
            "footnote:acdc-cell-footnote-2[Outer.]\n\n[cols=a,options=noheader]\n|===\n|footnote:same[Cell.]\n|===\n",
            &Options::default(),
        )?;
        let document = parsed.document();
        let mut context = TraversalContext::new(document.attributes());
        let result = context.with_document(document, |context| {
            assert_eq!(context.footnote_label(1), Some("acdc-cell-footnote-2"));
            assert_eq!(context.footnote_label(2), Some("acdc-cell-footnote-2_"));
            assert_eq!(
                context
                    .footnote_definition(2)
                    .and_then(FootnoteDefinitionRef::id),
                Some("same")
            );
            Err::<(), _>("visitor failed")
        });
        assert_eq!(result, Err("visitor failed"));
        assert!(context.footnote_definition(2).is_none());
        Ok(())
    }

    #[test]
    fn literal_document_text_is_borrowed_without_dequoting() -> Result<(), Error> {
        for text in ["", "plain", "'π'", "\"π\"", "''", "\"α\"tail", "head'"] {
            let attributes = Options::builder()
                .with_attribute("label", text)
                .build()?
                .into_document_attributes();
            let value = attributes.get("label").ok_or("label")?;
            let actual = document_attribute_text(Some(value)).ok_or("text")?;
            assert_eq!(actual, text);
            assert!(eq(actual, value.as_str().ok_or("stored text")?));
        }
        assert!(document_attribute_text(None).is_none());
        Ok(())
    }

    #[test]
    fn attribute_reads_preserve_values_spelling_and_borrowing() -> Result<(), Error> {
        let options = Options::builder()
            .with_attribute("max-include-depth", "03")
            .build()?;
        let parsed = parse(
            "= Header\n:present:\n:name: \"quoted\"\n:removed!:\n\nBody.\n",
            &options,
        )?;
        let header = parsed.document().attributes();
        let context = TraversalContext::new(header);
        let depth = context.get("max-include-depth").ok_or("missing depth")?;
        assert_eq!(depth.as_integer(), Some(3));
        assert_eq!(depth.text(), Some("03"));
        assert!(eq(
            depth,
            header
                .get("max-include-depth")
                .ok_or("missing header depth")?
        ));
        assert!(
            context
                .get("present")
                .is_some_and(DocumentAttributeValue::is_presence)
        );
        assert_eq!(document_attribute_text(context.get("present")), Some(""));
        assert_eq!(
            document_attribute_text(context.get("name")),
            Some("\"quoted\"")
        );
        assert_eq!(document_attribute_text(Some(depth)), None);
        assert!(context.is_explicit("removed"));
        assert!(!context.contains_key("removed"));
        let mut output = String::from("prefix:");
        depth.write_text(&mut output)?;
        context
            .get("present")
            .ok_or("missing presence")?
            .write_text(&mut output)?;
        assert_eq!(output, "prefix:03");
        let defaults = DocumentAttributes::default();
        let defaults = TraversalContext::new(&defaults);
        assert_eq!(
            defaults
                .get("max-include-depth")
                .and_then(DocumentAttributeValue::text),
            None
        );
        assert!(!defaults.is_explicit("max-include-depth"));
        let mut default_depth = String::new();
        defaults
            .get("max-include-depth")
            .ok_or("missing default depth")?
            .write_text(&mut default_depth)?;
        assert_eq!(default_depth, "64");
        Ok(())
    }

    #[test]
    fn attribute_reads_propagate_output_errors() -> Result<(), Error> {
        struct RejectingWriter;
        impl fmt::Write for RejectingWriter {
            fn write_str(&mut self, _: &str) -> fmt::Result {
                Err(fmt::Error)
            }
        }
        let options = Options::from_attributes([("name", "value")])?;
        let context = TraversalContext::new(options.document_attributes());
        assert_eq!(
            context
                .get("name")
                .ok_or("missing value")?
                .write_text(&mut RejectingWriter),
            Err(fmt::Error)
        );
        Ok(())
    }

    #[test]
    fn body_override_lookup_uses_the_document_name_rules() -> Result<(), Error> {
        for (mode, folded) in [
            (CompatibilityMode::Asciidoctor, true),
            (CompatibilityMode::Draft, false),
        ] {
            let parsed = parse(
                "= Doc\n:Fóo: header\n\nBody.\n\n:Fóo: body\n\n:Fóo!:\n",
                &Options::builder().with_compatibility_mode(mode).build()?,
            )?;
            let doc = parsed.document();
            let mut context = TraversalContext::new(doc.attributes());
            assert!(context.header().has_document_assignment("Fóo"));
            assert!(!context.overrides_header("Fóo"));
            let mut entries = doc.blocks().filter_map(|block| {
                let BlockKind::DocumentAttribute(entry) = block.kind() else {
                    return None;
                };
                Some(entry)
            });
            for expected in [Some("body"), None] {
                let entry = entries.next().ok_or("missing body assignment")?;
                context.apply(entry);
                for (name, matches) in [("Fóo", true), ("FÓO", folded), ("fóo", folded)] {
                    assert_eq!(context.overrides_header(name), matches);
                    assert_eq!(context.is_explicit(name), matches);
                    assert_eq!(
                        context.attribute_assignment(name),
                        matches.then(|| entry.assignment())
                    );
                    assert_eq!(
                        context.get(name).and_then(DocumentAttributeValue::text),
                        expected.filter(|_| matches)
                    );
                }
            }
        }
        Ok(())
    }

    #[derive(Default)]
    struct Observer {
        values: Vec<Option<String>>,
    }

    impl<'doc> BlockVisitor<'doc> for Observer {
        type Error = Infallible;

        fn visit_block(
            &mut self,
            context: &mut TraversalContext<'doc>,
            block: BlockRef<'doc>,
        ) -> Result<(), Self::Error> {
            let BlockKind::DocumentAttribute(event) = block.kind() else {
                return Ok(());
            };
            assert!(
                context
                    .attribute_assignment(event.name())
                    .is_some_and(|applied| eq(applied, event.assignment()))
            );
            assert!(context.overrides_header(event.name()));
            self.values.push(
                context
                    .get("name")
                    .and_then(DocumentAttributeValue::text)
                    .map(str::to_owned),
            );
            Ok(())
        }
    }

    #[test]
    fn dispatch_applies_assignments_before_callbacks() -> Result<(), Error> {
        let parsed = parse(
            "= Header\n:name: header\n\nBody.\n\n:name: first\n:name: second\n:name!:\n:name: false\n",
            &Options::default(),
        )?;
        let document = parsed.document();
        let mut context = TraversalContext::new(document.attributes());
        let mut observer = Observer::default();
        context.visit_blocks(&mut observer, document.blocks())?;
        assert_eq!(
            observer.values,
            [
                Some("first".into()),
                Some("second".into()),
                None,
                Some("false".into())
            ]
        );
        assert_eq!(
            context
                .header()
                .get("name")
                .and_then(DocumentAttributeValue::text),
            Some("header")
        );
        Ok(())
    }

    #[test]
    fn traversal_observes_resolved_relative_leveloffsets() -> Result<(), Error> {
        let parsed = parse(
            "= Header\n:leveloffset: 1\n\nBody.\n\n:leveloffset: +1\n\nNext.\n\n:leveloffset: -1\n\nLast.",
            &Options::default(),
        )?;
        let document = parsed.document();
        let mut context = TraversalContext::new(document.attributes());
        let mut values = Vec::new();
        for block in document.blocks() {
            if let BlockKind::DocumentAttribute(event) = block.kind() {
                context.apply(event);
                values.push(
                    context
                        .get("leveloffset")
                        .and_then(DocumentAttributeValue::text)
                        .map(str::to_owned),
                );
            }
        }
        assert_eq!(values, [Some("2".into()), Some("1".into())]);
        Ok(())
    }

    #[test]
    fn nested_scope_restores_parent_after_success_and_error() -> Result<(), Error> {
        let parent = parse(
            "= Header\n:name: header\n\nBody.\n\n:name: parent\n",
            &Options::default(),
        )?;
        let parent_document = parent.document();
        let child = parse("Body.\n\n:name: child\n", &Options::default())?;
        let child_document = child.document();
        let mut context = TraversalContext::new(parent_document.attributes());
        let mut observer = Observer::default();
        context.visit_blocks(&mut observer, parent_document.blocks())?;
        for fail in [false, true] {
            let result = context.with_scope(|context| {
                let Ok(()) = context.visit_blocks(&mut observer, child_document.blocks());
                assert!(context.is_nested_document());
                assert_eq!(document_attribute_text(context.get("name")), Some("child"));
                if fail {
                    Err("conversion failed")
                } else {
                    Ok(())
                }
            });
            assert_eq!(result.is_err(), fail);
            assert!(!context.is_nested_document());
            assert_eq!(document_attribute_text(context.get("name")), Some("parent"));
        }
        Ok(())
    }

    #[test]
    fn table_cell_scope_initializes_attributes_and_restores_parent_on_error() -> Result<(), Error> {
        let parsed = parse(
            "= T\n:doctype: book\n:toc: left\n\n[cols=a]\n|===\n|\nCell.\n|===\n",
            &Options::default(),
        )?;
        let parsed_document = parsed.document();
        let block = parsed_document
            .blocks()
            .next()
            .ok_or("missing table block")?;
        let BlockKind::DelimitedTable(table) = block.kind() else {
            return Err("missing table".into());
        };
        let mut context = TraversalContext::new(parsed_document.attributes());
        assert!(!context.overrides_header("doctype"));
        for fail in [false, true] {
            let result = context.with_table_cell(
                table
                    .rows()
                    .next()
                    .and_then(|row| row.cells().next())
                    .ok_or("missing table cell")?,
                |context| {
                    assert!(context.overrides_header("doctype"));
                    assert_eq!(
                        context
                            .get("doctype")
                            .and_then(DocumentAttributeValue::as_str),
                        Some("article")
                    );
                    assert!(!context.contains_key("toc"));
                    if fail {
                        Err("conversion failed")
                    } else {
                        Ok(())
                    }
                },
            );
            assert_eq!(result.is_err(), fail);
            assert!(!context.overrides_header("doctype"));
            assert_eq!(
                context
                    .get("doctype")
                    .and_then(DocumentAttributeValue::as_str),
                Some("book")
            );
            assert!(
                context
                    .get("toc")
                    .is_some_and(DocumentAttributeValue::is_presence)
            );
            assert_eq!(
                context
                    .get("toc-position")
                    .and_then(DocumentAttributeValue::as_str),
                Some("left")
            );
            assert!(!context.is_nested_document());
        }
        Ok(())
    }
}
