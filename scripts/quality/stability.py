#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Runs every test several times over one build, to find the ones that only sometimes pass.

    python3 scripts/quality/stability.py <rounds>

Writes a Markdown table of the tests that failed, with how often, and fails if any did. Nothing is retried:
a test that failed once in ten rounds is reported as just that.
"""

import os
import re
import subprocess
import sys
import time
from collections import Counter
from pathlib import Path

TEST = re.compile(r"^test (.+?)(?: - should panic)? \.\.\. (ok|FAILED)\b")
RUNNING = re.compile(r"^\s+Running .*\(.*[/\\]([\w-]+)-[0-9a-f]{16}(?:\.exe)?\)")
DOCTEST = re.compile(r"^\s+Doc-tests (\S+)")
FAILED_PROGRAM = re.compile(r"^error: (?:doc)?test failed, to rerun pass `(.+)`")


def failures(lines) -> tuple[Counter, int]:
    """The tests that failed, named with their program, and how many ran."""
    failed: Counter = Counter()
    program, ran, named = "?", 0, False
    for line in lines:
        if m := RUNNING.match(line) or DOCTEST.match(line):
            named = False
            program = m.group(1)
        elif m := TEST.match(line):
            ran += 1
            if m.group(2) == "FAILED":
                failed[f"{program}: {m.group(1)}"] += 1
                named = True
        elif (m := FAILED_PROGRAM.match(line)) and not named:
            # It ended before it could say which test: a crash, or a test program of its own kind.
            failed[f"{m.group(1)}: the whole program"] += 1
    return failed, ran


def main() -> int:
    rounds = int(sys.argv[1])
    if rounds < 1:
        sys.exit("expected at least one round")
    # The window's crate alone first, as the program and then as its tests: side by side they don't always fit in a
    # CI machine's memory (docs/dev/ci.md).
    for only in (["--test", "i18n"], ["--bin", "shellglow"], []):
        subprocess.run(["cargo", "test", "--locked", "--workspace", *only, "--no-run"], check=True)
    total: Counter = Counter()
    incomplete = False
    logs = os.environ.get("STABILITY_LOG_DIR")
    print(f"## Every test, {rounds} times\n", flush=True)
    for n in range(1, rounds + 1):
        started = time.monotonic()
        run = subprocess.run(["cargo", "test", "--locked", "--workspace", "--no-fail-fast"], stdout=subprocess.PIPE,
                             stderr=subprocess.STDOUT, encoding="utf-8", errors="replace")
        failed, ran = failures(run.stdout.splitlines())
        if not failed and (run.returncode or not ran):
            reason = f"cargo test exited with {run.returncode}" if run.returncode else "no tests ran"
            incomplete = True
            print(f"::error title=Incomplete round::Round {n}: {reason}", file=sys.stderr)
            print(f"Round {n} incomplete ({reason}).\n", flush=True)
        print(f"round {n}: {ran} tests, {sum(failed.values())} failed, {time.monotonic() - started:.0f} s",
              file=sys.stderr, flush=True)
        if failed or run.returncode or not ran:
            if logs:
                folder = Path(logs)
                folder.mkdir(parents=True, exist_ok=True)
                (folder / f"round-{n}.log").write_text(run.stdout, encoding="utf-8")
            print(run.stdout, file=sys.stderr, flush=True)
        total.update(failed.keys())  # Count rounds, even if two targets print the same name.
    if not total:
        if incomplete:
            return 1
        print("All of them passed every time.")
        return 0
    print("| Test | Failed |\n|---|---|")
    for name, count in total.most_common():
        print(f"| `{name}` | {count} of {rounds} |")
        title = "Failed program" if name.endswith(": the whole program") else "Failed test"
        print(f"::error title={title}::{name} failed in {count} of {rounds} rounds", file=sys.stderr)
    return 1


if __name__ == "__main__":
    sys.exit(main())
