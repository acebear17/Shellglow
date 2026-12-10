#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-only
# Merges docs/benchmarks/renderer-skia-<id>.md from every reference machine into docs/benchmarks/renderer-skia.md.
set -eu
cd "$(dirname "$0")/../.."
exec cargo test --release -p shellglow-ui --test renderer -- --ignored collect --nocapture
