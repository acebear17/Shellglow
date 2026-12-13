#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Installs the last release, runs it, installs this build's package over it, and removes that again: the new
# version must be the one installed, must start, and what the person had must survive both.
# For a throwaway container: scripts/quality/upgrade.sh <deb|rpm> <old package> <new package> <new version>
set -euo pipefail
kind=$1 old=$(realpath "$2") new=$(realpath "$3") version=${4%%-*}

case "$kind" in
  deb)
    apt-get update -qq
    apt-get install -y -qq xvfb xauth fonts-dejavu-core > /dev/null
    install_package() { apt-get install -y -qq "$1" > /dev/null; }
    remove_package() { apt-get remove -y -qq shellglow > /dev/null; }
    ;;
  rpm)
    dnf install -y -q xorg-x11-server-Xvfb xorg-x11-xauth dejavu-sans-mono-fonts > /dev/null
    install_package() { dnf install -y -q "$1" > /dev/null; }
    remove_package() { dnf remove -y -q shellglow > /dev/null; }
    ;;
  *) echo "unknown kind of package: $kind"; exit 1 ;;
esac

data=${XDG_CONFIG_HOME:-$HOME/.config}/Shellglow
# Opens the window for a while: it must still be open when it is stopped.
open_for_a_while() {
  local ended=0
  timeout --signal=TERM 15 xvfb-run -a /usr/bin/shellglow > "$1" 2>&1 || ended=$?
  if [ "$ended" != 124 ]; then
    cat "$1"
    echo "shellglow ended by itself ($ended)"
    exit 1
  fi
}

install_package "$old"
echo "installed: $(/usr/bin/shellglow --version)"
open_for_a_while /tmp/old.log
[ -n "$(ls -A "$data")" ] || { echo "the last release kept nothing in $data"; exit 1; }
echo "kept by the person" > "$data/upgrade-check.txt"
before=$(cd "$data" && ls -- *.db upgrade-check.txt)

install_package "$new"
shown=$(/usr/bin/shellglow --version)
echo "upgraded: $shown"
grep -F "$version" <<< "$shown" > /dev/null || { echo "expected $version"; exit 1; }
open_for_a_while /tmp/new.log

still_there() {
  local name
  while read -r name; do
    [ -s "$data/$name" ] || { echo "$1 lost $data/$name"; exit 1; }
  done <<< "$before"
  grep -x "kept by the person" "$data/upgrade-check.txt" > /dev/null
}
still_there "the upgrade"
remove_package
[ ! -e /usr/bin/shellglow ] || { echo "the program stayed after it was removed"; exit 1; }
still_there "removing the package"
echo "upgraded to $version and removed; everything the person had is still there"
