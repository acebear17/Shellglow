#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Installs the last release, runs it, installs this build's package over it, and removes that again: the new
# version must be the one installed, must start, and what the person had must survive both.
# For a throwaway container: scripts/quality/upgrade.sh <deb|rpm|zypper> <old package> <new package> <new version>
# `zypper` is the .rpm on openSUSE.
set -euo pipefail
kind=$1 old=$(realpath "$2") new=$(realpath "$3") version=${4%%-*}
# What xvfb-run is told about its screen, where its own choice doesn't do.
screen=()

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
  zypper)
    # zypper says what went wrong where it says everything else, so all of it is shown, but only when its answer
    # isn't a plain yes.
    quietly() {
      local answer=0
      "$@" > /tmp/zypper.log 2>&1 || answer=$?
      [ "$answer" = 0 ] || cat /tmp/zypper.log
      return "$answer"
    }
    # A new container has no repository loaded, and every dependency then seems to be missing.
    quietly zypper --non-interactive refresh
    quietly zypper --non-interactive install --no-recommends xvfb-run xauth dejavu-fonts
    # Its xvfb-run makes a screen of 256 colours unless told otherwise, and Shellglow opens no window on one.
    screen=(-s "-screen 0 1280x1024x24")
    # Exactly what the released program runs to update itself, without the pkexec in front: `installer` in
    # crates/shellglow-core/src/update/mod.rs. --allow-unsigned-rpm lets in the one file that is named. Never put
    # an option here that turns off the checks of a whole run.
    install_package() {
      local answer=0
      quietly zypper --non-interactive install --allow-unsigned-rpm "$1" || answer=$?
      # zypper answers these when it installed and has something to add; the program takes them as installed too
      # (`run_installer` in crates/shellglow-core/src/engine/update.rs).
      case "$answer" in
        0 | 100 | 101 | 102 | 106 | 107) ;;
        *)
          echo "zypper didn't install $1 ($answer)"
          exit 1
          ;;
      esac
    }
    remove_package() { quietly zypper --non-interactive remove shellglow; }
    ;;
  *) echo "unknown kind of package: $kind"; exit 1 ;;
esac

data=${XDG_CONFIG_HOME:-$HOME/.config}/Shellglow
# Opens the window for a while: it must still be open when it is stopped.
open_for_a_while() {
  local ended=0
  timeout --signal=TERM 15 xvfb-run -a "${screen[@]}" /usr/bin/shellglow > "$1" 2>&1 || ended=$?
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
