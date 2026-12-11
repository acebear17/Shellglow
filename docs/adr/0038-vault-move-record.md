<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0038 — A record that the vault moved, kept outside the folder it moved to

- **Status:** Proposed
- **Date:** 2026-12-11
- **Relates to:** ADR 0020, ADR 0036, issue #28

## Context

ADR 0036 moves a vault made by Shellglow 0.1.0 into a folder of its own, `v2`, and says that from then on that folder is the vault: "If it is damaged or inaccessible, report the error and do not reopen an older copy." As first built, the only sign that a vault had moved was the folder itself. If the folder was lost (deleted by hand, left out when a backup was brought back, cleared by a tool), Shellglow found only what was one folder up and took that for the vault. What is there can be a copy a Shellglow 0.1.0 left running saved after the move, with the credentials and contents of before the move. An older copy was then opened without a word.

The fact that the vault moved has to be kept somewhere the loss of `v2` doesn't take with it.

## Decision

A file named `vault.moved` is kept beside the old files, in the account's vault folder, one folder above `v2`. Its text is two lines: `shellglow-vault-moved 1`, then the name of the folder the move was installed from (`v2.new-` and sixteen hexadecimal digits), or nothing.

**When it is written.** Just before the staged folder is renamed to `v2`, under the old folder's lock, written and flushed like every other vault file. A rename that fails takes the record back. A vault made new, with nothing to move, gets the same record, so the rule below is one rule.

**How it is read.** The vault has moved when `v2` is there, or when anything is at the record's name, unless the record names a staging folder that is still there. That one case is a move stopped between the record and the rename: nothing moved, the old vault is still the vault, and the next start removes the record first and the staging folder after it. A record that can't be read, or holds anything else, says the vault moved: the doubt goes to the side that never opens an older copy.

**What it changes.** With the record there and `v2` gone, the vault is reported as damaged, whatever was set aside at the old place before: a moved vault counts as missing only when it was set aside on purpose, inside `v2`. The files at the old place are never opened, with any credential. A recovery code brings back the vault that was set aside, as it does anywhere else; a new vault can be made; in both cases what is at the old place is set aside first, never deleted and never read as the vault. Bringing `v2` back from a backup makes the vault whole again with nothing else to do.

**Healing.** A `v2` folder found without its record (the record deleted, or a folder from a build before this one) gets one written at the next start, with no staging name.

### Why not the marker at the old path

ADR 0036 already puts a marker where the old vault file was, and it would be less to keep if the marker were the record. It can't be:

- A Shellglow 0.1.0 left running saves its vault over the marker. ADR 0036 found that and accepts it. The test `a_0_1_0_left_running_changes_nothing_of_the_moved_vault_whatever_it_writes_or_removes` runs the 0.1.0 code and shows it: after its save the old path holds a version 1 vault again and no marker. A fact kept there is gone in exactly the case it is needed for.
- The marker is written after the move is committed, and that write can fail and be tried again at a later start (ADR 0036). Between the two the vault has moved and no marker says so.
- The marker has to stay a file 0.1.0 reads as "from a newer Shellglow". It can't also carry which staging folder a move was installed from, which is what tells a move that happened from one that didn't.

Shellglow 0.1.0 never reads, writes, sweeps or sets aside anything named `vault.moved`: its code touches `vault.sgv`, `vault.bind`, `vault.pin`, their temporary files, `vault.lock` and its set-aside copies. The same test checks the record byte for byte after everything a running 0.1.0 can do.

## Consequences

- One more small file in the account's vault folder, holding nothing secret.
- Someone who removes both `v2` and `vault.moved` by hand, and leaves a 0.1.0 vault at the old place, is back to a 0.1.0 vault. That takes removing two things on purpose, and the whole folder removed is simply no vault. It is accepted.
- The record is beside files a 0.1.0 can still write. It can't be kept from an account's own programs, and doesn't need to be: it is a guard against losing a folder, not against the account's owner.
- A backup brought back without `vault.moved` but with `v2` heals itself. One brought back with `vault.moved` and without `v2` reports a damaged vault, which is the truth.

## Alternatives

- **The marker as the record.** Rejected above.
- **A record in the profile database or the system's keyring.** Both can be absent, portable, or reset on their own, and neither is under the vault folder's lock. The fact would be lost, or left behind, apart from the files it is about.
- **Making `v2` harder to lose** (read-only, hidden). It doesn't stop a backup that leaves it out, and it gets in the way of the person's own tools.

## Acceptance

Tests in `shellglow-core` (`secrets/vaultmove_tests.rs`, `secrets/vault_0_1_0_tests.rs`): a lost `v2` never brings back the old vault, with the right password, PIN, account or recovery code of the old one; a move stopped just before the rename was not made, and the old vault opens; a lost vault is replaced or recovered without the old place being read as the vault; a `v2` without a record gets one; a rename that fails leaves no record; the record survives everything a running 0.1.0 does.
