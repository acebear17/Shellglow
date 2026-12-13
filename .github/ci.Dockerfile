# SPDX-License-Identifier: GPL-3.0-only
ARG BASE=debian:stable
FROM ${BASE}
ARG DISTRO=debian
ENV RUSTUP_HOME=/opt/rustup
ENV PATH="/opt/cargo/bin:${PATH}"
COPY scripts/ci-linux.sh rust-toolchain.toml /opt/ci/
RUN cd /opt/ci && CARGO_HOME=/opt/cargo HOME=/opt sh ci-linux.sh "$DISTRO"
