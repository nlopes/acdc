# Changelog

## [Unreleased]

### Changed

- Building this crate from source requires Rust 1.99 or later.

### Fixed

- The site keeps its navigation and content security policy when Safe mode
  confines docinfo to the page directory.

- The Git integration tests now cover non-UTF-8 repository paths on macOS as
  well as Linux. Both platforms check the displayed filename and the warning
  for a skipped SDR.
