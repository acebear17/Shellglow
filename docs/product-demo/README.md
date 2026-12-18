# Shellglow Product Demonstration — Production Guide

This directory contains the portable, source-controlled assets required to reproduce, update, and finalize the official Shellglow product demonstration video.

Large raw recordings and rendered video masters are intentionally kept outside Git history in a local production workspace (`raw/`, `masters/`, `review/`).

## Overview

- **Editor:** FilmCraft (`v0.21.1`, GPU-accelerated `wgpu`, live authenticated control bridge + headless CLI).
- **Portable project:** [`Shellglow-portable.fcproj`](Shellglow-portable.fcproj) (relative media references; no machine-specific paths).
- **Primary sequence:** `Release day - Director cut` (1920×1080, 60 fps, progressive, Rec. 709, 73.5 s / 4,410 frames, silent master).
- **Alternate baseline sequence:** `Shellglow - Phase A` (66.5 s workflow cut, preserved in the same project).
- **Thumbnail sequence & asset:** `README thumbnail` sequence and optimized PNG at [`thumbnail.png`](thumbnail.png) (207 KB, distinct from `docs/screenshots/hero.png`).
- **Application version recorded (Phase A):** Shipping `v0.3.1` (`shellglow_0.3.1-1_amd64.deb`, OpenSSL signature + `SHA256SUMS` verified).

## Creative Direction

- **Subject:** Authentic, unedited Shellglow application footage recorded inside an isolated Linux container (`Xvfb` 1920×1080 + `openbox`, `SLINT_SCALE_FACTOR=1.35`, no external network, no host mounts, no personal profile).
- **Pacing:** Opens on live release evidence (`Two servers. One release.`), demonstrates real-time scale (3 hosts → 7,000 hosts across 5 groups; 1 maximized SSH terminal → 16 live tiled panes), walks through real SSH/SFTP/multi-host/VNC workflows, showcases real-time accent and theme personalization, and closes on the Shellglow logo with the authentic 530 ms underscore blink stopping solid at 2.5 s.
- **Restraint:** Short, factual English captions readable without sound; no stock footage, no simulated UI, no unshipped features presented as shipping.

## Storyboard & Scene Status (`Release day - Director cut`)

| Timecode | Duration | Marker / Beat | Raw Clip | Phase A Status |
| --- | --- | --- | --- | --- |
| `00:00.00–00:04.00` | 4.00 s | The release (live request log + logo intro) | `raw/logs.mp4`, `edit/logo.png` | Recorded & verified (`v0.3.1`) |
| `00:04.00–00:12.35` | 8.35 s | Five groups of 1,400 • staged fleet (3 → 7,000 hosts) | `raw/inventory.mp4` | Recorded & verified (`v0.3.1`) |
| `00:12.35–00:15.35` | 3.00 s | Open SSH (connecting from saved hosts) | `raw/sessions.mp4` | Recorded & verified (`v0.3.1`) |
| `00:15.35–00:26.35` | 11.00 s | 01 - Sixteen live sessions (1 → 16 tiled panes) | `raw/wall.mp4` | Recorded & verified (`v0.3.1`) |
| `00:26.35–00:32.35` | 6.00 s | 02 - See both sides (split panes & structured logs) | `raw/logs.mp4` | Recorded & verified (`v0.3.1`) |
| `00:32.35–00:41.35` | 9.00 s | SFTP (browse remote files + 48 MB verified copy) | `raw/files.mp4`, `raw/copy.mp4` | Recorded & verified (`v0.3.1`) |
| `00:41.35–00:49.85` | 8.50 s | 03 - Two results (multi-host disk check & results) | `raw/hosts.mp4`, `raw/results.mp4` | Recorded & verified (`v0.3.1`) |
| `00:49.85–00:57.65` | 7.80 s | VNC over SSH (embedded remote desktop + return to SSH) | `raw/desktop.mp4` | Recorded & verified (`v0.3.1`, VNC only; RDP omitted due to TLS disconnect before display) |
| `00:57.65–01:09.50` | 11.85 s | 04 - Appearance (live accent & dark/light theme changes) | `raw/palette.mp4` | Recorded & verified (`v0.3.1`) |
| `01:09.50–01:13.50` | 4.00 s | Signature (logo + 530 ms underscore blink, solid at 2.5 s) | Nested closing card | Recorded & verified |

### Pending Scenes (Phase B)

| Original Scene | Capability | Status / Dependency |
| --- | --- | --- |
| Scene 05 — Native File Editing | Opening & saving remote files in the built-in editor | Merged to `main` in `ba32bab` (#210); record once shipped in the next release |
| Scene 06 — Side-by-Side Comparison | Comparing two config versions in the built-in diff viewer | Merged to `main` in `ba32bab` (#210); record once shipped in the next release |
| Scene 09 — Lua Automation | Running a Lua script via the shipping scripting API | Pending shipping release integration |
| Scene 10 — AI-Assisted Functionality | MCP / AI permission workflow with synthetic data | Optional; omitted in Phase A to avoid unauthorized external AI calls or fabricated responses |
| Scene 07 (RDP addition) | Embedded RDP session alongside VNC | Pending RDP server/client compatibility verification in the isolated lab |

## Isolated Demo Environment

All Phase A recordings were captured inside disposable Docker containers built from [`lab/Dockerfile`](lab/Dockerfile) with `--network none` and zero host mounts:

- **Synthetic infrastructure:** Local loopback SSH daemons (`127.0.0.10–12`) representing `gateway-01`, `web-01`, `web-02`, plus seeded fictional hosts (`database-01`, `monitor-01`, `storage-01`, `backup-01`, `workstation-01`, `development-01`) under synthetic groups (`Production`, `Development`, `Infrastructure`, `Monitoring`, `Workstations`).
- **Synthetic files:** `/srv/orbit/config/{application.yaml,candidate.yaml,nginx.conf}`, `/srv/orbit/logs/access.log`, `/srv/orbit/releases/{deployment.json,backup.tar.gz,orbit-linux-amd64.tar}`.
- **No secrets or personal data:** Disposable local-only `deploy` account, `HISTFILE=/dev/null`, fresh Shellglow `--profile /home/operator/demo`, no host credentials or personal paths.

### Reproducing the Environment

1. Download the release `.deb`, `SHA256SUMS`, and `SHA256SUMS.sig` into a temporary build context alongside [`lab/Dockerfile`](lab/Dockerfile).
2. Build the isolated image (the Dockerfile verifies the OpenSSL signature and SHA-256 checksum automatically):
   ```sh
   docker build -t sg-film:local -f lab/Dockerfile .
   ```
3. Run with `--network none --hostname console` and start [`lab/setup.sh`](lab/setup.sh) (plus [`lab/desktop.sh`](lab/desktop.sh) for VNC and [`lab/scale.sh`](lab/scale.sh) for the 7,000-host scale take).
4. Execute the per-scene automation scripts (`lab/take.py` + `lab/*.py`) and copy the recorded clips into your local `raw/` directory alongside `Shellglow-portable.fcproj`.

## Export & Quality Assurance Specifications

- **Master (`masters/Shellglow-Phase-A.mp4`):** 1920×1080, 60 fps (`60/1`), H.264 (`yuv420p`), Rec. 709 (`bt709`), progressive, 4,410 frames (73.50 s), silent, 15.98 MB (15,980,840 bytes).
- **Distribution (`review/Shellglow-silent.mp4`):** 1920×1080, 60 fps (`60/1`), H.264 (`yuv420p`), Rec. 709 (`bt709`), progressive, 4,410 frames (73.50 s), silent, 10.64 MB (10,635,383 bytes).
- **Verification ([`lab/verify.py`](lab/verify.py)):** Passed on both master and silent distribution exports — exact 4,410-frame monotonic 60 fps PTS timestamps, full decode with `-xerror`, zero black frames (`blackdetect`), and verified closing underscore blink transitions at frames `[0, 54, 86, 118, 150]` (solid from 2.50 s onward).
- **Audio:** Silent distribution version delivered. No unlicensed music or sound effects were included. If a verified royalty-free ambient track (CC0 / MIT / permissive commercial license) is added in Phase B, keep the silent export as an additional deliverable and record full attribution here.

## Proposed README Integration

Place immediately below the hero screenshot in `README.md` (line 21) **only after** the final approved video is uploaded to a permanent GitHub-native destination (recommended: GitHub Release asset or GitHub user-attachment video URL on the repository, avoiding large binaries in Git history, autoplay, or external tracking).

### Option A — Clickable Thumbnail (Recommended for desktop + mobile reliability)

```markdown
[![Watch Shellglow in action: SSH terminals, remote file transfers, VNC desktop and live themes](docs/product-demo/thumbnail.png)](<FINAL_GITHUB_VIDEO_URL>)
```

### Option B — Native GitHub-Hosted Video (Drag-and-drop MP4 into GitHub PR/Issue/Release comment)

GitHub renders uploaded `.mp4` attachment URLs (`https://github.com/user-attachments/assets/...`) inline as a native HTML5 player without autoplay. For Phase A, `README.md` is intentionally left unmodified so no placeholder URLs or broken links are introduced.

## Phase B Handover Instructions

1. **Wait for release:** Confirm the next Shellglow release includes native editing + side-by-side diff (`ba32bab`, #210) and, when ready, Lua scripting.
2. **Rebuild the isolated lab:** Update the `.deb`, `SHA256SUMS`, and `SHA256SUMS.sig` in the Docker build context and rebuild `sg-film`.
3. **Record pending scenes:**
   - **Scene 05 (Native Editor):** Open `/srv/orbit/config/application.yaml` from the remote file browser, adjust `replicas: 3` → `4`, save, and capture genuine save confirmation.
   - **Scene 06 (Side-by-Side Diff):** Compare `/srv/orbit/config/application.yaml` against `/srv/orbit/config/candidate.yaml` and navigate between hunks.
   - **Scene 09 (Lua Automation):** Once shipped, run a short read-only status collection script using the approved Shellglow Lua API.
   - **Scene 07 (RDP, optional):** Re-test embedded RDP against `xrdp` once TLS/session handling is confirmed.
4. **Update the FilmCraft project:** Open `Shellglow-portable.fcproj` in FilmCraft, drop the new clips into `Release day - Director cut` (trimming or tightening earlier beats to stay within 60–75 s), and preserve the closing card with its 530 ms underscore blink.
5. **Re-render & verify:** Export both the high-quality master and optimized silent distribution MP4, run `lab/verify.py`, inspect readability at GitHub README width, and then update `README.md` with the approved GitHub video URL.
