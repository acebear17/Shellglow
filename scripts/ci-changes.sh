# SPDX-License-Identifier: GPL-3.0-only
# Read git diff -z, including both names of a rename. Unknown or empty diffs run everything.
set -eu
code=false
performance=false
seen=false
while IFS= read -r -d '' path; do
    seen=true
    case "$path" in
        docs/adr/*|docs/privacy/*|docs/design-principles.md|LICENSE|.github/ISSUE_TEMPLATE/*|.github/pull_request_template.md|.github/workflows/release.yml) continue ;;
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
