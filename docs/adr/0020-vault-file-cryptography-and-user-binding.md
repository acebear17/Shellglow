# ADR 0020 — Vault file: post-quantum cryptography and binding to the signed-in user

- **Status:** Accepted
- **Date:** 2026-12-05 (proposed and accepted the same day); D12 added 2026-12-06
- **Amends:** ADR 0004 #4 (this is the vault crypto ADR that #4 asked for), ADR 0001 #5, ADR 0002 #5, ADR 0006 P1/P4/P5, ADR 0015, and the earlier PIN storage
- **Amended:** 2026-12-07 by [ADR 0027](0027-a-pin-kept-in-the-vault-and-the-master-password-first.md) (D12: a PIN kept in the vault, a PIN at start, minimum 4)
- **Amended:** 2026-12-14. RustCrypto Argon2 0.6 runs the existing lanes in parallel. The profiles, file format and memory wiping requirements are unchanged.
- **Amendment proposed:** 2026-12-15 by [ADR 0064](0064-the-account-opens-the-vault-at-the-start-only.md) (D2: how OS unlock is turned on, and that it opens the vault at the start only)

## Context
The initial build replaced the encrypted vault file of ADR 0004 #4 with the OS keychain. The maintainer decided to return to the file. This ADR fixes the cryptography and adds one requirement: **the vault is bound to the signed-in OS user.** On a shared machine Shellglow never opens, lists or asks for the password of another user's vault.

Threat model: offline theft of the vault file; other non-admin users on the same machine; future quantum attackers ("harvest now, decrypt later"). Out of scope: malware running as the same user while the vault is unlocked; a local root/administrator on Linux (root can read any user's files and keys).

## Decision

### D1 — Where the vault lives
- One file per OS user, in that user's own data folder only:
  - Windows: `%APPDATA%\Shellglow\vault.sgv` (roams with a roaming profile).
  - Linux: `$XDG_DATA_HOME/shellglow/vault.sgv`, default `~/.local/share/shellglow/vault.sgv`. The home folder is resolved from the effective UID (`getpwuid(geteuid())`), **never from `$HOME`**, so `sudo` with a preserved `$HOME` can't point Shellglow at another user's vault.
- No "open vault file…" dialog, no command-line path and no portable-mode location for the vault. A portable install keeps settings only; secrets stay in the user's vault.

### D2 — Key hierarchy
- A random 256-bit **data key (DEK)** encrypts the vault contents.
- The DEK is wrapped in **key slots**. Each slot holds the DEK encrypted under its own key-encryption key (KEK):

| Slot | KEK comes from | Default |
|---|---|---|
| Password | Argon2id(master password) **combined with the user-binding secret B** (D4) | Always present |
| OS unlock | A random KEK kept by the OS user store (D4) | Off; the user turns it on (ADR 0004 #4 "optional OS-keychain unlock") |
| Recovery | A random 256-bit recovery code shown once | Offered at creation; policy can forbid |

- The password slot's KEK = `HKDF-SHA-512(ikm = Argon2id(password, salt) ‖ B, salt = header_hash, info = "shellglow/vault/v1/password")`.
- Changing the master password rewraps the DEK only; contents aren't re-encrypted.

### D3 — Algorithms (all 256-bit symmetric; matches CNSA 2.0's 256-bit key rule)

The Argon2 `parallel` feature lets Rayon schedule independent segments of the same slice concurrently.
The lane count comes from the vault header, independent of the number of available CPU threads.
Shellglow still owns and wipes the full working buffer. The updated libcrux HMAC and SHA-2 implementations
also wipe intermediate key and hash state.

| Job | Algorithm | Parameters | Implementation |
|---|---|---|---|
| Contents and slot encryption | **XChaCha20-Poly1305** | 256-bit key, fresh random 192-bit nonce on every write | `libcrux-chacha20poly1305` (Rust compiled from HACL*-verified code) |
| Key commitment | **HMAC-SHA-512** commitment tag over header and each slot, under an HKDF-derived commit key; checked before any decryption | — | `libcrux-hmac` |
| Key derivation | **HKDF-SHA-512** | — | `libcrux-hkdf` |
| Password hardening | **Argon2id** (RFC 9106) | Default: RFC 9106 *first recommended* option — m = 2 GiB, t = 1, p = 4, 256-bit salt, 256-bit output. Machines with < 8 GiB RAM: RFC 9106 *second recommended* option — m = 64 MiB, t = 3, p = 4. Parameters are stored in the header and re-tuned on password change | `argon2` (RustCrypto) |
| Randomness | OS CSPRNG | — | `getrandom` (already a dependency) |

Rationale:
- **Post-quantum at rest.** A password-encrypted file has no public-key step, so its quantum exposure is the symmetric layer. 256-bit keys and SHA-512 are the post-quantum choice, and CNSA 2.0 requires 256-bit keys at every level. No key leaves the machine (D6).
- **XChaCha20-Poly1305 over AES-256-GCM.** The 192-bit nonce makes random nonces safe for a file rewritten many times. libcrux's AES-GCM is x64/AES-NI only, while its ChaCha20-Poly1305 runs on x64 and arm64.
- **Explicit key commitment.** Poly1305 and GCM tags don't commit to the key, which enables partitioning-oracle attacks on password-based encryption. The HMAC commitment tag closes that.

### D4 — Binding to the signed-in user
**B** is a random 256-bit secret, created with the vault and stored only through the OS's per-user protection. Without B the password slot can't be opened, even with the right password. The vault file copied to another account or machine won't open with the password alone.

| OS | How B is protected | Notes |
|---|---|---|
| Windows | **DPAPI user scope:** `CryptProtectData` **without** `CRYPTPROTECT_LOCAL_MACHINE`; blob in `%APPDATA%\Shellglow\vault.bind` | Only the same user (same logon credential) can unprotect it; works across a roaming profile. An administrator *resetting* the user's Windows password makes B unrecoverable → recovery code (D5b) |
| Linux, 1st choice | **`systemd-creds --user`** (systemd ≥ 256): credential encrypted for the calling user with the TPM2 and/or the host key | Machine- and user-bound. Not on RHEL 9 (systemd 252); on RHEL 10 (systemd 257) |
| Linux, 2nd choice | **Secret Service** item in the user's login keyring | Used when systemd-creds `--user` is missing |
| Linux, neither | Vault creation is **refused** while `vault.require_user_binding` is true (default). If policy sets it false: no B, a visible "not bound to this account" warning, and only the D5 checks apply |

The OS-unlock slot (D2) stores its KEK through the same mechanism, so it is user-bound too.

### D5 — Never touching another user's vault
Before showing any password prompt, Shellglow checks, in order:
1. The vault path came from D1 for the **current effective user**.
2. The file's owner is the current user (Windows SID / Linux UID).
3. No other non-admin principal can read it: Windows ACL holds only the user, SYSTEM and Administrators; Linux mode is `0600` and the folder is `0700`. A wider permission is repaired if the file is ours, otherwise refused.
4. The header's **owner tag** matches: `HMAC-SHA-512(key = B, "owner" ‖ SID-or-UID ‖ machine-id)`. The tag is checked using B, so a vault from another account is rejected **without** prompting.

On any failure Shellglow shows "This vault belongs to a different account" and offers "Create a new vault" or "Restore from a recovery code". It never asks for that vault's password.

### D5b — Recovery
- The recovery code is 256 random bits, shown once (grouped Base32), never stored by Shellglow. It opens the recovery slot on any machine. This deliberately bypasses B for disaster recovery: lost Windows profile, admin password reset, new PC.
- Restoring creates a new B for the current user and rewraps the DEK. Policy `vault.allow_recovery_code` can forbid recovery codes (strictest setup: vault bound to one account, no recovery).

### D6 — Keys stay on the machine
- No key leaves the machine: there is no device enrolment, sharing or sync. Their cryptography is in `ROADMAP.md`.

### D7 — File format and writing
- Header (all authenticated as associated data): magic `SGVAULT1`, format version, KDF parameters, salts, owner tag, slot list, monotonic write counter, commitment tags.
- Body: the serialised secret map, XChaCha20-Poly1305 encrypted under a subkey of the DEK.
- Every save writes a new file and renames it over the old one, so a crash keeps the previous version. Secrets in memory stay in `Zeroizing` buffers; the DEK lives only while the vault is unlocked, and auto-lock (`vault.auto_lock_minutes`) drops it.
- Wrong passwords cost one Argon2id run each, plus an in-app back-off.

### D8 — Code structure and dependencies
- `shellglow-core` keeps `#![forbid(unsafe_code)]`. DPAPI needs unsafe FFI, so a new small crate **`shellglow-osbind`** (unsafe allowed, every block justified) implements a `UserBinding` trait. It is the only crate with unsafe code: the Windows AI-pipe access list of ADR 0018 moves into it from `shellglow-mcp` (ADR 0021). Adapters: DPAPI (Windows), systemd-creds and Secret Service (Linux), and an in-memory fake for tests. Core receives it by injection, like the keychain today.
- New dependencies (all Apache-2.0 or MIT; allowed by `deny.toml`): `libcrux-chacha20poly1305`, `libcrux-hkdf`, `libcrux-hmac`, `argon2`, `windows` (Win32 DPAPI feature). Pinned with `=`. libcrux crates are pre-1.0, so updates are reviewed by hand. `libcrux-ml-kem` is added with sync, not now.
- `keyring` stays only for the OS-unlock slot on Linux (Secret Service) and for the migration in D10.

### D9 — Policy keys (extends ADR 0004 M3 / ADR 0006 P5)
| Key | Default | Effect |
|---|---|---|
| `vault.require_user_binding` | true | Refuse to create or open a vault without B |
| `vault.allow_os_unlock` | true | Allow the OS-unlock slot |
| `vault.allow_recovery_code` | true | Allow the recovery slot |
| `vault.kdf_profile` | `rfc9106-first` | `rfc9106-first` or `rfc9106-second`; policy can't go below second |
| `vault.min_password_length` | 10 | Master password minimum (10 to 128; core never accepts a new one shorter than 10, and a vault made with a shorter one still opens) |

### D10 — Migration from the build's keychain vault
On first start of this version: if keychain entries from the earlier keychain vault or ADR 0015 (`own/…` manager sign-ins) exist, Shellglow asks the user to set a master password, writes them all into the new vault, reads every one back to verify, and only then deletes the keychain entries. If anything fails, nothing is deleted and the user is told. Passbolt and Bitwarden sign-in material (ADR 0015) moves into the vault. **Amended 2026-12-08:** no earlier version was ever shipped, so the start-up question ("Move your saved passwords", which spoke of earlier versions) and its help text are gone; the silent move after the vault opens stays, with its tests, until the code is retired.

### D11 — Acceptance tests
- Known-answer tests for each primitive (libcrux and RFC 9106 vectors) through our wrappers.
- Vault round-trip; tampering with any header byte, slot or body byte → refused before decryption.
- Wrong user: a vault created by user A (fake binding A), opened as user B (fake binding B) → "different account", **no password prompt** raised (UI test).
- File with wrong owner or wider permissions → refused or repaired per D5.
- Crash during save → previous vault still opens.
- Migration from keychain entries → all present in the vault; keychain emptied only after verification.
- Windows CI: real DPAPI round-trip. Linux CI: systemd-creds `--user` on Fedora and Arch containers where available, Secret Service via `gnome-keyring` under Xvfb.

### D12 — Auto-lock and PIN quick unlock (added 2026-12-06)
Owner decision: keep a PIN, as a **quick way back in after an auto-lock**, with the master password still required at start-up. The master password stays the only key stored with the vault.

**Auto-lock**
- `vault.auto_lock_minutes`: default 15; **0 = Never**. The setting shows "Never" as a choice, not a number. Policy can enforce a value, which removes Never.
- The vault also locks on demand (Lock button, shortcut). With Never, the DEK stays in memory until Shellglow quits or the user locks it.

**PIN quick unlock (memory only)**
- Optional. Set after the vault is unlocked with the master password.
- When the vault auto-locks, Shellglow **wraps the DEK in memory** and wipes the plain DEK:
  - `K_pin = HKDF-SHA-512(ikm = Argon2id(PIN, salt_pin) ‖ R, info = "shellglow/vault/v1/pin")`.
  - `R` is 256 random bits created at that moment, kept only in process memory.
  - Argon2id uses the D3 profile.
  - The wrapped DEK is XChaCha20-Poly1305, as in D3.
- **Nothing PIN-related is ever written to disk or the keychain**, so a stolen vault file can't be attacked through the PIN.
- The PIN stops working, and the **master password is required**, when any of these happens:
  - Shellglow quits or restarts.
  - 5 wrong PINs in a row (`vault.pin_attempts`). The wrapped DEK and R are wiped.
  - `vault.pin_max_hours` pass since the last master-password unlock (default 12; **0 = Never**, then the PIN keeps working until one of the other conditions applies).
  - The PIN is turned off, or policy forbids it.
- Each wrong PIN also costs one Argon2id run, plus the in-app back-off.
- While locked, the existing lock rules stay: the window answers only what is needed to unlock; AI access is refused (ADR 0010); `vault.app_lock` can hide the whole window.

**PIN rules:** at least 6 characters (`vault.pin_min_length`); digits or any characters; must not equal the master password.

**Policy keys (added to D9)**
| Key | Default | Effect |
|---|---|---|
| `vault.allow_pin` | true | Allow PIN quick unlock |
| `vault.pin_min_length` | 6 | Shortest PIN |
| `vault.pin_attempts` | 5 | Wrong PINs before the master password is required (policy can lower it) |
| `vault.pin_max_hours` | 12 | Hours a PIN keeps working after a master-password unlock; 0 = Never (shown as "Never", not a number). An enforced policy value removes Never; policy can lower it |
| `vault.auto_lock_minutes` | 15 | 0 = Never; an enforced policy value removes Never |

**Owner choice (2026-12-06):** both timers offer Never. With PIN expiry set to Never, the PIN works for as long as Shellglow stays open; a restart, 5 wrong PINs or turning the PIN off still require the master password.

**Accepted risk:** malware running as the same user can read process memory and get R and the wrapped DEK, then guess the PIN offline. That attacker could also read the unlocked vault directly, which is already out of scope (Context).

**Replaces** the earlier PIN design: no PBKDF2 PIN hash in the keychain and no persistent guess counter, because nothing PIN-related persists. Remove `secrets/lock.rs`'s keychain verifier and its entries (`lock/verifier`, `lock/guesses`) during the D10 migration.

**Acceptance tests (added to D11)**
- Auto-lock, then the right PIN unlocks without the master password.
- 5 wrong PINs: the PIN is refused from then on; the master password unlocks.
- After a restart the PIN is never offered; the master password is required.
- After `vault.pin_max_hours` the master password is required; with 0 (Never) the PIN still works after that time, but not after a restart.
- An enforced policy value for `vault.pin_max_hours` hides Never.
- No file or keychain entry changes when a PIN is set, used or cleared.
- `auto_lock_minutes = 0` never locks; an enforced policy value hides Never.

## Consequences
- AGENTS.md "Secrets" rule now reads: secrets are never written to disk **in plaintext**; the only place they persist is the encrypted vault file (amended 2026-12-05).
- Copying the vault file is no longer a backup on its own. Backups need the file **plus** the recovery code.
- Linux distributions without systemd 256+ and without a Secret Service provider can't create a bound vault unless policy turns binding off.
- Unlock uses up to 2 GiB of RAM for about a second (to be measured). It doesn't touch cold start: the vault opens on demand.

## Rejected options
| Option | Why not |
|---|---|
| OS keychain as the vault | Rejected after comparing both approaches (2026-12-05) |
| AES-256-GCM | Non-AES-NI CPUs lack libcrux support; 96-bit nonce is tight for random nonces |
| AES-256-GCM-SIV | Misuse-resistant, but no formally verified Rust implementation in use here; XChaCha's nonce size already removes the nonce risk |
| Password-only vault, no B | Doesn't meet the user-binding requirement |
| `CRYPTPROTECT_LOCAL_MACHINE` | Any user on the machine could unprotect B |

## Sources
- NSA CNSA 2.0 FAQ — https://media.defense.gov/2022/Sep/07/2003071836/-1/-1/1/CSI_CNSA_2.0_FAQ_.PDF
- RFC 9106 (Argon2) — https://www.rfc-editor.org/rfc/rfc9106 ; recommended options summarised at https://github.com/hynek/argon2-cffi/issues/101
- XChaCha20-Poly1305 draft — https://datatracker.ietf.org/doc/html/draft-irtf-cfrg-xchacha-03
- Partitioning oracle attacks (Len, Grubbs, Ristenpart, USENIX Security 2021) — https://usenix.org/conference/usenixsecurity21/presentation/len
- libcrux — https://github.com/cryspen/libcrux ; libcrux-ml-kem — https://docs.rs/libcrux-ml-kem ; libcrux-aead verification note — https://lib.rs/crates/libcrux-aead
- RustCrypto argon2 — https://docs.rs/argon2
- CFRG hybrid KEMs — https://datatracker.ietf.org/doc/draft-irtf-cfrg-hybrid-kems/ ; X-Wing — https://datatracker.ietf.org/doc/draft-connolly-cfrg-xwing-kem/
- DPAPI CryptProtectData — https://learn.microsoft.com/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata ; scope/limitations — https://learn.microsoft.com/en-ie/Windows/Win32/seccrypto/example-c-program-using-cryptprotectdata
- systemd-creds `--user` (added in v256) — https://www.freedesktop.org/software/systemd/man/257/systemd-creds.html
- RHEL systemd versions — https://access.redhat.com/errata/RHBA-2025:20938 (RHEL 9, 252) ; https://access.redhat.com/errata/RHSA-2026:18153 (RHEL 10, 257)
