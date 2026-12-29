# Changelog

All notable changes to `acdc-pdf-theme` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Breaking changes

- Native acdc themes reject quoted numbers and booleans. Write
  `body_size_pt: 12`, not `body_size_pt: "12"`. Asciidoctor PDF themes don't
  change.

### Changed

- Building this crate from source requires Rust 1.99 or later.

## [0.2.1] - 2026-11-28

### Changed

- The bundled emoji font is the vector-only build of Noto Color Emoji 2.051.
  Binaries with the PDF converter are about 20 MB smaller. PDF output doesn't
  change.

## [0.2.0] - 2026-11-28

### Added

- Themes can set page dimensions, margins and orientation under `page`.
- `--emit-theme-config` writes every resolved theme setting as acdc YAML.
- `--theme-format asciidoctor` converts Asciidoctor PDF 2.3.15 themes. Warnings
  name each unsupported setting. External parent themes and font catalogs
  aren't loaded.

## [0.1.0] - 2026-10-10

### Added

- Initial PDF theme support.
- Bundled fonts add bold italic text, italic code and symbols such as `⇒`. CJK
  fonts need `--font-dir`.
- Themes can style page headers and footers, code block sizes, index columns,
  tables, block margins, captions and book page breaks.
- `page_numbering_start_at` sets where Arabic page numbers start. Earlier pages
  use lower-Roman numbers.
