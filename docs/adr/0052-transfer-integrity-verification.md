<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0052 — Transfer integrity verification

- **Status:** Accepted (2026-12-16)
- **Date:** 2026-12-12
- **Relates to:** ADR 0050, ADR 0051 (`transfer.minimum_verification`)

## Context
People moving important files want proof that the copy matches. Each protocol offers something different:
SFTP v3 has no checksum, FTP's `HASH` is a rare extension, and an S3 ETag is not a content hash for multipart
uploads or encrypted objects. A result that claims more than was checked is worse than no check.

## Decision
- **Two things kept apart** (`transfer::verify`). The *transfer digest* is SHA-256 of the bytes as they were
  read from the source and sent. It says what was sent, not what arrived. *Independent verification* reads the
  written copy back from the destination and hashes it; only that proves the copy.
- **Results:** `Verified { algorithm, independent }`, `Failed`, `Unsupported`, `Skipped` and `Inconclusive`. A
  size-only comparison is reported as `Size` and as not independent, never as a cryptographic check.
- **Policies:** `Never`, `WhenSupported` and `Always`. With `Always`, a copy that cannot be verified fails. Policy
  can raise the minimum.
- **When the check happens depends on the place**, and so does what a failure leaves behind:
  - Where the new file waits beside its destination (this computer, SFTP and FTP in the usual case), the waiting
    file is finished, read back and checked *before* it is put in place. If it fails, it is not put in place and
    the previous destination is untouched.
  - Where there is no such file (S3, a copy the server makes by itself, and a file that has to be written in
    place because its folder takes no other name), the copy can only be checked after it is there. If it fails,
    the job fails, and its error says that the file that was there before is already replaced. Shellglow does
    not claim that it was kept.
- **A lost connection is not a failed check.** When reading back fails for a reason that may pass, the job tries
  again by its retry rules; it is neither reported as a bad copy nor as verified.
- **Moves** delete the source only after the destination is in place and has met the chosen verification. Right
  before that the destination is looked at once more: if it is not certain to still be the version that was put
  there, or if the source has changed since the copy began, the source is kept and the person is told.
- **Not used:** ETags as checksums, commands run on a server to hash a file (no `sha256sum` over SSH), and BLAKE3.
  SHA-256 (`sha2`) is already a dependency; BLAKE3 would be a new one with no gain in what is proven.

## Consequences
- Independent verification reads every byte back, which over a slow link roughly doubles the time. The
  benchmarks measure this.
- When a protocol-native checksum can be trusted on a given server, it can be added as another `Algorithm`
  without changing the results.
