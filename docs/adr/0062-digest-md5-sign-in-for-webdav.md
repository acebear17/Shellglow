<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0062 — Digest MD5 sign-in for WebDAV, with `md-5`

- **Status:** Accepted
- **Date:** 2026-12-15
- **Amends:** [ADR 0061](0061-webdav-azure-blob-and-google-cloud-storage.md) decisions 2 and 3
- **Relates to:** AGENTS.md "Dependencies", "Secrets"

## Context

ADR 0061 has WebDAV sign in with Basic or Digest, SHA-256 first and MD5 only when the server offers nothing
else, and adds no dependency. Core has SHA-256 (`sha2`) but no MD5, so the first version signed in with Digest
SHA-256 only. Many Apache (`mod_auth_digest`) and IIS servers offer Digest with MD5 alone, and those servers
could not be opened.

## Decisions

1. **`md-5` becomes a direct dependency of `shellglow-core`**, from the same RustCrypto family as `sha2` and
   `hmac` (`digest` 0.10, MIT or Apache-2.0). It is already in the lock file, pulled in by `ironrdp`, so the
   build gains no new code.
2. **Digest MD5 is used only when nothing better is offered.** The order is Digest SHA-256, then Basic, then
   Digest MD5. `MD5-sess`, `SHA-256-sess`, `SHA-512-256` and `auth-int` are still refused with a plain message.
3. MD5 is used here only because the server requires it for this challenge and response. It is never used to
   check files or to keep anything.

## Alternatives

| Alternative | Why not |
|---|---|
| Write MD5 in core | A hash function written by hand is harder to trust than the RustCrypto one, for no gain. |
| `ring` | It has no MD5. |
| Leave MD5 out | Those servers stay closed to Shellglow, and people keep a second program for them. |

## Consequences

- WebDAV servers that only offer Digest MD5 can be opened.
- One more crate is listed in `crates/shellglow-core/Cargo.toml`, and the lock file lists it under core too. No new code is built.
