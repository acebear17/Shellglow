#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""The files of a release (ADR 0034): the software bills of materials gathered into one archive, and the whole set
checked before it is listed in SHA256SUMS and signed.

    python3 scripts/release/assets.py sbom --version 0.4.0 --input sbom --output dist/Shellglow-0.4.0-SBOM.zip
    python3 scripts/release/assets.py check --version 0.4.0 --dir dist --transitional --stage unsigned

`sbom` takes the CycloneDX documents the package jobs made, one for each crate of the workspace on each platform
(`<platform>-<arch>-<crate>.cdx.json`), and puts each, unchanged, at `SBOM/<platform>/<arch>/<crate>.cdx.json` in a
zip with `SBOM/index.json`, which lists each with its SHA-256. It refuses unless every crate of every platform in
PLATFORMS is there exactly once, as a CycloneDX document of that crate at that version. The same documents always
give the same zip: its entries are sorted and carry no time of their own.

`check` refuses a release directory unless it holds exactly the files `release` names, the copies under 0.3.1's
names are the installers themselves, SHA256SUMS lists every other file with its SHA-256, and the SBOM archive
checks out.
"""

import argparse
import hashlib
import io
import json
import re
import sys
import tomllib
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]

# Every platform a release is built for, by the names its package jobs give their files. A new platform or
# architecture is added here and, for its packages, in `release` below.
PLATFORMS = (
    ("windows", "x64"),
    ("windows", "arm64"),
    ("linux", "x86_64"),
    ("linux", "aarch64"),
    ("macos", "arm64"),
    ("macos", "x86_64"),
)
# Linux architectures as `uname -m`, then as Debian and RPM name them.
LINUX = {"x86_64": ("amd64", "x86_64"), "aarch64": ("arm64", "aarch64")}

SUFFIX = ".cdx.json"
TOP = "SBOM"
INDEX = f"{TOP}/index.json"
# 1980-01-01, the earliest time a zip can hold: the archive doesn't depend on when it was made.
EPOCH = (1980, 1, 1, 0, 0, 0)


class Refused(Exception):
    """The release isn't what it must be. The message says what is wrong."""


def crates(root: Path | None = None) -> list[str]:
    """The workspace's crates, by package name, sorted: each has a bill of materials on each platform."""
    root = root or ROOT
    workspace = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]
    names = []
    for member in workspace["members"]:
        manifest = tomllib.loads((root / member / "Cargo.toml").read_text(encoding="utf-8"))
        names.append(manifest["package"]["name"])
    if not names:
        raise Refused("the workspace has no crates")
    return sorted(names)


def release_version(version: str) -> str:
    if not re.fullmatch(r"\d+\.\d+\.\d+(-[0-9A-Za-z.]+)?", version):
        raise Refused(f"{version!r} is not a release version")
    return version


def check_document(data: bytes, crate: str, version: str, name: str) -> dict:
    """The document is CycloneDX JSON for this crate at this version, with its components and dependencies."""
    try:
        bom = json.loads(data.decode("utf-8"))
    except (UnicodeDecodeError, json.JSONDecodeError) as e:
        raise Refused(f"{name} isn't JSON: {e}") from e
    if not isinstance(bom, dict) or bom.get("bomFormat") != "CycloneDX":
        raise Refused(f"{name} isn't a CycloneDX document")
    if not isinstance(bom.get("specVersion"), str):
        raise Refused(f"{name} has no specVersion")
    metadata = bom.get("metadata")
    component = metadata.get("component") if isinstance(metadata, dict) else None
    if not isinstance(component, dict):
        raise Refused(f"{name} doesn't say what it describes")
    if component.get("name") != crate:
        raise Refused(f"{name} describes {component.get('name')!r}, not {crate}")
    if component.get("version") != version:
        raise Refused(f"{name} describes version {component.get('version')!r}, not {version}")
    for key in ("components", "dependencies"):
        if not isinstance(bom.get(key), list):
            raise Refused(f"{name} has no {key}")
    return bom


def expected(names: list[str]) -> dict[str, tuple[str, str, str]]:
    """Each document's path in the archive, with its (platform, arch, crate), in archive order."""
    return {f"{TOP}/{s}/{a}/{c}{SUFFIX}": (s, a, c) for s, a in sorted(PLATFORMS) for c in names}


def gather(folder: Path, names: list[str]) -> dict[tuple[str, str, str], Path]:
    """Each expected document in `folder`, by (platform, arch, crate). Refuses one missing or anything else there."""
    if not folder.is_dir():
        raise Refused(f"{folder} isn't a folder")
    known = {f"{s}-{a}-{c}{SUFFIX}": (s, a, c) for s, a, c in expected(names).values()}
    found: dict[tuple[str, str, str], Path] = {}
    unexpected = []
    for path in sorted(folder.iterdir()):
        key = known.get(path.name) if path.is_file() else None
        if key is None:
            unexpected.append(path.name)
        else:
            found[key] = path
    if unexpected:
        raise Refused(f"not a bill of materials of this release: {', '.join(unexpected)}")
    missing = [name for name, key in known.items() if key not in found]
    if missing:
        raise Refused(f"missing: {', '.join(missing)}")
    return found


def entry(path: str) -> zipfile.ZipInfo:
    info = zipfile.ZipInfo(path, date_time=EPOCH)
    info.compress_type = zipfile.ZIP_DEFLATED
    info.create_system = 3  # Unix, so the permissions below are read as such everywhere
    info.external_attr = 0o100644 << 16
    return info


def build(folder: Path, version: str, output: Path, root: Path | None = None) -> dict:
    """Writes the archive and gives its index."""
    version = release_version(version)
    names = crates(root)
    documents = gather(folder, names)
    files = []
    contents = []
    for inside, key in expected(names).items():
        path = documents[key]
        data = path.read_bytes()
        bom = check_document(data, key[2], version, path.name)
        files.append({
            "component": key[2],
            "platform": key[0],
            "architecture": key[1],
            "path": inside,
            "sha256": hashlib.sha256(data).hexdigest(),
            "specVersion": bom["specVersion"],
        })
        contents.append((inside, data))
    index = {"release": version, "format": "CycloneDX JSON", "files": files}
    contents.append((INDEX, (json.dumps(index, indent=2) + "\n").encode("utf-8")))
    contents.sort()
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w") as archive:
        for inside, data in contents:
            archive.writestr(entry(inside), data, compresslevel=9)
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_bytes(buffer.getvalue())
    verify(output, version, root)
    return index


def verify(archive: Path, version: str, root: Path | None = None) -> dict:
    """The archive holds the index and exactly the documents it lists, each with its SHA-256, one for each crate of
    each platform, each a CycloneDX document of that crate at this version. Gives the index."""
    version = release_version(version)
    wanted = expected(crates(root))
    try:
        z = zipfile.ZipFile(archive)
    except (OSError, zipfile.BadZipFile) as e:
        raise Refused(f"{archive.name} isn't a zip: {e}") from e
    with z:
        listed = [i.filename for i in z.infolist()]
        if len(listed) != len(set(listed)):
            raise Refused(f"{archive.name} holds an entry twice")
        if set(listed) != set(wanted) | {INDEX}:
            wrong = sorted(set(listed) ^ (set(wanted) | {INDEX}))
            raise Refused(f"{archive.name} holds the wrong entries: {', '.join(wrong)}")
        try:
            index = json.loads(z.read(INDEX))
        except (json.JSONDecodeError, UnicodeDecodeError) as e:
            raise Refused(f"{archive.name}'s index isn't JSON: {e}") from e
        if not isinstance(index, dict) or index.get("release") != version:
            raise Refused(f"{archive.name} isn't the archive of release {version}")
        records = index.get("files")
        if not isinstance(records, list) or not all(isinstance(r, dict) for r in records) \
                or [r.get("path") for r in records] != list(wanted):
            raise Refused(f"{archive.name}'s index doesn't list every document once, in order")
        for record in records:
            platform, arch, crate = wanted[record["path"]]
            if (record.get("platform"), record.get("architecture"), record.get("component")) != (platform, arch, crate):
                raise Refused(f"{archive.name}'s index names {record['path']} wrongly")
            data = z.read(record["path"])
            if hashlib.sha256(data).hexdigest() != record.get("sha256"):
                raise Refused(f"{record['path']} isn't the document the index lists")
            check_document(data, crate, version, record["path"])
    return index


def release(version: str, transitional: bool) -> list[tuple[str, str]]:
    """What a release holds, as (what, pattern of its file name)."""
    v = re.escape(version)
    # Debian and RPM write a pre-release's hyphen as a tilde.
    package = v.replace(r"\-", "[-~]")
    files = [("the checksums", "SHA256SUMS"), ("their signature", r"SHA256SUMS\.sig")]
    for system, arch in PLATFORMS:
        if system == "windows":
            files.append((f"Windows {arch} installer", rf"Shellglow-{v}-{arch}\.msi"))
            files.append((f"Windows {arch} portable zip", rf"Shellglow-{v}-windows-{arch}\.zip"))
            if transitional:
                files.append((f"Windows {arch} installer under 0.3.1's name", rf"Shellglow-{v}-{arch}-user\.msi"))
        elif system == "linux":
            deb, rpm = LINUX[arch]
            files.append((f"Linux {arch} AppImage", rf"Shellglow-{v}-{arch}\.AppImage"))
            files.append((f"Linux {arch} Debian package", rf"shellglow_{package}-1_{deb}\.deb"))
            files.append((f"Linux {arch} RPM package", rf"shellglow-{package}-1\.{rpm}\.rpm"))
            files.append((f"Linux {arch} Flatpak", rf"Shellglow-{v}-{arch}\.flatpak"))
        elif system == "macos":
            files.append((f"macOS {arch} disk image", rf"Shellglow-{v}-macos-{arch}\.dmg"))
    files.append(("Arch Linux recipe", "PKGBUILD"))
    files.append(("Group Policy templates", r"policy-templates\.zip"))
    files.append(("winget manifests", r"winget-manifests\.zip"))
    files.append(("software bills of materials", rf"Shellglow-{v}-SBOM\.zip"))
    return files


SUMS = "SHA256SUMS"
# How far the release directory has come: SHA256SUMS isn't made yet, it is made (a trial run with no key stops
# there), or it is signed too.
STAGES = {"unsigned": (), "listed": (SUMS,), "signed": (SUMS, f"{SUMS}.sig")}


def check_sums(folder: Path, names: list[str]) -> None:
    """SHA256SUMS lists every other file of the release, once, with its SHA-256, as `sha256sum` writes it (in text
    or binary mode: `<hex>  <name>` or `<hex> *<name>`, as the app reads it)."""
    listed = {}
    for line in (folder / SUMS).read_text(encoding="utf-8").splitlines():
        found = re.fullmatch(r"([0-9a-f]{64}) [ *]([^/\\*]+)", line)
        if not found or found[2] in listed:
            raise Refused(f"{SUMS} has a line that isn't one file's SHA-256: {line!r}")
        listed[found[2]] = found[1]
    others = [n for n in names if n not in STAGES["signed"]]
    if sorted(listed) != others:
        wrong = sorted(set(listed) ^ set(others))
        raise Refused(f"{SUMS} doesn't list exactly the release's files: {', '.join(wrong)}")
    for name in others:
        if hashlib.sha256((folder / name).read_bytes()).hexdigest() != listed[name]:
            raise Refused(f"{name} isn't the file {SUMS} lists")


def check(folder: Path, version: str, transitional: bool, stage: str = "signed", root: Path | None = None) -> list[str]:
    """The release directory holds exactly the files of a release at this stage, the copies under 0.3.1's names are
    the installers themselves, SHA256SUMS lists the others, and the SBOM archive checks out. Gives the files,
    sorted."""
    version = release_version(version)
    made = STAGES[stage]
    paths = list(folder.iterdir())
    folders = sorted(p.name for p in paths if not p.is_file())
    if folders:
        raise Refused(f"not a file: {', '.join(folders)}")
    names = sorted(p.name for p in paths)
    left = set(names)
    for what, pattern in release(version, transitional):
        plain = pattern.replace("\\", "")
        if plain in STAGES["signed"] and plain not in made:
            continue
        matched = [n for n in names if re.fullmatch(pattern, n)]
        if len(matched) != 1:
            raise Refused(f"{what}: {len(matched)} files ({', '.join(matched) or 'none'})")
        left.discard(matched[0])
    loose = sorted(n for n in left if n.endswith(SUFFIX))
    if loose:
        raise Refused(f"bills of materials outside the archive: {', '.join(loose)}")
    if left:
        raise Refused(f"not a file of this release: {', '.join(sorted(left))}")
    if transitional:
        for system, arch in PLATFORMS:
            if system != "windows":
                continue
            unified = folder / f"Shellglow-{version}-{arch}.msi"
            copy = folder / f"Shellglow-{version}-{arch}-user.msi"
            if copy.read_bytes() != unified.read_bytes():
                raise Refused(f"{copy.name} isn't {unified.name}")
    verify(folder / f"Shellglow-{version}-SBOM.zip", version, root)
    if SUMS in made:
        check_sums(folder, names)
    return names


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    commands = parser.add_subparsers(dest="command", required=True)
    sbom = commands.add_parser("sbom", help="gather the bills of materials into one archive")
    sbom.add_argument("--version", required=True)
    sbom.add_argument("--input", required=True, type=Path, help="the folder of <platform>-<arch>-<crate>.cdx.json")
    sbom.add_argument("--output", required=True, type=Path)
    whole = commands.add_parser("check", help="check a release directory")
    whole.add_argument("--version", required=True)
    whole.add_argument("--dir", required=True, type=Path)
    whole.add_argument("--transitional", action="store_true", help="the installers are there under 0.3.1's names too")
    whole.add_argument("--stage", choices=STAGES, default="signed",
                       help="unsigned: before SHA256SUMS; listed: SHA256SUMS but no signature; signed: both")
    args = parser.parse_args(argv)
    try:
        if args.command == "sbom":
            index = build(args.input, args.version, args.output)
            print(f"{args.output}: {len(index['files'])} bills of materials, {len(PLATFORMS)} platforms")
        else:
            names = check(args.dir, args.version, args.transitional, args.stage)
            print(f"{args.dir}: the {len(names)} files of release {args.version}")
    except Refused as e:
        print(f"refused: {e}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
