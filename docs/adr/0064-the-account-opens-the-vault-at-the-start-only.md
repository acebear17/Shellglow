<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0064 — The account opens the vault at the start only

- **Status:** Proposed
- **Date:** 2026-12-15
- **Amends:** [ADR 0020](0020-vault-file-cryptography-and-user-binding.md) D2 (how the OS-unlock slot is turned on
  and when it opens the vault)
- **Relates to:** [ADR 0027](0027-a-pin-kept-in-the-vault-and-the-master-password-first.md) D2, D3

## Context

ADR 0020 D2 gives the vault an OS-unlock slot: a random key, sealed by the same per-user protection as B (DPAPI,
systemd-creds or the Secret Service), off until the person turns it on. The vault file supported it, but no screen did
(issue #153). Making it reachable raises questions ADR 0020 left open. The per-user protection answers whoever is
signed in. It shows no prompt and doesn't check that the person is there, so a slot that worked at any time would
turn every lock into a single press of a button.

## Decisions

1. **Off until the person turns it on, with the master password typed again.** It is a way in without the master
   password, as a recovery code is, so it asks for the same (ADR 0020 D5b). Wrong ones count as guesses. The screen
   says first what it allows: whoever uses this account can open Shellglow.
2. **What was sealed is opened again before the slot is written.** A slot the account couldn't open never gets into
   the vault, and what was sealed for it is forgotten.
3. **It opens the vault for the first unlock of a run only.** Once a vault was open in this run, or the person went on
   without it, a lock is opened by the PIN or the master password. The core refuses otherwise; the lock screen doesn't
   offer it.
4. **It never starts the PIN's hours.** They count from the master password (ADR 0027 D3). With no PIN at start, the
   PIN works from the next lock after the master password is typed.
5. **It is a button, never automatic.** Nothing opens because Shellglow started.
6. **The master password always works.** When the account can't open the slot, the vault isn't refused and nothing is
   removed: the screen asks for the master password and says to turn the option off and on again.
7. **Turning it off asks for nothing** beyond an open vault: it only takes a way in away. The slot leaves the file and
   the sealed copy is forgotten.
8. **Policy.** `vault.allow_os_unlock` off locks the line, and removes the slot the next time the vault opens, as
   before. Managed `vault.pin_first_open` on (the master password at each start) rules it out too, so an organisation
   that asked for that keeps it.

It is offered only where the vault is tied to the account. No cryptography, file format or dependency changes.

## Consequences

- Someone at an unattended, signed-in computer can quit Shellglow, start it again and press the button. That is what
  the person accepts when turning it on, and the screen and the help say so. Organisations that don't accept it set
  `vault.allow_os_unlock` off.
- Coming back from a lock is as strict as without it.

## Alternatives

| Option | Why not |
|---|---|
| Let it open any lock | The lock would no longer keep anyone out |
| Ask Windows Hello or polkit first | Checks that the person is there, but needs new system code and a design of its own; it can be added later over the same slot |
| Leave it out and remove `vault.allow_os_unlock` | ADR 0020 and ADR 0004 #4 promise it |
