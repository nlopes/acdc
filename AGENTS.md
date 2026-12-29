# acdc Development Workflow

## Project rules

- **Use nextest**: `cargo nextest run` for tests, `cargo test --doc` for doctests
- **Product spelling**: always write the product name as `acdc`, lowercase. Preserve other casing only in exact external quotations or case-sensitive identifiers and test inputs.
- **Language**: use American English in documentation, comments, and diagnostics. Preserve identifiers, test data, and quoted external text.
- **Worktree ownership**: inspect `git status --short` before editing. Preserve unrelated and staged work, and do not stage or commit unless the user explicitly asks.
- **Feature coverage**: use `--all-features` for standard test/build/clippy commands. When a task changes supported feature-off behavior, also run the applicable documented `--no-default-features` configuration.
- **Clippy pedantic**: `cargo clippy --all-targets --all-features -- --deny clippy::pedantic --deny clippy::todo`
- **Format before committing**: `cargo fmt --all`
- **Compact imports**: merge imports from the same crate/module into one `use` with braces, e.g. `use std::{borrow::Cow, io::Write};` — not separate `use std::borrow::Cow;` / `use std::io::Write;` lines
- **Short paths**: Import types and functions from libraries, including `std`, and use the shortest unambiguous path in scope. For example, write `use std::path::Path;` and refer to `Path` throughout the module. If names collide, import the nearest module that distinguishes them or use a descriptive alias.
- **Update changelogs** in each affected crate's `CHANGELOG.md` under `[Unreleased]`. Describe what changed for users and any attribute or option they need. Omit behavior the change already implies. Mention differences from Asciidoctor only when they affect how users write, configure, or migrate documents. Keep implementation details and test evidence in the PR.
- **Surface converter warnings structurally**: user-relevant converter warnings should use `Warning` / `Diagnostics`, not `tracing::warn!`
- **Fixture expectations**: generate new expectations without asking. Ask before regenerating or changing existing expectations. Use scoped generators and review every generated file.
- **Never use CLI for fixtures**: use the examples directly (CLI adds `last_updated` timestamps)
- **asciidoctor is reference**: compare one source using the built `acdc` CLI and the matching asciidoctor backend first. Compare observable behavior, not byte-identical output, and avoid temporary Rust harnesses. Use the `compare-asciidoc-output` agent only after a direct comparison confirms a divergence or deeper research is needed. For PDF comparisons, keep clearly named `*-acdc.pdf` and `*-asciidoctor.pdf` outputs; do not create raster previews unless the user asks.

## Review guidelines

For `/review`, `review-rust-extensively` and follow-up reviews, use
[`review-acdc`](.agents/skills/review-acdc/SKILL.md) or read its instructions
directly. Include the [parser checks](acdc-parser/AGENTS.md#reviewing-parser-changes)
when the change affects parsing. Leave the worktree unchanged unless the user
asks for fixes.

Before reporting no findings, account for each changed behavior with a concrete
input, the expected result and what you observed. Report any gaps even when
all tests pass.

## Validation workflow

- Never run Cargo commands concurrently against the same target directory.
- During implementation, run the smallest relevant package, test, or stable nextest expression, such as `-E 'test(/name/)'` rather than a generated fixture number.
- Use `--all-features` for standard validation. When changing feature-off behavior, also run the applicable documented `--no-default-features` checks.
- At a cross-crate, public-API, checklist, or commit boundary, run:

  ```console
  cargo fmt --all -- --check
  cargo nextest run --workspace --all-features
  cargo test --doc --workspace --all-features
  cargo clippy --all-targets --all-features -- --deny clippy::pedantic --deny clippy::todo
  git diff --check
  ```

- Report whether a broad command failed during compilation or after tests began.
- Do not rerun Rust checks after a documentation-only wording change when the relevant code checks have already passed.

## Workspace features

Language behavior follows `CompatibilityMode`, not Cargo features. Both modes
and explicit `subs=` settings are available in every build. The former
`pre-spec-subs` and `setext` features are removed; do not add them to commands or
dependency declarations. Setext headings are supported in Asciidoctor mode.

Cargo features select optional capabilities. Defaults below refer to the owning
crate; check the CLI manifest for backend and tool selection.

| Feature | Default | Crate | Notes |
|---------|---------|-------|-------|
| `asg` | off | parser, CLI | Checked upstream and named acdc ASG export; independent of compatibility mode |
| `tck` | off | CLI | Fixed Draft-mode TCK adapter; enables `asg` |
| `network` | off | parser, html, pdf, terminal | Remote includes and HTML/PDF/terminal image access; caller permission and safe mode still apply |
| `lists` | off | CLI | Makes native `list-of` macros available; requires explicit `--extension lists` activation |
| `highlighting` | off | html, terminal | giallo source highlighting |
| `terminal` | off | html | Makes the native terminal preview extension available as `terminal_extension()`; the cli exposes it as `html-terminal` and selects it with `--extension terminal` |
| `emulator` | off | terminal | Runs terminal output through a libghostty-vt terminal emulator and captures the rendered screen grid (static previews + session replays); the cli exposes it as `terminal-emulator` |
| `images` | off | terminal | Kitty graphics images for terminals that support the protocol, with SVG through resvg; the cli exposes it as `terminal-images` |

Converters render resolved parser semantics and apply output escaping or retained
raw-text substitutions. Do not reintroduce feature gates for language behavior.

## Debugging

When tests fail, identify the category and follow the appropriate path:

- **Fixture mismatches** → get approval before changing existing expectations, then use the `regen-fixtures` skill or the documented scoped generator.
- **Parser / grammar / preprocessor failures** → `acdc-parser/AGENTS.md`
- **Converter failures** → `converters/AGENTS.md`

## Benchmarks

`acdc-parser` has three Criterion benches. `parser_bench` (string-parse hot paths) runs
under a bare `cargo bench`. `f1_include_bench` (include / partial-include parsing) is
**disabled by default** (`bench`/`test` = false) so CI and `cargo bench`/`cargo test`
skip it — it writes temp fixtures and takes minutes. Run it on demand when touching the
include/preprocessor/remap paths: `cargo bench --bench f1_include_bench`.
`conditional_bench` is also disabled by default. Run it on demand with
`cargo bench -p acdc-parser --bench conditional_bench --all-features`.

Beware machine drift: a single before/after run on this hardware shows a uniform few-percent
shift (confirmed via a before-vs-before run) that swamps small real deltas. For trustworthy
numbers use a **paired/alternating** run (alternate the old and new binaries back-to-back
several times and compare adjacent pairs), with an untouched benchmark as a codegen-bias control.

## Versioning

All crates have **independent versions** — bump only crates that changed.

### Publish status

The only crate we publish in crates.io is `acdc-parser`. All other crates in this repository are not published.

### Releases

`acdc-cli`, `acdc-lsp`, `acdc-mcp`, and `acdc-editor-wasm` are released by pushing a `release-*` tag on a commit on `main`. `.github/workflows/release.yml` then releases each of these crates whose `<crate>-vX.Y.Z` tag doesn't exist yet. It runs the full CI and TCK on that commit while it builds, and publishes each crate's GitHub release once CI, TCK and all of that crate's builds pass. Each native crate is built for five targets with all features, and the Linux builds link against glibc 2.28 through cargo-zigbuild; the release notes come from the crate's `CHANGELOG.md`, and publishing creates the crate's tag. `acdc-parser` isn't released this way; publish it to crates.io, and cut its GitHub release, by hand.

To release, bump each crate's version, move its `[Unreleased]` entries into `## [X.Y.Z] - YYYY-MM-DD`, and push to `main`. Then tag a commit on `main` and push the tag:

```console
git tag release-YYYY-MM-DD <commit>
git push origin release-YYYY-MM-DD
```

Use `release-YYYY-MM-DD.2` and so on for a second release on the same day. A release tag that isn't on `main`, has nothing to release, or has a bumped version without a changelog section fails before anything builds. Don't push `<crate>-v*` tags by hand: a crate with a tag counts as released. A failed build or CI run publishes nothing for the crates that failed; re-run the failed jobs or push a new release tag to retry. Crates that already published are skipped.

The target and runner table, and what each archive holds, live in the `plan` job of `release.yml`. Pull requests and pushes to `main` that change `release.yml` or `.cargo/config.toml` build every crate without publishing.

### Internal crates

The converters, the `acdc-pdf-*` crates, `acdc-lint` and `acdc-execute` aren't released on their own; users get them inside the released crates. When you release, also bump every internal crate that changed and move its `[Unreleased]` entries into a version section with the release date, so each change sits under the version that shipped it. `acdc-converters-dev` is test-only and has no versions.

Users never read the internal changelogs, so the released crates carry the summary:

- Each released crate that includes converters gets an `### Output` section after its standard sections, with a `#### <backend>` heading per backend, summarizing the converters' new version sections. `acdc-cli` covers every backend, `acdc-lsp` covers HTML and PDF (preview), and `acdc-editor-wasm` covers HTML.
- A backend's breaking changes go in the released crate's own `### Breaking changes`.
- `acdc lint` and `acdc execute` changes go in the `acdc-cli` changelog's own sections.
