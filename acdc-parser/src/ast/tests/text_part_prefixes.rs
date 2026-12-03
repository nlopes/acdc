use crate::{
    Options, Substitution,
    ast::{BlockKind, InlineKind, TextPartRef},
    parse,
};

type Error = Box<dyn std::error::Error>;

fn read(part: TextPartRef<'_>) -> (&str, Vec<Substitution>) {
    (part.text(), part.substitutions().collect())
}

#[test]
fn a_raw_prefix_keeps_its_substitutions() -> Result<(), Error> {
    let parsed = parse("Lead pass:c[<é>. ]\n", &Options::default())?;
    let block = parsed.document().blocks().next().ok_or("missing block")?;
    let BlockKind::Paragraph(paragraph) = block.kind() else {
        return Err("expected a paragraph".into());
    };
    let raw = paragraph
        .content()
        .inlines()
        .find_map(|inline| {
            if let InlineKind::Raw(raw) = inline.kind() {
                Some(raw)
            } else {
                None
            }
        })
        .ok_or("missing raw text")?;
    let part = raw.text_part();
    assert_eq!(read(part), ("<é>. ", vec![Substitution::SpecialChars]));

    let prefix = part.prefix("<é>".len()).ok_or("prefix")?;
    assert_eq!(read(prefix), ("<é>", vec![Substitution::SpecialChars]));
    assert_eq!(read(part.prefix(0).ok_or("empty prefix")?).0, "");
    assert_eq!(
        read(part.prefix(part.text().len()).ok_or("whole")?),
        read(part)
    );
    assert_eq!(raw.text(), "<é>. ", "the node keeps its text");
    Ok(())
}

#[test]
fn a_prefix_rejects_lengths_outside_the_text_or_inside_a_character() -> Result<(), Error> {
    let substitutions = [Substitution::SpecialChars, Substitution::Replacements];
    let part = TextPartRef::new("aé", &substitutions);
    assert!(part.prefix(4).is_none(), "past the end");
    assert!(part.prefix(2).is_none(), "inside a character");
    assert_eq!(read(part.prefix(3).ok_or("whole")?), read(part));

    let attribute = TextPartRef::with_special_chars("ab", 2);
    let prefix = attribute.prefix(1).ok_or("attribute prefix")?;
    assert_eq!(
        read(prefix),
        (
            "a",
            vec![Substitution::SpecialChars, Substitution::SpecialChars]
        )
    );
    Ok(())
}
