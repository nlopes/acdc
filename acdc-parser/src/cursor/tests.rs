use super::{Cursor, Point};

#[test]
fn failed_branches_and_lookahead_leave_the_next_reader_at_the_same_byte() {
    let result = Cursor::parse("é猫!", true, |reader| {
        reader.ahead(|reader| reader.literal("é猫"))?;
        reader.absent(|reader| reader.literal("abc"))?;
        reader
            .attempt(|reader| {
                reader.literal("é")?;
                reader.literal("?")
            })
            .or_else(|| reader.literal("é"))?;
        let symbol = reader.any()?;
        reader.literal("!")?;
        Some(symbol)
    });
    assert_eq!(result, Ok('猫'));
}

#[test]
fn only_furthest_visible_expectations_survive_backtracking() -> Result<(), &'static str> {
    let result = Cursor::parse("a\nλ?", true, |reader| {
        reader.attempt(|reader| reader.literal("ignored"));
        reader.ahead(|reader| {
            reader.literal("a\nλ?")?;
            reader.literal("hidden")
        });
        reader.literal("a\nλ")?;
        reader.literal("b").or_else(|| reader.literal("a"))
    });
    let error = result
        .err()
        .ok_or("expected an error at the question mark")?;
    assert_eq!(
        error.location,
        Point {
            offset: 4,
            line: 2,
            column: 2
        }
    );
    assert_eq!(error.expected.to_string(), "one of \"a\", \"b\"");
    Ok(())
}

#[test]
fn repeated_reads_restore_a_partial_last_match() {
    let result = Cursor::parse("ababa", true, |reader| {
        let pairs = reader.capture(|reader| {
            reader.skip(1, usize::MAX, |reader| {
                reader.literal("a")?;
                reader.literal("b")
            })
        })?;
        reader.literal("a")?;
        Some(pairs)
    });
    assert_eq!(result, Ok("abab"));
}

#[test]
fn complete_parse_requires_consuming_the_last_line() {
    let first = |reader: &mut Cursor<'_>| Some(reader.line().len());
    assert_eq!(Cursor::parse("λ\n尾", false, first), Ok(2));
    assert_eq!(
        Cursor::parse("λ\n尾", true, first),
        Err(super::SyntaxError::at("λ\n尾", 2, "EOF"))
    );
}

#[test]
fn placeholder_errors_keep_replacement_characters_escaped() {
    let result = Cursor::parse("", true, |reader| {
        reader.literal("\u{FFFD}\u{FFFD}\u{FFFD}")
    });
    assert_eq!(
        result
            .err()
            .map(|error| error.expected.to_string())
            .as_deref(),
        Some(r#""\u{FFFD}\u{FFFD}\u{FFFD}""#)
    );
}
