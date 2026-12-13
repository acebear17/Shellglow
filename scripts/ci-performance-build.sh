#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Builds what scripts/ci-performance.sh measures, from this checkout and, where the folder `base` holds another
# commit, from that one too. Writes `$RUNNER_TEMP/programs` and `$RUNNER_TEMP/programs-base`.
#
# One build of everything measured. Without LTO: a little slower code than the release, so a budget
# met here is met there too, and the base is built the same way. Each test runs from its own crate's
# folder, as under cargo, and writes its results to an absolute path.
set -eo pipefail
build() { # source folder, list of programs to write
  (cd "$1" && cargo test --locked --release -p shellglow-core -p shellglow-ui --test budgets --test startup \
    --test idle --test renderer --no-run --message-format=json > "$2.json")
  printf "src='%s'\n" "$1" > "$2"
  for t in budgets startup idle renderer; do
    path=$(grep -o "\"executable\":\"[^\"]*[/\\\\]$t-[^\"]*\"" "$2.json" | head -1 | cut -d'"' -f4 | sed 's#\\\\#/#g')
    [ -n "$path" ] || { echo "no test program for $t"; exit 1; }
    # Read back as shell: quoted, so a path with spaces stays one word.
    printf "%s='%s'\n" "$t" "$(printf '%s' "$path" | sed "s/'/'\\\\''/g")" >> "$2"
  done
  cat "$2"
}
build "$PWD" "$RUNNER_TEMP/programs"
# The budget gate too, with both packages named: for shellglow-core alone its dependencies get other
# features, and cargo would build them and core a second time.
cargo build --locked --release -p shellglow-core -p shellglow-ui --example budget_gate
if [ -d base ]; then
  # Beside the checkout, not inside it, so that it takes no settings from the change. It starts from a
  # copy of what was just built, which spares building every dependency again. The workspace's own
  # crates are removed from the copy: the base's sources are older than they are, so cargo would take
  # them as up to date and measure the change against itself.
  mv base ../base
  # Time both application binaries with the same startup probe harness. The gate checks
  # the absolute limit after all five samples, including when the base predates sampling.
  cp crates/shellglow-ui/tests/startup.rs ../base/crates/shellglow-ui/tests/startup.rs
  cp -a target ../base/target
  (cd ../base && cargo clean --release --workspace)
  build "$(cd ../base && pwd)" "$RUNNER_TEMP/programs-base"
  own=$(grep '"reason":"compiler-artifact"' "$RUNNER_TEMP/programs-base.json" | grep '"package_id":"path+file' || true)
  if [ -z "$own" ] || printf '%s\n' "$own" | grep '"fresh":true' > /dev/null; then
    echo "the base was not built from its own sources"; exit 1
  fi
fi
