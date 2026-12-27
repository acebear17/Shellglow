#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Runs check.sh in a throwaway Arch Linux container, on a throwaway machine: the container is a privileged one, as
# makechrootpkg starts containers of its own, so what runs in it can do anything to the computer around it. That is
# GitHub's machine, or a virtual one made for this and thrown away after, where you say so with CI=true. Needs Docker,
# and about 25 GB of room for `shellglow`, which it compiles. systemd is the container's first program: the containers
# in it belong to it.
#
#   packaging/aur/run.sh <recipe folder> <the release's source tree> [--trial]
#
# --trial: also a release that is too old to be published (contents.py).
set -euo pipefail
[ "${CI:-}" = true ] || {
  echo "::error::this is only for a machine that is thrown away: start the workflow 'aur' by hand instead (docs/dev/aur.md)"
  exit 1
}
case "${3:-}" in ''|--trial) ;; *) echo "::error::unknown option $3"; exit 2 ;; esac
# Git Bash on Windows gives Docker a path it knows with -W; nobody else has the option.
place() { (cd "$1" && { pwd -W 2> /dev/null || pwd; }); }
recipe=$(place "${1:?usage: run.sh <recipe folder> <source tree>}")
source=$(place "${2:?usage: run.sh <recipe folder> <source tree>}")
here=$(place "$(dirname "$0")")
image=$(grep -v '^#' "$(dirname "$0")/image")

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
docker exec "$container" bash /aur/check.sh /recipe /source ${3:+"$3"}
