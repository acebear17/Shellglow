#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-only
# Makes dist/Shellglow-<version>-macos-<arch>.dmg from dist/Shellglow.app (bundle.sh): the app, a link to
# /Applications to drag it onto, and the app's icon on the disk. Run on macOS after bundle.sh.
set -eu
cd "$(dirname "$0")/../.."
app=dist/Shellglow.app
[ -d "$app" ] || { echo "$app is missing: run packaging/macos/bundle.sh first" >&2; exit 1; }
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)
# The machine's own architecture, in Apple's words: what the programs were built for (check.sh makes sure).
arch=$(uname -m)
case "$arch" in arm64 | x86_64) ;; *) echo "no disk image for $arch" >&2; exit 1 ;; esac
out="dist/Shellglow-$version-macos-$arch.dmg"

work=$(mktemp -d)
mounted=""
cleanup() {
    if [ -n "$mounted" ]; then hdiutil detach -quiet "$mounted" || hdiutil detach -quiet -force "$mounted" || true; fi
    rm -rf "$work"
}
trap cleanup EXIT

# ditto keeps what cp may not: the signature's extended attributes, links and modes.
stage="$work/Shellglow"
mkdir "$stage"
ditto "$app" "$stage/Shellglow.app"
ln -s /Applications "$stage/Applications"
cp "$app/Contents/Resources/Shellglow.icns" "$stage/.VolumeIcon.icns"

# Written first as a disk that can be changed, to mark its icon, then compressed (LZMA, which macOS reads from
# 10.15 on) into the one that ships.
hdiutil create -quiet -volname Shellglow -srcfolder "$stage" -fs HFS+ -format UDRW -ov "$work/rw.dmg"
mounted="$work/mount"
mkdir "$mounted"
hdiutil attach -quiet -nobrowse -noautoopen -readwrite -mountpoint "$mounted" "$work/rw.dmg"
xcrun SetFile -a C "$mounted"
# Spotlight can hold a new disk for a moment.
hdiutil detach -quiet "$mounted" || hdiutil detach -quiet -force "$mounted"
mounted=""
rm -f "$out"
hdiutil convert -quiet "$work/rw.dmg" -format ULMO -o "$out"
hdiutil verify -quiet "$out"
echo "wrote $out"
