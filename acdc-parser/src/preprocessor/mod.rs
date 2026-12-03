//! The preprocessor module is responsible for processing the input document and expanding
//! include directives.
use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    collections::HashSet,
    ops::Range,
    path::{Component, Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

use encoding_rs::{Encoding, UTF_8, UTF_16BE, UTF_16LE};

use crate::{
    ConditionalEvaluation, DocumentAttributeValue, DocumentAttributes, IncludeSource,
    IncludeSourceError, IncludeSourceErrorKind, IncludeSourceProvider, IncludeSourceTarget,
    Location, Options, Warning, WarningKind,
    error::{Error, SourceLocation},
    model::{LeveloffsetRange, Position, SourceRange},
    warning::WarningCollection,
};

mod attribute;
mod comment;
mod conditional;
mod include;
#[cfg(test)]
mod include_budget_tests;
mod tag;

use comment::CommentScanner;
use include::{Include, IncludeResult, LocationContext};

/// Allows Secure-mode fallback processing when include loading is disabled.
#[derive(Clone, Copy, Debug, Default)]
struct DeniedIncludeSourceProvider;

impl IncludeSourceProvider for DeniedIncludeSourceProvider {
    fn open(&self, _target: &IncludeSourceTarget) -> Result<IncludeSource, IncludeSourceError> {
        Err(IncludeSourceError::new(
            IncludeSourceErrorKind::Unsupported,
            "no include source provider was supplied",
        ))
    }
}

/// Accepted value for a generated include scope entry. Its public text can
/// remain literal when the grammar does not recognize an attribute entry.
#[derive(Debug)]
pub(crate) struct LeveloffsetScope {
    pub(crate) range: Range<usize>,
    pub(crate) assignment: crate::DocumentAttributeAssignment<'static>,
}

/// Result from preprocessing that includes both the processed text and metadata needed
/// for accurate parsing (like leveloffset ranges).
///
/// `text` borrows from the caller's input when possible (fast path: no include /
/// conditional / multi-line-attribute triggers), enabling zero-copy parsing all
/// the way through the grammar. When any trigger fires, `text` is `Cow::Owned`.
#[derive(Debug)]
pub(crate) struct PreprocessorResult<'input> {
    /// The preprocessed document text.
    pub(crate) text: Cow<'input, str>,
    /// Byte ranges where specific leveloffset values apply.
    /// Used by the parser to adjust section levels.
    pub(crate) leveloffset_ranges: Vec<LeveloffsetRange>,
    pub(crate) leveloffset_scopes: Vec<LeveloffsetScope>,
    /// Byte ranges mapping preprocessed output back to source files.
    /// Used by the parser to produce accurate file/line info in warnings.
    pub(crate) source_ranges: Vec<SourceRange>,
    /// Fully included `AsciiDoc` source names, relative to the entry base directory,
    /// without their extensions. Partial and unsuccessful includes are omitted.
    pub(crate) included_files: HashSet<String>,
    pub(crate) conditionals: Vec<ConditionalEvaluation>,
    /// Front matter captured from the primary input. Included front matter does not replace it.
    pub(crate) front_matter: Option<String>,
    comment_context: comment::BlockContext,
}

impl PreprocessorResult<'_> {
    /// Materialize any borrowed text into an owned `PreprocessorResult<'static>`.
    /// Used by `process_file` / `process_reader` where the source buffer is a
    /// local and cannot outlive the function.
    fn into_owned(self) -> PreprocessorResult<'static> {
        PreprocessorResult {
            text: Cow::Owned(self.text.into_owned()),
            leveloffset_ranges: self.leveloffset_ranges,
            leveloffset_scopes: self.leveloffset_scopes,
            source_ranges: self.source_ranges,
            included_files: self.included_files,
            conditionals: self.conditionals,
            front_matter: self.front_matter,
            comment_context: self.comment_context,
        }
    }
}

struct NestedPreprocessorResult {
    result: PreprocessorResult<'static>,
    document_attributes: DocumentAttributes<'static>,
}

#[derive(Debug)]
struct SkimmedFrontMatter {
    value: String,
    lines_consumed: usize,
}

/// Recognize YAML-style front matter at the start of a reader buffer.
///
/// Both delimiters must be exactly `---`. If the closing delimiter is absent,
/// the caller must keep the original buffer unchanged.
fn skim_front_matter<'a>(mut lines: impl Iterator<Item = &'a str>) -> Option<SkimmedFrontMatter> {
    if lines.next()? != "---" {
        return None;
    }

    let mut value = String::new();
    for (index, line) in lines.enumerate() {
        if line == "---" {
            return Some(SkimmedFrontMatter {
                value,
                lines_consumed: index + 2,
            });
        }
        if index > 0 {
            value.push('\n');
        }
        value.push_str(line);
    }
    None
}

fn consume_front_matter<'a>(
    lines: &mut impl Iterator<Item = &'a str>,
    line_number: &mut usize,
    capture: bool,
    front_matter: Option<SkimmedFrontMatter>,
) -> Option<String> {
    let front_matter = front_matter?;
    for _ in 0..front_matter.lines_consumed {
        lines.next();
    }
    *line_number += front_matter.lines_consumed;
    if !capture {
        return None;
    }
    Some(front_matter.value)
}

/// Per-directive context bundling position and file information that
/// would otherwise need to be threaded individually through every
/// directive helper (and push the argument count past clippy's limit).
#[derive(Debug)]
struct DirectiveContext<'a> {
    input_line: usize,
    source_line: usize,
    current_offset: usize,
    source_origin: Option<&'a SourceOrigin>,
}

impl DirectiveContext<'_> {
    fn current_file(&self) -> Option<&Path> {
        self.source_origin.and_then(SourceOrigin::as_path)
    }
}

/// Line prefixes of the preprocessor directives that `process_inner` rewrites.
///
/// `try_pass_through` and `process_directive_line` must agree on what counts as a
/// directive: if the fast path misses one the slow path would have rewritten, the
/// directive is silently left as literal content.
const DIRECTIVE_PREFIXES: [&str; 4] = ["include::", "ifdef::", "ifndef::", "ifeval::"];

/// Line prefixes of the conditional directives that a leading backslash escapes.
///
/// Unlike `DIRECTIVE_PREFIXES`, this includes `endif::`. `try_pass_through` need
/// not stop at a bare `endif::`: it only closes a conditional that an opening
/// directive started, and that opening line already forces the slow path.
const ESCAPABLE_CONDITIONAL_PREFIXES: [&str; 4] = ["ifdef::", "ifndef::", "ifeval::", "endif::"];

// The separator after :name: is required and is outside the value, so
// `:name:text \` is not an attribute entry. A lone backslash value must not
// consume the following line as a continuation.
fn has_attribute_continuation(line: &str) -> bool {
    line.strip_prefix(':')
        .and_then(|entry| entry.split_once(':'))
        .and_then(|(_, value)| value.strip_prefix([' ', '\t']))
        .is_some_and(|value| value.trim_start_matches([' ', '\t']).ends_with(" \\"))
}

/// Whether `line` has the complete outer shape of an Asciidoctor include
/// directive.
///
/// Attribute-list parsing happens later. At this boundary only the target shell
/// matters: it must be non-empty, contain no `[`, and have no leading or
/// trailing ASCII whitespace. Internal whitespace is valid.
fn has_include_directive_shape(line: &str) -> bool {
    let Some(target_and_attributes) = line
        .strip_prefix("include::")
        .and_then(|body| body.strip_suffix(']'))
    else {
        return false;
    };
    let Some((target, _attributes)) = target_and_attributes.split_once('[') else {
        return false;
    };
    let Some((first, last)) = target.as_bytes().first().zip(target.as_bytes().last()) else {
        return false;
    };

    !first.is_ascii_whitespace() && !last.is_ascii_whitespace()
}

/// Whether the line is a backslash-escaped directive, which `process_inner`
/// unescapes rather than acting on.
fn is_escaped_directive(line: &str) -> bool {
    line.strip_prefix('\\').is_some_and(|rest| {
        if rest.starts_with("include::") {
            has_include_directive_shape(rest)
        } else {
            ESCAPABLE_CONDITIONAL_PREFIXES
                .iter()
                .any(|prefix| rest.starts_with(prefix))
        }
    })
}

/// Caller permissions, include limits, and block state for one parse.
#[derive(Debug, Clone)]
struct IncludeContext {
    allows_uri_read: bool,
    depth: usize,
    max_depth: usize,
    local_depth_limit: Option<usize>,
    // Clones share one counter across all sibling and nested includes.
    remaining_include_bytes: Rc<Cell<usize>>,
    block_context: comment::BlockContext,
}

impl IncludeContext {
    fn root(options: &Options<'_>) -> Self {
        let max_depth = options
            .document_attributes
            .get(crate::document_attribute::MAX_INCLUDE_DEPTH_ATTR)
            .and_then(DocumentAttributeValue::as_integer)
            .unwrap_or(crate::document_attribute::DEFAULT_MAX_INCLUDE_DEPTH);
        let max_depth = usize::try_from(max_depth).unwrap_or(usize::MAX);
        Self {
            allows_uri_read: options.document_attributes.contains_key("allow-uri-read"),
            depth: 0,
            max_depth,
            local_depth_limit: None,
            remaining_include_bytes: Rc::new(Cell::new(options.max_total_include_bytes())),
            block_context: comment::BlockContext::default(),
        }
    }

    fn nested(self) -> Self {
        Self {
            depth: self.depth.saturating_add(1),
            ..self
        }
    }

    /// Count each selection before processing its nested directives. Repeated
    /// includes count each time; a child's output is not counted again in its parents.
    /// Nonempty selections reserve a newline for separation from adjacent text.
    fn consume_include_bytes(&self, content: &str) -> bool {
        let bytes = content
            .len()
            .saturating_add(usize::from(!content.is_empty()));
        let Some(remaining) = self.remaining_include_bytes.get().checked_sub(bytes) else {
            return false;
        };
        self.remaining_include_bytes.set(remaining);
        true
    }

    /// The limit that stops this include from being expanded, if it is blocked:
    /// `0` when includes are disabled outright, a positive depth when the limit
    /// was reached. `Secure` mode neutralizes includes in `Include::lines`, so the
    /// directive is left for that path to handle.
    fn blocked_limit(&self, safe_mode: crate::SafeMode) -> Option<usize> {
        (safe_mode != crate::SafeMode::Secure && self.depth >= self.max_depth)
            .then_some(self.local_depth_limit.unwrap_or(self.max_depth))
    }
}

/// Origin used to resolve includes while preprocessing a source.
///
/// URI origins retain their exact spelling because Asciidoctor resolves nested
/// URI targets by literal directory-and-target concatenation rather than RFC URL
/// joining or filesystem resolution. Local origins retain the entry input's
/// `base_dir`, which resolves entry includes and remains the Safe/Server boundary;
/// nested includes derive their resolution directory from the containing file.
#[derive(Debug, Clone)]
enum SourceOrigin {
    File {
        path: PathBuf,
        base_dir: PathBuf,
        is_entry: bool,
    },
    Memory {
        base_dir: Option<PathBuf>,
    },
    Uri(String),
}

impl SourceOrigin {
    fn include_name(&self) -> Option<String> {
        let name = match self {
            Self::File { path, base_dir, .. } => {
                let shared = path
                    .components()
                    .zip(base_dir.components())
                    .take_while(|(left, right)| left == right)
                    .count();
                let mut relative = PathBuf::new();
                for component in base_dir.components().skip(shared) {
                    if !matches!(component, Component::Normal(_)) {
                        return path.with_extension("").to_str().map(str::to_owned);
                    }
                    relative.push("..");
                }
                relative.extend(path.components().skip(shared));
                relative.to_string_lossy().replace('\\', "/")
            }
            Self::Uri(uri) => uri.clone(),
            Self::Memory { .. } => return None,
        };
        name.rsplit_once('.').map(|(stem, _)| stem.to_string())
    }

    fn entry_file(path: &Path, base_override: Option<&Path>) -> Result<Self, Error> {
        let absolute_path = absolute_normalized(path)?;
        let default_base = absolute_path.parent().unwrap_or(&absolute_path);
        let base_dir = absolute_normalized(base_override.unwrap_or(default_base))?;
        Ok(Self::File {
            path: path.to_path_buf(),
            base_dir,
            is_entry: true,
        })
    }

    fn memory(base_override: Option<&Path>) -> Self {
        Self::Memory {
            base_dir: base_override.map(Path::to_path_buf),
        }
    }

    pub(super) fn as_path(&self) -> Option<&Path> {
        match self {
            Self::File { path, .. } => Some(path),
            Self::Memory { .. } => None,
            Self::Uri(uri) => Some(Path::new(uri)),
        }
    }
}

/// One-based source line, byte offset, and indentation shift for an emitted line
/// or the first line of a contiguous source range.
#[derive(Debug, Clone, Copy)]
struct SourceLineOrigin {
    pub(super) line: usize,
    pub(super) offset: usize,
    pub(super) column_shift: isize,
}

impl SourceLineOrigin {
    fn one_to_one(line: usize, offset: usize) -> Self {
        Self {
            line,
            offset,
            column_shift: 0,
        }
    }
}

/// Make a path absolute and collapse `.` and `..` without resolving symlinks.
/// For example, `/workspace/docs/chapters/../shared.adoc` becomes
/// `/workspace/docs/shared.adoc`, even if `chapters` is a symlink.
fn absolute_normalized(path: &Path) -> Result<PathBuf, Error> {
    let absolute = std::path::absolute(path)?;
    let mut normalized = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::Prefix(prefix) => normalized.push(prefix.as_os_str()),
            Component::RootDir => normalized.push(component.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if normalized
                    .components()
                    .next_back()
                    .is_some_and(|last| matches!(last, Component::Normal(_)))
                {
                    normalized.pop();
                }
            }
            Component::Normal(segment) => normalized.push(segment),
        }
    }
    Ok(normalized)
}

/// An open block-form conditional and whether its content is active after
/// accounting for every enclosing conditional.
#[derive(Debug)]
struct ConditionalFrame<'input> {
    conditional: conditional::Conditional<'input>,
    active: bool,
    opening_line: usize,
    evaluation: usize,
}

/// Mutable state accumulated during preprocessing.
struct PreprocessorState<'input> {
    input: &'input str,
    output: Vec<Cow<'input, str>>,
    /// A maximal run of unchanged output lines borrowed directly from `input`.
    /// Interior newlines are part of the range; the newline after the final line
    /// is supplied when output chunks are joined.
    borrowed_run: Option<Range<usize>>,
    byte_offset: usize,
    leveloffset_ranges: Vec<LeveloffsetRange>,
    leveloffset_scopes: Vec<LeveloffsetScope>,
    current_leveloffset: isize,
    leveloffset_index: Option<usize>,
    source_ranges: Vec<SourceRange>,
    included_files: HashSet<String>,
    conditionals: Vec<ConditionalEvaluation>,
    /// The file the in-progress output is being read from, used as the `file`
    /// of the main-file [`SourceRange`]s recorded below. `None` for stdin/string
    /// input — ranges are still recorded (so line/offset remapping works) with a
    /// `None` file.
    source_file: Option<Arc<PathBuf>>,
    /// Byte offset of each 1-indexed source line in the (normalized) primary input,
    /// so a run/chunk anchored at a source line can record its origin-file byte
    /// offset. `src_line_starts[n - 1]` is the start of source line `n`.
    src_line_starts: Vec<usize>,
    /// Original coordinates for compacted include input. Empty for ordinary
    /// whole-source preprocessing, where input and source lines are identical.
    line_origins: Vec<SourceLineOrigin>,
    /// The open main-file source range: byte offset in the output where the
    /// current contiguous run began, and the original source line/offset it maps to.
    run: Option<MainFileRun>,
    /// The source line the next contiguous main-file output line is expected to
    /// have. A mismatch means the source skipped lines (a dropped comment, a
    /// stripped conditional, …) and the current run must be closed.
    run_expected_src_line: usize,
}

/// Bookkeeping for a contiguous run of main-file output whose source lines are
/// consecutive, so a single [`SourceRange`] maps it back to the original file.
#[derive(Debug, Clone, Copy)]
struct MainFileRun {
    out_start: usize,
    origin: SourceLineOrigin,
}

impl<'input> PreprocessorState<'input> {
    fn new(
        input: &'input str,
        source_origin: Option<&SourceOrigin>,
        line_origins: Vec<SourceLineOrigin>,
    ) -> Self {
        let mut src_line_starts = vec![0];
        src_line_starts.extend(
            input
                .bytes()
                .enumerate()
                .filter_map(|(idx, byte)| (byte == b'\n').then_some(idx + 1)),
        );
        Self {
            input,
            output: Vec::new(),
            borrowed_run: None,
            byte_offset: 0,
            leveloffset_ranges: Vec::new(),
            leveloffset_scopes: Vec::new(),
            current_leveloffset: 0,
            leveloffset_index: None,
            source_ranges: Vec::new(),
            included_files: HashSet::new(),
            conditionals: Vec::new(),
            source_file: source_origin
                .and_then(|origin| origin.as_path().map(|path| Arc::new(path.to_path_buf()))),
            src_line_starts,
            line_origins,
            run: None,
            run_expected_src_line: 1,
        }
    }

    fn record_leveloffset(&mut self, options: &Options<'_>) {
        let value = options
            .document_attributes
            .text("leveloffset")
            .map_or(0, crate::document_attribute::ruby_to_isize);
        if self.current_leveloffset == value {
            return;
        }
        self.finish_leveloffset();
        self.current_leveloffset = value;
        self.leveloffset_index = Some(self.leveloffset_ranges.len());
        self.leveloffset_ranges
            .push(LeveloffsetRange::new(self.byte_offset, usize::MAX, value));
    }

    fn finish_leveloffset(&mut self) {
        if let Some(range) = self
            .leveloffset_index
            .and_then(|index| self.leveloffset_ranges.get_mut(index))
        {
            range.end_offset = self.byte_offset.saturating_add(1);
        }
    }

    fn into_result(
        mut self,
        front_matter: Option<String>,
        comment_context: comment::BlockContext,
    ) -> PreprocessorResult<'static> {
        self.flush_run();
        self.flush_borrowed_run();
        self.finish_leveloffset();
        PreprocessorResult {
            text: Cow::Owned(self.output.join("\n")),
            leveloffset_ranges: self.leveloffset_ranges,
            leveloffset_scopes: self.leveloffset_scopes,
            source_ranges: self.source_ranges,
            included_files: self.included_files,
            conditionals: self.conditionals,
            front_matter,
            comment_context,
        }
    }

    /// Flush the pending unchanged source run into a single borrowed output
    /// chunk. This is the key slow-path allocation invariant: retained source
    /// lines are grouped by contiguous input range instead of owned one-by-one.
    fn flush_borrowed_run(&mut self) {
        if let Some(range) = self.borrowed_run.take() {
            self.output.push(Cow::Borrowed(&self.input[range]));
        }
    }

    /// Emit a line that cannot be coalesced with unchanged source text.
    fn push_line(&mut self, line: Cow<'input, str>) {
        self.flush_borrowed_run();
        self.byte_offset += line.len() + 1;
        self.output.push(line);
    }

    /// Emit an unchanged line from the primary input. Consecutive source lines
    /// extend a single borrowed range, including their interior newlines.
    fn push_source_line(&mut self, line: &'input str, src_line: usize) {
        self.note_source_line(src_line);

        let start = self.src_offset_of_line(src_line);
        let end = start + line.len();
        debug_assert_eq!(self.input.get(start..end), Some(line));

        if let Some(range) = &mut self.borrowed_run
            && range.end.checked_add(1) == Some(start)
        {
            range.end = end;
        } else {
            self.flush_borrowed_run();
            self.borrowed_run = Some(start..end);
        }
        self.byte_offset += line.len() + 1;
    }

    /// Byte offset of 1-indexed source `line` in the primary input.
    fn src_offset_of_line(&self, line: usize) -> usize {
        self.src_line_starts
            .get(line.saturating_sub(1))
            .copied()
            .unwrap_or(0)
    }

    fn origin_of_line(&self, input_line: usize) -> SourceLineOrigin {
        self.line_origins
            .get(input_line.saturating_sub(1))
            .copied()
            .unwrap_or_else(|| {
                SourceLineOrigin::one_to_one(input_line, self.src_offset_of_line(input_line))
            })
    }

    /// Account a simple one-source-line → one-output-line emission, extending the
    /// current run or starting a fresh one when the source line is not
    /// consecutive with the previous emitted line. Call **before** `push_line`.
    fn note_source_line(&mut self, input_line: usize) {
        let origin = self.origin_of_line(input_line);
        if self.run.is_some()
            && (origin.line != self.run_expected_src_line
                || self
                    .run
                    .is_some_and(|run| run.origin.column_shift != origin.column_shift))
        {
            self.flush_run();
        }
        if self.run.is_none() {
            self.run = Some(MainFileRun {
                out_start: self.byte_offset,
                origin,
            });
        }
        self.run_expected_src_line = origin.line + 1;
    }

    /// Record a [`SourceRange`] mapping the preprocessed span `[start_offset,
    /// end_offset)` back to `file` (resolved, for diagnostics) and `file_chain` (the
    /// include targets as written, for the ASG) at `start_line` / `source_start_offset`.
    fn push_source_range(
        &mut self,
        start_offset: usize,
        end_offset: usize,
        file: Option<PathBuf>,
        file_chain: Vec<String>,
        origin: SourceLineOrigin,
    ) {
        self.source_ranges.push(SourceRange {
            start_offset,
            end_offset,
            file,
            file_chain,
            start_line: origin.line,
            source_start_offset: origin.offset,
            column_shift: origin.column_shift,
        });
    }

    /// Close the open run, recording its `[out_start, byte_offset)` span as a
    /// main-file [`SourceRange`]. No-op when no bytes were emitted.
    fn flush_run(&mut self) {
        if let Some(run) = self.run.take()
            && self.byte_offset > run.out_start
        {
            self.push_source_range(
                run.out_start,
                self.byte_offset,
                self.source_file.as_deref().cloned(),
                // Own content: the include chain is empty here; an enclosing
                // `include::` prepends its target when this file's ranges are merged.
                Vec::new(),
                run.origin,
            );
        }
    }

    /// Emit synthesized content (an active single-line conditional) as its own
    /// standalone [`SourceRange`] anchored at `src_start_line`, so it never
    /// shares a run with surrounding lines whose output-newline count would
    /// otherwise be miscounted.
    fn push_chunk(&mut self, content: String, input_line: usize) {
        self.flush_run();
        let start = self.byte_offset;
        let origin = self.origin_of_line(input_line);
        self.push_line(Cow::Owned(content));
        self.push_source_range(
            start,
            self.byte_offset,
            self.source_file.as_deref().cloned(),
            Vec::new(),
            origin,
        );
    }
}

/// BOM (Byte Order Mark) patterns for encoding detection
const BOM_PATTERNS: &[(&[u8], &Encoding, usize, &str)] = &[
    (&[0xEF, 0xBB, 0xBF], UTF_8, 3, "UTF-8"),
    (&[0xFF, 0xFE], UTF_16LE, 2, "UTF-16 LE"),
    (&[0xFE, 0xFF], UTF_16BE, 2, "UTF-16 BE"),
];

/// Reads a file and decodes it based on BOM (Byte Order Mark) or explicit encoding.
///
/// Supports:
/// - UTF-8 with BOM (EF BB BF)
/// - UTF-16 LE with BOM (FF FE)
/// - UTF-16 BE with BOM (FE FF)
/// - UTF-8 without BOM (fallback)
/// - Explicit encoding via `encoding` parameter
///
/// # Errors
/// Returns an error if:
/// - The file cannot be read
/// - The file is not valid UTF-8 and has no BOM
pub(crate) fn read_and_decode_file(
    file_path: &Path,
    encoding: Option<&str>,
) -> Result<String, Error> {
    let bytes = std::fs::read(file_path)?;
    decode_bytes(&bytes, encoding, &file_path.display().to_string())
}

/// Decode source bytes using an explicit encoding, BOM detection, or UTF-8.
fn decode_bytes(bytes: &[u8], encoding: Option<&str>, source: &str) -> Result<String, Error> {
    // If there was an encoding specified, decode the entire file as that
    if let Some(enc_label) = encoding {
        if let Some(encoding) = Encoding::for_label(enc_label.as_bytes()) {
            if encoding == UTF_16LE
                && enc_label.eq_ignore_ascii_case("utf-16")
                && !bytes.starts_with(&[0xFF, 0xFE])
                && !bytes.starts_with(&[0xFE, 0xFF])
            {
                return Err(Error::UnrecognizedEncodingInFile(source.to_string()));
            }
            let (cow, _, had_errors) = encoding.decode(bytes);
            if had_errors {
                return Err(Error::UnrecognizedEncodingInFile(source.to_string()));
            }
            return Ok(cow.into_owned());
        }
        // Asciidoctor silently ignores an unknown Ruby encoding label, then
        // falls back to BOM sniffing or UTF-8.
        return decode_bytes(bytes, None, source);
    }

    // Check for BOM patterns and decode accordingly
    for (bom, encoding, skip, _name) in BOM_PATTERNS {
        if bytes.starts_with(bom)
            && let Some(content) = bytes.get(*skip..)
        {
            let (cow, _, had_errors) = encoding.decode(content);
            if had_errors {
                return Err(Error::UnrecognizedEncodingInFile(source.to_string()));
            }
            return Ok(cow.into_owned());
        }
    }

    // If no BOM, try decoding as UTF-8 directly
    let (cow, _, had_errors) = UTF_8.decode(bytes);
    if !had_errors {
        return Ok(cow.into_owned());
    }

    // If you get here, the file is not valid UTF-8 (and no BOM)
    Err(Error::UnrecognizedEncodingInFile(source.to_string()))
}

/// Preprocessor shared across `Include` / `Conditional` / `Tag` helpers.
///
/// Carries a warning sink (`Rc<RefCell<WarningCollection>>`) that the caller
/// — typically `parse_input` / `parse_inline` in `lib.rs` — also hands
/// to the later `ParserState`. That makes preprocessor warnings
/// (missing includes, unclosed tags, bad attribute lines, if/endif
/// mismatches, ...) reach `ParseResult::warnings()` alongside grammar
/// warnings.
///
/// All public entry points take the handle explicitly; the struct is
/// a carrier so nested `&self` helpers can report warnings and retain include
/// context across recursive preprocessing.
#[derive(Debug)]
pub(crate) struct Preprocessor {
    warnings: Rc<RefCell<WarningCollection>>,
    include_context: IncludeContext,
}

impl Preprocessor {
    fn new(options: &Options<'_>, warnings: Rc<RefCell<WarningCollection>>) -> Self {
        Self {
            warnings,
            include_context: IncludeContext::root(options),
        }
    }

    /// Preprocessor for the content of a resolved include: one level deeper than
    /// the include that produced it. Keeps the depth increment in one place
    /// instead of at each site that recurses.
    fn nested(warnings: &Rc<RefCell<WarningCollection>>, context: IncludeContext) -> Self {
        Self {
            warnings: Rc::clone(warnings),
            include_context: context.nested(),
        }
    }

    fn recover_content_at(&self, message: impl Into<Cow<'static, str>>, location: SourceLocation) {
        let warning = Warning::new(
            WarningKind::ContentRecovery {
                message: message.into(),
            },
            Some(location),
        );
        warning.emit_trace();
        self.warnings.borrow_mut().push(warning);
    }
}

impl Preprocessor {
    /// Helper to create a `SourceLocation` from preprocessor context (line-level precision).
    ///
    /// Since the preprocessor operates line-by-line and doesn't track column positions,
    /// we use column=1 as a placeholder. The line number and offset still provide
    /// useful location information for error messages.
    fn create_source_location(line_number: usize, file_parent: Option<&Path>) -> SourceLocation {
        SourceLocation {
            file: file_parent.map(Path::to_path_buf),
            // Preprocessor doesn't track column — use 0 as placeholder.
            location: Location::point(Position::from_line_col(line_number, 0)),
        }
    }

    /// Normalize line endings and trailing whitespace.
    ///
    /// Fast path: when the input already uses LF line endings, has no trailing
    /// whitespace on any line, and no embedded CR characters, return
    /// `Cow::Borrowed` (optionally trimming a single trailing newline to match
    /// `str::lines`'s drop-trailing-empty behavior). Slow path: rebuild the
    /// buffer line-by-line as before.
    fn normalize(input: &str) -> Cow<'_, str> {
        // Match the original behavior of `input.lines()`: a single trailing
        // newline (`\n` or `\r\n`) is dropped.
        let trimmed = input
            .strip_suffix("\r\n")
            .or_else(|| input.strip_suffix('\n'))
            .unwrap_or(input);
        // Any `\r` (including inside `\r\n` pairs) or trailing whitespace on a
        // line forces a rebuild.
        let needs_rebuild = trimmed.as_bytes().contains(&b'\r')
            || trimmed
                .split('\n')
                .any(|line| matches!(line.as_bytes().last(), Some(b' ' | b'\t')));
        if !needs_rebuild {
            return Cow::Borrowed(trimmed);
        }
        let mut result = String::with_capacity(input.len());
        for (i, line) in input.lines().map(str::trim_end).enumerate() {
            if i > 0 {
                result.push('\n');
            }
            result.push_str(line);
        }
        Cow::Owned(result)
    }

    /// Decides whether the normalized `text` can be used as-is, letting the
    /// caller skip the full line-by-line rebuild in [`Self::process_inner`].
    ///
    /// Returns the final scanner when `process_inner` would produce byte-identical
    /// output, so the caller returns the normalized text directly (zero-copy,
    /// preserving any borrow from the original input). Returns `None` as soon
    /// as it spots something `process_inner` would rewrite: an
    /// directive, a multi-line attribute continuation, or a dropped line comment.
    ///
    /// Read-only: attribute-driven styles use a private copy of the attribute
    /// values, leaving the document's assignments to downstream parsing.
    ///
    /// Comment-block contents bypass preprocessing. Outside those blocks,
    /// directives remain active even inside a listing or passthrough block,
    /// matching asciidoctor. Verbatim tracking keeps slash delimiters and
    /// line comments inside those blocks literal.
    fn try_pass_through(
        &self,
        text: &str,
        setext: bool,
        options: &Options<'_>,
    ) -> Option<CommentScanner> {
        let attributes = &options.document_attributes;
        // Dropping an adjacent line comment is the one rewrite that can't be
        // spotted with a simple per-line check: whether a `//` line is dropped
        // depends on the previous line and on being outside a verbatim block.
        // Use the same scanner as the slow path so preserved comments alone
        // do not force a rebuild.
        let mut scanner = CommentScanner::new(
            setext,
            self.include_context.block_context.clone(),
            options.compatibility_mode,
        );
        let mut style_options = (text.contains('{')
            && text
                .lines()
                .any(|line| line.starts_with('[') && line.contains('{')))
        .then(|| options.clone());
        for line in text.lines() {
            if scanner.preserves_comment_line(line) {
                scanner.record(line, attributes);
                continue;
            }
            if scanner.allows_attribute_entries()
                && (line.starts_with(":leveloffset:")
                    || line.starts_with(":leveloffset!:")
                    || line.starts_with(":!leveloffset:"))
            {
                return None;
            }
            // `process_inner` unescapes escaped directives.
            if is_escaped_directive(line) {
                return None;
            }
            // `process_inner` reads continuation lines as part of the entry,
            // never as directives or delimiters, which this scan can't tell.
            if scanner.allows_attribute_entries() && has_attribute_continuation(line) {
                return None;
            }
            // Directive lines: include::, ifdef::, ifndef::, ifeval::
            if has_include_directive_shape(line)
                || DIRECTIVE_PREFIXES[1..]
                    .iter()
                    .any(|prefix| line.starts_with(prefix))
            {
                return None;
            }
            if let Some(options) = style_options.as_mut()
                && line.starts_with(':')
                && scanner.allows_attribute_entries()
            {
                attribute::parse_line(options, line).ok()?;
            }
            let attributes = style_options
                .as_ref()
                .map_or(attributes, |options| &options.document_attributes);
            if scanner.at_table_delimiter(line) || scanner.at_verbatim_delimiter(line) {
                scanner.record(line, attributes);
                continue;
            }
            if scanner.drops(line) {
                // `process_inner` would drop this adjacent comment, so the text
                // is not byte-identical — force the rebuild.
                return None;
            }
            scanner.record(line, attributes);
        }
        Some(scanner)
    }

    #[tracing::instrument(skip_all, fields(safe_mode = ?options.safe_mode))]
    pub(crate) fn process_reader<R: std::io::Read>(
        mut reader: R,
        options: &Options<'_>,
        warnings: Rc<RefCell<WarningCollection>>,
    ) -> Result<PreprocessorResult<'static>, Error> {
        let mut input = String::new();
        reader.read_to_string(&mut input).inspect_err(|e| {
            tracing::error!(error_kind = ?e.kind(), "failed to read from reader");
        })?;
        // The local `input` cannot outlive this function, so materialize any
        // borrowed text into an owned result.
        let source_origin = SourceOrigin::memory(options.base_dir.as_deref());
        let preprocessor = Self::new(options, warnings);
        let mut options = options.clone();
        Ok(preprocessor
            .process_inner(&input, Some(&source_origin), &mut options)?
            .into_owned())
    }

    #[tracing::instrument(skip_all, fields(input_len = input.len(), safe_mode = ?options.safe_mode))]
    pub(crate) fn process<'input>(
        input: &'input str,
        options: &Options<'_>,
        warnings: Rc<RefCell<WarningCollection>>,
    ) -> Result<PreprocessorResult<'input>, Error> {
        let source_origin = SourceOrigin::memory(options.base_dir.as_deref());
        let preprocessor = Self::new(options, warnings);
        let mut options = options.clone();
        preprocessor.process_inner(input, Some(&source_origin), &mut options)
    }

    /// Process text from a file that the caller has already read.
    #[tracing::instrument(skip_all, fields(safe_mode = ?options.safe_mode))]
    pub(crate) fn process_with_file<'input>(
        input: &'input str,
        file_path: &Path,
        options: &Options<'_>,
        warnings: Rc<RefCell<WarningCollection>>,
    ) -> Result<PreprocessorResult<'input>, Error> {
        let source_origin = SourceOrigin::entry_file(file_path, options.base_dir.as_deref())?;
        let preprocessor = Self::new(options, warnings);
        let mut options = options.clone();
        preprocessor.process_inner(input, Some(&source_origin), &mut options)
    }

    #[cfg(test)]
    #[tracing::instrument(skip_all, fields(safe_mode = ?options.safe_mode))]
    fn process_file<P: AsRef<Path>>(
        file_path: P,
        options: &Options<'_>,
        warnings: Rc<RefCell<WarningCollection>>,
    ) -> Result<PreprocessorResult<'static>, Error> {
        if file_path.as_ref().parent().is_some() {
            // Use read_and_decode_file to support UTF-8, UTF-16 LE, and UTF-16 BE with BOM
            let input = read_and_decode_file(file_path.as_ref(), None)?;
            let source_origin =
                SourceOrigin::entry_file(file_path.as_ref(), options.base_dir.as_deref())?;
            let preprocessor = Self::new(options, warnings);
            let mut options = options.clone();
            Ok(preprocessor
                .process_inner(&input, Some(&source_origin), &mut options)?
                .into_owned())
        } else {
            Err(Error::InvalidIncludePath(
                Box::new(Self::create_source_location(1, Some(file_path.as_ref()))),
                file_path.as_ref().to_path_buf(),
            ))
        }
    }

    /// Process an include directive.
    ///
    /// Returns the included content along with any leveloffset that applies.
    #[tracing::instrument(skip_all, fields(line_number = line_number, current_offset = current_offset))]
    fn process_include(
        &self,
        line: &str,
        line_number: usize,
        current_offset: usize,
        source_origin: Option<&SourceOrigin>,
        options: &Options,
        include_context: IncludeContext,
    ) -> Result<Option<IncludeResult>, Error> {
        let Some(source_origin) = source_origin else {
            self.recover_content_at(
                format!("source origin is missing; include directive cannot be processed: {line}"),
                Self::create_source_location(line_number, None),
            );
            return Ok(None);
        };
        // Secure mode produces a link fallback even when include loading is disabled.
        static DENIED: DeniedIncludeSourceProvider = DeniedIncludeSourceProvider;
        let source_provider = match options.include_loader.provider() {
            Some(source_provider) => source_provider,
            None if options.safe_mode == crate::SafeMode::Secure => &DENIED,
            None => return Ok(None),
        };
        let include = match Include::parse(
            source_origin,
            line,
            LocationContext::new(line_number, current_offset, source_origin.as_path()),
            options,
            include_context,
            &self.warnings,
        ) {
            Ok(include) => include,
            Err(error @ (Error::Parse(..) | Error::InvalidLineRange(..) | Error::Url(..))) => {
                self.recover_content_at(
                    format!("invalid include directive; preserving source: {error}"),
                    Self::create_source_location(line_number, source_origin.as_path()),
                );
                return Ok(None);
            }
            Err(error) => return Err(error),
        };
        let attribute_list_as_written = line
            .strip_suffix(']')
            .and_then(|directive| directive.split_once('['))
            .map_or("", |(_, attributes)| attributes);
        Ok(Some(
            include.process(attribute_list_as_written, source_provider)?,
        ))
    }

    /// Join a wrapped attribute entry into one line for the preprocessor's
    /// attribute state. Returns the joined entry and the continuation lines
    /// it consumed, as written.
    #[tracing::instrument(skip_all, fields(line_number = line_number))]
    fn process_continuation<'a, I: Iterator<Item = &'a str>>(
        line: &str,
        lines: &mut std::iter::Peekable<I>,
        line_number: &mut usize,
    ) -> (String, Vec<&'a str>) {
        let mut attribute_content = String::with_capacity(line.len() * 2);
        let mut continuation_lines = Vec::new();
        if line.ends_with(" + \\") {
            attribute_content.push_str(line);
            attribute_content.push('\n');
        } else if line.ends_with(" \\") {
            attribute_content.push_str(line.trim_end_matches('\\'));
        }
        while let Some(&written) = lines.peek() {
            let next_line = written.trim();
            // An explicit continuation owns the next nonblank line, even if
            // it looks like another attribute declaration.
            if next_line.is_empty() {
                break;
            }
            lines.next();
            continuation_lines.push(written);
            *line_number += 1;
            // If we get here, and we get a hard wrap, keep everything as is.
            // If we get here, and we get a soft wrap, then remove the newline.
            // Anything else means we're at the end of the wrapped attribute, so
            // feed it and break.
            if next_line.ends_with(" + \\") {
                attribute_content.push_str(next_line);
                attribute_content.push('\n');
            } else if next_line.ends_with(" \\") {
                attribute_content.push_str(next_line.trim_end_matches('\\'));
            } else {
                attribute_content.push_str(next_line);
                break;
            }
        }
        (attribute_content, continuation_lines)
    }

    /// Check if a line is a verbatim or raw block delimiter.
    ///
    /// Verbatim/raw blocks preserve content literally, including comments.
    /// Recognized delimiters:
    /// - `----` (listing/source blocks) - 4+ hyphens
    /// - `....` (literal blocks) - 4+ periods
    /// - `++++` (passthrough blocks) - 4+ plus signs
    /// - ` ``` ` (markdown code fences) - 3+ backticks
    #[tracing::instrument(level = "trace", skip_all, fields(input_len = line.len()))]
    fn is_verbatim_delimiter(line: &str) -> Option<&str> {
        let trimmed = line.trim();

        // Check for markdown code fences (3+ backticks)
        if trimmed.starts_with("```") {
            return Some("```");
        }

        // Check for other delimiters (4+ chars)
        //
        // We need to fetch the same delimiter size to make sure we close the block
        // correctly, and the minimum size is 4.
        let mut chars = trimmed.chars();
        let first_char = chars.next()?;
        if first_char != '-' && first_char != '.' && first_char != '+' {
            return None;
        }
        let mut idx = 1;
        for next_char in chars {
            if next_char == first_char {
                idx += 1;
            } else {
                break;
            }
        }
        if idx >= 4 {
            return trimmed.get(..idx);
        }
        None
    }

    /// Handle the result of processing an include directive.
    /// Records leveloffset and source ranges, and extends output with included lines.
    ///
    /// This also merges nested ranges from included files, adjusting their byte offsets
    /// to be relative to the current output position. This enables proper accumulation
    /// through arbitrarily deep include nesting.
    fn handle_include_result(
        include_result: IncludeResult,
        state: &mut PreprocessorState<'_>,
        input_line: usize,
    ) {
        if include_result.synthetic {
            state.push_chunk(include_result.content, input_line);
            return;
        }

        Self::handle_regular_include_result(include_result, state);
    }

    /// Record and emit content read from an include, plus link fallbacks that
    /// have no source mapping of their own.
    fn handle_regular_include_result(
        include_result: IncludeResult,
        state: &mut PreprocessorState<'_>,
    ) {
        state.included_files.extend(include_result.included_files);
        state.conditionals.extend(include_result.conditionals);
        state.flush_borrowed_run();
        let start_offset = state.byte_offset;

        let mut content = include_result.content;
        let has_content = !content.is_empty();
        // An empty buffer emits no lines; a single newline emits one empty line.
        if content.contains("\r\n") {
            content = content.replace("\r\n", "\n");
        }
        if content.ends_with('\n') {
            content.pop();
        }
        let content_len = if has_content { content.len() + 1 } else { 0 };

        // If there's an effective leveloffset, record the range
        if let Some(leveloffset) = include_result.effective_leveloffset {
            state.leveloffset_ranges.push(LeveloffsetRange::new(
                start_offset,
                start_offset + content_len,
                leveloffset,
            ));
            tracing::trace!(
                leveloffset,
                start_offset,
                end_offset = start_offset + content_len,
                "Recording leveloffset range for include"
            );
        }

        // Merge nested leveloffset ranges from the included file.
        // Shift their byte offsets to be relative to the current output position.
        // This enables proper accumulation through nested includes (A→B→C).
        for nested_range in include_result.leveloffset_ranges {
            let adjusted_range = LeveloffsetRange {
                start_offset: nested_range.start_offset + start_offset,
                end_offset: nested_range.end_offset + start_offset,
                ..nested_range
            };
            tracing::trace!(
                original_start = nested_range.start_offset,
                original_end = nested_range.end_offset,
                adjusted_start = adjusted_range.start_offset,
                adjusted_end = adjusted_range.end_offset,
                leveloffset = adjusted_range.value,
                "Merging nested leveloffset range"
            );
            state.leveloffset_ranges.push(adjusted_range);
        }

        for mut scope in include_result.leveloffset_scopes {
            scope.range.start += start_offset;
            scope.range.end += start_offset;
            state.leveloffset_scopes.push(scope);
        }

        // Every selected target line already has a complete source range. Shift
        // those ranges into the parent output and prepend this include target to
        // each existing include chain.
        let target = include_result.target;
        for source_range in include_result.source_ranges {
            let mut file_chain = Vec::with_capacity(source_range.file_chain.len() + 1);
            file_chain.push(target.clone());
            file_chain.extend(source_range.file_chain);
            state.push_source_range(
                source_range.start_offset + start_offset,
                source_range.end_offset + start_offset,
                source_range.file,
                file_chain,
                SourceLineOrigin {
                    line: source_range.start_line,
                    offset: source_range.source_start_offset,
                    column_shift: source_range.column_shift,
                },
            );
        }

        state.byte_offset += content_len;
        if has_content {
            state.output.push(Cow::Owned(content));
        }
    }

    /// Process a block or single-line conditional directive.
    ///
    /// Returns `true` when `line` was a conditional directive and therefore
    /// must not be emitted as ordinary document content.
    fn process_conditional_line<'input>(
        &self,
        line: &'input str,
        ctx: &DirectiveContext<'_>,
        attributes: &DocumentAttributes,
        stack: &mut Vec<ConditionalFrame<'input>>,
        out: &mut PreprocessorState<'_>,
        scanner: &mut CommentScanner,
    ) -> Result<bool, Error> {
        if line.starts_with('[') || !line.contains("::") {
            return Ok(false);
        }

        // The `::` is required: a similarly prefixed block macro such as
        // `ifdefs::x[]` is ordinary content, not a malformed directive.
        if line.starts_with("ifdef::")
            || line.starts_with("ifndef::")
            || line.starts_with("ifeval::")
        {
            let mut content = String::new();
            let conditional = match conditional::parse_line(
                line,
                ctx.source_line,
                ctx.current_offset,
                ctx.current_file(),
            ) {
                Ok(conditional) => conditional,
                Err(Error::InvalidConditionalDirective(_)) => {
                    self.recover_content_at(
                        "invalid conditional directive; excluding unevaluable content",
                        Self::create_source_location(ctx.source_line, ctx.current_file()),
                    );
                    conditional::Conditional::unevaluable(line)
                }
                Err(error) => return Err(error),
            };
            let parent_active = stack.last().is_none_or(|frame| frame.active);
            let is_inline = conditional.has_inline_content();
            let active = parent_active
                && match conditional.is_true(
                    attributes,
                    &mut content,
                    ctx.source_line,
                    ctx.current_offset,
                    ctx.current_file(),
                ) {
                    Ok(active) => active,
                    Err(Error::InvalidIfEvalDirectiveMismatchedTypes(_)) => {
                        self.recover_content_at(
                            "ifeval operands have different types; excluding unevaluable content",
                            Self::create_source_location(ctx.source_line, ctx.current_file()),
                        );
                        false
                    }
                    Err(error) => return Err(error),
                };

            let evaluation = out.conditionals.len();
            out.conditionals.push(ConditionalEvaluation {
                file: out.source_file.clone(),
                start_line: ctx.source_line,
                active,
                inline: is_inline,
                end_line: None,
            });
            if is_inline {
                if active {
                    scanner.record_expansion(&content, attributes);
                    out.push_chunk(content, ctx.input_line);
                }
            } else {
                stack.push(ConditionalFrame {
                    conditional,
                    active,
                    opening_line: ctx.source_line,
                    evaluation,
                });
            }
            return Ok(true);
        }

        if line.starts_with("endif::")
            && let Some(frame) = stack.last()
        {
            let endif = match conditional::parse_endif(
                line,
                ctx.source_line,
                ctx.current_offset,
                ctx.current_file(),
            ) {
                Ok(endif) => endif,
                Err(Error::InvalidConditionalDirective(_)) => {
                    self.recover_content_at(
                        "invalid endif directive; leaving the current conditional open",
                        Self::create_source_location(ctx.source_line, ctx.current_file()),
                    );
                    return Ok(true);
                }
                Err(error) => return Err(error),
            };
            if !endif.closes(&frame.conditional) {
                self.recover_content_at(
                    "attribute mismatch between if and endif directives; leaving the current conditional open",
                    Self::create_source_location(ctx.source_line, ctx.current_file()),
                );
                return Ok(true);
            }
            if let Some(evaluation) = out.conditionals.get_mut(frame.evaluation) {
                evaluation.end_line = Some(ctx.source_line);
            }
            stack.pop();
            return Ok(true);
        }

        Ok(false)
    }

    fn process_directive_line<'input>(
        &self,
        line: &'input str,
        ctx: &DirectiveContext<'_>,
        options: &mut Options,
        out: &mut PreprocessorState<'input>,
        scanner: &mut CommentScanner,
    ) -> Result<(), Error> {
        if is_escaped_directive(line) {
            out.note_source_line(ctx.input_line);
            out.push_line(Cow::Borrowed(&line[1..]));
            scanner.record(&line[1..], &options.document_attributes);
        } else if has_include_directive_shape(line) {
            // Disabled loading preserves the directive, except in Secure mode,
            // which produces a link fallback without reading the target.
            if options.include_loader.provider().is_none()
                && options.safe_mode != crate::SafeMode::Secure
            {
                self.recover_content_at(
                    "include not read because include loading is disabled",
                    Self::create_source_location(ctx.source_line, ctx.current_file()),
                );
                out.push_source_line(line, ctx.input_line);
                scanner.record(line, &options.document_attributes);
                return Ok(());
            }
            if let Some(limit) = self.include_context.blocked_limit(options.safe_mode) {
                let message = if limit == 0 {
                    "include not read because maximum include depth is zero".to_owned()
                } else {
                    format!("maximum include depth of {limit} exceeded")
                };
                self.recover_content_at(
                    message,
                    Self::create_source_location(ctx.source_line, ctx.current_file()),
                );
                out.push_source_line(line, ctx.input_line);
                scanner.record(line, &options.document_attributes);
                return Ok(());
            }
            // Included content carries its own source ranges; close the main-file
            // run first so it does not overlap them.
            out.flush_run();
            if let Some(mut include_result) = self.process_include(
                line,
                ctx.source_line,
                ctx.current_offset,
                ctx.source_origin,
                options,
                IncludeContext {
                    block_context: scanner.block_context(),
                    ..self.include_context.clone()
                },
            )? {
                if let Some(context) = include_result.comment_context.take() {
                    // The child has already resolved attribute-driven styles
                    // in source order. Replaying with caller values can differ.
                    scanner.record_preprocessed(&include_result.content, context);
                } else {
                    scanner.record_expansion(&include_result.content, &options.document_attributes);
                }
                let document_attributes = include_result.document_attributes.take();
                Self::handle_include_result(include_result, out, ctx.input_line);
                if let Some(document_attributes) = document_attributes {
                    options.document_attributes = document_attributes;
                }
            } else {
                out.push_source_line(line, ctx.input_line);
                scanner.record(line, &options.document_attributes);
            }
        } else {
            out.push_source_line(line, ctx.input_line);
            scanner.record(line, &options.document_attributes);
        }
        Ok(())
    }

    #[tracing::instrument(skip_all, fields(input_len = input.len(), safe_mode = ?options.safe_mode))]
    fn process_inner<'input>(
        &self,
        input: &'input str,
        source_origin: Option<&SourceOrigin>,
        options: &mut Options<'_>,
    ) -> Result<PreprocessorResult<'input>, Error> {
        let normalized = Preprocessor::normalize(input);
        let setext = crate::grammar::setext::is_enabled(options.compatibility_mode);
        let front_matter = options
            .document_attributes
            .contains_key("skip-front-matter")
            .then(|| skim_front_matter(normalized.lines()))
            .flatten();

        // Fast path: no triggers means the slow rebuild would produce byte-identical
        // output. Return the normalized text directly, preserving any borrow from
        // the caller's input so that downstream parsing can be zero-copy.
        if front_matter.is_none()
            && !self.nested_attributes_must_propagate(&normalized)
            && let Some(scanner) = self.try_pass_through(&normalized, setext, options)
        {
            return Ok(PreprocessorResult {
                leveloffset_ranges: Self::initial_leveloffset_ranges(normalized.len(), options),
                leveloffset_scopes: Vec::new(),
                text: normalized,
                source_ranges: Vec::new(),
                included_files: HashSet::new(),
                conditionals: Vec::new(),
                front_matter: None,
                comment_context: scanner.block_context(),
            });
        }

        self.process_slow_path(
            &normalized,
            source_origin,
            options,
            setext,
            Vec::new(),
            front_matter,
        )
    }

    /// Preprocess a compacted include selection whose lines retain coordinates
    /// in the original target.
    fn process_mapped(
        &self,
        mut input: String,
        source_origin: &SourceOrigin,
        mut options: Options<'_>,
        line_origins: Vec<SourceLineOrigin>,
    ) -> Result<NestedPreprocessorResult, Error> {
        let normalized = Preprocessor::normalize(&input);
        let setext = crate::grammar::setext::is_enabled(options.compatibility_mode);
        let front_matter = options
            .document_attributes
            .contains_key("skip-front-matter")
            .then(|| skim_front_matter(normalized.lines()))
            .flatten();
        if front_matter.is_none()
            && !self.nested_attributes_must_propagate(&normalized)
            && let Some(scanner) = self.try_pass_through(&normalized, setext, &options)
        {
            let source_ranges = {
                let normalized_ref = normalized.as_ref();
                let mut state =
                    PreprocessorState::new(normalized_ref, Some(source_origin), line_origins);
                for (idx, line) in normalized_ref.lines().enumerate() {
                    state.note_source_line(idx + 1);
                    state.byte_offset += line.len() + 1;
                }
                state.flush_run();
                state.source_ranges
            };
            let leveloffset_ranges = Self::initial_leveloffset_ranges(normalized.len(), &options);
            let result = PreprocessorResult {
                text: Cow::Owned(match normalized {
                    Cow::Borrowed(text) => {
                        let len = text.len();
                        input.truncate(len);
                        input
                    }
                    Cow::Owned(text) => text,
                }),
                leveloffset_ranges,
                leveloffset_scopes: Vec::new(),
                source_ranges,
                included_files: HashSet::new(),
                conditionals: Vec::new(),
                front_matter: None,
                comment_context: scanner.block_context(),
            };
            return Ok(NestedPreprocessorResult {
                result,
                document_attributes: options.document_attributes.into_static(),
            });
        }

        let result = self.process_slow_path(
            &normalized,
            Some(source_origin),
            &mut options,
            setext,
            line_origins,
            front_matter,
        )?;
        Ok(NestedPreprocessorResult {
            result: result.into_owned(),
            document_attributes: options.document_attributes.into_static(),
        })
    }

    /// Rebuild a document that contains at least one preprocessor trigger.
    ///
    /// Keep this out of line so the much larger include/conditional machinery
    /// cannot perturb instruction layout for the common pass-through path.
    #[cold]
    #[inline(never)]
    fn process_slow_path<'input>(
        &self,
        normalized: &Cow<'input, str>,
        source_origin: Option<&SourceOrigin>,
        options: &mut Options<'_>,
        setext: bool,
        line_origins: Vec<SourceLineOrigin>,
        front_matter: Option<SkimmedFrontMatter>,
    ) -> Result<PreprocessorResult<'input>, Error> {
        // Slow path: at least one trigger fires (include, conditional,
        // multi-line attribute continuation, or escaped directive). Rebuild
        // line-by-line. The output is materialized before `normalized` drops,
        // whether normalization borrowed the caller's input or created a buffer.
        let normalized_ref = normalized.as_ref();

        let mut lines = normalized_ref.lines().peekable();
        let mut line_number = 1;
        let mut out = PreprocessorState::new(normalized_ref, source_origin, line_origins);
        out.record_leveloffset(options);
        // Tracks verbatim-block and previous-line context so adjacent line
        // comments can be dropped (matching asciidoctor's reader). See
        // `comment::CommentScanner`.
        let mut scanner = CommentScanner::new(
            setext,
            self.include_context.block_context.clone(),
            options.compatibility_mode,
        );
        let mut conditional_stack: Vec<ConditionalFrame<'_>> = Vec::new();
        let captured_front_matter = consume_front_matter(
            &mut lines,
            &mut line_number,
            self.include_context.depth == 0,
            front_matter,
        );
        if let Some(value) = &captured_front_matter {
            options
                .document_attributes
                .set_text("front-matter".into(), value.clone().into());
        }

        while let Some(line) = lines.next() {
            // Keep raw comment lines and their source coordinates before
            // considering directives or folding attribute continuations.
            if conditional_stack.last().is_none_or(|frame| frame.active)
                && scanner.preserves_comment_line(line)
            {
                out.push_source_line(line, line_number);
                scanner.record(line, &options.document_attributes);
                line_number += 1;
                continue;
            }
            let origin = out.origin_of_line(line_number);
            let ctx = DirectiveContext {
                input_line: line_number,
                source_line: origin.line,
                current_offset: origin.offset,
                source_origin,
            };
            if self.process_conditional_line(
                line,
                &ctx,
                &options.document_attributes,
                &mut conditional_stack,
                &mut out,
                &mut scanner,
            )? {
                line_number += 1;
                continue;
            }

            if conditional_stack.last().is_some_and(|frame| !frame.active) {
                line_number += 1;
                continue;
            }

            if scanner.allows_attribute_entries() && has_attribute_continuation(line) {
                // Apply the joined value here, but emit the source lines
                // unchanged: the grammar joins them again, so locations inside
                // the entry stay in source coordinates.
                let continuation_start_line = line_number;
                let (attribute_content, continuation_lines) =
                    Self::process_continuation(line, &mut lines, &mut line_number);
                attribute::parse_line(options, attribute_content.as_str())?;
                out.record_leveloffset(options);
                out.push_source_line(line, continuation_start_line);
                for (offset, continued) in continuation_lines.into_iter().enumerate() {
                    out.push_source_line(continued, continuation_start_line + 1 + offset);
                }
                scanner.record(line, &options.document_attributes);
                // `process_continuation` advanced `line_number` over the absorbed
                // continuation lines but not the attribute line itself; the `continue`
                // below skips the loop-tail increment, so account for it here to keep
                // `line_number` aligned with the source for everything that follows.
                line_number += 1;
                continue;
            } else if scanner.allows_attribute_entries() && line.starts_with(':') {
                attribute::parse_line(options, line.trim())?;
            }
            out.record_leveloffset(options);
            // Only emitted lines establish table/verbatim context; fences in
            // excluded conditionals cannot affect the following content.
            if scanner.at_table_delimiter(line) || scanner.at_verbatim_delimiter(line) {
                out.push_source_line(line, line_number);
            } else if line.starts_with("//") {
                if scanner.drops(line) {
                    // Drop the adjacent comment; don't `record` it, so a run of
                    // comments after content is dropped together. The dropped line
                    // breaks source-line continuity, closing the current run when
                    // the next content line is emitted.
                    line_number += 1;
                    continue;
                }
                out.push_source_line(line, line_number);
            } else if line.ends_with(']') && !line.starts_with('[') && line.contains("::") {
                self.process_directive_line(line, &ctx, options, &mut out, &mut scanner)?;
                line_number += 1;
                continue;
            } else {
                out.push_source_line(line, line_number);
            }
            scanner.record(line, &options.document_attributes);
            line_number += 1;
        }

        let file = source_origin.and_then(SourceOrigin::as_path);
        for frame in conditional_stack {
            self.recover_content_at(
                "conditional directive has no matching endif",
                Self::create_source_location(frame.opening_line, file),
            );
        }
        Ok(out.into_result(captured_front_matter, scanner.block_context()))
    }

    fn initial_leveloffset_ranges(len: usize, options: &Options<'_>) -> Vec<LeveloffsetRange> {
        let offset = options
            .document_attributes
            .text("leveloffset")
            .map_or(0, crate::document_attribute::ruby_to_isize);
        if offset == 0 {
            Vec::new()
        } else {
            vec![LeveloffsetRange::new(0, len.saturating_add(1), offset)]
        }
    }

    fn nested_attributes_must_propagate(&self, text: &str) -> bool {
        self.include_context.depth > 0 && text.lines().any(|line| line.starts_with(':'))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grammar::LineMap;
    use std::ffi::OsStr;

    #[test]
    fn include_catalog_distinguishes_full_and_partial_sources() -> Result<(), Error> {
        let options = Options::builder()
            .with_safe_mode(crate::SafeMode::Unsafe)
            .with_base_dir("fixtures/preprocessor/xref_catalog")
            .build()?;
        for (attributes, full) in [
            ("", true),
            ("opts=partial", false),
            ("lines=1..6", false),
            ("tag=body", false),
            ("tags=**", true),
            ("tags=**;*", true),
            ("tags=**;!*", false),
            ("tags=**;!body", false),
        ] {
            let input = format!("include::chapter.adoc[{attributes}]\n");
            let result = Preprocessor::process(&input, &options, Rc::default())?;
            assert_eq!(
                result.included_files.contains("chapter"),
                full,
                "{attributes}"
            );
        }
        Ok(())
    }

    #[test]
    fn include_catalog_retains_empty_and_nested_full_includes() -> Result<(), Error> {
        let options = Options::builder()
            .with_safe_mode(crate::SafeMode::Unsafe)
            .with_base_dir("fixtures/preprocessor/xref_catalog")
            .build()?;
        let result = Preprocessor::process(
            "include::entry.adoc[opts=partial]\ninclude::empty.adoc[]\ninclude::missing.adoc[opts=optional]\nifdef::absent[]\ninclude::excluded.adoc[]\nendif::[]\n",
            &options,
            Rc::default(),
        )?;
        assert_eq!(
            result.included_files,
            ["chapter".into(), "empty".into()].into()
        );

        for input in [
            "include::chapter.adoc[opts=partial]\ninclude::chapter.adoc[]\n",
            "include::chapter.adoc[]\ninclude::chapter.adoc[opts=partial]\n",
        ] {
            let result = Preprocessor::process(input, &options, Rc::default())?;
            assert!(result.included_files.contains("chapter"));
        }
        Ok(())
    }

    #[test]
    fn include_catalog_uses_paths_relative_to_the_root() -> Result<(), Error> {
        let options = Options::builder()
            .with_safe_mode(crate::SafeMode::Unsafe)
            .with_base_dir("fixtures/preprocessor")
            .build()?;
        let result = Preprocessor::process(
            "include::./xref_catalog/entry.adoc[]\n",
            &options,
            Rc::default(),
        )?;
        assert_eq!(
            result.included_files,
            ["xref_catalog/entry".into(), "xref_catalog/chapter".into()].into()
        );
        Ok(())
    }

    #[test]
    fn include_catalog_excludes_disabled_includes() -> Result<(), Error> {
        let options = Options::builder()
            .with_base_dir("fixtures/preprocessor/xref_catalog")
            .with_safe_mode(crate::SafeMode::Secure)
            .build()?;
        let result = Preprocessor::process("include::chapter.adoc[]\n", &options, Rc::default())?;
        assert!(result.included_files.is_empty());
        Ok(())
    }

    #[test]
    fn include_catalog_names_preserve_parent_paths_and_uris() {
        let source = SourceOrigin::File {
            path: PathBuf::from("/docs/shared/chapter.adoc"),
            base_dir: PathBuf::from("/docs/book"),
            is_entry: false,
        };
        assert_eq!(source.include_name().as_deref(), Some("../shared/chapter"));
        let source = SourceOrigin::Uri("https://example.org/chapter.adoc".into());
        assert_eq!(
            source.include_name().as_deref(),
            Some("https://example.org/chapter")
        );
    }

    #[test]
    fn max_include_depth_fallback_uses_the_canonical_default() {
        let options = Options {
            document_attributes: DocumentAttributes::empty(),
            ..Options::default()
        };

        let actual = i128::try_from(IncludeContext::root(&options).max_depth).unwrap_or(i128::MAX);
        assert_eq!(
            crate::document_attribute::default_value(
                crate::document_attribute::MAX_INCLUDE_DEPTH_ATTR
            ),
            Some(&DocumentAttributeValue::integer(actual))
        );
    }

    #[test]
    fn mapped_include_fast_path_preserves_normalization() -> Result<(), Error> {
        let options = Options::default();
        let preprocessor = Preprocessor::new(&options, Rc::default());
        let origin = SourceOrigin::Memory { base_dir: None };
        for (input, expected) in [
            ("", ""),
            ("\n", ""),
            ("\n\n", "\n"),
            ("a\n\n", "a\n"),
            ("a \n", "a"),
            ("é\r\nb\r\n", "é\nb"),
        ] {
            let result = preprocessor.process_mapped(
                input.to_owned(),
                &origin,
                options.clone(),
                Vec::new(),
            )?;
            assert_eq!(result.result.text, expected, "{input:?}");
        }
        Ok(())
    }

    #[test]
    fn include_handoff_preserves_blank_lines_and_following_offsets() {
        for (content, expected, following_offset) in [
            ("", "after", 0),
            ("\n", "\nafter", 1),
            ("\n\n", "\n\nafter", 2),
            ("a", "a\nafter", 2),
            ("a\n", "a\nafter", 2),
            ("a\n\n", "a\n\nafter", 3),
            ("a\r\nb\n", "a\nb\nafter", 4),
            ("a\rb", "a\rb\nafter", 4),
            ("é\n", "é\nafter", 3),
        ] {
            let mut state = PreprocessorState::new("after", None, Vec::new());
            let included = IncludeResult {
                content: content.to_owned(),
                synthetic: false,
                effective_leveloffset: Some(1),
                leveloffset_ranges: Vec::new(),
                leveloffset_scopes: Vec::new(),
                target: "included.adoc".into(),
                source_ranges: Vec::new(),
                included_files: HashSet::new(),
                conditionals: Vec::new(),
                document_attributes: None,
                comment_context: None,
            };
            Preprocessor::handle_regular_include_result(included, &mut state);
            assert_eq!(state.byte_offset, following_offset, "{content:?}");
            assert_eq!(
                state
                    .leveloffset_ranges
                    .first()
                    .map(|range| range.end_offset),
                Some(following_offset),
                "{content:?}"
            );
            state.push_source_line("after", 1);
            state.flush_borrowed_run();
            assert_eq!(state.output.join("\n"), expected, "{content:?}");
            assert_eq!(state.byte_offset, expected.len() + 1, "{content:?}");
        }
    }

    #[test]
    fn unchanged_source_lines_share_one_borrowed_output_chunk() {
        let input = "first\n\nsecond\nthird";
        let mut state = PreprocessorState::new(input, None, Vec::new());

        for (index, line) in input.lines().enumerate() {
            state.push_source_line(line, index + 1);
        }
        state.flush_borrowed_run();

        assert_eq!(state.output.len(), 1);
        assert!(matches!(
            state.output.as_slice(),
            [Cow::Borrowed(output)] if *output == input
        ));
    }

    #[test]
    fn test_process() -> Result<(), Error> {
        let options = Options::default();
        let input = ":attribute: value

ifdef::attribute[]
content
endif::[]
";
        let result = Preprocessor::process(input, &options, Rc::default())?;
        assert_eq!(result.text, ":attribute: value\n\ncontent");
        Ok(())
    }

    #[test]
    fn include_like_block_macros_bypass_include_processing() -> Result<(), Error> {
        let input = "ifdef::missing[]
hidden
endif::[]
includes::x[]
include-foo::bar[]
\\includes::x[]
\\include-foo::bar[]";

        let result = Preprocessor::process(input, &Options::default(), Rc::default())?;

        assert_eq!(
            result.text,
            "includes::x[]\ninclude-foo::bar[]\n\\includes::x[]\n\\include-foo::bar[]"
        );
        Ok(())
    }

    #[test]
    fn malformed_include_directives_remain_literal() -> Result<(), Error> {
        let input = "include::[]
include:: target.adoc[]
include::target.adoc []
include::target.adoc
include::target.adoc[] trailing";

        let result = Preprocessor::process(input, &Options::default(), Rc::default())?;
        let file_result = Preprocessor::process_with_file(
            input,
            Path::new("main.adoc"),
            &Options::default(),
            Rc::default(),
        )?;

        assert_eq!(result.text, input);
        assert_eq!(file_result.text, input);
        Ok(())
    }

    #[test]
    fn only_valid_escaped_include_directives_are_unescaped() -> Result<(), Error> {
        let input = "\\include::[]
\\include:: target.adoc[]
\\include::target.adoc []
\\include::target.adoc
\\include::target.adoc[] trailing
\\include::target.adoc[]
\\include::target with spaces.adoc[]";

        let result = Preprocessor::process(input, &Options::default(), Rc::default())?;

        assert_eq!(
            result.text,
            "\\include::[]
\\include:: target.adoc[]
\\include::target.adoc []
\\include::target.adoc
\\include::target.adoc[] trailing
include::target.adoc[]
include::target with spaces.adoc[]"
        );
        Ok(())
    }

    #[test]
    fn escaped_endif_directives_are_unescaped() -> Result<(), Error> {
        let input = "\\ifdef::flag[]
\\endif::[]
\\endif::flag[]
\\ifndef::flag[]
\\endif::flag[]
\\ifeval::[1 == 1]
\\endif::[]";

        let result = Preprocessor::process(input, &Options::default(), Rc::default())?;

        // Like Asciidoctor, an escaped `endif` loses its backslash and stays as
        // text, the same as the escaped directives that open a conditional.
        assert_eq!(
            result.text,
            "ifdef::flag[]
endif::[]
endif::flag[]
ifndef::flag[]
endif::flag[]
ifeval::[1 == 1]
endif::[]"
        );
        Ok(())
    }

    #[test]
    fn lone_escaped_endif_leaves_the_fast_path() -> Result<(), Error> {
        // No opening directive forces the slow path here, so the fast-path scan
        // must notice the escaped `endif` itself.
        let input = "Text\n\\endif::[]";

        let result = Preprocessor::process(input, &Options::default(), Rc::default())?;

        assert_eq!(result.text, "Text\nendif::[]");
        Ok(())
    }

    #[test]
    fn conditional_like_block_macros_bypass_conditional_processing() -> Result<(), Error> {
        let input = "ifdefs::x[]
ifdef-foo::bar[]
ifndefs::x[]
ifevals::x[]
\\ifdefs::x[]";

        let result = Preprocessor::process(input, &Options::default(), Rc::default())?;

        // Only an exact `ifdef::` (etc.) is a directive; a similarly prefixed block
        // macro stays literal, and its backslash escapes nothing.
        assert_eq!(result.text, input);
        Ok(())
    }

    #[test]
    fn endif_like_block_macro_inside_a_conditional_is_content() -> Result<(), Error> {
        let input = "ifdef::missing[]
endifs::x[]
endif::[]
after";

        let result = Preprocessor::process(input, &Options::default(), Rc::default())?;

        // `endifs::x[]` does not close the frame, so it is skipped as inactive
        // content rather than failing as a malformed `endif`.
        assert_eq!(result.text, "after");
        Ok(())
    }

    #[test]
    fn multi_attribute_conditional_in_header() -> Result<(), Error> {
        let input = "= Title
ifdef::backend-pdf,backend-docbook5[]
:title-page:
endif::backend-pdf,backend-docbook5[]

== Visible
Body";
        let result = Preprocessor::process(input, &Options::default(), Rc::default())?;
        assert_eq!(result.text, "= Title\n\n== Visible\nBody");
        Ok(())
    }

    #[test]
    fn active_multi_attribute_conditional_in_header() -> Result<(), Error> {
        let options = Options::builder()
            .with_attribute("backend-pdf", true)
            .build()?;
        let input = "= Title
ifdef::backend-pdf,backend-docbook5[]
:title-page:
endif::backend-pdf,backend-docbook5[]

== Visible
Body";
        let result = Preprocessor::process(input, &options, Rc::default())?;
        assert_eq!(result.text, "= Title\n:title-page:\n\n== Visible\nBody");
        Ok(())
    }

    #[test]
    fn parser_accepts_multi_attribute_conditional_in_header() -> Result<(), Error> {
        let input = "= Title
ifdef::backend-pdf,backend-docbook5[]
:title-page:
endif::backend-pdf,backend-docbook5[]

== Visible
Body";
        let parsed = crate::parse(input, &Options::default())?;
        assert!(parsed.document_storage().header.is_some());
        assert!(matches!(
            parsed.document_storage().blocks.as_slice(),
            [crate::Block::Section(_)]
        ));
        Ok(())
    }

    #[test]
    fn inactive_conditional_body_can_contain_blank_lines() -> Result<(), Error> {
        let input = "= Title

ifdef::backend-pdf,backend-docbook5[]

== Hidden

Hidden body

endif::backend-pdf,backend-docbook5[]

== Visible
Visible body";
        let result = Preprocessor::process(input, &Options::default(), Rc::default())?;
        assert_eq!(result.text, "= Title\n\n\n== Visible\nVisible body");
        assert!(!result.text.contains("Hidden"));
        assert!(!result.text.contains("endif::"));
        Ok(())
    }

    #[test]
    fn nested_conditionals_follow_enclosing_activity() -> Result<(), Error> {
        let options = Options::builder().with_attribute("outer", true).build()?;
        let input = "ifdef::outer[]
outer content
ifdef::inner[]
hidden inner content
endif::inner[]
after inner
endif::outer[]
tail";
        let result = Preprocessor::process(input, &options, Rc::default())?;
        assert_eq!(result.text, "outer content\nafter inner\ntail");
        Ok(())
    }

    #[test]
    fn inactive_enclosing_conditional_hides_active_nested_condition() -> Result<(), Error> {
        let options = Options::builder().with_attribute("inner", true).build()?;
        let input = "ifdef::outer[]
hidden outer content
ifdef::inner[]
hidden inner content
endif::inner[]
endif::outer[]
tail";
        let result = Preprocessor::process(input, &options, Rc::default())?;
        assert_eq!(result.text, "tail");
        Ok(())
    }

    #[test]
    fn multi_attribute_conditions_evaluate_every_attribute() -> Result<(), Error> {
        let options = Options::builder()
            .with_attribute("third", true)
            .with_attribute("first", true)
            .with_attribute("second", true)
            .build()?;
        let input = "ifdef::missing-one,missing-two,third[]
or content
endif::missing-one,missing-two,third[]
ifdef::first+second+third[]
and content
endif::first+second+third[]";
        let result = Preprocessor::process(input, &options, Rc::default())?;
        assert_eq!(result.text, "or content\nand content");
        Ok(())
    }

    #[test]
    fn attribute_defined_in_active_conditional_affects_later_condition() -> Result<(), Error> {
        let options = Options::builder().with_attribute("outer", true).build()?;
        let input = "ifdef::outer[]
:inner:
endif::outer[]
ifdef::inner[]
visible
endif::inner[]";
        let result = Preprocessor::process(input, &options, Rc::default())?;
        assert_eq!(result.text, ":inner:\nvisible");
        Ok(())
    }

    #[test]
    fn block_comments_bypass_directives_on_fast_and_slow_paths() -> Result<(), Error> {
        let comment = "////\ninclude::missing-comment-file.adoc[]\nifeval::[invalid]\n:kept: changed \\\ncontinued\n\\include::escaped-missing-file.adoc[]\n////";
        let input = format!("= T\n:kept: original\n{comment}");
        let fast = Preprocessor::process(&input, &Options::default(), Rc::default())?;
        assert!(matches!(&fast.text, Cow::Borrowed(_)));
        assert_eq!(fast.text, input);
        let input = format!("{input}\n\nifdef::kept[]\nVisible\nendif::[]");
        let slow = Preprocessor::process(&input, &Options::default(), Rc::default())?;
        assert!(slow.text.contains(comment));
        assert!(slow.text.ends_with("Visible"));
        assert!(slow.included_files.is_empty());
        Ok(())
    }

    #[test]
    fn block_comments_respect_outer_conditional_exclusion() -> Result<(), Error> {
        let input = "ifdef::missing[]\n////\ninclude::missing-comment-file.adoc[]\nifdef::nested[]\nignored\nendif::[]\n////\nHidden\nendif::[]\nVisible";
        let result = Preprocessor::process(input, &Options::default(), Rc::default())?;
        assert_eq!(result.text, "Visible");
        Ok(())
    }

    #[test]
    fn block_comment_delimiters_stay_literal_in_verbatim_blocks() -> Result<(), Error> {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/preprocessor");
        let options = Options::builder()
            .with_safe_mode(crate::SafeMode::Unsafe)
            .with_base_dir(fixtures)
            .build()?;
        for delimiter in ["----", "....", "++++", "```"] {
            let input = format!(
                "{delimiter}\n////\ninclude::header_comment_visible.inc[]\n////\n{delimiter}"
            );
            let result = Preprocessor::process(&input, &options, Rc::default())?;
            assert!(
                result.text.contains("////\nIncluded content\n////"),
                "{delimiter}: {}",
                result.text
            );
        }
        Ok(())
    }

    #[test]
    fn table_comment_delimiters_keep_directives_active_on_both_paths() -> Result<(), Error> {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/preprocessor");
        let options = Options::builder()
            .with_safe_mode(crate::SafeMode::Unsafe)
            .with_base_dir(fixtures)
            .build()?;
        let comment = "////\ninclude::missing-comment-file.adoc[]\n////";
        for delimiter in ["|===", "!===", ",===", ":==="] {
            // An unmatched listing marker is literal cell text; it must not
            // leave the outer scanner in a verbatim block after the table.
            let input =
                format!("{delimiter}\ncell\n////\nCell text\n////\n----\n{delimiter}\n\n{comment}");
            let fast = Preprocessor::process(&input, &options, Rc::default())?;
            assert!(matches!(&fast.text, Cow::Borrowed(_)), "{delimiter}");
            assert_eq!(fast.text, input);

            let input = input.replace("Cell text", "include::header_comment_visible.inc[]");
            let slow = Preprocessor::process(&input, &options, Rc::default())?;
            assert!(matches!(&slow.text, Cow::Owned(_)), "{delimiter}");
            assert_eq!(
                slow.text,
                input.replace("include::header_comment_visible.inc[]", "Included content"),
                "{delimiter}"
            );
        }
        Ok(())
    }

    #[test]
    fn table_comment_context_ignores_excluded_and_verbatim_fences() -> Result<(), Error> {
        let comment = "////\ninclude::missing-comment-file.adoc[]\n////\nVisible";
        for prefix in [
            "ifdef::missing[]\n|===\nendif::[]",
            "----\n|===\n////\n----",
            "....\n|===\n////\n....",
            "++++\n|===\n////\n++++",
            "```\n|===\n////\n```",
            "|=== literal text",
        ] {
            let input = format!("{prefix}\n\n{comment}");
            let result = Preprocessor::process(&input, &Options::default(), Rc::default())?;
            assert!(result.text.ends_with(comment), "{prefix}: {}", result.text);
            assert!(result.included_files.is_empty());
        }
        Ok(())
    }

    #[test]
    fn table_comment_context_keeps_outer_fence_through_nested_tables() -> Result<(), Error> {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/preprocessor");
        let options = Options::builder()
            .with_safe_mode(crate::SafeMode::Unsafe)
            .with_base_dir(fixtures)
            .build()?;
        let input = "|===\na|\n!===\nl!\n////\ninclude::header_comment_visible.inc[]\n////\n!===\n|====\n////\ninclude::header_comment_visible.inc[]\n////\n|===\n\n////\ninclude::missing-comment-file.adoc[]\n////\nVisible";
        let result = Preprocessor::process(input, &options, Rc::default())?;
        assert_eq!(result.text.matches("Included content").count(), 2);
        assert!(result.text.ends_with("////\nVisible"));
        Ok(())
    }

    #[test]
    fn includes_inherit_table_and_verbatim_comment_context() -> Result<(), Error> {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/tests");
        let options = Options::builder()
            .with_safe_mode(crate::SafeMode::Unsafe)
            .with_base_dir(fixtures)
            .build()?;
        for delimiter in ["|===", "----", "....", "++++", "```"] {
            for selection in ["", "lines=1..5"] {
                let input = format!(
                    "{delimiter}\ninclude::table_comment_cell.asciidoc[{selection}]\n{delimiter}\n\n////\ninclude::missing-comment-file.adoc[]\n////"
                );
                let result = Preprocessor::process(&input, &options, Rc::default())?;
                assert!(
                    result.text.contains("////\nVISIBLE TABLE INCLUDE\n////"),
                    "{delimiter} / {selection}: {}",
                    result.text
                );
                assert!(
                    result
                        .text
                        .ends_with("include::missing-comment-file.adoc[]\n////")
                );
            }
        }
        Ok(())
    }

    #[test]
    fn included_table_fences_update_the_callers_comment_context() -> Result<(), Error> {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/tests");
        let options = Options::builder()
            .with_safe_mode(crate::SafeMode::Unsafe)
            .with_base_dir(fixtures)
            .build()?;
        let input = "include::table_comment_open.asciidoc[]\n////\ninclude::table_comment_visible.inc[]\n////\ninclude::table_comment_close.asciidoc[]\n\n////\ninclude::missing-comment-file.adoc[]\n////\nVisible";
        let result = Preprocessor::process(input, &options, Rc::default())?;
        assert!(
            result
                .text
                .contains("////\nVISIBLE TABLE INCLUDE\n////\n|===")
        );
        assert!(
            result
                .text
                .ends_with("include::missing-comment-file.adoc[]\n////\nVisible")
        );
        let input = "include::table_comment_cell.asciidoc[lines=1]\ninclude::missing-comment-file.adoc[]\n////\nVisible";
        let result = Preprocessor::process(input, &options, Rc::default())?;
        assert_eq!(
            result.text,
            "////\ninclude::missing-comment-file.adoc[]\n////\nVisible"
        );
        Ok(())
    }

    #[rstest::rstest]
    fn styled_open_contents_survive_fast_and_slow_paths(
        #[values(crate::CompatibilityMode::Asciidoctor, crate::CompatibilityMode::Draft)]
        mode: crate::CompatibilityMode,
        #[values("source,text", "listing", "literal", "verse", "pass", "comment")] style: &str,
    ) -> Result<(), Error> {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        for source in [
            format!("[{style}]\n--\nBody\n// visible\n////\nStill body\n////\n--"),
            format!(":kind: {style}\n\n[{{kind}}]\n--\nBody\n// visible\n--"),
        ] {
            let fast = Preprocessor::process(&source, &options, Rc::default())?;
            assert_eq!(fast.text, source);
            assert!(matches!(fast.text, Cow::Borrowed(_)));
            let slow_source = format!("ifndef::missing[]\n{source}\nendif::[]");
            let slow = Preprocessor::process(&slow_source, &options, Rc::default())?;
            assert_eq!(slow.text, source);
            assert!(matches!(slow.text, Cow::Owned(_)));
        }
        Ok(())
    }

    #[rstest::rstest]
    fn styled_open_comments_ignore_excluded_delimiters(
        #[values(crate::CompatibilityMode::Asciidoctor, crate::CompatibilityMode::Draft)]
        mode: crate::CompatibilityMode,
    ) -> Result<(), Error> {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        let source = "[comment]\nifdef::missing[]\n--\nendif::[]\n--\ninclude::missing-comment-file.adoc[]\n--\nVisible";
        let result = Preprocessor::process(source, &options, Rc::default())?;
        assert_eq!(
            result.text,
            "[comment]\n--\ninclude::missing-comment-file.adoc[]\n--\nVisible"
        );
        Ok(())
    }

    #[test]
    fn styled_paragraph_comments_survive_fast_and_slow_paths() -> Result<(), Error> {
        for style in ["source,text", "listing", "literal", "verse"] {
            let source =
                format!("[{style}]\ncode\n// visible\n////\ninside\n////\n// still visible");
            let fast = Preprocessor::process(&source, &Options::default(), Rc::default())?;
            assert_eq!(fast.text, source);
            assert!(matches!(fast.text, Cow::Borrowed(_)));
            let slow = source.replace("inside", "ifndef::missing[]\ninside\nendif::[]");
            let result = Preprocessor::process(&slow, &Options::default(), Rc::default())?;
            assert_eq!(result.text, source);
        }
        for first in [".", "..", ": code", "+", " +"] {
            let source = format!("[source]\n{first}\n// visible");
            let result = Preprocessor::process(&source, &Options::default(), Rc::default())?;
            assert_eq!(result.text, source);
        }
        let source = ":kind: source\n\n[{kind}]\ncode\n// visible";
        let result = Preprocessor::process(source, &Options::default(), Rc::default())?;
        assert_eq!(result.text, source);
        assert!(matches!(result.text, Cow::Borrowed(_)));
        assert_eq!(result.source_ranges, []);
        Ok(())
    }

    #[test]
    fn compatibility_modes_preserve_fast_and_slow_style_context() -> Result<(), Error> {
        let source = Cow::Borrowed(":kind: source\n\n[{kind},title=\"*Title*\"]\ncode\n// visible");
        for mode in [
            crate::CompatibilityMode::Draft,
            crate::CompatibilityMode::Asciidoctor,
        ] {
            let options = Options::builder()
                .with_compatibility_mode(mode)
                .with_attribute("untouched", "caller")
                .build()?;
            let fast = Preprocessor::process(&source, &options, Rc::default())?;
            assert_eq!(
                matches!(fast.text, Cow::Borrowed(_)),
                mode == crate::CompatibilityMode::Asciidoctor
            );
            let mut slow_options = options.clone();
            let preprocessor = Preprocessor::new(&options, Rc::default());
            let slow = preprocessor.process_slow_path(
                &source,
                None,
                &mut slow_options,
                crate::grammar::setext::is_enabled(options.compatibility_mode),
                Vec::new(),
                None,
            )?;
            let expected = if mode == crate::CompatibilityMode::Draft {
                source.replace("// visible", "")
            } else {
                source.to_string()
            };
            assert_eq!(fast.text.trim_end(), expected.trim_end());
            assert_eq!(fast.text, slow.text);
            assert_eq!(slow_options.compatibility_mode, mode);
            assert_eq!(
                options.document_attributes.text("untouched"),
                Some("caller")
            );
            assert!(!options.document_attributes.contains_key("kind"));
        }
        Ok(())
    }

    #[test]
    fn styled_boundaries_keep_fast_and_slow_preprocessing_in_agreement() -> Result<(), Error> {
        for mode in [
            crate::CompatibilityMode::Asciidoctor,
            crate::CompatibilityMode::Draft,
        ] {
            let options = Options::builder().with_compatibility_mode(mode).build()?;
            for content in [
                "* List item",
                "Ordinary paragraph before a delimiter",
                " indented paragraph",
            ] {
                let source =
                    format!("[source,text]\n{content}\n// comment\n----\nlisting body\n----");
                let expected = if mode == crate::CompatibilityMode::Draft {
                    source.replace("// comment\n", "")
                } else {
                    source.clone()
                };
                let fast = Preprocessor::process(&source, &options, Rc::default())?;
                let mut slow_options = options.clone();
                let preprocessor = Preprocessor::new(&options, Rc::default());
                let slow = preprocessor.process_slow_path(
                    &Cow::Borrowed(source.as_str()),
                    None,
                    &mut slow_options,
                    crate::grammar::setext::is_enabled(options.compatibility_mode),
                    Vec::new(),
                    None,
                )?;
                assert_eq!(fast.text, expected, "{mode:?}: {content}");
                assert_eq!(slow.text, expected, "{mode:?}: {content}");
            }
        }
        Ok(())
    }

    #[test]
    fn styled_paragraph_comments_respect_metadata_and_boundaries() -> Result<(), Error> {
        for metadata in [
            "[source,text]",
            "[listing.role#id%nowrap]",
            "[style=literal]",
            "[\"verse\"]\n[#id]\n.Title",
            ":kind: source\n[{kind}]",
        ] {
            for (prefix, boundary) in [
                ("", "\n"),
                ("", "+"),
                ("====\n", "===="),
                ("--\n", "--"),
                ("****\n", "****"),
            ] {
                let source = format!(
                    "{prefix}{metadata}\n// leading\ncode\n// visible\n{boundary}\nordinary\n// hidden\nafter"
                );
                let result = Preprocessor::process(&source, &Options::default(), Rc::default())?;
                assert_eq!(
                    result.text,
                    source
                        .replace("// leading\n", "")
                        .replace("// hidden\n", ""),
                    "{source}"
                );
            }
        }
        for prefix in [
            "[source]\n[quote]",
            "[source]\n== Section",
            "[source]\n\n[normal]",
        ] {
            let source = format!("{prefix}\nordinary\n// hidden\nafter");
            let result = Preprocessor::process(&source, &Options::default(), Rc::default())?;
            assert_eq!(result.text, source.replace("// hidden\n", ""));
        }
        Ok(())
    }

    #[test]
    fn styled_paragraph_comments_respect_setext_headings() -> Result<(), Error> {
        let options = Options::builder().build()?;
        for title in ["= Title", "Title\n====="] {
            let source =
                format!("{title}\n\n[source]\nHeading\n-------\nordinary\n// hidden\ntail");
            let result = Preprocessor::process(&source, &options, Rc::default())?;
            assert_eq!(result.text, source.replace("// hidden\n", ""));
            let result = Preprocessor::process(
                &source,
                &Options::builder()
                    .with_compatibility_mode(crate::CompatibilityMode::Draft)
                    .build()?,
                Rc::default(),
            )?;
            assert_eq!(result.text, source);
        }
        for source in [
            "[source]\nfirst\nHeading\n-------\n// visible",
            "[source]\n+\ncode\n// visible",
        ] {
            let result = Preprocessor::process(source, &options, Rc::default())?;
            assert_eq!(result.text, source);
        }
        Ok(())
    }

    #[test]
    fn styled_paragraph_comments_cross_selected_and_nested_includes() -> Result<(), Error> {
        let options = Options::builder()
            .with_safe_mode(crate::SafeMode::Unsafe)
            .with_base_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/tests"))
            .build()?;
        let source = include_str!("../../fixtures/tests/styled_paragraph_comment_includes.adoc");
        let result = Preprocessor::process(source, &options, Rc::default())?;
        for visible in [
            "// I02", "// I04", "// I05", "// I07", "// I09", "// I14", "// I16", "// I18",
        ] {
            assert!(
                result.text.contains(visible),
                "missing {visible}: {}",
                result.text
            );
        }
        assert!(!result.text.contains("HIDDEN"), "{}", result.text);
        assert_eq!(result.text.matches("// I02").count(), 2);
        assert_eq!(result.text.matches("// I04").count(), 3);
        Ok(())
    }

    #[test]
    fn styled_paragraph_comments_follow_emitted_conditional_content() -> Result<(), Error> {
        for middle in [
            "ifdef::missing[]\n\n[quote]\n////\nendif::[]",
            "ifndef::missing[code]",
        ] {
            let source = format!("[source]\ncode\n{middle}\n// visible");
            let result = Preprocessor::process(&source, &Options::default(), Rc::default())?;
            assert!(result.text.ends_with("// visible"), "{}", result.text);
        }
        let source = "[source]\nifndef::missing[code]\n// visible\n\nordinary\n// hidden";
        let result = Preprocessor::process(source, &Options::default(), Rc::default())?;
        assert_eq!(result.text, "[source]\ncode\n// visible\n\nordinary");
        Ok(())
    }

    #[test]
    fn test_line_comment_adjacent_to_content_is_dropped() -> Result<(), Error> {
        let options = Options::default();
        let input = "para line one
// adjacent comment
para line two";
        let result = Preprocessor::process(input, &options, Rc::default())?;
        assert_eq!(result.text, "para line one\npara line two");
        Ok(())
    }

    #[test]
    fn test_trailing_line_comments_after_content_are_dropped() -> Result<(), Error> {
        let options = Options::default();
        let input = "Usage-controlled: *NO*. +
// Trappable: *NO*. +
// Interruptible: *NO*. +";
        let result = Preprocessor::process(input, &options, Rc::default())?;
        assert_eq!(result.text, "Usage-controlled: *NO*. +");
        Ok(())
    }

    #[test]
    fn test_standalone_line_comment_is_preserved() -> Result<(), Error> {
        let options = Options::default();
        let input = "para

// standalone comment

more";
        let result = Preprocessor::process(input, &options, Rc::default())?;
        assert_eq!(result.text, "para\n\n// standalone comment\n\nmore");
        Ok(())
    }

    /// Preprocesses `input` as though read from `file`, then reports the source
    /// line `create_error_source_location` resolves for the first byte of
    /// `needle` in the preprocessed output — i.e. the line a warning anchored
    /// there would show the user. Returns `None` if preprocessing fails or the
    /// needle isn't present, which callers assert against explicitly.
    fn reported_source_line(input: &str, file: &str, needle: &str) -> Option<usize> {
        let result = Preprocessor::process_with_file(
            input,
            Path::new(file),
            &Options::default(),
            Rc::default(),
        )
        .ok()?;
        let text: &'static str = Box::leak(result.text.into_owned().into_boxed_str());
        resolve_warning_location(text, result.source_ranges, file, needle).map(|(_, line)| line)
    }

    /// Resolves the `(file, line)` `create_error_source_location` would report for
    /// the first byte of `needle` in the preprocessed `text`, given the
    /// preprocessor's `source_ranges` and the document's own `current_file`.
    fn resolve_warning_location(
        text: &'static str,
        source_ranges: Vec<SourceRange>,
        current_file: &str,
        needle: &str,
    ) -> Option<(Option<PathBuf>, usize)> {
        use crate::grammar::ParserState;

        let offset = text.find(needle)?;
        let mut state = ParserState::new_for_test(text);
        state.current_file = Some(PathBuf::from(current_file).into());
        state.source_ranges = source_ranges;

        let loc = state.create_location(offset, offset + needle.len());
        let resolved = state.create_error_source_location(loc);
        Some((resolved.file, resolved.location.start.line as usize))
    }

    #[test]
    fn dropped_comment_remaps_following_lines_to_source() {
        // The TODO item-L repro: a dropped adjacent comment must not shift the
        // reported line of everything after it.
        let input = "line one\n// c\nline two\n\nsecond para\n";
        assert_eq!(reported_source_line(input, "doc.adoc", "line one"), Some(1));
        assert_eq!(reported_source_line(input, "doc.adoc", "line two"), Some(3));
        assert_eq!(
            reported_source_line(input, "doc.adoc", "second para"),
            Some(5)
        );
    }

    #[test]
    fn stripped_conditional_remaps_following_lines_to_source() {
        // `cond` is unset, so the body is removed; `two` is source line 5.
        let input = "one\nifdef::cond[]\nhidden\nendif::[]\ntwo\n";
        assert_eq!(reported_source_line(input, "doc.adoc", "one"), Some(1));
        assert_eq!(reported_source_line(input, "doc.adoc", "two"), Some(5));
    }

    #[test]
    fn active_conditional_remaps_body_and_following_lines_to_source() {
        let input = ":cond:\nifdef::cond[]\ninside\nendif::[]\nafter\n";
        assert_eq!(reported_source_line(input, "doc.adoc", "inside"), Some(3));
        assert_eq!(reported_source_line(input, "doc.adoc", "after"), Some(5));
    }

    #[test]
    fn collapsed_attribute_continuation_remaps_following_lines_to_source() {
        // `:attr:` collapses two source lines into one; `baz` is source line 4.
        let input = ":attr: foo \\\nbar\n\nbaz\n";
        assert_eq!(reported_source_line(input, "doc.adoc", "baz"), Some(4));
    }

    #[test]
    fn no_path_input_records_ranges_with_none_file() -> Result<(), Error> {
        // stdin/string input has no path, but ranges are still recorded (with a
        // `None` file) so same-file line/offset remapping works for it too.
        let input = "one\n// c\ntwo\n";
        let result = Preprocessor::process(input, &Options::default(), Rc::default())?;
        assert_ne!(result.source_ranges, []);
        assert!(result.source_ranges.iter().all(|r| r.file.is_none()));

        // `two` is source line 3 despite the dropped comment on line 2.
        let text: &'static str = Box::leak(result.text.clone().into_owned().into_boxed_str());
        let mapped = resolve_warning_location(text, result.source_ranges, "", "two");
        assert_eq!(mapped.map(|(_, line)| line), Some(3));
        Ok(())
    }

    #[test]
    fn include_reports_line_within_the_included_file() -> Result<(), Error> {
        // The main file drops an adjacent comment (line 4) before pulling in a
        // chapter via `include::`. A warning anchored in the chapter must name the
        // *chapter* file at its own line, and main-file content after the dropped
        // comment must still report its true source line.
        let path = Path::new("fixtures/preprocessor/include_line_mapping_main.adoc");
        let result = Preprocessor::process_file(
            path,
            &Options {
                safe_mode: crate::SafeMode::Unsafe,
                ..Options::default()
            },
            Rc::default(),
        )?;
        let text: &'static str = Box::leak(result.text.into_owned().into_boxed_str());

        // `target reference here` is line 5 of the included chapter.
        let chapter = resolve_warning_location(
            text,
            result.source_ranges.clone(),
            "fixtures/preprocessor/include_line_mapping_main.adoc",
            "target reference here",
        );
        assert_eq!(
            chapter
                .as_ref()
                .and_then(|(file, _)| file.as_ref())
                .and_then(|p| p.file_name())
                .and_then(OsStr::to_str),
            Some("include_line_mapping_chapter.adoc"),
        );
        assert_eq!(chapter.map(|(_, line)| line), Some(5));

        // Main-file content after the dropped comment is line 5 of the main file.
        let main = resolve_warning_location(
            text,
            result.source_ranges,
            "fixtures/preprocessor/include_line_mapping_main.adoc",
            "after the comment",
        );
        assert_eq!(
            main.as_ref()
                .and_then(|(file, _)| file.as_ref())
                .and_then(|p| p.file_name())
                .and_then(OsStr::to_str),
            Some("include_line_mapping_main.adoc"),
        );
        assert_eq!(main.map(|(_, line)| line), Some(5));
        Ok(())
    }

    /// Process `path`, then for the first byte of `needle` in the preprocessed
    /// output return the origin `(file name, source line, source byte offset)`
    /// the recorded ranges resolve — i.e. what an AST node anchored there reports
    /// after the remap. `None` if preprocessing fails or the needle is absent.
    fn resolve_partial_origin(path: &str, needle: &str) -> Option<(Option<String>, usize, usize)> {
        let result = Preprocessor::process_file(
            Path::new(path),
            &Options {
                safe_mode: crate::SafeMode::Unsafe,
                ..Options::default()
            },
            Rc::default(),
        )
        .ok()?;
        let text = result.text.into_owned();
        let offset = text.find(needle)?;
        let range = SourceRange::find_containing(&result.source_ranges, offset)?;
        let file = range
            .file
            .as_ref()
            .and_then(|p| p.file_name())
            .and_then(OsStr::to_str)
            .map(str::to_string);
        let line_map = LineMap::new(&text);
        Some((
            file,
            line_map.source_line(range, offset) as usize,
            range.source_offset(offset),
        ))
    }

    #[test]
    fn partial_lines_include_maps_to_included_file_true_lines() {
        // `include::include_partial_part.adoc[lines=3..4]` pulls in lines 3-4 of the
        // part. Both must report the part file at their true origin line and byte
        // offset — not line 1 / offset 0.
        let main = "fixtures/preprocessor/include_partial_lines.adoc";

        // Part line 3 ("Line three.") starts at byte 20 of the part file.
        assert_eq!(
            resolve_partial_origin(main, "Line three."),
            Some((Some("include_partial_part.adoc".to_string()), 3, 20)),
        );
        // Part line 4 ("Line four.") starts at byte 32.
        assert_eq!(
            resolve_partial_origin(main, "Line four."),
            Some((Some("include_partial_part.adoc".to_string()), 4, 32)),
        );
    }

    #[test]
    fn partial_multi_range_include_splits_into_located_runs() {
        // `lines=1..1;4..5` is a non-contiguous selection: line 1, then lines 4-5.
        // Each surviving line keeps its true origin line/offset across the gap.
        let main = "fixtures/preprocessor/include_partial_multi.adoc";

        assert_eq!(
            resolve_partial_origin(main, "Line one."),
            Some((Some("include_partial_part.adoc".to_string()), 1, 0)),
        );
        assert_eq!(
            resolve_partial_origin(main, "Line four."),
            Some((Some("include_partial_part.adoc".to_string()), 4, 32)),
        );
        assert_eq!(
            resolve_partial_origin(main, "Line five."),
            Some((Some("include_partial_part.adoc".to_string()), 5, 43)),
        );
    }

    #[test]
    fn partial_line_ranges_sort_deduplicate_and_accept_negative_eof() -> Result<(), Error> {
        let result = Preprocessor::process_file(
            Path::new("fixtures/preprocessor/include_lines_negative_deduplicated.adoc"),
            &Options {
                safe_mode: crate::SafeMode::Unsafe,
                ..Options::default()
            },
            Rc::default(),
        )?;

        assert_eq!(
            result.text,
            "= Negative and Duplicate Include Lines\n\nLine three.\nLine four.\nLine five."
        );
        Ok(())
    }

    #[test]
    fn tag_include_maps_to_tag_region_source_lines() {
        // `include::tagged_content.adoc[tag=intro]` selects the intro region, whose
        // first line is line 4 of `tagged_content.adoc` (after the untagged opener,
        // a blank line, and the `// tag::intro[]` directive).
        let main = "fixtures/preprocessor/include_with_tag.adoc";
        let resolved = resolve_partial_origin(main, "This is the introduction.");
        assert_eq!(
            resolved.as_ref().and_then(|(file, _, _)| file.as_deref()),
            Some("tagged_content.adoc"),
        );
        assert_eq!(resolved.map(|(_, line, _)| line), Some(4));
    }

    #[test]
    fn test_line_comment_in_list_continuation_is_preserved() -> Result<(), Error> {
        let options = Options::default();
        let input = "* item
+
// a comment
+
more";
        let result = Preprocessor::process(input, &options, Rc::default())?;
        assert_eq!(result.text, "* item\n+\n// a comment\n+\nmore");
        Ok(())
    }

    #[test]
    fn test_line_comment_after_title_is_preserved() -> Result<(), Error> {
        let options = Options::default();
        let input = "= The Title
// a comment
Roberto Avanzi";
        let result = Preprocessor::process(input, &options, Rc::default())?;
        assert_eq!(result.text, "= The Title\n// a comment\nRoberto Avanzi");
        Ok(())
    }

    #[test]
    fn test_line_comment_in_verbatim_block_is_preserved() -> Result<(), Error> {
        let options = Options::default();
        let input = "----
code line
// not a comment here
----";
        let result = Preprocessor::process(input, &options, Rc::default())?;
        assert_eq!(result.text, "----\ncode line\n// not a comment here\n----");
        Ok(())
    }

    #[test]
    fn test_line_comment_after_equals_run_dropped_in_draft() -> Result<(), Error> {
        // Without Setext, `=====` is ordinary content, so an adjacent comment
        // after it is dropped like any other mid-paragraph comment.
        let options = Options::builder()
            .with_compatibility_mode(crate::CompatibilityMode::Draft)
            .build()?;
        let input = "Title
=====
// a comment
body";
        let result = Preprocessor::process(input, &options, Rc::default())?;
        assert_eq!(result.text, "Title\n=====\nbody");
        Ok(())
    }

    #[test]
    fn test_line_comment_after_setext_underline_is_preserved() -> Result<(), Error> {
        // With Setext enabled, `=====` is a heading underline (a block
        // boundary), so a comment after it is preserved rather than absorbed.
        let options = Options::builder().build()?;
        let input = "Title
=====
// a comment
body";
        let result = Preprocessor::process(input, &options, Rc::default())?;
        assert_eq!(result.text, "Title\n=====\n// a comment\nbody");
        Ok(())
    }

    #[test]
    fn test_good_endif_directive() -> Result<(), Error> {
        let options = Options::default();
        let input = ":asdf:

ifdef::asdf[]
content
endif::asdf[]";
        let result = Preprocessor::process(input, &options, Rc::default())?;
        assert_eq!(result.text, ":asdf:\n\ncontent");
        Ok(())
    }

    #[test]
    fn test_bad_endif_directive() -> Result<(), Error> {
        let warnings = Rc::default();
        let output = Preprocessor::process(
            "ifdef::asdf[]\ncontent\nendif::another[]",
            &Options::default(),
            Rc::clone(&warnings),
        )?;
        assert_eq!(output.text, "");
        assert_eq!(warnings.borrow().len(), 2);
        Ok(())
    }

    #[test]
    fn multi_attribute_endif_must_match_complete_condition() -> Result<(), Error> {
        let input = "ifdef::backend-pdf,backend-docbook5[]\ncontent\nendif::backend-pdf[]\nstill excluded\nendif::[]\nAfter.";
        let output = Preprocessor::process(input, &Options::default(), Rc::default())?;
        assert_eq!(output.text, "After.");
        Ok(())
    }

    #[test]
    fn test_utf8_bom_detection() -> Result<(), Error> {
        let path = Path::new("fixtures/preprocessor/utf8_bom.adoc");
        let content = read_and_decode_file(path, None)?;

        // Should contain the test content without BOM
        assert!(content.contains("= Test Document"));
        assert!(content.contains("This is a test with special chars: é, ñ, ü."));
        // BOM should be stripped
        assert!(!content.starts_with('\u{FEFF}'));
        Ok(())
    }

    #[test]
    fn test_utf16le_bom_detection() -> Result<(), Error> {
        let path = Path::new("fixtures/preprocessor/utf16le_bom.adoc");
        let content = read_and_decode_file(path, None)?;

        // Should correctly decode UTF-16 LE content
        assert!(content.contains("= Test Document"));
        assert!(content.contains("This is a test with special chars: é, ñ, ü."));
        Ok(())
    }

    #[test]
    fn test_utf16be_bom_detection() -> Result<(), Error> {
        let path = Path::new("fixtures/preprocessor/utf16be_bom.adoc");
        let content = read_and_decode_file(path, None)?;

        // Should correctly decode UTF-16 BE content
        assert!(content.contains("= Test Document"));
        assert!(content.contains("This is a test with special chars: é, ñ, ü."));
        Ok(())
    }

    #[test]
    fn test_utf8_no_bom() -> Result<(), Error> {
        let path = Path::new("fixtures/preprocessor/utf8_no_bom.adoc");
        let content = read_and_decode_file(path, None)?;

        // Should decode regular UTF-8 file
        assert!(content.contains("= Test Document"));
        assert!(content.contains("This is a test with special chars: é, ñ, ü."));
        Ok(())
    }

    #[test]
    fn test_explicit_encoding_override() -> Result<(), Error> {
        // Test that explicit encoding parameter works
        let path = Path::new("fixtures/preprocessor/utf8_no_bom.adoc");
        let content = read_and_decode_file(path, Some("utf-8"))?;

        assert!(content.contains("= Test Document"));
        Ok(())
    }

    #[test]
    fn test_unknown_encoding_label_falls_back_to_utf8() -> Result<(), Error> {
        let path = Path::new("fixtures/preprocessor/utf8_no_bom.adoc");
        let content = read_and_decode_file(path, Some("unknown-encoding-12345"))?;

        assert!(content.contains("= Test Document"));
        Ok(())
    }

    #[test]
    fn test_include_utf16_file() -> Result<(), Error> {
        // Test that include directive works with UTF-16 LE files
        let warnings = Rc::<RefCell<WarningCollection>>::default();
        let path = Path::new("fixtures/preprocessor/main_with_include.adoc");
        let options = Options {
            safe_mode: crate::SafeMode::Unsafe,
            ..Options::default()
        };

        let result = Preprocessor::process_file(path, &options, warnings)?;

        // Should contain content from both main file and included UTF-16 file
        assert!(result.text.contains("= Main Document"));
        assert!(result.text.contains("This is included content."));
        assert!(result.text.contains("With special characters: é, ñ, ü."));
        assert!(result.text.contains("After include."));
        Ok(())
    }

    #[test]
    fn test_include_with_single_tag() -> Result<(), Error> {
        let warnings = Rc::<RefCell<WarningCollection>>::default();
        let path = Path::new("fixtures/preprocessor/include_with_tag.adoc");
        let options = Options {
            safe_mode: crate::SafeMode::Unsafe,
            ..Options::default()
        };

        let result = Preprocessor::process_file(path, &options, warnings)?;

        // Should contain the intro tag content
        assert!(result.text.contains("This is the introduction."));
        assert!(result.text.contains("It has multiple lines."));
        // Should NOT contain other content
        assert!(!result.text.contains("untagged content"));
        assert!(!result.text.contains("main content"));
        assert!(!result.text.contains("Debug information"));
        // Should NOT contain tag directives
        assert!(!result.text.contains("tag::intro"));
        assert!(!result.text.contains("end::intro"));
        Ok(())
    }

    #[test]
    fn test_include_with_multiple_tags() -> Result<(), Error> {
        let warnings = Rc::<RefCell<WarningCollection>>::default();
        let path = Path::new("fixtures/preprocessor/include_multiple_tags.adoc");
        let options = Options {
            safe_mode: crate::SafeMode::Unsafe,
            ..Options::default()
        };

        let result = Preprocessor::process_file(path, &options, warnings)?;

        // Should contain both intro and main content
        assert!(result.text.contains("This is the introduction."));
        assert!(result.text.contains("This is the main content."));
        // Should NOT contain debug or untagged content
        assert!(!result.text.contains("Debug information"));
        Ok(())
    }

    #[test]
    fn test_include_with_wildcard_excluding_tag() -> Result<(), Error> {
        let warnings = Rc::<RefCell<WarningCollection>>::default();
        let path = Path::new("fixtures/preprocessor/include_wildcard_exclude.adoc");
        let options = Options {
            safe_mode: crate::SafeMode::Unsafe,
            ..Options::default()
        };

        let result = Preprocessor::process_file(path, &options, warnings)?;

        // Should contain intro and main content
        assert!(result.text.contains("This is the introduction."));
        assert!(result.text.contains("This is the main content."));
        // Should NOT contain debug content
        assert!(!result.text.contains("Debug information"));
        Ok(())
    }

    #[test]
    fn test_include_with_double_wildcard() -> Result<(), Error> {
        let warnings = Rc::<RefCell<WarningCollection>>::default();
        let path = Path::new("fixtures/preprocessor/include_double_wildcard.adoc");
        let options = Options {
            safe_mode: crate::SafeMode::Unsafe,
            ..Options::default()
        };

        let result = Preprocessor::process_file(path, &options, warnings)?;

        // Should contain all content except tag directive lines
        assert!(result.text.contains("untagged content"));
        assert!(result.text.contains("This is the introduction."));
        assert!(result.text.contains("This is the main content."));
        assert!(result.text.contains("Debug information"));
        // Should NOT contain tag directives
        assert!(!result.text.contains("tag::intro"));
        assert!(!result.text.contains("end::intro"));
        Ok(())
    }

    #[test]
    fn test_include_with_nested_tag() -> Result<(), Error> {
        let warnings = Rc::<RefCell<WarningCollection>>::default();
        let path = Path::new("fixtures/preprocessor/include_nested_tag.adoc");
        let options = Options {
            safe_mode: crate::SafeMode::Unsafe,
            ..Options::default()
        };

        let result = Preprocessor::process_file(path, &options, warnings)?;

        // Should contain only the nested content
        assert!(result.text.contains("This is nested within main."));
        // Should NOT contain main content outside nested
        assert!(!result.text.contains("This is the main content."));
        assert!(!result.text.contains("Back to main content."));
        Ok(())
    }

    #[test]
    fn test_include_select_untagged_only() -> Result<(), Error> {
        let warnings = Rc::<RefCell<WarningCollection>>::default();
        let path = Path::new("fixtures/preprocessor/include_untagged_only.adoc");
        let options = Options {
            safe_mode: crate::SafeMode::Unsafe,
            ..Options::default()
        };

        let result = Preprocessor::process_file(path, &options, warnings)?;

        // Should contain only untagged content
        assert!(result.text.contains("untagged content at the beginning"));
        assert!(result.text.contains("More untagged content"));
        assert!(result.text.contains("Final untagged content"));
        // Should NOT contain any tagged content
        assert!(!result.text.contains("This is the introduction"));
        assert!(!result.text.contains("This is the main content"));
        assert!(!result.text.contains("Debug information"));
        Ok(())
    }

    #[test]
    fn lines_selection_takes_precedence_over_tag_selection() -> Result<(), Error> {
        let warnings = Rc::<RefCell<WarningCollection>>::default();
        let path = Path::new("fixtures/preprocessor/include_tag_with_lines.adoc");
        let options = Options {
            safe_mode: crate::SafeMode::Unsafe,
            ..Options::default()
        };

        let result = Preprocessor::process_file(path, &options, warnings)?;

        // Line 19 is deliberately inside `debug` and outside `intro`. Using line
        // 4 here would not prove precedence: both the old intersection and the
        // correct "lines wins" behavior selected it because it is inside `intro`.
        assert!(
            result
                .text
                .contains("Debug information that should be excluded.")
        );
        assert!(!result.text.contains("This is the introduction."));
        Ok(())
    }

    #[test]
    fn test_include_with_indent() -> Result<(), Error> {
        let warnings = Rc::<RefCell<WarningCollection>>::default();
        let path = Path::new("fixtures/preprocessor/include_with_indent.adoc");
        let options = Options {
            safe_mode: crate::SafeMode::Unsafe,
            ..Options::default()
        };

        let result = Preprocessor::process_file(path, &options, warnings)?;

        // min indent is 0, so indent=4 adds 4 spaces preserving relative indentation
        assert!(result.text.contains("    def hello"));
        assert!(result.text.contains("      puts \"Hello\""));
        assert!(result.text.contains("    end"));
        Ok(())
    }

    #[test]
    fn test_include_with_indent_zero() -> Result<(), Error> {
        let warnings = Rc::<RefCell<WarningCollection>>::default();
        let path = Path::new("fixtures/preprocessor/include_with_indent_zero.adoc");
        let options = Options {
            safe_mode: crate::SafeMode::Unsafe,
            ..Options::default()
        };

        let result = Preprocessor::process_file(path, &options, warnings)?;

        // min indent is 0, so indent=0 leaves content unchanged
        assert!(result.text.contains("def hello"));
        assert!(result.text.contains("  puts \"Hello\""));
        assert!(result.text.contains("end"));
        Ok(())
    }

    #[test]
    fn test_include_with_indent_and_tag() -> Result<(), Error> {
        let warnings = Rc::<RefCell<WarningCollection>>::default();
        let path = Path::new("fixtures/preprocessor/include_with_indent_and_tag.adoc");
        let options = Options {
            safe_mode: crate::SafeMode::Unsafe,
            ..Options::default()
        };

        let result = Preprocessor::process_file(path, &options, warnings)?;

        // Should contain intro tag content, indented by 2 spaces
        assert!(result.text.contains("  This is the introduction."));
        assert!(result.text.contains("  It has multiple lines."));
        // Should NOT contain other content
        assert!(!result.text.contains("main content"));
        assert!(!result.text.contains("Debug information"));
        Ok(())
    }

    #[test]
    fn test_nested_include_relative_paths() -> Result<(), Error> {
        // Tests that nested includes resolve paths relative to their parent file.
        // Structure:
        //   nested_include_main.adoc
        //     -> includes subdir/middle.adoc
        //         -> includes inner.adoc (relative to subdir/)
        let warnings = Rc::<RefCell<WarningCollection>>::default();
        let path = Path::new("fixtures/preprocessor/nested_include_main.adoc");
        let options = Options {
            safe_mode: crate::SafeMode::Unsafe,
            ..Options::default()
        };

        let result = Preprocessor::process_file(path, &options, warnings)?;

        // Should contain content from main file
        assert!(result.text.contains("= Nested Include Test"));
        // Should contain content from subdir/middle.adoc
        assert!(result.text.contains("This is middle content."));
        // Should contain content from subdir/inner.adoc (resolved relative to subdir/)
        assert!(
            result.text.contains("This is inner content from subdir."),
            "Nested include failed to resolve relative path. Got: {}",
            result.text
        );
        Ok(())
    }
}
