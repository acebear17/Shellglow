<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0039 — Vault passwords and PINs in NFC

- **Status:** Accepted (2026-12-12)
- **Date:** 2026-12-12
- **Supersedes:** ADR 0035, ADR 0036
- **Relates to:** ADR 0020, ADR 0027, issue #4

## Context

A keyboard can type an accented letter as one code point or as a letter followed by a combining mark. Shellglow 0.1.0 made the vault's keys from the bytes exactly as typed, so the same password typed on another keyboard could fail to open the vault. ADR 0035 and ADR 0036 answered this with a rule per credential and a move of the vault to a new folder, to stay safe beside a running 0.1.0. That was a lot of machinery to keep for good for one early version that was out for less than a day. The maintainer decided the vault is treated as if 0.1.0 never shipped. The only known 0.1.0 vault has a master password and PIN without accents, which NFC leaves unchanged, so no code is kept for 0.1.0.

## Decision

1. **NFC for every vault credential.** The master password and the PIN are converted to Unicode NFC in one place, before their length is checked, before the password is compared with the PIN, and before any key is made from them: when choosing, changing and unlocking, for the PIN at start, and for the new master password given with a recovery code. Case, whitespace and compatibility characters stay as typed.
2. **Nothing else is converted.** Recovery codes keep their encoding. Passwords kept for SSH, password managers and other systems are stored and sent exactly as given.
3. **The vault doesn't move or change format.** The same folder, file names, on-disk format and version as 0.1.0. No marker, flag or extra file.
4. **No upgrade path for 0.1.0.** A 0.1.0 credential that was already NFC (all ASCII, and nearly every accent a keyboard types) opens as before. One typed in another form stops working, and nothing tries the bytes as typed. If it was the PIN, the master password still opens the vault and a new PIN can be set; only a master password in another form needs the recovery code.
5. **Memory.** The NFC text and the vault code's working copies of a credential or key are held in memory that is wiped and sized once, so no copy is left by growing. The normalising library keeps a buffer of its own, which Shellglow can't wipe: it holds a base character and every combining mark after it, so a credential made mostly of combining marks can pass through it whole. Page locking and crash dumps remain separate OS decisions.
6. **Dependency.** `unicode-normalization` becomes a direct dependency at the version already in the lock file.

## Consequences

- A 0.1.0 PIN that isn't NFC stops working and has to be set again after the master password. A 0.1.0 master password that isn't NFC needs the recovery code. No such vault is known.
- A 0.1.0 left running, or run again after 0.2.x, still writes the same files. Its saves are ordinary saves: the write counter and the file lock apply as before.
