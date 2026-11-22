use std::io::Write;

use acdc_converters_core::Converter as _;
#[cfg(feature = "highlighting")]
use acdc_converters_core::{
    ColorScheme,
    code::highlighting::{self, CommandLine, SessionBlock},
};
use acdc_parser::ast::DocumentAttributesRef;
#[cfg(feature = "highlighting")]
use giallo::ThemeVariant;

use crate::{Appearance, Converter, Error};

/// The document's `highlight-style`, which chooses the code theme.
pub(crate) fn document_highlight_style<'a>(converter: &'a Converter<'_>) -> Option<&'a str> {
    DocumentAttributesRef::from(converter.document_attributes())
        .get("highlight-style")
        .and_then(|value| value.text())
}

/// Highlight code and render to terminal.
///
/// When the `highlighting` feature is enabled, this uses giallo for syntax
/// highlighting with ANSI escape codes. Otherwise, it outputs plain text.
#[cfg(feature = "highlighting")]
pub(crate) fn highlight_text<W: Write + ?Sized>(
    writer: &mut W,
    code: &str,
    language: &str,
    callouts: &[(usize, usize)],
    appearance: &Appearance,
    highlight_style: Option<&str>,
    diagnostics: Option<&mut acdc_converters_core::Diagnostics<'_>>,
) -> Result<(), Error> {
    let mut diagnostics = diagnostics;
    let theme = highlight_theme(appearance, highlight_style, diagnostics.as_deref_mut());
    if highlighting::skip_highlighting(code, diagnostics.as_deref_mut()) {
        writer.write_all(code.as_bytes())?;
        return Ok(());
    }
    if highlighting::is_session_language(language) {
        return highlight_session(writer, code, callouts, &theme, diagnostics);
    }
    highlight_tokens(writer, code, language, &theme, diagnostics)
}

/// The giallo theme for code: `highlight-style`, or the default for the
/// terminal's background. A light and dark pair uses the side for that
/// background: `dark-mode` describes a page, not the terminal showing it.
#[cfg(feature = "highlighting")]
fn highlight_theme(
    appearance: &Appearance,
    highlight_style: Option<&str>,
    diagnostics: Option<&mut acdc_converters_core::Diagnostics<'_>>,
) -> String {
    let requested = highlight_style.filter(|value| !value.is_empty());
    let scheme = appearance.theme.color_scheme();
    // A light or dark scheme resolves to one theme. giallo's terminal renderer
    // panics on a pair, so pick a side should that ever change.
    match highlighting::resolve_themes(requested, scheme, diagnostics) {
        ThemeVariant::Single(theme) => theme,
        ThemeVariant::Dual { light, dark } => match scheme {
            ColorScheme::Light | ColorScheme::Auto => light,
            ColorScheme::Dark => dark,
        },
    }
}

#[cfg(feature = "highlighting")]
fn highlight_tokens<W: Write + ?Sized>(
    writer: &mut W,
    code: &str,
    language: &str,
    theme: &str,
    diagnostics: Option<&mut acdc_converters_core::Diagnostics<'_>>,
) -> Result<(), Error> {
    let Some(highlighted) =
        highlighting::highlight(code, language, ThemeVariant::Single(theme), diagnostics)
    else {
        writer.write_all(code.as_bytes())?;
        return Ok(());
    };

    let renderer = giallo::TerminalRenderer::default();
    let render_options = giallo::RenderOptions::default();
    // Render individual token lines so giallo's whole-block newline convention
    // cannot add or remove separators from the source.
    for (index, tokens) in highlighted.tokens.into_iter().enumerate() {
        if index > 0 {
            writer.write_all(b"\n")?;
        }
        let line = giallo::HighlightedCode {
            language: highlighted.language,
            theme: highlighted.theme,
            tokens: vec![tokens],
        };
        writer.write_all(renderer.render(&line, &render_options).as_bytes())?;
    }

    Ok(())
}

/// Highlight a console session: only prompt lines (`$ ` or `# `) and their
/// backslash continuations are shell commands. Everything else is program
/// output and stays in the default foreground.
#[cfg(feature = "highlighting")]
fn highlight_session<W: Write + ?Sized>(
    writer: &mut W,
    code: &str,
    callouts: &[(usize, usize)],
    theme: &str,
    diagnostics: Option<&mut acdc_converters_core::Diagnostics<'_>>,
) -> Result<(), Error> {
    let mut diagnostics = diagnostics;
    let blocks = highlighting::session_blocks(code, callouts);
    // Each command run starts at a prompt. Style the prompts once per block.
    let command_word = blocks
        .iter()
        .any(|block| matches!(block, SessionBlock::Commands(_)))
        .then(|| command_word_style(theme))
        .flatten();
    for (index, block) in blocks.iter().enumerate() {
        if index > 0 {
            writer.write_all(b"\n")?;
        }
        match block {
            SessionBlock::Commands(lines) => {
                highlight_commands(
                    writer,
                    lines,
                    theme,
                    command_word.as_ref(),
                    diagnostics.as_deref_mut(),
                )?;
            }
            SessionBlock::Output(text) => writer.write_all(text.as_bytes())?,
        }
    }
    Ok(())
}

/// A word the bash grammar styles like any command that isn't a shell
/// builtin.
#[cfg(feature = "highlighting")]
const COMMAND_PROBE: &str = "ls";

/// The single token `theme` gives a command word, or `None` if the theme
/// can't highlight.
#[cfg(feature = "highlighting")]
fn command_word_style(theme: &str) -> Option<giallo::HighlightedCode<'static>> {
    let options = giallo::HighlightOptions::new("bash", ThemeVariant::Single(theme));
    let probe = highlighting::registry()
        .ok()?
        .highlight(COMMAND_PROBE, &options)
        .ok()?;
    let word = probe.tokens.into_iter().flatten().next()?;
    Some(giallo::HighlightedCode {
        language: probe.language,
        theme: probe.theme,
        tokens: vec![vec![word]],
    })
}

/// `prompt` in the style of `command_word`, or unstyled without one. The
/// prompt is styled apart from its command, because the bash grammar would
/// read a `#` prompt as the start of a comment.
#[cfg(feature = "highlighting")]
fn styled_prompt(prompt: &str, command_word: Option<&giallo::HighlightedCode<'_>>) -> String {
    let Some(command_word) = command_word else {
        return prompt.to_owned();
    };
    let mut styled = command_word.clone();
    for word in styled.tokens.iter_mut().flatten() {
        prompt.clone_into(&mut word.text);
    }
    giallo::TerminalRenderer::default().render(&styled, &giallo::RenderOptions::default())
}

/// Highlight command lines as shell with the prompt left out, so the grammar
/// sees the command word first, and give each prompt a command word's style.
#[cfg(feature = "highlighting")]
fn highlight_commands<W: Write + ?Sized>(
    writer: &mut W,
    lines: &[CommandLine<'_>],
    theme: &str,
    command_word: Option<&giallo::HighlightedCode<'_>>,
    diagnostics: Option<&mut acdc_converters_core::Diagnostics<'_>>,
) -> Result<(), Error> {
    let commands = lines
        .iter()
        .map(|line| line.command)
        .collect::<Vec<_>>()
        .join("\n");
    let mut highlighted = Vec::new();
    highlight_tokens(&mut highlighted, &commands, "bash", theme, diagnostics)?;
    let highlighted = String::from_utf8_lossy(&highlighted);
    for (index, (line, command)) in lines.iter().zip(highlighted.split('\n')).enumerate() {
        if index > 0 {
            writer.write_all(b"\n")?;
        }
        if !line.prompt.is_empty() {
            write!(
                writer,
                "{} ",
                styled_prompt(line.prompt.trim_end(), command_word)
            )?;
        }
        writer.write_all(command.as_bytes())?;
        writer.write_all(line.callout_suffix.as_bytes())?;
    }
    Ok(())
}

/// Fallback implementation when syntax highlighting is disabled.
/// Outputs plain text without any highlighting.
#[cfg(not(feature = "highlighting"))]
pub(crate) fn highlight_text<W: Write + ?Sized>(
    writer: &mut W,
    code: &str,
    _language: &str,
    _callouts: &[(usize, usize)],
    _appearance: &Appearance,
    _highlight_style: Option<&str>,
    _diagnostics: Option<&mut acdc_converters_core::Diagnostics<'_>>,
) -> Result<(), Error> {
    write!(writer, "{code}")?;
    Ok(())
}

#[cfg(all(test, feature = "highlighting"))]
mod tests {
    use super::*;
    use crate::create_test_converter;

    #[test]
    fn long_source_lines_preserve_plain_source_and_warn_once() -> Result<(), Error> {
        use acdc_converters_core::{
            Diagnostics, WarningSource, code::highlighting::MAX_LINE_BYTES,
        };

        let code = format!(
            "/* {}\ncontinued comment <&> 日本語\n*/\n",
            "x".repeat(MAX_LINE_BYTES)
        );
        let converter = create_test_converter();
        let source = WarningSource::new("terminal");
        let mut warnings = Vec::new();
        for _ in 0..2 {
            let mut output = Vec::new();
            highlight_text(
                &mut output,
                &code,
                "javascript",
                &[],
                &converter.appearance,
                None,
                Some(&mut Diagnostics::new(&source, &mut warnings)),
            )?;
            assert_eq!(output, code.as_bytes());
        }
        assert_eq!(warnings.len(), 1);
        assert!(warnings.iter().all(|warning| warning.advice().is_some()));
        Ok(())
    }

    /// A converter for a light or dark terminal, with `highlight-style` set
    /// when given.
    fn converter(style: Option<&str>, dark: bool) -> Result<Converter<'_>, Error> {
        let mut parser_options = acdc_parser::Options::builder();
        if let Some(style) = style {
            parser_options = parser_options.with_attribute("highlight-style", style);
        }
        Ok(<Converter<'_> as acdc_converters_core::Converter<'_>>::new(
            acdc_converters_core::Options::default(),
            parser_options,
        )?
        .with_dark_mode(dark))
    }

    /// Highlight a line of Rust for a light or dark terminal, with
    /// `highlight-style` set when given.
    fn highlighted(
        style: Option<&str>,
        dark: bool,
        diagnostics: Option<&mut acdc_converters_core::Diagnostics<'_>>,
    ) -> Result<String, Error> {
        let converter = converter(style, dark)?;
        let mut output = Vec::new();
        highlight_text(
            &mut output,
            "fn main() { let answer = 42; }",
            "rust",
            &[],
            &converter.appearance,
            document_highlight_style(&converter),
            diagnostics,
        )?;
        Ok(String::from_utf8_lossy(&output).into_owned())
    }

    /// The user and root prompt lines of `$ id` and `# id`.
    fn prompt_lines(style: Option<&str>, dark: bool) -> Result<(String, String), Error> {
        let converter = converter(style, dark)?;
        let mut output = Vec::new();
        highlight_text(
            &mut output,
            "$ id\n# id",
            "console",
            &[],
            &converter.appearance,
            document_highlight_style(&converter),
            None,
        )?;
        let output = String::from_utf8_lossy(&output);
        let (user, root) = output.split_once('\n').unwrap_or((&output, ""));
        Ok((user.to_owned(), root.to_owned()))
    }

    #[test]
    fn default_themes_match_the_terminal_background() -> Result<(), Error> {
        for (dark, theme) in [(false, "github-light"), (true, "github-dark")] {
            assert_eq!(
                highlighted(None, dark, None)?,
                highlighted(Some(theme), dark, None)?,
                "{theme}"
            );
        }
        Ok(())
    }

    #[test]
    fn highlight_style_chooses_the_theme() -> Result<(), Error> {
        assert_ne!(
            highlighted(Some("solarized-dark"), true, None)?,
            highlighted(None, true, None)?
        );
        Ok(())
    }

    #[test]
    fn a_theme_pair_uses_the_side_for_the_terminal_background() -> Result<(), Error> {
        let pair = Some("solarized-light,dark-plus");
        for (dark, side, other) in [
            (false, "solarized-light", "dark-plus"),
            (true, "dark-plus", "solarized-light"),
        ] {
            let output = highlighted(pair, dark, None)?;
            assert_eq!(output, highlighted(Some(side), dark, None)?, "{side}");
            assert_ne!(output, highlighted(Some(other), dark, None)?, "{side}");
        }
        Ok(())
    }

    #[test]
    fn an_unknown_theme_warns_and_uses_the_default() -> Result<(), Error> {
        use acdc_converters_core::{Diagnostics, WarningSource};

        let source = WarningSource::new("terminal");
        let mut warnings = Vec::new();
        let output = highlighted(
            Some("missing-theme"),
            true,
            Some(&mut Diagnostics::new(&source, &mut warnings)),
        )?;
        assert_eq!(output, highlighted(None, true, None)?);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(
            warnings
                .iter()
                .all(|warning| warning.message.contains("missing-theme")),
            "{warnings:?}"
        );
        Ok(())
    }

    #[test]
    fn console_long_output_skips_highlighting_for_the_whole_block() -> Result<(), Error> {
        use acdc_converters_core::{Diagnostics, WarningSource};

        let converter = create_test_converter();
        let source = WarningSource::new("terminal");
        let mut warnings = Vec::new();
        let code = format!(
            "$ echo hi\n{}\n# id",
            "x".repeat(highlighting::MAX_LINE_BYTES + 1)
        );
        let mut output = Vec::new();
        highlight_text(
            &mut output,
            &code,
            "console",
            &[],
            &converter.appearance,
            None,
            Some(&mut Diagnostics::new(&source, &mut warnings)),
        )?;
        assert_eq!(output, code.as_bytes());
        assert_eq!(warnings.len(), 1);
        Ok(())
    }

    #[test]
    fn console_sessions_highlight_only_commands() -> Result<(), Error> {
        let converter = create_test_converter();
        let mut output = Vec::new();
        highlight_text(
            &mut output,
            "$ echo a \\\n  b\nplain output\n# id\n",
            "console",
            &[],
            &converter.appearance,
            None,
            None,
        )?;
        let output = String::from_utf8_lossy(&output);
        let styled = output
            .split('\n')
            .map(|line| line.contains("\u{1b}["))
            .collect::<Vec<_>>();
        // Command, its continuation, plain output, command, trailing newline.
        assert_eq!(styled, [true, true, false, true, false], "{output:?}");
        assert!(output.contains("\nplain output\n"), "{output:?}");
        // The prompt is styled apart so the command word gets the command color.
        assert!(output.starts_with("\u{1b}["), "{output:?}");
        assert!(output.contains("$\u{1b}[0m \u{1b}["), "{output:?}");
        assert!(output.contains("echo\u{1b}[0m"), "{output:?}");
        Ok(())
    }

    #[test]
    fn root_prompt_is_styled_like_the_user_prompt() -> Result<(), Error> {
        for dark_mode in [false, true] {
            let (user, root) = prompt_lines(None, dark_mode)?;
            // The prompt takes the style of a command word, such as `id`.
            let (prompt_style, command) = user.split_once('$').unwrap_or_default();
            assert!(prompt_style.starts_with("\u{1b}["), "{user:?}");
            assert_eq!(
                command,
                format!("\u{1b}[0m {prompt_style}id\u{1b}[0m"),
                "dark_mode={dark_mode}"
            );
            // Same prompt style, never the comment style the bash grammar gives `#`.
            assert_eq!(root, user.replacen('$', "#", 1), "dark_mode={dark_mode}");
        }
        Ok(())
    }

    #[test]
    fn prompts_take_the_command_color_of_the_chosen_theme() -> Result<(), Error> {
        for dark_mode in [false, true] {
            let (user, _) = prompt_lines(Some("solarized-dark"), dark_mode)?;
            assert_eq!(
                user, "\u{1b}[38;2;38;139;210m$\u{1b}[0m \u{1b}[38;2;38;139;210mid\u{1b}[0m",
                "dark_mode={dark_mode}"
            );
            assert_ne!(
                user,
                prompt_lines(None, dark_mode)?.0,
                "dark_mode={dark_mode}"
            );
        }
        Ok(())
    }

    #[test]
    fn highlighting_preserves_source_lines() -> Result<(), Error> {
        let converter = create_test_converter();
        for source in [
            "",
            "\n",
            "\n\n",
            "α",
            "α\n",
            "α\n\n",
            "\nα\nβ\n\n",
            " \n  \n",
        ] {
            let mut output = Vec::new();
            highlight_text(
                &mut output,
                source,
                "plain",
                &[],
                &converter.appearance,
                None,
                None,
            )?;
            // The plain grammar has no ANSI styles, so compare every byte.
            assert_eq!(output, source.as_bytes());
        }
        Ok(())
    }

    #[test]
    fn test_highlight_rust_code() -> Result<(), Error> {
        let code = "fn main() {\n    println!(\"Hello, world!\");\n}";
        let converter = create_test_converter();

        let mut buffer = Vec::new();
        highlight_text(
            &mut buffer,
            code,
            "rust",
            &[],
            &converter.appearance,
            None,
            None,
        )?;

        // Just verify it doesn't crash and produces output
        assert!(!buffer.is_empty(), "Should produce highlighted output");

        Ok(())
    }

    #[test]
    fn test_highlight_unknown_language_fallback() -> Result<(), Error> {
        let code = "some code here";
        let converter = create_test_converter();

        let mut buffer = Vec::new();
        highlight_text(
            &mut buffer,
            code,
            "unknown_lang_xyz",
            &[],
            &converter.appearance,
            None,
            None,
        )?;

        // Should fall back to plain text and not crash
        assert!(
            !buffer.is_empty(),
            "Should produce output even with unknown language"
        );

        Ok(())
    }

    #[test]
    fn test_highlight_python_code() -> Result<(), Error> {
        let code = "def hello():\n    print('Hello, world!')";
        let converter = create_test_converter();

        let mut buffer = Vec::new();
        highlight_text(
            &mut buffer,
            code,
            "python",
            &[],
            &converter.appearance,
            None,
            None,
        )?;

        assert!(!buffer.is_empty(), "Should produce highlighted output");

        Ok(())
    }

    #[test]
    fn test_highlight_javascript_code() -> Result<(), Error> {
        let code = "function hello() {\n  console.log('Hello, world!');\n}";
        let converter = create_test_converter();

        let mut buffer = Vec::new();
        highlight_text(
            &mut buffer,
            code,
            "javascript",
            &[],
            &converter.appearance,
            None,
            None,
        )?;

        assert!(!buffer.is_empty(), "Should produce highlighted output");

        Ok(())
    }
}
