#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""What winget.yml asks before and after it sends a release to winget's catalog, microsoft/winget-pkgs. Only reads:
wingetcreate is what sends (docs/dev/winget.md).

    python3 scripts/release/winget.py plan [--version 0.4.0] [--again=true] [--submitter someone]
    python3 scripts/release/winget.py unpack --archive winget-manifests.zip --manifests winget
    python3 scripts/release/winget.py digest --manifests winget [--same <an earlier answer>]
    python3 scripts/release/winget.py verify --version 0.4.0 --manifests winget [--expected made-again]
    python3 scripts/release/winget.py runtime --manifests winget
    python3 scripts/release/winget.py confirm --version 0.4.0 --manifests winget --pull 123 --submitter someone

`plan` picks the newest full release, or the one named, and says whether it still has to be sent: not when the catalog
has it, a pull request puts it there, whatever its title, or it isn't the newest one any more. It refuses a draft, a
pre-release, a release whose files can still change, and those before 0.4.0, which had an installer for each scope
(ADR 0034). `unpack` takes the three manifests out of the release's archive. `digest` names their content, and refuses
others with `--same`. `verify` refuses manifests that don't name exactly the published installers, by their own
addresses, with the SHA-256 GitHub has for them; that don't name Microsoft's runtime for every entry; or that say
anything else than those in `--expected`. `runtime` gives the version of it they ask for, by processor. `confirm`
compares one pull request, at its newest commit, with the manifests: whose it is, and all of its three files.

Needs `gh` with a token that can read public repositories: GH_TOKEN, and GITHUB_REPOSITORY for the releases. The
answers go to GITHUB_OUTPUT and GITHUB_STEP_SUMMARY too, where those are set.

    exit 0   an answer, "nothing to send" among them
    exit 1   refused
    exit 2   GitHub couldn't be asked, or not to the end
"""

import argparse
import base64
import hashlib
import json
import os
import re
import subprocess
import sys
import time
import zipfile
from pathlib import Path
from typing import Any, Callable, Iterator, NamedTuple
from urllib.parse import quote

import winget_yaml

IDENTIFIER = "Shellglow.Shellglow"
CATALOG = "microsoft/winget-pkgs"
FOLDER = "manifests/s/Shellglow/Shellglow"
# The first release with one installer for both scopes: what packaging/winget/make.ps1 writes about.
FIRST = (0, 4, 0)
# The machine each architecture's installer is tried on. One without a machine is refused, not sent untried.
RUNNERS = {"x64": "windows-latest", "arm64": "windows-11-arm"}
FILES = (f"{IDENTIFIER}.installer.yaml", f"{IDENTIFIER}.locale.en-US.yaml", f"{IDENTIFIER}.yaml")
VERSION = re.compile(r"(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)")
# What Shellglow's programs need and Windows doesn't have: a package for each processor. winget shows no pages, so the
# manifests have to name it.
RUNTIME = "Microsoft.VCRedist.2015+."

# Gives the answer of GitHub's API to a path, with fields for GraphQL, or None when there is nothing there.
Get = Callable[..., Any]
# A page of the catalog's open pull requests with the files of each.
PAGE = 50
OPEN = """query($first: Int!, $after: String, $order: IssueOrderField!) { repository(owner: "%s", name: "%s") {
  pullRequests(first: $first, after: $after, states: OPEN, orderBy: {field: $order, direction: DESC}) {
    totalCount pageInfo { hasNextPage endCursor }
    nodes { number url updatedAt files(first: 10) { totalCount nodes { path changeType } } } } } }""" % tuple(CATALOG.split("/"))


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
    pull: int = 0  # the open pull request for this version, if there is one


def github(path: str, **fields: str) -> Any:
    given = [part for name, value in fields.items() for part in ("-F", f"{name}={value}")]
    for left in (2, 1, 0):
        done = subprocess.run(["gh", "api", path, *given], capture_output=True, text=True, encoding="utf-8", check=False)
        if done.returncode == 0:
            return json.loads(done.stdout)
        # Out of a hundred questions one can meet a server that is busy.
        if not left or not re.search(r"HTTP 5\d\d", done.stderr):
            break
        time.sleep(5)
    if "HTTP 404" in done.stderr:
        return None
    raise Unanswered(f"{path}: {done.stderr.strip()}")


def number(version: str) -> tuple[int, ...] | None:
    """A full release's version as numbers; None for a pre-release or anything else."""
    found = VERSION.fullmatch(version)
    return tuple(int(n) for n in found.groups()) if found else None


def there(get: Get, path: str, **fields: str) -> Any:
    """The answer to a path that has to be there: nothing at all is no answer, and not an empty one."""
    answer = get(path, **fields)
    if answer is None:
        raise Unanswered(f"{path}: nothing there")
    return answer


def pages(get: Get, path: str, most: int = 100) -> list[dict]:
    """A whole list, page by page; or its first `most` pages, for a list that is only looked at from the top."""
    found = []
    for page in range(1, most + 1):
        some = there(get, f"{path}{'&' if '?' in path else '?'}per_page=100&page={page}")
        found += some
        if len(some) < 100:
            break
    return found


def full_releases(get: Get, repository: str) -> dict[tuple[int, ...], dict]:
    """The published full releases by version. A draft and a pre-release aren't among them, whatever their tag."""
    found = {}
    for release in pages(get, f"repos/{repository}/releases"):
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
    if missing := sorted(RUNNERS.keys() - found.keys()):
        raise Refused(f"{version} has no Windows installer for {', '.join(missing)}")
    return found


def search(get: Get) -> dict[int, dict]:
    """The catalog's pull requests that name this package anywhere, open and closed, by number."""
    found = {}
    # A search only gives its first thousand.
    asked = quote(f"repo:{CATALOG} is:pr {IDENTIFIER.split('.')[1]}")
    total = None
    for page in range(1, 11):
        answer = there(get, f"search/issues?q={asked}&per_page=100&page={page}")
        if answer["incomplete_results"] or answer["total_count"] > 1000:
            raise Unanswered("the search for pull requests stopped before its end")
        # A change can move a closed pull request onto a page already read, even if the final count adds up.
        if total is None:
            total = answer["total_count"]
        elif answer["total_count"] != total:
            raise Unanswered(f"the search for pull requests changed from {total} to {answer['total_count']} results")
        for pull in answer["items"]:
            found[pull["number"]] = pull
        if page * 100 >= total:
            break
    if len(found) != total:
        raise Unanswered(f"the search for pull requests gave {len(found)} of {total}")
    return found


def pull_requests(get: Get, version: str, submitter: str) -> list[dict]:
    """The catalog's pull requests that name this package, open and closed, and our own."""
    found = search(get)
    if len(found) > 100:
        # When one leaves the results between two pages and another comes, the count stays and one is passed over. The
        # next reading has it.
        again = search(get)
        if again.keys() != found.keys():
            raise Unanswered("the search for pull requests gave others when it was asked again")
        found = again
    # A new one can take minutes to be found by a search. Ours are found by their branches, which wingetcreate names
    # after the package and the version.
    if submitter:
        ours = f"{submitter}/{CATALOG.split('/')[1]}"
        for branch in there(get, f"repos/{ours}/git/matching-refs/heads/{IDENTIFIER}-{version}-"):
            head = quote(f"{submitter}:{branch['ref'].removeprefix('refs/heads/')}")
            # A reused branch can have many closed pull requests. At the limit a full page may have another after it.
            limit = 100
            matches = pages(get, f"repos/{CATALOG}/pulls?state=all&head={head}", limit)
            if len(matches) >= limit * 100 or len({p["number"] for p in matches}) != len(matches):
                raise Unanswered(f"the list of pull requests from {head} is incomplete or repeats itself")
            for pull in matches:
                found[pull["number"]] = pull
    return [found[n] for n in sorted(found)]


def version_in(path: str) -> str | None:
    """The version of this package whose folder a file is in."""
    return path[len(FOLDER) + 1:].split("/")[0] if path.lower().startswith(FOLDER.lower() + "/") else None


def versions_at(get: Get, commit: str) -> set[str]:
    """The versions of this package at a commit or branch of the catalog, whatever capitals its folders are written in:
    winget-pkgs has some in both. So each folder on the way is looked for in the one above, and not finding it there is
    an answer."""
    def folders(tree: str) -> list[dict]:
        answer = there(get, f"repos/{CATALOG}/git/trees/{tree}")
        if answer["truncated"]:
            raise Unanswered(f"{tree} has more in it than GitHub lists")
        return [entry for entry in answer["tree"] if entry["type"] == "tree"]

    trees = [commit]
    for part in FOLDER.split("/"):
        trees = [entry["sha"] for tree in trees for entry in folders(tree) if entry["path"].lower() == part.lower()]
    return {entry["path"] for tree in trees for entry in folders(tree)}


def now() -> float:
    return time.time()


def stamp(moment: float) -> str:
    """A moment as GitHub writes it."""
    return time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(moment))


def open_page(get: Get, order: str, after: str) -> dict:
    """One page, when it has as many as it says: each page by itself, as what one leaves out another may have had."""
    size = PAGE
    while True:
        try:
            answer = there(get, "graphql", query=OPEN, order=order, first=str(size), **({"after": after} if after else {}))
            listed = answer["data"]["repository"]["pullRequests"]
            more, there_are = listed["pageInfo"]["hasNextPage"], listed["totalCount"]
            different = len({node["number"] for node in listed["nodes"]})
            # Only of the first page is it known whether others follow. The last one is up to who reads the list.
            if (different != len(listed["nodes"]) or different > size or more and different != size
                    or not after and (different != min(size, there_are) or more != (there_are > size))):
                raise Unanswered(f"{different} of {there_are} open pull requests on a page of {size}, "
                                 f"{'with' if more else 'without'} another to follow")
            return listed
        except Unanswered:
            # GitHub gives up on an answer after ten seconds, and some pages take longer than others.
            if size < 10:
                raise
            size //= 2


def open_pages(get: Get, order: str) -> Iterator[dict]:
    """The catalog's open pull requests page by page, the newest or the last changed first. A list that repeats itself
    is no answer."""
    after, cursors, seen = "", set(), set()
    while True:
        listed = open_page(get, order, after)
        # Check before yielding: the reader may stop on this very page at its time cutoff.
        numbers = {node["number"] for node in listed["nodes"]}
        if numbers & seen:
            raise Unanswered("the list of the catalog's open pull requests repeats a pull request")
        seen.update(numbers)
        more = listed["pageInfo"]["hasNextPage"]
        if more:
            after = listed["pageInfo"]["endCursor"]
            if not after or after in cursors:
                raise Unanswered("the list of the catalog's open pull requests doesn't go on")
            cursors.add(after)
        yield listed
        if not more:
            return


def changes_since(get: Get, moment: str) -> dict[int, list[tuple[str, str]]]:
    """When the catalog's pull requests were closed and reopened after a moment: (time, change), the first one first."""
    found: dict[int, dict[int, tuple[str, str]]] = {}
    for page in range(1, 101):
        # The newest first. A new event moves the others to the next page, and one is there twice.
        listed = there(get, f"repos/{CATALOG}/issues/events?per_page=100&page={page}")
        for event in listed:
            if event["event"] in ("closed", "reopened") and event["created_at"] > moment and "pull_request" in (event["issue"] or {}):
                found.setdefault(event["issue"]["number"], {})[event["id"]] = (event["created_at"], event["event"])
        if not listed:
            raise Unanswered("the list of what happened in the catalog stopped before its end")
        if listed[-1]["created_at"] <= moment:
            return {n: [events[i] for i in sorted(events)] for n, events in found.items()}
    raise Unanswered("the list of what happened in the catalog is too long")


def every_open_one(get: Get) -> list[tuple[dict, set[str]]]:
    """Every open pull request of the catalog that puts a version of this package into it, with the versions: also one
    whose title and branch say nothing of it, which no search finds. Takes some minutes, in which pull requests are
    opened, changed, closed and reopened. It answers only when the numbers GitHub counted at the start and at the end
    are exactly those listed and those it says were closed or reopened."""
    sent: dict[int, set[str]] = {}
    began = now()
    started, counted, newest = "", 0, 0
    for listed in open_pages(get, "CREATED_AT"):
        if not started:
            started, counted = stamp(now()), listed["totalCount"]
            newest = max((node["number"] for node in listed["nodes"]), default=0)
        for node in listed["nodes"]:
            sent[node["number"]] = versions_of(get, node)
    # A minute more, should this clock and GitHub's differ.
    since = stamp(began - 60)
    for left in (2, 1, 0):
        try:
            changes = last_look(get, sent, since, started, counted, newest)
            break
        except Unanswered:
            # GitHub can take a moment to tell of a change everywhere.
            if not left:
                raise
            time.sleep(20)
    ours = {n: versions for n, versions in sorted(sent.items()) if versions}
    for n in ours:
        if n in changes and changes[n][-1][1] == "closed":
            raise Unanswered(f"{address(n)} is about {IDENTIFIER} and was closed or merged just now")
    return [({"number": n, "state": "open", "html_url": address(n), "merged_at": None}, versions) for n, versions in ours.items()]


def last_look(get: Get, sent: dict[int, set[str]], since: str, started: str, counted: int, newest: int) -> dict[int, list[tuple[str, str]]]:
    """Reads again what changed while the open pull requests were listed, and sees whether all of them were."""
    recent: dict[int, dict] = {}
    # One that changes while this list is read goes to its top, past the pages still to come. So what changed since the
    # list was begun is read again, until that is one page: a single answer, in which nothing can move.
    for _ in range(10):
        ended, left_open, latest, read = "", 0, "", 0
        listed_now: set[int] = set()
        for listed in open_pages(get, "UPDATED_AT"):
            read += 1
            if not ended:
                ended, left_open = stamp(now()), listed["totalCount"]
                latest = max((node["updatedAt"] for node in listed["nodes"]), default="")
            recent |= {node["number"]: node for node in listed["nodes"]}
            # This time, not with those of the times before: they may have changed since.
            listed_now |= {node["number"] for node in listed["nodes"]}
            if not listed["pageInfo"]["hasNextPage"] and len(listed_now) < listed["totalCount"]:
                raise Unanswered(f"only {len(listed_now)} of {listed['totalCount']} open pull requests were listed by their last change")
            # Those before that moment were read since they changed.
            if listed["nodes"] and listed["nodes"][-1]["updatedAt"] < since:
                break
        if read == 1:
            break
        since = latest
    else:
        raise Unanswered("the catalog's open pull requests change faster than they can be read")
    changes = changes_since(get, started)

    def was_open(n: int, moment: str) -> bool:
        """The last change up to then says it; or the first one after, which changed it from what it was."""
        before = [change for when, change in changes.get(n, []) if when <= moment]
        after = [change for when, change in changes.get(n, []) if when > moment]
        return before[-1] == "reopened" if before else after[0] == "closed" if after else n in sent or n in recent

    top = max([newest, *recent])
    known = sent.keys() | recent.keys() | changes.keys()
    for when, moment, highest, count in (("start", started, newest, counted), ("end", ended, top, left_open)):
        here = sum(was_open(n, moment) for n in known if n <= highest)
        if here != count:
            raise Unanswered(f"at the {when}, GitHub counted {count} open pull requests in the catalog, and {here} are "
                             "accounted for")
    for n, node in recent.items():
        sent[n] = versions_of(get, node)
    # Closed ones too: one may have been merged before it was read.
    for n in changes.keys() - recent.keys():
        sent[n] = versions_sent(get, n)
    return changes


def address(n: int) -> str:
    return f"https://github.com/{CATALOG}/pull/{n}"


def versions_of(get: Get, node: dict) -> set[str]:
    """The same as versions_sent, from the list of open ones when that has all files."""
    files = node["files"]
    if files and files["nodes"] and len({f["path"] for f in files["nodes"]}) == files["totalCount"]:
        return {v for f in files["nodes"] if f["changeType"] != "DELETED" and (v := version_in(f["path"]))}
    return versions_sent(get, node["number"], files["totalCount"] if files else None)


def versions_sent(get: Get, n: int, counted: int | None = None) -> set[str]:
    """The versions of this package a pull request puts into the catalog: by its files, as anyone can write a title.
    `counted` is how many files it has, where that was said before."""
    path = f"repos/{CATALOG}/pulls/{n}"
    said = there(get, path)["changed_files"]
    try:
        files = pages(get, f"{path}/files", 30)
    except Unanswered:
        files = []
    # Only a whole list counts. GitHub lists no more than 3000, and for a few pull requests none: "this diff is taking
    # too long to generate".
    if files and len({f["filename"] for f in files}) == said and counted in (None, said):
        # Taking a version out doesn't send it.
        return {v for f in files if f["status"] != "removed" and (v := version_in(f["filename"]))}
    # What the package's folder has at its commit, then. That can be asked of any.
    return versions_at(get, there(get, f"repos/{CATALOG}/git/ref/pull/{n}/head")["object"]["sha"])


def reason_not_to_send(get: Get, version: str, catalog: list[str], again: bool, submitter: str) -> tuple[str | None, int]:
    """Why not, if so, and the open pull request for this version, if that is why."""
    if version in catalog:
        return f"winget's catalog has {version}", 0
    # Named and fork PRs cover closed and merged ones; every_open_one covers all open PRs, including unnamed ones.
    seen = {p["number"]: (p, sent) for p in pull_requests(get, version, submitter)
            if (sent := versions_sent(get, p["number"]))}
    for p, sent in every_open_one(get):
        seen[p["number"]] = (p, sent)
    return reason_among(get, list(seen.values()), version, catalog, again)


def reason_among(get: Get, pulls: list[tuple[dict, set[str]]], version: str, catalog: list[str], again: bool) -> tuple[str | None, int]:
    """The same, from these pull requests with the versions each puts into the catalog."""
    same = [p for p, sent in pulls if version in sent]
    is_open = [p for p in same if p["state"] == "open"]
    if len(is_open) > 1:
        raise Refused(f"{version} has more than one open pull request: {', '.join(p['html_url'] for p in is_open)}")
    if is_open:
        return f"a pull request for {version} is open: {is_open[0]['html_url']}", is_open[0]["number"]
    for pull in same:
        # Search can omit merge information. Before retrying, check the pull request itself after the open scan.
        info = pull.get("pull_request") or pull
        if not info.get("merged_at") and (again or "merged_at" not in info):
            info = there(get, f"repos/{CATALOG}/pulls/{pull['number']}")
            if info.get("number") != pull["number"] or info.get("state") != "closed":
                raise Unanswered(f"can't confirm that {pull['html_url']} is closed")
        if info.get("merged_at"):
            return f"the pull request for {version} was merged: {pull['html_url']}", 0
        if "merged_at" not in info or info["merged_at"] is not None or info.get("merged", False) is not False:
            raise Unanswered(f"can't confirm that {pull['html_url']} was closed without merging")
    if same and not again:
        return f"the pull request for {version} was closed without merging: {same[-1]['html_url']}", 0
    newer = [v for v in catalog if (number(v) or ()) > (number(version) or ())]
    if newer:
        return f"winget's catalog has a newer version: {newer[-1]}", 0
    others = [p for p, _ in pulls if p["state"] == "open"]
    if not catalog and others:
        return f"the package's first pull request is still open: {others[0]['html_url']}", 0
    return None, 0


def plan(get: Get, repository: str, wanted: str = "", again: bool = False, submitter: str = "") -> Plan:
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
    there_now = versions_at(get, there(get, f"repos/{CATALOG}")["default_branch"])
    catalog = sorted((v for v in there_now if number(v)), key=number)
    reason, pull = reason_not_to_send(get, name, catalog, again, submitter)
    # Asked at the end, and again: reading that list takes minutes, in which one can come out, or this one be withdrawn.
    newest = max(full_releases(get, repository), default=())
    if reason is None and newest != version:
        reason = (f"{'.'.join(map(str, newest))} is out, and only the newest release is sent" if newest > version
                  else f"GitHub doesn't list {name} as a full release any more")
    kind = "New version" if catalog else "New package"
    return Plan(name, ".".join(map(str, before)) if before else "", architectures, reason is None,
                f"{kind}: {IDENTIFIER} version {name}", reason or f"winget's catalog doesn't have {name}", pull)


def unpack(archive: Path, folder: Path) -> None:
    """Takes the manifests out of a release's winget-manifests.zip: the three files, in one folder, and nothing else."""
    try:
        with zipfile.ZipFile(archive) as z:
            held = [(i.filename.replace("\\", "/"), i) for i in z.infolist() if not i.filename.endswith(("/", "\\"))]
            # As a list, so that two of the same name are two: which one counts would depend on who unpacks it.
            names = sorted(name for name, _ in held)
            if names != sorted(f"winget/{name}" for name in FILES):
                raise Refused(f"{archive.name} holds something else than the three manifests, once each: {', '.join(names)}")
            found = dict(held)
            if any(i.file_size > 1_000_000 for i in found.values()):
                raise Refused(f"{archive.name} holds a manifest of more than 1 MB")
            folder.mkdir(parents=True)
            for name in FILES:
                (folder / name).write_bytes(z.read(found[f"winget/{name}"]))
    except zipfile.BadZipFile as e:
        raise Refused(f"{archive.name} isn't a ZIP file: {e}") from None


def understood(name: str, content: bytes) -> dict:
    try:
        said = winget_yaml.read(content.decode("utf-8"))
    except ValueError as e:
        raise Refused(f"{name}: {e}") from None
    if not isinstance(said, dict):
        raise Refused(f"{name} isn't a manifest")
    return said


def manifests(folder: Path) -> dict[str, dict]:
    """The three manifests of a folder by file name, which has to hold these and nothing else."""
    names = tuple(sorted(p.name for p in folder.iterdir()))
    if names != FILES:
        raise Refused(f"not the three files of a manifest: {', '.join(names)}")
    return {name: understood(name, (folder / name).read_bytes()) for name in names}


def digest(folder: Path) -> str:
    """The content of the three manifests, as `sha256sum *.yaml | sha256sum` says it."""
    manifests(folder)  # these three and nothing else
    lines = "".join(f"{hashlib.sha256((folder / name).read_bytes()).hexdigest()}  {name}\n" for name in FILES)
    return hashlib.sha256(lines.encode()).hexdigest()


def entries(installer: dict) -> list[dict]:
    """Each installer with what the manifest says for all of them."""
    shared = {k: v for k, v in installer.items() if k != "Installers"}
    listed = installer.get("Installers")
    if not isinstance(listed, list) or not all(isinstance(i, dict) for i in listed):
        raise Refused("the manifest lists no installers")
    for entry in listed:
        # winget joins some of these and replaces others. make.ps1 never says a thing in both places.
        if twice := sorted(k for k in shared if k in entry and shared[k] != entry[k]):
            raise Refused(f"said for all installers and otherwise for one: {', '.join(twice)}")
    return [{**shared, **entry} for entry in listed]


def differences(ours: dict[str, dict], theirs: dict[str, dict]) -> list[str]:
    """What two sets of manifests don't say alike, in everything they say. How it is written doesn't count: quotes,
    comments, the order of keys, or a thing said once for all installers. The order of the installers does: winget
    takes the first that fits."""
    found = []

    def compare(where: str, a: dict, b: dict) -> None:
        found.extend(f"{where}: {key}" for key in sorted(a.keys() | b.keys()) if a.get(key) != b.get(key))

    for name in FILES[1:]:
        compare(name, ours[name], theirs[name])
    a, b = entries(ours[FILES[0]]), entries(theirs[FILES[0]])
    if len(a) != len(b):
        found.append(f"{len(b)} installers, not {len(a)}")
    for n, (one, other) in enumerate(zip(a, b), 1):
        compare(f"installer {n}", one, other)
    return found


def runtime(installer: dict) -> dict[str, str]:
    """The oldest version of Microsoft's runtime that will do, by processor. Every entry has to ask for the one of its
    own processor, those of a processor for the same version."""
    found: dict[str, str] = {}
    for n, entry in enumerate(entries(installer), 1):
        arch, needs = entry.get("Architecture", ""), entry.get("Dependencies")
        packages = needs.get("PackageDependencies") if isinstance(needs, dict) else None
        asked = [p for p in packages or [] if isinstance(p, dict) and p.get("PackageIdentifier", "").startswith(RUNTIME)]
        if len(asked) != 1 or asked[0]["PackageIdentifier"] != RUNTIME + arch:
            raise Refused(f"installer {n} doesn't depend on {RUNTIME}{arch}, which its programs need, and on it alone of these")
        version = asked[0].get("MinimumVersion", "")
        if not re.fullmatch(r"\d+\.\d+\.\d+\.\d+", version) or found.setdefault(arch, version) != version:
            raise Refused(f"installer {n} asks for version '{version}' of {RUNTIME}{arch}")
    return found


def verify(get: Get, repository: str, version: str, folder: Path, expected: Path | None = None) -> None:
    release = get(f"repos/{repository}/releases/tags/v{version}")
    if number(version) is None or release is None or release["draft"] or release["prerelease"]:
        raise Refused(f"{version} isn't a published full release")
    said = manifests(folder)
    for name, one in said.items():
        if (one.get("PackageIdentifier"), one.get("PackageVersion")) != (IDENTIFIER, version):
            raise Refused(f"{name} isn't about {IDENTIFIER} {version}")
    published = {(i["url"], i["sha256"], arch) for arch, i in installers(release, version).items()}
    named = {(e.get("InstallerUrl"), e.get("InstallerSha256"), e.get("Architecture")) for e in entries(said[FILES[0]])}
    if named != published:
        raise Refused("the manifests don't name exactly the published installers: "
                      + ", ".join(sorted({str(n[0]) for n in named ^ published})))
    runtime(said[FILES[0]])
    if expected and (different := differences(manifests(expected), said)):
        raise Refused(f"the release's manifests aren't what its installers give: {'; '.join(different)}")


def confirm(get: Get, version: str, folder: Path, wanted: int, submitter: str, tries: int = 6,
            wait: Callable[[float], None] = time.sleep) -> str:
    """The pull request and the commit that were compared with the manifests, when they say the same."""
    if not submitter:
        raise Refused("whose pull request it has to be isn't set: WINGET_SUBMITTER")
    fork = f"{submitter}/{CATALOG.split('/')[1]}"
    for left in reversed(range(tries)):
        # GitHub can take a moment to know a new pull request everywhere.
        try:
            pull = there(get, f"repos/{CATALOG}/pulls/{wanted}")
            files = pages(get, f"repos/{CATALOG}/pulls/{wanted}/files", 30)
            if files and len(files) == pull["changed_files"]:
                break
            raise Unanswered(f"{len(files)} of the {pull['changed_files']} files of pull request {wanted} are listed")
        except Unanswered:
            if not left:
                raise
            wait(10)
    def check_pull(candidate: dict) -> tuple[str, dict]:
        where, base, head = candidate["html_url"], candidate["base"], candidate["head"]
        if base["repo"]["full_name"] != CATALOG or base["ref"] != base["repo"]["default_branch"]:
            raise Refused(f"{where} is for {base['repo']['full_name']}, {base['ref']}")
        if candidate["state"] != "open" and not candidate["merged_at"]:
            raise Refused(f"{where} was closed")
        if (candidate["user"]["login"].lower(), ((head["repo"] or {}).get("full_name") or "").lower()) != (submitter.lower(), fork.lower()):
            raise Refused(f"{where} isn't from {submitter}, from {fork}: someone else sent {version}")
        return where, head

    where, head = check_pull(pull)
    paths = {f"{FOLDER}/{version}/{name}": name for name in FILES}
    if sorted((f["status"], f["filename"]) for f in files) != sorted(("added", path) for path in paths):
        raise Refused(f"{where} doesn't just add the three files: {', '.join(f['status'] + ' ' + f['filename'] for f in files)}")
    theirs = {}
    for file in files:
        # Whole, and at that commit: a branch can move while it is read.
        blob = there(get, f"repos/{fork}/contents/{file['filename']}?ref={head['sha']}")
        if blob["sha"] != file["sha"]:
            raise Refused(f"{where} changed while it was read")
        name = paths[file["filename"]]
        theirs[name] = understood(name, base64.b64decode(blob["content"]))
    if different := differences(manifests(folder), theirs):
        raise Refused(f"{where} doesn't say what was checked: {'; '.join(different)}")
    after = there(get, f"repos/{CATALOG}/pulls/{wanted}")
    _, after_head = check_pull(after)
    if after_head["sha"] != head["sha"] or after.get("changed_files") != len(files):
        raise Refused(f"{where} changed while it was read")
    return f"{where} at {head['sha']}"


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
    one.add_argument("--submitter", default="", help="the account that sends, to find its newest pull requests")
    two = commands.add_parser("unpack", help="the manifests out of the release's archive")
    two.add_argument("--archive", required=True, type=Path)
    three = commands.add_parser("verify", help="the manifests against the release")
    three.add_argument("--expected", type=Path, help="those make.ps1 makes of the published installers")
    four = commands.add_parser("runtime", help="the version of Microsoft's runtime they ask for, by processor")
    five = commands.add_parser("confirm", help="a pull request against the manifests")
    five.add_argument("--pull", required=True, type=int)
    five.add_argument("--submitter", required=True)
    six = commands.add_parser("digest", help="the content of the manifests, as one SHA-256")
    six.add_argument("--same", help="refuse unless it is this")
    for command in (three, five):
        command.add_argument("--version", required=True)
    for command in (two, three, four, five, six):
        command.add_argument("--manifests", required=True, type=Path)
    args = parser.parse_args(argv)
    repository = os.environ.get("GITHUB_REPOSITORY", "acebear17/Shellglow")
    try:
        if args.command == "plan":
            answer = plan(github, repository, args.version.strip().removeprefix("v"), args.again == "true", args.submitter)
            machines = [{"arch": a, "runner": RUNNERS[a]} for a in answer.architectures]
            for line in (f"version={answer.version}", f"previous={answer.previous}", f"title={answer.title}",
                         f"send={str(answer.send).lower()}", f"pull={answer.pull or ''}",
                         f"machines={json.dumps(machines)}"):
                tell("GITHUB_OUTPUT", line)
                print(line)
            said = f"{'To send' if answer.send else 'Nothing to send'}: {answer.reason}"
        elif args.command == "verify":
            verify(github, repository, args.version, args.manifests, args.expected)
            said = f"The manifests are for exactly the published installers of {args.version}"
        elif args.command == "unpack":
            unpack(args.archive, args.manifests)
            said = f"{args.manifests} has the manifests of {args.archive.name}"
        elif args.command == "digest":
            found = digest(args.manifests)
            # Given but empty is an answer that got lost, not a question that wasn't asked.
            if args.same is not None and args.same != found:
                raise Refused(f"the manifests aren't the ones that were compared with the release: {found}, not '{args.same}'")
            tell("GITHUB_OUTPUT", f"digest={found}")
            print(f"digest={found}")
            return 0
        elif args.command == "runtime":
            print(json.dumps(runtime(manifests(args.manifests)[FILES[0]])))
            return 0
        else:
            said = f"As checked: {confirm(github, args.version, args.manifests, args.pull, args.submitter)}"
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
