<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0031 — Password managers through their SDKs, KeePassXC, and what Shellglow brings with it

- **Status:** Accepted (2026-12-08)
- **Date:** 2026-12-08
- **Relates to:** ADR 0006 (P4, P5, P7), ADR 0015, ADR 0023, ADR 0025, AGENTS.md "Secrets", "Dependencies",
  "Licence"

## Context
The maintainer asked for every password manager to be reached natively (through its SDK or API, in Rust first and Go
second), for any program that is still needed to come with Shellglow, dormant while its switch is off, and for
LastPass, Keeper and KeePassXC to be added. Shellglow is GPL-3.0-only (AGENTS.md); whatever it links or ships
must be compatible, and `cargo deny` must pass without loosening `deny.toml`. Each manager was checked first.

## Findings, per manager (checked 2026-12-08)

| Manager | Native route looked at | Licence | Verdict |
|---|---|---|---|
| 1Password | SDKs (Go, Python, JS) | Go SDK: MIT, but it runs `internal/wasm/core.wasm` (13,410,917 bytes, no source) through Extism; signing in with the desktop app loads the proprietary `op_sdk_ipc_client` library from the 1Password install, which needs CGO. 1Password's API & SDK terms forbid reverse engineering, modifying or redistributing its Developer Tools. | Can't be linked into a GPL-3.0-only program, nor `op` shipped. **Keep `op`** (ADR 0015). |
| Bitwarden | Secrets Manager SDK (`bitwarden` crate 2.1.0, `sdk-sm`); the newer `sdk-internal` crates; `rbw`; the `bw` CLI | `bitwarden` 2.1.0: "Bitwarden Software Development Kit License Agreement", §3.3–3.4 forbid redistribution and derivative works. `bitwarden-crypto` / `bitwarden-core` 4.0.0: `GPL-3.0-only OR LicenseRef-Bitwarden-SDK`, but there is no `bitwarden-vault` 4.x on crates.io, and they pull `reqwest` 0.13 and release-candidate crypto (`argon2 =0.6.0-rc.8`, `rsa 0.10.0-rc.17`, `ml-dsa` rc, `ed25519-dalek` pre) and a global allocator (`zeroizing-alloc`). `rbw` 1.15.0: MIT, but a program (agent + CLI), not a library. `bw`: the `bw-oss` builds are GPL-3.0. | The Secrets Manager SDK is for machine secrets and isn't licence-compatible; the vault crates aren't published. **Keep `bw`**. |
| LastPass | LastPass Enterprise API (`developer.lastpass.com/api/openapi.yaml`) | — | Its paths are `/v1/users`, invites, admin levels, managed companies, user groups and reports: it provisions a company's users (Business, Business Max, MSP; early access; an `lpkey_` admin key). **It can't read a vault's items.** `lastpass-cli` (GPL-2.0-or-later with an OpenSSL exception, v1.6.2) reads them, but runs on Linux, macOS and Cygwin only. |
| Keeper | Keeper Secrets Manager Rust SDK (`keeper-secrets-manager-core` 17.4.0) | MIT | Licence-compatible. But Secrets Manager "is available for Business accounts", an administrator must enable it and create an Application with shared folders before a one-time token exists, and the crate turns on `serde_json`'s `preserve_order` and `arbitrary_precision` (which change `serde_json` for the whole workspace), pulls `reqwest` 0.13, `env_logger`, `winapi` and an unpinned `tokio`, and logs payloads at debug level. |
| KeePassXC | KeePassXC-Browser protocol; KeePassXC's SSH Agent | Protocol: none needed (documented, spoken by many clients). `crypto_box` 0.9.1: Apache-2.0 OR MIT, pure Rust. | **Built** (below). |

Sources:
- 1Password: <https://www.1password.dev/get-started/build-integrations>; <https://github.com/1Password/onepassword-sdk-go>
  (LICENSE, `internal/wasm/core.wasm`, `internal/shared_lib_core.go`); <https://1password.com/legal/api-sdk-terms-of-service>.
- Bitwarden: <https://bitwarden.com/help/secrets-manager-sdk/>; <https://crates.io/crates/bitwarden> (2.1.0, LICENSE);
  <https://github.com/bitwarden/sdk-internal> (`bitwarden-crypto`, `bitwarden-core` 4.0.0 manifests);
  <https://crates.io/crates/rbw>; <https://github.com/bitwarden/clients/releases/tag/cli-v2026.11.1> (asset sizes).
- LastPass: <https://developer.lastpass.com/business/docs/#tag/users>, <https://developer.lastpass.com/api/openapi.yaml>;
  <https://github.com/lastpass/lastpass-cli> (COPYING, README, releases).
- Keeper: <https://docs.keeper.io/keeperpam/secrets-manager/developer-sdk-library/rust-sdk>;
  <https://docs.keeper.io/keeperpam/secrets-manager/about/one-time-token>; <https://crates.io/crates/keeper-secrets-manager-core>.
- KeePassXC: <https://keepassxc.org/docs/#faq-ssh-agent-how>; <https://github.com/keepassxreboot/keepassxc-browser/blob/develop/keepassxc-protocol.md>;
  <https://crates.io/crates/crypto_box>.

## Decision
1. **KeePassXC, through its Browser Integration.** Shellglow speaks the KeePassXC-Browser protocol itself
   (`secrets::keepassxc`), straight to KeePassXC's own socket (Linux: `$XDG_RUNTIME_DIR/app/org.keepassxc.KeePassXC/…`,
   `$XDG_RUNTIME_DIR/org.keepassxc.KeePassXC.BrowserServer`; without `XDG_RUNTIME_DIR`, Qt's
   `/tmp/runtime-$USER/app/org.keepassxc.KeePassXC/…` and `/tmp/org.keepassxc.KeePassXC.BrowserServer`, where the
   peer-uid check below keeps another account's socket out; then the snap's) or named pipe (Windows:
   `\\.\pipe\org.keepassxc.KeePassXC.BrowserServer_<user>`). No `keepassxc-proxy`, nothing bundled.
   - **Crypto:** a fresh X25519 key pair per conversation (`change-public-keys`), then NaCl `crypto_box`
     (XSalsa20-Poly1305) with a random 24-byte nonce; every answer, the key trade's included, must carry the
     request's nonce plus one, or it is refused as a replay. Messages holding the association's key are sized
     once for all their parts, so they are never moved and leave no copy behind. Decrypted answers are held in `Zeroizing` memory and read with `json` into wiped
     buffers.
   - **The peer is checked before anything is sent:** on Linux the socket's peer uid must be this process's
     effective uid (`SO_PEERCRED` against `shellglow-osbind::effective_uid`, which works when the process isn't
     dumpable, unlike `/proc/self`); on Windows the pipe's server process must run as this user's SID
     (`shellglow-osbind::pipe_server_is_mine`: `GetNamedPipeServerProcessId`, `OpenProcess`, the token's SID).
   - **Connect is one press.** Turning KeePassXC on starts `associate` at once; KeePassXC shows its own window,
     where the person names and allows the connection. Waiting stops when Connect is pressed again, the app
     locks, or after 5 minutes. A refusal keeps any association made before. With an association kept, Connect
     first asks `test-associate`; only when KeePassXC answers that it doesn't know it is `associate` sent again,
     so KeePassXC merely closed or locked never gets a duplicate.
   - **The association's key (`idKey`) and name are kept in the vault only** (`keepassxc/key`, `keepassxc/id`,
     the vault's own records), never on disk outside it, in logs or over MCP. Turning KeePassXC off forgets
     them. KeePassXC keeps its side until the person removes it there (said in Help).
   - **Logins are asked per host.** KeePassXC has no "list everything", so `SecretProvider::logins_at(address,
     port)` (new, default empty) asks `get-logins` for `ssh://host` (port 22) or `ssh://host:port`, and the
     result joins the existing matching (ADR 0025), looked up side by side with the managers that list
     everything. Listing never asks KeePassXC to unlock; only reading a password (`get`) sends `triggerUnlock`.
     A locked database is said quietly in the sign-in ("KeePassXC is locked: unlock it to see its logins"). A
     reference is `keepassxc://<uuid>/<address asked>`.
   - **The listing wait.** KeePassXC may show its own "Browser Access Request" before giving entries, even to
     list them. Listing waits for that answer as long as a password read does (5 minutes), so its window isn't
     abandoned and asked again at `get`; the sign-in question is shown first, and its logins are offered when
     the answer arrives. Both the listing and the password read stop as soon as the sign-in question goes
     (answered, cancelled, its tab closed) or the app locks, so no worker is held for the whole wait.
   - Signals KeePassXC sends unasked (database locked, and so on) are passed over, within one deadline for the
     whole answer; answers are bounded (8 MiB, 512 entries, 32 signals), and a long answer is scanned once, each
     read carrying on where the last stopped.
2. **KeePassXC's SSH Agent needs nothing new.** KeePassXC adds keys to the system's SSH agent; Shellglow's
   "System agent" already uses it (`SSH_AUTH_SOCK`; on Windows the OpenSSH agent's pipe, then Pageant). Said in
   Help.
3. **Dormant when off** (every manager, enforced, not only KeePassXC): a manager whose switch is off starts no
   process, opens no socket or pipe, makes no network request and reads no file. The registry asks only providers
   in its `allowed` set, and before the engine first sets it (`Secrets::choose`, at start-up) nothing at all is
   allowed: reads, listing and status all require the set to hold the id; constructing a provider
   does no I/O; KeePassXC opens nothing until an association is kept, and nothing at all while off. Tests check
   that the fake KeePassXC was never opened.
4. **1Password and Bitwarden keep their programs** (`op`, `bw`), which come from their makers. The settings row
   says plainly what is needed (1Password: the app, `op`, and "Integrate with 1Password CLI"; Bitwarden: `bw`,
   with a link to get it).
5. **LastPass and Keeper are said, not offered.** The settings page says they can't be connected yet and Help
   says why and what to use meanwhile.
6. **New dependency:** `crypto_box =0.9.1` (default features off; `alloc`, `salsa20`), pinned exactly because it
   is pre-1.0. It brings `crypto_secretbox`, `salsa20` and `poly1305`; its `curve25519-dalek` 4 was in the
   tree already (through `pgp`).


## Consequences
- KeePassXC users connect with one press and approve in KeePassXC; nothing is installed or configured in
  Shellglow beyond the switch.
- Residual: KeePassXC's logins are only found for entries whose URL is the host's address (`ssh://…`); entries
  saved with other URLs aren't offered. KeePassXC itself decides which entries match and may ask the person
  before giving one.
- Residual: the association stays in KeePassXC until removed there; Shellglow can only forget its own side.
- Residual: on Windows a pipe of the expected name owned by another user is refused; a process of the same user
  pretending to be KeePassXC can't be told apart (as for any same-user program; AGENTS.md threat model).
- Residual, accepted: on Windows the pipe's server is identified by its process id
  (`GetNamedPipeServerProcessId`, then `OpenProcess`). If that process ended between the two calls and Windows
  gave its id to another, the account checked would be the newer process's. Exploiting it needs another account's
  pipe server to exit at that moment and a same-account process to receive the id, and it only lets Shellglow
  talk to a program of this account, which the same-user residual above already allows. Not changed.
- Residual: listing can wait up to 5 minutes for KeePassXC's own access window; the sign-in can be answered by
  typing meanwhile, and closing it stops the wait.
