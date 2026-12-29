# Changelog

## [Unreleased]

### Changed

- Building this crate from source requires Rust 1.99 or later.

## [0.1.0] - 2026-12-12

### Added

- Terminal previews and recorded-session replay for HTML, moved here from the
  HTML converter. Select `--extension terminal` in a CLI built with
  `html-terminal`, or register `extension()` and select it through the library
  pipeline. The syntax, dimensions, themes, captions, replay formats, safe-mode
  fallback and warnings are unchanged. Asciidoctor still renders these styles
  as plain listings or literal blocks.
- Semantic HTML previews `[terminal]` literal blocks (`....`) too, as standard
  HTML already did. The built-in renderer showed them as plain literal blocks.
- Setting or unsetting `acdc-terminal` in the body controls the source previews
  that follow. Dimensions and theme follow the attributes in effect at each
  block, and attributes set inside an AsciiDoc table cell end with the cell.
- `:csp:` allows the replay player script only when the extension is selected.
  The safe-mode fallback warns before the block writes any output.
