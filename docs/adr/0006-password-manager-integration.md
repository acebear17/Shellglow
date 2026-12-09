# ADR 0006 — Password manager integration: 1Password, Proton Pass, Passbolt, Bitwarden

- **Status:** Accepted
- **Date:** 2026-12-03
- **Amended:** 2026-12-05 — P1, P4 and P5 follow the vault file of ADR 0020. 2026-12-06 — Bitwarden added (ADR 0021 R7).

| # | Decision |
|---|---|
| P1 | **`SecretProvider` seam** in `shellglow-core` with four adapters: built-in vault, 1Password, Proton Pass, Passbolt. Hosts store **references** (provider + item + field), never secrets. **Amended:** the built-in vault is the encrypted, user-bound vault file of ADR 0020. Bitwarden is a fifth adapter (ADR 0021 R7, ADR 0015). |
| P2 | **SSH keys agent-first:** Shellglow is an SSH-agent client for the 1Password and Proton Pass agents (private keys never touch Shellglow); also any standard agent (OpenSSH `ssh-agent`, Pageant). Passbolt (no agent found): key fetched into memory for the session only. |
| P3 | **Secret retrieval via vendor CLIs** (`op`, `pass-cli`, `go-passbolt-cli`, and `bw` for Bitwarden); detect presence and version; clear setup guidance if missing. **Amended (ADR 0023):** Passbolt is spoken to directly with rPGP; its program is no longer used. |
| P4 | **Secret handling:** resolved at connect time into zeroised memory; never written to DB, logs, crash reports or MCP, and never to disk in plaintext. **Amended:** the only place a secret persists is the encrypted vault file (ADR 0020), including any sign-in material a provider needs (e.g. Passbolt key and passphrase, Bitwarden API key). Optional per-provider in-memory cache with timeout, settable/forbiddable by policy. |
| P5 | **Policies (extends ADR 0004 M3):** enable / disable / **require** each provider (Bitwarden included); `RequireExternalSecretProvider` disables saving secrets in the local vault; pre-set Passbolt server URL; 1Password account/vault allowlist; Proton Pass vault allowlist; max cache TTL. Provider auth tokens are **never** delivered via policy/registry — users sign in themselves. **Amended:** vault policies (`vault.require_user_binding`, `vault.allow_os_unlock`, `vault.allow_recovery_code`, `vault.kdf_profile`, `vault.min_password_length`, and the PIN keys of D12) are defined in ADR 0020. |
| P6 | **MCP interplay:** opening an AI-driven session whose credentials come from a provider is an **act**-tier action (Shellglow approval) **and** the vendor's own prompt still appears. Shellglow never bypasses vendor prompts; the AI never sees the secret. |
| P7 | **Host editor picker** searches connected provider items; policy can hide disallowed providers. |
