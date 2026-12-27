#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Sends one finished recipe to the AUR, unless the AUR has it already. Run only by the job `publish` of
# .github/workflows/aur.yml. The recipe is copied and compared, never run, as this has the AUR's key.
#
#   AUR_SSH_PRIVATE_KEY=... packaging/aur/publish.sh <recipe folder> [--first]
#
# --first: also when the AUR doesn't have the package, which takes its name there.
# AUR_REMOTE is for the tests (scripts/release/test_aur.py), which push to a folder.
set -euo pipefail
recipe=$(cd "${1:?usage: publish.sh <recipe folder> [--first]}" && pwd)
case "${2:-}" in ''|--first) ;; *) echo "::error::unknown option $2"; exit 2 ;; esac
package=$(basename "$recipe")
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
remote=${AUR_REMOTE:-ssh://aur@aur.archlinux.org}/$package.git

if [ -z "${AUR_SSH_PRIVATE_KEY:-}" ]; then
  echo "::error::the environment 'aur' has no secret AUR_SSH_PRIVATE_KEY: docs/dev/aur.md"
  exit 1
fi
umask 077
work=$(mktemp -d "${RUNNER_TEMP:-/tmp}/aur.XXXXXX")
trap 'shred -u "$work/key" 2> /dev/null || true; rm -rf "$work"' EXIT
printf '%s\n' "$AUR_SSH_PRIVATE_KEY" > "$work/key"
unset AUR_SSH_PRIVATE_KEY
ssh-keygen -y -P '' -f "$work/key" > /dev/null 2>&1 || {
  echo "::error::AUR_SSH_PRIVATE_KEY can't be read: paste the whole file, BEGIN and END lines included, of a key without a passphrase"
  exit 1
}
# Only this key, and only the server that proves itself with the key in known_hosts: nothing is learned, asked, or
# taken from the machine's own settings.
export GIT_SSH_COMMAND="ssh -F /dev/null -i '$work/key' -o IdentitiesOnly=yes -o BatchMode=yes -o ConnectTimeout=30 \
-o StrictHostKeyChecking=yes -o UserKnownHostsFile='$here/known_hosts' -o GlobalKnownHostsFile=/dev/null \
-o HostKeyAlgorithms=ssh-ed25519 -o UpdateHostKeys=no"
export GIT_TERMINAL_PROMPT=0

clone=$work/clone
git -c init.defaultBranch=master clone --quiet "$remote" "$clone"
said=$(python3 "$root/scripts/release/aur.py" compare --ours "$recipe" --published "$clone" ${2:+"$2"})
version=$(sed -n 's/^\tpkgver = //p' "$recipe/.SRCINFO")-$(sed -n 's/^\tpkgrel = //p' "$recipe/.SRCINFO")
if [ "$said" = current ]; then
  echo "$package: the AUR has $version already"
  exit 0
fi
[ "$said" = publish ] || { echo "::error::aur.py compare said '$said'"; exit 1; }

# With it, the next run sees whether anybody changed something in between.
content=$(python3 "$root/scripts/release/aur.py" digest "$recipe")
cd "$clone"
# compare saw that these three files are all there is, or that there is nothing.
cp "$recipe/PKGBUILD" "$recipe/.SRCINFO" "$recipe/LICENSE" .
chmod 644 PKGBUILD .SRCINFO LICENSE
git add --force PKGBUILD .SRCINFO LICENSE
git -c user.name=acebear17 -c user.email=121527825+acebear17@users.noreply.github.com -c commit.gpgsign=false \
  commit --quiet --message "Update to $version" --message "Recipe-SHA256: $content"
git show --stat --format='%an <%ae>%n%B' HEAD
# Never forced: the AUR refuses it if somebody else pushed since.
git push --quiet origin HEAD:refs/heads/master
[ "$(git ls-remote origin refs/heads/master | cut -f1)" = "$(git rev-parse HEAD)" ] || {
  echo "::error::the AUR doesn't show what was pushed"
  exit 1
}
echo "$package: $version is published"
