#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Downloads files of a published release and makes sure they are the ones the release key signed for, as the app checks
# an update (ADR 0019): the key signed SHA256SUMS, and that lists each file. Nothing is left in the folder otherwise.
#
#   scripts/release/published.sh 0.4.0 folder winget-manifests.zip Shellglow-0.4.0-x64.msi
#
# Needs gh with GH_TOKEN and GITHUB_REPOSITORY. The key is SHELLGLOW_RELEASE_KEY; where that isn't given, as to a pull
# request from a fork, the one in README.md.
set -euo pipefail
version=$1 folder=$2
shift 2
[ $# -gt 0 ] || { echo "which files?" >&2; exit 2; }
[ ! -e "$folder" ] || { echo "$folder is there already" >&2; exit 2; }
root=$(cd "$(dirname "$0")/../.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
prefix=MCowBQYDK2VwAyEA # an Ed25519 public key follows, as OpenSSL reads it
if [ -n "${SHELLGLOW_RELEASE_KEY:-}" ]; then
  { printf '%s' "$prefix" | base64 -d; printf '%s' "$SHELLGLOW_RELEASE_KEY" | base64 -d; } > "$work/key.der"
else
  grep -oE "${prefix}[A-Za-z0-9+/]{43}=" "$root/README.md" | head -n 1 | base64 -d > "$work/key.der"
fi
names=(--pattern SHA256SUMS --pattern SHA256SUMS.sig)
for name in "$@"; do names+=(--pattern "$name"); done
gh release download "v$version" --repo "$GITHUB_REPOSITORY" --dir "$work/files" "${names[@]}"
base64 -d "$work/files/SHA256SUMS.sig" > "$work/sig.bin"
openssl pkeyutl -verify -pubin -keyform DER -inkey "$work/key.der" -rawin -in "$work/files/SHA256SUMS" -sigfile "$work/sig.bin" \
  || { echo "::error::SHA256SUMS of $version isn't signed with the release key" >&2; exit 1; }
for name in "$@"; do
  # The whole name, once. A file the list doesn't have was never signed for.
  awk -v name="$name" '{ sub(/\r$/, "") } substr($0, 67) == name && length($1) == 64 { print; n++ } END { exit n != 1 }' \
    "$work/files/SHA256SUMS" >> "$work/wanted" || { echo "::error::SHA256SUMS of $version doesn't list $name once" >&2; exit 1; }
done
(cd "$work/files" && sha256sum --check --strict "$work/wanted")
mkdir -p "$folder"
for name in "$@"; do mv "$work/files/$name" "$folder/"; done
