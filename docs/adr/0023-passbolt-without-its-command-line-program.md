<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0023 — Passbolt without its command-line program

- **Status:** Accepted (2026-12-06)
- **Date:** 2026-12-06
- **Amended:** 2026-12-14. rPGP 0.22.1 bounds armor parsing and reports reader errors. Refuse a signed message if its signature count or inner message cannot be read. 2027-01-02. curve25519-dalek 4.1.4 fixes RUSTSEC-2026-0620, so `cargo deny` no longer ignores it.
- **Relates to:** ADR 0006 (P3, P4), ADR 0015, ADR 0020, AGENTS.md "Secrets", "Supply chain"

## Context
Connecting Passbolt needed Passbolt's command-line program (`passbolt`, from go-passbolt-cli) on the PATH
(ADR 0006 P3). The maintainer asked why it still has to be downloaded, and whether Passbolt's GitHub
organisation has an alternative.

Passbolt's own repositories, checked on 2026-12-06, hold no library Shellglow can build in:

| Repository | Language | Usable from Shellglow? |
|---|---|---|
| passbolt_api | PHP (the server) | No: it is the server. |
| go-passbolt, go-passbolt-cli | Go | Only as a separate program, or linked through cgo with a Go toolchain and `unsafe` calls (refused: `unsafe` only in shellglow-osbind). |
| gopenpgp (used by Passbolt) | Go | No, for the same reason. |
| passbolt_browser_extension, passbolt-windows | JavaScript | No: a browser or webview runtime (no webview, constraint). |
| passbolt_android, passbolt_ios | Kotlin, Swift | No. |

## Options
1. **Keep the program.** Nothing new to trust in Shellglow; the person installs one program.
2. **A built-in Passbolt client**: Passbolt's sign-in and REST API with an OpenPGP crate, so nothing is
   downloaded. Candidates: **rPGP (`pgp`)**, MIT or Apache-2.0, pure Rust, no C, `#![forbid(unsafe_code)]`;
   **sequoia-openpgp**, LGPL-2.0-or-later, whose default backend is a C library (Nettle) on Linux and whose
   pure-Rust backend its authors mark experimental.
3. **Shellglow downloads the program itself** at a pinned version and SHA-256. Shellglow would then ship and
   update a third-party program, and the key would still leave the process.

## Decision
Option 2 with rPGP 0.22 (`default-features = false`: no bzip2, so no C), and the program is no longer used
at all. go-passbolt is the protocol's reference: the client takes the same steps as its `api` and `helper`
packages, which Passbolt publishes for exactly this, apps that integrate Passbolt.

- **Sign-in (GPGAuth), as go-passbolt's `Login`:** `POST /auth/login.json` with the key's fingerprint; the
  server answers with a token encrypted to that key (`X-GPGAuth-User-Auth-Token`), which is decrypted, checked
  for its exact shape (`gpgauthv1.3.0|36|<uuid>|gpgauthv1.3.0`, as go-passbolt checks it: the server hasn't proven
  its key, so nothing else it sends is decrypted for it) and sent back; the session cookie (`passbolt_session`, or
  `CAKEPHP`/`PHPSESSID` on older and cloud servers) comes back, then `GET /users/me.json` gives the account's
  id and the CSRF cookie. An answer asking for MFA (`403` with a URL ending `/mfa/verify/error.json`) is told
  apart and refused plainly, as before.
- **Reading:** `GET /resources/{id}.json`, `GET /resource-types/{type id}.json` for its kind (as go-passbolt
  asks for it; kinds don't change, so each is asked for once per server until the account is forgotten; only a slug
  shaped as Passbolt's are, at most 64 characters, is kept, and at most 64 of them: the 65th starts the list
  afresh) and
  `GET /secrets/resource/{id}.json`. v4 details are in the clear; v5 details are decrypted with the account's key (`user_key`) or with the
  organisation's shared key, whose copy encrypted to the account comes from `GET /metadata/keys.json`. A
  `password-string` secret is the password alone; the others are JSON. A description missing from the details
  is taken from the secret, the first of v5's `uris` is the address: as go-passbolt's `GetResourceFromData`.
  A password is read from the secret alone; the details aren't decrypted for it. The list
  (`GET /resources.json`) decrypts names only, never a secret. A shared key that is itself locked with a
  passphrase is refused (Passbolt's have none), so a server can't make each read cost a key derivation. The
  list of the organisation's keys is asked for at most once per errand, and only when a resource needs it. A
  server without them (`404`) has none to give; any other failure to get them fails the list, which would
  otherwise leave out without a word every resource they open.
- **What a server can make it cost:** an answer holds at most 16 MiB (the list of every resource 256 MiB, room for the 100,000 it may name); decrypted text at most 1 MiB; an
  encrypted message at most 2 MiB and 4 encrypted copies of its key (Passbolt makes one), each naming the key it
  is for (none "for anyone"), of which only one may be for the key in hand. rPGP tries every copy a key could
  open, so this keeps each message to one private-key operation, whatever key the server gave. Inside, a
  compressed message is unfolded into wiped memory no larger than an encrypted one may be, and one compressed
  inside another is refused; a signed one may carry at most 2 signatures (each costs a hash of the whole text,
  and signatures aren't checked anyway); anything else inside is refused. An errand
  tries to decrypt at most 4 of the organisation's keys (whether or not they turn out usable), each at most
  64 KiB armored. A list naming more than 100,000 resources, or taking longer than 45 seconds to read, is given
  up.
- **Nothing is written or changed on the server.** Only signing in and out are POSTs.
- **The key** is read from the vault for each errand and dropped with it: rPGP wipes its secret parts
  (`ZeroizeOnDrop`). Only the part a message is for is unlocked, once per errand: the encryption subkey (the
  newest marked for encrypting, as senders choose it; ElGamal, which rPGP can't decrypt with, is passed over),
  which is also where a wrong passphrase is found, before any server is asked. The rest stays locked, so no passphrase
  derivation is spent on it, and a part that didn't unlock isn't tried again in the same errand. Decrypted text is read into memory that is wiped, growing by hand so no copy is left
  behind; the session's cookie line and the second sign-in request are built at their full size at once. The
  session cookie and CSRF token live only in memory (`Secret`), reused until the server ends the session, then
  signed in again. A request refused (`401`/`403`) with a kept session signs in again only once
  `GET /auth/is-authenticated.json` says the session has ended, as go-passbolt's `CheckSession`: one refused
  for another reason costs no key derivation and leaves no second session open. If that check can't be made,
  the errand fails; when its answer says neither yes nor no, the old session is signed out before signing in
  again. Signing out also lets go of the connections kept for later, whose buffers hold the last answers. Every header line is read
  into memory that is wiped; a byte in it that isn't text is replaced where it is, never copied. The cookie taken is the last one of the session's name the server sets, leaving out one being
  deleted.
- **The address is kept with the key** in the vault (`passbolt/address`), and nothing from the account (its key's fingerprint, the answer to the sign-in challenge, the session)
  is ever sent anywhere else; the key itself is never sent.
  The `vault.passbolt_address` setting shows it; settings that name another server, changed in the app (it
  takes effect at once) or from outside, mean Passbolt has to be connected again, and nothing is sent. Accounts
  connected before the address was kept take it from the settings once. The key, passphrase and address are
  read, kept and forgotten under one lock, so they are never read half changed.
- **Races:** errands sign in one at a time; one waiting for another uses the session it made. A connect
  signs in on its own, and the session it replaces is signed out. Connecting, forgetting
  and locking the app start a new generation, read with the account: an errand from an older one makes no new
  session, and a session signed in meanwhile is signed out, not kept; so is the one a connect made if the app
  locked while the account was being kept. Locking the app lets the session go (the
  account stays in the vault, which locks with the app). Forgetting removes the account and signs its session
  out without waiting for the server. Connecting is cancelled between its requests, and asked a last time under the lock just before the
  account is kept: a cancel after that finds it kept, and the app says it is connected rather than undo it,
  which would lose the account kept before it too. Not cancelled is the third step of
  signing in, which gives the token a session needs to be signed out at all (taken even from an answer asking
  for a second step, as go-passbolt does). A session the server opened but that went no further (cancelled, a
  second step asked for, or not kept) is signed out with it. Passbolt asks for that token on every POST,
  signing out included; the stand-in server used by the tests asks for it on every request but the first after
  signing in, which is stricter.
- **Time:** every request gives up after 45 seconds, from connecting to the last byte of the answer; at most 8
  interim (`1xx`) answers are read before the real one. The settings ask every password manager for its state
  on its own, and each row shows its answer as it comes, so a slow Passbolt holds back no other's row.
- **Sending again** (the HTTP client's rule, for every use of it): a kept connection the server has closed is
  let go before it is used. One found closed as it is used is replaced by a fresh one, and the request sent
  again, only if the request wasn't wholly sent or changes nothing (GET, HEAD, PUT, DELETE, OPTIONS); a request
  that timed out is never sent again.
- **HTTPS only**, certificates checked by the system's rules, through the app's own HTTP client (`HttpsWeb`).
  A server whose certificate the system doesn't trust (one it signed itself, common for Passbolt CE) is told
  apart from one that can't be reached, and the person is told to add its certificate to the system's trusted
  ones; there is no way to trust it in Shellglow alone, so nothing can quietly lower the check. The transport
  is a trait (`PassboltWeb`), so tests use a stand-in server that speaks GPGAuth with real keys
  (`tests/common/passbolt_server.rs`).
- Like go-passbolt, signatures on secrets aren't checked, nor the bindings of the account's own key (it comes
  from the person), and the server's own key isn't (TLS identifies it).
- **Nothing is logged.** rPGP logs a secret key's raw bytes at debug level; the `log` crate is built with every
  level compiled out (`max_level_off`), so that can never be shown, even if a logger is added later.
- **Forgetting** the account waits for a connect on its way, and also drops what it gave from the app's
  short-lived cache (`vault.provider_cache_seconds`); a read on its way then isn't kept. Every value a
  password manager hands out is hidden from what AI access can read until the app locks, whether the cache
  keeps it or not (the 256 most recently used). Saving the address setting and
  turning Passbolt on happen with the account kept in the vault, or the account before is put back as it was.

## Consequences
- Nothing to install for Passbolt; the settings row and the Connect dialog no longer mention a program.
- The key and passphrase never leave Shellglow's process; before, they reached the program's environment.
- `cargo deny` ignores two advisories reached only through rPGP, each with its reason in `deny.toml`:
  RUSTSEC-2023-0071 (rsa 0.9 decryption timing) and RUSTSEC-2026-0387 (crypto-bigint 0.5 timing).
  Recovering an RSA key through timing takes a great many timed decryptions of chosen messages. Shellglow decrypts only when the person reads,
  lists or checks Passbolt (or connects it): a sign-in is one decryption, a read a few, a list one for each v5
  resource; the server sees roughly when each ends, and can make a check sign in again, so it does choose what
  is decrypted. What it can't do is ask for decryptions by itself, or as often as such an attack needs. Revisit
  when rPGP moves to versions with fixes.
- Residual: rPGP's and the TLS layer's internal buffers, and each connection's 64 KiB read buffer (which holds
  the answer's head as it arrived), aren't all wiped when they are let go. What Shellglow holds itself is: the HTTP client reads each header line, and keeps
  the answer's headers, in memory that is wiped on every path, and Passbolt's answers stay in one wiped buffer
  rather than being copied. If the system's certificates can't be loaded at start, Passbolt can't be reached
  (it says its server couldn't be reached) rather than reached unchecked. rPGP is pre-1.0 and pinned exactly: every update is reviewed by
  hand.
- Checked against a real Passbolt CE 5.18 in a container (`tests/passbolt_real.rs`, ignored unless
  `SHELLGLOW_PASSBOLT_REAL` names the account file `scripts/passbolt-real/setup.js` makes): a wrong passphrase
  refused before anything is sent, signing in with GPGAuth, a v4 password, a v5 one whose details are encrypted
  to the account's key and one whose details are encrypted to the organisation's shared key (name, username,
  address and password of each), listing all three, and signing out on lock. The container serves plain HTTP
  on loopback, so that test carries the requests over HTTP: the HTTPS client is the app's, used and tested
  everywhere else. Not run against a real server: a second sign-in step (MFA), which is refused as unsupported.
