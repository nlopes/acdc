"""Check the local examples against downloaded specifications. Never update fixtures."""

import html
import json
import re
import sys
from pathlib import Path

from audit import SUITES, records


def commonmark(path):
    for item in json.loads(path.read_text(encoding="utf-8")):
        yield item["section"], [item["example"], item["markdown"], item["html"]]


def gfm(path):
    page = path.read_text(encoding="utf-8")
    if "0.29-gfm" not in page:
        raise ValueError("Expected GFM 0.29")
    for section in re.split(r'<h[12] id="', page)[1:]:
        name = section.split('"', 1)[0].rstrip("-").replace("-", " ")
        examples = re.split(r'<div class="example" id="example-(\d+)">', section)
        for number, body in zip(examples[1::2], examples[2::2]):
            columns = []
            for language in ("markdown", "html"):
                match = re.search(
                    rf'<pre><code class="language-{language}">(.*?)</code></pre>', body, re.S
                )
                if not match:
                    raise ValueError(f"GFM #{number} missing {language}")
                text = match[1].replace('<span class="space"> </span>', " ")
                columns.append(html.unescape(text).replace("→", "\t"))
            yield name, [int(number), *columns]


def verify(variant, examples):
    previous = None
    count = 0
    for count, ((section, expected), local) in enumerate(
        zip(examples, records(variant), strict=True), 1
    ):
        if expected[0] != count or expected != local:
            raise ValueError(f"{variant} #{count} differs from the specification")
        if section != previous:
            print(f"{variant} {count} {section}")
            previous = section
    if count != SUITES[variant]:
        raise ValueError(f"Unexpected {variant} example count {count}")
    print(f"{variant} verified {count} examples")


if __name__ == "__main__":
    verify("commonmark", commonmark(Path(sys.argv[1])))
    verify("gfm", gfm(Path(sys.argv[2])))
