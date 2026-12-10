<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0022 — Recovery codes: a new vault key with each new code, and no saving to a file

- **Status:** Accepted (2026-12-07)
- **Date:** 2026-12-06
- **Relates to:** ADR 0020 (D2, D5b, D7), AGENTS.md "Secrets"

## 1. A new recovery code draws a new vault key

### Context
ADR 0020 seals the vault's contents under one key (the DEK) and keeps it in slots: one opened with the master
password and the account's binding, one with the recovery code, and, optionally, one with the account alone.
"Changing the master password rewraps the DEK only; contents aren't re-encrypted" (ADR 0020, Consequences). If a
new recovery code did the same, only the recovery slot would be replaced, and the old code would stop opening
the *current* file.

That leaves a gap: someone who once had a copy of the vault file **and** its recovery code (a backup kept with
the printed code, say) learns the DEK from that copy. If the DEK never changes, they can read every later version
of the vault, whatever codes or passwords were chosen since. While Shellglow runs, an older copy put back is
refused (D7); the exposure is to someone who reads later files elsewhere, not to the lock.

ADR 0020 decided this for password changes. It says nothing about recovery codes, whose whole point is that a
lost or leaked one can be replaced.

### Options
1. **Replace the recovery slot only.** A new recovery code only stops the old one opening the file, and the
   documentation says it does not protect later versions from someone who already had an old copy and its code.
2. **A new DEK with a new recovery code.** Making a new code (the master password is asked for anyway) draws a
   new DEK, re-encrypts the contents and rebuilds every slot: the password slot from the master password and the
   binding, the recovery slot from the new code, and the account slot by asking the binding to open its sealed
   key. The file is written once, atomically. Costs one full re-encryption (the vault is small) and a binding
   call.
3. **Option 2, and the same for a new master password.** Changes ADR 0020's stated consequence.

### Decision
Option 2. It is what a person expects of "a new recovery code", it keeps ADR 0020's choice for passwords, and it
needs no format change (the header, slots and body stay as they are).

Making a new recovery code draws a new key, writes the contents under it once, and makes the password, recovery
and account slots anew over it. When the account's slot can't be carried over just then (its binding can't be
asked), nothing changes and the person is told to try again or turn unlocking with the account off first, rather
than losing it unannounced. A new master password still only rewraps the key (ADR 0020).

## 2. The recovery code is not saved to a file

### Context
The dialog that shows a new recovery code has the button "I've saved it", and its note says to keep the code on
paper or in a password manager. A "Save…" button that writes the code to a file was considered.

ADR 0020 says the recovery code is "shown once, never stored by Shellglow", and AGENTS.md says secrets are never
written to disk in plaintext. The code opens the vault on any computer without the account, so a file holding it
next to the vault (a synced Documents folder, a backup) is the vault's key lying beside it.

### Options
1. **Shown once only.** The person writes it down or types it into a password manager.
2. **"Save…" writes a plain text file the person chooses**, through the system's save dialog (on Linux the
   desktop portal), with a warning that whoever has the file and the vault can open it. Written only on the
   person's click, and made readable by the account only. A deliberate exception to "never to disk in
   plaintext", which would have to be stated in AGENTS.md.
3. **"Save…" writes a file sealed under a passphrase** the person chooses then. Safer at rest, but a second
   secret to remember, which a recovery code is meant to avoid.

### Decision
Option 1. Secrets never reach the disk in plain text, and option 2 would need that rule relaxed; option 3 adds a
second secret, which a recovery code is meant to avoid. The code is shown once, with "I've saved it", to be kept
on paper or in a password manager.
