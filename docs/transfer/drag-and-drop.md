# Drag and drop: what core provides, and what remains

The transfer side is in `crates/shellglow-core/src/transfer/dnd.rs`. It has no window, clipboard or input code.

## What core provides

- **`DragPayload`**: what is being dragged and where it came from (`DragOrigin`: another program, a pane of this window, or another connection). `DragPayload::from_local_paths` turns the paths a file manager gives into items, after one look at each. On Unix a backslash in a name stays a part of the name.
- **`describe`**: names, kinds and sizes for the drag image and the question asked on drop. It looks at most once at each item whose size isn't known. It never walks a folder and never reads a file.
- **`prepare_drop`**: once the destination is known, makes one `TransferRequest` for each dragged item. The queue walks folders when it runs them. It refuses:
  - files from other programs when policy forbids them (`DropOptions::allow_external`);
  - a folder dropped into itself or into something inside it, also when the same server was reached another way;
  - a move onto the folder an item is already in.
- **`DropPlan::move_sources`**: for a move, the front end adds the transfers as moves, so each source goes only after its copy is complete.
- **`export_requests`**: the transfers for items dragged *out* of Shellglow, made when the operating system asks for their contents. A file already in the folder is never replaced: the copy gets a free name.

## What exists today in the front end

On Windows and X11, the windowing library (winit) already gives dropped files as `WindowEvent::DroppedFile`, one path at a time (`shellglow-ui/src/main.rs`). On Wayland it doesn't (ADR 0017). These paths can go through `DragPayload::from_local_paths` and `prepare_drop` with no further platform code.

## What remains

| Piece | Notes |
|---|---|
| Drop several files as one drop | winit reports one event for each path. Collecting them into one `DragPayload` is front-end work. |
| Drag between panes and tabs | Pointer handling and a drag image in Slint, ending in `prepare_drop`. Whether Slint 1.19 (the version in `Cargo.lock`) can start or receive drags natively is to be confirmed before designing this. |
| Drag out of Shellglow on Windows | An OLE `IDataObject` with `CFSTR_FILEDESCRIPTORW` and `CFSTR_FILECONTENTS`, giving contents through an `IStream` only when Explorer asks (delayed rendering). It needs COM and unsafe code, so it belongs in `shellglow-osbind` (ADR 0020, ADR 0021 R9) and needs its own ADR. |
| Drag out on X11 | XDND as a source. `XdndDirectSave` lets the target name a folder to write into; a file manager without it would need the files staged in a temporary folder first, which is not lazy and needs the person's agreement for large items. |
| Drag out on Wayland | Depends on the toolkit or the desktop portal. Not started. |
| Policy | `allow_external` must come from the enterprise policy setting for external drag and drop. |

Global input and the clipboard belong to the work on graphical sessions, so platform drag sources should be agreed with it before they are started.
