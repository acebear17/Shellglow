<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0039 — Vault passwords and PINs in NFC, upgraded in place

- **Status:** Accepted (2026-12-12)
- **Date:** 2026-12-12
- **Supersedes:** ADR 0035, ADR 0036
- **Relates to:** ADR 0020, ADR 0027, issue #4

## Context

A keyboard can type an accented letter as one code point or as a letter followed by a combining mark. Shellglow 0.1.0 made the vault's keys from the bytes exactly as typed, so the same password typed on another keyboard could fail to open the vault. ADR 0035 and ADR 0036 answered this with a rule per credential and a move of the vault to a new folder, to stay safe beside a running 0.1.0. That was a lot of machinery to keep for good for one early version that was out for less than a day. The maintainer decided the vault is treated as if 0.1.0 never shipped: 0.2.x opens a 0.1.0 vault and upgrades it where it is, and nothing else is kept for it.

## Decision

1. **NFC for every vault credential.** The master password and the PIN are converted to Unicode NFC in one place, before their length is checked, before the password is compared with the PIN, and before any key is made from them: when choosing, changing and unlocking, for the PIN at start, and for the new master password given with a recovery code. Case, whitespace and compatibility characters stay as typed.
2. **Nothing else is converted.** Recovery codes keep their encoding. Passwords kept for SSH, password managers and other systems are stored and sent exactly as given.
3. **The vault doesn't move or change format.** The same folder, file names, on-disk format and version as 0.1.0. No marker, flag or extra file.
4. **0.2.x upgrades a 0.1.0 credential in place.** One that was already NFC (all ASCII, and nearly every accent a keyboard types) opens with no special handling. Otherwise, when what was typed isn't already NFC and its NFC form fails, the bytes as typed are tried; if they open the vault, that credential is wrapped again under its NFC form through the normal save, and the PIN-at-start file is written again to match. For a PIN both tries are one counted attempt. If the save fails the vault still opens and the next unlock tries again. A new password or PIN is also compared with the other one as typed, so one not upgraded yet can't be chosen as both.
5. **The upgrade is removed in v0.3.0.** It lives in one module, `secrets/upgrade_0_1_0.rs`, with its tests and a list of its call sites (issue #36). After its removal, someone who never unlocked with 0.2.x and whose credential was typed in a form that isn't NFC needs their recovery code.
6. **Memory.** The NFC text and the vault code's working copies of a credential or key are held in memory that is wiped and sized once, so no copy is left by growing. The normalising library looks at a few characters at a time in a buffer of its own, which Shellglow can't wipe. Page locking and crash dumps remain separate OS decisions.
7. **Dependency.** `unicode-normalization` becomes a direct dependency at the version already in the lock file.

## Consequences

- An unlock with a wrong credential typed in a form that isn't NFC costs two hardenings instead of one, in 0.2.x only.
- A 0.1.0 left running, or run again after 0.2.x, still writes the same files. Its saves are ordinary saves: the write counter and the file lock apply as before. A credential it then changes is in 0.1.0's form again and is upgraded at the next 0.2.x unlock.
- A person with a 0.1.0 credential that isn't NFC must type it the way they did in 0.1.0 once; after that either way works.
