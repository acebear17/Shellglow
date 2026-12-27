#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-only
# Makes dist/Shellglow.app from target/release, for the Mac it runs on (arm64 or x86_64), and signs it ad hoc
# (ADR 0067): the version comes from Cargo.toml and the oldest macOS from .cargo/config.toml, so neither is kept
# twice. Run on macOS after: cargo build --locked --release
#
# Needs resvg on PATH to draw the icon from the app's own logo: cargo install --locked resvg@0.49.0 (the version
# Slint already brings), and Apple's iconutil, plutil and codesign, which every Mac has.
set -eu
cd "$(dirname "$0")/../.."
here=packaging/macos
built=${CARGO_TARGET_DIR:-target}/release
id=io.github.acebear17.Shellglow

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)
# Info.plist takes numbers only: a pre-release (1.2.0-rc.1) is 1.2.0 there, as in the Windows installer.
numbers=${version%%-*}
echo "$numbers" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+$' || { echo "unexpected version '$version'" >&2; exit 1; }
minimum=$(sed -n 's/^MACOSX_DEPLOYMENT_TARGET = "\(.*\)"/\1/p' .cargo/config.toml)
echo "$minimum" | grep -Eq '^[0-9]+\.[0-9]+$' || { echo "no MACOSX_DEPLOYMENT_TARGET in .cargo/config.toml" >&2; exit 1; }
for program in shellglow shellglow-mcp; do
    [ -x "$built/$program" ] || { echo "$built/$program is missing: cargo build --locked --release first" >&2; exit 1; }
done
command -v resvg > /dev/null || { echo "resvg isn't installed: cargo install --locked resvg@0.49.0" >&2; exit 1; }

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# The icon: the logo of the window and the Linux packages, unchanged, on the 1024-pixel grid macOS icons share
# (the shape 824 pixels wide, centred), so it sits in the Dock at the size of the others. Drawn at every size
# Apple's .iconset names, from 16 to 512 points, each at one and two pixels per point.
margin=7.767 # 64 * 100 / 824: the logo's 64 units take 824 of 1024 pixels
sed -e "s|width=\"128\" height=\"128\" viewBox=\"0 0 64 64\"|width=\"1024\" height=\"1024\" viewBox=\"-$margin -$margin 79.534 79.534\"|" \
    crates/shellglow-ui/ui/icons/logo.svg > "$work/icon.svg"
grep -q 'viewBox="-' "$work/icon.svg" || { echo "logo.svg changed shape: update the icon's grid in $0" >&2; exit 1; }
set_dir="$work/Shellglow.iconset"
mkdir "$set_dir"
for points in 16 32 128 256 512; do
    resvg -w "$points" -h "$points" "$work/icon.svg" "$set_dir/icon_${points}x${points}.png"
    resvg -w $((points * 2)) -h $((points * 2)) "$work/icon.svg" "$set_dir/icon_${points}x${points}@2x.png"
done
iconutil -c icns -o "$work/Shellglow.icns" "$set_dir"

# The bundle. The bridge an AI program starts (ADR 0010) sits beside the app, where it looks for it. The worker
# scripts run in elsewhere (ADR 0056) isn't shipped: macOS can't shut it in yet, and Shellglow never starts it
# here, so it would only be a program nobody runs.
mkdir -p dist
app=dist/Shellglow.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
for program in shellglow shellglow-mcp; do
    install -m 755 "$built/$program" "$app/Contents/MacOS/$program"
done
sed -e "s/@VERSION@/$numbers/g" -e "s/@MINIMUM@/$minimum/g" "$here/Info.plist" > "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist" > /dev/null
printf 'APPL????' > "$app/Contents/PkgInfo"
install -m 644 "$work/Shellglow.icns" "$app/Contents/Resources/Shellglow.icns"
for lang in "$here"/*.lproj; do
    mkdir -p "$app/Contents/Resources/$(basename "$lang")"
    install -m 644 "$lang/InfoPlist.strings" "$app/Contents/Resources/$(basename "$lang")/InfoPlist.strings"
    plutil -lint "$app/Contents/Resources/$(basename "$lang")/InfoPlist.strings" > /dev/null
done
install -m 644 LICENSE "$app/Contents/Resources/LICENSE"
install -m 644 THIRD-PARTY-NOTICES.txt "$app/Contents/Resources/THIRD-PARTY-NOTICES.txt"
mkdir -p "$app/Contents/Resources/fonts"
install -m 644 assets/fonts/*.txt "$app/Contents/Resources/fonts/"

# Signed ad hoc, from the inside out, after the last change to the bundle: the helper, then the app, which seals
# Info.plist and the resources. This says the files are whole, not who made them: there is no Developer ID and
# no notarization (docs/install/macos.md). No entitlements are asked for.
codesign --force --sign - --identifier "$id.mcp" "$app/Contents/MacOS/shellglow-mcp"
codesign --force --sign - "$app"
codesign --verify --strict --deep --verbose=2 "$app"
echo "wrote $app ($version, macOS $minimum or later, $(uname -m))"
