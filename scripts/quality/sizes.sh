#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-only
# Turns lines of `name<TAB>size<TAB>size before` (bytes; the last may be empty) into a Markdown table.
# There is no size budget: this only reports. Runs in the CI containers, which have no Python.
set -eu
awk -F '\t' '
  BEGIN { print "| File | Size | Before | Change | |"; print "|---|---|---|---|---|" }
  NF >= 2 {
    if ($3 == "") printf "| `%s` | %.2f MB | none | new | |\n", $1, $2 / 1e6
    else printf "| `%s` | %.2f MB | %.2f MB | %+.0f kB | %+.2f %% |\n", $1, $2 / 1e6, $3 / 1e6, ($2 - $3) / 1e3, ($2 - $3) * 100 / $3
    n++
  }
  END { if (!n) { print "nothing to measure" > "/dev/stderr"; exit 1 } }'
