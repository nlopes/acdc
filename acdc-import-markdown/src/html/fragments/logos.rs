//! Only accept tables of linked images with consistent cell alignment.
use std::{fmt::Write as _, mem};

use html5ever::tokenizer::Token;

use super::{Images, attr, end, start, trim, trim_start};
use crate::block::table_block;

fn element<'a>(tokens: &mut &'a [Token], name: &str) -> Option<&'a [Token]> {
    let (open, tail) = tokens.split_first()?;
    start(open, name, &[])?;
    let len = tail.iter().position(|t| end(t, name))?;
    let (body, rest) = tail.split_at(len);
    *tokens = trim_start(rest.get(1..)?);
    Some(trim(body))
}

fn cell(tokens: &mut &[Token], images: &mut Images) -> Option<()> {
    let (open, rest) = tokens.split_first()?;
    if attr(start(open, "td", &["align"])?, "align")? != "center" {
        return None;
    }
    let (a, rest) = trim_start(rest).split_first()?;
    let link = start(a, "a", &["href", "target"])?;
    let (img, rest) = trim_start(rest).split_first()?;
    let img = start(
        img,
        "img",
        &["src", "alt", "title", "height", "width", "valign"],
    )?;
    if attr(img, "valign")? != "middle" {
        return None;
    }
    let (close, rest) = trim_start(rest).split_first()?;
    let (last, rest) = trim_start(rest).split_first()?;
    if !end(close, "a") || !end(last, "td") {
        return None;
    }
    *tokens = trim_start(rest);
    images.image(img, Some(link), false, None)
}

pub(super) fn table(tokens: &[Token]) -> Option<Images> {
    let [open, body @ .., close] = tokens else {
        return None;
    };
    start(open, "table", &[])?;
    if !end(close, "table") {
        return None;
    }
    let mut body = trim(body);
    let mut rows = element(&mut body, "tbody")?;
    if !body.is_empty() {
        return None;
    }
    let mut images = Images::default();
    let mut width = None;
    let mut text = String::new();
    while !rows.is_empty() {
        let mut row = element(&mut rows, "tr")?;
        let mut cells = Vec::new();
        while !row.is_empty() {
            cell(&mut row, &mut images)?;
            cells.push(mem::take(&mut images.text));
        }
        let count = cells.len();
        let columns = *width.get_or_insert(count);
        // A short row is dropped by both readers. Only distribute a final
        // row evenly when each logo can span the same number of columns.
        if count == 0 || !columns.is_multiple_of(count) || count != columns && !rows.is_empty() {
            return None;
        }
        for cell in cells {
            if count != columns {
                write!(text, "{}+", columns / count).ok()?;
            }
            writeln!(text, "|{}", cell.replace('|', "\\|")).ok()?;
        }
    }
    images.text = table_block(&format!("{}*^.^", width?), "noheader", text.trim_end());
    Some(images)
}
