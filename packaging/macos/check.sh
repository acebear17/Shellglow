#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-only
# Checks a Shellglow disk image the way a person installs it, on a Mac that may not be the one that built it:
#   sh packaging/macos/check.sh dist/Shellglow-<version>-macos-<arch>.dmg <arm64|x86_64>
# It mounts the image, copies the app out as Finder would, and checks its signature, Info.plist, icon, the
# architecture and oldest macOS of every program, and that nothing links to a library outside macOS. Then it
# starts the copy with a new, empty profile: its version, a picture of the window drawn off screen, and a start
# through Launch Services that is asked to quit (twice, so the profile it wrote is read again).
#
# Only made-up data: the profile is a new folder, removed at the end, and no host is added.
set -eu
# The image as named from where the check was started, before moving to the repository.
dmg=$(cd "$(dirname "$1")" && pwd -P)/$(basename "$1")
want_arch=$2
cd "$(dirname "$0")/../.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)
numbers=${version%%-*}
minimum=$(sed -n 's/^MACOSX_DEPLOYMENT_TARGET = "\(.*\)"/\1/p' .cargo/config.toml)
id=io.github.acebear17.Shellglow
case "$(basename "$dmg")" in
"Shellglow-$version-macos-$want_arch.dmg") ;;
*) echo "$dmg isn't named Shellglow-$version-macos-$want_arch.dmg" >&2; exit 1 ;;
esac

work=$(mktemp -d)
mounted=""
started=""
cleanup() {
    if [ -n "$started" ]; then pkill -f "$work/Applications/Shellglow.app/Contents/MacOS/shellglow" || true; fi
    if [ -n "$mounted" ]; then hdiutil detach -quiet "$mounted" || hdiutil detach -quiet -force "$mounted" || true; fi
    rm -rf "$work"
}
trap cleanup EXIT
fail() { echo "::error::$*" >&2; exit 1; }
# Asked to quit by its bundle id below, a Shellglow already open would be the one that quits.
if pgrep -x shellglow > /dev/null; then fail "quit Shellglow first: this check asks Shellglow to quit by its name"; fi
# The vault is the account's, whatever profile the check starts Shellglow with: keep a real one out of reach. Its
# folder is under the home the user database gives, as Shellglow finds it, not under $HOME.
account_home=$(id -P "$(id -u)" | cut -d: -f9)
[ -n "$account_home" ] || fail "couldn't tell this account's home folder"
if [ -e "$account_home/Library/Application Support/Shellglow/vault.sgv" ]; then
    fail "this account has a Shellglow vault: run the check in another account or a virtual Mac"
fi

# The disk: the app, a link to /Applications, its icon, and nothing else.
hdiutil verify -quiet "$dmg"
mounted="$work/disk"
mkdir "$mounted"
hdiutil attach -quiet -readonly -nobrowse -noautoopen -mountpoint "$mounted" "$dmg"
[ "$(readlink "$mounted/Applications")" = /Applications ] || fail "the disk has no link to /Applications"
[ -d "$mounted/Shellglow.app" ] || fail "the disk has no Shellglow.app"
[ -f "$mounted/.VolumeIcon.icns" ] || fail "the disk has no icon"
extra=$(find "$mounted" -mindepth 1 -maxdepth 1 ! -name Shellglow.app ! -name Applications ! -name .VolumeIcon.icns \
    ! -name .fseventsd ! -name .Trashes)
[ -z "$extra" ] || fail "unexpected on the disk: $extra"

# Copied out as Finder copies it, into a folder of its own that stands for /Applications.
mkdir "$work/Applications"
ditto "$mounted/Shellglow.app" "$work/Applications/Shellglow.app"
# Spotlight can hold a new disk for a moment.
hdiutil detach -quiet "$mounted" || hdiutil detach -quiet -force "$mounted"
mounted=""
app="$work/Applications/Shellglow.app"

# Signed ad hoc, whole, every program in it.
codesign --verify --strict --deep --verbose=2 "$app"
codesign --display --verbose=2 "$app" 2>&1 | grep -q '^Signature=adhoc' || fail "the app isn't signed ad hoc"
programs=$(find "$app/Contents/MacOS" -mindepth 1 -maxdepth 1 -exec basename {} \; | sort | tr '\n' ' ')
[ "$programs" = "shellglow shellglow-mcp " ] || fail "the app holds the programs $programs, not shellglow and shellglow-mcp"
for program in "$app"/Contents/MacOS/*; do
    codesign --verify --strict "$program" || fail "$(basename "$program") isn't signed"
done
# What Gatekeeper says of a copy from the internet: without a Developer ID and notarization it refuses until
# the person allows it in System Settings (docs/install/macos.md). Shown, not judged.
echo "Gatekeeper: $(spctl --assess --type execute --verbose=2 "$app" 2>&1 | tr '\n' ' ')"

# Info.plist, as bundle.sh wrote it from Cargo.toml and .cargo/config.toml.
plist="$app/Contents/Info.plist"
plutil -lint "$plist" > /dev/null
read_key() { plutil -extract "$1" raw -o - "$plist"; }
[ "$(read_key CFBundleIdentifier)" = "$id" ] || fail "CFBundleIdentifier is $(read_key CFBundleIdentifier)"
[ "$(read_key CFBundleExecutable)" = shellglow ] || fail "CFBundleExecutable is $(read_key CFBundleExecutable)"
[ "$(read_key CFBundleName)" = Shellglow ] || fail "CFBundleName is $(read_key CFBundleName)"
[ "$(read_key CFBundleShortVersionString)" = "$numbers" ] || fail "CFBundleShortVersionString isn't $numbers"
[ "$(read_key CFBundleVersion)" = "$numbers" ] || fail "CFBundleVersion isn't $numbers"
[ "$(read_key LSMinimumSystemVersion)" = "$minimum" ] || fail "LSMinimumSystemVersion isn't $minimum"
[ "$(read_key CFBundlePackageType)" = APPL ] || fail "CFBundlePackageType isn't APPL"
icon="$app/Contents/Resources/$(read_key CFBundleIconFile).icns"
[ -s "$icon" ] || fail "no icon at $icon"
# Every size of the icon, each at one and two pixels per point.
iconutil -c iconset -o "$work/icon.iconset" "$icon"
for points in 16 32 128 256 512; do
    for name in "icon_${points}x${points}.png" "icon_${points}x${points}@2x.png"; do
        [ -s "$work/icon.iconset/$name" ] || fail "the icon has no $name"
    done
done
for file in "$app/Contents/Resources/LICENSE" "$app/Contents/Resources/fonts/OFL-JetBrainsMono.txt" \
    "$app/Contents/Resources/fonts/OFL-CascadiaMono.txt" "$app/Contents/Resources/fonts/OFL-FiraCode.txt" \
    "$app/Contents/Resources/fonts/LICENSE-Hack.txt" "$app/Contents/Resources/fonts/OFL-SourceCodePro.txt"; do
    [ -s "$file" ] || fail "$file is missing"
done
cmp THIRD-PARTY-NOTICES.txt "$app/Contents/Resources/THIRD-PARTY-NOTICES.txt" \
    || fail "the notices of third-party parts aren't in the app as they are in the repository"
for language in en de fr pt-PT es; do
    [ -s "$app/Contents/Resources/$language.lproj/InfoPlist.strings" ] || fail "the $language words are missing"
done

# Every program: the expected architecture alone, the oldest macOS from .cargo/config.toml, and only macOS's own
# libraries (no Homebrew, no build folder, nobody's home).
for program in shellglow shellglow-mcp; do
    file="$app/Contents/MacOS/$program"
    [ -x "$file" ] || fail "$program is missing or can't be run"
    archs=$(lipo -archs "$file")
    [ "$archs" = "$want_arch" ] || fail "$program is built for '$archs', not $want_arch"
    minos=$(otool -l "$file" | awk '/LC_BUILD_VERSION/ { found = 1 } found && $1 == "minos" { print $2; exit }')
    [ "$minos" = "$minimum" ] || fail "$program is built for macOS $minos, not $minimum"
    otool -L "$file" | tail -n +2 | awk '{ print $1 }' > "$work/libraries"
    if grep -Ev '^(/usr/lib/|/System/Library/)' "$work/libraries"; then
        fail "$program needs the libraries above, which macOS doesn't have"
    fi
    if otool -l "$file" | grep -A2 LC_RPATH | grep -q ' path '; then
        fail "$program looks for libraries in other folders (LC_RPATH)"
    fi
    echo "$program: $archs, macOS $minos or later, $(wc -l < "$work/libraries" | tr -d ' ') system libraries, $(du -k "$file" | cut -f1) KB"
done

# Crash reports macOS kept before any of this, so only new ones count.
reports=$HOME/Library/Logs/DiagnosticReports
crashes() { find "$reports" -maxdepth 1 -name 'shellglow*' 2> /dev/null | wc -l | tr -d ' '; }
crashed_before=$(crashes)

# It starts. --version needs no window, and must end well, not only print.
said=$("$app/Contents/MacOS/shellglow" --version) || fail "--version didn't end well"
case "$said" in *"Shellglow $version"*) ;; *) fail "--version doesn't say $version" ;; esac

# Drawn: the whole window, off screen and from made-up data, which needs the window system but no profile.
# perl ends a start that hangs; macOS has no timeout program.
within() { perl -e 'alarm shift; exec @ARGV' "$@"; }
within 60 "$app/Contents/MacOS/shellglow" --screenshot "$work/window.png"
[ -s "$work/window.png" ] || fail "--screenshot drew nothing"
echo "picture: $(sips -g pixelWidth -g pixelHeight "$work/window.png" | tail -n 2 | tr -s ' \n' ' ')"

# Started as Finder starts it, with a new profile, then asked to quit by an Apple Event, as the Dock's Quit and
# logging out ask. It must end in order, through Shellglow's own last steps (ADR 0067), and not by crashing. The
# socket other starts hand over through (ADR 0057) shows they began: it is there while Shellglow runs, and only
# the first of those steps takes it away. A later step that panics leaves a crash report, checked below.
# Twice, so the second start reads what the first kept.
profile="$work/profile"
claims="$account_home/Library/Caches/Shellglow/claims"
door() { find "$claims" -maxdepth 1 -name 'instance*.sock' 2> /dev/null | grep -q .; }
# One left by a Shellglow that was stopped in an earlier run; none runs now (checked above), as at its own start.
find "$claims" -maxdepth 1 -name 'instance*.sock' -delete 2> /dev/null || true
for round in 1 2; do
    open -n -g -a "$app" --args --profile "$profile"
    started=1
    for _ in $(seq 1 60); do
        pgrep -f "$app/Contents/MacOS/shellglow" > /dev/null && break
        sleep 1
    done
    pgrep -f "$app/Contents/MacOS/shellglow" > /dev/null || fail "start $round: Shellglow didn't start through Launch Services"
    # Long enough to open the profile and draw.
    sleep 10
    pgrep -f "$app/Contents/MacOS/shellglow" > /dev/null || fail "start $round: Shellglow ended by itself"
    door || fail "start $round: Shellglow doesn't listen for other starts"
    osascript -e "tell application id \"$id\" to quit" || fail "start $round: Shellglow didn't take the request to quit"
    for _ in $(seq 1 60); do
        pgrep -f "$app/Contents/MacOS/shellglow" > /dev/null || break
        sleep 1
    done
    if pgrep -f "$app/Contents/MacOS/shellglow" > /dev/null; then fail "start $round: Shellglow didn't quit"; fi
    if door; then fail "start $round: Shellglow ended without its own last steps"; fi
    started=""
    [ -n "$(ls -A "$profile" 2> /dev/null)" ] || fail "start $round: nothing was kept in the profile"
    kept=$(find "$profile" -type f | wc -l | tr -d ' ')
    echo "start $round: started, drew, quit in order; the profile holds $kept files"
done
# A crash leaves a report in the profile (ADR 0004 #6), and macOS keeps its own, written a moment later.
sleep 5
if find "$profile" -path '*crash*' -type f | grep -q .; then fail "Shellglow left a crash report"; fi
[ "$(crashes)" = "$crashed_before" ] || fail "macOS recorded a crash of Shellglow in $reports"
echo "checked $dmg"
