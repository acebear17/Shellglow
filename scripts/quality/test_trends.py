# SPDX-License-Identifier: GPL-3.0-only
"""trends.py counts code and not words about it, compares with the right commit, and says when it can't."""

import os
import subprocess
import tempfile
import unittest
from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
from pathlib import Path
from unittest.mock import patch

import trends

RUST = '''// SPDX. if while for x in y => TODO: one
//! About `TODO`, which doesn't count.
#![allow(dead_code)]
use std::fmt;

/// if this { and that }
pub struct Shown<'a>(&'a str);

impl fmt::Display for Shown<'_> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        /* unsafe { FIXME */
        let quote = '"';
        let raw = r#"if " } while"#;
        match self.0.len() {
            0 => write!(f, "if {{ \\" }} {quote}{raw}"),
            n if n > 3 => Ok(()),
            _ => Ok(()),
        }
    }
}

pub(crate) fn grid(cells: [u8; 4]) -> u8 {
    for cell in cells {
        while cell > 1 {}
    }
    unsafe { core::hint::unreachable_unchecked() }
}

pub trait Later {
    fn one(&self, of: [u8; 2]);
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    #[test]
    #[ignore = "slow"]
    fn checks() {
        if true {}
    }
}
'''


class Measuring(unittest.TestCase):
    def test_a_file(self):
        m = trends.measure("crates/x/src/a.rs", RUST)
        self.assertEqual(m.functions, (("fmt", 9, 4), ("grid", 6, 2)))
        self.assertEqual((m.branches, m.public, m.unsafe, m.exceptions, m.ignored, m.markers), (6, 2, 1, 1, 1, 2))
        self.assertEqual(m.tests, 9)
        self.assertEqual(m.lines + m.tests, 32)

    def test_files_of_tests(self):
        for path in ("crates/x/tests/a.rs", "crates/x/src/a/tests.rs", "crates/x/src/a_tests.rs", "crates/x/src/gate_tests/b.rs"):
            with self.subTest(path=path):
                m = trends.measure(path, "fn a() {\n    if x {}\n}\n")
                self.assertEqual((m.lines, m.tests, m.branches), (0, 3, 0))
        self.assertEqual(trends.measure("crates/x/src/latest.rs", "fn a() {}\n").lines, 1)
        self.assertEqual(trends.measure("crates/x/src/help.rs", "#![cfg(test)]\nfn a() {}\n").lines, 0)

    def test_an_item_for_tests_ends_where_it_ends(self):
        m = trends.measure("a.rs", "#[cfg(test)]\nmod tests;\nfn shipped() {}\n#[cfg(test)]\nuse a::{b, c};\nfn also() {}\n"
                                   "#[cfg(all(test, windows))]\npub(crate) fn only() {}\nfn more() {}\n")
        self.assertEqual([f[0] for f in m.functions], ["shipped", "also", "more"])

    def test_a_macro_for_tests_is_a_test(self):
        for macro in ("thread_local! {\n    static A: u8 = 1;\n}\n", "std::thread_local!(\n    static A: u8 = 1\n);\n",
                      "#[allow(unused)]\nmacro_rules! a {\n    () => {};\n}\n"):
            with self.subTest(macro=macro):
                m = trends.measure("a.rs", f"fn shipped() {{}}\n#[cfg(test)]\n{macro}fn more() {{}}\n")
                self.assertEqual((m.lines, m.tests), (2, macro.count("\n") + 1))
                self.assertEqual([f[0] for f in m.functions], ["shipped", "more"])
        # The last thing in its block, without a `;`.
        m = trends.measure("a.rs", "fn shipped() {\n    #[cfg(test)]\n    note!()\n}\nfn more() {}\n")
        self.assertEqual(([f[0] for f in m.functions], m.lines, m.tests), (["shipped", "more"], 3, 2))

    def test_slint(self):
        m = trends.measure("a.slint", "// a comment\n\ncomponent A {\n    text: \"// no comment\";\n}\n")
        self.assertEqual((m.lines, m.branches), (3, 0))

    def test_a_file_that_ends_too_early_is_still_measured(self):
        for text in ("fn a(", "fn a() { if x {", "}}}\nfn a() {}", "/* never closed", '"never closed', ""):
            with self.subTest(text=text):
                trends.measure("a.rs", text)


class Reporting(unittest.TestCase):
    """In a small repository with a commit a day."""

    def setUp(self):
        folder = tempfile.TemporaryDirectory(ignore_cleanup_errors=True)
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.git("init", "--quiet", "--initial-branch=main")

    def git(self, *arguments, day=1):
        when = f"2026-01-{day:02}T00:00:00Z"
        env = {**os.environ, "GIT_AUTHOR_DATE": when, "GIT_COMMITTER_DATE": when, "GIT_CONFIG_GLOBAL": os.devnull,
               "GIT_CONFIG_NOSYSTEM": "1"}
        run = subprocess.run(["git", "-c", "user.name=a", "-c", "user.email=a@example.org", "-c", "core.autocrlf=false",
                              *arguments], cwd=self.root, env=env, check=True, stdout=subprocess.PIPE, encoding="utf-8")
        return run.stdout.strip()

    def commit(self, day, **files):
        for name, text in files.items():
            path = self.root / {"lock": "Cargo.lock", "manifest": "crates/one/Cargo.toml", "deny": "deny.toml",
                                "two": "crates/two/Cargo.toml"}.get(name, f"crates/one/src/{name}.rs")
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text, "utf-8", newline="\n")
        self.git("add", ".")
        self.git("commit", "--quiet", "--message", f"day {day}", day=day)
        return self.git("rev-parse", "HEAD")

    def run_it(self, *arguments, root=None):
        out, err = StringIO(), StringIO()
        history = trends.History
        with (patch.object(trends, "History", lambda: history(root or self.root)),
              patch.object(trends.sys, "argv", ["trends.py", *arguments]), redirect_stdout(out), redirect_stderr(err)):
            try:
                code = trends.main()
            except SystemExit as e:
                code = e.code
        return code, out.getvalue(), err.getvalue()

    def test_growth_since_the_baseline(self):
        self.commit(1, lib="pub fn a() {}\n", manifest="[dependencies]\n", two="", deny='[advisories]\nignore = ["A"]\n')
        base = self.commit(2, lib="pub fn a() {}\nfn b() { if x {} }\n")
        self.commit(10, lib="pub fn a() {}\nfn b() { if x {} else if y {} }\nfn c() { unsafe {} }\n",
                    manifest='[dependencies]\nserde = "1"\n[dev-dependencies]\ntwo = { path = "../two" }\n')
        self.commit(17, new="fn d() {}\n", deny='[advisories]\nignore = ["A", "B"]\n')
        self.assertEqual(self.run_it("--base"), (0, base + "\n", ""))
        code, said, err = self.run_it()
        self.assertEqual((code, err), (0, ""))
        for words in (
            f"against `{base[:12]}` (2026-01-02), 2 commits before", "|  | 2026-01-02 | 2026-01-17 |",
            "| Rust, lines | 2 | 4 |", "| Branches | 1 | 2 |", "| `unsafe` | 0 | 1 |", "| Advisories accepted in `deny.toml` | 1 | 2 |",
            "| Dependencies named by a crate | 0 | 1 |", "| `one` | 4 | +2 | 0 | 0 | 1 | 0 |",
            "- Crates that now need another: `one` → `two` (dev-dependencies)", "- New dependencies: `serde`",
            "`crates/one/src/lib.rs` (0 → 1)", "| `crates/one/src/new.rs` | 1 | new | 0 | 0 | 1 |",
            "| `b` in `crates/one/src/lib.rs` | 2 | +1 | 1 | 1 |",
        ):
            self.assertIn(words, said)
        self.assertEqual(self.run_it(), (code, said, err), "the same each time")

    def test_no_baseline_is_said_and_nothing_is_compared(self):
        self.commit(1, lib="fn a() {}\n")
        self.commit(5, lib="fn a() {}\nfn b() {}\n")
        self.assertEqual(self.run_it("--base"), (0, "\n", ""))
        code, said, _ = self.run_it()
        self.assertEqual(code, 0)
        self.assertIn("**No baseline:** 14 days before", said)
        self.assertIn("all 2 commits are counted", said)
        self.assertNotIn("+1", said)
        self.assertIn("against", self.run_it("--days", "3")[1])

    def test_a_time_without_a_change_is_no_point_of_its_own(self):
        self.commit(1, lib="fn a() {}\n")
        self.commit(31, lib="fn b() {}\n")
        self.assertIn("|  | 2026-01-01 | 2026-01-31 |", self.run_it()[1])

    def test_a_branch_that_was_merged_is_no_point_of_main_s_line(self):
        first = self.commit(1, lib="fn a() {}\n")
        self.git("switch", "--quiet", "--create", "other")
        self.commit(3, more="fn b() {}\n")
        self.git("switch", "--quiet", "main")
        self.git("merge", "--quiet", "--no-ff", "--message", "merge", "other", day=5)
        self.assertEqual(self.run_it("--base", "--days=1")[1].strip(), first)

    def test_what_can_t_be_measured_is_not_a_good_result(self):
        self.commit(1, deny="")
        for arguments, why in (([], "no Rust source"), (["--at=nowhere"], "git rev-parse"), (["--at=--all"], "git rev-parse")):
            with self.subTest(arguments=arguments):
                code, said, err = self.run_it(*arguments)
                self.assertEqual((code, said), (2, ""))
                self.assertIn(why, err)
        self.assertEqual(self.run_it("--days", "0")[0], 2)
        self.assertEqual(self.run_it("--days", "x")[0], 2)
        self.commit(2, lib="fn a() {}\n", manifest="not a manifest")
        self.assertEqual(self.run_it()[0], 2)
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as cut:
            self.git("clone", "--quiet", "--depth=1", self.root.as_uri(), cut)
            code, _, err = self.run_it(root=Path(cut))
            self.assertEqual((code, "cut off" in err), (2, True))


if __name__ == "__main__":
    unittest.main()
