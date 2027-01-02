# What CI checks

This page is for whoever changes a workflow or has to read a failed one. `CONTRIBUTING.md` lists what to run before sending a change.

| Workflow | Runs | Does |
|---|---|---|
| `ci.yml` | each pull request, each merge to `main`, by hand | everything a change must pass |
| `scheduled.yml` | each night, each Saturday, more on every other Saturday, by hand | what takes too long or varies too much for a pull request |
| `packages.yml` | called by the two beside it | builds, installs and starts every package, and compares the `THIRD-PARTY-NOTICES.txt` in the .deb, the .rpm, the AppImage and the Flatpak with the repository's. The installed Flatpak is then tried through the program itself, started with `--exec` or a script file and a new data folder each time (`packaging/flatpak/check.sh`): a tab opens the account's own shell on the computer, with a terminal; under a policy of root's that turns local shells off the command leaves no trace, and under the same file owned by the account the shell opens; a script file is run by bash on the computer; and a `sleep` started in a tab is gone within 10 seconds of the app, counted on the kernel's clock from the last look that found the app's start running, also one that ignores its terminal's hang-up. Either policy try counts only when the file is still the check's at its end, with its owner, permissions and bytes as the check left them. It shows that much: the refusal by a file that isn't written, the ending by those two processes. A bundle that fails isn't uploaded. No pull request runs this: `quality` only reads the script (ShellCheck) |
| `macos.yml` | called by `packages.yml`; a pull request that changes `packaging/macos/`, `.cargo/config.toml`, `Cargo.toml`, `Cargo.lock`, the logo, `LICENSE`, `THIRD-PARTY-NOTICES.txt`, the font licence, the bindings that answer macOS's quit requests (`crates/shellglow-osbind/src/macos_app.rs`) or this workflow; by hand | builds the Mac app on Apple silicon and Intel, makes and checks a disk image of each, and checks each again on the newest macOS |
| `windows.yml` | called by `packages.yml`; a pull request that changes `packaging/windows/` or this workflow; by hand | builds the Windows installer and portable zip on x64 and ARM64, then installs, upgrades, repairs and removes them in both scopes, from 0.3.1's installers too (ADR 0034) |
| `release.yml` | a release tag; by hand as a trial | runs `cargo deny check` (`dependencies`) and builds nothing until it passes; calls `packages.yml`, gathers the bills of materials into one archive, checks that the release holds exactly its files, then signs and publishes |
| `winget.yml` | four times a day once `WINGET_SUBMIT` is `true`; by hand, as a dry run unless told to send; a pull request that changes the winget manifests, the installer's source or this workflow | sends a published release to winget's catalog, after winget itself installed, updated and removed it on x64 and ARM64: [winget.md](winget.md). On a pull request, the same with an installer built around made-up programs |
| `ci-images.yml` | each Monday, and when its recipe changes | the Linux images the tests run in |
| `scorecard.yml` | each merge to `main`, each Tuesday, when a branch rule changes, by hand | OpenSSF Scorecard: its findings go to the Security tab's code scanning (category `scorecard`), its score to scorecard.dev. Only reports |
| `aur.yml` | every three hours once it is turned on, by hand, a pull request that changes it | builds the two packages of the Arch User Repository from the newest stable release and, once that is allowed too and approved, publishes what is missing there: [the AUR packages](aur.md) |

## What a failure means

**Blocking**: a rule the project has already decided. A failure has to be fixed before merging. The checks in bold are the ones the merge rules require by name, so don't rename them.

| Check | Fails when | Run it here |
|---|---|---|
| **`windows`**, **`arch`**, **`debian`**, **`fedora`** | formatting, Clippy, unsafe code, generated policy files or a test | the commands in `CONTRIBUTING.md` |
| **`deny`** | a licence, advisory or source `deny.toml` refuses, or a change to the dependency paths covered by the temporary Secret Service exceptions. `dependencies` in `release.yml` runs both checks before anything is built | `cargo deny --all-features check` and `python3 scripts/quality/secret_service.py` |
| **`i18n`** | the template is out of date, a file can't be read, or a placeholder or plural differs | `python3 scripts/quality/translations.py` (needs gettext) |
| **`openssh`** | a recorded session no longer matches a real server, or Change Directory Here fails in a terminal there | in CI only |
| **`commits`** | a missing sign-off or a title that isn't a Conventional Commit | `git commit -s` |
| **`binding`** | the vault's binding with the real systemd-creds or keyring | `sh tests/linux-binding/run.sh <program>` |
| `… performance` | a budget of ADR 0004 #1: more than 5 % worse than the commit it starts from, or a start of 300 ms | see `benches/README.md` |
| `trial x64`, `trial arm64` (`winget.yml`) | the winget manifests don't validate, or winget with them installs, updates or removes Shellglow wrongly in some scope, or doesn't bring Microsoft's C++ runtime when they name it | in CI only: `packaging/winget/check.ps1` installs and removes Shellglow, and takes the runtime away |
| `macos … (not required)` | never stops a merge. It shows whether the build and the tests pass on Apple silicon and Intel Macs. Before tagging a release, the Apple silicon (`arm64`) job on `main` must have finished green; if no runner was free, start it again | in CI only |
| `build …`, `check … on macos-26…` (`macos.yml`) | the app, its disk image, signature, Info.plist, icon, `THIRD-PARTY-NOTICES.txt`, architecture, oldest macOS, libraries, or a start and an orderly quit through Launch Services; or the keychain binding on a keychain made for the run | `packaging/macos/` on a Mac: `bundle.sh`, `dmg.sh`, then `check.sh`; the keychain binding: `SHELLGLOW_TEST_BINDING=macos-keychain cargo test -p shellglow-osbind --lib -- macos::tests`, in an account or virtual Mac made for it, as `macos.yml` does |
| `build x64`, `build arm64` (`windows.yml`) | the installer doesn't build, fails Windows Installer's checks (ICE), or installs, upgrades, repairs, removes or shows its pages wrongly in some scope, or an installed copy or the portable zip lacks the repository's `THIRD-PARTY-NOTICES.txt` | `packaging/windows/build.ps1`, then again with `-Version` set later and `-Out` elsewhere (the upgrade `check.ps1 -Next` takes), the two MSIs of 0.3.1 from that release (`-Legacy`, the folder holding both), and `check.ps1`, as the steps of `windows.yml` do, on a machine you can throw away: it installs and removes Shellglow, and makes and removes an account |
| **`quality`** | a mistake in a workflow or script, a crate boundary an ADR decided, a missing licence line, a document that points to something that isn't there, a `Cargo.lock` that doesn't match, a `THIRD-PARTY-NOTICES.txt` that isn't what the crates and `packaging/notices` give, a crate without the text of its licence or with something `packaging/notices/parts.toml` doesn't explain, or a failing test of the quality or release scripts | `bash scripts/quality/lint.sh`, `python3 scripts/quality/architecture.py`, `python3 scripts/release/notices.py` (writes the file; with `--check` it only compares), `python3 scripts/quality/docs.py`, `python3 -m unittest discover -s scripts/quality -p 'test_*.py'`, and the same with `-s scripts/release` |

**Advisory**: on a run's summary page, never as a comment, and never failing a check by what it finds: coverage (the `coverage` job), changed dependencies (`quality`), and the programs' size (`… performance`). `coverage` does fail when a test fails or the measurement is incomplete.

**Scheduled**: nobody is waiting for these, and none can stop a merge. GitHub mails whoever last changed the schedule when one fails.

| Each night (02:23 UTC), if `main` changed | |
|---|---|
| `stability` | every test five times, on Windows, Linux and Linux on ARM; fails with the name of each test that failed, and how often. Then the `extended_` and `soak_` cases of [docs/testing.md](../testing.md) once |
| `properties` | the editor's property tests with 20,000 cases |
| `performance` | `main` against the last release on one machine; only reports |
| `advisories` | RustSec and published GitHub advisories, every night and every week even when the code is unchanged |

Run `cargo deny check advisories` for the whole dependency graph. Then run
`python3 scripts/quality/secret_service.py`: it fails when the temporary exceptions for the Linux
keyring's D-Bus crates have ended, were widened in `deny.toml`, or `Cargo.lock` has another version of
those crates or another way to them.

With GitHub CLI signed in, run `python3 scripts/quality/advisories.py` to check the upstream GitHub
repositories of direct dependencies, including build, test and platform-specific crates. The script uses the versions
in the lockfile. A matching version or failed query fails the scheduled check. A warning asks
for manual review when an upstream range is ambiguous or a crate has no GitHub repository.
One version-specific warning covers [GHSA-hx59-ghm8-pvc8](https://github.com/RustCrypto/formats/security/advisories/GHSA-hx59-ghm8-pvc8).
The affected CRL builder is absent from `x509-cert` 0.2.5. Shellglow uses the certificate decoder for RDP.
Check the affected feature and call sites before updating a pin. All three checks leave dependencies unchanged.

Run `python3 scripts/quality/stability.py 5` locally. Set `STABILITY_LOG_DIR` to an empty directory to keep the combined Cargo output from each failed round. On Actions, download `stability-<os>` within 14 days. The table counts rounds with each failure. An incomplete round (no tests detected or Cargo failed without a named failure) fails the job separately. Ignored tests do not count as executed.

| Each Saturday (03:41 UTC) | |
|---|---|
| `packages` | every package as a release makes it, on Intel/AMD and ARM; not signed, not published |
| `upgrade-windows`, `upgrade-linux` | the last release, then this build over it, then removed: the person's data must survive. On Linux: Debian, Fedora, openSUSE Tumbleweed and openSUSE Leap, each in a container (`scripts/quality/upgrade.sh`). On openSUSE the `.rpm` goes in with the options Shellglow gives `zypper` when it updates itself |
| `sizes` | each package against the last release; only reports |
| `mutants` | changes to the code no test noticed; only reports |
| `hygiene` | unused, duplicate and outdated dependencies, the largest parts of the program, the time CI took; only reports. Fails when the desktop entry or the metadata is wrong |

| Every other Saturday (26 December 2026 is one) | |
|---|---|
| `trends` | where the code grows and gets harder to change, and coverage, against two weeks before; only reports. See [Trends](#trends) |

**By hand**: *scheduled* with `nightly`, `weekly`, `trends` or `full`, or with more `rounds` for a soak test (20 rounds take about two hours; a job may run for six at most). *release* by hand is the trial of a release described in `CONTRIBUTING.md`.

## Coverage

`cargo llvm-cov` runs every test once more, on Linux only, so code for Windows counts as not run. Each merge to `main` leaves its measurement as the artifact `coverage-baseline` for 90 days. A pull request is compared with the nearest commit of `main` it starts from, and shows which of its changed lines no test ran.

These are told apart: **no baseline** (said, nothing compared), **another compiler or machine** (said, nothing compared), **a broken or incomplete measurement** (the job fails) and **a drop** (a warning for now).

`scripts/quality/coverage.toml` holds the parts, the long-term targets and the drops allowed. To enforce them, set `enforce = true` once a week or more of runs on `main` differ by less than those drops. Never leave out a file to make a number better.

## Trends

`python3 scripts/quality/trends.py` compares the last commit with the one two weeks before: the size of each crate and its public items, crates that now need another, new dependencies, `unsafe`, lints switched off, tests left out, and the files that grew or changed most. `--days 30` looks further back, `--at v0.3.1` from another commit.

- **The baseline is the history.** Both commits are counted the same way, on the spot, so there is no file to update and old debt never counts as new. Coverage is compared with what `main` kept. A history or an artifact that doesn't reach back far enough is said, and nothing is compared.
- **A number that grew isn't a fault.** Look first at a crate that needs another nobody decided on, at more `unsafe`, and at a file that is in all three lists: growing, changed often, many branches. `git log --stat --since='2 weeks ago' -- <file>` shows what did it. What needs work becomes an issue; the run opens none.
- **Counts come from the text**, not from the compiler: good for comparing two commits, not for judging one function.
- It fails only when it can't measure (exit 2). What should fail a pull request is a rule: see below.

## Dependencies that are behind

`python3 scripts/quality/dependencies.py --outdated` lists the crates we name that have a newer version: those `cargo update` would take, and those our `Cargo.toml` holds back. It changes nothing. Upgrading is a pull request of its own, with the release notes read; a new dependency needs an ADR.

## What the documentation points to

`python3 scripts/quality/docs.py` checks what can be decided by looking: links and their headings, paths named in documents and scripts, the crates and tests in `cargo` commands, ADR numbers and the index in `docs/adr/`, that each workflow is on this page and each crate in `AGENTS.md` and `CONTRIBUTING.md`, and that `packaging/macos/` and `packaging/macos/check.sh` have the same languages as the manual (`crates/shellglow-ui/src/help.rs`). An example that isn't meant to exist goes in `ACCEPTED`, with the reason.

Whether a sentence is still true needs a reader. A pull request that changes what the app does changes the pages about it, and the reviewer looks for that. Links to other sites aren't tried: a site that is down shouldn't stop a merge.

## Adding a check

- Look for the script that already reads the same thing, and extend it.
- **A rule** is something an ADR or `AGENTS.md` already says: write the decision first. It runs in `quality` and fails. Boundaries between crates, and which crate may use a library, are in `scripts/quality/architecture.py`, read from `cargo metadata`. Something old that breaks a new rule goes in `ACCEPTED` with its issue; then only new breaks fail. Crates that need each other in a circle through their tests only give a warning, as Cargo allows it.
- **Everything else is advice**: it goes in the summary of the job with its rhythm in `scheduled.yml`, and fails only when it can't measure.
- The scripts are Bash, or Python without packages, and run the same on your machine. A new one ends with 1 for something found and 2 for something that couldn't be measured, and has a test in `scripts/quality/` that shows it failing.

## Keeping it safe and small

- A pull request's code never runs with a secret or a token that can write. So `pull_request_target` and `workflow_run` aren't used, and the lint refuses them.
- The token for winget-pkgs is a secret of the `winget` environment. Only the `submit` job of `winget.yml` names it, and a maintainer approves that job.
- The release key is a secret of the `release` environment. Only `release.yml` names it, in jobs a maintainer approves.
- The AUR's key is a secret of the `aur` environment. Only the job `publish` of `aur.yml` names it, on `main` and after a maintainer's approval, and it runs nothing that was built.
- Actions are pinned to a commit. Programs fetched by hand are checked against a SHA-256 beside their address.
- GitHub keeps 10 GB of caches. The tests' and budgets' caches take about 7.8 GB of it and the two macOS caches most of the rest. New jobs don't cache.
- Tests are run with `cargo test`. cargo-nextest was tried and not taken: see the end of this page.
- A change of documentation, or of workflows and `scripts/quality/` alone, builds nothing. The required checks still report, through `check-skipped`.
- Compiling the window's crate takes about 10 GB of memory, as the program and again as its tests (measured on Linux with four jobs: 9.6 GB before documents were part of the window, 10.5 GB with them). Side by side the two don't always fit in a machine's 16 GB. So every job that runs the tests builds each alone first: the program through one small test (`--test i18n`), then its own tests (`--bin shellglow`). On ARM, `rustc` also needs a larger stack (`RUST_MIN_STACK`) and at most two jobs.
- A build script must not write inside a folder Cargo watches for it (`rerun-if-changed`, which Slint also asks for the translations it is given): Cargo takes what is newer than the script's start for a change, and compiles the crate again on every command. `crates/shellglow-ui/build.rs` gives the translations it joins the time of their sources.

## Why not cargo-nextest

Measured with 0.9.152 in December 2026: all its tests passed, in 1:37 instead of 2:39 on four cores. A minute of a check that takes ten isn't worth what it costs here:

- It never runs `hostile_worker`, the test of what a script worker can do to the app: that program has no test harness, and nextest leaves it out without a word.
- It gives each test a process of its own. The locks that keep timing tests apart (`ONE` in the budgets) and the counter that gives each server test its own port then do nothing, so tests would fail now and then.

Both can be changed in the tests. Then it is worth another look.
