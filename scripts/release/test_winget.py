# SPDX-License-Identifier: GPL-3.0-only
"""What winget.py answers for made-up releases and pull requests, and how winget.yml guards the token."""
import base64
import copy
import hashlib
import io
import itertools
import os
import random
import re
import shutil
import subprocess
import sys
import tempfile
import unittest
import zipfile
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import winget  # noqa: E402
import winget_source  # noqa: E402
import winget_yaml  # noqa: E402
from test_workflow import ROOT, job_condition, jobs, needs  # noqa: E402

REPOSITORY = "example/app"
SUBMITTER = "example-sender"
FORK = f"{SUBMITTER}/winget-pkgs"
RUNTIME = "14.52.0.0"
# What the steps on Windows run in. Windows always has the older one.
POWERSHELL = shutil.which("pwsh") or shutil.which("powershell")


def release(version, **changes):
    assets = [{"name": f"Shellglow-{version}-{name}", "state": "uploaded", "digest": "sha256:" + digit * 64,
               "browser_download_url": f"https://github.com/{REPOSITORY}/releases/download/v{version}/Shellglow-{version}-{name}"}
              for name, digit in (("x64.msi", "a"), ("arm64.msi", "b"), ("x64-user.msi", "a"), ("windows-x64.zip", "c"))]
    return {"tag_name": f"v{version}", "draft": False, "prerelease": False, "immutable": True, "assets": assets} | changes


def pull(number, version="0.5.0", state="open", merged=None, title=None, files=None, branch="patch-1", who=SUBMITTER):
    """A pull request of the catalog, with `files` as (status, path) when it doesn't just add the three."""
    files = files or [("added", f"{winget.FOLDER}/{version}/{name}") for name in winget.FILES]
    return {"number": number, "title": title or f"New version: Shellglow.Shellglow version {version}", "state": state,
            "html_url": f"https://example.com/{number}", "merged_at": merged, "user": {"login": who},
            "base": {"ref": "master", "repo": {"full_name": winget.CATALOG, "default_branch": "master"}},
            "head": {"ref": branch, "sha": "c0ffee", "repo": {"full_name": f"{who}/winget-pkgs"}},
            "files": [{"status": s, "filename": f, "sha": f"blob-{n}"} for n, (s, f) in enumerate(files)]}


def manifest(version="0.5.0", quote="'"):
    """An installer manifest as make.ps1 writes it: three entries for each processor, in this order."""
    text = f"PackageIdentifier: {winget.IDENTIFIER}\nPackageVersion: {version}\nInstallModes:\n- silent\nUpgradeBehavior: install\nInstallers:\n"
    for arch, digit in (("x64", "A"), ("arm64", "B")):
        for kind, scope, custom in (("wix", "user", "ALLUSERS=2"), ("msi", "", "ALLUSERS=2"), ("wix", "machine", "ALLUSERS=1")):
            text += f"- Architecture: {arch}\n  InstallerType: {kind}\n" + (f"  Scope: {scope}\n" if scope else "") + f"""\
  InstallerUrl: https://github.com/example/app/releases/download/v{version}/Shellglow-{version}-{arch}.msi
  InstallerSha256: {digit * 64}
  InstallerSwitches:
    Custom: {custom}
  ProductCode: {quote}{{{digit}}}{quote}
  AppsAndFeaturesEntries:
  - ProductCode: {quote}{{{digit}}}{quote}
    UpgradeCode: {quote}{{1}}{quote}
  - UpgradeCode: {quote}{{2}}{quote}
  Dependencies:
    PackageDependencies:
    - PackageIdentifier: Microsoft.VCRedist.2015+.{arch}
      MinimumVersion: {RUNTIME}
"""
    return text + "ManifestType: installer\nManifestVersion: 1.10.0\n"


def the_three(version="0.5.0"):
    about = f"PackageIdentifier: {winget.IDENTIFIER}\nPackageVersion: {version}\n"
    return dict(zip(winget.FILES, (
        manifest(version),
        about + "PackageLocale: en-US\nPublisher: Some people\nPackageName: Shellglow\nTags:\n- ssh\n- sftp\nManifestType: defaultLocale\nManifestVersion: 1.10.0\n",
        about + "DefaultLocale: en-US\nManifestType: version\nManifestVersion: 1.10.0\n")))


class Case(unittest.TestCase):
    def setUp(self):
        self.releases = [release("0.3.1"), release("0.4.0"), release("0.5.0")]
        self.catalog = ["0.4.0"]
        # What a search finds, others that are open, and those from branches of the fork.
        self.searched, self.others, self.ours, self.incomplete = [], [], [], False
        self.answers, self.unlisted, self.most = {}, 0, 100
        # Nothing is waited for.
        for patched in mock.patch.object(winget.time, "sleep"),:
            patched.start()
            self.addCleanup(patched.stop)
        # What the package's folder has at the commit of a pull request, and how the folder is written.
        self.heads, self.folder_there, self.cut = {}, winget.FOLDER, None

    def get(self, path, query="", order="", first="", after="0"):
        asked = first
        if path in self.answers:
            return self.answers[path]
        every = {p["number"]: p for p in (*self.searched, *self.others, *self.ours)}
        catalog = f"repos/{winget.CATALOG}"
        whole, _, page = path.partition("&page=" if "&page=" in path else "\0")
        first = 100 * (int(page or 1) - 1)
        if whole == f"repos/{REPOSITORY}/releases?per_page=100":
            return self.releases[first:first + 100]
        if path.startswith(f"repos/{REPOSITORY}/releases/tags/"):
            return next((r for r in self.releases if path.endswith("/" + r["tag_name"])), None)
        if path == catalog:
            return {"full_name": winget.CATALOG, "default_branch": "master"}
        if m := re.fullmatch(rf"{catalog}/git/trees/(master|head-(\d+))((?::[^:]+)*)", path):
            return self.tree(m[1], self.heads.get(int(m[2])) if m[2] else self.catalog, m[3].split(":")[1:])
        if path.startswith("search/issues?q="):
            # A search says less than the list does.
            items = [{k: p[k] for k in ("number", "title", "state", "html_url")} | {"pull_request": {"merged_at": p["merged_at"]}}
                     for p in self.searched]
            return {"items": items[first:first + 100], "incomplete_results": self.incomplete, "total_count": len(items)}
        if m := re.fullmatch(rf"{catalog}/git/ref/pull/(\d+)/head", path):
            return {"object": {"sha": f"head-{m[1]}"}} if int(m[1]) in self.heads else None
        if path == "graphql":
            self.assertEqual(query, winget.OPEN)
            listed = sorted((p for p in every.values() if p["state"] == "open"), key=lambda p: -p["number"])
            if int(asked) > self.most:
                raise winget.Unanswered("HTTP 502")
            end = int(after) + int(asked)
            some = listed[int(after):end]
            kinds = {"added": "ADDED", "modified": "MODIFIED", "removed": "DELETED"}
            return {"data": {"repository": {"pullRequests": {
                "totalCount": len(listed) + self.unlisted, "pageInfo": {"hasNextPage": end < len(listed), "endCursor": str(end)},
                "nodes": [{"number": p["number"], "url": p["html_url"], "updatedAt": "2020-01-01T00:00:00Z", "files": {
                    "totalCount": p.get("changed_files", len(p["files"])),
                    "nodes": [{"path": f["filename"], "changeType": kinds[f["status"]]} for f in p["files"][:10]]}} for p in some]}}}}
        if m := re.fullmatch(rf"repos/{FORK}/git/matching-refs/heads/(.+)", path):
            return [{"ref": f"refs/heads/{ref}"} for ref in sorted({p["head"]["ref"] for p in self.ours}) if ref.startswith(m[1])]
        if path.startswith(f"{catalog}/pulls?state=all&head="):
            head, _, size = whole.split("head=")[1].partition("&per_page=")
            matching = [p for p in self.ours if winget.quote(f"{SUBMITTER}:{p['head']['ref']}") == head]
            return matching[first:first + int(size or 30)]
        if m := re.fullmatch(rf"{catalog}/pulls/(\d+)(/files\?per_page=100)?", whole):
            one = every[int(m[1])]
            return one["files"][first:first + 100] if m[2] else {"changed_files": len(one["files"])} | one
        if whole == f"{catalog}/issues/events?per_page=100":
            return [{"id": 1, "event": "labeled", "created_at": "2020-01-01T00:00:00Z", "issue": None}]
        raise AssertionError(f"asked for {path}")

    def tree(self, commit, versions, way):
        """A folder of the catalog as GitHub gives it: what is right in it, here named by the way to it."""
        if versions is None:
            return None
        parts = self.folder_there.split("/") if versions else ["manifests", "s"]
        self.assertEqual(way, parts[:len(way)])
        inside = [parts[len(way)]] if len(way) < len(parts) else versions if versions else []
        return {"truncated": len(way) == self.cut, "tree": [{"path": "README.md", "type": "blob", "sha": ""}, *(
            {"path": name, "type": "tree", "sha": ":".join([commit, *way, name])} for name in (*inside, "other"))]}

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

    def test_every_processor_has_an_installer_and_a_machine(self):
        whole = self.releases[-1]["assets"]
        self.releases[-1]["assets"] = [a for a in whole if "arm64" not in a["name"]]
        with self.assertRaisesRegex(winget.Refused, "no Windows installer for arm64"):
            self.plan()
        self.releases[-1]["assets"][0]["name"] = "Shellglow-0.5.0-riscv64.msi"
        with self.assertRaisesRegex(winget.Refused, "no machine to try riscv64"):
            self.plan()
        self.releases[-1]["assets"] = []
        with self.assertRaisesRegex(winget.Refused, "no Windows installer"):
            self.plan()

    def test_an_installer_without_its_hash_or_not_all_there_is_refused(self):
        for changes in ({"digest": None}, {"digest": ""}, {"digest": "sha512:" + "b" * 64}, {"digest": "sha256:" + "b" * 63},
                        {"state": "starter"}, {"state": None}):
            self.releases[-1] = release("0.5.0")
            self.releases[-1]["assets"][1] |= changes
            with self.subTest(changes), self.assertRaisesRegex(winget.Refused, "0.5.0-arm64.msi has no SHA-256 on GitHub, or isn't complete"):
                self.plan()
        for key in "digest", "state":
            self.releases[-1] = release("0.5.0")
            del self.releases[-1]["assets"][1][key]
            with self.subTest(missing=key), self.assertRaisesRegex(winget.Refused, "0.5.0-arm64.msi has no SHA-256"):
                self.plan()
        # A file winget doesn't get may lack it.
        self.releases[-1] = release("0.5.0")
        self.releases[-1]["assets"][3] |= {"digest": None}
        self.assertTrue(self.plan().send)

    def test_what_the_catalog_has_is_not_sent_twice(self):
        self.catalog = ["0.4.0", "0.5.0"]
        self.assertFalse(self.plan().send)
        self.assertRegex(self.plan("0.4.0").reason, "catalog has 0.4.0")

    def test_an_open_or_merged_pull_request_is_not_repeated(self):
        for found, number in (pull(7), 7), (pull(7, state="closed", merged="2027-01-01T00:00:00Z"), 0):
            self.searched = [found]
            for again in (False, True):
                answer = self.plan(again=again)
                self.assertEqual((answer.send, answer.pull), (False, number))

    def test_it_is_found_whatever_it_is_called(self):
        for title in "Update: Shellglow.Shellglow to v0.5.0", "Update Shellglow", "New things":
            self.searched = [pull(7, title=title)]
            self.assertEqual((self.plan().send, self.plan().pull), (False, 7), title)

    def test_every_page_of_a_search_counts(self):
        others = [pull(n, files=[("added", "manifests/o/Other/App/1.0/Other.App.yaml")]) for n in range(100, 330)]
        self.searched = [*others, pull(7)]
        self.assertEqual(self.plan().pull, 7)

    def test_a_change_in_the_search_total_can_hide_a_closed_submission(self):
        older = [pull(n, version="0.4.0", state="closed") for n in range(1, 103)]
        first = older[:100]
        closed = pull(103, state="closed")
        self.searched = [*first, closed]
        self.assertRegex(self.plan().reason, "closed without merging")
        self.assertTrue(self.plan(again=True).send)

        # One result drops out, moving the closed submission onto the page already read.
        # Even if two new results appear at the end, the distinct numbers add up to the new total.
        for extra in ([], older[100:]):
            self.searched = [*first, closed]
            self.others = first[:1]  # Still available by number even after it leaves the search.

            def get(path, **fields):
                if path.startswith("search/issues") and path.endswith("&page=2"):
                    self.searched = [*first[1:], closed, *extra]
                return self.get(path, **fields)

            with self.subTest(total=100 + len(extra)), self.assertRaises(winget.Unanswered):
                winget.plan(get, REPOSITORY)

    def test_one_that_comes_on_top_between_two_pages_of_the_search_is_not_passed_over(self):
        # The hundredth is then on the second page too, and the different ones are as many as were counted at first.
        older = [pull(n, version="0.4.0", state="closed") for n in range(1, 102)]
        self.searched, self.others = older, older

        def get(path, **fields):
            if path.startswith("search/issues") and path.endswith("&page=2"):
                self.searched = [pull(103, state="closed"), *older]
            return self.get(path, **fields)

        with self.assertRaisesRegex(winget.Unanswered, "changed from 101 to 102"):
            winget.plan(get, REPOSITORY)

    def test_one_that_leaves_the_search_as_another_comes_hides_none(self):
        older = [pull(n, version="0.4.0", state="closed") for n in range(1, 101)]
        closed, new = pull(101, state="closed"), pull(102, version="0.4.0", state="closed")
        self.others = [*older, closed, new]
        asked = []

        def get(path, **fields):
            if path.startswith("search/issues"):
                asked.append(path)
                # Between the two pages, once: the closed one moves to the page that was read already.
                self.searched = [*older, closed] if len(asked) == 1 else [*older[1:], closed, new]
            return self.get(path, **fields)

        with self.assertRaisesRegex(winget.Unanswered, "gave others"):
            winget.plan(get, REPOSITORY)
        # The next run finds it.
        self.assertRegex(winget.plan(get, REPOSITORY).reason, "closed without merging")

    def test_one_that_no_search_finds_counts(self):
        others = [pull(n, files=[("added", "manifests/o/Other/App/1.0/Other.App.yaml")]) for n in range(100, 330)]
        unnamed = pull(7, title="New things", branch="patch-1", who="someone-else")
        # Whether it is the newest or the oldest of them.
        for listed in ([unnamed, *others], [*others, unnamed]):
            self.others = listed
            answer = self.plan(submitter=SUBMITTER)
            self.assertEqual((answer.send, answer.pull), (False, 7))
        # Its files after a lot of others.
        self.others = [unnamed | {"files": [{"status": "added", "filename": f"manifests/o/{n}", "sha": ""} for n in range(150)] + unnamed["files"]}]
        self.assertEqual(self.plan().pull, 7)
        self.others = [pull(7, version="0.4.0", title="New things")]
        self.catalog = []
        self.assertRegex(self.plan().reason, "first pull request is still open")

    def test_the_list_of_open_ones_has_to_be_whole(self):
        self.others = [pull(n, files=[("added", "manifests/o/Other/App/1.0/Other.App.yaml")]) for n in range(100, 150)]
        self.assertTrue(self.plan().send)
        for missing in 1, 10, -1:
            self.unlisted = missing
            with self.subTest(missing), self.assertRaisesRegex(winget.Unanswered, "counted 5[1-9]|counted 60|counted 49|only 50 of"):
                self.plan()

    def test_a_list_of_files_cut_short_is_not_believed(self):
        other = [{"status": "added", "filename": f"manifests/o/{n}", "sha": ""} for n in range(10)]
        cut = pull(7, title="New things") | {"files": other, "changed_files": 13}
        for where in "searched", "others":
            self.searched, self.others = [], []
            setattr(self, where, [cut])
            self.heads = {7: ["0.5.0"]}
            with self.subTest(where):
                self.assertEqual((self.plan().send, self.plan().pull), (False, 7))
                self.heads = {7: []}
                self.assertTrue(self.plan().send)
                self.heads = {}
                with self.assertRaises(winget.Unanswered):
                    self.plan()

    def test_the_files_listed_and_those_counted_are_the_same(self):
        # GraphQL counts 13, the other list has ten and says that is all.
        self.others = [pull(7, title="New things", files=[("added", f"manifests/o/{n}") for n in range(10)])]
        self.heads = {7: ["0.5.0"]}
        real = self.get

        def get(path, **fields):
            answer = real(path, **fields)
            if path == "graphql":
                for node in answer["data"]["repository"]["pullRequests"]["nodes"]:
                    node["files"]["totalCount"] = 13
            return answer

        self.assertEqual(winget.plan(get, REPOSITORY).pull, 7)

    def test_a_search_that_gives_fewer_than_it_counts_is_no_answer(self):
        self.searched = [pull(3, version="0.4.0")]
        real = self.get
        with self.assertRaisesRegex(winget.Unanswered, "gave 1 of 2"):
            winget.plan(lambda path, **f: real(path, **f) | {"total_count": 2} if path.startswith("search/") else real(path, **f), REPOSITORY)

    def test_a_search_that_gives_more_than_it_counts_is_no_answer(self):
        self.searched = [pull(7, version="0.4.0", state="closed")]
        found = winget.pull_requests(self.get, "0.5.0", "")
        self.assertEqual([p["number"] for p in found], [7])

        def get(path, **fields):
            # An inconsistent search must stop the lookup before it asks the fork.
            self.assertTrue(path.startswith("search/issues"), path)
            return self.get(path, **fields) | {"total_count": 0}

        for submitter in ("", SUBMITTER):
            with self.subTest(submitter), self.assertRaisesRegex(winget.Unanswered, "gave 1 of 0"):
                winget.pull_requests(get, "0.5.0", submitter)

    def test_a_page_github_gives_up_on_is_asked_for_in_parts(self):
        self.others = [pull(n, files=[("added", "manifests/o/Other/App/1.0/Other.App.yaml")]) for n in range(100, 150)] + [pull(7, title="New")]
        self.most = 12
        self.assertEqual(self.plan().pull, 7)
        self.most = 0
        with self.assertRaisesRegex(winget.Unanswered, "502"):
            self.plan()

    def test_one_whose_files_github_cannot_list_is_looked_at_itself(self):
        self.others = [pull(7, title="New things") | {"files": []}]
        self.heads = {7: ["0.4.0", "0.5.0"]}
        self.assertEqual(self.plan().pull, 7)
        # One that isn't about this package doesn't hold ours back.
        for has in [], ["0.4.0"]:
            self.heads = {7: has}
            self.assertTrue(self.plan().send)

    def test_ours_is_found_by_its_branch(self):
        self.ours = [pull(8, state="closed", branch="Shellglow.Shellglow-0.5.0-0a1b")]
        self.assertRegex(self.plan(submitter=SUBMITTER).reason, "closed without merging")
        self.ours = [pull(8, version="0.5.0.1", branch="Shellglow.Shellglow-0.5.0.1-0a1b")]
        self.assertTrue(self.plan(submitter=SUBMITTER).send)

    def test_a_closed_submission_on_a_later_fork_page_counts(self):
        branch = "Shellglow.Shellglow-0.5.0-0a1b"
        self.ours = [pull(n, state="closed", branch=branch, version="0.4.0") for n in range(1, 101)]
        self.ours.append(pull(101, state="closed", branch=branch))
        self.assertRegex(self.plan(submitter=SUBMITTER).reason, "closed without merging")
        self.assertTrue(self.plan(submitter=SUBMITTER, again=True).send)
        path = f"repos/{winget.CATALOG}/pulls?state=all&head={winget.quote(f'{SUBMITTER}:{branch}')}&per_page=100&page=2"
        for bad in (None, self.ours[:1]):
            self.answers[path] = bad
            with self.assertRaises(winget.Unanswered):
                self.plan(submitter=SUBMITTER)

    def test_a_list_from_one_branch_that_reaches_the_limit_is_no_answer(self):
        # A full last page may have another after it. One fewer, and the list has ended.
        for count in 9_999, 10_000:
            def get(path, count=count, **fields):
                if path.startswith("search/issues"):
                    return {"items": [], "incomplete_results": False, "total_count": 0}
                if "/git/matching-refs/" in path:
                    return [{"ref": "refs/heads/Shellglow.Shellglow-0.5.0-0a1b"}]
                page = int(re.search(r"&per_page=100&page=(\d+)$", path)[1])
                return [{"number": n} for n in range(100 * page - 99, min(100 * page, count) + 1)]

            with self.subTest(count):
                if count < 10_000:
                    self.assertEqual(len(winget.pull_requests(get, "0.5.0", SUBMITTER)), count)
                else:
                    with self.assertRaisesRegex(winget.Unanswered, "incomplete"):
                        winget.pull_requests(get, "0.5.0", SUBMITTER)

    def test_again_needs_a_closed_unmerged_pull_request(self):
        self.searched = [pull(7, state="closed")]
        path = f"repos/{winget.CATALOG}/pulls/7"
        detail = self.get(path)
        real = self.get

        def get(path, **fields):
            answer = real(path, **fields)
            if path.startswith("search/issues"):
                del answer["items"][0]["pull_request"]
            return answer

        self.answers[path] = detail | {"merged_at": "2027-01-01T00:00:00Z"}
        self.assertFalse(winget.plan(get, REPOSITORY, again=True).send)
        for changes in ({"state": "open"}, {"number": 8}, {"merged_at": ""}, {"merged": True}, {}):
            self.answers[path] = detail | changes
            if not changes:
                del self.answers[path]["merged_at"]
            with self.subTest(changes), self.assertRaises(winget.Unanswered):
                winget.plan(get, REPOSITORY, again=True)
        # Even an explicit null in search cannot override missing evidence on the pull request itself.
        self.answers[path] = {k: v for k, v in detail.items() if k != "merged_at"}
        with self.assertRaises(winget.Unanswered):
            self.plan(again=True)
        self.answers[path] = detail
        self.assertTrue(winget.plan(get, REPOSITORY, again=True).send)

    def test_the_folder_counts_in_capitals_and_small_letters(self):
        # Windows takes them for one folder, and so does winget-pkgs.
        for folder in winget.FOLDER.lower(), winget.FOLDER.upper():
            files = [("added", f"{folder}/0.5.0/{name}") for name in winget.FILES]
            for where in "searched", "others":
                self.searched, self.others = [], []
                setattr(self, where, [pull(7, files=files)])
                with self.subTest(folder, where=where):
                    self.assertEqual(self.plan().pull, 7)

    def test_the_folder_is_found_however_it_is_written_there(self):
        for folder in winget.FOLDER, winget.FOLDER.lower(), winget.FOLDER.upper():
            self.folder_there = folder
            with self.subTest(folder, where="catalog"):
                self.catalog, self.others = ["0.4.0", "0.5.0"], []
                self.assertRegex(self.plan().reason, "catalog has 0.5.0")
            # One whose files GitHub can't list.
            with self.subTest(folder, where="pull request"):
                self.catalog, self.others, self.heads = ["0.4.0"], [pull(7, title="New things") | {"files": []}], {7: ["0.5.0"]}
                self.assertEqual((self.plan().send, self.plan().pull), (False, 7))

    def test_folders_in_both_spellings_count_together(self):
        root = f"repos/{winget.CATALOG}/git/trees/"
        def tree(**inside):
            return {"truncated": False, "tree": [{"path": k.lstrip("v").replace("_", "."), "type": "tree", "sha": v} for k, v in inside.items()]}
        self.answers |= {root + "master": tree(manifests="m"), root + "m": tree(s="s"), root + "s": tree(Shellglow="A", shellglow="b"),
                         root + "A": tree(Shellglow="A1"), root + "b": tree(shellglow="b1"), root + "A1": tree(v0_4_0="x"), root + "b1": tree(v0_5_0="y")}
        self.assertEqual(winget.versions_at(self.get, "master"), {"0.4.0", "0.5.0"})
        self.assertRegex(self.plan().reason, "catalog has 0.5.0")

    def test_a_folder_that_is_not_listed_whole_is_no_answer(self):
        for self.cut in range(5):
            with self.subTest(self.cut), self.assertRaisesRegex(winget.Unanswered, "more in it than GitHub lists"):
                self.plan()

    def test_two_open_ones_are_for_a_person(self):
        self.searched = [pull(7), pull(8, who="someone-else")]
        with self.assertRaisesRegex(winget.Refused, "more than one"):
            self.plan()

    def test_named_and_unnamed_open_ones_are_both_found(self):
        self.searched = [pull(7)]
        self.others = [pull(8, title="New things")]
        with self.assertRaisesRegex(winget.Refused, "more than one"):
            self.plan()
        # Same PR appearing in both named search and full open scan is not a duplicate.
        self.others = [pull(7)]
        same = self.plan()
        self.assertFalse(same.send)
        self.assertEqual(same.pull, 7)

    def test_no_answer_is_not_an_empty_one(self):
        with self.subTest("half a search"), self.assertRaises(winget.Unanswered):
            self.incomplete = True
            self.plan()
        self.incomplete = False
        real = self.get
        catalog = f"repos/{winget.CATALOG}"
        for asked in ("search/issues", "graphql", f"repos/{FORK}/git/matching-refs", f"repos/{REPOSITORY}/releases?",
                      f"{catalog}/git/trees/master", f"{catalog}/git/trees/master:manifests:s"):
            def get(path, asked=asked, **fields):
                return None if path.startswith(asked) else real(path, **fields)
            with self.subTest(asked), self.assertRaises(winget.Unanswered):
                winget.plan(get, REPOSITORY, submitter=SUBMITTER)
        # A version that isn't in the catalog and a catalog that can't be read look the same, unless one asks.
        self.catalog, self.answers = [], {catalog: None}
        with self.subTest("no catalog"), self.assertRaises(winget.Unanswered):
            self.plan()
        self.catalog, self.answers = ["0.4.0"], {}
        # No files, and no commit to look at instead.
        self.searched = [pull(7) | {"files": []}]
        with self.subTest("no files yet"), self.assertRaises(winget.Unanswered):
            self.plan()

    def test_a_refused_one_waits_for_a_person(self):
        self.searched = [pull(7, state="closed")]
        self.assertRegex(self.plan().reason, "closed without merging")
        self.assertTrue(self.plan(again=True).send)

    def test_a_closed_named_one_does_not_mask_an_open_unnamed_one(self):
        self.searched = [pull(7, state="closed")]
        self.others = [pull(8, title="New things")]
        answer = self.plan()
        self.assertFalse(answer.send)
        self.assertEqual(answer.pull, 8)
        self.assertRegex(answer.reason, "is open")
        # With again=True, the unnamed open PR still blocks duplicate submission and triggers confirm.
        retry = self.plan(again=True)
        self.assertFalse(retry.send)
        self.assertEqual(retry.pull, 8)
        # Without an unnamed open PR, the closed-unmerged refusal still holds.
        self.others = []
        closed = self.plan()
        self.assertFalse(closed.send)
        self.assertEqual(closed.pull, 0)
        self.assertRegex(closed.reason, "closed without merging")

    def test_other_packages_versions_and_removals_do_not_count(self):
        self.searched = [pull(1, files=[("added", "manifests/s/Shellglow/Other/0.5.0/Shellglow.Other.yaml")]),
                         pull(2, version="0.4.0"), pull(3, version="0.5.0.1"),
                         pull(4, files=[("removed", f"{winget.FOLDER}/0.5.0/{n}") for n in winget.FILES])]
        self.assertTrue(self.plan().send)

    def test_a_second_first_submission_waits(self):
        self.catalog, self.searched = [], [pull(7, version="0.4.0")]
        self.assertRegex(self.plan().reason, "first pull request is still open")
        # An unnamed open PR for the requested version must not be masked by a named open PR for another version.
        self.others = [pull(8, title="New things")]
        answer = self.plan()
        self.assertFalse(answer.send)
        self.assertEqual(answer.pull, 8)
        self.assertRegex(answer.reason, "is open")

    def test_an_older_one_than_the_catalog_has_is_not_sent(self):
        self.catalog = ["0.5.0"]
        self.assertRegex(self.plan("0.4.0").reason, "newer version: 0.5.0")

    def test_one_that_is_not_the_newest_release_any_more_is_not_sent(self):
        # Its approval came after the next release. That one is sent instead, by a run of its own.
        for self.catalog in ["0.3.9"], []:
            self.releases = [release("0.4.0"), release("0.5.0")]
            self.assertTrue(self.plan("0.5.0").send)
            self.releases.append(release("0.10.0"))
            said = self.plan("0.5.0")
            self.assertEqual((said.send, said.version), (False, "0.5.0"))
            self.assertIn("0.10.0 is out", said.reason)
            self.assertFalse(self.plan("0.5.0", again=True).send)
        # What isn't out as a full release doesn't count.
        self.releases[-1] |= {"draft": True}
        self.assertTrue(self.plan("0.5.0").send)
        # One that was sent before is still found, to be compared.
        self.releases[-1] |= {"draft": False}
        self.searched = [pull(7)]
        said = self.plan("0.5.0")
        self.assertEqual((said.send, said.pull), (False, 7))

    def test_a_release_that_is_gone_when_it_is_asked_for_again_is_not_sent(self):
        # Made a draft or a pre-release while the list was read, or left out of an answer that has nothing in it.
        was, get = self.releases, self.get
        for what, left in (("a draft", [*was[:-1], was[-1] | {"draft": True}]), ("a pre-release", [*was[:-1], was[-1] | {"prerelease": True}]),
                           ("deleted", was[:-1]), ("an empty list", [])):
            def later(path, left=left, **fields):
                if path.startswith("search/"):
                    self.releases = left
                return get(path, **fields)

            self.releases = was
            with self.subTest(what):
                said = winget.plan(later, REPOSITORY)
                self.assertEqual((said.send, said.version), (False, "0.5.0"))
                self.assertIn("doesn't list 0.5.0", said.reason)

    def test_a_release_that_comes_out_while_the_list_is_read_counts(self):
        # Reading it takes up to twenty minutes, and this answer is the last before it is sent.
        asked, get = [], self.get

        def later(path, **fields):
            if path.startswith("search/"):
                self.releases.append(release("0.6.0"))
            asked.append(path)
            return get(path, **fields)

        said = winget.plan(later, REPOSITORY)
        self.assertEqual((said.send, said.version), (False, "0.5.0"))
        self.assertIn("0.6.0 is out", said.reason)
        self.assertIn(f"repos/{REPOSITORY}/releases?", asked[-1])

    def test_again_is_what_the_workflow_was_given(self):
        given = []

        def plan(get, repository, version, again, submitter):
            given.append(again)
            return winget.Plan("", "", (), False, "", "")

        with mock.patch.object(winget, "plan", plan), mock.patch.dict(os.environ), redirect_stdout(io.StringIO()):
            for name in ("GITHUB_OUTPUT", "GITHUB_STEP_SUMMARY"):
                os.environ.pop(name, None)
            for value in ("true", "false", ""):
                self.assertEqual(winget.main(["plan", "--version", "0.5.0", f"--again={value}"]), 0)
        self.assertEqual(given, [True, False, False])


class World:
    """winget-pkgs with a clock: each question takes a second, and pull requests change between any two of them.
    `history` is (second, number, change), a change being open, close, reopen or the files it has from then on."""

    OTHER, OURS = [("ADDED", "manifests/o/Other/App/1.0/Other.App.yaml")], [("ADDED", f"{winget.FOLDER}/0.5.0/{winget.FILES[0]}")]

    def __init__(self, before, history=()):
        self.second = 1000
        self.pulls = {n: {"open": True, "files": files, "updated": n} for n, files in before.items()}
        self.history, self.events, self.asked, self.truth = sorted(history, key=lambda change: change[0]), [], [], None
        # Puts a fault into an answer of GraphQL: (which look, which page of it, answer).
        self.fault = lambda order, page, answer: None

    def now(self):
        return float(self.second)

    def sleep(self, seconds):
        self.second += int(seconds)

    def go_on(self):
        self.second += 1
        while self.history and self.history[0][0] <= self.second:
            second, n, change = self.history.pop(0)
            if change == "open":
                self.pulls[n] = {"open": True, "files": self.OTHER}
            elif change in ("close", "reopen"):
                self.pulls[n]["open"] = change == "reopen"
                self.events.append({"id": len(self.events), "event": {"close": "closed", "reopen": "reopened"}[change],
                                    "created_at": winget.stamp(second), "issue": {"number": n, "pull_request": {}}})
            else:
                self.pulls[n]["files"] = change
            self.pulls[n]["updated"] = second

    def get(self, path, query="", order="", first="0", after=""):
        self.go_on()
        if path == "graphql":
            def place(n):
                return (self.pulls[n]["updated"], n) if order == "UPDATED_AT" else (n, n)

            if not after:
                self.asked.append([order, 0])
                # Those open at the last look are the ones that count.
                self.truth = {n for n, p in self.pulls.items() if p["open"] and p["files"] == self.OURS}
            self.asked[-1][1] += 1
            if self.asked[-1][1] > 200:
                raise AssertionError("it never ends")
            still = sorted((n for n, p in self.pulls.items() if p["open"]), key=place, reverse=True)
            rest = [n for n in still if not after or place(n) < tuple(map(int, after.split()))]
            some = rest[:int(first)]
            answer = {"totalCount": len(still), "pageInfo": {
                "hasNextPage": len(rest) > len(some), "endCursor": " ".join(map(str, place(some[-1]))) if some else None}, "nodes": [
                {"number": n, "url": "", "updatedAt": winget.stamp(self.pulls[n]["updated"]), "files": {
                    "totalCount": len(self.pulls[n]["files"]),
                    "nodes": [{"changeType": c, "path": f} for c, f in self.pulls[n]["files"]]}} for n in some]}
            self.fault(order, self.asked[-1][1], answer)
            return {"data": {"repository": {"pullRequests": answer}}}
        if m := re.search(r"/issues/events\?per_page=100&page=(\d+)$", path):
            old = {"id": -1, "event": "labeled", "created_at": winget.stamp(0), "issue": None}
            return [*self.events[::-1], old][100 * int(m[1]) - 100:100 * int(m[1])]
        n = int(re.search(r"/pulls/(\d+)", path)[1])
        files = [{"status": c.lower(), "filename": f} for c, f in self.pulls[n]["files"]]
        return files if "/files" in path else {"changed_files": len(files)}

    def look(self, page=3):
        """The numbers of the pull requests found."""
        with (mock.patch.object(winget, "PAGE", page), mock.patch.object(winget, "now", self.now),
              mock.patch.object(winget.time, "sleep", self.sleep)):
            return {pull["number"] for pull, _ in winget.every_open_one(self.get)}


class Meanwhile(unittest.TestCase):
    """What happens to the catalog's pull requests while all of them are read."""

    BEFORE = {n: World.OTHER for n in range(10, 30)}

    def test_changes_are_followed(self):
        ours = World.OURS
        for what, history, found in (
            ("nothing", [], set()),
            ("opened", [(1003, 30, "open"), (1003, 30, ours)], {30}),
            ("closed before its page", [(1003, 11, "close")], set()),
            ("closed after its page", [(1005, 28, "close")], set()),
            ("one closed, one opened", [(1003, 11, "close"), (1003, 30, "open")], set()),
            ("closed and reopened with other files", [(1004, 28, "close"), (1005, 28, ours), (1006, 28, "reopen")], {28}),
            ("other files, never closed", [(1005, 28, ours)], {28}),
            ("other files, and changed again during the last look", [(1005, 28, ours), (1010, 28, ours)], {28}),
            ("ours no longer", [(1003, 11, ours), (1006, 11, World.OTHER)], set()),
            ("opened and closed", [(1002, 30, "open"), (1004, 30, "close")], set()),
        ):
            with self.subTest(what):
                self.assertEqual(World(self.BEFORE, history).look(), found)
        # One that was closed at the start, and is reopened before or after its page.
        for second in 1003, 1007:
            world = World(self.BEFORE | {15: ours, 27: ours}, [(second, 15, "reopen"), (second, 27, "reopen")])
            world.pulls[15]["open"] = world.pulls[27]["open"] = False
            self.assertEqual(world.look(), {15, 27})

    def test_one_merged_meanwhile_is_not_passed_over(self):
        for number, second in (11, 1003), (28, 1006):
            with self.subTest(number), self.assertRaisesRegex(winget.Unanswered, f"{number} is about .* closed or merged"):
                World(self.BEFORE, [(second - 1, number, World.OURS), (second, number, "close")]).look()

    def test_an_answer_that_leaves_something_out_is_no_answer(self):
        def without(number, order):
            def fault(asked, page, answer):
                if asked == order:
                    answer["nodes"] = [n for n in answer["nodes"] if n["number"] != number]
            return fault

        def empty_end(order):
            def fault(asked, page, answer):
                if asked == order and (not answer["pageInfo"]["hasNextPage"] or asked == "UPDATED_AT"):
                    answer["nodes"], answer["pageInfo"]["hasNextPage"] = [], False
            return fault

        def ends_early(order):
            def fault(asked, page, answer):
                if asked == order:
                    answer["pageInfo"]["hasNextPage"] = False
                    for node in answer["nodes"]:
                        node["updatedAt"] = winget.stamp(5000)
            return fault

        opened = [(1003, 30, "open"), (1003, 30, World.OURS)]
        for what, fault, history in (
            ("an old one", without(10, "CREATED_AT"), []), ("the new one", without(30, "UPDATED_AT"), opened),
            ("the end of the first list", empty_end("CREATED_AT"), []), ("all of the last look", empty_end("UPDATED_AT"), opened),
            ("the rest of the first list", ends_early("CREATED_AT"), []), ("the rest of the last look", ends_early("UPDATED_AT"), []),
        ):
            for page in 3, 50:
                world = World(self.BEFORE, history)
                world.fault = fault
                # On one page nothing more follows, the last look has all of them again, and it is over before 30 is opened.
                if page == 50 and not what.startswith("all"):
                    continue
                with self.subTest(what, page=page), self.assertRaises(winget.Unanswered):
                    world.look(page)

    def test_what_was_listed_before_does_not_stand_for_a_list_that_is_short(self):
        # All changed just now, so the last look is several pages, and is begun again. Then one that was read already
        # gets our files and is on top, and the new list leaves it out: alone, with all others, or for one twice.
        def nothing(nodes, more):
            return [], False

        def the_rest_of_the_page(nodes, more):
            return nodes[1:], False

        def the_rest_and_more(nodes, more):
            return nodes[1:], more

        def one_twice(nodes, more):
            return [*nodes[1:], nodes[-1]], more

        def too_early(nodes, more):
            return nodes, False

        for size, page in ((20, 3), (123, 50), (100, 50)):
            for short, once in itertools.product((nothing, the_rest_of_the_page, the_rest_and_more, one_twice, too_early, None), (True, False)):
                world, begun = World({n: World.OTHER for n in range(1, size + 1)}), []
                for n, pull in world.pulls.items():
                    pull["updated"] = 960 + n // 4

                def fault(order, asked, answer, world=world, begun=begun, short=short, once=once):
                    if order != "UPDATED_AT":
                        return
                    if asked == 1:
                        begun.append(1)
                    if len(begun) == 1 and not answer["pageInfo"]["hasNextPage"]:
                        world.history = [(world.second + 1, 1, World.OURS)]
                    elif asked == 1 and short and (len(begun) == 2 or len(begun) > 2 and not once):
                        answer["nodes"], answer["pageInfo"]["hasNextPage"] = short(answer["nodes"], answer["pageInfo"]["hasNextPage"])

                world.fault = fault
                with self.subTest(short and short.__name__, size=size, once=once):
                    if short and not once:
                        try:
                            self.assertEqual(world.look(page), {1})
                        except winget.Unanswered:
                            pass
                    else:
                        self.assertEqual(world.look(page), {1})
                    self.assertGreater(len(begun), 1)

    def test_a_last_look_that_ends_early_on_a_later_page_is_no_answer(self):
        # 20 gets our files after it was read, then eight others change: it is on the third page of the last look, and
        # the second says that it is the last. What is begun again after that is one page, and both counts are right.
        history = [(1003, 20, World.OURS), *((1004, n, World.OTHER) for n in range(1, 6)),
                   *((1000 + n, n, World.OTHER) for n in range(6, 9))]
        for persistent in False, True:
            world = World(dict.fromkeys(range(1, 21), World.OTHER), history)
            cut = []

            def fault(order, page, answer, world=world, cut=cut, persistent=persistent):
                if order == "UPDATED_AT" and page == 2 and (persistent or not cut):
                    cut.append([node["number"] for node in answer["nodes"]])
                    answer["pageInfo"]["hasNextPage"] = False

            world.fault = fault
            with self.subTest(persistent=persistent):
                if persistent:
                    with self.assertRaisesRegex(winget.Unanswered, "only 6 of 20"):
                        world.look()
                else:
                    self.assertEqual(world.look(), {20})
                self.assertTrue(cut and 20 not in cut[0])

    def test_a_refresh_cannot_stop_on_a_partly_repeated_page(self):
        # The first scan saw 7 before its files changed. The refresh lists 4,6,5 then 5,3,2
        # instead of 7,3,2. That page crosses the time cutoff, with both counts still right.
        for persistent in (False, True):
            world = World(dict.fromkeys(range(1, 8), World.OTHER),
                          [(1002, 7, World.OURS), (1003, 6, World.OTHER),
                           (1003, 5, World.OTHER), (1004, 4, World.OTHER)])
            repeated = None

            def fault(order, page, answer):
                nonlocal repeated
                if order == "UPDATED_AT" and (persistent or len(world.asked) == 2):
                    if page == 1:
                        repeated = answer["nodes"][-1]
                    elif page == 2:
                        answer["nodes"][0] = repeated

            world.fault = fault
            if persistent:
                with self.assertRaises(winget.Unanswered):
                    world.look()
            else:
                self.assertEqual(world.look(), {7})

    def test_events_that_stop_are_no_answer(self):
        with self.assertRaisesRegex(winget.Unanswered, "stopped before its end"):
            winget.changes_since(lambda path: [], winget.stamp(0))

    def test_a_list_that_repeats_itself_ends(self):
        for order in "CREATED_AT", "UPDATED_AT":
            for same in "cursor", "page", "both":
                world, kept = World(self.BEFORE, [(1003, n, "open") for n in range(30, 90)]), {}

                def fault(asked, page, answer, order=order, same=same, kept=kept):
                    if asked == order:
                        answer["pageInfo"]["hasNextPage"] = True
                        if same != "page":
                            answer["pageInfo"]["endCursor"] = kept.setdefault("cursor", answer["pageInfo"]["endCursor"])
                        if same != "cursor":
                            answer["nodes"] = kept.setdefault("nodes", answer["nodes"])

                world.fault = fault
                with self.subTest(order, same=same), self.assertRaises(winget.Unanswered):
                    world.look()

    def test_whatever_happens_an_open_one_is_never_missed(self):
        # Made-up histories, the same in each run. Without a fault there has to be an answer, and the right one. With
        # one left out of the lists there may be none, but not a wrong one.
        chance = random.Random(1)
        answers = 0
        for run in range(1500):
            before = {n: World.OTHER for n in range(10, 10 + chance.randint(1, 25))}
            state, history, top = dict.fromkeys(before, True), [], max(before)
            shut = {n for n in before if chance.random() < 0.2}
            state |= dict.fromkeys(shut, False)
            # One change of one pull request a second, up to the last look.
            for second in sorted(chance.sample(range(1001, 1012), chance.randint(0, 8))):
                kind = chance.choice(["open", "turn", "turn", "files", "files"])
                n = chance.choice(sorted(state))
                if kind == "open":
                    top += 1
                    n, state[top] = top, True
                    history.append((second, n, "open"))
                elif kind == "turn":
                    history.append((second, n, "close" if state[n] else "reopen"))
                    state[n] = not state[n]
                else:
                    history.append((second, n, chance.choice([World.OURS, World.OURS, World.OTHER])))
            world, hidden = World(before, history), chance.choice(sorted(state)) if run % 2 else 0
            for n in shut:
                world.pulls[n]["open"] = False

            def fault(order, page, answer, hidden=hidden, part=chance.choice(["CREATED_AT", "UPDATED_AT", ""])):
                if part in ("", order):
                    answer["nodes"] = [n for n in answer["nodes"] if n["number"] != hidden]

            world.fault = fault
            # Changes go on during the last look: what counts is that none is missed that was open when it began.
            try:
                found = world.look(chance.choice([3, 7, 50]))
            except winget.Unanswered as e:
                if not hidden:
                    self.assertRegex(str(e), "closed or merged just now", f"run {run}: {history}")
                continue
            answers += 1
            self.assertLessEqual(world.truth - {n for _, n, _ in world.history}, found, f"run {run}, without {hidden}: {before} {shut} {history}")
        self.assertGreater(answers, 700)


class Manifests(Case):
    def setUp(self):
        super().setUp()
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.top = Path(folder.name)
        self.folder, self.expected = self.top / "signed", self.top / "expected"
        for place in self.folder, self.expected:
            place.mkdir()
            self.write(the_three(), place)

    def write(self, texts, place=None):
        for name, text in texts.items():
            ((place or self.folder) / name).write_text(text, encoding="utf-8")

    def installer(self, text):
        self.write({winget.FILES[0]: text})

    def verify(self):
        winget.verify(self.get, REPOSITORY, "0.5.0", self.folder, self.expected)

    def test_the_manifests_of_the_release_pass(self):
        self.verify()
        winget.verify(self.get, REPOSITORY, "0.5.0", self.folder)

    def test_another_file_address_version_or_architecture_is_refused(self):
        for old, new in (("A" * 64, "C" * 64), ("/v0.5.0/", "/latest/"), ("https://github.com/example", "https://example.com"),
                         ("PackageVersion: 0.5.0", "PackageVersion: 0.6.0"), ("Architecture: arm64", "Architecture: x64")):
            with self.subTest(new=new), self.assertRaises(winget.Refused):
                self.installer(manifest().replace(old, new))
                self.verify()

    def test_the_published_installers_are_compared_without_another_set_too(self):
        # As the job that sends calls it: nothing else would notice another file or address there.
        whole = manifest()
        for what, text in {"hash": whole.replace("A" * 64, "C" * 64), "hash of one entry": whole.replace("A" * 64, "C" * 64, 1),
                           "hash of the other processor": whole.replace("A" * 64, "B" * 64),
                           "address": whole.replace("/v0.5.0/", "/latest/"), "address of one entry": whole.replace("/v0.5.0/", "/latest/", 1),
                           "host": whole.replace("https://github.com/example", "https://example.com")}.items():
            self.installer(text)
            with self.subTest(what), self.assertRaisesRegex(winget.Refused, "don't name exactly the published installers"):
                winget.verify(self.get, REPOSITORY, "0.5.0", self.folder)

    def test_what_the_installers_do_not_give_is_refused(self):
        whole = manifest()
        entry = whole[whole.index("- Architecture"):whole.index("- Architecture", whole.index("- Architecture") + 1)]
        first = whole.replace("  Scope: user\n", "", 1).replace("  InstallerType: msi\n", "  InstallerType: msi\n  Scope: user\n", 1)
        for what, text in {"ProductCode": whole.replace("'{A}'", "'{F}'"), "a scope less": whole.replace(entry, "", 1),
                           "order": first, "switches": whole.replace("ALLUSERS=1", "ALLUSERS=2"),
                           "UpgradeCode": whole.replace("'{2}'", "'{3}'"), "runtime": whole.replace(RUNTIME, "14.40.0.0")}.items():
            self.installer(text)
            with self.subTest(what), self.assertRaisesRegex(winget.Refused, "what its installers give"):
                self.verify()
        self.write(the_three())
        self.write({winget.FILES[1]: the_three()[winget.FILES[1]].replace("Some people", "Others")})
        with self.assertRaisesRegex(winget.Refused, "Publisher"):
            self.verify()

    def test_every_entry_depends_on_the_runtime_of_its_processor(self):
        whole, x64, arm64 = manifest(), "Microsoft.VCRedist.2015+.x64", "Microsoft.VCRedist.2015+.arm64"
        self.assertEqual(winget.runtime(winget_yaml.read(whole)), {"x64": RUNTIME, "arm64": RUNTIME})
        none = re.sub(r"  Dependencies:\n.*\n.*\n.*\n", "", whole, count=1)
        for what, text in {"none": none, "the other": whole.replace(arm64, x64, 1), "unlike": whole.replace(RUNTIME, "14.40.0.0", 1),
                           "no version": whole.replace(f"      MinimumVersion: {RUNTIME}\n", "", 1), "something else": whole.replace(x64, "Other.App", 1)}.items():
            # Even when the installers gave the same.
            for place in self.folder, self.expected:
                self.write({winget.FILES[0]: text}, place)
            with self.subTest(what), self.assertRaisesRegex(winget.Refused, "installer [1-6] "):
                self.verify()

    def test_runtime_minimums_follow_each_processor_through_verify_and_confirm(self):
        name = winget.FILES[0]
        x64, arm64 = manifest().split("- Architecture: arm64", 1)
        texts = the_three() | {name: x64 + "- Architecture: arm64" + arm64.replace(RUNTIME, "14.53.0.0")}
        for folder in self.folder, self.expected:
            self.write(texts, folder)
        self.verify()
        self.confirm(texts)
        self.assertEqual(winget.runtime(winget.manifests(self.folder)[name]), {"x64": RUNTIME, "arm64": "14.53.0.0"})
        # All three entries for ARM64 agree, but ask for less than its installer does.
        with self.assertRaisesRegex(winget.Refused, "Dependencies"):
            self.confirm(the_three())
        self.write(the_three())
        with self.assertRaisesRegex(winget.Refused, "Dependencies"):
            self.verify()

    def test_a_file_more_or_a_prerelease_is_refused(self):
        self.releases[-1]["prerelease"] = True
        with self.assertRaisesRegex(winget.Refused, "full release"):
            self.verify()
        self.releases[-1]["prerelease"] = False
        (self.folder / "more.yaml").write_text("", encoding="utf-8")
        with self.assertRaisesRegex(winget.Refused, "three files"):
            self.verify()

    def test_other_manifests_than_those_checked_are_refused(self):
        def digest(*same):
            output = self.top / "output"
            output.write_text("")
            with mock.patch.dict(os.environ, {"GITHUB_OUTPUT": str(output), "GITHUB_STEP_SUMMARY": ""}), \
                    redirect_stdout(io.StringIO()), redirect_stderr(io.StringIO()) as said:
                code = winget.main(["digest", "--manifests", str(self.folder), *same])
            return code, output.read_text() + said.getvalue()

        lines = "".join(f"{hashlib.sha256((self.folder / n).read_bytes()).hexdigest()}  {n}\n" for n in winget.FILES)
        name = hashlib.sha256(lines.encode()).hexdigest()
        self.assertEqual(digest(), (0, f"digest={name}\n"))
        self.assertEqual(digest(f"--same={name}")[0], 0)
        # An output that was never written is empty. That isn't the same as not asking.
        for other in "", "0" * 64, name[:-1], name.upper():
            with self.subTest(other):
                code, said = digest(f"--same={other}")
                self.assertEqual(code, 1)
                self.assertIn("aren't the ones", said)
        # One more switch: everything else that is asked before they are sent lets it pass.
        self.installer(manifest().replace("ALLUSERS=1\n", "ALLUSERS=1 TARGETDIR=X\n"))
        winget.verify(self.get, REPOSITORY, "0.5.0", self.folder)
        self.assertEqual(digest(f"--same={name}")[0], 1)
        self.write(the_three())
        self.assertEqual(digest(f"--same={name}")[0], 0)
        (self.folder / "more.yaml").write_text("", encoding="utf-8")
        self.assertEqual(digest(f"--same={name}")[0], 1)

    def test_only_the_three_come_out_of_the_archive(self):
        def pack(names):
            path = self.top / "winget-manifests.zip"
            with zipfile.ZipFile(path, "w") as z:
                for name in names:
                    z.writestr(name, "x")
            return path

        three = [f"winget/{n}" for n in winget.FILES]
        winget.unpack(pack(["winget/", *three]), self.top / "out")
        self.assertEqual(tuple(sorted(p.name for p in (self.top / "out").iterdir())), winget.FILES)
        with self.assertWarns(UserWarning):
            pack([*three, three[0]])
        with self.assertRaisesRegex(winget.Refused, "once each"):
            winget.unpack(self.top / "winget-manifests.zip", self.top / "other")
        # The same file for some programs, whichever comes last. zipfile writes "/" on Windows, so put in afterwards.
        for names in ([*three, "winget#" + winget.FILES[0]], ["winget#" + winget.FILES[0], *three]):
            path = pack(names)
            path.write_bytes(path.read_bytes().replace(b"winget#", b"winget\\"))
            with self.subTest(names), self.assertRaisesRegex(winget.Refused, "once each"):
                winget.unpack(path, self.top / "other")
        for names in (three[:2], [*three, "winget/more.yaml"], [*three, "../out.yaml"], list(winget.FILES)):
            with self.subTest(names), self.assertRaisesRegex(winget.Refused, "something else"):
                winget.unpack(pack(names), self.top / "other")
            self.assertFalse((self.top / "other").exists())
        (self.top / "winget-manifests.zip").write_text("no")
        with self.assertRaisesRegex(winget.Refused, "ZIP"):
            winget.unpack(self.top / "winget-manifests.zip", self.top / "other")

    def confirm(self, texts=None, tries=1, submitter=SUBMITTER, **changes):
        self.others = [pull(9) | changes]
        for file, text in zip(self.others[0]["files"], (texts or the_three()).values()):
            self.answers[f"repos/{submitter}/winget-pkgs/contents/{file['filename']}?ref=c0ffee"] = {
                "sha": file["sha"], "content": base64.b64encode(text.encode()).decode()}
        return winget.confirm(self.get, "0.5.0", self.folder, 9, submitter, tries, lambda _: None)

    def test_an_account_is_the_same_in_capitals(self):
        # GitHub's names don't tell capitals apart, and it answers with them as the account wrote them.
        head = pull(9)["head"]
        for what, given in {"account": {"user": {"login": SUBMITTER.title()}},
                            "fork": {"head": head | {"repo": {"full_name": FORK.title()}}},
                            "the one asked for": {"submitter": SUBMITTER.title()}}.items():
            with self.subTest(what):
                self.assertEqual(self.confirm(**given), "https://example.com/9 at c0ffee")

    def test_the_pull_request_holds_what_was_checked(self):
        # wingetcreate writes them again: its own quotes, a line on top, keys in another order.
        texts = the_three()
        texts[winget.FILES[0]] = "# Created using wingetcreate\n\n" + manifest(quote='"').replace(
            "InstallModes:\n- silent\nUpgradeBehavior: install\n", "UpgradeBehavior: install\nInstallModes:\n- silent\n")
        self.assertEqual(self.confirm(texts), "https://example.com/9 at c0ffee")
        self.assertEqual(self.confirm(texts, state="closed", merged_at="2027-01-01T00:00:00Z"), "https://example.com/9 at c0ffee")

    def test_a_pull_request_that_says_something_else_is_refused(self):
        whole = manifest()
        changed = {
            "version": whole.replace("PackageVersion: 0.5.0", "PackageVersion: 0.5.1"),
            "silent": whole.replace("    Custom:", "    Silent: /passive\n    Custom:"),
            "upgrade": whole.replace("UpgradeBehavior: install", "UpgradeBehavior: uninstallPrevious"),
            "scope of another entry": whole.replace("  Scope: user\n", "", 1).replace("  InstallerType: msi\n", "  InstallerType: msi\n  Scope: user\n", 1),
            "switches": whole.replace("ALLUSERS=1", "ALLUSERS=2"),
            "dependency": whole.replace("2015+.arm64", "2013.arm64"),
            "dependency's version": whole.replace(RUNTIME, "14.0.0.0", 1),
            "an entry less": whole[:whole.rindex("- Architecture")] + "ManifestType: installer\nManifestVersion: 1.10.0\n",
        }
        for what, text in changed.items():
            with self.subTest(what), self.assertRaisesRegex(winget.Refused, "doesn't say what was checked"):
                self.confirm(the_three() | {winget.FILES[0]: text})
        for name, old, new in ((winget.FILES[1], "Some people", "Others"), (winget.FILES[2], "en-US", "de-DE")):
            with self.subTest(name), self.assertRaisesRegex(winget.Refused, "doesn't say what was checked"):
                self.confirm(the_three() | {name: the_three()[name].replace(old, new)})
        with self.assertRaisesRegex(winget.Refused, "can't read"):
            self.confirm(the_three() | {winget.FILES[0]: whole.replace("Custom: ALLUSERS=1", "Custom: &a ALLUSERS=1")})

    def test_verify_and_confirm_read_the_same_bytes(self):
        name = winget.FILES[1]
        text = the_three()[name].replace("Some people", "|-\n  Some people\n  and more")
        for what, value, valid in (
            ("LF", text, True), ("CRLF", text.replace("\n", "\r\n"), True),
            ("mixed LF and CRLF", text.replace("\n", "\r\n", 1), True),
            ("bare CR", text.replace("\n", "\r"), False),
            ("mixed with bare CR", text.replace("\n", "\r", 1), False),
            ("literal without final newline", text.rstrip("\n"), False),
            ("plain without final newline", the_three()[name].rstrip("\n"), True),
        ):
            texts = the_three() | {name: value}
            for folder in self.folder, self.expected:
                (folder / name).write_bytes(value.encode())
            with self.subTest(what, by="verify"):
                if valid:
                    self.verify()
                else:
                    with self.assertRaisesRegex(winget.Refused, "can't read"):
                        self.verify()
            with self.subTest(what, by="confirm"):
                if valid:
                    self.confirm(texts)
                else:
                    with self.assertRaisesRegex(winget.Refused, "can't read"):
                        self.confirm(texts)

    def test_no_text_is_lost_on_the_way(self):
        name, plain = winget.FILES[1], the_three()[winget.FILES[1]]
        text = "|-\n  Some people\n  and more"
        said = {"a line with #": "|-\n  Some people\n  # and others\n  and more", "an empty line": "|-\n  Some people\n\n  and more",
                "deeper": "|-\n  Some people\n    and more", "a space at the end": "|-\n  Some people \n  and more",
                "a line's end": "|\n  Some people\n  and more", "a line's end that is kept": "|+\n  Some people\n  and more", "lines joined": ">-\n  Some people\n  and more",
                "a line's end for some": "|-\n  Some people\n  and more\u2028# and others"}
        signed = the_three() | {name: plain.replace("Some people", text)}
        self.write(signed, self.expected)
        self.write(signed)
        self.verify()
        self.confirm(signed)
        for what, other in said.items():
            changed = signed | {name: plain.replace("Some people", other)}
            with self.subTest(what, by="confirm"), self.assertRaisesRegex(winget.Refused, "doesn't say what was checked|can't read"):
                self.confirm(changed)
            self.write(changed)
            with self.subTest(what, by="verify"), self.assertRaisesRegex(winget.Refused, "what its installers give|can't read"):
                self.verify()
            self.write(signed)

    def test_one_line_and_a_kept_end_are_not_the_same(self):
        # Before another key, and as the last thing in the file.
        name, plain = winget.FILES[1], the_three()[winget.FILES[1]]
        line = "Publisher: Some people\n"
        for said in "Publisher: |+\n  Some people\n", "Publisher: |\n  Some people\n", "Publisher: # Some people\n":
            for changed in plain.replace(line, said), plain.replace(line, "") + said, plain.replace(line, "") + said.rstrip("\n"):
                with self.subTest(changed, by="confirm"), self.assertRaisesRegex(winget.Refused, "doesn't say what was checked|can't read|nothing"):
                    self.confirm(the_three() | {name: changed})
                self.write({name: changed})
                with self.subTest(changed, by="verify"), self.assertRaisesRegex(winget.Refused, "what its installers give|can't read|nothing"):
                    self.verify()
                self.write({name: plain})

    def test_only_our_pull_request_to_the_catalog_will_do(self):
        good, three = pull(9), pull(9)["files"]
        other = {"full_name": "someone/winget-pkgs"}
        for what, changes in {
            "someone else's": {"user": {"login": "someone"}}, "another fork": {"head": good["head"] | {"repo": other}},
            "no fork any more": {"head": good["head"] | {"repo": None}}, "closed": {"state": "closed"},
            "another branch": {"base": good["base"] | {"ref": "other"}},
            "another repository": {"base": good["base"] | {"repo": other | {"default_branch": "master"}}},
            "a file more": {"files": [*three, {"status": "added", "filename": "more.yaml", "sha": "x"}]},
            "a file less": {"files": three[:2]}, "changes one": {"files": [three[0] | {"status": "modified"}, *three[1:]]},
        }.items():
            with self.subTest(what), self.assertRaises(winget.Refused):
                self.confirm(**changes)
        with self.assertRaisesRegex(winget.Refused, "WINGET_SUBMITTER"):
            winget.confirm(self.get, "0.5.0", self.folder, 9, "")

    def test_a_file_that_is_not_listed_is_missed(self):
        with self.assertRaisesRegex(winget.Unanswered, "3 of the 4 files"):
            self.confirm(changed_files=4)

    def test_one_that_moves_while_it_is_read_is_refused(self):
        self.confirm()
        asked, real = [], self.get

        def get(path):
            answer = real(path)
            if path.endswith("/pulls/9"):
                asked.append(path)
                return answer if len(asked) == 1 else answer | {"head": answer["head"] | {"sha": "decaf"}}
            return answer

        with self.assertRaisesRegex(winget.Refused, "changed while"):
            winget.confirm(get, "0.5.0", self.folder, 9, SUBMITTER)
        blob = next(k for k in self.answers if "/contents/" in k)
        self.answers[blob] = self.answers[blob] | {"sha": "other"}
        with self.assertRaisesRegex(winget.Refused, "changed while"):
            winget.confirm(real, "0.5.0", self.folder, 9, SUBMITTER)

    def test_one_that_changes_state_or_target_while_read_is_revalidated(self):
        self.confirm()
        real = self.get
        other = {"full_name": "someone/winget-pkgs", "default_branch": "master"}

        def run_with_final(changes):
            asked = []

            def get(path):
                answer = real(path)
                if path.endswith("/pulls/9"):
                    asked.append(path)
                    return answer if len(asked) == 1 else answer | changes
                return answer

            return winget.confirm(get, "0.5.0", self.folder, 9, SUBMITTER)

        base = pull(9)["base"]
        head = pull(9)["head"]
        for what, changes in {
            "closed unmerged": {"state": "closed", "merged_at": None},
            "retargeted branch": {"base": base | {"ref": "other"}},
            "retargeted repo": {"base": base | {"repo": other}},
            "other user": {"user": {"login": "someone"}},
            "other fork": {"head": head | {"repo": other}},
            "changed file count": {"changed_files": 4},
        }.items():
            with self.subTest(what), self.assertRaises(winget.Refused):
                run_with_final(changes)

        # Positive controls: unchanged open PR and a PR merged while being read stay accepted.
        self.assertIn(f"at {head['sha']}", run_with_final({}))
        self.assertIn(f"at {head['sha']}", run_with_final({"state": "closed", "merged_at": "2026-12-30T13:00:00Z"}))

    def test_no_pull_request_is_no_answer(self):
        waited = []
        self.answers[f"repos/{winget.CATALOG}/pulls/9"] = None
        with self.assertRaises(winget.Unanswered):
            winget.confirm(self.get, "0.5.0", self.folder, 9, SUBMITTER, tries=3, wait=waited.append)
        self.assertEqual(len(waited), 2)


class Yaml(unittest.TestCase):
    def test_what_it_does_not_know_is_refused(self):
        self.assertEqual(winget_yaml.read("A: 'it''s'\nB: \"q\\\"\"\nC:\n- x\n"), {"A": "it's", "B": 'q"', "C": ["x"]})
        # What PyYAML gives for the same.
        for text, said in {"A: |-\n  x\n  # y\n\n    z \n\nB: 1\n": {"A": "x\n# y\n\n  z ", "B": "1"}, "A: |\n  x\n\n\n": {"A": "x\n"},
                           "A: |\n  x\nB: 1\n": {"A": "x\n", "B": "1"}, "A: |-\n  x\n\n\n": {"A": "x"},
                           "A: |-\n\n  x\n# y\nB: 1\n": {"A": "\nx", "B": "1"},
                           "A:\n- B: |-\n    x\n  C: 1\n": {"A": [{"B": "x", "C": "1"}]}, "A: |-\r\n  x\r\n  y\r\n": {"A": "x\ny"}}.items():
            self.assertEqual(winget_yaml.read(text), said)
        for text in ("A: |+\n  x\n", "A: |+\n  x\nB: 1\n", "A: |\n  x", "A: |-\n  x", "A: # x\n", "A: >-\n  x\n", "A: |2-\n  x\n", "A: |-\nB: 1\n", "A: |-\n     \n  x\n", "A: |-\n  x\n y\n", "A: x\u2028# y\n", "A: x\u0085\n",
                     "A:\tx\n", "A: null\n", "A: ~\n", "A:\n- - x\n", "---\nA: 1\n", "", "A: 1\nA: 2\n", "A: [1]\n", "A: &x 1\n", "A: 1 # why\n", "A: 'x\n", "A:\n", "A: 1\n  B: 2\n", "A: x\n  y\n", "- A: 1\nB: 2\n"):
            with self.subTest(text), self.assertRaises(ValueError):
                winget_yaml.read(text)

    def test_a_carriage_return_alone_is_refused(self):
        # YAML ends a line there, and this reader doesn't. Before a line feed it is part of the line's end.
        self.assertEqual(winget_yaml.read("A: x\r\nB: |-\r\n  y\r\n"), {"A": "x", "B": "y"})
        for text in "A: x\ry\n", "A: x\r\r\n", "A: x\r", "A: 'x\ry'\n", "A: |-\n  x\ry\n", "A:\n- x\ry\n", "# x\ry\nA: 1\n":
            with self.subTest(text), self.assertRaisesRegex(ValueError, r"can't read the character '\\r'"):
                winget_yaml.read(text)


@unittest.skipUnless(shutil.which("bash") and shutil.which("openssl"), "needs bash and openssl")
class Published(unittest.TestCase):
    """published.sh gives only files that the release key signed for."""

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.top = Path(folder.name)
        self.files = self.top / "release"
        self.files.mkdir()
        self.run_in("openssl genpkey -algorithm ed25519 -outform DER -out key.der && openssl pkey -inform DER -in key.der -pubout -outform DER | tail -c 32 | base64 > public")
        # Instead of gh: every file of the made-up release.
        (self.top / "bin").mkdir()
        (self.top / "bin" / "gh").write_text('#!/usr/bin/env bash\nwhile [ "$1" != --dir ]; do shift; done\nmkdir -p "$2"\ncp "$RELEASE"/* "$2"\n', newline="\n")
        (self.top / "bin" / "gh").chmod(0o755)
        self.publish({"a.zip": "one", "b.msi": "two"})

    def run_in(self, command):
        # The program found first: on Windows a bare "bash" could be another one.
        done = subprocess.run([shutil.which("bash"), "-c", command], cwd=self.top, capture_output=True, text=True, check=False)
        return done.returncode, done.stdout + done.stderr

    def publish(self, files):
        for name, text in files.items():
            (self.files / name).write_text(text, newline="\n")
        code, said = self.run_in(f"cd release && sha256sum {' '.join(files)} | sed 's/ \\*/  /' > SHA256SUMS && openssl pkeyutl -sign -keyform DER -inkey ../key.der -rawin -in SHA256SUMS | base64 > SHA256SUMS.sig")
        self.assertEqual(code, 0, said)

    def fetch(self, *names, key='"$(cat public)"'):
        script = (ROOT / "scripts" / "release" / "published.sh").as_posix()
        return self.run_in(f'rm -rf out; PATH="$PWD/bin:$PATH" RELEASE="$PWD/release" GITHUB_REPOSITORY=example/app SHELLGLOW_RELEASE_KEY={key} bash "{script}" 0.5.0 out {" ".join(names)}')

    def test_signed_files_are_given_and_no_others(self):
        code, said = self.fetch("a.zip", "b.msi")
        self.assertEqual(code, 0, said)
        self.assertEqual(sorted(p.name for p in (self.top / "out").iterdir()), ["a.zip", "b.msi"])

    def refused(self, names, words, **options):
        code, said = self.fetch(*names, **options)
        self.assertNotEqual(code, 0)
        self.assertIn(words, said)
        self.assertFalse((self.top / "out").exists())

    def test_a_changed_or_unlisted_file_is_refused(self):
        (self.files / "c.msi").write_text("three")
        self.refused(["c.msi"], "doesn't list c.msi")
        (self.files / "a.zip").write_text("a stale one")
        self.refused(["a.zip"], "FAILED")

    def test_a_list_the_key_did_not_sign_is_refused(self):
        # README's key, as nobody gave one, isn't the made-up release's either.
        self.refused(["a.zip"], "isn't signed with the release key", key="")
        with (self.files / "SHA256SUMS").open("a") as f:
            f.write(f"{'0' * 64}  c.msi\n")
        self.refused(["a.zip"], "isn't signed with the release key")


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
        self.assertEqual(version["DefaultLocale"]["Description"], "Two lines: one,\n\nand the other.")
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
        # Once in the whole file, however it is written: secrets['…'], toJSON(secrets), `secrets: inherit`. GitHub reads
        # the word in capitals too.
        self.assertEqual(len(re.findall(r"\bsecrets\b", self.text, re.IGNORECASE)), 1)

    def test_only_the_step_that_sends_has_the_token(self):
        # Not the whole job: its other steps run our scripts and fetch a program.
        block = self.jobs["submit"]
        before, steps = block[:block.index("    steps:")], self.steps("submit")
        self.assertEqual([name for name, step in steps.items() if re.search(r"(?i)secrets\b|WINGET_CREATE_GITHUB_TOKEN", "\n".join(step))], ["The pull request"])
        self.assertNotRegex("\n".join(before), r"(?i)secrets\b|WINGET_CREATE_GITHUB_TOKEN")
        # It is given, and looked at once to see that it is there. No other line names it: Windows reads such a name in
        # small letters too.
        sends = self.step_with_the_token()
        self.assertEqual([line.strip() for line in sends if "WINGET_CREATE_GITHUB_TOKEN" in line.upper()], [
            "WINGET_CREATE_GITHUB_TOKEN: ${{ secrets.WINGET_CREATE_GITHUB_TOKEN }}",
            "if (-not $env:WINGET_CREATE_GITHUB_TOKEN) { throw 'the winget environment has no WINGET_CREATE_GITHUB_TOKEN' }"])
        # What reads the step is a program too, and could be one of ours.
        self.assertIn("    defaults: { run: { shell: pwsh } }", before)
        # And that step runs nothing of ours, in whatever way, nor an action.
        self.assertNotRegex("\n".join(sends), r"uses:|python|\.ps1|scripts/|packaging/")
        self.assertEqual(re.findall(r"^        (\w[\w-]*):", "\n".join(sends), re.MULTILINE), ["id", "if", "env", "run"])

    def step_with_the_token(self):
        """Its lines as they stand in the file. `jobs` ends a line at " #", and in a string that is no comment."""
        self.assertNotRegex(self.text, winget_yaml.ODD)
        _, *after = re.split(r"(?m)^      - name: The pull request\n", self.text)
        self.assertEqual(len(after), 1)
        lines = after[0].split("\n")
        # Up to the next step or job. A comment further out than the step is none of its lines.
        end = next((n for n, line in enumerate(lines) if re.match(r" {0,7}[^ #]", line)), len(lines))
        return "\n".join(line for line in lines[:end] if not re.match(r" {0,7}#", line)).rstrip().split("\n")

    def test_the_step_with_the_token_is_read_to_its_end(self):
        whole = self.text
        last = self.step_with_the_token()[-1]
        self.assertIn("Out-File -Append -Encoding utf8 $env:GITHUB_OUTPUT", last)
        name = "WINGET_CREATE_GITHUB_TOKEN"
        added = ["python scripts/release/winget.py", "whoami", f"$env:{name} >> $env:GITHUB_ENV", f"$env:{name.lower()} >> $env:GITHUB_ENV"]
        # A line that looks empty ends nothing, however many spaces it has, and neither does a comment further out.
        cases = [f"{' ' * n}\n          {line}" for n in (0, 1, 3, 7, 8, 12) for line in added]
        cases += ["      # A note\n        shell: ./scripts/x.ps1 {0}", '          "sent #1"; whoami']
        for case in cases:
            for what, text in ("between others", whole.replace(last, f"{last}\n{case}")), ("last in the file", whole[:whole.index(last)] + f"{last}\n{case}"):
                with self.subTest(case, place=what):
                    self.text = text
                    self.assertEqual(self.step_with_the_token()[-1], case.split("\n")[-1])
        # An empty line before the next job isn't the last one, and a comment that looks like the step isn't a second one.
        for what, text in ("empty", whole.replace(last, f"{last}\n")), ("spaces", whole.replace(last, f"{last}\n   \n")), ("comment", f"#      - name: The pull request\n{whole}"):
            with self.subTest(what):
                self.text = text
                self.assertEqual(self.step_with_the_token()[-1], last)
        # Some readers of YAML end a line at these too, and what follows is then a line of its own.
        title = "          TITLE: ${{ needs.plan.outputs.title }}"
        self.assertEqual(whole.count(title), 1)
        for odd in "\u2028", "\u2029", "\x85":
            for what, text in ("a key", whole.replace(title, f"{title}{odd}        shell: evil {{0}}")), ("a command", whole.replace(last, f"{last}\n          # A note{odd}          whoami")):
                with self.subTest(what, odd=ascii(odd)):
                    self.text = text
                    with self.assertRaises(AssertionError):
                        self.step_with_the_token()
        # Which of two would be read?
        self.text = whole + "      - name: The pull request\n        run: whoami\n"
        with self.assertRaises(AssertionError):
            self.step_with_the_token()

    @unittest.skipUnless(POWERSHELL or os.environ.get("CI"), "needs PowerShell")
    def test_the_step_with_the_token_runs_wingetcreate_and_nothing_else(self):
        # What PowerShell itself reads as a command in it, and as a call into .NET, which can start a program too.
        parse = ("$ast = [Management.Automation.Language.Parser]::ParseInput([IO.File]::ReadAllText($env:SCRIPT), [ref]$null, [ref]$null); "
                 "$ast.FindAll({ $args[0] -is [Management.Automation.Language.CommandAst] }, $true) | ForEach-Object { $_.CommandElements[0].Extent.Text }; "
                 "$ast.FindAll({ $args[0] -is [Management.Automation.Language.InvokeMemberExpressionAst] }, $true) | ForEach-Object { \"$($_.Expression.Extent.Text)::$($_.Member.Extent.Text)\" }")
        with tempfile.TemporaryDirectory() as folder:
            file = Path(folder) / "step"
            step = self.step_with_the_token()
            file.write_text("\n".join(line[10:] for line in step[step.index("        run: |") + 1:]), encoding="utf-8")
            done = subprocess.run([POWERSHELL, "-NoProfile", "-NonInteractive", "-Command", parse], env=os.environ | {"SCRIPT": str(file)},
                                  capture_output=True, text=True, check=True, timeout=60)
        # All of them, each as often as it is there.
        self.assertEqual(sorted(filter(None, map(str.strip, done.stdout.split("\n")))), sorted([
            r'"$env:RUNNER_TEMP\wingetcreate.exe"', "Tee-Object", "[regex]::Matches", "ForEach-Object", "Select-Object", "Out-File"]))

    def test_no_failure_is_passed_over(self):
        # Not in the jobs before it either: `submit` needs them to have passed.
        self.assertNotIn("continue-on-error", self.text)

    def steps(self, job):
        """The steps of a job by name, or by their place, each with its lines."""
        block = self.jobs[job]
        found, name = {}, None
        for line in block[block.index("    steps:") + 1:]:
            if line.startswith("      - "):
                named = re.fullmatch(r"      - name: (.+)", line)
                name = named[1] if named else str(len(found))
                found[name] = []
            found[name].append(line)
        return found

    def script(self, job, name):
        """What a step runs."""
        step = self.steps(job)[name]
        return "\n".join(line[10:] for line in step[step.index("        run: |") + 1:])

    def run_step(self, name, before, **env):
        """Runs what a step of `submit` runs, as GitHub does, after `before`, which stands in for what it calls."""
        script = self.script("submit", name)
        with tempfile.TemporaryDirectory() as folder:
            file = Path(folder) / "step.ps1"
            file.write_text(f"$ErrorActionPreference = 'Stop'\n{before}\n{script}\n", encoding="utf-8")
            done = subprocess.run([POWERSHELL, "-NoProfile", "-NonInteractive", *(["-ExecutionPolicy", "Bypass"] if os.name == "nt" else []), "-File", str(file)],
                                  env=os.environ | {"RUNNER_TEMP": folder} | env, capture_output=True, text=True, check=False, timeout=60)
        return done.returncode, done.stdout + done.stderr

    # There has to be one in CI: there it fails without.
    @unittest.skipUnless(POWERSHELL or os.environ.get("CI"), "needs PowerShell")
    def test_what_is_sent_is_checked_once_more_just_before(self):
        python = "function python { Write-Output \"asked: $args\"; $global:LASTEXITCODE = if ($args[1] -eq $env:FAILS) { 3 } else { 0 } }"
        given = {"VERSION": "0.5.0", "AGAIN": "false", "SUBMITTER": SUBMITTER, "ALLOWED": "true", "DIGEST": "1a2b"}
        code, said = self.run_step("Still to be sent", python, FAILS="", **given)
        self.assertEqual(code, 0, said)
        asked = ["winget.py digest --manifests manifests --same=1a2b", "aur.py gate --environment winget",
                 f"winget.py plan --version 0.5.0 --again=false --submitter={SUBMITTER}", "winget.py verify --version 0.5.0 --manifests manifests"]
        self.assertEqual(re.findall(r"asked: scripts/release/(.+?)\r?\n", said), asked)
        for n, fails in enumerate(("digest", "gate", "plan", "verify"), 1):
            with self.subTest(fails):
                code, said = self.run_step("Still to be sent", python, FAILS=fails, **given)
                self.assertEqual(code, 3, said)
                self.assertEqual(re.findall(r"asked: scripts/release/(.+?)\r?\n", said), asked[:n])
        # Before anything is asked: whose pull request it is to be, and whether it is still switched on.
        for changed, words in (({"SUBMITTER": ""}, "WINGET_SUBMITTER is not set"), ({"ALLOWED": "false"}, "WINGET_SUBMIT"), ({"ALLOWED": ""}, "WINGET_SUBMIT")):
            with self.subTest(changed):
                code, said = self.run_step("Still to be sent", python, FAILS="", **given | changed)
                self.assertNotEqual(code, 0, said)
                self.assertIn(words, said)
                self.assertNotIn("asked:", said)
        step = self.steps("submit")["Still to be sent"]
        self.assertIn("          ALLOWED: ${{ vars.WINGET_SUBMIT == 'true' }}", step)
        self.assertIn("          DIGEST: ${{ needs.manifests.outputs.digest }}", step)
        # Nothing is fetched or sent when that step fails, or says that it isn't needed. And it is what was checked that is sent.
        names = list(self.steps("submit"))
        self.assertEqual(names[-3:], ["Still to be sent", "wingetcreate", "The pull request"])
        for name in names[-2:]:
            self.assertIn("        if: steps.still.outputs.send == 'true'", self.steps("submit")[name])
        self.assertRegex("\n".join(self.steps("submit")["The pull request"]), r'wingetcreate\.exe" submit .* manifests \|')

    @unittest.skipUnless(POWERSHELL or os.environ.get("CI"), "needs PowerShell")
    def test_another_wingetcreate_is_refused(self):
        fetch = "function Invoke-WebRequest($Uri, $OutFile) { Write-Output \"fetched: $Uri\"; [IO.File]::WriteAllText($OutFile, $env:GIVEN) }"
        pinned = dict(re.fullmatch(r"      (WINGETCREATE\w*): (\S+)", line).groups() for line in self.jobs["submit"] if line.startswith("      WINGETCREATE"))
        self.assertRegex(pinned["WINGETCREATE_SHA256"], r"^[0-9A-F]{64}$")
        right = hashlib.sha256(b"the program").hexdigest().upper()
        code, said = self.run_step("wingetcreate", fetch, GIVEN="the program", WINGETCREATE=pinned["WINGETCREATE"], WINGETCREATE_SHA256=right)
        self.assertEqual(code, 0, said)
        self.assertIn(f"fetched: https://github.com/microsoft/winget-create/releases/download/{pinned['WINGETCREATE']}/wingetcreate.exe", said)
        for what, given, sha in ("another program", "another", right), ("the pinned hash", "the program", pinned["WINGETCREATE_SHA256"]), ("no hash", "the program", ""):
            with self.subTest(what):
                code, said = self.run_step("wingetcreate", fetch, GIVEN=given, WINGETCREATE=pinned["WINGETCREATE"], WINGETCREATE_SHA256=sha)
                self.assertNotEqual(code, 0, said)
                self.assertIn("unexpected wingetcreate", said)

    def test_it_sends_only_after_every_check_and_only_from_main(self):
        self.assertEqual(needs(self.jobs["submit"]), {"plan", "manifests", "check"})
        condition = "\n".join(self.jobs["submit"])
        for part in ("needs.plan.outputs.send == 'true'", "github.ref == 'refs/heads/main'",
                     "vars.WINGET_SUBMIT == 'true'", "github.event_name == 'schedule' || inputs.submit"):
            self.assertIn(part, condition)
        self.assertNotRegex(condition, r"always\(|failure\(|cancelled\(")

    def test_a_run_that_is_to_send_first_asks_whether_a_person_is_asked(self):
        steps = self.steps("plan")
        names = list(steps)
        self.assertIn("        run: python3 scripts/release/aur.py gate --environment winget", steps["Sending asks a person"])
        # As `submit` decides it. A dry run sends nothing, and says nothing of it.
        self.assertIn("        if: github.event_name == 'schedule' || inputs.submit", steps["Sending asks a person"])
        self.assertLess(names.index("Sending asks a person"), names.index("The release"))

    def test_every_job_after_it_has_the_manifests_that_were_compared(self):
        block = "\n".join(self.jobs["manifests"])
        self.assertIn("      digest: ${{ steps.manifests.outputs.digest }}", self.jobs["manifests"])
        # Taken before anything else runs there, so nothing that runs later can have changed what it is of.
        self.assertRegex(self.script("manifests", "The manifests"), r"(?s)winget\.py unpack .*?winget\.py digest --manifests manifests\n.*winget validate")
        self.assertLess(block.index("winget.py digest"), block.index("make.ps1"))
        for job, step, before in (("check", "The same manifests", "check.ps1"), ("submit", "Still to be sent", "winget.py plan"),
                                  ("confirm", "As it was checked", "winget.py confirm")):
            with self.subTest(job):
                said = "\n".join(self.jobs[job])
                self.assertIn("winget-manifests, path: manifests", said)
                self.assertIn("          DIGEST: ${{ needs.manifests.outputs.digest }}", self.steps(job)[step])
                self.assertRegex("\n".join(self.steps(job)[step]), r'winget\.py digest --manifests manifests "--same=\$(env:)?DIGEST"')
                self.assertLess(said.index("winget.py digest"), said.index(before))
                self.assertIn("manifests", needs(self.jobs[job]))

    def test_they_are_made_again_as_the_release_made_them(self):
        # A word changed on main since would otherwise stop that release for good.
        steps = self.steps("manifests")
        names = list(steps)
        order = ["What was published", "The commit it was made of", "The release's own script", "The manifests", "Made again, as the release did",
                 "They are for exactly the published installers"]
        self.assertEqual([n for n in names if n in order], order)
        self.assertRegex("\n".join(steps["The release's own script"]),
                         r"actions/checkout@[0-9a-f]{40}\n.*persist-credentials: false, ref: \"\$\{\{ steps\.source\.outputs\.commit \}\}\", path: released, sparse-checkout: packaging/winget")
        self.assertEqual([line.strip() for line in "\n".join(self.jobs["manifests"]).split("\n") if "make.ps1" in line and "#" not in line],
                         ["run: ./released/packaging/winget/make.ps1 -Version $env:VERSION -Dist published -Out made-again"])
        # That is another commit's code: it gets no token, and the whole job has none to give it.
        self.assertNotRegex("\n".join(steps["Made again, as the release did"]), r"env:\s|TOKEN")
        before = self.jobs["manifests"][:self.jobs["manifests"].index("    steps:")]
        self.assertNotRegex("\n".join(before), "TOKEN|github.token")

    @unittest.skipUnless(shutil.which("bash"), "needs bash")
    def test_no_pull_request_is_compared_with_other_manifests(self):
        python = 'python3() { echo "asked: $*"; [ "$2" != "$FAILS" ]; }\n'
        for fails, asked in ("digest", ["digest"]), ("confirm", ["digest", "confirm"]), ("", ["digest", "confirm"]):
            with self.subTest(fails), tempfile.TemporaryDirectory() as folder:
                (Path(folder) / "step.sh").write_text(python + self.script("confirm", "As it was checked"), encoding="utf-8", newline="\n")
                # As GitHub runs a step that names no shell.
                done = subprocess.run([shutil.which("bash"), "-e", "step.sh"], cwd=folder, capture_output=True, text=True, check=False, env=os.environ | {
                    "FAILS": fails, "DIGEST": "1a2b", "VERSION": "0.5.0", "PULL": "9", "SUBMITTER": SUBMITTER})
                self.assertEqual(done.returncode != 0, fails != "", done.stderr)
                self.assertEqual(re.findall(r"^asked: scripts/release/winget\.py (\w+)", done.stdout, re.MULTILINE), asked)

    @unittest.skipUnless(shutil.which("bash"), "needs bash")
    def test_the_commit_is_the_one_the_release_was_attested_for(self):
        def run(answer, code=0):
            with tempfile.TemporaryDirectory() as folder:
                gh = 'gh() { echo "$*" >> asked; printf "%s" "$ANSWER"; return "$CODE"; }\n'
                (Path(folder) / "step.sh").write_text(gh + self.script("manifests", "The commit it was made of"), encoding="utf-8", newline="\n")
                done = subprocess.run([shutil.which("bash"), "--noprofile", "--norc", "-eo", "pipefail", "step.sh"], cwd=folder, capture_output=True, text=True, check=False,
                                      env=os.environ | {"GITHUB_OUTPUT": "output", "GITHUB_REPOSITORY": REPOSITORY, "VERSION": "0.5.0", "ANSWER": answer, "CODE": str(code)})
                output = Path(folder) / "output"
                return done.returncode, output.read_text() if output.exists() else "", (Path(folder) / "asked").read_text()

        # With these, a command that fails in the middle of a line ends the step. PowerShell, Windows' own, can't read it.
        self.assertIn("        shell: bash", self.steps("manifests")["The commit it was made of"])
        # To read what a release was attested for, and nothing more.
        self.assertIn("    permissions: { contents: read, attestations: read }", self.jobs["manifests"])
        commit = "1a" * 20
        # A release whose last job ran twice is attested twice.
        for answer in f"{commit}\n", f"{commit}\n{commit}\n", f"{commit}\r\n":
            code, output, asked = run(answer)
            self.assertEqual((code, output), (0, f"commit={commit}\n"))
        for part in ("attestation verify published/winget-manifests.zip ", f"--repo {REPOSITORY} ", f"--signer-workflow {REPOSITORY}/.github/workflows/release.yml ",
                     "--source-ref refs/tags/v0.5.0 ", "--deny-self-hosted-runners "):
            self.assertIn(part, asked)
        # An empty one would have checkout take main.
        for answer, code in ("", 0), ("main\n", 0), (commit[:7], 0), (f"{commit}\n{'2b' * 20}\n", 0), (f"{commit}\n", 1):
            with self.subTest(answer, code=code):
                said = run(answer, code)
                self.assertNotEqual(said[0], 0)
                self.assertEqual(said[1], "")

    def test_both_looks_are_given_the_same(self):
        self.assertIn('"--again=$AGAIN" "--submitter=$SUBMITTER"', "\n".join(self.jobs["plan"]))
        self.assertIn('"--again=$env:AGAIN" "--submitter=$env:SUBMITTER"', "\n".join(self.jobs["submit"]))

    def test_one_that_is_there_is_compared_in_any_run(self):
        # A run started again, or the next one, finds the pull request, sends nothing, and still has to compare it.
        self.assertIn("      pull: ${{ steps.plan.outputs.pull }}", self.jobs["plan"])
        self.assertIn("needs.plan.outputs.pull != ''", job_condition(self.jobs["manifests"]))
        self.assertEqual(needs(self.jobs["confirm"]), {"plan", "manifests", "submit"})
        self.assertEqual(job_condition(self.jobs["confirm"]), "!cancelled() && needs.manifests.result == 'success' "
                         "&& (needs.plan.outputs.pull != '' || needs.submit.outputs.pull != '')")
        self.assertIn("      pull: ${{ steps.sent.outputs.pull || steps.still.outputs.pull }}", self.jobs["submit"])

    def test_what_is_sent_is_the_release_s_own_and_what_its_installers_give(self):
        block = "\n".join(self.jobs["manifests"])
        steps = [block.index(part) for part in ("names=(winget-manifests.zip)", "published.sh", "winget.py unpack", "winget validate",
                                                "make.ps1", "--manifests manifests --expected made-again", "path: manifests/*")]
        self.assertEqual(steps, sorted(steps))
        # Nothing of a release is used that published.sh didn't check.
        self.assertNotIn("gh release download", self.text)

    def test_the_runtime_is_only_left_out_of_the_first_trial(self):
        self.assertNotIn("NoRuntimeYet", "\n".join(self.jobs["check"]))
        self.assertEqual("\n".join(self.jobs["trial"]).count("-NoRuntimeYet:(-not $named)"), 1)
        script = (ROOT / "packaging" / "winget" / "check.ps1").read_text(encoding="utf-8")
        self.assertNotIn("not tried", script)
        self.assertRegex(script, r"\$found -ge \$least\) \{ throw")

    def test_nothing_can_write_to_this_repository(self):
        self.assertNotRegex(self.text, r":\s*write\b")
        self.assertNotIn("write-all", self.text)


if __name__ == "__main__":
    unittest.main()
