//! `AsciiDoc` parser.
//!
//! Parse strings, files, readers, or inline fragments into an abstract syntax tree
//! with source locations and recoverable warnings.
//!
//! # Quick start
//!
//! Use [`parse`], [`parse_file`], [`parse_from_reader`], or [`parse_inline`].
//! [`ParseResult`] owns the AST
//! and its backing text; keep the result alive while borrowing [`ParseResult::document`].
//!
//! ```rust
//! use acdc_parser::{Options, parse};
//!
//! let content = r#"= Document Title
//!
//! This is a paragraph.
//!
//! == Section Title
//!
//! This is a subsection."#;
//!
//! let parsed = parse(content, &Options::default())?;
//! let document = parsed.document();
//! assert!(document.blocks().next().is_some());
//!
//! for warning in parsed.warnings() {
//!     eprintln!("{warning}");
//! }
//! # Ok::<(), acdc_parser::Error>(())
//! ```
//!
//! # Cargo features
//!
//! Language behavior follows [`CompatibilityMode`] in every build.
//!
//! - `asg` (off by default): checked export to the pinned ASG draft subset.
//! - `network` (off by default): HTTP(S) includes, subject to safe mode and caller permission.
//!
//! The parser uses the draft `AsciiDoc` specification and Asciidoctor as references;
//! it does not claim complete conformance. A successful parse may contain recovered
//! content. Check [`ParseResult::source_recovery`] when an application requires
//! complete input, and [`ParseResult::warnings`] for all collected diagnostics.
//!
//! # Extensions
//!
//! Set [`OptionsBuilder::with_extension_registry`] to run extensions with
//! [`parse`], [`parse_file`], or [`parse_from_reader`]. Each call creates
//! fresh processors. See [`extensions`] for registration and editing examples.
//!
//! # Checklist markers
//!
//! acdc treats `[X]` as a checked list marker, alongside `[x]` and `[*]`.
//! Asciidoctor leaves `[X]` in the item text. This is an intentional acdc
//! extension.
//!
//! # Include loading
//!
//! Parsing defaults to [`SafeMode::Secure`]. Include directives become links
//! without reading their targets. Select a lower mode to enable include reads.
//! [`Options::include_loader`] defaults to [`IncludeLoader::System`], the
//! filesystem and optional HTTP(S) loader. Use [`IncludeLoader::custom`] to
//! supply sources from an editor or another store. In modes below Secure,
//! [`IncludeLoader::Disabled`] preserves literal directives without reading targets.
//! These settings apply to string, reader, and file input; a custom provider does
//! not lower the safe mode or grant URI permission.
//!
//! # Local include confinement
//!
//! [`SafeMode::Safe`] and [`SafeMode::Server`] use the effective include base as
//! their local boundary. Set it through [`OptionsBuilder::with_base_dir`]; file
//! input otherwise uses the entry file's directory, and string or reader input
//! uses the current directory. Given an entry document at
//! `/workspace/docs/main.adoc`:
//!
//! - `../shared.adoc` becomes `/workspace/docs/shared.adoc` and emits a warning;
//! - `/tmp/shared.adoc` becomes `/workspace/docs/tmp/shared.adoc` and emits a warning;
//! - a nested include from `/workspace/docs/chapters/part.adoc` still uses
//!   `/workspace/docs` as its boundary.
//!
//! The check does not resolve symlinks. If `/workspace/docs/linked.adoc` points to
//! `/private/secret.adoc`, including `linked.adoc` reads `/private/secret.adoc`.
//! These path transformations match `asciidoctor`; they are not strict symlink
//! containment.
//!
//! # Remote includes
//!
//! HTTP(S) includes need a safe mode below [`SafeMode::Secure`] and the caller's
//! `allow-uri-read` attribute. A document cannot grant itself this permission.
//! [`IncludeLoader::System`] also needs the `network` feature.
//! A custom [`IncludeSourceProvider`] can supply permitted URI content through
//! another transport.
//!
//! On bare WebAssembly targets such as `wasm32-unknown-unknown`, `network` does
//! not provide an HTTP client. If the system loader attempts an HTTP(S) include,
//! the parser reports a warning and leaves the directive unresolved.
//! Fetch content in the host before parsing and supply it through a custom provider.
//!
//! # Include source size limit
//!
//! Each include can select up to 10 MiB of normalized UTF-8 text, including newlines.
//! The parser checks this limit before and after `indent=`.
//! Use `lines=`, `tag=`, or `tags=` to select a small part of a larger source.
//! If the selected text exceeds the limit, parsing fails with [`ErrorKind::ResourceLimit`].
//! Excess tag metadata causes [`ErrorKind::ResourceLimit`].
//!
//! All includes in one parse share a budget, with a default of 64 MiB.
//! Each include counts its selected UTF-8 text after `indent=`, plus one byte
//! for a separating newline if the text is not empty. This count precedes
//! nested processing and removal of comments and inactive conditionals.
//! Repeated includes count each time.
//! Nested includes share the budget; their expanded output is not counted again
//! in the parent. Exceeding the budget causes [`ErrorKind::ResourceLimit`]
//! at the include directive. Set [`OptionsBuilder::with_max_total_include_bytes`]
//! to change the budget in bytes. Zero permits only empty selections.
//! Document attributes cannot change it.
//! Safe-mode permissions and the per-include limit still apply.
//!
//! A finite `lines=` selection stops at its highest requested line.
//! Errors after that line do not affect the result.
//! All include selections use the same line endings and trimming rules as the
//! main document. Both modes recognize LF and CRLF and trim trailing spaces
//! and tabs. Asciidoctor mode also trims trailing carriage returns, vertical
//! tabs, form feeds, and NUL characters. Draft preserves them.
//! Full includes, open-ended ranges, and tag selections read to the end of the source.
//!
//! The built-in HTTP(S) loader has a separate 10 MiB limit for bytes read after decompression.
//! This includes bytes read ahead of the selection.
//! When a finite line selection is complete, the loader closes the response without reading the rest.
//!
//! These resource limits differ from `asciidoctor`.
//! They do not limit scan time.
//! They do not apply to the entry document.
//!
//! # Include indentation
//!
//! The `indent` attribute on an include accepts `0..=4096`. Larger, malformed,
//! and negative values return a located recovery warning and ignore the override.
//! This fixed safety limit is checked before allocating a prefix. It is an
//! intentional acdc policy, not an `AsciiDoc` language requirement, and differs
//! from `asciidoctor`, which has no documented or implemented maximum.
//!
//! # Table limits
//!
//! Tables accept at most 100 logical columns and 1,000 rows, bounding an accepted
//! table to 100,000 materialized cells. The column bound also applies to `cols`
//! multipliers, cell duplication counts, and column spans; row spans are bounded by
//! the row limit. Larger requests return a located [`ErrorKind::ResourceLimit`].
//!
//! These fixed internal safety limits cannot be changed through [`Options`] or
//! document attributes. They intentionally diverge from `asciidoctor`, which has no
//! equivalent table dimension cap.
//!

#[cfg(test)]
extern crate self as acdc_parser;

use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
};

use bumpalo::Bump;
use tracing::instrument;

#[cfg(feature = "asg")]
pub mod asg;
pub mod ast;
mod author_attributes;
mod blocks;
mod constants;
mod document_attribute;
mod error;
pub mod extensions;
mod grammar;
mod model;
mod options;
mod parsed;
mod preprocessor;
mod reference_repair;
mod safe_mode;
mod source_provider;
mod storage;
mod timing;
mod warning;
use warning::WarningCollection;

pub(crate) use grammar::{InlinePreprocessorParserState, ProcessedContent, inline_preprocessing};
use preprocessor::Preprocessor;

pub(crate) use error::RebuildError;
pub use error::{Error, ErrorKind, OptionsError, ParseEnumError, SourceLocation, error_message};
pub use grammar::{parse_inline_formatting, parse_inline_formatting_with_limits};
pub use model::{
    AdmonitionForm, AdmonitionVariant, AttributeValue, CalloutMarkerKind, CaptionKind,
    CharacterReferenceKind, ColumnStyle, ColumnWidth, CommentKind, DocumentAttributeAssignment,
    DocumentAttributeValue, DocumentAttributes, ElementAttributes, FormatKind, FormattingForm,
    HorizontalAlignment, ListItemCheckedStatus, Location, MAX_SECTION_LEVELS, MAX_TOC_LEVELS,
    PassthroughKind, Position, SectionKind, StemNotation, Substitution, SubstitutionOp,
    SubstitutionSpec, SymbolKind, TableFrame, TableGrid, TablePresentation, TableStripes,
    VerticalAlignment, XrefCaptionLabel, XrefSignifier, XrefStyle,
};
// The owned tree is crate-private. Callers read it through `ast` views and change it
// with `extensions`; internal code names its types from the root.
pub(crate) use model::{
    Admonition, Anchor, Audio, Author, Autolink, Block, BlockMetadata, Button, CalloutList,
    CalloutListItem, CalloutMarker, Caption, CharacterReference, ColumnFormat, Comment, Content,
    CrossReference, DelimitedComment, DescriptionList, DescriptionListDefinition,
    DescriptionListItem, DescriptionListTerm, DiscreteHeading, Document, DocumentAttribute,
    ElementId, Example, Footnote, FootnoteDefinition, Formatted, Header, Icon, Image, IndexTerm,
    IndexTermKind, IndexTermRelationship, InlineImage, InlineMetadata, InlineNode,
    InlinePassthrough, KeyboardShortcut, LineBreak, Link, ListItem, Listing, Literal, Mailto,
    MenuPath, Open, OrderedList, PageBreak, Paragraph, Passthrough, Plain, Quote, Raw,
    ReferenceTarget, Section, Sidebar, Source, StandaloneCurvedApostrophe, Stem, StemBlock, Symbol,
    Table, TableCell, TableOfContents, TableRow, ThematicBreak, TitleSlot, TocEntry,
    TokenAssignment, UnorderedList, UrlMacro, Verbatim, Verse, Video,
};
pub use options::{CompatibilityMode, NestingLimits, Options, OptionsBuilder, SafeMode};
pub use parsed::{ConditionalEvaluation, ParseInlineResult, ParseResult};
pub use source_provider::{
    IncludeLoader, IncludeSource, IncludeSourceError, IncludeSourceErrorKind,
    IncludeSourceProvider, IncludeSourceTarget,
};
use timing::Timer;
pub use timing::{ParseTimings, ProcessorTiming};
pub use warning::{DiagnosticSeverity, Warning, WarningKind};

/// Parse `AsciiDoc` content from a reader.
///
/// This function reads the content from the provided reader and parses it as `AsciiDoc`.
/// The default [`SafeMode::Secure`] turns include directives into links without
/// reading their targets. To load includes, select a lower safe mode and enable
/// [`Options::include_loader`].
///
/// # Example
///
/// ```
/// use acdc_parser::{Options, SafeMode, parse_from_reader};
/// use std::io::Cursor;
///
/// let options = Options::builder()
///     .with_safe_mode(SafeMode::Unsafe)
///     .build()?;
/// let reader = Cursor::new("= Example\n\nContent.\n");
/// let parsed = parse_from_reader(reader, &options)?;
/// assert!(parsed.document().blocks().next().is_some());
/// # Ok::<(), acdc_parser::Error>(())
/// ```
///
/// # Errors
/// Returns an error if the reader fails, input decoding or preprocessing fails,
/// or the document cannot be parsed. Recoverable problems appear in the result's warnings.
#[instrument(skip_all, fields(safe_mode = ?options.safe_mode))]
pub fn parse_from_reader<R: std::io::Read>(
    reader: R,
    options: &Options,
) -> Result<ParseResult, Error> {
    parse_document(options, |session, timer| {
        parse_reader_with_session(reader, options, session, timer)
    })
}

fn parse_reader_with_session<R: std::io::Read>(
    mut reader: R,
    options: &Options,
    session: Option<&mut extensions::Session>,
    timer: &mut Timer,
) -> Result<ParseResult, Error> {
    let mut input = String::new();
    let start = timer.start_stage();
    let read = reader.read_to_string(&mut input).inspect_err(|error| {
        tracing::error!(error_kind = ?error.kind(), "failed to read from reader");
    });
    timer.read = start.map(|start| start.elapsed());
    read?;
    parse_source(
        &input,
        options,
        document_attribute::InputKind::Reader,
        session,
        None,
        timer,
    )
}

fn parse_document(
    options: &Options,
    parse: impl FnOnce(Option<&mut extensions::Session>, &mut Timer) -> Result<ParseResult, Error>,
) -> Result<ParseResult, Error> {
    let mut timer = Timer::new(options.timings(), options.extension_registry().is_some());
    let result = match options.extension_registry() {
        Some(registry) => registry
            .run_session(options, &mut timer, parse)
            .and_then(extensions::ExtensionParseResult::finish),
        None => parse(None, &mut timer),
    };
    timer.finish(result, |parsed, timings| parsed.timings = Some(timings))
}

/// Parse `AsciiDoc` content from a string.
///
/// Each call runs the configured extensions in a fresh session. Unresolved
/// deferred blocks cause an error. Use [`extensions::Registry::start_session`]
/// to inspect or edit deferred blocks before finishing.
///
/// The default [`SafeMode::Secure`] turns include directives into links without
/// reading their targets. Select a lower safe mode to enable include reads.
/// [`Options::include_loader`] defaults to [`IncludeLoader::System`].
///
/// # Example
///
/// Enable includes relative to a directory:
///
/// ```no_run
/// use acdc_parser::{IncludeLoader, Options, SafeMode, parse};
///
/// let options = Options::builder()
///     .with_safe_mode(SafeMode::Safe)
///     .with_include_loader(IncludeLoader::System)
///     .with_base_dir("/workspace/docs")
///     .build()?;
/// let document = parse("include::part.adoc[]", &options)?;
/// # Ok::<(), acdc_parser::Error>(())
/// ```
///
/// # Example
///
/// ```
/// use acdc_parser::{Options, SafeMode, parse};
///
/// let options = Options::builder()
///     .with_safe_mode(SafeMode::Unsafe)
///     .build()?;
/// let content = "= Document Title\n\nThis is a paragraph.\n\n== Section Title\n\nThis is a subsection.";
/// let document = parse(content, &options)?;
/// # Ok::<(), acdc_parser::Error>(())
/// ```
///
/// # Errors
/// Returns an error if preprocessing fails or the document cannot be parsed.
/// Recoverable problems appear in the result's warnings.
#[instrument(skip_all, fields(input_len = input.len(), safe_mode = ?options.safe_mode))]
pub fn parse(input: &str, options: &Options) -> Result<ParseResult, Error> {
    parse_document(options, |session, timer| {
        parse_source(
            input,
            options,
            document_attribute::InputKind::String,
            session,
            None,
            timer,
        )
    })
}

#[cfg(test)]
fn parse_with_source_handler<'s>(
    input: &str,
    options: &Options,
    session: Option<&'s mut extensions::Session>,
    handler: Option<&'s mut dyn grammar::SourceHandler>,
) -> Result<ParseResult, Error> {
    parse_source(
        input,
        options,
        document_attribute::InputKind::String,
        session,
        handler,
        &mut Timer::new(false, false),
    )
}

fn parse_source<'s>(
    input: &str,
    options: &Options,
    kind: document_attribute::InputKind<'_>,
    session: Option<&'s mut extensions::Session>,
    handler: Option<&'s mut dyn grammar::SourceHandler>,
    timer: &mut Timer,
) -> Result<ParseResult, Error> {
    let options = options.clone().prepare_for_parse(kind);
    let path = match kind {
        document_attribute::InputKind::File(path) => Some(path.to_path_buf()),
        document_attribute::InputKind::String | document_attribute::InputKind::Reader => None,
    };
    let warnings: Rc<RefCell<WarningCollection>> = Rc::default();
    let handler = handler.or_else(|| {
        session
            .filter(|_| {
                options
                    .extension_registry()
                    .is_some_and(|registry| registry.may_execute(input))
            })
            .map(|session| session as &mut dyn grammar::SourceHandler)
    });
    if handler.is_some()
        || options.compatibility_mode == CompatibilityMode::Asciidoctor
            && preprocessor::may_need_body_parse(input)
    {
        parse_ordered_source(input, options, path, warnings, handler, timer)
    } else {
        let start = timer.start_stage();
        let result = {
            let _span = tracing::info_span!("preprocess").entered();
            match &path {
                Some(path) => {
                    Preprocessor::process_with_file(input, path, &options, Rc::clone(&warnings))
                }
                None => Preprocessor::process(input, &options, Rc::clone(&warnings)),
            }
        };
        timer.preprocess = start.map(|start| start.elapsed());
        let result = result?;
        timer.time_parse(|processors| parse_input(result, options, path, warnings, processors))
    }
}

/// Parse `AsciiDoc` content from a file.
///
/// This function reads the content from the provided file and parses it as `AsciiDoc`.
///
/// The default [`SafeMode::Secure`] turns include directives into links without
/// reading their targets. In lower modes, [`Options::include_loader`] controls
/// include reads. Neither setting prevents reading the entry file.
///
/// # Example
///
/// ```no_run
/// use std::path::Path;
/// use acdc_parser::{Options, SafeMode, parse_file};
///
/// let options = Options::builder()
///     .with_safe_mode(SafeMode::Unsafe)
///     .build()?;
/// let file_path = Path::new("document.adoc");
/// let document = parse_file(file_path, &options)?;
/// # Ok::<(), acdc_parser::Error>(())
/// ```
///
/// # Errors
/// Returns an error if the file cannot be read or decoded, preprocessing fails,
/// or the document cannot be parsed. Recoverable problems appear in the result's warnings.
#[instrument(skip_all, fields(safe_mode = ?options.safe_mode))]
pub fn parse_file<P: AsRef<Path>>(file_path: P, options: &Options) -> Result<ParseResult, Error> {
    parse_document(options, |session, timer| {
        parse_file_with_session(file_path.as_ref(), options, session, timer)
    })
}

fn parse_file_with_session(
    file_path: &Path,
    options: &Options,
    session: Option<&mut extensions::Session>,
    timer: &mut Timer,
) -> Result<ParseResult, Error> {
    let start = timer.start_stage();
    let raw = preprocessor::read_and_decode_file(file_path, None);
    timer.read = start.map(|start| start.elapsed());
    parse_source(
        &raw?,
        options,
        document_attribute::InputKind::File(file_path),
        session,
        None,
        timer,
    )
}

/// Helper to convert a PEG parse error to our `SourceLocation` type,
/// resolving the correct file and line for included content.
fn peg_error_to_source_location(
    error: &peg::error::ParseError<peg::str::LineCol>,
    state: &grammar::ParserState,
) -> SourceLocation {
    let offset = state.input_offset(error.location.offset);
    let position = if state.input_offset(0) == 0 {
        Position::from_line_col(error.location.line, error.location.column)
    } else {
        state.source_position(offset)
    };
    if let Some(range) = model::SourceRange::find_containing(&state.source_ranges, offset) {
        SourceLocation {
            file: range.file.clone(),
            location: crate::Location::point(Position::new(
                state.source_line(range, offset),
                position.column,
            )),
        }
    } else {
        SourceLocation {
            file: state.current_file.as_deref().cloned(),
            location: crate::Location::point(position),
        }
    }
}

#[instrument(skip_all)]
fn parse_input(
    mut result: preprocessor::PreprocessorResult<'_>,
    options: Options,
    file_path: Option<PathBuf>,
    warnings_handle: Rc<RefCell<WarningCollection>>,
    processors: timing::ProcessorTimer,
) -> Result<ParseResult, Error> {
    let input = std::mem::take(&mut result.text)
        .into_owned()
        .into_boxed_str();
    // Pin the preprocessed source text and a fresh `bumpalo::Bump` arena
    // together. The grammar borrows `&owner.source` and allocates every owned
    // string into `arena` via `ParserState::intern_str`. The returned
    // `Document<'_>` borrows from both — `ParseResult` keeps them alive
    // for as long as the consumer holds the wrapper. On drop, the arena,
    // source, and warnings free together in one shot.
    let owner = parsed::OwnedInput::new(input);
    // `warnings_handle` is shared with the preprocessor stage (which has
    // already appended any preprocessor-side warnings) and with
    // `ParserState` (which will append grammar-side warnings). The state
    // drops its clone when the builder closure returns, so the outer
    // handle is normally unique by the time `ParseResult::try_new`
    // unwraps it.
    let warnings_for_state = Rc::clone(&warnings_handle);

    let source_files = parsed::SourceFiles::new(file_path.clone(), &result.source_ranges);
    ParseResult::try_new(
        owner,
        warnings_handle,
        source_files,
        std::mem::take(&mut result.conditionals),
        move |owner, arena| {
            parse_complete_document(
                &owner.source,
                arena,
                result,
                options,
                file_path,
                processors,
                warnings_for_state,
            )
        },
    )
}

fn parse_complete_document<'a>(
    source: &'a str,
    arena: &'a Bump,
    mut result: preprocessor::PreprocessorResult<'_>,
    mut options: Options,
    file_path: Option<PathBuf>,
    processors: timing::ProcessorTimer,
    warnings: Rc<RefCell<WarningCollection>>,
) -> Result<Document<'a>, Error> {
    let _span = tracing::info_span!("grammar_parse", input_len = source.len()).entered();
    if let Some(value) = result.front_matter {
        options
            .document_attributes
            .set_text("front-matter".into(), value.into());
    }
    let mut state = grammar::ParserState::new(source, arena, Rc::new(options));
    state.current_file = file_path.map(std::sync::Arc::new);
    state.leveloffset_ranges = result.leveloffset_ranges;
    result
        .leveloffset_scopes
        .sort_unstable_by_key(|scope| scope.range.start);
    state.leveloffset_scopes = result.leveloffset_scopes;
    state.source_ranges = result.source_ranges;
    state.included_files = result.included_files;
    state.processor_timer = processors;
    state.warnings = warnings;
    state.warn_unsupported_compat_mode(None);
    if state.document_attributes.contains_key("toc2") {
        state.add_warning(Warning::new(WarningKind::DeprecatedToc2Attribute, None));
    }
    // An extension session can still edit the document. Ordinary
    // document parses retain source spans directly, including includes.
    let direct = (state.options.extensions.is_none() && u32::try_from(source.len()).is_ok())
        .then(|| storage::Direct::new(source, &state.line_map, &state.source_ranges));
    let result = match grammar::parse_document_with_storage(source, &mut state, direct.as_ref()) {
        Ok(Ok(doc)) => finish_parsed_document(doc, &mut state, source, direct.as_ref()),
        Ok(Err(e)) => Err(e),
        Err(error) => {
            tracing::error!("error parsing document content");
            let source_location = peg_error_to_source_location(&error, &state);
            Err(Error::grammar(source_location, error))
        }
    };
    state.emit_warnings();
    drop(state);
    let mut document = result?;
    if let Some(builder) = direct {
        builder.finish(&mut document);
    }
    Ok(document)
}

#[inline]
fn finish_parsed_document<'a>(
    mut doc: Document<'a>,
    state: &mut grammar::ParserState<'a>,
    source: &'a str,
    storage: Option<&storage::Direct<'a>>,
) -> Result<Document<'a>, Error> {
    grammar::reference_text::finish_document(state, &mut doc)?;
    grammar::remap_document_to_source(
        &mut doc,
        &state.source_ranges,
        source,
        &state.line_map,
        state.options.extensions.is_some(),
        storage,
    );
    Ok(doc)
}

fn parse_ordered_source(
    input: &str,
    options: Options,
    file_path: Option<PathBuf>,
    warnings_handle: Rc<RefCell<WarningCollection>>,
    handler: Option<&mut dyn grammar::SourceHandler>,
    timer: &mut Timer,
) -> Result<ParseResult, Error> {
    let start = timer.start_stage();
    let owner = parsed::OwnedInput::new(
        Preprocessor::normalize(input, options.compatibility_mode)
            .into_owned()
            .into_boxed_str(),
    );
    let warnings_for_state = Rc::clone(&warnings_handle);
    ParseResult::try_new_with_metadata(
        owner,
        warnings_handle,
        move |owner, arena, source_files, conditionals| {
            let reader_warnings: Rc<RefCell<WarningCollection>> = Rc::default();
            let prepared = preprocessor::SourceReader::from_normalized(
                &owner.source,
                file_path.as_deref(),
                options,
                Rc::clone(&reader_warnings),
                arena,
                |text| owner.finish_source(text),
            );
            let prepared = prepared.and_then(|mut reader| {
                let initial = Rc::clone(&reader.options);
                // Registered processors can run before the first include.
                let complete = if handler.is_none() {
                    reader.prepare()?
                } else {
                    None
                };
                Ok((reader, initial, complete))
            });
            let parse_start = if handler.is_some() {
                start
            } else {
                timer.preprocess = start.map(|start| start.elapsed());
                if let Err(error) = prepared {
                    return Err(error);
                }
                timer.start_stage()
            };
            timer.time_parse_from(parse_start, |processors| {
                let (reader, initial, complete) = prepared?;
                if let Some(mut result) = complete {
                    let source = owner.finish_source(std::mem::take(&mut result.text));
                    *conditionals = std::mem::take(&mut result.conditionals);
                    *source_files =
                        parsed::SourceFiles::new(file_path.clone(), &result.source_ranges);
                    warnings_for_state
                        .borrow_mut()
                        .prepend(std::mem::take(&mut *reader_warnings.borrow_mut()));
                    drop(reader);
                    let options = Rc::unwrap_or_clone(initial);
                    return parse_complete_document(
                        source,
                        arena,
                        result,
                        options,
                        file_path,
                        processors,
                        warnings_for_state,
                    );
                }
                let mut state = grammar::ParserState::new(
                    reader.prepared_input().unwrap_or(""),
                    arena,
                    initial,
                );
                state.current_file = file_path.clone().map(std::sync::Arc::new);
                state.processor_timer = processors;
                state.warnings = warnings_for_state;
                state.warn_unsupported_compat_mode(None);
                if state.document_attributes.contains_key("toc2") {
                    state.add_warning(Warning::new(WarningKind::DeprecatedToc2Attribute, None));
                }
                let result = grammar::document_from_source(
                    reader,
                    &mut state,
                    handler.unwrap_or(&mut ()),
                    conditionals,
                    |source| owner.finish_source(source),
                )
                .and_then(|document| {
                    *source_files = parsed::SourceFiles::new(file_path, &state.source_ranges);
                    finish_parsed_document(document, &mut state, owner.preprocessed_source(), None)
                });
                let reader_warnings = std::mem::take(&mut *reader_warnings.borrow_mut());
                state.warnings.borrow_mut().prepend(reader_warnings);
                state.emit_warnings();
                result
            })
        },
    )
}

/// Parse inline `AsciiDoc` content from a string.
///
/// The result owns its inline nodes without a block document. Use it for fragments
/// containing emphasis, links, macros, or other inline content. It uses the same
/// inline substitutions as document content, including attribute references and
/// passthroughs, and preserves surrounding whitespace.
///
/// # Example
///
/// ```
/// use acdc_parser::{Options, SafeMode, parse_inline};
///
/// let options = Options::builder()
///     .with_safe_mode(SafeMode::Unsafe)
///     .build()?;
/// let content = "This is *strong* text with a https://example.com[link].";
/// let inline_nodes = parse_inline(content, &options)?;
/// # Ok::<(), acdc_parser::Error>(())
/// ```
///
/// # Errors
/// This function returns an error if the inline content cannot be parsed.
#[instrument(skip_all, fields(input_len = input.len(), safe_mode = ?options.safe_mode))]
pub fn parse_inline(input: &str, options: &Options) -> Result<ParseInlineResult, Error> {
    let mut timer = Timer::new(options.timings(), options.extension_registry().is_some());
    let owner = parsed::OwnedInput::new(input.into());
    let options = options
        .clone()
        .prepare_for_parse(document_attribute::InputKind::String);
    let warnings_handle: Rc<RefCell<WarningCollection>> = Rc::default();
    let warnings_for_state = Rc::clone(&warnings_handle);

    let result = timer.time_parse(|processors| {
        ParseInlineResult::try_new(owner, warnings_handle, move |owner, arena| {
            let mut state = grammar::ParserState::new(&owner.source, arena, Rc::new(options));
            state.scope = grammar::ParserScope::Inline;
            state
                .inline_ctx
                .rules
                .insert(grammar::InlineRules::ISOLATED_TEXT);
            state
                .inline_ctx
                .rules
                .set(grammar::InlineRules::HARD_BREAKS, state.hardbreaks);
            state.processor_timer = processors;
            state.warnings = warnings_for_state;
            state.warn_unsupported_compat_mode(None);
            let metadata =
                grammar::helpers::BlockParsingMetadata::new(state.options.compatibility_mode);
            let result = grammar::process_inlines(
                &mut state,
                &metadata,
                0,
                owner.source.len(),
                0,
                &owner.source,
            )
            .and_then(|mut inlines| {
                grammar::reference_text::resolve_inline_tree(&mut state, &mut inlines)?;
                grammar::reference_normalization::normalize_fragment(&state, &mut inlines)?;
                grammar::remap_inlines_to_source(
                    &mut inlines,
                    &state.source_ranges,
                    &owner.source,
                    &state.line_map,
                );
                // Nested parsing uses inline scope to retain whitespace. Finalize
                // diagnostics only once all locations refer to the original input.
                state.scope = grammar::ParserScope::Document;
                for inline in &mut inlines {
                    grammar::walk_inline_nodes_mut(inline, &mut |node| {
                        if let InlineNode::Footnote(note) = node {
                            state.finalize_footnote(note);
                        }
                    });
                }
                Ok(inlines)
            });
            state.emit_warnings();
            result
        })
    });
    timer.finish(result, |parsed, timings| parsed.timings = Some(timings))
}

#[cfg(test)]
mod proptests;

#[cfg(test)]
mod source_tests;

// Tests inspecting private fields need an unfinished extension session.
#[cfg(test)]
mod editable {
    use super::{Error, Options, ParseResult, extensions::Registry};

    fn registry(options: &Options) -> Registry {
        options.extension_registry().cloned().unwrap_or_default()
    }

    pub(crate) fn parse(input: &str, config: &Options) -> Result<ParseResult, Error> {
        Ok(registry(config)
            .start_session(input, config)?
            .into_unfinished())
    }

    pub(crate) fn parse_file(
        path: impl AsRef<std::path::Path>,
        config: &Options,
    ) -> Result<ParseResult, Error> {
        Ok(registry(config)
            .start_file_session(path, config)?
            .into_unfinished())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[allow(clippy::panic)]
#[allow(clippy::expect_used)]
mod tests {
    use std::{error::Error as StdError, path::PathBuf};

    use pretty_assertions::assert_eq;

    use super::{
        editable::{parse, parse_file},
        *,
    };

    #[test]
    fn table_comments_leave_hidden_footnotes_and_targets_unregistered() -> Result<(), Error> {
        let parsed = parse_file(
            "fixtures/tests/table_comment_directives.adoc",
            &Options {
                safe_mode: crate::SafeMode::Unsafe,
                ..Options::default()
            },
        )?;
        assert_eq!(parsed.document_storage().footnotes, []);
        assert!(
            !parsed
                .document_storage()
                .references
                .contains_key("hidden-table")
        );
        assert!(parsed.warnings().is_empty(), "{:?}", parsed.warnings());
        Ok(())
    }

    #[test]
    fn header_comments_do_not_assign_attributes_or_register_macros() -> Result<(), Error> {
        let parsed = parse_file(
            "fixtures/tests/header_comment_attributes.adoc",
            &Options::default(),
        )?;
        let doc = parsed.document_storage();
        assert_eq!(doc.attributes.text("kept"), Some("original"));
        assert_eq!(doc.attributes.text("author"), Some("Correct Author"));
        assert_eq!(doc.attributes.text("revnumber"), Some("1.0"));
        assert_eq!(doc.attributes.text("active-header"), Some("active"));
        for name in [
            "source-highlighter",
            "hidden-before",
            "hidden-author",
            "hidden-revision",
            "hidden-header",
            "hidden-body",
        ] {
            assert!(
                !doc.attributes.contains_key(name),
                "comment assigned {name}"
            );
        }
        assert_eq!(doc.footnotes, []);
        assert!(!doc.references.contains_key("hidden"));
        assert!(parsed.warnings().is_empty(), "{:?}", parsed.warnings());
        Ok(())
    }

    #[test]
    fn header_comment_unsets_preserve_caller_values() -> Result<(), Error> {
        let input = "= T\n////\n:kept!:\n:tabsize: invalid\n////\n\n{kept}\n";
        for builder in [
            Options::builder().with_attribute("kept", "caller"),
            Options::builder().with_default_attribute("kept", "caller"),
        ] {
            let options = builder.build()?;
            for parsed in [
                parse(input, &options)?,
                parse_from_reader(input.as_bytes(), &options)?,
            ] {
                assert_eq!(
                    parsed.document_storage().attributes.text("kept"),
                    Some("caller")
                );
                assert!(parsed.warnings().is_empty(), "{:?}", parsed.warnings());
            }
        }
        Ok(())
    }

    #[test]
    fn header_comment_does_not_pull_body_attributes_into_the_header() -> Result<(), Error> {
        let parsed = parse_file(
            "fixtures/tests/header_comment_boundaries.adoc",
            &Options::default(),
        )?;
        let doc = parsed.document_storage();
        assert_eq!(doc.attributes.text("kept"), Some("header"));
        assert!(!doc.attributes.contains_key("body"));
        assert!(!doc.attributes.contains_key("source-highlighter"));
        let event = doc
            .blocks
            .editable_nodes()
            .iter()
            .find_map(|block| {
                if let Block::DocumentAttribute(attribute) = block {
                    Some(attribute)
                } else {
                    None
                }
            })
            .expect("body assignment");
        assert_eq!(event.name, "body");
        let source = include_str!("../fixtures/tests/header_comment_boundaries.adoc");
        let line = u32::try_from(
            source
                .lines()
                .position(|line| line == ":body: body-value")
                .expect("body entry")
                + 1,
        )
        .expect("source line fits u32");
        assert_eq!(event.location.start.line, line);
        assert_eq!(event.location.end.line, line);
        assert_eq!(
            &source[event.location.absolute_start..=event.location.absolute_end],
            ":body: body-value"
        );
        Ok(())
    }

    #[test]
    fn header_comment_unterminated_reports_one_warning_without_effects() -> Result<(), Error> {
        let parsed = parse_file(
            "fixtures/tests/header_comment_unterminated.adoc",
            &Options::default(),
        )?;
        assert_eq!(
            parsed.document_storage().attributes.text("kept"),
            Some("original")
        );
        assert_eq!(parsed.warnings().len(), 1, "{:?}", parsed.warnings());
        let warning = parsed
            .warnings()
            .first()
            .expect("unterminated comment warning");
        assert!(matches!(
            &warning.kind,
            WarningKind::UnterminatedDelimitedBlock { kind, delimiter }
                if *kind == "comment" && delimiter == "////"
        ));
        Ok(())
    }

    #[test]
    fn header_comment_empty_blocks_keep_header_and_body_boundaries() -> Result<(), Error> {
        for input in [
            "////\n////\n\n= T\n:kept: value\n\nBody.\n",
            "= T\n////\n////\nCorrect Author\n:kept: value\n\nBody.\n",
            "= T\n:kept: value\n\n////\n////\n\nBody.\n",
        ] {
            let parsed = parse(input, &Options::default())?;
            assert!(parsed.document_storage().header.is_some(), "{input}");
            assert_eq!(
                parsed.document_storage().attributes.text("kept"),
                Some("value")
            );
            assert!(
                parsed.warnings().is_empty(),
                "{input}: {:?}",
                parsed.warnings()
            );
            assert!(parsed.document_storage().blocks.editable_nodes().iter().any(|block| matches!(
                block, Block::Paragraph(paragraph) if paragraph.content.inlines().iter().any(|inline| matches!(inline,
                    InlineNode::Plain(text) if text.content == "Body."))
            )));
        }
        Ok(())
    }

    #[test]
    fn document_attribute_locations_exclude_newlines_and_keep_unicode() -> Result<(), Error> {
        for body in [
            ":value: café\n\nBody.",
            "[.role]\n:value: café\nBody.",
            ":value: café",
        ] {
            let source = format!("= T\n\n{body}");
            let parsed = parse(&source, &Options::default())?;
            let attribute = parsed
                .document_storage()
                .blocks
                .editable_nodes()
                .iter()
                .find_map(|block| {
                    if let Block::DocumentAttribute(attribute) = block {
                        Some(attribute)
                    } else {
                        None
                    }
                })
                .expect("body attribute event");
            let location = &attribute.location;
            let last = source[location.absolute_end..]
                .chars()
                .next()
                .expect("final declaration character");
            let end = location.absolute_end + last.len_utf8();
            assert_eq!(&source[location.absolute_start..end], ":value: café");
            assert_eq!(last, 'é');
            assert_eq!(location.start.line, location.end.line);
        }
        Ok(())
    }

    #[test]
    fn caller_hardbreak_attributes_create_line_break_nodes() -> Result<(), Box<dyn StdError>> {
        for name in ["hardbreaks", "hardbreaks-option"] {
            let options = Options::builder().with_attribute(name, "false").build()?;
            let parsed = parse("First line\nSecond line\n", &options)
                .expect("parse paragraph with caller hard breaks");
            let paragraph = parsed
                .document_storage()
                .blocks
                .editable_nodes()
                .first()
                .and_then(|block| {
                    if let Block::Paragraph(paragraph) = block {
                        Some(paragraph)
                    } else {
                        None
                    }
                })
                .expect("paragraph");

            assert!(matches!(
                paragraph.content.inlines(),
                [
                    InlineNode::Plain(_),
                    InlineNode::LineBreak(_),
                    InlineNode::Plain(_)
                ]
            ));

            let parsed_inline = parse_inline("First line\nSecond line", &options)
                .expect("parse inline content with caller hard breaks");
            assert!(matches!(
                parsed_inline.inlines(),
                [
                    InlineNode::Plain(_),
                    InlineNode::LineBreak(_),
                    InlineNode::Plain(_)
                ]
            ));
        }
        Ok(())
    }

    #[test]
    fn parse_inline_accepts_pass_macros_without_substitution_names() {
        let parsed = parse_inline("pass:[raw] pass:[]", &Options::default())
            .expect("parse pass macros without substitution names");
        let [
            InlineNode::Raw(with_content),
            InlineNode::Plain(separator),
            InlineNode::Raw(empty),
        ] = parsed.inlines()
        else {
            panic!("expected two raw passthroughs, got {:?}", parsed.inlines());
        };

        assert_eq!(with_content.content, "raw");
        assert_eq!(with_content.subs, []);
        assert_eq!(separator.content, " ");
        assert_eq!(empty.content, "");
        assert_eq!(empty.subs, []);
    }

    #[test]
    fn indent_include_remaps_columns_to_origin() -> Result<(), Box<dyn StdError>> {
        // A `----` listing including a one-line file with `indent=6`. The remap must
        // report the included token at its ORIGIN columns (1..10) — stripping back the
        // six inserted spaces — not the preprocessed columns (7..16). For re-indented
        // content `absolute_*` stays in preprocessed coordinates (not serialized to the
        // ASG), so we only assert it stays a valid `start <= end` span.
        let opts = Options::builder()
            .with_safe_mode(SafeMode::Unsafe)
            .build()?;
        let result = parse_file("fixtures/preprocessor/include_indent_main.adoc", &opts)
            .expect("parse indented include");
        let doc = result.document_storage();
        let inlines = doc
            .blocks
            .editable_nodes()
            .iter()
            .find_map(|b| {
                if let Block::DelimitedListing(model::Listing(d)) = b {
                    Some(&d.body)
                } else {
                    None
                }
            })
            .expect("listing block from the indented include");
        let loc = inlines
            .inlines()
            .first()
            .expect("listing content inline")
            .location();

        assert_eq!(loc.start.line, 1, "origin line");
        assert_eq!(
            loc.start.column, 1,
            "origin column (the 6-space indent stripped off)"
        );
        assert_eq!(loc.end.line, 1);
        assert_eq!(
            loc.end.column, 10,
            "`TARGETLINE` is 10 columns wide in the origin"
        );
        assert_eq!(
            loc.start
                .file
                .as_deref()
                .and_then(|chain| chain.last())
                .map(String::as_str),
            Some("include_indent_target.rb"),
        );
        assert!(loc.absolute_start <= loc.absolute_end);
        Ok(())
    }

    #[test]
    fn quote_attribution_and_citetitle_remap_to_included_file() -> Result<(), Box<dyn StdError>> {
        fn file_name(loc: &Location) -> Option<&str> {
            loc.start
                .file
                .as_deref()
                .and_then(|chain| chain.last())
                .map(String::as_str)
        }

        // A quote block lives on line 3 of an included file, spliced in at primary
        // line 5 (so its preprocessed line is 7). The attribution and citetitle inline
        // nodes must remap to the included file at its true line 3 — not stay at the
        // preprocessed line with `file: None` like the rest of the block.
        let opts = Options::builder()
            .with_safe_mode(SafeMode::Unsafe)
            .build()?;
        let result = parse_file("fixtures/preprocessor/include_quote_main.adoc", &opts)
            .expect("parse included quote block");
        let doc = result.document_storage();
        let metadata = doc
            .blocks
            .editable_nodes()
            .iter()
            .find_map(|b| {
                if let Block::DelimitedQuote(model::Quote(d)) = b
                    && d.metadata.attribution.is_some()
                {
                    Some(&d.metadata)
                } else {
                    None
                }
            })
            .expect("quote block with an attribution");

        let part = Some("include_quote_part.adoc");

        let attribution = metadata
            .attribution
            .as_ref()
            .and_then(|a| a.inlines().first())
            .expect("attribution inline")
            .location();
        assert_eq!(attribution.start.line, 3, "attribution origin line");
        assert_eq!(file_name(attribution), part, "attribution origin file");

        let citetitle = metadata
            .citetitle
            .as_ref()
            .and_then(|c| c.inlines().first())
            .expect("citetitle inline")
            .location();
        assert_eq!(citetitle.start.line, 3, "citetitle origin line");
        assert_eq!(file_name(citetitle), part, "citetitle origin file");
        assert_eq!(
            metadata.positional_attributes().collect::<Vec<_>>(),
            vec![Some("Brian Quote"), Some("The Source Book")]
        );
        for (slot, expected_location) in metadata
            .raw_positional_attributes()
            .iter()
            .zip([attribution, citetitle])
        {
            assert_eq!(slot.location.as_ref(), Some(expected_location));
        }
        Ok(())
    }

    #[test]
    fn inline_preprocessor_warning_reports_included_file_line() -> Result<(), Box<dyn StdError>> {
        // A `{counter:foo}` (an inline-preprocessor warning) sits on line 3 of an
        // included file, spliced in at primary line 5 (preprocessed line 7). The
        // warning must name the included file at its true line 3 — not `file: None`
        // and the post-splice line, matching the error path and the AST nodes.
        let opts = Options::builder()
            .with_safe_mode(SafeMode::Unsafe)
            .build()?;
        let result = parse_file("fixtures/preprocessor/include_counter_main.adoc", &opts)
            .expect("parse included counter");
        let warning = result
            .warnings()
            .iter()
            .find(|w| w.kind.to_string().contains("Counters"))
            .expect("counter warning");
        let loc = warning
            .source_location()
            .expect("counter warning carries a location");
        assert_eq!(
            loc.file
                .as_deref()
                .and_then(|p| p.file_name())
                .and_then(std::ffi::OsStr::to_str),
            Some("include_counter_part.adoc"),
            "warning should name the included file",
        );
        assert_eq!(
            loc.location.start.line, 3,
            "warning origin line in the included file"
        );
        Ok(())
    }

    #[test]
    fn toc_entries_and_references_remap_to_included_file() -> Result<(), Box<dyn StdError>> {
        // A section on line 1 of an included file (spliced in at primary line 6) must
        // surface in `toc_entries` and `references` at the included file's true line 1
        // — not the post-splice line with `file: None`. `references` is the LSP
        // go-to-definition target.
        fn file_name(loc: &Location) -> Option<&str> {
            loc.start
                .file
                .as_deref()
                .and_then(|chain| chain.last())
                .map(String::as_str)
        }

        let opts = Options::builder()
            .with_safe_mode(SafeMode::Unsafe)
            .build()?;
        let result = parse_file("fixtures/preprocessor/include_refs_main.adoc", &opts)
            .expect("parse included section");
        let doc = result.document_storage();
        let part = Some("include_refs_part.adoc");

        let entry = doc
            .toc_entries
            .iter()
            .find(|e| e.id == "_included_section")
            .expect("toc entry for the included section");
        assert_eq!(entry.location.start.line, 1, "toc entry origin line");
        assert_eq!(file_name(&entry.location), part, "toc entry origin file");

        let reference = doc
            .references
            .get("_included_section")
            .expect("reference for the included section");
        assert_eq!(reference.location.start.line, 1, "reference origin line");
        assert_eq!(
            file_name(&reference.location),
            part,
            "reference origin file"
        );
        Ok(())
    }

    #[test]
    fn footnote_location_is_document_absolute_without_include() {
        // `Document.footnotes` locations were captured during inline parsing in
        // paragraph-local coordinates; they must report the footnote's real document
        // line (5 here), not the line a byte-offset-into-the-paragraph would fall on.
        let input = "= Title\n\nPara one.\n\nPara two with a note.footnote:[The note.]\n";
        let result = parse(input, &Options::default()).expect("parse footnote doc");
        let doc = result.document_storage();
        let footnote = doc.footnotes.first().expect("one footnote");
        assert_eq!(
            footnote.location.start.line, 5,
            "footnote's real document line"
        );
        assert!(
            footnote.location.start.file.is_none(),
            "primary-input footnote carries no file",
        );
    }

    #[test]
    fn footnote_location_remaps_to_included_file() -> Result<(), Box<dyn StdError>> {
        // A footnote on line 3 of an included file (spliced at primary line 5) must
        // report that file at its true line 3.
        let opts = Options::builder()
            .with_safe_mode(SafeMode::Unsafe)
            .build()?;
        let result = parse_file("fixtures/preprocessor/include_footnote_main.adoc", &opts)
            .expect("parse included footnote");
        let doc = result.document_storage();
        let footnote = doc.footnotes.first().expect("one footnote");
        assert_eq!(footnote.location.start.line, 3, "footnote origin line");
        assert_eq!(
            footnote
                .location
                .start
                .file
                .as_deref()
                .and_then(|chain| chain.last())
                .map(String::as_str),
            Some("include_footnote_part.adoc"),
        );
        Ok(())
    }

    #[test]
    fn named_footnote_keeps_defining_occurrence() {
        // A named footnote referenced twice shares one `Document.footnotes` entry; the
        // defining (first) occurrence's content and location win — a later bare
        // reference does not overwrite them.
        let input =
            "= Title\n\nFirst ref.footnote:fn[The definition.]\n\nSecond ref.footnote:fn[]\n";
        let result = parse(input, &Options::default()).expect("parse named footnote doc");
        let doc = result.document_storage();
        assert_eq!(doc.footnotes.len(), 1, "one distinct footnote");
        let footnote = doc.footnotes.first().expect("the distinct footnote");
        assert_eq!(footnote.location.start.line, 3, "defining occurrence line");
        assert!(
            !footnote.content.is_empty(),
            "keeps the defining occurrence's content, not the empty reference",
        );
    }

    #[test]
    fn document_root_follows_per_boundary_file_model() -> Result<(), Box<dyn StdError>> {
        // `include_chain`: main.adoc ends with `include::outer.adoc[]`, and outer.adoc
        // ends with `include::inner.adoc[]`. The document's last content thus comes from
        // inner.adoc, so per the ASG's per-`locationBoundary` `file` model the document's
        // END carries the include chain while its START (primary main.adoc) carries none.
        // The document root is NOT special-cased to the primary file.
        let opts = Options::builder()
            .with_safe_mode(SafeMode::Unsafe)
            .build()?;
        let result =
            parse_file("fixtures/include_chain/main.adoc", &opts).expect("parse include chain");
        let location = &result.document_storage().location;

        assert!(
            location.start.file.is_none(),
            "document start is primary input (no file)",
        );
        let expected = vec!["outer.adoc".to_string(), "inner.adoc".to_string()];
        assert_eq!(
            location.end.file.as_deref(),
            Some(&expected),
            "document end carries the include chain it ends in",
        );
        Ok(())
    }

    #[rstest::rstest]
    #[case("fixtures/tests/positional_block_attributes.adoc", &[
        &[None, Some("svg")][..],
        &[None, Some("svg")],
        &[None, Some("svg")],
        &[None, None],
        &[],
        &[Some("rust"), Some("linenums"), Some("extra")],
        &[Some("*Alice*"), Some("Book, One")],
        &[Some("*Alice*"), Some("Book, One")],
        &[Some("asciimath"), Some("extra")],
        &[Some("new"), Some("svg")],
        &[None, Some("pdf")],
        &[Some("old"), Some("svg")],
        &[None, Some("svg")],
        &[Some("*Alice*"), Some("svg")],
    ])]
    #[case("fixtures/tests/positional_attribute_routing.adoc", &[
        &[Some("Alice"), Some("Book")][..],
        &[Some("Alice"), Some("Book"), Some("linenums")],
        &[Some("Alice"), Some("Book"), Some("extra")],
        &[Some("100"), Some("200"), Some("extra")],
        &[Some("Alice"), Some("Book"), Some("extra")],
        &[Some("100"), Some("200"), Some("extra")],
        &[Some("Alice"), Some("Book"), Some("extra")],
        &[Some("rust"), Some("Book"), Some("extra")],
    ])]
    #[case("fixtures/tests/image_dimensions.adoc", &[
        &[Some("Alice"), Some("Book")][..],
        &[Some("100"), Some("200")],
        &[Some("100"), Some("200")],
        &[Some("300"), Some("400")],
        &[None, Some("400")],
        &[Some("300"), Some("400")],
        &[],
        &[Some("300"), Some("400")],
    ])]
    #[case("fixtures/tests/video_dimensions.adoc", &[
        &[Some("Alice"), Some("Book")][..],
        &[Some("100"), Some("200")],
        &[Some("100"), Some("200")],
        &[Some("300"), Some("400")],
        &[None, Some("400")],
        &[Some("300"), Some("400")],
        &[],
        &[Some("300"), Some("400")],
    ])]
    fn test_retained_positional_attributes(
        #[case] path: &str,
        #[case] expected: &[&[Option<&str>]],
    ) -> Result<(), Box<dyn StdError>> {
        let parsed = parse_file(path, &Options::default())?;
        let metadata: Vec<_> = parsed
            .document_storage()
            .blocks
            .editable_nodes()
            .iter()
            .filter_map(Block::metadata)
            .collect();
        assert_eq!(metadata.len(), expected.len());
        for (index, (metadata, positions)) in metadata.iter().zip(expected).enumerate() {
            assert_eq!(
                metadata.positional_attributes().collect::<Vec<_>>(),
                *positions,
                "block {index} in {path}",
            );
            assert_eq!(metadata.positional_attributes().len(), positions.len());
            for (slot, expected) in positions.iter().enumerate() {
                assert_eq!(metadata.positional_attribute(slot), *expected);
            }
            assert_eq!(metadata.positional_attribute(positions.len()), None);

            // Routing and private source details must not change positional equality.
            let mut working = (*metadata).clone();
            working.positional_attributes = metadata.raw_positional_attributes().to_vec();
            working.retained_positional_attributes = None;
            assert_eq!(*metadata, &working);

            let mut retained = working.clone();
            for slot in &mut retained.positional_attributes {
                slot.location = None;
                slot.quoted_empty = !slot.quoted_empty;
            }
            retained.retained_positional_attributes =
                Some(std::mem::take(&mut retained.positional_attributes));
            assert_eq!(*metadata, &retained);

            let mut changed = retained.clone();
            if let Some(slot) = changed
                .retained_positional_attributes
                .as_mut()
                .and_then(|slots| slots.first_mut())
            {
                slot.value = "changed positional value";
                assert_ne!(*metadata, &changed, "positional values affect equality");
            }
            if let Some(slots) = &mut retained.retained_positional_attributes {
                slots.push(model::PositionalAttribute::default());
            }
            assert_ne!(*metadata, &retained, "an extra empty slot affects equality");

            let mut edited = (*metadata).clone().with_style("source");
            edited
                .attributes
                .set("language".into(), AttributeValue::String("python".into()));
            assert_eq!(
                edited.positional_attributes().collect::<Vec<_>>(),
                *positions
            );
            assert_ne!(*metadata, &edited, "named attributes still affect equality");
        }
        let mut empty = BlockMetadata::default();
        empty.retained_positional_attributes = Some(Vec::new());
        assert_eq!(empty, BlockMetadata::default());
        assert_eq!(BlockMetadata::new().positional_attributes().len(), 0);
        Ok(())
    }

    #[test]
    fn quoted_xref_labels_preserve_single_quote_byte_ranges() -> Result<(), Box<dyn StdError>> {
        // Fixture JSON stores line/column locations, not absolute byte ranges.
        for (source, expected) in [
            (r#"xref:target["\"",role=hot]"#, r#"\""#),
            (r"xref:target['\'',role=hot]", r"\'"),
        ] {
            let parsed = parse(source, &Options::default())?;
            let Some(Block::Paragraph(paragraph)) =
                parsed.document_storage().blocks.editable_nodes().first()
            else {
                panic!("expected a paragraph");
            };
            let Some(InlineNode::CrossReference(xref)) = paragraph.content.inlines().first() else {
                panic!("expected an xref");
            };
            let location = xref
                .text
                .inlines()
                .first()
                .ok_or("expected xref text")?
                .location();
            assert_eq!(
                source.get(location.absolute_start..=location.absolute_end),
                Some(expected)
            );
        }
        Ok(())
    }

    #[test]
    fn node_locations_are_source_relative_after_dropped_comment() -> Result<(), Box<dyn StdError>> {
        use crate::Block;
        // The adjacent comment on line 4 is dropped by the preprocessor; the section
        // and its body must still report their ORIGINAL source lines (7 and 9), not
        // the shifted preprocessed lines.
        let input =
            "= Doc\n\nfirst para\n// dropped comment\nsecond para\n\n== Section\n\nbody text\n";
        let result = parse(input, &Options::builder().build()?).expect("parse");
        let section = result
            .document_storage()
            .blocks
            .editable_nodes()
            .iter()
            .find_map(|b| {
                if let Block::Section(s) = b {
                    Some(s)
                } else {
                    None
                }
            })
            .expect("section present");
        assert_eq!(
            section.location.start.line, 7,
            "section title at source line 7"
        );
        let body = section
            .content
            .iter()
            .find_map(|b| {
                if let Block::Paragraph(p) = b {
                    Some(p)
                } else {
                    None
                }
            })
            .expect("section body paragraph");
        assert_eq!(
            body.location.start.line, 9,
            "body paragraph at source line 9"
        );
        Ok(())
    }

    #[test]
    fn node_locations_carry_origin_file_across_include() -> Result<(), Box<dyn StdError>> {
        use crate::{Block, SafeMode};
        let path = PathBuf::from("fixtures/tests/leveloffset_include.adoc");
        let options = Options::builder()
            .with_safe_mode(SafeMode::Unsafe)
            .build()?;
        let result = parse_file(&path, &options).expect("parse");
        // The first section comes from the included file, at its own line 1.
        let section = result
            .document_storage()
            .blocks
            .editable_nodes()
            .iter()
            .find_map(|b| {
                if let Block::Section(s) = b {
                    Some(s)
                } else {
                    None
                }
            })
            .expect("included section present");
        // The include chain is the single (as-written) target of the include.
        let chain = section.location.start.file.as_deref().map(Vec::as_slice);
        assert_eq!(
            chain,
            Some(["leveloffset_included.adoc".to_string()].as_slice())
        );
        assert_eq!(
            section.location.start.line, 1,
            "included section at its own line 1"
        );
        Ok(())
    }

    #[test]
    fn node_locations_carry_full_include_chain() -> Result<(), Box<dyn StdError>> {
        use crate::{Block, SafeMode};
        // main.adoc includes outer.adoc which includes inner.adoc. Each paragraph's
        // `file` is the chain of include targets (as written) reaching it; primary
        // content has none.
        let path = PathBuf::from("fixtures/include_chain/main.adoc");
        let options = Options::builder()
            .with_safe_mode(SafeMode::Unsafe)
            .build()?;
        let result = parse_file(&path, &options).expect("parse");

        let paragraphs = result
            .document_storage()
            .blocks
            .editable_nodes()
            .iter()
            .filter_map(|block| {
                if let Block::Paragraph(para) = block {
                    Some(para)
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        let [main, outer, inner] = paragraphs.as_slice() else {
            panic!("expected main, outer, and inner paragraphs");
        };
        assert!(
            matches!(main.content.inlines(), [InlineNode::Plain(text)] if text.content == "Main paragraph.")
        );
        assert!(
            matches!(outer.content.inlines(), [InlineNode::Plain(text)] if text.content == "Outer paragraph.")
        );
        assert!(
            matches!(inner.content.inlines(), [InlineNode::Plain(text)] if text.content == "Inner paragraph.")
        );
        // Primary content has no include chain.
        assert!(main.location.start.file.is_none());
        assert_eq!(
            outer
                .location
                .start
                .file
                .as_ref()
                .map(|chain| chain.as_slice()),
            Some(["outer.adoc".to_string()].as_slice())
        );
        assert_eq!(
            inner
                .location
                .start
                .file
                .as_ref()
                .map(|chain| chain.as_slice()),
            Some(["outer.adoc".to_string(), "inner.adoc".to_string()].as_slice())
        );
        Ok(())
    }

    #[cfg(test)]
    mod empty_document_tests {
        use crate::{Options, parse};

        #[test]
        fn test_whitespace_only_documents() {
            let test_cases = vec![
                "\n", "\n\n", "\t", " \n\t\n ", "   ",
                /* The original proptest failing case -> */ "\n\n\t",
            ];

            for input in test_cases {
                let options = Options::default();
                let result = parse(input, &options);

                match result {
                    Ok(parsed) => {
                        let doc = parsed.document_storage();
                        // Validate the invariant using absolute offsets
                        assert!(
                            doc.location.absolute_start <= doc.location.absolute_end,
                            "Failed for input {input:?}: absolute_start {} > absolute_end {}",
                            doc.location.absolute_start,
                            doc.location.absolute_end
                        );

                        // Validate with our helper
                        doc.location.validate(input).unwrap_or_else(|e| {
                            panic!("Location validation failed for {input:?}: {e}")
                        });
                    }
                    Err(e) => {
                        panic!("Failed to parse {input:?}: {e}");
                    }
                }
            }
        }

        #[test]
        fn test_document_with_content_after_whitespace() {
            let test_cases = vec!["\n\nHello", "\t\tWorld", "  \n  = Title"];

            for input in test_cases {
                let options = Options::default();
                let parsed =
                    parse(input, &options).unwrap_or_else(|_| panic!("Should parse {input:?}"));
                let doc = parsed.document_storage();

                assert!(
                    doc.location.absolute_start <= doc.location.absolute_end,
                    "Failed for input {input:?}: absolute_start {} > absolute_end {}",
                    doc.location.absolute_start,
                    doc.location.absolute_end
                );

                // Validate with our helper
                doc.location
                    .validate(input)
                    .unwrap_or_else(|e| panic!("Location validation failed for {input:?}: {e}"));
            }
        }

        #[test]
        fn test_unicode_characters() {
            // Test that UTF-8 safety is maintained
            let test_cases = vec![
                "😀",         // 4-byte emoji
                "א",          // 2-byte Hebrew
                "Hello 世界", // Mixed content
                "\u{200b}",   // Zero-width space
            ];

            for input in test_cases {
                let options = Options::default();
                let result = parse(input, &options);

                match result {
                    Ok(parsed) => {
                        let doc = parsed.document_storage();
                        // All offsets should be on UTF-8 boundaries
                        assert!(
                            input.is_char_boundary(doc.location.absolute_start),
                            "Absolute start {} not on UTF-8 boundary for {input:?}",
                            doc.location.absolute_start,
                        );
                        assert!(
                            input.is_char_boundary(doc.location.absolute_end),
                            "Absolute end {} not on UTF-8 boundary for {input:?}",
                            doc.location.absolute_end,
                        );

                        // Validate with our helper
                        doc.location.validate(input).unwrap_or_else(|e| {
                            panic!("Location validation failed for {input:?}: {e}");
                        });
                    }
                    Err(e) => {
                        // Some of these might fail to parse, which is OK for now
                        // We're just testing that if they parse, the locations are valid
                        println!("Failed to parse {input:?}: {e} (this might be expected)");
                    }
                }
            }
        }
    }

    /// Integration tests for attribute resolution behavior.
    ///
    /// These tests verify that acdc matches asciidoctor's attribute resolution semantics:
    /// - Attributes are resolved at definition time (not reference time)
    /// - If {bar} is undefined when :foo: {bar} is parsed, foo stores literal "{bar}"
    /// - If {bar} IS defined when :foo: {bar} is parsed, foo stores bar's resolved value
    mod warning_deduplication_tests {
        use crate::{Options, parse};

        #[test]
        #[tracing_test::traced_test]
        fn counter_reference_peg_backtracking_does_not_duplicate() {
            // Each distinct counter reference position is its own diagnostic,
            // but PEG backtracking at a single position must not fire the same
            // warning multiple times. Two positions => two warnings.
            let input = "= Title\n\n{counter:hits} then {counter:hits} again";
            let options = Options::default();
            let result = parse(input, &options).expect("should parse");
            let counter_warnings = result
                .warnings()
                .iter()
                .filter(|w| {
                    w.kind
                        .to_string()
                        .contains("not supported and will be removed")
                })
                .count();
            assert_eq!(
                counter_warnings,
                2,
                "expected 2 counter warnings (one per position), got {counter_warnings}: {:?}",
                result.warnings(),
            );
            // Each warning must carry a location.
            assert!(
                result
                    .warnings()
                    .iter()
                    .all(|w| w.source_location().is_some()),
                "counter warnings must carry locations",
            );
        }

        #[test]
        #[tracing_test::traced_test]
        fn distinct_warnings_all_emitted() {
            // Different warnings should each appear once.
            let input = "= Title\n\n{counter:a} and {counter2:b}";
            let options = Options::default();
            let parsed = parse(input, &options).expect("should parse");
            for name in ["counter:a", "counter2:b"] {
                assert_eq!(
                    parsed
                        .warnings()
                        .iter()
                        .filter(|warning| warning.to_string().contains(name))
                        .count(),
                    1
                );
                assert!(!logs_contain(name));
            }
            assert!(logs_contain("parser warning; see returned diagnostics"));
            logs_assert(|lines| {
                let count = lines
                    .iter()
                    .filter(|line| line.contains("parser warning; see returned diagnostics"))
                    .count();
                if count == 2 {
                    Ok(())
                } else {
                    Err(format!("expected two warning events, got {count}"))
                }
            });
        }
    }

    mod parse_result_tests {
        use crate::{Options, WarningKind, parse, parse_file};

        /// Preprocessor warnings (missing include file, bad line number,
        /// URL restrictions, if/endif mismatch) must reach
        /// `ParseResult::warnings()` alongside grammar warnings. Test with
        /// a missing include: `parse_file` against a doc whose include
        /// target doesn't exist.
        #[test]
        fn missing_include_warning_surfaces_on_parse_result() {
            use std::io::Write;
            // Write a tmp doc that references a non-existent include.
            let tmp = std::env::temp_dir().join("acdc_test_missing_include.adoc");
            let mut f = std::fs::File::create(&tmp).expect("create tmp");
            writeln!(
                f,
                "= Doc Title\n\ninclude::definitely-missing-{}.adoc[]\n",
                std::process::id()
            )
            .expect("write tmp");
            drop(f);

            let options = Options {
                safe_mode: crate::SafeMode::Unsafe,
                ..Options::default()
            };
            let result = parse_file(&tmp, &options).expect("should parse");
            let _ = std::fs::remove_file(&tmp);

            let has_missing_include = result
                .warnings()
                .iter()
                .any(|w| w.kind.to_string().starts_with("include file not found:"));
            assert!(
                has_missing_include,
                "expected missing-include warning, got: {:?}",
                result.warnings(),
            );
        }

        /// When the document has a title but the first section jumps past
        /// level 1, the parser must surface a typed warning on the
        /// returned `ParseResult` — not only via tracing.
        #[test]
        fn section_level_out_of_sequence_surfaces_on_parse_result() {
            let input = "= Doc Title\n\n=== Starts at level 2\n\nContent\n";
            let options = Options::default();
            let result = parse(input, &options).expect("document should parse");

            assert_eq!(
                result.warnings().len(),
                1,
                "expected exactly one warning, got: {:?}",
                result.warnings(),
            );
            let warning = result.warnings().first().expect("asserted non-empty");
            assert!(
                matches!(
                    &warning.kind,
                    WarningKind::SectionLevelOutOfSequence { got: 2, .. },
                ),
                "unexpected warning kind: {:?}",
                warning.kind,
            );
            assert!(
                warning.source_location().is_some(),
                "warning should carry a source location",
            );
        }

        /// Valid documents must have an empty warnings slice (the
        /// common-case contract: silence means clean).
        #[test]
        fn valid_document_has_no_warnings() {
            let input = "= Doc Title\n\n== First\n\nContent\n";
            let options = Options::default();
            let result = parse(input, &options).expect("document should parse");
            assert!(
                result.warnings().is_empty(),
                "expected no warnings, got: {:?}",
                result.warnings(),
            );
        }

        #[test]
        fn supported_subs_attribute_does_not_warn() {
            let result = parse("[subs=\"-quotes\"]\nContent\n", &Options::default())
                .expect("document should parse");
            assert!(result.warnings().is_empty(), "{:?}", result.warnings());
        }
    }

    mod attribute_resolution_tests {
        use crate::{Options, parse};

        #[test]
        fn test_definition_time_resolution_bar_defined_first() {
            // When bar is defined BEFORE foo, {bar} in foo's value should be expanded
            let input = r":bar: resolved-bar
:foo: {bar}

{foo}
";
            let options = Options::default();
            let parsed = parse(input, &options).expect("should parse");
            let doc = parsed.document_storage();

            // foo should have bar's value expanded at definition time
            assert_eq!(doc.attributes.text("foo"), Some("resolved-bar"));
        }

        #[test]
        fn test_definition_time_resolution_bar_defined_after() {
            // When bar is defined AFTER foo, {bar} should stay literal in foo's value
            let input = r":foo: {bar}
:bar: resolved-bar

{foo}
";
            let options = Options::default();
            let parsed = parse(input, &options).expect("should parse");
            let doc = parsed.document_storage();

            // foo should keep {bar} as literal since bar wasn't defined yet
            assert_eq!(doc.attributes.text("foo"), Some("{bar}"));
        }

        #[test]
        fn test_chained_attribute_resolution() {
            // When attributes form a chain: a -> b -> c, each should resolve
            // based on what's defined at each definition point
            let input = r":c: final-value
:b: {c}
:a: {b}

{a}
";
            let options = Options::default();
            let parsed = parse(input, &options).expect("should parse");
            let doc = parsed.document_storage();

            // c is defined first, so b gets "final-value", then a gets "final-value"
            assert_eq!(doc.attributes.text("c"), Some("final-value"));
            assert_eq!(doc.attributes.text("b"), Some("final-value"));
            assert_eq!(doc.attributes.text("a"), Some("final-value"));
        }
    }
}
