# Changelog

All notable changes to `acdc-pdf-typst` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Changed

- Building this crate from source requires Rust 1.99 or later.

- PDF articles with inline code can take less CPU time to
  convert. Paragraphs with the `text-justify` role keep automatic
  hyphenation.

- Documents with unhighlighted code use less memory and render faster.
  Inline code can skip highlighting even when a listing on the same
  page uses it. Highlighted listings keep the same colors.

- Generating Typst source for long runs of ordinary text takes less time.
  Control characters are still escaped in string literals.

- Generated documents omit unused styles and helpers, including rules
  for absent heading levels, list markers and listings. Callers writing their
  own Typst can still request the complete preamble.

- Pages with just a centered page number in the footer take less work to
  lay out. Watermarks, timestamps and other page number positions keep
  their existing layout.

## [0.2.0] - 2026-11-28

### Fixed

- Italic text in custom captions stays italic under an italic caption theme,
  as in Asciidoctor PDF.

## [0.1.0] - 2026-10-10

### Added

- Initial Typst writer for PDF output, with color emoji in any theme.
- PDF output supports A3, A4, A5, Executive, Legal, Letter, Tabloid and custom
  page sizes.
- PDF metadata can include title, author, description and keywords.
- Block images can be links with themed captions.
- Headers, footers, block margins, captions and abstracts use theme styles.
  Page headers start after the first numbered page.
- Admonitions show text labels and a vertical divider.
- Backticks and spacing acute accents don't attach to the previous letter in
  IBM Plex Serif.
