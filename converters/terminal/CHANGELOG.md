# Changelog

All notable changes to `acdc-converters-terminal` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Use `OptionsBuilder::reference_resolver` to supply literal labels and
  URLs for missing and interdocument references. Terminals with OSC 8
  support make these URLs clickable.

### Changed

- The terminal converter supports Rust 1.88. The `images` feature requires
  Rust 1.89 and `emulator` requires Rust 1.90.

- Rendering section headings and footnote numbers uses fewer temporary strings.
- Rendering source listings with no callouts allocates less temporary memory.
- Rendering tables with the default borders takes less time and memory.

- Rendering paragraphs with a mix of plain and formatted text takes less time.

### Fixed

- Terminals with Kitty graphics can display inline and block images from
  `data:` URIs. Text fallbacks and warnings omit the encoded image.
- Comment blocks (`////` and `[comment]` open blocks) alone before the first
  section no longer show a `:toc: preamble` table of contents, as in Asciidoctor.
- Blocks inside example, sidebar, open and quote blocks and admonitions fit
  the width left inside them. Nested frames close, and code rules and labels
  stay on one line.
- Text inside these blocks keeps its spaces, so code keeps its indentation.

## [0.3.0] - 2026-12-12

### Breaking changes

- With the `images` feature, block image `width` and `height` are pixels, as
  in HTML, instead of terminal cells. Images show only when the caller turns
  them on, usually after `Capabilities::detect_kitty_graphics()`. Other terminals show
  alternative text instead of block-character, iTerm or sixel images.

### Added

- With the `images` feature, terminals that support the kitty graphics
  protocol, such as kitty, Ghostty and Rex, show block and inline images,
  including SVG. `Capabilities::detect_kitty_graphics()` recognizes them from
  `TERM`, `TERM_PROGRAM` or `KITTY_WINDOW_ID` without reading the terminal. It
  says no inside tmux, screen and Zellij, in WezTerm, Konsole and Warp, which
  can't draw these images, and on Windows. Images scroll with the text, sit inside paragraphs, pass through `less`, and
  keep their `link` as a terminal hyperlink. Remote images need the `network`
  feature and the `allow-uri-read` attribute. Local images follow safe mode,
  as in HTML. Other terminals, tmux, screen and Zellij, and output written to
  a file show the alternative text.
- Links are clickable in Rex, and in Ghostty and kitty when `TERM` is
  generic, such as `xterm-256color`.
- `highlight-style` chooses the code theme, as in HTML. A light and dark pair,
  such as `github-light,github-dark`, uses the side for the terminal's background.
- `render_listing_content_to_ansi()` renders a listing's content to ANSI with
  its block attributes, a light or dark background and an optional
  `highlight-style`, without a converter. The existing ANSI listing helpers
  still accept owned document attributes.
- Extension-generated caption and title links keep their formatting and follow
  final captions and renamed targets.

### Changed

- Code uses `github-light` or `github-dark` by default, as in HTML, instead of
  the Solarized themes. `$` and `#` prompts take the theme's command color.
- With the `highlighting` feature, `console` and `terminal` blocks with many
  prompts render faster.

### Fixed

- References by title to discrete headings, such as `<<Heading Title>>`, now
  show the heading title instead of `[Heading Title]`.
- Console previews no longer color program output as if it were a command.
- With the `highlighting` feature, `console` and `terminal` blocks color commands and their
  backslash continuations, including lines annotated with callouts. Output
  after a literal backslash stays plain. A line over 16 KiB anywhere in the
  block disables highlighting for the whole block and emits a warning.
- With the `highlighting` feature, a `#` root prompt gets the `$` prompt color, not the comment color.
- Highlighted text with an `underline` or `line-through` role is underlined or
  struck through even with other roles, such as `[red underline]#text#`.

## [0.2.0] - 2026-11-28

### Changed

- Nested ordered lists without a style use `a.`, `i.`, `A.` and `I.` by
  level. Ordered and callout list markers align to the widest one.
- Lines selected with `highlight=` keep their background under syntax colors.
- Source blocks with a line over 16 KiB show without highlighting, with a
  warning.

### Fixed

- Lists, tables, footnotes and body attributes now match Asciidoctor more
  closely.
- Passthroughs, `subs=` and character references now give the same text as
  Asciidoctor. Block `subs=` works in every build.
- Cross-references, section titles and captions now keep their formatting.
- Index terms now sort by their shown labels.
- Blocks attached to a list item now line up with the item text.
- A colored inline span, such as monospace, now restores the color around it.
- In Draft mode, buttons show without the `experimental` attribute.

## [0.1.0] - 2026-10-10

### Added

- Typography shows as Unicode: dashes, arrows, ellipses, symbols, curved
  quotes, superscript and subscript.
- Output fits the terminal width, up to 120 columns. Example, sidebar, open
  and admonition blocks are drawn as boxes, and text wraps inside them.
- Document headers, tables of contents and section numbering work, including
  `sectnums`, `partnums` and appendices.
- Lists use their explicit marker style and `start` value.
- Tables support `colspan`, `rowspan`, column alignment and styles, set widths
  and `%autowidth`.
- Source blocks get syntax colors, line numbers and highlighted lines.
- Figures, tables, examples, listings and source blocks show numbered captions.
- Images show their alt text. Audio and video show as labeled links.
- Links are clickable (OSC 8) and use `hide-uri-scheme`.
- Cross-references resolve by ID or title, and use `xrefstyle` and `reftext`.
- `[index]` sections list the index terms, with `see` and `see-also` entries.
- Recoverable problems show as warnings.
- HTML `[terminal%replay]` blocks play asciicast v2 and v3 recordings.

### Changed

- Output streams as it renders, so memory use stays flat on large documents.
  Conversion is also faster.
- `line-through` text uses terminal strike-through.
- Building with `terminal-emulator` or `html-terminal` needs Zig 0.16.0.

### Fixed

- Lists, tables, footnotes and body attributes now match Asciidoctor more
  closely.
- Passthroughs, `subs=` and character references now give the same text as
  Asciidoctor.
- Cross-references, section titles and captions now keep their formatting.
- Index terms now handle parentheses, brackets and escapes.
