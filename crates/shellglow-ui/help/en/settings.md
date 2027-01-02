# Settings {#settings}

Settings is where you decide how Shellglow looks and behaves. Open it with **Settings** at the bottom of the rail on the left, or press **Ctrl+,** (Ctrl and comma).

The page has two columns. On the left is the list of settings pages, in groups; on the right are the settings of the page you picked, one row each, under a line that says what the page is for. A row shows the setting's name, a short explanation and its control: a switch, a list to choose from, a number box with little arrows, or a text field.

The groups and their pages, in order:

- **General**: **Interface**, **Terminal**, **Keyboard shortcuts**, **Highlighting** and **Documents**.
- **Connections**: **Hosts**, **SSH**, **Remote desktops**, **File transfer** and **Port forwarding**.
- **Tools**: **Network tools**, **Local servers** and **Scripts**.
- **Data**: **History** and **Session logs**.
- **Security**: **Vault**, **Password managers**, **AI access** and **AI Assist**.
- **App**: **Updates** and **About**.

The group names are only headings: **Tab** goes from page to page and passes them by. Each page has its own page in this help. Snippets and SSH keys have no settings page of their own: snippets follow the **Terminal** settings, and keys are kept in the vault (see [Keys](#keys)).

Some rows only appear when they mean something: **When the window is closed** is only there with a system tray, and **When the space is full** only shows while **Space for all logs (MB)** is not 0.

#### How changes apply

There is no Save button. A change is saved as soon as you make it.

- Switches and lists take effect at once.
- In a number box, press the arrows (or the **Up** and **Down** keys) to go up or down a step, or type a number and press **Enter**. Big numbers move in bigger steps. A number outside the allowed range isn't accepted.
- A text field is saved when you press **Enter** or move to another control. Where a field holds a list, separate the items with commas.
- Terminal and colour changes reach the terminals that are already open straight away. SSH settings are used from the next connection on.

If a value can't be used, a short message says why and the old value stays.

#### Settings your organisation manages

Your organisation can fix settings for everybody with policies. A row it has fixed shows **Managed by your organisation** with a lock in place of its explanation, and its control is greyed and can't be changed. An accent colour it has fixed is the only one shown. **About**, then **Policies**, lists every value a policy has set and where it comes from. See [Policies](#policies).

The settings of **AI access** work differently: a policy can only make them stricter, so you can still change them within the limits it leaves.

#### Settings and hosts

Many SSH and terminal settings are the starting point for every host. A host can choose differently in its own editor (see [Adding and editing a host](#hosts-add)), for example to allow old algorithms for one old device. When your organisation manages a setting, its value applies to every host.

@index: settings; preferences; options; Ctrl+,; managed by your organisation; policy-locked setting; save settings

## Interface {#settings-interface}

How the window looks.

- **Display language**: the language of the window. **Auto** (the default) follows the system; you can also choose **English (UK)**, **European Portuguese**, **German**, **French** or **Spanish**. The change shows at once.
- **Colour theme**: the window's colours. **Auto** (the default) follows the system's light or dark mode; you can also choose **Dark**, **Light** or **High contrast**.
- **Accent colour**: the colour of buttons, selections and other highlights. Pick one of the colours, or type one as **#RRGGBB**. **Theme's own**, the first, is the default; so is an empty field. A colour that would be hard to read is made lighter or darker. It can't be changed when your organisation chose one.
- **Reduce motion**: turns off interface animations. Off by default. If your system asks for less motion, Shellglow does so anyway, and the setting says so: on Windows when **Animation effects** is off, on Linux when your desktop asks for reduced motion or has its animations off (GNOME, KDE Plasma and others that tell programs). A change in your system is noticed when you come back to Shellglow.
- **Reduce transparency**: replaces see-through surfaces with solid ones. Off by default. On Windows it is also on while **Transparency effects** is off. Linux desktops have no such setting for Shellglow to follow.
- **When the window is closed** (with a system tray): what the close button does. The first time you close it, Shellglow asks and remembers your answer. **Ask** asks every time; **Keep running in the tray** keeps Shellglow in the system tray, so connections, forwarding and servers stay on; **Quit** closes Shellglow. On macOS the tray is the menu bar, and the choice there is **Keep running in the menu bar**.
- **Text size**: the size of the interface text. **Small** (100%), **Medium** (110%, the default), **Large** (125%) or **Extra large** (150%). If your organisation sets another size, it is shown as its percentage.

The size of the text in terminals is set on the [Terminal](#settings-terminal) page instead.

@index: language; theme; accent colour; dark mode; high contrast; animations; system tray; text size

## Terminal {#settings-terminal}

How terminals look and how copying and pasting behave. See also [Terminals](#terminal).

- **Terminal font**: the font of terminals. **JetBrains Mono** (the default), **Cascadia Mono**, **Fira Code**, **Hack** and **Source Code Pro** always come with Shellglow; the list also offers well-known fixed-width fonts installed on this computer.
- **Terminal font size**: in points, from 6 to 72. The default is 13. **Bigger text** and **Smaller text** (**Ctrl+=** and **Ctrl+-** unless you changed them) change it too.
- **Scrollback lines**: how many lines each terminal keeps after they scroll off the top. The default is 100000.
- **Scrollback memory**: how much memory the scrollback of all terminals together may take, in MB, from 128 to 65536. The default is 1024. Near it, Shellglow keeps older lines in a compact form; you can still scroll, search and copy them. Only when that isn't enough are the oldest lines let go, and the terminal says so when you scroll to its oldest line.
- **Cursor shape**: **Block** (the default), **Bar** or **Underline**.
- **Blinking cursor**: makes the cursor blink. Off by default.
- **Terminal colour scheme**: **Auto** (the default) matches the interface theme; the list also has built-in schemes such as Yard Night, Yard Day, Nord, Dracula and Solarized.
- **Copy on select**: copies text as soon as you select it. Off by default.
- **Paste with right click**: a right click pastes instead of opening the menu. Off by default.
- **Warn before pasting several lines**: asks before pasting text of more than one line. On by default.
- **Warn about dangerous pastes**: asks before pasting text that looks like a destructive command or hides control characters. On by default.
- **Delay between pasted lines (ms)**: a pause after each pasted line, for slow serial devices. The default is 0.
- **Bracketed paste**: marks pasted text so that programs that understand it don't run it as if typed. On by default.
- **Word delimiters**: the characters that end a word when you double-click to select. By default: space, tab, brackets, quotes, comma, semicolon and the vertical bar.
- **Show bold text in bright colours**: off by default.
- **Clipboard access by remote programs**: whether programs in a terminal may put text on your clipboard. **Off** or **Copy only** (the default). They can never read it: **Copy and paste** works the same as **Copy only**. Remote desktops have their own clipboard setting.
- **Clickable links**: makes links in the output clickable. On by default.
- **Mark tabs with new output**: puts a marker on background tabs with new output. On by default.
- **Confirm before closing a running session**: asks before closing a tab or pane whose terminal is still connected. On by default.

@index: font; font size; scrollback; cursor; colour scheme; copy and paste; dangerous paste; clipboard

## Keyboard shortcuts {#settings-keyboard-shortcuts}

Every action a key can start, grouped by area (**App**, **Hosts**, **Tabs**, **Panes**, **Terminal**, **Files**, **AI Assist**, **Remote desktops**, **Documents** and **Help window**), with its keys now. The list of keys is in [Keyboard shortcuts](#shortcuts).

- **Find an action or keys**: type part of an action's name, of what it does, or of its keys, such as **Ctrl+Shift**.
- **Change**: a small window asks for the new keys. Press them: they show as you press, and the line under them says what they mean. **Save** uses them. If another action has them, it is named and the button says **Replace**, which leaves that action with none; **Cancel** keeps everything as it was. **Esc** cancels too, and **Try again** listens for other keys. Nothing changes until you save, and the keyboard comes back to the action's row afterwards.
- **Remove**: the action keeps no keys; it can still be run from the [command palette](#start-palette) or its button.
- **Reset**: gives the action its default keys back. If another action has them by now, Shellglow asks before leaving that one with none.
- **Reset all**: after you confirm, every action gets its default keys back.

A row you changed says **Changed** and what its keys are by default. Only your changes are saved, in your own settings, so new defaults in a later version still reach the actions you left alone. Changes Shellglow can't use (an action that no longer exists, keys it can't read) are skipped and noted in the log.

Some keys can't be used. A key that types, such as a letter or **Space**, needs **Ctrl** or **Alt** with it. Keys the system or the desktop takes first are refused, with the reason: anything with the **Windows** or **Super** key, **Ctrl+Alt+Delete**, **Print Screen**, **Alt+Tab**, **Alt+F4**, **Alt+Space** and **Alt+Esc**; on Windows also **Ctrl+Esc**; on Linux also **Ctrl+Alt+F1** to **F12**, **Ctrl+Alt+Backspace**, **Ctrl+Alt+L**, **Ctrl+Alt+T**, **Ctrl+Alt** with an arrow, **Alt+F1**, **Alt+F2**, **Alt+F7**, **Alt+F8** and **Alt+F10**. A saved list that gives an action a key that types on its own has that line skipped and noted in the log. On a Mac the Linux list applies, with ⌘ in place of Ctrl, and keys with Control (⌃) can't be used yet.

On keyboards where **AltGr** works as **Ctrl+Alt**, a **Ctrl+Alt** key that AltGr turns into another character (such as **@**, **€** or **{**) is seen as that character, so a shortcut can't use it by its letter.

Programs in a terminal use many keys themselves (a shell's **Ctrl+A**, **Ctrl+R** or **Alt+B**, an editor's **F2** to **F12**, the arrows). When you give one of them to an action, the window warns you that the terminal won't get it any more. Keys like these stay the terminal's while it has the keyboard, unless you gave them to an action yourself: **Ctrl+K** opens the command palette from anywhere else, but in a terminal it reaches the shell until you record it for the palette.

The keys of **AI Assist** (taking a suggestion or a word, closing a remark) only act while a suggestion or remark shows. When your organisation sets keys, their rows say **Managed by your organisation** and can't be changed; when it manages the whole list, the page says so.

@index: keyboard shortcuts; change shortcut; rebind keys; reset shortcuts; remove shortcut; reserved keys; key conflict

## Highlighting {#settings-highlighting}

The words terminals colour. Only what you see changes: what you copy, search or record stays exactly as the program wrote it, and full-screen programs keep their own colours. See also [Terminals](#terminal).

- **Highlight keywords**: turns highlighting on or off. On by default. Off, a host or a session that has a profile of its own still uses it: choose **None** there to colour nothing.
- **Profile for terminals**: the set of rules terminals use. **Standard** by default.

A profile is a list of rules. Shellglow comes with profiles for shells, logs, SQL, and many systems and tools, such as Cisco IOS, MikroTik RouterOS, Proxmox, Docker, Kubernetes and Terraform.

#### Which profile a terminal uses

1. The one picked for that session: right-click the terminal (Ctrl+right-click while **Paste with right click** is on) and choose **Highlighting…**. It lasts until the session closes.
2. The one picked for its host, in the host's editor under **Terminal**.
3. The one in **Profile for terminals**, while **Highlight keywords** is on.

If your organisation sets the profile, every terminal uses that one.

#### Making a profile your own

- **Profile to look at or change** shows a profile's rules. Changes are kept as you make them, and open terminals follow.
- **New** starts an empty profile; **Duplicate** starts from the one shown.
- You can change the profiles that come with Shellglow too. **Restore defaults** brings back their own rules.
- **Delete** removes a profile of your own. Terminals that used it go on to the next choice above.

#### Rules

Where two rules match the same text, the higher one colours it: use the arrows to move a rule. The switch turns a rule off without losing it. Click the pencil to change one:

- **Look for**: what to find. A **Regular expression** describes it; **Exact text** finds the characters as you type them. If the pattern can't be used, the reason shows under it, and the other rules go on working.
- **Group to colour**: colours only that part of a regular expression. In **user=(\w+)**, group 1 is the name alone. Empty colours all of it.
- **Whole words only** and **Match capitals** narrow what is found.
- **Text colour** and **Background**: one of the sixteen colours of the terminal's colour scheme, a number up to 255, or an exact colour such as #ff8800.
- **Keep colours programs give**: text a program coloured itself is left alone.

**Preview** shows the rules at work, drawn as a terminal draws them. Paste output of your own in the box above it to try them.

#### Sharing profiles

**Export** saves the profile shown to a file. **Import** reads one, and shows what is in it before anything changes: where you already have a profile of that name, choose **Replace it**, **Keep both** or **Skip**. These files hold only rules, never anything that runs.

@index: highlighting; keyword highlighting; profiles; rules; regular expression; colours in output; import profiles; export profiles

## Documents {#settings-documents}

Files opened in a tab: where they open, wrapping, line numbers and indentation. See [Editing files](#files-edit).

- **Open files in Shellglow**: a file you double-click on the **Files** page opens in a tab in Shellglow. On by default. Off, it opens in the program your system has for it. **Edit** and **Open in another program** stay in the file's menu either way.
- **Wrap long lines**: wraps lines that are wider than the pane when a document opens. Off by default. Each document can be changed from its toolbar, or with **Alt+Z**.
- **Show line numbers**: numbers the lines of a document. On by default. Documents that are open follow at once.
- **Tab width**: how many columns a tab takes in a document, from 1 to 16. 4 by default.
- **Indent with spaces**: the **Tab** key adds spaces in a new document. On by default. Off, it adds a tab. A file that already has its own indentation keeps it.

Apart from line numbers, a change is used by the documents you open from then on.

The keys documents use are in [Keyboard shortcuts](#settings-keyboard-shortcuts), under **Documents**.

@index: documents; text editor; word wrap; line numbers; tab width; indentation; spaces or tabs; open files in Shellglow

## Hosts {#settings-hosts}

- **Show which hosts are offline**: now and then, Shellglow opens one connection to each saved host's port to see whether it answers, without signing in, and greys out hosts that keep not answering. On by default. See [Offline hosts](#hosts-offline).
- **Import hosts**: choose **Import** to bring hosts in from another program or a file. See [Importing and exporting](#hosts-import).
- **Export hosts**: choose **Export** to save your hosts and groups to a file, without where their passwords are kept.

@index: offline hosts; reachability; host checks; import hosts; export hosts

## SSH {#settings-ssh}

How SSH connections are made. Most of these are the starting point for every host, and a host can choose differently in its editor. They are used from the next connection on.

- **Keep-alive interval (seconds)**: how often a small message checks that the server is still there. The default is 60; 0 turns it off.
- **Reconnect automatically**: connects again when a connection drops. On by default.
- **Longest wait between reconnects (seconds)**: the waits grow after each failed try, up to this. The default is 60.
- **Post-quantum key exchange**: prefers key exchange that resists future quantum computers. On by default.
- **Allow legacy algorithms**: offers old, weaker algorithms. Off by default. For one old device, turn on **Allow old algorithms** in that host's editor instead.
- **Unknown host keys**: what to do with a server never seen before. **Ask each time** (the default), **Trust new servers** or **Known servers only**. A changed key is never accepted without asking (see [The server's key has changed](#trouble-host-key)).
- **SSH agent**: **System agent** (the default) uses your system's SSH agent for keys; **Off** doesn't.
- **Forward the SSH agent**: lets the remote host use the keys of your local agent. Off by default.
- **X11 forwarding**: shows remote graphical programs on an X server installed on this computer. Off by default.
- **Untrusted X11 forwarding**: has the X server limit forwarded programs, so they can't read other windows, keystrokes or the clipboard of your other (trusted) programs on this computer, though forwarded untrusted programs can still see each other; some programs then don't work. It needs the xauth program and an X server with the SECURITY extension (on Windows, xauth is looked for in the default Program Files folders of VcXsrv and Xming and on the PATH; for another install, add the folder holding xauth to the PATH). When it can't be set up on this computer, nothing is forwarded and a message says why. A server that refuses X11 forwarding is reported, too. Does nothing unless **X11 forwarding** is on, too (for a host, **Forward X11**). Off by default; a host can turn it on for itself with **Untrusted X11 forwarding** in its editor.
- **Compression**: compresses the traffic, which helps on slow links. Off by default.
- **Remote monitoring**: shows the processor, memory, disk and network use of the connected host. On by default.
- **Monitoring interval (seconds)**: left as it is, the figures refresh a little more than once a second; once you set a number, they refresh every that many seconds.

@index: SSH; keep-alive; reconnect; post-quantum; legacy algorithms; host keys; SSH agent; X11; compression

## Remote desktops {#settings-remote-desktops}

How RDP and VNC hosts are opened and shown. Most of these are the starting point for every host, and a host can choose differently in its editor. They are used from the next connection on. See also [Remote desktops](#hosts-desktops).

- **Open RDP and VNC in**: **In a Shellglow tab** (the default) uses Shellglow's own client; **The system's program** starts Remote Desktop Connection, FreeRDP or a VNC viewer installed on this computer.
- **Require encryption**: refuses a remote desktop that is neither encrypted nor reached through SSH. RDP is always encrypted, so this is about VNC. Off by default: an unencrypted VNC screen is shown only after you confirm a warning, but Shellglow has already signed in by then, so where the server asks for a password, someone on the network could work it out.
- **Require sign-in before the session (NLA)**: refuses RDP servers that only sign in on their own screen, after the session has started. Off by default.
- **Only certificates this computer trusts**: refuses an RDP server whose certificate the system doesn't trust, instead of asking whether to accept it. Off by default. A changed certificate is never accepted without asking.
- **Clipboard with remote desktops**: which way copied text may go. **Off** (the default), **To the remote computer**, **From the remote computer** or **Both ways**. Only text is shared, never files or pictures.
- **Show the remote screen**: what happens when the remote screen isn't the size of its pane. **Fit the pane** (the default), **Actual size** or **Stretch to fill**.
- **Remote screen size**: `window` (the default) makes the remote screen the size of its pane and follows it; or a fixed size such as `1920x1080`.
- **Reconnect remote desktops automatically**: connects again when the connection drops, waiting longer after each try. On by default.
- **Remote desktop connection timeout**: how many seconds each step of connecting may take. The default is 20.
- **Ask before closing a connected desktop**: asks before closing a tab or pane with a connected remote desktop. On by default.
- **Keep the Windows key on this computer**: the Windows (or Super) key acts on this computer instead of being sent to the remote desktop. Off by default. On a Mac, ⌘ is sent as the Windows key and Control as Ctrl.
- **RDP colours**: **32-bit** (the default), **24-bit** or **16-bit**. Fewer needs less of the network.
- **RDP quality**: **Best**, **Balanced** (the default) or **Low bandwidth**, which asks the server to leave out wallpaper, animations and smooth fonts.
- **VNC colours**: **Millions of colours** (the default), **Thousands of colours** or **256 colours**.
- **VNC encoding**: the picture encoding asked for first. **Automatic** (the default) prefers the best compression; **Raw** is the least work on a fast local network.

@index: remote desktops; RDP; VNC; NLA; certificate; clipboard; remote screen size; scaling; Windows key

## File transfer {#settings-file-transfer}

How the file browser and transfers behave. See also [Files](#files).

- **Parallel transfers**: how many files are sent at the same time, from 1 to 32. The default is 4.
- **Keep file dates**: keeps the modification dates of transferred files. On by default.
- **Confirm before overwriting**: asks before replacing a file that already exists. On by default.
- **Show hidden files**: shows hidden files in the file browser. Off by default.
- **Follow the terminal folder**: moves the file browser to the folder the terminal is in. On by default.
- **Keep transfers across restarts**: keeps unfinished transfers so they can go on the next time Shellglow starts. On by default. Passwords are never kept.
- **Days to keep the transfer history**: how long finished transfers stay in the [transfer history](#files-transfers), from 0 to 3650. The default is 30; 0 keeps none.
- **Parallel transfers for each server**: how many files are sent at the same time with one server. 0, the default, means only **Parallel transfers** limits them.
- **Speed limit for all transfers**, **for uploads**, **for downloads** and **for each server**, in KiB per second: the most those transfers may use together. 0, the default, means no limit.
- **Check copied files**: how each copied file is checked. **Only when asked** checks nothing by itself. **When the server allows it** reads each copy back and compares it when the place can. **Always** does that for every file, and a file that can't be checked counts as failed.
- **Automatic retries**: how many times a transfer that failed because of the connection is tried again by itself, waiting longer each time, from 0 to 20. The default is 3.

Changes apply at once to what is waiting and going on: limits from the next piece, checking from the next file and retries from the next failure. A transfer already copying a file finishes that file as it started it. A value your organisation sets is shown locked.

@index: file transfer; parallel transfers; overwrite; hidden files; SFTP; keep transfers; transfer history; speed limit; bandwidth; verification; retries

## Port forwarding {#settings-port-forwarding}

See also [Port forwarding](#forwards).

- **Allow forwards reachable from the network**: lets a forwarded port listen on an address other computers can reach. Off by default, so forwards only listen on this computer's own address.
- **Start saved forwards automatically**: starts the saved forwards marked to start with Shellglow. On by default.

@index: port forwarding; tunnels; listen address; start forwards automatically

## Network tools {#settings-network-tools}

Which of the network tools may be used. See also [Network tools](#tools).

- **Allow the port scanner**: allows scanning a host for open ports. On by default.
- **Allow the network scanner**: allows scanning a network for hosts. On by default.
- **Allow Wake-on-LAN**: allows sending Wake-on-LAN packets. On by default.

@index: network tools; port scanner; network scanner; Wake-on-LAN

## Local servers {#settings-local-servers}

Small servers that make this computer a server. Nothing runs until you start it on the **Local servers** page. See also [Local servers](#servers).

- **Enable local servers**: allows local servers at all. Off by default.
- **Let other computers connect**: when off (the default), only programs on this computer can reach your servers. Turning it off stops servers that were listening for other computers.

Then one switch per server, all off by default. A server can only be started while both **Enable local servers** and its own switch are on; turning one on from the **Local servers** page turns both on.

- **Enable the HTTP server**: shares a folder as a web page.
- **Enable the TFTP server**: sends files to network devices.
- **Enable the FTP server**: shares a folder over FTP.
- **Enable the SSH server**: shares a folder over SFTP.
- **Enable the Telnet server**: opens a terminal on this computer, unencrypted.
- **Enable the scheduler**: runs commands at set times.
- **Enable the DHCP server**: hands addresses to devices on your network.
- **Enable the DNS server**: answers names from a list.
- **Enable the speed test server**: another Shellglow can measure the network with it.
- **Enable the NTP server**: tells devices this computer's time.
- **Enable the syslog server**: devices send it their log lines, which are kept in a file.

@index: local servers; HTTP server; FTP server; TFTP; DHCP; DNS; NTP; syslog

## Scripts {#settings-scripting}

How Lua scripts run, and what is kept of their runs. The four limits start at the most Shellglow allows: you can lower them, not raise them. See also [Scripts](#scripts).

- **Allow lasting approvals**: lets you approve one exact version of a script for good, with **Always allow this version**. When off, every run that needs a permission asks. On by default.
- **Run scripts in a separate process**: where Shellglow has its script process (installed beside it), every script already runs in a process of its own, shut in by the system, which Shellglow can end at any time; where the system can't shut it in, scripts don't run. Turned on, scripts don't run where there is no such process; turned off, your own scripts and the ones that come with Shellglow then run inside Shellglow. Scripts you imported only ever run in that process. Off by default.
- **Longest script run**: how long a script may run, in seconds, before it is stopped. 600 by default, which is ten minutes.
- **Most memory for a script**: how much memory one script may use, in megabytes. 64 by default.
- **Most hosts for a script**: how many hosts one run may reach. 100 by default.
- **Most output from a script**: how much a script may write to its output, in kilobytes, before it is stopped. 1024 by default.
- **Keep script history**: how many days the list of finished runs is kept on this computer. It holds when each script ran and how it ended, never its output. 30 by default; 0 keeps none.

@index: script settings; lasting approvals; separate process; script limits; longest script run; script memory; script history

## History {#settings-history}

- **Keep connection and command history**: keeps a local history of your connections and of the commands you type, which Shellglow uses to suggest them again. On by default. The history never leaves this computer.
- **Clear history**: choose **Clear** to forget the sessions you opened and the commands you typed.

@index: history; command history; connection history

## Session logs {#settings-logs}

What Shellglow writes down of your sessions, and for how long it keeps it. See also [Logs](#logs).

- **Log terminal output**: saves the output of every terminal to a file. Off by default; you can still record one terminal at a time.
- **Terminal log folder**: where those files go. Empty (the default) uses the logs folder in Shellglow's data folder.
- **Timestamps in terminal logs**: adds the time to each logged line. On by default.
- **Keep session logs**: keeps a local list of the sessions you opened. On by default.
- **Delete logs after (days)**: logs older than this are removed. The default is 90; 0 keeps them for ever.
- **Keep logs at least (days)**: logs younger than this can't be deleted at all. The default is 0, which allows deleting at any time. It can't be longer than **Delete logs after (days)**.
- **Space for all logs (MB)**: how much all logs together may take. The default is 2048; 0 means no limit.
- **When the space is full**: **Delete the oldest logs** (the default) or **Stop recording**. Logs younger than the days to keep, and bookmarked ones, are never deleted to make room.

@index: log terminal output; log folder; timestamps; keep logs; delete logs; log space

## Vault {#settings-vault}

The vault keeps your passwords and keys on this computer, encrypted. See also [The vault](#vault).

The page starts with the vault's own rows, which depend on its state:

- **Master password**, with **Change**: the password that opens the vault.
- **Recovery code**, with **New code**: makes a new recovery code; the old one stops working. Only shown when your organisation allows recovery codes.
- **PIN**, with **Turn on**, or **Change** and **Turn the PIN off**: a short PIN, at least 4 characters, that unlocks Shellglow instead of the master password. The PIN itself is never saved. See [PIN](#vault-pin).
- **No vault yet**, with **Set up**: shown when there is no vault; you choose a master password.
- When the vault can't be used here (it belongs to another account, its file can't be read, or it isn't tied to your account), one row says so, with **Choose** to make a new one or bring it back with its recovery code. See [Recovery](#vault-recovery).

While Shellglow is locked, these rows aren't shown. Then come the settings:

- **Lock the vault after (minutes)**: locks after this long without use. The default is 15. 0, or typing **Never**, means it never locks by itself.
- **Ask for the master password again after (hours)**: after this long since the master password was typed, only the master password unlocks. The default is 12. **Never expire** keeps the PIN working and greys the hours out.
- **Ask for the master password the first time Shellglow opens**: on at first. Off, the PIN also opens Shellglow at start-up.
- **Keep passwords from password managers**: seconds a password read from a password manager stays in memory, so it isn't asked for again. The default is 0, which asks each time. It is wiped when Shellglow locks or closes.
- **Save passwords**: whether passwords you type when connecting are saved in the vault. **Ask each time** (the default), **Always** or **Never**.

@index: vault; master password; recovery code; PIN; auto-lock; save passwords

## Password managers {#settings-password-managers}

Shellglow can sign in to your hosts with logins kept in your password managers: matching logins are offered when you connect, and a host can be linked to one. Passwords are read only when needed and never shown. See [Password managers](#managers).

The page has one row per password manager, each with a switch: **1Password**, **Proton Pass**, **Passbolt** and **Bitwarden**. Under the name, the row says what state it is in, for example:

- **Needs its command-line program**: 1Password needs **op**, Proton Pass **pass-cli** and Bitwarden **bw**. Passbolt needs no program.
- **Not installed**: the program wasn't found on this computer.
- **Installed, but not signed in**: sign in to it as the row explains, then come back.
- **Not connected yet**: for Passbolt and Bitwarden, press **Connect** and give your account.
- **Ready**: its logins are offered when you connect to a host they are for. Proton Pass can't list its logins, so give a host its reference instead.
- **Checking…**: shown only the first time a manager is asked how it is. Each time the page opens, Shellglow asks again in the background while the row keeps showing the state it last knew; turning one manager on or off asks only that one.

Passbolt and Bitwarden have a **Connect** button (**Change account** once they are ready), shown once their state is known. Turning a manager off also forgets what was kept to sign in to it. If your organisation manages which ones are on, the switches can't be changed, but you can still connect an account.

See also [Passbolt](#managers-passbolt), [Bitwarden](#managers-bitwarden), [1Password](#managers-1password) and [Proton Pass](#managers-protonpass).

@index: password managers; 1Password; Proton Pass; Passbolt; Bitwarden; logins

## AI access {#settings-ai-access}

What AI programs may do with Shellglow. See also [AI access](#ai). A policy can only make these stricter, so some choices may be limited.

- **Allow AI access**: lets AI tools use Shellglow through MCP. Off by default.
- **How much AI programs do on their own**: the profile, which says how often you are asked within your rules: **Assisted** (the default), **Semi-autonomous** or **Fully autonomous**. It never allows more than the rules do. See [Profiles](#ai-profile).
- **AI session handling** (**Where should AI agents work?**): what you see when an AI program runs a command: **Background** (no tab), **Dedicated terminal** (a tab you can watch; the default) or **Ask me**. See [Where AI programs work](#ai-where).
- **Switch to a new AI terminal when it opens**: off by default, so a new tab for an AI program opens beside yours and you stay where you are.
- **Use the same AI terminal again**: an AI program keeps one tab for each host instead of opening a new one every time. On by default.
- **Keep AI views open afterwards**: on by default. When it is off, a view of an AI program's commands closes five minutes after the last one ended. Terminals are never closed for you.
- **Show when an AI program is working**: a mark on the tab while a program does something there. On by default. Which program a terminal listens to is always shown.
- **Let me share my terminals with AI programs**: you share a terminal from its tab's menu and confirm each time. On by default. When it is off, AI programs type only into terminals they opened. See [Who a terminal listens to](#ai-share).
- **Time an AI program may work on its own (minutes)**: counted from its first change you weren't asked about; after that it is paused until you let it go on. The default is 15. See [Limits and pausing](#ai-limits).
- **Changes an AI program may make in that time**: only changes you weren't asked about count. At the limit the program is paused. The default is 50.
- **Changes an AI program may make in a minute**: more than this are refused until the minute has room again. The default is 20.
- **Failed changes in a row before an AI program is paused**: a change that couldn't be carried out counts; a command that ran and reported an error doesn't. The default is 3.
- **Hosts an AI program may change at once**: while it changes something on this many hosts, changes on another are refused. The default is 1.
- **Raise a profile for at most (minutes)**: the longest one AI program can be given a higher profile on one host, from 5 to 60. The default is 15.
- **Highest AI permission**: the most an AI tool may ever be given: **Off**, **Look only**, **Ask each time** (the default), **Ask once per session** or **Allow**. See [Approvals](#ai-approvals).
- **AI tools allowed**: which tools AI may use. An asterisk (the default) means all of them; empty means none.
- **AI programs allowed**: which AI programs may use Shellglow. **Other programs** are those set up by hand with the command. All of them by default; assistants on the web have their own setting below.
- **Kinds of AI tools allowed**: choose the list and tick any of **Read** (tools that only look), **Act** (run commands, type into sessions, open and close sessions, start and stop forwards) and **Transfer** (write, send, fetch or delete files). The button shows what is ticked. All three by default.
- **Folders on this computer AI may send from and fetch to**: uploads must come from, and downloads go into, one of these folders. Empty (the default) means none.
- **Hosts AI may reach**: an asterisk (the default) means every host; empty means none.
- **Commands AI may never run**: an asterisk matches any text. Empty by default.
- **Turn AI access off after (minutes)**: AI access stays on until you turn it off; a smaller number turns it off by itself after that long. The default, 525600, is a year.
- **Tell me when an AI program is waiting**: a system notification when an AI program asks for something and Shellglow isn't in front. On by default.
- **Allow assistants on the web**: lets assistants on the web connect through a tunnel you open. Off by default.
- **Port for assistants on the web**: where Shellglow listens on this computer for your tunnel. The default is 47821.

@index: AI access; MCP; AI permission; AI tools; allowed hosts; denied commands; web assistants; AI profile; AI limits; AI terminals; share terminals with AI

## AI Assist {#settings-assist}

AI Assist suggests how to finish what you type in a terminal, in lighter text after the cursor, and adds a short remark under the line when a command looks wrong or failed. It asks an AI app you already have on this computer, signed in with your own account. It only suggests: nothing runs unless you press Enter. It is off until you turn it on, with the robot button in the terminal's toolbar (between **Save workspace** and **Files on this host**) or its shortcut, **Ctrl+Shift+I** by default.

The robot button works on the host of the terminal you are in. Pressed on, it ticks that host in **Hosts AI Assist is on for** (and turns AI Assist on if it was off); pressed off, it unticks it, and AI Assist stays on for the other hosts you ticked. Pressing it is how you choose that host, so there is no need to tick it here first. Before it goes on, the AI app chosen is checked. When none is chosen, or the one chosen isn't there, isn't signed in or has no model chosen, a message says which, with a button to this page; AI Assist stays off. Programs on the **AI access** page, such as Claude Desktop, don't count: they use Shellglow, and AI Assist can't ask them. When your organisation turned AI Assist off, or doesn't allow the app chosen, pressing it changes nothing and its tooltip says why.

- **AI app**: **None** (the default), **Claude Code**, **Codex**, **Gemini CLI**, **Ollama on this computer** or **Ollama cloud models**. The note under it says whether the app was found and is signed in, and what to do if not. Apps are found the way **AI access** finds them: on the PATH, where npm and your own installs put programs, or (Codex) inside the Codex app from the Microsoft Store. An app that is there but not signed in says **Found, but not signed in**, with the command to run in a terminal (**codex login** for Codex, **claude auth login** for Claude Code). Shellglow never installs an app or signs in for you. **Check again** asks once more.
- **Model**: chosen from the app's own list where it can list them (Ollama); otherwise typed, or left empty for the app's own choice. **Test** sends one short made-up line, never your terminal's text, to see that the model answers.
- **Reasoning effort**: shown only when the app and model let it be chosen. Lower answers sooner.
- **Force the model to answer quickly**: tells the model to answer without thinking first. Off by default, and not recommended: it can make AI Assist much worse, so it may miss mistakes and risky commands or suggest wrong ones. A message says so before it goes on. Try a lower **Reasoning effort** first.
- **AI Assist in the terminal**: on or off for every host. Off by default.
- **Suggestions as you type** and **Remarks under the line**: each can be turned off on its own. On by default.
- **Lines of output sent with a request**: how much of what is above the prompt goes with a request. 10 by default; 0 sends only the line you type.
- **Only on hosts I choose** and **Hosts AI Assist is on for**: AI Assist works only on the hosts you tick here or with the robot button, the local terminal included. On by default, with no host ticked.
- **Keep what was sent in the AI record**: off by default, when the record keeps only sizes.
- AI Assist's keys are on [Keyboard shortcuts](#settings-keyboard-shortcuts), under **AI Assist**: **Take a suggestion** (**Right Arrow** by default), **Take one word** (**Ctrl+Right Arrow**), **Close a remark** (**Esc**) and **Turn AI Assist on or off** (**Ctrl+Shift+I**, the same as the robot button). The first three act only while a suggestion or remark shows; otherwise the keys go to the terminal as usual.

A suggestion is drawn over the terminal and is never part of its text: it isn't copied, selected, searched or written to a session log. Taking it types only the text, never Enter. A remark sits on a line of its own under the one you type, closes with **Esc** or a click, and goes when the line changes or a command runs; screen readers read both as the terminal's description. While remarks are on, the terminal's last line stays free for them, so nothing moves when one appears. **Esc** still reaches the terminal after closing a remark, so a shell or editor that uses it loses nothing. While typing goes to several panes at once, AI Assist stays quiet and comes back when that ends.

When the AI app has nothing to suggest, nothing shows. An answer that explains instead of finishing the command, or that is longer than 80 characters, is left out too. A suggestion shows only when it fits on the rest of the line, up to the terminal's right edge; it is never cut off, so taking one always types exactly what you see. When a remark says the line has a mistake (**//ERROR:**), that line gets no suggestion.

AI Assist starts the AI app with its tools off: Codex without your own Codex settings and with no MCP servers; Gemini CLI with no extensions, no MCP servers and no tools, set in a settings file in Shellglow's own folder that Gemini puts above your own settings (your own settings files are never changed). That folder holds only that file: if anything else appears in it, AI Assist asks nothing and Settings › AI Assist says so. If the record of AI use can't be written, AI Assist asks nothing. If Windows can't keep an AI app together with the programs it starts, the app isn't run.

Before anything is sent, secrets are taken out, along with your unlocked passwords and the names of your hosts, addresses and user. Nothing is sent while the terminal doesn't show what you type (a password prompt), while a full-screen program runs, or on a host you didn't tick. Each request is one line in the AI record. The red stop in the title bar ends AI Assist too: every request in flight or waiting stops at once, with the AI app and what it started. A policy can turn it off, limit the apps and models, or require hosts to be chosen; when it requires them, the robot button is still how you choose a host. When the robot button is greyed, its tooltip says why.

@index: AI Assist; Assist; suggestions; autocomplete; remarks; robot button; Claude Code; Codex; Gemini CLI; Ollama; ghost text

## Updates {#settings-updates}

- **Check for updates**: looks for a new version on the project's GitHub page once a day and offers it in the title bar. On by default.

When your organisation updates your copy for you, the row shows **Updates are managed by your organisation** and can't be changed. You can also check by hand from [About](#settings-about). See [Updates](#updates).

@index: updates; check for updates; new version

## About {#settings-about}

The last page tells you about this copy of Shellglow:

- the logo (or your organisation's), the name and the version, with the licence: free software under the GNU General Public License, version 3. **Powered by Shellglow** is always shown.
- **GitHub**, which opens the project's page.
- **Policies**, when your organisation has set any: every value a policy set, where it comes from (**Managed for this computer**, **Managed for you**, **Recommended for this computer** or **Recommended for you**) and whether it is **In effect**, **Not in effect** because a stronger policy decides it, or **Ignored** with the reason. **Back** returns to About.
- **Check for updates**, or **Update to** a new version when one was found, unless updates are managed by your organisation.
- What your organisation adds, when it sets it: a welcome message, a **Help** section with the help desk's name, phone, e-mail and **Helpdesk website**, and links to its own documentation.

@index: about; version; licence; policies in effect; help desk; support
