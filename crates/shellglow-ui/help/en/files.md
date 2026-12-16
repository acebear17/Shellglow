# Files {#files}

The **Files** page is a file browser with two sides, so you can copy files between your computer and a server, or between two servers.

Each side can show this computer or any of your hosts that offer files: SSH, SFTP, FTP, S3, WebDAV, Azure Blob Storage and Google Cloud Storage hosts. To open a host's files straight away, choose **Files on this host** in the host's menu on the **Hosts** page; the host opens on the right side.

You can also see a server's files beside its terminal (see [Files beside a terminal](#terminal-files)).

Your organisation can turn the file browser off.

@index: files; file browser; SFTP; FTP; S3; WebDAV; Azure; Google Cloud Storage; file manager

## The two sides {#files-sides}

At the top of each side is a list of places: **This computer** and your hosts. Choose one to show its files. If the host asks for a password or a server key, Shellglow asks you, as it does for a terminal.

Under the list:

- **Up** goes to the folder above, and **Refresh** reads the folder again.
- **Show hidden files** shows or hides hidden files (see [Hidden files, filters and sorting](#files-hidden)).
- The **Folder** box shows where you are. Type another folder and press **Enter** to go there.
- The **Filter** box shows only names containing what you type.

Double-click a folder to open it, and double-click a file to edit it (see [Editing files](#files-edit)). Links lead to what they point at.

Click a file to choose it. Hold **Ctrl** and click to choose several, or **Shift** to choose a run of them. The bottom of the side shows how many items there are, or how many are chosen.

From the keyboard, press **Tab** until a list has the keyboard. The arrow keys, **Home**, **End**, **Page Up** and **Page Down** move in it and choose the file you are on. Hold **Shift** to choose a run of files, or **Ctrl** to move without choosing and press **Space** to add one. **Enter** opens, **Delete** deletes (Shellglow asks first) and the **Menu** key or **Shift+F10** opens the menu. The column headings can be reached with **Tab** too.

If a folder can't be read, the side says **Couldn't open this folder**, with the reason and **Try again**.

@index: two sides; places; This computer; Up; Refresh; Folder; choosing files

## Copying and transfers {#files-transfers}

To copy files from one side to the other:

1. Open the folder you want to copy to on one side.
2. On the other side, choose the files or folders to copy.
3. Click **Copy →** (on the left side) or **← Copy** (on the right side). You can also right-click and choose **Copy**.

You can also drag files from your computer (from the Windows Explorer, for example) and drop them on the window: they are copied to the side showing a server. If neither side shows one, Shellglow says to open a server on one side first.

#### The transfer list

Transfers appear in a list below the two sides, each with a progress bar. Several files are copied at the same time (four, unless your settings say otherwise), and modification dates are kept.

- **Pause** and **Go on** stop and continue a transfer.
- **Try again** restarts one that failed.
- **Stop** (the cross on a transfer that is still going on) stops it. It stays in the list.
- **Remove from the list** (the cross on a finished transfer) takes away that one transfer and no other. If it failed, the half-copied file it left is deleted with it.
- **Clear completed**, at the top of the list, takes away every transfer that finished well. Failed and stopped transfers stay, so you can still try them again.

Taking a transfer off the list never deletes the files it copied.

Transfers that aren't finished stay in the list when you close Shellglow. The next time you open it they are paused: click **Go on** to continue. Before adding to a half-copied file, Shellglow checks that the file and the server are still the same. If they aren't, it asks: **Start over** copies the file again from the start, **Skip** leaves it out.

If changes to the list can't be saved, for example because the disk is full, a warning stays on screen until they are. Transfers go on meanwhile. If you close Shellglow before then, the list may be out of date the next time it starts.

When a file of the same name is already there, Shellglow asks: **Replace**, **Keep both** (the new one becomes `name (1)`) or **Skip**. When several files are copied, **Replace all** and **Skip all** answer for the rest too.

It also asks when a folder has the name of a file that is there, or the other way round. A folder that is there is never replaced by a file: choose **Keep both** or **Skip**.

Dragging files out of Shellglow onto your desktop isn't possible yet: use **Copy** to this computer instead.

@index: copy files; transfer; upload; download; drag and drop; Replace; Skip; transfer list

## Editing files {#files-edit}

To edit a file on a server, double-click it, or choose it and click **Edit** (the pencil button).

Shellglow fetches a copy and opens it in a program on your computer. Each time you save it there, Shellglow sends your changes back to the server through the transfer list and says **Sent your changes to** the file.

Active edits appear in the **Open edits** panel on the **Files** page and in the terminal's file pane, showing each file's host, folder and status. From there you can reopen the file in your editor, send pending or failed changes again, save a copy on this computer, or close the editing session.

If someone changed or removed the file on the server while you were editing, your save is not sent, so neither version is lost. Select **Resolve…** to choose whether to **Replace server file** (or **Re-create on server**), **Keep server version and reload**, **Save as a new file on server**, **Save a copy on this computer**, or **Decide later**.

The copy is removed when you close the editing session. If Shellglow is closed while changes haven't reached the server yet, it asks before quitting; unsent copies stay in the **editing** folder of [Shellglow's data folder](#trouble-data) and reappear in **Open edits** the next time Shellglow starts so you can reopen, send, save a copy or discard them.

#### Which program opens it

- Plain files open in the program your system uses for them.
- Scripts and other files that would run when opened (such as .bat, .ps1, .sh or web pages) open in a plain text editor instead: Notepad on Windows.
- Programs are never opened: Shellglow says the file is a program, so it isn't opened here.

Files on this computer open directly, in the same way.

@index: edit file; remote editing; Notepad; text editor; save back to server; open file

## Permissions, renaming and deleting {#files-permissions}

Right-click a file or folder for a menu: **Open**, **Edit**, **Copy**, **Rename**, **Permissions**, **New folder** and **Delete**.

#### Permissions

The **Permissions** column shows who may read, write and run each file, as on Linux (for example **rw-r--r--**). To change them, choose the file, right-click, choose **Permissions** and type the new value as three digits:

- **644**: the owner can read and write; everyone else can only read.
- **755**: as 644, and everyone may also run it (or open the folder).
- **600**: only the owner can read and write it.

#### Renaming and new folders

**Rename** asks for the new name. **New folder** (also a button at the bottom of each side) asks for the name of the folder to make.

#### Deleting

Choose the files and click **Delete** (the bin button), or choose **Delete** in the menu. Shellglow asks whether to delete them for good, because **This can't be undone.**

@index: permissions; chmod; 644; 755; rename; new folder; delete files

## Hidden files, filters and sorting {#files-hidden}

#### Hidden files

On Linux and similar systems, files whose names start with a dot (such as **.bashrc**) are hidden. Click **Show hidden files** (the eye button) to show them; they look a little faded. Click again to hide them. Each side remembers its own choice. Whether hidden files are shown at first is set in [Settings](#settings).

#### Filtering

Type part of a name in the **Filter** box to show only the files whose names contain it. Clear the box to see everything again.

#### Sorting

Click a column heading, **Name**, **Changed** or **Size**, to sort by it. Click the same heading again to reverse the order. An arrow beside the heading shows how the list is sorted.

On a narrow window, the **Changed** and **Permissions** columns are left out to make room for the names.

@index: hidden files; dot files; filter; sort; columns; show hidden files
