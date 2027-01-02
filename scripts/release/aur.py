#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""The Arch User Repository's two packages, made from a release that is out (docs/dev/aur.md):

    shellglow       compiles the release's source; its recipe is the release's own packaging/arch/PKGBUILD
    shellglow-bin   holds the programs of the release's .rpm; its recipe is packaging/aur/PKGBUILD-bin.in

    python3 scripts/release/aur.py select --save release.json
    python3 scripts/release/aur.py render --release release.json --files <folder> --out recipes --tree tree
    python3 scripts/release/aur.py check --version 0.4.0 recipes/*
    python3 scripts/release/aur.py compare --ours recipes/shellglow --published <clone of the AUR's repository>

`gate` refuses unless the environment that holds the AUR's key asks a person and is for `main` alone. winget.yml asks
the same about its own, with `--environment winget`.
`select` says which release and which packages: only the newest stable release, never a draft or a pre-release. With
`--publish` it asks the AUR and leaves out what is there already. With `--expect` it refuses any other release than the
one the recipes were made of.
`render` writes the recipes, with the SHA-256 of what they download. It refuses files that aren't the release's: the
list of sums has to carry the release key's signature, the source archive has to hold exactly the files of the tag's
commit, and its recipe has to be the one in the signed list. Without `--trial` the release has to be one that may be
published: it can't be changed any more, and it has every text it is passed on with.
`check` reads a finished recipe, as text, and refuses one that isn't this release's.
`digest` names the content of a finished recipe.
`compare` says `publish` or `current`. It refuses to go back, to change what is published under the same number, and to
replace anything this script didn't write.

    exit 0   done
    exit 1   refused, with the reason
    exit 2   something couldn't be read or asked
"""

import argparse
import base64
import hashlib
import json
import os
import re
import subprocess
import sys
import tarfile
import tempfile
import urllib.parse
import urllib.request
from pathlib import Path, PurePosixPath

ROOT = Path(__file__).resolve().parents[2]
REPOSITORY = "acebear17/Shellglow"
URL = f"https://github.com/{REPOSITORY}"
AUR = "https://aur.archlinux.org/rpc/v5/info"
PACKAGES = ("shellglow", "shellglow-bin")
ARCHES = ("x86_64", "aarch64")
TEMPLATE = ROOT / "packaging" / "aur" / "PKGBUILD-bin.in"
RECIPE = "packaging/arch/PKGBUILD"
REPAIRS = ROOT / "packaging" / "aur" / "repairs"
MAINTAINER = "# Maintainer: acebear17 <packages@shellglow.dev>\n"
# What a package's folder in the AUR holds.
FILES = (".SRCINFO", "LICENSE", "PKGBUILD")
# The line of a commit in the AUR that says which recipe this script made it of.
TRAILER = "Recipe-SHA256"
# The environment of the job that has the AUR's key.
ENVIRONMENT = "aur"
# The texts a release is passed on with, besides those of its fonts. Up to 0.3.1 there is no list of notices.
TEXTS = ("LICENSE", "THIRD-PARTY-NOTICES.txt")
# What contents.py compares a finished package with.
TREE = re.compile(r"LICENSE|THIRD-PARTY-NOTICES\.txt|assets/fonts/[\w.-]+\.txt|crates/shellglow-ui/Cargo\.toml")
STABLE = re.compile(r"v((?:0|[1-9]\d*)\.(?:0|[1-9]\d*)\.(?:0|[1-9]\d*))")
SHA256 = re.compile(r"[0-9a-f]{64}")
# An Ed25519 public key in DER is these bytes and the key's 32.
ED25519 = bytes.fromhex("302a300506032b6570032100")


class Refused(Exception):
    """Not to be published. The message says why."""


def key(version: str) -> tuple[int, ...]:
    if not re.fullmatch(r"\d+\.\d+\.\d+", version):
        raise Refused(f"{version!r} is not a version of a stable release")
    return tuple(int(n) for n in version.split("."))


def full(text: str) -> tuple[tuple[int, ...], int]:
    """A version as pacman writes it, `0.4.0-1`, as (version, pkgrel)."""
    found = re.fullmatch(r"(\d+\.\d+\.\d+)-([1-9]\d*)", text)
    if not found:
        raise Refused(f"the AUR has version {text!r}, which this script never writes: look at it by hand")
    return key(found[1]), int(found[2])


def names(version: str) -> dict[str, str]:
    """The release's .rpm for each architecture."""
    return {arch: f"shellglow-{version}-1.{arch}.rpm" for arch in ARCHES}


# gate -----------------------------------------------------------------------------------------------------------------

def ask_github(path: str) -> dict:
    return json.loads(subprocess.check_output(["gh", "api", path], timeout=90))


def gated(environments: list[dict], branches: list[dict], name: str = ENVIRONMENT) -> None:
    """The environment with the key asks a person each time, and only `main` can use it. Its name in the workflow
    promises neither: GitHub makes an environment without any rule when a job names one that isn't there."""
    found = next((e for e in environments if e["name"] == name), None)
    if found is None:
        raise Refused(f"there is no environment {name!r}")
    rules = found.get("protection_rules") or []
    if not any(r["type"] == "required_reviewers" and r.get("reviewers") for r in rules):
        raise Refused(f"the environment {name!r} has no required reviewer")
    if found.get("can_admins_bypass") is not False:
        raise Refused(f"the environment {name!r} lets administrators skip its rules")
    if [(b["name"], b["type"]) for b in branches] != [("main", "branch")]:
        raise Refused(f"the environment {name!r} isn't for the branch main alone")


def gate(args: argparse.Namespace) -> None:
    there = f"repos/{REPOSITORY}/environments"
    environments = ask_github(f"{there}?per_page=100")["environments"]
    named = next((e for e in environments if e["name"] == args.environment), {})
    own = (named.get("deployment_branch_policy") or {}).get("custom_branch_policies")
    branches = ask_github(f"{there}/{args.environment}/deployment-branch-policies")["branch_policies"] if own else []
    try:
        gated(environments, branches, args.environment)
    except Refused as e:
        if not args.trial:
            raise
        print(f"::notice::nothing could be published now: {e}")
        return
    print(f"the environment {args.environment!r} asks a person, and is for main alone")


# select ---------------------------------------------------------------------------------------------------------------

def pick(releases: list[dict], tag: str = "") -> dict:
    """The newest stable release. A tag that is asked for has to be that one."""
    stable = [r for r in releases if not r["draft"] and not r["prerelease"] and STABLE.fullmatch(r["tag_name"])]
    if not stable:
        raise Refused("there is no stable release")
    newest = max(stable, key=lambda r: key(r["tag_name"][1:]))
    if tag and tag != newest["tag_name"]:
        found = next((r for r in releases if r["tag_name"] == tag), None)
        if found is None:
            raise Refused(f"there is no release {tag}")
        if found["draft"]:
            raise Refused(f"{tag} is a draft")
        if found["prerelease"] or not STABLE.fullmatch(tag):
            raise Refused(f"{tag} is a pre-release")
        raise Refused(f"{tag} is older than {newest['tag_name']}: the AUR only gets the newest release")
    return newest


def state(published: str | None, version: str, pkgrel: int) -> str:
    """What the AUR's version means for this one: `new`, `older` (to be replaced) or `same`."""
    if published is None:
        return "new"
    there, release = full(published)
    if there > key(version):
        raise Refused(f"the AUR has {published}, which is newer than {version}: nothing goes back")
    # A packaging fix raised the number of the same version by hand: the version is there.
    if there == key(version) and release >= pkgrel:
        return "same"
    return "older"


def due(published: dict[str, str], packages: list[str], version: str, pkgrel: int, first: bool) -> list[str]:
    """The packages to publish, with a line about each."""
    found = []
    for package in packages:
        now = state(published.get(package), version, pkgrel)
        if now == "new" and not first:
            # Its first publication takes the name, which is the maintainer's to decide.
            print(f"::warning::{package} isn't in the AUR yet. Its first publication is started by hand: docs/dev/aur.md")
        elif now == "same":
            print(f"{package}: the AUR has {published[package]} already")
        else:
            print(f"{package}: {published.get(package, 'nothing')} becomes {version}-{pkgrel}")
            found.append(package)
    return found


def ask_aur(packages: list[str]) -> dict[str, str]:
    query = urllib.parse.urlencode([("arg[]", p) for p in packages])
    with urllib.request.urlopen(f"{AUR}?{query}", timeout=30) as answer:
        data = json.load(answer)
    if data.get("type") != "multiinfo" or not isinstance(data.get("results"), list):
        raise OSError(f"the AUR didn't answer the question: {str(data)[:200]}")
    return {r["Name"]: r["Version"] for r in data["results"] if r["Name"] in packages}


def github(path: str) -> list[dict]:
    pages = json.loads(subprocess.check_output(["gh", "api", "--paginate", "--slurp", path], timeout=90))
    return [item for page in pages for item in page]


def output(**values: str) -> None:
    lines = "".join(f"{name}={value}\n" for name, value in values.items())
    print(lines, end="")
    if target := os.environ.get("GITHUB_OUTPUT"):
        with open(target, "a", encoding="utf-8") as f:
            f.write(lines)


def select(args: argparse.Namespace) -> None:
    packages = list(PACKAGES) if args.package == "both" else [args.package]
    release = pick(github(f"repos/{REPOSITORY}/releases?per_page=100"), args.tag)
    version = release["tag_name"][1:]
    if args.publish:
        packages = due(ask_aur(packages), packages, version, args.pkgrel, args.first)
    kept = identity(release, ask_github(f"repos/{REPOSITORY}/commits/refs/tags/{release['tag_name']}"))
    sealed = hashlib.sha256(kept.encode()).hexdigest()
    if args.expect and args.expect != sealed:
        raise Refused(f"{release['tag_name']} isn't what the recipes were made of any more: start again")
    if args.save:
        args.save.write_text(kept, encoding="utf-8")
    output(tag=release["tag_name"], version=version, packages=json.dumps(packages), release=sealed)


def identity(release: dict, commit: dict) -> str:
    """All that decides what the recipes are made of, always written the same way."""
    return json.dumps({
        "id": release["id"], "tag": release["tag_name"], "immutable": release.get("immutable") is True,
        "commit": commit["sha"], "tree": commit["commit"]["tree"]["sha"],
        "assets": {a["name"]: a.get("digest") for a in release["assets"]},
    }, indent=2, sort_keys=True) + "\n"


# render ---------------------------------------------------------------------------------------------------------------

def once(pattern: str, new: str, text: str, what: str) -> str:
    text, count = re.subn(pattern, lambda _: new, text, flags=re.MULTILINE)
    if count != 1:
        raise Refused(f"{what}: expected once in the recipe, found {count} times")
    return text


def settled(recipe: str) -> str:
    if left := re.search(r"SKIP|@[A-Z0-9_]+@|\r", recipe):
        raise Refused(f"the recipe still has {left[0]!r}")
    return recipe


def listing(text: str, name: str, word: str) -> str:
    """The recipe with this word in one of its lists: added at the end, unless it is there."""
    found = re.findall(rf"^{name}=\(([^()]*)\)$", text, re.MULTILINE)
    if len(found) != 1:
        raise Refused(f"{name}: expected once in the recipe, found {len(found)} times")
    if f"'{word}'" in found[0]:
        return text
    return text.replace(f"\n{name}=({found[0]})\n", f"\n{name}=({found[0]} '{word}')\n")


def source_recipe(text: str, version: str, pkgrel: int, sha256: str) -> str:
    """The release's own Arch recipe, with the sum of its archive, without a debug package, and with
    the dependency `namcap` finds missing. Everything else stays as it is."""
    found = re.findall(r"^pkgver=(.*)$", text, re.MULTILINE)
    if found != [version]:
        raise Refused(f"{RECIPE} is the recipe of {', '.join(found) or 'no version'}, not of {version}")
    archive = 'source=("$pkgname-$pkgver.tar.gz::$url/archive/v$pkgver.tar.gz")'
    text = once(rf"^{re.escape(archive)}$", archive, text, "the archive in source")
    text = once(r"^pkgrel=\d+$", f"pkgrel={pkgrel}", text, "pkgrel")
    text = once(r"^(?:# Filled in with the sum .*\n)?sha256sums=\('SKIP'\)$", f"sha256sums=('{sha256}')", text,
                "sha256sums=('SKIP')")
    # makepkg makes a debug package unless told not to, and the compiler then needs more than 16 GB of memory for
    # the window's crate: it was killed on GitHub's machines.
    text = listing(text, "options", "!debug")
    # The icon goes into that package's folders.
    text = listing(text, "depends", "hicolor-icon-theme")
    return settled(MAINTAINER + text)


def bin_recipe(text: str, version: str, pkgrel: int, sums: dict[str, str]) -> str:
    text = once("@PKGVER@", version, text, "@PKGVER@")
    text = once("@PKGREL@", str(pkgrel), text, "@PKGREL@")
    # That comment is for whoever changes the template.
    text = once(r"^# scripts/release/aur\.py fills in .*\n", "", text, "the comment about the marks")
    for arch in ARCHES:
        mark = f"@SHA256_{arch.upper()}@"
        text = once(mark, sums[names(version)[arch]], text, mark)
    return settled(MAINTAINER + text)


def signed(sums: bytes, signature: str, public: str) -> None:
    """SHA256SUMS carries the release key's signature, checked as the app checks it (ADR 0019)."""
    try:
        raw, sig = base64.b64decode(public, validate=True), base64.b64decode(signature.strip(), validate=True)
    except ValueError as e:
        raise Refused(f"the release key or the signature isn't base64: {e}") from e
    if len(raw) != 32:
        raise Refused("SHELLGLOW_RELEASE_KEY isn't the base64 of 32 bytes")
    with tempfile.TemporaryDirectory() as folder:
        paths = {name: Path(folder) / name for name in ("key", "sig", "sums")}
        for name, data in (("key", ED25519 + raw), ("sig", sig), ("sums", sums)):
            paths[name].write_bytes(data)
        done = subprocess.run(["openssl", "pkeyutl", "-verify", "-pubin", "-keyform", "DER", "-inkey", paths["key"],
                               "-rawin", "-in", paths["sums"], "-sigfile", paths["sig"]], capture_output=True, text=True)
    if done.returncode != 0:
        raise Refused(f"SHA256SUMS isn't signed with the release key: {(done.stdout + done.stderr).strip()}")


def listed(sums: bytes, assets: dict[str, str], wanted: list[str]) -> dict[str, str]:
    """The sums of these files of the release, which GitHub has under the same SHA-256."""
    lines = {}
    for line in sums.decode("utf-8").splitlines():
        # As `sha256sum` writes it, in text or in binary mode.
        if not (m := re.fullmatch(r"([0-9a-f]{64}) [ *]([^/\\*]+)", line)) or m[2] in lines:
            raise Refused(f"SHA256SUMS has a line that isn't one file's SHA-256: {line!r}")
        lines[m[2]] = m[1]
    found = {}
    for name in wanted:
        if name not in lines:
            raise Refused(f"SHA256SUMS doesn't list {name}")
        if assets.get(name) != f"sha256:{lines[name]}":
            raise Refused(f"the release's {name} isn't the file SHA256SUMS lists")
        found[name] = lines[name]
    return found


def git_object(kind: str, data: bytes) -> bytes:
    # Git's own name for it. SHA-1 is what the repository uses.
    return hashlib.sha1(f"{kind} {len(data)}\0".encode() + data, usedforsecurity=False).digest()


def tree_of(files: dict[str, tuple[str, bytes]]) -> str:
    """The name Git gives a folder of these files: path to (mode, content)."""
    folders: dict[str, dict[str, tuple[str, bytes]]] = {}
    entries = []
    for path, (mode, data) in files.items():
        first, slash, rest = path.partition("/")
        if slash:
            folders.setdefault(first, {})[rest] = (mode, data)
        else:
            entries.append((first.encode(), mode, git_object("blob", data)))
    entries += [(name.encode() + b"/", "40000", bytes.fromhex(tree_of(inside))) for name, inside in folders.items()]
    # Git sorts a folder as if its name ended in a slash.
    return git_object("tree", b"".join(mode.encode() + b" " + name.removesuffix(b"/") + b"\0" + oid
                                       for name, mode, oid in sorted(entries))).hex()


def unpack(archive: Path, version: str, tree: str) -> dict[str, bytes]:
    """The files needed here from GitHub's archive of the tag, which has to hold what the tag's commit holds: every
    file, its mode and its content, and nothing else. What the archive says of itself doesn't count."""
    top = f"Shellglow-{version}"
    held: dict[str, tuple[str, bytes]] = {}
    folders = set()
    with tarfile.open(archive, "r:gz") as tar:
        for member in tar:
            first, _, name = member.name.partition("/")
            if first != top or any(part in ("", ".", "..") for part in name.split("/")) and member.name != top:
                raise Refused(f"{archive.name} holds {member.name!r}, outside {top}")
            if member.isdir():
                folders.add(name)
                continue
            if name in held:
                raise Refused(f"{archive.name} holds {name} twice")
            if member.type in (tarfile.REGTYPE, tarfile.AREGTYPE):
                held[name] = ("100755" if member.mode & 0o100 else "100644", tar.extractfile(member).read())
            elif member.issym():
                held[name] = ("120000", member.linkname.encode())
            else:
                raise Refused(f"{archive.name} holds {name}, which is no file")
    if empty := folders - {str(p) for name in held for p in PurePosixPath(name).parents} - {""}:
        raise Refused(f"{archive.name} holds an empty folder: {', '.join(sorted(empty))}")
    if (found := tree_of(held)) != tree:
        raise Refused(f"{archive.name} doesn't hold the files of the tag's commit: its tree is {found}, not {tree}")
    files = {name: data for name, (mode, data) in held.items()
             if mode != "120000" and (name == RECIPE or TREE.fullmatch(name))}
    for name in (RECIPE, "LICENSE", "crates/shellglow-ui/Cargo.toml"):
        if name not in files:
            raise Refused(f"{archive.name} has no {name}")
    return files


def publishable(release: dict, files: dict[str, bytes]) -> None:
    """Whether this release may be passed on through the AUR, by either package."""
    if release["immutable"] is not True:
        raise Refused(f"{release['tag']} can still be changed: only an immutable release is published")
    missing = [name for name in TEXTS if not files.get(name, b"").strip()]
    if not any(name.startswith("assets/fonts/") for name in files):
        missing.append("assets/fonts/*.txt")
    if missing:
        raise Refused(f"{release['tag']} is only for trials: it has no {', '.join(missing)}")


def repair(version: str) -> str:
    """The recipe of a packaging fix. The one in the tag can't change, and main's is soon the next version's."""
    path = REPAIRS / f"PKGBUILD-{version}"
    if not path.is_file():
        raise Refused(f"a pkgrel above 1 takes the recipe {path.relative_to(ROOT).as_posix()}, which isn't there")
    return path.read_text(encoding="utf-8")


def render(args: argparse.Namespace) -> None:
    release = json.loads(args.release.read_text(encoding="utf-8"))
    version = release["tag"].removeprefix("v")
    key(version)
    sums = (args.files / "SHA256SUMS").read_bytes()
    public = os.environ.get("SHELLGLOW_RELEASE_KEY", "")
    if public:
        signed(sums, (args.files / "SHA256SUMS.sig").read_text(encoding="utf-8"), public)
    elif args.trial and args.unsigned:
        print("::warning::no release key: the signature wasn't checked in this trial")
    else:
        raise Refused("SHELLGLOW_RELEASE_KEY isn't set: the release's signature can't be checked")
    archive = args.files / "source.tar.gz"
    files = unpack(archive, version, release["tree"])
    if not args.trial:
        publishable(release, files)
    recipe = files.pop(RECIPE)
    # The release has its recipe beside the archive too, in the signed list.
    if hashlib.sha256(recipe).hexdigest() != listed(sums, release["assets"], ["PKGBUILD"])["PKGBUILD"]:
        raise Refused(f"the archive's {RECIPE} isn't the PKGBUILD of the signed list")
    recipes = {}
    if "shellglow" in args.package:
        text = repair(version) if args.pkgrel > 1 else recipe.decode("utf-8")
        recipes["shellglow"] = source_recipe(text, version, args.pkgrel,
                                             hashlib.sha256(archive.read_bytes()).hexdigest())
    if "shellglow-bin" in args.package:
        recipes["shellglow-bin"] = bin_recipe(TEMPLATE.read_text(encoding="utf-8"), version, args.pkgrel,
                                              listed(sums, release["assets"], list(names(version).values())))
    for package, text in recipes.items():
        folder = args.out / package
        folder.mkdir(parents=True, exist_ok=True)
        (folder / "PKGBUILD").write_text(text, encoding="utf-8", newline="\n")
        # The licence of the recipe itself, which the AUR asks for. The recipes are part of Shellglow's source.
        (folder / "LICENSE").write_bytes(files["LICENSE"])
        print(f"{folder}: {package} {version}-{args.pkgrel}")
    for name, data in files.items():
        path = args.tree / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)


# check ----------------------------------------------------------------------------------------------------------------

def srcinfo(text: str) -> dict[str, list[str]]:
    """.SRCINFO of a recipe that makes one package: each name with its values in order."""
    found: dict[str, list[str]] = {}
    for line in text.splitlines():
        if not line.strip() or line.startswith("#"):
            continue
        name, equals, value = line.strip().partition(" = ")
        if not equals:
            raise Refused(f".SRCINFO has a line without a value: {line!r}")
        found.setdefault(name, []).append(value)
    return found


def sources(package: str, version: str) -> dict[str, list[str]]:
    if package == "shellglow":
        return {"source": [f"shellglow-{version}.tar.gz::{URL}/archive/v{version}.tar.gz"]}
    return {f"source_{arch}": [f"{URL}/releases/download/v{version}/{name}"] for arch, name in names(version).items()}


def digest(folder: Path) -> str:
    """The content of a recipe's files, as `sha256sum .SRCINFO LICENSE PKGBUILD | sha256sum` says it."""
    lines = "".join(f"{hashlib.sha256((folder / name).read_bytes()).hexdigest()}  {name}\n" for name in FILES)
    return hashlib.sha256(lines.encode()).hexdigest()


def check(folder: Path, version: str, pkgrel: int, expected_digest: str = "") -> str:
    package = folder.name
    if package not in PACKAGES:
        raise Refused(f"{folder} isn't named after a package")
    there = tuple(sorted(p.name for p in folder.iterdir()))
    if there != FILES or any((folder / name).is_symlink() or not (folder / name).is_file() for name in FILES):
        raise Refused(f"{package} holds {', '.join(there)}, not the files {', '.join(FILES)}")
    if expected_digest and digest(folder) != expected_digest:
        raise Refused(f"{package} isn't the recipe that was made and built")
    recipe = settled((folder / "PKGBUILD").read_bytes().decode("utf-8"))
    if not recipe.startswith(MAINTAINER):
        raise Refused(f"{package}: the PKGBUILD doesn't start with its maintainer")
    info = srcinfo((folder / ".SRCINFO").read_text(encoding="utf-8"))
    fetched = sources(package, version)
    expected = {
        "pkgbase": [package], "pkgname": [package], "pkgver": [version], "pkgrel": [str(pkgrel)], "url": [URL],
        "license": ["GPL-3.0-only"], "arch": list(ARCHES), **fetched,
        "provides": [] if package == "shellglow" else [f"shellglow={version}"],
        "conflicts": [] if package == "shellglow" else ["shellglow"],
        # An epoch would outrank every later version, and replaces and install act on the person's computer.
        "epoch": [], "replaces": [], "install": [],
    }
    for name, values in expected.items():
        if info.get(name, []) != values:
            raise Refused(f"{package}: {name} is {info.get(name, [])}, not {values}")
    if more := [name for name in info if name.startswith("source") and name not in fetched]:
        raise Refused(f"{package} downloads more than the release: {', '.join(more)}")
    for name in fetched:
        values = info.get(name.replace("source", "sha256sums", 1), [])
        if len(values) != 1 or not SHA256.fullmatch(values[0]) or values[0] not in recipe:
            raise Refused(f"{package}: the sum of {name} is {values}, not one SHA-256 of the PKGBUILD's")
    if "!debug" not in info.get("options", []):
        raise Refused(f"{package} makes a debug package")
    if not info.get("depends"):
        raise Refused(f"{package} depends on nothing")
    print(f"{package} {version}-{pkgrel}: the recipe is this release's")
    return digest(folder)


# compare --------------------------------------------------------------------------------------------------------------

def git(folder: Path, *args: str) -> str:
    return subprocess.run(["git", "-C", str(folder), *args], check=True, capture_output=True, text=True,
                          timeout=60).stdout


def written_here(package: str, published: Path) -> None:
    """What the AUR has is what this script put there last: these files, plain ones, and unchanged since. Anything
    else is somebody's work, and is kept until a person has looked at it."""
    held = {}
    for entry in git(published, "ls-tree", "-r", "-z", "HEAD").split("\0")[:-1]:
        about, _, name = entry.partition("\t")
        held[name] = about.split(" ")[0]
    if other := sorted(set(held) ^ set(FILES)):
        raise Refused(f"{package} in the AUR doesn't hold just this script's files ({', '.join(other)}): "
                      "look at it by hand")
    if odd := sorted(name for name, mode in held.items() if mode != "100644"):
        raise Refused(f"{package} in the AUR has {', '.join(odd)} as something else than a plain file: "
                      "look at it by hand")
    said = git(published, "log", "-1", f"--format=%(trailers:key={TRAILER},valueonly)", "HEAD").strip()
    if said != digest(published):
        raise Refused(f"{package} in the AUR was changed since this script wrote it: look at it by hand")


def compare(ours: Path, published: Path, first: bool) -> str:
    """`publish` or `current`. `published` is a clone of the package's repository in the AUR, only read here."""
    package = ours.name
    new = srcinfo((ours / ".SRCINFO").read_text(encoding="utf-8"))
    version, pkgrel = new["pkgver"][0], int(new["pkgrel"][0])
    if not git(published, "for-each-ref"):
        if not first:
            raise Refused(f"{package} isn't in the AUR yet. Its first publication is started by hand: docs/dev/aur.md")
        return "publish"
    # Before anything else, and whatever the version: a push replaces all of it.
    written_here(package, published)
    old = srcinfo((published / ".SRCINFO").read_text(encoding="utf-8"))
    if old.get("pkgbase") != [package] or "epoch" in old or not old.get("pkgver") or not old.get("pkgrel"):
        raise Refused(f"{package} in the AUR isn't what this script writes: look at it by hand")
    now = f"{old['pkgver'][0]}-{old['pkgrel'][0]}"
    if state(now, version, pkgrel) == "older":
        return "publish"
    if full(now)[1] > pkgrel:
        raise Refused(f"the AUR has {now}, which is newer than {version}-{pkgrel}: nothing goes back")
    if digest(published) != digest(ours):
        raise Refused(f"the AUR has another {now}: publish the change with a higher pkgrel")
    return "current"


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    commands = parser.add_subparsers(dest="command", required=True)
    zero = commands.add_parser("gate", help="whether publishing asks a person")
    zero.add_argument("--environment", default=ENVIRONMENT, help="the one that holds the credential")
    zero.add_argument("--trial", action="store_true", help="only say what is missing")
    one = commands.add_parser("select", help="which release, and which packages")
    one.add_argument("--tag", default="", help="refuse unless this is the newest stable release")
    one.add_argument("--package", choices=("both", *PACKAGES), default="both")
    one.add_argument("--publish", action="store_true", help="ask the AUR, and leave out what is there")
    one.add_argument("--first", action="store_true", help="also a package the AUR doesn't have")
    one.add_argument("--save", type=Path, help="write what `render` needs to know of the release")
    one.add_argument("--expect", default="", help="refuse unless this is the release an earlier `select` named so")
    two = commands.add_parser("render", help="write the recipes")
    two.add_argument("--release", required=True, type=Path, help="what `select --save` wrote")
    two.add_argument("--files", required=True, type=Path, help="holds SHA256SUMS, SHA256SUMS.sig and source.tar.gz")
    two.add_argument("--package", nargs="+", choices=PACKAGES, default=PACKAGES, help="only these")
    two.add_argument("--out", required=True, type=Path)
    two.add_argument("--tree", required=True, type=Path, help="where to put the release's files check.sh reads")
    two.add_argument("--trial", action="store_true", help="nothing is published: also a release that can't be")
    two.add_argument("--unsigned", action="store_true", help="in a trial, go on without the release key")
    three = commands.add_parser("check", help="read finished recipes")
    three.add_argument("--version", required=True)
    three.add_argument("--digest", default="", help="refuse unless the recipe is the one `digest` named so")
    three.add_argument("folders", nargs="+", type=Path)
    for command in (one, two, three):
        command.add_argument("--pkgrel", type=int, default=1, help="above 1: a packaging fix of the same version")
    four = commands.add_parser("compare", help="against what the AUR has")
    four.add_argument("--ours", required=True, type=Path)
    four.add_argument("--published", required=True, type=Path)
    four.add_argument("--first", action="store_true")
    five = commands.add_parser("digest", help="name the content of a finished recipe")
    five.add_argument("folder", type=Path)
    args = parser.parse_args(argv)
    if getattr(args, "pkgrel", 1) < 1:
        parser.error("pkgrel starts at 1")
    if getattr(args, "digest", "") and len(args.folders) != 1:
        parser.error("--digest is of one recipe")
    try:
        if args.command == "gate":
            gate(args)
        elif args.command == "select":
            select(args)
        elif args.command == "render":
            render(args)
        elif args.command == "check":
            output(digests=json.dumps({folder.name: check(folder, args.version, args.pkgrel, args.digest)
                                       for folder in args.folders}))
        elif args.command == "digest":
            print(digest(args.folder))
        else:
            print(compare(args.ours, args.published, args.first))
    except Refused as e:
        print(f"::error::refused: {e}", file=sys.stderr)
        return 1
    except (OSError, subprocess.SubprocessError, json.JSONDecodeError, tarfile.TarError) as e:
        print(f"::error::{e}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
