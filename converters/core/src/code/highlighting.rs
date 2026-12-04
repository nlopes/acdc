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
}
