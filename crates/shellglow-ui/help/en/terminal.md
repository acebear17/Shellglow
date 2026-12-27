# Terminals {#terminal}

The **Terminals** page shows the terminal of the tab you are in. When nothing is open, it says **No terminal is open** and offers **Hosts** and **Local terminal**.

The toolbar above the terminal holds, from left to right: **Split right**, **Split down**, **Four panes**, **Focus on one pane**, **Type into all panes**, **Record output**, **Record a macro** and **Find**, and on the right **Save workspace** and **Files on this host**.

#### Everyday keys

- **Ctrl+Shift+C** copies the selected text, and **Ctrl+Shift+V** or **Shift+Insert** pastes.
- Select text with the mouse; double-click selects a word. A middle click pastes.
- Right-click for a menu: **Copy**, **Paste**, **Select all**, **Find**, **Split right**, **Split down**, **Files on this host**, **Highlighting…**, **Read only**, **Clear scrollback**, **Reset terminal** and **Save text to a file**.
- **Shift+Page Up** and **Shift+Page Down** scroll back through earlier output. When you have scrolled up, **Back to now** appears in the toolbar and takes you to the bottom; typing does too.
- **Ctrl+=** and **Ctrl+-** make the text bigger or smaller.
- **Ctrl+Space** suggests commands you typed before.

When the terminal gets narrower or wider, for example when you open the file pane beside it, text already on screen re-wraps to the new width, as in other terminals: the end of a long line moves onto the next row, starting at its left edge. Something the server drew to fit the old width, such as a login banner, can look broken until it is printed again. The server is told the new size once you stop resizing.

Links in the output can be clicked. If a link's text hides where it really goes, Shellglow asks **Open this link?** first. **Read only** stops your typing from reaching the session, which is useful when you only want to watch.

You can change the font, colours, cursor and scrollback in [Settings](#settings). All keyboard shortcuts are listed in [Keyboard shortcuts](#shortcuts).

@index: terminal; copy; paste; scrollback; Ctrl+Shift+C; Ctrl+Shift+V; zoom; Read only; right-click menu; re-wrap; resize; Back to now

## Tabs {#terminal-tabs}

Every session opens in a tab along the title bar. A dot on the tab shows its state: green when connected, amber while connecting or trying again, red when it has ended. A tab with new output you haven't seen is shown in bold, with a small dot.

A tab's mark has a shape as well as a colour: a full dot when connected, a ring while connecting or trying again, and a cross when it has ended. From the keyboard, **Tab** reaches the tab in front; **Left** and **Right** move along the tabs, **Enter** opens one, **F2** renames it, **Delete** closes it and **Shift+F10** opens its menu. In a terminal, which keeps those keys, find **Rename tab** and **Tab menu** with **Ctrl+K**, or give them keys in [Keyboard shortcuts](#shortcuts).

#### Opening and closing

- **Ctrl+T** or the **+** button (**New tab**) opens a new tab with your hosts, ready for you to pick one or type an address.
- **Ctrl+Shift+T** opens a terminal on this computer.
- Close a tab with its **×** (**Close tab**), a middle click, or **Close** in its menu. If something is still connected, Shellglow asks **Close this tab?** first.
- **Ctrl+Shift+W** closes the pane you are in, on the Terminals page and in a new tab.
- A terminal on this computer counts as connected until its shell ends; a view of an AI program's commands doesn't count. To close without being asked, turn off **Confirm before closing a running session** in [Settings › Terminal](#settings-terminal).

#### Moving between tabs

**Ctrl+Tab** goes to the next tab and **Ctrl+Shift+Tab** to the one before. **Alt+1** to **Alt+9** jump straight to a tab.

#### Rearranging

- Drag a tab along the bar to change its place.
- Drag a tab out of the window to give it its own window. Tabs in that window work just the same.
- To bring it back, right-click it and choose **Back to the main window**. **Open in its own window** in the same menu does the opposite.
- Drag a tab down over the terminal, and when it says **Let go to show it beside these**, let go: it becomes a pane beside the others.
- Hold a dragged tab over another tab for a moment to bring that tab forward.

Double-click a tab, or choose **Rename** in its menu, to give it another name. **Tab colour** in the host editor colours a host's tabs.

#### Tabs of AI programs

When an AI program works in a tab, the tab says which program it is. What you type into a terminal a program holds isn't sent, and isn't kept to be sent later; take the terminal over to type there. To let an AI program type into a terminal you opened, choose **Share with AI agent…** in the tab's menu. See [Who a terminal listens to](#ai-share).

@index: tabs; new tab; close tab; Ctrl+T; Ctrl+Tab; drag tab; own window; rename tab; AI terminal; Share with AI agent

## Split panes {#terminal-split}

One tab can show up to 16 terminals side by side, called panes.

- **Split right** (**Ctrl+Shift+D**) adds a pane beside the one you are in.
- **Split down** (**Ctrl+Shift+E**) adds a pane below it.
- **Four panes** fills the tab with a grid of four.

A new pane opens another session to the same host, or another shell on this computer.

Drag the gap between two panes to change their sizes. Click a pane, or use **Alt+Shift** with an arrow key, to move between panes. The pane you are in has a coloured border.

#### Resizing from the keyboard

**Ctrl+Alt+Shift** with an arrow key (on Linux, **Ctrl+Shift** with an arrow key; on a Mac, **⇧⌘** with an arrow key) moves an edge of the pane you are in that way, a step at a time: its right or bottom edge when there is a pane beyond it, else its left or top edge. A pane is never made too small to use, and the keyboard stays where it was. With only one pane, those keys go to the program in the terminal. On a Mac they do nothing then.

**Bigger pane**, **Smaller pane** and **Even out panes** are in the menu of a right click and in the command palette, which also has the four directions. None of the three has keys until you give it some in [Settings › Keyboard shortcuts](#settings-keyboard-shortcuts).

The line between two panes can also be reached with **Tab** from the toolbar: the arrow keys move it, **Home** evens the panes out and **Escape** goes back to the pane. Sizes are saved with the tab, so a workspace brings them back.

#### Moving a pane

Each pane has a title bar. Drag it:

- onto another pane to swap them (**Change places**);
- onto the tabs to make it a tab of its own (**Own tab**);
- out of the window to give it a window of its own (**Own window**).

Close a pane with the **×** on its title bar. If its terminal is still connected, Shellglow asks **Close this pane?** first. When a tab holds only one pane, the title bar is hidden.

@index: split panes; split right; split down; four panes; grid; Ctrl+Shift+D; Ctrl+Shift+E; move pane

## Focus mode {#terminal-focus}

When a tab has several panes, **Focus on one pane** (the button in the toolbar) shows only the pane you are in, filling the whole tab. The other panes keep running out of sight.

Click the button again to see all the panes once more. Splitting the tab also brings them all back.

Focus mode belongs to the tab: other tabs keep their own layout.

@index: focus mode; one pane; full size; zoom pane

## Typing into several panes {#terminal-broadcast}

Sometimes you want to type the same thing on several servers at once, for example to check a setting on each.

1. Open the servers as panes of one tab (see [Split panes](#terminal-split)).
2. Click **Type into all panes** in the toolbar.
3. Each pane's title bar now has a **Type here too** button. Turn it on for every pane that should receive your typing.

What you type in the pane you are in is then sent to every pane you chose as well. Click **Type into all panes** again to stop.

Be careful: a command typed this way runs on every chosen server at once. To send a saved command to many hosts, a snippet is often clearer (see [Snippets](#snippets)).

@index: broadcast; type into all panes; Type here too; multiple servers; send to all

## Recording output and macros {#terminal-record}

#### Recording output

Click **Record output** in the toolbar to save everything the terminal shows to a log file. Shellglow says **Recording this session**, and a red dot appears in the pane. Click again to stop (**Recording stopped**).

To record a host every time, turn on **Record output** in the **Terminal** section of the host editor. Your logs are on the [Logs](#logs) page.

#### Recording a macro

A macro remembers what you type, so you can play it back later.

1. Click **Record a macro**.
2. Type as usual.
3. Click the button again to stop. Shellglow says **Macro saved as**, followed by its name.

Your macros are kept with your snippets, where you can rename, edit and play them (see [Macros](#snippets-macros)).

Your organisation may turn macros off.

@index: record output; session log; recording; macro; record a macro; play back

## Finding text {#terminal-find}

To look for text in a terminal, including what has scrolled off the top:

1. Press **Ctrl+Shift+F**, click **Find** in the toolbar, or choose **Find** in the right-click menu.
2. Type in the **Find in this terminal** box. Matches are marked as you type, and the box shows how many there are.
3. Press **Enter** or click **Earlier** to go to the match above, and **Later** for the one below.
4. Press **Escape** or click **Close** when you have finished.

How far back you can search depends on how many lines the terminal keeps, which you can change in [Settings](#settings).

@index: find; search in terminal; Ctrl+Shift+F; scrollback search

## Copying and pasting safely {#terminal-paste}

Pasting into a terminal runs commands, so Shellglow looks at what you paste first. If it has several lines, or looks dangerous, Shellglow shows it in a **Paste this?** window instead of pasting straight away.

The window says what it found, for example that the text:

- has several lines, and each may run at once;
- downloads something and runs it straight away;
- changes a start-up file of your shell;
- unpacks files over the whole system, or can delete or overwrite a lot;
- has characters you can't see, control characters, or letters that only look normal;
- ends with a line end, so it runs at once.

Risky words are marked in the text: red for **May not be undone**, amber for **Changes the system**. **You can change the text first.** Then choose **Paste** (or **Ctrl+Enter**), or **Cancel** (or **Escape**).

Shellglow also marks pasted text so that programs which support it don't run it as if you had typed it. You can turn these checks off, and add a pause after each line for slow serial devices, in [Settings](#settings).

@index: paste protection; Paste this?; dangerous paste; multi-line paste; bracketed paste; clipboard

## Local shells {#terminal-local}

Shellglow also opens terminals on the computer in front of you.

The shells it finds are listed under **This computer** on the **Hosts** page. On Windows these can be PowerShell 7, PowerShell, Command Prompt, Git Bash and each WSL distribution installed. On Linux and macOS they are your own shell and the others installed, such as bash and zsh. Click one to open it. In the Flatpak they are your computer's own shells, run outside the sandbox, not the ones inside it.

**Ctrl+Shift+T**, the **Local terminal** button and **New terminal** in the tray menu open the first shell in the list.

To keep a particular shell with its own settings, add a host and choose the local shell type (with a **Program**) or **WSL** (with a **Distribution**). See [Kinds of connection](#hosts-protocols).

Dropping a file from your computer onto a local terminal types its name, ready for a command.

Your organisation may turn local shells off.

@index: local shell; PowerShell; Command Prompt; Git Bash; WSL; bash; local terminal; Ctrl+Shift+T

## Files beside a terminal {#terminal-files}

While you work in an SSH terminal, you can see the server's files beside it. Beside a shell on this computer, the pane shows this computer's files. Click **Files on this host** (**This computer's files** for a local shell) in the toolbar, or choose it in the right-click menu. A file pane opens on the right; drag its left edge to make it wider or narrower, and click **Hide files** to close it.

With **Follow terminal folder** on, the file pane moves to the folder the terminal is in each time you change folder. This works for PowerShell, Command Prompt and Git Bash on Windows, and for shells on Linux. Other local shells are followed when they tell Shellglow where they are. If you turn this on while a local shell is open, open a new tab for it to work. In the Flatpak, a local shell is followed only when it tells Shellglow where it is.

In the file pane you can:

- open folders and edit files, as on the [Files](#files) page;
- choose files and click **Download** to copy them to your Downloads folder;
- drop files from your computer onto it (**Drop to copy here**) to copy them to the folder shown.

Beside a local shell there is nothing to download, and a file you drop has its name typed in the terminal.

To take the terminal to a folder, right-click the folder in the file pane and choose **Change Directory Here**. Shellglow types the command that changes folder into that terminal, and only that one, even while you type into several panes at once; the shell keeps everything else, such as its history and variables. The keyboard then goes back to the terminal. It is offered for one folder at a time, while the terminal is connected and isn't read only.

Shellglow runs the command only in the shell the terminal was opened with, and only while that shell waits at an empty prompt: never over something typed, into a program or a password question, or while an AI program uses the terminal. It can tell for shells on this computer (except in the Flatpak) and on Linux servers, when the shell shows its usual prompt, one that ends in $, #, %, > or ❯ and a space, or one whose start and end it marks (OSC 133, often called shell integration; Fish does so from version 4.3 on). In PowerShell, Command Prompt, Ksh, Nushell and Fish before version 4 a prompt of your own has to be marked; in the others, one that also has such a sign and a space earlier, as in a folder named C# Projects. A prompt that is only > counts as the question for the rest of a command, except in tcsh, where it is the usual one. In a shell without a line editor, such as dash, only the usual prompt counts. Some questions look exactly like a prompt, such as those asked with **read -e** in Bash: answer them first, or the command counts as the answer. The prompt for further lines of a command can look like one too, if you or a theme for your shell changed it (**PS2**): finish that command first or press Ctrl+C, or Shellglow's becomes part of it.

When the command isn't run, a message says why. If nothing is typed there and the line looks like an empty prompt all the same, for example after **sudo -i** or while a program that your start-up files put in the background runs, the message offers **Type it**, which puts the command there without running it, so you can look at it and press Enter yourself. In most other cases it offers **Copy command**. Whatever you type counts as typed until you press Enter or Ctrl+C, even a key that a program took, such as q.

A letter such as é, and some signs, may show as numbers in the command, so that the shell reads them right. Fish before version 3.4 may not read them after **Type it** or **Copy command**. A path that can't be typed safely is refused. Shells of Windows servers, and network folders without a drive letter, aren't supported.

Transfers appear at the bottom of the pane. When there are no files to show, the pane says why: **No files to show** when the tab is neither an SSH connection nor a shell on this computer (WSL has files of its own), with **Choose a host** and **This computer's files**; **Connecting…** while the terminal connects; and **Not connected** once its connection has ended, with **Connect again** for a saved host. The files appear by themselves as soon as the terminal is connected, also after it reconnects, and the pane never shows files from a connection that has ended.

@index: file pane; files beside terminal; Follow terminal folder; Change Directory Here; cd; download; upload; drag and drop

## Reconnecting {#terminal-reconnect}

When a connection is not simply working, a note at the bottom of the pane says what is happening, such as **Connecting…** or why the session ended. When it connects again, the new session starts on a line of its own, under what the terminal shows. With a serial port, the text goes on where it stopped.

#### When the line drops

If a connection is lost, Shellglow tries again by itself and says **Connection lost. Trying again in** so many seconds. The wait grows after each try, up to a limit (60 seconds unless changed in [Settings](#settings)).

You can turn this off for one host with **Connect again when the line drops** in the host editor, or for all hosts in Settings.

#### When the session has ended

When the session ends, for example because you signed out or the server closed the connection, the note says why. Choose **Connect again**, or press **Enter** in the pane, to start it again. **Close** closes the pane.

If a connection keeps failing, see [When a connection fails](#trouble-connect) and [When a session ends](#trouble-ended).

@index: reconnect; connection lost; Connect again; dropped connection; session ended

## Server keys {#terminal-server-keys}

Every SSH server has a key that proves it is the server you meant. Shellglow remembers each server's key and checks it every time you connect.

#### A new server

The first time you connect to a server, Shellglow asks whether to trust it, and shows its fingerprint. **You have not connected to this server before. Check that its fingerprint is the one you expect.** Choose:

- **Trust** to connect and remember the key;
- **Only this time** to connect without remembering it;
- **Cancel** to stop.

#### A changed key

If a server's key is different from the one Shellglow remembers, it warns you that the server's key has changed (**The key of**, followed by the server's name, **has changed**), and shows both keys (**Was:** and **Now:**). **Someone may be pretending to be this server, or it was reinstalled. Only go on if you know why.** If you aren't sure, choose **Cancel** and ask whoever looks after the server.

The **Unknown host keys** setting can accept new servers without asking, or refuse any server not already known. A changed key is never accepted silently.

@index: server key; host key; fingerprint; Trust; Only this time; changed key; known hosts
