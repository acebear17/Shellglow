#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Refuses a release tag that isn't SemVer (vMAJOR.MINOR.PATCH, optionally -PRERELEASE), or whose version is not
# strictly greater, by SemVer precedence, than every release already published in the repository (drafts are
# ignored; pre-releases count). So a version can't be released twice, and no release can go backwards.
#
# Usage: scripts/check-release-version.sh <tag>
# Needs: gh and python3 on PATH, GH_TOKEN, GITHUB_REPOSITORY.
set -euo pipefail

tag="${1:?usage: check-release-version.sh <tag>}"
PUBLISHED=$(gh release list --repo "$GITHUB_REPOSITORY" --exclude-drafts --limit 1000 --json tagName --jq '.[].tagName')
export PUBLISHED

# The tag names reach Python as data (argument and environment), never as part of its source.
python3 - "$tag" <<'PY'
import os, re, sys

SEMVER = re.compile(
    r"^v(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)"
    r"(?:-((?:0|[1-9]\d*|\d*[A-Za-z-][0-9A-Za-z-]*)(?:\.(?:0|[1-9]\d*|\d*[A-Za-z-][0-9A-Za-z-]*))*))?"
    r"(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?$"
)

def key(tag):
    """SemVer 2.0.0 precedence: build metadata is ignored; a pre-release sorts before its release."""
    m = SEMVER.match(tag)
    if not m:
        return None
    core = tuple(int(m.group(i)) for i in (1, 2, 3))
    if m.group(4) is None:
        return core + ((1,),)
    ids = tuple((0, int(p), "") if p.isdigit() else (1, 0, p) for p in m.group(4).split("."))
    return core + ((0,) + ids,)

new = sys.argv[1]
new_key = key(new)
if new_key is None:
    sys.exit(f"{new} is not a SemVer release tag (vMAJOR.MINOR.PATCH, optionally -PRERELEASE)")

published = os.environ.get("PUBLISHED", "").split()
newest = None
for t in published:
    k = key(t)
    if k is None:
        print(f"ignoring {t}: not a SemVer tag")
    elif newest is None or k > newest[0]:
        newest = (k, t)

if newest is None:
    print(f"{new}: no release published yet, so it may be released")
elif new_key > newest[0]:
    print(f"{new} is newer than the latest release, {newest[1]}")
else:
    sys.exit(f"{new} is not newer than the latest release, {newest[1]}: refusing to release it")
PY
