# ADR 0017 — Linux: X11 first, and fitting into the desktop

- **Status:** Accepted
- **Date:** 2026-12-05

## Decision
1. **X11 first where both are offered.** On a Linux desktop that offers Wayland and X11 (XWayland), Shellglow opens its windows through X11. The windowing library under Slint (winit 0.30) can't, on Wayland, tell a window where it is, bring a window to the front, or receive dropped files, so a tab couldn't be torn off and put back, a notice couldn't bring Shellglow forward, and files couldn't be dropped onto a folder. Setting `SHELLGLOW_WAYLAND=1` keeps Wayland. On a desktop with Wayland only, Wayland is used and those three are missing; when Shellglow can't take the front it asks the desktop to point at it. This is reviewed when winit 0.31 reaches Slint.
2. **Named for the desktop.** The windows carry the app id `shellglow`, matching `shellglow.desktop` (`StartupWMClass=shellglow`) and the icon; notices name the same launcher. The packages add an AppStream file.
3. **Light or dark from the desktop.** "Auto" follows what the toolkit hears from the desktop (the settings portal on Linux) and changes with it while Shellglow runs.
4. **Libraries opened while running are named in the packages.** The window system's libraries (libX11, libX11-xcb, libXcursor, libXi, libxkbcommon-x11, libwayland-client) are opened while running, so the deb, rpm and PKGBUILD list them; the keychain service, the desktop portal and xdg-utils are recommended. Release packages are built on AlmaLinux 8 (glibc 2.28), for x86_64 and aarch64, so they start on every supported distribution.
5. **No keychain service.** A desktop without the Secret Service (minimal installs, tiling window managers) starts unlocked with passwords kept for this run only, and says so; Shellglow stays locked only when a keychain answers.

## Why
The Linux review found Shellglow would build but behave worse than on Windows in the default sessions of GNOME and KDE, and wouldn't start on systems older than the build machine. Each part keeps the features that were asked for working on every target distribution.

## Other option
Stay on Wayland and drop tear-off, drop and bring-forward there until winit 0.31; build packages on the newest Ubuntu. Both leave features or distributions behind.
