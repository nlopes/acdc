"""Capture per-document Markdown import evidence for independent review."""

import argparse
import json
import re
import subprocess
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
MODES = ("asciidoctor", "draft")
SUITES = {"commonmark": 652, "gfm": 677}


def records(name):
    with (HERE / f"{name}.jsonl").open(encoding="utf-8") as stream:
        yield from map(json.loads, stream)


def cases():
    for variant, count in SUITES.items():
        examples = list(records(variant))
        if len(examples) != count:
            raise ValueError(f"Expected {count} {variant} examples")
        for index, (number, markdown, expected) in enumerate(examples, 1):
            if number != index:
                raise ValueError(f"Missing {variant} #{index}")
            yield f"{variant}-{number}", variant, markdown, expected
    seen = set()
    for name, variants, markdown, expected in records("probes"):
        if not variants or not set(variants) <= SUITES.keys():
            raise ValueError(f"Invalid dialects for {name}")
        for variant in variants:
            key = f"probe-{name}-{variant}"
            if key in seen:
                raise ValueError(f"Duplicate case {key}")
            seen.add(key)
            yield key, variant, markdown, expected


def capture(case, acdc):
    key, variant, markdown, expected = case
    row = dict(id=key, markdown=markdown, expected=expected, diagnostics={}, errors={})

    def run(stage, source, *command):
        try:
            proc = subprocess.run(
                command, input=source.encode(), capture_output=True, timeout=15, check=False
            )
        except subprocess.TimeoutExpired:
            row["errors"][stage] = "timeout"
            return None
        if proc.stderr:
            row["diagnostics"][stage] = proc.stderr.decode().rstrip()
        if proc.returncode:
            row["errors"][stage] = proc.returncode
            return None
        return proc.stdout.decode()

    doc = run("import", markdown, acdc, "import", "--variant", variant, "--stdin")
    row["asciidoc"] = doc
    if doc is None:
        return row
    for mode in MODES:
        flags = ["-S", "secure", "--compatibility-mode", mode, "--failure-level", "error"]
        stage = f"parse-{mode}"
        ast = run(stage, doc, acdc, "parse", *flags)
        if ast is not None:
            try:
                if json.loads(ast).get("name") != "document":
                    row["errors"][stage] = "missing document"
            except (ValueError, AttributeError):
                row["errors"][stage] = "invalid JSON"

        # Embedded output omits the document title in acdc. Keep the entire body.
        stage = f"acdc-{mode}"
        page = run(
            stage, doc, acdc, "convert", *flags, "--stdin", "-b", "html",
            "-a", "stylesheet!", "-a", "nofooter", "-o", "-",
        )
        if page is not None:
            body = re.search(r"<body[^>]*>\n?(.*)</body>", page, re.S)
            if body:
                row[stage] = body[1]
            else:
                row["errors"][stage] = "missing body"
    row["asciidoctor"] = run(
        "asciidoctor", doc, "asciidoctor", "-S", "secure", "-s", "-a", "showtitle",
        "--failure-level", "ERROR", "-o", "-", "-",
    )
    return row


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--acdc", default="target/debug/acdc")
    parser.add_argument("--jobs", type=int, default=4)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    inputs = list(cases())
    failed = 0
    with args.output.open("x", encoding="utf-8") as out, ThreadPoolExecutor(args.jobs) as pool:
        for row in pool.map(lambda case: capture(case, args.acdc), inputs):
            print(json.dumps(row, ensure_ascii=False), file=out, flush=True)
            failed += bool(row["errors"])
    print(f"{len(inputs)} documents, {failed} with command or parse errors")
    raise SystemExit(bool(failed))


if __name__ == "__main__":
    main()
