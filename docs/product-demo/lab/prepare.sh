# SPDX-License-Identifier: GPL-3.0-only
set -e
echo 'source ~/.bashrc' > /srv/orbit/.bash_profile
sed -i 's/deploy@\\/deploy@/' /srv/orbit/.bashrc
cat > /usr/local/bin/requests <<'EOF'
#!/bin/bash
tail -n 10 logs/access.log | GREP_COLORS='ms=1;36' grep -E --color=always 'INFO|$' | GREP_COLORS='ms=1;33' grep -E --color=always 'WARN|$' | GREP_COLORS='ms=1;32' grep -E --color=always '200|$'
EOF
chmod +x /usr/local/bin/requests
cat /srv/orbit/.bashrc

