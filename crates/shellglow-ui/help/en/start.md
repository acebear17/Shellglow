# Getting started {#start}

Welcome to Shellglow. This chapter shows you around the window, tells you what happens the first time you open it, and helps you make your first connection.

If you are in a hurry:

1. Type an address such as **ssh anna@192.168.1.20** in the box at the top of the **Hosts** page.
2. Press **Enter**.
3. Answer the questions Shellglow asks: whether to trust the server, and your password.

Everything else in this help can wait until you need it. Press **F1** on any page to jump straight to the part of the help about that page.

@index: getting started; first steps; welcome; introduction

## What Shellglow is {#start-about}

Shellglow is a workspace for reaching other computers: servers, network devices, virtual machines and the computer in front of you. It keeps them all in one window.

With Shellglow you can:

- keep a list of your **Hosts**, organised in groups, with their sign-in details;
- open terminals in tabs, and split a tab into several panes;
- browse and copy files between your computer and a server;
- open tunnels to reach services that are only visible from the far side (**Forwarding**);
- keep commands you use often as **Snippets**, and record macros;
- write **Scripts** that work across many hosts and report what they found;
- make and manage SSH keys, keep logs, use network tools and run small servers on this computer;
- let AI programs help you, but only with your permission.

Shellglow speaks SSH, and also Telnet, serial ports, VNC and several other kinds of connection (see [Kinds of connection](#hosts-protocols)). Passwords are kept in an encrypted vault on your computer (see [The vault](#vault)), or read from your password manager.

Your organisation may have set some things for you. Where it has, the setting is shown as managed and can't be changed (see [Company policies](#policies)).

@index: Shellglow; what it does; features; SSH client; terminal program

## The window {#start-window}

The Shellglow window has three parts.

#### The rail

Down the left side is the rail, with one entry for each page: **Hosts**, **Terminals**, **Files**, **Forwarding**, **Snippets**, **Scripts**, **Keys**, **Logs**, **Tools** and **Local servers**. At the bottom are **AI access** and **Settings**. The number beside **Terminals** says how many terminals are open.

Click the Shellglow logo at the top to fold the rail down to its icons, and click it again to bring the words back. On a narrow window the rail folds by itself. When it is unfolded, your saved **Workspaces** are listed in it too (see [Workspaces](#start-workspaces)).

#### The title bar

Along the top are your tabs, with a **+** button (**New tab**) after the last one. On the right are the **Go to or run…** box, the help button and the window buttons **Minimise**, **Maximise** and **Close window**. Drag an empty part of the title bar to move the window, and double-click it to make the window fill the screen.

When a new version of Shellglow is ready, a button such as **Update to 1.4** appears in the title bar (see [Updates](#updates)).

#### The page

The rest of the window shows the page you chose in the rail. Small messages appear in the bottom right corner for a few seconds; some of them have a button such as **Undo**.

@index: window; rail; sidebar; title bar; pages; layout

### The command palette {#start-palette}

The command palette is the quickest way to get anywhere in Shellglow. Open it with **Ctrl+K**, or click the **Go to or run…** box in the title bar.

Start typing, and the palette lists what matches:

- your hosts, so you can connect to one at once;
- pages of Shellglow, such as **Settings** or **Keys**;
- your snippets;
- your scripts, once the Scripts page has listed them;
- the tools, by name, such as **Port scan** or **Compare files**;
- things to do, such as opening a new tab, **Type into all panes**, **Record output**, exporting hosts or opening this help.

What your organisation turned off is still listed, and says so.

You don't have to type whole words: the first letters of each word, in order, are enough. Use the **Up** and **Down** arrow keys to choose, and **Enter** to run what is chosen. **Escape** closes the palette.

You can also type a connection directly, for example **ssh admin@10.0.0.5**. If nothing matches, the palette says so and reminds you that you can type **ssh user@host** to connect.

@index: command palette; Ctrl+K; Go to or run; quick search; keyboard

### Help in the app {#start-help}

This help is built into Shellglow, so it works without an internet connection.

- Press **F1** to open the help at the part about the page you are on.
- Or click the round **?** button (**Help**), just left of the **Go to or run…** box in the title bar.

The help has a table of contents, an index of words, and a search box. Links in the text take you to other parts of the help.

@index: help; F1; manual; user guide; question mark button

## The first start {#start-first}

The first time you open Shellglow, it goes straight to the **Hosts** page. Your list is empty, so the page says **Your yard is empty** and offers **New host** and **Import**.

If your organisation has a notice for you, it is shown first: read it and choose **Accept**. If it must be accepted, **Decline and quit** closes Shellglow.

#### Setting up the vault

Shellglow doesn't make you create anything to get started. But to keep passwords on this computer, it needs its encrypted vault. Until there is one, Shellglow simply asks for a password each time you connect.

To make the vault, open **Settings**, find **Vault** and, beside **No vault yet**, choose **Set up**. You will:

1. choose a master password and type it twice, then choose **Create vault**;
2. see **Your recovery code** once: write it down or keep it in a password manager, then choose **I've saved it**;
3. be offered a PIN, so you can come back quickly after Shellglow locks itself.

[The vault](#vault) chapter explains all of this in detail, including [the PIN](#vault-pin) and [the recovery code](#vault-recovery).

@index: first start; vault; master password; set up; recovery code; empty host list

## Connecting for the first time {#start-quick}

You don't need to save a host before connecting to it. On the **Hosts** page, the box at the top says **Find a host, or type ssh user@host**. Type where you want to go and press **Enter**, or choose **Connect**.

Shellglow understands what you would type in a terminal, for example:

- **anna@server.example.com** or **server.example.com**
- **ssh anna@server.example.com -p 2222**
- **anna@server.example.com:2222**
- **telnet 192.168.1.1**, **mosh**, **sftp**, **ftp**, **ftps**, **vnc**, **rdp** followed by an address
- **serial COM3 115200**
- links such as **sftp://anna@server.example.com**

If what you typed matches exactly one saved host, Shellglow connects to that host instead. A password typed into the address is left out, and you are asked for it properly.

The first time you reach a server, Shellglow asks whether to trust its key (see [Server keys](#terminal-server-keys)). Then it asks for the user name and password, unless a key or the SSH agent signs you in (see [Signing in](#hosts-sign-in)).

The session opens in a new tab. To keep it for next time, right-click the tab and choose **Save session** (see [History of sessions](#hosts-history)).

@index: quick connect; connect; ssh user@host; first connection; address; port

## Workspaces {#start-workspaces}

A workspace remembers a set of tabs, with their split panes, so you can open them all again in one go. It is handy for work you come back to, such as "web servers" or "the lab".

#### Saving a workspace

1. Open the tabs and panes you want to keep.
2. On the **Terminals** page, click **Save workspace** in the toolbar (the disk icon), or find it in the command palette.
3. Type a **Workspace name** and confirm.

#### Opening a workspace

Saved workspaces are listed under **Workspaces** in the rail (unfold the rail if you only see icons). Click one to open its tabs and panes again: each pane connects to its host or opens its local shell. A quick connection that was never saved as a host can't be reopened, so it is left out. Each local shell opens with the shell you chose for it, in its folder. If a pane can't be opened, for example because its host was deleted or its shell is no longer installed, the other panes still open and a message names the tab it was in. A workspace saved by an older version doesn't say which shell a local pane used: open those shells again and save the workspace.

To remove a workspace, point at it and click the **×** that appears, or select it with the keyboard and press **Delete**.

#### Bringing back the last session

When you start Shellglow and your last session had open tabs, the **Hosts** page says **Your last session had open tabs.** Choose **Bring them back** to reopen them.

@index: workspaces; save workspace; restore tabs; bring them back; sets of tabs

## The system tray and closing {#start-tray}

Shellglow puts an icon in the system tray, next to the clock. Click it to bring the window back. Right-click it for a menu:

- **Show Shellglow**
- **New terminal**
- **Go to or run…**
- **Lock**
- **Stop AI access** (see [The AI kill switch](#ai-kill))
- **Quit Shellglow**

#### Closing the window

The first time you close the main window, Shellglow asks **Keep Shellglow running in the tray?** Choose **Keep in tray** to leave connections, forwarding and local servers running in the background, or **Quit** to close everything. You can change your answer later in [Settings](#settings).

When closing would end something, Shellglow asks **Close Shellglow?** and lists what would end, with how many: connected terminals, connected remote desktops, transfers in progress or waiting, transfers that can't go on after a restart, files you edited in another program that weren't sent back to their server yet, hosts still running a snippet, and scripts still running. Documents with changes that aren't saved are asked about before that: see [Editing files](#files-edit). Choose **Close** to quit, or **Cancel** to carry on as before. Transfers that can go on after a restart wait in the list the next time Shellglow starts (see [Copying and transfers](#files-transfers)), and edited files that weren't sent back stay on this computer. Asking again while the question is open doesn't open a second one. The same question comes from the close button and **Quit Shellglow** in the tray, except while Shellglow is locked: see [The lock screen](#vault-lock).

When only transfers that can go on after a restart are left, **Close when transfers finish** keeps Shellglow open until they are done, then closes it; **Keep open** in the message that appears takes that back.

Whether terminals and remote desktops are asked about follows **Confirm before closing a running session** and **Ask before closing a connected desktop** in [Settings](#settings). Everything else the question lists is always asked about.

On Linux, the desktop has to have a tray. KDE Plasma, Cinnamon, Xfce and Ubuntu have one; on other GNOME desktops, install and turn on the **AppIndicator and KStatusNotifierItem Support** extension. Without a tray, closing the window quits Shellglow.

On macOS the tray is the menu bar, at the top of the screen, and Shellglow's questions and settings say **menu bar** where they would say tray. Click Shellglow's icon there for the same menu; **Show Shellglow** brings the window back. Clicking Shellglow in the Dock, or opening it again, brings the window back too, even when the menu bar icon is out of sight, for example behind the camera housing.

When something would end, ⌘Q asks **Close Shellglow?**, as **Quit Shellglow** in the menu of Shellglow's icon does, and so do the Dock's **Quit**, logging out, restarting and shutting down. When Shellglow asks, the Mac stops logging out, restarting or shutting down: answer, then try again. While Shellglow is locked and something is running or a document isn't saved, it asks you to quit a second time instead, and the second time ends what is running and loses what isn't saved. Not on macOS yet: imported scripts (your own Lua scripts run), the tools that read system details (hardware, the ports in use, the network scan), Option as Meta in terminals, and Mac-specific default shortcuts (some default keys are kept by macOS or type characters, including tab switching; see [Keyboard shortcuts](#shortcuts)).

@index: system tray; tray icon; menu bar; close; quit; keep running in the background; minimise to tray; Dock; log out; shut down
