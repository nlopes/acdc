use std::{collections::HashMap, fmt, sync::Arc};

use bumpalo::Bump;

use crate::{
    Caption, Document, DocumentAttributes, InlineNode, ProcessorTiming, Warning,
    ast::DocumentRef,
    extensions::{EditError, Registry, RetainedInline, late_inline::ConversionSession},
    grammar::expand_document_inlines,
    timing::ProcessorTimer,
};

use super::{DisplayState, GeneratedDisplay, GeneratedDisplayRef, XrefLabel, display_copy, plain};

/// A converter's label decision, lowered by parser-owned constructors.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum DisplayLabel {
    /// Use the captured title's ordinary inline nodes.
    Title,
    /// Copy the caption's inline content, optionally trimming final whitespace.
    Caption { trim_end: bool },
    /// Literal text with ordinary output escaping.
    Text(String),
}

/// Conversion settings. Without a registry, retained inline macros stay unexpanded.
#[derive(Clone, Copy, Debug)]
pub struct PrepareOptions<'a> {
    backend: &'a str,
    registry: Option<&'a Registry>,
    attributes: Option<&'a DocumentAttributes<'a>>,
}

impl<'a> PrepareOptions<'a> {
    #[must_use]
    pub fn new(backend: &'a str) -> Self {
        Self {
            backend,
            registry: None,
            attributes: None,
        }
    }

    #[must_use]
    pub fn with_registry(mut self, registry: &'a Registry) -> Self {
        self.registry = Some(registry);
        self
    }

    /// Caller overrides take precedence over values at the invocation.
    /// Backend defaults apply only where the document has no assignment.
    #[must_use]
    pub fn with_attributes(mut self, attributes: &'a DocumentAttributes<'a>) -> Self {
        self.attributes = Some(attributes);
        self
    }
}

struct Preparation<'doc> {
    source: DocumentRef<'doc>,
    arena: Bump,
}

self_cell::self_cell! {
    struct PreparedCell<'doc> {
        owner: Preparation<'doc>,
        #[covariant]
        dependent: Document,
    }
}

/// One conversion's ordinary document. The source document is never mutated.
pub struct PreparedDocument<'doc> {
    source: DocumentRef<'doc>,
    prepared: Option<PreparedCell<'doc>>,
}

impl fmt::Debug for PreparedDocument<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PreparedDocument")
            .field("resolved", &self.prepared.is_some())
            .finish_non_exhaustive()
    }
}

impl<'doc> PreparedDocument<'doc> {
    /// Borrow ordinary nodes for conversion or checked serialization.
    #[must_use]
    pub fn document(&self) -> DocumentRef<'_> {
        self.prepared.as_ref().map_or(self.source, |cell| {
            DocumentRef::from(cell.borrow_dependent())
        })
    }

    /// Prepare symbolic references without rerunning selection or processors.
    /// No allocation or tree copy occurs when there are no display requests.
    ///
    /// # Errors
    /// Rejects unfinalized requests or content that cannot be repaired.
    pub fn new(
        source: DocumentRef<'doc>,
        resolve: impl FnMut(GeneratedDisplayRef<'_>) -> DisplayLabel,
    ) -> Result<Self, EditError> {
        Self::prepare_into(source, &PrepareOptions::new(""), resolve, &mut Vec::new())
    }

    /// Expand authored inline macros and symbolic references for one backend.
    /// Instances, counters, warnings, and expanded label copies belong to this call.
    ///
    /// # Errors
    /// Returns a located error if a processor fails or a display cannot be resolved.
    pub fn prepare(
        source: DocumentRef<'doc>,
        options: &PrepareOptions<'_>,
        resolve: impl FnMut(GeneratedDisplayRef<'_>) -> DisplayLabel,
    ) -> Result<(Self, Vec<Warning>), EditError> {
        let mut warnings = Vec::new();
        let prepared = Self::prepare_into(source, options, resolve, &mut warnings)?;
        Ok((prepared, warnings))
    }

    /// Append diagnostics as preparation proceeds. Earlier warnings remain
    /// available if a later processor fails.
    ///
    /// # Errors
    /// Returns a located error if a processor fails or a display cannot be resolved.
    pub fn prepare_into(
        source: DocumentRef<'doc>,
        options: &PrepareOptions<'_>,
        resolve: impl FnMut(GeneratedDisplayRef<'_>) -> DisplayLabel,
        warnings: &mut Vec<Warning>,
    ) -> Result<Self, EditError> {
        Self::prepare_using(
            source,
            options,
            resolve,
            warnings,
            ProcessorTimer::default(),
        )
    }

    /// Like [`Self::prepare_into`], appending the inline macro measurements
    /// for this conversion even if a processor fails.
    ///
    /// # Errors
    /// Returns a located error if a processor fails or a display cannot be resolved.
    pub fn prepare_timed_into(
        source: DocumentRef<'doc>,
        options: &PrepareOptions<'_>,
        resolve: impl FnMut(GeneratedDisplayRef<'_>) -> DisplayLabel,
        warnings: &mut Vec<Warning>,
        timings: &mut Vec<ProcessorTiming>,
    ) -> Result<Self, EditError> {
        let timer = ProcessorTimer::new(source.has_inline_macros() && options.registry.is_some());
        let result = Self::prepare_using(source, options, resolve, warnings, timer.clone());
        timings.extend(timer.take());
        result
    }

    fn prepare_using(
        source: DocumentRef<'doc>,
        options: &PrepareOptions<'_>,
        mut resolve: impl FnMut(GeneratedDisplayRef<'_>) -> DisplayLabel,
        warnings: &mut Vec<Warning>,
        timer: ProcessorTimer,
    ) -> Result<Self, EditError> {
        let mut session = options
            .registry
            .filter(|_| source.has_inline_macros())
            .map(|registry| {
                ConversionSession::new(registry, options.backend, options.attributes, timer)
            });
        if !source.has_deferred_displays() && session.is_none() {
            return Ok(Self {
                source,
                prepared: None,
            });
        }
        let prepared = PreparedCell::try_new(
            Preparation {
                source,
                arena: Bump::new(),
            },
            |owner| {
                let (mut document, mut layout) = owner.source.for_preparation(session.is_some());
                let expand = session
                    .as_mut()
                    .map(|session| expand_once(session, &owner.arena, source, warnings));
                expand_document_inlines(
                    &mut document,
                    layout.as_mut(),
                    &mut |node| {
                        if let InlineNode::CrossReference(xref) = node
                            && let XrefLabel::Deferred(display) = &xref.generated_display
                        {
                            let target = display.resolved.as_ref().ok_or_else(|| {
                                EditError::new(
                                    display.origin.clone(),
                                    "display target has not been finalized",
                                )
                            })?;
                            let label = if target.missing {
                                DisplayLabel::Text(format!("[{}]", display.selection.id))
                            } else {
                                resolve(GeneratedDisplayRef(display))
                            };
                            xref.text = build_label(&owner.arena, display, label).into();
                            // A present-empty label must not fall back to generic reftext.
                            if xref.text.is_empty() {
                                xref.text.push(plain("", &display.origin.location));
                            }
                            xref.generated_display = XrefLabel::Prepared;
                        }
                        Ok::<_, EditError>(())
                    },
                    expand,
                )?;
                if session.is_some() {
                    document.has_inline_macros = false;
                }
                document.generated_displays = DisplayState::default();
                repair(&mut document)?;
                if let Some(layout) = layout {
                    layout.install(owner.source, &mut document);
                }
                Ok::<_, EditError>(document)
            },
        )?;
        Ok(Self {
            source,
            prepared: Some(prepared),
        })
    }
}

// Catalogs and display labels copy an invocation. Run its processor once so
// the copies share the same counters and diagnostics.
fn expand_once<'a>(
    session: &mut ConversionSession<'_>,
    arena: &'a Bump,
    source: DocumentRef<'a>,
    warnings: &mut Vec<Warning>,
) -> impl FnMut(&RetainedInline<'a>) -> Result<Vec<InlineNode<'a>>, EditError> {
    let mut expanded = HashMap::new();
    move |call| {
        // A borrowed invocation with no other owner cannot occur in a
        // catalog or a generated label. Its result has a single reader.
        if Arc::strong_count(&call.args) == 1 {
            return session.expand(arena, source, call, warnings);
        }
        let key = Arc::as_ptr(&call.args);
        if let Some(saved) = expanded.get(&key) {
            return Ok(Vec::clone(saved));
        }
        let replacement = session.expand(arena, source, call, warnings)?;
        expanded.insert(key, replacement.clone());
        Ok(replacement)
    }
}

fn build_label<'a>(
    arena: &'a Bump,
    display: &GeneratedDisplay<'a>,
    label: DisplayLabel,
) -> Vec<InlineNode<'a>> {
    match label {
        DisplayLabel::Title => {
            if display.selection.title.is_present() {
                display_copy(display.selection.title.as_inlines())
            } else {
                vec![plain(
                    arena.alloc_str(&format!("[{}]", GeneratedDisplayRef(display).target())),
                    &display.origin.location,
                )]
            }
        }
        DisplayLabel::Text(text) => vec![plain(arena.alloc_str(&text), &display.origin.location)],
        DisplayLabel::Caption { trim_end } => {
            let mut nodes = display
                .resolved
                .as_ref()
                .and_then(|target| target.caption.as_ref())
                .and_then(|caption| {
                    if let Caption::CustomContent(content) = caption {
                        Some(display_copy(content.inlines()))
                    } else {
                        None
                    }
                })
                .unwrap_or_default();
            if trim_end {
                trim_caption(&mut nodes);
            }
            nodes
        }
    }
}

fn trim_caption(nodes: &mut Vec<InlineNode<'_>>) {
    while let Some(node) = nodes.last_mut() {
        let content = if let InlineNode::Plain(text) = node {
            &mut text.content
        } else if let InlineNode::Raw(text) = node {
            &mut text.content
        } else {
            break;
        };
        let length = content.trim_end().len();
        *content = crate::model::sub_text(content, ..length);
        if length > 0 {
            break;
        }
        nodes.pop();
    }
}

fn repair(document: &mut Document<'_>) -> Result<(), EditError> {
    // Catalog repair tracks edited sections by occurrence. Unedited sections
    // can receive their first occurrence during this pass. Inline expansion
    // cannot move or replace a section, so its original ID is still valid.
    let sections: Vec<_> = document
        .references
        .iter()
        .filter(|(_, reference)| reference.occurrence.is_none())
        .filter_map(|(id, reference)| Some((id.clone(), reference.section.clone()?)))
        .collect();
    let origin = crate::SourceLocation::at_location(None, document.location.clone());
    document
        .repair_catalogs()
        .map_err(|error| EditError::new(origin, error.to_string()))?;
    for (id, section) in sections {
        if let Some(reference) = document.references.get_mut(&id)
            && reference.occurrence.is_some()
        {
            reference.section = Some(section);
        }
    }
    Ok(())
}
