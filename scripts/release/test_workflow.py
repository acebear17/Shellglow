# SPDX-License-Identifier: GPL-3.0-only
"""The order of the release workflow's jobs, read from its text: nothing is built before the dependencies are checked."""
import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
WORKFLOWS = ROOT / ".github" / "workflows"
DENY = "EmbarkStudios/cargo-deny-action@"


def jobs(text):
    """Each job of a workflow by name, with the lines of its block. Comments and blank lines are left out."""
    found, name, inside = {}, None, False
    for line in text.splitlines():
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        if not line.startswith(" "):
            inside, name = line.rstrip() == "jobs:", None
        elif inside and (m := re.fullmatch(r"  ([\w-]+):\s*", line)):
            name = m[1]
            found[name] = []
        elif inside and name:
            found[name].append(line.split(" #", 1)[0])
    return found


def needs(block):
    """The jobs a job waits for: `needs: a`, `needs: [a, b]` or a list below it."""
    for i, line in enumerate(block):
        if not (m := re.fullmatch(r"    needs:\s*(.*?)\s*", line)):
            continue
        if m[1].startswith("["):
            return {n.strip() for n in m[1].strip("[]").split(",") if n.strip()}
        if m[1]:
            return {m[1]}
        below = set()
        for item in block[i + 1:]:
            if not (step := re.fullmatch(r"      - ([\w-]+)\s*", item)):
                break
            below.add(step[1])
        return below
    return set()


def waits_for(all_jobs, name, seen=None):
    """Every job `name` waits for, directly or through others."""
    seen = set() if seen is None else seen
    for other in needs(all_jobs.get(name, [])) - seen:
        seen.add(other)
        waits_for(all_jobs, other, seen)
    return seen


def setting(block, key):
    """The values `key` is given in a job, in a block or in braces."""
    return [m[1].strip().strip('"') for line in block for m in re.finditer(rf"\b{key}:\s*([^,}}]+)", line)]


def problems(release, ci):
    """What keeps the release workflow from stopping before anything is built when `cargo deny check` fails."""
    found = []
    all_jobs, ci_jobs = jobs(release), jobs(ci)
    check = all_jobs.get("dependencies")
    if check is None:
        return ["there is no job `dependencies`"]
    uses = [u for u in setting(check, "uses") if u.startswith(DENY)]
    if not uses:
        found.append("`dependencies` doesn't use the cargo-deny action")
    pinned = [u for u in setting(ci_jobs.get("deny", []), "uses") if u.startswith(DENY)]
    if uses != pinned:
        found.append(f"`dependencies` uses {uses}, the job `deny` of ci.yml {pinned}")
    if setting(check, "rust-version") != setting(ci_jobs.get("deny", []), "rust-version"):
        found.append("`dependencies` installs another Rust than the job `deny` of ci.yml")
    if setting(check, "command"):
        found.append("`dependencies` gives the action a `command`, so it checks less than `cargo deny check`")
    if setting(check, "continue-on-error"):
        found.append("`dependencies` may fail without stopping the release")
    for key in ("if", "needs", "environment", "permissions"):
        if any(line.startswith(f"    {key}:") for line in check):
            found.append(f"`dependencies` has `{key}:`, so it doesn't run first, on its own, in every run")
    if any("secrets." in line for line in check):
        found.append("`dependencies` reads a secret")
    if "versions" not in needs(all_jobs.get("packages", [])):
        found.append("`packages` doesn't wait for `versions`")
    for name in sorted(set(all_jobs) - {"versions", "dependencies"}):
        if "dependencies" not in waits_for(all_jobs, name):
            found.append(f"`{name}` doesn't wait for `dependencies`")
    return found


class Release(unittest.TestCase):
    def setUp(self):
        self.release = (WORKFLOWS / "release.yml").read_text(encoding="utf-8")
        self.ci = (WORKFLOWS / "ci.yml").read_text(encoding="utf-8")

    def test_nothing_is_built_before_the_dependencies_are_checked(self):
        self.assertEqual(problems(self.release, self.ci), [])
        self.assertEqual(needs(jobs(self.release)["packages"]), {"versions", "dependencies"})

    def test_a_workflow_that_builds_without_waiting_is_refused(self):
        line = "    needs: [versions, dependencies]\n    uses: ./.github/workflows/packages.yml"
        self.assertTrue(line in self.release, "the job `packages` no longer starts as this test expects")
        found = problems(self.release.replace(line, line.replace(", dependencies", "")), self.ci)
        self.assertIn("`packages` doesn't wait for `dependencies`", found)
        self.assertIn("`publish` doesn't wait for `dependencies`", found)

    def in_job(self, old, new):
        """The release workflow with the first `old` in the job `dependencies` replaced by `new`."""
        start = self.release.index("\n  dependencies:\n")
        self.assertTrue(old in self.release[start:], f"{old!r} isn't in the job `dependencies`")
        return self.release[:start] + self.release[start:].replace(old, new, 1)

    def test_a_check_that_can_be_ignored_or_narrowed_is_refused(self):
        narrowed = self.in_job('with: { rust-version:', 'with: { command: check advisories, rust-version:')
        self.assertIn("`dependencies` gives the action a `command`, so it checks less than `cargo deny check`",
                      problems(narrowed, self.ci))
        ignored = self.in_job("  dependencies:\n", "  dependencies:\n    continue-on-error: true\n")
        self.assertIn("`dependencies` may fail without stopping the release", problems(ignored, self.ci))
        trial_only = self.in_job("  dependencies:\n", "  dependencies:\n    if: github.event_name == 'push'\n")
        self.assertIn("`dependencies` has `if:`, so it doesn't run first, on its own, in every run",
                      problems(trial_only, self.ci))
        other_pin = self.in_job("cargo-deny-action@bb119f768ea239e765aeaef5769558d4f21213aa",
                                "cargo-deny-action@0000000000000000000000000000000000000000")
        self.assertTrue(any("the job `deny` of ci.yml" in p for p in problems(other_pin, self.ci)))

    def test_needs_reads_every_form(self):
        self.assertEqual(needs(["    needs: a"]), {"a"})
        self.assertEqual(needs(["    needs: [a, b]"]), {"a", "b"})
        self.assertEqual(needs(["    needs:", "      - a", "      - b", "    runs-on: x"]), {"a", "b"})
        self.assertEqual(needs(["    runs-on: x"]), set())


if __name__ == "__main__":
    unittest.main()
