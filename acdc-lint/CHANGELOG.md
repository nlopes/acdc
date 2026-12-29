# Changelog

All notable changes to `acdc-lint` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Changed

- Building this crate from source requires Rust 1.99 or later.

- In Draft mode, `attribute-name-not-normalized` reports the name the entry
  sets. A line such as `:.name: value` is ordinary text and produces no warning.

## [0.3.0] - 2026-12-12

### Added

- Lint callers can set the parser's inline and block nesting limits with
  `LintOptions::with_nesting_limits`.

## [0.2.0] - 2026-11-28

### Added

- Three `document-structure` lints warn by default about attribute entries.
  `attribute-name-not-normalized` reports names such as `:TOC:`.
  `header-only-attribute` reports header-only attributes in the body.
  `unset-attribute-value` reports text after an unset, such as `:!toc: left`.
- `--compatibility-mode asciidoctor|draft` selects the parsing rules. The
  default is `asciidoctor`.

### Fixed

- `one-sentence-per-line` now checks a shared description-list definition
  once.
- Image checks now read the parsed alt text.
- `counter-syntax` and `attribute-url-prefix` report fewer false positives.

## [0.1.0] - 2026-10-10

### Added

- `acdc lint` checks documents against AsciiDoc recommended practices. The
  groups are `recommended-practices`, `document-structure`, `source-format`,
  `semantic-asciidoc` and `resources`. Stricter header checks are opt-in by
  lint name.
- Lints cover parser warnings, tables, headings, block spacing, whitespace,
  lists, images and Markdown syntax.
- The opt-in `section-title-capitalization-monospace` lint reports titles
  that start with lowercase monospace text. `section-title-capitalization`
  skips titles that start with monospace text.
- Lint level overrides can target locations: `lint@line`, `lint@start-end`,
  `lint@line:column` or `lint@start-line:start-column-end-line:end-column`.
  Separate several scopes with commas. A scope that no longer matches reports
  a warning.
- `--max-total-include-bytes` limits include text per parse. The default is
  64 MiB.
- Attribute lints check only accepted text values.
- `one-sentence-per-line` handles description lists, inline formatting and
  colon-terminated lead-ins.
- Image checks use the `imagesdir` value at each image's position.
- `delimited-block-minimal-delimiter` and `excessive-blank-lines` avoid false
  positives from block content.
