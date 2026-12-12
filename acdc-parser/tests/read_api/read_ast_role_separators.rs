use acdc_parser::{
    CompatibilityMode, FormatKind, Options,
    ast::{BlockKind, ContentRef, InlineKind, ParagraphRef, TokensRef},
    parse,
};

type Error = Box<dyn std::error::Error>;

// Spaces, tabs, and line breaks separate roles, and a run of them counts as
// one separator. Other invisible characters, such as a no-break space, are
// ordinary text inside a role.
const ROLE: &str = "one  two\tthree\u{a0}four\u{2003}five";
const EXPECTED: [&str; 3] = ["one", "two", "three\u{a0}four\u{2003}five"];

fn tokens(roles: TokensRef<'_>) -> Vec<&str> {
    roles.iter().collect()
}

fn first_paragraph<'doc>(
    mut blocks: impl Iterator<Item = acdc_parser::ast::BlockRef<'doc>>,
) -> Result<ParagraphRef<'doc>, Error> {
    blocks
        .find_map(|block| {
            if let BlockKind::Paragraph(paragraph) = block.kind() {
                Some(paragraph)
            } else {
                None
            }
        })
        .ok_or_else(|| "paragraph".into())
}

fn first_inline<'doc, T>(
    content: ContentRef<'doc>,
    select: impl Fn(InlineKind<'doc>) -> Option<T>,
) -> Result<T, Error> {
    content
        .inlines()
        .find_map(|inline| select(inline.kind()))
        .ok_or_else(|| "inline".into())
}

#[test]
fn block_roles_split_only_on_role_separators() -> Result<(), Error> {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        let parsed = parse(&format!("[role=\"{ROLE}\"]\nText."), &options)?;
        let paragraph = first_paragraph(parsed.document().blocks())?;
        assert_eq!(tokens(paragraph.metadata().roles()), EXPECTED, "{mode:?}");
    }
    Ok(())
}

#[test]
fn span_roles_split_only_on_role_separators() -> Result<(), Error> {
    let parsed = parse(&format!("[\u{a0}{ROLE}\u{a0}]#text#"), &Options::default())?;
    let paragraph = first_paragraph(parsed.document().blocks())?;
    let span = first_inline(paragraph.content(), |inline| {
        if let InlineKind::Formatted(span) = inline
            && span.kind() == FormatKind::Highlight
        {
            Some(span)
        } else {
            None
        }
    })?;
    assert_eq!(tokens(span.roles()), EXPECTED);
    Ok(())
}

#[test]
fn inline_macro_roles_split_only_on_role_separators() -> Result<(), Error> {
    let parsed = parse(&format!("icon:star[role=\"{ROLE}\"]"), &Options::default())?;
    let paragraph = first_paragraph(parsed.document().blocks())?;
    let icon = first_inline(paragraph.content(), |inline| {
        if let InlineKind::Icon(icon) = inline {
            Some(icon)
        } else {
            None
        }
    })?;
    assert_eq!(tokens(icon.roles()), EXPECTED);
    Ok(())
}

#[test]
fn passthrough_roles_split_only_on_role_separators() -> Result<(), Error> {
    let parsed = parse(&format!("[{ROLE}]++text++"), &Options::default())?;
    let paragraph = first_paragraph(parsed.document().blocks())?;
    let raw = first_inline(paragraph.content(), |inline| {
        if let InlineKind::Raw(raw) = inline {
            Some(raw)
        } else {
            None
        }
    })?;
    assert_eq!(tokens(raw.roles()), EXPECTED);
    Ok(())
}

#[test]
fn unquoted_block_role_trims_trailing_no_break_space() -> Result<(), Error> {
    let parsed = parse("[role=blue\u{a0}]\nText.", &Options::default())?;
    let paragraph = first_paragraph(parsed.document().blocks())?;
    assert_eq!(tokens(paragraph.metadata().roles()), ["blue"]);
    Ok(())
}
