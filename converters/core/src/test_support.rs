//! Test inputs that only an extension can produce.

use acdc_parser::{
    Options, ParseResult,
    extensions::{
        BlockBuilder, BlockContext, DocumentEditor, Extension, InlineSpec, ProcessorError,
        Registry, TreeProcessor,
    },
};

/// Replaces the document's first paragraph with generated inline content.
#[derive(Clone)]
struct ReplaceParagraph(Vec<InlineSpec>);

impl TreeProcessor for ReplaceParagraph {
    fn process(&mut self, editor: &mut DocumentEditor<'_>) -> Result<(), ProcessorError> {
        let target = editor
            .query()
            .select(BlockContext::Paragraph)
            .next()
            .map(|paragraph| paragraph.target().clone());
        if let Some(target) = target {
            let content = std::mem::take(&mut self.0);
            editor.replace_block(&target, BlockBuilder::paragraph_inlines(content))?;
        }
        Ok(())
    }
}

/// Parse a document whose only paragraph holds `content`, as an extension
/// generates it: each text fragment stays a separate plain-text inline.
pub(crate) fn generated_paragraph(
    content: impl IntoIterator<Item = InlineSpec>,
) -> Result<ParseResult, Box<dyn std::error::Error>> {
    let content: Vec<_> = content.into_iter().collect();
    let mut registry = Registry::builder();
    registry.register(Extension::tree_processor(
        "generated",
        ReplaceParagraph(content),
    ))?;
    let options = Options::builder()
        .with_extension_registry(registry.build())
        .build()?;
    Ok(acdc_parser::parse("Placeholder.", &options)?)
}
