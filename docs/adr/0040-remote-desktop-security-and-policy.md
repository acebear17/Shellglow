<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0040 — Remote desktops: certificates, sign-in, clipboard and policy

- **Status:** Accepted
- **Date:** 2026-12-11
- **Relates to:** ADR 0004, ADR 0006, ADR 0020, ADR 0025, ADR 0038

## Context

ADR 0038 brings RDP into a tab and moves VNC there. A remote desktop sees what is typed, can read and write the clipboard, and signs in with a password. This ADR says how each is guarded, and what an organisation can enforce.

## Decision

### Certificates (RDP)

1. RDP always runs over TLS. Standard RDP Security (RC4) is never offered.
2. A certificate the operating system trusts for the host's name is accepted.
3. Otherwise (the usual self-signed RDP certificate) its SHA-256 fingerprint is checked against the known hosts, as SSH keys are (`KnownHosts`, kind `rdp-tls`, keyed by host and port). The check happens **after the TLS handshake and before CredSSP**, so no credential has been sent: an unknown certificate asks the person (`Question::HostKey`, showing the fingerprint); a **changed** one asks again, showing the old and new fingerprints, with the same warning as a changed SSH key. Nothing is trusted silently.
4. `desktop.require_certificate_verification` (policy) turns (3) off: only certificates the operating system trusts are accepted.
5. The toolbar's **Connection info** shows the protocol, the TLS version, whether NLA was used, and the certificate's fingerprint.

### Sign-in

6. NLA (CredSSP) is offered first; TLS with the server's own sign-in screen is offered too, unless `desktop.rdp_require_nla` (policy) is on, which refuses servers that can't do NLA.
7. Credentials come from the host's sign-in as for SSH: the vault, a password manager (ADR 0006, 0025), or a question asked when connecting. A domain is a host setting (`DOMAIN\user` and `user@domain` are understood too).
8. `desktop.allow_saved_passwords` (policy) off: a remote desktop never uses a saved password and always asks, and the question doesn't offer to keep it.
9. A password is never on a command line, in a setting, a log, a crash report, a saved workspace or an export. IronRDP keeps the password it is handed in a plain `String` for the length of the sign-in; Shellglow hands it over only when connecting and drops its copy, zeroised, afterwards. The system client is started without a password. A name and password typed for a desktop are kept in memory with that desktop, so connecting again doesn't ask, and go when it closes or Shellglow locks the vault.
9a. The RDP library writes the name and password into the Client Info PDU even when NLA already signed in (ADR 0038 §2). That PDU travels inside TLS, after the certificate was judged by §2–§4; it is never sent to a server whose certificate was refused, and never before TLS. With NLA the server already proved it holds the certificate's key before any of this is sent.
9b. A sign-in the server refuses is asked for again, never retried with the same password; `Cancel` ends the session. Automatic reconnection never re-sends a password to a server whose certificate changed: the change is asked about first, as in §3.

### Encryption (VNC)

10. A VNC session is **Encrypted** (VeNCrypt with a certificate the system trusts), **Tunnelled** (through an SSH jump host: encrypted to that host, in the open from there), or **Not encrypted**. The pane shows which, always; an unencrypted one is never shown with a lock, and asks before anything is seen or typed, as today.
11. `desktop.require_encryption` (policy) refuses unencrypted VNC; a tunnelled session counts as encrypted for it. RDP is always encrypted.

### Clipboard and devices

12. Clipboard sharing is **off** by default: `desktop.clipboard` chooses off, to the remote computer, from it, or both, and a host or the toolbar can change it for one session within what policy allows. `desktop.allow_clipboard` (policy) off removes it entirely; a `desktop.clipboard` fixed by policy is the most any session can have (a session may still choose less).
13. Text only, at most 1 MiB at a time. Text from the remote computer reaches the local clipboard only while sharing allows it, never while Shellglow is locked, and a toast says so.
14. No device is redirected: no drives, printers, smart cards, microphone or sound (ADR 0038 §5). When one is added, it comes with its own `desktop.allow_*` key, off by default.

### Input

15. While a remote desktop has the keyboard, the pane shows it and Shellglow's own shortcuts go to the remote computer, except the desktop's own three (ADR 0033): `desktop.release_input` (Ctrl+Alt+Home by default), which always gives the keyboard back, `desktop.fullscreen` (Ctrl+Alt+Enter) and `desktop.ctrl_alt_del` (Ctrl+Alt+End). A desktop that only shows (view-only, or not connected) keeps no keys. Keys held on the remote computer are let go when the pane loses the keyboard, when it is locked and when it closes. Typing is never broadcast to remote desktops.
16. Ctrl+Alt+Del is sent through the protocol from the toolbar; the local system never sees it.

### When it closes or Shellglow locks

17. Closing a desktop zeroes its picture in memory and drops the window's copies. Locking stops drawing every desktop and empties the window's copies; nothing is sent to a remote desktop while locked, and clipboard text from it is not taken. The session itself stays connected behind the lock, as terminals do, and is drawn again once the person is back.
18. A saved workspace keeps, of a desktop, only which host it was. Disconnecting from the toolbar ends the session and keeps the pane; it is not connected again by itself.

### Policy keys

| Key | Default | What it enforces |
|---|---|---|
| `desktop.allow_embedded_rdp` | true | RDP in a tab |
| `desktop.allow_embedded_vnc` | true | VNC in a tab |
| `desktop.allow_external_clients` | true | Starting the system's RDP or VNC program |
| `desktop.client` | embedded | Where RDP and VNC open, unless a host says otherwise |
| `desktop.require_encryption` | false | §11 |
| `desktop.rdp_require_nla` | false | §6 |
| `desktop.require_certificate_verification` | false | §4 |
| `desktop.allow_clipboard` | true | §12 |
| `desktop.clipboard` | off | §12 |
| `desktop.allow_saved_passwords` | true | §8 |

The remaining `desktop.*` keys are about the picture and the connection and can be enforced like any setting: `desktop.scaling`, `desktop.resolution`, `desktop.auto_reconnect`, `desktop.connect_timeout_seconds`, `desktop.confirm_close`, `desktop.keep_windows_key_local`, `desktop.rdp_color_depth`, `desktop.rdp_quality`, `desktop.vnc_color_depth`, `desktop.vnc_encoding`. A host's own choice of one of them is ignored while policy fixes it.

`sessions.disable_rdp`, `sessions.disable_vnc` and `sessions.allowed_protocols` keep blocking both clients. Keys for drives, files, audio, microphone, printers, smart cards and recording are not added until those exist: a key that controls nothing would tell an administrator something that isn't so.

## Consequences

- A changed RDP certificate is a security event, listed in `SECURITY.md`.
- The system's program, when policy allows it, is outside these rules: Shellglow starts it with an address and nothing else, and can't see or limit what it redirects. `desktop.allow_external_clients` off is how an organisation keeps every remote desktop under them.
- The VNC clipboard follows `desktop.clipboard` instead of `terminal.osc52_clipboard`; it is now off by default.
