"""Capture whole READMEs or their reduced examples with the specification audit commands."""

import argparse
import csv
import hashlib
import json
import sys
from pathlib import Path
from urllib.request import urlopen

from cmarkgfm import Options, github_flavored_markdown_to_html

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "spec"))
from audit import capture


def readmes(cache):
    cache.mkdir(parents=True, exist_ok=True)
    with (HERE / "sources.csv").open(encoding="utf-8", newline="") as stream:
        for row in csv.DictReader(stream):
            repo = row["repository"]
            if row["dialect"] != "gfm":
                raise ValueError(f"No reference renderer for {row['dialect']}")
            url = f"https://raw.githubusercontent.com/{repo}/{row['revision']}/{row['path']}"
            path = cache / f"{row['sha256']}.md"
            cached = path.exists()
            if cached:
                data = path.read_bytes()
            else:
                with urlopen(url, timeout=30) as response:
                    data = response.read()
            if hashlib.sha256(data).hexdigest() != row["sha256"]:
                raise ValueError(f"Checksum mismatch for {url}")
            if not cached:
                path.write_bytes(data)
            yield repo, data.decode("utf-8"), url


def reproducers():
    with (HERE / "reproducers.jsonl").open(encoding="utf-8") as stream:
        for name, markdown in map(json.loads, stream):
            yield name, markdown, None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--acdc", default="target/debug/acdc")
    parser.add_argument("--cache", type=Path, default=Path("target/readme-sources"))
    parser.add_argument("--reproducers", action="store_true")
    args = parser.parse_args()
    inputs = reproducers() if args.reproducers else readmes(args.cache)
    failed = 0
    with args.output.open("x", encoding="utf-8") as out:
        for name, markdown, url in inputs:
            # Keep raw HTML for comparison as data. Never load the result in a browser.
            expected = github_flavored_markdown_to_html(markdown, options=Options.CMARK_OPT_UNSAFE)
            row = capture((name, "gfm", markdown, expected), args.acdc)
            if url:
                row["source"] = url
            print(json.dumps(row, ensure_ascii=False), file=out, flush=True)
            print(name, "diagnostics", list(row["diagnostics"]), "errors", row["errors"])
            failed += bool(row["errors"])
    raise SystemExit(bool(failed))


if __name__ == "__main__":
    main()
