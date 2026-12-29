---
name: review-acdc
description: Review an acdc pull request or local diff for regressions. Use for initial code reviews and follow-up reviews after fixes.
---

# Review acdc changes

## Choose cases from the diff

- For a PR, review the full diff from the merge base of the target and head
  branches to the current head. For a local review, use the requested changes.
  Read the affected crates' `AGENTS.md` files and any issue or specification
  that defines the behavior.
- Trace each changed decision through its callers, shared helpers and public
  consumers. Include unchanged code that now runs on different inputs.
  Check related regressions, including those in sibling PRs.
- Test both sides of each changed decision. Vary the surrounding input and
  the path it takes. Include a nearby case that must stay the same, such as
  ordinary input that omits the feature. For parsing changes, use
  the [parser checks](../../../acdc-parser/AGENTS.md#reviewing-parser-changes).

## Check what the caller sees

- Run identical inputs and options on the base and head. Compare both with
  the expected behavior. Inspect what the tests assert. A matching block
  count can hide different content, and two paths can share the same bug.
- Follow calls inside loops. If a helper scans, copies or rebuilds a collection
  for each item, double the item count and measure the effect. Follow the
  [benchmark guidance](../../../AGENTS.md#benchmarks) with a control that
  skips the suspect branch, such as records with and without an optional field.
- Review changed documentation, examples and release notes against the
  observed behavior. Flag changelog entries that describe implementation or
  verification alone.

## Report and recheck

Give the source location and impact of each finding. For regressions, include
the smallest reproducer and the expected and actual results. Separate new
regressions, newly exposed defects, existing defects and intentional differences.
Identify paths you could not verify and why.

When fixes are in scope, capture each regression in a failing test or fixture.
After each round, review the full updated diff, rerun the failing cases and
try a fresh case for each path the fixes changed.
