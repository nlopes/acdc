//! The page color scheme: light by default, dark with `:dark-mode:`, or the
//! reader's preference with `:dark-mode: auto`.
//!
//! `auto` is an acdc extension. Its built-in stylesheet is the light
//! stylesheet followed by every color declaration of the dark stylesheet in a
//! screen-only `prefers-color-scheme: dark` block. Only colors switch, so the
//! layout matches the light page, and print output stays light.

use std::{fmt::Write as _, sync::OnceLock};

use acdc_parser::ast::DocumentAttributesRef;

use crate::HtmlVariant;

/// Which colors the page uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ColorScheme {
    /// The light stylesheet (no `dark-mode`).
    Light,
    /// The dark stylesheet (`:dark-mode:`, with any value but `auto`).
    Dark,
    /// Light or dark, following the reader's preference (`:dark-mode: auto`).
    Auto,
}

impl ColorScheme {
    pub(crate) fn from_attributes(attributes: DocumentAttributesRef<'_>) -> Self {
        let Some(value) = attributes.get("dark-mode") else {
            return Self::Light;
        };
        if value
            .text()
            .is_some_and(|text| text.trim().eq_ignore_ascii_case("auto"))
        {
            Self::Auto
        } else {
            Self::Dark
        }
    }

    /// The `<meta name="color-scheme">` content, when the page declares one.
    pub(crate) const fn meta_content(self) -> Option<&'static str> {
        match self {
            Self::Light => None,
            Self::Dark => Some("dark"),
            Self::Auto => Some("light dark"),
        }
    }
}

/// Opens the block that holds the dark colors of an `auto` stylesheet.
/// Screen-only, so printing a page uses the light colors.
pub(crate) const DARK_COLORS_MEDIA: &str = "@media screen and (prefers-color-scheme:dark){";

/// Rules that only `auto` pages need, outside the dark block.
///
/// Terminal previews in `auto` pages color their cells with `light-dark()`,
/// so their box follows the same `color-scheme`. The plain colors come first
/// for browsers without `light-dark()`. Print keeps the light scheme, as the
/// screen-only dark block does.
const AUTO_RULES: &str = ":root{color-scheme:light dark}
@media print{:root{color-scheme:light}}
.terminal-view--auto{background-color:#f6f8fa;color:#1f2328;background-color:light-dark(#f6f8fa,#0d1117);color:light-dark(#1f2328,#e6edf3)}
";

/// Dark rules for light selectors the html5s dark stylesheet doesn't repeat:
/// it moves the listing background onto `.listing-block>pre`, which the
/// light stylesheet's more specific selector would otherwise beat.
const HTML5S_DARK_SUPPLEMENT: &str = ".listing-block>pre:not(.highlight),.listing-block>pre[class=highlight],.listing-block>pre[class^=\"highlight \"]{background-color:#2d2d2d}
";

/// The built-in stylesheet for `:dark-mode: auto`.
pub(crate) fn auto_stylesheet(variant: HtmlVariant) -> &'static str {
    static STANDARD: OnceLock<String> = OnceLock::new();
    static SEMANTIC: OnceLock<String> = OnceLock::new();
    match variant {
        HtmlVariant::Standard => STANDARD.get_or_init(|| {
            compose(
                crate::load_css(ColorScheme::Light, variant),
                crate::load_css(ColorScheme::Dark, variant),
                "",
            )
        }),
        HtmlVariant::Semantic => SEMANTIC.get_or_init(|| {
            compose(
                crate::load_css(ColorScheme::Light, variant),
                crate::load_css(ColorScheme::Dark, variant),
                HTML5S_DARK_SUPPLEMENT,
            )
        }),
    }
}

fn compose(light: &str, dark: &str, supplement: &str) -> String {
    let mut css = String::with_capacity(light.len() + dark.len() / 2);
    css.push_str(light.trim_end());
    css.push_str(
        "\n/*! acdc dark-mode=auto: the colors of the acdc dark mode stylesheet for readers who prefer dark */\n",
    );
    css.push_str(AUTO_RULES);
    css.push_str(DARK_COLORS_MEDIA);
    css.push('\n');
    push_color_rules(&parse(&strip_comments(dark)), &mut css);
    css.push_str(supplement);
    css.push_str("}\n");
    css
}

/// One rule of a stylesheet, borrowed from comment-free CSS text.
#[derive(Debug)]
enum Rule<'a> {
    Style {
        selector: &'a str,
        body: &'a str,
    },
    Media {
        query: &'a str,
        rules: Vec<Rule<'a>>,
    },
}

fn strip_comments(css: &str) -> String {
    let mut output = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(start) = rest.find("/*") {
        output.push_str(&rest[..start]);
        rest = rest[start + 2..]
            .find("*/")
            .map_or("", |end| &rest[start + 2 + end + 2..]);
    }
    output.push_str(rest);
    output
}

/// Split comment-free CSS into style rules and `@media` blocks. Other at-rules,
/// such as `@page`, carry no colors and are dropped.
fn parse(css: &str) -> Vec<Rule<'_>> {
    let mut rules = Vec::new();
    let mut rest = css;
    while let Some(open) = find_outside_quotes(rest, '{') {
        // A `;` ends an at-rule statement such as `@import`, so the prelude
        // starts after the last one.
        let prelude = &rest[..open];
        let prelude = last_outside_quotes(prelude, ';')
            .map_or(prelude, |end| &prelude[end + 1..])
            .trim();
        let Some(close) = matching_brace(&rest[open..]) else {
            break;
        };
        let body = &rest[open + 1..open + close];
        if let Some(query) = prelude.strip_prefix("@media") {
            rules.push(Rule::Media {
                query: query.trim(),
                rules: parse(body),
            });
        } else if !prelude.starts_with('@') {
            rules.push(Rule::Style {
                selector: prelude,
                body,
            });
        }
        rest = &rest[open + close + 1..];
    }
    rules
}

/// The characters of `text` outside quoted strings, with their byte offsets.
fn unquoted(text: &str) -> impl Iterator<Item = (usize, char)> + '_ {
    text.char_indices()
        .scan(None, |quote: &mut Option<char>, (index, ch)| {
            let outside = match *quote {
                Some(open) => {
                    if ch == open {
                        *quote = None;
                    }
                    false
                }
                None if ch == '"' || ch == '\'' => {
                    *quote = Some(ch);
                    false
                }
                None => true,
            };
            Some(outside.then_some((index, ch)))
        })
        .flatten()
}

/// Byte offset of the first `target` outside a quoted string.
fn find_outside_quotes(text: &str, target: char) -> Option<usize> {
    unquoted(text)
        .find(|&(_, ch)| ch == target)
        .map(|(index, _)| index)
}

/// Byte offset of the last `target` outside a quoted string.
fn last_outside_quotes(text: &str, target: char) -> Option<usize> {
    unquoted(text)
        .filter(|&(_, ch)| ch == target)
        .last()
        .map(|(index, _)| index)
}

/// Offset of the `}` closing the `{` that starts `text`.
fn matching_brace(text: &str) -> Option<usize> {
    let mut depth = 0_usize;
    for (index, ch) in unquoted(text) {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
}

/// Write each rule's color declarations, in stylesheet order. Rules for
/// print and other non-screen media are skipped.
fn push_color_rules(rules: &[Rule<'_>], css: &mut String) {
    for rule in rules {
        match rule {
            Rule::Style { selector, body } => {
                let declarations = color_declarations(body);
                if !declarations.is_empty() {
                    let _ = writeln!(css, "{selector}{{{}}}", declarations.join(";"));
                }
            }
            Rule::Media { query, rules } if applies_to_screen(query) => {
                let mut inner = String::new();
                push_color_rules(rules, &mut inner);
                if !inner.is_empty() {
                    let _ = write!(css, "@media {query}{{\n{inner}}}\n");
                }
            }
            Rule::Media { .. } => {}
        }
    }
}

fn applies_to_screen(query: &str) -> bool {
    query.split(',').map(str::trim).any(|query| {
        query.starts_with("screen")
            || query.starts_with("only screen")
            || query.starts_with("all")
            || query.starts_with('(')
    })
}

/// The declarations of a rule body that paint colors, as `property:value`.
///
/// Shorthands that also size or place things (`border`, `outline`,
/// `background`, `column-rule`) become their color longhand, so the dark
/// colors never reset a light width or style. A shorthand without a color
/// sets its color longhand's initial value, as the shorthand itself does.
fn color_declarations(body: &str) -> Vec<String> {
    split_declarations(body)
        .into_iter()
        .filter_map(|declaration| {
            let (property, value) = declaration.split_once(':')?;
            let property = property.trim().to_ascii_lowercase();
            let value = value.trim();
            if is_paint_property(&property) {
                return Some(format!("{property}:{value}"));
            }
            let (longhand, initial) = color_longhand(&property)?;
            let (value, important) = value
                .strip_suffix("!important")
                .map_or((value, ""), |value| (value.trim_end(), "!important"));
            let color = split_tokens(value)
                .into_iter()
                .find(|token| is_color_token(token))
                .unwrap_or(initial);
            Some(format!("{longhand}:{color}{important}"))
        })
        .collect()
}

/// Properties that only paint: re-declaring them can't move anything.
fn is_paint_property(property: &str) -> bool {
    property == "color"
        || property == "color-scheme"
        || property.ends_with("-color")
        || property.ends_with("shadow")
        || matches!(property, "background-image" | "fill" | "stroke")
}

/// The color longhand of a shorthand, and the color it sets when it names none.
fn color_longhand(property: &str) -> Option<(&'static str, &'static str)> {
    Some(match property {
        "border" => ("border-color", "currentColor"),
        "border-top" => ("border-top-color", "currentColor"),
        "border-right" => ("border-right-color", "currentColor"),
        "border-bottom" => ("border-bottom-color", "currentColor"),
        "border-left" => ("border-left-color", "currentColor"),
        "outline" => ("outline-color", "currentColor"),
        "column-rule" => ("column-rule-color", "currentColor"),
        "background" => ("background-color", "transparent"),
        _ => return None,
    })
}

/// Split a value into space-separated tokens, keeping functions whole.
fn split_tokens(value: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let mut depth = 0_usize;
    let mut start = None;
    for (index, ch) in value.char_indices() {
        match ch {
            '(' => {
                depth += 1;
                start.get_or_insert(index);
            }
            ')' => depth = depth.saturating_sub(1),
            ch if ch.is_whitespace() && depth == 0 => {
                if let Some(begin) = start.take() {
                    tokens.push(&value[begin..index]);
                }
            }
            _ => {
                start.get_or_insert(index);
            }
        }
    }
    if let Some(begin) = start {
        tokens.push(&value[begin..]);
    }
    tokens
}

/// Named colors and color functions the built-in stylesheets use, plus the
/// CSS basic color keywords.
fn is_color_token(token: &str) -> bool {
    let token = token.to_ascii_lowercase();
    token.starts_with('#')
        || [
            "rgb(",
            "rgba(",
            "hsl(",
            "hsla(",
            "hwb(",
            "lab(",
            "lch(",
            "oklab(",
            "oklch(",
            "color(",
            "color-mix(",
            "light-dark(",
        ]
        .iter()
        .any(|function| token.starts_with(function))
        || matches!(
            token.as_str(),
            "transparent"
                | "currentcolor"
                | "black"
                | "silver"
                | "gray"
                | "grey"
                | "white"
                | "maroon"
                | "red"
                | "purple"
                | "fuchsia"
                | "green"
                | "lime"
                | "olive"
                | "yellow"
                | "navy"
                | "blue"
                | "teal"
                | "aqua"
                | "orange"
        )
}

fn split_declarations(body: &str) -> Vec<&str> {
    let mut declarations = Vec::new();
    let mut rest = body;
    loop {
        let end = find_outside_quotes(rest, ';').unwrap_or(rest.len());
        let declaration = rest[..end].trim();
        if !declaration.is_empty() {
            declarations.push(declaration);
        }
        if end >= rest.len() {
            return declarations;
        }
        rest = &rest[end + 1..];
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    /// `(media query, selector, property)` → `!important`, for every color
    /// declaration that applies on screen.
    type ColorMap = BTreeMap<(String, String, String), bool>;

    fn collect(rules: &[Rule<'_>], context: &str, map: &mut ColorMap) {
        for rule in rules {
            match rule {
                Rule::Style { selector, body } => {
                    for declaration in color_declarations(body) {
                        let Some((property, value)) = declaration.split_once(':') else {
                            continue;
                        };
                        map.insert(
                            (
                                context.to_owned(),
                                (*selector).to_owned(),
                                property.trim().to_ascii_lowercase(),
                            ),
                            value.contains("!important"),
                        );
                    }
                }
                Rule::Media { query, rules } if applies_to_screen(query) => {
                    collect(rules, query, map);
                }
                Rule::Media { .. } => {}
            }
        }
    }

    fn colors(css: &str) -> ColorMap {
        let mut map = ColorMap::new();
        collect(&parse(&strip_comments(css)), "", &mut map);
        map
    }

    /// Every color the light stylesheet sets on screen has a dark
    /// declaration for the same selector and media query, at least as
    /// important, so no light color shows through in dark mode.
    #[test]
    fn the_dark_block_overrides_every_light_color() -> Result<(), Box<dyn std::error::Error>> {
        for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
            let light = colors(crate::load_css(ColorScheme::Light, variant));
            assert!(light.len() > 100, "{variant:?}: {}", light.len());
            let stylesheet = auto_stylesheet(variant);
            let (_, dark) = stylesheet
                .split_once(DARK_COLORS_MEDIA)
                .ok_or("missing dark block")?;
            let dark = colors(dark.strip_suffix("}\n").ok_or("unterminated dark block")?);
            let leaks = light
                .iter()
                .filter(|(key, important)| {
                    dark.get(*key)
                        .is_none_or(|dark_important| **important && !dark_important)
                })
                .map(|((context, selector, property), _)| {
                    format!("[{context}] {selector} {property}")
                })
                .collect::<Vec<_>>();
            assert!(
                leaks.is_empty(),
                "{variant:?} leaks light colors: {leaks:#?}"
            );
        }
        Ok(())
    }

    #[test]
    fn only_colors_switch_and_print_stays_light() -> Result<(), Box<dyn std::error::Error>> {
        let stylesheet = auto_stylesheet(HtmlVariant::Standard);
        let light = crate::load_css(ColorScheme::Light, HtmlVariant::Standard);
        assert!(stylesheet.starts_with(light.trim_end()));
        let (_, dark) = stylesheet
            .split_once(DARK_COLORS_MEDIA)
            .ok_or("missing dark block")?;
        assert!(
            dark.contains("\nbody{background-color:#1a1a1a;color:#d4d4d4}\n"),
            "{dark}"
        );
        // A border shorthand becomes its color, so the light widths stay.
        assert!(dark.contains("\nhr{border-color:#383838}\n"), "{dark}");
        assert!(
            dark.contains("\n@media screen and (min-width:768px){\nbody.toc2 #header>h1:nth-last-child(2){border-bottom-color:#383838}\n#toc.toc2{background-color:#1e1e1e;border-right-color:#383838}\n"),
            "{dark}"
        );
        for absent in [
            "font-",
            "padding",
            "margin",
            "border-width",
            "1px solid",
            "@media print",
            "@page",
            "amzn-kf8",
        ] {
            assert!(!dark.contains(absent), "{absent}: {dark}");
        }
        Ok(())
    }

    /// Every token in the built-in stylesheets' color shorthands is a known
    /// color or a known non-color keyword, so no color is read as missing.
    #[test]
    fn shorthand_tokens_are_classified() {
        let not_colors = [
            "none", "hidden", "solid", "dotted", "dashed", "double", "groove", "ridge", "inset",
            "outset", "thin", "medium", "thick", "inherit",
        ];
        for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
            for scheme in [ColorScheme::Light, ColorScheme::Dark] {
                let css = strip_comments(crate::load_css(scheme, variant));
                let mut unknown = Vec::new();
                collect_unknown_tokens(&parse(&css), &not_colors, &mut unknown);
                assert!(unknown.is_empty(), "{variant:?} {scheme:?}: {unknown:?}");
            }
        }
    }

    fn collect_unknown_tokens(rules: &[Rule<'_>], not_colors: &[&str], unknown: &mut Vec<String>) {
        for rule in rules {
            match rule {
                Rule::Style { body, .. } => {
                    for declaration in split_declarations(body) {
                        let Some((property, value)) = declaration.split_once(':') else {
                            continue;
                        };
                        if color_longhand(property.trim()).is_none() {
                            continue;
                        }
                        let value = value.trim().trim_end_matches("!important");
                        for token in split_tokens(value) {
                            let is_length =
                                token.starts_with(|ch: char| ch.is_ascii_digit() || ch == '.');
                            if !is_length && !is_color_token(token) && !not_colors.contains(&token)
                            {
                                unknown.push(format!("{property}: {token}"));
                            }
                        }
                    }
                }
                Rule::Media { rules, .. } => collect_unknown_tokens(rules, not_colors, unknown),
            }
        }
    }

    #[test]
    fn shorthands_become_color_longhands() {
        assert_eq!(
            color_declarations(
                "border:1px solid #ddd!important;background:none;outline:thin dotted;box-shadow:0 1px rgba(0,0,0,.2);border-width:0;padding:0"
            ),
            [
                "border-color:#ddd!important",
                "background-color:transparent",
                "outline-color:currentColor",
                "box-shadow:0 1px rgba(0,0,0,.2)",
            ]
        );
    }

    #[test]
    fn parses_rules_media_blocks_and_quoted_text() {
        let css = "/* c */a{color:red}@media print{b{color:blue}}@page{margin:0}\n@import \"x.css\";c[x=\"{;}\"]{content:\";\";color:#000;margin:0}";
        let mut out = String::new();
        push_color_rules(&parse(&strip_comments(css)), &mut out);
        assert_eq!(out, "a{color:red}\nc[x=\"{;}\"]{color:#000}\n");
    }
}
