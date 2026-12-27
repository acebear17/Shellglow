#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Whether an unpacked package holds the release's texts and programs, all of them and no others. Run by check.sh.

    contents.py [--trial] <package name> <the release's source tree> <the unpacked package>

With --trial, also for a release that is too old to be published: one without THIRD-PARTY-NOTICES.txt, or without one
of the programs a package has to have today. What such a release does have is compared all the same.
"""
import hashlib
import sys
import tomllib
from pathlib import Path

TEXTS = ("LICENSE", "THIRD-PARTY-NOTICES.txt")
PROGRAMS = {"shellglow", "shellglow-mcp", "shellglow-script-worker"}


def problems(package: str, source: Path, inside: Path, trial: bool) -> list[str]:
    found = []
    # The texts, by their content: a release may name or place them otherwise.
    fonts = sorted((source / "assets" / "fonts").glob("*.txt"))
    texts = {}
    for path in [source / name for name in TEXTS] + fonts:
        name = path.relative_to(source).as_posix()
        if path.is_file() and path.read_bytes().strip():
            texts[hashlib.sha256(path.read_bytes()).hexdigest()] = name
        elif not trial or name == "LICENSE":
            found.append(f"the release has no {name}")
    if not fonts:
        found.append("the release has no text of a font")
    licences = inside / "usr" / "share" / "licenses"
    if (there := sorted(p.name for p in licences.glob("*"))) != [package]:
        found.append(f"its licences are in {there}, not in {package}")
    kept = {}
    for path in sorted(p for p in licences.rglob("*") if p.is_symlink() or not p.is_dir()):
        name = path.relative_to(licences).as_posix()
        if path.is_symlink():
            found.append(f"{name} is a link")
            continue
        kept[hashlib.sha256(path.read_bytes()).hexdigest()] = name
    found += [f"the package lacks {name}, or has it with other words" for sha, name in texts.items() if sha not in kept]
    found += [f"{name} is no text of the release" for sha, name in kept.items() if sha not in texts]
    # The programs: those the release's own .rpm is told to hold.
    with open(source / "crates" / "shellglow-ui" / "Cargo.toml", "rb") as f:
        assets = tomllib.load(f)["package"]["metadata"]["generate-rpm"]["assets"]
    expected = {a["dest"].removeprefix("/usr/bin/") for a in assets if a["dest"].startswith("/usr/bin/")}
    if not trial and (missing := PROGRAMS - expected):
        found.append(f"the release has no {', '.join(sorted(missing))}")
    programs = {p.name: p for p in (inside / "usr" / "bin").glob("*")}
    if set(programs) != expected:
        found.append(f"its programs are {sorted(programs)}, not {sorted(expected)}")
    found += [f"{name} is no program" for name, p in sorted(programs.items())
              if p.is_symlink() or not p.is_file() or p.stat().st_mode & 0o777 != 0o755 or not p.stat().st_size]
    return found


def main(argv: list[str]) -> int:
    trial = "--trial" in argv
    names = [a for a in argv if a != "--trial"]
    if len(names) != 3:
        print("usage: contents.py [--trial] <package name> <source tree> <unpacked package>", file=sys.stderr)
        return 2
    found = problems(names[0], Path(names[1]), Path(names[2]), trial)
    for problem in found:
        print(f"::error::{problem}")
    if not found:
        print("the texts and the programs are the release's, all of them")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
