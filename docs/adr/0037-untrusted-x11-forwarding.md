<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0037 — Untrusted X11 forwarding as a choice

- **Status:** Accepted (2026-12-11)
- **Date:** 2026-12-11
- **Relates to:** ADR 0007 R6 (X11 on Windows), issue #5

## Context

Forwarded X11 programs are trusted by the X server: a server that forwards them can read other windows and
keystrokes on this computer. The X11 SECURITY extension limits "untrusted" programs. Not every X server has it,
and some programs fail under it.

## Decision

A host, a folder or the `ssh.x11_untrusted` setting can ask for untrusted forwarding. It is off by default;
trusted stays the default. A host that asks for it keeps it, and an organisation can require it.

For an untrusted connection Shellglow runs `xauth generate <display> MIT-MAGIC-COOKIE-1 untrusted timeout 60`
into a new file in a folder only this account can read (mode 0700 on Linux; on Windows an access list of this
account, the system and administrators, inheriting nothing), reads the cookie and takes that file away at once: it
is removed, or emptied if it can't be removed, and a cookie whose file can be neither is not used. The folder,
empty by then, is removed afterwards as far as the system allows; one that can't be removed is left behind with
no cookie in it. It does this once before asking the server to forward, and again for each X11 program that
connects, so a cookie is never used after the X server has forgotten it. The server still sees only Shellglow's
made-up cookie.

If this fails for any reason (no xauth, no X server, no SECURITY extension), nothing is forwarded and the person
is told why. Shellglow never falls back to the trusted cookie or to a connection without one.

That is the rule for setting up. Once forwarding is on, one later X11 program can still be turned away on its own:
no cookie can be made for it, or the X server has gone. Only that program's channel closes, and the person is told
so (not that forwarding is off); programs already connected carry on under the cookies they have, and the next
program is tried again. A folder's choice is part of what a host inherits, and an explicit choice on a host,
either way, beats a setting. Importing a file keeps a folder's untrusted choice with each host it adds, also when
the file's folder is merged into one of the person's own, whose settings are left as they are.

xauth is a program already on the computer, found on the PATH or, on Windows, in the VcXsrv or Xming folder.
Nothing is bundled and no dependency is added.

## Alternatives and consequences

Untrusted by default, as OpenSSH's `ForwardX11Trusted no`, would break programs that work today. Asking for the
authorization over the X protocol from Shellglow itself would avoid xauth but means writing an X client.

The short-lived untrusted cookie is on disk for the moment xauth runs. An SSH configuration's
`ForwardX11Trusted no` is imported and exported. An older Shellglow ignores the choice and forwards as trusted.
The restriction is the X server's: Shellglow can't check how well it enforces it.
