//! Compiles a Typst markup string into PDF bytes.
//!
//! This is the only crate that depends on the Typst compiler. Everything
//! upstream produces a plain `String`, keeping the heavy dependency isolated
//! behind a string boundary.
#![forbid(unsafe_code)]

mod engine;
mod error;
mod fonts;
mod resolver;

use std::{
    borrow::Cow,
    collections::HashSet,
    fs::File,
    io::{self, Read, Seek, Write},
    num::NonZeroUsize,
    ops::Range,
    path::{Path, PathBuf},
    sync::LazyLock,
};

use acdc_pdf_images::{ImageMap, ValidatedImages};
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;
use typst::syntax::Source;

pub use error::Error;
pub use fonts::estimated_body_width;
pub use resolver::ImagePreparation;

static RAW_LANGUAGES: LazyLock<HashSet<String>> = LazyLock::new(|| {
    typst::text::RawElem::languages()
        .into_iter()
        .flat_map(|(name, extensions)| std::iter::once(name).chain(extensions))
        .map(str::to_ascii_lowercase)
        .collect()
});

/// Whether Typst has a bundled syntax definition for a language name or tag.
#[must_use]
pub fn supports_raw_language(language: &str) -> bool {
    RAW_LANGUAGES.contains(language)
        || language.bytes().any(|byte| byte.is_ascii_uppercase())
            && RAW_LANGUAGES.contains(&language.to_ascii_lowercase())
}

/// Options controlling how markup is compiled to a PDF.
#[derive(Debug, Clone, Default)]
pub struct RenderConfig {
    /// Extra directories to search for fonts (ttf/otf/ttc/otc). Fonts found
    /// here are registered alongside the bundled fonts, so a brand family
    /// supplied at runtime is used wherever the markup asks for it.
    pub font_dirs: Vec<PathBuf>,
    /// Label-to-name mappings to publish as PDF named destinations.
    pub named_destinations: Vec<NamedDestination>,
}

/// A Typst label and its exported PDF destination name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedDestination {
    label: String,
    name: String,
}

impl NamedDestination {
    /// Create a named destination for a generated Typst label.
    #[must_use]
    pub fn new(label: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            name: name.into(),
        }
    }
}

/// PDF bytes and non-fatal rendering warnings.
#[derive(Debug, Clone)]
pub struct RenderedPdf {
    /// The PDF file contents.
    pub pdf: Vec<u8>,
    /// Non-fatal compilation and missing-glyph warnings, if any.
    pub warnings: Vec<String>,
}

/// Compile a Typst markup string into PDF bytes, embedding the resolved images
/// referenced by the markup.
///
/// # Errors
/// Returns [`Error`] if a font directory can't be read, the markup fails to
/// compile, or PDF export fails.
pub fn render_pdf(
    markup: &str,
    assets: &ImageMap,
    config: &RenderConfig,
) -> Result<RenderedPdf, Error> {
    render_pdf_owned(markup.to_owned(), assets, config)
}

/// Compile a generated document without copying its Typst source.
///
/// # Errors
/// Returns the same errors as [`render_pdf`].
pub fn render_pdf_owned(
    markup: String,
    assets: &ImageMap,
    config: &RenderConfig,
) -> Result<RenderedPdf, Error> {
    render_source(Source::detached(markup), assets, config, None, Some(0))
}

/// Render acdc markup with an optional transition from Roman to Arabic
/// page labels. The transition is the one-based physical page numbered 1.
/// A preview session may reuse a previous result for identical inputs.
/// Always resolve images afresh. For arbitrary Typst source, including
/// documents that read the clock, use [`render_pdf_owned`] instead.
///
/// # Errors
/// Returns the same errors as [`render_pdf`].
pub fn render_generated_pdf(
    markup: String,
    assets: &ImageMap,
    config: &RenderConfig,
    arabic_start: Option<NonZeroUsize>,
    session: Option<&mut PreviewSession>,
) -> Result<RenderedPdf, Error> {
    let Some(session) = session else {
        return render_source(
            Source::detached(markup),
            assets,
            config,
            arabic_start,
            Some(0),
        );
    };
    if !config.font_dirs.is_empty() {
        return session.compile(markup, assets, config, arabic_start);
    }
    // Above the source limit we discard the syntax tree after compilation.
    // A digest still lets an unchanged document reuse the previous PDF.
    let large_source = (markup.len() > PreviewSession::MAX_SOURCE_BYTES)
        .then(|| <[u8; 32]>::from(Sha256::digest(markup.as_bytes())));
    let images = assets.validated_images();
    if let Some(previous) = &mut session.output
        && previous.arabic_start == arabic_start
        && previous.images == images
        && match large_source {
            Some(digest) => previous.large_source == Some(digest),
            None => session.source.as_ref().is_some_and(|s| s.text() == markup),
        }
        && previous.destinations == config.named_destinations
        && let Some(pdf) = previous.pdf.read()
    {
        return Ok(RenderedPdf {
            pdf: pdf.into_owned(),
            warnings: previous.warnings.clone(),
        });
    }
    let result = session.compile(markup, assets, config, arabic_start)?;
    let destinations = &config.named_destinations;
    let pdf = if PreviewOutput::fits(&result, destinations, &images) {
        SavedPdf::Bytes(result.pdf.clone())
    } else if PreviewOutput::metadata_bytes(&result, destinations, &images)
        <= PreviewOutput::MAX_BYTES
    {
        SavedPdf::published(&result.pdf)
    } else {
        return Ok(result);
    };
    session.output = Some(PreviewOutput {
        large_source,
        arabic_start,
        destinations: destinations.clone(),
        images,
        pdf,
        warnings: result.warnings.clone(),
    });
    Ok(result)
}

fn render_source(
    source: Source,
    assets: &ImageMap,
    config: &RenderConfig,
    arabic_start: Option<NonZeroUsize>,
    cache_age: Option<usize>,
) -> Result<RenderedPdf, Error> {
    let (pdf, warnings) = engine::render(source, assets, config, arabic_start, cache_age)?;
    Ok(RenderedPdf { pdf, warnings })
}

/// Incremental compilation for repeated previews of one document.
///
/// Typst's memoization cache is process-wide. Use a single session in a
/// dedicated preview process and drop it when the active document changes.
/// One-off conversions should use [`render_pdf_owned`].
#[derive(Default)]
pub struct PreviewSession {
    source: Option<Source>,
    // Size of the root at the last full parse, before any incremental edits.
    original_children: usize,
    output: Option<PreviewOutput>,
    cleanup: Cleanup,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Cleanup {
    #[default]
    Immediate,
    AfterPublication,
    Pending,
}

struct PreviewOutput {
    large_source: Option<[u8; 32]>,
    arabic_start: Option<NonZeroUsize>,
    destinations: Vec<NamedDestination>,
    images: ValidatedImages,
    pdf: SavedPdf,
    warnings: Vec<String>,
}

enum SavedPdf {
    Bytes(Vec<u8>),
    Published {
        len: usize,
        digest: [u8; 32],
        file: Option<File>,
    },
}

impl SavedPdf {
    fn published(bytes: &[u8]) -> Self {
        Self::Published {
            len: bytes.len(),
            digest: Sha256::digest(bytes).into(),
            file: None,
        }
    }

    // Use the handle from publication. Never reopen the path. A viewer
    // can modify the file, so both readers must still check its digest.
    fn take_published(&mut self) -> Option<(File, usize, [u8; 32])> {
        let Self::Published { len, digest, file } = self else {
            return None;
        };
        let mut file = file.take()?;
        let metadata = file.metadata().ok()?;
        if !metadata.is_file() || metadata.len() != *len as u64 {
            return None;
        }
        file.rewind().ok()?;
        Some((file, *len, *digest))
    }

    fn read(&mut self) -> Option<Cow<'_, [u8]>> {
        if let Self::Bytes(bytes) = self {
            return Some(Cow::Borrowed(bytes));
        }
        let (mut file, len, digest) = self.take_published()?;
        let mut bytes = vec![0; len];
        file.read_exact(&mut bytes).ok()?;
        (<[u8; 32]>::from(Sha256::digest(&bytes)) == digest).then_some(Cow::Owned(bytes))
    }
}

impl PreviewOutput {
    // A small source can produce a large PDF. Limit the saved copy, including
    // diagnostics and the destination names that are separate from the markup.
    const MAX_BYTES: usize = 8 * 1024 * 1024;

    fn fits(
        rendered: &RenderedPdf,
        destinations: &[NamedDestination],
        images: &ValidatedImages,
    ) -> bool {
        rendered.pdf.len() + Self::metadata_bytes(rendered, destinations, images) <= Self::MAX_BYTES
    }

    fn metadata_bytes(
        rendered: &RenderedPdf,
        destinations: &[NamedDestination],
        images: &ValidatedImages,
    ) -> usize {
        images.size_bytes()
            + std::mem::size_of_val(destinations)
            + std::mem::size_of_val(rendered.warnings.as_slice())
            + destinations
                .iter()
                .map(|d| d.label.len() + d.name.len())
                .sum::<usize>()
            + rendered.warnings.iter().map(String::len).sum::<usize>()
    }
}

impl PreviewSession {
    // Compilation state can be much larger than its source. Account for
    // expanded includes here, even when the editor buffer itself is small.
    const MAX_SOURCE_BYTES: usize = 2 * 1024 * 1024;

    /// Create a session for a worker that can release unused layout after
    /// publishing the PDF. Call [`Self::finish_preview`] after sending each
    /// response, before taking the next request.
    ///
    /// The default session does this work during the render.
    #[must_use]
    pub fn with_deferred_cleanup() -> Self {
        Self {
            source: None,
            original_children: 0,
            output: None,
            cleanup: Cleanup::AfterPublication,
        }
    }

    /// Release any obsolete layout after publishing the latest preview.
    /// Calling this more than once for the same render has no effect.
    pub fn finish_preview(&mut self) {
        if self.cleanup == Cleanup::Pending {
            self.cleanup = Cleanup::AfterPublication;
            engine::evict(1);
        }
    }

    /// Repeat a warning-free generated preview without rebuilding its markup.
    ///
    /// The caller must know that the document, settings and all inputs to
    /// generation are unchanged. Any image request, even one that failed,
    /// requires fresh resolution before [`Self::repeat_with_images`]
    /// or [`Self::render_generated`].
    /// As with a regular preview, publish the result and offer the new file
    /// to [`Self::record_published_pdf`] before repeating it again.
    pub fn repeat_without_images(&mut self) -> Option<Cow<'_, [u8]>> {
        self.unillustrated_pdf()?.read()
    }

    fn unillustrated_pdf(&mut self) -> Option<&mut SavedPdf> {
        let output = self.output.as_mut()?;
        if output.images.has_sources() || !output.warnings.is_empty() {
            return None;
        }
        Some(&mut output.pdf)
    }

    /// Copy an unchanged, file-backed preview into a new temporary file.
    ///
    /// The caller must check the same inputs as for [`Self::repeat_without_images`].
    /// Use a private directory on the same filesystem as the output. Publish
    /// the returned file and pass its handle to [`Self::record_published_pdf`].
    /// If this returns `None`, try [`Self::repeat_without_images`] for a PDF
    /// held in memory or render again.
    ///
    /// # Errors
    /// Returns an error if creating or writing the temporary file fails.
    pub fn copy_published_without_images(
        &mut self,
        directory: &Path,
    ) -> io::Result<Option<NamedTempFile>> {
        let Some((mut file, len, digest)) =
            self.unillustrated_pdf().and_then(SavedPdf::take_published)
        else {
            return Ok(None);
        };
        // Discard the private copy on a short read or a digest mismatch.
        let mut temp = NamedTempFile::new_in(directory)?;
        let mut sum = Sha256::new();
        let mut remaining = len;
        let mut buffer = vec![0; len.min(256 * 1024)];
        while remaining > 0 {
            buffer.truncate(remaining);
            if file.read_exact(&mut buffer).is_err() {
                return Ok(None);
            }
            sum.update(&buffer);
            temp.write_all(&buffer)?;
            remaining -= buffer.len();
        }
        Ok((<[u8; 32]>::from(sum.finalize()) == digest).then_some(temp))
    }

    /// Repeat a warning-free preview after resolving all its images again.
    ///
    /// The caller must know that the document, image source names, settings
    /// and other inputs to generation are unchanged. Resolve the same names
    /// under the current permissions and quotas before calling this method.
    /// If any image changed or failed to resolve, regenerate the markup.
    pub fn repeat_with_images(&mut self, images: &ImageMap) -> Option<Cow<'_, [u8]>> {
        let output = self.output.as_mut()?;
        if !output.warnings.is_empty() || !output.images.matches_resolved(images) {
            return None;
        }
        output.pdf.read()
    }

    /// Offer the file just published for the latest generated preview.
    /// Only PDFs too large for the in-memory cache need a file. The next
    /// render consumes the handle, checking its contents before reuse.
    /// An absent, unreadable or modified file simply triggers a fresh render.
    pub fn record_published_pdf(&mut self, published: File) {
        if let Some(PreviewOutput {
            pdf: SavedPdf::Published { file, .. },
            ..
        }) = &mut self.output
        {
            *file = Some(published);
        }
    }

    /// Validations from the previous successful render of this document.
    #[must_use]
    pub fn validated_images(&self) -> Option<&ValidatedImages> {
        self.output.as_ref().map(|previous| &previous.images)
    }

    /// Render markup generated by the acdc PDF converter. This markup never
    /// reads the clock. The caller must resolve images into fresh, immutable
    /// snapshots on each request, including requests with identical markup.
    /// For arbitrary Typst source, use [`Self::render`] instead.
    ///
    /// # Errors
    /// Returns the same errors as [`render_pdf`].
    pub fn render_generated(
        &mut self,
        markup: String,
        assets: &ImageMap,
        config: &RenderConfig,
    ) -> Result<RenderedPdf, Error> {
        render_generated_pdf(markup, assets, config, None, Some(self))
    }

    /// Render the latest revision, resolving fonts and assets afresh.
    ///
    /// # Errors
    /// Returns the same errors as [`render_pdf`].
    pub fn render(
        &mut self,
        markup: String,
        assets: &ImageMap,
        config: &RenderConfig,
    ) -> Result<RenderedPdf, Error> {
        self.compile(markup, assets, config, None)
    }

    fn compile(
        &mut self,
        markup: String,
        assets: &ImageMap,
        config: &RenderConfig,
        arabic_start: Option<NonZeroUsize>,
    ) -> Result<RenderedPdf, Error> {
        self.output = None;
        if markup.len() > Self::MAX_SOURCE_BYTES {
            self.clear();
            let result = render_source(
                Source::detached(markup),
                assets,
                config,
                arabic_start,
                Some(0),
            );
            // Layout releases its cache before export to keep the peak low.
            // Export can then cache compressed images. This preview keeps
            // no source, so closing it would skip the usual cache cleanup.
            if assets.images().next().is_some() {
                engine::evict(0);
            }
            return result;
        }

        // Also bound the lifetime of obsolete layout if a client skipped
        // finish_preview after a failed publication.
        self.finish_preview();
        let source = if let Some(source) = &mut self.source {
            let previous_len = source.text().len();
            let previous_root = source.root().span();
            update_source(source, markup, &mut self.original_children);
            // The cache holds decoded images, which can still be useful
            // after a rewrite.
            if config.font_dirs.is_empty() && assets.images().next().is_none() {
                if source.root().span() != previous_root {
                    // Typst renumbered the tree. Release the old layout before
                    // building its replacement, even for a short new document.
                    engine::evict(0);
                } else if self.cleanup == Cleanup::AfterPublication
                    && previous_len >= 256 * 1024
                    && source.text().len() <= (previous_len / 4).min(128 * 1024)
                {
                    // After a large cut, releasing the deleted pages can take
                    // longer than exporting the few pages that remain.
                    self.cleanup = Cleanup::Pending;
                }
            }
            source.clone()
        } else {
            let source = self.source.insert(Source::detached(markup));
            self.original_children = source.root().children().len();
            source.clone()
        };
        // Keep only entries used by this compilation. The source and image
        // resolver never enter the shared engine.
        let cache_age = (self.cleanup != Cleanup::Pending).then_some(1);
        let result = render_source(source, assets, config, arabic_start, cache_age);
        if result.is_err() {
            self.clear();
        }
        result
    }

    fn clear(&mut self) {
        if self.cleanup == Cleanup::Pending {
            self.cleanup = Cleanup::AfterPublication;
        }
        if self.source.take().is_some() {
            engine::evict(0);
        }
    }
}

impl Drop for PreviewSession {
    fn drop(&mut self) {
        self.clear();
    }
}

// Typst rebuilds the line index from each edit to the end of the source.
// Replacing words often preserves the shape of the syntax tree even on a
// fresh parse. Inserting markup can move the spans of every node after it,
// so it's worth keeping the unchanged parts for more edits in that case.
const MAX_TEXT_EDITS: usize = 48;
// After a structural change, subsequent word replacements also benefit
// from keeping spans. For very dispersed edits the line index dominates.
const MAX_FOLLOW_UP_EDITS: usize = 192;
const MAX_SOURCE_EDITS: usize = 768;
const MIN_SHARED_BYTES: usize = 64;
const MIN_ANCHOR_BYTES: usize = 16;

// An edit to a heading also updates the table of contents. Replacing the
// whole interval invalidates the unchanged layout rules between them.
fn update_source(source: &mut Source, text: impl Into<String>, original_children: &mut usize) {
    let text = text.into();
    let previous = source.text();
    let (mut range, mut replacement) = changed_text(previous, &text, 0);
    if range.is_empty() && replacement.is_empty() {
        return;
    }
    let mut changes = Vec::new();
    let mut touched = 0;
    let shorter = !text.is_empty() && text.len() <= previous.len() / 4;
    // Dropping the last table or listing also removes its setup near the
    // start. Find the surviving text before splitting at a page break, or
    // the whole contents page can look like part of the deletion.
    while shorter
        && changes.len() < MAX_TEXT_EDITS
        && replacement.len() >= MIN_SHARED_BYTES
        && let Some(old) = previous.get(range.clone())
        && let Some(skip) = old.find(deletion_anchor(replacement))
    {
        let resume = range.start + skip;
        changes.push((range.start..resume, ""));
        touched += skip;
        (range, replacement) = changed_text(&old[skip..], replacement, resume);
    }

    let mut look_for_pages = true;
    // A small group of changes at the start of a long document can
    // cost more to split than it saves in reused layout.
    while changes.len() + 1 < MAX_SOURCE_EDITS
        && range.len() >= previous.len() / MAX_SOURCE_EDITS
        && let Some(changed) = previous.get(range.clone())
    {
        // Once either suffix runs out of page breaks, no later edit can
        // contain a matching pair. Avoid scanning the same text each time.
        let page = if look_for_pages {
            page_boundary(changed, replacement)
        } else {
            None
        };
        look_for_pages = page.is_some();
        let Some((old_at, new_at)) = page.or_else(|| edit_boundary(changed, replacement)) else {
            break;
        };
        let (old_front, old_back) = changed.split_at(old_at);
        let (new_front, new_back) = replacement.split_at(new_at);
        let front = changed_text(old_front, new_front, range.start);
        touched += front.0.len();
        changes.push(front);
        (range, replacement) = changed_text(old_back, new_back, range.start + old_at);
    }
    let replaced = touched + range.len();
    let last = (range, replacement);
    // A changed number of top-level nodes suggests that a fresh parse
    // would renumber even the paragraphs we didn't touch. This is only
    // a cost estimate. Both paths apply all the changes.
    let shifted = source.root().children().len() != *original_children;
    let limit = if shifted {
        MAX_FOLLOW_UP_EDITS
    } else {
        MAX_TEXT_EDITS
    };
    let keep_spans = || {
        changes.len() < limit
            || changes.iter().chain([&last]).any(|(span, with)| {
                // A change from #strong to #emph keeps its leading #.
                (shifted && previous.get(..span.start).is_some_and(|s| s.ends_with('#')))
                    || previous
                        .get(span.clone())
                        .is_some_and(|old| changes_markup(old, with))
            })
    };
    // After a large deletion, most of the new document may still be
    // unchanged. Keep those spans if the remaining text is small enough
    // to lay out alongside the old pages. For a larger rewrite the two
    // layouts would raise the peak, so leave room for a fresh compile.
    let large_cut = shorter
        && changes.len() < MAX_TEXT_EDITS
        && previous.len() - replaced >= text.len() - text.len() / 3;
    if !large_cut && (replaced > previous.len() / 3 || !keep_spans()) {
        *source = Source::detached(text);
        *original_children = source.root().children().len();
        return;
    }
    // Work from the end so all ranges use the original offsets.
    source.edit(last.0, last.1);
    for (range, replacement) in changes.into_iter().rev() {
        source.edit(range, replacement);
    }
    if large_cut {
        // Source::edit retains the old string and line index capacities.
        // Keep the updated tree and give it the smaller buffer instead.
        debug_assert_eq!(source.text(), text);
        *source = Source::with_root(source.id(), text, source.root().clone());
    }
}

// A short line can be all that remains between two deleted style rules.
// Stop at its newline so the next deletion can match independently.
fn deletion_anchor(text: &str) -> &str {
    let prefix = &text[..text.floor_char_boundary(MIN_SHARED_BYTES)];
    prefix
        .split_inclusive('\n')
        .next()
        .filter(|line| line.len() >= MIN_ANCHOR_BYTES)
        .unwrap_or(prefix)
}

// Ignore unchanged delimiters around several replacements grouped into one edit.
fn changes_markup(before: &str, after: &str) -> bool {
    let marker = |&b: &u8| {
        matches!(
            b,
            b'#' | b'[' | b']' | b'{' | b'}' | b'\n' | b'`' | b'*' | b'_'
        )
    };
    !before
        .bytes()
        .filter(marker)
        .eq(after.bytes().filter(marker))
}

fn page_boundary(old: &str, new: &str) -> Option<(usize, usize)> {
    const BREAK: &str = "\n#pagebreak()\n";
    Some((old.find(BREAK)?, new.find(BREAK)?))
}

fn edit_boundary(old: &str, new: &str) -> Option<(usize, usize)> {
    // Skip adjacent changes until the two versions share enough complete
    // lines to make another incremental reparse worthwhile.
    let minimum = (old.len().min(new.len()) / MAX_SOURCE_EDITS).max(MIN_SHARED_BYTES);
    let (mut before, mut after, mut same) = (0, 0, 0);
    let mut left = old.split_inclusive('\n');
    let mut right = new.split_inclusive('\n');
    while let (Some(a), Some(b)) = (left.next(), right.next()) {
        if a == b {
            same += a.len();
        } else {
            before += same;
            after += same;
            same = 0;
            if a.len() != b.len()
                && let Some(skipped) = skip_to(a, &mut right)
            {
                after += b.len() + skipped;
                same = a.len();
            } else if a.len() != b.len()
                && let Some(skipped) = skip_to(b, &mut left)
            {
                before += a.len() + skipped;
                same = b.len();
            } else {
                before += a.len();
                after += b.len();
            }
        }
        if same >= minimum {
            return Some((before, after));
        }
    }
    None
}

// Look past a short insertion or deletion. Anchor on a substantial line
// so blank lines and short snippets of markup don't throw off the scan.
fn skip_to(anchor: &str, lines: &mut std::str::SplitInclusive<'_, char>) -> Option<usize> {
    if anchor.len() < MIN_ANCHOR_BYTES {
        return None;
    }
    let mut scan = lines.clone();
    let mut skipped = 0;
    for _ in 0..8 {
        let line = scan.next()?;
        if line == anchor {
            *lines = scan;
            return Some(skipped);
        }
        skipped += line.len();
    }
    None
}

// Typst 0.15.1's Source::replace can extend a common suffix into a changed
// character. For example, é and Ω share their last byte. Keep only complete
// characters at both ends so the whole changed character gets reparsed.
fn changed_text<'a>(old: &str, new: &'a str, offset: usize) -> (Range<usize>, &'a str) {
    let shared = old
        .bytes()
        .zip(new.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    let start = old.floor_char_boundary(shared);
    let (_, old_tail) = old.split_at(start);
    let (_, new_tail) = new.split_at(start);
    let suffix = old_tail
        .bytes()
        .rev()
        .zip(new_tail.bytes().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let end = old.ceil_char_boundary(old.len() - suffix);
    let (replacement, _) = new_tail.split_at(new_tail.ceil_char_boundary(new_tail.len() - suffix));
    (offset + start..offset + end, replacement)
}

#[cfg(test)]
mod tests {
    use acdc_pdf_images::{ResolveConfig, resolve};

    use super::*;

    const PNG_1X1_DATA_URI: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABAQMAAAAl21bKAAAAA1BMVEXyVTNpJlJjAAAACklEQVQI12NgAAAAAgAB4iG8MwAAAABJRU5ErkJggg==";

    #[test]
    fn compiles_minimal_document_to_valid_pdf() -> Result<(), Box<dyn std::error::Error>> {
        let markup = "#set text(font: \"IBM Plex Sans\")\n= Hello\n\nThe quick brown fox.";
        let rendered = render_pdf(markup, &ImageMap::new(), &RenderConfig::default())?;

        assert!(
            rendered.pdf.starts_with(b"%PDF-"),
            "output is not a PDF (starts with {:?})",
            rendered
                .pdf
                .get(..rendered.pdf.len().min(8))
                .unwrap_or_default()
        );
        assert!(rendered.pdf.len() > 1000, "PDF suspiciously small");

        let doc = lopdf::Document::load_mem(&rendered.pdf)?;
        assert!(!doc.get_pages().is_empty(), "expected at least one page");
        Ok(())
    }

    #[test]
    fn emits_tagged_pdf_with_document_language_and_semantic_structure()
    -> Result<(), Box<dyn std::error::Error>> {
        let markup = concat!(
            "#set text(font: \"IBM Plex Sans\", lang: \"pt\", region: \"BR\")\n",
            "= Título\n\nTexto.\n",
        );
        let rendered = render_pdf(markup, &ImageMap::new(), &RenderConfig::default())?;
        let document = lopdf::Document::load_mem(&rendered.pdf)?;
        let catalog = document.catalog()?;
        let (_, mark_info) = document.dereference(catalog.get(b"MarkInfo")?)?;

        assert!(mark_info.as_dict()?.get(b"Marked")?.as_bool()?);
        assert!(catalog.get(b"StructTreeRoot").is_ok());
        assert_eq!(lopdf::decode_text_string(catalog.get(b"Lang")?)?, "pt-BR");

        let roles = document
            .objects
            .values()
            .filter_map(|object| object.as_dict().ok())
            .filter(|dictionary| {
                dictionary
                    .get(b"Type")
                    .and_then(lopdf::Object::as_name)
                    .ok()
                    == Some(b"StructElem")
            })
            .filter_map(|dictionary| dictionary.get(b"S").and_then(lopdf::Object::as_name).ok())
            .collect::<Vec<_>>();

        for expected in [b"Document".as_slice(), b"H1", b"P"] {
            assert!(
                roles.contains(&expected),
                "missing structure role {expected:?}"
            );
        }
        Ok(())
    }

    #[test]
    fn individual_column_headers_keep_their_pdf_tags() -> Result<(), Box<dyn std::error::Error>> {
        let markup =
            "#table(columns: 2, pdf.header-cell[Item], pdf.header-cell[Count], [Pens], [4])";
        let rendered = render_pdf(markup, &ImageMap::new(), &RenderConfig::default())?;
        let document = lopdf::Document::load_mem(&rendered.pdf)?;
        let headers = document
            .objects
            .values()
            .filter_map(|object| object.as_dict().ok())
            .filter_map(|dict| dict.get(b"S").and_then(lopdf::Object::as_name).ok())
            .filter(|&role| role == b"TH")
            .count();
        assert_eq!(headers, 2);
        assert!(rendered.warnings.is_empty(), "{:?}", rendered.warnings);
        Ok(())
    }

    #[test]
    fn named_destinations_use_the_first_match_and_skip_missing_labels()
    -> Result<(), Box<dyn std::error::Error>> {
        let config = RenderConfig {
            named_destinations: vec![
                NamedDestination::new("absent", "missing"),
                NamedDestination::new("repeated-label", "first"),
                NamedDestination::new("end", "second"),
            ],
            ..RenderConfig::default()
        };
        let markup = "First <repeated-label>\n#pagebreak()\nSecond <repeated-label>\n\nEnd <end>";
        let rendered = render_pdf(markup, &ImageMap::new(), &config)?;
        let pdf = lopdf::Document::load_mem(&rendered.pdf)?;
        let (_, names) = pdf.dereference(pdf.catalog()?.get(b"Names")?)?;
        let (_, destinations) = pdf.dereference(names.as_dict()?.get(b"Dests")?)?;
        let (_, entries) = pdf.dereference(destinations.as_dict()?.get(b"Names")?)?;
        let pages = pdf.get_pages();
        let entries = entries.as_array()?;
        assert_eq!(entries.len(), 4);
        for ([name, target], (expected_name, page)) in entries
            .as_chunks::<2>()
            .0
            .iter()
            .zip([("first", 1), ("second", 2)])
        {
            assert_eq!(lopdf::decode_text_string(name)?, expected_name);
            let (_, target) = pdf.dereference(target)?;
            let first = target.as_array()?.first().ok_or("missing page reference")?;
            assert_eq!(
                first.as_reference()?,
                *pages.get(&page).ok_or("missing page")?
            );
        }
        Ok(())
    }

    #[test]
    fn generated_preview_keeps_warnings_and_tracks_exported_names()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut session = PreviewSession::default();
        let assets = ImageMap::new();
        let mut config = RenderConfig::default();
        let markup = "Heading <anchor>\n\n中";
        let first = session.render_generated(markup.into(), &assets, &config)?;
        assert!(session.output.is_some());
        assert_eq!(first.warnings.len(), 1);
        let again = session.render_generated(markup.into(), &assets, &config)?;
        assert_eq!(again.warnings, first.warnings);
        assert_eq!(again.pdf, first.pdf);

        config
            .named_destinations
            .push(NamedDestination::new("anchor", "new"));
        let renamed = session.render_generated(markup.into(), &assets, &config)?;
        assert_ne!(renamed.pdf, first.pdf);
        assert_eq!(renamed.pdf, render_pdf(markup, &assets, &config)?.pdf);
        let edited = session.render_generated("Changed".into(), &assets, &config)?;
        assert!(edited.warnings.is_empty(), "{:?}", edited.warnings);
        assert!(
            lopdf::Document::load_mem(&edited.pdf)?
                .extract_text(&[1])?
                .contains("Changed")
        );
        session.render("Changed".into(), &assets, &config)?;
        assert!(session.output.is_none());
        Ok(())
    }

    #[test]
    fn repeating_a_preview_without_regenerating_markup_requires_no_image_requests()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut session = PreviewSession::default();
        let config = RenderConfig::default();
        let dir = tempfile::tempdir()?;
        let lookup = ResolveConfig::new(dir.path(), dir.path());
        let markup = String::from("Title");
        assert!(session.repeat_without_images().is_none());
        let pdf = session.render_generated(markup.clone(), &ImageMap::new(), &config)?;
        assert!(
            matches!(session.repeat_without_images(), Some(Cow::Borrowed(bytes)) if bytes == pdf.pdf)
        );

        // Use identical markup throughout. A failed image request leaves
        // no digest but still needs to be retried on the next preview.
        for url in ["missing.png", PNG_1X1_DATA_URI] {
            let assets = resolve(&[url], &lookup).assets;
            session.render_generated(markup.clone(), &assets, &config)?;
            assert!(session.repeat_without_images().is_none());
        }
        session.render_generated(markup, &ImageMap::new(), &config)?;
        assert!(session.repeat_without_images().is_some());
        Ok(())
    }

    #[test]
    fn a_repeated_image_preview_requires_fresh_successes_and_no_warnings()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let config = ResolveConfig::new(".", dir.path());
        let images = resolve(&[PNG_1X1_DATA_URI], &config).assets;
        let image = images.get(PNG_1X1_DATA_URI).ok_or("missing snapshot")?;
        let markup = format!("#image(\"{}\")", image.virtual_path);
        let options = RenderConfig::default();
        let mut session = PreviewSession::default();
        let pdf = session.render_generated(markup.clone(), &images, &options)?;

        let spool = tempfile::tempdir()?;
        let fresh =
            ResolveConfig::new(".", spool.path()).with_validated_images(&images.validated_images());
        let current = resolve(&[PNG_1X1_DATA_URI], &fresh).assets;
        assert!(
            matches!(session.repeat_with_images(&current), Some(Cow::Borrowed(bytes)) if bytes == pdf.pdf)
        );
        let denied = fresh.with_source_policy(acdc_pdf_images::SourcePolicy::DenyAll);
        let blocked = resolve(&[PNG_1X1_DATA_URI], &denied);
        assert_eq!(blocked.failures.len(), 1);
        assert!(session.repeat_with_images(&blocked.assets).is_none());
        assert!(session.repeat_with_images(&ImageMap::new()).is_none());

        let warned = format!("#set text(font: \"Unknown preview font\")\n{markup}");
        let result = session.render_generated(warned, &current, &options)?;
        assert!(
            result
                .warnings
                .iter()
                .any(|warning| warning.contains("font"))
        );
        assert!(session.repeat_with_images(&current).is_none());
        Ok(())
    }

    #[test]
    fn preview_rechecks_resolved_images_and_discards_failed_renders()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut session = PreviewSession::default();
        let config = RenderConfig::default();
        let assets = ImageMap::new();
        let dir = tempfile::tempdir()?;
        let images = resolve(&[PNG_1X1_DATA_URI], &ResolveConfig::new(".", dir.path())).assets;
        let image = images.get(PNG_1X1_DATA_URI).ok_or("missing snapshot")?;
        let markup = format!("#image(\"{}\")", image.virtual_path);
        let first = session.render_generated(markup.clone(), &images, &config)?;
        assert!(session.output.is_some());

        let next = tempfile::tempdir()?;
        let fresh = resolve(&[PNG_1X1_DATA_URI], &ResolveConfig::new(".", next.path())).assets;
        assert_ne!(
            image.path,
            fresh
                .get(PNG_1X1_DATA_URI)
                .ok_or("missing new snapshot")?
                .path
        );
        let repeat = session.render_generated(markup.clone(), &fresh, &config)?;
        assert_eq!(repeat.pdf, first.pdf);

        // Even if a caller still passes the previous markup, its image
        // must be present in the newly resolved inputs.
        assert!(session.render_generated(markup, &assets, &config).is_err());
        assert!(session.output.is_none());

        session.render_generated("Preview".into(), &assets, &config)?;
        let fonts = RenderConfig {
            font_dirs: vec![dir.path().join("missing-font-directory")],
            ..RenderConfig::default()
        };
        assert!(
            session
                .render_generated("Preview".into(), &assets, &fonts)
                .is_err()
        );
        assert!(session.output.is_none());
        assert!(session.source.is_none());
        Ok(())
    }

    #[test]
    fn publishing_a_large_preview_checks_every_chunk_before_returning_a_file()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let mut session = PreviewSession::default();
        let settings = RenderConfig::default();
        session.render_generated("Publication".into(), &ImageMap::new(), &settings)?;
        // An in-memory preview needs no extra file.
        assert!(session.copy_published_without_images(dir.path())?.is_none());
        let original = vec![0x47; 1_048_617];
        for change in [None, Some(0), Some(262_144), Some(1_048_616)] {
            let output = session.output.as_mut().ok_or("no saved preview")?;
            output.pdf = SavedPdf::published(&original);
            let mut input = tempfile::tempfile()?;
            let mut bytes = original.clone();
            if let Some(position) = change {
                *bytes.get_mut(position).ok_or("offset outside test PDF")? = 0x48;
            }
            input.write_all(&bytes)?;
            session.record_published_pdf(input);
            let copy = session.copy_published_without_images(dir.path())?;
            if change.is_some() {
                assert!(copy.is_none());
            } else {
                let file = copy.ok_or("matching file discarded")?;
                assert!(std::fs::read(file.path())? == original);
            }
            assert!(session.copy_published_without_images(dir.path())?.is_none());
            assert!(std::fs::read_dir(dir.path())?.next().is_none());
        }
        Ok(())
    }

    #[test]
    fn published_previews_consume_the_handle_and_check_the_actual_bytes()
    -> Result<(), Box<dyn std::error::Error>> {
        let assets = ImageMap::new();
        let config = RenderConfig::default();
        let mut session = PreviewSession::default();
        let first = session.render_generated("Photo 中".into(), &assets, &config)?;
        assert_eq!(first.warnings.len(), 1);
        // Exercise the file path without having to render an 8 MiB test PDF.
        for kind in ["matching", "shorter", "longer", "modified", "absent"] {
            let saved = session.output.as_mut().ok_or("missing saved preview")?;
            saved.pdf = SavedPdf::published(&first.pdf);
            if kind != "absent" {
                let mut file = tempfile::tempfile()?;
                file.write_all(&first.pdf)?;
                match kind {
                    "shorter" => file.set_len(3)?,
                    "longer" => file.write_all(b"extra")?,
                    "modified" => {
                        file.rewind()?;
                        file.write_all(b"fake")?;
                    }
                    _ => {}
                }
                session.record_published_pdf(file);
            }
            let current = session.render_generated("Photo 中".into(), &assets, &config)?;
            assert_eq!(current.pdf, first.pdf);
            assert_eq!(current.warnings, first.warnings);
            let saved = session.output.as_ref().ok_or("missing saved preview")?;
            // A mismatch rendered the small example again, so its replacement
            // fits in memory. A hit only consumed the published handle.
            assert_eq!(
                matches!(saved.pdf, SavedPdf::Published { file: None, .. }),
                kind == "matching"
            );
        }
        Ok(())
    }

    #[test]
    fn preview_output_limit_includes_warnings_and_destinations() {
        let mut rendered = RenderedPdf {
            pdf: vec![0; PreviewOutput::MAX_BYTES],
            warnings: Vec::new(),
        };
        let images = ValidatedImages::default();
        assert!(PreviewOutput::fits(&rendered, &[], &images));
        assert!(!PreviewOutput::fits(
            &rendered,
            &[NamedDestination::new("a", "b")],
            &images
        ));
        rendered.warnings.push("Missing glyph".into());
        assert!(!PreviewOutput::fits(&rendered, &[], &images));
    }

    #[test]
    fn concurrent_renders_keep_outputs_separate_after_a_compile_error()
    -> Result<(), Box<dyn std::error::Error>> {
        let assets = ImageMap::new();
        let config = RenderConfig::default();
        let sources = ["= First\n\nAlpha", "= Second\n\nBeta", "= Third\n\nGamma"];
        let expected = sources
            .iter()
            .map(|s| render_pdf(s, &assets, &config))
            .collect::<Result<Vec<_>, _>>()?;
        std::thread::scope(|scope| {
            let workers = sources
                .iter()
                .zip(&expected)
                .map(|(source, expected)| {
                    let assets = &assets;
                    let config = &config;
                    scope.spawn(move || {
                        assert!(render_pdf("#undefined_function()", assets, config).is_err());
                        let rendered = render_pdf(source, assets, config)?;
                        assert_eq!(rendered.pdf, expected.pdf);
                        assert_eq!(rendered.warnings, expected.warnings);
                        Ok::<_, Error>(())
                    })
                })
                .collect::<Vec<_>>();
            for worker in workers {
                worker.join().map_err(|_| "PDF worker panicked")??;
            }
            Ok(())
        })
    }

    #[test]
    fn preview_replaces_text_and_warnings_and_recovers_after_a_failed_edit()
    -> Result<(), Box<dyn std::error::Error>> {
        let assets = ImageMap::new();
        let config = RenderConfig::default();
        let mut session = PreviewSession::default();
        let first = session.render("= Before\n\n中".into(), &assets, &config)?;
        assert_eq!(first.warnings.len(), 1);
        for text in ["= After\n\nCafé", "= After\n\nCafés", "= After\n\nCafés"] {
            let revised = session.render(text.to_owned(), &assets, &config)?;
            assert!(revised.warnings.is_empty(), "{:?}", revised.warnings);
            assert_eq!(session.source.as_ref().map(Source::text), Some(text));
            let pdf = lopdf::Document::load_mem(&revised.pdf)?;
            let page = pdf.extract_text(&[1])?;
            assert!(page.contains("After") && !page.contains("Before"), "{page}");
        }
        assert!(
            session
                .render("#undefined_function()".into(), &assets, &config)
                .is_err()
        );
        assert!(session.source.is_none());
        let fixed = session.render("Fixed".into(), &assets, &config)?;
        assert!(
            lopdf::Document::load_mem(&fixed.pdf)?
                .extract_text(&[1])?
                .contains("Fixed")
        );
        Ok(())
    }

    #[test]
    fn preview_replaces_whole_characters_when_utf8_bytes_match()
    -> Result<(), Box<dyn std::error::Error>> {
        let assets = ImageMap::new();
        let config = RenderConfig::default();
        let mut session = PreviewSession::default();
        for word in [
            "é", "Ω", "ĩ", "å", "à", "€", "\u{800}", "Ā", "😀", "", "é", "é",
        ] {
            let text = format!("= Test\n\nFirst {word} last.");
            let preview = session.render_generated(text.clone(), &assets, &config)?;
            assert_eq!(
                session.source.as_ref().map(Source::text),
                Some(text.as_str())
            );
            let fresh = render_pdf(&text, &assets, &config)?;
            assert_eq!(preview.warnings, fresh.warnings);
            assert!(preview.pdf == fresh.pdf, "{word:?}");
        }
        Ok(())
    }

    #[test]
    fn separated_edits_match_a_fresh_syntax_tree() {
        let middle = "A paragraph that stays between two unrelated changes.\n\n".repeat(4);
        let mut source = Source::detached(format!("Before\n{middle}One."));
        let mut original_children = source.root().children().len();
        for (start, end) in [("Ω", "Second"), ("é", "Third"), ("", "Fourth"), ("é", "Ω")] {
            let text = format!("{start}\n{middle}{end}.");
            assert!(edit_boundary(source.text(), &text).is_some());
            update_source(&mut source, &text, &mut original_children);
            assert_eq!(source.text(), text);
            assert!(source.root().spanless_eq(Source::detached(text).root()));
        }
    }

    #[test]
    fn replacing_several_words_preserves_each_intervening_layout_rule() {
        use typst::syntax::SyntaxKind;

        let padding = "A paragraph that stays the same.\n\n".repeat(8);
        let gap = format!("\n\n{padding}#show strong: set text(fill: red)\n\n{padding}");
        let mut source = Source::detached(["Before"; 6].join(&gap));
        let mut original_children = source.root().children().len();
        let rules = |source: &Source| {
            source
                .root()
                .children()
                .filter(|node| node.kind() == SyntaxKind::ShowRule)
                .map(typst::syntax::SyntaxNode::span)
                .collect::<Vec<_>>()
        };
        let original = rules(&source);
        assert_eq!(original.len(), 5);
        for word in ["é", "Ω", "A longer word"] {
            let text = [word; 6].join(&gap);
            update_source(&mut source, &text, &mut original_children);
            assert_eq!(source.text(), text);
            assert_eq!(rules(&source), original);
        }
    }

    fn show_rule(source: &Source) -> Option<typst::syntax::Span> {
        use typst::syntax::SyntaxKind;

        source
            .root()
            .children()
            .find(|node| node.kind() == SyntaxKind::ShowRule)
            .map(typst::syntax::SyntaxNode::span)
    }

    #[test]
    fn clustered_edits_keep_the_layout_rule_between_them() {
        let padding = "\n\nA paragraph that stays the same.\n\n".repeat(12);
        let document = |words: &str| {
            let group = [words; 4].join("\n\n");
            format!("{group}{padding}#show strong: set text(fill: red){padding}{group}")
        };
        let mut source = Source::detached(document("Before"));
        let mut original_children = source.root().children().len();
        let original = show_rule(&source);
        assert!(original.is_some());
        for word in ["é", "Ω", "*Several words*"] {
            let text = document(word);
            update_source(&mut source, &text, &mut original_children);
            assert_eq!(source.text(), text);
            assert_eq!(show_rule(&source), original);
            assert!(source.root().spanless_eq(Source::detached(text).root()));
        }
    }

    #[test]
    fn inserted_and_removed_lines_keep_the_middle_rule() {
        let padding = "This paragraph stays between two edits.\n\n".repeat(12);
        let document = |first: &str, inserted: &str, last: &str| {
            format!(
                "{first}\n\n{inserted}{padding}#show emph: set text(fill: red)\n\n{padding}{last}"
            )
        };
        let mut source = Source::detached(document("First", "", "Last"));
        let mut original_children = source.root().children().len();
        let original = show_rule(&source);
        assert!(original.is_some());
        for text in [
            document("é", "An extra paragraph.\n\n", "One"),
            document("Ω", "", "Two"),
            document("First", "- One\n- Two\n\n", "Last"),
            document("é", "New\n\n", "Ω"),
        ] {
            update_source(&mut source, &text, &mut original_children);
            assert_eq!(source.text(), text);
            assert_eq!(show_rule(&source), original);
            assert!(source.root().spanless_eq(Source::detached(text).root()));
        }
    }

    #[test]
    fn formatting_edits_preserve_a_rule_between_many_paragraphs() {
        let gap = "\n\nA paragraph that stays between two unrelated changes.\n\n".repeat(4);
        let document = |words: &str| {
            let group = [words; 48].join(&gap);
            format!("{group}{gap}#show strong: set text(fill: red){gap}{group}")
        };
        let mut source = Source::detached(document("plain"));
        let mut original_children = source.root().children().len();
        let original = show_rule(&source);
        assert!(original.is_some());
        for words in [
            r#"#strong[#"one"]"#,
            r#"#strong[#"two"]"#,
            "é",
            "a\n\nnew paragraph",
            "Ω",
        ] {
            let text = document(words);
            update_source(&mut source, &text, &mut original_children);
            assert_eq!(source.text(), text);
            assert_eq!(show_rule(&source), original);
            assert!(source.root().spanless_eq(Source::detached(text).root()));
        }
    }

    #[test]
    fn removing_setup_before_a_shorter_contents_page_keeps_the_surviving_rule() {
        // The last table and listing disappear along with most of the chapters.
        // A 64-byte prefix of the remaining title ends inside a character.
        check_removed_styles(&"文".repeat(26));
    }

    #[test]
    fn a_short_line_between_removed_styles_keeps_the_contents_layout() {
        check_removed_styles("#set text(size: 12pt, lang: \"en\")");
    }

    fn check_removed_styles(kept_line: &str) {
        let table = "#set table(inset: 6pt)\n";
        let listing = "#set raw(lang: \"rust\")\n";
        let padding = "A paragraph on the contents page.\n\n".repeat(6);
        let chapter = "Another chapter.\n\n";
        let document = |tables: &str, listings: &str, count: usize, last: &str| {
            format!(
                "= Guide\n\n{tables}{kept_line}\n\n{listings}{padding}#show strong: set text(fill: red)\n\n\
                 {padding}*First chapter*\n\n{}#pagebreak()\n\nFirst page.\n\n{}{last}",
                chapter.repeat(count),
                chapter.repeat(count)
            )
        };
        let mut source = Source::detached(document(table, listing, 400, "Before"));
        let mut original_children = source.root().children().len();
        let rule = show_rule(&source);
        assert!(rule.is_some());
        let text = document("", "", 0, "After");
        update_source(&mut source, &text, &mut original_children);
        assert_eq!(source.text(), text);
        assert_eq!(show_rule(&source), rule);
        assert!(source.root().spanless_eq(Source::detached(text).root()));
    }

    #[test]
    fn deleting_most_of_a_preview_keeps_the_surviving_show_rule() {
        let paragraph = "An unchanged paragraph for this preview.\n\n";
        let document = |count, word| {
            format!(
                "{word}\n\n{}#show strong: set text(fill: red)\n\n{}*Last*",
                paragraph.repeat(6),
                paragraph.repeat(count)
            )
        };
        let mut source = Source::detached(document(220, "First"));
        let mut original_children = source.root().children().len();
        let rule = show_rule(&source);
        assert!(rule.is_some());
        for text in [document(8, "é"), document(9, "Ω"), document(230, "Again")] {
            update_source(&mut source, &text, &mut original_children);
            assert_eq!(source.text(), text);
            assert_eq!(show_rule(&source), rule);
            let fresh = Source::detached(text);
            assert!(source.root().spanless_eq(fresh.root()));
            assert_eq!(source.lines().len_lines(), fresh.lines().len_lines());
        }
    }

    #[test]
    fn a_large_rewrite_still_resets_the_layout() {
        let original = "A paragraph to remove.\n\n".repeat(160);
        for text in [
            "A paragraph to remove.\n\n".repeat(80),
            "#strong[Unrelated content]\n\n".repeat(8),
        ] {
            let mut source = Source::detached(original.clone());
            let mut original_children = source.root().children().len();
            update_source(&mut source, &text, &mut original_children);
            assert_eq!(source.text(), text);
            assert_eq!(original_children, source.root().children().len());
            assert!(source.root().spanless_eq(Source::detached(text).root()));
        }
    }

    #[test]
    fn previews_after_large_deletions_match_fresh_pdfs() -> Result<(), Box<dyn std::error::Error>> {
        let assets = ImageMap::new();
        let config = RenderConfig::default();
        let mut session = PreviewSession::default();
        let paragraph = "A paragraph that can span several lines of a page.\n\n";
        for (count, heading) in [
            (240, "Original"),
            (8, "é"),
            (8, "Ω"),
            (245, "New"),
            (7, "End"),
        ] {
            let text = format!(
                "= {heading}\n\n{}= After\n\n*Last paragraph.*",
                paragraph.repeat(count)
            );
            let fresh = render_pdf(&text, &assets, &config)?;
            let refreshed = session.render_generated(text, &assets, &config)?;
            assert_eq!(refreshed.warnings, fresh.warnings);
            assert!(refreshed.pdf == fresh.pdf);
        }
        Ok(())
    }

    #[test]
    fn only_a_preview_worker_can_defer_cleanup_after_a_large_cut()
    -> Result<(), Box<dyn std::error::Error>> {
        let config = RenderConfig::default();
        let assets = ImageMap::new();
        let text = "= Preview\n\nA small document.";
        let full = format!("{text}\n//{}", "x".repeat(256 * 1024));
        let fresh = render_pdf(text, &assets, &config)?;
        for (mut session, expected) in [
            (PreviewSession::default(), Cleanup::Immediate),
            (PreviewSession::with_deferred_cleanup(), Cleanup::Pending),
        ] {
            session.render_generated(full.clone(), &assets, &config)?;
            let small = session.render_generated(text.into(), &assets, &config)?;
            assert_eq!(session.cleanup, expected);
            assert!(small.pdf == fresh.pdf);
            assert_eq!(small.warnings, fresh.warnings);
            session.finish_preview();
            session.finish_preview();
            assert_ne!(session.cleanup, Cleanup::Pending);
            assert!(
                session
                    .repeat_without_images()
                    .is_some_and(|bytes| bytes.as_ref() == fresh.pdf)
            );
        }
        Ok(())
    }

    #[test]
    fn a_preview_worker_releases_unused_layout_on_the_next_render_or_error()
    -> Result<(), Box<dyn std::error::Error>> {
        let assets = ImageMap::new();
        let config = RenderConfig::default();
        let mut session = PreviewSession::with_deferred_cleanup();
        let text = "A paragraph to keep after the edit.";
        let full = format!("{text}\n//{}", "x".repeat(512 * 1024));
        session.render(full.clone(), &assets, &config)?;
        let replacement = format!("{text}\n//{}", "x".repeat(192 * 1024));
        session.render(replacement, &assets, &config)?;
        assert_eq!(session.cleanup, Cleanup::AfterPublication);
        session.render(full.clone(), &assets, &config)?;
        session.render(text.into(), &assets, &config)?;
        assert_eq!(session.cleanup, Cleanup::Pending);
        session.render("Edited".into(), &assets, &config)?;
        assert_eq!(session.cleanup, Cleanup::AfterPublication);
        session.render(full, &assets, &config)?;
        let broken = format!("{text}\n#let");
        assert!(session.render(broken, &assets, &config).is_err());
        assert_eq!(session.cleanup, Cleanup::AfterPublication);
        assert!(session.source.is_none());
        Ok(())
    }

    #[test]
    fn a_short_rewrite_releases_the_old_layout_before_export()
    -> Result<(), Box<dyn std::error::Error>> {
        let config = RenderConfig::default();
        let assets = ImageMap::new();
        let mut session = PreviewSession::with_deferred_cleanup();
        let full = format!("= Article\n\n//{}", "x".repeat(256 * 1024));
        session.render(full, &assets, &config)?;
        session.render(
            "#table(columns: 2, [First], [Second])".into(),
            &assets,
            &config,
        )?;
        assert_eq!(session.cleanup, Cleanup::AfterPublication);
        Ok(())
    }

    #[test]
    fn rewritten_previews_match_fresh_pdfs_and_warnings() -> Result<(), Box<dyn std::error::Error>>
    {
        let config = RenderConfig::default();
        let assets = ImageMap::new();
        let mut session = PreviewSession::default();
        let original = "A short paragraph with plain text.\n\n".repeat(24);
        let replacement = "#strong[Different] 中.\n\n".repeat(32);
        let fresh_original = render_pdf(&original, &assets, &config)?;
        let fresh_replacement = render_pdf(&replacement, &assets, &config)?;
        assert_eq!(fresh_original.warnings, Vec::<String>::new());
        assert!(
            fresh_replacement
                .warnings
                .iter()
                .any(|warning| warning.contains("U+4E2D"))
        );
        let mut previous_root = None;
        for (text, fresh) in [
            (&original, &fresh_original),
            (&replacement, &fresh_replacement),
            (&original, &fresh_original),
        ] {
            let preview = session.render_generated(text.clone(), &assets, &config)?;
            let root = session
                .source
                .as_ref()
                .ok_or("missing source")?
                .root()
                .span();
            assert_ne!(previous_root, Some(root));
            previous_root = Some(root);
            assert_eq!(preview.warnings, fresh.warnings);
            assert!(preview.pdf == fresh.pdf);
        }
        Ok(())
    }

    #[test]
    fn scattered_formatting_edits_match_a_fresh_render() -> Result<(), Box<dyn std::error::Error>> {
        let assets = ImageMap::new();
        let config = RenderConfig::default();
        let mut session = PreviewSession::default();
        let gap =
            "\n\nAn unchanged paragraph of text between the edited words in this document.\n\n";
        for word in ["a", "#strong[é]", "#emph[é]", "the", "Ω"] {
            let text = [word; 97].join(gap);
            let preview = session.render_generated(text.clone(), &assets, &config)?;
            let fresh = render_pdf(&text, &assets, &config)?;
            assert_eq!(preview.warnings, fresh.warnings);
            assert!(preview.pdf == fresh.pdf, "{word:?}");
        }
        Ok(())
    }

    #[test]
    fn repeated_replacements_reset_the_baseline_after_a_full_parse() {
        let gap = "\n\nA paragraph between edits that should be left intact.\n\n".repeat(4);
        let document = |word: &str| [word; MAX_FOLLOW_UP_EDITS + 10].join(&gap);
        let mut source = Source::detached(document("plain"));
        let start = source.root().children().len();
        let mut original_children = start;
        let formatted = document("#strong[one]");
        update_source(&mut source, &formatted, &mut original_children);
        assert_eq!(source.text(), formatted);
        assert_eq!(original_children, start);
        assert_ne!(source.root().children().len(), start);

        let replacement = document("#strong[two]");
        update_source(&mut source, &replacement, &mut original_children);
        assert_eq!(source.text(), replacement);
        assert_eq!(original_children, source.root().children().len());
        assert_ne!(original_children, start);
        assert!(
            source
                .root()
                .spanless_eq(Source::detached(replacement).root())
        );
    }

    #[test]
    fn dispersed_edits_past_the_markup_limit_match_a_fresh_source() {
        let gap = "\n\nAnother paragraph keeps unrelated changes apart.\n\n".repeat(3);
        let document = |word: &str| vec![word; MAX_SOURCE_EDITS * 2].join(&gap);
        let mut source = Source::detached(document("one"));
        let mut original_children = source.root().children().len();
        for word in ["two", "#link(\"https://example.org\")[é]", "three"] {
            let text = document(word);
            update_source(&mut source, &text, &mut original_children);
            assert_eq!(source.text(), text);
            assert!(source.root().spanless_eq(Source::detached(text).root()));
        }
    }

    #[test]
    fn edits_past_the_limit_match_a_fresh_source() {
        let gap = "\n#pagebreak()\nA paragraph that stays between two unrelated changes.\n\n";
        let mut source = Source::detached(["Before"; 81].join(gap));
        let mut original_children = source.root().children().len();
        for word in ["é", "Ω", "", "More\n\ntext.", "短い", ""] {
            let text = [word; 81].join(gap);
            update_source(&mut source, &text, &mut original_children);
            assert_eq!(source.text(), text);
            assert!(source.root().spanless_eq(Source::detached(text).root()));
        }
    }

    #[test]
    fn dense_revisions_match_a_fresh_render() -> Result<(), Box<dyn std::error::Error>> {
        let assets = ImageMap::new();
        let config = RenderConfig::default();
        let mut session = PreviewSession::default();
        for word in ["A word", "*Bold*", "Ω", "é", "A word"] {
            let text = format!(
                "= Heading\n\n{}\n\nLast paragraph.",
                [word; 90].join("\n\n")
            );
            let preview = session.render_generated(text.clone(), &assets, &config)?;
            let fresh = render_pdf(&text, &assets, &config)?;
            assert_eq!(preview.warnings, fresh.warnings);
            assert!(preview.pdf == fresh.pdf, "{word:?}");
        }
        Ok(())
    }

    #[test]
    fn many_separated_changes_match_a_fresh_render() -> Result<(), Box<dyn std::error::Error>> {
        let assets = ImageMap::new();
        let config = RenderConfig::default();
        let mut session = PreviewSession::default();
        let gap = "\n\nA paragraph that stays between two unrelated changes.\n\n".repeat(2);
        // Edit the heading and several paragraphs, including insertions and deletions.
        for (front, body, end) in [
            ("é", "First", "Last"),
            ("Ω", "A longer word", ""),
            ("", "é", "Ω"),
            ("New", "", "Again"),
            ("é", "First", "Last"),
        ] {
            let paragraphs = [body; 9].join(&gap);
            let text = format!("{front}\n#pagebreak()\n{paragraphs}{gap}{end}");
            let preview = session.render_generated(text.clone(), &assets, &config)?;
            let source = session.source.as_ref().ok_or("missing source")?;
            assert_eq!(source.text(), text);
            assert!(source.root().spanless_eq(Source::detached(&text).root()));
            let fresh = render_pdf(&text, &assets, &config)?;
            assert_eq!(preview.warnings, fresh.warnings);
            assert!(preview.pdf == fresh.pdf, "{body:?}");
        }
        Ok(())
    }

    #[test]
    fn updating_contents_and_body_preserves_the_rule_between_them()
    -> Result<(), Box<dyn std::error::Error>> {
        use typst::syntax::SyntaxKind;
        let mut session = PreviewSession::default();
        let assets = ImageMap::new();
        let config = RenderConfig::default();
        let mut first_span = None;
        for title in ["é", "Ω", "A longer section", "α", "é"] {
            let text = format!(
                "#let row(title) = [#title]\n#row(\"{title}\")\n#row(\"Last\")\n\
                 #pagebreak()\n\n#show: body => block(width: 100%, body + parbreak())\n\
                 #heading(level: 1)[First]\n\nFirst paragraph.\n\n\
                 #heading(level: 2)[#\"{title}\"]\n\nSecond paragraph."
            );
            let preview = session.render_generated(text.clone(), &assets, &config)?;
            let source = session.source.as_ref().ok_or("missing source")?;
            assert_eq!(source.text(), text);
            let rule = source
                .root()
                .children()
                .find(|node| node.kind() == SyntaxKind::ShowRule)
                .ok_or("missing layout rule")?;
            assert_eq!(rule.span(), *first_span.get_or_insert(rule.span()));
            let fresh = render_pdf(&text, &assets, &config)?;
            assert_eq!(preview.warnings, fresh.warnings);
            assert!(preview.pdf == fresh.pdf, "{title:?}");
        }
        Ok(())
    }

    #[test]
    fn large_generated_previews_reuse_only_matching_outputs()
    -> Result<(), Box<dyn std::error::Error>> {
        let assets = ImageMap::new();
        let config = RenderConfig::default();
        let mut session = PreviewSession::default();
        let padding = "x".repeat(PreviewSession::MAX_SOURCE_BYTES);
        let original = format!("//{padding}\nFirst");
        let revised = format!("//{padding}\nOther");
        let first = session.render_generated(original.clone(), &assets, &config)?;
        assert!(session.source.is_none());
        let saved = session.output.as_ref().ok_or("missing saved preview")?;
        assert!(saved.large_source.is_some());
        let repeat = session.render_generated(original, &assets, &config)?;
        assert!(first.pdf == repeat.pdf);
        assert_eq!(first.warnings, repeat.warnings);
        let changed = session.render_generated(revised.clone(), &assets, &config)?;
        assert!(session.source.is_none());
        assert!(changed.pdf != first.pdf);
        assert!(changed.pdf == render_pdf(&revised, &assets, &config)?.pdf);
        let short = session.render_generated("Short".into(), &assets, &config)?;
        assert_eq!(session.source.as_ref().map(Source::text), Some("Short"));
        assert!(short.pdf == render_pdf("Short", &assets, &config)?.pdf);
        let dir = tempfile::tempdir()?;
        let images = resolve(&[PNG_1X1_DATA_URI], &ResolveConfig::new(".", dir.path())).assets;
        let image = images.get(PNG_1X1_DATA_URI).ok_or("missing snapshot")?;
        let picture = format!("//{padding}\n#image(\"{}\")", image.virtual_path);
        session.render_generated(picture.clone(), &images, &config)?;
        assert!(session.output.is_some());
        assert!(session.render_generated(picture, &assets, &config).is_err());
        assert!(session.output.is_none());
        session.render_generated(revised.clone(), &assets, &config)?;
        session.render(revised, &assets, &config)?;
        assert!(session.source.is_none() && session.output.is_none());
        Ok(())
    }

    #[test]
    fn oversized_previews_render_without_retaining_a_source()
    -> Result<(), Box<dyn std::error::Error>> {
        let assets = ImageMap::new();
        let config = RenderConfig::default();
        let mut session = PreviewSession::default();
        session.render("Small".into(), &assets, &config)?;
        let large = format!("//{}\nLarge", "x".repeat(PreviewSession::MAX_SOURCE_BYTES));
        let rendered = session.render(large, &assets, &config)?;
        assert!(session.source.is_none());
        assert!(
            lopdf::Document::load_mem(&rendered.pdf)?
                .extract_text(&[1])?
                .contains("Large")
        );
        Ok(())
    }

    #[test]
    fn reports_compile_errors() -> Result<(), Box<dyn std::error::Error>> {
        // `#foo` calls an undefined function.
        let Err(err) = render_pdf(
            "#undefined_function()",
            &ImageMap::new(),
            &RenderConfig::default(),
        ) else {
            return Err(std::io::Error::other("render unexpectedly succeeded").into());
        };
        assert!(matches!(err, Error::Compile(_)));
        Ok(())
    }

    #[test]
    fn missing_glyphs_warn_once_after_shaping_nested_content()
    -> Result<(), Box<dyn std::error::Error>> {
        let markup = concat!(
            "#set text(font: \"IBM Plex Serif\")\n",
            "中 #box[中] #strong[中] #pagebreak() #table([日], [中])",
        );
        let rendered = render_pdf(markup, &ImageMap::new(), &RenderConfig::default())?;
        assert_eq!(
            rendered.warnings,
            [
                "missing glyph for \"中\" (U+4E2D); add a font that supports this text",
                "missing glyph for \"日\" (U+65E5); add a font that supports this text",
            ]
        );
        assert!(rendered.pdf.starts_with(b"%PDF-"));
        Ok(())
    }

    #[test]
    fn supported_accents_and_emoji_do_not_warn() -> Result<(), Box<dyn std::error::Error>> {
        let markup = "#set text(font: \"IBM Plex Serif\")\né q̀ ⇒ ⇐ ⇔ → ← ↔ 😀";
        let rendered = render_pdf(markup, &ImageMap::new(), &RenderConfig::default())?;
        assert!(rendered.warnings.is_empty(), "{:?}", rendered.warnings);
        Ok(())
    }

    #[test]
    fn bundled_syntax_theme_loads_in_typst() -> Result<(), Box<dyn std::error::Error>> {
        let markup = format!(
            "#set raw(theme: \"{}\")\n```rust\nfn main() {{ println!(\"hello\"); }}\n```",
            acdc_pdf_theme::HIGHLIGHT_THEME_PATH
        );
        let rendered = render_pdf(&markup, &ImageMap::new(), &RenderConfig::default())?;

        assert!(rendered.pdf.starts_with(b"%PDF-"));
        assert!(rendered.warnings.is_empty(), "{:?}", rendered.warnings);
        Ok(())
    }

    #[test]
    fn identifies_typst_raw_languages_by_name_and_tag() {
        assert!(supports_raw_language("Rust"));
        assert!(supports_raw_language("rust"));
        assert!(supports_raw_language("rs"));
        assert!(!supports_raw_language("definitely-unknown"));
    }

    #[test]
    fn concurrent_documents_can_only_read_their_own_images()
    -> Result<(), Box<dyn std::error::Error>> {
        let spool = tempfile::tempdir()?;
        let images = resolve(&[PNG_1X1_DATA_URI], &ResolveConfig::new(".", spool.path())).assets;
        let image = images.get(PNG_1X1_DATA_URI).ok_or("missing snapshot")?;
        let markup = format!("#image(\"{}\")", image.virtual_path);
        let config = RenderConfig::default();
        let empty = ImageMap::new();
        let expected = render_pdf(&markup, &images, &config)?;
        std::thread::scope(|scope| {
            let other = scope.spawn(|| render_pdf(&markup, &empty, &config));
            let present = render_pdf(&markup, &images, &config)?;
            assert!(present.pdf == expected.pdf);
            assert!(matches!(other.join(), Ok(Err(Error::Compile(_)))));
            Ok(())
        })
    }

    #[test]
    fn custom_font_directories_are_reopened_for_each_document()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let config = RenderConfig {
            font_dirs: vec![dir.path().to_owned()],
            ..RenderConfig::default()
        };
        let assets = ImageMap::new();
        render_pdf("Test", &assets, &config)?;
        dir.close()?;
        assert!(matches!(
            render_pdf("Test", &assets, &config),
            Err(Error::FontDir { .. })
        ));
        render_pdf("Test", &assets, &RenderConfig::default())?;
        Ok(())
    }

    #[test]
    fn renders_a_resolved_image() -> Result<(), Box<dyn std::error::Error>> {
        let spool = tempfile::tempdir()?;
        let resolved = resolve(&[PNG_1X1_DATA_URI], &ResolveConfig::new(".", spool.path()));
        assert!(resolved.failures.is_empty(), "{:?}", resolved.failures);
        let image = resolved
            .assets
            .get(PNG_1X1_DATA_URI)
            .ok_or_else(|| std::io::Error::other("resolved image is missing"))?;
        let markup = format!("#image(\"{}\")", image.virtual_path);

        let rendered = render_pdf(&markup, &resolved.assets, &RenderConfig::default())?;

        assert!(rendered.pdf.starts_with(b"%PDF-"));
        assert!(rendered.warnings.is_empty(), "{:?}", rendered.warnings);
        Ok(())
    }
}
