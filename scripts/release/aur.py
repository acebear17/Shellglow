#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""The Arch User Repository's two packages, made from a release that is out (docs/dev/aur.md):

    shellglow       compiles the release's source; its recipe is the release's own packaging/arch/PKGBUILD
    shellglow-bin   holds the programs of the release's .rpm; its recipe is packaging/aur/PKGBUILD-bin.in

    python3 scripts/release/aur.py select --save release.json
    python3 scripts/release/aur.py render --release release.json --files <folder> --out recipes --tree tree
    python3 scripts/release/aur.py check --version 0.4.0 recipes/*
    python3 scripts/release/aur.py compare --ours recipes/shellglow --published <clone of the AUR's repository>

`select` says which release and which packages: only the newest stable release, never a draft or a pre-release. With
`--publish` it asks the AUR and leaves out what is there already.
`render` writes the recipes, with the SHA-256 of what they download. It refuses files that aren't the release's: the
list of sums has to carry the release key's signature, and the source archive has to be the tag's commit.
`check` reads a finished recipe, as text, and refuses one that isn't this release's.
`compare` says `publish` or `current`, and refuses to go back or to change what is published under the same number.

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
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
REPOSITORY = "acebear17/Shellglow"
URL = f"https://github.com/{REPOSITORY}"
AUR = "https://aur.archlinux.org/rpc/v5/info"
PACKAGES = ("shellglow", "shellglow-bin")
ARCHES = ("x86_64", "aarch64")
TEMPLATE = ROOT / "packaging" / "aur" / "PKGBUILD-bin.in"
RECIPE = "packaging/arch/PKGBUILD"
MAINTAINER = "# Maintainer: acebear17 <121527825+acebear17@users.noreply.github.com>\n"
# What a package's folder in the AUR holds.
FILES = (".SRCINFO", "LICENSE", "PKGBUILD")
# What check.sh compares a finished package with. Older releases have no THIRD-PARTY-NOTICES.txt.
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
    if args.save:
        commit = json.loads(subprocess.check_output(
            ["gh", "api", f"repos/{REPOSITORY}/commits/{release['tag_name']}"], timeout=90))["sha"]
        kept = {"tag": release["tag_name"], "commit": commit,
                "assets": {a["name"]: a.get("digest") for a in release["assets"]}}
        args.save.write_text(json.dumps(kept, indent=2) + "\n", encoding="utf-8")
    output(tag=release["tag_name"], version=version, packages=json.dumps(packages))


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


def listed(sums: bytes, assets: dict[str, str], version: str) -> dict[str, str]:
    """The sums of the .rpm files, which GitHub has under the same SHA-256."""
    lines = {}
    for line in sums.decode("utf-8").splitlines():
        # As `sha256sum` writes it, in text or in binary mode.
        if not (m := re.fullmatch(r"([0-9a-f]{64}) [ *]([^/\\*]+)", line)) or m[2] in lines:
            raise Refused(f"SHA256SUMS has a line that isn't one file's SHA-256: {line!r}")
        lines[m[2]] = m[1]
    found = {}
    for name in names(version).values():
        if name not in lines:
            raise Refused(f"SHA256SUMS doesn't list {name}")
        if assets.get(name) != f"sha256:{lines[name]}":
            raise Refused(f"the release's {name} isn't the file SHA256SUMS lists")
        found[name] = lines[name]
    return found


def unpack(archive: Path, version: str, commit: str) -> dict[str, bytes]:
    """The files needed here from GitHub's archive of the tag, which has to be of the tag's commit."""
    top = f"Shellglow-{version}/"
    found = {}
    with tarfile.open(archive, "r:gz") as tar:
        if tar.pax_headers.get("comment") != commit:
            raise Refused(f"{archive.name} is of commit {tar.pax_headers.get('comment')}, the tag of {commit}")
        for member in tar:
            name = member.name.removeprefix(top)
            if member.isfile() and (name == RECIPE or TREE.fullmatch(name)):
                found[name] = tar.extractfile(member).read()
    for name in (RECIPE, "LICENSE", "crates/shellglow-ui/Cargo.toml"):
        if name not in found:
            raise Refused(f"{archive.name} has no {name}")
    return found


def render(args: argparse.Namespace) -> None:
    release = json.loads(args.release.read_text(encoding="utf-8"))
    version = release["tag"].removeprefix("v")
    key(version)
    sums = (args.files / "SHA256SUMS").read_bytes()
    public = os.environ.get("SHELLGLOW_RELEASE_KEY", "")
    if public:
        signed(sums, (args.files / "SHA256SUMS.sig").read_text(encoding="utf-8"), public)
    elif args.trial:
        print("::warning::no release key: the signature wasn't checked in this trial")
    else:
        raise Refused("SHELLGLOW_RELEASE_KEY isn't set: the release's signature can't be checked")
    archive = args.files / "source.tar.gz"
    files = unpack(archive, version, release["commit"])
    recipe = files.pop(RECIPE).decode("utf-8")
    recipes = {}
    if "shellglow" in args.package:
        if args.pkgrel > 1:
            # A packaging fix of a version that is out. The recipe in the tag can't change, so it is the one here,
            # which has to be of that version still.
            recipe = (ROOT / RECIPE).read_text(encoding="utf-8")
        recipes["shellglow"] = source_recipe(recipe, version, args.pkgrel,
                                             hashlib.sha256(archive.read_bytes()).hexdigest())
    if "shellglow-bin" in args.package:
        recipes["shellglow-bin"] = bin_recipe(TEMPLATE.read_text(encoding="utf-8"), version, args.pkgrel,
                                              listed(sums, release["assets"], version))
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


def check(folder: Path, version: str, pkgrel: int) -> None:
    package = folder.name
    if package not in PACKAGES:
        raise Refused(f"{folder} isn't named after a package")
    there = tuple(sorted(p.name for p in folder.iterdir()))
    if there != FILES or any((folder / name).is_symlink() or not (folder / name).is_file() for name in FILES):
        raise Refused(f"{package} holds {', '.join(there)}, not the files {', '.join(FILES)}")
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


# compare --------------------------------------------------------------------------------------------------------------

def compare(ours: Path, published: Path, first: bool) -> str:
    """`publish` or `current`. `published` is a clone of the package's repository in the AUR, only read here."""
    package = ours.name
    new = srcinfo((ours / ".SRCINFO").read_text(encoding="utf-8"))
    version, pkgrel = new["pkgver"][0], int(new["pkgrel"][0])
    there = {str(p.relative_to(published)): p for p in published.rglob("*")
             if ".git" not in p.relative_to(published).parts and (p.is_symlink() or not p.is_dir())}
    if not there:
        if not first:
            raise Refused(f"{package} isn't in the AUR yet. Its first publication is started by hand: docs/dev/aur.md")
        return "publish"
    old = srcinfo(there[".SRCINFO"].read_text(encoding="utf-8")) if ".SRCINFO" in there else {}
    if old.get("pkgbase") != [package] or "epoch" in old or not old.get("pkgver") or not old.get("pkgrel"):
        raise Refused(f"{package} in the AUR isn't what this script writes: look at it by hand")
    now = f"{old['pkgver'][0]}-{old['pkgrel'][0]}"
    if state(now, version, pkgrel) == "older":
        return "publish"
    if full(now)[1] > pkgrel:
        raise Refused(f"the AUR has {now}, which is newer than {version}-{pkgrel}: nothing goes back")
    if set(there) != set(FILES) or any(
            path.is_symlink() or path.read_bytes() != (ours / name).read_bytes() for name, path in there.items()):
        raise Refused(f"the AUR has another {now}: publish the change with a higher pkgrel")
    return "current"


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    commands = parser.add_subparsers(dest="command", required=True)
    one = commands.add_parser("select", help="which release, and which packages")
    one.add_argument("--tag", default="", help="refuse unless this is the newest stable release")
    one.add_argument("--package", choices=("both", *PACKAGES), default="both")
    one.add_argument("--publish", action="store_true", help="ask the AUR, and leave out what is there")
    one.add_argument("--first", action="store_true", help="also a package the AUR doesn't have")
    one.add_argument("--save", type=Path, help="write what `render` needs to know of the release")
    two = commands.add_parser("render", help="write the recipes")
    two.add_argument("--release", required=True, type=Path, help="what `select --save` wrote")
    two.add_argument("--files", required=True, type=Path, help="holds SHA256SUMS, SHA256SUMS.sig and source.tar.gz")
    two.add_argument("--package", nargs="+", choices=PACKAGES, default=PACKAGES, help="only these")
    two.add_argument("--out", required=True, type=Path)
    two.add_argument("--tree", required=True, type=Path, help="where to put the release's files check.sh reads")
    two.add_argument("--trial", action="store_true", help="go on without the release key, where nothing is published")
    three = commands.add_parser("check", help="read finished recipes")
    three.add_argument("--version", required=True)
    three.add_argument("folders", nargs="+", type=Path)
    for command in (one, two, three):
        command.add_argument("--pkgrel", type=int, default=1, help="above 1: a packaging fix of the same version")
    four = commands.add_parser("compare", help="against what the AUR has")
    four.add_argument("--ours", required=True, type=Path)
    four.add_argument("--published", required=True, type=Path)
    four.add_argument("--first", action="store_true")
    args = parser.parse_args(argv)
    if getattr(args, "pkgrel", 1) < 1:
        parser.error("pkgrel starts at 1")
    try:
        if args.command == "select":
            select(args)
        elif args.command == "render":
            render(args)
        elif args.command == "check":
            for folder in args.folders:
                check(folder, args.version, args.pkgrel)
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
