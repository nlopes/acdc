use std::{error::Error, fs::write};

use acdc_converters_core::{Diagnostics, Options, WarningSource, xref::ReferenceResolution};
use acdc_converters_html::{Converter, HtmlVariant, RenderOptions};
use acdc_parser::{Options as ParserOptions, SafeMode, ast::DocumentRef, parse, parse_file};
use tempfile::tempdir;

fn render(
    document: DocumentRef<'_>,
    options: Options,
    variant: HtmlVariant,
) -> Result<String, Box<dyn Error>> {
    let converter = Converter::new_with_variant(options, ParserOptions::builder(), variant)?;
    let mut output = Vec::new();
    let mut warnings = Vec::new();
    let source = WarningSource::new("html");
    converter.convert_to_writer(
        document,
        &mut output,
        &RenderOptions::default(),
        &mut Diagnostics::new(&source, &mut warnings),
    )?;
    assert!(warnings.is_empty(), "{warnings:?}");
    Ok(String::from_utf8(output)?)
}

#[test]
fn site_references_use_the_originating_include() -> Result<(), Box<dyn Error>> {
    let dir = tempdir()?;
    let main = dir.path().join("main.adoc");
    write(
        &main,
        "= Book\n\ninclude::chapter.adoc[]\n\n[[later,Local]]\nLocal target.\n",
    )?;
    write(dir.path().join("chapter.adoc"), "include::links.adoc[]\n")?;
    write(
        dir.path().join("links.adoc"),
        concat!(
            "See xref:guide/install.adoc#prereqs[] and <<knuth84>>.\n\n",
            "<<later>> and xref:guide/install.adoc#prereqs[*My label*].\n\n",
            "<<unknown>> and xref:other.adoc#part[].\n\n",
            "<<literal>> and <<urlonly>>.\n",
        ),
    )?;
    let parsed = parse_file(
        &main,
        &ParserOptions::builder()
            .with_base_dir(dir.path())
            .with_safe_mode(SafeMode::Safe)
            .build()?,
    )?;
    let defaults = Options::builder().embedded(true).build();
    let options = defaults
        .clone()
        .into_builder()
        .reference_resolver(|xref| {
            let start = xref.location().start();
            let chain = start
                .include_chain()
                .into_iter()
                .flatten()
                .collect::<Vec<_>>();
            assert_eq!(chain, ["chapter.adoc", "links.adoc"]);
            let (url, text) = match xref.target() {
                "guide/install.adoc#prereqs" => {
                    assert!(!xref.target_is_local());
                    if xref.text().is_empty() {
                        assert_eq!((start.line(), start.column()), (1, 5));
                        (None, Some("Prerequisites"))
                    } else {
                        (Some("/install/#prereqs"), Some("Overridden"))
                    }
                }
                "knuth84" => {
                    assert!(xref.target_is_local());
                    (
                        Some("/books?q=\"a\"&b=2#knuth84"),
                        Some("Knuth <1984> & *more*"),
                    )
                }
                "literal" => (None, Some("A &amp; B")),
                "urlonly" => (Some("/url"), None),
                "unknown" | "other.adoc#part" => return None,
                _ => (Some("/unexpected"), Some("Unexpected lookup")),
            };
            Some(ReferenceResolution {
                url: url.map(String::from),
                text: text.map(String::from),
            })
        })
        .build()
        .into_builder()
        .build();
    let document = parsed.document();
    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        let output = render(document, options.clone(), variant)?;
        for expected in [
            r#"<a href="guide/install.html#prereqs">Prerequisites</a>"#,
            r#"<a href="/books?q=&quot;a&quot;&amp;b=2#knuth84">Knuth &lt;1984&gt; &amp; *more*</a>"#,
            r##"<a href="#later">Local</a>"##,
            r#"<a href="/install/#prereqs"><strong>My label</strong></a>"#,
            r##"<a href="#unknown">[unknown]</a>"##,
            r#"<a href="other.html#part">other.html</a>"#,
            r##"<a href="#literal">A &amp;amp; B</a>"##,
            r#"<a href="/url">[urlonly]</a>"#,
        ] {
            assert!(output.contains(expected), "missing {expected} in {output}");
        }
        let original = render(document, defaults.clone(), variant)?;
        assert!(original.contains(r##"<a href="#knuth84">[knuth84]</a>"##));
        assert_eq!(
            original,
            render(
                document,
                defaults
                    .clone()
                    .into_builder()
                    .reference_resolver(|_| None)
                    .build(),
                variant
            )?
        );
    }
    Ok(())
}

#[test]
fn site_references_fill_only_missing_fields() -> Result<(), Box<dyn Error>> {
    let parsed = parse(
        "= Guide\n:relfileprefix: ../\n:relfilesuffix: /\n\n\
         xref:one.adoc#a[] and xref:two.adoc#b[] and xref:two.adoc#b[Chosen].\n\n\
         <<later>> and xref:#[Home].\n\n[[later]]\nTarget.\n",
        &ParserOptions::default(),
    )?;
    let options = Options::builder()
        .reference_resolver(|xref| {
            assert!(
                !xref.target_is_local(),
                "unexpected lookup for {}",
                xref.target()
            );
            let url_only = xref.target() == "one.adoc#a";
            Some(ReferenceResolution {
                url: url_only.then(|| "/published/one#a".into()),
                text: (!url_only).then(|| "Second".into()),
            })
        })
        .build();
    let output = render(parsed.document(), options, HtmlVariant::Standard)?;
    for expected in [
        r#"<a href="/published/one#a">../one/</a>"#,
        r#"<a href="../two/#b">Second</a>"#,
        r#"<a href="../two/#b">Chosen</a>"#,
        r##"<a href="#later">[later]</a>"##,
    ] {
        assert!(output.contains(expected), "missing {expected} in {output}");
    }
    Ok(())
}
