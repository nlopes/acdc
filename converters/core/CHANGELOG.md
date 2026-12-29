# Changelog

All notable changes to `acdc-converters-core` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Breaking changes

- `PrettyDuration` is removed. Use `TimingFormat::HumanReadable.format(duration)` for readable durations.

### Added

- Use `Options::builder().reference_resolver(...)` to look up other documents
  and missing local IDs at conversion time. A site can supply a URL, literal
  link text or both, based on the target and the source include chain.

- Use `Options::into_builder()` to change converter settings while preserving the other options.

- Use `TimingFormat::Nanoseconds` to print exact durations in backend
  timing reports. The library default keeps automatic units.

- Enable `Pipeline::with_timings(true)` to measure parser stages and extension
  callbacks. Each pipeline reports its own totals, including failed calls,
  even when several pipelines reuse the same extension selection.

- A pipeline can run block and inline macros from the converter's parser
  options. A registry selected with `Pipeline::with_extensions` takes
  precedence for both parsing and display preparation.

- Inline macros can return sequences of formatted text and line breaks.
  Converters report warnings once per invocation, including when a later
  macro fails.

### Changed

- Building this crate from source requires Rust 1.99 or later.

- Converters that use the default inline visitor can spend less time
  rendering batches of documents.

- Converting documents with many footnotes uses less memory.

- Extracting plain text from formatted content takes less time.

### Fixed

- Body assignments and unsets now override the header regardless of name
  capitalization in both compatibility modes.

- Image targets recognize the `data:` scheme regardless of case.
- Readable timings omit redundant fractional zeros, so 53 milliseconds
  appears as `53ms`.
- Comment blocks (`////` and `[comment]` open blocks) alone before the first
  section no longer open a preamble, as in Asciidoctor.

## [0.3.0] - 2026-12-12

### Added

- Backends can supply a rendered appendix caption when numbering TOC entries.

- `TraversalContext::overrides_header` identifies attributes set or unset by
  a body entry or by the current table cell. Lookups ignore case in Asciidoctor
  mode and match the spelling exactly in Draft mode.
- Extensions can check whether a captured title or caption supplies visible
  text for a generated link with `display::has_label_text`.

- Backends can render one section, or a range of the document's top-level
  blocks, as it renders in the whole document. `subtree::LocatedSubtree::find`
  checks that the part is in the document, and `DocumentVisitor::visit_subtree`
  visits it with the body's attribute entries before it applied, skipping
  entries scoped to an `AsciiDoc` table cell. A backend lays out the part's
  blocks in `visit_subtree_blocks`, and writes its supplements, such as its
  footnotes, in `visit_subtree_supplements`.
- A shared pipeline parses with the selected backend and extensions, finishes
  extension requests and converts. Named extensions need explicit activation,
  and unavailable names fail before parsing. Without extensions, parsing is
  unchanged. File conversion preserves existing output when inline macro
  expansion or backend destination checks fail.
- Extensions can add block renderers, docinfo fragments and inline macro
  rendering for a backend. A block renderer can decline with a warning, or
  delegate once and wrap the result. Calling a backend's
  `write_to_with_extensions()` directly expands the selected inline macros, as
  the pipeline does. An explicit selection on the pipeline writer also supplies
  its renderers and docinfo hooks for that call. A custom converter that overrides it prepares the
  document with `Extensions::prepare()`.
- A block renderer chooses the blocks it's offered with
  `BlockRenderer::with_contexts()`, such as admonitions, sidebars or sections.
  Without it, a renderer gets paragraphs and listing and literal blocks.
  Blocks inside a wrapped or replaced block go through the renderers again, as
  in Asciidoctor, so renderers take `&self` and keep state in cells.
  `HtmlRenderHost::render_children()` renders a replaced container's content.
  Only acdc backends implement `RenderContext` and `HtmlRenderHost`, so new
  host services aren't breaking changes.
- Catalogs, selections, block renderers and docinfo hooks are `Send` and
  `Sync`, so parallel conversions can share them.
- Block renderers read the attributes in effect at the block, including body
  assignments and table cell settings.
- Custom converters can resolve extension-generated caption and title links.
- Custom converters can write roles with single spaces between tokens, and
  tell an absent role from an empty one.

### Fixed

- Media URIs use forward slashes for Windows drive paths, including when
  `imagesdir` contains a canonical Windows drive path.
- Console commands continue after an odd number of trailing backslashes, even
  when the line ends with callouts. An escaped backslash leaves the next
  output line plain.
- Output that can't be fully written, for example on a full disk or to a
  closed pipe, now fails the conversion. It used to report success, leaving
  the output truncated.
- Cross-references to other documents apply `relfileprefix`, `relfilesuffix`
  and `outfilesuffix` the same way in every backend that links them, including
  links in code. `xref:guide.asciidoc#part[]` keeps its filename.
  `<<guide.asciidoc#part>>` uses the output suffix.
- Text-only reference lookup uses `guide#part` for `<<guide.asciidoc#part>>`
  and `guide.asciidoc#part` for `xref:guide.asciidoc#part[]`.

## [0.2.0] - 2026-11-28

### Added

- A source block with a line over 16 KiB isn't highlighted, and gets a
  warning.

### Changed

- Plain text shows the parser's resolved typography and never applies it
  twice.

### Fixed

- Cross-references now match Asciidoctor more closely, including captions,
  `reftext` and inter-document targets.
- Table column widths use one numeric scale, matching Asciidoctor. Footnotes
  in AsciiDoc table cells now show their text.
- Attribute values, including `imagesdir`, keep literal quotes.
- YouTube and Vimeo URLs keep their playback options, matching Asciidoctor.

## [0.1.0] - 2026-10-10

### Added

- Cross-references support `xrefstyle=short`, `xrefstyle=full` and
  `<name>-refsig` in every backend. `<<Section Title>>` resolves by title.
- Links without their own text can hide the URI scheme with `hide-uri-scheme`.
- Each backend sets `backend`, `basebackend`, `filetype`, `outfilesuffix`,
  `htmlsyntax` and convenience attributes such as `doctype-book`.
- Attributes set or unset in the document body apply from that point on.
- Converters report non-fatal problems as warnings.
- Source blocks share `linenums`, `start` and `highlight` handling across
  backends.
- Terminal and manpage ordered lists number by their style, such as
  `loweralpha`. This matches Asciidoctor.
- Plain-text headings and captions include every inline element. Non-HTML
  backends decode character references.
- Replacements also apply to index term text, unlike Asciidoctor.

### Changed

- The `embedded` attribute is set only for embedded output. The output
  directory isn't exposed as an attribute.
- Source blocks read the language only from position 2.
- Numbered sections and body attribute changes use less memory.

### Fixed

- Cross-references now match Asciidoctor more closely, including captions,
  `xrefstyle=basic`, `reftext` and inter-document targets.
- Section numbers come from the parser in every backend. Book chapter numbers
  continue across parts, matching Asciidoctor.
- TOCs use `toc2`, `toc-position`, `toc-placement` and `chapter-signifier`.
- Index sections now generate anywhere, including book parts and AsciiDoc
  table cells.
- Attributes passed with `-a` or through the parser API now override document
  entries. Fallbacks such as `lang=en` resolve as `{lang}` only when set.
- Relative media URIs resolve against `imagesdir`.
- Any `icons` value other than `font` selects image icons.
- `mailto:` links percent-encode the subject and body. Unlike Asciidoctor
  2.0.26, acdc keeps literal `&` and passthrough text there.
- Backslash escapes, passthrough arrows and em dashes now match Asciidoctor.
- Highlighted HTML code keeps inline anchors and footnote markers.
- Builds with `--no-default-features` no longer turn on the parser's default
  features.
- Conversion creates missing output directories. ([#358])
- The preamble wrapper appears only with a document title, a section, and
  content before that section. ([#275])

[#275]: https://github.com/nlopes/acdc/issues/275
[#358]: https://github.com/nlopes/acdc/issues/358
