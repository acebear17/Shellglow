# SPDX-License-Identifier: GPL-3.0-only
FROM debian:stable-slim
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends xvfb xauth xdotool x11-utils openbox ffmpeg openssh-server python3 python3-pil sqlite3 fonts-dejavu-core fonts-liberation tigervnc-standalone-server xterm xrdp xorgxrdp librsvg2-bin libxkbcommon-x11-0 libgl1 libx11-xcb1 libxcb-cursor0 libxcursor1 libxi6 libxrandr2 libxinerama1 libxfixes3 xclip x11-xserver-utils ca-certificates && rm /etc/ssh/ssh_host_* && rm -rf /var/lib/apt/lists/*
COPY *.deb SHA256SUMS* /tmp/
RUN cd /tmp && printf -- '-----BEGIN PUBLIC KEY-----\nMCowBQYDK2VwAyEAtivY6MEilmd1KNmYGu0ao8IGsrI4KtPRCC6KlyCPfN0=\n-----END PUBLIC KEY-----\n' > key.pem && base64 -d SHA256SUMS.sig > sig && openssl pkeyutl -verify -pubin -inkey key.pem -rawin -in SHA256SUMS -sigfile sig && sha256sum --ignore-missing -c SHA256SUMS && dpkg -x *.deb / && ldd /usr/bin/shellglow
RUN useradd -m -g operator -s /bin/bash operator && useradd -m -s /bin/bash deploy && mkdir -p /run/sshd
ENV DISPLAY=:88 HOME=/home/operator XDG_RUNTIME_DIR=/tmp/xdg

