<!-- SPDX-License-Identifier: GPL-3.0-only -->
<!-- Generated from policy/schema.toml by shellglow-policy-gen. Do not edit. -->

# Policy reference

## Where policy is read from

| Platform | Managed | Recommended |
|---|---|---|
| Windows | `HKLM` and `HKCU`, `SOFTWARE\Policies\Shellglow` | The `Recommended` key below it |
| Linux and macOS | `/etc/shellglow/policies/managed/*.json` | `/etc/shellglow/policies/recommended/*.json` |

On Windows, the value name is the setting's key. Use a DWORD for a number and for on (1) or off (0),
REG_SZ for text, and REG_MULTI_SZ for a list.

On Linux and macOS, each file holds one JSON object. Files are read in name order and later ones win, except that a later file can make a limit stricter, never looser.

## Which value applies

The first of these that is set:

1. Managed policy for the machine
2. Managed policy for the user
3. The user's own setting
4. Recommended policy for the machine
5. Recommended policy for the user
6. The default

Managed policy fixes a setting. Recommended policy only chooses its starting value: the user can change it in
Settings, and goes back to the recommended value by giving up their own.

A value that is not allowed is ignored and reported. It never stops Shellglow.

## Values must be exact

Write each value exactly as the Allowed column shows it, in code: spelling, hyphens, underscores and
upper or lower case all count. The name in brackets only explains it.

In a list with fixed values, **one wrong entry makes Shellglow ignore the whole policy**, not only that
entry. The policy then has no effect, so what it was meant to limit is not limited by it. Other policies
and the user's own choice still apply, and Shellglow still starts.

For example, to let only Claude Code reach Shellglow through MCP, set `ai_access.allowed_programs` to `claude-code` and
`ai_access.web_allowed` to off: the list doesn't limit assistants on the web, which have that setting of their own.
With `claude_code` in the list, that policy is ignored and every program on the computer stays allowed, unless another policy or the
user's own choice says otherwise.

That example doesn't limit AI Assist, which sends to AI apps itself: set `ai_assist.allowed_providers` for that, or
`ai_assist.enabled` to off.

Programs are told apart by a key in their own settings, which other software run by the same user can read. The
list keeps out programs that aren't approved; it is no protection against hostile software.

| Program | `ai_access.allowed_programs` (MCP) | `ai_assist.allowed_providers` (AI Assist) |
|---|---|---|
| Claude Code | `claude-code` | `claude_code` |
| Claude Desktop | `claude` | not available |

After deploying a policy, open Settings, About, Policies on one computer. Each value is listed as In effect,
Not in effect or Ignored, with the reason.

## AI access policies

AI access is different. Every policy that is set applies, and each can only make the user's own
setting stricter.

## Interface

| Key | Type | Default | Allowed | Policy | Description |
|---|---|---|---|---|---|
| `ui.language` | choice | `auto` | auto, en, pt-PT, de, fr, es | managed, recommended | Language of the window. Auto follows the system. Example: `en` |
| `ui.theme` | choice | `auto` | auto, dark, light, high_contrast | managed, recommended | Colours of the window. Auto follows the system. Example: `dark` |
| `ui.accent` | text | empty | #RRGGBB or empty | managed, recommended | Colour of buttons, selections and other highlights, as #RRGGBB. Empty uses the theme's own. One that would be hard to read is adjusted. Example: `#1E6FD9` |
| `ui.reduced_motion` | on/off | off |  | managed, recommended | Turns off interface animations. The operating system setting is always honoured as well. |
| `ui.close_to_tray` | choice | `ask` | ask, tray, quit | managed, recommended | Shellglow can keep running in the system tray, so connections, forwarding and servers stay on. Example: `tray` |
| `ui.reduced_transparency` | on/off | off |  | managed, recommended | Replaces see-through surfaces with solid ones. The Windows setting for this is always honoured as well. |
| `ui.text_scale_percent` | number | 110 | 80 to 200 | managed, recommended | Size of interface text. An organisation may set any size from 80 to 200 percent. Example: `110` |

## Terminal

| Key | Type | Default | Allowed | Policy | Description |
|---|---|---|---|---|---|
| `terminal.font_family` | text | `JetBrains Mono` |  | managed, recommended | Font used in terminals. Example: `Cascadia Mono` |
| `terminal.font_size` | number | 13 | 6 to 72 | managed, recommended | Size of terminal text, in points. Example: `13` |
| `terminal.scrollback_lines` | number | 100000 | 0 to 1000000 | managed, recommended | How many lines each terminal keeps after they scroll off the top. Example: `100000` |
| `terminal.scrollback_memory_mb` | number | 1024 | 128 to 65536 | managed, recommended | How much memory the scrollback of all terminals together may take, in MB. Near it, older lines are kept in a compact form. Only when that isn't enough are the oldest lines let go. Example: `1024` |
| `terminal.cursor_shape` | choice | `block` | block, bar, underline | managed, recommended | Shape of the terminal cursor. Example: `bar` |
| `terminal.cursor_blink` | on/off | off |  | managed, recommended | Makes the terminal cursor blink. |
| `terminal.theme` | text | `auto` |  | managed, recommended | Colours used in terminals. Auto matches the interface theme. Example: `Yard Night` |
| `terminal.copy_on_select` | on/off | off |  | managed, recommended | Copies text to the clipboard as soon as it is selected. |
| `terminal.right_click_paste` | on/off | off |  | managed, recommended | Pastes the clipboard when the right mouse button is pressed, instead of opening a menu. |
| `terminal.warn_multiline_paste` | on/off | on |  | managed, recommended | Asks for confirmation before pasting text that has more than one line. |
| `terminal.detect_dangerous_paste` | on/off | on |  | managed, recommended | Asks for confirmation before pasting text that looks like a destructive command or hides control characters. |
| `terminal.paste_delay_ms` | number | 0 | 0 to 5000 | managed, recommended | Wait after each pasted line, in milliseconds. Helps slow serial devices keep up. Example: `0` |
| `terminal.bracketed_paste` | on/off | on |  | managed, recommended | Marks pasted text so that programs supporting it do not run it as typed input. |
| `terminal.bell` | choice | `visual` | none, visual, sound | managed, recommended | What happens when a program rings the terminal bell. Reserved: it has no effect yet. Example: `sound` |
| `terminal.word_delimiters` | text | ` \t()[]{}<>'",;\|` |  | managed, recommended | Characters that end a word when double-clicking to select. Example: ` ()[]{}<>",;\|:` |
| `terminal.bold_is_bright` | on/off | off |  | managed, recommended | Uses the bright variant of a colour for bold text. |
| `terminal.ligatures` | on/off | off |  | managed, recommended | Joins character sequences into ligatures when the font has them. Reserved: it has no effect yet. |
| `terminal.keyword_highlighting` | on/off | on |  | managed, recommended | Colours words such as "error" and "warning", and addresses, in terminal output. Turned off by policy, no host or session can turn it on. |
| `terminal.highlight_profile` | text | `standard` |  | managed, recommended | The id of the highlighting profile terminals use: a built-in one (Settings, Highlighting lists them, such as standard, network or cisco_ios), an organisation's profile as managed:&lt;id>, or a person's own. Set by policy, hosts and sessions can't choose another. An id that isn't a profile means standard. Example: `cisco_ios` |
| `terminal.highlight_custom_profiles` | on/off | on |  | managed, recommended | Whether people may make, change and use highlighting profiles of their own, and change the built-in ones. Off, only the built-in profiles as they come and the organisation's are used. |
| `terminal.highlight_import` | on/off | on |  | managed, recommended | Whether highlighting profiles may be imported from files. |
| `terminal.highlight_export` | on/off | on |  | managed, recommended | Whether highlighting profiles may be exported to files. |
| `terminal.highlight_managed_source` | text | empty |  | managed | Where the organisation's highlighting profiles are: an https:// address, a local path or a shared folder (never http://). It follows policy/highlight-profiles.schema.json; its profiles are offered read-only, with ids that start managed:. Fetched with the managed host directory; empty offers none. Example: `https://it.example.com/shellglow/highlighting.json` |
| `terminal.osc52_clipboard` | choice | `write` | off, write, read_write | managed, recommended | Whether programs in a terminal may put text on the local clipboard (OSC 52). They can never read it, so Copy and paste works the same as Copy only. Remote desktops have their own clipboard setting. Example: `read_write` |
| `terminal.hyperlinks` | on/off | on |  | managed, recommended | Makes links in terminal output clickable. |
| `terminal.activity_marker` | on/off | on |  | managed, recommended | Shows a marker on background tabs that have new output. |
| `terminal.confirm_close_running` | on/off | on |  | managed, recommended | Asks before closing a tab whose session is still running. |

## Logs

| Key | Type | Default | Allowed | Policy | Description |
|---|---|---|---|---|---|
| `terminal.log_output` | on/off | off |  | managed, recommended | Saves the output of every terminal to a file. |
| `terminal.log_folder` | text | empty |  | managed, recommended | Folder for terminal logs. Empty uses the Shellglow data folder. Example: `D:\Shellglow\Logs` |
| `terminal.log_timestamps` | on/off | on |  | managed, recommended | Adds the time to each logged line. |
| `logs.sessions_enabled` | on/off | on |  | managed, recommended | Keeps a local list of the sessions that were opened, for History. |
| `logs.retention_days` | number | 90 | 0 to 3650 | managed, recommended | Logs older than this are removed. 0 keeps them forever. Example: `90` |
| `logs.min_keep_days` | number | 0 | 0 to 3650 | managed, recommended | Logs younger than this can't be deleted, by hand, by age or to make room. 0 lets them be deleted at any time. Example: `0` |
| `logs.space_mb` | number | 2048 | 0 to 1000000 | managed, recommended | How much all session logs together may take. 0 means no limit. Example: `2048` |
| `logs.when_full` | choice | `delete_oldest` | delete_oldest, stop | managed, recommended | Logs younger than the days to keep, and bookmarked ones, are never deleted to make room. Example: `stop` |

## SSH

| Key | Type | Default | Allowed | Policy | Description |
|---|---|---|---|---|---|
| `ssh.keepalive_secs` | number | 60 | 0 to 86400 | managed, recommended | How often to send a keep-alive message. 0 turns it off. Example: `60` |
| `ssh.auto_reconnect` | on/off | on |  | managed, recommended | Reconnects when a connection drops. |
| `ssh.reconnect_max_delay_secs` | number | 60 | 1 to 3600 | managed, recommended | Waits get longer after each failed attempt, up to this limit. Example: `60` |
| `ssh.post_quantum` | on/off | on |  | managed, recommended | Prefers key exchange methods that resist future quantum computers. |
| `ssh.kex` | list | mlkem768x25519-sha256, curve25519-sha256, curve25519-sha256@libssh.org, diffie-hellman-group-exchange-sha256, diffie-hellman-group18-sha512, diffie-hellman-group17-sha512, diffie-hellman-group16-sha512, diffie-hellman-group15-sha512, diffie-hellman-group14-sha256, diffie-hellman-group-exchange-sha1, diffie-hellman-group14-sha1, diffie-hellman-group1-sha1 |  | tightens only | SSH key exchange methods Shellglow may offer. Policy can only remove methods. The SHA-1 ones are offered only to hosts that allow older algorithms. Example: `mlkem768x25519-sha256`, `curve25519-sha256` |
| `ssh.ciphers` | list | chacha20-poly1305@openssh.com, aes256-gcm@openssh.com, aes256-ctr, aes192-ctr, aes128-ctr, aes256-cbc, aes128-cbc |  | tightens only | SSH ciphers Shellglow may offer. Policy can only remove ciphers. The CBC ones are offered only to hosts that allow older algorithms. Example: `chacha20-poly1305@openssh.com`, `aes256-gcm@openssh.com` |
| `ssh.host_key_algorithms` | list | ssh-ed25519, ecdsa-sha2-nistp256, ecdsa-sha2-nistp384, ecdsa-sha2-nistp521, rsa-sha2-512, rsa-sha2-256, ssh-rsa |  | tightens only | Kinds of server key Shellglow may accept. Policy can only remove kinds. ssh-rsa (RSA with SHA-1) is offered only to hosts that allow older algorithms. Example: `ssh-ed25519`, `rsa-sha2-512` |
| `ssh.macs` | list | hmac-sha2-512-etm@openssh.com, hmac-sha2-256-etm@openssh.com, hmac-sha2-512, hmac-sha2-256, hmac-sha1 |  | tightens only | SSH message authentication codes Shellglow may offer. Policy can only remove them. hmac-sha1 is offered only to hosts that allow older algorithms. Example: `hmac-sha2-512-etm@openssh.com`, `hmac-sha2-256-etm@openssh.com` |
| `ssh.allow_legacy_algorithms` | on/off | off |  | managed, recommended | Lets users turn on old, weaker algorithms for hosts that need them. |
| `ssh.strict_host_keys` | choice | `ask` | ask, accept_new, strict | managed, recommended | What to do with a host key not seen before. A changed key is never accepted silently. Example: `accept_new` |
| `ssh.agent` | choice | `system` | off, system | managed, recommended | Which SSH agent supplies keys. Example: `off` |
| `ssh.agent_forwarding` | on/off | off |  | managed, recommended | Lets remote hosts use keys from the local agent. |
| `ssh.x11_forwarding` | on/off | off |  | managed, recommended | Shows remote graphical programs on an X server installed on this computer. |
| `ssh.x11_untrusted` | on/off | off |  | managed, recommended | Limits what forwarded graphical programs can do on this computer. This is the default for hosts and folders with no choice of their own: one set to trusted forwarding, such as a host imported with ForwardX11Trusted yes, stays trusted unless an organisation enforces this setting. Nothing is forwarded when the limit cannot be set up. |
| `ssh.compression` | on/off | off |  | managed, recommended | Compresses SSH traffic. Useful on slow links. |
| `ssh.monitoring` | on/off | on |  | managed, recommended | Shows processor, memory, disk and network use of the connected host. |
| `ssh.monitoring_interval_secs` | number | 5 | 1 to 3600 | managed, recommended | How often remote monitoring figures are refreshed. Left alone, a little over once a second. Example: `5` |
| `ssh.system_client` | on/off | off |  | managed, recommended | Lets a host that is set to use it connect through this computer's own ssh program, with Shellglow's policy passed on and no password given to it. No session uses it yet; turning it off now keeps it off. |
| `ssh_config.local_source` | choice | `off` | off, manual, watch | managed, recommended | Lets Shellglow list the hosts in ~/.ssh/config, with the files it includes from ~/.ssh and the system SSH folder. The OpenSSH import preview shows resolved settings. Watch warns about changes while the preview is open. Shellglow never writes to these files. Example: `manual` |
| `ssh_config.local_commands` | choice | `ask` | off, ask | managed, recommended | ProxyCommand, LocalCommand and KnownHostsCommand run programs on this computer. Never stops them, and the proxy commands of saved hosts too. Only once confirmed names a proxy command before its host is imported. Shellglow never runs Match exec. Example: `off` |

## Sessions

| Key | Type | Default | Allowed | Policy | Description |
|---|---|---|---|---|---|
| `sessions.allowed_protocols` | list | ssh, sftp, local_shell, wsl, telnet, rlogin, serial, mosh, ftp, s3, webdav, azure_blob, gcs, rdp, vnc, browser | `ssh`, `sftp`, `local_shell`, `wsl`, `telnet`, `rlogin`, `serial`, `mosh`, `ftp`, `s3`, `webdav`, `azure_blob`, `gcs`, `rdp`, `vnc`, `browser` | managed, recommended | Session types that may be opened. The "Disable" settings below are applied on top of this list. Example: `ssh`, `sftp` |
| `sessions.disable_local_shell` | on/off | off |  | managed | Blocks terminals that run on this computer. |
| `sessions.disable_serial` | on/off | off |  | managed | Blocks serial port sessions. |
| `sessions.disable_browser` | on/off | off |  | managed | Blocks browser sessions. |
| `sessions.disable_telnet_rlogin` | on/off | off |  | managed | Blocks Telnet and rlogin sessions, which are not encrypted. |
| `sessions.disable_ftp` | on/off | off |  | managed | Blocks FTP sessions. |
| `sessions.disable_s3` | on/off | off |  | managed | Blocks sessions to S3 storage. |
| `sessions.disable_webdav` | on/off | off |  | managed | Blocks sessions to WebDAV servers. |
| `sessions.disable_azure_blob` | on/off | off |  | managed | Blocks sessions to Azure Blob Storage. |
| `sessions.disable_gcs` | on/off | off |  | managed | Blocks sessions to Google Cloud Storage. |
| `sessions.disable_mosh` | on/off | off |  | managed | Blocks Mosh sessions. |
| `sessions.disable_vnc` | on/off | off |  | managed | Blocks VNC sessions. |
| `sessions.disable_rdp` | on/off | off |  | managed | Blocks RDP sessions. |

## Remote desktops

| Key | Type | Default | Allowed | Policy | Description |
|---|---|---|---|---|---|
| `desktop.client` | choice | `embedded` | embedded, system | managed, recommended | Where remote desktops open: in a tab, with Shellglow's own client, or in the system's program (Remote Desktop Connection, FreeRDP, a VNC viewer). A host can choose for itself. Example: `system` |
| `desktop.allow_embedded_rdp` | on/off | on |  | managed | Allows Shellglow's own RDP client. When off, RDP hosts open in the system's program, if that is allowed. |
| `desktop.allow_embedded_vnc` | on/off | on |  | managed | Allows Shellglow's own VNC client. When off, VNC hosts open in the system's program, if that is allowed. |
| `desktop.allow_external_clients` | on/off | on |  | managed | Allows starting the system's own program for a remote desktop. Shellglow can't apply its remote desktop rules inside another program. |
| `desktop.require_encryption` | on/off | off |  | managed, recommended | Refuses a remote desktop that is neither encrypted nor reached through SSH. RDP is always encrypted; this is about VNC. |
| `desktop.rdp_require_nla` | on/off | off |  | managed, recommended | Refuses RDP servers that only sign in on their own screen, after the session has started. |
| `desktop.require_certificate_verification` | on/off | off |  | managed, recommended | Refuses an RDP server whose certificate the system doesn't trust, instead of asking whether to accept it. |
| `desktop.allow_clipboard` | on/off | on |  | managed | Allows clipboard text to be shared with a remote desktop at all. When off, nothing is copied either way. |
| `desktop.clipboard` | choice | `off` | off, to_remote, from_remote, both | managed, recommended | Which way copied text may go between this computer and a remote desktop. Only text is shared, never files or pictures. Example: `to_remote` |
| `desktop.allow_saved_passwords` | on/off | on |  | managed | Allows a remote desktop to sign in with a host's saved password. When off, the password is asked for each time and is not kept. |
| `desktop.scaling` | choice | `fit` | fit, original, stretch | managed, recommended | How a remote screen is shown when it isn't the size of its pane. Example: `original` |
| `desktop.resolution` | text | `window` |  | managed, recommended | window makes the remote screen the size of its pane and follows it; or a fixed size such as 1920x1080. Example: `1920x1080` |
| `desktop.auto_reconnect` | on/off | on |  | managed, recommended | Connects again when a remote desktop's connection drops, waiting longer after each try. |
| `desktop.connect_timeout_seconds` | number | 20 | 5 to 120 | managed, recommended | How many seconds each step of connecting to a remote desktop may take. Example: `20` |
| `desktop.confirm_close` | on/off | on |  | managed, recommended | Asks before a tab or pane with a connected remote desktop is closed. |
| `desktop.keep_windows_key_local` | on/off | off |  | managed, recommended | The Windows (or Super) key acts on this computer instead of being sent to the remote desktop. |
| `desktop.rdp_color_depth` | choice | `32` | 32, 24, 16 | managed, recommended | How many colours an RDP server is asked for. Fewer needs less of the network. Example: `24` |
| `desktop.rdp_quality` | choice | `balanced` | best, balanced, low | managed, recommended | What an RDP server is asked to draw: wallpaper, animations and smooth fonts cost bandwidth. Example: `low` |
| `desktop.vnc_color_depth` | choice | `true` | true, high, low | managed, recommended | How many colours a VNC server is asked for. Fewer needs less of the network. Example: `high` |
| `desktop.vnc_encoding` | choice | `auto` | auto, zrle, trle, hextile, zlib, raw | managed, recommended | The picture encoding asked for first. Automatic prefers the best compression; Raw is the least work on a fast local network. Example: `zrle` |

## File transfer

| Key | Type | Default | Allowed | Policy | Description |
|---|---|---|---|---|---|
| `sftp.enabled` | on/off | on |  | managed, recommended | Allows the file browser and SFTP transfers. |
| `sftp.max_parallel` | number | 4 | 1 to 32 | managed, recommended | How many files are transferred at the same time. Example: `4` |
| `sftp.preserve_dates` | on/off | on |  | managed, recommended | Keeps modification dates when transferring files. |
| `sftp.confirm_overwrite` | on/off | on |  | managed, recommended | Asks before replacing a file that already exists. |
| `sftp.show_hidden` | on/off | off |  | managed, recommended | Shows hidden files in the file browser. |
| `sftp.follow_terminal` | on/off | on |  | managed, recommended | Moves the file browser to the folder the terminal is in. |
| `transfer.allow_upload` | on/off | on |  | managed | Allows copying files from this computer to servers. |
| `transfer.allow_download` | on/off | on |  | managed | Allows copying files from servers to this computer. |
| `transfer.allow_remote_to_remote` | on/off | on |  | managed | Allows copying files from one server to another through this computer. Uploads and downloads must be allowed too. |
| `transfer.allow_remote_modify` | on/off | on |  | managed | Allows renaming, creating folders and saving edited files on servers. Uploads have their own setting. |
| `transfer.allow_remote_delete` | on/off | on |  | managed | Allows removing files and folders from servers, including the source of a move. |
| `transfer.allow_permission_edit` | on/off | on |  | managed | Allows changing the permissions of files on servers. |
| `transfer.keep_queue` | on/off | on |  | managed, recommended | Keeps the transfer queue on this computer so unfinished transfers can go on after Shellglow restarts. Passwords are never kept. |
| `transfer.history_days` | number | 30 | 0 to 3650 | managed, recommended | How long finished transfers stay in the history. 0 keeps none. Example: `30` |
| `transfer.allow_scheduled` | on/off | on |  | managed | Allows transfers that start later or after another one. They run only while Shellglow is open. |
| `transfer.allow_external_drag` | on/off | on |  | managed | Allows files to be dragged between Shellglow and programs such as Explorer or a file manager. |
| `transfer.max_per_host` | number | 0 | 0 to 32 | managed, recommended | How many files are transferred at the same time with one server. 0 means no limit of its own. Example: `0` |
| `transfer.bandwidth_kib` | number | 0 | 0 to 1048576 | managed, recommended | The most all transfers together may use. 0 means no limit. Example: `0` |
| `transfer.upload_kib` | number | 0 | 0 to 1048576 | managed, recommended | The most all uploads together may use. 0 means no limit. Example: `0` |
| `transfer.download_kib` | number | 0 | 0 to 1048576 | managed, recommended | The most all downloads together may use. 0 means no limit. Example: `0` |
| `transfer.host_bandwidth_kib` | number | 0 | 0 to 1048576 | managed, recommended | The most the transfers with one server may use together. 0 means no limit. Example: `0` |
| `transfer.minimum_verification` | choice | `never` | never, when_supported, always | managed, recommended | The least checking every copied file gets. Always reads each copy back and compares its SHA-256; a file that cannot be checked counts as failed. Example: `when_supported` |
| `transfer.retries` | number | 3 | 0 to 20 | managed, recommended | How many times a transfer that failed because of the connection is tried again, waiting longer each time. 0 never retries. Example: `3` |
| `transfer.audit` | on/off | off |  | managed, recommended | Writes down each transfer's places, paths, size and result in a file in the profile. Never what a file holds. Applies from the next start. |

## Documents

| Key | Type | Default | Allowed | Policy | Description |
|---|---|---|---|---|---|
| `editor.open_files` | on/off | on |  | managed, recommended | Opens a file from the Files page in a tab in Shellglow. When off, it opens in the program your system has for it. Edit and Open in another program stay in the file's menu either way. |
| `editor.word_wrap` | on/off | off |  | managed, recommended | Wraps lines that are wider than the pane when a document opens. Each document can be changed from its toolbar. |
| `editor.line_numbers` | on/off | on |  | managed, recommended | Numbers the lines of a document. |
| `editor.tab_width` | number | 4 | 1 to 16 | managed, recommended | How many columns a tab takes in a document. Example: `4` |
| `editor.insert_spaces` | on/off | on |  | managed, recommended | The Tab key adds spaces in a new document. When off, it adds a tab. A file that already has its own indentation keeps it. |

## Port forwarding

| Key | Type | Default | Allowed | Policy | Description |
|---|---|---|---|---|---|
| `forwarding.enabled` | on/off | on |  | managed, recommended | Allows local, remote and dynamic SSH port forwarding. |
| `forwarding.allow_non_loopback_bind` | on/off | off |  | managed, recommended | Allows forwarded ports to listen on addresses other computers can reach. |
| `forwarding.auto_start` | on/off | on |  | managed, recommended | Starts saved port forwards that are marked to start with the application. |

## Snippets and macros

| Key | Type | Default | Allowed | Policy | Description |
|---|---|---|---|---|---|
| `snippets.enabled` | on/off | on |  | managed, recommended | Allows saved commands. |
| `macros.enabled` | on/off | on |  | managed, recommended | Allows recording and replaying of keystrokes. |

## History

| Key | Type | Default | Allowed | Policy | Description |
|---|---|---|---|---|---|
| `history.enabled` | on/off | on |  | managed, recommended | Keeps a local history of connections and commands. |

## Network tools

| Key | Type | Default | Allowed | Policy | Description |
|---|---|---|---|---|---|
| `tools.port_scanner` | on/off | on |  | managed, recommended | Allows scanning a host for open ports. |
| `tools.network_scanner` | on/off | on |  | managed, recommended | Allows scanning a network for hosts. |
| `tools.wake_on_lan` | on/off | on |  | managed, recommended | Allows sending Wake-on-LAN packets. |

## Local servers

| Key | Type | Default | Allowed | Policy | Description |
|---|---|---|---|---|---|
| `servers.enabled` | on/off | off |  | managed, recommended | Allows the local servers in Tools, where you can make this computer a server. Turning on a server there turns this on too. Each server also has its own switch, and nothing runs until you start it. |
| `servers.allow_non_loopback` | on/off | off |  | managed, recommended | When off, only programs on this computer can reach your servers. |
| `servers.http` | on/off | off |  | managed, recommended | Lets you start it from Local Servers. It shares a folder as a web page. |
| `servers.tftp` | on/off | off |  | managed, recommended | Lets you start it from Local Servers. It sends files to network devices. |
| `servers.ftp` | on/off | off |  | managed, recommended | Lets you start it from Local Servers. It shares a folder over FTP. |
| `servers.ssh` | on/off | off |  | managed, recommended | Lets you start it from Local Servers. It shares a folder over SFTP. |
| `servers.telnet` | on/off | off |  | managed, recommended | Lets you start it from Local Servers. It opens a terminal on this computer, unencrypted. |
| `servers.cron` | on/off | off |  | managed, recommended | Lets you start it from Local Servers. It runs commands at set times. |
| `servers.dhcp` | on/off | off |  | managed, recommended | Lets you start it from Local Servers. It hands addresses to devices on your network. |
| `servers.dns` | on/off | off |  | managed, recommended | Lets you start it from Local Servers. It answers names from a list. |
| `servers.iperf` | on/off | off |  | managed, recommended | Lets you start it from Local Servers. Another Shellglow can measure the network with it. |
| `servers.ntp` | on/off | off |  | managed, recommended | Lets you start it from Local Servers. It tells devices this computer's time. |
| `servers.syslog` | on/off | off |  | managed, recommended | Lets you start it from Local Servers. Devices send it their log lines, which are kept in a file. |

## Vault

| Key | Type | Default | Allowed | Policy | Description |
|---|---|---|---|---|---|
| `vault.auto_lock_minutes` | number | 15 | 0 to 1440 | managed, recommended | Locks the vault after this long without use, or never. Example: `15` |
| `vault.pin_first_open` | on/off | on |  | managed, recommended | Each time Shellglow starts, the first unlock needs the master password; the PIN works for the locks after it. Turned off, the PIN also opens Shellglow when it starts. |
| `vault.pin_max_hours` | number | 12 | 1 to 720 | managed, recommended | After this many hours since the master password was typed, the PIN stops working until the master password is typed again. Example: `12` |
| `vault.pin_never_expires` | on/off | off |  | managed, recommended | The PIN keeps working however long ago the master password was typed. An organisation that sets the hours turns this off unless it sets it too. |
| `vault.require_user_binding` | on/off | on |  | managed, recommended | Refuses to create or open a vault that isn't tied to the signed-in account. Turn off only where the computer has no way to tie it. |
| `vault.allow_os_unlock` | on/off | on |  | managed, recommended | Lets people choose to open the vault with the signed-in account when Shellglow starts, without the master password. Off as well while policy fixes 'Ask for the master password the first time Shellglow opens' on. |
| `vault.allow_recovery_code` | on/off | on |  | managed, recommended | Offers a recovery code when a vault is made. It opens the vault on any computer, for when the password or the account is lost. |
| `vault.kdf_profile` | choice | `rfc9106-first` | rfc9106-first, rfc9106-second | managed, recommended | How hard the master password is to guess from a stolen vault file. Computers with less than 8 GiB of memory always use the second option. Example: `rfc9106-second` |
| `vault.min_password_length` | number | 10 | 10 to 128 | managed, recommended | The fewest characters a new master password may have. Example: `10` |
| `vault.allow_pin` | on/off | on |  | managed, recommended | Allows a PIN that unlocks Shellglow instead of the master password. It is kept only inside the vault, and beside it, encrypted, when it may open Shellglow at start. |
| `vault.pin_min_length` | number | 4 | 4 to 12 | managed, recommended | The fewest characters a PIN may have, from 4 to 12. Example: `4` |
| `vault.pin_attempts` | number | 5 | 1 to 10 | managed, recommended | Wrong PINs in a row before only the master password unlocks. Example: `5` |
| `vault.app_lock` | on/off | off |  | managed, recommended | Hides the whole application, not only the secrets, while the vault is locked. |
| `vault.providers` | list | vault | `vault`, `onepassword`, `protonpass`, `passbolt`, `bitwarden`, `keepassxc` | managed, recommended | Where passwords may be read from. Example: `vault`, `onepassword` |
| `vault.require_external_provider` | on/off | off |  | managed, recommended | Passwords are never kept in Shellglow's own vault: hosts read them from a password manager, or ask each time. |
| `vault.required_providers` | list | empty | `vault`, `onepassword`, `protonpass`, `passbolt`, `bitwarden`, `keepassxc` | managed, recommended | Hosts may only read passwords from these. Empty allows every source that is set up. Asking each time is always allowed. Example: `vault`, `onepassword` |
| `vault.onepassword_accounts` | list | empty |  | managed, recommended | Sign-in addresses (acme.1password.com) or account ids. Empty allows every account. Example: `acme.1password.com` |
| `vault.onepassword_vaults` | list | empty |  | managed, recommended | Vault ids or names. A name allows any vault of that name, also one a person renames to it: list ids for a strict limit. A reference is checked as written, so list both when hosts use either. Empty allows every vault. Example: `Engineering`, `ckq3x7v2m5n8p4r6t9w1y0z2ab` |
| `vault.protonpass_vaults` | list | empty |  | managed, recommended | Share ids, as in pass://share/item/field. Empty allows every vault. Example: `Lq6vT1pK0b8xYwZ2rN4mJ7sQ9cE3hF5g` |
| `vault.passbolt_address` | text | empty |  | managed, recommended | The https address of the Passbolt server passwords are read from. The account's key and passphrase are kept in the built-in vault, never here. Example: `https://passbolt.example.com` |
| `secrets.allow_installers` | on/off | on |  | managed, recommended | When a password manager's program is missing (Proton Pass's pass-cli), offers to run its maker's official installer in a terminal tab the person watches, after asking. Off hides that offer; the installation page and the command are still shown. |
| `vault.provider_cache_seconds` | number | 0 | 0 to 86400 | managed, recommended | Seconds a password read from a password manager stays in memory, so it isn't asked for again. 0 asks each time. It is wiped when Shellglow locks or closes, and never written anywhere. Example: `0` |
| `vault.max_cache_seconds` | number | 3600 | 0 to 86400 | tightens only | The most Keep passwords from password managers may be set to, in seconds. 0 forbids keeping them. Example: `3600` |
| `vault.save_passwords` | choice | `ask` | ask, always, never | managed, recommended | Whether passwords typed when connecting are saved in the vault. Example: `always` |

## Hosts

| Key | Type | Default | Allowed | Policy | Description |
|---|---|---|---|---|---|
| `hosts.managed_source` | text | empty |  | managed, recommended | Where the organisation's host list is: an https:// address, a local path or a shared folder (never http://). It follows policy/managed-hosts.schema.json and shows read-only under Managed by your organisation. Empty shows none. Example: `https://intranet.example.com/shellglow/hosts.json` |
| `hosts.managed_refresh_minutes` | number | 60 | 5 to 10080 | managed, recommended | Minutes between fetches of the managed host directory. The last good copy is used meanwhile, and at start. Example: `60` |
| `hosts.check_reachability` | on/off | on |  | managed, recommended | Now and then, Shellglow opens one connection to each saved host's port to see whether it answers, without signing in, and greys out hosts that keep not answering. Hosts reached through another host or a proxy, serial ports and this computer's shells are never checked. |
| `hosts.hide_offline` | on/off | off |  | managed, recommended | Leaves hosts that don't answer out of the Hosts page. Set with Hide offline on that page. |
| `hosts.hide_grouped` | on/off | off |  | managed, recommended | Hosts in a group show only inside their group, also while searching or filtering by tag. Set with Hide grouped on the Hosts page. |

## AI access

| Key | Type | Default | Allowed | Policy | Description |
|---|---|---|---|---|---|
| `ai_access.enabled` | on/off | off |  | tightens only | Lets AI tools use Shellglow through MCP. |
| `ai_access.autonomy` | choice | `assisted` | assisted, semi, full | tightens only | Assisted: you review and approve actions before the AI makes changes. Semi-autonomous: the AI can perform approved routine actions independently and asks before anything outside those permissions. Fully autonomous: the AI can act independently within your permissions and configured safety limits. A profile never gives an AI program more than the rules do: it only decides how often a person is asked. As a policy this is the highest profile people can use, also when they raise one for a while. It can't be recommended: everyone starts with Assisted and chooses more themselves. Example: `semi` |
| `ai_terminals.handling` | choice | `dedicated` | background, dedicated, ask | managed, recommended | Background: run authorized operations without opening additional terminal tabs. Dedicated terminal: open a separate terminal so you can watch the AI work and take over at any time. Ask me: choose whether the AI should open a new terminal, use a selected session or work in the background. Example: `ask` |
| `ai_access.session_handling_allowed` | list | background, dedicated, ask | `background` (Background), `dedicated` (Dedicated terminal), `ask` (Ask me) | tightens only | The ways of working people can choose from under 'Where AI programs work'. Leave out background to require that every command an AI program runs is shown. Leave only dedicated to require a tab of its own for each program. When the way a person chose isn't listed, the most visible listed way is used. List background or dedicated with ask: ask alone leaves nothing to choose, and AI programs can then run no commands or snippets. Example: `background`, `dedicated` |
| `ai_terminals.focus_new` | on/off | off |  | managed, recommended | Off: it opens in a tab beside yours and you stay where you are. |
| `ai_terminals.reuse` | on/off | on |  | managed, recommended | An AI program keeps one tab for each host instead of opening a new one every time. |
| `ai_terminals.keep_open` | on/off | on |  | managed, recommended | Off: a view of an AI program's commands closes a few minutes after the last one ended. Terminals are never closed for you. |
| `ai_terminals.activity_marks` | on/off | on |  | managed, recommended | A mark on the tab while it does something. Who a terminal listens to is always shown. |
| `ai_access.share_terminals` | on/off | on |  | tightens only | You share a terminal from its tab menu and confirm it each time. Off: AI programs type only into terminals they opened. |
| `ai_access.window_minutes` | number | 15 | 1 to 1440 | tightens only | Counted from its first change you weren't asked about. Then it is paused until you let it go on. Example: `15` |
| `ai_access.max_changes_per_window` | number | 50 | 1 to 100000 | tightens only | Only changes you weren't asked about count; looking never does. At the limit it is paused until you let it go on. Example: `50` |
| `ai_access.max_changes_per_minute` | number | 20 | 1 to 600 | tightens only | More than this are refused until the minute has room again. Example: `20` |
| `ai_access.max_failures` | number | 3 | 1 to 100 | tightens only | A change that couldn't be carried out counts. A command that ran and reported an error doesn't. Example: `3` |
| `ai_access.max_hosts` | number | 1 | 1 to 64 | tightens only | While it changes something on this many hosts, changes on another are refused. Example: `1` |
| `ai_access.elevation_allowed` | on/off | on |  | tightens only | Lets people give one AI program a higher profile on one host for some minutes. It never goes past 'How much AI programs do on their own'. |
| `ai_access.elevation_minutes` | number | 15 | 5 to 60 | tightens only | The longest one AI program can be given a higher profile on one host. It ends by itself. Example: `15` |
| `ai_access.max_mode` | choice | `ask` | off, read, ask, ask_once, allow | tightens only | The most an AI tool may ever be given. Example: `ask_once` |
| `ai_access.allowed_tools` | list | \* |  | tightens only | What AI tools may use. \* means everything. Empty means nothing. Example: `list_hosts`, `read_terminal`, `run_command` |
| `ai_access.allowed_tiers` | list | read, act, transfer | `read` (Read), `act` (Act), `transfer` (Transfer) | tightens only | read: tools that only look. act: tools that run commands, type into sessions, open and close sessions and start or stop forwards. transfer: tools that write, send, fetch or delete files. Example: `read`, `act` |
| `ai_access.allowed_programs` | list | claude-code, claude, codex, cursor, gemini, lmstudio, vscode, windsurf, other | `claude-code` (Claude Code), `claude` (Claude Desktop), `codex` (Codex), `cursor` (Cursor), `gemini` (Gemini CLI), `lmstudio` (LM Studio), `vscode` (VS Code), `windsurf` (Windsurf), `other` (Other programs) | tightens only | The AI programs that may use Shellglow. Other programs: those set up with the command by hand. Assistants on the web have their own setting. Claude Code and Claude Desktop are two programs with a value each: claude-code and claude. Here Claude Code is written with a hyphen (claude-code); in 'AI apps that AI Assist may use' it is written with an underscore (claude_code). This list doesn't limit assistants on the web: to allow only the programs listed, also set 'Allow assistants on the web' (ai_access.web_allowed) to Disabled. AI Assist has its own list, 'AI apps that AI Assist may use'. Programs are told apart by a key in their own settings, which other software run by the same user can read: the list keeps out programs that aren't approved, but is no protection against hostile software. Example: `claude-code`, `claude` |
| `ai_access.local_folders` | list | empty |  | tightens only | Uploads must come from, and downloads go into, one of these folders. Empty means none. Example: `C:\AI transfers`, `/srv/ai-transfers` |
| `ai_access.allowed_hosts` | list | \* |  | tightens only | Hosts AI tools may reach. \* means every host. Empty means none. Example: `*.prod.example.com`, `10.20.0.*` |
| `ai_access.denied_commands` | list | empty |  | tightens only | Commands AI tools may never run. \* matches any text. Example: `rm -rf *`, `shutdown`, `reboot` |
| `ai_access.max_session_minutes` | number | 525600 | 1 to 525600 | tightens only | AI access stays on until you turn it off. A smaller number turns it off by itself after that long; 525600 is a year. Example: `525600` |
| `notices.ai_questions` | on/off | on |  | managed, recommended | Shows a notification of the system when an AI program asks for something and Shellglow isn't in front. The question is answered in Shellglow. |
| `ai_access.web_allowed` | on/off | off |  | tightens only | Lets assistants you use in a web browser connect through a tunnel you open. Off until you turn it on. Each still needs your rules and your answers. |
| `ai_web.port` | number | 47821 | 1024 to 65535 | managed, recommended | Where Shellglow listens on this computer for your tunnel. Nothing outside this computer can reach it without one. Example: `47821` |

## Assist

| Key | Type | Default | Allowed | Policy | Description |
|---|---|---|---|---|---|
| `ai_assist.enabled` | on/off | off |  | tightens only | Suggests how to finish what you type and remarks on commands, through an AI app you chose. Off until you turn it on. It only suggests: nothing runs unless you press Enter. |
| `ai_assist.allowed_providers` | list | claude_code, codex, gemini, ollama, ollama_cloud | `claude_code` (Claude Code), `codex` (Codex), `gemini` (Gemini CLI), `ollama` (Ollama on this computer), `ollama_cloud` (Ollama cloud models) | tightens only | The AI apps that AI Assist may send to. Policy can only remove apps. Here Claude Code is written with an underscore (claude_code); in 'AI programs allowed' it is written with a hyphen (claude-code). Claude Desktop has no value here, because AI Assist can't use it. Example: `claude_code`, `codex` |
| `ai_assist.allowed_models` | list | \* |  | tightens only | Models as app:model, for example ollama:qwen2.5-coder. \* matches any text. Empty means none. Example: `ollama:qwen2.5-coder`, `claude_code:*` |
| `ai_assist.autocomplete` | on/off | on |  | tightens only | Shows how a command could go on, in lighter text after the cursor. Right Arrow takes it. |
| `ai_assist.remarks` | on/off | on |  | tightens only | Shows a short note under the line when a command looks wrong or failed. |
| `ai_assist.context_lines` | number | 10 | 0 to 200 | tightens only | How many lines above the prompt go with each request, after secrets are taken out. 0 sends only the line you type. Example: `10` |
| `ai_assist.per_host_opt_in` | on/off | on |  | tightens only | AI Assist works only on the hosts you pick below. The robot button in a terminal's toolbar adds or removes that terminal's host. The local terminal counts as one. |
| `ai_assist.log_content` | on/off | off |  | tightens only | Writes each request and answer, with secrets taken out, into the record of AI use. Without it the record keeps only sizes. |
| `ai_assist.provider` | choice | `none` | none, claude_code, codex, gemini, ollama, ollama_cloud | managed, recommended | The AI app that AI Assist asks. It runs as you, signed in with your own account. Example: `claude_code` |
| `ai_assist.model` | text | empty |  | managed, recommended | The model the AI app uses. Empty uses the app's own choice. Example: `qwen2.5-coder` |
| `ai_assist.effort` | text | empty |  | managed, recommended | How hard the model thinks, where the app and model let it be chosen. Empty uses the app's own choice. Example: `high` |
| `ai_assist.answer_quickly` | on/off | off |  | managed, recommended | Tells the model to answer without thinking first. Not recommended: it can make AI Assist much worse, and how much faster it gets differs from model to model. Try a lower reasoning effort first. |

## Keyboard shortcuts

| Key | Type | Default | Allowed | Policy | Description |
|---|---|---|---|---|---|
| `keyboard.shortcuts` | list | empty |  | managed, recommended | Only the shortcuts changed from their defaults, each as action=keys (app.palette=Ctrl+Shift+P), or action= for none. Unknown actions and keys the system keeps are ignored and logged. Set by policy, the whole list applies and can't be changed. Settings, Keyboard shortcuts lists the actions. Example: `app.palette=Ctrl+Shift+P`, `app.hosts=` |
| `ai_assist.accept_key` | choice | `right` | right, end, alt_right | managed, recommended | Takes the whole suggestion while one shows. Otherwise the key goes to the terminal as usual. Example: `end` |
| `ai_assist.accept_word_key` | choice | `ctrl_right` | ctrl_right, alt_f, none | managed, recommended | Takes the next word of a suggestion while one shows. Example: `alt_f` |
| `ai_assist.dismiss_key` | choice | `escape` | escape, none | managed, recommended | Closes a remark while one shows. A click, or changing the line, closes it too. Example: `none` |
| `ai_assist.toggle_shortcut` | choice | `ctrl_shift_i` | ctrl_shift_i, ctrl_alt_i, none | managed, recommended | The same as the robot button in the terminal's toolbar. Example: `ctrl_alt_i` |

## Branding

| Key | Type | Default | Allowed | Policy | Description |
|---|---|---|---|---|---|
| `branding.company_name` | text | empty |  | managed | Your organisation's name. Where Shellglow would say Managed by your organisation it says Managed by and this name. It is also added to the window title; it never replaces the name Shellglow. Example: `Acme` |
| `branding.accent` | text | empty | #RRGGBB or empty | managed | Accent colour as #RRGGBB, for everyone: people can't choose their own while it is set. It is adjusted when its contrast is too low. Empty leaves the choice to them. Example: `#1E6FD9` |
| `branding.logo_path` | text | empty |  | managed | Where the company logo is, shown in place of Shellglow's at the top of the bar on the left. A square image (1:1) is recommended: the space is small and square, so a wide logo is shown whole but very small. An https:// address, a full local path or a shared folder (UNC). PNG or SVG, at most 1 MB and 2048 x 2048 pixels. Fetched in the background and kept; start-up never waits for it. Example: `https://intranet.example.com/branding/logo.svg` |
| `branding.logo_sha256` | text | empty | 64 hexadecimal characters or empty | managed | SHA-256 of the logo file. When it doesn't match, the default logo is used. Required for a logo from https://. Example: `9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08` |
| `branding.splash_logo_path` | text | empty |  | managed | Logo shown for a moment while Shellglow opens. Same rules as the logo file. Example: `\\fileserver\branding\splash.png` |
| `branding.splash_logo_sha256` | text | empty | 64 hexadecimal characters or empty | managed | SHA-256 of the start-up logo. Example: `9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08` |
| `branding.about_logo_path` | text | empty |  | managed | Logo shown on the About page, above Powered by Shellglow. Same rules as the logo file. Example: `C:\ProgramData\Acme\about-logo.png` |
| `branding.about_logo_sha256` | text | empty | 64 hexadecimal characters or empty | managed | SHA-256 of the About logo. Example: `9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08` |
| `branding.window_title_suffix` | text | empty |  | managed | Added to the window title after a dot, for example Shellglow · Acme. Example: `Acme` |
| `branding.helpdesk_name` | text | empty |  | managed | Who helps people here; shown on the About page with the contact details below. Example: `Acme IT Service Desk` |
| `branding.helpdesk_email` | text | empty |  | managed | Helpdesk email address, shown on the About page. Example: `servicedesk@example.com` |
| `branding.helpdesk_phone` | text | empty |  | managed | Helpdesk phone number, shown on the About page. Example: `+44 20 7946 0000` |
| `branding.notice_must_accept` | on/off | off |  | managed | When on, the start-up notice must be accepted; declining it closes Shellglow. |
| `branding.welcome_message` | text | empty |  | managed | A message shown once each time Shellglow starts, and on the About page. Example: `Welcome to Shellglow. Production hosts are under Managed by your organisation.` |
| `branding.docs_links` | list | empty |  | managed | Links shown on the About page, each written as Label\|https://address. Entries that aren't https:// are left out. Example: `IT handbook\|https://intranet.example.com/it`, `Request access\|https://servicedesk.example.com/ssh` |
| `branding.login_banner` | text | empty |  | managed | Text that users must acknowledge when the application starts. Example: `Authorised use only. Activity may be monitored and recorded.` |
| `branding.support_url` | text | empty | an https:// address or empty | managed | The helpdesk's web address, shown on the About page. It must start with https://. Example: `https://help.example.com/shellglow` |

## Sharing

| Key | Type | Default | Allowed | Policy | Description |
|---|---|---|---|---|---|
| `sharing.enabled` | on/off | on |  | managed, recommended | Allows exporting hosts, snippets and what belongs to them to a file. Secrets are never included. |
| `sharing.locations` | list | empty |  | managed, recommended | Folders hosts may be exported to, including the folders inside them. Empty allows any folder. Example: `\\fileserver\shared\shellglow`, `/srv/shared` |

## Updates

| Key | Type | Default | Allowed | Policy | Description |
|---|---|---|---|---|---|
| `updates.check` | on/off | on |  | managed, recommended | Looks for a new version on the project's GitHub page once a day, and offers it in the title bar. |

## Scripting

| Key | Type | Default | Allowed | Policy | Description |
|---|---|---|---|---|---|
| `scripts.enabled` | on/off | on |  | managed, recommended | Lets people run Lua scripts inside Shellglow. Turned off, no script runs, and none can be written or imported. |
| `scripts.allow_create` | on/off | on |  | managed, recommended | Lets people write scripts of their own and copy the ones that come with Shellglow. |
| `scripts.allow_edit` | on/off | on |  | managed, recommended | Lets people change, rename and delete scripts and modules in their library. |
| `scripts.allow_import` | on/off | on |  | managed, recommended | Lets people add scripts from files. An imported script still asks before it runs. |
| `scripts.allow_export` | on/off | on |  | managed, recommended | Lets people save scripts to files outside Shellglow. |
| `scripts.allow_scheduled` | on/off | on |  | managed, recommended | Lets scripts run at set times while Shellglow is open, with approvals given beforehand. Shellglow has no screen to schedule a script yet: this decides it ahead of time. |
| `scripts.allow_remote_execution` | on/off | on |  | managed, recommended | Lets an approved script run commands on the servers it was approved for. |
| `scripts.allow_terminal_control` | on/off | on |  | managed, recommended | Lets an approved script read and type in the open terminals a person chose for it. Password prompts are always left out. |
| `scripts.allow_remote_files` | on/off | on |  | managed, recommended | Lets an approved script read, write and copy files on the servers it was approved for. |
| `scripts.allow_local_files` | on/off | on |  | managed, recommended | Lets an approved script use files in the folders it was approved for, and save reports and downloads there. |
| `scripts.allow_persistent_approvals` | on/off | on |  | managed, recommended | Lets you approve one exact version of a script for good. Turned off, every run that needs a permission asks. |
| `scripts.require_signed` | on/off | off |  | managed, recommended | Runs only scripts and modules signed with a key listed under Trusted script signers, and the scripts that come with Shellglow. A signed script still asks for its permissions. |
| `scripts.trusted_signers` | list | empty |  | managed | Public keys whose signatures on scripts count: Ed25519 keys, 32 bytes each, in Base64. Example: `t+/+A+CGpDHW1gCxHi0XXatOEFoOF9ZfntqEUA6cUpw=` |
| `scripts.require_process_isolation` | on/off | off |  | managed, recommended | Where Shellglow's script process is installed beside it, every script already runs in it, shut in by the system, and Shellglow can end it at any time. Turned on, scripts don't run where there is no such process; turned off, your own scripts and the ones that come with Shellglow then run inside Shellglow. Scripts you import, or that turn up in the scripts folder, only ever run in that process. |
| `scripts.max_duration_secs` | number | 600 | 1 to 600 | managed, recommended | How long a script may run, in seconds, before it is stopped. Example: `600` |
| `scripts.max_memory_mb` | number | 64 | 8 to 64 | managed, recommended | How much memory one script may use, in megabytes. Example: `64` |
| `scripts.max_concurrency` | number | 8 | 1 to 8 | managed, recommended | How many connections, commands and file operations one script may have running at the same time. Example: `8` |
| `scripts.max_targets` | number | 100 | 1 to 100 | managed, recommended | How many hosts one run of a script may reach. Example: `100` |
| `scripts.max_output_kb` | number | 1024 | 1 to 1024 | managed, recommended | How much a script may write to its output, in kilobytes, before it is stopped. Example: `1024` |
| `scripts.history_days` | number | 30 | 0 to 3650 | managed, recommended | How many days the list of finished runs is kept. It holds no output. 0 keeps none. Example: `30` |
