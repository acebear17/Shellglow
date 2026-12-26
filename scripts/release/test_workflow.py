# SPDX-License-Identifier: GPL-3.0-only
"""The order of the release workflow's jobs, read from its text: nothing is built before the dependencies are checked."""
import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
WORKFLOWS = ROOT / ".github" / "workflows"
DENY = "EmbarkStudios/cargo-deny-action@"
STATUS_FN = re.compile(r"\b(?:always|failure|cancelled|success)\s*\(", re.IGNORECASE)
NEEDS_SUCCESS = re.compile(
    r"^(?:needs\.([\w-]+)\.result\s*==\s*['\"]success['\"]|['\"]success['\"]\s*==\s*needs\.([\w-]+)\.result)$",
    re.IGNORECASE,
)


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


def job_condition(block):
    """The job-level `if:` expression of a job block, or None if the job has none."""
    for i, line in enumerate(block):
        if not (m := re.fullmatch(r"    if:\s*(.*?)\s*", line)):
            continue
        value = m[1]
        lines = [] if (not value or re.fullmatch(r"[>|](?:[+-]\d*|\d+[+-]?)?", value)) else [value]
        for item in block[i + 1:]:
            if not item.startswith("     "):
                break
            lines.append(item.strip())
        return " ".join(lines)
    return None


def strip_expr(expr):
    """Strip outer YAML quotes, `${{ ... }}` and balanced outer parentheses from an expression."""
    expr = expr.strip()
    if len(expr) >= 2 and expr[0] in "'\"" and expr[-1] == expr[0] and expr[0] not in expr[1:-1]:
        expr = expr[1:-1].strip()
    if expr.startswith("${{") and expr.endswith("}}"):
        expr = expr[3:-2].strip()
    while expr.startswith("(") and expr.endswith(")"):
        depth, quote, wraps = 0, None, True
        for i, ch in enumerate(expr):
            if quote:
                if ch == quote:
                    quote = None
            elif ch in "'\"":
                quote = ch
            elif ch == "(":
                depth += 1
            elif ch == ")":
                depth -= 1
                if depth == 0 and i < len(expr) - 1:
                    wraps = False
                    break
        if not wraps or depth != 0:
            break
        expr = expr[1:-1].strip()
    return expr


def split_top_level(expr, op):
    """Split `expr` on `op` (`&&` or `||`) outside parentheses and quotes."""
    parts, start, depth, quote, i = [], 0, 0, None, 0
    while i < len(expr):
        ch = expr[i]
        if quote:
            if ch == quote:
                quote = None
        elif ch in "'\"":
            quote = ch
        elif ch == "(":
            depth += 1
        elif ch == ")":
            depth -= 1
        elif depth == 0 and expr.startswith(op, i):
            parts.append(expr[start:i].strip())
            i += len(op)
            start = i
            continue
        i += 1
    parts.append(expr[start:].strip())
    return parts


def conjuncts(expr):
    """Every required top-level `&&` term of `expr` (stops at `||` and negation)."""
    expr = strip_expr(expr)
    if len(split_top_level(expr, "||")) > 1:
        return [expr]
    terms = split_top_level(expr, "&&")
    if len(terms) == 1:
        return terms
    out = []
    for term in terms:
        out.extend(conjuncts(term))
    return out


def preserves_gate(name, all_jobs, gated):
    """Whether `name`'s job-level `if:` still requires a gated dependency to succeed."""
    cond = job_condition(all_jobs.get(name, []))
    if not cond or not STATUS_FN.search(cond):
        return True
    direct = needs(all_jobs.get(name, []))
    gated_direct = {d.lower() for d in direct & gated}
    for term in conjuncts(cond):
        if re.fullmatch(r"success\s*\(\s*\)", term, re.IGNORECASE):
            return bool(gated_direct)
        if m := NEEDS_SUCCESS.fullmatch(term):
            dep = (m[1] or m[2]).lower()
            if dep in gated_direct:
                return True
    return False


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
        if any(re.match(rf"\s*(?:-\s+)?{key}:", line) or re.search(rf"[{{,]\s*{key}:", line) for line in check):
            found.append(f"`dependencies` has `{key}:`, so it doesn't run first, on its own, in every run")
    if any("secrets." in line for line in check):
        found.append("`dependencies` reads a secret")
    if "versions" not in needs(all_jobs.get("packages", [])):
        found.append("`packages` doesn't wait for `versions`")
    gated = {"dependencies"}
    changed = True
    while changed:
        changed = False
        for name in all_jobs:
            if name not in gated and (needs(all_jobs[name]) & gated) and preserves_gate(name, all_jobs, gated):
                gated.add(name)
                changed = True
    for name in sorted(set(all_jobs) - {"versions", "dependencies"}):
        if "dependencies" not in waits_for(all_jobs, name):
            found.append(f"`{name}` doesn't wait for `dependencies`")
        elif not preserves_gate(name, all_jobs, gated):
            found.append(f"`{name}` has an `if:` that can run when `dependencies` fails")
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

    def in_job(self, old, new, job="dependencies"):
        """The release workflow with the first `old` inside `job` replaced by `new`."""
        header = f"\n  {job}:\n"
        start = self.release.index(header)
        after = re.search(r"\n  [\w-]+:[ \t]*(?:#[^\n]*)?\n", self.release[start + len(header):])
        end = start + len(header) + after.start() if after else len(self.release)
        block = self.release[start:end]
        self.assertTrue(old in block, f"{old!r} isn't in the job `{job}`")
        return self.release[:start] + block.replace(old, new, 1) + self.release[end:]

    def test_a_check_that_can_be_ignored_or_narrowed_is_refused(self):
        narrowed = self.in_job('with: { rust-version:', 'with: { command: check advisories, rust-version:')
        self.assertIn("`dependencies` gives the action a `command`, so it checks less than `cargo deny check`",
                      problems(narrowed, self.ci))
        ignored = self.in_job("  dependencies:\n", "  dependencies:\n    continue-on-error: true\n")
        self.assertIn("`dependencies` may fail without stopping the release", problems(ignored, self.ci))
        trial_only = self.in_job("  dependencies:\n", "  dependencies:\n    if: github.event_name == 'push'\n")
        self.assertIn("`dependencies` has `if:`, so it doesn't run first, on its own, in every run",
                      problems(trial_only, self.ci))
        step_if = self.in_job(
            "        with: { rust-version:",
            "        if: github.event_name == 'push'\n        with: { rust-version:",
        )
        self.assertIn("`dependencies` has `if:`, so it doesn't run first, on its own, in every run",
                      problems(step_if, self.ci))
        dash_step_if = self.in_job(
            "      - uses: EmbarkStudios/",
            "      - if: github.event_name == 'push'\n        uses: EmbarkStudios/",
        )
        self.assertIn("`dependencies` has `if:`, so it doesn't run first, on its own, in every run",
                      problems(dash_step_if, self.ci))
        dep_job = jobs(self.release)["dependencies"]
        current_pin = next(u for u in setting(dep_job, "uses") if u.startswith(DENY))
        synthetic_pin = f"{DENY}{'0' * 40}" if not current_pin.endswith("0" * 40) else f"{DENY}{'1' * 40}"
        other_pin = self.in_job(current_pin, synthetic_pin)
        self.assertTrue(any("the job `deny` of ci.yml" in p for p in problems(other_pin, self.ci)))
        self.assertEqual(problems(other_pin, self.ci.replace(current_pin, synthetic_pin)), [])
        current_rust = setting(dep_job, "rust-version")[0]
        synthetic_rust = "0.0.0" if current_rust != "0.0.0" else "0.0.1"
        other_rust = self.in_job(current_rust, synthetic_rust)
        self.assertIn("`dependencies` installs another Rust than the job `deny` of ci.yml",
                      problems(other_rust, self.ci))
        self.assertEqual(problems(other_rust, self.ci.replace(current_rust, synthetic_rust)), [])

    def test_a_downstream_condition_that_overrides_the_gate_is_refused(self):
        for job, condition in (
            ("packages", "always()"),
            ("packages", '"always()"'),
            ("packages", "${{ always() }}"),
            ("packages", "${{\n      always() }}"),
            ("packages", "\n      always()"),
            ("packages", ">-\n      always()"),
            ("packages", "failure()"),
            ("packages", "success() || failure()"),
            ("packages", "always() || needs.dependencies.result == 'success'"),
            ("packages", "always() && (needs.dependencies.result == 'success' || github.event_name == 'push')"),
            ("packages", "always() && needs.dependencies.result != 'failure'"),
            ("packages", "always() && needs.versions.result == 'success'"),
            ("sign", "!cancelled()"),
            ("sign", "always() && needs.dependencies.result == 'success'"),
            ("publish", "always() && github.event_name == 'push'"),
        ):
            with self.subTest(job=job, condition=condition):
                if job == "publish":
                    mutated = self.in_job("    if: github.event_name == 'push'\n",
                                          f"    if: {condition}\n", job=job)
                else:
                    mutated = self.in_job(f"  {job}:\n", f"  {job}:\n    if: {condition}\n", job=job)
                self.assertIn(f"`{job}` has an `if:` that can run when `dependencies` fails",
                              problems(mutated, self.ci))

    def test_a_downstream_condition_that_still_requires_dependencies_succeeds(self):
        self.assertIn("    if: github.event_name == 'push'\n", self.release)
        for job, condition in (
            ("packages", "always() && needs.dependencies.result == 'success'"),
            ("packages", "${{ always() && needs.dependencies.result == 'success' }}"),
            ("packages", "${{\n      always() && needs.dependencies.result == 'success' }}"),
            ("packages", "success() && github.event_name == 'push'"),
            ("assemble", "always() && needs.packages.result == 'success'"),
        ):
            with self.subTest(job=job, condition=condition):
                mutated = self.in_job(f"  {job}:\n", f"  {job}:\n    if: {condition}\n", job=job)
                self.assertEqual(problems(mutated, self.ci), [])

    def test_needs_reads_every_form(self):
        self.assertEqual(needs(["    needs: a"]), {"a"})
        self.assertEqual(needs(["    needs: [a, b]"]), {"a", "b"})
        self.assertEqual(needs(["    needs:", "      - a", "      - b", "    runs-on: x"]), {"a", "b"})
        self.assertEqual(needs(["    runs-on: x"]), set())


if __name__ == "__main__":
    unittest.main()
