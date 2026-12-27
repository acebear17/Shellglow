#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Writes .SRCINFO beside the PKGBUILD in each folder given, with makepkg in a throwaway Arch Linux container that
# reaches no network. Needs Docker.
#
#   packaging/aur/srcinfo.sh <recipe folder>...
set -euo pipefail
[ "$#" -gt 0 ] || { echo "usage: srcinfo.sh <recipe folder>..." >&2; exit 2; }
image=$(grep -v '^#' "$(dirname "$0")/image")
for recipe in "$@"; do
  # In and out through pipes: nothing of this computer is in the container, which runs the recipe as a script.
  # makepkg refuses to run as root.
  # shellcheck disable=SC2016 # expanded in the container
  docker run --rm --interactive --network none "$image" bash -euc '
    useradd --create-home aurbuild
    cd /home/aurbuild
    cat > PKGBUILD
    runuser -u aurbuild -- makepkg --printsrcinfo' < "$recipe/PKGBUILD" > "$recipe/.SRCINFO.new"
  mv "$recipe/.SRCINFO.new" "$recipe/.SRCINFO"
done
