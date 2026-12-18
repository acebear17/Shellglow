# SPDX-License-Identifier: GPL-3.0-only
set -eu
test ! -e /sys/class/net/eth0
install -d -o operator -g operator -m 700 /tmp/xdg
export DISPLAY=:3 HOME=/home/operator XDG_RUNTIME_DIR=/tmp/xdg
cd /home/operator
mkdir -p Projects/{Orbit,Releases,Runbooks,Reports,Archives,Monitoring} .config/gtk-3.0
printf '[Settings]\ngtk-application-prefer-dark-theme=1\ngtk-font-name=DejaVu Sans 13\n' > .config/gtk-3.0/settings.ini
chown -R operator:operator Projects .config
runuser -u operator -- Xtigervnc :3 -localhost yes -rfbport 5900 -SecurityTypes None -geometry 1440x810 -depth 24 -nolisten tcp -AlwaysShared >/tmp/vnc.log 2>&1 &
sleep .6
runuser -u operator -- dbus-run-session -- bash -c '
openbox &
sleep .6
xsetroot -solid "#273140"
pcmanfm /home/operator/Projects &
sleep 1
xfce4-taskmanager &
sleep 1.5
xdotool search --name Projects windowsize 760 572 windowmove 50 96
xdotool search --name "Task Manager" windowsize 660 570 windowmove 727 154
wait' >/tmp/desktop.log 2>&1 &
mkdir -p /run/xrdp
openssl req -x509 -newkey rsa:2048 -nodes -keyout /run/xrdp/test.key -out /run/xrdp/test.crt -days 1 -subj /CN=studio.example.org 2>/dev/null
openssl x509 -in /run/xrdp/test.crt -noout -fingerprint -sha256
sed -i -e 's/^port=3389/port=tcp:\/\/127.0.0.1:3389/' -e 's|^certificate=.*|certificate=/run/xrdp/test.crt|' -e 's|^key_file=.*|key_file=/run/xrdp/test.key|' -e 's/^autorun=.*/autorun=Studio/' -e 's/^security_layer=.*/security_layer=tls/' /etc/xrdp/xrdp.ini
printf '\n[Studio]\nname=Studio\nlib=libvnc.so\nip=127.0.0.1\nport=5900\nusername=operator\npassword=na\n' >> /etc/xrdp/xrdp.ini
chown xrdp /run/xrdp/test.key /run/xrdp
/usr/sbin/xrdp --nodaemon >/tmp/rdp.log 2>&1 &
wait
