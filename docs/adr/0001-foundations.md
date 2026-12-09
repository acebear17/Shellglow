# ADR 0001 — Foundations

- **Status:** Accepted
- **Date:** 2026-12-02
- **Amended:** 2026-12-05 — #5 adds the `shellglow-osbind` crate and the user-binding seam (ADR 0020).

| # | Decision |
|---|---|
| 1 | **Test fixtures:** behaviour is specified against recorded SSH/SFTP session fixtures and terminal escape-sequence fixtures. |
| 2 | **UI toolkit: Slint.** |
| 3 | **SSH engine: russh + russh-sftp** (Apache-2.0). |
| 4 | **Terminal core: alacritty_terminal** (Apache-2.0) for VT parsing and grid; renderer and input handling are ours. |
| 5 | **Workspace shape:** Cargo workspace; headless `shellglow-core` holds all behaviour behind deep modules (`Session`, `Vault`, `Transfer`, `Tunnel`, `Terminal`). UI crate is a thin adapter. Network, OS keychain and clock are injected at seams. A seam exists only where two real adapters exist (e.g. live SSH transport + recorded-fixture transport). Every feature testable through core with no UI. **Amended (ADR 0020):** `Vault` is the encrypted vault file. OS user binding (DPAPI on Windows; systemd-creds `--user` or Secret Service on Linux) is a seam — trait `UserBinding` — implemented in a separate small crate **`shellglow-osbind`**, the only crate allowed unsafe FFI (ADR 0021 R9), and injected into core. |
| 6 | **Motion restraint:** terminal output, typing and keyboard-driven actions (tab switch, palette, split, shortcuts) never animate. Motion only on occasional surfaces (sheets, host editor, toasts, transfer progress). Animate position/opacity only. Reduced-motion and reduced-transparency always honoured. |
| 7 | **Agent instructions:** `AGENTS.md` at repo root is the single source of truth; `CLAUDE.md` and other tool files contain a one-line pointer only. |

## Scope note on design skills
The design principles (`docs/design-principles.md`) are **guidelines for judging good vs bad UX and motion only**, not technical implementation advice. Implementation follows Slint's own capabilities.

