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

DOWNLOAD_PAGES = (
    "README.md",
    "docs/install/windows.md",
    "docs/install/macos.md",
)
RELEASE_FILE_NAME = re.compile(
    r"\b(?i:shellglow)[-_](?:<version>|\d+\.\d+\.\d+)(?:<[^>]+>|[^\s<>()\[\],;:|*`'\"])*"
)


def architectures_for(template):
    """Architecture tokens `assets.PLATFORMS` uses for `<arch>` in a download-page file name."""
    if template.endswith(".msi") or (template.endswith(".zip") and "-windows-" in template):
        return [arch for system, arch in assets.PLATFORMS if system == "windows"]
    if template.endswith(".deb"):
        return [assets.LINUX[arch][0] for system, arch in assets.PLATFORMS if system == "linux"]
    if template.endswith(".rpm"):
        return [assets.LINUX[arch][1] for system, arch in assets.PLATFORMS if system == "linux"]
    if template.endswith((".AppImage", ".flatpak")):
        return [arch for system, arch in assets.PLATFORMS if system == "linux"]
    if template.endswith(".dmg"):
        return [arch for system, arch in assets.PLATFORMS if system == "macos"]
    return []


def expand_page_name(template, version=VERSION):
    """Substitutes `<version>` and `<arch>` in a release file name from a download page."""
    filled = template.replace("<version>", version)
    if "<arch>" not in filled:
        return [filled]
    return [filled.replace("<arch>", arch) for arch in architectures_for(template)]


def download_page_problems(root=None, version=VERSION):
    """Returns mismatches between the download pages and `assets.release(version, ...)`."""
    root = root or assets.ROOT
    allowed = assets.release(version, True)
    non_download = {
        "SHA256SUMS",
        "SHA256SUMS.sig",
        "PKGBUILD",
        "policy-templates.zip",
        "winget-manifests.zip",
        f"Shellglow-{version}-SBOM.zip",
    }
    required = [(what, pattern) for what, pattern in assets.release(version, False)
                if unpattern(pattern) not in non_download]
    problems = []
    readme_named = set()
    for page in DOWNLOAD_PAGES:
        lines = (root / page).read_text(encoding="utf-8").splitlines()
        found_any = False
        for line_no, line in enumerate(lines, 1):
            for match in RELEASE_FILE_NAME.finditer(line):
                template = match.group(0)
                if template.endswith(".") and not template.endswith(".."):
                    template = template[:-1]
                found_any = True
                expanded = expand_page_name(template, version)
                if not expanded:
                    problems.append(f"{page}:{line_no}: {template} matches no architecture in release {version}")
                    continue
                for candidate in expanded:
                    if any(re.fullmatch(pattern, candidate) for _, pattern in allowed):
                        if page == "README.md":
                            readme_named.add(candidate)
                    else:
                        problems.append(
                            f"{page}:{line_no}: {template} ({candidate}) is not a file of release {version}"
                        )
        if not found_any:
            problems.append(f"{page}: names no release files")
    for what, pattern in required:
        if not any(re.fullmatch(pattern, name) for name in readme_named):
            problems.append(f"README.md doesn't name {what} ({unpattern(pattern)})")
    return problems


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
            (replaced("SBOM/index.json", json.dumps(dict(index, files=["SBOM/windows/x64/alpha.cdx.json"]))),
             "every document once"),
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

    def fill(self, transitional=True, stage="signed"):
        """Puts a release in the release directory: the archive, a stand-in for every other file, and as far as
        `stage` goes, SHA256SUMS of them as sha256sum writes it and a stand-in signature."""
        self.build()
        names = []
        for _, pattern in assets.release(VERSION, transitional):
            name = unpattern(pattern)
            names.append(name)
            if name.endswith("SBOM.zip") or name in assets.STAGES["signed"]:
                continue
            (self.dist / name).write_bytes(b"installer" if name.endswith(".msi") else name.encode())
        self.list_sums(stage)
        return [n for n in names if n not in assets.STAGES["signed"] or n in assets.STAGES[stage]]

    def list_sums(self, stage="signed"):
        if "SHA256SUMS" in assets.STAGES[stage]:
            files = sorted(p for p in self.dist.iterdir() if p.name not in assets.STAGES["signed"])
            sums = "".join(f"{hashlib.sha256(p.read_bytes()).hexdigest()}  {p.name}\n" for p in files)
            (self.dist / "SHA256SUMS").write_text(sums, newline="\n")
        if "SHA256SUMS.sig" in assets.STAGES[stage]:
            (self.dist / "SHA256SUMS.sig").write_text("signature")

    def test_a_whole_release_passes(self):
        names = self.fill()
        self.assertEqual(assets.check(self.dist, VERSION, True, root=self.root), sorted(names))
        for name in [f"Shellglow-{VERSION}-x64-user.msi", f"Shellglow-{VERSION}-macos-arm64.dmg",
                     f"shellglow_{VERSION}-1_arm64.deb", f"shellglow-{VERSION}-1.aarch64.rpm",
                     f"Shellglow-{VERSION}-windows-arm64.zip", f"Shellglow-{VERSION}-SBOM.zip"]:
            self.assertIn(name, names)

    def test_the_release_files_are_counted_not_assumed(self):
        # 2 Windows installers and zips, 8 Linux packages, a recipe, 2 disk images, the templates, the manifests,
        # the archive and the two signature files; 2 more while 0.3.1's names are kept.
        self.assertEqual(len(assets.release(VERSION, False)), 20)
        self.assertEqual(len(assets.release(VERSION, True)), 22)

    def test_each_stage_expects_its_own_files(self):
        self.fill(stage="unsigned")
        self.assertNotIn("SHA256SUMS", assets.check(self.dist, VERSION, True, "unsigned", root=self.root))
        self.refused("the checksums: 0 files", assets.check, self.dist, VERSION, True, root=self.root)
        self.list_sums("listed")
        self.refused("not a file of this release: SHA256SUMS", assets.check, self.dist, VERSION, True, "unsigned",
                     root=self.root)
        self.assertIn("SHA256SUMS", assets.check(self.dist, VERSION, True, "listed", root=self.root))
        self.refused("their signature: 0 files", assets.check, self.dist, VERSION, True, root=self.root)
        self.list_sums("signed")
        self.assertIn("SHA256SUMS.sig", assets.check(self.dist, VERSION, True, root=self.root))

    def test_the_checksums_list_every_other_file_and_its_digest(self):
        self.fill()
        sums = self.dist / "SHA256SUMS"
        good = sums.read_text()
        lines = good.splitlines(keepends=True)
        policy = next(i for i, line in enumerate(lines) if line.endswith("  policy-templates.zip\n"))
        for text, reason in [
            ("".join(lines[:policy] + lines[policy + 1:]), "doesn't list exactly the release's files: policy-templates"),
            (good + good.splitlines(keepends=True)[0], "has a line that isn't one file's SHA-256"),
            (good + f"{'0' * 64}  SHA256SUMS.sig\n", "doesn't list exactly"),
            (good.replace("  ", " ", 1), "has a line that isn't one file's SHA-256"),
            (good + f"{'0' * 64}  ../x\n", "has a line that isn't one file's SHA-256"),
        ]:
            with self.subTest(reason=reason):
                sums.write_text(text, newline="\n")
                self.refused(reason, assets.check, self.dist, VERSION, True, root=self.root)
        # Binary mode, as sha256sum writes it on Windows.
        sums.write_text(good.replace("  ", " *"), newline="\n")
        assets.check(self.dist, VERSION, True, root=self.root)
        sums.write_text(good, newline="\n")
        (self.dist / "PKGBUILD").write_text("changed after it was listed")
        self.refused("PKGBUILD isn't the file SHA256SUMS lists", assets.check, self.dist, VERSION, True,
                     root=self.root)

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

    def test_the_updaters_tests_see_the_files_of_a_release(self):
        # crates/shellglow-core/src/update/tests.rs chooses among these, as 0.3.1 and this version would.
        fixture = assets.ROOT / "tests" / "fixtures" / "release" / "files-0.4.0.txt"
        names = sorted(unpattern(p) for _, p in assets.release("0.4.0", True))
        self.assertEqual(fixture.read_text(encoding="utf-8").splitlines(), names)

    def test_the_download_pages_name_the_files_of_a_release(self):
        self.assertEqual(download_page_problems(), [])

    def test_a_download_page_naming_a_dropped_platform_is_refused(self):
        without_macos = tuple(p for p in assets.PLATFORMS if p[0] != "macos")
        with patch.object(assets, "PLATFORMS", without_macos):
            problems = download_page_problems()
        readme = [p for p in problems if p.startswith("README.md:")]
        self.assertEqual(len(readme), 2, readme)
        self.assertTrue(any("Shellglow-<version>-macos-arm64.dmg" in p for p in readme), readme)
        self.assertTrue(any("Shellglow-<version>-macos-x86_64.dmg" in p for p in readme), readme)
        self.assertTrue(any(p.startswith("docs/install/macos.md:") for p in problems), problems)

        without_windows = tuple(p for p in assets.PLATFORMS if p[0] != "windows")
        with patch.object(assets, "PLATFORMS", without_windows):
            problems = download_page_problems()
        self.assertTrue(any(p.startswith("README.md:") and "Shellglow-<version>-<arch>.msi" in p
                            for p in problems), problems)
        self.assertTrue(any(p.startswith("docs/install/windows.md:") for p in problems), problems)

    def test_a_download_page_with_an_unknown_or_missing_file_is_refused(self):
        copy = Path(self.temp.name) / "docs-copy"
        for page in DOWNLOAD_PAGES:
            dest = copy / page
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_text((assets.ROOT / page).read_text(encoding="utf-8"), encoding="utf-8")
        self.assertEqual(download_page_problems(copy), [])

        win = copy / "docs/install/windows.md"
        original_win = win.read_text(encoding="utf-8")
        win.write_text(original_win.replace("Shellglow-<version>-x64.msi", "Shellglow-<version>-x64-machine.msi", 1),
                       encoding="utf-8")
        problems = download_page_problems(copy)
        self.assertTrue(any("docs/install/windows.md:" in p and "Shellglow-<version>-x64-machine.msi" in p
                            for p in problems), problems)
        win.write_text(original_win, encoding="utf-8")

        mac = copy / "docs/install/macos.md"
        original_mac = mac.read_text(encoding="utf-8")
        mac.write_text(original_mac.replace("Shellglow-<version>-macos-arm64.dmg",
                                            "Shellglow-<version>-macos-universal.dmg", 1),
                       encoding="utf-8")
        problems = download_page_problems(copy)
        self.assertTrue(any("docs/install/macos.md:" in p and "Shellglow-<version>-macos-universal.dmg" in p
                            for p in problems), problems)
        mac.write_text(original_mac, encoding="utf-8")

        readme = copy / "README.md"
        original_readme = readme.read_text(encoding="utf-8")
        readme.write_text(original_readme.replace("Shellglow-<version>-<arch>.flatpak", "the `.flatpak`"),
                          encoding="utf-8")
        problems = download_page_problems(copy)
        self.assertTrue(any("Shellglow-0.4.0-x86_64.flatpak" in p for p in problems), problems)
        self.assertTrue(any("Shellglow-0.4.0-aarch64.flatpak" in p for p in problems), problems)

        readme.write_text(original_readme + "\n`Shellglow-<version>-<arch>.exe`\n`Shellglow-<version>-<cpu>.msi`\n",
                          encoding="utf-8")
        problems = download_page_problems(copy)
        self.assertTrue(any("Shellglow-<version>-<arch>.exe" in p for p in problems), problems)
        self.assertTrue(any("Shellglow-<version>-<cpu>.msi" in p for p in problems), problems)

    def test_concrete_version_and_trailing_suffix_names_are_checked(self):
        copy = Path(self.temp.name) / "docs-concrete"
        for page in DOWNLOAD_PAGES:
            dest = copy / page
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_text((assets.ROOT / page).read_text(encoding="utf-8"), encoding="utf-8")
        self.assertEqual(download_page_problems(copy), [])

        win = copy / "docs/install/windows.md"
        original_win = win.read_text(encoding="utf-8")
        for bad_name in ("Shellglow-0.4.0-x64-machine.msi", "Shellglow-0.3.1-x64.msi"):
            with self.subTest(bad_name=bad_name):
                win.write_text(original_win.replace("Shellglow-<version>-x64.msi", bad_name, 1), encoding="utf-8")
                problems = download_page_problems(copy)
                self.assertTrue(any("docs/install/windows.md:" in p and bad_name in p for p in problems), problems)
        win.write_text(original_win.replace("Shellglow-<version>-x64.msi", "Shellglow-0.4.0-x64.msi", 1),
                       encoding="utf-8")
        self.assertEqual(download_page_problems(copy), [])

        win.write_text(original_win + "\n`Shellglow-<version>-<arch>.msi+bad`\n`Shellglow-0.4.0-x64.msi=foo`\n",
                       encoding="utf-8")
        problems = download_page_problems(copy)
        self.assertTrue(any("Shellglow-<version>-<arch>.msi+bad" in p for p in problems), problems)
        self.assertTrue(any("Shellglow-0.4.0-x64.msi=foo" in p for p in problems), problems)

        win.write_text(original_win + "\nSee Shellglow-<version>-x64.msi.\n", encoding="utf-8")
        self.assertEqual(download_page_problems(copy), [])
        win.write_text(original_win + "\nSee Shellglow-<version>-x64.msi..\n", encoding="utf-8")
        problems = download_page_problems(copy)
        self.assertTrue(any("Shellglow-<version>-x64.msi.." in p for p in problems), problems)
        win.write_text(original_win, encoding="utf-8")

        readme = copy / "README.md"
        original_readme = readme.read_text(encoding="utf-8")
        readme.write_text(original_readme + "\n`shellglow_0.4.0-1_x64.deb`\n", encoding="utf-8")
        problems = download_page_problems(copy)
        self.assertTrue(any("README.md:" in p and "shellglow_0.4.0-1_x64.deb" in p for p in problems), problems)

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
