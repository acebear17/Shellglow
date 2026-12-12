# SPDX-License-Identifier: GPL-3.0-only
# A computer with systemd running, a login keyring and two people, for run.sh.
FROM debian:stable
RUN apt-get update && apt-get install -y --no-install-recommends systemd systemd-sysv dbus dbus-user-session polkitd gnome-keyring \
 && useradd -m ana && useradd -m ben
CMD ["/sbin/init"]
