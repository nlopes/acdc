"""Group identical evidence for review, or expand verified decisions to every case."""

import argparse
import hashlib
import json
from collections import Counter
from pathlib import Path

from audit import cases

RENDERERS = ("acdc-asciidoctor", "acdc-draft", "asciidoctor")
RATINGS = {"faithful", "fallback", "extension", "loss", "uncertain", "error"}


def packets(path):
    groups = {}
    with path.open(encoding="utf-8") as evidence:
        for (key, _, markdown, expected), line in zip(cases(), evidence, strict=True):
            row = json.loads(line)
            if (row.pop("id"), row["markdown"], row["expected"]) != (key, markdown, expected):
                raise ValueError(f"Evidence does not match the corpus at {key}")
            if (row["asciidoc"] is None) != ("import" in row["errors"]):
                raise ValueError(f"Check import output for {key}")
            digest = hashlib.sha256(json.dumps(row, sort_keys=True).encode()).hexdigest()
            if digest not in groups:
                rendered = {}
                for renderer in RENDERERS:
                    body = row.pop(renderer, None)
                    if body is not None:
                        rendered.setdefault(body, []).append(renderer)
                    elif "import" not in row["errors"] and renderer not in row["errors"]:
                        raise ValueError(f"{key} missing {renderer} output")
                groups[digest] = dict(
                    ids=[], digest=digest, **row,
                    html={",".join(names): body for body, names in rendered.items()},
                )
            groups[digest]["ids"].append(key)
    return list(groups.values())


def results(groups, files):
    decisions = {}
    for path in files:
        with path.open(encoding="utf-8") as stream:
            for line in stream:
                decision = json.loads(line)
                digest = decision["digest"]
                if digest in decisions:
                    raise ValueError(f"Duplicate verdict for {digest}")
                decisions[digest] = decision
    totals = {}
    for group in groups:
        decision = decisions.pop(group["digest"], None)
        if not decision:
            raise ValueError(f"Unreviewed or changed evidence for {group['ids']}")
        scores = decision["ratings"]
        if set(scores) != set(RENDERERS) or not set(scores.values()) <= RATINGS:
            raise ValueError(f"Invalid ratings for {group['ids']}")
        if set(scores.values()) != {"faithful"} and not decision["reason"].strip():
            raise ValueError(f"Missing explanation for {group['ids']}")
        if "fallback" in scores.values() and "import" not in group["diagnostics"]:
            raise ValueError(f"Unwarned fallback for {group['ids']}")
        for name, score in scores.items():
            stages = {"import", name}
            if name.startswith("acdc-"):
                stages.add(name.replace("acdc-", "parse-"))
            if (score == "error") != bool(stages.intersection(group["errors"])):
                raise ValueError(f"Check {name} errors for {group['ids']}")
        for key in group["ids"]:
            suite = key.split("-", 1)[0]
            counters = totals.setdefault(suite, {name: Counter() for name in RENDERERS})
            for name, score in scores.items():
                counters[name][score] += 1
            yield dict(id=key, digest=group["digest"], ratings=scores, reason=decision["reason"])
    if decisions:
        raise ValueError(f"{len(decisions)} stale verdicts")
    for suite, counters in totals.items():
        for renderer, counts in counters.items():
            print(suite, renderer, dict(counts))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("evidence", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--verdicts", nargs="+", type=Path)
    args = parser.parse_args()
    groups = packets(args.evidence)
    data = list(results(groups, args.verdicts)) if args.verdicts else groups
    with args.output.open("x", encoding="utf-8") as output:
        for row in data:
            print(json.dumps(row, ensure_ascii=False), file=output)
    print(f"{len(data)} rows written to {args.output}")


if __name__ == "__main__":
    main()
