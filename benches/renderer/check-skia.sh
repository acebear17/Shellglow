#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-only
# Checks a downloaded Skia binaries file against skia-binaries.sha256 and prints the line that points the
# build at it. Usage: eval "$(sh benches/renderer/check-skia.sh /path/to/skia-binaries-....tar.gz)"
set -eu
file="${1:?usage: check-skia.sh <skia-binaries file>}"
here="$(cd "$(dirname "$0")" && pwd)"
[ -f "$file" ] || { echo "no such file: $file" >&2; exit 1; }
sum="$(sha256sum "$file" | cut -d' ' -f1)"
if ! grep -v '^#' "$here/skia-binaries.sha256" | grep -qi "^$sum "; then
    echo "SHA-256 $sum of $(basename "$file") is not listed in benches/renderer/skia-binaries.sha256; refusing it" >&2
    exit 1
fi
full="$(cd "$(dirname "$file")" && pwd)/$(basename "$file")"
printf 'export SKIA_BINARIES_URL=%s\n' "'file://$full'"
