<p align="center">
  <img src="crates/shellglow-ui/ui/icons/logo.svg" width="96" height="96" alt="Shellglow" />
</p>

<h1 align="center">Shellglow</h1>

<p align="center">
  <strong>A modern, open-source remote connection manager built for professionals who value performance, privacy and control.</strong><br />
  Keep your hosts in groups, open terminals and remote desktops (RDP, VNC) in tabs and split
  panes, move files, forward ports and run snippets from one fast window. Companies can manage it with policy, and AI programs
  can work through it only as far as you allow.
</p>

<div align="center">

[![Download for Windows][badge-windows]][releases]
[![Download for Linux][badge-linux]][releases]
[![CI][badge-ci]][ci]
[![Licence: GPL-3.0-only][badge-licence]](LICENSE)

</div>

<p align="center">
  <a href="https://github.com/acebear17/Shellglow/releases/latest">Download</a> ·
  <a href="crates/shellglow-ui/help/en/start.md">Documentation</a> ·
  <a href="docs/policy-reference.md">Policy reference</a> ·
  <a href="ROADMAP.md">Roadmap</a> ·
  <a href="docs/adr/table-of-contents.md">Decisions</a> ·
  <a href="CONTRIBUTING.md">Contributing</a> ·
  <a href="https://github.com/acebear17/Shellglow/issues">Issues</a>
</p>

## Install

> [!IMPORTANT]
> **Upgrading from 0.1.0?** Make sure you have your vault recovery code before updating.
> Shellglow 0.2.0 normalizes the master password and PIN to Unicode NFC. If you originally
> entered a letter and accent as separate characters, your old credential may stop working.
> For a rejected PIN, unlock with the master password and set a new PIN. If the master
> password is affected, use the recovery code to set a new one. ASCII credentials are unaffected.
Download from the [latest release][releases]. `x64` and `x86_64` are Intel/AMD; `arm64` and `aarch64` are ARM.

| System | File | How |
| --- | --- | --- |
| Windows, just you | `Shellglow-<version>-<arch>-user.msi` | Run it; no administrator needed |
| Windows, everyone | `Shellglow-<version>-<arch>.msi` | Run it; Windows asks for an administrator |
| Windows, no install | `Shellglow-<version>-windows-<arch>.zip` | Unzip and run `shellglow.exe` |
| Debian, Ubuntu | the `.deb` | `sudo apt install ./<file>.deb` |
| Fedora, RHEL | the `.rpm` | `sudo dnf install ./<file>.rpm` |
| Arch and others | `Shellglow-<version>-<arch>.AppImage` | `chmod +x <file>`, then run it |

The Windows installers are not code-signed, so SmartScreen may warn: choose **More info**, then **Run anyway**.

#### Check a download

Each release is signed. With `SHA256SUMS` and `SHA256SUMS.sig` from the release beside the file you downloaded, check that the project made the list (Linux, or Git Bash on Windows; OpenSSL 3):

```
printf -- '-----BEGIN PUBLIC KEY-----\nMCowBQYDK2VwAyEAtivY6MEilmd1KNmYGu0ao8IGsrI4KtPRCC6KlyCPfN0=\n-----END PUBLIC KEY-----\n' > shellglow.pem
base64 -d SHA256SUMS.sig > SHA256SUMS.bin
openssl pkeyutl -verify -pubin -inkey shellglow.pem -rawin -in SHA256SUMS -sigfile SHA256SUMS.bin
```

It has to say `Signature Verified Successfully`. Then check that the file is the one on the list:

```
sha256sum --ignore-missing -c SHA256SUMS
```

Shellglow's own updates do both by themselves. Releases after 0.1.0 also record how they were built: `gh attestation verify <file> --repo acebear17/Shellglow`.

To uninstall, open Windows **Settings > Apps > Installed apps**, select **Shellglow**, and choose **Uninstall**.

Shellglow checks GitHub for updates and checks whether saved hosts answer, and an organisation can set sources it fetches in the background. Nothing else is sent unless you use a feature that connects. The [privacy policy](PRIVACY.md) lists each transfer and how to turn it off.

## Build
```
cargo build --release
```
Linux needs: `libfontconfig1-dev libxkbcommon-dev pkg-config`.

## Check
```
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test --release -p shellglow-core --test budgets
cargo deny check
cargo run -p shellglow-policy --bin shellglow-policy-gen -- --check
```

## Where things are
- Rules for every change: `AGENTS.md`
- Decisions: `docs/adr/`
- What is not built yet: `ROADMAP.md`
- Company policy: `policy/`, `docs/policy-reference.md`
- Password managers (1Password, Proton Pass, Passbolt, Bitwarden): hosts keep references to their items; logins whose address matches a host are offered when it signs in and in the host editor (`docs/adr/0025-logins-from-password-managers-matched-to-hosts.md`)
- Help: the (?) button or F1 opens the manual at the page about what is on screen; its pages are `crates/shellglow-ui/help/` (`docs/adr/0026-help-window.md`)

## Contributing
Help is welcome. [CONTRIBUTING.md](CONTRIBUTING.md) covers how to build and test, how the code is laid out, the rules every change follows, and how to send a change. Bugs and ideas go in [GitHub issues](https://github.com/acebear17/Shellglow/issues).

## Licence
Shellglow is licensed under the [GNU General Public License v3.0 only](LICENSE). The bundled font is JetBrains Mono (OFL-1.1, see `assets/fonts/OFL.txt`).

[releases]: https://github.com/acebear17/Shellglow/releases/latest
[ci]: https://github.com/acebear17/Shellglow/actions/workflows/ci.yml
[badge-windows]: https://img.shields.io/badge/Download-Windows-0078D4?style=for-the-badge&logo=windows&logoColor=white
[badge-linux]: https://img.shields.io/badge/Download-Linux-FCC624?style=for-the-badge&logo=linux&logoColor=black
[badge-ci]: https://img.shields.io/github/actions/workflow/status/acebear17/Shellglow/ci.yml?branch=main&style=for-the-badge&label=CI
[badge-licence]: https://img.shields.io/badge/licence-GPL--3.0--only-blue?style=for-the-badge
