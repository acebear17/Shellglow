#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Checks the workflows and the scripts (Linux x86_64): actionlint, with ShellCheck for what the workflows run;
# ShellCheck for the shell scripts; PSScriptAnalyzer's errors for the PowerShell ones, where pwsh has it.
set -euo pipefail
cd "$(dirname "$0")/../.."
tools=${RUNNER_TEMP:-$(mktemp -d)}/lint
mkdir -p "$tools"
# Pinned releases, checked against their SHA-256: update the two together.
fetch() { # address, SHA-256
  curl -sSfL --retry 3 "$1" -o "$tools/archive"
  echo "$2  $tools/archive" | sha256sum -c --quiet -
  tar -xf "$tools/archive" -C "$tools"
}
fetch https://github.com/rhysd/actionlint/releases/download/v1.7.12/actionlint_1.7.12_linux_amd64.tar.gz \
  8aca8db96f1b94770f1b0d72b6dddcb1ebb8123cb3712530b08cc387b349a3d8
fetch https://github.com/koalaman/shellcheck/releases/download/v0.12.0/shellcheck-v0.12.0.linux.x86_64.tar.xz \
  28827970d4166f58329182a0593f506ea54b40e34f18414ff43392baff9dc754
shellcheck=$tools/shellcheck-v0.12.0/shellcheck

bad=0
"$tools/actionlint" -color -shellcheck "$shellcheck" || bad=1
git ls-files -z '*.sh' | xargs -0 "$shellcheck" --severity=warning || bad=1

# A tag can be moved to other code; a commit can't.
if grep -nE '^[^#]*uses:' .github/workflows/*.yml | grep -vE 'uses: *(\./|[^ @]+@[0-9a-f]{40} +# v)'; then
  echo "::error title=Workflows::pin each action to a commit, with its version in a comment"
  bad=1
fi
# Its code and an attacker's pull request would run with this repository's own token and secrets.
if grep -nE '^ *(pull_request_target|workflow_run) *:|\bon:.*(pull_request_target|workflow_run)' .github/workflows/*.yml; then
  echo "::error title=Workflows::pull_request_target and workflow_run aren't used here: see docs/dev/ci.md"
  bad=1
fi

if command -v pwsh > /dev/null && pwsh -NoProfile -Command 'exit [int](-not (Get-Module -ListAvailable PSScriptAnalyzer))'; then
  # shellcheck disable=SC2016 # PowerShell's own variables
  git ls-files '*.ps1' | pwsh -NoProfile -Command '
    $found = $input | ForEach-Object { Invoke-ScriptAnalyzer -Path $_ -Severity Error, ParseError }
    $found | ForEach-Object { "::error file=$($_.ScriptPath),line=$($_.Line),title=$($_.RuleName)::$($_.Message)" }
    exit [int][bool]$found' || bad=1
elif [ -n "${CI:-}" ]; then
  echo "::error::the runner has no PSScriptAnalyzer any more: install it, or drop this check"
  bad=1
else
  echo "PSScriptAnalyzer isn't here: the PowerShell scripts were not checked"
fi
exit "$bad"
