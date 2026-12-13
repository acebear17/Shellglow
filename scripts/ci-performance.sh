#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-only
# The measurements of the CI performance job (ADR 0004 #1, ADR 0021 R4), from test programs already built:
# `$RUNNER_TEMP/programs` names those of the change (budgets=…, startup=…, idle=…, renderer=…) and, on a pull
# request, `$RUNNER_TEMP/programs-base` those of the commit it starts from. Both are measured here in turns, so
# that one machine, in one state, judges both. Each runs from its own crate's folder, as under cargo, and writes
# its results under `$GITHUB_WORKSPACE/target/budgets/<head|base>/run-<n>`.
# The two lists of programs set these.
# shellcheck disable=SC2154
set -eu
root=$GITHUB_WORKSPACE
sides="head"
if [ -f "$RUNNER_TEMP/programs-base" ]; then sides="base head"; fi

# Sets the programs and source folder of one side.
use() {
  if [ "$1" = base ]; then . "$RUNNER_TEMP/programs-base"; else . "$RUNNER_TEMP/programs"; fi
}

timed() {
  use "$1"
  export SHELLGLOW_BUDGET_DIR="$root/target/budgets/$1/run-$2"
  # Memory is measured in a program of its own: after the other budgets, freed memory is used again and the
  # idle tabs seem to cost nothing.
  (cd "$src/crates/shellglow-core" && "$budgets" an_idle_tab --nocapture)
  (cd "$src/crates/shellglow-core" && "$budgets" --skip an_idle_tab --nocapture)
  (cd "$src/crates/shellglow-ui" && SHELLGLOW_STARTUP_SAMPLE=1 "$startup" --nocapture)
}

# The order swaps every round, so that neither side always runs on the warmer machine.
for i in 1 2 3 4 5; do
  order=$sides
  if [ "$sides" != head ] && [ $((i % 2)) = 0 ]; then order="head base"; fi
  for side in $order; do timed "$side" "$i"; done
done
# The idle measurements take 30 s each and count only their own process's time: they run at once. Everything
# timed above ran alone.
pids=""
for i in 1 2 3; do
  for side in $sides; do
    (use "$side" && cd "$src/crates/shellglow-ui" && SHELLGLOW_BUDGET_DIR="$root/target/budgets/$side/run-$i" "$idle" --nocapture) &
    pids="$pids $!"
  done
done
for p in $pids; do
  wait "$p"
done
# Renderer evaluation (ADR 0021 R4): measures only, with the software renderer; never changes it.
use head
unset SHELLGLOW_BUDGET_DIR
cd "$src/crates/shellglow-ui"
SHELLGLOW_RENDERER_RESULTS="$root/target/renderer/$SHELLGLOW_BUDGET_NAME.md" "$renderer" --nocapture
