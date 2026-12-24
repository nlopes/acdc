//! Worked examples in accepted SDR-9 order. The first expectation is from
//! Ruby Asciidoctor 2.0.26, the second from SDR-9 (blob 5e4f27d107).
use std::{error::Error, fmt::Write};

use acdc_parser::{
    CompatibilityMode, ConditionalEvaluation, DiagnosticSeverity, Options, SafeMode, parse,
};
use rstest::rstest;

use Outcome::{Drop, InfoDrop, InfoKeep, InfoWarn, Keep, Rejected, Warn};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Keep,
    Drop,
    Warn,
    InfoKeep,
    InfoDrop,
    InfoWarn,
    // Ruby rejects the opener. The body is ordinary text and endif is unmatched.
    Rejected,
}

const EXAMPLES: &[(&str, Outcome, Outcome)] = &[
    // Strings
    ("ifeval::[{level} == high]", Keep, Keep),
    ("ifeval::[{level} == low]", Keep, Drop),
    ("ifeval::[{level} != low]", Drop, Keep),
    ("ifeval::[{level} == High]", Keep, Drop),
    ("ifeval::[level == high]", Keep, Drop),
    ("ifeval::[{level}==high]", Keep, Keep),
    ("ifeval::[{level} == \"high\"]", Drop, Keep),
    ("ifeval::[\"{level}\" == 'high']", Drop, Keep),
    ("ifeval::[\"a<b\" == \"a<b\"]", Drop, Keep),
    ("ifeval::[\"a == b\" == \"a == b\"]", Keep, Keep),
    ("ifeval::[\"{q}\" == 'a\"b']", Drop, Keep),
    ("ifeval::[{flag} == true]", Keep, Keep),
    ("ifeval::[{flag} != false]", Keep, Keep),
    // Numbers
    ("ifeval::[{sectnumlevels} == 3]", Keep, Keep),
    ("ifeval::[{sectnumlevels} == 3.0]", Keep, Keep),
    ("ifeval::[{n} == 2]", Keep, Keep),
    ("ifeval::[-1 < 0]", Keep, Keep),
    ("ifeval::[{safe-mode-level} < 20]", Drop, Drop),
    ("ifeval::[{safe-mode-level} <= 20]", Keep, Keep),
    ("ifeval::[10 > 9]", Keep, Keep),
    ("ifeval::[\"{sectnumlevels}\" == 3]", Drop, Keep),
    ("ifeval::[\"{sectnumlevels}\" == 3.0]", Drop, Drop),
    ("ifeval::[\"3\" == 3]", Drop, Keep),
    ("ifeval::[{n} == \"2\"]", Drop, Drop),
    ("ifeval::[{v} == 2]", Keep, Drop),
    ("ifeval::[1e3 == 1000]", Drop, Drop),
    ("ifeval::[.5 == 0.5]", Keep, Drop),
    ("ifeval::[{n} + 1 == 3]", Drop, Drop),
    // Ordering strings
    ("ifeval::[\"abc\" < \"abd\"]", Keep, Keep),
    ("ifeval::[\"ab\" < \"abc\"]", Keep, Keep),
    ("ifeval::[\"Z\" < \"a\"]", Keep, Keep),
    ("ifeval::[\"10\" > \"9\"]", Drop, Drop),
    ("ifeval::[\"10.0.0\" > \"9.0.0\"]", Drop, Drop),
    ("ifeval::[\"1.5.10\" < \"1.5.7\"]", Keep, Keep),
    // Ordering values of different types
    ("ifeval::[{level} < 1]", Keep, Drop),
    ("ifeval::[{level} >= 1]", Drop, Drop),
    ("ifeval::[\"{sectnumlevels}\" < 5]", Drop, Drop),
    ("ifeval::[{v} > 2]", Drop, Drop),
    ("ifeval::[{empty-value} < 1]", Drop, Drop),
    // Empty attributes
    ("ifeval::[{empty-value} == \"\"]", Drop, Keep),
    ("ifeval::[\"{empty-value}\" == \"\"]", Keep, Keep),
    ("ifeval::['{empty-value}' == '']", Keep, Keep),
    ("ifeval::[{empty-value} != \"\"]", Keep, Drop),
    ("ifeval::[\"abc{empty-value}\" == \"abc\"]", Keep, Keep),
    // Unset attributes
    ("ifeval::[{missing} == \"\"]", Drop, Drop),
    ("ifeval::[\"{missing}\" == \"\"]", Keep, Drop),
    ("ifeval::[{missing} != \"\"]", Keep, Keep),
    ("ifeval::[{missing} == true]", Drop, Drop),
    ("ifeval::[{missing} != false]", Keep, Keep),
    ("ifeval::[{missing} == 0]", Drop, Drop),
    ("ifeval::[{missing} != 0]", Keep, Keep),
    ("ifeval::[{missing} < 1]", Drop, Drop),
    ("ifeval::[{missing} >= 1]", Drop, Drop),
    ("ifeval::[{missing} > \"a\"]", Drop, Keep),
    ("ifeval::[{missing} == {other}]", Keep, Drop),
    ("ifeval::[{missing} == {missing}]", Keep, Keep),
    ("ifeval::[{missing} == \"{missing}\"]", Drop, Keep),
    ("ifeval::[{empty-value} == {missing}]", Keep, Drop),
    ("ifeval::[abc{missing} == abc]", Keep, Drop),
    ("ifeval::[\"abc{missing}\" == \"abc\"]", Keep, Drop),
    // Malformed expressions
    ("ifeval::[1 | 2]", Rejected, Warn),
    ("ifeval::[1 < 2 < 3]", Keep, Warn),
    ("ifeval::[{level} = high]", Rejected, Warn),
    ("ifeval::[{level} <> low]", Drop, Warn),
    ("ifeval::[== high]", Rejected, Warn),
    ("ifeval::[\"abc == x]", Keep, Warn),
    ("ifeval::[\"a\" == \"b\" && \"c\" == \"d\"]", Drop, Warn),
    ("ifeval::[({level} == high)]", Keep, Warn),
    ("ifeval::[{v} semver(>) 2.0]", Keep, Warn),
    ("ifeval::[{level} == high || low]", Keep, Warn),
    ("ifeval::[{level} == rock&roll]", Keep, Warn),
    ("ifeval::[{level} == \"rock&roll\"]", Drop, Drop),
    // Directive form
    ("ifeval::[]", Rejected, Warn),
    ("ifeval::[ ]", Rejected, Warn),
    ("ifeval::whatever[{level} == high]", Rejected, InfoKeep),
    ("ifeval::whatever[{level} == low]", Rejected, InfoDrop),
    ("ifeval::{level}[1 == 1]", Rejected, InfoKeep),
    ("ifeval::whatever[]", Rejected, InfoWarn),
    ("ifeval::whatever[{level} = high]", Rejected, InfoWarn),
];

#[rstest]
fn ifeval_worked_examples(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values(false, true)] caller: bool,
) -> Result<(), Box<dyn Error>> {
    let attributes = [
        ("level", "high"),
        ("v", "2.0.1"),
        ("sectnumlevels", "3"),
        ("flag", "true"),
        ("n", "02"),
        ("q", "a\"b"),
        ("empty-value", ""),
    ];
    let mut builder = Options::builder()
        .with_compatibility_mode(mode)
        .with_safe_mode(SafeMode::Secure);
    let mut header = String::new();
    if caller {
        builder = builder.with_attributes(attributes);
    } else {
        for (name, value) in attributes {
            if mode == CompatibilityMode::Draft {
                writeln!(header, "def::{name}[{value}]")?;
            } else {
                writeln!(header, ":{name}: {value}")?;
            }
        }
        header.push('\n');
    }
    let line = header.lines().count() + 1;
    let options = builder.build()?;
    assert_eq!(EXAMPLES.len(), 79);
    for (index, &(opener, ruby, draft)) in EXAMPLES.iter().enumerate() {
        let row = index + 1;
        let expected = if mode == CompatibilityMode::Asciidoctor {
            ruby
        } else {
            draft
        };
        let input = format!("{header}{opener}\nSelected.\nendif::[]\n\nAfter.\n");
        let parsed = parse(&input, &options)?;
        let text = parsed.preprocessed_source();
        let kept = matches!(expected, Keep | InfoKeep | Rejected);
        assert!(text.contains("After."), "{row} {opener}");
        assert_eq!(text.contains("Selected."), kept, "{row} {opener}");
        let mut decisions = parsed.conditionals();
        if expected != Rejected {
            let decision = decisions
                .next()
                .ok_or_else(|| format!("no region for {opener}"))?;
            assert_eq!(decision.is_active(), kept, "{row} {opener}");
            assert_eq!(decision.start_line(), line, "{row} {opener}");
            assert_eq!(decision.end_line(), Some(line + 2), "{row} {opener}");
        }
        assert!(decisions.next().is_none(), "{row} {opener}");
        let mut diagnostics = parsed.warnings().iter();
        let mut check = |at, severity| -> Result<(), Box<dyn Error>> {
            let diagnostic = diagnostics
                .next()
                .ok_or_else(|| format!("{row} {opener}: missing diagnostic"))?;
            assert_eq!(diagnostic.severity(), severity, "{row} {opener}");
            assert_eq!(
                diagnostic
                    .source_location()
                    .map(|loc| loc.location.start.line as usize),
                Some(at),
                "{row} {opener}"
            );
            Ok(())
        };
        match expected {
            Keep | Drop => {}
            Warn => check(line, DiagnosticSeverity::Warning)?,
            Rejected => {
                check(line, DiagnosticSeverity::Error)?;
                check(line + 2, DiagnosticSeverity::Error)?;
            }
            InfoDrop | InfoKeep | InfoWarn => {
                check(line, DiagnosticSeverity::Info)?;
                if expected == InfoWarn {
                    check(line, DiagnosticSeverity::Warning)?;
                }
            }
        }
        assert!(diagnostics.next().is_none(), "{row} {opener}");
    }
    Ok(())
}

#[test]
fn asciidoctor_coercion() -> Result<(), Box<dyn Error>> {
    let options = Options::builder()
        .with_compatibility_mode(CompatibilityMode::Asciidoctor)
        .build()?;
    for (expression, kept) in [
        ("false < true", false),
        ("false <= false", false),
        ("true != 1", true),
        (r#"true == "true""#, false),
        ("3 != \"3.0\"", true),
        ("+1 == 1", true),
        ("123abc == 123", true),
        ("1_234 == 1234", true),
        ("1.25e2 == 125", true),
        ("1.0000000000000001 > 1", false),
        ("-1.2 < -1", true),
        ("1.e1000 > 999", true),
        ("9007199254740993 > 9007199254740992.0", true),
        (
            "170141183460469231731687303715884105728 < 170141183460469231731687303715884105729",
            true,
        ),
        ("-000 == +0", true),
        ("1+1 == 2", false),
    ] {
        check_expression(&options, expression, kept)?;
    }
    Ok(())
}

fn check_expression(options: &Options, expression: &str, kept: bool) -> Result<(), Box<dyn Error>> {
    let input = format!("ifeval::[{expression}]\nSelected.\nendif::[]");
    let parsed = parse(&input, options)?;
    assert_eq!(parsed.warnings(), [], "{expression}");
    assert_eq!(
        parsed.preprocessed_source().contains("Selected."),
        kept,
        "{expression}"
    );
    Ok(())
}

#[test]
fn rejected_ifeval_does_not_open_a_region() -> Result<(), Box<dyn Error>> {
    let options = Options::builder()
        .with_compatibility_mode(CompatibilityMode::Asciidoctor)
        .build()?;
    for (outer, executed, lines) in [("ifndef", true, vec![2, 6]), ("ifdef", false, vec![6])] {
        let input = format!(
            "{outer}::missing[]\nifeval::whatever[1 == 1]\n:seen:\nendif::[]\nLater.\nendif::[]\nifdef::seen[Set.]\nAfter."
        );
        let parsed = parse(&input, &options)?;
        let text = parsed.preprocessed_source();
        assert_eq!(text.contains("Set."), executed);
        assert!(text.contains("Later.") && text.contains("After."));
        assert!(!text.contains("endif::"));
        assert_eq!(
            parsed
                .conditionals()
                .next()
                .and_then(ConditionalEvaluation::end_line),
            Some(4)
        );
        let errors = parsed
            .warnings()
            .iter()
            .map(|d| {
                assert_eq!(d.severity(), DiagnosticSeverity::Error);
                d.source_location().map(|loc| loc.location.start.line)
            })
            .collect::<Vec<_>>();
        assert_eq!(errors, lines.into_iter().map(Some).collect::<Vec<_>>());
    }
    for opener in [
        "ifeval::[1 == 1",
        "ifeval::[1 == 1] trailing",
        "ifeval::a b[1 == 1]",
    ] {
        let input = format!("{opener}\nBody.\nendif::[]");
        let parsed = parse(&input, &options)?;
        assert!(parsed.preprocessed_source().starts_with(opener));
        assert!(parsed.preprocessed_source().contains("Body."));
        assert_eq!(parsed.warnings().len(), 1);
        assert!(
            parsed
                .warnings()
                .first()
                .ok_or("missing error")?
                .kind
                .to_string()
                .contains("unmatched")
        );
    }
    Ok(())
}

#[test]
fn draft_ifeval_syntax() -> Result<(), Box<dyn Error>> {
    let options = Options::builder()
        .with_compatibility_mode(CompatibilityMode::Draft)
        .with_attribute("data", "a&b")
        .with_attribute("quoted", "\"abc\"")
        .build()?;
    for expression in [
        "a&b == a&b",
        "a|b == a|b",
        "(a) == (a)",
        "x) == x)",
        "  ==  ",
        "  == high",
        "high ==  ",
        "a == \"a",
        "\"a\"x == \"a\"x",
        "\"a == \"a",
        "1 == 2 == 3",
    ] {
        let input = format!(
            "ifeval::[{expression}]\n:leak:\nifdef::data[]\nHidden.\nendif::[]\nendif::[]\nifdef::leak[Leaked.]\nAfter."
        );
        let parsed = parse(&input, &options)?;
        assert_eq!(parsed.preprocessed_source(), "After.", "{expression}");
        let [warning] = parsed.warnings() else {
            return Err(format!("expected a warning for {expression}").into());
        };
        assert_eq!(warning.severity(), DiagnosticSeverity::Warning);
        assert_eq!(
            warning.source_location().map(|loc| loc.location.start.line),
            Some(1)
        );
    }
    for expression in [
        r#""a|b" == 'a|b'"#,
        "a]b == a]b",
        "Tom and Jerry == Tom and Jerry",
        "\t'a<b'\t==\t\"a<b\"\t",
        r#"{data} == "a&b""#,
        r#"{quoted} == '"abc"'"#,
    ] {
        let input = format!("ifeval::[{expression}]\nSelected.\nendif::[]");
        let parsed = parse(&input, &options)?;
        assert_eq!(parsed.warnings(), [], "{expression}");
        assert_eq!(parsed.preprocessed_source(), "Selected.", "{expression}");
    }
    Ok(())
}

#[test]
fn draft_ifeval_text_and_decimal_edges() -> Result<(), Box<dyn Error>> {
    let options = Options::builder()
        .with_compatibility_mode(CompatibilityMode::Draft)
        .with_attribute("operator", "a<b")
        .with_attribute("quoted", "\"abc\"")
        .with_attribute("padded", " 02 ")
        .with_attribute("blank", "  ")
        .build()?;
    for (expression, kept) in [
        ("+1 == 1", false),
        ("1. == 1", false),
        ("0x10 == 0", false),
        ("Infinity > 9", false),
        ("NaN == NaN", true),
        ("1.0000000000000001 > 1", true),
        ("9007199254740993.0 != 9007199254740992", true),
        (
            "170141183460469231731687303715884105728 < 170141183460469231731687303715884105729",
            true,
        ),
        ("-1.110 < -1.11", false),
        ("-1.11001 < -1.11", true),
        ("-000.000 == 0", true),
        (r#"02 == "02""#, true),
        (r#"3 != "3.0""#, true),
        (r#"true == "true""#, true),
        ("false < true", true),
        ("true > a", true),
        ("true != 1", true),
        ("\"é\" == \"e\u{301}\"", false),
        ("🚀 > a", true),
        ("1+1 == 2", false),
        (r#"{operator} == "a<b""#, true),
        (r#"{quoted} == "abc""#, false),
        ("{padded} == 2", true),
        (r#""{padded}" == " 02 ""#, true),
        (r#"{blank} == """#, true),
    ] {
        check_expression(&options, expression, kept)?;
    }
    for op in ["<", "<=", ">", ">="] {
        check_expression(&options, &format!("1 {op} '2'"), false)?;
        check_expression(&options, &format!("'2' {op} 1"), false)?;
    }
    Ok(())
}

#[test]
fn ifeval_missing_reference_policy_is_independent_of_content_settings() -> Result<(), Box<dyn Error>>
{
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        for policy in ["skip", "drop", "drop-line", "warn"] {
            let options = Options::builder()
                .with_compatibility_mode(mode)
                .with_attribute("attribute-missing", policy)
                .build()?;
            check_expression(
                &options,
                r#""{missing}" == """#,
                mode == CompatibilityMode::Asciidoctor,
            )?;
            check_expression(&options, "{missing} != false", true)?;
            check_expression(
                &options,
                r#""abc{missing}" == "abc""#,
                mode == CompatibilityMode::Asciidoctor,
            )?;
            check_expression(
                &options,
                "abc{missing} == abc",
                mode == CompatibilityMode::Asciidoctor,
            )?;
        }
    }
    Ok(())
}
