use std::{
    collections::{BTreeSet, HashMap},
    mem::take,
    num::NonZeroUsize,
    sync::{Mutex, PoisonError},
};

use acdc_pdf_images::ImageMap;
use typst::{
    comemo::Track, introspection::Introspector, layout::FrameItem, model::Numbering,
    syntax::Source, text::Font,
};
use typst_as_lib::TypstEngine;
use typst_layout::PagedDocument;
use typst_pdf::{PdfOptions, pdf, pdf_in_bundle};

use crate::{
    NamedDestination,
    error::{Error, format_diagnostics},
    resolver::ImageFileResolver,
};

/// Build a Typst engine for `source` with `fonts` and `assets` registered,
/// compile it, and export the laid-out document to PDF bytes.
///
/// Images are served from disk on demand by [`ImageFileResolver`], so their
/// bytes are read only when the compiler needs them and are not retained by
/// this crate after ownership passes to Typst. The bundled syntax-highlight
/// theme is small and stays in memory.
///
/// Compilation and missing-glyph warnings are returned alongside the document
/// so the caller can surface them without failing the build.
pub(crate) fn render(
    source: Source,
    fonts: Vec<Font>,
    assets: &ImageMap,
    named_destinations: &[NamedDestination],
    arabic_start: Option<NonZeroUsize>,
    cache_age: usize,
) -> Result<(Vec<u8>, Vec<String>), Error> {
    let engine = TypstEngine::builder()
        .comemo_evict_max_age(None)
        .main_file(source)
        .fonts(fonts)
        .with_static_file_resolver([(
            acdc_pdf_theme::HIGHLIGHT_THEME_PATH,
            acdc_pdf_theme::highlight_theme(),
        )])
        .add_file_resolver(ImageFileResolver::new(assets))
        .build();

    let result = engine.compile::<PagedDocument>();
    // Export only needs the finished pages. For a one-off render this also
    // releases the source and syntax tree before allocating the PDF buffers.
    drop(engine);
    let mut warnings = collect_warnings(&result.warnings);
    if let Ok(document) = &result.output {
        warnings.extend(missing_glyph_warnings(document));
    }
    // Keep entries available to other compilers during the glyph check.
    // Evict before export and before propagating a compilation error.
    evict(cache_age);
    let document = result.output?;
    let document = match arabic_start {
        Some(start) => label_pages(document, start)?,
        None => document,
    };
    let pdf_options = PdfOptions {
        tagged: true,
        ..PdfOptions::default()
    };
    let pdf = if named_destinations.is_empty() {
        pdf(&document, &pdf_options)
    } else {
        // A label can appear more than once. Keep the first match, even if
        // it has no location, and export in the caller's destination order.
        let labelled = document.introspector().query_labelled();
        let mut locations = HashMap::with_capacity(labelled.len());
        for element in labelled {
            if let Some(label) = element.label() {
                locations
                    .entry(label.resolve())
                    .or_insert_with(|| element.location());
            }
        }
        let anchors = named_destinations
            .iter()
            .filter_map(|destination| {
                let location = locations
                    .get(destination.label.as_str())
                    .copied()
                    .flatten()?;
                Some((location, destination.name.clone().into()))
            })
            .collect::<Vec<_>>();
        drop(locations);
        let link_resolver =
            typst::model::LateLinkResolver::new(None, document.introspector().as_ref());
        pdf_in_bundle(&document, &pdf_options, &anchors, link_resolver.track())
    }
    .map_err(|diagnostics| Error::Pdf(format_diagnostics(&diagnostics)))?;
    Ok((pdf, warnings))
}

/// Typst draws function-based page numbers but only exports PDF labels
/// for fixed patterns. Supply the two patterns once the page order is final.
/// Cloning a page shares the frame and leaves its drawn contents intact.
fn label_pages(mut document: PagedDocument, start: NonZeroUsize) -> Result<PagedDocument, Error> {
    let pattern = |s: &str| {
        s.parse()
            .map(Numbering::Pattern)
            .map_err(|why: &str| Error::Pdf(why.to_owned()))
    };
    let roman = pattern("i")?;
    let arabic = pattern("1")?;
    let transition = start.get() - 1;
    let pages = document
        .pages()
        .iter()
        .cloned()
        .enumerate()
        .map(|(index, mut page)| {
            page.numbering = Some(if index < transition {
                roman.clone()
            } else {
                arabic.clone()
            });
            // typst-pdf uses a nonzero number for an explicit PDF /St offset.
            // Omit it throughout each range. The reader starts at 1 on each
            // style change and counts the remaining pages automatically.
            page.number = 0;
            page
        })
        .collect();
    let info = take(document.info_mut());
    drop(document);
    Ok(PagedDocument::new(pages, info))
}

/// Typst shares one cache across all documents. Concurrent evictions walk
/// the same entries and compete for each write lock in turn. Serialize just
/// that walk, leaving compilation and PDF export parallel.
pub(crate) fn evict(max_age: usize) {
    static EVICTION: Mutex<()> = Mutex::new(());
    let _guard = EVICTION.lock().unwrap_or_else(PoisonError::into_inner);
    typst::comemo::evict(max_age);
}

fn missing_glyph_warnings(document: &PagedDocument) -> Vec<String> {
    let mut missing = BTreeSet::new();
    let mut frames = document
        .pages()
        .iter()
        .map(|page| &page.frame)
        .collect::<Vec<_>>();
    while let Some(frame) = frames.pop() {
        for (_, item) in frame.items() {
            match item {
                FrameItem::Group(group) => frames.push(&group.frame),
                FrameItem::Text(text) => {
                    // Inspect shaped output after font fallback. A PDF can retain
                    // extractable text while drawing the missing-glyph box.
                    for glyph in &text.glyphs {
                        if glyph.id == 0
                            && let Some(source) = text.text.get(glyph.range())
                        {
                            missing.insert(source);
                        }
                    }
                }
                FrameItem::Shape(..)
                | FrameItem::Image(..)
                | FrameItem::Link(..)
                | FrameItem::Tag(_) => {}
            }
        }
    }
    missing
        .into_iter()
        .map(|text| {
            let codes = text
                .chars()
                .map(|ch| format!("U+{:04X}", u32::from(ch)))
                .collect::<Vec<_>>()
                .join(" ");
            format!("missing glyph for {text:?} ({codes}); add a font that supports this text")
        })
        .collect()
}

fn collect_warnings(warnings: &[typst::diag::SourceDiagnostic]) -> Vec<String> {
    if warnings.is_empty() {
        Vec::new()
    } else {
        format_diagnostics(warnings)
            .lines()
            .map(|line| line.trim_start_matches("  - ").to_owned())
            .collect()
    }
}
