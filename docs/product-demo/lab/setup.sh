# SPDX-License-Identifier: GPL-3.0-only
set -eu
test "$(hostname)" = console
test ! -e /home/operator/demo
test ! -e /sys/class/net/eth0
install -d -o operator -g operator -m 700 /tmp/xdg /home/operator/demo /home/operator/Releases
export HOME=/home/operator DISPLAY=:88 XDG_RUNTIME_DIR=/tmp/xdg
runuser -u operator -- Xvfb :88 -screen 0 1920x1080x24 -nolisten tcp -noreset >/tmp/display.log 2>&1 &
sleep .6
runuser -u operator -- openbox >/tmp/wm.log 2>&1 &
ssh-keygen -q -t ed25519 -N '' -f /run/keys/test_host
# Disposable local-only account. No reusable password or persisted client key.
passwd -d deploy >/dev/null
mkdir -p /srv/orbit/{config,logs,releases,archive} /home/deploy
cd /srv/orbit
printf 'service: orbit\nreplicas: 3\ntimeout: 30\n' > config/application.yaml
sed 's/replicas: 3/replicas: 4/;s/timeout: 30/timeout: 45/' config/application.yaml > config/candidate.yaml
printf 'server { listen 8080; root /srv/orbit; }\n' > config/nginx.conf
printf '{"service":"orbit","version":"2.15.0","replicas":3}\n' > releases/deployment.json
for i in {10..59}; do printf '09:42:%02d  INFO  GET /api/orders   200   %2d ms\n' "$i" "$((i%13+7))"; done > logs/access.log
printf '09:43:01  WARN  cache miss       /api/orders\n09:43:02  INFO  cache refreshed  12 entries\n09:43:03  INFO  GET /api/orders   200    8 ms\n' >> logs/access.log
tar czf releases/backup.tar.gz config logs
dd if=/dev/urandom of=releases/orbit-linux-amd64.tar bs=1M count=48 status=none
chown -R deploy:deploy /srv/orbit
usermod -d /srv/orbit deploy
cat > /srv/orbit/.bashrc <<'EOF'
export HISTFILE=/dev/null
case "$SSH_CONNECTION" in
 *"127.0.0.11 "*) node=web-01;;
 *"127.0.0.12 "*) node=web-02;;
 *) node=gateway-01;;
esac
export PS1='\[\e[38;5;80m\]deploy@\'$node'\[\e[0m\] \[\e[38;5;215m\]\w\[\e[0m\] $ '
alias ls='ls --color=always'
EOF
for n in 10 11 12; do
 /usr/sbin/sshd -f /dev/null -h /run/keys/test_host -o ListenAddress=127.0.0.$n -o PermitRootLogin=no -o AllowUsers=deploy -o PermitEmptyPasswords=yes -o PasswordAuthentication=yes -o PrintMotd=no -o PrintLastLog=no -o "Subsystem=sftp internal-sftp" -o PidFile=/run/sshd-$n.pid
done
runuser -u operator -- python3 /tmp/seed.py
runuser -u operator -- env SLINT_SCALE_FACTOR=1.35 shellglow --profile /home/operator/demo >/tmp/app.log 2>&1 &
wait

