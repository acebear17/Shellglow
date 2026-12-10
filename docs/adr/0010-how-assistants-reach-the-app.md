# ADR 0010 — How AI programs reach the app

- **Status:** Accepted
- **Date:** 2026-12-04

## Decision
A named pipe (Windows) or socket file (Linux) with an owner-only file that holds its address and a random token. Both sides prove they know the token with a SHA-256 over two fresh random numbers; the token itself is never sent. The file goes away when the app ends. While the app is locked the gate refuses everything.

## Why
A program that only took the address can neither pose as the app nor learn the token. The pipe also gets an access list that lets only its owner in (ADR 0018), so the token is a second wall, not the only one.

## Other option
A local network port, or an access list on the pipe.
