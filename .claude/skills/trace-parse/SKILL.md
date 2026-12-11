---
name: trace-parse
description: Debug parser with trace output showing grammar rule execution.
arguments:
  - name: adoc_file
    description: Path to .adoc file to parse with trace logging
    required: true
  - name: module
    description: "Module to trace (default: document, options: inline_preprocessor, preprocessor, all)"
    required: false
argument-hint: <file> [module]
allowed-tools:
  - Bash
  - Read
---

# Parser Trace Debugging

Run acdc with trace-level logging to debug parser behavior.

## Execution

1. Set the trace filter (the CLI reads `ACDC_LOG`, not `RUST_LOG`):
   - Default: `ACDC_LOG=acdc_parser::grammar::document=trace`
   - `inline_preprocessor`: `ACDC_LOG=acdc_parser::grammar::inline_preprocessor=trace`
   - `preprocessor`: `ACDC_LOG=acdc_parser::preprocessor=trace`
   - `all`: `ACDC_LOG=acdc_parser=trace`

2. Run: `ACDC_LOG={level} cargo run --bin acdc -- convert -o - {adoc_file}`
   - Trace goes to stderr, HTML to stdout

3. Analyze trace output:
   - Follow the parser's trace and debug events in order
   - Identify failure points (byte offsets, expected vs found)
   - If failed: show exact failure point, failing rule, input context, and what was expected
