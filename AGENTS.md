# Shellglow — agent instructions

Shellglow is an open-source SSH and terminal workspace. Rust, Slint UI, **GPL-3.0-only**. Targets Windows and Linux (Arch, Debian, Fedora/RHEL).

This file is the single source of truth for every coding agent. Tool-specific files (`CLAUDE.md` and similar) only point here.

## Ground truth

- **Decisions live in `docs/adr/`.** Before changing any area, read the ADRs that govern it. The index is `docs/adr/table-of-contents.md`.
- **New architectural decision → stop.** Write a new ADR with status `Proposed`, then hand back to the maintainer. Architecture includes: crate boundaries, new dependencies, protocols, storage formats, security model, policy schema shape, UI toolkit behaviour.
- **UI and motion reviews** use `docs/design-principles.md` as the standard for good vs bad. It is a review lens, not implementation instructions.

## Workspace map

| Crate | Owns |
|---|---|
| `shellglow-core` | All behaviour, behind deep modules: `Session`, `Terminal`, `Transfer`, `Tunnel`, `Vault`, `SecretProvider`, `Permissions`, `Audit`. Owns the multi-threaded Tokio runtime. Headless. |
| `shellglow-ui` | Slint adapter. Renders core state, forwards user intent as messages. Holds no behaviour. |
| `shellglow-mcp` | MCP server adapter (rmcp). Peer of the UI over the same core interface. Holds no behaviour. |
| `shellglow-script` | The Lua automation engine (ADR 0049): sandbox, script permissions, library, schedules. Reaches hosts only through core. |
| `shellglow-policy` | Policy schema, generators (ADMX, en-US ADML, Linux JSON schema, docs), and the runtime policy reader. |
| `shellglow-osbind` | OS integration that needs unsafe FFI: user binding for the vault (`UserBinding`: DPAPI on Windows; systemd-creds `--user` or Secret Service on Linux; in-memory fake for tests), the Windows AI-pipe access list, who may open a file (the vault, and files the editor saves), putting a file in another's place (ADR 0060, proposed), and the contained process scripts run in (ADR 0056). The only crate allowed unsafe code (ADR 0020, ADR 0021 R9). Holds no other behaviour. |
| `shellglow-editor`, `shellglow-editor-ui` | Text editor, diff and hex viewers for any part of the app: the engine without UI, and its sessions and Slint components (ADR 0055, proposed; `docs/editor/embedding.md`). Know nothing of where documents come from. `shellglow-editor-demo` shows them in a window and isn't shipped. |

Seams sit where two real adapters exist: transport (live SSH / recorded fixture), secret source (built-in vault / 1Password / Proton Pass / Passbolt / Bitwarden), OS user binding (Windows / Linux / test fake), front-end (Slint / MCP). Network, OS keychain, user binding, clock and secret providers are **injected**, never constructed inside core.

## How to work

1. **Red first.** Write a failing test through the core interface. Protocol and terminal work is specified against fixtures in `tests/fixtures/` (recorded SSH/SFTP sessions, terminal escape-sequence fixtures).
2. **Green**, keeping behaviour in `shellglow-core`.
3. **Done** means every check below passes on all CI targets.

### Definition of done

- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, `cargo deny check` all pass.
- Benchmarks stay within **5%** of `main` (ADR 0004 #1).
- Every new setting has a key in `policy/schema.toml`, generated artefacts are regenerated and committed.
- Every new user-visible string is translatable (ADR 0007 R5).

## Git workflow

- `main` is protected: no direct pushes. Work on a branch, open a PR, squash-merge it (the only merge method enabled; history stays linear).
- No force-pushes to `main`. Resolve all review conversations before merging; new commits dismiss earlier approvals.
- Head branches are deleted automatically after merge.
- Tags matching `v*` (SemVer, e.g. `v0.1.0`) are protected: they cannot be moved or deleted. Only the maintainer creates release tags, annotated, from `main` after merge. Agents must not create, move, or delete tags.
- Every commit subject and PR title is a [Conventional Commit](https://www.conventionalcommits.org/en/v1.0.0/) (`type(scope): description`; types and scopes in `CONTRIBUTING.md`), and every commit is signed off with `git commit -s` (ADR 0007 R2). The PR title becomes the squashed commit's message. CI refuses anything else.

### CodeRabbit chat

Each person has 50 chat messages per hour across all repositories owned by `acebear17`. The full allowance resets at the end of each fixed hour, starting with the first message. A burst can pause chat in this repository for about a minute. See [CodeRabbit chat rate limits](https://docs.coderabbit.ai/guide/chat#chat-rate-limits).

- Push fixes together and let CodeRabbit recheck them. Skip per-thread acknowledgements. Replies in CodeRabbit threads count by default even without a mention.
- Group remaining questions in one PR comment with `@coderabbitai` and links to the relevant threads. Omit the mention from status updates. Commands and CodeRabbit checkbox actions also count.
- Space out follow-ups. If rate-limited, continue other work and wait for the interval CodeRabbit specifies before resending any still-needed message. CodeRabbit does not queue rejected messages.

## Rules by area

**Code quality.** `clippy::unwrap_used`, `expect_used`, `indexing_slicing` and `panic` are denied; each exception carries a comment justifying it. `shellglow-core` is `#![forbid(unsafe_code)]`. Unsafe code is allowed only in `shellglow-osbind`, each block with a `// SAFETY:` comment. Every source file starts with `// SPDX-License-Identifier: GPL-3.0-only`.

**Dependencies.** Only licences on the `deny.toml` allowlist. A new dependency is an architectural decision (see Ground truth).

**Secrets.** Secrets live only in zeroised memory while in use. They are never written to the database, logs, crash reports, or any MCP response, and never to disk in plaintext. The only place a secret persists is the encrypted vault file, bound to the signed-in OS user (ADR 0020). Hosts store secret *references*, never values. Never open, list or prompt for another user's vault.

**Threading.** The UI thread never awaits SSH work. Core and UI exchange messages; the UI applies updates via Slint's event-loop handoff.

**UI.** Every colour, size, spacing and motion value comes from the `Theme` global. Every user-visible string uses `@tr()`. Motion follows restraint: terminal output, typing and keyboard-driven actions stay still; only occasional surfaces (sheets, host editor, toasts, transfer progress) animate, using named motion tokens. Reduced-motion and reduced-transparency settings are always honoured.

**MCP and AI access.** Off by default. Every tool call passes through `Permissions` (scope → tool → mode, command and path rules, expiry, kill switch) and is written to `Audit`. Policy can only tighten, never loosen.

**Policy.** Managed enterprise policy outranks user settings (machine-managed → user-managed → user → recommended → default; a recommended value is only where a setting starts, ADR 0063). Invalid policy values are ignored and logged, never fatal.

**Performance.** Startup never waits on the network. Budgets are in ADR 0004 #1.

## Pointers

- Architecture and every decision → `docs/adr/`
- UI/UX review standard → `docs/design-principles.md`
- Policy schema and generators → `policy/` and ADRs 0004, 0005, 0006, 0020
- Vault cryptography, user binding and PIN → ADR 0020
- Changes to the founding ADRs (AI access, renderer, unsafe code, updates) → ADR 0021
