//! Shared syntax highlighting resources, theme resolution, bounded source
//! handling, and console session line classification.

use std::sync::OnceLock;

use giallo::{HighlightOptions, HighlightedCode, ThemeVariant};

use crate::{ColorScheme, Diagnostics};

/// Maximum bytes in a physical source line before the entire block is rendered
/// as plain source. Newline separators do not count toward the limit.
///
/// Long lines can cause quadratic tokenization time. Falling back for the whole
/// block preserves multiline syntax state and all source text.
pub const MAX_LINE_BYTES: usize = 16 * 1024;

/// Get the built-in grammar and theme registry shared by all converters.
///
/// Loading also links the built-in grammars. Both successful initialization and
/// a loading error are retained for subsequent calls.
///
/// # Errors
///
/// Returns the loading error if the built-in registry cannot be decoded.
pub fn registry() -> Result<&'static giallo::Registry, &'static giallo::Error> {
    static REGISTRY: OnceLock<Result<giallo::Registry, giallo::Error>> = OnceLock::new();
    REGISTRY.get_or_init(giallo::Registry::builtin).as_ref()
}

/// Whether a block must use plain source to bound highlighting time.
///
/// When diagnostics are supplied, emits at most one line-limit warning per
/// warning source in the document. Call this before loading the registry or
/// tokenizing source. Lines are measured in UTF-8 bytes, with LF, CRLF, and CR
/// treated as separators.
#[must_use]
pub fn skip_highlighting(source: &str, diagnostics: Option<&mut Diagnostics<'_>>) -> bool {
    if !source
        .split(['\r', '\n'])
        .any(|line| line.len() > MAX_LINE_BYTES)
    {
        return false;
    }

    if let Some(diagnostics) = diagnostics {
        diagnostics.warn_once_with_advice(
            format!(
                "source line exceeds the syntax highlighting limit of {MAX_LINE_BYTES} bytes; rendering this block as plain source"
            ),
            "Split long source lines, or disable syntax highlighting for plain output.",
        );
    }
    true
}

/// Prompts that start a command line in a console session.
const SESSION_PROMPTS: [&str; 2] = ["$ ", "# "];

/// Whether `language` is a console session, where only prompt lines are shell
/// commands and every other line is program output.
#[must_use]
pub fn is_session_language(language: &str) -> bool {
    matches!(language, "console" | "terminal")
}

/// A run of consecutive lines of one kind in a console session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionBlock<'a> {
    /// Prompt lines and their backslash continuations.
    Commands(Vec<CommandLine<'a>>),
    /// Program output: the source text of the lines, with their separators.
    Output(&'a str),
}

/// A console session line that belongs to a shell command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandLine<'a> {
    /// `$ ` or `# `, or empty on a continuation line.
    pub prompt: &'a str,
    /// Shell input after the prompt, including any continuation backslash.
    pub command: &'a str,
    /// Callouts and their spacing after a continuation backslash.
    pub callout_suffix: &'a str,
}

/// Split a console session into runs of command lines and program output.
///
/// A line starting with `$ ` or `# ` is a command, and so is each line that
/// follows an unescaped trailing backslash. Every other line is output.
///
/// `callouts` holds (byte offset, callout number) pairs in source order. Each
/// offset points to a single placeholder character in `code`. Keep trailing
/// callouts for rendering, but leave them out of continued shell input.
#[must_use]
pub fn session_blocks<'a>(code: &'a str, mut callouts: &[(usize, usize)]) -> Vec<SessionBlock<'a>> {
    let mut blocks = Vec::new();
    let mut continues = false;
    let mut line_start = 0;
    let mut output_start = 0;
    for line in code.split('\n') {
        let line_end = line_start + line.len();
        // A continuation line is command text, even when it starts like a prompt.
        let prompt = SESSION_PROMPTS
            .into_iter()
            .find(|prompt| line.starts_with(prompt))
            .filter(|_| !continues);
        let (line_callouts, rest) =
            callouts.split_at(callouts.partition_point(|&(offset, _)| offset < line_end));
        callouts = rest;
        if continues || prompt.is_some() {
            let (prompt, command) = line.split_at(prompt.map_or(0, str::len));
            let input =
                without_trailing_callouts(command, line_start + prompt.len(), line_callouts);
            let backslashes = input.len() - input.trim_end_matches('\\').len();
            continues = !backslashes.is_multiple_of(2);
            let (command, callout_suffix) = if continues {
                command.split_at(input.len())
            } else {
                (command, "")
            };
            let line = CommandLine {
                prompt,
                command,
                callout_suffix,
            };
            if let Some(SessionBlock::Commands(lines)) = blocks.last_mut() {
                lines.push(line);
            } else {
                blocks.push(SessionBlock::Commands(vec![line]));
            }
        } else if let Some(SessionBlock::Output(text)) = blocks.last_mut() {
            *text = code.get(output_start..line_end).unwrap_or(*text);
        } else {
            output_start = line_start;
            blocks.push(SessionBlock::Output(line));
        }
        line_start = line_end + 1;
    }
    blocks
}

/// Remove only a suffix of parsed markers and the horizontal space around them.
fn without_trailing_callouts<'a>(
    line: &'a str,
    start: usize,
    callouts: &[(usize, usize)],
) -> &'a str {
    let mut input = line;
    for &(offset, _) in callouts.iter().rev() {
        let Some((before, marker)) = offset
            .checked_sub(start)
            .and_then(|i| input.split_at_checked(i))
        else {
            break;
        };
        if !marker.chars().skip(1).all(|c| matches!(c, ' ' | '\t')) {
            break;
        }
        input = before;
    }
    if input.len() < line.len() {
        input.trim_end_matches([' ', '\t'])
    } else {
        line
    }
}

/// Highlight `code`, or `None` when the registry fails to load or highlight
/// it, which warns once through `diagnostics`. Check [`skip_highlighting`]
/// first: this function doesn't bound line length.
///
/// An unknown language highlights as plain text.
#[must_use]
pub fn highlight(
    code: &str,
    language: &str,
    themes: ThemeVariant<&str>,
    diagnostics: Option<&mut Diagnostics<'_>>,
) -> Option<HighlightedCode<'static>> {
    let options = HighlightOptions::new(language, themes).fallback_to_plain(true);
    let result = registry()
        .map_err(ToString::to_string)
        .and_then(|registry| {
            registry
                .highlight(code, &options)
                .map_err(|error| error.to_string())
        });
    match result {
        Ok(highlighted) => Some(highlighted),
        Err(error) => {
            if let Some(diagnostics) = diagnostics {
                diagnostics.warn_once_with_advice(
                    format!("syntax highlighting failed: {error}; rendering plain source"),
                    "Check the selected giallo language and theme, or disable source-highlighter for plain output.",
                );
            }
            None
        }
    }
}

/// Default theme for light pages and terminals.
pub const DEFAULT_THEME_LIGHT: &str = "github-light";
/// Default theme for dark pages and terminals.
pub const DEFAULT_THEME_DARK: &str = "github-dark";

/// The giallo theme, or light and dark theme pair, that colors source blocks.
pub type Themes = ThemeVariant<String>;

/// Borrow resolved theme names for giallo's highlight options.
#[must_use]
pub fn theme_refs(themes: &Themes) -> ThemeVariant<&str> {
    match themes {
        ThemeVariant::Single(theme) => ThemeVariant::Single(theme),
        ThemeVariant::Dual { light, dark } => ThemeVariant::Dual { light, dark },
    }
}

/// Resolve `highlight-style` to one theme or a light and dark pair.
///
/// `<light>,<dark>` names a theme for each color scheme. Only a
/// `dark-mode=auto` page follows the reader, so only there does a pair
/// switch: light and dark schemes use one side of it.
///
/// Without `highlight-style`, light schemes use `github-light` and dark
/// schemes `github-dark`. An auto scheme defaults to that pair, and uses it
/// in place of an unknown theme; an explicit single theme stays, since its
/// code block has its own background in both color schemes. Elsewhere an
/// unknown theme falls back to the scheme's default. Unknown themes warn once.
#[must_use]
pub fn resolve_themes(
    requested: Option<&str>,
    scheme: ColorScheme,
    diagnostics: Option<&mut Diagnostics<'_>>,
) -> Themes {
    match requested.and_then(|value| value.split_once(',')) {
        Some((light, dark)) => resolve_pair(light, dark, scheme, diagnostics),
        None => resolve_single(requested, scheme, diagnostics),
    }
}

fn resolve_single(
    requested: Option<&str>,
    scheme: ColorScheme,
    diagnostics: Option<&mut Diagnostics<'_>>,
) -> Themes {
    let fallback = match scheme {
        ColorScheme::Light => DEFAULT_THEME_LIGHT,
        ColorScheme::Dark => DEFAULT_THEME_DARK,
        ColorScheme::Auto => {
            return match requested {
                None => default_pair(),
                Some(requested) if is_known_theme(requested) => {
                    ThemeVariant::Single(requested.to_owned())
                }
                Some(requested) => {
                    warn_unknown_theme(
                        diagnostics,
                        requested,
                        &format!("{DEFAULT_THEME_LIGHT},{DEFAULT_THEME_DARK}"),
                    );
                    default_pair()
                }
            };
        }
    };
    let requested = requested.unwrap_or(fallback);
    ThemeVariant::Single(resolve_theme_name(requested, fallback, diagnostics))
}

/// Resolve a `<light>,<dark>` pair for a color scheme.
///
/// A light scheme uses the light theme and a dark scheme the dark theme, so
/// code matches the page. An auto scheme keeps both, unless they name one
/// theme. An empty side uses that side's default.
fn resolve_pair(
    light: &str,
    dark: &str,
    scheme: ColorScheme,
    diagnostics: Option<&mut Diagnostics<'_>>,
) -> Themes {
    let mut diagnostics = diagnostics;
    let dark = match dark.split_once(',') {
        Some((dark, ignored)) => {
            if let Some(diagnostics) = diagnostics.as_deref_mut() {
                diagnostics.warn_once_with_advice(
                    format!(
                        "highlight-style takes a light and a dark theme; ignoring '{}'",
                        ignored.trim()
                    ),
                    "Set highlight-style to one theme, or to a light and a dark theme separated by a comma, such as github-light,github-dark.",
                );
            }
            dark
        }
        None => dark,
    };
    let light = name_or_default(light, DEFAULT_THEME_LIGHT);
    let dark = name_or_default(dark, DEFAULT_THEME_DARK);
    match scheme {
        ColorScheme::Light => {
            ThemeVariant::Single(resolve_theme_name(light, DEFAULT_THEME_LIGHT, diagnostics))
        }
        ColorScheme::Dark => {
            ThemeVariant::Single(resolve_theme_name(dark, DEFAULT_THEME_DARK, diagnostics))
        }
        ColorScheme::Auto => {
            let light = resolve_theme_name(light, DEFAULT_THEME_LIGHT, diagnostics.as_deref_mut());
            let dark = resolve_theme_name(dark, DEFAULT_THEME_DARK, diagnostics);
            if light.eq_ignore_ascii_case(&dark) {
                ThemeVariant::Single(light)
            } else {
                ThemeVariant::Dual { light, dark }
            }
        }
    }
}

fn name_or_default<'a>(name: &'a str, default: &'a str) -> &'a str {
    match name.trim() {
        "" => default,
        name => name,
    }
}

fn default_pair() -> Themes {
    ThemeVariant::Dual {
        light: DEFAULT_THEME_LIGHT.to_owned(),
        dark: DEFAULT_THEME_DARK.to_owned(),
    }
}

/// Whether giallo has the theme. Without the registry, names pass through
/// and fail later where the theme is used.
fn is_known_theme(name: &str) -> bool {
    registry().map_or(true, |registry| registry.contains_theme(name))
}

fn warn_unknown_theme(diagnostics: Option<&mut Diagnostics<'_>>, requested: &str, using: &str) {
    if let Some(diagnostics) = diagnostics {
        diagnostics.warn_once_with_advice(
            format!("unknown highlighting theme '{requested}'; using '{using}'"),
            "Set highlight-style to a built-in giallo theme, such as github-light, github-dark, or solarized-dark.",
        );
    }
}

/// Use the scheme's default when the requested giallo theme is unknown.
fn resolve_theme_name(
    requested: &str,
    fallback: &str,
    diagnostics: Option<&mut Diagnostics<'_>>,
) -> String {
    if is_known_theme(requested) {
        requested.to_owned()
    } else {
        warn_unknown_theme(diagnostics, requested, fallback);
        fallback.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WarningSource;

    fn command<'a>(prompt: &'a str, command: &'a str) -> CommandLine<'a> {
        CommandLine {
            prompt,
            command,
            callout_suffix: "",
        }
    }

    #[test]
    fn session_blocks_split_commands_from_output() {
        assert_eq!(
            session_blocks("$ echo a \\\n  b\nplain output\nmore\n# id\n$ ls\n", &[]),
            [
                SessionBlock::Commands(vec![command("$ ", "echo a \\"), command("", "  b")]),
                SessionBlock::Output("plain output\nmore"),
                SessionBlock::Commands(vec![command("# ", "id"), command("$ ", "ls")]),
                SessionBlock::Output(""),
            ]
        );
    }

    #[test]
    fn session_continuation_lines_have_no_prompt() {
        assert_eq!(
            session_blocks("$ echo \\\n$ x\n$\n#comment", &[]),
            [
                SessionBlock::Commands(vec![command("$ ", "echo \\"), command("", "$ x")]),
                SessionBlock::Output("$\n#comment"),
            ]
        );
    }

    #[test]
    fn session_literal_backslashes_do_not_continue_commands() {
        let source = r"$ echo file\\
file\
# echo one \\\
two\\
output";
        assert_eq!(
            session_blocks(source, &[]),
            [
                SessionBlock::Commands(vec![command("$ ", r"echo file\\")]),
                SessionBlock::Output(r"file\"),
                SessionBlock::Commands(vec![command("# ", r"echo one \\\"), command("", r"two\\")]),
                SessionBlock::Output("output"),
            ]
        );
    }

    #[test]
    fn session_blocks_rebuild_the_source() {
        for code in [
            "",
            "\n",
            "$ ",
            "$ a \\\n",
            "out\n\n$ a\n\nout\n",
            "α\n# β \\\nγ",
        ] {
            let rebuilt = session_blocks(code, &[])
                .iter()
                .map(|block| match block {
                    SessionBlock::Commands(lines) => lines
                        .iter()
                        .map(|line| {
                            format!("{}{}{}", line.prompt, line.command, line.callout_suffix)
                        })
                        .collect::<Vec<_>>()
                        .join("\n"),
                    SessionBlock::Output(text) => (*text).to_owned(),
                })
                .collect::<Vec<_>>()
                .join("\n");
            assert_eq!(rebuilt, code);
        }
    }

    #[test]
    fn line_limit_counts_bytes_and_preserves_physical_line_boundaries() {
        let ascii = "x".repeat(MAX_LINE_BYTES);
        let unicode = "é".repeat(MAX_LINE_BYTES / 2);
        for line in [&ascii, &unicode] {
            assert!(!skip_highlighting(line, None));
            assert!(skip_highlighting(&format!("{line}x"), None));
            for separator in ["\n", "\r\n", "\r"] {
                assert!(!skip_highlighting(
                    &format!("{line}{separator}{line}{separator}"),
                    None,
                ));
            }
        }
    }

    #[test]
    fn line_limit_warning_is_scoped_to_the_document_and_converter() {
        let code = "x".repeat(MAX_LINE_BYTES + 1);
        for _ in 0..2 {
            let mut warnings = Vec::new();
            for converter in ["html", "terminal"] {
                let source = WarningSource::new(converter);
                let mut diagnostics = Diagnostics::new(&source, &mut warnings);
                for _ in 0..2 {
                    assert!(skip_highlighting(&code, Some(&mut diagnostics)));
                }
            }
            assert_eq!(warnings.len(), 2);
            assert!(warnings.iter().all(|warning| warning.advice().is_some()));
        }
    }

    fn single(theme: &str) -> Themes {
        ThemeVariant::Single(theme.to_owned())
    }

    fn pair(light: &str, dark: &str) -> Themes {
        ThemeVariant::Dual {
            light: light.to_owned(),
            dark: dark.to_owned(),
        }
    }

    #[test]
    fn themes_resolve_for_each_color_scheme() {
        use ColorScheme::{Auto, Dark, Light};

        let cases = [
            (None, Light, single("github-light")),
            (None, Dark, single("github-dark")),
            (None, Auto, pair("github-light", "github-dark")),
            (Some("solarized-dark"), Light, single("solarized-dark")),
            (Some("solarized-dark"), Auto, single("solarized-dark")),
            (Some("light-plus,dark-plus"), Light, single("light-plus")),
            (Some("light-plus,dark-plus"), Dark, single("dark-plus")),
            (
                Some("light-plus,dark-plus"),
                Auto,
                pair("light-plus", "dark-plus"),
            ),
            (
                Some(" , solarized-dark"),
                Auto,
                pair("github-light", "solarized-dark"),
            ),
            (Some("dark-plus,DARK-PLUS"), Auto, single("dark-plus")),
        ];
        for (requested, scheme, expected) in cases {
            assert_eq!(
                resolve_themes(requested, scheme, None),
                expected,
                "{requested:?} {scheme:?}"
            );
        }
    }

    #[test]
    fn unresolvable_styles_warn_once_and_use_the_defaults() {
        let source = WarningSource::new("html");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);
        for _ in 0..2 {
            assert_eq!(
                resolve_themes(Some("missing"), ColorScheme::Dark, Some(&mut diagnostics)),
                single("github-dark")
            );
            assert_eq!(
                resolve_themes(Some("missing"), ColorScheme::Auto, Some(&mut diagnostics)),
                pair("github-light", "github-dark")
            );
            assert_eq!(
                resolve_themes(
                    Some("light-plus,dark-plus,extra"),
                    ColorScheme::Auto,
                    Some(&mut diagnostics)
                ),
                pair("light-plus", "dark-plus")
            );
        }
        let messages = warnings
            .iter()
            .map(|warning| warning.message.as_ref())
            .collect::<Vec<_>>();
        assert_eq!(
            messages,
            [
                "unknown highlighting theme 'missing'; using 'github-dark'",
                "unknown highlighting theme 'missing'; using 'github-light,github-dark'",
                "highlight-style takes a light and a dark theme; ignoring 'extra'",
            ]
        );
    }
}
