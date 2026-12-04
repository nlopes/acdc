//! Shared syntax highlighting resources, bounded source handling, and console
//! session line classification.

use std::sync::OnceLock;

use crate::Diagnostics;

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
        let message = format!(
            "source line exceeds the syntax highlighting limit of {MAX_LINE_BYTES} bytes; rendering this block as plain source"
        );
        if !diagnostics
            .warnings()
            .iter()
            .any(|warning| warning.source == *diagnostics.source() && warning.message == message)
        {
            diagnostics.warn_with_advice(
                message,
                "Split long source lines, or disable syntax highlighting for plain output.",
            );
        }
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
    /// The line after the prompt.
    pub command: &'a str,
}

/// Split a console session into runs of command lines and program output.
///
/// A line starting with `$ ` or `# ` is a command, and so is each line that
/// follows a command line ending with a backslash. Every other line is output.
/// Lines are separated by LF; joining the blocks with LF, and each command
/// line's prompt with its command, gives back `code`.
#[must_use]
pub fn session_blocks(code: &str) -> Vec<SessionBlock<'_>> {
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
        let is_command = continues || prompt.is_some();
        continues = is_command && line.ends_with('\\');
        if is_command {
            let (prompt, command) = line.split_at(prompt.map_or(0, str::len));
            let line = CommandLine { prompt, command };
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WarningSource;

    fn command<'a>(prompt: &'a str, command: &'a str) -> CommandLine<'a> {
        CommandLine { prompt, command }
    }

    #[test]
    fn session_blocks_split_commands_from_output() {
        assert_eq!(
            session_blocks("$ echo a \\\n  b\nplain output\nmore\n# id\n$ ls\n"),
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
            session_blocks("$ echo \\\n$ x\n$\n#comment"),
            [
                SessionBlock::Commands(vec![command("$ ", "echo \\"), command("", "$ x")]),
                SessionBlock::Output("$\n#comment"),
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
            let rebuilt = session_blocks(code)
                .iter()
                .map(|block| match block {
                    SessionBlock::Commands(lines) => lines
                        .iter()
                        .map(|line| format!("{}{}", line.prompt, line.command))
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
}
