#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""A catalog for winget with our package in it, on this machine alone: what packaging/winget/check.ps1 updates from.
`winget upgrade` finds an installed copy through a catalog (its ProductCode, UpgradeCode, or name and publisher), and
does less with manifests given as files.

    python3 scripts/release/winget_source.py --manifests winget --certificate localhost.pem [--files dist]

It answers winget's REST interface (https://github.com/microsoft/winget-cli-restsource, version 1.7) at
https://localhost:8765/api with the manifests make.ps1 wrote, and gives the files of `--files` at /files. winget only
takes such a catalog over HTTPS: the certificate and its key are the caller's. Each question is printed.

winget looks for what a package depends on in the catalog the package is from, and nowhere else. So the packages the
manifests name under PackageDependencies are here too, as winget-pkgs has them today: that needs `gh` with a token
that can read public repositories. Without such a name nothing is fetched.
"""

import argparse
import base64
import json
import re
import ssl
import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any
from urllib.parse import unquote, urlsplit

import winget

PORT = 8765


def read(text: str) -> Any:
    """The YAML make.ps1 and winget-pkgs write, and no other: mappings, lists, plain or quoted words, and text after a
    `|-`, two spaces deeper."""
    lines = [(len(line) - len(line.lstrip()), line.strip()) for line in text.splitlines()
             if line.strip() and not line.lstrip().startswith("#")]

    def block(at: int, indent: int) -> tuple[Any, int]:
        if lines[at][1].startswith("- "):
            items = []
            while at < len(lines) and lines[at][0] == indent and lines[at][1].startswith("- "):
                rest = lines[at][1][2:]
                if re.match(r"\w+:( |$)", rest):
                    # The first key of a mapping stands beside the dash.
                    lines[at] = (indent + 2, rest)
                    item, at = block(at, indent + 2)
                else:
                    item, at = rest.strip("'\""), at + 1
                items.append(item)
            return items, at
        found: dict[str, Any] = {}
        while at < len(lines) and lines[at][0] == indent and not lines[at][1].startswith("- "):
            key, _, value = lines[at][1].partition(":")
            at += 1
            if re.fullmatch(r" [|>][-+]?", value):
                text = []
                while at < len(lines) and lines[at][0] > indent:
                    text.append(lines[at][1])
                    at += 1
                found[key] = "\n".join(text)
            elif value.strip():
                found[key] = value.strip().strip("'\"")
            else:
                found[key], at = block(at, lines[at][0])
        return found, at

    whole, end = block(0, 0)
    if end != len(lines):
        raise ValueError(f"can't read: {lines[end][1]}")
    return whole


class Catalog:
    """One package, in the version its manifests are about."""

    def __init__(self, manifests: list[str]):
        kinds = {m["ManifestType"]: m for m in map(read, manifests)}
        installer = kinds["installer"]
        about = ("PackageIdentifier", "PackageVersion", "ManifestType", "ManifestVersion")
        shared = {k: v for k, v in installer.items() if k not in (*about, "Installers")}
        self.id, self.version = installer["PackageIdentifier"], installer["PackageVersion"]
        self.locale = {k: v for k, v in kinds["defaultLocale"].items() if k not in about}
        self.installers = [{**shared, **i} for i in installer["Installers"]]
        for installer in self.installers:
            # The one list of numbers winget reads, and it passes over words.
            if codes := installer.get("InstallerSuccessCodes"):
                installer["InstallerSuccessCodes"] = [int(c) for c in codes]
        entries = [e for i in self.installers for e in (i, *i.get("AppsAndFeaturesEntries", []))]
        self.needs = sorted({d["PackageIdentifier"] for i in self.installers
                             for d in i.get("Dependencies", {}).get("PackageDependencies", [])})
        self.codes = {key: sorted({e[key] for e in entries if key in e}) for key in ("ProductCode", "UpgradeCode")}

    def fits(self, asked: dict) -> bool:
        """Whether the package is what one part of a question is about."""
        match = asked["RequestMatch"]
        word = match["KeyWord"].lower()
        name = self.locale["PackageName"]
        field = asked["PackageMatchField"]
        if field in self.codes:
            return word in (c.lower() for c in self.codes[field])
        if field == "NormalizedPackageNameAndPublisher":
            # winget leaves the publisher out of this question. Its own catalog is a database, and compares both.
            return word == re.sub(r"\W", "", name).lower()
        own = {"PackageIdentifier": self.id, "PackageName": name}.get(field, "").lower()
        return bool(own) and (word in own if match["MatchType"] == "Substring" else word == own)

    def search(self, asked: dict) -> list[dict]:
        query = asked.get("Query")
        any_of = [self.fits(i) for i in asked.get("Inclusions") or []]
        if query:
            any_of += [query["KeyWord"].lower() in (self.id.lower(), self.locale["PackageName"].lower())]
        if (any_of and not any(any_of)) or not all(self.fits(f) for f in asked.get("Filters") or []):
            return []
        version = {"PackageVersion": self.version, "ProductCodes": self.codes["ProductCode"], "UpgradeCodes": self.codes["UpgradeCode"]}
        return [{"PackageIdentifier": self.id, "PackageName": self.locale["PackageName"],
                 "Publisher": self.locale["Publisher"], "Versions": [version]}]

    def manifest(self) -> dict:
        version = {"PackageVersion": self.version, "DefaultLocale": self.locale, "Installers": self.installers}
        return {"Data": {"PackageIdentifier": self.id, "Versions": [version]}}


def published(get: winget.Get, name: str) -> Catalog:
    """A package of winget-pkgs, in its newest version."""
    folder = f"manifests/{name[0].lower()}/{name.replace('.', '/')}"
    versions = [e["name"] for e in get(f"repos/{winget.CATALOG}/contents/{folder}") or []
                if e["type"] == "dir" and re.fullmatch(r"\d+(\.\d+)*", e["name"])]
    if not versions:
        raise winget.Refused(f"{winget.CATALOG} has no {name}, and the manifests name it as a dependency")
    newest = max(versions, key=lambda v: [int(n) for n in v.split(".")])

    def text(file: str) -> str:
        found = get(f"repos/{winget.CATALOG}/contents/{folder}/{newest}/{file}")
        if found is None:
            raise winget.Refused(f"{winget.CATALOG} has no {file} for {name} {newest}")
        return base64.b64decode(found["content"]).decode("utf-8-sig")

    about = text(f"{name}.yaml")
    return Catalog([about, text(f"{name}.installer.yaml"), text(f"{name}.locale.{read(about)['DefaultLocale']}.yaml")])


def with_needs(get: winget.Get, first: Catalog) -> dict[str, Catalog]:
    """The package and all it depends on, by lower-case identifier."""
    found, left = {first.id.lower(): first}, list(first.needs)
    while left:
        name = left.pop()
        if name.lower() not in found:
            found[name.lower()] = package = published(get, name)
            left += package.needs
    return found


INFORMATION = {"Data": {"SourceIdentifier": "shellglow-check", "ServerSupportedVersions": ["1.7.0"]}}


def handler(packages: dict[str, Catalog], files: Path | None) -> type[BaseHTTPRequestHandler]:
    class Handler(BaseHTTPRequestHandler):
        def answer(self, body: dict | None) -> None:
            data = json.dumps(body).encode() if body else b""
            self.send_response(200 if body else 204)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

        def do_GET(self) -> None:
            path = unquote(urlsplit(self.path).path)
            package = packages.get(path.lower().removeprefix("/api/packagemanifests/"))
            if path == "/api/information":
                self.answer(INFORMATION)
            elif package:
                self.answer(package.manifest())
            else:
                file = path.removeprefix("/files/")
                # By the names there are, so nothing outside the folder can be asked for.
                known = {p.name: p for p in files.iterdir() if p.is_file()} if files else {}
                if not path.startswith("/files/") or file not in known:
                    self.send_error(404)
                    return
                data = known[file].read_bytes()
                self.send_response(200)
                self.send_header("Content-Type", "application/octet-stream")
                self.send_header("Content-Length", str(len(data)))
                self.end_headers()
                self.wfile.write(data)

        def do_HEAD(self) -> None:
            self.send_error(405)

        def do_POST(self) -> None:
            asked = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            found = [p for c in packages.values() for p in c.search(asked)] if self.path == "/api/manifestSearch" else []
            print(f"{', '.join(p['PackageIdentifier'] for p in found) or 'nothing'}: {json.dumps(asked)}", flush=True)
            self.answer({"Data": found} if found else None)

    return Handler


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--manifests", required=True, type=Path)
    parser.add_argument("--certificate", required=True, type=Path, help="for localhost, with its key, as PEM")
    parser.add_argument("--files", type=Path)
    args = parser.parse_args(argv)
    ours = Catalog([p.read_text(encoding="utf-8") for p in sorted(args.manifests.glob("*.yaml"))])
    packages = with_needs(winget.github, ours)
    server = ThreadingHTTPServer(("127.0.0.1", PORT), handler(packages, args.files))
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.minimum_version = ssl.TLSVersion.TLSv1_2
    context.load_cert_chain(args.certificate)
    server.socket = context.wrap_socket(server.socket, server_side=True)
    print(f"listening on {PORT} with {', '.join(f'{p.id} {p.version}' for p in packages.values())}", flush=True)
    server.serve_forever()
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
