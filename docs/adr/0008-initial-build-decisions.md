# ADR 0008 — Decisions for the initial build

- **Status:** Accepted
- **Date:** 2026-12-03
- **Amended:** 2026-12-06 — #2 terminal drawn one row at a time (ADR 0021 R5).

| # | Decision |
|---|---|
| 1 | **Launch languages:** English and Portuguese (Portugal). Further languages are added as bundled `.po` files when translations are ready, without code changes. |
| 2 | **Terminal rendering:** Shellglow draws the alacritty_terminal grid itself into a Slint `Image` (own glyph cache, damage-only updates). Supersedes ADR 0002 #4. Must pass the ADR 0004 #1 latency and throughput budgets as acceptance tests. **Amended (ADR 0021 R5):** one `Image` per terminal row (measured at 0.13 ms per keystroke; glyphs drawn with `swash`, bundled font JetBrains Mono, OFL-1.1), so only changed rows are redrawn; the budgets stay the acceptance tests. |
| 3 | **Motion** uses Slint `animate` with cubic-bezier motion tokens only. Supersedes the gesture-spring clause of ADR 0003. |
| 4 | **Performance budgets fixed** as acceptance tests: keystroke→pixels ≤ 1 frame @120 Hz (excl. network); cold start < 300 ms; < 15 MB per idle SSH tab; 100k-line scrollback scrolls smoothly; `cat` of 100 MB never freezes the UI. |
