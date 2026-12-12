<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0036 — Isolate a migrated vault from 0.1.0 writers

- **Status:** Superseded by [ADR 0039](0039-vault-credentials-in-nfc.md) (2026-12-12): the migration was never built
- **Date:** 2026-12-11
- **Relates to:** ADR 0020, ADR 0027, ADR 0035, issue #4

## Context

A test against the v0.1.0 implementation opened a synthetic account vault, changed the on-disk header version and attempted a normal save. A newly started reader reported a newer vault and preserved the startup PIN. The already-open writer replaced the vault. Its process lock covers a write, not the lifetime of an unlock, and its version check ignores a failed read. A fix in a later version cannot change a running 0.1.0 process.

## Proposed migration

Keep using the 0.1.0 files for unchanged credentials. When creating a new vault or explicitly choosing a new password or PIN that requires NFC, use a separate owner-only directory for the new format, including its vault, binding file, startup PIN, temporary files and lock. The old writer must have no path or OS binding item in common with the new vault that lets it modify or invalidate the new data.

For an existing vault, ask the person to close other Shellglow instances before changing the credential. Take the existing write lock and hold it until the new directory is installed and the old files are retired. A 0.1.0 process left running may still save to the old path afterwards: such saves are ignored and unsupported, which is why the person is asked to quit other instances first. Under it, verify the original vault identity and counter. Copy the complete current state into a private staging directory on the same filesystem. Preserve the existing recovery code, enabled unlock methods, and input rule of every unchanged credential. A PIN change alone must preserve the password slot: it cannot assume the user has supplied the master password. Migration must not proceed if a binding backend cannot independently retain the material needed by each slot.

Read back and authenticate the staged data before atomically installing the directory. Once installed it is authoritative. If it is damaged or inaccessible, report the error and do not reopen an older copy. Retire the old live credential files after commitment and put a newer-format marker at the old vault path so a freshly launched 0.1.0 reader refuses it. An old process can still recreate legacy files; new Shellglow must ignore those files. Reopening 0.1.0 after migrating is unsupported. Before commitment a failure leaves the old vault usable; after commitment cleanup is restartable.

## Acceptance

Test interruption before and after commitment, concurrent migration, owner-only permissions, recovery, both PIN modes, mixed legacy/NFC credentials, and every supported binding backend. Exercise a 0.1.0 writer held open across migration and verify that changing or removing its legacy files and binding items never affects unlocking or saving the migrated vault. Test that an old reader started after retirement refuses the marker without creating a fresh vault. Do not enable migration until these conditions hold.

## Alternative

Reusing the old paths after publishing a writer fix is smaller, but people can keep running 0.1.0 or reopen a portable copy. That option cannot protect the new vault against the observed stale save.
