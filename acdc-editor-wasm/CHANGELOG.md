# Changelog

All notable changes to `acdc-editor-wasm` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- The footer shows combined parsing and HTML rendering time after each edit, with source highlighting timed separately.

### Changed

- Building this crate from source requires Rust 1.99 or later.

- Syntax error messages give the position once.

## [0.7.1] - 2026-12-12

### Changed

- Inline markup nested more than 8 levels deep stays as text, with a warning.
  Blocks nested more than 12 levels deep cause a parse error at their location.

### Fixed

- Unpaired backticks no longer cause a panic in blocks that substitute
  attributes before quotes.

### Output

#### HTML

- Document-defined values in HTML attributes, such as source language labels,
  are escaped. Unlike Asciidoctor, acdc also escapes double quotes in them.
  Document-defined TOC signifiers show as text.
- An anchor at the end of a heading, such as `== Title [[id]]`, sets the
  heading's ID. References by ID or by title reach discrete headings, as in
  Asciidoctor.
- With `sectids` unset, headings without an explicit ID have no `id`, as in
  Asciidoctor.
- `sectanchors` adds a self-link to each section heading, as in Asciidoctor.
- Roles split only on spaces, tabs and line breaks, as in Asciidoctor.
- `console` and `terminal` blocks color only commands after `$ ` or `# `
  prompts, and their continuation lines.

## [0.7.0] - 2026-11-28

### Breaking changes

- The `pre-spec-subs` and `setext` Cargo features are removed. Remove them from
  your feature lists. The compatibility mode now selects the language rules,
  and block `subs=` works in every build. Every build recognizes and
  highlights underlined (setext) headings in Asciidoctor mode, the default.
- The preview reads only `highlight-style` and `highlight-css` for highlighting,
  with giallo theme names. Replace `syntect-style` and `syntect-css`.

### Added

- The live editor can switch between Asciidoctor and Draft spec compatibility.
  Highlighting, diagnostics and the preview follow the mode. Draft spec shows a
  notice that the specification isn't final.
- The editor pane warns that embedded HTML can run code or change the page.
  Use content you trust.
- Warnings keep their source file name. The status badge shows it as
  `file:line:column`.
- Release tarballs ship with a `.sha256` checksum.

### Fixed

- Description-list terms that share one definition now all appear in the
  preview and are highlighted.
- Callout markers such as `<1>` are now highlighted on their own line.
  Highlighting skips ranges from included files, so it no longer styles
  unrelated text.
- Highlighted code blocks in previews now stand out and stay readable in light
  and dark mode.
- Line numbers stay aligned with wrapped source lines when you edit, scroll or
  resize the editor pane.

### Output

#### HTML

- `[%interactive]` checklists have clickable checkboxes.
- Links apply `opts=nofollow` and `opts=noopener`.
- Highlighting uses giallo. The default theme is `github-light`, or
  `github-dark` with `:dark-mode:`.
- IDs, roles and titles can no longer inject HTML.
- Footnotes in AsciiDoc table cells show their own text. Tables with mixed
  widths, such as `cols="2*3,~"`, keep their proportions.
- Substitutions, cross-references, lists, media and index terms match
  Asciidoctor more closely.

## [0.6.0] - 2026-10-10

### Fixed

- Preview parsing now uses the selected semantic HTML backend, so backend
  conditionals and attribute references agree with the rendered output.

### Added

- Non-fatal warnings from both the parser and the HTML converter surface in the
  parse-status badge as a yellow "N warnings" pill. Click to expand the full
  list with line/column references and any advice attached.

### Changed

- Editor parsing and rendering now default to Secure mode, which prevents
  include reads. Secure mode does not sanitize passthrough HTML.

- The preview now applies accepted body document attributes to later blocks
  while keeping changes inside AsciiDoc table cells local to those cells.
- Parser compatibility knobs (`pre-spec-subs`, `setext`) are now forwarded as
  explicit editor features, so `--no-default-features` disables them
  consistently.
- Memory no longer grows across edits — long editing sessions stay flat.

## [0.5.0] - 2026-03-28

### Added

- Error recovery: when parsing fails, the preview preserves the last successful
  render with an "outdated" indicator banner instead of going blank.
- Resizable editor/preview panes with a draggable handle between them. Pane sizes
  persist across page reloads via localStorage. Double-click the handle to reset to 50/50.
- Generate `adoc-block-title` CSS class for block title lines (`.Title text`), giving them
  visual distinction in the editor.
- Dark mode support that automatically follows the system `prefers-color-scheme` setting.
- CSS rules for semantic `video-block` and `audio-block` classes in html5s mode.
- CSS highlight rules for 13 previously unstyled `adoc-*` classes: anchor, superscript,
  subscript, thematic-break, page-break, checklist, description-marker, passthrough-content,
  literal-content, inline-macro, index-term, passthrough-inline, and macro.

### Fixed

- The preview enables math rendering when `stem` is set in the body or an
  AsciiDoc table cell, not only in the header.
- Hide resize handle dots on mobile for a cleaner small-screen experience.

## [0.4.0] - 2026-02-25

### Changed

- Switch preview from standard (div-soup) HTML to html5s semantic HTML variant,
  outputting `<section>`, `<aside>`, `<figure>`, ARIA roles, and semantic class
  names instead of `<div class="sect1">`, `<div class="admonitionblock">`, etc.
- Overhaul preview CSS to target html5s elements and classes (`section.doc-section`,
  `aside.admonition-block`, `figure.example-block`, `aside.sidebar`,
  `section.quote-block`, `.listing-block`, `figure.image-block`, `ol.toc-list`,
  `section.footnotes`, `ol.callout-list`, semantic list wrappers, etc.).
- **Highlighter simplified to use AST locations** — replaced ~315 lines of raw text
  scanning with direct use of parser location data. Inline delimiter highlighting,
  block metadata spans, delimited block delimiters, macro spans, and description list
  markers now use precise AST locations instead of heuristic text scanning.

### Fixed

- Autolink highlighting now covers the entire URL (last character was excluded).

### Added

- MathJax 4 integration for rendering `asciimath` and `latexmath` expressions in
  the preview pane. Both stem blocks (`[stem]`) and inline stem macros (`stem:[]`)
  are now rendered as typeset math instead of raw delimiters. MathJax is
  lazy-loaded from CDN only when the document sets `:stem:`.
- Preview styling for semantic HTML5 elements: literal blocks
  (`section/div.literal-block`), verse blocks (`section/div.verse-block`), STEM/math
  blocks (`figure/div.stem-block`), open blocks (`section/div.open-block`), description
  list wrappers (`section/div.dlist`), horizontal description lists (`dl.horizontal`),
  Q&A lists (`dl.qanda`), untitled image blocks (`div.image-block`), and titled listing
  block figcaptions (`figure.listing-block`).
- Comprehensive preview styling for all AsciiDoc constructs: admonitions,
  example blocks, sidebars, quote blocks, verse blocks, listing/literal blocks,
  tables (frames, grids, striping, alignment), lists (ordered, unordered,
  checklists, description, callout), images, footnotes, keyboard/menu/button
  macros, collapsible blocks, block titles, lead paragraphs, text color roles,
  and utility classes.
- Pane labels ("Editor" / "Preview") so users immediately know which side is which.
- Default cursor on preview pane instead of text cursor.
- Granular syntax highlighting for all macros (image, video, audio, footnote,
  link, icon, kbd, btn, menu, stem, pass, xref): target in green, bracket
  content in dark pink.
- **Line numbers** - the editor now has line numbers!

## [0.3.0] - 2026-02-14

### Added

- Add `:toc: macro` and `toc::[]` to the default template.

## [0.2.2] - 2026-02-14

### Fixed

- When a block gives an error, don't hide the block, show it without any highlighting.
- TOC preview no longer breaks when a section title contains a footnote (duplicate
  `id` attributes caused browsers to corrupt the DOM when using `set_inner_html`).

## [0.2.1] - 2026-02-05

### Fixed

- Source code blocks in the preview now render with syntax highlighting. The
  `source-highlighter` attribute is now set automatically, enabling the
  highlighting feature that was compiled in v0.2.0 but not activated.

## [0.2.0] - 2026-02-05

### Added

- Comprehensive README with API reference, CSS classes, and usage examples
- Syntax highlighting support via `acdc-converters-html` `highlighting` feature
- wasm-bindgen release profile settings for optimized builds

### Changed

- Reduced input debounce from 250ms to 25ms for more responsive editing

### Fixed

- GitHub issues link now points to correct repository (`nlopes/acdc`)

## [0.1.0] - 2026-02-04

### Added

- Initial WASM package for the AsciiDoc live editor
- AST-based syntax highlighting with `<span class="adoc-*">` CSS classes
- Live preview using the same parser and HTML converter as the CLI
- DOM orchestration: debounced parsing, scroll sync, Tab key insertion,
  clipboard copy, and pre-filled GitHub issue links
- GitHub Actions release workflow (`release-editor-wasm.yml`) for building
  with wasm-pack and publishing as GitHub Release assets

[Unreleased]: https://github.com/nlopes/acdc/compare/acdc-editor-wasm-v0.7.0...HEAD
[0.7.0]: https://github.com/nlopes/acdc/compare/acdc-editor-wasm-v0.6.0...acdc-editor-wasm-v0.7.0
[0.6.0]: https://github.com/nlopes/acdc/compare/acdc-editor-wasm-v0.5.0...acdc-editor-wasm-v0.6.0
[0.5.0]: https://github.com/nlopes/acdc/compare/acdc-editor-wasm-v0.4.0...acdc-editor-wasm-v0.5.0
[0.4.0]: https://github.com/nlopes/acdc/compare/acdc-editor-wasm-v0.3.0...acdc-editor-wasm-v0.4.0
[0.3.0]: https://github.com/nlopes/acdc/compare/acdc-editor-wasm-v0.2.2...acdc-editor-wasm-v0.3.0
[0.2.2]: https://github.com/nlopes/acdc/compare/acdc-editor-wasm-v0.2.1...acdc-editor-wasm-v0.2.2
[0.2.1]: https://github.com/nlopes/acdc/compare/acdc-editor-wasm-v0.2.0...acdc-editor-wasm-v0.2.1
[0.2.0]: https://github.com/nlopes/acdc/compare/acdc-editor-wasm-v0.1.0...acdc-editor-wasm-v0.2.0
[0.1.0]: https://github.com/nlopes/acdc/releases/tag/acdc-editor-wasm-v0.1.0
