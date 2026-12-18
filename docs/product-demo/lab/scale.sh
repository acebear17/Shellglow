# SPDX-License-Identifier: GPL-3.0-only
set -eu
test "$(hostname)" = inventory
test ! -e /sys/class/net/eth0
install -d -o operator -g operator -m 700 /tmp/xdg /home/operator/scale
runuser -u operator -- Xvfb :88 -screen 0 1920x1080x24 -nolisten tcp -noreset &
sleep .6
runuser -u operator -- openbox &
runuser -u operator -- python3 /tmp/inventory.py seed
sleep .5
runuser -u operator -- env SLINT_SCALE_FACTOR=1.35 shellglow --profile /home/operator/scale &
w=$(xdotool search --sync --onlyvisible --name Shellglow | head -1)
sleep .8
xdotool windowsize "$w" 1920 1080 windowmove "$w" 0 0 mousemove 1899 1028
wait
