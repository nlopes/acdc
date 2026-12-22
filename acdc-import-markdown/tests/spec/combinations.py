"""Exercise Markdown interactions separately from the published examples."""

import argparse
import json
from concurrent.futures import ThreadPoolExecutor
from html import escape
from html.parser import HTMLParser
from pathlib import Path

from audit import SUITES, capture
from review import RENDERERS


def combinations(variant):
    styles = [("em", "*"), ("strong", "**")]
    if variant == "gfm":
        styles.append(("del", "~~"))
    link = "[new](guide.md)"
    anchor = '<a href="guide.md">new</a>'

    for style, marker in styles:
        old = f"{marker}Old{marker}"
        formatted = f"<{style}>Old</{style}>"
        for spacing, gap in [("adjacent", ""), ("space", " ")]:
            yield (
                f"before-{style}-{spacing}",
                f"{old}{gap}{link}",
                f"<p>{formatted}{gap}{anchor}</p>",
            )
            yield (
                f"after-{style}-{spacing}",
                f"{link}{gap}{old}",
                f"<p>{anchor}{gap}{formatted}</p>",
            )

        for kind, prefix in [("ul", "- "), ("ol", "1. ")]:
            indent = " " * len(prefix)
            fence = f"{prefix}```\n{indent}log\n{indent}```\n"
            for layout, blank in [("tight", ""), ("loose", "\n")]:
                yield (
                    f"fence-{kind}-{style}-{layout}",
                    f"{fence}{blank}{indent}{old} {link}",
                    f"<{kind}><li><pre>log</pre>"
                    f"<p>{formatted} {anchor}</p></li></{kind}>",
                )

    target = "docs/a_b.md?x=1&v=2"
    for name, value in [
        ("space", "a  b"),
        ("comma", "a, b"),
        ("separator", "key:: value"),
        ("brackets", "[A-Z]+_X"),
        ("ampersands", "a && b"),
        ("url", "https://example.org/a_b"),
    ]:
        for kind, title in [("plain", ""), ("titled", ' "Guide"')]:
            attr = ' title="Guide"' if title else ""
            yield (
                f"label-{name}-{kind}",
                f"[`{value}`]({target}{title})",
                f'<p><a href="{escape(target)}"{attr}><code>{escape(value)}</code></a></p>',
            )

    for name, directive in [
        ("include", "include::a[]"),
        ("ifdef", "ifdef::flag[]"),
        ("endif", "endif::[]"),
    ]:
        for kind, end in [("slash", "\\"), ("spaces", "  "), ("spaced-slash", " \\")]:
            for tail, source, html in [
                ("link", link, anchor),
                ("bold", "**next**", "<strong>next</strong>"),
            ]:
                yield (
                    f"break-{name}-{kind}-{tail}",
                    f"{directive}{end}\n{source}",
                    f"<p>{directive}<br>\n{html}</p>",
                )


def cases():
    for variant in SUITES:
        for name, source, expected in combinations(variant):
            yield f"{variant}-{name}", variant, source, expected


class Semantics(HTMLParser):
    """Compare the small HTML vocabulary used by these combinations."""

    def __init__(self):
        super().__init__()
        self.tokens = []
        self.stack = []

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        kind = "del" if tag == "span" and attrs.get("class") == "line-through" else tag
        if tag != "br":
            self.stack.append((tag, kind))
        if tag == "a":
            self.tokens.append(("a", attrs.get("href"), attrs.get("title")))
        elif tag != "div":
            self.tokens.append(kind)

    def handle_endtag(self, tag):
        if tag == "br":
            return
        if not self.stack or self.stack[-1][0] != tag:
            self.tokens.append(("unexpected close", tag))
            return
        _, kind = self.stack.pop()
        if kind == "div":
            return
        # Asciidoctor emits an empty paragraph for the empty list item marker.
        if kind == "p" and self.tokens[-2:] == ["li", "p"]:
            self.tokens.pop()
        else:
            self.tokens.append("/" + kind)

    def handle_data(self, data):
        parent = self.stack[-1][0] if self.stack else None
        if parent in {None, "div", "ol", "ul", "li"} and not data.strip(" \n\t\r"):
            return
        # A renderer can put the next inline element on the line after <br>.
        if self.tokens[-1:] == ["br"] and data == "\n":
            return
        self.tokens.append(("text", data))


def semantics(html):
    parser = Semantics()
    parser.feed(html)
    parser.close()
    if parser.stack:
        parser.tokens.append(("unclosed", parser.stack))
    return parser.tokens


def compare(row):
    expected = semantics(row["expected"])
    return [
        renderer
        for renderer in RENDERERS
        if row.get(renderer) is not None and semantics(row[renderer]) != expected
    ]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--acdc", default="target/debug/acdc")
    parser.add_argument("--case", help="Run one exact case ID")
    parser.add_argument("--jobs", type=int, default=4)
    args = parser.parse_args()
    if args.jobs < 1:
        parser.error("--jobs must be positive")
    inputs = list(cases())
    if len({case[0] for case in inputs}) != len(inputs):
        raise ValueError("Duplicate combination ID")
    if args.case is not None:
        inputs = [case for case in inputs if case[0] == args.case]
        if not inputs:
            parser.error(f"unknown case {args.case!r}")

    errors = losses = diagnostics = 0
    with args.output.open("x", encoding="utf-8") as out, ThreadPoolExecutor(args.jobs) as pool:
        for row in pool.map(lambda case: capture(case, args.acdc), inputs):
            row["losses"] = compare(row)
            print(json.dumps(row, ensure_ascii=False), file=out)
            errors += bool(row["errors"])
            losses += bool(row["losses"])
            diagnostics += bool(row["diagnostics"])
            for field in ("errors", "losses", "diagnostics"):
                if row[field]:
                    print(row["id"], field, ", ".join(row[field]))
    print(
        f"Cases checked {len(inputs)}, with errors {errors}, "
        f"with losses {losses}, with diagnostics {diagnostics}"
    )
    raise SystemExit(bool(errors or losses))


if __name__ == "__main__":
    main()
