use acdc_parser::{
    CompatibilityMode, Options,
    ast::{InlineKind, InlineRef},
    parse_inline,
};
use serde_json::Value;

type TestError = Box<dyn std::error::Error>;

fn is_macro(inline: InlineRef<'_>) -> bool {
    matches!(
        inline.kind(),
        InlineKind::Footnote(_)
            | InlineKind::Icon(_)
            | InlineKind::Image(_)
            | InlineKind::KeyboardShortcut(_)
            | InlineKind::Button(_)
            | InlineKind::MenuPath(_)
            | InlineKind::UrlMacro(_)
            | InlineKind::Link(_)
            | InlineKind::Mailto(_)
            | InlineKind::Autolink(_)
            | InlineKind::CrossReference(_)
            | InlineKind::Passthrough(_)
            | InlineKind::Stem(_)
            | InlineKind::IndexTerm(_)
    )
}

#[rstest::rstest]
#[case("footnote:note[Body.]")]
#[case("icon:heart[alt=Alt,title=Tooltip,role=large]")]
#[case("image:photo.png[Alt,title=Tooltip,width=40,role=large]")]
#[case("kbd:[Ctrl+C]")]
#[case("btn:[Save]")]
#[case("menu:File[Open > Recent]")]
#[case("https://example.com[Label]")]
#[case("link:manual.html[Label,title=Tooltip]")]
#[case("mailto:team@example.com[Team,Subject,Body]")]
#[case("<https://example.com>")]
#[case("https://example.com")]
#[case("xref:chapter[Label]")]
#[case("stem:[x^2]")]
#[case("indexterm:[Primary,Secondary]")]
#[case(r"pass:m[pass:[<b>Raw</b>\]]")]
#[case(r"pass:m[pass:[\]]")]
#[case(r"pass:m[pass:q[*Formatted*\]]")]
#[case("mailto:team@example.com[Team,\"\",\"\"]")]
#[case("mailto:team@example.com[Team]")]
fn macro_json_agrees_with_typed_reads(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[case] source: &str,
) -> Result<(), TestError> {
    let parsed = parse_inline(
        source,
        &Options::builder()
            .with_compatibility_mode(mode)
            .with_attribute("experimental", true)
            .build()?,
    )?;
    let content = parsed.content();
    let inlines = content.inlines().collect::<Vec<_>>();
    let [node] = inlines.as_slice() else {
        return Err(format!("expected one macro for {source}: {inlines:?}").into());
    };
    assert!(is_macro(*node), "uncovered macro family: {source}");
    let native = serde_json::to_value(content)?;
    let [expected] = native.as_array().map(Vec::as_slice).unwrap_or_default() else {
        return Err(format!("expected one native node for {source}: {native}").into());
    };
    if let InlineKind::Autolink(autolink) = node.kind() {
        assert_eq!(
            expected.get("bracketed").and_then(Value::as_bool),
            autolink.is_bracketed().then_some(true)
        );
    }
    if let InlineKind::Passthrough(pass) = node.kind() {
        let substitutions = pass.substitutions().collect::<Vec<_>>();
        assert_eq!(expected.get("text").and_then(Value::as_str), pass.text());
        if !substitutions.is_empty() {
            assert_eq!(
                expected.get("substitutions"),
                Some(&serde_json::to_value(&substitutions)?)
            );
        }
    }
    Ok(())
}
