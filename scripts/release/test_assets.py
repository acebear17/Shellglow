# SPDX-License-Identifier: GPL-3.0-only
import hashlib
import io
import json
import re
import tempfile
import unittest
import warnings
import zipfile
from contextlib import redirect_stderr
from pathlib import Path
from unittest.mock import patch

import assets

VERSION = "0.4.0"


def document(crate, version=VERSION, **changes):
    bom = {
        "bomFormat": "CycloneDX",
        "specVersion": "1.3",
        "version": 1,
        "metadata": {"component": {"type": "application", "name": crate, "version": version}},
        "components": [{"name": "dep", "version": "1.0.0"}],
        "dependencies": [],
    }
    bom.update(changes)
    # Its own spacing, so a rewritten copy would show.
    return json.dumps(bom, indent=1).encode()


def unpattern(pattern):
    """The file name a pattern of `assets.release` matches."""
    return re.sub(r"\\(.)", r"\1", pattern).replace("[-~]", "-")


class Release(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        base = Path(self.temp.name)
        self.root = base / "repo"
        for member, name in [("crates/b", "beta"), ("crates/a", "alpha")]:
            (self.root / member).mkdir(parents=True)
            (self.root / member / "Cargo.toml").write_text(f'[package]\nname = "{name}"\n')
        (self.root / "Cargo.toml").write_text('[workspace]\nmembers = ["crates/b", "crates/a"]\n')
        self.sbom = base / "sbom"
        self.sbom.mkdir()
        for system, arch in assets.PLATFORMS:
            for crate in ("alpha", "beta"):
                (self.sbom / f"{system}-{arch}-{crate}.cdx.json").write_bytes(document(crate))
        self.dist = base / "dist"
        self.dist.mkdir()

    def build(self, output=None):
        output = output or self.dist / f"Shellglow-{VERSION}-SBOM.zip"
        return assets.build(self.sbom, VERSION, output, self.root), output

    def refused(self, pattern, call, *args, **kwargs):
        with self.assertRaisesRegex(assets.Refused, pattern):
            call(*args, **kwargs)

    def test_the_workspace_crates_are_read_from_cargo(self):
        self.assertEqual(assets.crates(self.root), ["alpha", "beta"])
        real = assets.crates()
        self.assertIn("shellglow-core", real)
        self.assertEqual(real, sorted(set(real)))

    def test_every_document_goes_in_unchanged_with_its_digest(self):
        index, archive = self.build()
        self.assertEqual(index["release"], VERSION)
        self.assertEqual(len(index["files"]), len(assets.PLATFORMS) * 2)
        with zipfile.ZipFile(archive) as z:
            names = z.namelist()
            self.assertEqual(names, sorted(names))
            self.assertIn("SBOM/windows/arm64/alpha.cdx.json", names)
            self.assertIn("SBOM/macos/x86_64/beta.cdx.json", names)
            self.assertEqual(json.loads(z.read("SBOM/index.json")), index)
            for record in index["files"]:
                original = self.sbom / f"{record['platform']}-{record['architecture']}-{record['component']}.cdx.json"
                data = z.read(record["path"])
                self.assertEqual(data, original.read_bytes())
                self.assertEqual(record["sha256"], hashlib.sha256(data).hexdigest())
            for info in z.infolist():
                self.assertEqual(info.date_time, assets.EPOCH)
        # The documents in the folder are left as they were.
        self.assertEqual((self.sbom / "linux-x86_64-alpha.cdx.json").read_bytes(), document("alpha"))

    def test_the_same_documents_make_the_same_archive(self):
        _, first = self.build()
        # Files written again, in another order and at another time, still make the same bytes.
        for path in sorted(self.sbom.iterdir(), reverse=True):
            path.write_bytes(path.read_bytes())
        _, second = self.build(self.dist.parent / "again.zip")
        self.assertEqual(first.read_bytes(), second.read_bytes())

    def test_a_missing_document_is_refused(self):
        (self.sbom / "macos-arm64-beta.cdx.json").unlink()
        self.refused("missing: macos-arm64-beta.cdx.json", self.build)

    def test_a_document_of_no_platform_or_crate_is_refused(self):
        for name in ["linux-riscv64-alpha.cdx.json", "windows-x64-gamma.cdx.json", "notes.txt"]:
            with self.subTest(name=name):
                (self.sbom / name).write_text("{}")
                self.refused(f"not a bill of materials of this release: {name}", self.build)
                (self.sbom / name).unlink()

    def test_an_invalid_document_is_refused(self):
        target = self.sbom / "windows-x64-alpha.cdx.json"
        for data, reason in [
            (b"not json", "isn't JSON"),
            (b"\xff\xfe", "isn't JSON"),
            (b"[]", "isn't a CycloneDX document"),
            (document("alpha", bomFormat="SPDX"), "isn't a CycloneDX document"),
            (document("alpha", specVersion=None), "has no specVersion"),
            (document("alpha", metadata={}), "doesn't say what it describes"),
            (document("beta"), "describes 'beta', not alpha"),
            (document("alpha", version="0.3.1"), "describes version '0.3.1', not 0.4.0"),
            (document("alpha", components=None), "has no components"),
            (document("alpha", dependencies={}), "has no dependencies"),
        ]:
            with self.subTest(reason=reason, data=data[:20]):
                target.write_bytes(data)
                self.refused(reason, self.build)

    def test_a_tampered_archive_is_refused(self):
        _, archive = self.build()
        with zipfile.ZipFile(archive) as z:
            contents = [(n, z.read(n)) for n in z.namelist()]
        index = json.loads(dict(contents)["SBOM/index.json"])

        def rewrite(changed):
            broken = self.dist.parent / "broken.zip"
            with zipfile.ZipFile(broken, "w") as z:
                for name, data in changed:
                    z.writestr(name, data)
            return broken

        def replaced(name, data):
            return [(n, data if n == name else d) for n, d in contents]

        doubled = dict(index, files=index["files"] + index["files"][:1])
        renamed = json.loads(json.dumps(index))
        renamed["files"][0]["architecture"] = "x86_64"
        for changed, reason in [
            ([(n, d) for n, d in contents if n != "SBOM/index.json"], "wrong entries"),
            ([(n, d) for n, d in contents if not n.endswith("beta.cdx.json")], "wrong entries"),
            (contents + [("SBOM/extra.cdx.json", b"{}")], "wrong entries"),
            (contents + [("../SBOM/windows/x64/alpha.cdx.json", b"{}")], "wrong entries"),
            (contents + contents[:1], "holds an entry twice"),
            (replaced("SBOM/linux/aarch64/alpha.cdx.json", document("alpha", components=[])),
             "isn't the document the index lists"),
            (replaced("SBOM/index.json", b"{"), "index isn't JSON"),
            (replaced("SBOM/index.json", json.dumps(dict(index, release="0.3.1"))), "isn't the archive"),
            (replaced("SBOM/index.json", json.dumps(doubled)), "every document once"),
            (replaced("SBOM/index.json", json.dumps(renamed)), "names .* wrongly"),
        ]:
            with self.subTest(reason=reason), warnings.catch_warnings():
                warnings.simplefilter("ignore")  # zipfile warns of the name written twice
                self.refused(reason, assets.verify, rewrite(changed), VERSION, self.root)
        self.refused("isn't a zip", assets.verify, self.sbom / "windows-x64-alpha.cdx.json", VERSION, self.root)

    def test_a_version_that_is_not_a_release_is_refused(self):
        for version in ["v0.4.0", "0.4", "0.4.0/../x", ""]:
            with self.subTest(version=version):
                self.refused("not a release version", assets.build, self.sbom, version, self.dist / "x.zip", self.root)

    def fill(self, transitional=True, signed=True):
        """Puts a release in the release directory: the archive, and a stand-in for every other file."""
        self.build()
        names = []
        for _, pattern in assets.release(VERSION, transitional):
            name = unpattern(pattern)
            names.append(name)
            if name.endswith("SBOM.zip") or (name.startswith("SHA256SUMS") and not signed):
                continue
            (self.dist / name).write_bytes(b"installer" if name.endswith(".msi") else name.encode())
        return names

    def test_a_whole_release_passes(self):
        names = self.fill()
        self.assertEqual(assets.check(self.dist, VERSION, True, root=self.root), sorted(names))
        for name in [f"Shellglow-{VERSION}-x64-user.msi", f"Shellglow-{VERSION}-macos-arm64.dmg",
                     f"shellglow_{VERSION}-1_arm64.deb", f"shellglow-{VERSION}-1.aarch64.rpm",
                     f"Shellglow-{VERSION}-windows-arm64.zip", f"Shellglow-{VERSION}-SBOM.zip"]:
            self.assertIn(name, names)

    def test_the_release_files_are_counted_not_assumed(self):
        # 2 Windows installers and zips, 6 Linux packages, a recipe, 2 disk images, the templates, the manifests,
        # the archive and the two signature files; 2 more while 0.3.1's names are kept.
        self.assertEqual(len(assets.release(VERSION, False)), 18)
        self.assertEqual(len(assets.release(VERSION, True)), 20)

    def test_before_signing_the_checksums_are_not_expected(self):
        self.fill(signed=False)
        self.assertNotIn("SHA256SUMS", assets.check(self.dist, VERSION, True, signed=False, root=self.root))
        self.refused("the checksums: 0 files", assets.check, self.dist, VERSION, True, root=self.root)

    def test_loose_bills_of_materials_are_refused(self):
        self.fill()
        (self.dist / "windows-x64-alpha.cdx.json").write_bytes(document("alpha"))
        self.refused("bills of materials outside the archive", assets.check, self.dist, VERSION, True, root=self.root)

    def test_a_missing_or_extra_file_is_refused(self):
        self.fill()
        extra = self.dist / "Shellglow-0.4.0-x64-machine.msi"
        extra.write_bytes(b"old")
        self.refused(f"not a file of this release: {extra.name}", assets.check, self.dist, VERSION, True,
                     root=self.root)
        extra.unlink()
        other = self.dist / "shellglow_0.3.1-1_amd64.deb"
        other.write_bytes(b"")
        self.refused(f"not a file of this release: {other.name}", assets.check, self.dist, VERSION, True,
                     root=self.root)
        other.unlink()
        (self.dist / "Shellglow-0.4.0-macos-x86_64.dmg").unlink()
        self.refused("macOS x86_64 disk image: 0 files", assets.check, self.dist, VERSION, True, root=self.root)

    def test_the_old_names_are_the_same_installer_and_only_while_kept(self):
        self.fill()
        self.refused("not a file of this release: Shellglow-0.4.0-arm64-user.msi, Shellglow-0.4.0-x64-user.msi",
                     assets.check, self.dist, VERSION, False, root=self.root)
        (self.dist / "Shellglow-0.4.0-arm64-user.msi").write_bytes(b"something else")
        self.refused("Shellglow-0.4.0-arm64-user.msi isn't Shellglow-0.4.0-arm64.msi", assets.check, self.dist,
                     VERSION, True, root=self.root)

    def test_a_pre_release_names_its_packages_with_a_tilde(self):
        patterns = dict(assets.release("0.4.0-rc.1", False))
        self.assertRegex("shellglow_0.4.0~rc.1-1_amd64.deb", patterns["Linux x86_64 Debian package"])
        self.assertRegex("Shellglow-0.4.0-rc.1-x64.msi", patterns["Windows x64 installer"])
        self.assertIsNone(re.fullmatch(patterns["Windows x64 installer"], "Shellglow-0.4.0-rc.1x-x64.msi"))

    def test_the_command_line_reports_a_refusal(self):
        (self.sbom / "linux-x86_64-alpha.cdx.json").unlink()
        output = self.dist / "x.zip"
        errors = io.StringIO()
        with patch.object(assets, "ROOT", self.root), redirect_stderr(errors):
            code = assets.main(["sbom", "--version", VERSION, "--input", str(self.sbom), "--output", str(output)])
        self.assertEqual(code, 1)
        self.assertEqual(errors.getvalue(), "refused: missing: linux-x86_64-alpha.cdx.json\n")
        self.assertFalse(output.exists())


if __name__ == "__main__":
    unittest.main()
