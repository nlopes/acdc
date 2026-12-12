//! An application makes registrations available, selects them, then parses and converts.

use std::error::Error;

use acdc_converters_core::{
    Converter as _, Diagnostics, Options,
    pipeline::{ExtensionCatalog, Pipeline},
};
use acdc_converters_html::Converter;
use acdc_parser::{
    Options as ParserOptions,
    extensions::{
        BlockMacroOutput, BlockMacroProcessor, Extension, MacroExecutionContext, MacroInvocation,
        ProcessorError, Registry,
    },
};

#[derive(Clone)]
struct Greeting;

impl BlockMacroProcessor for Greeting {
    fn process(
        &mut self,
        invocation: &MacroInvocation<'_>,
        _: &mut MacroExecutionContext,
    ) -> Result<BlockMacroOutput, ProcessorError> {
        Ok(BlockMacroOutput::Paragraph(format!(
            "Hello, {}!",
            invocation.target
        )))
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut registrations = Registry::builder();
    registrations.register(Extension::block_macro("greet", Greeting))?;
    let mut available = ExtensionCatalog::default();
    available.register("greetings", registrations.build())?;

    // Registration and selection do not clone the processor.
    let selected = available.select(["greetings"])?.ok_or("empty selection")?;
    let pipeline = Pipeline::new(Converter::new(
        Options::builder().embedded(true).build(),
        ParserOptions::builder(),
    )?)
    .with_extensions(selected);
    let parsed = pipeline.parse("ifdef::backend-html5[]\ngreet::World[]\nendif::[]")?;
    for warning in parsed.warnings() {
        eprintln!("{warning}");
    }
    let source = pipeline.converter().warning_source();
    let mut warnings = Vec::new();
    pipeline.write_to(
        parsed.document(),
        std::io::stdout().lock(),
        None,
        None,
        &mut Diagnostics::new(&source, &mut warnings),
    )?;
    for warning in warnings {
        eprintln!("{warning}");
    }
    Ok(())
}
