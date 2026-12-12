#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-only
# Ties made-up secrets to an account with the real systemd-creds and the real Secret Service (ADR 0020 D4, D11),
# in a throwaway container: sh tests/linux-binding/run.sh <the shellglow-osbind test program>
set -eu
program=$1
here=$(dirname "$0")
docker build -q -t shellglow-linux-binding "$here" > /dev/null
box=$(docker run -d --privileged --cgroupns=private --tmpfs /run --tmpfs /tmp shellglow-linux-binding)
trap 'docker rm -f "$box" > /dev/null' EXIT
docker cp "$program" "$box:/usr/local/bin/osbind-tests" > /dev/null
docker exec "$box" chmod 755 /usr/local/bin/osbind-tests
for _ in $(seq 1 60); do
  state=$(docker exec "$box" systemctl is-system-running 2> /dev/null || true)
  case "$state" in running | degraded) break ;; esac
  sleep 1
done
docker exec "$box" systemctl --version | head -n 1

# One test by name: exactly one must run, so a renamed test can't pass by being left out.
check() { # person, test, then what to start it with
  who=$1 name=$2
  shift 2
  out=$(docker exec -u "$who" -e HOME="/home/$who" "$box" "$@" osbind-tests --exact "linux::tests::$name" --nocapture 2>&1) || {
    echo "$out"
    exit 1
  }
  echo "$out" | grep -q '1 passed' || { echo "$out"; echo "$name didn't run"; exit 1; }
  echo "ok: $who, $name"
}

creds=systemd_creds_open_what_they_sealed_for_this_account_only
docker exec "$box" install -d -m 1777 /tmp/sealed
# What Ana sealed, Ben can't open.
for who in ana ben; do
  check "$who" "$creds" env SHELLGLOW_TEST_BINDING=systemd-creds SHELLGLOW_TEST_BINDING_SEALED=/tmp/sealed/one
done
# The unlocked keyring has to be the one that answers: asked too early, D-Bus would start another, locked one.
# shellcheck disable=SC2016 # the inner shell reads these
check ana the_login_keyring_opens_what_it_sealed_until_it_is_forgotten env SHELLGLOW_TEST_BINDING=secret-service \
  dbus-run-session -- sh -c '
    printf "made up" | gnome-keyring-daemon --unlock --components=secrets > /dev/null
    for _ in $(seq 1 100); do
      dbus-send --session --print-reply --dest=org.freedesktop.DBus / org.freedesktop.DBus.NameHasOwner \
        string:org.freedesktop.secrets | grep -q "boolean true" && exec "$@"
      sleep 0.1
    done
    echo "the login keyring never came up"
    exit 1' sh
