# SPDX-License-Identifier: GPL-3.0-only
import unittest
from subprocess import CalledProcessError
from unittest.mock import patch

import advisories


class Advisories(unittest.TestCase):
    def test_locked_versions_from_the_same_repository_are_kept_together(self):
        def package(name, version, suffix=""):
            return dict(name=name, version=version, source="registry+index",
                        repository="https://github.com/org/project" + suffix)

        repos = advisories.repositories([
            package("pgp", "0.21.1", ".git"), package("pgp", "0.22.1", "/tree/main/pgp"),
            dict(name="local", source=None),
        ])
        self.assertEqual(repos, {"org/project": {"pgp": {"0.21.1", "0.22.1"}}})

    def test_old_pins_are_flagged_and_fixed_pins_are_clear(self):
        for version, bounds, affected in [
            ("0.21.1", ">= 0.12.0-alpha.2, <= 0.21.1", True),
            ("0.22.1", "<= 0.22.0", False),
            ("0.65.4", "<=0.65.4", True),
            ("0.66.1", "<=0.65.4", False),
            ("0.65.4", "<0.65", False),
            ("1.54.2", "= 1.54.0", False),
            ("3.14.0", ">= 0.2.0, < 3.9.0", False),
            ("0.2.5", "< v0.3.1", True),
            ("1.0.0-rc.2", "<1.0.0-rc.10", True),
            ("1.0.0", "<1.0.0-rc.10", False),
            ("1.0.0+build", "=1.0.0", True),
            ("1.0.0", "1.7.0>=, < 1.24.0", None),
            ("1.0.0", "unrecognized", None),
        ]:
            with self.subTest(bounds=bounds):
                self.assertIs(advisories.affected(version, bounds), affected)

    def test_pages_withdrawals_and_other_packages(self):
        item = dict(ghsa_id="GHSA-abcd-efgh-ijkl", severity="high", withdrawn_at=None,
                    vulnerabilities=[dict(package=dict(name="pgp", ecosystem="rust"),
                                          vulnerable_version_range="<= 0.22.0")])
        pages = [[dict(item, withdrawn_at="2026-01-01")], [item]]
        with patch.object(advisories, "pages", return_value=pages):
            hits = list(advisories.findings("org/repo", {"pgp": {"0.21.1", "0.22.1"}}))
            self.assertEqual(len(hits), 1)
            self.assertIn("0.21.1", hits[0])
            self.assertFalse(list(advisories.findings("org/repo", {"other": {"0.21.1"}})))

    def test_findings_and_incomplete_checks_fail_but_ambiguous_ranges_warn(self):
        packages = [dict(name="pgp", version="0.21.1", source="registry+index",
                         repository="https://github.com/rpgp/rpgp")]
        with patch.object(advisories, "direct_packages", return_value=packages), \
                patch.object(advisories, "findings") as findings, patch("builtins.print"):
            findings.return_value = [("pgp", "0.21.1", "GHSA-example", True)]
            self.assertEqual(advisories.main(), 1)
            findings.return_value = [("pgp", "0.21.1", "GHSA-example", None)]
            self.assertEqual(advisories.main(), 0)
            findings.side_effect = CalledProcessError(1, "gh")
            self.assertEqual(advisories.main(), 1)
