# Changelog

All notable changes to `acdc-lsp` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Changed

- In Draft mode, highlighting, symbols and inactive branch diagnostics use
  `def::name[value]` and `undef::name[]` to evaluate conditionals.

- In Draft mode, the editor marks ignored `ifeval` targets as information.

- In Asciidoctor mode, rejected `ifeval` and unmatched `endif` directives
  now appear as errors.

- PDF previews open faster after small edits and can use less memory
  when you replace words throughout a document or add and remove
  paragraphs in several places. The preview can also refresh faster
  after you delete most of a long document. You can open the short
  preview while the server frees the old pages. An immediate follow-up
  request may wait for that work to finish.
  Editing a heading updates both the body and the table of contents,
  including when you replace a character such as `é` with `Ω`.

- Reopening an unchanged PDF is faster, even if you open an HTML
  preview of the same document in between. The editor checks every
  image again. New, changed and missing images appear on the next
  preview. For a large PDF without images, the server can check and
  reopen its previous output without holding a second full copy in
  memory.

- PDF previews use less memory on machines with many cores and release
  extra copies of embedded images as soon as the PDF is ready. Linux
  users may see lower peak memory on repeated edits to large documents.
  An edit still triggers a full render if the generated Typst document
  exceeds 2 MiB.

- When many files are open, edits and previews are faster in documents
  without includes. PDF previews can reuse the editor's analysis of a
  revision without includes, parser warnings or date and time attributes
  such as `{localtime}`. If the editor sends the same text at a new
  version, acdc can reuse both the analysis and the PDF. The next
  preview still picks up unsaved changes to included files and optional
  includes that just appeared on disk.
  Closing the document or previewing a different one releases the saved
  state. Preview files stay available until the server shuts down.

- Syntax error diagnostics give the position once. Extension errors put the
  position before the processor's message.

### Fixed

- The editor highlights unused list attributes, anchors and comments
  on both sides of a `+`, including one that returns to a parent item.
  This includes metadata before a title or indented text, directly after
  `+`, or between a callout and the rest of its text.
  An unused anchor has no declaration modifier.

- Attribute completions and reference counts ignore case in both modes.
  For example, typing `{projectN` suggests `projectname` for `:projectName:`.

- Previews keep a line containing only a no-break space in its paragraph,
  even in CRLF files and `lines=` includes.

- Images embedded as `data:` URLs no longer produce a “File not found”
  warning containing the entire image. This saves memory and reduces
  the amount of data sent to the editor on each edit.

- In both modes, the editor recognizes attribute definitions and references
  that contain a zero-width non-joiner (U+200C) or joiner (U+200D).

## [0.4.4] - 2026-12-12

### Changed

- Inline markup nested more than 8 levels deep stays as text, with a warning.
  Blocks nested more than 12 levels deep cause a parse error at their location.

### Fixed

- An anchor at the end of a heading, such as `== Title [[id]]`, sets the
  heading's ID. Discrete headings get generated IDs. References by ID or by
  title reach them, as in Asciidoctor. Go to definition follows them.
- With `sectids` unset, headings without an explicit ID have no ID, as in
  Asciidoctor.
- Unpaired backticks no longer cause a panic in blocks that substitute
  attributes before quotes.
- Roles split only on spaces, tabs and line breaks, as in Asciidoctor.
- Positions inside Markdown-style quotes, and warnings for anchor IDs with
  spaces, point at the correct line.

### Output

The HTML and PDF previews include these converter changes.

#### HTML

- The preview escapes document-defined values, such as `max-width`, `lang`
  and `webfonts`. Unlike Asciidoctor, acdc also escapes double quotes in them.
- `sectanchors` adds a self-link to each section heading, as in Asciidoctor.
- `:dark-mode: auto` follows the reader's color scheme. `highlight-style`
  takes a light and dark pair, such as `github-light,github-dark`.
- `console` and `terminal` blocks color only commands after `$ ` or `# `
  prompts, and their continuation lines.

#### PDF

- Cross-references link to discrete headings and to headings whose titles end
  in formatted text. A reference into an index shows its text without a link,
  instead of stopping the preview.

## [0.4.3] - 2026-11-29

### Changed

- Linux binaries need glibc 2.28 or later, instead of 2.35. They now run on
  RHEL 8 and 9, Debian 10 and 11, and Ubuntu 20.04.

## [0.4.2] - 2026-11-28

### Changed

- Binaries are about 20 MB smaller. The emoji font bundled for PDF previews no
  longer carries glyph data that nothing reads. Previews don't change.

### Fixed

- A panic while handling a request no longer stops the server. The request
  fails with an internal error instead.
- Windows binaries no longer need the Visual C++ Redistributable.

## [0.4.1] - 2026-11-28

### Fixed

- The HTML preview's `generator` meta tag names `acdc-lsp` and its version.

## [0.4.0] - 2026-11-28

### Breaking changes

- The `pre-spec-subs` Cargo feature is removed. Remove it from your feature
  lists. The compatibility mode now selects the language rules, and block
  `subs=` works in every build.
- The HTML preview reads only `highlight-style` and `highlight-css` for
  highlighting, with giallo theme names. Replace `syntect-style` and
  `syntect-css`.

### Added

- Semantic highlighting covers titles, tables, list markers, block delimiters,
  attributes and inline macros. Inline styles such as bold and italic have
  distinct modifiers. The server doesn't highlight embedded languages.
- The `compatibilityMode` setting selects `asciidoctor`, the default, or
  `draft`. Set it in initialization options or resource-scoped workspace
  settings. Analysis, workspace symbols and previews follow it.
- Preview code actions show the current buffer, with unsaved changes, as PDF,
  HTML5 or semantic HTML. The configured backend picks the format. Previews
  need an editor with `window/showDocument` support. The `preview` and
  `preview-pdf` features are on by default.

### Changed

- Conditional highlighting uses less temporary memory on documents with many
  attributes.
- Release archives are named `acdc-lsp-TARGET.tar.gz` (`.zip` on Windows),
  with a matching `.sha256` checksum. Each unpacks to an `acdc-lsp-TARGET`
  directory that also holds `README.md` and `CHANGELOG.md`.

### Fixed

- Semantic highlighting now handles headers, comments in block metadata,
  wrapped attribute entries and callout markers. Conditional highlighting
  matches document parsing. Blocks that name a language no longer get a code
  style over their body. Editors such as Zed then show their own language
  colors.
- Hover, inlay hints, code lens and highlighting now use the parser's attribute
  name rules. `{-x}` is no longer a reference.
- Navigation, references and rename now find block IDs, inline IDs, media
  targets and cross-references in titles, captions, tables and footnotes.
  Rename changes only IDs it can confirm in the source. It stops rather than
  leave a broken reference. File renames now update closed files and Unicode
  include paths.
- Ranges now line up after emoji and in CRLF files. The server advertises and
  uses UTF-16 positions. Diagnostics and navigation use the original source of
  included files.
- Document symbols label untitled source blocks with their language, such as
  `Source (json)`.
- Formatting, completion, signature help and block wrapping now reject invalid
  selections and keep the file's line endings. Pressing Enter after an opening
  listing delimiter can insert the closing one.
- Workspace symbols and cross-file diagnostics now update when you remove a
  folder or change the analysis backend.
- On Windows, local `include::` targets no longer fail with a false error, and
  file links use normal drive URIs.

### Output

The HTML and PDF previews include these converter changes.

#### HTML

- `[%interactive]` checklists have clickable checkboxes. `[qanda]` lists show
  as numbered questions, as in Asciidoctor.
- Output applies `noheader`, `nofooter` and `nofootnotes`.
- Links apply `opts=nofollow` and `opts=noopener`.
- Highlighting uses giallo. The default theme is `github-light`, or
  `github-dark` with `:dark-mode:`.
- IDs, roles and titles can no longer inject HTML.
- Footnotes in AsciiDoc table cells show their own text. Tables with mixed
  widths, such as `cols="2*3,~"`, keep their proportions.

#### PDF

- Page breaks with `page-layout=portrait|landscape` change the orientation of
  later pages.
- A document can load up to 1,024 image sources and 100 MiB of image data.
  Images over a limit show fallback text and a warning.
- Typography such as `(C)`, `...` and `--` shows as symbols, also in
  backticks, as in Asciidoctor PDF.

## [0.3.0] - 2026-10-10

### Added

- Native release archives for macOS (Apple Silicon and Intel), Linux (ARM64 and
  x86-64), and Windows (x86-64), with SHA-256 checksums.
- Document and workspace symbols now show accepted document-attribute set and
  unset events in source order. Rejected source lines remain available to
  text-based editor features but are not semantic attribute symbols.
  Numeric assignments retain their written spelling in symbol details.
- Attribute-reference completion now includes effective parser defaults such
  as `max-include-depth`; hover and inlay hints render their text presentation.
- Title-based shorthand cross-references now use the resolved section ID for
  go-to-definition, hover, and inlay hints.
- **Configurable analysis backend** — the LSP now supplies `html5` backend attributes by
  default, matching Asciidoctor, and accepts `initializationOptions.backend` for projects
  targeting PDF, DocBook, manpage, Markdown, terminal, or semantic HTML. Clients with
  workspace configuration support can change the backend at runtime and assign different
  backends to folders in a multi-root workspace. Backend conditionals, diagnostics,
  navigation, semantic tokens, inlay hints, code lenses, and workspace symbols update to
  use the selected output format.
- **Large file gate** — files above 10 MiB are skipped during workspace indexing (anchor
  resolution, rename, call hierarchy). Opening a document above the limit publishes an
  informational diagnostic on line 1 and leaves text-only features working.
- **Parser warnings as LSP diagnostics** — non-fatal parser conditions (section level
  issues, unknown table format, missing includes, `ifdef`/`endif` mismatches, etc.) are
  now emitted as `WARNING`-severity diagnostics alongside the existing AST-based
  validators.
- Tracing spans on all `LanguageServer` methods (`lsp/*` naming convention) for request
  timing visibility. Latency-sensitive methods (`completion`, `hover`, `gotoDefinition`,
  `semanticTokensFull`, `formatting`) use `info` level; others use `debug`.

### Fixed

- Syntax highlighting uses UTF-16 columns and stops at line boundaries.
  Heading highlights cover the written title.
- Workspace symbol search no longer repeats the same symbol at the same location.
- Formatting does not insert blank lines inside verbatim blocks.
- Anchor and file renames preserve brackets, macro prefixes, and link labels.
  Rename leaves generated and attribute-derived anchor IDs unchanged.
- Cursor positions account for UTF-16 characters and CRLF line endings.
- File renames no longer change unrelated text in closed workspace files.
  References in an included file produce edits only in that file.
- Correct the Zed setup instructions: an AsciiDoc extension that registers
  `acdc-lsp` is required before Zed can start the server.
- Navigation and section symbols use the unique IDs assigned to repeated section
  titles, matching the parser and rendered output.

- Missing-media diagnostics resolve paths using source-ordered `imagesdir`
  settings and restore outer settings after AsciiDoc table cells.
- Go-to-definition, hover, and inlay hints now use a section's named `reftext`
  as its natural cross-reference alias. Explicit IDs remain available, section
  titles are not retained as second aliases, and formatted labels produce
  visible plain-text hints.
- Go-to-definition, hover, and inlay hints now resolve plain visible shorthand
  cross-references to section titles that use `pass:[...]` or `+...+` content.
  A shorthand target containing a passthrough remains unresolved, and its hover
  shows the visible text.
- When `:compat-mode:` is active at a title-based shorthand cross-reference,
  it remains unresolved in go-to-definition and hover and does not receive a
  section-title inlay hint. Source-order changes apply only to later references,
  and explicit local IDs keep all three features.
- Interdocument `xref:` macros no longer use a same-named local section for
  go-to-definition, hover, or inlay hints. Their file and fragment targets
  remain available for cross-file navigation.

### Changed

- Open local documents now expand includes from unsaved buffers, with disk files
  as a fallback. Parent documents refresh when included buffers open, change, or
  close, and when the client reports file changes. Missing files are tracked too.
  Selected include text is limited to 10 MiB; smaller line selections from larger
  files remain supported. All includes in one parse also share a 64 MiB budget.
  Exceeding it stops analysis with a diagnostic at the include directive.
  Analysis uses Server mode and rejects symlinks outside the entry document's
  folder. Remote includes remain disabled. Untitled documents and the background
  symbol scan do not load includes.

- Narrowed tokio dependency from `full` to only the required features (`macros`,
  `rt-multi-thread`, `io-std`, and `sync`)
- Memory usage is now bounded by live open files instead of growing on every edit. Long
  editing sessions no longer leak memory.
- Document-link tooltips for `link:` macros now flatten parsed inline markup via
  `inlines_to_string` (follows the `Link.text` type change in `acdc-parser`).

## [0.2.0] - 2026-03-28

### Added

- **On-type formatting** — pressing Enter after a list item auto-inserts the
  list marker on the next line (supports `*`, `-`, `.`, `N.`, `<N>` markers
  with nesting and numbering). Pressing Enter on an empty list item removes
  it. Opening a delimited block (`----`, `====`, `....`, etc.) and pressing
  Enter auto-inserts the matching closing delimiter.
- **Signature help for macros** — when editing inside the attribute list `[...]`
  of a macro like `image::`, `include::`, `link:`, etc., the editor shows a
  tooltip with expected positional and named parameters. The current parameter
  is highlighted based on cursor position. Triggered by `[` and `,`.
- **Full document outline** — the document symbol tree now includes all block
  types (paragraphs, admonitions, lists, delimited blocks, images, media,
  discrete headers, breaks) with proper nesting, not just sections.
- **Call hierarchy for includes** — implements `textDocument/prepareCallHierarchy`,
  `callHierarchy/incomingCalls`, and `callHierarchy/outgoingCalls` to navigate
  include-tree relationships. "Outgoing calls" shows what a document includes;
  "Incoming calls" shows which documents include a given file. Works across
  open documents and non-open workspace files.
- **Macro completion snippets** — typing a macro name prefix (e.g., `ima`, `kbd`,
  `menu`) triggers snippet completions that expand to the full macro syntax with
  tab stops for arguments. Supports all inline macros (`image:`, `link:`, `kbd:`,
  `btn:`, `menu:`, `footnote:`, `pass:`, `stem:`, `xref:`, etc.) and block macros
  (`image::`, `audio::`, `video::`, `toc::`, `include::`) when at line start.
- **Conditional directive awareness** — `ifdef`/`ifndef` blocks are now detected
  and inactive branches are grayed out based on defined document attributes.
  Uses semantic tokens with a custom "disabled" modifier and `DiagnosticTag::Unnecessary`
  for universal editor support. Conditional directive lines are highlighted as keywords.
- **Include path completion** — filesystem traversal completion for `include::`
  directives. Suggests files and directories as the user types the path, with
  AsciiDoc files prioritized. Selecting a directory re-triggers completion for
  continued path navigation.
- **Automatic link updates on file rename** — when an AsciiDoc file is renamed
  or moved in the editor, all cross-file references (xrefs, includes) across the
  workspace are automatically updated (`workspace/willRenameFiles`). Also scans
  non-open workspace files on disk for comprehensive coverage.
- **Link validation diagnostics** — flag missing images, audio, video, and
  include files with warning-level diagnostics. Resolves image paths through
  the `imagesdir` attribute when set. URLs and icon names are skipped.
- **Inlay hints** — show effective attribute values and cross-reference titles as
  ghost text inline (`textDocument/inlayHint`). Attribute references like
  `{product-name}` display their resolved value; xrefs like `<<setup>>` show the
  target section title.
- **Selection range** — smart expand/shrink selection based on AST structure
  (`textDocument/selectionRange`). Progressively selects larger syntactic units:
  word → inline markup → block → section → document.
- **CodeLens** — word/character counts, section preview, and include resolution
  status shown inline above blocks via `textDocument/codeLens`.
- **Section level validation warnings** — warn about skipped heading levels
  (e.g., jumping from `==` to `====`) via WARNING diagnostics. Converts parser
  `NestedSectionLevelMismatch` errors and walks the AST for top-level section
  level skips.
- **Document formatting** (`textDocument/formatting`, `textDocument/rangeFormatting`) — normalize
  whitespace for clean diffs: trim trailing whitespace, collapse multiple blank lines to one,
  ensure final newline, insert blank lines between adjacent top-level blocks. Verbatim blocks
  (listing, literal, passthrough, comment, verse, stem) are protected from formatting changes.
  Falls back to text-based delimiter detection when the AST is unavailable (parse errors).
- **Code actions** (`textDocument/codeAction`) — quick-fixes, refactorings, and source actions:
  - Quick-fix: create missing anchor for unresolved cross-references.
  - Wrap in block: wrap selected text in sidebar, example, listing, literal, open, comment,
    passthrough, or quote block delimiters.
  - Generate TOC: insert `:toc:` attribute in document header.
- **Workspace symbols** (`workspace/symbol`) — search sections, anchors, discrete headers, block
  titles, and document attributes across all project files. Scans workspace roots for `.adoc`,
  `.asciidoc`, and `.asc` files on initialization; open documents use live ASTs while closed files
  use cached symbols.

  ![Workspace symbols in Emacs](images/workspace-symbols-emacs.png)
- **Cross-file reference support** — workspace-wide anchor indexing across all open documents.
  - Go-to-definition navigates between files via `xref:file.adoc#anchor[text]`.
  - Hover shows cross-file target information (file name, anchor status).
  - Find references discovers xrefs across all open documents.
  - Completion suggests anchors from other open files with `file.adoc#anchor` insertion.
  - Rename updates anchor IDs and all xrefs across all open files.
  - Diagnostics emit info-level notes for cross-file xrefs instead of false warnings.
- **Include directive links** — `include::file.adoc[]` directives appear as clickable document
  links in the editor.
- **Relative path resolution** — relative paths in link macros and images are now resolved
  against the document's directory and appear as clickable links.

### Fixed

- **Cross-file xref go-to-definition** — fallback to global anchor index when direct file+anchor
  lookup fails, mirroring the existing pattern for local xrefs.
- **Cross-file xref to unopened files** — read and parse target files from disk when they aren't
  open in the editor, so go-to-definition works without opening the target file first.
- **Cross-file xref find-references** — include anchor definition from on-disk files when the
  target document isn't open, so find-references shows the definition location.
- **Cross-file xref diagnostics** — suppress info diagnostic for cross-file xrefs when the target
  anchor is found in the workspace-wide index.

### Changed

- Switched from `tower-lsp` to `tower-lsp-server` crate (community-maintained successor)


## [0.1.0] - 2025-12-28

Initial release of acdc-lsp, a Language Server Protocol implementation for AsciiDoc.

### Added

- Go-to-definition support
- Hover information
- Completion suggestions
- Diagnostics
- Semantic tokens

[Unreleased]: https://github.com/nlopes/acdc/compare/acdc-lsp-v0.4.3...HEAD
[0.4.3]: https://github.com/nlopes/acdc/compare/acdc-lsp-v0.4.2...acdc-lsp-v0.4.3
[0.4.2]: https://github.com/nlopes/acdc/compare/acdc-lsp-v0.4.1...acdc-lsp-v0.4.2
[0.4.1]: https://github.com/nlopes/acdc/compare/acdc-lsp-v0.4.0...acdc-lsp-v0.4.1
[0.4.0]: https://github.com/nlopes/acdc/compare/acdc-lsp-v0.3.0...acdc-lsp-v0.4.0
[0.3.0]: https://github.com/nlopes/acdc/compare/acdc-lsp-v0.2.0...acdc-lsp-v0.3.0
[0.2.0]: https://github.com/nlopes/acdc/compare/acdc-lsp-v0.1.0...acdc-lsp-v0.2.0
[0.1.0]: https://github.com/nlopes/acdc/releases/tag/acdc-lsp-v0.1.0
