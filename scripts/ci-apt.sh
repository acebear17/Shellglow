#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Installs Ubuntu packages on one of GitHub's machines: `ci-apt.sh <package>...`
#
# Those machines also list Microsoft's packages. Nothing here comes from there, and apt gives up when any one
# source fails: that one is taken out first. What fails for a moment is tried again.
set -euo pipefail
[ $# -gt 0 ] || { echo "usage: ci-apt.sh <package>..." >&2; exit 2; }
{ grep -rlZ 'packages\.microsoft\.com' /etc/apt/sources.list.d || true; } | xargs -0 -r sudo rm -f --
sudo apt-get -o Acquire::Retries=3 update -qq
sudo apt-get -o Acquire::Retries=3 install -y -qq "$@"
