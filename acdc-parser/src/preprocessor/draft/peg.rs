use super::Directive;

peg::parser! {
    pub(super) grammar line() for str {
        pub(in crate::preprocessor::draft) rule classify() -> Directive<'input>
            = "\\" text:$(directive()) { Directive::Escaped(text) }
            / directive()
            / ("def::" / "undef::" / "ifdef::" / "ifndef::" / "ifeval::" / "endif::" / "include::") [_]* { Directive::Malformed }
            / [_]* { Directive::Text }

        rule directive() -> Directive<'input>
            = "def::" name:name() "[" value:body() "]" ![_] { Directive::Define(name, Some(value.trim_ascii())) }
            / "undef::" name:name() "[]" ![_] { Directive::Define(name, None) }
            / ("ifdef::" / "ifndef::") names() "[" body() "]" ![_] { Directive::Conditional }
            / "ifeval::" [^'[']* "[" body() "]" ![_] { Directive::Conditional }
            / "endif::" names()? "[]" ![_] { Directive::End }
            / "include::" [^'[' | ' ' | '\t'] [^'[']* "[" body() "]" ![_] { Directive::Include }

        rule body() -> &'input str = $((!("]" ![_]) [_])*)
        rule names() = name() (("," name())+ / ("+" name())*)
        rule name() -> &'input str
            = $([ 'A'..='Z' | 'a'..='z' | '0'..='9' | '_' ] [ 'A'..='Z' | 'a'..='z' | '0'..='9' | '_' | '-' ]*)
    }
}
