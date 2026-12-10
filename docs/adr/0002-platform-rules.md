# ADR 0002 — Platform rules

- **Status:** Accepted
- **Date:** 2026-12-02
- **Amended:** 2026-12-05 — #5 names the one crate where unsafe code is allowed (ADR 0020). 2026-12-06 — #2 renderer (ADR 0021 R4).

| # | Decision |
|---|---|
| 1 | **Licence: GPL-3.0-only** for all Shellglow code (supersedes GPL-3.0-or-later). Slint is used under its GPL-3.0-only option. |
| 2 | **Renderer:** Skia primary, software renderer as fallback; confirmed by the first prototype. **Amended (ADR 0021 R4):** the software renderer is the only shipped renderer. Skia becomes primary only if it passes every gate and the benefit criterion of the Skia evaluation specification in ADR 0021, and the maintainer accepts the result. |
| 3 | **Threading:** `shellglow-core` owns a multi-threaded Tokio runtime on worker threads. The UI thread never awaits SSH work; core and UI exchange messages and the UI applies updates via Slint's event-loop handoff. |
| 4 | **Terminal rendering:** prototype (a) self-drawn grid into a Slint `Image` and (b) per-row Slint text elements; pick on keystroke-to-screen latency and scroll throughput. *(Superseded by ADR 0008 #2, as amended by ADR 0021 R5.)* |
| 5 | **Code-quality:** deny `clippy::unwrap_used`, `expect_used`, `indexing_slicing`, `panic` (exceptions reviewed manually); `#![forbid(unsafe_code)]` in `shellglow-core`; `cargo-deny` in CI for a GPL-3-compatible licence allowlist and security advisories. **Amended (ADR 0020, ADR 0021 R9):** unsafe code is allowed only in `shellglow-osbind` (OS user binding and the Windows AI-pipe access list); every `unsafe` block there carries a `// SAFETY:` comment and is reviewed manually. |
| 6 | **Tests:** core vs recorded-fixture transport; integration vs a real OpenSSH server in a CI container; UI via Slint's testing backend (public-API status to be confirmed first). |
| 7 | **CI matrix:** every PR builds and tests on Windows, Arch, Debian, Fedora (Linux distros as containers). |
| 8 | **Design guideline doc:** `docs/design-principles.md` sets out good-vs-bad rules; linked from `AGENTS.md` as a review standard, not implementation instructions. |

