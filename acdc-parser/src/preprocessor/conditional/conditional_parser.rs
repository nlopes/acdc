use super::{
    AttributeCondition, Condition, Conditional, Endif, EvalCondition, EvalValue, Operation,
    Operator,
};

use crate::cursor::{Cursor, SyntaxError};

pub(in crate::preprocessor::conditional) fn conditional(
    input: &str,
) -> Result<Conditional<'_>, SyntaxError> {
    Cursor::parse(input, true, |reader| read_conditional(reader))
}

fn read_conditional<'input>(reader: &mut Cursor<'input>) -> Option<Conditional<'input>> {
    reader
        .attempt(|reader| read_ifdef(reader))
        .or_else(|| reader.attempt(|reader| read_ifndef(reader)))
        .or_else(|| read_ifeval(reader))
}

pub(in crate::preprocessor::conditional) fn endif(input: &str) -> Result<Endif<'_>, SyntaxError> {
    Cursor::parse(input, true, |reader| read_endif(reader))
}

fn read_endif<'input>(reader: &mut Cursor<'input>) -> Option<Endif<'input>> {
    reader.literal("endif::")?;
    let condition = reader.attempt(|reader| read_attribute_condition(reader));
    reader.literal("[]")?;
    Some(Endif { condition })
}

fn read_ifdef<'input>(reader: &mut Cursor<'input>) -> Option<Conditional<'input>> {
    reader.literal("ifdef::")?;
    let condition = read_attribute_condition(reader)?;
    reader.literal("[")?;
    let content = reader.attempt(|reader| read_content(reader));
    reader.literal("]")?;
    Some({
        Conditional {
            condition: Condition::Ifdef(condition),
            content,
        }
    })
}

fn read_ifndef<'input>(reader: &mut Cursor<'input>) -> Option<Conditional<'input>> {
    reader.literal("ifndef::")?;
    let condition = read_attribute_condition(reader)?;
    reader.literal("[")?;
    let content = reader.attempt(|reader| read_content(reader));
    reader.literal("]")?;
    Some({
        Conditional {
            condition: Condition::Ifndef(condition),
            content,
        }
    })
}

fn read_ifeval<'input>(reader: &mut Cursor<'input>) -> Option<Conditional<'input>> {
    reader.literal("ifeval::[")?;
    let left = read_eval_value(reader)?;
    let operator = read_operator(reader)?;
    let right = read_eval_value(reader)?;
    reader.literal("]")?;
    Some({
        // Keep operands as text until attribute substitution determines their types.
        Conditional {
            condition: Condition::Ifeval(EvalCondition {
                left: EvalValue::String(left),
                operator,
                right: EvalValue::String(right),
            }),
            content: None,
        }
    })
}

pub(in crate::preprocessor::conditional) fn attribute_condition(
    input: &str,
) -> Result<AttributeCondition<'_>, SyntaxError> {
    Cursor::parse(input, true, |reader| read_attribute_condition(reader))
}

fn read_attribute_condition<'input>(
    reader: &mut Cursor<'input>,
) -> Option<AttributeCondition<'input>> {
    reader
        .attempt(|reader| {
            let first = read_name(reader)?;
            let rest = reader.collect(1, usize::MAX, |reader| {
                reader.literal(",")?;
                read_name(reader)
            })?;
            Some({
                let mut attributes = Vec::with_capacity(rest.len() + 1);
                attributes.push(first);
                attributes.extend(rest);
                AttributeCondition::new(attributes, Some(Operation::Or))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                let first = read_name(reader)?;
                let rest = reader.collect(1, usize::MAX, |reader| {
                    reader.literal("+")?;
                    read_name(reader)
                })?;
                Some({
                    let mut attributes = Vec::with_capacity(rest.len() + 1);
                    attributes.push(first);
                    attributes.extend(rest);
                    AttributeCondition::new(attributes, Some(Operation::And))
                })
            })
        })
        .or_else(|| {
            let name = read_name(reader)?;
            Some(AttributeCondition::new(vec![name], None))
        })
}

fn read_eval_value(reader: &mut Cursor<'_>) -> Option<String> {
    reader
        .attempt(|reader| {
            let n = reader.capture(|reader| {
                reader.skip(0, usize::MAX, |reader| {
                    reader.character(|c| matches!(c, ' ' | '\t'), "[' ' | '\\t']")
                })?;
                reader
                    .attempt(|reader| {
                        reader.literal("\"")?;
                        reader.skip(0, usize::MAX, |reader| {
                            reader.absent(|reader| reader.literal("\""))?;
                            reader.any()?;
                            Some(())
                        })?;
                        reader.literal("\"")?;
                        Some(())
                    })
                    .or_else(|| {
                        reader.literal("'")?;
                        reader.skip(0, usize::MAX, |reader| {
                            reader.absent(|reader| reader.literal("'"))?;
                            reader.any()?;
                            Some(())
                        })?;
                        reader.literal("'")?;
                        Some(())
                    })?;
                reader.skip(0, usize::MAX, |reader| {
                    reader.character(|c| matches!(c, ' ' | '\t'), "[' ' | '\\t']")
                })?;
                Some(())
            })?;
            reader.ahead(|reader| {
                reader
                    .attempt(|reader| read_operator(reader).map(|_| ()))
                    .or_else(|| reader.literal("]"))
            })?;
            Some(n.trim().to_string())
        })
        .or_else(|| {
            let n = reader.capture(|reader| {
                reader.skip(1, usize::MAX, |reader| {
                    reader.absent(|reader| read_operator(reader))?;
                    reader.absent(|reader| reader.character(|c| matches!(c, ']'), "[']']"))?;
                    reader.any()?;
                    Some(())
                })
            })?;
            Some(n.trim().to_string())
        })
}

fn read_operator(reader: &mut Cursor<'_>) -> Option<Operator> {
    reader
        .attempt(|reader| {
            reader.literal("==")?;
            Some(Operator::Equal)
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.literal("!=")?;
                Some(Operator::NotEqual)
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.literal("<=")?;
                Some(Operator::LessThanOrEqual)
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.literal(">=")?;
                Some(Operator::GreaterThanOrEqual)
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.literal("<")?;
                Some(Operator::LessThan)
            })
        })
        .or_else(|| {
            reader.literal(">")?;
            Some(Operator::GreaterThan)
        })
}

fn read_name_match(reader: &mut Cursor<'_>) -> Option<()> {
    reader.skip(1, usize::MAX, |reader| {
        reader.absent(|reader| {
            reader.character(|c| matches!(c, '[' | ',' | '+'), "['[' | ',' | '+']")
        })?;
        reader.any()?;
        Some(())
    })
}

fn read_name<'input>(reader: &mut Cursor<'input>) -> Option<&'input str> {
    reader.capture(|reader| read_name_match(reader))
}

fn read_content<'input>(reader: &mut Cursor<'input>) -> Option<&'input str> {
    reader.capture(|reader| {
        reader.skip(1, usize::MAX, |reader| {
            reader.absent(|reader| reader.literal("]"))?;
            reader.any()?;
            Some(())
        })
    })
}
