<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0060 — One way to put a file in another's place

- **Status:** Accepted (2026-12-16)
- **Date:** 2026-12-14
- **Relates to:** ADR 0020 (the vault's files), ADR 0021 R9 (`shellglow-osbind`), ADR 0055 (the editor), issue #66

## Context

Shellglow replaces a file by writing the new one beside it and renaming it over the old one. On Windows that rename fails while another program holds the old file without letting its name be taken: a virus scanner, the search indexer or a backup tool, usually for a few milliseconds.

The vault tried again for about 250 ms and the script registry for about 550 ms, each with its own rule for which errors count. The profile's private files (managed hosts, highlighting profiles, branding, exports), the settings of AI programs and the files the editor saves were tried once and gave an error.

The editor doesn't depend on `shellglow-core` (ADR 0055), so what all of them share can't live there. `shellglow-osbind` is the one crate all of them already use. It is there for calls that need `unsafe` code, which a rename does not.

## Decisions

1. **`shellglow-osbind` has the one rename over a file.** `rename_over(from, to)` tries again for about 250 ms on Windows when the error is access denied (5) or a sharing violation (32). Any other error is given at once. Elsewhere it is a plain rename.
2. **250 ms, the vault's limit.** The calling thread waits, and some of these writes are asked for by a person who is watching.
3. **A file that others write too is looked at again before every try.** `rename_over_while` asks the caller first. Whoever held the file may have saved it, and a wait must not turn into replacing their work unseen. The editor's saves, its recovery copies and the settings of AI programs use it. A lock the caller takes for the check isn't kept during the wait.
4. **Only the rename is shared.** Who may read the new file, its name until it is in place, flushing it and removing it after a failure stay with each writer, since they differ: the vault's staged commit, the editor's copy of the access list, the registry's plain files.
5. **`shellglow-osbind` holds no other behaviour** because of this. The crate's purpose grows by one sentence: what the operating system makes awkward about files, in one place.

Transfers aren't part of this. A finished download keeps its partial file and has retries of its own.

## Alternatives

| Alternative | Why not |
|---|---|
| In `shellglow-core`, with a copy in the editor | Two copies again, and the editor is where a save that fails is noticed most. |
| A crate of its own | A crate, with its documentation and its line in the boundaries, for one function. |
| A crate from outside for atomic writes | Each writer sets permissions and access lists in its own way, and a new dependency needs an ADR too. |

## Consequences

- Saving in the editor, exporting, and connecting an AI program no longer fail because a scanner looked at the file.
- A replacement that can't work (a folder by that name, a file the person may not change) is refused about 250 ms later on Windows than before.
- The script registry gives up after 250 ms instead of 550.
