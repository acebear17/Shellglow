# ADR 0014 — System tray

- **Status:** Accepted
- **Date:** 2026-12-04

## Decision
On Windows Shellglow has an icon in the system tray, made with the `tray-icon` crate (MIT or Apache-2.0), whose menu shows the window, opens a terminal or the palette, locks, stops AI access and quits. Closing the main window keeps it running there or quits, as the person chose; the first time they are asked. Otherwise the program ends through Quit, in the tray menu or on the lock screen.

## Why
Connections, forwarding and servers often have to outlive the window. The crate uses Windows' own tray and the menu library Slint already brings along.

