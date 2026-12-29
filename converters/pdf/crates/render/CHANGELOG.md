# Changelog

All notable changes to `acdc-pdf-render` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Use `pdf.header-cell` to mark individual cells as column headers in
  tagged PDFs. This lets a tall header span pages and keeps its labels
  available to screen readers.

- `PreviewSession::with_deferred_cleanup` lets a worker send a short
  preview sooner after a large deletion. Call `finish_preview` after
  sending the response to release the old pages before the next request.
  The default session still does this during rendering.

- `PreviewSession::copy_published_without_images` lets clients reopen
  a large PDF without keeping a second copy in memory. It returns a
  temporary file only if the previous output still matches.

- `PreviewSession::repeat_with_images` can reopen an illustrated
  preview after all the same sources resolve successfully with
  unchanged contents. The editor must check the document revision,
  settings and other inputs first.

- `ImagePreparation::with_body_font` can speed up SVG diagrams that
  use bundled fonts. It keeps existing warnings for unreadable images.

- `ImagePreparation::resolve` can speed up PDFs that contain local
  JPEG and PNG files. The renderer still reads the snapshot before
  using a picture and reports missing or unreadable files.

- `estimated_body_width` estimates the width of text in a bundled body
  font. It returns no estimate when the text needs a fallback font.

- `render_generated_pdf` accepts the first physical page to label with
  Arabic numbers. Preceding pages use lowercase Roman numerals.

- `PreviewSession` speeds up successive previews of one document.
  `render_generated` can reuse the last PDF and its warnings when acdc
  markup, named destinations and freshly resolved images match. Custom
  fonts always trigger a new render. Use `render` for arbitrary Typst
  documents, including ones that read the clock. Previews update faster when
  you edit a heading that also appears in the table of contents, replace
  words in several paragraphs or add links and formatting throughout a
  document. Replacing `é` with `Ω` produces the same PDF as a fresh render.
  Rewriting large sections of a text-only document with bundled fonts
  can use less memory. The preview can refresh faster when you keep
  only the first section or delete most of a document along with its
  last table or code listing.

- `PreviewSession::repeat_without_images` lets clients reopen the same
  warning-free PDF when they know all inputs are unchanged. A missing
  image still requires a new lookup.

- Unchanged generated documents above the 2 MiB limit for Typst source
  can reuse a previous PDF and its warnings. Call
  `PreviewSession::record_published_pdf` with the file you just saved to
  let the next preview reuse a PDF that exceeds the 8 MiB memory budget.
  Editing a document above the source limit still triggers a full render.

### Changed

- Building this crate from source requires Rust 1.99 or later.

- Short illustrated PDFs can finish sooner in a batch. Some batches
  with many different pictures can use more peak memory during export.

- Short documents use less CPU time and memory on the first PDF. All
  bundled fonts remain available for styled text and fallback glyphs.

- Concurrent renders with the same `RenderConfig::font_dirs` can use
  less CPU time and memory. Each render still reads every font file
  and respects the order of the directories.

- Previews can use less CPU time and peak memory after a document-wide
  replacement. Editing several paragraphs or lists at once can also
  make the next PDF available sooner.

- Previews above the 2 MiB source limit release temporary copies of
  compressed images after export, even if the document stays open.

- PDFs with multiple PNG figures can finish sooner on machines with
  multiple cores. Converting several documents with the same figures
  can use less peak memory. Other images still load when needed.

- PDFs with repeated images use less memory and CPU time to render.
  Each new preview still sees changes to the images.

- Converting several short documents or previewing a small edit takes
  less time with the bundled fonts. Custom font directories are still
  checked on each render.

- Converting similar documents in parallel takes less CPU time, including
  when several documents finish at once. Missing glyphs still produce
  warnings for each document.

- `render_pdf_owned` accepts the generated Typst source by value so callers
  can hand it to the renderer without keeping a second copy.

- PDF export spends less time resolving links in documents with many named
  destinations. Repeated labels still point to the first occurrence.

## [0.1.0] - 2026-10-10

### Added

- Initial Typst-based PDF renderer. It bundles fallback fonts, and also uses
  font directories given at runtime with `--font-dir`. It embeds resolved
  images as needed. Typst warnings are reported and don't stop the conversion.
- PDF output warns once for each text cluster that has no glyph after font
  fallback. The warning lists the Unicode code points that an extra font must
  cover.
- PDF output includes Typst's semantic structure tags, with the document
  language and supported content roles. This tagged output doesn't claim
  PDF/UA-1 conformance.
