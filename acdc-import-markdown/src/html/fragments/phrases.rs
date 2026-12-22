//! Preserve spaces inside a single subscript or superscript, including link labels.
use std::fmt::Write as _;

use html5ever::tokenizer::Token;

use super::{Images, attr, checked_url, end, start, trim, trim_start};
use crate::{block::directive, inline};

fn destination(token: &Token) -> Option<String> {
    let href = checked_url(attr(start(token, "a", &["href"])?, "href")?)?;
    if href.starts_with('#') {
        return None;
    }
    let url = inline::target(href);
    Some(inline::macro_target(&url, false).into_owned())
}

// Spaces break ^...^ and ~...^. Keep each run of words together in
// pass:c[] so the reader restores the spaces after quote substitution.
fn words(text: &str) -> Option<String> {
    if text.contains(['[', ']', '\\'])
        || text.lines().any(|line| directive(line.trim_ascii_start()))
    {
        return None;
    }
    let value = text.split_ascii_whitespace().collect::<Vec<_>>().join(" ");
    (!value.is_empty()).then_some(value)
}

pub(super) fn script(tokens: &[Token]) -> Option<String> {
    let [open, body @ .., close] = tokens else {
        return None;
    };
    let (_, mark) = [("sub", '~'), ("sup", '^')]
        .into_iter()
        .find(|(name, _)| start(open, name, &[]).is_some() && end(close, name))?;
    let mut out = mark.to_string();
    let body = trim(body);
    let mut tokens = body;
    if tokens.is_empty() {
        return None;
    }
    while !tokens.is_empty() {
        match tokens {
            [Token::CharacterTokens(text), rest @ ..] => {
                let mut value = if text.trim_ascii().is_empty() {
                    String::new()
                } else {
                    words(text)?
                };
                if !value.is_empty()
                    && tokens.len() != body.len()
                    && text.starts_with(|c: char| c.is_ascii_whitespace())
                {
                    value.insert(0, ' ');
                }
                if !rest.is_empty() && text.ends_with(|c: char| c.is_ascii_whitespace()) {
                    value.push(' ');
                }
                write!(out, "pass:c[{value}]").ok()?;
                tokens = rest;
            }
            [link, Token::CharacterTokens(label), last, rest @ ..]
                if end(last, "a") && label.trim_ascii() == label.as_ref() =>
            {
                write!(
                    out,
                    "link:{}[pass:c[{}]]",
                    destination(link)?,
                    words(label)?
                )
                .ok()?;
                tokens = rest;
            }
            _ => return None,
        }
    }
    out.push(mark);
    Some(out)
}

pub(super) fn captioned_link(tokens: &[Token]) -> Option<String> {
    let [link, body @ .., close] = tokens else {
        return None;
    };
    if !end(close, "a") {
        return None;
    }
    let [first, rest @ ..] = trim(body) else {
        return None;
    };
    let img = start(first, "img", &["src", "width", "height", "alt"])?;
    let mut label = Images::default();
    label.image(img, None, false, None)?;
    let mut tokens = trim_start(rest);
    if tokens.is_empty() {
        return None;
    }
    while let [br, rest @ ..] = tokens {
        start(br, "br", &[])?;
        let [open, Token::CharacterTokens(text), close, tail @ ..] = trim_start(rest) else {
            return None;
        };
        let (_, mark) = [("strong", '*'), ("sub", '~'), ("sup", '^')]
            .into_iter()
            .find(|(name, _)| start(open, name, &[]).is_some() && end(close, name))?;
        write!(label.text, " +\n{mark}pass:c[{}]{mark}", words(text)?).ok()?;
        tokens = trim_start(tail);
    }
    // A final caret in a link label would open a new browser window.
    if label.text.ends_with('^') {
        label.text.push_str("pass:c[]");
    }
    Some(format!("link:{}[{}]", destination(link)?, label.text))
}
