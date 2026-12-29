# Parser developer guide

## Architecture

- **PEG grammar** in `src/grammar/document/peg.rs`, `src/grammar/inlines/peg.rs`,
  and `src/grammar/inline_preprocessor/peg.rs`.
  Keep helpers used by one grammar in named sibling modules, such as
  `document/lists.rs` or `inlines/links.rs`. Keep shared helpers at the
  `src/grammar/` level. Put grammar tests in sibling `tests.rs` modules.
- Keep each `peg::parser!` declaration in a dedicated `peg.rs` child module.
  Put auxiliary functions, types, and tests outside that file. This also applies
  to the preprocessor grammars.
- **Two-pass inline markup** processing (see SDR-5 in `../ARCHITECTURE.adoc`)
  - Phase 1: Inline preprocessor — extracts passthroughs, expands attribute references
  - Phase 2: Inline parser — parses expanded text into inline node tree
- **Preprocessor** (`src/preprocessor/`) handles includes, conditionals, and document attributes before parsing.
- `ParseResult` owns the parsed document and its backing text. Public callers borrow through `document()`.

## Reviewing parser changes

Run the applicable checks in both modes. Compare Asciidoctor mode with the
matching Asciidoctor backend. Expect the same behavior in Draft unless the
AsciiDoc draft or an accepted SDR specifies a difference.

- **Grammar boundaries.** Vary both neighbors of the changed rule. Follow
  rejected input into the next rule and check the rendered result. For headers,
  test both author and revision positions with comments, attribute entries and
  blank lines (SDR-12). Try an entry before a section and `[]` before a blank
  line. Check header attributes, the first body block, list separators and TOC.
- **Reader paths.** In Asciidoctor mode, compare ordinary input with the
  same input followed by an inactive conditional to force the reader. Check
  which paths ran. Compare root and included text when the scanner treats
  them differently. For headings, check section levels after `:leveloffset:`
  with ATX and Setext titles. In tests, use `assert_streamed_parity` in
  `tests/extensions/parity.rs` and assert the expected result separately.
- **Directives.** Exercise expanded, retained, escaped and failed directives at
  the changed boundary. Check the emitted text, the branch the next conditional
  selects and the final attributes. In Asciidoctor mode the reader must observe
  each emitted header line once in its final form. Draft keeps directive state
  separate from document attributes.
- **Diagnostics.** Trigger the same warning on plain text, inline conditional
  content and include fallbacks. For missing references, set
  `attribute-missing=warn`. Use a file when stdin omits locations. Check the
  kind, count, original file, line and column range. Generated text must not
  repeat a warning.

## Block substitutions

Both compatibility modes honor explicit `subs=` settings in every build. Draft
supports these controls as an acdc extension. Resolve groups and modifiers with
`SubstitutionSpec::resolve()`; keep structural decisions in the resolved plan.

The former `pre-spec-subs` and `setext` features are removed.
Do not add language control flow or test skips behind Cargo features. Use mode
fixtures for language differences. Supported settings do not warn. Unsupported entries use
`WarningKind::ContentRecovery` and preserve source; supported entries still apply.
STEM supports attribute expansion and output escaping, not formatted formulas.

Converter substitution and fixture rules live in `converters/AGENTS.md`.

Setext headings follow `CompatibilityMode::Asciidoctor`; Draft excludes them.
There is no `OptionsBuilder::with_setext()` switch. The optional `network`
capability is off by default. Built-in remote includes also require caller-supplied
`allow-uri-read` and a safe mode below Secure.

## Document attribute policy

- `document_attribute.rs` owns the registry, intrinsic initialization, typed configuration validation, and assignment policy.
- `DocumentAttributes` owns explicit values, effective values, presentation values, and assignment provenance.
- `Options` classifies API-supplied values as caller input and supplies the per-parse input context.
- The CLI parses assignment syntax, and converters may add processor defaults. Consumers use the parser's value and text views; they do not duplicate parser policy.
- Keep policy inputs and decisions internal. The public parser API exposes stable semantic and presentation views, not converter-specific or test-specific controls.
- `DocumentRef::attributes()` is the end-of-header snapshot. Accepted body changes are ordered document-attribute nodes; match `BlockKind::DocumentAttribute` and use `assignment()` to distinguish a set value from an unset.
- When changing the policy, test document entries, parser `Options` and builder input, CLI `-a` input, locked and soft `@` assignments and unsets, and header/body exceptions. Compare both the official attribute documentation and the current asciidoctor implementation.

## Documentation

- Keep the shared API, feature, security, and migration sections in `README.md` and `README.adoc` consistent. Markdown is the published crate README; AsciiDoc also holds detailed syntax examples.
- Describe supported behavior without claiming full AsciiDoc or SDR-5 conformance. Keep deliberate Asciidoctor differences and fixed resource limits explicit.
- Keep `[Unreleased]` short and useful to library users. Group related fixes, omit internal cleanup, and list breaking API or JSON changes with their migration path. Public names belong here when callers must change them.
- Compare breaking changes with the last release tag, not with intermediate unreleased designs. Keep previous release entries intact.

## Debugging

- **Grammar failures**: use `trace-parse` if available, then check `src/grammar/`.
- **Preprocessor failures**: use `trace-parse <file> preprocessor` if available, or enable the preprocessor tracing module below for the focused test.

Trace module mapping (use with a focused nextest test):
- Test contains "inline"/"markup" → `acdc_parser::grammar::inline_preprocessor=trace`
- Test contains "preprocess"/"include" → `acdc_parser::preprocessor=trace`
- Default → `acdc_parser::grammar::document=trace`

## Integration suites

Related public API and regression tests live in `tests/<suite>/`, with each
suite registered automatically through its `main.rs`. Select a suite with
`--test attributes`, `--test blocks`, `--test inlines`, `--test substitutions`,
`--test references`, `--test preprocessor`, `--test read_api`,
`--test extensions` or `--test asg`. Original filenames remain module names, so
a stable nextest filter such as `-E 'test(/^typography_arrows::/)'` selects a
regression family.

Put allocation-sensitive tests in `tests/allocations/` (`--test allocations`).
`stats_alloc` counts process-wide, so that suite uses a custom harness that runs
one test at a time on the main thread under both `cargo test` and nextest. Its
test functions have no `#[test]`: register each one in the module's `trials()`.
`deny(dead_code)` rejects an unregistered test. Never install a
`#[global_allocator]` in another test target.

Keep tracing tests and other custom harnesses as separate top-level test targets.
Put other new tests in the appropriate suite and register their module in that
suite's `main.rs`. Do not disable Cargo test discovery.

## Fixtures

Put supporting include inputs in `fixtures/tests/includes/` with the `.adoc`
extension. Fixture discovery excludes that folder; test documents include them
using relative paths.

Generate new expectations without asking. Get approval before regenerating or
changing existing expectations. From the workspace root, select exact paths
relative to `fixtures/tests`:
```bash
cargo run -p acdc-parser --example generate_parser_fixtures --all-features -- example.adoc
```

Every fixture runs in both compatibility modes. Use a shared expectation only when both modes agree. With no filenames, the generator processes all shared fixtures supported by the current build and fails if it encounters a paired case. Use `--pair` with exact filenames to create or update both mode expectations, or `--mode asciidoctor` / `--mode draft` to update one existing partner. Use `--diagnostics` to record warnings, recovery, and diagnostic locations; adding paired diagnostics also requires `--pair`. Record `git status --short` before running the generator and inspect every changed fixture afterward. Create `.adoc` inputs directly; use the generator for expected output. Filter nextest by the stable case name, such as `-E 'test(=inline_image::asciidoctor)'`. Do not use the CLI to generate fixtures.

`fixtures/preprocessor/` contains supporting scenarios, not automatically discovered tests. Each root input must be opened by a Rust test.

## Property tests

```bash
cargo nextest run -p acdc-parser --all-features -E 'test(/proptests/)'
PROPTEST_CASES=10000 cargo nextest run -p acdc-parser --all-features -E 'test(/proptests/)'
```

Regressions are tracked in `proptest-regressions/`.
