use super::{output_text, run_acdc_in};
use std::error::Error;

type TestResult = Result<(), Box<dyn Error>>;
const SOURCE: &str = ":imagesdir: images\n\n[wavedrom,clock,svg]\n....\nwave body\n....\n";

#[test]
fn diagrams_require_explicit_activation() -> TestResult {
    let dir = tempfile::tempdir()?;
    let output = run_acdc_in(
        dir.path(),
        &["convert", "--stdin", "--embedded"],
        Some(SOURCE),
    )?;
    assert!(output.status.success(), "{}", output_text(&output.stderr));
    assert!(output_text(&output.stdout).contains("wave body"));
    assert!(!dir.path().join("images").exists());
    Ok(())
}

#[cfg(not(feature = "diagram"))]
#[test]
fn diagram_is_unavailable_before_input_is_read() -> TestResult {
    let dir = tempfile::tempdir()?;
    let output = run_acdc_in(
        dir.path(),
        &["convert", "--extension", "diagram", "missing.adoc"],
        None,
    )?;
    assert!(!output.status.success());
    assert!(output_text(&output.stderr).contains("extension `diagram` is not available"));
    Ok(())
}

#[cfg(feature = "diagram")]
#[test]
fn diagram_configuration_requires_activation_and_tools() -> TestResult {
    let dir = tempfile::tempdir()?;
    for (args, expected) in [
        (
            vec!["--extension", "diagram"],
            "requires at least one renderer executable",
        ),
        (
            vec!["--bytefield-svg", "missing"],
            "require --extension diagram",
        ),
        (vec!["--goat", "missing"], "require --extension diagram"),
        (vec!["--pikchr", "missing"], "require --extension diagram"),
        (vec!["--dpic", "missing"], "require --extension diagram"),
        (vec!["--mscgen", "missing"], "require --extension diagram"),
        (
            vec!["--graphviz-dot", "missing"],
            "require --extension diagram",
        ),
        (
            vec!["--wavedrom-cli", "missing"],
            "require --extension diagram",
        ),
        (
            vec!["--extension", "diagram", "--pdf2svg", "missing"],
            "--lualatex",
        ),
    ] {
        let mut command = vec!["convert", "missing.adoc"];
        command.extend(args);
        let output = run_acdc_in(dir.path(), &command, None)?;
        assert!(!output.status.success());
        assert!(
            output_text(&output.stderr).contains(expected),
            "{}",
            output_text(&output.stderr)
        );
    }
    Ok(())
}

#[cfg(all(feature = "diagram", unix))]
mod active {
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt, path::Path, process::Output};

    fn setup(root: &Path) -> TestResult {
        fs::write(
            root.join("renderer"),
            "#!/bin/sh\nprintf '%s' '<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"10\" height=\"10\"><rect width=\"10\" height=\"10\"/></svg>' > \"$4\"\n",
        )?;
        fs::set_permissions(root.join("renderer"), fs::Permissions::from_mode(0o700))?;
        Ok(())
    }

    fn convert(root: &Path, args: &[&str], stdin: Option<&str>) -> std::io::Result<Output> {
        let mut command = vec![
            "convert",
            "--extension",
            "diagram",
            "--wavedrom-cli",
            "./renderer",
            "--fail-on-warnings",
        ];
        command.extend(args);
        run_acdc_in(root, &command, stdin)
    }

    #[test]
    fn blockdiag_block_and_file() -> TestResult {
        tool_sample(
            "blockdiag",
            "--blockdiag",
            "blockdiag { API -> DB; }",
            "svg",
            r#"test "$1" = -a
test "$2" = -o
test "$4" = -Tsvg
test "$5" = -
test "$(cat)" = "$(cat chart.source)"
printf '%s' '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="8"/>' > "$3""#,
        )
    }

    #[test]
    fn seqdiag_block_and_file() -> TestResult {
        tool_sample(
            "seqdiag",
            "--seqdiag",
            "seqdiag { API -> DB; }",
            "svg",
            r#"test "$1" = -a
test "$2" = -o
test "$4" = -Tsvg
test "$5" = -
test "$(cat)" = "$(cat chart.source)"
printf '%s' '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="8"/>' > "$3""#,
        )
    }

    #[test]
    fn actdiag_block_and_file() -> TestResult {
        tool_sample(
            "actdiag",
            "--actdiag",
            "actdiag { start -> finish; }",
            "svg",
            r#"test "$1" = -a
test "$2" = -o
test "$4" = -Tsvg
test "$5" = -
test "$(cat)" = "$(cat chart.source)"
printf '%s' '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="8"/>' > "$3""#,
        )
    }

    #[test]
    fn nwdiag_block_and_file() -> TestResult {
        tool_sample(
            "nwdiag",
            "--nwdiag",
            "nwdiag { network lan { API; DB; } }",
            "svg",
            r#"test "$1" = -a
test "$2" = -o
test "$4" = -Tsvg
test "$5" = -
test "$(cat)" = "$(cat chart.source)"
printf '%s' '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="8"/>' > "$3""#,
        )
    }

    #[test]
    fn packetdiag_block_and_file() -> TestResult {
        tool_sample(
            "packetdiag",
            "--packetdiag",
            "packetdiag { 0-7: Type; 8-15: Size; }",
            "svg",
            r#"test "$1" = -a
test "$2" = -o
test "$4" = -Tsvg
test "$5" = -
test "$(cat)" = "$(cat chart.source)"
printf '%s' '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="8"/>' > "$3""#,
        )
    }

    #[test]
    fn rackdiag_block_and_file() -> TestResult {
        tool_sample(
            "rackdiag",
            "--rackdiag",
            "rackdiag { rack { 1: API; 2: DB; } }",
            "svg",
            r#"test "$1" = -a
test "$2" = -o
test "$4" = -Tsvg
test "$5" = -
test "$(cat)" = "$(cat chart.source)"
printf '%s' '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="8"/>' > "$3""#,
        )
    }

    #[test]
    fn nomnoml_block_and_file() -> TestResult {
        tool_sample(
            "nomnoml",
            "--nomnoml",
            "[Client] -> [Server]",
            "svg",
            r#"test "$#" = 2
test "$(cat "$1")" = "$(cat chart.source)"
printf '%s' '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="8"/>' > "$2""#,
        )
    }

    #[test]
    fn smcat_block_and_file() -> TestResult {
        tool_sample(
            "smcat",
            "--smcat",
            "idle => active;",
            "svg",
            r#"test "$1:$3:$4:$5" = "-o:-T:svg:-"
test "$(cat)" = "$(cat chart.source)"
printf '%s' '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="8"/>' > "$2""#,
        )
    }

    #[test]
    fn dbml_block_and_file() -> TestResult {
        tool_sample(
            "dbml",
            "--dbml-renderer",
            "Table users {\n  id int [pk]\n}",
            "svg",
            r#"test "$#" = 0
test "$(cat)" = "$(cat chart.source)"
printf '%s' '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="8"/>' "#,
        )
    }

    #[test]
    fn graphviz_py_block_and_file() -> TestResult {
        tool_sample(
            "graphviz_py",
            "--graphviz-py",
            "digraph { A -> B }",
            "svg",
            r#"test "$2" = -Tsvg
test "$(cat)" = "$(cat chart.source)"
printf '%s' '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="8"/>' > "${1#-o}""#,
        )
    }

    #[test]
    fn d2_block_and_file() -> TestResult {
        tool_sample(
            "d2",
            "--d2",
            "API -> DB",
            "svg",
            r#"test "$1:$2:$3" = "--browser:false:-"
test "$(cat)" = "$(cat chart.source)"
printf '%s' '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="8"/>' > "$4""#,
        )
    }

    #[test]
    fn shaape_block_and_file() -> TestResult {
        tool_sample(
            "shaape",
            "--shaape",
            "+---+\n| A |\n+---+",
            "svg",
            r#"test "$1:$3:$4:$5" = "-o:-t:svg:-"
test "$(cat)" = "$(cat chart.source)"
printf '%s' '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="8"/>' > "$2""#,
        )
    }

    #[test]
    fn symbolator_block_and_file() -> TestResult {
        tool_sample(
            "symbolator",
            "--symbolator",
            "entity Gate is\n port(a : in bit; q : out bit);\nend Gate;",
            "svg",
            r#"test "$1:$3" = "-i-:-fsvg"
test "$(cat)" = "$(cat chart.source)"
printf '%s' '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="8"/>' > "${2#-o}""#,
        )
    }

    #[test]
    fn pintora_block_and_file() -> TestResult {
        tool_sample(
            "pintora",
            "--pintora",
            "sequenceDiagram\nA->>B: hello",
            "svg",
            r#"test "$1:$2:$4" = "render:-i:-o"
test "$(cat "$3")" = "$(cat chart.source)"
printf '%s' '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="8"/>' > "$5""#,
        )
    }

    #[test]
    fn a2s_block_and_file() -> TestResult {
        tool_sample(
            "a2s",
            "--a2s",
            "+---+\n| A |\n+---+",
            "svg",
            r#"test "$1" = "-o"
cmp - chart.source
printf '%s' '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="8"/>' > "$2""#,
        )
    }

    #[test]
    fn svgbob_block_and_file() -> TestResult {
        tool_sample(
            "svgbob",
            "--svgbob",
            "+---+\n| A |\n+---+",
            "svg",
            r#"test "$1" = "-o"
test "$(cat)" = "$(cat chart.source)"
printf '%s' '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="8"/>' > "$2""#,
        )
    }

    #[test]
    fn syntrax_block_and_file() -> TestResult {
        tool_sample(
            "syntrax",
            "--syntrax",
            "line(\"term\", \"operator\", \"term\")",
            "svg",
            r#"test "$1:$3" = "-i:-o"
test "$(cat "$2")" = "$(cat chart.source)"
printf '%s' '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="8"/>' > "$4""#,
        )
    }

    #[test]
    fn diagrams_block_and_file() -> TestResult {
        tool_sample(
            "diagrams",
            "--diagrams-python",
            "from diagrams import Diagram, Node\nwith Diagram(\"Pipeline\", show=False):\n    Node(\"Input\") >> Node(\"Output\")",
            "svg",
            r#"test "$1:$4" = "-c:svg"
test "$(cat)" = "$(cat chart.source)"
printf '%s' '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="8"/>' > "$3.svg""#,
        )
    }

    #[test]
    fn ditaa_block_and_file() -> TestResult {
        tool_sample(
            "ditaa",
            "--ditaa",
            "+---+\n| A |\n+---+",
            "svg",
            r#"test "$3" = "--svg"
test "$(cat "$1")" = "$(cat chart.source)"
printf '%s' '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="8"/>' > "$2""#,
        )
    }

    #[test]
    fn tape_block_and_file() -> TestResult {
        tool_sample(
            "tape",
            "--vhs",
            "Type \"hello\"\nSleep 50ms",
            "svg",
            r#"test "$2" = "-o"
test "$(cat "$1")" = "$(cat chart.source)"
printf '%s' '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="8"/>' > "$3""#,
        )
    }

    #[test]
    fn gnuplot_block_and_file() -> TestResult {
        tool_sample(
            "gnuplot",
            "--gnuplot",
            "plot sin(x)",
            "svg",
            r#"test "$#" = 0
grep -Fx "set term svg" >/dev/null
printf '%s' '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="8"/>' "#,
        )
    }

    #[test]
    fn umlet_block_and_file() -> TestResult {
        tool_sample(
            "umlet",
            "--umlet",
            "<diagram program=\"umlet\" version=\"15.1\"><zoom_level>10</zoom_level></diagram>",
            "svg",
            r#"test "$1:$2" = "-action=convert:-format=svg"
test "$(cat "${3#-filename=}")" = "$(cat chart.source)"
printf '%s\n' "<!DOCTYPE svg PUBLIC '-//W3C//DTD SVG 1.0//EN' 'http://www.w3.org/TR/2001/REC-SVG-20010904/DTD/svg10.dtd'>" > "${4#-output=}"
printf '%s' '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="8"/>' >> "${4#-output=}""#,
        )
    }

    #[test]
    fn bpmn_block_and_file() -> TestResult {
        tool_sample(
            "bpmn",
            "--bpmn-js",
            "<definitions/>",
            "svg",
            r#"test "$2:$4:$5" = "-o:-t:svg"
test "$(cat "$1")" = "$(cat chart.source)"
printf '%s' '<!-- modeler --><!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd"><svg xmlns="http://www.w3.org/2000/svg" width="16" height="8"/>' > "$3""#,
        )
    }

    #[test]
    fn mermaid_block_and_file() -> TestResult {
        tool_sample(
            "mermaid",
            "--mmdc",
            "graph TD\n  A --> B",
            "svg",
            r#"test "$1:$3" = "-i:-o"
test "$(cat "$2")" = "$(cat chart.source)"
printf '%s' '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="8"/>' > "$4""#,
        )
    }

    #[test]
    fn oxdraw_block_and_file() -> TestResult {
        tool_sample(
            "oxdraw",
            "--oxdraw",
            "graph TD\n  A --> B",
            "svg",
            r#"test "$1:$2:$3:$5:$6:$7" = "--input:-:--output:--output-format:svg:--quiet"
test "$(cat)" = "$(cat chart.source)"
printf '%s' '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="8"/>' > "$4""#,
        )
    }

    #[test]
    fn lilypond_block_and_file() -> TestResult {
        tool_sample(
            "lilypond",
            "--lilypond",
            "\\relative c' { c d e f }",
            "pdf",
            r#"test "$5:$7:$8" = "-o:-f:pdf"
grep -F 'oddFooterMarkup=##f' >/dev/null
printf '%%PDF-1.7
%%%%EOF
' > "$6.cropped.pdf""#,
        )
    }

    #[test]
    fn erd_block_and_file() -> TestResult {
        tool_sample_with(
            "erd",
            "--erd",
            "[Person]\nname {label: \"text\"}",
            "svg",
            r#"test "$1:$3:$4" = "-o:-f:dot"
test "$(cat)" = "$(cat chart.source)"
printf '%s' 'digraph { A -> B }' > "$2""#,
            "",
            &[(
                "--graphviz-dot",
                "./dot",
                r#"test "$2" = -Tsvg
grep -F 'digraph' >/dev/null
printf '%s' '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="8"/>' > "${1#-o}""#,
            )],
        )
    }

    #[test]
    fn penrose_block_and_file() -> TestResult {
        tool_sample_with(
            "penrose",
            "--roger",
            "Set A",
            "svg",
            r#"test "$1:$2:$4:$5:$6" = "trio:-o:--path:/:--trio"
test "$(cat "$7")" = "$(cat chart.source)"
printf '%s' '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="8"/>' > "$3""#,
            ":penrose-domain_file: types.domain\n:penrose-style_file: layout.style\n",
            &[],
        )
    }

    #[test]
    fn plantuml_block_and_file() -> TestResult {
        tool_sample(
            "plantuml",
            "--plantuml",
            "Alice -> Bob: hello",
            "svg",
            r#"grep -F '@startuml' >/dev/null
printf '%s' '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="8"/>' "#,
        )
    }

    #[test]
    fn salt_block_and_file() -> TestResult {
        tool_sample(
            "salt",
            "--plantuml",
            "{\n[OK]\n}",
            "svg",
            r#"grep -F '@startsalt' >/dev/null
printf '%s' '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="8"/>' "#,
        )
    }

    #[test]
    fn vega_block_and_file() -> TestResult {
        tool_sample(
            "vega",
            "--vg2svg",
            "{\"width\":64,\"height\":32,\"marks\":[]}",
            "svg",
            r#"test "$1:$3" = "--base:--header"
test "$(cat)" = "$(cat chart.source)"
printf '%s' '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="8"/>' "#,
        )
    }

    #[test]
    fn vegalite_block_and_file() -> TestResult {
        tool_sample_with(
            "vegalite",
            "--vl2vg",
            "{\"mark\":\"point\",\"data\":{\"values\":[{\"x\":1}]}}",
            "svg",
            r#"test "$#" = 0
cat"#,
            "",
            &[(
                "--vg2svg",
                "./vg2svg",
                r#"test "$1:$3" = "--base:--header"
cat >/dev/null
printf '%s' '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="8"/>' "#,
            )],
        )
    }

    #[test]
    fn meme_block_and_file() -> TestResult {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        fs::write(root.join("photo.jpg"), [0xff, 0xd8, 0xff, 0xd9])?;
        fs::write(
            root.join("doc.adoc"),
            ".Caption\nmeme::photo.jpg[Mixed // case,Bottom,caption,gif,opts=noupcase,font=Sample]",
        )?;
        fs::write(
            root.join("renderer"),
            r#"#!/bin/sh
set -eu
for last; do :; done
case "$last" in
    info:) printf '100 50';;
    */top.png)
        test "${10}" = Sample
        printf '%s\n' "$@" > top-args
        touch "$last";;
    */bottom.png) touch "$last";;
    */output.gif)
        test "$2" != ''
        printf 'GIF89a\001\000\001\000\200\000\000\000\000\000\377\377\377\054\000\000\000\000\001\000\001\000\000\002\002\104\001\000\073' > "$last";;
    *) exit 1;;
esac
"#,
        )?;
        fs::set_permissions(root.join("renderer"), fs::Permissions::from_mode(0o700))?;
        let args = [
            "convert",
            "--extension",
            "diagram",
            "--magick",
            "./renderer",
            "--fail-on-warnings",
            "doc.adoc",
        ];
        let run = run_acdc_in(root, &args, None)?;
        assert!(run.status.success(), "{}", output_text(&run.stderr));
        let html = fs::read_to_string(root.join("doc.html"))?;
        assert!(html.contains(r#"src="caption.gif""#));
        assert!(html.contains("Figure 1. Caption"));
        assert!(fs::read_to_string(root.join("top-args"))?.contains("label:Mixed\ncase"));
        Ok(())
    }

    #[test]
    fn renderer_aliases_and_file_image_dimensions() -> TestResult {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        fs::write(root.join("chart.source"), "diagram text")?;
        fs::write(
            root.join("doc.adoc"),
            "= Charts\n:svgbob-option-scale: 3\n\n[svgbob,scaled,SVG]\n----\nexample\n----\n\nsvgbob::chart.source[LiTeRaL]\n\nbpmn::chart.source[svg,width=37,height=12]",
        )?;
        fs::write(
            root.join("renderer"),
            r#"#!/bin/sh
set -eu
case "$1" in
    -o) test "$3:$4" = "--scale:3"; file=$2;;
    *.bpmn) test "$2" = "-o"; file=$3;;
    *) exit 1;;
esac
printf '%s' '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="8"/>' > "$file"
"#,
        )?;
        fs::set_permissions(root.join("renderer"), fs::Permissions::from_mode(0o700))?;
        let result = run_acdc_in(
            root,
            &[
                "convert",
                "--extension",
                "diagram",
                "--svgbob",
                "./renderer",
                "--bpmn-js",
                "./renderer",
                "--fail-on-warnings",
                "doc.adoc",
            ],
            None,
        )?;
        assert!(result.status.success(), "{}", output_text(&result.stderr));
        let html = fs::read_to_string(root.join("doc.html"))?;
        assert!(html.contains("diagram text"));
        assert!(
            html.contains(r#"src="scaled.svg" alt="scaled" width="16" height="8""#),
            "{html}"
        );
        let image = html
            .lines()
            .find(|line| line.contains(r#"src="chart.svg""#))
            .ok_or("missing file macro image")?;
        assert!(
            image.contains(r#"width="37""#) && image.contains(r#"height="12""#),
            "{image}"
        );
        Ok(())
    }

    fn tool_sample(
        style: &str,
        flag: &str,
        body: &str,
        format: &str,
        renderer: &str,
    ) -> TestResult {
        tool_sample_with(style, flag, body, format, renderer, "", &[])
    }

    fn tool_sample_with(
        style: &str,
        flag: &str,
        body: &str,
        format: &str,
        renderer: &str,
        header: &str,
        companions: &[(&str, &str, &str)],
    ) -> TestResult {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        fs::write(root.join("chart.source"), body)?;
        fs::write(
            root.join("doc.adoc"),
            format!(
                "{header}\n[{style},example,{format}]\n----\n{body}\n----\n\n.File\n{style}::chart.source[{format},alt=Chart]"
            ),
        )?;
        fs::write(
            root.join("renderer"),
            format!("#!/bin/sh\nset -eu\n{renderer}\n"),
        )?;
        fs::set_permissions(root.join("renderer"), fs::Permissions::from_mode(0o700))?;
        let mut args = vec![
            "convert",
            "--extension",
            "diagram",
            flag,
            "./renderer",
            "--fail-on-warnings",
            "doc.adoc",
        ];
        for &(flag, path, script) in companions {
            fs::write(root.join(path), format!("#!/bin/sh\nset -eu\n{script}\n"))?;
            fs::set_permissions(root.join(path), fs::Permissions::from_mode(0o700))?;
            args.extend([flag, path]);
        }
        let run = run_acdc_in(root, &args, None)?;
        assert!(run.status.success(), "{}", output_text(&run.stderr));
        let html = fs::read_to_string(root.join("doc.html"))?;
        for target in ["example", "chart"] {
            assert!(root.join(format!("{target}.{format}")).is_file());
            assert!(html.contains(&format!(r#"src="{target}.{format}""#)));
        }
        assert!(html.contains("Figure 1. File"));
        Ok(())
    }

    #[test]
    fn bytefield_sends_block_and_file_source_to_stdin_and_publishes_svg() -> TestResult {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        fs::create_dir(root.join("fields"))?;
        fs::write(root.join("expected-block.edn"), "(draw-box \"Header\")\n")?;
        fs::write(root.join("fields/payload.edn"), "(draw-box \"Payload\")")?;
        fs::write(
            root.join("doc.adoc"),
            "= Packet\n:imagesdir: images\n\n[bytefield,header]\n....\n(draw-box \"Header\")\n....\n\n.Payload layout\nbytefield::fields/payload.edn[svg,alt=Bytes]",
        )?;
        fs::write(
            root.join("renderer"),
            r#"#!/bin/sh
set -eu
test "$#" = 2
test "$1" = --output
if test -f payload.edn; then
    cmp - payload.edn
else
    cmp - expected-block.edn
fi
printf '%s' '<svg xmlns="http://www.w3.org/2000/svg" width="80" height="24"/>' > "$2"
"#,
        )?;
        fs::set_permissions(root.join("renderer"), fs::Permissions::from_mode(0o700))?;
        let args = [
            "convert",
            "--extension",
            "diagram",
            "--bytefield-svg",
            "./renderer",
            "--fail-on-warnings",
            "doc.adoc",
        ];
        let run = run_acdc_in(root, &args, None)?;
        assert!(run.status.success(), "{}", output_text(&run.stderr));
        let html = fs::read_to_string(root.join("doc.html"))?;
        for (target, alt) in [("header", "header"), ("payload", "Bytes")] {
            assert!(html.contains(&format!(
                r#"src="images/{target}.svg" alt="{alt}" width="80" height="24""#
            )));
            assert!(root.join(format!("images/{target}.svg")).is_file());
        }
        assert!(html.contains("Figure 1. Payload layout"));
        Ok(())
    }

    #[test]
    fn bytefield_rejects_renderer_overrides_and_recovers_from_failure() -> TestResult {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        fs::write(root.join("layout.edn"), "(draw-box \"Type\")")?;
        fs::write(
            root.join("renderer"),
            "#!/bin/sh\nprintf '%s' partial > \"$2\"\nexit 7\n",
        )?;
        fs::set_permissions(root.join("renderer"), fs::Permissions::from_mode(0o700))?;
        fs::write(root.join("layout.svg"), "previous image")?;
        for (source, expected) in [
            ("bytefield::layout.edn[png]", "unsupported bytefield format"),
            (
                "bytefield::layout.edn[bytefield-svg=other]",
                "set the bytefield-svg executable",
            ),
            (
                ":bytefield-svg: other\n\n[bytefield]\n----\n(draw-box)\n----",
                "set the bytefield-svg executable",
            ),
            ("bytefield::layout.edn[]", "bytefield-svg exited"),
        ] {
            fs::write(root.join("doc.adoc"), source)?;
            let run = run_acdc_in(
                root,
                &[
                    "convert",
                    "--extension",
                    "diagram",
                    "--bytefield-svg",
                    "./renderer",
                    "--fail-on-warnings",
                    "doc.adoc",
                ],
                None,
            )?;
            assert!(!run.status.success());
            assert!(
                output_text(&run.stderr).contains(expected),
                "{}",
                output_text(&run.stderr)
            );
            assert_eq!(
                fs::read_to_string(root.join("layout.svg"))?,
                "previous image"
            );
        }
        Ok(())
    }

    #[test]
    fn goat_streams_ascii_and_applies_color_schemes_to_blocks_and_files() -> TestResult {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        fs::create_dir(root.join("charts"))?;
        fs::write(root.join("charts/flow.txt"), "  A -> B\n")?;
        fs::write(
            root.join("doc.adoc"),
            "= GoAT
:goat-svg-color-dark-scheme: white
:goat-svg-color-light-scheme: navy

[goat]
----
  A -> B
----

[goat,svg-color-dark-scheme=gray]
....
  A -> B
....

.External
goat::charts/flow.txt[svg,alt=Route,svg-color-light-scheme=maroon]
",
        )?;
        fs::write(
            root.join("goat"),
            r#"#!/bin/sh
set -eu
test "$#" -eq 4
test "$1" = -sds
test "$3" = -sls
if test -f flow.txt; then
    cmp - flow.txt
    test "$2:$4" = white:maroon
else
    cmp - charts/flow.txt
    test "$4" = navy
fi
printf '<svg xmlns="http://www.w3.org/2000/svg" width="32" height="16"><desc>%s:%s</desc></svg>' "$2" "$4"
"#,
        )?;
        fs::set_permissions(root.join("goat"), fs::Permissions::from_mode(0o700))?;
        let args = [
            "convert",
            "--extension",
            "diagram",
            "--goat",
            "./goat",
            "--fail-on-warnings",
            "doc.adoc",
        ];
        let run = run_acdc_in(root, &args, None)?;
        assert!(run.status.success(), "{}", output_text(&run.stderr));
        let html = fs::read_to_string(root.join("doc.html"))?;
        assert!(html.contains("Figure 1. External"));
        assert!(html.contains(r#"src="flow.svg" alt="Route" width="32" height="16""#));
        let mut images = Vec::new();
        for entry in fs::read_dir(root)? {
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with("goat-") && name.ends_with(".svg") {
                assert!(html.contains(&format!(r#"src="{name}""#)));
                images.push(fs::read_to_string(entry.path())?);
            }
        }
        assert_eq!(images.len(), 2);
        for palette in ["gray:navy", "white:navy"] {
            assert!(images.iter().any(|svg| svg.contains(palette)));
        }
        let previous = fs::read(root.join("flow.svg"))?;
        for (source, expected) in [
            ("goat::charts/flow.txt[png]", "unsupported goat format"),
            (
                "goat::charts/flow.txt[goat=other]",
                "set the goat executable",
            ),
        ] {
            fs::write(root.join("doc.adoc"), source)?;
            let run = run_acdc_in(root, &args, None)?;
            assert!(!run.status.success());
            assert!(output_text(&run.stderr).contains(expected));
            assert_eq!(fs::read(root.join("flow.svg"))?, previous);
        }
        Ok(())
    }

    #[test]
    fn pikchr_renders_verbatim_blocks_and_file_macros_with_svg_only() -> TestResult {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::create_dir(root.join("charts"))?;
        fs::write(root.join("charts/flow.pikchr"), "box \"File\"")?;
        fs::write(
            root.join("doc.adoc"),
            "= Charts\n:imagesdir: images\n\n[pikchr,diagram]\n....\nbox \"Block\"\n....\n\n.External\npikchr::charts/flow.pikchr[svg,alt=Flow]",
        )?;
        fs::write(
            root.join("pikchr"),
            r#"#!/bin/sh
set -eu
test "$#" = 2
test "$1" = --svg-only
if test -f flow.pikchr; then
    cmp "$2" flow.pikchr
else
    printf '%s\n' 'box "Block"' | cmp - "$2"
fi
printf '%s' '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 42 18"/>'
"#,
        )?;
        fs::set_permissions(root.join("pikchr"), fs::Permissions::from_mode(0o700))?;
        let args = [
            "convert",
            "--extension",
            "diagram",
            "--pikchr",
            "./pikchr",
            "--fail-on-warnings",
            "doc.adoc",
        ];
        let run = run_acdc_in(root, &args, None)?;
        assert!(run.status.success(), "{}", output_text(&run.stderr));
        let html = fs::read_to_string(root.join("doc.html"))?;
        assert!(html.contains("Figure 1. External"));
        for (name, alt) in [("diagram", "diagram"), ("flow", "Flow")] {
            assert!(root.join(format!("images/{name}.svg")).is_file());
            assert!(html.contains(&format!(
                r#"src="images/{name}.svg" alt="{alt}" width="42" height="18""#
            )));
        }
        let mut secure = args.to_vec();
        secure.extend(["--safe-mode", "secure"]);
        let denied = run_acdc_in(root, &secure, None)?;
        assert!(!denied.status.success());
        assert!(output_text(&denied.stderr).contains("pikchr requires unsafe mode"));
        for (source, message) in [
            (
                "pikchr::charts/flow.pikchr[png]",
                "unsupported pikchr format",
            ),
            (
                ":pikchr: other\n\n[pikchr]\n----\nbox\n----",
                "set the pikchr executable",
            ),
            (
                "pikchr::charts/flow.pikchr[pikchr=other]",
                "set the pikchr executable",
            ),
        ] {
            fs::write(root.join("doc.adoc"), source)?;
            let run = run_acdc_in(root, &args, None)?;
            assert!(!run.status.success());
            assert!(output_text(&run.stderr).contains(message));
        }
        Ok(())
    }

    #[test]
    fn pikchr_reports_plain_and_html_errors_and_preserves_previous_image() -> TestResult {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::write(
            root.join("doc.adoc"),
            "[pikchr,example]\n----\nbox with ???\n----",
        )?;
        fs::write(root.join("example.svg"), "previous image")?;
        for (command, message) in [
            (
                "printf '%05000d\\nERROR: unrecognized token\\n' 0; exit 1",
                "ERROR: unrecognized token",
            ),
            (
                "printf '%s' '<div><pre><b>ERROR:</b> expected &amp; here</pre></div>'",
                "ERROR: expected & here",
            ),
        ] {
            fs::write(root.join("pikchr"), format!("#!/bin/sh\n{command}\n"))?;
            fs::set_permissions(root.join("pikchr"), fs::Permissions::from_mode(0o700))?;
            let run = run_acdc_in(
                root,
                &[
                    "convert",
                    "--extension",
                    "diagram",
                    "--pikchr",
                    "./pikchr",
                    "--fail-on-warnings",
                    "doc.adoc",
                ],
                None,
            )?;
            assert!(!run.status.success());
            assert!(
                output_text(&run.stderr).contains(message),
                "{}",
                output_text(&run.stderr)
            );
            assert!(fs::read_to_string(root.join("doc.html"))?.contains("box with ???"));
            assert_eq!(
                fs::read_to_string(root.join("example.svg"))?,
                "previous image"
            );
        }
        Ok(())
    }

    #[test]
    fn dpic_wraps_source_once_and_publishes_svg_from_stdout() -> TestResult {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::create_dir(root.join("charts"))?;
        fs::write(
            root.join("charts/flow.pic"),
            ".PS 2\nbox \"File\"\n.PE # done\n",
        )?;
        fs::write(
            root.join("doc.adoc"),
            "= Charts\n:imagesdir: images\n\n[dpic,inline-chart]\n....\nbox \"Block\"\n....\n\n.External\ndpic::charts/flow.pic[svg,alt=Flow]",
        )?;
        fs::write(
            root.join("dpic"),
            r#"#!/bin/sh
set -eu
test "$#" = 3
test "$1" = -v
test "$2" = -z
if test -f flow.pic; then
    cmp "$3" flow.pic
else
    printf '%s\n' '.PS' 'box "Block"' '.PE' | cmp - "$3"
fi
printf '%s' '<svg xmlns="http://www.w3.org/2000/svg" width="20px" height="10px"/>'
"#,
        )?;
        fs::set_permissions(root.join("dpic"), fs::Permissions::from_mode(0o700))?;
        let args = [
            "convert",
            "--extension",
            "diagram",
            "--dpic",
            "./dpic",
            "--fail-on-warnings",
            "doc.adoc",
        ];
        let run = run_acdc_in(root, &args, None)?;
        assert!(run.status.success(), "{}", output_text(&run.stderr));
        let html = fs::read_to_string(root.join("doc.html"))?;
        assert!(html.contains("Figure 1. External"));
        for (name, alt) in [("inline-chart", "inline chart"), ("flow", "Flow")] {
            assert!(root.join(format!("images/{name}.svg")).is_file());
            assert!(html.contains(&format!(
                r#"src="images/{name}.svg" alt="{alt}" width="20" height="10""#
            )));
        }

        let mut secure = args.to_vec();
        secure.extend(["--safe-mode", "secure"]);
        let denied = run_acdc_in(root, &secure, None)?;
        assert!(!denied.status.success());
        assert!(output_text(&denied.stderr).contains("dpic requires unsafe mode"));

        for (source, message) in [
            ("dpic::charts/flow.pic[png]", "unsupported dpic format"),
            (
                ":dpic: other\n\n[dpic]\n----\nbox\n----",
                "set the dpic executable",
            ),
            (
                "dpic::charts/flow.pic[dpic=other]",
                "set the dpic executable",
            ),
        ] {
            fs::write(root.join("doc.adoc"), source)?;
            let run = run_acdc_in(root, &args, None)?;
            assert!(!run.status.success());
            assert!(output_text(&run.stderr).contains(message));
        }
        Ok(())
    }

    #[test]
    fn oversized_dpic_stdout_preserves_the_previous_asset() -> TestResult {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::write(root.join("doc.adoc"), "[dpic,figure]\n----\nbox\n----")?;
        fs::write(root.join("figure.svg"), "previous image")?;
        fs::write(
            root.join("dpic"),
            "#!/bin/sh\ndd if=/dev/zero bs=1048576 count=17\n",
        )?;
        fs::set_permissions(root.join("dpic"), fs::Permissions::from_mode(0o700))?;
        let run = run_acdc_in(
            root,
            &[
                "convert",
                "--extension",
                "diagram",
                "--dpic",
                "./dpic",
                "--fail-on-warnings",
                "doc.adoc",
            ],
            None,
        )?;
        assert!(!run.status.success());
        assert!(output_text(&run.stderr).contains("16 MiB"));
        assert_eq!(
            fs::read_to_string(root.join("figure.svg"))?,
            "previous image"
        );
        Ok(())
    }

    #[test]
    fn msc_renders_block_and_local_file_with_the_selected_font() -> TestResult {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::create_dir(root.join("charts"))?;
        fs::write(root.join("charts/exchange.msc"), "file chart")?;
        fs::write(
            root.join("mscgen"),
            r#"#!/bin/sh
set -eu
test "$#" = 7
test "$1" = -o && test "$3" = -T && test "$4" = svg && test "$5" = -F && test "$7" = -
case "$(cat)" in
  'file chart') test -f exchange.msc && test "$6" = 'File Font' ;;
  'block chart') test -f doc.adoc && test "$6" = 'Block Font' ;;
  *) exit 2 ;;
esac
printf '%s' '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="8"/>' > "$2"
"#,
        )?;
        fs::set_permissions(root.join("mscgen"), fs::Permissions::from_mode(0o700))?;
        fs::write(
            root.join("doc.adoc"),
            "= Charts\n:msc-font: Block Font\n:msc-format: svg\n:imagesdir: images\n\n[msc,request]\n....\nblock chart\n....\n\n.Reply\nmsc::charts/exchange.msc[svg,font=File Font,alt=Reply]",
        )?;
        let args = [
            "convert",
            "--extension",
            "diagram",
            "--mscgen",
            "./mscgen",
            "--fail-on-warnings",
            "doc.adoc",
        ];
        let run = run_acdc_in(root, &args, None)?;
        assert!(run.status.success(), "{}", output_text(&run.stderr));
        let html = fs::read_to_string(root.join("doc.html"))?;
        for (name, alt) in [("request", "request"), ("exchange", "Reply")] {
            assert!(root.join(format!("images/{name}.svg")).is_file());
            assert!(html.contains(&format!(
                r#"src="images/{name}.svg" alt="{alt}" width="16" height="8""#
            )));
        }
        assert!(html.contains("Figure 1. Reply"));
        for (source, expected) in [
            ("msc::charts/exchange.msc[pdf]", "unsupported msc format"),
            (
                ":mscgen: other\n\n[msc]\n----\nsource\n----",
                "set the mscgen executable",
            ),
            (
                "msc::charts/exchange.msc[mscgen_js=other]",
                "set the mscgen executable",
            ),
        ] {
            fs::write(root.join("doc.adoc"), source)?;
            let output = run_acdc_in(root, &args, None)?;
            assert!(!output.status.success());
            assert!(output_text(&output.stderr).contains(expected));
        }
        Ok(())
    }

    #[test]
    fn graphviz_file_macro_preserves_image_semantics_and_reads_relative_to_the_invocation()
    -> TestResult {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::create_dir_all(root.join("source/parts/graphs"))?;
        fs::create_dir(root.join("out"))?;
        fs::write(
            root.join("source/parts/graphs/chart.dot"),
            "digraph { input -> output }",
        )?;
        fs::write(
            root.join("source/parts/part.adoc"),
            ".Flow\ngraphviz::graphs/chart.dot[svg,alt=\"*Graph*\"]",
        )?;
        fs::write(
            root.join("source/doc.adoc"),
            "= Document\n\n:imagesdir: images\n\ninclude::parts/part.adoc[]\n\ngraphviz::parts/graphs/chart.dot[svg]\n\n.Next\nimage::next.png[]",
        )?;
        fs::write(
            root.join("dot"),
            r#"#!/bin/sh
set -eu
test -f chart.dot
test "$(cat)" = 'digraph { input -> output }'
test "$1" = -o
test "$3" = -Tsvg
printf '%s' '<svg xmlns="http://www.w3.org/2000/svg" width="10" height="20"/>' > "$2"
"#,
        )?;
        fs::set_permissions(root.join("dot"), fs::Permissions::from_mode(0o700))?;
        let args = [
            "convert",
            "--extension",
            "diagram",
            "--graphviz-dot",
            "./dot",
            "--fail-on-warnings",
            "source/doc.adoc",
            "-o",
            "out/doc.html",
        ];
        let run = run_acdc_in(root, &args, None)?;
        assert!(run.status.success(), "{}", output_text(&run.stderr));
        let html = fs::read_to_string(root.join("out/doc.html"))?;
        assert!(
            html.contains(r#"src="images/chart.svg" alt="*Graph*" width="10" height="20""#),
            "{html}"
        );
        assert!(html.contains(r#"src="images/chart.svg" alt="Diagram""#));
        assert!(html.contains("Figure 1. Flow") && html.contains("Figure 2. Next"));
        assert!(root.join("out/images/chart.svg").is_file());

        fs::write(root.join("source/doc.adoc"), "graphviz::missing.dot[svg]")?;
        let mut safe_args = args.to_vec();
        safe_args.extend(["--safe-mode", "secure"]);
        let denied = run_acdc_in(root, &safe_args, None)?;
        assert!(!denied.status.success());
        assert!(output_text(&denied.stderr).contains("Graphviz requires unsafe mode"));
        let run = run_acdc_in(root, &args, None)?;
        assert!(!run.status.success());
        let html = fs::read_to_string(root.join("out/doc.html"))?;
        assert!(
            html.contains("Failed to generate image")
                && html.contains("graphviz::missing.dot[svg]")
        );
        Ok(())
    }

    #[test]
    fn graphviz_file_macro_preserves_its_input_on_an_output_collision() -> TestResult {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        setup(root)?;
        fs::write(root.join("chart.svg"), "digraph { keep }")?;
        fs::write(root.join("doc.adoc"), "graphviz::chart.svg[svg]")?;
        let result = run_acdc_in(
            root,
            &[
                "convert",
                "--extension",
                "diagram",
                "--graphviz-dot",
                "./renderer",
                "--fail-on-warnings",
                "doc.adoc",
            ],
            None,
        )?;
        assert!(!result.status.success());
        assert!(output_text(&result.stderr).contains("overwrite its source file"));
        assert_eq!(
            fs::read_to_string(root.join("chart.svg"))?,
            "digraph { keep }"
        );
        Ok(())
    }

    #[test]
    fn graphviz_uses_the_configured_dot_and_source_position_layout() -> TestResult {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::create_dir(root.join("source"))?;
        fs::create_dir(root.join("out"))?;
        fs::write(
            root.join("dot"),
            r#"#!/bin/sh
set -eu
test -f graph.adoc
test "$1" = -o
test "$3" = -Tsvg
test "$(cat)" = 'digraph { start -> finish }'
printf '%s\n' "$4" >> layouts
cat > "$2" <<'SVG'
<?xml version="1.0" encoding="UTF-8" standalone="no"?>
<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN"
 "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd">
<svg xmlns="http://www.w3.org/2000/svg" width="80pt" height="20pt"/>
SVG
"#,
        )?;
        fs::set_permissions(root.join("dot"), fs::Permissions::from_mode(0o700))?;
        let body = "digraph { start -> finish }";
        fs::write(
            root.join("source/graph.adoc"),
            format!(
                "= Flow\n:graphviz-format: svg\n:graphviz-layout: dot\n\n[graphviz]\n----\n{body}\n----\n\n[graphviz,layout=neato]\n....\n{body}\n...."
            ),
        )?;
        let args = [
            "convert",
            "--extension",
            "diagram",
            "--graphviz-dot",
            "./dot",
            "--fail-on-warnings",
            "source/graph.adoc",
            "-o",
            "out/graph.html",
        ];
        let output = run_acdc_in(root, &args, None)?;
        assert!(output.status.success(), "{}", output_text(&output.stderr));
        assert_eq!(
            fs::read_to_string(root.join("source/layouts"))?,
            "-Kdot\n-Kneato\n"
        );
        let html = fs::read_to_string(root.join("out/graph.html"))?;
        let mut diagrams = 0;
        for entry in fs::read_dir(root.join("out"))? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().is_some_and(|ext| ext == "svg") {
                let name = entry.file_name();
                assert!(html.contains(&format!("src=\"{}\"", name.to_string_lossy())));
                diagrams += 1;
            }
        }
        assert_eq!(diagrams, 2);
        assert_eq!(html.matches(r#"width="106" height="26""#).count(), 2);

        fs::write(
            root.join("source/graph.adoc"),
            format!("[graphviz,graphvizdot=other]\n....\n{body}\n...."),
        )?;
        let denied = run_acdc_in(root, &args, None)?;
        assert!(!denied.status.success());
        assert!(output_text(&denied.stderr).contains("set the Graphviz executable"));
        assert_eq!(
            fs::read_to_string(root.join("source/layouts"))?,
            "-Kdot\n-Kneato\n"
        );
        Ok(())
    }

    #[test]
    fn renderer_scratch_is_private_with_a_permissive_umask() -> TestResult {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        setup(root)?;
        fs::write(root.join("source.adoc"), SOURCE)?;
        fs::write(
            root.join("renderer"),
            r#"#!/bin/sh
set -eu
pwd > ../scratch-path
ls -ld . > ../scratch-mode
printf '%s' '<svg xmlns="http://www.w3.org/2000/svg"/>' > "$4"
"#,
        )?;
        let output = std::process::Command::new("sh")
            .args([
                "-c",
                r#"umask 000; exec "$@""#,
                "sh",
                env!("CARGO_BIN_EXE_acdc"),
                "convert",
                "--extension",
                "diagram",
                "--wavedrom-cli",
                "./renderer",
                "--fail-on-warnings",
                "source.adoc",
            ])
            .current_dir(root)
            .output()?;
        assert!(output.status.success(), "{}", output_text(&output.stderr));
        let mode = fs::read_to_string(root.join("images/scratch-mode"))?;
        // The parent filesystem may propagate setgid without granting group access.
        assert!(
            mode.starts_with("drwx------") || mode.starts_with("drwx--S---"),
            "{mode}"
        );
        let scratch = fs::read_to_string(root.join("images/scratch-path"))?;
        assert!(!Path::new(scratch.trim_end()).exists());
        assert!(root.join("images/clock.svg").is_file());
        Ok(())
    }

    #[test]
    fn svg_type_follows_block_options_and_scoped_document_defaults() -> TestResult {
        use std::fmt::Write as _;

        let blocks = [
            ("", "shared,svg,opts=other"),
            (":wavedrom-svg-type: interactive", "renderer,svg"),
            ("", "local,svg,svg-type=static"),
            ("", "explicit,svg,svg-type=unknown,opts=inline"),
            (":wavedrom-svg-type!:", "inherited,svg"),
            ("", "object,svg,opts=interactive"),
            ("", r#"both,svg,opts="interactive,inline""#),
            (":diagram-svg-type!:", "plain,svg"),
        ];
        let mut doc = String::from("= Guide\n:diagram-svg-type: inline\n");
        for (attrs, block) in blocks {
            writeln!(doc, "\n{attrs}\n\n[wavedrom,{block}]\n....\nclock\n....")?;
        }
        for mode in ["asciidoctor", "draft"] {
            let dir = tempfile::tempdir()?;
            let root = dir.path();
            setup(root)?;
            fs::create_dir(root.join("source"))?;
            fs::create_dir(root.join("out"))?;
            fs::write(root.join("source/doc.adoc"), &doc)?;
            let result = convert(
                root,
                &[
                    "--embedded",
                    "--compatibility-mode",
                    mode,
                    "source/doc.adoc",
                    "-o",
                    "out/doc.html",
                ],
                None,
            )?;
            assert!(result.status.success(), "{}", output_text(&result.stderr));
            let html = fs::read_to_string(root.join("out/doc.html"))?;
            assert_eq!(html.matches("<svg ").count(), 4, "{html}");
            for name in ["shared", "explicit", "inherited", "both"] {
                assert!(root.join(format!("source/{name}.svg")).is_file());
            }
            for name in ["renderer", "object"] {
                assert!(
                    html.contains(&format!(
                        r#"<object type="image/svg+xml" data="{name}.svg""#
                    )),
                    "{html}"
                );
                assert!(root.join(format!("out/{name}.svg")).is_file());
            }
            for name in ["local", "plain"] {
                assert!(
                    html.contains(&format!(r#"<img src="{name}.svg""#)),
                    "{html}"
                );
                assert!(root.join(format!("out/{name}.svg")).is_file());
            }
        }
        Ok(())
    }

    #[test]
    fn svg_dimensions_supply_independent_html_defaults() -> TestResult {
        let dir = tempfile::tempdir()?;
        setup(dir.path())?;
        fs::write(dir.path().join("renderer"), "#!/bin/sh\ncp \"$2\" \"$4\"\n")?;
        let pixels = r#"width="240px" height="30" viewBox="0 0 1 1""#;
        let cases = [
            (",svg", pixels, r#"alt="Diagram" width="240" height="30">"#),
            (
                "clock,svg,width=50%,scale=0.5",
                pixels,
                r#"alt="clock" width="50%" height="15">"#,
            ),
            (
                "reset,svg,height=7",
                pixels,
                r#"alt="reset" width="240" height="7">"#,
            ),
            (
                "both,svg,width=12,height=23",
                pixels,
                r#"alt="both" width="12" height="23">"#,
            ),
            (
                "points,svg",
                r#"width="383.212pt" height="250.908pt""#,
                r#"alt="points" width="509" height="333">"#,
            ),
            (
                "box,svg",
                r#"width="100%" viewBox="4 6 80 24""#,
                r#"alt="box" width="80" height="24">"#,
            ),
            ("unknown,svg", r#"width="100%""#, r#"alt="unknown">"#),
        ];
        let source = cases.map(|(attributes, geometry, _)| {
            format!("[wavedrom,{attributes}]\n....\n<svg xmlns=\"http://www.w3.org/2000/svg\" {geometry}/>\n....")
        }).join("\n\n");
        let output = convert(dir.path(), &["--stdin", "--embedded"], Some(&source))?;
        assert!(output.status.success(), "{}", output_text(&output.stderr));
        let html = output_text(&output.stdout);
        for (_, _, expected) in cases {
            assert!(html.contains(expected), "missing {expected} in {html}");
        }
        Ok(())
    }

    #[test]
    fn titled_diagram_listing_shares_the_figure_counter_with_authored_images() -> TestResult {
        let dir = tempfile::tempdir()?;
        setup(dir.path())?;
        let source = ".Timing\n[wavedrom,clock,svg]\n----\nwave body\n----\n\n.Photo\nimage::photo.png[]\n\n----\nordinary listing\n----";
        let output = convert(dir.path(), &["--stdin", "--embedded"], Some(source))?;
        assert!(output.status.success(), "{}", output_text(&output.stderr));
        let html = output_text(&output.stdout);
        assert!(html.contains("src=\"clock.svg\""));
        assert!(html.contains("Figure 1. Timing") && html.contains("Figure 2. Photo"));
        assert!(html.contains("<pre>ordinary listing</pre>"));
        assert!(dir.path().join("clock.svg").is_file());
        Ok(())
    }

    #[test]
    fn nested_diagrams_preserve_references_captions_and_cell_local_output() -> TestResult {
        let source = include_str!("fixtures/nested-diagrams.adoc");
        for mode in ["asciidoctor", "draft"] {
            let dir = tempfile::tempdir()?;
            setup(dir.path())?;
            let output = convert(
                dir.path(),
                &["--stdin", "--embedded", "--compatibility-mode", mode],
                Some(source),
            )?;
            assert!(
                output.status.success(),
                "{mode}: {}",
                output_text(&output.stderr)
            );

            let html = output_text(&output.stdout);
            let mut remaining = html.as_str();
            for fragment in [
                r##"href="#clock">Clock trace</a>"##,
                r#"class="sidebarblock""#,
                "<li>",
                r#"id="clock" class="imageblock timing""#,
                r#"src="public/clock.svg""#,
                "Figure 1. Clock trace",
                "</li>",
                "<table ",
                "<td ",
                r#"src="public/reset.svg""#,
                "</td>",
                "<td ",
                r#"src="public/enable.svg""#,
                "</table>",
                r#"src="public/after.svg""#,
                "Figure 2. Output trace",
            ] {
                (_, remaining) = remaining
                    .split_once(fragment)
                    .ok_or_else(|| format!("{mode}: missing or misplaced {fragment}"))?;
            }
            for asset in [
                "public/clock.svg",
                "staging/reset.svg",
                "public/enable.svg",
                "public/after.svg",
            ] {
                assert!(dir.path().join(asset).is_file(), "{mode}: missing {asset}");
            }
            assert!(!dir.path().join("public/reset.svg").exists());
        }
        Ok(())
    }

    #[test]
    fn failed_diagram_in_an_include_keeps_source_and_reports_a_warning() -> TestResult {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        setup(root)?;
        fs::write(root.join("renderer"), "#!/bin/sh\nexit 1\n")?;
        fs::write(root.join("clock.svg"), "previous asset")?;
        fs::write(
            root.join("guide.adoc"),
            ":label: clock\n\ninclude::part.adoc[]\n\nAfter.",
        )?;
        fs::write(
            root.join("part.adoc"),
            "\n[wavedrom,clock,svg,subs=attributes]\n....\n<{label}> *raw*\n....",
        )?;
        for strict in [false, true] {
            let mut args = vec![
                "convert",
                "--extension",
                "diagram",
                "--wavedrom-cli",
                "./renderer",
                "--embedded",
                "-o",
                "-",
                "guide.adoc",
            ];
            if strict {
                args.push("--fail-on-warnings");
            }
            let output = run_acdc_in(root, &args, None)?;
            let html = output_text(&output.stdout);
            let stderr = output_text(&output.stderr);
            assert_eq!(output.status.code(), Some(i32::from(strict)), "{stderr}");
            assert!(
                stderr.contains("renderer exited") && stderr.contains("part.adoc"),
                "{stderr}"
            );
            assert!(
                html.contains("Failed to generate image:") && html.contains("&lt;clock&gt; *raw*"),
                "{html}"
            );
            assert!(
                html.contains("<p>After.</p>") && !html.contains("src=\"clock.svg\""),
                "{html}"
            );
        }
        assert_eq!(
            fs::read_to_string(root.join("clock.svg"))?,
            "previous asset"
        );
        Ok(())
    }

    #[test]
    fn diagram_assets_follow_files_streams_and_batches() -> TestResult {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        setup(root)?;
        for folder in ["first", "second", "output"] {
            fs::create_dir(root.join(folder))?;
        }
        for folder in ["first", "second"] {
            fs::write(root.join(folder).join("doc.adoc"), SOURCE)?;
        }
        let batch = convert(root, &["first/doc.adoc", "second/doc.adoc"], None)?;
        assert!(batch.status.success(), "{}", output_text(&batch.stderr));
        for folder in ["first", "second"] {
            let path = root.join(folder);
            assert!(
                fs::read_to_string(path.join("doc.html"))?.contains("src=\"images/clock.svg\"")
            );
            assert!(path.join("images/clock.svg").is_file());
        }
        let file = convert(root, &["first/doc.adoc", "-o", "output/custom.html"], None)?;
        assert!(file.status.success(), "{}", output_text(&file.stderr));
        assert!(root.join("output/images/clock.svg").is_file());

        let stream = convert(root, &["--stdin", "-o", "-"], Some(SOURCE))?;
        assert!(stream.status.success(), "{}", output_text(&stream.stderr));
        assert!(output_text(&stream.stdout).contains("src=\"images/clock.svg\""));
        assert!(root.join("images/clock.svg").is_file());
        Ok(())
    }

    #[test]
    fn diagram_embedded_html_resolves_from_the_source_directory() -> TestResult {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        setup(root)?;
        fs::create_dir(root.join("source"))?;
        fs::write(root.join("source/doc.adoc"), SOURCE)?;
        let file = convert(
            root,
            &["source/doc.adoc", "-a", "data-uri", "-o", "doc.html"],
            None,
        )?;
        assert!(file.status.success(), "{}", output_text(&file.stderr));
        assert!(
            fs::read_to_string(root.join("doc.html"))?.contains("data:image/svg+xml;base64,PHN2Zy")
        );
        assert!(root.join("source/images/clock.svg").is_file());
        Ok(())
    }

    /// Write the same diagram document into two directories, as the terminal
    /// backend resolves each document's images from its own directory.
    #[cfg(feature = "terminal-images")]
    fn sources_in_two_directories(root: &Path) -> TestResult {
        setup(root)?;
        for folder in ["first", "second"] {
            fs::create_dir(root.join(folder))?;
            fs::write(root.join(folder).join("doc.adoc"), SOURCE)?;
        }
        Ok(())
    }

    #[cfg(feature = "terminal-images")]
    fn assert_diagrams_beside_their_sources(root: &Path, terminal: &[u8]) {
        assert!(
            terminal.windows(3).any(|window| window == b"\x1b_G"),
            "no kitty graphics command in the output:\n{}",
            output_text(terminal)
        );
        for folder in ["first", "second"] {
            assert!(root.join(folder).join("images/clock.svg").is_file());
        }
        assert!(!root.join("images").exists());
    }

    #[cfg(feature = "terminal-images")]
    #[test]
    fn terminal_displays_diagrams_from_each_source_directory() -> TestResult {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        sources_in_two_directories(root)?;
        let output = convert(
            root,
            &[
                "--backend",
                "terminal",
                "--no-pager",
                "--images",
                "always",
                "first/doc.adoc",
                "second/doc.adoc",
            ],
            None,
        )?;
        assert!(output.status.success(), "{}", output_text(&output.stderr));
        assert_diagrams_beside_their_sources(root, &output.stdout);
        Ok(())
    }

    /// The pager path renders every input before the pager starts and sends
    /// all of their images to the terminal first.
    #[cfg(feature = "terminal-images")]
    #[test]
    fn terminal_pager_displays_diagrams_from_each_source_directory() -> TestResult {
        use std::{fs::File, io::Read as _, os::fd::OwnedFd, thread};

        let dir = tempfile::tempdir()?;
        let root = dir.path();
        sources_in_two_directories(root)?;
        let (pty, pts) = pty_process::blocking::open()?;
        pty.resize(pty_process::Size::new(24, 80))?;
        let mut child = pty_process::blocking::Command::new(env!("CARGO_BIN_EXE_acdc"))
            .current_dir(root)
            .args([
                "convert",
                "--extension",
                "diagram",
                "--wavedrom-cli",
                "./renderer",
                "--fail-on-warnings",
                "--backend",
                "terminal",
                "--images",
                "always",
                "first/doc.adoc",
                "second/doc.adoc",
            ])
            .env("PAGER", "cat")
            .env_remove("ACDC_LOG")
            .spawn(pts)?;
        let mut master = File::from(OwnedFd::from(pty));
        let terminal = thread::spawn(move || {
            let mut output = Vec::new();
            let mut buffer = [0; 4096];
            // Linux reports EIO once the terminal is closed; macOS reports end of file.
            while let Ok(read @ 1..) = master.read(&mut buffer) {
                output.extend_from_slice(buffer.get(..read).unwrap_or_default());
            }
            output
        });
        let status = child.wait()?;
        let terminal = terminal.join().unwrap_or_default();
        assert!(status.success(), "{}", output_text(&terminal));
        assert_diagrams_beside_their_sources(root, &terminal);
        Ok(())
    }

    #[test]
    fn imagesoutdir_stages_diagrams_and_preserves_published_links() -> TestResult {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("build #1%");
        fs::create_dir(&root)?;
        setup(&root)?;
        for folder in ["source", "out"] {
            fs::create_dir(root.join(folder))?;
        }
        let source = "= Guide\n:imagesdir: public\n:imagesoutdir: staging\n\n[wavedrom,boards/clock,svg]\n....\nfirst\n....\n\n:imagesoutdir!:\n\n[wavedrom,other,svg]\n....\nsecond\n....\n";
        fs::write(root.join("source/doc.adoc"), source)?;
        let args = ["source/doc.adoc", "-o", "out/doc.html"];
        let linked = convert(&root, &args, None)?;
        assert!(linked.status.success(), "{}", output_text(&linked.stderr));
        let html = fs::read_to_string(root.join("out/doc.html"))?;
        assert!(html.contains("src=\"public/boards/clock.svg\""));
        assert!(html.contains("src=\"public/other.svg\""));
        assert!(root.join("staging/boards/clock.svg").is_file());
        assert!(root.join("out/public/other.svg").is_file());
        assert!(!root.join("out/public/boards").exists());

        let mut embedded_args = args.to_vec();
        embedded_args.extend(["-a", "data-uri"]);
        let embedded = convert(&root, &embedded_args, None)?;
        assert!(
            embedded.status.success(),
            "{}",
            output_text(&embedded.stderr)
        );
        let html = fs::read_to_string(root.join("out/doc.html"))?;
        assert_eq!(html.matches("src=\"data:image/svg+xml;base64,").count(), 2);
        assert!(root.join("source/public/other.svg").is_file());
        assert!(!root.join("source/public/boards").exists());

        fs::write(
            root.join("source/doc.adoc"),
            source.replace("boards/clock,svg]", "boards/clock,svg,opts=inline]"),
        )?;
        let inline = convert(&root, &args, None)?;
        assert!(inline.status.success(), "{}", output_text(&inline.stderr));
        let html = fs::read_to_string(root.join("out/doc.html"))?;
        assert!(html.contains("<rect ") && html.contains("src=\"public/other.svg\""));
        Ok(())
    }

    #[cfg(feature = "pdf")]
    #[test]
    fn tikz_defaults_to_an_embeddable_asset_for_pdf_output() -> TestResult {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::create_dir(root.join("source"))?;
        fs::write(
            root.join("source/doc.adoc"),
            "[tikz,figure]\n....\npicture\n....\n",
        )?;
        fs::write(
            root.join("engine"),
            "#!/bin/sh\nprintf '%%PDF-1.4\\n%%%%EOF\\n' > input.pdf\n",
        )?;
        fs::write(
            root.join("pdf2svg"),
            r#"#!/bin/sh
printf '%s' '<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10"/></svg>' > "$2"
"#,
        )?;
        for tool in ["engine", "pdf2svg"] {
            fs::set_permissions(root.join(tool), fs::Permissions::from_mode(0o700))?;
        }
        let args = [
            "convert",
            "--backend",
            "pdf",
            "--extension",
            "diagram",
            "--lualatex",
            "./engine",
            "--fail-on-warnings",
            "-o",
            "report.pdf",
            "source/doc.adoc",
        ];
        let missing = run_acdc_in(root, &args, None)?;
        assert!(!missing.status.success());
        assert!(output_text(&missing.stderr).contains("requires a configured pdf2svg"));
        let mut configured = args.to_vec();
        configured.extend(["--pdf2svg", "./pdf2svg"]);
        let file = run_acdc_in(root, &configured, None)?;
        assert!(file.status.success(), "{}", output_text(&file.stderr));
        assert!(root.join("source/figure.svg").is_file());
        assert!(fs::read(root.join("report.pdf"))?.starts_with(b"%PDF-"));
        configured.extend(["-a", "imagesdir=public", "-a", "imagesoutdir=staged files"]);
        let staged = run_acdc_in(root, &configured, None)?;
        assert!(staged.status.success(), "{}", output_text(&staged.stderr));
        assert!(root.join("staged files/figure.svg").is_file());
        assert!(!root.join("source/public").exists());
        Ok(())
    }

    #[test]
    fn diagram_blocks_reject_every_restricted_safe_mode_before_launch() -> TestResult {
        let dir = tempfile::tempdir()?;
        setup(dir.path())?;
        for mode in ["safe", "server", "secure"] {
            let output = convert(dir.path(), &["--safe-mode", mode, "--stdin"], Some(SOURCE))?;
            assert!(!output.status.success());
            assert!(
                output_text(&output.stderr).contains("requires unsafe mode"),
                "{}",
                output_text(&output.stderr)
            );
            assert!(!dir.path().join("images").exists());
        }
        Ok(())
    }
}
