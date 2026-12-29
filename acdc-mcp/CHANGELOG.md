# Changelog

All notable changes to `acdc-mcp` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Startup attributes accept the `@` modifier, as in `acdc convert`.
  `-a name=value@`, `-a name@=value` and `-a !name=@` let documents change the
  value. `-a !name` unsets an attribute, like `-a name!`.

### Changed

- Building this crate from source requires Rust 1.99 or later.

- `-a name=value@` no longer keeps the trailing `@`. Use `-a name@=value@` to
  keep it. Documents can change that value.
- Syntax error messages give the position once.

### Fixed

- Request attributes override a soft startup `backend` or `basebackend`,
  including when a request changes the case of the name or unsets it.

## [0.2.3] - 2026-12-12

### Changed

- Inline markup nested more than 8 levels deep stays as text, with a warning.
  Blocks nested more than 12 levels deep cause a parse error at their location.

### Fixed

- An anchor at the end of a heading, such as `== Title [[id]]`, sets the
  heading's ID. Discrete headings get generated IDs. References by ID or by
  title reach them, as in Asciidoctor.
- With `sectids` unset, headings without an explicit ID have no ID, as in
  Asciidoctor.
- Unpaired backticks no longer make a tool call fail in blocks that
  substitute attributes before quotes.
- Roles split only on spaces, tabs and line breaks, as in Asciidoctor.

## [0.2.2] - 2026-11-29

### Changed

- Linux binaries need glibc 2.28 or later, instead of 2.35. They now run on
  RHEL 8 and 9, Debian 10 and 11, and Ubuntu 20.04.

## [0.2.1] - 2026-11-28

### Fixed

- A panic in a tool call no longer stops the server. The call returns an error
  instead.
- Windows binaries no longer need the Visual C++ Redistributable.

## [0.2.0] - 2026-11-28

### Breaking changes

- The `pre-spec-subs` and `setext` Cargo features are removed. Remove them from
  your feature lists. The compatibility mode now selects the language rules,
  and block `subs=` works in every build. Every build recognizes underlined
  (setext) headings in Asciidoctor mode, the default.

### Added

- Releases ship prebuilt `acdc-mcp` binaries for Linux and macOS (x86_64 and
  aarch64) and Windows (x86_64).
- `--compatibility-mode asciidoctor|draft` selects the language rules for all
  document tools. The default is `asciidoctor`. Continuation cursors can't be
  reused after a mode change.

### Changed

- `adoc_find` and fuzzy title lookup now use case-insensitive Unicode fuzzy
  matching. Every space-separated term must match.
- Metadata-only search matches now return the document with the `@document`
  selector.
- AsciiDoc responses keep character references as written. Plain-text
  responses show the character.

### Fixed

- `adoc_links` now finds `link=` targets on inline images and icons, and links
  in captions, alt text and labels. It reports each link once.
- Paragraphs and thematic breaks with an ID now appear in the tree. You can
  select them by ID or alias.
- Description-list excerpts now keep every term that shares a definition.
- Rendered text now includes formatted image alt text and UI labels.

## [0.1.0] - 2026-10-25

- Initial release

[Unreleased]: https://github.com/nlopes/acdc/compare/acdc-mcp-v0.2.2...HEAD
[0.2.2]: https://github.com/nlopes/acdc/compare/acdc-mcp-v0.2.1...acdc-mcp-v0.2.2
[0.2.1]: https://github.com/nlopes/acdc/compare/acdc-mcp-v0.2.0...acdc-mcp-v0.2.1
[0.2.0]: https://github.com/nlopes/acdc/releases/tag/acdc-mcp-v0.2.0
[0.1.0]: https://github.com/nlopes/acdc/releases/tag/acdc-mcp-v0.1.0
