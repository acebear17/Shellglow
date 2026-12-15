# SPDX-License-Identifier: GPL-3.0-only
"""Check published GitHub repository advisories for direct Cargo dependencies."""

import json
import operator
import re
import subprocess
import sys
from collections import defaultdict


def repositories(packages):
    repos = defaultdict(lambda: defaultdict(set))
    for p in packages:
        if not p["source"]:
            continue
        url = (p.get("repository") or "").rstrip("/").removesuffix(".git")
        match = re.fullmatch(r"https://github\.com/([\w.-]+/[\w.-]+)(?:/.*)?", url)
        if match and not set(match[1].split("/")) & {".", ".."}:
            repos[match[1]][p["name"]].add(p["version"])
        else:
            print(f"::warning::No GitHub repository for {p['name']}. Check upstream manually.")
    return repos


def direct_packages():
    data = json.loads(subprocess.check_output(["cargo", "metadata", "--locked", "--format-version=1"]))
    direct = {d["pkg"] for node in data["resolve"]["nodes"] if node["id"] in data["workspace_members"]
              for d in node["deps"]}
    return [p for p in data["packages"] if p["id"] in direct]


def pages(repo):
    # Query the publisher directly. Newly published advisories can be missing from global search.
    return json.loads(subprocess.check_output([
        "gh", "api", "--paginate", "--slurp", f"repos/{repo}/security-advisories?state=published&per_page=100",
    ], timeout=90))


def version_key(text):
    """SemVer precedence, including numeric prerelease identifiers. Ignore build metadata."""
    match = re.fullmatch(r"v?(\d+)\.(\d+)(?:\.(\d+))?(?:-([\w.-]+))?", text.split("+")[0])
    if not match:
        return None
    pre = match[4]
    parts = [(0, int(x)) if x.isdigit() else (1, x) for x in pre.split(".")] if pre else []
    return int(match[1]), int(match[2]), int(match[3] or 0), pre is None, parts


def affected(version, bounds):
    """GitHub's comma-separated comparisons. Ask for review if the range is ambiguous."""
    ops = {"<": operator.lt, "<=": operator.le, ">": operator.gt, ">=": operator.ge, "=": operator.eq}
    current = version_key(version)
    if not current or not bounds or "||" in bounds:
        return None
    matches = []
    for term in bounds.split(","):
        match = re.fullmatch(r"(<=|>=|<|>|=)?\s*(\S+)", term.strip())
        if not match or (not match[1] and "," in bounds):
            return None
        limit = version_key(match[2])
        if limit is None:
            return None
        matches.append(ops[match[1] or "="](current, limit))
    return all(matches)


def findings(repo, packages):
    for page in pages(repo):
        for item in page:
            if item.get("withdrawn_at"):
                continue
            for vuln in item["vulnerabilities"]:
                package = vuln["package"]
                if package["ecosystem"] != "rust":
                    continue
                name = package["name"]
                for version in sorted(packages.get(name, ())):
                    result = affected(version, vuln.get("vulnerable_version_range"))
                    if result is not False:
                        yield name, version, item["ghsa_id"], result


def main():
    repos = repositories(direct_packages())
    if not repos:
        raise RuntimeError("No direct dependency repositories found")
    print(f"Checking {len(repos)} upstream repositories")
    failed = False
    for repo, packages in sorted(repos.items()):
        try:
            for name, version, ghsa, result in sorted(set(findings(repo, packages)), key=str):
                level = "error" if result else "warning"
                reason = "affected" if result else "check version range manually"
                if (name, version, ghsa) == ("x509-cert", "0.2.5", "GHSA-hx59-ghm8-pvc8"):
                    # The 0.2.5 source has no CrlBuilder. Keep the finding visible for review.
                    level, reason = "warning", "CrlBuilder absent from this release"
                print(f"::{level}::{name} {version} ({reason}) https://github.com/{repo}/security/advisories/{ghsa}")
                failed |= level == "error"
        except (subprocess.SubprocessError, ValueError, KeyError) as error:
            print(f"::error::Incomplete advisory check for {repo} ({type(error).__name__})")
            failed = True
    return int(failed)


if __name__ == "__main__":
    sys.exit(main())
