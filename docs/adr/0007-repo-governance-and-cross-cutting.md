# ADR 0007 — Repo governance and cross-cutting rules

- **Status:** Accepted
- **Date:** 2026-12-03

| # | Decision |
|---|---|
| R2 | **Contributions:** DCO sign-off (`Signed-off-by:`) on every commit. **No CLA.** Shellglow stays GPL-3.0-only permanently. Every commit subject and pull request title follows [Conventional Commits 1.0.0](https://www.conventionalcommits.org/en/v1.0.0/) (`type(scope): description`, types `build`, `chore`, `ci`, `docs`, `feat`, `fix`, `perf`, `refactor`, `revert`, `style`, `test`; `!` or a `BREAKING CHANGE:` footer for a breaking change). CI refuses a pull request that breaks either rule. `main` is protected: no direct pushes and no force-pushes; every change goes through a pull request whose checks pass and whose review conversations are resolved, and is squash-merged (the only merge method enabled), so history stays linear. New commits dismiss earlier approvals; head branches are deleted after merge. Release tags `v*` (SemVer) are protected: only the maintainer creates them, annotated, from `main`; they can't be moved or deleted. |
| R3 | **Release integrity:** signed Windows MSI/exe; GPG-signed `.deb`/`.rpm` and repo metadata; SHA-256 checksums; an SBOM per release. |
| R4 | **Accessibility baseline:** all non-terminal UI is screen-reader-usable and fully keyboard-operable; honours OS text scaling; minimum contrast in every theme incl. company accent (ADR 0005 B3). Slint screen-reader support verified in the first prototype with NVDA (Windows) and Orca (Linux). |
| R5 | **Multilingual support is a must** (supersedes "English only at launch"). Every user-visible string in `.slint` files uses `@tr()`; `slint-tr-extractor` produces the `.pot`; translations are **bundled** into the binary (`.po` embedded at build time), so no runtime gettext install is needed on Windows. Rust-side strings (errors, notifications, MCP-facing human text) go through the same catalogue. CI fails on any untranslated literal in UI code. Locale follows the OS, user-overridable in Settings, and policy-settable. Launch language set: **open** (see ADR 0008 #1). ADML stays en-US only (Intune limit, ADR 0005 B4). Slint names the catalogue after the UI crate, so the files are `shellglow-ui.pot` and `shellglow-ui.po`. |
| R6 | **X11 on Windows:** X11 is forwarded to an X server the person installs; Shellglow detects it and shows setup guidance if absent. |
