<!-- SPDX-License-Identifier: GPL-3.0-only -->
# Putting the editor in a window

How an application takes in the text editor, the diff viewer and the hex viewer. `crates/shellglow-editor-demo` does all of it in one file (`src/main.rs`): run it with `cargo run -p shellglow-editor-demo [files]`. Why it is built this way is in [ADR 0055](../adr/0055-native-text-editor-and-diff-viewer.md).

## The pieces

- A **provider** reads and writes a document, wherever it is.
- A **session** (`EditorSession`, `DiffSession`, `HexSession`) is one open view. It has no window, so it can be tested without one.
- The **hub** (`editor_hub::Hub`) holds a window's sessions and passes keys, rows and events between them and Slint. It is made by a macro, because Slint makes a window's types inside the crate that compiles it.

Sessions and the hub belong to the window's thread.

## Setting up

**1. Name the two libraries** in the application's build script:

```rust
let libraries = HashMap::from([
    ("shellglow".to_string(), here.join("../shellglow-ui/ui")),
    ("shellglow-editor".to_string(), here.join("../shellglow-editor-ui/ui")),
]);
let config = slint_build::CompilerConfiguration::new().with_library_paths(libraries);
```

`shellglow-ui` itself needs the first one too, pointing at its own `ui` folder: the editor imports the theme and the widgets through it. The application and the editor then share one `Theme`.

**2. Export four globals** from the application's root `.slint`, and put the views where they go:

```slint
import { EditorView, EditorApi } from "@shellglow-editor/editor.slint";
import { DiffView, DiffApi } from "@shellglow-editor/diff.slint";
import { HexView, HexApi } from "@shellglow-editor/hex.slint";
import { EditorColors } from "@shellglow-editor/colors.slint";
export { EditorApi, DiffApi, HexApi, EditorColors }

for e[i] in EditorApi.editors : Rectangle {
    visible: i == root.current;
    if self.visible : EditorView { data: e; init => { self.take-focus(); } }
}
```

`EditorApi.editors`, `DiffApi.diffs` and `HexApi.hexes` list the sessions in the order they were added. Only make the view that is showing.

**3. Bind the window type** and attach a hub:

```rust
mod window {
    slint::include_modules!();
    shellglow_editor_ui::bind_editor!(MainWindow);
}
use window::editor_hub::{Hub, HubEvent};

let hub = Hub::attach(&app);
```

The crate can't `forbid(unsafe_code)`, since Slint's generated code allows some of its own. Use `deny`.

## Opening a document

```rust
let mut session = EditorSession::new(Document::untitled("notes.txt"), SessionOptions::default())
    .ok_or("the font could not be read")?;
session.open(Arc::new(LocalFileProvider::new(path)), OpenOptions::default());
hub.add_editor("notes", session);
```

`open` returns at once and reads on a worker. `SessionEvent::Opened` says when the text is there. The id is the application's own. Reach the session again with `hub.with_editor("notes", |e| …)`, which also brings the window up to date afterwards. Inside it `with_diff` and `with_hex` can be used too, but not another editor. `hub.look_at_editor("notes", |e| …)` only reads: no finished work is taken in and no event is told because of it.

`SessionOptions` has the configuration (`EditorConfig`), the actions, the languages, the language services, the clipboard, the recovery store, and whether the toolbar, status bar and panel are there. Read-only: `OpenOptions { read_only: true, .. }`. Following a log: `e.set_follow(true)`. Text that isn't in a file: `Document::from_text(name, text)`.

When the theme changes, call `hub.recolour()`.

## Document providers

Implement `shellglow_editor::provider::DocumentProvider` for a place documents are kept. Everything in it may block, because sessions call it on a worker. An application that calls one itself, even just `metadata`, does so away from the window's thread.

| Method | Needed | What it does |
|---|---|---|
| `metadata` | yes | Name, location, size, read-only, sensitivity |
| `capabilities` | yes | Which of the rest work. Must answer at once |
| `load` | yes | `Loaded`: the whole document, with its version token |
| `save` | yes | Writes it, and returns the version these bytes are. With `expected`, returns `Conflict` if the stored version is another one or the document is gone |
| `save_as` | | Writes elsewhere, and returns a `SavedCopy`: a provider for the new place, and the version written |
| `check_external_changes` | | Whether it changed elsewhere |
| `read_range` | | Part of it, for the hex viewer and for recognising binary files before reading them whole |
| `read_appended` | | `Appended`: what was added at the end, for following, and the version if that is all there is |

A version token is any text that changes when the document does: an ETag, or a length and hash. A time alone can miss a change. Take the version from the read or the write itself. One looked up afterwards may be someone else's. Messages in errors are shown to the person, so keep document contents out of them.

**Mark what comes from a server `Sensitivity::Sensitive`.** Such a document never gets a recovery copy, and the buffers it is read from and written out of are wiped. The default is `Ordinary`, so this is the provider's duty.

Four come with the crate: `LocalFileProvider`, `MemoryProvider`, `ReadOnlyProvider` (wraps another), and `MockRemoteProvider`, which has delays and failures to test with.

Call `e.check_external()` when the window comes back to the front, or on a timer. If the document changed elsewhere, the session says so and offers what can be done.

## Events

```rust
hub.on_event(|hub, id, event| match event {
    HubEvent::Editor(e) => …,
    HubEvent::Diff(DiffEvent::Changed(side)) => …,
});
```

| Event | What the application does |
|---|---|
| `DirtyChanged(bool)` | Marks the tab. `hub.unsaved()` lists every unsaved editor |
| `TextChanged(version)` | Whatever follows the text, if anything |
| `SaveAsRequested` | Asks for a place, then `e.save_as(provider, location)`, or `e.save_cancelled()` |
| `Saved`, `Opened` | Updates the title |
| `NewRequested`, `OpenRequested` | Makes or asks for a document |
| `CloseRequested` | Takes the editor away: `hub.remove_editor(id)`, then `clear_sensitive()` on what it returns |
| `CloseCancelled` | Stops whatever was waiting for the close, such as quitting |
| `HexRequested(provider)` | Opens a hex viewer instead: the file isn't text |
| `Action(id)` | Runs one of the application's own actions |
| `OpenLocation(location)` | Opens another document at a place |
| `RecoveryChanged { key, status }` | Says so when the status is `NotKept` or `NotRemoved`: see [Recovery copies](#recovery-copies) |

**Saving.** Ctrl+S, the button and `e.save(false)` are the same. The session writes on a worker, and deals with conflicts, failures and characters that can't be encoded itself. It says what went wrong above the text, and "Try again" repeats exactly what failed.

**Closing.** Never just remove an editor, or show another document in it with `set_document`: that drops what isn't saved, and its recovery copy. Call `e.request_close()`. With nothing unsaved, `CloseRequested` comes at once. Otherwise the person is asked first. To quit, do this for each id in `hub.unsaved()`, and keep the window open until the list is empty or `CloseCancelled` comes.

## Toolbar actions

```rust
let mut actions = ActionRegistry::standard();
actions.register(
    Action::new("app.run", "Run", "script")
        .icon("play")
        .in_toolbar()
        .visible_when(|s| s.language == "lua")
        .enabled_when(|s| !s.flag("running")),
    Some("F5"),
);
```

Starting it gives `SessionEvent::Action("app.run")`. `e.set_flag("running", true)` sets a flag that conditions can look at. `set_shortcut`, `set_in_toolbar` and `unregister` change the standard ones. Labels of the application's own actions are the application's to translate. `EditorWords.icon` in `words.slint` has the names icons go by.

## Language services

Implement any of the traits in `shellglow_editor::language` and register it for a language id, or for `ANY_LANGUAGE`:

```rust
let mut services = LanguageServices::new();
services.register_completion("lua", Arc::new(MyCompletion));
services.register_diagnostics("json", Arc::new(JsonDiagnostics));
```

They run on a worker with a snapshot of the text, and an answer about an old version is dropped. Positions are char indexes. `to_lsp_position` and `from_lsp_position` convert. For completion, say in `replace` what the item replaces, up to the cursor. What is typed while the list is open is added to it.

**A scripting API** needs no code, only a catalog that describes it:

```rust
let api = Arc::new(CatalogProvider::with(ApiCatalog::from_json(&json)?));
services.register_completion("lua", api.clone());
services.register_signature("lua", api.clone());
services.register_hover("lua", api);
```

The format is in [`lua-api-catalog.md`](../../crates/shellglow-editor/docs/lua-api-catalog.md), with an example in `crates/shellglow-editor/examples/`. Generate it from the API's own definitions.

**Diagnostics from elsewhere**, such as a script's error: `e.set_diagnostics(vec![Diagnostic { range, severity, message, source, code }])`. They are underlined, listed under Problems and reached with F8. A registered provider for the language replaces them after the next edit.

**Another language's colours:** register a `Language` in a `LanguageRegistry`, as `syntax/languages.rs` does for the built-in ones.

## The output panel

```rust
hub.with_editor(id, |e| {
    e.show_panel(PanelTab::Output);
    e.panel.output.write(OutputKind::Normal, "pieces as they arrive");
    e.panel.output.line(OutputKind::Error, "a whole line");
    e.panel.status = Some(("finished".into(), OutputKind::Status));
});
```

From another thread, go through `slint::invoke_from_event_loop`. The panel keeps the newest lines and drops the oldest. `SessionOptions { panels: false, .. }` leaves it out.

## Comparing

```rust
let session = DiffSession::new(
    DiffSide::read_only("on the server", &theirs),
    DiffSide::editable("here", &mine),
    DiffOptions::default(),
    &EditorConfig::default(),
    "nginx",
    &languages,
    Box::new(SystemClipboard::default()),
);
hub.add_diff("compare", session.ok_or("the font could not be read")?);
```

Changes can be brought into an editable side. `DiffEvent::Changed(side)` says so, and `d.document(side)` has the text, which the application puts where it belongs: a comparison doesn't save.

After an edit or a changed option the comparison is made again. Until it is there (`d.is_current()`), `apply` does nothing, and `hunk_text` and `unified_text` give `None`, since the changes shown may not fit the texts. `unified_text` also gives `None` when a changed line ends in a carriage return alone, which a patch can't write.

To compare with what is saved, open it with `Document::open` on a thread, in the encoding of the document it is compared with. The demo does this (`demo.compare`).

## Bytes

```rust
let s = HexSession::new("program.bin", Arc::new(ProviderBytes(provider)), &EditorConfig::default());
```

It reads only what it shows, so size doesn't matter. It can't edit.

## Recovery copies

Give `SessionOptions::recovery` a `RecoveryStore::new(folder)` to keep unsaved ordinary documents. **The copies are plain text**, which only the person, the system and administrators can read. Tell them first. At start, `store.list()` has what was left, `store.read(&entry)` its text, and `store.discard(&entry.key)` forgets it. Offering them to the person is the application's part.

The key names one open document, not its place, so two untitled documents each have their own. An application that writes copies itself takes `store.ticket(&key)` when it decides to, and passes it to `store.keep` on a thread. A copy that comes after a newer ticket or a discard is not written.

**Tell the person when it doesn't work.** `e.recovery_status()` says how it stands, and `RecoveryChanged` comes with each change. `NotKept` means that what was typed since the last copy is only in memory. `NotRemoved` means that text that was saved or let go of is still on the disk. `e.retry_recovery()` tries again, and so does the next copy or save. After another document is shown, or the editor is gone, use `store.discard(&key)` with the event's key.

## The clipboard

`SessionOptions::clipboard` takes anything that implements `Clipboard`, so the application's own rules hold in the editor too. `set` says whether it worked. When it didn't, Cut takes nothing out, and the person is told.

## Words and translations

The words in the window are in `@tr()`, with translations to European Portuguese, German, French and Spanish in `crates/shellglow-editor-ui/i18n/`. Slint bundles one `.po` file per language, named after the application's crate. So an application that bundles translations adds the editor's entries to its own files. An entry's context is a component's name, such as `EditorWords`. Where the application already has the same context and word, keep one. The demo bundles none and is in English.

Shellglow does this when it is built: `crates/shellglow-ui/build.rs` writes, for each language, the application's file followed by the editor's entries it doesn't have, and gives Slint that folder. So the editor's words are translated here and nowhere else.

After changing words in the editor's `.slint` files, run this in `crates/shellglow-editor-ui` and translate what is new. A test fails until that is done:

```sh
slint-tr-extractor -o i18n/shellglow-editor-ui.pot -d shellglow-editor-ui --package-name Shellglow ui/*.slint
```
