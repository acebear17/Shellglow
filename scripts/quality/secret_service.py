#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Checks that the temporary exceptions in deny.toml for the Linux keyring's old D-Bus crates stay as narrow as
they were accepted. Builds nothing and asks no network.

    python3 scripts/quality/secret_service.py

keyring 3 reaches the Secret Service through zbus 4, which gets no more fixes. deny.toml accepts its advisories
until LAST_DAY, for these versions and these parents only. Cargo.lock holds every dependency of every platform
and feature, so a new way into the old crates shows there. Once keyring no longer needs them, remove the
exceptions and this check.
"""

import sys
import tomllib
from datetime import date, datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
LAST_DAY = date(2027, 1, 31)
CRATES_IO = "registry+https://github.com/rust-lang/crates.io-index"

# The only old versions allowed, and exactly what may depend on each. `None`: every version is looked at,
# otherwise only those below this major version.
CHAIN = {
    "keyring": (None, "3.6.3", {"shellglow-core", "shellglow-osbind"}),
    "secret-service": (None, "4.0.0", {"keyring 3.6.3"}),
    "zbus": (5, "4.4.0", {"keyring 3.6.3", "secret-service 4.0.0"}),
    "zbus_names": (4, "3.0.0", {"zbus 4.4.0"}),
    "zvariant": (5, "4.2.0", {"zbus 4.4.0", "zbus_names 3.0.0"}),
}

# Advisory -> the crate of CHAIN it is accepted for.
ADVISORIES = {
    "RUSTSEC-2026-0724": "zbus",
    "RUSTSEC-2026-0740": "zbus",
    "RUSTSEC-2026-0741": "zvariant",
    "RUSTSEC-2026-0752": "zbus",
}


def parents_of(packages):
    """(name, version) -> the packages that depend on it: `name version`, or the name of a crate of ours."""
    versions = {}
    for package in packages:
        versions.setdefault(package["name"], []).append(package["version"])
    parents = {}
    for package in packages:
        own = "source" not in package
        parent = package["name"] if own else f"{package['name']} {package['version']}"
        for dependency in package.get("dependencies", []):
            # Cargo writes the version only where the name alone isn't enough.
            name, *rest = dependency.split(" ")
            version = rest[0] if rest else versions[name][0]
            parents.setdefault((name, version), set()).add(parent)
    return parents


def check_lock(lock):
    packages = lock["package"]
    parents = parents_of(packages)
    problems = []
    for name, (below, version, allowed) in CHAIN.items():
        found = [p for p in packages if p["name"] == name
                 and (below is None or int(p["version"].split(".")[0]) < below)]
        if [p["version"] for p in found] != [version]:
            there = ", ".join(p["version"] for p in found) or "none"
            problems.append(f"{name}: expected only {version}, found {there}")
            continue
        if found[0].get("source") != CRATES_IO:
            problems.append(f"{name} {version}: not from crates.io")
        actual = parents.get((name, version), set())
        problems += [f"{name} {version}: {parent} depends on it now" for parent in sorted(actual - allowed)]
        problems += [f"{name} {version}: {parent} no longer depends on it" for parent in sorted(allowed - actual)]
    return problems


def check_exceptions(deny, today):
    problems = []
    if today > LAST_DAY:
        problems.append(f"the exceptions ended on {LAST_DAY}")
    entries = {}
    for entry in deny["advisories"]["ignore"]:
        entry = {"id": entry} if isinstance(entry, str) else entry
        entries.setdefault(entry["id"], []).append(entry)
    for advisory, name in ADVISORIES.items():
        allowed = sorted(parent.replace(" ", "@") for parent in CHAIN[name][2])
        found = entries.get(advisory, [])
        if len(found) != 1:
            problems.append(f"deny.toml: expected one entry for {advisory}, found {len(found)}")
        elif found[0].get("expiry") != str(LAST_DAY) or sorted(found[0].get("allow", [])) != allowed:
            problems.append(f"deny.toml: {advisory} must end on {LAST_DAY} and allow only {', '.join(allowed)}")
    return problems


def main(root=ROOT, today=None):
    lock = tomllib.loads((root / "Cargo.lock").read_text(encoding="utf-8"))
    deny = tomllib.loads((root / "deny.toml").read_text(encoding="utf-8"))
    problems = check_lock(lock) + check_exceptions(deny, today or datetime.now(timezone.utc).date())
    for problem in problems:
        print(f"::error::Secret Service exceptions: {problem}")
    if not problems:
        for advisory, name in ADVISORIES.items():
            print(f"::warning::{advisory} is accepted for {name} {CHAIN[name][1]} until {LAST_DAY}")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
