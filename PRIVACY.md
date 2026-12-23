# Privacy policy

Shellglow is a modern, open-source remote connection manager built for professionals who value performance, privacy and control. This policy covers the Shellglow application for Windows, Linux and macOS. It has no accounts, no analytics, no advertising and no automatic crash uploads. The project does not run a server that receives data from the application.

Contact: open an issue at <https://github.com/acebear17/Shellglow/issues>. For a privacy matter you would rather not post publicly, use a [private security advisory](https://github.com/acebear17/Shellglow/security/advisories/new) in the same repository.

The complete, code-based list of outbound flows is in [docs/privacy/data-flows.md](docs/privacy/data-flows.md). That file is the reference; this page summarises it.

## What stays on your computer

- Hosts, settings, the encrypted vault, logs, audit records and crash reports are stored in your user profile.
- A crash report is written to the `crashes` folder in the profile. Shellglow redacts it and never sends it anywhere. You can attach it to an issue yourself if you choose.
- Passwords and keys that you save in Shellglow are kept in the encrypted vault. The vault is bound to your operating-system user, unless an organisation has turned that requirement off for a computer that cannot do it. Hosts store references, not secret values.
- Terminal logging is off by default. If you turn it on, logs hold what the terminal shows, unencrypted and unredacted, including any secret a remote program prints. A terminal an AI program opens is logged like any other.

### What is kept, for how long, and how to remove it

Everything here is in your profile folder unless the table says otherwise. None of it is encrypted except the vault.

| What | How long it is kept | How to remove it |
| --- | --- | --- |
| Hosts, groups, sign-ins (without their passwords), keys' names, snippets, macros, forwards, settings, known server keys (`shellglow.db`) | Until you delete them | Delete the item in Shellglow |
| Saved passwords, keys and the PIN (`vault.sgv`, encrypted) | Until you delete them | Delete the host's saved password, or the vault file |
| Sessions you opened (`shellglow.db`) | The 40 newest | **Clear history** |
| Commands you typed (`shellglow.db`). Lines that look like they hold a secret, and lines that start with a space, are not kept. | The 5,000 newest | **Clear history**; turn the history off in **Settings > History** |
| Session and terminal logs (`logs`, or the folder you chose) | 90 days and 2 GB at first; both can be changed. Logs you marked to keep, and each host's newest, stay. | **Remove** beside the log |
| Transfer queue and finished transfers: places, paths, sizes and results (`transfers`) | Finished ones 30 days at first (`transfer.history_days`) | Finished ones: **Transfer history** on the Files page, then **Clear history**. Unfinished ones: stop them in the transfer list |
| Transfer record (`transfer-audit.jsonl`). Off by default. | No limit | Close Shellglow and delete the file |
| What AI programs did (`audit.jsonl`): program, tool, host, commands and paths, and what you did about a program, such as pausing it, taking a terminal back or changing its profile. Text typed into a session is kept as its length only. What a terminal or a tab of an AI program shows is not kept. | No limit: it is there to be checked later | Close Shellglow and delete the file |
| Which AI programs are paused, and where you said a program's commands should be shown on a host (`shellglow.db`) | Until you resume the program or remove the answer | Resume the program; remove the kept answer |
| Your Lua scripts, their 50 earlier versions each, and which you imported (`scripts/library`, `scripts/versions`, `scripts/index.json`) | Until you delete them | **Remove** beside the script |
| Scripts you allowed for good: the script's fingerprint, what it may do, and the hosts and folders it covers (`scripts/approvals.json`) | Until you remove the script | Remove the script, or delete the file while Shellglow is closed |
| Finished script runs (`scripts/history.jsonl`): script, time, how it ended, the hosts and what it was allowed. Never output, results or the values you gave. | 30 days at first (`scripts.history_days`); 0 keeps none. Older runs are taken out of the file by the first script you run more than a day later. `history.jsonl.damaged`, lines that could no longer be read, stays until you delete it or others take its place. | Delete both files, and any beside them that end in `.tmp`, while Shellglow is closed |
| What scripts did (`scripts/audit.jsonl`): who ran which script, where, with which permissions, and how it ended. Never commands, output or values. | No limit: it is there to be checked later | Close Shellglow and delete the file |
| Copies of remote files you are editing (`editing`) | Until the editing ends. After a crash, unchanged copies are removed at the next start; one with changes the server never got stays. | Delete the folder while Shellglow is closed |
| Crash reports (`crashes`) | The 10 newest | Delete the files |
| An organisation's pictures and host list (`assets`) | Until replaced | Delete the folder; it is fetched again while the organisation sets a source |

Deleting something in Shellglow removes it from its files, but does not overwrite the disk: parts can be recovered with special tools until the space is used again. Use disk encryption if that matters to you. An export (**Settings > Hosts > Export hosts**) holds hosts, addresses and user names, and no passwords; where you save it is up to you and your organisation.

## Data transfers

Shellglow sends data off your computer only in the cases below. Every network peer can also see your IP address and the time of the connection.

| Transfer | What is sent, to whom | When | How to turn it off |
| --- | --- | --- | --- |
| Update check | An HTTPS request for the latest release to `api.github.com`, with the user agent `Shellglow/<version>`. Downloads come from GitHub release hosts. | About 20 seconds after start, then daily; on a manual check | **Settings > Updates > Check for updates**. An administrator can disable updates by policy. |
| Reachability checks | A DNS lookup and a TCP connection to the service port of saved hosts. No login or application data is sent. | Startup, periodically, and after a connection fails. On by default. | `hosts.check_reachability` in **Settings > Hosts**. |
| Organisation-managed sources | A request to the HTTPS server or network share your administrator configured, for branding images and the host list. | In the background, only when an administrator has set a source | Administrator only: clear `hosts.managed_source` and the branding paths. There is no end-user switch for enforced sources. |
| Connections you open | Your input, commands, files and credentials, to the host, proxy, jump host or forwarded destination you choose. | While you use the connection | Disconnect, or do not connect. |
| Network tools and servers you run | Probe packets from the scanners, ping, DNS, WHOIS (to `whois.iana.org` and its referrals), HTTP timing and Wake-on-LAN; replies from built-in servers to clients that reach them. | Only when you start the tool or server | Do not start it, or stop it. Policy can restrict the scanners and Wake-on-LAN. |
| Password managers | Shellglow runs the local `op`, `pass-cli` or `bw` program, or talks to a Passbolt server you configured. Those programs contact their own service. | Only for managers you enabled and hosts that use them | **Settings > Password managers**: turn off the manager. |
| AI Assist | Recent terminal output, folder, system, prompt, typed text and, for failures, the command and exit status, with recognised secrets and the host's saved name, address and user name masked, passed to the AI program you picked (Claude Code, Codex, Gemini CLI, an Ollama cloud model or a local Ollama). That program may send it to its provider. | Only when AI Assist is configured and enabled | Turn off **AI Assist**; choose a local Ollama model to keep inference on your machine. |
| AI access (MCP) | Results of tools an AI program you authorised calls, which can include host details, command output and file contents. | Only when you turn AI access on and permit the program. Off by default. | Turn off AI access, or revoke the program's permissions. **Assistants on the web** is a separate switch and is off by default; a tunnel you open relays traffic through its operator. |
| Installation help | A browser request to a password manager's download site, or, if you confirm **Install it for me** for Proton Pass, a download from `proton.me`. | Only when you ask for it | Do not press the button or open the link. |

Programs that you run inside Shellglow, and file paths on network drives, make their own connections. Shellglow cannot switch those off for you.

## Install-time disclosure

Releases after 0.1.0: opening a Windows installer (MSI) shows a **What leaves your computer** page before anything is installed ([ADR 0034](docs/adr/0034-branded-windows-installers.md)). It names the update check, the check whether saved hosts answer and what an organisation's administrator can set, says where each is turned off, and links here. Silent installs, the portable zip, the Linux packages and the Mac disk image don't show it; for those, this policy and the README are the disclosure.

## Uninstalling

Open Windows **Settings > Apps > Installed apps**, select **Shellglow** and choose **Uninstall**. On a Mac, move **Shellglow** from **Applications** to the Bin. Neither removes your data. To remove all of it, delete:

- the profile folder: `%APPDATA%\Shellglow` on Windows, `~/.config/Shellglow` on Linux (or `Shellglow` under `$XDG_CONFIG_HOME`), `~/Library/Application Support/Shellglow` on macOS, which also holds the vault;
- on Linux, the vault folder `~/.local/share/shellglow` (or `shellglow` under `$XDG_DATA_HOME`, when that is inside your home folder);
- on macOS, the **Shellglow vault binding** items in the login keychain (**Keychain Access**);
- any other profile folder you chose with `SHELLGLOW_PROFILE` or `--profile`;
- the folder you chose as **Terminal log folder**, if you chose one;
- the folder where running copies of Shellglow keep each other off a file being written (empty files, removed after each transfer): `%LOCALAPPDATA%\shellglow` on Windows, `~/.cache/shellglow` on Linux, `~/Library/Caches/Shellglow` on macOS.

A portable copy keeps its profile in `Shellglow-Data` next to the program.

## Changes

Changes to this policy are made in this repository and are visible in its history.
