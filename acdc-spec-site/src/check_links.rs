//! Checks the `href` and `src` links in the built site against the files it contains.

use std::{
    fs,
    path::{Path, PathBuf},
};

use crate::Error;

const COMMENT_OPEN: &str = "<!--";
const COMMENT_CLOSE: &str = "-->";

/// The URL prefix the site is published under.
const SITE_PREFIX: &str = "/spec/";
const SITE_NAME: &str = "spec";

/// A link whose target isn't in the site.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BrokenLink {
    /// The page holding the link, relative to the site, with `/` separators.
    pub page: String,
    /// The link as written in the page.
    pub href: String,
}

/// One run of HTML: text, a comment, or a tag.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Piece<'a> {
    Text(&'a str),
    Comment(&'a str),
    Tag(&'a str),
}

/// Splits `html` into text, comments and tags, in document order.
fn pieces(html: &str) -> impl Iterator<Item = Piece<'_>> {
    let mut rest = html;
    let mut pending = None;
    std::iter::from_fn(move || {
        if let Some(piece) = pending.take() {
            return Some(piece);
        }
        if rest.is_empty() {
            return None;
        }
        let Some((text, from_tag)) = rest.find('<').and_then(|at| rest.split_at_checked(at)) else {
            return Some(Piece::Text(std::mem::take(&mut rest)));
        };
        let (tag, after) = from_tag
            .split_at_checked(tag_len(from_tag))
            .unwrap_or((from_tag, ""));
        rest = after;
        let piece = if tag.starts_with(COMMENT_OPEN) {
            Piece::Comment(tag)
        } else {
            Piece::Tag(tag)
        };
        if text.is_empty() {
            Some(piece)
        } else {
            pending = Some(piece);
            Some(Piece::Text(text))
        }
    })
}

/// The length of the tag or comment `html` starts with, through its closing `>`.
fn tag_len(html: &str) -> usize {
    if html.starts_with(COMMENT_OPEN) {
        return html
            .find(COMMENT_CLOSE)
            .map_or(html.len(), |at| at + COMMENT_CLOSE.len());
    }
    let mut quote = None;
    for (at, c) in html.char_indices() {
        match (quote, c) {
            (None, '>') => return at + 1,
            (None, '"' | '\'') => quote = Some(c),
            (Some(open), _) if open == c => quote = None,
            _ => {}
        }
    }
    html.len()
}

/// Whether `path` is a relative reference: not empty, not absolute, and with no scheme.
fn is_relative(path: &str) -> bool {
    let before_slash = path.split('/').next().unwrap_or_default();
    !path.is_empty() && !path.starts_with('/') && !before_slash.contains(':')
}

/// Finds the links in the `*.html` files under `site` that point at files the site lacks.
///
/// `site` is published at `/spec/`. Only `href` and `src` attributes inside tags count.
/// Fragments, queries, URLs with a scheme, protocol-relative URLs and root-relative paths
/// outside `/spec/` are not checked. The result is sorted by page, then in document order.
///
/// # Errors
///
/// Returns an error when `site` or one of its pages can't be read.
pub fn check_links(site: &Path) -> Result<Vec<BrokenLink>, Error> {
    let mut pages = Vec::new();
    collect_pages(site, "", &mut pages)?;
    pages.sort();
    let mut broken = Vec::new();
    for (page, path) in pages {
        let html = fs::read_to_string(path)?;
        let dir = page.rsplit_once('/').map_or("", |(dir, _)| dir);
        for piece in pieces(&html) {
            let Piece::Tag(tag) = piece else { continue };
            for value in link_values(tag) {
                if !target_exists(site, dir, value) {
                    broken.push(BrokenLink {
                        page: page.clone(),
                        href: value.to_string(),
                    });
                }
            }
        }
    }
    Ok(broken)
}

/// Adds every `*.html` file under `dir` to `pages` as its path relative to the site and its location.
fn collect_pages(
    dir: &Path,
    prefix: &str,
    pages: &mut Vec<(String, PathBuf)>,
) -> Result<(), Error> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let relative = format!("{prefix}{name}");
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            collect_pages(&entry.path(), &format!("{relative}/"), pages)?;
        } else if file_type.is_file()
            && Path::new(&name)
                .extension()
                .is_some_and(|ext| ext == "html")
        {
            pages.push((relative, entry.path()));
        }
    }
    Ok(())
}

/// The values of the `href` and `src` attributes of `tag`, in order.
fn link_values(tag: &str) -> Vec<&str> {
    let mut values = Vec::new();
    let mut quote = None;
    let mut after_space = false;
    let mut at = 0;
    while let Some(c) = tag.get(at..).and_then(|rest| rest.chars().next()) {
        if quote.is_none()
            && after_space
            && let Some((value, end)) = tag.get(at..).and_then(attribute_value)
        {
            values.push(value);
            at += end;
            after_space = false;
            continue;
        }
        match (quote, c) {
            (None, '"' | '\'') => quote = Some(c),
            (Some(open), _) if open == c => quote = None,
            _ => {}
        }
        after_space = quote.is_none() && c.is_ascii_whitespace();
        at += c.len_utf8();
    }
    values
}

/// The quoted value of the `href` or `src` attribute `rest` starts with, and where it ends.
fn attribute_value(rest: &str) -> Option<(&str, usize)> {
    let after_name = ["href", "src"]
        .iter()
        .find_map(|name| rest.strip_prefix(name))?;
    let after_equals = after_name.trim_start().strip_prefix('=')?.trim_start();
    let quote = after_equals
        .chars()
        .next()
        .filter(|c| matches!(c, '"' | '\''))?;
    let (value, after) = after_equals.strip_prefix(quote)?.split_once(quote)?;
    Some((value, rest.len() - after.len()))
}

/// Whether the file `value` points at exists in `site`; links that aren't checked exist.
///
/// `dir` is the directory of the page holding the link, relative to `site`. Relative links
/// resolve in URL space under `/spec/`, the way a browser does, so `../spec/x.html` from a page
/// at the site root is `/spec/x.html`. Links that end up outside `/spec/` aren't checked.
fn target_exists(site: &Path, dir: &str, value: &str) -> bool {
    let decoded = value.replace("&amp;", "&");
    let path = decoded.split(['#', '?']).next().unwrap_or_default();
    let absolute = if path.starts_with("//") {
        return true;
    } else if path.starts_with('/') {
        path.to_string()
    } else if is_relative(path) {
        format!("{SITE_PREFIX}{dir}/{path}")
    } else {
        // Empty, or with a scheme.
        return true;
    };
    let mut parts: Vec<&str> = Vec::new();
    for part in absolute.split('/') {
        match part {
            "" | "." => {}
            // Like a browser, climbing above `/` stays at `/`.
            ".." => {
                parts.pop();
            }
            name => parts.push(name),
        }
    }
    let Some((&SITE_NAME, in_site)) = parts.split_first() else {
        return true;
    };
    if in_site.is_empty() {
        return true;
    }
    let mut target = in_site.join("/");
    if path.ends_with('/') {
        target.push_str("/index.html");
    }
    site.join(target).is_file()
}
