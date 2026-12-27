<!-- SPDX-License-Identifier: GPL-3.0-only -->
# Installing Shellglow on a Mac

Shellglow for macOS is an app in a disk image (`.dmg`). It isn't signed with an Apple Developer ID and isn't
notarized by Apple, so the first time you open it, macOS asks you to allow it in System Settings. This page says
how, and what else is different on a Mac. The decisions behind it are in [ADR 0067](../adr/0067-shellglow-on-macos.md).

The Mac disk images start with 0.4.0; 0.3.1 has no macOS build.

## What you need

- macOS 13 Ventura or later. Shellglow is built for macOS 13, its tests run on macOS 15 Sequoia, and each
  release is installed and started on macOS 15 and macOS 26 Tahoe. It hasn't been tried on 13 or 14.
- The disk image for your kind of Mac. Choose **Apple menu > About This Mac**:

  | It says | Download |
  |---|---|
  | **Chip**: Apple M1, M2, M3, M4… | `Shellglow-<version>-macos-arm64.dmg` |
  | **Processor**: Intel… | `Shellglow-<version>-macos-x86_64.dmg` |

  The Intel copy also runs on Apple silicon through Rosetta, more slowly. Choose the one for your Mac.

## Download and check it

1. From the [latest release](https://github.com/acebear17/Shellglow/releases/latest), download your disk image and
   `SHA256SUMS`.
2. In Terminal, in the folder with both files, check that the file arrived whole:

   ```sh
   grep -- '-macos-arm64.dmg' SHA256SUMS | shasum -a 256 -c
   ```

   Use `-macos-x86_64.dmg` for the Intel copy. Go on only if it says `OK`.

`SHA256SUMS` is itself signed with the project's key. To check that signature, follow
[Verify a download](../../README.md#verify-a-download) with OpenSSL 3. The `openssl` that comes with macOS is
LibreSSL and can't check it. OpenSSL 3 is available from Homebrew, for example.

## Install

1. Open the disk image.
2. Drag **Shellglow** onto **Applications**.
3. Eject the disk image (the eject button beside **Shellglow** in Finder's sidebar).

Open Shellglow from **Applications**, not from the disk image or the Downloads folder. A copy opened from there runs
from a temporary place, and AI programs you connect to Shellglow lose track of it later.

## Open it the first time

Shellglow has no Developer ID, so macOS can't check who made it, and stops the first open of a downloaded copy. To
allow this one app:

1. Open **Shellglow** from Applications. macOS says it can't verify it. Choose **Done**. Don't move it to the Bin.
2. Open **System Settings > Privacy & Security**, and scroll to **Security**.
3. Next to the message about Shellglow, choose **Open Anyway**, and enter your login password.
4. Choose **Open Anyway** once more when macOS asks.

macOS remembers the choice for this copy. You don't need to turn Gatekeeper or System Integrity Protection off,
change any other security setting, or use Terminal for this, and you shouldn't. Allow only a copy you downloaded
from the release page and checked as above.

Apple describes the same steps in [Safely open apps on your Mac](https://support.apple.com/en-us/102445).

## The keychain

Shellglow's vault is tied to your macOS account through your login keychain: an item named
**Shellglow vault binding** holds a random value that only your account can read. The vault's file is useless
without it, on another account or another Mac.

Because the app has no Developer ID, macOS sees each update as a new app. **After each update, macOS asks once for
your login password** to let Shellglow read that item. Enter it and choose **Always Allow**. It doesn't ask again
until the next update.

If you choose **Deny**, the vault stays shut and Shellglow says the keychain didn't let it in. Quit Shellglow and
open it again to be asked again.

## Local network

When you first connect to a server on your own network, macOS may ask whether Shellglow may find and connect to
devices on your local network. Choose **Allow**: without it, servers on your network can't be reached, while servers
on the internet can. You can change it later in **System Settings > Privacy & Security > Local Network**. macOS may
ask again after an update.

## Keys

- **Command (⌘)** is for Shellglow's shortcuts, where Windows and Linux use Ctrl. In a terminal, ⌘C copies and
  ⌘V pastes, while Copy and Paste keep their usual keys.
- **Control (⌃)** is the terminal's: ⌃C stops a program, ⌃D ends a shell.
- **In a remote desktop**, ⌃ is sent as Ctrl and ⌘ as the Windows key.
- **Option (⌥)** types the character macOS gives it, as in Terminal. Option as Meta isn't available yet.
- **⌘Q** asks before closing anything that would be lost, as **Quit Shellglow** in the menu of Shellglow's icon
  in the menu bar does, and so do the Dock's **Quit**, logging out, restarting and shutting down. Whether running
  terminals and remote desktops count follows **Confirm before closing a running session** and **Ask before
  closing a connected desktop** in **Settings**. When Shellglow asks, the Mac stops logging out, restarting or
  shutting down: answer, then try again. While Shellglow is locked and something is running or a document isn't
  saved, it asks you to quit a second time instead, which ends what is running and loses what isn't saved.

## Update

Shellglow tells you when a new version is out. **Download** in its update window saves the disk image for your
Mac to **Downloads** and checks it against the signed checksums. It doesn't install it itself:

1. Open the downloaded disk image (or download and check it yourself as above).
2. Quit Shellglow (⌘Q).
3. Drag the new **Shellglow** onto **Applications**, and choose **Replace**.
4. Open it. macOS may ask you to allow it again (**Open Anyway**), and then asks once for your login password for
   the keychain.

Your hosts, settings and vault stay as they were.

## Uninstall

1. Quit Shellglow.
2. Move **Shellglow** from **Applications** to the Bin.

That leaves your data, in case you install it again. To remove it as well:

| What | Where |
|---|---|
| Hosts, settings, logs and the vault | `~/Library/Application Support/Shellglow` |
| What Shellglow's processes share while they run | `~/Library/Caches/Shellglow` |
| The vault's tie to your account | **Keychain Access**, login keychain: **Shellglow vault binding** |
| A **Terminal log folder** you chose, if any | wherever you chose it |
| A profile folder you chose with `--profile` or `SHELLGLOW_PROFILE`, if any | wherever you chose it |

The complete list is in [PRIVACY.md](../../PRIVACY.md).

Deleting the vault deletes the passwords in it for good: the recovery code can't bring back a file that's gone.
To be able to get them back, first copy **vault.sgv** somewhere safe, and keep its recovery code as well.

## What isn't on macOS yet

- **Scripts from others.** Your own Lua scripts run. Imported scripts don't: macOS has no way yet to shut them in
  as Windows and Linux do.
- **Opening files or links from Finder** with Shellglow.
- **A local shell's folder following the terminal**, for new tabs and the file browser.
- **Tools that read system details**: hardware, the ports in use and the network scan. Serial connections work.
- **OpenSSH's `%l`, `%i` and `%C` tokens** in `~/.ssh/config`.
- **Reduced motion and reduced transparency** from System Settings.
- **The DHCP server keeping to one network card.** It hears every network card, and says so when it starts.
- **Programs from Homebrew on Apple silicon** aren't looked for in `/opt/homebrew/bin` unless they are on the `PATH` macOS gives apps.
- **Remote-desktop and VNC programs** other than the ones Shellglow knows on Linux.
- **Keys made for the Mac.** With the default keys, no shortcut switches tabs on a Mac: macOS keeps ⌘Tab and
  ⇧⌘Tab for switching apps, and ⌥ with a letter or a digit types a character rather than running a shortcut,
  which takes ⌥1 to ⌥9 (tabs 1 to 9), ⌥Z (word wrap) and the optional ⌥F choice for taking a word from AI Assist.
  macOS also keeps ⌘Space (Spotlight) and ⌘H (hide). Shortcuts of ⌘ with a letter need a Latin keyboard layout;
  on Cyrillic, Greek and similar layouts, ⌘C and ⌘V don't copy or paste in a terminal (the menu still copies and
  pastes). Give actions other keys in **Settings**, **Keyboard shortcuts** (keys with Control (⌃) can't be used as
  shortcuts yet).

The [roadmap](../../ROADMAP.md) lists what is planned.

## If something goes wrong

- **"Shellglow is damaged and can't be opened."** The download is incomplete or changed. Delete it, download it
  again, and check it as above.
- **No Open Anyway button.** Open **System Settings > Privacy & Security** straight after trying to open Shellglow:
  the button shows there for about an hour after that.
- **The vault belongs to another account**, after moving to a new Mac or a new account. That is by design: the
  vault opens only where it was made. Bring it back with its recovery code (**Settings > Vault**), or make a new one.
- **The keychain keeps asking.** Choose **Always Allow**, not **Allow**: **Allow** is for this one time.

For anything else, see [Troubleshooting](../../crates/shellglow-ui/help/en/trouble.md) in the manual, or
[open an issue](https://github.com/acebear17/Shellglow/issues).
