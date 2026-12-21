#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-only
# Makes dist/Shellglow-<version>-<arch>.flatpak from the .deb in dist, for the machine it runs on (x86_64 or
# aarch64): the same programs, on the Freedesktop runtime (ADR 0017 item 6). Needs flatpak, flatpak-builder and
# desktop-file-utils, with org.freedesktop.Platform and org.freedesktop.Sdk 25.08 installed from Flathub.
set -eu
cd "$(dirname "$0")/../.."
case "$(uname -m)" in
x86_64) arch=x86_64 debarch=amd64 ;;
aarch64) arch=aarch64 debarch=arm64 ;;
*) echo "no Flatpak for $(uname -m)" >&2; exit 1 ;;
esac
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)
[ -n "$version" ] || { echo "no version in Cargo.toml" >&2; exit 1; }
deb=$(find dist -maxdepth 1 -name "shellglow_*_$debarch.deb" -print -quit)
[ -n "$deb" ] || { echo "no $debarch .deb in dist" >&2; exit 1; }

# The manifest takes the unpacked .deb from beside it.
rm -rf packaging/flatpak/deb
dpkg-deb -x "$deb" packaging/flatpak/deb
work=$(mktemp -d)
trap 'rm -rf "$work" packaging/flatpak/deb' EXIT
# No FUSE on every build machine: the build folder is written directly.
flatpak-builder --disable-rofiles-fuse --force-clean --state-dir="$work/state" --repo="$work/repo" \
    "$work/build" packaging/flatpak/io.github.acebear17.Shellglow.yml
out="dist/Shellglow-$version-$arch.flatpak"
# A bundle knows where its runtime comes from, so installing it fetches the runtime from Flathub.
flatpak build-bundle --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo "$work/repo" "$out" \
    io.github.acebear17.Shellglow
echo "wrote $out"
