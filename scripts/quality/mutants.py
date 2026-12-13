#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Writes what cargo-mutants found as Markdown: python3 scripts/quality/mutants.py <mutants.out>...

A missed mutant is a change to the code that no test noticed: a place to add a test, not a failure. It only
fails when a folder holds no usable result.
"""

import json
import sys
from collections import Counter, defaultdict
from pathlib import Path

KINDS = {"CaughtMutant": "caught", "MissedMutant": "missed", "Timeout": "timeout", "Unviable": "unviable"}


def read(folders: list[str]) -> tuple[dict[str, Counter], list[str]]:
    files: dict[str, Counter] = defaultdict(Counter)
    missed = []
    for folder in folders:
        outcomes = json.loads((Path(folder) / "outcomes.json").read_text("utf-8"))["outcomes"]
        for o in outcomes:
            if not isinstance(o["scenario"], dict):
                if o["summary"] != "Success":
                    raise ValueError(f"{folder}: the tests fail without any mutation")
                continue
            mutant = o["scenario"]["Mutant"]
            kind = KINDS.get(o["summary"], "other")
            files[mutant["file"]][kind] += 1
            if kind == "missed":
                missed.append(mutant["name"])
    if not files:
        raise ValueError("no mutant was tried")
    return files, sorted(missed)


def main() -> int:
    try:
        files, missed = read(sys.argv[1:])
    except (OSError, ValueError, KeyError) as e:
        print(f"::error title=Mutation testing::no usable result: {e}", file=sys.stderr)
        return 2
    print("## Mutation testing\n")
    print("| Module | Generated | Caught | Missed | Timed out | Didn't build |\n|---|---|---|---|---|---|")
    total = sum(files.values(), Counter())
    for name, c in [*sorted(files.items()), ("**All**", total)]:
        name = name if name.startswith("*") else f"`{name}`"
        print(f"| {name} | {c.total()} | {c['caught']} | {c['missed']} | {c['timeout']} | {c['unviable']} |")
    judged = total["caught"] + total["missed"] + total["timeout"]
    if judged:
        print(f"\nTests noticed {100 * (judged - total['missed']) / judged:.0f} % of the {judged} that built.")
    if missed:
        print(f"\n<details><summary>{len(missed)} no test noticed</summary>\n")
        print("\n".join(f"- `{m}`" for m in missed[:200]))
        print("\n</details>")
    return 0


if __name__ == "__main__":
    sys.exit(main())
