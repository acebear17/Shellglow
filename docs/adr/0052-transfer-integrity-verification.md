<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0052 — Transfer integrity verification

- **Status:** Proposed
- **Date:** 2026-12-12
- **Relates to:** ADR 0050, ADR 0051 (`transfer.minimum_verification`)

## Context
People moving important files want proof that the copy matches. Each protocol offers something different:
SFTP v3 has no checksum, FTP's `HASH` is a rare extension, and an S3 ETag is not a content hash for multipart
uploads or encrypted objects. A result that claims more than was checked is worse than no check.

## Decision
- **Two things kept apart** (`transfer::verify`). The *transfer digest* is SHA-256 of the bytes as they were
  read from the source and sent. It says what was sent, not what arrived. *Independent verification* reads the
  committed destination back and hashes it; only that proves the copy.
- **Results:** `Verified { algorithm, independent }`, `Failed`, `Unsupported`, `Skipped` and `Inconclusive`. A
  size-only comparison is reported as `Size`, never as a cryptographic check.
- **Policies:** `Never`, `WhenSupported` and `Always`. With `Always`, a copy that cannot be verified fails and
  the previous destination is kept. Policy can raise the minimum.
- **Moves** delete the source only after the destination is committed and has met the chosen verification.
- **Not used:** ETags as checksums, commands run on a server to hash a file (no `sha256sum` over SSH), and BLAKE3.
  SHA-256 (`sha2`) is already a dependency; BLAKE3 would be a new one with no gain in what is proven.

## Consequences
- Independent verification reads every byte back, which over a slow link roughly doubles the time. The
  benchmarks measure this.
- When a protocol-native checksum can be trusted on a given server, it can be added as another `Algorithm`
  without changing the results.
