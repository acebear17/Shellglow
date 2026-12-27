# SPDX-License-Identifier: GPL-3.0-only
# shellcheck shell=bash
# Read git diff -z, including both names of a rename. Unknown or empty diffs run everything.
set -eu
code=false
performance=false
seen=false
while IFS= read -r -d '' path; do
    seen=true
    case "$path" in
        docs/adr/*|docs/privacy/*|docs/design-principles.md|LICENSE|THIRD-PARTY-NOTICES.txt|.github/ISSUE_TEMPLATE/*|.github/pull_request_template.md|.github/workflows/release.yml) continue ;;
        # Not part of the app or of what ci.yml builds; the quality job checks them on every pull request.
        .github/workflows/packages.yml|.github/workflows/scheduled.yml|scripts/quality/*|scripts/release/*|packaging/notices/*|docs/dev/ci.md) continue ;;
        # Checked by its own run on the pull request that changes it.
        .github/workflows/macos.yml|.github/workflows/windows.yml) continue ;;
        .github/workflows/*) if [[ $1 == pull_request ]]; then continue; fi ;;
        */*) ;;
        *.md) continue ;;
    esac
    code=true
    case "$path" in
        docs/*|packaging/*|tests/fixtures/*|tests/openssh/*|tests/linux-binding/*) ;;
        *) performance=true ;;
    esac
done
if [[ $seen == false ]]; then code=true; performance=true; fi
printf 'code=%s\nperformance=%s\n' "$code" "$performance"
