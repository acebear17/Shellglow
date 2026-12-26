#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""A catalog for winget with one package in it, on this machine alone: what packaging/winget/check.ps1 updates from.
`winget upgrade` finds an installed copy through a catalog (its ProductCode, UpgradeCode, or name and publisher), and
does less with manifests given as files.

    python3 scripts/release/winget_source.py --manifests winget --certificate localhost.pem [--files dist]

It answers winget's REST interface (https://github.com/microsoft/winget-cli-restsource, version 1.7) at
https://localhost:8765/api with the manifests make.ps1 wrote, and gives the files of `--files` at /files. winget only
takes such a catalog over HTTPS: the certificate and its key are the caller's. Each question is printed.
"""

import argparse
import json
import re
import ssl
import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any
from urllib.parse import unquote, urlsplit

PORT = 8765


def read(text: str) -> Any:
    """The YAML make.ps1 writes, and no other: mappings, lists and plain or 'quoted' words, two spaces deeper."""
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
                    item, at = rest.strip("'"), at + 1
                items.append(item)
            return items, at
        found: dict[str, Any] = {}
        while at < len(lines) and lines[at][0] == indent and not lines[at][1].startswith("- "):
            key, _, value = lines[at][1].partition(":")
            at += 1
            if value.strip():
                found[key] = value.strip().strip("'")
            else:
                found[key], at = block(at, lines[at][0])
        return found, at

    whole, end = block(0, 0)
    if end != len(lines):
        raise ValueError(f"can't read: {lines[end][1]}")
    return whole


class Catalog:
    def __init__(self, folder: Path):
        said = [read(p.read_text(encoding="utf-8")) for p in sorted(folder.glob("*.yaml"))]
        kinds = {m["ManifestType"]: m for m in said}
        installer = kinds["installer"]
        about = ("PackageIdentifier", "PackageVersion", "ManifestType", "ManifestVersion")
        shared = {k: v for k, v in installer.items() if k not in (*about, "Installers")}
        self.id, self.version = installer["PackageIdentifier"], installer["PackageVersion"]
        self.locale = {k: v for k, v in kinds["defaultLocale"].items() if k not in about}
        self.installers = [{**shared, **i} for i in installer["Installers"]]
        entries = [e for i in self.installers for e in i["AppsAndFeaturesEntries"]]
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

    def search(self, asked: dict) -> dict | None:
        query = asked.get("Query")
        any_of = [self.fits(i) for i in asked.get("Inclusions") or []]
        if query:
            any_of += [query["KeyWord"].lower() in (self.id.lower(), self.locale["PackageName"].lower())]
        if (any_of and not any(any_of)) or not all(self.fits(f) for f in asked.get("Filters") or []):
            return None
        version = {"PackageVersion": self.version, "ProductCodes": self.codes["ProductCode"], "UpgradeCodes": self.codes["UpgradeCode"]}
        return {"Data": [{"PackageIdentifier": self.id, "PackageName": self.locale["PackageName"],
                          "Publisher": self.locale["Publisher"], "Versions": [version]}]}

    def manifest(self) -> dict:
        version = {"PackageVersion": self.version, "DefaultLocale": self.locale, "Installers": self.installers}
        return {"Data": {"PackageIdentifier": self.id, "Versions": [version]}}


INFORMATION = {"Data": {"SourceIdentifier": "shellglow-check", "ServerSupportedVersions": ["1.7.0"]}}


def handler(catalog: Catalog, files: Path | None) -> type[BaseHTTPRequestHandler]:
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
            if path == "/api/information":
                self.answer(INFORMATION)
            elif path.lower() == f"/api/packagemanifests/{catalog.id}".lower():
                self.answer(catalog.manifest())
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
            found = catalog.search(asked) if self.path == "/api/manifestSearch" else None
            print(f"{'found' if found else 'nothing'}: {json.dumps(asked)}", flush=True)
            self.answer(found)

    return Handler


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--manifests", required=True, type=Path)
    parser.add_argument("--certificate", required=True, type=Path, help="for localhost, with its key, as PEM")
    parser.add_argument("--files", type=Path)
    args = parser.parse_args(argv)
    server = ThreadingHTTPServer(("127.0.0.1", PORT), handler(Catalog(args.manifests), args.files))
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.minimum_version = ssl.TLSVersion.TLSv1_2
    context.load_cert_chain(args.certificate)
    server.socket = context.wrap_socket(server.socket, server_side=True)
    print(f"listening on {PORT}", flush=True)
    server.serve_forever()
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
