<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0066 — Fuzzing what servers and files send

- **Status:** Proposed
- **Date:** 2026-12-16
- **Relates to:** [ADR 0002](0002-platform-rules.md) #5 (code quality), [ADR 0020](0020-vault-file-cryptography-and-user-binding.md)
  (the vault file), [ADR 0019](0019-updates-from-github-releases.md) (updates)

## Context

Much of what Shellglow reads comes from someone else: the bytes a server writes to the terminal, a VNC server's
frames, an OpenSSH configuration, a vault file someone could have changed on disk, a release's notes and list of
hashes, imported hosts and highlighting profiles. Each is read by code that must never panic, hang or use memory
without bound, whatever it is given.

The tests cover the inputs people thought of: recorded sessions, terminal fixtures, and property tests in the editor.
Nothing yet tries the inputs nobody thought of. OpenSSF's guides and its Scorecard count fuzzing as a basic practice
for a program that reads what servers and files send, and the [threat model](../threat-model.md) names both as
attackers.

## Decisions

1. **cargo-fuzz with libFuzzer.** A `fuzz/` crate at the root, outside the workspace (`exclude` in `Cargo.toml`), so
   the app, its lockfile and `cargo deny`'s view of the app don't change. Its only new dependency is `libfuzzer-sys`
   (MIT or Apache-2.0, both on the allowlist), with `arbitrary` where a target needs structured input. It has its own
   lockfile, and `cargo deny` checks it as well.
2. **Nightly Rust for the fuzz crate only.** cargo-fuzz needs nightly for its sanitizers. `fuzz/rust-toolchain.toml`
   pins one nightly date. The app keeps its stable toolchain.
3. **First targets**, each a few lines calling what the app calls:
   - the terminal, fed any bytes, then resized and scrolled (escape sequences, OSC 7 and 9;9, the scrollback archive);
   - the vault file's reader, before any key is used (`secrets::vaultfile`);
   - the OpenSSH configuration reader (`openssh::load`);
   - the VNC decoder (`vnc::decode`);
   - an update's notes and its list of hashes (`update`);
   - importers and highlighting profiles.

   A reader that is private today is reached through a `fuzzing` feature of `shellglow-core`, off by default, which
   makes it public and does nothing else. No release is built with it.
4. **Where it runs.** `scheduled.yml` runs each target for a few minutes each night when `main` changed, starting from
   a corpus kept in `fuzz/corpus/` (seeded from `tests/fixtures/`). A crash fails the job and uploads the input that
   caused it. It never blocks a pull request.
5. **What a crash becomes.** A crash that a server or a file can cause is handled as a security report
   ([handling-reports.md](../security/handling-reports.md)). Its input becomes a regression test in the crate it
   belongs to, under `tests/fixtures/`, so ordinary CI catches it again.
6. **OSS-Fuzz later.** Once the targets have run cleanly for a while, the project applies to OSS-Fuzz, which runs them
   continuously and reports privately. That needs a maintainer e-mail address for its reports, decided then.

## Consequences

- One new dependency, used only by a crate that is never shipped.
- A nightly toolchain to update now and then, separately from the app's.
- Crashes found at night are triaged like any report; most will be panics fixed with a test.
- The Scorecard *Fuzzing* check passes.

## Alternatives

| Option | Why not |
|---|---|
| More property tests only | Good for rules a person can state. They don't explore unknown byte streams the way coverage-guided fuzzing does |
| `bolero` or `afl.rs` | `bolero` adds a layer over the same engines; `afl.rs` needs AFL++ installed. cargo-fuzz is what OSS-Fuzz expects for Rust |
| Fuzzing inside the workspace | Puts nightly-only code and its dependency in the app's lockfile |
| OSS-Fuzz straight away | It wants targets that already run cleanly, and a contact address |
