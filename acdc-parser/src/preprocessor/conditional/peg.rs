use super::{
    AttributeCondition, Condition, Conditional, Endif, EvalCondition, Operand, Operation, Operator,
};

peg::parser! {
    pub(super) grammar conditional_parser() for str {
        pub(in crate::preprocessor::conditional) rule conditional() -> Conditional<'input>
            = ifdef() / ifndef()

        pub(in crate::preprocessor::conditional) rule endif() -> Endif<'input>
            = "endif::" condition:attribute_condition()? "[]" {
                Endif {
                    condition
                }
            }

        rule ifdef() -> Conditional<'input>
            = "ifdef::" condition:attribute_condition() "[" content:content()? "]" {
                Conditional {
                    condition: Condition::Ifdef(condition),
                    content,
                }
            }

        rule ifndef() -> Conditional<'input>
            = "ifndef::" condition:attribute_condition() "[" content:content()? "]" {
                Conditional {
                    condition: Condition::Ifndef(condition),
                    content,
                }
            }

        pub(in crate::preprocessor::conditional) rule ifeval() -> Conditional<'input>
            = "ifeval::" (!"[" [_])* "[" ws() left:eval_value() ws() operator:operator() ws() right:eval_value() ws() "]" {
                Conditional {
                    condition: Condition::Ifeval(EvalCondition { left, operator, right }),
                    content: None,
                }
            }

        pub(in crate::preprocessor::conditional) rule attribute_condition() -> AttributeCondition<'input>
            = first:name() rest:("," name:name() { name })+ {
                let mut attributes = Vec::with_capacity(rest.len() + 1);
                attributes.push(first);
                attributes.extend(rest);
                AttributeCondition::new(attributes, Some(Operation::Or))
            }
        / first:name() rest:("+" name:name() { name })+ {
                let mut attributes = Vec::with_capacity(rest.len() + 1);
                attributes.push(first);
                attributes.extend(rest);
                AttributeCondition::new(attributes, Some(Operation::And))
            }
        / name:name() { AttributeCondition::new(vec![name], None) }

        rule ws() = [' ' | '\t']*

        // SDR-9 delimits both operands before expanding any references.
        // Only the last closing bracket belongs to the directive.
        rule eval_value() -> Operand<'input>
            = "\"" text:$((!"\"" [_])*) "\"" { Operand::Quoted(text) }
            / "'" text:$((!"'" [_])*) "'" { Operand::Quoted(text) }
            / !("'" / "\"") text:$((!operator() !("]" ![_]) !['&' | '|' | '(' | ')'] [_])+) {
                Operand::Bare(text.trim_end_matches([' ', '\t']))
            }

        rule operator() -> Operator
        = "==" { Operator::Equal }
        / "!=" { Operator::NotEqual }
        / "<=" { Operator::LessThanOrEqual }
        / ">=" { Operator::GreaterThanOrEqual }
        / "<" { Operator::LessThan }
        / ">" { Operator::GreaterThan }

        rule name_match() = (!['[' | ',' | '+'] [_])+

        rule name() -> &'input str
            = n:$(name_match())  {
                n
            }

        rule content() -> &'input str
            // The last bracket closes the directive, so content can hold others.
            = c:$((!("]" ![_]) [_])+) {
                c
            }
    }
}
