# Roadmap

What Shellglow doesn't do yet, what it offers in the meantime, and what each item needs. Nothing here has a date. Ideas and offers of help are welcome in [GitHub issues](https://github.com/acebear17/Shellglow/issues).

## Next

| Item | Today | What it needs |
|---|---|---|
| **Bitwarden without installing `bw` by hand** | **Get the program** in the Bitwarden dialog opens Bitwarden's download page | Download `bw` the first time Bitwarden is switched on, from Bitwarden's GitHub release, checked against a SHA-256 pinned in Shellglow's source, kept in Shellglow's data folder and never run while the switch is off. It is not bundled in the installer: it is larger than Shellglow itself |
| **A native Bitwarden client** | Shellglow drives `bw` | A Rust client for Bitwarden's identity and sync API and its vault encryption |
| **Code signing** | The Windows installer is unsigned, so Windows warns when it is opened. The programs in it and in the portable zip are unsigned too ([what Windows does with them](docs/install/windows.md#what-windows-does-with-an-unsigned-program)). The `.deb` and the `.rpm` carry no signature of their own. The Mac app is signed ad hoc, with no Developer ID or notarization: macOS asks the person to allow it once, and the keychain asks for the login password after each update (ADR 0067). Every package and archive the project publishes with a release is listed in the signed `SHA256SUMS` (the source archives GitHub adds aren't), and updates are checked against it (ADR 0019) | A code-signing certificate, and an Apple Developer ID with notarization, chosen in their own ADR. A new certificate doesn't end SmartScreen's warning at once. For the `.deb` and the `.rpm`, the project's own signature, and before it a way for openSUSE to have the key: there `zypper` refuses a signed file whose key the computer doesn't have |
| **What macOS doesn't have yet** | The Mac app (ADR 0067) has no contained script worker (imported scripts don't run), no opening from Finder, no folder following in local shells, no hardware, ports or network-scan tools, no Option as Meta ([the list](docs/install/macos.md#what-isnt-on-macos-yet)) | Each needs macOS's own way: a sandbox for the worker, Apple Events for files and links, `proc_pidinfo` for the folder and IOKit for hardware and ports |
| **`security.txt` on the website** | Security reports go through the repository's Security tab (SECURITY.md). There is no website yet | The website, serving `/.well-known/security.txt` (RFC 9116) that points to the Security tab and SECURITY.md, with an `Expires` date renewed each year |
| **Online status through jump hosts** | Hosts behind a jump host or proxy show as unknown (ADR 0028) | Checking them through the jump host |
| **Lua scripts: schedules, past runs and open terminals** | The **Scripts** page keeps Lua scripts, and each runs from its own tab after asking for what it needs (ADR 0049). A script can't be set to run at a time, finished runs aren't listed anywhere, a script can't use a terminal that is already open, its file copies don't go through the transfer queue, and what the engine itself says is in English only. On macOS an imported script doesn't run | A screen for schedules and one for past runs: the engine keeps both. A way to choose open terminals for a run, and the mark on a terminal a script is using. An adapter that hands a script's copies to the transfer queue. Translatable engine messages. A contained worker on macOS ([what is left](docs/scripting/implementation-plan.md#left-to-do)) |
| **The built-in text editor and comparison** | Files here and on servers open in tabs: to edit, to compare side by side, or to see their bytes (ADR 0055, proposed). Text that isn't saved is lost if Shellglow stops unexpectedly, and **Save as** saves on this computer only | Accepting ADR 0055. Keeping unsaved text safely between runs, which needs encrypted storage and its own ADR. Saving under another name on the same server. Using the editor for snippets ([how it is embedded](docs/editor/embedding.md)) |
| **Checked and scheduled transfers** | Transfers are copied and resumed safely, but the app can't show whether a copy was checked or start one later. The engine does both (ADR 0052, ADR 0053) | Showing each file's check in the transfer list, and a way to choose when a transfer starts |
| **The Skia renderer** | The software renderer is the only one shipped | Running the evaluation in ADR 0021 R4 on every reference machine; Skia ships only if it passes every gate |

## Later

| Item | Today | What it needs |
|---|---|---|
| **A second release key, kept offline** | The app trusts one release key. If it leaks, installed copies move to a new key through one last release signed with the old one ([handling-reports.md](docs/security/handling-reports.md#the-release-signing-key)) | An ADR for a second public key built into the app, whose private half never reaches CI, able to name the next release key |
| **Encrypted sync** to storage the person owns, and sharing between devices | Sharing through exported files that hold no secrets | Accepting [ADR 0068](docs/adr/0068-encrypted-sync-through-a-folder-the-person-owns.md) (proposed), which first needs its protocol written out in full and a model of it checked: sealed files in a folder the person already syncs, with the vault staying on each computer, and each device paired once |
| **Gesture-driven motion** for dragging tabs and sheets | Motion uses Slint `animate` with the motion tokens | A small Rust-side spring that sets a Slint property each frame, within the motion rules of ADR 0001 #6 |
| **AI access without the window open** | AI programs need the app running, because approvals need a visible window (ADR 0003 #6) | A headless mode and a separate file of pre-approved permissions |
| **Codex through `codex app-server`** | AI Assist calls `codex exec` (ADR 0032) | `codex app-server` marked stable, which would also fill the model list |
| **Keeper** | — | A small Rust client on `ring`, with its configuration kept in the vault and set up by pasting a one-time token. Keeper's Secrets Manager is for Business accounts set up by an administrator |
| **LastPass** | — | A LastPass API that can read a vault. Today's public API only manages users |
| **What only the system's `ssh` can do, in Shellglow's own engine** | Kerberos (GSSAPI), smart cards (PKCS#11), hardware security keys, `BindAddress`, `BindInterface` and `Tunnel` are kept from an OpenSSH config, not applied. Hardware keys held by an SSH agent work | Each added to the native engine, the long-term way chosen in ADR 0046: platform code in `shellglow-osbind` (SSPI and GSSAPI, PKCS#11, FIDO2, tun devices), support in the SSH library, and an ADR for each new dependency |
| **Flathub** | A Flatpak bundle in each release, made from the `.deb`'s programs (ADR 0017 item 6) | The manifest building from source, with every crate's source listed, and Flathub's review |
| **Policy templates in more languages** | ADML is en-US only, the only language Intune accepts for custom import | Translations of the policy text |

## Not built, with what to use instead

| Feature | Use instead | What building it would take |
|---|---|---|
| **RDP through a Remote Desktop Gateway**, Kerberos and Windows integrated sign-in in a tab | The embedded RDP client signs in with a name and password over NLA (NTLM). For the rest, set the host to **System client** (`mstsc`, `xfreerdp`) | An IronRDP release that builds beside the SSH library with its gateway crate, and Kerberos or SSPI credentials in `sspi` (ADR 0038 §5) |
| **Sound, printers, drives, smart cards, and files or pictures on the clipboard** in an embedded remote desktop | The clipboard carries text only, and no device is shared. The system client shares them | A platform backend, a review and a policy key for each one (ADR 0038 §5, ADR 0040) |
| **Several monitors in one embedded remote desktop**, H.264 and RemoteFX progressive graphics | A tab is one screen, drawn from bitmap updates. **Use all monitors** applies to the system client | Monitor layout in the workspace, and codecs in the IronRDP release Shellglow builds |
| **A bundled X server**, XDMCP in a tab, OpenGL options | X11 is forwarded to an X server you install, guarded by a fresh cookie (ADR 0007 R6) | An ADR on its licence and maintenance |
| **A built-in Mosh client** | The installed `mosh` client runs in a terminal (through WSL on Windows) | The State Synchronization Protocol, written and reviewed |
| **Accounts, teams, SSO, a mobile app, shared live sessions** | Exported files that hold no secrets | Servers to run, accounts and legal terms |
| **Biometric keys, ML-DSA** | Any SSH agent works, so keys held by an agent do too. Hybrid ML-KEM key exchange works | Platform APIs (Windows Hello) in `shellglow-osbind`, and support in the SSH library |
| **Built-in Unix tools and a package manager on Windows** | WSL, Git Bash and PowerShell | A Unix environment shipped and maintained with Shellglow |
| **AI chat and text-to-command** | AI programs connect through AI access (ADR 0003); AI Assist gives inline suggestions (ADR 0032) | A model provider chosen by the person, with its key in the vault |
| **Packet capture** | — | A capture driver whose licence allows bundling |

## Not planned

| Item | Why |
|---|---|
| **1Password through its SDK** | Its core is a closed WebAssembly blob, desktop sign-in loads a proprietary library, and its terms forbid redistribution. None of that can be part of a GPL-3.0-only program. Shellglow keeps using `op`, which can't be bundled for the same reason |
| **Bitwarden's Secrets Manager SDK** | Its licence forbids redistribution, and it is for machine secrets, not a person's vault |
| **NFS and VNC servers** | Large, and risky to expose |
| **Graphical macros, a screensaver, games** | No purpose in an SSH and terminal workspace (`docs/design-principles.md` §1) |
