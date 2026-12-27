# SPDX-License-Identifier: GPL-3.0-only
# shellcheck shell=bash
set -eu
check() {
    expected=$1
    shift
    actual=$(printf '%s\0' "$@" | bash scripts/ci-changes.sh pull_request)
    if [[ $actual != "$expected" ]]; then
        printf 'Unexpected CI selection for %s: %s\n' "$*" "$actual" >&2
        exit 1
    fi
}
skip=$'code=false\nperformance=false'
test_only=$'code=true\nperformance=false'
full=$'code=true\nperformance=true'
check "$skip" README.md .github/workflows/ci.yml
check "$skip" scripts/quality/coverage.py .github/workflows/scheduled.yml docs/dev/ci.md
check "$skip" .github/workflows/macos.yml .github/workflows/windows.yml
check "$skip" scripts/release/assets.py
check "$skip" LICENSE THIRD-PARTY-NOTICES.txt packaging/notices/parts.toml packaging/notices/texts/apache/LICENSE-2.0.txt
check "$test_only" packaging/macos/bundle.sh
check "$full" .cargo/config.toml
check "$full" scripts/quality/coverage.py scripts/ci-performance-build.sh
check "$test_only" packaging/windows/build.ps1 docs/guide.md tests/openssh/start.sh
check "$test_only" tests/fixtures/terminal/foo.bin tests/linux-binding/Dockerfile
check "$full" packaging/foo crates/shellglow-core/src/lib.rs
check "$full" crates/shellglow-ui/tests/startup.rs
check "$full" Cargo.lock
check "$full" crates/README.md
check "$full" scripts/ci-performance.sh
check "$full" unknown
check "$full" tests/fixtures/a.bin crates/shellglow-ui/ui/window.slint
check "$test_only" $'docs/file\ncrates/foo'
check "$full"
[[ $(printf '%s\0' .github/workflows/ci.yml | bash scripts/ci-changes.sh push) == "$full" ]]
[[ $(printf '%s\0' .github/workflows/scheduled.yml | bash scripts/ci-changes.sh push) == "$skip" ]]
