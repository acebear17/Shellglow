<!-- SPDX-License-Identifier: GPL-3.0-only -->
# Engineering standards

What a change to Shellglow has to be before it is called done, for coding agents and people alike. [`AGENTS.md`](../../AGENTS.md) holds the short rules every agent reads first, and wins where the two disagree. This page holds the lists and the reasons. It repeats nothing that has a home already: decisions are in [`docs/adr/`](../adr/table-of-contents.md), the test suites in [`docs/testing.md`](../testing.md), the CI checks in [`ci.md`](ci.md), setup and commit rules in [`CONTRIBUTING.md`](../../CONTRIBUTING.md).

Read what your change needs:

| Change | Sections |
|---|---|
| A feature people use, or a change to one | 1, 2, 3, 4, and those of 5–10 it touches |
| A fix | 2, 3, and 4 when it is about what the window does |
| Something that keeps or restores state, or finishes in the background | 5 |
| A new module, service, store or dependency | 6 |
| Secrets, the vault, policy, AI, MCP, scripts | 7 |
| The window | 8, 9 |
| Speed, memory, or a system-specific part | 10 |
| Documentation alone | 2, 9 |
| Every change, at the end | 11, 12 |

## 1. Whole features

Tests passed and CI was green while whole features sat in core and in demo programs with no way to reach them from the window. So a feature for people is judged from the shipped program, `shellglow`, not from the crate that implements it.

For a new feature or a real change to one, go through this list. Do each line that applies, and say in the pull request which ones don't and why.

| Layer | The question |
|---|---|
| Core | Is the behaviour in `shellglow-core` (or the crate that owns it), tested through its interface? |
| Wiring | Does the shipped program construct it and pass it what it needs, or only a test or a demo? |
| Way in | Can a person find and start it in the shipped window: a menu, the command palette, a shortcut, the command line where that fits? |
| Real provider | Does it run against the real thing (a server, a password manager, the system), not only a fake or a recorded one? |
| Settings | Is there a setting where people expect one, and does every part of the feature obey it? |
| Kept | Does what should survive a restart survive it, and does an older profile still open? |
| Policy | Does each setting have a key in `policy/schema.toml`, and does a managed value lock it everywhere? |
| Consent | Does it ask where Shellglow asks (AI rules, host keys, certificates, files from servers), on every way in? |
| Errors | Does each failure reach the person in plain words, in their language, with what to do next? |
| Cancel | Can it be stopped, and is what it started cleaned up? |
| Recovery | What happens after a lost connection, a crash or a full disk, and when the app closes in the middle? |
| Life of the app | Start, lock, sleep, the tray, a second start (ADR 0057), update, quit with unsaved work |
| Keyboard and access | Reachable and usable from the keyboard, focus goes back where it was, controls have accessible names |
| Words | `@tr()`, and translated in every language |
| Documents | The manual, and `README.md`, `PRIVACY.md`, `ROADMAP.md` and the policy reference where they speak of it |
| Tests | Automated, at the level that would have caught it being absent or broken |
| Seen running | Run in the shipped app (section 4) |
| Packages | Does a new program, file or library reach every installer and package (`packaging/`, `packages.yml`)? |

None of these is a finished feature for people: a backend with no way in; a demo (`shellglow-editor-demo`, a `--screenshot` page); a fake provider; a control that is disabled, or shows and does nothing; code that compiles and passes its unit tests.

What may stop short, when the pull request says so in its first lines: an internal library, a development tool, a foundation scoped as one, an integration deferred on purpose, a service without a window, something for the command line only. Such work is never described as available to people, and what is left goes in `ROADMAP.md` or an issue.

## 2. Definition of done

Do what the change needs, and no more. Whatever isn't done, though it applies, is said in the pull request.

| Kind | Needs |
|---|---|
| **Documentation alone** | Links, paths and commands checked against the repository: `python3 scripts/quality/docs.py`, and the commands tried. What it says is true of the shipped app. No build. |
| **A fix** | A test that fails without it, where practical. The code checks below. The original steps tried again in the app when the defect was in the window. |
| **A refactor** | Behaviour unchanged, shown by tests that existed before and weren't changed to fit. The code checks. No change slipped in. |
| **An internal library or foundation** | The code checks, tests through its interface, and a plain statement that nothing reaches people yet. |
| **A feature for people** | Section 1, the code checks, and a run in the shipped app. |
| **The window** | As a feature, plus section 8: both themes, the keyboard, a narrow window, the longest translation. A picture in the pull request. |
| **Security-sensitive** | The ADRs and `docs/threat-model.md` read first. A test for the refusal as well as for the permission. Every way in checked (section 7). Nothing secret in logs, fixtures or the pull request. |
| **Speed or memory** | Measured before and after on one machine with the existing budgets (section 10). The numbers in the pull request. |
| **Build, packaging, CI** | The affected package built, or the workflow run. For a release change, the trial release in `CONTRIBUTING.md` (the maintainer starts it). `bash scripts/quality/lint.sh` for workflows and scripts. |

**The code checks**, the same commands CI runs:

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
cargo run -p shellglow-policy --bin shellglow-policy-gen -- --check
cargo test --release -p shellglow-core --test budgets      # when speed or memory can change
python3 scripts/quality/architecture.py                    # when a Cargo.toml or a crate boundary changes
python3 scripts/quality/translations.py                    # when words change (needs gettext)
python3 scripts/quality/docs.py                            # when a document, or the name of something one points to, changes
```

Run the focused suites of [`docs/testing.md`](../testing.md) while working and the whole set before the pull request. Some checks run only in CI: the other systems (`windows`, `arch`, `debian`, `fedora`), `openssh` against a real server, `binding` with the real keyring, the performance comparison with `main`. Wait for them; a local pass on one system doesn't stand for them.

Done also means, where it applies: the issue's acceptance criteria are met; real dependencies are connected; settings and policy are obeyed; what is kept was read back after a restart; the other supported systems were thought about; nothing is left running or open; and what remains is written down.

## 3. Tests and checks

| Kind | What exists | Where |
|---|---|---|
| Unit | Next to the code | `cargo test --workspace` |
| Integration | Through a crate's interface, with a real SQLite file, a controlled clock, paired terminals | `crates/*/tests/` |
| Providers and protocols | Recorded SSH and SFTP sessions and terminal fixtures; a real OpenSSH server in CI; the real keyring in CI | `tests/fixtures/`, `tests/openssh/`, `tests/linux-binding/` |
| Kept data | A frozen profile of an earlier release that must still open | `tests/fixtures/profile-v0.2.0.sql`, `--test profile_compat` |
| The window's parts | Slint's test backend on real components; terminal pixels | the `shellglow` binary's tests, `--test visual` |
| Budgets | Start, keystroke, scrolling, memory | `benches/README.md` |
| Systems | Windows and three Linux families on each pull request; ARM and macOS as `ci.md` says | CI |
| Packages | Each package built, installed and started; the last release upgraded | `packages.yml`, `scheduled.yml` |
| Stability, properties, mutants | Nightly and weekly | `scheduled.yml` |

No suite drives the shipped window through a whole workflow. That gap is why section 4 asks for a run by hand, and why a feature's tests should include one at the level where its wiring is exercised, not only its core.

Rules:

- A fixed defect gets a test that reproduces it, where technically practical. If it isn't, say why in the pull request.
- A test shows what should happen, through an interface, not how the code happens to be written.
- Tests give the same result every time. For time, use the injected clock; for order, a channel or a barrier, never a sleep that hopes.
- No test needs the internet or a service it doesn't start itself.
- Data is made up and thrown away: temporary folders, `VaultPlace::pretend`, invented hosts and names. Never a real password, key, host name or vault, in a test, a fixture or a log.
- A test isn't weakened, ignored or deleted to let a change through. An expected value changes only when the behaviour was meant to change, and the pull request says so.
- A failure that was there before is reported (an issue, or the entry `docs/testing.md` describes under *Deferred cases*), never passed over.
- Coverage is a hint about lines no test ran. It doesn't show that behaviour is tested.

## 4. Running the shipped app

### The words for evidence

Use the weakest word that is true, in pull requests, issues and reports.

| Word | Means |
|---|---|
| Source inspected | Read, not run |
| Compiles | Built; nothing run |
| Unit tested | Tests of the part pass |
| Integration tested | Tests through a crate's interface, or against a real or recorded provider, pass |
| Run in the shipped app | You started `shellglow` and did the thing. Say the system, its architecture, and debug or release |
| Not verified | It applies and wasn't checked |
| Blocked by … | It couldn't be checked, and why (no such system, no account, no display) |

What one piece of evidence doesn't show: a run on Linux says nothing about Windows, nor one desktop about another, nor x64 about ARM. SSH working says nothing about SFTP, RDP, VNC or a cloud store. A fake or recorded provider says nothing about the live one. A demo program says nothing about the shipped one.

### What to try

For a feature in the window, as far as each applies: finding it; the ordinary case; wrong input; a failure (no network, refused sign-in, no permission); stopping it halfway; closing and reopening the app; a locked setting from policy; the real provider; and that nothing is left behind (processes, temporary files, connections).

### Keeping it apart from the maintainer's own Shellglow

The maintainer runs Shellglow on the machine agents work on. Three facts make a careless test dangerous:

- **The vault doesn't follow the profile.** `--profile` and `SHELLGLOW_PROFILE` move the data folder. The vault is always the account's: `%APPDATA%\Shellglow` on Windows, `~/Library/Application Support/Shellglow` on macOS, `~/.local/share/shellglow` on Linux (ADR 0020). A test with a new profile still sees the real vault.
- **A second start hands over.** A release build started while another runs passes its request to that one and ends (ADR 0057). A test would be driving the maintainer's window. A debug build has a lock of its own.
- **The claims folder is the account's too**, so two instances of one account are never fully apart.

Before starting an instance:

1. Check whether Shellglow is running, and which build you are about to start.
2. Use a new, empty temporary folder as the profile, and delete it afterwards.
3. Use a debug build, or stop and ask if only a release build will do while another is running.
4. For anything that creates, unlocks, changes or resets a vault, a PIN or a recovery code: another account, a container or a virtual machine. Not the maintainer's account.
5. Use servers you start yourself (a local `sshd` as in `tests/openssh/`, a container), with made-up users and secrets.
6. On Linux without a screen, `xvfb-run -a` gives a display, as CI does.

`--screenshot` and `--startup-probe` use made-up hosts and a pretend vault, and aren't the application for ADR 0057. They show that a page draws, not that a workflow works.

If the app can't be run safely, write *not verified* or *blocked by*, and leave the check to the maintainer.

## 5. State and what is kept

- **Stable ids.** A host, group, tab, pane, document, transfer or workspace is named by its id. A row number or position is where it is drawn now, and is wrong after a sort, a filter, a move or a delete.
- **Work that finishes later** carries the id it was started for and, where the target can change, what it looked like then. When it finishes it checks before it writes: is the target still there, still the same, still wanted?
- **Write what you own.** Save the field that changed, not a whole record read earlier. A deleted thing isn't written back.
- **Replace files in one step**, through `shellglow-osbind` (ADR 0060). The transfer queue is the one durable queue (ADR 0050).
- **Formats grow compatibly.** A profile from the last release opens. A change to a format needs a new frozen fixture and a migration test (`docs/testing.md`), and a storage format is an architectural decision.
- **Closing.** Unsaved work asks first. What is interrupted is either finished, undone, or found and offered again at the next start.
- **Everything started is owned**: a task, a connection, a temporary file, a child process has one owner that ends it on cancel, error and quit.

For each background operation, ask whether it could:

- overwrite a setting the person changed after it started;
- update or bring back a host that was deleted;
- deliver its result to another workspace, tab or document than the one that asked;
- finish against a destination that has since changed;
- mark as saved something edited after the save began.

If it could, it needs the check, and a test that makes the two things happen in that order.

## 6. Architecture

The crates and their borders are in `AGENTS.md`; the decisions in the ADRs. In short: core owns behaviour and state; the window and the MCP server adapt it and hold none; providers sit behind injected seams; policy is read by `shellglow-policy` alone; what needs the system sits in `shellglow-osbind`; the editor crates know nothing of where documents come from. `scripts/quality/architecture.py` checks the borders from `cargo metadata`; how to add a rule is in [`ci.md`](ci.md).

Look before you add. Don't make:

- a second service, state store, transfer queue, policy reader or provider beside the one that exists;
- the same rule in two places, or behaviour written in Slint;
- global mutable state where a value can be passed;
- a dependency for what the workspace can already do;
- a system-specific assumption in shared code;
- an abstraction for a need that hasn't arrived, or a refactor the task didn't ask for;
- an error that is dropped without a trace.

Write an ADR for what `AGENTS.md` lists under *Ground truth*. Don't write one for how a function is built, a fix, or a choice an ADR already made. An accepted ADR is changed by a new ADR that names it, never by code that quietly does otherwise. If the code and an ADR disagree, say so; don't pick one in silence.

## 7. Security and privacy

The promises are in [`SECURITY.md`](../../SECURITY.md) and [`PRIVACY.md`](../../PRIVACY.md), what is protected from whom in [`docs/threat-model.md`](../threat-model.md), where data goes in [`docs/privacy/data-flows.md`](../privacy/data-flows.md). The rules for secrets, policy and AI access are in `AGENTS.md`.

- **One gate, every way in.** A permission, an approval or a policy that holds in the window holds the same from the command palette, the command line (and a second start's handed-over request), AI Assist, MCP, scripts, scheduled and background work, reconnecting, and a restored workspace. Use the central control (`Permissions`, the policy reader, the registry of secret providers); don't write a second check beside it. Test one way in that should be refused.
- **Secrets**: only references are kept; temporary files that hold one are made for the owner alone and removed; nothing secret reaches a log, an audit line, a crash report, the clipboard without the person's action, a fixture or a pull request.
- **Asking**: where Shellglow asks before acting, a new path to the same act asks too. A remembered answer never grows wider than what was asked.
- **Kept data**: a new thing Shellglow keeps or sends is in `PRIVACY.md` in the same change, with how long and how to remove it.
- **Local-first**: no feature needs our server, an account, sync or telemetry.
- **Dependencies**: `cargo deny check` must pass; a new one is a decision (ADR), with a licence on the allowlist and a source `deny.toml` accepts.

**Found something that looks like a vulnerability?** Stop, and tell the maintainer privately. It goes in a private advisory in the Security tab, as `SECURITY.md` and [`handling-reports.md`](../security/handling-reports.md) describe. Don't name it in an issue, a pull request, a commit message, a review comment or a test name. Don't make up scanner results or alerts for it. A defect with no security effect is an ordinary issue.

## 8. The window

The standard is [`docs/design-principles.md`](../design-principles.md) and its review checklist. Shellglow has one look; a feature joins it and doesn't bring its own.

- Values come from the `Theme` global: colours, sizes, spacing, type, motion. Icons from the set in use. Shared components before new ones; how a tab or pane that isn't a terminal is built is in [`workspace-content.md`](workspace-content.md).
- The same thing has the same name everywhere, as the manual calls it.
- Check: light and dark; a high-density screen (`--dpi`); a narrow window; the longest translation; keyboard only; focus back where it was after a dialog closes; an accessible name on each control.
- Every state is designed: loading, empty, failed, and disabled with the reason said (a setting locked by the organisation says so).
- Long work shows progress and can be stopped. Nothing on the UI thread waits for the network or a disk.
- A message says what happened and what to do, in plain words. Not a Rust error, a path into the source or a code alone. Success is said only once it is true.
- A dialog only where a choice is needed or something can't be undone.

Don't ship: a feature nobody can reach; a control that never becomes usable; a redesign of what the task didn't touch.

## 9. Translations, generated files and documents

**Languages:** English, European Portuguese (`pt_PT`), German (`de`), French (`fr`). A test fails while one lacks a word. Adding a language: `CONTRIBUTING.md`.

| What | Source you edit | Made or checked by |
|---|---|---|
| The window's words | `@tr()` in `crates/shellglow-ui/ui/*.slint` | `slint-tr-extractor` writes `i18n/shellglow-ui.pot` (the `i18n` job in `ci.yml` has the exact command and version); translate in `i18n/<language>/LC_MESSAGES/shellglow-ui.po` |
| The editor's words | `crates/shellglow-editor-ui/ui/*.slint` | the same, into `crates/shellglow-editor-ui/i18n/` (the command is at the top of its `tests/i18n.rs`) |
| Placeholders and plurals | the `.po` files | `python3 scripts/quality/translations.py`, and `--test i18n` |
| The manual | `crates/shellglow-ui/help/<language>/`, format in `help/FORMAT.txt` | every language, keeping each `{#id}` |
| Policy: ADMX, ADML, JSON schema, `docs/policy-reference.md` | `policy/schema.toml` | `cargo run -p shellglow-policy --bin shellglow-policy-gen`; `-- --check` in CI |

Edit the source, run the generator, commit both. Never edit a generated file by hand. Words include labels, messages, errors, tooltips, accessible names and the settings' names. Keep placeholders as they are in the English.

**Documents change with the app, in the same pull request**: the manual, `README.md`, `PRIVACY.md`, `ROADMAP.md` (take the item out, or say what is left), the policy reference, the ADR's status when the maintainer accepts it. A document never says that something is available when it can't be reached in the shipped app, describes a demo as a feature, names a system that isn't supported, shows a control that doesn't exist, promises recovery or privacy that isn't there, or says something was verified when it wasn't.

Write for the reader the document has: the manual for people who use Shellglow, `docs/` for people who build it. Don't add a report of what you did as a file; that belongs in the pull request.

## 10. Performance and platforms

**Performance.** The budgets and how to measure are in ADR 0004 #1, ADR 0008 #4 and [`benches/README.md`](../../benches/README.md); transfers in [`docs/transfer/benchmarks.md`](../transfer/benchmarks.md); the editor in [`docs/editor/performance.md`](../editor/performance.md). Measure when a change touches starting, an idle app, memory for each tab, terminal output, drawing, file lists, transfers, large documents, long sessions or many things at once.

- Compare on one machine, idle, with a release build, before and after. Numbers from two machines, or from a build with coverage or debugging on, aren't comparable, and CI's comparison is the one that counts.
- A budget isn't loosened, and a difference isn't added to `budget_gate.rs`, without a reason the maintainer accepted.
- A regression that can be reproduced is reported with its numbers, not hidden behind a retry.
- "Faster" and "smaller" are written only with a measurement.
- Every cache, queue, log and background task has a limit and an end.

**Platforms**, from what the repository builds and tests today:

| System | State |
|---|---|
| Windows x64; Linux x86_64 (Debian/Ubuntu, Fedora/RHEL, Arch) | Supported. Built and tested on every pull request, packaged in every release |
| Linux ARM64 | Supported. Built, tested and packaged by `packages.yml` (releases and each week), tested each night; not on every pull request |
| Windows ARM64 | Supported. Built, packaged, installed and started by `packages.yml`; not on every pull request |
| Linux desktops | Windows open through X11 where a desktop offers both X11 and Wayland (ADR 0017) |
| macOS 13 or later (Apple silicon, Intel) | Supported, with the gaps ADR 0067 lists (no imported scripts, no tools that read system details). Tested on pull requests by `ci.yml` without blocking (`macos … (not required)`); a disk image built and checked by `macos.yml`, installed and started on macOS 15 and 26, in every release |

Words for a system: *supported* (released and tested), *builds* (compiles there), *tested* (its tests run there), *experimental* (offered, with known gaps), *planned* (not there). Use the one that is true, here and in every document. When a system's state changes, change this table and `README.md` in the pull request that changes it; nothing else on this page depends on which systems are supported.

What differs between systems stays behind an adapter (`shellglow-osbind`, or the platform module beside the code): how paths and file names behave, permissions and owners, starting and ending processes, the keychain and the vault's binding, windows and the tray, shortcuts, packages, starting other programs. Shared code doesn't assume a separator, a case rule, a shell or a home folder. A feature a system can't offer isn't shown there as if it could.

## 11. The report at the end

When the work stops, finished or not, say what is true. For a small change a few lines are enough; leave out what doesn't apply.

```
Workspace and branch:
Base commit → final commit:
Pull request:
Issues: closed / referenced, and what is left of each
What changed:
Tests added:
Checks run (and their result):
Run in the shipped app: what, on which system and build
Not verified, and why:
Limits on other systems:
Risks and blockers:
Ready to merge: yes / no, and what it waits for
```

Never: say tests passed that weren't run; call a demo a working integration; claim another system without having run there; say every issue is resolved while a criterion is open; leave out a skipped check or a red CI job; describe what is planned as done.

## 12. Issues and review

A confirmed ordinary defect outside your task is a GitHub issue, when the maintainer has said you may file: search for a duplicate first; use the template in `.github/ISSUE_TEMPLATE/`; give the steps, what should happen and what does, the version and the system; say whether you saw it run or read it in the source; use the labels that exist. One defect, one issue. No guesses, and no Markdown file of findings in the repository in place of issues. Without permission to file, list them in your report.

In a pull request, `Closes #n` when every acceptance criterion is met, `Refs #n` when part is done or it is only related. Closing issues by hand and merging need the maintainer's word.

**CodeRabbit chat.** Each person has 50 chat messages per hour across all repositories owned by `acebear17`. The full allowance resets at the end of each fixed hour, starting with the first message. A burst can pause chat in this repository for about a minute. See [CodeRabbit chat rate limits](https://docs.coderabbit.ai/guide/chat#chat-rate-limits).

- Push fixes together and let CodeRabbit recheck them. Skip per-thread acknowledgements. Replies in CodeRabbit threads count by default even without a mention.
- Group remaining questions in one PR comment with `@coderabbitai` and links to the relevant threads. Omit the mention from status updates. Commands and CodeRabbit checkbox actions also count.
- Space out follow-ups. If rate-limited, continue other work and wait for the interval CodeRabbit specifies before resending any still-needed message. CodeRabbit does not queue rejected messages.
