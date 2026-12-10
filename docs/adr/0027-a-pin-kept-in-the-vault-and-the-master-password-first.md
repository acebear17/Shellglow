# ADR 0027 — A PIN kept in the vault, the master password first, and a PIN at start

- **Status:** Accepted (2026-12-08)
- **Date:** 2026-12-07
- **Amends:** [ADR 0020](0020-vault-file-cryptography-and-user-binding.md) D12 ("nothing PIN-related is ever written to disk"; the PIN rules and policy keys)

## Context
ADR 0020 D12 made the PIN a memory-only quick unlock: chosen again in every run, at least 6 characters, never written anywhere. The maintainer asked for a different PIN:

- optional, chosen in Settings or right after the master password is first chosen, tied to that account, and usable **instead of** the master password;
- "How often to ask for the master password again": a number of hours, with a **Never expire** switch that greys the number out;
- a switch **Ask for the master password the first time Shellglow opens** (each run's first unlock needs the master password; the PIN only works for later unlocks in that run);
- at least **4** characters by default; an organisation may set the minimum anywhere from 4 to 12.

A PIN that survives a restart has to be kept somewhere, and a PIN that opens Shellglow at start has to open the DEK without the master password. Both are new things on disk.

## Decision

### D1 — The chosen PIN is kept inside the vault
- When a PIN is chosen, its Argon2id output (D3 profile, its own 256-bit salt) is sealed with XChaCha20-Poly1305 under `HKDF-SHA-512(DEK, id, "shellglow/vault/v1/pin-kept")`, with an HMAC-SHA-512 commitment under a second DEK subkey, and stored as a header slot of kind `pin`.
- This slot opens nothing: only someone who already has the DEK can read it. After the master password opens the vault, the PIN's hardened form is read back into zeroised memory, and the D12 memory wrap (`K_pin = HKDF(Argon2id(PIN) ‖ R)`) works at the next lock without typing the PIN again.
- The slot is an unknown kind to older versions, which ignore it (no format version change). A new recovery code (ADR 0022) makes it again under the new DEK; a restore with the recovery code drops it (the PIN is chosen again); a policy that forbids PINs prunes it at the next open.

### D2 — The master password first (default)
`vault.pin_first_open` (default **true**): the first unlock of every run needs the master password. With it on, nothing that opens anything with the PIN is on disk: exactly D12's property, plus D1's slot, which needs the DEK.

### D3 — A PIN at start (only when the person, or policy, turns D2 off)
- With `vault.pin_first_open` off, Shellglow writes `vault.pin` beside the vault: the DEK sealed under `K_start = HKDF-SHA-512(Argon2id(PIN, salt) ‖ B, salt, "shellglow/vault/v1/pin-start")`, a commitment checked before any decryption, the vault id, the time of the last master-password unlock and the count of wrong PINs. The whole file carries an HMAC-SHA-512 check under a subkey of **B**, so only this account can write one that is believed.
- **B is required.** A vault not tied to the account (`vault.require_user_binding = false`) never gets this file: a short PIN alone could be guessed from it offline.
- **Wrong PINs are counted on disk, before each try.** Quitting Shellglow gives no fresh tries. While the file exists, a lock in the run also uses it (not the memory wrap), so there is one count. After `vault.pin_attempts` wrong PINs in a row (default 5) the file is deleted and only the master password opens Shellglow; the master password writes it again.
- **Expiry drops it.** After `vault.pin_max_hours` since the last master-password unlock (wall clock across runs, both clocks within a run; a clock set back counts as expired), the file is deleted by the 20-second tick, at the next check, or at the next try. A PIN unlock never restarts the hours: only the master password does.
- It is deleted at once when the PIN is turned off, `vault.pin_first_open` is turned on, policy forbids PINs, the vault is restored or replaced. A file that fails its check, belongs to another vault id, or is changed is deleted and ignored.

### D4 — Rules, enforced in core
- PIN length: at least `vault.pin_min_length` characters, **default 4, policy range 4–12**; core clamps whatever rules it is given to 4–12, so a lower value can't come from anywhere. Never equal to the master password (both ways, as before).
- Choosing, changing or turning off the PIN needs the vault open (a current unlock): `set_pin` and `clear_pin` refuse otherwise.
- Wrong PINs also cost one Argon2id run each plus the in-app back-off, as before.

### D5 — Settings and policy keys
| Key | Default | Effect |
|---|---|---|
| `vault.pin_first_open` | true | D2/D3. Shown as "Ask for the master password the first time Shellglow opens". |
| `vault.pin_max_hours` | 12 | 1–720 hours: "Ask for the master password again after (hours)". 0 is no longer a value (Never is its own switch); a stored 0 from an earlier version is ignored and counts as 12. |
| `vault.pin_never_expires` | false | "Never expire": the hours stop counting and their field is greyed. Hours fixed by an organisation can't be set aside by this switch unless the organisation fixes it too; an organisation that sets it false forbids Never. |
| `vault.pin_min_length` | 4 | 4–12, policy only (not shown in Settings). |
| `vault.allow_pin`, `vault.pin_attempts` | true, 5 | Unchanged. The three settings above are hidden while `vault.allow_pin` is off. |

Each is enforceable and recommendable by policy, like every other key.

### D6 — The window
- The PIN is offered right after a vault is made (after the recovery code), and from Settings › Vault (**Turn on**, **Change**, **Turn the PIN off**). It is no longer offered again in every run; an offer a lock interrupted is made again once the person is back.
- The offer says the minimum length and when the master password is still asked.

### D7 — The lock screen
While locked, the window answers only what is needed to come back in. This is decided where messages arrive, not
only by what is drawn, because a cover that is only drawn can be typed through. Other windows and remote screens
are covered, and what the command line asked for waits.

## Consequences
- AGENTS.md "Secrets" still holds: nothing is on disk in plaintext; the PIN itself is never written; the DEK leaves the vault file only sealed under a key that needs both the PIN's Argon2id and B.
- **Accepted risk (D3 only):** someone who can open B (malware running as the same user, or someone with the user's Windows password and profile for DPAPI) and copies `vault.pin` can guess the PIN offline, one Argon2id run per guess. A 4-digit PIN falls in hours. The master password resists this; D2 (the default) keeps this file off disk. Organisations that don't accept the risk enforce `vault.pin_first_open = true` and/or a longer `vault.pin_min_length`.
- Rolling `vault.pin` back to reset the wrong-PIN count needs write access to the user's private folder (same-user, out of scope per ADR 0020).

## Rejected options
| Option | Why not |
|---|---|
| Keep the PIN memory-only (ADR 0020 D12 as it was) | Doesn't meet the request: the PIN would be chosen again in every run and could never open Shellglow at start |
| Always write `vault.pin`, refusing it at first open in core | Puts an offline-guessable file on disk even when the person wants the master password first |
| A PIN slot in the vault header itself | Counting a wrong try would mean rewriting the vault, which needs the DEK the PIN is trying to open |
| PIN key without B | A stolen vault and PIN file would give a short PIN up to an offline search |
| A wrong-PIN count in memory for in-run locks | Quitting and starting Shellglow would give fresh tries |
