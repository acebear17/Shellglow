# SPDX-License-Identifier: GPL-3.0-only
"""What winget.py answers for made-up releases and pull requests, and how winget.yml guards the token."""
import base64
import copy
import io
import os
import re
import sys
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import winget  # noqa: E402
import winget_source  # noqa: E402
from test_workflow import ROOT, jobs, needs  # noqa: E402

REPOSITORY = "example/app"
OPEN = f"repos/{winget.CATALOG}/pulls?state=open&sort=created&direction=desc&per_page=100"


def release(version, **changes):
    assets = [{"name": f"Shellglow-{version}-{name}", "state": "uploaded", "digest": "sha256:" + digit * 64,
               "browser_download_url": f"https://github.com/{REPOSITORY}/releases/download/v{version}/Shellglow-{version}-{name}"}
              for name, digit in (("x64.msi", "a"), ("arm64.msi", "b"), ("x64-user.msi", "a"), ("windows-x64.zip", "c"))]
    return {"tag_name": f"v{version}", "draft": False, "prerelease": False, "immutable": True, "assets": assets} | changes


def pull(number, title, state="open", merged=None):
    return {"number": number, "title": title, "state": state, "html_url": f"https://example.com/{number}",
            "pull_request": {"merged_at": merged}}


def manifest(version="0.5.0", quote="'"):
    entry = """- Architecture: {arch}
  InstallerType: wix
  Scope: {scope}
  InstallerUrl: https://github.com/example/app/releases/download/v{version}/Shellglow-{version}-{arch}.msi
  InstallerSha256: {sha}
  InstallerSwitches:
    Custom: {custom}
  ProductCode: {q}{{1}}{q}
"""
    text = f"PackageIdentifier: {winget.IDENTIFIER}\nPackageVersion: {version}\nInstallers:\n"
    for arch, digit in (("x64", "A"), ("arm64", "B")):
        for scope, custom in (("user", "ALLUSERS=2"), ("machine", "ALLUSERS=1")):
            text += entry.format(arch=arch, scope=scope, version=version, sha=digit * 64, custom=custom, q=quote)
    return text


class Case(unittest.TestCase):
    def setUp(self):
        self.releases = [release("0.3.1"), release("0.4.0"), release("0.5.0")]
        self.catalog = ["0.4.0"]
        self.searched, self.newest, self.incomplete = [], [], False
        self.answers = {}

    def get(self, path):
        if path in self.answers:
            return self.answers[path]
        if path == f"repos/{REPOSITORY}/releases?per_page=100":
            return self.releases
        if path.startswith(f"repos/{REPOSITORY}/releases/tags/"):
            return next((r for r in self.releases if path.endswith("/" + r["tag_name"])), None)
        if path == f"repos/{winget.CATALOG}/contents/{winget.FOLDER}":
            return [{"name": v, "type": "dir"} for v in self.catalog] or None
        if path.startswith("search/issues?q="):
            return {"items": self.searched, "incomplete_results": self.incomplete}
        if path == OPEN:
            return self.newest
        raise AssertionError(f"asked for {path}")

    def plan(self, *args, **options):
        return winget.plan(self.get, REPOSITORY, *args, **options)


class Plan(Case):
    def test_the_newest_full_release_is_sent_as_a_new_version(self):
        p = self.plan()
        self.assertEqual((p.version, p.previous, p.architectures, p.send), ("0.5.0", "0.4.0", ("arm64", "x64"), True))
        self.assertEqual(p.title, "New version: Shellglow.Shellglow version 0.5.0")

    def test_the_first_one_is_a_new_package(self):
        self.catalog = []
        self.assertEqual(self.plan("0.4.0").title, "New package: Shellglow.Shellglow version 0.4.0")

    def test_versions_are_compared_as_numbers(self):
        self.releases.append(release("0.10.0"))
        self.assertEqual(self.plan().version, "0.10.0")

    def test_drafts_and_prereleases_are_never_sent(self):
        for changes in ({"draft": True}, {"prerelease": True}):
            self.releases[-1] = release("0.5.0", **changes)
            self.assertEqual(self.plan().version, "0.4.0")
            with self.assertRaisesRegex(winget.Refused, "draft or a pre-release"):
                self.plan("0.5.0")
        # By its version too, even when nobody marked it as one.
        self.releases[-1] = release("0.5.0-rc.1")
        self.assertEqual(self.plan().version, "0.4.0")
        with self.assertRaises(winget.Refused):
            self.plan("0.5.0-rc.1")

    def test_a_release_with_an_installer_for_each_scope_is_not_sent(self):
        self.releases = [release("0.3.1")]
        self.assertEqual((self.plan().version, self.plan().send), ("", False))
        with self.assertRaisesRegex(winget.Refused, "an installer for each scope"):
            self.plan("0.3.1")

    def test_files_that_can_still_change_are_refused(self):
        self.releases[-1]["immutable"] = False
        with self.assertRaisesRegex(winget.Refused, "immutable"):
            self.plan()

    def test_only_the_architectures_there_are(self):
        self.releases[-1]["assets"] = [a for a in self.releases[-1]["assets"] if "arm64" not in a["name"]]
        self.assertEqual(self.plan().architectures, ("x64",))
        self.releases[-1]["assets"][0]["name"] = "Shellglow-0.5.0-riscv64.msi"
        with self.assertRaisesRegex(winget.Refused, "no machine to try riscv64"):
            self.plan()
        self.releases[-1]["assets"] = []
        with self.assertRaisesRegex(winget.Refused, "no Windows installer"):
            self.plan()

    def test_what_the_catalog_has_is_not_sent_twice(self):
        self.catalog = ["0.4.0", "0.5.0"]
        self.assertFalse(self.plan().send)
        self.assertRegex(self.plan("0.4.0").reason, "catalog has 0.4.0")

    def test_an_open_or_merged_pull_request_is_not_repeated(self):
        title = "New version: Shellglow.Shellglow version 0.5.0"
        for found in ([pull(7, title)], [pull(7, title, "closed", "2027-01-01T00:00:00Z")]):
            self.searched = found
            for again in (False, True):
                p = self.plan(again=again)
                self.assertFalse(p.send)
                self.assertIn("https://example.com/7", p.reason)

    def test_only_an_open_one_for_this_version_is_there_to_be_compared(self):
        title = "New version: Shellglow.Shellglow version 0.5.0"
        self.assertFalse(self.plan().open)
        self.searched = [pull(7, title, "closed", "2027-01-01T00:00:00Z")]
        self.assertFalse(self.plan().open)
        self.searched = [pull(7, title)]
        self.assertTrue(self.plan().open)

    def test_half_a_search_is_no_answer(self):
        self.incomplete = True
        with self.assertRaises(winget.Unanswered):
            self.plan()

    def test_again_is_what_the_workflow_was_given(self):
        given = []

        def plan(get, repository, version, again):
            given.append(again)
            return winget.Plan("", "", (), False, "", "")

        with mock.patch.object(winget, "plan", plan), mock.patch.dict(os.environ), redirect_stdout(io.StringIO()):
            for name in ("GITHUB_OUTPUT", "GITHUB_STEP_SUMMARY"):
                os.environ.pop(name, None)
            for value in ("true", "false", ""):
                self.assertEqual(winget.main(["plan", "--version", "0.5.0", f"--again={value}"]), 0)
        self.assertEqual(given, [True, False, False])

    def test_one_the_search_does_not_know_yet_counts(self):
        self.newest = [pull(8, "Update: shellglow.shellglow to 0.5.0")]
        self.assertFalse(self.plan().send)

    def test_a_refused_one_waits_for_a_person(self):
        self.searched = [pull(7, "New version: Shellglow.Shellglow version 0.5.0", "closed")]
        self.assertRegex(self.plan().reason, "closed without merging")
        self.assertTrue(self.plan(again=True).send)

    def test_other_packages_versions_and_removals_do_not_count(self):
        self.searched = [pull(1, "New version: Shellglow.Shellglow version 0.4.0", "closed", "2027-01-01T00:00:00Z"),
                         pull(2, "New version: Shellglow.Shellglow.Beta version 0.5.0"),
                         pull(3, "New version: Shellglow.Shellglow version 0.5.01"),
                         pull(4, "Remove version: Shellglow.Shellglow version 0.5.0")]
        self.assertTrue(self.plan().send)

    def test_a_second_first_submission_waits(self):
        self.catalog = []
        self.searched = [pull(5, "New package: Shellglow.Shellglow version 0.4.0")]
        self.assertRegex(self.plan().reason, "first pull request is still open")

    def test_an_older_one_than_the_catalog_has_is_not_sent(self):
        self.catalog = ["0.5.0"]
        self.assertRegex(self.plan("0.4.0").reason, "newer version: 0.5.0")


class Manifests(Case):
    def setUp(self):
        super().setUp()
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)
        self.write(manifest())
        for name in winget.FILES[1:]:
            (self.folder / name).write_text(f"PackageIdentifier: {winget.IDENTIFIER}\nPackageVersion: 0.5.0\n", encoding="utf-8")

    def write(self, text):
        (self.folder / winget.FILES[0]).write_text(text, encoding="utf-8")

    def verify(self):
        winget.verify(self.get, REPOSITORY, "0.5.0", self.folder)

    def test_the_published_installers_pass(self):
        self.verify()

    def test_another_file_address_version_or_architecture_is_refused(self):
        for old, new in (("A" * 64, "C" * 64), ("/v0.5.0/", "/latest/"), ("https://github.com/example", "https://example.com"),
                         ("PackageVersion: 0.5.0", "PackageVersion: 0.6.0"), ("Architecture: arm64", "Architecture: x64")):
            with self.subTest(new=new), self.assertRaises(winget.Refused):
                self.write(manifest().replace(old, new))
                self.verify()
        self.write(manifest().split("- Architecture: arm64")[0])
        with self.assertRaisesRegex(winget.Refused, "arm64"):
            self.verify()

    def test_a_file_more_or_a_prerelease_is_refused(self):
        self.releases[-1]["prerelease"] = True
        with self.assertRaisesRegex(winget.Refused, "full release"):
            self.verify()
        self.releases[-1]["prerelease"] = False
        (self.folder / "more.yaml").write_text("", encoding="utf-8")
        with self.assertRaisesRegex(winget.Refused, "three files"):
            self.verify()

    def sent(self, text, names=winget.FILES):
        self.newest = [pull(9, "New version: Shellglow.Shellglow version 0.5.0")]
        self.answers[f"repos/{winget.CATALOG}/pulls/9"] = self.newest[0]
        patch = "@@ -0,0 +1,9 @@\n" + "\n".join("+" + line for line in text.splitlines())
        self.answers[f"repos/{winget.CATALOG}/pulls/9/files?per_page=100"] = [
            {"filename": f"{winget.FOLDER}/0.5.0/{n}", "patch": patch} for n in names]
        return winget.confirm(self.get, "0.5.0", self.folder, wait=lambda _: None)

    def test_the_pull_request_holds_what_was_checked(self):
        # wingetcreate writes the manifests again, with its own quotes and a line of its own on top.
        self.assertEqual(self.sent("# Created using wingetcreate\n" + manifest(quote='"')), "https://example.com/9")

    def test_a_pull_request_that_says_something_else_is_refused(self):
        entries = manifest().split("- Architecture")
        entries[1], entries[2] = entries[2], entries[1]
        for text in (manifest().replace("ALLUSERS=1", "ALLUSERS=2"), "- Architecture".join(entries)):
            with self.assertRaisesRegex(winget.Refused, "doesn't say what was checked"):
                self.sent(text)
        # A dependency lost, or on another version.
        needs = "  Dependencies:\n    PackageDependencies:\n    - PackageIdentifier: Some.Runtime\n      MinimumVersion: 14.52.0.0\n"
        text = manifest().replace("  InstallerSwitches:\n", needs + "  InstallerSwitches:\n")
        self.write(text)
        self.assertEqual(self.sent(text), "https://example.com/9")
        for other in (manifest(), text.replace("14.52", "14.0", 1)):
            with self.assertRaisesRegex(winget.Refused, "doesn't say what was checked"):
                self.sent(other)
        with self.assertRaisesRegex(winget.Refused, "other files"):
            self.sent(manifest(), names=(*winget.FILES, "more.yaml"))

    def test_no_pull_request_is_refused(self):
        waited = []
        with self.assertRaisesRegex(winget.Refused, "no open pull request"):
            winget.confirm(self.get, "0.5.0", self.folder, tries=3, wait=waited.append)
        self.assertEqual(len(waited), 2)


class Source(unittest.TestCase):
    """The catalog the check updates from: it finds the package as winget asks for it, and gives all of it."""

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        for name, text in {"version": "DefaultLocale: en-US\n", "defaultLocale": "# note\nPackageName: Shellglow\nPublisher: Some people\nTags:\n- ssh\n- sftp\n",
                           "installer": """UpgradeBehavior: install
InstallModes:
- silent
Installers:
- Architecture: x64
  InstallerUrl: https://example.com/a.msi
  InstallerSwitches:
    Custom: A=2 B=1
  AppsAndFeaturesEntries:
  - ProductCode: '{1}'
    UpgradeCode: '{2}'
  - UpgradeCode: '{3}'
- Architecture: arm64
  AppsAndFeaturesEntries:
  - ProductCode: '{4}'
"""}.items():
            (Path(folder.name) / f"{name}.yaml").write_text(
                f"PackageIdentifier: A.B\nPackageVersion: 1.2.3\n{text}ManifestType: {name}\nManifestVersion: 1.10.0\n", encoding="utf-8")
        self.catalog = winget_source.Catalog([p.read_text(encoding="utf-8") for p in Path(folder.name).glob("*.yaml")])

    def ask(self, field, word, kind="Inclusions", match="Exact"):
        return self.catalog.search({kind: [{"PackageMatchField": field, "RequestMatch": {"KeyWord": word, "MatchType": match}}]})

    def test_the_manifests_are_read_whole(self):
        version = self.catalog.manifest()["Data"]["Versions"][0]
        self.assertEqual(version["DefaultLocale"], {"PackageName": "Shellglow", "Publisher": "Some people", "Tags": ["ssh", "sftp"]})
        self.assertEqual(version["Installers"][0], {
            "UpgradeBehavior": "install", "InstallModes": ["silent"], "Architecture": "x64",
            "InstallerUrl": "https://example.com/a.msi", "InstallerSwitches": {"Custom": "A=2 B=1"},
            "AppsAndFeaturesEntries": [{"ProductCode": "{1}", "UpgradeCode": "{2}"}, {"UpgradeCode": "{3}"}]})
        self.assertEqual(version["Installers"][1]["AppsAndFeaturesEntries"], [{"ProductCode": "{4}"}])

    def test_it_is_found_by_what_is_its_own_only(self):
        for field, word in (("ProductCode", "{4}"), ("UpgradeCode", "{3}"), ("PackageIdentifier", "a.b"),
                            ("NormalizedPackageNameAndPublisher", "shellglow")):
            for kind in ("Inclusions", "Filters"):
                self.assertTrue(self.ask(field, word, kind), (field, kind))
                self.assertFalse(self.ask(field, word + "x", kind), (field, kind))
        self.assertFalse(self.ask("Moniker", ""))
        self.assertTrue(self.ask("PackageName", "glow", match="Substring"))

    def pkgs(self, version="14.52.2.0"):
        """winget-pkgs with a runtime, written as Microsoft's is, that needs another package."""
        folder = f"repos/{winget.CATALOG}/contents/manifests/s/Some/Runtime+/x64"
        name = "Some.Runtime+.x64"
        about = f"# Created with a tool\n\nPackageIdentifier: {name}\nPackageVersion: {version}\n"
        texts = {
            f"{name}.yaml": "DefaultLocale: en-US\nManifestType: version\n",
            f"{name}.installer.yaml": """InstallerType: burn
Scope: machine
InstallerSuccessCodes:
- 3010
ProductCode: '{9}'
AppsAndFeaturesEntries:
- UpgradeCode: '{8}'
Installers:
- Architecture: x64
  InstallerUrl: https://example.com/r.exe
ManifestType: installer
""",
            f"{name}.locale.en-US.yaml": """Publisher: Someone
PackageName: "Runtime (x64)"
Description: |-
  Two lines: one,

  and the other.
Moniker: runtime
ManifestType: defaultLocale
""",
        }
        answers = {f"{folder}/{version}/{file}": {"content": base64.b64encode((about + text).encode()).decode()}
                   for file, text in texts.items()}
        answers[folder] = [{"name": v, "type": "dir"} for v in ("14.9.0.0", version, "x86")] + [{"name": "15.0", "type": "file"}]
        return answers

    def test_what_the_manifests_depend_on_is_there_too(self):
        def refuse(path):
            raise AssertionError(f"asked for {path}")

        self.assertEqual(list(winget_source.with_needs(refuse, self.catalog)), ["a.b"])
        self.catalog.needs = ["Some.Runtime+.x64"]
        runtime = winget_source.with_needs(self.pkgs().get, self.catalog)["some.runtime+.x64"]
        self.assertEqual((runtime.version, runtime.codes), ("14.52.2.0", {"ProductCode": ["{9}"], "UpgradeCode": ["{8}"]}))
        version = runtime.manifest()["Data"]["Versions"][0]
        self.assertEqual(version["DefaultLocale"]["Description"], "Two lines: one,\nand the other.")
        self.assertEqual((version["DefaultLocale"]["PackageName"], version["DefaultLocale"]["Moniker"]), ("Runtime (x64)", "runtime"))
        self.assertEqual((version["Installers"][0]["InstallerSuccessCodes"], version["Installers"][0]["Scope"]), ([3010], "machine"))

    def test_a_dependency_winget_pkgs_does_not_have_is_refused(self):
        self.catalog.needs = ["No.Such"]
        with self.assertRaisesRegex(winget.Refused, "has no No.Such"):
            winget_source.with_needs({}.get, self.catalog)

    def test_dependencies_are_read_from_the_manifests(self):
        text = """PackageIdentifier: A.B
PackageVersion: 1.2.3
Installers:
- Architecture: x64
  Dependencies:
    PackageDependencies:
    - PackageIdentifier: Some.Runtime+.x64
      MinimumVersion: 14.52.0.0
- Architecture: arm64
ManifestType: installer
"""
        catalog = winget_source.Catalog([text, "PackageName: B\nPublisher: P\nManifestType: defaultLocale\n"])
        self.assertEqual(catalog.needs, ["Some.Runtime+.x64"])
        self.assertEqual(catalog.installers[0]["Dependencies"],
                         {"PackageDependencies": [{"PackageIdentifier": "Some.Runtime+.x64", "MinimumVersion": "14.52.0.0"}]})


class Workflow(unittest.TestCase):
    """The token is only where a maintainer let the run through, and only given to wingetcreate."""

    def setUp(self):
        self.text = (ROOT / ".github" / "workflows" / "winget.yml").read_text(encoding="utf-8")
        self.jobs = jobs(self.text)

    def test_only_the_job_that_sends_has_the_token(self):
        for name, block in copy.deepcopy(self.jobs).items():
            with self.subTest(job=name):
                self.assertEqual("submit" == name, any("secrets." in line for line in block))
                self.assertEqual("submit" == name, any(re.match(r"\s+environment:", line) for line in block))
        self.assertIn("    environment: winget", self.jobs["submit"])
        self.assertEqual(self.text.count("secrets."), 1)

    def test_it_sends_only_after_every_check_and_only_from_main(self):
        self.assertEqual(needs(self.jobs["submit"]), {"plan", "manifests", "check"})
        condition = "\n".join(self.jobs["submit"])
        for part in ("needs.plan.outputs.send == 'true'", "github.ref == 'refs/heads/main'",
                     "vars.WINGET_SUBMIT == 'true'", "github.event_name == 'schedule' || inputs.submit"):
            self.assertIn(part, condition)
        self.assertNotRegex(condition, r"always\(|failure\(|cancelled\(")

    def test_both_looks_are_given_again_and_a_second_try_is_compared_too(self):
        self.assertIn('"--again=$AGAIN"', "\n".join(self.jobs["plan"]))
        submit = "\n".join(self.jobs["submit"])
        self.assertIn('"--again=$env:AGAIN"', submit)
        self.assertRegex(submit, r"if: steps\.still\.outputs\.send == 'true' \|\| steps\.still\.outputs\.open == 'true'\n.*\n.*winget\.py confirm")

    def test_nothing_can_write_to_this_repository(self):
        self.assertNotRegex(self.text, r":\s*write\b")
        self.assertNotIn("write-all", self.text)


if __name__ == "__main__":
    unittest.main()
