# SPDX-License-Identifier: GPL-3.0-only
"""The AUR's recipes (aur.py), what sends them (packaging/aur/publish.sh, to a folder instead of the AUR), and the
workflow that runs both, read as text."""
import base64
import hashlib
import io
import os
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import unittest
import unittest.mock
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "packaging" / "aur"))
import aur
import contents
from test_workflow import job_condition, jobs, needs, setting

ROOT = aur.ROOT
PUBLISH = ROOT / "packaging" / "aur" / "publish.sh"
RECIPE = (ROOT / aur.RECIPE).read_text(encoding="utf-8")
TEMPLATE = aur.TEMPLATE.read_text(encoding="utf-8")
WORKFLOW = (ROOT / ".github" / "workflows" / "aur.yml").read_text(encoding="utf-8")
# The version the recipe in the repository is for, whichever that is.
VERSION = re.search(r"^pkgver=(.*)$", RECIPE, re.MULTILINE)[1]
A, B = "a" * 64, "b" * 64


def release(tag, draft=False, prerelease=False):
    return {"tag_name": tag, "draft": draft, "prerelease": prerelease, "assets": []}


def sums(version=VERSION):
    x86_64, aarch64 = aur.names(version).values()
    return {x86_64: A, aarch64: B}


def array(recipe, name):
    """The words of a Bash array of a recipe."""
    found = re.search(rf"^{name}=\((.*?)\)\n(?=\S)", recipe, re.MULTILINE | re.DOTALL)
    return re.findall(r"'([^']*)'|\"([^\"]*)\"", found[1]) if found else []


def write(folder, package, version=VERSION, pkgrel=1, **changed):
    """A finished recipe, with the .SRCINFO makepkg writes for it. `changed` replaces or adds names there."""
    folder = folder / package
    folder.mkdir(parents=True, exist_ok=True)
    recipe = (aur.source_recipe(RECIPE.replace(VERSION, version), version, pkgrel, A) if package == "shellglow"
              else aur.bin_recipe(TEMPLATE, version, pkgrel, sums(version)))
    info = {"pkgver": [version], "pkgrel": [str(pkgrel)], "url": [aur.URL], "arch": list(aur.ARCHES),
            "license": ["GPL-3.0-only"], "depends": ["fontconfig", "glibc"], "options": ["!debug"], **aur.sources(package, version)}
    if package == "shellglow":
        info["sha256sums"] = [A]
    else:
        info |= {"provides": [f"shellglow={version}"], "conflicts": ["shellglow"],
                 "sha256sums_x86_64": [A], "sha256sums_aarch64": [B]}
    info |= changed
    lines = [f"pkgbase = {package}"] + [f"\t{name} = {v}" for name, values in info.items() for v in values]
    (folder / ".SRCINFO").write_text("\n".join([*lines, "", f"pkgname = {package}", ""]), encoding="utf-8")
    (folder / "PKGBUILD").write_text(recipe, encoding="utf-8")
    (folder / "LICENSE").write_text("the licence\n", encoding="utf-8")
    return folder


class Folder(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.folder = Path(temporary.name)

    def refused(self, words, call, *args, **kwargs):
        with self.assertRaises(aur.Refused) as caught, redirect_stdout(io.StringIO()):
            call(*args, **kwargs)
        self.assertIn(words, str(caught.exception))


class Select(Folder):
    def test_only_the_newest_stable_release(self):
        releases = [release("v0.9.0"), release("v0.10.0"), release("v0.11.0", draft=True),
                    release("v0.12.0-rc.1", prerelease=True), release("v0.13.0", prerelease=True),
                    # Somebody forgot the mark: the name still says what it is.
                    release("v0.14.0-rc.1"), release("nightly")]
        self.assertEqual(aur.pick(releases)["tag_name"], "v0.10.0")
        self.assertEqual(aur.pick(releases, "v0.10.0")["tag_name"], "v0.10.0")
        for tag, words in (("v0.9.0", "older than v0.10.0"), ("v0.11.0", "is a draft"), ("v0.13.0", "is a pre-release"),
                           ("v0.14.0-rc.1", "is a pre-release"), ("v0.15.0", "there is no release")):
            self.refused(words, aur.pick, releases, tag)
        self.refused("no stable release", aur.pick, [release("v1.0.0-rc.1", prerelease=True)])

    def due(self, published, pkgrel=1, first=False):
        with redirect_stdout(io.StringIO()) as said:
            return aur.due(published, list(aur.PACKAGES), "0.10.0", pkgrel, first), said.getvalue()

    def test_what_the_aur_has_already_is_left_out(self):
        both = {"shellglow": "0.9.0-3", "shellglow-bin": "0.9.0-1"}
        self.assertEqual(self.due(both)[0], ["shellglow", "shellglow-bin"])
        self.assertEqual(self.due({**both, "shellglow": "0.10.0-1"})[0], ["shellglow-bin"], "the other one failed")
        # A packaging fix published by hand isn't undone by the next scheduled run.
        self.assertEqual(self.due({"shellglow": "0.10.0-2", "shellglow-bin": "0.10.0-1"})[0], [])
        self.assertEqual(self.due({"shellglow": "0.10.0-1", "shellglow-bin": "0.10.0-1"}, pkgrel=2)[0],
                         ["shellglow", "shellglow-bin"])

    def test_nothing_goes_back(self):
        for version in ("0.10.1-1", "1.0.0-1"):
            self.refused("nothing goes back", aur.due, {"shellglow": version}, ["shellglow"], "0.10.0", 1, False)
        for version in ("1:0.1.0-1", "0.9.0.r3-1", "0.9.0-1.1"):
            self.refused("look at it by hand", aur.due, {"shellglow": version}, ["shellglow"], "0.10.0", 1, False)

    def test_a_name_is_only_taken_when_asked_to(self):
        packages, said = self.due({})
        self.assertEqual(packages, [])
        self.assertIn("::warning::shellglow isn't in the AUR yet", said)
        self.assertEqual(self.due({}, first=True)[0], ["shellglow", "shellglow-bin"])


class Render(Folder):
    def test_the_release_s_recipe_keeps_everything_but_its_number_and_sum(self):
        recipe = aur.source_recipe(RECIPE, VERSION, 1, A)
        self.assertTrue(recipe.startswith("# Maintainer: acebear17 <packages@shellglow.dev>\n"))
        self.assertIn(f"\nsha256sums=('{A}')\n", recipe)
        kept = [line for line in RECIPE.splitlines() if not re.search("SKIP|Filled in|^options=|^depends=", line)]
        self.assertEqual([line for line in kept if line not in recipe.splitlines()], [])
        self.assertLessEqual(set(array(RECIPE, "depends")), set(array(recipe, "depends")))
        self.assertIn("\npkgrel=3\n", aur.source_recipe(RECIPE, VERSION, 3, A))

    def test_no_debug_package_is_made(self):
        for options in ("('!lto')", "('!lto' '!debug')"):
            recipe = aur.source_recipe(re.sub(r"(?m)^options=.*$", f"options={options}", RECIPE), VERSION, 1, A)
            self.assertIn("\noptions=('!lto' '!debug')\n", recipe)
        self.assertIn("'!debug'", TEMPLATE)

    def test_the_icon_s_folder_belongs_to_a_package_it_depends_on(self):
        for depends in ("('fontconfig')", "('fontconfig'\n         'hicolor-icon-theme')"):
            recipe = aur.source_recipe(re.sub(r"(?m)^depends=.*$", f"depends={depends}", RECIPE), VERSION, 1, A)
            self.assertEqual(array(recipe, "depends"), [("fontconfig", ""), ("hicolor-icon-theme", "")])

    def test_a_recipe_that_changed_its_shape_is_refused(self):
        self.refused("not of 99.0.0", aur.source_recipe, RECIPE, "99.0.0", 1, A)
        for old, new, words in (
            ("sha256sums=('SKIP')", "sha256sums=('SKIP' 'SKIP')", "sha256sums"),
            ("sha256sums=('SKIP')", "b2sums=('SKIP')", "sha256sums"),
            ("$url/archive/", "https://example.org/", "the archive in source"),
            ("pkgrel=1", "pkgrel=1\npkgrel=1", "pkgrel"),
            ("options=(", "md5sums=('SKIP')\noptions=(", "'SKIP'"),
        ):
            self.assertIn(old, RECIPE)
            self.refused(words, aur.source_recipe, RECIPE.replace(old, new), VERSION, 1, A)

    def test_the_release_s_programs(self):
        recipe = aur.bin_recipe(TEMPLATE, "0.10.0", 2, sums("0.10.0"))
        for line in ("pkgver=0.10.0", "pkgrel=2", f"sha256sums_x86_64=('{A}')", f"sha256sums_aarch64=('{B}')"):
            self.assertIn(f"\n{line}\n", recipe)
        self.refused("found 0 times", aur.bin_recipe, TEMPLATE.replace("@SHA256_AARCH64@", B), "0.10.0", 1,
                     sums("0.10.0"))

    def test_both_recipes_say_the_same_of_the_same_program(self):
        for name in ("arch", "license", "optdepends"):
            self.assertTrue(array(RECIPE, name), name)
            self.assertEqual(array(TEMPLATE, name), array(RECIPE, name), name)
        for name in ("pkgdesc", "url"):
            line = re.search(rf"^{name}=.*$", RECIPE, re.MULTILINE)[0]
            self.assertIn(f"\n{line}\n", TEMPLATE)
        # Arch split gcc-libs: the programs need libgcc of it, and glibc.
        source = {("glibc", "") if d == ("gcc-libs", "") else d for d in array(RECIPE, "depends")}
        self.assertLessEqual(source, set(array(TEMPLATE, "depends")))

    def test_the_signature_is_checked(self):
        pem = self.folder / "key.pem"
        run = lambda *args: subprocess.run(["openssl", *args], check=True, capture_output=True).stdout  # noqa: E731
        run("genpkey", "-algorithm", "ed25519", "-out", pem)
        public = base64.b64encode(run("pkey", "-in", pem, "-pubout", "-outform", "DER")[-32:]).decode()
        (self.folder / "sums").write_bytes(b"the sums\n")
        signature = base64.b64encode(
            run("pkeyutl", "-sign", "-inkey", pem, "-rawin", "-in", self.folder / "sums")).decode()
        aur.signed(b"the sums\n", signature, public)
        self.refused("isn't signed", aur.signed, b"other sums\n", signature, public)
        self.refused("isn't signed", aur.signed, b"the sums\n", signature, base64.b64encode(bytes(32)).decode())
        self.refused("32 bytes", aur.signed, b"the sums\n", signature, base64.b64encode(b"short").decode())
        self.refused("isn't base64", aur.signed, b"the sums\n", "?", public)

    def test_the_programs_are_the_ones_of_the_signed_list(self):
        name, other = aur.names("0.10.0").values()
        lines = f"{A}  {name}\n{B} *{other}\n".encode()
        assets = {name: f"sha256:{A}", other: f"sha256:{B}"}
        self.assertEqual(aur.listed(lines, assets, [name, other]), {name: A, other: B})
        self.refused("isn't the file", aur.listed, lines, {**assets, other: f"sha256:{A}"}, [name, other])
        self.refused("isn't the file", aur.listed, lines, {name: f"sha256:{A}"}, [name, other])
        self.refused("doesn't list", aur.listed, lines, assets, ["PKGBUILD"])
        self.refused("isn't one file's", aur.listed, lines + b"x\n", assets, [name])

    # What a release's source has, for these tests.
    SOURCE = {aur.RECIPE: RECIPE.encode(), "LICENSE": b"l", "crates/shellglow-ui/Cargo.toml": b"c",
              "THIRD-PARTY-NOTICES.txt": b"n", "assets/fonts/OFL-A.txt": b"f", "assets/fonts/A.ttf": b"-",
              # Git puts the folder `assets` after these two, and the folder's files in an order of their own.
              "assets.md": b"-", "assets-b": b"-", "run.sh": b"#!/bin/sh"}

    def git(self, *args):
        return subprocess.run(["git", "-C", self.folder / "source", *args], check=True, capture_output=True).stdout

    def archive(self, files, version=VERSION):
        """A release's source as GitHub packs it, and the name Git itself gives that tree."""
        if (self.folder / "source").exists():
            shutil.rmtree(self.folder / "source")
        for name, data in files.items():
            path = self.folder / "source" / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
        self.git("init", "--quiet")
        self.git("add", "--all")
        if "run.sh" in files:
            self.git("update-index", "--chmod=+x", "run.sh")
            link = subprocess.run(["git", "-C", self.folder / "source", "hash-object", "-w", "--stdin"], check=True,
                                  input=b"LICENSE", capture_output=True).stdout.decode().strip()
            self.git("update-index", "--add", "--cacheinfo", f"120000,{link},COPYING")
        tree = self.git("write-tree").decode().strip()
        path = self.folder / "source.tar.gz"
        path.write_bytes(self.git("archive", "--format=tar.gz", f"--prefix=Shellglow-{version}/", tree))
        return path, tree

    def repacked(self, path, change):
        """The archive with one thing changed, and the same commit written on it as before."""
        out = self.folder / "changed.tar.gz"
        with tarfile.open(path) as old, tarfile.open(out, "w:gz", format=tarfile.PAX_FORMAT,
                                                     pax_headers={"comment": "1" * 40}) as new:
            for member in old:
                data = old.extractfile(member).read() if member.isreg() else None
                for info, body in change(member, data):
                    info.size = len(body) if body is not None else 0
                    new.addfile(info, io.BytesIO(body) if body is not None else None)
        return out

    def test_the_source_is_what_the_tag_s_commit_holds(self):
        path, tree = self.archive(self.SOURCE)
        found = aur.unpack(path, VERSION, tree)
        self.assertEqual(set(found), {aur.RECIPE, "LICENSE", "crates/shellglow-ui/Cargo.toml",
                                      "THIRD-PARTY-NOTICES.txt", "assets/fonts/OFL-A.txt"})
        self.assertEqual(aur.unpack(self.repacked(path, lambda m, d: [(m, d)]), VERSION, tree), found)

        def info(name, **values):
            made = tarfile.TarInfo(f"Shellglow-{VERSION}/{name}")
            for key, value in values.items():
                setattr(made, key, value)
            return made

        def at(name, make):
            return lambda m, d: make(m, d) if m.name.endswith("/" + name) else [(m, d)]

        def mode(member, data):
            member.mode ^= 0o111
            return [(member, data)]

        tree_differs = "doesn't hold the files of the tag's commit"
        for what, change, words in (
            ("a comment in the recipe", at(aur.RECIPE, lambda m, d: [(m, d + b"# harmless\n")]), tree_differs),
            ("a file nothing here reads", at("assets-b", lambda m, d: [(m, b"+")]), tree_differs),
            ("a file more", at("LICENSE", lambda m, d: [(m, d), (info("build.rs"), b"x")]), tree_differs),
            ("a file less", at("assets.md", lambda m, d: []), tree_differs),
            ("a program that wasn't one", at("LICENSE", mode), tree_differs),
            ("a link elsewhere", at("COPYING", lambda m, d: [(info("COPYING", type=tarfile.SYMTYPE, linkname="/etc"),
                                                              None)]), tree_differs),
            ("a file twice", at("LICENSE", lambda m, d: [(m, d), (info("LICENSE"), b"other")]), "LICENSE twice"),
            ("a hard link", at("LICENSE", lambda m, d: [(m, d), (info("x", type=tarfile.LNKTYPE, linkname=m.name),
                                                                 None)]), "which is no file"),
            ("an empty folder", at("LICENSE", lambda m, d: [(m, d), (info("x", type=tarfile.DIRTYPE), None)]),
             "an empty folder: x"),
            ("a file outside", at("LICENSE", lambda m, d: [(m, d), (info("../../x"), b"x")]), "outside"),
            ("a file beside", at("LICENSE", lambda m, d: [(m, d), (tarfile.TarInfo("other"), b"x")]), "outside"),
        ):
            with self.subTest(what):
                self.refused(words, aur.unpack, self.repacked(path, change), VERSION, tree)
        path, tree = self.archive({n: d for n, d in self.SOURCE.items() if n != "LICENSE"})
        self.refused("has no LICENSE", aur.unpack, path, VERSION, tree)

    def rendered(self, *args, files=None, version=VERSION, immutable=True, recipe=None):
        """`render` of a release with these files, as (exit code, what it said, the packages it wrote)."""
        files = self.SOURCE if files is None else files
        _, tree = self.archive(files, version)
        listed = {**sums(version), "PKGBUILD": hashlib.sha256(recipe or files[aur.RECIPE]).hexdigest()}
        (self.folder / "SHA256SUMS").write_text("".join(f"{s}  {n}\n" for n, s in listed.items()), encoding="utf-8")
        known = self.folder / "release.json"
        known.write_text(aur.json.dumps({"id": 1, "tag": f"v{version}", "immutable": immutable, "commit": "1" * 40,
                                         "tree": tree, "assets": {n: f"sha256:{s}" for n, s in listed.items()}}),
                         encoding="utf-8")
        out = Path(tempfile.mkdtemp(dir=self.folder))
        self.tree = out / "tree"
        with redirect_stdout(io.StringIO()), redirect_stderr(io.StringIO()) as said:
            code = aur.main(["render", "--release", str(known), "--files", str(self.folder), "--out",
                             str(out / "recipes"), "--tree", str(self.tree), *args])
        self.made = out / "recipes"
        return code, said.getvalue(), sorted(p.name for p in self.made.glob("*"))

    def without_a_key(self):
        return unittest.mock.patch.dict(os.environ, {"SHELLGLOW_RELEASE_KEY": ""})

    def with_a_key(self):
        """The signature has a test of its own: here it is always right."""
        return unittest.mock.patch.multiple(aur, signed=lambda *_: None), unittest.mock.patch.dict(
            os.environ, {"SHELLGLOW_RELEASE_KEY": "x"})

    def test_a_release_without_a_key_is_only_a_trial(self):
        with self.without_a_key():
            for args in ((), ("--unsigned",), ("--trial",)):
                code, said, made = self.rendered(*args)
                self.assertEqual((code, made), (1, []), args)
                self.assertIn("SHELLGLOW_RELEASE_KEY isn't set", said)
            code, said, made = self.rendered("--trial", "--unsigned")
        self.assertEqual((code, made), (0, ["shellglow", "shellglow-bin"]), said)
        self.assertIn(hashlib.sha256((self.folder / "source.tar.gz").read_bytes()).hexdigest(),
                      (self.made / "shellglow" / "PKGBUILD").read_text(encoding="utf-8"))
        self.assertEqual((self.made / "shellglow-bin" / "LICENSE").read_bytes(), b"l")
        self.assertEqual((self.tree / "THIRD-PARTY-NOTICES.txt").read_bytes(), b"n")

    def test_the_recipe_is_the_signed_one(self):
        with self.without_a_key():
            for package in aur.PACKAGES:
                code, said, made = self.rendered("--trial", "--unsigned", "--package", package, recipe=b"another")
                self.assertEqual((code, made), (1, []), said)
                self.assertIn("isn't the PKGBUILD of the signed list", said)

    def test_only_a_release_with_all_its_texts_is_published(self):
        def but(*names, **changed):
            return {n: d for n, d in self.SOURCE.items() if n not in names} | changed

        (self.folder / "SHA256SUMS.sig").write_text("", encoding="utf-8")
        signed, key = self.with_a_key()
        with signed, key:
            for package in aur.PACKAGES:
                code, said, made = self.rendered("--package", package)
                self.assertEqual((code, made), (0, [package]), said)
                for files, immutable, words in (
                    (but("THIRD-PARTY-NOTICES.txt"), True, "it has no THIRD-PARTY-NOTICES.txt"),
                    (but(**{"THIRD-PARTY-NOTICES.txt": b"\n"}), True, "it has no THIRD-PARTY-NOTICES.txt"),
                    (but("assets/fonts/OFL-A.txt"), True, "it has no assets/fonts/*.txt"),
                    (self.SOURCE, False, "only an immutable release"),
                ):
                    with self.subTest(package=package, words=words):
                        code, said, made = self.rendered("--package", package, files=files, immutable=immutable)
                        self.assertEqual((code, made), (1, []), said)
                        self.assertIn(words, said)
                        # Still good for a trial.
                        self.assertEqual(self.rendered("--trial", "--package", package, files=files,
                                                       immutable=immutable)[0], 0)

    def test_a_fix_has_a_recipe_of_its_own_version(self):
        # The version is out, and main's recipe is of the next one already.
        old = "0.0.1"
        was = RECIPE.replace(f"pkgver={VERSION}", f"pkgver={old}")
        args = ("--trial", "--unsigned", "--pkgrel", "2", "--package")
        repairs = self.folder / "packaging" / "aur" / "repairs"
        repairs.mkdir(parents=True)
        with self.without_a_key(), unittest.mock.patch.multiple(aur, REPAIRS=repairs, ROOT=self.folder):
            render = lambda package: self.rendered(  # noqa: E731
                *args, package, files={**self.SOURCE, aur.RECIPE: was.encode()}, version=old)
            self.assertEqual(render("shellglow-bin")[::2], (0, ["shellglow-bin"]))
            code, said, _ = render("shellglow")
            self.assertEqual(code, 1)
            self.assertIn("packaging/aur/repairs/PKGBUILD-0.0.1, which isn't there", said)
            (repairs / "PKGBUILD-0.0.1").write_text(RECIPE, encoding="utf-8")
            self.assertIn(f"is the recipe of {VERSION}, not of {old}", render("shellglow")[1])
            (repairs / "PKGBUILD-0.0.1").write_text(was.replace("'wayland'", "'wayland' 'other'"), encoding="utf-8")
            self.assertEqual(render("shellglow")[::2], (0, ["shellglow"]))
            self.assertIn("'other'", (self.made / "shellglow" / "PKGBUILD").read_text(encoding="utf-8"))


class Gate(Folder):
    """What GitHub says of the environment with the key."""

    MAIN = [{"name": "main", "type": "branch"}]

    def environment(self, name="aur", **changed):
        return [{"name": "release"}, {
            "name": name, "can_admins_bypass": False,
            "protection_rules": [{"type": "required_reviewers", "reviewers": [{"type": "User"}]},
                                 {"type": "branch_policy"}], **changed}]

    def test_a_person_approves_and_only_main_publishes(self):
        aur.gated(self.environment(), self.MAIN)
        for environments, branches, words in (
            ([{"name": "release"}], self.MAIN, "there is no environment 'aur'"),
            (self.environment(protection_rules=[]), self.MAIN, "has no required reviewer"),
            (self.environment(protection_rules=[{"type": "required_reviewers", "reviewers": []}]), self.MAIN,
             "has no required reviewer"),
            (self.environment(can_admins_bypass=True), self.MAIN, "lets administrators skip"),
            (self.environment(), [], "isn't for the branch main alone"),
            (self.environment(), [*self.MAIN, {"name": "v*", "type": "tag"}], "isn't for the branch main alone"),
            (self.environment(), [{"name": "main", "type": "tag"}], "isn't for the branch main alone"),
        ):
            with self.subTest(words):
                self.refused(words, aur.gated, environments, branches)

    def test_another_workflow_asks_about_its_own_environment(self):
        asked = []

        def github(path):
            asked.append(path)
            return {"branch_policies": self.MAIN} if path.endswith("-policies") else {"environments": there}

        own = {"deployment_branch_policy": {"custom_branch_policies": True}}
        # This one is as it should be: it doesn't stand for the other.
        aurs = self.environment(**own)
        for there, code, words in (
            (aurs, 1, "there is no environment 'winget'"),
            (aurs + self.environment("winget", protection_rules=[], **own), 1, "'winget' has no required reviewer"),
            (aurs + self.environment("winget"), 1, "'winget' isn't for the branch main alone"),
            (aurs + self.environment("winget", **own), 0, "the environment 'winget' asks a person"),
        ):
            with self.subTest(words), unittest.mock.patch.object(aur, "ask_github", github), \
                    redirect_stdout(io.StringIO()) as out, redirect_stderr(io.StringIO()) as err:
                self.assertEqual(aur.main(["gate", "--environment", "winget"]), code)
                self.assertIn(words, out.getvalue() + err.getvalue())
        self.assertEqual(asked[-1], f"repos/{aur.REPOSITORY}/environments/winget/deployment-branch-policies")

    def test_it_is_only_a_word_in_a_trial(self):
        for args, code in ((["gate"], 1), (["gate", "--trial"], 0)):
            with unittest.mock.patch.object(aur, "ask_github", return_value={"environments": []}), \
                    redirect_stdout(io.StringIO()) as out, redirect_stderr(io.StringIO()) as err:
                self.assertEqual(aur.main(args), code)
            self.assertIn("there is no environment 'aur'", out.getvalue() + err.getvalue())

    def test_another_release_than_the_one_prepared_is_refused(self):
        there = {**release("v0.10.0"), "id": 1, "immutable": True, "assets": [{"name": "a", "digest": "sha256:1"}]}
        commit = {"sha": "1" * 40, "commit": {"tree": {"sha": "2" * 40}}}

        def select(there, commit, *args):
            with unittest.mock.patch.multiple(aur, github=lambda _: [there], ask_github=lambda _: commit), \
                    unittest.mock.patch.dict(os.environ, {"GITHUB_OUTPUT": ""}), \
                    redirect_stdout(io.StringIO()) as out, redirect_stderr(io.StringIO()) as err:
                return aur.main(["select", *args]), out.getvalue() + err.getvalue()

        code, said = select(there, commit)
        self.assertEqual(code, 0, said)
        expect = ["--expect", re.search(r"^release=([0-9a-f]{64})$", said, re.MULTILINE)[1]]
        self.assertEqual(select(there, commit, *expect)[0], 0)
        for other, at in (({**there, "id": 2}, commit), ({**there, "immutable": False}, commit),
                          ({**there, "assets": [{"name": "a", "digest": "sha256:2"}]}, commit),
                          (there, {**commit, "sha": "3" * 40}),
                          (there, {**commit, "commit": {"tree": {"sha": "3" * 40}}})):
            code, said = select(other, at, *expect)
            self.assertEqual(code, 1)
            self.assertIn("isn't what the recipes were made of", said)


class Contents(Folder):
    """An unpacked package against the release's source (packaging/aur/contents.py)."""

    def setUp(self):
        super().setUp()
        self.source, self.inside = self.folder / "source", self.folder / "inside"
        self.programs = ["shellglow", "shellglow-mcp", "shellglow-script-worker"]
        self.texts = {"LICENSE": "l", "THIRD-PARTY-NOTICES.txt": "n", "assets/fonts/OFL-A.txt": "a",
                      "assets/fonts/OFL-B.txt": "b"}
        for name, data in self.texts.items():
            self.put(self.source / name, data)
            self.put(self.inside / "usr/share/licenses/shellglow-bin" / name.removeprefix("assets/"), data)
        self.release_has(self.programs)
        for name in self.programs:
            self.put(self.inside / "usr/bin" / name, "x", 0o755)

    def put(self, path, data, mode=0o644):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(data, encoding="utf-8")
        path.chmod(mode)

    def release_has(self, programs):
        assets = "".join(f'{{ source = "target/release/{p}", dest = "/usr/bin/{p}", mode = "755" }},' for p in programs)
        self.put(self.source / "crates/shellglow-ui/Cargo.toml",
                 f'[package.metadata.generate-rpm]\nassets = [{assets} {{ source = "L", dest = "/usr/share/L" }}]\n')

    def problems(self, trial=False):
        return contents.problems("shellglow-bin", self.source, self.inside, trial)

    def test_a_whole_package(self):
        self.assertEqual(self.problems(), [])

    def test_a_text_that_is_missing_or_different(self):
        licences = self.inside / "usr/share/licenses/shellglow-bin"
        for name in ("THIRD-PARTY-NOTICES.txt", "LICENSE", "fonts/OFL-B.txt"):
            source = name.replace("fonts/", "assets/fonts/")
            words = f"the package lacks {source}, or has it with other words"
            kept = (licences / name).read_text(encoding="utf-8")
            for trial in (False, True):
                (licences / name).unlink()
                self.assertEqual(self.problems(trial), [words])
                self.put(licences / name, "changed")
                self.assertEqual(self.problems(trial), [words, f"shellglow-bin/{name} is no text of the release"])
                self.put(licences / name, kept)

    def test_a_release_without_notices_is_only_for_trials(self):
        (self.source / "THIRD-PARTY-NOTICES.txt").unlink()
        (self.inside / "usr/share/licenses/shellglow-bin/THIRD-PARTY-NOTICES.txt").unlink()
        self.assertEqual(self.problems(), ["the release has no THIRD-PARTY-NOTICES.txt"])
        self.assertEqual(self.problems(trial=True), [])

    def test_the_programs_are_all_there_and_no_others(self):
        worker = self.inside / "usr/bin/shellglow-script-worker"
        worker.chmod(0o644)
        self.assertEqual(self.problems(), ["shellglow-script-worker is no program"])
        worker.unlink()
        self.assertIn("its programs are", self.problems(trial=True)[0])
        # A release from before the worker.
        self.release_has(self.programs[:2])
        self.assertEqual(self.problems(), ["the release has no shellglow-script-worker"])
        self.assertEqual(self.problems(trial=True), [])
        self.put(self.inside / "usr/bin/other", "x", 0o755)
        self.assertIn("its programs are", self.problems(trial=True)[0])


class Check(Folder):
    def check(self, *args, **changed):
        with redirect_stdout(io.StringIO()):
            aur.check(write(self.folder, *args, **changed), VERSION, 1)

    def test_a_finished_recipe(self):
        for package in aur.PACKAGES:
            self.check(package)

    def test_one_that_isn_t_this_release_s_is_refused(self):
        for package, words, changed in (
            ("shellglow", "pkgver is", {"pkgver": ["99.0.0"]}),
            ("shellglow", "pkgrel is", {"pkgrel": ["2"]}),
            ("shellglow", "epoch is", {"epoch": ["1"]}),
            ("shellglow", "source is", {"source": ["https://example.org/a.tar.gz"]}),
            ("shellglow", "the sum of source is", {"sha256sums": ["SKIP"]}),
            ("shellglow", "the sum of source is", {"sha256sums": [B]}),
            ("shellglow", "depends on nothing", {"depends": []}),
            ("shellglow", "license is", {"license": []}),
            ("shellglow", "makes a debug package", {"options": ["!lto"]}),
            ("shellglow-bin", "provides is", {"provides": []}),
            ("shellglow-bin", "conflicts is", {"conflicts": []}),
            ("shellglow-bin", "replaces is", {"replaces": ["shellglow"]}),
            ("shellglow-bin", "install is", {"install": ["a.install"]}),
            ("shellglow-bin", "downloads more", {"source": ["https://example.org/more"]}),
            ("shellglow-bin", "the sum of source_aarch64 is", {"sha256sums_aarch64": []}),
        ):
            with self.subTest(package=package, changed=changed):
                self.refused(words, self.check, package, **changed)

    def test_a_recipe_that_changed_since_it_was_made_is_refused(self):
        folder = write(self.folder, "shellglow")
        with redirect_stdout(io.StringIO()):
            made = aur.check(folder, VERSION, 1)
            self.assertEqual(aur.check(folder, VERSION, 1, made), made)
        with open(folder / "PKGBUILD", "a", encoding="utf-8") as f:
            f.write("# one more line\n")
        self.refused("isn't the recipe that was made", aur.check, folder, VERSION, 1, made)

    def test_a_file_too_many_is_refused(self):
        folder = write(self.folder, "shellglow")
        (folder / "extra.install").write_text("", encoding="utf-8")
        self.refused("extra.install", aur.check, folder, VERSION, 1)


@unittest.skipUnless(shutil.which("git") and shutil.which("ssh-keygen") and os.name == "posix", "needs git and ssh")
class Publish(Folder):
    """publish.sh against folders that stand for the AUR's repositories."""

    def setUp(self):
        super().setUp()
        self.aur = self.folder / "aur"
        self.aur.mkdir()
        for package in aur.PACKAGES:
            self.git("init", "--quiet", "--bare", "--initial-branch=master", self.aur / f"{package}.git")
        subprocess.run(["ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", self.folder / "key"], check=True)
        self.key = (self.folder / "key").read_text(encoding="utf-8")

    def git(self, *args):
        return subprocess.run(["git", *args], check=True, capture_output=True, text=True).stdout.strip()

    def commits(self, package="shellglow"):
        return int(self.git("-C", self.aur / f"{package}.git", "rev-list", "--all", "--count"))

    def publish(self, *args, key=None, **recipe):
        folder = write(self.folder / "recipes", "shellglow", **recipe)
        temporary = self.folder / "temporary"
        temporary.mkdir(exist_ok=True)
        environment = {**os.environ, "AUR_SSH_PRIVATE_KEY": self.key if key is None else key,
                       "AUR_REMOTE": f"file://{self.aur}", "RUNNER_TEMP": str(temporary)}
        done = subprocess.run(["bash", PUBLISH, folder, *args], env=environment, capture_output=True, text=True)
        self.assertEqual(list(temporary.iterdir()), [], "the key or the clone is left behind")
        said = done.stdout + done.stderr
        self.assertNotIn(self.key.splitlines()[1], said)
        return done.returncode, said

    def test_first_then_again_then_the_next(self):
        code, said = self.publish(version="0.9.0")
        self.assertEqual((code, self.commits()), (1, 0), said)
        self.assertIn("isn't in the AUR yet", said)
        code, said = self.publish("--first", version="0.9.0")
        self.assertEqual((code, self.commits()), (0, 1), said)
        # Tried again, nothing is pushed.
        code, said = self.publish(version="0.9.0")
        self.assertEqual((code, self.commits()), (0, 1), said)
        self.assertIn("has 0.9.0-1 already", said)
        code, said = self.publish(version="0.10.0")
        self.assertEqual((code, self.commits()), (0, 2), said)
        bare = self.aur / "shellglow.git"
        self.assertEqual(self.git("-C", bare, "ls-tree", "--name-only", "master").split(), sorted(aur.FILES))
        self.assertEqual(self.git("-C", bare, "log", "-1", "--format=%B", "master"),
                         f"Update to 0.10.0-1\n\nRecipe-SHA256: {aur.digest(self.folder / 'recipes' / 'shellglow')}")
        # The address for packages, which the recipe names too.
        self.assertEqual(self.git("-C", bare, "log", "-1", "--format=%ae %ce", "master"),
                         "packages@shellglow.dev packages@shellglow.dev")

    def test_nothing_goes_back_and_nothing_changes_under_its_number(self):
        self.publish("--first", version="0.10.0", pkgrel=2)
        for recipe, words in (({"version": "0.9.0"}, "nothing goes back"), ({"version": "0.10.0"}, "nothing goes back"),
                              ({"version": "0.10.0", "pkgrel": 2, "depends": ["other"]}, "a higher pkgrel")):
            code, said = self.publish(**recipe)
            self.assertEqual((code, self.commits()), (1, 1), said)
            self.assertIn(words, said)
        code, said = self.publish(version="0.10.0", pkgrel=3, depends=["other"])
        self.assertEqual((code, self.commits()), (0, 2), said)

    # The name the workflow writes under: a change by hand may well have the same.
    NAME = ("-c", "user.name=acebear17", "-c", "user.email=packages@shellglow.dev")

    def by_hand(self, change, *message):
        """Somebody else's push to the package. Without a message it says what this script's commit said."""
        clone = Path(tempfile.mkdtemp(dir=self.folder)) / "clone"
        self.git("clone", "--quiet", self.aur / "shellglow.git", clone)
        change(clone)
        self.git("-C", clone, "add", "--all", "--force")
        self.git("-C", clone, *self.NAME, "commit", "--quiet",
                 *(message or ("-C", "HEAD")))
        self.git("-C", clone, "push", "--quiet", "origin", "HEAD:refs/heads/master")

    def test_nothing_is_replaced_that_this_script_didn_t_write(self):
        def edited(clone):
            with open(clone / "PKGBUILD", "a", encoding="utf-8") as f:
                f.write("# a line of somebody's\n")

        def linked(clone):
            (clone / "LICENSE").unlink()
            (clone / "LICENSE").symlink_to("PKGBUILD")

        said_so = ("-m", "Fix it")
        for what, change, message, words in (
            ("a file more", lambda c: (c / "maintainer.patch").write_text("x", encoding="utf-8"), said_so,
             "(maintainer.patch)"),
            ("a file in a folder", lambda c: ((c / "keys").mkdir(), (c / "keys" / "a").write_text("x")), said_so,
             "(keys/a)"),
            ("a file less", lambda c: (c / "LICENSE").unlink(), said_so, "(LICENSE)"),
            ("a link", linked, said_so, "something else than a plain file"),
            ("a program", lambda c: (c / "PKGBUILD").chmod(0o755), said_so, "something else than a plain file"),
            ("a line changed", edited, said_so, "was changed since"),
            ("a line changed under this script's words", edited, (), "was changed since"),
        ):
            with self.subTest(what):
                shutil.rmtree(self.aur / "shellglow.git")
                self.git("init", "--quiet", "--bare", "--initial-branch=master", self.aur / "shellglow.git")
                code, said = self.publish("--first", version="0.9.0")
                self.assertEqual(code, 0, said)
                ours = self.git("-C", self.aur / "shellglow.git", "rev-parse", "master")
                self.by_hand(change, *message)
                for version in ("0.9.0", "0.10.0"):
                    code, said = self.publish(version=version)
                    self.assertEqual((code, self.commits()), (1, 2), said)
                    self.assertIn(words, said)
                    self.assertIn("look at it by hand", said)
                # The way back in docs/dev/aur.md.
                clone = Path(tempfile.mkdtemp(dir=self.folder)) / "clone"
                self.git("clone", "--quiet", self.aur / "shellglow.git", clone)
                self.git("-C", clone, "rm", "-r", "--quiet", ".")
                self.git("-C", clone, "checkout", ours, "--", ".")
                self.git("-C", clone, *self.NAME, "commit", "--quiet",
                         "-C", ours)
                self.git("-C", clone, "push", "--quiet", "origin", "HEAD:refs/heads/master")
                code, said = self.publish(version="0.10.0")
                self.assertEqual((code, self.commits()), (0, 4), said)

    def test_somebody_else_s_package_is_left_alone(self):
        self.publish("--first", version="0.9.0", epoch=["1"])
        code, said = self.publish(version="0.10.0")
        self.assertEqual((code, self.commits()), (1, 1), said)
        self.assertIn("look at it by hand", said)

    def test_no_key_no_publication(self):
        for key, words in (("", "has no secret"), ("not a key", "can't be read")):
            code, said = self.publish("--first", key=key)
            self.assertEqual((code, self.commits()), (1, 0), said)
            self.assertIn(words, said)


@unittest.skipIf(Path("/.dockerenv").exists(), "this is a container")
class Host(Folder):
    def test_check_sh_changes_nobody_s_own_computer(self):
        done = subprocess.run(["bash", ROOT / "packaging/aur/check.sh", write(self.folder, "shellglow"), self.folder],
                              capture_output=True, text=True)
        self.assertEqual(done.returncode, 1)
        self.assertEqual(done.stdout, "::error::this is only for a throwaway container: use packaging/aur/run.sh\n")

    def test_run_sh_starts_nothing_on_somebody_s_own_computer(self):
        # A `docker` that says it was asked.
        (self.folder / "docker").write_text("#!/bin/sh\necho docker was asked\nexit 1\n", encoding="utf-8")
        (self.folder / "docker").chmod(0o755)
        for ci, words in (("", "only for a machine that is thrown away"), ("true", "docker was asked")):
            done = subprocess.run(["bash", ROOT / "packaging/aur/run.sh", self.folder, self.folder], text=True,
                                  capture_output=True,
                                  env={**os.environ, "CI": ci, "PATH": f"{self.folder}:{os.environ['PATH']}"})
            self.assertEqual(done.returncode, 1)
            self.assertIn(words, done.stdout)

    def test_the_arch_linux_it_runs_is_named_by_its_content(self):
        folder = ROOT / "packaging" / "aur"
        self.assertRegex((folder / "image").read_text(encoding="utf-8"),
                         r"(?m)^archlinux:base-devel@sha256:[0-9a-f]{64}$")
        for name in ("run.sh", "srcinfo.sh"):
            text = (folder / name).read_text(encoding="utf-8")
            self.assertIn('/image")', text)
            self.assertNotIn("archlinux:", text)


class HostKey(unittest.TestCase):
    def test_the_key_is_the_one_arch_announced(self):
        lines = [line for line in (ROOT / "packaging/aur/known_hosts").read_text(encoding="utf-8").splitlines()
                 if not line.startswith("#")]
        self.assertEqual(len(lines), 1)
        host, kind, data = lines[0].split()
        self.assertEqual((host, kind), ("aur.archlinux.org", "ssh-ed25519"))
        fingerprint = base64.b64encode(hashlib.sha256(base64.b64decode(data)).digest()).decode().rstrip("=")
        self.assertEqual(fingerprint, "RFzBCUItH9LZS0cKB5UE6ceAYhBD5C8GeOBip8Z11+4")

    def test_no_other_server_is_accepted(self):
        text = PUBLISH.read_text(encoding="utf-8")
        for option in ("-F /dev/null", "StrictHostKeyChecking=yes", "GlobalKnownHostsFile=/dev/null",
                       "UserKnownHostsFile='$here/known_hosts'", "HostKeyAlgorithms=ssh-ed25519", "UpdateHostKeys=no"):
            self.assertIn(option, text)
        self.assertNotIn("ssh-keyscan", text)


class Workflow(unittest.TestCase):
    def setUp(self):
        self.jobs = jobs(WORKFLOW)

    def test_the_key_is_only_in_the_job_that_publishes(self):
        self.assertEqual([n for n, block in self.jobs.items() if any("secrets." in line for line in block)], ["publish"])
        self.assertEqual([n for n, block in self.jobs.items() if setting(block, "environment")], ["publish"])
        self.assertEqual(setting(self.jobs["publish"], "environment"), ["aur"])

    def test_nothing_is_published_that_wasn_t_built_or_from_a_pull_request(self):
        self.assertEqual(needs(self.jobs["publish"]), {"prepare", "build"})
        # No always() or failure(): a job whose needs failed is skipped.
        self.assertEqual(job_condition(self.jobs["publish"]),
                         "needs.prepare.outputs.publish == 'true' && vars.AUR_PUBLISH == 'true'")
        self.assertIn("github.ref == 'refs/heads/main'", WORKFLOW)
        # The job with the key runs none of the recipe: no Arch container, no makepkg.
        self.assertEqual([line for line in self.jobs["publish"] if re.search(r"makepkg|docker|check\.sh|run\.sh", line)], [])

    def test_publishing_has_a_switch_of_its_own_and_asks_a_person(self):
        self.assertEqual(job_condition(self.jobs["prepare"]), "github.event_name != 'schedule' || "
                         "(vars.AUR_SCHEDULE == 'true' && vars.AUR_PUBLISH == 'true')")
        prepare, publish = ("\n".join(self.jobs[name]) for name in ("prepare", "publish"))
        # By hand too: a run that is to publish stops at once while the switch is off.
        self.assertIn("ALLOWED: ${{ vars.AUR_PUBLISH == 'true' }}", prepare)
        self.assertIn('[ "$PUBLISH" = false ] || [ "$ALLOWED" = true ] ||', prepare)
        self.assertLess(prepare.index("aur.py gate"), prepare.index("aur.py select"))
        # After the approval, before the key: all of it again, and the same release and recipe.
        before = publish[:publish.index("secrets.")]
        for words in ('[ "$ALLOWED" = true ] ||', "aur.py gate\n", '--expect "$RELEASE"', '--digest "$DIGEST"'):
            self.assertIn(words, before)

    def test_only_a_run_that_publishes_nothing_is_a_trial(self):
        trials = re.findall(r"TRIAL: (.*)", WORKFLOW)
        self.assertEqual(len(trials), 3)
        for trial in trials:
            self.assertRegex(trial, r"^\$\{\{ (steps\.mode|needs\.prepare)\.outputs\.publish != 'true' && "
                                    r"'--trial' \|\| '' \}\}$")
        self.assertEqual(re.findall(r"--(?:trial|unsigned)", "\n".join(self.jobs["publish"])), [])

    def test_no_job_can_write_to_this_repository(self):
        self.assertEqual(re.findall(r":\s*write\b", WORKFLOW), [])


if __name__ == "__main__":
    unittest.main()
