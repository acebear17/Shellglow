#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Reports, as Markdown, where the code grows and where it is hard to change. Builds nothing.

    trends.py [--days 14] [--at <commit>]    the report: <commit> (HEAD) against the one `days` before it
    trends.py --base [--days 14] [--at …]    only that earlier commit, or nothing when the history is younger

The history is the baseline: both commits are measured now, by the same rules, so nothing is kept between runs,
a change to this script changes both sides, and anyone gets the same report from the same commit. `days` count
back from the commit's own date, not from today.

    exit 0   measured. What was found is advice, however bad it looks; no baseline is said and isn't a failure
    exit 2   nothing could be measured: an unknown commit, a history that was cut off, or no Rust source

What is counted, in text without its comments and strings:

    lines      lines with code on them. Tests are counted apart: files of tests, and items under #[cfg(test)]
    branches   `if`, `while`, `for … in` and match arms: the ways through the code
    public     items declared `pub`, in the crates that are libraries. A public item in a private module counts too
"""

import argparse
import re
import subprocess
import sys
import tomllib
from collections import Counter
from datetime import datetime, timezone
from pathlib import Path
from typing import NamedTuple

import dependencies
from coverage import Broken

ROOT = Path(__file__).resolve().parents[2]
# How many earlier points the first table shows, and how many rows the others.
POINTS, ROWS = 6, 15

TOKEN = re.compile(r"""//[^\n]* | /\*.*?\*/ | \b(?:b|c)?r(\#*)".*?"\1 | (?:\b[bc])?"(?:\\.|[^"\\])*"
                       | (?:\bb)?'(?:\\(?:u\{[^}]*\}|x..|.)|[^\\'\n])'""", re.S | re.X)
TEST_FILE = re.compile(r"(?:^|[/_])(?:tests|benches|examples)/|(?:^|[/_])(?:tests?|testing)\.rs$")
TEST_ITEM = re.compile(r"#\[cfg\((?:all\()?test\b[^\]]*\]\s*(?:#\[[^\]]*\]\s*)*(?:pub(?:\([^)]*\))? )?"
                       r"(?:(?:async |const |unsafe )*(?:mod|fn|use|impl|struct|enum|trait|type|const|static)\b"
                       r"|(?:\w+::)*\w+!)")
FUNCTION = re.compile(r"\bfn (\w+)")
BRANCH = re.compile(r"\b(?:if|while)\b|\bfor\s[^{;]*?\sin\s|=>")
PUBLIC = re.compile(r"^\s*pub (?:(?:const|async|unsafe|extern \"\") )*(?:fn|struct|enum|trait|type|const|static|mod|use) ", re.M)
# Not in backticks: that is a comment about them.
MARKER = re.compile(r"(?<!`)\b(?:TODO|FIXME|HACK|XXX)\b(?!`)")


class Module(NamedTuple):
    """One source file, measured."""
    lines: int = 0
    tests: int = 0
    branches: int = 0
    public: int = 0
    unsafe: int = 0
    exceptions: int = 0
    ignored: int = 0
    markers: int = 0
    functions: tuple[tuple[str, int, int], ...] = ()  # name, lines, branches


class Snapshot(NamedTuple):
    commit: str
    day: str
    modules: dict[str, Module]
    manifests: dict[str, str]
    lock: str
    advisories: int


def git(*arguments: str, given: bytes | None = None, root: Path = ROOT) -> bytes:
    # With signatures shown, as some have it set, their check comes before what was asked for.
    run = subprocess.run(["git", "-c", "log.showSignature=false", *arguments], cwd=root, input=given, capture_output=True)
    if run.returncode:
        raise Broken(f"git {arguments[0]}: {run.stderr.decode('utf-8', 'replace').strip()}")
    return run.stdout


def plain(text: str) -> tuple[str, int]:
    """The code alone, its lines where they were, and how many debt markers its comments had."""
    markers = 0

    def without(m: re.Match) -> str:
        nonlocal markers
        comment = m[0].startswith("/")
        markers += len(MARKER.findall(m[0])) if comment else 0
        return ("" if comment else '""') + "\n" * m[0].count("\n")

    return TOKEN.sub(without, text), markers


def body(code: str, start: int) -> tuple[int, int]:
    """Where the braces of the item at `start` open and close; both are its end when it has none."""
    depth, opened = 0, None
    for m in re.compile(r"[](){}[;]").finditer(code, start):
        if m[0] == ";" and depth == 0:
            return m.end(), m.end()
        if m[0] in "([{":
            if m[0] == "{" and depth == 0:
                opened = m.start()
            depth += 1
        elif m[0] in ")]}":
            depth -= 1
            if depth == 0 and opened is not None:
                return opened, m.end()
            if depth < 0:  # the last thing in its block
                return m.start(), m.start()
    return len(code), len(code)


def filled(code: str) -> int:
    return sum(1 for line in code.splitlines() if line.strip())


def measure(path: str, text: str) -> Module:
    code, markers = plain(text)
    if not path.endswith(".rs"):
        return Module(lines=filled(code), markers=markers)
    ignored = len(re.findall(r"#\[ignore\b", code))
    if TEST_FILE.search(path) or "#![cfg(test)]" in code:
        return Module(tests=filled(code), ignored=ignored, markers=markers)
    everything, shipped, at = filled(code), "", 0
    while m := TEST_ITEM.search(code, at):
        shipped += code[at:m.start()]
        at = body(code, m.end())[1]
    shipped += code[at:]
    functions = []
    for m in FUNCTION.finditer(shipped):
        opened, closed = body(shipped, m.end())
        if closed > opened:
            whole = shipped[m.start():closed]
            functions.append((m[1], filled(whole), len(BRANCH.findall(shipped, opened, closed))))
    return Module(
        lines=filled(shipped), tests=everything - filled(shipped), branches=len(BRANCH.findall(shipped)),
        public=len(PUBLIC.findall(shipped)), unsafe=len(re.findall(r"\bunsafe\b", shipped)),
        exceptions=len(re.findall(r"#!?\[(?:allow|expect)\(", shipped)), ignored=ignored, markers=markers,
        functions=tuple(functions))


class History:
    """Reads commits from git. A file that stayed the same is read and measured once."""

    def __init__(self, root: Path = ROOT):
        self.root, self.texts, self.measured = root, {}, {}
        if git("rev-parse", "--is-shallow-repository", root=root).strip() == b"true":
            raise Broken("the history is cut off: fetch all of it (`git fetch --unshallow`, or `fetch-depth: 0`)")

    def commit(self, name: str) -> str:
        return git("rev-parse", "--verify", "--end-of-options", f"{name}^{{commit}}", root=self.root).decode().strip()

    def when(self, commit: str) -> int:
        return int(git("show", "-s", "--format=%ct", commit, root=self.root))

    def before(self, commit: str, days: int) -> str:
        """The last commit of its line at least `days` older, or nothing."""
        return git("rev-list", "-1", "--first-parent", f"--min-age={self.when(commit) - days * 86400}", commit,
                   root=self.root).decode().strip()

    def changes(self, since: str, commit: str) -> tuple[int, Counter]:
        """The commits after `since` (or all of them), and how many of them changed each file."""
        span = f"{since}..{commit}" if since else commit
        named = git("log", "--first-parent", "--no-renames", "--name-only", "--format=", "-z", span, root=self.root)
        count = int(git("rev-list", "--count", "--first-parent", span, root=self.root))
        return count, Counter(n.strip() for n in named.decode("utf-8", "replace").split("\0") if n.strip())

    def read(self, blobs: set[str]) -> None:
        wanted = sorted(blobs - self.texts.keys())
        out, at = git("cat-file", "--batch", given="".join(b + "\n" for b in wanted).encode(), root=self.root), 0
        for blob in wanted:
            end = out.index(b"\n", at)
            size = int(out[at:end].split()[2])
            self.texts[blob] = out[end + 1:end + 1 + size].decode("utf-8", "replace").replace("\r\n", "\n")
            at = end + size + 2

    def snapshot(self, commit: str) -> Snapshot:
        files = {}
        for entry in git("ls-tree", "-r", "-z", commit, root=self.root).decode("utf-8").split("\0"):
            if entry:
                about, path = entry.split("\t", 1)
                files[path] = about.split()[2]
        sources = {p: b for p, b in files.items() if p.startswith("crates/") and p.endswith((".rs", ".slint"))}
        manifests = {p: b for p, b in files.items() if re.fullmatch(r"(?:crates/[^/]+/)?Cargo\.toml", p)}
        others = {p: files[p] for p in ("Cargo.lock", "deny.toml") if p in files}
        self.read({*sources.values(), *manifests.values(), *others.values()})
        text = lambda path: self.texts[others[path]] if path in others else ""
        for path, blob in sources.items():
            if (blob, path) not in self.measured:
                self.measured[blob, path] = measure(path, self.texts[blob])
        return Snapshot(
            commit, datetime.fromtimestamp(self.when(commit), timezone.utc).strftime("%Y-%m-%d"),
            {p: self.measured[b, p] for p, b in sources.items()}, {p: self.texts[b] for p, b in manifests.items()},
            text("Cargo.lock"), len(tomllib.loads(text("deny.toml")).get("advisories", {}).get("ignore", [])))


def table(head: list[str], rows: list[list[object]]) -> list[str]:
    return ["| " + " | ".join(head) + " |", "|" + "---|" * len(head),
            *("| " + " | ".join(map(str, row)) + " |" for row in rows)]


def change(new: int, old: int | None) -> str:
    return "" if old is None else "0" if new == old else f"{new - old:+,}"


def totals(s: Snapshot) -> list[tuple[str, int]]:
    add = lambda field, ending=".rs": sum(getattr(m, field) for p, m in s.modules.items() if p.endswith(ending))
    locked = dependencies.locked(s.lock)
    return [
        ("Rust, lines", add("lines")), ("Rust in tests, lines", add("tests")), ("Slint, lines", add("lines", ".slint")),
        ("Branches", add("branches")), ("Functions", sum(len(m.functions) for m in s.modules.values())),
        ("Dependencies named by a crate", len(dependencies.direct(s.manifests))),
        ("Packages in `Cargo.lock`", sum(map(len, locked.values()))),
        ("Packages there in several versions", len(dependencies.several(locked))),
        ("`unsafe`", add("unsafe")), ("Lints switched off (`#[allow]`, `#[expect]`)", add("exceptions")),
        ("Tests left out (`#[ignore]`)", add("ignored")),
        ("`TODO`, `FIXME`, `HACK`, `XXX` in comments", add("markers") + add("markers", ".slint")),
        ("Advisories accepted in `deny.toml`", s.advisories),
    ]


def crates(s: Snapshot) -> dict[str, tuple[int, int, int | None]]:
    """Lines, lines of tests, and public items where the crate is a library."""
    out: dict[str, tuple[int, int, int | None]] = {}
    for name in sorted({p.split("/")[1] for p in s.modules}):
        own = [m for p, m in s.modules.items() if p.startswith(f"crates/{name}/") and p.endswith(".rs")]
        public = sum(m.public for m in own) if f"crates/{name}/src/lib.rs" in s.modules else None
        out[name] = sum(m.lines for m in own), sum(m.tests for m in own), public
    return out


def edges(s: Snapshot) -> set[str]:
    """Which crate of the workspace names which other."""
    out = set()
    for path, text in s.manifests.items():
        manifest = tomllib.loads(text)
        for where in [manifest, *manifest.get("target", {}).values()]:
            for kind in dependencies.TABLES:
                for name in where.get(kind, {}):
                    if f"crates/{name}/Cargo.toml" in s.manifests:
                        out.add(f"`{path.split('/')[1]}` → `{name}`" + ("" if kind == "dependencies" else f" ({kind})"))
    return out


def structure(now: Snapshot, old: Snapshot) -> list[str]:
    new_direct, old_direct = (dependencies.direct(s.manifests).keys() for s in (now, old))
    found = [
        ("Crates that now need another", edges(now) - edges(old)),
        ("Crates that no longer do", edges(old) - edges(now)),
        ("New dependencies", {f"`{n}`" for n in new_direct - old_direct}),
        ("Dependencies gone", {f"`{n}`" for n in old_direct - new_direct}),
        ("More `unsafe` than before", {
            f"`{p}` ({old.modules.get(p, Module()).unsafe} → {m.unsafe})" for p, m in now.modules.items()
            if m.unsafe > old.modules.get(p, Module()).unsafe}),
    ]
    return [f"- {title}: {', '.join(sorted(names))}" for title, names in found if names] or ["Nothing new."]


def functions(s: Snapshot) -> dict[tuple[str, str], tuple[int, int]]:
    """Lines and branches by file and name; of several with one name in a file, the one with the most branches."""
    out: dict[tuple[str, str], tuple[int, int]] = {}
    for path, m in s.modules.items():
        for name, lines, branches in m.functions:
            out[path, name] = max(out.get((path, name), (0, 0)), (lines, branches), key=lambda f: (f[1], f[0]))
    return out


def report(points: list[Snapshot], commits: int, touched: Counter, days: int) -> list[str]:
    """`points` are the newest first; the second is the baseline, where there is one."""
    now, old = points[0], points[1] if len(points) > 1 else None
    out = ["## Code trends", ""]
    if old:
        out.append(f"`{now.commit[:12]}` ({now.day}) against `{old.commit[:12]}` ({old.day}), {commits} commits before.")
    else:
        out.append(f"> **No baseline:** {days} days before `{now.commit[:12]}` ({now.day}) there was no code yet. Nothing "
                   f"is compared, and all {commits} commits are counted.")
    out += ["", "This is advice about where to look, and never a failure: `docs/dev/ci.md` says how to read it."]

    past = points[::-1]
    columns = [dict(totals(s)) for s in past]
    out += ["", f"### In all, every {days} days", ""]
    out += table(["", *(s.day for s in past)], [[n, *(f"{c[n]:,}" for c in columns)] for n in columns[-1]])

    before = crates(old) if old else {}
    rows = []
    for name, (lines, tests, public) in crates(now).items():
        was = before.get(name, (0, 0, 0)) if old else (None, None, None)
        shown = ["", ""] if public is None else [f"{public:,}", change(public, was[2] or 0 if old else None)]
        rows.append([f"`{name}`", f"{lines:,}", change(lines, was[0]), f"{tests:,}", change(tests, was[1]), *shown])
    out += ["", "### Crates", "", *table(["Crate", "Lines", "Change", "Tests", "Change", "Public items", "Change"], rows)]
    if old:
        out += ["", "### Structure", "", *structure(now, old)]

    shipped = {p: m for p, m in now.modules.items() if m.lines}
    branches = lambda p: f"{shipped[p].branches:,}" if p.endswith(".rs") else ""
    if old:
        grown = sorted(((m.lines - old.modules.get(p, Module()).lines, p) for p, m in shipped.items()), key=lambda g: (-g[0], g[1]))
        rows = [[f"`{p}`", f"{shipped[p].lines:,}", f"{more:+,}" if p in old.modules else "new", branches(p),
                 change(shipped[p].branches, old.modules.get(p, Module()).branches) if branches(p) else "", touched[p]]
                for more, p in grown[:ROWS] if more > 0]
        out += ["", "### Files that grew most", ""]
        out += table(["File", "Lines", "Change", "Branches", "Change", "Commits"], rows) if rows else ["None grew."]

    often = sorted((p for p in shipped if touched[p]), key=lambda p: (-touched[p], -shipped[p].branches, p))
    rows = [[f"`{p}`", touched[p], f"{shipped[p].lines:,}", branches(p)] for p in often[:ROWS]]
    out += ["", "### Files changed most often", "", *table(["File", "Commits", "Lines", "Branches"], rows)]

    hardest, was = functions(now), functions(old) if old else {}
    rows = [[f"`{name}` in `{path}`", f"{branches:,}", change(branches, was[path, name][1]) if (path, name) in was else "new" if old else "",
             f"{lines:,}", touched[path]]
            for (path, name), (lines, branches) in sorted(hardest.items(), key=lambda f: (-f[1][1], f[0]))[:ROWS]]
    out += ["", "### Functions with the most branches", ""]
    out += table(["Function", "Branches", "Change", "Lines", "Commits to its file"], rows)
    return out


def main() -> int:
    def positive(text: str) -> int:
        if (value := int(text)) < 1:
            raise ValueError
        return value

    parser = argparse.ArgumentParser()
    parser.add_argument("--days", type=positive, default=14)
    parser.add_argument("--at", default="HEAD")
    parser.add_argument("--base", action="store_true")
    args = parser.parse_args()
    try:
        history = History()
        commits = [history.commit(args.at)]
        if args.base:
            print(history.before(commits[0], args.days))
            return 0
        for n in range(1, POINTS + 1):
            earlier = history.before(commits[0], args.days * n)
            # The same one again after a time without a change.
            if earlier and earlier not in commits:
                commits.append(earlier)
        # An early commit can be from before there was any code.
        points = [s for s in map(history.snapshot, commits) if any(p.endswith(".rs") for p in s.modules)]
        if not points or points[0].commit != commits[0]:
            raise Broken(f"{args.at} has no Rust source under crates/")
        count, touched = history.changes(points[1].commit if len(points) > 1 else "", commits[0])
        print("\n".join(report(points, count, touched, args.days)))
        return 0
    except (Broken, OSError, ValueError) as e:
        print(f"::error title=Code trends::nothing could be measured: {e}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    # Into a file or a pipe, Windows would use the system's own encoding, which can't write every sign.
    sys.stdout.reconfigure(encoding="utf-8")
    sys.exit(main())
