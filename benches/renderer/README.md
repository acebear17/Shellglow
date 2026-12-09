<!-- SPDX-License-Identifier: GPL-3.0-only -->
# Renderer evaluation (ADR 0021 R4)

Measures Skia against the software renderer. **It never changes the shipped renderer**: the `skia-eval`
feature is off by default, and only a build made with it honours `SLINT_BACKEND=winit-skia`. A switch is
proposed (a `Proposed` amendment to ADR 0002 #2) only if every gate passes on every reference machine and the
benefit criterion is met.

## What runs by itself

`crates/shellglow-ui/tests/renderer.rs` launches the program once per run with each renderer, alternating after
one discarded warm-up run, and writes a Markdown file with the raw data beside it (`.jsonl`):

| Scenario | How | Gate judged |
|---|---|---|
| S1 cold start | `--startup-probe`, launch to exit | G1 |
| S9 program size | the built program | (G6 needs the packages, below) |
| S12 screenshots | `--screenshot`, the demo scene, compared pixel by pixel | G9 pixels (positions: by hand) |

CI runs it on its four targets with the software renderer only (step "renderer harness"); the results are the
`renderer-<target>` artefacts.

## Skia's prebuilt binaries (G10)

The build downloads Skia unless `SKIA_BINARIES_URL` points at a local file. Download the file for your target
from the `skia-binaries` release that matches `skia-bindings` in `Cargo.lock` once, then check it against
`skia-binaries.sha256` (add its line there the first time, from a download you trust, and commit it):

```sh
sh benches/renderer/check-skia.sh /path/to/skia-binaries-….tar.gz      # Linux; prints the export line
```
```powershell
pwsh benches/renderer/check-skia.ps1 C:\path\to\skia-binaries-….tar.gz  # Windows; sets the variable
```

The scripts refuse a file whose SHA-256 isn't listed.

## On each reference machine

Ids: W1 Windows 11 discrete GPU, W2 Windows 11 laptop integrated GPU, W3 Windows 11 VM or Remote Desktop without
GPU, L1 Fedora Workstation Wayland integrated GPU, L2 Debian stable X11.

Windows (PowerShell), in the repository:
```powershell
pwsh benches/renderer/check-skia.ps1 C:\path\to\skia-binaries-….tar.gz
$env:SHELLGLOW_RENDERERS = "winit-software,winit-skia"
$env:SHELLGLOW_RENDERER_ID = "W1"            # W2, W3
$env:SHELLGLOW_RENDERER_MACHINE = "W1: <CPU>, <GPU>, driver <version>, Windows 11 <build>"
cargo test --release -p shellglow-ui --features skia-eval --test renderer -- --ignored owner_run --nocapture
```

Linux, in the repository:
```sh
eval "$(sh benches/renderer/check-skia.sh /path/to/skia-binaries-….tar.gz)"
export SHELLGLOW_RENDERERS=winit-software,winit-skia
export SHELLGLOW_RENDERER_ID=L1              # L2
export SHELLGLOW_RENDERER_MACHINE="L1: <CPU>, <GPU>, Mesa <version>, Fedora <version>, Wayland"
cargo test --release -p shellglow-ui --features skia-eval --test renderer -- --ignored owner_run --nocapture
```

Each run writes `docs/benchmarks/renderer-skia-<id>.md` and `.jsonl`. When every machine has its file:
```sh
sh benches/renderer/collect.sh        # or: pwsh benches/renderer/collect.ps1
```
which writes `docs/benchmarks/renderer-skia.md`.

## By hand, on each reference machine

Run each with `SLINT_BACKEND=winit-software`, then `winit-skia`, 30 times alternating, and add the figures to the
machine's file under "By hand":

| Scenario | How | Gate |
|---|---|---|
| S2 keystroke to pixels | a high-speed camera or the OS latency tool on a local shell tab, 1280×820 at 100 % | G2 |
| S3 scroll | `seq 100000` in a local tab, then scroll one page per frame for 600 frames; frame times from `SLINT_DEBUG_PERFORMANCE=refresh_lazy,console` | G3, benefit |
| S4 `cat` 100 MB | `head -c 100000000 /dev/urandom \| base64` into one tab; frame times as in S3 | G3 |
| S5 sheets | open and close a host sheet 50 times | G3 (frames) |
| S6 resize | drag-resize for 5 s at 3840×2160, 200 %; frame times as in S3 | benefit |
| S7 idle | 60 s with one connected tab; CPU from Task Manager or `pidstat -p <pid> 60 1` | G4 |
| S8 memory | resident memory after start with one idle SSH tab, then ten | G5 |
| S9 packages | `cargo wix` / `cargo deb` / `cargo generate-rpm` with and without `--features skia-eval` | G6 |
| S10 no Skia | W3, or with the GPU driver disabled: Shellglow must fall back by itself, first frame ≤ 500 ms, one log line, no error shown | G7 |
| S11 soak | 8 h, four tabs printing output (`yes` throttled with `pv -qL 20k`) | G8 |
| S12 positions | `cargo test -p shellglow-ui` screenshot scenes read through the testing backend, at 1× and 2× | G9 |
| Accessibility | the NVDA and Orca checks of ADR 0007 R4 | G11 |
