#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Builds one AUR recipe in a clean chroot, as Arch builds its own packages, and checks what comes out. Publishes
# nothing and needs no account. Only for the throwaway container run.sh starts: it changes the system it runs on,
# and lets the account that builds become root.
#
#   packaging/aur/check.sh <recipe folder> <the release's source tree>
#
# Of the source tree only LICENSE, THIRD-PARTY-NOTICES.txt, assets/fonts/*.txt and crates/shellglow-ui/Cargo.toml
# are read.
set -euo pipefail
recipe=$(realpath "${1:?usage: check.sh <recipe folder> <source tree>}")
source=$(realpath "${2:?usage: check.sh <recipe folder> <source tree>}")
work=/var/lib/shellglow-aur
# devtools names what it starts after it, and `docker exec` sets none.
export USER=${USER:-root}

fail() { echo "::error::$*"; exit 1; }
step() { printf '\n== %s\n' "$*"; }
field() { sed -n "s/^\t*$1 = //p" "$recipe/.SRCINFO" | head -n1; }

# Before anything is changed: never on somebody's own computer. Docker makes this file; `systemd-detect-virt` would
# take Arch Linux in WSL for a container.
[ -e /.dockerenv ] || fail "this is only for a throwaway container: use packaging/aur/run.sh"
[ "$(id -u)" = 0 ] || fail "run this as root: it makes a chroot"
package=$(field pkgbase)
version=$(field pkgver)
[ -n "$package" ] && [ -n "$version" ] || fail "$recipe/.SRCINFO names no package"

step "Tools"
pacman -Syu --noconfirm --needed devtools namcap > "/tmp/pacman.log" 2>&1 || { tail -n 30 /tmp/pacman.log; fail "pacman"; }
pacman -Q devtools namcap pacman
# systemd-nspawn has systemd run what it starts.
[ -d /run/systemd/system ] || fail "systemd isn't running here: use packaging/aur/run.sh"
useradd --create-home aurbuild
# makechrootpkg runs as an ordinary user and asks for root by itself.
echo 'aurbuild ALL=(ALL) NOPASSWD: ALL' > /etc/sudoers.d/aurbuild
mkdir -p "$work"
build=$(mktemp -d "$work/build.XXXXXX")
cp "$recipe/PKGBUILD" "$build/"
chown -R aurbuild: "$build"
chmod 755 "$build"
cd "$build"

step ".SRCINFO is what the PKGBUILD says"
runuser -u aurbuild -- makepkg --printsrcinfo | diff -u "$recipe/.SRCINFO" - || fail ".SRCINFO is out of date"

config=/usr/share/devtools
chroot() { # name, packages
  local name=$1; shift
  [ ! -d "$work/$name" ] || return 0
  mkarchroot -C "$config/pacman.conf.d/extra.conf" -M "$config/makepkg.conf.d/x86_64.conf" "$work/$name" "$@" \
    > /tmp/chroot.log 2>&1 || { tail -n 30 /tmp/chroot.log; fail "mkarchroot $name"; }
}

step "Build $package $version in a clean chroot"
mkdir -p "$work/chroots"
chroot chroots/root base-devel
arch-nspawn "$work/chroots/root" pacman -Syu --noconfirm
runuser -u aurbuild -- makechrootpkg -c -r "$work/chroots"
shopt -s nullglob
made=("$build/$package-$version"-*.pkg.tar.zst)
[ "${#made[@]}" = 1 ] || fail "expected one package, found ${#made[@]}"
file=${made[0]}

step "namcap"
{ namcap "$build/PKGBUILD"; namcap "$file"; } | tee /tmp/namcap.log
if grep -E '(^| )E: ' /tmp/namcap.log; then fail "namcap found an error"; fi

step "What is in it"
inside=$(mktemp -d "$work/inside.XXXXXX")
bsdtar -xf "$file" -C "$inside"
(cd "$inside" && find . -type f -printf '%M %s %P\n')
others=$(cd "$inside" && find . -mindepth 1 -maxdepth 1 ! -name usr ! -name '.*' -printf '%P ')
[ -z "$others" ] || fail "outside /usr: $others"
[ "$(ls "$inside/usr/share/licenses")" = "$package" ] || fail "its licences aren't in /usr/share/licenses/$package"
# Every text the release has to be passed on with, by its content: a release may name or place them otherwise.
kept=$(find "$inside/usr/share/licenses/$package" -type f -exec sha256sum {} + | cut -d' ' -f1)
for text in "$source/LICENSE" "$source/THIRD-PARTY-NOTICES.txt" "$source"/assets/fonts/*.txt; do
  [ -f "$text" ] || continue
  grep -qx "$(sha256sum < "$text" | cut -d' ' -f1)" <<< "$kept" || fail "the package lacks ${text#"$source"/}"
  echo "has ${text#"$source"/}"
done
grep -qx "$(sha256sum < "$source/LICENSE" | cut -d' ' -f1)" <<< "$kept" || fail "the package lacks LICENSE"
if [ "$package" = shellglow-bin ]; then
  released=$(mktemp -d "$work/released.XXXXXX")
  rpm=("$build"/*.x86_64.rpm)
  bsdtar -xf "${rpm[0]}" -C "$released"
  diff -r "$released/usr/bin" "$inside/usr/bin" || fail "the programs aren't those of the release"
  echo "the programs are those of the release"
fi

step "Install it where nothing else is, and start it"
chroot fresh pacman
cp "$file" "$work/fresh/root/package.pkg.tar.zst"
# The libraries opened while running, as the .rpm names them: none may be missing with only the package's own
# dependencies there.
python3 - "$source/crates/shellglow-ui/Cargo.toml" > "$work/fresh/root/libraries" <<'PY'
import sys, tomllib
with open(sys.argv[1], "rb") as f:
    names = tomllib.load(f)["package"]["metadata"]["generate-rpm"]["requires"]
names = [n.split("(")[0] for n in names if n.startswith("lib")]
if not names:
    sys.exit("no library in generate-rpm.requires")
print("\n".join(names))
PY
cat > "$work/fresh/root/start.sh" <<'EOS'
set -euo pipefail
version=$1
pacman -Syu --noconfirm > /dev/null
pacman -U --noconfirm /root/package.pkg.tar.zst
while read -r name; do
  ldconfig -p | grep -F "$name " > /dev/null || { echo "missing: $name"; exit 1; }
done < /root/libraries
for program in $(pacman -Qlq "$2" | grep '^/usr/bin/.'); do
  ldd "$program"
  if ldd "$program" | grep 'not found'; then exit 1; fi
done
shellglow --version | tee /tmp/version
grep -F "$version" /tmp/version > /dev/null
pacman -S --noconfirm --needed xorg-server-xvfb xorg-xauth ttf-dejavu > /dev/null
timeout 60 xvfb-run -a shellglow --screenshot /tmp/started.png
test -s /tmp/started.png
pacman -Rns --noconfirm "$2" > /dev/null
test ! -e /usr/bin/shellglow
EOS
arch-nspawn "$work/fresh" bash /root/start.sh "$version" "$package" || fail "the installed package doesn't start"

step "$package $version is fine"
