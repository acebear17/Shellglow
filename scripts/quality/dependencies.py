#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Reports, as Markdown, what a change does to the dependencies. It never fails for what it finds:
licences, advisories and sources are cargo-deny's to refuse (deny.toml).

    dependencies.py <commit it starts from>    what changed since then
    dependencies.py --duplicates               every package there in more than one version
    dependencies.py --unused                   what no source file names (needs cargo-machete)
    dependencies.py --outdated                 newer versions there are; asks crates.io, and updates nothing
"""

import os
import re
import subprocess
import sys
import tomllib
from collections import defaultdict
from pathlib import Path
from typing import Iterator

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


def used(text: str) -> set[tuple[str, str]]:
    """The packages, with their versions, that the lock file gives the crates themselves."""
    packages = tomllib.loads(text).get("package", [])
    only = {p["name"]: p["version"] for p in packages}
    # A name alone when there is one version of it, else "name version".
    return {(d.split()[0], d.split()[1] if " " in d else only[d]) for p in packages if "source" not in p
            for d in p.get("dependencies", [])}


def named(manifests: dict[str, str]) -> Iterator[tuple[str, list[str | dict]]]:
    """Each dependency from outside a crate names itself, by its own name when the crate gives it another, with what
    the crate and the workspace ask of it."""
    parsed = [tomllib.loads(t) for t in manifests.values()]
    shared = {}
    for m in parsed:
        shared.update(m.get("workspace", {}).get("dependencies", {}))
    for m in parsed:
        for where in [m, *m.get("target", {}).values()]:
            for table in TABLES:
                for name, asked in where.get(table, {}).items():
                    both = [asked, shared.get(name, {})] if isinstance(asked, dict) and asked.get("workspace") else [asked]
                    tables = [d for d in both if isinstance(d, dict)]
                    if not any("path" in d for d in tables):
                        yield next((d["package"] for d in tables if "package" in d), name), both


def direct(manifests: dict[str, str]) -> dict[str, set[str]]:
    """Each dependency the crates name themselves, with the features they ask for."""
    out: dict[str, set[str]] = defaultdict(set)
    for name, both in named(manifests):
        out[name].update(f for d in both if isinstance(d, dict) for f in d.get("features", []))
    return dict(out)


def asked(manifests: dict[str, str]) -> dict[str, set[str]]:
    """The versions the crates ask for, as written."""
    out: dict[str, set[str]] = defaultdict(set)
    for name, both in named(manifests):
        out[name].update(v for d in both if (v := d.get("version") if isinstance(d, dict) else d))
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


def outdated(output: str) -> tuple[list[tuple[str, str, str]], list[tuple[str, str, str]], list[tuple[str, str]]]:
    """From what `cargo update --dry-run --verbose` says: the package, its version and a newer one, for those the
    manifests hold back and for those `cargo update` would take; and what it would add, with its version."""
    if not re.search(r"^\s*Locking \d+ package", output, re.M):
        raise ValueError("cargo didn't say what it would update")
    held = re.findall(r"^\s*Unchanged (\S+) v(\S+) \(available: v([^\s,)]+)", output, re.M)
    waiting = []
    for name, old, new, newest in re.findall(
            r"^\s*Updating (\S+) v(\S+) -> v(\S+)(?: \(available: v([^\s,)]+))?", output, re.M):
        waiting.append((name, old, new))
        if newest:
            held.append((name, old, newest))
    return sorted(held), sorted(waiting), sorted(re.findall(r"^\s*Adding (\S+) v(\S+)", output, re.M))


def report_outdated(lock: str, wanted: dict[str, set[str]]) -> int:
    ours = used(lock)
    run = subprocess.run(["cargo", "update", "--dry-run", "--verbose"], cwd=ROOT, stdout=subprocess.PIPE,
                         stderr=subprocess.STDOUT, encoding="utf-8", env={**os.environ, "CARGO_TERM_COLOR": "never"})
    try:
        if run.returncode:
            raise ValueError(f"cargo update ended with {run.returncode}")
        held, waiting, added = outdated(run.stdout)
    except ValueError as e:
        print(f"{run.stdout}\n::error title=Newer versions::{e}", file=sys.stderr)
        return 2
    print("## Newer versions of the dependencies\n\nNothing was updated. `Cargo.toml` says which updates are reviewed "
          "by hand, and why some are held; `advisories` says which versions are unsafe.")
    print("\n### Held back by what the crates ask for\n\n| Dependency | Now | Newer | Asked for, in all crates |\n|---|---|---|---|")
    for name, old, new in held:
        if (name, old) in ours:
            print(f"| `{name}` | {old} | {new} | {', '.join(f'`{v}`' for v in sorted(wanted.get(name, ())))} |")
    print("\n### `cargo update` would take\n\n| Dependency | Now | Then |\n|---|---|---|")
    for name, old, new in waiting:
        if (name, old) in ours:
            print(f"| `{name}` | {old} | {new} |")
    # A second version of a package: for a crate that asks for it, or only for another package.
    now = locked(lock)
    if beside := [f"`{name}` {new} beside {versions(now[name])}" for name, new in added if name in now]:
        print(f"\nIt would also add {', '.join(beside)}.")
    for what, found in (("held back by other packages", held), ("<code>cargo update</code> would take", waiting)):
        others = [f"`{name}` {old} → {new}" for name, old, new in found if (name, old) not in ours]
        if others:
            print(f"\n<details><summary>{len(others)} that no crate names itself, {what}</summary>\n\n"
                  f"{', '.join(others)}\n\n</details>")
    return 0


def main() -> int:
    if sys.argv[1:] == ["--unused"]:
        return report_unused()
    names = lambda listed: [n for n in listed.split("\0") if n == "Cargo.toml" or
                            (n.startswith("crates/") and n.endswith("/Cargo.toml"))]
    after = {n: (ROOT / n).read_text("utf-8") for n in names(git("ls-files", "-z"))}
    lock = (ROOT / "Cargo.lock").read_text("utf-8")
    if sys.argv[1:] == ["--outdated"]:
        return report_outdated(lock, asked(after))
    now = locked(lock)
    if sys.argv[1:] == ["--duplicates"]:
        print("## Packages in more than one version\n\n| Package | Versions |\n|---|---|")
        for name, found in sorted(several(now).items()):
            print(f"| `{name}` | {versions(found)} |")
        return 0
    since = sys.argv[1]
    before = {n: git("show", f"{since}:{n}") for n in names(git("ls-tree", "-r", "-z", "--name-only", since))}
    lines, added = compare(locked(git("show", f"{since}:Cargo.lock")), now, direct(before), direct(after))
    print("\n".join(lines))
    if added and not git("diff", "--name-only", since, "HEAD", "--", "docs/adr"):
        print(f"::warning title=New dependency::{', '.join(added)}: a new dependency is an architectural decision "
              "and needs an ADR (AGENTS.md, Ground truth)", file=sys.stderr)
    return 0


if __name__ == "__main__":
    # Into a file or a pipe, Windows would use the system's own encoding, which can't write every sign.
    sys.stdout.reconfigure(encoding="utf-8")
    sys.exit(main())
