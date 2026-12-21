//! Opt-in warnings for paragraphs shaped like unknown block macros.

use crate::{
    Block, ColumnStyle, Location, Paragraph, Warning, WarningKind,
    document_attribute::is_name_word_char, grammar::ParserState, preprocessor::is_line_comment,
};

/// Block macros acdc parses, and preprocessor directives, which an escape
/// leaves as paragraph text.
const KNOWN_NAMES: [&str; 9] = [
    "audio", "image", "toc", "video", "endif", "ifdef", "ifeval", "ifndef", "include",
];

/// Warn about each paragraph whose first line Asciidoctor reads as a custom
/// block macro whose name acdc doesn't know.
///
/// Asciidoctor only checks the line that starts a block. Verbatim paragraphs,
/// comments, list item text, and normal table cells are text, so they aren't
/// checked.
pub(super) fn warn_unknown_block_macros(state: &ParserState<'_>, blocks: &[Block<'_>]) {
    for block in blocks {
        visit_block(state, block);
    }
}

fn visit_block(state: &ParserState<'_>, block: &Block<'_>) {
    match block {
        Block::Paragraph(paragraph) => check_paragraph(state, paragraph, false),
        Block::Section(section) => warn_unknown_block_macros(state, &section.content),
        Block::Admonition(admonition) => warn_unknown_block_macros(state, &admonition.blocks),
        Block::UnorderedList(list) => {
            for item in &list.items {
                warn_unknown_block_macros(state, &item.blocks);
            }
        }
        Block::OrderedList(list) => {
            for item in &list.items {
                warn_unknown_block_macros(state, &item.blocks);
            }
        }
        Block::CalloutList(list) => {
            for item in &list.items {
                warn_unknown_block_macros(state, &item.blocks);
            }
        }
        Block::DescriptionList(list) => {
            for definition in list
                .items
                .iter()
                .filter_map(|item| item.definition.as_ref())
            {
                warn_unknown_block_macros(state, &definition.blocks);
            }
        }
        Block::DelimitedExample(crate::Example(block))
        | Block::DelimitedOpen(crate::Open(block))
        | Block::DelimitedSidebar(crate::Sidebar(block)) => {
            warn_unknown_block_macros(state, &block.body);
        }
        // A quoted paragraph's text is a single paragraph in Asciidoctor.
        Block::DelimitedQuote(crate::Quote(block)) => {
            if block.delimiter != "\"" {
                warn_unknown_block_macros(state, &block.body);
            }
        }
        Block::DelimitedTable(crate::Table(block)) => {
            let table = &block.body;
            let cells = table
                .header
                .iter()
                .chain(&table.rows)
                .chain(&table.footer)
                .flat_map(|row| &row.columns)
                .filter(|cell| cell.style == Some(ColumnStyle::AsciiDoc));
            for cell in cells {
                // The nested document starts with the cell text, on the
                // line of the cell separator.
                if let [Block::Paragraph(first), rest @ ..] = cell.content.explicit_blocks() {
                    check_paragraph(state, first, true);
                    warn_unknown_block_macros(state, rest);
                } else {
                    warn_unknown_block_macros(state, cell.content.explicit_blocks());
                }
            }
        }
        Block::DelimitedListing(_)
        | Block::DelimitedLiteral(_)
        | Block::DelimitedPassthrough(_)
        | Block::DelimitedVerse(_)
        | Block::DelimitedComment(_)
        | Block::DelimitedStem(_)
        | Block::Extension(_)
        | Block::DiscreteHeading(_)
        | Block::ThematicBreak(_)
        | Block::PageBreak(_)
        | Block::Image(_)
        | Block::Audio(_)
        | Block::Video(_)
        | Block::TableOfContents(_)
        | Block::DocumentAttribute(_)
        | Block::Comment(_) => {}
    }
}

fn check_paragraph(state: &ParserState<'_>, paragraph: &Paragraph<'_>, starts_cell: bool) {
    // Normal table cells have no source text: their lines are never blocks.
    let Some(source) = paragraph.source_text else {
        return;
    };
    // Asciidoctor reads verbatim paragraphs before block macros.
    if matches!(
        paragraph.metadata.style.as_deref(),
        Some("source" | "listing" | "literal" | "verse")
    ) {
        return;
    }
    // Asciidoctor removes trailing whitespace from each line.
    let line = source
        .split_once('\n')
        .map_or(source, |(line, _)| line)
        .trim_end_matches(is_ruby_space);
    let Some(name) = custom_block_macro_name(line) else {
        return;
    };
    if KNOWN_NAMES.contains(&name)
        || state
            .options
            .extensions
            .as_ref()
            .is_some_and(|registry| registry.find(name).is_some())
    {
        return;
    }
    let Some(start) = source_start(state.input, &paragraph.location, source) else {
        return;
    };
    // An inline admonition label or a quote mark can precede the text.
    let starts_line = start
        .checked_sub(1)
        .is_none_or(|previous| state.input.as_bytes().get(previous) == Some(&b'\n'));
    if !(starts_line || starts_cell) {
        return;
    }
    // The line ends with an ASCII `]`, so its last byte starts a character.
    let location = state.create_location(start, start + line.len() - 1);
    state.add_warning(Warning::new(
        WarningKind::UnknownBlockMacro {
            name: name.to_owned(),
        },
        Some(state.create_error_source_location(location)),
    ));
}

/// The preprocessed offset of `source`, which ends where `location` ends.
///
/// Returns `None` when the parser built the text, so it isn't in the input.
fn source_start(input: &str, location: &Location, source: &str) -> Option<usize> {
    let last = input.get(location.absolute_end..)?.chars().next()?;
    let end = location.absolute_end + last.len_utf8();
    let start = end.checked_sub(source.len())?;
    if input.get(start..end) == Some(source) {
        return Some(start);
    }

    // A paragraph can omit full comment lines between its first and last
    // lines. Match backwards to keep metadata outside the macro location.
    let mut before = input.get(location.absolute_start..end)?;
    let mut lines = source.rsplit('\n').peekable();
    while let Some(line) = lines.next() {
        before = before.strip_suffix(line)?;
        if lines.peek().is_some() {
            before = before.strip_suffix('\n')?;
            while let Some((rest, last)) = before.rsplit_once('\n')
                && is_line_comment(last)
            {
                before = rest;
            }
        }
    }
    Some(location.absolute_start + before.len())
}

/// The name of a line in Asciidoctor's custom block macro form,
/// `name::target[attributes]` (`CustomBlockMacroRx`).
///
/// The name starts with a word character and continues with word characters
/// and `-`. The target is empty, or starts and ends with a character other
/// than a space. The attribute list closes the line.
fn custom_block_macro_name(line: &str) -> Option<&str> {
    let (name, rest) = line.split_once("::")?;
    let mut characters = name.chars();
    if !(characters.next().is_some_and(is_name_word_char)
        && characters.all(|character| character == '-' || is_name_word_char(character)))
    {
        return None;
    }
    let body = rest.strip_suffix(']')?;
    body.match_indices('[')
        .any(|(index, _)| body.get(..index).is_some_and(is_target))
        .then_some(name)
}

/// Asciidoctor's `(|\S|\S.*?\S)` target.
fn is_target(target: &str) -> bool {
    target.is_empty() || !(target.starts_with(is_ruby_space) || target.ends_with(is_ruby_space))
}

/// Ruby's `\s`, which only matches ASCII whitespace.
fn is_ruby_space(character: char) -> bool {
    matches!(character, ' ' | '\t' | '\n' | '\u{b}' | '\u{c}' | '\r')
}

#[cfg(test)]
mod tests {
    use super::custom_block_macro_name;

    #[test]
    fn names_follow_asciidoctor_custom_block_macro_shape() {
        for (line, name) in [
            ("gist::123456[]", Some("gist")),
            ("name::[]", Some("name")),
            ("name::t[a]b]", Some("name")),
            ("name::a [b][c]", Some("name")),
            ("na_me-2::t[]", Some("na_me-2")),
            ("名前::t[]", Some("名前")),
            ("a::b::c[]", Some("a")),
            ("_name::t[]", Some("_name")),
            ("name::t", None),
            ("name::t []", None),
            ("name:: t[]", None),
            ("name::t[] x", None),
            ("-name::t[]", None),
            ("na me::t[]", None),
            ("name:t[]", None),
            ("::t[]", None),
            ("name::[", None),
            ("\\name::t[]", None),
            ("na\u{200C}me::t[]", None),
        ] {
            assert_eq!(custom_block_macro_name(line), name, "{line}");
        }
    }
}
