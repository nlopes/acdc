//! Authored inline macros evaluated against one conversion's finalized document.

use std::{collections::HashMap, sync::Arc};

use crate::{
    DocumentAttributes, SourceLocation, Warning, WarningKind, ast::DocumentRef,
    document_attribute::lookup_name,
};

use super::{
    Extension, InlineSpec, ProcessorError,
    registry::{ProcessorFactory, Registration},
};

/// Recognize an authored macro in text where macro substitution is enabled.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum InlineMatcher {
    /// `name:target[body]`.
    Full,
    /// `name:[body]`. The bracket content supplies both target and body.
    Short,
    /// Literal delimiters around a body, for example `@(` and `)`.
    Delimited { open: String, close: String },
}

/// Arguments and originating source span of one inline macro.
pub struct InlineInvocation<'a> {
    /// Full-syntax target or short-syntax bracket content. Delimited calls have an empty target.
    pub target: &'a str,
    /// Body after the enabled attribute substitutions for this conversion.
    pub body: &'a str,
    /// Retained source spelling before conversion attribute substitution.
    pub source_body: &'a str,
    pub location: &'a SourceLocation,
}

/// Values and services available to one conversion.
pub struct InlineConversionContext<'a> {
    /// Name of the backend currently writing output.
    pub backend: &'a str,
    /// Finalized document after all tree processors have run.
    pub document: DocumentRef<'a>,
    /// Attributes configured by the backend performing this conversion.
    attributes: Option<&'a DocumentAttributes<'a>>,
    /// Document attributes at the authored invocation.
    source_attributes: &'a DocumentAttributes<'a>,
    counters: &'a mut HashMap<String, usize>,
    warnings: &'a mut Vec<Warning>,
    origin: &'a SourceLocation,
}

impl<'a> InlineConversionContext<'a> {
    /// Look up a conversion override, then the value in effect at the call's
    /// source position, then the backend default. Explicit unsets hide defaults.
    /// Only application-supplied attributes override; backend defaults never do.
    #[must_use]
    pub fn attribute(&self, name: &str) -> Option<&'a crate::DocumentAttributeValue<'a>> {
        let name = &*lookup_name(name);
        if let Some(assignment) = self
            .attributes
            .and_then(|attrs| attrs.caller_assignment(name))
        {
            return assignment.value();
        }
        if let Some(assignment) = self.source_attributes.assignment(name) {
            return assignment.value();
        }
        self.attributes
            .and_then(|attrs| attrs.get(name))
            .or_else(|| self.source_attributes.get(name))
    }

    /// Increment a conversion-local named counter, starting at one.
    pub fn increment(&mut self, name: &str) -> usize {
        if let Some(value) = self.counters.get_mut(name) {
            *value += 1;
            *value
        } else {
            self.counters.insert(name.to_owned(), 1);
            1
        }
    }

    /// Emit a non-fatal diagnostic at this invocation.
    pub fn warn(&mut self, message: impl Into<String>) {
        self.warnings.push(Warning::new(
            WarningKind::Other(std::borrow::Cow::Owned(message.into())),
            Some(self.origin.clone()),
        ));
    }
}

/// A processor instance belongs to one conversion and is created on first use.
pub trait InlineMacroProcessor {
    /// # Errors
    /// An error stops preparation before output is written. Captured displays
    /// require a tree edit and are rejected during conversion.
    fn process(
        &mut self,
        call: &InlineInvocation<'_>,
        ctx: &mut InlineConversionContext<'_>,
    ) -> Result<InlineSpec, ProcessorError>;
}

impl<F> InlineMacroProcessor for F
where
    F: FnMut(
        &InlineInvocation<'_>,
        &mut InlineConversionContext<'_>,
    ) -> Result<InlineSpec, ProcessorError>,
{
    fn process(
        &mut self,
        call: &InlineInvocation<'_>,
        context: &mut InlineConversionContext<'_>,
    ) -> Result<InlineSpec, ProcessorError> {
        self(call, context)
    }
}

/// An inline macro and the syntax that selects it.
#[derive(Clone, Debug)]
pub(crate) struct InlineMacro {
    pub(super) handler: ProcessorFactory<dyn InlineMacroProcessor>,
    pub(crate) matcher: InlineMatcher,
    pub(crate) prefix: String,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Arguments<'a> {
    pub(crate) substitute_attributes: bool,
    pub(crate) file: Option<std::path::PathBuf>,
    pub(crate) name: String,
    pub(crate) target: &'a str,
    pub(crate) body: &'a str,
    pub(crate) attributes: Arc<DocumentAttributes<'a>>,
}

/// Retained spelling of an authored inline invocation before conversion.
#[derive(Clone, Debug, PartialEq)]
pub struct RetainedInline<'a> {
    pub(crate) literal: crate::Plain<'a>,
    pub(crate) args: Arc<Arguments<'a>>,
}

impl Extension {
    /// Clone the processor on the first surviving call in each conversion.
    ///
    /// The parser retains matching calls in macro-enabled spans. Conversion
    /// prepares them after tree edits.
    /// For overlapping custom delimiters, the first matching registration wins.
    ///
    /// ```
    /// use acdc_parser::extensions::{
    ///     Extension, InlineConversionContext, InlineInvocation, InlineSpec, InlineMatcher, Registry,
    /// };
    ///
    /// let mut builder = Registry::builder();
    /// builder.register(Extension::inline_macro("step", InlineMatcher::Short,
    ///     |call: &InlineInvocation<'_>, ctx: &mut InlineConversionContext<'_>| {
    ///         let number = ctx.increment("steps");
    ///         Ok(InlineSpec::Strong(format!("{number}. {}", call.body)))
    ///     }
    /// ))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn inline_macro(
        name: impl Into<String>,
        matcher: InlineMatcher,
        processor: impl InlineMacroProcessor + Clone + Send + Sync + 'static,
    ) -> Self {
        Self::inline_macro_with_factory(name, matcher, move || processor.clone())
    }

    /// Create a conversion-local processor that need not be `Clone`, `Send` or `Sync`.
    pub fn inline_macro_with_factory<P: InlineMacroProcessor + 'static>(
        name: impl Into<String>,
        matcher: InlineMatcher,
        factory: impl Fn() -> P + Send + Sync + 'static,
    ) -> Self {
        let name = name.into();
        let prefix = match &matcher {
            InlineMatcher::Full | InlineMatcher::Short => format!("{name}:"),
            InlineMatcher::Delimited { open, .. } => open.clone(),
        };
        Self(Registration::InlineMacro(InlineMacro {
            matcher,
            prefix,
            handler: ProcessorFactory {
                name,
                factory: Arc::new(move || Box::new(factory())),
            },
        }))
    }
}

impl InlineMacro {
    pub(crate) fn name(&self) -> &str {
        &self.handler.name
    }
}

pub(super) struct ConversionSession<'a> {
    timer: crate::timing::ProcessorTimer,
    registry: &'a super::Registry,
    backend: &'a str,
    attributes: Option<&'a DocumentAttributes<'a>>,
    processors: HashMap<usize, Box<dyn InlineMacroProcessor>>,
    counters: HashMap<String, usize>,
}

impl<'a> ConversionSession<'a> {
    pub(super) fn new(
        registry: &'a super::Registry,
        backend: &'a str,
        attributes: Option<&'a DocumentAttributes<'a>>,
        timer: crate::timing::ProcessorTimer,
    ) -> Self {
        Self {
            timer,
            registry,
            backend,
            attributes,
            processors: HashMap::new(),
            counters: HashMap::new(),
        }
    }

    pub(super) fn expand<'doc>(
        &mut self,
        arena: &'doc bumpalo::Bump,
        document: DocumentRef<'_>,
        call: &RetainedInline<'doc>,
        warnings: &mut Vec<Warning>,
    ) -> Result<Vec<crate::InlineNode<'doc>>, super::EditError> {
        use crate::InlineNode;
        let location = &call.literal.location;
        let args = &call.args;
        let origin = SourceLocation::at_location(args.file.clone(), location.clone());
        let Some((index, entry)) = self.registry.inline_registration(&args.name) else {
            return Ok(vec![InlineNode::Plain(call.literal.clone())]);
        };
        let processor = self
            .processors
            .entry(index)
            .or_insert_with(|| (entry.handler.factory)());
        let mut context = InlineConversionContext {
            backend: self.backend,
            document,
            attributes: self.attributes,
            source_attributes: &args.attributes,
            counters: &mut self.counters,
            warnings,
            origin: &origin,
        };
        let substitute = |text| {
            if args.substitute_attributes {
                crate::model::substitution::substitute_attributes(
                    text,
                    args.attributes.reference_mode(),
                    |name| context.attribute(name),
                )
            } else {
                std::borrow::Cow::Borrowed(text)
            }
        };
        let target = substitute(args.target);
        let body = substitute(args.body);
        let output = self
            .timer
            .measure(super::ExtensionKind::InlineMacro, entry.name(), || {
                processor.process(
                    &InlineInvocation {
                        target: &target,
                        body: &body,
                        source_body: args.body,
                        location: &origin,
                    },
                    &mut context,
                )
            })
            .map_err(|source| super::EditError::Processor {
                location: Box::new(origin.clone()),
                name: Some(args.name.clone()),
                source,
            })?;
        output.build(arena, location, |_, _| {
            Err(super::EditError::new(
                origin.clone(),
                "captured displays require a tree processor",
            ))
        })
    }
}
