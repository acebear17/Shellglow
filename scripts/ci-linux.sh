# SPDX-License-Identifier: GPL-3.0-only
# shellcheck shell=sh
# Shared by the weekly images and the stock-container fallback.
set -eu
case "$1" in
    arch)
        pacman -Syu --noconfirm base-devel git rustup fontconfig ttf-dejavu libxkbcommon libxkbcommon-x11 wayland libx11 libxcursor libxi xorg-server-xvfb dbus
        rm -f /var/cache/pacman/pkg/*.pkg.tar.*
        ;;
    debian)
        apt-get update
        apt-get install -y build-essential curl git pkg-config libfontconfig1-dev libxkbcommon-dev libxkbcommon-x11-0 libwayland-client0 libx11-6 libx11-xcb1 libxcursor1 libxi6 xvfb dbus
        apt-get clean
        rm -rf /var/lib/apt/lists/*
        ;;
    fedora)
        dnf install -y tar gcc gcc-c++ make curl git pkgconf fontconfig-devel libxkbcommon-devel libxkbcommon-x11 libwayland-client libX11 libX11-xcb libXcursor libXi xorg-x11-server-Xvfb dbus-daemon
        dnf clean all
        ;;
    *) exit 1 ;;
esac
if ! command -v rustup >/dev/null; then
    curl -sSf https://sh.rustup.rs -o /tmp/r.sh
    sh /tmp/r.sh -y --no-modify-path --default-toolchain none
    export PATH="$HOME/.cargo/bin:$PATH"
fi
# Install the pinned toolchain and components without downloading stable first.
rustup set profile minimal
rustup show active-toolchain
cargo --version
cargo clippy --version
cargo fmt --version
