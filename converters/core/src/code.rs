use acdc_parser::ast::{AttributeValueRef, AttributesRef};

/// Shared syntax highlighting resources and source limits.
#[cfg(feature = "highlighting")]
pub mod highlighting;

mod link;
pub use link::{
    CodeLink, CodeLinkTarget, code_inline_content, code_inline_text, resolve_code_link,
};

/// Line-oriented rendering options for a source block.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SourceLineOptions {
    /// The visible number assigned to the first source line, or `None` when
    /// line numbers are disabled.
    pub line_number_start: Option<usize>,
    /// Physical, one-based source lines that should be highlighted.
    pub highlighted_lines: Vec<usize>,
}

impl SourceLineOptions {
    /// Resolve source-line decoration from element attributes.
    ///
    /// `highlight` values use visible line numbers when numbering starts at a
    /// custom `start`; otherwise they use physical one-based lines.
    #[must_use]
    pub fn from_attributes(attributes: AttributesRef<'_>, source: &str) -> Self {
        let text = |name| match attributes.get(name) {
            Some(AttributeValueRef::Text(value)) => Some(value),
            _ => None,
        };
        Self::resolve_values(
            text("style") == Some("source"),
            attributes.contains("linenums")
                || matches!(attributes.get("options"), Some(AttributeValueRef::Tokens(tokens)) if tokens.contains("linenums")),
            text("start"),
            text("highlight"),
            source,
        )
    }

    fn resolve_values(
        source_style: bool,
        numbered: bool,
        start: Option<&str>,
        highlight: Option<&str>,
        source: &str,
    ) -> Self {
        if !source_style {
            return Self::default();
        }
        let line_number_start = numbered.then(|| {
            start
                .and_then(|value| value.parse::<usize>().ok())
                .filter(|value| *value > 0)
                .unwrap_or(1)
        });
        let highlighted_lines = highlight.map_or_else(Vec::new, |spec| {
            resolve_highlighted_lines(source, spec, line_number_start.unwrap_or(1))
        });
        Self {
            line_number_start,
            highlighted_lines,
        }
    }

    /// Whether neither line numbers nor highlighted lines are active.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.line_number_start.is_none() && self.highlighted_lines.is_empty()
    }
}

fn resolve_highlighted_lines(source: &str, spec: &str, start: usize) -> Vec<usize> {
    let line_count = source_line_count(source);
    let shift = start.saturating_sub(1) as i128;
    let spec = spec.replace(' ', "");
    let entries = if spec.contains(',') {
        spec.split(',')
    } else {
        spec.split(';')
    };
    let mut lines = vec![false; line_count.saturating_add(1)];

    for entry in entries {
        let (entry, exclude) = entry
            .strip_prefix('!')
            .map_or((entry, false), |entry| (entry, true));
        let range = entry.split_once("..").or_else(|| entry.split_once('-'));
        if let Some((from, to)) = range {
            let from = parse_selector_number(from) - shift;
            let parsed_to = parse_selector_number(to);
            let to = if to.is_empty() || parsed_to < 0 {
                line_count as i128
            } else {
                parsed_to
            } - shift;
            let first = from.max(1);
            let last = to.min(line_count as i128);
            if first <= last {
                for line in first..=last {
                    if let Ok(line) = usize::try_from(line) {
                        update_highlighted_line(&mut lines, line, exclude);
                    }
                }
            }
        } else {
            let line = parse_selector_number(entry) - shift;
            if (1..=line_count as i128).contains(&line)
                && let Ok(line) = usize::try_from(line)
            {
                update_highlighted_line(&mut lines, line, exclude);
            }
        }
    }

    lines
        .into_iter()
        .enumerate()
        .skip(1)
        .filter_map(|(line, highlighted)| highlighted.then_some(line))
        .collect()
}

/// Return the number of source lines that can receive line options.
///
/// Trailing empty lines are not counted because Asciidoctor removes them
/// before it applies line numbers and highlights.
#[must_use]
pub fn source_line_count(source: &str) -> usize {
    let source = source.trim_end_matches('\n');
    if source.is_empty() {
        0
    } else {
        source.split('\n').count()
    }
}

fn parse_selector_number(value: &str) -> i128 {
    value.parse().unwrap_or(0)
}

fn update_highlighted_line(lines: &mut [bool], line: usize, exclude: bool) {
    if let Some(highlighted) = lines.get_mut(line) {
        *highlighted = !exclude;
    }
}

/// Read the language control on a source block.
///
/// Empty, unknown, and quoted strings remain unchanged. Other styles and
/// non-text values have no source language. Document defaults are separate.
#[must_use]
pub fn source_language(attributes: AttributesRef<'_>) -> Option<&str> {
    language_for_style(attributes.get("style"), attributes.get("language"))
}

fn language_for_style<'text>(
    style: Option<AttributeValueRef<'_>>,
    language: Option<AttributeValueRef<'text>>,
) -> Option<&'text str> {
    if matches!(style, Some(AttributeValueRef::Text("source")))
        && let Some(AttributeValueRef::Text(language)) = language
    {
        Some(language)
    } else {
        None
    }
}

/// Get the default line comment prefix for a programming language.
/// Used for stripping comment guards from callout markers in source blocks.
#[must_use]
pub fn default_line_comment(language: Option<&str>) -> Option<&'static str> {
    match language {
        // Hash comments
        Some(
            "python" | "py" | "ruby" | "rb" | "perl" | "bash" | "shell" | "sh" | "zsh" | "fish"
            | "console" | "terminal" | "powershell" | "ps1" | "yaml" | "yml" | "toml"
            | "dockerfile" | "makefile" | "cmake",
        ) => Some("#"),
        // Double-dash comments (SQL, Lua)
        Some("sql" | "lua") => Some("--"),
        // Semicolon comments
        Some("clojure" | "ini") => Some(";"),
        // XML/HTML comments are multiline, so we return None
        Some("html" | "xml" | "css" | "json") => None,
        // Default: assume C-style (//) for unknown languages and common C-family languages
        _ => Some("//"),
    }
}

#[cfg(test)]
mod tests {
    mod source_language;
    mod source_line_options;

    #[test]
    fn source_line_count_ignores_trailing_empty_lines() {
        assert_eq!(super::source_line_count("one\n\ntwo\n\n"), 3);
        assert_eq!(super::source_line_count(""), 0);
    }
}
