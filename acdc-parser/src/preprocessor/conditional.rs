mod asciidoctor;
mod peg;

pub(super) use asciidoctor::{directive_parts, rejection};
use peg::conditional_parser;

use std::{borrow::Cow, cmp::Ordering, path::Path};

use crate::{
    CompatibilityMode, DocumentAttributes, Location,
    error::{Detail, Error, SourceLocation},
    model::Position,
};

#[derive(Debug)]
pub(super) struct Conditional<'input> {
    condition: Condition<'input>,
    content: Option<&'input str>,
}

#[derive(Debug)]
enum Condition<'input> {
    Ifdef(AttributeCondition<'input>),
    Ifndef(AttributeCondition<'input>),
    AsciidoctorEval(asciidoctor::Expression<'input>),
    Ifeval(EvalCondition<'input>),
    Unevaluable(Option<AttributeCondition<'input>>),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Operation {
    Or,
    And,
}

#[derive(Debug, PartialEq)]
struct AttributeCondition<'input> {
    attributes: Vec<&'input str>,
    operation: Option<Operation>,
}

#[derive(Debug)]
struct EvalCondition<'input> {
    left: Operand<'input>,
    operator: Operator,
    right: Operand<'input>,
}

#[derive(Debug, PartialEq)]
enum Operand<'a> {
    Quoted(&'a str),
    Bare(&'a str),
}

#[derive(Debug, PartialEq)]
enum Operator {
    Equal,
    NotEqual,
    LessThan,
    GreaterThan,
    LessThanOrEqual,
    GreaterThanOrEqual,
}

impl Operator {
    fn equality(&self, equal: bool) -> bool {
        match self {
            Self::Equal => equal,
            Self::NotEqual => !equal,
            Self::LessThan
            | Self::GreaterThan
            | Self::LessThanOrEqual
            | Self::GreaterThanOrEqual => false,
        }
    }

    fn compare(&self, order: Option<Ordering>) -> bool {
        match self {
            Self::Equal | Self::NotEqual => self.equality(order == Some(Ordering::Equal)),
            Self::LessThan => order.is_some_and(Ordering::is_lt),
            Self::GreaterThan => order.is_some_and(Ordering::is_gt),
            Self::LessThanOrEqual => order.is_some_and(Ordering::is_le),
            Self::GreaterThanOrEqual => order.is_some_and(Ordering::is_ge),
        }
    }
}

#[derive(Debug)]
pub(super) struct Endif<'input> {
    condition: Option<AttributeCondition<'input>>,
}

impl<'input> AttributeCondition<'input> {
    fn new(attributes: Vec<&'input str>, operation: Option<Operation>) -> Self {
        Self {
            attributes,
            operation,
        }
    }

    fn matches(&self, other: &Self) -> bool {
        self.operation == other.operation
            && self.attributes.len() == other.attributes.len()
            && self
                .attributes
                .iter()
                .zip(&other.attributes)
                .all(|(left, right)| left.eq_ignore_ascii_case(right))
    }
}

impl<'input> Conditional<'input> {
    /// An invalid opening still owns its block. Keep a recognizable target so
    /// a named terminator can close it, but never expose an unevaluated body.
    pub(super) fn unevaluable(line: &'input str) -> Self {
        let body = line.split_once("::").map_or("", |(_, body)| body);
        let (target, content) = body.split_once('[').unwrap_or((body, ""));
        let inline = !line.starts_with("ifeval::")
            && content
                .strip_suffix(']')
                .is_some_and(|text| !text.is_empty());
        Self {
            condition: Condition::Unevaluable(if line.starts_with("ifeval::") {
                None
            } else {
                conditional_parser::attribute_condition(target).ok()
            }),
            content: inline.then_some(""),
        }
    }

    fn evaluate_attributes(
        attrs: &[&str],
        operation: Option<&Operation>,
        doc_attrs: &DocumentAttributes,
        negate: bool,
    ) -> bool {
        if attrs.is_empty() {
            tracing::warn!("no attributes in conditional directive but expecting at least one");
            return !negate; // ifdef: false, ifndef: true
        }

        let result = match operation {
            Some(Operation::Or) => attrs.iter().any(|attr| doc_attrs.contains_key(attr)),
            _ => attrs.iter().all(|attr| doc_attrs.contains_key(attr)),
        };

        if negate { !result } else { result }
    }

    pub(super) fn evaluate(&self, attributes: &DocumentAttributes) -> bool {
        match &self.condition {
            Condition::Ifdef(condition) => Self::evaluate_attributes(
                &condition.attributes,
                condition.operation.as_ref(),
                attributes,
                false,
            ),
            Condition::Ifndef(condition) => Self::evaluate_attributes(
                &condition.attributes,
                condition.operation.as_ref(),
                attributes,
                true,
            ),
            Condition::AsciidoctorEval(expression) => expression.evaluate(attributes),
            Condition::Ifeval(ifeval) => ifeval.evaluate(attributes),
            Condition::Unevaluable(_) => false,
        }
    }

    pub(super) fn is_true(&self, attributes: &DocumentAttributes, content: &mut String) -> bool {
        let is_true = self.evaluate(attributes);
        if is_true && let Some(if_content) = &self.content {
            content.push_str(if_content);
        }
        is_true
    }

    pub(super) fn has_inline_content(&self) -> bool {
        self.content.is_some()
    }

    pub(super) fn inline_content(&self) -> Option<&'input str> {
        self.content
    }

    /// The include directive held by a single-line conditional. Asciidoctor runs
    /// no other directive there.
    pub(super) fn inline_include(&self) -> Option<&'input str> {
        self.content
            .map(str::trim_end)
            .filter(|content| super::has_include_directive_shape(content))
    }

    fn attribute_condition(&self) -> Option<&AttributeCondition<'_>> {
        match &self.condition {
            Condition::Ifdef(condition) | Condition::Ifndef(condition) => Some(condition),
            Condition::Ifeval(_) | Condition::AsciidoctorEval(_) => None,
            Condition::Unevaluable(condition) => condition.as_ref(),
        }
    }
}

impl Endif<'_> {
    #[tracing::instrument(level = "trace", skip_all)]
    pub(super) fn closes(&self, conditional: &Conditional<'_>) -> bool {
        match (&self.condition, conditional.attribute_condition()) {
            (None, _) => true,
            (Some(endif), Some(opening)) => endif.matches(opening),
            (Some(_), None) => false,
        }
    }
}

impl EvalCondition<'_> {
    fn evaluate(&self, attributes: &DocumentAttributes) -> bool {
        let left = self.left.expand(attributes);
        let right = self.right.expand(attributes);
        let a = self.left.text(&left);
        let b = self.right.text(&right);
        match (self.left.number(a), self.right.number(b)) {
            (Some(x), Some(y)) => self.operator.compare(Some(x.compare(&y))),
            (None, None) => self.operator.compare(Some(a.cmp(b))),
            // Mixed equality uses the author's text, including leading and
            // trailing zeros. Mixed ordering is always false.
            _ => self.operator.equality(a == b),
        }
    }
}

impl<'a> Operand<'a> {
    fn expand(&self, attributes: &DocumentAttributes) -> Cow<'a, str> {
        match self {
            Self::Quoted(s) | Self::Bare(s) => attributes.substitute_attributes(s),
        }
    }

    fn text<'v>(&self, value: &'v str) -> &'v str {
        match self {
            Self::Quoted(_) => value,
            Self::Bare(_) => value.trim(),
        }
    }

    fn number<'v>(&self, text: &'v str) -> Option<Decimal<'v>> {
        match self {
            Self::Quoted(_) => None,
            Self::Bare(_) => Decimal::parse(text),
        }
    }
}

/// Normalized digit slices keep comparisons exact at any precision.
struct Decimal<'a> {
    negative: bool,
    whole: &'a str,
    fraction: &'a str,
}

impl<'a> Decimal<'a> {
    fn parse(text: &'a str) -> Option<Self> {
        let unsigned = text.strip_prefix('-').unwrap_or(text);
        let (whole, fraction) = match unsigned.split_once('.') {
            Some((_, "")) => return None,
            Some(parts) => parts,
            None => (unsigned, ""),
        };
        if whole.is_empty()
            || !whole
                .bytes()
                .chain(fraction.bytes())
                .all(|b| b.is_ascii_digit())
        {
            return None;
        }
        let whole = whole.trim_start_matches('0');
        let fraction = fraction.trim_end_matches('0');
        Some(Self {
            negative: text.starts_with('-') && !(whole.is_empty() && fraction.is_empty()),
            whole,
            fraction,
        })
    }

    fn compare(&self, other: &Self) -> Ordering {
        if self.negative != other.negative {
            return other.negative.cmp(&self.negative);
        }
        // Once trailing zeros are gone, a longer fraction sharing a prefix
        // always contributes a strictly positive remainder.
        let magnitude = self
            .whole
            .len()
            .cmp(&other.whole.len())
            .then_with(|| self.whole.cmp(other.whole))
            .then_with(|| self.fraction.cmp(other.fraction));
        if self.negative {
            magnitude.reverse()
        } else {
            magnitude
        }
    }
}

#[tracing::instrument(level = "trace", skip_all, fields(line_number = line_number, current_offset = current_offset))]
pub(super) fn parse_line<'input>(
    mode: CompatibilityMode,
    line: &'input str,
    line_number: usize,
    current_offset: usize,
    file_parent: Option<&Path>,
) -> Result<Conditional<'input>, Error> {
    let result = if line.starts_with("ifeval::") {
        match mode {
            CompatibilityMode::Asciidoctor => asciidoctor::parse(line),
            CompatibilityMode::Draft => conditional_parser::ifeval(line).ok(),
        }
    } else {
        conditional_parser::conditional(line).ok()
    };
    result.ok_or_else(|| {
        Error(Detail::InvalidConditionalDirective(Box::new(
            SourceLocation {
                file: file_parent.map(Path::to_path_buf),
                location: Location::point(Position::from_line_col(line_number, 1)),
            },
        )))
    })
}

#[tracing::instrument(level = "trace", skip_all, fields(line_number = line_number, current_offset = current_offset))]
pub(super) fn parse_endif<'input>(
    line: &'input str,
    line_number: usize,
    current_offset: usize,
    file_parent: Option<&Path>,
) -> Result<Endif<'input>, Error> {
    conditional_parser::endif(line).map_err(|_| {
        Error(Detail::InvalidConditionalDirective(Box::new(
            SourceLocation {
                file: file_parent.map(Path::to_path_buf),
                location: Location::point(Position::from_line_col(line_number, 1)),
            },
        )))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ifdef_single_attribute() -> Result<(), Error> {
        let line = "ifdef::attribute[]";
        let conditional = parse_line(CompatibilityMode::Draft, line, 1, 0, None)?;
        assert!(
            matches!(conditional, Conditional { condition: Condition::Ifdef(condition), content: None } if condition.attributes == vec!["attribute"] && condition.operation.is_none())
        );
        Ok(())
    }

    #[test]
    fn test_ifdef_or_attributes() -> Result<(), Error> {
        let line = "ifdef::attr1,attr2[]";
        let conditional = parse_line(CompatibilityMode::Draft, line, 1, 0, None)?;
        assert!(
            matches!(conditional, Conditional { condition: Condition::Ifdef(condition), content: None } if condition.attributes == vec!["attr1", "attr2"] && condition.operation == Some(Operation::Or))
        );
        Ok(())
    }

    #[test]
    fn test_ifdef_and_attributes() -> Result<(), Error> {
        let line = "ifdef::attr1+attr2[]";
        let conditional = parse_line(CompatibilityMode::Draft, line, 1, 0, None)?;
        assert!(
            matches!(conditional, Conditional { condition: Condition::Ifdef(condition), content: None } if condition.attributes == vec!["attr1", "attr2"] && condition.operation == Some(Operation::And))
        );
        Ok(())
    }

    #[test]
    fn test_ifdef_three_or_attributes() -> Result<(), Error> {
        let conditional = parse_line(
            CompatibilityMode::Draft,
            "ifdef::attr1,attr2,attr3[]",
            1,
            0,
            None,
        )?;
        assert!(
            matches!(conditional, Conditional { condition: Condition::Ifdef(condition), .. } if condition.attributes == vec!["attr1", "attr2", "attr3"] && condition.operation == Some(Operation::Or))
        );
        Ok(())
    }

    #[test]
    fn test_ifdef_three_and_attributes() -> Result<(), Error> {
        let conditional = parse_line(
            CompatibilityMode::Draft,
            "ifdef::attr1+attr2+attr3[]",
            1,
            0,
            None,
        )?;
        assert!(
            matches!(conditional, Conditional { condition: Condition::Ifdef(condition), .. } if condition.attributes == vec!["attr1", "attr2", "attr3"] && condition.operation == Some(Operation::And))
        );
        Ok(())
    }

    #[test]
    fn test_ifdef_rejects_mixed_attribute_operators() {
        assert!(matches!(
            parse_line(
                CompatibilityMode::Draft,
                "ifdef::attr1,attr2+attr3[]",
                1,
                0,
                None
            ),
            Err(Error(Detail::InvalidConditionalDirective(..)))
        ));
    }

    #[test]
    fn test_ifndef() -> Result<(), Error> {
        let line = "ifndef::attribute[]";
        let conditional = parse_line(CompatibilityMode::Draft, line, 1, 0, None)?;
        assert!(
            matches!(conditional, Conditional { condition: Condition::Ifndef(condition), content: None } if condition.attributes == vec!["attribute"] && condition.operation.is_none())
        );
        Ok(())
    }

    #[test]
    fn effective_defaults_are_defined_for_conditionals() -> Result<(), Error> {
        let attributes = DocumentAttributes::default();
        let defined = parse_line(
            CompatibilityMode::Draft,
            "ifdef::max-include-depth[]",
            1,
            0,
            None,
        )?;
        let undefined = parse_line(
            CompatibilityMode::Draft,
            "ifndef::max-include-depth[]",
            1,
            0,
            None,
        )?;

        assert!(defined.is_true(&attributes, &mut String::new()));
        assert!(!undefined.is_true(&attributes, &mut String::new()));
        Ok(())
    }

    #[test]
    fn ifeval_uses_typed_default_text_presentation() -> Result<(), Error> {
        let conditional = parse_line(
            CompatibilityMode::Draft,
            "ifeval::[{max-include-depth} == 64]",
            1,
            0,
            None,
        )?;

        assert!(conditional.is_true(&DocumentAttributes::default(), &mut String::new()));

        let mut attributes = DocumentAttributes::default();
        assert!(
            attributes
                .set("max-include-depth".into(), "03".into())
                .is_ok()
        );
        let explicit_condition = parse_line(
            CompatibilityMode::Draft,
            "ifeval::[{max-include-depth} == 3]",
            1,
            0,
            None,
        )?;
        assert!(explicit_condition.is_true(&attributes, &mut String::new()));
        Ok(())
    }

    #[test]
    fn ifeval_does_not_evaluate_arithmetic() -> Result<(), Error> {
        let line = "ifeval::[1 + 1 == 2]";
        let conditional = parse_line(CompatibilityMode::Draft, line, 1, 0, None)?;
        assert!(
            matches!(&conditional, Conditional { condition: Condition::Ifeval(ifeval), content: None } if ifeval.left == Operand::Bare("1 + 1") && ifeval.operator == Operator::Equal && ifeval.right == Operand::Bare("2"))
        );

        for expression in ["1 + 1 == 2", "7 / 2 == 3"] {
            assert!(
                !evaluate_ifeval(expression, &DocumentAttributes::default())?,
                "{expression}"
            );
        }
        // Text operands compare as written, not by their arithmetic value.
        assert!(!evaluate_ifeval(
            "1+1 == 1 + 1",
            &DocumentAttributes::default()
        )?);

        let mut attributes = DocumentAttributes::default();
        assert!(attributes.set("power".into(), "2^10".into()).is_ok());
        assert!(!evaluate_ifeval("{power} > 1000", &attributes)?);
        assert!(evaluate_ifeval("{power} == 2^10", &attributes)?);
        Ok(())
    }

    #[test]
    fn test_ifeval_str_equality() -> Result<(), Error> {
        let line = "ifeval::['ASDF' == ASDF]";
        let conditional = parse_line(CompatibilityMode::Draft, line, 1, 0, None)?;
        assert!(
            matches!(&conditional, Conditional { condition: Condition::Ifeval(ifeval), content: None } if ifeval.left == Operand::Quoted("ASDF") && ifeval.operator == Operator::Equal && ifeval.right == Operand::Bare("ASDF"))
        );
        assert!(conditional.is_true(&DocumentAttributes::default(), &mut String::new()));
        Ok(())
    }

    #[test]
    fn test_ifeval_greater_than_string_vs_number() -> Result<(), Error> {
        let line = "ifeval::['1+1' >= 2]";
        let conditional = parse_line(CompatibilityMode::Draft, line, 1, 0, None)?;
        assert!(
            matches!(&conditional, Conditional { condition: Condition::Ifeval(ifeval), content: None } if ifeval.left == Operand::Quoted("1+1") && ifeval.operator == Operator::GreaterThanOrEqual && ifeval.right == Operand::Bare("2"))
        );

        assert!(!conditional.is_true(&DocumentAttributes::default(), &mut String::new()));
        Ok(())
    }

    #[test]
    fn quoted_ifeval_rejects_invalid_directives_without_panicking() {
        for line in [
            "ifeval::[max(1, 9) == 9]",
            "ifeval::[\"<tag>\" \"<tag>\"]",
            "ifeval::[\"<tag>\" ==]",
            "ifeval::[\"<tag>\" == \"<tag>\"] trailing",
            "ifeval::[\"<tag> == \"<tag>\"]",
            "ifeval::[' == ']",
        ] {
            assert!(
                matches!(
                    parse_line(CompatibilityMode::Draft, line, 1, 0, None),
                    Err(Error(Detail::InvalidConditionalDirective(..)))
                ),
                "unexpected result for {line:?}"
            );
        }
    }

    #[test]
    fn quoted_ifeval_uses_text_for_mixed_equality() -> Result<(), Error> {
        let attributes = DocumentAttributes::default();
        assert!(!evaluate_ifeval("'2' > 1", &attributes)?);
        assert!(evaluate_ifeval("'true' == true", &attributes)?);
        Ok(())
    }

    fn evaluate_ifeval(expression: &str, attributes: &DocumentAttributes) -> Result<bool, Error> {
        Ok(parse_line(
            CompatibilityMode::Draft,
            &format!("ifeval::[{expression}]"),
            1,
            0,
            None,
        )?
        .is_true(attributes, &mut String::new()))
    }

    #[rstest::rstest]
    #[case::equal_beyond_f64_precision("9007199254740992 == 9007199254740993", false)]
    #[case::not_equal_beyond_f64_precision("9007199254740992 != 9007199254740993", true)]
    #[case::less_beyond_f64_precision("9007199254740992 < 9007199254740993", true)]
    #[case::negative_beyond_f64_precision("-9007199254740993 < -9007199254740992", true)]
    #[case::near_i64_max("9223372036854775807 == 9223372036854775806", false)]
    #[case::beyond_i64("18446744073709551616 == 18446744073709551617", false)]
    #[case::integer_float_not_rounded("9007199254740993 == 9007199254740992.0", false)]
    #[case::integer_above_float("9007199254740993 > 9007199254740992.0", true)]
    #[case::float_below_integer("9007199254740992.0 < 9007199254740993", true)]
    #[case::integer_equals_float("2 == 2.0", true)]
    #[case::negative_zero("-0.0 == 0", true)]
    #[case::integer_below_fraction("2 < 2.5", true)]
    #[case::negative_integer_above_fraction("-2 > -2.5", true)]
    #[case::fraction_below_integer("1.5 < 2", true)]
    fn ifeval_compares_numbers_exactly(
        #[case] expression: &str,
        #[case] expected: bool,
    ) -> Result<(), Error> {
        assert_eq!(
            evaluate_ifeval(expression, &DocumentAttributes::default())?,
            expected,
            "{expression}"
        );
        Ok(())
    }

    #[test]
    fn ifeval_compares_attribute_integers_exactly() -> Result<(), Error> {
        let mut attributes = DocumentAttributes::default();
        assert!(
            attributes
                .set("big".into(), "9007199254740993".into())
                .is_ok()
        );
        assert!(!evaluate_ifeval("{big} == 9007199254740992", &attributes)?);
        assert!(evaluate_ifeval("{big} > 9007199254740992", &attributes)?);
        Ok(())
    }

    #[test]
    fn test_ifdef_with_content() -> Result<(), Error> {
        let line = "ifdef::attribute[Some content here]";
        let conditional = parse_line(CompatibilityMode::Draft, line, 1, 0, None)?;
        assert!(
            matches!(conditional, Conditional { condition: Condition::Ifdef(condition), content: Some(content) } if condition.attributes == vec!["attribute"] && condition.operation.is_none() && content == "Some content here")
        );
        Ok(())
    }

    #[test]
    fn inline_content_ends_at_the_last_bracket() -> Result<(), Error> {
        for (line, expected, include) in [
            (
                "ifdef::a[include::part.adoc[]]",
                "include::part.adoc[]",
                Some("include::part.adoc[]"),
            ),
            (
                "ifndef::a[See https://example.org[the site].]",
                "See https://example.org[the site].",
                None,
            ),
            ("ifdef::a[[[anchor]]]", "[[anchor]]", None),
        ] {
            let conditional = parse_line(CompatibilityMode::Draft, line, 1, 0, None)?;
            assert_eq!(conditional.content, Some(expected), "{line}");
            assert_eq!(conditional.inline_include(), include, "{line}");
        }
        Ok(())
    }

    #[test]
    fn test_endif() -> Result<(), Error> {
        let line = "endif::attribute[]";
        let endif = parse_endif(line, 1, 0, None)?;
        assert!(matches!(
            endif.condition,
            Some(AttributeCondition {
                attributes,
                operation: None,
            }) if attributes == ["attribute"]
        ));
        Ok(())
    }

    #[test]
    fn test_endif_no_attribute() -> Result<(), Error> {
        let line = "endif::[]";
        let endif = parse_endif(line, 1, 0, None)?;
        assert_eq!(endif.condition, None);
        Ok(())
    }

    #[test]
    fn test_endif_matches_complete_condition_case_insensitively() -> Result<(), Error> {
        let conditional = parse_line(
            CompatibilityMode::Draft,
            "ifdef::Backend-PDF,Backend-DocBook5[]",
            1,
            0,
            None,
        )?;
        let endif = parse_endif("endif::backend-pdf,backend-docbook5[]", 2, 0, None)?;
        assert!(endif.closes(&conditional));
        Ok(())
    }

    #[test]
    fn test_endif_rejects_partial_or_reordered_condition() -> Result<(), Error> {
        let conditional = parse_line(
            CompatibilityMode::Draft,
            "ifdef::backend-pdf,backend-docbook5[]",
            1,
            0,
            None,
        )?;
        let partial = parse_endif("endif::backend-pdf[]", 2, 0, None)?;
        let reordered = parse_endif("endif::backend-docbook5,backend-pdf[]", 2, 0, None)?;
        let different_operation = parse_endif("endif::backend-pdf+backend-docbook5[]", 2, 0, None)?;
        assert!(!partial.closes(&conditional));
        assert!(!reordered.closes(&conditional));
        assert!(!different_operation.closes(&conditional));
        Ok(())
    }
}
