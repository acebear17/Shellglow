# Keyboard shortcuts {#shortcuts}

Everything in Shellglow can be reached with the keyboard. This chapter lists the shortcuts that exist, grouped by where they work, with their keys as they come. Most can be changed, taken away or given keys in [Settings › Keyboard shortcuts](#settings-keyboard-shortcuts), which always shows the keys as they are now.

A few things to know:

- While Shellglow is locked, no shortcut works except help: only the lock screen takes keys.
- Shortcuts with **Ctrl+Shift** are used inside terminals because programs on the server use plain **Ctrl** keys themselves (**Ctrl+C** stops a command there).
- While a terminal has the keyboard, keys its programs use (such as **Ctrl+K**, **Ctrl+R**, **Alt+B**, the arrows and **F2** to **F12**) go to the terminal, unless you gave them to an action yourself. That is why **Ctrl+K** opens the palette everywhere but in a terminal, until you record it for the palette.
- The right-click menu of a terminal, the command palette and the tips of buttons show each action's keys as they are now.
- The keys that move round a dialog or a list (**Tab**, the arrows, **Enter**, **Esc**, **Space**) are the same as in other programs and can't be changed.
- On Linux the Windows key is called **Super**. Combinations with it, and other keys the system keeps, can't be shortcuts (see [Settings › Keyboard shortcuts](#settings-keyboard-shortcuts)).
- On a Mac, **Command** (⌘) takes the place of **Ctrl** in shortcuts, and keys are shown with the Mac's symbols, such as **⌘K**. In a terminal, **Control** (⌃) stays the terminal's, and **⌘C** and **⌘V** copy and paste, unless you give Copy or Paste other keys. Programs in a terminal never get ⌘ keys, so ⌘K opens the palette there too.
- On a Mac, with the default keys, no shortcut switches tabs: macOS keeps **⌘Tab** and **⇧⌘Tab** for switching apps, and **Option** (⌥) with a letter or a digit types a character instead, which takes **⌥1** to **⌥9** (tabs 1 to 9), **⌥Z** (word wrap) and the optional **⌥F** choice for taking a word from AI Assist. macOS also keeps **⌘Space** (Spotlight) and **⌘H** (hide). Shortcuts of **⌘** with a letter need a Latin keyboard layout; on Cyrillic, Greek and similar layouts, **⌘C** and **⌘V** don't copy or paste in a terminal (the menu still copies and pastes). You can give actions other keys in [Settings › Keyboard shortcuts](#settings-keyboard-shortcuts) (keys with **Control** (⌃) can't be used as shortcuts yet).

@index: keyboard shortcuts; hotkeys; keys; keyboard; change shortcuts; keys for the terminal

## Window and pages {#shortcuts-window}

These work anywhere in the main window.

- **F1**: opens this help at the page about where you are.
- **Ctrl+K**: opens or closes the command palette (in a terminal, only once you recorded it for the palette).
- **Ctrl+,** (comma): opens Settings.
- **Ctrl+Shift+H**: opens Hosts.
- **Lock Shellglow**, **New host** and **Import hosts** have no keys until you give them some.
- **Tab** and **Shift+Tab**: move to the next or previous control.
- **Space** or **Enter**: presses the button that has the keyboard, or opens the page of a rail item.
- **Delete**: on a saved workspace in the rail, removes it.

@index: F1; help; Ctrl+K; Ctrl+,; Ctrl+Shift+H; Tab; Settings shortcut

## Tabs and panes {#shortcuts-tabs}

- **Ctrl+T**: a new tab.
- **Ctrl+Shift+T**: a new terminal on this computer, with your usual shell.
- **Ctrl+Tab** and **Ctrl+Shift+Tab**: the next or previous tab.
- **Alt+1** to **Alt+9**: go to tab 1 to 9.
- **Ctrl+Shift+W**: closes the pane you are in.
- **Ctrl+Shift+D**: splits the pane, with the new one on the right.
- **Ctrl+Shift+E**: splits the pane, with the new one below.
- **Alt+Shift+Left**, **Right**, **Up** and **Down**: move to the pane in that direction.
- **Ctrl+Alt+Shift** with an arrow key (on Linux, **Ctrl+Shift** with an arrow key; on a Mac, **⇧⌘** with an arrow key): resizes the pane in that direction (see [Split panes](#terminal-split)).
- **Ctrl+=** (or **Ctrl++**): makes terminal text bigger.
- **Ctrl+-**: makes terminal text smaller (on the Terminals page).
- **Ctrl** and the mouse wheel over a terminal: makes its text bigger or smaller.

The splitting, moving and resizing keys work on the Terminals page. So does **Ctrl+Shift+W**, which also closes a new tab. The text size you choose this way is the **Terminal font size** setting.

@index: tabs; panes; split; Ctrl+T; Ctrl+Tab; Alt+1; zoom; text size

## In a terminal {#shortcuts-terminal}

- **Ctrl+Shift+C**: copies the selected text.
- **Ctrl+Shift+V** or **Shift+Insert**: pastes. A click of the middle mouse button pastes too.
- **Ctrl+Shift+F**: finds text in this terminal. In the find box, **Enter** goes to the earlier match and **Escape** closes it.
- **Ctrl+Shift+I**: turns AI Assist on or off for the host of the terminal you are in, like the robot button (see [AI Assist](#settings-assist)). While a suggestion shows, **Right Arrow** takes it and **Ctrl+Right Arrow** takes one word; **Esc** closes a remark and still reaches the terminal.
- **Shift+Page Up** and **Shift+Page Down**: scroll back and forward by a screen.
- **Ctrl+Space**: suggests commands you used before. **Up** and **Down** move through them, **Tab** or **Enter** takes one, **Escape** closes the list.
- **Enter**, after a session has ended: connects to the host again.

When Shellglow asks before a paste (several lines, or something that looks dangerous), **Ctrl+Enter** pastes and **Escape** cancels. In that window's text field, **Enter** adds a line; these keys are fixed, like other dialogs' keys, and aren't in the shortcuts list.

Every other key, including the function keys, goes to the program in the terminal. **Save workspace** and **Files on this host** have no keys until you give them some.

@index: copy; paste; Ctrl+Shift+C; Ctrl+Shift+V; find in terminal; scrollback; command suggestions; reconnect

## In a document {#shortcuts-documents}

These work in a file opened in a tab (see [Editing files](#files-edit)). They are listed under **Documents** in [Settings › Keyboard shortcuts](#settings-keyboard-shortcuts).

- **Ctrl+S**: saves the document where its file is.
- **Ctrl+Shift+S**: saves it under another name.
- **Ctrl+F**: finds text in the document. **Ctrl+H** finds and replaces.
- **Ctrl+G**: goes to a line by its number.
- **Alt+Z**: wraps lines that are wider than the pane, or stops wrapping them.
- **Ctrl+W**: closes the document. It asks first when changes aren't saved.
- **F5**: runs the script in the tab, as the editor has it now. **Shift+F5** stops it. In any other document they do nothing (see [Running a script](#scripts-run)).
- **Read again** and **Compare with what is saved** have no keys until you give them some.

The keys for moving in text, selecting, copying, pasting and undoing are the usual ones and can't be changed. The keys for tabs and panes go on working while you type in a document.

In a comparison, **F8** or **Alt+Down** goes to the next change, and **Shift+F8** or **Alt+Up** to the one before (see [Comparing files](#files-compare)).

@index: document keys; Ctrl+S; save; Ctrl+F; find; replace; go to line; word wrap; Ctrl+W; F5; run script; Shift+F5; stop script; F8; next change

## In a remote desktop {#shortcuts-desktops}

While a remote desktop has the keyboard, every other key goes to the remote computer.

- **Ctrl+Alt+Home**: gives the keyboard back to Shellglow. A click on the desktop hands it over again.
- **Ctrl+Alt+Enter**: full screen, and back.
- **Ctrl+Alt+End**: sends Ctrl+Alt+Del to the remote computer.

Other key combinations your own computer keeps for itself are under **Send special keys** in the desktop's toolbar (see [Remote desktops](#hosts-desktops)).

@index: remote desktop keys; Ctrl+Alt+Home; Ctrl+Alt+Enter; Ctrl+Alt+End; give the keyboard back

## Command palette {#shortcuts-palette}

The palette finds hosts, pages, snippets, scripts, tools and things to do, and connects to an address you type, such as ssh user@host.

- **Ctrl+K**: opens and closes it. The palette's button in the title bar shows its keys as they are now.
- Type to search; actions show their keys beside them; **Up** and **Down** move through what it found.
- **Enter**: runs the one highlighted.
- **Escape**: closes it.

@index: command palette; Ctrl+K; quick connect; search hosts

## Dialogs, lists and the lock screen {#shortcuts-dialogs}

In dialogs and questions:

- **Enter**: confirms (the same as the main button).
- **Escape**: cancels and closes. In the host editor, it closes it without saving.
- **Tab** and **Shift+Tab**: move between the controls of the dialog; the keyboard stays in it until it closes.

In lists and controls:

- In a list to choose from, **Up** and **Down** pick the previous or next choice.
- In a number box, **Up** and **Down** go up or down a step.
- In a menu, **Up** and **Down** move, **Enter** picks, **Escape** closes.

On the lock screen:

- **Enter**: unlocks with what you typed.
- **Tab**: moves between the lock screen's own controls only.
- **Escape**, while a PIN is asked: use the master password instead.
- In another Shellglow window (a remote screen, for example), **Enter** or **Space** brings up the main window, where you unlock.

See [The lock screen](#vault-lock).

@index: dialogs; Escape; Enter; lock screen; unlock; Tab

## The help window {#shortcuts-help}

- **F1**, in any Shellglow window and on the lock screen: opens the help at the page about where you are: the dialog open, the tool or server shown, the page of settings, or the page of the window. Shellglow keeps F1 for this, so a program running in a terminal doesn't receive it.
- **Tab**: moves between the parts of the help window (the Contents, Index and Search tabs, the list, the Back and Forward buttons, the page and the pages listed under **See also**).
- **Alt+Left** and **Alt+Right**: back and forward through the pages you have seen. Their keys can be changed too; the tips of the Back and Forward buttons show them.
- **Escape**: closes the help window, from anywhere in it, even with words typed in a field. What you typed in Index and Search is still there the next time you open it.

On the **Contents**, **Index** and **Search** tabs, **Enter** or **Space** opens the tab.

In the Contents tree:

- **Up** and **Down**: the previous or next page; **Home** and **End**: the first or last.
- **Right**: opens a chapter (or goes into it when it is open); **Left**: closes it, or goes up to its chapter.
- **Enter** or **Space**: opens or closes a chapter.

In the Index and Search tabs, type in the field, then press **Down** to go to the list. There, **Up**, **Down**, **Home** and **End** move, and **Enter** or **Space** opens the page.

On the page itself, **Up** and **Down** scroll a little, **Page Up**, **Page Down** and **Space** a screen, and **Home** and **End** go to the top or the bottom.

@index: help window; F1; contents; index; search help; Alt+Left; back; close help; Escape
