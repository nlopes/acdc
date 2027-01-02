# Changelog

All notable changes to `acdc-cli` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Breaking changes

- With `--compatibility-mode draft`, use `def::name[value]` for conditionals
  and includes. Keep `:name: value` for prose. Use `// include::file.adoc[]` to
  disable an include, even inside a comment block.

### Added

- If you want `acdc parse` to fail on a malformed `ifeval` and still get the JSON,
  use `--failure-level error`. You can also set the level on `convert`, `import`,
  `lint`, `inspect` and `execute`.

- `acdc import README.md` creates an editable `README.adoc` from GitHub
  Flavored Markdown, including tables, task lists and bare links. Imports
  preserve IPv6 hosts, email destinations, links to Unicode headings,
  linked images, inline code in link labels, hard breaks after formatted
  text and literal AsciiDoc examples. Use `-o -` to preview the result.
  A complete `<div>` with plain text and no attributes imports as a paragraph
  without a raw HTML warning.
  With `--variant commonmark`, acdc warns about tables,
  task lists, GitHub alerts and footnote definitions. Review any HTML that
  acdc flags and keeps as literal text, including HTML in image descriptions.
  acdc warns about invalid web addresses and keeps them as text.
  If a list or quote exceeds the default block depth, acdc keeps the excess
  nesting as literal Markdown and issues a warning. GFM imports also warn about
  ordered tasks, duplicate footnote labels and references inside footnotes.
  Enable `import-markdown` when building from source.
- `acdc parse --timings` and `acdc convert --timings=detailed` report parser
  stages on stderr, including time spent before a parse failure.
- `acdc convert --timings` reports elapsed time and call counts for each
  selected extension across all inputs. Use `--timings=detailed` to see
  individual callbacks.
- Timings default to integer nanoseconds. Add `--human-readable` to
  `--timings` or `--timings=detailed` to display durations in ns, µs, ms or s.

### Changed

- In both modes, `acdc convert -a user-home=HOME@` lets the document
  change or unset `user-home`. Omit `@` to lock the value in any safe mode.
  Use `-a user-home!` to restore the locked safe-mode default.
- In both modes, repeated `-a` flags keep the first position and last
  value of each spelling before the CLI resolves case and modifiers. Both
  `-a !name=@` and `-a name!=@` supply a soft unset.

- Use `-a max-attribute-value-size=4096` to limit each revision field to
  4096 bytes. Use `-a 'revdate!'` to suppress the revision date or
  `-a '!revdate=@'` to let the revision line supply it.
- For a missing or blocked include, `acdc parse` reports the source
  columns of the original directive in the header, body and warnings
  about overridden revision fields. In Asciidoctor mode, this also
  applies to an include inside `ifdef::` or `ifndef::`.
- In HTML, revision fields and aliases preserve text such as `<Enter>`
  and `A&copy`. A soft default such as `-a 'key=<kbd>K</kbd>@'` keeps
  its markup until the document replaces the value.
- A section after a callout or nested definition stays in the table of
  contents when a blank line separates it from `[discrete]`.
- In Asciidoctor mode, `[title=None]` above the document title keeps the
  author and revision. With `:v: None`, `[title={v}]` also keeps a
  `leveloffset` after the author. Draft treats `None` as a block title.
- Write `{revremark}` to display a link, cross-reference, footnote, or menu.
  A URL in the remark can take a label or path from the body, as in
  `{revremark}[Read]` or `{revremark}/more`. To link to an ID from the
  remark, use `<<{revremark},Read>>`. Use `icon:{revremark}[]` for an
  icon name with spaces. If the remark contains `guide.html[Read]`,
  write `link:{revremark}` to display the link. Text after the label
  stays outside the link. With `:v: pass:q[jane@example.org[Help]]`,
  `mailto:{v}` links the word Help. If `{label}` is empty,
  `<<overview,{label}>>` uses the target's default text. Use
  `mailto:[Share,Read this]` to set a subject without a recipient.
- With `:x: link:guide.html[Read]`, `{x}__now__` displays the link
  followed by italic text in Asciidoctor mode. In Draft, use
  `subs="quotes,attributes,macros"` for the same result. Run
  `attributes` before `macros` if a reference supplies either bracket
  of a `mailto:` link.
- When `quotes` runs before `attributes`, `{label}*next*` keeps the
  asterisks even if the value ends in punctuation. Write
  `{label} *next*` or `{label}**next**` to make next bold.
  With `:prefix: ENV_` and `:name: HOME`, `_{prefix}{name}_` keeps
  all of `ENV_HOME` in italics when `quotes` runs before `attributes`.
  In `xref:system:[]`, the empty label uses the reference text of
  the `system:` anchor. In `xref:system:[Read]`, `stem:[Read]` is a formula.
  With `:id: pass:q[ENV_]`, `xref:{id}[Read]*next*` keeps Read as the
  link label and displays next in bold.
  With `:v: pass:q[D]` and `subs="attributes,quotes,macros"`,
  `*See*{v}a@docs.org` keeps the asterisks and links `Da@docs.org`.
  Write `*See* {v}a@docs.org` for a bold word before the link.
- In `_A_[#key]#now#`, the ID belongs to now and `<<key>>` links to it.
- With `:v: pass:p[x +]` and `:b: prefix {v} suffix`, `{b}` starts
  a new line after x.
- To complete a character reference such as `{v}copy;` from
  `:v: pass:q[&]`, use `subs="attributes,specialchars,replacements"`.
  A second attribute can supply the rest of the reference and the text
  that follows it. Empty values such as `:gap: pass:q[]` can occur
  between the two parts.
  Add `macros` after `replacements` to link a URL after the reference,
  as in `{amp}https://docs.org` with `:amp: pass:q[&amp;]`.
- In `:v: pass:q[guide.html[#key]__go__]`, `[#key]` sets the ID of the
  italic text. Use `:v: pass:q[guide.html[Read]]` and `link:{v}` to
  make Read the link label. To include a closing bracket in an
  `xref:` label, write `\]`. An image or icon label can contain a
  literal opening bracket. With `:gap: pass:q[]` and
  `subs="quotes,attributes,macros"`, `link:{doc}[.red]{gap}__yes__`
  keeps `.red` as the label and displays yes in italics.
  With `:label: pass:q[[.blue]*Guide*]`, `link:guide.html[{label}]`
  keeps the `blue` role on the bold label. A label can also include
  an inline image or a keyboard shortcut.
  When `pass:q[...]` supplies the URL in a revision field, use a space
  after a preceding URL, as in `https://example.org[Site] {revremark}[Guide]`.
  Without the space, the field stays plain and a following anchor or
  footnote keeps its label.
  With quotes before macros, `{revremark}__today__` links the URL and
  italicizes `today`. A single underscore stays in the URL.
  In `link:https://{host}/system:linux/image:logo[Hi]`, the URL stays
  plain and the image keeps its alt text. The same rule applies to icons,
  index terms, and user interface macros. A path such as `pass:normal/dir`
  stays in the link target.
  Without a label, `link:https://{host}__now__` shows the literal
  `link:` prefix and italicizes `now` even if `host` is empty.
  A path such as `/~name` can come before the italic text.
  In `link:https://{host}/~name@example.org`, the tilde separates
  the plain URL prefix from the email link `name@example.org`.
  A leading `__` stays in the address unless a matching `__` closes
  the italic text. A slash before the address keeps it plain.
  With `:empty:`, `\https://{empty}**here**` keeps the backslash and
  displays `here` in bold. A label such as `[Go]` removes the backslash
  even if a path or a second span comes before the label.
  If a reference leaves a URL without a host, acdc shows the URL
  and label as text. The next link still works with either order of
  `macros` and `attributes`.
  Use `irc://{host}#room[Join]` to label an IRC link. A query can
  follow `irc://` even when the host is empty.
  When `{host}` is empty, `\https://{host}?[Read link:doc[Next]]`
  keeps the URL literal and links Next. An ellipsis after a host
  still follows the selected substitution order.
  With `macros` before `attributes`, `\link:https://{host}[Read]`
  keeps the backslash and links Read. Use `\https://{host}[Read]`
  to display the URL and label as text.
  With `:code: pass:q[*here*]` and `subs="attributes,macros,quotes"`,
  `\https://{code}[.blue]__new__` hides the backslash and applies
  `blue` to the italic word `new`.
  With `quotes` before `macros`, `https://{host}__now__[.b]_item_`
  links only the URL. Both words are italic. Only `item` has the role `b`.
  In `{revremark}[[key,Label]]`, `<<key>>` resolves to `Label`. Use
  `{revremark}[Label]` to give the URL a label instead.
- Nested attributes keep their substitution order. To preserve the
  underscores in `_jane_@example.org`, define `:user: _jane_` and
  `:name: pass:q,a[{user}]`, then use `{name}@example.org`. A trailing
  ` +` in a field can end a line. A plus between words or before the
  closing bracket in `guide.html[See +]` stays literal. For a break at
  the end of a link label, use `:label: pass:p[See +]` and
  `link:guide.html[{label}]`.
- An email address can start or end inside a formatted value. For
  `:recipient: pass:q[jane@intranet]`, use
  `mailto:{recipient}{query}[Support]`. Set `:query: ?subject=Help`
  or leave `:query:` empty. To start a separate address after a link,
  image, keyboard shortcut, button, or menu, insert a space.
  With `subs="attributes,specialchars,macros"`, add
  `replacements` before `macros` to link a name containing `&`.
  With `:user: pass:q[Q]`, `{user}@docs.org_test@example.org` leaves
  `Q@` plain and links the full address `docs.org_test@example.org`.
  With `:name: pass:q[*Guide* jane]`, `{name}+tag@example.org` shows
  Guide in bold and links `jane+tag@example.org`. An empty attribute
  between parts of an address keeps them in the same link.
  To include a prefix such as `j_ane` in `{revremark}_a@example.org`,
  run `attributes` before `macros`. With `subs="macros,attributes"`,
  `{revremark}.a@example.org` links only `a@example.org`.
  A separate `+`, `%`, `-` or `.` from an attribute can precede an address.
  With `:sep: pass:q[-]`, `a@docs.org{sep}b@docs.org` links each address
  separately. In `\image:a[A \] B]-a@b.co` or `pass:[doc]-a@b.co`,
  the link goes to `a@b.co`.
  With `subs="attributes,macros,quotes"` and `:host: pass:q[example.org]`,
  `link:doc[Help]__doc__-a@{host}` italicizes `doc`. Only Help is a link.
  With `:p: pass:q[R&]`, only `D@example.org` links in `{p}D@example.org`.
  With the default substitutions, use `pass:c[R&]` to include `R&`.
  Escaping the ampersand twice starts a new address after it.
- With `subs="attributes,macros,quotes"` and `:user: pass:q[jane@ex.org]`,
  `_{user}_` displays the address in italics. With `:empty: pass:q[]`,
  `a@ex.org{empty}*Next*` links the address and makes Next bold.
  In the same order, `*See*{empty}link:doc[Hi]` keeps See bold before
  the link. In `#Hi#_now_`, Hi stays highlighted before the italic text.
  With `replacements` before `macros`, `sam@example.org...jane@example.org`
  links both addresses and displays an ellipsis between them.
  With the default substitutions and `:email: jane@example.org`,
  `{email}__now__` links the address and makes now italic. With
  `:f: pass:q[*x*]`, `{f}-{empty}a@b.co` links just `a@b.co`.
- In `\link:doc[{name}<Enter>]`, the angle brackets remain visible
  when `{name}` supplies formatted text. To display an address without
  a link, write `\jane@{host}` or `\<{url}/guide>`.
  With `:p: pass:q[*here*]`, `\mailto:{p}https://b.org[Two]` keeps
  the backslash and the bold word here. The URL links the word Two.
  In `\mailto:{p}footnote:[Note]`, the word here stays bold and the
  footnote appears after it.
  With `subs="macros,attributes"`, the image in
  `link:{revremark}image:logo[Hi]` keeps its label. If an attribute
  supplies part of the word `image`, the link keeps the label.
  In `mailto:{mail}.image:logo[Hi]`, the address stays plain and the
  image keeps its label. Use `mailto:{mail}[Write]` to link the address.
  In `{mail}xref:book.adoc[Guide]`, the address stays plain and Guide
  links to the book. A footnote or anchor can also follow the address.
  An automatic email link ends at a domain suffix of at least two
  letters. `jane@docs.42.net` links, but `jane@ex.co9` and `pkg@1.2`
  stay plain. Use `mailto:pkg@1.2[Version]` to link the version.
  With `:host: pass:q[example.org]`, `\https://{host}[*hot*]` displays
  the address and the bold word hot inside brackets.
  With `:part: pass:q[a b]`, `\https://docs.org/{part}__yes__`
  displays yes in italics. A link after `{part}` also works.
  In `\https://docs.org/{part}/jane@ex.org`, the address stays plain.
  Use a space instead of the slash before `jane` to link the address.
  A suffix such as `_tag` keeps `jane@ex.org_tag` plain. With
  `subs="macros,attributes"`, `jane@ex.org{tail}` links the address
  before adding the value of `{tail}`.
  To link the second URL in `\https://a.org[One]https://b.org[Two]`,
  insert a space before `https://b.org`.
  With `subs="macros,attributes"`, a `]` from a reference stays inside the
  mail label. Write the closing bracket directly in the paragraph.
  In the same order, set `:query: ?subject=[INFO]` and use
  `mailto:u@example.org{query}[Write]` to keep `[INFO]` in the subject.
  A backslash before `mailto:` displays the complete macro as text.
  In `\https://{host}[[key,Guide]]`, `<<key>>` links to the anchor
  and displays Guide. To use `[[{id}]]` after an escaped address, put
  `attributes` before `macros`. With `:file: pass:q[doc[#key]__next__]`,
  `\image:{file}[More]` displays the macro with next in italics.
  In `footnote:{name}[[key]]`, `<<key>>` links to the inline anchor.
  In Asciidoctor mode, `\https://{host}[#key]++text++` puts the ID on text.
  With `:label: [.red]`, `link:doc{label}++text++` links `.red` and keeps
  text outside the link. Write `[{role}]++text++` to give text a role.
- Escaped images, icons and links keep label formatting. For example,
  `\image:logo[Hello \] *world*]` displays the macro with world in bold.
  In these labels, put `specialchars` before `macros` in `subs` to link a URL
  inside angle brackets.
  If the target comes from a formatted attribute, the label keeps its
  own formatting, including text after `\]`.
- An icon in a link or anchor label keeps its closing bracket. Write
  `link:page[icon:flag[Label\]]]` to put the icon inside the link.
  An incomplete `anchor:` also leaves images and links visible.
  In `<https://{host}[Open and link:doc[Next]`, the incomplete URL
  stays visible and Next links to `doc`.
  A complete label can follow a formatted revision field in a quoted URL.
- With `:label: pass:q[one \] two]`, `link:doc[{label}]` displays
  `one ] two` when `attributes` precedes `macros`. Reverse the order
  in `subs` to keep the backslash.
- An empty reference in `stem:{empty}[x]` leaves `stem:[x]` as text.
  Write `stem:[x]` directly for a formula.
- Formatted attributes keep query parameters in link and image paths.
  With `:file: pass:q[report@2x.png[Chart]]`, write `image:{file}` for
  the image or `\image:{file}` to display the macro as text.
  The same form works with spaces, as in `:file: pass:q[my photo.jpg[Caption]]`.
  In `\image:{file} and link:page[Go]`, the link still works when
  `:file: pass:q[my photo.jpg]` supplies the filename.
  Keep the label next to the filename. A space before `[Caption]` in
  `:file: pass:q[my photo.jpg [Caption]]` leaves the image as text.
  With `:gap: pass:q[]`, `\icon:flag {gap}[Hi]` displays the backslash.
  Remove the space before `{gap}` to display `icon:flag[Hi]`.
  With `:name: pass:q[*here*]`, `\image:{gap}{name}[Hi]` displays
  `image:` and `[Hi]` around the bold word here.
  To include an image size, use `:file: pass:q[my photo.jpg[Caption,80,60]]`.
  A closing `]` ends a bare URL but can be part of an `xref:` filename.
  For a filename with spaces or tabs, define `:page: pass:q[my guide.adoc]`
  and write `xref:{page}[Guide]` or `xref:C:/docs/{page}[Guide]`. To use
  `link:{page}[Read]`, set `subs="macros,attributes"` on the paragraph.
  Use `xref:{page}[Guide][[key,Hi]]` to put an anchor after a link.
  Without `[Guide]`, the anchor still works and `xref:{page}` stays text.
- Paragraphs with many escaped image, icon, or cross-reference targets
  before a formatted value and an invalid label parse faster.
  This also applies to incomplete `image:{site}` targets when
  `{site}` supplies all or part of a URL.
  Long paragraphs with many unfinished cross-references or footnotes
  also parse faster.
- To set image dimensions from a revision field, use a value such as
  `Picture,120,90` with `image:photo.png[{revremark}]`. Run `attributes`
  before `macros` for the commas to separate the width and height.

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
