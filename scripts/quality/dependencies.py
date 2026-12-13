#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Reports, as Markdown, what a change does to the dependencies. It never fails for what it finds:
licences, advisories and sources are cargo-deny's to refuse (deny.toml).

    dependencies.py <commit it starts from>    what changed since then
    dependencies.py --duplicates               every package there in more than one version
    dependencies.py --unused                   what no source file names (needs cargo-machete)
"""

import re
import subprocess
import sys
import tomllib
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
# What cargo-machete can't see the use of.
EXPECTED = {
    "log": "named only to compile logging out (Cargo.toml)",
    "picky": "named only to hold its version (Cargo.toml)",
    "slint-build": "used by build.rs",
}
TABLES = ("dependencies", "dev-dependencies", "build-dependencies")


def git(*arguments: str) -> str:
    return subprocess.run(["git", *arguments], cwd=ROOT, check=True, stdout=subprocess.PIPE, encoding="utf-8").stdout


def locked(text: str) -> dict[str, set[str]]:
    out = defaultdict(set)
    for package in tomllib.loads(text).get("package", []):
        if "source" in package:
            out[package["name"]].add(package["version"])
    return dict(out)


def direct(manifests: dict[str, str]) -> dict[str, set[str]]:
    """Each dependency the crates name themselves, with the features they ask for."""
    parsed = [tomllib.loads(t) for t in manifests.values()]
    shared = {}
    for m in parsed:
        shared.update(m.get("workspace", {}).get("dependencies", {}))
    out: dict[str, set[str]] = defaultdict(set)
    for m in parsed:
        for where in [m, *m.get("target", {}).values()]:
            for table in TABLES:
                for name, asked in where.get(table, {}).items():
                    both = [asked, shared.get(name, {})] if isinstance(asked, dict) and asked.get("workspace") else [asked]
                    if any(isinstance(d, dict) and "path" in d for d in both):
                        continue
                    for d in both:
                        out[name].update(d.get("features", []) if isinstance(d, dict) else [])
                    out[name] |= set()
    return dict(out)


def several(packages: dict[str, set[str]]) -> dict[str, set[str]]:
    return {n: v for n, v in packages.items() if len(v) > 1}


def versions(found: set[str]) -> str:
    return ", ".join(sorted(found)) or "none"


def compare(old: dict, new: dict, old_direct: dict, new_direct: dict) -> tuple[list[str], list[str]]:
    """The report, and the direct dependencies that are new."""
    changed = sorted(n for n in old.keys() | new.keys() if old.get(n, set()) != new.get(n, set()))
    added = sorted(new_direct.keys() - old_direct.keys())
    features = [(n, sorted(new_direct[n] - old_direct[n])) for n in sorted(new_direct.keys() & old_direct.keys())]
    out = ["## Dependencies", ""]
    if not changed and not added and not any(f for _, f in features):
        return [*out, "No change."], added
    count = lambda p: sum(len(v) for v in p.values())
    out.append(f"{count(new)} packages ({count(new) - count(old):+d}), {len(several(new))} of them in more than one "
               f"version ({len(several(new)) - len(several(old)):+d}).")
    if added:
        out += ["", "New direct dependencies: " + ", ".join(f"`{n}`" for n in added)]
    for name, more in features:
        if more:
            out += ["", f"`{name}` is asked for more features: " + ", ".join(f"`{f}`" for f in more)]
    if changed:
        out += ["", "| Package | Before | After |", "|---|---|---|"]
        out += [f"| `{n}` | {versions(old.get(n, set()))} | {versions(new.get(n, set()))} |" for n in changed]
    return out, added


def unused(output: str) -> list[tuple[str, str]]:
    """The crate and the dependency of each finding of cargo-machete."""
    out, crate = [], None
    for line in output.splitlines():
        if m := re.match(r"^(\S+) -- .*Cargo\.toml:$", line):
            crate = m.group(1)
        elif (m := re.match(r"^\s+([\w-]+)$", line)) and crate:
            out.append((crate, m.group(1)))
        elif not line.strip():
            crate = None
    return out


def report_unused() -> int:
    run = subprocess.run(["cargo", "machete", "--with-metadata"], cwd=ROOT, stdout=subprocess.PIPE, encoding="utf-8")
    # 1: it found some. Anything else is a failure of its own.
    if run.returncode not in (0, 1):
        return run.returncode
    print("## Dependencies no source file names\n")
    found = [(c, d) for c, d in unused(run.stdout) if d not in EXPECTED]
    print("\n".join(f"- `{d}` in `{c}`" for c, d in found) or "None.")
    print("\nNot counted: " + "; ".join(f"`{d}`, {why}" for d, why in EXPECTED.items()) + ".")
    return 0


def main() -> int:
    if sys.argv[1:] == ["--unused"]:
        return report_unused()
    now = locked((ROOT / "Cargo.lock").read_text("utf-8"))
    if sys.argv[1:] == ["--duplicates"]:
        print("## Packages in more than one version\n\n| Package | Versions |\n|---|---|")
        for name, found in sorted(several(now).items()):
            print(f"| `{name}` | {versions(found)} |")
        return 0
    since = sys.argv[1]
    names = lambda listed: [n for n in listed.split("\0") if n == "Cargo.toml" or
                            (n.startswith("crates/") and n.endswith("/Cargo.toml"))]
    before = {n: git("show", f"{since}:{n}") for n in names(git("ls-tree", "-r", "-z", "--name-only", since))}
    after = {n: (ROOT / n).read_text("utf-8") for n in names(git("ls-files", "-z"))}
    lines, added = compare(locked(git("show", f"{since}:Cargo.lock")), now, direct(before), direct(after))
    print("\n".join(lines))
    if added and not git("diff", "--name-only", since, "HEAD", "--", "docs/adr"):
        print(f"::warning title=New dependency::{', '.join(added)}: a new dependency is an architectural decision "
              "and needs an ADR (AGENTS.md, Ground truth)", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
