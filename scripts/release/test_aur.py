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
import tarfile
import tempfile
import unittest
import unittest.mock
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path

import aur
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
        self.assertTrue(recipe.startswith("# Maintainer: "))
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
        self.assertEqual(aur.listed(lines, assets, "0.10.0"), {name: A, other: B})
        self.refused("isn't the file", aur.listed, lines, {**assets, other: f"sha256:{A}"}, "0.10.0")
        self.refused("isn't the file", aur.listed, lines, {name: f"sha256:{A}"}, "0.10.0")
        self.refused("doesn't list", aur.listed, lines, assets, "0.10.1")
        self.refused("isn't one file's", aur.listed, lines + b"x\n", assets, "0.10.0")

    def archive(self, commit, files, version=VERSION):
        path = self.folder / "source.tar.gz"
        with tarfile.open(path, "w:gz", format=tarfile.PAX_FORMAT, pax_headers={"comment": commit}) as tar:
            for name, data in files.items():
                member = tarfile.TarInfo(f"Shellglow-{version}/{name}")
                member.size = len(data)
                tar.addfile(member, io.BytesIO(data))
        return path

    def test_the_source_is_the_tag_s_commit(self):
        files = {aur.RECIPE: RECIPE.encode(), "LICENSE": b"l", "crates/shellglow-ui/Cargo.toml": b"c",
                 "assets/fonts/OFL-A.txt": b"f", "assets/fonts/A.ttf": b"-", "README.md": b"-"}
        found = aur.unpack(self.archive("1" * 40, files), VERSION, "1" * 40)
        self.assertEqual(set(found), set(files) - {"assets/fonts/A.ttf", "README.md"})
        self.refused("is of commit 1111", aur.unpack, self.archive("1" * 40, files), VERSION, "2" * 40)
        del files["LICENSE"]
        self.refused("has no LICENSE", aur.unpack, self.archive("1" * 40, files), VERSION, "1" * 40)

    def test_a_release_without_a_key_is_only_a_trial(self):
        files = {aur.RECIPE: RECIPE.encode(), "LICENSE": b"l", "crates/shellglow-ui/Cargo.toml": b"c",
                 "THIRD-PARTY-NOTICES.txt": b"n"}
        archive = self.archive("1" * 40, files)
        x86_64, aarch64 = aur.names(VERSION).values()
        (self.folder / "SHA256SUMS").write_text(f"{A}  {x86_64}\n{B}  {aarch64}\n", encoding="utf-8")
        known = self.folder / "release.json"
        known.write_text(aur.json.dumps({"tag": f"v{VERSION}", "commit": "1" * 40,
                                         "assets": {x86_64: f"sha256:{A}", aarch64: f"sha256:{B}"}}), encoding="utf-8")
        out, tree = self.folder / "recipes", self.folder / "tree"
        args = ["render", "--release", str(known), "--files", str(self.folder), "--out", str(out), "--tree", str(tree)]
        saved = os.environ.pop("SHELLGLOW_RELEASE_KEY", None)
        if saved is not None:
            self.addCleanup(os.environ.__setitem__, "SHELLGLOW_RELEASE_KEY", saved)
        with redirect_stdout(io.StringIO()), redirect_stderr(io.StringIO()) as said:
            self.assertEqual(aur.main(args), 1)
            self.assertIn("SHELLGLOW_RELEASE_KEY isn't set", said.getvalue())
            self.assertFalse(out.exists())
            self.assertEqual(aur.main([*args, "--trial"]), 0)
        self.assertIn(hashlib.sha256(archive.read_bytes()).hexdigest(),
                      (out / "shellglow" / "PKGBUILD").read_text(encoding="utf-8"))
        self.assertEqual((out / "shellglow-bin" / "LICENSE").read_bytes(), b"l")
        self.assertEqual((tree / "THIRD-PARTY-NOTICES.txt").read_bytes(), b"n")

    def test_a_fix_of_the_programs_package_needs_no_recipe_of_the_source(self):
        # The version is out, and main's recipe is of the next one already: only the source package has to wait.
        old = "0.0.1"
        files = {aur.RECIPE: b"pkgver=0.0.1", "LICENSE": b"l", "crates/shellglow-ui/Cargo.toml": b"c"}
        self.archive("1" * 40, files, old)
        x86_64, aarch64 = aur.names(old).values()
        (self.folder / "SHA256SUMS").write_text(f"{A}  {x86_64}\n{B}  {aarch64}\n", encoding="utf-8")
        known = self.folder / "release.json"
        known.write_text(aur.json.dumps({"tag": f"v{old}", "commit": "1" * 40,
                                         "assets": {x86_64: f"sha256:{A}", aarch64: f"sha256:{B}"}}), encoding="utf-8")
        out = self.folder / "recipes"
        args = ["render", "--release", str(known), "--files", str(self.folder), "--out", str(out), "--trial",
                "--tree", str(self.folder / "tree"), "--pkgrel", "2"]
        with unittest.mock.patch.dict(os.environ, {"SHELLGLOW_RELEASE_KEY": ""}), \
                redirect_stdout(io.StringIO()), redirect_stderr(io.StringIO()) as said:
            self.assertEqual(aur.main([*args, "--package", "shellglow-bin"]), 0, said.getvalue())
            self.assertEqual([p.name for p in out.iterdir()], ["shellglow-bin"])
            self.assertEqual(aur.main([*args, "--package", "shellglow"]), 1)
            self.assertIn(f"is the recipe of {VERSION}, not of {old}", said.getvalue())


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
        self.assertEqual(self.git("-C", bare, "log", "-1", "--format=%s", "master"), "Update to 0.10.0-1")

    def test_nothing_goes_back_and_nothing_changes_under_its_number(self):
        self.publish("--first", version="0.10.0", pkgrel=2)
        for recipe, words in (({"version": "0.9.0"}, "nothing goes back"), ({"version": "0.10.0"}, "nothing goes back"),
                              ({"version": "0.10.0", "pkgrel": 2, "depends": ["other"]}, "a higher pkgrel")):
            code, said = self.publish(**recipe)
            self.assertEqual((code, self.commits()), (1, 1), said)
            self.assertIn(words, said)
        code, said = self.publish(version="0.10.0", pkgrel=3, depends=["other"])
        self.assertEqual((code, self.commits()), (0, 2), said)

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
        self.assertEqual(job_condition(self.jobs["publish"]), "needs.prepare.outputs.publish == 'true'")
        self.assertIn("github.ref == 'refs/heads/main'", WORKFLOW)
        self.assertIn("vars.AUR_PUBLISH == 'true'", WORKFLOW)
        # The job with the key runs none of the recipe: no Arch container, no makepkg.
        self.assertEqual([line for line in self.jobs["publish"] if re.search(r"makepkg|docker|check\.sh|run\.sh", line)], [])

    def test_no_job_can_write_to_this_repository(self):
        self.assertEqual(re.findall(r":\s*write\b", WORKFLOW), [])


if __name__ == "__main__":
    unittest.main()
