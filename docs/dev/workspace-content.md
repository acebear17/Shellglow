<!-- SPDX-License-Identifier: GPL-3.0-only -->
# Workspace content: what a pane can show

This is the interface for putting something other than a terminal into a tab or a split pane. Remote
desktops (RDP and VNC, ADR 0038) were its first user. Documents are the second: a file's text, two files
side by side, or a file's bytes (ADR 0055). A file manager, a Lua document, a recording or a diagnostics
view would be the next ones, and none of them needs to change the code that moves tabs and panes around.

It lives in `crates/shellglow-ui/src/content.rs` (the trait and the registry) and
`crates/shellglow-ui/ui/pane.slint` (the frame every non-terminal pane sits in). `desk.rs` with
`ui/desktop.slint`, and `doc.rs` with `ui/document.slint`, are the two worked examples: one captures the
keyboard, the other doesn't.

## The idea in one paragraph

A tab's layout (`workspace::Node`) holds pane ids and nothing else. A terminal's pane id is the id of a
session of the engine, as it always was: terminals did not change. Any other pane id belongs to a
**content**: an `Rc<dyn Content>` kept in `Ui::contents` under that id. Wherever the generic code needs to
know something about a pane (its title, whether closing it asks first, what a workspace keeps of it), it
asks `ui.content(id)` first and falls back to the terminal. Nothing in the generic code names a kind.

## What stays where

| Concern | Where it lives | Who owns it |
|---|---|---|
| Connection, protocol, data, policy | `shellglow-core` | The feature (for desktops: `desktop::Desktop`, `engine/desktop.rs`) |
| How it is drawn and what its keys mean | The feature's `Content` (`desk.rs`) and its Slint component (`ui/desktop.slint`) | The feature |
| Tabs, splits, drag and drop, focus, closing, workspaces, full screen, the palette | `term.rs`, `ui.rs`, `keys.rs`, `ui/terminal.slint` | Generic: don't add a kind's name here |

## The trait

Every method has a default except identity, `fill` and `close`. Implement what your content has.

| Group | Method | What it is for |
|---|---|---|
| Identity | `id()` | The pane's id. Unique among sessions and contents (use `shellglow_core::model::new_id()` or the id of the engine object behind it). |
| | `kind()` | The kind it was registered as. Also `PaneRow.kind` and `SavedPane.kind`. |
| | `title(ui)`, `icon()` | Tab and pane title; an icon name `Icons.named` knows. |
| | `host()` | The saved host it belongs to, if any (tab colour). |
| State | `state()` | `live::State`. A document is always `Ready`. Drives the tab's dot and the pane's banner. |
| | `can_retry()`, `retry(ui)` | "Connect again" in the banner. |
| | `dirty()` | Unsaved changes. Counts as "still running" when a window is closed while locked. |
| | `revision(ui)` | A number that is another one once anything it holds was changed, and never one it had before, not even after its file is read again. An answer to lose its changes holds for one such state (an update asks again about what was typed since). |
| Drawing | `fill(ui, row)` | Put what your kind shows into the pane's row. The generic fields are already filled. |
| | `resized(ui, w, h, scale)` | The pane's body has this size (logical units, and device pixels per unit). |
| | `fills_screen()` | `true`: it may fill the screen, as its own toolbar has the way back out of that. |
| | `paint(ui)` | Bring it up to date. Only called while the pane can be seen and the app is not locked. |
| | `notice(ui, notice)` | An engine `Event::Session(id, notice)` for your id. |
| Keyboard, pointer | `focus(ui, has)` | Focus acquired or released. |
| | `captures_keys()` | `true`: while focused, the app's shortcuts do not run; only `Scope::Desktop`-style actions you accept in `shortcut` do. A document returns `false` and keeps every app shortcut. |
| | `takes_text()` | `true`: text is typed and marked in it, so while it has the keyboard the keys that move through text stay its own, unless the person gave one of them to an action. |
| | `shortcut(ui, action)` | An app action pressed while you have the keyboard. What captures keys is asked about the shortcuts made for it; what doesn't is asked first about every shortcut, and the app does what it leaves. Return `true` if it was yours. |
| | `key(ui, key)`, `pointer(ui, at)`, `wheel(ui, dx, dy, x, y)` | Input, from `Api.content-key` / `content-pointer` / `content-wheel`. |
| Clipboard | `clipboard()` | Whether Copy and Paste apply now. |
| | `copy(ui)`, `paste(ui, text)` | Called by the generic Copy and Paste actions. |
| Ending | `closing(ui)` | `Closing::Unsaved { name, title, text }` while it holds changes that were never saved. Otherwise what `ends()` gives, as the default does: `Closing::Ask { title, text }`, or `Closing::Free` for `None`. The question before a pane, a tab or a window closes comes from `ends()`: with an `Ask` made here alone, it closes without one. |
| | `ends(ui)` | What closing it ends that isn't an unsaved change: an `Ending` with the question's title and words, `which` (the number of this connection or run: another one for the next) and `connected` (it is a connection, as a terminal has). Say it also while something is unsaved. `None` by default. |
| | `save_then(ui, then)` | Asked of what answered `Closing::Unsaved`, when the person chose to save: save, then call `then` with whether it went well. `false` keeps everything open. |
| | `close(ui)` | Release everything: connection, pictures, memory. Called once, after the pane left its tab. |
| | `locked(ui, locked)` | The app locked or unlocked. Drop anything sensitive you show. |
| Workspaces | `save(ui)` | A `SavedPane { kind, data, .. }` to reopen it, or `None` to be left out. Never a secret. |
| | `duplicate(ui)` | Another of the same for "split right / down", or `None` if it can't be split. |
| Its own tools | `actions(ui)` | Entries for the command palette while it is in front. |
| | `act(ui, what)` | Run one of them, a toolbar button (`Api.content-action(id, what)`) or a menu line. |

### What the generic code does for you

- **Tabs and panes**: `ui.add_content_tab(content)` opens a tab. Splitting, dragging a pane to another tab
  or window, swapping panes, focus mode and closing work as for terminals.
- **Close confirmation**: closing a pane, a tab or a window asks your `ends()` question. The answer is about
  the panes that were there when closing was asked for: one that comes beside them meanwhile stays open. A yes is
  about what the question was about: one content by its own question, or every connected terminal and
  `connected` content at once, when a terminal or more than one of them is. While the
  app is locked nothing is asked: what would ask stays open, and a window holding a `Ready` or `dirty()` content
  is minimised instead of closed. A terminal whose session the engine has ended goes at once, also while closing it
  is asked about.
- **Unsaved changes**: what answers `Closing::Unsaved` is asked about first and apart, with Save, Don't save
  and Cancel (`Ui::ask_unsaved`). Several are asked about in one question, and saved one after another, each
  shown while it is. A save that fails, or that isn't given a place, keeps everything open. What was
  typed while the others were saved is asked about again before anything closes, and what follows runs in
  the window that asked. Leaving Shellglow asks the same way before it asks about anything else.
- **Changes while a question is open**: before a pane, a tab or a window closes, its contents are asked for their
  `closing()` and `ends()` once more, after every answer. Don't save holds for the `revision()` there was when it was
  asked, and a yes for the `which` there was: a later change, connection or run is asked about by itself. Both are
  read one after another with nothing happening in between, so neither may take in finished work or tell anyone
  anything (a document reads its editor with `look_at_editor`).
- **Closing Shellglow**: every way out (the window's close button, Quit in the tray, the lock screen, an update or
  installer) asks one question that counts what would end (`quit.rs`, `Ui::activity`). Each content whose
  `closing()` asks is counted: a remote desktop as a desktop, anything else as a document with unsaved changes.
  Nothing else is needed for a new kind to take part.
- **Workspaces**: "Save workspace" and "restore what was open" call `save()`; opening calls the `Restore`
  function your kind registered. A pane that isn't saved is taken out of the saved layout.
- **Full screen**: `ui.toggle_fullscreen()` shows only the pane in front, without the rail, the tab strip and
  the bar (`Api.fullscreen`), if that is a content whose `fills_screen()` says so. It ends by itself when anything
  else comes to the front.
- **Toolbar**: the bar's terminal-only tools (broadcast, recording, macros, find, Assist, the files dock) are
  hidden while a content is in front (`Api.pane-kind != ""`). Your own toolbar is part of your Slint component.
- **Menus**: `ui.menu_rows(&format!("content:{id}"), rows)` opens a menu whose pick arrives in `act(ui, row_id)`.
- **Broadcast**: typing is never broadcast to a content. Only terminal panes can be chosen for it.
- **Visibility**: `ui.pane_shows(id)` is true when the pane is in front in a window that isn't minimised and
  the app isn't locked. Use it to skip work nobody can see.
- **Locking**: nothing is painted and no `Api.content-action` arrives while locked. Keys and the pointer do
  arrive (so focus stays right); check `ui.is_locked()` as `desk.rs` does.

## Shared interface changes

These are the only changes to shared types. All are additive.

| Type | Change |
|---|---|
| `shellglow_core::workspace::SavedPane` | `kind: String` (empty = terminal) and `data: BTreeMap<String, String>`, both skipped when empty, so older workspaces read and write unchanged. |
| `shellglow_core::live::Notice` | `Clipboard` variant. |
| `shellglow_core::shortcuts::Scope` | `Desktop` variant: actions a key-capturing content answers itself. `Document` variant: a document's own actions (`editor.save`…), in the area `Area::Editor`. |
| `Content` (`content.rs`) | `takes_text`, `save_then`, `revision`, `ends`, and `Closing::Unsaved`, each with a default that changes nothing for other kinds. `fills_screen`, which a kind says yes to if it has the way back out of full screen. |
| `PaneRow` (`ui/api.slint`) | `kind: string` (empty = terminal), `desk: DeskData` and `doc: DocData`. A new kind adds its own struct field the same way. |
| `Api` (`ui/api.slint`) | `pane-kind`, `fullscreen`, `content-key`, `content-pointer`, `content-wheel`, `content-action`. |
| `ui/terminal.slint` | The panes loop picks the component by `p.kind`. |

## Adding a kind: what documents touch

Documents are the worked example of a kind that doesn't capture the keyboard. The five places they touch are
the ones any new kind does.

**1. The content** (`crates/shellglow-ui/src/doc.rs`). `Doc` implements `Content` for one kind,
`"document"`, with three views (`View::Text`, `View::Compare`, `View::Bytes`), so the generic code and
saved workspaces know one name. The editor's sessions (`shellglow-editor-ui`) do the work; `Doc` knows
which file it is (`FileRef`: a path here, or a host and a path there) and answers the trait:

- `title` is the file's name, with its host's for a server's file, and a dot in front while it is `dirty()`.
- `takes_text()` is true and `captures_keys()` false: typing and the keys that move in text are the
  document's, and every app shortcut still works.
- `shortcut` does the `Scope::Document` actions, whose keys Settings lists and changes.
- `closing` answers `Closing::Unsaved` while there are changes, and `save_then` saves and says how it went.
- `save` keeps where the file is and which view, never the text. `restore` opens the file again. A file of
  this computer whose name isn't valid text is not kept: written down, its name would be another file's.
- `locked(true)` takes its session out of every window, so nothing of it is drawn. `close` drops it.
- `actions` and `act` are its lines in the palette and its toolbar's buttons.

**2. Register it** once, beside `ui.register_desktops()` in `Ui::start` (`ui.rs`): `ui.register_documents()`.

**3. Its row data** in `ui/api.slint`: the `DocData` struct, and `doc: DocData` in `PaneRow`.

**4. Its component** (`ui/document.slint`): `DocPane inherits PaneFrame`, which shows the editor's own
`EditorView`, `DiffView` or `HexView`, found by the pane's id among those its window has.

**5. One line** in the panes loop of `ui/terminal.slint`:

```slint
if p.kind == "document" : DocPane { data: p; alone: Api.panes.length == 1; }
```

Tabs, splits, drag and drop, the question about unsaved changes, workspace save and restore, and the
palette's lines come from the code that is already there.

Two things are particular to documents:

- **The editor's parts belong to a window.** Each window has a hub (`hubs.rs`, the trait `Sessions`) with the
  sessions drawn in it. A document goes to the hub of the window its pane is in (`Doc::settle`), and is kept
  outside every hub while the app is locked.
- **A server's files** are read and written by `docfs.rs` (`FsProvider`), a `DocumentProvider` over the
  engine's `RemoteDocument`: the same lock, policy, version check, claim on the destination and transfer
  record as every transfer. Don't add another way from a document to a server.

What opens a document is in `doc.rs` too: `Ui::open_document`, `new_document`, `compare_files` and
`compare`. The Files page (`sides.rs`), Tools, the palette and the command line (`main.rs`) call them.
Something that shows a script would call the same ones: `Ui::document(id)` finds the document, and
`Doc::with_editor` gives its `EditorSession`, which has `set_language`, `set_diagnostics`, `select` and
`run`. Nothing there runs what a document holds.

## Rules

- No kind's name in `term.rs`, `ui.rs`, `keys.rs` or `content.rs`. If generic code needs something from a
  content, add a method with a default to the trait.
- Behaviour and protocol code stay in `shellglow-core`; a `Content` is the window's view of it.
- Never block the UI thread: connect, read and write through the engine's runtime (`ui.attempt`, engine
  events). `paint` and `fill` only copy what is already there.
- `save()` writes into workspaces, which are plain data: no password, token or key, ever.
- `close()` and `locked(true)` must let go of what is sensitive (pictures, clipboard text, buffers).
- Typing is not broadcast to contents. Don't add a way around that for anything that sends input to a
  remote computer.
- User-facing words go through `Words.say` / `@tr`, in all four languages.

## Known limits

- A content lives in the UI process only; the engine does not know contents that are not its own sessions.
- A content can't yet be the target of the files dock or of Assist; those remain terminal tools.
- "Keep this session as a host" and "Rename to the host's name" in the tab menu are offered for terminals only.
- Full screen is per window and shows one pane; there is no multi-monitor span.
