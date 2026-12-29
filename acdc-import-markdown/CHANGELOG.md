# Changelog

## [Unreleased]

### Added

- Import Markdown as AsciiDoc source with `import(markdown, Variant::Gfm)`
  or `import(markdown, Variant::CommonMark)`. GFM recognizes bare web and
  email addresses and retains table headers and column alignment.
  Emphasis stays outside web and email addresses. Email links keep apostrophes
  and domains such as `localhost`. Escaped address delimiters stay literal.
  Bare URLs keep interior formatting characters and escaped pipes in tables.
  Trailing character references stay outside the link. Invalid web addresses
  stay visible as text and produce a warning.
  In CommonMark mode, warnings point to the first table, task list, GitHub
  alert and footnote definition. Both modes warn when HTML needs review
  and preserve that markup as literal text, even inside `<<name>>`.
- Local links from Markdown and HTML keep their titles and can target
  headings with formatting, numbers, punctuation and Unicode combining marks.
  Links and images keep IPv6 hosts and preserve query strings and fragments
  in relative paths. Link labels keep leading single quotes, images with
  titles and code that contains commas, quotes and assignments.
  Inline code, link titles and image descriptions keep literal `::` and `;;`
  before whitespace.
  You can search imported inline code for identifiers such as `BAT_CONFIG_PATH`,
  patterns such as `[A-Z]+_X` and shell commands that use `&&`.
  Image descriptions also keep unsupported HTML.
  Local links still reach headings with underscores or names that conflict
  with generated HTML IDs.
- HTML image links and badge rows keep their destinations, descriptions,
  pixel dimensions and `target="_blank"`. Centered badge rows keep their
  alignment and line breaks.
- HTML subscript and superscript blocks keep phrases and text links together.
  A linked image can include bold, subscript and superscript lines in the same link.
  Centered logo tables keep their links and image order. If a shorter last row
  divides evenly into the table width, each logo spans an equal number of columns.
- Aligned HTML navigation paragraphs keep links, emphasis and line breaks.
  Links to headings work before and after the navigation paragraph.
- A standalone `<br>` between blocks becomes a line break.
- A complete `<div>` with plain text and no attributes becomes a paragraph.
  Formatting characters such as `*` stay literal.
- Plain-text HTML headings with `align="left"`, `align="center"` or
  `align="right"` keep their level and alignment as discrete headings.
  They leave the surrounding Markdown section hierarchy intact.
- Links to an empty HTML anchor such as `<a name="guide"></a>` now work
  when the anchor is alone before a heading or at the end of the document.
  Duplicate names and conflicting heading IDs keep the HTML literal and
  produce a warning.
- Fenced code blocks keep language labels that contain commas, such as
  `rust,no_run`, in both CommonMark and GFM imports.
- Imports preserve nested list numbering, empty parent items, paragraphs
  after code blocks, leading hard breaks and breaks after formatted text.
  A backslash after spaces or tabs still produces a hard line break.
  Strikethrough works inside bold and italic text, next to brackets and
  before links after a code block in a tight list.
  Adjacent inline formatting, literal code and callout examples stay intact.
  Quotes and apostrophes next to inline code stay literal. Formatting
  after a colon or closing brace stays intact. Escaped quote markers,
  directive and macro examples, heading underlines and table cells that
  resemble block delimiters stay literal. A directive followed by a hard
  break or inline formatting stays visible without an extra backslash.
  Line breaks become spaces in link labels, image descriptions, headings
  and footnotes. Both dialects accept LF, CRLF and CR line endings.
  Both ignore a leading UTF-8 byte order mark and replace NUL characters
  with U+FFFD, including in code blocks.
- When a list or quote would exceed the default block depth, the importer
  keeps the excess nesting as literal Markdown and issues a warning.
- GFM keeps empty checkboxes and warns when ordered task markers or nested
  footnote references must stay as text. Duplicate footnote labels produce
  a warning and use the last definition. Empty footnotes resolve on first
  use. Block content in footnotes becomes inline content with a warning.

### Changed

- Building this crate from source requires Rust 1.99 or later.
