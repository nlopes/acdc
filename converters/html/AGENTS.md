# HTML Converter — Developer Guide

Architecture docs for the `acdc-converters-html` crate, focused on the stylesheet and CSS pipeline.

For resolved substitutions, output escaping and fixture conventions, see
`converters/AGENTS.md`. Substitution behavior does not depend on Cargo features.

## Feature-specific fixtures

Keep canonical `.html` expectations for builds with highlighting enabled.
Fixtures with a `source-highlighter` header attribute also need
`.no-highlighting.html` expectations in each variant directory. The harness
selects them when `highlighting` is disabled; it uses the parsed attributes,
so an explicit unset selects the canonical expectation. Both modes exercise
the same source inputs, including all substitution fixtures.

The generator follows the same selection rules. With highlighting disabled,
it writes only the plain alternatives, preserving canonical expectations.
With highlighting enabled, it writes canonical expectations. Create source
fixtures and generate new expectations without asking. Get approval before
updating existing expectations.
From the workspace root, scope regeneration by source stem:

```console
cargo run -p acdc-converters-html --example generate_html_fixtures --all-features -- <fixture_name>
cargo run -p acdc-converters-html --example generate_html_fixtures --no-default-features -- <fixture_name>
```

CI runs the converter suite with all features. HTML-specific steps also test
`--no-default-features` and `--no-default-features --features highlighting`.

## Stylesheet rendering pipeline

The entry point is `render_head()` in `html_visitor.rs`, which calls `render_stylesheet()` as part of the `<head>` output. In embedded mode, `visit_document_start()` returns early and `render_head()` is never called, so none of the stylesheet pipeline runs. Similarly, `write_to_with_extensions()` in `lib.rs` skips the `copycss` and syntax CSS file writes when embedded.

The flow:

```
render_head()
  ├── metadata (charset, viewport, generator, color-scheme)
  ├── header metadata (title, authors, description)
  ├── render_stylesheet(scheme)
  │     ├── :!stylesheet: → early return (no CSS, no fonts)
  │     ├── webfonts: disabled → skip / custom → custom link / default → Google Fonts link
  │     ├── :linkcss: set → link_css() → <link> to external file
  │     │     └── stem supplement <style> block
  │     └── :linkcss: not set → embed CSS
  │           ├── resolve_custom_css() → read custom file from disk
  │           └── fallback: load_css() → built-in CSS via include_str!
  ├── MathJax (if :stem: set)
  ├── Font Awesome (if :icons: font)
  └── maybe_emit_syntax_css() → syntax highlighting CSS (class mode only)

write_to_with_extensions() in lib.rs (post-conversion, file on disk)
  ├── handle_copycss() → write/copy main stylesheet to output dir
  └── handle_copy_syntax_css() → write highlighting CSS to output dir
```

## Key functions

### `html_visitor.rs`

| Function | Purpose |
|----------|---------|
| `render_head()` | Orchestrates the full `<head>` output including CSS, fonts, MathJax, Font Awesome |
| `render_stylesheet(scheme)` | Webfonts link + CSS embed/link + max-width constraint. Skipped when `:!stylesheet:` |
| `link_css(writer, attributes, default_filename)` | Writes a `<link rel="stylesheet">` tag using `stylesdir` and `stylesheet` attributes |
| `resolve_custom_css(attributes, source_dir)` | Reads a custom CSS file from disk (`:stylesheet:` + `:stylesdir:`). Returns `None` to fall back to built-in |
| `maybe_emit_syntax_css()` | Emits syntax highlighting CSS in `<head>` for class-based mode. Embeds or links based on `:linkcss:` |

### `lib.rs`

| Function | Purpose |
|----------|---------|
| `load_css(scheme, variant)` | Returns built-in CSS: a static file for light or dark, or the composed `auto` stylesheet |
| `default_stylesheet_name(variant, scheme)` | Returns the filename for the variant and color scheme (e.g. `asciidoctor-auto-mode.css`) |
| `handle_copycss(attributes, source_dir, html_path, diagnostics)` | Post-conversion: writes built-in CSS to disk (or copies custom CSS) when `:linkcss:` + `:copycss:` |
| `handle_copy_syntax_css(attributes, html_path, diagnostics)` | Post-conversion: writes `acdc-highlight.css` when `:linkcss:` + class-based highlighting |
| `resolve_highlight_settings(document_attributes, diagnostics)` | Resolves the giallo theme or light/dark pair and inline/class mode from `:highlight-style:` and `:highlight-css:` |
| `Converter::highlight_settings(diagnostics)` | Resolves those settings and the compiled themes once per document. Source blocks and class-mode head CSS share them |
| `document_attributes_defaults()` | Sets default values for `copycss`, `stylesdir`, `stylesheet`, `webfonts` |

## Attribute flow

Document attributes use an "insert is no-op if key exists" pattern — the parser sets user-provided values first, then `document_attributes_defaults()` fills in missing keys. This means user attributes always win.

The `convert_to_writer()` method rebuilds the converter with the document's own attributes (which may differ from construction-time attributes due to in-document attribute definitions). This ensures the stylesheet pipeline sees the final merged attributes.

Key attributes and their defaults:

| Attribute | Default | Effect |
|-----------|---------|--------|
| `stylesheet` | `""` (empty) | Empty = use built-in CSS. Non-empty = custom file. `false` = disabled |
| `linkcss` | not set | When present, link to external CSS instead of embedding |
| `stylesdir` | `.` | Directory for stylesheet references and file copies |
| `copycss` | `""` (empty) | When key exists + `:linkcss:`, copy CSS to output dir. Non-empty value = source path override |
| `webfonts` | `""` (empty) | Empty = default Google Fonts. Non-empty = custom families. `false` = disabled |
| `dark-mode` | not set | `auto` follows the reader's color scheme (light CSS + dark colors in a media query, `light dark` meta). Any other value uses the dark CSS + `dark` meta |
| `highlight-css` | not set | `class` = CSS class mode. Anything else = inline styles (default) |
| `highlight-style` | auto | Giallo theme name, or `<light>,<dark>` pair. Falls back to light/dark default based on `:dark-mode:`. A pair switches only under `dark-mode: auto` |

Set `source-highlighter` to `giallo` to enable highlighting. Body rendering,
head styles and CSS file writes use the same theme and mode resolver.
The default theme is `github-light`, `github-dark` with `dark-mode`, or the
`github-light,github-dark` pair with `dark-mode: auto`. An explicit single
theme stays single under `auto`.
Unknown themes emit a structured warning and use that default.

A `<light>,<dark>` pair highlights with giallo's dual themes. Inline output
uses `light-dark()` with `color-scheme: light dark` on the `<pre>`. Class
output uses giallo's `syntax-l-*`/`syntax-d-*` classes, and the generated CSS
scopes each theme to its `prefers-color-scheme` media query, since giallo
gives no dark class where a token uses the dark theme's defaults. Only
`dark-mode: auto` keeps both themes: a light page collapses a pair to its light
theme and `dark-mode` to its dark theme. So `Contrast` depends on the page's
color scheme alone.

Print stays light, as the page's own dark block is screen-only. Class CSS
puts the light theme in `print, (prefers-color-scheme: light)` and the dark
theme in `screen and (prefers-color-scheme: dark)`. Inline pairs set
`color-scheme` on the `<pre>`, so `maybe_emit_syntax_css()` adds a head
`<style>` with `@media print { pre.highlight { color-scheme: light !important; } }`.

Class mode generates `acdc-highlight.css`. Standalone output embeds the CSS
or links and writes it when `linkcss` is set. Embedded output needs the
containing page to supply it. Generate HTML and CSS together: numeric
`syntax-*` color IDs depend on the selected theme.

## Static CSS assets

Four built-in stylesheets in `static/`:

| File | Variant | Mode |
|------|---------|------|
| `asciidoctor-light-mode.css` | Standard | Light |
| `asciidoctor-dark-mode.css` | Standard | Dark |
| `html5s-light-mode.css` | Semantic | Light |
| `html5s-dark-mode.css` | Semantic | Dark |

All four are compiled into the binary via `include_str!` in `load_css()`. The filename constants are in `lib.rs` (`STYLESHEET_LIGHT_MODE`, `STYLESHEET_DARK_MODE`, etc.).

`dark-mode: auto` uses `asciidoctor-auto-mode.css` or `html5s-auto-mode.css`, built once at runtime by `color_scheme::auto_stylesheet()`: the light file, then every color declaration of the dark file inside `@media screen and (prefers-color-scheme:dark)`. Shorthands become their color longhand (`border` → `border-color`), so layout never changes; print and other non-screen rules are dropped. The `the_dark_block_overrides_every_light_color` test fails if a light color has no dark override, so edit the light and dark files together. `HTML5S_DARK_SUPPLEMENT` covers the one html5s selector the dark file lacks.

The syntax highlighting stylesheet (`acdc-highlight.css`) is generated at runtime from giallo theme data — it has no static file.

## Decision tree for stylesheet output

```
render_stylesheet():
  :!stylesheet: set?
    YES → return (no CSS, no fonts)
    NO  ↓
  webfonts:
    :!webfonts:     → skip font link
    :webfonts: X    → <link> to fonts.googleapis.com/css?family=X
    (default)       → <link> to default Google Fonts
  :linkcss: set?
    YES → link_css() → <link rel="stylesheet" href="{stylesdir}/{filename}">
    NO  → resolve_custom_css()
          found?  → embed custom CSS in <style>
          not found → embed load_css() (built-in) in <style>
  :max-width: set?
    YES → extra <style>#content { max-width: ... }</style>

write_to_with_extensions(), after rendering:
  embedded mode?
    YES → return (no file writes)
    NO  ↓
  :linkcss: set?
    NO  → return
    YES ↓
  :copycss: key exists?
    NO  → return
    YES ↓
  using built-in stylesheet?
    YES → write load_css() content to {output_dir}/{filename}
    NO  → copy source file to {output_dir}/{filename}
  class-based highlighting active?
    YES → write generated CSS to {stylesdir}/acdc-highlight.css
```

## Asciidoctor references

- [Stylesheet modes](https://docs.asciidoctor.org/asciidoctor/latest/html-backend/stylesheet-modes/)
- [Default stylesheet](https://docs.asciidoctor.org/asciidoctor/latest/html-backend/default-stylesheet/)
- [Custom stylesheet](https://docs.asciidoctor.org/asciidoctor/latest/html-backend/stylesheet-modes/#custom)
- [copycss and stylesdir](https://docs.asciidoctor.org/asciidoctor/latest/html-backend/manage-images/)
