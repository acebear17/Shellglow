<p align="center">
  <img src="crates/shellglow-ui/ui/icons/logo.svg" width="96" height="96" alt="Shellglow" />
</p>

<h1 align="center">Shellglow</h1>

<p align="center">
  <strong>Your infrastructure. One workspace.</strong><br />
  A fast, open-source remote connection manager for SSH, RDP, VNC, file transfers and AI-assisted infrastructure management. Built with Rust. Designed for privacy, performance and control.
</p>

<div align="center">

[![Latest release][badge-release]][releases]
[![Download for Windows][badge-windows]][releases]
[![Download for Linux][badge-linux]][releases]
[![Download for macOS][badge-macos]][releases]

[![Licence: GPL-3.0-only][badge-licence]](LICENSE)
[![CI][badge-ci]][ci]

</div>

![Shellglow showing server metrics and a deployment log in SSH panes alongside a remote Linux desktop](docs/screenshots/hero.png)

<div align="center">
<details>
<summary><strong>Watch the demo</strong></summary>

https://github.com/user-attachments/assets/71cb912c-a7a9-4bbf-b1fa-360226ccac46

</details>
</div>

## Why Shellglow?

Watch server load, follow a deployment log and test the release on a remote desktop, all in one window. Save the workspace to reopen the same layout next time.

## Feature highlights

- **Compare servers.** Split a tab into panes and type into multiple SSH sessions at once.
- **Reach private services.** Forward a local port through SSH to open an internal dashboard in your browser.
- **Reuse commands.** Save a frequent command as a snippet and run it from a terminal.
- **Automate with scripts.** Write a Lua script that works across your hosts and reports what it found. It asks before it connects, and Lua comes with Shellglow.
- **Control AI access.** Choose which hosts, commands and file paths an AI program can use through the Model Context Protocol (MCP).
- **Watch AI work.** Pick how often an AI program asks first, watch its commands in a tab and take a terminal back at any time.

## Visual showcase

<details>
<summary><strong>View 7 screenshots</strong> · From host groups to AI permissions and themes</summary>

### Your entire infrastructure, organized.

Group hosts by environment and use tags to find a server across groups. Open the hosts you need in tabs or split panes.

![Hosts grouped into Production, Development and Homelab](docs/screenshots/hosts.png)

### Go beyond SSH.

Open an RDP or VNC session in a tab. Drag it beside a terminal to watch the desktop while you troubleshoot.

![The remote Linux desktop on dev-workstation-31 in a Shellglow tab](docs/screenshots/desktop.png)

### Manage files without leaving your workspace.

Browse a local build and a remote release directory side by side. You can also copy files between two servers or open a file browser beside a terminal.

![Two-pane file browser with the release directory on api-prod-01](docs/screenshots/files.png)

### Your secrets stay yours.

Choose a matching login from 1Password, Bitwarden, KeePassXC, Passbolt or Proton Pass when you connect. Shellglow reads the password only when needed and keeps a reference on the host.

![Sign-in dialog offering matching logins from password managers](docs/screenshots/secrets.png)

### AI with boundaries.

Claude Code wants to run `docker compose restart worker` on `api-prod-01`. Review the command and its target, then deny it, allow it once or save a rule for future requests.

![Claude Code requesting permission to restart the worker containers on api-prod-01](docs/screenshots/ai.png)

### Built for teams.

Set recommended defaults or enforce settings through Windows Group Policy, or JSON files on Linux and macOS. Here, locked SSH settings show which choices the organization controls.

![Managed SSH settings for host keys, legacy algorithms and agent forwarding](docs/screenshots/policy-ssh.png)

### Make it your own.

Follow the system theme or choose dark, light or high contrast. Adjust the accent color and terminal font to suit your setup.

![One workspace shown in dark mode on the left and light mode on the right](docs/screenshots/themes.png)

</details>

## Security and privacy

Shellglow requires no account and collects no analytics. Saved credentials live in an encrypted vault bound by default to your operating system account.

AI access is **off by default**. When you enable it, Shellglow records permission decisions in a local audit log. You can stop all AI access at once.

Shellglow checks GitHub for updates and can check whether saved hosts respond. Your organization can also configure background downloads. The [privacy policy](PRIVACY.md) explains what leaves your computer and how to control it.

## Performance

Shellglow runs network operations and file transfers off the UI thread. The [release tests](crates/shellglow-core/tests/budgets.rs) target local keystroke rendering within one frame at 120 Hz, smooth scrolling through 100,000 lines and less than 15 MB per idle SSH tab.

## Download and installation

Download from the [latest release][releases]. `x64`, `x86_64` and `amd64` are Intel/AMD. `arm64` and `aarch64` are ARM.

The Mac disk images, the Flatpak and the single Windows installer start with 0.4.0. In 0.3.1, `-<arch>-user.msi` installs for you alone and `-<arch>.msi` installs for everyone.

| System | File | How |
| --- | --- | --- |
| Windows | `Shellglow-<version>-<arch>.msi` | Run it, then choose just you or everyone ([more](docs/install/windows.md)) |
| Windows, no install | `Shellglow-<version>-windows-<arch>.zip` | Unzip and run `shellglow.exe` |
| Debian, Ubuntu | `shellglow_<version>-1_<arch>.deb` | `sudo apt install ./<file>` |
| Fedora, RHEL, openSUSE | `shellglow-<version>-1.<arch>.rpm` | `sudo dnf install ./<file>` (openSUSE: `sudo zypper install --allow-unsigned-rpm ./<file>`, [verify first](#verify-a-download)) |
| Arch and others | `Shellglow-<version>-<arch>.AppImage` | `chmod +x <file>`, then run it |
| Any distribution with Flatpak | `Shellglow-<version>-<arch>.flatpak` | `flatpak install --user <file>` |
| macOS 13 or later, Apple silicon | `Shellglow-<version>-macos-arm64.dmg` | Drag **Shellglow** onto **Applications** |
| macOS 13 or later, Intel | `Shellglow-<version>-macos-x86_64.dmg` | Drag **Shellglow** onto **Applications** |

The Flatpak's local terminals open your computer's own shell, outside the sandbox. Installing it fetches the Freedesktop runtime from Flathub.

The `.rpm` isn't signed yet: the signed `SHA256SUMS` is what vouches for it, so [verify the download](#verify-a-download) before installing. On openSUSE, `--allow-unsigned-rpm` lets `zypper` install an unsigned file that you name in that command, and changes no setting.

The `.deb` isn't signed either, and `apt` asks for no signature inside a file that you name. The portable zip, the AppImage and the Flatpak carry no signature of their own. The signed `SHA256SUMS` lists every package and archive the project publishes with a release and is what vouches for each of them (the two source archives GitHub adds aren't in it), so [verify the download](#verify-a-download) before installing.

On Windows, Shellglow needs Microsoft's Visual C++ runtime, which Windows doesn't include. From 0.4.0, the installer says so if it is missing, and shows where Microsoft offers it. For the portable zip, and for 0.3.1, [install it yourself](docs/install/windows.md#what-it-needs).

The Windows installer is unsigned, so SmartScreen may warn you. Verify the download before running the installer. [What Windows does with an unsigned program](docs/install/windows.md#what-windows-does-with-an-unsigned-program) has the rest.

The Mac app has no Apple Developer ID and isn't notarized, so the first time you open it you allow it once in **System Settings > Privacy & Security** with **Open Anyway**. [Installing on a Mac](docs/install/macos.md) has the steps, what the keychain asks after each update, and what isn't on macOS yet.

### Verify a download

Download `SHA256SUMS` and `SHA256SUMS.sig` from the same release into the directory containing your package. Verify the signature with OpenSSL 3 on Linux or in Git Bash on Windows. On a Mac, use OpenSSL 3 (from Homebrew, for example): the `openssl` macOS includes can't check it.

```sh
printf -- '-----BEGIN PUBLIC KEY-----\nMCowBQYDK2VwAyEAtivY6MEilmd1KNmYGu0ao8IGsrI4KtPRCC6KlyCPfN0=\n-----END PUBLIC KEY-----\n' > shellglow.pem
base64 -d SHA256SUMS.sig > SHA256SUMS.bin
openssl pkeyutl -verify -pubin -inkey shellglow.pem -rawin -in SHA256SUMS -sigfile SHA256SUMS.bin
```

Continue only if you see `Signature Verified Successfully`. Then check that your package appears in the output with `OK`.

```sh
sha256sum --ignore-missing -c SHA256SUMS
```

On a Mac, check your disk image with `grep -- '-macos-arm64.dmg' SHA256SUMS | shasum -a 256 -c` (or `-macos-x86_64.dmg`).

The built-in updater performs both checks automatically when it downloads an update. On a Mac it downloads and checks the new disk image too; you then drag the new Shellglow onto **Applications** yourself. For releases after 0.1.0, you can also verify build provenance with `gh attestation verify <file> --repo acebear17/Shellglow`.

To uninstall, open Windows **Settings > Apps > Installed apps**, select **Shellglow**, and choose **Uninstall**. On a Mac, move **Shellglow** from **Applications** to the Bin.

## Documentation

Press **F1** or select **?** in Shellglow for help with the current screen.

- [Getting started](crates/shellglow-ui/help/en/start.md) · [Keyboard shortcuts](crates/shellglow-ui/help/en/shortcuts.md) · [File transfers](crates/shellglow-ui/help/en/files.md)
- [Password managers](crates/shellglow-ui/help/en/managers.md) · [AI permissions](crates/shellglow-ui/help/en/ai.md) · [Policy reference](docs/policy-reference.md)
- [Architecture decisions](docs/adr/table-of-contents.md) · [Threat model](docs/threat-model.md)

## Roadmap

The [roadmap](ROADMAP.md) covers planned features, current limitations and available workarounds.

## Build from source

On Debian or Ubuntu, install `libfontconfig1-dev`, `libxkbcommon-dev` and `pkg-config` first. From the repository root, run

```sh
cargo build --release
```

### Run the checks

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test --release -p shellglow-core --test budgets
cargo deny check
cargo run -p shellglow-policy --bin shellglow-policy-gen -- --check
```

## Contributing

[Report a bug or suggest a feature](https://github.com/acebear17/Shellglow/issues). For code changes, read the [contribution guide](CONTRIBUTING.md) and [repository rules](AGENTS.md).

## License
Shellglow is licensed under the [GNU General Public License v3.0 only](LICENSE). The bundled terminal fonts are JetBrains Mono, Cascadia Mono, Fira Code and Source Code Pro (each OFL-1.1) and Hack (MIT and the Bitstream Vera license); their licenses are in [assets/fonts](assets/fonts/).

[releases]: https://github.com/acebear17/Shellglow/releases/latest
[ci]: https://github.com/acebear17/Shellglow/actions/workflows/ci.yml
[badge-windows]: https://img.shields.io/badge/Download-Windows-0078D4?style=for-the-badge&logo=windows&logoColor=white
[badge-linux]: https://img.shields.io/badge/Download-Linux-FCC624?style=for-the-badge&logo=linux&logoColor=black
[badge-macos]: https://img.shields.io/badge/Download-macOS-000000?style=for-the-badge&logo=apple&logoColor=white
[badge-ci]: https://img.shields.io/github/actions/workflow/status/acebear17/Shellglow/ci.yml?branch=main&style=for-the-badge&label=CI
[badge-licence]: https://img.shields.io/badge/licence-GPL--3.0--only-blue?style=for-the-badge
[badge-release]: https://img.shields.io/github/v/release/acebear17/Shellglow?style=for-the-badge&label=release&color=E05D1F
