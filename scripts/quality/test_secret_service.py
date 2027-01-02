# SPDX-License-Identifier: GPL-3.0-only
"""secret_service.py passes on the repository as it is, and fails on every way the exceptions could widen."""

import copy
import tomllib
import unittest
from contextlib import redirect_stdout
from datetime import date, timedelta
from io import StringIO

import secret_service as guard

LOCK = tomllib.loads((guard.ROOT / "Cargo.lock").read_text(encoding="utf-8"))
DENY = tomllib.loads((guard.ROOT / "deny.toml").read_text(encoding="utf-8"))


class Lock(unittest.TestCase):
    def setUp(self):
        self.lock = copy.deepcopy(LOCK)

    def package(self, name, version):
        return next(p for p in self.lock["package"] if (p["name"], p["version"]) == (name, version))

    def problems(self):
        return guard.check_lock(self.lock)

    def test_the_repository(self):
        self.assertEqual(self.problems(), [])

    def test_a_new_parent(self):
        for name, (_, version, _) in guard.CHAIN.items():
            with self.subTest(name=name):
                self.setUp()
                self.package("ksni", "0.3.9")["dependencies"].append(f"{name} {version}")
                self.assertEqual(self.problems(), [f"{name} {version}: ksni 0.3.9 depends on it now"])

    def test_a_crate_of_ours_as_a_new_parent(self):
        ours = next(p for p in self.lock["package"] if p["name"] == "shellglow-ui")
        ours["dependencies"].append("zbus 4.4.0")
        self.assertEqual(self.problems(), ["zbus 4.4.0: shellglow-ui depends on it now"])

    def test_a_parent_named_without_its_version(self):
        # As Cargo writes it while only one version is there.
        self.package("ksni", "0.3.9")["dependencies"].append("keyring")
        self.assertEqual(self.problems(), ["keyring 3.6.3: ksni 0.3.9 depends on it now"])

    def test_a_parent_that_is_gone(self):
        keyring = self.package("keyring", "3.6.3")
        keyring["dependencies"] = [d for d in keyring["dependencies"] if not d.startswith("zbus")]
        self.assertEqual(self.problems(), ["zbus 4.4.0: keyring 3.6.3 no longer depends on it"])

    def test_another_old_version(self):
        for name, (_, version, _) in guard.CHAIN.items():
            with self.subTest(name=name):
                self.setUp()
                other = dict(self.package(name, version), version="2.0.0", dependencies=[])
                self.lock["package"].append(other)
                self.assertEqual(self.problems(), [f"{name}: expected only {version}, found {version}, 2.0.0"])

    def test_a_changed_version(self):
        self.package("zbus", "4.4.0")["version"] = "4.4.1"
        self.assertIn("zbus: expected only 4.4.0, found 4.4.1", self.problems())

    def test_the_old_crates_are_gone(self):
        self.lock["package"] = [p for p in self.lock["package"] if (p["name"], p["version"]) != ("zbus", "4.4.0")]
        self.assertIn("zbus: expected only 4.4.0, found none", self.problems())

    def test_a_newer_zbus_is_left_alone(self):
        zbus = next(p for p in self.lock["package"] if p["name"] == "zbus" and p["version"].startswith("5."))
        self.lock["package"].append(dict(zbus, version="7.0.0"))
        self.assertEqual(self.problems(), [])

    def test_another_source(self):
        for source in ("git+https://github.com/someone/zbus#abc", None):
            with self.subTest(source=source):
                self.setUp()
                self.package("zvariant", "4.2.0")["source"] = source
                self.assertEqual(self.problems(), ["zvariant 4.2.0: not from crates.io"])


class Exceptions(unittest.TestCase):
    def setUp(self):
        self.deny = copy.deepcopy(DENY)
        self.ignore = self.deny["advisories"]["ignore"]

    def problems(self, today=guard.LAST_DAY):
        return guard.check_exceptions(self.deny, today)

    def entry(self, advisory):
        return next(e for e in self.ignore if isinstance(e, dict) and e["id"] == advisory)

    def test_the_last_day_still_counts(self):
        self.assertEqual(self.problems(), [])

    def test_the_day_after(self):
        self.assertEqual(self.problems(guard.LAST_DAY + timedelta(days=1)), ["the exceptions ended on 2027-01-31"])

    def test_every_entry_is_held_to_its_limits(self):
        changes = {
            "a later end": lambda e: e.update(expiry="2027-02-28"),
            "no end": lambda e: e.pop("expiry"),
            "one more parent": lambda e: e["allow"].append("ksni@0.3.9"),
            "any parent": lambda e: e.pop("allow"),
        }
        for advisory in guard.ADVISORIES:
            for what, change in changes.items():
                with self.subTest(advisory=advisory, what=what):
                    self.setUp()
                    change(self.entry(advisory))
                    problems = self.problems()
                    self.assertEqual(len(problems), 1)
                    self.assertIn(advisory, problems[0])

    def test_an_entry_that_is_gone_or_there_twice(self):
        for advisory in guard.ADVISORIES:
            with self.subTest(advisory=advisory):
                self.setUp()
                self.ignore.append(advisory)
                self.assertEqual(self.problems(), [f"deny.toml: expected one entry for {advisory}, found 2"])
                self.ignore[:] = [e for e in self.ignore if advisory not in (e, isinstance(e, dict) and e["id"])]
                self.assertEqual(self.problems(), [f"deny.toml: expected one entry for {advisory}, found 0"])


class Main(unittest.TestCase):
    def run_on(self, today):
        said = StringIO()
        with redirect_stdout(said):
            code = guard.main(today=today)
        return code, said.getvalue()

    def test_says_what_is_accepted(self):
        code, said = self.run_on(date(2027, 1, 2))
        self.assertEqual(code, 0)
        self.assertEqual(said.count("::warning::"), len(guard.ADVISORIES))

    def test_fails_once_they_ended(self):
        code, said = self.run_on(date(2027, 2, 1))
        self.assertEqual(code, 1)
        self.assertIn("::error::", said)
        self.assertNotIn("::warning::", said)


if __name__ == "__main__":
    unittest.main()
