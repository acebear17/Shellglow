# ADR 0014 — System tray

- **Status:** Accepted
- **Date:** 2026-12-04

## Decision
Shellglow has an icon in the system tray, on Windows and on Linux alike, whose menu shows the window, opens a terminal or the palette, locks, stops AI access and quits. Closing the main window keeps it running there or quits, as the person chose; the first time they are asked. Otherwise the program ends through Quit, in the tray menu or on the lock screen.

On Windows it is made with the `tray-icon` crate (MIT or Apache-2.0). On Linux it is a StatusNotifierItem over D-Bus, made with the `ksni` crate (Unlicense), since `tray-icon` needs GTK there. A Linux desktop may have no tray, or lose it while Shellglow runs: without one, closing the window quits, and a window that was left in a tray that went away is shown again after ten seconds.

## Why
Connections, forwarding and servers often have to outlive the window. The crate uses Windows' own tray and the menu library Slint already brings along.

