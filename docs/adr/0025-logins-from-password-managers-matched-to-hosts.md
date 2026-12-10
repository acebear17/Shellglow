<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0025 — Logins from password managers, matched to hosts

- **Status:** Accepted (2026-12-07)
- **Date:** 2026-12-07
- **Relates to:** ADR 0006 (P4, P5, P7), ADR 0015, ADR 0023, ADR 0020, AGENTS.md "Secrets", "MCP and AI access", "Threading"

## Context
A connected password manager only did something when a host already held a reference to one of its items
(`op://…`, `passbolt://…`), typed by hand into the host editor. The maintainer had Passbolt connected, a resource
"web-01" with URI `ssh://192.0.2.215`, and a host at that address asking for a password, and couldn't
see what the integration was for.

## Decision
1. **What a manager lists carries who and where.** `SecretName` gains `username` and `addresses`, filled in from
   the list each manager already gives, at no extra cost: Passbolt's resource details (`username`, v4's `uri`,
   v5's `uris`, decrypted as the names already are), Bitwarden's `bw list items` (`login.username`,
   `login.uris[].uri`) and 1Password's `op item list` (`urls[].href`; a LOGIN item's `additional_information`
   is its user name). Proton Pass's program has no list Shellglow uses (it already refused `list`), so its
   logins aren't matched: a host takes its reference as before, and its settings row says so. The built-in vault
   keeps no addresses. Values are never part of a list.
2. **Matching (`secrets::logins`).** An address is reduced to its host: the scheme (`ssh://`, `https://`), the
   user (`joe@`, up to the last `@`), a path, query or fragment go, and a port is kept apart: a login whose
   address names a port matches only a host reached on that port (22 when the host gives none); `[…]` is unwrapped; a final dot
   goes; an IP address is written as the standard writes it (so `[2001:DB8::1]`, `2001:db8:0:0:0:0:0:1` and
   `2001:db8::1` are one, and a zone `%eth0` is the same address); a host name is compared in lower case. Hosts
   are compared whole: `10.0.0.1` never matches `10.0.0.10`, nor `web.example.com` `example.com`. Logins for
   the host's user name come first, then by name.
3. **Listing (`Secrets::logins`).** The managers that may be used are asked side by side, off the window's
   thread (`spawn_blocking`); one that can't list, or is signed out, adds nothing. What they listed (names only)
   is kept for 60 seconds, never while locked, and is forgotten with the lock, when the managers chosen change
   and when one is forgotten, as values are (ADR 0006 P4); a list that comes back after any of those is used
   once and not kept.
4. **Policy.** Only logins from sources hosts may use are offered (`vault.required_providers`, ADR 0006 P5),
   and only from managers set up and allowed (`vault.providers`); 1Password's and Proton Pass's vault lists
   (P7) still filter what is listed and read.
5. **At sign-in.** When a connection asks who to sign in as (`Question::SignIn`), the engine looks for logins
   for that address and adds them to the question once found (`Pending::logins`); the dialog shows them as
   "From Passbolt: web-01 (deploy)". With exactly one, and the host not yet linked to a manager, it is
   shown first, as the main button. Nothing is used until the person picks one. Picking it answers the question
   through `Core::answer_with_login`: only a login offered for that question is accepted; its password is read
   by the engine through the registry (so it is tracked and hidden from AI access like every value handed out)
   and handed to the connection. It is never put in a window field or shown.
6. **Linking.** A switch under the logins, off by default, links the host to the login picked: the host keeps
   the reference and the user name (never the value), so the next sign-in uses it by itself. Hosts the
   organisation manages aren't linked; a quick-connect host is kept first, as "Remember this sign-in" does.
7. **In the host editor.** A host with no password and no reference offers "Use a login from a password
   manager": the logins for its address, and a search of every login by name. Picking one fills the reference
   (and the user name when empty); saving keeps it, as a typed reference would be.
8. **Saying what it does.** The password managers page starts with: "Shellglow can sign in to your hosts with
   logins kept in your password managers: matching logins are offered when you connect, and a host can be
   linked to one." A ready manager's row says its logins are offered when connecting (Proton Pass's: give a
   host its reference).

## Consequences
- Nothing new is written to disk: a host keeps a reference, as before. Names, user names and addresses live in
  memory for at most a minute and go with the lock; they never reach AI access (questions aren't offered there).
- A list costs what it did when picking from it by hand: one Bitwarden or 1Password program run, or one
  Passbolt list (whose v5 names were already decrypted).
- No new dependency, protocol, storage format or policy key.

## Amendments

### A1 — Finding Proton Pass's program where its installer puts it (2026-12-09)
Proton's Windows installer (`install.ps1`) puts `pass-cli.exe` in `%LOCALAPPDATA%\Programs\ProtonPass` and adds
that folder to the *user* PATH saved in the registry, which a Shellglow already running doesn't inherit. The
runner looked in `Programs\pass-cli` and the inherited PATH only, so a freshly installed program read as "not
installed". On Windows the runner now also searches, after the inherited PATH: the PATH saved for the user
(`HKCU\Environment\Path`) and for the computer (`HKLM\…\Session Manager\Environment\Path`), with `%NAME%` expanded
and unknown names or relative folders dropped; and each program's own install folders (`INSTALL_FOLDERS`:
`ProtonPass` for `pass-cli`). Only absolute folders are searched, never Shellglow's own folder or the current
one, as before. On Linux and macOS, `install.sh` uses `~/.local/bin` or `/usr/local/bin`, already searched.

### A2 — Offering Proton's installer for pass-cli (2026-12-09)
When Proton Pass is switched on and its program isn't found, the managers page offers "Install", and switching it
on in that state opens the dialog once. The dialog explains what pass-cli is for, links to Proton's installation
page (`https://protonpass.github.io/pass-cli/get-started/installation/`), and shows Proton's own command for this
kind of computer, exactly as that page gives it, with a button to copy it:
- Windows: `Invoke-WebRequest -Uri https://proton.me/download/pass-cli/install.ps1 -OutFile install.ps1; .\install.ps1`
- Linux and macOS: `curl -fsSL https://proton.me/download/pass-cli/install.sh | bash`

"Install it for me" asks first (saying it downloads and runs Proton's installer from proton.me), then opens a new
local terminal tab running that command: Windows PowerShell from System32 with `-NoProfile -ExecutionPolicy Bypass`
(the default policy refuses `.\install.ps1`; Bypass applies to that one process only, never saved), or the
person's first non-WSL shell elsewhere, as a login shell. The tab is an ordinary visible session: the person sees
every line, can answer or stop it, and nothing runs hidden or in the background. When the tab ends the program is
looked for again and the dialog says whether it was found; "Check again" does the same at any time.

**Trust.** The installer is Proton's, fetched over HTTPS from proton.me at the moment the person asks; Shellglow
pins no hash or version of it, because Proton changes it with each release and a pinned hash would only break the
button, not add trust beyond the HTTPS origin the person already trusts with their passwords. Shellglow runs
nothing of it unasked: no download, check or run happens without the confirmed button, and never from AI access
(this is a window action only, not an MCP tool). Secret handling is unchanged: the installer gets no secret, and
pass-cli is then used exactly as before.

**Policy.** `secrets.allow_installers` (bool, default true, not shown in Settings): off hides "Install it for me"
(the explanation, link and copyable command stay). The button is also hidden where policy forbids local shells,
since it runs one.

Consequences: one new policy key; no new dependency, storage format or protocol.
