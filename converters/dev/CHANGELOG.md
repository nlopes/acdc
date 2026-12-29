# Changelog

## [Unreleased]

### Added

- Use `parse_fixture_in_mode` to check rendered fixtures against a specific
  AsciiDoc language mode.

- Fixtures can use `fixture-display::id[]` to test captured titles, final
  captions, renamed targets and missing targets across backends.

### Changed

- Building this crate from source requires Rust 1.99 or later.
