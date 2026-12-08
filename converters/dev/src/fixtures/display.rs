//! Generic public-API consumer shared by converter fixtures.

use acdc_parser::{
    Error,
    ast::BlockKind,
    extensions::{
        BlockBuilder, BlockContext, DisplayIntent, DocumentEditor, RegistrationError,
        RegistryBuilder, TreeProcessor, TreeProcessorRegistration,
    },
};

pub(super) fn register(builder: &mut RegistryBuilder) -> Result<(), RegistrationError> {
    builder.register_tree_processor(TreeProcessorRegistration::new("fixture-display", || {
        Display
    }))?;
    Ok(())
}

struct Display;

impl TreeProcessor for Display {
    fn process(&mut self, editor: &mut DocumentEditor<'_>) -> Result<(), Error> {
        let requests: Vec<_> = editor
            .query()
            .select(BlockContext::Paragraph)
            .filter_map(|view| {
                let BlockKind::Paragraph(paragraph) = view.block().kind() else {
                    return None;
                };
                let id = paragraph.source_text()?.strip_prefix("Display target: ")?;
                Some((
                    view.target().clone(),
                    id.trim_end().to_owned(),
                    view.source_location(),
                ))
            })
            .collect();
        // Capture the full membership before constructing output or editing targets.
        let mut selected = Vec::new();
        for (output, id, origin) in requests {
            let target = editor
                .query()
                .blocks()
                .find(|view| view.output_id() == Some(id.as_str()))
                .map(|view| view.target().clone())
                .ok_or_else(|| {
                    Error::Extension(
                        Box::new(origin.clone()),
                        format!("fixture display target {id} is absent"),
                    )
                })?;
            selected.push((output, target.clone(), editor.capture(&target)?));
        }
        for (output, _, target) in &selected {
            editor.replace_block(
                output,
                BlockBuilder::unordered_list([
                    vec![target.display(DisplayIntent::Caption)],
                    vec![target.display(DisplayIntent::Title)],
                    vec![target.display(DisplayIntent::CaptionAndTitle)],
                ]),
            )?;
        }
        // The frozen titles keep their formatting and original attribute context;
        // caption requests observe this later edit and the renamed output ID.
        for (_, target, _) in selected {
            if editor
                .query()
                .get(&target)
                .is_some_and(|view| view.output_id() == Some("edited"))
            {
                editor.replace_block(
                    &target,
                    BlockBuilder::listing("changed").with_attributes(
                        "id=renamed,title='Changed *later*',caption='*Updated* <&> '",
                    ),
                )?;
            }
        }
        Ok(())
    }
}
