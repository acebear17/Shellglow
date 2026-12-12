<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0055 — A native text editor, diff viewer and hex viewer, as crates of their own

- **Status:** Proposed
- **Date:** 2026-12-12
- **Relates to:** ADR 0002 (stack), ADR 0004 (#1 budgets, #7 design tokens), ADR 0012 (files opened outside), ADR 0021 (renderer, unsafe code), ADR 0033 (keyboard shortcuts)

## Context

Several planned features need to show or change text: files here and on servers, scripts, snippets, configuration, logs, output and comparisons. Slint's own `TextEdit` is a text field. It has no highlighting, line numbers, multiple cursors or encodings, and it lays out the whole text at once, so it can't hold a large file.

The editor must not know what it is used for: no protocol, file manager, script language or workspace.

## Decision

### Three crates

| Crate | Holds | Knows nothing of |
|---|---|---|
| `shellglow-editor` | Documents, editing, undo, encodings, search, highlighting, language service interfaces, comparison, bytes. No UI. | Slint, the rest of Shellglow |
| `shellglow-editor-ui` | Sessions (what a person does goes in, what to show comes out), the painter that draws rows of text, and the `.slint` components. | What the application is, where documents are kept |
| `shellglow-editor-demo` | A window to try it in. Not published, not installed. | |

`AGENTS.md` puts behaviour in `shellglow-core`. The editor's behaviour is in `shellglow-editor` instead: it needs none of the core's SSH, vault or Tokio, and its tests should not have to build them. `shellglow-core` doesn't depend on it.

Nothing in the application uses the editor yet. `docs/editor/embedding.md` says how it can.

### Text, undo and saving

- The text is a rope (`ropey`), so an edit costs about the same anywhere in a large file, and a copy for a worker is immediate.
- A position is a char index. A cursor never rests inside a character as people see it: not between a letter and its accent, nor inside CRLF.
- Undo keeps the differences, at most 10,000 steps or 256 MB. "Unsaved" compares the state with the one saved, so undoing back to it is clean again.
- Documents come from a `DocumentProvider`, a blocking interface called on a worker. A save says which version it replaces. If the stored one is another, or gone, nothing is written and the person is asked. A save answers with the version it wrote, and not one looked up afterwards, which could be someone else's.
- A local save writes a temporary file beside the target, flushes it, and swaps it in. An interrupted save leaves the old file whole. On Windows the new file first gets the old one's access list, through `shellglow-osbind`. A file's version is its length and a hash of its contents, since times can stay the same over a change. It is checked just before the swap. Neither Windows nor Linux has a "replace if unchanged", so a save by another program in the moment between the two would be lost.

### Encodings

UTF-8, UTF-16 (both orders), ISO-8859-1 and Windows-1252 are read and written by our own code, with byte order marks and line endings kept as they were. A character that can't be written in an encoding stops the save and is named with its place. A file that isn't valid in its encoding opens read-only, so nothing is replaced silently.

### Highlighting: our own

A table-driven tokenizer reads one line at a time and carries its state to the next. After an edit it goes on only until the state agrees with what it was. 29 languages are tables and a few small scanners in the crate.

### Drawing

Each row of text is an image drawn with `swash` (already used by the terminal), and a Slint list shows the images. Only rows that changed are drawn again. Slint's text elements would need one element per coloured run, hundreds on a screen, and could not place a cursor exactly.

This has a cost: to a screen reader the text is one field, not a document to move about in.

### Slow work is on workers

Opening, saving, searching, comparing and language services run on threads and answer later. An answer about an old version of the text is dropped. Highlighting runs on the window's thread, in small steps with a limit on each.

### Language services

There are interfaces for completion, signature help, hover, diagnostics, definition, symbols, code actions and formatting, with positions convertible to LSP's. An API can be described by a JSON catalog (`crates/shellglow-editor/docs/lua-api-catalog.md`), which gives completion, signatures and hover. No Shellglow API is built in: whoever makes one generates its catalog.

### No app settings and no policy keys

Tab width, wrapping, sizes and limits come from whoever embeds the editor, in `EditorConfig`. When a feature turns one into a setting, that setting gets its policy key with it, as `AGENTS.md` asks.

## Libraries

Licences are from the crates' manifests. Findings on the libraries not chosen are judgement, not benchmarks.

| Library | Licence | Finding | Use |
|---|---|---|---|
| `ropey` 1.6 | MIT | Rope with char, line and UTF-16 indexes, and cheap copies. Brings one small crate (`str_indices`). | **Yes** |
| `similar` 2 | Apache-2.0 | Myers, patience and LCS with a deadline, which is what makes a hopeless comparison stop. Brings nothing new. | **Yes** |
| `unicode-segmentation`, `unicode-width` | MIT OR Apache-2.0 | The Unicode rules for characters and their widths. Already in the tree. | **Yes** |
| `swash`, `arboard` | as today | Already used by the terminal and the application. | **Yes** |
| `regex-automata` 0.4, `regex-syntax` 0.8 | MIT OR Apache-2.0 | What the `regex` crate is made of, so already in the tree. Used directly because a search has to run over part of a text while `^`, `$` and word boundaries see what is around it. Time stays linear in the text, so a pattern can't hang a search. | **Yes** |
| `proptest` 1 | MIT OR Apache-2.0 | For tests only, not in what is shipped. | **Yes** |
| `tree-sitter` | MIT | The best structure, and truly incremental. But the runtime and each grammar are C to compile, with large generated tables and a maintainer per language, and it brings unsafe code at the edges. | No |
| `syntect` | MIT | Sublime's grammars. A regular expression engine per token is slow on long lines, the bundle of grammars is large, and its licences are many. | No |
| `encoding_rs` | (Apache-2.0 OR MIT) AND BSD-3-Clause | Follows the web's rules: it doesn't write UTF-16, and reads ISO-8859-1 as Windows-1252. Saving could not keep the file's own encoding. | No |
| A browser engine, Monaco, CodeMirror, an external editor, another UI toolkit | | Outside ADR 0002. | No |

New in what would be shipped: `ropey`, `str_indices` and `similar`. None needs a C compiler.

## Security and privacy

- A document is data. Nothing in it is run, fetched or obeyed: no mode lines, no project files, no links opened. Markdown and HTML are coloured, not rendered.
- The editor writes no log. Errors carry a kind, a place or the system's message, not the text. The one exception is a character that can't be encoded, which is shown to the person.
- Whether a document is sensitive is for its provider to say. A sensitive one never gets a recovery copy. The buffers it is read from and written out of are wiped after use, and its undo history when it is closed. The text being edited is **not** wiped: the rope gives no way to overwrite its memory.
- A document saved somewhere else takes the new place's sensitivity. Saving a server's file onto this computer with the plain local provider makes it an ordinary one, unless the application passes `LocalFileProvider::sensitive()`.
- Recovery copies of ordinary documents are kept only if the application gives a folder. They are plain text that only the owner can read (on Windows, also the system and administrators). Each open document has a key of its own, so two without a name don't share a copy. Saving, discarding or undoing back to what is saved removes the copy, and stops one still being written.
- While a file is being replaced, the new text is never open to more people than the old file is.
- Sizes are bounded: text to open, undo, matches, line length that is coloured, catalogs, patterns, output. `docs/editor/performance.md` lists them.
- No unsafe code in these crates. Reading and setting access lists on Windows is in `shellglow-osbind`, as ADR 0021 asks.

## Alternatives

- **One crate in `shellglow-ui`.** Less to set up, but it couples the editor to the app's window and makes its tests build all of it.
- **Slint `TextEdit` with styled text.** Lays out everything at once, and can't show several cursors, folds or a diff.
- **tree-sitter later.** Highlighting is behind one type (`Highlighter`) and language services are behind traits, so a provider could bring structure without changing the rest. It would need its own ADR for the C.

## Consequences

- We own the highlighting tables and the encodings. A wrong colour is ours to fix, and the tests for each language say what is expected.
- An application must name two Slint library paths and export four globals.
- The editor's words have their own translation files in `crates/shellglow-editor-ui/i18n/`. Slint bundles one file per language, so an application merges them into its own.
- Known limits and gaps are in `docs/editor/performance.md`.
