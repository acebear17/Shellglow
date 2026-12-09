# SPDX-License-Identifier: GPL-3.0-only
# Merges docs/benchmarks/renderer-skia-<id>.md from every reference machine into docs/benchmarks/renderer-skia.md.
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..\..')
cargo test --release -p shellglow-ui --test renderer -- --ignored collect --nocapture
exit $LASTEXITCODE
