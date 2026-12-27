# Updates {#updates}

Shellglow can find, check and install new versions by itself, from the project's releases on GitHub. Nothing is opened in your browser.

- Once a day, starting about twenty seconds after Shellglow opens, it looks for a new version. Start-up never waits for it.
- When there is one, an **Update to** button with the new version number appears in the title bar.
- Test versions and versions older than yours are never offered.

The only thing sent is the name and version of Shellglow. To turn the daily check off, open **Settings**, **Updates** and turn off **Check for updates**; then Shellglow never asks GitHub anything.

#### Checked before it is used

Each release comes with a list of the checksums of its files, signed by the project. Shellglow keeps a downloaded file only if it matches that list, and refuses a release whose signature doesn't check out. A broken or swapped download is never installed. A build of Shellglow that can't check the signature only offers the download, for you to install yourself.

@index: updates; new version; Check for updates; GitHub; release; Update to

## Checking and installing {#updates-install}

To check now, open **Settings**, then **About**, and press **Check for updates**. **This is the newest version.** means there is nothing newer.

When an update is offered, press **Update to** (in the title bar or on the **About** page). A window shows the version you have, what is new, and the file it would fetch. Choose:

- **Install (closes Shellglow)**: downloads, checks and installs it. Shellglow closes and opens again as the new version.
- **Download**: saves the file in your Downloads folder, to install yourself. **Show in folder** opens it.
- **Skip this version**: this version isn't offered again; a later one will be.
- **Remind me later**: asks again in a day.

While it works, the window shows **Downloading and verifying…** with a progress bar; **Cancel** stops it.

#### With sessions open

If sessions are still connected, Shellglow doesn't close them unasked. It offers **Close sessions and install**, or **Not now** to keep working and install later. If Shellglow is locked, the update waits until you unlock.

#### How it is installed

- On Windows, the Windows installer replaces Shellglow, then opens it again. If Windows needs a restart to finish, Shellglow says so. If the update needs a newer version of Microsoft's Visual C++ runtime than the computer has, it doesn't install and you keep the version you had. Shellglow says so, and **Download from Microsoft** opens the download in your browser. Installing the runtime needs an administrator.
- On Debian, Ubuntu, Fedora, RHEL and openSUSE, the system's package manager installs it, after asking for your system password.
- On macOS, Shellglow can't replace itself. **Download** saves the new disk image once it is checked; quit Shellglow, open the disk image and drag Shellglow onto **Applications**. macOS may ask you to allow it again, and asks once for your login password for the vault.
- In the Flatpak, Shellglow can't replace itself either. **Download** saves the new bundle once it is checked; install it with **flatpak install --user** followed by the file, then quit Shellglow, from the tray too if it stays there, and open it again.
- A copy that wasn't installed by an installer (unpacked by hand, for example) can't replace itself: download the file and update it the way you installed it.

If the install fails, you keep the version you had.

#### Installing over an open Shellglow

If you run a Windows installer (MSI) yourself while Shellglow is open, it asks whether to close Shellglow and open it again afterwards. If sessions, transfers or servers are still running, Shellglow asks you before it closes. Leave it open instead, and Windows may need a restart to finish.

@index: install update; Download; Skip this version; Remind me later; Close sessions and install; Not now

## Updates managed by your organisation {#updates-managed}

When your organisation manages Shellglow, it decides when to update it, so Shellglow doesn't update itself. The **About** page then says **Updates are managed by your organisation**, and nothing is checked or downloaded.

This happens when:

- a managed policy of your organisation turns **Check for updates** off (see [Organisation policies](#policies)), or
- Shellglow was installed for everyone on a Windows computer.

Other policies, about anything else, leave updates as they are. Ask your helpdesk when you need a newer version.

@index: updates managed; Updates are managed by your organisation; organisation; per-machine install
