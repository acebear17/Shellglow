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

You can also drag files from your computer (from the Windows Explorer, for example) and drop them on a side: they are copied into the folder that side shows, whether it is a server or this computer. On Windows the side under the pointer lights up before you let go. Where the system doesn't say where the pointer is, Shellglow asks which side to copy to once you drop. If that side is still opening its folder, or shows another folder by the time you choose, nothing is copied and Shellglow says so.

#### The transfer list

Transfers appear in a list below the two sides. Each one says what it copies, from which place to which, what it is doing in words (**Waiting its turn**, **Copying**, **Checking the copy**, **Paused**, **Interrupted**, **Finished**, **Skipped**, **Failed** or **Stopped before the end**), how much is copied, how fast and how long is left. Several files are copied at the same time (four, unless your settings say otherwise), and modification dates are kept.

- **Pause** and **Go on** stop and continue a transfer.
- **Start next** (the arrow on a transfer that waits its turn) moves it before the others that wait.
- **Try again** restarts one that failed or was stopped. Files already copied are kept.
- **Stop** (the cross on a transfer that is still going on) stops it and removes the file it was half-way through. It stays in the list.
- **Remove from the list** (the cross on a finished transfer) takes away that one transfer and no other. If it failed, the half-copied file it left is deleted with it.

Above the list, **Pause all**, **Go on with all**, **Try all again** and **Stop all** act on every transfer at once; Shellglow asks before stopping them all. **Clear completed** takes away every transfer that finished well or was skipped. Failed and stopped transfers stay, so you can still try them again.

Taking a transfer off the list never deletes the files it copied.

A transfer that ends with **Skipped** copied nothing, because the file was already there and you chose to skip it. When copies are checked (see [File transfer settings](#settings-file-transfer)), a finished transfer says that the copy was checked, or **Size checked**, and a copy that doesn't match counts as failed. If a transfer fails while you are on another page, Shellglow tells you, with **Show** to come here.

#### When a file is already there

When a file of the same name is already where the copy goes, Shellglow asks before replacing it. The question names the folder and the file, and gives the size and the date of both: the one being copied and the one already there.

- **Replace** puts the new file in place of the old one.
- **Keep both** keeps the old file and gives the new one a free name, such as `name (1)`.
- **Skip** leaves this file out.
- **Stop** stops the whole transfer. Nothing already there is changed.

When a folder is copied, **Replace all**, **Keep both for all** and **Skip all** answer for the rest of its files too. A folder that is there is never replaced by a file: choose **Keep both** or **Skip**. To be asked every time, keep **Confirm before overwriting** on in [Settings](#settings-file-transfer).

#### After a restart

Transfers that aren't finished stay in the list when you close Shellglow. The next time you open it, Shellglow says how many came back, and they wait in the list: click **Go on** to continue. Before adding to a half-copied file, Shellglow opens both places again, checks that they are the same server and account, and that the file and what was copied so far are still the same. If the file changed, it asks: **Start over** copies the file again from the start, **Keep both** copies it under a free name, **Skip** leaves it out.

If a server is not the same server or account any more, the transfer says so and doesn't go on by itself: **Go on anyway…** asks first. Stopping a transfer that came back opens its places to remove the unfinished file it left; if that can't be done, Shellglow asks before stopping it and leaving the file.

Transfers with a host that isn't saved (opened with Quick connect) can't go on after a restart. When you close Shellglow while there are such transfers, it says so first.

If changes to the list can't be saved, for example because the disk is full, a warning stays on screen until they are. Transfers go on meanwhile. If you close Shellglow before then, the list may be out of date the next time it starts.

#### Transfer history

Click **History** above the list, or **Transfer history** when the list is empty, to see the finished transfers Shellglow keeps: what was copied, from where to where, how it ended, its size and when. Type in **Filter** to find one. **Clear history** forgets them all, after asking. It doesn't delete any copied file and doesn't stop anything that is going on, waiting or interrupted. How many days finished transfers are kept is set in [Settings](#settings-file-transfer).

Dragging files out of Shellglow onto your desktop isn't possible yet: use **Copy** to this computer instead.

@index: copy files; transfer; upload; download; drag and drop; Replace; Skip; Keep both; transfer list; pause all; stop all; transfer history; clear history; interrupted transfer; resume; verification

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

The **Permissions** column shows who may read, write and run each file, as on Linux (for example **rw-r--r--**). It is there only on places that have permissions: SFTP and FTP servers, and this computer on Linux. S3, WebDAV, Azure and Google Cloud Storage don't have any, and neither do Windows folders, so the column and the **Permissions** action are left out there.

To change them, choose one or more files, right-click, choose **Permissions** and type the new value as three or four digits from 0 to 7. The box starts with the permissions the files have now, when they all have the same ones:

- **644**: the owner can read and write; everyone else can only read.
- **755**: as 644, and everyone may also run it (or open the folder).
- **600**: only the owner can read and write it.

Only the files you chose change, not what is inside a folder, and nothing else about them changes: not the owner, not the dates. **Cancel** changes nothing. Your organisation can forbid changing permissions on servers.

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
