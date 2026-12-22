#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Reports line coverage, and what a pull request changes about it.

    coverage.py collect --json cov.json --commit <sha> --runner <name> --out summary.json
    coverage.py report --now summary.json [--base summary.json] [--lcov cov.info --since <commit>] [--advise]

`collect` turns the export of `cargo llvm-cov report --json --summary-only` into the small summary main keeps
as the baseline. `report` writes Markdown; with --advise a drop is only said, whatever coverage.toml enforces.
What went wrong can be told apart:

    exit 0   measured: no drop, or a drop that coverage.toml only reports, or no baseline to compare with
    exit 1   coverage dropped further than coverage.toml allows, and `enforce` is on
    exit 2   the measurement is missing, broken or incomplete: nothing was compared
"""

import argparse
import json
import subprocess
import sys
import tomllib
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
FORMAT = 1


class Broken(Exception):
    """The measurement can't be used."""


def load(path: str) -> dict:
    try:
        return json.loads(Path(path).read_text("utf-8"))
    except (OSError, ValueError) as e:
        raise Broken(f"{path}: {e}") from e


def relative(name: str) -> str | None:
    """The path from the repository's root, for a source file of one of its crates."""
    name = name.replace("\\", "/")
    at = name.rfind("/crates/") + 1 if "/crates/" in name else 0
    return name[at:] if name[at:].startswith("crates/") else None


def collect(export: dict, commit: str, runner: str, toolchain: str, crates: list[str]) -> dict:
    files = {}
    try:
        for f in export["data"][0]["files"]:
            if path := relative(f["filename"]):
                lines = f["summary"]["lines"]
                files[path] = [lines["covered"], lines["count"]]
    except (KeyError, IndexError, TypeError) as e:
        raise Broken(f"not an export of llvm-cov: {e!r}") from e
    for crate in crates:
        covered = sum(c for p, (c, _) in files.items() if p.startswith(f"crates/{crate}/"))
        if not covered:
            raise Broken(f"incomplete: no line of {crate} was run")
    return {"format": FORMAT, "commit": commit, "runner": runner, "toolchain": toolchain, "files": files}


def percent(files: dict, paths: list[str]) -> float | None:
    """Covered lines in the files under `paths` (a folder ends in `/`), or None where there are none."""
    chosen = [v for p, v in files.items() if any(p == w or (w.endswith("/") and p.startswith(w)) for w in paths)]
    total = sum(n for _, n in chosen)
    return 100 * sum(c for c, _ in chosen) / total if total else None


def changed_lines(diff: str) -> dict[str, set[int]]:
    """The lines each file gained, from `git diff --unified=0`."""
    out: dict[str, set[int]] = {}
    at: set[int] = set()
    for line in diff.splitlines():
        if line.startswith("+++ "):
            at = out.setdefault(line[6:], set()) if line.startswith("+++ b/") else set()
        elif line.startswith("@@ "):
            start, _, count = line.split(" ")[2][1:].partition(",")
            at.update(range(int(start), int(start) + int(count or 1)))
    return out


def lcov_lines(text: str) -> dict[str, dict[int, int]]:
    out: dict[str, dict[int, int]] = {}
    at: dict[int, int] = {}
    for line in text.splitlines():
        if line.startswith("SF:"):
            path = relative(line[3:])
            at = out.setdefault(path, {}) if path else {}
        elif line.startswith("DA:"):
            number, count = line[3:].split(",")[:2]
            at[int(number)] = at.get(int(number), 0) + int(count)
    return out


def ranges(numbers: list[int]) -> str:
    out: list[list[int]] = []
    for n in sorted(numbers):
        if out and n == out[-1][1] + 1:
            out[-1][1] = n
        else:
            out.append([n, n])
    return ", ".join(str(a) if a == b else f"{a}-{b}" for a, b in out)


def shown(value: float | None) -> str:
    return "none" if value is None else f"{value:.1f} %"


def changed_report(diff: str, lcov: str) -> list[str]:
    measured = lcov_lines(lcov)
    rows, hit, total = [], 0, 0
    for path, lines in sorted(changed_lines(diff).items()):
        counts = {n: c for n, c in measured.get(path, {}).items() if n in lines}
        missed = [n for n, c in counts.items() if not c]
        hit, total = hit + len(counts) - len(missed), total + len(counts)
        if missed:
            rows.append(f"| `{path}` | {len(counts) - len(missed)} of {len(counts)} | {ranges(missed)} |")
    if not total:
        return ["", "No line that can be measured was changed."]
    out = ["", f"**Changed lines run by a test: {hit} of {total} ({100 * hit / total:.1f} %).**"]
    if rows:
        out += ["", "| File | Run | Lines never run |", "|---|---|---|", *rows[:50]]
    if len(rows) > 50:
        out.append(f"\n…and {len(rows) - 50} more files; the LCOV file in the artifacts has them all.")
    return out


def compare(now: dict, base: dict | None, config: dict) -> tuple[list[str], list[str]]:
    """The report's tables, and the drops that are larger than allowed."""
    drops = []

    def row(name: str, paths: list[str], allowed: float | None, target: object = None) -> str:
        new = percent(now["files"], paths)
        old = percent(base["files"], paths) if base else None
        change = ""
        if base:
            change = "new" if old is None else "gone" if new is None else f"{new - old:+.2f}"
            # Compared as shown, so that the arithmetic's last digit never decides.
            if allowed is not None and old is not None and new is not None and round(old - new, 2) > allowed:
                drops.append(f"{name}: {old:.2f} % to {new:.2f} % (a drop of {allowed} points is allowed)")
        cells = [name, shown(new), change] + ([f"{target} %"] if target else [])
        return "| " + " | ".join(cells) + " |"

    out = ["| | Lines run | Change |", "|---|---|---|", row("**Everything**", ["crates/"], config["overall_drop"])]
    out += [row(f"`{c}`", [f"crates/{c}/"], None) for c in config["crates"]]
    out += ["", "| Part | Lines run | Change | Long-term target |", "|---|---|---|---|"]
    out += [row(c["name"], c["paths"], config["component_drop"], c["target"]) for c in config["component"]]
    low = sorted(
        (100 * c / n, n - c, p) for p, (c, n) in now["files"].items() if n >= 100 and 100 * c / n < 50)
    if low:
        out += ["", f"<details><summary>{len(low)} files of 100 lines or more with under half run</summary>", "",
                "| File | Lines run | Not run |", "|---|---|---|",
                *(f"| `{p}` | {v:.1f} % | {m} |" for v, m, p in low), "", "</details>"]
    return out, drops


def report(args: argparse.Namespace, config: dict) -> int:
    now = load(args.now)
    if now.get("format") != FORMAT:
        raise Broken(f"{args.now}: an unknown format")
    base = load(args.base) if args.base else None
    print("## Coverage\n")
    if base and any(base.get(k) != now[k] for k in ("format", "runner", "toolchain")):
        print(f"> **Not compared:** main was measured with {base.get('toolchain')} on {base.get('runner')}, "
              f"this with {now['toolchain']} on {now['runner']}.\n")
        base = None
    elif not base:
        print("> **No baseline:** no commit this starts from has a measurement yet.\n" if args.since else
              "> **No baseline:** main has kept no earlier measurement, so nothing is compared.\n" if args.advise else
              "> This is the baseline pull requests are compared with.\n")
    else:
        print(f"Compared with main at `{base['commit'][:12]}`.\n")
    tables, drops = compare(now, base, config)
    print("\n".join(tables))
    if args.lcov and args.since:
        diff = subprocess.run(
            ["git", "diff", "--unified=0", "--no-color", "--no-ext-diff", "--src-prefix=a/", "--dst-prefix=b/",
             args.since, "HEAD", "--", "crates/*.rs"],
            cwd=ROOT, check=True, stdout=subprocess.PIPE, encoding="utf-8").stdout
        print("\n".join(changed_report(diff, Path(args.lcov).read_text("utf-8"))))
    level = "error" if config["enforce"] else "warning"
    for drop in drops:
        print(f"::{level} title=Coverage dropped::{drop}", file=sys.stderr)
    if drops:
        verdict = "This fails the check." if config["enforce"] else "Reported only." if args.advise else \
            "Reported only, for now (`coverage.toml`)."
        print("\n### Coverage dropped\n\n" + "\n".join(f"- {d}" for d in drops) + f"\n\n{verdict}")
    return 1 if drops and config["enforce"] else 0


def main() -> int:
    parser = argparse.ArgumentParser()
    sub = parser.add_subparsers(dest="do", required=True)
    c = sub.add_parser("collect")
    for name in ("--json", "--commit", "--runner", "--out"):
        c.add_argument(name, required=True)
    r = sub.add_parser("report")
    r.add_argument("--now", required=True)
    for name in ("--base", "--lcov", "--since"):
        r.add_argument(name)
    r.add_argument("--advise", action="store_true")
    args = parser.parse_args()
    config = tomllib.loads((HERE / "coverage.toml").read_text("utf-8"))
    config["enforce"] = config["enforce"] and not getattr(args, "advise", False)
    try:
        if args.do == "report":
            return report(args, config)
        toolchain = subprocess.run(["rustc", "--version"], cwd=ROOT, check=True, stdout=subprocess.PIPE,
                                   encoding="utf-8").stdout.strip()
        summary = collect(load(args.json), args.commit, args.runner, toolchain, config["crates"])
        Path(args.out).write_text(json.dumps(summary, separators=(",", ":"), sort_keys=True), "utf-8")
        return 0
    except Broken as e:
        print(f"::error title=Coverage could not be measured::{e}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
