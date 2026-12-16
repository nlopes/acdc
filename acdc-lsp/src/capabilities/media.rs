use std::convert::Infallible;

use acdc_converters_core::{TraversalContext, visitor::BlockVisitor};
use acdc_parser::{
    ColumnStyle, FormatKind, Location,
    ast::{
        BlockKind, BlockRef, ColumnFormatRef, ContentRef, ContentRole, DocumentRef, InlineKind,
        SourceKind, SourceRef, StructuralRef, TableCellRef, TableRef,
    },
};

use crate::state::document::OwnedSource;

/// Index selected media content with source-ordered attributes and cell scopes.
pub(crate) fn collect_media_sources(document: DocumentRef<'_>) -> Vec<(OwnedSource, Location)> {
    let mut sources = Vec::new();
    let mut context = TraversalContext::new(document.attributes());
    let Ok(()) = context.visit_blocks(&mut MediaVisitor(&mut sources), document.blocks());
    sources
}

struct MediaVisitor<'out>(&'out mut Vec<(OwnedSource, Location)>);

impl<'doc> BlockVisitor<'doc> for MediaVisitor<'_> {
    type Error = Infallible;

    fn visit_block(
        &mut self,
        context: &mut TraversalContext<'doc>,
        block: BlockRef<'doc>,
    ) -> Result<(), Self::Error> {
        collect_node(block.into(), context, self.0);
        Ok(())
    }
}

fn collect_node<'doc>(
    node: StructuralRef<'doc>,
    context: &mut TraversalContext<'doc>,
    sources: &mut Vec<(OwnedSource, Location)>,
) {
    collect_field(node, ContentRole::Caption, context, sources);
    match node {
        StructuralRef::Block(block) => match block.kind() {
            BlockKind::Image(image) => {
                collect_field(node, ContentRole::Alt, context, sources);
                sources.push((
                    resolve_source(image.source(), context),
                    image.location().into(),
                ));
            }
            BlockKind::Audio(audio) => {
                sources.push((
                    resolve_source(audio.source(), context),
                    audio.location().into(),
                ));
            }
            BlockKind::Video(video) => {
                sources.push((
                    resolve_source(video.source(), context),
                    video.location().into(),
                ));
            }
            BlockKind::Paragraph(_)
            | BlockKind::DelimitedListing(_)
            | BlockKind::DelimitedLiteral(_)
            | BlockKind::DelimitedPassthrough(_)
            | BlockKind::DelimitedVerse(_)
            | BlockKind::DelimitedComment(_) => {
                collect_field(node, ContentRole::Body, context, sources);
            }
            BlockKind::DelimitedTable(table) => {
                collect_table(table, context, sources);
                return;
            }
            BlockKind::DocumentAttribute(_)
            | BlockKind::Section(_)
            | BlockKind::Admonition(_)
            | BlockKind::DelimitedExample(_)
            | BlockKind::DelimitedOpen(_)
            | BlockKind::DelimitedSidebar(_)
            | BlockKind::DelimitedQuote(_)
            | BlockKind::OrderedList(_)
            | BlockKind::UnorderedList(_)
            | BlockKind::DescriptionList(_)
            | BlockKind::CalloutList(_) => {}
            BlockKind::DiscreteHeading(_)
            | BlockKind::TableOfContents(_)
            | BlockKind::ThematicBreak(_)
            | BlockKind::PageBreak(_)
            | BlockKind::Comment(_)
            | BlockKind::DelimitedStem(_)
            | _ => return,
        },
        StructuralRef::ListItem(_)
        | StructuralRef::CalloutListItem(_)
        | StructuralRef::DescriptionListDefinition(_) => {
            collect_field(node, ContentRole::ListPrincipal, context, sources);
        }
        StructuralRef::DescriptionListItem(_) => {}
        StructuralRef::DescriptionListTerm(_)
        | StructuralRef::Document(_)
        | StructuralRef::Header(_)
        | StructuralRef::TableRow(_)
        | StructuralRef::TableCell(_)
        | _ => return,
    }
    for child in node.children() {
        if let StructuralRef::Block(block) = child {
            let Ok(()) = context.visit_block(&mut MediaVisitor(sources), block);
        } else {
            collect_node(child, context, sources);
        }
    }
}

fn collect_field(
    node: StructuralRef<'_>,
    role: ContentRole,
    context: &TraversalContext<'_>,
    sources: &mut Vec<(OwnedSource, Location)>,
) {
    for field in node.content_fields().filter(|field| field.role() == role) {
        collect_inlines(field.content(), context, sources);
    }
}

fn collect_table<'doc>(
    table: TableRef<'doc>,
    context: &mut TraversalContext<'doc>,
    sources: &mut Vec<(OwnedSource, Location)>,
) {
    for row in table
        .header()
        .into_iter()
        .chain(table.rows())
        .chain(table.footer())
    {
        for (index, cell) in row.cells().enumerate() {
            let style = cell.style().unwrap_or_else(|| {
                table
                    .columns()
                    .nth(index)
                    .map_or(ColumnStyle::Default, ColumnFormatRef::style)
            });
            if style == ColumnStyle::AsciiDoc {
                context.with_table_cell(cell, |context| collect_cell(cell, context, sources));
            } else {
                collect_cell(cell, context, sources);
            }
        }
    }
}

fn collect_cell<'doc>(
    cell: TableCellRef<'doc>,
    context: &mut TraversalContext<'doc>,
    sources: &mut Vec<(OwnedSource, Location)>,
) {
    let Ok(()) = context.visit_blocks(&mut MediaVisitor(sources), cell.blocks());
}

fn collect_inlines(
    nodes: ContentRef<'_>,
    context: &TraversalContext<'_>,
    sources: &mut Vec<(OwnedSource, Location)>,
) {
    for inline in nodes.inlines() {
        let selected_span = matches!(
            inline.kind(),
            InlineKind::Formatted(span)
                if !matches!(
                    span.kind(),
                    FormatKind::DoubleQuoted | FormatKind::SingleQuoted
                )
        );
        for field in inline.content_fields() {
            if matches!(
                field.role(),
                ContentRole::Alt
                    | ContentRole::Tooltip
                    | ContentRole::ButtonLabel
                    | ContentRole::KeyboardKey
                    | ContentRole::MenuTarget
                    | ContentRole::MenuItem
            ) || (selected_span && field.role() == ContentRole::Span)
            {
                collect_inlines(field.content(), context, sources);
            }
        }
        if let InlineKind::Image(image) = inline.kind() {
            sources.push((
                resolve_source(image.source(), context),
                image.location().into(),
            ));
        }
    }
}

fn resolve_source(source: SourceRef<'_>, context: &TraversalContext<'_>) -> OwnedSource {
    // The parser can represent a data URI as a path. Avoid copying the
    // payload into the index or a missing-file diagnostic on each edit.
    let embedded = |bytes: &[u8]| {
        bytes
            .get(..5)
            .is_some_and(|s| s.eq_ignore_ascii_case(b"data:"))
    };
    let path = match source.kind() {
        SourceKind::Path(path) if embedded(path.as_os_str().as_encoded_bytes()) => {
            return OwnedSource::Embedded;
        }
        SourceKind::Url(text) | SourceKind::Name(text) if embedded(text.as_bytes()) => {
            return OwnedSource::Embedded;
        }
        SourceKind::Path(path) => path,
        SourceKind::Url(url) => return OwnedSource::Url(url.to_owned()),
        SourceKind::Name(name) => return OwnedSource::Name(name.to_owned()),
        _ => return OwnedSource::Name(source.to_string()),
    };
    if path.is_absolute() {
        return OwnedSource::Path(path.to_path_buf());
    }
    let Some(directory) = context
        .get("imagesdir")
        .and_then(|value| value.text())
        .filter(|directory| !directory.is_empty())
    else {
        return OwnedSource::Path(path.to_path_buf());
    };
    if directory.contains("://") || directory.starts_with("//") {
        OwnedSource::Url(format!(
            "{}/{}",
            directory.trim_end_matches('/'),
            path.display()
        ))
    } else {
        OwnedSource::Path(std::path::Path::new(directory).join(path))
    }
}

#[cfg(test)]
mod tests {
    use super::{OwnedSource, collect_media_sources};

    #[test]
    fn embedded_images_do_not_copy_the_payload_into_the_index()
    -> Result<(), Box<dyn std::error::Error>> {
        for mode in [
            acdc_parser::CompatibilityMode::Asciidoctor,
            acdc_parser::CompatibilityMode::Draft,
        ] {
            let parsed = acdc_parser::parse(
                ":a: data:image/png;base64,Zm9v\n:b: DaTa:image/png;base64,YmFy\n\n\
                 image::{a}[A]\n\nimage::{b}[B]\n",
                &acdc_parser::Options::builder()
                    .with_compatibility_mode(mode)
                    .build()?,
            )?;
            let sources = collect_media_sources(parsed.document());
            assert!(
                matches!(
                    sources.as_slice(),
                    [(OwnedSource::Embedded, _), (OwnedSource::Embedded, _)]
                ),
                "{mode:?} {sources:?}"
            );
        }
        Ok(())
    }

    #[test]
    fn media_index_retains_literal_quotes_in_image_directories()
    -> Result<(), Box<dyn std::error::Error>> {
        for mode in [
            acdc_parser::CompatibilityMode::Asciidoctor,
            acdc_parser::CompatibilityMode::Draft,
        ] {
            let parsed = acdc_parser::parse(
                ":imagesdir: 'media files'\n\nimage::photo.svg[Photo]\n",
                &acdc_parser::Options::builder()
                    .with_compatibility_mode(mode)
                    .build()?,
            )?;
            let sources = collect_media_sources(parsed.document());
            let [(source, _)] = sources.as_slice() else {
                return Err("one media source".into());
            };
            assert_eq!(
                source,
                &OwnedSource::Path(std::path::PathBuf::from("'media files'/photo.svg"))
            );
        }
        Ok(())
    }
}
