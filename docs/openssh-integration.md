<!-- SPDX-License-Identifier: GPL-3.0-only -->
# Working with the OpenSSH module

For developers. `shellglow_core::openssh` reads and resolves OpenSSH client configurations. The decisions are in [ADR 0045](adr/0045-openssh-configuration.md) and [ADR 0046](adr/0046-system-openssh-transport.md); what each directive does is in [the matrix](openssh-compatibility.md).

| Part | Use it for |
|---|---|
| `Config::load`, `Config::parse_text` | Reading files, or one text that follows no `Include` |
| `resolve` → `Effective` | What applies to one host, and where each value came from |
| `Effective::apply_policy` | Marking what policy restricts and what needs confirmation |
| `LocalSource`, `Sources`, `watch` | A live host list |
| `system::plan` | A connection through the system's `ssh` |
| `import::import_ssh_config_from`, `import::export_ssh_config_with_notes` | Hosts in, text and notes out |

## Inspect a host

```rust
let config = core.openssh_user_config()?;
let mut e = resolve(&config, &Request::host("web"), &Context::from_system(), Mode::OpenSsh);
e.apply_policy(&core.openssh_restrictions());
for s in &e.settings {
    // s.first(), s.origin of each value (file, line, block), s.is_inherited(), s.is_overridden(),
    // s.support(), s.restriction, s.needs_confirmation
}
```

`Effective::unresolved` lists what Shellglow won't do as written, `conflicts` the values that lost to a different one, and `unevaluated` the `Match` blocks that were left inactive. `Effective::lines` prints the settings as `ssh -G` does.

## Keep a live list

`Core::openssh_user_source` returns `None` when `ssh_config.local_source` is `off`. Otherwise it returns a source that hasn't been read yet:

1. Call `refresh`. It returns the names added, removed and modified, and its diagnostics.
2. If `Core::openssh_watch` is true, share the source in an `Arc<Mutex<_>>` and call `watch`. Dropping the receiver stops it. It also sends when a source that failed can be read again (`Changes::recovered`).
3. Call `set_restrictions` again when settings change.

A reading OpenSSH would refuse is never used. If there is an earlier valid one it stays, and `Changes::kept_previous` and `SourceStatus::using_previous` say so. `refresh` reads files, so call it off the UI thread.

`reconcile` compares the list with saved hosts and changes nothing. Saved hosts belong to a source only when their `ssh_config.root` says so (`ssh_config.source` is the file that declares them, which may be an included one); a host with the same name that someone made by hand is a clash, never a match. Don't delete an `orphaned` host without asking.

## Use the system client

Nothing starts it yet. The session layer that does must:

1. Check that the protocol is allowed, as for any session, and that the person chose this transport for the host. Never fall back to it or from it.
2. Resolve the host, then its jump hosts with `system::jumps`, passing each request on as given: it carries the user and port of the hop.
3. Call `system::plan`. On `Refusal::NeedsConfirmation`, show the commands themselves and ask.
4. Write the file with `Plan::write_config` into a folder only this user can read, and keep the guard until the process ends, because jump hosts read it later.
5. Start the program in a pseudo-terminal with `Plan::args`. `ssh` asks for passwords there. Don't answer for it and don't pass a secret in arguments or the environment.
6. To cancel, end the process and the processes it started, then drop the guard.

## Add or change a directive

1. Edit `CATALOGUE` in `openssh/directives.rs`. Use `Native` only when the engine applies the value, and set `executable` for anything that runs or loads a program.
2. If the importer gives it a host field, map it in `import/ssh_config.rs` in both directions.
3. Refresh the matrix: `SHELLGLOW_WRITE_DOCS=1 cargo test -p shellglow-core --test openssh_config matrix`.

Tests use the fixtures in `tests/fixtures/openssh`. Never read the real `~/.ssh` in a test. `resolution_agrees_with_ssh_g` compares with the installed `ssh` and is skipped where there is none.
