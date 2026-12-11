#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-only
# The measurements of the CI performance job (ADR 0004 #1, ADR 0021 R4), from test programs already built:
# `$RUNNER_TEMP/programs` names them (budgets=…, startup=…, idle=…, renderer=…). Each runs from its own crate's
# folder, as under cargo, and writes its results under `$GITHUB_WORKSPACE/target`.
set -eu
. "$RUNNER_TEMP/programs"
root=$GITHUB_WORKSPACE
for i in 1 2 3; do
  export SHELLGLOW_BUDGET_DIR="$root/target/budgets/run-$i"
  (cd "$root/crates/shellglow-core" && "$budgets" --nocapture)
  (cd "$root/crates/shellglow-ui" && SHELLGLOW_STARTUP_SAMPLE=1 "$startup" --nocapture)
done
# The idle measurements take 30 s each and count only their own process's time: the three run at once. Everything
# timed above ran alone.
pids=""
for i in 1 2 3; do
  (cd "$root/crates/shellglow-ui" && SHELLGLOW_BUDGET_DIR="$root/target/budgets/run-$i" "$idle" --nocapture) &
  pids="$pids $!"
done
for p in $pids; do
  wait "$p"
done
# Renderer evaluation (ADR 0021 R4): measures only, with the software renderer; never changes it.
unset SHELLGLOW_BUDGET_DIR
cd "$root/crates/shellglow-ui"
SHELLGLOW_RENDERER_RESULTS="$root/target/renderer/$SHELLGLOW_BUDGET_NAME.md" "$renderer" --nocapture
