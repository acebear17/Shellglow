#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Checks the crate boundaries and dependency rules the ADRs have already decided. Builds nothing.

    python3 scripts/quality/architecture.py

Rules are read from `cargo metadata` and the manifests, not searched for in the source. Each one names the
decision it comes from; a new rule needs a decision first (AGENTS.md, "Ground truth"). Something that breaks a
rule but is accepted for now goes in ACCEPTED with its issue, so that only new breaks fail.
"""

import json
import subprocess
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]

# (rule, subject) -> why, with the issue that will remove it. Nothing breaks a rule today.
ACCEPTED: dict[tuple[str, str], str] = {}

# What a crate's shipped code must never reach, directly or through another crate of the workspace.
# (EVERY, {…}) stands for every other crate of the workspace except those named.
EVERY = object()
BOUNDARIES = {
    "shellglow-core": (
        {"shellglow-ui", "shellglow-mcp", "shellglow-script", "shellglow-editor", "shellglow-editor-ui"},
        "ADR 0001 #5, ADR 0049 D2 and ADR 0055: core is headless, and knows neither its adapters nor the editor",
    ),
    "shellglow-mcp": (
        {"shellglow-ui", "shellglow-editor-ui"},
        "ADR 0001 #5 and AGENTS.md: the MCP server is a peer of the window, over the same core",
    ),
    "shellglow-script": (
        {"shellglow-ui", "shellglow-mcp", "shellglow-editor-ui"},
        "ADR 0049 D2: the script engine sits beside the window and the MCP server, over core",
    ),
    "shellglow-editor": (
        (EVERY, {"shellglow-osbind"}),
        "ADR 0055: the editor engine knows nothing of the rest of Shellglow (only osbind, for replacing files)",
    ),
    "shellglow-editor-ui": (
        (EVERY, {"shellglow-editor", "shellglow-osbind"}),
        "ADR 0055: the editor's components don't know what the application is",
    ),
}

# Crates with no window: no UI toolkit anywhere below them.
HEADLESS = {
    "shellglow-core": "ADR 0001 #5",
    "shellglow-mcp": "ADR 0001 #5 and AGENTS.md",
    "shellglow-script": "ADR 0049 D2",
    "shellglow-editor": "ADR 0055",
}
UI_TOOLKIT = ("slint", "i-slint-", "winit", "softbuffer", "tray-icon")

# What one crate has for all the others: only its shipped code may name these packages, the others go through it.
OWNERS = {
    "russh": ("shellglow-core", "ADR 0001 #3 and #5: SSH is behind core's interface"),
    "russh-sftp": ("shellglow-core", "ADR 0001 #3 and #5: SFTP is behind core's interface"),
    "alacritty_terminal": ("shellglow-core", "ADR 0001 #4 and #5: the terminal is behind core's interface"),
    "rusqlite": ("shellglow-core", "ADR 0001 #5 and ADR 0004 #3: the app's data is one database, behind core's interface"),
    "rmcp": ("shellglow-mcp", "ADR 0003: MCP is an adapter of its own over core"),
    "mlua": ("shellglow-script", "ADR 0049 D2: only the script engine's users build the Lua interpreter"),
}

# Raw Windows bindings can only be called from unsafe code.
RAW_WINDOWS = {"windows-sys", "windows", "winapi", "ntapi"}

TEST_ONLY = {"i-slint-backend-testing", "proptest", "ironrdp-acceptor"}
TEST_ONLY_FEATURES = {("tokio", "test-util")}

# Features the shipped build must never turn on.
REFUSED_FEATURES = {
    "slint": (
        {"renderer-skia", "renderer-femtovg"},
        "ADR 0021 R4: the software renderer is the only one shipped; measure Skia behind `skia-eval`",
    ),
}
# Features that must stay on.
REQUIRED_FEATURES = {
    "log": (
        {"max_level_off", "release_max_level_off"},
        "Cargo.toml: rPGP logs secret keys at debug level, so logging is compiled out",
    ),
}
DENIED_LINTS = {"unwrap_used", "expect_used", "indexing_slicing", "panic"}


class Failure:
    def __init__(self, rule: str, subject: str, where: str, why: str, fix: str):
        self.rule, self.subject, self.where, self.why, self.fix = rule, subject, where, why, fix

    def __str__(self) -> str:
        return (
            f"{self.rule}: {self.subject}\n    where: {self.where}\n    rule:  {self.why}\n    fix:   {self.fix}"
        )


class Workspace:
    """The parts of `cargo metadata` the rules ask about."""

    def __init__(self, metadata: dict):
        self.packages = {p["id"]: p for p in metadata["packages"]}
        self.members = {self.packages[i]["name"]: self.packages[i] for i in metadata["workspace_members"]}
        self.nodes = {n["id"]: n for n in metadata["resolve"]["nodes"]}

    def below(self, crate: str) -> dict[str, list[str]]:
        """Every package `crate`'s shipped code is built with, on any target, with the way it is reached.
        Development and build dependencies don't count."""
        start = self.members[crate]["id"]
        found: dict[str, list[str]] = {}
        ways = {start: [crate]}
        queue = [start]
        while queue:
            at = queue.pop(0)
            for dep in self.nodes[at]["deps"]:
                if dep["pkg"] in ways or not any(k["kind"] is None for k in dep["dep_kinds"]):
                    continue
                name = self.packages[dep["pkg"]]["name"]
                ways[dep["pkg"]] = ways[at] + [name]
                found.setdefault(name, ways[dep["pkg"]])
                queue.append(dep["pkg"])
        return found

    def circles(self) -> list[list[str]]:
        """Crates that need each other. Cargo refuses it in shipped code, but not through development dependencies."""
        ids = {p["id"]: name for name, p in self.members.items()}
        needs = {name: sorted(ids[d["pkg"]] for d in self.nodes[i]["deps"] if d["pkg"] in ids) for i, name in ids.items()}
        found: dict[frozenset[str], list[str]] = {}
        for start in sorted(needs):
            queue, seen = [[start]], set()
            while queue:
                way = queue.pop(0)
                for name in needs[way[-1]]:
                    if name == start and len(way) > 1:
                        found.setdefault(frozenset(way), [*way, start])
                    elif name not in seen and name != start:
                        seen.add(name)
                        queue.append([*way, name])
        return list(found.values())


def check_graph(ws: Workspace) -> list[Failure]:
    out = []
    below = {name: ws.below(name) for name in ws.members}

    for crate, (refused, why) in BOUNDARIES.items():
        if crate not in ws.members:
            out.append(Failure("crate-boundary", crate, "Cargo.toml", "a rule names a crate that is gone",
                               "update BOUNDARIES in scripts/quality/architecture.py with the decision"))
            continue
        if isinstance(refused, tuple):
            refused = set(ws.members) - refused[1] - {crate}
        for other in sorted(refused & below[crate].keys()):
            out.append(Failure("crate-boundary", f"{crate} -> {other}", " -> ".join(below[crate][other]), why,
                               "remove the dependency; a new boundary needs an ADR"))

    for name, (owner, why) in OWNERS.items():
        if owner not in ws.members:
            out.append(Failure("crate-ownership", owner, "Cargo.toml", "a rule names a crate that is gone",
                               "update OWNERS in scripts/quality/architecture.py with the decision"))
        for crate, package in ws.members.items():
            if crate != owner and any(d["name"] == name and d["kind"] != "dev" for d in package["dependencies"]):
                out.append(Failure("crate-ownership", f"{crate} -> {name}", f"crates/{crate}/Cargo.toml", why,
                                   f"use what {owner} offers, or add to its interface"))

    for crate, why in HEADLESS.items():
        for name, way in sorted(below.get(crate, {}).items()):
            if name.startswith(UI_TOOLKIT):
                out.append(Failure("headless", f"{crate} -> {name}", " -> ".join(way),
                                   f"{why}: {crate} has no UI", "move what needs it to shellglow-ui"))

    for crate, package in ws.members.items():
        manifest = f"crates/{crate}/Cargo.toml"
        for dep in package["dependencies"]:
            if dep["name"] in RAW_WINDOWS and crate != "shellglow-osbind":
                out.append(Failure("unsafe-bindings", f"{crate} -> {dep['name']}", manifest,
                                   "ADR 0021 R9: only shellglow-osbind calls the system through unsafe code",
                                   "add a safe function to shellglow-osbind and call that"))
            if dep["kind"] is not None:
                continue
            extra = {f for n, f in TEST_ONLY_FEATURES if n == dep["name"] and f in dep["features"]}
            if dep["name"] in TEST_ONLY or extra:
                out.append(Failure("test-code-shipped", f"{crate} -> {dep['name']} {' '.join(extra)}".strip(),
                                   manifest, "test tools belong to tests (Cargo.toml, ADR 0002 #6)",
                                   "move it to [dev-dependencies]"))

    for node in ws.nodes.values():
        name, on = ws.packages[node["id"]]["name"], set(node["features"])
        refused, why = REFUSED_FEATURES.get(name, (set(), ""))
        for feature in sorted(refused & on):
            out.append(Failure("feature-refused", f"{name}/{feature}", "Cargo.toml", why,
                               "turn the feature off by default"))
        required, why = REQUIRED_FEATURES.get(name, (set(), ""))
        for feature in sorted(required - on):
            out.append(Failure("feature-required", f"{name}/{feature}", "Cargo.toml", why, "turn it on again"))
    return out


def check_manifests(ws: Workspace, root: Path) -> list[Failure]:
    out = []
    lints = tomllib.loads((root / "Cargo.toml").read_text("utf-8"))["workspace"].get("lints", {}).get("clippy", {})
    for lint in sorted(DENIED_LINTS):
        level = lints.get(lint)
        if (level.get("level") if isinstance(level, dict) else level) not in ("deny", "forbid"):
            out.append(Failure("lints", f"clippy::{lint}", "Cargo.toml", "ADR 0002 #5: this lint is denied",
                               'set it to "deny" in [workspace.lints.clippy]'))
    for crate, package in ws.members.items():
        path = Path(package["manifest_path"])
        manifest = tomllib.loads(path.read_text("utf-8"))
        where = path.relative_to(root).as_posix() if path.is_relative_to(root) else str(path)
        if manifest.get("lints", {}).get("workspace") is not True:
            out.append(Failure("lints", crate, where, "ADR 0002 #5: every crate has the workspace's lints",
                               "add [lints] workspace = true"))
        if package["license"] != "GPL-3.0-only":
            out.append(Failure("licence", crate, where, "ADR 0002 #1: all Shellglow code is GPL-3.0-only",
                               "add license.workspace = true"))
        if crate == "shellglow-osbind":
            continue
        # The crate's root: its library, or its program where it has no library.
        roots = [t for t in package["targets"] if "lib" in t["kind"]] or [
            t for t in package["targets"] if "bin" in t["kind"]]
        for target in roots:
            text = Path(target["src_path"]).read_text("utf-8")
            if not any(f"#![{level}(unsafe_code)]" in text for level in ("forbid", "deny")):
                out.append(Failure("unsafe-code", crate, target["src_path"],
                                   "ADR 0021 R9: only shellglow-osbind has unsafe code",
                                   "start the crate with #![forbid(unsafe_code)]"))
    return out


def check_licence_lines(root: Path, files: list[str]) -> list[Failure]:
    out = []
    for name in files:
        with open(root / name, encoding="utf-8", errors="replace") as f:
            start = f.readline() + f.readline()
        if "SPDX-License-Identifier: GPL-3.0-only" not in start:
            out.append(Failure("licence-line", name, name, "AGENTS.md: every source file starts with its licence",
                               "start the file with `// SPDX-License-Identifier: GPL-3.0-only`"))
    return out


def report(failures: list[Failure], accepted: dict[tuple[str, str], str]) -> int:
    new = [f for f in failures if (f.rule, f.subject) not in accepted]
    for f in failures:
        if f not in new:
            print(f"accepted: {f.rule}: {f.subject}: {accepted[(f.rule, f.subject)]}")
    for rule, subject in accepted.keys() - {(f.rule, f.subject) for f in failures}:
        print(f"::warning::{rule}: {subject} is fixed: remove it from ACCEPTED in scripts/quality/architecture.py")
    for f in new:
        print(f)
        print(f"::error title=Architecture: {f.rule}::{f.subject}. {f.why}. Fix: {f.fix}")
    return len(new)


def main() -> int:
    run = lambda *a: subprocess.run(a, cwd=ROOT, check=True, stdout=subprocess.PIPE, encoding="utf-8").stdout
    ws = Workspace(json.loads(run("cargo", "metadata", "--locked", "--format-version", "1")))
    files = run("git", "ls-files", "-z", "*.rs", "*.slint", "*.sh", "*.ps1", "*.py").split("\0")
    failures = check_graph(ws) + check_manifests(ws, ROOT) + check_licence_lines(ROOT, [f for f in files if f])
    # No decision forbids this, so it is only said.
    for way in ws.circles():
        print(f"::warning title=Architecture: circle::{' -> '.join(way)}: these crates need each other through their tests")
    if bad := report(failures, ACCEPTED):
        print(f"{bad} broken rule(s)")
        return 1
    print(f"{len(ws.members)} crates and {len(files) - 1} source files follow the decided boundaries")
    return 0


if __name__ == "__main__":
    sys.exit(main())
