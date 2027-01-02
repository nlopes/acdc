# Changelog

All notable changes to `acdc-parser` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Breaking changes

- In Draft mode, use `def::name[value]` and `undef::name[]` for conditionals
  and includes. Use `:name: value` for prose. Directives run before parsing,
  even inside comment blocks. Escape a directive with a backslash to keep it
  as text. Include `leveloffset` changes heading levels without adding lines
  to `ParseResult::preprocessed_source()`.

- Match `Error::kind()` against `ErrorKind` and use `Error::location()` in
  place of `source_location()`.
- An `Error` message no longer repeats its cause, such as the I/O error text.
  Read the cause from `std::error::Error::source()`. `error_message()`
  returns the message and its causes in one line, and reporters such as
  `anyhow` and `miette` print the whole chain.
- Enum `FromStr` implementations return `ParseEnumError` for unrecognized
  values. In 0.11, `SafeMode` and `StemNotation` returned `String`. Call
  `to_string()` on the error to get the same message. `AdmonitionVariant`
  returned `acdc_parser::Error`. `?` converts `ParseEnumError` into
  `acdc_parser::Error` with kind `ErrorKind::InvalidValue`.

- Store `Options` and `OptionsBuilder` without lifetime parameters. Use getters
  to read settings and `into_builder()` to change them. Pass a boolean to
  `with_strict` and `with_timings`. Use `Options::from_attributes` for application
  overrides. Use `parse` or `parse_inline` in place of `Parser`.

- `OptionsBuilder::build()` and `Options::from_attributes()` now return
  `OptionsError`. Match `OptionsError::InvalidAttribute` to read the attribute
  name, rejected value and expected format. Use `?` to propagate it as
  `acdc_parser::Error` with kind `ErrorKind::InvalidAttribute`.

- Read parsed trees through `ParseResult::document()` and typed `ast::*Ref`
  handles, not public fields. Match `BlockKind` and `InlineKind`, and read
  content through `ContentRef`. See "Migrating from 0.11" in the README.
- Read block metadata through `metadata()` on `BlockRef` or any block view.
  It returns a `BlockMetadataRef` with the ID, anchors, attributes, roles,
  options, style, title and caption. Quote and verse also have `attribution()`
  and `citetitle()`.
- Many public types, methods and enum variants are renamed. For example,
  `TableColumn` is now `TableCell`. The README migration table lists every
  rename.
- Remove the `pre-spec-subs` and `setext` features from your dependency.
  Select language rules with `CompatibilityMode::Asciidoctor` (the default) or
  `CompatibilityMode::Draft`. Only Asciidoctor mode parses setext headings.
  Block `subs=` works in every build.
- Replace `substitute()` and `substitute_attributes()` with
  `attributes.substitute_attributes(text)` on a `DocumentAttributesRef`.
  Missing names stay in the text. For position-dependent values and errors
  on missing names, use `CompatibilityMode::try_substitute_attributes()`.
- Use `TableRef::presentation()` in place of `Table::presentation()` and
  `TablePresentation::from_attributes()`. It returns the frame, grid and
  stripes at the table's source position directly. Read local declarations
  through `table.metadata().attributes()`.
- `strip_quotes` is removed. Attribute lists already remove their delimiters.
- To keep the original input on failure, store a `String` or `Box<str>`
  instead of `OwnedSource`.
- Format `SafeMode` with `Display` in place of `name()`. Compare modes directly
  in place of `level()`. The `safe-mode-level` document attribute still uses
  0, 1, 10 and 20.
- `Location::validate()` is removed. Check inclusive byte ranges against
  the corresponding source. `Location::byte_len()` returns `None` across files.
- Replace `BlockMetadata::is_default()` with `metadata().attributes().is_empty()`
  to check for attributes. Read the section ID and kind with
  `SectionRef::effective_id()` and `kind()` in place of
  `Section::generate_id_string()` and `SectionKind::from_style()`.
- Use `CaptionKind::for_block()` or `ParagraphRef::caption_kind()` in place
  of `CaptionKind::for_delimited()` and `CaptionKind::for_style()`.
- `ICON_SIZES` and `UNNUMBERED_SECTION_STYLES` are removed. Check the declared
  `IconRef::size()` against your backend's sizes. Read `SectionRef::number()`
  to see whether a section has a number.
- Use `Substitution::NORMAL`, `Substitution::HEADER` and `Substitution::VERBATIM`
  in place of the crate-level constants.
  `Substitution` is now `Copy`. In place of `BlockMetadata::uses_substitution()`,
  read the `subs` attribute, resolve its specification against the block
  defaults and check the resulting list. An absent `subs` keeps the defaults.
- Read role and option tokens through `TokensRef`. `is_present()` tells absent
  from explicitly empty.
- `ElementIdRef::location()` returns `None` for generated section IDs.
- Admonition native JSON records the source form, `paragraph`, `indented` or
  `delimited`, and a delimited block's actual opening delimiter. Read it with
  `AdmonitionRef::form()`.
- Image alt text, tooltips, UI labels, credits, custom captions and reference
  labels are now parsed inline content. Read inline images through
  `InlineImageRef` and block images through `ImageRef`.
- Typography replacements now produce symbol nodes. Character references
  produce `InlineKind::CharacterReference`. Render them without applying the
  replacements again.
- A video has one `source` instead of `sources`, read with `VideoRef::source()`
  and written as `source` in native JSON. Read the provider from `poster`, not
  the `youtube` and `vimeo` booleans.
- `pass:c[...]` attribute text and raw inline text now stay unencoded. Apply
  their kept substitutions in the converter, through
  `DocumentAttributeValue::parts()` and `RawRef::text_part()`.
- Native JSON changes shape. Content fields are inline arrays, and attribute
  presence and unsets are `true` and `false`. See the README's native JSON
  migration.
- The owned tree is no longer public: `Block`, `InlineNode`, `Paragraph` and
  the other node types, with their constructors and setters. Read documents
  through the `ast` views. `BlockKind` and `InlineKind` have one variant per
  kind, such as `BlockKind::DelimitedListing`. Shared values, such as
  `Location` and the enums that `ast` reads, stay at the crate root. Native
  JSON is unchanged.
- The eight formatting span types read as one `InlineKind::Formatted`. Branch
  on its `FormatKind`, and read span roles as tokens with
  `FormattedRef::roles()`.
- Inline content reads as one `ContentRef` type. It replaces `Title`,
  `Subtitle`, `Attribution`, `CiteTitle` and `Vec<InlineNode>` fields.
  Optional content reads as `Option<ContentRef>`, so absent stays distinct from
  empty. The `Role` and `AttributeName` aliases are removed.
- `Author::from_parts()` is removed: authors come only from parsing. Read them
  with `AuthorRef`.
- Documents are read-only. You can no longer build a `Document` or edit a
  parsed one, and `renumber_sections()` and `renumber_captions()` are removed.
  To change a document after parsing, register a tree processor: its
  `DocumentEditor` checks each edit and repairs footnotes and references, and
  `BlockBuilder` and `InlineSpec` build what it inserts. Otherwise, edit the
  source and parse it again. Read footnote definitions,
  references and TOC entries with `DocumentRef::footnotes()`, `toc_entries()`,
  `references()` and `reference(id)`.

### Added

- Use `OptionsBuilder::with_conceal_paths(true)` to hide host paths in
  `user-home`, `docdir` and `docfile` without changing include resolution.
  This option is specific to acdc.

- Documents with many short paragraphs, formatting spans, non-ASCII text,
  list items or code listings can use less memory while you keep the result.
  Lists with long lines can also parse faster. The read API and converters
  work as before.
- Parsing short paragraphs, hyphenated prose and tables with simple cells
  is faster. Documents with many headings use less memory for the table of
  contents and cross-references.
  Documents with many table cells, links, footnotes, cross-references,
  inline passthroughs or source listings use less memory.
- Share `ParseResult` and `ParseInlineResult` across threads with `Arc`.
  Both implement `Send + Sync`. Finish extension sessions before sharing.
- Use `with_timings(true)` and `result.timings()` to measure document or inline
  parsing. The result reports elapsed time as `Duration` values. Source-order
  extensions combine preprocessing and parsing in a single measurement.
  On failure, `error.timings()` includes the elapsed time in the failed
  stage. Stages that did not start have no duration.
- With timings enabled, `timings.processors()` reports calls and elapsed
  time per processor, including a processor that returned an error.
  During conversion, `PreparedDocument::prepare_timed_into` reports inline
  macro timings separately for each conversion.

- `CompatibilityMode::attribute_references(text)` returns the names and
  byte ranges of unescaped references without expanding them.
- `DocumentAttributesRef::has_document_assignment` tells whether the document supplied an attribute, including an explicit unset.
- Converters can use `CrossReferenceRef::has_links_in_generated_label()` to
  keep the captured target as the destination when an extension label contains links.

- Cross-references expose the external AsciiDoc source stem when their syntax
  identifies a source document. The target still contains the original external
  path and fragment for source navigation.
- The `asg` feature adds checked ASG export through `asg::export_document()`
  and `asg::export_inlines()`. `Profile::Acdc` extends the pinned upstream
  profile under `urn:acdc:asg:1`. Select it with the `_with_profile` variants.
  Unsupported content returns a typed error. `Profile::Tck` is the subset the
  AsciiDoc TCK compares: like the upstream profile, but it leaves out captions
  the parser generated instead of rejecting them.
- New reads include `ParseResult::conditionals()`,
  `DocumentRef::header_location()` and
  `DocumentAttributesRef::compatibility_mode()`.
- `OptionsBuilder::with_force_local_file_xrefs(true)` resolves file-qualified
  anchors locally in combined documents.
- The caller attribute `max-attribute-value-size` caps document-defined
  attribute values, in UTF-8 bytes. Secure mode defaults to 4096 bytes.
  Without a value, it sets a zero-byte cap. An explicit unset disables it.
  Shortened values keep the escaping rules of nested passthroughs.
- Include attribute lists accept quoted values, `options=`, open-ended
  `lines=` and `depth=`.
- Section levels follow `leveloffset` changes in plain files and nested
  includes, even when extensions read in source order. If you set
  `leveloffset` on an include, the previous offset resumes after it.
  A continued entry that consumes the include's offset leaves section levels
  unchanged. In Asciidoctor mode, Setext headings also honor the offset
  and warn about skipped levels.
- Setting or unsetting a header-only attribute such as `doctype`, `toc`,
  `doctitle` or `fragment` in the body produces a
  `WarningKind::HeaderOnlyAttribute` warning. Asciidoctor doesn't warn.
- `SectionRef::effective_id()` and `DiscreteHeadingRef::effective_id()` return
  a heading's ID, or `None` when it has none.
- In body text, `attribute-missing=warn` keeps undefined references and reports
  each one with its source location. Use `drop` to remove the reference or
  `drop-line` to remove its line. The default `skip` keeps the text silently.
- Attribute entries also honor `attribute-missing=drop` and `drop-line`.
  `drop-line` removes only affected lines after expansion. Retained lines
  keep their formatting and escaping rules, even across attribute references.
  Both policies keep the line break between surviving parts of an alias
  and remove the continuation backslash if the last line disappears.
- Hard continuations (` + \`) in formatted attribute values such as
  `pass:q,a[...]` produce a line break between the remaining lines.
- Nested passthroughs in attribute entries preserve literal references inside
  monospace and plus spans and use their declared substitution order. For example,
  `pass:q,a[{name}]` keeps asterisks in `name` literal. Aliases preserve
  escaping, link targets keep the original attribute values, and image data
  URIs retain their plus signs. Unsupported profiles warn at the declaration.
  Inline STEM formulas in formatted attributes keep their literal braces,
  including when `attribute-missing` is `drop` or `drop-line`.
  Nested emphasis preserves escaped plus signs. Passthroughs in formatted
  spans keep their text, roles and IDs. Large entries with many separately
  formatted passthroughs parse faster.
- In formatted attribute values, a nested passthrough can supply an anchor
  ID, an image filename or a mail address. Nested links keep literal labels.
- Formatted attribute labels keep their enclosing links and other macros.
  Their formatting cannot close an enclosing span. Spaces in their values
  prevent subscript and superscript formatting.
  Brackets that set a span ID or define an anchor in a formatted value
  stay with that span or anchor. A closing bracket in the value can end
  an image or icon label even if the label contains a literal opening bracket.
  Cross-reference labels preserve brackets inside formatted text. Footnotes
  in formatted attributes are numbered in reading order. An icon's text
  does not create a footnote.
  In Asciidoctor mode, use `pass:c,m[<<id,Label>>]` to apply special
  character substitution before macros and enable shorthand cross-references.
  An escaped closing bracket has the same value in text, targets and conditions.
  Formatting in an escaped URL label keeps its source location when a
  reference supplies the host. When a formatted reference ends an
  escaped URL with a space or label in its value, the following formatting
  and inline macros keep their own source locations.
  In `link:https://{host}/system:linux/image:logo[Hi]`, the URL stays
  plain and the image keeps its alt text. The same rule applies to icons,
  index terms, and user interface macros. A path such as `pass:normal/dir`
  stays in the link target.
  In an unfinished `link:https://{host}__now__`, the URL stays plain
  and `now` appears in italics even if `host` is empty. A path such as
  `/~name` before the span stays with the URL.
  In `link:https://{host}/~name@example.org`, the tilde separates
  the plain URL prefix from the email link `name@example.org`.
  A leading `__` stays in the address unless a matching `__` closes
  the italic text. A slash before the address keeps it plain.
  When both `attributes` and `quotes` precede `macros`, an empty
  `host` in `\https://{host}**here**` leaves the backslash in the text
  and keeps `here` bold. A complete label removes the backslash even
  if a path or a second span comes before the label.
  An empty reference such as `{revremark}` can leave a URL without
  a host. The URL and label stay in the text and the next link still
  works, even with `subs="macros,attributes"`.
  Use `irc://{host}#room[Join]` to label an IRC link. A query can
  follow `irc://` even when the host is empty.
  When `{host}` is empty, `\https://{host}?[Read link:doc[Next]]`
  keeps the URL literal and links Next. An ellipsis after a host
  still follows the selected substitution order.
  In `\link:https://{host}[Read]`, the link starts at `link:` and the
  backslash stays visible even when `macros` runs before `attributes`.
  After an escaped URL, a role such as `[.blue]` stays with its span.
  A closing bracket can still finish the escape when `macros` runs first.
  With `quotes` before `macros`, `https://{host}__now__[.b]_item_`
  ends the link at the host. Both words are italic. Only `item` has the role `b`.
  In `pass:[doc]-a@example.org`, only `a@example.org` becomes a link,
  even when the paragraph also uses a formatted attribute.
  With `subs="attributes,macros,quotes"`, an address that stays unlinked
  after a macro can still contain italic text.
  An email address stays plain after a slash, colon, or formatted span.
  Add a space to start an automatic email link. A suffix such as `_tag`
  prevents a partial link in `jane@ex.org_tag`. If the suffix comes from
  a reference, run `attributes` before `macros` to keep it with the address.
  After an escaped URL label, put a space before a second URL to link it.
  A bracket supplied after `macros` cannot start the second link.
  With `replacements` before `macros`, `sam@example.org...jane@example.org`
  links both addresses and displays an ellipsis between them.
  With `:user: pass:q[Q]`, `{user}@docs.org_test@example.org` leaves
  `Q@` plain and links the full address `docs.org_test@example.org`.
  A bracket inserted after macro substitution stays in the text of a
  `mailto:` label. Brackets in a later reference
  inside the recipient or query stay in the target. For example, with
  `subs="macros,attributes"` and `:query: ?subject=[INFO]`,
  `mailto:u@example.org{query}[Write]` uses Write as the label.
  An inline anchor after an escaped address keeps its ID and reference
  text. Run `attributes` before `macros` to use a reference in the ID
  or to supply the brackets. The label can expand after macros.
  In `footnote:{name}[[key]]`, the brackets define an anchor. Write
  `footnote:{name}[Note]` to define a footnote. In Asciidoctor mode,
  `[#key]++text++` keeps its ID after an escaped URL. Write the brackets
  directly before `++text++` to set a role or ID. The value inside them
  can come from an attribute. Brackets from `:label: [.red]` stay with
  the link in `link:doc{label}++text++`.
  A formatted span in an escaped image, icon, or cross-reference
  target keeps its own brackets.
  After an escaped image or icon with a formatted filename, formulas,
  buttons and links keep their own labels.
  A space before a label inside the filename leaves the image or icon
  as text. A following anchor keeps its ID and reference text.
  An empty formatted reference after that space keeps the backslash in
  `\icon:flag {gap}[Hi]` when `:gap: pass:q[]`.
  With `:name: pass:q[*here*]`, `\image:{gap}{name}[Hi]` displays
  `image:` and `[Hi]` around the bold word here.
  An escaped image, icon or link keeps the formatting in its label,
  even after a literal `\]` or a closing bracket from a later reference.
  Use `subs="specialchars,macros"` to activate `<<id>>` or `<https://ex.org>`
  in an escaped image or link label. With `subs="macros"`, both stay literal.
  When an attribute supplies `\]` in a label, `subs="attributes,macros"`
  displays `]` and `subs="macros,attributes"` keeps the backslash.
  A bracket in a formatted value can end a role list before the next span.
  An escaped macro can have formatting in both its target and label.
  With `:v: pass:q[*hello*]`, `\image:{v}[Hi \] *now*]` displays both
  words in bold.
  An icon inside a link or anchor label uses the first unescaped
  closing bracket. The enclosing macro needs its own closing bracket.
  An incomplete anchor leaves nested images and links visible.
  In `<https://{host}[Open and link:doc[Next]`, the incomplete URL
  stays visible and Next links to `doc`.
  A complete label can follow a formatted revision field in a quoted URL.
  Long paragraphs with many incomplete link or anchor labels that
  contain icons now parse faster.
  Paragraphs with formatted attributes and many unfinished image or
  link targets also parse faster. This includes repeated escaped targets
  before an invalid label, an anchor, or a formatted span.
  This also applies to incomplete `image:{site}` targets when
  `{site}` supplies all or part of a URL.
  Long paragraphs with many unfinished cross-references or footnotes
  also parse faster.
  An escaped plus before a reference stays on the same line.
- In Asciidoctor mode, formatted attribute values keep the original value
  of a reference even when its name uses different capitalization.
- Conditionals use the final author and revision fields after the header.
  Entries in an active conditional or an included file such as `author.inc`
  can supply values for the byline. A `[comment]` open block or a blank line
  from a `leveloffset` include ends a titled header.
  A one-word byline leaves `ifdef::lastname[]` false unless you set the
  surname explicitly. The document view still shows an empty surname.
- When an include is missing or blocked, the generated text or link
  covers the original directive in source locations. This applies to
  `DocumentRef::header_location()`, warnings for overridden revision fields
  and body content. In Asciidoctor mode, this includes directives inside
  inline conditionals.
- Inside a paragraph, an inline conditional or a wrapped line that looks
  like an attribute entry leaves later conditions unchanged. Insert a blank
  line before the entry to set or unset the attribute.
  A continued entry can start after a page or thematic break, a block anchor
  or an attribute list. This includes metadata that ends a paragraph attached
  to a list item. In Asciidoctor mode, it can also follow a Setext
  heading directly after a block. A heading inside a list continuation
  remains part of the list item. Entries can continue across an include or
  conditional.
- In Asciidoctor mode, conditionals after a compound block see attributes
  set or unset by plain files included in the block.
- A section heading before an example block stays a section heading,
  even if the opening fence is the right length for a Setext title.
- `OptionsBuilder::with_unknown_block_macro_warnings(true)` adds a
  `WarningKind::UnknownBlockMacro` warning for a paragraph that starts with a
  block macro line whose name acdc doesn't know, such as `pagelsit::posts[]`.
  The warning points at the line, also in included files, and the line still
  renders as text. It's off by default. Asciidoctor logs these lines only at
  debug level. Registered macro names are recognized even outside the
  contexts where they run.
- Applications can register extensions with `extensions::Registry`: block and
  inline macros, styles for listing and literal blocks, cross-reference
  rewrites and tree processors. Pass a processor or closure directly to a
  constructor such as `Extension::block_macro("greet", Greeting)` and call
  `RegistryBuilder::register`. Use `RegistryBuilder::replace_block_macro` to
  replace a block macro without changing its position or deferred processor.
  Each parse gets fresh processors. Inline macros
  get theirs on first use per conversion. Factory constructors such as
  `Extension::block_macro_with_factory` support processors that cannot be
  cloned or shared across threads. Processors can propagate
  I/O and edit errors with `?` through `ProcessorError`.
  Set `with_extension_registry(registry)` to run extensions through `parse`,
  `parse_file`, or `parse_from_reader`. For manual edits, call
  `Registry::start_session` and then `finish()`. A registry, its builder
  and its registrations are `Send` and `Sync`, so parallel parses can share
  one registry.
- Inline macros and generated blocks can combine literal text, strong text,
  emphasis and line breaks in one sequence. Custom converters can prepare
  these expansions with `PreparedDocument::prepare` and collect located warnings.
- Use `BlockBuilder::with_attribute` to set a single attribute without quoting
  commas in its value. Use `with_attributes` for AsciiDoc
  attribute lists.
- Block macros run as their blocks commit. Their attribute changes apply
  to later substitutions. In Asciidoctor mode, they also apply to later
  conditionals and includes. In unsafe mode, they can read relative local
  targets through the include loader, within the include byte limit.
  Asciidoctor 2.0.26 buffers compound bodies before it runs their macros.
- Register a closure or a `TreeProcessor` with `Extension::tree_processor`.
  Tree processors query the document through typed views and stable handles,
  and edit it with `BlockBuilder` and `InlineSpec`. Edits repair
  references, the TOC, footnotes and captions. Failed edits, target lookups
  and display preparation return `extensions::EditError`. `DocumentEditor::capture()` and
  `DisplayIntent` build caption and title links that follow renamed targets.
  Unlike Asciidoctor extensions, later attribute edits don't refresh captured
  titles. `DisplayIntent` and `DisplayLabel` can gain variants, so match them
  with a wildcard arm.
- `BlockContext::of()` classifies any block, so code that reads a parsed
  document can filter blocks as queries select them. A `[quote]` paragraph,
  for example, is a quote.
- Reference normalizers rewrite cross-reference targets before the parser
  resolves them. Each one sees the target and where its reference is written,
  in the included file for a reference inside an include, so it can rewrite
  targets relative to that file. `with_force_local_file_xrefs(true)` applies after
  them. They run before the reference catalog exists, so they can't tell
  whether a target names a local anchor. Register a `ReferenceNormalizer` with
  `Extension::reference_normalizer`.
- If recovery would drop content in which an extension already ran, parsing
  fails with a located extension error instead.

### Changed

- Draft `ifeval` compares decimal numbers exactly. Quote either operand to
  compare the text for equality. Unset references stay literal, so
  `ifeval::[{missing} != false]` now includes the guarded lines.
- In Draft mode, `ifeval` ignores a target and reports it as information.
  Quote values containing `&`, `|`, `(` or `)` to keep the expression valid.

- In Asciidoctor mode, a rejected `ifeval` opener leaves the following
  content in its surrounding context. Check `Warning::severity()` for
  nonfatal errors, including unmatched `endif` directives.

- Tree processors edit large documents with less temporary memory. Replacing
  many plain paragraphs and processing repeated `list-of` requests also take
  less time.

- The first ASG export for each schema takes less time.
- The `asg_schema_audit` example omits rejected values from error messages.
  Pass `--verbose` before any other arguments to include them.

- Searching inline content with `inlines().find_map(...)` can take less CPU
  when the search stops early.

- Preparing a document for conversion uses less time and memory when only a
  few blocks need generated labels or inline macro expansion. This also helps
  when every paragraph contains a macro directly in its text.

- When an include provider fails to open a file or URI, match
  `WarningKind::IncludeSource { target, error }` in place of `ContentRecovery`
  to read the resolved target and the provider's original error. The displayed
  warning and include fallback stay the same.

- Parsing tables and nested description lists uses less temporary memory.
- Keeping a document with admonitions or styled paragraphs open uses less
  memory.
- Parsing prose with contractions and short inline markup allocates less
  temporary memory.

- Parsing lists, tables, and paragraphs with simple formatting or Unicode
  text is faster. Documents with many headings or automatic links also
  take less memory to keep open.
- Parsing long lists and tables uses less peak memory. Documents with many
  short paragraphs, source listings, or links also parse faster.
- Keeping a parsed document in memory takes less space, especially when it
  has many sections, short paragraphs, list items, formatted spans, table
  cells, footnotes, or source blocks.
- The parser depends on `serde_json` only with the `asg` feature.
- The end of the document header depends on the compatibility mode.
  Asciidoctor mode ignores empty lines before the title, as Asciidoctor does.
  In Draft mode, the first empty line ends the header. This rule may change.
- Both modes normalize attribute entries as Asciidoctor does. `:TOC:` sets
  `toc` and `:First Name:` sets `firstname`. References and lookups ignore
  case. Unnormalized entries produce a `WarningKind::AttributeNameNotNormalized`
  warning. A line such as `:.name: value` is ordinary text.
- Both modes preserve the zero-width non-joiner (U+200C) and zero-width
  joiner (U+200D) in attribute entries and references. Names that differ
  only by a join control now identify separate attributes.
- In Asciidoctor mode, `ifeval` follows Asciidoctor 2.0.26 for quotes,
  missing attributes and numeric conversions. Use matching quotes for strings
  because unquoted words such as `high` and `low` both become zero.
  Neither mode evaluates arithmetic or functions.
- Recoverable include, directive and conditional problems now report located
  warnings and keep a usable document. Non-conforming manpage titles add a
  `WarningKind::NonConformingManpageTitle` warning.
- Include `leveloffset` values follow the compatibility mode. Asciidoctor mode
  matches Asciidoctor.
- AsciiDoc table cells keep their own footnotes, as in Asciidoctor.
  `DocumentRef::footnotes()` returns only the outer ones. Use
  `TableCellRef::footnotes()` for a cell's.
- References to the document use the `reftext` in effect at their position.
  Read it with `CrossReferenceRef::document_reftext()`.
- Parsing is faster for includes, nested blocks, author headers, documents
  with many warnings or `ifeval` comparisons, inline formatting and repeated
  table cells. Includes and short `lines=` and `tag=` selections allocate less.
- Parsing a book with many includes uses less peak memory when conditionals
  exclude most of each included file.

### Deprecated

- Both modes warn about closing heading markers. Use `== Title` instead
  of `== Title ==`. Draft shows the markers as text. Asciidoctor mode will
  stop stripping them when the AsciiDoc draft stabilizes.

- `toc2` now reports a deprecation warning. Use `toc=left` instead.

### Fixed

- Unused attributes before the next list item no longer restart numbering
  or appear in the text. An ordinary item can supply attributes and anchors
  to a block attached with `+`. When a blank line returns the continuation
  to the parent, put the parent block's attributes after the `+`.
  An ID or role between the first line of an item and `+` no longer
  creates a separate paragraph for ordinary text. Put the ID, role
  and any `.Title` after `+` to attach a separate paragraph.
  If the text starts with a space or tab, an adjacent list marker can
  start a nested list. Leave a blank line before the marker to
  continue the parent list. A delimiter after unindented text ends
  the list. A comment after the attributes can end the item.
- Consecutive `+` lines leave one literal `+` before paragraph text.
  A later `+` no longer attaches a separate delimited block.
  Indented text directly after `+` stays on the child item even when
  a blank line precedes the `+`. This also applies to callout lists.
- If several paragraphs in a nested list each follow a blank line and
  `+`, the outermost item gets the last paragraph. Each preceding
  paragraph goes one level deeper until it reaches the innermost item.
- A blank line between callouts in a nested list ends that list.
  The next callout starts a separate list and keeps its own attributes.
- A paragraph style before `+` applies to the first adjacent paragraph
  even if it starts with quote or image syntax.
- An anchor after a standalone description list stays with the following
  paragraph. A blank line before a comment separates lists even after a
  quote or a nested item.
- A line comment between `+` and an opening delimiter ends the list.
  An unused `[comment]` style on a list item, including a callout, no longer
  hides the next open block or prevents its directives from running.
  After an attached block, line comments before `[comment]` and `+`
  no longer expose conditional text from the next comment block.
  If the outermost list is a description list, `[comment]` after a
  line comment still hides the separate block that follows.
  A single blank line after `+` can precede the attached block's metadata.
  A blank line after a comment separates two groups of list attributes.
- A blank line after a line comment separates a pending description term
  from the next unindented paragraph. An indented continuation stops at
  the next term in the same list in Asciidoctor mode.
  A quote returned from a nested list stays with its definition.
- A document attribute entry directly after a `>` quote or a quoted
  paragraph with an attribution stays in the text. Leave a blank line
  before the entry to set the attribute.
- A blank `>` line before an attribution no longer erases the quote.
  Explicit paragraph styles such as `[comment]` and `[NOTE]` take
  precedence over `>` and quoted paragraph syntax.
  A `+` after a quote attaches the next block to the list item.
  A final block attribute line or `--` ends the quote even without a
  final newline. Attribution locations start at the first character of
  the author name after any extra spaces.
- Without a comma, a numeric revision such as `2026:Published` sets
  `revdate`. Write `v2026:Published` to set `revnumber` instead.
- A date such as `March 2026` can follow the author. Leave an empty line
  after the author to start the body. In Draft, only comments can separate
  the title, author, and revision. Put attributes used by the byline above
  the title. A block title, anchor, or attribute list in the author or
  revision position starts the first body block. A single-line conditional
  that emits only spaces or tabs ends the byline. A following attribute
  such as `:leveloffset:` still takes effect.
- With `:leveloffset: +1` above `= Title`, the title starts a section.
  A heading with `[discrete]`, `[float]`, or `[title=Example]` also starts
  the body. An offset after a Setext byline or within heading metadata
  applies once. Heading references keep their original attribute values.
  Asciidoctor mode ignores `[title=None]` above a document title.
  When `[title={v}]` reads `:v: None`, a `leveloffset` after the author
  also applies to the next section.
  Draft treats `None` as a block title. Quote `"None"` to use it as
  a block title in both modes.
- In Asciidoctor mode, underlined headings leave adjacent lists, block
  macros, and listing delimiters intact. An empty style such as `[,foo]`
  clears a preceding `[discrete]` style.
- After a callout or a definition inside a list item, a blank line
  separates `[discrete]` from the next section. Put the style and ID
  after the blank line to apply them to the heading.
- After a nested list in a description, leave a blank line before `+`
  to attach a paragraph such as `[[ref]]` followed by `== Heading` to
  the parent definition. One blank line after `+` keeps the attachment.
  Two blank lines let the heading start a section.
- When a definition inside a list item ends with `+`, a blank line and
  a comment, put the anchor after the comment to attach heading text to
  the parent item. This also works in a callout. A blank line after the
  anchor discards it and starts a separate section, even if a comment
  follows the blank line. Put the section ID after that blank line.
- In Asciidoctor mode, a blank line after `+` keeps the next item in its
  list. To return to a parent item in a nested list, leave a blank line
  on each side of `+`. The next list keeps its title, ID, and attributes.
  After a nested callout, a description or callout list stays with its
  parent even when a listing delimiter follows the item.
- If a delimited comment follows another comment in a bullet or numbered
  list, put the next block's attributes after the delimited comment.
  Two blank lines after attached metadata let the next heading or group
  of block attributes start outside the item. One blank line suffices
  after a comment between block attributes. In an outer definition,
  use one blank line before an anchor to keep the child list inside the
  definition or two to start a separate list. With one blank, the child
  keeps its role even when it reuses the previous list's delimiter.
- A thematic break marker must occupy the line. For example, `*** Next`
  starts a bullet, and `***` on its own produces a thematic break.
- References to `revnumber`, `revdate`, and `revremark` preserve special
  characters in text such as `Press <Enter> & wait`. A nested attribute
  such as `:label: A&copy` keeps its literal ampersand in emphasis and
  beside a path. A trailing ` +` creates a break at a line or paragraph
  end. A plus between words or before a link label's closing bracket
  stays literal.
  A value such as `pass:p[x +]` keeps its own line break when an
  alias or a revision field adds text on either side.
  When `post_replacements` runs before `attributes`, a plus added by
  `pass:q[x +]` stays literal.
- Formatted attributes keep their substitution order through aliases and
  revision fields. With `:part: _title_`, `pass:q,a[{part}]` keeps the
  underscores in a filename or email address. `pass:a,q[{part}]` displays
  the title in italics. In `pass:m,a[...]`, link targets and email addresses
  use the values in effect at the declaration.
- With `:literal: pass:[&copy;]`, `{literal}` supplies a character reference
  to the replacements step. An inline `pass:[&copy;]` stays raw. A character
  reference can span fields or surrounding text. With `:name: pass:q[copy]`,
  `&{name};` produces the copyright symbol.
  With `:v: pass:q[&]` and `subs="attributes,specialchars,replacements"`,
  `{v}copy;` also produces the copyright symbol. If you also set
  `:tail: pass:q[copy;X]`, `{v}{tail}` produces `©X`. With `:gap: pass:q[]`,
  `{v}{gap}{tail}` gives the same result.
  A URL after a character reference such as `&amp;` in a formatted
  value remains a link when `macros` runs after `replacements`.
- A formatted value can supply a link label, ID, or part of a URL or
  email address. For an ID, use `[[{revremark}]]` and
  `<<{revremark},Read>>`. If the remark already contains a link, write
  `{revremark}` to display it. Footnotes and emphasis remain visible
  in text used as a path. A URL in a remark can take a label, port,
  or path from the body, as in `{revremark}[Read]` or
  `{revremark}:{port}/more`. A remark such as `guide.html[Read]` supplies
  both the path and the label in `link:{revremark}`. Text after the
  label stays outside the link. With `:v: pass:q[jane@example.org[Help]]`,
  `mailto:{v}` links the word Help. A reference can supply either bracket.
  A path in `pass:q[...]` keeps literal braces. A label can combine
  emphasis with an escaped `\]`.
  With `:label: pass:q[[.blue]*Guide*]`, `link:guide.html[{label}]`
  keeps the `blue` role on the bold label. A label can also include
  an inline image or a keyboard shortcut.
  When `pass:q[...]` supplies the URL in a revision field, use a space
  after a preceding URL, as in `https://example.org[Site] {revremark}[Guide]`.
  Without the space, the field stays plain and a following anchor or
  footnote keeps its label.
  With quotes before macros, `{revremark}__today__` links the URL and
  italicizes `today`. A single underscore stays in the URL.
  In `{revremark}[[key,Label]]`, `<<key>>` resolves to `Label`. Use
  `{revremark}[Label]` to give the URL a label instead.
  Link and image paths keep punctuation in values such as
  `report@2x.png[Chart]`, even in escaped macros. Image and `xref:` targets
  accept a filename with spaces or tabs in a formatted reference, even
  after a drive letter or URL scheme.
  One reference can supply both the filename and label. In
  `image:{file}[After]` with `:file: pass:q[my photo.jpg[Caption]]`,
  the image uses Caption as its alternative text. The text `[After]` follows it.
  A closing `]` ends a bare URL but can be part of an `xref:` filename.
  An inline anchor or link after an `xref:` target keeps its brackets.
  In `xref:{page}[[key,Hi]]`, the target stays visible as text and
  `<<key>>` links to the anchor with the label Hi.
- An empty shorthand label in `<<overview,{label}>>` uses the target's
  default text. An empty recipient in `mailto:{recipient}[Share]` keeps
  the link, including any subject and body. In `mailto:[#key]__Email__`,
  the ID belongs to the emphasized text when quotes run before macros.
  The same rule applies to `anchor:{name}[#key]__Email__`.
  Both brackets must exist when `quotes` runs. With
  `:x: link:guide.html[Read]` and `subs="quotes,attributes,macros"`,
  `{x}__now__` displays the link followed by italic text. To supply
  the brackets of a `mailto:` link, run `attributes` before `macros`.
- With `subs="quotes,macros,attributes"`, the brackets in
  `link:doc[{role}]__now__` set the role of the italic text.
  Leave a space before a single formatting marker or its role list
  if a reference comes before it, even when the value is empty.
  When `attributes` runs before `quotes`, a word supplied by a reference
  also prevents a single marker before it from closing a span.
  With `:v: pass:q[D]`, write `*See* {v}` or `**See**{v}` for bold text.
  With `subs="quotes,attributes,macros"`, an empty reference between
  a link label and an italic span keeps the label on the link.
  With `:prefix: ENV_` and `:name: HOME`, `_{prefix}{name}_` keeps
  all of `ENV_HOME` in italics when `quotes` runs before `attributes`.
  In `xref:system:[]`, the empty label uses the reference text of
  the `system:` anchor. In `xref:system:[Read]`, `stem:[Read]` is a formula.
  With `:id: pass:q[ENV_]`, `xref:{id}[Read]*next*` keeps Read as the
  link label and displays next in bold.
- A highlight immediately after italic text keeps its role and ID.
  In `_A_[#key]#now#`, `<<key>>` points to the word now.
  In `#Hi#_now_`, Hi stays highlighted before the italic text.
- With `subs="attributes,macros,quotes"` and `:gap: pass:q[]`,
  `*See*{gap}link:doc[Hi]` keeps See bold. The link's source range
  starts at `link:` after the empty reference.
- Escaping a macro keeps the formatting of references in its target.
  In `\link:doc[{name}<Enter>]`, the angle brackets remain literal.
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
  An escaped address such as `\jane@{host}` stays plain.
- Expanding a reference cannot introduce a `stem:`, `asciimath:`,
  `latexmath:`, or `pass:` macro. Write the prefix directly.
- Run `attributes` before `macros` to link an address assembled from
  references. Both `bugs+{flag}@example.org` and `R&{department}@example.org`
  keep the complete recipient. Empty references inside a domain or before
  `@` no longer interrupt the link. A complete address in `pass:q[...]`
  stays plain inside emphasis. Use `pass:m[...]` to make it a link.
  With `subs="attributes,macros,quotes"`, the underscores in `_{user}_`
  can emphasize an email address. An empty attribute after an automatic
  link allows a following word such as `*Next*` to stay bold.
  An attribute that supplies punctuation before an address leaves the
  address visible as a link. Use `pass:c[R&]` for a prefix that belongs
  in the address and `pass:q[R&]` for a raw ampersand before it.
  Only a single escape at the macro stage joins the two parts.
  With `:name: pass:q[jane]` and `:gap: pass:q[]`,
  `{name}.{gap}doe@example.org` links the full address `jane.doe@example.org`.
  With `:user: pass:q[j_ane]`, `_{user}a@example.org` links the whole
  address, including both underscores. With `subs="macros,attributes"`,
  `{name}.doe@example.org` links only `doe@example.org`.
  With `:sep: pass:q[-]`, `a@docs.org{sep}b@docs.org` creates two
  separate links. Punctuation after an escaped image or icon stays
  outside the next address. With `:email: jane@example.org`,
  `{email}__now__` links the address before the italic text. A lone
  underscore stays part of the word and prevents the link. An automatic
  link after an empty reference starts at the address.
  To start a separate address after a link, image, keyboard shortcut,
  button, or menu, insert a space.
  An address in a file path or a name such as `José.Silva@{host}` stays
  plain text.
- Revision fields honor `attribute-missing` and `max-attribute-value-size`.
  With `drop-line`, a missing reference clears only its field. A revision
  line can set a field after a document unset or a soft caller unset.
  A locked caller unset keeps the field absent.
- With `attribute-missing=warn`, warnings in single-line conditionals
  point to the original reference. An unresolved include in the revision
  position no longer repeats the warning.
- The first colon in a revision date starts the remark, even inside
  quotes. To keep the time in the date, define `:stamp: Wed 31.12.2025, 12:34`
  above the title and write `{stamp}: Released {revdate}`.
  Attribute references expand once, in field order. In
  `{version}, {date}`, a leading `v` in the value of `version` stays in
  `revnumber`. In `Version 1.0, July 1, 2025,:Published`, `revdate`
  contains `July 1, 2025`. The comma before the colon is optional.
- Both modes keep `//` lines in delimited verse.
- Tables omit line comments even inside Markdown quotes. A `//-` line
  in an AsciiDoc cell no longer separates lists. Multiline cell locations
  account for escaped separators, doubled CSV quotes and omitted comments.
  A blank line inside a quoted CSV or TSV field no longer makes the first
  row a header. Cell locations skip the blank line after a header.
  AsciiDoc cells display escaped separators without the escape character
  when extensions read the document in source order.

- A line such as `:.x: value \` stays ordinary text. The next block
  delimiter still takes effect, so entries inside a listing cannot
  change later conditionals.
- Lines such as `:flag: yes` inside a paragraph no longer change later
  conditionals. Leave a blank line before the entry to set the attribute.
- Section headings honor normalized attribute names such as
  `:LevelOffset: 1` and `:LevelOffset!:` in both modes.

- Inline `stem`, `asciimath` and `latexmath` formulas expand references inside
  `pass:a[]`. Backticks keep their contents inside the formula. A single plus
  can close a passthrough before `pass:[]`. An escaped plus span keeps the
  next adjacent plus literal.

- In Asciidoctor mode, listings after a table in a compound block keep
  literal `//` lines even when a list precedes the table.
- In Asciidoctor mode, verse blocks and indented literal paragraphs keep
  `//` lines. Ordinary paragraphs omit comments from includes and conditionals.
  `ParseResult::preprocessed_source()` now retains adjacent comments outside
  buffered tables. Use `ParagraphRef::source_text()` for the paragraph body.
  Trailing comments after a description term with no definition stay outside
  the section and document source ranges. Indented literal paragraphs
  attached with `+` keep list markers as text.
- In Asciidoctor mode, an attribute entry in a quote, example, sidebar,
  or open block takes effect for conditional and include directives after
  the block closes. Entries in verse and comments have no effect. A fence
  written inside verse no longer exposes directives in a later comment.
- Expanding inline macros preserves section reference categories and numbers.
  Losing a category could cause checked ASG export to fail.
- Inline and block images accept `data:` URIs in both modes.
- Invalid inline anchors such as `[[1abc]]` stay literal in paragraphs and
  headings. Generated heading IDs include that text, as in Asciidoctor.
  acdc also warns at the invalid ID so you can correct it.
- Both modes preserve Unicode spaces at line ends in the main document and
  all include selections, including `lines=`. Changing LF to CRLF no longer
  splits a paragraph at a line that contains only a no-break space.
  Asciidoctor mode trims trailing carriage returns, vertical tabs, form feeds,
  and NUL characters. Draft preserves them. Both modes treat CRLF as one line ending.

- In both modes, `with_default_attribute("user-home", value)` lets
  the document change or unset the value. Use `with_attribute` to lock it.
  A caller unset restores the locked safe-mode default.
  When you reuse a header snapshot with `build_with_document_attributes`,
  a document unset keeps `user-home` unset until the document sets it again.
- In both modes, `OptionsBuilder` ignores case in attribute names. The last
  value wins within each set of overrides or defaults.
- `assignment()` and `is_explicit()` recognize the exact names returned by
  `assignments()` for mixed-case flags such as `backend-MyBackend`.
  Use lowercase backend names to make the flags available to `ifdef`.

- Extension edits and normalization preserve both source locations in duplicate ID
  warnings, including conflicts with generated discrete heading IDs. Removing a
  conflicting definition clears its warning.
- Deeply nested inline markup keeps its remaining content as text and reports
  a warning after eight levels. Blocks nested beyond 12 levels return a located
  parse error. Both modes use these defaults. Callers can set either limit
  independently with `with_max_inline_depth` or `with_max_block_depth`.
- A bare URL followed by many unclosed `(` now parses in linear time. Deeply
  nested parentheses in a bare URL no longer overflow the stack.
- A paragraph with many unclosed `[`, such as URL or `link:` macros missing
  their `]`, no longer takes cubic time to parse.
- Inline formatting after a comment now points to the correct line when
  removing the comment shifts the text that follows it.
- Section reference locations include the complete heading when its title
  ends in formatted text or a passthrough.
- Unpaired backticks no longer cause a panic or change adjacent text when a
  block substitutes attributes before quotes, including with `subs=attributes`.
- Blocks and inline text inside Markdown-style quotes report their positions
  on the marked lines. If a heading interrupts a quote, the warning points
  to that heading. Nested description lists inside these quotes keep their
  list structure, as in Asciidoctor.
- Safe and Server modes check the resolved local include path before reading it
  on Windows. An include that still falls outside the base directory is skipped
  with a warning.
- Block and inline media macros accept Windows drive paths such as
  `image::C:\media\cover.png[]`.
- Attribute entries and references now match Asciidoctor more closely.
  `:foo:bar`, for example, is now text. An unset with trailing text, such as
  `:!foo: ignored`, now also unsets `foo` for `ifdef` and `ifndef`. It adds a
  `WarningKind::UnsetAttributeValue` warning. Asciidoctor doesn't warn.
- Sections, lists and description lists now match Asciidoctor more closely.
  Read grouped description terms with `item.terms()` and `item.definition()`.
- Titles, alt text, captions, credits and UI labels now keep formatting,
  escapes and empty values. Inline image `title=` sets a tooltip, and block
  image `title=` sets a caption.
- In an untitled document, the first section can start at any level if only
  `//` lines or `////` blocks precede it. After a `[comment]` paragraph or
  open block, skipping level 1 produces a warning. An explicit document
  title counts even if its text expands to an empty string. The `doctitle`
  attribute counts only if it is nonempty after substitutions, including
  nested passthroughs. Set `fragment` to allow any starting level.
- Section level warnings point to the heading, even when its anchor is in
  the file that includes it.
- Block attributes, anchors and titles before a comment now apply to the next
  block. Stacked anchors select the last ID, as in Asciidoctor.
- Explicit substitution order is now kept. Unsupported passthrough and STEM
  settings add a warning. STEM defaults to AsciiMath for absent, empty or
  unknown notation.
- `link:` macros accept custom schemes. Image and audio filenames accept
  quotes.
- Tables now match Asciidoctor more closely, including `[cols=3]` and row
  spans. A table without an exact closing delimiter reports a warning. Column
  widths above 4,294,967,295 warn and use width 1.
- Keyboard macros with deeply nested brackets no longer overflow the stack.
- Link, URL, and image macros with deeply nested brackets in their text no
  longer overflow the stack.
- Source locations and warnings now point at the authored source, including
  includes, table cells and callout markers. Nested list IDs set with
  `[id=...]` keep their locations inside compound blocks.
- The warning for an anchor ID with whitespace, such as `[[not an anchor]]`,
  now points at the ID inside delimited blocks and AsciiDoc table cells.
- Roles split only on spaces, tabs and line breaks, as in Asciidoctor. Other
  Unicode spaces, such as a no-break space, stay inside the role. This also
  applies to passthroughs such as `[red underline]++text++`. acdc trims
  surrounding whitespace on bare inline roles and trailing whitespace on
  unquoted `role=` values, where Asciidoctor preserves no-break spaces.
- Adjacent matching table delimiters produce an empty table without a warning,
  as in Asciidoctor.
- An escaped `endif` directive, such as `\endif::[]`, now stays as text
  without its backslash, as in Asciidoctor.
- `SectionRef` handles can be compared and hashed by node identity, including
  separate occurrences of the same included section. `TocEntryRef::records_heading`
  matches a TOC entry to its section across source-file boundaries.
- With `sectids` unset, sections and discrete headings without an explicit ID
  have no ID, as in Asciidoctor. References to them stay unresolved. Their TOC
  entries have an empty ID. Setting `sectids` again restores generated IDs.
- Discrete headings now register their generated IDs, so references to them
  resolve. Duplicates get number suffixes, as in Asciidoctor. `BlockRef::id()`
  returns these IDs with `IdOrigin::Generated`, as for sections.
- Discrete heading IDs now use `idprefix` and `idseparator`.
- An anchor that ends a heading, as in `== Title [[id]]`, now sets the
  heading's ID, as in Asciidoctor. This works with or without `sectids`, and
  for discrete headings. `[[id,text]]` also sets the reference text.
- As in Asciidoctor, inline anchors such as `[[alt]]` in `== [[alt]]Title`
  provide URL fragments only. In document titles, subtitles, section titles
  and discrete headings, these anchors no longer supply cross-reference
  targets or labels. Use the primary ID for cross-references.
- A document title such as `= Guide [[top]]` now sets the document ID.
  As in Asciidoctor, a preceding ID wins and `<<top>>` uses the document
  title or header reference text, ignoring a label in the trailing anchor.
- In Asciidoctor mode, `== Heading [[id]] ==` now has the title `Heading`
  and ID `id`. Draft keeps closing markers as title text.
- Equivalent constrained and unconstrained formatting in a title reference
  matches the same heading. For example, `<<Using **Tools**>>` reaches
  `== Using *Tools*`. Plain text and formatted text remain distinct.
- References by title, such as `<<Heading Title>>`, now resolve to discrete
  headings, as in Asciidoctor. A discrete heading with reference text, from
  `reftext` or `[[id,text]]`, matches that text, not its title. The first
  matching section, heading or block wins.
- References such as `<<Block Title>>` now find a titled block with an ID.
  An explicit `reftext` takes precedence over the title, as in Asciidoctor.
- On Windows, the `Unresolved directive in <file>` text left for a missing
  nested include now names the file with `/` separators, as Asciidoctor does,
  so the output no longer depends on the platform.
- The content of a single-line `ifdef` or `ifndef` can contain square brackets,
  as in `ifdef::foo[See https://example.org[the site].]`. An `include::`
  directive there is now processed, as in Asciidoctor.
- Formatting with doubled markers now works inside the same formatting with
  single markers, as in `*a **b** c*`. Text such as ``` ``npm```'s ``install`` ```
  no longer starts a code span at the apostrophe. An escaped pair such as
  `\**` inside bold text stays literal even when another `**` follows the span.

## [0.11.0] - 2026-10-10

### Breaking changes

- The parser API now defaults to `SafeMode::Secure`, matching the Asciidoctor API.
  Includes become links without reading their targets. Select Safe or Unsafe
  to enable includes. `parse_file` still reads the entry document.
  Custom providers do not change the safe mode.

### Added

- `OptionsBuilder::with_include_loader()` selects custom include sources or
  disables loading with `IncludeLoader::Disabled`. Custom providers can supply
  unsaved editor buffers, virtual files, or authorized HTTP(S) content. Safe modes,
  caller attribute policy, and source recovery also apply to custom providers.

### Changed

- Clarified the shared inline escape, Unicode boundary, and balanced index-label
  rules, including the intentional differences from Asciidoctor in both modes.

- Documented shared block extensions in both compatibility modes: nestable tilde
  open blocks, longer backtick fences, and uppercase checklist markers. The
  `paragraph` style on indented text remains specific to Draft mode.

- Draft mode recognizes keyboard, button, and menu macros without
  `experimental`. This is an acdc choice inspired by the unfinished draft
  outline. Asciidoctor mode still requires explicit activation.
- Draft preserves `compat-mode` and warns that it has no legacy language
  effects. Reference labels, natural targets, and URI include fallback roles
  follow Draft rules. Asciidoctor mode keeps the supported legacy behavior.
  Neither attribute can change the caller's selected compatibility mode.

- `[pass]` paragraphs retain raw content without interpreting inline macros.
  Simple admonitions own their title and attributes once; native JSON marks
  their source form with `form: "paragraph"`. Use `Admonition::from_paragraph`
  to construct that form and `AdmonitionRef::simple_paragraph()` to read it.
  `Admonition::new` constructs a compound block.

- All includes in one parse now share a budget, with a default of 64 MiB. Each include counts
  its selected UTF-8 text after `indent=`, plus a separating newline for nonempty
  text. Nested and repeated includes use the same budget. Exceeding it stops
  parsing with `Error::IncludeExpansionTooLarge` at the include directive.
  Set `OptionsBuilder::with_max_total_include_bytes()` to change the budget in
  bytes. Document attributes cannot change it. The entry document does not count
  toward this budget; safe modes and the per-include limit still apply.
  This limit deliberately differs from Asciidoctor.
- Each include can select up to 10 MiB of normalized UTF-8 text, before and after `indent=`.
  Use `lines=`, `tag=`, or `tags=` to select a small part of a larger source.
  Larger selections fail with `Error::IncludeSourceTooLarge`.
  Excess tag metadata causes `Error::IncludeSelectionTooComplex`.
  The built-in HTTP(S) loader also limits bytes read after decompression to 10 MiB.
  These fixed limits differ from Asciidoctor and do not apply to the entry document.
- Finite `lines=` selections stop at the highest requested line, as Asciidoctor does for local files.
  Errors after that line do not affect the result, and HTTP responses close early.
  Each line loses its trailing whitespace independently, so later text cannot change the selected text or its source locations.
  This includes Unicode whitespace, which Asciidoctor preserves.
  Selected blank final lines count the same whether more lines follow or not.
  Full includes, open-ended ranges, and tag selections still read to the end of the source.

### Fixed

- Parser tracing no longer dumps document text, options, AST nodes, paths, or URLs.
  Warning logs contain categories and positions. Read full warnings from the
  parse result and full errors from the returned `Error`.
- The parser now builds for `wasm32-unknown-unknown` with `network` or `--all-features`.
  This target has no built-in HTTP client.
  Attempts to load HTTP(S) includes produce a warning and keep the unresolved directive.
  To use remote includes, fetch content before parsing and supply it through a custom `IncludeSourceProvider`.

## [0.10.0] - 2026-10-08

### Breaking changes

- The minimum supported Rust version is now 1.88, up from 1.85.
- Attribute configuration now uses iterators. `OptionsBuilder::build()` and
  `Options::with_attributes()` return `Result`; add `?` to handle invalid values.
  Read `Options::document_attributes()` instead of its former public field.
- `DocumentAttributes` is read-only. Its `get()` and `iter()` methods borrow
  `DocumentAttributeValue`, with `as_str()`, `as_integer()`, `is_presence()`, and
  `text()` for reads. Configure values through `Options::builder()` instead of
  `insert()`, `set()`, `remove()`, or `merge()`; `get_string()` is removed.
- `Document::attributes` contains the end-of-header values. Later changes are
  ordered `Block::DocumentAttribute` events. Read each event with `assignment()`
  instead of the removed `value` field, and handle both set and unset assignments.
- `Position::line` and `column` are `u32`. Use `Position::new()` or
  `Position::from_line_col()` to construct positions. Each boundary can carry its
  include chain. `SourceLocation::location` replaces `positioning`, and
  `Positioning` is removed. The three `Location::shift*()` methods are removed.
- `TocEntry::kind` replaces `numbered` and `style`. Use `SectionKind` for special
  sections and `TocEntry::number()` for the assigned number.
- Index terms contain inline nodes instead of strings. Update matches on
  `IndexTermKind` and calls to `term()`, `secondary()`, and `tertiary()`.
  `InlineMacro::IndexTerm` is boxed. JSON index labels are now inline-node arrays.
- `SubstitutionSpec`, `SubstitutionOp`, and `BlockMetadata::substitutions` require
  the default-on `pre-spec-subs` feature. Parsed lists use the new
  `SubstitutionSpec::Source` variant and retain their entries in JSON.
  Replace `macros_disabled()` and `attributes_disabled()` with
  `BlockMetadata::uses_substitution()` or `SubstitutionSpec::resolve()`.
- `inlines_to_string()` is removed. Applications that need plain text must choose
  how to handle formatting and macros when walking inline nodes.

See the [migration guide](README.md#migrating-from-09) for examples.

### Added

- A reference catalog for sections, blocks, inline anchors, and bibliography
  entries. Title-based cross-references and references to fully included files
  resolve within the document without loading more files.
- Section kinds and numbers, block captions, table presentation, and `xrefstyle`
  metadata for custom converters. Sections and captions can be renumbered after
  editing the document.
- Index `see` and `see also` relationships, `anchor:id[text]` macros, and
  positional `mailto:` subject and body values.
- Block metadata access, retained positional attributes, and block source text
  before inline substitutions. Source locations resolve to the original included
  files, including partial includes.
- `ParseResult::source_recovery()` reports content that was omitted or recovered,
  even after `take_warnings()`. Duplicate IDs and conflicting named footnotes
  report both source locations; the first definition wins.
- `OptionsBuilder::with_base_dir()` controls include resolution.
  `skip-front-matter` removes YAML front matter and exposes it as an attribute.
  `SOURCE_DATE_EPOCH` gives reproducible UTC timestamps.

### Changed

- Application attributes take precedence over document entries. Use
  `with_defaults()` for values the document can replace. Read-only and API-only
  attributes are protected; `outdir` and `outfile` are unavailable during parsing.
  Literal `true` and `false` values remain text; use `:name!:` to unset a value.
- Substitutions follow their written order. Normal content processes quotes before
  attributes. `subs="quotes,+attributes"` replaces block defaults;
  `subs="+quotes,attributes"` keeps them. Keyboard, button, and menu macros require
  the `experimental` attribute.
- Includes default to a depth limit of 64. Set `max-include-depth` through parser
  options using a non-negative decimal string. Invalid values fail configuration;
  `0` leaves directives literal and reports source recovery.
- Secure mode does not read includes. Remote reads require the `network` feature
  and caller-supplied `allow-uri-read`; a document cannot grant this permission.
  Remote content cannot include local files. Safe and Server modes keep local
  paths beneath the include base, but do not resolve symlinks.
- Fixed limits protect against excessive allocation: 10 MiB per decoded remote
  include, 4,096 include-indent spaces, and 100 columns by 1,000 rows per table.
  These limits intentionally differ from Asciidoctor and cannot be raised.
- Parsing uses less memory for attributes and repeated cross-references, and is
  faster for large verbatim blocks.

### Fixed

- Include selection, nested tags, conditionals, encodings, and source locations.
  Missing or unreadable includes retain an unresolved directive and a warning;
  optional missing files are skipped. Disabled includes report source recovery.
- Attribute precedence, header author and revision parsing, comment handling,
  source-order body attributes, and attribute isolation in AsciiDoc table cells.
- Inline formatting, passthroughs, Unicode boundaries, escaped delimiters, links,
  footnotes, and index terms. Nested labels retain their text and source locations.
- List nesting and continuations, callouts, styled code and verse paragraphs,
  multiline table cells, spans, and repeated cells. Unterminated blocks and
  incomplete tables now retain usable content with located warnings.
- Generated section IDs, reference labels, bibliography entries, captions, and
  section numbering. Repeated headings get unique IDs, and explicit duplicate
  IDs keep the first target.

Most fixes follow Asciidoctor. Deliberate differences, including nested inline
markup, stricter include settings, and recovery warnings, are documented in the
[README](README.md#deliberate-divergences-from-asciidoctor).

## [0.9.0] - 2026-04-26

### Packaging

- Shrunk the published tarball by excluding developer-only files: `AGENTS.md`,
  `README.adoc` (duplicate of `README.md`), `benches/`, `examples/`, `fixtures/`,
  `proptest-regressions/`, and `tests/`.

### Added

- **`preprocess` and `grammar_parse` tracing spans** in all parse entry points (`parse`,
  `parse_file`, `parse_from_reader`) for phase-level timing visibility.
- **First-section level validation** - emit a warning when a titled document's first
  section skips level 1 (e.g. starts with `===` instead of `==`), matching `asciidoctor`'s
  "section title out of sequence" check. Title-less documents still accept any
  first-section level.
- **Unterminated table recovery** - when a table's opening delimiter (`|===`,
  `!===`, `,===`, `:===`) runs to end of input without a matching close, emit
  a `WarningKind::UnterminatedTable { delimiter }` warning carrying the
  literal opening token and still produce a table block from the content
  (matching `asciidoctor`'s "unterminated table block" warning and recovery).
- **`ParseResult` and `ParseInlineResult`** — new return types from `parse_*`. Each
  bundles the AST, source text, and any non-fatal warnings. Access via `.document()` /
  `.inlines()`, `.source()`, `.warnings()`, and `.take_warnings()`. Marked `#[must_use]`
  so warnings aren't silently dropped.
- **`Warning` and `WarningKind`** — non-fatal parser diagnostics are now returned as
  typed values with `.source_location()` and `.advice()` accessors, mirroring `Error`.

### Changed

- **BREAKING**: `parse*()` now returns `Result<ParseResult, Error>` (and
  `Result<ParseInlineResult, Error>` for `parse_inline`) instead of
  `Result<Document, Error>` / `Result<Vec<InlineNode>, Error>`. Use `.document()`
  / `.inlines()` to borrow the AST.
- **Warnings are exposed on `ParseResult::warnings()`** instead of flowing only
  through `tracing`. Every warning — grammar (unknown table format, bad row column
  count, callout gaps, anchor whitespace, first-section level, trailing macro
  content, counter references, experimental `subs=`) and preprocessor (missing
  include files, URL includes blocked by safe-mode, missing `allow-uri-read`,
  `network` feature disabled for remote includes, invalid include line numbers,
  `ifdef`/`endif` attribute mismatches) — now carries a `SourceLocation` with an
  optional file path. `tracing::warn!` emission is kept as a fallback.
- **Long-running consumers no longer leak memory per parse.** Embedders like
  `acdc-lsp` and `acdc-editor-wasm` can parse repeatedly with a flat memory
  footprint.
- **BREAKING**: `Link.text` changed from `Option<&'a str>` to `Vec<InlineNode<'a>>` so
  inline markup inside `link:` macros is preserved as structured nodes. `Link::new`
  initialises it as `Vec::new()`; `Link::with_text` now takes `Vec<InlineNode<'a>>`.
- `Link`, `Url`, and `Mailto` now serialize their text under an `inlines` key on the ASG
  (consistent with `xref`/`footnote`), only when non-empty. Previously the text was not
  serialized at all.

### Fixed

- **Whitespace-only text in `link:`, URL, `mailto:`, and `xref:` macros is
  preserved literally** instead of falling back to the target.
  `link:https://example.com[ ]` now renders as `<a href="https://example.com"> </a>`
  and `xref:section[ ]` renders as `<a href="#section"> </a>`, matching
  asciidoctor; previously acdc dropped the whitespace and emitted the URL or
  section title as the anchor's visible text. The shorthand form `<<section, >>`
  still falls back to the section title, also matching asciidoctor.
- **Inline markup inside `link:` macro text** — `link:url[*bold*]` now parses nested
  formatting (bold, italic, monospace, passthroughs, etc.) through the full inline
  grammar, matching `url:` / `mailto:` behaviour.
- **Diagnostics inside `a`-style table cells now resolve to the offending
  line, not the cell's `a|` style prefix.** The recursive parse over an
  AsciiDoc cell anchored at the cell-token offset rather than the
  content-byte offset, so warnings (e.g. `UnterminatedTable` from a nested
  `!===`) and inline locations were reported one or more lines off and
  one column off. Inner-cell positions are now correct, which also fixes
  off-by-one columns in nested-table fixtures.
- **Trailing text after a completed table row is now a continuation
  paragraph of the last cell**, matching asciidoctor. Previously the text
  was collapsed into the preceding line (top-level tables) or dropped
  entirely (nested tables inside `a`-cells). The non-`a` cell block parser
  also now consumes blank lines between iterations, so multiple
  paragraphs in a cell render as separate `<p class="tableblock">` blocks.

### Removed

- **BREAKING**: `impl FromStr for Source<'static>` is removed. It leaked a boxed
  `String` to `'static` on every call, accumulating to multi-GB RSS in long-running
  LSP sessions. If you need an owned copy, convert to your own type.

### Performance

- **Parsing large documents is dramatically faster.** Hot paths in inline parsing and
  attribute handling skip work entirely when the input has no relevant syntax.
- **Macro-heavy documents parse much faster.** Share `FootnoteTracker` across inline
  sub-parses via `Rc<RefCell<_>>` to avoid quadratic deep-clone cost on every nested
  `process_inlines`.
- **Broad parser speedup (~15–20% on large docs)** from a four-part sweep of the
  `position()` / `LineMap` hot path: a byte-only fast path in
  `section_level_at_line_start` (runs as a negative lookahead on every paragraph
  continuation line), a monotonic last-line cache in `LineMap` (consecutive offsets skip
  the binary search), a signature change on `process_inlines` /
  `preprocess_inline_content` to take a raw `usize` offset instead of a
  `&PositionWithOffset`, and byte-lookahead guards on every alternative of the inline
  macro alternation in `non_plain_text()` to prune speculative dispatch.
- **Macro-heavy documents parse ~14% faster**; prose-heavy documents 3–6% faster.

## [0.8.0] - 2026-03-28

### Added

- **Fragment support in `xref:` and `link:` macros** — targets like `xref:file.adoc#anchor[text]`
  and `link:page.html#section[text]` now parse correctly. The `#fragment` is optional and only
  applies to `xref:` and `link:` macros (not `image::`, `video::`, etc.).
- **Public `InlineNode::location()` method** — provides direct access to the source location of
  any inline node without requiring the `Locateable` trait.
- **`Locateable` trait for `InlineNode`** — `InlineNode` now implements `Locateable`, providing
  direct access to location information without pattern matching on variants.
- **Rich inline markup in document titles and subtitles** — document titles now support bold,
  italic, monospace, links, macros, and other inline markup, matching section title behavior.
  Previously, titles were always rendered as plain text.
- **`subs=macros` substitution type** — `[subs=-macros]` and explicit lists without `macros`
  now gate macro grammar rules at parse time. When macros are disabled, inline macros
  (links, xrefs, images, footnotes, index terms, etc.) are treated as plain text.
  Requires the `pre-spec-subs` feature flag.
- **Include `indent` attribute** — `include::file.rb[indent=2]` now re-indents included content
  to the specified level, matching asciidoctor behavior. Strips existing leading whitespace and
  prepends the specified number of spaces. `indent=0` removes all leading whitespace.
- **`strip_quotes` utility function** — centralised helper to strip matching single or double
  quotes from attribute values, replacing scattered `trim_matches('"')` calls throughout the
  codebase.
- **Single-quoted attribute values** — attribute values can now use single quotes (`'value'`)
  interchangeably with double quotes (`"value"`), matching asciidoctor behavior. Applies to
  block attributes, macro positional/named values, link titles, and table column specs.
- **Compound author names** — author lines now support multi-word first, middle, and
  last names (e.g., `Jan de Groot`), matching asciidoctor behavior.
- Bidirectional sync between `Header.authors` and document attributes: the `:author:`
  document attribute now populates `Header.authors`, and parsed author lines now set
  `author`, `authors`, `firstname`, `lastname`, `middlename`, `authorinitials`, `email`,
  and `authorcount` document attributes

### Performance

- **Inline parsing up to 39% faster** — added character-class pre-filter and lookahead guards
  to `plain_text` and `quotes_plain_text` rules. Characters that cannot start any inline
  construct are now consumed in bulk without running 28+ negative lookahead checks per
  character. Remaining trigger characters use grouped character-class guards to skip
  irrelevant rule evaluations.

### Changed

- **Roles are now space-separated** — `role='a b'` produces two roles (`a`, `b`) instead of
  one, matching asciidoctor's space-separated role semantics.
- **`parse_comma_separated_values` simplified** — no longer handles quote stripping internally
  since quotes are now stripped upstream by `strip_quotes`.

### Fixed

- **`specialcharacters` not recognized as a substitution name** — `[subs="specialcharacters"]`
  now works as an alias for `specialchars`, matching asciidoctor behavior.
- **Stacked block attributes overwrite previous values** — when block attributes are spread
  across multiple lines (e.g., `[source,ruby]` followed by `[subs="+attributes"]`), the second
  line no longer overwrites the style, positional attributes, id, substitutions, attribution,
  or citetitle from the first line. Only explicitly provided values are merged.
- **Incorrect locations for inline text inside `xref:`, `url:`, and `mailto:` macros** — text
  nodes inside these macros (e.g., "Section Title" in `xref:file#id[Section Title]`) had wrong
  line and column numbers. The line was always reported as 1 regardless of actual position, and
  the column was relative to the start of the macro instead of the text content. Both issues are
  now fixed: grammar rules capture the correct content start position, and the location mapper
  remaps nested text nodes to document-absolute coordinates.
- **Roles with spaces were not split** — `image::foo.jpg[role="thumb bordered"]` now correctly
  produces two separate roles (`thumb`, `bordered`) instead of one combined string.
- Boolean/valueless attributes (e.g., `:set-attr:`) now expand to an empty string when
  referenced as `{set-attr}`, matching asciidoctor behavior
- Constrained formatting (bold, monospace, highlight) no longer incorrectly expands
  inside constrained italic `_..._` delimiters, matching asciidoctor behavior. The
  underscore is a word character, so it prevents nested constrained marks at the boundary.
- Backslash escaping of character replacements (`\--`, `\...`, `\->`, `\<-`, `\=>`, `\<=`,
  `\(C)`, `\(R)`, `\(TM)`) now correctly suppresses typography substitutions, matching
  asciidoctor behavior
- Expand attributes inside `pass:a[]` content when macros disabled via `subs=-macros`,
  matching asciidoctor behavior
- Fixed passthrough preprocessor bypassing `subs=-macros` gating — `pass:[]` macros and
  inline passthrough syntax (`+...+`, `++...++`, `+++...+++`) are now treated as literal
  text when macros are disabled, matching asciidoctor behavior
- Fixed non-monotonic inline positions for subscript/superscript text preceded by short plain text

## [0.7.0] - 2026-02-25

### Added

- **`latexmath:[]` and `asciimath:[]` inline macros** — explicit notation overrides that
  set the stem notation directly instead of resolving from the `:stem:` document attribute.
- **`BlockMetadata.location`** — metadata blocks now carry an `Option<Location>` tracking
  their source position (attribute lines, anchors, titles).
- **`DelimitedBlock.open_delimiter_location` / `close_delimiter_location`** — delimited
  blocks now carry precise locations for both the opening and closing delimiter lines.
- **`DescriptionListItem.delimiter_location`** — description list items now carry the
  source location of their delimiter (`::`, `:::`, etc.).

## [0.6.0] - 2026-02-23

### Added

- **Attribution and CiteTitle types** — blockquote attributions and citation titles are now
  stored as `Attribution` and `CiteTitle` types (containing `Vec<InlineNode>`) on `BlockMetadata`,
  instead of plain strings in the attributes map. This enables inline content (links, formatting)
  in attributions. ([#357])
- **Quoted paragraphs produce DelimitedQuote** — the `"text" -- Author` shorthand now produces
  a `DelimitedBlock` with `DelimitedQuote` content, matching the markdown blockquote and
  `[quote]` block output structure.

### Fixed

- **`stem:[]` backslash escaping for brackets** — `stem:[\]` and `stem:[\[]` now correctly
  strip the backslash and preserve the bracket. Previously, `balanced_bracket_content` treated
  `\]` as a closing bracket, breaking expressions like `stem:[[[a,b\],[c,d\]\]((n),(k))]`.
  Stem now uses a dedicated `escaped_bracket_content` rule.
- **Block delimiters in source block content** — lines inside a delimited block containing
  a longer sequence of the same delimiter character (e.g., `--------------------` inside a
  `----` block) are no longer incorrectly treated as closing delimiters. The parser now
  requires an exact match of the opening delimiter length. ([#349])

## [0.5.0] - 2026-02-14

### Added

- **`style` field on `TocEntry`** — TOC entries now carry the section's style (e.g.,
  `"appendix"`, `"bibliography"`), enabling converters to handle special section rendering
  like appendix letter numbering. ([#343])
- **Book doctype level-0 section (parts) support** — documents with `:doctype: book` now
  accept level 0 sections (parts) in both ATX (`= Part Title`) and setext styles. Added
  `doctype` module with `is_book_doctype()` helper (moved `is_manpage_doctype()` there too).
  ([#312])

### Changed

- **Passthrough quote processing now uses the PEG grammar** — replaced ~800 lines of
  hand-rolled pattern matching (`markup_patterns.rs`) with a dedicated `quotes_only_inlines`
  PEG rule. The new rule matches only formatting markup (bold, italic, monospace, highlight,
  superscript, subscript, curved quotes) without macros, xrefs, or autolinks, matching
  what "quotes" substitution actually means. Fixes edge cases the manual approach missed
  (nested markup, boundary detection) and makes the passthrough processing consistent with
  the main inline parser.
- **`Source::Url` now wraps `SourceUrl` instead of `url::Url`** — the new `SourceUrl` type
  preserves the original URL string for display, preventing the `url` crate from silently
  altering author URLs (e.g., stripping trailing slashes).
  `SourceUrl` implements `Deref<Target = url::Url>` so existing method calls continue to
  work. ([#335])

### Fixed

- **Section IDs now preserve underscores** — `id_from_title()` no longer strips underscores
  within words (e.g., `CHART_BOT` now generates `_chart_bot` instead of `_chartbot`). This
  also fixes broken cross-references and TOC links that depended on correct section IDs.
- **Warnings and errors now reference the correct file for included content** — warnings
  (e.g., trailing macro content, callout list validation) and errors (e.g., mismatched
  delimiters, section level mismatches) from `include::` directives previously reported
  the entry-point file with wrong line numbers. They now resolve the correct source file
  and line via `source_ranges`. ([#337])
- **Constrained markup boundary detection expanded** — `^`, `~`, `(`, `[`, `{`, and `|`
  are now recognized as valid boundary characters for constrained bold, italic, monospace,
  and highlight markup. Fixes cases where formatting wasn't properly terminated before
  these characters (e.g., `*bold*^super^`).
- **Passthrough content locations are now precise** — `RawText` nodes from non-quotes
  passthroughs now point to the content portion only, not the full macro span including
  delimiters.
- **Tables after definition list items now parse correctly** — when a definition list
  term with an empty description was immediately followed by block attributes (e.g.,
  `[cols="..."]`) and a table delimiter, the attributes line was consumed as principal
  text of the dlist item. The `principal_content` continuation loop now has a negative
  lookahead for `attributes_line()`. ([#332])
- **Bare autolinks no longer capture trailing punctuation** — URLs like
  `https://example.com.` now correctly exclude the trailing `.` from the link target.
  A new `bare_url()` rule with balanced parenthesis handling ensures sentence-level
  punctuation (`.`, `,`, `;`, `!`, `?`, `:`) and surrounding parens are not consumed.
- **URL macro display text no longer produces nested autolinks** — display text in
  `http://example.com[http://example.com]` is now parsed with autolinks suppressed,
  preventing the inner URL from being double-linked.
- **URLs are no longer altered during parsing** — trailing slashes and other author-written
  URL details are now preserved exactly as written. Previously, `http://example.com/` was
  incorrectly shortened to `http://example.com`. ([#335])

## [0.4.0] - 2026-02-07

### Fixed

- **Mixed list nesting at 3+ levels** - Mixed ordered/unordered nesting (e.g.,
  `*` → `.` → `**` → `..`) no longer breaks structure at depth 3+. The parser
  now threads ancestor marker context through cross-type nesting boundaries,
  preventing deeply nested items from consuming sibling markers that belong to a
  parent list context.
- Empty table cells (e.g., `|placeholder||`) were silently dropped, causing rows to be
  rejected with "incorrect column count". Empty cells are now preserved. Also fixed
  first-part handling for nested tables using `!` separator. ([#327])
- Markdown-style listing blocks with a language (`` ```ruby ``) now set `style: "source"`
  in metadata, matching the behavior of `[source,ruby]` blocks. This allows converters'
  `detect_language()` to work consistently regardless of syntax used.
- Inline passthroughs `+...+` and `++...++` no longer convert `...` to an ellipsis
  entity (`&#8230;&#8203;`). The root cause was that non-Quotes passthroughs were emitted
  as `PlainText` nodes, which got merged with adjacent text and lost their passthrough
  identity — the converter then applied the block's full substitutions (including
  Replacements). Passthroughs now carry their own substitution list on the `Raw` node
  (`subs: Vec<Substitution>`) instead of a boolean flag, so the converter applies exactly
  the right subs. ([#323])
- Parser warnings (counters, table column mismatches, invalid anchors, etc.) are no longer
  emitted multiple times due to PEG backtracking. Warnings are now collected during
  parsing with deduplication and emitted once after parsing completes. ([#319])

### Changed

- **BREAKING**: `Raw::escape_special_chars: bool` replaced with `Raw::subs: Vec<Substitution>`.
  The new field carries the passthrough's actual substitution list rather than a lossy
  boolean encoding. An empty vec means raw output (no subs), matching `+++` and `pass:[]`.

## [0.3.0] - 2026-02-01

### Added

- **Nested tables** - Tables can now be nested but if you're reading this, be warned, a
  lot of this bit was "vibe coded". I did check the code and it's _reasonable_ but I
  wouldn't be surprised if something was missed.
- **Support for 'numbered'** - If we find `:numbered:`, support it in the same way we
  support `:sectnums` (they behave in the same way). I think it's reasonable to support
  and it's a couple of lines of code, therefore I think the tradeoff is more than
  reasonable.

### Fixed

- Description list entries now capture implicit text continuations — non-blank lines
  immediately following a `term:: description` line are included in the same description
  paragraph, matching asciidoctor behavior. Previously these continuation lines were
  parsed as separate paragraph blocks, which also broke multi-entry description lists
  into multiple `<dl>` elements.
- Improved attribute substitutions:
  - authors
  - revision
  - xrefs
- Macro attributes (image, audio, video, icon) now parse `.`, `#`, `%` as literal
  characters instead of interpreting them as shorthand syntax. This matches asciidoctor
  behavior where `image::photo.jpg[Diablo 4 picture of Lilith.]` preserves the trailing
  period in alt text, and `image::photo.jpg[.role]` treats `.role` as literal text, not a
  CSS class. Shorthand syntax remains supported in block-level attribute lines (e.g.,
  `[.class]` before a block).
- Handle multi-line content correctly in table cells
- Handle cross-row continuation lines in tables - when a continuation line (no separator)
  appears after a blank line, append it to the previous row's last cell instead of
  dropping it.
- Detect row boundaries for cell specifier lines in tables. When parsing multi-line table
  rows, lines starting with only a cell specifier (like `a|`, `s|`, etc) now correctly
  start a new row instead of being collected in to the previous row. ([#277])

## [0.2.0] - 2026-01-24

### Added

- **`:leveloffset:` attribute support** - Tracks leveloffset ranges during preprocessing
  and applies them when parsing section headings. Included files can have their heading
  levels adjusted relative to the including document.
- **Bibliography anchor parsing** - `[[[anchor]]]` and `[[[anchor,label]]]` syntax in
  bibliography sections is now parsed as a distinct anchor type.
- **Validation for `:secnumlevels:` and `:toclevels:`** - Parser now warns when these
  attributes are set to values outside the valid range (0-5 for secnumlevels, 1-5 for
  toclevels).
- Complete cell specifier support for tables:
  - Colspan: `2+|` spans 2 columns
  - Rowspan: `.2+|` spans 2 rows
  - Combined: `2.3+|` spans 2 columns and 3 rows
  - Cell duplication: `3*|` duplicates cell content 3 times
  - Cell-level horizontal alignment: `<|` (left), `^|` (center), `>|` (right)
  - Cell-level vertical alignment: `.<|` (top), `.^|` (middle), `.>|` (bottom)
  - Cell-level style: `s|` (strong), `e|` (emphasis), `m|` (monospace), etc.
  - All specifiers can be combined (e.g., `2.3+^.^s|` for colspan=2, rowspan=3, centered, strong)
- Tag filtering for include directives ([#279])
  - `tag=name` - include a specific tagged region
  - `tags=a;b;c` - include multiple tags (semicolon or comma delimited)
  - `tags=*` - include all tagged regions
  - `tags=**` - include all content except tag directive lines
  - `tags=!name` - exclude a specific tag
  - `tags=*;!debug` - include all tags except debug
  - `tags=!*` - include only untagged content
  - Tag directives (`// tag::name[]` and `// end::name[]`) are automatically stripped
  - Nested tags supported; combining `tag=` with `lines=` applies both filters
- `substitute()` function for applying substitutions to text. Currently only
  `Attributes` substitution is implemented (expands `{attr}` references). ([#280])
- `parse_text_for_quotes()` function for parsing inline formatting (`*bold*`,
  `_italic_`, etc.) in arbitrary text. Used for quotes substitution in verbatim
  blocks. ([#280])

### Fixed

- DSV tables now correctly preserve the first cell. Previously, DSV format (`cell1:cell2`)
  was incorrectly treated like PSV (`| cell1 | cell2 |`), causing the first cell to be
  dropped. Escape handling (`\:` → literal `:`) also works correctly now.
- Table cell content now has correct source position tracking for multi-line cells
- CSV tables with quoted multiline values now have accurate source positions. Previously,
  positions were approximated without accounting for quote characters, so `"Hello\nWorld"`
  would report incorrect line/column. Now positions point to actual content start (inside
  the quotes), with proper handling for RFC 4180 escaped quotes (`""`).
- Description lists with terms starting with `#` (e.g., `#issue-123:: definition`)
  are no longer incorrectly parsed as section boundaries inside sections. The
  section boundary detection now requires a space after the level marker.
- (setext feature) Description list items are no longer matched as potential
  setext section titles, preventing parse errors when description lists appear
  before delimiter lines.
- Attribute references in attribute definitions are now resolved at definition time,
  matching asciidoctor behavior. Previously, `:foo: {bar}` followed by `:bar: value`
  would incorrectly expand `{foo}` to `value`; now `{foo}` correctly outputs `{bar}`
  (the literal value stored when foo was defined, before bar existed). ([#291])
- `pass:normal[]` and `pass:n[]` passthroughs now correctly expand attribute references.
  The `normal` substitution group includes `attributes`, but this was previously not
  being checked. ([#291])
- Context-aware backslash stripping for `\^` and `\~` escapes now matches asciidoctor
  behavior. Backslashes are only stripped when they prevent actual formatting (e.g.,
  `\^super^`), preserved as literal text when at word boundaries without closing marker
  (e.g., `\^caret`). ([#278])
- Discrete headings (`[discrete]`) at the end of a document are now parsed correctly
  instead of causing a parsing error. ([#289])
- Paragraphs no longer incorrectly split when a line starts with inline passthrough
  syntax like `+>+`. The list continuation lookahead now only matches actual
  continuation markers (standalone `+` followed by whitespace/EOL/EOF).
- Default table cells now treat list markers, delimited blocks, toc macros, and page
  breaks as literal text instead of parsing them as blocks. Only cells with the `a`
  (AsciiDoc) style get full block parsing, matching asciidoctor behavior.
- Nested include paths are now resolved relative to the parent file's directory instead
  of the root document's directory. ([#317])
- Anchors before section headers (e.g., `[#myid]\n= Section`) are now correctly associated
  with the section. Previously, list continuation and paragraph parsing consumed the
  anchor as content, causing explicit IDs to be lost when using `include::[]` with
  `leveloffset`. ([#321])

### Changed

- **BREAKING**: `TableColumn` struct now includes `colspan`, `rowspan`, `halign`, `valign`,
  and `style` fields.
- **BREAKING**: `BlockMetadata.substitutions` changed from `Option<Vec<Substitution>>`
  to `Option<SubstitutionSpec>`. New types `SubstitutionSpec` and `SubstitutionOp` are
  now public exports. Modifier syntax (`+quotes`, `-callouts`) is now stored as operations
  and resolved by converters with the appropriate baseline (NORMAL vs VERBATIM) rather
  than being eagerly resolved by the parser.
- **BREAKING**: `CrossReference.text` changed from `Option<String>` to `Vec<InlineNode>`,
  enabling rich inline markup in cross-reference text (e.g., `<<id,*bold* text>>`). The
  `with_text()` method now accepts `Vec<InlineNode>`. Serialization outputs `"inlines"`
  array instead of `"text"` string. ([#320])

### Removed

- **BREAKING**: Removed `Deserialize` implementation from all model types (`Document`,
  `Block`, `InlineNode`, and ~60 other AST types). Serialization to JSON remains
  supported. If you need to load previously serialized AST, parse the original
  AsciiDoc source instead.

## [0.1.4] - 2026-01-04

### Added

- Index term support with type-safe `IndexTermKind` enum ([#274])
  - Flow terms (visible): `((term))` or `indexterm2:[term]`
  - Concealed terms (hidden): `(((term,secondary,tertiary)))` or `indexterm:[...]`
  - `IndexTermKind::Flow` can only hold a single term (no hierarchy)
  - `IndexTermKind::Concealed` supports primary/secondary/tertiary terms
- Callout references (`<1>`, `<.>`) in source/listing blocks now have source locations in
  the AST
- New `CalloutRef` inline node type for programmatic access to callout markers

### Changed

- Auto-numbered callouts (`<.>`) are now resolved during parsing, not rendering
- JSON serialization for Callout references uses `"name": "callout_reference"`

### Fixed

- List continuations with blank line before `+` now correctly attach to ancestor list
  items instead of the last nested item, matching asciidoctor behaviour ([#265])

## [0.1.3] - 2026-01-02

### Fixed

- Description lists now correctly break when a `[[id]]` anchor is present between items
  ([#269])

## [0.1.2] - 2026-01-02

### Added

- Support for `{blank}`, `{cxx}`, and `{pp}` character replacement attributes
- `SafeMode` enum now exported from `acdc_parser` (migrated from removed `acdc-core`)
- `FromStr` and `Display` implementations for `SafeMode`

### Fixed

- `{empty}` attribute now works in description lists and inline contexts ([#262])
- `{lt}`, `{gt}`, `{amp}` character replacement attributes now produce raw HTML characters
  that bypass escaping, matching asciidoctor behaviour ([#266])

### Changed

- Removed dependency on `acdc-core`

## [0.1.1] - 2025-12-31

### Added

- README.md instead of README.adoc for `acdc-parser` to make sure it gets picked up by
  cargo publish.
- This Changelog 🥳

### Fixed

- Handle backslash-escaped patterns in URLs and text
  Fixes URLs like `{repo}/compare/v1.0\...v2.0` producing correct output instead of broken
  links with forward slashes or ellipsis entities.
- Documentation of a few models in the parser is now closer to what they actually are, and
  do, basically their intent.

## [0.1.0] - 2025-12-28

Initial release of acdc-parser, a PEG-based AsciiDoc parser with source location tracking.

[#262]: https://github.com/nlopes/acdc/issues/262
[#265]: https://github.com/nlopes/acdc/issues/265
[#266]: https://github.com/nlopes/acdc/issues/266
[#269]: https://github.com/nlopes/acdc/issues/269
[#274]: https://github.com/nlopes/acdc/issues/274
[#277]: https://github.com/nlopes/acdc/issues/277
[#278]: https://github.com/nlopes/acdc/issues/278
[#279]: https://github.com/nlopes/acdc/issues/279
[#280]: https://github.com/nlopes/acdc/issues/280
[#289]: https://github.com/nlopes/acdc/issues/289
[#291]: https://github.com/nlopes/acdc/issues/291
[#317]: https://github.com/nlopes/acdc/issues/317
[#319]: https://github.com/nlopes/acdc/issues/319
[#320]: https://github.com/nlopes/acdc/issues/320
[#321]: https://github.com/nlopes/acdc/issues/321
[#323]: https://github.com/nlopes/acdc/issues/323
[#327]: https://github.com/nlopes/acdc/issues/327
[#332]: https://github.com/nlopes/acdc/issues/332
[#312]: https://github.com/nlopes/acdc/issues/312
[#335]: https://github.com/nlopes/acdc/issues/335
[#337]: https://github.com/nlopes/acdc/issues/337
[#343]: https://github.com/nlopes/acdc/issues/343
[#349]: https://github.com/nlopes/acdc/issues/349
[#357]: https://github.com/nlopes/acdc/issues/357

[Unreleased]: https://github.com/nlopes/acdc/compare/acdc-parser-v0.11.0...HEAD
[0.11.0]: https://github.com/nlopes/acdc/compare/acdc-parser-v0.10.0...acdc-parser-v0.11.0
[0.10.0]: https://github.com/nlopes/acdc/compare/acdc-parser-v0.9.0...acdc-parser-v0.10.0
[0.9.0]: https://github.com/nlopes/acdc/compare/acdc-parser-v0.8.0...acdc-parser-v0.9.0
[0.8.0]: https://github.com/nlopes/acdc/compare/acdc-parser-v0.7.0...acdc-parser-v0.8.0
[0.7.0]: https://github.com/nlopes/acdc/compare/acdc-parser-v0.6.0...acdc-parser-v0.7.0
[0.6.0]: https://github.com/nlopes/acdc/compare/acdc-parser-v0.5.0...acdc-parser-v0.6.0
[0.5.0]: https://github.com/nlopes/acdc/compare/acdc-parser-v0.4.0...acdc-parser-v0.5.0
[0.4.0]: https://github.com/nlopes/acdc/compare/acdc-parser-v0.3.0...acdc-parser-v0.4.0
[0.3.0]: https://github.com/nlopes/acdc/compare/acdc-parser-v0.2.0...acdc-parser-v0.3.0
[0.2.0]: https://github.com/nlopes/acdc/compare/acdc-parser-v0.1.4...acdc-parser-v0.2.0
[0.1.4]: https://github.com/nlopes/acdc/compare/acdc-parser-v0.1.3...acdc-parser-v0.1.4
[0.1.3]: https://github.com/nlopes/acdc/compare/acdc-parser-v0.1.2...acdc-parser-v0.1.3
[0.1.2]: https://github.com/nlopes/acdc/compare/acdc-parser-v0.1.1...acdc-parser-v0.1.2
[0.1.1]: https://github.com/nlopes/acdc/compare/acdc-parser-v0.1.0...acdc-parser-v0.1.1
[0.1.0]: https://github.com/nlopes/acdc/releases/tag/acdc-parser-v0.1.0
