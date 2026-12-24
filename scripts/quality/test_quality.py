#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""The quality scripts tell what they should from what they shouldn't, and never take a broken measurement for a
good one: python3 -m unittest discover -s scripts/quality -p 'test_*.py'"""

import json
import os
import subprocess
import tempfile
import unittest
from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
from pathlib import Path
from unittest.mock import patch

import architecture
import coverage
import dependencies
import mutants
import stability
import translations
import usage


def quietly(do, *arguments):
    out, err = StringIO(), StringIO()
    with redirect_stdout(out), redirect_stderr(err):
        result = do(*arguments)
    return result, out.getvalue() + err.getvalue()


class Architecture(unittest.TestCase):
    def metadata(self, edges, features=None, declared=None):
        """A workspace from (crate, dependency, kind) edges; a name with `shellglow` in it is a crate of it."""
        names = sorted({n for a, b, _ in edges for n in (a, b)} | set(architecture.BOUNDARIES))
        return {
            "packages": [{"id": n, "name": n, "dependencies": [
                {"name": b, "kind": k, "features": (declared or {}).get((a, b), [])} for a, b, k in edges if a == n
            ]} for n in names],
            "workspace_members": [n for n in names if n.startswith("shellglow")],
            "resolve": {"nodes": [{"id": n, "features": (features or {}).get(n, []), "deps": [
                {"pkg": b, "dep_kinds": [{"kind": k}]} for a, b, k in edges if a == n]} for n in names]},
        }

    def rules(self, edges, **more):
        found = architecture.check_graph(architecture.Workspace(self.metadata(edges, **more)))
        return sorted((f.rule, f.subject) for f in found)

    def test_what_the_adrs_allow_passes(self):
        self.assertEqual(self.rules([
            ("shellglow-ui", "shellglow-core", None), ("shellglow-ui", "slint", None),
            ("shellglow-mcp", "shellglow-core", None), ("shellglow-core", "shellglow-policy", None),
            ("shellglow-editor", "shellglow-osbind", None), ("shellglow-osbind", "windows-sys", None),
        ]), [])

    def test_a_boundary_crossed_through_another_crate_is_found(self):
        self.assertEqual(self.rules([("shellglow-mcp", "shellglow-x", None), ("shellglow-x", "shellglow-ui", None)]),
                         [("crate-boundary", "shellglow-mcp -> shellglow-ui")])

    def test_the_editor_knows_nothing_of_the_rest(self):
        self.assertEqual(self.rules([("shellglow-editor", "shellglow-policy", None)]),
                         [("crate-boundary", "shellglow-editor -> shellglow-policy")])

    def test_core_has_no_window_but_its_tests_may(self):
        self.assertEqual(self.rules([("shellglow-core", "x", None), ("x", "i-slint-core", None)]),
                         [("headless", "shellglow-core -> i-slint-core")])
        self.assertEqual(self.rules([("shellglow-core", "slint", "dev")]), [])

    def test_windows_is_called_through_osbind_only(self):
        self.assertEqual(self.rules([("shellglow-core", "windows-sys", None)]),
                         [("unsafe-bindings", "shellglow-core -> windows-sys")])

    def test_test_tools_are_not_shipped(self):
        self.assertEqual(self.rules([("shellglow-core", "tokio", None)],
                                    declared={("shellglow-core", "tokio"): ["test-util"]}),
                         [("test-code-shipped", "shellglow-core -> tokio test-util")])

    def test_features(self):
        edges = [("shellglow-ui", "slint", None), ("shellglow-core", "log", None)]
        self.assertEqual(self.rules(edges, features={"slint": ["renderer-skia"], "log": ["max_level_off"]}),
                         [("feature-refused", "slint/renderer-skia"),
                          ("feature-required", "log/release_max_level_off")])

    def test_what_a_crate_has_for_the_others_is_named_by_it_alone(self):
        self.assertEqual(self.rules([("shellglow-core", "mlua", None), ("shellglow-ui", "russh", "build")]),
                         [("crate-ownership", "shellglow-core -> mlua"), ("crate-ownership", "shellglow-ui -> russh")])
        self.assertEqual(self.rules([("shellglow-script", "mlua", None), ("shellglow-core", "russh", None),
                                     ("shellglow-mcp", "rmcp", None), ("shellglow-ui", "rusqlite", "dev")]), [])

    def test_a_rule_about_a_crate_that_is_gone_is_found(self):
        with patch.dict(architecture.OWNERS, {"x": ("shellglow-gone", "ADR 1")}):
            self.assertEqual(self.rules([]), [("crate-ownership", "shellglow-gone")])

    def test_crates_that_need_each_other_are_named_once(self):
        circles = lambda *edges: architecture.Workspace(self.metadata(edges)).circles()
        self.assertEqual(circles(("shellglow-ui", "shellglow-core", None), ("shellglow-core", "serde", None)), [])
        self.assertEqual(circles(("shellglow-mcp", "shellglow-core", None), ("shellglow-core", "shellglow-policy", None),
                                 ("shellglow-policy", "shellglow-mcp", "dev")),
                         [["shellglow-core", "shellglow-policy", "shellglow-mcp", "shellglow-core"]])

    def test_only_what_was_accepted_passes_and_each_failure_says_why_and_how(self):
        failures = [architecture.Failure("r", n, "Cargo.toml", "ADR 1", "do this") for n in ("old", "new")]
        bad, said = quietly(architecture.report, failures, {("r", "old"): "#1"})
        self.assertEqual(bad, 1)
        for words in ("r: new", "Cargo.toml", "ADR 1", "do this", "accepted: r: old: #1"):
            self.assertIn(words, said)


class ArchitectureOfAWorkspace(unittest.TestCase):
    """The program itself, over what cargo says of a small workspace."""

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.crates = sorted(architecture.BOUNDARIES)
        lints = "".join(f'{lint} = "deny"\n' for lint in sorted(architecture.DENIED_LINTS))
        self.write("Cargo.toml", f'[workspace]\nresolver = "2"\nmembers = ["crates/*"]\nexclude = ["mlua"]\n[workspace.lints.clippy]\n{lints}')
        self.write("mlua/Cargo.toml", '[package]\nname = "mlua"\nversion = "0.1.0"\n')
        self.write("mlua/src/lib.rs", "// SPDX-License-Identifier: GPL-3.0-only\n")
        for crate in self.crates:
            self.crate(crate)
        subprocess.run(["git", "init", "--quiet"], cwd=self.root, check=True)

    def write(self, name, text):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, "utf-8", newline="\n")

    def crate(self, name, dependencies="", head="// SPDX-License-Identifier: GPL-3.0-only\n#![forbid(unsafe_code)]\n"):
        self.write(f"crates/{name}/Cargo.toml", f'[package]\nname = "{name}"\nversion = "0.1.0"\nlicense = "GPL-3.0-only"\n'
                                                f'[lints]\nworkspace = true\n{dependencies}')
        self.write(f"crates/{name}/src/lib.rs", head)

    def run_it(self):
        subprocess.run(["cargo", "generate-lockfile", "--offline", "--quiet"], cwd=self.root, check=True)
        subprocess.run(["git", "add", "."], cwd=self.root, check=True, stderr=subprocess.PIPE)
        with patch.object(architecture, "ROOT", self.root):
            return quietly(architecture.main)

    def test_exit_codes(self):
        code, said = self.run_it()
        self.assertEqual((code, "5 crates and 6 source files" in said), (0, True), said)
        self.crate("shellglow-core", '[dependencies]\nmlua = { path = "../../mlua" }\n')
        code, said = self.run_it()
        self.assertEqual((code, "crate-ownership: shellglow-core -> mlua" in said, "ADR 0049 D2" in said), (1, True, True), said)
        self.crate("shellglow-core", head="// SPDX-License-Identifier: GPL-3.0-only\n")
        code, said = self.run_it()
        self.assertEqual((code, "unsafe-code: shellglow-core" in said), (1, True), said)

    def test_a_circle_through_tests_is_said_and_doesn_t_fail(self):
        self.crate("shellglow-mcp", '[dependencies]\nshellglow-core = { path = "../shellglow-core" }\n')
        self.crate("shellglow-core", '[dev-dependencies]\nshellglow-mcp = { path = "../shellglow-mcp" }\n')
        code, said = self.run_it()
        self.assertEqual(code, 0, said)
        self.assertIn("::warning title=Architecture: circle::shellglow-core -> shellglow-mcp -> shellglow-core", said)


class Coverage(unittest.TestCase):
    config = {"enforce": True, "overall_drop": 0.5, "component_drop": 1.0, "crates": ["a"],
              "component": [{"name": "Part", "target": 90, "paths": ["crates/a/src/x.rs"]}]}

    def export(self, **files):
        return {"data": [{"files": [{"filename": f"/w/crates/{n.replace('__', '/')}.rs", "summary":
                {"lines": {"covered": c, "count": t}}} for n, (c, t) in files.items()]}]}

    def summary(self, x, y):
        return {"format": 1, "commit": "c" * 40, "runner": "r", "toolchain": "t",
                "files": {"crates/a/src/x.rs": x, "crates/a/src/y.rs": y}}

    def report(self, now, base=None, **config):
        with tempfile.TemporaryDirectory() as d:
            paths = []
            for n, s in enumerate((now, base)):
                if s is not None:
                    paths.append(str(Path(d) / f"{n}.json"))
                    Path(paths[-1]).write_text(json.dumps(s), "utf-8")
            args = coverage.argparse.Namespace(now=paths[0], base=paths[1] if base else None, lcov=None, since="x",
                                               advise=False)
            return quietly(coverage.report, args, {**self.config, **config})

    def test_nothing_run_is_a_broken_measurement_and_not_zero(self):
        for export in ({}, {"data": [{"files": []}]}, self.export(a__src__x=(0, 100))):
            with self.assertRaises(coverage.Broken):
                coverage.collect(export, "c", "r", "t", ["a"])

    def test_paths_are_the_same_on_every_machine(self):
        self.assertEqual(coverage.relative("D:\\a\\x\\crates\\a\\src\\x.rs"), "crates/a/src/x.rs")
        self.assertEqual(coverage.relative("/home/me/crates/w/crates/a/x.rs"), "crates/a/x.rs")
        self.assertIsNone(coverage.relative("/home/me/.cargo/registry/src/x.rs"))

    def test_a_drop_fails_only_where_it_is_enforced(self):
        base, now = self.summary([90, 100], [900, 1000]), self.summary([80, 100], [900, 1000])
        code, said = self.report(now, base)
        self.assertEqual(code, 1)
        self.assertIn("::error title=Coverage dropped::Part: 90.00 % to 80.00 %", said)
        code, said = self.report(now, base, enforce=False)
        self.assertEqual(code, 0)
        self.assertIn("::warning title=Coverage dropped::Part", said)

    def test_a_drop_is_only_said_where_advice_was_asked_for(self):
        with tempfile.TemporaryDirectory() as d:
            for name, s in (("now", self.summary([80, 100], [900, 1000])), ("base", self.summary([90, 100], [900, 1000]))):
                (Path(d) / name).write_text(json.dumps(s), "utf-8")
            for more, code in ([], 1), (["--advise"], 0):
                command = ["coverage.py", "report", "--now", f"{d}/now", "--base", f"{d}/base", *more]
                with patch.object(coverage.sys, "argv", command), patch.object(coverage.tomllib, "loads", lambda _: dict(self.config)):
                    self.assertEqual(quietly(coverage.main)[0], code)
            with patch.object(coverage.sys, "argv", ["coverage.py", "report", "--now", f"{d}/now", "--advise"]):
                self.assertIn("nothing is compared", quietly(coverage.main)[1])

    def test_a_small_drop_passes(self):
        self.assertEqual(self.report(self.summary([990, 1000], [0, 1]), self.summary([1000, 1000], [0, 1]))[0], 1)
        self.assertEqual(self.report(self.summary([996, 1000], [9, 9]), self.summary([1000, 1000], [9, 9]))[0], 0)

    def test_no_baseline_and_another_toolchain_are_said_and_not_compared(self):
        now = self.summary([1, 100], [1, 100])
        code, said = self.report(now)
        self.assertEqual((code, "No baseline" in said), (0, True))
        code, said = self.report(now, {**self.summary([99, 100], [99, 100]), "toolchain": "older"})
        self.assertEqual((code, "Not compared" in said), (0, True))

    def test_changed_lines(self):
        diff = ("--- a/crates/a/src/x.rs\n+++ b/crates/a/src/x.rs\n@@ -1 +1,3 @@ fn x\n+a\n@@ -9,2 +11 @@\n+b\n"
                "--- a/crates/a/src/z.rs\n+++ /dev/null\n@@ -1,4 +0,0 @@\n")
        self.assertEqual(coverage.changed_lines(diff), {"crates/a/src/x.rs": {1, 2, 3, 11}})
        said = "\n".join(coverage.changed_report(diff, "SF:/w/crates/a/src/x.rs\nDA:1,4\nDA:2,0\nDA:3,0\nDA:8,0\nend_of_record\n"))
        self.assertIn("1 of 3 (33.3 %)", said)
        self.assertIn("2-3", said)

    def test_the_configuration_names_what_exists(self):
        config = coverage.tomllib.loads((coverage.HERE / "coverage.toml").read_text("utf-8"))
        paths = [p for c in config["component"] for p in c["paths"]] + [f"crates/{c}/" for c in config["crates"]]
        for path in paths:
            self.assertTrue((coverage.ROOT / path).exists(), f"{path} is gone: update coverage.toml")


class Dependencies(unittest.TestCase):
    lock = '[[package]]\nname = "{}"\nversion = "{}"\nsource = "registry"\n'

    def test_what_changed(self):
        old = dependencies.locked(self.lock.format("a", "1") + '[[package]]\nname = "shellglow-core"\nversion = "1"\n')
        new = dependencies.locked(self.lock.format("a", "1") + self.lock.format("a", "2"))
        self.assertEqual(old, {"a": {"1"}})
        lines, added = dependencies.compare(old, new, {"a": {"x"}}, {"a": {"x", "y"}, "b": set()})
        said = "\n".join(lines)
        self.assertEqual(added, ["b"])
        for words in ("2 packages (+1), 1 of them in more than one version (+1)", "| `a` | 1 | 1, 2 |", "more features: `y`"):
            self.assertIn(words, said)

    def test_direct_ones_with_the_features_asked_for(self):
        found = dependencies.direct({
            "Cargo.toml": '[workspace.dependencies]\ntokio = { version = "1", features = ["net"] }\nmine = { path = "x" }',
            "crates/x/Cargo.toml": '[target."cfg(unix)".dependencies]\ntokio = { workspace = true, features = ["fs"] }\n'
                                   "mine.workspace = true\n[dev-dependencies]\nrand = '1'"})
        self.assertEqual(found, {"tokio": {"net", "fs"}, "rand": set()})

    def test_versions_asked_for_and_versions_used(self):
        self.assertEqual(dependencies.asked({
            "Cargo.toml": '[workspace.dependencies]\na = { version = "=1.2", features = ["x"] }',
            "crates/x/Cargo.toml": '[dependencies]\na.workspace = true\nb = "2"\nc = { path = "../c" }'}),
            {"a": {"=1.2"}, "b": {"2"}})
        self.assertEqual(dependencies.asked({
            "Cargo.toml": '[workspace.dependencies]\nold_b = { package = "b", version = "1" }',
            "crates/x/Cargo.toml": '[dependencies]\nold_b.workspace = true\nold_c = { package = "c", version = "3" }'}),
            {"b": {"1"}, "c": {"3"}})
        lock = (self.lock.format("a", "1") + self.lock.format("a", "2") + self.lock.format("b", "3")
                + '[[package]]\nname = "x"\nversion = "0"\ndependencies = ["a 1", "b"]\n')
        self.assertEqual(dependencies.used(lock), {("a", "1"), ("b", "3")})

    said = """    Updating crates.io index
     Locking 3 packages to latest compatible versions
    Updating a v1.0.0 -> v1.1.0 (available: v2.0.0)
    Updating far v0.1.0 -> v0.1.1
   Unchanged b v3.0.0 (available: v4.0.0, requires Rust 1.99)
      Adding new v1.0.0
      Adding b v4.0.0 (requires Rust 1.99)
warning: not updating lockfile due to dry run
"""

    def test_newer_versions(self):
        self.assertEqual(dependencies.outdated(self.said), (
            [("a", "1.0.0", "2.0.0"), ("b", "3.0.0", "4.0.0")], [("a", "1.0.0", "1.1.0"), ("far", "0.1.0", "0.1.1")],
            [("b", "4.0.0"), ("new", "1.0.0")]))
        self.assertEqual(dependencies.outdated("     Locking 0 packages to latest compatible versions\n"), ([], [], []))

    def test_newer_versions_are_reported_and_no_answer_is_not_a_good_one(self):
        lock = (self.lock.format("a", "1.0.0") + self.lock.format("b", "3.0.0") + self.lock.format("far", "0.1.0")
                + '[[package]]\nname = "x"\nversion = "0"\ndependencies = ["a", "b"]\n')
        for code, output, expected in ((0, self.said, 0), (0, "", 2), (101, self.said, 2)):
            with self.subTest(code=code, output=output), patch.object(
                    subprocess, "run", return_value=subprocess.CompletedProcess([], code, output)):
                status, said = quietly(dependencies.report_outdated, lock, {"a": {"1"}, "b": {"=3.0.0"}})
                self.assertEqual(status, expected)
                if not expected:
                    for words in ("| `b` | 3.0.0 | 4.0.0 | `=3.0.0` |", "| `a` | 1.0.0 | 1.1.0 |", "`far` 0.1.0 → 0.1.1",
                                  "It would also add `b` 4.0.0 beside 3.0.0.\n",
                                  "<summary>1 that no crate names itself, <code>cargo update</code> would take</summary>"):
                        self.assertIn(words, said)
                else:
                    self.assertIn("::error title=Newer versions", said)

    def test_unused(self):
        output = "found:\nshellglow-core -- ./crates/shellglow-core/Cargo.toml:\n\tpicky\n\tx-y\n\nIf you believe\n\tz\n"
        self.assertEqual(dependencies.unused(output), [("shellglow-core", "picky"), ("shellglow-core", "x-y")])


class Translations(unittest.TestCase):
    def test_placeholders(self):
        self.assertEqual(translations.problems({"msgid": "{} of {}", "msgstr": "{1} von {0}"}, 2), [])
        self.assertEqual(len(translations.problems({"msgid": "{} of {}", "msgstr": "{} von"}, 2)), 1)
        self.assertEqual(translations.problems({"msgid": "{{{{host}}}}", "msgstr": "{{{{host}}}}"}, 2), [])

    def test_plurals(self):
        entry = {"msgid": "one file", "msgid_plural": "{n} files", "msgstr[0]": "eine Datei", "msgstr[1]": "{n} Dateien"}
        self.assertEqual(translations.problems(entry, 2), [])
        self.assertEqual(len(translations.problems({**entry, "msgstr[1]": "Dateien {x}"}, 2)), 1)
        self.assertEqual(len(translations.problems({**entry, "msgstr[1]": ""}, 2)), 1)
        self.assertEqual(len(translations.problems({**entry, "msgstr[2]": "more"}, 2)), 1)

    def test_entries(self):
        text = 'msgid ""\nmsgstr "header"\n\n# note\nmsgctxt "W"\nmsgid "a"\nmsgstr "b"\n'
        self.assertEqual(translations.entries(text), [{"msgctxt": "W", "msgid": "a", "msgstr": "b"}])


class Stability(unittest.TestCase):
    def test_only_executed_tests_count_and_doctests_have_their_own_names(self):
        failed, ran = stability.failures([
            "     Running tests/demo.rs (target/debug/deps/demo-0123456789abcdef)",
            "test skipped ... ignored, expensive",
            "   Doc-tests shellglow_editor_ui",
            r"test src\glue.rs - glue (line 5) ... FAILED",
            "error: doctest failed, to rerun pass `-p shellglow-editor-ui --doc`"])
        self.assertEqual(ran, 1)
        self.assertEqual(dict(failed), {r"shellglow_editor_ui: src\glue.rs - glue (line 5)": 1})

    def test_a_crash_is_not_hidden_by_an_earlier_target_with_the_same_name(self):
        failed, _ = stability.failures([
            "     Running tests/session.rs (target/debug/deps/session-0123456789abcdef)",
            "test first ... FAILED",
            "     Running tests/session.rs (target/debug/deps/session-fedcba9876543210)",
            "error: test failed, to rerun pass `-p other --test session`"])
        self.assertEqual(dict(failed), {"session: first": 1, "-p other --test session: the whole program": 1})

    def test_zero_rounds_cannot_pass_without_running_cargo(self):
        with patch.object(stability.sys, "argv", ["stability.py", "0"]), self.assertRaises(SystemExit):
            stability.main()

    def test_empty_round_is_not_a_pass(self):
        with patch.object(stability.sys, "argv", ["stability.py", "1"]), patch.object(
            subprocess, "run", return_value=subprocess.CompletedProcess([], 0, "running 0 tests")
        ):
            status, report = quietly(stability.main)
        self.assertEqual(status, 1)
        self.assertIn("no tests", report)
        self.assertNotIn("Unstable test", report)

    def test_the_window_s_crate_is_built_alone_first(self):
        with patch.object(stability.sys, "argv", ["stability.py", "1"]), patch.object(
            subprocess, "run", return_value=subprocess.CompletedProcess([], 0, "test a ... ok")
        ) as run:
            self.assertEqual(quietly(stability.main)[0], 0)
        built = [c.args[0][4:-1] for c in run.call_args_list if c.args[0][-1] == "--no-run"]
        self.assertEqual(built, [["--test", "i18n"], ["--bin", "shellglow"], []])

    def test_later_success_keeps_the_failure_and_its_output(self):
        bad = "test a ... FAILED\noriginal assertion\n"
        runs = [
            *[subprocess.CompletedProcess([], 0, "")] * 3,  # the builds
            subprocess.CompletedProcess([], 101, bad),
            subprocess.CompletedProcess([], 0, "test a ... ok"),
            subprocess.CompletedProcess([], 101, "cargo error"),
        ]
        with (
            tempfile.TemporaryDirectory() as folder,
            patch.dict(os.environ, {"STABILITY_LOG_DIR": folder}),
            patch.object(stability.sys, "argv", ["stability.py", "3"]),
            patch.object(subprocess, "run", side_effect=runs),
        ):
            status, report = quietly(stability.main)
            self.assertEqual((Path(folder) / "round-1.log").read_text(), bad)
            self.assertFalse((Path(folder) / "round-2.log").exists())
            self.assertEqual((Path(folder) / "round-3.log").read_text(), "cargo error")
        self.assertEqual(status, 1)
        self.assertIn("1 of 3", report)
        self.assertIn("Round 3 incomplete", report)

    def test_each_failure_is_named_once(self):
        failed, ran = stability.failures([
            "     Running unittests src/lib.rs (target/debug/deps/shellglow_core-0123456789abcdef)",
            "test a::b ... ok", "test a::c ... FAILED", "test a::d - should panic ... ok", "test a::e ... ignored, why",
            "test a::f ... ok",
            "test result: FAILED. 1 passed; 1 failed", "error: test failed, to rerun pass `-p shellglow-core --lib`",
            r"     Running tests\hostile.rs (target\debug\deps\hostile_worker-0123456789abcdef.exe)",
            "error: test failed, to rerun pass `-p shellglow-script --test hostile_worker`"])
        self.assertEqual(dict(failed), {"shellglow_core: a::c": 1,
                                        "-p shellglow-script --test hostile_worker: the whole program": 1})
        self.assertEqual(ran, 4)


class Mutants(unittest.TestCase):
    def outcomes(self, *outcomes):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        (Path(folder.name) / "outcomes.json").write_text(json.dumps({"outcomes": list(outcomes)}), "utf-8")
        return [folder.name]

    def mutant(self, summary):
        return {"scenario": {"Mutant": {"file": "x.rs", "name": f"x.rs:1: {summary}"}}, "summary": summary}

    def test_counts(self):
        files, missed = mutants.read(self.outcomes({"scenario": "Baseline", "summary": "Success"},
                                                   *map(self.mutant, ("CaughtMutant", "MissedMutant", "Unviable"))))
        self.assertEqual(dict(files["x.rs"]), {"caught": 1, "missed": 1, "unviable": 1})
        self.assertEqual(missed, ["x.rs:1: MissedMutant"])

    def test_no_result_is_not_a_good_result(self):
        for outcomes in ([], [{"scenario": "Baseline", "summary": "Failure"}]):
            with self.assertRaises(ValueError):
                mutants.read(self.outcomes(*outcomes))


class Usage(unittest.TestCase):
    def test_table(self):
        self.assertEqual(usage.minutes("2026-01-01T00:00:00Z", "2026-01-01T00:30:00Z"), 30)
        jobs = [{"workflow": "ci", "name": "debian", "conclusion": c, "minutes": m}
                for c, m in (("success", 10), ("success", 20), ("failure", 5))]
        self.assertEqual(usage.table(jobs)[2:], ["| ci: debian | 3 | 1 | 15 | 20 | 35 |"])


class Sizes(unittest.TestCase):
    def table(self, text):
        return subprocess.run(["sh", "scripts/quality/sizes.sh"], cwd=architecture.ROOT, input=text,
                              stdout=subprocess.PIPE, stderr=subprocess.PIPE, encoding="utf-8")

    def test_table(self):
        out = self.table("a\t1010000\t1000000\nb\t5\t\n").stdout
        self.assertIn("| `a` | 1.01 MB | 1.00 MB | +10 kB | +1.00 % |", out)
        self.assertIn("| `b` | 0.00 MB | none | new | |", out)
        self.assertNotEqual(self.table("").returncode, 0)


if __name__ == "__main__":
    unittest.main()
