# Changelog

All notable changes to `acdc-converters-pdf` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Breaking changes

- Store the PDF `Converter` without a lifetime parameter. It owns its parser
  options.

### Added

- Use `OptionsBuilder::reference_resolver` to supply published links and
  literal labels for cross-references in prose and source listings.

- Use `Converter::refresh_preview` to reopen a warning-free PDF of
  the same editor revision with the same settings. It checks every
  image again and can return the PDF sooner if none have changed.
  A short list of local paths lets it skip searching the entire
  document for those images.
  Use `render_preview` for edits.

- Pass the same `ImageBatch` to `Converter::with_image_batch` to speed up
  conversions that share a logo or illustrations. Each document still
  applies its own image permissions and limits.

### Changed

- Generating a PDF with embedded `data:` images or `file://` URLs can
  take less CPU time, especially for large PNGs and JPEGs.

- Converting several PDFs with charts at once can take less time and
  CPU, including files with just one picture each. Peak memory can
  increase when the files use many different charts.

- Converting several PDFs at once with the same `--font-dir` can use
  less CPU time and peak memory. Each document still sees changes
  to the fonts on disk.

- PDFs with self-contained SVG diagrams can render faster and use
  less memory. Drawings with references, style sheets or relative
  dimensions keep the existing validation.

- Converting documents with local JPEG photographs or PNG charts can
  take less CPU time. A changed image still appears in the next PDF.

- Documents with several PNG figures can finish sooner on multicore
  machines. The same image size limits and warnings apply.

- Inline code and plain listings take less time and memory to turn into a
  PDF. Articles that enable `source-highlighter` can also render inline
  code faster. Highlighted listings keep the same colors.

- Documents that include copies of the same image under different paths
  render faster. Each path still counts toward the image limits.

- Themes that start Arabic page numbers on a specific body page take
  less time to render. PDF readers still show Roman page labels before
  that page.

- Batches of similar-sized PDFs finish faster on machines with many cores.

- Lists, links, cross-references and tables take less time and memory to
  render. The source saved by `--emit-typst` omits unused styling rules and
  uses direct links for ordinary cross-references, including in documents
  with plain table headers. Links to an anchor in a repeated header still
  go to its first occurrence.

- PDFs without images or a logo no longer need a writable temporary
  directory. Generating Typst source takes less time on long documents
  and documents with many cross-reference targets.

- Long articles and books with chapters that start on a new page take
  less CPU and peak memory to convert, with or without a table of contents.

- PDFs with many short table of contents entries, including headings
  with bold, italic or inline code, are smaller and use less CPU and
  memory to generate. The dots between titles and page
  numbers remain decorative in tagged PDFs. Entries at page breaks
  no longer create extra links with an empty click area. Tables of
  contents with many wrapped titles also take less time and memory,
  especially with the bundled fonts.

- Large tables take less CPU and memory to render. For regular grids,
  `--emit-typst` leaves cell positions and borders implicit where possible.

- Refreshing an unchanged preview can reuse the previous PDF. Editing text
  no longer requires decoding unchanged images again for validation. Edits
  to included files and images still appear in the next preview.
  The preview can also refresh faster after you delete most of a long
  document.

- PDFs with long tables of contents can finish with one fewer layout pass,
  reducing both conversion time and peak memory. Long tables of contents
  also take less memory to preview. The `--emit-typst` output now lists
  the titles, levels and destinations together in document order.

- PDF conversion uses less memory for the generated Typst source, including
  when saving a copy with `--emit-typst`.

- PDF image resolution, Typst output, rendering and total conversion time
  use the same units as the rest of the timing report.

### Fixed

- Inline and block images can use a `data:` URI directly in the image macro.
  acdc renders percent-encoded SVGs that Asciidoctor PDF 2.3.19 treats
  as file paths.

- Auxiliary anchors in headings keep their PDF destinations. As in
  Asciidoctor PDF, `<<alt>>` links to `== [[alt,Extra]]Title` with the
  text `[alt]`.

- A table header with a footnote definition can no longer keep adding
  pages until the converter runs out of memory. Headers with multiple
  blocks in one cell can span pages without losing text. Unlike
  Asciidoctor PDF, acdc prints these headers once. A reference to a
  footnote defined elsewhere can still repeat.

- If an embedded `data:` image fails to load, the PDF keeps its
  alternative text and the diagnostic explains why it failed. Unlike
  Asciidoctor PDF, acdc omits the encoded data from both. Embedded
  images without alternative text now use “image” as their label.

- Section bookmarks and tagged headings now include the text of ordinary
  cross-references. For example, `== Outer <<destination>>` produces the
  bookmark “Outer Destination” when the target is titled “Destination”.
  Documents with repeating table headers still use the previous behavior.

- Comment blocks (`////` and `[comment]` open blocks) no longer change PDF
  layout, as in Asciidoctor PDF. Alone before the first section, they don't
  show a `:toc: preamble` table of contents. The first preamble paragraph keeps
  its lead style. An `[%always]` page break after `<<<` keeps its blank page.

## [0.3.0] - 2026-12-12

### Added

- Extension-generated caption and title links keep their formatting and follow
  final captions and renamed targets. A link within the label displays its
  text and keeps the generated link pointed at the target block.

### Fixed

- Cross-references to sections whose titles end in formatted text or a
  passthrough now compile and link to the heading, with or without a TOC.
- References by title, such as `<<Heading Title>>`, now link to discrete
  headings.
- With `sectids` unset, references to sections without an explicit ID stay
  unresolved, as in Asciidoctor PDF. TOC entries still link to their sections,
  including sections whose body ends in an included file.
- Cross-references to a section reach that section, not a section without an
  ID that has the same title in an AsciiDoc table cell.
- Cross-references to a discrete heading's generated ID now link to the
  heading.
- A cross-reference to an ID inside an index, or to an index with no entries,
  no longer stops PDF conversion. It shows its text without a link. An earlier
  definition outside the index keeps its link when the index repeats the ID.
- Including the same index section twice with `sectids` unset omits each
  empty occurrence from the PDF and its TOC.
- A PDF that can't be fully written, for example on a full disk, now fails the
  conversion instead of reporting success.
- Inline and link roles split only on spaces, tabs and line breaks. Words
  joined by a no-break or other Unicode space no longer add underline,
  strikethrough, size or color styling.
- Cross-references to other documents, such as `xref:guide/install.adoc[]`,
  now apply `relfileprefix`, as in Asciidoctor PDF, in text and in code. The
  prefix also appears in automatic link text. `relfilesuffix` is used as
  written: `:relfilesuffix: /` links to `guide/install/` instead of
  `guide/install./`, and an empty value links to `guide/install` instead of
  `guide/install.pdf`. Absolute and scheme-relative URIs never get the prefix;
  Asciidoctor PDF can prepend it to them.
  `xref:guide.asciidoc#part[]` keeps its filename. `<<guide.asciidoc#part>>`
  uses the configured suffix.

## [0.2.0] - 2026-11-28

### Added

- `--emit-theme-config FILE` still needs a document or `--stdin`. It leaves
  out page overrides from the document or command line. acdc refuses a `FILE`
  that matches an input or output file.
- `--theme-format asciidoctor` without `--theme` uses the bundled Asciidoctor
  default theme, only with `--emit-theme-config`.
- Page breaks with `page-layout=portrait|landscape`, or the matching role,
  switch later pages to that orientation. Invalid values produce a warning.

### Changed

- Typography such as `(C)`, `...`, `--` and `->` now shows as symbols, also in
  backticks. This matches Asciidoctor PDF.
- Images over the loading limits show fallback text and a warning, or an error
  with `--strict`.

### Fixed

- Passthroughs, character references and attribute values now match
  Asciidoctor PDF more closely. Block `subs=` works in every build.
- Spacing and verse text now match Asciidoctor PDF more closely.
- Footnotes in AsciiDoc table cells now keep their own notes.
- Indexes now sort and merge entries by their shown labels.
- Description lists keep shared terms and empty definitions. Nested ordered
  lists no longer inherit `start` or `%reversed`.
- Images, icons and videos now apply `icon=`, `link=`, `title=` and alt text.
- `[sidebar]` and `[pass]` paragraphs now show like their delimited blocks.
- An invalid or oversized `pdf-page-margin` falls back to the theme's margins.
- Italic text in custom captions stays italic under an italic caption theme,
  as in Asciidoctor PDF.

## [0.1.0] - 2026-10-10

### Added

- Initial Typst-based PDF converter, with trusted fonts, safe asset loading,
  strict asset checks and optional Typst output. The `acdc-pdf-*` changelogs
  cover themes, fonts, pages and images.
- Links with an `id`, sections, anchors and blocks create named PDF
  destinations. Other PDFs can link to them, as in
  `manual.pdf#nameddest=chapter`. For duplicate IDs, the first wins.
- Passthroughs, character references and attribute values closely match
  Asciidoctor PDF.
- Inline formatting, spacing and verse text closely match Asciidoctor PDF.
  Nested bold and italic use a bold italic font.
- With `subs=+macros`, links, cross-references, footnotes and index terms in
  code work. Listing and literal blocks apply enabled quote and attribute
  substitutions. Callouts use `line-comment`.
- Link labels and macro escapes closely match Asciidoctor.
  `mailto:address[label,subject,body]` adds the subject and body.
- Cross-references closely match Asciidoctor PDF. Numbered sections use
  `xrefstyle` and the `section-refsig`, `chapter-refsig`, `appendix-refsig`
  and `part-refsig` attributes. `xref:target[xrefstyle=short]` sets the style
  for one reference. Duplicate IDs don't stop PDF generation.
- Footnotes in backticks keep their own notes.
- Index terms work in repeated table headers and with parentheses or brackets.
- Attribute entries in the body apply in source order. AsciiDoc table cells
  keep their own settings.
- PDF conversion sets `embedded` only with `--embedded`.
