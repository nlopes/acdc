# Contributing to acdc

Fork and clone the repository. Follow the [development guide](DEVELOPMENT.adoc)
to set up your tools and build acdc.

## Documentation

Use American English in documentation, comments, and diagnostics. Preserve the
spelling of identifiers, test data, and quoted external text.

- [README.adoc](README.adoc) - Project overview and quick start
- [ARCHITECTURE.adoc](ARCHITECTURE.adoc) - Design decisions and architecture
- [acdc-cli/README.adoc](acdc-cli/README.adoc) - CLI usage and feature flags
- [acdc-lint/README.adoc](acdc-lint/README.adoc) - lint support crate and lint-level model
- [acdc-parser/README.adoc](acdc-parser/README.adoc) - Parser features and details
- [acdc-mcp/README.adoc](acdc-mcp/README.adoc) - MCP server
- [acdc-lsp/README.md](acdc-lsp/README.md) - Language Server setup and supported LSP capabilities
- [acdc-editor-wasm/README.md](acdc-editor-wasm/README.md) - WASM live editor (embedding, API, syntax highlighting classes)
- [converters/README.adoc](converters/README.adoc) - Index of output backends (HTML, manpage, markdown, PDF, terminal)

## Code Quality

The project uses strict linting (see `Cargo.toml` workspace lints). Key standards:
- No unsafe code
- Exhaustive enum matching
- Document public APIs
- Use `thiserror` for error types

## Commit Guidelines

Use **Conventional Commits**: `feat:`, `fix:`, `docs:`, `test:`, `refactor:`, `chore:`, etc.

Examples:
- `feat: add support for table row spanning`
- `fix: correct inline markup parsing in code spans`
- `docs: update README with new CLI options`

## Submitting Changes

1. Create a branch: `git checkout -b feat/your-feature-name`
2. Make your changes (with tests!)
3. Run the [workspace checks](DEVELOPMENT.adoc#check-your-changes).
4. Commit using conventional commits
5. Push and open a Pull Request

## Getting Help

- Check existing issues and PRs
- Review the documentation linked above
- Open an issue for questions

Thank you for contributing! 🎉
