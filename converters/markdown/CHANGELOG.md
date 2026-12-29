# Changelog

All notable changes to `acdc-converters-markdown` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Use `OptionsBuilder::reference_resolver` to link to a site's published
  pages and show literal labels in both Markdown variants.

### Changed

- Building this crate from source requires Rust 1.99 or later.

- CommonMark and GitHub Flavored Markdown use less CPU when converting
  prose, formatted text, inline code and links. Documents with many links
  or code spans also need fewer temporary allocations.
- GitHub Flavored Markdown tables convert faster and use less temporary
  memory, especially for plain text cells and tables without spans.

- Converting documents with many source listings takes less time and
  allocates less temporary memory.

- CommonMark and GitHub Flavored Markdown use fewer temporary strings
  when escaping prose.

### Fixed

- Comment blocks (`////` and `[comment]` open blocks) alone before the first
  section no longer show a `:toc: preamble` table of contents, as in Asciidoctor.
- Blocks inside example, quote and sidebar blocks and admonitions start every
  line with `>`. Code blocks, lists and nested quotes now stay inside the
  quote.

## [0.3.0] - 2026-12-12

### Added

- `Converter::convert_subtree_to_writer` and `convert_subtree_to_string`
  render one section, or a range of the document's top-level blocks, as
  Markdown, for splitting a document into pages. The part renders as it does
  in the whole document: section and caption numbers, attribute entries
  earlier in the body and cross-reference links stay the same. Footnotes keep
  their numbers and labels, and the part ends with only the definitions it
  references. There's no document header or table of contents. Asciidoctor
  has no equivalent. With `:acdc-index:`, index anchors and an index
  section's catalog only cover the part.
- Extension-generated caption and title links keep their formatting and follow
  final captions and renamed targets.

### Changed

- Roles on formatted text are written to `class` with single spaces, so
  `[one  two]#text#` renders `class="one two"`.

### Fixed

- With `sectids` unset, headings without an explicit ID have no anchor, and
  their TOC links point to `#`. References to them stay unresolved.
- References to a discrete heading's generated ID now resolve. Discrete
  heading anchors use `idprefix` and `idseparator`, and duplicates get number
  suffixes.
- References by title, such as `<<Heading Title>>`, now link to discrete
  headings.
- Inline roles split only on spaces, tabs and line breaks. Words joined by a
  no-break or other Unicode space, such as `red` and `underline`, stay one
  class and no longer add underline, strikethrough, highlight or size markup.
- Cross-references to other documents, such as `xref:guide/install.adoc[]`,
  now apply `relfileprefix` and `relfilesuffix` the way the HTML backend and
  Asciidoctor's HTML do. The prefix also appears in automatic link text. The
  suffix is used as written: `:relfilesuffix: /` links to `guide/install/`
  instead of `guide/install./`, and an empty value drops the extension instead
  of being ignored. Absolute and scheme-relative URIs never get the prefix;
  Asciidoctor can prepend it to them.
  `xref:guide.asciidoc#part[]` keeps its filename. `<<guide.asciidoc#part>>`
  uses the configured suffix.
- A footnote inside another footnote's text now gets its own definition. Its
  reference used to point at a definition that wasn't written.

## [0.2.0] - 2026-11-28

### Changed

- Reversed ordered lists, including `[qanda]` lists, now count up from `start`,
  with a warning.
- Copyright and trademark signs, ellipses, em dashes and apostrophes are written
  as Unicode characters.

### Fixed

- Literal angle brackets, backslashes and ampersands now stay visible.
- Passthroughs, `subs=`, character references, document attributes and lists
  now match Asciidoctor more closely.
- Cross-references, captions and titles now keep their formatting.
- Blocks attached to a list item with `+` now stay inside the item.
- Block image `title=` now adds a visible caption.
- Same-named footnotes in separate AsciiDoc table cells now stay separate.
- Index terms now sort by their shown labels.

## [0.1.0] - 2026-10-10

### Added

- Markdown output comes in two variants, `gfm` (the default) and `commonmark`.
  Select one with `convert --variant`.
- Conversion sets `backend` and `basebackend` to `markdown`, `filetype` to `md`
  and `outfilesuffix` to `.md`.
- Fallbacks report a warning, once per unsupported feature per document.
- Document headers, section numbers and the TOC show as Markdown. The TOC uses
  `toc-title`, `toclevels` and the macro's `levels`.
- `%notitle` hides only a section's heading. Asciidoctor HTML ignores it on
  sections.
- Block titles show as bold lines, with numbered or custom captions.
- Quote, verse, literal, listing, source, example and abstract styles each get
  a Markdown form. Source blocks keep their callouts.
- Ordered lists use `start` and `%reversed`. Description, horizontal and Q&A
  lists show as Markdown lists.
- GFM tables keep column alignment, spans, header rows and footers.
- Images, audio and video keep alt text, titles, sizes and links.
- Example blocks with `%collapsible` are written as `<details>` sections.
- STEM shows as code. UI macros, passthroughs and roles keep readable text. GFM
  writes `line-through` as strikethrough.
- Link fallback text uses `hide-uri-scheme`. CommonMark footnotes show as
  linked endnotes.
- IDs are written as HTML anchors, so local cross-references work in both
  variants.
- With `:acdc-index:` in the header, an `[index]` section gets a generated
  index, with `see` and `see-also` links.

### Changed

- Nested blocks and AsciiDoc table cells convert faster.

### Fixed

- Literal backslashes and Markdown markers now stay visible. Inline code and
  links stay valid Markdown.
- Passthroughs, character references, document attributes and lists now match
  Asciidoctor more closely.
- Section references now use `xrefstyle` and the `section-refsig`,
  `chapter-refsig`, `appendix-refsig` and `part-refsig` attributes.
  `xref:target[xrefstyle=short]` sets the style for one reference.
- Numbered chapters use `chapter-signifier`.
- Cross-references now resolve more targets and use `reftext`. Interdocument
  `xref:` macros link to the `.md` file.
- Cross-references and link text now keep their formatting.
- `mailto:` links now percent-encode the subject and body.
- Image, audio and video targets now use `imagesdir`.
- Index terms now handle parentheses, brackets and escapes.
- Output now uses one blank line between blocks and ends with a single newline.
