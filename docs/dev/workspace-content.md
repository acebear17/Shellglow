<!-- SPDX-License-Identifier: GPL-3.0-only -->
# Workspace content: what a pane can show

This is the interface for putting something other than a terminal into a tab or a split pane. Remote
desktops (RDP and VNC, ADR 0038) are its first user. A file manager, an editor document, a Lua document, a
recording or a diagnostics view would be the next ones, and none of them needs to change the code that
moves tabs and panes around.

It lives in `crates/shellglow-ui/src/content.rs` (the trait and the registry) and
`crates/shellglow-ui/ui/pane.slint` (the frame every non-terminal pane sits in). `desk.rs` and
`ui/desktop.slint` are the worked example.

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
| Drawing | `fill(ui, row)` | Put what your kind shows into the pane's row. The generic fields are already filled. |
| | `resized(ui, w, h, scale)` | The pane's body has this size (logical units, and device pixels per unit). |
| | `paint(ui)` | Bring it up to date. Only called while the pane can be seen and the app is not locked. |
| | `notice(ui, notice)` | An engine `Event::Session(id, notice)` for your id. |
| Keyboard, pointer | `focus(ui, has)` | Focus acquired or released. |
| | `captures_keys()` | `true`: while focused, the app's shortcuts do not run; only `Scope::Desktop`-style actions you accept in `shortcut` do. An editor returns `false` and keeps every app shortcut. |
| | `shortcut(ui, action)` | An app action pressed while you capture keys. Return `true` if it was yours. |
| | `key(ui, key)`, `pointer(ui, at)`, `wheel(ui, dx, dy, x, y)` | Input, from `Api.content-key` / `content-pointer` / `content-wheel`. |
| Clipboard | `clipboard()` | Whether Copy and Paste apply now. |
| | `copy(ui)`, `paste(ui, text)` | Called by the generic Copy and Paste actions. |
| Ending | `closing(ui)` | `Closing::Free`, or `Closing::Ask { title, text }` to confirm first (unsaved changes, a live session). |
| | `close(ui)` | Release everything: connection, pictures, memory. Called once, after the pane left its tab. |
| | `locked(ui, locked)` | The app locked or unlocked. Drop anything sensitive you show. |
| Workspaces | `save(ui)` | A `SavedPane { kind, data, .. }` to reopen it, or `None` to be left out. Never a secret. |
| | `duplicate(ui)` | Another of the same for "split right / down", or `None` if it can't be split. |
| Its own tools | `actions(ui)` | Entries for the command palette while it is in front. |
| | `act(ui, what)` | Run one of them, a toolbar button (`Api.content-action(id, what)`) or a menu line. |

### What the generic code does for you

- **Tabs and panes**: `ui.add_content_tab(content)` opens a tab. Splitting, dragging a pane to another tab
  or window, swapping panes, focus mode and closing work as for terminals.
- **Close confirmation**: closing a pane, a tab or a window asks your `closing()` question. While the app is
  locked nothing is asked, and a window holding a `Ready` or `dirty()` content is minimised instead of closed.
- **Closing Shellglow**: every way out (the window's close button, Quit in the tray, the lock screen, an update or
  installer) asks one question that counts what would end (`quit.rs`, `Ui::activity`). Each content whose
  `closing()` asks is counted: a remote desktop as a desktop, anything else as a document with unsaved changes.
  Nothing else is needed for a new kind to take part.
- **Workspaces**: "Save workspace" and "restore what was open" call `save()`; opening calls the `Restore`
  function your kind registered. A pane that isn't saved is taken out of the saved layout.
- **Full screen**: `ui.toggle_fullscreen()` shows only the pane in front, without the rail, the tab strip and
  the bar (`Api.fullscreen`). It ends by itself when a terminal comes to the front.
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
| `shellglow_core::shortcuts::Scope` | `Desktop` variant: actions a key-capturing content answers itself. |
| `PaneRow` (`ui/api.slint`) | `kind: string` (empty = terminal) and `desk: DeskData`. A new kind adds its own struct field the same way. |
| `Api` (`ui/api.slint`) | `pane-kind`, `fullscreen`, `content-key`, `content-pointer`, `content-wheel`, `content-action`. |
| `ui/terminal.slint` | The panes loop picks the component by `p.kind`. |

## Adding a kind: an editor document (example only, not implemented)

Nothing below exists in the tree. It shows the five places a new kind touches.

**1. The content** (`crates/shellglow-ui/src/doc.rs`):

```rust
pub const KIND: &str = "document";

pub struct Doc {
    id: Id,
    path: PathBuf,
    text: RefCell<Buffer>,          // the editor component's own type
    changed: Cell<bool>,
}

impl Content for Doc {
    fn id(&self) -> &str { &self.id }
    fn kind(&self) -> &'static str { KIND }
    fn title(&self, _ui: &Ui) -> String {
        let name = self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if self.changed.get() { format!("{name} •") } else { name }
    }
    fn icon(&self) -> &'static str { "file" }

    fn dirty(&self) -> bool { self.changed.get() }
    fn fill(&self, _ui: &Ui, row: &mut PaneRow) {
        row.doc = DocData { lines: self.text.borrow().lines_model(), ..Default::default() };
    }

    // An editor keeps the app's shortcuts: it does not capture keys.
    fn key(&self, ui: &Rc<Ui>, key: &KeyPress<'_>) -> bool {
        let used = key.down && self.text.borrow_mut().type_key(key);
        if used { self.changed.set(true); ui.touch_pane(&self.id); ui.refresh_tabs(); }
        used
    }
    fn clipboard(&self) -> ClipboardUse { ClipboardUse { copy: self.text.borrow().has_selection(), paste: true } }
    fn copy(&self, _ui: &Ui) -> Option<String> { self.text.borrow().selected() }
    fn paste(&self, ui: &Rc<Ui>, text: String) { self.text.borrow_mut().insert(&text); ui.touch_pane(&self.id); }

    fn closing(&self, ui: &Ui) -> Closing {
        if !self.changed.get() { return Closing::Free; }
        Closing::Ask { title: ui.say("doc-close-title", &self.title(ui), ""), text: ui.say("doc-close-text", "", "") }
    }
    fn close(&self, _ui: &Ui) { self.text.borrow_mut().clear(); }

    fn save(&self, _ui: &Ui) -> Option<SavedPane> {
        let mut data = BTreeMap::new();
        data.insert("path".into(), self.path.to_string_lossy().into_owned());
        Some(SavedPane { id: self.id.clone(), kind: KIND.into(), data, ..SavedPane::default() })
    }
    fn actions(&self, ui: &Ui) -> Vec<ContentAction> {
        vec![ContentAction { id: "save", title: ui.say("doc-save", "", ""), icon: "save" }]
    }
    fn act(&self, ui: &Rc<Ui>, what: &str) {
        if what == "save" { /* write the file off the UI thread with ui.attempt(..) */ }
    }
}

fn restore(ui: &Rc<Ui>, saved: &SavedPane) -> Option<Rc<dyn Content>> {
    let path = PathBuf::from(saved.data.get("path")?);
    Doc::open(ui, &path).ok().map(|d| d as Rc<dyn Content>)
}

impl Ui {
    pub fn register_documents(&self) { self.register_content(KIND, restore); }
    pub fn open_document(self: &Rc<Self>, path: &Path) {
        match Doc::open(self, path) {
            Ok(d) => self.add_content_tab(d),
            Err(e) => self.toast_error(&e),
        }
    }
}
```

**2. Register it** once, beside `ui.register_desktops()` in `Ui::start` (`ui.rs`):

```rust
ui.register_documents();
```

**3. Its row data** in `ui/api.slint`: a `DocData` struct, and `doc: DocData` in `PaneRow`.

**4. Its component** (`ui/document.slint`), inside the shared frame:

```slint
import { PaneFrame } from "pane.slint";

export component DocPane inherits PaneFrame {
    keys := FocusScope {
        y: root.head;
        height: root.height - root.head;
        key-pressed(e) => { return Api.content-key(root.data.id, e.text, true, e.repeat, e.modifiers.control, e.modifiers.alt, e.modifiers.shift, e.modifiers.meta) ? accept : reject; }
        focus-changed-event => { Api.focus-changed(root.data.id, self.has-focus); }
        // … the document's lines …
    }
    take-keyboard => { keys.focus(); }
}
```

**5. One line** in the panes loop of `ui/terminal.slint`:

```slint
if p.kind == "document" : DocPane { data: p; alone: Api.panes.length == 1; }
```

That is all. Tabs, splits, drag and drop, close confirmation for unsaved changes, workspace save and
restore, the palette entry for "save", and Copy/Paste from the generic shortcuts come from the code that is
already there.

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
