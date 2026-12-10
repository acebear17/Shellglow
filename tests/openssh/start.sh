#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-only
# Runs inside a debian:stable container: installs OpenSSH, adds the test user with the job's key and
# password, and starts the server in the foreground.
set -eu
apt-get update -qq
DEBIAN_FRONTEND=noninteractive apt-get install -y -qq openssh-server >/dev/null
useradd --create-home --shell /bin/bash shellglow
echo "shellglow:$SHELLGLOW_TEST_SSH_PASSWORD" | chpasswd
install -d -m 700 -o shellglow -g shellglow /home/shellglow/.ssh
install -m 600 -o shellglow -g shellglow /job/id.pub /home/shellglow/.ssh/authorized_keys
test -f /etc/ssh/ssh_host_ed25519_key || ssh-keygen -q -t ed25519 -N '' -f /etc/ssh/ssh_host_ed25519_key
mkdir -p /run/sshd
exec /usr/sbin/sshd -D -e -f /job/sshd_config
