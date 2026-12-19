//! Ruby Asciidoctor 2.0.26 reader.rb, `preprocess_conditional_directive`
//! and `resolve_expr_val`. These coercions apply only inside ifeval.
use std::{borrow::Cow, cmp::Ordering};

use super::{Condition, Conditional, Operator};
use crate::{
    DocumentAttributeValue, DocumentAttributes, model::substitution::substitute_attributes,
};

#[derive(Debug)]
pub(super) struct Expression<'a> {
    left: &'a str,
    operator: Operator,
    right: &'a str,
}

/// `ConditionalDirectiveRx` requires a non-space target (or no target) and
/// a closing bracket at the end of the line.
pub(in crate::preprocessor) fn directive_parts(line: &str) -> Option<(&str, &str)> {
    let (_, body) = line.split_once("::")?;
    let (target, expression) = body.strip_suffix(']')?.split_once('[')?;
    if target.bytes().any(|byte| byte.is_ascii_whitespace()) {
        return None;
    }
    Some((target, expression))
}

pub(in crate::preprocessor) fn rejection(line: &str) -> Option<&'static str> {
    let (target, expression) = directive_parts(line)?;
    Some(if !target.is_empty() {
        "malformed preprocessor directive - target not permitted on ifeval"
    } else if expression.is_empty() {
        "malformed preprocessor directive - missing expression in ifeval"
    } else {
        "malformed preprocessor directive - invalid expression in ifeval"
    })
}

pub(super) fn parse(line: &str) -> Option<Conditional<'_>> {
    let source = line
        .strip_prefix("ifeval::[")?
        .strip_suffix(']')?
        .trim_ascii();
    // EvalExpressionRx uses a nonempty, reluctant left operand. Even an
    // operator inside quotes can be the first match.
    for (index, ch) in source.char_indices().skip(1) {
        let rest = &source[index..];
        let (operator, width) = match ch {
            '=' if rest.starts_with("==") && rest.len() > 2 => (Operator::Equal, 2),
            '!' if rest.starts_with("!=") && rest.len() > 2 => (Operator::NotEqual, 2),
            '<' if rest.starts_with("<=") && rest.len() > 2 => (Operator::LessThanOrEqual, 2),
            '>' if rest.starts_with(">=") && rest.len() > 2 => (Operator::GreaterThanOrEqual, 2),
            '<' if rest.len() > 1 => (Operator::LessThan, 1),
            '>' if rest.len() > 1 => (Operator::GreaterThan, 1),
            _ => continue,
        };
        return Some(Conditional {
            condition: Condition::AsciidoctorEval(Expression {
                left: source[..index].trim_end_matches(' '),
                operator,
                right: rest[width..].trim_start_matches(' '),
            }),
            content: None,
        });
    }
    None
}

impl Expression<'_> {
    pub(super) fn evaluate(&self, attributes: &DocumentAttributes) -> bool {
        let left = resolve(self.left, attributes);
        let right = resolve(self.right, attributes);
        let order = match (&left, &right) {
            (Value::Text(a), Value::Text(b)) => Some(a.cmp(b)),
            (Value::Integer(a), Value::Integer(b)) => Some(compare_integers(a, b)),
            (Value::Float(a), Value::Float(b)) => a.partial_cmp(b),
            (Value::Integer(a), Value::Float(b)) => Some(compare_float(a, *b)),
            (Value::Float(a), Value::Integer(b)) => Some(compare_float(b, *a).reverse()),
            // Booleans and nil support equality but no ordering in Ruby.
            (Value::Boolean(a), Value::Boolean(b)) => return self.operator.equality(a == b),
            (Value::Nil, Value::Nil) => return self.operator.equality(true),
            _ => None,
        };
        self.operator.compare(order)
    }
}

enum Value<'a> {
    Text(Cow<'a, str>),
    Boolean(bool),
    Nil,
    Integer(Cow<'a, str>),
    Float(f64),
}

fn resolve<'a>(operand: &'a str, attributes: &DocumentAttributes) -> Value<'a> {
    // Ruby slices from index 1 for length - 1, retaining the closing quote.
    let quoted = (operand.starts_with('"') && operand.ends_with('"'))
        || (operand.starts_with('\'') && operand.ends_with('\''));
    let text = if quoted { &operand[1..] } else { operand };
    let empty = DocumentAttributeValue::presence();
    let value = substitute_attributes(text, attributes.reference_mode(), |name| {
        Some(attributes.get(name).unwrap_or(&empty))
    });
    if quoted {
        return Value::Text(value);
    }
    match value.as_ref() {
        "" => Value::Nil,
        "true" => Value::Boolean(true),
        "false" => Value::Boolean(false),
        s if s.trim_ascii().is_empty() => Value::Text(Cow::Borrowed(" ")),
        _ => numeric(value),
    }
}

// String#to_i and String#to_f stop at the first unrecognized suffix.
// Underscores are separators only between consecutive digits.
fn digits(text: &str) -> usize {
    let bytes = text.as_bytes();
    let mut end = 0;
    while bytes.get(end).is_some_and(u8::is_ascii_digit) {
        end += 1;
        if bytes.get(end) == Some(&b'_') && bytes.get(end + 1).is_some_and(u8::is_ascii_digit) {
            end += 1;
        }
    }
    end
}

fn numeric(value: Cow<'_, str>) -> Value<'_> {
    let text = value.trim_ascii_start();
    let unsigned = text.strip_prefix(['-', '+']).unwrap_or(text);
    let whole = digits(unsigned);
    let mut end = text.len() - unsigned.len() + whole;
    if !text.contains('.') {
        if whole == 0 {
            return Value::Integer(Cow::Borrowed("0"));
        }
        if end == value.len() && !text.contains('_') {
            return Value::Integer(value);
        }
        return Value::Integer(Cow::Owned(text[..end].replace('_', "")));
    }
    if text[end..].starts_with('.') {
        end += 1;
        end += digits(&text[end..]);
    }
    if let Some(exponent) = text[end..].strip_prefix(['e', 'E']) {
        let exponent = exponent.strip_prefix(['-', '+']).unwrap_or(exponent);
        let count = digits(exponent);
        if count > 0 {
            end = text.len() - exponent.len() + count;
        }
    }
    let prefix = &text[..end];
    let number = if prefix.contains('_') {
        prefix.replace('_', "").parse()
    } else {
        prefix.parse()
    };
    Value::Float(number.unwrap_or(0.0))
}

fn integer_parts(value: &str) -> (bool, &str) {
    let digits = value
        .trim_ascii_start()
        .trim_start_matches(['-', '+'])
        .trim_start_matches('0');
    (
        value.trim_ascii_start().starts_with('-') && !digits.is_empty(),
        digits,
    )
}

fn compare_integers(left: &str, right: &str) -> Ordering {
    let (a_neg, a) = integer_parts(left);
    let (b_neg, b) = integer_parts(right);
    let magnitude = a.len().cmp(&b.len()).then_with(|| a.cmp(b));
    b_neg.cmp(&a_neg).then(if a_neg {
        magnitude.reverse()
    } else {
        magnitude
    })
}

fn compare_float(integer: &str, float: f64) -> Ordering {
    if float.is_infinite() {
        return if float.is_sign_positive() {
            Ordering::Less
        } else {
            Ordering::Greater
        };
    }
    // Printing the exact integral part bounds the temporary to 310 bytes,
    // even when the integer operand has thousands of digits.
    compare_integers(integer, &format!("{:.0}", float.trunc())).then_with(|| {
        0.0_f64
            .partial_cmp(&float.fract())
            .unwrap_or(Ordering::Equal)
    })
}
