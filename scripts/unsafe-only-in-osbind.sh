#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-only
# Fails when Rust code outside crates/shellglow-osbind uses `unsafe` (ADR 0021 R9), or when a crate drops its
# `forbid(unsafe_code)`. Words such as 'unsafe-inline' in strings and test names don't count: only the keyword
# in front of a block, fn, impl, trait or extern, and any attribute that allows unsafe code.
set -eu
cd "$(dirname "$0")/.."
found=$(grep -rnE --include='*.rs' '(^|[^A-Za-z0-9_"'"'"'-])unsafe[[:space:]]*(\{|fn[[:space:]]|impl[[:space:]<]|trait[[:space:]]|extern[[:space:]])|allow\([^)]*unsafe_code' crates \
    | grep -v '^crates/shellglow-osbind/' | grep -vE '^[^:]+:[0-9]+:[[:space:]]*//' || true)
if [ -n "$found" ]; then
    echo "unsafe code outside crates/shellglow-osbind:"
    echo "$found"
    exit 1
fi
for root in crates/shellglow-core/src/lib.rs crates/shellglow-mcp/src/lib.rs crates/shellglow-policy/src/lib.rs; do
    grep -q '^#!\[forbid(unsafe_code)\]' "$root" || { echo "$root lacks #![forbid(unsafe_code)]"; exit 1; }
done
# The window's crate can only deny it: Slint's generated code carries its own allow, which forbid rejects.
grep -q '^#!\[deny(unsafe_code)\]' crates/shellglow-ui/src/main.rs || { echo "shellglow-ui lacks #![deny(unsafe_code)]"; exit 1; }
echo "unsafe code only in crates/shellglow-osbind"
