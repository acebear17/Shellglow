<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0038 — Remote desktops (RDP and VNC) in tabs and panes

- **Status:** Accepted
- **Date:** 2026-12-11
- **Relates to:** ADR 0001, ADR 0003, ADR 0004 #1, ADR 0007, ADR 0021 R4, ADR 0033, ADR 0040

## Context

Shellglow shows a VNC screen in a window of its own (`shellglow-core::vnc`, `shellglow-ui::screen`), and starts the system's program for RDP (`mstsc` on Windows, `xfreerdp` on Linux). A remote desktop can't sit in a tab, beside a terminal in a split, or come back with a saved workspace. `ROADMAP.md` listed "Remote desktop (RDP) inside a tab" as not built, waiting for "an RDP engine with a compatible licence, its codecs, and a security review".

## Decision

### 1. One kind of graphical session, behind one interface

`shellglow-core::desktop` holds everything a remote screen needs that doesn't depend on its protocol:

- **`Screen`**: the remote picture (RGBA, row by row), the parts of it that changed since they were last taken (*damage*, merged rectangles), and the pointer's shape. The protocol's task writes into it; the window takes the damage and copies only those rectangles.
- **`Remote`**: what every protocol offers to the session above it: input (`Input`: keys, Unicode text, pointer, wheel, clipboard text, a new size, special key combinations), what its security is (`Security`), and closing.
- **`Desktop`**: one open remote screen, as `Live` is one terminal. It owns the connection's lifecycle: connecting off the UI thread, its state (`Connecting`, `Ready`, `Retrying(n)`, `Ended(why)`, the same `live::State` terminals use), reconnecting with bounded backoff, the time it has been up, and closing. Its `Screen` outlives a reconnect, so the last picture stays while it comes back.
- **`keys`**: one mapping from what the window reports (Slint's key text and modifiers) to an RDP scancode or Unicode character and to an X11 keysym for VNC.

A protocol is an adapter: `desktop::rdp` (new) and the existing `vnc` client. A future graphical protocol adds an adapter and a `Kind`; tabs, panes, workspaces, the toolbar and the palette don't change.

`Core` keeps desktops beside terminal sessions, under the same ids. A tab's layout (`workspace::Node`) holds pane ids without caring which kind each is, so tabs mixing SSH, RDP and VNC need no new layout code. A saved pane already names its host; a host whose protocol is RDP or VNC opens as a desktop again.

### 2. IronRDP is the RDP engine

| | IronRDP (Devolutions) | FreeRDP 3 (C, via FFI) | rdp-rs | Write one |
|---|---|---|---|---|
| Licence | MIT OR Apache-2.0 | Apache-2.0 | MIT | — |
| Language | Rust, no unsafe in the crates Shellglow calls | C; needs `unsafe` FFI outside `shellglow-osbind` (ADR 0021 R9) and a C build on four targets | Rust | — |
| Maintenance | Active; releases every few weeks; used by Devolutions' products | Active | Unmaintained since 2021 | — |
| Security, NLA | TLS and CredSSP/NLA (NTLM through `sspi`; Kerberos when a KDC is reachable) | Complete | No NLA | Years of work |
| Codecs | Bitmap (planar, interleaved, RLE), RemoteFX, NSCodec, QOI; EGFX in progress | Complete, incl. H.264 | Bitmap only | — |
| Channels | Clipboard (text, images, files), display control, audio out, device redirection (drives, printers, smart cards) | Complete | None | — |
| Platforms | Windows, Linux; x86_64 and ARM64 (pure Rust, one C file: zlib for `winscard`) | All | — | — |

IronRDP is the only Rust engine with NLA and current maintenance; FreeRDP would break the rule that unsafe code lives only in `shellglow-osbind` and bring a C library to build and patch on every target. `cargo deny` accepts every crate IronRDP brings (licences and advisories checked on 2026-12-11).

Shellglow uses the crates directly, not `ironrdp-client` (it brings WebSockets and `reqwest` Shellglow doesn't need).

**Which release, and why not the newest.** The table above describes IronRDP as it is today. Shellglow builds an older set that resolves together, each pinned exactly: `ironrdp-connector 0.7.1`, `ironrdp-session 0.7.0`, `ironrdp-graphics 0.6.0`, `ironrdp-pdu 0.6.0`, `ironrdp-core 0.1.5`, `ironrdp-tokio 0.7.0`, `ironrdp-cliprdr 0.4.0`, `ironrdp-displaycontrol 0.4.0`, `ironrdp-dvc 0.4.1`, `ironrdp-svc 0.5.0`, with `picky 7.0.0-rc.17` and `x509-cert 0.2` (to read the server's key for CredSSP). From `ironrdp-connector 0.8` on, IronRDP pins pre-releases of `rsa` and `pkcs1` that can't be in one build with the ones `russh 0.65` pins, and SSH is not negotiable. The newer set is taken when the two agree again; until then this costs what §5 lists (the newer codecs and the gateway crate exist only for the newer set). Each update is reviewed by hand, like the other pre-1.0 crypto crates.

Two things about this set shape the code:

- `connect_finalize` (the CredSSP exchange) returns a future that isn't `Send`. It runs on a blocking thread of the runtime with its own `block_on`, never on the UI thread, and is cancelled with the desktop.
- The connector always writes the user name and password into the Client Info PDU, whatever `autologon` says. That PDU is sent only after TLS is up and the certificate was judged (ADR 0040 §3), so this changes nothing about who can read it; ADR 0040 §9 says so plainly.

Tests use `ironrdp-acceptor 0.7.0` as a dev-dependency: an RDP server inside the test, over TLS, with CredSSP (NTLM) or TLS only, that paints a bitmap and reads input back. `ironrdp-server` can't be used even in tests: it brings `aws-lc-rs`, whose licence set `cargo deny` refuses here.

**What was tested, and what wasn't.** The embedded RDP client is tested against that in-test server only: sign-in with and without NLA, a wrong password, certificate pinning and change, a refused certificate, drawing, keyboard, pointer, loss and reconnection, limits and malformed input. It has **not** been tested in this change against Windows Server, Windows desktop editions, xrdp or GNOME Remote Desktop; no compatibility with any of them is claimed until it is. The embedded VNC client is tested against the in-test RFB server of `shellglow-core::vnc`.

TLS is Shellglow's own (`tokio-rustls` with `ring`, as elsewhere), so certificates are checked the way ADR 0040 says, not the way `ironrdp-tls` does.

### 3. What a remote screen costs, and how it is drawn

- The protocol task decodes into its own image, then copies only the changed rectangle into `Screen`. Nothing waits on the window.
- The window keeps two pixel buffers per desktop pane and copies only the damage of the last two pictures into the one not on screen, then swaps. A 4K desktop that changes a clock copies a few kilobytes, not 33 MB.
- At most one picture per display frame (about 60 a second), coalescing damage meanwhile; none while the pane can't be seen (another tab, another page, a minimised window, the app locked). What was missed is drawn once when it can be seen again.
- Frames are bounded: a protocol event queue of fixed length makes the server wait (VNC asks for the next update only after drawing the last; RDP back-pressure is TCP's), and a screen larger than 8192×8192 is refused.
- The software renderer stays the only renderer shipped (ADR 0021 R4). Nothing here depends on a GPU; a future renderer gets the same `Image`.

#### What was measured

`cargo test --release -p shellglow-core --test budgets` and `cargo test --release -p shellglow-ui the_window_copies -- --nocapture`, on the developer's Windows 11 computer while other builds were running. The server is a VNC server inside the test process sending uncompressed pictures over an in-memory pipe, so these are the costs on Shellglow's side only: decoding, the shared screen, and the window's copy. They include no network, no real server, no compression and no drawing by the display.

| Screen | Whole picture, decoded (median) | 64×64 change (median / p99) | Core picture kept | Window copy: whole / 64×64 |
|---|---|---|---|---|
| 1080p | 0.98 ms (1018 a second) | 12.6 µs / 35 µs | 7.9 MB | 0.45 ms / 1 µs |
| 1440p | 1.83 ms (545 a second) | 12.9 µs / 38 µs | 14.1 MB | 1.0 ms / 1.4 µs |
| 4K | 4.95 ms (202 a second) | 17.7 µs / 34 µs | 31.6 MB | 2.1 ms / 1.5 µs |

- Four 1080p sessions at once: 2.9 ms per whole picture on the slowest (347 a second each).
- Typing in a terminal beside two 1080p sessions drawing whole pictures about 1400 times a second: keystroke to pixels p99 80 µs, against 45 µs alone (budget 8.33 ms).
- The window holds two more copies of each picture, three bytes a pixel, so a desktop pane costs about ten bytes a pixel in all (about 20 MB at 1080p, 80 MB at 4K), whether or not it is on screen.

Not measured, because it needs a real server and a real display: the frame rate and input latency a person sees over a network, CPU use while a real RDP or VNC server animates, and Slint's own drawing of the picture. No claim is made about them.

### 4. Where it is opened

`desktop.client` chooses, for RDP and VNC alike: the embedded client (default) or the system's program. A host can override it (`Global default`, `Embedded`, `System client`). The system client stays as the fallback for what the embedded one lacks (§5). Policy can forbid either (ADR 0040). Embedding another program's window (reparenting) is not done.

### 5. What the embedded RDP client does not do, and why

| Capability | Status | Fallback |
|---|---|---|
| RD Gateway | **Blocked by the library**: `ironrdp-mstsgu` exists only for the newer IronRDP set, which can't be built beside `russh` (§2) | System client |
| Windows integrated sign-in (the current user's ticket) | **Blocked by the library**: `sspi` signs in with a name and password (or a smart card PIN); it can't use the Windows logon session's credentials without them | System client (`mstsc`) |
| Kerberos | Not attempted: NLA signs in with NTLM. A domain that refuses NTLM refuses the embedded client | System client |
| Several monitors in one session | A tab is one viewport | System client with **Use all monitors** |
| H.264 (AVC), EGFX, RemoteFX progressive | Not in the release set Shellglow builds | Bitmap updates; colour depth and quality profiles |
| Dynamic resolution | Through the display control channel when the server offers it; otherwise the session is made again at the new size (bounded: a server that keeps refusing is shown at the size it has) | Fixed size; scaling |
| Keys the operating system keeps for itself (Ctrl+Alt+Del, Win+L, Alt+Tab on some systems) | Never reach Shellglow, so they can't be forwarded as typed | **Send special keys** in the toolbar sends them through the protocol |
| IPv6, SSH jump hosts, SOCKS and HTTP proxies | As for every other session: the stream comes from the same dialer | — |
| Audio playback, microphone, printers, smart cards, drives, files on the clipboard, images on the clipboard | Not implemented in this change (IronRDP has the channels; each needs a platform backend, a review and its own policy key, added together) | System client |

A setting or policy key is added only with the capability it controls.

### Workspace restoration (proposed clarification for #151)

Each pane identifies what the ordinary session opener needs to reopen it. For a saved or managed host,
keep its stable host id and apply current host configuration and policy when opening it. ADR 0040 §18
specifies the desktop case. For a local shell chosen by the person, keep its executable identity and
resolve it through the shell chooser. A request to use the application default remains a distinct choice.
Command lines, environment variables and runtime approvals stay out of workspace records.

Keep the order and layout of surviving panes and tabs, their selection, and titles the person set.
If an entry cannot be reopened, name it in the restore result and open the remaining entries.
Older records containing the ambiguous `"shell":"local"` marker have lost the shell choice. Report the
affected pane through the same recovery path and leave the saved workspace intact.

## Consequences

- One `Desktop` interface: the window, saved workspaces and the palette treat RDP and VNC alike, and the next protocol is an adapter.
- About 100 crates more in the build, most of them small (RustCrypto, `picky`, `sspi`). The release `shellglow.exe` on Windows grew from 85.6 MB (a build of main from before this change) to 92.7 MB, 7.1 MB or 8 %.
- Panes are no longer only terminals. The window's generic code (tabs, splits, focus, closing, workspaces, full screen, the palette) asks a pane's **content** what it is; `docs/dev/workspace-content.md` is that interface, for the next kinds of content to use.
- `Core::open_vnc` and the separate VNC window's code are removed; nothing else used them.
- The separate VNC window goes: a VNC screen opens in a tab, and a tab can still be dragged into a window of its own.
- `ROADMAP.md` moves RDP in a tab to built, and lists what §5 leaves.
