# ADR 0014 — System tray

- **Status:** Accepted
- **Date:** 2026-12-04
- **Amended:** 2026-12-19 — macOS, in the menu bar. 2026-12-20 — the Dock's Quit, logging out, restarting and shutting down go through Quit.

## Decision
Shellglow has an icon in the system tray, on Windows, macOS and Linux alike, whose menu shows the window, opens a terminal or the palette, locks, stops AI access and quits. Closing the main window keeps it running there or quits, as the person chose; the first time they are asked. Otherwise the program ends through Quit, in the tray menu, on the lock screen or, on macOS, in the app menu or the Dock's menu, or when the person logs out, restarts or shuts down (ADR 0067).

On Windows it is made with the `tray-icon` crate (MIT or Apache-2.0). On Linux it is a StatusNotifierItem over D-Bus, made with the `ksni` crate (Unlicense), since `tray-icon` needs GTK there. A Linux desktop may have no tray, or lose it while Shellglow runs: without one, closing the window quits, and a window that was left in a tray that went away is shown again after ten seconds.

On macOS the tray is the menu bar, and the icon is an item there, made with `tray-icon` too. It is the logo in one colour, without its background tile, so the menu bar draws it light or dark to match itself, and any click opens the menu, as with the system's own items. AppKit takes the item only once the event loop runs, so it is made from there; until then there is no tray to leave the window in. Words that speak of the tray say "menu bar" on a Mac.

## Why
Connections, forwarding and servers often have to outlive the window. The crate uses Windows' and macOS's own trays, and `muda`, the menu library Slint uses too (each in its own version).

