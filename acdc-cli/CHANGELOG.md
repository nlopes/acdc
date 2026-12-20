# Changelog

All notable changes to `acdc-cli` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Honor renderer option defaults, `literal` and `jpg` format aliases, and explicit image dimensions on diagram file macros.

- Caption local images with `meme::photo.jpg[Top,Bottom]` and `--extension diagram --magick PATH`. PNG is the default. Use `format=gif` for GIF and `opts=noupcase` to preserve letter case.

- Render `[vegalite]` blocks and `vegalite::chart.json[]` files with `--vl2vg PATH`. Supply the Vega SVG renderer with `--vg2svg PATH`. The compiler feeds its Vega specification to the selected SVG or PNG renderer.

- Render `[vega]` blocks and `vega::chart.json[]` files with `--vg2svg PATH`. SVG uses `--vg2svg`. Supply `--vg2png PATH` for PNG and `--vl2vg PATH` for Vega-Lite specifications.

- Render `[salt]` blocks and `salt::chart.salt[]` files with `--plantuml PATH`. Supply the PlantUML executable to render Salt wireframes as PNG, SVG, or text.

- Render `[plantuml]` blocks and `plantuml::chart.puml[]` files with `--plantuml PATH`. Choose PNG, SVG, ASCII `atxt`, or Unicode `txt` and `utxt`. Local includes resolve from the diagram directory. Configure Graphviz with `--graphviz-dot` or use the built-in Smetana layout.

- Render `[penrose]` blocks and `penrose::chart.substance[]` files with `--roger PATH`. Provide `domain_file` and `style_file` relative to the diagram source. Use `variation` to choose a layout.

- Render `[erd]` blocks and `erd::chart.erd[]` files with `--erd PATH`. Configure Graphviz with `--graphviz-dot PATH`. The ERD renderer produces DOT and Graphviz writes the final PNG or SVG.

- Render `[lilypond]` blocks and `lilypond::chart.ly[]` files with `--lilypond PATH`. The output is a cropped PNG or PDF score. Set `resolution` to select the raster resolution.

- Render `[oxdraw]` blocks and `oxdraw::chart.mmd[]` files with `--oxdraw PATH`. SVG is the default. Use `background` and `scale` to change the output.

- Render `[mermaid]` blocks and `mermaid::chart.mmd[]` files with `--mmdc PATH`. Choose PNG or SVG and set `theme`, `scale`, or a local `config` file. For SVGs with a nonzero viewBox origin, acdc uses the declared width and height. Asciidoctor Diagram 3.2.1 subtracts the origin from those dimensions.

- Render `[bpmn]` blocks and `bpmn::chart.bpmn[]` files with `--bpmn-js PATH`. Choose PNG (default), SVG, PDF, or JPEG. Set `width` and `height` to select the canvas size.

- Render `[umlet]` blocks and `umlet::chart.uxf[]` files with `--umlet PATH`. Choose SVG (default), PNG, PDF, or GIF using a UMLet command-line launcher. Supports the SVG 1.0 declaration emitted by the standalone UMLet distribution.

- Render `[gnuplot]` blocks and `gnuplot::chart.gp[]` files with `--gnuplot PATH`. Choose PNG, SVG, GIF, or a literal text plot. Set `width` and `height` together to select a terminal size.

- Render `[tape]` blocks and `tape::chart.tape[]` files with `--vhs PATH`. GIF is the default. Use `format=svg` for an SVG recording. Tape scripts run in unsafe mode.

- Render `[ditaa]` blocks and `ditaa::chart.ditaa[]` files with `--ditaa PATH`. Choose PNG (default), SVG, or literal text. Set `round-corners=true`, `shadows=false`, or `scale` to change the drawing.

- Render `[diagrams]` blocks and `diagrams::chart.py[]` files with `--diagrams-python PATH`. Render Python diagrams as PNG (default), SVG, or PDF with an interpreter that has the diagrams package installed.

- Render `[syntrax]` blocks and `syntrax::chart.spec[]` files with `--syntrax PATH`. Choose PNG or SVG. Use `heading`, `scale`, `style-file`, and `transparent=true` to customize a railroad diagram.

- Render `[svgbob]` blocks and `svgbob::chart.bob[]` files with `--svgbob PATH`. Choose SVG or literal text. The SVG renderer accepts `font-family`, `font-size`, `stroke-width`, and `scale`.

- Render `[a2s]` blocks and `a2s::chart.txt[]` files with `--a2s PATH`. SVG is the default. Use `format=txt` for the original text, `scalex` and `scaley` for dimensions, or `noblur=true` for crisp edges.

- Render `[pintora]` blocks and `pintora::chart.pintora[]` files with `--pintora PATH`. Choose PNG (default) or SVG. Set `theme`, `width`, `background-color`, or `pixel-ratio` to customize the result.

- Render `[symbolator]` blocks and `symbolator::chart.vhd[]` files with `--symbolator PATH`. Choose PNG (default), PDF, or SVG.

- Render `[shaape]` blocks and `shaape::chart.shaape[]` files with `--shaape PATH`. PNG is the default. Select SVG with `format=svg`.

- Render `[d2]` blocks and `d2::chart.d2[]` files with `--d2 PATH`. SVG is the default. PNG and PDF require the corresponding D2 browser support. Set `theme`, `layout`, or `sketch` to change the drawing.

- Render `[graphviz_py]` blocks and `graphviz_py::chart.dot[]` files with `--graphviz-py PATH`. Choose PNG (default), PDF, or SVG. Set `layout` and `argument` to pass a layout engine and a preprocessor argument.

- Render `[dbml]` blocks and `dbml::chart.dbml[]` files with `--dbml-renderer PATH`. Output is SVG.

- Render `[smcat]` blocks and `smcat::chart.smcat[]` files with `--smcat PATH`. Set `direction` or `engine` to choose the SVG layout.

- Render `[nomnoml]` blocks and `nomnoml::chart.nomnoml[]` files with `--nomnoml PATH`. Output is SVG.

- Render `[rackdiag]` blocks and `rackdiag::chart.diag[]` files with `--rackdiag PATH`. PNG is the default. PDF, SVG, and a custom font file via `fontpath` are also supported.

- Render `[packetdiag]` blocks and `packetdiag::chart.diag[]` files with `--packetdiag PATH`. PNG is the default. PDF, SVG, and a custom font file via `fontpath` are also supported.

- Render `[nwdiag]` blocks and `nwdiag::chart.diag[]` files with `--nwdiag PATH`. PNG is the default. PDF, SVG, and a custom font file via `fontpath` are also supported.

- Render `[actdiag]` blocks and `actdiag::chart.diag[]` files with `--actdiag PATH`. PNG is the default. PDF, SVG, and a custom font file via `fontpath` are also supported.

- Render `[seqdiag]` blocks and `seqdiag::chart.diag[]` files with `--seqdiag PATH`. PNG is the default. PDF, SVG, and a custom font file via `fontpath` are also supported.

- Render `[blockdiag]` blocks and `blockdiag::chart.diag[]` files with `--blockdiag PATH`. PNG is the default. PDF, SVG, and a custom font file via `fontpath` are also supported.

- Render packet and binary layouts as SVG from `[bytefield]` blocks or `bytefield::layout.edn[]` file macros with `--extension diagram --bytefield-svg PATH`.

- Render GoAT ASCII diagrams from `[goat]` blocks and `goat::chart.txt[]` file macros as SVG with `--extension diagram --goat PATH`. Set `svg-color-dark-scheme` and `svg-color-light-scheme` to choose the colors.

- Render Pikchr source from `[pikchr]` blocks and `pikchr::chart.pikchr[]` file macros as SVG with `--extension diagram --pikchr PATH`. Syntax errors report the renderer’s diagnostic and preserve the previous image.

- Render PIC source from `[dpic]` blocks or `dpic::chart.pic[]` file macros as SVG with `--extension diagram --dpic PATH`. acdc accepts both bare source and pictures already enclosed in `.PS` and `.PE`. Asciidoctor Diagram 3.2.1 can append a duplicate closing delimiter to a complete picture.

- Render message sequence charts from `[msc]` blocks or `msc::chart.msc[svg]` with `--extension diagram --mscgen PATH`. PNG is the default. Use `font=` or `msc-font` to select a PNG font.

- Render a local DOT file with `graphviz::chart.dot[svg,alt="*Graph*"]`. File macros use the configured Graphviz executable and share the document’s include byte limit.

- Render Graphviz listing and literal blocks with the registered `dot` executable (`--extension diagram --graphviz-dot PATH` in the CLI). PNG is the default. SVG, PDF, and the `layout` setting are supported.

- Set `imagesoutdir` to stage WaveDrom and TikZ files in a local relative directory. Linked images use `imagesdir`, and embedded images read the staged files. acdc rejects absolute directories and parent traversal.

- Builds with the optional `diagram` feature can convert WaveDrom and TikZ listing
  and literal blocks with `convert --extension diagram`. Supply `--wavedrom-cli PATH` for
  WaveDrom or `--lualatex PATH` for TikZ. Add `--pdf2svg PATH` for TikZ SVG.
  Diagrams can appear in list continuations, sidebars, and AsciiDoc table cells.
  Setting `imagesoutdir` inside a cell stages only that cell’s diagrams there.
  Set `diagram-svg-type` to `static`, `inline`, or `interactive` to choose how HTML presents SVG diagrams.
  In HTML, SVG and PNG diagrams use their intrinsic dimensions by default. Set `scale=0.5` to display them at half size, or set `width` and `height` independently.
  Rendering requires unsafe mode and a caller-selected executable. Add
  `subs=attributes` to a diagram block to expand document attributes in its source.
  Failed diagrams show the error and source in the output. Use `--fail-on-warnings` to
  return status 1 after conversion, or `-a diagram-on-error=abort` to stop at the block.
- `acdc parse --timings` and `acdc convert --timings=detailed` report parser
  stages on stderr, including time spent before a parse failure.
- `acdc convert --timings` reports elapsed time and call counts for each
  selected extension across all inputs. Use `--timings=detailed` to see
  individual callbacks.
- Timings default to integer nanoseconds. Add `--human-readable` to
  `--timings` or `--timings=detailed` to display durations in ns, µs, ms or s.

### Changed

- With `--compatibility-mode draft`, a target on `ifeval` produces an
  informational message that does not trigger `--fail-on-warnings`.

- In Asciidoctor mode, a malformed `ifeval` can leave the following text
  visible. acdc reports the rejected directive as an error and continues.

- `acdc parse --format upstream-asg` and `acdc parse --format acdc-asg-v1`
  start faster, especially for short documents and inline fragments.

- Converting several PDFs in one command uses less CPU when the documents
  have the same logo or illustrations. When four or more files can run at
  once, small sets of different PNGs can also finish sooner. Changes to
  an image still take effect the next time it is read.

- Converting one document to PDF uses less CPU and memory. Short text
  documents can render with one or two workers. Larger documents, books
  and files with images or page breaks can use up to eight workers. Set
  `RAYON_NUM_THREADS` to choose a different worker count. Batches still
  use all available workers by default.

- `acdc convert -b pdf` uses less memory on large batches by limiting the
  number of PDFs in progress to the worker count. Diagnostics stay in
  command-line order.

- Starting a conversion without extensions allocates less memory.

- Syntax error messages give the position once. Extension errors put the position
  before the processor's message.

## [0.5.0] - 2026-12-12

### Breaking changes

- HTML terminal previews and replay need `--extension terminal`. Building with
  `html-terminal` only makes the `terminal` extension available; without the
  option, `[terminal]` blocks and `:acdc-terminal:` source blocks render as
  ordinary listings. Files, stdin and batches keep the same syntax, safe-mode
  fallback and warnings.

### Added

- `parse`, `convert`, `lint`, `inspect`, and `execute` accept
  `--max-inline-depth` and `--max-block-depth`. The defaults are 8 and 12.

- Repeat `acdc convert --extension NAME` to select built-in extension packages.
  An unavailable package fails before acdc reads the input. Builds with no
  built-in packages hide the option from `--help`. Build with `--features lists,pdf`
  to use `--extension lists` with PDF output.

- The `terminal-images` feature shows images in terminals that support the
  kitty graphics protocol, such as kitty, Ghostty and Rex, including remote SVG
  badges with `network` and `-a allow-uri-read`. Images work through the
  default `less` pager. Versions of `less` without `LESSUTFCHARDEF` show
  `<U+10EEEE>` instead.
- `convert --images auto|always|never` chooses when terminal output shows
  images. `auto`, the default, shows them in kitty, Ghostty and Rex, which it
  recognizes from `TERM` (`xterm-kitty`, `xterm-ghostty`, `xterm-rex`),
  `TERM_PROGRAM` (`ghostty`, `rex`) or kitty's `KITTY_WINDOW_ID`. It doesn't
  ask the terminal, so keys typed before the pager opens reach the pager.
  Inside tmux, screen or Zellij, in other terminals, and on Windows, `auto`
  shows the alternative text; use `always` for another terminal that supports
  the kitty graphics protocol. `never` shows `[Image: alt]` and the image's
  link instead.
- The `network` feature also enables remote images in terminal output.
- Terminal output has clickable links in Rex, and in Ghostty and kitty when
  `TERM` is generic, such as `xterm-256color`.
- `convert --warn-unknown-block-macros` warns about a paragraph that starts
  with a block macro line whose name acdc doesn't know, such as a typo like
  `pagelsit::posts[]`, at its file and line. The line still renders as text.
  Add `--fail-on-warnings` to fail the conversion. Asciidoctor logs these
  lines only at debug level.
- Builds with the optional `lists` feature accept `--extension lists`, which
  turns `list-of::<element>[]` into linked lists of document elements in every
  enabled backend. Files, stdin and batches keep formatted titles, stable links
  and the empty-section option. Building with `lists` alone leaves the macro
  inactive. The Ruby `enhanced_rendering` option is unsupported, because acdc
  always keeps title formatting.

### Changed

- `acdc convert --help` shows each compiled output variant with its backend and
  identifies the default for HTML and Markdown.

- With a pager, terminal output starts once every input is converted, and a
  failed input's error shows after you quit the pager.

### Fixed

- `acdc convert` now fails with an error when it can't write all of its
  output, for example on a full disk or to a closed pipe. It used to print
  "Generated ... file" and exit successfully, leaving the output truncated.

### Output

#### All backends

- An anchor at the end of a heading, such as `== Title [[id]]`, sets the
  heading's ID, as in Asciidoctor.
- Discrete headings get generated IDs that use `idprefix` and `idseparator`.
  References by ID or by title, such as `<<Heading Title>>`, reach them, as in
  Asciidoctor.
- With `sectids` unset, headings without an explicit ID have no ID. References
  to them stay unresolved, as in Asciidoctor.
- Cross-references to other documents use `relfileprefix`, `relfilesuffix` and
  `outfilesuffix` the same way in every backend. `xref:guide.asciidoc#part[]`
  keeps its filename.
- Roles split only on spaces, tabs and line breaks, as in Asciidoctor. Words
  joined by a no-break space stay one role.
- Inline markup nested more than 8 levels deep stays as text, with a warning.
  Blocks nested more than 12 levels deep cause a parse error at their location.
- Unpaired backticks no longer cause a panic in blocks that substitute
  attributes before quotes. An escaped `\endif::[]` stays as text, as in
  Asciidoctor.
- Media macros accept Windows drive paths, such as `image::C:\media\cover.png[]`.

#### HTML

- Standalone output escapes document-defined values, such as `max-width`,
  `lang` and `webfonts`. Unlike Asciidoctor, acdc also escapes double quotes
  in them.
- `sectanchors` adds a self-link to each section heading, as in Asciidoctor.
  `sectanchors=after` puts it after the title.
- `:dark-mode: auto` follows the reader's color scheme. `highlight-style`
  takes a light and dark pair, such as `github-light,github-dark`. Asciidoctor
  has no equivalent.
- With `:highlight-css: class`, `highlight=` lines use the `syntax-hl` class.
  Generate the CSS again with the HTML.
- In safe, server and secure modes, acdc reads custom stylesheets only from
  the base directory. It writes them only under the output directory. Other
  paths cause a warning.
- `console` and `terminal` blocks color only commands after `$ ` or `# `
  prompts, and their continuation lines.

#### PDF

- Cross-references link to discrete headings and to headings whose titles end
  in formatted text. A reference into an index shows its text without a link,
  instead of stopping the conversion.

#### Manpage

- An index term in a level-1 section title is listed once in the index.

#### Markdown

- A footnote inside another footnote's text gets its own definition.

#### Terminal

- Code uses the `github-light` or `github-dark` theme by default, instead of
  Solarized. `highlight-style` chooses another theme or a light and dark pair,
  as in HTML.
- `console` and `terminal` blocks color commands and their continuations, not
  program output. A line over 16 KiB turns off highlighting for its block,
  with a warning.
- `underline` and `line-through` roles work with other roles, such as
  `[red underline]#text#`.

## [0.4.2] - 2026-11-29

### Changed

- Linux binaries need glibc 2.28 or later, instead of 2.35. They now run on
  RHEL 8 and 9, Debian 10 and 11, and Ubuntu 20.04.

## [0.4.1] - 2026-11-28

### Changed

- Binaries are about 20 MB smaller. The bundled emoji font for PDF output no
  longer carries glyph data that nothing reads. PDF output doesn't change.
- A panic now exits with status 101 instead of aborting the process.

### Fixed

- Windows binaries no longer need the Visual C++ Redistributable.

## [0.4.0] - 2026-11-28

### Breaking changes

- Conversion recognizes underlined (setext) headings by default. This matches
  Asciidoctor. The `convert --setext` and `--enable-setext-compatibility` flags
  are removed. Drop them from your commands.
- The `pre-spec-subs` and `setext` Cargo features are removed. Remove them from
  your feature lists. The compatibility mode now selects the language rules,
  and block `subs=` works in every build.
- HTML highlighting reads only `highlight-style` and `highlight-css`, with
  giallo theme names. Replace `syntect-style` and `syntect-css`.
- Manpage dates come from `docdate`, not `revdate`, as in Asciidoctor. Set
  `docdate` to pin the printed date.

### Added

- `acdc parse` exports native JSON from a file or stdin. It accepts
  `--compatibility-mode`. `--type inline` parses an inline fragment. Builds
  with `asg` add `--format upstream-asg` and `--format acdc-asg-v1`.
  Diagnostics go to stderr as JSON lines.
- `convert`, `inspect`, `lint` and `execute` accept `--compatibility-mode
  asciidoctor|draft`. The default is `asciidoctor`. The mode also applies to
  includes and table cells.
- `convert --force-local-file-xrefs` resolves file references such as
  `<<other.adoc#id>>` to local anchors, for combined documents. It can also
  redirect real external references. Asciidoctor doesn't do this.
- `convert --fail-on-warnings` exits with status 1 on any warning. It still
  processes every input and writes all successful output. This is like
  Asciidoctor's `--failure-level WARN`.
- `convert --backend pdf --theme FILE --theme-format asciidoctor` loads an
  Asciidoctor PDF 2.3.15 theme. Unsupported settings show warnings.
  `--emit-theme-config FILE` writes the resolved theme as acdc YAML, to pass
  back with `--theme`.
- `convert --backend pdf --image-concurrency N` fetches up to `N` remote images
  at once. The default is 2.
- `acdc lint` has three `document-structure` lints for attribute entries, on
  by default: `attribute-name-not-normalized`, `header-only-attribute` and
  `unset-attribute-value`.

### Changed

- Conversion continues after recoverable parser errors and reports them as
  warnings. This includes nonconforming manpage titles, which `--strict` still
  rejects.
- Manpage conversion keeps the `manpage` doctype, even with `--doctype article`
  or `--doctype book`.
- The `tck` adapter uses Draft mode and exports a smaller upstream ASG.
- Release archives are named `acdc-cli-TARGET.tar.gz` (`.zip` on Windows), with
  an `acdc-cli-TARGET.sha256` checksum. Each unpacks to an `acdc-cli-TARGET`
  directory that also holds `README.adoc` and `CHANGELOG.md`.

### Deprecated

- `toc2` settings now show one warning per document. Use `:toc: left` or
  `-a toc=left` instead.

### Fixed

- `inspect` now lists block controls in name order and shows the complete video
  target.
- `acdc lint` reports fewer false positives from `counter-syntax`,
  `attribute-url-prefix` and `one-sentence-per-line`. Image checks read the
  parsed alt text.
- `acdc execute` commands can use a `[[id]]` anchor as their ID. With
  `subs=attributes`, attribute names in scripts follow the compatibility mode.
- Windows release builds are back.

### Output

#### All backends

- Footnotes in AsciiDoc table cells show their own text. Description lists
  keep every term of a shared definition.
- HTML, manpage and terminal tables with mixed widths, such as `cols="2*3,~"`,
  keep their numeric proportions, as in Asciidoctor.
- Blocks attached to a list item with `+` stay inside the item and line up
  with its text.
- Substitutions, character references, cross-references, captions, media links
  and index terms match Asciidoctor more closely.

#### HTML

- `[%interactive]` checklists have clickable checkboxes. `[qanda]` lists show
  as numbered questions, as in Asciidoctor.
- Output applies `noheader`, `nofooter` and `nofootnotes`. Standalone output
  applies `eqnums`.
- SVG images support `opts=inline` and `opts=interactive`. `data-uri` embeds
  images. Remote images also need `allow-uri-read` and a `network` build.
- Links apply `opts=nofollow` and `opts=noopener`. File cross-references use
  `relfileprefix` and `relfilesuffix`.
- Highlighting uses giallo. The default theme is `github-light`, or
  `github-dark` with `:dark-mode:`.
- IDs, roles and titles can no longer inject HTML.

#### PDF

- Page breaks with `page-layout=portrait|landscape` change the orientation of
  later pages. Themes can set page size, margins and orientation under `page`.
- A document can load up to 1,024 image sources and 100 MiB of image data.
  Images over a limit show fallback text and a warning, or an error with
  `--strict`.
- Typography such as `(C)`, `...` and `--` shows as symbols, also in
  backticks, as in Asciidoctor PDF.
- Nested ordered lists no longer inherit `start` or `%reversed`.

#### Manpage

- `xref:guide.adoc[]` uses the local `guide` label when one exists, as in
  Asciidoctor.
- A literal `NAME` heading no longer warns when `manname-title` is custom or
  empty.
- Nested ordered lists use `a.`, `i.`, `A.` and `I.` by level. Wide markers
  such as `viii.` stay on the item's line.
- The `Generator` comment now shows the acdc version, not the converter's own.

#### Markdown

- Reversed ordered lists count up from `start`, with a warning. Markdown can't
  number down.
- Literal angle brackets, backslashes and ampersands stay visible. Block image
  `title=` adds a caption.

#### Terminal

- Nested ordered lists use `a.`, `i.`, `A.` and `I.` by level. Ordered list
  markers align to the widest one.
- Lines selected with `highlight=` keep their background under syntax colors.
- A colored inline span, such as monospace, restores the color around it.

## [0.3.0] - 2026-10-10

### Added

- `--max-total-include-bytes BYTES` sets the total selected include text allowed
  per input document on `convert`, `lint`, `inspect`, and `execute`. The default
  is 64 MiB. Raise it for large, trusted builds. Safe modes and the 10 MiB
  per-include limit still apply. Document attributes cannot change this budget.
  This resource limit deliberately differs from Asciidoctor.
- Native binary release packaging for macOS ARM64/x86-64, Linux ARM64/x86-64,
  and Windows x86-64, with SHA-256 checksums. The binaries include all CLI
  features, including all five output backends, developer tools, and the TCK
  adapter. Linux binaries target glibc 2.35 or later.
- `lint` and `inspect` accept `-S` / `--safe-mode`. Like `convert`, they
  default to Unsafe and continue expanding local includes. Use Secure to prevent
  include reads. `execute` continues to default to Safe.
- A new `lint` command is available by default. It accepts files or `--stdin`
  and Clippy-style lint level flags (`--allow`/`-A`, `--warn`/`-W`,
  `--deny`/`-D`, `--forbid`/`-F`) for the initial Asciidoctor recommended
  practices lint names. The `document-title-author` and
  `document-title-revision` lints are available by name but are not part of
  the `recommended-practices` group. Counter naming is not exposed as a lint
  because acdc already warns that counters are unsupported and removes them
  from output.
- `acdc lint` now renders full colored diagnostics by default, including source
  snippets, lint IDs, labels, and help text. Use `--output-style=compact` for
  compact `line:column` diagnostics without colors or snippets.
- Full `acdc lint` output now ends with lint statistics that count diagnostics
  by lint ID for the run.
- `acdc lint` level flags now accept location-scoped overrides for individual
  lint IDs, such as `-A section-title-capitalization@37` or
  `-D image-alt-text@10:1-10:80`. Multiple locations can be comma-separated in
  one flag, such as `-A delimited-block-minimal-delimiter@977,968`. If a scoped
  override no longer matches any diagnostic, the lint run reports the stale
  location.
- `--backend pdf` is now available when the `pdf` or `all-backends` feature is
  enabled. It writes `.pdf` files by default and writes raw PDF bytes when
  `-o -` is selected. PDF runs accept `--font-dir`, `--logo`, `--title`,
  `--watermark`, `--watermark-timestamp`, `--page`, `--theme`, `--plain`,
  `--page-layout`, `--toc`, and `--emit-typst`; named A3/A4/A5 and common US
  page sizes can use portrait or landscape output, `pdf-page-size` accepts
  custom dimensions, `pdf-page-margin` sets per-document margins, and `--strict` makes
  unresolved PDF images or logos fail instead of falling back with a warning.
- Builds with the `execute` feature run listing and source blocks marked with
  the `command` role. Use `--id` or `--id-regex` to select commands and their
  dependencies, `--dry-run` to inspect scripts, and `--list` to see descriptions.
  `interpreter=` overrides the source language; `--cwd` and repeated `--env`
  options configure child processes.
- Command execution preserves literal script text after includes and conditionals;
  `subs=attributes` or `subs=+attributes` expands document attributes from each
  command's source position without shell quoting or removing callouts. Missing
  enabled attributes and incomplete command input fail before any process starts.
  Dry-run shows the prepared script. Builds without `pre-spec-subs` reject explicit
  `subs` settings. Failed commands block dependents while independent commands
  continue; `--exit-on-failure`
  stops sooner. Source diagnostics identify commands in included files.
- The `terminal-emulator` build feature renders `[terminal]` session blocks
  through `libghostty-vt` on the `--backend terminal` path. Requires a Zig
  toolchain to build the bundled library, which is statically linked so the
  binary stays self-contained.
- The `html-terminal` feature forwards terminal-styled HTML rendering to the
  HTML converter. The `:acdc-terminal:` document attribute opts terminal-like
  source blocks into selectable preview rendering; Asciidoctor does not provide
  this attribute or an equivalent built-in feature.
- Explicit `[terminal]` blocks now render in HTML output when the
  `html-terminal` feature is enabled. `[terminal]` is the terminal-session
  path: it renders transcripts through `libghostty-vt` as selectable styled
  HTML and does not require the `:acdc-terminal:` source-block opt-in. It
  supports per-block `cols=` and `rows=` attributes and follows the document
  `:dark-mode:` setting. `[terminal]` is an acdc-only block style: Asciidoctor
  renders it as a plain listing or literal block with the raw text (ANSI
  escapes included) left as-is.
- Converter warnings are now rendered on stderr with the same miette warning
  styling used for parser warnings.
- `convert --open` now opens converter-reported output files, including
  volume-aware manpage outputs such as `cmd.1` and `cmd.7`.
- **`--variant` flag for `convert`** — pick a backend-specific output style.
  HTML: `standard` (default) or `semantic`. Markdown: `commonmark` or `gfm`
  (default). `--backend html5s` remains an alias for `--backend html --variant
  semantic` and rejects `--variant`. Invalid combinations are rejected up-front,
  and unavailable backends or variants are omitted from command help.
- **Timing summary table for multi-file conversions** — when `convert` is invoked with
  `--timings` and more than one input file, a summary table is printed after the
  per-file output with parse time, convert time, total per-file time, and wall-clock
  time across the batch. Single-file output is unchanged.
- **Parser warnings on stderr** — non-fatal parser warnings (section level out of
  sequence, unknown table formats, missing includes, `ifdef`/`endif` mismatches,
  etc.) are now shown on stderr with the same colored source-snippet treatment
  as errors: a yellow caret, framed source excerpt, span marker, and an optional
  `help:` line. Previously these were silent without a tracing subscriber.

### Changed

- `execute --list` now prints one bullet per command with labeled ids,
  interpreters, enclosing section titles, direct dependencies, and optional
  descriptions. Commands outside sections omit the section title. Quoted
  values escape control characters so each command stays on one line.

### Fixed

- Warning batches read each referenced source file once, reducing repeated I/O
  for documents with many warnings, including commands that use `subs=attributes`.
- `lint -D one-sentence-per-line` now rejects description-list values with
  multiple sentences on one line or a sentence split across lines, including
  values written after the term's delimiter.
- `lint -D one-sentence-per-line` no longer rejects correctly separated
  sentences or colon-terminated lead-ins that use inline formatting. Multiple
  formatted sentences on one source line now fail the check.
- Repeated `-a` options now use the final assignment's precedence, matching
  Asciidoctor. A later default such as `-a name=value@` or `-a !name=@` cancels
  an earlier override and lets the document assign that attribute.
- `convert -a skip-front-matter` makes captured front matter available to
  conditionals and includes. HTML conversion warns about excessive source
  indentation instead of panicking.
- Serialized parser output now keeps document attributes as an end-of-header
  snapshot and reports accepted body set and unset entries in source order.
- `convert -a` attributes now remain locked against matching set or unset
  entries in the document. The Asciidoctor-compatible `@` suffix makes a value
  a document-overridable default, including `name@=value`, `name=value@`, and
  soft unset forms such as `!name=@`.
- Implied and conversion-only values such as the default `lang=en`, `outdir`,
  and `outfile` are no longer inserted into parser attributes. Converters keep
  their output fallbacks, while an unresolved attribute reference stays
  unresolved. `outdir` and `outfile` remain conversion-result metadata even
  when matching `-a` options are supplied.
- `convert` makes the selected backend's attributes and the converter's default
  attributes available while the document is parsed, so backend conditionals such
  as `ifdef::backend-pdf[]` and references to `backend`, `basebackend`, `filetype`,
  `outfilesuffix`, and `htmlsyntax` reflect the chosen output during parsing —
  consistently for stdin, single-file input, and multi-file batches.
- CLI subcommand errors now exit with a non-zero status after rendering the
  error message. This includes `acdc lint` runs with denied diagnostics.
- Missing `convert` and `lint` inputs now produce normal command usage errors,
  unsupported TCK input types return a regular command failure, and multi-file
  conversion failures are reported without bypassing top-level error handling.
- A warning that points into an `include::`d file (or any content shifted by the
  preprocessor) now renders its source snippet against the correct file instead of
  aborting with `Failed to read contents … OutOfBounds`.
- Diagnostics for empty files, multi-byte UTF-8 text, and stale or out-of-range
  locations now clamp to valid source spans instead of producing an invalid
  source-snippet range.
- `--no-default-features` builds no longer re-enable parser default features
  through internal workspace dependencies.
- Peak memory during multi-file conversion is now bounded by active work;
  parsed documents are released after their conversion instead of being
  retained for the complete input batch.
- Terminal backend warnings are now visible. Parser and converter warnings
  emitted during a `--backend terminal` run with a pager were previously
  written to stderr before the pager took over the screen, leaving them
  visually buried. They are now deferred until after the pager exits, and the
  no-pager terminal paths also render converter warnings, including file input
  converted with `--out-file`.
- A PDF-only build (`--no-default-features --features pdf`) now exposes the
  `convert` command instead of reporting that the binary has no subcommands.
- Default builds now include the runtime `convert --setext` compatibility flag,
  with `--enable-setext-compatibility` retained as an alias. The `highlighting`
  build feature now also enables terminal-backend source highlighting when that
  backend is selected.
- `inspect` now resolves includes relative to the inspected file, handles long
  Unicode text without panicking, renders accurate tree relationships, and
  omits ANSI styling when output is redirected.

## [0.2.0] - 2026-03-28

### Added

- **Automatic pager for terminal output** - When using `--backend terminal` and stdout is
  a TTY, output is automatically piped through a pager. Defaults to `less -FRX` on Unix
  and `more` on Windows. Respects the `PAGER` environment variable for custom pagers. Use
  `--no-pager` to disable, or set `PAGER=""`. On Unix, sets `LESSCHARSET=utf-8` for proper
  UTF-8 display. ([#311])
- `--embedded` / `-e` flag to output embeddable content without document wrapper elements.
  Behaviour varies by backend: HTML skips DOCTYPE/html/head/body/content wrapper, manpage
  skips preamble and NAME section, terminal skips header/authors/ revision info. Matches
  asciidoctor's `--embedded` behaviour. ([#272])
- **Index catalog rendering for HTML** - Documents with `[index]` sections now generate a
  fully populated index catalog, organized alphabetically by first letter with
  hierarchical nesting for secondary and tertiary terms. Each entry links back to the
  source location via inline anchors. This goes beyond asciidoctor's HTML backend which
  leaves index sections empty. The index only renders when it's the last section in the
  document.
- **Semantic HTML5 backend** — `--backend html5s` produces semantic HTML5 output with proper
  elements and ARIA roles instead of div-based layout. ([#329])
- `--open` flag to open generated output files after conversion using the system's default
  application (e.g., browser for HTML). Ignored when output goes to stdout. ([#330])

### Fixed

- Horizontal description lists (`[horizontal]`) now render as `<table>` with `hdlist`
  class instead of `<dl>` with `dlist horizontal`, matching asciidoctor output ([#270])
- List titles (`.My title` syntax) now render correctly in HTML and manpage output.
  HTML uses `<div class="title">`, manpage uses bold formatting, matching asciidoctor
  behaviour. Terminal output already supported this. ([#273])

## [0.1.0] - 2026-01-02

This is tagged but unreleased in crates.io for now.

### Added

- Description lists now support roles (e.g., `[.stack]`) which are applied to the wrapper
  `<div>` element, matching asciidoctor behaviour ([#264])

### Changed

- Removed dependency on `acdc-core` (purely internal change so no need to bump minor
  version)

[#264]: https://github.com/nlopes/acdc/issues/264
[#270]: https://github.com/nlopes/acdc/issues/270
[#272]: https://github.com/nlopes/acdc/issues/272
[#273]: https://github.com/nlopes/acdc/issues/273
[#311]: https://github.com/nlopes/acdc/issues/311
[#329]: https://github.com/nlopes/acdc/issues/329
[#330]: https://github.com/nlopes/acdc/issues/330

[Unreleased]: https://github.com/nlopes/acdc/compare/acdc-cli-v0.4.2...HEAD
[0.4.2]: https://github.com/nlopes/acdc/compare/acdc-cli-v0.4.1...acdc-cli-v0.4.2
[0.4.1]: https://github.com/nlopes/acdc/compare/acdc-cli-v0.4.0...acdc-cli-v0.4.1
[0.4.0]: https://github.com/nlopes/acdc/compare/acdc-cli-v0.3.0...acdc-cli-v0.4.0
[0.3.0]: https://github.com/nlopes/acdc/compare/acdc-cli-v0.2.0...acdc-cli-v0.3.0
[0.2.0]: https://github.com/nlopes/acdc/compare/acdc-cli-v0.1.0...acdc-cli-v0.2.0
[0.1.0]: https://github.com/nlopes/acdc/releases/tag/acdc-cli-v0.1.0
