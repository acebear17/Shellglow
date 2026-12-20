<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0067 — Shellglow on macOS: an app signed ad hoc, tied to the login keychain

- **Status:** Accepted (2026-12-19)
- **Date:** 2026-12-19
- **Amended:** 2026-12-20 — the Dock's Quit, logging out and the Dock icon (D9, D10).
- **Relates to:** [ADR 0002](0002-platform-rules.md) (platforms), [ADR 0019](0019-updates-from-github-releases.md)
  (updates), [ADR 0020](0020-vault-file-cryptography-and-user-binding.md) (the vault's tie to the account),
  [ADR 0056](0056-containing-the-script-worker.md) (the script worker),
  [ADR 0010](0010-how-assistants-reach-the-app.md) (the AI bridge)

## Context

`ci.yml` has built and tested Shellglow on Apple silicon and Intel Macs since the macOS job was added, as a check
that never stops a merge. Nothing more: there was no app to install, and three things kept a Mac build from being
usable.

- The `keyring` crate was built without its macOS store, so on a Mac it kept everything in memory. A vault made
  there would look like another account's vault after the next start, because what tied it to the account was gone.
- The system's Quit (Command-Q, the app menu) ended the program at once, skipping the check for unsaved work and the
  orderly end that closes transfers, scripts and servers' ports.
- The terminal took the Command key for Control, so Command-C sent an interrupt to the shell, and Control did nothing
  the shell could use.

There is no Apple Developer ID and no notarization, and none is planned: the project doesn't pay for them.

## Decisions

1. **One app per kind of Mac, each in a disk image.** `Shellglow-<version>-macos-arm64.dmg` for Apple silicon and
   `Shellglow-<version>-macos-x86_64.dmg` for Intel, built on a Mac of that kind. Not a Universal 2 app: that is
   twice the download for everyone, and each half would still need checking on its own kind of Mac. Each image
   holds `Shellglow.app` and a link to `/Applications`. The bundle's identifier is `io.github.acebear17.Shellglow`.
   The app holds `shellglow` and the AI bridge `shellglow-mcp`, nothing else.
2. **macOS 13 or later.** `MACOSX_DEPLOYMENT_TARGET` in `.cargo/config.toml` is the one place it is written: rustc
   and the C compilers read it, `packaging/macos/bundle.sh` writes it into `Info.plist` as
   `LSMinimumSystemVersion`, and `check.sh` makes sure every program was built for it. CI runs the tests on macOS 15 and
   installs and starts the app on 15 and 26 only. GitHub has no older Macs, so 13 and 14 are what the app is built for, not what was tried.
3. **Signed ad hoc, with no Developer ID and no notarization.** Signed from the inside out after the last change to
   the bundle, with no entitlements and no hardened runtime. The signature says the files are whole, not who made
   them. So Gatekeeper refuses the first open of a downloaded copy, and the person allows it once, for this app,
   in System Settings › Privacy & Security › Open Anyway. The documents never tell anyone to turn Gatekeeper or
   System Integrity Protection off, or to remove the quarantine attribute.
4. **Updates are installed by the person.** The updater knows a Mac copy (`Install::Mac`, ADR 0019): it offers the
   disk image for the Mac's chip, downloads it to Downloads and checks it against the signed `SHA256SUMS`, as every
   download is. It never replaces the app itself: a new image is checked by Gatekeeper again, and the person drags
   it over the old one.
5. **The vault is tied to the account by the login keychain** (`macos-keychain`, ADR 0020 D4). `keyring` is built
   with its macOS store (`apple-native`, through Apple's Security framework). Sealing makes a generic password in
   the login keychain under the service `Shellglow vault binding`, named by 32 random hexadecimal digits, which
   holds the random secret. The vault's header keeps only the name. Another account, or the same account on another
   Mac, has no such item, and is told the vault is someone else's. No new cryptography: the keychain does the
   keeping, as DPAPI does on Windows.
6. **Ad-hoc signing makes the keychain ask after each update.** macOS lets an app read its own keychain items without
   asking while its signature stays the same. An ad-hoc signature changes with every build, so after an update
   macOS asks for the login password once. Always Allow makes it stop asking until the next update. Deny leaves the
   vault shut, and Shellglow says the keychain refused. Nothing promises that opening with the account goes on
   without a question across updates.
7. **Folders of the account's Library.** The profile and the vault are in `~/Library/Application Support/Shellglow`,
   as `%APPDATA%\Shellglow` holds both on Windows. The claims every process of the account shares are in
   `~/Library/Caches/Shellglow/claims`. The hardware id is `IOPlatformUUID`, and the memory that picks the vault's
   hardening is `hw.memsize`.
8. **Command is the app's, Control the terminal's.** Shortcuts take Command where Windows and Linux take Control,
   and are written with the Mac's symbols (⌃⌥⇧⌘). In a terminal, Command-C copies and Command-V pastes, other
   Command keys are never typed, and Control makes control characters. Option types the character macOS gives it,
   as Terminal does by default. Option as Meta isn't offered yet.
9. **Every Quit goes through Shellglow.** The main, tab and help windows each give the system's app menu About,
   Settings and Quit (Command-Q), which run Shellglow's own actions. Quit asks about unsaved work as the tray does,
   and the lock screen's rule holds. The Dock's Quit, logging out, restarting, shutting down and other programs'
   quit requests come to the application's delegate as `applicationShouldTerminate:`. The delegate is the window
   library's (winit). It doesn't answer, which AppKit takes as ending at once, and it panics once the application
   has a delegate of anyone else, so `shellglow-osbind` adds the answer to its class. When Quit would ask nothing
   (nothing would be lost, or, while locked, Quit was already chosen once and the vault isn't being opened or
   written), Shellglow does its last steps there and lets macOS end it. Otherwise it says no and asks as Quit in the
   app menu does: macOS then stops logging out, restarting or shutting down, and says Shellglow stopped it.
   `NSTerminateLater`, the third answer, wasn't chosen: AppKit then runs a loop of its own until it is told, and
   Shellglow's event loop can't end inside it. `applicationShouldHandleReopen:hasVisibleWindows:` is added the same
   way: a click on the Dock icon, or opening Shellglow again, brings the main window back when it is in the menu
   bar or minimised. Both are added with the `objc2` crate (MIT), the version `tray-icon` already brings.
10. **Built and checked by `macos.yml`.** Called by `packages.yml` for every release and every week, by hand, and by
    a pull request that changes the packaging or the bindings that add those answers. It builds on macOS 15 (Apple
    silicon, Intel), runs the tests (on a pull request `ci.yml` runs them instead) and the keychain binding on a
    keychain made for the run, makes and checks each image, and checks each again on macOS 26. `release.yml` lists
    the images in `SHA256SUMS` and signs it with the release key (ADR 0019). No repository secret is needed.

## Not on macOS yet

The script worker, which shuts scripts in (ADR 0056): macOS has no containment for it yet, so it isn't shipped,
and only a person's own scripts run. Also not yet: opening files or links from Finder; a shell's folder following
the terminal; the tools that read `/proc` (hardware, ports, network scan); OpenSSH's `%l`, `%i` and `%C` tokens;
reduced motion and transparency; Homebrew's folders when looking for programs; remote-desktop programs other than
Linux's; and the DHCP server keeping to one network card.

## Consequences

- A Mac gets an app it can install and keep, with the vault working as it does on Windows and Linux.
- Each update asks for the login password once, and each first open needs Open Anyway. A Developer ID would
  remove both. That needs a paid membership, which is a separate decision.
- macOS is listed as supported for what is listed above, with the gaps said where people read them
  (`docs/install/macos.md`, the manual).

## Alternatives

| Alternative | Why not |
|---|---|
| Universal 2 | Twice the download for everyone, and no less checking |
| Developer ID and notarization | A paid membership the project doesn't have |
| A file as the binding | Anyone who copies the folder would have the vault's tie too. The keychain keeps it per account |
| `keyring`'s memory store (what was there) | The vault looks like another account's after a restart |
| Homebrew first | Can come later, from the same images |
| `NSTerminateLater` for the system's Quit | AppKit waits in a loop of its own, where Shellglow's event loop can't end |
| An application delegate of Shellglow's own | winit panics when its delegate is replaced, so the two answers are added to its class |
