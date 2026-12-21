# Changelog

## [Unreleased]

### Added

- Import Markdown as AsciiDoc source with `import(markdown, Variant::CommonMark)`.
  HTML stays visible as literal text and produces a warning.
- Local links from Markdown keep their titles and can target
  headings with formatting, numbers, punctuation and Unicode combining marks.
  Links and images keep IPv6 hosts and preserve query strings and fragments
  in relative paths. Link labels keep leading single quotes, images with
  titles and code that contains commas, quotes and assignments.
  Inline code, link titles and image descriptions keep literal `::` and `;;`
  before whitespace.
  Image descriptions also keep HTML.
  Local links still reach headings with underscores or names that conflict
  with generated HTML IDs.
- Imports preserve nested list numbering, empty parent items, paragraphs
  after code blocks, leading hard breaks and breaks after formatted text.
  A backslash after spaces or tabs still produces a hard line break.
  Adjacent inline formatting, literal code and callout examples stay intact.
  Quotes and apostrophes next to inline code stay literal. Formatting
  after a colon or closing brace stays intact. Escaped quote markers,
  directive and macro examples and heading underlines stay literal.
  A directive followed by a hard break or inline formatting stays visible
  without an extra backslash.
  Line breaks become spaces in link labels, image descriptions and headings.
  The importer accepts LF, CRLF and CR line endings.
  It ignores a leading UTF-8 byte order mark and replaces NUL characters
  with U+FFFD, including in code blocks.
- When a list or quote would exceed the default block depth, the importer
  keeps the excess nesting as literal Markdown and issues a warning.
