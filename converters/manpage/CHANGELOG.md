# Changelog

All notable changes to `acdc-converters-manpage` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Use `OptionsBuilder::reference_resolver` to supply literal text for
  missing and interdocument references. Manpages still omit the URL.

### Changed

- Building this crate from source requires Rust 1.99 or later.

- Rendering paragraphs with a mix of plain and formatted text takes less time.
- Manpages with command-line options, tables, lists or code examples render
  faster and allocate fewer temporary strings.

### Fixed

- A line starting with a period in a literal or listing stays visible after
  non-ASCII text, matching Asciidoctor. Previously, a roff formatter could
  interpret it as a command.

## [0.3.0] - 2026-12-12

### Added

- Extension-generated caption and title links keep their formatting and follow
  final captions and renamed targets.

### Fixed

- `<<guide.asciidoc#setup>>` looks up the label for `guide#setup` and displays
  `[guide#setup]` when the label is missing. `xref:guide.asciidoc#setup[]`
  keeps the full filename, as in Asciidoctor.
- References by title to discrete headings, such as `<<Heading Title>>`, now
  show the heading title instead of `[Heading Title]`.
- Inline and link roles split only on spaces, tabs and line breaks. Words
  joined by a no-break or other Unicode space no longer add italic, bold, size
  or `[deleted: ...]` styling.
- An index term in a level-1 section title is listed once in the index. A
  reference to that section, which reads as the upper-case heading, used to
  add an upper-case copy of the term.

## [0.2.0] - 2026-11-28

### Breaking changes

- Dates now come from `docdate`, not `revdate`, as in Asciidoctor. Set
  `docdate` to pin the printed date. Default dates use `SOURCE_DATE_EPOCH` and
  source file timestamps. `reproducible` and `-a docdate!` leave the date out.
  Asciidoctor restores the default date for `-a docdate!`.

### Changed

- Block `subs=` works in every build.
- Named character references, such as `&copy;`, show as characters.
  Asciidoctor's manpage output leaves most of them as text.
- Nested ordered lists default to `a.`, `i.`, `A.` and `I.` by level.
  Asciidoctor's manpage backend uses `1.` at every level.

### Fixed

- Headers, sections, lists, tables, quotes, captions, media, substitutions and
  spacing now match Asciidoctor more closely.
- `xref:guide.adoc[]` now uses the local `guide` label when one exists, as in
  Asciidoctor.
- A literal `NAME` heading no longer warns when `manname-title` is custom or
  empty.
- Wide list markers such as `viii.` stay on the item's line. Attached content
  starts at the item text, as in Asciidoctor.
- Footnotes in AsciiDoc table cells now show, separate from the NOTES section.
- Index terms now sort by shown labels.
- The `Generator` comment now shows the acdc version, not the converter's own.

## [0.1.0] - 2026-10-10

### Added

- Manpages have NOTES and AUTHOR(S) sections, except in embedded output.
- `man source`, `man manual`, `man-source` and `man-manual` are aliases for
  `mansource` and `manmanual`.
- Conversion sets the `manpage` backend, `man` file type and `.man` suffix
  attributes.
- The printed date comes from `revdate`, or the source file's modification
  date.
- Convention problems and unsupported content show as warnings.
- Sections support `%notitle`. Level 3 and deeper show as bold headings.
- Lists support checklists, `start`, `%reversed` and list styles. Asciidoctor's
  manpage backend uses decimal markers for alphabetic and Roman styles.
- Tables support frame, grid, widths, alignment and spans. Stripes, floats and
  right alignment fall back with a warning.
- Quote and verse blocks show their attribution. `[listing]` and `[source]`
  paragraphs are preformatted.
- Verbatim blocks show callouts as bold `(N)` labels, removing comment prefixes
  or a custom `line-comment`.
- Links use the `.URL` and `.MTO` macros, and apply `hide-uri-scheme`.
- Typography and built-in text roles use roff escapes or fallbacks. Inexact
  roles show a warning.
- Images, icons, audio and video show alt text or links.
- Cross-references use reference text, `xrefstyle` and the `section-refsig`,
  `chapter-refsig`, `appendix-refsig` and `part-refsig` attributes.
- An `[index]` section lists the earlier index terms. This is an acdc extension.
- Bibliography entries show their labels, unlike Asciidoctor's manpage backend.

### Changed

- Output matches Asciidoctor much more closely. Paragraphs use `.sp`,
  monospace uses Courier (`\f(CR`), and level 2 headings keep their case.
- Output streams, keeping memory flat on large documents.
- The `embedded` attribute is set only for embedded output.

### Fixed

- Headers, sections, lists, tables, quotes, substitutions and spacing now match
  Asciidoctor more closely.
- Nested formatting now restores the outer font. Asciidoctor's manpage output
  doesn't.
- Links, `mailto:` queries and macro escapes now match Asciidoctor more closely.
  Nested links no longer make groff abort.
- Index terms now handle parentheses and brackets.
