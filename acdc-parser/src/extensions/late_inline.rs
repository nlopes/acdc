//! Authored inline macros evaluated against one conversion's finalized document.

use std::collections::HashMap;

use crate::{SourceLocation, ast::DocumentRef};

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
    pub(super) counters: &'a mut HashMap<String, usize>,
    pub(super) warnings: &'a mut dyn FnMut(String),
}

impl InlineConversionContext<'_> {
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
        (self.warnings)(message.into());
    }
}

/// Prepared inline output. Text is literal and uses ordinary backend escaping.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum InlineMacroOutput {
    Text(String),
    Strong(String),
    Emphasis(String),
    LineBreak,
}

/// A processor instance belongs to one conversion and is created on first use.
pub trait InlineMacroProcessor {
    /// # Errors
    /// Returning an error stops preparation before output is written.
    fn process(
        &mut self,
        call: &InlineInvocation<'_>,
        ctx: &mut InlineConversionContext<'_>,
    ) -> Result<InlineMacroOutput, String>;
}

impl<F> InlineMacroProcessor for F
where
    F: FnMut(
        &InlineInvocation<'_>,
        &mut InlineConversionContext<'_>,
    ) -> Result<InlineMacroOutput, String>,
{
    fn process(
        &mut self,
        call: &InlineInvocation<'_>,
        context: &mut InlineConversionContext<'_>,
    ) -> Result<InlineMacroOutput, String> {
        self(call, context)
    }
}

#[derive(Clone, Debug)]
#[expect(dead_code, reason = "inline macro recognition is not implemented yet")]
pub(crate) struct Registration {
    pub(super) handler: super::registry::ProcessorFactory<dyn InlineMacroProcessor>,
    pub(crate) matcher: InlineMatcher,
    pub(crate) prefix: String,
}
