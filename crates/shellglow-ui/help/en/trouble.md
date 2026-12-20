# Troubleshooting {#trouble}

When something goes wrong, Shellglow says so in plain words: in the terminal pane of a connection, or in a short message at the bottom of the window. The first words say what kind of problem it is; what follows comes from the connection itself and says exactly what happened. That second part may be in English.

The pages of this chapter explain the messages you are most likely to see and what to try:

- [Connection errors](#trouble-connect): the connection didn't open.
- [When a session ends](#trouble-ended): it was open and then closed.
- [The server's key has changed](#trouble-host-key).
- [Sign-in keeps failing](#trouble-sign-in).
- [Files and transfers](#trouble-files).
- [A forwarding port is in use](#trouble-port).
- [Shellglow closed unexpectedly](#trouble-crash).
- [Linux: the vault needs a keyring](#trouble-keyring).
- [Starting Shellglow from the command line](#trouble-command-line).
- [Where Shellglow keeps your data](#trouble-data).

If your organisation gives support, its contact details are on **Settings**, **About** (see [About](#settings-about)).

@index: troubleshooting; problems; errors; error messages; help desk

## Connection errors {#trouble-connect}

A connection that can't open shows a message that starts with one of these:

- **Couldn't connect.** The server couldn't be reached, or the connection broke while it was being made.
- **Sign-in failed.** The server was reached but didn't accept who you are. See [Sign-in keeps failing](#trouble-sign-in).
- **The server's identity isn't trusted:** the server's key wasn't accepted. See [The server's key has changed](#trouble-host-key).
- **Not allowed.** A rule stops it: often one of your organisation's.
- **That didn't work.** Anything else; the rest of the message says what.

#### Common details and what to try

- "did not answer on port ... It may be off, or you may need to turn on a VPN": nothing answered within 15 seconds. Check the address and port in the host, that the server is on, and whether you need a VPN.
- A system message after the host and port, such as a refused connection or an unknown name: check the spelling of the address, and that an SSH server is running on that port.
- "the server closed the connection. It may be restarting, or refusing this computer after several failed sign-ins": wait a little, then try again; if it keeps happening, ask the server's administrator.
- "took too long to sign in": the server or the network is very slow. Try again.
- "this computer and the server have no ... in common": the server only speaks old algorithms. If you trust it, open the host's editor and turn on **Allow old algorithms** (only for old devices: they are weak). If your organisation doesn't allow them, the message names the setting that limits them.
- "the SOCKS proxy ...", "the proxy answered ...", "the proxy command didn't start": the problem is in the host's proxy. Check its address, port and sign-in.
- "... through (a jump host) ...": the jump host was reached, but it couldn't reach the next host.
- "no X server is running": the host has X11 forwarding on, but no X server is running on this computer. Start one, or turn X11 forwarding off for the host.
- "untrusted forwarding couldn't be set up", or needs xauth or an X server: nothing was forwarded. Install xauth, use an X server that has the SECURITY extension, or turn **Untrusted X11 forwarding** off for the host if you trust the server with your screen and keyboard. One X11 program can also be turned away on its own (no cookie could be made for it, or the X server went away): it doesn't open, and programs already connected carry on while the X server is still running.

A connection that worked and later dropped is different: see [When a session ends](#trouble-ended).

@index: could not connect; connection refused; timeout; VPN; proxy; jump host; old algorithms; no common algorithm

## When a session ends {#trouble-ended}

When a session closes, its pane says why, and a host's pane has a **Connect again** button. Pressing **Enter** in the pane does the same.

- **Signed out: the shell on the server ended.** You typed exit or logout, or the command finished. Nothing is wrong.
- **The shell on the server ended with code (a number).** The shell or command finished with an error code.
- **The server stopped the shell (signal ...).** The server stopped it, for example because the process was killed.
- **The server closed the connection.** The server ended the whole connection, without saying why: it may be restarting.
- **The server closed the connection, saying: ...** The same, with the server's own reason.
- **The server closed this session.** The server closed this terminal but not the connection.
- **The server stopped answering, so the connection timed out.** Several keep-alive checks went unanswered: the network or the server froze.
- **The connection was lost: the network or the server went away.** The network dropped, or the server went down.
- **The program ended.** A terminal on this computer finished.
- **Session ended:** followed by any other reason.

#### Connecting again by itself

When a connection that was working drops (rather than the shell on the server ending) and **Reconnect automatically** is on, the pane shows **Connection lost. Trying again in (seconds) s** and tries again. The wait doubles after each failed try, up to **Longest wait between reconnects (seconds)**. See [SSH settings](#settings-ssh). Closing the tab stops the tries.

@index: session ended; disconnected; connection lost; timed out; reconnect; connect again; exit code

## The server's key has changed {#trouble-host-key}

Every SSH server has a key that proves it is the same server as last time. Shellglow remembers the key of each server you trust, and checks it on every connection.

The first time you connect to a server, Shellglow asks **Trust (server)?** with its fingerprint. If you can, compare it with the one the server's administrator gives you.

If a known server shows a different key, a warning appears instead: **The key of (server) has changed**, with "Someone may be pretending to be this server, or it was reinstalled. Only go on if you know why." It shows the kind of key and the fingerprint it **Was** and is **Now**. You can choose:

- **Cancel**: don't connect. The pane then says **The server's identity isn't trusted: its key has changed**, with the new fingerprint.
- **Only this time**: connect now without remembering the new key.
- **Trust**: remember the new key from now on.

Only trust a changed key when you know why it changed, for example because the server was reinstalled or replaced. If you don't know, ask its administrator first.

The keys Shellglow remembers are listed under **Known servers** on the **Keys** page, where **Forget** removes one (see [Keys](#keys)). The setting **Unknown host keys** decides what happens with servers never seen before; with **Known servers only**, a new server is refused with "its key is not known". A changed key is never accepted without asking.

@index: host key changed; fingerprint; known servers; trust server; man in the middle; server identity

## Sign-in keeps failing {#trouble-sign-in}

When a server doesn't let you in, the message names the server and the user, then says what didn't work and what to do, for example "web1 didn't accept the sign-in for admin. Your SSH key didn't work, and the server doesn't allow passwords. Check the username, or add your key to the server.":

- **Your SSH key**: the key chosen in the host. If you closed the question about its passphrase, the message says it wasn't tried.
- **The keys in your SSH agent**: the keys your system's SSH agent holds.
- **The server doesn't allow passwords**: it only takes keys, so Shellglow didn't ask for a password.
- **The server's questions**: what the server asked, such as a one-time code.
- **The server accepted part of the sign-in, but asks for more**: it wants two ways to sign in, and Shellglow couldn't give the second.

What to try:

- Check the username in the host. When a password is wrong, Shellglow asks again with "That didn't work. Check the username and password."
- On the server, check that the account may use SSH. Some systems, such as OPNsense, refuse an account that has no login shell or isn't in an allowed group, even with the right key.
- For a key with a passphrase, "the passphrase is wrong, or the key is damaged" means the passphrase didn't open it.
- A password saved in the vault or read from a password manager may be out of date: change it in the host's editor.
- Servers hang up after a few failed tries. If you then see "the server closed the connection", wait before trying again.
- "(server) keeps asking": the server asked question after question without ending; ask its administrator.

See [Adding and editing a host](#hosts-add) and [Keys](#keys).

@index: sign-in failed; authentication failed; wrong password; passphrase; SSH key; agent; permission denied

## Files and transfers {#trouble-files}

Transfers appear in the list under the file browser. Each can be paused with **Pause**, continued with **Go on**, retried with **Try again** when it failed, and stopped or cleared with **Stop or clear**. **Try again** keeps the files that were finished and continues those that were half copied.

Common messages:

- **Not allowed. the server doesn't let you do that**: your user has no permission there on the server. Choose another folder, or ask the server's administrator.
- **That didn't work. not found: there is no such file or folder**: it was moved or deleted meanwhile. Press refresh.
- **Couldn't connect. the connection was lost during the download** (or upload): the connection dropped. Use **Try again** once it is back.
- "the file has changed meanwhile": a half-copied file can't be continued because the original changed. Start it again.
- "it isn't certain where that path leads": Shellglow refused a path whose real place on the server it couldn't check.

If Shellglow asks before replacing files, that is **Confirm before overwriting**; hidden files only show with **Show hidden files**. See [File transfer settings](#settings-file-transfer) and [Files](#files).

@index: transfer failed; upload; download; permission denied; retry transfer; file not found

## A forwarding port is in use {#trouble-port}

A forward listens on a port of this computer (or of the server, for a remote forward). Only one program at a time can listen on a port, so starting a forward can fail with:

- **Couldn't connect. can't listen on (address): port (number) is already in use by another program**: another program, or another forward, already uses that port. Choose another port, or stop the other program.
- "the system or another program keeps port (number) for itself": on Windows, some port ranges are reserved by the system. Choose another port.
- "only the system may listen on ports below 1024": on Linux and macOS, ports under 1024 need permission. On Linux the message gives the exact command to allow it; otherwise choose a port above 1023.
- "(address) isn't an address of this computer": the listen address doesn't belong to this computer.
- **Not allowed. the server won't listen on port (number)**: for a remote forward, the server refused, perhaps because the port is in use there or its settings forbid it.
- **Not allowed. forwards listen only on localhost until Allow forwards reachable from the network is turned on in Settings**: by default a forward listens only on this computer (or on the server, for a remote forward). Leave the address empty, or turn on **Allow forwards reachable from the network** in [Port forwarding settings](#settings-port-forwarding).
- **Not allowed. your organisation only allows forwards on this computer's own address**: see **Allow forwards reachable from the network** in [Port forwarding settings](#settings-port-forwarding).

The same "can't listen" messages can appear when starting a local server. See [Port forwarding](#forwards).

@index: port in use; address already in use; forward failed; listen; reserved ports; ports below 1024

## Shellglow closed unexpectedly {#trouble-crash}

If Shellglow ever closes by itself because of an error, it writes a crash report on this computer first. Nothing is sent anywhere.

The next time it starts, a message says **Shellglow closed unexpectedly last time. A report was saved.** with an **Open folder** button that opens the folder of reports.

Each report is a text file named after the time it happened. It holds:

- the version of Shellglow, the system and the kind of build;
- what went wrong and where in the program;
- the last lines Shellglow noted before the error.

Passwords and other secrets are taken out before anything is written. The newest ten reports are kept; older ones are deleted.

If the problem comes back, the report helps whoever fixes it: give it to your help desk, or attach it to a report on the project's GitHub page after reading it through. When an error stops only one task and not the window, a report is still written but no message appears.

The reports are in the **crashes** folder of Shellglow's data folder (see [Where Shellglow keeps your data](#trouble-data)).

@index: crash; crash report; closed unexpectedly; open folder; bug report

## Linux: the vault needs a keyring {#trouble-keyring}

On Linux, the vault is tied to your account so that its file is useless on another account or computer. To do that, Shellglow uses systemd's own credentials (systemd 256 or newer) when they are there, and otherwise your desktop's keyring through the Secret Service: **GNOME Keyring**, **KWallet** or **KeePassXC** (with its Secret Service turned on).

Messages you may see:

- **This computer has no way to tie the vault to your account. Install GNOME Keyring, KWallet or KeePassXC (with its Secret Service turned on), then try again.** Shown when you set up a vault and neither is available. Minimal installs and some tiling window managers have no keyring: install one of these, make sure it is running, then set up the vault again.
- **Your account's keyring is locked or not running.** Unlock the keyring (often by logging in to the desktop), then try again.
- At start, on the lock screen: **The vault can't be checked yet: your account's keyring may still be locked.** Unlock the keyring, then type the master password to try again. If the vault wasn't opened yet in this run, **Continue without saved passwords** lets you use Shellglow without it for now.

Without a vault, Shellglow still works, but passwords you type aren't saved. If your organisation has turned off tying the vault to your account, it shows **This vault isn't tied to your account** instead. See [The vault](#vault).

@index: Linux; keyring; Secret Service; GNOME Keyring; KWallet; KeePassXC; systemd-creds; vault can't be checked

## One Shellglow at a time {#trouble-one}

Each account runs one Shellglow. Starting it again brings the open window to the front, also from the tray. What you asked for, such as a host, a script or a folder, opens in that window; while it is locked, it waits until you unlock. On macOS, opening Shellglow again doesn't yet bring back a window left in the menu bar: choose **Show Shellglow** in the menu of Shellglow's icon there.

Sometimes it can't do that, and says why:

- **Shellglow is already open with another data folder.** You started it with another **--profile**. Close the open one first.
- **Shellglow is already open in another sign-in session of this account.** It is open on another desktop, for example over Remote Desktop. Close it there.
- **Shellglow is already open as administrator.** Programs without those rights can't send it anything. Use its window, or close it and start it normally.
- **Shellglow is already open but doesn't answer.** It may still be closing. Wait a moment; if it stays like this, end Shellglow in the system's task manager.

If a message says that **Shellglow was updated, but this window is still the earlier version**, close Shellglow and open it again.

@index: one window; second window; already open; already running; start twice; single instance

## Starting Shellglow from the command line {#trouble-command-line}

Shellglow takes options when you start it from a terminal, a shortcut or a script. If it is already open, the open window does what was asked. Run **shellglow --help** for this list in the terminal.

Connect, or open a file:

- **shellglow ssh user@host -p 2222**: connects. Also **sftp**, **ftp**, **telnet**, **rlogin**, **mosh**, **vnc**, **rdp** and **serial**.
- **shellglow ssh://user@host:2222**: the same, written as a link.
- **shellglow** and a saved script: runs the script.
- **shellglow** and a **.shellglow** file: imports the shared host.

What to do, one at a time:

- **--open** and a host's name: opens a saved host.
- **--connect** and an address: connects without saving a host.
- **--exec** and a command: runs it in a local tab.
- **--new-tab** and a command: opens a tab that runs it.
- **--open-folder** and a folder: opens a local tab there.
- **--run-macro** and a name: plays a macro.
- **--edit** and a file: edits it.
- **--view** and a picture: shows it.
- **--compare-files** and two files: compares them.
- **--compare-folders** and two folders: compares them.
- **--import** and a file: imports hosts.
- **--export** and a file: exports hosts.
- **--help** and **--version**: print this list, or the version.

Options that go with any of them:

- **--profile** and a folder: keeps everything in that folder. See [Where Shellglow keeps your data](#trouble-data).
- **--hidden**: starts without showing the window.
- **--dpi** and a number from 96 to 240: the screen density to use.
- **--screenshot** and a .png file: saves a picture of the window, with made-up hosts, and quits.
- **--startup-probe**: prints how long starting took, and quits.

Put names, commands and folders that have spaces in quotation marks: **shellglow --open "Web server"**.

@index: command line; options; parameters; shortcut; --open; --connect; --exec; --hidden; --import; --export; --run-macro; --profile

## Where Shellglow keeps your data {#trouble-data}

Shellglow keeps everything on this computer, in its data folder (also called the profile):

- Windows: **%APPDATA%\Shellglow**
- Linux: **~/.config/Shellglow** (or the Shellglow folder in **$XDG_CONFIG_HOME** when it is set)
- macOS: **~/Library/Application Support/Shellglow**

A portable copy uses a folder called **Shellglow-Data** next to the program, when that folder exists. The environment variable **SHELLGLOW_PROFILE**, or the command-line option **--profile**, points Shellglow at another folder.

Inside it:

- **shellglow.db** (a profile from before the program was renamed keeps **shellyard.db**): your hosts, groups, snippets, settings, history and known server keys.
- **logs**: session logs, and terminal logs unless you chose another **Terminal log folder**.
- **crashes**: crash reports.
- **audit.jsonl**: the record of what AI programs did (see [The AI record](#ai-record)). It is never shortened or deleted by itself; to start a new one, close Shellglow and delete the file.
- **transfers**: the transfer queue, and finished transfers for as long as Settings say. **transfer-audit.jsonl** beside it is only there if you or your organisation turned the transfer record on.
- **editing**: copies of files from servers while you edit them.
- **assets**: your organisation's pictures and host list, if it has any.

Passwords and keys are never stored there in plain text. They are in the encrypted vault file, **vault.sgv**, which is always in your own account's folder: **%APPDATA%\Shellglow** on Windows, **~/.local/share/shellglow** on Linux (or the shellglow folder in **$XDG_DATA_HOME**; one outside your home folder is ignored). A portable copy doesn't carry the vault.

On macOS, the vault file is in **~/Library/Application Support/Shellglow** too.

Policies set by your organisation are kept elsewhere (see [Policies](#policies)).

@index: data folder; profile; APPDATA; portable; backup; SHELLGLOW_PROFILE; vault file; where are my settings
