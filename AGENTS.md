# Shellglow — agent instructions

Shellglow is an open-source, local-first SSH and terminal workspace for people who run servers: terminals, files and transfers, remote desktops, a vault, policy for organisations, and AI access the person controls. Rust, Slint UI, **GPL-3.0-only**. It ships for Windows and Linux (Arch, Debian, Fedora/RHEL), on x64 and ARM64, and for macOS 13 or later on Apple silicon and Intel, as an app signed ad hoc with no Developer ID (ADR 0067; what isn't on macOS yet is in `docs/install/macos.md`).

This file is the single source of truth for every coding agent. Tool-specific files (`CLAUDE.md` and similar) only point here. The longer lists are in [`docs/dev/engineering-standards.md`](docs/dev/engineering-standards.md): read the sections its first table names for your kind of change.

## Ground truth

- **Decisions live in `docs/adr/`.** Before changing any area, read the ADRs that govern it. The index, with each record's status, is `docs/adr/table-of-contents.md`. A `Proposed` record isn't a decision yet.
- **New architectural decision → stop.** Write a new ADR with status `Proposed`, then hand back to the maintainer, unless the assignment already says to go on. Architecture includes: crate boundaries, new dependencies, protocols, storage formats, security model, policy schema shape, UI toolkit behaviour. Routine implementation needs no ADR. Never change what an accepted ADR decided without a new one that says so.
- **UI and motion reviews** use `docs/design-principles.md` as the standard for good vs bad. It is a review lens, not implementation instructions.
- **Local-first.** No routine change may make Shellglow need a server of ours, cloud sync or telemetry. What leaves the computer is in `PRIVACY.md`.

## Workspace map

| Crate | Owns |
|---|---|
| `shellglow-core` | All behaviour, behind deep modules: `Session`, `Terminal`, `Transfer`, `Tunnel`, `Vault`, `SecretProvider`, `Permissions`, `Audit`. Owns the multi-threaded Tokio runtime. Headless. |
| `shellglow-ui` | Slint adapter, and the shipped program (`shellglow`). Renders core state, forwards user intent as messages. Holds no behaviour. |
| `shellglow-mcp` | MCP server adapter (rmcp). Peer of the UI over the same core interface. Holds no behaviour. |
| `shellglow-script` | The Lua automation engine (ADR 0049): sandbox, script permissions, library, schedules. Reaches hosts only through core. |
| `shellglow-policy` | Policy schema, generators (ADMX, en-US ADML, Linux and macOS JSON schema, docs), and the runtime policy reader. |
| `shellglow-osbind` | OS integration that needs unsafe FFI: user binding for the vault (`UserBinding`: DPAPI on Windows; the login keychain on macOS; systemd-creds `--user` or Secret Service on Linux; in-memory fake for tests), the Windows AI-pipe access list, who may open a file (the vault, and files the editor saves), putting a file in another's place (ADR 0060), and the contained process scripts run in (ADR 0056). In a Flatpak, the computer outside it (`host`: its programs, found and started there, ADR 0017), which every crate starting a program uses; it needs no unsafe code, but is OS integration like the rest. The only crate allowed unsafe code (ADR 0020, ADR 0021 R9). Holds no other behaviour. |
| `shellglow-editor`, `shellglow-editor-ui` | Text editor, diff and hex viewers for any part of the app: the engine without UI, and its sessions and Slint components (ADR 0055, proposed; `docs/editor/embedding.md`). Know nothing of where documents come from. `shellglow-editor-demo` shows them in a window and isn't shipped. |

Seams sit where two real adapters exist: transport (live SSH / recorded fixture), secret source (built-in vault / 1Password / Proton Pass / Passbolt / Bitwarden), OS user binding (Windows / macOS / Linux / test fake), front-end (Slint / MCP). Network, OS keychain, user binding, clock and secret providers are **injected**, never constructed inside core.

Before adding a service, store, queue, policy reader, provider or UI component, look for the one that exists and extend it. `scripts/quality/architecture.py` and `scripts/unsafe-only-in-osbind.sh` enforce the crate boundaries; don't weaken them or add an exception to pass.

## How to work

1. **Your own worktree and branch.** Fetch, branch from the latest `origin/main`, and work in a Git worktree of your own with its own target directory. Other agents work in the other checkouts: never edit, reset, clean or switch branches in them, and never discard work that isn't yours. Check open pull requests for overlapping work first.
2. **Red first.** Write a failing test through the core interface. Protocol and terminal work is specified against fixtures in `tests/fixtures/` (recorded SSH/SFTP sessions, terminal escape-sequence fixtures). A fixed defect gets a test that fails without the fix, where that is practical.
3. **Green**, keeping behaviour in `shellglow-core`.
4. **Reach the person.** A feature for people isn't done in core alone: see the next section.
5. **Stay in scope.** One change per pull request, no unrelated refactors or reformatting. A defect found outside the scope becomes an issue (see below), not a silent extra.

## A feature is done when a person can use it

A backend, a demo (`shellglow-editor-demo`, a `--screenshot` page), a fake provider, a disabled control or a button with nothing behind it is **not** a finished feature. For anything meant for people, walk [the list](docs/dev/engineering-standards.md#1-whole-features) and do each layer that applies: a way in from the shipped window, the real provider, settings, policy key, consent, errors, cancelling, restart, keyboard, translations, the manual, tests, packaging.

Libraries, development tools, foundations and deferred integrations are fine when the pull request says that is what they are, and no document presents them as available.

## Definition of done

Do what the kind of change needs; the table by kind is in [engineering-standards.md](docs/dev/engineering-standards.md#2-definition-of-done). For a change to code:

- `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` and `cargo deny check` pass.
- `cargo run -p shellglow-policy --bin shellglow-policy-gen -- --check` passes: every new setting has a key in `policy/schema.toml`, and the generated files are regenerated and committed, never edited by hand.
- Budgets hold: `cargo test --release -p shellglow-core --test budgets`, within **5%** of `main` (ADR 0004 #1, numbers in ADR 0008 #4; `benches/README.md`). Needed when the change can affect speed or memory.
- Every new user-visible string is translatable (ADR 0007 R5) and translated in every language under `i18n/`; a change to what the app does is in the manual (`crates/shellglow-ui/help/`), in every language.
- The acceptance criteria of the issue are met, and what isn't met is said.
- CI is green on the pull request. Required checks and what each failure means: `docs/dev/ci.md`.

A change to documentation alone needs its links, paths and commands checked, not a build. Never weaken, skip or delete a test, a budget or a lint to get to green; a failure that isn't yours is reported, not ignored.

**Say only what you checked**, in these words: *source inspected*, *compiles*, *unit tested*, *integration tested*, *run in the shipped app* (name the system), *not verified*, *blocked by …*. Passing tests don't show that a workflow in the window works. Linux says nothing about Windows, one protocol nothing about another, a fake provider nothing about the real one.

**Before you start the app**, make sure it can't reach the maintainer's running Shellglow or vault. `--profile` (or `SHELLGLOW_PROFILE`) moves the data folder, **not the vault**, which is always the account's (ADR 0020); a release build started twice hands over to the one already running (ADR 0057). Use a new temporary profile and a debug build at least, and another account, container or virtual machine for anything that touches a vault. Only made-up hosts, users and secrets. [Steps](docs/dev/engineering-standards.md#4-running-the-shipped-app).

## Git and GitHub

- `main` is protected: no direct pushes. Work on a branch, open a PR, squash-merge it (the only merge method enabled; history stays linear). Agents merge, close issues and file issues only when the maintainer has said they may.
- No force-pushes to `main` or to a branch someone else works on. Resolve all review conversations before merging; new commits dismiss earlier approvals. Bring the branch up to date with `main` before calling it ready.
- Head branches are deleted automatically after merge.
- Tags matching `v*` (SemVer, e.g. `v0.1.0`) are protected: they cannot be moved or deleted. Only the maintainer creates release tags, annotated, from `main` after merge. Agents must not create, move, or delete tags.
- Every commit subject and PR title is a [Conventional Commit](https://www.conventionalcommits.org/en/v1.0.0/) (`type(scope): description`; types and scopes in `CONTRIBUTING.md`), and every commit is signed off with `git commit -s` (ADR 0007 R2). The PR title becomes the squashed commit's message. CI refuses anything else.
- **Issues.** A confirmed ordinary defect is one GitHub issue (search for a duplicate first, use the template, say whether you saw it run or read it in the source), never a Markdown report in the repository. `Closes #n` only when every acceptance criterion is met; otherwise `Refs #n` and what is left.
- **Security problems are never public**: no issue, pull request, commit message or comment names one. They go to the maintainer privately, through the Security tab (`SECURITY.md`, `docs/security/handling-reports.md`).
- **Finish with a report**: branch, base and final commit, pull request, what changed, tests added, checks actually run, what was run in the app and where, what wasn't verified, what is left. [Template](docs/dev/engineering-standards.md#11-the-report-at-the-end).
- **CodeRabbit** allows 50 chat messages an hour: push fixes together, don't acknowledge each thread, and put what is left in one comment. [Details](docs/dev/engineering-standards.md#12-issues-and-review).

## Rules by area

**Code quality.** `clippy::unwrap_used`, `expect_used`, `indexing_slicing` and `panic` are denied; each exception carries a comment justifying it. `shellglow-core` is `#![forbid(unsafe_code)]`. Unsafe code is allowed only in `shellglow-osbind`, each block with a `// SAFETY:` comment. Every source file starts with `// SPDX-License-Identifier: GPL-3.0-only`. No error is swallowed: it is handled, shown or logged.

**Dependencies.** Only licences on the `deny.toml` allowlist. A new dependency is an architectural decision (see Ground truth).

**Secrets.** Secrets live only in zeroised memory while in use. They are never written to the database, logs, crash reports, or any MCP response, and never to disk in plaintext (the Flatpak hands a program its settings in a file only the account can read, in a memory file system, removed as it starts: ADR 0015). The only place a secret persists is the encrypted vault file, bound to the signed-in OS user (ADR 0020). Hosts store secret *references*, never values. Never open, list or prompt for another user's vault.

**Threading.** The UI thread never awaits SSH work, nor any other network or file work. Core and UI exchange messages; the UI applies updates via Slint's event-loop handoff.

**State.** Name a host, tab, document, transfer or workspace by its stable id, never by its row or position. Work that finishes later checks that its target still exists and hasn't changed before it writes, and writes only what it owns. [The questions to ask](docs/dev/engineering-standards.md#5-state-and-what-is-kept).

**UI.** Every colour, size, spacing and motion value comes from the `Theme` global. Every user-visible string uses `@tr()`. Use the shared components before making one. Motion follows restraint: terminal output, typing and keyboard-driven actions stay still; only occasional surfaces (sheets, host editor, toasts, transfer progress) animate, using named motion tokens. Reduced-motion and reduced-transparency settings are always honoured. Everything works from the keyboard, in both themes, and in the longest translation.

**MCP and AI access.** Off by default. Every tool call passes through `Permissions` (scope → tool → mode, command and path rules, expiry, kill switch) and is written to `Audit`. Policy can only tighten, never loosen.

**Policy.** Managed enterprise policy outranks user settings (machine-managed → user-managed → user → recommended → default; a recommended value is only where a setting starts, ADR 0063). Invalid policy values are ignored and logged, never fatal. A rule holds on every way in: the window, the command palette, the command line, AI and MCP, scripts, background work, reconnecting and restored workspaces.

**Performance.** Startup never waits on the network. No claim of faster or smaller without a measurement on the same machine; no background task or cache without a limit.

**Platforms.** What differs between systems (paths, permissions, processes, the keychain, windows, shortcuts, starting other programs) goes behind `shellglow-osbind` or the platform module that already exists, not into shared code. Don't write that something works on a system where it wasn't run.

## Pointers

- Architecture and every decision → `docs/adr/`
- Tests: suites, fixtures, coverage → `docs/testing.md`
- What CI checks and how to run each check here → `docs/dev/ci.md`
- Setup, adding a language, commit types, releases → `CONTRIBUTING.md`
- UI/UX review standard → `docs/design-principles.md`; tabs and panes that aren't terminals → `docs/dev/workspace-content.md`
- Policy schema and generators → `policy/` and ADRs 0004, 0005, 0006, 0020
- Vault cryptography, user binding and PIN → ADR 0020; what is protected from whom → `docs/threat-model.md`
- Changes to the founding ADRs (AI access, renderer, unsafe code, updates) → ADR 0021
