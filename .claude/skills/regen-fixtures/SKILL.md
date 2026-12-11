---
name: regen-fixtures
description: "Regenerate fixture expectations after an intentional parser or converter output change, scoped to the affected fixtures, and summarize what changed. Modifies files."
allowed-tools:
  - Bash
  - Read
---

# Regenerate fixtures

Regenerate only the expectations an intentional output change affects, then summarize what changed. Generate new expectations without asking; get approval before regenerating or changing existing ones.

## Execution

1. Record `git status --short`.
2. From the workspace root, run the scoped generator for each affected crate, one at a time, since each can rewrite its whole corpus. Commands and flags: `acdc-parser/AGENTS.md` (parser) and `converters/AGENTS.md` (HTML, terminal, manpage, Markdown, Typst).
3. Inspect `git status --short` and the diff. Keep only intended changes; reject environment-only ones.
4. Summarize the changes:
   - Categorize: new fields, type changes, structural refactoring, position changes
   - Identify patterns across multiple fixtures (e.g., "all nodes now include source positions")
   - Flag breaking changes
   - Show before/after JSON snippets for key changes
5. Suggest running the affected tests with a scoped `cargo nextest run --all-features -E '…'` filter. Don't stage or commit.
