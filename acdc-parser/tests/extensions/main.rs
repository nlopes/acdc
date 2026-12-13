//! Parser integration tests for extensions.

mod block_macros;
mod compound_styles;
mod inline_macros;
mod parity;
mod raw_styles;
mod recovery;
mod timings;

use std::rc::Rc;

use acdc_parser::{
    Options,
    extensions::{
        BlockBuilder, BlockContext, BlockMacro, DocumentEditor, Extension, MacroExecutionContext,
        MacroInvocation, MacroTarget, ProcessorError, RawBlockContext, RawBlockInput,
        ReferenceContext, Registry, TreeProcessor,
    },
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// Checks that a committed macro left one image and no extension placeholder.
#[derive(Clone)]
struct ObserveLogo;

impl TreeProcessor for ObserveLogo {
    fn process(&mut self, editor: &mut DocumentEditor<'_>) -> Result<(), ProcessorError> {
        assert_eq!(editor.query().select(BlockContext::Image).count(), 1);
        assert_eq!(editor.query().select(BlockContext::Extension).count(), 0);
        Ok(())
    }
}

#[test]
fn configured_macros_and_factories_share_one_registration_type() -> TestResult {
    let registrations = [
        BlockMacro::new(
            "example",
            |call: &MacroInvocation<'_>, _: &mut MacroExecutionContext| {
                Ok(BlockBuilder::paragraph(call.target.to_string()).into())
            },
        )
        .with_target(MacroTarget::Required)
        .into(),
        Extension::raw_block_with_factory("example", [RawBlockContext::Listing], || {
            let prefix = Rc::new(String::from("sample"));
            move |input: RawBlockInput<'_>| {
                Ok(Some(BlockBuilder::paragraph(format!(
                    "{prefix}: {}",
                    input.body
                ))))
            }
        }),
        Extension::reference_normalizer_with_factory("example", || {
            let target = Rc::new(String::from("actual"));
            move |reference: &ReferenceContext<'_>| {
                Ok((reference.target() == "alias").then(|| target.to_string()))
            }
        }),
        Extension::tree_processor("example", |editor: &mut DocumentEditor<'_>| {
            assert_eq!(editor.query().select(BlockContext::Paragraph).count(), 3);
            Ok(())
        }),
    ];
    let mut builder = Registry::builder();
    for registration in registrations {
        builder.register(registration)?;
    }
    let options = Options::builder()
        .with_extension_registry(builder.build())
        .build()?;
    let source = "[#actual]\nexample::target[]\n\n[example]\n----\ntext\n----\n\nSee <<alias>>.";
    for _ in 0..2 {
        let parsed = acdc_parser::parse(source, &options)?;
        assert!(parsed.warnings().is_empty(), "{:?}", parsed.warnings());
    }
    assert!(acdc_parser::parse("example::[]", &options).is_err());
    Ok(())
}
