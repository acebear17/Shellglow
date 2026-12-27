<!-- SPDX-License-Identifier: GPL-3.0-only -->
# Threat model

What Shellglow protects, from whom, how, and what it leaves open. It is a summary: each section points to the decision (ADR) that has the detail. To report a way around any of this, see [SECURITY.md](../SECURITY.md).

Shellglow has had no independent security audit. The project's own review of 0.1.0 is in [audit-0.1.0.md](audit-0.1.0.md).

## What is protected

| Asset | Where it lives |
|---|---|
| Passwords, private keys, passphrases, password-manager sign-ins | The vault file, encrypted and tied to the signed-in OS user (ADR 0020). Hosts hold references to secrets, never the secrets themselves |
| The servers a person reaches | Host keys and remote-desktop certificates in Shellglow's known hosts |
| This computer | What servers, AI programs, scripts and downloaded updates are allowed to do on it |
| Shellglow itself | The releases and updates the project publishes |
| What a person sees and types in a session | The terminal, remote desktops, the clipboard |

## Who it defends against

| Attacker | In scope |
|---|---|
| Someone on the network between Shellglow and a server | Yes |
| A server that is hostile or has been taken over | Yes: what it sends is data, never instructions |
| An AI program the person connected | Yes: it gets only what its rules allow |
| Another account on the same computer | Yes |
| Someone who copies the vault file, or a backup of it | Yes |
| Someone who gets into the GitHub project, or the path to a download | Yes, for updates installed from inside the app |
| Someone holding the unlocked computer while Shellglow is open | Partly: the vault locks after a time without use, and with a PIN or master password |

## Out of scope

- **Malware running as the same user.** It can read Shellglow's memory, change its settings and programs, or log keys. No desktop app can stop that; Shellglow doesn't claim to.
- **An administrator or root on this computer.** They can do anything the user can, and more.
- **A server's own security.** Shellglow checks it is talking to the right server, not that the server is safe to use.
- **The password managers' own programs** (`op`, `pass-cli`, `bw`). Shellglow runs the copy the person installed (ADR 0006).
- **AI providers' handling of data** that the person chose to send them (see [AI Assist](#ai-assist)).

## Threats and defences

### The vault

| Threat | Defence |
|---|---|
| Vault file copied to another machine or account | Its password slot also needs a secret kept by the OS for this user: DPAPI on Windows; the login keychain on macOS; `systemd-creds --user` or the Secret Service on Linux. The password alone doesn't open it (ADR 0020 D4) |
| Guessing the master password offline | Argon2id with RFC 9106 parameters: 2 GiB by default, or the second option (64 MiB) on a computer with less than 8 GiB of memory or when policy `vault.kdf_profile` asks for it; 256-bit keys throughout (ADR 0020 D3) |
| Tampered vault file, or a partitioning-oracle attack | XChaCha20-Poly1305, with an HMAC-SHA-512 key commitment checked before anything is decrypted (ADR 0020 D3) |
| Tricking Shellglow into opening another user's vault | The path comes from the effective user, never `$HOME`. Owner, permissions and an owner tag are checked before any prompt; another account's vault is refused without asking for its password (ADR 0020 D1, D5) |
| Guessing a short PIN | The PIN is a key slot in the vault and wrong tries are counted. By default the master password comes first each time Shellglow starts (`vault.pin_first_open`) (ADR 0027) |
| Secrets leaking through files | Secrets stay in zeroised memory while in use. They are never written to the database, logs, crash reports, exports, command lines or AI responses (AGENTS.md "Secrets") |

What is left open:

- **The recovery code bypasses the user binding** on purpose, for a lost profile or a new PC. Policy `vault.allow_recovery_code` can forbid it (ADR 0020 D5b).
- **Unlocking with the OS account** is off by default. Once turned on, whoever can use the account can open the vault at start (ADR 0064). Policy `vault.allow_os_unlock` can forbid it.
- **On Linux without `systemd-creds --user` or a Secret Service**, a vault isn't created unless policy turns `vault.require_user_binding` off. If it does, the vault shows a warning that it isn't tied to the account.
- **A PIN that also opens Shellglow at start** (`vault.pin_first_open` turned off) keeps a `vault.pin` file beside the vault. Someone who can act as the account and copies that file can try PINs against it without limit (ADR 0027).
- **Locking the computer doesn't lock the vault yet**; it locks after the idle time. ADR 0058 (proposed) would change that.

### Connections to servers

| Threat | Defence |
|---|---|
| Someone posing as an SSH server | Host keys are checked against known hosts. A changed key is never accepted silently, and the question about it shows the old fingerprint next to the new one. A new key is asked about too, unless **Unknown host keys** (`ssh.strict_host_keys`) is set to accept new servers or to refuse them |
| Someone posing as an RDP server | TLS always; Standard RDP Security (RC4) is never offered. An untrusted certificate is checked by its fingerprint after the TLS handshake and before CredSSP, so no credential has been sent. Automatic reconnection never sends a password to a server whose certificate changed (ADR 0040) |
| An unencrypted VNC session mistaken for a safe one | Each VNC pane always shows Encrypted, Tunnelled or Not encrypted, and an unencrypted one never shows a lock. Policy `desktop.require_encryption` refuses it (ADR 0040 §10–11) |
| A server reading the local clipboard | A terminal may put text on the clipboard (OSC 52), never read it. Remote desktops share the clipboard only when turned on, text only, and never while Shellglow is locked (ADR 0040 §12–13) |
| A server reaching local files or devices through a remote desktop | The built-in client shares no drive, printer, smart card, microphone or sound (ADR 0040 §14) |
| An X11 program snooping on the local display | Untrusted forwarding can be chosen per host or required by policy. Its cookie is made fresh and short-lived, and Shellglow never falls back to the trusted one (ADR 0041) |
| A server getting a file run on this computer | A file opened from the Files page opens in a Shellglow tab and is never run (`editor.open_files`, on by default). **Open in another program**, or that setting turned off, uses the system program: scripts open in a plain editor, and programs aren't opened at all (ADR 0012) |
| A folder's name that a shell would run as a command | **Change Directory Here** writes the name so that the shell reads it as text only, or refuses it. It runs the command only in a shell that is seen to wait at an empty prompt. Where a line only looks like one, the person can have the command typed without its Enter, and send it themselves (ADR 0065) |
| Weak or future-broken key exchange | Hybrid ML-KEM key exchange is offered for SSH (`ssh.post_quantum`) |
| A server using the local SSH agent | Agent forwarding is off by default (`ssh.agent_forwarding`) |
| A port forward reachable from other computers | Forwards listen only on loopback (on the server, for a remote forward) unless `forwarding.allow_non_loopback_bind` is turned on |
| An imported SSH config starting a program here | A `ProxyCommand` is shown before the host is imported. Policy `ssh_config.local_commands` can forbid such programs |

What is left open:

- **The remote desktop rules above are for the built-in client.** A host can be set to open in the system's own program instead (`desktop.allow_external_clients`, on by default), which may share drives, printers and the clipboard. Shellglow can't see or limit that (ADR 0040).
- **An unencrypted VNC session signs in before the warning.** Shellglow asks before it shows the screen or sends anything typed, but by then someone on the network can work out the VNC password. `desktop.require_encryption` refuses such a server before any password is sent.
- **Unencrypted or weak client connections** stay possible when chosen: Telnet, Rlogin, FTP without TLS, S3 or WebDAV over `http://`, and **Allow old algorithms** for an SSH host.
- **Copies edited in another program** sit unencrypted in the `editing` folder of Shellglow's data folder until the edit is closed, and survive a crash.
- **IronRDP holds the password in a plain `String`** for the length of the sign-in; Shellglow zeroises its own copy (ADR 0040 §9).
- **A tunnelled VNC session is unencrypted from the jump host on**, and the pane says so.
- **A folder's name can come into a command that was begun.** Where a shell's prompt for further lines looks just like its first one, **Change Directory Here** can't tell them apart, and its line becomes part of that command. If that runs what it gets, as `ssh web "` does, part of the name can run in some shells (ADR 0065).
- **Session logs**, when turned on, write terminal output to disk unencrypted. Text typed with echo off isn't in them. Policy `terminal.log_output` can force them off.

### AI access

AI programs reach Shellglow only when the person turns AI access on. It is off by default (ADR 0003, 0010, 0016).

| Threat | Defence |
|---|---|
| Another program or account using the AI endpoint | A named pipe (Windows) or socket (Linux and macOS) only this account can open (ADR 0018). The client must also prove it knows a per-run token, which is never sent (ADR 0010) |
| An AI program doing more than allowed | Every call passes through `Permissions`: scope, tool, mode, command and path rules, expiry and a kill switch. Policy can only tighten them (AGENTS.md "MCP and AI access", ADR 0037) |
| Hiding a denied command inside another one | Deny rules cover the command and each piece of it (ADR 0011) |
| A web assistant reaching Shellglow | Off by default (`ai_access.web_allowed`). It listens on a loopback TCP port, which other accounts on this computer can reach, and answers only an address that carries the key Shellglow gave it. Whoever runs the tunnel the person opens sees that address (ADR 0016) |
| Instructions planted in server output | Server text reaches AI programs as data, and things that look like secrets are replaced with `[redacted]` |
| Use while nobody is at the screen | While Shellglow is locked, every call is refused (ADR 0010) |
| Covering tracks | Every call is written to an audit file in which each line carries the fingerprint of the one before (ADR 0013) |

What is left open:

- **Lines removed from the end of the audit file while Shellglow is closed** aren't noticed. Whoever can change that file can change any note about it too (ADR 0013).
- **What a person approves is theirs to judge.** The questions say what will be done; they can't say whether it is wise.

#### Programs working on their own, and shared terminals

A person can choose to be asked less often (a profile), let an AI program's commands show in a tab, and share a terminal with a program. None of that widens what the rules allow (ADR 0021 R12 to R15).

| Threat | Defence |
|---|---|
| Being asked less turning into being allowed more | A profile only limits how far a rule's mode goes. It adds no host, tool, tier, folder, command or path, and every refusal and every policy limit holds under all three profiles. Raising one is for one program on one saved host, for minutes, never past the organisation's highest profile, and ends when Shellglow is locked or quits (ADR 0021 R12) |
| A program changing its own profile, limits or terminals | No tool sets any of them. They change only in Shellglow's window, and each change is on record |
| A program left to work alone doing a great deal | Changes nobody was asked about are counted for each program: for how long, how many, how fast, how many failures in a row and on how many hosts at once. Checking and counting are one step, so calls sent together can't pass a limit together. Reaching a duration, total-change or consecutive-failure limit pauses the program until a person lets it go on, and a saved pause outlasts a restart (if writing the pause fails, Shellglow retries in the background; closing before a retry succeeds loses that unsaved pause); per-minute rate and concurrent-host limits refuse calls temporarily until the minute passes or active work finishes (ADR 0021 R13) |
| A program and a person typing into one shell | A terminal listens to one side at a time. That is kept where typed text is handed to the connection, so it also holds for pasting, snippets, macros, scripts and typing into several panes. What a person types into a terminal a program holds is not sent, and not kept for later (ADR 0021 R15) |
| A program taking a terminal the person works in | Sharing is the person's act each time, behind a confirmation. No rule, profile or kept answer shares a terminal. A terminal that asks for a password, has a full-screen program open or holds a line typed and not sent can't be shared. Once taken back, it isn't asked for again |
| One program using another's terminal | A program can type into and close only a terminal it holds |
| A tab that looks like a shell but isn't, or a command drawing over what Shellglow says | A command's output is shown in a read-only view. Only text and colours pass; moving the cursor, setting the title, the clipboard and the bell don't. Shellglow's own lines are set apart, never shaped like a prompt. The tab names the host and the program |
| A command hidden by choosing where it is shown | Where a command is shown is settled after whether it may run, and never changes that. A command that should be shown and can't be isn't run |

What is left open:

- **What already runs on a server goes on.** Pause, Take over, Stop and the kill switch end what Shellglow does. They don't end or undo a command the server is already running.
- **The limits bound how much, not what.** Under Fully autonomous, a rule set to Allow lets a program make changes without a question until a limit pauses it. What it may change is for the rules to say.
- **Counts start anew with Shellglow.** A pause is kept; the number of changes and the time already used are not.
- **Counts and pauses go by a program's key.** Programs set up without a key share one count and one pause, and keys separate well-behaved programs, not hostile ones (ADR 0016). A paused program that comes in without its key is not that program to Shellglow: it gets the rules for every program and the count of those without a key. Where that matters, take `other` out of `ai_access.allowed_programs`, so only programs with a key come in.
- **A view is a display, not the record.** What a command prints can be made to look like the lines Shellglow writes in a view (which command runs, how it ended). It can't draw over them, and the AI access record is what holds how a call ended.
- **A view shows the person what the server sent.** The program's answer has secrets replaced; the view on the person's own screen does not.
- **A held terminal stays held while Shellglow is locked.** Nothing is typed into it then, and the program has it again after unlocking unless the person takes it over.

### AI Assist

Assist only suggests: it never sends keys, runs commands or touches files. A suggestion reaches the terminal only when the person accepts it, and accepting never presses Enter. The AI programs it uses run with their tools off (ADR 0032 §1).

What it sends **does leave the computer**, to the provider the person chose (Claude Code, Codex, Gemini, Ollama Cloud), unless that is a local Ollama model. Before sending, Shellglow strips escape codes, replaces anything that looks like a key, token or password, and replaces the host's saved name, address and user name (ADR 0032 §3). A pattern the redactor doesn't know can still get through. The AI kill switch stops Assist too.

### Built-in servers

Shellglow can act as an HTTP, FTP, TFTP, SSH, Telnet, DNS, DHCP, NTP, syslog or speed-test server, and can run commands at set times (the scheduler) (ADR 0009).

| Threat | Defence |
|---|---|
| A server left reachable by mistake | Every server is off until turned on (`servers.enabled` and the server's own key, such as `servers.http`), and nothing runs until started. Only programs on this computer can connect until **Let other computers connect** is turned on (`servers.allow_non_loopback`, off by default) |
| Firewall holes left behind | A rule opens only the server's port (for FTP also ports 50100 to 50199, for transfers), only while the server needs it, and closes when it stops, when other computers are no longer let in, and when Shellglow quits. Rules left behind by a crash are recorded and closed later (ADR 0024) |

Only the SSH server is encrypted. HTTP, Telnet and FTP passwords cross the network in the clear. They're there for devices that only speak them.

### Updates and releases

| Threat | Defence |
|---|---|
| A changed download | The file must match its SHA-256 in the release's `SHA256SUMS`, its size, and GitHub's own digest when GitHub gives one. Otherwise it is deleted (ADR 0019 §5) |
| A release replaced by someone who got into the GitHub project | `SHA256SUMS` is signed with Ed25519. The key is a secret only the signing job reads, in an environment that needs a maintainer's approval for each run (ADR 0019 §5) |
| An old signed file offered as a newer one | The signed list covers file names, and each name carries its version (ADR 0019 §4) |
| A build without the release key installing an update | It never installs from the app; it only offers the download (ADR 0019 §4) |

What is left open:

- **The Windows installer isn't code-signed**, so Windows warns when it is opened, and neither are the programs, which Smart App Control can block ([what Windows does](install/windows.md#what-windows-does-with-an-unsigned-program)). **The `.deb` and the `.rpm` carry no signature of their own** either. A first download from the website relies on checking `SHA256SUMS.sig` by hand (README). Code signing is on the [roadmap](../ROADMAP.md).
- **The Mac app is signed ad hoc**, so macOS warns when it is first opened. The app never installs an update itself: the checked disk image is saved to Downloads, and the person drags the app in (ADR 0067).
- **Between the check and the install**, the file sits in the user's profile, where malware running as that user could swap it. That malware could already change Shellglow itself (ADR 0019 §6).

### Scripts

Lua scripts reach hosts only through core, with the permissions they ask for (ADR 0049). When the script worker is installed beside Shellglow, every script runs in it, contained by the OS: no files, network or child processes (an AppContainer on Windows; Landlock and seccomp on Linux). Where that containment isn't available, no script runs. Imported scripts, and scripts found in the scripts folder, run only in the worker (ADR 0056). Without the worker, only a person's own scripts and the ones that come with Shellglow run, inside Shellglow itself. Policy can turn scripts off (`scripts.enabled`), require the worker for every script (`scripts.require_process_isolation`) or allow only signed scripts (`scripts.require_signed`).

### Other accounts on the same computer

- One Shellglow runs per account. A second start hands its request over and ends. An ordinary program can't send a command to one running as administrator (ADR 0057).
- The vault, the AI endpoint, cookies and lock files sit in folders only the account can read (ADR 0018, 0020, 0041, 0057).

### Organisations

Managed policy outranks the person's settings, and invalid policy values are ignored and logged (ADR 0004, 0063). Policy can turn off AI access, web assistants, AI Assist, saved passwords for remote desktops, the system's remote desktop programs, unencrypted VNC, recovery codes, OS unlock, session logs, the built-in servers, scripts, snippets and macros. It can also restrict which AI programs may connect and which providers Assist may use, and allow only signed scripts. For AI programs it can set the highest profile, forbid raising one, lower each limit, forbid sharing terminals and require every command to be shown. The full list is in [policy-reference.md](policy-reference.md).

## What the code relies on

- `unsafe` code is allowed only in `shellglow-osbind`, with a reason on each block. `shellglow-core` forbids it (ADR 0020, ADR 0021 R9).
- `cargo deny` checks every dependency's licence and known advisories, for Windows and Linux on x64 and ARM64 and for macOS on Apple silicon and Intel.
- Startup never waits on the network, and nothing is sent anywhere without being asked: there is no telemetry, and crash reports stay on the computer (ADR 0004 #6, [PRIVACY.md](../PRIVACY.md)).
