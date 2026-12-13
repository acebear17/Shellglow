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

## Deferred cases

Run individually with the commands below. Each asserts the intended result. Remove its ignore attribute when the condition holds and rerun the ordinary suite.

- [#59](https://github.com/acebear17/Shellglow/issues/59) — `cargo test -p shellglow-ui --bin shellglow -- --ignored a_deleted_snippet`. An edit of a deleted snippet must retain the draft and insert nothing.
- [#55](https://github.com/acebear17/Shellglow/issues/55) — `cargo test -p shellglow-script --test scheduler -- --ignored dropping_a_driver`. The current documentation promises cancellation on drop. If explicit abort and join becomes the contract, retire this case and keep the active stop and restart test.
- Rejected framebuffer resize — `cargo test -p shellglow-core --test screen -- --ignored rejected_resize`. A refused size must preserve a valid previous frame and its pending damage. Track this finding in the coverage PR.
