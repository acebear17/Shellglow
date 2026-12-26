#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Runs check.sh in a throwaway Arch Linux container: the same on a machine of GitHub's and on your own. Needs
# Docker, and about 25 GB of room for `shellglow`, which it compiles. The container is a privileged one, as
# makechrootpkg starts containers of its own, and has systemd as its first program, which they belong to.
#
#   packaging/aur/run.sh <recipe folder> <the release's source tree>
set -euo pipefail
# Git Bash on Windows gives Docker a path it knows with -W; nobody else has the option.
place() { (cd "$1" && { pwd -W 2> /dev/null || pwd; }); }
recipe=$(place "${1:?usage: run.sh <recipe folder> <source tree>}")
source=$(place "${2:?usage: run.sh <recipe folder> <source tree>}")
here=$(place "$(dirname "$0")")
# Arch Linux only has its newest state, and that is what the packages have to build on: no fixed digest.
image=archlinux:base-devel

docker pull --quiet "$image"
container=$(docker run --detach --privileged --cgroupns=private --tmpfs /run --volume /var/lib/shellglow-aur \
  --volume "$recipe:/recipe:ro" --volume "$source:/source:ro" --volume "$here:/aur:ro" \
  "$image" /usr/lib/systemd/systemd)
trap 'docker rm --force --volumes "$container" > /dev/null' EXIT
for _ in $(seq 30); do
  state=$(docker exec "$container" systemctl is-system-running 2> /dev/null || true)
  case "$state" in running|degraded) break ;; esac
  sleep 1
done
docker exec "$container" bash /aur/check.sh /recipe /source
