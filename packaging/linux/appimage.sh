#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-only
# Makes dist/Shellglow-<version>-<arch>.AppImage from target/release, for the machine it runs on (x86_64 or
# aarch64): one file that runs without installing. Run after: cargo build --release
#
# appimagetool and the AppImage runtime are pinned releases, checked against their SHA-256 before use.
set -eu
cd "$(dirname "$0")/../.."
arch=$(uname -m)
case "$arch" in
x86_64)
    tool_sha=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
    runtime_sha=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d
    ;;
aarch64)
    tool_sha=f0837e7448a0c1e4e650a93bb3e85802546e60654ef287576f46c71c126a9158
    runtime_sha=00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444
    ;;
*) echo "no AppImage for $arch" >&2; exit 1 ;;
esac
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)
[ -n "$version" ] || { echo "no version in Cargo.toml" >&2; exit 1; }

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
fetch() { # url sha file
    curl -fsSL --retry 3 -o "$3" "$1"
    echo "$2  $3" | sha256sum -c - >/dev/null || { echo "$1: unexpected SHA-256" >&2; exit 1; }
}
fetch "https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-$arch.AppImage" "$tool_sha" "$work/appimagetool"
fetch "https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-$arch" "$runtime_sha" "$work/runtime"
chmod +x "$work/appimagetool"

# The AppDir: the programs, and the desktop entry, icon and metadata the packages also install.
app="$work/Shellglow.AppDir"
mkdir -p "$app/usr/bin" "$app/usr/share/applications" "$app/usr/share/metainfo" \
    "$app/usr/share/icons/hicolor/scalable/apps" "$app/usr/share/doc/shellglow/fonts"
install -m 755 target/release/shellglow target/release/shellglow-mcp target/release/shellglow-script-worker "$app/usr/bin/"
install -m 644 packaging/shellglow.desktop "$app/usr/share/applications/shellglow.desktop"
install -m 644 packaging/shellglow.metainfo.xml "$app/usr/share/metainfo/shellglow.appdata.xml"
install -m 644 crates/shellglow-ui/ui/icons/logo.svg "$app/usr/share/icons/hicolor/scalable/apps/shellglow.svg"
install -m 644 LICENSE "$app/usr/share/doc/shellglow/LICENSE"
install -m 644 THIRD-PARTY-NOTICES.txt "$app/usr/share/doc/shellglow/THIRD-PARTY-NOTICES.txt"
install -m 644 assets/fonts/*.txt "$app/usr/share/doc/shellglow/fonts/"
cp "$app/usr/share/applications/shellglow.desktop" "$app/shellglow.desktop"
cp "$app/usr/share/icons/hicolor/scalable/apps/shellglow.svg" "$app/shellglow.svg"
cp "$app/shellglow.svg" "$app/.DirIcon"
ln -s usr/bin/shellglow "$app/AppRun"

mkdir -p dist
out="dist/Shellglow-$version-$arch.AppImage"
# No FUSE in a container: the tool unpacks itself instead of mounting.
ARCH="$arch" APPIMAGE_EXTRACT_AND_RUN=1 "$work/appimagetool" --no-appstream --runtime-file "$work/runtime" "$app" "$out"
chmod +x "$out"
# It must start: the program's own version, from inside the image.
APPIMAGE_EXTRACT_AND_RUN=1 "./$out" --version | grep -F "${version%%-*}" >/dev/null || { echo "$out doesn't start" >&2; exit 1; }
echo "wrote $out"
