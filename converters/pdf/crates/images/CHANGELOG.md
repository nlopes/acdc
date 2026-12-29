# Changelog

All notable changes to `acdc-pdf-images` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- `ValidatedImages::local_sources` can return a complete list of file
  names for a fresh lookup. It keeps at most 4 KiB and excludes URLs,
  missing files and embedded data.

- `ValidatedImages::matches_resolved` checks that each picture still
  has the same contents after resolving the same sources again. It
  detects two pictures trading places and rejects missing files.

- `resolve_for_layout` can also prepare embedded `data:` images and local
  `file://` URLs during validation, with the same permissions and limits.

- `ImageMap::finish_layout` tells renderers when another document in
  the batch could still use the pictures in their cache. For a single
  document it always returns `false`.

- `LayoutDecoder::decode_svg` lets a renderer validate self-contained
  drawings with a fixed size. If it declines a drawing or reports an
  error, the resolver uses the regular SVG validator.

- `resolve_for_layout` lets a renderer use the same decoded image for
  validation and layout. The renderer can handle local photographs and
  charts in parallel. File permissions, size limits and the order of
  warnings are unchanged.

- `ResolveConfig::with_image_batch` lets documents in a batch share
  validation of identical image data. A changed or inaccessible file
  still gets checked on every read. Use `ImageBatch::new(n)` to tell the
  renderer how many documents can run at once. This can save CPU time
  when the documents have different illustrations.

- `ImageMap::for_layout` lets a converter request early decoding of PNGs
  used in the document. `layout_pngs` lists the candidates and their sizes.

- `ResolveConfig::with_validated_images` lets preview clients reuse checks
  for unchanged images. Source permissions and size limits still apply
  to each request. `ValidatedImages::has_sources` includes failed
  requests, so a client can tell when to retry a missing file.

### Changed

- Building this crate from source requires Rust 1.99 or later.

- When a photograph or chart changes, the next PDF preview can display
  the new picture sooner. The resolver still checks file access and
  size limits on every request.

- Checking PNGs for PDF output uses less memory. The 256 MiB limit on
  decoded image size still applies, including transparency and expanded
  palette colors.

- Resolving different sources with identical image data takes less time.
  Each source still counts toward the source and byte limits.

## [0.2.0] - 2026-11-28

### Added

- Remote images load two at a time by default. `--image-concurrency N` changes
  the number, and 1 loads them one at a time.

### Changed

- Image loading is limited to 1,024 distinct sources and 100 MiB of image
  data. Failed attempts count as sources. Asciidoctor PDF has no such limits.

### Fixed

- A remote image that times out during download now reports a timeout.
- Padded base64 data at exactly the byte limit is now accepted.

## [0.1.0] - 2026-10-10

### Added

- PDF output loads local, remote, `file://` and `data:` images.
  Percent-encoded local image paths, such as `%20`, also load.
