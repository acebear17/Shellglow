# ADR 0021 — Amendments to ADRs 0002–0008: AI access, renderer, unsafe code and updates

- **Status:** Accepted
- **Date:** 2026-12-06
- **Amends:** ADR 0002 #2, ADR 0003 #2 and #4, ADR 0004 #2, ADR 0005 B3, ADR 0006 P1/P3/P5, ADR 0008 #2
- **Related:** ADRs 0016, 0018 (Windows AI pipe), 0019 (updates), 0020 (vault)

## Context
Several decisions in ADRs 0002–0008 changed once the app was built and measured. This ADR records each change; the ADR it amends carries a note pointing here.

## Decisions

### R1 — AI access from the web (amends ADR 0003 #2)
- The build's web door (ADR 0016 #4: MCP over streamable HTTP on 127.0.0.1, reachable only through a tunnel the person opens) is **kept**.
- `ai_access.web_allowed` now defaults to **false**. The person can turn it on in Settings unless policy enforces false. The door itself stays off until turned on, and its key is new each time and forgotten at start-up, as built.
- ADR 0003 #2 reads: stdio bridge by default; streamable HTTP on localhost only, off by default; reaching it from outside the computer needs `ai_access.web_allowed` and a tunnel the person opens.

### R2 — Permission modes (amends ADR 0004 #2)
- Modes, strictest first: **Off**, **Read**, **Ask every time**, **Ask once per session**, **Allow**. Off, Read, Ask and Allow are the build's modes (Ask is "Ask every time").
- **Ask once per session** (new): after the person allows a call, the same AI program may call the same tool on the same host without asking again until that host's session closes or Shellglow quits. Every command-rule check, refusal and doubt of ADR 0011 still applies to every call, and the mode never goes past the policy's `ai_access.max_mode`.
- `ai_access.max_mode` gains the value `ask_once`, ordered `off < read < ask < ask_once < allow`.
- The build's **"Always allow"** standing rules (ADR 0016 #2) are **kept**. They allow one exact command, are narrower than any mode, and are listed and revocable.

### R3 — Tool tiers and missing tools (amends ADR 0003 #4)
| Tier | Tools |
|---|---|
| **read** | `list_hosts`, `list_sessions`, `read_terminal`, `list_files`, `read_file`, `list_forwards`, `list_snippets` |
| **act** | `run_command`, `send_input`, `run_snippet`, `start_forward`, `stop_forward`, **`open_session`** (new), **`close_session`** (new) |
| **transfer** | `write_file`, **`upload_file`** (new), **`download_file`** (new), **`delete_file`** (new) |
- Act and transfer tools never run in Read mode and are asked about in both Ask modes (ADR 0003 #4).
- Remote paths follow the grant's path rules. The local side of `upload_file` and `download_file` must be inside a folder listed in the new setting `ai_access.local_folders` (default empty, so refused).
- New policy key `ai_access.allowed_tiers` (`read`, `act`, `transfer`; default all three). Policy can only remove tiers.

### R4 — Renderer (amends ADR 0002 #2)
- The **software renderer stays the only shipped renderer.** The build measured 115 ms to first frame with it, against 1,461 ms with FemtoVG; Skia was never measured.
- Skia is evaluated under the **Skia evaluation specification** below. Shellglow switches only if every gate passes on every reference machine **and** the benefit criterion is met. The result goes to the maintainer as a `Proposed` amendment; nothing changes before the maintainer accepts it.

### R5 — Terminal drawing (amends ADR 0008 #2)
- One Slint `Image` per terminal row (0.13 ms per keystroke measured) is accepted in place of one image for the whole grid. The ADR 0004 #1 budgets remain the acceptance tests.

### R6 — Company accent (amends ADR 0005 B3)
- B3 is replaced by the behaviour as built: a company accent with too little contrast is darkened or lightened until it reaches 4.5:1 against the background.

### R7 — Bitwarden (amends ADR 0006 P1, P3, P5)
- Bitwarden is a fifth `SecretProvider` adapter, read through its official CLI `bw` as built (ADR 0015). P5's enable / disable / require policies cover it like the other providers.

### R9 — One crate for unsafe code (follows from ADR 0002 #5 as amended and ADR 0018)
- The Windows AI-pipe access list (`shellglow-mcp/src/owner_only.rs`, ADR 0018) moves into `shellglow-osbind`, so `shellglow-osbind` is the only crate with `unsafe` code. Behaviour is unchanged. **Amended 2026-12-12 (ADR 0056):** it also starts the contained process that scripts run in. **Amended 2026-12-13 (ADR 0034):** on Windows it also answers an installer that needs Shellglow closed.

### R10 — AI bridge program name (ADR 0003 #2)
- The bridge is the separate program `shellglow-mcp` (as built), not a `shellglow mcp` subcommand.

### R11 — In-app updates (ADR 0004 M6)
- ADR 0019 is the updater ADR 0004 M6 asked for. M6's rule still applies on top of it: the built-in updater turns itself off when **any** enterprise policy is present or the install is the **per-machine** MSI; unmanaged per-user installs update themselves. **Amended 2026-12-08:** only a policy that turns updates off (`updates.check` = false from any policy source, managed or recommended) stops the updater, with the per-machine MSI; a policy about anything else leaves updates as they are (the person asked for this: "only an org policy that blocks updates should block updates"). **Amended (ADR 0063, proposed):** only managed policy stops the updater; a recommended value starts updates off, and the person may turn them on.


## Skia evaluation specification (R4)

### Setup
- One release build with both `renderer-software` and `renderer-skia`, behind a Cargo feature `skia-eval` that is **off by default**. Shipped builds don't change.
- The renderer is chosen at run time with `SLINT_BACKEND=winit-software` or `SLINT_BACKEND=winit-skia`.
- Window sizes: 1280×820 at 100 % scale, and 3840×2160 at 200 % scale.
- Each scenario runs **30 times per renderer**, alternating renderers, after one discarded warm-up run. Report median, p95 and p99.
- Raw data and a summary go to `docs/benchmarks/renderer-skia.md`, with machine, OS, GPU, driver and Slint version.

### Reference machines
| Id | Machine |
|---|---|
| W1 | Windows 11, discrete GPU |
| W2 | Windows 11 laptop, integrated GPU |
| W3 | Windows 11 in a VM or over Remote Desktop, no GPU |
| L1 | Fedora Workstation, Wayland, integrated GPU |
| L2 | Debian stable, X11 |
| CI | The four CI targets (Windows, Arch, Debian, Fedora) |

### Scenarios
| Id | Scenario |
|---|---|
| S1 | Cold start: process launch to first frame presented (method of `tests/startup.rs`) |
| S2 | Keystroke to pixels presented on screen (through the renderer, not engine only) |
| S3 | Scroll 100,000 lines of scrollback, one page per frame, 600 frames |
| S4 | `cat` of 100 MB into one tab |
| S5 | Open and close a sheet 50 times (motion tokens) |
| S6 | Drag-resize the window for 5 s at 3840×2160 |
| S7 | 60 s idle, one connected tab |
| S8 | Resident memory after start with one idle SSH tab, and with ten |
| S9 | Size of the release binary and of each installer or package |
| S10 | Skia unavailable (W3, or the GPU driver disabled) |
| S11 | Soak: 8 h, four tabs printing output |
| S12 | Screenshots of every page in the existing screenshot scenes, at 1× and 2× |

### Gates (all must pass on every reference machine)
| Gate | Scenario | Pass when |
|---|---|---|
| G1 | S1 | p95 < 300 ms, **and** Skia p95 ≤ software p95 + 10 % |
| G2 | S2 | p99 ≤ 8.33 ms, **and** Skia p99 ≤ software p99 + 5 % |
| G3 | S3, S4 | p95 frame time ≤ 8.33 ms; no single frame > 50 ms in S4 |
| G4 | S7 | CPU ≤ 0.5 % of one core averaged over 60 s, and ≤ software + 0.2 points |
| G5 | S8 | Resident memory ≤ software + 30 MB; each idle SSH tab still < 15 MB |
| G6 | S9 | Each installer or package grows by ≤ 15 MB |
| G7 | S10 | Falls back to the software renderer by itself, first frame ≤ 500 ms, no error shown, one log line |
| G8 | S11 | No crash; resident memory grows ≤ 2 % after the first hour |
| G9 | S12 | **No visual change:** element positions and sizes identical (read through Slint's testing backend); ≤ 0.5 % of pixels differ by more than 16/255 in any channel; the terminal area identical |
| G10 | Build | Skia's prebuilt binaries are pinned by SHA-256 and fed to the build from a local file (`SKIA_BINARIES_URL=file://…`), so CI builds without network access to GitHub; `cargo deny check` passes; all four CI targets build |
| G11 | Accessibility | The NVDA and Orca checks of ADR 0007 R4 pass the same as with the software renderer |

### Benefit criterion (needed in addition to all gates)
At least one of these, on each of W1, W2 and L1:
- p95 frame time in S3 or S6 at 3840×2160 is **≥ 30 % lower** than the software renderer's;
- CPU time per frame in S3 is **≥ 30 % lower** than the software renderer's.

### Outcome
- **Any gate fails, or no benefit:** the software renderer stays. Re-run on the next Slint minor version.
- **All gates pass and the benefit is met:** a `Proposed` amendment is written to ADR 0002 #2 with the data. If the maintainer accepts: Skia becomes the default, with the winit backend's automatic fallback to software, plus a hidden policy key `ui.renderer` (`auto`, `software`) for administrators. No setting appears in the window, and nothing looks different (G9).

## Sources
- Slint winit backend, renderer selection and fallback order — https://docs.slint.dev/latest/docs/slint/guide/backends-and-renderers/backend_winit/
- Slint renderers (Skia's disk footprint) — https://docs.slint.dev/latest/docs/slint/guide/backends-and-renderers/backends_and_renderers/
- skia-bindings prebuilt binaries and `SKIA_BINARIES_URL` — https://docs.rs/crate/skia-bindings/latest
- Directive 2009/24/EC, Article 6 — https://www.legislation.gov.uk/eudr/2009/24/article/6/data.html
