# Changelog

All notable changes to `acdc-converters-html` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- A site can supply published URLs and literal cross-reference text through
  `OptionsBuilder::reference_resolver` in both HTML variants. Local targets
  and explicit link text take precedence.

- Pipeline timings report renderer selection, rendering and docinfo calls.
  A renderer that delegates a block or renders its children only receives
  credit for the time it spends outside that traversal.

### Changed

- Building this crate from source requires Rust 1.99 or later.

- HTML and semantic HTML render source listings with fewer temporary allocations.

- HTML conversion is faster for documents with long runs of plain ASCII text.

- HTML and semantic HTML render prose faster, especially when it contains
  a mix of plain and formatted text.

### Fixed

- In HTML and HTML5s, `\link:a:x[*Label*]` displays the link syntax with
  Label in bold. The same applies to escaped image and icon labels.
- Ordered lists with `[start=0]` now start at zero in HTML.
- Inline and block images accept `data:` URIs without setting `data-uri`.
- In Asciidoctor mode, headings omit matching closing markers. Links to
  anchors just before those markers now reach the heading.
- A trailing anchor in `= Guide [[top]]` now puts `id="top"` on the body
  and leaves the title clean, as in Asciidoctor.
- Auxiliary anchors in headings still work as URL fragments. As in
  Asciidoctor, `<<alt>>` displays `[alt]` for `== [[alt,Extra]]Title`.
- In Safe and Server modes, acdc warns and skips docinfo files outside the
  base directory. Asciidoctor instead adjusts the path to look for files
  inside the base directory.
- Invalid inline anchor IDs now render as escaped literal text, as in Asciidoctor.
- Comment blocks (`////` and `[comment]` open blocks) alone before the first
  section no longer open an empty preamble, as in Asciidoctor. A
  `:toc: preamble` table of contents then doesn't show.

## [0.3.0] - 2026-12-12

### Breaking changes

- Terminal previews and replay moved to the `acdc-extensions-terminal`
  extension. The `terminal` feature no longer renders them by itself: attach
  `terminal_extension()` to the pipeline, or pass it to
  `convert_to_writer_with_extensions()`. To render a section or block range
  with terminal previews and replay, call the subtree methods on
  `pipeline.converter()`. Without the extension, `[terminal]` blocks and
  `:acdc-terminal:` source blocks render as ordinary listings, and `:csp:` no
  longer allows the replay player script. The syntax, markup, safe-mode
  fallback and warnings are unchanged.
- `Error` no longer has `Terminal`, `TerminalGrid` and `TerminalReplay`
  variants. Terminal rendering failures return `Error::Extension`.

### Added

- A renderer can replace a block and keep its body attribute assignments in
  effect for later blocks and the footer. Footnote definitions appear only
  when the rendered content links to them, including inside AsciiDoc cells.

- `sectanchors` adds an empty `<a class="anchor">` self-link to each section
  heading, as in Asciidoctor. `sectanchors=after` puts it after the title.
  `html5s` always puts it first, with `aria-hidden`.
- `highlight-style` takes a light and a dark theme, such as
  `github-light,github-dark`. With `:dark-mode: auto`, code blocks follow the
  reader's color scheme, including highlighted lines. Asciidoctor has no
  equivalent.
- Inline styles switch with CSS `light-dark()`. Class CSS, also in
  `acdc-highlight.css`, uses `prefers-color-scheme`.
- Light pages use only the pair's light theme, and `:dark-mode:` pages only
  its dark theme.
- Class output code blocks have the `syntax-code` class for a theme pair too.
- `:dark-mode: auto` makes standalone pages follow the reader's color scheme.
  Asciidoctor has no equivalent. Plain `:dark-mode:` still means always dark.
- With `auto`, the built-in stylesheet adds the dark colors for readers who
  prefer dark. Layout and print output don't change.
- With `auto`, code uses `github-light,github-dark` unless `highlight-style`
  is set. Terminal previews follow the scheme too.
- With `auto` and `:linkcss:`, the page links `asciidoctor-auto-mode.css`, or
  `html5s-auto-mode.css` for the semantic backend.
- With `auto`, callout markers in code match the code block. So does the
  highlighted-line fallback for themes without one.
- Printed pages keep light code and terminal previews, whatever the reader
  prefers.
- `Converter::convert_subtree_to_writer` and `convert_subtree_to_string`
  render one section, or a range of the document's top-level blocks, as
  embedded HTML, for splitting a document into pages. The part renders as it
  does in the whole document: section and caption numbers, attribute entries
  earlier in the body and cross-reference links stay the same. Footnotes keep their numbers, and the part ends with
  only the definitions it links to. Asciidoctor has no equivalent, and
  asciidoctor-multipage doesn't support footnotes. With `:acdc-index:`, index
  anchors and an index section's catalog only cover the part.
- Extensions can add block renderers and docinfo fragments for both variants.
  Block renderers can decorate or replace any block they declare, including
  sections and compound blocks such as admonitions and sidebars, and see body
  attribute changes in source order. Nested blocks go through the renderers
  again. Without a declaration, renderers get paragraphs, listings and literal
  blocks. Docinfo fragments go at the end of the head, the start of the
  body and after the footer, in full documents only. Selected renderers add
  their CSP script hashes. A failing renderer stops the
  conversion with an extension error.
- Applications can activate extensions together with HTML-specific render
  options. `Converter::convert_to_writer_with_extensions()` expands the
  selected inline macros.
- Extension-generated caption and title links keep their formatting and follow
  final captions and renamed targets.

### Changed

- `:source-highlighter: none` now disables syntax highlighting, just like
  `:source-highlighter!:`. An empty value still enables giallo. Where
  Asciidoctor selects a highlighter by name, acdc uses giallo and warns
  once per document if you request another highlighter.

- Rendering source listings uses less temporary memory when indentation and
  callout guards need no changes.
- With `:highlight-css: class`, highlighted lines (`highlight=`) use the
  `syntax-hl` class. The generated CSS sets their background, not an inline
  style. Regenerate the CSS with the HTML.
- Source blocks in terminal previews use `highlight-style`, and default to
  `github-light` or `github-dark`, like the page's code.
- Roles on formatted text are written to `class` with single spaces, so
  `[one  two]#text#` renders `class="one two"`. Asciidoctor copies the role
  text as written. Both apply the same classes.

### Fixed

- Standalone HTML escapes document-defined `max-width`, `lang` and `webfonts`.
  Unlike Asciidoctor, acdc also escapes double quotes in document values used
  in quoted HTML attributes. This also applies to the syntax stylesheet link
  and source language labels. Document-defined signifiers in the table of
  contents appear as text. CLI and API settings retain their raw values.
  Head settings preserve character references prepared with `pass:[]`, including
  query parameters in font and stylesheet links. TOC part, chapter and appendix
  labels honor the substitution order in their definitions. A source block with
  `[source,{source-language}]` preserves character references such as `c&#43;&#43;`
  in its language label.
- In safe, server, and secure modes, custom stylesheet reads stay inside the
  document base directory. Linked stylesheets, including syntax highlighting
  CSS, are written under the HTML output directory. Paths that leave either
  directory produce a warning. In secure mode, acdc can still write linked
  CSS inside the output directory. Asciidoctor skips stylesheet writes in that mode.
- With `linkcss`, a URL in `stylesdir` links to the remote stylesheet and
  skips local CSS copies. If a custom stylesheet is already installed in the
  output directory, an implicit `copycss` succeeds without a source copy.
  Regenerating an existing stylesheet in safe, server, or secure mode
  preserves its Unix read, write, and execute permissions.

- Both HTML variants emit an anchor before a passthrough block that has an ID.
  Asciidoctor emits only the raw block content.
- Links in a generated cross-reference label retain their text and formatting.
  The entire label links to the captured block.

- When a block renderer declines or delegates, a failure in the built-in
  renderer retains its HTML error type, including I/O errors.

- With `relfilesuffix`, `xref:guide.asciidoc#part[]` keeps the external
  filename and `<<guide.asciidoc#part>>` applies the configured suffix,
  as in Asciidoctor.
- With `sectids` unset, headings without an explicit ID have no `id`
  attribute, and their TOC links point to `#`, as in Asciidoctor. References
  to them stay unresolved.
- References to a discrete heading's generated ID now resolve. Discrete
  heading IDs use `idprefix` and `idseparator`, and duplicates get number
  suffixes, as in Asciidoctor.
- References by title, such as `<<Heading Title>>`, now link to discrete
  headings, as in Asciidoctor.
- A role joined to `big` or `small` by a no-break or other Unicode space no
  longer warns that the role is deprecated.
- Console previews no longer color program output as if it were a command.
- In console previews, a `#` root prompt gets the `$` prompt color, not the comment color.
- With `source-highlighter=giallo`, `console` and `terminal` blocks color only commands
  after `$ ` or `# ` prompts, and their continuation lines. A trailing callout
  preserves a continuation, and a literal backslash ends the command. Prompts
  and program output use the default text color. Asciidoctor with Rouge gives
  prompts and output the `gp` and `go` classes. Rouge also accepts prompts
  such as `user@host:~$` and treats continuation lines as output.
- With `:acdc-index:`, index terms in button, keyboard and menu labels,
  admonition captions, image and icon alt text, and bibliography labels link
  back to their section in the index. They used to get the label for terms
  outside any section.
- Standalone output reports each `docinfo` and `docinfosubs` warning once.
  Button, keyboard and menu macros, custom admonition captions and index terms
  used to repeat them.
- Reusing a converter keeps index anchors and catalog links stable, and
  restarts numbering for each conversion.

## [0.2.0] - 2026-11-28

### Breaking changes

- Highlighting reads only `highlight-style` and `highlight-css`. Use them
  instead of `syntect-style` and `syntect-css`, with giallo theme names.
- The `pre-spec-subs` Cargo feature is removed. Remove it from your feature
  lists. Block `subs=` settings apply in every build.

### Added

- `[%interactive]` checklists have clickable checkboxes.
- Output applies `noheader`, `nofooter` and `nofootnotes`. Standalone output
  applies `eqnums`.
- SVG images support `opts=inline` and `opts=interactive`. `data-uri` embeds
  images.
- Links apply `opts=nofollow` and `opts=noopener`. `window=_blank` adds
  `noopener`.
- File cross-references use `relfileprefix` and `relfilesuffix`.
- `toc::[role=...]` sets the TOC class.

### Changed

- Highlighting uses giallo instead of syntect. The default theme is
  `github-light`, or `github-dark` with `:dark-mode:`. Unknown themes show a
  warning and use the default.
- Source blocks with a line over 16 KiB skip highlighting, with a warning.
- With `:highlight-css: class`, regenerate the HTML and CSS together when you
  change themes.
- Large tables of contents render faster.

### Fixed

- `[qanda]` lists show as numbered questions with answers, as in Asciidoctor.
- Substitutions, passthroughs, character references and typography now match
  Asciidoctor more closely, also in highlighted code.
- Cross-references, links, sections, headers, titles and quotes now match
  Asciidoctor more closely.
- Lists, callouts, tables, footnotes, index terms, media and `html5s` output
  now match Asciidoctor more closely.
- Remote `data-uri` images need the `network` feature and `allow-uri-read`.
  Image reads have a 20 MiB limit and a 10-second HTTP timeout.
- IDs, roles and titles can no longer inject HTML.
- The live editor builds for browser WASM again.

## [0.1.0] - 2026-10-10

### Added

- `--backend html5s` writes semantic HTML5 with its own stylesheets, like
  [asciidoctor-html5s](https://github.com/jirutka/asciidoctor-html5s). It
  supports `html5s-force-stem-type`, `html5s-image-default-link` and
  `html5s-image-self-link-label`. ([#329])
- `:source-highlighter:` turns on syntect highlighting (`highlighting`
  feature). `:highlight-style:` picks the theme. `:highlight-css: class` uses
  CSS classes, written to `acdc-highlight.css` with `:linkcss:`.
- `:dark-mode:` applies a dark color scheme. Standalone output supports a
  `:csp:` Content Security Policy, `:docinfo:` and Asciidoctor's stylesheet
  attributes, such as `:linkcss:`.
- `:sectnums:`, `:sectnumlevels:` and `:partnums:` number sections and book
  parts. `[appendix]` sections get letters. As in Asciidoctor,
  `:partnums: false` turns numbering on, so use `:partnums!:`. ([#342])
- `:acdc-terminal:` shows terminal-like source blocks, such as `console`, as
  terminal previews. `[terminal]` does this for one block.
  `:acdc-terminal-cols:` and `:acdc-terminal-rows:` set the size. This needs
  the `terminal` feature (`html-terminal` in the cli).
- `[terminal%replay]` animates raw ANSI output, which needs `cols` and `rows`.
  `format=asciicast` plays asciicast v2 and v3 recordings.
  `replay-idle-limit-ms` and `replay-duration-ms` set the timing. In `server`
  and `secure` safe modes, previews and replays show as plain listings.
- `:acdc-index:` fills `[index]` sections with a linked index. Without it,
  they stay empty, as in Asciidoctor.
- Icon macros take `set=` or `pack=` to pick a Font Awesome family.
  `:icon-set:` or `:icon-pack:` sets the default, `fa-solid`. ([#360])
- With `:icons: font`, admonitions use Font Awesome 7 classes and the FA 7.2.0
  CDN.
- Lists support `start`, `%reversed` and marker styles. Tables support spans,
  alignment, `frame`, `grid`, `stripes` and `%autowidth`. `[%collapsible]`
  examples show as `<details>`.
- Listing and literal blocks accept `subs=` with the `pre-spec-subs` feature.
  ([#280])
- `latexmath:[]` and `asciimath:[]` work.
- Cross-references follow `xrefstyle` and signifiers such as `chapter-refsig`,
  and resolve section titles. Links use `window=` and `:hide-uri-scheme:`.
  ([#359])
- The backend name is `html5` or `html5s`, for conditionals.
- Recoverable problems and unsupported content show as warnings.

### Changed

- `highlight-style` and `highlight-css` replace `syntect-style` and
  `syntect-css`. The old names still work, with a warning. Linked
  highlighting CSS is now `acdc-highlight.css` instead of `acdc-syntect.css`.
- HTML output streams to its destination, so memory stays flat on large
  documents.

### Fixed

- Substitutions, passthroughs, character references and typography now match
  Asciidoctor more closely, also in highlighted code. ([#291], [#323])
- Cross-references, links, sections, headers, titles and quotes now match
  Asciidoctor more closely. ([#357])
- Lists, callouts, tables, footnotes, index terms, media and `html5s` output
  now match Asciidoctor more closely.
- Keyboard, button and menu macros stay literal unless `experimental` is set,
  as in Asciidoctor.

[#360]: https://github.com/nlopes/acdc/issues/360
[#357]: https://github.com/nlopes/acdc/issues/357
[#359]: https://github.com/nlopes/acdc/issues/359
[#280]: https://github.com/nlopes/acdc/issues/280
[#342]: https://github.com/nlopes/acdc/issues/342
[#291]: https://github.com/nlopes/acdc/issues/291
[#323]: https://github.com/nlopes/acdc/issues/323
[#329]: https://github.com/nlopes/acdc/issues/329
