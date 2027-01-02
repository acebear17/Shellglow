<!-- SPDX-License-Identifier: GPL-3.0-only -->
# Running regression tests

Run from the workspace root with the pinned Rust toolchain. Use a separate target directory per checkout. On Windows, make Git for Windows' `usr/bin` available on the test process PATH. Some existing tests invoke a POSIX shell and need its utilities.

| Suite | Command | Scope |
|---|---|---|
| Fast | `cargo test --workspace --test policy --test screen --test session_lifecycle` | Schema, simulated desktop and paired terminal links |
| Integration | `cargo test --workspace --test profile_compat --test openssh_config --test editing --test scheduler` | Local SQLite, configuration refresh, Unicode editing and controlled scheduler clock |
| Core workflows | `cargo test -p shellglow-core --lib -- shared_vault_reference restored_partial_waits flushed_progress_above` | Disposable vault, queue restart under changed policy and database write failure |
| Visual | `cargo test --workspace --test visual --bin shellglow -- visual_` | Terminal RGB rows and Slint discard prompt |
| Extended | `cargo test -p shellglow-core --test profile_compat -- --ignored extended_` | Import, delete, undo and reopen 5,000 hosts |
| Soak | `cargo test -p shellglow-core --test session_lifecycle -- --ignored soak_` | 1,000 pairs of terminal connections with one saturated channel |
| Required | `cargo test --workspace` | Includes all the new ordinary cases and doctests, skips expensive and deferred cases |

Use the specific filters above. Running every ignored case also selects maintainer-only benchmarks and known failures. To repeat the integration cases in separate processes, use `cargo nextest run --workspace --test profile_compat --stress-count 5`. Keep Cargo's doctest run. For timing and memory measurements follow [the budget instructions](../benches/README.md) on an idle machine without instrumentation.

## Maintaining the fixtures

The [v0.2.0 SQL fixture](../tests/fixtures/profile-v0.2.0.sql) is the compatibility baseline. It uses SQLite schema version 1 and synthetic data, including a host linked to a custom highlighting profile. Startup creates the other empty tables. Keep this release input frozen and add another fixture when the format changes. Build each database in a new directory and check that values and references survive a second open. The abandoned transaction test checks rollback when a connection closes without committing. It does not simulate power loss.

The terminal renderer uses the bundled font with a fixed cell height request at 14, 21 and 28 pixels. The cursor is hidden. The first scanline of each cell records the background, ANSI colour and exact highlight extent. Text selection is checked separately. Slint's test backend exercises the real discard dialog in both themes and four languages. These checks do not capture native window chrome, glyph antialiasing or clipping. For an intentional change, inspect the rendered component, compare the affected theme or translation with the design, then edit only the corresponding constants in `visual.rs` or the UI test. Review the diff and run the visual command. No test rewrites its expected result.

The [typed keyboards](../tests/fixtures/rdp/keyboards.txt) are a recording: what the keys of three keyboards type, and what of it arrived on xrdp 0.10.1 while Shift was still held there. The stand-in server of the desktop tests is held against it. Take new rows only from a real session, and never edit one to fit a change.

## Typing on a real RDP server

The ordinary tests type those keyboards into the stand-in. One test, skipped unless asked for, types them into a real server. Use a container or a virtual machine with a made-up account. Its session has to have a program in front that copies each line typed into it. On Windows, a PowerShell window that runs `while (1) { Set-Clipboard (Read-Host) }` does. With xrdp and xterm, this `~/.xsession` does:

```sh
#!/bin/sh
exec xterm -u8 -xrm '*allowWindowOps: true' -e sh -c 'while IFS= read -r line; do printf "\033]52;c;%s\a" "$(printf %s "$line" | base64 -w 0)"; done'
```

Then, on your own computer, in PowerShell:

```powershell
$env:SHELLGLOW_RDP_SERVER = '127.0.0.1:3389'
$env:SHELLGLOW_RDP_USER = 'ada'
$env:SHELLGLOW_RDP_PASSWORD = 'made up'
cargo test -p shellglow-core --lib -- --ignored --nocapture a_real_server_gets
```

It prints each row as it was typed and as it came. It fails when a character came as another one, or when one is missing that a US keyboard has. Characters a US keyboard lacks don't arrive on xrdp. On Windows they do: with `$env:SHELLGLOW_RDP_EXACTLY = '1'` it fails when any character is missing. Before typing into xrdp from the same PowerShell, clear that with `$env:SHELLGLOW_RDP_EXACTLY = $null`. The keys go through the core, not through the window. To tell a fault of Shellglow from one of the server, type the same keys there with another client, such as FreeRDP.

Run so far against xrdp 0.10.1 on Debian 13, and against Windows 11 (24H2), where characters a US keyboard lacks arrive too.

## Measuring coverage

Install `cargo-llvm-cov` and the pinned toolchain's `llvm-tools-preview` component. Run the normal workspace suite first. In PowerShell, from a clean coverage run, use

```powershell
cargo llvm-cov --workspace --no-report --no-fail-fast -- --skip windows::contain::tests::a_contained_program_reaches_nothing_of_the_person_s
cargo llvm-cov report --json --summary-only --output-path target/coverage.json
cargo llvm-cov report --lcov --output-path target/coverage.lcov
./scripts/coverage-summary.ps1 target/coverage.json | Set-Content -Encoding utf8 target/components.json
```

On Linux omit the Windows filter. LLVM adds `__LLVM_PROFILE_RT_INIT_ONCE` to an instrumented Windows child. Its exact environment is verified in the ordinary suite. Keep that assertion intact. Do not compare instrumented timings with release budgets.

The script groups Rust files by crate and first source path component, combining a module file and its subdirectory. Percentages use summed covered and total counts. The original JSON retains per-file data. No extra source paths are excluded. Inline unit tests can contribute to the same file as production code. A module such as `access` includes more than permissions alone. Compare matching platforms, features and toolchains. Use LCOV to find missed paths before interpreting small changes in totals.

## What only an installed package shows

No `cargo` suite starts an installed package. `packages.yml` builds each one, installs it and starts it, every Saturday and for each release, and no pull request runs it: see [what CI checks](dev/ci.md).

For the Flatpak it also runs [`packaging/flatpak/check.sh`](../packaging/flatpak/check.sh), which starts the installed program as a person does and reads what the computer's shell wrote: a local tab opens the account's own shell outside the sandbox; under a policy of root's that turns local shells off, the command the app was given leaves no trace, and under the same file owned by the account the shell opens; a script file is run by bash on the computer; and a `sleep` started in a tab is gone within 10 seconds of the app, as is one that ignores its terminal's hang-up. Those seconds are the kernel's, counted from the last look that found the app's start running to the look that found the sleep gone, so the time Flatpak takes to answer isn't given to the sleep. Either policy try counts only when the file is still there at its end, the check's own and as the check left it, in a folder that is as it was and holds nothing else: its owner, its permissions and every byte, since the app passes over a policy file for any of these, reads every file there, and the third try is about the owner alone. What came and went between two looks isn't seen. It shows that much and no more: the refusal is known by a file that wasn't written, and the ending by those two processes, not by everything a tab can start.

To run it by hand, install the Flatpak for an account made for the trial, on a computer or virtual machine you can throw away, and run `sh packaging/flatpak/check.sh` on its desktop, or `dbus-run-session -- xvfb-run -a sh packaging/flatpak/check.sh` where there is none. It asks `sudo` for a lock under `/run` and for `/etc/shellglow/policies/managed/check.json`, which it creates only where no file of that name is, and takes away again on its way out. When it can't, or when what it created was changed, filled or taken away meanwhile, it fails and names what is left. It clears up as well when it is interrupted: by Ctrl+C or Ctrl+\\, a plain `kill`, or a reader of its output that ends first, as in `… | less`. Ctrl+C just as `sudo` has made the lock or a folder is an exception: the check can't tell whether that one is its own, so it leaves it, with the folders it is in, and names them. So is a closed terminal where `sudo` asks for a password: `sudo` has nowhere to ask any more, so the lock, the policy file and its folders stay, and nobody sees the lines that name them. Each question it puts to Flatpak has an end (`timeout`, and a kill two seconds later), so one that gets no answer doesn't hold the check. What follows depends on what the check can still see: when Flatpak doesn't end the app, the check tells the process it started to end, and goes on with a warning once it has seen that process end and Flatpak no longer lists the instance. Where it can't see that, or can't read Flatpak's list, it fails. Killed outright (`kill -9`, another signal, a power cut) it takes nothing away: the lock stays until it is removed or the computer starts again, and the file stays as well. While that file is still root's, which it is until the third try, it turns local shells off for every account; removing the lock doesn't remove it. It refuses to run where a managed policy, another Shellglow or a vault of the account's Flatpak is already there, and needs `/var/tmp` or the home folder on the same file system as `/etc`: it makes the file there, and root gives it its name among the policies.

What such an end left is taken away by hand, once no trial is running: the file first, then the folders that weren't there before (`rmdir` takes only empty ones), then the lock. Leave out what isn't there. Look at the file first, and remove it only if it holds exactly the line `{"sessions.disable_local_shell": true}`, which is all the check writes, and nobody else has set that policy on this computer: once the check has ended, nothing shows for certain whose it is.

```sh
sudo rm /etc/shellglow/policies/managed/check.json
sudo rmdir /etc/shellglow/policies/managed /etc/shellglow/policies /etc/shellglow
sudo rmdir /run/shellglow-check.lock
```

Killed outright, it can also leave the app running, and folders named `shellglow-check.` and six more characters in the home folder and in `/var/tmp`.

## Deferred cases

None at the moment. A case for a known defect that isn't fixed yet asserts the intended result, is ignored with its issue's number, and is listed here with the command that runs it. Whoever fixes the defect removes the ignore attribute and the entry.
