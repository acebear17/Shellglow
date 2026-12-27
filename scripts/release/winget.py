#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""What winget.yml asks before and after it sends a release to winget's catalog, microsoft/winget-pkgs. Only reads:
wingetcreate is what sends (docs/dev/winget.md).

    python3 scripts/release/winget.py plan [--version 0.4.0] [--again=true]
    python3 scripts/release/winget.py verify --version 0.4.0 --manifests winget
    python3 scripts/release/winget.py confirm --version 0.4.0 --manifests winget

`plan` picks the newest full release, or the one named, and says whether it still has to be sent: not when the catalog
has it or a pull request for it is there. It refuses a draft, a pre-release, a release whose files can still change,
and those before 0.4.0, which had an installer for each scope (ADR 0034). `verify` refuses manifests that don't name
exactly the published installers, by their own addresses, with the SHA-256 GitHub has for them. `confirm` finds the
pull request made from the manifests and refuses it when it says something else.

Needs `gh` with a token that can read public repositories: GH_TOKEN, and GITHUB_REPOSITORY for the releases. The
answers go to GITHUB_OUTPUT and GITHUB_STEP_SUMMARY too, where those are set.

    exit 0   an answer, "nothing to send" among them
    exit 1   refused
    exit 2   GitHub couldn't be asked
"""

import argparse
import json
import os
import re
import subprocess
import sys
import time
from pathlib import Path
from typing import Any, Callable, NamedTuple
from urllib.parse import quote

IDENTIFIER = "Shellglow.Shellglow"
CATALOG = "microsoft/winget-pkgs"
FOLDER = "manifests/s/Shellglow/Shellglow"
# The first release with one installer for both scopes: what packaging/winget/make.ps1 writes about.
FIRST = (0, 4, 0)
# The machine each architecture's installer is tried on. One without a machine is refused, not sent untried.
RUNNERS = {"x64": "windows-latest", "arm64": "windows-11-arm"}
FILES = (f"{IDENTIFIER}.installer.yaml", f"{IDENTIFIER}.locale.en-US.yaml", f"{IDENTIFIER}.yaml")
VERSION = re.compile(r"(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)")
# What of the installer manifest decides what winget downloads and runs, dependencies among it. The order counts: winget takes the first
# entry that fits.
TELLING = ("Architecture", "InstallerType", "Scope", "InstallerUrl", "InstallerSha256", "Custom", "ProductCode",
           "UpgradeCode", "ElevationRequirement", "PackageIdentifier", "MinimumVersion")

# Gives the answer of GitHub's REST API to a path, or None when there is nothing there.
Get = Callable[[str], Any]


class Refused(Exception):
    """The release, or what was made of it, isn't what may be sent."""


class Unanswered(Exception):
    """GitHub couldn't be asked."""


class Plan(NamedTuple):
    version: str
    previous: str
    architectures: tuple[str, ...]
    send: bool
    title: str
    reason: str
    open: bool = False  # a pull request for this version is there, and open


def github(path: str) -> Any:
    done = subprocess.run(["gh", "api", path], capture_output=True, text=True, encoding="utf-8", check=False)
    if done.returncode == 0:
        return json.loads(done.stdout)
    if "HTTP 404" in done.stderr:
        return None
    raise Unanswered(f"{path}: {done.stderr.strip()}")


def number(version: str) -> tuple[int, ...] | None:
    """A full release's version as numbers; None for a pre-release or anything else."""
    found = VERSION.fullmatch(version)
    return tuple(int(n) for n in found.groups()) if found else None


def full_releases(get: Get, repository: str) -> dict[tuple[int, ...], dict]:
    """The published full releases by version. A draft and a pre-release aren't among them, whatever their tag."""
    found = {}
    for release in get(f"repos/{repository}/releases?per_page=100") or []:
        version = number(release["tag_name"].removeprefix("v"))
        if version and release["tag_name"].startswith("v") and not release["draft"] and not release["prerelease"]:
            found[version] = release
    return found


def installers(release: dict, version: str) -> dict[str, dict]:
    """The installers of a release by architecture, each with its address and SHA-256."""
    if release.get("immutable") is not True:
        raise Refused(f"the files of {version} can still be changed: only an immutable release is sent")
    found = {}
    for asset in release["assets"]:
        # The copies under 0.3.1's names end in -user.msi, and are the same files (ADR 0034 item 19).
        name = re.fullmatch(rf"Shellglow-{re.escape(version)}-(\w+)\.msi", asset["name"])
        if not name:
            continue
        digest = re.fullmatch(r"sha256:([0-9a-f]{64})", asset.get("digest") or "")
        if asset.get("state") != "uploaded" or not digest:
            raise Refused(f"{asset['name']} has no SHA-256 on GitHub, or isn't complete")
        if name[1] not in RUNNERS:
            raise Refused(f"{asset['name']}: there is no machine to try {name[1]} on (RUNNERS)")
        found[name[1]] = {"url": asset["browser_download_url"], "sha256": digest[1].upper()}
    if not found:
        raise Refused(f"{version} has no Windows installer")
    return found


def pull_requests(get: Get) -> list[dict]:
    """The catalog's pull requests about this package, open and closed. A new one can take minutes to be found by a
    search, so the newest open ones are read as well."""
    asked = quote(f'repo:{CATALOG} is:pr in:title "{IDENTIFIER}"')
    found = {}
    answer = get(f"search/issues?q={asked}&per_page=100") or {}
    if answer.get("incomplete_results"):
        raise Unanswered("the search for pull requests stopped before its end")
    for pull in answer.get("items", []):
        merged = (pull.get("pull_request") or {}).get("merged_at")
        found[pull["number"]] = {**pull, "merged": bool(merged)}
    for pull in get(f"repos/{CATALOG}/pulls?state=open&sort=created&direction=desc&per_page=100") or []:
        found[pull["number"]] = {**pull, "merged": False}
    # A pull request that takes a version out doesn't send it.
    return [p for _, p in sorted(found.items()) if IDENTIFIER.lower() in words(p["title"])
            and not re.match(r"\W*(remove|delete|automatic deletion)", p["title"], re.IGNORECASE)]


def words(title: str) -> set[str]:
    return {w.strip(".").lower() for w in re.findall(r"[\w.+-]+", title)}


def reason_not_to_send(get: Get, version: str, catalog: list[str], again: bool) -> tuple[str | None, bool]:
    """Why not, if so, and whether that is an open pull request for this version."""
    if version in catalog:
        return f"winget's catalog has {version}", False
    pulls = pull_requests(get)
    same = [p for p in pulls if version in words(p["title"])]
    for pull in same:
        if pull["state"] == "open":
            return f"a pull request for {version} is open: {pull['html_url']}", True
        if pull["merged"]:
            return f"the pull request for {version} was merged: {pull['html_url']}", False
    if same and not again:
        return (f"the pull request for {version} was closed without merging: {same[-1]['html_url']}. Read why, then "
                "run winget.yml by hand with `again`"), False
    newer = [v for v in catalog if (number(v) or ()) > (number(version) or ())]
    if newer:
        return f"winget's catalog has a newer version: {newer[-1]}", False
    others = [p for p in pulls if p["state"] == "open"]
    if not catalog and others:
        return f"the package's first pull request is still open: {others[0]['html_url']}", False
    return None, False


def plan(get: Get, repository: str, wanted: str = "", again: bool = False) -> Plan:
    """What to do about the release named, or the newest."""
    releases = full_releases(get, repository)
    if wanted:
        version = number(wanted)
        if version is None:
            raise Refused(f"{wanted} isn't the version of a full release")
        if version not in releases:
            raise Refused(f"{wanted} isn't published, or is a draft or a pre-release")
        if version < FIRST:
            raise Refused(f"{wanted} has an installer for each scope; winget gets releases from "
                          f"{'.'.join(map(str, FIRST))} (ADR 0034)")
    else:
        version = max(releases, default=None)
        if version is None or version < FIRST:
            return Plan("", "", (), False, "", f"no full release from {'.'.join(map(str, FIRST))} on yet")
    name = ".".join(map(str, version))
    architectures = tuple(sorted(installers(releases[version], name)))
    before = max((v for v in releases if v < version), default=None)
    listed = get(f"repos/{CATALOG}/contents/{FOLDER}") or []
    catalog = sorted((e["name"] for e in listed if e["type"] == "dir" and number(e["name"])), key=number)
    reason, is_open = reason_not_to_send(get, name, catalog, again)
    kind = "New version" if catalog else "New package"
    return Plan(name, ".".join(map(str, before)) if before else "", architectures, reason is None,
                f"{kind}: {IDENTIFIER} version {name}", reason or f"winget's catalog doesn't have {name}", is_open)


def telling(manifest: str) -> dict[str, list[str]]:
    """The lines of an installer manifest that count, by key, in order; written by make.ps1 or by wingetcreate, which
    quotes and spaces them its own way."""
    found: dict[str, list[str]] = {key: [] for key in TELLING}
    for line in manifest.splitlines():
        said = re.fullmatch(r"\s*(?:- )?(\w+):\s+(.+?)\s*", line)
        if said and said[1] in found:
            found[said[1]].append(said[2].strip("'\""))
    return found


def verify(get: Get, repository: str, version: str, folder: Path) -> None:
    release = get(f"repos/{repository}/releases/tags/v{version}")
    if number(version) is None or release is None or release["draft"] or release["prerelease"]:
        raise Refused(f"{version} isn't a published full release")
    names = tuple(sorted(p.name for p in folder.iterdir()))
    if names != FILES:
        raise Refused(f"not the three files of a manifest: {', '.join(names)}")
    for name in names:
        text = (folder / name).read_text(encoding="utf-8")
        for line in (f"PackageIdentifier: {IDENTIFIER}", f"PackageVersion: {version}"):
            if line not in text.splitlines():
                raise Refused(f"{name} doesn't say {line}")
    published = {(i["url"], i["sha256"], arch) for arch, i in installers(release, version).items()}
    said = telling((folder / FILES[0]).read_text(encoding="utf-8"))
    named = list(zip(said["InstallerUrl"], said["InstallerSha256"], said["Architecture"], strict=True))
    if set(named) != published:
        raise Refused("the manifests don't name exactly the published installers: "
                      + ", ".join(sorted({n[0] for n in set(named) ^ published})))


def confirm(get: Get, version: str, folder: Path, tries: int = 6, wait: Callable[[float], None] = time.sleep) -> str:
    """The address of the open pull request for this version, once it is known to hold these manifests."""
    for left in reversed(range(tries)):
        found = [p for p in pull_requests(get) if p["state"] == "open" and version in words(p["title"])]
        if found:
            break
        if left:
            wait(10)
    else:
        raise Refused(f"no open pull request for {version} in {CATALOG}")
    pull = get(f"repos/{CATALOG}/pulls/{found[-1]['number']}")
    where = pull["html_url"]
    files = get(f"repos/{CATALOG}/pulls/{pull['number']}/files?per_page=100")
    if sorted(f["filename"] for f in files) != sorted(f"{FOLDER}/{version}/{name}" for name in FILES):
        raise Refused(f"{where} changes other files: {', '.join(f['filename'] for f in files)}")
    patch = next(f["patch"] for f in files if f["filename"].endswith(FILES[0]))
    sent = "\n".join(line[1:] for line in patch.splitlines() if line.startswith("+"))
    ours, theirs = telling((folder / FILES[0]).read_text(encoding="utf-8")), telling(sent)
    different = [key for key in TELLING if ours[key] != theirs[key]]
    if different:
        raise Refused(f"{where} doesn't say what was checked: {', '.join(different)}. Close it, or correct it there")
    return where


def tell(name: str, text: str) -> None:
    if path := os.environ.get(name):
        with open(path, "a", encoding="utf-8") as f:
            f.write(text + "\n")


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    commands = parser.add_subparsers(dest="command", required=True)
    one = commands.add_parser("plan", help="which release, and whether to send it")
    one.add_argument("--version", default="", help="this release, not the newest")
    # With a value, empty on a schedule, so that no shell has to decide whether to give it.
    one.add_argument("--again", choices=("true", "false", ""), default="",
                     help="true: even after a pull request for it was closed unmerged")
    for name, what in (("verify", "the manifests against the release"), ("confirm", "the pull request made of them")):
        other = commands.add_parser(name, help=what)
        other.add_argument("--version", required=True)
        other.add_argument("--manifests", required=True, type=Path)
    args = parser.parse_args(argv)
    repository = os.environ.get("GITHUB_REPOSITORY", "acebear17/Shellglow")
    try:
        if args.command == "plan":
            answer = plan(github, repository, args.version.strip().removeprefix("v"), args.again == "true")
            machines = [{"arch": a, "runner": RUNNERS[a]} for a in answer.architectures]
            for line in (f"version={answer.version}", f"previous={answer.previous}", f"title={answer.title}",
                         f"send={str(answer.send).lower()}", f"open={str(answer.open).lower()}",
                         f"machines={json.dumps(machines)}"):
                tell("GITHUB_OUTPUT", line)
                print(line)
            said = f"{'To send' if answer.send else 'Nothing to send'}: {answer.reason}"
        elif args.command == "verify":
            verify(github, repository, args.version, args.manifests)
            said = f"The manifests name exactly the published installers of {args.version}"
        else:
            said = f"Sent: {confirm(github, args.version, args.manifests)}"
    except Refused as e:
        print(f"::error title=winget::{e}" if os.environ.get("GITHUB_ACTIONS") else f"refused: {e}", file=sys.stderr)
        tell("GITHUB_STEP_SUMMARY", f"Refused: {e}")
        return 1
    except Unanswered as e:
        print(f"GitHub couldn't be asked: {e}", file=sys.stderr)
        return 2
    print(said)
    tell("GITHUB_STEP_SUMMARY", said)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
