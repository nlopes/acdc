# Changelog

All notable changes to `acdc-converters-pdf` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Fixed

- A PDF that can't be fully written, for example on a full disk, now fails the
  conversion instead of reporting success.
- Inline and link roles split only on spaces, tabs and line breaks. Words
  joined by a no-break or other Unicode space no longer add underline,
  strikethrough, size or color styling.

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
