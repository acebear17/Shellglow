# SPDX-License-Identifier: GPL-3.0-only
"""docs.py finds what is gone, and leaves alone what only looks like it."""

import os
import subprocess
import tempfile
import unittest
from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
from pathlib import Path
from unittest.mock import patch

import docs

REPOSITORY = "https://github.com/someone/thing"


def found(problems):
    return sorted((p.file, p.line, p.what) for p in problems)


class Links(unittest.TestCase):
    def links(self, text, file="docs/a.md", **more):
        texts = {file: text, **{n.replace("__", "/") + ".md": t for n, t in more.items()}}
        files = docs.Files([*texts, "crates/x/src/lib.rs", "docs/pictures/One.png"])
        return [p.what for p in docs.check_links(files, texts, REPOSITORY)]

    def test_what_is_there(self):
        for link in ("[a](b.md)", "[a](../crates/x/src/lib.rs)", "[a](pictures/)", "![a](pictures/One.png \"title\")",
                     "[a](/docs/b.md)", "[`a`](b.md#one)", "[a](#here)", "[a]: b.md", '<img src="pictures/One.png">',
                     f"[a]({REPOSITORY}/blob/main/docs/b.md#one)", "[a](b.md?plain=1)", "[a](#top)",
                     "[a](b.md?plain=1#L3)", "[a](b.md?plain=1#L3-L12)",
                     "Slow[^1].\n\n[^1]: Measured on one machine."):
            with self.subTest(link=link):
                self.assertEqual(self.links(f"# Here\n{link}\n", docs__b="# One"), [])

    def test_what_is_gone(self):
        for link, what in (("[a](c.md)", "c.md"), ("[a](../b.md)", "../b.md"), ("[a](b.md#two)", "b.md#two"),
                           ("[a](b.md#L3)", "b.md#L3"), ("[a](b.md?plain=1#two)", "b.md?plain=1#two"),
                           ("[a](#gone)", "#gone"), ("[a]: c.md", "c.md"), ('<img src="Two.png">', "Two.png"),
                           ("[a](../../../x.md)", "../../../x.md"), (f"[a]({REPOSITORY}/blob/main/c.md)", "/c.md"),
                           # Right on Windows and macOS, wrong on Linux and on GitHub.
                           ("![a](pictures/one.png)", "pictures/one.png")):
            with self.subTest(link=link):
                self.assertEqual(self.links(f"# Here\n{link}\n", docs__b="# One"), [what])

    def test_other_sites_code_and_comments_are_no_links_of_ours(self):
        self.assertEqual(self.links("[a](https://example.org/x.md) [b](mailto:a@b.c) `[c](d.md)`\n"
                                    "```md\n[e](f.md)\n```\n<!-- [g](h.md)\n[i](j.md) -->\n[k](l.md)"), ["l.md"])

    def test_the_manual_has_a_format_of_its_own(self):
        self.assertEqual(self.links("[a](#vault)", file=docs.MANUAL + "en/start.md"), [])

    def test_the_names_github_gives_headings(self):
        self.assertEqual(docs.anchors("# One\n## `Two` words, and *more*: 3.1!\n## [A link](x.md)\n# One\n## Ação_x\n"
                                      '<a id="kept"></a>\n```\n# not one\n```\n'),
                         {"one", "two-words-and-more-31", "a-link", "one-1", "ação_x", "kept"})
        self.assertEqual(docs.anchors("## What `Vec<u8>` and `_x_` hold\n## _Why_ __now__\n## Keys <kbd>A</kbd>\n"
                                      "Under\n===\n\nA `line`\n---\n\n---\n"),
                         {"what-vecu8-and-_x_-hold", "why-now", "keys-a", "under", "a-line"})
        self.assertEqual(docs.anchors("# API\n# API-1\n# API\n# API\n"), {"api", "api-1", "api-2", "api-3"})

    def test_a_sign_of_an_address_that_belongs_to_a_name(self):
        texts = {"docs/a.md": "[a](b%23c.md) [a](b%23c.md#one) [a](d%3Fe.md?plain=1) [a](f%20g.md) [a](b#c.md)",
                 "docs/b#c.md": "# One", "docs/d?e.md": "", "docs/f g.md": ""}
        self.assertEqual([p.what for p in docs.check_links(docs.Files([*texts]), texts, REPOSITORY)], ["b#c.md"])


class Parts(unittest.TestCase):
    """What is words and what is code. A mistake here would switch the checks off for the rest of a file."""

    def test_a_comment_in_code_and_code_in_a_comment(self):
        for text, words, code in (("Write `<!--` first [a](b)", "Write        first [a](b)", "<!--"),
                                  ("x <!-- a ` b --> `c`", "x " + " " * 18, "c"), ("`a` and `b`", "    and    ", "a ; b")):
            with self.subTest(text=text):
                (first, after), (its_code, _) = docs.parts(text + "\n[after](c)")
                self.assertEqual((first, its_code, after), (words, code, "[after](c)"))
        self.assertEqual(docs.parts("a <!-- b\n```\n`c`\nd --> `e` f"), (["a " + " " * 6, "", "", "     f"], ["", "", "", "e"]))

    def test_blocks_of_code(self):
        for block, code in (("```sh\nx\n```", ["", "x", ""]), ("1. a\n\n    ```\n    x\n    ```", ["", "", "", "    x", ""]),
                            ("````\n```sh\nx\n````", ["", "```sh", "x", ""]), ("```x``` y", ["x"]),
                            ("```\n```sh\nx\n```", ["", "```sh", "x", ""]), ("- ~~~\n  x\n  ~~~", ["", "  x", ""]),
                            ("```lua\nread(\"docs/a.txt\")\n```", ["", "", ""]),
                            # Never closed: it ends with its item or its quote. An example of a fence opens nothing.
                            ("- ```sh\n  x\n  ```) y\n- b", ["", "  x", "  ```) y", ""]), ("> ```sh\n> x", ["", "> x"]),
                            ("a\n\n    ```sh", ["", "", "    ```sh"]), ("```\n> ```\nx\n```", ["", "> ```", "x", ""])):
            with self.subTest(block=block):
                words, found = docs.parts(block + "\n[after](c)")
                self.assertEqual((found[:-1], words[-1]), (code, "[after](c)"))

    def test_an_indented_block_is_code_and_a_paragraph_of_a_list_is_not(self):
        for text, code in (("a\n\n    x\n\n    y\nb", ["", "", "    x", "", "    y", ""]), ("    x", ["    x"]),
                           ("# a\n\tx", ["", "\tx"]), ("```\nx\n```\n    y", ["", "x", "", "    y"]),
                           ("- a\n\nb\n\n    x", ["", "", "", "", "    x"]), ("- a\n# b\n    x", ["", "", "    x"]),
                           # More of a paragraph, and of a list.
                           ("a\n    x", ["", ""]), ("- a\n\n    x\n\n    y", [""] * 5), ("1. a\n   - b\n\n     x", [""] * 4),
                           ("- a\nb\n\n    x", [""] * 4), ("1. ```sh\n   x\n   ```\n\n    y", ["", "   x", "", "", ""]),
                           ("[^1]: a\n\n    x", [""] * 3), ("- a\n  - b\n\n      x\n\n    y", [""] * 6),
                           # In a list, four more than its words have.
                           ("- a\n\n      x", ["", "", "      x"]), ("1. a\n   - b\n\n         x\n\n   y", [""] * 3 + ["         x", "", ""]),
                           ("- a\n\n* * *\n    x", ["", "", "", "    x"]), ("<!--\n\n    x\n-->", [""] * 4)):
            with self.subTest(text=text):
                words, found = docs.parts(text)
                self.assertEqual(found, code)
                self.assertEqual([bool(w.strip()) for w, c in zip(words, code) if c], [False] * sum(map(bool, code)))


class Paths(unittest.TestCase):
    files = docs.Files(["scripts/run.sh", "crates/x/tests/i18n.rs", "crates/y/src/lib.rs", "docs/a.md", "help/en/a.md"])

    def paths(self, file, text):
        return [p.what for p in docs.check_paths(self.files, {file: text})]

    def test_what_is_there(self):
        for name in ("scripts/run.sh", "./scripts/run.sh", "crates/x/", "crates/*/tests/", "help/<language>/a.md",
                     "crates/{x,y}/", "crates/{crate}/src/lib.rs", "docs/…", "crates/*.rs", "crates/x/tests/i18n.rs:12"):
            with self.subTest(name=name):
                self.assertEqual(self.paths("docs/a.md", f"See `{name}`."), [])

    def test_what_is_gone(self):
        for name in ("scripts/gone.sh", "docs/gone/", "docs/gone.md", "crates/z/", "crates/*/benches/", "help/<language>/b.md", "crates/{v,w}/"):
            with self.subTest(name=name):
                self.assertEqual(self.paths("docs/a.md", f"See `{name}`."), [name])
        self.assertEqual(self.paths("docs/a.md", "```sh\nsh scripts/gone.sh now\n```"), ["scripts/gone.sh"])

    def test_words_other_folders_and_records_of_the_past_are_left_alone(self):
        self.assertEqual(self.paths("docs/a.md", "docs/tests, `target/x`, `/etc/scripts/a.sh`, `$HOME/docs/b`, "
                                                 "`https://example.org/docs/b`"), [])
        for file in ("docs/adr/0001-first.md", "docs/audit-0.1.0.md", "PRIVACY.md", "scripts/test_x.py", "scripts/test-x.sh"):
            with self.subTest(file=file):
                self.assertEqual(self.paths(file, "`scripts/gone.sh`"), [])

    def test_a_workflow_or_script_names_what_it_makes_too(self):
        for file in (".github/workflows/a.yml", "scripts/a.sh", "scripts/a.py"):
            with self.subTest(file=file):
                self.assertEqual(self.paths(file, "sh scripts/gone.sh > docs/made.txt"), ["scripts/gone.sh"])
        self.assertEqual(self.paths("crates/x/src/a.rs", "// docs/gone.md, docs/a.md, scripts/gone.sh"), ["docs/gone.md"])

    def test_other_people_s_files_and_branches_are_not_ours(self):
        for file, text in (("crates/x/src/a.rs", 'let files = ["docs/readme.md"];'), ("crates/x/Cargo.toml", 'a = "docs/b.md"'),
                           ("docs/a.md", '```lua\nshellglow.fs.read_text("docs/notes.txt")\n```'),
                           ("docs/a.md", "`git switch -c docs/fix-links`, on the branch `docs/fix`"), (docs.MANUAL + "en/a.md", "`docs/gone.md`"),
                           ("docs/a.md", "Save it as `scripts/hello.lua`, listed in `scripts/index.json`.")):
            with self.subTest(text=text):
                self.assertEqual(self.paths(file, text), [])
        self.assertEqual(self.paths("docs/a.md", "`git push && sh scripts/gone.sh`"), ["scripts/gone.sh"])


class Commands(unittest.TestCase):
    targets = {"package": {"core": {"core"}, "ui": {"ui"}}, "test": {"visual": {"core"}}, "bin": {"app": {"core"}},
               "example": {"gate": {"ui"}}}

    def commands(self, text, file="docs/a.md"):
        return [(p.line, p.what) for p in docs.check_commands(self.targets, {"tokio"}, {file: text})]

    def test_what_is_there(self):
        self.assertEqual(self.commands("`cargo test -p core --test visual --bin app -- filter` and `cargo run --example gate`"), [])

    def test_what_is_gone(self):
        self.assertEqual(self.commands("```sh\ncargo test -p core \\\n  --test gone\ncargo run --package=old\n```"),
                         [(2, "--test gone"), (4, "--package old")])
        self.assertEqual(self.commands("run: mkdir -p out && cargo test --bin gone", "a.yml"), [(1, "--bin gone")])
        self.assertEqual(self.commands("`cargo test -p ui --test visual`"), [(1, "--test visual")], "it is in core")
        self.assertEqual(self.commands("`cargo update -p toki`"), [(1, "-p toki")])
        self.assertEqual(self.commands("`cargo test -p old`", "docs/adr/0001-first.md"), [], "a record of the past")

    def test_only_cargo_s_own_and_only_whole_names(self):
        for text in ("`cargo update -p tokio`", "`cargo run --bin app -- --test other`", "`cargo install --bin rg ripgrep`",
                     "Start it with `cargo run --bin app`, then `ssh -p port host`.", "`cargo test -p core -p ui --test visual`"):
            with self.subTest(text=text):
                self.assertEqual(self.commands(text), [])
        self.assertEqual(self.commands("mkdir -p dist; docker run --test x | cargo generate-rpm -p crates/core\n"
                                       'cargo test --test "$t" -p $CRATE --bin <program>', "a.sh"), [])


class Adrs(unittest.TestCase):
    record = "<!-- licence -->\n# ADR 0001 — First\n\n- **Status:** Accepted\n"
    row = "| [0001](0001-first.md) | First | Accepted |\n"

    def adrs(self, index, **records):
        texts = {docs.INDEX: index, **{f"docs/adr/{n[1:].replace('_', '-')}.md": t for n, t in records.items()}}
        return [(p.what, p.why) for p in docs.check_adrs(texts)]

    def test_an_index_that_agrees(self):
        self.assertEqual(self.adrs(self.row, _0001_first=self.record), [])
        self.assertEqual(self.adrs(
            self.row.replace("Accepted", "Superseded by 0002") + "| [0002](0002-second.md) | Second | Accepted |\n",
            _0001_first=self.record.replace("Accepted", "Superseded by [ADR 0002](0002-second.md)"),
            _0002_second="# ADR 0002 — Second\n- **Status:** Accepted (2026-01-01)\n"), [])

    def test_a_year_or_a_number_after_an_adr_is_no_adr(self):
        for text in ("Decided in ADR 0001, 2026-12-11.", "ADR 0001 and 1024 bytes", "ADRs 0001 and 0001."):
            with self.subTest(text=text):
                self.assertEqual(self.adrs(self.row, _0001_first=self.record + text), [])

    def test_what_differs(self):
        for index, records, why in (
            ("", {"_0001_first": self.record}, "not listed"),
            (self.row, {}, "no such ADR"),
            (self.row * 2, {"_0001_first": self.record}, "already listed in line 1"),
            (self.row.replace("| First", "| Other"), {"_0001_first": self.record}, "has the title 'First', not 'Other'"),
            (self.row, {"_0001_first": self.record.replace("Accepted", "Proposed")}, "'Proposed'"),
            (self.row, {"_0001_first": "# ADR 0001 — First\n"}, "'nothing'"),
            (self.row, {"_0001_first": self.record, "_0001_again": self.record}, "two ADRs have this number"),
            (self.row, {"_0001_first": self.record + "See ADRs 0001, 0009 and 0001.\n"}, "no such ADR"),
        ):
            with self.subTest(why=why):
                problems = self.adrs(index, **records)
                self.assertTrue(any(why in p for _, p in problems), problems)


class Lists(unittest.TestCase):
    def test_a_workflow_and_a_crate_without_a_row(self):
        files = docs.Files([".github/workflows/a.yml", ".github/workflows/b.yml"])
        texts = {"docs/dev/ci.md": "| `a.yml` | x | calls `b.yml` |\n| `build` (`b.yml`) | fails |", "AGENTS.md": "| `one`, `two` | y |",
                 "CONTRIBUTING.md": "`two`\n| `one` | y |"}
        self.assertEqual(found(docs.check_lists(files, texts, {"one", "two"})),
                         [("CONTRIBUTING.md", 1, "two"), ("docs/dev/ci.md", 1, "b.yml")])


class MacosLanguages(unittest.TestCase):
    help_rs = 'const LANGUAGES: [&str; 2] = ["pt_PT", "es"];\n'
    check_sh = "#!/bin/sh\nfor language in en pt-PT es; do\n    true\ndone\n"

    def run_check(self, extra_files, help_rs=None, check_sh=None):
        names = [docs.HELP_RS, docs.MACOS_CHECK, *extra_files]
        texts = {
            docs.HELP_RS: self.help_rs if help_rs is None else help_rs,
            docs.MACOS_CHECK: self.check_sh if check_sh is None else check_sh,
        }
        return found(docs.check_macos_languages(docs.Files(names), texts))

    def test_matching_languages_pass(self):
        lprojs = [f"packaging/macos/{lang}.lproj/InfoPlist.strings" for lang in ("en", "pt-PT", "es")]
        self.assertEqual(self.run_check(lprojs), [])

    def test_missing_and_extra_macos_language_folders_fail(self):
        # Missing es.lproj/InfoPlist.strings (even if another file sits in es.lproj), plus an extra fr.lproj.
        lprojs = [
            "packaging/macos/en.lproj/InfoPlist.strings",
            "packaging/macos/pt-PT.lproj/InfoPlist.strings",
            "packaging/macos/es.lproj/other.txt",
            "packaging/macos/fr.lproj/InfoPlist.strings",
        ]
        self.assertEqual(
            self.run_check(lprojs),
            [
                ("packaging/macos", 1, "es.lproj/InfoPlist.strings"),
                ("packaging/macos/fr.lproj", 1, "fr.lproj"),
            ],
        )

    def test_check_sh_language_list_must_match_the_manual(self):
        lprojs = [f"packaging/macos/{lang}.lproj/InfoPlist.strings" for lang in ("en", "pt-PT", "es")]
        wrong = "#!/bin/sh\nfor language in en pt-PT de; do\n    true\ndone\n"
        self.assertEqual(
            self.run_check(lprojs, check_sh=wrong),
            [
                (docs.MACOS_CHECK, 2, "de"),
                (docs.MACOS_CHECK, 2, "es"),
            ],
        )

    def test_unreadable_language_lists_fail(self):
        lprojs = [f"packaging/macos/{lang}.lproj/InfoPlist.strings" for lang in ("en", "pt-PT", "es")]
        self.assertEqual(self.run_check(lprojs, help_rs="// no list\n"), [(docs.HELP_RS, 1, "LANGUAGES")])
        self.assertEqual(self.run_check(lprojs, check_sh="#!/bin/sh\n"), [(docs.MACOS_CHECK, 1, "for language in ...")])

    def test_missing_check_sh_fails(self):
        lprojs = [f"packaging/macos/{lang}.lproj/InfoPlist.strings" for lang in ("en", "pt-PT", "es")]
        files = docs.Files([docs.HELP_RS, *lprojs])
        texts = {docs.HELP_RS: self.help_rs}
        self.assertEqual(found(docs.check_macos_languages(files, texts)), [(docs.MACOS_CHECK, 1, docs.MACOS_CHECK)])


class Whole(unittest.TestCase):
    """The program itself, in a small repository of its own."""

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        row = "| `one` | the only crate |\n"
        for name, text in {
            "Cargo.toml": '[workspace]\nresolver = "2"\nmembers = ["crates/one"]\n',
            "Cargo.lock": 'version = 4\n\n[[package]]\nname = "one"\nversion = "0.1.0"\n',
            "crates/one/Cargo.toml": f'[package]\nname = "one"\nversion = "0.1.0"\nrepository = "{REPOSITORY}"\n',
            "crates/one/src/lib.rs": "", "AGENTS.md": row, "CONTRIBUTING.md": row,
            "docs/dev/ci.md": "| `ci.yml` | each pull request |\n", ".github/workflows/ci.yml": "name: ci\n",
            docs.INDEX: Adrs.row, "docs/adr/0001-first.md": Adrs.record,
        }.items():
            self.write(name, text)
        subprocess.run(["git", "init", "--quiet"], cwd=self.root, check=True)

    def write(self, name, text):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, "utf-8", newline="\n")

    def run_it(self, *arguments, accepted={}):
        out, err = StringIO(), StringIO()
        with (patch.object(docs, "ROOT", self.root), patch.object(docs, "ACCEPTED", accepted),
              patch.object(docs.sys, "argv", ["docs.py", *arguments]), redirect_stdout(out), redirect_stderr(err)):
            return docs.main(), out.getvalue() + err.getvalue()

    def test_exit_codes(self):
        code, said = self.run_it()
        self.assertEqual(code, 0, said)
        self.write("README.md", "\n[guide](docs/gone.md)\n")
        code, said = self.run_it()
        self.assertEqual(code, 1)
        self.assertIn("::error file=README.md,line=2,title=Documentation: link::docs/gone.md", said)
        self.assertEqual(self.run_it(), (code, said), "the same each time")
        self.assertEqual(self.run_it("--unknown")[0], 2)
        self.write("Cargo.toml", "not a manifest")
        code, said = self.run_it()
        self.assertEqual((code, "::error title=Documentation::nothing could be checked" in said), (2, True), said)

    def test_what_is_accepted_passes_and_what_is_right_again_is_said(self):
        self.write("README.md", "[guide](docs/gone.md)\n")
        accepted = {("README.md", "docs/gone.md"): "comes with the next release"}
        code, said = self.run_it(accepted=accepted)
        self.assertEqual((code, "comes with the next release" in said, "::error" in said), (0, True, False))
        self.write("docs/gone.md", "")
        code, said = self.run_it(accepted=accepted)
        self.assertEqual((code, "::warning file=README.md" in said), (0, True))

    def test_an_example_can_be_any_name_until_it_is_there(self):
        accepted = {("README.md", "docs/<language>/guide.md"): "the example of a language to add"}
        for language in ("es", "it", "pt_BR"):
            self.write("README.md", f"Copy it to `docs/{language}/guide.md`.\n")
            code, said = self.run_it(accepted=accepted)
            self.assertEqual((code, "::" in said), (0, False), said)
        # One part of the name, in that file, and nothing else.
        for gone in ("docs/it/gone.md", "docs/it/more/guide.md", "docs/it/guide.md.txt", "docs/guide.md"):
            self.write("README.md", f"Copy it to `{gone}`.\n")
            self.assertEqual(self.run_it(accepted=accepted)[0], 1, gone)
        self.write("README.md", "")
        self.write("docs/more.md", "Copy it to `docs/it/guide.md`.\n")
        self.assertEqual(self.run_it(accepted=accepted)[0], 1)
        self.write("docs/more.md", "")
        self.write("README.md", "Copy it to `docs/es/guide.md`.\n")
        self.write("docs/es/guide.md", "")
        code, said = self.run_it(accepted=accepted)
        self.assertEqual((code, "::warning file=README.md" in said), (0, True), said)

    def test_a_file_that_was_deleted_but_not_yet_committed_is_gone(self):
        self.write("README.md", "[guide](docs/guide.md)\n")
        self.write("docs/guide.md", "")
        subprocess.run(["git", "add", "."], cwd=self.root, check=True)
        self.assertEqual(self.run_it()[0], 0)
        os.remove(self.root / "docs/guide.md")
        self.assertEqual(self.run_it()[0], 1)

    def test_macos_languages_are_checked_by_main(self):
        self.write(docs.HELP_RS, 'const LANGUAGES: [&str; 1] = ["es"];\n')
        self.write("packaging/macos/en.lproj/InfoPlist.strings", "")
        self.write(docs.MACOS_CHECK, "#!/bin/sh\nfor language in en; do\n    true\ndone\n")
        code, said = self.run_it()
        self.assertEqual(code, 1, said)
        self.assertIn("es.lproj/InfoPlist.strings", said)
        self.assertIn("packaging/macos/check.sh", said)
        self.write("packaging/macos/es.lproj/InfoPlist.strings", "")
        self.write(docs.MACOS_CHECK, "#!/bin/sh\nfor language in en es; do\n    true\ndone\n")
        code, said = self.run_it()
        self.assertEqual(code, 0, said)


if __name__ == "__main__":
    unittest.main()
