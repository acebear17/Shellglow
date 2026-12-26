# Hosts {#hosts}

The **Hosts** page is your address book. Each host is one place you connect to: a server, a router, a virtual machine, a remote desktop or a shell on this computer.

At the top of the page:

- the box **Find a host, or type ssh user@host** searches your hosts as you type, and connects to what you typed when you press **Enter** (see [Connecting for the first time](#start-quick));
- **Connect**, **New host** and **New group**;
- the tags you use, a sort choice (**By name**, **By last used**, **By address**).

While you have no hosts yet, the page offers **Import** to bring them in. Once you have some, **Import** and **Export** are in **Settings** › **Hosts**.

Below, the page lists your **Groups**, your **Hosts**, the shells of **This computer** and your **History**.

Click a host to connect. The dot on a host is the same as the dot on its tab: green when it is connected now, amber while it is connecting or trying again, and red when its session couldn't connect or the connection dropped. A greyed-out icon means the host doesn't answer (see [Offline hosts](#hosts-offline)), and a star means it is a favourite. The pencil button opens the host editor, and the **More** button (or a right-click) opens a menu with **Connect**, **Files on this host**, **Edit**, **Duplicate**, **Favourite**, **Copy link** and **Delete**. A deleted host can be brought back with **Undo** for a few seconds.

From the keyboard, **Tab** goes to a list of cards and the arrow keys move between them. **Enter** connects, and the **Menu** key or **Shift+F10** opens the menu.

You can also press **Ctrl+Shift+H** from anywhere to come back to this page.

@index: hosts; host list; address book; servers; Ctrl+Shift+H

## Adding and editing a host {#hosts-add}

Choose **New host** to open the host editor. It slides in from the right. To change a host later, click its pencil button (**Edit**).

The common fields come first:

- **Type**: the kind of connection, SSH unless you choose another (see [Kinds of connection](#hosts-protocols)).
- **Label**: the name shown in your list. It is optional; without one, the address is used.
- **Address** and **Port**: where the host is. Leave the port empty to use the usual one.
- **Group**: where the host goes in your list (see [Groups](#hosts-groups)).
- **Username** and **Password**: see [Signing in](#hosts-sign-in).
- **Key** and **Sign-in**: see [Keys on a host](#hosts-keys).
- **Tags**: words separated by commas, such as **prod, web**.

Further down are sections you open by clicking their names:

- **Getting there**: jump hosts, proxies, **Keep alive every (seconds)** and a **Password manager reference** (see [Jump hosts and proxies](#hosts-jump)).
- **SSH**: **Use the SSH agent**, **Forward the agent**, **Forward X11**, **Untrusted X11 forwarding** (shown while X11 is forwarded), **Compression**, **Allow old algorithms** (only for old devices; they are weak), **Show server load**, **Run instead of the shell** and **Environment (NAME=value)**.
- **Terminal**: **Colours**, **Highlighting**, **Run when connected** (a snippet, see [Running a snippet when a host connects](#snippets-start)), **Macro when connected**, **Terminal type**, **Connect again when the line drops**, **Record output** and **Read only**.
- **Text, keys and paste**: **Text size**, **Backspace sends** (Ctrl+H for a device where Backspace prints ^?), **Wait after each pasted line (milliseconds)** for a slow device, and **Tab title**: whether the server may change it.
- **Files**: **Open in this folder on the server**, and **Follow the terminal's folder**: whether the file browser goes where the terminal goes.
- **Notes and colour**: a **Tab colour** and your own **Notes**.

Where you leave one of these open, the field says what applies and where it comes from, such as **Production: 14** for a group or **Settings: 13**. A field your organisation decides is greyed out.

**Post-quantum key exchange**, under **SSH**, protects what is sent now from being read by a future quantum computer. Turn it off only for a server that can't connect with it.

Shellglow shows every terminal as UTF-8. A host imported with another character set says so under **Text, keys and paste**.

Choose **Save**, or press **Enter** in a field. **Cancel** or **Escape** closes the editor without saving, and **Remove** deletes the host.

Open terminals of the host follow a change of its colours, text size and highlighting at once, unless you chose a highlighting profile for that session. A group does the same for the hosts that take them from it. How to connect and sign in is used from the next connection on.

**Show server load** puts a bar under the terminal with the server's processor, memory, disk and network use.

Hosts your organisation manages are shown in their own group, **Managed by your organisation**, and can't be changed. Use **Duplicate** to make your own copy.

@index: new host; edit host; host editor; label; address; port; tags; server load

## Kinds of connection {#hosts-protocols}

The **Type** list in the host editor offers these kinds of connection. The fields of the editor change to suit each one.

- **SSH**: a secure terminal. This is the usual choice.
- **Mosh**: a terminal that survives a changing or patchy network. Shellglow starts the Mosh program installed on your computer (on Windows, through WSL).
- **Telnet** and **Rlogin**: older, unencrypted terminals, still used by some network equipment.
- Serial port: a device on a COM port or USB adapter, with **Serial port**, **Speed**, **Data bits**, **Parity**, **Stop bits** and **Flow control**. Leave the port as **Choose when it starts** to pick it each time.
- Local shell: a terminal on this computer. **Program** is the shell to run (empty for the **Default shell**).
- **WSL**: a Linux distribution installed in Windows, chosen under **Distribution**.
- **SFTP**, **FTP** and **S3**: file storage, opened on the [Files](#files) page. FTP has an **Encryption** choice; S3 has **Access key**, **Secret key**, **Region** and **Bucket**. A server whose address starts with http:// is not encrypted.
- **WebDAV**: file storage on servers such as Nextcloud, ownCloud and many NAS boxes, opened on the [Files](#files) page. **Folder address** is the whole address of the folder to open, for example https://cloud.example.com/remote.php/dav/files/me. Leave **Username** empty for a server that doesn't ask for one. Files over 16 MB can't be sent to a server that needs a file's size before it arrives.
- **Azure Blob Storage**: Microsoft's storage for files, opened on the [Files](#files) page. Type the account's name in **Storage account**, choose **Account key** or **SAS token** in **Sign in with**, and paste the key or the token. Containers show as folders; fill in **Container** when the key or token can only use one. Leave **Server (empty for Azure)** empty, or give another address, such as http://127.0.0.1:10000/devstoreaccount1 for the Azurite emulator.
- **Google Cloud Storage**: Google's storage for files, opened on the [Files](#files) page. Choose **HMAC keys** in **Sign in with** and give the **Access key** and **Secret key**, or choose **Service account key** and paste all of the JSON file Google gave for the service account. Buckets show as folders; fill in **Bucket** when the key can only use one. Leave **Server (empty for Google)** empty.
- **VNC** and **RDP**: another computer's screen, in a tab or a pane beside your terminals. See [Remote desktops](#hosts-desktops).
- **XDMCP**: a remote X desktop, opened with an X server installed on your computer.
- Web page, and file, folder or link: opened with your browser or the program your system uses.

Your organisation can turn some of these off. Then connecting says it isn't allowed.

@index: protocols; SSH; Telnet; serial port; Mosh; WSL; RDP; VNC; SFTP; FTP; S3; WebDAV; Nextcloud; Azure; Azure Blob Storage; Google Cloud Storage; GCS; remote desktop

## Remote desktops {#hosts-desktops}

A host of type **RDP** (a Windows remote desktop) or **VNC** opens in a tab, like a terminal. You can split it, drag it beside a terminal, move it to a window of its own and keep it in a workspace. What you type is never sent to several remote desktops at once. **Scaling** and **Clipboard**, chosen in the toolbar, are kept with the host: the host editor shows them and can change them, and connecting again uses what the host says then.

#### The toolbar

The bar above the picture says how the connection is protected, and holds its tools:

- **About this connection**: the protocol, how it is encrypted, whether you signed in before the remote computer showed anything (Network Level Authentication), and the fingerprint of its certificate.
- **Send keys to the remote computer** and **Give the keyboard back**: while the remote computer has the keyboard the bar says so, and Shellglow's own shortcuts are typed there instead of acting here. **Ctrl+Alt+Home** always gives the keyboard back.
- **Send special keys**: Ctrl+Alt+Del, the Windows key, Alt+Tab and others your own computer keeps for itself. **Keep the Windows key for this computer** is in the same menu.
- **Clipboard**: whether copied text may go to the remote computer, come from it, both, or neither. It starts as neither. Only text is shared, never files or pictures.
- **Only look: send nothing**: no key, click or clipboard text is sent.
- **Fit the pane**, **Actual size**, and **Scaling and resolution** for zoom, stretching and a fixed size of the remote screen. Changing the size of the remote screen connects again.
- **Full screen** (**Ctrl+Alt+Enter**): move the pointer to the top edge to bring the toolbar back.
- **Connect again**, **Disconnect** and **Settings of this desktop**.

#### Typing

Over RDP, what you type is sent as characters, whatever keyboard you use. Some servers, such as xrdp on Linux, can type only what a US keyboard has: a character such as é, ß or € doesn't arrive there. An accent by itself, such as ^ or ~ on a key that waits for the next letter, doesn't arrive on any server. Copy such characters and paste them instead; **Clipboard** has to let text go to the remote computer. Keep the keyboard layout inside such a session at US: with another one, other characters arrive.

#### Certificates and encryption

The first time you connect to an RDP server whose certificate your computer doesn't already trust, Shellglow shows the certificate's fingerprint and asks before it signs in. If that certificate later changes, Shellglow warns you before anything is sent, as it does for a changed SSH key. Accept it only if you know why it changed.

A VNC connection is **Encrypted**, **Through an SSH tunnel** or **Not encrypted**, and the toolbar always says which. Before an unencrypted screen is shown, Shellglow asks. By then it has already signed in, so where the server asks for a password, someone on the network could work it out: don't use that password anywhere else. To protect one, give its host a jump host (see [Jump hosts and proxies](#hosts-jump)).

When Shellglow locks, remote desktops stay connected but nothing of them is shown, and nothing is sent to them, until you are back.

#### In the host editor

- **Open in**: **As Settings say**, **A Shellglow tab** or **The system's program** (Remote Desktop Connection or FreeRDP for RDP, a VNC viewer for VNC).
- **Remote screen size**: empty to follow the pane, or a size such as 1920x1080.
- For RDP: **Domain**, **Colours** and **Quality**. For VNC: **Colours** and **Encoding**.
- **Use every monitor of this computer**: for RDP in the system's program.

The same choices for every host are in Settings, under **Remote desktops**.

#### What needs the system's program

Shellglow's own RDP client signs in with a name and a password. It doesn't go through a Remote Desktop Gateway, doesn't sign in as the Windows account you are already using, doesn't span several monitors, and doesn't share drives, printers, smart cards, sound or files. For those, choose **The system's program**. Your organisation can decide which of the two may be used and what the clipboard may do.

@index: remote desktop; RDP; VNC; full screen; Ctrl+Alt+Del; clipboard; certificate; fingerprint; view only; scaling; resolution; NLA; Remote Desktop Gateway; special keys; keyboard layout; xrdp

## Groups {#hosts-groups}

Groups keep your list tidy, and save you typing the same settings again and again.

Choose **New group** to make one. A group has a **Name**, and can sit inside another group: choose that one under **Group**. Click a group to open it; the path at the top of the list (such as **All hosts / Lab / Switches**) takes you back up.

Each group card has two buttons: **Connect to all**, which opens every host in the group, and **Edit group**.

#### Putting a host in a group

Drag a host's card onto a group's card: the group lights up, and when you let go the host is in it. To take a host out, open its group and drag it onto a name in the path at the top: onto **Shellglow** it goes back into no group, onto another name into that group. Press Esc while dragging to leave the host where it was. A message says where it went, with **Undo**.

From the keyboard, open the host with **Edit** and choose its **Group**.

#### Hide grouped

At the top, the list shows every host, grouped ones too. Inside a group it shows the hosts directly in that group, and a search or a tag there looks in the groups below too. Turn on **Hide grouped**, next to **Hide offline**, and each host shows only in its own group, also while searching: at the top, only hosts in no group. Shellglow remembers it.

#### Settings handed down

A group has most of the settings a host has: user name, password, key, sign-in, jump host, proxy, keep-alive, SSH options, colours and more. Whatever a host leaves empty, it takes from its group. If the group leaves it empty too, it comes from the group above, and so on. The nearest group always wins.

Sign-in details travel together. A host that has its own password, key or saved sign-in takes none of these from its groups, so a password from one place is never mixed with a key from another.

Environment variables are combined: the host's own come first, then any its groups add.

@index: groups; folders; inherited settings; settings handed down; Connect to all; nested groups; drag and drop; move to group; Hide grouped

## Signing in {#hosts-sign-in}

Shellglow can sign you in to a host in several ways. It tries what the host is set up with, and asks you when it needs more.

- **Password**: type it in the host editor to keep it in the encrypted vault (the field then says **Kept in the vault**). Leave it empty, and it says **Ask each time**. The password field appears only once you have [a vault](#vault).
- **Key**: an SSH key, chosen under **Key** (see [Keys on a host](#hosts-keys)).
- **SSH agent**: turn on **Use the SSH agent** to use the keys your system's SSH agent holds. **Forward the agent** lets the server use those keys while you are connected; only turn it on for servers you trust.
- Shellglow reads the first **CertificateFile** at connection time. It must match a private key. Certificates from the SSH agent also work.
- **Sign-in**: a saved user name and password you can share between many hosts, made on the **Keys** page under **Keys and sign-ins**.

#### When Shellglow asks

If a host has no user name or password, Shellglow asks **Sign in to** the host, with fields for the user name and password. Leave the password empty to sign in with a key. If the password is wrong, it says **That didn't work. Check the username and password.** and asks again.

Turn on **Remember this sign-in** to keep what you typed for next time: the password goes into the vault. For a quick connection, the host is saved to your list as well.

A key protected by a passphrase asks **Passphrase for the key**, followed by its name.

@index: sign in; password; Ask each time; Remember this sign-in; SSH agent; certificate; passphrase; authentication

### Keys on a host {#hosts-keys}

An SSH key signs you in without a password, and is safer than one.

In the host editor, choose a key under **Key**. The list holds the keys on the **Keys** page, where you can make a new key, import one you already have, and put its public half on a server (see [Keys](#keys)).

If the key has a passphrase, Shellglow asks for it when it is needed.

**Sign-in**, next to **Key**, picks a saved sign-in instead: a user name with a password (or a password manager reference) that several hosts share. Make one on the **Keys** page with **New sign-in**.

Like other settings, a key can be set on a group and handed down to every host in it (see [Groups](#hosts-groups)).

@index: keys; SSH key; key on a host; saved sign-in; New sign-in

### Logins from password managers {#hosts-managers}

If you have connected a password manager in Shellglow (Passbolt, Bitwarden, 1Password or Proton Pass, see [Password managers](#managers)), Shellglow can sign in to your hosts with the logins it keeps.

#### When you connect

When a connection asks who to sign in as, Shellglow looks in your password managers for logins whose web address matches the host's address. When a login's address names a port, it must be the port the host is reached on. They are shown as buttons, such as **From Passbolt: web-01 (deploy)**. Choose one to sign in with it: the password is read and used without ever being shown. Or type the user name and password yourself, under **Or type them:**.

Turn on **Link this host to the login I pick**, and next time the host signs in with it by itself. Only where the password is kept is saved, never the password.

#### In the host editor

A host with no password offers **Use a login from a password manager**. It lists the logins for the host's address, and **Search every login by name** finds any other. Choosing one fills in the reference (and the user name, if it was empty). You can also type a reference yourself under **Getting there**, in **Password manager reference**, for example **op://vault/item/password**.

Proton Pass can't list its logins, so it is used by reference only. Shellglow only offers logins from the password managers your organisation allows.

@index: password manager; Passbolt; Bitwarden; 1Password; Proton Pass; logins; password manager reference; link a login

## Jump hosts and proxies {#hosts-jump}

Some servers can only be reached through another one, or through a proxy. You set this up under **Getting there** in the host editor.

#### Jump hosts

Under **Go through**, choose another SSH host from your list. Shellglow connects to that host first, and reaches this one through it. Nothing extra opens on your computer: the hop stays inside the connection. Shellglow refuses a chain of jump hosts that loops back on itself.

To go through several hosts in a row, type them in quick connect with **-J**, for example **ssh -J gate1,gate2 anna@inner**, or import them from an SSH config file.

#### Proxies

Under **Proxy**, choose **SOCKS5**, **HTTP** or **Command**:

- for SOCKS5 and HTTP, give the **Proxy address** and its **Port**, and a **Proxy username** and **Proxy password** if it asks for them. The password is kept in the vault, for that address only: change the address or the port and Shellglow forgets it;
- for **Command**, type the program to run, using **%host**, **%port** and **%user** where the host's details go.

#### Keeping the line open

**Keep alive every (seconds)** sends a small message now and then, so that routers don't drop a quiet connection. The default is every 60 seconds; 0 turns it off.

@index: jump host; bastion; ProxyJump; proxy; SOCKS5; HTTP proxy; proxy command; keep alive

## Search, tags and favourites {#hosts-search}

#### Searching

Type in the box at the top of the **Hosts** page and the list shrinks as you type. The search looks at each host's label, address, user name, tags, notes and type, in every group below the one you are in. Several words must all match.

If nothing matches, the page says **Nothing found**, and **Enter** connects to what you typed as an address.

#### Tags

Give a host tags in the host editor, separated by commas. Every tag in use appears as a button at the top of the list. Click a tag to show only hosts with it; click several to show hosts that have all of them. Click again to turn a tag off.

#### Favourites and sorting

Choose **Favourite** in a host's menu to mark it with a star. When the list is sorted **By name**, favourites come first.

The sort choice also offers **By last used**, and **By address**, which puts addresses in their natural order (10.0.0.9 before 10.0.0.10).

@index: search; find a host; tags; filter; favourites; star; sort

## History of sessions {#hosts-history}

At the bottom of the **Hosts** page, **History** lists the sessions you opened recently, including quick connections you never saved. Click one to open it again. Remote desktops you connected to are listed too, under their host's current name. One whose host was deleted can't be opened from here.

Right-click an entry for **Connect** and **Remove from history**. **Clear history** empties the whole list, and forgets the commands you typed too.

#### Keeping a quick connection

A quick connection can be saved as a host while it is open: right-click its tab and choose **Save session**. If you renamed the tab, **Save this name** stores the host under the new name. Shellglow then says the host is now in your hosts.

#### Commands you typed

Shellglow also remembers the commands you type, so it can suggest them: in a terminal, press **Ctrl+Space** for a list, then use the arrow keys and **Enter**. Passwords and other secrets are never kept in this history. It holds the 5,000 newest commands; **Clear history**, here or in **Settings** › **History**, forgets them all.

Your organisation can turn history off. Then the **History** section doesn't appear.

@index: history; recent sessions; Clear history; Save session; command suggestions; Ctrl+Space

## Offline hosts {#hosts-offline}

Shellglow checks now and then whether each saved host answers, and greys out the icon of a host that doesn't. Point at a greyed icon to see what the last check found and when; a screen reader says it with the host.

A check opens one connection to the host's port, the same port a session would use, and closes it at once: nothing is sent and nobody signs in. A session that connects counts as an answer too, and one that fails or drops is checked again straight away.

So that a host doesn't flicker between the two, a host is called offline only after three checks in a row failed over at least a minute. One answer is enough to show it as online again. Until a host has been checked, nothing is shown. A check that says nothing about the host, such as this computer having no network or no way out of it, or a name still being looked up from the check before, changes nothing.

Hosts that answer are checked every two minutes. Offline hosts are checked less and less often, up to every ten minutes. Only a few checks run at once, and nothing is checked while Shellglow is locked.

Some hosts are never checked over the network: serial ports, this computer's shells and WSL, files and web pages, S3, WebDAV, Azure and Google storage, XDMCP, and hosts reached through a jump host or a proxy. This computer's shells and WSL systems are shown as online when their program is found (PowerShell, Command Prompt and Git Bash under **This computer** always are), and greyed out with **Not found on this computer** when it isn't.

**Hide offline**, next to the sort choice, leaves offline hosts out of the list. Shellglow remembers it. When every host is hidden, the page says so, with **Show offline hosts**.

To stop the checks, turn off **Show which hosts are offline** in [Settings](#settings), under **Hosts**. Your organisation can turn them off too.

@index: offline; online; reachability; unreachable; greyed out; Hide offline; red dot; host status

## Importing and exporting {#hosts-import}

#### Importing

Choose **Import hosts** › **Import** in **Settings** › **Hosts**, or **Import** on the **Hosts** page while it is still empty. Shellglow asks **Where are your hosts now?** and lists the places it can read:

- **OpenSSH**: the "config" file in your .ssh folder;
- **PuTTY**: **Read from this computer**, or a .reg file exported from another computer;
- **SecureCRT**, **mRemoteNG** and **SuperPuTTY**: an .xml file exported from those programs (Shellglow tells you how);
- **Another program, or a spreadsheet**: a CSV file. If your program can't export, choose **Save an empty sheet**, fill in one row per host, then choose it here;
- **Another Shellglow**: a file made with **Export**.

Shellglow reads the file and shows **This is what was found** before anything is added. Hosts you already have are marked as already here, or as gaining details. Choose **Import** to add them.

If the file doesn't say which column holds the address, Shellglow asks **What is in each column?** It shows each column with something from it. Say which one is the **Address**, and choose what the others hold or leave them out. Turn off **The first row names the columns** if the first row is already a host. With other spreadsheets, **Change columns** takes you there too. A row that can't be used, for instance because its port isn't a number, is left out, and Shellglow says which one.

**Passwords are never imported.** You type them the first time you connect.

**Read from this computer** also reads the files your OpenSSH config includes from your .ssh folder and the system SSH folder. If you choose a config file instead, the files it includes are named, not read. Nothing in it runs while it is read. If a host starts a program on this computer when you connect (ProxyCommand), the command is shown before you import it. Your organisation can stop such programs. Shellglow never changes your SSH files.

To refresh, choose **OpenSSH** and select the same file again. Search by any alias. Open **Effective OpenSSH settings** to see where values came from. Review address, port, user and keep-alive changes, then apply them together or cancel. Removed hosts, local names, notes, sign-in choices and jump routes stay saved. Restore missing files at the path shown or select another key in the host editor. Shellglow skips missing keys and tries other allowed sign-in methods.

#### Exporting

In **Settings** › **Hosts**, choose **Export hosts** › **Export** to save your hosts and groups to a file, to move them to another computer or share them. The file holds no passwords, and no references to where you keep them.

@index: import; export; OpenSSH config; PuTTY; SecureCRT; mRemoteNG; CSV; spreadsheet columns; move hosts to another computer
