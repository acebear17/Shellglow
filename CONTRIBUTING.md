# Contributing to Shellglow

Thank you for helping. This page is the guide for people. Coding agents follow [`AGENTS.md`](AGENTS.md), which holds the same rules in short form. Where the two disagree, `AGENTS.md` wins. Please report the difference.

Questions, bugs and ideas go in [GitHub issues](https://github.com/acebear17/Shellglow/issues). A security problem goes in a private report instead: see [SECURITY.md](SECURITY.md). [`ROADMAP.md`](ROADMAP.md) lists what isn't built yet and what each item needs: a good place to look for something to work on.

## Get it running

You need [rustup](https://rustup.rs). `rust-toolchain.toml` pins Rust 1.99.1, and rustup installs it on first use. The code also builds on Rust 1.95 or later.

On Linux, install the libraries Slint needs first:

```sh
sudo apt install libfontconfig1-dev libxkbcommon-dev pkg-config   # Debian and Ubuntu
```

Then:

```sh
git clone https://github.com/acebear17/Shellglow && cd Shellglow
cargo run --release -p shellglow-ui      # the app (the binary is called `shellglow`)
cargo test --workspace                   # every test
```

## How the code is laid out

| Crate | Owns |
|---|---|
| `shellglow-core` | All behaviour: sessions, terminals, transfers, tunnels, the vault, secret providers, permissions and the audit record. Headless, and owns the Tokio runtime. |
| `shellglow-ui` | The Slint window. Draws what core reports and passes on what the person asks for. Holds no behaviour. |
| `shellglow-mcp` | The MCP server that AI programs connect to. Talks to the same core interface as the window. Holds no behaviour. |
| `shellglow-script` | The Lua automation engine. Reaches hosts only through core. Not started by the app yet (see `ROADMAP.md`). |
| `shellglow-policy` | The policy schema, the generators (ADMX, ADML, Linux and macOS JSON schema, docs) and the policy reader. |
| `shellglow-osbind` | OS calls that need unsafe code: binding the vault to the signed-in user, the Windows AI pipe's access list, who may open a file, replacing a file in one step, and the contained process scripts run in. The only crate allowed `unsafe`. |
| `shellglow-editor`, `shellglow-editor-ui` | The text editor, the comparison and the hex viewer: the engine, and its Slint components. `shellglow-editor-demo` shows them in a window of its own and isn't shipped. |

Other folders:

- `docs/adr/`: the decisions behind the design. Read the ones about an area before changing it. The index is [`docs/adr/table-of-contents.md`](docs/adr/table-of-contents.md).
- `docs/design-principles.md`: the standard UI and motion changes are reviewed against.
- [`docs/dev/engineering-standards.md`](docs/dev/engineering-standards.md): what a change needs before it is done, by kind of change, and how to say what was checked.
- [`docs/dev/workspace-content.md`](docs/dev/workspace-content.md): how something other than a terminal becomes a tab or a pane.
- `policy/`: the policy schema and the files generated from it.
- `i18n/`: translations (`shellglow-ui.pot`, and one `.po` per language).
- `tests/fixtures/`: recorded SSH sessions, terminal escape sequences and sample import files.
- `crates/shellglow-ui/help/`: the in-app manual, one folder per language.
- `packaging/`: the Windows installer, the winget manifest, the Arch recipe, the Linux desktop files and the macOS app and disk image.

## Rules every change follows

1. **Behaviour lives in `shellglow-core`.** The window and the MCP server only adapt it. Every feature can be tested through core, with no UI.
2. **Never crash.** `unwrap`, `expect`, unchecked indexing and `panic!` are denied by Clippy. An exception needs a comment that says why it can't fail.
3. **No unsafe code outside `shellglow-osbind`.** Each `unsafe` block there has a `// SAFETY:` comment.
4. **Secrets stay in memory.** They are never written to the database, logs, crash reports, MCP answers or any plain-text file. Hosts store references to secrets, never the secrets themselves.
5. **The window never waits.** The UI thread never awaits network work, and startup never waits on the network.
6. **Everything is themed and translatable.** Colours, sizes, spacing and motion come from the `Theme` global. Every string a person sees goes through `@tr()`.
7. **Motion is restrained.** Terminal output, typing and keyboard actions never animate. Reduced-motion settings are always honoured.
8. **Policy can only tighten.** Every setting has a policy key, and an enterprise policy outranks the person's own setting.
9. **A feature is done when a person can use it.** Code in core, a demo or a button with nothing behind it isn't a feature yet: it also needs its place in the shipped app, its settings and policy, its words in every language and its page in the manual. The list is in [the engineering standards](docs/dev/engineering-standards.md#1-whole-features).
10. **Licences.** Shellglow is GPL-3.0-only. A dependency's licence must be on the `deny.toml` allowlist. After a change to a dependency or one of its features, to the pinned Rust or to another part of the packages, run `python3 scripts/release/notices.py` and commit `THIRD-PARTY-NOTICES.txt`; when it stops, it says what `packaging/notices/parts.toml` has to explain. Every source file starts with `// SPDX-License-Identifier: GPL-3.0-only`.

## Tests

See [Running regression tests](docs/testing.md) for focused suites, fixtures, visual baselines, deferred cases and LLVM coverage reports.

Write the failing test first, through the core interface, then make it pass.

| Kind | Where | Run with |
|---|---|---|
| Unit and core tests | next to the code and in `crates/*/tests/` | `cargo test --workspace` |
| Recorded sessions and terminal fixtures | `tests/fixtures/` | `cargo test --workspace` |
| Performance budgets | `crates/shellglow-core/tests/budgets.rs` | `cargo test --release -p shellglow-core --test budgets` |
| A real OpenSSH server | `tests/openssh/` | in CI |

The performance budgets are in ADR 0004 #1. A change may not make them more than 5% worse than `main`. CI builds the pull request and the commit it starts from on one machine, measures them in turns and compares the two. A time fails only if both its best run and its median are worse, and memory if its median is; differences too small to measure are listed in `budget_gate.rs`.

## Before you send a change

A change to documentation alone needs no build: `python3 scripts/quality/docs.py` checks its links, paths and the names in its commands. For a change to code, run every check CI runs:

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test --release -p shellglow-core --test budgets
cargo deny check
cargo run -p shellglow-policy --bin shellglow-policy-gen -- --check
python3 scripts/quality/architecture.py
python3 scripts/quality/docs.py
```

Also check that:

- a new setting has a key in `policy/schema.toml`, and the generated files are regenerated with `cargo run -p shellglow-policy --bin shellglow-policy-gen` and committed;
- new words are in `i18n/shellglow-ui.pot` (CI regenerates it with `slint-tr-extractor` and fails if it differs);
- a change to what the app does is described in the manual under `crates/shellglow-ui/help/`.

To make the Mac app on a Mac, after `cargo build --locked --release`: `cargo install --locked resvg@0.49.0` once, then `sh packaging/macos/bundle.sh`, `sh packaging/macos/dmg.sh`, and `sh packaging/macos/check.sh dist/Shellglow-<version>-macos-<arch>.dmg <arch>`. `check.sh` asks Shellglow to quit by its name, so it refuses to run while another Shellglow is open. The vault belongs to the account, not to a profile, so it also refuses to run in an account that has one: run it in another account or a virtual Mac. `macos.yml` does the same in CI.

The budgets matter when a change can affect speed or memory. What each kind of change needs is in [the engineering standards](docs/dev/engineering-standards.md#2-definition-of-done).

## Translations

The window is in English, European Portuguese, German, French and Spanish. New words go into every language: a test fails while one has a word missing, and the manual falls back to English for a page a language lacks.

To add a language, say `it`:

- copy `i18n/shellglow-ui.pot` to `i18n/it/LC_MESSAGES/shellglow-ui.po` and translate every entry;
- do the same with the editor's words in `crates/shellglow-editor-ui/i18n/`, and add `it` to `LANGUAGES` in its `tests/i18n.rs`;
- copy `crates/shellglow-ui/help/en/` to `crates/shellglow-ui/help/it/` and translate it, keeping every `{#id}`;
- add `it` to `LANGUAGES` in `crates/shellglow-ui/src/help.rs` and `crates/shellglow-ui/tests/i18n.rs`, and the folder to the `chapter!` macro;
- map the setting and the system language to the folder in `language` and `folder_for` (`crates/shellglow-ui/src/ui.rs`);
- add the value and its label to `ui.language` in `policy/schema.toml`, and regenerate the policy files;
- copy `packaging/macos/en.lproj/InfoPlist.strings` to `packaging/macos/it.lproj/InfoPlist.strings`, translate it (using `-` for a region, such as `pt-PT`), and add `it` to the language list in `packaging/macos/check.sh`.

## Decisions

A new dependency, protocol, storage format, crate boundary, policy shape or security change needs an ADR. Add one to `docs/adr/` with the next free number and the status `Proposed`, list it in `docs/adr/table-of-contents.md`, and open it as its own pull request or as part of the change it explains. Small changes and fixes need no ADR. A coding agent stops after writing the ADR and waits for the maintainer, unless its task says otherwise. An accepted ADR is changed only by a new one that names it.

## Sending a change

1. Open an issue first for anything bigger than a fix, so the approach can be agreed before you write it.
2. Branch from `main`. Keep each pull request to one change. `main` is protected: nobody pushes to it directly or force-pushes it, maintainers included.
3. Write every commit message as a [Conventional Commit](https://www.conventionalcommits.org/en/v1.0.0/) (see below).
4. Sign every commit with `git commit -s`. It adds a `Signed-off-by:` line under the [Developer Certificate of Origin](https://developercertificate.org/). There is no CLA.
5. Give the pull request a Conventional Commit title too, since it becomes the commit message when the pull request is squashed. Say what changed and why, and link the issue. For a change you can see, add a screenshot. Say what you checked and how, and what you couldn't: tests passing don't show that it works in the app, or on another system.

CI refuses a pull request with a commit that isn't signed off, or whose subject or title isn't a Conventional Commit.

Then:

- Every review conversation must be resolved before the pull request can merge. Pushing new commits dismisses earlier approvals, so a changed pull request is reviewed again.
- Pull requests are **squash-merged**, the only merge method enabled, so `main` keeps a linear history with one commit per pull request. Your branch is deleted automatically after the merge.

## Releases

Releases are tagged `v` plus a [SemVer](https://semver.org/) version, such as `v0.1.0`. Only the maintainer creates release tags: annotated, from `main`, after the merge. Tags matching `v*` are protected and can't be moved or deleted. Pushing a tag starts the release workflow, which builds and publishes the installers. It refuses to build unless the tag is annotated, points at a commit on `main`, names the same version as `Cargo.toml` and `packaging/arch/PKGBUILD`, and is newer by SemVer precedence than every release already published (`scripts/check-release-version.sh`), so a version is never released twice and never goes backwards. The change that raises the version also runs `python3 scripts/release/notices.py`, because `THIRD-PARTY-NOTICES.txt` names it. A pre-release such as `v0.2.0-rc.1` is published as a pre-release, and the app's updater never offers it.

No release goes out while `cargo deny check` reports a problem. The release workflow runs the whole check again before it builds anything, so a tag on a commit merged weeks ago is judged by what is known on the day it is pushed; a trial run does the same. An advisory, licence or source that doesn't reach Shellglow is accepted in `deny.toml` with the reason it doesn't, in a pull request of its own; one that does is fixed on `main` first. `deny.toml` also refuses yanked and unmaintained crates, so these can stop a release too. The release doesn't repeat the nightly check of GitHub's advisories (`scripts/quality/advisories.py`, the `advisories` job of `scheduled.yml`): look at its last result before tagging.

Each release has, for Windows on x64 and ARM64, an installer that installs for one person or for everyone (ADR 0034) and a portable zip; for Linux on x86_64 and ARM64, a `.deb`, an `.rpm`, an AppImage and a Flatpak, plus the Arch recipe; for macOS on Apple silicon and Intel, a disk image each, signed ad hoc (ADR 0067); the Group Policy templates, the winget manifests, one archive with every platform's software bills of materials (`Shellglow-<version>-SBOM.zip`), and `SHA256SUMS` with its signature. While ADR 0034 says so, the Windows installer is there a second time under the name 0.3.1's updater looks for (`-<arch>-user.msi`).

Because a release tag can't be moved or deleted, a release that fails spends its version number. Before tagging, on the day of the tag, start the release workflow by hand on `main` (Actions, **release**, **Run workflow**): it checks the dependencies, builds and checks every file the same way, signs the list with the release key and checks the signature as the app would, and publishes nothing. The files can be downloaded from the run; check that they match the download table in `README.md` and the install pages (`docs/install/windows.md`, `docs/install/macos.md`) before tagging. A tag the dependency check stops is fixed on `main` and released under the next version; a check that failed only because it couldn't download the advisories can be run again.

After publishing, open the release page for the published tag (and, for a full release, check that the latest-release link in `README.md` reaches it) and try the download link for each file in the download table once.

`winget.yml` checks and submits full releases to winget's catalog through the `winget` environment when enabled: [docs/dev/winget.md](docs/dev/winget.md).

## Commit messages

Only [Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/) are accepted:

```
type(scope): what the change does, in the imperative

Why it was needed, if the subject doesn't say.

Signed-off-by: Your Name <you@example.com>
```

- **type** is one of:

  | Type | For |
  |---|---|
  | `feat` | a new feature |
  | `fix` | a bug fix |
  | `docs` | documentation only, including ADRs and the manual |
  | `refactor` | a code change that neither fixes a bug nor adds a feature |
  | `perf` | a change that makes something faster or smaller |
  | `test` | adding or correcting tests |
  | `build` | the build, dependencies or packaging |
  | `ci` | the CI workflows |
  | `style` | formatting only |
  | `revert` | undoing an earlier commit |
  | `chore` | anything else that doesn't touch the app's behaviour |

- **scope** is optional, in lowercase: usually the crate without its prefix (`core`, `ui`, `mcp`, `policy`, `osbind`) or an area (`vault`, `terminal`, `ssh`, `i18n`, `adr`).
- A breaking change adds `!` before the colon (`feat(policy)!: rename the AI access keys`) or a `BREAKING CHANGE:` footer.

Examples:

```
feat(terminal): find text in the scrollback
fix(vault): keep the PIN after the master password changes
docs(adr): add ADR 0034 on serial ports
```

## Licence

By contributing you agree that your work is licensed under the GPL-3.0-only, the same as the rest of Shellglow.
