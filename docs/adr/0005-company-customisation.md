# ADR 0005 — Company customisation via policy

- **Status:** Accepted
- **Date:** 2026-12-03
- **Amended:** 2026-12-06 — B3 matches the build (ADR 0021 R6).

| # | Decision |
|---|---|
| B1 | **Branding policies:** startup splash logo + About logo; accent colour; window-title suffix (e.g. "Shellglow · Acme"); helpdesk name/URL/email/phone in Help menu; launch legal/AUP notice with optional "must accept"; welcome message + internal-docs links; default terminal profile (font, size, colour scheme). **Guardrail:** cannot remove "Powered by Shellglow", the GPL licence notice, or the source-code link from About. |
| B2 | **Asset fetch rules:** `https://`, local path or UNC only (`http://` rejected). Each asset policy paired with a `…Sha256` policy; mismatch → reject, use default. PNG/SVG only, ≤ 1 MB, max pixel dimensions; SVG sanitised (no scripts/external refs). Fetched in background and cached; startup never waits on network (cached/default shown instantly). System proxy; no cookies/credentials. Failures logged, shown in About → Policies, never fatal. |
| B3 | **Theme customisation = accent colour only.** **Amended (ADR 0021 R6):** a company accent with too little contrast is darkened or lightened until it reaches 4.5:1 against the background. This is the behaviour already built; no change to code, colours or appearance follows from this amendment. |
| B4 | **ADML: en-US only** (Intune supports only en-US ADML for custom import). |
