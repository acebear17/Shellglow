# ADR 0004 — Runtime budgets, data, and enterprise management

- **Status:** Accepted
- **Date:** 2026-12-02
- **Amended:** 2026-12-05 — #4 crypto scheme fixed in ADR 0020 (vault file confirmed over the OS keychain; bound to the signed-in user). 2026-12-06 — #2 permission modes and M6 updater (ADR 0021 R2, R11). 2026-12-12 — #1 responsiveness. 2026-12-20 — M5 one MSI for both scopes (ADR 0034).

## Runtime & data
| # | Decision |
|---|---|
| 1 | **Performance budgets** (CI-gated, >5% regression blocks merge; exact numbers fixed after prototype): keystroke→pixels ≤ 1 frame @120 Hz excl. network; cold start < 300 ms; ~0% idle CPU; < 15 MB per idle SSH tab; 100k-line scrollback scrolls smoothly; `cat` of 100 MB never freezes UI. **Amended 2026-12-12 — responsiveness:** no work on the UI thread blocks it for more than one frame (8 ms target, 50 ms hard limit); every action shows a visible response within 100 ms; local actions finish within 1 s on the reference machine. Anything that may take longer (network, remote commands, transfers, key derivation, waiting for a person) runs off the UI thread, shows that it is working, has a time limit where one makes sense, and can be cancelled where that is safe. These figures are starting points: each is gated in CI once it has been measured there. |
| 2 | **MCP permissions:** scope hierarchy global → host group → host (most specific wins); per-tool; modes Deny / Ask every time / Ask once per session / Allow; command allow/deny patterns (deny wins); transfer path scopes; expiring grants; one-click kill switch. Managed in Settings → AI Access; all decisions audited. **Amended (ADR 0021 R2):** modes are Off, Read, Ask every time, Ask once per session, Allow; the "Always allow" standing rules of ADR 0016 stay. |
| 3 | **App data:** single local SQLite DB (hosts, groups, snippets, permissions, settings); TOML import/export. No secrets in the DB. One file (`rusqlite`, bundled, WAL) holding JSON documents by kind and id, each with a version number; undo is kept in memory. |
| 4 | **Vault:** separate encrypted file, master password, optional OS-keychain unlock. Crypto scheme in its own ADR after verification against crate/official docs. **→ ADR 0020:** XChaCha20-Poly1305 + HKDF/HMAC-SHA-512 (libcrux), Argon2id per RFC 9106, ML-KEM-1024 hybrid reserved for sync; vault bound to the signed-in OS user (DPAPI user scope on Windows; systemd-creds `--user` or Secret Service on Linux); never opens or prompts for another user's vault; recovery code for disaster recovery; PIN quick unlock in memory only (D12). |
| 5 | **Sync:** none. File formats are designed so that encrypted sync to storage the person owns needs no migration (`ROADMAP.md`). |
| 6 | **Telemetry:** none. Crash reports to a local file only; user may attach to a GitHub issue. |
| 7 | **Design tokens:** one Slint `Theme` global (colour, type, spacing, motion: named durations + cubic-beziers); dark, light, high-contrast; no hard-coded values in components. |

## Enterprise management
| # | Decision |
|---|---|
| M1 | **Single policy schema** (e.g. `policy/schema.toml`) **auto-generates** ADMX, ADML, Linux JSON schema, policy docs and the Rust policy reader. CI fails on drift. |
| M2 | **Locations:** Windows `HKLM\SOFTWARE\Policies\Shellglow` (machine) / `HKCU\...` (user). Linux `/etc/shellglow/policies/managed/` and `/recommended/` (JSON); warn if `managed/` is non-admin-writable. Precedence: machine-managed → user-managed → recommended → user setting. **Amended (ADR 0063):** the user setting outranks recommended policy. |
| M3 | **Coverage:** every setting has a policy key (enforced 🔒 or recommended). Plus: AI/MCP controls (disable MCP, allowed tools/tiers, host allowlists, command deny patterns, force kill switch — user can never loosen policy); vault rules; crypto floor (ciphers/KEX/host-key algs, strict host-key checking); per-protocol allow/block; managed host directory; disable built-in updater; **company customisation** (see ADR 0005). |
| M4 | Complex structures (host directory) via `ManagedHostsSource` → local path or HTTPS URL to JSON with published schema. ADMX holds simple values only. |
| M5 | **Windows:** silent MSI (per-machine and per-user, policy defaults via properties), admin wraps with Win32 Content Prep Tool → `.intunewin`. Plus winget manifest. The per-user MSI ignores the policy-default properties: Windows lets an ordinary user only read `HKCUSoftwarePolicies`, so an organisation that wants defaults for per-user installs sets them by Group Policy. **Amended 2026-12-20 (ADR 0034 items 13 to 16):** one MSI installs per-machine or per-user, chosen on a page or with `ALLUSERS`; the policy-default properties still apply only per-machine. |
| M6 | **Updates:** built-in updater disabled when any policy is present or MSI is per-machine; unmanaged installs self-update. **Amended (ADR 0021 R11):** the updater is ADR 0019; this rule applies on top of it. **Amended 2026-12-08:** only a policy that turns updates off (`updates.check` = false from any policy source, managed or recommended) stops the updater, with the per-machine MSI; a policy about anything else leaves updates as they are. |
| M7 | **Intune import constraints (Microsoft Learn):** max 20 ADMX files, each ≤ 1 MB; one ADML per ADMX; only en-US ADML supported. Ship one self-contained `shellglow.admx` with its own namespace, no third-party dependencies. Each release tested by import into a test Intune tenant. |
| M8 | **About → Policies** page: every active policy, value, source, validity. Invalid values ignored and logged, never fatal. |
| M9 | **Linux:** native `.deb`, `.rpm`, Arch PKGBUILD reading `/etc/shellglow/policies`. |
