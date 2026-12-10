# ADR 0012 — Files opened outside

- **Status:** Accepted
- **Date:** 2026-12-04

## Decision
Files open with the system's own program. Scripts open in a plain editor and programs aren't opened at all; the lists are in `launch.rs`. A dropped file's name is typed only into a local shell, quoted, and through the same checks as pasted text.

## Why
A file on a server must not run on this computer because it was double-clicked.

## Other option
Always ask.
